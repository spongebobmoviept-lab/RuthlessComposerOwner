//! Write a plan's captured programming INTO a saved Control4 project (`.c4p`) on disk.
//!
//! The inverse of `from_file`'s capture. Every reference in every script is pointed at the TARGET
//! project's OWN items, matched BY NAME against the target read as a house (so the same naming is
//! used on both sides). It never keeps a source number: a reference that cannot be matched with
//! confidence leaves its step out and is listed. The result is written to a NEW file and only put
//! in place after it has been read back and checked — so a wrong or half-written result is never
//! kept, and the original is never touched. No controller is involved.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

use crate::drivers::Drivers;
use crate::house::{self, House};

/// In a plan: which saved project its programming was read from, as the sha256 of its project.xml. It says nothing about the
/// house or this computer. Where the target is the very same project every number means the same, also one nobody has a name for.
pub(crate) const PROJECT: &str = "programming project";
pub(crate) fn mark(xml: &str) -> String { use sha2::Digest; sha2::Sha256::digest(xml.as_bytes()).iter().map(|b| format!("{b:02x}")).collect() }

/// `write_programming`: take the programming a source plan holds and write it into a copy of a
/// target `.c4p`, every reference remapped to the target's own items by name.
pub async fn write_programming(ctx: &Ctx, a: &Args) -> AreaResult {
    if !a.bool_or("confirm", false)? {
        return Err(AreaError::bad_request("This writes programming into a copy of a project file. Set confirm: true to do it."));
    }
    let plan = crate::load::plan_of(ctx, a)?;
    let names = plan.get("programming names").cloned().unwrap_or(Value::Null);
    let programs: Vec<Value> = plan.get("programming").and_then(Value::as_array).cloned().unwrap_or_default();
    if programs.is_empty() {
        return Err(AreaError::bad_request("This plan carries no programming to write. Make it with from_house or from_file from a house that has programming."));
    }
    let into = PathBuf::from(a.str("into")?.trim());
    let out = match a.opt_str("out")?.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        Some(s) => PathBuf::from(s),
        None => default_out(&into),
    };
    let overwrite = a.bool_or("overwrite", false)?;
    // Where the source programming came from (for the driver-variable byte-for-byte check): an explicit
    // source_file, else the path the source was given by, else what stands beside the plan that is kept here (a plan
    // itself never says it).
    let by_name = a.get("plan").is_none_or(Value::is_null);
    let source_file = a.opt_str("source_file")?.map(|s| s.trim().to_string())
        .or_else(|| a.opt_str("path").ok().flatten().map(|s| s.trim().to_string()))
        .or(match a.opt_str("name")? { Some(n) if by_name => crate::keep::Shelf::new(ctx)?.beside(crate::keep::SOURCE, n).and_then(|s| s["path"].as_str().map(str::to_string)), _ => None })
        .map(PathBuf::from);
    let map = asked_map(a)?;

    // Data-loss guard: compare RESOLVED paths, not text, so "SAME.C4P" / "../in/same.c4p" can't open
    // the original for writing while it is being read. The write also goes to a temp file first.
    if same_file(&into, &out) {
        return Err(AreaError::bad_request("out must be a different file from into: the original project is never written over."));
    }
    if out.exists() && !overwrite {
        return Err(AreaError::bad_request(format!("{} already exists. Set overwrite: true to replace it.", out.display())));
    }

    let summary = tokio::task::spawn_blocking(move || -> Result<Value, String> {
        run(&into, &out, &Source { plan: &plan, names: &names, programs: &programs, file: source_file.as_deref() }, &map)
    })
    .await
    .map_err(|e| AreaError::internal(e.to_string()))?
    .map_err(AreaError::bad_request)?;
    Ok(summary)
}

/// What is written: the plan, what it says of every number its programming uses, the scripts, and the saved project they came out of.
struct Source<'a> { plan: &'a Value, names: &'a Value, programs: &'a [Value], file: Option<&'a Path> }

/// `map`: a device of the source, and what it is called in the target.
fn asked_map(a: &Args) -> AreaResult<Vec<(String, String)>> {
    let bad = || AreaError::bad_request("map says which device of the source is which of the target, like { \"Den->Lamp\": \"Den->Floor Lamp\" }.");
    match a.get("map").filter(|m| !m.is_null()) {
        None => Ok(vec![]),
        Some(m) => m.as_object().ok_or_else(bad)?.iter().map(|(k, v)| Ok((k.trim().to_string(), v.as_str().map(str::trim).filter(|v| !v.is_empty()).ok_or_else(bad)?.to_string()))).collect(),
    }
}

/// A house gives two devices of one name in one room a name each, and says so in a sentence: the two names out of it.
fn both_names(said: &str) -> Vec<String> {
    let read = || {
        let (own, rest) = said.strip_prefix("Two are called \"")?.split_once("\" in ")?;
        let (room, other) = rest.rsplit_once(": one of them is \"")?;
        Some(vec![format!("{room}->{own}"), format!("{room}->{}", other.strip_suffix("\" in the plan")?)])
    };
    read().unwrap_or_default()
}
/// Which of two with one name is meant nobody can tell.
fn twice(said: &[String], name: &str) -> bool {
    let Some((room, own)) = name.split_once("->") else { return false };
    said.iter().any(|s| s.starts_with(&format!("Two are called \"{own}\" in {room}:")))
}
/// The one of `all` that is called so, also when only big and small letters differ.
fn one_of<'n>(all: &'n BTreeMap<String, String>, wish: &str, said: &[String], whose: &str) -> Result<&'n str, String> {
    let found: Vec<&String> = match all.get_key_value(wish) { Some((k, _)) => vec![k], None => all.keys().filter(|k| k.eq_ignore_ascii_case(wish)).collect() };
    match found[..] {
        [n] if !twice(said, n) => Ok(n),
        [] => Err(format!("map: {whose} has no device \"{wish}\". Write it as Room->Name.")),
        _ => Err(format!("map: more than one device of {whose} is called \"{wish}\", so it is not clear which one is meant. Give them different names first.")),
    }
}
/// The devices of the source by name, with their driver: all of the plan, and those its scripts speak of.
fn source_devices(plan: &Value, names: &Value) -> BTreeMap<String, String> {
    let text = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    let mut all: BTreeMap<String, String> = plan["devices"].as_array().into_iter().flatten().map(|d| (format!("{}->{}", text(d, "room"), text(d, "name")), text(d, "driver"))).collect();
    for (k, v) in names.as_object().into_iter().flatten() {
        if let (true, Some(n)) = (k.starts_with("item:") && v["agent"] != true && v["room"] != true, v["name"].as_str()) { all.insert(n.into(), text(v, "driver")); }
        if let (true, Some(of)) = (v["driver_variable"] == true, v["of"].as_str()) { all.entry(of.into()).or_default(); }
    }
    all
}
/// Checks every pair of `map` against both sides, with the names as they are written there.
fn checked_map(map: &[(String, String)], source: &BTreeMap<String, String>, said: &[String], target: &BTreeMap<String, String>, there: &[String]) -> Result<BTreeMap<String, String>, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for (old, new) in map {
        let (old, new) = (one_of(source, old, said, "the source")?, one_of(target, new, there, "the target")?);
        if let Some((first, _)) = out.iter().find(|(_, n)| *n == new) { return Err(format!("map: \"{first}\" and \"{old}\" cannot both become \"{new}\": the scripts of two devices would run on one.")) }
        if out.insert(old.into(), new.into()).is_some() { return Err(format!("map: \"{old}\" stands there twice.")) }
    }
    // One that keeps its name takes its place in the target too.
    match out.iter().find(|(_, new)| source.contains_key(*new) && !out.contains_key(*new)) {
        Some((old, new)) => Err(format!("map: \"{old}\" cannot become \"{new}\": the source has a \"{new}\" of its own, and the scripts of two devices would run on one.")),
        None => Ok(out),
    }
}
/// The names of the source as the target calls them.
fn renamed(names: &Value, map: &BTreeMap<String, String>) -> Value {
    let mut out = names.clone();
    for (k, v) in out.as_object_mut().into_iter().flatten() {
        let key = if k.starts_with("item:") && v["agent"] != true && v["room"] != true { "name" } else if v["driver_variable"] == true { "of" } else { continue };
        if let Some(new) = v[key].as_str().and_then(|n| map.get(n)).cloned() { v[key] = json!(new) }
    }
    out
}

fn default_out(into: &Path) -> PathBuf {
    let stem = into.file_stem().and_then(|s| s.to_str()).unwrap_or("project");
    let ext = into.extension().and_then(|s| s.to_str()).unwrap_or("c4p");
    into.with_file_name(format!("{stem}-with-programming.{ext}"))
}

/// Same file on disk, by resolved path (case and `..` folded away), even when `out` does not exist yet.
fn same_file(into: &Path, out: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).ok();
    let out_resolved = canon(out).or_else(|| {
        let parent = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
        Some(canon(parent)?.join(out.file_name()?))
    });
    match (canon(into), out_resolved) {
        (Some(a), Some(b)) => a == b,
        _ => into == out,
    }
}

// ----------------------------------------------------------------------------- the work

struct Report {
    written: usize,
    captured: usize,
    events: usize,
    names_mapped: usize,
    not_mapped: Vec<Value>,
    replaced: Vec<String>,
    left_target_alone: Vec<String>,
}

fn run(into: &Path, out: &Path, source: &Source, map: &[(String, String)]) -> Result<Value, String> {
    let (programs, source_file) = (source.programs, source.file);
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let xml = crate::extract_c4p(into, tmp.path())?;
    let root = Element::parse(&xml).map_err(|e| format!("The target project could not be read: {e}"))?;
    let dir = tmp.path().to_path_buf();
    let dr = Drivers::new(move |f| Some(dir.join(f)).filter(|p| p.is_file()));
    let target = house::House::read(&root, &dr);
    let proj = c4_area_programming::remap::proj_from_project(&root);
    let mut lut = Lut::build(&target, &root);
    // With a map somebody wants something moved, also within one project.
    lut.same = map.is_empty() && source.plan[PROJECT].as_str().is_some_and(|m| m == mark(&xml));

    // Devices that are called differently in the target. From here on the source is read with the names of the target, so
    // that finding, writing and reading back all speak of the same ones.
    let theirs: BTreeMap<String, String> = lut.devs.keys().cloned().collect();
    let mut ours = source_devices(source.plan, source.names);
    let said: Vec<String> = source.plan["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    let map = checked_map(map, &ours, &said, &theirs, &target.twice)?;
    lut.twice = said.iter().chain(&target.twice).flat_map(|s| both_names(s)).collect();
    let names = &renamed(source.names, &map);
    ours = ours.into_iter().map(|(n, d)| (map.get(&n).cloned().unwrap_or(n), d)).collect();

    // Driver files, for the driver-variable safety check (only if the source file is given too).
    let target_drivers = read_drivers(tmp.path());
    let (src_tmp, source_drivers) = match source_file {
        Some(sf) => {
            let st = tempfile::tempdir().map_err(|e| e.to_string())?;
            let _ = crate::extract_c4p(sf, st.path());
            let drv = read_drivers(st.path());
            (Some(st), Some(drv))
        }
        None => (None, None),
    };
    // What the driver of a light says of itself: one that does not dim lacks what only a dimmer has.
    let from_source = Drivers::new(|f| src_tmp.as_ref().map(|t| t.path().join(f)).filter(|p| p.is_file()));
    lut.flat = target.devs.iter().enumerate().filter(|(_, d)| does_not_dim(if dr.has(&d.file) { &dr } else { &from_source }, &d.file)).map(|(n, _)| n).collect();

    let mut rep = Report { written: 0, captured: 0, events: 0, names_mapped: 0, not_mapped: vec![], replaced: vec![], left_target_alone: vec![] };
    let mut mapped_keys = std::collections::BTreeSet::new();
    let mut all_keys = std::collections::BTreeSet::new();
    let mut to_write: Vec<Wrote> = vec![];
    let mut owners: Vec<String> = vec![];
    // For what is said of `map`: what the steps that were written use, everything the source speaks of, and why something was refused.
    let (mut written_keys, mut spoken) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    let mut refused: BTreeMap<String, String> = BTreeMap::new();
    // Every (owner, event) already claimed this run, so no second event can overwrite it silently.
    let mut targets_written: std::collections::HashSet<(i64, i64)> = std::collections::HashSet::new();

    for ev in programs {
        let on = ev.get("on").and_then(Value::as_str).unwrap_or("an event").to_string();
        let device = ev.get("device").and_then(Value::as_i64).unwrap_or(0);
        let event = ev.get("event").and_then(Value::as_i64).unwrap_or(0);
        let off = ev.get("off").and_then(Value::as_bool).unwrap_or(false);
        let script = ev.get("script").cloned().unwrap_or(Value::Array(vec![]));
        let captured = c4_area_programming::remap::step_count(&script).map_err(|e| e.message)?;
        rep.captured += captured;
        spoken.insert(format!("item:{device}"));
        spoken.extend(c4_area_programming::remap::uses_of(&script).map_err(|e| e.message)?);

        // The event's owner, by name/kind (never a number fallback).
        let Some(owner) = lut.owner(device, names) else {
            let key = format!("item:{device}");
            refused.entry(key.clone()).or_insert_with(|| "what starts its scripts does not fit that device".into());
            rep.not_mapped.push(advised(json!({ "at": on, "reason": format!("the event's owner (\"{}\") is not in this project, so its script has nowhere to go", lut.owner_name(device, names, &on)), "steps": captured }), lut.suggest(&key, names, &ours)));
            continue;
        };
        if let Some(why) = lut.doubt(owner, device, owner_name_of(names, device)) {
            rep.not_mapped.push(json!({ "at": on, "reason": why, "steps": captured }));
            continue;
        }
        let owner_info = names.get(format!("item:{device}"));
        let owner_is_agent = owner_info.and_then(|i| i.get("agent")).and_then(Value::as_bool) == Some(true);
        // The event number. For a variable-triggered event it is the variable's id, for a schedule/
        // timer/macro/custom-button event it is the agent entry's id — both re-found by NAME. For a
        // normal device it is a driver event number and stays.
        let event_new = if lut.same {
            event
        } else if device == 100_001 {
            match ev.get("trigger").and_then(|t| t.get("variable")).and_then(Value::as_str) {
                Some(var) => match lut.project_var(var) {
                    Some(id) => id,
                    None => { rep.not_mapped.push(json!({ "at": on, "reason": format!("the variable \"{var}\" this event watches is not in this project"), "steps": captured })); continue; }
                },
                None => { rep.not_mapped.push(json!({ "at": on, "reason": "this event watches a variable the file could not name, so it cannot be re-found here", "steps": captured })); continue; }
            }
        } else if owner_is_agent {
            // A timer-triggered event carries its trigger's id OFFSET by a multiple of 100000 (a timer
            // id of 1 shows as event 100001). The entry was named without that offset at capture; find
            // the entry by name in the target and re-apply the same offset block to the target's id.
            let offset = event - event.rem_euclid(100_000);
            match ev.get("trigger").and_then(|t| t.get("entry")).and_then(Value::as_str) {
                Some(entry) => match lut.agent_entry(owner, entry) {
                    Some(id) => offset + id,
                    None => { rep.not_mapped.push(json!({ "at": on, "reason": format!("the entry \"{entry}\" this event is triggered by is not in this project's matching agent (or more than one entry has that name there)"), "steps": captured })); continue; }
                },
                None => { rep.not_mapped.push(json!({ "at": on, "reason": "this event is triggered by an agent entry the file could not name, so it cannot be re-found here", "steps": captured })); continue; }
            }
        } else {
            event
        };

        // COLLISION GUARD: two captured events must never resolve to the same place in the target. If
        // they do (two custom buttons of one name once collapsed onto a single id), writing the second
        // would silently overwrite the first. Leave the loser out and list it, rather than lose a step.
        if !targets_written.insert((owner, event_new)) {
            rep.not_mapped.push(json!({ "at": on, "reason": "another event already writes to this same trigger in the project, so writing this one too would overwrite it — left out for a person to resolve (two sources that map to one target)", "steps": captured }));
            continue;
        }

        // Resolve every reference the script uses — or leave its step out. Never keep an old number.
        let keys = c4_area_programming::remap::uses_of(&script).map_err(|e| e.message)?;
        let mut now: BTreeMap<String, Option<String>> = BTreeMap::new();
        let mut why: HashMap<String, String> = HashMap::new();
        for k in &keys {
            all_keys.insert(k.clone());
            match lut.resolve(k, names, source_drivers.as_ref(), &target_drivers) {
                Ok(tk) => { now.insert(k.clone(), Some(tk)); mapped_keys.insert(k.clone()); }
                Err(e) => { now.insert(k.clone(), None); refused.entry(k.clone()).or_insert_with(|| e.clone()); why.insert(k.clone(), e); }
            }
        }
        let rw = c4_area_programming::remap::rewrite_event(&proj, &script, &now).map_err(|e| e.message)?;
        let left: usize = rw.left_out.iter().map(|l| l.steps).sum();
        if rw.written + left != captured { return Err(format!("{} of the {captured} steps of \"{on}\" would be lost without being listed, so nothing was saved", captured.saturating_sub(rw.written + left))) }
        for ls in &rw.left_out {
            let reason = ls.keys.first().map(|k| why.get(k).cloned().unwrap_or_else(|| lut.reason(k, names))).unwrap_or_else(|| "a reference could not be matched".into());
            rep.not_mapped.push(advised(json!({ "at": on, "step": ls.text, "reason": reason, "steps": ls.steps }), ls.keys.iter().find_map(|k| lut.suggest(k, names, &ours))));
        }
        rep.written += rw.written;

        if rw.written == 0 {
            // Nothing of this event survived. Do NOT empty the target's own programming for it.
            if target_has_programming(&root, owner, event_new) {
                rep.left_target_alone.push(on.clone());
            }
            continue;
        }
        // It stands there already, line for line: then nothing of it is touched.
        let there = target.programs.iter().find(|e| e["device"].as_i64() == Some(owner) && e["event"].as_i64() == Some(event_new));
        let keep = match there { Some(t) => t["off"].as_bool().unwrap_or(false) == off && c4_area_programming::remap::same_script(&t["script"], &rw.script).map_err(|e| e.message)?, None => false };
        if !keep && target_has_programming(&root, owner, event_new) {
            rep.replaced.push(on.clone());
        }
        rep.events += 1;
        // A step can be left out for one thing it uses although another one was found: only what is in a written step was used.
        let there: std::collections::HashSet<String> = c4_area_programming::remap::uses_of(&rw.script).map_err(|e| e.message)?.into_iter().collect();
        written_keys.extend(now.iter().filter(|(_, to)| to.as_ref().is_some_and(|t| there.contains(t))).map(|(k, _)| k.clone()));
        owners.push(format!("item:{device}"));
        to_write.push(Wrote { owner, event: event_new, off, xml: rw.codeitems_xml, expected: rw.script, src_device: device, src_event: event, keep, whole: left == 0 });
    }
    rep.names_mapped = mapped_keys.len();

    // Build the new project and write it to a TEMP file, then verify, then move into place.
    let new_xml = splice(&root, &to_write);
    let part = out.with_extension(format!("{}.part", out.extension().and_then(|e| e.to_str()).unwrap_or("c4p")));
    let _ = std::fs::remove_file(&part);
    rewrite_c4p(into, &part, &new_xml)?;

    // VERIFY by reading the written file back: numbers -> names, compared with the source. This can
    // fail — if any step did not land on the item with the same name as in the source, the result is
    // thrown away and nothing is published. It returns the steps actually found in the written file.
    let read_back = match verify(&part, names, programs, &to_write, lut.same) {
        Ok(n) => n,
        Err(bad) => {
            let _ = std::fs::remove_file(&part);
            return Err(format!("The written programming did not read back correctly, so nothing was saved: {bad}"));
        }
    };
    // Atomic publish.
    std::fs::rename(&part, out).map_err(|e| format!("The result could not be put in place: {e}"))?;

    // Whether a pair of `map` was of use: a step was written through it, or why not.
    let mapping = |old: &String, new: &String| {
        let of = |k: &&String| [&names[k.as_str()]["name"], &names[k.as_str()]["of"]].contains(&&json!(new));
        if written_keys.iter().chain(&owners).any(|k| of(&k)) { return json!({ "from": old, "to": new, "used": true }) }
        let why = refused.iter().find(|(k, _)| of(k)).map(|x| x.1.clone()).unwrap_or_else(|| if spoken.iter().any(|k| of(&k)) { "the steps that use it were left out for another reason, see not_mapped".into() } else { "no script of the source uses it".into() });
        json!({ "from": old, "to": new, "used": false, "reason": why })
    };
    // Honest, and able to be false: every captured step is accounted for only if the file really holds
    // the steps we meant to write (read back) AND the rest are listed as not mapped.
    let left = rep.not_mapped.iter().map(|n| n["steps"].as_u64().unwrap_or(0) as usize).sum::<usize>();
    let all = read_back == rep.written && rep.captured == read_back + left;
    // What counts for the person: is it all there. Left out and listed is not all there.
    let complete = all && left == 0 && rep.not_mapped.is_empty();
    let result = if complete { format!("All {} steps are in the new file. It was read back and held against the source.", rep.captured) }
        else { format!("NOT complete: {left} of {} steps are missing in the new file. not_mapped says which and why. What was written was read back and is right.{}", rep.captured, if source_file.is_none() { " With source_file (the saved project it came from) more of them can often be written." } else { "" }) };
    Ok(json!({
        "result": result,
        "complete": complete,
        "left_out": left,
        "result_path": out.display().to_string(),
        "written": rep.written,
        "captured": rep.captured,
        "events": rep.events,
        "names_mapped": rep.names_mapped,
        "mappings": map.iter().map(|(old, new)| mapping(old, new)).collect::<Vec<_>>(),
        "names_total": all_keys.len(),
        "not_mapped": rep.not_mapped,
        "replaced_target_programming": rep.replaced,
        "left_target_programming_alone": rep.left_target_alone,
        "all_accounted": all,
        "verified": complete,
    }))
}

// ----------------------------------------------------------------------------- target lookups

/// A target device: its item id and, by part number, each part's item id and driver file.
struct Dev2 {
    id: i64,
    parts: Vec<(Option<i64>, String)>,
}

/// The item in a key: `item:<d>`, `var:<d>,<v>`.
fn number_of(key: &str) -> i64 { key.split_once(':').and_then(|(_, k)| k.split(',').next()?.trim().parse().ok()).unwrap_or(-1) }
fn owner_name_of(names: &Value, device: i64) -> &str {
    let i = &names[format!("item:{device}").as_str()];
    if i["agent"] == true || i["room"] == true { "" } else { i["name"].as_str().unwrap_or("") }
}

/// Everything in the target needed to find a captured reference again by name.
struct Lut {
    /// (arrow name "Room->Device", device driver file) -> device indices. More than one = ambiguous.
    devs: HashMap<(String, String), Vec<usize>>,
    dev: Vec<Dev2>,
    /// "Variables->Name" -> project variable ids. More than one = ambiguous.
    vars: HashMap<String, Vec<i64>>,
    /// room name -> room id (rooms can own events and be acted on).
    rooms: HashMap<String, Vec<i64>>,
    /// agent driver file (lower-case) -> agent item ids. Variables (100001) is handled directly.
    agents: HashMap<String, Vec<i64>>,
    /// agent item id -> its element, for looking up the agent's named entries.
    agent_elem: HashMap<i64, Element>,
    /// device/part item id -> its driver variables as (variable id, name): a driver variable is
    /// re-found by NAME at the same item, so the target holding no driver files is no obstacle.
    dev_vars: HashMap<i64, Vec<(i64, String)>>,
    /// device indices whose driver file says that the light does not dim.
    flat: std::collections::HashSet<usize>,
    /// The target is the very project the programming was read from: every number stays what it is.
    same: bool,
    /// "Room->Name" of devices that share their name with another one of that room, here or in the source.
    twice: std::collections::HashSet<String>,
}
/// The variables of the light part (`light_v2.c4i`) that only a light that dims has: PRESET_LEVEL. Measured: the panel's
/// non-dimmable light has the same part, byte for byte, and all of its variables but this one.
const LIGHT_PART: &str = "light_v2.c4i";
const DIMS_ONLY: [&str; 1] = ["1006"];
fn does_not_dim(dr: &Drivers, file: &str) -> bool {
    dr.xml(file).is_some_and(|x| x.child("capabilities").and_then(|c| c.child_text("dimmer")).is_some_and(|t| t.trim().eq_ignore_ascii_case("false")))
}
fn advised(mut row: Value, suggestion: Option<Value>) -> Value { if let Some(s) = suggestion { row["suggestion"] = s } row }
impl Lut {
    fn build(h: &House, root: &Element) -> Lut {
        let mut devs: HashMap<(String, String), Vec<usize>> = HashMap::new();
        let mut dev = vec![];
        for (n, d) in h.devs.iter().enumerate() {
            let room = h.rooms.get(d.room).map(|r| r.name.as_str()).unwrap_or("");
            devs.entry((format!("{room}->{}", d.name), d.file.clone())).or_default().push(n);
            let parts = d.parts.iter().enumerate().map(|(p, id)| (id.as_ref().and_then(|s| s.trim().parse().ok()), d.part_files.get(p).and_then(|f| f.clone()).unwrap_or_default())).collect();
            dev.push(Dev2 { id: d.id.trim().parse().unwrap_or(0), parts });
        }
        let mut vars: HashMap<String, Vec<i64>> = HashMap::new();
        for (id, v) in &h.vars {
            if let (Some(name), Ok(vid)) = (v.get("name").and_then(Value::as_str), id.trim().parse::<i64>()) {
                vars.entry(format!("Variables->{name}")).or_default().push(vid);
            }
        }
        // Every driver variable in the target project, by the item it belongs to. The project lists
        // these even when the .c4p carries no driver files, so a name match here needs no driver bytes.
        let mut dev_vars: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
        for v in root.child("variables").into_iter().flat_map(|vs| &vs.children) {
            let dev_id = crate::house::either(v, "deviceid").trim().parse::<i64>().unwrap_or(0);
            if dev_id == 100_001 || dev_id == 0 { continue; }
            let name = crate::house::either(v, "name").trim().to_string();
            // Also one without a name (most saved projects give none): that it is there says something too.
            if let Ok(vid) = crate::house::either(v, "variableid").trim().parse::<i64>() {
                dev_vars.entry(dev_id).or_default().push((vid, name));
            }
        }
        let mut rooms: HashMap<String, Vec<i64>> = HashMap::new();
        for r in &h.rooms { if let Ok(id) = r.id.trim().parse() { rooms.entry(r.name.clone()).or_default().push(id); } }
        let (mut agents, mut agent_elem) = (HashMap::<String, Vec<i64>>::new(), HashMap::new());
        for a in root.child("systemitems").into_iter().flat_map(|s| s.iter("item")).filter(|i| crate::drivers::txt(i, "type") == "9") {
            if let Ok(id) = crate::drivers::txt(a, "id").trim().parse::<i64>() {
                let f = crate::house::agent_file_of(a);
                if !f.is_empty() { agents.entry(f).or_default().push(id); }
                agent_elem.insert(id, a.clone());
            }
        }
        Lut { devs, dev, vars, rooms, agents, agent_elem, dev_vars, flat: Default::default(), same: false, twice: Default::default() }
    }

    /// Two of one room have one name: which is which only the order in the project said, and that can be another one here.
    /// It is the same one without a doubt only where it also has the same number.
    fn doubt(&self, found: i64, was: i64, name: &str) -> Option<String> {
        (!self.same && found != was && self.twice.contains(name)).then(|| format!("more than one device is called \"{name}\" (or was, in the source), so it is not clear which one is meant"))
    }

    /// A room by name (an event owner or a step's target). `None` if absent or the name is ambiguous.
    fn room(&self, name: &str) -> Option<i64> {
        match self.rooms.get(name).map(|v| &v[..]) { Some([id]) => Some(*id), _ => None }
    }

    fn device(&self, name: &str, driver: &str) -> Result<usize, String> {
        match self.devs.get(&(name.to_string(), driver.to_string())).map(|v| &v[..]) {
            Some([n]) => Ok(*n),
            Some([]) | None => Err(match self.devs.keys().find(|(n, _)| n == name) {
                Some((_, other)) => format!("\"{name}\" is in this project with another driver ({}, and it was {}), so what the step says could mean something else there", if other.is_empty() { "none" } else { other }, if driver.is_empty() { "none" } else { driver }),
                None => format!("\"{name}\" is not in this project"),
            }),
            Some(_) => Err(format!("\"{name}\" matches more than one device here, so it cannot be placed with confidence")),
        }
    }

    /// The item id for a device reference — the device itself (part absent) or a numbered part.
    fn item_of(&self, n: usize, part: Option<u64>, name: &str) -> Result<i64, String> {
        match part {
            Some(p) => self.dev[n].parts.get(p as usize - 1).and_then(|x| x.0).ok_or_else(|| format!("\"{name}\" has no part {p} in this project")),
            None => Ok(self.dev[n].id),
        }
    }

    /// An agent by kind (its driver file), or Variables by its fixed id. `None` = no confident match.
    fn agent(&self, info: &Value) -> Option<i64> {
        if info.get("name").and_then(Value::as_str) == Some("Variables") { return Some(100_001); }
        let driver = info.get("driver").and_then(Value::as_str)?.to_lowercase();
        match self.agents.get(&driver).map(|v| &v[..]) { Some([id]) => Some(*id), _ => None }
    }

    /// An entry of an agent (schedule, timer, scene, custom button, …) matched BY NAME within that
    /// agent. Unique match only: if the name is not unique in the target (two custom buttons called
    /// "Normal"), `None`, so the caller lists it rather than guessing which one was meant.
    fn agent_entry(&self, agent: i64, name: &str) -> Option<i64> {
        let elem = self.agent_elem.get(&agent)?;
        let entries = crate::house::agent_entries(elem);
        let exact: Vec<i64> = entries.iter().filter(|(_, nm)| nm == name).filter_map(|(id, _)| id.trim().parse().ok()).collect();
        if exact.len() == 1 { return Some(exact[0]); }
        if exact.is_empty() {
            let ci: Vec<i64> = entries.iter().filter(|(_, nm)| nm.eq_ignore_ascii_case(name)).filter_map(|(id, _)| id.trim().parse().ok()).collect();
            if ci.len() == 1 { return Some(ci[0]); }
        }
        None
    }

    fn project_var(&self, name: &str) -> Option<i64> {
        // Unique match only — two project variables of one name is ambiguous, so the caller lists it.
        match self.vars.get(&format!("Variables->{name}")).map(|v| &v[..]) { Some([id]) => Some(*id), _ => None }
    }

    /// The owner of an event, by name/kind. `None` with no confident match (never a number fallback).
    fn owner(&self, device: i64, names: &Value) -> Option<i64> {
        if self.same { return Some(device) }
        let info = names.get(format!("item:{device}"))?;
        let name = info.get("name").and_then(Value::as_str)?;
        if info.get("agent").and_then(Value::as_bool) == Some(true) { return self.agent(info); }
        if info.get("room").and_then(Value::as_bool) == Some(true) { return self.room(name); }
        let driver = info.get("driver").and_then(Value::as_str).unwrap_or("");
        let n = self.device(name, driver).ok()?;
        self.item_of(n, info.get("part").and_then(Value::as_u64), name).ok()
    }
    fn owner_name(&self, device: i64, names: &Value, on: &str) -> String {
        names.get(format!("item:{device}")).and_then(|v| v.get("name")).and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| on.to_string())
    }

    /// Resolve one reference key to the target key it becomes, by name. `Err` = leave the step out.
    fn resolve(&self, key: &str, names: &Value, source_drivers: Option<&HashMap<String, Vec<u8>>>, target_drivers: &HashMap<String, Vec<u8>>) -> Result<String, String> {
        // One that the plan does not speak of came in by hand.
        if self.same && names.get(key).is_some() { return Ok(key.to_string()) }
        let info = names.get(key).cloned().unwrap_or(Value::Null);
        let is = |f: &str| info.get(f).and_then(Value::as_bool) == Some(true);
        if key.starts_with("item:") {
            if is("unresolved") {
                return Err(self.reason(key, names));
            }
            let name = info.get("name").and_then(Value::as_str).ok_or_else(|| self.reason(key, names))?;
            if is("agent") {
                // An agent as a step's target (e.g. a step that acts on the Variables or Lighting agent).
                let id = self.agent(&info).ok_or_else(|| format!("the \"{name}\" agent is not in this project"))?;
                return Ok(format!("item:{id}"));
            }
            if is("room") {
                let id = self.room(name).ok_or_else(|| format!("the room \"{name}\" is not in this project (or more than one has that name)"))?;
                return Ok(format!("item:{id}"));
            }
            let driver = info.get("driver").and_then(Value::as_str).unwrap_or("");
            let n = self.device(name, driver)?;
            let id = self.item_of(n, info.get("part").and_then(Value::as_u64), name)?;
            match self.doubt(id, number_of(key), name) { Some(why) => Err(why), None => Ok(format!("item:{id}")) }
        } else if key.starts_with("var:") {
            if is("project_variable") {
                let name = info.get("name").and_then(Value::as_str).ok_or_else(|| self.reason(key, names))?;
                let bare = name.strip_prefix("Variables->").unwrap_or(name);
                let id = self.project_var(bare).ok_or_else(|| format!("the variable \"{bare}\" is not in this project"))?;
                Ok(format!("var:100001,{id}"))
            } else if is("driver_variable") {
                self.driver_variable(key, &info, source_drivers, target_drivers)
            } else {
                Err(self.reason(key, names))
            }
        } else if key.starts_with("entry:") {
            // An agent entry (scene, schedule, timer, macro, custom button) — resolve the agent by its
            // driver, then the entry within it BY NAME.
            if is("unresolved") || info.get("name").is_none() {
                return Err(self.reason(key, names));
            }
            let name = info.get("name").and_then(Value::as_str).unwrap_or("");
            let agent = self.agent(&info).ok_or_else(|| format!("the agent that holds \"{name}\" is not in this project"))?;
            let id = self.agent_entry(agent, name).ok_or_else(|| format!("the entry \"{name}\" is not in this project's matching agent"))?;
            Ok(format!("entry:{agent},{id}"))
        } else {
            Err(format!("{key} is of a kind that cannot be mapped"))
        }
    }

    /// A driver's own variable: its NUMBER is set by the driver and means nothing in another project,
    /// so re-find it BY NAME at the same device/part. The target lists its variables in project.xml
    /// even when the .c4p holds no driver files, so this recovers cases the old file-identity check
    /// lost. Most saved projects give these variables no name at all, so the check that the driver file
    /// is the same in both, byte for byte, carries most of them. It is not asked where the target itself
    /// tells more: a driver can add variables while it runs, and the old number may be another one there.
    fn driver_variable(&self, key: &str, info: &Value, source_drivers: Option<&HashMap<String, Vec<u8>>>, target_drivers: &HashMap<String, Vec<u8>>) -> Result<String, String> {
        let of = info.get("of").and_then(Value::as_str).ok_or("a driver's own variable with no device named")?;
        let number = key.split_once(',').map(|x| x.1).unwrap_or("");
        let part = info.get("part").and_then(Value::as_u64);
        // The device by name (its own driver may be empty on the type-6, so match by name alone here).
        let n = self.devs.iter().find(|((nm, _), _)| nm == of).and_then(|(_, v)| v.first().copied())
            .ok_or_else(|| format!("the device \"{of}\" (whose driver variable this is) is not in this project"))?;
        let item = self.item_of(n, part, of)?;
        if let Some(why) = self.doubt(item, number_of(key), of) { return Err(why) }
        // What the target lists for that item, and whether it says what they are called.
        let there: &[(i64, String)] = self.dev_vars.get(&item).map_or(&[], Vec::as_slice);
        // PRIMARY: a variable of the same name at that exact item is the same variable — use its number.
        if let Some(name) = info.get("name").and_then(Value::as_str) {
            if let Some((vid, _)) = there.iter().find(|(_, nm)| nm == name) {
                return Ok(format!("var:{item},{vid}"));
            }
            // The target says what its variables are called, and this is none of them.
            if there.iter().any(|(_, nm)| !nm.is_empty()) {
                return Err(format!("a driver's own variable \"{name}\" on \"{of}\": the device in this project has variables, and none of that name, so the step is left for a person to redo"));
            }
        }
        // The target lists the variables of this item, and the number is not among them.
        if !there.is_empty() && !there.iter().any(|(vid, _)| vid.to_string() == number) {
            return Err(format!("a driver's own variable on \"{of}\": the device in this project has no variable {number}, so the step is left for a person to redo"));
        }
        // SECONDARY: the number stays only when the driver file is byte-for-byte the same in both projects.
        let driver = match part {
            Some(p) => self.dev[n].parts.get(p as usize - 1).map(|x| x.1.clone()).unwrap_or_default(),
            None => self.devs.iter().find(|(_, v)| v.first() == Some(&n)).map(|((_, d), _)| d.clone()).unwrap_or_default(),
        }.to_lowercase();
        // The same part in another device: what that device cannot do, its part has no variable for.
        if driver == LIGHT_PART && DIMS_ONLY.contains(&number) && self.flat.contains(&n) {
            return Err(format!("the preset level of \"{of}\": its driver in this project says that the light does not dim, so it has none, and the step is left for a person to redo"));
        }
        let same = matches!((source_drivers.and_then(|s| s.get(&driver)), target_drivers.get(&driver)), (Some(sb), Some(tb)) if sb == tb);
        if same {
            return Ok(format!("var:{item},{number}"));
        }
        Err(match info.get("name").and_then(Value::as_str) {
            Some(name) => format!("a driver's own variable \"{name}\" on \"{of}\": no variable of that name is in this project at that device, so the step is left for a person to redo"),
            None => format!("a driver's own variable on \"{of}\": its number is set by the driver, which could not be confirmed identical here, so the step is left for a person to redo"),
        })
    }

    /// The one device of the same room with the same driver that the source has no name for: it was perhaps only called
    /// differently. As an entry for `map`; it is never applied by itself.
    fn suggest(&self, key: &str, names: &Value, ours: &BTreeMap<String, String>) -> Option<Value> {
        let info = names.get(key)?;
        let name = if key.starts_with("item:") && info["agent"] != true && info["room"] != true { info["name"].as_str()? } else if info["driver_variable"] == true { info["of"].as_str()? } else { return None };
        let (driver, room) = (ours.get(name).filter(|d| !d.is_empty())?, name.split_once("->")?.0);
        if self.devs.keys().any(|(n, _)| n == name) { return None }
        let all: Vec<&str> = self.devs.iter().filter(|((n, d), _)| d.eq_ignore_ascii_case(driver) && !ours.contains_key(n) && n.split_once("->").is_some_and(|x| x.0 == room)).flat_map(|((n, _), v)| v.iter().map(move |_| n.as_str())).collect();
        match all[..] { [one] => Some(json!({ name: one })), _ => None }
    }

    /// A plain-words reason a reference was left rather than guessed.
    fn reason(&self, key: &str, names: &Value) -> String {
        let info = names.get(key);
        let is = |f: &str| info.and_then(|e| e.get(f)).and_then(Value::as_bool) == Some(true);
        let name = info.and_then(|e| e.get("name")).and_then(Value::as_str).unwrap_or("something");
        if key.starts_with("var:") && is("driver_variable") {
            format!("a driver's own variable on \"{}\": its number cannot be trusted across projects, so the step is left for a person to redo", info.and_then(|e| e.get("of")).and_then(Value::as_str).unwrap_or(name))
        } else if is("unresolved") {
            format!("\"{name}\" was not named in the backup it came from, so there is nothing to match it by here")
        } else if key.starts_with("entry:") {
            format!("the entry \"{name}\" is not in this project's matching agent")
        } else if key.starts_with("var:") {
            format!("the variable \"{name}\" is not in this project")
        } else {
            format!("\"{name}\" is not in this project")
        }
    }
}

// ----------------------------------------------------------------------------- splice, zip, verify

/// What a script uses, as the read-back tells it: by name.
struct Used { label: String, /** A driver's own variable: the device it is of, and its number. */ own: Option<(String, String)>, named: bool }
impl Used {
    fn new(key: &str, names: &Value) -> Used {
        let info = names.get(key);
        let own = info.filter(|i| i["driver_variable"] == true).and_then(|i| Some((i["of"].as_str()?.to_string(), key.split_once(',')?.1.to_string())));
        Used { label: c4_area_programming::remap::label(info), own, named: info.is_some_and(|i| i["name"].is_string()) }
    }
    /// A driver's own variable that one of the two projects has no name for is the same one only with the same number on the same device.
    fn is(&self, other: &Used) -> bool {
        match (&self.own, &other.own) { (Some(a), Some(b)) if !(self.named && other.named) => a == b, _ => self.label == other.label }
    }
}

/// One event's programming, rewritten and ready to splice, with the source event it came from (so
/// the read-back check can match them up by meaning).
struct Wrote {
    owner: i64,
    event: i64,
    off: bool,
    xml: String,
    /// The rewritten script as it was meant to be written, for the read-back to compare against.
    expected: Value,
    src_device: i64,
    src_event: i64,
    /// The target has exactly this already.
    keep: bool,
    /// Nothing of the source event was left out.
    whole: bool,
}

fn target_has_programming(root: &Element, device: i64, event: i64) -> bool {
    root.child("event_mgr").into_iter().flat_map(|m| &m.children).any(|c| {
        c.name == "event"
            && c.child_text("deviceid").and_then(|t| t.trim().parse::<i64>().ok()) == Some(device)
            && c.child_text("eventid").and_then(|t| t.trim().parse::<i64>().ok()) == Some(event)
            && c.iter("codeitem").count() > 1
    })
}

fn splice(root: &Element, events: &[Wrote]) -> String {
    let mut root = root.clone();
    let mgr = match root.children.iter_mut().find(|c| c.name == "event_mgr") {
        Some(m) => m,
        None => {
            root.children.push(Element::new("event_mgr"));
            root.children.last_mut().unwrap()
        }
    };
    for Wrote { owner: device, event, off, xml: steps, .. } in events.iter().filter(|w| !w.keep) {
        let is = |c: &Element| {
            c.name == "event"
                && c.child_text("deviceid").and_then(|t| t.trim().parse::<i64>().ok()) == Some(*device)
                && c.child_text("eventid").and_then(|t| t.trim().parse::<i64>().ok()) == Some(*event)
        };
        // In the place of the one that was there.
        let at = mgr.children.iter().position(is).unwrap_or(mgr.children.len());
        mgr.children.retain(|c| !is(c));
        let shell = format!(
            "<codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><subitems>{steps}</subitems><creator>0</creator><creatorstate></creatorstate><enabled>{}</enabled></codeitem>",
            if *off { "False" } else { "True" }
        );
        if let Ok(el) = Element::parse(&format!("<event><deviceid>{device}</deviceid><eventid>{event}</eventid>{shell}</event>")) {
            mgr.children.insert(at, el);
        }
    }
    root.to_xml()
}

fn read_drivers(dir: &Path) -> HashMap<String, Vec<u8>> {
    let mut out = HashMap::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if let (Some(name), Ok(bytes)) = (e.file_name().to_str().map(|s| s.to_lowercase()), std::fs::read(e.path())) {
                out.insert(name, bytes);
            }
        }
    }
    out
}

fn read_project_entry(path: &Path) -> Result<String, String> {
    const MAX: u64 = 256 * 1024 * 1024;
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).map_err(|e| e.to_string())?).map_err(|_| "not a .c4p".to_string())?;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        if f.name().ok().map(|n| n.rsplit(['/', '\\']).next().unwrap_or("").eq_ignore_ascii_case("project.xml")).unwrap_or(false) {
            let mut s = String::new();
            Read::take(&mut f, MAX).read_to_string(&mut s).map_err(|e| e.to_string())?;
            return Ok(s);
        }
    }
    Err("no project.xml".into())
}

/// A copy of `src`, with `project.xml` replaced by `new_xml`; every other entry kept byte for byte.
fn rewrite_c4p(src: &Path, out: &Path, new_xml: &str) -> Result<(), String> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(src).map_err(|e| e.to_string())?).map_err(|_| "not a .c4p".to_string())?;
    let mut w = zip::ZipWriter::new(std::fs::File::create(out).map_err(|e| format!("the result could not be written: {e}"))?);
    let how = zip::write::SimpleFileOptions::default();
    let mut wrote = false;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        let name = match f.name().ok() { Some(n) => n.to_string(), None => continue };
        if f.is_dir() {
            w.add_directory(name.as_str(), how).map_err(|e| e.to_string())?;
            continue;
        }
        let is_project = !wrote && name.rsplit(['/', '\\']).next().unwrap_or("").eq_ignore_ascii_case("project.xml");
        w.start_file(name.as_str(), how).map_err(|e| e.to_string())?;
        if is_project {
            w.write_all(new_xml.as_bytes()).map_err(|e| e.to_string())?;
            wrote = true;
        } else {
            let mut data = Vec::new();
            f.read_to_end(&mut data).map_err(|e| e.to_string())?;
            w.write_all(&data).map_err(|e| e.to_string())?;
        }
    }
    if !wrote {
        return Err("there is no project.xml in the target to replace".into());
    }
    w.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// Read the written `.c4p` back and confirm, BY NAME, that every event we wrote landed on the right
/// item with the right references. The result is captured exactly as a house, so its ids turn back
/// into names the same way the source's did; the two name-sets per event must match.
fn verify(result: &Path, src_names: &Value, src_programs: &[Value], wrote: &[Wrote], same: bool) -> Result<usize, String> {
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let xml = read_project_entry(result).and_then(|_| crate::extract_c4p(result, tmp.path()))?;
    let root = Element::parse(&xml).map_err(|e| e.to_string())?;
    let dir = tmp.path().to_path_buf();
    let dr = Drivers::new(move |f| Some(dir.join(f)).filter(|p| p.is_file()));
    let res = house::House::read(&root, &dr);
    let mut read_back = 0usize;
    // The multiset of reference NAMES a captured event's script uses, turned back from numbers through
    // the project it belongs to (the result through the result house, the source through its own names).
    let names_in = |programs: &[Value], names: &Value, device: i64, event: i64| -> Option<Vec<Used>> {
        let ev = programs.iter().find(|e| e.get("device").and_then(Value::as_i64) == Some(device) && e.get("event").and_then(Value::as_i64) == Some(event))?;
        let script = ev.get("script").cloned().unwrap_or(Value::Array(vec![]));
        let keys = c4_area_programming::remap::uses_of(&script).ok()?;
        Some(keys.iter().map(|k| Used::new(k, names)).collect())
    };
    // Each TARGET event is counted ONCE: if two written events share a place, they collapsed into one
    // in the file and a step was lost — catch it here, independently of the guard that built `wrote`.
    let mut seen_targets: std::collections::HashSet<(i64, i64)> = std::collections::HashSet::new();
    for w in wrote {
        if !seen_targets.insert((w.owner, w.event)) {
            return Err(format!("two written events share the place {}/{}, so they collapsed into one and a step was lost", w.owner, w.event));
        }
        // The result event, read back and turned into names through the TARGET's own structure.
        let r_ev = res.programs.iter().find(|e| e.get("device").and_then(Value::as_i64) == Some(w.owner) && e.get("event").and_then(Value::as_i64) == Some(w.event))
            .ok_or_else(|| format!("the event the write-back placed on {}/{} is not in the written file", w.owner, w.event))?;
        let r_script = r_ev.get("script").cloned().unwrap_or(Value::Array(vec![]));
        read_back += c4_area_programming::remap::step_count(&r_script).unwrap_or(0);

        // AGAINST THE SOURCE ITSELF, not against what was meant to be written: a step that got lost or changed on the way to
        // `expected` is not in `expected` either.
        let of_source = src_programs.iter().find(|e| e["device"].as_i64() == Some(w.src_device) && e["event"].as_i64() == Some(w.src_event)).map(|e| &e["script"]);
        if let (true, Some(src)) = (w.whole, of_source) {
            let as_it_was = if same { c4_area_programming::remap::same_script(src, &r_script) } else { c4_area_programming::remap::step_shapes(src).and_then(|a| Ok(a == c4_area_programming::remap::step_shapes(&r_script)?)) };
            if !as_it_was.map_err(|e| e.message)? { return Err(format!("the event on {}/{} is not the same as in the source, although nothing of it was left out", w.owner, w.event)) }
            // The very same project, line for line: a number without a name is the right one too.
            if same { continue }
        }

        // STEP FOR STEP: the written file, read back, must do exactly what was meant to be written —
        // same command, values, order, nesting and on/off, and the same target BY NAME. A reference the
        // project cannot name ("<?>") is a FAILURE, never skipped.
        let got_sig = c4_area_programming::remap::step_signatures(&r_script, &res.programming_names).map_err(|e| e.message)?;
        let want_sig = c4_area_programming::remap::step_signatures(&w.expected, &res.programming_names).map_err(|e| e.message)?;
        if got_sig.iter().any(|s| s.contains("<?>")) {
            return Err(format!("a step written for the event on {}/{} points at an item this project cannot name — refusing it", w.owner, w.event));
        }
        if got_sig != want_sig {
            return Err(format!("the event on {}/{} did not read back as it was written: {got_sig:?} vs meant {want_sig:?}", w.owner, w.event));
        }

        // RIGHT TARGET: every reference the written event uses must be one THIS source event used — a
        // step that landed on the wrong item would carry a name the source event never referenced.
        let got = names_in(&res.programs, &res.programming_names, w.owner, w.event).unwrap_or_default();
        let want = names_in(src_programs, src_names, w.src_device, w.src_event).unwrap_or_default();
        let mut want_left: Vec<&Used> = want.iter().collect();
        for nm in &got {
            if nm.label == "<?>" {
                return Err(format!("a written step in the event on {}/{} points at an unnamable item", w.owner, w.event));
            }
            match want_left.iter().position(|x| x.is(nm)) {
                Some(i) => { want_left.remove(i); }
                None => return Err(format!(
                    "a written step points at \"{}\", which the source event \"{}\" never used — it landed on the wrong item (written {:?} vs source {:?})", nm.label,
                    src_programs.iter().find(|e| e.get("device").and_then(Value::as_i64) == Some(w.src_device)).and_then(|e| e.get("on")).and_then(Value::as_str).unwrap_or("?"),
                    got.iter().map(|u| &u.label).collect::<Vec<_>>(), want.iter().map(|u| &u.label).collect::<Vec<_>>()
                )),
            }
        }
    }
    Ok(read_back)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_c4p(path: &Path, project: &str) {
        let how = zip::write::SimpleFileOptions::default();
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        z.start_file("project.xml", how).unwrap();
        z.write_all(project.as_bytes()).unwrap();
        for f in ["drivers/tv.c4i", "drivers/amp.c4i"] {
            z.start_file(f, how).unwrap();
            z.write_all(b"<x/>").unwrap();
        }
        z.finish().unwrap();
    }

    // The read-back check must be ABLE TO FAIL: a step that lands on the wrong-named target item is
    // caught, even though the counts would balance. Here the "result" has the Theater event running
    // the Amp, but the source event ran the Receiver — verify must reject it.
    #[test]
    fn verify_catches_a_step_on_the_wrong_item() {
        let dr = Drivers::new(|_| None);
        // Source: the event runs the Receiver (part 21).
        let source = "<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
            <item><id>10</id><name>Theater</name><type>8</type><subitems>\
                <item><id>20</id><name>Receiver</name><type>6</type><subitems><item><id>21</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
                <item><id>30</id><name>Amp</name><type>6</type><subitems><item><id>31</id><name>Amp</name><type>7</type><itemdata><config_data_file>amp.c4i</config_data_file></itemdata></item></subitems></item>\
            </subitems></item></subitems></item></systemitems>\
            <event_mgr><event><deviceid>10</deviceid><eventid>1</eventid>\
                <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
                <codeitem><id>6</id><device>21</device><type>1</type><display>Press</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            </event></event_mgr></project>";
        let src = house::House::read(&Element::parse(source).unwrap(), &dr);

        // Result: the event (31/1) wrongly runs the Amp (part 30) instead of the Receiver.
        let d = tempfile::tempdir().unwrap();
        let wrong = "<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
            <item><id>31</id><name>Theater</name><type>8</type><subitems>\
                <item><id>50</id><name>Receiver</name><type>6</type><subitems><item><id>10</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
                <item><id>21</id><name>Amp</name><type>6</type><subitems><item><id>30</id><name>Amp</name><type>7</type><itemdata><config_data_file>amp.c4i</config_data_file></itemdata></item></subitems></item>\
            </subitems></item></subitems></item></systemitems>\
            <event_mgr><event><deviceid>31</deviceid><eventid>1</eventid>\
                <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
                <codeitem><id>6</id><device>30</device><type>1</type><display>Press</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            </event></event_mgr></project>";
        let result = d.path().join("wrong.c4p");
        write_c4p(&result, wrong);

        // The RIGHT result runs the Receiver (part 10 in the target); its script is what was meant to
        // be written (`expected`).
        let right = wrong.replace("<device>30</device>", "<device>10</device>");
        let okp = d.path().join("right.c4p");
        write_c4p(&okp, &right);
        let right_house = house::House::read(&Element::parse(&right).unwrap(), &dr);
        let expected = right_house.programs[0]["script"].clone();

        let wrote = vec![Wrote { owner: 31, event: 1, off: false, xml: String::new(), expected, src_device: 10, src_event: 1, keep: false, whole: true }];
        // The wrong result (Amp, part 30) must be refused; the right result (Receiver, part 10) accepted.
        assert!(verify(&result, &src.programming_names, &src.programs, &wrote, false).is_err(), "a step on the wrong-named item must be caught by the read-back check");
        assert_eq!(verify(&okp, &src.programming_names, &src.programs, &wrote, false).unwrap(), 1, "the right result reads back one step");
    }

    // The read-back counts each TARGET event ONCE. Two written events that share a place collapsed
    // into one in the file — a step was lost (the 120-written-but-119-held scenario). verify must
    // catch it independently of the guard that builds `wrote`, so the collapse can never pass as true.
    #[test]
    fn verify_rejects_two_events_collapsed_onto_one_place() {
        let dr = Drivers::new(|_| None);
        let project = "<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
            <item><id>31</id><name>Theater</name><type>8</type><subitems>\
                <item><id>50</id><name>Receiver</name><type>6</type><subitems><item><id>10</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
            </subitems></item></subitems></item></systemitems>\
            <event_mgr><event><deviceid>31</deviceid><eventid>1</eventid>\
                <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
                <codeitem><id>6</id><device>10</device><type>1</type><display>Press</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            </event></event_mgr></project>";
        let d = tempfile::tempdir().unwrap();
        let result = d.path().join("collapsed.c4p");
        write_c4p(&result, project);
        let h = house::House::read(&Element::parse(project).unwrap(), &dr);
        let expected = h.programs[0]["script"].clone();
        // TWO written events claim the same place (31/1): the file holds only one, so a step was lost.
        let wrote = vec![
            Wrote { owner: 31, event: 1, off: false, xml: String::new(), expected: expected.clone(), src_device: 31, src_event: 1, keep: false, whole: true },
            Wrote { owner: 31, event: 1, off: false, xml: String::new(), expected, src_device: 99, src_event: 2, keep: false, whole: true },
        ];
        assert!(verify(&result, &h.programming_names, &h.programs, &wrote, false).is_err(), "two events collapsed onto one target place must be caught by the read-back");
    }
}
