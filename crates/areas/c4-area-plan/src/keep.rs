//! Plans that are kept on this computer, one readable file for each, and the text that goes to an AI.

use crate::writer::{list, st};
use c4_area_drivers::library::Library;
use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// How many older versions of a plan stay.
const OLD: usize = 30;
/// A line of a plan file is broken when it gets longer.
const WIDE: usize = 170;

/// The order people write things in. What is not here comes last.
const ORDER: [&str; 124] = [
    "c4plan", "house", "site", "city", "zip", "country", "timezone", "latitude", "longitude", "scale", "notes", "floors", "devices", "cables", "rooms", "digital media", "variables", "scenes", "keypads", "schedules", "scripts", "programming", "programming project", "programming names", "timers", "macros", "messages", "announcements", "button screens", "wake ups", "media scenes", "agents",
    "note", "name", "number", "size", "key", "on", "is", "event", "room", "driver", "part names", "address", "ports", "outlets", "poe", "labels", "watts", "settings", "properties", "more parts", "part", "place", "from", "kind", "label", "value", "at", "minutes", "days", "when", "if", "while", "then", "else", "light", "scene",
    "set", "device", "command", "with", "to", "seconds", "warmth", "add", "take away", "times", "divided by", "random", "watch", "watch sound", "listen", "press", "wait", "toggle", "off", "subject", "text", "about", "level", "says", "picture", "sound", "screens", "speakers", "lights", "light seconds", "shades", "sleep after", "hours", "repeats",
    "timer", "macro", "announce", "send", "button", "buttons", "do", "on color", "off color", "engraving", "shares place", "blueprints", "file", "page", "turn", "places", "switches",
    "racks", "spaces", "gear", "holds", "back",
];

/// A plan as a file somebody can read and change: a line for every room, device and key.
pub fn pretty(v: &Value) -> String {
    let mut out = String::new();
    put(v, 0, true, &mut out);
    out.push('\n');
    out
}
fn sorted(o: &serde_json::Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut v: Vec<(&String, &Value)> = o.iter().collect();
    // Names a person gave stay as they come: only the words of the format have an order.
    if v.iter().any(|(k, _)| ORDER.contains(&k.as_str())) { v.sort_by_key(|(k, _)| if *k == "name" { 0 } else { 1 + ORDER.iter().position(|x| x == k).unwrap_or(ORDER.len()) }) }
    v
}
fn one_line(v: &Value) -> String {
    match v {
        Value::Array(a) => format!("[{}]", a.iter().map(one_line).collect::<Vec<_>>().join(", ")),
        Value::Object(o) if o.is_empty() => "{}".into(),
        Value::Object(o) => format!("{{ {} }}", sorted(o).iter().map(|(k, v)| format!("{}: {}", json!(k), one_line(v))).collect::<Vec<_>>().join(", ")),
        v => v.to_string(),
    }
}
fn put(v: &Value, deep: usize, open: bool, out: &mut String) {
    let line = one_line(v);
    let rows = match v { Value::Array(a) => a.len(), Value::Object(o) => o.len(), _ => 0 };
    if rows == 0 || !open && line.len() + 2 * deep <= WIDE { out.push_str(&line); return }
    let (a, z) = if v.is_array() { ('[', ']') } else { ('{', '}') };
    let pad = "  ".repeat(deep + 1);
    let mut first = true;
    let mut next = |out: &mut String| { if !std::mem::replace(&mut first, false) { out.push(',') } out.push('\n'); out.push_str(&pad) };
    out.push(a);
    match v {
        // The lists of the house have a line for each thing, however short it is.
        Value::Array(a) => for x in a { next(out); put(x, deep + 1, false, out) },
        Value::Object(o) => for (k, x) in sorted(o) { next(out); out.push_str(&format!("{}: ", json!(k))); put(x, deep + 1, deep == 0 && x.as_array().is_some_and(|a| a.iter().any(|x| x.is_object())) || deep == 0 && k == "keypads", out) },
        _ => {}
    }
    out.push('\n');
    out.push_str(&"  ".repeat(deep));
    out.push(z);
}

/// A plan somebody typed or copied: also out of the middle of an answer with other words around it.
pub fn read(text: &str) -> AreaResult<Value> {
    let bad = |e: serde_json::Error| AreaError::bad_request(format!("The plan is not readable: {e}"));
    let v: Value = match serde_json::from_str(text.trim()) {
        Ok(v) => v,
        Err(e) => match (text.find('{'), text.rfind('}')) { (Some(a), Some(z)) if a < z => serde_json::from_str(&text[a..=z]).map_err(bad)?, _ => return Err(bad(e)) },
    };
    if v.is_object() { Ok(clean(v)) } else { Err(AreaError::bad_request("A plan is one JSON object that starts with { and ends with }.")) }
}

/// Versions 0.2.24 and 0.2.25 wrote into the plan which file on this computer its programming was read from. That is no part
/// of a plan, and a path of this computer goes nowhere: it is dropped from every plan that is read, and stands beside it as [`SOURCE`].
const OLD_SOURCE: &str = "programming source";
pub fn clean(mut plan: Value) -> Value {
    if let Some(o) = plan.as_object_mut() { o.remove(OLD_SOURCE); }
    plan
}
/// The same for the text of a plan. What a person wrote stays as it is, letter for letter.
fn clean_text(text: String) -> String {
    if !text.contains(OLD_SOURCE) { return text }
    match serde_json::from_str::<Value>(&text) { Ok(v) if !v[OLD_SOURCE].is_null() => pretty(&clean(v)), _ => text }
}
fn old_source(plan: &Value) -> Option<Value> { Some(json!({ "path": plan[OLD_SOURCE].as_str().filter(|p| !p.is_empty())? })) }

/// The folder beside the plans that says when each was loaded, and the one with the proposals.
pub const LOADED: &str = "loaded";
pub const FROM: &str = "from";
/// The one that says which saved project the programming of a plan was read from. Only on this computer: `write_programming` compares driver files with it.
pub const SOURCE: &str = "source";

/// The folder with the plans.
pub struct Shelf { dir: PathBuf }

/// Its last change, in thousandths of a second.
fn changed(p: &Path) -> i64 { std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64) }

impl Shelf {
    pub fn new(ctx: &Ctx) -> AreaResult<Shelf> { Ok(Shelf { dir: ctx.data_dir(crate::KEY)?.join("plans") }) }
    #[cfg(test)]
    fn at(dir: &Path) -> Shelf { Shelf { dir: dir.into() } }

    /// A name that is a file name everywhere.
    pub fn name(s: &str) -> AreaResult<String> {
        let t: String = s.trim().chars().map(|c| if c.is_alphanumeric() || " -_.,&'()".contains(c) { c } else { ' ' }).collect();
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        let t = t.trim_matches(|c| c == '.' || c == ' ').chars().take(80).collect::<String>();
        if t.is_empty() { Err(AreaError::bad_request("Give the plan a name.")) } else { Ok(t) }
    }
    fn file(&self, name: &str) -> AreaResult<PathBuf> { Ok(self.dir.join(format!("{}.json", Self::name(name)?))) }

    /// It changes with every plan that is written: a cheap way to see that there is something new.
    pub fn folder(&self) -> &Path { &self.dir }

    /// Name, house and size of every plan, the newest first.
    pub fn all(&self) -> Vec<Value> {
        let mut v: Vec<Value> = std::fs::read_dir(&self.dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).map(|p| {
            let plan = std::fs::read_to_string(&p).ok().and_then(|t| read(&t).ok());
            // Which controller it belongs to, when it was loaded into one or made of its house.
            let l = p.file_stem().and_then(|n| self.beside(LOADED, &n.to_string_lossy())).unwrap_or_default();
            json!({ "name": p.file_stem().unwrap_or_default().to_string_lossy(), "project": l["project"], "controller": l["controller"], "made": l["made"] == true, "changed": changed(&p), "house": plan.as_ref().map(|p| st(p, "house")), "devices": plan.as_ref().map(|p| list(&p["devices"]).len()),
                "rooms": plan.as_ref().map(|p| list(&p["floors"]).iter().map(|f| list(&f["rooms"]).len()).sum::<usize>()) })
        }).collect();
        v.sort_by_key(|p| std::cmp::Reverse(p["changed"].as_i64()));
        v
    }
    /// The text of a plan and when it changed.
    pub fn get(&self, name: &str) -> AreaResult<Option<(String, i64)>> {
        let p = self.file(name)?;
        if !p.is_file() { return Ok(None) }
        Ok(Some((clean_text(std::fs::read_to_string(&p)?), changed(&p))))
    }
    /// Writes it. The version before stays in a folder beside, and is the answer.
    pub fn put(&self, name: &str, text: &str) -> AreaResult<Option<String>> {
        let p = self.file(name)?;
        let was = self.old(name, &p)?;
        if was.as_deref() != Some(text) {
            // Where the programming was read from stays true only as long as it is that programming. An older version kept
            // that path in the plan: it goes beside it now.
            let scripts = |t: &str| serde_json::from_str::<Value>(t).map(|v| (v["programming"].clone(), v["programming names"].clone())).ok();
            match self.beside(SOURCE, name) {
                Some(s) if was.as_deref().and_then(scripts) == scripts(text) => self.note(SOURCE, name, &s)?,
                Some(_) => { let _ = std::fs::remove_file(self.side(SOURCE, name)?); }
                None => {}
            }
            crate::load::write_private(&p, text.as_bytes())?
        }
        Ok(was.map(clean_text))
    }
    pub fn remove(&self, name: &str) -> AreaResult<String> {
        let p = self.file(name)?;
        let was = self.old(name, &p)?.ok_or_else(|| AreaError::not_found(format!("There is no plan called \"{name}\" on this computer.")))?;
        std::fs::remove_file(&p)?;
        for w in [LOADED, SOURCE] { let _ = std::fs::remove_file(self.side(w, name)?); }
        // Like the plan itself, its proposal is not gone for somebody who looks.
        let _ = std::fs::rename(self.side(FROM, name)?, self.dir.join("before").join(Self::name(name)?).join("from.json"));
        Ok(clean_text(was))
    }
    /// The older versions go along with it.
    pub fn rename(&self, from: &str, to: &str) -> AreaResult<()> {
        let (a, z) = (self.file(from)?, self.file(to)?);
        if !a.is_file() { return Err(AreaError::not_found(format!("There is no plan called \"{from}\" on this computer."))) }
        if a == z { return Ok(()) }
        // On some computers "Smith" and "smith" are one file: that is no other plan.
        if z.exists() && !from.eq_ignore_ascii_case(to) { return Err(AreaError::conflict(format!("There is already a plan called \"{to}\"."))) }
        std::fs::rename(&a, &z)?;
        let old = |n: &str| Self::name(n).map(|n| self.dir.join("before").join(n));
        if old(from)?.is_dir() && !old(to)?.exists() { let _ = std::fs::rename(old(from)?, old(to)?); }
        for w in [LOADED, FROM, SOURCE] { let _ = std::fs::rename(self.side(w, from)?, self.side(w, to)?); }
        Ok(())
    }
    /// What is known of a plan beside it: when it was loaded ([`LOADED`]), what it was written from ([`FROM`]). It is never in the plan itself.
    pub fn beside(&self, what: &str, name: &str) -> Option<Value> {
        let read = |p: PathBuf| serde_json::from_str::<Value>(&std::fs::read_to_string(p).ok()?).ok();
        let note = read(self.side(what, name).ok()?);
        // A plan of 0.2.24 or 0.2.25 that was not written since still has it inside.
        if what == SOURCE { return note.or_else(|| old_source(&read(self.file(name).ok()?)?)) }
        let mut note = note?;
        if note["plan"].is_object() { note["plan"] = clean(note["plan"].take()) }
        Some(note)
    }
    pub fn note(&self, what: &str, name: &str, v: &Value) -> AreaResult<()> { Ok(crate::load::write_private(&self.side(what, name)?, v.to_string().as_bytes())?) }
    fn side(&self, what: &str, name: &str) -> AreaResult<PathBuf> { Ok(self.dir.join(what).join(format!("{}.json", Self::name(name)?))) }
    /// Puts a copy of what is there aside.
    fn old(&self, name: &str, p: &Path) -> AreaResult<Option<String>> {
        if !p.is_file() { return Ok(None) }
        let text = std::fs::read_to_string(p)?;
        let dir = self.dir.join("before").join(Self::name(name)?);
        let mut now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        while dir.join(format!("{now}.json")).exists() { now += 1 }
        crate::load::write_private(&dir.join(format!("{now}.json")), text.as_bytes())?;
        let mut all: Vec<PathBuf> = std::fs::read_dir(&dir)?.flatten().map(|e| e.path()).collect();
        all.sort();
        for p in all.iter().take(all.len().saturating_sub(OLD)) { let _ = std::fs::remove_file(p); }
        Ok(Some(text))
    }
}

pub fn no_words(file: &str) -> String { format!("No words could be read out of {file}.") }
/// What a plan was written from, with more added to it.
pub fn joined(had: Option<Value>, files: &[Value], text: &str) -> Value {
    let had = had.unwrap_or(Value::Null);
    let all: Vec<Value> = list(&had["files"]).iter().chain(files).cloned().collect();
    let parts: Vec<&str> = [had["text"].as_str().unwrap_or("").trim(), text.trim()].into_iter().filter(|t| !t.is_empty()).collect();
    json!({ "files": all, "text": parts.join("\n\n") })
}

/// What to give an AI so that it writes the plan: how a plan is written, the drivers that are here, and what the house should have.
/// `joined`: it works with this program and looks all that up itself.
pub fn brief(text: &str, name: &str, joined: bool, lib: Option<&Library>) -> String {
    let house = match text.trim() { "" => "(Put the proposal here, or say in your own words what the house should have.)", t => t };
    if joined {
        let name = if name.trim().is_empty() { "the name of the house".to_string() } else { format!("\"{}\"", name.trim()) };
        return format!("Make a Control4 project from what is below, with the tools of the program Composer (the MCP server on this computer).\n\n\
1. Read how a plan is written: c4_call with area \"plan\", op \"help\", args {{\"example\": true}}.\n\
2. Write the plan. Find the drivers with area \"drivers\", op \"search\" and op \"online_search\". Leave out what the text does not say, and tell me about it.\n\
3. Keep it with area \"plan\", op \"keep\", under {name}. I see it on the page Plan while you work, so keep it often.\n\
4. Ask op \"check\" and correct what it lists, until nothing is left that you can solve. Do not load it: I look through it first.\n\n# What the house should have\n\n{house}\n");
    }
    let drivers = lib.map(|l| {
        let rows: Vec<String> = l.drivers.iter().filter(|d| d.source == "file" && !d.latest.agent).map(|d| { let d = &d.latest; format!("{} | {} | {} {} | {}", d.file, d.name, d.manufacturer, d.model, d.proxies.join(", ")) }).collect();
        format!("\n# Drivers on this computer\n\nTake one of these when it fits. Where none does, leave `driver` out: the program finds it with me.\n\nFile | Name | Maker and model | Kind\n{}\n", rows.join("\n"))
    }).unwrap_or_default();
    format!("Write a plan for a Control4 house from what is at the end of this text. Answer with the plan as one JSON object, and after it in a few plain sentences what you left out or were not sure about. I put the plan into the program Composer, which checks it and makes the project.\n\n{}\n{drivers}\n# What the house should have\n\n{house}\n", crate::FORMAT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_file_is_readable_and_the_same_plan() {
        let plan: Value = serde_json::from_str(crate::EXAMPLE).unwrap();
        let text = pretty(&plan);
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), plan);
        assert_eq!(pretty(&read(&text).unwrap()), text);
        // A device has a line of its own, and the parts of the plan have their order.
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines.iter().filter(|l| l.starts_with("    { \"name\": ")).count() >= list(&plan["devices"]).len(), "{text}");
        assert!(text.find("\"house\"").unwrap() < text.find("\"floors\"").unwrap() && text.find("\"devices\"").unwrap() < text.find("\"scripts\"").unwrap());
        assert!(lines.iter().all(|l| l.len() < 260), "{:?}", lines.iter().find(|l| l.len() >= 260));
    }

    #[test]
    fn a_plan_out_of_an_answer() {
        assert_eq!(read("Here it is:\n```json\n{ \"house\": \"A {B}\" }\n```\nI left out the pool.").unwrap(), json!({ "house": "A {B}" }));
        assert!(read("no plan at all").is_err() && read("[1]").is_err() && read("{ \"a\": }").unwrap_err().message.contains("not readable"));
    }

    #[test]
    fn kept_changed_and_taken_back() {
        let dir = tempfile::tempdir().unwrap();
        let s = Shelf::at(dir.path());
        assert!(s.all().is_empty() && s.get("Smith").unwrap().is_none());
        assert_eq!(s.put("Smith / Main St.", "{\"house\":\"Smith\"}").unwrap(), None);
        assert_eq!(s.put("Smith Main St", "{\"house\":\"Smith 2\"}").unwrap().as_deref(), Some("{\"house\":\"Smith\"}"));
        let all = s.all();
        assert_eq!((all.len(), &all[0]["name"], &all[0]["house"]), (1, &json!("Smith Main St"), &json!("Smith 2")));
        s.put("Jones", "{}").unwrap();
        assert!(s.rename("Smith Main St", "Jones").is_err() && s.rename("Nobody", "X").is_err());
        s.rename("Smith Main St", "Smith").unwrap();
        s.rename("Smith", "Smith Main St").unwrap();
        s.remove("Jones").unwrap();
        assert_eq!(s.remove("Smith Main St").unwrap(), "{\"house\":\"Smith 2\"}");
        assert!(s.all().is_empty() && s.remove("Smith Main St").is_err());
        // What is known beside a plan goes where the plan goes.
        s.put("Cabin", "{}").unwrap();
        s.note(LOADED, "Cabin", &json!({ "at": 5 })).unwrap();
        s.note(FROM, "Cabin", &json!({ "text": "Two rooms." })).unwrap();
        s.rename("Cabin", "Lodge").unwrap();
        assert!(s.beside(LOADED, "Cabin").is_none() && s.beside(LOADED, "Lodge").unwrap()["at"] == 5 && s.beside(FROM, "Lodge").unwrap()["text"] == "Two rooms." && s.all().len() == 1);
        s.remove("Lodge").unwrap();
        assert!(s.beside(LOADED, "Lodge").is_none() && s.beside(FROM, "Lodge").is_none());
        // Both versions are still there for somebody who looks.
        assert_eq!(std::fs::read_dir(dir.path().join("before/Smith Main St")).unwrap().count(), 2);
        assert!(Shelf::name("../..").is_err() && Shelf::name("a/../../b").unwrap() == "a .. .. b");
    }
}
