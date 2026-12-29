//! Area `system`: System Design. The project tree, the Properties pane of the selected
//! item, the Items pane (locations, discovered devices, drivers) and every change a dealer
//! makes here: add, rename, move, remove, driver properties and actions, room settings.
//!
//! Reads decode the Director's own replies; nothing is made up. Writes use only wire
//! shapes that are in the Python engine or the protocol docs, check for a fault, and read
//! the change back before they answer.

mod bulk;
pub use bulk::{is_room_band, made};
mod catalog;
mod detail;
mod engrave;
mod gone;
mod info;
mod lists;
mod menus;
mod model;
mod order;
mod project;
#[cfg(feature = "owner")]
mod provision;
mod replace;
mod setup;
#[cfg(test)]
mod tests;
mod tree;
mod write;

/// The icon name for a kind of thing, the same for every area.
pub use model::icon;
/// Read and write the project's `project_info` block, for an area that rides extra data along in a
/// namespaced tab inside it (see `c4-area-plan`'s `extras`).
pub use info::{project_info, set_project_info};
/// What is wrong with a text on a plate, for a screen that checks while somebody types.
pub use catalog::one_category;
pub use engrave::engraving_problem;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use c4_ctx::c4_core::Director;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Items, OpInfo, Value};

/// The way to the controller and the project carry a whole connect with them (17 KB). Boxed here,
/// so that ops that call each other (a copy adds, sets and reads) do not run out of stack.
type Boxed<'a, T> = Pin<Box<dyn Future<Output = AreaResult<T>> + Send + 'a>>;
fn director(ctx: &Ctx) -> Boxed<'_, Director> {
    Box::pin(ctx.director())
}
fn items(ctx: &Ctx) -> Boxed<'_, Arc<Items>> {
    Box::pin(ctx.items())
}
fn items_fresh(ctx: &Ctx) -> Boxed<'_, Arc<Items>> {
    Box::pin(ctx.items_fresh())
}

/// The item tree in the middle of a change that is still going on: read again only when something can have changed it.
fn items_current(ctx: &Ctx) -> Boxed<'_, Arc<Items>> {
    Box::pin(ctx.items_current())
}

/// The area key: `POST /api/system/<op>`.
pub const KEY: &str = "system";

/// Every op of this area.
pub const OPS: &[OpInfo] = &[
    OpInfo::read("ping", "Answers without touching the Director"),
    OpInfo::read(
        "tree",
        "The project tree as System Design shows it: sites, buildings, floors, rooms, devices. A device row has id (its first proxy) and deviceId (its driver item)",
    ),
    OpInfo::read(
        "item",
        "Everything about one item: path, driver information, driver properties with current values, actions, room or light settings",
    )
    .args("{ id: number }"),
    OpInfo::read("raw", "One item exactly as the Director describes it (GetItem), secrets blanked").args("{ id: number }"),
    OpInfo::read("programming", "The scripts of an item's events and the scripts elsewhere that act on it").args("{ id: number }"),
    OpInfo::read("light", "Level and on/off of one light, asked now, in the shape of list_view").args("{ id: number }"),
    OpInfo::read("list_view", "Every room under an item with its devices; lights carry level and on/off").args("{ id: number }"),
    OpInfo::read("loss", "What removing these items would take with it: rooms, devices, connections, scripts, and the lines of other scripts that use them")
        .args("{ id?: number, ids?: number[] }"),
    OpInfo::read("same_kind", "The items the settings of one item could be applied to: other rooms, devices with the same driver, other lights")
        .args("{ id: number }"),
    OpInfo::read("room_menus", "Every Navigator menu of a room with its devices in order and what is hidden, asked from the room itself. menus: only these, which is quicker").args("{ id: number, menus?: string[] }"),
    OpInfo::read("picture", "A driver's own picture (base64), from the driver file on this computer or on the controller").args("{ id?: number, file?: string }"),
    OpInfo::read("pictures", "Many drivers' own pictures at once (base64), out of the driver library on this computer. images are the names the rows of tree give under image; missing lists those that are not there")
        .args("{ images: string[] }"),
    OpInfo::read("project", "The project root: name, location, time zone, locale, lighting defaults, allowed networks"),
    OpInfo::read("templates", "The location templates that can be added (sites, buildings, floors, rooms)"),
    OpInfo::read(
        "drivers",
        "Drivers that can be added: the ones this project uses, the files of the library on this computer, and what the controller itself has. Filter with q, category, proxy, manufacturer, control, source (all|project|library|controller, or here: project and library, without asking the controller)",
    )
    .args("{ q?: string, category?: string, proxy?: string, manufacturer?: string, control?: string, source?: string }"),
    OpInfo::read("driver_info", "What one driver file says about itself").args("{ file: string }"),
    OpInfo::read("driver_doc", "A driver's own documentation page, read from the driver file on this computer or on the controller").args("{ file: string }"),
    OpInfo::read("discovered", "Devices the controller has discovered on the network (SDDP and others)"),
    OpInfo::write(
        "add_location",
        "Add a site, building, floor or room under the right parent at or above the given item, then confirm it is there",
    )
    .args("{ kind: 'site'|'building'|'floor'|'room', parent?: number, name?: string, template?: string }"),
    OpInfo::write(
        "add_device",
        "Add a device from a driver file to the room at or above the given item, then confirm it is there. Installs the file from the local library when the controller lacks it. With found = the uuid of a device from discovered it also gets its network address, and driver can be left out",
    )
    .args("{ parent: number, driver?: string, name?: string, install?: boolean, found?: string }"),
    OpInfo::write("rename", "Rename an item and confirm the new name").args("{ id: number, name: string }"),
    OpInfo::write(
        "move",
        "Move an item under another parent (a device to another room, a room to another floor), optionally before a sibling, and confirm",
    )
    .args("{ id?: number, ids?: number[], parent: number, before?: number }"),
    OpInfo::write("copy", "Make devices or locations again under another parent, with their properties and settings (a keypad with its buttons, a light with its presets). Connections, addresses, passwords and programming are not copied; notes says what was left out")
        .args("{ id?: number, ids?: number[], parent: number, name?: string }"),
    OpInfo::write("remove", "Remove items and everything under them, and confirm they are gone. Ask loss first and tell what it says. The answer has undo: put_back makes them again with their settings, connections, programming and scenes (not_back says what will not come back, such as passwords). points_at_nothing names the scripts that still have lines about it: they do nothing now, and undo needs them as they are. The whole project is also saved on this computer before (copy says where); keep_copy: false leaves that out")
        .args("{ id?: number, ids?: number[], keep_copy?: boolean, added?: number[] }")
        .destroys("The items, everything in them, their connections and programming, and what other scripts did with them"),
    OpInfo::write("put_back", "Make again what remove took, as its undo says: the same rooms and devices in the same place, with what was set in their drivers and on their pages, their connections, the scripts on their events, the lines of other scripts about them, their lighting scenes, load groups, room menus and network addresses. They get new numbers (numbers lists them). At the end the project is compared by name with the one before the removal: not_back names everything that is not as it was. Works until the program is closed or another project is opened. under: where it stood. moved: what was made again since (family, old and new number)")
        .args("{ what: number, under?: [number], moved?: [{family, was, is}] }"),
    OpInfo::read("replace_plan", "What would move when one device takes the place of another, and what would stay on the old one: programming, scripts on its events, connections, lighting scenes, load groups, settings. buttons is for keypads of the old kind only. Changes nothing")
        .args("{ id: number, with: number, settings?: boolean, buttons?: [{ old: number, new: number }] }"),
    OpInfo::write("replace", "Put a device in the place of another one (id is the old one): programming, connections, lighting scenes, load groups, room menus and settings move, it gets the name and the room. Ask replace_plan first. with is a device of the project; with driver a new one is added. What has no match stays on the old one and is listed under left. remove: true also takes the old one out of the project (which is saved on this computer before); without it everything can be undone. address: true takes the network address over too")
        .args("{ id: number, with?: number, driver?: string, settings?: boolean, name?: boolean, room?: boolean, address?: boolean, buttons?: [{ old: number, new: number }], remove?: boolean, keep_copy?: boolean, confirm: true, dry_run?: boolean }")
        .destroys("With remove: the old device and what could not move, as replace_plan lists it"),
    OpInfo::write("take_back", "One step of undoing a replacement, as the undo of replace says it. about: only looks whether both devices are still there, before anything is undone. area, op and args: a step of another area, with the numbers that devices have now when they were deleted and put back")
        .args("{ about?: number[], scripts?: boolean, area?: string, op?: string, args?: object }"),
    OpInfo::write("set_property", "Change one driver property and confirm the stored value").args("{ id: number, name: string, value: string }"),
    OpInfo::write("run_action", "Press one driver action (Actions tab), with the values it asks for in params. Sent, not confirmable")
        .args("{ id: number, command: string, params?: { [name: string]: string } }"),
    OpInfo::read("lua_allowed", "Whether Lua can be run inside a driver. allowed: false when its maker locked it (the controller then drops the code without a word), null when the controller does not say")
        .args("{ id: number }"),
    OpInfo::write("run_lua", "Run Lua inside a driver (Lua tab) and return what it printed in the first moment")
        .args("{ id: number, code: string }"),
    #[cfg(feature = "owner")]
    OpInfo::read("probe", "Whether the controller takes this program's own certificate, for the connect page: which trust files it has, how many certificates are in each and how many bytes, whether the program's authority is among them, and whether a connection with the program's own certificate is taken. Changes nothing")
        .args("{ driver?: number }"),
    #[cfg(feature = "owner")]
    OpInfo::write("patch", "Let the controller take this program's own certificate: put the program's authority into every trust file it has (a copy of each file is kept beside it as .owner.bak), read every file back (one more certificate, exactly the authority's bytes added) and put back any file that does not match, then try a connection with the program's own certificate. The Director reads the files while it runs, so no restart is needed; a connection that is still refused says the controller wants a restart. dry_run: only says what would be done. driver: the item whose Lua runs the commands (default: the first driver that takes it)")
        .args("{ dry_run?: boolean, driver?: number }")
        .destroys("Nothing in the project: the copies make it undoable, and unpatch puts every file back"),
    #[cfg(feature = "owner")]
    OpInfo::write("unpatch", "Take this program's authority out again: put every trust file back from the copy kept beside it, read each back (count and bytes), and only then drop the copy, then try a connection with the program's own certificate (it should be refused again). dry_run: only lists the files that have a copy")
        .args("{ dry_run?: boolean, driver?: number }"),
    OpInfo::write("set_setup", "Change one setting of a device's own page (dimmer, keypad, touch screen, camera, remote, intercom, how a light comes on) and confirm. item lists them under setup with their keys and choices")
        .args("{ id: number, key: string, value: boolean | number | string }"),
    OpInfo::write("set_many", "The same change on several items, for example a driver property on every device with that driver. Lists what could not be changed and why")
        .args("{ ids: number[], what: 'property'|'setup'|'light'|'room', key: string, value: boolean | number | string }"),
    OpInfo::write("apply_settings", "Give several items several settings in one go (Apply to others): each setting as set_many takes it. One answer and one way back for all of it; changed counts the items that were different, failed lists what could not be changed and why")
        .args("{ ids: number[], settings: [{ what: 'property'|'setup'|'light'|'room', key: string, value: boolean | number | string, label?: string }] }"),
    OpInfo::read("engraving", "What is engraved on the lights and keypads of the house, or of what is under one location: every text by device and button with what is wrong with it (problem), and finish, text size and alignment with their choices. ` | ` stands between two lines, [icon 12] is an icon")
        .args("{ id?: number }"),
    OpInfo::read("engraving_order", "The file that orders the engraved keys from Control4, the one Composer exports: xml is its text, file its name. For the whole house, or what is under one location (id). keypads is how many devices are in it, order the order numbers with how many of each, mixed what differs between the plates (style, alignment, text size, finish): say that before the file is sent")
        .args("{ id?: number }"),
    OpInfo::write("set_engraving", "Engrave texts on devices and buttons, many at once (button: null is the text of the device itself), and confirm each. Write ` | ` between two lines (two positions high or a paddle) and [icon 12] for an icon. notes names texts that are probably too long. engraving lists them all")
        .args("{ texts: [{ id: number, button?: number, text: string }] }"),
    OpInfo::write("apply_defaults", "Give devices that are in the project already what the project gives to new ones: style (finish, text size, alignment), leds (LED colors), backlight. set_project changes these defaults")
        .args("{ ids: number[], what?: ['style'|'leds'|'backlight'] }"),
    OpInfo::write("add_preset", "Add a brightness preset to a light and confirm").args("{ id: number, name: string, level: number }"),
    OpInfo::write("set_preset", "Change the level of a light's brightness preset and confirm")
        .args("{ id: number, preset: number, level: number }"),
    OpInfo::write("remove_preset", "Remove an added brightness preset from a light and confirm; unused: true only when no button is connected to it")
        .args("{ id: number, preset: number, unused?: boolean }")
        .destroys("The preset and the button connections made with it"),
    OpInfo::write("set_button", "Change one button of a keypad, dimmer or light: name, engraving, led, press, on_color, off_color or (rocker) order_blank, and confirm. engrave: true with field name engraves the new name too")
        .args("{ id: number, of?: 'keypad'|'rocker'|'light'|'fan'|'blind', button: number, field: string, value: string | number, engrave?: boolean, if_possible?: boolean, quiet?: boolean }"),
    OpInfo::write("add_button", "Add buttons to a keypad and confirm: one that is 1, 2 or 3 of the 6 positions high (0 is the top one; the first free place without button), the half buttons Up and Down, a rocker, or full: one on every free position (six on an empty keypad). engraving: the text of the one button named by button")
        .args("{ id: number, kind?: 'button'|'full'|'up_down'|'rocker', button?: number, name?: string, slots?: 1|2|3, engraving?: string }"),
    OpInfo::write("arrange_buttons", "Give buttons of a keypad another position or size and confirm. Their settings, connections and programming go along; the others stay")
        .args("{ id: number, buttons: { button: number, to?: number, slots?: 1|2|3 }[] }"),
    OpInfo::write("remove_button", "Remove a button from a keypad, with its connections and programming, and confirm. The undo of the answer makes it again with all of that; unused: true only when nothing is connected to it")
        .args("{ id: number, button?: number, all?: boolean, unused?: boolean }")
        .destroys("The button (with all: true every button), its connections and its programming"),
    OpInfo::write("put_back_buttons", "Make buttons again that remove_button deleted, as its undo says: with their colors, engraving, connections and programming. notes says what could not be put back")
        .args("{ id: number, buttons: object[], links: object[], scripts: object[] }"),
    OpInfo::write("link", "Connect a button of a keypad (or another connection point) to a light or scene, or take its connections away (join: false; with to_device and to_binding only that one), as connections/connect does. The controller changes the LED of a button that is connected; the undo of this op puts that back too")
        .args("{ join: boolean, device: number, binding: number, to_device?: number, to_binding?: number, class?: string, replace?: boolean }"),
    OpInfo::write("engrave_names", "Make the engraving of every button of a keypad the same as its name and confirm. kept lists what stays: Up and Down, a rocker, and names that cannot be engraved").args("{ id: number }"),
    OpInfo::write("set_room_menu", "Set the order of one Navigator menu of a room and what is hidden in it, and confirm. Devices not named stay as they are")
        .args("{ id: number, menu: string, devices: { id: number, hidden?: boolean }[] }"),
    OpInfo::read("shown_in", "The Navigator menus a device stands in, and for each the rooms that show it there or have it hidden").args("{ id: number }"),
    OpInfo::write("show_in", "Show or hide a device in one Navigator menu of several rooms, and confirm. A new experience button starts hidden in every room. menu is needed when it can stand in more than one")
        .args("{ id: number, rooms: number[], hidden: boolean, menu?: string }"),
    OpInfo::write("copy_room_menus", "Give other rooms the same order and visibility for the menus named, and confirm. eq_hidden: also hide or show the equalizer in these rooms")
        .args("{ id: number, menus: string[], rooms: number[], eq_hidden?: boolean }"),
    OpInfo::write("set_room", "Change one room setting (default volumes, mute when paused, announcements, hide flags) and confirm")
        .args("{ id: number, field: string, value: boolean | number }"),
    OpInfo::write("set_light", "Change one light setting and confirm. The item op lists the ones a light has under light, with their limits: ON_LEVEL (what it comes on at), MIN_ON_LEVEL, MAX_ON_LEVEL, CLICK_RATE_UP, HOLD_RATE_DOWN and so on")
        .args("{ id: number, field: string, value: number }"),
    OpInfo::read("group_lights", "The lights a load group works, and every light of the project that it could").args("{ id: number }"),
    OpInfo::write("set_group", "Set which lights a load group works (all of them at once) and confirm. item lists the ones it has under group, group_lights the ones it could have")
        .args("{ id: number, lights: number[] }"),
    OpInfo::write("set_zone", "Change one thing about a zone of an alarm panel (name, type, hidden, chime, controllable, pulse) and confirm. item lists them under zones, with the choices under zone_types")
        .args("{ id: number, zone: number, field: string, value: string | number | boolean }"),
    OpInfo::write("set_panel_screen", "Show an alarm partition on a T4 or T5 touch screen or not (panel), and which chimes it plays there (entry_chime, chime), and confirm. item lists the touch screens under screens")
        .args("{ id: number, screen: number, field: 'panel'|'entry_chime'|'chime', value: boolean }"),
    OpInfo::write("set_schedule", "Change entries of a thermostat's weekly schedule and confirm. Days count from Sunday, 0; what is not named stays. item lists them under schedule, in the thermostat's own degrees")
        .args("{ id: number, changes: { day: number, entry: number, time?: string, on?: boolean, heat?: number, cool?: number }[], kelvin?: boolean }"),
    OpInfo::write("set_information", "Change one entry of the project's Information tab and confirm: tab owner (name, address, phone, email), dealer (the same and primary_contact, lead_installer, installed, updated) or notes (notes). project lists them under information. values sets several entries of that tab in one go instead of field and value")
        .args("{ tab: string, field?: string, value?: string, values?: { [field: string]: string } }"),
    OpInfo::write("set_project", "Change one project setting and confirm. project lists them under editable. position sets latitude and longitude together (\"28.06, -82.54\"). field timezone can restart the controller and needs confirm: true. cidr_rules are the allowed networks (192.168.1.0/24, several with : or a new line between them, empty for no limit): afterwards only programs in them can reach the controller, so it needs confirm: true too")
        .args("{ field: string, value: string, value2?: string, value3?: string, confirm?: true }"),
    OpInfo::write("set_place", "Change where the house stands in one go and confirm each: city, postal (the zip code), country (its code) and the two numbers, lat and lng, always together. What is not named stays. One way back for all of it. The time zone is set_project timezone, because that restarts the controller")
        .args("{ city?: string, postal?: string, country?: string, lat?: string | number, lng?: string | number }"),
    OpInfo::write("identify", "Let the controller wait for this device to announce itself: then its identify button is pressed. connections/identify_cancel stops it").args("{ id: number }"),
    OpInfo::write("light_command", "Switch or dim a light: ON, OFF, TOGGLE or SET_LEVEL, then ask the light what it did. confirmed: false with a note when it reports something else (a light that is not identified does not answer); now is what it reports")
        .args("{ id: number, command: string, level?: number }"),
];

/// The names an op takes, out of the shape it tells (`{ id: number, name?: string }`).
fn takes(shape: &str) -> Vec<&str> {
    let inner = shape.trim().strip_prefix('{').and_then(|s| s.strip_suffix('}')).unwrap_or("");
    let (mut depth, mut from, mut out) = (0, 0, Vec::new());
    for (i, c) in inner.char_indices().chain([(inner.len(), ',')]) {
        match c {
            '{' | '[' | '(' => depth += 1,
            '}' | ']' | ')' => depth -= 1,
            ',' if depth == 0 => {
                out.extend(inner[from..i].split(':').next().map(|n| n.trim().trim_end_matches('?')).filter(|n| !n.is_empty()));
                from = i + 1;
            }
            _ => {}
        }
    }
    out
}
/// An argument nobody reads is said, not passed over: a search under the wrong name would find
/// everything, a wrong name in a write would leave out what was meant.
fn known(op: &str, args: &Value) -> AreaResult<()> {
    const ALWAYS: [&str; 3] = ["confirm", "confirm_write", "dry_run"];
    let (Some(info), Some(given)) = (OPS.iter().find(|o| o.name == op), args.as_object()) else { return Ok(()) };
    let names = takes(info.args);
    let strange: Vec<&str> = given.keys().map(String::as_str).filter(|k| !names.contains(k) && !ALWAYS.contains(k)).collect();
    if strange.is_empty() {
        return Ok(());
    }
    Err(AreaError::bad_request(format!("{op} knows no \"{}\". It takes {}.", strange.join("\", \""), if names.is_empty() { "nothing".into() } else { names.join(", ") })))
}

/// Run one op. Each op's work is kept on the heap, so the size of one never adds to the others
/// (all in one future is more than a thread's stack in a debug build).
pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    known(op, &args)?;
    // The history still names what was removed and put back by its first number.
    let mut args = args;
    if !matches!(op, "put_back" | "take_back") && bulk::any_renumbered(ctx) {
        let map = bulk::renumbered(ctx, &*items(ctx).await?);
        bulk::with_new_numbers(&mut args, &map);
    }
    let args = Args::new(args);
    match op {
        "ping" => Ok(json!({ "area": KEY, "pong": true })),
        "tree" => Box::pin(tree::tree(ctx)).await,
        "item" => Box::pin(detail::item(ctx, args.i64("id")?)).await,
        "raw" => Box::pin(detail::raw(ctx, args.i64("id")?)).await,
        "programming" => Box::pin(detail::programming(ctx, args.i64("id")?)).await,
        "light" => Box::pin(tree::light(ctx, args.i64("id")?)).await,
        "list_view" => Box::pin(tree::list_view(ctx, args.i64("id")?)).await,
        "project" => Box::pin(project::project(ctx)).await,
        "templates" => catalog::templates(),
        "drivers" => Box::pin(catalog::drivers(ctx, &args)).await,
        "driver_info" => Box::pin(catalog::driver_info(ctx, args.str("file")?)).await,
        "driver_doc" => Box::pin(catalog::driver_doc(ctx, args.str("file")?)).await,
        "discovered" => Box::pin(catalog::discovered(ctx)).await,
        "add_location" => Box::pin(write::add_location(ctx, &args, true)).await,
        "add_device" => Box::pin(write::add_found(ctx, &args)).await,
        "rename" => Box::pin(write::rename(ctx, args.i64("id")?, args.str("name")?)).await,
        "move" => {
            let ids = bulk::ids(&args)?;
            if args.has("ids") { Box::pin(bulk::move_many(ctx, &ids, &args)).await } else { Box::pin(write::move_item(ctx, &args)).await }
        }
        "copy" => Box::pin(bulk::copy(ctx, &bulk::ids(&args)?, args.i64("parent")?, args.opt_str("name")?)).await,
        "remove" => {
            let added = if args.has("added") { Some(args.list_i64("added")?) } else { None };
            Box::pin(bulk::remove(ctx, &bulk::ids(&args)?, added, args.bool_or("keep_copy", true)?, true)).await
        }
        "take_back" => Box::pin(replace::take_back(ctx, &args)).await,
        "put_back" => Box::pin(gone::put_back(ctx, args.i64("what")?.max(0) as u64, args.get("moved"))).await,
        "loss" => Box::pin(bulk::loss(ctx, &bulk::ids(&args)?)).await,
        "replace_plan" => {
            let buttons = args.has("buttons").then(|| args.value("buttons")).transpose()?;
            Box::pin(replace::plan(ctx, args.i64("id")?, args.i64("with")?, args.bool_or("settings", true)?, buttons)).await
        }
        "replace" => Box::pin(replace::replace(ctx, &args)).await,
        "same_kind" => Box::pin(bulk::same_kind(ctx, args.i64("id")?)).await,
        "picture" => Box::pin(catalog::picture(ctx, &args)).await,
        "pictures" => Box::pin(catalog::pictures(ctx, &args.parse_key::<Vec<String>>("images")?)).await,
        "room_menus" => Box::pin(menus::room_menus(ctx, args.i64("id")?, &if args.get("menus").is_some() { args.parse_key::<Vec<String>>("menus")? } else { vec![] })).await,
        "set_room_menu" => Box::pin(menus::set_room_menu(ctx, args.i64("id")?, args.str("menu")?, args.value("devices")?)).await,
        "shown_in" => menus::shown_in(ctx, args.i64("id")?).await,
        "show_in" => Box::pin(menus::show_in(ctx, args.i64("id")?, &args.list_i64("rooms")?, args.bool("hidden")?, args.opt_str("menu")?)).await,
        "copy_room_menus" => Box::pin(menus::copy_room_menus(ctx, args.i64("id")?, &args.parse_key::<Vec<String>>("menus")?, &args.list_i64("rooms")?, args.opt_bool("eq_hidden")?)).await,
        "set_setup" => Box::pin(setup::set(ctx, args.i64("id")?, args.str("key")?, args.value("value")?)).await,
        "set_many" => Box::pin(bulk::set_many(ctx, &args.list_i64("ids")?, args.str("what")?, args.str("key")?, args.value("value")?)).await,
        "apply_settings" => Box::pin(bulk::apply_settings(ctx, &args.list_i64("ids")?, args.value("settings")?.as_array().map_or(&[][..], |a| a))).await,
        "engraving" => Box::pin(engrave::engraving(ctx, args.opt_i64("id")?)).await,
        "engraving_order" => Box::pin(order::order(ctx, args.opt_i64("id")?)).await,
        "set_engraving" => Box::pin(engrave::set_engraving(ctx, &args)).await,
        "apply_defaults" => Box::pin(engrave::apply_defaults(ctx, &args)).await,
        "add_preset" => Box::pin(setup::add_preset(ctx, args.i64("id")?, args.str("name")?, args.i64("level")?)).await,
        "set_preset" => Box::pin(setup::set_preset(ctx, args.i64("id")?, args.i64("preset")?, args.i64("level")?)).await,
        "remove_preset" => Box::pin(setup::remove_preset(ctx, args.i64("id")?, args.i64("preset")?, args.bool_or("unused", false)?)).await,
        "set_button" => Box::pin(setup::buttons::set(ctx, &args)).await,
        "add_button" => Box::pin(setup::buttons::add(ctx, &args)).await,
        "arrange_buttons" => Box::pin(setup::arrange_buttons(ctx, args.i64("id")?, args.value("buttons")?.as_array().map_or(&[][..], |a| a))).await,
        "remove_button" => Box::pin(setup::remove_button(ctx, args.i64("id")?, args.opt_i64("button")?, args.bool_or("all", false)?, args.bool_or("unused", false)?)).await,
        "put_back_buttons" => Box::pin(setup::buttons::put_back(ctx, &args)).await,
        "link" => Box::pin(setup::buttons::link(ctx, &args)).await,
        "engrave_names" => Box::pin(setup::engrave_names(ctx, args.i64("id")?)).await,
        "lua_allowed" => Box::pin(write::lua_status(ctx, args.i64("id")?)).await,
        "run_lua" => Box::pin(write::run_lua(ctx, args.i64("id")?, args.str("code")?)).await,
        #[cfg(feature = "owner")]
        "probe" => Box::pin(provision::probe(ctx, &args)).await,
        #[cfg(feature = "owner")]
        "patch" => Box::pin(provision::patch(ctx, &args)).await,
        #[cfg(feature = "owner")]
        "unpatch" => Box::pin(provision::unpatch(ctx, &args)).await,
        "set_property" => Box::pin(write::set_property(ctx, args.i64("id")?, args.str("name")?, args.str("value")?)).await,
        "run_action" => Box::pin(write::run_action(ctx, args.i64("id")?, args.str("command")?, args.get("params"))).await,
        "set_room" => Box::pin(write::set_room(ctx, args.i64("id")?, args.str("field")?, args.value("value")?)).await,
        "set_light" => Box::pin(write::set_light(ctx, args.i64("id")?, args.str("field")?, args.i64("value")?)).await,
        "group_lights" => Box::pin(lists::group_lights(ctx, args.i64("id")?)).await,
        "set_group" => Box::pin(lists::set_group(ctx, args.i64("id")?, &args.list_i64("lights")?)).await,
        "set_zone" => Box::pin(lists::set_zone(ctx, args.i64("id")?, args.i64("zone")?, args.str("field")?, args.value("value")?)).await,
        "set_panel_screen" => Box::pin(lists::set_panel_screen(ctx, args.i64("id")?, args.i64("screen")?, args.str("field")?, args.bool("value")?)).await,
        "set_schedule" => Box::pin(lists::set_schedule(ctx, args.i64("id")?, args.value("changes")?.as_array().map_or(&[][..], |a| a), args.bool_or("kelvin", false)?)).await,
        "set_information" => Box::pin(info::set(ctx, &args)).await,
        "set_project" => Box::pin(project::set_project(ctx, &args)).await,
        "set_place" => Box::pin(project::set_place(ctx, &args)).await,
        "identify" => Box::pin(write::identify(ctx, args.i64("id")?)).await,
        "light_command" => Box::pin(write::light_command(ctx, args.i64("id")?, args.str("command")?, args.opt_i64("level")?)).await,
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}
