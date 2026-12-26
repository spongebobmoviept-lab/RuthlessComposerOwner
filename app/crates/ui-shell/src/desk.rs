//! What the shell knows, shared between the screen, the ops (an AI can do the same things) and the
//! program an AI talks to. The part under [`Keep`] is remembered between runs; no secret is in it.
use crate::themes::{self, Blend, Design, Look, MATCH};
use area::{AreaError, AreaResult, Value, json};
use kit::theme::{Density, Theme, parse_hex, to_hex};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, MutexGuard};

/// A system that was opened before.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct System {
    pub host: String,
    pub port: u16,
    pub name: String,
    pub version: String,
    /// Seconds since 1970.
    pub at: i64,
    /// Paths of its own certificate files, when it needs others than the usual ones.
    pub cert: String,
    pub key: String,
    /// The controller's own id, as it said it when it was opened. Empty: not opened since this is kept. Two houses can have
    /// one address, and a house can get another one: with this they stay apart, and one house stays one row.
    pub uuid: String,
}
impl System {
    /// Is this the house with that id? Without one of the two ids only the address can say it.
    pub fn is(&self, uuid: &str, host: &str, port: u16) -> bool { if self.uuid.is_empty() || uuid.is_empty() { self.at(host, port) } else { self.uuid.eq_ignore_ascii_case(uuid) } }
    pub fn at(&self, host: &str, port: u16) -> bool { self.port == port && self.host.eq_ignore_ascii_case(host) }
}
/// A system that is reached through the account.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Remote { pub id: String, pub name: String }

/// What a connected AI may do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access { Off, #[default] Look, Change }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keep {
    pub look: Look,
    /// Themes of the user.
    pub themes: Vec<Design>,
    pub systems: Vec<System>,
    pub remote: Vec<Remote>,
    /// Paths of the dealer certificate and its key, used when the program was started without.
    pub cert: String,
    pub key: String,
    /// The mark of the certificate that a controller did not accept the last time. Empty when all is well.
    pub cert_no: String,
    pub ai: Access,
    /// AI programs that start another copy of Composer, where that was left as it is: "name > the copy that offered itself".
    pub ai_left: Vec<String>,
    pub log_open: bool,
    pub ask_backup: bool,
    pub scan: bool,
    pub demo: bool,
    /// Owner mode: dealer sign-in is skipped. This computer's own certificate is used, and a
    /// controller answers it once the patch is installed (the two buttons beside Connect).
    pub owner: bool,
    /// The log file: the least that goes in ("debug", "info", "warn", "error"), and after how many days it is taken out. 0: never.
    pub log_level: String,
    pub log_days: u32,
    /// The colours the frame had when ours were put on top. See `Parts::follow`.
    pub frame: String,
}
impl Default for Keep {
    fn default() -> Self { Keep { look: Look::default(), themes: vec![], systems: vec![], remote: vec![], cert: String::new(), key: String::new(), cert_no: String::new(), ai: Access::Look, ai_left: vec![], log_open: false, ask_backup: true, scan: true, demo: false, owner: false, log_level: "info".into(), log_days: 0, frame: String::new() } }
}

impl Keep {
    /// Names from an older settings file become the ones of now. A theme of the user keeps its own.
    pub fn renew(&mut self) {
        if !self.themes.iter().any(|t| t.name == self.look.theme) { self.look.theme = themes::renewed(&self.look.theme).into() }
        if let Some((theme, rows)) = self.frame.rsplit_once(' ') { self.frame = format!("{} {rows}", themes::renewed(theme)) }
    }
}

/// One AI that is connected now.
#[derive(Clone, Debug, Serialize)]
pub struct Client { pub id: u64, pub name: String, pub since: i64 }
#[derive(Default)]
pub struct Ai {
    pub clients: Vec<Client>,
    /// What was done last: when, by whom, what, and whether it worked.
    pub last: Option<(i64, String, String, bool)>,
    pub calls: u64,
    /// What an AI changed, on its way into the undo of the window: a person takes it back like something of their own.
    pub made: Vec<area::Step>,
    /// The titles of those steps, to tell an AI's change from a person's when an AI asks for an undo.
    pub titles: Vec<String>,
    /// The undo list of the window, for an AI to read and to ask.
    pub undo: Option<area::Far>,
    /// Where it can be reached, or why not.
    pub door: Option<Result<std::path::PathBuf, String>>,
    pub stop: Option<tokio::sync::watch::Sender<bool>>,
}
impl Ai {
    /// A step of an AI for the undo of the window.
    pub fn add(&mut self, step: area::Step) {
        self.titles.push(step.title.clone());
        if self.titles.len() > 500 { self.titles.remove(0); }
        self.made.push(step)
    }
}

#[derive(Default)]
pub struct Desk {
    pub keep: Keep,
    /// Shown instead of the chosen theme, while the pointer is on a swatch or while one is made.
    pub preview: Option<Design>,
    /// `keep` changed and has to be written.
    pub dirty: bool,
    pub found: Vec<Value>,
    /// Commands an AI asked for, run in the next frame.
    pub wants: Vec<String>,
    /// The commands there are, as the last frame saw them.
    pub commands: Vec<(String, String, Option<String>)>,
    pub ai: Ai,
    pub cloud: Option<c4_core::cloud::Cloud>,
    /// The way to the open remote system. Dropping it closes it.
    pub link: Option<crate::account::Link>,
    /// Typed just now, taken out by the sign-in. Never logged, never in the settings; kept only in the password
    /// store of the computer, and only with "Keep me signed in on this computer".
    pub password: Option<Secret>,
    /// A password is kept on this computer. Not looked yet: `None`.
    pub keeps: Option<bool>,
    /// When signing in again by itself was last tried.
    pub again: Option<std::time::Instant>,
    /// Why nobody is signed in although a sign-in was kept.
    pub refused: Option<String>,
    pub wake: Option<egui::Context>,
}
/// A typed password: cannot be printed.
pub struct Secret(pub String);
impl Drop for Secret { fn drop(&mut self) { self.0 = "\0".repeat(self.0.len()) } }

#[derive(Clone, Default)]
pub struct Shared(Arc<Mutex<Desk>>);
static RUNNING: Mutex<Option<Shared>> = Mutex::new(None);
impl Shared {
    pub fn get(&self) -> MutexGuard<'_, Desk> { self.0.lock().unwrap_or_else(|e| e.into_inner()) }
    /// The ops of this program use this one from now on.
    pub fn run_here(&self) { *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.clone()) }
    pub fn running() -> Shared { RUNNING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Shared::default).clone() }
}

pub fn now() -> i64 { chrono::Utc::now().timestamp() }
fn part(v: &Value, key: &str) -> Result<Option<f32>, AreaError> {
    match v.get(key) { None | Some(Value::Null) => Ok(None), Some(n) => n.as_f64().filter(|n| (0.0..=100.0).contains(n)).map(|n| Some(n as f32 / 100.0)).ok_or(AreaError::bad_request(format!("\"{key}\" goes from 0 to 100."))) }
}
fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> { v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) }

impl Desk {
    pub fn changed(&mut self) { self.dirty = true; if let Some(c) = &self.wake { c.request_repaint() } }

    // ---------------------------------------------------------------- themes
    pub fn designs(&self) -> Vec<Design> { let mut v = themes::ready_made(); v.extend(self.keep.themes.iter().cloned()); v }
    pub fn design(&self, name: &str) -> Option<Design> {
        self.keep.themes.iter().find(|d| d.name.eq_ignore_ascii_case(name)).cloned().or_else(|| themes::ready_made().into_iter().find(|d| d.name.eq_ignore_ascii_case(themes::renewed(name))))
    }
    /// The theme in use. `computer`: whether the computer is set to dark, if it says.
    pub fn current(&self, computer: Option<bool>) -> Design {
        if let Some(p) = &self.preview { return p.clone() }
        let name = if themes::renewed(&self.keep.look.theme) == MATCH { if computer == Some(false) { "Light" } else { "Dark" } } else { &self.keep.look.theme };
        self.design(name).unwrap_or_else(|| themes::ready_made().swap_remove(0))
    }
    pub fn wear(&self, computer: Option<bool>) -> (Theme, Option<Blend>) {
        let h = Some(self.keep.look.highlight.as_str()).filter(|h| !h.is_empty());
        self.current(computer).theme(h, self.keep.look.density)
    }
    /// Everything about the look in one call; what is not named stays. Used by the settings and by an AI.
    pub fn theme_set(&mut self, v: &Value) -> AreaResult {
        let mut look = self.keep.look.clone();
        let mut made = None;
        if let Some(line) = text(v, "line") { made = Some(Design::read(line).map_err(AreaError::bad_request)?) }
        let hex = |key: &str| match text(v, key) { None => Ok(None), Some(h) => parse_hex(h).map(|c| Some(to_hex(c))).ok_or(AreaError::bad_request(format!("\"{h}\" is not a color. Write it like #2f7df0."))) };
        if let Some(one) = hex("one")? {
            let mut d = made.unwrap_or_default();
            (d.one, d.two, d.fixed) = (one, hex("two")?, String::new());
            if let Some(l) = part(v, "light")? { d.light = l }
            if let Some(s) = part(v, "strength")? { d.strength = s }
            made = Some(d);
        } else if v.get("light").is_some() || v.get("strength").is_some() || v.get("two").is_some() { return Err(AreaError::bad_request("A theme of your own needs at least \"one\", its main color.")) }
        match (made, text(v, "name")) {
            (Some(mut d), name) => { if let Some(n) = name { d.name = n.chars().take(40).collect() } look.theme = self.save_design(d)?; }
            (None, Some(n)) if themes::renewed(n).eq_ignore_ascii_case(MATCH) => look.theme = MATCH.into(),
            (None, Some(n)) => look.theme = self.design(n).ok_or(AreaError::not_found(format!("There is no theme \"{n}\". There are: {}.", self.designs().iter().map(|d| d.name.clone()).collect::<Vec<_>>().join(", "))))?.name,
            _ => {}
        }
        match v.get("highlight") { None | Some(Value::Null) => {} Some(h) if h.as_str().is_some_and(|h| h.trim().is_empty() || h == "theme") => look.highlight.clear(), Some(_) => look.highlight = hex("highlight")?.unwrap_or_default() }
        if let Some(s) = v.get("size").filter(|s| !s.is_null()) { look.size = s.as_f64().filter(|s| (70.0..=200.0).contains(s)).ok_or(AreaError::bad_request("The text size goes from 70 to 200 percent."))? as f32 / 100.0 }
        if let Some(r) = text(v, "rows") { look.density = Density::ALL.into_iter().find(|d| d.name().eq_ignore_ascii_case(r)).ok_or(AreaError::bad_request("Rows are compact, normal or roomy."))? }
        self.preview = None;
        self.keep.look = look;
        self.changed();
        Ok(self.themes())
    }
    /// Keep a theme under its name. A name that comes with the program gets a number.
    pub fn save_design(&mut self, mut d: Design) -> Result<String, AreaError> {
        d.name = d.name.trim().to_string();
        if d.name.is_empty() { return Err(AreaError::bad_request("The theme needs a name.")) }
        if d.name == MATCH || themes::ready_made().iter().any(|r| r.name.eq_ignore_ascii_case(&d.name)) { d.name = self.free_name(&d.name) }
        let name = d.name.clone();
        match self.keep.themes.iter_mut().find(|t| t.name.eq_ignore_ascii_case(&name)) { Some(t) => *t = d, None => self.keep.themes.push(d) }
        self.changed();
        Ok(name)
    }
    pub fn free_name(&self, name: &str) -> String { if self.design(name).is_none() && name != MATCH { return name.into() } (2..).map(|n| format!("{name} {n}")).find(|n| self.design(n).is_none()).unwrap_or_default() }
    pub fn theme_rename(&mut self, from: &str, to: &str) -> AreaResult {
        let to = to.trim();
        if to.is_empty() { return Err(AreaError::bad_request("The theme needs a name.")) }
        if !from.eq_ignore_ascii_case(to) && (self.design(to).is_some() || to == MATCH) { return Err(AreaError::conflict(format!("There is already a theme \"{to}\"."))) }
        let t = self.keep.themes.iter_mut().find(|t| t.name.eq_ignore_ascii_case(from)).ok_or(AreaError::not_found(format!("There is no theme of your own called \"{from}\".")))?;
        let old = std::mem::replace(&mut t.name, to.into());
        if self.keep.look.theme == old { self.keep.look.theme = to.into() }
        self.changed();
        Ok(self.themes())
    }
    pub fn theme_remove(&mut self, name: &str) -> AreaResult {
        let i = self.keep.themes.iter().position(|t| t.name.eq_ignore_ascii_case(name)).ok_or(AreaError::not_found(format!("There is no theme of your own called \"{name}\". The ones that come with the program stay.")))?;
        let gone = self.keep.themes.remove(i);
        if self.keep.look.theme == gone.name { self.keep.look.theme = "Dark".into() }
        self.changed();
        Ok(self.themes())
    }
    pub fn themes(&self) -> Value {
        let l = &self.keep.look;
        json!({ "theme": l.theme, "highlight": l.highlight, "size": (l.size * 100.0).round(), "rows": l.density.name(),
            "themes": self.designs().iter().map(|d| json!({ "name": d.name, "yours": self.keep.themes.iter().any(|t| t.name == d.name), "line": d.line() })).collect::<Vec<_>>() })
    }

    // ---------------------------------------------------------------- systems
    /// Called while connected: the list of systems keeps itself up to date.
    pub fn remember(&mut self, host: &str, port: u16, name: &str, version: &str) { self.opened(host, port, name, version, "", true) }
    /// The same with the controller's own id. `sure`: the name is the one of the project, and not only what the controller
    /// calls itself until the project is read.
    pub fn opened(&mut self, host: &str, port: u16, name: &str, version: &str, uuid: &str, sure: bool) {
        let name = if name == "Unknown" { "" } else { name.trim() };
        if let Some(id) = self.link.as_ref().map(|l| l.id.clone()) { if sure { self.name_remote(&id, name) } return }
        if host.is_empty() { return }
        let all = &self.keep.systems;
        let mut known = all.iter().position(|s| !uuid.is_empty() && s.uuid.eq_ignore_ascii_case(uuid));
        // From before the ids were kept, or put there by hand: the row with this address is this house, unless it was opened
        // before under another name. Then it is another customer's, and it stays as it is.
        let blank = all.iter().position(|s| s.at(host, port) && (uuid.is_empty() || s.uuid.is_empty()));
        if known.is_none() && let Some(i) = blank {
            let other = !uuid.is_empty() && all[i].at > 0 && !all[i].name.is_empty() && !all[i].name.eq_ignore_ascii_case(name);
            if other && !sure { return }
            if !other { known = Some(i) }
        }
        let old = known.map(|i| self.keep.systems[i].clone()).unwrap_or_default();
        let old = System { host: host.into(), port, uuid: if uuid.is_empty() { old.uuid.clone() } else { uuid.into() }, ..old };
        let new = System { name: if name.is_empty() { old.name.clone() } else { name.into() }, version: if version.is_empty() { old.version.clone() } else { version.into() }, at: if now() - old.at > 600 { now() } else { old.at }, ..old.clone() };
        if known.is_some_and(|i| self.keep.systems[i] == new) { return }
        if let Some(i) = known { self.keep.systems[i] = new } else { self.keep.systems.push(new) }
        self.keep.systems.sort_by_key(|s| std::cmp::Reverse(s.at));
        self.keep.systems.truncate(200);
        self.changed();
    }
    /// A remote system says its name when it is opened: from then on its row has it.
    pub fn name_remote(&mut self, id: &str, name: &str) {
        if name.is_empty() { return }
        if let Some(r) = self.keep.remote.iter_mut().find(|r| r.id.eq_ignore_ascii_case(id) && r.name != name) { r.name = name.into(); self.changed() }
    }
    /// Put a system in the list that was never opened. The name it really has is filled in when it is.
    pub fn add_system(&mut self, host: &str, port: u16, name: &str) {
        if let Some(s) = self.keep.systems.iter_mut().find(|s| s.at(host, port)) { if s.name.is_empty() { s.name = name.into() } }
        else { self.keep.systems.push(System { host: host.into(), port, name: name.into(), ..Default::default() }) }
        self.changed();
    }
    /// This house has another address now: its row goes along, and no second one stays behind. Another house that has the
    /// old address too (its id says so) stays where it is.
    pub fn moved(&mut self, from: &str, port: u16, to: &str) -> AreaResult {
        let (to, to_port) = split_host(to).map_err(AreaError::bad_request)?;
        let to_port = if to_port == 5021 { port } else { to_port };
        let all = &mut self.keep.systems;
        let there = all.iter().find(|s| s.at(&to, to_port)).cloned();
        let same = |s: &System| s.at(from, port) && there.as_ref().is_none_or(|t| t.uuid.is_empty() || s.uuid.is_empty() || t.uuid.eq_ignore_ascii_case(&s.uuid));
        let Some(i) = all.iter().position(same) else { return Err(AreaError::not_found("That system is not in the list.")) };
        if (from, port) != (to.as_str(), to_port) {
            let old = all[i].clone();
            if let Some(t) = all.iter_mut().find(|s| s.at(&to, to_port)) {
                // What only the old row knew stays.
                for (new, was) in [(&mut t.name, old.name), (&mut t.version, old.version), (&mut t.cert, old.cert), (&mut t.key, old.key), (&mut t.uuid, old.uuid)] { if new.is_empty() { *new = was } }
                all.remove(i);
            } else { (all[i].host, all[i].port) = (to.clone(), to_port) }
            self.changed();
        }
        Ok(json!({ "host": to, "port": to_port }))
    }
    pub fn forget(&mut self, host: &str, port: u16) -> AreaResult { self.forget_if(host, |s| s.at(host, port)) }
    /// Only this one row: another house with the same address stays.
    pub fn forget_one(&mut self, host: &str, port: u16, uuid: &str) -> AreaResult { self.forget_if(host, |s| s.at(host, port) && s.uuid.eq_ignore_ascii_case(uuid)) }
    fn forget_if(&mut self, host: &str, is: impl Fn(&System) -> bool) -> AreaResult {
        let n = self.keep.systems.len();
        self.keep.systems.retain(|s| !is(s));
        if n == self.keep.systems.len() { return Err(AreaError::not_found("That system is not in the list.")) }
        self.changed();
        Ok(json!({ "forgotten": host }))
    }
}

/// `controller.local`, `192.0.2.10` or `192.0.2.10:5021`.
pub fn split_host(s: &str) -> Result<(String, u16), String> {
    let s = s.trim();
    let (h, p) = match s.rsplit_once(':') { Some((h, p)) if !h.contains(':') => (h, p.parse::<u16>().ok().filter(|p| *p > 0).ok_or("The port after \":\" is a number from 1 to 65535.")?), _ => (s, 5021) };
    if h.is_empty() || h.contains(char::is_whitespace) || h.contains('/') { return Err("Type the name or address of the controller, like 192.0.2.10.".into()) }
    // Four numbers with dots are an address, and then each has to fit. A name may hold numbers too, but not only.
    if h.chars().all(|c| c.is_ascii_digit() || c == '.') && h.parse::<std::net::Ipv4Addr>().is_err() { return Err(format!("\"{h}\" is not an address. It has four numbers from 0 to 255 with dots between them, like 192.0.2.10.")) }
    Ok((h.into(), p))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_house_that_moved_keeps_its_one_row() {
        let row = |host: &str, uuid: &str, name: &str| System { host: host.into(), port: 5021, uuid: uuid.into(), name: name.into(), ..Default::default() };
        let hosts = |d: &Desk| d.keep.systems.iter().map(|s| format!("{} {}", s.host, s.name)).collect::<Vec<_>>();
        let mut d = Desk::default();
        d.keep.systems = vec![row("192.0.2.10", "", "Lake Cabin")];
        d.moved("192.0.2.10", 5021, "192.0.2.20").unwrap();
        assert_eq!(hosts(&d), ["192.0.2.20 Lake Cabin"]);
        // It was opened at the new address already: the old row goes, and its name stays.
        d.keep.systems = vec![row("192.0.2.20", "u1", ""), row("192.0.2.10", "u1", "Lake Cabin"), row("192.0.2.10", "u2", "Other House")];
        d.moved("192.0.2.10", 5021, "192.0.2.20").unwrap();
        assert_eq!(hosts(&d), ["192.0.2.20 Lake Cabin", "192.0.2.10 Other House"], "another house with that address stays");
        assert!(d.moved("192.0.2.99", 5021, "192.0.2.20").is_err() && d.moved("192.0.2.20", 5021, "http://x").is_err());
    }
    #[test]
    fn themes_are_made_renamed_and_removed() {
        let mut d = Desk::default();
        d.theme_set(&json!({ "one": "#205030", "light": 15, "strength": 80, "name": "Dark green", "highlight": "#ff8800", "rows": "compact", "size": 110 })).unwrap();
        assert_eq!((d.keep.look.theme.as_str(), d.keep.look.highlight.as_str(), d.keep.look.size), ("Dark green", "#ff8800", 1.1));
        d.theme_rename("dark green", "Shop").unwrap();
        assert_eq!(d.keep.look.theme, "Shop");
        assert!(d.theme_rename("Shop", "Dark").is_err() && d.theme_remove("Dark").is_err());
        d.theme_remove("Shop").unwrap();
        assert_eq!((d.keep.look.theme.as_str(), d.keep.themes.len()), ("Dark", 0));
        let before = d.keep.clone();
        for bad in [json!({ "name": "Nope" }), json!({ "one": "green" }), json!({ "light": 5 }), json!({ "size": 9 }), json!({ "rows": "tiny" }), json!({ "highlight": "red" })] { assert!(d.theme_set(&bad).is_err(), "{bad}"); }
        assert_eq!(d.keep, before, "a refused change changes nothing");
        d.theme_set(&json!({ "one": "#205030", "name": "Dark" })).unwrap();
        assert_eq!(d.keep.look.theme, "Dark 2");
        // The names from before lead to the ones of now, unless somebody has a theme of that name.
        d.theme_set(&json!({ "name": "Charcoal" })).unwrap();
        assert_eq!(d.keep.look.theme, "Dark");
        d.theme_set(&json!({ "name": "match my computer" })).unwrap();
        assert_eq!((d.keep.look.theme.as_str(), d.current(Some(false)).name.as_str()), ("Follow the Computer", "Light"));
        let old: Keep = serde_json::from_value(json!({ "look": { "theme": "Charcoal" }, "frame": "Classic Normal" })).unwrap();
        d.keep = old;
        d.keep.renew();
        assert_eq!((d.keep.look.theme.as_str(), d.keep.frame.as_str(), d.current(None).fixed.as_str()), ("Dark", "Classic Composer Normal", "charcoal"));
    }
    #[test]
    fn systems_are_remembered_once() {
        let mut d = Desk::default();
        for _ in 0..3 { d.remember("192.0.2.10", 5021, "Demo Project", "3.4.2") }
        d.remember("192.0.2.10", 5021, "Unknown", "");
        assert_eq!((d.keep.systems.len(), d.keep.systems[0].name.as_str()), (1, "Demo Project"));
        assert!(d.forget("192.0.2.11", 5021).is_err());
        d.forget("192.0.2.10", 5021).unwrap();
        assert!(d.keep.systems.is_empty());
        // Put in the list for next week: no time, and no second row for the same address.
        d.add_system("192.0.2.44", 5021, "Lake Cabin");
        d.add_system("192.0.2.44", 5021, "Another name");
        assert_eq!((d.keep.systems.len(), d.keep.systems[0].name.as_str(), d.keep.systems[0].at), (1, "Lake Cabin", 0));
        d.remember("192.0.2.44", 5021, "Cabin at the Lake", "4.3.0");
        assert_eq!((d.keep.systems.len(), d.keep.systems[0].name.as_str(), d.keep.systems[0].at > 0), (1, "Cabin at the Lake", true));
    }
    #[test]
    fn a_house_is_known_by_its_controller_and_not_by_its_address() {
        let mut d = Desk::default();
        let names = |d: &Desk| { let mut v: Vec<(String, String)> = d.keep.systems.iter().map(|s| (s.host.clone(), s.name.clone())).collect(); v.sort(); v };
        let two = |a: (&str, &str), b: (&str, &str)| vec![(a.0.to_string(), a.1.to_string()), (b.0.to_string(), b.1.to_string())];
        // Kept before the ids were: the same house gets its id and stays one row.
        d.remember("192.0.2.10", 5021, "Lake Cabin", "3.4.2");
        d.opened("192.0.2.10", 5021, "Lake Cabin", "3.4.2", "id-a", true);
        assert_eq!((d.keep.systems.len(), d.keep.systems[0].uuid.as_str()), (1, "id-a"));
        // Another customer with the same address: nothing of the first one is written over.
        d.opened("192.0.2.10", 5021, "Harbor House", "4.0.0", "id-b", true);
        assert_eq!(names(&d), two(("192.0.2.10", "Harbor House"), ("192.0.2.10", "Lake Cabin")));
        // The house gets a new address: the same row. A new name of it as well.
        d.opened("192.0.2.99", 5021, "Lake Cabin 2", "3.4.2", "ID-A", true);
        assert_eq!(names(&d), two(("192.0.2.10", "Harbor House"), ("192.0.2.99", "Lake Cabin 2")));
        d.forget_one("192.0.2.10", 5021, "id-x").unwrap_err();
        d.forget_one("192.0.2.10", 5021, "id-b").unwrap();
        // A row without an id, opened before under another name, is another house. Until the project said its name nothing is decided.
        d.remember("192.0.2.20", 5021, "Old One", "3.0.0");
        d.opened("192.0.2.20", 5021, "control4_ea1", "4.0.0", "id-c", false);
        assert_eq!(d.keep.systems.len(), 2);
        d.opened("192.0.2.20", 5021, "New One", "4.0.0", "id-c", true);
        assert_eq!(d.keep.systems.iter().filter(|s| s.at("192.0.2.20", 5021)).map(|s| (s.name.as_str(), s.uuid.as_str())).collect::<std::collections::BTreeSet<_>>(), [("New One", "id-c"), ("Old One", "")].into());
    }
    #[test]
    fn a_remote_system_gets_the_name_of_its_project() {
        let mut d = Desk::default();
        d.keep.remote.push(Remote { id: "control4_ea1_000FFF000000".into(), ..Default::default() });
        d.name_remote("control4_ea1_000fff000000", "");
        d.name_remote("control4_ea1_000fff000000", "Harbor House");
        assert_eq!((d.keep.remote[0].name.as_str(), d.dirty), ("Harbor House", true));
    }
    #[test]
    fn addresses_are_read_the_way_people_type_them() {
        assert_eq!(split_host(" 192.0.2.10 "), Ok(("192.0.2.10".into(), 5021)));
        assert_eq!(split_host("shop.local:6000"), Ok(("shop.local".into(), 6000)));
        for bad in ["", "a b", "x:99999", "x:", "http://x", "192.0.2.300", "192.0.2", "192.0.2.10.5", "7"] { assert!(split_host(bad).is_err(), "{bad}") }
    }
}
