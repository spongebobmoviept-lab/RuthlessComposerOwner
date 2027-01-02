//! Lines as text and XML, and back in: in the same script, another event, another project.
//!
//! The XML is the Director's own `<codeitem>` form, so what Composer copies can be pasted too. In
//! front stand the names of everything the lines use: that is how a device is found again in a
//! project where it has another id.

use std::collections::BTreeMap;

use c4_ctx::c4_core::xml::{Element, esc};
use c4_ctx::{AreaError, AreaResult, Args, Ctx, Value, json};

use crate::actions::Proj;
use crate::check::refs;
use crate::edit::picked;
use crate::model::{Names, parse_cmdcond, script_text};
use crate::script::{self, ELSE, Line, take};
use crate::{load, read_script};

/// Something a line uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Uses { Item(i64), Var(i64, i64), /** An entry of an agent's list: a timer, a scene, a macro. */ Entry(i64, i64) }
impl Uses {
    fn key(self) -> String { match self { Uses::Item(d) => format!("item:{d}"), Uses::Var(d, v) => format!("var:{d},{v}"), Uses::Entry(d, e) => format!("entry:{d},{e}") } }
}
fn uses(l: &Line) -> Vec<Uses> {
    let mut out: Vec<Uses> = refs(l).into_iter().map(|(d, v)| if v == 0 { Uses::Item(d) } else { Uses::Var(d, v) }).collect();
    if let Some(e) = entry(l) { out.push(Uses::Entry(l.device, e)) }
    out
}
fn entry(l: &Line) -> Option<i64> { parse_cmdcond(&l.xml).filter(|c| c.owner_type == "agent").and_then(|c| c.owner.parse().ok()).filter(|e| *e > 0) }
fn every<'a>(lines: &'a [Line], f: &mut dyn FnMut(&'a Line)) { for l in lines { l.walk(&mut |l| { f(l); for e in &l.expr { f(e) } }) } }

fn entries(p: &Proj, device: i64) -> &[(i64, String)] {
    match p.items.by_id(device).and_then(|n| n.driver_file.as_deref()) {
        Some("control4_agent_timer.c4i") => &p.agents.timers,
        Some("control4_agent_adv_lighting.c4i") => &p.agents.scenes,
        Some("control4_agent_macros.c4i") => &p.agents.macros,
        Some("control4_agent_notification.c4i") => &p.agents.pushes,
        Some("control4_agent_announcements.c4i") => &p.agents.announcements,
        _ => &[],
    }
}
fn name_of(p: &Proj, u: Uses) -> Option<String> {
    match u {
        Uses::Item(d) => p.items.by_id(d).map(|_| p.names.device_path(d)).or_else(|| (d == crate::VARIABLES_AGENT).then(|| p.names.device_path(d))),
        Uses::Var(d, v) => p.vars.iter().any(|x| (x.device_id, x.variable_id) == (d, v)).then(|| p.names.var_path(d, v)),
        Uses::Entry(d, e) => entries(p, d).iter().find(|x| x.0 == e).map(|x| x.1.clone()),
    }
}
pub fn project(ctx: &Ctx) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    let s = ctx.status();
    s["director"]["uuid"].as_str().or(s["host"].as_str()).unwrap_or("").hash(&mut h);
    format!("{:016x}", h.finish())
}

pub fn text(lines: &[Line], names: &Names) -> String {
    let mut out = Vec::new();
    script_text(lines, names, 0, &mut out);
    out.join("\n")
}

pub async fn export(ctx: &Ctx, device: i64, event: i64, steps: Option<Vec<i64>>) -> AreaResult {
    let p = load(ctx).await?;
    let all = read_script(&ctx.director().await?, device, event).await?;
    given(&p, &project(ctx), all, steps)
}
pub fn given(p: &Proj, project: &str, all: Vec<Line>, steps: Option<Vec<i64>>) -> AreaResult {
    let lines = match steps { Some(ids) => picked(&all, &ids)?, None => all };
    if lines.is_empty() { return Err(AreaError::bad_request("This script is empty.")) }
    Ok(json!({ "text": text(&lines, &p.names), "xml": to_xml(p, project, &lines), "step_count": lines.iter().map(Line::count).sum::<usize>() }))
}
fn to_xml(p: &Proj, project: &str, lines: &[Line]) -> String {
    let mut names = BTreeMap::new();
    every(lines, &mut |l| for u in uses(l) { if let Some(n) = name_of(p, u) { names.insert(u, n); } });
    let mut out = format!("<codeitems>\n<names project=\"{project}\">\n");
    for (u, n) in &names {
        let driver = match u { Uses::Item(d) | Uses::Entry(d, _) => p.items.by_id(*d).and_then(|n| n.driver_file.clone()).unwrap_or_default(), _ => String::new() };
        out += &format!("<uses key=\"{}\" name=\"{}\" driver=\"{}\"/>\n", u.key(), esc(n).replace('"', "&quot;"), esc(&driver));
    }
    out += "</names>\n";
    for l in lines { out += &l.to_xml(); out += "\n" }
    out + "</codeitems>\n"
}

/// Every device, variable and agent-entry the scripts of these events use, each as
/// `(key, kind, device, id)`: `key` is the one `programming/export`'s `<names>` use
/// (`item:<d>`, `var:<d>,<v>`, `entry:<d>,<e>`), `kind` is `"item"`, `"var"` or `"entry"`, and `id`
/// is 0 for an item. `from_house` lists a name against each key so the raw ids kept in a plan's
/// captured programming can be found again by name in another project, the way `paste` does. The
/// list is deduped and in key order. Resolving the names is the caller's: it has the house.
pub fn script_uses(events: &[&Element]) -> Vec<(String, &'static str, i64, i64)> {
    let mut out: BTreeMap<String, (&'static str, i64, i64)> = BTreeMap::new();
    for &ev in events {
        every(&script::of_reply(ev), &mut |l| {
            for u in uses(l) {
                let triple = match u { Uses::Item(d) => ("item", d, 0), Uses::Var(d, v) => ("var", d, v), Uses::Entry(d, e) => ("entry", d, e) };
                out.insert(u.key(), triple);
            }
        });
    }
    out.into_iter().map(|(k, (kind, d, i))| (k, kind, d, i)).collect()
}

/// What the pasted lines use, and what stands for it here.
pub(crate) struct Plan { pub(crate) lines: Vec<Line>, was: BTreeMap<Uses, String>, now: BTreeMap<Uses, Option<Uses>>, pub(crate) missing: Vec<Value>, found: Vec<Value> }

pub(crate) fn plan(p: &Proj, project: &str, xml: &str, map: &Value) -> AreaResult<Plan> {
    let (mut lines, root) = script::from_xml(xml)?;
    script::sound(&lines)?;
    number(&mut lines, &mut 0);
    let head: BTreeMap<String, (String, String)> = root.iter("uses").filter_map(|e| Some((e.attr("key")?.to_string(), (e.attr("name")?.to_string(), e.attr("driver").unwrap_or("").to_string())))).collect();
    let same_project = root.iter("names").next().and_then(|e| e.attr("project")) == Some(project);
    let mut all = std::collections::BTreeSet::new();
    every(&lines, &mut |l| all.extend(uses(l)));
    let mut out = Plan { lines, was: BTreeMap::new(), now: BTreeMap::new(), missing: vec![], found: vec![] };
    for u in all {
        let (was, driver) = head.get(&u.key()).cloned().unwrap_or_default();
        if !was.is_empty() { out.was.insert(u, was.clone()); }
        let here = name_of(p, u);
        // Without names (Composer's own XML) an id that exists is all there is to go by.
        let fits = here.is_some() && (same_project || was.is_empty() || here.as_deref() == Some(was.as_str()));
        if let Some(to) = map.get(u.key()).and_then(Value::as_str) {
            let to = if to == "-" { None } else { Some(target(p, u, to)?) };
            out.now.insert(u, to);
            continue;
        }
        if fits { continue }
        let choices = choices(p, &out.now, u, &was, &driver);
        // The same name; a device and its proxy share one, so then the same kind too.
        let mut same: Vec<&(Uses, String, bool)> = choices.iter().filter(|c| !was.is_empty() && c.1 == was).collect();
        if same.len() > 1 { same.retain(|c| c.2) }
        if let [one] = same[..] {
            out.now.insert(u, Some(one.0));
            out.found.push(json!({ "key": u.key(), "name": was }));
            continue;
        }
        // An agent there is only one of is that agent, whatever its id is.
        if let Uses::Item(_) = u && !driver.is_empty() && driver.starts_with("control4_agent_") && let [one] = choices.iter().filter(|c| c.2).collect::<Vec<_>>()[..] {
            out.now.insert(u, Some(one.0));
            out.found.push(json!({ "key": u.key(), "name": was }));
            continue;
        }
        let kind = match u { Uses::Item(_) => "item", Uses::Var(..) => "variable", Uses::Entry(..) => "entry" };
        let name = if was.is_empty() { match u { Uses::Item(d) => format!("Device {d}"), Uses::Var(d, v) => format!("Variable {v} of device {d}"), Uses::Entry(_, e) => format!("Entry {e}") } } else { was };
        let choices: Vec<Value> = choices.into_iter().take(500).map(|(c, l, _)| json!({ "value": c.key().split_once(':').unwrap().1, "label": l })).collect();
        out.missing.push(json!({ "key": u.key(), "kind": kind, "name": name, "choices": choices }));
    }
    Ok(out)
}
fn number(lines: &mut [Line], n: &mut i64) { for l in lines { *n += 1; l.id = *n; number(&mut l.steps, n) } }

fn target(p: &Proj, u: Uses, to: &str) -> AreaResult<Uses> {
    let bad = || AreaError::bad_request(format!("\"{to}\" is not something that can stand for {}.", u.key()));
    let to = match u {
        Uses::Item(_) => Uses::Item(to.trim().parse().map_err(|_| bad())?),
        Uses::Var(..) => { let (d, v) = crate::actions::pair(to).ok_or_else(bad)?; Uses::Var(d, v) }
        Uses::Entry(..) => { let (d, e) = crate::actions::pair(to).ok_or_else(bad)?; Uses::Entry(d, e) }
    };
    name_of(p, to).map(|_| to).ok_or_else(bad)
}
/// What could stand for it, the likely ones first: `(it, name, same driver or kind)`.
fn choices(p: &Proj, now: &BTreeMap<Uses, Option<Uses>>, u: Uses, was: &str, driver: &str) -> Vec<(Uses, String, bool)> {
    let mut v: Vec<(Uses, String, bool)> = match u {
        Uses::Item(_) => p.items.all().into_iter().filter(|n| matches!(n.item_type, 6..=9)).map(|n| (Uses::Item(n.id), p.names.device_path(n.id), !driver.is_empty() && n.driver_file.as_deref() == Some(driver))).collect(),
        Uses::Var(d, _) => {
            let on = match now.get(&Uses::Item(d)) { Some(Some(Uses::Item(n))) => *n, _ => d };
            p.vars.iter().filter(|x| !x.hidden).map(|x| (Uses::Var(x.device_id, x.variable_id), p.names.var_path(x.device_id, x.variable_id), x.device_id == on)).collect()
        }
        Uses::Entry(d, _) => {
            let on = match now.get(&Uses::Item(d)) { Some(Some(Uses::Item(n))) => *n, _ => d };
            entries(p, on).iter().map(|(i, n)| (Uses::Entry(on, *i), n.clone(), true)).collect()
        }
    };
    let last = |s: &str| s.rsplit("->").next().unwrap_or(s).to_lowercase();
    let short = last(was);
    v.sort_by_cached_key(|c| (c.1 != was, last(&c.1) != short, !c.2, c.1.to_lowercase()));
    v
}

/// Every device/variable/agent-entry key a set of lines uses (`item:<d>`, `var:<d>,<v>`,
/// `entry:<d>,<e>`), deduped and in order. A write-back caller resolves each of these to the
/// target by NAME and hands the result to [`rewrite_refs`].
pub(crate) fn line_uses(lines: &[Line]) -> Vec<String> {
    let mut set = std::collections::BTreeSet::new();
    every(lines, &mut |l| for u in uses(l) { set.insert(u.key()); });
    set.into_iter().collect()
}

/// The reference keys one line uses directly (its command/condition, not its nested steps).
pub(crate) fn ref_keys(l: &Line) -> Vec<String> {
    uses(l).into_iter().map(|u| u.key()).collect()
}

fn uses_of_key(k: &str) -> Option<Uses> {
    let (kind, rest) = k.split_once(':')?;
    match kind {
        "item" => Some(Uses::Item(rest.trim().parse().ok()?)),
        "var" => { let (d, v) = rest.split_once(',')?; Some(Uses::Var(d.trim().parse().ok()?, v.trim().parse().ok()?)) }
        "entry" => { let (d, e) = rest.split_once(',')?; Some(Uses::Entry(d.trim().parse().ok()?, e.trim().parse().ok()?)) }
        _ => None,
    }
}

/// Rewrite every reference in `lines` by an EXPLICIT map the caller worked out by name: each source
/// key points at the target key it becomes, or at `None` to leave the step out. This does NOT guess
/// and never keeps an old number: a reference whose key is not in `now` is an error (the caller must
/// account for every key [`line_uses`] returns), so a step can never silently land on whatever item
/// holds the old number in the target. Lines with a left-out reference are removed whole (an If
/// takes everything inside it; an And/Or condition takes the whole If), the rest are remapped.
pub(crate) fn rewrite_refs(p: &Proj, lines: Vec<Line>, now: &std::collections::BTreeMap<String, Option<String>>) -> Result<Vec<Line>, String> {
    let mut map: BTreeMap<Uses, Option<Uses>> = BTreeMap::new();
    for (k, v) in now {
        let u = uses_of_key(k).ok_or_else(|| format!("bad reference key {k:?}"))?;
        let to = match v { Some(tk) => Some(uses_of_key(tk).ok_or_else(|| format!("bad target key {tk:?}"))?), None => None };
        map.insert(u, to);
    }
    // Guard: every reference the lines use must be accounted for, or a kept old number could slip through.
    for k in line_uses(&lines) {
        if !now.contains_key(&k) { return Err(format!("reference {k} was not resolved (every reference must be mapped or left out)")) }
    }
    Ok(apply(p, Plan { lines, was: BTreeMap::new(), now: map, missing: vec![], found: vec![] }))
}

/// The lines with everything they use replaced.
pub(crate) fn apply(p: &Proj, plan: Plan) -> Vec<Line> {
    let Plan { mut lines, was, now, .. } = plan;
    let mut out_ids = std::collections::HashSet::new();
    every(&lines, &mut |l| if uses(l).iter().any(|u| now.get(u) == Some(&None)) { out_ids.insert(l.id); });
    // A line left out because of one of its And / Or conditions goes as a whole.
    for l in &lines { l.walk(&mut |l| if l.expr.iter().any(|e| uses(e).iter().any(|u| now.get(u) == Some(&None))) { out_ids.insert(l.id); }) }
    out_ids.remove(&0);
    take(&mut lines, &out_ids);
    fn all(lines: &mut [Line], f: &mut dyn FnMut(&mut Line)) { for l in lines { f(l); all(&mut l.expr, f); all(&mut l.steps, f) } }
    all(&mut lines, &mut |l| { if l.kind == ELSE { /* An Else is about nothing. What a project writes there (100000 is the same in every one) stays; an item number of another project does not. */ if l.device != crate::PROGRAMMING_CONTROL && l.device != 0 { l.device = p.names.root } } else if uses(l).iter().any(|u| now.contains_key(u)) { change(p, l, &was, &now) } });
    script::without_ids(&lines)
}
/// The line is about this item or variable. An item takes its variables along.
pub fn about(l: &Line, (d, v): (i64, Option<i64>)) -> bool { uses(l).iter().any(|u| match (*u, v) { (Uses::Item(i), None) => i == d, (Uses::Var(i, _), None) => i == d, (u, Some(v)) => u == Uses::Var(d, v), _ => false }) }
/// The line with another item or variable where this one stood. Nothing says yet that the other one can do it.
pub fn instead(p: &Proj, l: &Line, from: (i64, Option<i64>), to: (i64, Option<i64>)) -> Line {
    let mut now = BTreeMap::new();
    for u in uses(l) {
        match (u, from.1, to.1) {
            (Uses::Item(d), None, None) if d == from.0 => { now.insert(u, Some(Uses::Item(to.0))); }
            (Uses::Var(d, v), None, None) if d == from.0 => { now.insert(u, Some(Uses::Var(to.0, v))); }
            (Uses::Var(d, v), Some(f), Some(t)) if (d, v) == (from.0, f) => { now.insert(u, Some(Uses::Var(to.0, t))); }
            _ => {}
        }
    }
    let mut l = l.clone();
    change(p, &mut l, &BTreeMap::new(), &now);
    l
}
fn change(p: &Proj, l: &mut Line, was: &BTreeMap<Uses, String>, now: &BTreeMap<Uses, Option<Uses>>) {
    let item = |d: i64| match now.get(&Uses::Item(d)) { Some(Some(Uses::Item(n))) => *n, _ => d };
    let var = |d: i64, v: i64| match now.get(&Uses::Var(d, v)) { Some(Some(Uses::Var(d, v))) => (*d, *v), _ => (d, v) };
    let used = uses(l);
    let old = l.device;
    let int = |t: &str| t.trim().parse::<i64>().unwrap_or(-1);
    if let Ok(mut e) = Element::parse(&l.xml) {
        let attr = |e: &Element, n: &str| e.attr(n).unwrap_or("").to_string();
        let set = |e: &mut Element, n: &str, v: String| for a in e.attrs.iter_mut().filter(|a| a.0 == n) { a.1 = v.clone() };
        l.device = item(old);
        match attr(&e, "owneridtype").as_str() {
            "variable" => { let (d, v) = var(old, int(&attr(&e, "owneriditem"))); l.device = d; set(&mut e, "owneriditem", v.to_string()) }
            "agent" => {
                let id = int(&attr(&e, "owneriditem"));
                if let Some(Some(Uses::Entry(d, n))) = now.get(&Uses::Entry(old, id)) {
                    l.device = *d;
                    set(&mut e, "owneriditem", n.to_string());
                    fn ids(e: &mut Element, from: &str, to: &str) { if e.name == "static" && e.text.trim() == from { e.text = to.into() } for c in &mut e.children { ids(c, from, to) } }
                    // Only the parameter that repeats the entry's own id.
                    if let Some(p) = e.children.iter_mut().find(|c| c.name == "params").and_then(|c| c.children.iter_mut().find(|p| p.child_text("name").is_some_and(|n| matches!(n.trim(), "id" | "SCENE_ID" | "TEMPLATE_ID")))) { ids(p, &id.to_string(), &n.to_string()) }
                    l.display = l.display.replace(&format!("SCENE_ID={id}"), &format!("SCENE_ID={n}"));
                }
            }
            _ => {}
        }
        // <variable><deviceid/><variableid/></variable>, and the flat form of variable steps.
        fn vars(e: &mut Element, var: &dyn Fn(i64, i64) -> (i64, i64)) {
            let at = |e: &Element, n: &str| e.children.iter().position(|c| c.name == n || c.name == "param" && c.attr("name") == Some(n));
            if let (Some(d), Some(v)) = (at(e, "deviceid"), at(e, "variableid")) {
                let num = |i: usize| e.children[i].text.trim().parse().unwrap_or(-1);
                let (nd, nv) = var(num(d), num(v));
                e.children[d].text = nd.to_string();
                e.children[v].text = nv.to_string();
            }
            for c in &mut e.children { vars(c, var) }
        }
        vars(&mut e, &var);
        // A device given as a value.
        fn devices(e: &mut Element, item: &dyn Fn(i64) -> i64) {
            let is = e.name == "param" && e.child_text("name").is_some_and(|n| matches!(n.trim().to_ascii_lowercase().as_str(), "deviceid" | "device_id"));
            if is && let Some(s) = e.children.iter_mut().find(|c| c.name == "value").and_then(|v| v.children.iter_mut().find(|c| c.name == "static")) && let Ok(d) = s.text.trim().parse() { s.text = item(d).to_string() }
            for c in &mut e.children { devices(c, item) }
        }
        devices(&mut e, &item);
        l.xml = e.to_xml();
    } else { l.device = item(old) }
    // The label: ids inside aliases, then names that are written out.
    for u in used {
        let Some(Some(n)) = now.get(&u) else { continue };
        if let (Uses::Var(d, v), Uses::Var(nd, nv)) = (u, n) { l.display = l.display.replace(&format!("VNAME:{d},{v}\""), &format!("VNAME:{nd},{nv}\"")) }
        if let (Some(a), Some(b)) = (was.get(&u), name_of(p, *n)) {
            let (a, b) = if matches!(u, Uses::Item(_)) { (a.rsplit("->").next().unwrap_or(a), b.rsplit("->").next().unwrap_or(&b).to_string()) } else { (a.as_str(), b) };
            if !a.is_empty() && !matches!(u, Uses::Var(..)) { l.display = l.display.replace(a, &b) }
        }
    }
}

fn map_of(a: &Args) -> Value { a.get("map").cloned().unwrap_or(Value::Null) }

pub async fn check(ctx: &Ctx, a: &Args) -> AreaResult {
    look(&load(ctx).await?, &project(ctx), a)
}
/// What pasting would give, and what this project does not have.
pub fn look(p: &Proj, project: &str, a: &Args) -> AreaResult {
    let pl = plan(p, project, a.str("xml")?, &map_of(a))?;
    let (missing, found) = (pl.missing.clone(), pl.found.clone());
    let count: usize = pl.lines.iter().map(Line::count).sum();
    Ok(json!({ "step_count": count, "text": text(&apply(p, pl), &p.names), "missing": missing, "matched": found }))
}
pub async fn paste(ctx: &Ctx, a: &Args) -> AreaResult {
    let lines = ready(&load(ctx).await?, &project(ctx), a)?;
    crate::edit::run(ctx, "paste", a, lines).await
}
/// The lines to paste, once everything they use is known here.
pub fn ready(p: &Proj, project: &str, a: &Args) -> AreaResult<Vec<Line>> {
    let pl = plan(p, project, a.str("xml")?, &map_of(a))?;
    if !pl.missing.is_empty() {
        let names: Vec<&str> = pl.missing.iter().filter_map(|m| m["name"].as_str()).collect();
        return Err(AreaError::bad_request(format!("This project does not have: {}. Say what stands for it (map, see check_paste), or \"-\" to leave those lines out.", names.join(", "))).with_detail(json!({ "missing": pl.missing })));
    }
    let lines = apply(p, pl);
    if lines.is_empty() { Err(AreaError::bad_request("Nothing is left to paste.")) } else { Ok(lines) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_from;
    use crate::sample::house;

    fn line(p: &Proj, a: Value) -> Line { let b = build_from(p, &a).unwrap(); Line::new(b.kind, b.device, b.display, b.xml) }

    #[test]
    fn a_script_moves_to_a_project_with_other_ids() {
        let (a, b) = (house(0), house(500));
        let mut first = line(&a, json!({ "device": 100_001, "variable": 325, "key": "var.cmp", "values": { "op": ">", "source": "100001,326" } }));
        first.expr = vec![Line::new(6, 0, "AND", ""), line(&a, json!({ "device": 70, "key": "timer.is", "values": { "timer": "5", "state": "RUNNING" } }))];
        first.steps = vec![line(&a, json!({ "device": 21, "key": "light.set", "values": { "percent": 40 } })), line(&a, json!({ "device": 73, "key": "scene.ACTIVATE_SCENE", "values": { "scene": 3 } })), line(&a, json!({ "device": 10, "key": "room.audio", "values": { "device": 21 } }))];
        let els = Line { steps: vec![line(&a, json!({ "device": 72, "key": "macro.run", "values": { "id": 2 } }))], ..Line::new(ELSE, 1, "Else", "") };
        let lines = vec![first, els];
        let xml = to_xml(&a, "a", &lines);
        let pl = plan(&b, "b", &xml, &Value::Null).unwrap();
        assert!(pl.missing.is_empty(), "{:?}", pl.missing);
        let got = apply(&b, pl);
        assert_eq!(text(&got, &b.names), text(&lines, &a.names));
        let mut used = vec![];
        every(&got, &mut |l| used.extend(uses(l)));
        assert!(used.iter().all(|u| name_of(&b, *u).is_some()), "{used:?}");
        // The same project: nothing is asked and nothing changes.
        let same = apply(&a, plan(&a, "a", &xml, &Value::Null).unwrap());
        assert!(script::same(&same, &lines));
    }
    #[test]
    fn what_is_missing_is_asked_for() {
        let a = house(0);
        let gone = Line { device: 999, ..line(&a, json!({ "device": 51 - 1, "key": "cmd:LOCK" })) };
        let keep = line(&a, json!({ "device": 21, "key": "cmd:ON" }));
        let xml = format!("{}{}", gone.to_xml(), keep.to_xml());
        let pl = plan(&a, "a", &xml, &Value::Null).unwrap();
        assert_eq!(pl.missing[0]["key"], "item:999");
        let other = apply(&a, plan(&a, "a", &xml, &json!({ "item:999": "50" })).unwrap());
        assert_eq!(other[0].device, 50);
        assert_eq!(apply(&a, plan(&a, "a", &xml, &json!({ "item:999": "-" })).unwrap()).len(), 1);
        assert!(plan(&a, "a", &xml, &json!({ "item:999": "77777" })).is_err());
    }
}
