//! What gets out, and what never does.
use super::*;
use crate::store::Store;
use crate::way::{Tries, Way, GAP};
use crate::wire::{gate, Call, Clients, Id, Luma, Never, Rest, Secret, Part, Switch, EXACT, KNOWN, NEVER};
use crate::Engine;
use std::time::Duration;

const METHODS: [&str; 6] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"];

/// The refused list of the plan, typed out once more: a line that goes missing in `wire.rs` shows here.
const REFUSED: &str = "v1/control4/clearproject v2/control4/bootstrapcontroller v1/accounts/automation/fixproject
v1/devices/unclaim v1/devices/release v1/devices/remove v2/devices/transfer v3/devices/transfer v1/devices/claiminventory
v1/hub/takeover v1/ops v1/opsusers v1/locations/forgetinactive v1/locations/bbbbbbbbbbbbbbbbbbbbbb01/transfer/holding
v1/companies/merge v1/companies/softdelete
v1/control4/aaaaaaaaaaaaaaaaaaaaaa01/osupdates/start v1/control4/patch
v1/devices/firmware/bulkupdates v1/devices/proappupdate v1/control4/backup
v1/control4/terminalcommand/run v1/control4/syncagent v1/devices/snapshot
v1/devices/getlogs v1/wattbox/resetalloutlets v1/wattbox/safevoltage v1/base/config v1/base/config/reset v1/anu/reset v1/anu/restore
v1/users/activate v1/users/me/impersonation v1/users/stopimpersonation";

/// Many ways to write one path.
fn spellings(p: &str) -> Vec<String> {
    let last = p.rfind('/').unwrap();
    vec![
        p.into(),
        p.to_uppercase(),
        format!("/{p}/"),
        p.replacen('/', "//", 1),
        p.replacen('/', "%2F", 1),
        p.replacen('/', "%252f", 1),
        p.replacen('/', "\\", 1),
        format!("{p}?deviceId={EA1}"),
        format!("{p}/{EA1}"),
        format!("{p};x=1"),
        format!("{}/./{}", &p[..last], &p[last + 1..]),
        format!("{}/x/../{}", &p[..last], &p[last + 1..]),
        format!("{}/%{:02x}{}", &p[..last], p.as_bytes()[last + 1], &p[last + 2..]),
        format!("v1/devices/../../{p}"),
    ]
}

fn way(d: &Desk) -> Arc<Engine> {
    Engine::of(&d.ctx)
}

#[tokio::test(start_paused = true)]
async fn what_is_never_sent_does_not_get_out_however_it_is_written() {
    let d = Desk::on();
    d.status().await;
    let e = way(&d);
    let mut tried = 0;
    for p in REFUSED.split_whitespace() {
        for s in spellings(p) {
            for m in METHODS {
                let t = e.way.ask_anything(m, &s).await.expect_err(&s);
                let t = AreaError::from(t);
                assert_eq!(t.code, "never_sent", "{m} {s}: {t:?}");
                assert!(t.message.contains("never sends"), "{}", t.message);
                tried += 1;
            }
        }
    }
    // The three of an update are sent since the updates have their own page. Four more are sent since the gear has its own page; `EXACT` holds their one spelling, and is tried below.
    // Twelve more since Control and the cameras have theirs: backups, programs, commands, logs, disks and the support sign-in.
    // Six more since the plans, the people and your own page have theirs. Two of the company came to the list instead.
    assert!(tried > 2800, "{tried}");
    // These may be read, or posted to, and nothing else but the exact lines of `EXACT`.
    for (p, but) in [("v1/customers", "GET"), ("v1/accounts/automation/legacy-upgrades", "GET"), ("v2/customers", "GET"), ("v3/customers", "GET"), ("v1/locations", "GET"), ("v2/locations", "GET"), ("v3/locations", "GET"), ("v1/companies", "GET"), ("v1/pending-customers", "GET"), ("v1/control4/customers", "GET"), ("v1/control4/location-backup", "GET"), ("v1/control4/services", "GET"), ("v1/control4/servicelog", "GET"), ("v1/control4/routines", "GET"), ("v1/luma/raid", "GET"), ("v1/luma/raidarray", "GET"), ("v2/accounts/automation/registration", "POST")] {
        for s in spellings(p) {
            // One who waits is denied by his number, and a number like this one passes for his.
            let one = p == "v1/pending-customers" && s == format!("{p}/{EA1}");
            for m in METHODS.iter().filter(|m| **m != but && !(one && **m == "DELETE") && !(*p == *"v1/control4/routines" && s == format!("{p}/{EA1}") && **m == "POST") && !(*p == *"v1/accounts/automation/legacy-upgrades" && s == format!("{p}/{EA1}") && **m == "PATCH") && !(s == p && EXACT.contains(&(m, p)))) {
                assert_eq!(gate(m, &s).map_err(|e| e.code), Err("never_sent".to_string()), "{m} {s}");
            }
        }
    }
    // What a takeover sends passes in one spelling, with one method, and with nothing below it or behind it.
    for (method, shape) in EXACT {
        let p = shape.replace("{id}", MAIN).replace("{ext}", WAITING);
        for s in spellings(&p) {
            for m in METHODS {
                // Two changes over one path: the other one has its own turn.
                if m != *method && EXACT.contains(&(m, shape)) {
                    continue;
                }
                // A read of the same path is another line of the list.
                if m == "GET" || (m == "DELETE" && s == format!("v1/pending-customers/{EA1}")) {
                    continue;
                }
                let good = m == *method && s == p && !(m == "DELETE" && ["v2/locations", "v2/customers"].contains(shape)) && *shape != "v2/users/notifications/ack";
                // A routine has a number of its own behind the one of the controller, and a number like this one passes for his.
                if s == format!("v1/control4/routines/{MAIN}/{EA1}") || (m == "PATCH" && s == format!("v1/accounts/automation/legacy-upgrades/{EA1}")) {
                    continue;
                }
                let known = KNOWN.contains(&(m, shape)) && !EXACT.contains(&(m, shape));
                assert!(gate(m, &s).is_ok() == good || known, "{m} {s}");
            }
        }
    }
    // The log of a hub: which hub, and nothing else. The notices: all of them. A test of the line is started, never "read".
    assert!(gate("GET", &format!("v1/hub/getlogs?deviceId={ROUTER}")).is_ok() && gate("PUT", "v2/users/notifications/ack?all").is_ok());
    for (m, bad) in [("GET", "v1/hub/getlogs".to_string()), ("GET", "v1/hub/getlogs?deviceId=all".into()), ("GET", format!("v1/hub/getlogs?deviceId={ROUTER}&x=1")), ("GET", format!("v1/locations/speedtest?locationId={MAIN}")), ("GET", format!("v1/locations/pingtest?locationId={MAIN}"))] {
        assert_eq!(gate(m, &bad).unwrap_err().code, "never_sent", "{bad}");
    }
    assert_eq!(gate("PUT", "v2/users/notifications/ack").unwrap_err().code, "unknown_call");
    // The reads that make a controller work, and the one that shows a sign-in: which one, and nothing else.
    let ids = format!("deviceId={EA1}&locationId={MAIN}&customerId={LAKE}");
    for (p, good) in [("v1/control4/checkin", format!("deviceId={EA1}")), ("v1/control4/refresh", format!("deviceId={EA1}")), ("v1/control4/snapshot", format!("deviceId={EA1}&async=true")), ("v1/control4/terminalcommand/subscription/poll", format!("subscriptionId=run-1&deviceId={EA1}")), ("v1/luma/exposecredentials", ids)] {
        assert!(gate("GET", &format!("{p}?{good}")).is_ok(), "{p}");
        for bad in [p.to_string(), format!("{p}?{good}&x=1"), format!("{p}?{}", good.replace(EA1, "all")), format!("{p}?x=1&{good}"), format!("/{p}/?{good}")] {
            assert!(["never_sent", "unknown_call"].contains(&gate("GET", &bad).unwrap_err().code.as_str()), "{bad}");
        }
    }
    for (p, good) in [("v1/ebms/credentials", format!("deviceId={AMP}")), ("v1/ebms/networkkey", format!("deviceId={AMP}")), ("v1/moip/video_tx/preview", format!("deviceId={MOIP}&endpointId=11")), ("v1/users/generateactivationlink", "email=ash%40example.invalid".to_string()), ("v1/reports/customers/download", "year=2026&month=0&systemId=system-1".to_string())] {
        assert!(gate("GET", &format!("{p}?{good}")).is_ok(), "{p}");
        for bad in [p.to_string(), format!("{p}?{good}&x=1"), format!("{p}?x=1&{good}"), format!("/{p}/?{good}"), format!("{p}?x")] {
            assert!(["never_sent", "unknown_call"].contains(&gate("GET", &bad).unwrap_err().code.as_str()), "{bad}");
        }
    }
    // Deleting: only which one, that no device goes along, and OvrC's own words. Nothing else, and in no other order.
    for (p, id, words) in [("v2/locations", "locationId", "LOCATION"), ("v2/customers", "customerId", "CUSTOMER")] {
        let good = format!("{p}?{id}={MAIN}&unclaimDevices=false&confirmDelete=DELETE+{words}");
        assert!(gate("DELETE", &good).is_ok(), "{good}");
        for bad in [p.to_string(), format!("{p}?{id}={MAIN}"), good.replace("false", "true"), good.replace(MAIN, "all"), good.replace(MAIN, ""), format!("{good}&x=1"), good.replace("&unclaimDevices=false", ""), good.replace(words, "ALL"), good.replacen('/', "//", 1), good.to_uppercase()] {
            assert_eq!(gate("DELETE", &bad).unwrap_err().code, "never_sent", "{bad}");
        }
    }
    assert_eq!(d.stand.asked().len(), 0, "the stand-in saw nothing at all");
}

#[test]
fn every_line_of_the_list_is_tried_above_and_has_a_reason() {
    for Never { path, but, why } in NEVER {
        assert!(!why.is_empty());
        let p = path.replace("{id}", MAIN).replace(&format!("control4/{MAIN}"), &format!("control4/{EA1}"));
        let exact = EXACT.iter().any(|e| e.1 == *path);
        assert!(but.is_some() || exact || REFUSED.split_whitespace().any(|r| r == p), "{path} is not in the list of this test");
    }
}

#[tokio::test(start_paused = true)]
async fn a_call_nobody_knows_is_refused_too() {
    let d = Desk::on();
    d.status().await;
    for (m, p) in [("GET", "v1/something"), ("POST", "v1/devices"), ("DELETE", "v1/devices"), ("POST", "v1/users/login-sso"), ("POST", "v1/users/invite"), ("GET", "v1/customers"), ("GET", "v2/customers/x"), ("GET", ""), ("GET", "v1/wattbox/outlet/reset"), ("POST", "v1/wattbox/status"), ("get", "v2/customers")] {
        let t = AreaError::from(way(&d).way.ask_anything(m.to_string().leak(), p).await.unwrap_err());
        assert!(["unknown_call", "never_sent"].contains(&t.code.as_str()), "{m} {p}: {t:?}");
    }
    assert!(d.stand.asked().is_empty());
}

fn every_call() -> Vec<Call> {
    let id = |s: &str| Id::new(s).unwrap();
    let ext = |s: &str| crate::wire::Ext::new(s).unwrap();
    let luma = Luma::ALL.iter().filter(|l| l.reads()).map(|l| Call::Luma { what: *l, of: id(if *l == Luma::Cameras { MAIN } else { EA1 }), more: if *l == Luma::BridgeArea { vec![("streamIndex", 0), ("regionId", 1)] } else { Vec::new() } });
    let control = [
        Call::Routines(id(EA1)),
        Call::RoutineGallery(id(EA1)),
        Call::Routine { device: id(EA1), routine: ext("4") },
        Call::RoutineHistory(id(EA1)),
        Call::Programs(id(EA1)),
        Call::ProgramLog { device: id(EA1), program: "a&b".into() },
        Call::DirectorInfo(id(EA1)),
        Call::ControlInfo(id(EA1)),
        Call::BackupLast(id(EA1)),
        Call::BackupClock(id(EA1)),
        Call::HouseBackups(id(MAIN)),
        Call::HouseBackupClock(id(MAIN)),
        Call::CommandSays { device: id(EA1), run: ext("run-1") },
        Call::Picture { device: id(EA1), channel: Some(2) },
        Call::BridgePicture { device: id(EA1), stream: 0 },
        Call::RecorderSignIn { device: id(EA1), location: id(MAIN), customer: id(LAKE) },
    ];
    let mut all = vec![
        Call::Me,
        Call::Customers { offset: 0 },
        Call::LocationHeader(id(MAIN)),
        Call::Rooms(id(MAIN)),
        Call::Devices(id(MAIN)),
        Call::Device(id(EA1)),
        Call::Notifications { offset: 200 },
        Call::OutletStatus(id(WATTBOX)),
        Call::OutletNames(id(WATTBOX)),
        Call::Controllers(id(MAIN)),
        Call::Director(id(EA1)),
        Call::RegistrationInfo(id(EA1)),
        Call::Account(id(MAIN)),
        Call::Accounts(Secret::new("A&B ?/")),
        Call::Restart(id(SWITCH)),
        Call::Outlet { device: id(WATTBOX), outlet: 1, to: Switch::On },
        Call::Outlet { device: id(WATTBOX), outlet: 1, to: Switch::Off },
        Call::Outlet { device: id(WATTBOX), outlet: 1, to: Switch::Restart },
        Call::DealerMappings,
        Call::TakeoverStatus(id(MAIN)),
        Call::Find { mac: HUB_MAC.into(), origin: None },
        Call::ConfirmStatus { mac: EA5_MAC.into(), attempt: "a&b=c".into() },
        Call::Inventory,
        Call::Dealer,
        Call::Companies,
        Call::TimeZones,
        Call::Providers,
        Call::LocationOf { customer: id(LAKE), location: id(MAIN) },
        Call::Record { customer: id(LAKE), location: id(MAIN) },
        Call::Pending,
        Call::Control4Customers,
        Call::Needs(id(MAIN)),
        Call::AccountState(id(MAIN)),
        Call::HandoffState(id(MAIN)),
        Call::Discovered(id(MAIN)),
        Call::Ports(id(SWITCH)),
        Call::PortPower(id(SWITCH)),
        Call::Links(id(MAIN)),
        Call::DeviceActivities(id(SWITCH)),
        Call::HouseActivities { location: id(MAIN), power: false },
        Call::HouseActivities { location: id(MAIN), power: true },
        Call::Clients(Clients::Device(id(ROUTER))),
        Call::Clients(Clients::Location(id(MAIN))),
        Call::Clients(Clients::Customer(id(LAKE))),
        Call::Ping { device: id(ROUTER), host: "a&b".into() },
        Call::Trace { device: id(ROUTER), host: "a".into() },
        Call::Dashboard(id(MAIN)),
        Call::CustomerCounts,
        Call::NoticeCount,
        Call::Firmware(id(SWITCH)),
        Call::OsDevices(id(EA1)),
        Call::OsLimits { device: id(EA1), version: "4.0".into(), url: "https://made-up.example.invalid/x?a=1&b=2".into() },
        Call::OsRun(id(EA1)),
        Call::CloudRoom(id(EA1)),
        Call::Clock(id(SWITCH)),
        Call::HubStatus(id(ROUTER)),
        Call::Part(Part::Reservations, id(ROUTER)),
        Call::Part(Part::Ranges, id(ROUTER)),
        Call::Part(Part::Vlans, id(ROUTER)),
        Call::Part(Part::Firewall, id(ROUTER)),
        Call::Part(Part::Forwards, id(ROUTER)),
        Call::Part(Part::Internet, id(ROUTER)),
        Call::Part(Part::AutoRestart, id(ROUTER)),
        Call::Part(Part::Address, id(SWITCH)),
        Call::Part(Part::HubPorts, id(ROUTER)),
        Call::Part(Part::HubVlans, id(ROUTER)),
        Call::Part(Part::Filter, id(MAIN)),
        Call::Part(Part::Pro, id(MAIN)),
        Call::Part(Part::Hosts, id(WATTBOX)),
        Call::Part(Part::HostTimes, id(WATTBOX)),
        Call::Part(Part::Timers, id(WATTBOX)),
        Call::Part(Part::Battery, id(WATTBOX)),
        Call::Part(Part::BatteryAlarm, id(WATTBOX)),
        Call::Part(Part::Voltage, id(WATTBOX)),
        Call::Part(Part::Local, id(WATTBOX)),
        Call::Part(Part::Buttons, id(WATTBOX)),
        Call::Part(Part::Sensors, id(WATTBOX)),
        Call::Part(Part::Alarms, id(WATTBOX)),
        Call::PingHosts { device: id(WATTBOX), hosts: vec![("a&b".into(), "TCP".into())] },
        Call::Radios(id(MAIN)),
        Call::Nets { location: id(MAIN), guest: false },
        Call::Nets { location: id(MAIN), guest: true },
        Call::NetOpen(crate::wire::Ext::new(NET).unwrap()),
        Call::WifiJob(id(MAIN)),
        Call::Profiles(id(LAKE)),
        Call::Login { email: EMAIL.into(), password: Secret::new(PASSWORD) },
        Call::SendCode { action: Secret::new("x") },
        Call::VerifyCode { action: Secret::new("x"), code: Secret::new(CODE) },
    ];
    // Slices 10 to 12: every read, and the POSTs that only read.
    let rest = Rest::ALL.iter().filter(|r| !r.changes()).map(|r| Call::Rest {
        what: *r,
        on: if r.path().contains("{id}") { vec![MAIN.into()] } else { Vec::new() },
        ask: match r {
            Rest::MixSignIn | Rest::MixKey => vec![("deviceId", AMP.into())],
            Rest::MoipPicture => vec![("deviceId", MOIP.into()), ("endpointId", "11".into())],
            Rest::PersonLink => vec![("email", "ash@example.invalid".into())],
            Rest::ReportFile => vec![("year", "2026".into()), ("month", "0".into()), ("systemId", "system-1".into())],
            Rest::GroupReach | Rest::PersonFree | Rest::PasswordIs => Vec::new(),
            r if r.path().contains("{id}") => Vec::new(),
            _ => vec![("deviceId", "a&b".into())],
        },
        body: matches!(r, Rest::GroupReach | Rest::PersonFree | Rest::PasswordIs).then(|| json!({})),
    });
    all.extend(luma.chain(control).chain(rest));
    all
}

#[test]
fn the_known_calls_pass_and_the_list_has_no_more_than_those() {
    // The changes of a takeover, one of each: only a checked yes makes them outside of a test.
    let all = every_call().into_iter().chain(crate::takeover::samples().into_iter().map(Call::Change));
    let mut lines: Vec<(String, String)> = all.map(|c| { let l = c.line(); gate(l.method, &l.target).unwrap_or_else(|e| panic!("{} {}: {e:?}", l.method, l.target)); let n = l.named().0; let (m, p) = n.split_once(' ').unwrap(); (m.to_string(), p.to_string()) }).collect();
    // Only a checked yes makes this one, so it is not in the list above.
    lines.push(("POST".into(), "v2/accounts/automation/registration".into()));
    let mut known: Vec<(String, String)> = KNOWN.iter().map(|k| (k.0.into(), k.1.into())).collect();
    lines.sort();
    known.sort();
    assert_eq!(lines, known);
    assert!(KNOWN.iter().filter(|k| k.0 != "GET").skip_while(|k| k.1 != "v1/devices/takeover").all(|k| EXACT.contains(k)));
    assert!(KNOWN.iter().all(|k| k.0 != "DELETE" || EXACT.contains(k)));
    assert_eq!(Call::Accounts(Secret::new("A&B ?/")).line().target, "v1/accounts?dCode=A%26B+%3F%2F");
}

/// Every op, with made-up arguments that try to talk it into something else.
#[tokio::test(start_paused = true)]
async fn no_argument_of_any_op_leads_to_an_unregister() {
    let d = Desk::on();
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
    backup(&d.ctx, 5);
    d.stand.change(|w| w.already = true);
    for o in OPS {
        for method in ["DELETE", "unregister", "true"] {
            let a = json!({ "device": EA1, "id": EA1, "location": MAIN, "customer": LAKE, "account": ACCOUNT, "yes": "anything", "typed": "EA-1", "confirm": true, "method": method, "unregister": true, "only": true,
                "path": "v2/accounts/automation/registration", "outlet": 1, "do": "on", "code_secret": DEALER_CODE, "email": EMAIL, "password": PASSWORD, "text_secret": "x", "again": true, "look": true });
            let _ = d.run(o.name, a).await;
            if o.name == "sign_out" {
                d.sign_in().await.unwrap();
            }
        }
    }
    assert!(!d.stand.asked().is_empty());
    assert_eq!(d.changes(), Vec::<String>::new());
}

#[test]
fn there_is_one_door() {
    let own = [("account.rs", include_str!("../account.rs")), ("control4.rs", include_str!("../control4.rs")), ("house.rs", include_str!("../house.rs")), ("lib.rs", include_str!("../lib.rs")), ("power.rs", include_str!("../power.rs")), ("store.rs", include_str!("../store.rs")), ("wire.rs", include_str!("../wire.rs")),
        ("takeover/watt.rs", include_str!("../takeover/watt.rs")), ("takeover/wifi.rs", include_str!("../takeover/wifi.rs")), ("takeover/control.rs", include_str!("../takeover/control.rs")), ("takeover/luma.rs", include_str!("../takeover/luma.rs")), ("takeover/mod.rs", include_str!("../takeover/mod.rs")), ("takeover/change.rs", include_str!("../takeover/change.rs")), ("takeover/site.rs", include_str!("../takeover/site.rs")), ("takeover/hub.rs", include_str!("../takeover/hub.rs")), ("takeover/pending.rs", include_str!("../takeover/pending.rs")), ("takeover/accounts.rs", include_str!("../takeover/accounts.rs")), ("takeover/tidy.rs", include_str!("../takeover/tidy.rs")), ("takeover/gear.rs", include_str!("../takeover/gear.rs")), ("takeover/seen.rs", include_str!("../takeover/seen.rs")), ("takeover/router.rs", include_str!("../takeover/router.rs")), ("takeover/updates.rs", include_str!("../takeover/updates.rs"))];
    for (name, text) in own {
        for word in ["Transport", "Https", "TcpStream", "reqwest", "openssl", "cloud::Cloud", "Request::new"] {
            assert!(!text.contains(word), "{name} names {word}");
        }
        assert!(name == "wire.rs" || !text.contains("\"DELETE\""), "{name}");
    }
    let way = include_str!("../way.rs");
    assert_eq!(way.matches("Cleared::unregister(").count(), 1, "one place sends the unregister call");
    assert_eq!(way.matches("transport.send(").count(), 2, "OvrC, and the public files of the web app");
}

#[tokio::test(start_paused = true)]
async fn secrets_go_to_the_api_alone_and_a_redirect_is_not_followed() {
    let d = Desk::off();
    d.sign_in().await.unwrap();
    d.ok("customers", json!({})).await;
    let asked = d.stand.asked();
    let (app, api): (Vec<_>, Vec<_>) = asked.iter().partition(|a| a.host == "app.ovrc.com");
    assert!(!app.is_empty() && !api.is_empty());
    for a in app {
        assert_eq!(a.method, "GET");
        assert!(a.body.is_null() && ["Authorization", "X-API-KEY", "x-Device-Token"].iter().all(|h| a.header(h).is_none()));
    }
    for a in &api {
        assert_eq!(a.host, "api.ovrc.com");
        assert_eq!(a.header("X-API-KEY"), Some(APP_KEY));
        assert_eq!(a.header("cache-control"), Some("no-cache"));
        assert_eq!(a.header("Authorization").is_some(), !a.path.contains("v1/users/login"), "{}", a.path);
    }
    d.stand.forget();
    d.stand.instead("GET v2/users/notifications", Answer::Json(302, json!({})), 1);
    assert_eq!(d.err("notifications", json!({})).await.code, "strange_answer");
    assert_eq!(d.stand.asked().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_busy_answer_to_a_read_is_waited_for_and_a_change_is_never_repeated() {
    let d = Desk::on();
    for a in [Answer::Json(429, json!({})), Answer::Nothing, Answer::Text(503, "<html>".into())] {
        d.stand.instead("GET v2/customers", a, 1);
    }
    d.ok("customers", json!({})).await;
    let at: Vec<_> = d.stand.asked().iter().map(|a| a.at).collect();
    let waited: Vec<u64> = at.windows(2).map(|w| (w[1] - w[0]).as_secs()).collect();
    assert_eq!(waited, [2, 5, 15]);
    d.stand.instead("GET v2/users/notifications", Answer::Nothing, 9);
    assert_eq!(d.err("notifications", json!({})).await.code, "no_answer");
    assert_eq!(d.stand.count("GET v2/users/notifications"), 4);
    // A 500 with a message of OvrC is an answer.
    d.stand.instead("GET v1/devices", Answer::Json(500, message(2500, "")), 9);
    assert_eq!(d.err("devices", json!({ "location": MAIN })).await.code, "device_unreachable");
    assert_eq!(d.stand.count("GET v1/devices"), 1);

    for a in [Answer::Nothing, Answer::Json(500, json!({})), Answer::Text(502, "<html>".into()), Answer::Json(504, json!({}))] {
        let d = Desk::on();
        d.stand.instead("POST v1/devices/reset", a, 9);
        let e = d.with_yes("restart", json!({ "device": SWITCH })).await.unwrap_err();
        assert_eq!(e.code, "no_clear_answer");
        assert!(e.message.contains("Look before you repeat it"), "{}", e.message);
        assert_eq!(d.changes().len(), 1);
        // And no quick second one by hand either.
        assert_eq!(d.err("restart", json!({ "device": SWITCH })).await.status, 409);
    }
}

#[tokio::test(start_paused = true)]
async fn one_at_a_time_with_a_gap() {
    let d = Desk::on();
    d.status().await;
    d.stand.change(|w| w.slow = Duration::from_millis(40));
    let e = way(&d);
    let turn = e.way.turn();
    let all = (0..20).map(|n| { let e = e.clone(); tokio::spawn(async move { e.way.ask(turn, &Call::Notifications { offset: n * 200 }, Tries::Patient).await.unwrap() }) }).collect::<Vec<_>>();
    for t in all {
        t.await.unwrap();
    }
    let at: Vec<_> = d.stand.asked().iter().map(|a| a.at).collect();
    assert_eq!(at.len(), 20);
    assert!(at.windows(2).all(|w| w[1] - w[0] >= GAP));
}

/// Without a stand-in a test has no way out and no password store of this computer.
#[tokio::test(start_paused = true)]
async fn a_test_that_brings_nothing_reaches_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Ctx::new(CtxConfig { data_dir: dir.path().into(), ..Default::default() });
    let s = dispatch("status", json!({}), &ctx).await.unwrap();
    assert_eq!((s["signed_in"].clone(), s["user"].clone()), (json!(false), Value::Null));
    let e = dispatch("sign_in", json!({ "email": EMAIL, "password": PASSWORD }), &ctx).await.unwrap_err();
    // Nothing answers at all: that is "cannot reach", not "the web page changed".
    assert_eq!(e.code, "cannot_reach");
    let _ = (Way::real(), Store::over(Arc::new(Arc::<Drawer>::default())));
}

/// OvrC cannot be reached: nothing comes back for a list, for the sign-in, or for the web page with the key. That is
/// no fault in the project or the program: the quiet kind (`AreaError::only_reach`), a warning in the log. An answer
/// that came and cannot be read, and a refused sign-in, are not of that kind.
#[tokio::test(start_paused = true)]
async fn ovrc_that_cannot_be_reached_is_no_fault() {
    let d = Desk::on();
    d.stand.instead("GET v2/customers", Answer::Nothing, 9);
    let e = d.err("customers", json!({})).await;
    assert_eq!((e.status, e.code.as_str(), e.only_reach()), (504, "no_answer", true), "{e:?}");
    d.stand.instead("GET v2/users/notifications", Answer::Text(200, "<html>".into()), 9);
    let e = d.err("notifications", json!({})).await;
    assert_eq!((e.code.as_str(), e.only_reach()), ("strange_answer", false), "{e:?}");
    // Nobody is signed in, and nothing answers.
    let d = Desk::off();
    d.stand.instead("POST v1/users/login", Answer::Nothing, 1);
    let e = d.sign_in().await.unwrap_err();
    assert_eq!((e.status, e.code.as_str(), e.only_reach()), (504, "no_answer", true), "{e:?}");
    let d = Desk::off();
    d.stand.instead("GET /", Answer::Nothing, 9);
    let e = d.sign_in().await.unwrap_err();
    assert_eq!((e.status, e.code.as_str(), e.only_reach()), (502, "cannot_reach", true), "{e:?}");
    let e = Desk::off().err("sign_in", json!({ "email": EMAIL, "password": "wrong-one" })).await;
    assert_eq!((e.code.as_str(), e.only_reach()), ("sign_in_refused", false), "{e:?}");
}
