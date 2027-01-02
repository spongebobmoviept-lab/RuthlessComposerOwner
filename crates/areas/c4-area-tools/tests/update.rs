//! An OS update the whole way against a made-up controller on this computer. Control4 is not asked: the list is given.

#[path = "../../../c4-core/tests/common/tlskit.rs"]
#[allow(dead_code)]
mod tlskit;

use c4_area_tools::update;
use c4_ctx::c4_core::{Element, FrameBuffer, Identity};
use c4_ctx::{json, Args, Ctx, CtxConfig, Value};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const NOW: &str = "3.4.2.709892-res";
const NEXT: &str = "3.4.3.741643-res";
/// What a touch screen still runs that was left behind.
const OLD: &str = "3.2.4.615802-res";

/// What the update service is: its state (0: it is silent), and what it says to a start. `runs`: the version of the
/// controller. `devices`: number, version and whether it is online, as the service names them when it is asked.
struct Box_ { state: i64, start: &'static str, judge: Option<bool>, locked: bool, got: Vec<String>, runs: &'static str, devices: Vec<(i64, &'static str, bool)> }
type Shared = Arc<Mutex<Box_>>;

fn notice(x: &str) -> String { format!("<c4soap async=\"1\" name=\"OnDataToUI\" result=\"0\"><param name=\"iddevice\" type=\"ulong\">100116</param><param name=\"data\" type=\"xml\"><update>{x}</update></param></c4soap>\0") }
fn reply(h: &Shared, text: &str) -> String {
    let name = Element::parse(text).unwrap().attr("name").unwrap().to_string();
    let mut h = h.lock().unwrap();
    let mut after = String::new();
    let body = match name.as_str() {
        "GetCommonName" => "control4_ea1_000FFF000001".into(),
        "GetDirectorInfo" => "<directorinfo><name>control4_ea1</name><uuid>u-1</uuid></directorinfo>".into(),
        "GetVersionInfo" => format!("<versions><version name=\"Director\" version=\"{}\"/></versions>", h.runs),
        "GetItems" => "<systemitems><item><id>1</id><name>Lake House</name><type>1</type><subitems><item><id>100116</id><name>Update Manager</name><type>9</type></item><item><id>12</id><name>Rack Controller</name><type>6</type><itemdata><config_data_file>control4_ea1.c4i</config_data_file></itemdata><subitems><item><id>13</id><name>Rack Controller</name><type>7</type><itemdata><config_data_file>controller.c4i</config_data_file></itemdata></item></subitems></item><item><id>40</id><name>T4 Touch Screen</name><type>6</type><itemdata><config_data_file>control4_t4.c4i</config_data_file></itemdata><subitems><item><id>41</id><name>Kitchen Touch Screen</name><type>7</type><itemdata><config_data_file>touchscreen.c4i</config_data_file></itemdata></item></subitems></item></subitems></item></systemitems>".into(),
        "IsProjectLocked" => i32::from(h.locked).to_string(),
        "SendToDevice" => {
            if let (true, Some(j)) = (text.contains("EVALUATE_TARGET_VERSION"), h.judge) { after += &notice(&format!("<status>update_evaluation_result</status><test_results><test><title>Zigbee</title><result>{j}</result><message>2 old devices</message></test></test_results><overall_result>{j}</overall_result>")) }
            h.got.push(text.to_string());
            if text.contains("START_UPDATE") { if h.start.is_empty() { h.state = 2 } else { after += &notice(&format!("<status>info_message</status><message>{}</message>", h.start)) } }
            if text.contains("CANCEL_PENDING_UPDATE") { h.state = 1 }
            if text.contains("GET_DEVICES_STATUS") { for (id, version, online) in &h.devices { after += &notice(&format!("<status>device_status</status><deviceid>{id}</deviceid><devicestate>Idle</devicestate><version>{version}</version><online>{}</online>", i32::from(*online))) } }
            if text.contains("GET_AGENT_STATE") && h.state > 0 { after += &notice(&format!("<status>agent_state</status><state>{}</state>", h.state)) }
            String::new()
        }
        _ => String::new(),
    };
    format!("<c4soap name=\"{name}\" result=\"1\">{body}</c4soap>\0{after}")
}
struct Stage { ctx: Ctx, h: Shared, dir: tempfile::TempDir, _files: tlskit::Files }
async fn stage(tag: &str) -> Stage {
    let h = Arc::new(Mutex::new(Box_ { state: 1, start: "", judge: Some(true), locked: false, got: vec![], runs: NOW, devices: vec![] }));
    let files = tlskit::Files::new(&format!("tools-update-{tag}"));
    let (cert, key) = tlskit::make_cert("test-client", None, false);
    let id = Identity::new(files.write("c.pem", &cert.to_pem().unwrap()), files.write("k.pem", &key.private_key_to_pem_pkcs8().unwrap()));
    let (cert, key) = tlskit::make_cert("stand-in", None, false);
    let tls = tlskit::server_ctx(&cert, &key, true);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hh = h.clone();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let mut s = tokio_openssl::SslStream::new(openssl::ssl::Ssl::new(&tls).unwrap(), tcp).unwrap();
            let h = hh.clone();
            tokio::spawn(async move {
                if std::pin::Pin::new(&mut s).accept().await.is_err() { return }
                let (mut frames, mut buf) = (FrameBuffer::new(), vec![0u8; 65536]);
                while let Ok(n @ 1..) = s.read(&mut buf).await {
                    frames.push(&buf[..n]);
                    while let Some(doc) = frames.next_frame() { let out = reply(&h, &String::from_utf8(doc).unwrap()); if s.write_all(out.as_bytes()).await.is_err() { return } }
                }
            });
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let ctx = Ctx::new(CtxConfig { data_dir: dir.path().to_path_buf(), ..Default::default() });
    ctx.connect("127.0.0.1", Some(port), Some(id)).await.unwrap();
    Stage { ctx, h, dir, _files: files }
}
impl Stage {
    /// A backup as the program leaves it, made so many minutes ago.
    fn backup(&self, minutes: i64, complete: bool) { self.backup_of("u-1", minutes, complete) }
    fn backup_of(&self, from: &str, minutes: i64, complete: bool) {
        let at = chrono::Local::now() - chrono::Duration::minutes(minutes);
        let d = self.dir.path().join("tools/backups").join(format!("{}_Lake_House", at.format("%Y%m%d-%H%M%S")));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("00_manifest.json"), json!({ "complete": complete, "controller": { "uuid": from }, "system": "Lake House", "made": at.format("%Y-%m-%dT%H:%M:%S").to_string(), "problems": [], "files": {} }).to_string()).unwrap();
    }
    async fn start(&self, v: Value) -> Result<Value, String> { update::start_from(&self.ctx, &Args::new(v), &[NEXT.to_string(), "4.3.0.766029-res".into()]).await.map_err(|e| e.code) }
    fn devices(&self, all: &[(i64, &'static str, bool)]) { self.h.lock().unwrap().devices = all.to_vec() }
    async fn versions(&self, offered: &[&str]) -> Value { let runs = self.h.lock().unwrap().runs; update::versions_from(&self.ctx, runs, false, &offered.iter().map(|v| v.to_string()).collect::<Vec<_>>()).await.unwrap() }
    fn sent(&self, what: &str) -> Vec<String> { self.h.lock().unwrap().got.iter().filter(|t| t.contains(what)).cloned().collect() }
}
fn go(version: &str, typed: &str, confirm: bool) -> Value { json!({ "version": version, "typed": typed, "confirm": confirm }) }

#[tokio::test(flavor = "multi_thread")]
async fn nothing_goes_out_before_everything_is_right() {
    let s = stage("no").await;
    let e = |r: Result<Value, String>| r.unwrap_err();
    assert_eq!(e(s.start(go("4.3.0.766029-res", "Lake House", true)).await), "control4_decides", "Control4's permission is not gone around");
    assert_eq!(e(s.start(go(NEXT, "Lake House", false)).await), "needs_confirm");
    assert_eq!(e(s.start(go(NEXT, "Lake", true)).await), "wrong_name");
    assert_eq!(e(s.start(go(NEXT, "Lake House", true)).await), "no_backup");
    s.backup(90, true);
    s.backup(5, false);
    s.backup_of("u-2", 6, true);
    assert_eq!(e(s.start(go(NEXT, "Lake House", true)).await), "no_backup", "an old one, a broken one and one of another house do not count");
    s.backup(4, true);
    assert_eq!(e(s.start(go("3.4.3.1-res", "Lake House", true)).await), "conflict", "not on Control4's list");
    for state in [0, 2, 3] { s.h.lock().unwrap().state = state; assert_eq!(e(s.start(go(NEXT, "Lake House", true)).await), "conflict", "{state}") }
    s.h.lock().unwrap().state = 1;
    s.h.lock().unwrap().judge = Some(false);
    assert_eq!(e(s.start(go(NEXT, "Lake House", true)).await), "not_ready");
    s.h.lock().unwrap().locked = true;
    assert_eq!(e(s.start(go(NEXT, "Lake House", true)).await), "conflict");
    assert!(s.sent("START_UPDATE").is_empty());
    assert_eq!(update::cancel(&s.ctx, &Args::new(json!({}))).await.unwrap_err().code, "needs_confirm");
    s.h.lock().unwrap().state = 1;
    assert_eq!(update::cancel(&s.ctx, &Args::new(json!({ "confirm": true }))).await.unwrap_err().code, "conflict");
    assert!(s.sent("CANCEL").is_empty());
}
#[tokio::test(flavor = "multi_thread")]
async fn it_starts_once_and_can_be_called_off() {
    let s = stage("yes").await;
    s.backup(4, true);
    let v = s.start(go(NEXT, "lake house", true)).await.unwrap();
    assert_eq!(v["started"], true);
    let sent = s.sent("START_UPDATE");
    assert_eq!(sent.len(), 1);
    let plain = sent[0].replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"");
    for part in [format!("<name>VERSION</name><value type=\"STRING\"><static>{NEXT}</static>"), "<name>URL</name><value type=\"STRING\"><static>https://services.control4.com/Updates2x/v2_0/Updates.asmx</static>".into(), "<name>EMAIL</name><value type=\"STRING\"><static></static>".into(), "100116".into()] { assert!(plain.contains(&part), "{part}\n{plain}") }
    assert_eq!(s.start(go(NEXT, "Lake House", true)).await.unwrap_err(), "conflict", "it runs already");
    let v = update::cancel(&s.ctx, &Args::new(json!({ "confirm": true }))).await.unwrap();
    assert_eq!((&v["cancelled"], s.sent("START_UPDATE").len()), (&json!(true), 1));
}
#[tokio::test(flavor = "multi_thread")]
async fn a_controller_that_refuses_is_believed() {
    let s = stage("err").await;
    s.backup(1, true);
    s.h.lock().unwrap().start = "ERROR: component operation in progress";
    let e = update::start_from(&s.ctx, &Args::new(go(NEXT, "Lake House", true)), &[NEXT.to_string()]).await.unwrap_err();
    assert!(e.code == "refused" && e.message.contains("component operation in progress"), "{}", e.message);
}

// ------------------------------------------------------------------ devices that are behind their controller

/// The owner's house on January 1: the controller ran the newest version and one touch screen an older one, and nothing
/// could be done about it here. The controller and the screen beside it are where they should be.
fn one_behind(s: &Stage) { s.devices(&[(12, "3.4.2.709892", true), (40, OLD, true), (60, NOW, true)]) }
fn plain(sent: &str) -> String { sent.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"") }

#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_is_behind_its_controller_is_named() {
    let s = stage("behind").await;
    // One that is offline is left out by an update, a newer one is not behind, and one without a version says nothing.
    s.devices(&[(12, "3.4.2.709892", true), (40, OLD, true), (50, OLD, false), (60, "3.4.3.1-res", true), (70, "", true), (80, "not known", true)]);
    let v = s.versions(&[]).await;
    assert_eq!(v["behind"], json!([{ "id": 40, "name": "Kitchen Touch Screen", "version": OLD }]));
    assert_eq!(v["catch_up"], json!({ "version": NOW, "here": true, "why_not": "" }));
    assert_eq!((&v["versions"], &v["current_version"], &v["project"], &v["backup"]), (&json!([]), &json!(NOW), &json!("Lake House"), &json!(false)));
    // What Control4 offers stands beside it as before.
    let v = s.versions(&[NEXT, "4.3.0.766029-res"]).await;
    assert_eq!((&v["versions"][0]["version"], &v["versions"][0]["here"], &v["versions"][1]["here"], v["behind"].as_array().map(Vec::len)), (&json!(NEXT), &json!(true), &json!(false), Some(1)));
    s.devices(&[(12, NOW, true), (40, NOW, true), (50, OLD, false)]);
    let v = s.versions(&[]).await;
    assert_eq!((&v["behind"], &v["catch_up"]), (&json!([]), &json!({ "version": NOW, "here": false, "why_not": format!("Every device already runs {NOW}.") })));
    // An Update Manager that names no device is not taken for one where all is well.
    s.devices(&[]);
    let v = s.versions(&[]).await;
    assert!(v["catch_up"]["here"] == false && v["catch_up"]["why_not"].as_str().unwrap().contains("named no device"), "{v}");
    // OS 4 stays with Control4, and a virtual controller is not asked at all.
    one_behind(&s);
    s.h.lock().unwrap().runs = "4.3.0.766029-res";
    let v = s.versions(&[]).await;
    assert!(v["behind"].as_array().unwrap().len() == 3 && v["catch_up"]["here"] == false && v["catch_up"]["why_not"].as_str().unwrap().starts_with("Control4 decides"), "{v}");
    let asked = s.sent("GET_DEVICES_STATUS").len();
    let v = update::versions_from(&s.ctx, NOW, true, &[]).await.unwrap();
    assert!(v["behind"] == json!([]) && v["catch_up"]["here"] == false && s.sent("GET_DEVICES_STATUS").len() == asked, "{v}");
    assert!(s.sent("START_UPDATE").is_empty() && s.sent("EVALUATE_TARGET_VERSION").is_empty(), "looking sends nothing that changes anything");
}
#[tokio::test(flavor = "multi_thread")]
async fn the_controllers_own_version_brings_a_device_that_is_behind_up_to_it() {
    let s = stage("own").await;
    one_behind(&s);
    s.backup(4, true);
    let v = s.start(go(NOW, "lake house", true)).await.unwrap();
    assert_eq!((&v["started"], &v["version"], &v["catch_up"]), (&json!(true), &json!(NOW), &json!(true)));
    assert_eq!(v["behind"], json!([{ "id": 40, "name": "Kitchen Touch Screen", "version": OLD }]));
    assert!(v["note"].as_str().unwrap().contains(&format!("the devices that are behind are brought to {NOW}, the version of the controller")), "{v}");
    // The controller was asked about this very version first, and then it was sent once, as an update to a newer one is.
    let asked = s.sent("EVALUATE_TARGET_VERSION");
    assert!(asked.len() == 1 && plain(&asked[0]).contains(&format!("<name>TARGET_VERSION</name><value type=\"STRING\"><static>{NOW}</static>")), "{asked:?}");
    let sent = s.sent("START_UPDATE");
    assert_eq!(sent.len(), 1);
    for part in [format!("<name>VERSION</name><value type=\"STRING\"><static>{NOW}</static>"), "<name>URL</name><value type=\"STRING\"><static>https://services.control4.com/Updates2x/v2_0/Updates.asmx</static>".into(), "<name>EMAIL</name><value type=\"STRING\"><static></static>".into(), "100116".into()] { assert!(plain(&sent[0]).contains(&part), "{part}\n{}", plain(&sent[0])) }
    assert_eq!(s.start(go(NOW, "Lake House", true)).await.unwrap_err(), "conflict", "it runs already");
    assert_eq!(s.sent("START_UPDATE").len(), 1);
}
#[tokio::test(flavor = "multi_thread")]
async fn its_own_version_is_refused_when_no_device_is_behind() {
    let s = stage("own-none").await;
    s.backup(4, true);
    let start = |version: &'static str| { let s = &s; async move { update::start_from(&s.ctx, &Args::new(go(version, "Lake House", true)), &[NEXT.to_string()]).await.unwrap_err() } };
    s.devices(&[(12, "3.4.2.709892", true), (40, NOW, true)]);
    let e = start(NOW).await;
    assert_eq!((e.code.as_str(), e.message), ("nothing_behind", format!("Every device already runs {NOW}. Nothing was sent.")));
    // One that is behind and offline would be left out, and a newer one is not behind.
    s.devices(&[(12, NOW, true), (40, OLD, false), (60, NEXT, true)]);
    assert_eq!(start(NOW).await.code, "nothing_behind");
    // An Update Manager that names no device is not taken for one that has a device behind.
    s.devices(&[]);
    let e = start(NOW).await;
    assert!(e.code == "conflict" && e.message.contains("named no device") && e.message.ends_with("Nothing was sent."), "{}", e.message);
    // A version that is neither offered nor the controller's own is refused as before, with a device behind too.
    one_behind(&s);
    for other in [OLD, "3.4.2.1-res", "3.4.3.1-res"] { let e = start(other).await; assert!(e.code == "conflict" && e.message.starts_with(&format!("Control4 does not offer {other}")), "{}", e.message) }
    assert!(s.sent("START_UPDATE").is_empty() && s.sent("EVALUATE_TARGET_VERSION").is_empty());
}
/// The same steps as in `nothing_goes_out_before_everything_is_right`, with the controller's own version.
#[tokio::test(flavor = "multi_thread")]
async fn every_safety_step_holds_for_the_controllers_own_version() {
    let s = stage("own-no").await;
    one_behind(&s);
    let e = |r: Result<Value, String>| r.unwrap_err();
    assert_eq!(e(s.start(go(NOW, "Lake House", false)).await), "needs_confirm");
    assert_eq!(e(s.start(json!({ "version": NOW, "typed": "Lake House" })).await), "needs_confirm");
    assert_eq!(e(s.start(go(NOW, "Lake", true)).await), "wrong_name");
    assert_eq!(e(s.start(json!({ "version": NOW, "confirm": true })).await), "wrong_name");
    assert_eq!(e(s.start(go(NOW, "Lake House", true)).await), "no_backup");
    s.backup(90, true);
    s.backup(5, false);
    s.backup_of("u-2", 6, true);
    assert_eq!(e(s.start(go(NOW, "Lake House", true)).await), "no_backup", "an old one, a broken one and one of another house do not count");
    s.backup(4, true);
    for state in [0, 2, 3] { s.h.lock().unwrap().state = state; assert_eq!(e(s.start(go(NOW, "Lake House", true)).await), "conflict", "{state}") }
    s.h.lock().unwrap().state = 1;
    s.h.lock().unwrap().judge = Some(false);
    assert_eq!(e(s.start(go(NOW, "Lake House", true)).await), "not_ready");
    s.h.lock().unwrap().judge = Some(true);
    s.h.lock().unwrap().locked = true;
    assert_eq!(e(s.start(go(NOW, "Lake House", true)).await), "conflict");
    s.h.lock().unwrap().locked = false;
    // A controller on OS 4 or later: Control4's permission is not gone around by its own version either.
    s.h.lock().unwrap().runs = "4.3.0.766029-res";
    assert_eq!(e(s.start(go("4.3.0.766029-res", "Lake House", true)).await), "control4_decides");
    s.h.lock().unwrap().runs = NOW;
    assert!(s.sent("START_UPDATE").is_empty());
    // A controller that refuses is believed.
    s.h.lock().unwrap().start = "ERROR: component operation in progress";
    assert_eq!(e(s.start(go(NOW, "Lake House", true)).await), "refused");
    // Every step above stood in the way by itself: with all of them right, the same call goes through.
    s.h.lock().unwrap().start = "";
    assert_eq!(s.start(go(NOW, "Lake House", true)).await.unwrap()["started"], true);
    assert_eq!(s.sent("START_UPDATE").len(), 2);
}

/// Nothing is ever erased here: it is refused before anything goes out.
#[tokio::test(flavor = "multi_thread")]
async fn a_controller_is_not_erased_without_a_backup_of_its_project() {
    let s = stage("erase").await;
    let erase = |typed: &str| c4_area_tools::dispatch("toolbox_erase", json!({ "job": "factory", "typed": typed, "confirm": true }), &s.ctx);
    assert_eq!(erase("Kitchen").await.unwrap_err().code, "wrong_name");
    assert_eq!(erase("rack controller").await.unwrap_err().code, "no_backup");
    s.backup(90, true);
    s.backup(5, false);
    assert_eq!(erase("Rack Controller").await.unwrap_err().code, "no_backup", "an old one and a broken one do not count");
}
