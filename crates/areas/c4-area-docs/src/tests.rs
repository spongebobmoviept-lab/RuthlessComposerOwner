//! The whole area against a made-up site. No test ever leaves this computer.

use crate::links::{address, HELP};
use crate::net::{Ask, Got, How, Miss, Net};
use crate::*;
use c4_ctx::CtxConfig;
use std::collections::HashMap;
use std::sync::Mutex;

/// A site of our own: addresses and what they answer. It counts what it is asked.
#[derive(Default)]
struct Site {
    pages: Mutex<HashMap<String, (String, Vec<u8>)>>,
    leads: HashMap<String, String>,
    asked: Mutex<Vec<String>>,
    offline: Mutex<bool>,
}
impl Net for Site {
    fn ask<'a>(&'a self, how: How, url: &'a str) -> Ask<'a> {
        Box::pin(async move {
            self.asked.lock().unwrap().push(format!("{how:?} {url}"));
            if *self.offline.lock().unwrap() {
                return Err(Miss::Offline("no answer".into()));
            }
            if links::split(url).is_some_and(|(h, _)| links::sign_in(&h)) {
                return Err(Miss::SignIn("tech.control4.com".into()));
            }
            let mut way = vec![url.to_string()];
            if let Some(to) = self.leads.get(url) {
                if how == How::Head {
                    return Ok(Got { status: 301, way, to: Some(to.clone()), ..Default::default() });
                }
                way.push(to.clone());
            }
            match self.pages.lock().unwrap().get(way.last().unwrap()) {
                Some((kind, body)) => Ok(Got { status: 200, way, to: None, kind: kind.clone(), body: body.clone() }),
                // The real site answers a wrong address with a page.
                None if how == How::Head => Ok(Got { status: 200, way, ..Default::default() }),
                None => Err(Miss::Gone),
            }
        })
    }
}
impl Site {
    fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

fn site() -> Arc<Site> {
    let mut pages: HashMap<String, (String, Vec<u8>)> = help::tests::sample().into_iter().map(|(k, v)| (k, ("application/javascript".into(), v.into_bytes()))).collect();
    let mut leads = HashMap::new();
    pages.insert(list::ADDRESS.into(), ("application/json".into(), list::tests::sample()));
    let guide = |id: &str, file: &str| (address(id).unwrap(), format!("{}/{file}", address(id).unwrap()));
    let pdf = |l: &[&[&str]]| ("application/pdf".to_string(), sample::pdf(l));
    let (from, to) = guide("guide/example-5/data-sheet", "example-5-data-sheet-rev-b.pdf");
    leads.insert(from, to.clone());
    pages.insert(to, pdf(&[&["Example 5 Data Sheet", "Volts\t120"]]));
    // On the site, but not on the list.
    let (from, to) = guide("guide/example-5/dealer-installation-guide", "example-5-installation-guide-rev-c.pdf");
    leads.insert(from, to.clone());
    pages.insert(to, pdf(&[&["Example 5 Installation Guide", "Unpack it"], &["Reset", "Hold ID for ten seconds to reset the example"]]));
    leads.insert("https://ctrl4.co/example-ig".into(), "https://docs.control4.com/docs/product/example-5/dealer-installation-guide/english/latest/example-5-installation-guide-rev-c.pdf".into());
    pages.insert(format!("{HELP}content/a/dimmers.htm"), ("text/html".into(), br#"<body><div role="main" id="mc-main-content"><h1>Setting up dimmers</h1><p>Pick the load type.</p><img src="../resources/a.png"><img src="../resources/gone.png"></div></body>"#.to_vec()));
    pages.insert(format!("{HELP}content/resources/a.png"), ("image/png".into(), b"\x89PNG\r\n\x1a\nxx".to_vec()));
    Arc::new(Site { pages: Mutex::new(pages), leads, ..Default::default() })
}
fn context() -> (tempfile::TempDir, Ctx) {
    let tmp = tempfile::tempdir().unwrap();
    let ctx = Ctx::new(CtxConfig { data_dir: tmp.path().to_path_buf(), ..Default::default() });
    (tmp, ctx)
}
async fn ask(ctx: &Ctx, net: &Arc<Site>, op: &str, args: Value) -> AreaResult {
    dispatch_with(op, args, ctx, net.clone()).await
}

#[tokio::test]
async fn every_listed_op_is_known() {
    let (_tmp, ctx) = context();
    let net = site();
    for o in OPS {
        if let Err(e) = ask(&ctx, &net, o.name, json!({})).await {
            assert_ne!(e.code, "unknown_op", "{}", o.name);
        }
    }
    assert_eq!(ask(&ctx, &net, "nothing", json!({})).await.unwrap_err().code, "unknown_op");
}

#[tokio::test]
async fn a_model_finds_its_guides_and_says_why() {
    let (_tmp, ctx) = context();
    let net = site();
    let about = json!({ "maker": "Control4", "model": "C4-EXAMPLE5", "look": false });
    let v = ask(&ctx, &net, "for_model", about.clone()).await.unwrap();
    let rows = |v: &Value, k: &str| v[k].as_array().unwrap().iter().map(|g| (g["id"].as_str().unwrap().to_string(), g["kind"].as_str().unwrap().to_string(), g["why"].as_str().unwrap().to_string())).collect::<Vec<_>>();
    assert_eq!(rows(&v, "guides"), [("guide/example-5/data-sheet".into(), "Data sheet".into(), "same model".into())]);
    assert_eq!(rows(&v, "more"), [("guide/example-5/sdoc".into(), "Declaration of conformity (USA)".into(), "same model".into())]);
    assert_eq!((v["product"].as_str(), v["problem"].is_null()), (Some("EXAMPLE 5"), true));
    // The list is read once, however many ask.
    assert_eq!(net.asked(), 1);
    ask(&ctx, &net, "for_model", json!({ "maker": "Control4", "model": "C4-WD120", "look": false })).await.unwrap();
    assert_eq!(net.asked(), 1);

    // The quick look brings the installation guide with one question.
    let v = ask(&ctx, &net, "for_model", json!({ "maker": "Control4", "model": "C4-EXAMPLE5", "quick": true })).await.unwrap();
    assert_eq!(rows(&v, "guides")[0].0, "guide/example-5/dealer-installation-guide");
    assert!(net.asked() <= 3, "{:?}", net.asked.lock().unwrap());
    // With the site asked, the installation guide the list leaves out comes first.
    let v = ask(&ctx, &net, "for_model", json!({ "maker": "Control4", "model": "C4-EXAMPLE5" })).await.unwrap();
    assert_eq!(rows(&v, "guides")[0], ("guide/example-5/dealer-installation-guide".into(), "Installation guide".into(), "same model".into()));
    assert_eq!((v["guides"][0]["revision"].as_str(), v["guides"][0]["saved"].as_bool()), (Some("C"), Some(false)));
    // It asked once for each group and remembers the answer.
    let n = net.asked();
    assert!(n <= 5, "{:?}", net.asked.lock().unwrap());
    let v = ask(&ctx, &net, "for_model", about).await.unwrap();
    assert_eq!((rows(&v, "guides").len(), net.asked()), (2, n));
    // Nobody we know: no guide, no excuse.
    let v = ask(&ctx, &net, "for_model", json!({ "maker": "Somebody", "model": "Q1" })).await.unwrap();
    assert!(v["guides"].as_array().unwrap().is_empty() && v["problem"].is_null());
}

#[tokio::test]
async fn a_guide_is_fetched_once_kept_and_read() {
    let (tmp, ctx) = context();
    let net = site();
    let v = ask(&ctx, &net, "open", json!({ "link": "ctrl4.co/example-ig" })).await.unwrap();
    // The short address leads to a guide with a name; it is kept under that.
    assert_eq!((v["id"].as_str().unwrap(), v["pages"].as_i64(), v["format"].as_str(), v["revision"].as_str()), ("guide/example-5/dealer-installation-guide", Some(2), Some("pdf"), Some("C")));
    let path = v["path"].as_str().unwrap().to_string();
    assert!(path.starts_with(tmp.path().to_str().unwrap()) && path.contains("example-5-installation-guide"), "{path}");
    let n = net.asked();
    let v = ask(&ctx, &net, "open", json!({ "link": "https://ctrl4.co/example-ig" })).await.unwrap();
    assert_eq!((v["path"].as_str().unwrap(), net.asked()), (path.as_str(), n));
    let v = ask(&ctx, &net, "read", json!({ "id": "guide/example-5/dealer-installation-guide", "page": 2 })).await.unwrap();
    assert_eq!((v["text"].as_str().unwrap(), v["pages"].as_i64()), ("Reset\nHold ID for ten seconds to reset the example", Some(2)));
    let v = ask(&ctx, &net, "read", json!({ "id": "link/ctrl4.co/example-ig", "to": 9 })).await.unwrap();
    assert_eq!(v["to"], 2);
    assert!(ask(&ctx, &net, "read", json!({ "id": "guide/example-5/dealer-installation-guide", "page": 3 })).await.unwrap_err().message.contains("2 pages"));
    // Without internet it still opens; another one says why it does not.
    *net.offline.lock().unwrap() = true;
    let v = ask(&ctx, &net, "open", json!({ "id": "guide/example-5/dealer-installation-guide" })).await.unwrap();
    assert_eq!((v["path"].as_str().unwrap(), &v["problem"]), (path.as_str(), &json!(null)));
    // Asked for the newest one it gives the old one, and says so.
    let v = ask(&ctx, &net, "open", json!({ "id": "guide/example-5/dealer-installation-guide", "again": true })).await.unwrap();
    assert!(v["path"] == path && v["problem"].as_str().is_some_and(|p| p.contains("no way to the makers' site")), "{v}");
    let e = ask(&ctx, &net, "open", json!({ "id": "guide/example-5/data-sheet" })).await.unwrap_err();
    // The quiet kind: no way to the site is no fault, and a warning in the log.
    assert_eq!((e.code.as_str(), e.only_reach()), ("offline", true));
    assert!(e.message.contains("saved on this computer still opens"), "{}", e.message);
    *net.offline.lock().unwrap() = false;
    // Honest about what is not there, what needs a sign-in, and what is somewhere else.
    assert_eq!(ask(&ctx, &net, "open", json!({ "id": "guide/example-5/nothing" })).await.unwrap_err().code, "not_found");
    assert_eq!(ask(&ctx, &net, "open", json!({ "link": "https://tech.control4.com/s/article/Example" })).await.unwrap_err().code, "sign_in");
    assert_eq!(ask(&ctx, &net, "open", json!({ "id": "../../etc/passwd" })).await.unwrap_err().code, "bad_request");
    assert_eq!(ask(&ctx, &net, "open", json!({})).await.unwrap_err().code, "bad_request");
    let v = ask(&ctx, &net, "saved", json!({})).await.unwrap();
    assert_eq!(v["guides"].as_array().unwrap().len(), 1);
    ask(&ctx, &net, "forget", json!({ "id": "link/ctrl4.co/example-ig" })).await.unwrap();
    assert!(!std::path::Path::new(&path).exists());
    assert_eq!(ask(&ctx, &net, "status", json!({})).await.unwrap()["saved"]["count"], 0);
}

#[tokio::test]
async fn two_who_want_the_same_guide_share_the_way() {
    let (_tmp, ctx) = context();
    let net = site();
    ask(&ctx, &net, "for_model", json!({ "model": "C4-EXAMPLE5", "look": false })).await.unwrap();
    let n = net.asked();
    let want = json!({ "id": "guide/example-5/data-sheet" });
    let (a, b) = tokio::join!(ask(&ctx, &net, "open", want.clone()), ask(&ctx, &net, "open", want.clone()));
    assert_eq!((a.unwrap()["pages"].as_u64(), b.unwrap()["pages"].as_u64()), (Some(1), Some(1)));
    assert_eq!(net.asked(), n + 1);
    // The one who asked is gone: the guide comes all the same.
    let want = json!({ "id": "guide/example-5/dealer-installation-guide" });
    let _ = tokio::time::timeout(std::time::Duration::ZERO, ask(&ctx, &net, "open", want)).await;
    for _ in 0..200 {
        if ask(&ctx, &net, "saved", json!({})).await.unwrap()["guides"].as_array().unwrap().len() == 2 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("it was not saved");
}

#[tokio::test]
async fn a_help_topic_with_its_pictures() {
    let (_tmp, ctx) = context();
    let net = site();
    let v = ask(&ctx, &net, "help", json!({})).await.unwrap();
    assert_eq!(v["topics"].as_array().unwrap().len(), 5);
    let v = ask(&ctx, &net, "open", json!({ "id": "help/a/dimmers.htm" })).await.unwrap();
    assert_eq!((v["title"].as_str(), v["format"].as_str(), v["pictures_left"].as_i64(), v["kind"].as_str()), (Some("Setting up dimmers"), Some("html"), Some(2), Some("Help")));
    // One picture comes, the other is not there and is not asked for again.
    assert_eq!(ask(&ctx, &net, "pictures", json!({ "id": "help/a/dimmers.htm" })).await.unwrap()["left"], 0);
    let html = std::fs::read_to_string(v["path"].as_str().unwrap()).unwrap();
    assert!(html.contains("data:image/png;base64,") && !html.contains("https://docs.control4.com"), "{html}");
    let n = net.asked();
    ask(&ctx, &net, "pictures", json!({ "id": "help/a/dimmers.htm" })).await.unwrap();
    assert_eq!(net.asked(), n);
    assert_eq!(ask(&ctx, &net, "read", json!({ "id": "help/a/dimmers.htm" })).await.unwrap()["text"], "Setting up dimmers\nPick the load type.");
}

#[tokio::test]
async fn one_search_over_everything() {
    let (_tmp, ctx) = context();
    let net = site();
    let find = async |t: &str| ask(&ctx, &net, "search", json!({ "text": t })).await.unwrap();
    let ids = |v: &Value, k: &str| v[k].as_array().unwrap().iter().map(|g| g["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let v = find("example 5").await;
    assert_eq!(ids(&v, "guides"), ["guide/example-5/data-sheet", "guide/example-5/sdoc"]);
    assert_eq!(ids(&find("example5 sheet").await, "guides"), ["guide/example-5/data-sheet"]);
    assert_eq!(ids(&find("C4-WD277").await, "guides"), ["guide/wall-dimmer/installation-guide-120v277v"]);
    // Titles of the help at once, its words as soon as they are here.
    assert_eq!(ids(&v, "help"), Vec::<String>::new());
    for _ in 0..200 {
        if find("identify").await["help_complete"] == true {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert_eq!(ids(&find("identify").await, "help"), ["help/a/keypads.htm", "help/a/dimmers.htm"]);
    // The words of a guide count once it is here, with the page and the line.
    assert!(ids(&find("ten seconds").await, "inside").is_empty());
    ask(&ctx, &net, "open", json!({ "id": "guide/example-5/dealer-installation-guide" })).await.unwrap();
    let v = find("reset example ten").await;
    assert_eq!((ids(&v, "inside"), v["inside"][0]["page"].as_i64(), v["inside"][0]["line"].as_str().unwrap()), (vec!["guide/example-5/dealer-installation-guide".to_string()], Some(2), "Hold ID for ten seconds to reset the example"));
    // And so do the person's own notes.
    ask(&ctx, &net, "note_set", json!({ "maker": "Control4", "model": "C4-EXAMPLE5", "text": "The *second* reset button is under the lid." })).await.unwrap();
    assert_eq!(ids(&find("lid").await, "inside"), ["note/control4-c4-example5"]);
    assert_eq!(ids(&find("example5 lid").await, "inside"), ["note/control4-c4-example5"]);
    assert!(ids(&find("").await, "guides").is_empty());
}

#[tokio::test]
async fn notes_belong_to_the_model() {
    let (_tmp, ctx) = context();
    let net = site();
    let dev = json!({ "maker": "Control4", "model": "C4-EXAMPLE5" });
    assert_eq!(ask(&ctx, &net, "note_get", dev.clone()).await.unwrap()["text"], "");
    let mut set = dev.clone();
    set["text"] = json!("Port 2 is dead on the one in the rack");
    ask(&ctx, &net, "note_set", set.clone()).await.unwrap();
    assert_eq!(ask(&ctx, &net, "note_get", dev.clone()).await.unwrap()["text"], "Port 2 is dead on the one in the rack");
    let v = ask(&ctx, &net, "for_model", json!({ "maker": "Control4", "model": "C4-EXAMPLE5", "look": false })).await.unwrap();
    assert_eq!(v["note"], true);
    assert_eq!(ask(&ctx, &net, "read", json!({ "id": "note/control4-c4-example5" })).await.unwrap()["text"], "Port 2 is dead on the one in the rack");
    // The page of all notes only knows the name of a note. What is changed there keeps the device's name.
    let title = |v: &Value| v["notes"][0]["title"].as_str().unwrap_or("").to_string();
    let had = title(&ask(&ctx, &net, "saved", json!({})).await.unwrap());
    assert!(had.contains("5") && had != "control4 c4 example5", "{had}");
    let key = json!({ "key": "control4-c4-example5" });
    assert_eq!(ask(&ctx, &net, "note_get", key).await.unwrap()["text"], "Port 2 is dead on the one in the rack");
    ask(&ctx, &net, "note_set", json!({ "key": "note/control4-c4-example5", "text": "Port 2 works again" })).await.unwrap();
    let v = ask(&ctx, &net, "saved", json!({})).await.unwrap();
    assert_eq!((title(&v), v["notes"][0]["text"].as_str().unwrap()), (had, "Port 2 works again"));
    set["text"] = json!("");
    ask(&ctx, &net, "note_set", set).await.unwrap();
    assert_eq!(ask(&ctx, &net, "note_get", dev).await.unwrap()["text"], "");
    assert_eq!(ask(&ctx, &net, "note_get", json!({})).await.unwrap_err().code, "bad_request");
}

#[tokio::test]
async fn without_internet_it_says_so_and_does_not_hammer() {
    let (_tmp, ctx) = context();
    let net = site();
    *net.offline.lock().unwrap() = true;
    let about = json!({ "maker": "Control4", "model": "C4-EXAMPLE5" });
    let v = ask(&ctx, &net, "for_model", about.clone()).await.unwrap();
    assert!(v["guides"].as_array().unwrap().is_empty() && v["problem"].as_str().unwrap().contains("no way to the makers' site"));
    for _ in 0..5 {
        ask(&ctx, &net, "for_model", about.clone()).await.unwrap();
    }
    assert_eq!(net.asked(), 1);
    // Somebody who presses "Try again" means it.
    *net.offline.lock().unwrap() = false;
    assert_eq!(ask(&ctx, &net, "refresh", json!({})).await.unwrap()["guides"], 17);
    assert!(ask(&ctx, &net, "for_model", about).await.unwrap()["problem"].is_null());
}

#[tokio::test]
async fn an_old_list_is_used_while_the_new_one_comes() {
    let (_tmp, ctx) = context();
    let net = site();
    let d = Desk::new(&ctx, net.clone()).unwrap();
    d.store.put_list(&list::read(&list::tests::sample(), now() - 40 * 24 * 3600).unwrap()).unwrap();
    assert_eq!(ask(&ctx, &net, "status", json!({})).await.unwrap()["list"]["old"], true);
    assert_eq!(net.asked(), 0);
    let mut hub = ctx.hub();
    ask(&ctx, &net, "for_model", json!({ "maker": "Control4", "model": "C4-EXAMPLE5", "look": false })).await.unwrap();
    let told = tokio::time::timeout(std::time::Duration::from_secs(5), hub.recv()).await.unwrap().unwrap();
    assert_eq!(told.name, "docs.changed");
    assert_eq!(ask(&ctx, &net, "status", json!({})).await.unwrap()["list"]["old"], false);
}

#[tokio::test]
async fn a_project_needs_a_controller_the_rest_does_not() {
    let (_tmp, ctx) = context();
    let net = site();
    for (op, args) in [("for_item", json!({ "id": 5 })), ("for_project", json!({})), ("save_for_project", json!({}))] {
        let e = ask(&ctx, &net, op, args).await.unwrap_err();
        assert_eq!(e.status, 409, "{op}: {e:?}");
    }
    assert_eq!(ask(&ctx, &net, "save_stop", json!({})).await.unwrap_err().code, "conflict");
}

#[tokio::test]
async fn every_guide_by_brand_and_all_of_them_saved() {
    let (_tmp, ctx) = context();
    let net = site();
    let v = ask(&ctx, &net, "all", json!({})).await.unwrap();
    let rows = v["guides"].as_array().unwrap().clone();
    let hidden = v["hidden"].as_u64().unwrap() as usize;
    assert!(hidden > 0 && !rows.iter().any(|g| g["kind"].as_str().unwrap().starts_with("Declaration")), "{rows:?}");
    let all = ask(&ctx, &net, "all", json!({ "papers": true })).await.unwrap();
    assert_eq!((all["guides"].as_array().unwrap().len(), all["hidden"].as_u64()), (rows.len() + hidden, Some(0)));
    let of = |id: &str| rows.iter().find(|g| g["id"] == id).cloned().unwrap();
    let g = of("guide/example-5/data-sheet");
    assert_eq!((g["brand"].as_str(), g["product"].as_str(), g["kind"].as_str(), g["saved"].as_bool()), (Some("Control4"), Some("EXAMPLE 5"), Some("Data sheet"), Some(false)));
    // One place for each brand: its guides stand together.
    let brands: Vec<&str> = rows.iter().map(|g| g["brand"].as_str().unwrap()).collect();
    let mut once = brands.clone();
    once.dedup();
    let mut sorted = once.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(once.len(), sorted.len(), "{brands:?}");
    assert_eq!((list::brand("Luma X20 IP Camera"), list::brand("WattBox 800"), list::brand("Cleaf Lamp"), list::brand("EA-1")), ("Luma", "WattBox", "Control4", "Control4"));

    // Save them all: what the site has comes, the rest is named, and the declarations are not asked for.
    ask(&ctx, &net, "save_all", json!({})).await.unwrap();
    let mut job = json!({});
    for _ in 0..500 {
        job = ask(&ctx, &net, "status", json!({})).await.unwrap()["job"].clone();
        if job["state"] != "running" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!((job["state"].as_str(), job["what"].as_str(), job["saved"].as_u64()), (Some("done"), Some("all"), Some(1)), "{job}");
    assert!(!job["failed"].as_array().unwrap().is_empty());
    assert!(!net.asked.lock().unwrap().iter().any(|a| a.contains("sdoc")));
    let v = ask(&ctx, &net, "all", json!({})).await.unwrap();
    assert!(v["guides"].as_array().unwrap().iter().any(|g| g["id"] == "guide/example-5/data-sheet" && g["saved"] == true));
}

#[tokio::test]
async fn devices_from_elsewhere_get_their_guides_without_asking_for_each() {
    let (_tmp, ctx) = context();
    let net = site();
    let v = ask(&ctx, &net, "for_models", json!({ "models": [{ "maker": "Control4", "model": "C4-EXAMPLE5" }, { "maker": "Somebody", "model": "Q1" }, { "maker": "Nobody" }] })).await.unwrap();
    let d = v["devices"].as_array().unwrap();
    assert_eq!((d.len(), d[0]["guides"][0]["id"].as_str(), d[1]["guides"].as_array().unwrap().len()), (2, Some("guide/example-5/data-sheet"), 0));
    assert_eq!(net.asked(), 1, "the list, once");
    assert_eq!(ask(&ctx, &net, "opening", json!({ "id": "guide/example-5/data-sheet" })).await.unwrap()["opening"], false);
}
