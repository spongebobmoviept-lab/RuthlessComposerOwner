//! Everything around the areas: start screen, account, settings and themes, live log, command
//! palette, Demo Mode, Connect an AI.
//!
//! * `desk.rs`: what is known and remembered; `ops.rs`: the same things as ops, for an AI.
//! * `themes.rs`: colours. `veil.rs`: blends and Demo Mode, on the finished picture.
//! * `account.rs`: sign-in and remote systems. `door.rs`, `setup.rs`: how an AI joins.
//! * `start.rs`, `settings.rs`, `windows.rs`, `livelog.rs`: what is on screen.
mod account;
pub use account::take_file;
mod cert;
pub mod composer_words;
pub mod desk;
pub mod door;
mod houses;
mod livelog;
pub mod ops;
mod palette;
mod proof;
mod settings;
pub mod setup;
mod signins;
mod start;
pub mod themes;
mod veil;
mod windows;

use area::log::{Entry, Level, Source, log};
use area::{Command, Cx, Jobs, Module, Msg, Shell, Value, json, op_set};
use desk::Access;
use egui::{Context, Key, Modifiers, Ui};
use kit::theme::{Density, Preset};
use kit::{Icon, colors, controls, sizes};
use settings::Tab;
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub fn module() -> Module { module_with(desk::Shared::default()) }
/// With its own memory, for tests.
pub fn module_with(desk: desk::Shared) -> Module {
    // The ops of the session itself (look only, what changed, the project as a file): an AI that joins the window
    // finds them under the same names as without one.
    use area::c4_ctx::session;
    Module::new().shell(Parts::new(desk)).ops(op_set!(ops)).ops(op_set!(c4_area_tools)).ops(op_set!(session))
        // The AI of every page, and where a place is: no page owns them.
        .ops(op_set!(c4_ai)).ops(op_set!(c4_place))
}

/// What a running call is for.
pub(crate) enum Todo { Connect(Goal), Disconnect(After), Discover, SignIn, Certificate, SignOut, Systems, RemoteAdd, Backup, Progress, Copy, Mark(bool), Navigators, PullExtras, /** Is the plan of this name newer on the system? */ PlanNewer(String), #[cfg(feature = "owner")] Patch(&'static str), /** What answers at the address that did not work. */ Check(String), /** A press on the page of the AI. */ Ai(&'static str), /** The sign-in of a device. */ Forget }
/// A system that somebody wants to open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Goal { /** Through the account: `host` is the controller id then. */ pub remote: bool, pub host: String, pub port: u16, pub cert: String, pub key: String, /** As the dealer knows it. Empty: a new address. */ pub name: String, /** The controller's own id from the last time. Empty: not known. */ pub uuid: String, /** The name is OvrC's: the project may have another one, and is the right house all the same. */ pub loose: bool, pub look_only: bool }
impl Goal {
    pub fn to(s: &desk::System) -> Goal { Goal { remote: false, host: s.host.clone(), port: s.port, cert: s.cert.clone(), key: s.key.clone(), name: s.name.clone(), uuid: s.uuid.clone(), ..Default::default() } }
    /// What the messages call it: its name, or the address as it was typed, with a port that is not the usual one.
    fn called(&self) -> String { if !self.name.is_empty() { self.name.clone() } else if self.remote || self.port == 5021 { self.host.clone() } else { format!("{}:{}", self.host, self.port) } }
}
/// What happens when a backup is done or was not wanted. `Next`: another system is opened, [`Parts::next`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum After { Stay, Disconnect, Next, Exit }
pub(crate) enum Leaving { Ask(After), Saving { then: After, job: Option<Value>, asked: Instant } }
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Window { Settings, Palette, Shortcuts, History, Connect, Coming }
/// What a question about look only is for: the open system, or one of the list (the controller's id, when it is known, and
/// its address: another house can have the same one, and its mark stays).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Lift { Open, Known(String, String) }
/// Set for one frame by the shell when the person said yes to closing with work unfinished: the program does not ask again.
pub const SURE: &str = "shell.sure_to_close";

/// Theme and size as they were put on, to notice when somebody else changes them.
struct Worn { key: (themes::Look, Option<themes::Design>, themes::Design, Option<bool>), colors: kit::theme::Colors, sizes: kit::theme::Sizes, zoom: f32 }

pub struct Parts {
    pub(crate) desk: desk::Shared,
    veil: Arc<Mutex<veil::State>>,
    ready: bool,
    worn: Option<Worn>,
    pub(crate) jobs: Jobs<Todo>,
    pub(crate) window: Option<Window>,
    pub(crate) leaving: Option<Leaving>,
    pub(crate) start: start::Start,
    pub(crate) settings: settings::Settings,
    palette: palette::Palette,
    /// What was typed in Coming from Composer.
    pub(crate) coming: String,
    log: livelog::View,
    /// The session the screens show.
    open: String,
    names: Option<(Vec<Value>, Vec<usize>)>,
    seen_error: u64,
    /// The question before the look-only mark of a system is lifted.
    pub(crate) lift: Option<kit::Ask<Lift>>,
    /// The question before leaving while something is still being worked on, and what was wanted.
    pub(crate) cut: Option<kit::Ask<After>>,
    pub(crate) cut_then: After,
    /// A backup goes on without its window: its end is still told.
    pub(crate) background: Option<Instant>,
    /// Undo History: how many steps are left when it is done (of those to take back, or to do again), and how many there were
    /// before the last one.
    pub(crate) unwind: Option<(bool, usize, usize)>,
    /// What the session was last told an AI may do.
    told: Option<Access>,
    /// A status chip opened a window in this frame: the click that did it is not a click beside that window.
    pub(crate) opened: bool,
    /// Where the chips "Dealer Account" and "AI" stand in the status bar, and the page of the settings each one opens.
    pub(crate) chips: Vec<(egui::Rect, Tab)>,
    /// The system that is opened after the open one was left.
    pub(crate) next: Option<Goal>,
    /// The name and the id of the system that was chosen, until the one that opened said its own: is it that house?
    expect: Option<(String, String)>,
    /// It is another one: the name it has, the one that was chosen, and whether it is another controller for sure.
    pub(crate) wrong: Option<(String, String, bool)>,
    /// The controller has a version nobody tried this program on yet: the question about it, and for which one it was asked.
    pub(crate) untested: Option<String>,
    asked_untested: String,
    /// Practicing the keys.
    pub(crate) practice: Option<windows::Practice>,
    /// What OvrC said about the houses.
    pub(crate) ovrc: houses::Ovrc,
    /// From here on a change counts for the question about a backup: since connecting, or since the last whole backup.
    since: Option<String>,
    /// The same place for the backup that runs now.
    since_backup: Option<String>,
    /// Say on leaving why nothing was asked.
    quiet: bool,
    /// Exit waits for the end of the connection, but not longer than this.
    exit_by: Option<f64>,
    /// `since` is where the last backup was started, not where the system was opened.
    backed: bool,
    /// Back Up As: the window for the file, and the file the running backup is written to when it is complete.
    pub(crate) save_as: Option<kit::Files<()>>,
    copy_to: Option<std::path::PathBuf>,
    /// The backup that was made last, for giving it a name.
    new_backup: String,
    /// What "Open folder" in the last message opens.
    folder: Option<std::path::PathBuf>,
    /// The plan the message about a newer version on the system is about.
    newer: String,
    /// When the start page was drawn last. A page that works alone does not show it.
    pub(crate) start_drawn: u64,
    /// The level and the age of the log file, as they were last said to it.
    log_kept: Option<(String, u32)>,
    /// The window to choose the file the sign-in needs, and which one it is.
    pub(crate) key_file: Option<kit::Files<&'static str>>,
}
impl Parts {
    fn new(desk: desk::Shared) -> Parts { Parts { desk, veil: Arc::default(), ready: false, worn: None, jobs: Jobs::default(), window: None, leaving: None, start: Default::default(), settings: Default::default(), palette: Default::default(), coming: String::new(), log: Default::default(), open: String::new(), names: None, seen_error: 0, lift: None, cut: None, cut_then: After::Stay, background: None, unwind: None, told: None, opened: false, chips: vec![], next: None, expect: None, wrong: None, untested: None, asked_untested: String::new(), practice: None, ovrc: Default::default(), since: None, since_backup: None, quiet: false, exit_by: None, backed: false, save_as: None, copy_to: None, new_backup: String::new(), folder: None, newer: String::new(), start_drawn: 0, log_kept: None, key_file: None } }
    pub(crate) fn connected(cx: &Cx) -> bool { cx.ops.is_connected() }

    /// Once, in the first frame.
    fn wake(&mut self, cx: &mut Cx) {
        self.ready = true;
        // Owner mode: this computer's own certificate is made here, on the first run, before any
        // controller is opened. It costs nothing when it is there already.
        #[cfg(feature = "owner")]
        let _ = cert::own_identity();
        if let Some(k) = cx.settings.get("shell").and_then(|v| serde_json::from_value(v.clone()).ok()) { let mut d = self.desk.get(); d.keep = k; d.keep.renew() }
        self.desk.get().wake = Some(cx.ctx.clone());
        self.desk.run_here();
        cx.ctx.add_plugin(veil::Veil(self.veil.clone()));
    }

    // ---------------------------------------------------------------- the look
    /// Put the chosen theme on, and take over what was picked in the frame's own menu.
    fn look(&mut self, ctx: &Context) {
        let mut d = self.desk.get();
        let (now, z) = (colors(), sizes());
        let preset = || Preset::ALL.into_iter().find(|p| p.colors() == now);
        let density = Density::ALL.into_iter().find(|d| d.sizes() == z).unwrap_or_default();
        let sign = |p: Preset, d: Density| format!("{} {}", p.name(), d.name());
        let touched = self.worn.as_ref().is_none_or(|w| w.colors != now || w.sizes != z);
        if touched && let Some(p) = preset() {
            let new = sign(p, density);
            let old = d.keep.frame.clone();
            // Without a memory, plain Dark is only what the frame starts with.
            let first = self.worn.is_none();
            let same = old == new || old.is_empty() && new == sign(Preset::Dark, Density::Normal);
            if !(first && same) {
                let (theme, rows) = old.rsplit_once(' ').unwrap_or(("", ""));
                let only_rows = theme == p.name() && old != new;
                if !only_rows { d.keep.look.theme = p.name().into() }
                if rows != density.name() { d.keep.look.density = density }
            }
            if old != new { d.keep.frame = new; d.changed() }
        }
        // Ctrl and plus or minus.
        let zoom = ctx.zoom_factor();
        if let Some(w) = &self.worn && (w.zoom - zoom).abs() > 0.001 && (d.keep.look.size - w.zoom).abs() < 0.001 { d.keep.look.size = zoom.clamp(0.7, 2.0); d.changed() }
        let computer = ctx.system_theme().map(|t| t == egui::Theme::Dark);
        let key = (d.keep.look.clone(), d.preview.clone(), d.current(computer), computer);
        if !touched && self.worn.as_ref().is_some_and(|w| w.key == key && w.zoom == zoom) { return }
        let (theme, blend) = d.wear(computer);
        kit::theme::apply(ctx, &theme);
        self.veil.lock().unwrap().blend = blend;
        if (zoom - key.0.size).abs() > 0.001 { ctx.set_zoom_factor(key.0.size) }
        self.worn = Some(Worn { zoom: key.0.size, key, colors: colors(), sizes: sizes() });
        ctx.request_repaint();
    }

    // ---------------------------------------------------------------- Demo Mode
    fn demo(&mut self, cx: &mut Cx) {
        if !self.desk.get().keep.demo { if self.names.take().is_some() { self.veil.lock().unwrap().names = None; cx.ctx.request_repaint() } return }
        let on = Self::connected(cx);
        let mut waiting = false;
        let mut got: Vec<(&str, Arc<Value>)> = vec![];
        if on {
            let tree = cx.read("system", "tree", json!({}));
            waiting = tree.value.is_none();
            if let Some(v) = tree.value { got.push(("tree", v)) }
            let r = cx.read("system", "project", json!({}));
            waiting |= r.value.is_none() && r.error.is_none();
            if let Some(v) = r.value { got.push(("place", v)) }
            if cx.ops.list().iter().any(|l| l.0 == "agents") { for (op, kind) in [("scenes", "scene"), ("variables", "variable"), ("timers", "timer"), ("schedule", "event")] {
                // Not every project has a Timer agent, and only that one can be asked for timers.
                if kind == "timer" {
                    let r = cx.read("agents", "list", json!({}));
                    waiting |= r.value.is_none() && r.error.is_none();
                    if !r.value.is_some_and(|v| v["agents"].as_array().is_some_and(|l| l.iter().any(|a| a["kind"] == kind))) { continue }
                }
                let r = cx.read("agents", op, json!({}));
                waiting |= r.value.is_none() && r.error.is_none();
                if let Some(v) = r.value { got.push((kind, v)) }
            } }
        }
        let status = cx.ops.status();
        let around = { let d = self.desk.get(); json!([status["director"]["name"], status["host"], cx.shared.project, d.keep.systems, d.keep.remote, d.found]) };
        let key = (vec![around], got.iter().map(|(_, v)| Arc::as_ptr(v) as usize).collect::<Vec<_>>());
        if self.names.as_ref() != Some(&key) {
            let mut c = veil::Collect::default();
            for n in [status["director"]["name"].as_str().unwrap_or(""), &cx.shared.project] { if n != "Unknown" { c.put("project", "", n) } }
            for (kind, v) in &got { if *kind == "tree" { c.tree(v) } else if *kind == "place" { c.place(v) } else { c.list(kind, v) } }
            let d = self.desk.get();
            for s in &d.keep.systems { c.put("system", "", &s.name); if s.host.parse::<std::net::Ipv4Addr>().is_err() { c.put("host", "", &s.host) } }
            for r in &d.keep.remote { c.put("system", "", &r.name) }
            for f in &d.found { c.put("host", "", f["host"].as_str().unwrap_or("")) }
            drop(d);
            self.veil.lock().unwrap().names = Some(Arc::new(c.done()));
            self.names = Some(key);
            cx.ctx.request_repaint();
        }
        // Until the names are known nothing of the house is shown.
        if waiting { egui::Area::new(egui::Id::unique("shell demo")).order(egui::Order::Foreground).fixed_pos(egui::Pos2::ZERO).show(cx.ctx, |ui| {
            let r = cx.ctx.content_rect();
            let r = egui::Rect::from_min_max(egui::pos2(r.left(), r.top() + 34.0), egui::pos2(r.right(), r.bottom() - 26.0));
            ui.painter().rect_filled(r, egui::CornerRadius::ZERO, colors().window);
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "Demo Mode: finding every name first...", kit::theme::body(), colors().muted);
        }); }
    }

    // ---------------------------------------------------------------- session
    /// Follow what is open, whoever opened it.
    fn session(&mut self, cx: &mut Cx) {
        let s = cx.ops.status();
        if s["state"] != "connected" {
            // Left on purpose (a lost session keeps what it had until it is back).
            if s["wanted"] == false && !self.open.is_empty() { self.open.clear(); self.since = None; cx.ops.forget(); cx.undo.clear(); cx.shared.leave() }
            return
        }
        let host = s["host"].as_str().unwrap_or("");
        let port = s["port"].as_u64().unwrap_or(5021) as u16;
        let now = format!("{} {host}:{port}", s["director"]["uuid"].as_str().unwrap_or(""));
        if self.open != now {
            // Another house: nothing of the one before may be left on screen, nor its undo.
            if !self.open.is_empty() { cx.ops.forget(); cx.undo.clear(); cx.shared.leave() }
            self.open = now;
            self.backed = false;
            self.since = cx.ops.session().map(|s| s.changes().marker());
            // A new system is open — however the connect happened, by a person or by an AI through the door.
            // Pull its blueprint and extras from the controller so any computer that connects gets the whole
            // picture, with no file carried along. A plain system (no extras) answers found=false: a no-op.
            self.jobs.start(Todo::PullExtras, cx.run("plan", "pull_extras", json!({})));
            // The page that was clicked while nothing was open.
            if let Some(k) = cx.shared.after_connect.take() { cx.publish(Msg::Show(k)) }
        }
        let (real, box_name, uuid) = (cx.shared.project.trim(), s["director"]["name"].as_str().unwrap_or(""), s["director"]["uuid"].as_str().unwrap_or(""));
        let real = if real == "Unknown" { "" } else { real };
        self.desk.get().opened(host, port, if real.is_empty() { box_name } else { real }, s["director"]["version"].as_str().unwrap_or(""), uuid, !real.is_empty());
        // Is it the house that was chosen? Its controller says so at once by its id. Only for one that was never opened since
        // the ids are kept the name decides, once the name of the open project was really read.
        if let Some((want, id)) = self.expect.clone() {
            let it = is_it((&want, &id), (real, box_name, uuid));
            if it != Is::Unknown { self.expect = None }
            if let Is::Other { sure } = it { self.wrong = Some((if real.is_empty() { box_name } else { real }.to_string(), want, sure)) }
        }
        // What the controller calls itself gives way to the name of the project.
        if let Some(w) = &mut self.wrong && !real.is_empty() && w.0 != real { w.0 = real.to_string() }
        // Once for each controller and version, not whenever a lost connection is back.
        match s["untested"].as_str() {
            Some(v) => { let which = format!("{} {v}", self.open); if self.asked_untested != which { self.asked_untested = which; self.untested = Some(v.to_string()) } }
            None => self.untested = None,
        }
        // Whose house it is, for every page: asked once, here.
        self.here(cx);
    }
    fn finish(&mut self, cx: &mut Cx) {
        if let Some(t) = self.exit_by {
            let now = cx.ctx.input(|i| i.time);
            if now >= t {
                self.exit_by = None;
                log().push(Entry::new(Level::Warn, Source::App, "exit", "The connection did not end in time. The window closes all the same."));
                go(cx.ctx)
            } else { cx.ctx.request_repaint_after(std::time::Duration::from_secs_f64(t - now + 0.02)) }
        }
        for (todo, r) in self.jobs.done() {
            match (todo, r) {
                (Todo::Connect(g), Ok(_)) => {
                    self.accepted(&g, None);
                    self.start.problem = None;
                    if self.window == Some(Window::Connect) { self.window = None }
                    // Owner mode: how the open controller stands with this program's own certificate.
                    #[cfg(feature = "owner")]
                    {
                        self.start.patch = None;
                        self.start.patch_error = None;
                        self.jobs.start(Todo::Patch("probe"), cx.run("system", "probe", json!({})));
                    }
                }
                #[cfg(feature = "owner")]
                (Todo::Patch(op), Ok(v)) => {
                    self.start.patch_error = None;
                    match op {
                        "patch" => cx.ok("The controller takes this program's certificate now."),
                        "unpatch" => cx.ok("This program's certificate is out of the controller's trust again."),
                        _ => {}
                    }
                    self.start.patch = Some(v);
                }
                #[cfg(feature = "owner")]
                (Todo::Patch(op), Err(e)) => {
                    log().push(Entry::new(Level::Error, Source::Ui, op, &e.message));
                    self.start.patch = None;
                    self.start.patch_error = Some(e.message);
                }
                (Todo::Connect(g), Err(e)) => {
                    let who = g.called();
                    log().push(Entry::new(Level::Error, Source::Ui, "connect", &format!("{who}: {}", e.message)));
                    self.expect = None;
                    self.accepted(&g, Some(&e.message));
                    self.start.problem = Some(start::Problem { who, text: e.message, again: Some(g) });
                    self.ask_again(cx);
                }
                (Todo::Disconnect(then), Ok(_)) => {
                    self.start.problem = None;
                    #[cfg(feature = "owner")]
                    {
                        self.start.patch = None;
                        self.start.patch_error = None;
                    }
                    let quiet = std::mem::take(&mut self.quiet);
                    match then {
                        After::Exit => go(cx.ctx),
                        After::Next => if let Some(g) = self.next.take() { self.connect(g, cx) },
                        _ if quiet => cx.ok(if self.backed { "Disconnected. Nothing was changed since the last backup." } else { "Disconnected. Nothing was changed, so no backup was offered." }),
                        _ => {}
                    }
                }
                (Todo::Discover, r) => { self.start.searched = r.is_ok(); if let Err(e) = r { self.start.problem = Some(start::Problem { who: String::new(), text: e.message, again: None }) } }
                (Todo::SignIn, Ok(_)) => { self.start.password.clear(); self.start.sign_error = None; cx.ops.refresh("shell"); cx.ok("Signed in") }
                (Todo::SignIn, Err(e)) => { self.start.password.clear(); self.start.sign_error = Some(e.message) }
                (Todo::Certificate, Ok(v)) => {
                    proof::forget();
                    self.start.got();
                    self.start.sign_error = v["sign_in"].as_str().map(str::to_string);
                    cx.ops.refresh("shell");
                    cx.ok(format!("This computer has its dealer certificate, good until {}", proof::day(v["until"].as_i64().unwrap_or(0))));
                }
                (Todo::Certificate, Err(e)) => { self.start.password.clear(); self.start.get_error = Some(e.message); cx.ops.refresh("shell") }
                (Todo::SignOut, Ok(_)) => { cx.ops.refresh("shell"); cx.ok("Signed out") }
                (Todo::Systems | Todo::RemoteAdd, Ok(_)) => cx.ops.refresh("shell"),
                (Todo::Check(at), r) => if let Some(c) = self.start.check.as_mut().filter(|c| c.address == at) { c.said = Some(r.map_err(|e| e.message)) },
                (Todo::Ai(what), Ok(v)) => self.ai_done(what, &v, cx),
                (Todo::Forget, Ok(_)) => { cx.ops.refresh("net"); cx.ok("Forgotten. It asks again the next time") }
                (Todo::Navigators, Ok(_)) => cx.ok("Every touch screen and app is told to read the project again. Give them a minute."),
                (Todo::Mark(on), Ok(_)) => cx.ok(if on { "Look only: nothing on this system can be changed now" } else { "Changes are allowed again" }),
                (Todo::Backup, Ok(v)) | (Todo::Progress, Ok(v)) => self.saved(v, cx),
                (Todo::Backup, Err(e)) => { self.leaving = None; self.next = None; self.copy_to = None; cx.error(&e) }
                (Todo::Copy, Ok(v)) => { let f = v["file"].as_str().unwrap_or("").to_string(); self.folder = std::path::Path::new(&f).parent().map(Into::into); kit::toast::ok_with(cx.ctx, format!("Saved as {f}"), "Open folder", FOLDER) }
                (Todo::Progress, Err(_)) => {}
                (Todo::PullExtras, Ok(v)) => {
                    if v["found"] == true {
                        cx.ops.refresh("plan");
                        if let Some(name) = v["kept_as"].as_str() {
                            cx.ok(format!("Pulled this system's blueprint and extras from the controller (kept as \"{name}\")"));
                        } else if let Some(name) = v["name"].as_str() {
                            // It is here already, but somebody may have changed it on another computer.
                            self.jobs.start(Todo::PlanNewer(name.into()), cx.run("plan", "extras_state", json!({ "name": name })));
                        }
                    }
                }
                // A pull that fails must not alarm: the connection itself is fine. Note it in the log only.
                (Todo::PlanNewer(name), Ok(v)) => if v["newer"] == "system" { kit::toast::ok_with(cx.ctx, format!("The system has a newer version of the drawings and labels of \"{name}\""), "Open the plan", PLAN); kit::toast::stay(cx.ctx, 15.0); self.newer = name },
                (Todo::PullExtras | Todo::PlanNewer(_), Err(e)) => { log().push(Entry::new(Level::Warn, Source::Ui, "pull_extras", &e.message)); }
                (_, Err(e)) => cx.error(&e),
            }
        }
    }
    /// On a page that works alone the start page does not show: the list comes over it, with what went wrong.
    fn ask_again(&mut self, cx: &Cx) { if cx.ctx.cumulative_frame_nr().saturating_sub(self.start_drawn) > 3 && self.window.is_none() { self.window = Some(Window::Connect) } }
    /// Remember that a controller did not take the certificate, so that it is still said after a restart; and forget it
    /// when one does.
    fn accepted(&mut self, g: &Goal, error: Option<&str>) {
        let Some(Ok(f)) = self.certificate(&g.cert, &g.key).map(|c| proof::check(&c.0, &c.1)) else { return };
        let mut d = self.desk.get();
        let now = match error { None if d.keep.cert_no == f.print => String::new(), Some(e) if start::about_certificate(e) => f.print, _ => return };
        if d.keep.cert_no != now { d.keep.cert_no = now; d.changed() }
    }
    /// News from the backup that runs.
    fn saved(&mut self, v: Value, cx: &mut Cx) {
        let over = v["state"] == "done" || v["state"] == "failed";
        let Some(Leaving::Saving { then, job, .. }) = &mut self.leaving else {
            // It went on in the background: the end is told all the same, and what went wrong is shown.
            if self.background.is_some() && over {
                self.background = None;
                if v["state"] == "done" && v["complete"] == true { self.kept(&v, cx) } else { self.copy_to = None; self.leaving = Some(Leaving::Saving { then: After::Stay, job: Some(v), asked: Instant::now() }) }
            }
            return;
        };
        let then = *then;
        if over { self.background = None }
        if v["state"] == "done" && v["complete"] == true { self.leaving = None; self.kept(&v, cx); if then != After::Stay { self.leave(then, cx) } }
        else { *job = Some(v); if over { self.copy_to = None } }
    }
    /// A whole backup is there: say where, or write the file that was asked for.
    fn kept(&mut self, v: &Value, cx: &mut Cx) {
        if let Some(m) = self.since_backup.take() { self.since = Some(m); self.backed = true }
        if let Some(file) = self.copy_to.take() { self.jobs.start(Todo::Copy, cx.run("tools", "backup_copy", json!({ "name": v["name"], "file": file.to_string_lossy() }))); return }
        let folder = v["folder"].as_str().unwrap_or("").to_string();
        let name = if cx.shared.project.is_empty() { "this system" } else { &cx.shared.project };
        self.folder = Some(folder.clone().into());
        kit::toast::ok_with(cx.ctx, format!("Backed up {name}, {}\n{folder}", kit::when::now().time()), "Open folder", FOLDER);
        if let Some(n) = v["name"].as_str().filter(|n| !n.is_empty()) { self.new_backup = n.into(); kit::toast::and(cx.ctx, "Name it...", NAME_IT) }
    }
    pub(crate) fn backup(&mut self, then: After, cx: &mut Cx) {
        self.since_backup = cx.ops.session().map(|s| s.changes().marker());
        self.leaving = Some(Leaving::Saving { then, job: None, asked: Instant::now() });
        self.jobs.start(Todo::Backup, cx.run("tools", "backup_start", {
            // Back Up As: the name that was chosen stands in the list of backups, too.
            let name = self.copy_to.as_ref().and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().into_owned());
            match name { Some(n) => json!({ "drivers": true, "note": n }), None => json!({ "drivers": true }) }
        }));
    }
    pub(crate) fn leave(&mut self, then: After, cx: &mut Cx) {
        self.leaving = None;
        if then != After::Stay { self.window = None }
        if then == After::Exit { self.exit_by = Some(cx.ctx.input(|i| i.time) + 4.0) }
        if Self::connected(cx) || cx.ops.status()["wanted"] == true { self.jobs.start(Todo::Disconnect(then), cx.run("shell", "disconnect", json!({}))) }
        else if then == After::Exit { go(cx.ctx) }
        else if then == After::Next && let Some(g) = self.next.take() { self.connect(g, cx) }
    }
    /// Whether something of the project may be different since connecting or since the last whole backup. In doubt: yes.
    fn changed(&self, cx: &Cx) -> bool { match (&self.since, cx.ops.session()) { (Some(m), Some(s)) => s.changes().changed_since(m), _ => true } }
    /// Whether leaving offers a backup. A copy of what nobody changed helps nobody.
    fn offers(&self, cx: &Cx) -> bool { Self::connected(cx) && self.desk.get().keep.ask_backup && cx.ops.status()["read_only"] != true && self.changed(cx) }
    /// Leave the open system: with the question that fits, or at once when there is nothing to ask.
    pub(crate) fn want(&mut self, then: After, cx: &mut Cx) {
        // Something is still being worked on (a backup, a restore): that is the question, before any other. Leaving
        // cuts it off, so a second backup is not offered on top.
        let left = area::c4_ctx::work::now();
        if !left.is_empty() {
            let (title, yes) = if then == After::Exit { (format!("{} Composer?", kit::keys::quit()), format!("{} anyway", kit::keys::quit())) } else { ("Disconnect?".to_string(), "Disconnect anyway".to_string()) };
            self.leaving = None;
            self.cut_then = then;
            self.cut = Some(kit::Ask::danger(title, format!("Not finished yet: {}. {} now cuts it off. Wait until it is done, or leave anyway.", left.join(", "), if then == After::Exit { if kit::keys::quit() == "Quit" { "Quitting" } else { "Exiting" } } else { "Disconnecting" }), yes, then));
            return;
        }
        let ask = Self::connected(cx) && self.desk.get().keep.ask_backup;
        if self.offers(cx) { self.leaving = Some(Leaving::Ask(then)); return }
        self.quiet = ask;
        self.leave(then, cx)
    }
    pub(crate) fn connect(&mut self, g: Goal, cx: &mut Cx) {
        if self.connecting(cx) { return }
        // First the one that is open is left, with its question. After that this one is opened.
        if Self::connected(cx) { self.next = Some(g); self.want(After::Next, cx); return }
        self.start.problem = None;
        // One that has ended is not sent to a controller without a word.
        if !self.start.anyway && let Some(Ok(f)) = self.certificate(&g.cert, &g.key).map(|c| proof::check(&c.0, &c.1)) && !f.good() {
            self.start.problem = Some(start::Problem { who: g.called(), text: f.says(), again: Some(g) });
            self.ask_again(cx);
            return;
        }
        // A remote one is asked for by the id of its controller: no other can answer.
        self.expect = (!g.remote && (!g.name.is_empty() && !g.loose || !g.uuid.is_empty())).then(|| (g.called(), g.uuid.clone()));
        let s = cx.ops.status();
        // Another one than the one that was lost: nothing of that house stays.
        if !self.open.is_empty() && (g.remote || s["host"].as_str().is_none_or(|h| !h.eq_ignore_ascii_case(&g.host)) || s["port"].as_u64() != Some(g.port as u64)) { self.open.clear(); cx.ops.forget(); cx.undo.clear(); cx.shared.leave() }
        if g.remote {
            let mut a = json!({ "id": g.host });
            if g.look_only { a["look_only"] = json!(true) }
            self.jobs.start(Todo::Connect(g), cx.run("shell", "remote_connect", a));
            return;
        }
        let mut a = json!({ "host": g.host, "port": g.port });
        // Only said when it is wanted: a system that is marked stays marked whatever is said here.
        if g.look_only { a["look_only"] = json!(true) }
        if !g.cert.trim().is_empty() || !g.key.trim().is_empty() { a["cert"] = json!(g.cert.trim()); a["key"] = json!(g.key.trim()) }
        self.jobs.start(Todo::Connect(g), cx.run("shell", "connect", a));
    }
    pub(crate) fn connecting(&self, cx: &Cx) -> bool { self.jobs.running(|t| matches!(t, Todo::Connect(_))) || cx.ops.status()["state"] == "connecting" }
    /// It was open, the connection broke, and it is being opened again by itself.
    pub(crate) fn lost(&self, status: &Value) -> bool { status["wanted"] == true && status["state"] != "connected" && !self.open.is_empty() }

    // ---------------------------------------------------------------- the AI
    /// Open or close the door as the switch says.
    fn door(&mut self, cx: &mut Cx) {
        let Some(session) = cx.ops.session() else { return };
        let mut d = self.desk.get();
        if d.ai.undo.is_none() { d.ai.undo = Some(cx.undo.far()) }
        let ai = d.keep.ai;
        if self.told != Some(ai) {
            // In the first frame it is what was kept, or only the default. After that a person moved the switch.
            let picked = self.told.replace(ai).is_some();
            // The one switch there is. In this window it holds at once; the file is for the helper program that finds no
            // window: without it "Off" here only sent an AI around the window, to the controller on its own.
            let a = match ai { Access::Off => area::c4_ctx::AiAccess::Off, Access::Look => area::c4_ctx::AiAccess::Look, Access::Change => area::c4_ctx::AiAccess::Change };
            session.force_ai_access(a);
            if let Err(e) = if picked { session.choose_ai_access(a) } else { session.set_ai_access(a) } { log().push(Entry::new(Level::Error, Source::App, "ai access", &format!("The choice could not be kept for an AI without this window: {}", e.message))); }
        }
        // Open also when the switch is off: the door then says so itself, to every call.
        if d.ai.stop.is_none() { let (tx, rx) = tokio::sync::watch::channel(false); d.ai.stop = Some(tx); drop(d); cx.ops.spawn(door::serve(self.desk.clone(), cx.ops.clone(), rx)); }
    }
    /// The words for "this system is look only", wherever they are said.
    pub(crate) const LOOK_ONLY: &'static str = "Look only";
    /// Mark the open system look only at once, or ask before the mark is lifted.
    pub(crate) fn look_only(&mut self, cx: &mut Cx) {
        let s = cx.ops.status();
        if s["state"] != "connected" { return }
        if s["read_only"] == true {
            let name = if cx.shared.project.is_empty() { s["host"].as_str().unwrap_or("this system").to_string() } else { cx.shared.project.clone() };
            let why = match s["untested"].as_str() {
                Some(v) => format!("\"{name}\" runs version {v}. Composer was not tested with that version yet, so a change may not work as it should. Make a backup first. Allow changes all the same?"),
                None => format!("\"{name}\" is marked look only: nothing on it can be changed from this program. Lift the mark and allow changes again?"),
            };
            self.lift = Some(kit::Ask::new("Allow changes?", why, "Allow changes", Lift::Open));
        } else { self.jobs.start(Todo::Mark(true), cx.run("session", "look_only", json!({}))) }
    }
    /// Every command there is now, with the name of its page if that is not on screen. Empty in the first frame of whoever asks.
    pub(crate) fn everything(cx: &mut Cx) -> Vec<(Command, String)> {
        cx.shared.wants_commands = true;
        if cx.shared.commands.is_empty() { cx.ctx.request_repaint() }
        cx.shared.commands.clone()
    }
    /// Is this system of the list the one that is open now?
    pub(crate) fn is_open(&self, status: &Value, s: &desk::System) -> bool { status["state"] == "connected" && self.desk.get().link.is_none() && s.is(status["director"]["uuid"].as_str().unwrap_or(""), status["host"].as_str().unwrap_or(""), status["port"].as_u64().unwrap_or(0) as u16) }
    /// The systems that were opened last, newest first.
    fn recent(&self) -> Vec<desk::System> { self.desk.get().keep.systems.iter().filter(|s| s.at > 0).take(RECENT.len()).cloned().collect() }
    /// Where a system is chosen: the start page, or the same list over the page that is open.
    fn choose(&mut self, cx: &mut Cx) {
        let start = cx.ctx.cumulative_frame_nr().saturating_sub(self.start_drawn) <= 3;
        self.window = (!start).then_some(Window::Connect);
        self.start.fresh();
    }
    pub(crate) fn open(&mut self, tab: Tab) { self.settings.tab = tab; self.window = Some(Window::Settings) }
}

/// Whether the system that opened is the one that was chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Is { /** Its project was not read yet. */ Unknown, It, /** `sure`: another controller. Else only another name. */ Other { sure: bool } }
/// By the controller's id where both are known: a new name of the same house is no other house, and another house may have
/// the same name. `want`: name and id; `now`: name of the project, what the controller calls itself, its id.
fn is_it(want: (&str, &str), now: (&str, &str, &str)) -> Is {
    if !want.1.is_empty() && !now.2.is_empty() { return if want.1.eq_ignore_ascii_case(now.2) { Is::It } else { Is::Other { sure: true } } }
    if now.0.is_empty() { return Is::Unknown }
    if [now.0, now.1].iter().any(|n| n.trim().eq_ignore_ascii_case(want.0.trim())) { Is::It } else { Is::Other { sure: false } }
}

/// The program ends: nothing is left behind for an AI to knock at.
impl Drop for Parts {
    fn drop(&mut self) {
        let mut d = self.desk.get();
        if let Some(s) = d.ai.stop.take() { let _ = s.send(true); }
        if let Some(Ok(p)) = d.ai.door.take() { let _ = std::fs::remove_file(p); }
    }
}

/// How a page stands in the list of commands an AI sees: `go.agents`.
const GO: &str = "go.";
const NOT_CONNECTED: &str = "Connect to a system first";
/// The link in the message after a backup.
pub(crate) const FOLDER: &str = "shell.folder";
/// An AI starts another copy of Composer: use this one, or leave it.
pub(crate) const AI_HERE: &str = "shell.ai_here";
pub(crate) const AI_LEFT: &str = "shell.ai_left";
pub(crate) const PLAN: &str = "shell.plan_newer";
/// Pressed on the message after Back Up.
pub(crate) const NAME_IT: &str = "shell.name_backup";
/// File > Recent Systems.
const RECENT: [&str; 8] = ["shell.recent.1", "shell.recent.2", "shell.recent.3", "shell.recent.4", "shell.recent.5", "shell.recent.6", "shell.recent.7", "shell.recent.8"];
/// Everything was asked: close, and do not ask again.
fn go(ctx: &egui::Context) {
    ctx.data_mut(|d| { d.insert_temp(egui::Id::unique(SURE), true); });
    ctx.send_viewport_cmd(egui::ViewportCommand::Close)
}
impl Shell for Parts {
    fn asks_at_exit(&self, cx: &Cx) -> bool { self.offers(cx) }
    fn start(&mut self, ui: &mut Ui, cx: &mut Cx) -> bool { if self.ready { self.start_drawn = cx.ctx.cumulative_frame_nr(); self.start_ui(ui, cx) } true }
    fn status(&mut self, ui: &mut Ui, cx: &mut Cx) { if self.ready { self.status_ui(ui, cx) } }
    fn dock(&self) -> Option<f32> { self.desk.get().keep.log_open.then_some(240.0) }
    fn dock_ui(&mut self, ui: &mut Ui, cx: &mut Cx) { if self.log.ui(ui, cx) { let mut d = self.desk.get(); d.keep.log_open = false; d.changed() } self.seen_error = log().last(); }
    fn overlay(&mut self, ctx: &Context, cx: &mut Cx) {
        if !self.ready { self.wake(cx) }
        kit::props::lock(ctx, (cx.ops.status()["read_only"] == true).then_some("This system is marked look only. File > Look Only allows changes again."));
        self.finish(cx);
        self.session(cx);
        self.door(cx);
        self.windows(ctx, cx);
        self.questions(ctx, cx);
        self.demo(cx);
        self.look(ctx);
        for s in std::mem::take(&mut self.desk.get().ai.made) { cx.undo.push(s) }
        let ai = !self.desk.get().ai.clients.is_empty();
        let mut all = vec![];
        if ai {
            all.extend(cx.shared.pages.iter().map(|p| (format!("{GO}{}", p.key), format!("Go to {}", p.name), None)));
            all.extend(Self::everything(cx).into_iter().map(|(c, page)| (c.id.to_string(), if page.is_empty() { c.title } else { format!("{page}: {}", c.title) }, c.off)));
        }
        let wants = { let mut d = self.desk.get(); if ai { d.commands = all } std::mem::take(&mut d.wants) };
        for id in wants {
            let page = id.strip_prefix(GO).and_then(|k| cx.shared.pages.iter().find(|p| p.key == k)).map(|p| p.key);
            cx.publish(page.map_or(Msg::Run(id), Msg::Show))
        }
        // The log file, as Settings, General says.
        let kept = { let d = self.desk.get(); (d.keep.log_level.clone(), d.keep.log_days) };
        if self.log_kept.as_ref() != Some(&kept) {
            log().set_file_level(match kept.0.as_str() { "debug" => Level::Debug, "warn" => Level::Warn, "error" => Level::Error, _ => Level::Info });
            log().drop_older(kept.1);
            self.log_kept = Some(kept);
        }
        let mut d = self.desk.get();
        if std::mem::take(&mut d.dirty) { let v = serde_json::to_value(&d.keep).unwrap_or_default(); drop(d); cx.settings.set("shell", v) }
    }
    fn commands(&self, cx: &Cx) -> Vec<Command> {
        let on = Self::connected(cx);
        let (demo, log_open) = { let d = self.desk.get(); (d.keep.demo, d.keep.log_open) };
        let cmd = Modifiers::COMMAND;
        let status = cx.ops.status();
        let mut v = vec![
            Command::new("shell.connect", "Connect to a System...", Icon::Connect).menu("File"),
            Command::new("shell.disconnect", "Disconnect", Icon::Disconnect).menu("File").only_if(on, "No system is open").about("Leaves this system. Your changes are already in the controller"),
            Command::new("shell.look_only", "Look Only (nothing can be changed)", Icon::Lock).menu("File").checked(on && status["read_only"] == true).only_if(on, NOT_CONNECTED).about("Nothing on this system can be changed until you allow it again"),
            Command::new("shell.load", "Load Project...", Icon::Open).menu("File").key(cmd, Key::O).only_if(on, NOT_CONNECTED).about("Takes a project file into the list of backups. The controller is not changed until you press Restore"),
            Command::new("shell.backup", "Back Up", Icon::Backup).menu("File").key(cmd, Key::S).only_if(on, NOT_CONNECTED).about("Starts at once. Saves a copy of the project on this computer"),
            Command::new("shell.backup_as", "Back Up As...", Icon::Save).menu("File").only_if(on, NOT_CONNECTED),
            Command::new("shell.refresh_navigators", "Refresh Navigators", Icon::Touchscreen).menu("File").key(Modifiers::SHIFT, Key::F5).only_if(on, NOT_CONNECTED).only_if(!self.jobs.running(|t| matches!(t, Todo::Navigators)), "One moment").about("Tells every touch screen and app to read the project again. Changes nothing in the project"),
            Command::new("shell.settings", "Settings...", Icon::Settings).menu("File").key(cmd, Key::Comma),
            Command::new("shell.exit", "Exit", Icon::Logout).menu("File").key(cmd, Key::Q),
            Command::new("shell.palette", "Find Anything...", Icon::Search).menu("View").key(cmd, Key::K),
            Command::new("shell.appearance", "Appearance...", Icon::Color).menu("View"),
            Command::new("shell.demo", "Demo Mode (hide real names)", Icon::Hidden).menu("View").checked(demo).about("Hides real names and addresses on the screen only"),
            Command::new("shell.log", "Composer Logs", Icon::Log).menu("Tools").checked(log_open).about("What this program, the controller and an AI just did"),
            Command::new("shell.account", "Dealer Account...", Icon::Account).menu("Tools"),
            Command::new("shell.sign_ins", "Sign-ins...", Icon::Key).menu("Tools").about("Every place this program is signed in to: dealer account, OvrC, your AI, GitHub, devices"),
            Command::new("shell.shortcuts", "Keyboard Shortcuts", Icon::Keyboard).menu("Help").key(Modifiers::NONE, Key::F1),
            Command::new("shell.reset_layout", "Reset Composer Layout", Icon::Sidebar).menu("Help"),
            Command::new("shell.coming", "Coming from Composer...", Icon::Jump).menu("Help"),
            Command::new("shell.ai", "Connect an AI...", Icon::Ai).menu("Help"),
            Command::new("shell.about", "About Composer", Icon::Info).menu("Help"),
            // In no menu: only the command search knows them.
            Command::new("shell.debug", "Show drawing speed and the log", Icon::Bug).checked(cx.settings.flag("app.debug") && log_open),
            Command::new("shell.remote", "Connect to a Remote System...", Icon::Cloud),
            Command::new("shell.discover", "Look for Controllers on This Network", Icon::Network),
            Command::new("shell.offline", "Work Without a Controller (Plan)", Icon::Edit),
        ];
        for (id, s) in RECENT.iter().zip(self.recent()) {
            let open = self.is_open(&status, &s);
            v.push(Command::new(id, if s.name.is_empty() { s.host } else { s.name }, Icon::None).menu("File/Recent Systems").checked(open));
        }
        v
    }
    fn receive(&mut self, what: &str, data: &Value, cx: &mut Cx) {
        let text = |k: &str| data[k].as_str().unwrap_or("").trim().to_string();
        if what != "connect" { return }
        let Ok((host, port)) = desk::split_host(&text("address")) else { return self.choose(cx) };
        // One that was open before is opened as it is kept: with its certificate, and it has to be the same controller.
        let known = { let d = self.desk.get(); d.keep.systems.iter().find(|s| s.at(&host, port)).map(Goal::to) };
        let s = cx.ops.status();
        if s["state"] == "connected" && s["host"].as_str().is_some_and(|h| h.eq_ignore_ascii_case(&host)) && s["port"].as_u64().unwrap_or(5021) == port as u64 { return kit::toast::info(cx.ctx, "This system is open already") }
        self.connect(known.unwrap_or_else(|| Goal { host, port, name: text("name"), loose: true, ..Default::default() }), cx)
    }
    fn run(&mut self, id: &str, cx: &mut Cx) {
        match id {
            "shell.connect" => self.choose(cx),
            "shell.remote" => { self.choose(cx); self.start.remote() }
            "shell.discover" => { self.choose(cx); self.search(cx) }
            "shell.offline" => cx.publish(Msg::Show("plan")),
            // The page that is open stays: Tools goes to its backups once a file was chosen.
            "shell.load" => cx.publish(Msg::Other { to: "tools", what: "open", data: json!("tools.load_file") }),
            "shell.backup_as" => {
                let name = if cx.shared.project.is_empty() { "Project" } else { &cx.shared.project };
                self.save_as = Some(kit::Files::save("Back Up As", &format!("{name} {}.c4p", chrono::Local::now().format("%Y-%m-%d")), ()).kind("Composer projects", &["c4p"]));
            }
            id if RECENT.contains(&id) => {
                let s = RECENT.iter().position(|r| *r == id).and_then(|i| self.recent().into_iter().nth(i));
                if let Some(s) = s.filter(|s| !self.is_open(&cx.ops.status(), s)) { self.connect(Goal::to(&s), cx) }
            }
            "shell.disconnect" => self.want(After::Disconnect, cx),
            "shell.exit" => self.want(After::Exit, cx),
            "shell.backup" => { self.copy_to = None; self.backup(After::Stay, cx) }
            "shell.look_only" => self.look_only(cx),
            "shell.refresh_navigators" => self.jobs.start(Todo::Navigators, cx.run("session", "refresh_navigators", json!({}))),
            "shell.undo_history" => self.window = Some(Window::History),
            "shell.settings" => { self.window = Some(Window::Settings) }
            "shell.appearance" => self.open(Tab::Look),
            "shell.account" => self.open(Tab::Account),
            "shell.sign_ins" => self.open(Tab::SignIns),
            "shell.ai" => self.open(Tab::Ai),
            "shell.about" => self.open(Tab::About),
            "shell.palette" => { self.palette = Default::default(); self.window = Some(Window::Palette) }
            "shell.coming" => { self.coming.clear(); self.window = Some(Window::Coming) }
            "shell.shortcuts" => { self.practice = None; self.window = Some(Window::Shortcuts) }
            "shell.log" => { let mut d = self.desk.get(); d.keep.log_open ^= true; d.changed() }
            "shell.demo" => { let mut d = self.desk.get(); d.keep.demo ^= true; d.changed() }
            "shell.debug" => { let on = !(cx.settings.flag("app.debug") && self.desk.get().keep.log_open); cx.settings.set("app.debug", on); let mut d = self.desk.get(); d.keep.log_open = on; d.changed() }
            "shell.reset_layout" => { kit::split::import(Default::default()); cx.ok("Every pane is back to its normal size") }
            _ => {}
        }
        cx.ctx.request_repaint();
    }
}
/// A small button in the status bar.
pub(crate) fn chip(ui: &mut Ui, icon: Icon, text: &str, ink: egui::Color32, tip: &str) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), kit::theme::small(), ink);
    let (r, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 27.0, 20.0), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    if resp.hovered() || resp.has_focus() { ui.painter().rect_filled(r, egui::CornerRadius::same(4), colors().hover); }
    icon.paint(ui.painter(), egui::pos2(r.left() + 11.0, r.center().y), 13.0, ink);
    ui.painter().galley(egui::pos2(r.left() + 21.0, r.center().y - g.size().y / 2.0), g, ink);
    resp.on_hover_text(tip)
}
pub(crate) fn wrap(ui: &mut Ui, text: &str) { ui.add(egui::Label::new(egui::RichText::new(text).color(colors().muted)).wrap()); }
pub(crate) use controls::{Tone, button, button_with};
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_house_is_the_one_that_was_chosen_by_its_controller() {
        let other = |sure| Is::Other { sure };
        assert_eq!(is_it(("Lake Cabin", "id-a"), ("Cabin by the Lake", "ea1", "ID-A")), Is::It, "only renamed");
        assert_eq!(is_it(("Lake Cabin", "id-a"), ("", "ea1", "id-b")), other(true), "at once, before the project is read");
        assert_eq!(is_it(("Lake Cabin", "id-a"), ("Lake Cabin", "ea1", "id-b")), other(true), "two houses of one name");
        // Without an id the name decides, as before.
        assert_eq!((is_it(("Lake Cabin", ""), ("", "ea1", "id-b")), is_it(("Lake Cabin", ""), ("lake cabin", "ea1", "id-b")), is_it(("Lake Cabin", ""), ("Harbor House", "ea1", "id-b"))), (Is::Unknown, Is::It, other(false)));
    }
}
