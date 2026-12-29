//! The first screen: pick a system and connect. While one is open the same list stands in a window over the page. Also
//! the account form, which the settings show too.
use crate::cert::{self, Pair};
use crate::desk::split_host;
use crate::houses::{self, House};
use crate::settings::Tab;
use crate::{After, Goal, Parts, Todo, Tone, Window, button, button_with};
use area::c4_ctx::ENDED;
use area::{Cx, Msg, Value, json};
use egui::{Align, FontId, Key, Layout, Rect, RichText, Ui, UiBuilder, pos2, vec2};
use crate::proof::{self, Facts};
use kit::theme::{semibold, small};
use kit::{Ask, Column, Icon, Table, colors, controls, dialog, menu, sizes, states, tree};
use std::borrow::Cow;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Side { #[default] Local, Remote, Virtual }
/// Where a row of the list came from.
#[derive(Clone, PartialEq, Debug)]
enum From { Used, Found, Remote, /** Only OvrC knows it. With the id of its controller it can be opened like a remote one. */ Ovrc }
#[derive(Clone, Debug)]
struct Row { from: From, name: String, host: String, port: u16, version: String, at: i64, cert: String, key: String, /** Marked look only. */ look: bool, /** It answered the last search: its model and what it calls itself. */ seen: Option<String>, /** The system that is open now. */ open: bool, /** The controller's own id, when it was open before. */ uuid: String, /** Its house in OvrC. */ house: Option<House>, /** Other houses of the list have this address too. */ shared: bool }
impl Row {
    fn id(&self) -> i64 { match (&self.from, &self.house) { (From::Ovrc, Some(h)) => tree::key(&("ovrc", &h.location_id)), _ => row_key(self.remote(), &self.host, self.port, &self.uuid) } }
    /// Reached through the account and not by an address.
    fn remote(&self) -> bool { matches!(self.from, From::Remote | From::Ovrc) }
    fn address(&self) -> String { if self.remote() || self.port == 5021 { self.host.clone() } else { format!("{}:{}", self.host, self.port) } }
    /// What the button and the messages call it.
    fn called(&self) -> &str { if self.name.is_empty() || self.from == From::Found && self.house.is_none() { &self.host } else { &self.name } }
    fn goal(&self, look_only: bool) -> Goal {
        let look_only = look_only && !self.look;
        // The name is only known for a system that was open before, or from OvrC: what a search found says its model.
        let loose = matches!(self.from, From::Found | From::Ovrc);
        let name = if loose && self.house.is_none() { String::new() } else { self.name.clone() };
        if self.remote() { Goal { remote: true, host: self.host.clone(), port: 0, name, loose, look_only, ..Default::default() } }
        else { Goal { remote: false, host: self.host.clone(), port: self.port, cert: self.cert.clone(), key: self.key.clone(), name, uuid: self.uuid.clone(), loose, look_only } }
    }
    /// Can it be opened at all? OvrC names no controller for some of its houses.
    fn reachable(&self) -> bool { !self.host.is_empty() }
}

fn row_key(remote: bool, host: &str, port: u16, uuid: &str) -> i64 { if uuid.is_empty() { tree::key(&(remote, host, port)) } else { tree::key(&("house", host, port, uuid.to_lowercase())) } }

/// What went wrong last, told in one place above the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem { /** The system, by the name the dealer knows. Empty for a search. */ pub who: String, pub text: String, /** What is tried again. `None`: the search. */ pub again: Option<Goal> }
/// "Add a system", while it is being filled in.
/// What answers at the address of a connection that failed. `None`: still looking.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Check { pub address: String, pub said: Option<Result<Value, String>> }
#[derive(Default)]
struct Adding { host: String, name: String, error: String, fresh: bool }

#[derive(Default)]
pub struct Start {
    pub problem: Option<Problem>,
    pub(crate) check: Option<Check>,
    pub focus: bool,
    pub searched: bool,
    pub sign_error: Option<String>,
    /// Why no certificate came.
    pub get_error: Option<String>,
    /// A new certificate is wanted although there is one.
    get: bool,
    pub password: String,
    user: String,
    host: String,
    every: bool,
    side: Side,
    table: Table,
    filled: bool,
    forget: Option<Ask<(bool, String, u16, String)>>,
    adding: Option<Adding>,
    remote_id: String,
    remote_name: String,
    /// The switch "Look only" for a system that is not marked yet.
    pub look_only: bool,
    /// The systems that are marked look only (the controller's id, when it is known, and the address), and when that was read.
    /// `None`: read it again.
    pub marks: Option<(std::time::Instant, Vec<(String, String)>)>,
    /// The window to choose the certificate and its key.
    pick: cert::Pick,
    /// "Change..." was pressed beside the certificate.
    change: bool,
    /// The certificate has ended by the clock of this computer, and the person wants to try it all the same.
    pub anyway: bool,
    /// The address of the system that the words in "Find a system" hide. It comes back with it.
    aside: Option<String>,
    /// Owner mode: what the open controller said about this program's own certificate (the answer of
    /// `probe`, `patch` or `unpatch`), and what went wrong when one of them did.
    #[cfg_attr(not(feature = "owner"), allow(dead_code))]
    pub patch: Option<Value>,
    #[cfg_attr(not(feature = "owner"), allow(dead_code))]
    pub patch_error: Option<String>,
}

impl Start {
    /// The certificate came: every form for it is done.
    pub fn got(&mut self) { self.password.clear(); (self.get, self.get_error, self.problem) = (false, None, None); self.shut() }
    /// Opened again: the page begins at the front, with the cursor in the address box.
    pub fn fresh(&mut self) { self.focus = true; self.side = Side::Local; self.filled = false; self.shut() }
    /// Whatever was begun with the certificate is put away.
    fn shut(&mut self) { self.change = false; self.anyway = false; self.pick.fresh() }
    pub fn remote(&mut self) { self.side = Side::Remote; self.focus = false }
    pub fn asking(&self) -> bool { self.forget.is_some() || self.adding.is_some() || self.pick.asking() }
}
/// What a Mac answers for every address of the house while macOS does not let this program look at the local network. The
/// same words come when the device is off, so a text about one address has to say both.
pub(crate) fn kept_out(error: &str) -> bool { error.contains("No route to host (os error 65)") }
/// What to do about a connection that failed.
pub fn advice(error: &str) -> &'static str {
    let e = error.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| e.contains(w));
    if has(&["unknown ca"]) { "The controller does not trust this computer's certificate yet." }
    else if has(&[NONE]) { "Choose the dealer certificate first. Without it no controller answers." }
    else if has(&["handshake in time", "no reply", "did not answer"]) { "The controller took the connection but did not answer. It is busy or starting up. Wait a minute, then try once more." }
    else if has(&["refused"]) { "Nothing answers at that address. Check it; the controller may also be restarting." }
    else if kept_out(error) { "This Mac cannot reach that address. Check that the controller is on and that both are on the same network. If they are, macOS does not let Composer look at the local network: switch Composer on in System Settings > Privacy & Security > Local Network, then try again." }
    else if has(&["timed out", "unreachable", "no route", "in time"]) { "This computer cannot reach that address. Check that the controller is on and that both are on the same network." }
    else if about_certificate(&e) { "The controller did not accept the dealer certificate. Choose another one." }
    else if has(&["resolve", "lookup", "name or service", "not known"]) { "That name is not known on this network. Use the address instead." }
    else { "" }
}
/// This program's own word when there is none: nothing was sent, and no controller refused anything.
const NONE: &str = "no client certificate";
pub(crate) fn about_certificate(e: &str) -> bool { let e = e.to_lowercase(); ![NONE, "handshake in time", "no reply", "did not answer", "refused", "timed out", "unreachable", "no route", "in time"].iter().any(|w| e.contains(w)) && ["certificate", "alert", "identity", "pem", "key values"].iter().any(|w| e.contains(w)) }
/// Connect waits for a dealer certificate, except for somebody who is signed in: that one comes with the connection.
fn needs_certificate_first(no_cert: bool, hidden: bool, signed: bool) -> bool { no_cert && !hidden && !signed }
/// Why a controller did not take a certificate whose files are in order.
fn refusal(error: &str, f: &Facts) -> String {
    let e = error.to_lowercase();
    if !f.good() { f.says() }
    else if e.contains("expired") { "The controller says that this certificate has ended. Look at the clock of the controller and of this computer, or choose a newer certificate.".into() }
    else if e.contains("unknown ca") || e.contains("unknown_ca") { format!("The controller does not know who issued this certificate{}. It only takes the one of a Control4 dealer. Choose another one.", if f.by.is_empty() { String::new() } else { format!(" (\"{}\")", f.by) }) }
    else { "The controller did not accept this certificate, although its files are in order. Choose another one.".into() }
}
/// A name that fits a button. The whole one is told when the pointer rests on it.
pub(crate) fn short(name: &str) -> String { if name.chars().count() > 28 { format!("{}...", name.chars().take(25).collect::<String>().trim_end()) } else { name.into() } }
/// What "Find a system" looks through, and whether these words find it.
fn says(r: &Row) -> String { format!("{} {} {}{}", r.name, r.address(), r.house.as_ref().map(|h| format!("{} {}", h.called(), h.address)).unwrap_or_default(), if r.look { " look only" } else { "" }) }
fn hits(r: &Row, words: &str) -> bool { let t = says(r).to_lowercase(); words.to_lowercase().split_whitespace().all(|w| t.contains(w)) }
/// Typed into the search box, but an address: "192.0.2.10", "controller.local".
fn is_address(s: &str) -> bool { split_host(s).is_ok_and(|(h, _)| h.contains('.') && !h.starts_with('.') && !h.ends_with('.')) }

/// Composer's third way to begin. There is no pretend controller here, and this says so where Composer has it.
fn virtual_ui(ui: &mut Ui, cx: &mut Cx) {
    crate::wrap(ui, "For designing a house before its controller is there.");
    ui.add_space(4.0);
    crate::wrap(ui, "Composer opens a pretend controller for this. This program has none. Plan takes its place: put in the floors, rooms, devices and connections there, and send all of it to the real controller when you have one.");
    ui.add_space(4.0);
    crate::wrap(ui, "Programming cannot be made or tried without a controller.");
    ui.add_space(8.0);
    if button_with(ui, Icon::Edit, "Open Plan", Tone::Primary, true, "").clicked() { cx.publish(Msg::Show("plan")) }
}
/// The columns of the list. A small window keeps the name readable and leaves out what matters least.
fn columns(width: f32) -> &'static [Column] {
    const ALL: &[Column] = &[Column::new("name", "System", 170.0).grow(), Column::new("address", "Address", 150.0), Column::new("version", "Version", 70.0), Column::new("status", "Status", 112.0), Column::new("at", "Last used", 128.0)];
    const SMALL: &[Column] = &[Column::new("name", "System", 170.0).grow(), Column::new("address", "Address", 130.0), Column::new("at", "Last used", 120.0)];
    if width < 620.0 { SMALL } else { ALL }
}
/// Marked look only? By the controller's own id where both sides know it, else by the address.
fn is_marked(marks: &[(String, String)], uuid: &str, host: &str) -> bool { marks.iter().any(|(u, h)| if u.is_empty() || uuid.is_empty() { h.eq_ignore_ascii_case(host) } else { u.eq_ignore_ascii_case(uuid) }) }
/// What was found at an address, line by line. True: the network tools are wanted.
fn check_ui(ui: &mut Ui, c: &Check) -> bool {
    let v = match &c.said {
        None => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Looking what answers there..."); }); return false }
        Some(Err(e)) => { states::note(ui, Icon::Warning, e); return false }
        Some(Ok(v)) => v,
    };
    states::note(ui, if v["good"] == true { Icon::Ok } else { Icon::Warning }, v["text"].as_str().unwrap_or(""));
    for s in v["steps"].as_array().into_iter().flatten() {
        let name = match s["port"].as_u64() { Some(p) => format!("{} (port {p})", s["what"].as_str().unwrap_or("")), None => s["what"].as_str().unwrap_or("").to_string() };
        ui.horizontal(|ui| {
            match s["ok"].as_bool() { Some(true) => Icon::Ok, Some(false) => Icon::Error, None => Icon::Help }.show(ui);
            let r = controls::hint(ui, &format!("{name}: {}", s["says"].as_str().unwrap_or("")));
            if let Some(w) = s["why"].as_str() { r.on_hover_text(w); }
        });
    }
    controls::link(ui, "Open the network tools").on_hover_text("Every device on this network, ping, ports and the controller in detail").clicked()
}
const NO_ROW: &str = "Select a system in the list first";
const GET: &str = "Get my certificate";
const LICENSE: &str = "The certificate takes one Composer Pro license, unless this computer has one already.";
/// The same, where the sign-in is kept as well.
const LICENSE_KEPT: &str = "The certificate takes one Composer Pro license, unless this computer has one already. The sign-in is kept in the password store of this computer, or in a private file where there is none.";
impl Parts {
    /// The addresses that are marked look only. They are kept with the session's own list, so a mark holds for an AI
    /// without this window too. Read from its file now and then, not in every frame.
    fn marks(&mut self, cx: &Cx) -> Vec<(String, String)> {
        if let Some((at, v)) = &self.start.marks && at.elapsed().as_secs() < 2 { return v.clone() }
        let v: Vec<(String, String)> = cx.ops.session().and_then(|s| s.systems().list().ok()).unwrap_or_default().into_iter().filter(|s| s.read_only).map(|s| (s.uuid, s.host)).collect();
        self.start.marks = Some((std::time::Instant::now(), v.clone()));
        v
    }
    fn rows(&self, marks: &[(String, String)], status: &Value, houses: &[House]) -> Vec<Row> {
        let d = self.desk.get();
        let look = |host: &str| is_marked(marks, "", host);
        let on = status["state"] == "connected";
        let link = d.link.as_ref().map(|l| l.id.clone());
        let now = (status["director"]["uuid"].as_str().unwrap_or(""), status["host"].as_str().unwrap_or(""), status["port"].as_u64().unwrap_or(0) as u16);
        let mut v: Vec<Row> = d.keep.systems.iter().map(|s| Row { from: From::Used, name: s.name.clone(), host: s.host.clone(), port: s.port, version: s.version.clone(), at: s.at, cert: s.cert.clone(), key: s.key.clone(), look: is_marked(marks, &s.uuid, &s.host), seen: None, open: on && link.is_none() && s.is(now.0, now.1, now.2), uuid: s.uuid.clone(), house: houses::named(houses, s).cloned(), shared: d.keep.systems.iter().filter(|o| o.at(&s.host, s.port)).count() > 1 }).collect();
        for f in &d.found {
            let s = |k: &str| f[k].as_str().unwrap_or("").to_string();
            let says = [s("model"), s("host")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ");
            // A system that is known already is one row: it says that it answered, and what it is.
            let house = houses::whose(houses, &s("host")).cloned();
            let mut known = false;
            for r in v.iter_mut().filter(|r| r.host.eq_ignore_ascii_case(&s("ip")) || !s("host").is_empty() && r.host.eq_ignore_ascii_case(&s("host"))) { r.seen = Some(says.clone()); if !r.shared && house.is_some() { r.house = house.clone() } known = true }
            if known || !(self.start.every || f["likely"] == true) { continue }
            // Whose house it is, where OvrC knows its controller. Else only what the controller says of itself.
            v.push(Row { from: From::Found, name: house.as_ref().map_or(says.clone(), House::called), look: look(&s("ip")), host: s("ip"), port: 5021, version: String::new(), at: 0, cert: String::new(), key: String::new(), seen: Some(says), open: false, uuid: String::new(), house, shared: false })
        }
        // By name: the account sends them in no order a person would look for.
        let mut remote: Vec<&crate::desk::Remote> = d.keep.remote.iter().collect();
        remote.sort_by(|a, b| kit::table::natural(&a.name, &b.name));
        v.extend(remote.into_iter().map(|r| Row { from: From::Remote, name: r.name.clone(), host: r.id.clone(), port: 0, version: String::new(), at: 0, cert: String::new(), key: String::new(), look: look(&r.id), seen: None, open: on && link.as_deref() == Some(&r.id), uuid: String::new(), house: houses.iter().find(|h| h.controller.eq_ignore_ascii_case(&r.id)).cloned(), shared: false }));
        // The houses in OvrC that stand in none of these rows.
        let there: std::collections::HashSet<String> = v.iter().filter_map(|r| r.house.as_ref().map(|h| h.location_id.clone())).collect();
        v.extend(houses.iter().filter(|h| !there.contains(&h.location_id)).map(|h| Row { from: From::Ovrc, name: h.called(), host: h.controller.clone(), port: 0, version: String::new(), at: 0, cert: String::new(), key: String::new(), look: !h.controller.is_empty() && look(&h.controller), seen: None, open: on && !h.controller.is_empty() && link.as_ref().is_some_and(|l| l.eq_ignore_ascii_case(&h.controller)), uuid: String::new(), house: Some(h.clone()), shared: false }));
        v
    }
    /// Refresh: who answers on this network, and what the account knows when one is signed in.
    pub(crate) fn search(&mut self, cx: &mut Cx) {
        if self.jobs.running(|t| matches!(t, Todo::Discover)) { return }
        if self.start.problem.as_ref().is_some_and(|p| p.again.is_none()) { self.start.problem = None }
        self.jobs.start(Todo::Discover, cx.run("shell", "discover", json!({ "seconds": 5 })));
        self.ask_account(cx);
    }
    fn signed_in(&self) -> bool { self.desk.get().cloud.as_ref().is_some_and(|c| c.is_signed_in()) }
    /// What the account knows, when one is signed in.
    fn ask_account(&mut self, cx: &mut Cx) {
        if self.signed_in() && !self.jobs.running(|t| matches!(t, Todo::Systems)) { self.jobs.start(Todo::Systems, cx.run("shell", "account_systems", json!({}))) }
    }
    /// Mark a system of the list look only (at once), or ask before the mark is lifted.
    fn mark(&mut self, uuid: &str, host: &str, port: u16, name: &str, on: bool, cx: &mut Cx) {
        // By the controller's own id where it is known: another house can have the same address.
        if on { match cx.ops.session().map(|s| if !uuid.is_empty() && s.systems().mark(uuid, host, true).is_ok() { Ok(()) } else { s.systems().mark_before(host, port).map(|_| ()) }) { Some(Err(e)) => cx.error(&e), _ => { self.start.marks = None; cx.ok("Marked look only: nothing on it can be changed from this program") } } }
        else { self.lift = Some(Ask::new("Allow changes?", format!("\"{}\" is marked look only: nothing on it can be changed from this program. Lift the mark and allow changes again?", if name.is_empty() { host } else { name }), "Allow changes", crate::Lift::Known(uuid.to_string(), host.to_string()))) }
    }

    pub(crate) fn start_ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let all = ui.max_rect();
        let size = vec2((all.width() - 40.0).min(1060.0), (all.height() - 32.0).min(660.0));
        let r = Rect::from_center_size(all.center(), size);
        let mut u = ui.new_child(UiBuilder::new().id_salt("start").max_rect(r).layout(Layout::top_down(Align::LEFT)));
        self.connect_ui(&mut u, cx, false);
        if self.window.is_none() { let ctx = ui.ctx().clone(); self.start_ask(&ctx, cx) }
    }
    /// The same list and panel in a window over the page, while a system is open. Nothing happens to that one until
    /// another is chosen.
    pub(crate) fn switch_ui(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let all = ctx.content_rect();
        let size = vec2((all.width() - 60.0).min(1060.0), (all.height() - 70.0).min(640.0));
        let mut close = false;
        let r = egui::Modal::new(egui::Id::unique("connect")).backdrop_color(colors().shade).frame(egui::Frame::new().fill(colors().pane).stroke(egui::Stroke::new(1.0, colors().line_strong)).corner_radius(egui::CornerRadius::same(10)).inner_margin(16.0)).show(ctx, |ui| {
            ui.set_min_size(size - vec2(32.0, 32.0));
            ui.set_max_size(size - vec2(32.0, 32.0));
            close = self.connect_ui(ui, cx, true);
        });
        let asking = self.start.asking();
        self.start_ask(ctx, cx);
        // Not on a click beside it: what was typed is not lost.
        let esc = !asking && r.is_top_modal && !r.any_popup_open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if (close || esc) && self.window == Some(Window::Connect) { self.window = None }
    }
    /// True: the window was closed by its button.
    fn connect_ui(&mut self, ui: &mut Ui, cx: &mut Cx, over: bool) -> bool {
        let (c, z) = (colors(), sizes());
        let status = cx.ops.status();
        // Looks for the kept sign-in as soon as this is open, not first on the Remote System side: `cloud` is empty until
        // then, and somebody who is signed in would be told here to sign in.
        let _ = cx.read("shell", "account_status", json!({}));
        let mut close = false;
        if !self.start.filled {
            self.start.filled = true;
            self.start.host = if over { String::new() } else { status["host"].as_str().map(str::to_string).or_else(|| self.desk.get().keep.systems.iter().find(|s| s.at > 0).map(|s| if s.port == 5021 { s.host.clone() } else { format!("{}:{}", s.host, s.port) })).unwrap_or_default() };
            self.start.focus = self.start.side == Side::Local;
            // A second copy with its own settings is a test: it leaves the network alone.
            if !over && self.desk.get().keep.scan && std::env::var_os("COMPOSER_CONFIG").is_none() && cx.ops.session().is_some() { self.search(cx) }
        }
        let marks = self.marks(cx);
        let houses = self.houses(cx);
        self.name_remotes(&houses);
        let rows = self.rows(&marks, &status, &houses);
        // The list, the box and the button name the same system.
        if self.start.table.one().is_none() && self.start.side == Side::Local && self.start.table.filter.is_empty() && let Some(r) = self.typed_row(&rows) { let id = r.id(); self.start.table.select(id) }
        ui.horizontal(|ui| {
            Icon::Project.show_with(ui, 30.0, c.accent);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new("Connect to a system").font(FontId::new(z.title + 5.0, semibold())).color(c.strong));
                let page = cx.shared.after_connect.and_then(|k| cx.shared.pages.iter().find(|p| p.key == k)).map(|p| p.name.clone());
                controls::hint(ui, &if over && status["state"] == "connected" { "The open system is closed when you connect to another.".to_string() } else if let Some(p) = page { format!("{p} opens as soon as you are connected.") } else { if self.start.side == Side::Remote { "Double-click a system in the list. If it is not listed, type its controller id at the right.".into() } else { "Double-click a system in the list. If it is not listed, type its address at the right.".into() } });
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if over { close = controls::icon_button(ui, Icon::Close, "Close").clicked() }
                else if button_with(ui, Icon::Settings, "Settings", Tone::Quiet, true, "").clicked() { self.open(Tab::General) }
            });
        });
        ui.add_space(8.0);
        self.problem_ui(ui, cx, &status, &rows);
        let mut body = ui.available_rect_before_wrap();
        // Without a system: what can be done all the same, on one quiet line under both.
        let alone: Vec<(&'static str, String)> = cx.shared.pages.iter().filter(|p| p.alone && !over).map(|p| (p.key, p.name.clone())).collect();
        if !over {
            let line = Rect::from_min_max(pos2(body.left(), body.bottom() - 26.0), body.max);
            body.max.y = line.top() - 6.0;
            let mut u = ui.new_child(UiBuilder::new().id_salt("alone").max_rect(line).layout(Layout::left_to_right(Align::Center)));
            u.spacing_mut().item_spacing.x = 14.0;
            // As at the foot of Composer's own first window.
            u.with_layout(Layout::right_to_left(Align::Center), |u| {
                u.spacing_mut().item_spacing.x = 14.0;
                if controls::link(u, kit::keys::quit()).clicked() { cx.publish(Msg::Run("shell.exit".into())) }
                if controls::link(u, "Check for Updates").on_hover_text("Asks whether there is a newer version of this program").clicked() { cx.publish(Msg::Run("field.updates".into())) }
                controls::hint(u, concat!("Version ", env!("CARGO_PKG_VERSION")));
            });
            let mut u = ui.new_child(UiBuilder::new().id_salt("alone pages").max_rect(line).layout(Layout::left_to_right(Align::Center)));
            u.spacing_mut().item_spacing.x = 14.0;
            if !alone.is_empty() { controls::hint(&mut u, "Without a system:"); }
            for (key, name) in alone {
                let tip = match key {
                    "plan" => "In place of Composer's Virtual System. Draw the rooms, devices and connections here and put them on a controller later. It does not run a pretend controller.",
                    "net" => "Find and test what is on this network.",
                    "ovrc" => "Your customers in OvrC and their devices: look, restart, switch an outlet, register a controller.",
                    "docs" => "Manuals and instructions.",
                    _ => "",
                };
                let r = controls::link(&mut u, &name);
                if r.clicked() { cx.publish(Msg::Show(key)) }
                if !tip.is_empty() { r.on_hover_text(tip); }
            }
        }
        let side = 350.0f32.min(body.width() * 0.42);
        let left = Rect::from_min_max(body.min, pos2(body.right() - side - 16.0, body.bottom()));
        let right = Rect::from_min_max(pos2(body.right() - side, body.top()), body.max);
        for (r, name) in [(left, "systems"), (right, "address")] {
            ui.painter().rect(r, egui::CornerRadius::same(8), c.raised, egui::Stroke::new(1.0, c.line), egui::StrokeKind::Inside);
            let mut u = ui.new_child(UiBuilder::new().id_salt(name).max_rect(r.shrink(1.0)).layout(Layout::top_down(Align::LEFT)));
            u.shrink_clip_rect(r);
            if name == "systems" { self.list(&mut u, cx, &rows) } else { self.side(&mut u, cx, &status, &rows) }
        }
        close
    }
    /// One place for what went wrong: a connection that failed or was lost, a search that did not work. The newest only.
    fn problem_ui(&mut self, ui: &mut Ui, cx: &mut Cx, status: &Value, rows: &[Row]) {
        if self.connecting(cx) && self.start.problem.as_ref().is_none_or(|p| p.again.is_some()) && !self.lost(status) { return }
        let lost = self.lost(status);
        let p = match self.start.problem.clone() {
            Some(p) => p,
            None if status["wanted"] == true && status["state"] != "connected" => {
                let Some(text) = status["error"].as_str().or(lost.then_some("")) else { return };
                let (host, port) = (status["host"].as_str().unwrap_or(""), status["port"].as_u64().unwrap_or(5021) as u16);
                let known = rows.iter().find(|r| !r.remote() && r.host.eq_ignore_ascii_case(host) && r.port == port);
                Problem { who: known.map_or_else(|| if port == 5021 { host.to_string() } else { format!("{host}:{port}") }, |r| r.called().to_string()), text: text.into(), again: Some(known.map_or_else(|| Goal { host: host.into(), port, ..Default::default() }, |r| r.goal(false))) }
            }
            None => return,
        };
        // Signed in again since: what it says is not so any more.
        if p.text == ENDED && self.signed_in() { self.start.problem = None; return }
        let lost = lost && self.start.problem.is_none();
        // Another certificate was chosen since: this one was never tried, so nothing is said about it.
        if about_certificate(&p.text) && self.start.problem.is_none() {
            let g = p.again.clone().unwrap_or_default();
            let no = self.desk.get().keep.cert_no.clone();
            if !no.is_empty() && self.certificate(&g.cert, &g.key).is_some_and(|c| proof::checked(&c.0, &c.1).as_ref().as_ref().is_ok_and(|f| f.print != no)) { return }
        }
        // What this program can see in the two files says more than what the connection said.
        let plain = if !about_certificate(&p.text) { advice(&p.text).to_string() } else {
            let g = p.again.clone().unwrap_or_default();
            match self.certificate(&g.cert, &g.key).map(|c| proof::checked(&c.0, &c.1)).as_deref() { None => advice(&p.text).to_string(), Some(Err(b)) => b.text.clone(), Some(Ok(f)) => refusal(&p.text, f) }
        };
        let said = if lost { "The connection was lost. It is being opened again by itself, and you go on where you were. If this takes longer than a restart of the controller, check the network.".to_string() } else if plain.is_empty() { area::c4_ctx::in_words(&p.text) } else { plain };
        let who = if p.again.is_none() { "Search".to_string() } else { p.who.clone() };
        let ink = if lost { colors().warn } else { colors().danger };
        let mut todo = None;
        egui::Frame::new().fill(ink.gamma_multiply(0.13)).corner_radius(egui::CornerRadius::same(6)).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_top(|ui| {
                if lost { states::busy(ui) } else { Icon::Error.show_with(ui, sizes().icon, ink); }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    let r = ui.add(egui::Label::new(if who.is_empty() { said.clone() } else { format!("{who}: {said}") }).wrap().selectable(true));
                    if said != p.text && !p.text.is_empty() { r.on_hover_text(format!("What the computer said: {}", p.text)); }
                    ui.horizontal(|ui| {
                        if button(ui, Icon::Refresh, "Try again").clicked() { todo = Some(0) }
                        if p.again.as_ref().is_some_and(|g| !g.remote) && button_with(ui, Icon::Network, "What answers there?", Tone::Quiet, true, "").on_hover_text("Looks right here whether a controller is at that address. Sends nothing to it that changes anything").clicked() { todo = Some(1) }
                        if lost && button_with(ui, Icon::Stop, "Stop trying", Tone::Quiet, true, "").clicked() { todo = Some(2) }
                    });
                    if let (Some(c), Some(g)) = (&self.start.check, &p.again) && c.address == g.host && check_ui(ui, c) { todo = Some(3) }
                });
            });
        });
        ui.add_space(8.0);
        match (todo, p.again) {
            (Some(0), Some(g)) => { self.start.problem = None; self.start.check = None; self.connect(g, cx) }
            (Some(0), None) => self.search(cx),
            (Some(1), Some(g)) => { self.start.check = Some(Check { address: g.host.clone(), said: None }); self.jobs.start(Todo::Check(g.host.clone()), cx.run("net", "controller_check", json!({ "address": g.host }))) }
            (Some(3), _) => { self.window = None; cx.publish(Msg::Show("net")); cx.publish(Msg::Other { to: "net", what: "open", data: json!("net.control4") }) }
            (Some(2), _) => { self.start.problem = None; self.leave(After::Disconnect, cx) }
            _ => {}
        }
    }
    /// The questions of this page: before a system is taken off the list, and the window to add one.
    pub(crate) fn start_ask(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        if let Some((file, paths)) = kit::Files::show(&mut self.key_file, ctx) && let Some(p) = paths.first() {
            match crate::account::take_file(file, p, &c4_core::cloud::config_dir()) { Ok(()) => { cx.ops.refresh("shell"); cx.ok("Kept in the settings folder. You can go on.") } Err(e) => cx.error(&e) }
        }
        if let Some(((remote, host, port, uuid), _)) = Ask::show(&mut self.start.forget, ctx) {
            let r = if remote { crate::account::remove(&self.desk, &host) } else { self.desk.get().forget_one(&host, port, &uuid) };
            if let Err(e) = r { cx.error(&e) } else { cx.ops.refresh("shell") }
        }
        // What answered on this network and is not in the list yet, with the name OvrC has for it.
        let near = if self.start.adding.is_none() { vec![] } else { self.near(cx) };
        let Some(a) = &mut self.start.adding else { return };
        let (mut add, mut enter, mut no) = (false, false, false);
        let ready = !a.host.trim().is_empty();
        let open = dialog::show(ctx, "Add a system", 420.0, |ui| {
            if !near.is_empty() {
                controls::hint(ui, "Found on this network. Pick one, or type an address:");
                for (ip, name, says) in &near { ui.horizontal(|ui| {
                    Icon::Network.show(ui);
                    if controls::link(ui, if name.is_empty() { ip } else { name }).on_hover_text("Fills in its address and its name").clicked() { (a.host, a.name, a.error) = (ip.clone(), name.clone(), String::new()) }
                    controls::hint(ui, &if name.is_empty() { says.clone() } else { format!("{ip}  {says}") });
                }); }
                ui.add_space(4.0);
            }
            ui.label(RichText::new("Address").font(small()).color(colors().muted));
            let f = controls::field(ui, &mut a.host, "192.0.2.10 or a name on this network", 0.0);
            if std::mem::take(&mut a.fresh) { f.request_focus() }
            ui.label(RichText::new("Name (optional)").font(small()).color(colors().muted));
            let n = controls::field(ui, &mut a.name, "Lake Cabin", 0.0);
            enter = (f.lost_focus() || n.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
            if f.changed() { a.error.clear() }
            if !a.error.is_empty() { states::note(ui, Icon::Error, &a.error) }
            controls::hint(ui, "It is kept in the list. Nothing is sent to it until you connect.");
        }, |ui| {
            add = button_with(ui, Icon::None, "Add", Tone::Primary, ready, "Type its address first").clicked();
            no = button_with(ui, Icon::None, "Cancel", Tone::Normal, true, "").clicked();
        });
        if (add || enter) && !a.host.trim().is_empty() {
            match split_host(&a.host) {
                Err(e) => a.error = e,
                Ok((host, port)) => {
                    // An address that is there already is selected, not added twice.
                    self.desk.get().add_system(&host, port, a.name.trim());
                    self.start.adding = None;
                    self.start.table.filter.clear();
                    let uuid = self.desk.get().keep.systems.iter().find(|s| s.at(&host, port)).map(|s| s.uuid.clone()).unwrap_or_default();
                    self.start.table.select(row_key(false, &host, port, &uuid));
                    self.start.host = if port == 5021 { host } else { format!("{host}:{port}") };
                    self.start.side = Side::Local;
                }
            }
        } else if no || !open { self.start.adding = None }
    }

    /// The controllers that the search found and that are not in the list: address, name in OvrC, what it says of itself.
    fn near(&mut self, cx: &Cx) -> Vec<(String, String, String)> {
        let houses = self.houses(cx);
        self.rows(&[], &Value::Null, &houses).into_iter().filter(|r| r.from == From::Found).take(8).map(|r| (r.host.clone(), r.house.as_ref().map(House::called).unwrap_or_default(), r.seen.unwrap_or_default())).collect()
    }
    /// The certificate a connection takes: the system's own, the usual one, or the one the program was started with.
    pub(crate) fn certificate(&self, cert: &str, key: &str) -> Option<Pair> {
        let d = self.desk.get();
        let env = |k: &str| std::env::var(k).unwrap_or_default();
        [(cert.to_string(), key.to_string()), (d.keep.cert.clone(), d.keep.key.clone()), (env("C4_CERT"), env("C4_KEY"))].into_iter().find(|p| !p.0.trim().is_empty() || !p.1.trim().is_empty())
    }
    /// The row whose address stands in the box.
    /// Two houses with one address: the one that is selected.
    fn typed_row<'a>(&self, rows: &'a [Row]) -> Option<&'a Row> {
        let (h, p) = split_host(&self.start.host).ok()?;
        let mut all = rows.iter().filter(|r| !r.remote() && r.port == p && r.host.eq_ignore_ascii_case(&h));
        let first = all.next()?;
        let one = self.start.table.one();
        Some(all.find(|r| Some(r.id()) == one).filter(|_| Some(first.id()) != one).unwrap_or(first))
    }
    /// What was picked in the list goes into the box at the right.
    fn picked(&mut self, r: &Row) {
        self.start.look_only = false;
        self.start.aside = None;
        if r.remote() { self.start.side = Side::Remote } else { self.start.side = Side::Local; self.start.host = r.address(); self.start.shut() }
    }
    /// The words in "Find a system" changed. A system they hide is not the one that is meant: it leaves the box and the
    /// button at the right too, and comes back when nothing is looked for any more.
    fn follow(&mut self, rows: &[Row]) {
        let words = self.start.table.filter.trim().to_string();
        if words.is_empty() {
            if let Some(host) = self.start.aside.take() && self.start.host.trim().is_empty() { self.start.host = host }
            return;
        }
        if self.start.table.one().is_some_and(|id| !rows.iter().any(|r| r.id() == id && hits(r, &words))) { self.start.table.selected.clear(); self.start.table.cursor = None }
        if self.typed_row(rows).is_some_and(|r| !hits(r, &words)) { let s = &mut self.start; s.aside = Some(std::mem::take(&mut s.host)) }
    }
    fn list(&mut self, ui: &mut Ui, cx: &mut Cx, rows: &[Row]) {
        let cols = columns(ui.available_width());
        let searching = self.jobs.running(|t| matches!(t, Todo::Discover));
        let busy = self.connecting(cx);
        let id = |i: usize| rows[i].id();
        let pick = |id: i64| rows.iter().find(|r| r.id() == id);
        let mut todo = None;
        let mut mark = None;
        let mut show = None;
        let mut account = false;
        let mut typed = false;
        controls::toolbar(ui, |ui| {
            let f = controls::search(ui, &mut self.start.table.filter, "Find a system", ui.available_width());
            typed = f.changed();
            // Find and connect without the mouse: up and down move in the list, Enter opens.
            if f.has_focus() { for (k, down) in [(Key::ArrowDown, true), (Key::ArrowUp, false)] { if ui.input(|i| i.key_pressed(k)) && self.start.table.step(down, id) && let Some(r) = self.start.table.one().and_then(pick) { self.picked(r) } } }
            if f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !busy && let Some(r) = self.start.table.one().and_then(pick).filter(|r| hits(r, &self.start.table.filter)) { todo = Some((true, r.clone())) }
        });
        if typed { self.follow(rows) }
        let foot = sizes().bar + 6.0;
        let r = ui.available_rect_before_wrap();
        let area = Rect::from_min_max(r.min, pos2(r.right(), r.bottom() - foot));
        let mut u = ui.new_child(UiBuilder::new().id_salt("table").max_rect(area));
        let want = self.start.table.filter.trim().to_string();
        let none = !rows.iter().any(|r| hits(r, &want));
        if none {
            let nothing = self.start.searched && self.desk.get().found.is_empty();
            // Beside Remote System this network is nothing to the list: there the account is asked, or nobody.
            let (remote, signed) = (self.start.side == Side::Remote, self.signed_in());
            let asking = self.jobs.running(|t| matches!(t, Todo::Systems));
            let (title, text, ways): (String, &str, Vec<(Icon, &str)>) = if !want.is_empty() {
                (format!("No system matches \"{want}\""), if is_address(&want) { "It is an address. Use it to connect to a new system." } else if remote { "To add a new one, type its controller id at the right." } else { "To connect to a new one, type its address at the right." }, if is_address(&want) { vec![(Icon::Connect, "Use this address")] } else { vec![] })
            } else if remote {
                ("No systems here yet".into(), if signed { "Your account knows the systems of your dealer. One can also be added by its controller id at the right." } else { "After you sign in at the right, the systems of your dealer account come into this list." }, if signed { vec![(Icon::Refresh, if asking { "Asking..." } else { "Ask the account" })] } else { vec![] })
            } else if nothing && !searching {
                ("No controller answered".into(), "Check that this computer is on the customer's network. A controller on another network does not show up here, but its address can still be typed.", vec![(Icon::Refresh, "Look again"), (Icon::Edit, "Type an address")])
            } else {
                ("No systems here yet".into(), "Look for controllers on this network, or type an address at the right. Every system you connect to is kept in this list.", vec![(Icon::Refresh, if searching { "Searching..." } else { "Look on this network" }), (Icon::Edit, "Type an address")])
            };
            match states::offer(&mut u, Icon::Controller, &title, text, &ways) {
                // The address is only put into its box: look only can still be chosen before anything is sent.
                Some(0) if !want.is_empty() => { self.start.host = want; self.start.table.filter.clear(); self.start.side = Side::Local; self.start.focus = true }
                Some(0) if remote => self.ask_account(cx),
                Some(0) => self.search(cx),
                Some(_) => { self.start.side = Side::Local; self.start.focus = true }
                None => {}
            }
        } else {
            let out = self.start.table.view(cols, rows.len(), id).single()
                .icon(|i| match rows[i].from { _ if rows[i].look => (Icon::Lock, None), From::Ovrc => (Icon::Site, None), From::Remote => (Icon::Cloud, None), From::Found => (Icon::Network, None), From::Used => (Icon::Controller, None) })
                .text(|i, col| -> Cow<str> { let r = &rows[i]; match cols[col].key {
                    "name" => { let n = if r.name.is_empty() { "No name yet" } else { &r.name }; if r.look { format!("{n}  (look only)").into() } else { n.to_string().into() } }
                    "address" => r.address().into(),
                    "version" => r.version.split('.').take(3).collect::<Vec<_>>().join(".").into(),
                    // Only what was checked: nothing here says that a system is off.
                    "status" => if r.open { "Open now" } else if r.from == From::Ovrc { "In OvrC" } else if r.from == From::Remote { "Remote" } else if r.seen.is_some() { "On this network" } else if searching { "Searching..." } else { "" }.into(),
                    _ => kit::when::secs(r.at).short().into(),
                } })
                .tip(|i| { let r = &rows[i]; let of = r.house.as_ref().filter(|_| r.from != From::Ovrc).map(|h| format!("\nIn OvrC: {}", h.called())).unwrap_or_default(); let said = if r.open { "This system is open.".into() } else if r.from == From::Ovrc { format!("One of your houses in OvrC{}.{}", r.house.as_ref().filter(|h| !h.address.is_empty()).map(|h| format!(", {}", h.address)).unwrap_or_default(), if r.reachable() { " It is opened through your account." } else { " Double-click to see it there. OvrC names no controller for it, so it cannot be opened from here." }) } else if r.from == From::Remote { "Reached through your account. Its state shows when you connect.".into() } else if r.shared { "More than one house in this list has this address. Which one answers shows when you connect, and you are told if it is another one.".into() } else { r.seen.as_ref().map(|s| if s.is_empty() { "Answered the last search.".to_string() } else { format!("Answered the last search: {s}") }).unwrap_or_default() }; format!("{said}{of}").trim().to_string() })
                // The newest by its time, not by how the date is written; and a name is found by its name.
                .number(|i, col| (cols[col].key == "at" && rows[i].at > 0).then_some(rows[i].at))
                .find(|i| says(&rows[i]).into()).show(&mut u);
            if out.changed && let Some(r) = self.start.table.one().and_then(pick) { self.picked(r) }
            // One left while typing: that is the one that is meant, and the button names it before Enter is pressed.
            if typed && !want.is_empty() && let [one] = self.start.table.shown() { let r = &rows[*one]; self.start.table.select(r.id()); self.picked(r) }
            out.menu(|ui, id| {
                let Some(r) = pick(id) else { return };
                if menu::item_with(ui, Icon::Connect, "Connect", "", None, if busy { "Already connecting" } else if r.open { "It is open already" } else if !r.reachable() { "OvrC names no controller for this house" } else { "" }).clicked() { todo = Some((true, r.clone())) }
                if r.reachable() && menu::item(ui, Icon::Copy, if r.remote() { "Copy the controller id" } else { "Copy the address" }, "").clicked() { ui.ctx().copy_text(r.address()) }
                if r.reachable() && !r.open && menu::item_with(ui, Icon::Lock, "Look only (nothing can be changed)", "", Some(r.look), "").clicked() { mark = Some((r.uuid.clone(), r.host.clone(), r.port, r.name.clone(), !r.look)) }
                if let Some(h) = &r.house && menu::item(ui, Icon::Site, "Show in OvrC", "").clicked() { show = Some(h.clone()) }
                if menu::item_with(ui, Icon::Account, "Register, unregister, move in OvrC", "", None, if r.open { "" } else { "Connect to it first" }).clicked() { account = true }
                menu::separator(ui);
                if menu::item_with(ui, Icon::Remove, "Remove...", "", None, if r.from == From::Found { "It was only found on the network, it is not kept" } else if r.from == From::Ovrc { "It comes from OvrC, it is not kept here" } else { "" }).clicked() { todo = Some((false, r.clone())) }
            });
            if let Some(r) = out.activated.and_then(pick) { todo = Some((true, r.clone())) }
        }
        let one = self.start.table.one().and_then(pick).filter(|r| hits(r, &self.start.table.filter));
        let kept = one.filter(|r| matches!(r.from, From::Used | From::Remote));
        // As at the foot of Composer's list.
        let mut f = ui.new_child(UiBuilder::new().id_salt("foot").max_rect(Rect::from_min_max(pos2(r.left() + 10.0, r.bottom() - foot), pos2(r.right() - 10.0, r.bottom()))).layout(Layout::left_to_right(Align::Center)));
        f.painter().hline(r.x_range(), r.bottom() - foot, egui::Stroke::new(1.0, colors().line));
        if button(&mut f, Icon::Add, "Add...").on_hover_text("Put a system in the list by its address, without connecting").clicked() { self.start.adding = Some(Adding { fresh: true, host: if is_address(&self.start.table.filter) { self.start.table.filter.trim().into() } else { String::new() }, ..Default::default() }) }
        let why = match one.map(|r| &r.from) { Some(From::Ovrc) => "It comes from OvrC, it is not kept here", Some(_) => "It was only found on the network, it is not kept", None => NO_ROW };
        let del = kept.is_some() && self.leaving.is_none() && self.lift.is_none() && !self.start.asking() && self.window.is_none_or(|w| w == Window::Connect) && !f.ctx().text_edit_focused() && f.input(|i| i.key_pressed(Key::Delete));
        let gone = button_with(&mut f, Icon::Remove, "Remove", Tone::Normal, kept.is_some(), why);
        if (gone.clicked() || del) && let Some(r) = kept { todo = Some((false, r.clone())) }
        if kept.is_some() { gone.on_hover_text("Only forgets it on this computer. The controller is not touched."); }
        // Beside Remote System only the account is asked: what this network answers is nothing to that list.
        if self.start.side == Side::Remote {
            let (signed, asking) = (self.signed_in(), self.jobs.running(|t| matches!(t, Todo::Systems)));
            if button_with(&mut f, Icon::Refresh, if asking { "Asking..." } else { "Refresh" }, Tone::Normal, signed && !asking, if signed { "One moment" } else { "Sign in first" }).on_hover_text("Asks the account for its systems").clicked() { self.ask_account(cx) }
        } else if button_with(&mut f, Icon::Refresh, if searching { "Searching..." } else { "Refresh" }, Tone::Normal, !searching, "One moment").on_hover_text("Looks for controllers on this network for five seconds. Nothing is changed on them.").clicked() { self.search(cx) }
        f.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let other = self.desk.get().found.iter().filter(|f| f["likely"] != true).count();
            if other > 0 { controls::switch(ui, &mut self.start.every, &format!("Show {other} other device{}", if other == 1 { "" } else { "s" })); }
            else if self.start.searched && !searching && self.desk.get().found.is_empty() && !none { controls::hint(ui, "Nothing found on this network"); }
        });
        if let Some((uuid, host, port, name, on)) = mark { self.mark(&uuid, &host, port, &name, on, cx) }
        if let Some(h) = show { self.show_house(&h, cx) }
        // The controller's card in the tab OvrC: everything about its Control4 account is there.
        if account { self.window = None; cx.publish(area::Msg::Show("ovrc")); cx.publish(area::Msg::Other { to: "ovrc", what: "control", data: area::Value::Null }) }
        match todo {
            Some((true, r)) if r.open => self.window = None,
            Some((true, r)) if !r.reachable() => if let Some(h) = &r.house { self.show_house(h, cx) },
            Some((true, r)) => { let look = self.start.look_only; if !r.remote() { self.start.host = r.address() } self.connect(r.goal(look), cx) }
            Some((false, r)) => self.forget(r.from == From::Remote, &r.host, r.port, &r.uuid, if r.name.is_empty() { &r.host } else { &r.name }),
            None => {}
        }
    }
    fn forget(&mut self, remote: bool, host: &str, port: u16, uuid: &str, name: &str) {
        self.start.forget = Some(Ask::danger("Remove from the list?", format!("Remove \"{name}\" from this list? The controller is not touched. {} to open it.", if remote { "Its id has to be given again" } else { "Its address has to be typed again" }), "Remove", (remote, host.into(), port, uuid.into())))
    }

    fn side(&mut self, ui: &mut Ui, cx: &mut Cx, status: &Value, rows: &[Row]) {
        kit::tabs(ui, "how", &mut self.start.side, &[(Side::Local, "Local System"), (Side::Remote, "Remote System"), (Side::Virtual, "Virtual System")]);
        kit::scroll(ui, "side", |ui| controls::padded(ui, |ui| match self.start.side { Side::Local => self.by_address(ui, cx, status, rows), Side::Virtual => virtual_ui(ui, cx), Side::Remote => { let r = self.start.table.one().and_then(|id| rows.iter().find(|r| r.id() == id && r.remote())).cloned(); self.account_ui(ui, cx, Some(r)) } }));
    }
    /// The one button that connects. It says which house it opens. True when it was pressed.
    fn connect_button(&self, ui: &mut Ui, name: &str, ready: bool, busy: bool, why: &str) -> bool {
        let label = if busy { "Connecting...".to_string() } else if name.is_empty() { "Connect".into() } else { format!("Connect to {}", short(name)) };
        let mut hit = false;
        ui.horizontal(|ui| {
            let r = button_with(ui, Icon::Connect, &label, Tone::Primary, ready && !busy, why);
            hit = r.clicked();
            if short(name) != name && ready && !busy { r.on_hover_text(name); }
            if busy { states::busy(ui) }
        });
        hit
    }
    fn by_address(&mut self, ui: &mut Ui, cx: &mut Cx, status: &Value, rows: &[Row]) {
        let c = colors();
        let busy = self.connecting(cx);
        ui.label(RichText::new("Address").font(small()).color(c.muted));
        let f = controls::field(ui, &mut self.start.host, "192.0.2.10 or a name on this network", 0.0);
        // For who connects without the mouse, and for a screen reader: it is this box, whatever stands in it.
        let f = controls::named(f, "Address of the controller").on_hover_text("For a controller this computer can reach: on this network or over a VPN.");
        if std::mem::take(&mut self.start.focus) { f.request_focus() }
        if f.changed() {
            // Another address is another system: the list follows what is typed.
            match self.typed_row(rows).map(Row::id) { Some(id) => self.start.table.select(id), None => { self.start.table.selected.clear(); self.start.table.cursor = None } }
        }
        let enter = f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.add_space(4.0);
        // Look only: decided before the first byte goes to the controller.
        let typed = split_host(&self.start.host).map(|(h, _)| h).unwrap_or_default();
        let marks = self.marks(cx);
        let uuid = self.typed_row(rows).map(|r| r.uuid.clone()).unwrap_or_default();
        let marked = !typed.is_empty() && is_marked(&marks, &uuid, &typed);
        let mut look = marked || self.start.look_only;
        if controls::switch(ui, &mut look, Self::LOOK_ONLY).on_hover_text("Nothing on this system can be changed from this program, by you or by an AI, until you allow it again").changed() {
            // Lifting a mark is asked first; setting one needs no question.
            if marked && !look { let name = self.typed_row(rows).map(|r| r.called().to_string()).unwrap_or_default(); self.mark(&uuid, &typed, 5021, &name, false, cx) } else { self.start.look_only = look }
        }
        controls::hint(ui, if marked { "This system is marked look only. Nothing on it can be changed." } else if look { "Nothing on it can be changed, from the first moment on. It stays that way until you allow changes." } else { "To read a system without any risk, switch this on before you connect." });
        ui.add_space(4.0);
        // Owner mode: the one switch that takes the dealer sign-in out of the page. What opens a
        // controller then is this computer's own certificate, and the patch installed beside Connect.
        #[cfg(feature = "owner")]
        let owner = {
            let mut owner = self.desk.get().keep.owner;
            if controls::switch(ui, &mut owner, "Owner mode (skip dealer sign-in)")
                .on_hover_text("On: no dealer certificate and no sign-in. Connect with this computer's own certificate, which a controller answers once Install patch was pressed beside Connect. Off: everything as before.")
                .changed()
            {
                let mut d = self.desk.get();
                d.keep.owner = owner;
                d.changed();
            }
            owner
        };
        #[cfg(not(feature = "owner"))]
        let owner = false;
        // In order, the dealer certificate only says how long it is good. Its boxes are there when there is none, when
        // something is wrong with it, and when somebody wants another one.
        let row = self.typed_row(rows);
        let own = row.map(|r| (r.cert.clone(), r.key.clone())).filter(|p| !p.0.is_empty() || !p.1.is_empty());
        let (demo, no, signed) = { let d = self.desk.get(); (d.keep.demo, d.keep.cert_no.clone(), d.cloud.as_ref().is_some_and(|c| c.is_signed_in())) };
        let used = self.certificate(own.as_ref().map_or("", |p| &p.0), own.as_ref().map_or("", |p| &p.1));
        // Started with one that this window does not see.
        let hidden = used.is_none() && status["has_identity"] == true;
        let facts = used.as_ref().map(|p| proof::checked(&p.0, &p.1));
        let good = facts.as_deref().is_some_and(|f| f.as_ref().is_ok_and(Facts::good));
        let refused = self.start.problem.as_ref().is_some_and(|p| about_certificate(&p.text));
        let before = !refused && facts.as_deref().is_some_and(|f| f.as_ref().is_ok_and(|f| f.print == no));
        if owner {
            #[cfg(feature = "owner")]
            self.owner_line(ui);
        } else if good && !refused && !before && !self.start.change && !self.start.pick.open() {
            if facts.as_deref().is_some_and(|f| f.as_ref().is_ok_and(Facts::soon)) { cert::state(ui, used.as_ref().unwrap_or(&Pair::default()), demo) }
            let says = match facts.as_deref() { Some(Ok(f)) if !f.soon() => format!("Certificate good until {}", proof::day(f.until)), _ => "Dealer certificate".into() };
            ui.horizontal(|ui| {
                Icon::Key.show(ui);
                let r = controls::hint(ui, &says);
                if let (Some(Ok(f)), Some(p)) = (facts.as_deref(), &used) { r.on_hover_text(if demo { f.says() } else { format!("{}\n{}\n{}\n{}", f.name, f.says(), p.0, p.1) }); }
                if controls::link(ui, "Change...").on_hover_text("Choose another dealer certificate").clicked() { self.start.change = true }
            });
            if !self.start.pick.said().is_empty() { controls::hint(ui, self.start.pick.said()); }
        } else if !hidden || refused || self.start.change || self.start.pick.open() {
            if used.is_none() { if signed { if !self.start.pick.picking() && !self.start.pick.pending() { states::note(ui, Icon::Key, "This computer has no dealer certificate yet. It gets one from Control4 with your sign-in when you connect.") } controls::hint(ui, "Or choose the files, if you have them:"); } else { if !self.start.pick.picking() && !self.start.pick.pending() { states::note(ui, Icon::Key, cert::ABOUT) } if button(ui, Icon::Login, "Sign in to get it").clicked() { self.start.side = Side::Remote } ui.add_space(6.0); controls::hint(ui, "Or choose the files, if you have them:"); } }
            else if before { states::note(ui, Icon::Warning, "A controller did not accept this certificate the last time. Try once more, or choose another one.") }
            if used.is_some() { if button(ui, Icon::Key, "Get a new one with my dealer sign-in").clicked() { self.start.side = Side::Remote; self.start.get = true } ui.add_space(4.0); }
            if let Some(p) = cert::boxes(ui, used.as_ref(), &mut self.start.pick, demo) {
                // Kept at once, not only after the first connection. A system with its own gets this one as its own.
                let mut d = self.desk.get();
                let at = own.is_some().then(|| split_host(&self.start.host).ok()).flatten();
                if let Some(s) = at.and_then(|(h, port)| d.keep.systems.iter_mut().find(|s| s.at(&h, port) && s.uuid == uuid)) { (s.cert, s.key) = p } else { (d.keep.cert, d.keep.key) = p }
                d.changed();
                drop(d);
                self.start.change = false;
                if refused { self.start.problem = None }
            }
            // The clock may be what is wrong, so this stops and does not forbid.
            if !good && !self.start.pick.open() && facts.as_deref().is_some_and(|f| f.is_ok()) && !self.start.anyway && controls::link(ui, "Try with it all the same").clicked() { self.start.anyway = true }
            if self.start.change && !self.start.pick.open() && controls::link(ui, "Close").clicked() { self.start.change = false }
        }
        ui.add_space(8.0);
        let to = split_host(&self.start.host);
        let empty = self.start.host.trim().is_empty();
        let row = self.typed_row(rows);
        let open = row.is_some_and(|r| r.open);
        // One that was chosen and is not good yet is not what a connection would take: first that is settled.
        let pending = self.start.pick.pending();
        let usable = !pending && (owner || hidden || signed || facts.as_deref().is_some_and(|f| f.is_ok()));
        let why = if busy { "Connecting" } else if empty { "Select a system in the list, or type an address above." } else if let Err(e) = &to { e.as_str() } else if open { "This system is open already." }
            else if pending { "First settle the certificate above." } else if !owner && needs_certificate_first(used.is_none(), hidden, signed) { "Get or choose the dealer certificate above first. Without it no controller answers." } else if !usable { "The dealer certificate cannot be used as it is, see above." } else if !hidden && !owner && used.is_some() && !good && !self.start.anyway { "The dealer certificate has to be a newer one, see above." } else { "" };
        // Beside a grey button the reason is read, not looked for with the pointer.
        if !why.is_empty() && !busy { controls::hint(ui, why); } else if row.is_none() && !busy { controls::hint(ui, "It joins the list once it answers."); }
        let ready = why.is_empty() && usable;
        let name = if to.is_err() { String::new() } else { row.map_or_else(|| self.start.host.trim().to_string(), |r| r.called().to_string()) };
        if (self.connect_button(ui, &name, ready, busy, why) || enter && ready && !busy) && let Ok((host, port)) = &to {
            let known = row.map(|r| r.goal(false)).unwrap_or_default();
            let (cert, key) = own.unwrap_or_default();
            let g = Goal { remote: false, host: host.clone(), port: *port, cert, key, look_only: self.start.look_only && !marked, ..known };
            self.connect(g, cx)
        }
        // A house that somebody else looks after so far: that is not done by connecting, but in the tab OvrC.
        ui.add_space(10.0);
        // Owner mode: the two buttons that touch certificates, right beside Connect.
        #[cfg(feature = "owner")]
        {
            self.patch_row(ui, cx, status, busy);
            ui.add_space(10.0);
        }
        if controls::link(ui, "Another dealer has this system. Take it over...").on_hover_text("Step by step, in the tab OvrC. Nothing is sent before you say yes.").clicked() {
            self.window = None;
            cx.publish(area::Msg::Show("ovrc"));
            // What is known here goes along, so that nothing is typed twice.
            let mac = row.and_then(|r| r.house.as_ref().and_then(|h| houses::mac_in(&h.controller)).or_else(|| r.seen.as_deref().and_then(|s| s.split_whitespace().last()).and_then(houses::mac_in)));
            let name = row.filter(|r| r.from == From::Used || r.house.is_some()).map(|r| r.name.clone());
            cx.publish(area::Msg::Other { to: "ovrc", what: "takeover", data: json!({ "address": to.as_ref().ok().map(|t| t.0.clone()), "name": name, "mac": mac }) });
        }
    }

    /// Owner mode on the page, where the dealer certificate would stand: what opens the controller
    /// instead, and what is needed for it.
    #[cfg(feature = "owner")]
    fn owner_line(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            Icon::Key.show(ui);
            let r = controls::hint(ui, "This computer's own certificate is used. No dealer certificate and no sign-in.");
            if let Some(id) = cert::own_identity() { r.on_hover_text(format!("{}\n{}", id.cert_path.display(), id.key_path.display())); }
        });
        controls::hint(ui, "A controller answers it once the patch is installed: Connect below, then Install patch beside it.");
    }
    /// The line under Connect: what this controller says about the program's own certificate, with
    /// Install patch and Remove patch beside it. Both act on the open system; the session stays open.
    /// With a dealer certificate neither is needed, and nothing here is pressed by itself.
    #[cfg(feature = "owner")]
    fn patch_row(&mut self, ui: &mut Ui, cx: &mut Cx, status: &Value, busy: bool) {
        if let Some(e) = self.start.patch_error.clone() {
            states::note(ui, Icon::Warning, &e);
            return;
        }
        let live = status["state"] == "connected";
        if !live {
            if self.start.patch.is_some() { controls::hint(ui, "Connect to a system to see how it stands with this program's certificate."); }
            return;
        }
        if busy || self.jobs.running(|t| matches!(t, Todo::Patch(_))) {
            ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Working on the controller...") });
            return;
        }
        let Some(v) = self.start.patch.clone() else { controls::hint(ui, "Looking at the controller's certificates..."); return };
        let patched = v["patched"] == json!(true);
        let taken = v["connection"]["taken"].as_bool().unwrap_or(false);
        let read_only = status["read_only"] == true;
        // How many files hold it, and what the controller said about the connection with it.
        let files: Vec<String> = v["files"].as_array().map(|a| a.iter().filter_map(|f| f["exists"].as_bool().unwrap_or(false).then(|| format!("{}: {} certificate{}, {} bytes{}", f["path"].as_str().unwrap_or(""), f["certs"], if f["certs"] == json!(1) { "" } else { "s" }, f["bytes"], if f["ours"] == json!(true) { ", ours among them" } else { "" }))).collect()).unwrap_or_default();
        let says = if patched && taken { "Patch: installed. This controller takes this program's certificate, so it answers this computer without a dealer sign-in." }
            else if patched { "Patch: installed, but a connection with it is still refused. Restart the controller, then connect again." }
            else { "Patch: none. This controller was not prepared for this program's certificate yet." };
        ui.horizontal(|ui| {
            let r = controls::hint(ui, says);
            if !files.is_empty() { r.on_hover_text(files.join("\n")); }
        });
        let mut ask = None;
        ui.horizontal(|ui| {
            let why_in = if read_only { "The system is open look only: connect with changes allowed." } else if patched { "It is installed already." } else { "" };
            if button_with(ui, Icon::Ok, "Install patch", Tone::Normal, !patched && !read_only, why_in)
                .on_hover_text("Put this program's own certificate into the controller's trust, so that it answers this computer without a dealer sign-in. Every file is copied first, read back after the change, and put back if it does not match.")
                .clicked() { ask = Some("patch") }
            let why_out = if read_only { "The system is open look only: connect with changes allowed." } else if !patched { "It is not installed." } else { "" };
            if button_with(ui, Icon::Remove, "Remove patch", Tone::Normal, patched && !read_only, why_out)
                .on_hover_text("Take this program's certificate out again: every file is put back from the copy kept beside it, read back, and only then is the copy dropped.")
                .clicked() { ask = Some("unpatch") }
        });
        if let Some(op) = ask { self.jobs.start(Todo::Patch(op), cx.run("system", op, json!({}))) }
    }
    fn has_certificate(&self, cx: &Cx) -> bool { self.certificate("", "").is_some() || cx.ops.status()["has_identity"] == true }
    /// The email and the password, once for everything: the account, and the certificate where one is wanted (`with`).
    fn sign_in_form(&mut self, ui: &mut Ui, cx: &mut Cx, account: bool, with: bool, busy: bool) {
        // On unless the person switches it off, and that is remembered.
        let mut keep = !cx.settings.flag("shell.account_forget");
        let error = self.start.sign_error.clone().or_else(|| self.start.get_error.clone()).unwrap_or_default();
        let hint = if with && keep { LICENSE_KEPT } else if with { LICENSE } else if keep { "A sign-in lasts a day. When it runs out, the program signs in again by itself. It is kept in the password store of this computer, or in a private file where there is none." } else { "The password is used once and not kept. A sign-in lasts a day." };
        let out = kit::signin::SignIn::new(
            kit::signin::Field::new(&mut self.start.user, "Email of the account"),
            kit::signin::Field::new(&mut self.start.password, "Password of the account"),
        )
        .keep(account.then_some(&mut keep))
        .hint(hint)
        .error(&error)
        .busy(busy)
        .why(if busy { "Asking Control4" } else { "Type the email and the password" })
        .button(if account { "Sign in" } else { GET })
        .show(ui);
        if out.keep_changed { cx.settings.set("shell.account_forget", !keep) }
        if out.go {
            (self.start.sign_error, self.start.get_error) = (None, None);
            // Handed over in memory: arguments of ops are logged and recorded.
            self.desk.get().password = Some(crate::desk::Secret(std::mem::take(&mut self.start.password)));
            let (todo, op) = if with { (Todo::Certificate, "account_certificate") } else { (Todo::SignIn, "account_sign_in") };
            self.jobs.start(todo, cx.run("shell", op, json!({ "user": self.start.user.trim(), "keep": keep })));
        }
    }
    /// The dealer certificate of this computer, for somebody who is signed in: one button, nothing typed again.
    fn certificate_line(&mut self, ui: &mut Ui, cx: &mut Cx, s: &Value, busy: bool) {
        let have = self.has_certificate(cx);
        if have && !self.start.get && !busy {
            let until = self.certificate("", "").and_then(|p| proof::checked(&p.0, &p.1).as_ref().as_ref().ok().map(|f| proof::day(f.until)));
            ui.horizontal(|ui| {
                Icon::Key.show(ui);
                controls::hint(ui, &until.map_or("Dealer certificate".into(), |d| format!("Certificate good until {d}")));
                if controls::link(ui, "Get a new one...").clicked() { self.start.get = true }
            });
            return;
        }
        if !have { states::note(ui, Icon::Key, "This computer has no dealer certificate yet. Without it no controller answers.") }
        if s["keep"] == true {
            if let Some(e) = &self.start.get_error { states::note(ui, Icon::Error, e) }
            controls::hint(ui, LICENSE);
            if button_with(ui, Icon::Key, GET, Tone::Primary, !busy, "Asking Control4").clicked() {
                self.start.get_error = None;
                self.jobs.start(Todo::Certificate, cx.run("shell", "account_certificate", json!({ "user": s["user"], "keep": true, "kept": true })));
            }
        } else {
            if self.start.user.is_empty() { self.start.user = s["user"].as_str().unwrap_or("").into() }
            self.sign_in_form(ui, cx, false, true, busy);
        }
        if have && !busy && controls::link(ui, "Not now").clicked() { self.start.get = false; self.start.get_error = None; self.start.password.clear() }
    }
    /// Sign in, who is signed in, and the systems of the account. `row`: on the connect page the systems stand in the list at
    /// the left, and this is the one that is selected there. `None`: in the settings, with a list of its own.
    fn account_ui(&mut self, ui: &mut Ui, cx: &mut Cx, row: Option<Option<Row>>) {
        let c = colors();
        let st = cx.read("shell", "account_status", json!({}));
        let Some(s) = &st.value else {
            if let Some(e) = &st.error { states::note(ui, Icon::Error, &e.message); if button(ui, Icon::Refresh, "Try again").clicked() { cx.ops.refresh("shell") } } else { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Looking for a kept sign-in..."); }); }
            return;
        };
        let signing = self.jobs.running(|t| matches!(t, Todo::SignIn | Todo::SignOut | Todo::Certificate));
        if s["signed_in"] != true {
            let (ready, have) = (s["ready"] == true, self.has_certificate(cx));
            kit::signin::heading(ui, Icon::Account, "Sign in to your dealer account");
            kit::signin::intro(ui, if have { "For a customer's system somewhere else. Sign in with your dealer account." } else { "One sign-in opens customers' systems and gets this computer its dealer certificate." });
            if let Some(why) = s["sign_why"].as_str() { ui.add_space(4.0); states::note(ui, Icon::Error, why) }
            ui.add_space(6.0);
            if have { controls::switch(ui, &mut self.start.get, "Get a new certificate too"); }
            let with = !have || self.start.get;
            // Without the program's key only the certificate can be had. A form that cannot be sent is no form.
            if ready || with { self.sign_in_form(ui, cx, ready, with, signing); }
            if !ready { ui.add_space(6.0); self.missing(ui, cx, s); return }
            if let Some(Some(r)) = &row { ui.add_space(8.0); controls::hint(ui, &format!("Sign in first, then connect to \"{}\".", r.called())); self.connect_button(ui, r.called(), false, false, "Sign in first"); }
            return;
        }
        ui.horizontal(|ui| {
            Icon::Account.show_with(ui, 22.0, c.accent);
            ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 0.0; ui.label(RichText::new(s["user"].as_str().unwrap_or("Signed in")).color(c.strong)); let t = s["expires_at"].as_i64().map(kit::when::secs); if s["keep"] == true { controls::hint(ui, "You stay signed in on this computer"); } else if let Some(t) = t { controls::hint(ui, &format!("Signed in until {}", t.short())); } });
        });
        ui.horizontal(|ui| {
            let mut out = button_with(ui, Icon::Logout, "Sign out", Tone::Normal, !signing, "One moment").clicked();
            if button_with(ui, Icon::Users, "Switch account", Tone::Normal, !signing, "One moment").clicked() { self.start.user.clear(); out = true }
            if out { self.jobs.start(Todo::SignOut, cx.run("shell", "account_sign_out", json!({}))) }
        });
        self.certificate_line(ui, cx, s, self.jobs.running(|t| matches!(t, Todo::Certificate)));
        let busy = self.connecting(cx);
        if s["remote_ready"] != true { self.missing(ui, cx, s) }
        let able = s["remote_ready"] == true;
        if let Some(row) = &row {
            ui.add_space(6.0);
            let mut look = self.start.look_only || row.as_ref().is_some_and(|r| r.look);
            if controls::switch(ui, &mut look, Self::LOOK_ONLY).on_hover_text("Nothing on this system can be changed from this program, by you or by an AI, until you allow it again").changed() { match row.as_ref().filter(|r| r.look && !look) { Some(r) => self.mark("", &r.host, 0, r.called(), false, cx), None => self.start.look_only = look } }
            if row.as_ref().is_some_and(|r| r.look) { controls::hint(ui, "This system is marked look only. Nothing on it can be changed."); }
            if row.is_none() { controls::hint(ui, "Select a remote system in the list. Refresh asks the account for its systems."); }
            let open = row.as_ref().is_some_and(|r| r.open);
            let known = row.as_ref().is_none_or(Row::reachable);
            if !known { controls::hint(ui, "OvrC names no controller for this house. Open it there to see why, or connect by its address."); }
            if let Some(h) = row.as_ref().and_then(|r| r.house.clone()) && button(ui, Icon::Site, "Show in OvrC").clicked() { self.show_house(&h, cx) }
            if self.connect_button(ui, row.as_ref().map_or("", |r| r.called()), row.is_some() && able && !open && known, busy, if row.is_none() { NO_ROW } else if !known { "OvrC names no controller for this house" } else if open { "This system is open already" } else { "Something is missing, see above" }) && let Some(r) = row { let look = self.start.look_only; self.connect(r.goal(look), cx) }
        } else {
            controls::heading(ui, "Systems of this account");
            let list = s["systems"].as_array().cloned().unwrap_or_default();
            if list.is_empty() { controls::hint(ui, "None yet. Refresh asks the account, or add one by its controller id."); }
            for r in &list {
                let (id, name) = (r["id"].as_str().unwrap_or(""), r["name"].as_str().unwrap_or(""));
                ui.push_id(id, |ui| ui.horizontal(|ui| {
                    Icon::Cloud.show(ui);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if controls::icon_button(ui, Icon::Remove, &format!("Remove {}", if name.is_empty() { id } else { name })).clicked() { self.forget(true, id, 0, "", if name.is_empty() { id } else { name }) }
                        if button_with(ui, Icon::None, "Connect", Tone::Normal, able && !busy, if busy { "Already connecting" } else { "Something is missing, see above" }).clicked() { self.connect(Goal { remote: true, host: id.into(), name: name.into(), ..Default::default() }, cx) }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| { ui.add(egui::Label::new(if name.is_empty() { id } else { name }).truncate()).on_hover_text(id); });
                    });
                }));
            }
            if button_with(ui, Icon::Refresh, "Refresh", Tone::Normal, !self.jobs.running(|t| matches!(t, Todo::Systems)), "Asking").on_hover_text("Asks the account for its systems").clicked() { self.jobs.start(Todo::Systems, cx.run("shell", "account_systems", json!({}))) }
        }
        controls::heading(ui, "Add one by its id");
        // Nobody has to type an id that is known: the controller that is open, and those OvrC names.
        let ids: Vec<String> = self.desk.get().keep.remote.iter().map(|r| r.id.clone()).collect();
        let have = |id: &str| ids.iter().any(|i| i.eq_ignore_ascii_case(id));
        let mut known: Vec<(String, String)> = self.open_id(cx).filter(|id| !have(id)).map(|id| (id, if cx.shared.project.is_empty() { "The system that is open".to_string() } else { cx.shared.project.clone() })).into_iter().collect();
        let houses = self.houses(cx);
        for h in houses.iter().filter(|h| !h.controller.is_empty() && !have(&h.controller)) { if !known.iter().any(|k| k.0.eq_ignore_ascii_case(&h.controller)) { known.push((h.controller.clone(), h.called())) } }
        let words = format!("{} {}", self.start.remote_id, self.start.remote_name).to_lowercase();
        let all = known.len();
        known.retain(|(id, name)| { let t = format!("{id} {name}").to_lowercase(); words.split_whitespace().all(|w| t.contains(w)) && !id.eq_ignore_ascii_case(self.start.remote_id.trim()) });
        if all > 0 {
            for (id, name) in known.iter().take(6) { ui.horizontal(|ui| { Icon::Cloud.show(ui); if controls::link(ui, name).on_hover_text(id).clicked() { (self.start.remote_id, self.start.remote_name) = (id.clone(), name.clone()) } }); }
            if known.len() > 6 { controls::hint(ui, &format!("And {} more. Type a part of the name below.", known.len() - 6)); }
        }
        let f = controls::field(ui, &mut self.start.remote_id, "Controller id, like control4_ea1_000FFF000000", 0.0);
        controls::named(f, "Controller id");
        let f = controls::field(ui, &mut self.start.remote_name, "Name to show", 0.0);
        controls::named(f, "Name to show");
        if button_with(ui, Icon::Add, "Add system", Tone::Normal, !self.start.remote_id.trim().is_empty(), "Type the controller id first").clicked() {
            self.jobs.start(Todo::RemoteAdd, cx.run("shell", "remote_add", json!({ "id": self.start.remote_id.trim(), "name": self.start.remote_name.trim() })));
            self.start.remote_id.clear();
            self.start.remote_name.clear();
        }
    }
    /// Signing in, or opening a remote system, is not possible yet: said plainly, with what works in its place first.
    fn missing(&mut self, ui: &mut Ui, cx: &mut Cx, s: &Value) {
        let (file, folder) = (if s["needs"] == "control4-ca.pem" { "control4-ca.pem" } else { "app-key" }, s["folder"].as_str().unwrap_or(""));
        states::note(ui, Icon::Info, if file == "app-key" { "Remote sign-in is not possible on this computer yet." } else { "Opening a remote system is not possible on this computer yet." });
        controls::hint(ui, "What works now: open the VPN to the customer's network and connect with Local System, or use Composer for this one.");
        if button(ui, Icon::Connect, "Use Local System").clicked() { if self.window == Some(Window::Settings) { cx.publish(Msg::Run("shell.connect".into())) } self.start.side = Side::Local; self.start.focus = true }
        ui.add_space(6.0);
        controls::hint(ui, s["why"].as_str().unwrap_or("Signing in is not set up on this computer."));
        ui.horizontal_wrapped(|ui| {
            if button(ui, Icon::Open, "Choose the file...").clicked() { self.key_file = Some(kit::Files::open(&format!("Choose the file \"{file}\""), "Use this file", file)) }
            if !folder.is_empty() && button_with(ui, Icon::None, "Open the folder", Tone::Quiet, true, "").on_hover_text(folder).clicked() && let Err(e) = std::fs::create_dir_all(folder).map_err(|e| e.to_string()).and_then(|()| kit::outside::open(folder)) { cx.error(&area::AreaError::internal(e)) }
        });
    }
    /// Settings > Dealer Account.
    pub(crate) fn account_page(&mut self, ui: &mut Ui, cx: &mut Cx) { self.account_ui(ui, cx, None) }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_failed_connection_says_what_to_do() {
        for (e, w) in [("connection refused", "Nothing answers"), ("no reply to TLS handshake in time", "did not answer"), ("The controller did not answer in time.", "Wait a minute"), ("connect timed out", "cannot reach"), ("failed to lookup address", "not known"), ("sslv3 alert bad certificate", "certificate")] { assert!(advice(e).contains(w), "{e}: {}", advice(e)) }
        assert_eq!(advice("something else"), "");
        assert!(!about_certificate("No client certificate is set. Choose the certificate and key files first.") && advice("No client certificate is set. Choose").starts_with("Choose the dealer"));
        assert!(about_certificate("sslv3 alert bad certificate") && !about_certificate("connection refused"));
    }
    #[test]
    fn a_signed_in_person_with_no_certificate_can_still_connect() {
        // No certificate, nothing hidden, SIGNED IN: not blocked — a certificate is fetched from Control4 on connect.
        assert!(!needs_certificate_first(true, false, true));
        // No certificate and NOT signed in: must get or choose the certificate first.
        assert!(needs_certificate_first(true, false, false));
        // A certificate is present: never blocked on this account, signed in or not.
        assert!(!needs_certificate_first(false, false, false) && !needs_certificate_first(false, false, true));
        // One is hidden (started with C4_CERT/C4_KEY the window can't see): not blocked either.
        assert!(!needs_certificate_first(true, true, false));
    }
    #[test]
    fn a_name_fits_its_button_and_an_address_is_known() {
        assert_eq!((short("Lake Cabin").as_str(), short("The Very Long Name Of A House By The Lake").as_str()), ("Lake Cabin", "The Very Long Name Of A Ho...".replace("Ho...", "H...").as_str()));
        assert!(is_address("192.0.2.10") && is_address("shop.local:6000") && !is_address("cabin") && !is_address("lake cabin") && !is_address("St. Moritz"));
    }
}
