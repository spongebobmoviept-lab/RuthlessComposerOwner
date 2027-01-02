//! The support page against a stand-in with made-up answers. No test ever leaves this computer.

use super::*;
use crate::net::{Ask, How, Miss, Net};
use crate::{dispatch_to, links};
use c4_ctx::c4_core;
use c4_ctx::{Ctx, CtxConfig};
use std::future::Future;
use std::pin::Pin;

const USER: &str = "example-dealer";
const PASSWORD: &str = "Made-up/pass 1&2";
const TICKET: &str = "made-up.ticket+1";
const TOKEN: &str = "made-up-token-1";
const SESSION: &str = "made-up-session";

/// What the stand-in does differently from the usual.
#[derive(Default)]
struct Mood {
    /// The session has run out.
    over: bool,
    /// Data calls that are answered with something else.
    odd: Vec<&'static str>,
    /// The site was renewed: data calls that know the old one are turned away.
    version: u32,
    token_in_cookie: bool,
    europe: bool,
    /// Where the answer of the dealer portal leads.
    leads: Option<&'static str>,
    no_button: bool,
    offline: bool,
}
#[derive(Default)]
struct Site {
    mood: Mutex<Mood>,
    /// Every request as text: with these the manners are checked.
    asked: Mutex<Vec<(String, Request)>>,
}
fn reply(status: u16, headers: &[(&str, &str)], body: impl Into<Vec<u8>>) -> Reply {
    Reply { status, reason: String::new(), headers: headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), body: body.into() }
}
fn page_of(app: &str, version: u32) -> String {
    let about = json!({ "mode": "PROD", "app": app, "fwuid": format!("fw{version}"), "loaded": { format!("APPLICATION@markup://{app}"): "1_x" } }).to_string();
    let q = c4_core::http::quote_plus(&about);
    format!(r#"<html><head><script src="/s/sfsites/l/{q}/app.js"></script></head><body><p>location.href = "/nowhere"</p><script src="/s/sfsites/l/{q}/bootstrap.js?aura.attributes=%7B%7D&amp;x=1"></script></body></html>"#)
}
fn field(form: &str, key: &str) -> String {
    form.split('&').find_map(|p| p.strip_prefix(&format!("{key}="))).map(|v| unquote(&v.replace('+', " "))).unwrap_or_default()
}
fn value(v: Value) -> Reply {
    reply(200, &[], json!({ "actions": [{ "id": "1;a", "state": "SUCCESS", "returnValue": v, "error": [] }], "context": {}, "perfSummary": {} }).to_string())
}

impl Site {
    fn answer(&self, host: &str, r: &Request) -> Reply {
        let m = self.mood.lock().unwrap();
        let path = r.path.split('?').next().unwrap();
        let body = String::from_utf8_lossy(r.body.as_deref().unwrap_or_default()).to_string();
        let cookie = r.headers.iter().find(|(k, _)| k == "Cookie").map(|(_, v)| v.clone()).unwrap_or_default();
        let inside = cookie.contains(&format!("sid={SESSION}")) && !m.over;
        match (host, path) {
            (HOST, "/s/login/") => reply(200, &[("Set-Cookie", "guest=1; path=/; secure"), ("Set-Cookie", "old=; expires=Thu, 01-Jan-1970 00:00:00 GMT")], page_of("siteforce:loginApp2", 1)),
            (HOST, "/saml/authn-request.jsp") => reply(302, &[("Location", "https://dealer.control4.com/SAML/SingleSignOnService?SAMLRequest=a%2Fb%3D&RelayState=%2Fs%2F&SigAlg=x&Signature=y%2Bz")], ""),
            (HOST, "/login") => {
                assert_eq!((field(&body, "SAMLResponse"), field(&body, "RelayState")), ("PD9+/w==".into(), "/s/".into()));
                reply(200, &[("Set-Cookie", &format!("sid={SESSION}; domain=.control4.com; path=/; secure; HttpOnly")), ("Set-Cookie", "elsewhere=1; domain=example.com")], r#"<html><script>window.location.replace('https:\/\/tech.control4.com\/secur\/frontdoor.jsp?a=1\u0026b=2');</script></html>"#)
            }
            (HOST, "/secur/frontdoor.jsp") => reply(302, &[("Location", "/s/")], ""),
            (HOST, "/s/") if !inside => reply(302, &[("Location", "https://tech.control4.com/s/login/")], ""),
            (HOST, "/s/") => reply(200, &[("Set-Cookie", &format!("__Host-ERIC_PROD1={TOKEN}; path=/; secure"))], page_of("siteforce:communityApp", m.version)),
            (HOST, p) if p.ends_with("/bootstrap.js") => {
                assert!(r.path.contains("&x=1") && !r.path.contains("&amp;"));
                let t = if m.token_in_cookie { r#""eikoocnekot":"__Host-ERIC_PROD1""#.to_string() } else { format!(r#""token":"{TOKEN}""#) };
                reply(200, &[], format!(r#"Object.assign(window.Aura.appBootstrap, {{"menu":[{{"to":"/recordlist/Example_Patch__c/All_Patches"}}],{t}}});"#))
            }
            (HOST, "/s/sfsites/aura") => self.data(&m, &body, inside),
            (HOST, "/servlet/rtaImage") if inside => reply(200, &[], b"\x89PNG\r\n\x1a\nxx".to_vec()),
            (HOST, "/secur/logout.jsp") => reply(200, &[], ""),
            ("dealer-api.control4.com", "/api/authentication/login") => {
                let v: Value = serde_json::from_str(&body).unwrap();
                assert_eq!(v["currentPortal"], 1);
                if v["username"] != USER || v["password"] != PASSWORD {
                    return reply(200, &[], json!({ "authError": "The username or password is incorrect." }).to_string());
                }
                if m.europe {
                    return reply(200, &[], json!({ "isSecondaryAttempt": true, "destinationPortalUrl": "https://dealer-emea.control4.com", "authToken": "x" }).to_string());
                }
                reply(200, &[], json!({ "authError": null, "jwt": { "token": TICKET, "expires": 3600 }, "user": { "loginName": USER } }).to_string())
            }
            ("dealer-api.control4.com", "/saml/SingleSignOnService") => {
                assert_eq!(r.path, "/saml/SingleSignOnService?token=made-up.ticket%2B1&source=community&SAMLRequest=a%2Fb%3D&RelayState=%2Fs%2F&SigAlg=x&Signature=y%2Bz");
                if let Some(to) = m.leads {
                    return reply(302, &[("Location", to)], "");
                }
                reply(200, &[], r#"<html><body onload="document.forms[0].submit()"><form method="post" action="https://tech.control4.com/login?so=1"><input type="hidden" name="SAMLResponse" value="PD9+/w=="/><input type="hidden" name="RelayState" value="&#x2F;s&#x2F;"/><input type="submit"/></form></body></html>"#)
            }
            _ => reply(404, &[], "<html>No such page</html>"),
        }
    }
    fn data(&self, m: &Mood, form: &str, inside: bool) -> Reply {
        let v: Value = serde_json::from_str(&field(form, "message")).unwrap();
        let context: Value = serde_json::from_str(&field(form, "aura.context")).unwrap();
        let (a, token) = (&v["actions"][0], field(form, "aura.token"));
        let action = a["descriptor"].as_str().unwrap().to_string();
        let p = &a["params"];
        if action.ends_with("getSamlSsoUrlNoCache") {
            assert_eq!((context["app"].as_str(), p["samlId"].as_str(), token.as_str()), (Some("siteforce:loginApp2"), Some(BUTTON), "null"));
            return if m.no_button { value(json!(null)) } else { value(json!("https://tech.control4.com/saml/authn-request.jsp?saml_request_id=1")) };
        }
        if !inside {
            return reply(200, &[], r#"{"exceptionEvent":true,"event":{"descriptor":"markup://aura:invalidSession"}}/*ERROR*/"#);
        }
        assert_eq!((context["app"].as_str(), token.as_str()), (Some("siteforce:communityApp"), TOKEN));
        if context["fwuid"] != format!("fw{}", m.version) {
            return reply(200, &[], r#"*/{"exceptionEvent":true,"event":{"descriptor":"markup://aura:clientOutOfSync"}}/*ERROR*/"#);
        }
        if m.odd.iter().any(|o| action.contains(o)) {
            return reply(200, &[], r#"{"actions":[{"id":"1;a","state":"ERROR","error":[{"message":"x"}]}]}"#);
        }
        if action.contains("ApexActionController") || action.starts_with("apex://KnowledgeSearchController") {
            let (what, wrapped) = if action.starts_with("apex") { (p, false) } else { (&p["params"], true) };
            let rows = match what["searchTerm"].as_str().unwrap() {
                "nothing" => json!([]),
                _ => json!([
                    { "Id": "ka0000000000001AAA", "Title": "Example Lamp EX-5 &amp; EX-7 driver", "UrlName": "Example-Lamp-EX-5", "RecordTypeId": "012000000000001AAA" },
                    { "Id": "ka0000000000002AAA", "Title": "Example Lamp EX-50 driver", "UrlName": "Example-Lamp-EX-50", "RecordTypeId": "012000000000001AAA" },
                ]),
            };
            return value(if wrapped { json!({ "returnValue": rows, "cacheable": false }) } else { rows });
        }
        if action.contains("searchResultsKeyword") {
            assert_eq!(p["objectApiName"], "Knowledge__kav");
            let one = |id: &str, title: &str, url: &str, kind: Value| json!({ "record": { "apiName": "Knowledge__kav", "id": id, "lastModifiedDate": "2026-03-04T10:00:00.000Z", "recordTypeInfo": kind, "fields": { "Title": { "displayValue": null, "value": title }, "UrlName": { "displayValue": null, "value": url } } } });
            let rows = if p["q"] == "nothing" { json!([]) } else { json!([one("ka0000000000003AAA", "Reset the EX-5", "Reset-the-EX-5", json!({ "name": "Known Issue" })), one("ka0000000000004AAA", "Lamps that flicker", "Lamps-that-flicker", json!(null))]) };
            return value(json!({ "keywordSearchResult": { "objectApiName": "Knowledge__kav", "nextPageToken": null, "records": rows } }));
        }
        if action.contains("getListRecordsByName") {
            assert_eq!((p["objectApiName"].as_str(), p["listViewApiName"].as_str()), (Some("Example_Patch__c"), Some("All_Patches")));
            let f = |v: &str| json!({ "displayValue": null, "value": v });
            return value(json!({ "count": 1, "sortBy": [], "records": [{ "apiName": "Example_Patch__c", "id": "a0B000000000001AAA", "fields": { "Name": f("Lamp patch"), "Patch_Version__c": f("1.2"), "Affected_OS__c": f("3.4.0"), "Affected_OS_End__c": f("4.0.0"), "Patch_Release_Date__c": f("2026-02-01") } }] }));
        }
        assert!(action.contains("getRecordWithLayouts"), "{action}");
        let f = |v: Value| json!({ "displayValue": null, "value": v });
        value(match p["recordId"].as_str().unwrap() {
            "ka0000000000001AAA" => json!({ "apiName": "Knowledge__kav", "id": "ka0000000000001AAA", "fields": {
                "Title": f(json!("Example Lamp EX-5 driver")), "Language": f(json!("en_US")), "OwnerId": f(json!("005000000000001AAA")), "Hidden__c": f(json!(false)),
                "Driver_Version__c": f(json!("12 <b")), "Setup_Notes__c": f(json!("<p>Press <b>ID</b> four times.</p><script>bad()</script><p><img src=\"/servlet/rtaImage?eid=1&amp;refid=2\"></p>")) } }),
            "a0B000000000001AAA" => json!({ "id": "a0B000000000001AAA", "fields": { "Name": f(json!("Lamp patch")), "Installation_Steps__c": f(json!("One\nTwo")), "Patch_Release_Date__c": f(json!("2026-02-01")) } }),
            _ => json!({ "id": "x", "fields": {} }),
        })
    }
    fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
    fn count(&self, what: &str) -> usize {
        self.asked.lock().unwrap().iter().filter(|(h, r)| format!("{h}{} {}", r.path, String::from_utf8_lossy(r.body.as_deref().unwrap_or_default())).contains(what)).count()
    }
}
impl Transport for Site {
    fn send<'a>(&'a self, host: &'a str, r: Request) -> Pin<Box<dyn Future<Output = c4_core::Result<Reply>> + Send + 'a>> {
        Box::pin(async move {
            self.asked.lock().unwrap().push((host.to_string(), r.clone()));
            if self.mood.lock().unwrap().offline {
                return Err(c4_core::Error::Invalid(format!("cannot reach it, asked with {}", r.path)));
            }
            Ok(self.answer(host, &r))
        })
    }
}
/// The public sites are not there: nothing in here may need them.
struct Nowhere;
impl Net for Nowhere {
    fn ask<'a>(&'a self, _: How, _: &'a str) -> Ask<'a> {
        Box::pin(async { Err(Miss::Offline("no answer".into())) })
    }
}

fn new() -> (Arc<Site>, Arc<Support>) {
    let site = Arc::new(Site::default());
    (site.clone(), Arc::new(Support::new(site, Duration::ZERO)))
}
async fn inside() -> (Arc<Site>, Arc<Support>) {
    let (site, page) = new();
    page.sign_in(USER, PASSWORD).await.unwrap();
    (site, page)
}
fn context() -> (tempfile::TempDir, Ctx) {
    let tmp = tempfile::tempdir().unwrap();
    let ctx = Ctx::new(CtxConfig { data_dir: tmp.path().to_path_buf(), ..Default::default() });
    (tmp, ctx)
}
async fn ask(ctx: &Ctx, page: &Arc<Support>, op: &str, args: Value) -> AreaResult {
    dispatch_to(op, args, ctx, Arc::new(Nowhere), page.clone()).await
}
fn ids(v: &Value) -> Vec<&str> {
    v["guides"].as_array().unwrap().iter().map(|g| g["id"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn the_way_in_and_out() {
    let (site, page) = new();
    assert_eq!(page.status(), json!({ "signed_in": false, "user": null, "why": null }));
    let v = page.sign_in(USER, PASSWORD).await.unwrap();
    assert_eq!((v["signed_in"].as_bool(), v["user"].as_str()), (Some(true), Some(USER)));
    // The password goes to the dealer portal's own door, once, and nowhere else.
    let word = |r: &Request| { let all = format!("{} {} {:?}", r.path, String::from_utf8_lossy(r.body.as_deref().unwrap_or_default()), r.headers); all.contains("Made-up") };
    let with: Vec<String> = site.asked.lock().unwrap().iter().filter(|(_, r)| word(r)).map(|(h, r)| format!("{h}{}", r.path)).collect();
    assert_eq!(with, ["dealer-api.control4.com/api/authentication/login"]);
    // The session is not shown to other sites, and cookies of other sites are not taken.
    assert!(site.asked.lock().unwrap().iter().all(|(_, r)| !r.headers.iter().any(|(_, v)| v.contains("elsewhere"))));
    assert!(site.asked() <= 12, "{}", site.asked());
    // Signed in already: nothing is asked.
    let n = site.asked();
    page.sign_in(USER, PASSWORD).await.unwrap();
    assert_eq!(site.asked(), n);
    assert_eq!(page.sign_out().await["signed_in"], false);
    assert!(page.state.lock().await.jar.0.is_empty());
    let n = site.asked();
    assert!(page.search("lamp").await.unwrap().hits.is_empty() && page.of_device(&Device { model: "EX-5".into(), ..Default::default() }).await.unwrap().hits.is_empty());
    assert_eq!(site.asked(), n, "nobody is signed in: nothing is asked");
}

#[tokio::test]
async fn a_no_is_told_in_plain_words_and_without_the_password() {
    let (site, page) = new();
    let e = page.sign_in(USER, "Wrong-Made-up").await.unwrap_err();
    assert_eq!(e.code, "refused");
    assert!(e.message.contains("username or password is incorrect") && !format!("{e:?} {}", page.status()).contains("Wrong-Made-up"), "{e:?}");
    assert_eq!((page.status()["signed_in"].as_bool(), site.count("api/authentication/login")), (Some(false), 1));

    for (mood, says, sent) in [
        (Mood { no_button: true, ..Default::default() }, "button Control4 Portal has changed", 0),
        (Mood { europe: true, ..Default::default() }, "Europe", 1),
        (Mood { leads: Some("https://example.com/x"), ..Default::default() }, "example.com", 1),
        (Mood { leads: Some("https://tech.control4.com/s/"), ..Default::default() }, "did not let it in", 1),
        (Mood { offline: true, ..Default::default() }, "cannot be reached", 0),
    ] {
        let (site, page) = new();
        *site.mood.lock().unwrap() = mood;
        let e = page.sign_in(USER, PASSWORD).await.unwrap_err();
        assert!(e.message.contains(says), "{says}: {}", e.message);
        assert!(!e.message.contains(TICKET) && !e.message.contains("Made-up"));
        assert_eq!((site.count("api/authentication/login"), site.count("example.com")), (sent, 0), "{says}");
        assert_eq!((page.signed_in(), page.status()["why"].as_str()), (false, Some(e.message.as_str())));
    }
}

#[tokio::test]
async fn searching_and_what_a_device_has() {
    let (site, page) = inside().await;
    let (_tmp, ctx) = context();
    let v = ask(&ctx, &page, "support_search", json!({ "text": "EX-5" })).await.unwrap();
    assert_eq!(ids(&v), ["link/tech.control4.com/s/article/Example-Lamp-EX-5", "link/tech.control4.com/s/article/Example-Lamp-EX-50", "link/tech.control4.com/s/article/Reset-the-EX-5", "link/tech.control4.com/s/article/Lamps-that-flicker"]);
    let row = |n: usize, k: &str| v["guides"][n][k].as_str().unwrap().to_string();
    assert_eq!((row(0, "title"), row(0, "kind"), row(0, "date"), row(0, "link")), ("Example Lamp EX-5 & EX-7 driver".into(), "Driver documentation".into(), "".into(), "https://tech.control4.com/s/article/Example-Lamp-EX-5".into()));
    assert_eq!((row(2, "kind"), row(2, "date"), row(3, "kind")), ("Known Issue".into(), "2026-03-04".into(), "Support article".into()));
    assert!(v["missing"].as_array().unwrap().is_empty() && v["problem"].is_null() && v["signed_in"] == true);
    // The same again asks nobody. Another word does not read the list of patches again.
    let n = site.asked();
    ask(&ctx, &page, "support_search", json!({ "text": "ex-5" })).await.unwrap();
    assert_eq!(site.asked(), n);
    let v = ask(&ctx, &page, "support_search", json!({ "text": "patch lamp" })).await.unwrap();
    assert_eq!(site.asked(), n + 2);
    let p = v["guides"].as_array().unwrap().iter().find(|g| g["kind"] == "Patch").unwrap();
    assert_eq!((p["id"].as_str(), p["date"].as_str(), p["line"].as_str()), (Some("link/tech.control4.com/s/detail/a0B000000000001AAA"), Some("2026-02-01"), Some("Version 1.2, for OS 3.4.0 to 4.0.0")));
    // Nothing found is an answer too.
    let v = ask(&ctx, &page, "support_search", json!({ "text": "nothing" })).await.unwrap();
    assert!(ids(&v).is_empty() && v["problem"].is_null(), "{v}");

    // Only what names this very model; EX-50 is another one.
    let v = ask(&ctx, &page, "support_for_device", json!({ "maker": "Example", "model": "EX5" })).await.unwrap();
    assert_eq!(ids(&v), ["link/tech.control4.com/s/article/Example-Lamp-EX-5", "link/tech.control4.com/s/article/Reset-the-EX-5"]);
    let n = site.asked();
    ask(&ctx, &page, "support_for_device", json!({ "maker": "Example", "model": "Lamp" })).await.unwrap();
    assert_eq!(site.asked(), n, "that is no model");
}

#[test]
fn a_model_is_a_whole_word() {
    for (text, model, yes) in [("Control4 EA-1 v2", "EA1", true), ("EA1 controller", "C4-EA1", false), ("EA-10", "EA-1", false), ("The area 1 light", "EA-1", false), ("KD120 dimmer", "C4-KD120", true), ("Sony KD-55X85K IP", "KD55X85K", true), ("", "EA-1", false)] {
        assert_eq!(fits(text, model), yes, "{text} / {model}");
    }
}

#[tokio::test]
async fn an_article_is_read_like_a_guide() {
    let (site, page) = inside().await;
    let (_tmp, ctx) = context();
    // From its address alone: its number is found by its name.
    let want = json!({ "link": "https://tech.control4.com/s/article/Example-Lamp-EX-5?language=en_US" });
    let v = ask(&ctx, &page, "open", want.clone()).await.unwrap();
    assert_eq!((v["title"].as_str(), v["kind"].as_str(), v["format"].as_str(), v["pictures_left"].as_u64()), (Some("Example Lamp EX-5 & EX-7 driver"), Some("Driver documentation"), Some("html"), Some(1)));
    let id = v["id"].clone();
    let t = ask(&ctx, &page, "read", json!({ "id": id })).await.unwrap()["text"].as_str().unwrap().to_string();
    assert!(t.contains("Driver Version\t12 <b") && t.contains("Setup Notes") && t.contains("Press ID four times."), "{t}");
    for gone in ["bad()", "Language", "005000", "Hidden"] {
        assert!(!t.contains(gone), "{gone} in {t}");
    }
    // Its pictures come with the session.
    assert_eq!(ask(&ctx, &page, "pictures", json!({ "id": id })).await.unwrap()["left"], 0);
    assert!(std::fs::read_to_string(v["path"].as_str().unwrap()).unwrap().contains("data:image/png;base64,"));
    // A patch has no name in its address.
    let v = ask(&ctx, &page, "open", json!({ "id": "link/tech.control4.com/s/detail/a0B000000000001AAA" })).await.unwrap();
    assert_eq!(v["title"], "Lamp patch");
    assert_eq!(ask(&ctx, &page, "read", json!({ "id": v["id"] })).await.unwrap()["text"], "Lamp patch\nPatch Release Date\t2026-02-01\nInstallation Steps\nOne\nTwo");
    // What was opened is here without a sign-in. What was not says what to do.
    page.sign_out().await;
    let n = site.asked();
    assert_eq!(ask(&ctx, &page, "open", want).await.unwrap()["id"], id);
    let e = ask(&ctx, &page, "open", json!({ "id": "link/tech.control4.com/s/article/Reset-the-EX-5" })).await.unwrap_err();
    assert_eq!((e.code.as_str(), site.asked()), ("sign_in", n));
    let v = ask(&ctx, &page, "support_search", json!({ "text": "lamp" })).await.unwrap();
    assert_eq!((v["signed_in"].as_bool(), v["guides"].as_array().unwrap().len()), (Some(false), 0));
}

#[tokio::test]
async fn an_answer_nobody_knows_is_said_and_not_guessed() {
    let (site, page) = inside().await;
    let (_tmp, ctx) = context();
    site.mood.lock().unwrap().odd = vec!["searchResultsKeyword"];
    let v = ask(&ctx, &page, "support_search", json!({ "text": "lamp" })).await.unwrap();
    // What did answer is there all the same.
    assert_eq!((v["missing"].clone(), ids(&v).len()), (json!(["Support articles"]), 3));
    assert!(v["problem"].as_str().unwrap().contains("in a way this program does not know (support articles)"), "{v}");
    ask(&ctx, &page, "support_search", json!({ "text": "other" })).await.unwrap();
    assert_eq!(site.count("searchResultsKeyword"), 1, "it is not asked again with every word");
    // The class with its older name.
    let (site, page) = inside().await;
    site.mood.lock().unwrap().odd = vec!["ApexActionController"];
    assert_eq!(page.search("lamp").await.unwrap().hits.len(), 5);
    page.search("other").await.unwrap();
    assert_eq!((site.count("ApexActionController"), site.count("apex%3A%2F%2FKnowledgeSearchController")), (1, 2));
    // A record without anything to read.
    assert_eq!(page.article("link/tech.control4.com/s/detail/a0B000000000009AAA").await.unwrap_err(), Trouble::Unknown("an article"));

    for (answer, part, n) in [(json!([]), Part::Drivers, Some(0)), (json!({ "returnValue": [] }), Part::Drivers, Some(0)), (json!(null), Part::Drivers, None), (json!("x"), Part::Drivers, None), (json!({ "count": 0 }), Part::Drivers, None), (json!([{ "a": 1 }]), Part::Drivers, None), (json!(["x"]), Part::Drivers, None)] {
        assert_eq!(hits(&answer, part).map(|h| h.len()), n, "{answer}");
    }
}

#[tokio::test]
async fn a_session_that_ran_out_and_a_site_that_was_renewed() {
    let (site, page) = inside().await;
    site.mood.lock().unwrap().version = 7;
    assert_eq!(page.search("lamp").await.unwrap().hits.len(), 5, "the first page is read again");
    site.mood.lock().unwrap().over = true;
    assert_eq!(page.search("other").await.unwrap_err(), Trouble::SignedOut);
    let v = page.status();
    assert!(v["signed_in"] == false && v["why"].as_str().unwrap().contains("run out"), "{v}");
    // The token in a cookie, the newer way.
    let (site, page) = new();
    site.mood.lock().unwrap().token_in_cookie = true;
    page.sign_in(USER, PASSWORD).await.unwrap();
    assert_eq!(page.search("lamp").await.unwrap().hits.len(), 5);
    // The internet is gone: nobody is signed out for that.
    site.mood.lock().unwrap().offline = true;
    assert_eq!(page.search("another").await.unwrap_err(), Trouble::Offline);
    assert!(page.signed_in());
    // The quiet kind, a warning in the log. An answer nobody knows is a fault.
    assert!(c4_ctx::AreaError::from(Trouble::Offline).only_reach() && !c4_ctx::AreaError::from(Trouble::Unknown("a new page")).only_reach());
}

#[test]
fn only_control4_and_only_this_page() {
    for (h, yes) in [(HOST, true), ("dealer-api.control4.com", true), ("control4.my.site.com", true), ("control4.com.example.net", false), ("notcontrol4.com", false), ("www.snapav.com", false), ("other.my.site.com", false)] {
        assert_eq!(ours(h), yes, "{h}");
    }
    let id = links::id_of("https://tech.control4.com/s/article/Example").unwrap();
    assert!(is_page(&id) && !is_page("link/tech.control4.com/s/global-search/x") && !readable("https://tech.control4.com/s/article/Example"), "nobody is signed in");
}

/// Writes down everything that is logged.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<String>>);
impl tracing::field::Visit for Log {
    fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) {
        self.0.lock().unwrap().push_str(&format!("{f}={v:?}\n"));
    }
}
impl tracing::Subscriber for Log {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool { true }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id { tracing::span::Id::from_u64(1) }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, e: &tracing::Event<'_>) { e.record(&mut self.clone()) }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}
#[test]
fn nothing_secret_is_in_the_log() {
    let log = Log::default();
    // With only one listener alive, a line that another test meets first is switched off for all (tracing asks that thread alone).
    let _second = tracing::Dispatch::new(Log::default());
    tracing::subscriber::with_default(log.clone(), || {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let (site, page) = inside().await;
            page.search("lamp words").await.unwrap();
            site.mood.lock().unwrap().odd = vec!["Record"];
            assert!(page.article("link/tech.control4.com/s/detail/a0B000000000001AAA").await.is_err());
            page.sign_out().await;
        })
    });
    let t = log.0.lock().unwrap().clone();
    assert!(t.contains("dealer-api.control4.com/api/authentication/login: 200"), "{t}");
    for secret in ["Made-up", "made-up", USER, SESSION, "SAML", "lamp", "?"] {
        assert!(!t.replace("/saml/SingleSignOnService", "").contains(secret), "{secret} in {t}");
    }
}
