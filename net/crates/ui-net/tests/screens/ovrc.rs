//! The tab OvrC, and what the Network page has of it, on made-up answers (`common/ovrc.rs`). Nobody is asked, and nobody signs in.
#[path = "ovrc_updates.rs"]
mod updates;
#[path = "ovrc_network.rs"]
mod network;
#[path = "ovrc_gear.rs"]
mod gear;
#[path = "ovrc_power.rs"]
mod power;
#[path = "ovrc_wifi.rs"]
mod wifi;
#[path = "ovrc_control.rs"]
mod control;
#[path = "ovrc_cameras.rs"]
mod cameras;
#[path = "ovrc_entertainment.rs"]
mod entertainment;
#[path = "ovrc_client.rs"]
mod client;
#[path = "ovrc_own.rs"]
mod own;

use crate::Look;
use crate::house::ovrc::{CODE, DEALER, EMAIL, PASSWORD, YES, account, id, question, status_of, wants};
use crate::house::{self, Start};
use area::record::Recording;
use area::{AreaError, Msg, Value, json};
use egui::Key;

const OUT: Start = Start { scanned: true, project: false, other: false, ovrc: false, believes: false, newjob: false, takeover: false };
const IN: Start = Start { scanned: true, project: true, other: false, ovrc: true, believes: false, newjob: false, takeover: false };
/// Signed in, and no project is open.
const FREE: Start = Start { scanned: true, project: false, other: false, ovrc: true, believes: false, newjob: false, takeover: false };

fn with(start: Start, f: impl FnOnce(Recording) -> Recording) -> Look { let mut l = Look::with(start, f); l.see("Front Gate"); l.tab("ovrc"); l }
fn open(start: Start) -> Look { with(start, |r| r) }
/// The part Control of the location: its controllers.
fn control(l: &mut Look) { l.see("Rack Switch"); l.page("Control") }
fn calls(l: &mut Look, op: &str) -> Vec<Value> { l.t.calls("ovrc", op) }
/// What was sent for real: a yes to a question, and a registration.
fn sent(l: &mut Look) -> Vec<(String, Value)> { ["answer", "register", "register_again"].iter().flat_map(|op| calls(l, op).into_iter().map(|a| (op.to_string(), a)).collect::<Vec<_>>()).filter(|(_, a)| a["yes"] != false).collect() }
/// The engine asks before a restart, and this comes of the yes.
fn after_the_yes(says: &'static str, r: Recording, f: impl Fn() -> area::AreaResult + Send + Sync + 'static) -> Recording {
    let asks = move |op: &'static str| move |a: &Value| Err(AreaError::new(409, "needs_yes", "?").with_detail(question("q1", op, a, if a["outlet"] == 1 { "Modem" } else { "Rack Switch" }, says, false)));
    r.on("ovrc", "restart", asks("restart")).on("ovrc", "outlet_set", asks("outlet_set")).on("ovrc", "outlet_network", asks("outlet_network")).on("ovrc", "answer", move |a| if a["yes"] == true { f() } else { Ok(json!({ "sent": false })) })
}
fn fails(op: &'static str, status: u16, code: &'static str, text: &'static str) -> impl FnOnce(Recording) -> Recording { move |r| r.on("ovrc", op, move |_| Err(AreaError::new(status, code, text))) }
/// Nothing is cut off, and nothing hangs out of the window.
fn fits(l: &Look, at: &str) {
    let w = l.t.h.ctx.content_rect();
    let bad: Vec<String> = l.things().iter().filter(|t| t.rect.right() > w.right() + 0.5 && t.rect.is_positive()).map(|t| t.name.clone()).chain(l.painted().iter().filter(|p| p.short && p.rect.left() > 330.0).map(|p| p.text.clone())).collect();
    assert!(bad.is_empty(), "{at}: {bad:?}");
}
fn state(is: &str) -> Value { json!({ "is": is, "says": "", "from": "OvrC", "at": house::now() }) }
/// A controller and what the engine says about registering it.
fn check(can: bool, why: &str, more: Value) -> Value {
    let mut c = json!({ "id": id(0x101), "name": "Main Controller", "model": "EA-1", "address": "192.0.2.1", "version": "3.4.3", "role": "primary", "online": state("yes"), "director": state("yes"), "project": state("yes"), "registered": state("no"), "this_one": true });
    for (k, v) in more.as_object().unwrap() { c[k.as_str()] = v.clone() }
    json!({ "can": can, "why_not": why, "warnings": [], "controller": c, "yes": if can { json!(YES) } else { Value::Null } })
}
fn window(can: bool, why: &'static str, more: Value) -> Look {
    let mut l = with(IN, |r| r.on("ovrc", "register_check", move |_| Ok(check(can, why, more.clone()))));
    control(&mut l);
    l.press("Register this controller...");
    l.see("Director");
    l
}

#[test]
fn from_the_sign_in_to_a_device() {
    let mut l = open(OUT);
    l.see("Sign in to OvrC");
    assert!(calls(&mut l, "customers").is_empty(), "nothing is asked before somebody is signed in");
    l.write("Email", EMAIL);
    l.write("Password", "wrong-word");
    l.key(Key::Enter);
    l.see("OvrC did not accept this email and password. OvrC says: \"Wrong email or password.\"");
    // The password went out of its field with the try. The email stays.
    assert_eq!((l.find("Password")[0].value.as_str(), l.find("Email")[0].value.as_str()), ("", EMAIL));
    assert_eq!(calls(&mut l, "sign_in").len(), 1, "a wrong password is never tried twice");
    l.write("Password", PASSWORD);
    l.press("Sign in");
    l.see("OvrC sent a code to the phone that ends in 12.");
    assert!(l.find("Password").is_empty(), "only the code is asked for");
    assert_eq!(calls(&mut l, "sign_in").last().unwrap(), &json!({ "email": EMAIL, "password": PASSWORD, "keep": true }), "he stays signed in unless he says no");
    l.press("Send a new code");
    l.see("A new code is on its way");
    l.write("Code", "1");
    l.press("Sign in");
    l.see("This is not the right code.");
    l.write("Code", CODE);
    l.key(Key::Enter);
    l.see("Sign out");
    l.see("Choose a customer at the left.");
    // By customer, by street, by location. Without a request for each letter.
    let asked = calls(&mut l, "customers").len();
    for (find, sees, not) in [("maple", "Maple Lane", "Lake House"), ("shore 14", "Boat House", "Maple Lane"), ("lake main", "Main House", "Boat House")] { l.write("Customer, location or street", find); l.see(sees); l.not(not) }
    l.write("Customer, location or street", "nobody");
    l.see("Nothing matches \"nobody\"");
    assert_eq!(calls(&mut l, "customers").len(), asked);
    l.write("Customer, location or street", "main");
    l.press("Main House");
    l.see("Lake House, Main House");
    l.see("Rack Switch");
    l.pick("Rack Switch");
    for t in ["Araknis AN-210", "D4:6A:91:20:00:02", "SAMPLE-0001", "First seen"] { l.see(t) }
    assert_eq!(calls(&mut l, "device").last().unwrap(), &json!({ "id": id(0x103) }));
    assert!(sent(&mut l).is_empty());
    // No secret in the log of the program.
    // When one is, the lines that have it are said: "it is in the log" alone does not tell where it came from.
    let log = area::log::log().find(&Default::default(), 5000);
    for word in [PASSWORD, "wrong-word", CODE] { let with: Vec<String> = log.iter().map(|e| format!("{e:?}")).filter(|e| e.contains(word)).collect(); assert!(with.is_empty(), "\"{word}\" is in the log: {with:#?}") }
}

#[test]
fn staying_signed_in_is_a_choice() {
    let mut l = open(OUT);
    l.see("Your sign-in is kept in the password store of this computer.");
    l.press("Keep me signed in on this computer");
    l.see("You sign in again when the program was closed.");
    l.write("Email", EMAIL);
    l.write("Password", PASSWORD);
    l.press("Sign in");
    l.see("Send a new code");
    assert_eq!(calls(&mut l, "sign_in")[0]["keep"], false);
    // It is remembered: the switch is off the next time.
    l.press("Use another account");
    l.see("You sign in again when the program was closed.");
    assert_eq!((l.find("Email")[0].value.as_str(), l.find("Password")[0].value.as_str()), ("", ""));
    l.press("Back");
    l.see("Send a new code");
    assert!(calls(&mut l, "sign_out").is_empty(), "another account does not forget this one");
    // Without a password store there is nothing to choose.
    let mut l = with(OUT, |r| r.on("ovrc", "status", |_| Ok(status_of(false, json!({ "store": false })))));
    l.see("This computer has no password store the program can use");
    assert!(l.find("Keep me signed in on this computer").is_empty());
}
/// What stands there for everything OvrC can want from a person.
#[test]
fn every_step_has_its_card() {
    let at = |step: &'static str, why: &'static str| with(OUT, move |r| r.on("ovrc", "status", move |_| Ok(status_of(false, json!({ "user": EMAIL, "step": step, "why": why })))));
    let mut l = at("password", "OvrC did not accept the kept password any more. Type it again.");
    l.see("OvrC did not accept the kept password any more. Type it again.");
    assert_eq!((l.find("Email")[0].value.as_str(), l.find("Password")[0].value.as_str()), (EMAIL, ""));
    // The quiet sign-in stopped at a code: none was sent, and the password is not asked for.
    let mut l = at("code", "OvrC wants a code to go on.");
    l.see("OvrC wants a code to go on.");
    assert!(l.find("Password").is_empty() && calls(&mut l, "sign_in_code").is_empty());
    l.press("Send me the code");
    assert_eq!(calls(&mut l, "sign_in_code"), [json!({ "again": true })]);
    for (step, why) in [("terms", "OvrC has new terms."), ("other", "OvrC wants something more that this program does not know.")] {
        let mut l = at(step, why);
        l.see(why);
        l.press("Open OvrC");
        assert_eq!(l.opened, ["https://app.ovrc.com/"]);
        l.press("Sign in again");
        assert_eq!(calls(&mut l, "sign_in"), [json!({ "again": true })]);
        assert!(l.find("Password").is_empty());
    }
    let mut l = at("again", "OvrC did not answer when the program signed in again.");
    l.see("OvrC did not answer when the program signed in again.");
    assert!(l.find("Open OvrC").is_empty());
    l.settle();
    assert!(calls(&mut l, "sign_in").is_empty(), "never by itself");
    l.press("Sign in again");
    assert_eq!(calls(&mut l, "sign_in").len(), 1);
}

/// OvrC's own page is offered only when OvrC lets nothing but a browser in, and as a page to work with. Nobody is
/// told to open the tools of the browser.
#[test]
fn when_ovrc_lets_only_a_browser_in() {
    const LINK: &str = "Open OvrC in the browser";
    let tried = |r: Box<dyn FnOnce(Recording) -> Recording>, says: &str, link: bool| {
        let mut l = with(OUT, r);
        assert!(l.find(LINK).is_empty());
        l.write("Email", EMAIL);
        l.write("Password", PASSWORD);
        l.press("Sign in");
        l.see(says);
        assert_eq!(l.find(LINK).len(), link as usize, "{says}");
        for word in ["F12", "cURL", "Paste", "Trouble signing in"] { assert!(!l.has(word), "{word}") }
        l
    };
    let mut l = tried(Box::new(fails("sign_in", 502, "browser_wanted", "OvrC only lets a web browser sign in right now, not this program.")), "OvrC only lets a web browser sign in right now", true);
    l.press(LINK);
    assert_eq!(l.opened, ["https://app.ovrc.com/"]);
    tried(Box::new(fails("sign_in", 502, "key_not_found", "OvrC's web page looks different now.")), "OvrC's web page looks different now.", true);
    tried(Box::new(fails("sign_in", 502, "cannot_reach", "The program cannot reach OvrC from this computer right now.")), "cannot reach OvrC", false);
    tried(Box::new(fails("sign_in", 504, "no_answer", "No answer from OvrC. Check the internet.")), "No answer from OvrC.", false);
    tried(Box::new(|r| r), "OvrC sent a code", false);
    // The same when the program met it while it signed in again.
    for (only, n) in [(true, 1), (false, 0)] {
        let mut l = with(OUT, move |r| r.on("ovrc", "status", move |_| Ok(status_of(false, json!({ "user": EMAIL, "step": "again", "why": "It did not work.", "browser_only": only })))));
        l.see("It did not work.");
        assert_eq!(l.find(LINK).len(), n);
    }
}

#[test]
fn its_house_opens_by_itself() {
    let mut l = open(IN);
    l.see("Lake House, Main House");
    l.see("Rack Switch");
    // Somebody chooses another one: that stays, until "This house".
    l.press("Maple Lane");
    l.see("Hall Access Point");
    l.page("Control");
    l.see("Registered to Sample Family");
    l.see("Only the main controller of a house is registered, and this is not it.");
    l.page("Devices");
    l.settle();
    assert!(l.has("Hall Access Point"));
    l.press("This house");
    l.see("Rack Switch");
}
#[test]
fn a_house_that_must_be_found() {
    let mut l = with(IN, |r| {
        let n = std::sync::atomic::AtomicUsize::new(0);
        r.on("ovrc", "this_house", move |a| { let looked = if a["look"] == true { 2 * (1 + n.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) } else { 0 }; Ok(json!({ "project": true, "found": if looked >= 4 { json!({ "customer": id(1), "location": id(0x12), "device": id(0x121) }) } else { Value::Null }, "several": [], "looked": looked, "of": 5 })) })
    });
    l.see("Choose a customer at the left.");
    assert_eq!(calls(&mut l, "this_house"), [json!({})], "all the houses are only gone through when somebody wants it");
    l.press("Find this house");
    l.see("Lake House, Boat House");
    assert_eq!(calls(&mut l, "this_house").len(), 3);
    let mut l = with(IN, |r| r.on("ovrc", "this_house", |_| Ok(json!({ "project": true, "found": null, "several": [{ "location": id(0x11) }, { "location": id(0x12) }], "looked": 5, "of": 5 }))));
    l.see("OvrC has this controller in more than one location.");
    l.press("Lake House, Boat House");
    l.see("Boat Switch");
    // Without a project there is no "this house".
    let mut l = open(FREE);
    l.see("Maple Lane");
    assert!(l.find("Find this house").is_empty() && l.find("This house").is_empty() && calls(&mut l, "this_house").is_empty());
}

#[test]
fn every_state_in_the_table() {
    let mut l = Look::sized(IN, 1700.0, 900.0, |r| r);
    l.tab("ovrc");
    l.see("Rack Switch");
    assert_eq!(l.rows().len(), 7);
    for (chip, row) in [("No answer", vec!["Gym Amplifier"]), ("Limited", vec!["Porch Access Point", "Dock Camera"]), ("Switch", vec!["Rack Switch"])] { l.press(chip); assert_eq!(l.rows(), row, "{chip}"); l.press(chip) }
    l.head("Name");
    assert_eq!(l.rows()[0], "Dock Camera");
    l.press("Also seen on the network (3)");
    assert_eq!(l.rows().len(), 10);
    l.see("Only seen");
    l.press("Hide what was only seen on the network");
    // Why it cannot be restarted from here, and what helps.
    l.pick("Gym Amplifier");
    l.see("It does not answer, so OvrC cannot restart it. Try its outlet.");
    assert!(l.find("Restart...")[0].off);
    l.pick("Dock Camera");
    l.see("It has no line to OvrC, so it cannot be restarted from here.");
    l.press("Notifications");
    l.see("1 device is down now. OvrC keeps about 14 days.");
    assert_eq!(l.rows(), ["Gym Amplifier", "Porch Access Point", "Rack Switch"], "down now first, then what came back last");
    l.see("Still down");
    l.pick("Rack Switch");
    l.see("Araknis AN-210");
}

#[test]
fn a_restart_asks_first() {
    let mut l = open(IN);
    l.pick("Rack Switch");
    l.until("it can be restarted", |l| l.find("Restart...").first().is_some_and(|b| !b.off));
    l.press("Restart...");
    l.see("Restart the device \"Rack Switch\" at Lake House, Main House?");
    l.see("OvrC calls this a reset. It is only a restart: nothing on the device is erased.");
    assert_eq!(calls(&mut l, "restart"), [json!({ "device": id(0x103) })], "only the question");
    l.press("Cancel");
    assert!(sent(&mut l).is_empty());
    l.press("Restart...");
    l.press("Restart");
    l.see("Rack Switch is restarting");
    l.see("Restarting. This can take some minutes.");
    // The first question ended with the no: nobody finds it open later.
    assert_eq!(calls(&mut l, "answer"), [json!({ "ask": "q1", "yes": false }), json!({ "ask": "q2", "yes": true })]);
    assert!(!l.has("An AI asks"));
    assert!(l.find("Restart...").is_empty(), "not a second time while it restarts");
}
#[test]
fn a_change_that_is_refused() {
    let mut l = with(IN, |r| after_the_yes("Restart it? It is the hub of this house.", r, || Err(AreaError::new(502, "device_silent", "OvrC cannot talk to this device right now."))));
    l.pick("Rack Switch");
    l.until("it can be restarted", |l| l.find("Restart...").first().is_some_and(|b| !b.off));
    l.press("Restart...");
    l.see("It is the hub of this house.");
    l.press("Restart");
    l.see("OvrC cannot talk to this device right now.");
    assert_eq!(sent(&mut l).len(), 1, "the program never repeats a change");
    assert!(!l.has("Restarting."));
}

#[test]
fn an_outlet_is_switched_with_its_question() {
    let mut l = open(IN);
    l.pick("Rack WattBox");
    l.press("Power of Modem");
    l.see("Switch off outlet 1, \"Modem\", at Lake House, Main House?");
    l.see("After that nobody can switch it on again from here.");
    // It feeds the network: the button waits for its name.
    assert!(l.find("Switch off")[0].off);
    l.write("Its name", "mode");
    assert!(l.find("Switch off")[0].off);
    l.press("Cancel");
    assert!(sent(&mut l).is_empty());
    l.press("Power of Rack TV");
    l.press("Switch on");
    l.see("Rack TV is on");
    assert_eq!(calls(&mut l, "outlet_set").last().unwrap(), &json!({ "device": id(0x104), "outlet": 2, "do": "on" }));
    assert_eq!(sent(&mut l), [("answer".into(), json!({ "ask": "q2", "yes": true }))]);
    // Without a name nobody knows what hangs on it. One may only be restarted, one has tripped.
    for t in ["This outlet has no name", "This outlet can only be restarted.", "Tripped", "It has tripped.", "84 W"] { l.see(t) }
    assert!(l.find("Restart Outlet 3...")[0].off && l.find("Power of Rack Switch")[0].off && !l.find("Restart Rack Switch...")[0].off && l.find("Restart Subwoofer...")[0].off);
    l.press("Restart Modem...");
    l.see("Restart outlet 1, \"Modem\"");
    l.write("Its name", " modem");
    l.press("Restart");
    l.see("Modem was restarted");
    assert_eq!(sent(&mut l).last().unwrap().1, json!({ "ask": "q3", "yes": true, "typed": "modem" }));
}
/// The program says what it waits for while it signs in again.
#[test]
fn signing_in_again_has_a_word() {
    let on = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let is = on.clone();
    let mut l = with(IN, move |r| r.on("ovrc", "status", move |_| Ok(status_of(true, json!({ "signing": is.load(std::sync::atomic::Ordering::Relaxed) })))));
    l.see("Signing in again...");
    on.store(false, std::sync::atomic::Ordering::Relaxed);
    l.until("it is done", |l| !l.has("Signing in again..."));
    assert!(l.has("Lake House, Main House") && l.find("Password").is_empty());
}
/// An AI asked for it: it stands on the page, opens nothing by itself, and only a click is an answer.
#[test]
fn what_an_ai_asks_is_answered_here() {
    let asks = |name: &'static str, a: Value, typed: bool| move |r: Recording| {
        let open = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let is = open.clone();
        r.on("ovrc", "status", move |_| Ok(status_of(true, json!({ "questions": if is.load(std::sync::atomic::Ordering::Relaxed) { json!([question("ai1", if a["do"].is_null() { "restart" } else { "outlet_set" }, &a, name, &format!("Really restart {name}?"), typed)]) } else { json!([]) } }))))
            .on("ovrc", "answer", move |_| { open.store(false, std::sync::atomic::Ordering::Relaxed); Ok(json!({ "sent": true, "done": true })) })
    };
    let mut l = with(IN, asks("Rack Switch", json!({ "device": id(0x103) }), false));
    l.see("An AI asks: Really restart Rack Switch?");
    l.settle();
    assert!(l.find("Restart").is_empty() && calls(&mut l, "answer").is_empty(), "no dialog, and nothing sent");
    l.press("Answer...");
    l.see("Restart Rack Switch?");
    assert!(calls(&mut l, "answer").is_empty());
    l.press("Restart");
    l.see("Rack Switch is restarting");
    assert_eq!(calls(&mut l, "answer"), [json!({ "ask": "ai1", "yes": true })]);
    assert!(calls(&mut l, "restart").is_empty() && !l.has("An AI asks"));
    // A no, without opening it.
    let mut l = with(IN, asks("Rack Switch", json!({ "device": id(0x103) }), false));
    l.press("No");
    l.not("An AI asks");
    assert_eq!(calls(&mut l, "answer"), [json!({ "ask": "ai1", "yes": false })]);
    // The name is typed by the person, never filled in.
    let mut l = with(IN, asks("Modem", json!({ "device": id(0x104), "outlet": 1, "do": "off" }), true));
    l.press("Answer...");
    assert!(l.find("Switch off")[0].off && l.find("Its name")[0].value.is_empty());
    l.write("Its name", "Modem");
    l.press("Switch off");
    l.see("Modem is off");
    assert_eq!(calls(&mut l, "answer"), [json!({ "ask": "ai1", "yes": true, "typed": "Modem" })]);
}
/// It was open too long: the question comes again, and nothing was sent.
#[test]
fn a_question_that_was_open_too_long() {
    let mut l = with(IN, |r| after_the_yes("Restart it?", r, || Err(AreaError::new(409, "needs_yes", "?").with_detail(question("q2", "restart", &json!({ "device": id(0x103) }), "Rack Switch", "Restart it?", false)))));
    l.pick("Rack Switch");
    l.until("it can be restarted", |l| l.find("Restart...").first().is_some_and(|b| !b.off));
    l.press("Restart...");
    l.press("Restart");
    l.see("Restart it?");
    assert!(!l.has("Restarting."));
}
#[test]
fn an_outlet_that_is_not_confirmed() {
    let mut l = with(IN, |r| after_the_yes("Really?", r, || Ok(json!({ "sent": true, "done": false, "on": null }))));
    l.pick("Rack WattBox");
    l.press("Power of Modem");
    l.press("Switch off");
    l.see("the WattBox does not say yet that Modem is off");
    assert!(!l.words().iter().any(|w| w == "Modem is off"), "only what was read back is told as done");
}
#[test]
fn a_wattbox_that_the_program_does_not_understand() {
    let mut l = with(IN, |r| r.on("ovrc", "outlets", |_| Ok(json!({ "known": false, "outlets": [], "says": null }))));
    l.pick("Rack WattBox");
    l.see("OvrC's answer for this WattBox is new to the program.");
    l.press("Power outlets in Tools");
    l.see("Address of the WattBox");
}

// ---------------------------------------------------------------- registering

/// The window with the accounts in it: the dealer code was typed.
fn accounts(l: &mut Look) {
    control(l);
    l.press("Register this controller...");
    l.see("Your dealer code");
    l.write("Dealer code", DEALER);
    l.press("Save");
    l.see("OvrC has this one for the house");
}
const FIRST: &str = "Lake House (...0001)";
/// Up to the last question.
fn up_to_the_question(l: &mut Look) {
    accounts(l);
    l.press(FIRST);
    l.until("the account fits", |l| l.find("Register").first().is_some_and(|b| !b.off));
    l.press("Register");
    l.see("Register now?");
}
#[test]
fn registering_a_controller() {
    let mut l = open(IN);
    control(&mut l);
    l.see("Connected now");
    l.press("Register this controller...");
    l.see("so please type it once.");
    l.not("Make a new account instead...");
    assert_eq!(calls(&mut l, "register_check"), [json!({ "device": id(0x101), "location": id(0x11) })]);
    l.write("Dealer code", "WRONG");
    l.press("Save");
    l.see("OvrC does not know this dealer code.");
    l.write("Dealer code", DEALER);
    l.key(Key::Enter);
    for t in ["Your project is not cleared.", "This program sends only the registration, never that.", "Was it the wrong account?", "This has worked once, on an EA-1.", "The owner gets no email."] { l.see(t) }
    // Nobody picks but the person, and never one that has a controller.
    assert!(l.find("Register")[0].off && l.has("Pick the Control4 account first."));
    assert!(l.find("Lake House (...0002)")[0].off && l.find("Maple Lane").iter().any(|t| t.off));
    l.write("Search by name", "holding");
    l.not(FIRST);
    assert!(l.find("Register")[0].off, "one that is left alone is not picked either");
    l.write("Search by name", "nobody");
    l.see("No Control4 account with these words.");
    l.see("A new one is made while a controller is registered");
    l.write("Search by name", "");
    l.press(FIRST);
    l.until("the account fits", |l| !l.find("Register")[0].off);
    l.press("Cancel");
    l.not("Your project is not cleared.");
    assert!(calls(&mut l, "register").is_empty());
    // The dealer code is known now. A no to the last question leads back to the window.
    l.press("Register this controller...");
    l.press(FIRST);
    l.until("the account fits", |l| !l.find("Register")[0].off);
    l.press("Register");
    l.see("Register the EA-1 of Lake House, Main House to the Control4 account \"Lake House\"?");
    l.press("Cancel");
    l.see("Your project is not cleared.");
    assert!(calls(&mut l, "register").is_empty(), "nothing is sent before the yes");
    l.press("Register");
    l.see("Register now?");
    l.press("Register");
    l.see("Registered. The program did not touch the project.");
    assert_eq!(calls(&mut l, "register"), [json!({ "device": id(0x101), "location": id(0x11), "account": account(1), "yes": YES })], "once");
    assert_eq!(calls(&mut l, "register_state")[0], json!({ "device": id(0x101), "location": id(0x11) }));
    l.press_nth("Close", 1);
    l.see("Registered to Sample Family");
    assert!(l.find("Register this controller...").is_empty());
    assert!(!format!("{:?}", area::log::log().find(&Default::default(), 5000)).contains(DEALER));
}
#[test]
fn changing_the_dealer_code() {
    let mut l = open(IN);
    accounts(&mut l);
    l.press("Change dealer code...");
    l.see("Your dealer code");
    l.press("Back");
    l.see("OvrC has this one for the house");
}
/// OvrC says "already registered", and the account has no controller: only then, and with the name typed.
#[test]
fn registering_again() {
    let already = |again: bool| move |r: Recording| r.on("ovrc", "register", move |_| Err(AreaError::new(409, "already_registered", "The controller believes it is registered already.").with_detail(json!({ "again": again }))));
    let mut l = with(IN, already(false));
    up_to_the_question(&mut l);
    l.press("Register");
    l.see("The controller believes it is registered already.");
    assert!(l.find("Register again...").is_empty());
    let mut l = with(IN, already(true));
    up_to_the_question(&mut l);
    l.press("Register");
    l.press("Register again...");
    for t in ["This first unregisters the controller and at once registers it again.", "Remote access ends with the first step", "Your project is not cleared.", "5 min ago, complete"] { l.see(t) }
    assert_eq!(calls(&mut l, "register_again_check"), [json!({ "device": id(0x101), "location": id(0x11), "account": account(1) })]);
    assert!(l.find("Register again")[0].off);
    l.write("Its name", "Boat Controller");
    assert!(l.find("Register again")[0].off);
    l.write("Its name", "main controller");
    assert!(calls(&mut l, "register_again").is_empty());
    l.press("Register again");
    l.see("Registered. The program did not touch the project.");
    assert_eq!(calls(&mut l, "register_again"), [json!({ "device": id(0x101), "location": id(0x11), "account": account(1), "yes": YES, "typed": "main controller" })]);
    assert_eq!(calls(&mut l, "register").len(), 1);
}
#[test]
fn registering_again_needs_a_backup() {
    let saved = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (a, b) = (saved.clone(), saved.clone());
    let mut l = with(IN, move |r| r.on("ovrc", "register", |_| Err(AreaError::new(409, "already_registered", "It believes so.").with_detail(json!({ "again": true }))))
        .on("tools", "backup_start", |_| Ok(json!({ "started": true })))
        .on("tools", "backup_status", move |_| { a.store(true, std::sync::atomic::Ordering::Relaxed); Ok(json!({ "state": "done", "complete": true })) })
        .on("ovrc", "register_again_check", move |_| { let ok = b.load(std::sync::atomic::Ordering::Relaxed); Ok(json!({ "can": ok, "why_not": if ok { Value::Null } else { json!("Make a backup first.") }, "controller": check(true, "", json!({}))["controller"], "backup": if ok { json!({ "name": "Lake House", "made": house::now() }) } else { Value::Null }, "type": "Main Controller", "yes": if ok { json!(YES) } else { Value::Null } })) })
        .on("ovrc", "register_again", |_| Err(AreaError::new(502, "unregistered_only", "The controller is unregistered now, and registering it again did not work."))));
    up_to_the_question(&mut l);
    l.press("Register");
    l.press("Register again...");
    l.see("It needs a complete backup of this controller from the last hour.");
    assert!(l.find("Register again")[0].off && l.find("Its name").is_empty());
    l.press("Back up first");
    l.see("The backup is done.");
    l.write("Its name", "Main Controller");
    l.press("Register again");
    // The first half worked and the second did not: the plain way goes on, when a person presses it.
    l.see("registering it again did not work.");
    assert!(l.find("Register again...").len() <= 1 && calls(&mut l, "register").len() == 1);
    l.press("Look again");
    l.see("Control4 account");
    assert_eq!(calls(&mut l, "register_again").len(), 1);
}
#[test]
fn what_the_card_of_a_controller_says() {
    let mut l = with(IN, |r| r.on("ovrc", "status", |_| Ok(status_of(true, json!({ "unfinished": { "device": id(0x101), "location": id(0x11) } }))))
        .on("ovrc", "controllers", |_| Ok(json!({ "controllers": [check(true, "", json!({ "believes": state("yes"), "disagree": "The controller believes it is registered, but its Control4 account has no controller. Remote access does not work like this." }))["controller"]] }))));
    control(&mut l);
    l.see("The controller believes it is registered, but its Control4 account has no controller.");
    l.see("Registering was not finished. Remote access may be off.");
    assert_eq!(l.find("Register this controller...").len(), 1);
}
#[test]
fn a_backup_before_it() {
    let mut l = with(IN, |r| r.on("tools", "backup_start", |_| Ok(json!({ "started": true }))).on("tools", "backup_status", |_| Ok(json!({ "state": "failed", "error": "The disk is full." }))));
    accounts(&mut l);
    l.press("Back up first");
    l.see("The backup did not work: The disk is full.");
    assert!(calls(&mut l, "register").is_empty());
}
#[test]
fn what_cannot_be_registered() {
    // Director off: no button for it, and the way on.
    let mut l = window(false, "Director is off.", json!({ "director": state("no"), "project": state("unknown") }));
    for t in ["Director is not running on this controller", "That proves nothing", "Do not use \"Set Up and Register\"", "Not known"] { l.see(t) }
    assert!(l.find("Register").is_empty());
    let n = calls(&mut l, "register_check").len();
    l.press("Look again");
    assert_eq!(calls(&mut l, "register_check").len(), n + 1);
    l.press("Open System Diagnostics");
    assert!(l.sent().join("\n").contains("tools.system"));
    // Not known is as good as off.
    let mut l = window(false, "Not known.", json!({ "director": state("unknown") }));
    l.see("OvrC does not say whether Director is running");
    assert!(l.find("Register").is_empty());
    // The reasons of the engine, word for word.
    for (why, more) in [("OvrC did not say which Control4 account belongs to this house, so nothing was sent.", json!({})), ("This controller has OS 3.2.3. Registering needs 3.3 or newer.", json!({ "version": "3.2.3" })), ("It is not online.", json!({ "online": state("no"), "director": state("unknown") }))] {
        let mut l = window(false, why, more);
        l.see(why);
        assert!(l.find("Register").is_empty());
        assert!(calls(&mut l, "register").is_empty());
    }
    let mut l = window(false, "", json!({ "registered": state("yes") }));
    l.see("This controller is registered already.");
    assert!(l.find("Register").is_empty() && l.find("Look again").is_empty());
}
#[test]
fn a_registration_that_fails() {
    let mut l = with(IN, fails("register", 502, "device_silent", "OvrC could not talk to the controller. Usually Director is not running. Nothing was changed as far as OvrC says."));
    up_to_the_question(&mut l);
    l.press("Register");
    l.see("Usually Director is not running.");
    assert!(l.find("Register").is_empty() && calls(&mut l, "register_state").is_empty());
    assert_eq!(calls(&mut l, "register").len(), 1);
}
#[test]
fn a_registration_without_a_clear_answer() {
    let mut l = with(IN, |r| fails("register", 504, "no_clear_answer", "No answer from OvrC.")(r).on("ovrc", "register_state", |_| Ok(json!({ "sent_at": 5, "says": "OvrC took it.", "registered": { "is": "no" }, "done": false }))));
    up_to_the_question(&mut l);
    l.press("Register");
    l.see("It may have been registered all the same, so nothing is sent again.");
    l.until("it only looks", |l| !calls(l, "register_state").is_empty());
    // Closed, it goes on looking; opened again, it is the same one.
    let n = l.find("Close").len();
    l.press_nth("Close", n - 1);
    l.not("OvrC gave no clear answer.");
    l.press("Register this controller...");
    l.see("OvrC gave no clear answer.");
    assert_eq!(calls(&mut l, "register").len(), 1);
}
/// It went wrong before anything was sent: no waiting, and no "OvrC took it".
#[test]
fn a_registration_that_was_never_sent() {
    let mut l = with(IN, fails("register", 502, "not_sent", "No answer from OvrC. Check the internet. Nothing was sent."));
    up_to_the_question(&mut l);
    l.press("Register");
    l.see("Check the internet. Nothing was sent.");
    assert!(!l.has("It may have been registered") && calls(&mut l, "register_state").is_empty());
    // The answer was lost inside the program, and the engine knows that nothing went out.
    let mut l = with(IN, |r| fails("register", 504, "timeout", "It took too long.")(r).on("ovrc", "register_state", |_| Ok(json!({ "sent_at": null, "registered": { "is": "no" }, "done": false, "says": "No registration was sent from here." }))));
    up_to_the_question(&mut l);
    l.press("Register");
    l.see("The registration was not sent, so nothing was changed.");
    assert!(!l.has("OvrC took it"));
    // Not clear after both halves: what the engine says, and no waiting.
    let mut l = with(IN, |r| fails("register_again", 502, "not_clear", "It is not clear whether the controller was unregistered.")(r).on("ovrc", "register", |_| Err(AreaError::new(409, "already_registered", "It believes so.").with_detail(json!({ "again": true })))));
    up_to_the_question(&mut l);
    l.press("Register");
    l.press("Register again...");
    l.write("Its name", "Main Controller");
    l.press("Register again");
    l.see("It is not clear whether the controller was unregistered.");
    assert!(calls(&mut l, "register_state").is_empty());
}
#[test]
fn account_services_as_in_composer() {
    let mut l = Look::new(IN);
    l.see("Front Gate");
    l.t.world().outbox.push(Msg::Run("ovrc.account_services".into()));
    l.see("Your dealer code");
    assert_eq!(l.here(), "ovrc");
    // From the list of controllers in the section Control4, too.
    let mut l = Look::new(IN);
    l.see("Front Gate");
    l.page("Control4");
    l.press("Show in OvrC");
    l.see("Lake House, Main House");
    // Nothing is connected: it says what to do.
    let mut l = Look::new(FREE);
    l.see("Front Gate");
    l.t.world().outbox.push(Msg::Run("ovrc.account_services".into()));
    l.see("No system is connected. Choose the customer here");
}

// ---------------------------------------------------------------- the tab, and the Network page

/// From the button at the left to the restart of a device, as a dealer goes who knows OvrC.
#[test]
fn the_tab_from_the_customer_to_its_parts() {
    let mut l = Look::new(FREE);
    l.see("Front Gate");
    assert!(!l.things().iter().any(|t| t.name == "OvrC"), "it is no page of Network any more");
    l.tab("ovrc");
    // Who it is stands at the top, over everything.
    let who = format!("Signed in as {EMAIL}");
    l.see(&who);
    let top = |l: &Look, t: &str| l.painted().iter().find(|p| p.text.contains(t)).unwrap().rect.top();
    assert!(top(&l, &who) < top(&l, "Customers"));
    l.see("Choose a customer at the left.");
    // A customer with more than one location opens, and one of them is chosen.
    l.press("Lake House");
    l.see("Choose a location of Lake House");
    l.press("Boat House");
    l.see("Lake House, Boat House");
    l.see("Boat Switch");
    assert!(calls(&mut l, "controllers").is_empty(), "a part is only read when somebody looks at it");
    // The parts OvrC has, in its order. No part that holds nothing yet.
    let parts: Vec<String> = l.things().into_iter().filter(|t| t.role == egui::accesskit::Role::Tab).map(|t| t.name).collect();
    assert_eq!(parts, ["Devices", "Overview", "Updates", "Network", "Wi-Fi", "Power", "Cameras", "Entertainment", "Control", "Client Services", "Notifications", "Location Settings"]);
    l.page("Control");
    l.see("Boat Controller");
    l.see("Not running");
    l.page("Notifications");
    l.see("Nothing went down in the last 14 days.");
    // Another customer: his devices.
    l.press("Maple Lane");
    l.page("Devices");
    l.pick("Hall Access Point");
    l.until("it can be restarted", |l| l.find("Restart...").first().is_some_and(|b| !b.off));
    // Who looks for registering on the controller itself is led to it.
    l.pick("Maple Controller");
    l.press("Registering and Director are under Control");
    l.see("Registered to Sample Family");
    assert!(sent(&mut l).is_empty());
    // Away and back: it is where it was.
    l.tab("net");
    l.see("Front Gate");
    l.tab("ovrc");
    l.see("Registered to Sample Family");
}
/// The house of the connected controller has a mark in the list, and one command leads there from every page.
#[test]
fn this_house_is_marked() {
    let mut l = Look::new(IN);
    l.see("Front Gate");
    l.t.world().outbox.push(Msg::Run("ovrc.this_house".into()));
    l.see("Lake House, Main House");
    assert_eq!(l.here(), "ovrc");
    l.press("Maple Lane");
    l.see("Hall Access Point");
    let at = l.things().into_iter().find(|t| t.role == egui::accesskit::Role::TreeItem && t.name == "Main House").unwrap();
    l.t.h.hover_at(at.rect.center());
    l.see("The house of the controller you are connected to");
    let mut l = Look::new(FREE);
    l.see("Front Gate");
    l.t.world().outbox.push(Msg::Run("ovrc.this_house".into()));
    l.see("No system is connected, so there is no \"this house\".");
}
/// A device of the network that OvrC has too: restart, outlets, and the way there.
#[test]
fn a_device_of_network_that_ovrc_knows() {
    let mut l = Look::new(IN);
    l.see("Front Gate");
    // Nothing is asked of OvrC before a device is open that it could have.
    assert!(calls(&mut l, "customers").is_empty());
    l.pick("Front Gate");
    l.see("What answers on it");
    l.until("OvrC was asked for the house", |l| !calls(l, "devices").is_empty());
    l.settle();
    assert!(!l.has("In OvrC") && l.find("Open in OvrC").is_empty(), "OvrC does not have this one");
    l.pick("rack-switch");
    l.see("In OvrC");
    l.until("it can be restarted", |l| l.find("Restart...").first().is_some_and(|b| !b.off));
    l.press("Restart...");
    l.see("Restart the device \"Rack Switch\" at Lake House, Main House?");
    l.press("Cancel");
    assert!(sent(&mut l).is_empty());
    l.press("Restart...");
    l.press("Restart");
    l.see("Restarting. This can take some minutes.");
    // The tab says the same: it is the same.
    l.press("Open in OvrC");
    assert_eq!(l.here(), "ovrc");
    l.see("Lake House, Main House");
    l.see("Araknis AN-210");
    l.see("Restarting. This can take some minutes.");
    assert_eq!(sent(&mut l).len(), 1);
}
#[test]
fn the_outlets_of_a_wattbox_on_the_network() {
    let mut l = Look::new(IN);
    l.see("Front Gate");
    l.pick("WattBox");
    l.press("Power of Rack TV");
    l.press("Switch on");
    l.see("Rack TV is on");
    assert_eq!(calls(&mut l, "outlet_set"), [json!({ "device": id(0x104), "outlet": 2, "do": "on" })]);
    // Its name wherever it feeds the network, here too.
    l.press("Power of Modem");
    assert!(l.find("Switch off")[0].off);
    l.press("Cancel");
    // The jump opens it, also when a filter hid it there.
    l.press("Open in OvrC");
    l.see("Rack TV");
    l.press("No answer");
    assert_eq!(l.rows(), ["Gym Amplifier"]);
    l.tab("net");
    l.press("Open in OvrC");
    l.until("its row is there", |l| l.rows().iter().any(|r| r == "Rack WattBox"));
    assert!(l.rows().len() > 1);
}
/// Nobody signed in: the Network page is as it always was, and asks OvrC for nothing.
#[test]
fn network_without_a_sign_in() {
    let mut l = Look::new(OUT);
    l.see("Front Gate");
    l.pick("rack-switch");
    l.see("What answers on it");
    l.settle();
    assert!(!l.has("In OvrC") && !l.has("Sign in to OvrC"));
    for op in ["customers", "devices", "this_house", "device"] { assert!(calls(&mut l, op).is_empty(), "{op}") }
    l.tab("ovrc");
    l.see("Sign in to OvrC");
    for part in ["Customers", "Control", "Sign out"] { assert!(l.find(part).is_empty() && !l.words().iter().any(|w| w == part), "{part}") }
}

// ---------------------------------------------------------------- when something is wrong

#[test]
fn signed_out_in_the_middle() {
    let n = std::sync::atomic::AtomicUsize::new(0);
    let mut l = with(IN, move |r| r.on("ovrc", "device", move |_| if n.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0 { Err(wants("code", "OvrC wants a code to go on.")) } else { Ok(json!({ "device": { "id": id(0x103), "name": "Rack Switch" } })) }));
    l.pick("Rack Switch");
    // The code alone, never the password.
    l.see("Send me the code");
    assert!(l.find("Password").is_empty() && calls(&mut l, "sign_in_code").is_empty());
    l.write("Code", CODE);
    l.press("Sign in");
    // Nothing that waited is sent by itself, and the house is still open.
    l.see("Lake House, Main House");
    assert!(sent(&mut l).is_empty());
}
#[test]
fn a_change_that_met_the_sign_in() {
    let mut l = with(IN, |r| after_the_yes("Restart it?", r, || Err(wants("password", "OvrC did not accept the kept password any more. Type it again."))));
    l.pick("Rack Switch");
    l.until("it can be restarted", |l| l.find("Restart...").first().is_some_and(|b| !b.off));
    l.press("Restart...");
    l.press("Restart");
    l.see("OvrC did not accept the kept password any more.");
    assert_eq!(l.find("Email")[0].value, EMAIL);
    l.write("Password", PASSWORD);
    l.press("Sign in");
    l.write("Code", CODE);
    l.press("Sign in");
    l.see("It was not sent, because OvrC wanted the sign-in first. Press it again.");
    assert_eq!(sent(&mut l).len(), 1, "only the one that was refused");
}
#[test]
fn sign_out() {
    let mut l = open(IN);
    l.see("Rack Switch");
    l.press("Sign out");
    l.see("Signed out. The password is forgotten on this computer.");
    l.see("Sign in to OvrC");
    assert!(!l.has("Lake House") && !l.has("OvrC wants you to sign in again."));
}
#[test]
fn errors_in_plain_words() {
    let mut l = with(FREE, fails("customers", 504, "no_answer", "No answer from OvrC. Check the internet."));
    l.see("OvrC does not answer");
    let n = calls(&mut l, "customers").len();
    l.press("Try again");
    l.until("it asks again", |l| calls(l, "customers").len() > n);
    let mut l = with(FREE, fails("devices", 403, "forbidden", "Your OvrC account may not do this."));
    l.press("Maple Lane");
    l.see("Your OvrC account may not do this");
    l.see("can give you the right to.");
    let mut l = with(FREE, |r| r.on("ovrc", "customers", |_| Ok(json!({ "customers": "what?" }))));
    l.see("OvrC answered in a way this program does not know.");
    // A build without the engine says that, and nothing about the internet.
    let mut l = with(OUT, fails("status", 404, "area_missing", "This build of the program does not have the part \"ovrc\"."));
    l.see("OvrC is not in this build of the program");
    // No customers' devices, and a hub that is down.
    let mut l = open(FREE);
    l.press("Birch Corner");
    l.see("OvrC has no devices in this location.");
    l.page("Control");
    l.see("OvrC has no Control4 controller in this location.");
    let mut l = with(FREE, |r| r.on("ovrc", "devices", |_| Ok(json!({ "at": house::now(), "hub": { "is": "no" }, "devices": [{ "id": id(9), "name": "Lamp", "state": null }], "found": [] }))));
    l.press("Maple Lane");
    l.see("The hub of this house does not answer, so OvrC knows nothing new about its devices.");
    l.see("Not checked");
}
/// What was read stays when the next reading fails, and says how old it is.
#[test]
fn an_old_answer_stays() {
    let mut l = with(FREE, |r| {
        let n = std::sync::atomic::AtomicUsize::new(0);
        r.on("ovrc", "devices", move |_| if n.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0 { Ok(json!({ "at": house::now() - 300_000, "devices": [{ "id": id(9), "name": "Lamp", "state": "online" }] })) } else { Err(AreaError::new(504, "no_answer", "No answer from OvrC. Check the internet.")) })
    });
    l.press("Maple Lane");
    l.see("Lamp");
    l.press("Refresh");
    l.see("What stands here was read 5 min ago.");
    assert!(l.has("Lamp"));
}
/// In a small window the customers give way, and one button brings them back.
#[test]
fn little_room() {
    let mut l = Look::sized(IN, 808.0, 560.0, |r| r);
    l.tab("ovrc");
    l.see("Lake House, Main House");
    l.pick("Rack Switch");
    l.see("Araknis AN-210");
    assert!(!l.has("Maple Lane"));
    l.press("Close the details");
    l.see("Maple Lane");
    l.pick("Rack Switch");
    l.press("Customers");
    l.see("Maple Lane");
    // Smaller still: one after the other.
    let mut l = Look::sized(IN, 640.0, 560.0, |r| r);
    l.tab("ovrc");
    l.see("Lake House, Main House");
    assert!(!l.has("Maple Lane"));
    l.press("Customers");
    l.press("Maple Lane");
    l.see("Hall Access Point");
}

/// The start list and Find Anything name a house by its number in OvrC.
#[test]
fn another_page_opens_a_house_by_its_number() {
    let mut l = Look::with(IN, |r| r);
    l.tab("ovrc");
    l.t.world().outbox.push(Msg::Other { to: "ovrc", what: "open", data: json!({ "customer": id(1), "location": id(0x12) }) });
    l.settle();
    l.see("Lake House, Boat House");
}
