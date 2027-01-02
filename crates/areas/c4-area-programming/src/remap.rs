//! The shared reference-rewriter for captured programming.
//!
//! A plan made with `from_house`/`from_file` carries its programming (each event's script, line for
//! line) and a `programming names` block (every id a script uses, with the name it had). To write
//! that programming into ANOTHER project, every reference must be pointed at the target's OWN items.
//! This module does the low-level rewrite: given an EXPLICIT old-key -> new-key map the caller has
//! worked out by NAME against the target's real structure, it rewrites each `<codeitem>` and leaves
//! out (whole) any step whose reference could not be mapped.
//!
//! It deliberately does NOT decide the mapping itself and never keeps an old number: the caller must
//! account for every reference (see [`uses_of`]), so a step can never silently land on whatever item
//! happens to hold the old number in the target. Write-back works the mapping out from the target's
//! structure by name (in `c4-area-plan`, which can read a project as a house); Undo hands in the
//! exact old->new pairs it already knows. Both share this one rewriter so the two can't drift.

use std::collections::BTreeMap;
use std::sync::Arc;

use c4_ctx::c4_core::Response;
use c4_ctx::c4_core::decode;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{AreaResult, Items, Value};

use crate::actions::{AgentData, Declared, Proj};
use crate::model::Names;
use crate::paste;
use crate::script::{self, Line};

/// A project to write programming INTO, built from a saved project's XML (a `.c4p`'s `project.xml`,
/// already parsed). No controller: items, their drivers and the project variables are read from the
/// file. This is the project the rewriter uses to render the remapped scripts; the caller resolves
/// the actual old->new mapping against the project's structure separately.
pub fn proj_from_project(root: &Element) -> Proj {
    let flat = decode::items_flat(root);
    let tree = decode::item_tree(root);
    let response = Response::parse("<c4soap></c4soap>".to_string()).expect("an empty c4soap parses");
    let items = Arc::new(Items::of_file(response, flat, tree));
    let vars = decode::variables(root);
    let names = Names::new(&items, &vars, &[]);
    let decl = Arc::new(Declared::from_items(root));
    Proj {
        items,
        decl,
        vars: Arc::new(vars),
        agents: Arc::new(AgentData::default()),
        code: Arc::new(vec![]),
        names,
        setups: Default::default(),
        media: Default::default(),
        media_at: 0,
        volumes: Default::default(),
    }
}

/// Every reference a captured event's script uses, as keys (`item:<d>`, `var:<d>,<v>`,
/// `entry:<d>,<e>`). The caller resolves each to the target by name and passes the result to
/// [`rewrite_event`]. Also used to count how many distinct references an event has.
pub fn uses_of(script: &Value) -> AreaResult<Vec<String>> {
    Ok(paste::line_uses(&script::lines_from_json(script)?))
}

/// How many steps a captured script holds (a step is a command, a conditional, or a flow control;
/// the And/Or operators inside a condition are not steps).
pub fn step_count(script: &Value) -> AreaResult<usize> {
    Ok(script::lines_from_json(script)?.iter().map(Line::count).sum())
}

/// One step (or whole If) left out of a rewrite because a reference could not be mapped.
pub struct LeftStep {
    /// The step's own text (Composer's line), so a person can see exactly what was left out.
    pub text: String,
    /// The reference keys that could not be mapped (the caller turns these into plain-words reasons).
    pub keys: Vec<String>,
    /// How many steps this covers (an If left out takes everything inside it along).
    pub steps: usize,
}

/// The outcome of rewriting one event's script into the target.
pub struct Rewritten {
    /// The remapped script as numbered `<codeitem>` XML, ready to go inside an event's shell.
    pub codeitems_xml: String,
    /// The same remapped script as line-JSON, for the read-back check to compare against.
    pub script: Value,
    /// How many steps survived (the rest used a reference that could not be mapped and were left out).
    pub written: usize,
    /// The steps left out, each with its text and the references that could not be mapped. An If is
    /// reported once and covers everything inside it; a half-mappable And/Or condition takes its
    /// whole If.
    pub left_out: Vec<LeftStep>,
}

/// Rewrite one captured event's script by an EXPLICIT old-key -> new-key map (`None` = leave the
/// step out). Every reference the script uses MUST be a key in `now`, or this errors — so no old
/// number can ever slip through unmapped. See the module note.
pub fn rewrite_event(p: &Proj, script: &Value, now: &BTreeMap<String, Option<String>>) -> AreaResult<Rewritten> {
    let lines = script::lines_from_json(script)?;
    let left_out = collect_left(&lines, now);
    let got = paste::rewrite_refs(p, lines, now).map_err(c4_ctx::AreaError::internal)?;
    let written = got.iter().map(Line::count).sum();
    let mut got = got;
    fn number(lines: &mut [Line], n: &mut i64) {
        for l in lines.iter_mut() {
            *n += 1;
            l.id = *n;
            number(&mut l.expr, n);
            number(&mut l.steps, n);
        }
    }
    number(&mut got, &mut 0);
    Ok(Rewritten { codeitems_xml: got.iter().map(Line::to_xml).collect(), script: script::lines_json(&got), written, left_out })
}

/// A label for a reference the same way the write-back step names it, so the source, the rewritten
/// result and the read-back all speak of an item by one name. `<?>` means it could not be named —
/// the read-back treats that as a failure, never a skip.
pub fn label(info: Option<&Value>) -> String {
    match info {
        // A driver's own variable stays qualified by the device it is of, so a step that landed on the
        // wrong device's same-named variable is still caught: "Device~Name" (or "Device~var" if unnamed).
        Some(info) if info.get("driver_variable").and_then(Value::as_bool) == Some(true) && info.get("of").and_then(Value::as_str).is_some() => {
            match info.get("name").and_then(Value::as_str) {
                Some(nm) => format!("{}~{nm}", info["of"].as_str().unwrap()),
                None => format!("{}~var", info["of"].as_str().unwrap()),
            }
        }
        Some(info) if info.get("name").and_then(Value::as_str).is_some() => info["name"].as_str().unwrap().to_string(),
        _ => "<?>".into(),
    }
}

/// A signature for every step of a script, in order and with nesting depth: the kind, whether it is
/// on, the command with its literal (non-reference) values, and each reference BY NAME (`<?>` if it
/// cannot be named). Two scripts with the same signatures do the same thing step for step; the
/// read-back compares the written file's signatures against what was meant to be written.
pub fn step_signatures(script: &Value, names: &Value) -> AreaResult<Vec<String>> {
    fn sig(l: &Line, names: &Value, depth: usize, out: &mut Vec<String>) {
        let cmd = crate::model::parse_cmdcond(&l.xml).map(|c| {
            let mut vals: Vec<String> = c.params.iter().filter(|p| p.variable.is_none()).map(|p| format!("{}={}", p.name, p.value.trim())).collect();
            vals.sort();
            format!("{} {}", c.name, vals.join(","))
        }).unwrap_or_default();
        let refs: Vec<String> = paste::ref_keys(l).iter().map(|k| label(names.get(k))).collect();
        out.push(format!("{depth}|{}|{}|{cmd}|{}", l.kind, if l.enabled { 1 } else { 0 }, refs.join("+")));
        for e in &l.expr { sig(e, names, depth, out) }
        for s in &l.steps { sig(s, names, depth + 1, out) }
    }
    let mut out = vec![];
    for l in &script::lines_from_json(script)? { sig(l, names, 0, &mut out) }
    Ok(out)
}

/// Whether two scripts are the same line for line: numbers, values, labels, order, nesting, on and off. Only the ids of the
/// lines themselves say nothing.
pub fn same_script(a: &Value, b: &Value) -> AreaResult<bool> {
    fn plain(lines: &[Line]) -> Vec<Line> {
        lines.iter().map(|l| Line { xml: Element::parse(&l.xml).map(|e| e.to_xml()).unwrap_or_else(|_| l.xml.trim().to_string()), expr: plain(&l.expr), steps: plain(&l.steps), ..l.clone() }).collect()
    }
    let read = |v: &Value| Ok::<_, c4_ctx::AreaError>(script::lines_json(&plain(&script::without_ids(&script::lines_from_json(v)?))));
    Ok(read(a)? == read(b)?)
}

/// What every step of a script is, without what it points at: depth, kind, on or off, and the command. The same before and
/// after a rewrite that left nothing out, whatever the numbers and names are in the other project. So a source can be held
/// against a result without asking the rewriter what it meant to write.
pub fn step_shapes(script: &Value) -> AreaResult<Vec<String>> {
    fn shape(l: &Line, depth: usize, out: &mut Vec<String>) {
        let cmd = crate::model::parse_cmdcond(&l.xml).map(|c| format!("{}/{}", c.name, c.params.len())).unwrap_or_default();
        out.push(format!("{depth}|{}|{}|{cmd}|{}", l.kind, l.enabled, paste::ref_keys(l).len()));
        for e in &l.expr { shape(e, depth, out) }
        for s in &l.steps { shape(s, depth + 1, out) }
    }
    let mut out = vec![];
    for l in &script::lines_from_json(script)? { shape(l, 0, &mut out) }
    Ok(out)
}

/// Which references of a line (its own, or any inside its And/Or condition) cannot be mapped.
fn dropped_keys(l: &Line, now: &BTreeMap<String, Option<String>>) -> Vec<String> {
    let mut keys = vec![];
    for k in paste::ref_keys(l) {
        if now.get(&k) == Some(&None) { keys.push(k) }
    }
    for e in &l.expr {
        for k in paste::ref_keys(e) {
            if now.get(&k) == Some(&None) { keys.push(k) }
        }
    }
    keys
}

/// Walk the script and report each drop-ROOT: the top-most step left out (an If reported once,
/// covering everything nested inside it), never a nested step whose parent is already left out. A
/// dropped If takes its following Else sibling and everything inside it too — exactly as [`take`]
/// removes them — so the count here equals the steps actually removed, and the honesty invariant
/// (captured == written + left-out) holds with the Else included.
fn collect_left(lines: &[Line], now: &BTreeMap<String, Option<String>>) -> Vec<LeftStep> {
    fn walk(lines: &[Line], now: &BTreeMap<String, Option<String>>, under_dropped: bool, out: &mut Vec<LeftStep>) {
        let mut i = 0;
        while i < lines.len() {
            let l = &lines[i];
            let keys = dropped_keys(l, now);
            let drops = !keys.is_empty();
            // A dropped If pairs with the Else right after it (`take` removes the two together).
            let paired_else = drops && l.kind == script::IF && lines.get(i + 1).is_some_and(|e| e.kind == script::ELSE);
            if drops && !under_dropped {
                let mut steps = l.count();
                if paired_else { steps += lines[i + 1].count(); }
                out.push(LeftStep { text: if l.display.trim().is_empty() { "a step".into() } else { l.display.clone() }, keys, steps });
            }
            walk(&l.steps, now, under_dropped || drops, out);
            // The Else (and everything in it) goes with the dropped If: counted above, never reported
            // again on its own.
            i += if paired_else { 2 } else { 1 };
        }
    }
    let mut out = vec![];
    walk(lines, now, false, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::house;
    use c4_ctx::json;

    fn line(p: &Proj, a: Value) -> Line {
        let b = crate::build_from(p, &a).unwrap();
        Line::new(b.kind, b.device, b.display, b.xml)
    }
    // A script from command specs, with real step ids (a captured script always has them; id 0 is the
    // event shell, which the rewriter never drops).
    fn script_of(p: &Proj, specs: &[Value]) -> Value {
        let mut lines: Vec<Line> = specs.iter().map(|a| line(p, a.clone())).collect();
        for (n, l) in lines.iter_mut().enumerate() { l.id = n as i64 + 1; }
        script::lines_json(&lines)
    }

    // The key a single ON command on a device uses (its controllable part), data-driven so the
    // test never hard-codes a part number.
    fn one_key(p: &Proj, device: i64) -> String {
        let script = script_of(p, &[json!({ "device": device, "key": "cmd:ON" })]);
        uses_of(&script).unwrap().into_iter().next().expect("the command uses one reference")
    }

    #[test]
    fn a_reference_left_out_takes_its_step_and_keeps_the_rest() {
        let a = house(0);
        let keep = one_key(&a, 20); // Kitchen Lights
        let drop = one_key(&a, 40); // Hall Lights
        let script = script_of(&a, &[
            json!({ "device": 20, "key": "cmd:ON" }),
            json!({ "device": 40, "key": "cmd:ON" }),
        ]);
        let mut now = BTreeMap::new();
        for k in uses_of(&script).unwrap() { now.insert(k.clone(), if k == drop { None } else { Some(k) }); }
        let out = rewrite_event(&a, &script, &now).unwrap();
        assert_eq!(out.written, 1, "the dropped step is left out, the other kept");
        assert_eq!(out.left_out.len(), 1, "the left-out step is reported with its text");
        let keep_id = keep.trim_start_matches("item:");
        let drop_id = drop.trim_start_matches("item:");
        assert!(out.codeitems_xml.contains(&format!("<device>{keep_id}</device>")), "the kept step points at {keep_id}: {}", out.codeitems_xml);
        assert!(!out.codeitems_xml.contains(&format!("<device>{drop_id}</device>")), "the left-out step is gone: {}", out.codeitems_xml);
    }

    #[test]
    fn an_unresolved_reference_is_an_error_never_a_kept_number() {
        let a = house(0);
        let script = script_of(&a, &[json!({ "device": 20, "key": "cmd:ON" })]);
        // Pass an EMPTY map: the reference is not accounted for, so it must error — never keep the old number.
        assert!(rewrite_event(&a, &script, &BTreeMap::new()).is_err(), "an unmapped reference must be refused, not kept");
    }

    #[test]
    fn a_reference_is_rewritten_to_the_given_target() {
        let a = house(0);
        let from = one_key(&a, 20);
        let to = one_key(&a, 40);
        let script = script_of(&a, &[json!({ "device": 20, "key": "cmd:ON" })]);
        let mut now = BTreeMap::new();
        for k in uses_of(&script).unwrap() { now.insert(k.clone(), Some(if k == from { to.clone() } else { k })); }
        let out = rewrite_event(&a, &script, &now).unwrap();
        assert_eq!(out.written, 1);
        let to_id = to.trim_start_matches("item:");
        let from_id = from.trim_start_matches("item:");
        assert!(out.codeitems_xml.contains(&format!("<device>{to_id}</device>")), "rewritten to the given target {to_id}: {}", out.codeitems_xml);
        assert!(!out.codeitems_xml.contains(&format!("<device>{from_id}</device>")), "no old number kept: {}", out.codeitems_xml);
    }
}
