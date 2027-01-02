//! Plans. A plan says in plain words what a house has: rooms, devices, cables, scenes, keypads, scripts. An AI can
//! write one from a proposal. This area checks it, turns it into a Control4 project, and puts that on a controller.

pub mod ai;
pub mod blueprint;
pub mod drivers;
pub mod example;
pub mod extras;
pub mod fields;
mod glyphs;
pub mod guide;
pub mod hand;
pub mod house;
pub mod inside;
mod words;
pub mod keep;
pub mod load;
pub mod look;
pub mod names;
pub mod paper;
pub mod papers;
pub mod place;
pub mod ports;
mod print;
pub mod racks;
pub mod rooms;
pub mod steady;
pub mod tools;
pub mod writeback;
pub mod writer;

use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, OpInfo, Value};
use drivers::Drivers;
use example::Here;
use keep::Shelf;
use std::path::PathBuf;
use writer::{Stamp, Written};

pub const KEY: &str = "plan";

/// The plan format, for people and for an AI.
pub const FORMAT: &str = include_str!("../PLAN-FORMAT.md");
/// A made-up house that uses nearly all of it, with real drivers: this is what an AI learns from.
pub const EXAMPLE: &str = include_str!("../example-house.json");

const PLAN: &str = "{ plan?: object, path?: string (a file with the plan), name?: string (a plan that is kept here) }";

pub const OPS: &[OpInfo] = &[
    OpInfo::read("ping", "Answers when this area is there"),
    OpInfo::read("help", "How to write a plan: read this first. A plan describes a whole house in plain words (rooms, devices, cables, scenes, keypads, schedules, scripts) and becomes a Control4 project in one go. example: true also gives a made-up house as a plan").args("{ example?: boolean }").local(),
    OpInfo::read("check", "Look through a plan: everything that is wrong with it, what was filled in because the plan left it open, what the project would hold, and driver files that are not here. in_the_racks and in_the_ports: what the people who build it should look at, which never keeps a project from being made. not_known: fields in the plan that this program does not know, so they do nothing. Changes nothing").args(PLAN).local(),
    OpInfo::read("look", "A plan the way a person reads it: the house room by room with its devices, what is joined to what, scenes, keypads, schedules and scripts in plain words, and where something is wrong. ends of a device or a room: where a line can begin (gives) or stop, with its kinds; free ones have none yet. joined: every line, with what it is in the plan (the number of its cable, the word a room uses, or the keypad and its button). ports: the network and power gear with every port and outlet, what is plugged in where and with which labels, what waits, and what is wrong. To say what is on a port or an outlet, use its says (\"Kitchen TV, through Patch Panel 12\"); restarts is everything that goes off and on with an outlet. plugged of a device: the port and the outlet it hangs on").args(PLAN).local(),
    OpInfo::read("can", "What a device or a room of a plan can start a script with (events), be told to do (commands; needs: only with a value, see its driver) and be asked (conditions), in words a plan understands. of: \"Room/Name\", or the room with room: true").args("{ plan?: object, path?: string, name?: string, of: string, room?: boolean }").local(),
    OpInfo::read("plans", "The plans that are kept on this computer, the newest first. The person sees them on the page Plan").local(),
    OpInfo::read("open", "A plan that is kept here, as it is and as a readable text").args(PLAN).local(),
    OpInfo::write("keep", "Keep a plan on this computer under a name (the house's when left out). The person sees it at once on the page Plan. One with the same name is replaced; the older ones stay in the folder beside it. Cables that stand in both keep the inputs and outputs they had: where one would move, its ends are written into it (cables_held says how many, plan is what was kept)").args("{ plan?: object, path?: string, name?: string, copy_of?: string, beside?: object (only what remove gave back for its undo) }").local(),
    OpInfo::write("change", "Change parts of a plan that is kept here without sending all of it. set: parts of a plan; a device (same room and name), cable, scene, variable, schedule (same name), script (same note), floor, keypad or room that is there is replaced by yours, a new one is added; places, switches and rooms of a blueprint one by one, null takes one away. remove: names of what goes, devices as \"Room/Name\", scripts by their note, cables as they stand. A cable is found by its from and to: to plug something in elsewhere, the old one goes into remove and the new one into set. \"Outlet 3 of the WattBox is the router\" is the cable { \"from\": \"Rack/WattBox:3\", \"to\": \"Rack/Router\", \"kind\": \"power\" }").args("{ name: string, set?: object, remove?: object }").local(),
    OpInfo::write("rack_fill", "Put the gear of its room that stands in no rack yet into a rack of a plan that is kept here: the network on top, small boxes on shelves, heavy things at the bottom with air around them. Nothing that stands there is moved. Without a rack a new one is made. plates: also close the free spaces. Answers with the rack and with what found no place").args("{ name: string, rack?: string, plates?: bool }").local(),
    OpInfo::write("ports_fill", "Plug in what is not plugged in yet, in a plan that is kept here: the router on the modem, the switch on the router, what needs PoE on ports that give it, the modem, the router and the switches on the first outlets of the WattBox, then the gear of its rack from the top down. A cable to a port that is gone gets another one. What stands in another room goes through the patch panel beside the switch, when there is one, and a device that is on a patch panel already gets its patch cord. Nothing that is plugged in is moved. Answers with what it did (a patch cord has an empty says), and what found no place. what: only the network cables, or only the power cords").args("{ name: string, what?: \"network\"|\"power\" }").local(),
    OpInfo::write("blueprint_file", "Take a floor plan (a PDF, a scan, a photo) into the folder of the plans. Answers with the name of its file and its pages: put that into the plan under blueprints, see help").args("{ path: string }").local(),
    OpInfo::read("blueprint_picture", "A blueprint of a plan as a picture file (PNG) to look at: with lines at every tenth to read places from, and numbered dots where the devices are; marks says what the numbers are. part: only this piece of it, larger: [left, top, right, bottom] from 0 to 1. Instead of a plan, the path of a drawing and a page").args("{ name?: string, blueprint?: string (the first one when left out), path?: string, page?: number, part?: number[4], grid?: boolean (true), marks?: boolean (true) }").local(),
    OpInfo::read("papers", "Papers of a house as one PDF. With for: \"client\" the home guide for the people who live there: the floor plans, every keypad with what each button does in plain words, which button is for which light, the scenes, the rooms, and what happens by itself. Everything in it can be tapped, there is nothing technical in it, and notes says what to look at before it is sent. A button or a scene can have its own sentence in the plan, as \"in words\". Without for, the papers for the people who put the house in: the floor plans with everything marked and numbered on them, every keypad as it is engraved, the lights, the devices by room, the racks, what is on every network port and outlet with the labels to print, the cables, and what is left to do. Answers with the file and what is on which page. The numbers (L3, K1, W2) are written into the plan as key the first time, so they stay the same later").args("{ plan?: object, path?: string, name?: string, for?: \"installers\"|\"client\", parts?: [\"plans\", \"keypads\", \"lights\", \"scenes\", \"rooms\", \"alone\"] (what is in the client's guide; all but the last when left out), from?: string (whom the client can ask, for the first page), customer?: string, address?: string, phone?: string (whose house it is and where, for the first page of the installers; kept nowhere) }").local(),
    OpInfo::write("papers_save", "Save the papers of a plan (see papers) where somebody wants them").args("{ plan?: object, path?: string, name?: string, for?, parts?, from?, customer?, address?, phone?, to?: string (a file or a folder; Documents/Control4/Papers when left out), replace?: boolean }").local(),
    OpInfo::write("remove", "Take a plan away from this computer. No controller and no project file changes").args("{ name: string }").local(),
    OpInfo::write("rename", "Give a plan that is kept here another name. A house that is called like its plan gets the new name too (house: false leaves it)").args("{ name: string, to: string, house?: boolean }").local(),
    OpInfo::read("proposal", "The words of a proposal on this computer: a PDF, a Word or Excel file, or a text").args("{ path: string }").local(),
    OpInfo::read("brief", "The text to give to an AI so that it writes a plan from a proposal or an idea: how to write one, the drivers on this computer, and what the house should have. joined: true for an AI that works with this program through MCP").args("{ text?: string, files?: string[], name?: string, joined?: boolean, drivers?: boolean }").local(),
    OpInfo::read("ai", "The AI program on this computer that writes a plan by itself (Claude Code, Codex or Gemini CLI, as picked in Settings), and how far it is: state idle, running, done, stopped or failed, what it did, its last words").local().quiet(),
    OpInfo::read("ai_draft", "The plan the AI on this computer is writing right now, as far as it is, the way look tells it").local().quiet(),
    OpInfo::write("ai_start", "Let the AI program on this computer write a plan from a proposal or an idea, or change the plan name as text says. It uses the account of the person. files: proposals and drawings (PDF, pictures, Word, Excel)").args("{ text?: string, name?: string, files?: string[] }"),
    OpInfo::write("ai_stop", "Stop the AI that writes a plan. What it has kept stays").local(),
    OpInfo::write("save", "Turn a plan into a project file (.c4p) on this computer, with its drivers in it. The written file is read back: read_back counts the properties, extra parts, announcements and button screens that are in it, and not_in_file names those that are not").args("{ plan?: object, path?: string, name?: string, to?: string, replace?: boolean }").local(),
    OpInfo::write("load", "Turn a plan into a project and put it on the connected controller. Everything on the controller is replaced; what was there is saved with the backups first. Where the house is (zip code, place on the map, time zone) is taken from the project that is there when the plan leaves it out (filled says what). The owner, the dealer and the notes are put back (keep_information: false leaves them out, for another house). Then the controller is asked what really arrived, and the properties of the plan are given to the drivers one by one, each read back: properties counts them (given, already, refused with the reason, changed_again). properties: false leaves them out. One that may be a password, a key, a code or an account is never given. Extra parts of devices are not put on: not_put_on_the_controller names them. right is only true when every property and part of the plan is there too").args("{ plan?: object, path?: string, name?: string, keep_information?: boolean, properties?: boolean, target?: 'virtual' or 'real' (default real; 'virtual' refuses unless the open session is a local virtual Director; a real-controller load is never blocked; any other value is refused), confirm: true }").destroys("The whole project on the controller; a backup of it is made first"),
    OpInfo::read("place", "Where the house of a plan is, beside what the connected project says: fill lists what the plan leaves open and loading takes from its zip code or the project, set the same as parts for change, missing what nobody knows. information: the Information tabs with words on them, which loading puts back").args(PLAN).quiet(),
    OpInfo::read("load_status", "How far the load that runs is, or how the last one ended: state idle, running, done or failed, with the whole answer of load, also what was not set (properties, settings_refused, not_put_on_the_controller)").local().quiet(),
    OpInfo::read("source", "The proposal a plan that is kept here was written from: its words, and the names of its files. It lies beside the plan and never goes into the plan, the project file or the papers").args("{ name: string }").local(),
    OpInfo::write("source_add", "Put a proposal beside a plan that is kept here, or add to it: words, or files whose words are read").args("{ name: string, text?: string, files?: string[] }").local(),
    OpInfo::read("lost", "What somebody added on the controller since this plan was loaded, and the plan does not have: loading again takes it away. names, and items with their numbers in the project (take brings them into the plan). known: false when the plan was never loaded from here").args("{ name: string }"),
    OpInfo::read("compare", "Ask the controller, piece by piece, whether it holds what the plan says. A plan that was not loaded there, like one made with from_house, is compared by name (by: name), as differences does. left_to_the_controller: connections between things the controller puts in itself, no fault of the load. The driver properties of the plan are compared too; not_compared names those a load never gives. all: also the number and name of every item the plan does not have").args("{ plan?: object, path?: string, name?: string, all?: boolean }"),
    OpInfo::write("push_extras", "Write a plan's extra layers (the floor-plan layout, the rack and port maps, the labels and the plan reference) into the connected controller, so any computer that connects pulls them with pull_extras. The floor-plan images themselves also ride, stored on the controller's own storage; drawings names which rode, where, and under skipped any too big to ride (they stay in the plan file). Nothing of the Control4 project itself changes; the controller reads it back to confirm. overflow names anything too big to carry (and how much)").args(PLAN),
    OpInfo::read("from_house", "Make a plan from the house that is connected: its floors, rooms, devices with their addresses, connections, what each room uses, keypads with what is engraved, scenes, variables, schedules and where it is. It is kept on this computer under the name of the project, and nothing on the controller changes. What a person set inside the drivers (Properties) is in it when the driver file is on this computer; anything that may be a password, a key or an account never is, and is named in left. left says everything else a plan cannot hold").args("{ name?: string }").local(),
    OpInfo::read("from_file", "Make a plan from a saved Control4 project file (.c4p) on this computer, the same as from_house makes one from a connected house: rooms, devices, connections, scenes, keypads, variables, schedules, and the programming read for comparing. No controller is needed and nothing is sent anywhere; the file is only read. It is kept on this computer under the name of the project. path is the .c4p file").args("{ path: string, name?: string }").local(),
    OpInfo::read("write_programming", "Write the programming a plan carries (captured by from_house or from_file) INTO a copy of a saved project file (.c4p), every script's references remapped to that project's own devices, variables and scenes BY NAME. No controller is touched and the original file is never changed; a new .c4p is written. The source plan is given the usual way (plan / path / name); into is the target .c4p. not_mapped lists every step left out because an id could not be matched with confidence (a device or scene that is not in the target, or a driver's own variable whose number cannot be trusted), each with its reason, and with a suggestion where exactly one device of the same room and driver is in the target under a name the source does not have: it is never applied by itself, give it as map when it is right — nothing is guessed and nothing is silently dropped, and all_accounted says only that every captured step was either written or listed: it is also true when steps are missing. complete (and verified) is true only when the file was read back, held against the source, and NOTHING was left out; otherwise left_out says how many steps are missing and result says it in words: tell the person. Into a copy of the very project it came from everything is written as it was. The result is written to a NEW file and only put in place after it reads back correctly, so the original is safe and a half-written result is never kept").args("{ plan?: object | path?: string | name?: string (the source), into: string (target .c4p), out?: string (result path; default alongside), overwrite?: bool (replace an existing out, default false), map?: { [\"Room->Name in the source\"]: \"Room->Name in the target\" } (devices that are called differently there; the answer says under mappings which were used), source_file?: string (the source .c4p, so a driver's own variable can be written when its driver is byte-for-byte the same in both; a plan given by name remembers it), confirm: true }").local(),
    OpInfo::read("differences", "A plan and the house that is connected, side by side: one row for each difference, with what the plan has and what the house has. send: the calls that bring the plan's side into the house (each is an op of its own area, to be asked about like any change), empty with the reason under send_note. takes: take can bring the house's side into the plan. send_waits, take_waits: it can go once another row has gone, ask again after that. Changes nothing").args(PLAN),
    OpInfo::write("take", "Bring the house's side of some differences into a plan that is kept here. rows: ids from differences. items: numbers of rooms and devices in the project that the plan does not have (lost names them). Nothing on the controller changes. left says what could not be taken and why").args("{ name: string, rows?: string[], items?: number[] }"),
    OpInfo::read("extras_state", "Does the connected system carry the same drawings, racks and labels as a plan that is kept here? differs names the parts that are not the same, newer says which side was changed last (here or system)").args("{ name: string }").quiet(),
    OpInfo::write("extras_take", "Take the drawings, racks, ports, labels and network cables the connected system carries into a plan that is kept here. The rest of the plan stays, and nothing on the controller changes").args("{ name: string }"),
    OpInfo::read("pull_extras", "Read the extra layers a plan left in the connected controller: the floor-plan layout, the rack and port maps, the labels and the plan reference. The floor-plan images that rode are fetched from the controller into this computer's blueprints (drawings says what was fetched, already_here, or failed), so the plans show with no file brought along. A computer that does not have this plan yet keeps it too (kept_as). found is false when the controller carries none"),
];

pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let a = Args::new(args);
    match op {
        "ping" => Ok(json!({ "area": KEY, "ok": true })),
        "help" => {
            let example = if a.bool_or("example", false)? { serde_json::from_str(EXAMPLE)? } else { Value::Null };
            Ok(json!({ "format": FORMAT, "example": example }))
        }
        "check" => check(ctx, &a).await,
        "look" => look(ctx, &a).await,
        "can" => {
            let (plan, of, room) = (load::plan_of(ctx, &a)?, a.str("of")?.to_string(), a.bool_or("room", false)?);
            let here = Here::new(ctx).await?;
            let can = tokio::task::spawn_blocking(move || able(&plan, &here, &of, room)).await.map_err(|e| AreaError::internal(e.to_string()))?;
            can.ok_or_else(|| AreaError::not_found("The plan has nothing of that name, or its driver is not here yet."))
        }
        "plans" => {
            let shelf = Shelf::new(ctx)?;
            Ok(json!({ "plans": shelf.all(), "example": example::NAME, "folder": shelf.folder().to_string_lossy() }))
        }
        "open" => {
            let kept = match a.opt_str("name")? { Some(n) => Shelf::new(ctx)?.get(n)?.map(|k| (n.to_string(), k)), None => None };
            let plan = load::plan_of(ctx, &a)?;
            let text = kept.as_ref().map_or_else(|| keep::pretty(&plan), |k| k.1 .0.clone());
            let (mut loaded, mut from) = (Value::Null, false);
            // The example is loaded without being kept.
            let known = kept.as_ref().map(|k| k.0.clone()).or(a.opt_str("name")?.filter(|n| *n == example::NAME).map(str::to_string));
            if let Some(n) = &known {
                let shelf = Shelf::new(ctx)?;
                // Not the plan that was sent, only whether this one is still the same.
                if let Some(mut l) = shelf.beside(keep::LOADED, n) { let sent = l["plan"].take(); l["same"] = json!(sent == plan); if let Some(o) = l.as_object_mut() { o.remove("plan"); } loaded = l }
                from = shelf.beside(keep::FROM, n).is_some();
            }
            Ok(json!({ "name": kept.as_ref().map(|k| &k.0), "changed": kept.as_ref().map(|k| k.1 .1), "plan": plan, "text": text, "loaded": loaded, "from": from }))
        }
        "keep" => {
            let name = a.opt_str("name")?.map(str::to_string);
            // The name is where it goes; what it holds comes with it.
            let plan = load::given(&a)?;
            let name = Shelf::name(&match name { Some(n) if !n.trim().is_empty() => n, _ => writer::or(&plan, "house", "New House") })?;
            let mut plan = plan;
            if let Some(from) = a.opt_str("copy_of")? { named_after(&mut plan, from, &name); }
            let held = hold(ctx, &name, &mut plan).await?;
            let shelf = Shelf::new(ctx)?;
            let was = shelf.put(&name, &keep::pretty(&plan))?;
            // A copy knows what the first one was written from.
            if let Some(c) = a.opt_str("copy_of")? { for w in [keep::FROM, keep::SOURCE] { if let Some(v) = shelf.beside(w, c) { shelf.note(w, &name, &v)? } } }
            // It was deleted, and that is undone: what stood beside it comes back too.
            for w in [keep::LOADED, keep::FROM, keep::SOURCE] { if let Some(v) = a.get("beside").and_then(|b| b.get(w)) { shelf.note(w, &name, v)? } }
            let undo = match was { Some(old) => json!([{ "op": "keep", "args": { "name": name, "plan": old } }]), None => json!([{ "op": "remove", "args": { "name": name } }]) };
            // Cables that nobody touched say from now on where they are plugged in: whoever goes on working with it needs to know.
            let mut v = json!({ "name": name, "undo": undo });
            if held > 0 { (v["cables_held"], v["plan"]) = (json!(held), plan) }
            Ok(v)
        }
        "change" => {
            let name = a.str("name")?;
            let old = load::plan_of(ctx, &Args::new(json!({ "name": name })))?;
            let mut plan = old.clone();
            let none = Value::Null;
            tools::change(&mut plan, a.get("set").unwrap_or(&none), a.get("remove").unwrap_or(&none)).map_err(AreaError::bad_request)?;
            let name = Shelf::name(name)?;
            let held = hold(ctx, &name, &mut plan).await?;
            Shelf::new(ctx)?.put(&name, &keep::pretty(&plan))?;
            let mut v = json!({ "name": name, "undo": [{ "op": "keep", "args": { "name": name, "plan": old } }] });
            if held > 0 { (v["cables_held"], v["cables"]) = (json!(held), plan["cables"].clone()) }
            Ok(v)
        }
        "blueprint_file" => {
            let (dir, from) = (blueprint::folder(ctx)?, c4_area_drivers::workshop::expand_home(a.str("path")?.trim()));
            tokio::task::spawn_blocking(move || blueprint::take(&dir, &from)).await.map_err(|e| AreaError::internal(e.to_string()))?
        }
        "blueprint_picture" => blueprint_picture(ctx, &a).await,
        "rack_fill" => {
            let name = Shelf::name(a.str("name")?)?;
            let (old, shown) = (load::plan_of(ctx, &Args::new(json!({ "name": name })))?, look(ctx, &Args::new(json!({ "name": name }))).await?);
            let (mut plan, gear) = (old.clone(), racks::gear(&shown));
            let there = writer::list(&shown["racks"]);
            let rack = match a.opt_str("rack")? {
                Some(r) => there.iter().position(|x| writer::st(x, "name").eq_ignore_ascii_case(r.trim())).ok_or_else(|| AreaError::not_found(format!("This plan has no rack \"{r}\". It has: {}", there.iter().map(|x| writer::st(x, "name")).collect::<Vec<_>>().join(", "))))?,
                None if there.is_empty() => racks::new(&mut plan, &gear),
                None => 0,
            };
            let (count, left) = racks::settle(&mut plan, &gear, rack);
            if a.bool_or("plates", false)? { let now = racks::of(&plan, &gear); racks::close(&mut plan, &now[rack], rack); }
            let now = racks::of(&plan, &gear);
            Shelf::new(ctx)?.put(&name, &keep::pretty(&plan))?;
            Ok(json!({ "name": name, "put_in": count, "no_place": left, "rack": now[rack], "undo": [{ "op": "keep", "args": { "name": name, "plan": old } }] }))
        }
        "ports_fill" => {
            let name = Shelf::name(a.str("name")?)?;
            let what = match a.opt_str("what")?.map(str::trim).filter(|w| !w.is_empty()) { Some(w) => Some(ports::Kind::of(w).ok_or_else(|| AreaError::bad_request(format!("what is \"network\" or \"power\", not \"{w}\". Leave it out for both.")))?), None => None };
            let me = Args::new(json!({ "name": name }));
            let (old, shown) = (load::plan_of(ctx, &me)?, look(ctx, &me).await?);
            let mut plan = old.clone();
            let f = ports::fill(&mut plan, &serde_json::from_value(shown["ports"].clone())?, what);
            let mut undo = json!([]);
            if !f.plugged.is_empty() {
                hold(ctx, &name, &mut plan).await?;
                Shelf::new(ctx)?.put(&name, &keep::pretty(&plan))?;
                undo = json!([{ "op": "keep", "args": { "name": name, "plan": old } }]);
            }
            Ok(json!({ "name": name, "plugged": f.plugged, "left": f.left, "notes": f.notes, "undo": undo }))
        }
        "papers" => papers(ctx, &a, None).await,
        "papers_save" => {
            let to = a.opt_str("to")?.map(|t| c4_area_drivers::workshop::expand_home(t.trim())).unwrap_or_else(|| dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default().join("Control4").join("Papers"));
            papers(ctx, &a, Some((to, a.bool_or("replace", false)?))).await
        }
        "remove" => {
            let name = a.str("name")?;
            let shelf = Shelf::new(ctx)?;
            // Its proposal, and when it was loaded, come back with it.
            let beside: serde_json::Map<String, Value> = [keep::LOADED, keep::FROM, keep::SOURCE].into_iter().filter_map(|w| Some((w.to_string(), shelf.beside(w, name)?))).collect();
            let was = shelf.remove(name)?;
            Ok(json!({ "removed": name, "undo": [{ "op": "keep", "args": { "name": name, "plan": was, "beside": beside } }] }))
        }
        "rename" => {
            let (from, to, shelf) = (a.str("name")?, Shelf::name(a.str("to")?)?, Shelf::new(ctx)?);
            shelf.rename(from, &to)?;
            // The project gets the name of the house: one that was called like its plan goes along.
            let mut house = false;
            if let (true, Some((text, _))) = (a.bool_or("house", true)?, shelf.get(&to)?) {
                let mut plan = keep::read(&text)?;
                house = named_after(&mut plan, from, &to);
                if house { shelf.put(&to, &keep::pretty(&plan))?; }
            }
            Ok(json!({ "name": to, "house": house, "undo": [{ "op": "rename", "args": { "name": to, "to": from, "house": house } }] }))
        }
        "proposal" => {
            let path = c4_area_drivers::workshop::expand_home(a.str("path")?.trim());
            tokio::task::spawn_blocking(move || paper::read(&path)).await.map_err(|e| AreaError::internal(e.to_string()))?
        }
        "brief" => {
            let joined = a.bool_or("joined", false)?;
            let lib = if !joined && a.bool_or("drivers", true)? { Some(c4_area_drivers::library::get(ctx).await?) } else { None };
            let mut text = a.opt_str("text")?.unwrap_or("").to_string();
            for f in writer::list(a.get("files").unwrap_or(&Value::Null)).iter().filter_map(Value::as_str) { text = format!("{text}\n\n{}", paper::words(c4_area_drivers::workshop::expand_home(f.trim())).await?) }
            Ok(json!({ "text": keep::brief(&text, a.opt_str("name")?.unwrap_or(""), joined, lib.as_deref()) }))
        }
        "ai" => Ok(ai::status(ctx)),
        "ai_draft" => {
            let Some(plan) = ai::draft() else { return Ok(json!({})) };
            let here = Here::new(ctx).await?;
            // Its drivers come at the end, so nothing is wrong with it before that.
            Ok(look::look(&plan, &here, &Written::default(), &[], &tools::found(ctx), &blueprint::folder(ctx)?))
        }
        "ai_start" => ai::start(ctx, &a).await,
        "ai_stop" => Ok(ai::stop()),
        "save" => save(ctx, &a).await,
        "load" => {
            // A load aimed at the virtual Director must never run against a real controller. `target` is matched
            // case-insensitively and ONLY "virtual" or "real" are accepted — an unknown value (a typo, a stray
            // "Virtual") is refused outright, so it can never fall through and be treated as a real load. "virtual"
            // is gated on a local virtual Director; "real" or no target keeps the safeguards below (backup first,
            // confirm, programming-loss) and is never blocked — loading onto a real house is the goal.
            match a.opt_str("target")? {
                None => {}
                Some(t) => match t.trim().to_ascii_lowercase().as_str() {
                    "real" => {}
                    "virtual" => {
                        if !on_virtual(ctx).await {
                            return Err(AreaError::new(409, "not_virtual", "This load is for the virtual Director, but the open session is not a local virtual Director. Refusing, so a virtual test load can never change a real controller."));
                        }
                    }
                    other => return Err(AreaError::new(400, "bad_target", format!("target must be \"virtual\" or \"real\", not \"{other}\"."))),
                },
            }
            let plan = load::plan_of(ctx, &a)?;
            // The programming safety-stop also guards load: a plan that records the house's programming was
            // left on the controller would wipe it on load. Refuse unless the caller accepts that loss.
            if let Some(note) = programming_left_note(&plan) {
                if !a.bool_or("lose_programming", false)? {
                    return Err(AreaError::new(409, "programming_not_in_plan", format!("{note}. Loading this plan would remove that programming from the house. Capture the programming into the plan first, or send lose_programming: true to load without it.")));
                }
            }
            // Before anything else: without this a plan that leaves the place out moves the house to New York time and to 0, 0 on the map.
            let mut whole = plan.clone();
            let filled = place::fill(&mut whole, Some(&house_place(ctx).await?));
            // What only a saved project gets: it was never tried on a running controller, so it does not go there, and that is said.
            let not_loaded = inside::not_loaded(&mut whole, a.bool_or("properties", true)?);
            let w = Box::pin(write_as(ctx, &whole, writer::to_load)).await?;
            if !a.bool_or("confirm", false)? { return Err(AreaError::new(409, "needs_confirm", "This replaces the whole project on the controller: rooms, devices, connections, programming and settings. Send confirm: true.")) }
            ctx.before_change("Download", "a whole project from a plan")?;
            let info = if a.bool_or("keep_information", true)? { Some(c4_area_system::project_info(ctx).await?) } else { None };
            let dir = ctx.data_dir(KEY)?;
            let file = dir.join(file_name(&w));
            load::write_private(&file, &pack(ctx, &w).await?)?;
            let kept = !["plan", "path"].iter().any(|k| a.get(k).is_some_and(|v| !v.is_null()));
            let name = a.opt_str("name")?.filter(|_| kept).map(str::to_string).filter(|n| Shelf::new(ctx).and_then(|s| s.get(n)).is_ok_and(|p| p.is_some()) || n == example::NAME);
            Box::pin(load::start(ctx, a.opt_str("name")?.map_or_else(|| file_name(&w).trim_end_matches(".c4p").to_string(), str::to_string), file, w, name.map(|n| (n, plan)), info, load::Aside { filled, left_out: not_loaded })).await
        }
        "place" => {
            let plan = load::plan_of(ctx, &a)?;
            let house = if ctx.is_connected() { Some(house_place(ctx).await?) } else { None };
            let info = if ctx.is_connected() { load::information(&c4_area_system::project_info(ctx).await?) } else { vec![] };
            let mut whole = plan.clone();
            let filled = place::fill(&mut whole, house.as_ref());
            let set: serde_json::Map<String, Value> = filled.iter().map(|r| (writer::st(r, "key"), r["value"].clone())).collect();
            Ok(json!({ "plan": place::asked(&plan), "house": house.as_ref().map(place::asked), "fill": filled, "set": set, "missing": place::missing(&whole), "information": info }))
        }
        "from_house" => from_house(ctx, &a).await,
        "from_file" => from_file(ctx, &a).await,
        "write_programming" => writeback::write_programming(ctx, &a).await,
        "differences" => {
            let plan = load::plan_of(ctx, &a)?;
            let (rows, holds, _) = match beside(ctx, plan).await? { Ok(x) => x, Err(bad) => return Ok(json!({ "ok": false, "problems": bad, "rows": [] })) };
            Ok(json!({ "ok": true, "problems": [], "rows": rows.iter().map(house::Row::told).collect::<Vec<_>>(), "house": holds }))
        }
        "take" => {
            let name = Shelf::name(a.str("name")?)?;
            let ids: Vec<&str> = writer::list(a.get("rows").unwrap_or(&Value::Null)).iter().filter_map(Value::as_str).collect();
            let items: Vec<String> = writer::list(a.get("items").unwrap_or(&Value::Null)).iter().map(writer::say).collect();
            if ids.is_empty() && items.is_empty() { return Err(AreaError::bad_request("Say which differences: rows is a list of ids from differences.")) }
            let old = load::plan_of(ctx, &Args::new(json!({ "name": name })))?;
            let (rows, ..) = beside(ctx, old.clone()).await?.map_err(|bad| AreaError::bad_request(format!("The plan has to be right first: {}", bad.join("; "))))?;
            let (plan, taken, left) = house::taken(&old, &rows.iter().filter(|r| ids.contains(&r.id.as_str()) || r.house != "Not there" && r.plan == "Not there" && r.item.as_ref().is_some_and(|i| items.contains(i))).collect::<Vec<_>>());
            if !taken.is_empty() { Shelf::new(ctx)?.put(&name, &keep::pretty(&plan))?; }
            let undo = if taken.is_empty() { json!([]) } else { json!([{ "op": "keep", "args": { "name": name, "plan": old } }]) };
            Ok(json!({ "name": name, "taken": taken, "left": left, "undo": undo }))
        }
        "extras_state" => {
            let (name, plan) = (a.str("name")?, load::plan_of(ctx, &a)?);
            let changed = Shelf::new(ctx)?.get(name)?.map(|k| k.1);
            extras::state(ctx, &plan, name, changed).await
        }
        "extras_take" => extras::take(ctx, a.str("name")?).await,
        "load_status" => load::status(ctx).await,
        "compare" => {
            let plan = load::plan_of(ctx, &a)?;
            // As it is loaded, with what the drivers are given afterwards.
            let mut sent = plan.clone();
            inside::not_loaded(&mut sent, true);
            let sent = Box::pin(write_as(ctx, &sent, writer::to_load)).await?;
            let w = write(ctx, &plan).await?;
            let mut v = if load::same_numbers(ctx, &sent.xml).await? {
                let mut v = Box::pin(load::compare(ctx, &sent.xml, &sent.meant)).await?;
                Box::pin(load::compare_given(ctx, &sent, &mut v)).await;
                v
            } else if load::same_numbers(ctx, &w.xml).await? { load::compare(ctx, &w.xml, &w.meant).await? } else {
                let (rows, holds, keys) = beside(ctx, plan.clone()).await?.map_err(|bad| AreaError::bad_request(format!("The plan has to be right first: {}", bad.join("; "))))?;
                let (right, table, extra) = tokio::task::spawn_blocking({ let here = Here::new(ctx).await?; move || { let dr = reader(&here); let p = c4_ctx::c4_core::xml::Element::parse(&w.xml).map(|x| house::House::read(&x, &dr)).map_err(|e| AreaError::internal(e.to_string()))?; Ok::<_, AreaError>(house::counted(&p, &plan, &rows, &keys)) } }).await.map_err(|e| AreaError::internal(e.to_string()))??;
                json!({ "right": right, "by": "name", "note": "This plan was not loaded onto this controller, so everything is compared by its name, as differences does.", "compare": table, "house": holds, "added_by_the_controller": [], "extra": extra })
            };
            if !a.bool_or("all", false)? { if let Some(o) = v.as_object_mut() { o.remove("extra"); } }
            Ok(v)
        }
        "push_extras" => {
            let plan = load::plan_of(ctx, &a)?;
            extras::push_extras(ctx, &plan, a.opt_str("name")?.unwrap_or("")).await
        }
        "pull_extras" => extras::pull_extras(ctx).await,
        "source" => Ok(Shelf::new(ctx)?.beside(keep::FROM, a.str("name")?).unwrap_or(json!({ "files": [], "text": "" }))),
        "source_add" => {
            let name = a.str("name")?;
            let shelf = Shelf::new(ctx)?;
            if shelf.get(name)?.is_none() { return Err(AreaError::not_found(format!("There is no plan called \"{name}\" on this computer."))) }
            let (mut words, mut files) = (vec![a.opt_str("text")?.unwrap_or("").trim().to_string()], vec![]);
            for p in writer::list(a.get("files").unwrap_or(&Value::Null)).iter().filter_map(Value::as_str) {
                let path = c4_area_drivers::workshop::expand_home(p.trim());
                if !path.is_file() { return Err(AreaError::not_found(format!("There is no file {}.", path.display()))) }
                let file = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                words.push(format!("## {file}\n\n{}", paper::words(path).await.ok().filter(|w| !w.trim().is_empty()).unwrap_or_else(|| keep::no_words(&file))));
                files.push(json!(file));
            }
            words.retain(|w| !w.is_empty());
            if words.is_empty() { return Err(AreaError::bad_request("Choose a file, or paste the words of the proposal.")) }
            let v = keep::joined(shelf.beside(keep::FROM, name), &files, &words.join("\n\n"));
            shelf.note(keep::FROM, name, &v)?;
            Ok(v)
        }
        "lost" => {
            let name = a.str("name")?;
            let Some(l) = Shelf::new(ctx)?.beside(keep::LOADED, name) else { return Ok(json!({ "known": false, "names": [] })) };
            let w = write(ctx, &l["plan"]).await?;
            let now = load::compare(ctx, &w.xml, &w.meant).await?;
            let items = load::lost(writer::list(&now["extra"]), writer::list(&l["added"]), &load::plan_of(ctx, &a)?);
            Ok(json!({ "known": true, "names": items.iter().map(|i| &i["name"]).collect::<Vec<_>>(), "items": items }))
        }
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}

/// The project of the house that is connected, as the controller gives it out.
async fn running(ctx: &Ctx) -> AreaResult<c4_ctx::c4_core::xml::Element> {
    let text = ctx.director().await?.export_project(None).await?;
    c4_ctx::c4_core::xml::Element::parse(&text).map_err(|e| AreaError::internal(format!("The project of the controller could not be read: {e}")))
}

/// The driver files the devices, their parts and the rooms of a project name, each once.
fn files_of(x: &c4_ctx::c4_core::xml::Element) -> Vec<String> {
    let mut files: Vec<String> = x.iter("item").filter(|i| matches!(drivers::txt(i, "type"), "6" | "7" | "8")).map(house::file).filter(|f| !f.is_empty()).collect();
    files.sort_unstable_by_key(|f| f.to_lowercase());
    files.dedup_by_key(|f| f.to_lowercase());
    files
}

/// The driver files the house uses and this computer does not have come from the controller. What does not come is said.
async fn fetch(ctx: &Ctx, x: &c4_ctx::c4_core::xml::Element) -> AreaResult<Vec<String>> {
    let files = files_of(x);
    let (_, mut gone) = have(ctx, &files).await?;
    // Asked again until nothing is left: one answer holds what came in 75 seconds.
    while !gone.is_empty() {
        let Ok(v) = c4_area_drivers::dispatch("save_from_controller", json!({ "files": gone }), ctx).await else { break };
        let left: Vec<String> = writer::list(&v["left"]).iter().filter_map(Value::as_str).map(str::to_string).collect();
        if left.is_empty() || left.len() >= gone.len() { break }
        gone = left;
    }
    Ok(have(ctx, &files).await?.1)
}

/// Every difference between a plan and the running house, or what is wrong with the plan.
type Beside = Result<(Vec<house::Row>, Value, Vec<String>), Vec<String>>;
async fn beside(ctx: &Ctx, plan: Value) -> AreaResult<Beside> {
    let x = running(ctx).await?;
    fetch(ctx, &x).await?;
    let here = Here::new(ctx).await?;
    tokio::task::spawn_blocking(move || {
        let dr = reader(&here);
        let w = writer::write(&plan, &dr, &Stamp::new())?;
        let mine = c4_ctx::c4_core::xml::Element::parse(&w.xml).map_err(|e| vec![e.to_string()])?;
        let (p, h) = (house::House::read(&mine, &dr), house::House::read(&x, &dr));
        let holds = json!({ "id": h.id, "name": h.name, "rooms": h.rooms.len(), "devices": h.devs.len(), "scripts": h.scripts.len() });
        Ok((house::differ(&plan, &w, &p, &h, &dr), holds, house::keys_apart(&p, &h)))
    }).await.map_err(|e| AreaError::internal(e.to_string()))
}

/// A plan of the house that is connected, kept under its name.
async fn from_house(ctx: &Ctx, a: &Args) -> AreaResult {
    let x = running(ctx).await?;
    let gone = fetch(ctx, &x).await?;
    let here = Here::new(ctx).await?;
    let (mut plan, mut left, h) = tokio::task::spawn_blocking(move || { let dr = reader(&here); let h = house::House::read(&x, &dr); let (p, l) = house::plan(&h, &dr); (p, l, h) }).await.map_err(|e| AreaError::internal(e.to_string()))?;
    if h.rooms.is_empty() { return Err(AreaError::not_found("This project has no rooms yet, so there is nothing to make a plan of.")) }
    if !gone.is_empty() { left.push(format!("Driver files that are not here and did not come from the controller: {}", gone.join(", "))) }
    // Drawings, racks and labels another plan left there.
    let there = extras::extract(&c4_area_system::project_info(ctx).await?);
    let mut drawings = Value::Null;
    if there.present() {
        extras::put_into(&mut plan, &there);
        if !there.files.is_empty() { drawings = extras::fetch_files(ctx, &there).await }
    }
    // "null" alone says nothing about why there are none.
    let why = if !drawings.is_null() { "" } else if !there.present() { "No plan was put on this system with its floor plans, racks and labels (push_extras, or a load), so it carries no drawings to bring along. Control4's own project has no place for them." }
        else if there.files.is_empty() { if there.blueprints.is_empty() { "The plan that was put on this system had no floor plans, so there are no drawings to bring along." } else { "This system carries the layout of the floor plans, but not the drawings themselves: they were not sent along with the plan, or were too large. Add them on the page Plan from the files they were made of." } }
        else { "The drawings this system carries could not be brought along: the folder for them on this computer cannot be used." };
    plan["notes"] = json!(left);
    let shelf = Shelf::new(ctx)?;
    let wish = Shelf::name(&a.opt_str("name")?.map(str::to_string).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| if h.name.trim().is_empty() { "My House".into() } else { h.name.clone() }))?;
    // A plan that is there already is never written over by this.
    let mut name = wish.clone();
    let mut n = 1;
    while shelf.get(&name)?.is_some() || name == example::NAME { n += 1; name = format!("{wish} {n}") }
    shelf.put(&name, &keep::pretty(&plan))?;
    let at = chrono::Local::now();
    shelf.note(keep::LOADED, &name, &json!({ "at": at.timestamp_millis(), "when": at.format("%b %-d, %H:%M").to_string(), "project": h.name, "controller": ctx.status()["director"]["uuid"], "plan": plan, "right": true, "made": true, "scripts": h.scripts.len(), "added": [] }))?;
    Ok(json!({ "name": name, "left": left, "drawings": drawings, "drawings_note": why, "holds": { "rooms": h.rooms.len(), "devices": h.devs.len(), "scenes": h.scenes.len(), "scripts": h.scripts.len() }, "undo": [{ "op": "remove", "args": { "name": name } }] }))
}

/// Make a plan from a saved `.c4p` on this computer, the from_house way but with no controller: the
/// file (a zip) is read, its project and driver files unpacked into a throw-away folder, the plan is
/// made and kept under the project's name. Nothing is sent anywhere and the `.c4p` is only read.
async fn from_file(ctx: &Ctx, a: &Args) -> AreaResult {
    let path = PathBuf::from(a.str("path")?);
    // Where it lies, also when somebody gave it from the folder they were in.
    let source_path = std::path::absolute(&path).unwrap_or_else(|_| path.clone()).to_string_lossy().to_string();
    // What the file does not hold may lie on this computer.
    let here = Here::new(ctx).await?;
    let (plan, left, project, rooms, devices, scenes, scripts) = tokio::task::spawn_blocking(move || -> Result<(Value, Vec<String>, String, usize, usize, usize, usize), String> {
        let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
        let xml = extract_c4p(&path, tmp.path())?;
        let x = c4_ctx::c4_core::xml::Element::parse(&xml).map_err(|e| format!("The project in this file could not be read: {e}"))?;
        let dir = tmp.path().to_path_buf();
        let dr = Drivers::new(|f| Some(dir.join(f)).filter(|p| p.is_file()).or_else(|| here.file(f).map(|e| PathBuf::from(&e.latest.path))));
        let h = house::House::read(&x, &dr);
        let (mut p, mut l) = house::plan(&h, &dr);
        let gone: Vec<String> = files_of(&x).into_iter().filter(|f| !f.eq_ignore_ascii_case("roomdevice.c4i") && !dr.has(f)).collect();
        if !gone.is_empty() { l.push(format!("Driver files that are not in this saved project and not on this computer: {}. Without them the connections, the parts and the buttons of those devices could not all be read", gone.join(", "))) }
        p["notes"] = json!(l);
        if p.get("programming names").is_some() { p[writeback::PROJECT] = json!(writeback::mark(&xml)) }
        Ok((p, l, h.name.clone(), h.rooms.len(), h.devs.len(), h.scenes.len(), h.scripts.len()))
    })
    .await
    .map_err(|e| AreaError::internal(e.to_string()))?
    .map_err(AreaError::bad_request)?;
    if rooms == 0 {
        return Err(AreaError::not_found("This project has no rooms, so there is nothing to make a plan of."));
    }
    // Kept like from_house, so look, check, compare and save all work by name; a plan that is there is never written over.
    let shelf = Shelf::new(ctx)?;
    let wish = Shelf::name(&a.opt_str("name")?.map(str::to_string).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| if project.trim().is_empty() { "My House".into() } else { project.clone() }))?;
    let mut name = wish.clone();
    let mut n = 1;
    while shelf.get(&name)?.is_some() || name == example::NAME {
        n += 1;
        name = format!("{wish} {n}");
    }
    shelf.put(&name, &keep::pretty(&plan))?;
    // Where the programming was read from, so that write_programming can compare the driver files without being told again.
    // Beside the plan, never in it: a plan is saved, sent and shared, and a path of this computer is nobody's business.
    if plan.get("programming names").is_some() { shelf.note(keep::SOURCE, &name, &json!({ "path": source_path }))? }
    let at = chrono::Local::now();
    shelf.note(keep::LOADED, &name, &json!({ "at": at.timestamp_millis(), "when": at.format("%b %-d, %H:%M").to_string(), "project": project, "from_file": true, "plan": plan, "right": true, "made": true, "scripts": scripts, "added": [] }))?;
    Ok(json!({ "name": name, "left": left, "holds": { "rooms": rooms, "devices": devices, "scenes": scenes, "scripts": scripts }, "plan": plan, "undo": [{ "op": "remove", "args": { "name": name } }] }))
}

/// Read `project.xml` from a saved `.c4p` (a zip), and unpack its driver files (`.c4z`, `.c4i`) into
/// `out_dir`. Each entry name is put through the same `safe_member` sanitizer `backup_open` uses: it is
/// reduced to a single plain component and the characters Windows reads as a path — above all the `:`
/// in `C:x.c4i`, a drive-relative path that would otherwise drop `out_dir` — are encoded, so nothing
/// the archive names can be written outside `out_dir`. Member and total sizes are capped. Returns the
/// project text, or an error in plain words.
pub(crate) fn extract_c4p(path: &std::path::Path, out_dir: &std::path::Path) -> Result<String, String> {
    const MAX_MEMBER: u64 = 200 * 1024 * 1024;
    const MAX_TOTAL: u64 = 1024 * 1024 * 1024;
    let file = std::fs::File::open(path).map_err(|e| format!("This file could not be opened: {e}"))?;
    let mut z = zip::ZipArchive::new(file).map_err(|_| "This is not a saved project (.c4p).".to_string())?;
    let mut project: Option<String> = None;
    let mut total: u64 = 0;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        // The archive sets the name, and a name in a file is never trusted. `safe_member` reduces it to a
        // single component and encodes the characters Windows reads as a path — above all the `:` in
        // `C:x.c4i`, which is a drive-relative path — exactly as `backup_open` does, so nothing the
        // archive names can be written outside `out_dir`.
        let name = match f.name().ok() {
            Some(n) => n.into_owned(),
            None => continue,
        };
        let safe = match c4_area_tools::backup::safe_member(&name) {
            Some(s) => s,
            None => continue,
        };
        let low = safe.to_lowercase();
        let want_project = low == "project.xml" && project.is_none();
        let want_driver = low.ends_with(".c4z") || low.ends_with(".c4i");
        if !want_project && !want_driver {
            continue;
        }
        let mut data = Vec::new();
        std::io::copy(&mut std::io::Read::take(&mut f, MAX_MEMBER + 1), &mut data).map_err(|e| e.to_string())?;
        total += data.len() as u64;
        if data.len() as u64 > MAX_MEMBER || total > MAX_TOTAL {
            return Err("This file unpacks to more than is reasonable.".into());
        }
        if want_project {
            project = Some(String::from_utf8_lossy(&data).into_owned());
        } else {
            // A driver file, so the house's drivers can be read. Belt and suspenders: the safe name is a
            // single component, so the target sits directly in out_dir — never write if it somehow does not.
            let target = out_dir.join(&safe);
            if target.parent() == Some(out_dir) {
                let _ = std::fs::write(&target, &data);
            }
        }
    }
    project.ok_or_else(|| "There is no project in this file.".to_string())
}

/// A house that is called like its plan is called like the new one from now on.
fn named_after(plan: &mut Value, from: &str, to: &str) -> bool {
    let yes = from != to && writer::st(plan, "house").trim() == from.trim();
    if yes { plan["house"] = json!(to) }
    yes
}

/// Where the house on the controller is, in the words of a plan.
async fn house_place(ctx: &Ctx) -> AreaResult { Ok(place::of_project(&c4_area_system::dispatch("project", json!({}), ctx).await?)) }

/// The driver files a plan names. What is not on this computer is fetched when it can be.
fn named(plan: &Value) -> Vec<String> {
    let more = writer::list(&plan["devices"]).iter().flat_map(|d| writer::list(&d["more parts"]));
    let mut v: Vec<String> = ["devices", "agents"].iter().flat_map(|k| plan[k].as_array().into_iter().flatten()).chain(more).filter_map(|d| d["driver"].as_str()).filter(|f| !f.eq_ignore_ascii_case(writer::NONE)).map(str::to_string).collect();
    v.sort_unstable();
    v.dedup();
    v
}

async fn have(ctx: &Ctx, files: &[String]) -> AreaResult<(Here, Vec<String>)> {
    let here = Here::new(ctx).await?;
    let gone: Vec<String> = files.iter().filter(|f| here.file(f).is_none()).cloned().collect();
    Ok((here, gone))
}

/// Before this plan takes the place of the one that is kept under the name: the cables that nobody touched keep their ends, see [`steady`].
pub(crate) async fn hold(ctx: &Ctx, name: &str, plan: &mut Value) -> AreaResult<usize> {
    // Also the made-up house, which is kept nowhere before it is changed.
    let Ok(old) = load::plan_of(ctx, &Args::new(json!({ "name": name }))) else { return Ok(0) };
    if !steady::may_move(&old, plan) { return Ok(0) }
    let (here, mut new) = (Here::new(ctx).await?, plan.clone());
    let (n, new) = tokio::task::spawn_blocking(move || (steady::steady(&old, &mut new, &reader(&here), &Stamp::new()), new)).await.map_err(|e| AreaError::internal(e.to_string()))?;
    *plan = new;
    Ok(n)
}

fn reader(here: &Here) -> Drivers<'_> { Drivers::new(move |f| here.file(f).map(|e| PathBuf::from(&e.latest.path))) }

/// Into a file ([`writer::write`]) or onto a controller ([`writer::to_load`]).
type How = fn(&Value, &Drivers, &Stamp) -> Result<Written, Vec<String>>;
/// Writes the project, off the program's own thread: it reads many driver files.
async fn make(here: Here, plan: Value, how: How) -> AreaResult<Result<Written, Vec<String>>> {
    tokio::task::spawn_blocking(move || how(&plan, &reader(&here), &Stamp::new())).await.map_err(|e| AreaError::internal(e.to_string()))
}

/// The plan's notes that its house's programming — scripts (`Programming:`) and agents such as
/// timers, announcements, macros and email/phone messages (`Agents:`) — stayed on the controller,
/// joined, if any. plan/check and plan/load both key the safety-stop on this, so neither silently
/// wipes a house's programming, whether or not that house has scripts.
/// True when the open session is a LOCAL virtual Director (Control4's Director in emulate mode on this computer):
/// connected, to a local address, and GetDirectorInfo reports the virtual name. A load aimed at the virtual Director is
/// gated on this, so a virtual test load can never reach a real controller.
async fn on_virtual(ctx: &Ctx) -> bool {
    if !ctx.is_connected() {
        return false;
    }
    let local = ctx.target().is_some_and(|t| {
        let h = t.host.trim().to_ascii_lowercase();
        let h = h.strip_prefix('[').and_then(|x| x.strip_suffix(']')).unwrap_or(&h);
        h == "127.0.0.1" || h == "localhost" || h == "::1" || h.starts_with("127.")
    });
    if !local {
        return false;
    }
    match ctx.call("GetDirectorInfo", &[]).await {
        Ok(r) => c4_area_tools::update::is_virtual(&c4_ctx::c4_core::decode::director_info(&r.root).name, ""),
        Err(_) => false,
    }
}

fn programming_left_note(plan: &Value) -> Option<String> {
    let found: Vec<&str> = plan["notes"].as_array().into_iter().flatten().filter_map(|n| n.as_str())
        .filter(|n| n.starts_with(house::PROGRAMMING_LEFT) || n.starts_with(house::AGENTS_LEFT))
        .collect();
    (!found.is_empty()).then(|| found.join("; "))
}

async fn check(ctx: &Ctx, a: &Args) -> AreaResult {
    let plan = load::plan_of(ctx, a)?;
    // A plan made from a live house that had programming records, in its notes, that the programming
    // stayed on the controller. Such a plan must not check as ok: loading it would wipe that programming.
    let programming_left = programming_left_note(&plan);
    let (here, gone) = have(ctx, &named(&plan)).await?;
    let online = if gone.is_empty() { Value::Null } else { c4_area_drivers::dispatch("check_online", json!({ "files": gone }), ctx).await.unwrap_or(Value::Null) };
    // Also of a plan that is not right yet: the cables in the ports are read all the same.
    let (w, problems) = tokio::task::spawn_blocking(move || writer::draft(&plan, &reader(&here), &Stamp::new())).await.map_err(|e| AreaError::internal(e.to_string()))?;
    let in_the_ports = w.ports.sentences();
    Ok(match problems.is_empty() {
        true => {
            // The plan builds cleanly, but a plan missing the house's programming is not ok to load back.
            let problems = programming_left.as_ref().map(|n| vec![format!("{n}. Loading this plan onto that house would remove its programming. Capture the programming into the plan first, or load it only onto a house that has none.")]).unwrap_or_default();
            json!({ "ok": problems.is_empty(), "problems": problems, "programming_not_in_plan": programming_left, "in_the_racks": in_the_racks(ctx, a).await?, "in_the_ports": in_the_ports, "without_a_driver": w.waiting, "guessed": w.guessed, "not_known": w.unknown, "left_to_do_in_the_house": w.left(), "holds": holds(&w), "drivers": w.drivers })
        }
        false => {
            // Control4's own files: said once, with the way to get them.
            let own = look::own_files(&problems);
            let how = if own.is_empty() { Value::Null } else { json!("Every controller has them: connect to one and call drivers/save_from_controller with these files. A computer with Composer Pro has them too.") };
            json!({ "ok": false, "problems": problems, "not_known": w.unknown, "programming_not_in_plan": programming_left, "in_the_ports": in_the_ports, "drivers_not_here": gone, "online": online, "control4_files_not_here": own, "how_to_get_them": how })
        }
    })
}

/// What stands in the way of something else in a rack. That is no mistake for the project, but one for the installers.
async fn in_the_racks(ctx: &Ctx, a: &Args) -> AreaResult<Vec<String>> {
    if writer::list(&load::plan_of(ctx, a)?["racks"]).is_empty() { return Ok(vec![]) }
    let shown = look(ctx, a).await?;
    Ok(writer::list(&shown["racks"]).iter().flat_map(|r| writer::list(&r["gear"]).iter().filter(|g| g["clash"] != "" || g["gone"] == true).map(move |g| format!("{}, space {}, {}: {}", writer::st(r, "name"), g["at"], writer::st(g, "name"), if g["gone"] == true { "the plan has no such device".into() } else { writer::st(g, "clash") }))).collect())
}

/// Also for a plan that is not right yet: what could be read of it, and what is wrong where.
async fn look(ctx: &Ctx, a: &Args) -> AreaResult {
    let plan = load::plan_of(ctx, a)?;
    let (here, drawings) = (Here::new(ctx).await?, blueprint::folder(ctx)?);
    tokio::task::spawn_blocking(move || shown(&plan, &here, &drawings)).await.map_err(|e| AreaError::internal(e.to_string()))
}

/// What `look` answers for a plan, with these drivers: everything that could be read of it, and what is wrong where.
pub fn shown(plan: &Value, here: &Here, drawings: &std::path::Path) -> Value {
    let (w, bad) = writer::draft(plan, &reader(here), &Stamp::new());
    look::look(plan, here, &w, &bad, &Value::Null, drawings)
}

/// What `can` answers, with these drivers.
pub fn able(plan: &Value, here: &Here, of: &str, room: bool) -> Option<Value> {
    writer::can(plan, &reader(here), &Stamp::new(), of, room).map(|c| json!({ "events": c.events, "commands": c.commands, "needs": c.needs, "fields": c.fields, "conditions": c.conditions }))
}

/// The papers of a plan as a PDF, in our own folder or where somebody wants them.
async fn papers(ctx: &Ctx, a: &Args, to: Option<(PathBuf, bool)>) -> AreaResult {
    let mut plan = load::plan_of(ctx, a)?;
    let (country, mut shown) = (writer::st(&plan, "country"), look(ctx, a).await?);
    // Whose house it is and how to get there. It is said by who asks for the papers, and kept nowhere.
    for k in ["customer", "address", "phone"] { if let Some(v) = a.opt_str(k)?.map(str::trim).filter(|v| !v.is_empty()) { shown["for"][k] = json!(v) } }
    let numbers = papers::Numbers::of(&shown);
    // From now on every device keeps its number. Only a plan that is kept here can remember it.
    let kept = match a.opt_str("name")? { Some(n) if a.get("plan").is_none_or(Value::is_null) && a.get("path").is_none_or(Value::is_null) => Shelf::new(ctx)?.get(n)?.map(|_| n.to_string()), _ => None };
    let given = numbers.keep(&mut plan);
    if let (Some(n), true) = (&kept, given > 0) { Shelf::new(ctx)?.put(&Shelf::name(n)?, &keep::pretty(&plan))?; }
    let house = Shelf::name(&a.opt_str("name")?.map_or_else(|| writer::or(&shown, "house", "House"), str::to_string)).unwrap_or_else(|_| "House".into());
    let own = ctx.data_dir(KEY)?.join("papers");
    // For whom: the people who put it in, or the people who live in it.
    let wish = match a.opt_str("for")?.unwrap_or("installers") {
        "client" => {
            let known = || guide::PARTS.iter().map(|p| p.0.to_string());
            let parts: Vec<String> = match a.get("parts").filter(|p| !p.is_null()) { Some(p) => writer::list(p).iter().map(writer::say).collect(), None => known().filter(|p| p != "alone").collect() };
            if let Some(p) = parts.iter().find(|p| !known().any(|k| k == **p)) { return Err(AreaError::bad_request(format!("There is no part \"{p}\". It can have {}", known().collect::<Vec<_>>().join(", ")))) }
            Some(guide::Wish { parts, from: a.opt_str("from")?.unwrap_or("").to_string() })
        }
        "installers" => None,
        other => return Err(AreaError::bad_request(format!("Papers are for \"installers\" or for \"client\", not for \"{other}\""))),
    };
    let kind = if wish.is_some() { "Home Guide" } else { "Papers" };
    tokio::task::spawn_blocking(move || {
        let day = papers::today(&country);
        let has: Vec<Value> = if wish.is_some() { let there = guide::parts(&shown); guide::PARTS.iter().map(|p| json!({ "part": p.0, "title": p.1, "about": p.2, "there": there.contains(&p.0) })).collect() } else { vec![] };
        let guide::Made { pdf, pages, notes } = match &wish { Some(w) => guide::draw(&shown, &country, &day, &numbers, w), None => { let (pdf, pages) = papers::draw(&shown, &country, &day, &numbers); guide::Made { pdf, pages, notes: vec![] } } };
        let file = match to {
            Some((p, replace)) => {
                // A folder that is not there yet is meant as one too, unless the name ends like a file.
                let p = if p.is_dir() || p.extension().is_none_or(|e| !e.eq_ignore_ascii_case("pdf")) { p.join(format!("{house} - {kind}.pdf")) } else { p };
                if p.exists() && !replace { return Err(AreaError::conflict(format!("There is already a file {}. Send replace: true to write over it.", p.display()))) }
                p
            }
            // Its name says what is in it, so a reader that shows it knows when there is something new.
            None => {
                let mark: String = <sha2::Sha256 as sha2::Digest>::digest(&pdf).iter().take(4).map(|b| format!("{b:02x}")).collect();
                let file = own.join(format!("{house} - {kind} {mark}.pdf"));
                // The newest ones stay: somebody who puts a part back in gets the guide that was made before.
                let mut old: Vec<_> = std::fs::read_dir(&own).into_iter().flatten().flatten().filter(|e| { let n = e.file_name().to_string_lossy().to_string(); n.starts_with(&format!("{house} - {kind} ")) && n.ends_with(".pdf") && e.path() != file })
                    .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
                old.sort();
                for (_, p) in old.iter().rev().skip(11) { let _ = std::fs::remove_file(p); }
                file
            }
        };
        load::write_private(&file, &pdf)?;
        Ok(json!({ "file": file.to_string_lossy(), "pages": pages.iter().map(|(t, n)| json!({ "title": t, "page": n })).collect::<Vec<_>>(), "numbered": if kept.is_some() { given } else { 0 }, "notes": notes, "parts": has, "size": pdf.len() }))
    }).await.map_err(|e| AreaError::internal(e.to_string()))?
}

/// A blueprint as a picture file, for an AI that can look at one.
async fn blueprint_picture(ctx: &Ctx, a: &Args) -> AreaResult {
    let dir = blueprint::folder(ctx)?;
    let of = a.opt_str("path")?.map(|p| c4_area_drivers::workshop::expand_home(p.trim()));
    let (told, name) = match &of {
        Some(p) => (json!({ "path": p.to_string_lossy(), "page": a.i64_or("page", 1)?, "turn": 0, "pins": [] }), p.file_stem().unwrap_or_default().to_string_lossy().to_string()),
        None => {
            let plan = load::plan_of(ctx, a)?;
            let names = look::Names::new(&plan);
            let all = blueprint::told(&plan, &dir, |d| names.full(d, "").map(str::to_string));
            let want = a.opt_str("blueprint")?.unwrap_or("").trim().to_string();
            let has = || all.iter().map(|b| writer::st(b, "name")).collect::<Vec<_>>().join(", ");
            let b = all.iter().find(|b| want.is_empty() || writer::st(b, "name").eq_ignore_ascii_case(&want)).ok_or_else(|| AreaError::not_found(if all.is_empty() { "This plan has no blueprint.".into() } else { format!("There is no blueprint \"{want}\". It has: {}", has()) }))?;
            (b.clone(), writer::st(b, "name"))
        }
    };
    let part = match a.get("part").filter(|p| !p.is_null()) { Some(p) => blueprint::area(p).ok_or_else(|| AreaError::bad_request("part is [left, top, right, bottom], all from 0 to 1."))?, None => blueprint::ALL };
    let (grid, marks) = (a.bool_or("grid", true)?, a.bool_or("marks", true)?);
    let to = dir.join("shown").join(format!("{}.png", Shelf::name(&name).unwrap_or_else(|_| "Blueprint".into())));
    tokio::task::spawn_blocking(move || {
        let bad = |e: String| AreaError::bad_request(format!("The drawing of {name}: {e}"));
        let bytes = std::fs::read(writer::st(&told, "path")).map_err(|_| bad("its file is not on this computer".into()))?;
        let all = c4_area_docs::sheet::Sheets::load(bytes).map_err(bad)?.turned(told["turn"].as_i64().unwrap_or(0));
        let (spots, names) = blueprint::numbered(&told);
        let page = told["page"].as_u64().unwrap_or(1).max(1) as usize;
        let p = blueprint::picture(&all, page - 1, &blueprint::Want { part, grid, marks: if marks { spots } else { vec![] } }).ok_or_else(|| bad(format!("page {page} cannot be drawn; it has {} pages", all.sizes().len())))?;
        let (wide, high) = (p.wide, p.high);
        load::write_private(&to, &p.png().ok_or_else(|| bad("no picture could be made".into()))?)?;
        Ok(json!({ "file": to.to_string_lossy(), "wide": wide, "high": high, "marks": if marks { names } else { vec![] } }))
    }).await.map_err(|e| AreaError::internal(e.to_string()))?
}

/// `settings`: the ones that are set after loading, and the ones inside the drivers that the project carries.
pub(crate) fn holds(w: &Written) -> Value { json!({ "items": w.items, "connections": w.connections, "variables": w.variables, "scripts": w.scripts, "settings": w.settings.len() + w.properties }) }

/// The written project, or the list of what is wrong.
async fn write(ctx: &Ctx, plan: &Value) -> AreaResult<Written> { write_as(ctx, plan, writer::write).await }
async fn write_as(ctx: &Ctx, plan: &Value, how: How) -> AreaResult<Written> {
    let (mut here, gone) = have(ctx, &named(plan)).await?;
    for f in &gone { let _ = c4_area_drivers::online::fetch(ctx, f, None).await; }
    if !gone.is_empty() { here = Here::new(ctx).await?; }
    make(here, plan.clone(), how).await?.map_err(|p| AreaError::new(422, "plan", format!("The plan cannot be used yet: {}", p.join("; "))).with_detail(json!({ "problems": p })))
}

async fn pack(ctx: &Ctx, w: &Written) -> AreaResult<Vec<u8>> {
    let (here, xml, names) = (Here::new(ctx).await?, w.xml.clone(), w.drivers.clone());
    let bytes = tokio::task::spawn_blocking(move || {
        let dr = reader(&here);
        let mut files = vec![];
        for f in names { if let Some(p) = dr.path(&f) { files.push((f, std::fs::read(p)?)) } }
        load::c4p(&xml, &files)
    });
    Ok(bytes.await.map_err(|e| AreaError::internal(e.to_string()))??)
}

fn file_name(w: &Written) -> String {
    let house = c4_ctx::c4_core::xml::Element::parse(&w.xml).ok().and_then(|e| e.find_text("systemitems/item/name").map(str::to_string)).unwrap_or_default();
    let name: String = house.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect();
    format!("{}.c4p", if name.trim().is_empty() { "New Project" } else { name.trim() })
}

/// The file as it lies there now, read like any other project: what of the plan's properties, parts, announcements and button screens is in it, by name.
async fn read_back(ctx: &Ctx, file: &std::path::Path, plan: &Value) -> AreaResult<(std::collections::BTreeMap<&'static str, usize>, Vec<String>)> {
    let (here, file, plan) = (Here::new(ctx).await?, file.to_path_buf(), plan.clone());
    tokio::task::spawn_blocking(move || {
        let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
        let x = c4_ctx::c4_core::xml::Element::parse(&extract_c4p(&file, tmp.path())?).map_err(|e| e.to_string())?;
        let dr = reader(&here);
        Ok::<_, String>(inside::landed(&plan, &house::House::read(&x, &dr), &dr))
    }).await.map_err(|e| AreaError::internal(e.to_string()))?.map_err(|e| AreaError::internal(format!("The project was written, but could not be read back: {e}")))
}

async fn save(ctx: &Ctx, a: &Args) -> AreaResult {
    let plan = load::plan_of(ctx, a)?;
    let w = write(ctx, &plan).await?;
    let to = match a.opt_str("to")?.map(|t| c4_area_drivers::workshop::expand_home(t.trim())) {
        Some(p) if p.is_dir() => p.join(file_name(&w)),
        Some(p) => p,
        None => dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default().join("Control4").join("Projects").join(file_name(&w)),
    };
    if to.exists() && !a.bool_or("replace", false)? { return Err(AreaError::conflict(format!("There is already a file {}. Send replace: true to write over it.", to.display()))) }
    load::write_private(&to, &pack(ctx, &w).await?)?;
    let (there, gone) = read_back(ctx, &to, &plan).await?;
    let mut answer = json!({ "file": to.to_string_lossy(), "holds": holds(&w), "guessed": w.guessed, "not_known": w.unknown, "left_to_do_in_the_house": w.left(), "settings_after_loading": w.settings.iter().map(|s| json!({ "device": s.device, "setting": s.name, "value": s.value })).collect::<Vec<_>>() });
    answer["read_back"] = json!(there);
    if !gone.is_empty() { answer["not_in_file"] = json!(gone); }
    // The .c4p does not hold the house's programming (it is in the plan only for reading): say so plainly.
    if let Some(note) = tools::programming_note(&plan) { answer["programming_not_in_file"] = note.into(); }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The safety-stop that keeps a load from silently wiping a house's programming must fire for a
    // house whose programming is timers/announcements (an "Agents:" note) and NOT only scripts.
    #[test]
    fn programming_left_note_covers_agents_not_only_scripts() {
        let scripts_only = json!({ "notes": ["Programming: 3 scripts are on the controller (Wake Up). It is not in this plan"] });
        let agents_only = json!({ "notes": ["Agents: 2 timers, 1 announcement on the controller are not in this plan"] });
        let both = json!({ "notes": [
            "Programming: 1 script is on the controller (Goodnight). It is not in this plan",
            "Agents: 1 announcement on the controller are not in this plan",
        ] });
        let neither = json!({ "notes": ["The settings inside the drivers (Properties) stay on the controller. They are not in this plan"] });
        let no_notes = json!({});

        assert!(programming_left_note(&scripts_only).is_some(), "scripts must arm the stop");
        assert!(programming_left_note(&agents_only).is_some(), "timers/announcements must arm the stop too");
        let both = programming_left_note(&both).expect("both must arm the stop");
        assert!(both.contains("Programming:") && both.contains("Agents:"), "both notes are reported: {both}");
        assert!(programming_left_note(&neither).is_none(), "a driver-Properties note alone does not arm the stop");
        assert!(programming_left_note(&no_notes).is_none(), "no notes, no stop");
    }
}
