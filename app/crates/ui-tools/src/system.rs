//! The controller itself: information and services, memory over time, network, Zigbee.
use crate::back::Back;
use crate::keep::Safe;
use crate::oops::{self, Tell};
use crate::{Made, Page, Saves, size, text, title};
use crate::toolbox::{TASKS, Way, Who, line, short, state};
use area::{AreaError, Call, Cx, Job, Jobs, Msg, Run, Value, json};
use egui::{Sense, Stroke, Ui, pos2, vec2};
use kit::{Ask, Column, Icon, Prop, Props, Size, Table, controls, menu, pane, split, states, theme};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

type Rows = Vec<(i64, Vec<String>)>;

#[derive(Clone, Copy, PartialEq, Default)]
enum Net { #[default] Sessions, Controller, Servers, Found }

#[derive(Default)]
pub struct System {
    props: Props,
    info: Made<Value, Vec<Prop>>,
    services: Table,
    mem: Table,
    mem_rows: Made<Value, Vec<Use>>,
    /// Time and bytes in use, one per reading.
    seen: VecDeque<(Instant, f64)>,
    first: HashMap<i64, f64>,
    last_at: u64,
    net: Net,
    nets: Table,
    net_rows: Made<Value, HashMap<&'static str, Rows>>,
    mesh: Table,
    mesh_job: Option<Job>,
    mesh_seen: Option<Value>,
    updates: Table,
    /// What Control4 offers, the one that is chosen, and the window that asks before it starts: what was typed.
    offers: Option<Value>,
    /// Control4 has been asked what there is for this controller once, so an available update shows without a click.
    looked_update: bool,
    version: String,
    start: Option<String>,
    /// The window asks about the controller's own version, for the devices that are behind it, not about the chosen one.
    own: bool,
    updates_at: Option<Instant>,
    ask: Option<Ask<Todo>>,
    jobs: Jobs<Todo>,
    /// Logging: the logs, the lines of the one that is read, and when they were asked for last.
    logs: Table,
    lines_at: Option<Instant>,
    stay: bool,
    /// Lines up to here were cleared away.
    since: u64,
    /// Controller Performance shows the processes of the controller, not the drivers.
    processes: bool,
    procs: Table,
    /// Which controller of the project the pages are about.
    pub who: Who,
    /// A job of the ToolBox was pressed on one of these pages: its number in the list, and the controller it is for.
    pub wants: Option<(&'static str, Who)>,
    load_at: u64,
    load_read: Option<Instant>,
    /// The backup before an update, made on the page itself.
    safe: Safe,
    /// Control4 could not be asked what there is.
    no_list: Option<AreaError>,
    /// The device whose update is told in a window: one row of the list.
    about: Option<Value>,
    /// Another page wants this controller rebooted, and it is not known yet whether it is the connected one.
    which: Option<(i64, String)>,
    /// Every log gets another level: one program after the other, so it shows how far it is.
    levels: Option<Run>,
}
/// Work on the System Manager of a controller, with the controller it is for.
#[derive(Clone)]
enum Todo {
    Reboot,
    /// Another controller: its number.
    RebootOther(i64),
    /// Every controller but the connected one.
    RebootOthers,
    /// Stop and start: the services with commas, and what they are to a person.
    Restart { names: String, what: String, who: Who },
    Levels(&'static str, Who),
    /// `what`: its name for a person.
    Service { name: String, what: String, on: bool, who: Who },
    Level { name: String, was: String, to: String, who: Who },
    Report,
    Tail,
    Stop,
    Offers,
    Update,
    CallOff,
}
#[derive(Default)]
struct Use { id: i64, name: String, room: String, bytes: Option<f64>, text: String, /** `bad`: far more than any normal driver uses. */ level: String, says: String }

const SERVICES: &[Column] = &[Column::new("name", "Service", 170.0), Column::new("state", "Status", 80.0), Column::new("title", "What it is", 170.0), Column::new("about", "What it does", 260.0).grow()];
const NOT_THERE: &str = "This controller does not have it, or it is switched off";
/// Restarts of single programs: what the button says, the names of the services over the versions, what it is for, and
/// what stands still meanwhile.
const RESTARTS: &[(&str, &str, &str, &str)] = &[
    ("On-screen Navigator", "navigator", "The menus on the TV are frozen, slow or gone.", "The Control4 menus on the TV go away and come back."),
    ("Intercom Service", "freeswitch", "Calls between touch screens, door stations or phones do not go through.", "Calls that are going on are cut off."),
    ("Zigbee Service", "zserver2,zserver,zap", "Keypads, dimmers or remotes do not answer.", "Everything on Zigbee stands still, and devices can take some minutes to join again."),
    ("Director", "director", "The system as a whole behaves oddly, and a full reboot is too much.", "The whole house stands still until Director has read the project again. This program loses its connection meanwhile and comes back by itself."),
];
fn restart(names: &str, what: &str, still: &str, who: &Who) -> Ask<Todo> { Ask::danger(format!("Restart {what}{}?", who.on()), format!("{still} It is stopped and started again at once. The project is not changed."), "Restart", Todo::Restart { names: names.into(), what: what.into(), who: who.clone() }) }
fn reboot() -> Ask<Todo> { Ask::danger("Reboot the controller?", "Nothing in the house works until it is back: that takes a few minutes. The project is not changed.", "Reboot Controller", Todo::Reboot) }
/// What a service is called where it is asked about: "Intercom (freeswitch)", or the bare name where that is all.
fn called(name: &str, title: &str) -> String { if title.is_empty() || title.eq_ignore_ascii_case(name) { if title.is_empty() { name.into() } else { title.into() } } else { format!("{title} ({name})") } }
/// The question before a service is stopped. `off`: what stands still without it, empty where nobody knows.
fn stop(name: &str, title: &str, off: &str, who: &Who) -> Ask<Todo> {
    let what = called(name, title);
    let t = match (name, off) {
        ("director", _) => "Director runs the whole house: no lights, scenes, remotes, apps or programming until it runs again, and this program loses its connection. To bring it back, connect again and press Start here. If that does not work any more, reboot the controller.".to_string(),
        (_, "") => format!("This program does not know what {name} does. Leave it as it is unless you know. It stays stopped until somebody presses Start here."),
        (_, off) => format!("What stops: {off} It stays stopped until somebody presses Start here."),
    };
    Ask::danger(format!("Stop {what}{}?", who.on()), t, "Stop", Todo::Service { name: name.into(), what, on: false, who: who.clone() })
}
/// The devices that run an older version than their controller, in one sentence. Empty: none is behind.
fn behind(offers: &Value) -> String {
    let all: Vec<String> = offers["behind"].as_array().into_iter().flatten().map(|d| format!("{} runs {}", text(&d["name"]), text(&d["version"]))).collect();
    if all.is_empty() { return String::new() }
    let more = if all.len() > 3 { format!(" and {} more", all.len() - 3) } else { String::new() };
    format!("{} {} behind the controller: {}{more}.", crate::many(all.len() as u64, "device"), if all.len() == 1 { "is" } else { "are" }, all[..all.len().min(3)].join(", "))
}
/// How one device stands with its update, and why it did not go: from what the Update Manager says about it.
fn stands(d: &Value) -> String {
    let (now, to, says) = (text(&d["version"]), text(&d["target_version"]), text(&d["problem"]));
    let same = to.is_empty() || now.trim_end_matches("-res") == to.trim_end_matches("-res");
    if d["online"] == false { return format!("It is offline, so an update leaves it out{}. Look at its power and its network, or identify it again in Connections > Network.", if same { String::new() } else { format!(" and it stays on {now}") }) }
    if !says.is_empty() { return format!("The last update did not go through. The controller says: {says}. {}", if same { "" } else { "Restart the device, then start the update again: what is done already is not done twice." }).trim().to_string() }
    if same { return "It has the version it should have.".into() }
    format!("It runs {now} and would get {to} with the next update.")
}
const MEMORY: &[Column] = &[Column::new("name", "Device", 210.0).grow(), Column::new("room", "Room", 130.0).grow(), Column::new("use", "Memory (KB)", 110.0).right(), Column::new("grew", "Change (KB)", 110.0).right(), Column::new("day", "Each Day (KB)", 110.0).right()];
const NODES: &[Column] = &[
    Column::new("name", "Device", 125.0).grow(), Column::new("room", "Room", 90.0).grow(), Column::new("state", "Status", 70.0).grow(), Column::new("rssi", "Signal (dBm)", 90.0).right(), Column::new("lqi", "Signal quality", 95.0).right(), Column::new("battery", "Battery", 60.0).right(), Column::new("hops", "Hops", 50.0).right(),
    Column::new("seen", "Last heard", 80.0).grow(), Column::new("firmware", "Firmware", 75.0).grow(),
];
/// Why a Zigbee device is weak, in words. Empty: nothing is wrong with it. -80 dBm and 20 % are this program's own limits.
fn weak(n: &Value) -> String {
    let mut out = vec![];
    if n["rssi"].as_f64().is_some_and(|s| s <= -80.0) { out.push("It hardly hears the network: put a Zigbee device that has power between it and the controller.") }
    else if n["lqi"].as_f64().is_some_and(|q| q < 80.0) { out.push("The way to it is poor: a Zigbee device that has power in between helps.") }
    if n["battery"].as_f64().is_some_and(|b| b <= 20.0) { out.push("Its battery is almost empty.") }
    if text(&n["status"]).eq_ignore_ascii_case("offline") { out.push("It is offline.") }
    out.join(" ")
}

impl System {
    /// How far the engine is with the log levels: the message `tools.levels`.
    pub fn levels_at(&mut self, v: &Value) { if let Some(r) = &mut self.levels { r.at(v["done"].as_u64().unwrap_or(0), v["total"].as_u64().unwrap_or(0), &{ let (now, on) = (text(&v["now"]), text(&v["on"])); if on.is_empty() || now.is_empty() { now } else { format!("{now}, {on}") } }) } }
    fn set_levels(&mut self, cx: &Cx, to: &'static str, who: Who) {
        self.levels = Some(Run::start(cx.settings, if to == "default" { "tools.levels.default" } else { "tools.levels.debug" }, if to == "default" { "Putting the logs back to normal" } else { "Writing more into every log" }));
        self.jobs.start(Todo::Levels(to, who.clone()), cx.run("tools", "controller_logs_all", who.with(json!({ "level": to }))));
    }
    fn finish(&mut self, cx: &mut Cx, back: &mut Back) {
        for (t, r) in self.jobs.done() {
            let took = if matches!(t, Todo::Levels(..)) { self.levels.take().map(|l| l.end(cx.settings, r.is_ok())) } else { None };
            let v = match r { Ok(v) => v, Err(e) if matches!(t, Todo::Offers) => { self.no_list = Some(e); continue } Err(e) => { oops::error(cx, &e); if matches!(t, Todo::Service { .. } | Todo::Restart { .. }) { cx.ops.refresh("tools/sysman") } continue } };
            // One sentence for a job on several controllers, and whether it went well everywhere.
            let note = text(&v["note"]);
            let tell = |cx: &mut Cx, t: String| if v["ok"] == false { cx.error(&AreaError::conflict(t)) } else { cx.ok(t) };
            match t {
                Todo::Reboot => { tell(cx, note); if v["ok"] != false { back.follow("The controller", true, None, None) } }
                Todo::RebootOther(id) => {
                    tell(cx, note);
                    let name = cx.read("tools", "controllers_other", json!({})).value.and_then(|l| l["controllers"].as_array()?.iter().find(|c| c["id"] == id).map(|c| text(&c["name"]))).unwrap_or_else(|| "The other controller".into());
                    if v["ok"] != false { back.follow(&name, true, Some(id), None) }
                }
                Todo::RebootOthers => {
                    tell(cx, note);
                    let all = cx.read("tools", "controllers_other", json!({})).value;
                    for c in all.iter().flat_map(|l| l["controllers"].as_array().into_iter().flatten()).filter(|c| c["online"] != false) { if let Some(id) = c["id"].as_i64() { back.follow(&text(&c["name"]), true, Some(id), None) } }
                }
                Todo::Restart { names, what, who } => {
                    cx.ops.refresh("tools/sysman");
                    let t = if note.is_empty() { format!("{what} was restarted{}.", who.on()) } else { format!("{what}: {note}") };
                    if names == "director" && !matches!(who, Who::Other(..)) && v["ok"] != false { back.follow("Director", false, None, None) }
                    tell(cx, t)
                }
                Todo::Levels(l, who) => {
                    cx.ops.refresh("tools/controller_logs");
                    let note = if note.is_empty() { format!("Done{}.", who.on()) } else { note };
                    tell(cx, match took.filter(|_| v["ok"] != false) { Some(t) => format!("{} It took {t}.", if note.ends_with('.') { note } else { format!("{note}.") }), None => note });
                    let call = |k: &str| v[k].get(0).map(|c| Call::new("tools", "controller_logs_all", c["args"].clone()));
                    if let (Some(back), Some(again)) = (call("undo"), call("redo")) { cx.did(if l == "default" { "put the logs back to normal" } else { "write more into every log" }, back, again) }
                }
                Todo::Service { name, what, on, who } => {
                    cx.ops.refresh("tools/sysman");
                    if name == "director" && on && !matches!(who, Who::Other(..)) { back.follow("Director", false, None, None) }
                    cx.ok(format!("{what} {}{}", if on { "is running" } else { "is stopped" }, who.on()));
                    let call = |on: bool| Call::new("tools", "controller_service", who.with(json!({ "name": name, "on": on, "confirm": true })));
                    cx.did(format!("{} {what}", if on { "start" } else { "stop" }), call(!on), call(on));
                }
                Todo::Level { name, was, to, who } => {
                    cx.ops.refresh("tools/controller_logs");
                    cx.ok(format!("{name} logs at {to} now"));
                    let call = |l: &str| Call::new("tools", "controller_log_level", who.with(json!({ "name": name, "level": l })));
                    cx.did(format!("set the log level of {name}"), call(&was), call(&to));
                }
                Todo::Report => cx.ok(format!("Inspector report saved as {}", text(&v["file"]))),
                Todo::Offers => {
                    let first = v["versions"].as_array().into_iter().flatten().find(|x| x["here"] == true).map(|x| text(&x["version"]));
                    // What was chosen before a backup stays chosen after it.
                    if !v["versions"].as_array().into_iter().flatten().any(|x| x["here"] == true && x["version"] == self.version.as_str()) { self.version = first.unwrap_or_default() }
                    (self.offers, self.no_list) = (Some(v), None);
                }
                Todo::Update | Todo::CallOff => { self.offers = None; cx.ops.refresh("tools/update_state"); if v["started"] == false || v["cancelled"] == false { cx.error(&AreaError::conflict(note)) } else { cx.ok(note) } }
                Todo::Tail | Todo::Stop => cx.ops.refresh("tools/controller_log_lines"),
            }
        }
    }
    /// System Design asks to reboot one controller of the project. `alone`: it has no other.
    pub fn reboot_one(&mut self, id: i64, name: String, alone: bool) { if alone { self.ask = Some(reboot()) } else { self.which = Some((id, name)) } }
    pub fn dialogs(&mut self, ctx: &egui::Context, cx: &mut Cx, back: &mut Back) {
        self.finish(cx, back);
        // Which one it is has to be sure before anything is asked: the connected one, or another.
        if let Some((id, name)) = self.which.clone() {
            let all = cx.read("tools", "controllers_other", json!({}));
            if let Some(v) = &all.value {
                let other = v["controllers"].as_array().into_iter().flatten().find(|c| c["id"].as_i64() == Some(id));
                self.which = None;
                match other {
                    Some(o) if o["online"] == false => cx.error(&AreaError::conflict(format!("{name} is offline, so it cannot be rebooted from here."))),
                    Some(_) => self.ask = Some(Ask::danger(format!("Reboot {}?", short(&name)), "What is connected to it does not work until it is back: that takes a few minutes. The rest of the house goes on.", "Reboot Controller", Todo::RebootOther(id))),
                    None if v["without_address"].as_u64().unwrap_or(0) > 0 => cx.error(&AreaError::conflict(format!("It is not sure whether {name} is the connected controller, because one of them did not tell its address. Choose it in Maintenance."))),
                    None => self.ask = Some(reboot()),
                }
            } else if let Some(e) = &all.error { self.which = None; oops::error(cx, e) }
        }
        self.start_update(ctx, cx);
        self.about_device(ctx, cx);
        let Some((t, _)) = Ask::show(&mut self.ask, ctx) else { return };
        let (op, args) = match &t {
            Todo::Service { name, on, who, .. } => ("controller_service", who.with(json!({ "name": name, "on": on, "confirm": true }))),
            Todo::Restart { names, who, .. } => ("controller_restart", who.with(json!({ "names": names, "confirm": true }))),
            Todo::Levels(l, who) => return self.set_levels(cx, l, who.clone()),
            Todo::CallOff => ("update_cancel", json!({ "confirm": true })),
            Todo::RebootOthers => ("controller_reboot", json!({ "others": true, "confirm": true })),
            Todo::RebootOther(id) => ("controller_reboot", json!({ "id": id, "confirm": true })),
            _ => ("controller_reboot", json!({ "confirm": true })),
        };
        self.jobs.start(t, cx.run("tools", op, args));
    }

    /// The last window before an OS update: the name of the project has to be typed.
    fn start_update(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let (Some(typed), Some(o)) = (&mut self.start, &self.offers) else { self.start = None; return };
        let name = text(&o["project"]);
        let named = kit::same_name(typed, &name);
        let (mut go, mut stop) = (false, false);
        // Devices that are behind get the controller's own version: the same command, so the same window.
        let (own, version) = if self.own { (true, text(&o["catch_up"]["version"])) } else { (false, self.version.clone()) };
        let open = kit::dialog::show(ctx, &if own { format!("Update devices to {version}?") } else { format!("Update to {version}?") }, 540.0, |ui| {
            if own { controls::value(ui, &format!("The controller already runs {version}. {} This brings every device that is behind up to the controller.", behind(o))); }
            states::note(ui, Icon::Warning, "The controller and every device it updates restart. The house does not work meanwhile, which can take an hour or more, and there is no way back to the old version from here.");
            controls::hint(ui, "The project stays as it is: rooms, devices, connections and programming. Do not take the power from any device until it is done. Nobody tried this from this program on a real controller yet.");
            ui.add_space(theme::sizes().pad);
            controls::start_here(kit::dialog::type_name(ui, &name, typed));
        }, |ui| {
            go = controls::button_with(ui, Icon::Controller, "Start the Update", controls::Tone::Danger, named, "Type the name of the project first").clicked();
            stop = controls::button(ui, Icon::Close, "Cancel").clicked();
        });
        if go { self.jobs.start(Todo::Update, cx.run("tools", "update_start", json!({ "version": version, "typed": typed.trim(), "confirm": true }))) }
        if go || stop || !open { self.start = None }
    }
    /// `fresh`: a button was pressed, so Control4 is asked now. By itself, what it said in the last hour is good.
    fn look(&mut self, cx: &Cx, fresh: bool) { self.no_list = None; self.jobs.start(Todo::Offers, cx.run("tools", "update_versions", if fresh { json!({ "fresh": true }) } else { json!({}) })) }
    /// What Control4 offers, and the way to start it. What has to be done first is done right here.
    fn offered(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if let Some(e) = &self.no_list {
            oops::note(ui, "Control4 could not be asked which versions there are.", e);
            let (mut again, mut reach) = (false, false);
            controls::padded(ui, |ui| ui.horizontal(|ui| { again = controls::button(ui, Icon::Refresh, "Look Again").clicked(); reach = controls::button(ui, Icon::Wifi, "Check the Way to Control4").on_hover_text("Opens Service Reachability").clicked(); }));
            if again { self.look(cx, true) }
            if reach { cx.publish(Msg::Run("tools.reach".into())) }
            return;
        }
        let Some(o) = self.offers.clone() else {
            // Nothing was looked for yet: the way from here to a new version, in order.
            return controls::padded(ui, |ui| {
                controls::hint(ui, "The way to a newer version: 1. Look for Updates asks Control4 what there is for this controller. 2. Choose the version. 3. Back Up Now. 4. Start Update takes the controller and all its devices along in one go.");
            });
        };
        let all: Vec<&Value> = o["versions"].as_array().into_iter().flatten().collect();
        let here: Vec<(String, String)> = all.iter().filter(|v| v["here"] == true).map(|v| (text(&v["version"]), text(&v["version"]))).collect();
        let away: Vec<&&Value> = all.iter().filter(|v| v["here"] != true).collect();
        // The controller's own version, when a device is behind and it can be sent from here.
        let own = (o["catch_up"]["here"] == true).then(|| text(&o["catch_up"]["version"]));
        let mut safe = false;
        controls::padded(ui, |ui| {
            let now = text(&o["current_version"]);
            if all.is_empty() { states::note(ui, Icon::Ok, &format!("Control4 offers nothing newer than {now} for this controller.")); }
            else { controls::hint(ui, &format!("Installed: {now}. Newest that Control4 offers: {}.", text(&all[0]["version"]))); }
            if !here.is_empty() {
                controls::row(ui, "New version", |ui| {
                    let shown: Vec<(String, &str)> = here.iter().map(|(a, b)| (a.clone(), b.as_str())).collect();
                    controls::choice(ui, "Version to install", &mut self.version, &shown, 200.0);
                    let off = if o["backup"] != true { "Make a backup first" } else if self.jobs.running(|t| matches!(t, Todo::Update)) { "It is being started" } else { "" };
                    if controls::button_with(ui, Icon::Controller, "Start Update...", controls::Tone::Danger, off.is_empty(), off).clicked() { (self.own, self.start) = (false, Some(String::new())) }
                });
                if o["backup"] != true {
                    states::note(ui, Icon::Warning, "An update needs a whole backup of this project that is not older than an hour.");
                    safe = self.safe.ui(ui, cx);
                }
                controls::hint(ui, "This is the list Control4 gives for the version that runs now. When a version you want is not in it, install the newest one here first and look again: the way can go over a step in between.");
            }
            if let Some(to) = &own {
                controls::row(ui, "Devices behind", |ui| {
                    let off = if o["backup"] != true { "Make a backup first" } else if self.jobs.running(|t| matches!(t, Todo::Update)) { "It is being started" } else { "" };
                    if controls::button_with(ui, Icon::Controller, &format!("Update Devices to {to}..."), controls::Tone::Danger, off.is_empty(), off).clicked() { (self.own, self.start) = (true, Some(String::new())) }
                });
                // With a newer version above, the backup is asked for there already.
                if o["backup"] != true && here.is_empty() {
                    states::note(ui, Icon::Warning, "An update needs a whole backup of this project that is not older than an hour.");
                    safe = self.safe.ui(ui, cx);
                }
                controls::hint(ui, "This runs the update with the version the controller already has, as Composer Pro does. The controller then brings every device that is behind up to it.");
            } else if !behind(&o).is_empty() {
                controls::hint(ui, &format!("The devices that are behind cannot be brought up from here. {}", text(&o["catch_up"]["why_not"])));
            }
            if let Some(v) = away.first() {
                let names = away.iter().map(|v| text(&v["version"])).collect::<Vec<_>>().join(", ");
                controls::hint(ui, &format!("Also offered: {names}. {}", text(&v["why_not"])));
                if controls::link(ui, "Open in OvrC").clicked() { cx.publish(Msg::Show("ovrc")); cx.publish(Msg::Other { to: "ovrc", what: "control", data: Value::Null }) }
            }
        });
        // The backup is there: what stood in the way is read again without another click.
        if safe { self.look(cx, false) }
    }
    /// A double click on a device in the Update Manager: what its update is about, not another page.
    fn about_device(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let Some(d) = &self.about else { return };
        let (name, id) = (text(&d["name"]), d["id"].as_i64().unwrap_or(0));
        let (mut show, mut close) = (false, false);
        let open = kit::dialog::show(ctx, &format!("Update of {name}"), 500.0, |ui| {
            controls::value(ui, &stands(d));
            ui.add_space(theme::sizes().pad / 2.0);
            for (label, k) in [("Installed", "version"), ("Would get", "target_version"), ("Status", "status"), ("It says", "problem"), ("IP Address", "address"), ("Room", "room")] { let t = text(&d[k]); if !t.is_empty() { controls::row(ui, label, |ui| controls::value(ui, &t)); } }
            controls::hint(ui, "One device is not updated by itself: Start Update takes the controller and every device along that is online.");
        }, |ui| {
            show = controls::button(ui, Icon::Jump, "Show in System Design").clicked();
            close = controls::button(ui, Icon::Close, "Close").clicked();
        });
        if show { cx.publish(Msg::OpenItem { area: "system", id }) }
        if show || close || !open { self.about = None }
    }

    /// The Inspector report of a controller, into the downloads folder.
    fn save_report(&mut self, ui: &mut Ui, cx: &mut Cx, name: &str, who: Who) {
        let busy = self.jobs.running(|t| matches!(t, Todo::Report));
        let off = if !cx.ops.is_connected() { "Connect to a system first" } else if busy { "The controller is being read" } else { "" };
        if controls::button_with(ui, Icon::Save, if busy { "Making the Report..." } else { name }, controls::Tone::Normal, off.is_empty(), off).on_hover_text("Inspector report: settings, versions, health, services, network and log levels of the controller, as a text file in your downloads folder").clicked() {
            self.jobs.start(Todo::Report, cx.run("tools", "controller_report", who.with(json!({ "save": true }))));
        }
    }
    /// The choice of the controller. What was selected belongs to the one before.
    fn choose(&mut self, ui: &mut Ui, cx: &mut Cx, all: bool) {
        let mut w = self.who.clone();
        if w.choose(ui, cx, all) { self.now_on(w) }
    }
    /// Another controller from now on.
    pub fn now_on(&mut self, who: Who) { self.who = who; (self.services, self.logs, self.procs, self.load_at) = (Table::default(), Table::default(), Table::default(), 0) }
    /// One controller on one page, with a verdict.
    pub fn health(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<Page> {
        let who = self.who.one();
        title(ui, Page::Health, |ui| {
            self.save_report(ui, cx, "Inspector Report...", who.clone());
            if controls::button_with(ui, Icon::Controller, "Controller's Own Check", controls::Tone::Normal, cx.ops.is_connected(), "Connect to a system first").on_hover_text("The check Control4 put on the controller. It also looks at the disk.").clicked() { self.wants = Some(("tools.toolbox.check", who.clone())) }
            if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("tools/controller_health") }
        });
        ui.horizontal(|ui| { ui.add_space(theme::sizes().pad); self.choose(ui, cx, false) });
        let answer = cx.read("tools", "controller_health", self.who.one().with(json!({})));
        if answer.value.is_none() && let Some(e) = &answer.error {
            return states::offer(ui, Icon::Controller, "The health of this controller cannot be read", &format!("{} What Director itself uses is in Controller Performance.", oops::plain(e).0), &[(Icon::Controller, "Let the Controller Check Itself"), (Icon::Sensor, "Controller Performance")]).and_then(|i| if i == 0 { self.wants = Some(("tools.toolbox.check", who)); None } else { self.processes = false; Some(Page::Memory) });
        }
        let old = answer.error.clone();
        let v = answer.tell(ui, cx.ops, "tools/controller_health", "Looking at the processor, the memory, the network, the services and the logs. This takes some seconds...")?;
        let mut go = None;
        kit::scroll(ui, "health", |ui| controls::padded(ui, |ui| {
            if let Some(e) = &old { oops::note(ui, "This could not be read again.", e) }
            states::note(ui, state(&text(&v["state"])).0, &format!("{}.", text(&v["says"])));
            ui.add_space(theme::sizes().pad / 2.0);
            for p in v["parts"].as_array().into_iter().flatten() {
                let (icon, ink) = state(&text(&p["state"]));
                let name = text(&p["name"]);
                controls::row(ui, &name, |ui| {
                    icon.show_with(ui, theme::sizes().icon, ink);
                    ui.vertical(|ui| {
                        controls::value(ui, &text(&p["says"]));
                        let todo = text(&p["todo"]);
                        if !todo.is_empty() { controls::hint(ui, &todo); }
                        let to = match text(&p["key"]).as_str() { "processor" => Some((Page::Memory, "Open Processes")), "memory" => Some((Page::Memory, "Open Memory of Drivers")), "network" => Some((Page::Network, "Open Network")), "services" => Some((Page::Services, "Open Services")), "logs" => Some((Page::Logging, "Open Logging")), "own" => Some((Page::ToolBox, "Open the Answer")), _ => None };
                        if let Some((page, word)) = to && controls::link(ui, word).clicked() {
                            self.processes = page != Page::Memory || p["key"] == "processor";
                            if page == Page::Network { self.net = Net::Controller }
                            go = Some(page);
                        }
                    });
                });
                ui.add_space(theme::sizes().pad / 2.0);
            }
            controls::hint(ui, &text(&v["note"]));
            controls::hint(ui, "This is read from the System Manager of the controller, the same service Composer's System Manager shows. The C4 ToolBox runs a check that lies on the controller: Controller's Own Check, at the top, runs that same one.");
        }));
        go
    }

    pub fn controller(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, Page::Controller, |ui| {
            self.save_report(ui, cx, "Save To File...", Who::Here);
            if controls::button_with(ui, Icon::Restart, "Reboot Controller...", controls::Tone::Normal, cx.ops.is_connected(), "Connect to a system first").on_hover_text("Asks first").clicked() {
                self.ask = Some(reboot());
            }
            if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("tools/diagnostics"); cx.ops.refresh("tools/controller_status") }
        });
        let state = cx.read("tools", "controller_status", json!({}));
        let read = cx.read("tools", "diagnostics", json!({}));
        // The answer first: is it fine? The facts stand under it.
        let health = cx.read("tools", "controller_health", json!({})).value;
        if let Some(h) = &health {
            states::note(ui, crate::toolbox::state(&text(&h["state"])).0, &format!("{}.", text(&h["says"]).trim_end_matches('.')));
            ui.horizontal(|ui| { ui.add_space(theme::sizes().pad); if controls::link(ui, "Open System Health").clicked() { cx.publish(Msg::Run("tools.health".into())) } });
        }
        let Some(info) = read.tell(ui, cx.ops, "tools/diagnostics", "Reading the controller...") else { return };
        let mut props = self.info.get(&info, information).clone();
        for c in state.value.iter().flat_map(|v| v["controllers"].as_array().into_iter().flatten()) {
            // What a controller does not answer is not a fact about it.
            for s in ["status", "zigbee"].iter().flat_map(|k| c[*k].as_array().into_iter().flatten()).filter(|s| s["answered"] == true && !matches!(text(&s["value"]).as_str(), "Unknown" | "")) {
                let v = match (text(&s["label"]).contains("capable") || text(&s["label"]).contains("enabled"), text(&s["value"]).as_str()) { (true, "0" | "false") => "No".into(), (true, "1" | "true") => "Yes".into(), (_, "false") => "No".into(), (_, "true") => "Yes".into(), (_, v) => v.to_string() };
                props.push(Prop::read(text(&s["label"]), v).group(format!("{} ({})", text(&c["name"]), text(&c["room"]))));
            }
        }
        kit::scroll(ui, "controller", |ui| controls::padded(ui, |ui| { self.props.show(ui, "controller", &props); }));
    }

    pub fn services(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let who = self.who.one();
        let answer = cx.read("tools", "sysman", who.with(json!({ "command": "status" })));
        let busy = self.jobs.running(|t| matches!(t, Todo::Service { .. } | Todo::Restart { .. }));
        let one = answer.value.as_ref().zip(self.services.one()).and_then(|(v, i)| v["rows"].get(i as usize).cloned());
        title(ui, Page::Services, |ui| {
            let (name, on) = one.as_ref().map(|s| (text(&s["name"]), s["state"] == "enabled")).unwrap_or_default();
            let first = if one.is_none() { "Select a service first" } else if busy { "It is being done" } else { "" };
            let own = if on && name == "sysmand" { "This is the program that answers here. Without it nobody could start it again." } else { first };
            let known = one.as_ref().map(|s| (text(&s["title"]), text(&s["off"]))).unwrap_or_default();
            if one.is_some() && !on {
                if controls::button_with(ui, Icon::Play, "Start", controls::Tone::Normal, first.is_empty(), first).clicked() { self.jobs.start(Todo::Service { name: name.clone(), what: called(&name, &known.0), on: true, who: who.clone() }, cx.run("tools", "controller_service", who.with(json!({ "name": name, "on": true })))) }
            } else {
                if controls::button_with(ui, Icon::Restart, "Restart...", controls::Tone::Normal, own.is_empty(), own).on_hover_text("Stops it and starts it again. Asks first").clicked() {
                    let still = RESTARTS.iter().find(|r| r.1.split(',').any(|n| n == name)).map_or("What it does stands still for a moment.", |r| r.3);
                    let still = if known.1.is_empty() { format!("This program does not know what {name} does. {still}") } else { still.to_string() };
                    self.ask = Some(restart(&name, &called(&name, &known.0), &still, &who));
                }
                if controls::button_with(ui, Icon::Stop, "Stop...", controls::Tone::Normal, own.is_empty(), own).on_hover_text("Asks first").clicked() {
                    self.ask = Some(stop(&name, &known.0, &known.1, &who));
                }
            }
            if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("tools/sysman") }
        });
        ui.horizontal(|ui| { ui.add_space(theme::sizes().pad); self.choose(ui, cx, false) });
        let Some(v) = answer.tell(ui, cx.ops, "tools/sysman", "Asking the controller for its services...") else { return };
        let Some(rows) = v["rows"].as_array().filter(|r| !r.is_empty()) else { return states::empty(ui, Icon::Controller, "This controller does not list its services.", &text(&v["note"])) };
        let c = theme::colors();
        controls::toolbar(ui, |ui| { controls::search(ui, &mut self.services.filter, "Search", 0.0); });
        let [top, bottom] = split::rows(ui, "services", [Size::Rest(160.0), Size::Fixed(130.0, 90.0)]);
        pane(ui, top, |ui| {
            self.services.view(SERVICES, rows.len(), |r| r as i64).single().empty("No service of this name")
                .text(|r, k| match k { 0 => text(&rows[r]["name"]), 1 => match text(&rows[r]["state"]).as_str() { "enabled" => "Running".into(), "disabled" => "Stopped".into(), s => s.to_string() }, 2 => text(&rows[r]["title"]), _ => format!("{}{}", if rows[r]["sure"] == false { "Probably: " } else { "" }, text(&rows[r]["about"])) }.into())
                .icon(|r| if rows[r]["state"] == "enabled" { (Icon::Online, Some(c.ok)) } else { (Icon::Online, Some(c.faint)) }).show(ui);
        });
        pane(ui, bottom, |ui| kit::scroll(ui, "service", |ui| controls::padded(ui, |ui| {
            let Some(s) = &one else { controls::hint(ui, "Select a service to see what it does, and to start, stop or restart it."); return };
            let (name, about) = (text(&s["name"]), text(&s["about"]));
            if about.is_empty() { controls::heading(ui, &name); controls::hint(ui, "This program does not know this service. Leave it as it is unless you know what it does."); return }
            controls::heading(ui, &format!("{} ({name})", text(&s["title"])));
            controls::row(ui, "What it does", |ui| controls::value(ui, &about));
            controls::row(ui, "Without it", |ui| controls::value(ui, &text(&s["off"])));
            if s["sure"] == false { controls::hint(ui, "Control4 does not say what this one does. This is what its name points to."); }
        })));
    }

    /// Everything that restarts something, in one place, each with what it is for. Every button asks first.
    pub fn maintenance(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, Page::Maintenance, |ui| if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { for o in ["sysman", "controllers_other", "controller_logs"] { cx.ops.refresh(&format!("tools/{o}")) } });
        ui.horizontal(|ui| { ui.add_space(theme::sizes().pad); self.choose(ui, cx, true) });
        let who = self.who.clone();
        let services = cx.read("tools", "sysman", who.one().with(json!({ "command": "status" })));
        // What the connected one says decides about its own reboot.
        let mine = if who.one() == Who::Here { None } else { Some(cx.read("tools", "sysman", json!({ "command": "status" }))) };
        let others = cx.read("tools", "controllers_other", json!({})).value;
        let jobs = cx.read("tools", "toolbox_jobs", json!({}));
        let on = cx.ops.is_connected();
        let busy = self.jobs.running(|t| !matches!(t, Todo::Tail | Todo::Stop | Todo::Report));
        let off = if !on { "Connect to a system first" } else if busy { "One moment, something is being done" } else { "" };
        // Why nothing on a controller can be asked for. Empty: it answers.
        let silent = |a: &area::Loaded<Value>| match (&a.value, &a.error) {
            (Some(v), _) if v["answered"] == true => String::new(),
            (Some(v), _) => text(&v["note"]),
            (None, Some(e)) => oops::plain(e).0,
            _ => "Asking the controller what runs on it".to_string(),
        };
        let why = silent(&services);
        let own = mine.as_ref().map_or(why.clone(), silent);
        let all = who == Who::All;
        // With all of them, one that does not answer does not stop the others.
        let gone = if off.is_empty() && !all { why.as_str() } else { off };
        let runs = |names: &str| all || services.value.as_ref().is_some_and(|v| v["rows"].as_array().into_iter().flatten().any(|r| r["state"] == "enabled" && names.split(',').any(|n| r["name"] == n)));
        kit::scroll(ui, "maintenance", |ui| controls::padded(ui, |ui| {
            // Grey buttons say why, in a line and not only under the mouse.
            if on && busy && self.levels.is_none() { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "The controller is doing what you asked for. The buttons come back when it is done."); }); }
            else if on && !all && services.value.is_none() && services.error.is_none() { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Asking the controller which programs it has. Until then their buttons are grey."); }); }
            if on && !why.is_empty() && (services.value.is_some() || services.error.is_some()) { states::note(ui, Icon::Warning, &format!("{why} So its parts cannot be restarted from here, and its logs cannot be changed.")); ui.add_space(theme::sizes().pad / 2.0) }
            controls::heading(ui, &format!("Restart one part{}", who.on()));
            if line(ui, Icon::Touchscreen, "Refresh Navigators", "Every screen and app of the house: they show something old. They read the project again.", off) { cx.publish(Msg::Run("shell.refresh_navigators".into())) }
            for (what, names, why, still) in RESTARTS {
                let off = if !gone.is_empty() { gone } else if !runs(names) { NOT_THERE } else { "" };
                if line(ui, Icon::Restart, &format!("Restart {what}..."), why, off) { self.ask = Some(restart(names, what, still, &who)) }
            }
            ui.add_space(theme::sizes().pad);
            controls::heading(ui, "Reboot");
            if line(ui, Icon::Power, "Reboot This Controller...", "The connected one. Nothing else helped. The house stands still for a few minutes.", if off.is_empty() { &own } else { off }) {
                self.ask = Some(reboot());
            }
            if let Some(v) = &others {
                let there: Vec<&Value> = v["controllers"].as_array().into_iter().flatten().collect();
                for o in &there {
                    let name = text(&o["name"]);
                    let off = if !off.is_empty() { off } else if o["online"] == false { "It is offline" } else { "" };
                    if line(ui, Icon::Power, &format!("Reboot {}...", short(&name)).replace("......", "..."), &format!("Another controller of this system, in {}.", text(&o["room"])), off) {
                        self.ask = Some(Ask::danger(format!("Reboot {}?", short(&name)), "What is connected to it does not work until it is back: that takes a few minutes. The rest of the house goes on.", "Reboot Controller", Todo::RebootOther(o["id"].as_i64().unwrap_or(0))));
                    }
                }
                let up: Vec<String> = there.iter().filter(|o| o["online"] != false).map(|o| text(&o["name"])).collect();
                if there.len() > 1 && line(ui, Icon::Power, "Reboot Other Controllers...", "All secondary controllers in one go, without the touch screens. The connected one stays on.", if !off.is_empty() { off } else if up.is_empty() { "They are all offline" } else { "" }) {
                    self.ask = Some(Ask::danger(format!("Reboot {}?", crate::many(up.len() as u64, "controller")), format!("{}. What is connected to them does not work until they are back: that takes a few minutes. The connected controller stays on.", up.join(", ")), "Reboot Controllers", Todo::RebootOthers));
                }
                let n = v["without_address"].as_u64().unwrap_or(0);
                if n > 0 { controls::hint(ui, &format!("{} did not tell an address and cannot be rebooted from here.", crate::many(n, "controller"))); }
            }
            ui.add_space(theme::sizes().pad);
            controls::heading(ui, &format!("Logs of every program{}", who.on()));
            // How it stands now, so that nobody forgets to put them back.
            if gone.is_empty() && let Some(v) = cx.read("tools", "controller_logs", who.one().with(json!({}))).value {
                let loud: Vec<String> = v["logs"].as_array().into_iter().flatten().filter(|l| matches!(l["level"].as_str(), Some("debug" | "trace"))).map(|l| text(&l["name"])).collect();
                let n = v["logs"].as_array().map_or(0, Vec::len);
                let of = if all { "On the connected controller " } else { "" };
                if loud.len() * 4 > n && loud.len() > 1 { states::note(ui, Icon::Warning, &format!("{of}{} of {} write at debug now. That makes the controller work harder: press Back to Normal when you are done.", loud.len(), crate::many(n as u64, "log"))) }
                else if n > 0 { controls::hint(ui, &if loud.is_empty() { format!("{of}{} write as usual now, none at debug.", crate::many(n as u64, "log")) } else { format!("{of}{} of {} write at debug now: {}.", loud.len(), crate::many(n as u64, "log"), loud.join(", ")) }); }
            }
            if line(ui, Icon::Log, "Write More (Debug)...", "While you look for a fault. It makes the controller work harder.", gone) {
                self.ask = Some(Ask::new(format!("Write more into every log{}?", who.on()), "Every program of the controller writes all it does. That makes it slower: put it back to normal afterwards.", "Write More", Todo::Levels("debug", who.clone())));
            }
            let last = Run::last(cx.settings, "tools.levels.default").map(|s| format!(" It took {} the last time.", kit::when::lasts(s))).unwrap_or_default();
            if line(ui, Icon::Log, "Back to Normal", &format!("When you are done looking.{last}"), gone) { self.set_levels(cx, "default", who.clone()) }
            if let Some(l) = &self.levels {
                l.show(ui, kit::progress::Stop::Never);
                controls::hint(ui, "The controller does one program after the other. You can go to another page or work on: it goes on by itself, and a message says when it is done.");
            }
            ui.add_space(theme::sizes().pad);
            controls::heading(ui, "Devices of the whole project");
            controls::hint(ui, "The controller does these itself, the way the C4 ToolBox does them. Its answer is shown in C4 ToolBox > All Jobs.");
            // The menus are above already, for one controller or for every one.
            for (t, key) in TASKS.iter().filter_map(|t| match t.way { Way::Script(key, asks, false) if !asks.is_empty() && key != "navigators" => Some((t, key)), _ => None }) {
                let off = if !off.is_empty() { off } else { match (&jobs.value, &jobs.error) { (Some(v), _) if v["jobs"].as_array().into_iter().flatten().any(|j| j["key"] == key && j["there"] == true) => "", (Some(_), _) => "This controller has no script for it", (None, Some(e)) => e.message.as_str(), _ => "Asking the controller what it can do" } };
                if line(ui, t.icon, &format!("{}...", t.word), t.line, off) { self.wants = Some((t.id, Who::Here)) }
            }
            ui.add_space(theme::sizes().pad);
            controls::hint(ui, "Factory Restore and the Device Image Updater, which erase a controller, are in C4 ToolBox > All Jobs.");
        }));
    }

    /// The logs the programs on the controller write: pick one, choose how much it writes, and read along.
    pub fn logging(&mut self, ui: &mut Ui, cx: &mut Cx, saves: &mut Saves) -> Option<Page> {
        let who = self.who.one();
        let answer = cx.read("tools", "controller_logs", who.with(json!({})));
        let tail = cx.read("tools", "controller_log_lines", json!({})).value;
        let running = tail.as_ref().is_some_and(|t| t["running"] == true);
        title(ui, Page::Logging, |ui| if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("tools/controller_logs") });
        ui.horizontal(|ui| { ui.add_space(theme::sizes().pad); self.choose(ui, cx, false) });
        if running {
            if self.lines_at.is_none_or(|t| t.elapsed() > Duration::from_millis(900)) { self.lines_at = Some(Instant::now()); cx.ops.refresh("tools/controller_log_lines") }
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        if answer.value.is_none() && let Some(e) = &answer.error {
            return states::offer(ui, Icon::Log, "The logs of the controller cannot be read", &format!("{} What the controller reports and what the drivers print is in Device Logs.", oops::plain(e).0), &[(Icon::Event, "Device Logs")]).map(|_| Page::Events);
        }
        let v = answer.tell(ui, cx.ops, "tools/controller_logs", "Asking the controller for its logs...")?;
        let none = vec![];
        let logs = v["logs"].as_array().unwrap_or(&none);
        let id = |l: &Value| kit::tree::key(&text(&l["name"]));
        let [left, right] = split::columns(ui, "logging", [Size::Fixed(290.0, 200.0), Size::Rest(320.0)]);
        pane(ui, left, |ui| {
            controls::toolbar(ui, |ui| { controls::search(ui, &mut self.logs.filter, "Search", 0.0); });
            const COLS: &[Column] = &[Column::new("name", "Log", 170.0).grow(), Column::new("level", "Log Level", 90.0)];
            let c = theme::colors();
            self.logs.view(COLS, logs.len(), |r| id(&logs[r])).single().empty("The controller has no logs")
                .text(|r, k| text(&logs[r][if k == 0 { "name" } else { "level" }]).into())
                .icon(|r| (Icon::Log, (running && tail.as_ref().is_some_and(|t| t["name"] == logs[r]["name"])).then_some(c.ok))).show(ui);
        });
        let one = self.logs.one().and_then(|i| logs.iter().find(|l| id(l) == i));
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(right));
        let ui = &mut ui;
        let now = tail.as_ref().map(|t| text(&t["name"])).unwrap_or_default();
        let lines: Vec<&Value> = tail.as_ref().and_then(|t| t["lines"].as_array()).unwrap_or(&none).iter().filter(|l| l["seq"].as_u64() > Some(self.since)).collect();
        controls::toolbar(ui, |ui| {
            let busy = self.jobs.running(|t| matches!(t, Todo::Tail | Todo::Stop));
            if running {
                if controls::button_with(ui, Icon::Stop, "Stop Tail", controls::Tone::Primary, !busy, "One moment").clicked() { self.jobs.start(Todo::Stop, cx.run("tools", "controller_log_stop", json!({}))) }
            } else {
                let off = match one { None => "Select a log first", Some(l) if l["file"].is_null() => "This program writes no log file on the controller", _ if busy => "One moment", _ => "" };
                if controls::button_with(ui, Icon::Play, "Start Tail", controls::Tone::Primary, off.is_empty(), off).on_hover_text("Shows the log as it is written").clicked() && let Some(l) = one { self.since = 0; self.jobs.start(Todo::Tail, cx.run("tools", "controller_log_tail", who.with(json!({ "name": l["name"] })))) }
            }
            if let Some(l) = one {
                controls::hint(ui, "Log Level");
                let was = text(&l["level"]);
                let mut to = was.clone();
                let mut levels: Vec<String> = v["levels"].as_array().into_iter().flatten().map(text).collect();
                if !levels.contains(&was) { levels.insert(0, was.clone()) }
                // The way back stands first: at the end of the list nobody saw it.
                if let Some(d) = levels.iter().position(|l| l == "default") { let d = levels.remove(d); levels.insert(0, d) }
                let all: Vec<(String, &str)> = levels.iter().map(|l| (l.clone(), if l == "default" { "default (normal)" } else { l.as_str() })).collect();
                if controls::choice(ui, "Log Level", &mut to, &all, 130.0) && !self.jobs.running(|t| matches!(t, Todo::Level { .. })) {
                    let name = text(&l["name"]);
                    self.jobs.start(Todo::Level { name: name.clone(), was, to: to.clone(), who: who.clone() }, cx.run("tools", "controller_log_level", who.with(json!({ "name": name, "level": to }))));
                }
            }
        });
        if let Some(e) = tail.as_ref().map(|t| text(&t["error"])).filter(|e| !e.is_empty()) { states::note(ui, Icon::Info, &format!("{now}: {e}")) }
        if lines.is_empty() {
            let (head, more) = if running { (format!("Reading {now}"), "New lines appear here as the controller writes them.") } else { (String::new(), "Select a log and press Start Tail to read along. A log level of debug or trace writes more, info or error less.") };
            states::empty(ui, Icon::Log, &head, more);
            return None;
        }
        controls::toolbar(ui, |ui| {
            controls::hint(ui, &format!("{now}{}", if running { ", as it is written" } else { ", stopped" }));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if controls::icon_button(ui, Icon::Delete, "Clear").on_hover_text("Empties this list only. The controller is not touched.").clicked() { self.since = lines.last().and_then(|l| l["seq"].as_u64()).unwrap_or(self.since) }
                let all = || lines.iter().map(|l| text(&l["text"]) + "\n").collect::<String>();
                if controls::icon_button(ui, Icon::Save, "Save To File...").clicked() { saves.start(cx, &format!("{now}.log"), all()) }
                if controls::icon_button(ui, Icon::Copy, "Copy").clicked() { ui.ctx().copy_text(all()) }
                if controls::icon_toggle(ui, Icon::Pause, "Pause Scrolling", self.stay).clicked() { self.stay = !self.stay }
            });
        });
        let h = theme::mono().size + 5.0;
        (ui.spacing_mut().interact_size.y, ui.spacing_mut().item_spacing.y) = (h, 0.0);
        egui::ScrollArea::both().id_salt("log-lines").auto_shrink(false).stick_to_bottom(!self.stay).show_rows(ui, h, lines.len(), |ui, rows| {
            for l in rows.map(|r| lines[r]) { ui.horizontal(|ui| { ui.add_space(theme::sizes().pad); ui.add(egui::Label::new(egui::RichText::new(text(&l["text"])).font(theme::mono())).selectable(true).extend()); }); }
        });
        None
    }

    /// Controller Performance has two halves: what the drivers use, and the processor with its processes.
    pub fn performance(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let half = |s: &mut Self, ui: &mut Ui| controls::toolbar(ui, |ui| { controls::segments(ui, &mut s.processes, &[(false, "Memory of Drivers"), (true, "Processor and Processes")]); });
        if !self.processes { return self.memory(ui, cx, half) }
        let answer = cx.read("tools", "controller_load", self.who.one().with(json!({})));
        title(ui, Page::Memory, |ui| if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("tools/controller_load") });
        half(self, ui);
        ui.horizontal(|ui| { ui.add_space(theme::sizes().pad); self.choose(ui, cx, false) });
        if answer.value.is_none() && let Some(e) = &answer.error { return states::empty(ui, Icon::Sensor, "The processor of this controller cannot be read", &oops::plain(e).0) }
        let old = answer.error.clone();
        let Some(v) = answer.value else { return states::loading(ui, "Asking the controller...") };
        // As often as Composer, and only while this page is open.
        let at = v["at_ms"].as_u64().unwrap_or(0);
        if at != self.load_at { self.load_at = at; self.load_read = Some(Instant::now()) }
        if self.load_read.is_some_and(|t| t.elapsed() > Duration::from_millis(2500)) { self.load_read = Some(Instant::now()); cx.ops.refresh("tools/controller_load") }
        ui.ctx().request_repaint_after(Duration::from_millis(2500));
        if let Some(e) = &old { oops::note(ui, "This could not be read again.", e) }
        controls::padded(ui, |ui| {
            let load: Vec<f64> = v["load"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
            controls::row(ui, "Processor", |ui| controls::value(ui, &format!("{:.0}% in use by the processes below", v["cpu_percent"].as_f64().unwrap_or(0.0))));
            if let [a, b, c] = load[..] { controls::row(ui, "Processor load", |ui| controls::value(ui, &format!("{a:.2} in the last minute, {b:.2} in 5 minutes, {c:.2} in 15 minutes"))); }
            if let (Some(u), Some(t)) = (v["memory_used"].as_f64(), v["memory_total"].as_f64()) { controls::row(ui, "Memory", |ui| controls::value(ui, &format!("{} of {} in use", size(u), size(t)))); }
        });
        const COLS: &[Column] = &[Column::new("name", "Process", 200.0).grow(), Column::new("pid", "PID", 70.0).right(), Column::new("cpu", "CPU (%)", 80.0).right(), Column::new("memory", "Memory (KB)", 110.0).right()];
        let none = vec![];
        let rows = v["processes"].as_array().unwrap_or(&none);
        if self.procs.sort.is_none() { self.procs.sort = Some((3, false)) }
        self.procs.view(COLS, rows.len(), |r| rows[r]["pid"].as_i64().unwrap_or(0)).single().empty("The controller named no process")
            .text(|r, k| { let p = &rows[r]; match k { 0 => text(&p["name"]), 1 => text(&p["pid"]), 2 => p["cpu_percent"].as_f64().map(|c| format!("{c:.0}")).unwrap_or_default(), _ => kit::say::kb(p["memory_bytes"].as_f64().unwrap_or(0.0) as u64).to_string() }.into() })
            .icon(|_| (Icon::Controller, None)).show(ui);
    }

    fn memory(&mut self, ui: &mut Ui, cx: &mut Cx, half: impl Fn(&mut Self, &mut Ui)) {
        let answer = cx.read("tools", "memory", json!({}));
        title(ui, Page::Memory, |ui| {
            if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("tools/memory") }
            if controls::button(ui, Icon::None, "Start Again").on_hover_text("Forgets the line and the changes so far, and counts from now").clicked() { self.first.clear(); self.seen.clear(); self.last_at = 0 }
        });
        half(self, ui);
        let Some(v) = answer.tell(ui, cx.ops, "tools/memory", "Reading memory use...") else { return };
        // One reading every ten seconds while this page is open.
        if self.seen.back().is_none_or(|(t, _)| t.elapsed() > Duration::from_secs(10)) && v["at_ms"].as_u64() == Some(self.last_at) && self.last_at != 0 { cx.ops.refresh("tools/memory") }
        ui.ctx().request_repaint_after(Duration::from_secs(10));
        let number = |label: &str| v["director"]["numbers"].as_array().into_iter().flatten().find(|n| n["label"] == label).and_then(|n| n["value"].as_f64());
        let director = v["director"]["in_use_bytes"].as_f64().or_else(|| number("In use by application"));
        let drivers = v["devices_total"].as_f64().filter(|t| *t > 0.0);
        // The line follows Director, or the drivers together where Director does not say.
        let used = director.or(drivers);
        let rows = self.mem_rows.get(&v, |v| v["devices"].as_array().into_iter().flatten().map(|d| Use { id: d["id"].as_i64().unwrap_or(0), name: text(&d["name"]), room: text(&d["room"]), bytes: d["usage"].as_f64(), text: text(&d["usage_text"]), level: text(&d["level"]), says: text(&d["says"]) }).collect());
        if v["at_ms"].as_u64() != Some(self.last_at) {
            self.last_at = v["at_ms"].as_u64().unwrap_or(1);
            if let Some(b) = used { self.seen.push_back((Instant::now(), b)); if self.seen.len() > 720 { self.seen.pop_front(); } }
            for u in rows { if let Some(b) = u.bytes { self.first.entry(u.id).or_insert(b); } }
        }
        if used.is_none() && self.seen.is_empty() && rows.is_empty() {
            return states::empty(ui, Icon::Sensor, "This controller does not report its memory", "The controller answered, but without numbers. A real controller lists its own use and that of every driver here.");
        }
        controls::padded(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(used.map(size).unwrap_or("Not reported".into())).font(egui::FontId::new(theme::sizes().title, theme::semibold())).color(theme::colors().strong));
                controls::hint(ui, if director.is_some() { "in use by Director" } else { "in use by all drivers together. This controller does not say how much Director itself uses." });
                if let Some(t) = drivers.filter(|_| director.is_some()) { ui.add_space(theme::sizes().pad); ui.label(size(t)); controls::hint(ui, "in all drivers together"); }
            });
            chart(ui, &self.seen);
        });
        if let Some(e) = v["devices_error"].as_str() { states::note(ui, Icon::Warning, e) }
        if let Some(left) = cx.read("tools", "memory_left", json!({})).value.filter(|l| l["state"] == "bad") {
            states::note(ui, Icon::Error, &format!("{} A restart gives the memory back at once. If a driver below is marked, it comes again until that driver is mended.", text(&left["says"])));
            controls::padded(ui, |ui| { ui.horizontal(|ui| {
                if controls::button_with(ui, Icon::Restart, "Restart Director...", controls::Tone::Normal, cx.ops.is_connected(), "Connect to a system first").on_hover_text("The quicker way: about a minute. Asks first").clicked() && let Some((what, names, _, still)) = RESTARTS.iter().find(|r| r.1 == "director") { self.ask = Some(restart(names, what, still, &Who::Here)) }
                if controls::button_with(ui, Icon::Power, "Reboot Controller...", controls::Tone::Normal, cx.ops.is_connected(), "Connect to a system first").on_hover_text("The whole controller: a few minutes. Asks first").clicked() { self.ask = Some(reboot()) }
            }); });
        }
        // The controller notes the memory of every driver each hour. That tells a leak at once, without watching first.
        let past = cx.read("tools", "driver_memory", json!({}));
        let weeks: HashMap<i64, (f64, String, String)> = past.value.as_ref().and_then(|p| p["drivers"].as_array()).into_iter().flatten().filter_map(|d| Some((d["id"].as_i64()?, (d["per_day"].as_f64().unwrap_or(0.0), text(&d["level"]), text(&d["says"]))))).collect();
        // What it uses now counts as well: a driver that was mended or started anew has given its memory back.
        let judged = |u: &Use| -> (&str, String) {
            if u.level == "bad" { return ("bad", u.says.clone()) }
            match weeks.get(&u.id) { Some((_, l, says)) if !l.is_empty() && u.bytes.is_none_or(|b| b > 2e6) => (if l == "bad" { "bad" } else { "look" }, says.clone()), _ => ("", String::new()) }
        };
        let mut bad: Vec<&Use> = rows.iter().filter(|u| judged(u).0 == "bad").collect();
        bad.sort_by(|a, b| b.bytes.unwrap_or(0.0).total_cmp(&a.bytes.unwrap_or(0.0)));
        for u in &bad {
            let says = judged(u).1;
            states::note(ui, Icon::Error, &if says.starts_with(&u.name) { says } else { format!("{}: {says}", u.name) });
        }
        if !bad.is_empty() { controls::padded(ui, |ui| { controls::hint(ui, "What to do: update this driver, or ask its maker for a mended one. Until then a restart of Director gives the memory back, and it fills up again. Removing the driver is the last resort: its programming goes with it."); }); }
        let first = &self.first;
        let grew = |u: &Use| u.bytes.zip(first.get(&u.id)).map(|(b, f)| b - f).unwrap_or(0.0);
        // What the numbers mean, before the numbers.
        let since = self.seen.front().map(|s| s.0.elapsed().as_secs_f64()).unwrap_or(0.0);
        let worst = rows.iter().filter(|u| grew(u) > 1e6).max_by(|a, b| grew(a).total_cmp(&grew(b)));
        match worst {
            Some(u) => states::note(ui, Icon::Warning, &format!("{} took {} more in {}. If it goes on like that without end, update or remove this driver. Once is nothing to worry about.", u.name, size(grew(u)), kit::when::lasts(since))),
            _ if !bad.is_empty() => {}
            None if past.busy && weeks.is_empty() => controls::padded(ui, |ui| { controls::hint(ui, "Reading what the controller noted about every driver in the last weeks..."); }),
            None if !weeks.is_empty() => states::note(ui, Icon::Ok, &format!("{} A normal driver uses under 2 MB; up and down again is healthy.", past.value.as_ref().map(|p| text(&p["says"])).unwrap_or_default())),
            None if since < 60.0 => controls::padded(ui, |ui| { controls::hint(ui, "A normal driver uses under 2 MB; up and down again is healthy. What matters is one that keeps growing: leave this page open and it is named here."); }),
            None => states::note(ui, Icon::Ok, &format!("No driver has grown by more than 1 MB in {}. Nothing to do here.", kit::when::lasts(since))),
        }
        let c = theme::colors();
        if self.mem.sort.is_none() { self.mem.sort = Some((2, false)) }
        let out = self.mem.view(MEMORY, rows.len(), |r| rows[r].id).single().empty("This controller does not report its drivers one by one")
            .text(|r, k| { let u = &rows[r]; match k { 0 => u.name.as_str().into(), 1 => u.room.as_str().into(), 2 => u.bytes.map(|b| kit::say::kb(b as u64).to_string()).unwrap_or_else(|| u.text.clone()).into(), 3 => match grew(u) { 0.0 => "".into(), g => format!("{}{:.0}", if g > 0.0 { "+" } else { "-" }, g.abs() / 1e3).into() }, _ => weeks.get(&u.id).filter(|w| w.0 >= 1024.0).map(|w| format!("+{}", kit::say::kb(w.0 as u64))).unwrap_or_default().into() } })
            .icon(|_| (Icon::Driver, None))
            .mark(|r| match judged(&rows[r]).0 { "bad" => Some((Icon::Error, "This driver is leaking memory")), "look" => Some((Icon::Warning, "Grows slowly: worth a look")), _ => None })
            .tone(|r| match judged(&rows[r]).0 { "bad" => Some(c.danger), "look" => Some(c.warn), _ => (grew(&rows[r]) > 1e6).then_some(c.warn) }).tip(|r| judged(&rows[r]).1).show(ui);
        out.menu(|ui, id| if menu::item(ui, Icon::Jump, "Show in System Design", "").clicked() { cx.publish(Msg::OpenItem { area: "system", id }) });
        if let Some(id) = out.activated { cx.publish(Msg::OpenItem { area: "system", id }) }
    }

    pub fn network(&mut self, ui: &mut Ui, cx: &mut Cx) {
        // Only what the open part shows is asked for: the list of what was discovered takes the controller some seconds.
        let part_now = self.net;
        let net = (matches!(part_now, Net::Sessions | Net::Servers)).then(|| cx.read("tools", "network", json!({})));
        let found = (part_now == Net::Found).then(|| cx.read("tools", "devices", json!({})));
        title(ui, Page::Network, |ui| {
            if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("tools/network"); cx.ops.refresh("tools/devices"); cx.ops.refresh("connections/available"); cx.ops.refresh("tools/controller_network") }
            if let Some(a) = net.as_ref().and_then(|n| n.value.as_ref()).and_then(|v| v["local_address"].as_str()).filter(|a| !a.is_empty()) { controls::hint(ui, &format!("Controller: {a}")); }
        });
        controls::toolbar(ui, |ui| {
            if controls::segments(ui, &mut self.net, &[(Net::Sessions, "Network Sessions"), (Net::Servers, "Ports Drivers Listen On"), (Net::Found, "Discovered"), (Net::Controller, "This Controller")]) { self.nets = Table::default() }
            if self.net != Net::Controller { controls::search(ui, &mut self.nets.filter, "Search", 0.0); } });
        // Another part was chosen in this picture: its answer comes with the next one.
        if self.net != part_now { ui.ctx().request_repaint(); return }
        if self.net == Net::Controller {
            ui.horizontal(|ui| { ui.add_space(theme::sizes().pad); self.choose(ui, cx, false) });
            let answer = cx.read("tools", "controller_network", self.who.one().with(json!({})));
            if answer.value.is_none() && let Some(e) = &answer.error { return states::empty(ui, Icon::Network, "The controller does not tell its own network settings", &oops::plain(e).0) }
            let Some(v) = answer.tell(ui, cx.ops, "tools/controller_network", "Asking the controller...") else { return };
            controls::padded(ui, |ui| for r in v["rows"].as_array().into_iter().flatten() { controls::row(ui, &text(&r["name"]), |ui| controls::value(ui, &text(&r["value"]))); });
            return;
        }
        const SESSIONS: &[Column] = &[Column::new("device", "Device", 135.0).grow(), Column::new("room", "Room", 90.0).grow(), Column::new("name", "Session", 100.0).grow(), Column::new("address", "IP Address", 115.0), Column::new("port", "Port", 60.0).right(), Column::new("state", "Status", 85.0)];
        const SERVERS: &[Column] = &[Column::new("device", "Device", 180.0).grow(), Column::new("room", "Room", 120.0).grow(), Column::new("port", "Port", 80.0).right(), Column::new("type", "Type", 80.0), Column::new("connections", "Connected now", 120.0).right()];
        const FOUND: &[Column] = &[Column::new("model", "Model", 130.0).grow(), Column::new("manufacturer", "Manufacturer", 110.0).grow(), Column::new("address", "IP Address", 115.0), Column::new("devicetype", "Type", 115.0).grow(), Column::new("c4i", "Driver", 115.0).grow(), Column::new("used", "In the project", 125.0).grow()];
        let (part, cols) = match self.net { Net::Sessions => ("connections", SESSIONS), Net::Servers => ("servers", SERVERS), _ => ("physical", FOUND) };
        let (what, reading) = if self.net == Net::Found { ("tools/devices", "The controller lists what it has found on the network. This takes some seconds...") } else { ("tools/network", "Reading which devices the drivers are connected to...") };
        let Some(v) = found.or(net).and_then(|a| a.tell(ui, cx.ops, what, reading)) else { return };
        // Which of them the project has already: by the number a device gives itself, else by its address.
        let heard = (self.net == Net::Found).then(|| cx.read("connections", "available", json!({})));
        let unknown = heard.as_ref().is_some_and(|h| h.value.is_none() && !h.busy);
        let used = heard.and_then(|h| h.value);
        if let Some(e) = v[part]["error"].as_str().filter(|_| self.net != Net::Found || everything(&v).is_empty()) { return states::empty(ui, Icon::Network, "The controller did not answer this", e) }
        let rows = self.net_rows.get(&v, |v| [("connections", SESSIONS), ("servers", SERVERS), ("physical", FOUND)].into_iter().map(|(part, cols)| (part, if part == "physical" { net_rows(&json!(everything(v)), cols) } else { net_rows(&v[part]["rows"], cols) })).collect());
        let empty = vec![];
        let mut rows = rows.get(part).unwrap_or(&empty).clone();
        if self.net == Net::Found {
            for (row, from) in rows.iter_mut().zip(&everything(&v)) {
                let (id, name) = in_project(from, used.as_deref());
                row.0 = id;
                if let Some(t) = row.1.last_mut() { *t = if unknown { "Not known".into() } else if used.is_none() { "Looking...".into() } else if id > 0 { name } else { "Not yet".into() } }
            }
            let one = self.nets.one().and_then(|r| rows.get(r as usize)).filter(|r| r.0 == 0 && used.is_some());
            controls::toolbar(ui, |ui| {
                let off = if unknown { "The controller did not say which ones the project has. Press Refresh" } else if used.is_none() { "Looking which ones the project has" } else if one.is_none() { "Select a device that is not in the project yet" } else { "" };
                if controls::button_with(ui, Icon::Add, "Add to the Project...", controls::Tone::Normal, off.is_empty(), off).on_hover_text("Opens System Design with what was discovered. Nothing is added on this click.").clicked() { cx.publish(Msg::Show("system")); 
                    // By its address it is marked there at once; without one the list of them opens.
                    let at = one.map(|r| r.1[2].clone()).filter(|a| a.parse::<std::net::IpAddr>().is_ok());
                    cx.publish(match at { Some(a) => Msg::Other { to: "system", what: "add_found", data: json!({ "address": a }) }, None => Msg::Other { to: "system", what: "items", data: json!("discovered") } })
                }
            });
        }
        let rows = &rows;
        let c = theme::colors();
        let out = self.nets.view(cols, rows.len(), |r| r as i64).single().empty(if part == "physical" { "Nothing has announced itself to the controller" } else { "Nothing here" })
            .text(|r, k| rows[r].1[k].as_str().into())
            .icon(|r| { let s = rows[r].1.last().map(String::as_str).unwrap_or(""); (Icon::Network, match s { "Online" | "Connected" => Some(c.ok), "Offline" => Some(c.danger), "Not yet" => Some(c.warn), _ => None }) }).show(ui);
        let item = |r: i64| rows.get(r as usize).map(|r| r.0).filter(|i| *i > 0);
        let ip = cols.iter().position(|c| c.key == "address");
        out.menu(|ui, r| {
            if let Some(id) = item(r) && menu::item(ui, Icon::Jump, "Show in System Design", "").clicked() { cx.publish(Msg::OpenItem { area: "system", id }) }
            // What the area Network can do with something that has an address.
            if let Some(a) = ip.map(|i| rows[r as usize].1[i].clone()).filter(|a| a.parse::<std::net::IpAddr>().is_ok()) {
                for (icon, says, what) in [(Icon::Network, "Show in Network", "device"), (Icon::Online, "Ping", "ping"), (Icon::Serial, "Terminal", "terminal")] {
                    if menu::item(ui, icon, says, "").clicked() { cx.publish(Msg::Show("net")); cx.publish(Msg::Other { to: "net", what, data: json!({ "address": a }) }) }
                }
            }
            if menu::item(ui, Icon::Copy, "Copy the row", "").clicked() { ui.ctx().copy_text(rows[r as usize].1.join("\t")) }
        });
        if let Some(id) = out.activated.and_then(item) { cx.publish(Msg::OpenItem { area: "system", id }) }
    }

    /// Update Manager: what runs where. Composer's columns: Name, IP Address, Room, Current Version, Status.
    pub fn update(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<Page> {
        let answer = cx.read("tools", "update_state", json!({}));
        let state = answer.value.as_ref().map(|v| (v["start_here"] == true, matches!(v["state"].as_str(), Some("updating" | "pending")))).unwrap_or_default();
        title(ui, Page::Update, |ui| {
            let busy = self.jobs.running(|t| matches!(t, Todo::Offers));
            if state.1 {
                let off = if self.jobs.running(|t| matches!(t, Todo::CallOff)) { "One moment" } else { "" };
                if controls::button_with(ui, Icon::Stop, "Call Off...", controls::Tone::Normal, off.is_empty(), off).clicked() { self.ask = Some(Ask::danger("Call off the update?", "What is being installed now is finished. What waits is not installed, so devices may be left on different versions.", "Call Off", Todo::CallOff)) }
            } else {
                let off = if busy { "Asking Control4" } else if !state.0 { "This controller has no Update Manager that answers" } else { "" };
                if controls::button_with(ui, Icon::Search, if busy { "Looking..." } else { "Look for Updates" }, controls::Tone::Primary, off.is_empty(), off).on_hover_text("Asks Control4 which versions there are. Nothing is installed by this.").clicked() { self.look(cx, true) }
            }
            if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("tools/update_state") }
        });
        // While it updates, the page follows by itself.
        if state.1 {
            if self.updates_at.is_none_or(|t| t.elapsed() > Duration::from_secs(10)) { self.updates_at = Some(Instant::now()); cx.ops.refresh("tools/update_state") }
            ui.ctx().request_repaint_after(Duration::from_secs(2));
        }
        let v = answer.tell(ui, cx.ops, "tools/update_state", "Asking the controller's Update Manager. It takes some seconds to answer...")?;
        let mut controller = false;
        let answered = v["answered"] == true;
        // Ask Control4 what there is as soon as the controller answers, so an update that is waiting shows on its own, without having to find the button first.
        if answered && !state.1 && self.offers.is_none() && self.no_list.is_none() && !self.jobs.running(|t| matches!(t, Todo::Offers)) && !self.looked_update {
            self.looked_update = true;
            self.look(cx, false);
        }
        let newest_here = self.offers.as_ref().and_then(|o| o["versions"].as_array()).into_iter().flatten().find(|v| v["here"] == true).map(|v| text(&v["version"]));
        let lag = self.offers.as_ref().map(behind).unwrap_or_default();
        let mut props = vec![Prop::read("Current version", text(&v["current_version"])).group("Controller")];
        if answered {
            props.push(Prop::read("Update Manager", text(&v["state_text"])).group("Controller"));
            for (k, word) in [("downloaded", "Packages fetched"), ("updated", "Packages installed")] { if v[k].is_object() { props.push(Prop::read(word, format!("{} of {}", text(&v[k]["packages"]), text(&v[k]["of"]))).group("Controller")) } }
            for t in v["targets"].as_array().into_iter().flatten() { props.push(Prop::read(format!("Target version, {}", text(&t["kind"])), format!("{} ({})", text(&t["target_version"]), crate::many(t["devices"].as_u64().unwrap_or(0), "device"))).group("An update is ready for")) }
        }
        let none = vec![];
        let (devices, messages) = (v["devices"].as_array().unwrap_or(&none), v["messages"].as_array().unwrap_or(&none));
        let [top, bottom] = split::rows(ui, "update", [Size::Fixed(if answered { 180.0 } else { 110.0 }, 80.0), Size::Rest(160.0)]);
        pane(ui, top, |ui| kit::scroll(ui, "update-state", |ui| controls::padded(ui, |ui| {
            self.props.show(ui, "update", &props);
            if answered && !state.1 && self.offers.is_some() {
                ui.add_space(4.0);
                match &newest_here {
                    Some(ver) => states::note(ui, Icon::Download, &format!("An update is available: version {ver}. It keeps the project. Start it from \"New version\" below.")),
                    None if lag.is_empty() => states::note(ui, Icon::Ok, "This controller runs the newest version Control4 offers."),
                    None => {}
                }
                // The newest version on the controller is not the whole answer while a device still runs an older one.
                if !lag.is_empty() { states::note(ui, Icon::Warning, &lag) }
            }
        })));
        pane(ui, bottom, |ui| {
            if !answered {
                controller = states::offer(ui, Icon::Controller, "The Update Manager did not answer", &format!("{} Nothing can be updated from here until it answers. Services shows whether its programs run; a reboot of the controller starts it again.", text(&v["note"])), &[(Icon::Controller, "System Info")]).is_some();
                return;
            }
            let offline = v["offline"].as_u64().unwrap_or(0);
            if offline == 1 { states::note(ui, Icon::Warning, "1 device is offline or not identified. An update would leave it out.") }
            if offline > 1 { states::note(ui, Icon::Warning, &format!("{offline} devices are offline or not identified. An update would leave them out.")) }
            if v["updating_controller"] == true { states::note(ui, Icon::Warning, "The controller itself is being updated: the connection goes away in a moment and comes back by itself.") }
            let behind = devices.iter().filter(|d| !text(&d["problem"]).is_empty() && d["online"] != false).count();
            if behind > 0 { states::note(ui, Icon::Warning, &format!("{} did not take the last update. A double click on it says why and what to do.", crate::many(behind as u64, "device"))) }
            self.offered(ui, cx);
            // The other way to a version, in the same place: with what it costs said before the click.
            if cx.ops.is_connected() {
                ui.horizontal(|ui| {
                    ui.add_space(theme::sizes().pad);
                    controls::hint(ui, "An update keeps the project. When one does not get through at all:");
                    if controls::link(ui, "Device Image Updater...").on_hover_text("Installs the system anew and erases the controller, the project too. It asks first, and only with a whole backup.").clicked() { self.wants = Some(("tools.toolbox.image", Who::Here)) }
                });
            }
            for m in messages.iter().rev().take(3) { controls::hint(ui, &text(m)); }
            const COLS: &[Column] = &[Column::new("name", "Name", 110.0).grow(), Column::new("address", "IP Address", 100.0), Column::new("room", "Room", 80.0).grow(), Column::new("version", "Current Version", 110.0).grow(), Column::new("target", "Target Version", 105.0).grow(), Column::new("status", "Status", 80.0).grow()];
            let c = theme::colors();
            let out = self.updates.view(COLS, devices.len(), |r| devices[r]["id"].as_i64().unwrap_or(0)).single().empty("The Update Manager named no device")
                .text(|r, k| { let d = &devices[r]; match k { 0 => text(&d["name"]), 1 => text(&d["address"]), 2 => text(&d["room"]), 3 => text(&d["version"]), 4 => text(&d["target_version"]), _ => { let (s, p) = (text(&d["status"]), text(&d["problem"])); if p.is_empty() { s } else { format!("{s}: {p}") } } }.into() })
                .icon(|r| (Icon::Controller, match devices[r]["online"].as_bool() { Some(true) => Some(c.ok), Some(false) => Some(c.danger), None => None })).show(ui);
            out.menu(|ui, id| if menu::item(ui, Icon::Jump, "Show in System Design", "").clicked() { cx.publish(Msg::OpenItem { area: "system", id }) });
            if let Some(id) = out.activated { self.about = devices.iter().find(|d| d["id"] == id).cloned() }
        });
        if controller { return Some(Page::Controller) }
        None
    }

    pub fn zigbee(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if let Some(r) = self.mesh_job.as_mut().and_then(Job::take) { self.mesh_job = None; match r { Ok(v) => self.mesh_seen = Some(v), Err(e) => oops::error(cx, &e) } }
        let answer = cx.read("tools", "zigbee", json!({}));
        let (state, why) = answer.value.as_ref().map(|v| (text(&v["node_health"]["state"]), text(&v["node_health"]["reason"]))).unwrap_or_default();
        let busy = self.mesh_job.is_some();
        title(ui, Page::Zigbee, |ui| {
            let off = if busy { "It is listening" } else if matches!(state.as_str(), "ready" | "os3") { "" } else { why.as_str() };
            if self.mesh_seen.is_some() && controls::button(ui, Icon::Undo, "Back to the Devices").on_hover_text("The Zigbee devices of the project, without the signal").clicked() { self.mesh_seen = None; self.mesh = Table::default() }
            if controls::button_with(ui, Icon::Zigbee, if busy { "Listening..." } else { "Read signal and routes" }, controls::Tone::Primary, off.is_empty(), off).clicked() { self.mesh_job = Some(cx.run("tools", "zigbee_nodes", json!({ "seconds": 20 }))) }
            if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("tools/zigbee") }
        });
        let Some(v) = answer.tell(ui, cx.ops, "tools/zigbee", "Reading the Zigbee state...") else { return };
        states::note(ui, Icon::Info, &why);
        let [top, bottom] = split::rows(ui, "zigbee", [Size::Fixed(170.0, 90.0), Size::Rest(120.0)]);
        pane(ui, top, |ui| {
            let props: Vec<Prop> = v["controllers"].as_array().into_iter().flatten().flat_map(|c| {
                let g = format!("{} ({})", text(&c["name"]), text(&c["room"]));
                c["zigbee"].as_array().into_iter().flatten().filter(|s| s["answered"] == true).map(move |s| Prop::read(text(&s["label"]), match text(&s["value"]).as_str() { "0" => "No".into(), "1" => "Yes".into(), v => v.to_string() }).group(g.clone())).collect::<Vec<_>>()
            }).collect();
            if props.is_empty() { states::empty(ui, Icon::Zigbee, "No controller answered", "The controllers of this project did not report a Zigbee state.") } else { kit::scroll(ui, "zigbee-state", |ui| controls::padded(ui, |ui| { self.props.show(ui, "zigbee", &props); })) }
        });
        pane(ui, bottom, |ui| {
            let none = vec![];
            if let Some(m) = &self.mesh_seen {
                let nodes = m["nodes"].as_array().unwrap_or(&none);
                let c = theme::colors();
                let note = text(&m["note"]);
                if !note.is_empty() { states::note(ui, Icon::Info, &note) }
                let quiet = m["silent"].as_array().into_iter().flatten().map(text).collect::<Vec<_>>().join(", ");
                if !quiet.is_empty() { states::note(ui, Icon::Warning, &format!("{quiet} did not send its list of devices. Try again in a minute.")) }
                let bad = nodes.iter().filter(|n| !weak(n).is_empty()).count();
                if !nodes.is_empty() { states::note(ui, if bad == 0 { Icon::Ok } else { Icon::Warning }, &if bad == 0 { format!("{} told how they are, and none is weak.", crate::many(nodes.len() as u64, "device")) } else { format!("{bad} of {} need a look. Hold the mouse over one to see why.", crate::many(nodes.len() as u64, "device")) }) }
                let number = |v: &Value| v.as_f64().map(|n| format!("{n:.0}")).unwrap_or_else(|| text(v));
                let out = self.mesh.view(NODES, nodes.len(), |r| r as i64).single().empty("No device was heard in this time")
                    .text(|r, k| { let n = &nodes[r]; match k {
                        0 => [text(&n["name"]), text(&n["product"])].into_iter().find(|p| !p.is_empty()).unwrap_or_else(|| format!("Not in the project ({})", [&n["address"], &n["node"], &n["long_id"]].into_iter().map(text).find(|t| !t.is_empty()).unwrap_or_else(|| (r + 1).to_string()))),
                        1 => text(&n["room"]), 2 => { let s = text(&n["status"]); if s.is_empty() { text(&n["state"]) } else { s } } 3 => number(&n["rssi"]), 4 => number(&n["lqi"]), 5 => n["battery"].as_f64().map(kit::say::percent).unwrap_or_default(), 6 => text(&n["hops"]), 7 => text(&n["last_seen"]), _ => text(&n["firmware"]) }.into() })
                    .tip(|r| { let n = &nodes[r]; let more = n["more"].as_array().into_iter().flatten().map(|p| format!("{}: {}", text(&p[0]), text(&p[1]))).collect::<Vec<_>>().join("\n"); [weak(n), more].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n") })
                    .icon(|_| (Icon::Zigbee, None)).tone(|r| (!weak(&nodes[r]).is_empty()).then_some(c.warn)).show(ui);
                let item = |r: i64| nodes.get(r as usize).and_then(|n| n["device_id"].as_i64());
                out.menu(|ui, r| if let Some(id) = item(r) && menu::item(ui, Icon::Jump, "Show in System Design", "").clicked() { cx.publish(Msg::OpenItem { area: "system", id }) });
                if let Some(id) = out.activated.and_then(item) { cx.publish(Msg::OpenItem { area: "system", id }) }
                return;
            }
            const DEVICES: &[Column] = &[Column::new("name", "Device", 220.0).grow(), Column::new("room", "Room", 150.0), Column::new("file", "Driver", 220.0)];
            let items = v["items"].as_array().unwrap_or(&none);
            let out = self.mesh.view(DEVICES, items.len(), |r| items[r]["id"].as_i64().unwrap_or(0)).single().empty("No Zigbee device in this project")
                .text(|r, k| text(&items[r][["name", "room", "driver_file"][k]]).into()).icon(|_| (Icon::Zigbee, None)).show(ui);
            if let Some(id) = out.activated { cx.publish(Msg::OpenItem { area: "system", id }) }
        });
    }
}

fn information(v: &Value) -> Vec<Prop> {
    let mut out = vec![];
    for f in v["fields"].as_array().into_iter().flatten() {
        // What the controller leaves empty is no fact about it: no row. These three only say something when they are on.
        if matches!(f["key"].as_str(), Some("controller_disabled" | "primary_limited" | "project_locked")) && !matches!(text(&f["display"]).to_lowercase().as_str(), "true" | "1" | "yes") { continue }
        let shown = match f["error"].as_str() { Some(e) => format!("Not answered: {e}"), None => match (text(&f["kind"]).as_str(), text(&f["display"]).as_str()) { (_, "True" | "true") => "Yes".into(), (_, "False" | "false") => "No".into(), ("bool", "0") => "No".into(), ("bool", "1") => "Yes".into(), (_, "") => continue, (_, d) => d.to_string() } };
        out.push(Prop::read(text(&f["label"]), shown).group(text(&f["group"])));
    }
    for x in v["versions"].as_array().into_iter().flatten() { out.push(Prop::read(text(&x["name"]), text(&x["version"])).group("Versions")) }
    for x in v["item_counts"].as_array().into_iter().flatten() { 
        let name = match text(&x["name"]).as_str() { "project" => continue, "proxy" => "Proxies".to_string(), n => { let mut c = n.chars(); c.next().map(|f| f.to_uppercase().chain(c).chain("s".chars()).collect()).unwrap_or_default() } };
        out.push(Prop::read(name, text(&x["count"])).group("In this project"))
     }
    out
}
fn net_rows(rows: &Value, cols: &[Column]) -> Rows {
    rows.as_array().into_iter().flatten().map(|r| {
        let id = r["deviceid"].as_str().and_then(|i| i.parse().ok()).unwrap_or(0);
        (id, cols.iter().map(|c| match (c.key, text(&r[c.key])) {
            // Director's own connections belong to no device.
            ("device", d) if d.is_empty() => if id == 0 && r["name"] == "Director" { "Director".into() } else { "Not known".into() },
            ("address", a) if a.is_empty() => { let u = text(&r["uuid"]); if u.is_empty() { "No address".into() } else { u } }
            // Without an address there is nothing that could be online.
            ("state", _) if text(&r["address"]).is_empty() && text(&r["uuid"]).is_empty() && id != 0 => "Not identified".into(),
            ("state", s) => match s.to_lowercase().as_str() { "online" | "true" | "1" => "Online".into(), "offline" | "false" | "0" => "Offline".into(), "connected" => "Connected".into(), _ => s },
            (_, t) => t,
        }).collect())
    }).collect()
}
/// What the controller has found on the network: the devices it knows, and those that only announced themselves, each once.
fn everything(v: &Value) -> Vec<Value> {
    let mut out: Vec<Value> = v["physical"]["rows"].as_array().cloned().unwrap_or_default();
    let same = |a: &Value, b: &Value| ["uuid", "address"].iter().any(|k| { let (x, y) = (text(&a[k]), text(&b[k])); !x.is_empty() && x.eq_ignore_ascii_case(&y) });
    for g in v["discovered"]["groups"].as_array().into_iter().flatten().flat_map(|g| g["rows"].as_array().into_iter().flatten()) {
        if text(&g["model"]).is_empty() && text(&g["address"]).is_empty() || out.iter().any(|o| same(o, g)) { continue }
        let mut g = g.clone();
        if text(&g["c4i"]).is_empty() { g["c4i"] = g["driver"].clone() }
        out.push(g);
    }
    out
}
/// The device of the project that is this one on the network: its number and its name. 0: none.
fn in_project(row: &Value, available: Option<&Value>) -> (i64, String) {
    let is = |a: &Value, b: &Value| { let (a, b) = (text(a), text(b)); !a.trim().is_empty() && a.trim().eq_ignore_ascii_case(b.trim()) };
    let all = || available.and_then(|v| v["devices"].as_array()).into_iter().flatten().filter(|d| d["used_by"].is_object());
    let hit = all().find(|d| is(&d["uuid"], &row["uuid"])).or_else(|| all().find(|d| is(&d["address"], &row["address"])));
    hit.map(|d| (d["used_by"]["device_id"].as_i64().unwrap_or(0), text(&d["used_by"]["device_name"]))).unwrap_or_default()
}
/// Memory over time. The scale starts near the smallest value: what matters is whether it climbs.
fn chart(ui: &mut Ui, seen: &VecDeque<(Instant, f64)>) {
    let (c, z) = (theme::colors(), theme::sizes());
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 110.0), Sense::hover());
    let resp = controls::named(resp, "Memory over time");
    let p = ui.painter_at(r);
    p.rect_filled(r, 4.0, c.raised);
    if seen.len() < 2 { p.text(r.center(), egui::Align2::CENTER_CENTER, "The line starts with the second reading, in ten seconds", theme::small(), c.muted); return }
    let (lo, hi) = seen.iter().fold((f64::MAX, f64::MIN), |(l, h), (_, b)| (l.min(*b), h.max(*b)));
    let room = ((hi - lo) * 0.15).max(hi * 0.01);
    let (lo, hi) = (lo - room, hi + room);
    let (t0, t1) = (seen.front().unwrap().0, seen.back().unwrap().0);
    let area = r.shrink2(vec2(z.pad, z.pad + 6.0));
    let at = |t: Instant, b: f64| pos2(area.left() + area.width() * ((t - t0).as_secs_f32() / (t1 - t0).as_secs_f32().max(0.001)), area.bottom() - area.height() * ((b - lo) / (hi - lo)) as f32);
    for y in [area.top(), area.center().y, area.bottom()] { p.hline(area.x_range(), y, Stroke::new(1.0, c.line)); }
    p.line(seen.iter().map(|(t, b)| at(*t, *b)).collect(), Stroke::new(2.0, c.accent));
    p.text(area.left_top() - vec2(0.0, 2.0), egui::Align2::LEFT_BOTTOM, size(hi), theme::small(), c.muted);
    p.text(area.left_bottom() + vec2(0.0, 1.0), egui::Align2::LEFT_TOP, size(lo), theme::small(), c.muted);
    if let Some(m) = resp.hover_pos() && let Some((t, b)) = seen.iter().min_by(|a, b| (at(a.0, a.1).x - m.x).abs().total_cmp(&(at(b.0, b.1).x - m.x).abs())) {
        p.circle_filled(at(*t, *b), 4.0, c.accent);
        resp.on_hover_text(format!("{} {} seconds ago", size(*b), t.elapsed().as_secs()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_session_without_an_address_says_so() {
        const COLS: &[Column] = &[Column::new("device", "Device", 1.0), Column::new("address", "IP Address", 1.0), Column::new("state", "Status", 1.0)];
        let rows = net_rows(&json!([{ "deviceid": "38", "device": "Television", "address": "", "state": "" }, { "deviceid": "40", "device": "Amp", "address": "192.0.2.4", "state": "online" }, { "name": "Director", "address": "192.0.2.5", "state": "connected" }]), COLS);
        assert_eq!(rows[0].1, ["Television", "No address", "Not identified"]);
        assert_eq!(rows[1].1, ["Amp", "192.0.2.4", "Online"]);
        assert_eq!(rows[2].1, ["Director", "192.0.2.5", "Connected"]);
    }
    #[test]
    fn why_a_device_did_not_update() {
        let d = |on: bool, now: &str, to: &str, why: &str| stands(&json!({ "online": on, "version": now, "target_version": to, "problem": why }));
        assert!(d(false, "3.4.2", "3.4.3", "did not answer").starts_with("It is offline, so an update leaves it out and it stays on 3.4.2."));
        assert!(d(true, "3.4.2", "3.4.3", "checksum error").contains("The controller says: checksum error."));
        assert_eq!(d(true, "3.4.3.1-res", "3.4.3.1", ""), "It has the version it should have.");
        assert_eq!(d(true, "3.4.2", "3.4.3", ""), "It runs 3.4.2 and would get 3.4.3 with the next update.");
    }
    #[test]
    fn the_devices_behind_the_controller_are_one_sentence() {
        let d = |n: usize| json!({ "behind": (0..n).map(|i| json!({ "id": i, "name": format!("Screen {i}"), "version": "3.2.4.1-res" })).collect::<Vec<_>>() });
        assert_eq!(behind(&d(0)), "");
        assert_eq!(behind(&json!({ "versions": [] })), "", "an answer of an older program has no such list");
        assert_eq!(behind(&d(1)), "1 device is behind the controller: Screen 0 runs 3.2.4.1-res.");
        assert_eq!(behind(&d(5)), "5 devices are behind the controller: Screen 0 runs 3.2.4.1-res, Screen 1 runs 3.2.4.1-res, Screen 2 runs 3.2.4.1-res and 2 more.");
    }
    #[test]
    fn a_weak_zigbee_device_says_what_helps() {
        assert!(weak(&json!({ "rssi": -85.0, "lqi": 200 })).contains("between it and the controller"));
        assert!(weak(&json!({ "rssi": -60.0, "battery": 12.0 })).contains("battery"));
        assert_eq!(weak(&json!({ "rssi": -60.0, "lqi": 200, "battery": 80.0, "status": "Online" })), "");
    }
}
