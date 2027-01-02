//! Area `tools`: everything under Composer's Tools menu, and diagnostics.
//!
//! | Page | Ops |
//! |---|---|
//! | System Diagnostics | `diagnostics`, `memory`, `network`, `devices`, `controller_status`, `sysman` |
//! | C4 ToolBox: health, restarts, logs | `controller_*`, `controllers_other`, `history_export` |
//! | System Manager: clock, address, snapshot | `controller_setup`, `controller_clock_set`, `controller_time_source`, `controller_address`, `controller_snapshot` |
//! | C4 ToolBox: this computer | `computer_ports`, `computer_reach`, `support_zip` |
//! | Update Manager | `update_state`, `update_versions`, `update_start`, `update_cancel` |
//! | Account Services | `account_state`, `account_ask`, `account_questions`, `account_answer` |
//! | Detective | `connections`, `programming`, `variables` |
//! | Zigbee and mesh health | `zigbee`, `zigbee_nodes`, `zigbee_decode` |
//! | Command console | `methods`, `device_commands`, `query`, `call`, `device_command` |
//! | Event monitor | `events_recent`, `events_clear` |
//! | Watch variables | `variables`, `variable_log` |
//! | Driver Lua | `lua_drivers`, `lua_output`, `lua_run` |
//! | Backup and restore | `backup_*`, `restore_check`, `restore_start`, `project_clear` |
//! | Compare, check, report | `compare`, `check`, `report`, `save_text` |
//!
//! Everything that reads uses a Director method the Python engine proved on the lab; the
//! exceptions say "untested live" in their doc comment. Restarts go through the System Manager
//! (`sysline.rs`). Nothing here updates a controller: no call for that is proven.
//!
//! Never run a restore against the lab controller.

mod account;
#[doc(hidden)] // public for tests/restore.rs
pub mod backup;
mod compare;
mod computer;
mod console;
mod detective;
mod diag;
mod events;
mod export;
mod health;
mod kept;
mod leaks;
mod lighting;
mod lua;
mod report;
mod scripts;
mod services;
mod setup;
mod stored;
mod sysline;
#[doc(hidden)]
pub mod update;
mod util;
mod zigbee;

use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, OpInfo, Value};

/// The area key: `POST /api/tools/<op>`.
pub const KEY: &str = "tools";

/// Every op of this area.
pub const OPS: &[OpInfo] = &[
    OpInfo::read("ping", "Answers without touching the Director"),
    // System Diagnostics
    OpInfo::read("diagnostics", "Director name and id, software versions, project version and lock, region, item counts and session counters"),
    OpInfo::read("info", "Same as diagnostics (the older name)"),
    OpInfo::read("memory", "The Director's memory report and the memory each driver uses"),
    OpInfo::read("memory_left", "Whether the connected controller runs out of memory, in one word (state: ok, look, bad, unknown) and one sentence. Quick").quiet(),
    OpInfo::read("driver_memory", "Which driver never gives memory back: the growth of every driver over weeks, from the controller's own hourly log, also from before a restart. bad: it is leaking and will slow the house; look: slow growth. Reads a snapshot of the controller: half a minute or more. Kept for half an hour (the log has a line an hour); fresh: true reads it now").args("{ id?: number, fresh?: boolean }"),
    OpInfo::read("network", "Network addresses of the project, connections that are up, and the Director's servers"),
    OpInfo::read("devices", "Physical devices the Director talks to and devices it discovered on the network"),
    OpInfo::read("controller_status", "Each controller's answers to the status reads Composer sends (controller, Director, Zigbee Server, ZAP). Untested live"),
    // Every op of a controller takes id: another controller of the project (controllers_other) instead of the connected one.
    OpInfo::read("sysman", "One read-only System Manager line command: status, version, locales, date, time, timezone. A virtual controller has none. id: another controller of the project (controllers_other)")
        .args("{ command?: string, id?: number }"),
    OpInfo::read("controller_health", "System Health of a real controller on one page: processor, memory, network, services and logs, each ok, look or bad with what to do, and one verdict. The limits are ours. The disk is known after the controller's own check: toolbox_run job health").args("{ id?: number }"),
    OpInfo::read("controller_report", "Inspector report: settings, versions, health, network, services, processes, log levels and update state of a controller as one text. save writes it into the downloads folder").args("{ id?: number, save?: boolean }"),
    OpInfo::read("history_export", "Everything the History agent recorded between two times (seconds since 1970) as a table (.csv) in the downloads folder. severity: Info, Warning or Critical, several with a colon").args("{ from: number, to?: number, severity?: string }"),
    // The controller's own support scripts, the way the C4 ToolBox runs them
    OpInfo::read("toolbox_jobs", "Which jobs of the C4 ToolBox this controller can do itself, with its own words about each (there: its script is on the controller; asks: what it does to the house; one: id picks another controller), and its name").args("{ id?: number }"),
    OpInfo::write("toolbox_run", "Run one job of the C4 ToolBox on the controller itself. Checks: health, inspector, light, thermal, airplay, unused (lists unused driver files). Restarts for the whole project: intercom, zigbee (the devices), navigators, reboot_all (every other controller and touch screen). What stops something needs confirm: true. It can take minutes: toolbox_output tells what it prints and how it went")
        .args("{ job: string, id?: number, confirm?: boolean }"),
    OpInfo::write("toolbox_erase", "ERASES a controller. factory: back as it came from the factory. image: its system installed anew, with version (3.4.3.741643-res) and repository (release or experience). typed: the name of the controller. Make a backup first. toolbox_output tells what it prints. Not tried on a real controller")
        .args("{ job: \"factory\" | \"image\", typed: string, confirm: boolean, id?: number, version?: string, repository?: string }").destroys("The whole project on that controller and all of its settings").person(),
    OpInfo::read("toolbox_patches", "The patches of Control4 on a controller: installed, and offered (older: older than what is installed, although the controller calls it an update). Takes some seconds").args("{ id?: number }"),
    OpInfo::write("toolbox_patch_install", "Install one patch that toolbox_patches offers. It cannot be taken off again from here. toolbox_output tells what it prints; how it went is read from the list afterwards. Not tried on a real controller")
        .args("{ folder: string, version: string, confirm: boolean, older?: boolean, id?: number }"),
    OpInfo::read("toolbox_output", "The running or last job of toolbox_run or toolbox_erase: running, state (ok, look, bad, unknown), says, and its lines").args("{ since?: number }").quiet(),
    OpInfo::read("toolbox_stop", "Stop waiting for the running job. The controller may go on with it"),
    // This computer
    OpInfo::read("computer_ports", "Port checker: every port a program on this computer waits on, and which program it is; needs: the ports this program uses itself; toolbox: the ports the C4 ToolBox checks"),
    OpInfo::read("computer_reach", "Service reachability: can this computer reach Control4, OvrC and the internet. Opens a connection to each and sends nothing. also: an address of your own, name or name:port. Only when the person asks for it").args("{ also?: string }"),
    OpInfo::read("support_zip", "Support zip in the downloads folder: what the person wrote (note), this computer, the log of the last 3 days, and the Inspector report of the controller (report: false leaves it out). Passwords, certificates and keys are taken out").args("{ note?: string, report?: boolean }"),
    OpInfo::read("controller_logs", "The logs of the programs on a real controller: name, level, and the file it writes; chatty: those at debug or trace now. A virtual controller has none").args("{ id?: number }"),
    OpInfo::write("controller_log_level", "How much one program of the controller writes into its log. level: one of controller_logs.levels").args("{ name: string, level: string, id?: number }"),
    OpInfo::read("controller_log_tail", "Start to read one log of the controller as it is written; controller_log_lines gives the lines. One at a time; it stops by itself when nobody asks for lines for a minute").args("{ name: string, id?: number }"),
    OpInfo::read("controller_log_lines", "The lines of the log that controller_log_tail reads").args("{ since?: number }").quiet(),
    OpInfo::read("controller_log_stop", "Stop reading the log"),
    OpInfo::read("controller_load", "Processor load, memory and every process of a real controller. A virtual controller has none").args("{ id?: number }").quiet(),
    OpInfo::read("controller_network", "How a real controller itself is on the network: address, mask, MAC, DNS, host name").args("{ id?: number }"),
    OpInfo::write("controller_service", "Start or stop one program of the controller (sysman status lists them). What it does stands still while it is stopped").args("{ name: string, on: boolean, confirm?: boolean, id?: number }"),
    OpInfo::write("controller_restart", "Stop and start programs of the controller, one after the other (names: comma separated; sysman status lists them with what they do). What is switched off stays off. navigator: the on-screen menus. freeswitch: the intercom. zserver2,zap: Zigbee. director: the whole house stands still for a moment. all: on every controller of the project, one after the other")
        .args("{ names: string, confirm: boolean, id?: number, all?: boolean }"),
    OpInfo::write("controller_logs_all", "One log level for every program of the controller: debug to look for a fault, default to put it back. all: on every controller of the project. The answer names what did not take it (missed) and what still writes at debug (still_debug). back: each log its own level, the way back").args("{ level?: string, id?: number, all?: boolean, back?: [{ id?: number, name: string, level: string }] }"),
    OpInfo::read("controllers_other", "The other controllers of the project, beside the one that is connected, with their addresses. Not tried on a real system with more than one yet"),
    OpInfo::read("controller_setup", "Clock and time zone of a real controller, where it gets the time (internet, own, server), and its address, DNS and domain: in_use beside stored, which counts from the next start").args("{ id?: number }"),
    OpInfo::write("controller_clock_set", "Set the clock of a controller to this computer's time, or to date (2026-12-25) and time (17:30:00), written as it is where the controller stands").args("{ date?: string, time?: string, id?: number }"),
    OpInfo::write("controller_time_source", "Where a controller gets the time: internet, own (its own clock), or server with its name or address").args("{ source: \"internet\"|\"own\"|\"server\", server?: string, id?: number }"),
    OpInfo::write("controller_address", "Give a controller a fixed address (automatic: false) or one from the router, DNS servers and domain. What is not given stays. Its network starts again at once; with another address every app and driver has to find it anew").args("{ automatic?: boolean, address?: string, netmask?: string, gateway?: string, dns?: string[], domain?: string, confirm: boolean, id?: number }"),
    OpInfo::read("controller_snapshot", "Snapshot: every log and the state of a controller as one zip, made by the controller, into the downloads folder. Takes half a minute to some minutes").args("{ id?: number }"),
    OpInfo::write("controller_reboot", "Reboot the whole controller. Nothing in the house works for some minutes. With id: another controller of the project (controllers_other). others: every one but the connected one").args("{ confirm: boolean, id?: number, others?: boolean }"),
    OpInfo::read("update_state", "Update Manager: the version the controller runs and what its update service says (state, every device with its version and status, messages). Listens for the answers for some seconds. A virtual controller has no update service.")
        .args("{ seconds?: number }"),
    OpInfo::read("update_versions", "The OS versions newer than the one of this controller, as Control4 offers them, and for each whether it can be started here (here, why_not: OS 4 and later need Control4's permission); behind: the devices that are online and run an older version than the controller; catch_up: the controller's own version, which update_start takes to bring those devices up to it (here, why_not); project: the name to type; backup: there is a complete one from the last hour. Asks Control4 for the list, at most once an hour; fresh: ask now").args("{ fresh?: boolean }"),
    OpInfo::write("update_start", "Start an OS update of the controller and all of its devices. version from update_versions: a newer one, or the controller's own (catch_up) when a device is behind, which brings the devices that are behind up to the controller; typed: the name of the project. Needs a complete backup from the last hour. The house does not work meanwhile, and there is no way back. Never tried on a real controller from this program")
        .args("{ version: string, typed: string, confirm: boolean }").destroys("The OS version that runs now").person(),
    OpInfo::write("update_cancel", "Call off an OS update: what has begun is finished, what waits is not done. Never tried on a real controller from this program").args("{ confirm: boolean }").person(),
    // Account Services: registering the old way, with the 10-digit code
    OpInfo::read("account_state", "Account Services: is the connected controller registered with Control4 (yes, no, unknown), does it reach Control4's servers, the controller's own words, and what can be done now and why not. Waits up to 10 seconds for the controller").quiet(),
    OpInfo::write("account_ask", "Ask the person to register the connected controller with the 10-digit code of the customer's account, to check it in, or to unregister it. Sends nothing to the controller: a person answers in Tools > Account Services. Never ask anybody for the code")
        .args("{ do: \"register\" | \"check_in\" | \"unregister\" }")
        .example(r#"{"do":"check_in"}"#),
    OpInfo::read("account_questions", "The questions of account_ask that wait for a person").person().quiet(),
    OpInfo::write("account_answer", "The person's answer to a question of account_ask. Yes registers the controller with the 10-digit code, checks it in, or unregisters it (typed: the controller's name), and reads the state again. Unregistering ends remote access and the services of the customer's account until there is a new code")
        .args("{ ask: string, yes: boolean, typed?: string, code_secret?: string }").person(),
    // Detective
    OpInfo::read("connections", "Every binding of every device and what it is connected to, hidden items included"),
    OpInfo::read("programming", "Every event that has a script, with the whole script; all: true adds declared events without one. quick: true answers at once, with the texts the controller keeps and events by number")
        .args("{ all?: boolean, quick?: boolean }"),
    OpInfo::read("variables", "Every variable of every device with its current value, hidden and read-only ones included. device gives those of one device and its parts, room those of one room (by name), text those whose own name or device has it")
        .args("{ device?: number, room?: string, text?: string }"),
    OpInfo::read("items", "Every item of the project as a flat list: id, name, kind, room, driver file"),
    // Zigbee
    OpInfo::read("zigbee", "What can be read about the Zigbee mesh: related items, Zigbee addresses, each controller's Zigbee Server and ZAP state, and why node health is pending"),
    OpInfo::read("zigbee_nodes", "Signal, last contact, battery or route and firmware of every Zigbee device, with the device of the project it is (device_id, name, room). Before OS 4 the controller is asked itself; with OS 4 it is listened to for some seconds, which needs a signed-in account")
        .args("{ seconds?: number }"),
    OpInfo::read("zigbee_decode", "Decode one captured Zigbee 3 protobuf payload (hex) with the schema; key material is removed")
        .args("{ hex: string, type?: string }"),
    // Console
    OpInfo::read("methods", "The catalog of Director methods: parameters, whether each was proven live, and how risky it is"),
    OpInfo::read("device_commands", "The device and agent command vocabulary with parameter names"),
    OpInfo::read("query", "Run one read-only Director method by hand and return the raw reply")
        .args("{ method: string, params?: [{ name: string, type?: string, value: any, raw?: boolean }], timeout_secs?: number }"),
    OpInfo::write("call", "Run any Director method by hand and return the raw reply. Writes need confirm: true; dangerous ones also confirm_danger: true")
        .args("{ method: string, params?: [{ name: string, type?: string, value: any, raw?: boolean }], confirm?: boolean, confirm_danger?: boolean, timeout_secs?: number }"),
    OpInfo::write("device_command", "Send one command to a device or agent (SendToDevice) and return the raw reply. Commands that are not reads need confirm: true")
        .args("{ device_id: number, command: string, params?: [{ name: string, value: any, type?: string }], confirm?: boolean, confirm_danger?: boolean }"),
    // Events
    OpInfo::read("event_names", "Every event name the Director can send, per Director version"),
    OpInfo::read("events_recent", "Director events recorded since this area was first used, newest last")
        .args("{ since?: number, limit?: number, name?: string, device_id?: number, skip_alive?: boolean }"),
    OpInfo::read("events_clear", "Empty the event recorder, or one of its lists (nothing on the controller changes)").args("{ what?: \"messages\" | \"lua\" | \"variables\" }"),
    OpInfo::read("variable_log", "Variables that changed since the program started listening, with the value before, newest last")
        .args("{ since?: number, limit?: number, device_id?: number, variable_id?: number }"),
    // Driver Lua
    OpInfo::read("lua_drivers", "The drivers that can run Lua, and how many lines each has printed"),
    OpInfo::read("lua_output", "What drivers printed, newest last").args("{ device_id?: number, since?: number, limit?: number }"),
    OpInfo::write("lua_run", "Run Lua inside one driver and return what it printed, for example print(C4:GetDriverConfigInfo('name'))")
        .args("{ device_id: number, code: string, wait_ms?: number }"),
    // Backup and restore
    OpInfo::read("backup_start", "Start a read-only backup of the whole project and all its driver files into a folder on this computer. note: a few words of your own that name it. extras: opaque files of ours to carry inside the backup under composer-extras/ (real Composer ignores them on restore), each as { path, b64 } with the bytes base64-encoded")
        .args("{ note?: string, extras?: [{ path: string, b64: string }] }"),
    OpInfo::read("backup_status", "The running or last backup or restore: stage, progress, result").quiet(),
    OpInfo::read("backups", "The backups on this computer, newest first, with the controller each came from (origin: this, other, file, unknown). The safety copies made before a removal are among them (copy: true): the project without its driver files"),
    OpInfo::read("backup_detail", "The manifest of one backup").args("{ name: string }"),
    OpInfo::read("backup_verify", "Re-read every file of one backup against its checksums").args("{ name: string }"),
    OpInfo::read("backup_open", "Take a project saved by Composer (.c4p) or a copied backup (.zip) into the list of backups. The controller is not touched. from_library: the driver files in it are copies of ours, so a restore leaves the ones the controller has alone unless ours is newer")
        .args("{ path: string, from_library?: boolean }"),
    OpInfo::read("backup_copy", "Write one backup as a single file (.c4p) that Composer opens too, to the downloads folder, another one, or exactly this file").args("{ name: string, folder?: string, file?: string }"),
    // Written down on this computer only, so it works on a system that is look only too; a write, so that it can be undone.
    OpInfo::write("backup_note", "Give one backup a few words of your own (\"before the lighting change\"), so that two of the same house can be told apart. Only on this computer; an empty note takes it away")
        .args("{ name: string, note: string }").local(),
    OpInfo::write("backup_delete", "Delete one backup folder from this computer (the controller is not touched)")
        .args("{ name: string, confirm: boolean }"),
    OpInfo::read("restore_check", "What putting a backup back would change on the controller, without changing anything").args("{ name: string }"),
    OpInfo::write("restore_start", "DESTROYS the project on the controller and puts a backup in its place, driver files included. Saves what is there first, reads back after. complete is false only when something of the backup is missing or different; what the controller adds by itself is named in the text. Run restore_check before")
        .args("{ name: string, confirm: boolean }"),
    OpInfo::write("project_clear", "Clear Project: the controller is left with an empty project. Makes a whole backup first (nothing is cleared without it) and reads back after. backup_status says how far it is. restore_start with that backup brings everything back")
        .args("{ confirm: boolean }").destroys("The whole project on the controller: rooms, devices, connections, agents, programming and settings"),
    // Whole project
    OpInfo::read("compare", "Every difference between two projects, matched by name and place. A project is \"live\" (the controller now) or the name of a backup")
        .args("{ a: string, b?: string, kind?: string, limit?: number }"),
    OpInfo::read("check", "Look for mistakes in the project: steps that use a device that is gone, missing or double network addresses, double names"),
    OpInfo::read("report", "The system as text: project, design, agents, connections, network, programming, variables. driver_files adds the file of its driver to every device")
        .args("{ parts?: string[], unconnected?: boolean, driver_files?: boolean }"),
    OpInfo::read("lighting_report", "Composer's reports for lighting panels as text: panels, modules or loads (the load schedule)").args("{ kind: 'panels' | 'modules' | 'loads' }"),
    OpInfo::read("save_text", "Write text to a new file in the downloads folder of this computer").args("{ name: string, text: string }"),
];

/// A job on the heap, made in a function of its own: written out in `run`, each of them takes room in its one stack
/// frame in a debug build, and together they were more than 700 KiB.
#[inline(never)]
fn boxed<F: std::future::Future>(make: impl FnOnce() -> F) -> std::pin::Pin<Box<F>> { Box::pin(make()) }

/// Run one op. What goes wrong with the computer or the network is said in words (`util::in_words`).
pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    boxed(|| run(op, args, ctx)).await.map_err(|mut e| {
        e.message = util::in_words(&e.message);
        e
    })
}

async fn run(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let args = Args::new(args);
    if op != "ping" {
        // The recorder only listens; it makes the event monitor useful from the first look.
        events::ensure_started(ctx);
    }
    // Boxed where much is waited for: otherwise every op carries the room of the biggest one on the stack.
    match op {
        "ping" => Ok(json!({ "area": KEY, "pong": true })),
        "diagnostics" | "info" => boxed(|| diag::overview(ctx)).await,
        "memory" => boxed(|| diag::memory(ctx)).await,
        "memory_left" => boxed(|| sysline::memory_left(ctx)).await,
        "driver_memory" => boxed(|| leaks::driver_memory(ctx, &args)).await,
        "network" => boxed(|| diag::network(ctx)).await,
        "devices" => boxed(|| diag::devices(ctx)).await,
        "controller_status" => boxed(|| zigbee::controller_status(ctx)).await,
        "sysman" => boxed(|| diag::sysman(ctx, &args)).await,
        "controller_health" => boxed(|| health::health(ctx, &args)).await,
        "controller_report" => boxed(|| health::report(ctx, &args)).await,
        "toolbox_jobs" => boxed(|| scripts::jobs(ctx, &args)).await,
        "toolbox_run" => boxed(|| scripts::run(ctx, &args)).await,
        "toolbox_erase" => boxed(|| scripts::erase(ctx, &args)).await,
        "toolbox_patches" => boxed(|| scripts::patch_list(ctx, &args)).await,
        "toolbox_patch_install" => boxed(|| scripts::patch_install(ctx, &args)).await,
        "toolbox_output" => scripts::output(&args),
        "toolbox_stop" => scripts::stop(),
        "history_export" => boxed(|| export::run(ctx, &args)).await,
        "computer_ports" => boxed(|| computer::ports()).await,
        "computer_reach" => boxed(|| computer::reach(&args)).await,
        "support_zip" => boxed(|| computer::support(ctx, &args)).await,
        "controller_logs" => boxed(|| sysline::list(ctx, &args)).await,
        "controller_log_level" => boxed(|| sysline::level(ctx, &args)).await,
        "controller_log_tail" => boxed(|| sysline::tail_start(ctx, &args)).await,
        "controller_log_lines" => sysline::tail_lines(&args),
        "controller_log_stop" => sysline::tail_stop(),
        "controller_load" => boxed(|| sysline::processes(ctx, &args)).await,
        "controller_network" => boxed(|| sysline::network(ctx, &args)).await,
        "controller_service" => boxed(|| sysline::service(ctx, &args)).await,
        "controller_restart" => boxed(|| sysline::restart(ctx, &args)).await,
        "controller_logs_all" => boxed(|| sysline::level_all(ctx, &args)).await,
        "controllers_other" => boxed(|| sysline::others(ctx)).await,
        "controller_setup" => boxed(|| setup::read(ctx, &args)).await,
        "controller_clock_set" => boxed(|| setup::set_clock(ctx, &args)).await,
        "controller_time_source" => boxed(|| setup::set_source(ctx, &args)).await,
        "controller_address" => boxed(|| setup::set_address(ctx, &args)).await,
        "controller_snapshot" => boxed(|| setup::snapshot(ctx, &args)).await,
        "controller_reboot" => boxed(|| sysline::reboot(ctx, &args)).await,
        "update_state" => boxed(|| update::state(ctx, &args)).await,
        "update_versions" => boxed(|| update::versions(ctx, &args)).await,
        "update_start" => boxed(|| update::start(ctx, &args)).await,
        "update_cancel" => boxed(|| update::cancel(ctx, &args)).await,
        "account_state" => boxed(|| account::state(ctx)).await,
        "account_ask" => boxed(|| account::ask(ctx, &args)).await,
        "account_questions" => account::questions(ctx),
        "account_answer" => boxed(|| account::answer(ctx, &args)).await,
        "connections" => boxed(|| detective::connections(ctx)).await,
        "programming" => boxed(|| detective::programming(ctx, &args)).await,
        "variables" => boxed(|| detective::variables(ctx, &args)).await,
        "items" => boxed(|| detective::items_list(ctx)).await,
        "zigbee" => boxed(|| zigbee::overview(ctx)).await,
        "zigbee_nodes" => boxed(|| zigbee::nodes(ctx, &args)).await,
        "zigbee_decode" => zigbee::decode_op(&args),
        "methods" => console::methods(),
        "device_commands" => console::device_commands(),
        "query" => boxed(|| console::call(ctx, &args, true)).await,
        "call" => boxed(|| console::call(ctx, &args, false)).await,
        "device_command" => boxed(|| console::send_device_command(ctx, &args)).await,
        "event_names" => events::names(),
        "events_recent" => {
            let recent = events::recent(&args)?;
            boxed(|| events::named(ctx, recent)).await
        }
        "events_clear" => events::clear(args.opt_str("what")?),
        "variable_log" => events::changes(&args),
        "lua_drivers" => boxed(|| lua::drivers(ctx)).await,
        "lua_output" => boxed(|| lua::output(ctx, &args)).await,
        "lua_run" => boxed(|| lua::run(ctx, &args)).await,
        "backup_start" => backup::start(ctx, &args),
        "backup_status" => backup::status(),
        "backups" => boxed(|| backup::list(ctx)).await,
        "backup_detail" => backup::detail(ctx, &args),
        "backup_verify" => backup::verify_op(ctx, &args),
        "backup_open" => boxed(|| backup::open_file(ctx, &args)).await,
        "backup_copy" => boxed(|| backup::copy_out(ctx, &args)).await,
        "backup_note" => backup::note(ctx, &args),
        "backup_delete" => backup::delete(ctx, &args),
        "restore_check" => boxed(|| backup::restore_check(ctx, &args)).await,
        "restore_start" => boxed(|| backup::restore_start(ctx, &args)).await,
        "project_clear" => boxed(|| backup::project_clear(ctx, &args)).await,
        "compare" => boxed(|| compare::run(ctx, &args)).await,
        "check" => boxed(|| report::check(ctx)).await,
        "report" => boxed(|| report::report(ctx, &args)).await,
        "lighting_report" => boxed(|| lighting::report(ctx, &args)).await,
        "save_text" => report::save_text(&args),
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}

/// Pure pieces exposed for this crate's own integration tests. Not an API.
#[doc(hidden)]
pub mod testing {
    pub use crate::backup::{drivers_used, project_counts};
    pub use crate::detective::{declared_events, scheduler_entries};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn op_names_are_unique_and_described() {
        let mut seen = std::collections::HashSet::new();
        for op in OPS {
            assert!(seen.insert(op.name), "{} is listed twice", op.name);
            assert!(op.summary.len() > 10, "{} needs a summary", op.name);
        }
    }
}
