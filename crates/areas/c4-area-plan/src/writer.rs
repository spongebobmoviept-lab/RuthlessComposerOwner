//! From a plan (JSON, written by a person or an AI) to a whole project file.
//!
//! Nothing is clicked and nothing is asked of a controller. Everything wrong with a plan is found here, in plain
//! words, before anything is written anywhere. `PLAN-FORMAT.md` explains every word a plan can use.

use crate::{drivers::{stem, txt, Drivers, End}, inside, ports::{self, Board}};
use c4_area_programming::planned::{Made, Miss, Planned};
use c4_core::{decode::Variable, payload::{self, ScheduleEntry}, xml::Element};
use serde_json::{json, Value};
use std::{collections::{BTreeMap, HashMap, HashSet}, rc::Rc};

pub(crate) mod agents;

const SYSTEM: &str = "100000";
const VARIABLES: &str = "100001";
const SCHEDULER: &str = "100100";
const DIGITAL_AUDIO: &str = "100002";
pub const LIGHTING: &str = "control4_agent_adv_lighting.c4i";

/// What every project has from the start. A number is fixed; 0 is given out.
const AGENTS: [(&str, &str, u64); 16] = [
    ("Scheduler", "control4_agent_scheduler.c4i", 100100),
    ("Email Notification", "control4_agent_emailnotification.c4i", 100113),
    ("System Diagnostics", "control4_agent_diagnostics.c4i", 100115),
    ("Update Manager", "control4_agent_updatemanager.c4i", 100116),
    ("Remote Access", "control4_agent_remoteaccess.c4i", 100117),
    ("Z-Wave", "control4_agent_zwave.c4i", 100123),
    ("Driver Update", "control4_agent_driverupdate.c4i", 100124),
    ("Backup", "control4_agent_backup.c4i", 0),
    ("Advanced Lighting", LIGHTING, 0),
    ("Z-Wave Scenes", "control4_agent_zwave_scenes.c4i", 0),
    ("History", "control4_agent_history.c4i", 0),
    ("Identity", "control4_agent_identity.c4i", 0),
    ("UI Configuration", "control4_agent_uiconfiguration.c4i", 0),
    ("Push Notification", "control4_agent_notification.c4i", 0),
    ("Media Sessions", "control4_agent_media_sessions.c4i", 0),
    ("Navigation", "control4_agent_navigation.c4i", 0),
];

/// An agent that is in every project, so a plan need not speak of it.
pub(crate) fn every_project(file: &str) -> bool { AGENTS.iter().any(|a| a.1.eq_ignore_ascii_case(file)) }
/// What a part of a device is called when the plan does not say: the only one like the device, several as their driver calls them.
pub(crate) fn part_name(device: &str, part: &crate::drivers::Part, all: usize) -> String {
    if all == 1 { device.into() } else { part.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| device.into()) }
}

/// What a room can use, with the room's own connection numbers.
pub(crate) const ROOM: [(&str, &[(&str, i64)]); 6] = [
    ("watch", &[("VIDEO_SELECTION", 1)]),
    ("watch sound", &[("AUDIO_SELECTION", 3), ("AUDIO_VOLUME", 4)]),
    ("listen", &[("AUDIO_SELECTION", 2), ("AUDIO_VOLUME", 5)]),
    ("temperature", &[("TEMPERATURE", 12), ("TEMPERATURE_CONTROL", 13)]),
    ("security", &[("SECURITY_SYSTEM", 14)]),
    ("screen", &[("ONSCREEN_SELECTION", 6)]),
];

/// One thing a room uses: the word of the plan, and what Composer calls it on the page Connections.
pub struct Point { pub word: &'static str, pub name: &'static str, /** What it is for. */ pub about: &'static str, /** The other end-points that come along. */ pub also: &'static str }
/// The names of [`ROOM`], as the driver of a room has them.
pub const POINTS: [Point; 6] = [
    Point { word: "watch", name: "Video End-Point", about: "what the room watches", also: "" },
    Point { word: "watch sound", name: "Video's Audio End-Point 1", about: "where the sound of the picture comes out", also: "Video Volume 1" },
    Point { word: "listen", name: "Audio End-Point 1", about: "where the room's music comes out", also: "Audio Volume 1" },
    Point { word: "temperature", name: "Temperature", about: "the thermostat of the room", also: "Temperature Control" },
    Point { word: "security", name: "Security System", about: "the alarm of the room", also: "" },
    Point { word: "screen", name: "On-Screen Device", about: "what draws the menus on the TV", also: "" },
];

pub(crate) const KEY_IS: [&str; 5] = ["released", "pressed", "tapped", "tapped twice", "tapped three times"];
const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

/// Things that would be different every time, so that a test can hold them still.
pub struct Stamp {
    pub now: String,
    pub project: String,
    pub places: String,
}

impl Stamp {
    pub fn new() -> Stamp {
        let id = || uuid::Uuid::new_v4().to_string();
        Stamp { now: chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(), project: id(), places: id() }
    }
}

/// A setting that is given to a driver after the project is there: item, its name, what, value.
#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    pub item: i64,
    pub device: String,
    pub name: String,
    pub value: String,
}

/// A property of a driver that a load gives once the project is there: the item, what the plan calls it, what it is called on the
/// controller, its driver file, the property and its value.
#[derive(Debug, Clone, PartialEq)]
pub struct Given { pub item: i64, pub device: String, pub called: String, pub file: String, pub name: String, pub value: String }

#[derive(Debug, Default)]
pub struct Written {
    pub xml: String,
    pub items: usize,
    pub connections: usize,
    pub variables: usize,
    pub scripts: usize,
    /// What the plan left open and was filled in, in plain words.
    pub guessed: Vec<String>,
    /// Fields of its entries that nobody knows, see [`crate::fields`].
    pub unknown: Vec<String>,
    /// What nobody says about where the house is, see [`crate::place`].
    pub placeless: Vec<String>,
    pub settings: Vec<Setting>,
    /// How many settings inside the drivers ("properties") the project carries.
    pub properties: usize,
    /// Only for a load, see [`to_load`]: the properties that are given one by one, and those that are not, with the reason (device, property, why).
    pub given: Vec<Given>,
    pub not_given: Vec<(String, String, String)>,
    /// What the controller itself should call the giving side of each connection.
    pub meant: BTreeMap<(String, i64), String>,
    /// Every driver file the project uses, except the agents a controller has built in.
    pub drivers: Vec<String>,
    /// The cables, and what the rooms use, by name.
    pub joined: Vec<Joined>,
    /// What a person still does once the project is on the controller, and with what.
    pub todo: Vec<Todo>,
    /// Devices without a driver ("Den/Sonos Arc"). They are not in the project, nor is anything that is about them.
    pub waiting: Vec<String>,
    /// The modules in the rack that lights hang on.
    pub modules: Vec<Module>,
    /// What can be dimmed, by its driver.
    pub dims: Vec<String>,
    /// Where a line can begin or stop, device by device and room by room.
    pub plugs: Vec<Plugs>,
    /// The ports and outlets, with the network and power cables in them.
    pub ports: Board,
}

impl Written {
    /// [`Written::todo`] for the page and for an AI.
    pub fn left(&self) -> Value { self.todo.iter().map(|t| serde_json::json!({ "kind": t.kind, "what": t.what, "with": t.with })).collect() }
}
/// A module that switches or dims lights. `free`: its outputs that nothing hangs on yet, counted from 1. `fits`: what a light on it is made with.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Module { pub full: String, pub free: Vec<usize>, pub fits: Vec<String> }

/// What a plan says instead of a driver when there is none to find: speakers, an access point, a rack.
pub const NONE: &str = "none";

/// `kind`: address, identify, sound, phones.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Todo { pub kind: &'static str, pub what: &'static str, pub with: Vec<String> }

/// One cable as it was laid: the devices and their connections by name. `room`: no cable, but what a room uses.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Joined {
    pub from: String, pub out: String, pub to: String, pub into: String, pub kind: String, pub room: bool, /** Which of the plan's cables it is, and its number on the papers. */ pub cable: Option<usize>, pub key: String,
    /** What a room uses without the plan saying so: the word it comes with ("watch", for the sound of a TV that is watched). */ pub follows: String,
    /** A button: its keypad as the plan calls it, and which of its buttons it is, counted from 0. */ pub keypad: String, pub button: Option<usize>, /** `to` is a scene, not a device. */ pub scene: bool,
    /** A cable that does not say which ends it takes: the same with the ends it has now ("from", "to", and "kind" where it needs one). So it stays there when a cable before it goes. */ pub named: Option<Value>,
}

/// The ends of one device, or of one room.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plugs { pub at: String, pub room: bool, pub all: Vec<Plug> }

/// One end that a person would join: a cable, what a room uses, a button of a keypad. `gives`: a line begins here (an output, a button). `free`: nothing is joined to it yet.
/// `one`: it holds one line, so a new one takes the place of the old. `button`: which button of the keypad, counted from 0; a keypad's end without one is a button that is not there yet.
/// `steps`: a button that runs steps of its own. It is there to be seen, and no line goes to it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plug { pub name: String, pub gives: bool, pub kinds: Vec<String>, pub free: bool, pub one: bool, pub button: Option<usize>, pub steps: bool, /** What goes behind the colon in a plan. Empty: the device alone. */ pub write: String }

/// What a button of a keypad is called before somebody gives it a name, and the end of a keypad that makes one.
pub const NEW_BUTTON: &str = "New button";
/// Keypads whose buttons the plan says: Control4's own, and our made-up one. Others bring theirs.
pub(crate) const OUR_KEYPADS: [&str; 5] = ["control4_", "configurable_keypad", "combo_dimmer", "keypad_", "pretend_"];

/// What a button does with a light, and with a scene: the word of the plan, and the end of the light or the scene.
const LIGHT_DOES: [(&str, &str); 3] = [("toggle", "Toggle"), ("on", "On"), ("off", "Off")];
const SCENE_DOES: [(&str, &str); 3] = [("scene", "On"), ("scene off", "Off"), ("scene toggle", "Toggle")];
/// The line from a button to what it switches.
fn switches(keypad: &str, name: &str, to: &str, into: &str, called: &str, at: usize) -> Joined { Joined { from: keypad.into(), out: name.into(), to: to.into(), into: into.into(), kind: "BUTTON_LINK".into(), keypad: called.into(), button: Some(at), ..Joined::default() } }

/// A keypad of the plan: which device, and of each button its name, its places, whether it is tied to a light or a scene, and whether it has steps of its own.
struct Pad { thing: usize, buttons: Vec<(String, i64, bool, bool)> }

#[derive(Clone, Copy, PartialEq)]
enum Kind { Text, Number, Decimal, YesNo }

impl Kind {
    fn of(s: &str) -> Option<Kind> { Some(match s { "text" => Kind::Text, "number" => Kind::Number, "decimal" => Kind::Decimal, "yes/no" => Kind::YesNo, _ => return None }) }
    fn code(self) -> &'static str { match self { Kind::Text => "1", Kind::Number => "2", Kind::Decimal => "3", Kind::YesNo => "4" } }
    fn value(self, v: &str) -> String { if self == Kind::YesNo { if matches!(v.to_lowercase().as_str(), "yes" | "true" | "1" | "on") { "1" } else { "0" }.into() } else { v.into() } }
}

/// One thing in the project tree.
#[derive(Default)]
struct Item { id: String, name: String, kind: u8, driver: String, small: Option<String>, large: Option<String>, tag: Option<String>, state: String, values: Vec<(&'static str, String)>, inside: Vec<usize> }

/// A place or a device by the names a person uses.
struct Thing { place: bool, item: usize, full: String, room: String, driver: String, parts: Vec<String>, kinds: Vec<String> }

struct Taker { item: String, id: i64, name: String, kinds: Vec<String> }

struct Writer<'a> {
    dr: &'a Drivers<'a>, stamp: &'a Stamp, /** For a controller, see [`to_load`]. */ load: bool, bad: Vec<String>, out: Written, last: u64, line: i64,
    items: Vec<Item>, things: Vec<Thing>, names: HashMap<String, Vec<usize>>, /** Devices that have no driver, by every name they go by. */ absent: HashMap<String, Vec<String>>, /** Those that need none, and what they are. */ plain: HashMap<String, String>,
    /** The rooms of the devices without a driver, by the full name. */ away: HashMap<String, String>, /** Ends with a cable of a device that has no driver yet: the others go elsewhere as long as they can. */ promised: HashSet<(usize, usize, i64)>,
    /** Ends that a cable names, and which cable that is: one that leaves its end open goes elsewhere as long as it can. */ spoken: HashMap<(usize, usize, i64), usize>, /** The cable that is laid right now. */ now: usize,
    links: BTreeMap<(u64, i64), Vec<Taker>>, used: HashSet<(usize, usize, i64)>, nets: Vec<(String, String, String)>,
    vars: HashMap<String, (String, Kind)>, var_list: Vec<Element>, scenes: HashMap<String, usize>, sched: HashMap<String, usize>,
    keys: HashMap<(usize, String), (String, i64)>, agents: HashMap<String, usize>, held: agents::Held, scripts: Vec<Value>, events: Vec<Element>, pads: Vec<Pad>,
}

/// How things are compared: in a plan, and in the editor. Longest first.
pub(crate) const OPS: [(&str, &str); 6] = [(">=", ">="), ("<=", "<="), ("!=", "!="), (">", ">"), ("<", "<"), ("=", "==")];
fn op(sign: &str) -> &'static str { OPS.iter().find(|o| o.0 == sign.trim()).map_or("==", |o| o.1) }

/// Something the calendar can be asked: the editor's key for it, and its values. "after 18:00", "22:00 to 06:00", "30 minutes before sunset"; "weekday", "not Monday"; "December"; "2026-12-24 to 2027-01-06".
fn calendar(what: &str, v: &Value) -> Option<(&'static str, Value)> {
    let l: Vec<String> = match v { Value::Array(v) => v.iter().map(|x| say(x).to_lowercase()).collect(), v => vec![say(v).trim().to_lowercase()] };
    let t = l.first()?.as_str();
    let (is, bare) = t.strip_prefix("not ").map_or(("=", t), |r| ("!=", r));
    let range = || t.strip_prefix("between ").unwrap_or(t).split_once(" to ").or_else(|| t.strip_prefix("between ")?.split_once(" and ")).map(|(a, b)| json!({ "from": a.trim(), "to": b.trim() }));
    // Several of them, or one, by the first three letters.
    let of = |names: &[&str]| -> Option<String> {
        let mut out = vec![];
        for (n, w) in l.iter().enumerate() {
            let w = if n == 0 { bare } else { w.as_str() };
            out.push(names.iter().position(|m| w.get(..3) == m.get(..3))? + 1);
        }
        Some(out.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","))
    };
    Some(match what {
        "time" => match t {
            "day" | "day time" | "daytime" => ("sched.day", Value::Null),
            "night" | "night time" => ("sched.night", Value::Null),
            _ => if let Some(r) = range() { ("sched.between", r) }
                else if let Some((n, rest)) = t.split_once(" minutes ") {
                    let (n, sun) = (n.trim().trim_start_matches("within ").parse::<i64>().ok()?, ["before sunrise", "after sunrise", "before sunset", "after sunset"]);
                    let sun = sun.iter().position(|x| *x == rest.trim())?;
                    ("sched.within", json!({ "minutes": n, "astro": sun }))
                }
                else { let (op, at) = [("after ", ">"), ("before ", "<"), (">=", ">="), ("<=", "<="), (">", ">"), ("<", "<"), ("=", "="), ("", "=")].iter().find_map(|o| t.strip_prefix(o.0).map(|r| (o.1, r.trim())))?; at.contains(':').then(|| ("sched.compare", json!({ "op": op, "time": at })))? },
        },
        "day" => match bare.strip_suffix('s').unwrap_or(bare) { "weekday" => ("sched.weekday", json!({ "op": is, "days": "2,3,4,5,6" })), "weekend" => ("sched.weekday", json!({ "op": is, "days": "1,7" })), _ => { let days = of(&DAYS)?; ("sched.weekday", json!({ "op": is, "days": days })) } },
        "month" => { let months = of(&["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"])?; ("sched.month", json!({ "op": is, "months": months })) }
        _ => if let Some(r) = range() { ("sched.dates", r) } else { ("sched.date", json!({ "op": is, "date": bare })) },
    })
}

/// ". It has: opens, closes", or nothing.
fn has_list(has: &[String]) -> String { if has.is_empty() { String::new() } else { format!(". It has: {}", has.join(", ")) } }
fn missing(c: &str, e: Miss) -> String { match e { Miss::Wrong(e) => e, Miss::Unknown(has) => format!("there is no \"{c}\"{}", has_list(&has)) } }

/// Text, numbers and yes/no of a plan as text; nothing is "".
pub(crate) fn say(v: &Value) -> String {
    match v { Value::String(s) => s.clone(), Value::Null => String::new(), Value::Bool(b) => if *b { "True" } else { "False" }.into(), v => v.to_string() }
}
pub(crate) fn st(v: &Value, k: &str) -> String { say(&v[k]) }
pub(crate) fn or(v: &Value, k: &str, other: &str) -> String { if v[k].is_null() { other.into() } else { st(v, k) } }
pub(crate) fn list(v: &Value) -> &[Value] { v.as_array().map_or(&[], Vec::as_slice) }
pub(crate) fn pairs(v: &Value) -> impl Iterator<Item = (&String, &Value)> { v.as_object().into_iter().flatten() }
fn num(s: &str) -> u64 { s.parse().unwrap_or(0) }

fn el(name: &str, text: impl ToString) -> Element { let mut e = Element::new(name); e.text = text.to_string(); e }
fn attrs(mut e: Element, a: &[(&str, &str)]) -> Element { e.attrs = a.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(); e }
fn all(name: &str, inside: Vec<Element>) -> Element { let mut e = Element::new(name); e.children = inside; e }
fn row(name: &str, inside: &[(&str, &str)]) -> Element { all(name, inside.iter().map(|(k, v)| el(k, v)).collect()) }
fn child<'e>(e: &'e mut Element, k: &str) -> &'e mut Element { let n = e.children.iter().position(|c| c.name == k).expect("made with it"); &mut e.children[n] }

/// A connection by its name or by its number: ":HDMI 2", ":3" is the third one of that kind.
fn hint<'e>(ends: Vec<&'e End>, h: &str) -> Vec<&'e End> {
    if h.is_empty() { return ends }
    if let Ok(n) = h.parse::<usize>() { return n.checked_sub(1).and_then(|n| ends.get(n).copied()).into_iter().collect() }
    let (low, up) = (h.to_lowercase(), h.to_uppercase());
    let same: Vec<&End> = ends.iter().copied().filter(|e| e.name.to_lowercase() == low).collect();
    if !same.is_empty() { return same }
    ends.into_iter().filter(|e| e.name.to_lowercase().contains(&low) || e.is(&up)).collect()
}

/// "Kitchen/TV:HDMI 1" is a device and one of its connections. A device may have a colon in its own name: the longest name that is `known` is the device.
pub(crate) fn apart(s: &str, known: impl Fn(&str) -> bool) -> (&str, &str) {
    let s = s.trim();
    if known(s) { return (s, "") }
    let cuts = s.rmatch_indices(':').map(|(i, _)| (s[..i].trim(), s[i + 1..].trim()));
    cuts.clone().find(|x| known(x.0)).or(cuts.last()).unwrap_or((s, ""))
}
/// What to call a connection so that exactly this one is taken: its name, or its number among those of its kind when the name would mean another one too.
pub(crate) fn word_for(side: &[&End], kind: &str, e: &End) -> (String, bool) {
    let alone = side.iter().filter(|x| x.name.eq_ignore_ascii_case(&e.name)).count() == 1;
    if alone && !e.name.is_empty() && e.name.parse::<usize>().is_err() { return (e.name.clone(), false) }
    let n = side.iter().filter(|x| x.is(kind)).position(|x| (x.part, x.id) == (e.part, e.id)).unwrap_or(0);
    ((n + 1).to_string(), true)
}

/// Write the project of a plan, or say everything that is wrong with the plan.
pub fn write(plan: &Value, dr: &Drivers, stamp: &Stamp) -> Result<Written, Vec<String>> {
    match draft(plan, dr, stamp) { (w, bad) if bad.is_empty() => Ok(w), (_, bad) => Err(bad) }
}

/// The same for a project that goes onto a controller. The properties of the drivers are not in it: it was never tried what a running
/// controller makes of them there. They are told apart in [`Written::given`], and the load gives them the way a person does.
pub fn to_load(plan: &Value, dr: &Drivers, stamp: &Stamp) -> Result<Written, Vec<String>> {
    match drawn(plan, dr, stamp, true) { (w, bad) if bad.is_empty() => Ok(w), (_, bad) => Err(bad) }
}

/// The same for a plan that may not be right yet: what is wrong, and what could be read all the same. Only without anything wrong is there a project in it.
pub fn draft(plan: &Value, dr: &Drivers, stamp: &Stamp) -> (Written, Vec<String>) { drawn(plan, dr, stamp, false) }
fn drawn(plan: &Value, dr: &Drivers, stamp: &Stamp, load: bool) -> (Written, Vec<String>) {
    if !plan.is_object() { return (Written::default(), vec!["A plan is a JSON object. See help.".into()]) }
    // Its zip code or its town says where the house is, when the plan does not.
    let mut plan = plan.clone();
    let filled = crate::place::said(&crate::place::fill(&mut plan, None));
    let plan = &plan;
    let mut w = begin(plan, dr, stamp, load);
    w.all_scripts(plan);
    w.out.guessed.splice(0..0, filled);
    if !w.bad.is_empty() { return (w.out, w.bad) }
    w.out.placeless = crate::place::missing(plan).into_iter().map(str::to_string).collect();
    (w.finish(plan), vec![])
}
/// The house without its scripts.
fn begin<'a>(plan: &Value, dr: &'a Drivers<'a>, stamp: &'a Stamp, load: bool) -> Writer<'a> {
    let mut w = Writer {
        dr, stamp, load, bad: vec![], out: Written::default(), last: 1, line: 0, items: vec![Item { id: "1".into(), name: or(plan, "house", "New Project"), kind: 1, ..Item::default() }],
        things: vec![], names: HashMap::new(), absent: HashMap::new(), plain: HashMap::new(), links: BTreeMap::new(), used: HashSet::new(), nets: vec![], vars: HashMap::new(), var_list: vec![], scenes: HashMap::new(),
        sched: HashMap::new(), keys: HashMap::new(), agents: HashMap::new(), held: agents::Held::default(), away: HashMap::new(), promised: HashSet::new(), spoken: HashMap::new(), now: 0, scripts: list(&plan["scripts"]).to_vec(), events: vec![], pads: vec![],
    };
    w.words(plan);
    w.standard_agents(plan);
    w.places(plan);
    w.devices(plan);
    w.out.ports = w.gear(plan);
    w.digital_audio(plan);
    w.rooms(plan);
    w.cables(plan);
    w.modules(plan);
    w.variables(plan);
    w.properties(plan);
    w.lighting_scenes(plan);
    w.keypads(plan);
    w.plugs();
    w.schedules(plan);
    w.agents_hold(plan);
    w
}

/// What a device or a room of a plan can start a script with, be told to do and be asked, in the words a plan uses for it.
/// `needs`: what it does only with a value.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Can { pub events: Vec<String>, pub commands: Vec<String>, pub needs: Vec<String>, pub conditions: Vec<String>,
    /// The values each of `needs` asks for: name, label, options, limits.
    pub fields: std::collections::BTreeMap<String, Vec<Value>> }
/// `None`: the plan has no such device with a driver, and no such room.
pub fn can(plan: &Value, dr: &Drivers, stamp: &Stamp, of: &str, room: bool) -> Option<Can> {
    let mut w = begin(plan, dr, stamp, false);
    let n = w.find(of, None, room)?;
    let ids = w.ids(n);
    let ed = w.editor(plan).ok()?;
    // Nothing is called this, so everything there is comes back.
    const NOTHING: &str = "\u{1}";
    let list = |m: Miss| match m { Miss::Unknown(v) => { let mut out: Vec<String> = vec![]; for x in v { if !out.contains(&x) { out.push(x) } } out } Miss::Wrong(_) => vec![] };
    let (mut commands, mut needs) = (vec![], vec![]);
    for c in ed.command(&ids, NOTHING, &Value::Null).err().map(list).unwrap_or_default() { if ed.command(&ids, &c, &Value::Null).is_ok() { commands.push(c) } else { needs.push(c) } }
    let conditions = ed.condition(&ids, NOTHING, &Value::Null, false).err().map(list).unwrap_or_default().into_iter().flat_map(|c| if ed.condition(&ids, &c, &Value::Null, false).is_ok() { vec![c.clone(), format!("not {c}")].into_iter().filter(|c| ed.condition(&ids, c, &Value::Null, false).is_ok()).collect() } else { vec![] }).fold(vec![], |mut v: Vec<String>, c| { if !v.contains(&c) { v.push(c) } v });
    Some(Can { events: ed.event(&ids, NOTHING).err().unwrap_or_default().into_iter().filter(|e| ed.event(&ids, e).is_ok()).collect(), commands, fields: needs.iter().map(|n| (n.clone(), ed.fields(&ids, n))).collect(), needs, conditions })
}

impl Writer<'_> {
    fn no(&mut self, s: String) { if !self.bad.contains(&s) { self.bad.push(s) } }

    /// A misspelled word would otherwise be left out without a sound.
    fn words(&mut self, p: &Value) {
        const KNOWN: [&str; 34] = [
            "c4plan", "house", "site", "city", "zip", "country", "timezone", "latitude", "longitude", "scale", "agents", "floors", "devices", "cables", "rooms", "variables", "scenes", "keypads", "schedules", "scripts", "programming", "programming project", "programming names", "notes",
            "timers", "macros", "messages", "announcements", "button screens", "wake ups", "media scenes", "blueprints", "racks", "digital media",
        ];
        // It goes into the project as it is, and says on which paper the job is printed.
        if Some(st(p, "country")).is_some_and(|c| !c.is_empty() && (c.len() != 2 || !c.chars().all(|c| c.is_ascii_alphabetic()))) { self.no("\"country\" is two letters, US or CA for example".into()) }
        self.out.unknown = crate::fields::unknown(p);
        for s in crate::blueprint::wrong(p).into_iter().chain(crate::racks::wrong(p)) { self.no(s) }
        for (k, _) in pairs(p) { if !KNOWN.contains(&k.as_str()) { self.no(format!("\"{k}\" is not a part of a plan ({})", KNOWN.join(", "))) } }
    }

    // ---------------------------------------------------------------- the tree

    fn item(&mut self, parent: usize, name: &str, kind: u8, driver: &str, small: Option<String>, large: Option<String>, id: u64) -> usize {
        let id = if id > 0 { id } else { self.last += 1; self.last };
        self.items.push(Item { id: id.to_string(), name: name.into(), kind, driver: driver.into(), small, large, ..Item::default() });
        let n = self.items.len() - 1;
        self.items[parent].inside.push(n);
        n
    }

    fn know(&mut self, t: Thing, names: &[&str]) -> usize {
        self.things.push(t);
        let n = self.things.len() - 1;
        for k in names.iter().filter(|k| !k.is_empty()) {
            let v = self.names.entry(k.to_lowercase()).or_default();
            if !v.contains(&n) { v.push(n) }
        }
        n
    }

    /// A thing by the name a person uses. On a room's own keypad "Cans" means the cans of that room.
    fn find(&mut self, text: &str, room: Option<&str>, place: bool) -> Option<usize> {
        for t in room.map(|r| format!("{r}/{text}")).into_iter().chain([text.to_string()]) {
            let hit: Vec<usize> = self.names.get(&t.to_lowercase()).into_iter().flatten().copied().filter(|&n| self.things[n].place == place).collect();
            let away = self.absent.get(&t.to_lowercase()).filter(|_| !place).map_or(&[][..], Vec::as_slice);
            match (&hit[..], away) {
                ([], []) => {}
                (&[n], []) => return Some(n),
                // It waits for a driver: no mistake, but there is nothing to do with it yet.
                ([], [_]) => return None,
                _ => {
                    let mut v: Vec<&str> = hit.iter().map(|&n| self.things[n].full.as_str()).chain(away.iter().map(String::as_str)).collect();
                    v.sort_unstable();
                    let v = v.join(", ");
                    self.no(format!("\"{text}\" could be {v}"));
                    return None;
                }
            }
        }
        self.no(format!("There is no {} called \"{text}\"", if place { "room" } else { "device" }));
        None
    }

    fn device(&mut self, text: &str, room: Option<&str>) -> Option<usize> { self.find(text, room, false) }
    /// The full names of the devices that are called so, with a driver or without: in this room first.
    fn called(&self, text: &str, room: Option<&str>) -> Vec<&str> {
        for t in room.map(|r| format!("{r}/{text}")).into_iter().chain([text.to_string()]).map(|t| t.to_lowercase()) {
            let v: Vec<&str> = self.names.get(&t).into_iter().flatten().filter(|&&n| !self.things[n].place).map(|&n| self.things[n].full.as_str()).chain(self.absent.get(&t).into_iter().flatten().map(String::as_str)).collect();
            if !v.is_empty() { return v }
        }
        vec![]
    }
    /// The one device that is called so.
    fn whole(&self, text: &str, room: Option<&str>) -> Option<String> { match self.called(text, room)[..] { [one] => Some(one.to_string()), _ => None } }
    fn apart<'t>(&self, s: &'t str, room: Option<&str>) -> (&'t str, &'t str) { apart(s, |t| !self.called(t, room).is_empty()) }

    fn standard_agents(&mut self, p: &Value) {
        let more: Vec<(String, String, u64)> = list(&p["agents"]).iter().map(|a| (st(a, "name"), st(a, "driver"), 0)).collect();
        for (name, f, id) in AGENTS.iter().map(|a| (a.0.to_string(), a.1.to_string(), a.2)).chain(more) {
            let n = self.item(0, &name, 9, &f, Some("devices_sm\\c4.gif".into()), Some("devices_lg\\c4.gif".into()), id);
            self.agents.insert(f, n);
        }
    }

    fn place(&mut self, parent: usize, name: &str, kind: u8) -> usize {
        let picture = match kind { 2 => "site.gif", 3 => "house.gif", 4 => "main_first_floor.gif", _ => "room.gif" };
        let n = self.item(parent, name, kind, if kind == 8 { "roomdevice.c4i" } else { "" }, Some(format!("locations_sm\\{picture}")), Some(format!("locations_lg\\{picture}")), 0);
        self.items[n].tag = Some(self.stamp.places.clone());
        let id = self.items[n].id.clone();
        self.know(Thing { place: true, item: n, full: name.into(), room: name.into(), driver: String::new(), parts: vec![id], kinds: vec![] }, &[name]);
        n
    }

    fn places(&mut self, p: &Value) {
        let site = self.place(0, &or(p, "site", "Home"), 2);
        let house = self.place(site, &or(p, "house", "House"), 3);
        for f in list(&p["floors"]) {
            let floor = self.place(house, &st(f, "name"), 4);
            for r in list(&f["rooms"]) { self.place(floor, &say(r), 8); }
        }
    }

    fn devices(&mut self, p: &Value) {
        let dr = self.dr;
        for d in list(&p["devices"]) {
            let (f, name, room) = (st(d, "driver"), st(d, "name"), st(d, "room"));
            let full = format!("{room}/{name}");
            let place = self.find(&room, None, true);
            // Nothing can be said about a device without its driver, so nothing is complained about either.
            if f.is_empty() || !dr.has(&f) {
                self.away.insert(full.clone(), room.clone());
                for k in [&full, &name, &st(d, "key")].into_iter().filter(|k| !k.is_empty()) { self.absent.entry(k.to_lowercase()).or_default().push(full.clone()) }
                if f.is_empty() { self.out.waiting.push(full) } else if f.eq_ignore_ascii_case(NONE) { self.plain.insert(full, st(d, "kind").to_lowercase()); } else { self.no(format!("{full}: the driver file {f} is not here")) }
                continue;
            }
            let Some(place) = place else { continue };
            let at = self.things[place].item;
            let n = self.item(at, &name, if dr.alone(&f) { 7 } else { 6 }, &f, dr.picture(&f, "small"), dr.picture(&f, "large"), 0);
            let id = self.items[n].id.clone();
            let (parts, mut ids, mut kinds) = (dr.parts(&f), vec![id.clone()], vec![f.to_lowercase()]);
            let own = list(&d["part names"]);
            for (at, part) in parts.iter().enumerate() {
                // The numbers of the parts after it have to stay right: the device stands in for one that cannot be made.
                if !dr.has(&part.driver) { self.no(format!("{f}: the part {} is not among our driver files", part.driver)); ids.push(id.clone()); kinds.push(part.driver.to_lowercase()); continue }
                let called = own.get(at).and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty() && parts.len() > 1).map_or_else(|| part_name(&name, part, parts.len()), str::to_string);
                let picture = |own: &Option<String>, size| own.clone().or_else(|| dr.picture(&part.driver, size));
                let k = self.item(n, &called, 7, &part.driver, picture(&part.small, "small"), picture(&part.large, "large"), 0);
                let k = self.items[k].id.clone();
                let joins = dr.joins(&f, part);
                if joins.is_empty() { self.no(format!("{f}: nothing in its file fits its part {}", part.driver)); ids.push(id.clone()); kinds.push(part.driver.to_lowercase()); continue }
                for j in joins {
                    self.used.insert((self.things.len(), ids.len(), j.id));
                    self.links.entry((num(&id), j.own)).or_default().push(Taker { item: k.clone(), id: j.id, name: j.name, kinds: j.kinds });
                }
                ids.push(k);
                kinds.push(part.driver.to_lowercase());
            }
            // Parts the house has beyond those of the driver file. They come after them, so that no number of a part moves.
            for m in list(&d["more parts"]) {
                let (called, own) = (st(m, "name"), st(m, "driver"));
                if own.is_empty() || !dr.has(&own) { self.no(format!("{full}: the driver file {own} of its part {called} is not here")); continue }
                let k = self.item(n, &called, 7, &own, dr.picture(&own, "small"), dr.picture(&own, "large"), 0);
                let k = self.items[k].id.clone();
                for j in list(&m["joins"]) {
                    let (Some(from), Some(to)) = (j["from"].as_i64(), j["to"].as_i64()) else { self.no(format!("{full}: a join of its part {called} has a \"from\" and a \"to\", both numbers")); continue };
                    self.links.entry((num(&id), from)).or_default().push(Taker { item: k.clone(), id: to, name: st(j, "name"), kinds: list(&j["kinds"]).iter().map(say).collect() });
                }
                ids.push(k);
                kinds.push(own.to_lowercase());
            }
            if inside::takes_power(dr, &f) {
                if d["watts"].is_null() { self.out.guessed.push(format!("{full}: 50 watts")) }
                self.items[n].state = row("State", &[("WATTS", &d["watts"].as_i64().unwrap_or(50).to_string())]).to_xml(); // at 0 watts its module refuses it
            }
            for (k, v) in pairs(&d["settings"]) { self.out.settings.push(Setting { item: num(&id) as i64, device: full.clone(), name: k.clone(), value: say(v) }) }
            let on_air = |c: &Element| c.iter("classname").any(|k| k.text_trim().eq_ignore_ascii_case("ZIGBEE"));
            match dr.xml(&f).and_then(|x| x.iter("connection").find(|c| txt(c, "type") == "4").map(on_air)) {
                Some(true) => self.todo("identify", &full),
                Some(false) if d["address"].is_null() => self.todo("address", &full),
                _ => {}
            }
            if !d["address"].is_null() {
                let x = dr.xml(&f).expect("read above");
                let end = x.iter("connection").find(|c| txt(c, "type") == "4").map_or("6001", |c| txt(c, "id")).to_string();
                self.nets.push((id.clone(), end, st(d, "address")));
            }
            let key = st(d, "key");
            self.know(Thing { place: false, item: n, full: full.clone(), room, driver: f, parts: ids, kinds }, &[&full, &name, &key]);
        }
    }

    /// What somebody set inside the drivers, the way a driver stores it: all it can be asked, with its own value where the plan has none.
    /// The driver file here can be another version than the one of the house. What it does not have is said, and stands in nobody's way.
    fn properties(&mut self, p: &Value) {
        let dr = self.dr;
        for d in list(&p["devices"]) {
            if d["properties"].is_null() { continue }
            let full = format!("{}/{}", st(d, "room"), st(d, "name"));
            let Some(set) = d["properties"].as_object() else { self.no(format!("{full}: \"properties\" is {{ \"Name in the driver\": \"value\" }}")); continue };
            // One without a driver waits, and its properties with it.
            let Some(n) = self.things.iter().position(|t| !t.place && t.full == full) else { continue };
            let (f, item) = (self.things[n].driver.clone(), self.things[n].item);
            let (defs, mut own) = (inside::props(dr, &f), BTreeMap::new());
            for (k, v) in set {
                let why = match defs.iter().find(|x| x.name == *k) {
                    None => "its driver file here has no such property".to_string(),
                    Some(x) if x.password || inside::private(k) => "it may be a password, a key, a code or an account, and a plan holds none of those".into(),
                    Some(x) if x.shows => "the driver shows something with it, nobody sets it".into(),
                    Some(_) if !self.load && !self.items[item].state.is_empty() => "a light on a panel module keeps its watts there".into(),
                    Some(x) => match self.pointed(v).and_then(|v| inside::fits(x, &v).map(|()| v)) { Ok(v) => { own.insert(k.clone(), v); self.out.properties += 1; continue } Err(e) => e },
                };
                if self.load { self.out.not_given.push((full.clone(), k.clone(), why)); continue }
                self.out.guessed.push(format!("{full}: the property \"{k}\" is not set, because {why}"));
            }
            if self.load {
                let (item, called) = (num(&self.items[item].id) as i64, self.items[item].name.clone());
                for (name, value) in own {
                    // Nothing that looks like a secret goes out by itself, whatever its property is called.
                    if inside::telling(&value) { self.out.not_given.push((full.clone(), name, "its value may be a password, a key, a code or an account".into())); continue }
                    self.out.given.push(Given { item, device: full.clone(), called: called.clone(), file: f.clone(), name, value });
                }
                continue;
            }
            if own.is_empty() { continue }
            let whole: Vec<(String, String)> = defs.into_iter().filter(|x| !x.shows && !x.password && !x.kind.is_empty() && !inside::private(&x.name)).map(|x| { let v = own.remove(&x.name).unwrap_or(x.default); (x.name, v) }).collect();
            self.items[item].state = inside::to_store(&whole).to_xml();
        }
    }
    /// A value of a property: a text, or the number of what it points at.
    fn pointed(&mut self, v: &Value) -> Result<String, String> {
        match v {
            Value::Array(a) => Ok(a.iter().map(|x| self.pointed(x)).collect::<Result<Vec<_>, _>>()?.join(",")),
            Value::Object(_) => {
                let (device, room, name) = (st(v, "device"), st(v, "room"), st(v, "variable"));
                if !name.is_empty() { return self.vars.get(&name.to_lowercase()).map(|x| format!("{VARIABLES},{}", x.0)).ok_or(format!("there is no variable called \"{name}\"")) }
                let (text, place) = if device.is_empty() { (room, true) } else { (device, false) };
                let hit: Vec<usize> = self.names.get(&text.to_lowercase()).into_iter().flatten().copied().filter(|&n| self.things[n].place == place).collect();
                let [n] = hit[..] else { return Err(format!("there is no {} \"{text}\" in this project", if place { "room" } else { "device" })) };
                self.things[n].parts.get(v["part"].as_u64().unwrap_or(0) as usize).cloned().ok_or(format!("{text} has no such part"))
            }
            v => Ok(say(v)),
        }
    }

    fn todo(&mut self, kind: &'static str, with: &str) {
        const ALL: [(&str, &str); 4] = [
            ("address", "Give them their address on the network (Connections, Network)"), ("identify", "Identify them: press the button on each wireless device (Connections, Network)"),
            ("sound", "Put the sounds and pictures on the controller (Agents, Announcements)"), ("phones", "Messages reach the phones once the house has a Control4 account with 4Sight or Connect"),
        ];
        let at = |k: &str| ALL.iter().position(|a| a.0 == k).unwrap_or(ALL.len());
        let n = self.out.todo.iter().position(|t| t.kind == kind).unwrap_or_else(|| {
            let n = self.out.todo.iter().filter(|t| at(t.kind) < at(kind)).count();
            self.out.todo.insert(n, Todo { kind, what: ALL[at(kind)].1, with: vec![] });
            n
        });
        let l = &mut self.out.todo[n].with;
        if !with.is_empty() && !l.iter().any(|x| x == with) { l.push(with.into()) }
    }

    // ---------------------------------------------------------------- connections

    fn link(&mut self, giver: &str, id: i64, called: &str, t: Taker) {
        self.out.meant.insert((giver.into(), id), called.into());
        self.links.entry((num(giver), id)).or_default().push(t);
    }

    /// The controller's own music part. Controllers and music services are joined to it both ways.
    fn digital_audio(&mut self, p: &Value) {
        let dr = self.dr;
        let of = |w: &Self, kind: &str, takes: bool| -> Vec<(usize, End)> {
            (0..w.things.len()).filter(|&n| !w.things[n].place).flat_map(|n| dr.ends(&w.things[n].driver).iter().filter(|e| e.takes == takes && e.is(kind)).map(|e| (n, e.clone())).collect::<Vec<_>>()).collect()
        };
        let (gives, takes) = (of(self, "DIGITAL_AUDIO_SERVER", false), of(self, "DIGITAL_AUDIO_CLIENT", true));
        let controller = gives.iter().find(|(n, _)| self.things[*n].kinds.iter().any(|k| k == "controller.c4i"));
        let said = Some(st(p, "digital media")).filter(|r| !r.trim().is_empty());
        let Some(home) = said.or_else(|| controller.or(gives.first()).or(takes.first()).map(|x| self.things[x.0].room.clone())) else { return };
        let Some(room) = self.find(&home, None, true) else { return };
        let at = self.things[room].item;
        self.item(at, "Digital Media", 7, "control4_digitalaudio.c4i", Some("devices_sm\\c4.gif".into()), Some("devices_lg\\c4.gif".into()), num(DIGITAL_AUDIO));
        for (k, (n, e)) in gives.into_iter().enumerate() {
            let giver = self.things[n].parts[e.part].clone();
            self.links.entry((num(&giver), e.id)).or_default().push(Taker { item: DIGITAL_AUDIO.into(), id: 3000 + k as i64, name: "Digital Audio".into(), kinds: vec!["DIGITAL_AUDIO_SERVER".into()] });
        }
        for (n, e) in takes {
            let item = self.things[n].parts[e.part].clone();
            self.links.entry((num(DIGITAL_AUDIO), 4000)).or_default().push(Taker { item, id: e.id, name: e.name, kinds: vec!["DIGITAL_AUDIO_CLIENT".into()] });
        }
    }

    /// Joins what fits: an output of `a` to a free input of `b`, or the other way round when only that fits.
    /// Answers with the two ends, the giving one first.
    fn connect(&mut self, a: usize, b: usize, ha: &str, hb: &str, kind: &str) -> Option<(End, End)> {
        for (g, t, hg, ht) in [(a, b, ha, hb), (b, a, hb, ha)] {
            let (ge, te) = (self.dr.ends(&self.things[g].driver), self.dr.ends(&self.things[t].driver));
            let mut order: Vec<&str> = vec![];
            if kind.is_empty() { for k in te.iter().filter(|e| e.takes).flat_map(|e| &e.kinds) { if !order.contains(&k.as_str()) { order.push(k) } } } else { order.push(kind) }
            for k in order {
                let gives = hint(ge.iter().filter(|e| !e.takes && e.is(k)).collect(), hg);
                let free: Vec<&End> = hint(te.iter().filter(|e| e.takes && e.is(k)).collect(), ht).into_iter().filter(|e| !self.used.contains(&(t, e.part, e.id))).collect();
                let Some(to) = free.iter().min_by_key(|e| (!self.for_us(t, e), e.hidden, self.shared(t, e))) else { continue };
                let idle = |e: &End| !self.links.contains_key(&(num(&self.things[g].parts[e.part]), e.id));
                let Some(from) = gives.iter().min_by_key(|e| if idle(e) { (false, !self.for_us(g, e), e.hidden) } else { (true, false, e.hidden) }) else { continue };
                // The words of the cable leave the output open, and each has a cable or is meant for another one: it has none. An output
                // that is named, or the only one a device has, can go to several things.
                let load = from.kinds.iter().any(|k| k.starts_with("PANEL_"));
                if (gives.len() > 1 || load && hg.is_empty()) && !(idle(from) && self.for_us(g, from)) { continue }
                let (giver, item) = (self.things[g].parts[from.part].clone(), self.things[t].parts[to.part].clone());
                self.used.insert((t, to.part, to.id));
                self.out.joined.push(Joined { from: self.things[g].full.clone(), out: from.name.clone(), to: self.things[t].full.clone(), into: to.name.clone(), kind: k.into(), ..Joined::default() });
                self.link(&giver, from.id, &from.name, Taker { item, id: to.id, name: to.name.clone(), kinds: vec![k.into()] });
                return Some(((*from).clone(), (*to).clone()));
            }
        }
        None
    }

    /// A cable that leaves something open, written with the ends it has now. None: it says all of it already, and no other cable can push it elsewhere.
    fn named(&self, c: &Value, x: usize, y: usize, (from, to): (&End, &End)) -> Option<Value> {
        let j = self.out.joined.last()?;
        let (says, kind) = ([st(c, "from"), st(c, "to")], st(c, "kind"));
        let ((a, ha), (b, hb)) = (self.apart(&says[0], None), self.apart(&says[1], None));
        let side = |d: usize, takes: bool| -> (Rc<Vec<End>>, bool) { (self.dr.ends(&self.things[d].driver), takes) };
        let turned = j.from != self.things[x].full;
        let (g, t, hg, ht) = if turned { (side(y, false), side(x, true), hb, ha) } else { (side(x, false), side(y, true), ha, hb) };
        let of = |s: &(Rc<Vec<End>>, bool)| s.0.iter().filter(|e| e.takes == s.1).cloned().collect::<Vec<End>>();
        // Everything these words could mean on two sides, kind by kind.
        let could = |gives: &[End], hg: &str, takes: &[End], ht: &str| {
            let kinds: Vec<&String> = if kind.is_empty() { takes.iter().flat_map(|e| &e.kinds).collect() } else { vec![&kind] };
            let (mut v, mut w) = (HashSet::new(), HashSet::new());
            for k in kinds {
                let (g, t) = (hint(gives.iter().filter(|e| e.is(k)).collect(), hg), hint(takes.iter().filter(|e| e.is(k)).collect(), ht));
                if g.is_empty() || t.is_empty() { continue }
                v.extend(g.iter().map(|e| (e.part, e.id)));
                w.extend(t.iter().map(|e| (e.part, e.id)));
            }
            (v, w)
        };
        let (gives, takes) = (of(&g), of(&t));
        let (many_g, many_t) = could(&gives, hg, &takes, ht);
        // Written from the input to the output, and the other way would fit too.
        let both = turned && { let (g, t) = (of(&side(x, false)), of(&side(y, true))); !could(&g, ha, &t, hb).0.is_empty() };
        let (open_g, open_t) = (both || many_g.iter().any(|e| *e != (from.part, from.id)), both || many_t.iter().any(|e| *e != (to.part, to.id)));
        if !open_g && !open_t { return None }
        let mut number = false;
        let mut say = |open: bool, name: &str, was: &str, all: &[End], e: &End| if open { let (w, n) = word_for(&all.iter().collect::<Vec<_>>(), &j.kind, e); number |= n; format!("{name}:{w}") } else { was.to_string() };
        let (ng, nt) = if turned { ((b, &says[1]), (a, &says[0])) } else { ((a, &says[0]), (b, &says[1])) };
        let (sg, st_) = (say(open_g, ng.0, ng.1, &gives, from), say(open_t, nt.0, nt.1, &takes, to));
        let (f, t) = if turned && !both { (st_, sg) } else { (sg, st_) };
        let mut out = json!({ "from": f, "to": t });
        if number && kind.is_empty() { out["kind"] = json!(j.kind) }
        Some(out)
    }

    /// No other cable names this end, and none of a device without a driver waits for it.
    fn for_us(&self, d: usize, e: &End) -> bool { let k = (d, e.part, e.id); !self.promised.contains(&k) && self.spoken.get(&k).is_none_or(|i| *i == self.now) }

    /// Another cable goes to an input of the same name: "INPUT CD" is there for HDMI and once more for coax, and is one choice on the receiver.
    fn shared(&self, d: usize, e: &End) -> bool {
        !e.name.is_empty() && self.dr.ends(&self.things[d].driver).iter().any(|x| x.takes && x.name == e.name && (x.part, x.id) != (e.part, e.id) && {
            let k = (d, x.part, x.id);
            self.used.contains(&k) || self.spoken.get(&k).is_some_and(|i| *i != self.now)
        })
    }

    /// The ends that the cables name, before any of them is laid: "TV:HDMI 1" stands, whatever comes before it.
    fn speak(&mut self, p: &Value) {
        let thing = |text: &str| { let full = self.whole(text, None)?; self.names.get(&full.to_lowercase())?.iter().copied().find(|&n| !self.things[n].place && self.things[n].full == full) };
        let mut all = HashMap::new();
        for (i, c) in list(&p["cables"]).iter().enumerate() {
            let (from, to, kind) = (st(c, "from"), st(c, "to"), st(c, "kind"));
            let ((a, ha), (b, hb)) = (self.apart(&from, None), self.apart(&to, None));
            if self.ours((a, ha), (b, hb), &kind).is_some() { continue }
            let side = |d: Option<usize>, h: &str, takes: bool, k: &str| -> Vec<(usize, usize, i64)> {
                let Some(d) = d else { return vec![] };
                let ends = self.dr.ends(&self.things[d].driver);
                let v = hint(ends.iter().filter(|e| e.takes == takes && if k.is_empty() { e.kinds.iter().any(|k| crate::papers::pulled(k).is_some()) } else { e.is(k) }).collect(), h);
                v.iter().map(|e| (d, e.part, e.id)).collect()
            };
            let mut say = |h: &str, v: &[(usize, usize, i64)]| if let (false, [one]) = (h.is_empty(), v) { all.entry(*one).or_insert(i); };
            match (thing(a), thing(b)) {
                (Some(x), Some(y)) => 'way: for (g, t, hg, ht) in [(x, y, ha, hb), (y, x, hb, ha)] {
                    let kinds: Vec<String> = if kind.is_empty() { self.dr.ends(&self.things[t].driver).iter().filter(|e| e.takes).flat_map(|e| e.kinds.clone()).collect() } else { vec![kind.clone()] };
                    for k in kinds {
                        let (v, w) = (side(Some(g), hg, false, &k), side(Some(t), ht, true, &k));
                        if !v.is_empty() && !w.is_empty() { say(hg, &v); say(ht, &w); break 'way }
                    }
                },
                (x, y) => for (d, h, takes) in [(x, ha, false), (y, hb, true)] {
                    let v = side(d, h, takes, &kind);
                    if v.is_empty() { say(h, &side(d, h, !takes, &kind)) } else { say(h, &v) }
                },
            }
        }
        self.spoken = all;
    }

    /// Why these two cannot be joined.
    fn refused(&self, (from, to): (&str, &str), sides: [(usize, &str); 2]) -> String {
        for (d, h) in sides {
            if h.is_empty() { continue }
            let ends = self.dr.ends(&self.things[d].driver);
            let v = hint(ends.iter().filter(|e| e.takes).collect(), h);
            if v.is_empty() || !v.iter().all(|e| self.used.contains(&(d, e.part, e.id))) { continue }
            let full = &self.things[d].full;
            if let Some(j) = self.out.joined.iter().find(|j| j.to == *full && v.iter().any(|e| e.name == j.into)) { return format!("{from} and {to}: {} on {full} has a cable already, from {}", j.into, j.from) }
        }
        // They would fit, but every output has something on it.
        for ((g, hg), (t, ht)) in [(sides[0], sides[1]), (sides[1], sides[0])] {
            let (ge, te) = (self.dr.ends(&self.things[g].driver), self.dr.ends(&self.things[t].driver));
            for k in te.iter().filter(|e| e.takes).flat_map(|e| &e.kinds) {
                let gives = hint(ge.iter().filter(|e| !e.takes && e.is(k)).collect(), hg);
                let open = hint(te.iter().filter(|e| e.takes && e.is(k)).collect(), ht).iter().any(|e| !self.used.contains(&(t, e.part, e.id)));
                if open && !gives.is_empty() { return format!("{from} and {to}: no output of {} is free for {}, all {} have a cable already", self.things[g].full, self.things[t].full, gives.len()) }
            }
        }
        format!("{from} and {to}: nothing free on them fits together")
    }

    fn cables(&mut self, p: &Value) {
        self.speak(p);
        let (before, mut net) = (self.out.joined.len(), vec![]);
        for (i, c) in list(&p["cables"]).iter().enumerate() {
            self.now = i;
            let (from, to) = (st(c, "from"), st(c, "to"));
            let ((a, ha), (b, hb)) = (self.apart(&from, None), self.apart(&to, None));
            if let Some(kind) = self.plugged((a, ha), (b, hb), &st(c, "kind")) {
                match (self.one(a), self.one(b)) {
                    (Ok(x), Ok(y)) => net.push(ports::Cable { at: i, kind, from: (x, ha.into()), to: (y, hb.into()) }),
                    (Err(e), _) | (_, Err(e)) => self.out.ports.lost(i, kind, format!("The cable {from} and {to}: {e}")),
                }
                continue;
            }
            let (x, y) = (self.device(a, None), self.device(b, None));
            // A word that says nothing to anybody: without this the cable would be on no port, and nobody would know why.
            let word = st(c, "kind");
            let known = word.is_empty() || crate::papers::wire(&word).is_some() || ports::Kind::said(&word).is_some() || [x, y].into_iter().flatten().any(|d| self.dr.ends(&self.things[d].driver).iter().any(|e| e.is(&word)));
            if !known {
                let (f, t) = (self.one(a).ok(), self.one(b).ok());
                self.out.ports.strange(i, [f.as_deref(), t.as_deref()], format!("The cable {from} and {to}: nobody knows the kind \"{word}\". Into a port it is \"network\", into an outlet \"power\""));
            }
            let (Some(x), Some(y)) = (x, y) else {
                if let Some(j) = self.bare((a, ha, x), (b, hb, y), &st(c, "kind")) { self.out.joined.push(Joined { cable: Some(i), key: st(c, "key"), ..j }) }
                continue;
            };
            let Some((g, t)) = self.connect(x, y, ha, hb, &st(c, "kind")) else {
                // Their drivers join nothing: a switch, a router or a WattBox among them says what it is.
                let (f, t) = (self.things[x].full.clone(), self.things[y].full.clone());
                if let (true, Some(kind)) = (st(c, "kind").is_empty(), self.out.ports.kind(Some(&f), Some(&t))) { net.push(ports::Cable { at: i, kind, from: (f, ha.into()), to: (t, hb.into()) }); continue }
                let why = self.refused((&from, &to), [(x, ha), (y, hb)]);
                self.no(why);
                continue;
            };
            let named = self.named(c, x, y, (&g, &t));
            if let Some(j) = self.out.joined.last_mut() { (j.cable, j.key, j.named) = (Some(i), st(c, "key"), named) }
        }
        // They are laid after all others, and stand in the same list in the order of the plan.
        for l in self.out.ports.lay(p, net) { self.out.joined.push(Joined { from: l.from, out: l.out, to: l.to, into: l.into, kind: l.kind.code().into(), cable: Some(l.cable), key: st(&p["cables"][l.cable], "key"), named: l.named, ..Joined::default() }) }
        self.out.joined[before..].sort_by_key(|j| j.cable);
    }

    /// The one device that is called so, or why there is none.
    fn one(&self, text: &str) -> Result<String, String> { match self.called(text, None)[..] { [one] => Ok(one.to_string()), [] => Err(format!("there is no device called \"{text}\"")), ref v => { let mut v = v.to_vec(); v.sort_unstable(); Err(format!("\"{text}\" could be {}", v.join(", "))) } } }

    /// What the kind of a cable says about it: `network` or `power`, or another word for one of them. That one is a driver's own
    /// when it has a connection of that kind, or when somebody names an input that no port is called like: HDBaseT runs over Cat 6 too.
    fn ours(&self, (a, ha): (&str, &str), (b, hb): (&str, &str), kind: &str) -> Option<ports::Kind> {
        if let Some(k) = ports::Kind::of(kind) { return Some(k) }
        let k = ports::Kind::said(kind)?;
        let has = |t: &str| self.one(t).ok().and_then(|f| self.things.iter().find(|t| !t.place && t.full == f)).is_some_and(|t| self.dr.ends(&t.driver).iter().any(|e| e.is(kind)));
        (![ha, hb].iter().any(|h| crate::papers::meant(h).is_some()) && !has(a) && !has(b)).then_some(k)
    }

    /// Whether this is a network cable or a power cord. None: it is for the drivers to say.
    fn plugged(&self, (a, ha): (&str, &str), (b, hb): (&str, &str), kind: &str) -> Option<ports::Kind> {
        if !kind.is_empty() { return self.ours((a, ha), (b, hb), kind) }
        let (x, y) = (self.one(a).ok(), self.one(b).ok());
        let is = self.out.ports.kind(x.as_deref(), y.as_deref())?;
        let thing = |f: &Option<String>| f.as_ref().and_then(|f| self.things.iter().position(|t| !t.place && t.full == *f));
        let (i, j) = (thing(&x), thing(&y));
        // Two with drivers are asked first, and so is an input or output that somebody names on what is no gear.
        if i.is_some() && j.is_some() || [ha, hb].iter().any(|h| crate::papers::meant(h).is_some()) { return None }
        let says = |d: Option<usize>, h: &str| d.is_some_and(|d| !h.is_empty() && self.out.ports.role(&self.things[d].full).is_none_or(str::is_empty) && !hint(self.dr.ends(&self.things[d].driver).iter().filter(|e| e.kinds.iter().any(|k| crate::papers::pulled(k).is_some())).collect(), h).is_empty());
        if says(i, ha) || says(j, hb) { None } else { Some(is) }
    }

    /// The devices with their ports and outlets. A driver says what a device is, its maker and its model, unless the plan does.
    fn gear(&self, p: &Value) -> Board {
        let told: Vec<Value> = list(&p["devices"]).iter().map(|d| {
            let f = st(d, "driver");
            let plain = f.eq_ignore_ascii_case(NONE);
            let x = if f.is_empty() || plain { None } else { self.dr.xml(&f) };
            let own = |k: &str, its: &str| Some(st(d, k)).filter(|v| !v.is_empty()).unwrap_or_else(|| x.as_ref().map_or(String::new(), |x| txt(x, its).to_string()));
            let proxies = x.as_ref().map_or(String::new(), |x| {
                let all: Vec<&str> = x.child("proxies").into_iter().flat_map(|p| &p.children).map(|p| p.text_trim()).filter(|p| !p.is_empty()).collect();
                if all.is_empty() { txt(x, "proxy").to_string() } else { all.join(" ") }
            });
            json!({ "name": st(d, "name"), "kind": st(d, "kind"), "maker": own("maker", "manufacturer"), "model": own("model", "model"), "driver": if plain { "" } else { &f }, "what": if plain { "Needs no driver" } else { x.as_ref().map_or("", |x| txt(x, "name")) }, "icon": crate::look::icon(&proxies, &f, &st(d, "kind"), &st(d, "name")) })
        }).collect();
        Board::new(p, &told)
    }

    /// A cable to something the project does not have: speakers, or a device that still waits for its driver. Somebody pulls it all the same.
    /// Its kind is empty when neither the plan nor a driver says it.
    fn bare(&mut self, (a, ha, x): (&str, &str, Option<usize>), (b, hb, y): (&str, &str, Option<usize>), kind: &str) -> Option<Joined> {
        let with = |n: &str, h: &str| if h.is_empty() { n.to_string() } else { format!("{n}:{h}") };
        // As the plan has it: from, to, and whether it says the kind.
        let says = (with(a, ha), with(b, hb), !kind.is_empty());
        let (mut from, mut to) = (self.whole(a, None)?, self.whole(b, None)?);
        let speaker = [&from, &to].iter().any(|n| self.plain.get(*n).is_some_and(|k| k.contains("speaker") || k.contains("sub")));
        let mut kind = if kind.is_empty() && speaker { "SPEAKER" } else { kind }.to_string();
        // Only the other side says something: "HDMI 2" is for HDMI.
        if kind.is_empty() && (x.is_some() && ha.is_empty() || y.is_some() && hb.is_empty()) { kind = [ha, hb].iter().find_map(|h| crate::papers::meant(h)).unwrap_or("").into() }
        let dr = self.dr;
        // The connections as the driver has them, on the side that has one, that these words could mean.
        let could = |w: &Self, d: usize, h: &str, takes: bool| -> Vec<End> {
            let ends = dr.ends(&w.things[d].driver);
            hint(ends.iter().filter(|e| e.takes == takes && if kind.is_empty() { e.kinds.iter().any(|k| crate::papers::pulled(k).is_some()) } else { e.is(&kind) }).collect(), h).into_iter().cloned().collect()
        };
        let (mut out, mut into) = (ha.to_string(), hb.to_string());
        let mut known = None;
        for (d, h, takes) in x.map(|d| (d, ha, false)).into_iter().chain(y.map(|d| (d, hb, true))) {
            // Written from the input to the output: the line goes the other way. Only when nothing fits the way it is written:
            // a cable to a TV with several inputs is a cable to that TV, whichever input it is.
            let (v, turned) = match could(self, d, h, takes) { v if v.is_empty() => (could(self, d, h, !takes), true), v => (v, false) };
            // Nothing says which one: only when there is just one.
            if h.is_empty() && kind.is_empty() && v.len() != 1 { continue }
            let takes = takes != turned;
            // One that still has no cable first.
            let idle = |e: &End| if takes { !self.used.contains(&(d, e.part, e.id)) } else { !self.links.contains_key(&(num(&self.things[d].parts[e.part]), e.id)) };
            let Some(e) = v.iter().filter(|e| idle(e) && self.for_us(d, e)).min_by_key(|e| e.hidden).or(v.first()).cloned() else { continue };
            if turned { (from, to, out, into) = (to, from, into, out) }
            if e.takes { into = e.name.clone() } else { out = e.name.clone() }
            known = Some((d, e, v.len() > 1));
        }
        let mut named = None;
        if let Some((d, e, open)) = &known {
            if kind.is_empty() { kind = e.kinds.iter().find(|k| crate::papers::pulled(k).is_some()).cloned().unwrap_or_default() }
            self.promised.insert((*d, e.part, e.id));
            // It may move when another cable goes: this is how it stays.
            if *open {
                let ends = dr.ends(&self.things[*d].driver);
                let (word, number) = word_for(&ends.iter().filter(|x| x.takes == e.takes).collect::<Vec<_>>(), &kind, e);
                let mut o = if x.is_some() { json!({ "from": format!("{a}:{word}"), "to": says.1 }) } else { json!({ "from": says.0, "to": format!("{b}:{word}") }) };
                if number && !says.2 { o["kind"] = json!(kind) }
                named = Some(o);
            }
        }
        if kind.is_empty() { kind = [ha, hb].iter().find_map(|h| crate::papers::meant(h)).unwrap_or("").into() }
        Some(Joined { from, out, to, into, kind, named, ..Joined::default() })
    }

    /// What is still free on the modules of the lights.
    fn modules(&mut self, p: &Value) {
        let circuit = |e: &End, takes: bool| e.takes == takes && e.kinds.iter().any(|k| k.starts_with("PANEL_"));
        // Control4's own lights for modules, and what the plan has.
        let mut lights: Vec<String> = ["panel_dimmable_light.c4i", "panel_nondimmable_light.c4i", "panel_0-10V_light.c4i"].map(String::from).to_vec();
        for d in list(&p["devices"]) { let f = st(d, "driver"); if !lights.contains(&f) { lights.push(f) } }
        lights.retain(|f| self.dr.has(f) && self.dr.ends(f).iter().any(|e| circuit(e, true)));
        for t in &self.things {
            if t.driver.is_empty() { continue }
            if self.dr.xml(&t.driver).is_some_and(|x| x.child("capabilities").is_some_and(|c| crate::drivers::txt(c, "dimmer").eq_ignore_ascii_case("true"))) { self.out.dims.push(t.full.clone()) }
            let ends = self.dr.ends(&t.driver);
            let outs: Vec<&End> = ends.iter().filter(|e| circuit(e, false)).collect();
            if outs.is_empty() { continue }
            let free = outs.iter().enumerate().filter(|(_, e)| !self.links.contains_key(&(num(&t.parts[e.part]), e.id))).map(|(n, _)| n + 1).collect();
            let fits = lights.iter().filter(|f| self.dr.ends(f).iter().any(|e| circuit(e, true) && outs.iter().any(|o| e.kinds.iter().any(|k| o.is(k))))).cloned().collect();
            self.out.modules.push(Module { full: t.full.clone(), free, fits });
        }
    }

    /// What a room uses: what is watched, where its sound comes out, its thermostat.
    fn rooms(&mut self, p: &Value) {
        let Some(own) = self.dr.xml("roomdevice.c4i") else {
            if pairs(&p["rooms"]).next().is_some() { self.no("The room's own driver file, roomdevice.c4i, is not here".into()) }
            return;
        };
        for (room, uses) in pairs(&p["rooms"]) {
            let Some(place) = self.find(room, None, true) else { continue };
            let mut want: Vec<(&str, String)> = pairs(uses).map(|(k, v)| (k.as_str(), say(v))).collect();
            // A TV with its own speakers.
            // "watch sound": "" says that the picture has no sound here.
            want.retain(|w| !w.1.trim().is_empty());
            let said = want.len();
            if let (Some(tv), None) = (uses["watch"].as_str(), uses.get("watch sound")) { want.push(("watch sound", tv.into())) }
            for (at, (what, on)) in want.into_iter().enumerate() {
                let Some((_, ends)) = ROOM.iter().find(|r| r.0 == what) else {
                    self.no(format!("{room}: \"{what}\" is not something a room can have ({})", ROOM.map(|r| r.0).join(", ")));
                    continue;
                };
                let (name, h) = self.apart(&on, Some(room));
                let Some(d) = self.device(name, Some(room)) else {
                    // Its driver is still to come. The plan says it all the same.
                    if let (Some(from), true) = (self.whole(name, Some(room)), at < said) { self.out.joined.push(Joined { from, out: h.into(), to: self.things[place].full.clone(), into: what.to_string(), kind: ends[0].0.to_string(), room: true, ..Joined::default() }) }
                    continue;
                };
                let from = self.dr.ends(&self.things[d].driver);
                let mut first = true;
                for (kind, i) in *ends {
                    let Some(e) = hint(from.iter().filter(|e| !e.takes && e.is(kind)).collect(), h).first().copied() else {
                        if uses.get(what).is_some() && !matches!(*kind, "AUDIO_VOLUME" | "TEMPERATURE_CONTROL") { self.no(format!("{room}: {on} cannot be used to {what}")) }
                        continue;
                    };
                    let called = own.iter("connection").find(|c| txt(c, "id") == i.to_string()).and_then(|c| c.child_text("connectionname")).unwrap_or("").to_string();
                    let (giver, item) = (self.things[d].parts[e.part].clone(), self.things[place].parts[0].clone());
                    // Its volume and its sound come from the same place: that is one thing for a person.
                    if std::mem::take(&mut first) { self.out.joined.push(Joined { from: self.things[d].full.clone(), out: e.name.clone(), to: self.things[place].full.clone(), into: what.to_string(), kind: kind.to_string(), room: true, follows: if at < said { String::new() } else { "watch".into() }, ..Joined::default() }) }
                    self.link(&giver, e.id, &e.name, Taker { item, id: *i, name: called, kinds: vec![kind.to_string()] });
                }
            }
        }
    }

    // ---------------------------------------------------------------- lights, scenes, keypads

    /// The light part of a device.
    fn light(&mut self, text: &str, room: Option<&str>) -> Option<(String, usize)> {
        let d = self.device(text, room)?;
        let t = &self.things[d];
        match t.kinds.iter().position(|k| k == "light_v2.c4i") {
            Some(k) => Some((t.parts[k].clone(), d)),
            None => { let s = format!("{} is not a light", t.full); self.no(s); None }
        }
    }

    fn lighting_scenes(&mut self, p: &Value) {
        let plan = list(&p["scenes"]);
        if plan.is_empty() { return }
        for (n, s) in plan.iter().enumerate() {
            if self.scenes.insert(st(s, "name").to_lowercase(), n).is_some() { self.no(format!("Two scenes are called \"{}\"", st(s, "name"))) }
        }
        let mut scenes = vec![];
        for (n, s) in plan.iter().enumerate() {
            let ms = ((1000.0 * s["seconds"].as_f64().unwrap_or(0.75)).round() as i64).to_string();
            // The scene that the same key switches to next.
            let then = s["then"].as_str().map(|t| (t, self.scenes.get(&t.to_lowercase()).copied()));
            if let Some((t, None)) = then { self.no(format!("Scene {}: there is no scene called \"{t}\"", st(s, "name"))) }
            let next = then.and_then(|t| t.1).map_or("65535".into(), |n| n.to_string());
            let mut x = row("AdvScene", &[
                ("name", &st(s, "name")), ("track_mode", "0"), ("top_active_color", "0000ff"), ("top_inactive_color", "000000"), ("btm_active_color", "000000"), ("btm_inactive_color", "0000ff"),
                ("toggle_active_color", "0000ff"), ("toggle_inactive_color", "000000"), ("hold_rate_up", "5000"), ("hold_rate_down", "5000"), ("scene_id", &n.to_string()), ("toggle_id", &next),
                ("off_toggle_id", "65535"), ("user_defined", "False"), ("lock_loads", "False"),
            ]);
            let mut members = vec![];
            for (light, level) in pairs(&s["lights"]) {
                let Some((id, _)) = self.light(light, None) else { continue };
                let level = say(level);
                if !level.parse::<i64>().is_ok_and(|v| (0..=100).contains(&v)) { self.no(format!("Scene {}: {light} to \"{level}\" is not a level from 0 to 100", st(s, "name"))) }
                // Tracking 4: the scene is on while its lights have the levels of the scene. The other tracking numbers are not used then.
                let mut m = row("AdvSceneMember", &[
                    ("device_id", &id), ("track_level_tracking", "4"), ("track_level", "100"), ("track_color_x", "0"), ("track_color_y", "0"), ("track_color_mode", "0"), ("track_color_tracking", "0"),
                    ("flash", "False"), ("ignore_ramp", "False"),
                ]);
                // One light can take another time than the scene. One that is no longer in the scene is not asked.
                let ms = match pairs(&s["light seconds"]).find(|x| self.whole(x.0, None).is_some_and(|w| Some(w) == self.whole(light, None))) {
                    None => ms.clone(),
                    Some((_, v)) => { let own = say(v).parse::<f64>().ok().filter(|v| (0.0..=86_400.0).contains(v)); if own.is_none() { self.no(format!("Scene {}: {light} in \"{}\" is not a number of seconds", st(s, "name"), say(v))) } ((1000.0 * own.unwrap_or(0.75)).round() as i64).to_string() }
                };
                m.children.push(all("all_elements", vec![row("element", &[
                    ("delay", "0"), ("levelEnabled", "True"), ("levelRate", &ms), ("level", &level), ("levelPresetID", "0"), ("colorEnabled", "False"), ("colorRate", &ms), ("colorX", "0.380438"), ("colorY", "0.376746"),
                    ("colorMode", "0"), ("colorPresetID", "0"), ("colorPresetOrigin", "0"),
                ])]));
                members.push(m);
            }
            x.children.push(all("all_members", members));
            scenes.push(x);
        }
        let agent = self.agents[LIGHTING];
        self.items[agent].state = all("State", vec![all("all_scenes", scenes), Element::new("all_off_toggle_scenes")]).to_xml();
    }

    /// Where a keypad button is tied to a light: on the device or on its light part, whichever the driver file says.
    fn light_button(&mut self, light: &str, room: &str, end: &str) -> Option<(String, i64, String, String)> {
        let (_, d) = self.light(light, Some(room))?;
        let ends = self.dr.ends(&self.things[d].driver);
        match ends.iter().find(|e| e.name == end && e.is("BUTTON_LINK")) {
            Some(e) => Some((self.things[d].parts[e.part].clone(), e.id, e.name.clone(), self.things[d].full.clone())),
            None => { let s = format!("{}: its driver has no connection for a keypad button", self.things[d].full); self.no(s); None }
        }
    }

    /// Buttons are numbered by their top slot, or by the number the plan gives them (some makers count from 1). Button n is connected at 300 + 3n. Scene n is connected at 3n+1 (on), 3n+2
    /// (off) and 3n+3 (toggle): asked of the controller, which calls them "Scene Goodnight Top Button Link" and so on.
    fn keypads(&mut self, p: &Value) {
        for (keypad, keys) in pairs(&p["keypads"]) {
            let Some(d) = self.device(keypad, None) else { self.waiting_keypad(p, keypad, keys); continue };
            let t = &self.things[d];
            let (room, full, driver) = (t.room.clone(), t.full.clone(), t.driver.to_lowercase());
            let Some(me) = t.kinds.iter().position(|k| k == "keypad_proxy.c4i").map(|k| t.parts[k].clone()) else { self.no(format!("{keypad} is not a keypad")); continue };
            // The number of "Follow the connection" and of "Push and release": the wired lux brings its own list (1, 3, 4).
            let (follow, push) = if driver.contains("lux_wired") { ("1", "3") } else { ("0", "2") };
            let (mut places, mut taken, mut buttons) = (0i64, 0i64, vec![]);
            let mut pad = Pad { thing: d, buttons: vec![] };
            // Which places are taken, by whom. Two keys on one place are one key less in the house.
            let mut stand: Vec<(i64, i64, String, bool)> = vec![];
            for (at, b) in list(keys).iter().enumerate() {
                let slot = b["number"].as_i64().unwrap_or(places);
                let (size, name) = (b["size"].as_i64().unwrap_or(1).max(1), or(b, "name", &format!("Button {}", places + 1)));
                if let Some(why) = c4_area_system::engraving_problem(&st(b, "engraving"), "4", if size > 1 { "lines" } else { "line" }) {
                    if why.starts_with("Probably") { self.out.guessed.push(format!("{full}, {name}: \"{}\" is probably too long for the button", st(b, "engraving"))) } else { self.no(format!("{full}, {name}: {why}")) }
                }
                let (mut to, mut waits) = (None, None);
                for (how, end) in [("on", "Top Button Link"), ("off", "Bottom Button Link"), ("toggle", "Toggle Button Link")] {
                    let Some(l) = b[how].as_str() else { continue };
                    to = self.light_button(l, &room, end);
                    // The driver of the light is still to come.
                    if to.is_none() { waits = self.whole(l, Some(&room)).filter(|f| self.away.contains_key(f)) }
                    if let Some(f) = &waits { self.out.joined.push(switches(&full, &name, f, LIGHT_DOES.iter().find(|x| x.0 == how).map_or("Toggle", |x| x.1), keypad, at)) }
                }
                for (how, i, side) in [("scene", 1, "Top"), ("scene off", 2, "Bottom"), ("scene toggle", 3, "Toggle")] {
                    let Some(s) = b[how].as_str() else { continue };
                    match self.scenes.get(&s.to_lowercase()) {
                        Some(n) => {
                            let scene = format!("Scene {}", st(&p["scenes"][*n], "name"));
                            to = Some((self.items[self.agents[LIGHTING]].id.clone(), 3 * *n as i64 + i, format!("{scene} {side} Button Link"), scene));
                        }
                        None => self.no(format!("{keypad}: there is no scene called \"{s}\"")),
                    }
                }
                let led = if to.is_some() { follow } else { push };
                pad.buttons.push((name.clone(), size, to.is_some() || waits.is_some(), !b["do"].is_null()));
                if let Some((giver, id, called, whose)) = to {
                    let scene = SCENE_DOES.iter().any(|h| b[h.0].is_string());
                    let into = if called.contains("Top") { "On" } else if called.contains("Bottom") { "Off" } else { "Toggle" };
                    self.out.joined.push(Joined { from: full.clone(), out: name.clone(), to: whose, into: into.into(), kind: "BUTTON_LINK".into(), keypad: keypad.clone(), button: Some(at), scene, ..Joined::default() });
                    self.link(&giver, id, &called, Taker { item: me.clone(), id: 300 + 3 * slot, name: format!("{name} Button Link"), kinds: vec!["BUTTON_LINK".into()] });
                }
                let (on, off) = (or(b, "on color", "0000ff"), or(b, "off color", "000000"));
                buttons.push(row("KEYPAD_BUTTON_INFO", &[
                    ("BUTTON_ID", &slot.to_string()), ("NAME", &name), ("ENGRAVING", &crate::house::stored(&st(b, "engraving"))), ("LED_BEHAVIOR", led), ("ON_COLOR", &on), ("OFF_COLOR", &off), ("CURRENT_COLOR", &off),
                    ("BUTTON_BEHAVIOR", "3"), ("SLOTS", &size.to_string()), ("BINDING", "True"), ("LOCK_COLORS", "False"), ("ORDER_BLANK_BUTTON", "False"),
                ]));
                self.keys.insert((d, name.to_lowercase()), (me.clone(), slot));
                if !b["do"].is_null() { self.scripts.push(serde_json::json!({ "when": { "key": name, "on": full, "is": or(b, "when", "pressed") }, "do": b["do"], "room": room })) }
                // Only a house has that already, and it stays as it is there.
                let shares = b["shares place"] == true;
                for (from, end, other, too) in &stand {
                    let at = slot.max(*from);
                    if at >= (slot + size).min(*end) { continue }
                    let both = format!("{full}: the keys \"{other}\" and \"{name}\" are both on place {at}");
                    if shares || *too { self.out.guessed.push(format!("{both}, as in the house this plan was made from")) } else { self.no(format!("{both}. Give one of them another \"number\"")) }
                }
                stand.push((slot, slot + size, name, shares));
                places = slot + size;
                if !shares { taken += size }
            }
            if taken > 6 && (driver.starts_with("control4_") || driver.starts_with("combo_")) { self.no(format!("{full}: its keys take {taken} places, and it has 6")) }
            let mut s = row("State", &[("FINISH", "0"), ("ENGRAVING_ALIGNMENT", "0"), ("TEXT_SIZE", "4"), ("UP_DOWN_BEHAVIOR", "0")]);
            s.children.push(all("BUTTON_LIST_INFO", buttons));
            let n = self.items.iter().position(|i| i.id == me).expect("a part of a device");
            self.items[n].state = s.to_xml();
            self.pads.push(pad);
        }
    }

    /// A keypad whose driver is still to come: what the plan says about its buttons.
    fn waiting_keypad(&mut self, p: &Value, keypad: &str, keys: &Value) {
        let Some(full) = self.whole(keypad, None) else { return };
        let Some(room) = self.away.get(&full).cloned() else { return };
        for (at, b) in list(keys).iter().enumerate() {
            let name = or(b, "name", &format!("Button {}", at + 1));
            let light = LIGHT_DOES.iter().find_map(|(how, word)| Some((self.whole(b[*how].as_str()?, Some(&room))?, *word, false)));
            let scene = || SCENE_DOES.iter().find_map(|(how, word)| { let s = b[*how].as_str()?; list(&p["scenes"]).iter().find(|x| st(x, "name").eq_ignore_ascii_case(s)).map(|x| (format!("Scene {}", st(x, "name")), *word, true)) });
            if let Some((to, word, scene)) = light.or_else(scene) { self.out.joined.push(Joined { scene, ..switches(&full, &name, &to, word, keypad, at) }) }
        }
    }

    /// Where a line can begin or stop: the ends of every device that a person joins with a cable, what a room can use, and the buttons of the keypads. All by the names that `joined` uses.
    fn plugs(&mut self) {
        let dr = self.dr;
        let button = || vec!["BUTTON_LINK".to_string()];
        let lined = |at: &str, name: &str, gives: bool, room: bool| self.out.joined.iter().any(|j| if gives { j.from == at && j.out == name } else { j.to == at && j.into == name && j.room == room });
        let rooms = dr.has("roomdevice.c4i");
        let mut out = vec![];
        for (n, t) in self.things.iter().enumerate() {
            if t.place {
                // What it could watch and listen to: one line each.
                if self.items[t.item].kind == 8 && rooms {
                    let all = ROOM.iter().map(|(word, kinds)| Plug { name: word.to_string(), gives: false, kinds: vec![kinds[0].0.to_string()], free: !lined(&t.full, word, false, true), one: true, button: None, steps: false, write: String::new() }).collect();
                    out.push(Plugs { at: t.full.clone(), room: true, all });
                }
                continue;
            }
            let light = t.kinds.iter().any(|k| k == "light_v2.c4i");
            let mut all: Vec<Plug> = vec![];
            for e in dr.ends(&t.driver).iter() {
                let taken = if e.takes { self.used.contains(&(n, e.part, e.id)) } else { t.parts.get(e.part).is_some_and(|i| self.links.contains_key(&(num(i), e.id))) };
                if e.is("BUTTON_LINK") {
                    // Where a button switches a light. Any number of buttons can do the same.
                    let word = match e.name.as_str() { "Toggle Button Link" => "Toggle", "Top Button Link" => "On", "Bottom Button Link" => "Off", _ => continue };
                    if light && !e.takes { all.push(Plug { name: word.into(), gives: false, kinds: button(), free: !taken, one: false, button: None, steps: false, write: String::new() }) }
                    continue;
                }
                let kinds: Vec<String> = e.kinds.iter().filter(|k| crate::papers::pulled(k).is_some() || !e.takes && ROOM.iter().any(|r| r.1[0].0 == k.as_str())).cloned().collect();
                if kinds.is_empty() { continue }
                let line = lined(&t.full, &e.name, !e.takes, false);
                // Taken without a line: it holds on to its own part. Nothing for a person to join.
                if (taken || e.hidden) && !line { continue }
                // Two of the same name are one for a person: the writer takes the first that is free.
                match all.iter_mut().find(|x| x.gives != e.takes && x.name == e.name) {
                    Some(x) => { for k in kinds { if !x.kinds.contains(&k) { x.kinds.push(k) } } x.free |= !taken }
                    None => all.push(Plug { name: e.name.clone(), gives: !e.takes, kinds, free: !taken && !line, one: e.takes, button: None, steps: false, write: String::new() }),
                }
            }
            // A button mostly toggles.
            all.sort_by_key(|x| match (x.kinds[0] == "BUTTON_LINK", x.name.as_str()) { (true, "Toggle") => 0, (true, "On") => 1, (true, _) => 2, _ => 3 });
            if t.kinds.iter().any(|k| k == "keypad_proxy.c4i") {
                let pad = self.pads.iter().find(|x| x.thing == n);
                let (mut places, mut tall) = (0, false);
                for (i, (name, size, tied, steps)) in pad.map_or(&[][..], |x| &x.buttons[..]).iter().enumerate() {
                    (places, tall) = (places + size, tall || *size > 1);
                    // One with steps of its own does something already: it stands there, and no line goes to it.
                    let busy = *steps && !*tied;
                    all.push(Plug { name: name.clone(), gives: true, kinds: button(), free: !*tied && !busy, one: true, button: Some(i), steps: busy, write: String::new() });
                }
                // One more fits while a place is free, or a tall button can give one away.
                let ours = pad.is_some() || OUR_KEYPADS.iter().any(|s| t.driver.to_lowercase().starts_with(s));
                if ours && (places < 6 || tall) { all.push(Plug { name: NEW_BUTTON.into(), gives: true, kinds: button(), free: true, one: true, button: None, steps: false, write: String::new() }) }
            }
            if !all.is_empty() { out.push(Plugs { at: t.full.clone(), room: false, all }) }
        }
        // Speakers have no driver, and their wire is pulled all the same.
        for (full, kind) in &self.plain {
            if kind.contains("speaker") || kind.contains("sub") { out.push(Plugs { at: full.clone(), room: false, all: vec![Plug { name: String::new(), gives: false, kinds: vec!["SPEAKER".into()], free: !lined(full, "", false, false), one: false, button: None, steps: false, write: String::new() }] }) }
        }
        for x in &mut out { for e in &mut x.all { e.write = e.name.clone() } }
        for (at, all) in self.out.ports.ends() { match out.iter_mut().find(|x: &&mut Plugs| !x.room && x.at == at) { Some(x) => x.all.extend(all), None => out.push(Plugs { at, room: false, all }) } }
        out.sort_by(|a, b| a.at.cmp(&b.at));
        self.out.plugs = out;
    }

    // ---------------------------------------------------------------- variables, schedules, scripts

    fn variables(&mut self, p: &Value) {
        for v in list(&p["variables"]) {
            let (name, kind) = (st(v, "name"), or(v, "kind", "number"));
            let Some(kind) = Kind::of(&kind) else { self.no(format!("Variable {name}: \"{kind}\" is not one of text, number, decimal, yes/no")); continue };
            self.last += 1;
            let (id, value) = (self.last.to_string(), kind.value(&or(v, "value", if kind == Kind::Text { "" } else { "0" })));
            if self.vars.insert(name.to_lowercase(), (id.clone(), kind)).is_some() { self.no(format!("Two variables are called \"{name}\"")) }
            self.var_list.push(attrs(el("variable", value), &[("deviceid", VARIABLES), ("variableid", &id), ("name", &name), ("type", kind.code()), ("readonly", "0"), ("hidden", "0"), ("description", &st(v, "note"))]));
        }
    }

    fn var(&mut self, name: &str) -> (String, Kind) {
        if let Some(v) = self.vars.get(&name.to_lowercase()) { return v.clone() }
        self.no(format!("There is no variable called \"{name}\""));
        ("0".into(), Kind::Number)
    }

    /// `{"at": "19:30" or "sunset", "minutes": -10, "days": "every day" | "weekdays" | "weekends" | ["Mon", "Sat"]}`
    fn time(&mut self, s: &Value) -> ScheduleEntry {
        let (name, at) = (st(s, "name"), st(s, "at").to_lowercase());
        // It counts from the day the project is written. Every day has no days of its own.
        let day: Vec<i64> = self.stamp.now.split(['-', 'T']).take(3).filter_map(|n| n.parse().ok()).collect();
        let mut e = ScheduleEntry { daymask: 0, ..ScheduleEntry::new(&name) };
        if let [y, m, d] = day[..] { e.start_date = (d, m, y) }
        let clock = at.split_once(':').and_then(|(h, m)| Some((h.parse::<i64>().ok()?, m.parse::<i64>().ok().filter(|_| m.len() == 2)?))).filter(|(h, m)| (0..24).contains(h) && (0..60).contains(m));
        match (clock, at.as_str()) {
            (Some((h, m)), _) => (e.offset, e.offset_minutes) = (payload::SCHED_CLOCK, 60 * h + m),
            (_, "sunset" | "sunrise") => (e.offset, e.offset_minutes) = (if at == "sunset" { payload::SCHED_SUNSET } else { payload::SCHED_SUNRISE }, s["minutes"].as_i64().unwrap_or(0)),
            _ => self.no(format!("Schedule {name}: \"{}\" is not a time like 19:30, sunset or sunrise", st(s, "at"))),
        }
        let days = self.days(&s["days"], &format!("Schedule {name}"));
        if days.len() == 7 { return e }
        (e.frequency, e.daymask) = (payload::SCHED_WEEKLY, days.iter().fold(0, |m, d| m | 1 << d));
        e
    }

    /// The days of the week, Sunday first. Nothing said means every day.
    fn days(&mut self, v: &Value, about: &str) -> Vec<usize> {
        let days: Vec<String> = match v {
            Value::Null => return (0..7).collect(),
            Value::Array(v) => v.iter().map(say).collect(),
            v => match say(v).to_lowercase().as_str() { "every day" => return (0..7).collect(), "weekdays" => return (1..6).collect(), "weekends" => return vec![0, 6], one => vec![one.to_string()] },
        };
        let mut out = vec![];
        for d in days {
            match DAYS.iter().position(|x| d.to_lowercase().starts_with(x)) { Some(n) => if !out.contains(&n) { out.push(n) }, None => self.no(format!("{about}: \"{d}\" is not a day")) }
        }
        out
    }

    fn schedules(&mut self, p: &Value) {
        let mut entries = vec![];
        for (n, s) in list(&p["schedules"]).iter().enumerate() {
            let mut e = self.time(s);
            e.event_id = n as i64 + 1;
            entries.push(Element::parse(&e.to_xml()).expect("our own text"));
            self.sched.insert(st(s, "name").to_lowercase(), n + 1);
            if !s["do"].is_null() { self.scripts.push(serde_json::json!({ "when": { "schedule": st(s, "name") }, "do": s["do"] })) }
        }
        if entries.is_empty() { return }
        let by_sun = list(&p["schedules"]).iter().any(|s| matches!(st(s, "at").to_lowercase().as_str(), "sunset" | "sunrise"));
        if by_sun && ["latitude", "longitude"].iter().any(|k| st(p, k).trim().parse::<f64>().is_err()) { self.no("A schedule goes by sunrise or sunset: give the house its latitude and longitude (the town is close enough)".into()) }
        let agent = self.agents["control4_agent_scheduler.c4i"];
        self.items[agent].values = vec![("current_id", entries.len().to_string()), ("entry_data", all("entries", entries).to_xml())];
    }

    /// The house so far, the way a controller describes one, with what the driver files say each thing can do.
    fn picture(&self, n: usize, above: Option<&Element>) -> Element {
        let i = &self.items[n];
        let mut e = row("item", &[("id", &i.id), ("name", &i.name), ("type", &i.kind.to_string())]);
        e.children.push(row("itemdata", &[("config_data_file", &i.driver)]));
        if !i.state.is_empty() { e.children.push(el("state", &i.state)) }
        let file = if matches!(i.kind, 6 | 7 | 9) { self.dr.xml(&i.driver) } else { None };
        let mut can = None;
        if let Some(x) = file.as_deref() {
            let lists = ["commands", "events", "conditionals"];
            let mut d = all("devicedata", ["control", "connections"].iter().chain(&lists).filter_map(|k| x.child(k).cloned()).collect());
            if let Some(c) = x.child("config") { d.children.push(all("config", lists.iter().filter_map(|k| c.child(k).cloned()).collect())) }
            can = x.child("capabilities");
            // A part has its own file, and the abilities of the device it belongs to.
            d.children.extend(above.or(can).cloned());
            e.children.push(d);
        }
        if !i.inside.is_empty() { e.children.push(all("subitems", i.inside.iter().map(|&k| self.picture(k, if i.kind == 6 { can } else { None })).collect())) }
        e
    }

    /// The editor, for this house.
    fn editor(&self, p: &Value) -> Result<Planned, String> {
        let house = all("c4soap", vec![all("systemitems", vec![self.picture(0, None)])]).to_xml();
        let vars = self.var_list.iter().map(|v| {
            let at = |k: &str| v.attr(k).unwrap_or("").to_string();
            Variable { device_id: num(VARIABLES) as i64, variable_id: num(&at("variableid")) as i64, name: at("name"), var_type: num(&at("type")) as i64, readonly: false, hidden: false, description: String::new(), value: v.text.clone() }
        }).collect();
        let named = |k: &str, first: i64| list(&p[k]).iter().enumerate().map(|(n, s)| (n as i64 + first, st(s, "name"))).collect();
        Planned::new(house, vars, named("scenes", 0), named("schedules", 1), or(p, "scale", "FAHRENHEIT") == "FAHRENHEIT").map(|e| e.holding(self.lists())).map_err(|e| e.message)
    }

    /// The items a device is made of, its parts first.
    fn ids(&self, d: usize) -> Vec<i64> {
        let v = &self.things[d].parts;
        v[1..].iter().chain(&v[..1]).map(|i| num(i) as i64).collect()
    }

    /// What starts a script: item and event.
    fn when(&mut self, w: &Value, ed: &Planned) -> Option<(String, String)> {
        if let Some(v) = w["variable"].as_str() { return Some((VARIABLES.into(), self.var(v).0)) }
        if let Ok(on) = self.agent_when(w) { return on }
        if let Some(s) = w["schedule"].as_str() {
            let Some(n) = self.sched.get(&s.to_lowercase()) else { self.no(format!("There is no schedule called \"{s}\"")); return None };
            return Some((SCHEDULER.into(), n.to_string()));
        }
        if !w["key"].is_null() {
            let k = st(w, "key");
            let (on, is) = (st(w, "on"), or(w, "is", "pressed"));
            let d = self.device(&on, None)?;
            let key = self.keys.get(&(d, k.to_lowercase())).cloned().or_else(|| {
                // By its own number, for a keypad whose driver brings its keys itself.
                let t = &self.things[d];
                let part = t.kinds.iter().position(|k| k == "keypad_proxy.c4i")?;
                Some((t.parts[part].clone(), k.parse().ok()?))
            });
            let (Some((id, slot)), Some(what)) = (key, KEY_IS.iter().position(|x| *x == is)) else {
                self.no(format!("{on} has no key \"{k}\" that can be {is}"));
                return None;
            };
            return Some((id, (5000 + 100 * slot + what as i64).to_string()));
        }
        let (called, items, event) = if let Some(s) = w["scene"].as_str() {
            if !self.scenes.contains_key(&s.to_lowercase()) { self.no(format!("There is no scene called \"{s}\"")); return None }
            let is = match or(w, "is", "active").as_str() { "active" => "becomes active", "inactive" => "becomes inactive", _ => "is invoked" };
            (s.to_string(), vec![num(&self.items[self.agents[LIGHTING]].id) as i64], format!("Lighting Scene \"{s}\" {is}"))
        } else if let Some(r) = w["room"].as_str() {
            let r = self.find(r, None, true)?;
            (self.things[r].full.clone(), self.ids(r), st(w, "event"))
        } else if let Some(name) = w["device"].as_str() {
            let d = self.device(name, None)?;
            (self.things[d].full.clone(), self.ids(d), st(w, "event"))
        } else { self.no(format!("A script starts with a variable, a schedule, a key, a scene, a room, a device, a timer, a button, a wake up, an announcement or a media scene, not with {w}")); return None };
        match ed.event(&items, &event) {
            Ok((item, event)) => Some((item.to_string(), event.to_string())),
            Err(has) => { self.no(format!("{called} has no event \"{event}\"{}", has_list(&has))); None }
        }
    }

    fn all_scripts(&mut self, p: &Value) {
        let scripts = std::mem::take(&mut self.scripts);
        if scripts.is_empty() { return }
        let ed = match self.editor(p) { Ok(e) => e, Err(e) => { self.no(format!("The scripts cannot be written: {e}")); return } };
        let mut by: Vec<((String, String), Vec<&Value>)> = vec![];
        for s in &scripts {
            // Its steps are looked at all the same, so that everything wrong is said at once.
            let Some(on) = self.when(&s["when"], &ed) else { self.steps(&s["do"], s["room"].as_str(), &ed); continue };
            match by.iter_mut().find(|b| b.0 == on) { Some(b) => b.1.push(s), None => by.push((on, vec![s])) }
        }
        for ((device, event), scripts) in by {
            self.line = -1;
            let mut top = self.code("0", 1, "", None);
            for s in scripts {
                let mut lines = vec![];
                if let Some(n) = s["note"].as_str() { lines.extend(self.put("A note", ed.line(0, None, "flow.comment", &json!({ "text": n }), false))) }
                lines.extend(self.steps(&s["do"], s["room"].as_str(), &ed));
                child(&mut top, "subitems").children.extend(lines);
            }
            self.events.push(all("event", vec![el("deviceid", device), el("eventid", event), top]));
        }
    }

    /// One line of a script: 1 do, 2 if, 3 while, 4 else, 5 note, 6 and/or.
    fn code(&mut self, device: &str, kind: u8, display: &str, what: Option<Element>) -> Element {
        self.line += 1;
        let mut c = row("codeitem", &[("id", &self.line.to_string()), ("device", device), ("type", &kind.to_string()), ("display", display)]);
        c.children.push(all("cmdcond", what.into_iter().collect()));
        if kind == 2 { c.children.push(Element::new("expression")) }
        c.children.extend([Element::new("subitems"), el("creator", 0), Element::new("creatorstate"), el("enabled", "True")]);
        c
    }
    /// A line the editor made, or what is wrong with it.
    fn put(&mut self, about: &str, m: Result<Made, String>) -> Option<Element> {
        match m { Ok(m) => Some(self.code(&m.device.to_string(), m.kind as u8, &m.display, m.what)), Err(e) => { self.no(format!("{about}: {e}")); None } }
    }

    /// `{"Away": "yes", "Guests": ">= 3"}` is And, a list of them is Or.
    fn test(&mut self, v: &Value, again: bool, room: Option<&str>, ed: &Planned) -> Option<Element> {
        let one = std::slice::from_ref(v);
        let groups: &[Value] = v.as_array().map_or(one, Vec::as_slice);
        let mut all_: Vec<(&str, Made)> = vec![];
        let mut asked = 0;
        for (g, t) in groups.iter().enumerate() {
            for (k, (name, v)) in pairs(t).enumerate() {
                asked += 1;
                match self.condition(name, v, again, room, ed) {
                    Ok(m) => all_.push((if k > 0 { "AND" } else if g > 0 { "OR" } else { "" }, m)),
                    Err(e) => if !e.is_empty() { self.no(e) },
                }
            }
        }
        if asked == 0 { self.no("An \"if\" needs something to look at, for example {\"Away\": \"yes\"}".into()) }
        if again && asked > 1 { self.no("A while can only have one condition".into()); return None }
        if all_.len() < asked.max(1) { return None }
        let mut it = all_.into_iter();
        let mut line = self.put("", Ok(it.next()?.1))?;
        for (join, m) in it {
            let more = [self.code(SYSTEM, 6, join, None), self.put("", Ok(m.joined()))?];
            child(&mut line, "expression").children.extend(more);
        }
        Some(line)
    }

    /// One condition: a variable, the time, a device or a room. An empty complaint has been made already.
    fn condition(&mut self, name: &str, v: &Value, again: bool, room: Option<&str>, ed: &Planned) -> Result<Made, String> {
        let agent = num(VARIABLES) as i64;
        if let Some((id, kind)) = self.vars.get(&name.to_lowercase()).cloned() {
            let id = Some(num(&id) as i64);
            if let Some(other) = v["variable"].as_str() {
                let source = format!("{VARIABLES},{}", self.var(other).0);
                return ed.line(agent, id, "var.cmp", &json!({ "op": op(&or(v, "is", "=")), "source": source }), again).map_err(|e| format!("{name}: {e}"));
            }
            let v = say(v);
            let (sign, value) = OPS.iter().find_map(|o| v.strip_prefix(o.0).map(|r| (o.1, r.trim().to_string()))).unwrap_or(("==", v.trim().to_string()));
            // Yes/no only knows "is": "is not yes" is "is no".
            if kind == Kind::YesNo {
                let on = kind.value(&value) == "1";
                let want = match sign { "==" => on, "!=" => !on, _ => return Err(format!("{name} {v}: yes/no cannot be larger or smaller")) };
                return ed.line(agent, id, "var.is", &json!({ "value": want as i64 }), again).map_err(|e| format!("{name}: {e}"));
            }
            return ed.line(agent, id, "var.is", &json!({ "op": sign, "value": value }), again).map_err(|e| format!("{name} {v}: {e}"));
        }
        let low = name.to_lowercase();
        if matches!(low.as_str(), "time" | "day" | "month" | "date") && !self.names.contains_key(&low) {
            let (key, values) = calendar(&low, v).ok_or_else(|| format!("{name}: \"{}\" is not something the calendar knows. See help", say(v)))?;
            return ed.line(num(SCHEDULER) as i64, None, key, &values, again).map_err(|e| format!("{name}: {e}"));
        }
        // A room, unless a device in this room is called the same.
        let is = |w: &Self, t: &str, place: bool| w.names.get(&t.to_lowercase()).is_some_and(|l| l.iter().any(|&n| w.things[n].place == place));
        let near = room.is_some_and(|r| is(self, &format!("{r}/{name}"), false));
        if !near && [format!("{}/{low}", room.unwrap_or("").to_lowercase()), low].iter().any(|k| self.absent.contains_key(k)) { return Err(String::new()) }
        if !near && !is(self, name, false) && !is(self, name, true) { return self.agent_is(name, v, again, ed).unwrap_or_else(|| Err(format!("There is no variable, device, room, timer or scene called \"{name}\""))) }
        let Some(n) = (if near || is(self, name, false) { self.device(name, room) } else { self.find(name, None, true) }) else { return Err(String::new()) };
        let (words, values) = if v.is_object() { (st(v, "is"), &v["with"]) } else if let Some(b) = v.as_bool() { ((if b { "on" } else { "off" }).to_string(), &Value::Null) } else { (say(v), &Value::Null) };
        ed.condition(&self.ids(n), &words, values, again).map_err(|e| match e {
            Miss::Wrong(e) => format!("{name} {words}: {e}"),
            Miss::Unknown(has) => format!("{name} has no condition \"{words}\"{}", has_list(&has)),
        })
    }

    fn steps(&mut self, steps: &Value, room: Option<&str>, ed: &Planned) -> Vec<Element> {
        let mut out = vec![];
        for s in list(steps) {
            let has = |k: &str| !s[k].is_null();
            let none = Value::Null;
            if has("if") || has("while") {
                let (k, then) = if has("if") { ("if", "then") } else { ("while", "do") };
                let l = self.test(&s[k], k == "while", room, ed);
                let inside = self.steps(&s[then], room, ed);
                let Some(mut l) = l else { continue };
                child(&mut l, "subitems").children = inside;
                out.push(l);
                if has("else") {
                    let Some(mut l) = self.put("else", ed.line(0, None, "flow.else", &none, false)) else { continue };
                    child(&mut l, "subitems").children = self.steps(&s["else"], room, ed);
                    out.push(l);
                }
                continue;
            }
            let of_agent = self.agent_step(s, ed);
            let (about, made) = if let Ok(m) = of_agent { let Some(m) = m else { continue }; m }
            else if has("note") { ("A note".to_string(), ed.line(0, None, "flow.comment", &json!({ "text": st(s, "note") }), false)) }
            else if has("stop") { ("Stop".into(), ed.line(0, None, "flow.stop", &none, false)) }
            else if has("leave loop") { ("Leave the loop".into(), ed.line(0, None, "flow.break", &none, false)) }
            else if has("wait") {
                let Some(sec) = say(&s["wait"]).parse::<f64>().ok().filter(|v| *v >= 0.0) else { self.no(format!("\"wait\": {} is not a number of seconds", s["wait"])); continue };
                let ms = (1000.0 * sec).round() as i64;
                // The largest unit without a rest, as somebody would type it.
                let (n, unit) = [(3_600_000, "hours"), (60_000, "minutes"), (1000, "seconds")].into_iter().find(|u| ms > 0 && ms % u.0 == 0).map_or((ms, "milliseconds"), |u| (ms / u.0, u.1));
                ("Wait".into(), ed.line(0, None, "flow.delay", &json!({ "amount": n, "unit": unit }), false))
            } else if has("set") { let name = st(s, "set"); let m = self.set(&name, s, ed); (format!("Set {name}"), m) }
            else if has("light") {
                let Some((id, _)) = self.light(&st(s, "light"), room) else { continue };
                let (id, to) = (num(&id) as i64, or(s, "to", "on"));
                let level = to.trim_end_matches('%').parse::<i64>().ok();
                (format!("Light {}", st(s, "light")), if has("warmth") { ed.line(id, None, "light.cct", &json!({ "kelvin": s["warmth"] }), false) }
                else if let Some(level) = level {
                    // As fast as the light always goes, or in the time the plan gives.
                    match s["seconds"].as_f64().map(|t| (1000.0 * t).round() as i64) {
                        None => ed.line(id, None, "light.set", &json!({ "percent": level }), false),
                        Some(ms) => ed.line(id, None, "light.ramp", &if ms % 1000 == 0 { json!({ "percent": level, "time": ms / 1000, "unit": "Seconds" }) } else { json!({ "percent": level, "time": ms, "unit": "Milliseconds" }) }, false),
                    }
                } else if matches!(to.as_str(), "on" | "off" | "toggle") { ed.command(&[id], &to, &none).map_err(|e| missing(&to, e)) }
                else { Err(format!("\"{to}\" is not on, off, toggle or a level from 0 to 100")) })
            } else if has("scene") {
                let (name, to) = (st(s, "scene"), or(s, "to", "on"));
                let Some(n) = self.scenes.get(&name.to_lowercase()).copied() else { self.no(format!("There is no scene called \"{name}\"")); continue };
                let agent = num(&self.items[self.agents[LIGHTING]].id) as i64;
                let key = match to.as_str() { "on" => "scene.ACTIVATE_SCENE", "off" => "scene.DEACTIVATE_SCENE", "toggle" => "scene.TOGGLE_SCENE", _ => { self.no(format!("Scene {name}: \"{to}\" is not on, off or toggle")); continue } };
                (format!("Scene {name}"), ed.line(agent, None, key, &json!({ "scene": n }), false))
            } else if has("room off") || has("room") {
                let name = st(s, if has("room") { "room" } else { "room off" });
                let Some(p) = self.find(&name, None, true) else { continue };
                let id = num(&self.things[p].parts[0]) as i64;
                let pick = if has("watch") { Some(("room.video", st(s, "watch"))) } else if has("listen") { Some(("room.audio", st(s, "listen"))) } else { None };
                (name.clone(), if let Some((key, d)) = pick {
                    let Some(d) = self.device(&d, Some(&name)) else { continue };
                    ed.line(id, None, key, &json!({ "device": self.ids(d)[0] }), false)
                } else if has("press") { ed.press(id, &st(s, "press")).map_err(|e| missing(&st(s, "press"), e)) }
                else if has("room") && !matches!(s["to"].as_str(), Some("off")) { Err("what should the room do? Use \"watch\", \"listen\", \"press\" or \"to\": \"off\"".into()) }
                else { ed.line(id, None, "room.off", &none, false) })
            } else if has("device") {
                let Some(d) = self.device(&st(s, "device"), room) else { continue };
                let (full, c) = (self.things[d].full.clone(), st(s, "command"));
                if c.is_empty() { self.no(format!("{full}: which command?")); continue }
                match ed.command(&self.ids(d), &c, &s["with"]) {
                    // A command by its own name goes out even when no file explains it: many drivers take more than they say.
                    Err(Miss::Unknown(_)) if c.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') => {
                        self.out.guessed.push(format!("{full}: {c} is sent just as the plan has it. No driver file says what it does"));
                        let l = self.as_written(d, &c, &s["with"]);
                        out.push(l);
                        continue;
                    }
                    m => (full, m.map_err(|e| missing(&c, e))),
                }
            } else { self.no(format!("A step I do not know: {}", s.to_string().chars().take(80).collect::<String>())); continue };
            out.extend(self.put(&about, made));
        }
        out
    }

    /// `{"set": "Guests", "to": 3}`, "add", "take away", "times", "divided by", "random"; with a value or `{"variable": "Other"}`.
    fn set(&mut self, name: &str, s: &Value, ed: &Planned) -> Result<Made, String> {
        let (id, kind) = self.var(name);
        let (agent, id) = (num(VARIABLES) as i64, Some(num(&id) as i64));
        if let [from, to] = list(&s["random"]) { return ed.line(agent, id, "var.random", &json!({ "min": from, "max": to }), false) }
        let Some((word, sign)) = [("to", "="), ("add", "+"), ("take away", "-"), ("times", "*"), ("divided by", "/")].into_iter().find(|x| !s[x.0].is_null()) else { return Err("to what? Use \"to\", \"add\", \"take away\", \"times\", \"divided by\" or \"random\"".into()) };
        if let Some(other) = s[word]["variable"].as_str() {
            let source = format!("{VARIABLES},{}", self.var(other).0);
            return ed.line(agent, id, if sign == "=" { "var.copy" } else { "var.mathvar" }, &json!({ "op": sign, "source": source }), false);
        }
        let v = st(s, word);
        let (key, value) = match (sign, kind) {
            ("=", Kind::YesNo) if v.eq_ignore_ascii_case("toggle") => ("var.toggle", Value::Null),
            ("=", Kind::YesNo) => ("var.set", json!(kind.value(&v))),
            (_, Kind::YesNo) => return Err("only numbers can be added and taken away".into()),
            ("=", _) => ("var.set", json!(v)),
            ("+", Kind::Text) => ("var.append", json!(v)),
            (_, Kind::Text) => return Err("text can only be set or added to".into()),
            ("+", _) => ("var.add", json!(v)),
            _ => ("var.math", json!(v)),
        };
        ed.line(agent, id, key, &json!({ "op": sign, "value": value }), false).map_err(|e| if e.contains("\"value\"") { format!("\"{v}\" is not a number") } else { e })
    }

    /// A command no file explains, to the first part of a device.
    fn as_written(&mut self, d: usize, name: &str, with: &Value) -> Element {
        let id = self.ids(d)[0].to_string();
        let mut c = attrs(all("devicecommand", vec![el("command", name)]), &[("owneridtype", ""), ("owneriditem", "-1")]);
        c.children.push(all("params", pairs(with).map(|(k, v)| {
            let kind = if v.is_i64() { "INTEGER" } else if v.is_boolean() { "BOOL" } else { "STRING" };
            all("param", vec![el("name", k), attrs(all("value", vec![el("static", say(v))]), &[("type", kind)])])
        }).collect()));
        let with = pairs(with).map(|(k, v)| format!("{k} {}", say(v))).collect::<Vec<_>>().join(", ");
        self.code(&id, 1, &format!("NAME: {name}{}", if with.is_empty() { String::new() } else { format!(" ({with})") }), Some(c))
    }

    // ---------------------------------------------------------------- the file

    fn tree(&self, n: usize) -> Element {
        let i = &self.items[n];
        let mut e = row("item", &[("id", &i.id), ("name", &i.name), ("type", &i.kind.to_string()), ("created_datetime", &self.stamp.now)]);
        let mut d = Element::new("itemdata");
        let mut put = |k: &str, v: &str| if !v.is_empty() { d.children.push(el(k, v)) };
        put("config_data_file", &i.driver);
        put("large_image", i.large.as_deref().unwrap_or(""));
        put("small_image", i.small.as_deref().unwrap_or(""));
        put("tag", i.tag.as_deref().unwrap_or(""));
        e.children.extend([d, el("state", &i.state)]);
        if !i.values.is_empty() { e.children.push(all("state_values", i.values.iter().map(|(k, v)| attrs(el("value", v), &[("name", k)])).collect())) }
        if !i.driver.is_empty() { e.children.push(el("c4i", &i.driver)) }
        if !i.inside.is_empty() { e.children.push(all("subitems", i.inside.iter().map(|&k| self.tree(k)).collect())) }
        e
    }

    fn finish(mut self, p: &Value) -> Written {
        let mut top = attrs(row("item", &[("id", "1"), ("name", &self.items[0].name), ("type", "1"), ("created_datetime", &self.stamp.now)]), &[("majorversion", "4"), ("minorversion", "3"), ("buildnumber", "0"), ("buildrevision", "766029")]);
        top.children.push(row("itemdata", &[
            ("uuid", &self.stamp.project), ("project_version", "5"), ("zipcode", &st(p, "zip")), ("latitude", &or(p, "latitude", "0")), ("longitude", &or(p, "longitude", "0")), ("timezone", &or(p, "timezone", "America/New_York")),
            ("city_name", &st(p, "city")), ("country_code", &or(p, "country", "US")), ("scale", &or(p, "scale", "FAHRENHEIT")),
        ]));
        top.children.push(all("subitems", self.items[0].inside.iter().map(|&n| self.tree(n)).collect()));
        let bound = |t: &Taker| all("bound", vec![el("deviceid", &t.item), el("bindingid", t.id), el("name", &t.name), all("boundclasses", t.kinds.iter().map(|k| el("boundclass", k)).collect())]);
        let bindings = self.links.iter().map(|((g, i), v)| all("boundbinding", vec![el("deviceid", g), el("bindingid", i), all("boundconsumers", v.iter().map(bound).collect())])).collect();
        // 2 is an address as somebody typed it, 1 the unique name a device announces (it always has a colon). An address given as 1 is taken and never connects.
        let nets = self.nets.iter().map(|(d, i, a)| {
            let (kind, addr, name) = if a.contains(':') { ("1", "", a.as_str()) } else { ("2", a.as_str(), "") };
            row("networkbinding", &[("deviceid", d), ("networkbindingid", i), ("addresstype", kind), ("addr", addr), ("uuid", name), ("ssdptype", ""), ("status", "offline")])
        }).collect();
        self.out.items = self.items.len();
        self.out.connections = self.links.values().map(Vec::len).sum();
        self.out.variables = self.var_list.len();
        self.out.scripts = self.events.len();
        let mut used: Vec<String> = self.items.iter().filter(|i| matches!(i.kind, 6 | 7)).map(|i| i.driver.clone()).collect();
        used.sort_by_key(|f| f.to_lowercase());
        used.dedup_by_key(|f| f.to_lowercase());
        self.out.drivers = used.into_iter().filter(|f| !stem(f).is_empty()).collect();
        self.out.xml = all("currentstate", vec![
            all("properties", vec![el("iditemcurrent", self.last)]), all("systemitems", vec![top]), all("bindings", bindings), all("networkbindings", nets),
            all("variables", std::mem::take(&mut self.var_list)), all("event_mgr", std::mem::take(&mut self.events)), Element::new("plugins"),
        ]).to_xml();
        self.out
    }
}
