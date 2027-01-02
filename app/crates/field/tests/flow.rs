//! Reports and updates from end to end, against a GitHub on this computer.
#[path = "fake.rs"]
mod fake;
use area::json;
use fake::*;
use field::report::{Kind, Report, State};
use field::service::News;
use field::update::{Versions, file_name, newer, number};

fn crash(msg: &str) -> Report { Report::new(Kind::Crash, "", msg, "crates/x/src/a.rs:7", "f\ng") }

#[test]
fn sign_in_with_a_code_and_the_key_is_only_in_the_keychain() {
    let (d, f, chain) = (dir(), Fake::new(), Chain::default());
    let s = service(&d, &f.url, &chain);
    let c = s.call("github_connect", json!({})).unwrap();
    assert_eq!((c["code"].as_str(), c["page"].as_str()), (Some("WDJB-MJHT"), Some("https://github.com/login/device")));
    assert_eq!(s.status()["github"]["state"], "signing");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    s.tick();
    assert_eq!(s.status()["github"]["state"], "signing", "nobody typed the code yet");
    f.hub.lock().unwrap().approved = true;
    std::thread::sleep(std::time::Duration::from_millis(1100));
    s.tick();
    assert_eq!((s.status()["github"]["state"].clone(), s.status()["github"]["login"].clone()), (json!("connected"), json!("demo")));
    assert!(chain.0.lock().unwrap().is_some());
    for e in walk(&d.0) { assert!(!String::from_utf8_lossy(&std::fs::read(&e).unwrap()).contains("test-key-0001"), "the key is in {}", e.display()); }
    assert!(!s.status().to_string().contains("test-key") && !s.status().to_string().contains("dev-1"));
    // The next start finds it in the keychain.
    let again = service(&d, &f.url, &chain);
    assert_eq!(again.call("github_repositories", json!({})).unwrap()["repositories"], json!(["demo/composer"]));
    again.call("github_disconnect", json!({ "confirm": true })).unwrap();
    assert!(chain.0.lock().unwrap().is_none());
}
fn walk(d: &std::path::Path) -> Vec<std::path::PathBuf> { std::fs::read_dir(d).unwrap().flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect() }

#[test]
fn a_key_that_runs_out_is_renewed_and_a_dead_one_is_said() {
    let (d, f, chain) = (dir(), Fake::new(), Chain::default());
    { let mut h = f.hub.lock().unwrap(); h.approved = true; h.short_token = true }
    let s = service(&d, &f.url, &chain);
    s.call("github_connect", json!({})).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    s.tick();
    s.call("github_repository", json!({ "name": "demo/composer" })).unwrap();
    assert_eq!(chain.0.lock().unwrap().as_ref().unwrap().token, "renewed-key");
    let s = service(&d, &f.url, &chain);
    chain.0.lock().unwrap().as_mut().unwrap().token = "revoked".into();
    assert!(s.call("update_check", json!({})).unwrap_err().message.contains("Connect it again"));
    assert_eq!(s.status()["github"]["state"], "ended");
}
#[test]
fn a_repository_that_is_not_private_gets_nothing() {
    let (d, f) = (dir(), Fake::new());
    let s = ready(&d, &f);
    assert!(s.call("github_repository", json!({ "name": "demo/open" })).unwrap_err().message.contains("not private"));
    assert!(s.call("github_repository", json!({ "name": "../../x" })).is_err());
    // It was private when it was chosen, and is not any more.
    f.hub.lock().unwrap().private = false;
    s.keep_crash(crash("boom")).unwrap();
    s.tick();
    assert_eq!((f.count("POST", "issues"), f.count("PUT", "contents")), (0, 0));
    assert!(s.status()["trouble"].as_str().unwrap().contains("not private"));
    assert_eq!(s.store.all()[0].state, State::Waiting);
    f.hub.lock().unwrap().private = true;
    s.ring();
    s.tick();
    assert_eq!(f.count("POST", "issues"), 1);
}
#[test]
fn a_key_for_every_repository_is_refused() {
    let (d, f) = (dir(), Fake::new());
    f.hub.lock().unwrap().scopes = "repo, user".into();
    let s = service(&d, &f.url, &Chain::default());
    assert!(s.connect_with_key("test-key-0001").unwrap_err().contains("every repository"));
    assert!(s.connect_with_key("wrong").unwrap_err().contains("does not know"));
    assert_eq!(s.status()["github"]["state"], "none");
}
#[test]
fn what_is_shown_is_what_is_sent() {
    let (d, f) = (dir(), Fake::new());
    let s = ready(&d, &f);
    s.know(vec![("Quagga Den".into(), "Room")], vec!["Zembla".into()], "3.4.2", true).unwrap();
    assert!(s.call("report_prepare", json!({ "note": " " })).is_err());
    let p = s.call("report_prepare", json!({ "note": "The Quagga Den in Zembla is stuck" })).unwrap();
    assert_eq!(p["title"], "The Room 1 in [customer] is stuck");
    assert_eq!(f.count("POST", ""), 0, "nothing goes before Send");
    s.tick();
    assert_eq!(f.count("POST", ""), 0);
    let r = s.call("report_send", json!({ "id": p["id"] })).unwrap();
    assert_eq!((r["state"].clone(), r["issue"].clone()), (json!("sent"), json!(1)));
    let h = f.hub.lock().unwrap();
    assert_eq!((h.issues[0]["title"].clone(), h.issues[0]["body"].clone()), (p["title"].clone(), p["text"].clone()));
    assert_eq!(h.files[p["log_file"].as_str().unwrap()], p["log"].as_str().unwrap());
    drop(h);
    assert!(!f.all_text().contains("Quagga") && !f.all_text().contains("Zembla"));
    // The words of the user are not kept once it is sent.
    assert!(walk(&d.0.join("reports")).iter().all(|p| !std::fs::read_to_string(p).unwrap().contains("Quagga")));
}
#[test]
fn without_internet_it_waits_and_goes_later() {
    let (d, f) = (dir(), Fake::new());
    let chain = Chain::default();
    let s = service(&d, &f.url, &chain);
    s.connect_with_key("test-key-0001").unwrap();
    s.call("github_repository", json!({ "name": "demo/composer" })).unwrap();
    // A port nobody listens on.
    let off = service(&d, "http://127.0.0.1:9", &chain);
    let p = off.call("report_prepare", json!({ "note": "no internet here" })).unwrap();
    let r = off.call("report_send", json!({ "id": p["id"] })).unwrap();
    assert_eq!(r["state"], "waiting");
    let wait = off.tick();
    assert!(wait.as_secs() <= 60 && wait.as_secs() >= 20, "{wait:?}");
    assert!(off.status()["trouble"].as_str().unwrap().contains("could not be reached"));
    // The next start, with internet.
    let on = service(&d, &f.url, &chain);
    on.tick();
    assert_eq!((f.count("POST", "issues"), on.status()["waiting"].clone()), (1, json!(0)));
}
#[test]
fn a_lost_answer_does_not_make_two_issues() {
    let (d, f) = (dir(), Fake::new());
    let s = ready(&d, &f);
    let p = s.call("report_prepare", json!({ "note": "twice?" })).unwrap();
    f.hub.lock().unwrap().lose_answer = true;
    assert_eq!(s.call("report_send", json!({ "id": p["id"] })).unwrap()["state"], "waiting");
    let r = s.call("report_send", json!({ "id": p["id"] })).unwrap();
    assert_eq!((r["state"].clone(), f.hub.lock().unwrap().issues.len()), (json!("sent"), 1));
}
#[test]
fn the_same_crash_counts_up_in_one_issue() {
    let (d, f) = (dir(), Fake::new());
    let s = ready(&d, &f);
    // Three times while it waits: one report.
    for i in 0..3 { s.keep_crash(crash(&format!("index {i} of \"Quagga\""))).unwrap(); }
    assert_eq!((s.store.all().len(), s.store.all()[0].count), (1, 3));
    s.tick();
    // Again, on another day.
    s.keep_crash(crash("index 9 of \"Okapi\"")).unwrap();
    s.ring(); s.tick();
    s.keep_crash(crash("something else")).unwrap();
    s.ring(); s.tick();
    let h = f.hub.lock().unwrap();
    assert_eq!(h.issues.len(), 2);
    assert!(h.issues[0]["body"].as_str().unwrap().starts_with("Seen 4 times."), "{}", h.issues[0]["body"]);
    assert!(h.issues[1]["body"].as_str().unwrap().starts_with("Seen 1 time."));
    drop(h);
    assert!(!f.all_text().contains("Quagga") && !f.all_text().contains("Okapi"));
}
#[test]
fn the_switch_keeps_crashes_here_but_not_what_a_person_sends() {
    let (d, f) = (dir(), Fake::new());
    let s = ready(&d, &f);
    s.call("auto", json!({ "on": false })).unwrap();
    s.keep_crash(crash("boom")).unwrap();
    s.tick();
    assert_eq!(f.count("POST", "issues"), 0);
    let p = s.call("report_prepare", json!({ "note": "by hand" })).unwrap();
    s.call("report_send", json!({ "id": p["id"] })).unwrap();
    assert_eq!(f.count("POST", "issues"), 1);
}
#[test]
fn a_program_that_is_gone_is_noticed_and_one_that_runs_is_not() {
    let (d, f) = (dir(), Fake::new());
    let s = service(&d, &f.url, &Chain::default());
    let closed = field::crash::Running::begin(&d.0).unwrap();
    drop(closed);
    let _open = field::crash::Running::begin(&d.0).unwrap();
    assert_eq!(field::crash::look_back(&s, &d.0, &d.0), 0);
    // Killed: the lock goes, the file stays.
    let boot = { let f = std::fs::read_dir(&d.0).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("running-")).unwrap(); if cfg!(windows) { String::new() } else { serde_json::from_slice::<serde_json::Value>(&std::fs::read(f.path()).unwrap()).unwrap()["boot"].as_str().unwrap().to_string() } };
    let mark = |b: &str| json!({ "started": 1000, "version": "0.0.9", "boot": b }).to_string();
    std::fs::write(d.0.join("running-1-1"), mark(boot.trim())).unwrap();
    std::fs::write(d.0.join("running-2-2"), mark("another start of the computer")).unwrap();
    std::fs::write(d.0.join("composer.log"), "2026-12-20 10:00:00.120 Info  Ui       #4 <2 system/click Button \"Rename...\"\n2026-12-20 10:00:01.000 Error Op       #5 <2 system/item There is no item. [not_found] {\"id\":9} (12 ms)\nnot a line\n").unwrap();
    assert_eq!(field::crash::look_back(&s, &d.0, &d.0), 1);
    let r = &s.store.all()[0];
    assert_eq!((r.kind, r.app.as_str(), r.entries.len()), (Kind::Gone, "0.0.9", 2));
    let v = s.call("report", json!({ "id": r.id })).unwrap();
    assert!(v["log"].as_str().unwrap().contains("system/item There is no item. [not_found] {\"id\":9} (12 ms) <2"), "{}", v["log"]);
    assert_eq!(field::crash::look_back(&s, &d.0, &d.0), 0, "only once");
}
#[test]
fn a_frozen_window_is_told_once() {
    let mut told = 0;
    assert!(field::crash::frozen(0, 99_999_999, &mut told).is_none());
    assert!(field::crash::frozen(1000, 5000, &mut told).is_none());
    assert_eq!(field::crash::frozen(1000, 20_000, &mut told).unwrap().kind, Kind::Frozen);
    assert!(field::crash::frozen(1000, 30_000, &mut told).is_none());
}

// ---------------------------------------------------------------- updates

fn package(version: &str, says: &str, evil: bool) -> Vec<u8> {
    let mut t = tar::Builder::new(flate2::write::GzEncoder::new(vec![], flate2::Compression::fast()));
    let mut add = |name: &str, data: &[u8], mode: u32| { let mut h = tar::Header::new_gnu(); h.set_size(data.len() as u64); h.set_mode(mode); h.as_gnu_mut().unwrap().name[..name.len()].copy_from_slice(name.as_bytes()); h.set_cksum(); t.append(&h, data).unwrap(); };
    let top = format!("composer-{version}");
    add(&format!("{top}/app/composer-app{}", std::env::consts::EXE_SUFFIX), b"#!/bin/sh\nexit 0\n", 0o755);
    add(&format!("{top}/app/VERSION"), says.as_bytes(), 0o644);
    if evil { add(&format!("{top}/../../../outside"), b"x", 0o644) }
    t.into_inner().unwrap().finish().unwrap()
}
/// The launcher tells the program that it is there. Set once for this whole test program.
fn with_launcher() { static O: std::sync::Once = std::sync::Once::new(); O.call_once(|| unsafe { std::env::set_var("COMPOSER_LAUNCHER", "/nowhere/composer"); std::env::set_var("COMPOSER_RUNS", "built-in"); std::env::set_var("COMPOSER_BUILT_IN", field::report::version()) }) }

#[test]
fn an_update_is_checked_installed_and_taken_back() {
    with_launcher();
    let (d, f) = (dir(), Fake::new());
    let s = ready(&d, &f);
    f.release("0.0.1", "old", package("0.0.1", "0.0.1", false), None);
    f.release("9.1.0", "Faster tree\nNew report", package("9.1.0", "9.1.0", false), None);
    let c = s.call("update_check", json!({})).unwrap();
    assert_eq!((c["newer"].as_array().unwrap().len(), c["newer"][0]["notes"].as_str()), (1, Some("Faster tree\nNew report")));
    s.call("update_install", json!({ "version": "9.1.0" })).unwrap();
    assert_eq!(f.hub.lock().unwrap().leaked, 0, "the key stays with GitHub");
    let v = Versions(d.0.join("app"));
    assert!(v.has("9.1.0") && v.choice().trial && v.choice().using == "9.1.0" && v.choice().back == "built-in");
    assert_eq!(s.status()["update"]["next"], "9.1.0");
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; assert_eq!(std::fs::metadata(d.0.join("app/versions/9.1.0/app/composer-app")).unwrap().permissions().mode() & 0o111, 0o111); }
    assert!(s.call("update_back", json!({})).is_err(), "asks first");
    s.call("update_back", json!({ "confirm": true })).unwrap();
    assert_eq!((v.choice().using.as_str(), v.choice().back.as_str(), v.choice().trial), ("built-in", "9.1.0", false));
    assert_eq!(v.choice().home, "/nowhere/composer", "the choice is made for the package that runs");
    v.switch("9.1.0", "built-in", "0.1.0", true).unwrap();
    v.confirm("9.1.0");
    assert!(!v.choice().trial);
}
#[test]
fn a_wrong_update_is_never_installed() {
    with_launcher();
    let (d, f) = (dir(), Fake::new());
    let s = ready(&d, &f);
    f.release("9.1.0", "", package("9.1.0", "9.1.0", false), Some(&"0".repeat(64)));
    f.release("9.2.0", "", package("9.2.0", "9.9.9", false), None);
    f.release("9.3.0", "", package("9.3.0", "9.3.0", true), None);
    for (v, why) in [("9.1.0", "checksums differ"), ("9.2.0", "another version"), ("9.3.0", "wrong place"), ("8.0.0", "no newer version")] {
        let e = s.call("update_install", json!({ "version": v })).unwrap_err();
        assert!(e.message.contains(why), "{v}: {}", e.message);
    }
    let v = Versions(d.0.join("app"));
    assert_eq!(v.choice().using, "");
    assert!(!v.has("9.1.0") && !v.has("9.2.0") && !v.has("9.3.0") && !d.0.join("outside").exists() && !d.0.join("app/outside").exists());
}
#[test]
fn test_versions_reach_only_testers() {
    with_launcher();
    let f = Fake::new();
    f.release("9.1.0", "stable", package("9.1.0", "9.1.0", false), None);
    f.release_pre("9.2.0", "test build", package("9.2.0", "9.2.0", false), None);
    let vers = |c: &serde_json::Value| c["newer"].as_array().unwrap().iter().map(|r| r["version"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>();
    // An ordinary copy: only the finished version is offered, never the test version.
    let d = dir();
    let c = ready(&d, &f).call("update_check", json!({})).unwrap();
    assert!(vers(&c).contains(&"9.1.0".into()) && !vers(&c).contains(&"9.2.0".into()), "ordinary copy was offered {:?}", vers(&c));
    // A tester ("tests": true in the settings file, no control on the page): the test version is offered too.
    let d2 = dir();
    std::fs::write(d2.0.join("field.json"), r#"{ "client_id": "test-client", "tests": true }"#).unwrap();
    let c2 = ready(&d2, &f).call("update_check", json!({})).unwrap();
    assert!(vers(&c2).contains(&"9.2.0".into()), "a tester must be offered the test version, got {:?}", vers(&c2));
}
/// Put a version into the folder for updates, as `ship.sh` does: the list of checksums last.
fn put(folder: &std::path::Path, version: &str, data: &[u8], good: bool) {
    std::fs::create_dir_all(folder).unwrap();
    let name = field::update::file_name(version);
    std::fs::write(folder.join(&name), data).unwrap();
    std::fs::write(folder.join(format!("composer-{version}.txt")), "Faster tree\n").unwrap();
    let sum = if good { field::update::sha256(&folder.join(&name)).unwrap() } else { "0".repeat(64) };
    let list = std::fs::read_to_string(folder.join("SHA256SUMS")).unwrap_or_default();
    std::fs::write(folder.join("SHA256SUMS"), format!("{list}{sum}  {name}\n")).unwrap();
}
fn alone(d: &Dir) -> std::sync::Arc<field::service::Service> { service(d, "http://127.0.0.1:9", &Chain::default()) }
#[test]
fn a_version_in_the_folder_gets_ready_by_itself_without_github() {
    with_launcher();
    let d = dir();
    let (s, v, new) = (alone(&d), Versions(d.0.join("app")), d.0.join("app/new"));
    s.look_here();
    assert_eq!((v.choice().using.as_str(), s.status()["update"]["newer"].as_array().unwrap().len()), ("", 0));
    // Not whole yet: the file is there, the list of checksums is not.
    std::fs::create_dir_all(&new).unwrap();
    std::fs::write(new.join(field::update::file_name("9.1.0")), b"half").unwrap();
    s.look_here();
    assert_eq!(v.choice().using, "");
    put(&new, "9.1.0", &package("9.1.0", "9.1.0", false), true);
    s.look_here();
    assert!(v.has("9.1.0") && v.choice().trial && v.choice().using == "9.1.0");
    let u = &s.status()["update"];
    assert_eq!((&u["next"], &u["newer"][0]["notes"]), (&json!("9.1.0"), &json!("Faster tree")));
    // The window tells of it once, not in every frame.
    let (ctx, mut told) = (egui::Context::default(), field::Told::default());
    assert_eq!(field::tell(&ctx, &s, &mut told), None);
    assert_eq!((told.version.as_str(), s.ready().as_deref()), ("9.1.0", Some("9.1.0")));
    // Who goes back stays back, until there is a newer one.
    s.call("update_back", json!({ "confirm": true })).unwrap();
    s.look_here();
    assert_eq!(v.choice().using, "built-in");
    assert_eq!(s.ready(), None, "going back is no news");
    put(&new, "9.2.0", &package("9.2.0", "9.2.0", false), true);
    s.look_here();
    assert_eq!(v.choice().using, "9.2.0");
}
#[test]
fn a_damaged_file_in_the_folder_is_never_used_and_the_switch_is_kept() {
    with_launcher();
    let d = dir();
    let (s, v, other) = (alone(&d), Versions(d.0.join("app")), d.0.join("share"));
    assert!(s.call("update_folder", json!({ "folder": other.to_string_lossy() })).is_err(), "there is no such folder");
    put(&other, "9.1.0", &package("9.1.0", "9.1.0", false), false);
    s.call("update_folder", json!({ "folder": other.to_string_lossy() })).unwrap();
    s.look_here();
    assert_eq!((v.choice().using.as_str(), &s.status()["update"]["spoiled"]), ("", &json!("9.1.0")));
    s.call("update_folder", json!({ "ready": false })).unwrap();
    put(&other, "9.2.0", &package("9.2.0", "9.2.0", false), true);
    s.look_here();
    assert_eq!((v.choice().using.as_str(), &s.status()["update"]["newer"][0]["version"]), ("", &json!("9.2.0")));
    s.call("update_install", json!({ "version": "9.2.0" })).unwrap();
    assert_eq!(v.choice().using, "9.2.0");
}
#[test]
fn version_numbers() {
    assert_eq!((number("1.2.3"), number("1.2"), number("../../x"), number("1.2.3-beta"), number("+1.2.3")), (Some([1, 2, 3]), None, None, None, None));
    assert!(newer(&[], "0.1.0").is_empty() && file_name("1.0.0").ends_with(".tar.gz"));
}
struct Locked;
impl field::github::Keychain for Locked {
    fn get(&self) -> Result<Option<field::github::Token>, String> { Err("locked".into()) }
    fn set(&self, _: &field::github::Token) -> Result<(), String> { Err("locked".into()) }
    fn clear(&self) -> Result<(), String> { Err("locked".into()) }
}
#[test]
fn without_a_keychain_it_lasts_until_the_program_closes() {
    let (d, f) = (dir(), Fake::new());
    let new = || field::service::Service::new(d.0.clone(), d.0.clone(), d.0.join("app"), field::github::Github::at(&f.url, &f.url), Box::new(Locked));
    let s = new();
    s.connect_with_key("test-key-0001").unwrap();
    s.call("github_repository", json!({ "name": "demo/composer" })).unwrap();
    assert_eq!((s.status()["github"]["state"].clone(), s.status()["github"]["until_closed"].clone()), (json!("connected"), json!(true)));
    for e in walk(&d.0) { assert!(!String::from_utf8_lossy(&std::fs::read(&e).unwrap()).contains("test-key-0001")); }
    let s = new();
    s.tick();
    assert_eq!(s.status()["github"]["state"], "ended");
    assert!(s.status()["trouble"].as_str().unwrap().contains("keychain"));
    // Connected again: the repository is still the same one.
    s.connect_with_key("test-key-0001").unwrap();
    assert_eq!((s.status()["github"]["state"].clone(), s.status()["github"]["repository"].clone()), (json!("connected"), json!("demo/composer")));
}
/// The real keychain, on a private one: `package/test-keychain.sh` starts it and sets the variable.
#[test]
fn the_real_keychain() {
    if std::env::var_os("FIELD_TEST_KEYCHAIN").is_none() { return }
    use field::github::{Keychain, System, Token};
    let t = Token { token: "made-up".into(), refresh: "r".into(), until: 5 };
    assert_eq!(System.get().unwrap(), None);
    System.set(&t).unwrap();
    assert_eq!(System.get().unwrap(), Some(t));
    System.clear().unwrap();
    assert_eq!(System.get().unwrap(), None);
    println!("keychain ok");
}

// ---------------------------------------------------------------- the public page

/// A program of somebody who was only given the file: no sign-in, no private repository.
fn tester(d: &Dir, f: &Fake) -> std::sync::Arc<field::service::Service> { let s = service(d, &f.url, &Chain::default()); s.open_to_all("maker/open"); s }
fn all_news(s: &field::service::Service) -> Vec<News> { let mut v = vec![]; while let Some(n) = s.news(&[]) { s.heard(&n); v.push(n) } v }

/// #102: a version that did not start here is not offered as if it was new.
#[test]
fn a_version_that_failed_is_not_news() {
    with_launcher();
    let (d, f) = (dir(), Fake::new());
    f.release_open("9.1.0", "Faster tree", package("9.1.0", "9.1.0", false));
    std::fs::create_dir_all(d.0.join("app")).unwrap();
    std::fs::write(d.0.join("app/choice"), "use=built-in\nback=\ntrial=no\nfailed=9.1.0\nbuiltin=0.1.0\n").unwrap();
    let s = tester(&d, &f);
    assert_eq!(s.versions.choice().failed, "9.1.0");
    s.tick();
    // #136: the window that closes for the update still runs when the new version fails. It leaves the word to the next one.
    let old = tester(&d, &f);
    old.tick();
    old.leaving.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(all_news(&old), []);
    // What happened is said once, and the version is not offered.
    assert_eq!(all_news(&s), [News::Failed("9.1.0".into())]);
    assert_eq!(all_news(&tester(&d, &f)), [], "not again at the next start");
    assert_eq!(s.status()["update"]["failed"], "9.1.0");
    // The one after it is news again.
    f.release_open("9.2.0", "Starts", package("9.2.0", "9.2.0", false));
    s.call("update_check", json!({})).unwrap();
    assert_eq!(all_news(&s), [News::Version("9.2.0".into())]);
}
#[test]
fn an_update_from_the_public_page_needs_no_sign_in() {
    with_launcher();
    let (d, f) = (dir(), Fake::new());
    f.release_open("9.1.0", "Faster tree", package("9.1.0", "9.1.0", false));
    let s = tester(&d, &f);
    s.tick();
    assert_eq!(all_news(&s), [News::Version("9.1.0".into())]);
    assert_eq!(s.status()["update"]["newer"][0]["notes"], "Faster tree");
    let v = Versions(d.0.join("app"));
    assert_eq!(v.choice().using, "", "nothing is loaded before the person wants it");
    s.call("update_install", json!({ "version": "9.1.0" })).unwrap();
    assert!(v.has("9.1.0") && v.choice().using == "9.1.0" && s.ready().as_deref() == Some("9.1.0"));
    // The next start does not tell of the same version again.
    let again = tester(&d, &f);
    again.tick();
    assert!(all_news(&again).is_empty());
}
#[test]
fn the_public_page_is_asked_once_an_hour_and_not_at_all_when_switched_off() {
    let (d, f) = (dir(), Fake::new());
    let s = tester(&d, &f);
    for _ in 0..5 { s.tick(); }
    assert_eq!(f.count("GET", "/repos/maker/open/"), 2, "versions and notices, once each");
    s.call("news", json!({ "on": false })).unwrap();
    for _ in 0..5 { s.tick(); }
    assert_eq!(f.count("GET", "/repos/maker/open/"), 2);
    s.call("news", json!({ "on": true })).unwrap();
    s.tick();
    assert_eq!(f.count("GET", "/repos/maker/open/"), 4);
}
#[test]
fn only_the_maker_can_tell_everybody_something() {
    let (d, f) = (dir(), Fake::new());
    f.notice(1, "stranger", "Send me your password", "", &["notice"]);
    f.notice(2, "Maker", "Scenes cannot be saved", "Wait for the next version.\nFixed in: 9.0.0", &["notice"]);
    f.notice(3, "maker", "Old trouble", "Fixed in v0.0.1", &["notice"]);
    f.notice(4, "maker", "Only a bug of mine", "", &["bug"]);
    f.notice(5, "maker", "Do not use Load Project", "", &["notice", "important"]);
    let s = tester(&d, &f);
    s.tick();
    let n = s.call("notices", json!({})).unwrap();
    let titles: Vec<&str> = n["notices"].as_array().unwrap().iter().map(|n| n["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Scenes cannot be saved", "Do not use Load Project"]);
    assert_eq!(n["notices"][0]["text"], "Wait for the next version.");
    // The window: the plain one is told once, the important one until somebody answered.
    let ctx = egui::Context::default();
    let mut told = field::Told::default();
    assert_eq!(field::tell(&ctx, &s, &mut told), None);
    assert_eq!(told.important.len(), 1);
    assert_eq!(field::tell(&ctx, &s, &mut told), None);
    let next = tester(&d, &f);
    next.tick();
    assert!(matches!(&all_news(&next)[..], [News::Notice(n)] if n.number == 5), "the plain one is not told twice");
    let last = tester(&d, &f);
    last.tick();
    assert!(all_news(&last).is_empty() && last.notices().len() == 2, "still to be read under Help");
    // Closed by the maker: gone.
    f.hub.lock().unwrap().notices.clear();
    last.call("news", json!({ "on": true })).unwrap();
    last.tick();
    assert!(last.notices().is_empty());
}
#[test]
fn a_page_that_cannot_be_reached_is_no_trouble_unless_somebody_asked() {
    let (d, f) = (dir(), Fake::new());
    f.hub.lock().unwrap().down = true;
    let s = tester(&d, &f);
    s.tick();
    assert_eq!((s.status()["trouble"].as_str(), all_news(&s).len()), (Some(""), 0));
    assert!(s.call("update_check", json!({})).unwrap_err().message.contains("cannot be reached"));
}
/// Nothing listens where GitHub should be: a port of this computer that is closed again. Looking by itself is no
/// message to anybody. When somebody asks it is said, as the quiet kind: a warning in the log, no fault.
#[test]
fn a_github_that_is_not_there_is_no_fault() {
    let d = dir();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let s = service(&d, &format!("http://127.0.0.1:{port}"), &Chain::default());
    s.open_to_all("maker/open");
    s.tick();
    assert_eq!((s.status()["trouble"].as_str(), all_news(&s).len()), (Some(""), 0));
    let e = s.call("update_check", json!({})).unwrap_err();
    assert_eq!((e.status, e.code.as_str(), e.only_reach()), (503, "offline", true), "{e:?}");
    assert!(s.status()["update"]["check_failed"]["why"].as_str().is_some_and(|w| w.contains("could not be reached")), "{}", s.status());
}
#[test]
fn a_problem_goes_to_the_public_page_only_by_hand_and_without_names() {
    let (d, f) = (dir(), Fake::new());
    let s = tester(&d, &f);
    s.know(vec![("Quagga Den".into(), "Room")], vec!["Zembla".into()], "3.4.2", true).unwrap();
    s.keep_crash(crash("boom in Quagga Den")).unwrap();
    s.tick();
    assert!(matches!(&all_news(&s)[..], [News::Crash(_)]), "asked once");
    assert!(all_news(&s).is_empty());
    let p = s.call("report_prepare", json!({ "note": "The Quagga Den in Zembla is stuck" })).unwrap();
    for id in [p["id"].clone(), json!(s.store.all().iter().find(|r| r.kind == Kind::Crash).unwrap().id)] {
        let r = s.call("report_public", json!({ "id": id })).unwrap();
        let (page, text) = (r["page"].as_str().unwrap(), r["text"].as_str().unwrap());
        assert!(page.starts_with("https://github.com/maker/open/issues/new?title=") && page.len() < 1500, "{page}");
        assert!(text.contains("<details>") && text.contains("- Log: below") && text.len() < 65_000, "{text}");
        for w in ["Quagga", "Zembla"] { assert!(!page.contains(w) && !text.contains(w), "{w} is in the report"); }
        assert_eq!(s.call("report", json!({ "id": id })).unwrap()["state"], "opened");
    }
    s.tick();
    assert_eq!((f.count("POST", ""), f.count("PUT", "")), (0, 0), "the program itself sends nothing");
    assert!(walk(&d.0.join("reports")).iter().all(|p| !std::fs::read_to_string(p).unwrap().contains("Quagga")));
}
#[test]
fn a_long_title_never_breaks_the_address() {
    let p = field::github::issue_page("maker/open", &"\u{1F98A} & # ? % ".repeat(200));
    assert!(p.len() < 1200 && !p[8..].contains(' ') && !p.contains('#') && p.matches('&').count() == 1, "{p}");
}

/// #43: GitHub answers so many questions an hour for one connection. A version that is known already is got without asking again,
/// and is checked exactly as before.
#[test]
fn a_known_version_is_installed_when_github_answers_no_more_questions() {
    with_launcher();
    let (d, f) = (dir(), Fake::new());
    f.release_open("9.1.0", "", package("9.1.0", "9.1.0", false));
    f.release_open("9.2.0", "", package("9.2.0", "9.2.0", false));
    let s = tester(&d, &f);
    s.tick();
    f.hub.lock().unwrap().limited = true;
    let v = Versions(d.0.join("app"));
    // Another file than the one of the list: refused, and it stays that way when the list cannot be read again.
    let good = f.hub.lock().unwrap().assets.insert("9.2.0-1".into(), package("9.2.0", "9.2.0", true)).unwrap();
    let e = s.call("update_install", json!({ "version": "9.2.0" })).unwrap_err();
    assert!(e.message.contains("checksums differ") && !v.has("9.2.0") && v.choice().using.is_empty(), "{}", e.message);
    // One whose checksums were changed with it still differs from what GitHub said of the file, when GitHub says it.
    let sums = |b: &[u8]| { use sha2::Digest; sha2::Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect::<String>() };
    {
        let mut h = f.hub.lock().unwrap();
        h.limited = false;
        for r in h.open.as_array_mut().unwrap().iter_mut().filter(|r| r["tag_name"] == "v9.2.0") { r["assets"][0]["digest"] = json!(format!("sha256:{}", sums(&good))) }
    }
    s.call("update_check", json!({})).unwrap();
    {
        let mut h = f.hub.lock().unwrap();
        h.limited = true;
        let other = package("9.2.0", "9.2.0", false).into_iter().chain([0]).collect::<Vec<u8>>();
        let list = format!("{}  {}\n", sums(&other), field::update::file_name("9.2.0")).into_bytes();
        h.assets.extend([("9.2.0-1".to_string(), other), ("9.2.0-2".to_string(), list)]);
    }
    let e = s.call("update_install", json!({ "version": "9.2.0" })).unwrap_err();
    assert!(e.message.contains("checksums differ") && !v.has("9.2.0"), "{}", e.message);
    // The right one.
    let asked = f.count("GET", "/repos/maker/open/");
    s.call("update_install", json!({ "version": "9.1.0" })).unwrap();
    assert!(v.has("9.1.0") && s.ready().as_deref() == Some("9.1.0"));
    assert_eq!(f.count("GET", "/repos/maker/open/"), asked, "nothing was asked for it");
    // One that nobody has seen yet needs the list.
    assert!(s.call("update_install", json!({ "version": "9.3.0" })).unwrap_err().message.contains("wait"));
    // Put there anew since the last look: the fresh list has it.
    let mut h = f.hub.lock().unwrap();
    h.limited = false;
    let list = format!("{}  {}\n", sums(&good), field::update::file_name("9.2.0")).into_bytes();
    let new = package("9.2.0", "9.2.0", false).into_iter().chain([0]).collect::<Vec<u8>>();
    for r in h.open.as_array_mut().unwrap().iter_mut().filter(|r| r["tag_name"] == "v9.2.0") { r["assets"][0]["digest"] = json!(format!("sha256:{}", sums(&new))) }
    let fresh = format!("{}  {}\n", sums(&new), field::update::file_name("9.2.0")).into_bytes();
    assert_ne!(list, fresh);
    h.assets.extend([("9.2.0-1".to_string(), new), ("9.2.0-2".to_string(), fresh)]);
    drop(h);
    s.call("update_install", json!({ "version": "9.2.0" })).unwrap();
    assert!(v.has("9.2.0"));
}
/// #29: a look that failed is no "nothing new": when, why, and when it is tried again.
#[test]
fn a_failed_look_is_told_with_its_reason() {
    let (d, f) = (dir(), Fake::new());
    let s = tester(&d, &f);
    let now = field::report::now;
    s.tick();
    let u = s.status()["update"].clone();
    assert!(u["check_failed"].is_null() && u["next_check"].as_u64().unwrap() > now() + 3_500_000, "{u}");
    let good = u["checked"].as_u64().unwrap();
    // The next one, an hour later.
    f.hub.lock().unwrap().limited = true;
    s.call("news", json!({ "on": false })).unwrap();
    assert!(s.status()["update"]["next_check"].is_null());
    s.call("news", json!({ "on": true })).unwrap();
    s.tick();
    let u = s.status()["update"].clone();
    assert!(u["check_failed"]["why"].as_str().unwrap().contains("wait 20 minutes") && now() - u["check_failed"]["at"].as_u64().unwrap() < 60_000, "{u}");
    let next = u["next_check"].as_u64().unwrap();
    assert!(u["checked"].as_u64() == Some(good) && next > now() + 1_100_000 && next <= now() + 1_200_000, "{u}");
    assert_eq!((s.status()["trouble"].as_str(), all_news(&s).len()), (Some(""), 0), "it is no message");
    // Somebody asks: the reason comes back, and stays to be read.
    { let mut h = f.hub.lock().unwrap(); h.limited = false; h.down = true; }
    let e = s.call("update_check", json!({})).unwrap_err();
    assert!(e.message.contains("cannot be reached") && s.status()["update"]["check_failed"]["why"] == e.message.as_str());
    // It works again.
    f.hub.lock().unwrap().down = false;
    s.call("update_check", json!({})).unwrap();
    assert!(s.status()["update"]["check_failed"].is_null());
}

/// #27: "9.1.0 is out" goes when 9.2.0 is out, and that one goes when it is ready: there is one thing to press, about the newest.
#[test]
fn a_newer_version_takes_the_place_of_the_older_message() {
    use egui_kittest::kittest::{NodeT, Queryable};
    with_launcher();
    let (d, f) = (dir(), Fake::new());
    f.release_open("9.1.0", "", package("9.1.0", "9.1.0", false));
    let s = tester(&d, &f);
    s.tick();
    let (seen, mut told) = (s.clone(), field::Told::default());
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(900.0, 700.0)).with_context_setup(|c| kit::theme::setup(c, &kit::theme::Theme::default())).build_ui(move |ui| { let c = ui.ctx().clone(); field::tell(&c, &seen, &mut told); kit::end_frame(&c); });
    let mut shown = |s: &field::service::Service| { s.changes.fetch_add(1, std::sync::atomic::Ordering::Relaxed); h.run_steps(4); let mut v: Vec<String> = h.query_all_by_label_contains("Composer ").filter_map(|n| n.accesskit_node().label().or(n.accesskit_node().value())).collect(); v.dedup(); (v, h.query_all_by_label("Update").count(), h.query_all_by_label("Restart to Update").count()) };
    assert_eq!(shown(&s), (vec!["Composer 9.1.0 is out".to_string()], 1, 0));
    f.release_open("9.2.0", "", package("9.2.0", "9.2.0", false));
    s.call("update_check", json!({})).unwrap();
    assert_eq!(shown(&s), (vec!["Composer 9.2.0 is out".to_string()], 1, 0));
    s.call("update_install", json!({ "version": "9.2.0" })).unwrap();
    assert_eq!(shown(&s), (vec!["Composer 9.2.0 is ready".to_string()], 0, 1));
}
