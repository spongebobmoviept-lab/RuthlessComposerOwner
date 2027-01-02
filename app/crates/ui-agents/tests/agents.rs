//! Works every agent screen the way a person does, on a made-up project (`session.json`).
use area::record::Recording;
use area::testing::Bench;
use area::{AreaError, Msg, json};
use egui::Key;
use egui_kittest::kittest::{NodeT, Queryable};

fn tape() -> Recording {
    let mut r = Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap()
        .on("programming", "script", |a| Ok(json!({ "steps": match (a["device"].as_i64(), a["event"].as_i64()) {
            (Some(43), Some(1)) => json!([{ "type": 2, "text": "If Away is True", "enabled": true, "steps": [{ "type": 1, "text": "Send ROOM_OFF to Den", "enabled": true, "steps": [] }] }, { "type": 1, "text": "Activate Lighting Scene \"Goodnight\"", "enabled": false, "steps": [] }]),
            (_, Some(100002)) => json!([{ "type": 1, "text": "Turn Fan OFF", "enabled": true, "steps": [] }]),
            _ => json!([]),
        } })))
        .on("agents", "sun", |_| Ok(json!({ "sunrise": { "hour": 7, "min": 17 }, "sunset": { "hour": 17, "min": 40 } })))
        .on("agents", "schedule_occurrences", |a| Ok(json!({ "occurrences": [{ "event_id": 6, "name": "Porch lights on", "year": a["from_year"], "month": a["from_month"], "day": a["from_day"], "hour": 17, "min": 20 }] })))
        .on("agents", "history_query", |a| Ok(json!({ "events": [{ "time": a["to"], "severity": "Info", "name": "Kitchen/Ceiling Lights", "device_id": 225, "category": "Lighting", "subcategory": "Dimmer", "event": "Light On", "about": "" }], "more": true, "next_offset": 200 })))
        .on("agents", "scene_add", |a| Ok(json!({ "scene_id": 2, "name": a["name"] }))).on("agents", "agent_add", |_| Ok(json!({ "id": 47 })))
        .on("agents", "uses", |a| Ok(if a["agent"] == 3 && a["id"] == 4 { json!({ "lines": [{ "device": 300, "event": 7, "step": 1, "on": "Theater > Remote", "text": "raw" }], "own_scripts": [], "wires": [{ "name": "Theater > Keypad", "button": "Movie Button Link" }], "lines_stay": false }) } else { json!({ "lines": [], "own_scripts": [], "wires": [], "lines_stay": false }) }))
        .on("agents", "scene_file", |_| Ok(json!({ "project": "Beach House", "scenes": [{ "name": "Dinner", "lights": ["Kitchen > Ceiling Lights", "Den > Lamp"], "taken": true }], "lights": [{ "key": "Kitchen > Ceiling Lights", "id": 225, "near": [] }, { "key": "Den > Lamp", "id": null, "near": [] }], "here": [{ "id": 225, "name": "Ceiling Lights", "room": "Kitchen", "kind": "light_v2" }, { "id": 242, "name": "Step Lights", "room": "Theater", "kind": "light_v2" }] })))
        .on("agents", "scene_rooms", |_| Ok(json!({ "rooms": [{ "id": 30, "name": "Kitchen", "floor": "Main", "shown": true, "lights": 2 }, { "id": 31, "name": "Theater", "floor": "Main", "shown": false, "lights": 0 }, { "id": 40, "name": "Attic", "floor": "Top", "shown": false, "lights": 1 }] })))
        .on("agents", "doorbells", |_| Ok(json!({ "all": false, "first_agent": true, "panels": [{ "id": 213, "name": "Kitchen Panel" }, { "id": 217, "name": "Hall Panel" }], "devices": [{ "id": 310, "name": "Front Door", "on": false, "available": "AVAILABLE", "call": "IDLE", "button": true, "always_on": false, "panels": [213, 217] }] })))
        .on("agents", "doorbells_set", |a| Ok(a.clone()))
        .on("agents", "daylight", |_| Ok(json!({ "lights": [{ "id": 31, "name": "Den > Cans" }], "programs": [
            { "id": 3, "name": "Living", "custom": false, "active": false, "devices": [], "follow_sun": false, "sunrise": "07:00", "sunset": "19:00", "brightness": { "morning": 40, "midday": 100, "evening": 30 }, "white": { "morning": 2700, "midday": 5000, "evening": 2400 }, "led_on": "#00FF00", "led_off": "#FF0000" },
            { "id": 4, "name": "Office", "custom": true, "active": true, "devices": [31], "steps": [{ "time": "07:00", "brightness": 80, "white": 2700 }, { "time": "19:00", "brightness": 40, "white": 2400 }], "led_on": "#00FF00", "led_off": "#FF0000" },
            { "id": 0, "name": "First Day", "custom": true, "active": false, "devices": [31], "steps": [{ "time": "07:00", "brightness": 80, "white": 2700 }], "led_on": "#00FF00", "led_off": "#FF0000" }] })))
        .on("agents", "scene_buttons", |a| Ok(json!({ "buttons": if a["scene_id"] == 4 { json!([{ "press": "Toggle", "name": "Theater > Keypad", "button": "Movie Button Link", "device": 90, "binding": 15 }, { "press": "Top", "name": "Den > Keypad", "button": "On Button Link", "device": 91, "binding": 13 }]) } else { json!([]) } })))
        .on("agents", "daylight_save", |a| Ok(a.clone()))
        .on("agents", "daylight_run", |a| Ok(a.clone()))
        .on("agents", "screensaver_photos", |_| Ok(json!({ "folder": "/media/control4_pictures", "why": "", "photos": [{ "name": "lake_C41.jpg", "title": "lake" }, { "name": "hills_C42.jpg", "title": "hills" }] })))
        .on("agents", "screensaver_photo", |_| Ok(json!({ "width": 2, "height": 1, "points": [255, 0] })))
        .on("agents", "screensaver_photo_remove", |_| Ok(json!({ "removed": [] })))
        .on("agents", "touch_screens", |_| { let of = |id: i64, room: &str, old: bool, mode: &str| json!({ "id": id, "name": format!("{room} Panel"), "room": room, "screensaver": old, "return_home": old, "user": true, "now": { "mode": mode, "begin_after": "300", "night_mode": "false", "return_home": "0", "user": "default" } });
            Ok(json!({ "screens": [of(70, "Kitchen", true, "photos"), of(71, "Den", true, "blank"), of(72, "Hall", false, "")], "users": ["default", "pat"], "modes": [{ "value": "none", "label": "None" }, { "value": "blank", "label": "Blank" }, { "value": "photos", "label": "Photos" }], "options": [{ "key": "photos.fittoscreen", "mode": "photos", "label": "Fit To Screen" }] })) })
        .on("agents", "backup_set", |_| Err(AreaError::not_confirmed("The controller still shows the old day.")));
    for op in ["touch_screen_set", "scene_run", "scene_duplicate", "scene_ramp", "scene_apply", "scene_set", "scene_rename", "scene_delete", "scene_members_add", "scene_member_remove", "scene_element_add", "scene_capture", "schedule_save", "schedule_delete", "timer_run", "timer_modify", "timer_add", "variable_add", "variable_set", "variable_rename", "variable_remove",
        "macro_add", "macro_delete", "macro_run", "button_screen_add", "button_screen_set", "button_screen_remove", "history_set", "user_add", "setting_set", "server_event", "agent_remove", "agent_action", "property_set", "announcement_run", "volume_limit_set", "session_set", "sessions_off",
        "announcement_save", "announcement_remove", "announcement_file_add", "announcement_file_remove", "wake_save", "wake_switch", "wake_run", "wake_remove", "message_save", "message_send", "message_remove", "media_scene_save", "media_scene_run", "media_scene_remove", "service_save", "service_order", "service_remove",
        "access_set", "access_code_set", "screensaver_set", "favorites", "scene_import", "scene_export", "scene_rooms_set", "scene_colors_put", "scene_toggle_set", "scene_lock_loads", "scene_toggle_create", "intercom_ring_set", "intercom_group_save", "intercom_group_remove", "intercom_device_save", "intercom_device_remove"] { r = r.on("agents", op, |a| Ok(a.clone())) }
    r.on("navigator", "volume", |a| Ok(a.clone())).on("navigator", "mute", |a| Ok(a.clone())).on("drivers", "install", |a| Ok(a.clone())).on("find", "macro_rename", |a| Ok(a.clone())).on("find", "macro_add", |a| Ok(a.clone()))
}
fn open(agent: &str) -> Bench { let mut t = Bench::sized(ui_agents::module(), tape(), 1400.0, 1300.0); t.settle(); t.click(agent); t }
/// A folder with a few files, and the window that asks for one begins there.
fn files() -> std::path::PathBuf {
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("files");
    std::fs::create_dir_all(d.join("Music")).unwrap();
    for f in ["bell.wav", "Lights.scenes", "notes.txt"] { std::fs::write(d.join(f), "x").unwrap() }
    kit::files::begin_in(d.clone());
    d
}
fn typed(t: &mut Bench, text: &str) { t.h.event(egui::Event::Text(text.into())); t.key(Key::Enter) }
/// Type into a field of a window without Enter, which would press its main button.
fn enter(t: &mut Bench, name: &str, text: &str) {
    t.click(name);
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A); t.h.step();
    t.h.event(egui::Event::Text(text.into())); t.settle();
}
/// The same for a field that has the name of a column in the list over it, with Enter.
fn set(t: &mut Bench, name: &str, text: &str) { pick(t, name); t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A); t.h.step(); typed(t, text); t.settle() }
fn pick(t: &mut Bench, name: &str) {
    let at = t.h.query_all_by_label(name).filter(|n| n.accesskit_node().author_id() != Some(kit::controls::ROW)).map(|n| n.rect()).max_by(|a, b| a.bottom().total_cmp(&b.bottom())).unwrap().center();
    for pressed in [true, false] { t.h.hover_at(at); t.h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }); t.h.step(); }
    t.settle()
}
fn last(t: &mut Bench, op: &str) -> area::Value { t.calls("agents", op).last().cloned().unwrap_or_else(|| panic!("{op} was not called")) }

#[test]
fn every_agent_opens_without_an_error() {
    let mut t = open("Backup");
    for a in ["Access", "Advanced Lighting", "Announcements", "Backup", "Color", "Communication", "Custom Buttons", "Email Notification", "Guest Services", "History", "Identity", "Macros", "Media Scenes", "Media Sessions", "Push Notification", "Scheduler", "Screen Saver", "Timer", "UI Configuration", "Variables", "Wake/Sleep", "Weather Watch"] {
        t.click(a);
        assert!(!t.sees("Try again"), "{a} shows an error");
    }
}
#[test]
fn many_lights_change_together_and_undo_gives_each_its_own_value_back() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.click("Ceiling Lights");
    t.h.key_press_modifiers(egui::Modifiers::SHIFT, Key::ArrowDown);
    t.settle();
    set(&mut t, "Level", "25");
    let sent: Vec<_> = t.calls("agents", "scene_apply").iter().map(|c| (c["device_ids"][0].as_i64(), c["set"]["level"].as_i64())).collect();
    assert_eq!(sent, [(Some(225), Some(25)), (Some(226), Some(25))]);
    // One message and one step in Undo for all of them.
    assert!(t.sees("2 loads saved"));
    assert_eq!(t.world().undo.next_undo(), Some("change Level of 2 loads"));
    let w = t.world();
    let ops = w.ops.clone();
    w.undo.undo(&ops);
    t.settle();
    let all = t.calls("agents", "scene_apply");
    let back: Vec<_> = all[2..].iter().map(|c| (c["device_ids"][0].as_i64(), c["set"]["level"].as_i64())).collect();
    assert_eq!(back, [(Some(226), Some(60)), (Some(225), Some(40))]);
    assert_eq!(t.world().undo.next_undo(), None, "one step for all of them");
}
#[test]
fn a_scene_runs_and_gets_lights_from_a_list() {
    let mut t = open("Advanced Lighting");
    t.click("Welcome Home");
    assert!(t.sees("No loads in this scene"));
    t.click("Activate");
    assert!(t.calls("agents", "scene_run").is_empty(), "nothing to activate yet");
    assert!(t.sees("Add a load first"));
    t.click("Add Loads");
    t.click("Porch Lantern");
    t.click("Add 1 load");
    assert_eq!(last(&mut t, "scene_members_add"), json!({ "scene_id": 5, "device_ids": [250] }));
    t.click("Dinner");
    t.click("Activate");
    assert_eq!(last(&mut t, "scene_run"), json!({ "scene_id": 1, "action": "activate" }));
}
#[test]
fn holding_dim_ramps_and_letting_go_stops() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    let at = t.h.get_all_by_label("Ramp Down").next().unwrap().rect().center();
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    t.h.event(egui::Event::PointerMoved(at)); t.h.event(button(true)); t.settle();
    // Held for seconds, with a hand that is not quite still.
    t.h.event(egui::Event::PointerMoved(at + egui::vec2(9.0, 3.0))); t.h.run_steps(20);
    assert_eq!(t.calls("agents", "scene_ramp"), [json!({ "scene_id": 1, "action": "down" })]);
    t.h.event(button(false)); t.settle();
    assert_eq!(last(&mut t, "scene_ramp"), json!({ "scene_id": 1, "action": "stop" }));
    assert_eq!(t.calls("agents", "scene_ramp").len(), 2);
}
#[test]
fn deleting_a_scene_asks_and_says_what_is_lost() {
    let mut t = open("Advanced Lighting");
    t.click("Movie Night");
    t.click("Delete");
    assert!(t.sees("Delete Movie Night?") && t.calls("agents", "scene_delete").is_empty());
    assert!(t.sees("1 script line goes with it") && t.sees("Activate Lighting Scene \"Movie Night\"") && t.sees("Theater > Keypad, Movie"));
    t.click_nth("Delete", 1);
    assert_eq!(last(&mut t, "scene_delete"), json!({ "scene_id": 4 }));
}
#[test]
fn scene_settings_are_written_in_the_controllers_units() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.click("Scene settings");
    t.fill("Up", "2.5");
    assert_eq!(last(&mut t, "scene_set"), json!({ "scene_id": 1, "field": "hold_rate_up", "value": 2500 }));
}
#[test]
fn run_as_navigator_marks_the_scene_user_defined() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.click("Scene settings");
    // Composer's "Run as Navigator": the toggle sends user_defined so the resident sees the scene.
    t.click("Run as Navigator");
    assert_eq!(last(&mut t, "scene_set"), json!({ "scene_id": 1, "field": "user_defined", "value": true }));
    // Undo turns it back off, redo on again.
    let w = t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); t.settle();
    assert_eq!(last(&mut t, "scene_set"), json!({ "scene_id": 1, "field": "user_defined", "value": false }));
    let w = t.world(); let ops = w.ops.clone(); w.undo.redo(&ops); t.settle();
    assert_eq!(last(&mut t, "scene_set"), json!({ "scene_id": 1, "field": "user_defined", "value": true }));
}
#[test]
fn a_second_press_does_nothing_runs_a_scene_or_turns_the_lights_off() {
    let mut t = open("Advanced Lighting");
    t.click("Movie Night");
    t.click("Deactivate");
    // The controller would do nothing at all, so the page offers a way out and sends nothing yet.
    assert!(t.calls("agents", "scene_run").is_empty() && t.sees("This scene has no Toggle Scene") && t.sees("Deactivate and a second press do nothing until you choose one."));
    assert!(!t.sees("Use Default Off Toggle"), "only from OS 4 on");
    t.click("Cancel");
    t.click("Scene settings");
    t.click("Toggle Scene");
    assert!(!t.sees("Default Off Toggle"), "only from OS 4 on");
    t.click_nth("Welcome Home", 1);
    assert_eq!(last(&mut t, "scene_toggle_set"), json!({ "scene_id": 4, "to": 5 }));
    t.click("Create Custom");
    assert_eq!(last(&mut t, "scene_toggle_create"), json!({ "scene_id": 4 }));
    t.click("Dinner");
    assert!(t.sees("Not in Dinner (Toggle): Sink Light. A second press leaves this load as it is.") && !t.sees("Lock Loads"), "OS 3 has no lock");
    t.click("Deactivate");
    assert_eq!(last(&mut t, "scene_run"), json!({ "scene_id": 1, "action": "deactivate" }));
}
#[test]
fn the_toggle_picker_can_make_a_toggle_scene_on_the_spot() {
    // A scene with no toggle scene: the Toggle Scene picker offers making one (same lights, all off),
    // not only pointing at a scene that already exists.
    let mut t = open("Advanced Lighting");
    t.click("Movie Night");
    t.click("Scene settings");
    t.click("Toggle Scene");
    assert!(t.sees("Create toggle scene (same lights, all off)"));
    t.click("Create toggle scene (same lights, all off)");
    assert_eq!(last(&mut t, "scene_toggle_create"), json!({ "scene_id": 4 }));
}
#[test]
fn other_scenes_get_the_same_button_colors() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.click("Scene settings");
    t.click("Apply To...");
    let n = t.h.query_all_by_label("Movie Night").count() - 1;
    t.click_nth("Movie Night", n);
    t.click("Apply to 1 scene");
    let c = last(&mut t, "scene_colors_put");
    assert_eq!((&c["scene_ids"], c["colors"]["top"]["active"].is_string()), (&json!([4]), true));
}
#[test]
fn unlocking_the_lights_asks_because_the_toggle_scene_goes() {
    let mut r = tape();
    r.status["director"]["version"] = json!("4.3.0");
    for a in &mut r.answers { if a.op == "scene" { let v = a.ok.as_mut().unwrap(); v["lock_loads"] = json!(!v["toggle_id"].is_null()); } }
    let mut t = Bench::sized(ui_agents::module(), r, 1400.0, 1300.0);
    t.settle();
    t.click("Advanced Lighting");
    t.click("Dinner");
    t.click("Scene settings");
    t.click("Lock Loads");
    assert!(t.sees("The controller takes the toggle scene away: a second press does not run Dinner (Toggle) any more.") && t.calls("agents", "scene_lock_loads").is_empty());
    t.click("Unlock");
    assert_eq!(last(&mut t, "scene_lock_loads"), json!({ "scene_id": 1, "lock": false }));
    t.click("Movie Night");
    t.click("Lock Loads");
    assert_eq!(last(&mut t, "scene_lock_loads"), json!({ "scene_id": 4, "lock": true }));
    t.click("Toggle Scene");
    t.click("Default Off Toggle");
    assert_eq!(last(&mut t, "scene_toggle_set"), json!({ "scene_id": 4, "to": "off" }));
}
#[test]
fn a_new_event_and_a_switched_off_one() {
    let mut t = open("Scheduler");
    assert!(t.sees("Porch lights on") && t.sees("Weekday wake-up"));
    t.click("Add event");
    enter(&mut t, "Event name", "Garden lights");
    assert!(t.names().iter().any(|n| n.starts_with("Runs at 8:00 AM, every day, from ") && n.ends_with("Next you choose what it does.")));
    // The time takes what people type; what is no time is said, and nothing can be added.
    enter(&mut t, "Time of day", "25:99");
    assert!(t.sees("Write the time as 11:00 PM or 23:00"));
    t.key(Key::Enter);
    assert!(t.calls("agents", "schedule_save").is_empty() && t.sees("Add event"));
    enter(&mut t, "Time of day", "11 pm");
    t.click("Event name");
    assert!(t.sees("11:00 PM"), "{:?}", t.names());
    t.key(Key::Enter);
    let c = last(&mut t, "schedule_save");
    assert_eq!((&c["name"], &c["offset_minutes"], &c["frequency"]), (&json!("Garden lights"), &json!(1380), &json!(1)));
    t.right_click("Pool service");
    t.click("Enabled");
    assert_eq!(last(&mut t, "schedule_save"), json!({ "event_id": 10, "enabled": true }));
}
#[test]
fn the_calendar_opens_an_event() {
    let mut t = open("Scheduler");
    for v in ["Day", "Week", "Month"] { t.click(v); assert!(t.sees("5:20 PM  Porch lights on"), "{v}") }
    t.click("Day");
    t.click("5:20 PM  Porch lights on");
    assert!(!t.sees("Edit event"), "one click only selects");
    t.click("Edit");
    assert!(t.sees("Edit event"), "{:?}", t.names());
}
#[test]
fn an_event_of_another_agent_is_deleted_only_with_a_warning() {
    let mut t = open("Scheduler");
    assert!(!t.sees("Driver update check"), "it is not one of the installer's own");
    t.click("Show 2 events made by other agents");
    t.click("Driver update check");
    t.click("Delete");
    assert!(t.names().iter().any(|n| n.contains("may need it. This cannot be undone.")), "{:?}", t.names());
    t.click_nth("Delete", 1);
    assert_eq!(last(&mut t, "schedule_delete"), json!({ "event_id": 1, "force": true }));
}
/// Auto Update leads here for the time of its own entry, which another agent made.
#[test]
fn another_page_opens_the_scheduler_with_everything_in_it() {
    let mut t = open("Timer");
    t.world().outbox.push(area::Msg::Other { to: "agents", what: "schedule_all", data: json!({}) });
    t.settle();
    assert!(t.sees("Driver update check") && !t.sees("Fan off"), "{:?}", t.names());
}
#[test]
fn timers_run_and_change() {
    let mut t = open("Timer");
    t.click("Fan off");
    t.click("Start");
    assert_eq!(last(&mut t, "timer_run"), json!({ "id": 2, "action": "start" }));
    set(&mut t, "Interval", "0:20:00");
    assert_eq!(last(&mut t, "timer_modify"), json!({ "id": 2, "interval_ms": 1_200_000 }));
    // What it does stands beside it, and leads to its own event.
    assert!(t.sees("When it expires") && t.sees("Turn Fan OFF") && !t.sees("When it is started"));
    t.click("Open in Programming: When it expires");
    let ids: Vec<i64> = t.world().sent.iter().filter_map(|m| if let Msg::OpenScript { event, .. } = m { Some(event.event) } else { None }).collect();
    assert_eq!(ids, [100_002]);
    // Name and interval in one window; a copy has a name already.
    t.click("Add timer");
    enter(&mut t, "Name", "Hall Light");
    enter(&mut t, "Interval", "ten");
    assert!(t.sees("Write the interval as hours:minutes:seconds, from 0:00:01 to 99:59:59"));
    enter(&mut t, "Interval", "0:10:00");
    t.key(Key::Enter);
    assert_eq!(last(&mut t, "timer_add"), json!({ "name": "Hall Light", "interval_ms": 600_000, "repeating": false }));
}
#[test]
fn a_variable_is_added_and_set() {
    let mut t = open("Variables");
    t.click("Party Volume");
    set(&mut t, "Value", "50");
    assert_eq!(last(&mut t, "variable_set"), json!({ "variable_id": 1001, "value": "50" }));
    t.click("Add variable");
    // Its type can never be changed, so Enter does nothing before one is picked.
    t.fill("Variable name", "Vacation");
    assert!(t.calls("agents", "variable_add").is_empty() && t.sees("Pick its type: it stays what it is"));
    t.click("Boolean");
    t.fill("Variable name", "Vacation");
    assert_eq!(last(&mut t, "variable_add"), json!({ "name": "Vacation", "type": 4, "value": "0", "description": "" }));
}
#[test]
fn macros_add_and_run() {
    let mut t = open("Macros");
    t.click("Add macro");
    typed(&mut t, "Party time");
    assert_eq!(t.calls("find", "macro_add"), [json!({ "name": "Party time" })]);
    t.click("All off downstairs");
    assert!(t.sees("Script") && t.sees("If Away is True") && t.sees("Send ROOM_OFF to Den") && t.sees("Activate Lighting Scene \"Goodnight\" (off)") && t.sees("Used in Programming"));
    t.click("Run");
    assert_eq!(last(&mut t, "macro_run"), json!({ "id": 1 }));
}
#[test]
fn a_button_goes_away_and_a_screen_after_a_question() {
    let mut t = open("Custom Buttons");
    t.click("Moods");
    t.fill("Button 2", " ");
    assert_eq!(last(&mut t, "button_screen_set")["buttons"], json!(["Movie", "", "Game day", "", "", ""]));
    t.click("Remove");
    assert!(t.sees("Remove Moods?") && t.calls("agents", "button_screen_remove").is_empty());
    t.click_nth("Remove", 1);
    assert_eq!(last(&mut t, "button_screen_remove")["id"], 2);
}
#[test]
fn programming_of_a_button_opens_its_script() {
    let mut t = open("Custom Buttons");
    t.click("Moods");
    t.click("Open in Programming: button 3");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::OpenScript { event, .. } if event.device == 41 && event.event == 31206)));
}
#[test]
fn history_searches_only_when_asked() {
    let mut t = open("History");
    assert!(!t.asked("agents", "history_query"));
    t.click("Query History");
    assert!(t.sees("1 event"));
    t.click("Get Next");
    assert_eq!(last(&mut t, "history_query")["offset"], 200);
}
#[test]
fn keeping_less_history_is_asked_about() {
    let mut t = open("History");
    t.click("Configuration");
    t.fill("History Storage Window", "7");
    assert!(t.sees("Keep less history?") && t.calls("agents", "history_set").is_empty());
}
#[test]
fn a_change_the_controller_did_not_take_is_said() {
    let mut t = open("Backup");
    t.click("Scheduled Backups");
    assert!(t.sees("The controller still shows the old day."));
    assert!(t.world().undo.next_undo().is_none());
}
#[test]
fn a_password_goes_out_once_and_never_shows() {
    let mut t = open("Identity");
    t.click("Add User");
    // The cursor stands in the first field.
    t.h.event(egui::Event::Text("jordan".into())); t.settle();
    t.fill("Password", "made-up");
    // Typed once only: the window says what is missing and sends nothing.
    assert!(t.sees("Type the same password twice"));
    t.fill("Password again", "made-up");
    assert_eq!(last(&mut t, "user_add"), json!({ "username": "jordan", "password": "made-up" }));
    assert!(!t.sees("made-up"));
}
#[test]
fn small_settings_and_actions() {
    let mut t = open("UI Configuration");
    t.click_nth("History", 1);
    t.click("Show History Experience");
    assert_eq!(last(&mut t, "setting_set"), json!({ "key": "ui.show_history", "value": true }));
    t.click("Weather Watch");
    t.click("Actions");
    t.click("Check now");
    assert_eq!(last(&mut t, "agent_action"), json!({ "id": 47, "command": "CheckNow" }));
}
#[test]
fn agents_are_added_from_the_controller_and_from_the_library() {
    let mut t = open("Backup");
    t.click("Add...");
    t.click_nth("Find an agent", 1);
    t.h.event(egui::Event::Text("remote".into()));
    t.settle();
    t.click("Remote Access");
    t.click("Add");
    assert_eq!(last(&mut t, "agent_add"), json!({ "name": "Remote Access", "file": "control4_agent_remoteaccess.c4i" }));
    t.click("Add...");
    t.click("Local");
    t.click("Sun Tracker");
    t.click("Add");
    t.settle();
    assert_eq!(t.calls("drivers", "install")[0]["file"], "sun_tracker.c4z");
    assert_eq!(last(&mut t, "agent_add"), json!({ "name": "Sun Tracker", "file": "sun_tracker.c4z" }));
}
#[test]
fn what_can_stop_the_controller_is_said_before() {
    let mut r = tape();
    for a in r.answers.iter_mut().filter(|a| a.op == "list") { a.ok.as_mut().unwrap()["agents"].as_array_mut().unwrap().retain(|a| a["name"] != "History") }
    let mut t = Bench::sized(ui_agents::module(), r, 1400.0, 1300.0);
    t.settle();
    t.click("Add...");
    t.click("History");
    assert!(t.sees("If History was removed since the controller last started, restart the controller first. Added back without a restart, it stops the controller until somebody restarts it."));
    t.click("Add");
    assert_eq!(last(&mut t, "agent_add")["confirm"], true);
}
#[test]
fn an_announcement_is_played() {
    let mut t = open("Announcements");
    t.click("Someone at the gate");
    t.click("Play now");
    assert_eq!(last(&mut t, "announcement_run"), json!({ "id": 2 }));
}
#[test]
fn an_announcement_is_made_and_changed() {
    let mut t = open("Announcements");
    t.click("Add announcement");
    typed(&mut t, "School bus");
    assert_eq!(last(&mut t, "announcement_save"), json!({ "name": "School bus" }));
    t.click("Dinner is ready");
    t.fill("Text", "Come and eat");
    assert_eq!(last(&mut t, "announcement_save"), json!({ "id": 1, "text": "Come and eat" }));
    t.fill("Volume in Kitchen", "45");
    assert_eq!(last(&mut t, "announcement_save"), json!({ "id": 1, "rooms": [{ "id": 30, "volume": 45 }, { "id": 31, "volume": null }] }));
    t.click("Take Kitchen out");
    assert_eq!(last(&mut t, "announcement_save"), json!({ "id": 1, "rooms": [{ "id": 31, "volume": null }] }));
    t.fill("Start Delay", "1.5");
    assert_eq!(last(&mut t, "announcement_save"), json!({ "id": 1, "start_delay_ms": 1500 }));
}
#[test]
fn sounds_come_from_this_computer() {
    let dir = files();
    let mut t = open("Announcements");
    t.click("Sounds and pictures");
    t.click("Add a sound or picture");
    t.wait_for("bell.wav");
    assert!(t.sees("bell.wav") && !t.sees("notes.txt"), "only what an announcement can use");
    t.click("bell.wav");
    t.click("Add");
    assert_eq!(last(&mut t, "announcement_file_add"), json!({ "path": dir.join("bell.wav"), "replace": false }));
    t.click("chime.wav");
    t.click("Delete");
    assert!(t.sees("It is deleted on the controller, and these announcements lose it: Dinner is ready, Someone at the gate. This cannot be undone."));
}
#[test]
fn a_room_wakes_at_a_time() {
    let mut t = open("Wake/Sleep");
    t.fill("Wake Time", "6:45");
    assert_eq!(last(&mut t, "wake_save"), json!({ "id": 1, "hour": 6, "minute": 45 }));
    t.click("Sat");
    assert_eq!(last(&mut t, "wake_save"), json!({ "id": 1, "days": ["mon", "tue", "wed", "thu", "fri", "sat"] }));
    t.click("Enabled");
    assert_eq!(last(&mut t, "wake_switch"), json!({ "id": 1, "on": true }));
    t.click("Add room");
    t.click("Choose a room");
    t.click_nth("Theater", 0);
    t.click("Add");
    assert_eq!(last(&mut t, "wake_save"), json!({ "room_id": 31 }));
}
#[test]
fn a_message_reads_with_the_name_of_its_variable() {
    let mut t = open("Push Notification");
    assert!(t.sees("The gate is open. Guests: [Guest Mode]"), "{:?}", t.names());
    t.fill("Subject", "Gate open");
    assert_eq!(last(&mut t, "message_save"), json!({ "kind": "push", "id": 3, "subject": "Gate open" }));
    t.click("Send Push Notification");
    assert!(t.sees("Send \"Gate open\" now?") && t.calls("agents", "message_send").is_empty());
    t.click("Send");
    assert_eq!(last(&mut t, "message_send"), json!({ "kind": "push", "id": 3 }));
    t.click("Email Notification");
    t.click("Add email");
    enter(&mut t, "Name", "Water leak");
    enter(&mut t, "To", "nobody");
    t.click("Add");
    assert!(t.calls("agents", "message_save").iter().all(|c| c["kind"] != "email"), "not without an address");
    enter(&mut t, "To", "home@example.com");
    t.click("Add");
    assert_eq!(last(&mut t, "message_save"), json!({ "kind": "email", "name": "Water leak", "to": "home@example.com" }));
}
#[test]
fn a_copy_takes_the_suggested_name() {
    let mut t = open("Media Scenes");
    let name = t.calls("agents", "media_scenes").len();
    assert!(name > 0);
    t.click("Copy Whole house");
    t.click("Copy");
    let c = last(&mut t, "media_scene_save");
    assert_eq!((c["copy_of"].is_i64(), &c["name"]), (true, &json!("Whole house copy")));
    t.click("Advanced Lighting");
    t.click("Dinner");
    t.click("Copy");
    t.click_nth("Copy", 1);
    assert_eq!(last(&mut t, "scene_duplicate"), json!({ "scene_id": 1, "name": "Dinner copy" }));
    t.click("Rename");
    t.click_nth("Rename", 1);
    assert!(t.calls("agents", "scene_rename").is_empty(), "the same name changes nothing");
}
#[test]
fn a_media_scene_links_rooms() {
    let mut t = open("Media Scenes");
    t.click("Volume in Theater");
    let c = last(&mut t, "media_scene_save");
    assert_eq!((&c["rooms"][1]["volume"], &c["rooms"][0]["start_volume"]), (&json!(true), &json!(25)));
    t.fill("Initial Volume in Kitchen", "40");
    assert_eq!(last(&mut t, "media_scene_save")["rooms"][0]["start_volume"], 40);
    t.click("Activate");
    assert_eq!(last(&mut t, "media_scene_run"), json!({ "id": 1, "on": true }));
}
#[test]
fn what_plays_is_changed_in_place() {
    let mut t = open("Media Sessions");
    assert!(t.sees("Blue in Green") && t.sees("Miles Davis, Music Player"));
    t.click("Muted, All rooms");
    assert_eq!(last(&mut t, "session_set"), json!({ "session_id": 1003, "muted": true }));
    t.click("Muted, Kitchen");
    assert_eq!(t.calls("navigator", "mute").last(), Some(&json!({ "room": 30, "on": true })));
    // The theater only knows louder and quieter, and has no mute.
    assert!(!t.sees("Muted, Theater"));
    t.click("Louder");
    assert_eq!(t.calls("navigator", "volume").last(), Some(&json!({ "room": 31, "step": "up" })));
    t.click("Stop in Theater");
    assert_eq!(last(&mut t, "session_set"), json!({ "session_id": 1003, "room_id": 31, "plays": false }));
    t.click("Add a room");
    t.click("Attic");
    assert_eq!(last(&mut t, "session_set"), json!({ "session_id": 1003, "room_id": 40, "plays": true }));
    t.click("Turn off");
    assert_eq!(last(&mut t, "sessions_off"), json!({ "session_id": 1003 }));
    t.click("Turn all rooms off");
    t.click_nth("Turn off", 1);
    assert_eq!(last(&mut t, "sessions_off"), json!({}));
}
#[test]
fn services_keep_the_order_of_the_menu() {
    let mut t = open("Guest Services");
    t.click("Taxi");
    t.click(&kit::keys::named("Further up in the menu (Alt+Up)"));
    assert_eq!(last(&mut t, "service_order"), json!({ "ids": [2, 1] }));
    t.fill("Reset Delay", "30");
    assert_eq!(last(&mut t, "service_save"), json!({ "id": 2, "reset_minutes": 30 }));
}
#[test]
fn an_intercom_group_takes_devices_in_their_order() {
    let mut t = open("Communication");
    set(&mut t, "Answer Timeout", "60");
    assert_eq!(last(&mut t, "intercom_ring_set"), json!({ "seconds": 60 }));
    set(&mut t, "Answer Timeout", "5");
    assert_eq!(t.calls("agents", "intercom_ring_set").len(), 1, "too short");
    t.click("Intercom Groups");
    assert!(t.sees("This group always has every device. It cannot be changed."));
    t.click("Upstairs");
    t.click("Add a device");
    t.click("Front Door Intercom");
    assert_eq!(last(&mut t, "intercom_group_save"), json!({ "id": 1, "members": [50, 51] }));
    t.click("Take Hall Touch Screen out");
    assert_eq!(last(&mut t, "intercom_group_save"), json!({ "id": 1, "members": [] }));
    // What calls the group is named before it goes (his list, line 21): a script does not look for it after Undo.
    t.click("Delete Upstairs");
    assert!(t.calls("agents", "intercom_group_remove").is_empty() && t.sees("Delete Upstairs?"));
    assert_eq!(last(&mut t, "uses"), json!({ "agent": 40, "id": 1, "name": "Upstairs" }));
    t.click("Delete");
    assert_eq!(last(&mut t, "intercom_group_remove"), json!({ "id": 1 }));
}
#[test]
fn a_door_station_of_another_maker_goes_only_after_a_question() {
    let mut t = open("Communication");
    t.click("External Devices");
    t.fill("Second button", "Light");
    assert_eq!(last(&mut t, "intercom_device_save"), json!({ "id": 101001, "button_2": "Light" }));
    t.click("Add device");
    // The form behind the dialog has fields of the same names: the last one is the dialog's.
    for (name, text) in [("Name", "Garage"), ("SIP address", "garage@10.0.0.8")] {
        assert_eq!(t.calls("agents", "intercom_device_save").len(), 1, "not before it has both");
        let n = t.h.query_all_by_label(name).count() - 1;
        t.click_nth(name, n);
        typed(&mut t, text);
        t.settle();
    }
    assert_eq!(last(&mut t, "intercom_device_save"), json!({ "name": "Garage", "address": "garage@10.0.0.8", "password": "", "door_station": true }));
    t.click("Delete Garden gate");
    assert!(t.calls("agents", "intercom_device_remove").is_empty());
    t.click("Delete");
    assert_eq!(last(&mut t, "intercom_device_remove"), json!({ "id": 101001 }));
}
#[test]
fn access_takes_a_code_of_four_digits() {
    let mut t = open("Access");
    t.fill("Access Code", "12a4");
    assert!(t.calls("agents", "access_code_set").is_empty() && t.sees("The code has four digits."));
    t.fill("Access Code", "1234");
    assert_eq!(last(&mut t, "access_code_set"), json!({ "code": "1234" }));
    t.fill("Screen Lock Timeout", "10");
    assert_eq!(last(&mut t, "access_set"), json!({ "key": "lock_minutes", "value": 10 }));
}
#[test]
fn favorites_go_to_every_room_only_after_a_question() {
    let mut t = open("UI Configuration");
    t.click("Favorites");
    t.click("Watch");
    t.click("Lighting");
    t.click("Add Experience Favorites");
    assert!(t.sees("Add these favorites to every room?") && t.calls("agents", "favorites").is_empty());
    t.click("Add");
    assert_eq!(last(&mut t, "favorites"), json!({ "add": ["lights", "watch"] }));
}
#[test]
fn a_scene_from_a_file_asks_for_the_light_it_does_not_know() {
    let dir = files();
    let mut t = open("Advanced Lighting");
    t.click_nth("More", 1);
    t.click("Import Scenes...");
    t.wait_for("Lights.scenes");
    t.click("Lights.scenes");
    t.click("Open");
    t.settle();
    assert!(t.sees("From the project Beach House") && t.sees("Den > Lamp"));
    t.click("Import");
    assert!(t.calls("agents", "scene_import").is_empty(), "a light is still open");
    t.click("Choose a load");
    t.click("Step Lights");
    t.click("Import");
    assert_eq!(last(&mut t, "scene_import"), json!({ "path": dir.join("Lights.scenes"), "scenes": ["Dinner"], "names": { "Dinner": "Dinner 2" }, "lights": { "Kitchen > Ceiling Lights": 225, "Den > Lamp": 242 } }));
}
#[test]
fn a_light_follows_its_preset_and_undo_puts_the_level_back() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.click("Ceiling Lights");
    pick(&mut t, "Brightness Preset");
    t.click_nth("On", 0);
    assert_eq!(last(&mut t, "scene_apply")["set"], json!({ "level_preset_id": 1 }));
    let w = t.world();
    let ops = w.ops.clone();
    w.undo.undo(&ops);
    t.settle();
    assert_eq!(last(&mut t, "scene_apply")["set"], json!({ "level": 40 }));
}
#[test]
fn a_switch_is_on_or_off_and_a_fan_has_speeds() {
    let mut t = open("Advanced Lighting");
    t.click("Movie Night");
    t.click("Step Lights");
    assert!(!t.sees("Brightness Rate, Step Lights") && !t.sees("Color Enabled"));
    pick(&mut t, "Level");
    t.click("Off");
    assert_eq!(last(&mut t, "scene_apply"), json!({ "scene_id": 4, "device_ids": [242], "element": 0, "set": { "level": 0 } }));
    t.click("Ceiling Fan");
    assert!(!t.sees("Flash"));
    pick(&mut t, "Level");
    t.click("High");
    assert_eq!(last(&mut t, "scene_apply"), json!({ "scene_id": 4, "device_ids": [243], "element": 0, "set": { "level": 4 } }));
}
#[test]
fn a_scene_is_shown_and_hidden_room_by_room() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.click("Rooms");
    assert!(t.sees("Shown in 1 of 3 rooms") && t.sees("Main, 2 loads") && t.sees("Top, 1 load"));
    t.click("Shown in Attic");
    assert_eq!(last(&mut t, "scene_rooms_set"), json!({ "scene_id": 1, "rooms": [40], "shown": true }));
    t.click("Show in all");
    assert_eq!(last(&mut t, "scene_rooms_set"), json!({ "scene_id": 1, "rooms": [31, 40], "shown": true }));
    t.click("Hide in all");
    assert_eq!(last(&mut t, "scene_rooms_set"), json!({ "scene_id": 1, "rooms": [30], "shown": false }));
}
#[test]
fn a_light_leaves_a_scene_without_a_question() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.click("Ceiling Lights");
    t.h.key_press_modifiers(egui::Modifiers::SHIFT, Key::ArrowDown);
    t.settle();
    t.click("Remove");
    assert_eq!(last(&mut t, "scene_member_remove"), json!({ "scene_id": 1, "device_ids": [225, 226] }));
}
#[test]
fn a_macro_gets_another_name() {
    let mut t = open("Macros");
    t.right_click("All off downstairs");
    t.click("Rename...");
    typed(&mut t, "Everything off");
    assert_eq!(t.calls("find", "macro_rename"), [json!({ "id": 1, "to": "Everything off" })]);
}
#[test]
fn a_mixed_value_takes_only_a_number() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.click("Ceiling Lights");
    t.h.key_press_modifiers(egui::Modifiers::SHIFT, Key::ArrowDown);
    t.settle();
    set(&mut t, "Level", "abc");
    assert!(t.calls("agents", "scene_apply").is_empty() && t.sees("That needs a number up to 100."));
}
#[test]
fn nothing_goes_online_before_search() {
    let mut t = open("Backup");
    t.click("Add...");
    t.click("Online");
    assert!(!t.asked("drivers", "online_search"));
}
#[test]
fn an_agent_is_removed_after_a_question_and_core_ones_stay() {
    let mut t = open("Macros");
    t.click("Remove...");
    assert!(t.sees("Remove Macros?"));
    t.click("Remove");
    assert_eq!(last(&mut t, "agent_remove"), json!({ "id": 43, "confirm": true }));
    t.click("Color");
    t.click("Remove...");
    assert!(!t.sees("Remove Color?"), "it belongs to the controller");
}
/// The judge's "Add Preset": a click used to send the bare command, with no place for a name or a value.
#[test]
fn an_action_asks_for_its_values_and_shows_what_the_agent_answers() {
    let rec = tape().on("agents", "agent_action", |a| Ok(json!({ "id": a["id"], "command": a["command"], "name": "Add City", "sent": true, "output": "Cities: Springfield, Shelbyville" })));
    let mut t = Bench::sized(ui_agents::module(), rec, 1400.0, 1300.0);
    t.settle();
    t.click("Weather Watch");
    t.click("Actions");
    t.click("Add City...");
    // Nothing is sent before the values are there, and the window says which one is missing.
    assert!(t.sees("\"Name\" is empty. Fill it in first.") && t.calls("agents", "agent_action").is_empty());
    enter(&mut t, "Name", "Shelbyville");
    enter(&mut t, "Every", "500");
    assert!(t.sees("\"Every\" needs a whole number from 5 to 120."));
    t.fill("Every", "30");
    assert_eq!(last(&mut t, "agent_action"), json!({ "id": 47, "command": "AddCity", "params": { "NAME": "Shelbyville", "EVERY": "30" } }));
    assert!(t.sees("Add City: what the agent answered") && t.sees("Cities: Springfield, Shelbyville"));
    // One without values goes at once, as before.
    t.click("Check now");
    assert_eq!(last(&mut t, "agent_action"), json!({ "id": 47, "command": "CheckNow" }));
}
/// A wrong number used to go back to the old value without a word.
#[test]
fn a_wrong_number_gets_a_sentence_and_nothing_is_sent() {
    let mut t = open("Weather Watch");
    t.click("Properties");
    t.fill("Check Every", "500");
    assert!(t.sees("\"500\" was not saved: from 5 to 120.") && t.calls("agents", "property_set").is_empty());
    t.fill("Check Every", "30");
    assert_eq!(last(&mut t, "property_set"), json!({ "id": 47, "name": "Check Every", "value": "30" }));
}
/// A name is saved when the field is left, also when that is by a click on another menu: it used to be lost, or it could
/// have gone to the other one.
#[test]
fn a_typed_name_goes_to_the_menu_it_was_typed_for() {
    let menu = |id: i64, name: &str| json!({ "id": id, "room_id": 31, "room": "Theater", "name": name, "buttons": [{ "id": 31000 + id * 100 + 2, "slot": 1, "name": "Movie" }] });
    let rec = tape().on("agents", "button_screens", move |_| Ok(json!({ "agent_id": 41, "buttons_per_screen": 6, "rooms": [{ "id": 31, "name": "Theater" }], "screens": [menu(2, "Moods"), menu(3, "Film")] })));
    let mut t = Bench::sized(ui_agents::module(), rec, 1400.0, 1300.0);
    t.settle();
    t.click("Custom Buttons");
    t.click("Moods");
    enter(&mut t, "Button 4", "Credits");
    t.click("Film");
    assert_eq!(t.calls("agents", "button_screen_set"), [json!({ "id": 2, "room_id": 31, "name": "Moods", "buttons": ["Movie", "", "", "Credits", "", ""] })]);
    // An empty name is not a name, and says so.
    // The first "Menu Name" is the heading of the list.
    t.click_nth("Menu Name", 1);
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A); t.h.step();
    typed(&mut t, " ");

    assert!(t.sees("Give the menu a name. Nothing was changed.") && t.calls("agents", "button_screen_set").len() == 1);
}
/// "Find an agent" knows the words of the pages, and says by which one it found the agent.
#[test]
fn an_agent_is_found_by_a_word_of_its_page() {
    let mut t = open("Backup");
    t.fill("Find an agent", "sunset");
    assert!(t.sees("Scheduler: sunset") && !t.sees("Timer"));
    t.fill("Find an agent", "brightness rate");
    assert!(t.sees("Advanced Lighting: Brightness Rate"));
    t.fill("Find an agent", "zebra");
    assert!(t.sees("No agent fits. Look in Add."));
}
/// The page opens with the agent of the last time, the first time with Advanced Lighting.
#[test]
fn the_page_opens_where_the_work_was() {
    let mut t = Bench::sized(ui_agents::module(), tape(), 1400.0, 1300.0);
    t.settle();
    assert!(t.sees("Dinner") && t.sees("Loads"));
    t.click("Timer");
    let kept = std::mem::take(&mut t.world().settings);
    assert_eq!(kept.get("agents.last").and_then(|v| v.as_str()), Some("control4_agent_timer.c4i"));
}
/// Shown in a room: a room that does not answer the controller gets no switch, and the page says why.
#[test]
fn a_room_that_does_not_answer_is_said_so() {
    let why = "Attic does not answer when asked for the lighting scenes. A room that is added in System Design works.";
    let rec = tape().on("agents", "scene_rooms", move |_| Ok(json!({ "silent": why, "rooms": [{ "id": 30, "name": "Kitchen", "floor": "Main", "shown": true, "answers": true, "lights": 2 }, { "id": 31, "name": "Theater", "floor": "Main", "shown": false, "answers": true, "lights": 0 }, { "id": 40, "name": "Attic", "floor": "Top", "shown": null, "answers": false, "lights": 1 }] })));
    let mut t = Bench::sized(ui_agents::module(), rec, 1400.0, 1300.0);
    t.settle();
    t.click("Advanced Lighting");
    t.click("Dinner");
    t.click("Rooms");
    assert!(t.sees(why) && t.sees("Shown in 1 of 2 rooms; 1 room does not answer") && t.sees("Top, 1 load, does not answer"));
    // "All" means all that can be asked: the silent room is left out of the call.
    t.click("Show in all");
    assert_eq!(last(&mut t, "scene_rooms_set"), json!({ "scene_id": 1, "rooms": [31], "shown": true }));
}
/// A click beside a window used to close it and throw away what was typed.
#[test]
fn a_click_beside_a_window_leaves_it_open() {
    let mut t = open("Variables");
    t.click("Add variable");
    enter(&mut t, "Variable name", "Guest mode");
    // Below, left and right of it, and close to it.
    for p in [egui::pos2(40.0, 1250.0), egui::pos2(120.0, 640.0), egui::pos2(400.0, 640.0), egui::pos2(1000.0, 640.0), egui::pos2(1350.0, 640.0)] { for down in [true, false] { t.h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: down, modifiers: Default::default() }); t.h.step(); } t.settle(); }
    assert!(t.sees("Add a variable") && t.sees("Guest mode"), "the window and the name are still there");
    // Its own Cancel closes it.
    t.click("Cancel");
    assert!(!t.sees("Add a variable"));
    // And so do the X in its corner and Esc.
    t.click("Add variable");
    assert!(t.sees("Add a variable"));
    t.click("Close");
    assert!(!t.sees("Add a variable"), "the X closes it");
    t.click("Add variable");
    t.key(Key::Escape);
    assert!(!t.sees("Add a variable"), "Esc closes it");
}
/// The Color agent's presets could not be listed, made or changed: the page said they are encrypted.
#[test]
fn the_color_agent_lists_its_presets_and_changes_them_with_their_values() {
    let category = json!({ "name": "CATEGORY", "label": "Category", "type": "LIST", "default": "", "min": null, "max": null, "options": ["0 - Customer", "1 - Dealer"] });
    let number = json!({ "name": "ID", "label": "ID", "type": "RANGED_INTEGER", "default": "1", "min": 1.0, "max": 100000.0, "options": [] });
    let actions = json!([{ "name": "Delete Preset", "command": "DELETE_PRESET", "params": [number, category] }, { "name": "List Presets", "command": "LIST_PRESETS", "params": [] }]);
    let rec = tape()
        .on("agents", "agent", move |_| Ok(json!({ "id": 11, "name": "Color", "driver": "control4_agent_color.c4z", "version": "30", "sections": [], "properties": [], "actions": actions, "raw_state": "", "stored": [] })))
        .on("agents", "color_presets", |_| Ok(json!({ "agent_id": 11, "presets": [
            { "id": 1, "position": 1, "name": "Morning", "cut": false, "category": "Default", "space": "CCT", "x": 0.317, "y": 0.327, "rgb": null, "kelvin": 6280 },
            { "id": 12, "position": 2, "name": "Warm Dinner", "cut": true, "category": "Dealer", "space": "RGB", "x": 0.66, "y": 0.32, "rgb": "255,80,20", "kelvin": null }] })))
        .on("agents", "agent_action", |_| Err(AreaError::internal("Delete Preset: Color refused it (its answer is 502). Nothing was changed.")));
    let mut t = Bench::sized(ui_agents::module(), rec, 1400.0, 1300.0);
    t.settle();
    t.click("Color");
    assert!(t.sees("Morning") && t.sees("Warm Dinner...") && t.sees("White, 6280 K") && t.sees("Color 255,80,20"), "{:?}", t.names());
    t.click("Warm Dinner...");
    t.click("Delete");
    // The question names it. The number and the category of the selected preset are filled in already.
    assert!(t.sees("Delete Warm Dinner...?") && t.calls("agents", "agent_action").is_empty());
    t.click_nth("Delete", 1);
    assert_eq!(last(&mut t, "agent_action"), json!({ "id": 11, "command": "DELETE_PRESET", "params": { "ID": "12", "CATEGORY": "1 - Dealer" } }));
    // The agent said no (any number but 0): that is told, with what to check.
    assert!(t.sees("Delete Preset: Color refused it (its answer is 502). Nothing was changed."));
}
/// Ctrl+Z after removing an agent used to try an older change of that agent, fail, and stay in the way for good.
#[test]
fn removing_an_agent_leaves_no_undo_step_that_would_fail() {
    let mut t = open("Weather Watch");
    t.click("Properties");
    t.fill("City", "Shelbyville");
    assert_eq!(t.world().undo.next_undo(), Some("City saved"));
    // Another agent goes: the change of Weather Watch can still be taken back.
    t.click("Macros");
    t.click("Remove...");
    assert!(!t.names().iter().any(|n| n.contains("cannot be undone any more either")));
    t.click("Remove");
    assert_eq!(t.world().undo.next_undo(), Some("City saved"));
    // Weather Watch itself goes. Its step stays until its op answers that the agent is gone; then it is dropped.
    t.click("Weather Watch");
    t.click("Remove...");
    t.click("Remove");
    assert_eq!(last(&mut t, "agent_remove")["id"], 47);
    assert_eq!(t.world().undo.next_undo(), Some("City saved"));
}
/// Typed values of `scene_apply`: which light, which field, what.
fn cells(t: &mut Bench) -> Vec<(i64, area::Value)> { t.calls("agents", "scene_apply").iter().map(|c| (c["device_ids"][0].as_i64().unwrap(), c["set"].clone())).collect() }
#[test]
fn levels_are_typed_right_in_the_table() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.click("Ceiling Lights");
    // A digit opens the level; Enter saves it and goes one row down.
    t.h.event(egui::Event::Text("30".into())); t.settle();
    assert!(t.sees("Level of Ceiling Lights"));
    t.key(Key::Enter);
    typed(&mut t, "70"); t.settle();
    assert_eq!(cells(&mut t)[..2], [(225, json!({ "level": 30 })), (226, json!({ "level": 70 }))]);
    // Undo is one step for each of them.
    assert!(t.world().undo.next_undo().unwrap().starts_with("change Level of"));
}
#[test]
fn a_wrong_level_keeps_the_cell_open_and_escape_leaves_it_as_it_was() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.click("Ceiling Lights");
    t.key(Key::F2);
    typed(&mut t, "140"); t.settle();
    assert!(t.sees("Level of Ceiling Lights") && t.sees("That needs a number up to 100."));
    typed(&mut t, "55"); t.settle();
    assert_eq!(cells(&mut t), [(225, json!({ "level": 55 }))]);
    t.key(Key::Escape);
    t.click("Ceiling Lights");
    t.key(Key::F2);
    t.h.event(egui::Event::Text("9".into())); t.settle();
    t.key(Key::Escape);
    assert!(!t.sees("Level of Ceiling Lights"));
    assert_eq!(cells(&mut t).len(), 1);
}
#[test]
fn one_typed_level_goes_to_every_selected_load() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.click("Ceiling Lights");
    t.h.key_press_modifiers(egui::Modifiers::SHIFT, Key::ArrowDown); t.settle();
    t.h.event(egui::Event::Text("25".into())); t.settle();
    t.key(Key::Enter);
    assert_eq!(cells(&mut t), [(225, json!({ "level": 25 })), (226, json!({ "level": 25 }))]);
    assert!(t.sees("2 loads saved") && !t.sees("Level of Ceiling Lights"));
}
#[test]
fn undo_right_after_enter_takes_the_typed_level_back() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.click("Ceiling Lights");
    t.h.event(egui::Event::Text("25".into())); t.settle();
    t.key(Key::Enter);
    let made = cells(&mut t);
    assert_eq!(made.len(), 1);
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z); t.settle();
    let now = cells(&mut t);
    assert_eq!((now.len(), now[1].0), (2, made[0].0), "{now:?}");
    // With something typed in the next cell the key belongs to that text.
    t.h.event(egui::Event::Text("3".into())); t.settle();
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z); t.settle();
    assert_eq!(cells(&mut t).len(), 2);
}
#[test]
fn a_switch_and_a_fan_open_their_list_in_the_table() {
    let mut t = open("Advanced Lighting");
    t.click("Movie Night");
    t.click("Ceiling Fan");
    t.key(Key::F2);
    t.click("High");
    assert_eq!(cells(&mut t), [(243, json!({ "level": 4 }))]);
    t.click("Step Lights");
    t.h.event(egui::Event::Text("0".into())); t.settle();
    t.key(Key::Enter);
    assert_eq!(cells(&mut t)[1], (242, json!({ "level": 0 })));
}
#[test]
fn lua_runs_inside_a_downloaded_agent() {
    let rec = tape().on("system", "run_lua", |a| Ok(json!({ "id": a["id"], "sent": true, "output": "42\n" })));
    let mut t = Bench::sized(ui_agents::module(), rec, 1400.0, 1300.0);
    t.settle();
    t.click("Backup");
    assert!(!t.sees("Lua"), "an agent of the controller has none");
    t.click("Weather Watch");
    t.click("Lua");
    t.click("Execute");
    assert!(t.calls("system", "run_lua").is_empty(), "there is nothing to run yet");
    t.click("Lua code");
    t.h.event(egui::Event::Text("print(42)".into())); t.settle();
    t.click("Execute");
    assert_eq!(t.calls("system", "run_lua"), [json!({ "id": 47, "code": "print(42)" })]);
    assert!(t.sees("42\n") || t.sees("42"));
}

#[test]
fn a_name_that_is_taken_stays_in_its_window() {
    let mut t = Bench::sized(ui_agents::module(), tape().on("agents", "scene_add", |a| if a["name"] == "Dinner" { Err(AreaError::conflict("There is already a scene called \"Dinner\".")) } else { Ok(json!({ "scene_id": 2, "name": a["name"] })) }), 1400.0, 1300.0);
    t.settle();
    t.click("Advanced Lighting");
    t.click("Add scene");
    typed(&mut t, "Dinner");
    t.settle();
    assert!(t.sees("Add a lighting scene") && t.sees("There is already a scene called \"Dinner\"."), "{:?}", t.names());
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A); t.h.step();
    typed(&mut t, "Dinner late");
    t.settle();
    assert_eq!(last(&mut t, "scene_add"), json!({ "name": "Dinner late" }));
    assert!(!t.sees("Add a lighting scene"));
}
#[test]
fn what_the_search_hides_is_not_open() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.fill("Find a scene", "zzz");
    assert!(t.sees("No scene selected"), "{:?}", t.names());
    t.key(Key::Delete);
    assert!(!t.sees("Delete Dinner?"));
    t.fill("Find a scene", "din");
    assert!(!t.sees("No scene selected"));
}

#[test]
fn several_touch_screens_change_together() {
    let mut t = open("UI Configuration");
    assert!(t.sees("Fit To Screen") && !t.sees("Hall Panel"), "the T5 has it on its own page");
    t.click("Fit To Screen");
    assert_eq!(last(&mut t, "touch_screen_set"), json!({ "id": 70, "set": { "photos.fittoscreen": "true" } }));
    t.click("Kitchen Panel");
    t.h.key_press_modifiers(egui::Modifiers::SHIFT, Key::ArrowDown);
    t.settle();
    assert!(t.sees("They differ") && t.sees("2 touch screens: a change goes to all of them"), "{:?}", t.names());
    t.click("Device Settings");
    pick(&mut t, "Return to Home After");
    t.click("5 minutes");
    let sent: Vec<_> = t.calls("agents", "touch_screen_set").iter().skip(1).cloned().collect();
    assert_eq!(sent, [json!({ "id": 70, "set": { "return_home": "300" } }), json!({ "id": 71, "set": { "return_home": "300" } })]);
    t.click("User");
    assert!(t.sees("Hall Panel"));
}
#[test]
fn photos_are_seen_and_deleted_together() {
    let mut t = open("Screen Saver");
    t.click("lake");
    assert_eq!(last(&mut t, "screensaver_photo"), json!({ "name": "lake_C41.jpg" }));
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    t.settle();
    t.click("Delete");
    assert!(t.sees("Delete 2 photos?"));
    t.click_nth("Delete", 1);
    assert_eq!(last(&mut t, "screensaver_photo_remove"), json!({ "names": ["lake_C41.jpg", "hills_C42.jpg"], }));
}
#[test]
fn an_event_is_deleted_from_the_calendar() {
    let mut t = open("Scheduler");
    t.click("Week");
    t.right_click("5:20 PM  Porch lights on");
    assert!(t.sees("Open in Programming") && t.sees("Edit..."), "{:?}", t.names());
    t.click("Delete...");
    assert!(t.sees("Delete Porch lights on?"), "{:?}", t.names());
}
#[test]
fn color_presets_are_put_in_order() {
    let rec = tape()
        .on("agents", "agent", |_| Ok(json!({ "id": 11, "name": "Color", "driver": "control4_agent_color.c4z", "version": "30", "sections": [], "properties": [], "actions": [], "raw_state": "", "stored": [] })))
        .on("agents", "color_presets", |_| Ok(json!({ "agent_id": 11, "presets": [{ "id": 1, "name": "Morning", "cut": false, "category": "Dealer", "kelvin": 6280 }, { "id": 12, "name": "Dinner", "cut": false, "category": "Dealer", "kelvin": 2700 }] })))
        .on("agents", "color_order", |a| Ok(a.clone()));
    let mut t = Bench::sized(ui_agents::module(), rec, 1400.0, 1300.0);
    t.settle();
    t.click("Color");
    t.click("Dinner");
    t.click("Up");
    assert_eq!(last(&mut t, "color_order"), json!({ "ids": [12, 1] }));
    // The last one cannot go further.
    t.click("Down");
    assert_eq!(t.calls("agents", "color_order").len(), 1);
}
/// These agents show their own page in the first tab, with the other tabs beside it.
fn with(name: &'static str, driver: &'static str) -> Bench {
    let rec = tape().on("agents", "agent", move |_| Ok(json!({ "id": 11, "name": name, "driver": driver, "version": "30", "sections": [], "properties": [], "actions": [], "raw_state": "", "stored": [] })));
    let mut t = Bench::sized(ui_agents::module(), rec, 1400.0, 1300.0);
    t.settle();
    t.click("Color");
    t
}
#[test]
fn a_doorbell_rings_where_it_should() {
    let mut t = with("Communication V2", "control4_communication_agent_v2.c4z");
    assert!(t.sees("Front Door") && t.sees("2 panels ring when the doorbell is pressed. A panel that is added to the project later rings too, until it is taken out here."), "{:?}", t.names());
    t.click("Take Hall Panel out");
    assert_eq!(last(&mut t, "doorbells_set"), json!({ "device_id": 310, "panels": [213] }));
    // For the whole house it is asked first.
    t.click("Enable Communication Agent");
    assert_eq!(t.calls("agents", "doorbells_set").len(), 1);
    t.click("Enable");
    assert_eq!(last(&mut t, "doorbells_set"), json!({ "on": true }));
}
#[test]
fn a_daylight_program_is_set_up_and_started() {
    let mut t = with("Daylight", "control4_agent_daylight.c4z");
    set(&mut t, "Evening", "2300");
    let sent = last(&mut t, "daylight_save");
    assert_eq!(sent, json!({ "id": 3, "white": { "evening": 2300 } }));
    // A time that cannot be read stays, with the reason under it.
    set(&mut t, "Sunrise Time", "early");
    assert!(t.sees("Write the time as 7:00 AM.") && t.calls("agents", "daylight_save").len() == 1);
    t.click("Start Program");
    assert_eq!(last(&mut t, "daylight_run"), json!({ "id": 3, "action": "start" }));
    t.click("Office");
    assert!(t.sees("Stop Program") && t.sees("Den > Cans") && !t.sees("Midday"));
    t.fill("Brightness of step 2", "35");
    assert_eq!(last(&mut t, "daylight_save"), json!({ "id": 4, "steps": [{ "time": "07:00", "brightness": 80, "white": 2700 }, { "time": "19:00", "brightness": 35, "white": 2400 }] }));
}
#[test]
fn a_keypad_button_leads_to_its_scene() {
    let mut t = open("Advanced Lighting");
    for press in [1, 3] {
        t.click("Backup");
        t.world().outbox.push(area::Msg::Other { to: "agents", what: "scene", data: json!({ "agent": 3, "binding": 12 + press }) });
        t.settle();
        assert_eq!(t.calls("agents", "scene").last().map(|c| c["scene_id"].clone()), Some(json!(4)));
    }
}

#[test]
fn enter_picks_once_in_a_list_and_closes_it() {
    let mut t = open("UI Configuration");
    t.click("Screensaver");
    pick(&mut t, "Mode");
    let had = t.calls("agents", "touch_screen_set").len();
    for _ in 0..2 { t.key(Key::ArrowDown); t.settle(); }
    t.key(Key::Enter);
    t.settle();
    let once = t.calls("agents", "touch_screen_set").len();
    assert_eq!(once, had + 1, "the first Enter saves the row under the mark");
    assert!(!egui::Popup::is_any_open(&t.h.ctx), "and the list is closed");
    t.key(Key::Enter);
    t.settle();
    assert_eq!(t.calls("agents", "touch_screen_set").len(), once, "a second Enter saves nothing else");
}
#[test]
fn a_button_that_toggles_a_scene_without_a_toggle_is_told() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    assert!(!t.sees("a second press does not turn it off"));
    t.click("Movie Night");
    assert!(t.sees("Theater > Keypad, Movie toggles this scene, but it has no Toggle Scene: a second press does not turn it off."));
    t.click("Create Custom");
    assert_eq!(last(&mut t, "scene_toggle_create"), json!({ "scene_id": 4 }));
    assert!(t.calls("agents", "scene_run").is_empty(), "no light moves");
}
#[test]
fn the_button_colors_go_to_all_scenes_with_the_keyboard() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.click("Scene settings");
    t.click("Apply To...");
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A); t.settle();
    t.key(Key::Enter); t.settle();
    assert!(last(&mut t, "scene_colors_put")["scene_ids"].as_array().unwrap().len() > 1);
}
#[test]
fn tab_into_the_interval_replaces_it() {
    let mut t = open("Timer");
    t.click("Add timer");
    t.h.event(egui::Event::Text("Porch".into())); t.settle();
    t.key(Key::Tab); t.settle();
    t.h.event(egui::Event::Text("0:10:00".into())); t.settle();
    t.key(Key::Enter); t.settle();
    assert_eq!(last(&mut t, "timer_add"), json!({ "name": "Porch", "interval_ms": 600_000, "repeating": false }));
}
#[test]
fn typing_goes_on_in_the_find_box_on_another_tab() {
    let mut t = open("Backup");
    t.click("Add...");
    t.click("Local");
    t.h.event(egui::Event::Text("Dayl".into())); t.settle();
    assert_eq!(t.calls("drivers", "search").last().unwrap()["q"], "Dayl");
}
#[test]
fn a_new_event_is_shown_in_the_calendar_it_was_made_in() {
    let mut t = open("Scheduler");
    t.click("Day");
    t.click("Add event");
    t.h.event(egui::Event::Text("Judge".into())); t.settle();
    t.key(Key::Enter); t.settle();
    assert_eq!(last(&mut t, "schedule_save")["name"], "Judge");
    assert!(!t.sees("Find an event"), "still the calendar, not the list");
}
#[test]
fn a_scene_shows_its_graphs() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.click("Graphs");
    assert!(t.sees("Graphs of Dinner"));
    t.key(Key::Enter); t.settle();
    assert!(!t.sees("Graphs of Dinner"));
}
#[test]
fn a_wrong_code_keeps_the_cursor_in_its_field() {
    let mut t = open("Access");
    set(&mut t, "Access Code", "12");
    assert!(t.sees("The code has four digits.") && t.calls("agents", "access_code_set").is_empty());
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A); t.h.step();
    typed(&mut t, "1234"); t.settle();
    assert_eq!(last(&mut t, "access_code_set"), json!({ "code": "1234" }));
}
#[test]
fn the_first_daylight_program_has_the_number_0() {
    let mut t = with("Daylight", "control4_agent_daylight.c4z");
    t.click("First Day");
    t.click("Start Program");
    assert_eq!(last(&mut t, "daylight_run"), json!({ "id": 0, "action": "start" }));
}
#[test]
fn another_page_opens_a_scene_by_its_name() {
    let mut t = open("Backup");
    t.world().outbox.push(Msg::Other { to: "agents", what: "scene", data: json!({ "name": "movie night" }) });
    t.settle();
    assert_eq!(last(&mut t, "scene")["scene_id"], 4);
}
#[test]
fn a_wrong_address_keeps_the_cursor_in_the_window() {
    let mut t = open("Email Notification");
    let had = t.calls("agents", "message_save").len();
    t.click("Add email");
    t.h.event(egui::Event::Text("Mail1".into())); t.settle();
    t.key(Key::Tab); t.settle();
    typed(&mut t, "nobody"); t.settle();
    assert_eq!(t.calls("agents", "message_save").len(), had);
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A); t.h.step();
    typed(&mut t, "a@example.com"); t.settle();
    assert_eq!(last(&mut t, "message_save"), json!({ "kind": "email", "name": "Mail1", "to": "a@example.com" }));
}
#[test]
fn a_wrong_time_of_a_step_keeps_the_cursor_in_its_field() {
    let mut t = with("Daylight", "control4_agent_daylight.c4z");
    t.click("Office");
    t.fill("Time of step 1", "99");
    assert!(t.sees("Write the time as 7:00 AM.") && t.calls("agents", "daylight_save").is_empty());
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A); t.h.step();
    typed(&mut t, "6:30 AM"); t.settle();
    assert_eq!(last(&mut t, "daylight_save")["steps"][0]["time"], "06:30");
    // The same for a number.
    t.fill("Brightness of step 1", "900");
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A); t.h.step();
    typed(&mut t, "55"); t.settle();
    assert_eq!(last(&mut t, "daylight_save")["steps"][0]["brightness"], 55);
}
#[test]
fn an_agent_under_the_other_tab_is_named() {
    let rec = tape().on("drivers", "search", |a| Ok(json!({ "results": if a["q"].as_str().is_some_and(|q| "sun tracker".contains(q)) { json!([{ "file": "sun_tracker.c4z", "name": "Sun Tracker", "manufacturer": "Example Drivers", "version": "7" }]) } else { json!([]) } })));
    let mut t = Bench::sized(ui_agents::module(), rec, 1400.0, 1300.0);
    t.settle();
    t.click("Add...");
    t.h.event(egui::Event::Text("sun tr".into())); t.settle();
    t.click("Also under Local: Sun Tracker");
    t.settle();
    t.key(Key::Enter); t.settle();
    assert_eq!(t.calls("drivers", "install")[0]["file"], "sun_tracker.c4z", "it is found there, and Enter adds it");
}
#[test]
fn the_same_name_goes_again_when_it_was_not_the_name() {
    let tries = std::sync::atomic::AtomicUsize::new(0);
    let rec = tape().on("agents", "scene_add", move |a| if tries.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 { Err(AreaError::not_confirmed("The agent did not answer.")) } else { Ok(json!({ "scene_id": 2, "name": a["name"] })) });
    let mut t = Bench::sized(ui_agents::module(), rec, 1400.0, 1300.0);
    t.settle();
    t.click("Advanced Lighting");
    t.click("Add scene");
    typed(&mut t, "Late"); t.settle();
    assert!(t.sees("The agent did not answer."));
    t.key(Key::Enter); t.settle();
    assert_eq!(t.calls("agents", "scene_add").len(), 2);
    assert!(!t.sees("Add a lighting scene"));
}

fn bench(rec: Recording, agent: &str) -> Bench { let mut t = Bench::sized(ui_agents::module(), rec, 1400.0, 1300.0); t.settle(); t.click(agent); t }
fn runs(t: &mut Bench, id: &str) -> bool { t.settle(); t.world().sent.iter().any(|m| matches!(m, Msg::Run(r) if r == id)) }

/// Loads in a scene and not in its toggle scene were only named.
#[test]
fn the_toggle_scene_gets_the_missing_loads_with_one_click() {
    let mut t = open("Advanced Lighting");
    t.click("Dinner");
    t.click("Add Loads");
    let there: Vec<i64> = t.calls("agents", "scene").iter().filter_map(|c| c["scene_id"].as_i64()).collect();
    assert!(there.contains(&1));
    assert!(t.sees("Also add them to its toggle scene Dinner (Toggle)"), "{:?}", t.names());
    t.click("Select all 5");
    t.click("Add 5 loads");
    let all: Vec<_> = t.calls("agents", "scene_members_add").iter().map(|c| (c["scene_id"].clone(), c["device_ids"].clone())).collect();
    assert_eq!(all.len(), 2, "{all:?}");
    assert_eq!((&all[0].0, &all[1].0), (&json!(1), &json!(2)));
    assert_eq!(all[0].1, all[1].1);
}
/// Presets of the Color agent could not be chosen in a scene.
#[test]
fn a_light_in_a_scene_takes_a_preset_of_the_color_agent() {
    let rec = tape().on("agents", "color_presets", |_| Ok(json!({ "presets": [{ "id": 5, "name": "Sunset", "cut": false, "kelvin": null, "rgb": "255,80,20" }, { "id": 6, "name": "Candle", "cut": false, "kelvin": 1200, "rgb": null }] })));
    let mut t = Bench::sized(ui_agents::module(), rec, 1400.0, 2200.0);
    t.settle();
    t.click("Advanced Lighting");
    t.click("Dinner");
    t.click("Ceiling Lights");
    // It stands under what fits into the pane.
    t.h.query_all_by_label("Color Preset").last().unwrap().scroll_to_me();
    t.settle();
    pick(&mut t, "Color Preset");
    assert!(t.sees("Sunset (Color agent)"), "{:?}", t.names());
    t.click("Sunset (Color agent)");
    assert_eq!(last(&mut t, "scene_apply")["set"], json!({ "color_preset": { "id": 5, "origin": 2 } }));
}
/// A program that was made for another house goes by the sun of that one.
#[test]
fn a_daylight_program_of_another_place_takes_that_of_the_project() {
    let rec = tape().on("agents", "agent", |_| Ok(json!({ "id": 11, "name": "Daylight", "driver": "control4_agent_daylight.c4z", "sections": [], "properties": [], "actions": [], "raw_state": "", "stored": [] })))
        .on("agents", "daylight", |_| Ok(json!({ "place": { "latitude": 40.5, "longitude": -111.9 }, "lights": [{ "id": 31, "name": "Den > Cans" }], "programs": [{ "id": 3, "name": "Living", "custom": false, "active": true, "devices": [31], "following": [31], "brightness_now": 62, "white_now": 3400, "elsewhere_km": 812.4, "address": "Springfield", "follow_sun": true, "sunrise": "07:00", "sunset": "19:00",
            "brightness": { "morning": 40, "midday": 100, "evening": 30 }, "white": { "morning": 2700, "midday": 5000, "evening": 2700 }, "led_on": "#00FF00", "led_off": "#FF0000" }] })))
        .on("navigator", "light_colors", |_| Ok(json!({ "colors": false, "whites": [2700, 5000] })));
    let mut t = bench(rec, "Color");
    assert!(t.sees("Now: 62%, 3400 K, 1 light follows it"), "{:?}", t.names());
    assert!(t.sees("The lights of this program can show whites from 2700 K to 5000 K."));
    assert!(t.sees("This program goes by the sun of another place, 812 km from the house of the project (Springfield)."));
    t.click("Use the place of the project");
    assert_eq!(last(&mut t, "daylight_save"), json!({ "id": 3, "latitude": "40.5", "longitude": "-111.9", "address": "" }));
}
#[test]
fn a_project_without_a_location_says_it_where_the_sun_is_needed() {
    let rec = tape().on("system", "project", |_| Ok(json!({ "data": { "latitude": "", "longitude": "", "timezone": "America/Denver" } }))).on("ovrc", "house", |_| Ok(json!({ "address": "1 Main St, Springfield" })));
    let mut t = bench(rec, "Scheduler");
    assert!(t.sees("OvrC knows it: 1 Main St, Springfield. Location offers it with one click."), "{:?}", t.names());
    t.click("Set the location");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::OpenItem { area: "system", id: 1 })));
}
/// Lines that send an email keep a copy of it. The page only said so.
#[test]
fn the_lines_that_send_an_email_get_its_new_text() {
    let rec = tape().on("agents", "messages", |_| Ok(json!({ "agent_id": 42, "kind": "email", "messages": [{ "kind": "email", "id": 2, "name": "Leak", "to": "pat@example.com", "subject": "Leak", "text": "Water!" }] })))
        .on("agents", "uses", |_| Ok(json!({ "lines": [{ "device": 300, "event": 7, "step": 4, "on": "Remote", "text": "" }, { "device": 301, "event": 1, "step": 2, "on": "Sensor", "text": "" }], "own_scripts": [], "wires": [], "lines_stay": true })))
        .on("programming", "update_step", |a| Ok(json!({ "undo": [{ "op": "restore", "args": { "device": a["device"], "event": a["event"], "script": [] } }] })))
        .on("programming", "restore", |a| Ok(a.clone()))
        .on("tools", "account_state", |_| Ok(json!({ "registered": "no", "servers": "yes" })))
        .on("ovrc", "house", |_| Ok(json!({ "owner": [{ "key": "email", "project": "", "ovrc": "owner@example.com" }] })));
    let mut t = bench(rec, "Email Notification");
    t.click("Update these 2 lines");
    let sent = t.calls("programming", "update_step");
    assert_eq!(sent, [json!({ "device": 300, "event": 7, "step": 4, "action": { "device": 42, "key": "email.send", "values": { "email": "2" } } }), json!({ "device": 301, "event": 1, "step": 2, "action": { "device": 42, "key": "email.send", "values": { "email": "2" } } })]);
    assert_eq!(t.world().undo.next_undo(), Some("2 script lines send Leak as it is now"));
    let w = t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); t.settle();
    assert_eq!(t.calls("programming", "restore").iter().map(|c| c["device"].clone()).collect::<Vec<_>>(), [json!(301), json!(300)]);
    // Why nothing is sent stands there, with the way on.
    assert!(t.sees("This controller is not registered with Control4, so nothing can be sent."));
    t.click("Open Account Services");
    assert!(runs(&mut t, "tools.account_services"));
    // The addresses that are known already are one click away.
    t.click("Add a known address");
    t.click("owner@example.com");
    assert_eq!(last(&mut t, "message_save"), json!({ "kind": "email", "id": 2, "to": "pat@example.com,owner@example.com" }));
}
#[test]
fn a_door_station_that_moved_is_told_and_its_new_address_taken() {
    let rec = tape().on("net", "devices", |_| Ok(json!({ "devices": [{ "id": 1, "ip": "10.0.0.77", "mark": "", "name": "Gate", "maker": "2N", "kind": "doorstation" }] })))
        .on("net", "project_check", |a| Ok(json!({ "lines": [{ "device_id": a["entries"][0]["device_id"], "result": "moved", "now": "10.0.0.77" }] })))
        .on("net", "sip_test", |_| Ok(json!({ "good": false, "text": "The server is there. Type a user name and a password to test the sign-in.", "steps": [{ "ok": true }] })));
    let mut t = bench(rec, "Communication");
    t.click("External Devices");
    t.click("Use 10.0.0.77");
    let sent = last(&mut t, "intercom_device_save");
    assert!(sent["address"].as_str().unwrap().ends_with("@10.0.0.77") && !sent["address"].as_str().unwrap().starts_with('@'), "{sent}");
    t.click("Does it speak SIP?");
    assert!(t.sees("The server is there. Type a user name and a password to test the sign-in."));
    t.click("Add device");
    t.click("Choose from the network scan");
    t.click("Gate, 2N");
    assert!(t.h.query_all_by_label("SIP address").any(|n| n.accesskit_node().value().is_some_and(|v| v == "@10.0.0.77")), "the user name is typed before it");
}
/// Deleting a user did not say that a touch screen is set to them.
#[test]
fn a_user_is_deleted_with_the_screens_that_are_set_to_them() {
    let rec = tape().on("agents", "touch_screens", |_| Ok(json!({ "screens": [{ "id": 70, "name": "Panel", "room": "Kitchen", "now": { "user": "guest" } }, { "id": 71, "name": "Panel", "room": "Den", "now": { "user": "default" } }] }))).on("tools", "account_state", |_| Ok(json!({ "registered": "yes", "servers": "yes" })));
    let mut t = bench(rec, "Identity");
    assert!(!t.sees("Open Account Services"), "a registered controller gets no warning");
    t.click("Guest");
    t.click("Delete User");
    assert!(t.names().iter().any(|n| n.contains("One touch screen is set to this user and needs another one: Panel in Kitchen.")), "{:?}", t.names());
}
#[test]
fn the_backup_page_has_the_way_to_a_backup_on_this_computer() {
    let mut t = open("Backup");
    assert!(t.sees("Save and Back Up Now"), "Composer's own names stay");
    t.click("Back up to this computer...");
    assert!(runs(&mut t, "shell.backup"));
    t.click("Open a backup...");
    assert!(runs(&mut t, "shell.load"));
}
#[test]
fn the_only_storage_is_offered_for_the_photos() {
    let mut t = bench(tape().on("agents", "screensaver", |_| Ok(json!({ "device_id": null, "device": "", "folder": "", "gray": false, "seconds": 30, "stores": [{ "id": 51, "name": "Controller" }] }))), "Screen Saver");
    t.click("Use Controller");
    assert_eq!(last(&mut t, "screensaver_set"), json!({ "device_id": 51, "folder": "control4_pictures" }));
}
/// "Add a room" was only missing, without a word.
#[test]
fn a_session_says_why_no_room_can_join() {
    let mut t = bench(tape().on("agents", "media_sessions", |_| Ok(json!({ "agent_id": 9, "limit": 75, "min": 10, "max": 100, "seen": true, "sessions": [{ "id": 1, "device": "Tuner", "title": "Jazz", "artist": "", "volume": 20, "takes_number": true, "muted": false, "rooms": [{ "id": 30, "name": "Kitchen", "volume": 20, "takes_number": true }], "more": [] }] }))), "Media Sessions");
    assert!(t.names().iter().any(|n| n.starts_with("No other room can join.") && n.contains("play Tuner")), "{:?}", t.names());
    t.click("Open Connections");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::Show("connections"))));
}
#[test]
fn a_file_picked_in_an_announcement_goes_into_it() {
    let d = files();
    let mut t = open("Announcements");
    t.click("Dinner is ready");
    pick(&mut t, "Audio File");
    t.click("Add a file from this computer...");
    // The folder is read beside the window.
    t.wait_for("bell.wav");
    t.click("Music");
    t.click("bell.wav");
    t.click("Add");
    assert_eq!(last(&mut t, "announcement_file_add")["path"], d.join("bell.wav").to_string_lossy().into_owned());
    assert_eq!(last(&mut t, "announcement_save"), json!({ "id": 1, "sound": "bell.wav" }));
}
/// The room of a menu could only be read. The agent has no change for it: the menu is made again there, with its scripts.
#[test]
fn a_menu_goes_to_another_room_with_what_its_buttons_do() {
    let rec = tape().on("agents", "button_screen_add", |_| Ok(json!({ "id": 1, "room_id": 30, "room": "Kitchen", "name": "Moods", "buttons": [{ "id": 30102, "slot": 1, "name": "Movie" }, { "id": 30104, "slot": 2, "name": "Intermission" }, { "id": 30106, "slot": 3, "name": "Game day" }] })))
        .on("agents", "uses", |_| Ok(json!({ "lines": [], "own_scripts": [{ "event": 31204 }], "wires": [], "lines_stay": false })))
        .on("programming", "script", |_| Ok(json!({ "steps": [{ "id": 7, "type": 1, "text": "Turn on", "steps": [] }, { "id": 9, "type": 1, "text": "Delay", "steps": [] }] })))
        .on("programming", "copy_steps", |a| Ok(a.clone()));
    let mut t = bench(rec, "Custom Buttons");
    t.click("Moods");
    pick(&mut t, "Room");
    t.click_nth("Kitchen", 0);
    assert!(t.sees("Move Moods to Kitchen?") && t.calls("agents", "button_screen_add").is_empty(), "{:?}", t.names());
    t.click("Move");
    assert_eq!(t.calls("programming", "copy_steps"), [json!({ "from_device": 41, "from_event": 31204, "steps": [7, 9], "device": 41, "event": 30104 })]);
    assert_eq!(last(&mut t, "button_screen_remove"), json!({ "room_id": 31, "id": 2 }));
}
/// When the scripts do not arrive, the old menu stays.
#[test]
fn a_menu_whose_scripts_do_not_arrive_keeps_the_old_one() {
    let rec = tape().on("agents", "button_screen_add", |_| Ok(json!({ "id": 1, "room_id": 30, "room": "Kitchen", "name": "Moods", "buttons": [{ "id": 30104, "slot": 2, "name": "Intermission" }] })))
        .on("agents", "uses", |_| Ok(json!({ "lines": [], "own_scripts": [{ "event": 31204 }], "wires": [], "lines_stay": false })))
        .on("programming", "script", |_| Ok(json!({ "steps": [{ "id": 7, "type": 1, "text": "Turn on", "steps": [] }] })))
        .on("programming", "copy_steps", |_| Err(AreaError::not_confirmed("The controller did not take it.")));
    let mut t = bench(rec, "Custom Buttons");
    t.click("Moods");
    pick(&mut t, "Room");
    t.click_nth("Kitchen", 0);
    t.click("Move");
    assert_eq!(t.calls("programming", "copy_steps").len(), 1);
    assert!(t.calls("agents", "button_screen_remove").is_empty());
}
/// His row 65: the variables he made, and those that cannot be removed.
#[test]
fn variables_are_sorted_by_whose_they_are_and_say_what_uses_them() {
    let rec = tape().on("agents", "variables", |_| Ok(json!({ "devices": [], "variables": [{ "device_id": 100001, "variable_id": 1000, "name": "Guest Mode", "value": "1", "type": 4, "type_name": "Boolean", "custom": true, "owner": "Variables", "description": "" }, { "device_id": 225, "variable_id": 1001, "name": "LEVEL", "value": "40", "type": 2, "type_name": "Number", "custom": false, "owner": "Ceiling Lights", "description": "" }] })))
        .on("tools", "variable_log", |_| Ok(json!({ "changes": [{ "seq": 1, "ts": 1_798_000_000_000i64, "device_id": 100001, "variable_id": 1000, "old": "0", "value": "1" }] })));
    let mut t = bench(rec, "Variables");
    t.click("Display System Variables");
    assert!(t.sees("Guest Mode") && t.sees("LEVEL"));
    t.click("Made here");
    assert!(t.sees("Guest Mode") && !t.sees("LEVEL"));
    t.click("Guest Mode");
    assert!(t.sees("When Front Door is opened") && !t.sees("Not since this program is connected"), "{:?}", t.names());
    t.click("Of devices, cannot be removed");
    assert!(!t.sees("Guest Mode") && t.sees("LEVEL"));
}
/// A line that plays a silent announcement leads to that one.
#[test]
fn a_line_opens_its_announcement() {
    let mut t = open("Timer");
    let all = t.calls("agents", "announcements");
    assert!(all.is_empty());
    let list = area::Value::clone(&t.world().ops.known::<area::Value>("agents", "list", &json!({})).unwrap().0);
    let agent = list["agents"].as_array().unwrap().iter().find(|a| a["name"] == "Announcements").unwrap()["id"].clone();
    t.world().outbox.push(Msg::Other { to: "agents", what: "announcement", data: json!({ "agent": agent, "id": 2 }) });
    for _ in 0..3 { t.settle() }
    assert!(t.sees("Someone at the gate") && t.sees("Text"), "{:?}", t.names());
}
/// The screens load the doorbell settings only then: a button, not homework.
#[test]
fn the_doorbell_page_refreshes_the_navigators() {
    let mut t = with("Communication V2", "control4_communication_agent_v2.c4z");
    t.click("Refresh Navigators");
    assert!(runs(&mut t, "shell.refresh_navigators"));
}

/// In a window of 900 x 600 nothing is cut off at the right, and nothing lies on something else.
#[test]
fn nothing_is_cut_off_in_a_small_window() {
    let mut t = Bench::sized(ui_agents::module(), tape(), area::testing::SMALL.0, area::testing::SMALL.1);
    t.settle();
    let cut = t.cut_anywhere(&[&["Access"], &["Advanced Lighting"], &["Announcements"], &["Backup"], &["Color"], &["Communication"], &["Custom Buttons"], &["Email Notification"], &["Guest Services"], &["History"], &["Identity"], &["Macros"], &["Media Scenes"], &["Media Sessions"], &["Push Notification"], &["Scheduler"], &["Screen Saver"], &["Timer"], &["UI Configuration"], &["Variables"], &["Wake/Sleep"], &["Weather Watch"], &["Advanced Lighting", "Movie Night"], &["Variables", "Display System Variables"]]);
    assert!(cut.is_empty(), "{cut:#?}");
}
