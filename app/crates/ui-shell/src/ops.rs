//! Everything the shell does, for an AI. The windows of the shell use the same functions.
use crate::desk::{Shared, split_host};
use crate::{account, door};
use area::c4_ctx::{Args, c4_core::Identity};
use area::log::{self, Filter, Level, Source, log};
use area::{AreaError, AreaResult, Ctx, OpInfo, Value, json};
use std::collections::BTreeMap;
use std::time::Duration;

pub const KEY: &str = "shell";
pub const OPS: &[OpInfo] = &[
    OpInfo::read("status", "What is open: the session, the project, the account, the theme, what an AI may do"),
    OpInfo::read("systems", "The systems that were opened before, the ones found on the network, and the remote ones"),
    OpInfo::read("discover", "Look for controllers on the local network for a few seconds (SDDP)").args("{ seconds?: number }"),
    OpInfo::write("connect", "Open a system by address, closing the one that is open. look_only: true marks it look only before the first byte is sent, so nothing on it can be changed; from an AI it holds for this connection only and is not kept").args("{ host: string, port?: number, cert?: string, key?: string, look_only?: boolean }").example(r#"{ "host": "192.0.2.10", "look_only": true }"#).local(),
    OpInfo::write("disconnect", "Close the session and go back to the start screen. The controller is not changed"),
    OpInfo::write("forget_system", "Take a system out of the list on this computer").args("{ host: string, port?: number }"),
    OpInfo::write("move_system", "A system in the list on this computer has another address now: its row gets it, with its name and its certificate. The controller is not changed").args("{ host: string, port?: number, to: string }").local(),
    OpInfo::read("account_status", "Whether an account is signed in, and its systems. Signing in is typed by a person"),
    OpInfo::read("account_systems", "Ask the account for its systems"),
    OpInfo::write("account_sign_out", "Sign the account out on this computer"),
    OpInfo::write("remote_add", "Put a remote system into the list by its controller id").args("{ id: string, name?: string }"),
    OpInfo::write("remote_remove", "Take a remote system out of the list").args("{ id: string }"),
    OpInfo::write("remote_connect", "Open a remote system through the account. look_only: true marks it look only before the first byte is sent. Untested live").args("{ id: string, look_only?: boolean }"),
    OpInfo::read("themes", "Every theme, and the look in use"),
    OpInfo::write("theme_set", "Change how the program looks: a theme by name, or one made from one or two colors. Example: { one: \"#1f5a34\", light: 15, strength: 70, name: \"Dark green\" }")
        .args("{ name?: string, one?: \"#rrggbb\", two?: \"#rrggbb\", light?: 0-100, strength?: 0-100, line?: string, highlight?: \"#rrggbb\" | \"theme\", size?: 70-200, rows?: \"compact\"|\"normal\"|\"roomy\" }").local(),
    OpInfo::write("theme_rename", "Rename a theme of your own").args("{ name: string, to: string }").local(),
    OpInfo::write("theme_remove", "Remove a theme of your own").args("{ name: string }").destroys("The theme: its colors cannot be brought back").local(),
    OpInfo::read("settings", "The settings of the program"),
    OpInfo::write("settings_set", "Change settings of the program on this computer").local().args("{ ask_backup?: boolean, scan?: boolean, log_open?: boolean, demo?: boolean, cert?: string, key?: string }"),
    OpInfo::read("commands", "The menu commands of the shell and whether they can be used now"),
    OpInfo::write("run", "Run a menu command, for example { id: \"shell.settings\" }").args("{ id: string }"),
    OpInfo::read("ai_prompt", "The text that tells an AI on this computer how to join"),
    OpInfo::read("log_read", "The live log, newest last").args("{ since?: number, level?: string, source?: string, area?: string, text?: string, limit?: number }"),
    OpInfo::read("log_follow", "Wait for new log entries, up to 30 seconds").args("{ since: number, seconds?: number, level?: string, source?: string, area?: string, text?: string }"),
    OpInfo::read("log_errors", "Errors grouped, with how often and the click that led there").args("{ since?: number }"),
    OpInfo::read("log_mark", "Write a marker into the log and get its number").args("{ text: string }"),
];
pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult { run(&Shared::running(), op, args, ctx).await }

/// Open a system without a dealer certificate: the program's own certificate is used when the
/// person chose none (owner mode), and the controller answers it once it has the patch.
fn identity(desk: &Shared, args: &Args, host: &str, port: u16) -> Result<Option<Identity>, AreaError> {
    let d = desk.get();
    let known = d.keep.systems.iter().find(|s| s.host.eq_ignore_ascii_case(host) && s.port == port);
    let known = known.cloned();
    let usual = (d.keep.cert.clone(), d.keep.key.clone());
    #[cfg(feature = "owner")]
    let owner = d.keep.owner;
    drop(d);
    // Owner mode: a certificate the person already has (for example one from a jailbreak that the
    // controller already trusts) is used when it is there and a good pair; otherwise this computer's
    // own, and nothing is signed in. A path that is set but not a good pair is passed over, not an
    // error: owner mode never forces a certificate, and the certificate page shows a bad pair in red.
    #[cfg(feature = "owner")]
    if owner {
        for (c, k) in [(args.opt_str("cert")?.unwrap_or(""), args.opt_str("key")?.unwrap_or("")), known.as_ref().map_or(("", ""), |s| (&s.cert, &s.key)), (&usual.0, &usual.1)] {
            let (c, k) = (c.trim(), k.trim());
            if !c.is_empty() && !k.is_empty() && crate::proof::check(c, k).is_ok() {
                return Ok(Some(Identity::new(c, k)));
            }
        }
        // Nothing of their own: a certificate the community jailbreak already left on this computer
        // is opened and used if it is there, so a homeowner who used it just connects. Otherwise this
        // computer makes and uses its own.
        if let Some(id) = crate::cert::jailbreak_identity() { return Ok(Some(id)); }
        return crate::cert::own_identity().map(Some).ok_or_else(|| {
            AreaError::bad_request("This computer's own certificate could not be made. Check that the settings folder can be written to.")
        });
    }
    for (c, k) in [(args.opt_str("cert")?.unwrap_or(""), args.opt_str("key")?.unwrap_or("")), known.as_ref().map_or(("", ""), |s| (&s.cert, &s.key)), (&usual.0, &usual.1)] {
        match (c.trim(), k.trim()) {
            ("", "") => {}
            ("", _) | (_, "") => return Err(AreaError::bad_request("Give both files, the certificate and its key, or neither.")),
            // A mix-up is told here by what it is; the controller would only say no.
            (c, k) => { crate::proof::check(c, k).map_err(|b| AreaError::bad_request(b.text))?; return Ok(Some(Identity::new(c, k))) }
        }
    }
    // No dealer certificate anywhere: this computer's own (owner mode), or nothing at all.
    #[cfg(feature = "owner")]
    let fallback = Ok(crate::cert::own_identity());
    #[cfg(not(feature = "owner"))]
    let fallback = Ok(None);
    fallback
}
pub async fn run(desk: &Shared, op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let raw = args.clone();
    let a = Args::new(args);
    match op {
        "status" => {
            let account = account::status(desk).await.unwrap_or(Value::Null);
            let d = desk.get();
            Ok(json!({ "session": ctx.status(), "account": { "signed_in": account["signed_in"], "user": account["user"] }, "theme": d.keep.look.theme, "demo": d.keep.demo, "ai": { "may": d.keep.ai, "connected": d.ai.clients }, "log": log().last() }))
        }
        "systems" => { let d = desk.get(); Ok(json!({ "used": d.keep.systems, "found": d.found, "remote": d.keep.remote })) }
        "discover" => discover(desk, a.f64("seconds").unwrap_or(4.0).clamp(1.0, 30.0)).await,
        "connect" => {
            let (host, port) = split_host(a.str("host")?).map_err(AreaError::bad_request)?;
            let port = match a.opt_i64("port")? { Some(p) => u16::try_from(p).ok().filter(|p| *p > 0).ok_or(AreaError::bad_request("A port is a number from 1 to 65535."))?, None => port };
            let id = identity(desk, &a, &host, port)?;
            // Before the connection is made: there is no moment in which something could be changed. Take the tag back
            // on a failed connect only if this call set it, never a mark a person already placed.
            let we_marked = a.bool_or("look_only", false)? && ctx.systems().look_first(&host, port, a.bool_or("for_now", false)?)?;
            let old = desk.get().link.take();
            match ctx.connect(&host, Some(port), id).await {
                Ok(r) => { drop(old); Ok(r) }
                Err(e) => { let _ = ctx.systems().look_undo(&host, we_marked); drop(old); Err(e) }
            }
        }
        "disconnect" => {
            let s = ctx.disconnect().await;
            desk.get().link = None;
            if ctx.is_connected() { return Err(AreaError::not_confirmed("The session is still open.")) }
            Ok(s)
        }
        "forget_system" => { let p = a.i64_or("port", 5021)? as u16; desk.get().forget(a.str("host")?, p) }
        "move_system" => { let p = a.i64_or("port", 5021)? as u16; desk.get().moved(a.str("host")?, p, a.str("to")?) }
        "account_status" => account::status(desk).await,
        "account_sign_in" => account::sign_in(desk, ctx, a.str("user")?, a.bool_or("keep", true)?).await,
        "account_certificate" => account::certificate(desk, ctx, a.str("user")?, a.bool_or("keep", true)?, a.bool_or("kept", false)?).await,
        "account_sign_out" => account::sign_out(desk, ctx).await,
        "account_systems" => account::systems(desk, ctx).await,
        "remote_add" => account::add(desk, a.str("id")?, a.opt_str("name")?.unwrap_or("")),
        "remote_remove" => account::remove(desk, a.str("id")?),
        "remote_connect" => { let id = identity(desk, &Args::new(json!({})), "", 0)?; account::open(desk, ctx, a.str("id")?, id, a.bool_or("look_only", false)?, a.bool_or("for_now", false)?).await }
        "themes" => Ok(desk.get().themes()),
        "theme_set" => desk.get().theme_set(&raw),
        "theme_rename" => desk.get().theme_rename(a.str("name")?, a.str("to")?),
        "theme_remove" => desk.get().theme_remove(a.str("name")?),
        "settings" => Ok(settings(desk)),
        "settings_set" => {
            {
                let mut d = desk.get();
                let mut k = d.keep.clone();
                for (n, at) in [("ask_backup", &mut k.ask_backup), ("scan", &mut k.scan), ("log_open", &mut k.log_open), ("demo", &mut k.demo)] { if let Some(v) = a.opt_bool(n)? { *at = v } }
                for (n, at) in [("cert", &mut k.cert), ("key", &mut k.key)] { if let Some(v) = a.opt_str(n)? { *at = v.trim().into() } }
                d.keep = k;
                d.changed();
            }
            Ok(settings(desk))
        }
        "commands" => Ok(json!(desk.get().commands.iter().map(|(id, title, off)| json!({ "id": id, "title": title, "off": off })).collect::<Vec<_>>())),
        "run" => {
            let id = a.str("id")?;
            let mut d = desk.get();
            match d.commands.iter().find(|c| c.0 == id) {
                None => Err(AreaError::not_found(format!("There is no command \"{id}\". Ask for \"commands\"."))),
                Some((_, _, Some(why))) => Err(AreaError::conflict(why.clone())),
                Some(_) => { d.wants.push(id.into()); if let Some(c) = &d.wake { c.request_repaint() } Ok(json!({ "started": id })) }
            }
        }
        "ai_prompt" => Ok(json!({ "text": crate::setup::prompt(&crate::setup::command()) })),
        "log_read" => { let f = filter(&a)?; Ok(entries(log().find(&f, a.i64_or("limit", 100)?.clamp(1, 2000) as usize))) }
        "log_follow" => {
            let f = filter(&a)?;
            let end = tokio::time::Instant::now() + Duration::from_secs_f64(a.f64("seconds").unwrap_or(20.0).clamp(0.0, 30.0));
            loop {
                let v = log().find(&f, 500);
                if !v.is_empty() || tokio::time::Instant::now() >= end { return Ok(entries(v)) }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        "log_errors" => {
            let all = log().find(&Filter { since: a.i64_or("since", 0)?.max(0) as u64, ..Default::default() }, log::KEEP);
            let mut groups: BTreeMap<(String, String, String), (u64, u64, u64)> = BTreeMap::new();
            for e in all.iter().filter(|e| e.level == Level::Error) { let g = groups.entry((e.area.clone(), e.op.clone(), e.text.clone())).or_default(); g.0 += e.count as u64; g.1 = e.seq; g.2 = e.cause }
            Ok(json!(groups.into_iter().map(|((area, op, text), (count, last, cause))| json!({ "area": area, "op": op, "text": text, "count": count, "last": last,
                "click": all.iter().find(|e| cause != 0 && e.cause == cause && e.source == Source::Ui).map(|e| format!("{} {}", e.op, e.text)) })).collect::<Vec<_>>()))
        }
        "log_mark" => { let text = a.str("text")?; Ok(json!({ "seq": log().push(log::Entry::new(Level::Info, Source::Mcp, "mark", text)) })) }
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}
fn settings(desk: &Shared) -> Value { let d = desk.get(); let k = &d.keep; json!({ "ask_backup": k.ask_backup, "scan": k.scan, "log_open": k.log_open, "demo": k.demo, "cert": k.cert, "key": k.key, "ai": k.ai, "ai_door": d.ai.door.as_ref().map(|r| r.is_ok()), "socket": door::path() }) }
fn filter(a: &Args) -> Result<Filter, AreaError> {
    let level = match a.opt_str("level")?.map(str::to_lowercase).as_deref() { None | Some("") | Some("debug") => None, Some("info") => Some(Level::Info), Some("warn" | "warning") => Some(Level::Warn), Some("error") => Some(Level::Error), Some(o) => return Err(AreaError::bad_request(format!("There is no level \"{o}\": debug, info, warn, error."))) };
    let source = match a.opt_str("source")?.map(str::to_lowercase).as_deref() { None | Some("") => None, Some("ui") => Some(Source::Ui), Some("op") => Some(Source::Op), Some("director") => Some(Source::Director), Some("mcp") => Some(Source::Mcp), Some("app") => Some(Source::App), Some(o) => return Err(AreaError::bad_request(format!("There is no source \"{o}\": ui, op, director, mcp, app."))) };
    Ok(Filter { since: a.i64_or("since", 0)?.max(0) as u64, level, source, area: a.opt_str("area")?.unwrap_or("").into(), text: a.opt_str("text")?.unwrap_or("").into() })
}
fn entries(v: Vec<log::Entry>) -> Value { json!({ "last": log().last(), "entries": v }) }

/// Why the search did not begin, in words.
fn not_searched(e: c4_core::Error) -> AreaError {
    match e {
        c4_core::Error::Io(e) if e.kind() == std::io::ErrorKind::AddrInUse => AreaError::conflict("Another program on this computer is already listening for controllers (perhaps Composer). Close it, or type the address."),
        c4_core::Error::Io(e) if no_network(&e) => AreaError::new(502, "network", "This computer is on no network. Check its cable or its Wi-Fi, then look again."),
        e if crate::start::kept_out(&e.to_string()) => AreaError::new(502, "network", "macOS does not let Composer look at the local network, or this Mac is not on one. Switch Composer on in System Settings > Privacy & Security > Local Network, then search again. Or type the address."),
        e => AreaError::new(502, "network", format!("The network could not be searched: {e}")),
    }
}
/// The system knows no way out of this computer: "No such device" (what Linux says to a search without any network) or
/// "Network is unreachable".
fn no_network(e: &std::io::Error) -> bool { cfg!(target_os = "linux") && e.raw_os_error() == Some(19) || e.kind() == std::io::ErrorKind::NetworkUnreachable }
/// Ask the network who is there. What a controller calls itself in its answer is not written down
/// anywhere, so devices of Control4 come first and the rest is still handed over.
async fn discover(desk: &Shared, seconds: f64) -> AreaResult {
    let all = c4_core::discovery::scan(Duration::from_secs_f64(seconds)).await.map_err(not_searched)?;
    let found: Vec<Value> = all.into_iter().map(|f| { let likely = is_controller(&f); let mut v = serde_json::to_value(f).unwrap_or_default(); v["likely"] = json!(likely); v }).collect();
    let mut d = desk.get();
    d.found = found.clone();
    if let Some(c) = &d.wake { c.request_repaint() }
    Ok(json!({ "found": found }))
}
pub fn is_controller(f: &c4_core::discovery::Found) -> bool {
    let low = |s: &str| s.to_lowercase();
    low(&f.manufacturer).contains("control4") && ["director", "controller", "ea1", "ea3", "ea5", "ca1", "ca10", "core", "hc"].iter().any(|w| low(&f.model).contains(w) || low(&f.device_type).contains(w) || low(&f.host).contains(w))
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "owner")]
    use super::*;

    /// What the window does to itself is no change of the project: no step, and no mark that something stays.
    #[test]
    fn nothing_of_the_window_itself_goes_into_the_undo_list() {
        for o in super::OPS {
            assert_eq!(area::c4_ctx::way(super::KEY, o.name), o.write.then_some(area::c4_ctx::Way::Here), "{}: write it down in c4-ctx/src/way.rs", o.name);
        }
        let wrong: Vec<_> = area::c4_ctx::ways().filter(|w| w.0 == super::KEY && !super::OPS.iter().any(|o| o.name == w.1)).collect();
        assert_eq!(wrong, [], "no longer in the program");
    }
    /// macOS lets each program look at the local network only when the person said yes.
    #[test]
    fn a_mac_that_keeps_the_program_off_the_local_network_says_where_to_allow_it() {
        let said = |e: std::io::Error| super::not_searched(c4_core::Error::Io(e)).message;
        let refused = || if cfg!(target_os = "macos") { std::io::Error::from_raw_os_error(65) } else { std::io::Error::other("No route to host (os error 65)") };
        let t = said(refused());
        assert!(t.contains("macOS does not let Composer") && t.contains("Privacy & Security > Local Network") && !t.contains("os error"), "{t}");
        let one = crate::start::advice(&c4_core::Error::Io(refused()).to_string());
        assert!(one.contains("the controller is on") && one.contains("Privacy & Security > Local Network"), "{one}");
        // The same on Linux is a cable or an address, and any other trouble stays as it was.
        assert!(!crate::start::advice("network error: No route to host (os error 113)").contains("macOS"));
        let none = if cfg!(target_os = "linux") { std::io::Error::from_raw_os_error(19) } else { std::io::ErrorKind::NetworkUnreachable.into() };
        assert_eq!(said(none), "This computer is on no network. Check its cable or its Wi-Fi, then look again.");
        assert_eq!(said(std::io::Error::other("something else")), "The network could not be searched: network error: something else");
    }

    #[cfg(feature = "owner")]
    #[test]
    fn owner_mode_opens_with_this_computers_own_certificate() {
        let t = tempfile::tempdir().unwrap();
        let settings = t.path().join("settings");
        std::fs::create_dir_all(&settings).unwrap();
        // `own()` is where the settings folder is: COMPOSER_CONFIG puts it somewhere of our own.
        // Safe here: this is the only test in the file that reads it.
        unsafe { std::env::set_var("COMPOSER_CONFIG", &settings) };
        let desk = Shared::default();
        let args = Args::new(json!({}));
        let at = |p: &std::path::Path| p.starts_with(area::c4_ctx::c4_core::identity::folder(&settings));
        // Off, and no dealer certificate anywhere: the program's own is what it can use.
        let off = identity(&desk, &args, "10.0.0.1", 5021).unwrap().expect("a certificate");
        assert!(at(&off.cert_path) && at(&off.key_path), "{}", off.cert_path.display());
        // On, with a path set that is not a good pair: it is passed over, and the program's own is used.
        {
            let mut d = desk.get();
            d.keep.owner = true;
            d.keep.cert = "/nothing/here.pem".into();
            d.keep.key = "/nothing/here.key".into();
        }
        let on = identity(&desk, &args, "10.0.0.1", 5021).unwrap().expect("a certificate");
        assert_eq!(on.cert_path, off.cert_path);
        // On, with a real certificate the person already has (for example one a jailbroken controller
        // already trusts): it is used in owner mode, instead of this computer's own.
        let other = crate::cert::identity_in(&t.path().join("other")).expect("a second certificate");
        {
            let mut d = desk.get();
            d.keep.cert = other.cert_path.display().to_string();
            d.keep.key = other.key_path.display().to_string();
        }
        let have = identity(&desk, &args, "10.0.0.1", 5021).unwrap().expect("a certificate");
        assert_eq!(have.cert_path, other.cert_path);
        assert_ne!(have.cert_path, off.cert_path);
        // Off again, with a real pair chosen: that pair is the one used.
        {
            let mut d = desk.get();
            d.keep.owner = false;
            d.keep.cert = off.cert_path.display().to_string();
            d.keep.key = off.key_path.display().to_string();
        }
        let dealer = identity(&desk, &args, "10.0.0.1", 5021).unwrap().expect("a certificate");
        assert_eq!(dealer.cert_path, off.cert_path);
        unsafe { std::env::remove_var("COMPOSER_CONFIG") };
    }
}
