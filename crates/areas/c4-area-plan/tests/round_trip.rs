//! Programming read out of a saved project and written back into a copy of it, held against the ORIGINAL file.
//!
//! What the tool says of itself is not the proof here. Each result is opened as plain XML and compared line for line with the
//! project it came from, and only then is asked whether the tool said the same. (Issue #1: 22 of 1287 steps were missing and
//! every "else" had another number, and the answer was still "verified".)
//!
//! `cargo test -p c4-area-plan --test round_trip` runs on a made-up house with everything real ones have.
//! Before a release also on real projects, which are never part of this repository:
//! `C4_REAL_PROJECTS=/folder/with/backups cargo test -p c4-area-plan --test round_trip -- --ignored`
use c4_ctx::c4_core::Element;
use c4_ctx::{json, Ctx, CtxConfig, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

type Events = BTreeMap<(String, String), Vec<String>>;

fn text(e: &Element, k: &str) -> String { e.child_text(k).unwrap_or("").trim().to_string() }
/// Every line of every event as the file has it: where it stands, and all that it says. Nothing of the tool is used for this.
fn events(xml: &str) -> Events {
    fn plain(e: &Element, out: &mut String) {
        let mut a: Vec<String> = e.attrs.iter().map(|a| format!("{}={}", a.0, a.1)).collect();
        a.sort();
        out.push_str(&format!("<{} {}>{}", e.name, a.join(" "), e.text.trim()));
        for c in &e.children { plain(c, out) }
        out.push('/');
    }
    fn walk(e: &Element, depth: usize, out: &mut Vec<String>) {
        for c in &e.children {
            if c.name != "codeitem" { walk(c, depth, out); continue }
            let mut s = format!("{depth}|{}|{}|{}|{}|", text(c, "device"), text(c, "type"), text(c, "enabled").to_lowercase(), text(c, "display"));
            if let Some(x) = c.child("cmdcond") { plain(x, &mut s) }
            out.push(s);
            walk(c, depth + 1, out);
        }
    }
    let root = Element::parse(xml).unwrap();
    root.child("event_mgr").into_iter().flat_map(|m| &m.children).filter(|e| e.name == "event").map(|e| {
        let mut all = vec![];
        walk(e, 0, &mut all);
        // The first is the empty shell around the lines.
        ((text(e, "deviceid"), text(e, "eventid")), all.split_off(1.min(all.len())))
    }).collect()
}
fn steps(e: &Events) -> usize { e.values().map(Vec::len).sum() }

fn zipped(path: &Path, files: &[(String, Vec<u8>)]) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let how = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (n, b) in files { z.start_file(n.as_str(), how).unwrap(); z.write_all(b).unwrap() }
    z.finish().unwrap();
}
fn is_project(n: &str) -> bool { n.rsplit(['/', '\\']).next().unwrap_or("").eq_ignore_ascii_case("project.xml") }
fn unzipped(path: &Path) -> Vec<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..z.len()).filter_map(|i| { let mut f = z.by_index(i).unwrap(); let n = f.name().ok()?.to_string(); let mut b = vec![]; (!f.is_dir()).then(|| f.read_to_end(&mut b).unwrap())?; Some((n, b)) }).collect()
}
fn project_of(files: &[(String, Vec<u8>)]) -> String { String::from_utf8_lossy(&files.iter().find(|f| is_project(&f.0)).expect("a project.xml").1).to_string() }
/// The same house with every script taken out of it.
fn emptied(xml: &str) -> String {
    let mut root = Element::parse(xml).unwrap();
    for m in root.children.iter_mut().filter(|c| c.name == "event_mgr") { m.children.clear() }
    root.to_xml()
}
async fn ask(ctx: &Ctx, op: &str, a: Value) -> Value {
    Box::pin(c4_area_plan::dispatch(op, a, ctx)).await.unwrap_or_else(|e| panic!("{op}: {} {:?}", e.message, e.detail))
}
/// What the answer says must be what the two files show.
fn honest(what: &str, was: &Events, is: &Events, w: &Value) {
    let missing = steps(was) as i64 - steps(is) as i64;
    let wrong: Vec<String> = was.iter().filter(|(k, v)| is.get(*k) != Some(*v)).map(|(k, v)| {
        let now = is.get(k).cloned().unwrap_or_default();
        let at = v.iter().zip(&now).position(|(a, b)| a != b).unwrap_or(v.len().min(now.len()));
        format!("event {k:?}: {} lines were {}, first other one: {:?} / {:?}", now.len(), v.len(), v.get(at), now.get(at))
    }).collect();
    assert_eq!(w["left_out"].as_i64(), Some(missing), "{what}: the answer names another number of missing steps than the file shows: {}", w["result"]);
    assert_eq!(w["complete"] == true, wrong.is_empty(), "{what}: said complete = {}, and {} events differ: {}", w["complete"], wrong.len(), wrong.join("\n"));
    assert_eq!(w["verified"], w["complete"], "{what}: verified means all of it");
    // An event that kept all its lines kept them as they were.
    for (k, v) in was { if let Some(n) = is.get(k).filter(|n| n.len() == v.len()) { assert_eq!(n, v, "{what}: event {k:?} changed") } }
    assert!(is.keys().all(|k| was.contains_key(k)), "{what}: an event that the source does not have");
}

/// A project through both ways: into a copy of itself, and by name into the same house without scripts.
async fn both_ways(ctx: &Ctx, dir: &Path, name: &str, files: Vec<(String, Vec<u8>)>) -> (Value, Value) {
    let xml = project_of(&files);
    let was = events(&xml);
    let (src, copy, empty) = (dir.join(format!("{name}.c4p")), dir.join(format!("{name}-copy.c4p")), dir.join(format!("{name}-empty.c4p")));
    zipped(&src, &files);
    std::fs::copy(&src, &copy).unwrap();
    let none = emptied(&xml).into_bytes();
    zipped(&empty, &files.into_iter().map(|(n, b)| if is_project(&n) { (n, none.clone()) } else { (n, b) }).collect::<Vec<_>>());
    let plan = ask(ctx, "from_file", json!({ "path": src, "name": name })).await["plan"].clone();
    let go = |into: &Path, out: &str, more: Value| {
        let mut a = json!({ "plan": plan, "into": into, "out": dir.join(format!("{name}-{out}.c4p")), "confirm": true });
        for (k, v) in more.as_object().unwrap() { a[k] = v.clone() }
        a
    };
    let same = ask(ctx, "write_programming", go(&copy, "same", json!({}))).await;
    let is = events(&project_of(&unzipped(Path::new(same["result_path"].as_str().unwrap()))));
    assert_eq!(is, was, "{name}: into a copy of itself every line is as it was");
    honest(&format!("{name}, copy"), &was, &is, &same);
    let by_name = ask(ctx, "write_programming", go(&empty, "named", json!({ "source_file": src }))).await;
    let is = events(&project_of(&unzipped(Path::new(by_name["result_path"].as_str().unwrap()))));
    // An event without a line is nothing to write.
    let was: Events = was.into_iter().filter(|(k, v)| !v.is_empty() || is.contains_key(k)).collect();
    honest(&format!("{name}, by name"), &was, &is, &by_name);
    for f in [src, copy, empty, dir.join(format!("{name}-same.c4p")), dir.join(format!("{name}-named.c4p"))] { let _ = std::fs::remove_file(f); }
    (same, by_name)
}
fn alone(d: &Path) -> Ctx {
    for k in ["HOME", "ProgramFiles", "ProgramFiles(x86)"] { std::env::set_var(k, d) }
    std::env::set_var("XDG_CONFIG_HOME", d.join("config"));
    Ctx::new(CtxConfig { data_dir: d.join("data"), ..CtxConfig::default() })
}

/// A made-up house with what the scripts of real ones have: else, if in if, and / or, while, delay, lines and scripts that are
/// switched off, variables of a driver without a name, one variable set from another, two devices of one name, scripts of a
/// room, of a schedule, and of an agent whose entry the file has no name for.
fn house() -> Vec<(String, Vec<u8>)> {
    let item = |id: i64, ty: i64, name: &str, data: &str, kids: &str| format!("<item><id>{id}</id><name>{name}</name><type>{ty}</type><itemdata>{data}</itemdata><subitems>{kids}</subitems></item>");
    let file = |f: &str| format!("<config_data_file>{f}</config_data_file>");
    let light = |id: i64, name: &str| item(id, 6, name, &file("dimmer.c4z"), &item(id + 1, 7, name, &file("light_v2.c4i"), ""));
    let (mut rooms, mut vars) = (String::new(), String::new());
    for r in 0..6 {
        let at = 100 + r * 20;
        // The first two of each room share a name.
        rooms += &item(20 + r, 8, &format!("Room {r}"), "", &[light(at, "Cans"), light(at + 2, "Cans"), light(at + 4, "Lamp"), item(at + 6, 6, "TV", &file("tv.c4z"), &item(at + 7, 7, "TV", &file("tv.c4i"), ""))].concat());
        for d in [at + 1, at + 3, at + 5] { for v in [1000, 1001, 1006] { vars += &format!("<variable deviceid=\"{d}\" variableid=\"{v}\" type=\"2\" readonly=\"0\" hidden=\"0\">0</variable>") } }
    }
    for (v, n) in [(301, "IS_NIGHT"), (302, "LEVEL")] { vars += &format!("<variable deviceid=\"100001\" variableid=\"{v}\" name=\"{n}\" type=\"2\" readonly=\"0\" hidden=\"0\">0</variable>") }
    let sched = "<item><id>71</id><name>Scheduler</name><type>9</type><itemdata><config_data_file>control4_agent_scheduler.c4i</config_data_file></itemdata><state_values><state_value name=\"entry_data\"><schedule><entry><eventid>5</eventid><description>Sunset</description></entry></schedule></state_value></state_values></item>";
    let odd = "<item><id>72</id><name>Timer</name><type>9</type><itemdata><config_data_file>control4_agent_timer.c4i</config_data_file></itemdata></item>";

    let n = std::cell::Cell::new(0);
    let line = |device: i64, kind: i64, label: &str, cond: &str, on: bool, kids: &str| { n.set(n.get() + 1); format!("<codeitem><id>{}</id><device>{device}</device><type>{kind}</type><display>{label}</display><cmdcond>{cond}</cmdcond><subitems>{kids}</subitems><creator>0</creator><creatorstate></creatorstate><enabled>{}</enabled></codeitem>", n.get(), if on { "True" } else { "False" }) };
    let run = |d: i64, c: &str, v: i64| line(d, 1, &format!("{c} {v} on NAME"), &format!("<devicecommand owneridtype=\"\" owneriditem=\"-1\"><command>{c}</command><params><param><name>LEVEL</name><value type=\"INTEGER\"><static>{v}</static></value></param></params></devicecommand>"), true, "");
    let wait = |ms: i64| line(100_000, 1, "delay", &format!("<devicecommand><command>DELAY</command><params><param><name>time</name><value type=\"INT\"><static>{ms}</static></value></param></params></devicecommand>"), true, "");
    let from_var = |d: i64| line(d, 1, &format!("#!\"Set {{VNAME}} to the value of {{VNAME}}\";VNAME:{d},1006\";VNAME:100001,302\""), "<devicecommand owneridtype=\"variable\" owneriditem=\"1006\" name=\"=\"><param name=\"variable\" type=\"int\"></param><param name=\"deviceid\" type=\"int\">100001</param><param name=\"variableid\" type=\"int\">302</param></devicecommand>", true, "");
    let iff = |d: i64, v: i64, kind: i64, kids: &str| line(d, kind, &format!("#!\"If {{VNAME}} is True\";VNAME:{d},{v}\""), &format!("<deviceconditional owneridtype=\"variable\" owneriditem=\"{v}\" name=\"==\"><param name=\"value\" type=\"int\">1</param></deviceconditional>"), true, kids);
    let els = |kids: &str| line(100_000, 4, "Else", "", true, kids);
    let event = |d: i64, e: i64, on: bool, lines: &str| format!("<event><deviceid>{d}</deviceid><eventid>{e}</eventid><codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><subitems>{lines}</subitems><creator>0</creator><creatorstate></creatorstate><enabled>{}</enabled></codeitem></event>", if on { "True" } else { "False" });
    let mut all = String::new();
    for r in 0..6 {
        let at = 100 + r * 20;
        let inner = iff(at + 1, 1000, 2, &run(at + 3, "RAMP_TO_LEVEL", 20)) + &els(&(run(at + 1, "RAMP_TO_LEVEL", 80) + &wait(500)));
        all += &event(at + 7, 1, true, &(iff(100_001, 301, 2, &(inner + &from_var(at + 5))) + &els(&run(at + 5, "SET_LEVEL", 100)) + &wait(3000)));
        all += &event(at + 1, 2, r != 3, &(run(at + 3, "ON", r) + &iff(at + 3, 1001, 3, &run(at + 7, "OFF", 0)) + &line(at + 5, 1, "OFF NAME", "<devicecommand owneridtype=\"\" owneriditem=\"-1\"><command>OFF</command><params></params></devicecommand>", false, "")));
        all += &event(20 + r, 3, true, &(run(at + 1, "ON", 1) + &run(at + 3, "OFF", 1)));
    }
    all += &event(100_001, 301, true, &(iff(100_001, 301, 2, &from_var(101)) + &els(&from_var(103))));
    all += &event(71, 5, true, &(run(105, "ON", 9) + &wait(10)));
    all += &event(72, 100_009, true, &run(125, "ON", 9));
    let xml = format!("<project><systemitems>{}</systemitems><variables>{vars}</variables><event_mgr>{all}</event_mgr></project>", item(1, 1, "Hill House", "", &(rooms + sched + odd)));
    let mut files = vec![("project.xml".to_string(), xml.into_bytes())];
    for f in ["dimmer.c4z", "light_v2.c4i", "tv.c4z", "tv.c4i"] { files.push((format!("drivers/{f}"), b"<x/>".to_vec())) }
    files
}

#[tokio::test]
async fn a_whole_house_comes_back_line_for_line_or_it_is_said() {
    let d = tempfile::tempdir().unwrap();
    let ctx = alone(d.path());
    let files = house();
    assert!(steps(&events(&project_of(&files))) > 90, "a house worth the name");
    let (same, by_name) = both_ways(&ctx, d.path(), "house", files.clone()).await;
    assert_eq!((&same["complete"], &same["left_out"]), (&json!(true), &json!(0)), "{same:#}");
    // By name one script cannot be placed: nobody knows what its timer is called. Only that one, and it is said.
    assert_eq!((&by_name["complete"], &by_name["left_out"]), (&json!(false), &json!(1)), "{by_name:#}");
    assert!(by_name["result"].as_str().unwrap().starts_with("NOT complete: 1 of "), "{}", by_name["result"]);

    // Without driver files nobody can tell whether a number without a name means the same. Then much is missing by name, and
    // nothing into a copy of itself.
    let bare: Vec<_> = files.into_iter().filter(|f| is_project(&f.0)).collect();
    let (same, by_name) = both_ways(&ctx, d.path(), "bare", bare).await;
    assert_eq!(same["complete"], json!(true), "{same:#}");
    assert!(by_name["complete"] == false && by_name["left_out"].as_i64().unwrap() > 20, "{}", by_name["result"]);
}

#[tokio::test]
async fn two_of_one_name_are_not_mixed_up() {
    let d = tempfile::tempdir().unwrap();
    let ctx = alone(d.path());
    let item = |id: i64, ty: i64, name: &str, f: &str, kids: &str| format!("<item><id>{id}</id><name>{name}</name><type>{ty}</type><itemdata><config_data_file>{f}</config_data_file></itemdata><subitems>{kids}</subitems></item>");
    let lamp = |id: i64| item(id, 6, "Cans", "dimmer.c4z", &item(id + 1, 7, "Cans", "light_v2.c4i", ""));
    let of = |devs: String, ev: &str| vec![("project.xml".to_string(), format!("<project><systemitems>{}</systemitems><event_mgr>{ev}</event_mgr></project>", item(1, 1, "H", "", &item(10, 8, "Den", "", &devs))).into_bytes()), ("drivers/dimmer.c4z".into(), b"<x/>".to_vec()), ("drivers/light_v2.c4i".into(), b"<x/>".to_vec())];
    let run = "<event><deviceid>10</deviceid><eventid>1</eventid><codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><subitems><codeitem><id>1</id><device>21</device><type>1</type><display>On</display><cmdcond><devicecommand owneridtype=\"\" owneriditem=\"-1\"><command>ON</command><params></params></devicecommand></cmdcond><subitems></subitems><enabled>True</enabled></codeitem></subitems><enabled>True</enabled></codeitem></event>";
    let (src, other) = (d.path().join("a.c4p"), d.path().join("b.c4p"));
    zipped(&src, &of(lamp(20) + &lamp(30), run));
    // The other house has them too, with other numbers: which of the two is which, nobody can say.
    zipped(&other, &of(lamp(50) + &lamp(40), ""));
    let plan = ask(&ctx, "from_file", json!({ "path": src })).await["plan"].clone();
    let w = ask(&ctx, "write_programming", json!({ "plan": plan, "into": other, "out": d.path().join("c.c4p"), "confirm": true })).await;
    assert_eq!((&w["written"], &w["left_out"], &w["complete"]), (&json!(0), &json!(1), &json!(false)), "{w:#}");
    assert!(w["not_mapped"][0]["reason"].as_str().unwrap().contains("more than one device is called \"Den->Cans\""), "{w:#}");
}

/// The gate before a release. Real projects are bigger and odder than any made-up one.
#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
#[ignore = "needs real saved projects: C4_REAL_PROJECTS=/folder"]
async fn real_projects_come_back_line_for_line_or_it_is_said() {
    let from = PathBuf::from(std::env::var("C4_REAL_PROJECTS").expect("C4_REAL_PROJECTS: the folder with saved projects"));
    // Saved projects, and backups that are a folder with project.xml and its drivers.
    fn find(d: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()) {
            if e.is_dir() { find(&e, out) } else if is_project(&e.to_string_lossy()) || e.extension().is_some_and(|x| x.eq_ignore_ascii_case("c4p")) { out.push(e) }
        }
    }
    let mut all = vec![];
    find(&from, &mut all);
    all.sort();
    let d = tempfile::tempdir().unwrap();
    let ctx = alone(d.path());
    let (mut seen, mut jobs) = (std::collections::HashSet::new(), tokio::task::JoinSet::new());
    for (n, p) in all.into_iter().enumerate() {
        let files = if is_project(&p.to_string_lossy()) {
            let mut f = vec![("project.xml".to_string(), std::fs::read(&p).unwrap())];
            for e in std::fs::read_dir(p.parent().unwrap().join("drivers")).into_iter().flatten().flatten().filter(|e| e.path().is_file()) { f.push((format!("drivers/{}", e.file_name().to_string_lossy()), std::fs::read(e.path()).unwrap())) }
            f
        } else { unzipped(&p) };
        let xml = project_of(&files);
        let lines = steps(&events(&xml));
        // The same scripts with the same drivers twice prove nothing more.
        if lines == 0 || !seen.insert((files.len(), events(&xml).into_iter().collect::<Vec<_>>())) { continue }
        let (ctx, dir, name) = (ctx.clone(), d.path().to_path_buf(), format!("p{n}"));
        jobs.spawn(async move { let (_, by) = both_ways(&ctx, &dir, &name, files).await; format!("{}: {lines} lines, the same in its own copy; by name: {}", p.file_name().unwrap().to_string_lossy(), by["result"].as_str().unwrap()) });
    }
    let mut done = 0;
    while let Some(r) = jobs.join_next().await { println!("{}", r.expect("a project did not come back right")); done += 1 }
    assert!(done > 0, "no project with scripts in {}", from.display());
}
