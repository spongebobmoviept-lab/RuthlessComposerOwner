//! Where an AI on this computer joins the running program: MCP, one JSON message per line, through a
//! private socket that only this user can open. `composer-mcp` (or `c4-mcp`) carries the lines
//! between the AI and here, so everything runs in this session, with this log.
//!
//! What it may do is decided here, for every single call, by the switch in Help > Connect an AI.
use crate::desk::{Access, Client, Shared, now};
use area::log::{self, Entry, Level, Source, log};
use area::{AreaError, AreaResult, OpInfo, Ops, Value, json};
use std::path::PathBuf;
#[cfg(any(unix, windows))]
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// `$COMPOSER_SOCKET`, next to the settings of a second copy, or the user's own runtime folder.
#[cfg(not(windows))]
pub fn path() -> PathBuf {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    env("COMPOSER_SOCKET").or_else(|| env("COMPOSER_CONFIG").map(|d| d.join("ai.sock"))).unwrap_or_else(|| env("XDG_RUNTIME_DIR").unwrap_or_else(c4_core::place::state).join("c4composer").join("ai.sock"))
}
/// On Windows the door is a named pipe. Must match `c4_mcp::join::path` exactly, so the AI's `c4-mcp`
/// and this window meet: `$COMPOSER_SOCKET` as given, a per-`$COMPOSER_CONFIG` pipe for a second copy,
/// or one fixed name.
#[cfg(windows)]
pub fn path() -> PathBuf {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    if let Some(s) = env("COMPOSER_SOCKET") {
        return PathBuf::from(s);
    }
    match env("COMPOSER_CONFIG") {
        Some(cfg) => {
            let s = cfg.to_string_lossy();
            let mut h = 0xcbf2_9ce4_8422_2325u64;
            for b in s.bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            PathBuf::from(format!(r"\\.\pipe\c4composer-ai-{h:016x}"))
        }
        None => PathBuf::from(r"\\.\pipe\c4composer-ai"),
    }
}

/// A second start of the program says this instead of opening a second window. It is no call of an AI and changes nothing.
const UP: &str = "composer: come up";
/// Ask the window that is open to come up. False: nobody answered.
pub fn ask_up() -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    // On a thread of its own: a pipe of Windows has no time limit for reading.
    std::thread::spawn(move || { let _ = tx.send(up_at(&path()).unwrap_or(false)); });
    rx.recv_timeout(Duration::from_secs(2)).unwrap_or(false)
}
#[cfg(any(unix, windows))]
pub fn up_at(at: &std::path::Path) -> std::io::Result<bool> {
    use std::io::{Read, Write};
    #[cfg(unix)]
    let mut s = std::os::unix::net::UnixStream::connect(at)?;
    #[cfg(windows)]
    let mut s = std::fs::File::options().read(true).write(true).open(at)?;
    // Windows lets only the program that was just clicked bring a window to the front, unless that one allows it.
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" { fn AllowSetForegroundWindow(process: u32) -> i32; }
        unsafe { AllowSetForegroundWindow(u32::MAX) };
    }
    s.write_all(format!("{UP}\n").as_bytes())?;
    let mut b = [0; 3];
    s.read_exact(&mut b)?;
    Ok(&b == b"up\n")
}
#[cfg(not(any(unix, windows)))]
pub fn up_at(_: &std::path::Path) -> std::io::Result<bool> { Ok(false) }

/// The tools the window answers itself, because they are about what is on its screen: its ops, its log, its undo.
/// Every other tool is the one an AI has without a window (`c4_mcp`), run on the session that is open here.
pub const OWN: &[&str] = &["c4_status", "c4_areas", "c4_call", "c4_batch", "c4_changes", "c4_undo", "log_read", "log_follow", "log_errors", "log_mark"];
const ABOUT: &str = "This is the Composer the person has open: same session, same screen, same undo. The person sees what you do, and takes it back with Undo like something of their own. Before a change that matters, start a backup (tools/backup_start) and show the person what you will do.";
const OFF: &str = "The person has switched off AI access in Composer (Help > Connect an AI).";
fn access(a: Access) -> area::c4_ctx::AiAccess { match a { Access::Off => area::c4_ctx::AiAccess::Off, Access::Look => area::c4_ctx::AiAccess::Look, Access::Change => area::c4_ctx::AiAccess::Change } }

/// Removes, overwrites or restarts: only with a yes.
fn heavy(area: &str, op: &OpInfo) -> bool { op.write && (["remove", "delete", "clear", "restore", "reboot", "restart", "overwrite", "reset", "replace", "disconnect", "unbind", "execute", "sign_out"].iter().any(|w| op.name.contains(w)) || (area, op.name) == ("tools", "call") || op.summary.contains("annot be undone")) }

/// One caller.
pub struct Guest {
    pub desk: Shared, pub ops: Ops, pub name: String, pub id: u64,
    /// The server an AI has without a window, on this window's session: the same list of tools, and the ones the
    /// window does not answer itself. `None` on a recording.
    pub twin: Option<std::sync::Arc<c4_mcp::Server>>,
    /// What it could do when it was last told its tools.
    pub told: Option<Access>,
}
impl Guest {
    fn come_up(&self) {
        let Some(c) = self.desk.get().wake.clone() else { return };
        for v in [egui::ViewportCommand::Visible(true), egui::ViewportCommand::Minimized(false), egui::ViewportCommand::Focus] { c.send_viewport_cmd_to(egui::ViewportId::ROOT, v) }
        // There the window library cannot bring a window up: the desktop is asked to mark it.
        if kit::files::wayland() { c.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational)) }
        c.request_repaint_of(egui::ViewportId::ROOT);
        log().push(Entry::new(Level::Info, Source::App, "start", "The program was started a second time: this window came up instead."));
    }
    pub fn new(desk: Shared, ops: Ops, id: u64) -> Guest {
        // An answer is cut once, in `message`, where the whole length is known: a twin that cuts too would give its cut as the whole.
        let twin = ops.program().map(|p| c4_mcp::Server::for_program(p, c4_mcp::Options { max_chars: usize::MAX, ..Default::default() }));
        Guest { desk, ops, name: "An AI".into(), id, twin, told: None }
    }
    /// The switch of the window, also for the twin: it asks the session, and the session is told here before every call.
    fn now(&self) -> Access { let a = self.desk.get().keep.ai; if let Some(c) = self.ops.session() { c.force_ai_access(access(a)) } a }
    /// The tools as this AI is shown them now.
    fn list(&self) -> Value { match &self.twin { Some(t) => { self.now(); t.tool_list() } None => c4_mcp::everyday_tools(access(self.desk.get().keep.ai)) } }
    fn far(&self) -> Result<area::Far, AreaError> { self.desk.get().ai.undo.clone().ok_or(AreaError::conflict("The window is still starting. Try again in a moment.")) }
    /// What an AI just changed is in the window's undo list one frame later: wait for that frame, so that the list an
    /// AI reads right after its change has the change in it.
    async fn settled(&self) {
        for _ in 0..200 {
            { let d = self.desk.get(); if d.ai.made.is_empty() { return } if let Some(c) = &d.wake { c.request_repaint() } }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    fn undo_list(&self) -> AreaResult { let (undo, redo, busy) = self.far()?.titles(); let cut = |v: Vec<String>| v.into_iter().take(100).collect::<Vec<_>>(); Ok(json!({ "undo": cut(undo), "redo": cut(redo), "busy": busy })) }
    /// Undo or redo the way the person does it: in the window, as one of its frames. The answer is what the person reads.
    async fn undo(&self, a: &Value) -> AreaResult {
        let yes = |k: &str| a[k].as_bool().unwrap_or(false);
        self.settled().await;
        if yes("list") { return self.undo_list() }
        if self.now() != Access::Change { return Err(AreaError::new(403, "look_only", "You may only look, and Undo changes something. The person can allow changes in Composer under Help > Connect an AI.")) }
        let far = self.far()?;
        let (done, undone, _) = far.titles();
        let (redo, older) = (yes("redo"), yes("older"));
        let marks = if redo { 0 } else { far.marks() };
        if marks > 0 && !older {
            let below = done.get(marks).map_or("There is no other change in the list.".to_string(), |t| format!("The change before that is \"{t}\". Ask the person if that one shall be taken back all the same, and only then call again with older: true."));
            return Err(AreaError::new(409, "cannot_undo", format!("Nothing was changed. The last change stays: {}. {below}", done[..marks].join("; "))));
        }
        let Some(title) = (if redo { undone.first() } else { done.get(marks) }).cloned() else { return Err(AreaError::conflict(if redo { "There is nothing to do again." } else { "There is nothing to undo." })) };
        if !self.desk.get().ai.titles.contains(&title) && !yes("confirm") { return Err(AreaError::new(409, "confirm", format!("Nothing was changed. The person made the last change (\"{title}\"). Ask them, then call again with confirm: true."))) }
        let asked = far.ask(!redo, older);
        log().push(Entry::new(Level::Info, Source::Mcp, "call", &format!("{}: {} \"{title}\"", self.name, if redo { "redo" } else { "undo" })));
        let end = std::time::Instant::now() + Duration::from_secs(150);
        loop {
            if let Some(c) = &self.desk.get().wake { c.request_repaint() }
            match asked.try_recv() {
                Ok(Ok(said)) => return Ok(json!({ if redo { "done_again" } else { "undone" }: title, "said": said })),
                Ok(Err(said)) => return Err(AreaError::conflict(said)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return Err(AreaError::conflict("The window was closed before it was done. Look before you try again.")),
                Err(_) if std::time::Instant::now() > end => return Err(AreaError::new(504, "timeout", "The window did not get to it in time. It may still happen: read the undo list before you try again.")),
                Err(_) => tokio::time::sleep(Duration::from_millis(15)).await,
            }
        }
    }
    /// A tool the window does not answer itself: the one an AI has without a window, on this session.
    async fn other(&self, name: &str, a: &Value) -> (String, bool) {
        let Some(t) = &self.twin else { return (format!("There is no tool \"{name}\" here."), true) };
        if self.now() == Access::Off { return (OFF.into(), true) }
        let Some(tool) = t.tool(name) else { return (format!("There is no tool \"{name}\". Look for what you need with c4_areas."), true) };
        let changes = matches!(tool.class, c4_mcp::Class::Control | c4_mcp::Class::Write);
        let seq = { log::new_cause(); let n = log().push(Entry::new(Level::Info, Source::Mcp, "call", &format!("{}: {name} {}", self.name, log::redact_json(a)))); log::no_cause(); n };
        let r = t.call_tool(name, a.clone()).await;
        let _ = seq;
        // What the window keeps of the project may be old now, whatever came of it.
        if changes && !a["dry_run"].as_bool().unwrap_or(false) { self.ops.changed("") }
        // The list of this window is the one there is: what the tool noted goes there.
        let made = self.ops.session().map(|c| c.undo().hand_over()).unwrap_or_default();
        let mut d = self.desk.get();
        for s in made {
            let calls = |l: Vec<area::c4_ctx::Call>| l.into_iter().map(|c| area::Call::new(&c.area, &c.op, c.args)).collect::<Vec<_>>();
            let title = format!("{} ({})", s.title, self.name);
            d.ai.add(if s.is_mark() { area::Step::mark(&title, &s.stays.join("; ")) } else { area::Step { title, back: calls(s.back), again: calls(s.again) } })
        }
        d.ai.calls += 1;
        d.ai.last = Some((now(), self.name.clone(), name.to_string(), r.is_ok()));
        if let Some(c) = &d.wake { c.request_repaint() }
        drop(d);
        match r {
            Ok(text) => (text, false),
            Err(e) => { log().push(Entry::new(Level::Warn, Source::Mcp, name, &format!("{} [{}]", e.message, e.code))); (match &e.detail { Some(d) => format!("{} [{}]\n{d}", e.message, e.code), None => format!("{} [{}]", e.message, e.code) }, true) }
        }
    }
    fn op(&self, area: &str, op: &str) -> Result<OpInfo, AreaError> {
        let list = self.ops.list();
        let Some((_, all)) = list.iter().find(|(k, _)| *k == area) else { let mut k: Vec<_> = list.iter().map(|l| l.0).collect(); k.dedup(); return Err(AreaError::not_found(format!("There is no area \"{area}\". There are: {}.", k.join(", ")))) };
        all.iter().find(|o| o.name == op).copied().ok_or_else(|| AreaError::not_found(format!("The area \"{area}\" has no action \"{op}\". Look for it with c4_areas.")))
    }
    /// The one place where an AI's call is allowed or refused.
    fn may(&self, area: &str, op: &OpInfo, confirm: bool, dry: bool) -> Result<(), AreaError> {
        let access = self.desk.get().keep.ai;
        if access == Access::Off { return Err(AreaError::new(403, "off", OFF)) }
        // Lifting a protection, giving an AI more, typing a password: never an AI's call, whatever it may do.
        if op.person { return Err(AreaError::new(403, "person_only", format!("Only a person can do this, in the program: {}.", op.summary.trim_end_matches('.')))) }
        if op.write && access == Access::Look && !dry { return Err(AreaError::new(403, "look_only", format!("You may only look. \"{area}/{}\" changes something: {}. The person can allow changes in Composer under Help > Connect an AI.", op.name, op.summary))) }
        if heavy(area, op) && !confirm && !dry { return Err(AreaError::new(409, "confirm", format!("This needs a yes from the person: {}. Tell them what will be lost, then call again with confirm: true.", op.summary))) }
        Ok(())
    }
    async fn call(&self, area: &str, op: &str, mut args: Value, confirm: bool, dry: bool) -> AreaResult {
        let info = self.op(area, op)?;
        if args.is_null() { args = json!({}) }
        if !args.is_object() { return Err(AreaError::bad_request("\"args\" is an object, like { \"id\": 12 }.")) }
        self.may(area, &info, confirm, dry)?;
        // The undo of this window is the one list there is; the session's own stays empty here.
        if (area, op) == ("session", "undo_list") { self.settled().await; return self.undo_list() }
        if dry && info.write { return Ok(json!({ "dry_run": true, "would_run": format!("{area}/{op}"), "args": args, "does": info.summary, "takes": info.args, "allowed": self.may(area, &info, true, false).is_ok(), "needs_confirm": heavy(area, &info) })) }
        if confirm && info.args.contains("confirm") && args.get("confirm").is_none() { args["confirm"] = json!(true) }
        let again = area::Call::new(area, op, args.clone());
        // The op starts on this thread, so that everything it causes carries this call's number.
        let mut job = { log::new_cause(); log().push(Entry::new(Level::Info, Source::Mcp, "call", &format!("{}: {area}/{op} {}", self.name, log::redact_json(&args))).area(area)); let j = self.ops.run_as(area, op, args, "ai"); log::no_cause(); j };
        let r = loop { if let Some(r) = job.take() { break r } tokio::time::sleep(Duration::from_millis(4)).await };
        let mut d = self.desk.get();
        d.ai.calls += 1;
        d.ai.last = Some((now(), self.name.clone(), format!("{area}/{op}"), r.is_ok()));
        if info.write {
            let title = title(&self.ops, area, op, &again.args, &r);
            // What was done before it stopped can be taken back too.
            let (undo, half) = match &r { Ok(v) => (&v["undo"], ""), Err(e) => (e.detail.as_ref().map_or(&Value::Null, |d| &d["undo"]), "unfinished: ") };
            let back: Vec<area::Call> = undo.as_array().into_iter().flatten().filter_map(|c| Some(area::Call::new(c["area"].as_str().unwrap_or(area), c["op"].as_str()?, c["args"].clone()))).collect();
            let title = format!("{half}{title} ({})", self.name);
            if !back.is_empty() { d.ai.add(area::Step { title, back, again: vec![again] }) }
            else if let Ok(v) = &r && let Some(why) = v["no_undo"].as_str() { d.ai.add(area::Step::mark(&title, why)) }
        }
        if let Some(c) = &d.wake { c.request_repaint() }
        r.map(|v| log::redact_json(&v))
    }
    fn find(&self, words: &str, area: &str, limit: usize) -> Value {
        let mut list = self.ops.list();
        list.sort_by_key(|l| l.0);
        list.dedup_by_key(|l| l.0);
        if words.trim().is_empty() && area.is_empty() { return json!({ "areas": list.iter().map(|(k, o)| json!({ "area": k, "actions": o.len() })).collect::<Vec<_>>() }) }
        let words: Vec<String> = words.to_lowercase().split_whitespace().map(str::to_string).collect();
        let mut hits: Vec<(usize, Value)> = vec![];
        for (k, ops) in list.iter().filter(|(k, _)| area.is_empty() || *k == area) { for o in ops.iter() {
            let (name, all) = (o.name.replace('_', " "), format!("{k} {} {}", o.name.replace('_', " "), o.summary).to_lowercase());
            let n = words.iter().filter(|w| all.contains(w.as_str())).count();
            if n < words.len().div_ceil(2) { continue }
            let kind = if heavy(k, o) { "needs confirm" } else if o.write { "changes" } else { "reads" };
            hits.push((n * 3 + words.iter().filter(|w| name.contains(w.as_str())).count(), json!({ "area": k, "op": o.name, "does": o.summary, "args": o.args, "kind": kind })));
        } }
        // The tools that are called by their own name, as an AI without a window finds them.
        if area.is_empty() && let Some(t) = &self.twin { self.now(); for tool in t.offered_tools() {
            let (name, all) = (tool.name.replace('_', " "), format!("{} {} {}", tool.name.replace('_', " "), tool.title, tool.description).to_lowercase());
            let n = words.iter().filter(|w| all.contains(w.as_str())).count();
            if n < words.len().div_ceil(2) { continue }
            hits.push((n * 3 + words.iter().filter(|w| name.contains(w.as_str())).count(), json!({ "tool": tool.name, "does": tool.title, "kind": tool.class.word(), "args": tool.params.iter().map(|p| format!("{}{}: {}", p.name, if p.required { "" } else { "?" }, p.ty)).collect::<Vec<_>>().join(", ") })));
        } }
        hits.sort_by_key(|h| std::cmp::Reverse(h.0));
        let more = hits.len().saturating_sub(limit);
        json!({ "actions": hits.into_iter().take(limit).map(|h| h.1).collect::<Vec<_>>(), "more": more })
    }
    pub async fn tool(&self, name: &str, a: &Value) -> AreaResult {
        let s = |k: &str| a[k].as_str().unwrap_or("");
        let yes = |k: &str| a[k].as_bool().unwrap_or(false);
        let n = |k: &str, or: u64| a[k].as_u64().unwrap_or(or) as usize;
        if self.now() == Access::Off { return Err(AreaError::new(403, "off", OFF)) }
        match name {
            "c4_status" => {
                let mut v = self.call("shell", "status", json!({}), false, false).await?;
                let may = match self.desk.get().keep.ai { Access::Change => "look and change", _ => "look only" };
                v["you_may"] = json!(may);
                let mut areas: Vec<&str> = self.ops.list().iter().map(|l| l.0).collect();
                areas.sort();
                areas.dedup();
                v["server"] = json!({ "name": "composer", "version": env!("CARGO_PKG_VERSION"), "inside_the_program": true, "you_may": may, "tools": self.twin.as_ref().map_or(OWN.len(), |t| t.offered_tools().count()), "areas": areas });
                Ok(v)
            }
            "c4_changes" => {
                let c = self.ops.session().ok_or(AreaError::not_connected("This is a recorded session: nothing changes in it."))?;
                Ok(c.changes().since(a["since"].as_str(), yes("values"), a["limit"].as_u64().unwrap_or(200).clamp(1, 5000) as usize))
            }
            "c4_undo" => self.undo(a).await,
            "c4_areas" => Ok(self.find(s("find"), s("area"), n("limit", 25))),
            "c4_call" => {
                let r = self.call(s("area"), s("op"), a["args"].clone(), yes("confirm"), yes("dry_run")).await?;
                // A list, or text with commas: without a window the same tool takes text.
                let fields: Vec<&str> = match &a["fields"] { Value::Array(f) => f.iter().filter_map(Value::as_str).collect(), f => f.as_str().unwrap_or("").split(',').collect() };
                let fields: Vec<&str> = fields.into_iter().map(str::trim).filter(|f| !f.is_empty()).collect();
                Ok(shorten(r, &fields, &s("filter").to_lowercase(), n("limit", u64::MAX)))
            }
            "c4_batch" => {
                let steps = a["steps"].as_array().filter(|s| !s.is_empty()).ok_or(AreaError::bad_request("\"steps\" is a list of { area, op, args }."))?;
                // Everything is checked before the first step runs.
                for (i, st) in steps.iter().enumerate() { let (k, o) = (st["area"].as_str().unwrap_or(""), st["op"].as_str().unwrap_or("")); let info = self.op(k, o).and_then(|o| self.may(k, &o, yes("confirm"), yes("dry_run"))); info.map_err(|e| AreaError::new(e.status, e.code, format!("Nothing was done. Step {}: {}", i + 1, e.message)))? }
                let mut done: Vec<Value> = vec![];
                for (i, st) in steps.iter().enumerate() {
                    let args = if yes("dry_run") { Ok(st["args"].clone()) } else { fill(&st["args"], &done) };
                    let r = match args { Ok(v) => self.call(st["area"].as_str().unwrap_or(""), st["op"].as_str().unwrap_or(""), v, yes("confirm"), yes("dry_run")).await, Err(e) => Err(AreaError::bad_request(e)) };
                    match r { Ok(v) => done.push(v), Err(e) => return Ok(json!({ "ok": false, "done": done.len(), "of": steps.len(), "failed_step": i + 1, "error": e.message, "results": done })) }
                }
                Ok(json!({ "ok": true, "done": done.len(), "results": done }))
            }
            "log_read" | "log_follow" | "log_errors" | "log_mark" => { let mut v = crate::ops::run(&self.desk, name, a.clone(), &area::Ctx::new(Default::default())).await?; v = log::redact_json(&v); Ok(v) }
            _ => Err(AreaError::not_found(format!("There is no tool \"{name}\"."))),
        }
    }
    /// One message in, at most one out.
    pub async fn message(&mut self, line: &str) -> Option<String> {
        let reply = |id: &Value, r: Value| Some(json!({ "jsonrpc": "2.0", "id": id, "result": r }).to_string());
        let Ok(m) = serde_json::from_str::<Value>(line) else { return Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "That was not JSON." } }).to_string()) };
        let (id, p) = (m.get("id").cloned()?, &m["params"]);
        match m["method"].as_str().unwrap_or("") {
            "initialize" => {
                let c = &p["clientInfo"];
                self.name = c["title"].as_str().or(c["name"].as_str()).unwrap_or("An AI").chars().filter(|c| !c.is_control()).take(40).collect();
                let mut d = self.desk.get();
                d.ai.clients.retain(|c| c.id != self.id);
                d.ai.clients.push(Client { id: self.id, name: self.name.clone(), since: now() });
                if let Some(c) = &d.wake { c.request_repaint() }
                log().push(Entry::new(Level::Info, Source::Mcp, "joined", &self.name));
                drop(d);
                // The same words an AI reads without a window, then what is different here.
                let about = match &self.twin { Some(t) => { self.now(); format!("{}\n{ABOUT}", t.instructions()) } None => ABOUT.to_string() };
                self.told = Some(self.desk.get().keep.ai);
                reply(&id, json!({ "protocolVersion": p["protocolVersion"].as_str().unwrap_or("2025-06-18"), "capabilities": { "tools": { "listChanged": true } }, "serverInfo": { "name": "composer", "version": env!("CARGO_PKG_VERSION") }, "instructions": about }))
            }
            "ping" => reply(&id, json!({})),
            "tools/list" => { self.told = Some(self.desk.get().keep.ai); reply(&id, json!({ "tools": self.list() })) }
            "tools/call" => {
                let name = p["name"].as_str().unwrap_or("");
                let (mut text, bad) = if OWN.contains(&name) { match self.tool(name, &p["arguments"]).await { Ok(v) => (v.to_string(), false), Err(e) => (e.message, true) } } else { self.other(name, &p["arguments"]).await };
                if text.len() > 80_000 { let all = text.len(); let mut n = 80_000; while !text.is_char_boundary(n) { n -= 1 } text.truncate(n); text += &format!("\n[cut: the first 80000 of {all} characters. Ask for less with fields, filter or limit.]"); }
                let said = reply(&id, json!({ "content": [{ "type": "text", "text": text }], "isError": bad }));
                // The person moved the switch since this AI was told its tools: the list is another one now.
                let may = self.desk.get().keep.ai;
                if self.told.is_some_and(|t| t != may) { self.told = Some(may); return said.map(|s| format!("{s}\n{}", json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" }))) }
                said
            }
            _ => Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "This server does not know that request." } }).to_string()),
        }
    }
}
/// What the undo list calls a change of an AI, in the same form as one of the person: "rename Fireplace to Hearth".
fn title(ops: &Ops, area: &str, op: &str, args: &Value, r: &AreaResult) -> String {
    let undo = match r { Ok(v) => &v["undo"], Err(e) => e.detail.as_ref().map_or(&Value::Null, |d| &d["undo"]) };
    let was = undo.as_array().into_iter().flatten().find(|c| c["op"] == op).map_or(&Value::Null, |c| &c["args"]);
    let answer = r.as_ref().map_or(&Value::Null, |v| v);
    let text = |v: &Value| match v { Value::String(s) => s.trim().chars().take(60).collect(), Value::Number(n) => n.to_string(), Value::Bool(b) => if *b { "on".into() } else { "off".to_string() }, _ => String::new() };
    // The name of an item, from the tree as this program has it. An "id" is one of the tree only where the tree is changed.
    let id = ["item_id", "device_id", "room_id", "item", "device", "room"].iter().find_map(|k| args[*k].as_i64()).or_else(|| args["id"].as_i64().filter(|_| area == "system"));
    let item = id.and_then(|id| ops.read::<Value>("system", "tree", json!({})).value.and_then(|t| named(&t, id))).unwrap_or_default();
    let verb = op.replace('_', " ");
    if op.split('_').any(|w| w == "rename") {
        let (old, new) = (text(&was["name"]), text(&args["name"]));
        return area::said("rename", if old.is_empty() { &item } else { &old }, "", &new);
    }
    // "set_property" of a device, with what it was and became.
    let what = ["property", "variable", "setting", "key"].iter().map(|k| text(&args[*k])).find(|t| !t.is_empty()).unwrap_or_default();
    let (old, new) = (text(&was["value"]), text(&args["value"]));
    if !new.is_empty() && !(what.is_empty() && item.is_empty()) {
        let thing = match (what.is_empty(), item.is_empty()) { (false, false) => format!("{what} of {item}"), (false, true) => what, _ => item };
        return area::said("change", &thing, &old, &new);
    }
    let thing = [text(&args["name"]), item, text(&answer["name"])].into_iter().find(|t| !t.is_empty()).unwrap_or_default();
    area::said(&verb, &thing, "", "")
}
/// The name of an item in the tree of the project.
fn named(v: &Value, id: i64) -> Option<String> {
    match v {
        Value::Array(a) => a.iter().find_map(|v| named(v, id)),
        Value::Object(o) => if o.get("id").and_then(Value::as_i64) == Some(id) && let Some(n) = o.get("name").and_then(Value::as_str) { Some(n.to_string()) } else { o.values().filter(|v| v.is_array() || v.is_object()).find_map(|v| named(v, id)) },
        _ => None,
    }
}
/// The tools as an AI is shown them before it has joined a window: the list of the server it has without one, for
/// an AI that may look.
pub fn tools() -> Value { c4_mcp::everyday_tools(area::c4_ctx::AiAccess::Look) }
/// `"$2.items.0.id"` becomes that value from the result of step 2.
fn fill(v: &Value, done: &[Value]) -> Result<Value, String> {
    Ok(match v {
        Value::String(s) if s.starts_with('$') && s[1..].starts_with(|c: char| c.is_ascii_digit()) => {
            let mut p = s[1..].split('.');
            let n: usize = p.next().and_then(|n| n.parse().ok()).ok_or(format!("\"{s}\" is not a step number."))?;
            let mut at = n.checked_sub(1).and_then(|i| done.get(i)).ok_or(format!("\"{s}\": step {n} has no result yet."))?;
            for k in p { at = k.parse::<usize>().ok().and_then(|i| at.get(i)).or_else(|| at.get(k)).ok_or(format!("\"{s}\": the result of step {n} has no \"{k}\"."))? }
            at.clone()
        }
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| Ok((k.clone(), fill(v, done)?))).collect::<Result<_, String>>()?),
        Value::Array(a) => Value::Array(a.iter().map(|v| fill(v, done)).collect::<Result<_, String>>()?),
        v => v.clone(),
    })
}
/// Lists with only the wanted fields, the entries that match, and not more than asked for.
fn shorten(v: Value, fields: &[&str], filter: &str, limit: usize) -> Value {
    match v {
        Value::Array(a) => {
            let all = a.len();
            let mut out: Vec<Value> = a.into_iter().filter(|v| filter.is_empty() || v.to_string().to_lowercase().contains(filter)).map(|v| match v {
                Value::Object(o) if !fields.is_empty() => Value::Object(o.into_iter().filter(|(k, v)| fields.contains(&k.as_str()) || v.as_array().is_some_and(|a| a.first().is_some_and(Value::is_object))).map(|(k, v)| (k, shorten(v, fields, filter, limit))).collect()),
                v => shorten(v, fields, filter, limit),
            }).collect();
            if out.len() > limit { let n = out.len(); out.truncate(limit); out.push(json!(format!("[{} more of {all}]", n - limit))) }
            Value::Array(out)
        }
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, shorten(v, fields, filter, limit))).collect()),
        v => v,
    }
}

#[cfg(any(unix, windows))]
static NEXT: AtomicU64 = AtomicU64::new(1);
/// Open the door and keep it open until told to stop.
#[cfg(unix)]
pub async fn serve(desk: Shared, ops: Ops, mut stop: tokio::sync::watch::Receiver<bool>) {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let at = path();
    let open = async {
        let dir = at.parent().ok_or("no folder")?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        if std::env::var_os("COMPOSER_SOCKET").is_none() && std::env::var_os("COMPOSER_CONFIG").is_none() { std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())? }
        if at.exists() {
            if tokio::net::UnixStream::connect(&at).await.is_ok() { return Err("Another Composer window is open and answers the AI.".to_string()) }
            // Left behind by a window that was killed.
            std::fs::remove_file(&at).map_err(|e| e.to_string())?;
        }
        let l = tokio::net::UnixListener::bind(&at).map_err(|e| e.to_string())?;
        std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
        Ok(l)
    }.await;
    let l = match open { Ok(l) => { desk.get().ai.door = Some(Ok(at.clone())); l } Err(e) => { log().push(Entry::new(Level::Warn, Source::Mcp, "door", &e)); desk.get().ai.door = Some(Err(e)); return } };
    let mine = std::fs::metadata(&at).map(|m| m.ino()).ok();
    loop {
        let s = tokio::select! { r = l.accept() => match r { Ok((s, _)) => s, Err(_) => { tokio::time::sleep(Duration::from_millis(200)).await; continue } }, _ = stop.changed() => break };
        let (desk, ops, mut stop) = (desk.clone(), ops.clone(), stop.clone());
        tokio::spawn(async move {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let mut g = Guest::new(desk.clone(), ops, id);
            tokio::select! { _ = talk(s, &mut g) => {}, _ = stop.changed() => {} }
            let mut d = desk.get();
            if d.ai.clients.iter().any(|c| c.id == id) { d.ai.clients.retain(|c| c.id != id); log().push(Entry::new(Level::Info, Source::Mcp, "left", &g.name)); }
            if let Some(c) = &d.wake { c.request_repaint() }
        });
    }
    // Only our own socket: a newer window may have put its own there.
    if std::fs::metadata(&at).map(|m| m.ino()).ok() == mine { let _ = std::fs::remove_file(&at); }
    desk.get().ai.door = None;
}
#[cfg(unix)]
async fn talk(s: tokio::net::UnixStream, g: &mut Guest) -> std::io::Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let (r, mut w) = s.into_split();
    let mut r = BufReader::new(r);
    loop {
        let mut line = Vec::new();
        if (&mut r).take(16 << 20).read_until(b'\n', &mut line).await? == 0 { return Ok(()) }
        let line = String::from_utf8_lossy(&line);
        if line.trim().is_empty() { continue }
        if line.trim() == UP { g.come_up(); w.write_all(b"up\n").await?; continue }
        if let Some(a) = g.message(line.trim()).await { w.write_all(a.as_bytes()).await?; w.write_all(b"\n").await? }
    }
}
/// Open the door and keep it open until told to stop. On Windows the door is a named pipe: one server
/// instance waits for a client, and when one connects a fresh instance is made for the next, so many
/// AIs can be joined at once — the same shape as the unix listener above.
#[cfg(windows)]
pub async fn serve(desk: Shared, ops: Ops, mut stop: tokio::sync::watch::Receiver<bool>) {
    use tokio::net::windows::named_pipe::ServerOptions;
    let at = path();
    let name = at.clone().into_os_string();
    // `reject_remote_clients` keeps the pipe off the network (no SMB reach); `first_pipe_instance`
    // makes this fail if another window already holds the pipe.
    let first = ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true).create(&name);
    let mut server = match first {
        Ok(s) => s,
        Err(e) => {
            // Almost always: another Composer window already answers the AI.
            let msg = match e.raw_os_error() {
                Some(5) | Some(231) | Some(183) => "Another Composer window is open and answers the AI.".to_string(),
                _ => e.to_string(),
            };
            log().push(Entry::new(Level::Warn, Source::Mcp, "door", &msg));
            desk.get().ai.door = Some(Err(msg));
            return;
        }
    };
    desk.get().ai.door = Some(Ok(at.clone()));
    loop {
        tokio::select! {
            r = server.connect() => if r.is_err() { tokio::time::sleep(Duration::from_millis(200)).await; continue },
            _ = stop.changed() => break,
        }
        // Hand off the connected instance; stand up the next one for the following client.
        let connected = match ServerOptions::new().reject_remote_clients(true).create(&name) {
            Ok(next) => std::mem::replace(&mut server, next),
            Err(e) => { log().push(Entry::new(Level::Warn, Source::Mcp, "door", &e.to_string())); break }
        };
        let (desk, ops, mut stop) = (desk.clone(), ops.clone(), stop.clone());
        tokio::spawn(async move {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let mut g = Guest::new(desk.clone(), ops, id);
            tokio::select! { _ = talk_pipe(connected, &mut g) => {}, _ = stop.changed() => {} }
            let mut d = desk.get();
            if d.ai.clients.iter().any(|c| c.id == id) { d.ai.clients.retain(|c| c.id != id); log().push(Entry::new(Level::Info, Source::Mcp, "left", &g.name)); }
            if let Some(c) = &d.wake { c.request_repaint() }
        });
    }
    desk.get().ai.door = None;
}
#[cfg(windows)]
async fn talk_pipe(s: tokio::net::windows::named_pipe::NamedPipeServer, g: &mut Guest) -> std::io::Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let (r, mut w) = tokio::io::split(s);
    let mut r = BufReader::new(r);
    loop {
        let mut line = Vec::new();
        if (&mut r).take(16 << 20).read_until(b'\n', &mut line).await? == 0 { return Ok(()) }
        let line = String::from_utf8_lossy(&line);
        if line.trim().is_empty() { continue }
        if line.trim() == UP { g.come_up(); w.write_all(b"up\n").await?; continue }
        if let Some(a) = g.message(line.trim()).await { w.write_all(a.as_bytes()).await?; w.write_all(b"\n").await? }
    }
}
/// Joining an AI is not built for this kind of computer.
#[cfg(not(any(unix, windows)))]
pub async fn serve(desk: Shared, _: Ops, _: tokio::sync::watch::Receiver<bool>) { desk.get().ai.door = Some(Err("Joining an AI is not built for this kind of computer yet.".into())) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn later_steps_use_earlier_results() {
        let done = [json!({ "id": 7 }), json!({ "items": [{ "id": 9 }] })];
        assert_eq!(fill(&json!({ "id": "$1.id", "x": ["$2.items.0.id"], "price": "$5 off" }), &done[..]).unwrap_err(), "\"$5 off\" is not a step number.");
        assert_eq!(fill(&json!({ "id": "$1.id", "x": ["$2.items.0.id"], "text": "$HOME" }), &done).unwrap(), json!({ "id": 7, "x": [9], "text": "$HOME" }));
        assert!(fill(&json!("$3.id"), &done).is_err() && fill(&json!("$1.name"), &done).is_err());
    }
    #[test]
    fn long_lists_get_short() {
        let v = json!({ "items": [{ "id": 1, "name": "Lamp", "file": "x" }, { "id": 2, "name": "Shade", "file": "y" }, { "id": 3, "name": "Lamp 2", "file": "z" }] });
        assert_eq!(shorten(v.clone(), &["id"], "lamp", 9), json!({ "items": [{ "id": 1 }, { "id": 3 }] }));
        assert_eq!(shorten(v, &["id"], "", 1), json!({ "items": [{ "id": 1 }, "[2 more of 3]"] }));
    }
}
