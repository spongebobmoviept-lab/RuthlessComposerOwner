//! The tools on a made-up session (`session.json`: the shapes of real answers, invented names).
use area::record::Recording;
use area::testing::Bench;
use area::{AreaError, LiveEvent, Msg, Value, json};
use egui::Key;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::{Arc, Mutex};

const BACKUP: &str = "20261222-181500_Demo_Project";

/// The System Manager of a real controller answers here: the shapes are captured, the numbers and names are made up.
fn tape() -> Recording {
    let session = Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap();
    // The scripts as the controller keeps them (`quick`) come before the same ones in the words of the program.
    let scripts = session.answers.iter().find(|a| a.op == "programming").and_then(|a| a.ok.clone()).unwrap();
    session
        .on("tools", "programming", move |a| { let mut v = scripts.clone(); v["quick"] = json!(a["quick"] == true); Ok(v) })
        .on("tools", "controller_logs", |_| Ok(json!({ "levels": ["error", "info", "debug"], "logs": [{ "name": "appled", "type": "program", "level": "debug", "file": "/var/log/debug/appled.log" }, { "name": "silent", "type": "program", "level": "info", "file": null }] })))
        .on("tools", "controller_log_lines", |_| Ok(json!({ "name": "", "running": false, "error": "", "last_seq": 0, "lines": [] })))
        .on("tools", "controller_load", |_| Ok(json!({ "at_ms": 1, "load": [1.01, 1.05, 0.84], "cpu_percent": 14.0, "memory_total": 2.0e9, "memory_used": 7.0e8, "processes": [{ "pid": 3546, "name": "director", "cpu_percent": 12.0, "memory_bytes": 248848384.0 }] })))
        .on("tools", "controllers_other", |_| Ok(json!({ "controllers": [{ "id": 77, "name": "Theater CORE 1", "room": "Theater", "address": "192.0.2.31", "online": true }], "without_address": 0 })))
        .on("tools", "controller_health", |a| Ok(health(if a["id"] == 77 { "Theater CORE 1" } else { "This controller" })))
        .on("tools", "toolbox_jobs", |a| Ok(json!({ "id": a["id"], "name": if a["id"] == 77 { "Theater CORE 1" } else { "Main CORE 3" }, "scripts": 49, "jobs": (["health", "inspector", "light", "thermal", "unused", "intercom", "zigbee", "navigators", "reboot_all", "factory", "image", "airplay"].map(|k| json!({ "key": k, "there": k != "airplay" }))) })))
        .on("tools", "toolbox_output", |_| Ok(json!({ "key": "", "running": false, "lines": [] })))
        .on("tools", "computer_ports", |_| Ok(json!({ "count": 2, "ports": [{ "port": 443, "kind": "TCP", "program": "web server", "pid": 41, "address": "0.0.0.0", "only_here": false }, { "port": 1902, "kind": "UDP", "program": "other", "pid": 42, "address": "0.0.0.0", "only_here": false }], "toolbox": [{ "port": 443, "what": "Secure web (HTTPS)", "free": false, "kind": "TCP", "program": "web server", "pid": 41 }, { "port": 5021, "what": "Director, secure", "free": true, "kind": null, "program": null, "pid": null }], "needs": [{ "port": 1902, "kind": "UDP", "what": "Finding controllers", "free": false, "mine": false, "program": "other" }] })))
        .on("tools", "controller_network", |_| Ok(json!({ "rows": [{ "name": "Subnet mask", "value": "255.255.255.0" }] })))
        .on("system", "engraving", |_| Ok(json!({
            "devices": [{ "id": 30, "row": 30, "name": "Entry Keypad", "room": "Entry", "lux": false,
                "texts": [{ "button": 1, "name": "Top", "text": "Lights", "plain": true, "takes": "line" },
                          { "button": 2, "name": "Bottom", "text": "Away", "plain": true, "takes": "line" }],
                "style": { "FINISH": "white", "TEXT_SIZE": "standard", "ENGRAVING_ALIGNMENT": "center" } }],
            "keypads": 0,
            "choices": { "FINISH": [{ "value": "white", "label": "White" }], "TEXT_SIZE": [{ "value": "standard", "label": "Standard" }], "ENGRAVING_ALIGNMENT": [{ "value": "center", "label": "Center" }] } })))
}
fn health(name: &str) -> serde_json::Value {
    json!({ "id": null, "name": name, "state": "look", "says": format!("It works, but look at this: Memory ({name})"), "note": "The limits are set by this program.",
        "parts": [{ "key": "memory", "name": "Memory", "state": "look", "says": "1.9 GB of 2.1 GB in use, 9% free", "todo": "Little is left." }, { "key": "services", "name": "Services", "state": "ok", "says": "38 of 41 run", "todo": "" }, { "key": "disk", "name": "Disk", "state": "unknown", "says": "Not known", "todo": "This program cannot read it yet." }] })
}
fn open(r: Recording) -> Bench { let mut t = Bench::sized(ui_tools::module(), r, 1280.0, 900.0); t.settle(); t }

/// Every event takes a quarter of a second here, which is too slow for a real double click.
fn double(t: &mut Bench, name: &str) {
    let limit = |t: &Bench, s: f64| t.h.ctx.options_mut(|o| o.input_options.max_double_click_delay = s);
    t.h.run_steps(20);
    use egui_kittest::kittest::Queryable;
    let pos = t.h.get_all_by_label(name).next().unwrap().rect().center();
    limit(t, 0.8);
    t.h.hover_at(pos);
    t.h.step();
    for _ in 0..2 {
        for pressed in [true, false] { t.h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }) }
        t.h.step();
    }
    limit(t, 0.3);
    t.settle();
}

#[test]
fn every_tool_opens_with_real_content() {
    let mut t = open(tape());
    for (tool, sees) in [
        ("System Diagnostics", "control4_ea1_example"), ("Controller Performance", "Air Purifier"), ("Controller Networking", "Hue Bridge"), ("Services", "mediamanager"), ("Logging", "appled"),
        ("Zigbee Health", "Wall Sconces"), ("Update Manager", "Kitchen Touch Screen"), ("Device Logs", "Pause Scrolling"), ("Lua Output", "Loaded 40 channels"), ("Variable Watch", "Guests staying"),
        ("Detective Suite", "Show Events"), ("Connections", "Media Player"), ("Validate Project", "Item 990 is no longer in the project."), ("Backup and Restore", "Back Up Now"),
        ("Compare Projects", "Since the backup"), ("Reports", "No report yet"), ("Command Console", "GetVersionInfo"),
    ] {
        // For experts only: it stands in the list after the switch under it.
        if tool == "Command Console" { assert!(!t.sees(tool)); t.click("Expert Tools"); }
        t.click(tool);
        assert!(t.sees(sees), "{tool} should show {sees}");
        assert!(!t.sees("Try again"), "{tool} shows an error");
    }
}
/// His house, December 25: a plug driver had 91 MB, and nothing said that this is bad.
#[test]
fn a_leaking_driver_is_marked_and_the_page_says_what_to_do() {
    let row = |id: i64, name: &str, usage: f64, level: Value, says: &str| json!({ "id": id, "name": name, "room": "Living", "usage": usage, "usage_text": "", "level": level, "says": says });
    let past = |id: i64, name: &str, day: f64, level: Value, says: &str| json!({ "id": id, "name": name, "from": 5.0e5, "to": 9.0e6, "days": 14.0, "per_day": day, "level": level, "says": says });
    let leak = "Smart Plug grew from 0.5 MB to 9 MB in 14 days and never gave it back. This driver is leaking: sooner or later it makes the whole house slow.";
    let mut t = open(tape()
        .on("tools", "memory", move |_| Ok(json!({ "at_ms": 5, "director": { "in_use_bytes": 6.0e8 }, "devices_total": 1.0e8, "devices": [
            row(1, "Smart Plug", 9.0e6, Value::Null, ""), row(2, "Big One", 9.1e7, json!("bad"), "87 MB is far too much: a normal driver uses under 2 MB."), row(3, "Mended Plug", 2.3e5, Value::Null, ""), row(4, "Doorbell", 7.0e6, Value::Null, "")] })))
        .on("tools", "driver_memory", move |_| Ok(json!({ "bad": 2, "look": 0, "judged": 4, "says": "2 drivers are leaking memory.", "drivers": [
            past(1, "Smart Plug", 6.0e5, json!("bad"), leak), past(3, "Mended Plug", 6.0e6, json!("bad"), "Mended Plug grew."), past(4, "Doorbell", 100.0, Value::Null, "")] }))));
    {
        let w = t.world();
        let (undo, ctx) = (&mut area::Undo::default(), egui::Context::default());
        let mut cx = area::Cx { ctx: &ctx, ops: &w.ops, shared: &mut w.shared, settings: &mut w.settings, undo, outbox: &mut w.outbox };
        w.areas[0].run("tools.memory", &mut cx);
    }
    t.settle();
    use egui_kittest::kittest::Queryable;
    let has = |part: &str| t.h.query_all_by_label_contains(part).count();
    assert!(has("Smart Plug grew from 0.5 MB to 9 MB") > 0 && has("Big One: 87 MB is far too much") > 0 && has("What to do: update this driver") > 0);
    assert_eq!(has("Mended Plug grew"), 0, "it gave its memory back: no alarm any more");
}
/// Almost no memory left: the page says it and has both ways out. System Design can ask for the restart, too.
#[test]
fn a_controller_without_memory_can_be_restarted_right_there() {
    let bad = |_: &Value| Ok(json!({ "state": "bad", "free": 0.05, "says": "The controller is almost out of memory. That makes everything in the house slow." }));
    let mut t = open(tape().on("tools", "memory", |_| Ok(json!({ "at_ms": 5, "director": { "in_use_bytes": 6.0e8 }, "devices_total": 1.0e8, "devices": [] }))).on("tools", "memory_left", bad)
        .on("tools", "controllers_other", |_| Ok(json!({ "controllers": [{ "id": 77, "name": "Office EA-1", "online": true }], "without_address": 0 }))));
    let tell = |t: &mut Bench, what: &'static str, data: Value| {
        let w = t.world();
        let (undo, ctx) = (&mut area::Undo::default(), egui::Context::default());
        let mut cx = area::Cx { ctx: &ctx, ops: &w.ops, shared: &mut w.shared, settings: &mut w.settings, undo, outbox: &mut w.outbox };
        w.areas[0].receive(area::Msg::Other { to: "tools", what, data }, &mut cx);
        t.settle();
    };
    use egui_kittest::kittest::Queryable;
    tell(&mut t, "open", json!("tools.memory"));
    assert!(t.h.query_all_by_label_contains("almost out of memory").next().is_some() && t.sees("Restart Director..."));
    t.click("Reboot Controller...");
    assert!(t.sees("Reboot the controller?") && t.calls("tools", "controller_reboot").is_empty(), "it asks first");
    t.click("Cancel");
    tell(&mut t, "reboot", json!({ "id": 77, "name": "Office EA-1", "alone": false }));
    assert!(t.sees("Reboot Office EA-1?"), "another controller, not the connected one");
    t.click("Reboot Controller");
    assert_eq!(t.calls("tools", "controller_reboot"), [json!({ "id": 77, "confirm": true })]);
}
#[test]
fn every_page_is_a_command() {
    let mut t = open(tape());
    let w = t.world();
    let undo = &mut area::Undo::default();
    let ctx = egui::Context::default();
    let cx = area::Cx { ctx: &ctx, ops: &w.ops, shared: &mut w.shared, settings: &mut w.settings, undo, outbox: &mut w.outbox };
    let all = w.areas[0].commands(&cx);
    // The menu has one line for a page; its tabs and Composer's other names are for the search.
    let (pages, names): (Vec<_>, Vec<_>) = all.iter().partition(|c| c.menu == "Tools");
    assert_eq!(pages.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["System Manager", "Zigbee Health", "Detective Suite", "Reports", "Device Logs", "System Diagnostics", "C4 ToolBox", "Maintenance", "Update Manager", "Account Services...", "Controller Migration...", "Validate Project", "Backup and Restore", "Compare Projects", "This Computer", "Variable Watch"]);
    assert!(all.iter().all(|c| c.off.is_none()));
    let (clear, names): (Vec<_>, Vec<_>) = names.into_iter().partition(|c| c.id == "tools.clear_project");
    assert_eq!((clear[0].menu, clear[0].shortcut), ("File", Some(egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::N))), "Clear Project stands where Composer has it");
    for word in ["Controller Performance", "Lua Output", "Clear Project", "Services"] { assert!(all.iter().any(|c| c.title.contains(word)), "the search finds nothing for {word}"); }
    assert!(names.iter().all(|c| c.menu.is_empty()));
    // No command was lost: an AI uses them.
    for id in ["system", "memory", "network", "zigbee", "update", "events", "variables", "lua", "detective", "all_connections", "programming", "check", "backup", "compare", "report", "console"] { assert!(all.iter().any(|c| c.id.strip_prefix("tools.") == Some(id)), "{id} is gone"); }
    // One key, one command.
    let mut keys: Vec<_> = all.iter().flat_map(|c| [c.shortcut, c.also_key]).flatten().map(|k| format!("{k:?}")).collect();
    let n = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!((n, keys.len()), (9, 9));
    let check = all.iter().find(|c| c.id == "tools.check").unwrap();
    assert_eq!(check.shortcut, Some(egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::F5)), "Validate Project is Ctrl+F5 in Composer");
}
/// Composer's Update Manager: Name, IP Address, Room, Current Version, Status; and a warning about what is offline.
#[test]
fn the_update_manager_shows_every_device_and_warns_about_one_that_is_offline() {
    let mut t = open(tape());
    t.click("Update Manager");
    assert!(t.sees("Current Version") && t.sees("IP Address") && t.sees("Idle: no update is running"));
    // A row is known to a test by its first cell.
    assert!(t.sees("Rack Controller") && t.sees("Kitchen Touch Screen") && t.sees("Status"));
    assert!(t.sees("1 device is offline or not identified. An update would leave it out."));
    assert!(!t.sees("Start Update..."), "nothing can be started before Control4 was asked what there is");
    // A controller without an update service says so instead of showing an empty list.
    let mut t = open(tape().on("tools", "update_state", |_| Ok(json!({ "answered": false, "current_version": "4.3.0.1", "virtual": true, "devices": [], "messages": [], "targets": [], "note": "This is a virtual controller: the controller software running on a PC. It has no update service, so it cannot be updated." }))));
    t.click("Update Manager");
    assert!(t.sees("The Update Manager did not answer") && t.sees("4.3.0.1"));
}
/// An OS update: looked for, backed up, named, and only then sent.
#[test]
fn an_os_update_starts_only_with_a_backup_and_the_name_typed() {
    let offers = |backup: bool| move |_: &serde_json::Value| Ok(json!({ "current_version": "3.4.2.1-res", "project": "Lake House", "backup": backup, "versions": [{ "version": "4.3.0.2-res", "here": false, "why_not": "Control4 decides for each house." }, { "version": "3.4.3.2-res", "here": true, "why_not": "" }, { "version": "3.4.3.1-res", "here": true, "why_not": "" }] }));
    let started = |_: &serde_json::Value| Ok(json!({ "started": true, "note": "The update has started." }));
    let mut t = open(tape().on("tools", "update_versions", offers(false)).on("tools", "update_start", started));
    t.click("Update Manager");
    t.click("Look for Updates");
    assert!(t.sees("Also offered: 4.3.0.2-res. Control4 decides for each house.") && t.sees("Back Up Now"), "the backup is made right here");
    t.click("Start Update...");
    assert!(!t.sees("Update to 3.4.3.2-res?"), "no backup, no update");
    let mut t = open(tape().on("tools", "update_versions", offers(true)).on("tools", "update_start", started));
    t.click("Update Manager");
    t.click("Look for Updates");
    t.click("Start Update...");
    assert!(t.sees("Update to 3.4.3.2-res?"));
    t.fill("Its name", "Lake");
    t.click("Start the Update");
    assert!(t.calls("tools", "update_start").is_empty(), "not the name");
    t.fill("Its name", "lake house");
    t.click("Start the Update");
    assert_eq!(t.calls("tools", "update_start"), [json!({ "version": "3.4.3.2-res", "typed": "lake house", "confirm": true })]);
    assert!(t.sees("The update has started.") && !t.sees("Update to 3.4.3.2-res?"));
}
/// The owner's house, January 1: the controller ran the newest version and one touch screen an older one, and the page only
/// said that all was well. The controller's own version brings the screen up, behind the same window and the same backup.
#[test]
fn a_device_behind_the_controller_is_named_and_brought_up_with_the_controllers_version() {
    const NOW: &str = "3.4.3.741643-res";
    let device = |id: i64, name: &str, version: &str| json!({ "id": id, "name": name, "room": "Kitchen", "address": "192.0.2.31", "version": version, "target_version": "", "status": "Idle", "online": true, "problem": "", "kind": "" });
    let state = move |_: &serde_json::Value| Ok(json!({ "answered": true, "start_here": true, "state": "idle", "state_text": "Idle: no update is running", "offline": 0, "current_version": NOW, "virtual": false, "note": "", "targets": [], "messages": [],
        "devices": [device(12, "Rack Controller", NOW), device(40, "T4 10\" Tabletop Touch Screen", "3.2.4.615802-res")] }));
    let offers = |backup: bool, behind: bool, newer: bool| move |_: &serde_json::Value| Ok(json!({ "current_version": NOW, "project": "Lake House", "backup": backup,
        "versions": if newer { json!([{ "version": "3.4.4.1-res", "here": true, "why_not": "" }]) } else { json!([]) },
        "behind": if behind { json!([{ "id": 40, "name": "T4 10\" Tabletop Touch Screen", "version": "3.2.4.615802-res" }]) } else { json!([]) },
        "catch_up": { "version": NOW, "here": behind, "why_not": if behind { "" } else { "Every device already runs 3.4.3.741643-res." } } }));
    let started = |a: &serde_json::Value| Ok(json!({ "started": true, "note": format!("The update to {} has started.", a["version"].as_str().unwrap_or("")) }));
    let page = |backup: bool, behind: bool, newer: bool| { let mut t = open(tape().on("tools", "update_state", state).on("tools", "update_versions", offers(backup, behind, newer)).on("tools", "update_start", started)); t.click("Update Manager"); t.click("Look for Updates"); t };
    let said = "1 device is behind the controller: T4 10\" Tabletop Touch Screen runs 3.2.4.615802-res.";
    let (button, window) = ("Update Devices to 3.4.3.741643-res...", "Update devices to 3.4.3.741643-res?");
    // Every device is where the controller is: the page says so, and there is nothing to press.
    let t = page(true, false, false);
    assert!(t.sees("This controller runs the newest version Control4 offers.") && !t.sees(said) && !t.sees(button), "{:?}", t.names());
    // One is behind: it is named, and without a backup nothing starts.
    let mut t = page(false, true, false);
    assert!(t.sees(said) && !t.sees("This controller runs the newest version Control4 offers.") && t.sees("Back Up Now"), "{:?}", t.names());
    t.click(button);
    assert!(!t.sees(window), "no backup, no update");
    let mut t = page(true, true, false);
    assert!(t.sees(said) && !t.sees("Start Update..."), "{:?}", t.names());
    t.click(button);
    assert!(t.sees(window) && t.calls("tools", "update_start").is_empty(), "{:?}", t.names());
    t.fill("Its name", "Lake");
    t.click("Start the Update");
    assert!(t.calls("tools", "update_start").is_empty(), "not the name");
    t.fill("Its name", "lake house");
    t.click("Start the Update");
    assert_eq!(t.calls("tools", "update_start"), [json!({ "version": NOW, "typed": "lake house", "confirm": true })]);
    assert!(t.sees("The update to 3.4.3.741643-res has started.") && !t.sees(window));
    // With a newer version offered too, each button asks about its own version.
    let mut t = page(true, true, true);
    assert!(t.sees(said) && t.sees("An update is available: version 3.4.4.1-res. It keeps the project. Start it from \"New version\" below."), "{:?}", t.names());
    t.click(button);
    assert!(t.sees(window));
    t.click("Cancel");
    t.click("Start Update...");
    assert!(t.sees("Update to 3.4.4.1-res?") && !t.sees(window));
    t.fill("Its name", "Lake House");
    t.click("Start the Update");
    assert_eq!(t.calls("tools", "update_start"), [json!({ "version": "3.4.4.1-res", "typed": "Lake House", "confirm": true })]);
}
/// One that runs can be called off, after a question.
#[test]
fn a_running_os_update_can_be_called_off() {
    let mut t = open(tape().on("tools", "update_state", |_| Ok(json!({ "answered": true, "start_here": true, "state": "updating", "state_text": "An update is running", "current_version": "3.4.2.1-res", "devices": [], "messages": [], "targets": [], "updated": { "packages": 2, "of": 7 } }))).on("tools", "update_cancel", |_| Ok(json!({ "cancelled": true, "note": "The update is called off." }))));
    t.click("Update Manager");
    assert!(t.sees("2 of 7") && !t.sees("Look for Updates"));
    t.click("Call Off...");
    assert!(t.calls("tools", "update_cancel").is_empty());
    t.click("Call Off");
    assert_eq!(t.calls("tools", "update_cancel"), [json!({ "confirm": true })]);
}
#[test]
fn composers_names_open_the_page_they_mean() {
    let mut t = open(tape());
    let w = t.world();
    let undo = &mut area::Undo::default();
    let ctx = egui::Context::default();
    let mut cx = area::Cx { ctx: &ctx, ops: &w.ops, shared: &mut w.shared, settings: &mut w.settings, undo, outbox: &mut w.outbox };
    // System Manager is the list of controllers on the network, which stands in Network Tools.
    w.areas[0].run("tools.c4.sysman", &mut cx);
    let sent = [std::mem::take(cx.outbox), t.world().sent.clone()].concat();
    assert!(sent.contains(&Msg::Show("net")) && sent.contains(&Msg::Other { to: "net", what: "open", data: json!("net.control4") }), "{sent:?}");
}
#[test]
fn a_tab_opens_by_its_command_and_device_logs_remembers_its_tab() {
    let mut t = open(tape());
    let run = |t: &mut Bench, id: &'static str| {
        let w = t.world();
        let undo = &mut area::Undo::default();
        let ctx = egui::Context::default();
        let mut cx = area::Cx { ctx: &ctx, ops: &w.ops, shared: &mut w.shared, settings: &mut w.settings, undo, outbox: &mut w.outbox };
        w.areas[0].run(id, &mut cx);
        t.settle();
    };
    run(&mut t, "tools.memory");
    assert!(t.sees("Memory (KB)"));
    run(&mut t, "tools.logs");
    assert!(t.sees("Director status"), "Messages the first time");
    t.click("Lua Output");
    assert!(t.sees("Execute"));
    run(&mut t, "tools.check");
    run(&mut t, "tools.logs");
    assert!(t.sees("Execute"), "the tab used last");
    run(&mut t, "tools.events");
    assert!(t.sees("Director status"));
}
fn run(t: &mut Bench, id: &'static str) {
    let w = t.world();
    let undo = &mut area::Undo::default();
    let ctx = egui::Context::default();
    let mut cx = area::Cx { ctx: &ctx, ops: &w.ops, shared: &mut w.shared, settings: &mut w.settings, undo, outbox: &mut w.outbox };
    w.areas[0].run(id, &mut cx);
    t.settle();
}
fn send(t: &mut Bench, m: Msg) {
    let w = t.world();
    let undo = &mut area::Undo::default();
    let ctx = egui::Context::default();
    let mut cx = area::Cx { ctx: &ctx, ops: &w.ops, shared: &mut w.shared, settings: &mut w.settings, undo, outbox: &mut w.outbox };
    w.areas[0].receive(m, &mut cx);
    t.settle();
}
/// Seen on the test controller: the title of the window kept the name of the project that was cleared.
#[test]
fn the_end_of_a_restore_reads_everything_again() {
    let mut t = open(tape());
    t.click("Validate Project");
    let event = |t: &mut Bench, state: &str| { t.world().ops.put(LiveEvent { kind: "event", name: "tools.backup".into(), data: json!({ "what": "clear", "state": state }) }); t.settle(); t.calls("tools", "check").len() };
    let during = event(&mut t, "running");
    assert!(event(&mut t, "done") > during);
}
/// Composer's File > Clear Project. One key press never clears anything.
#[test]
fn clear_project_needs_the_name() {
    let mut t = open(tape().on("tools", "project_clear", |_| Ok(json!({}))));
    t.world().shared.project = "Demo Project".into();
    run(&mut t, "tools.clear_project");
    assert!(t.sees("Its name") && t.sees("Demo Project"));
    t.click("Clear Project");
    assert!(!t.asked("tools", "project_clear"), "the name is not typed yet");
    t.click("Cancel");
    assert!(!t.sees("Its name"));
    run(&mut t, "tools.clear_project");
    t.fill("Its name", "Demo Project");
    t.click("Clear Project");
    assert_eq!(t.calls("tools", "project_clear"), [json!({ "confirm": true })]);
}
#[test]
fn another_page_opens_the_file_window_and_asks_for_a_name() {
    let mut t = open(tape());
    send(&mut t, Msg::Other { to: "tools", what: "open", data: json!("tools.load_file") });
    assert!(t.sees("Load Project") && t.sees("Back Up Now"), "{:?}", t.names());
    let mut t = open(tape());
    send(&mut t, Msg::Other { to: "tools", what: "name_backup", data: json!(BACKUP) });
    assert!(t.sees("Name this backup"));
}
#[test]
fn services_are_words() {
    let mut t = open(tape());
    t.click("Services");
    assert!(t.sees("mediamanager") && t.sees("sshd"));
}
/// Before OS 4 the controller tells it itself. the owner: "what can we do to improve this?"
#[test]
fn the_signal_of_every_zigbee_device_stands_beside_its_name_and_room() {
    let mut t = open(tape().on("tools", "zigbee_nodes", |_| Ok(json!({ "nodes": [
        { "device_id": 234, "name": "Wall Sconces", "room": "Theater", "rssi": -88.0, "lqi": 40, "battery": null, "status": "Online", "last_seen": "Dec 24, 2026", "more": [["Channel", "15"]] },
        { "device_id": 50, "name": "Remote Control", "room": "Theater", "rssi": -51.0, "lqi": 200, "battery": 12.0, "status": "Online" }, { "address": "000fff0102", "rssi": -50.0, "lqi": 220 }], "silent": ["Garage EA-1"], "note": "" }))));
    t.click("Zigbee Health");
    t.click("Read signal and routes");
    assert!(t.asked("tools", "zigbee_nodes") && t.sees("Not in the project (000fff0102)"), "{:?}", t.names());
    assert!(t.names().iter().any(|n| n.starts_with("2 of 3 devices need a look")) && t.names().iter().any(|n| n.starts_with("Garage EA-1 did not send")), "{:?}", t.names());
    double(&mut t, "Wall Sconces");
    assert!(t.world().sent.contains(&Msg::OpenItem { area: "system", id: 234 }));
    t.click("Back to the Devices");
    assert!(!t.sees("Not in the project (000fff0102)") && t.sees("Wall Sconces"));
}
#[test]
fn events_arrive_while_the_list_is_open_and_pause_holds_it() {
    let n = Arc::new(Mutex::new(0));
    let count = n.clone();
    let mut t = open(tape().on("tools", "events_recent", move |_| { *count.lock().unwrap() += 1; Ok(json!({ "events": [], "counts": {} })) }));
    t.click("Device Logs");
    let before = *n.lock().unwrap();
    let event = |t: &mut Bench| { t.world().ops.put(LiveEvent { kind: "event", name: "OnVariableChanged".into(), data: json!({}) }); std::thread::sleep(std::time::Duration::from_millis(520)); t.settle() };
    event(&mut t);
    let live = *n.lock().unwrap();
    assert!(live > before, "read again after an event");
    t.click("Pause Scrolling");
    let held = *n.lock().unwrap();
    event(&mut t);
    assert_eq!(*n.lock().unwrap(), held, "nothing is read while it is held");
    // The controller always does something. Only the pages that show it are drawn for it.
    assert_eq!(t.world().areas[0].events(), ["On", "tools.", "migrate."]);
    t.click("Reports");
    assert_eq!(t.world().areas[0].events(), ["tools.", "migrate."]);
}
#[test]
fn a_changed_variable_shows_its_new_value_and_can_be_watched_and_set() {
    let mut t = open(tape().on("agents", "variable_set", |a| Ok(a.clone())));
    t.click("Variable Watch");
    // A device's own value cannot be written here.
    t.click("Light level");
    t.click("Set value...");
    assert!(!t.sees("New value"));
    t.click("Guests staying");
    t.click("Watch");
    assert_eq!(t.world().settings.get("tools.watch"), Some(&json!([[100001, 3]])));
    // Yes or no: two buttons, nothing to type.
    t.click("Set value...");
    t.click("False");
    t.click("Set value");
    assert_eq!(t.calls("agents", "variable_set"), [json!({ "variable_id": 3, "value": "False" })]);
}
/// Seen by the judge: a search took the selected variable off the screen, and "Set value..." still opened it.
#[test]
fn set_value_never_acts_on_a_variable_the_search_has_hidden() {
    let mut t = open(tape().on("agents", "variable_set", |a| Ok(a.clone())));
    t.click("Variable Watch");
    t.click("Guests staying");
    t.click("Search a name, device or room");
    t.h.event(egui::Event::Text("Light level".into()));
    t.settle();
    assert!(!t.sees("Guests staying"), "the search hides it");
    t.click("Set value...");
    assert!(!t.sees("New value") && !t.sees("Set Guests staying"), "nothing is selected any more");
    assert!(t.calls("agents", "variable_set").is_empty());
}
#[test]
fn a_set_value_can_be_taken_back() {
    let mut t = open(tape().on("agents", "variable_set", |a| Ok(a.clone())));
    t.click("Variable Watch");
    t.click("Guests staying");
    // It changed to True a moment ago (the list says so), so that is what Undo brings back.
    t.click("Set value...");
    t.click("False");
    t.click("Set value");
    t.settle();
    assert_eq!(t.world().undo.next_undo(), Some("set Guests staying"));
    let w = t.world();
    let ops = w.ops.clone();
    w.undo.undo(&ops);
    t.settle();
    assert_eq!(t.calls("agents", "variable_set"), [json!({ "variable_id": 3, "value": "False" }), json!({ "variable_id": 3, "value": "True" })]);
}
#[test]
fn lua_runs_in_the_selected_driver_only() {
    let mut t = open(tape().on("tools", "lua_run", |_| Ok(json!({ "printed": false, "note": "Sent. The driver printed nothing." }))));
    t.click("Device Logs");
    t.click("Lua Output");
    t.click("Execute");
    assert!(!t.asked("tools", "lua_run"), "no driver, no code");
    t.click_nth("Hue Bridge", 0);
    assert!(!t.sees("Loaded 40 channels") && t.sees("12 lights, 3 on"));
    t.click("Lua command");
    t.h.event(egui::Event::Text("print(1)".into()));
    t.settle();
    t.click("Execute");
    assert_eq!(t.calls("tools", "lua_run"), [json!({ "device_id": 207, "code": "print(1)" })]);
    assert!(t.sees("Sent. The driver printed nothing."));
}
#[test]
fn rows_lead_to_the_screen_that_changes_them() {
    let mut t = open(tape());
    t.click("Detective Suite");
    t.click("Connections");
    double(&mut t, "Media Player");
    let sent = t.world().sent.clone();
    assert!(sent.contains(&Msg::OpenItem { area: "connections", id: 35 }), "{sent:?}");
    t.click("Not Connected");
    assert!(t.sees("Ceiling Lights") && !t.sees("Media Player"));
    t.click("Programming");
    t.click("Expand All");
    double(&mut t, "Set the Wall Sconces to 30%");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::OpenScript { event, step: Some(12) } if event.device == 225 && event.event == 1)));
}
#[test]
fn reads_are_sent_at_once_and_changes_ask_first() {
    let mut t = open(tape().on("tools", "call", |a| Ok(json!({ "raw": "<ok/>", "request": "", "json": {}, "ms": 1, "bytes": 4, "warnings": [], "empty": false, "seen": a }))));
    t.click("Expert Tools");
    t.click("Command Console");
    t.click("GetVersionInfo");
    t.click("Send");
    assert_eq!(t.calls("tools", "query").len(), 1);
    t.click("RenameItem");
    t.click("Send...");
    assert!(!t.sees("Send RenameItem?"), "two fields are needed");
    t.fill("iditem", "225");
    t.fill("name", "Lights");
    t.click("Send...");
    assert!(t.sees("Send RenameItem?") && !t.asked("tools", "call"));
    t.click("Send");
    let c = t.calls("tools", "call");
    assert_eq!((c.len(), &c[0]["confirm"], &c[0]["params"][1]["value"]), (1, &json!(true), &json!("Lights")));
    assert!(c[0].get("confirm_danger").is_none());
}
#[test]
fn a_restore_needs_the_name_and_says_what_is_lost() {
    let mut t = open(tape().on("tools", "restore_start", |_| Ok(json!({}))));
    t.click("Backup and Restore");
    // The newest one is selected already.
    t.click("Restore...");
    assert_eq!(t.calls("tools", "restore_check"), [json!({ "name": BACKUP })]);
    assert!(t.sees("1 driver will be installed"));
    t.click("Replace the project");
    assert!(!t.asked("tools", "restore_start"), "the name is not typed yet");
    t.fill("Its name", "Demo Project");
    t.click("Replace the project");
    assert_eq!(t.calls("tools", "restore_start"), [json!({ "name": BACKUP, "confirm": true })]);
}
#[test]
fn an_incomplete_backup_cannot_be_restored() {
    let mut t = open(tape());
    t.click("Backup and Restore");
    t.click_nth("Add a name", 1);
    assert!(t.sees("driver midea_local.c4z: checksum does not match"));
    t.click("Restore...");
    assert!(!t.asked("tools", "restore_check"));
}
#[test]
fn backing_up_and_deleting() {
    let mut t = open(tape().on("tools", "backup_start", |_| Ok(json!({}))).on("tools", "backup_delete", |_| Err(AreaError::not_found("This backup is gone."))));
    t.click("Backup and Restore");
    t.click("Back Up Now");
    assert!(t.asked("tools", "backup_start"));
    t.click_nth("Add a name", 1);
    t.click("Delete...");
    assert!(t.sees("Delete this backup?") && !t.asked("tools", "backup_delete"));
    t.click("Delete");
    assert!(t.asked("tools", "backup_delete") && t.sees("This backup is gone."));
}
#[test]
fn compare_from_a_backup_shows_both_sides() {
    let mut t = open(tape());
    t.click("Backup and Restore");
    t.click("Compare");
    assert_eq!(t.calls("tools", "compare"), [json!({ "a": "live", "b": BACKUP })]);
    // The tape says "added" for what only the backup has: seen from today that is gone.
    assert!(t.sees("Removed") && !t.sees("Added") && t.sees("Since the backup") && t.sees("Controller now") && t.sees("Backup, Dec 22, 2026, 6:15 PM"));
    t.fill("Search", "ceiling");
    assert!(!t.sees("Removed"));
    t.click("Changed");
    // "+" is what the controller has now.
    assert!(t.sees("+ Set the Wall Sconces to 30%") && t.sees("- Set the Wall Sconces to 50%") && t.sees("  Turn on the Television"));
}
/// Seen on the test controller: a removed device was brought back with Undo, and Compare went on saying it was gone.
#[test]
fn compare_is_read_again_after_a_change() {
    let gone = Arc::new(Mutex::new(true));
    let now = gone.clone();
    let mut t = open(tape().on("system", "undo_remove", |_| Ok(json!({}))).on("tools", "compare", move |_| Ok(if *now.lock().unwrap() { json!({ "same": false, "count": 1, "kinds": [], "notes": [], "differences": [{ "kind": "drivers", "where": "Den > Shades", "what": "Device", "state": "added", "a": "", "b": "shade.c4z" }] }) } else { json!({ "same": true, "count": 0, "kinds": [], "notes": [], "differences": [] }) })));
    t.click("Backup and Restore");
    t.click("Compare Projects");
    assert!(t.sees("Since the backup") && (t.sees("Removed") || t.sees("Added")), "{:?}", t.names());
    *gone.lock().unwrap() = false;
    let _job = t.world().ops.run("system", "undo_remove", json!({}));
    t.settle();
    assert!(t.sees("No differences"), "{:?}", t.names());
}
#[test]
fn compare_never_picks_a_backup_of_another_controller() {
    let only = |origin: &'static str| tape().on("tools", "backups", move |_| Ok(json!({ "folder": "", "controller": { "uuid": "ab-1" }, "backups": [{ "name": "x_Beach", "folder": "/x", "complete": true, "partial": false, "system": "Beach House", "made": "2001-11-01T08:00:00", "origin": origin, "controller": { "name": "Test Rack" }, "counts": {}, "problems": [], "not_included": "", "bytes": 1 }] })))
        .on("tools", "compare", |_| Ok(json!({ "same": false, "count": 1, "kinds": [], "notes": [], "differences": [{ "kind": "drivers", "where": "Den", "what": "Room", "state": "removed", "a": "Den", "b": "" }] })));
    let mut t = open(only("other"));
    t.click("Backup and Restore");
    t.click("Compare Projects");
    assert!(t.sees("Compare with which backup?") && t.sees("None is known to be from this controller.") && !t.asked("tools", "compare"));
    // Chosen by hand it is compared, with a warning.
    t.click("Backup to compare with");
    t.click("Beach House, Nov 1, 2001, 8:00 AM");
    assert_eq!(t.calls("tools", "compare"), [json!({ "a": "live", "b": "x_Beach" })]);
    assert!(t.sees("This backup came from another controller (Test Rack). The differences may have nothing to do with your work.") && t.sees("Added"));
}
#[test]
fn the_backups_of_another_controller_are_shown_on_asking() {
    let mut t = open(tape());
    t.click("Backup and Restore");
    assert!(t.sees("Backups of this system. 1 other is not shown.") && !t.sees("after the move"));
    t.click("Show all");
    assert!(t.sees("after the move"));
    // A safety copy can be compared, saved and deleted, never restored.
    t.click("Before removing Shades");
    assert!(t.sees("Made by itself before something was removed or replaced. It has the project without the driver files. The newest 20 are kept.") && !t.sees("Check That It Is Complete"));
    t.click("Restore...");
    assert!(!t.asked("tools", "restore_check"));
}
#[test]
fn a_name_is_given_with_f2_and_undo_reads_the_list_again() {
    let mut t = open(tape().on("tools", "backup_note", |a| Ok(json!({ "name": a["name"], "note": a["note"], "undo": [{ "args": { "note": "" } }] }))));
    t.click("Backup and Restore");
    t.click_nth("Add a name", 0);
    t.key(Key::F2);
    assert!(t.sees("Name this backup"));
    t.h.event(egui::Event::Text("before the change".into()));
    t.key(Key::Enter);
    t.settle();
    assert_eq!(t.calls("tools", "backup_note"), [json!({ "name": BACKUP, "note": "before the change" })]);
    let read = t.calls("tools", "backups").len();
    let w = t.world();
    let ops = w.ops.clone();
    w.undo.undo(&ops);
    t.settle();
    assert_eq!(t.calls("tools", "backup_note")[1], json!({ "name": BACKUP, "note": "" }));
    assert!(t.calls("tools", "backups").len() > read, "the list shows the old name again");
}
#[test]
fn one_check_with_one_answer() {
    let mut t = open(tape());
    t.click("Validate Project");
    // The line that uses a device that is gone is told by both answers, and stands there once.
    assert!(t.sees("Item 990 is no longer in the project.") && !t.names().iter().any(|n| n.contains("A line uses a device that is gone")));
    assert!(t.sees("1 thing to fix, 3 to look at, 1 note"), "{:?}", t.names());
    double(&mut t, "No network address");
    assert!(t.world().sent.contains(&Msg::Other { to: "connections", what: "network", data: json!({ "id": 338 }) }));
    double(&mut t, "Item 990 is no longer in the project.");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::OpenScript { event, step: Some(14) } if event.device == 225)));
    // The touch screen that is offline is a finding too.
    t.click("Connections and Network (2)");
    assert!(t.sees("No network address") && !t.sees("Item 990 is no longer in the project."));
}
#[test]
fn half_a_check_gives_no_verdict_and_a_clean_one_says_what_it_did_not_look_at() {
    let mut t = open(tape().on("find", "problems", |_| Err(AreaError::not_connected("The controller did not answer."))));
    t.click("Validate Project");
    assert!(t.sees("The scripts could not be checked. The controller did not answer.") && !t.names().iter().any(|n| n.contains(" to fix")));
    // Nobody else tells about the line now.
    assert!(t.names().iter().any(|n| n.starts_with("A line uses a device that is gone")));
    let mut t = open(tape().on("find", "problems", |_| Ok(json!({ "problems": [], "scripts": 24 }))).on("tools", "check", |_| Ok(json!({ "findings": [], "network_devices": 6, "steps_switched_off": 0 }))).on("tools", "update_state", |_| Ok(json!({ "answered": true, "devices": [] }))));
    t.click("Validate Project");
    assert!(t.sees("Nothing found in what was checked") && t.sees("Not checked: keypad buttons that do nothing, devices that are offline, cables, driver settings."));
    assert!(t.names().iter().any(|n| n.starts_with("Scripts: 24.")));
}
#[test]
fn messages_start_with_the_whole_house_and_one_press_limits_them() {
    let mut t = open(tape());
    assert!(t.asked("tools", "events_recent"), "the recorder starts with the program, not with the page");
    t.world().shared.items = vec![225];
    t.click("Device Logs");
    // A row is named by its first column, the time.
    let rows = |t: &Bench| t.names().iter().filter(|n| n.len() < 14 && n.matches(':').count() == 2).count();
    let all = rows(&t);
    assert!(all > 1 && t.sees("Show Only Theater->Ceiling Lights"), "{:?}", t.names());
    t.click("Show Only Theater->Ceiling Lights");
    assert!(rows(&t) < all, "only the one that is selected");
    t.click("Show Only Theater->Ceiling Lights");
    assert_eq!(rows(&t), all, "and back");
}
#[test]
fn a_report_is_made_and_saved() {
    let mut t = open(tape().on("tools", "save_text", |a| Ok(json!({ "file": a["name"] }))));
    t.click("Reports");
    t.click("Display Report");
    t.click("Save To File...");
    let c = t.calls("tools", "save_text");
    assert_eq!(c[0]["name"], "Demo Project report.md");
    assert!(c[0]["text"].as_str().unwrap().contains("## System Design"));
}

/// Dealers were stopped here: "pick a log, Start Tail, read it".
#[test]
fn a_log_of_the_controller_is_read_as_it_is_written() {
    let on = Arc::new(Mutex::new(false));
    let (a, b) = (on.clone(), on.clone());
    let mut t = open(tape().on("tools", "controller_log_level", |a| Ok(a.clone()))
        .on("tools", "controller_log_tail", move |_| { *a.lock().unwrap() = true; Ok(json!({})) })
        .on("tools", "controller_log_lines", move |_| Ok(if *b.lock().unwrap() { json!({ "name": "appled", "running": false, "error": "", "last_seq": 1, "lines": [{ "seq": 1, "text": "opened session" }] }) } else { json!({ "name": "", "running": false, "error": "", "last_seq": 0, "lines": [] }) })));
    t.click("Logging");
    t.click("silent");
    t.click("Start Tail");
    assert!(!t.asked("tools", "controller_log_tail"), "it writes no file");
    t.click("appled");
    t.click("Start Tail");
    assert_eq!(t.calls("tools", "controller_log_tail"), [json!({ "name": "appled" })]);
    assert!(t.sees("opened session"));
}
#[test]
fn a_controller_without_a_system_manager_says_so() {
    let mut t = open(tape().on("tools", "controller_logs", |_| Err(AreaError::conflict("This controller has no System Manager to ask."))));
    t.click("Logging");
    assert!(t.sees("The logs of the controller cannot be read"));
    t.click("Device Logs");
    assert!(t.sees("Pause Scrolling"));
}
#[test]
fn processes_network_services_and_the_reboot() {
    let mut t = open(tape().on("tools", "controller_service", |a| Ok(a.clone())).on("tools", "controller_reboot", |_| Ok(json!({ "note": "The controller is rebooting." }))));
    t.click("Controller Performance");
    t.click("Processor and Processes");
    assert!(t.sees("director") && t.sees("14% in use by the processes below"));
    t.click("Controller Networking");
    t.click("This Controller");
    assert!(t.sees("255.255.255.0"));
    t.click("Services");
    t.click("mediamanager");
    assert!(t.sees("Without it") && t.sees("Scanning and browsing stored media."), "what it is stands under the list");
    t.click("Stop...");
    assert!(!t.asked("tools", "controller_service") && t.sees("Stop Media library (mediamanager)?"));
    t.click("Stop");
    assert_eq!(t.calls("tools", "controller_service"), [json!({ "name": "mediamanager", "on": false, "confirm": true })]);
    t.click("System Info");
    t.click("Reboot Controller...");
    assert!(!t.asked("tools", "controller_reboot"));
    t.click("Reboot Controller");
    assert_eq!(t.calls("tools", "controller_reboot"), [json!({ "confirm": true })]);
}
/// the owner, 2026-12-25: they are fine, but not by accident. So: one press never does anything, and Cancel leaves it alone.
#[test]
fn nothing_is_restarted_by_one_press() {
    let ops = ["controller_restart", "controller_reboot", "controller_logs_all"];
    let mut t = open(ops.into_iter().fold(tape(), |r, op| r.on("tools", op, |_| Ok(json!({ "note": "Rebooting.", "restarted": [] })))));
    t.click("Maintenance");
    let quiet = |t: &mut Bench| ops.iter().all(|o| !t.asked("tools", o));
    for (press, asks) in [("Restart On-screen Navigator...", "Restart On-screen Navigator?"), ("Restart Zigbee Service...", "Restart Zigbee Service?"), ("Restart Director...", "Restart Director?"), ("Reboot This Controller...", "Reboot the controller?"), ("Reboot Theater CORE 1...", "Reboot Theater CORE 1?"), ("Write More (Debug)...", "Write more into every log?")] {
        t.click(press);
        assert!(t.sees(asks) && quiet(&mut t), "{press}");
        t.click("Cancel");
        assert!(!t.sees(asks) && quiet(&mut t), "{press}: Cancel");
    }
    // The controller of the recording has no intercom.
    t.click("Restart Intercom Service...");
    assert!(!t.sees("Restart Intercom Service?"));
    t.click("Restart Zigbee Service...");
    t.click("Restart");
    assert_eq!(t.calls("tools", "controller_restart"), [json!({ "names": "zserver2,zserver,zap", "confirm": true })]);
    t.click("Reboot Theater CORE 1...");
    t.click("Reboot Controller");
    assert_eq!(t.calls("tools", "controller_reboot"), [json!({ "id": 77, "confirm": true })]);
    t.click("Back to Normal");
    assert_eq!(t.calls("tools", "controller_logs_all"), [json!({ "level": "default" })]);
}
#[test]
fn a_service_is_restarted_from_its_row() {
    let mut t = open(tape().on("tools", "controller_restart", |_| Ok(json!({ "restarted": ["director"] }))));
    t.click("Services");
    t.click("Restart...");
    assert!(!t.sees("Restart Director?"), "nothing is selected yet");
    t.click("director");
    t.click("Restart...");
    assert!(t.sees("Restart Director?") && !t.asked("tools", "controller_restart"), "{:?}", t.names());
    t.click("Restart");
    assert_eq!(t.calls("tools", "controller_restart"), [json!({ "names": "director", "confirm": true })]);
}
/// Seen by the judge: the window closed on a wrong value, and what was typed was gone.
#[test]
fn a_refused_value_leaves_the_window_open() {
    let mut t = open(tape().on("agents", "variable_set", |a| if a["value"] == "abc" { Err(AreaError::bad_request("This is too long.")) } else { Ok(a.clone()) }));
    t.click("Variable Watch");
    t.click("Evening mode");
    t.click("Set value...");
    t.h.event(egui::Event::Text("abc".into()));
    t.key(Key::Enter);
    t.settle();
    assert!(t.sees("This is too long.") && t.sees("New value"), "{:?}", t.names());
    t.fill("New value", "party");
    t.key(Key::Enter);
    t.settle();
    assert!(!t.sees("New value"));
}
#[derive(Debug)]
struct Dropped(std::path::PathBuf);
impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path { &self.0 }
    fn bytes(&self) -> Result<Vec<u8>, String> { Ok(vec![]) }
}
/// Load Project leads to the question that puts it on the controller, not only to a row in a list.
#[test]
fn a_loaded_project_asks_to_be_restored() {
    let mut t = open(tape().on("tools", "backup_open", |_| Ok(json!({ "name": BACKUP, "system": "Demo Project", "complete": true }))));
    t.click("Backup and Restore");
    t.h.input_mut().dropped_files.push(Arc::new(Dropped("/nowhere/judge.c4p".into())));
    t.settle();
    assert_eq!(t.calls("tools", "backup_open"), [json!({ "path": "/nowhere/judge.c4p" })]);
    assert_eq!(t.calls("tools", "restore_check"), [json!({ "name": BACKUP })]);
    assert!(t.sees("Replace the project") && !t.asked("tools", "restore_start"));
}

/// Composer has these beside the engraving order; each is read when it is asked for, and says when there is nothing.
#[test]
fn the_reports_of_a_lighting_panel() {
    let mut t = open(tape().on("tools", "lighting_report", |a| Ok(if a["kind"] == "loads" { json!({ "title": "House", "report": "Load Schedule", "empty": false, "text": "# House\n\n## Loads\n\n- Pantry Cans, load number 12, 100 W\n", "none": "" }) } else { json!({ "title": "House", "report": "Panel Report", "empty": true, "text": "x", "none": "This project has no lighting panel." }) })));
    t.click("Reports");
    t.click("Load Schedule");
    assert!(!t.sees("Select All") && !t.asked("tools", "lighting_report"));
    t.click("Display Report");
    assert_eq!(t.calls("tools", "lighting_report"), [json!({ "kind": "loads" })]);
    assert!(t.sees("Pantry Cans, load number 12, 100 W") && t.sees("Print..."), "{:?}", t.names());
    t.click("Panel Report");
    assert!(!t.sees("Pantry Cans, load number 12, 100 W"));
    t.click("Display Report");
    assert!(t.sees("This project has no lighting panel.") && !t.sees("Print..."), "{:?}", t.names());
}

/// Composer's words for these pages find them in the command search.
#[test]
fn the_other_reports_have_a_command() {
    let mut t = open(tape());
    for (id, sees) in [("tools.report_loads", "Each light on a lighting panel with its load number, watts and where it is connected."), ("tools.report_engraving", "Open Engraving in System Design")] {
        send(&mut t, Msg::Other { to: "tools", what: "open", data: json!(id) });
        assert!(t.sees(sees), "{id}: {:?}", t.names());
    }
}

/// Keypad Engraving is a real report now, not a button to System Design: it lists every keypad's
/// buttons and can be saved, copied and printed (Composer's Export Engraving Order).
#[test]
fn keypad_engraving_is_a_report() {
    let mut t = open(tape());
    send(&mut t, Msg::Other { to: "tools", what: "open", data: json!("tools.report_engraving") });
    assert!(t.sees("Entry Keypad") && t.sees("Top: Lights") && t.sees("Bottom: Away"), "{:?}", t.names());
    assert!(t.sees("Finish: White, Text size: Standard, Alignment: Center"), "{:?}", t.names());
    // It can be saved, copied and printed like the other reports, and still opens System Design.
    assert!(t.sees("Save To File...") && t.sees("Print...") && t.sees("Open Engraving in System Design"), "{:?}", t.names());
}

/// Two lines on one key: which is the upper one is said, and no bar stands between them.
#[test]
fn a_key_with_two_lines_names_the_lower_one() {
    let mut t = open(tape().on("system", "engraving", |_| Ok(json!({ "devices": [{ "name": "Entry Keypad", "room": "Hall", "texts": [{ "button": 0, "name": "Top", "text": "Kitchen | Lights" }, { "button": null, "name": "Plate", "text": "Away" }] }] }))));
    send(&mut t, Msg::Other { to: "tools", what: "open", data: json!("tools.report_engraving") });
    assert!(t.sees("Top: Kitchen / Lights (lower line)") && t.sees("Away"), "{:?}", t.names());
    assert!(!t.names().iter().any(|n| n.contains(" | ")), "{:?}", t.names());
}

// ------------------------------------------------------------------ the C4 ToolBox

/// A dealer types the word he knows from the ToolBox: every job is there.
#[test]
fn every_job_of_the_toolbox_is_found_by_its_own_word() {
    let mut t = open(tape());
    let w = t.world();
    let undo = &mut area::Undo::default();
    let ctx = egui::Context::default();
    let cx = area::Cx { ctx: &ctx, ops: &w.ops, shared: &mut w.shared, settings: &mut w.settings, undo, outbox: &mut w.outbox };
    let all: Vec<(&str, String)> = w.areas[0].commands(&cx).into_iter().map(|c| (c.id, c.title.to_lowercase())).collect();
    for word in ["toolbox", "health", "inspector", "export history", "unused driver", "light sensor", "thermal", "airplay", "debug", "reboot", "secondary", "restart intercom", "restart zigbee", "restart all navigators", "factory restore", "image updater", "patches", "port checker", "reachability", "support zip"] {
        assert!(all.iter().any(|(_, t)| word.split(' ').all(|w| t.contains(w))), "{word}");
    }
    send(&mut t, Msg::Other { to: "tools", what: "open", data: json!("tools.toolbox") });
    t.click("Reboot a Controller");
    assert!(t.sees("Restart Zigbee Service..."), "it leads to the page, and that one asks");
    assert!(!t.asked("tools", "controller_restart"));
}
#[test]
fn the_health_of_a_controller_and_its_report() {
    let mut t = open(tape().on("tools", "controller_report", |_| Ok(json!({ "file": "/tmp/x.txt" }))));
    t.click("System Health");
    assert!(t.sees("It works, but look at this: Memory (This controller).") && t.sees("Little is left.") && t.sees("This program cannot read it yet."), "{:?}", t.names());
    t.click("Inspector Report...");
    assert_eq!(t.calls("tools", "controller_report"), [json!({ "save": true })]);
    assert!(t.sees("Inspector report saved as /tmp/x.txt"));
    // Another controller of the project.
    t.click("Which controller");
    t.click("Theater CORE 1");
    assert!(t.sees("It works, but look at this: Memory (Theater CORE 1)."), "{:?}", t.names());
    t.click("Open Services");
    assert!(t.calls("tools", "sysman").contains(&json!({ "command": "status", "id": 77 })), "the page stays with the chosen one");
    // System Info keeps Composer's words for it.
    t.click("System Info");
    t.click("Save To File...");
    assert_eq!(t.calls("tools", "controller_report").len(), 2);
}
/// Recorded with several controllers: every job for one, for another, and for all of them.
fn many_controllers() -> Recording {
    tape().on("tools", "controllers_other", |_| Ok(json!({ "controllers": [{ "id": 77, "name": "Theater CORE 1", "room": "Theater", "address": "192.0.2.31", "online": true }, { "id": 78, "name": "Pool EA-1", "room": "Pool", "address": "192.0.2.32", "online": true }, { "id": 79, "name": "Barn EA-1", "room": "Barn", "address": "192.0.2.33", "online": false }], "without_address": 0 })))
        .on("tools", "sysman", |_| Ok(json!({ "answered": true, "note": "", "rows": [{ "name": "zserver2", "state": "enabled" }] })))
        .on("tools", "controller_restart", |_| Ok(json!({ "ok": true, "note": "Restarted on 3 controllers." })))
        .on("tools", "controller_reboot", |_| Ok(json!({ "ok": false, "note": "1 controller is rebooting. Pool EA-1: no answer." })))
        .on("tools", "controller_logs_all", |_| Ok(json!({ "ok": true, "note": "Every log writes at debug now.", "undo": [{ "args": { "back": [{ "id": null, "name": "director", "level": "info" }] } }], "redo": [{ "args": { "level": "debug", "all": true } }] })))
}
#[test]
fn one_job_for_every_controller() {
    let mut t = open(many_controllers());
    t.click("Maintenance");
    t.click("Reboot Other Controllers...");
    assert!(t.sees("Reboot 2 controllers?") && !t.asked("tools", "controller_reboot"), "the one that is offline is not counted");
    t.click("Reboot Controllers");
    assert_eq!(t.calls("tools", "controller_reboot"), [json!({ "others": true, "confirm": true })]);
    assert!(t.sees("1 controller is rebooting. Pool EA-1: no answer."), "what did not go well is told");
    t.click("Which controller");
    t.click("Every controller");
    t.click("Restart Intercom Service...");
    assert!(t.sees("Restart Intercom Service on every controller?"));
    t.click("Restart");
    assert_eq!(t.calls("tools", "controller_restart"), [json!({ "names": "freeswitch", "all": true, "confirm": true })]);
    t.click("Write More (Debug)...");
    assert!(t.sees("Write more into every log on every controller?"));
    t.click("Write More");
    assert_eq!(t.calls("tools", "controller_logs_all"), [json!({ "level": "debug", "all": true })]);
    // Undo gives every log its own level again.
    let w = t.world();
    let ops = w.ops.clone();
    w.undo.undo(&ops);
    t.settle();
    assert_eq!(t.calls("tools", "controller_logs_all")[1], json!({ "back": [{ "id": null, "name": "director", "level": "info" }] }));
}
#[test]
fn a_part_is_restarted_on_the_chosen_controller() {
    let mut t = open(many_controllers());
    t.click("Maintenance");
    t.click("Which controller");
    t.click("Pool EA-1");
    t.click("Restart Zigbee Service...");
    assert!(t.sees("Restart Zigbee Service on Pool EA-1?"));
    t.click("Restart");
    assert_eq!(t.calls("tools", "controller_restart"), [json!({ "names": "zserver2,zserver,zap", "id": 78, "confirm": true })]);
}
/// Seen by the checker: All Jobs > Theater CORE 1 > System Health showed the health of the connected controller.
#[test]
fn the_chosen_controller_stays_chosen_on_the_page_a_job_opens() {
    let mut t = open(many_controllers().on("tools", "toolbox_jobs", |_| Ok(json!({ "name": "House", "jobs": [] }))).on("tools", "controller_health", |a| Ok(json!({ "state": "ok", "says": format!("asked {}", a["id"]), "parts": [], "note": "" }))));
    t.click("All Jobs");
    t.click("Which controller");
    t.click("Pool EA-1");
    t.click("System Health");
    assert!(t.sees("asked 78."), "{:?}", t.names());
    assert_eq!(t.calls("tools", "controller_health").last().unwrap(), &json!({ "id": 78 }));
}
/// Seen by the judge: "Every log is back to normal" while all of them still wrote at debug.
#[test]
fn logs_that_stay_on_debug_are_told() {
    let mut t = open(tape().on("tools", "controller_logs_all", |_| Ok(json!({ "ok": false, "note": "The controller did not put them back: 41 of 41 logs still write at debug.", "undo": [], "redo": [] }))).on("tools", "controller_logs", |_| Ok(json!({ "levels": [], "logs": [{ "name": "a", "type": "program", "level": "debug", "file": null }, { "name": "b", "type": "program", "level": "trace", "file": null }] }))));
    t.click("Maintenance");
    assert!(t.sees("2 of 2 logs write at debug now. That makes the controller work harder: press Back to Normal when you are done."), "{:?}", t.names());
    t.click("Back to Normal");
    assert!(t.sees("The controller did not put them back: 41 of 41 logs still write at debug.") && !t.names().iter().any(|n| n.contains("Every log is back")));
}
#[test]
fn without_a_system_manager_the_page_says_why() {
    let mut t = open(tape().on("tools", "sysman", |_| Ok(json!({ "answered": false, "rows": [], "note": "This controller has no System Manager to ask." }))));
    t.click("Maintenance");
    assert!(t.names().iter().any(|n| n.starts_with("This controller has no System Manager to ask. So its parts cannot be restarted from here")), "{:?}", t.names());
    t.click("Reboot This Controller...");
    assert!(!t.sees("Reboot the controller?"), "it does not offer what cannot work");
}
#[test]
fn the_question_before_a_service_is_stopped_is_clear() {
    let mut t = open(tape().on("tools", "controller_service", |a| Ok(a.clone())).on("tools", "controller_restart", |_| Ok(json!({ "restarted": ["director"] })))
        .on("tools", "sysman", |_| Ok(json!({ "answered": true, "note": "", "rows": [{ "name": "director", "state": "enabled", "title": "Director", "about": "The brain.", "off": "The whole house.", "sure": true }, { "name": "brand-new", "state": "enabled" }] }))));
    t.click("Services");
    t.click("director");
    t.click("Stop...");
    assert!(t.sees("Stop Director?") && t.names().iter().any(|n| n.contains("this program loses its connection") && n.contains("reboot the controller") && !n.contains("Start brings it back")), "{:?}", t.names());
    t.click("Cancel");
    t.click("brand-new");
    t.click("Stop...");
    assert!(t.sees("Stop brand-new?") && t.names().iter().any(|n| n.contains("Leave it as it is unless you know")));
    t.click("Cancel");
    t.click("Maintenance");
    t.click("Restart Director...");
    t.click("Restart");
    assert!(t.names().iter().any(|n| n.starts_with("Director restarts") && n.contains("connects again by itself")), "{:?}", t.names());
}
#[test]
fn the_way_back_to_the_normal_log_level_stands_first() {
    let mut t = open(tape().on("tools", "controller_logs", |_| Ok(json!({ "levels": ["fatal", "error", "warning", "info", "debug", "trace", "default"], "logs": [{ "name": "appled", "type": "program", "level": "debug", "file": null }] }))).on("tools", "controller_log_level", |a| Ok(a.clone())));
    t.click("Logging");
    t.click("appled");
    t.click_nth("Log Level", 2);
    t.click("default (normal)");
    assert_eq!(t.calls("tools", "controller_log_level"), [json!({ "name": "appled", "level": "default" })]);
}
#[test]
fn the_troubleshooter_of_this_computer() {
    let mut t = open(tape().on("tools", "computer_reach", |_| Ok(json!({ "state": "bad", "says": "The internet works, but Control4 cannot be reached.", "rows": [{ "group": "Control4", "name": "Sign-in", "host": "cloud.example", "port": 443, "ok": false, "ms": null, "why": "No answer in time" }, { "group": "Internet", "name": "A website", "host": "www.example", "port": 443, "ok": true, "ms": 20, "why": "" }] })))
        .on("tools", "support_zip", |_| Ok(json!({ "file": "/tmp/support.zip", "holds": ["what happened.txt"], "left_out": [] }))));
    t.click("This Computer");
    assert!(t.sees("Not checked yet") && !t.asked("tools", "computer_reach"), "nobody is asked before somebody presses the button");
    t.fill("An address of your own", "www.example.com");
    t.click("Check Now");
    assert_eq!(t.calls("tools", "computer_reach"), [json!({ "also": "www.example.com" })]);
    assert!(t.sees("No answer in time") && t.sees("Reached in 20 ms") && t.names().iter().any(|n| n.starts_with("The internet works, but Control4 cannot be reached.")), "{:?}", t.names());
    t.click("Port Checker");
    assert!(t.names().iter().any(|n| n.contains("other has it")) && t.sees("443"));
    assert!(t.sees("5021") && !t.sees("1902"), "first the ports the C4 ToolBox looks at");
    t.fill("Search a port or a program", "44");
    assert!(!t.sees("443"), "44 is not 443");
    t.fill("Search a port or a program", "443");
    assert!(t.sees("443") && !t.sees("5021"));
    t.fill("Search a port or a program", "1902");
    assert!(t.sees("1902"), "a number is looked for among all of them");
    t.click("Support Zip");
    t.click("What happened");
    t.h.event(egui::Event::Text("It froze at noon".into()));
    t.settle();
    t.click("Make Support Zip");
    assert_eq!(t.calls("tools", "support_zip"), [json!({ "note": "It froze at noon", "report": true })]);
    assert!(t.sees("Saved as /tmp/support.zip") && t.sees("what happened.txt"), "{:?}", t.names());
}
#[test]
fn the_history_is_exported() {
    let mut t = open(tape().on("tools", "history_export", |_| Ok(json!({ "count": 12, "file": "/tmp/History.csv", "note": "" }))));
    t.click("Export History");
    t.click_nth("Export History", 2);
    let c = t.calls("tools", "history_export");
    assert!(c.len() == 1 && c[0]["to"].as_i64().unwrap() - c[0]["from"].as_i64().unwrap() == 7 * 86_400, "{c:?}");
    assert!(t.sees("12 events saved as /tmp/History.csv"), "{:?}", t.names());
}

// ------------------------------------------------------------------ what the controller does itself

/// With an answer of the controller: what `toolbox_output` tells.
fn runs(out: serde_json::Value) -> Recording {
    tape().on("tools", "toolbox_run", |a| Ok(a.clone())).on("tools", "toolbox_erase", |a| Ok(a.clone())).on("tools", "toolbox_output", move |_| Ok(out.clone()))
}
#[test]
fn a_check_of_the_controller_runs_at_one_press_and_shows_its_words() {
    let mut t = open(runs(json!({ "key": "airplay", "title": "AirPlay 2 Test", "on": "This controller", "running": false, "state": "look", "says": "Board is not a core; test does not apply.".trim_end_matches('.'), "lines": [{ "seq": 1, "text": "status: blocked" }] })));
    t.click("C4 ToolBox");
    t.click("All Jobs");
    t.click("Ambient Light Sensor");
    assert_eq!(t.calls("tools", "toolbox_run"), [json!({ "job": "light" })]);
    assert!(t.sees("AirPlay 2 Test, This controller: Board is not a core; test does not apply.") && t.sees("status: blocked"), "{:?}", t.names());
    t.click("Close the Answer");
    assert!(!t.sees("status: blocked"));
    // Its script is not on this controller: grey.
    t.click("AirPlay 2 Chip Test");
    assert_eq!(t.calls("tools", "toolbox_run").len(), 1);
    // From the page with the verdict, for the controller that is chosen there.
    t.click("System Health");
    t.click("Which controller");
    t.click("Theater CORE 1");
    t.click("Controller's Own Check");
    assert_eq!(t.calls("tools", "toolbox_run")[1], json!({ "job": "health", "id": 77 }));
}
#[test]
fn what_stops_the_devices_of_the_house_asks_first() {
    let mut t = open(runs(json!({ "key": "", "running": false, "lines": [] })));
    t.click("Maintenance");
    for (button, question, job) in [("Restart Zigbee Devices...", "Restart Zigbee Devices?", "zigbee"), ("Restart Intercom Devices...", "Restart Intercom Devices?", "intercom"), ("Reboot All Secondary Devices...", "Reboot All Secondary Devices?", "reboot_all")] {
        let n = t.calls("tools", "toolbox_run").len();
        send(&mut t, Msg::Other { to: "tools", what: "open", data: json!("tools.maintenance") });
        t.click(button);
        assert!(t.sees(question) && t.calls("tools", "toolbox_run").len() == n, "{button}");
        t.click(if job == "reboot_all" { "Reboot" } else { "Restart" });
        assert_eq!(t.calls("tools", "toolbox_run")[n], json!({ "job": job, "confirm": true }));
    }
    // A stress test asks too.
    send(&mut t, Msg::Other { to: "tools", what: "open", data: json!("tools.toolbox.thermal") });
    assert!(t.sees("Thermal Test?") && t.calls("tools", "toolbox_run").len() == 3);
}
#[test]
fn a_controller_is_erased_only_after_its_name_was_typed() {
    let made = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
    let backups = |list: serde_json::Value| move |_: &serde_json::Value| Ok(json!({ "project": "Demo Project", "backups": list }));
    let quiet = || runs(json!({ "key": "", "running": false, "lines": [] }));
    // Without a whole backup from the last hour nothing is erased, whatever was typed.
    let mut t = open(quiet().on("tools", "backups", backups(json!([]))));
    send(&mut t, Msg::Other { to: "tools", what: "open", data: json!("tools.toolbox.factory") });
    assert!(t.sees("Nothing is erased without a whole backup from the last hour.") && t.sees("Back Up Now"), "{:?}", t.names());
    t.fill("Its name", "main core 3");
    t.click("Erase Controller");
    assert!(!t.asked("tools", "toolbox_erase"));
    let one = json!([{ "name": "a", "origin": "this", "copy": false, "complete": true, "system": "Demo Project", "made": made }]);
    let mut t = open(quiet().on("tools", "backups", backups(one)).on("tools", "update_versions", |_| Ok(json!({ "current_version": "3.4.2.1-res", "project": "Demo Project", "backup": true, "versions": [{ "version": "4.3.0.1-res", "here": false }, { "version": "3.4.3.1000-res", "here": true }] }))));
    send(&mut t, Msg::Other { to: "tools", what: "open", data: json!("tools.toolbox.factory") });
    t.click("Erase Controller");
    t.fill("Its name", "Theater CORE 1");
    t.click("Erase Controller");
    assert!(!t.asked("tools", "toolbox_erase"), "another name");
    t.fill("Its name", "main core 3");
    t.click("Erase Controller");
    assert_eq!(t.calls("tools", "toolbox_erase"), [json!({ "job": "factory", "typed": "main core 3", "confirm": true })]);
    send(&mut t, Msg::Other { to: "tools", what: "open", data: json!("tools.toolbox.image") });
    t.fill("Its name", "Main CORE 3");
    t.click("Erase and Install");
    assert_eq!(t.calls("tools", "toolbox_erase").len(), 1, "without a version");
    // What Control4 offers stands in a list; OS 4 is not in it.
    t.click("Version to install");
    assert!(t.sees("3.4.2.1-res") && !t.sees("4.3.0.1-res"), "{:?}", t.names());
    t.click("3.4.3.1000-res");
    t.click("Erase and Install");
    assert_eq!(t.calls("tools", "toolbox_erase")[1], json!({ "job": "image", "typed": "Main CORE 3", "confirm": true, "version": "3.4.3.1000-res", "repository": "release" }));
}

#[test]
fn a_patch_is_installed_after_a_question_and_an_older_one_says_so() {
    let p = |title: &str, v: &str, status: &str, has: Option<&str>, older: bool| json!({ "name": title, "title": title, "folder": format!("C4_{title}"), "version": v, "status": status, "installed": status == "Installed", "older": older, "has": has, "reboot": true, "primary_only": false, "url": "https://tech.example/" });
    let list = json!({ "count": 3, "patches": [p("Leak", "1.0.1.1", "Installed", Some("1.0.1.1"), false), p("Leak", "1.0.0.1", "Update available", Some("1.0.1.1"), true), p("Cert", "3.0.0.1", "Available", None, false)] });
    let mut t = open(runs(json!({ "key": "", "running": false, "lines": [] })).on("tools", "toolbox_patches", move |_| Ok(list.clone())).on("tools", "toolbox_patch_install", |a| Ok(a.clone())));
    t.click("Patches");
    t.click("Cert");
    t.click("Install...");
    assert!(t.sees("Install Cert 3.0.0.1?") && !t.asked("tools", "toolbox_patch_install"));
    t.click("Install");
    assert_eq!(t.calls("tools", "toolbox_patch_install"), [json!({ "folder": "C4_Cert", "version": "3.0.0.1", "confirm": true })]);
    t.click_nth("Leak", 1);
    t.click("Install...");
    assert!(t.names().iter().any(|n| n.starts_with("This one is OLDER than what is installed (1.0.1.1).")));
}
#[test]
fn the_lines_the_controller_marked_can_be_shown_alone() {
    let l = |n: u64, t: &str, tone: &str, head: bool| json!({ "seq": n, "text": t, "tone": tone, "head": head });
    let mut t = open(runs(json!({ "key": "health", "title": "System Health Check", "on": "This controller", "running": false, "state": "look", "says": "The controller marked 1 lines red", "lines": [l(1, "Uptime", "", true), l(2, "13 days", "", false), l(3, "Temperature", "", true), l(4, "cpu1 temperature: 73", "bad", false), l(5, "HeatSink temperature: 44", "ok", false)] })));
    t.click("System Health");
    t.click("Controller's Own Check");
    assert!(t.sees("13 days") && t.sees("cpu1 temperature: 73"));
    t.click("Only what is marked");
    assert!(t.sees("Temperature") && t.sees("cpu1 temperature: 73") && !t.sees("13 days") && !t.sees("Uptime") && !t.sees("HeatSink temperature: 44"), "{:?}", t.names());
}

// ------------------------------------------------------------------ what one part knows, in the other

fn offers(backup: bool) -> serde_json::Value { json!({ "current_version": "3.4.2.1-res", "project": "Lake House", "backup": backup, "versions": [{ "version": "3.4.3.2-res", "here": true, "why_not": "" }] }) }
/// The backup an update needs is made on the page itself, and what stood in the way is read again without a click.
#[test]
fn the_backup_before_an_update_is_made_in_place() {
    let made = Arc::new(Mutex::new(false));
    let (a, b, c) = (made.clone(), made.clone(), made.clone());
    let mut t = open(tape().on("tools", "backup_start", move |_| { *a.lock().unwrap() = true; Ok(json!({})) })
        .on("tools", "backup_status", move |_| Ok(if *b.lock().unwrap() { json!({ "id": 5, "what": "backup", "state": "done", "stage": "The backup is whole", "complete": true, "done": 9, "total": 9 }) } else { json!({ "id": 0, "what": "", "state": "idle" }) }))
        .on("tools", "update_versions", move |_| Ok(offers(*c.lock().unwrap()))));
    t.click("Update Manager");
    t.click("Device Image Updater...");
    assert!(t.names().iter().any(|n| n.starts_with("This is not the Update Manager.")) && !t.asked("tools", "toolbox_erase"), "{:?}", t.names());
    t.click("Cancel");
    t.click("Update Manager");
    t.click("Look for Updates");
    let asked = t.calls("tools", "update_versions").len();
    t.click("Back Up Now");
    t.settle();
    assert!(t.calls("tools", "update_versions").len() > asked, "looked again by itself");
    assert!(t.calls("tools", "update_versions").last().unwrap()["fresh"].is_null(), "and that is no reason to ask Control4 once more");
    t.click("Start Update...");
    assert!(t.sees("Update to 3.4.3.2-res?"), "{:?}", t.names());
}
/// the owner: "Look for Updates gave an error". It says so in plain words, on the page, with the way on.
#[test]
fn an_update_list_that_cannot_be_read_says_why_in_plain_words() {
    let mut t = open(tape().on("tools", "update_versions", |_| Err(AreaError::new(502, "no_list", "Control4's list of versions could not be read: TLS error: certificate verify failed"))));
    t.click("Update Manager");
    t.click("Look for Updates");
    assert!(t.names().iter().any(|n| n.contains("The secure connection could not be made")) && !t.names().iter().any(|n| n.contains("certificate verify failed")), "{:?}", t.names());
    t.click("Details");
    assert!(t.names().iter().any(|n| n.contains("certificate verify failed")) && t.sees("Look Again"));
    // What the page looks up by itself when it opens takes what Control4 said in the last hour. The two buttons ask now.
    t.click("Look Again");
    assert_eq!(t.calls("tools", "update_versions").iter().map(|a| a["fresh"] == true).collect::<Vec<_>>(), [false, true, true]);
}
/// the owner: a double click on a device in the Update Manager led to System Information. It is about the update now.
#[test]
fn a_device_in_the_update_manager_says_how_its_update_stands() {
    let mut t = open(tape());
    t.click("Update Manager");
    double(&mut t, "Kitchen Touch Screen");
    assert!(t.sees("Update of Kitchen Touch Screen") && t.names().iter().any(|n| n.starts_with("It is offline, so an update leaves it out")), "{:?}", t.names());
    t.click("Show in System Design");
    assert!(t.world().sent.contains(&Msg::OpenItem { area: "system", id: 40 }));
}
#[test]
fn what_was_discovered_says_whether_the_project_has_it() {
    let found = json!({ "discovered": { "ok": true, "count": 2, "groups": [{ "group": "sddpdevices", "rows": [{ "model": "AMP-8", "manufacturer": "Triad", "address": "192.0.2.40", "uuid": "u-new", "driver": "amp8.c4z" }, { "model": "TV-55 again", "address": "192.0.2.22", "uuid": "u-tv" }] }] }, "physical": { "ok": true, "count": 1, "rows": [{ "model": "TV-55", "manufacturer": "Sony", "address": "192.0.2.22", "uuid": "u-tv" }] } });
    let mut t = open(tape().on("tools", "devices", move |_| Ok(found.clone())).on("connections", "available", |_| Ok(json!({ "devices": [{ "uuid": "u-tv", "address": "192.0.2.22", "used_by": { "device_id": 38, "device_name": "Television" } }, { "uuid": "u-new", "address": "192.0.2.40", "used_by": null }] }))));
    t.click("Controller Networking");
    assert!(!t.asked("tools", "devices"), "nobody looks at it yet");
    t.click("Discovered");
    assert!(t.asked("tools", "devices"));
    assert!(!t.sees("TV-55 again"), "each stands there once");
    t.click("TV-55");
    t.click("Add to the Project...");
    assert!(!t.world().sent.contains(&Msg::Show("system")), "the project has it already");
    t.click("AMP-8");
    t.click("Add to the Project...");
    assert!(t.world().sent.contains(&Msg::Other { to: "system", what: "add_found", data: json!({ "address": "192.0.2.40" }) }), "{:?}", t.world().sent);
}
/// Offline devices are findings, and what OvrC and the scan know is one click away, with an undo.
#[test]
fn a_finding_offers_what_another_part_knows() {
    let mut t = open(tape()
        .on("tools", "check", |_| Ok(json!({ "findings": [{ "level": "warning", "title": "No position", "where": "Project", "item_id": 1, "text": "", "code": "no_position", "part": "project" }, { "level": "warning", "title": "No network address", "where": "Theater > Thermostat", "item_id": 338, "text": "", "code": "no_address", "part": "network" }], "network_devices": 3 })))
        .on("connections", "network", |_| Ok(json!({ "rows": [{ "device_id": 338, "binding_id": 6001, "network": "ip", "address": "", "address_type": 2, "room": "Theater", "device_name": "Thermostat", "online": null, "ssdp_type": "" }, { "device_id": 35, "binding_id": 6001, "network": "ip", "address": "192.0.2.23", "address_type": 2, "room": "Theater", "device_name": "Media Player", "online": false }] })))
        .on("connections", "available", |_| Ok(json!({ "devices": [] })))
        .on("net", "devices", |_| Ok(json!({ "devices": [{ "id": 7, "ip": "192.0.2.44", "name": "Ecobee", "given": "", "mac": "" }] })))
        .on("net", "project_check", |_| Ok(json!({ "lines": [{ "device_id": 338, "binding_id": 6001, "result": "none", "maybe": [7] }] })))
        .on("ovrc", "house", |_| Ok(json!({ "signed_in": true, "place": { "lat": 28.19, "lng": -82.59 }, "address": "1 Example Street", "devices": [] })))
        .on("system", "set_project", |_| Ok(json!({ "undo": [{ "op": "set_project", "args": { "field": "position", "value": "0, 0" } }] })))
        .on("connections", "network_set", |_| Ok(json!({ "undo": [{ "op": "network_clear", "args": {} }] }))));
    t.click("Validate Project");
    assert!(t.sees("Offline"), "{:?}", t.names());
    t.click("No position");
    assert!(!t.asked("system", "set_project"));
    t.click("Use It");
    assert_eq!(t.calls("system", "set_project"), [json!({ "field": "position", "value": "28.19, -82.59" })]);
    t.click("No network address");
    assert!(t.names().iter().any(|n| n.contains("Ecobee at 192.0.2.44, from the network scan")), "{:?}", t.names());
    t.click("Use It");
    assert_eq!(t.calls("connections", "network_set"), [json!({ "device": 338, "binding": 6001, "address": "192.0.2.44", "type": 2, "search_type": "" })]);
    assert!(t.world().undo.next_undo().is_some_and(|u| u.contains("Thermostat")));
}
/// What takes long is not waited for by the page that is opened next.
#[test]
fn leaving_a_page_stops_its_reading() {
    let mut t = open(tape().slow("tools", "programming"));
    t.click("Detective Suite");
    assert!(t.names().iter().any(|n| n.starts_with("Reading all programming")), "{:?}", t.names());
    t.click("Backup and Restore");
    assert!(t.sees("Back Up Now"));
    assert_eq!(t.world().ops.answer("tools", "programming"), 0, "nothing of it runs any more");
    t.click("Detective Suite");
    t.answer("tools", "programming");
    t.answer("tools", "programming");
    assert!(t.sees("2 events with programming, 5 lines"), "it is read when somebody looks again: {:?}", t.names());
}
/// A big house takes minutes to be put into words. Its scripts are there at once.
#[test]
fn all_programming_shows_the_scripts_before_their_words() {
    let mut t = open(tape().slow("tools", "programming"));
    t.click("Detective Suite");
    t.answer("tools", "programming");
    assert!(t.sees("2 events with programming, 5 lines") && t.names().iter().any(|n| n.starts_with("Every script is here.")), "{:?}", t.names());
    assert_eq!(t.calls("tools", "programming"), [json!({ "quick": true })], "the whole one is still being read");
    t.answer("tools", "programming");
    assert!(t.sees("2 events with programming, 5 lines") && !t.names().iter().any(|n| n.starts_with("Every script is here.")), "{:?}", t.names());
}
#[test]
fn a_page_says_what_it_is_for() {
    let mut t = open(tape());
    for page in ["Zigbee Health", "Update Manager", "Maintenance", "Validate Project", "Backup and Restore"] {
        t.click(page);
        let name = if page == "Backup and Restore" { "Backups" } else { page };
        t.click(&format!("What {name} is for"));
        assert!(t.sees("When you need it") && t.sees("Example") && t.sees("What you get"), "{page}: {:?}", t.names());
        t.click(&format!("What {name} is for"));
    }
}
#[test]
fn variables_somebody_made_stand_apart_from_those_of_the_system() {
    let mut t = open(tape());
    t.click("Variable Watch");
    t.click("Made by Me");
    assert!(t.sees("Guests staying") && t.sees("Evening mode") && !t.sees("Light level"));
    t.click("System");
    assert!(!t.sees("Guests staying") && t.sees("Light level") && t.names().iter().any(|n| n.contains("They cannot be removed")));
}
/// Putting the logs back took 79 seconds without a word on an EA-1.
#[test]
fn the_logs_go_back_with_the_way_shown() {
    let mut t = open(tape().slow("tools", "controller_logs_all").on("tools", "controller_logs_all", |_| Ok(json!({ "ok": true, "note": "Every log is back to normal." }))));
    t.click("Maintenance");
    t.click("Back to Normal");
    t.world().ops.put(LiveEvent { kind: "area", name: "tools.levels".into(), data: json!({ "on": "This controller", "done": 12, "total": 47, "now": "director" }) });
    t.settle();
    assert!(t.names().iter().any(|n| n.contains("12 of 47")) && t.names().iter().any(|n| n.contains("You can go to another page")), "{:?}", t.names());
}
#[test]
fn a_patch_that_needs_a_reboot_asks_for_it_when_it_is_installed() {
    let on = Arc::new(Mutex::new(0));
    let (a, b) = (on.clone(), on.clone());
    let list = json!({ "count": 1, "patches": [{ "name": "Cert", "title": "Cert", "folder": "C4_Cert", "version": "3.0.0.1", "status": "Available", "installed": false, "older": false, "has": null, "reboot": true, "primary_only": false, "url": "" }] });
    let mut t = open(tape().on("tools", "toolbox_patches", move |_| Ok(list.clone())).on("tools", "toolbox_patch_install", move |v| { *a.lock().unwrap() = 1; Ok(v.clone()) }).on("tools", "controller_reboot", |_| Ok(json!({ "ok": true, "note": "The controller is rebooting." })))
        .on("tools", "toolbox_output", move |_| { let mut n = b.lock().unwrap(); if *n > 0 { *n += 1 } Ok(match *n { 0 => json!({ "key": "", "running": false, "lines": [] }), 1..=3 => json!({ "key": "patch", "title": "Install a patch", "on": "This controller", "running": true, "state": "", "says": "", "lines": [] }), _ => json!({ "key": "patch", "title": "Install a patch", "on": "This controller", "running": false, "state": "ok", "says": "Cert 3.0.0.1 is installed", "lines": [] }) }) }));
    t.click("Patches");
    t.click("Cert");
    t.click("Install...");
    t.click("Install");
    for _ in 0..8 { std::thread::sleep(std::time::Duration::from_millis(300)); t.settle(); }
    assert!(t.sees("Reboot now?") && !t.asked("tools", "controller_reboot"), "{:?}", t.names());
    t.click("Reboot Now");
    assert_eq!(t.calls("tools", "controller_reboot"), [json!({ "confirm": true })]);
    assert!(t.names().iter().any(|n| n.starts_with("The controller reboots")), "it is followed until it is back: {:?}", t.names());
}
#[test]
fn the_support_zip_takes_the_snapshot_along_when_it_is_wanted() {
    let mut t = open(tape().on("tools", "controller_snapshot", |_| Ok(json!({ "file": "/tmp/snapshot.zip" }))).on("tools", "support_zip", |_| Ok(json!({ "file": "/tmp/support.zip", "holds": [], "left_out": [] }))));
    t.click("This Computer");
    t.click("Support Zip");
    t.click("With the controller's snapshot");
    t.click("Make Support Zip");
    t.settle();
    assert!(t.asked("tools", "controller_snapshot") && t.asked("tools", "support_zip") && t.names().iter().any(|n| n.ends_with("Send both: /tmp/snapshot.zip")), "{:?}", t.names());
}
#[test]
fn the_ports_of_another_device_are_one_click_away() {
    let mut t = open(tape());
    t.click("This Computer");
    t.click("Port Checker");
    t.click("Ports of a Device");
    assert!(t.world().sent.contains(&Msg::Other { to: "net", what: "open", data: json!("net.ports") }));
    t.click("The Same List in Network");
    assert!(t.world().sent.contains(&Msg::Other { to: "net", what: "open", data: json!("net.own_ports") }));
    // What the drivers are connected to: ping and terminal for each address.
    let mut t = open(tape());
    t.click("Controller Networking");
    t.right_click("Hue Bridge");
    t.click("Ping");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::Other { to: "net", what: "ping", data } if data["address"].as_str().is_some_and(|a| a.parse::<std::net::IpAddr>().is_ok()))), "{:?}", t.world().sent);
}

// ------------------------------------------------------------------ the clock and the address

fn setup(zone: &str) -> Recording {
    let zone = zone.to_string();
    let at = |a: &str| json!({ "automatic": true, "address": a, "netmask": "255.255.255.0", "gateway": "192.0.2.1", "mac": "00:0F:FF:01:02:03", "dns_automatic": true, "dns": ["192.0.2.1"], "domain": "lan" });
    tape().on("tools", "controller_setup", move |_| Ok(json!({ "clock": { "date": "2026-12-25", "time": "10:00:00", "zone": zone, "computer_zone": "America/New_York", "same_zone": false, "ahead_seconds": null }, "source": "internet", "server": "", "port": 123, "stored": at("192.0.2.10"), "in_use": at("192.0.2.10") })))
        .on("system", "project", |_| Ok(json!({ "data": { "timezone": "America/New_York" } })))
        .on("ovrc", "house", |_| Ok(json!({ "signed_in": true, "place": { "timezone": "America/Denver" }, "facts": [], "devices": [] })))
        .on("net", "devices", |_| Ok(json!({ "devices": [{ "id": 3, "ip": "192.0.2.44", "name": "Kitchen TV", "mac": "AA:BB:CC:00:00:01" }] })))
        .on("tools", "controller_clock_set", |a| Ok(a.clone()))
}
#[test]
fn the_zones_of_the_house_stand_beside_each_other() {
    let mut t = open(setup("America/Denver"));
    t.click("System Diagnostics");
    t.click("Clock and Address");
    assert!(t.names().iter().any(|n| n.starts_with("The time zones do not agree: the controller has America/Denver, the project America/New York, OvrC America/Denver")), "{:?}", t.names());
    t.click("Open the Project's Time Zone");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::Other { to: "system", what: "tab", .. })));
    // The computer stands elsewhere: the time of the house is worked out here.
    t.click("The Right Time There");
    let c = t.calls("tools", "controller_clock_set");
    let sent = chrono::NaiveDateTime::parse_from_str(&format!("{} {}", c[0]["date"].as_str().unwrap(), c[0]["time"].as_str().unwrap()), "%Y-%m-%d %H:%M:%S").unwrap();
    let there = (chrono::Utc::now() - sent.and_utc()).num_hours();
    assert!(c.len() == 1 && (6..=7).contains(&there), "Denver is 6 or 7 hours behind UTC: {there}");
}
#[test]
fn a_fixed_address_begins_with_what_is_in_use_and_warns_when_it_is_taken() {
    let mut t = open(setup("America/Denver"));
    t.click("System Diagnostics");
    t.click("Clock and Address");
    t.click("Always Give It This Address");
    assert!(t.world().sent.contains(&Msg::Other { to: "net", what: "open", data: json!("net.leases") }));
    t.click("Fixed");
    assert!(t.h.root().children_recursive().any(|n| { n.accesskit_node().value().is_some_and(|v| v == "192.0.2.1") }), "the gateway in use is filled in");
    t.fill("IP Address", "192.0.2.44");
    assert!(t.names().iter().any(|n| n.starts_with("At 192.0.2.44 the last network scan found Kitchen TV.")), "{:?}", t.names());
}
/// The address of the controller changes with the reboot: the program goes on at the new one, and says what is left.
#[test]
fn after_its_address_was_changed_the_controller_is_looked_for_there() {
    let mut t = open(setup("America/New_York").on("tools", "controller_address", |_| Ok(json!({ "stored": true, "needs_reboot": true, "address": "192.0.2.77", "note": "The new address is stored and counts after a reboot of the controller. Connect to 192.0.2.77 then." })))
        .on("tools", "controller_reboot", |_| Ok(json!({ "ok": true, "note": "The controller is rebooting." }))));
    t.click("System Diagnostics");
    t.click("Clock and Address");
    t.click("Fixed");
    t.fill("IP Address", "192.0.2.77");
    t.click("Change the Network...");
    assert!(!t.asked("tools", "controller_address"));
    t.click("Change");
    assert!(t.asked("tools", "controller_address"), "{:?}", t.names());
    t.click("Reboot");
    assert!(t.names().iter().any(|n| n.starts_with("The controller reboots") && n.contains("It comes back at 192.0.2.77.")), "{:?}", t.names());
}
#[test]
fn the_search_of_the_variables_keeps_its_room() {
    for w in [860.0, 1280.0] {
        let mut t = Bench::sized(ui_tools::module(), tape(), w, 700.0);
        t.settle();
        t.click("Variable Watch");
        let r = t.h.get_by_label("Search a name, device or room").rect();
        assert!(r.width() > 180.0 && r.right() <= w, "{w}: {r:?}");
    }
}

/// In a window of 900 x 600 nothing is cut off at the right, and nothing lies on something else.
#[test]
fn nothing_is_cut_off_in_a_small_window() {
    let mut t = Bench::sized(ui_tools::module(), tape(), area::testing::SMALL.0, area::testing::SMALL.1);
    t.settle();
    let cut = t.cut_anywhere(&[&["System Diagnostics"], &["Update Manager"], &["Account Services"], &["Controller Migration"], &["Zigbee Health"], &["All Jobs"], &["System Health"], &["Maintenance"], &["Patches"], &["Export History"], &["This Computer"], &["Device Logs"], &["Variable Watch"], &["Detective Suite"], &["Validate Project"], &["Backup and Restore"], &["Reports"]]);
    assert!(cut.is_empty(), "{cut:#?}");
}
