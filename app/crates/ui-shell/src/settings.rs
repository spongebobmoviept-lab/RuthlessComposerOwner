//! File > Settings: the look, the program, the account, the AI, about.
//!
//! It stands at the right without a shade, so that a theme is seen on the whole program at once.
use crate::desk::{Access, now};
use crate::setup::{self, App, State};
use crate::themes::{Design, MATCH, Shades};
use crate::windows::about;
use crate::{Parts, Tone, Window, button, button_with, wrap};
use area::log::{Entry, Level, Source, log};
use area::{AreaError, Cx, json};
use egui::{Align, Align2, Color32, Context, CornerRadius, Id, Layout, Modal, Rect, RichText, Sense, Stroke, StrokeKind, Ui, vec2};
use kit::theme::{Colors, Density, parse_hex, small, to_hex};
use kit::{Ask, Icon, colors, controls, pickers, states, toast};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tab { #[default] Look, General, SignIns, Account, Ai, About }
#[derive(Clone)]
enum What { Rename(String), Remove(String), Allow, Join(usize), Leave(usize) }
type Found = Arc<Mutex<Option<Vec<App>>>>;

#[derive(Default)]
pub struct Settings {
    pub tab: Tab,
    ask: Option<Ask<What>>,
    paste: String,
    paste_error: Option<String>,
    advanced: bool,
    /// "More themes" and "Make your own" are open.
    more: bool,
    maker: bool,
    /// The swatches as last worked out, and from what.
    tiles: Vec<(Design, Shades)>,
    made: Option<(Vec<Design>, String)>,
    apps: Option<Found>,
    /// Looked at once after the start: does an AI still start another copy of this program?
    first: Option<Found>,
    told: bool,
    /// The window to choose the certificate file (`true`) or its key.
    pick: crate::cert::Pick,
    show_change: Option<usize>,
    said: Arc<Mutex<Option<Result<String, String>>>>,
}

impl Parts {
    /// Where the settings files of the AI programs are. A copy with its own settings stays in its own folder.
    fn home() -> PathBuf { std::env::var_os("COMPOSER_CONFIG").map(PathBuf::from).unwrap_or_else(setup::home) }

    pub(crate) fn settings_ui(&mut self, ctx: &Context, cx: &mut Cx) {
        let c = colors();
        let all = ctx.content_rect();
        let id = Id::unique("settings");
        let mut close = false;
        let r = Modal::new(id).area(Modal::default_area(id).anchor(Align2::RIGHT_TOP, vec2(-10.0, 44.0))).backdrop_color(Color32::TRANSPARENT)
            .frame(egui::Frame::new().fill(c.raised).stroke(Stroke::new(1.0, c.line_strong)).corner_radius(CornerRadius::same(10)).shadow(ctx.global_style().visuals.window_shadow).inner_margin(1.0)).show(ctx, |ui| {
            ui.set_width(520.0f32.min(all.width() - 40.0));
            ui.set_height((all.height() - 90.0).clamp(200.0, 780.0));
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.label(RichText::new("Settings").font(kit::theme::title()).color(c.strong));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| { ui.add_space(8.0); close = controls::icon_button(ui, Icon::Close, "Close settings").clicked() });
            });
            kit::tabs(ui, "settings", &mut self.settings.tab, &[(Tab::Look, "Appearance"), (Tab::General, "General"), (Tab::SignIns, "Sign-ins"), (Tab::Account, "Dealer Account"), (Tab::Ai, "Connect an AI"), (Tab::About, "About")]);
            let tab = self.settings.tab;
            kit::scroll(ui, &format!("settings {tab:?}"), |ui| controls::padded(ui, |ui| match tab {
                Tab::Look => self.look_ui(ui, cx),
                Tab::General => self.general_ui(ui, cx),
                Tab::SignIns => self.sign_ins_ui(ui, cx),
                Tab::Account => self.account_page(ui, cx),
                Tab::Ai => self.ai_ui(ui, cx),
                Tab::About => self.about_ui(ui, cx),
            }));
        });
        if self.settings.tab != Tab::Look { self.desk.get().preview = None }
        let asking = self.settings.ask.is_some() || self.start.asking() || self.settings.pick.asking() || self.key_file.is_some();
        if let Some((what, text)) = Ask::show(&mut self.settings.ask, ctx) { self.answered(what, &text, cx) }
        self.start_ask(ctx, cx);
        // A click on "Dealer Account" or "AI" in the status bar asked for this window: it is not a click beside it.
        let wanted = std::mem::take(&mut self.opened);
        // The settings take every click beside them. One on "Dealer Account" or "AI" down there means that page, not "close".
        let beside = !asking && !wanted && r.should_close();
        let chip = ctx.input(|i| i.pointer.interact_pos()).and_then(|at| self.chips.iter().find(|c| c.0.contains(at)).map(|c| c.1)).filter(|_| beside && ctx.input(|i| i.pointer.any_click()));
        if let Some(tab) = chip { self.settings.tab = tab } else if close || beside { self.window = None; self.settings.apps = None }
        debug_assert!(self.window.is_none() || self.window == Some(Window::Settings));
    }
    fn answered(&mut self, what: What, text: &str, cx: &mut Cx) {
        let r = match what {
            What::Rename(n) => self.desk.get().theme_rename(&n, text).map(|_| ()),
            What::Remove(n) => self.desk.get().theme_remove(&n).map(|_| ()),
            What::Allow => { self.allow(Access::Change); Ok(()) }
            What::Join(i) => { self.join(i, true, cx.ctx); Ok(()) }
            What::Leave(i) => { self.join(i, false, cx.ctx); Ok(()) }
        };
        if let Err(e) = r { cx.error(&e) }
    }

    // ---------------------------------------------------------------- appearance
    /// Change the theme in use. One that came with the program becomes a copy first.
    fn edit(&mut self, f: impl FnOnce(&mut Design)) {
        let mut d = self.desk.get();
        let computer = None;
        d.preview = None;
        let mut t = d.current(computer);
        if !d.keep.themes.iter().any(|m| m.name == t.name) { t.name = d.free_name("My theme") }
        f(&mut t);
        if let Ok(n) = d.save_design(t) { d.keep.look.theme = n }
    }
    fn look_ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let c = colors();
        let (look, own) = { let d = self.desk.get(); (d.keep.look.clone(), d.keep.themes.clone()) };
        let key = (own.clone(), look.highlight.clone());
        if self.settings.made.as_ref() != Some(&key) {
            let h = Some(look.highlight.as_str()).filter(|h| !h.is_empty());
            self.settings.tiles = self.desk.get().designs().into_iter().map(|d| { let s = d.shades(h); (d, s) }).collect();
            self.settings.made = Some(key);
        }
        controls::hint(ui, "One click changes the whole program. Point at one to see it first.");
        ui.add_space(2.0);
        let (mut over, mut pick) = (None, None);
        // First the ones a Composer programmer looks for; everything else on demand.
        const FIRST: [&str; 3] = ["Dark", "Light", "Classic Composer"];
        let others = self.settings.tiles.iter().filter(|(d, _)| !FIRST.contains(&d.name.as_str())).count();
        let mut more = self.settings.more;
        for part in 0..2 {
            if part == 1 {
                if folded(ui, &mut more, &format!("More themes ({others})")).changed() { ui.ctx().request_repaint() }
                if !more { break }
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                let mut tiles: Vec<&(Design, Shades)> = self.settings.tiles.iter().filter(|(d, _)| FIRST.contains(&d.name.as_str()) == (part == 0)).collect();
                if part == 0 { tiles.sort_by_key(|(d, _)| FIRST.iter().position(|f| *f == d.name)) }
                for (d, s) in tiles {
                    let r = tile(ui, &d.name, s, look.theme == d.name);
                    if r.clicked() { pick = Some(d.name.clone()) }
                    if r.hovered() { over = Some(d.clone()) }
                    if own.contains(d) { kit::menu::context(&r, |ui| {
                        if kit::menu::item(ui, Icon::Rename, "Rename...", "").clicked() { self.settings.ask = Some(Ask::text("Rename theme", "New name", d.name.clone(), "Rename", What::Rename(d.name.clone()))) }
                        if kit::menu::danger(ui, Icon::Delete, "Delete...", "").clicked() { self.settings.ask = Some(Ask::danger("Delete theme", format!("Delete the theme \"{}\"? This cannot be undone.", d.name), "Delete", What::Remove(d.name.clone()))) }
                    }) }
                }
                if part == 0 && let Some(s) = self.settings.tiles.first().map(|t| t.1) { let r = tile(ui, MATCH, &s, look.theme == MATCH); if r.clicked() { pick = Some(MATCH.into()) } }
            });
            ui.add_space(4.0);
        }
        self.settings.more = more;
        {
            let mut d = self.desk.get();
            if d.preview != over { d.preview = over; ui.ctx().request_repaint() }
            if let Some(n) = pick && let Err(e) = d.theme_set(&json!({ "name": n })) { drop(d); cx.error(&e) }
        }
        controls::heading(ui, "Highlight, text and rows");
        let mut l = look.clone();
        controls::row(ui, "Highlight", |ui| {
            let mut k = parse_hex(&l.highlight).unwrap_or(c.accent);
            if pickers::color(ui, "Highlight color", &mut k) { l.highlight = to_hex(k) }
            if !l.highlight.is_empty() && controls::link(ui, "Use the theme's").clicked() { l.highlight.clear() }
        });
        controls::row(ui, "Text size", |ui| {
            // Not while it is dragged: the slider would move away under the pointer.
            let mem = ui.scope_id().with("size");
            let mut p = ui.data(|d| d.get_temp::<f32>(mem)).unwrap_or(l.size);
            let r = slider(ui, &mut p, 0.7, 2.0, "Text size");
            controls::hint(ui, &format!("{:.0}%", p * 100.0));
            if r.dragged() { ui.data_mut(|d| { d.insert_temp(mem, p); }) } else { ui.data_mut(|d| { d.remove::<f32>(mem); }); if r.changed() || r.drag_stopped() { l.size = (p * 20.0).round() / 20.0 } }
        });
        controls::row(ui, "Row height", |ui| controls::segments(ui, &mut l.density, &[(Density::Compact, "Compact"), (Density::Normal, "Normal"), (Density::Roomy, "Roomy")]));
        if l != look { let mut d = self.desk.get(); d.preview = None; d.keep.look = l; d.changed() }

        ui.add_space(6.0);
        folded(ui, &mut self.settings.maker, "Make your own");
        if !self.settings.maker { return }
        ui.add_space(4.0);
        let mine = own.iter().any(|t| t.name == look.theme);
        ui.horizontal_wrapped(|ui| {
            if button(ui, Icon::Color, "Surprise me").clicked() { let t = Design::surprise(now() as u64 ^ ui.input(|i| i.time.to_bits())); self.edit_new(t) }
            if button(ui, Icon::Duplicate, "Duplicate").clicked() { let t = self.desk.get().current(None); self.edit_new(t) }
            if button_with(ui, Icon::Rename, "Rename", Tone::Normal, mine, "Only a theme of your own can be renamed").clicked() { self.settings.ask = Some(Ask::text("Rename theme", "New name", look.theme.clone(), "Rename", What::Rename(look.theme.clone()))) }
            if button_with(ui, Icon::Delete, "Delete", Tone::Normal, mine, "Only a theme of your own can be deleted").clicked() { self.settings.ask = Some(Ask::danger("Delete theme", format!("Delete the theme \"{}\"? This cannot be undone.", look.theme), "Delete", What::Remove(look.theme.clone()))) }
        });

        if !mine { controls::hint(ui, "Changing something here starts a theme of your own. This one stays."); }
        let now = self.desk.get().design(&look.theme).unwrap_or_default();
        let mut d = now.clone();
        let mut one = parse_hex(&d.one).unwrap_or(c.accent);
        controls::row(ui, "Color", |ui| if pickers::color(ui, "Theme color", &mut one) { d.one = to_hex(one) });
        controls::row(ui, "Second Color", |ui| {
            let mut on = d.two.is_some();
            if controls::switch_named(ui, &mut on, "", "Second color").changed() { d.two = on.then(|| to_hex(Color32::from_rgb(255 - one.r(), one.g(), 255 - one.b()))) }
            if let Some(t) = &d.two { let mut k = parse_hex(t).unwrap_or(one); if pickers::color(ui, "Second theme color", &mut k) { d.two = Some(to_hex(k)) } }
        });
        controls::hint(ui, "The background runs from the first color to this one.");
        controls::row(ui, "Brightness", |ui| slider(ui, &mut d.light, 0.0, 1.0, "Brightness"));
        controls::row(ui, "Strength", |ui| slider(ui, &mut d.strength, 0.0, 1.0, "Strength of the color"));
        if d != now { d.fixed.clear(); self.edit(|t| { let name = std::mem::take(&mut t.name); *t = d; t.name = name }) }

        controls::heading(ui, "Share");
        ui.horizontal_wrapped(|ui| {
            if button(ui, Icon::Copy, "Copy as text").clicked() { ui.ctx().copy_text(now.line()); toast::ok(ui.ctx(), "Copied. Paste it into another Composer, or send it to somebody") }
            if button(ui, Icon::Save, "Save To File...").clicked() {
                let file: String = now.name.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
                match crate::windows::save_file(&format!("{file}.composer-theme"), &now.line()) { Ok(p) => toast::ok(ui.ctx(), format!("Saved as {p}")), Err(e) => toast::error(ui.ctx(), format!("The theme could not be saved: {e}")) }
            }
        });
        let dropped = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(p) = dropped { self.settings.paste = p.display().to_string() }
        ui.horizontal(|ui| {
            let w = ui.available_width() - 80.0;
            controls::field(ui, &mut self.settings.paste, "Paste a theme, or the place of a theme file", w);
            if button_with(ui, Icon::None, "Add", Tone::Normal, !self.settings.paste.trim().is_empty(), "Paste a theme first").clicked() {
                let t = self.settings.paste.trim().to_string();
                let line = if t.starts_with("composer-theme") { Ok(t) } else { std::fs::metadata(&t).and_then(|m| if m.len() > 20_000 { Err(std::io::Error::other("it is too large")) } else { std::fs::read_to_string(&t) }).map_err(|e| format!("That is not a theme, and no file either: {e}")) };
                match line.and_then(|l| Design::read(&l)) { Ok(d) => { self.edit_new(d); self.settings.paste.clear(); self.settings.paste_error = None } Err(e) => self.settings.paste_error = Some(e) }
            }
        });
        if let Some(e) = &self.settings.paste_error { states::note(ui, Icon::Error, e) }

        ui.add_space(6.0);
        controls::switch(ui, &mut self.settings.advanced, "Show every single color");
        if self.settings.advanced {
            let shades = now.shades(None).colors;
            let mut set = now.set.clone();
            for n in Colors::NAMES {
                let Some(mut k) = shades.get(n).filter(|k| k.a() == 255) else { continue };
                controls::row(ui, &n.replace('_', " "), |ui| {
                    if pickers::color(ui, n, &mut k) { set.insert(n.to_string(), to_hex(k)); }
                    if set.contains_key(*n) && controls::link(ui, "Put back").clicked() { set.remove(*n); }
                });
            }
            if set != now.set { self.edit(|t| t.set = set) }
        }
    }
    /// Keep a new theme under a free name and use it.
    fn edit_new(&mut self, mut t: Design) {
        let mut d = self.desk.get();
        d.preview = None;
        t.name = d.free_name(if t.name.is_empty() { "My theme" } else { &t.name });
        if let Ok(n) = d.save_design(t) { d.keep.look.theme = n }
    }

    // ---------------------------------------------------------------- general
    fn general_ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let mut k = self.desk.get().keep.clone();
        let was = k.clone();
        controls::heading(ui, "Connecting");
        controls::switch(ui, &mut k.scan, "Look for controllers when the connect page opens");
        controls::switch(ui, &mut k.ask_backup, "Offer a backup before disconnecting");
        ui.add_space(4.0);
        controls::heading(ui, "Project");
        // Composer's own words. The choice is the program's, not the page's: it holds for the next system that opens.
        let mut shut = cx.settings.flag("tree.collapsed");
        if controls::switch(ui, &mut shut, "Load project tree collapsed on open").on_hover_text("On: the tree shows the rooms, closed. Off: the devices in them too. Holds from the next connection on.").changed() { cx.settings.set("tree.collapsed", shut) }
        #[cfg(feature = "owner")]
        let owner = k.owner;
        #[cfg(not(feature = "owner"))]
        let owner = false;
        controls::heading(ui, if owner { "Certificate" } else { "Dealer certificate" });
        controls::hint(ui, if owner {
            "In owner mode this computer makes its own certificate, and a controller takes it once this computer is trusted. If the controller is already patched another way, for example a jailbreak, and you have its certificate and key, point to them here: they are used as they are, with no sign-in and nothing changed on the controller."
        } else {
            crate::cert::ABOUT
        });
        let none = k.cert.trim().is_empty() && k.key.trim().is_empty();
        if none && cx.ops.status()["has_identity"] == true { states::note(ui, Icon::Key, "In use now: the certificate this program was started with. Choose files here to use another one.") }
        let now = (k.cert.clone(), k.key.clone());
        if let Some((c, key)) = crate::cert::boxes(ui, (!none).then_some(&now), &mut self.settings.pick, k.demo) { (k.cert, k.key) = (c, key) }
        if !none && !self.settings.pick.open() && crate::proof::checked(&k.cert, &k.key).as_ref().as_ref().is_ok_and(|f| f.print == k.cert_no) { states::note(ui, Icon::Warning, "A controller did not accept this certificate the last time.") }
        if self.settings.pick.pending() && !none { controls::hint(ui, "Until this is settled, the one you had stays in use."); } else if !none { controls::hint(ui, "Used from the next connection on."); }
        controls::heading(ui, "On screen");
        controls::switch(ui, &mut k.demo, "Demo Mode: hide real names, addresses and numbers");
        controls::hint(ui, "For showing the program or taking pictures. Every real name is replaced on screen. Files, copies and an AI still get the real ones.");
        let mut debug = cx.settings.flag("app.debug") && k.log_open;
        if controls::switch(ui, &mut debug, "Show drawing speed and the log (for reporting a slow screen)").changed() { cx.settings.set("app.debug", debug); k.log_open = debug }
        let mut tell = !cx.settings.flag("keys.quiet");
        if controls::switch(ui, &mut tell, "Tell me the key when I use the mouse").on_hover_text("In the bar at the bottom, the first three times for each").changed() { cx.settings.set("keys.quiet", !tell) }
        controls::heading(ui, "Log file");
        controls::row(ui, "Composer log level", |ui| { let mut l = k.log_level.clone(); if controls::choice(ui, "Composer log level", &mut l, &[("debug".to_string(), "Everything"), ("info".into(), "Normal"), ("warn".into(), "Warnings and errors"), ("error".into(), "Errors only")], 190.0) { k.log_level = l } });
        let mut old = k.log_days > 0;
        ui.horizontal_wrapped(|ui| {
            if controls::switch(ui, &mut old, "Delete log files older than (days)").changed() { k.log_days = if old { 30 } else { 0 } }
            if k.log_days > 0 && let Some(t) = controls::typed(ui, "Days a log is kept", &k.log_days.to_string(), "30", 52.0) && let Ok(n) = t.trim().parse::<u32>() { k.log_days = n.min(3650) }
        });
        controls::hint(ui, "The file is composer.log. Tools > Composer Logs always shows everything since the start.");
        let logs = std::env::var_os("COMPOSER_CONFIG").map(PathBuf::from).unwrap_or_else(|| area::c4_ctx::c4_core::place::state().join("c4composer"));
        if controls::link(ui, "Open its folder").on_hover_text(logs.display().to_string()).clicked() && let Err(e) = kit::outside::open(&logs.to_string_lossy()) { cx.error(&AreaError::internal(e)) }
        if k != was { let mut d = self.desk.get(); d.keep = k; d.changed() }
        ui.horizontal(|ui| {
            if button(ui, Icon::Sidebar, "Reset Composer Layout").clicked() { cx.publish(area::Msg::Run("shell.reset_layout".into())) }
            if button(ui, Icon::Keyboard, "Keyboard Shortcuts").clicked() { cx.publish(area::Msg::Run("shell.shortcuts".into())) }
        });
    }

    // ---------------------------------------------------------------- AI
    fn allow(&mut self, a: Access) {
        let mut d = self.desk.get();
        d.keep.ai = a;
        d.changed();
        log().push(Entry::new(Level::Info, Source::Ui, "ai access", match a { Access::Off => "off", Access::Look => "look only", Access::Change => "can change things" }));
    }
    fn look_for(&mut self, ctx: &Context) -> Found {
        self.settings.apps.get_or_insert_with(|| {
            let f = Found::default();
            let (out, ctx) = (f.clone(), ctx.clone());
            std::thread::spawn(move || { let v = setup::find(&Self::home(), &setup::command()); *out.lock().unwrap() = Some(v); ctx.request_repaint() });
            f
        }).clone()
    }
    /// After an update by hand, or in another folder, an AI goes on starting the copy it was connected to, and nobody sees it.
    /// It is said once for each start, and never again for this copy once somebody left it. Its settings change only by a click.
    pub(crate) fn ai_elsewhere(&mut self, ctx: &Context, cx: &mut Cx) {
        if !self.settings.told {
            // A copy that is only tried beside the installed one is not where an AI should go.
            if std::env::var_os("COMPOSER_VISITOR").is_some() { self.settings.told = true; return }
            let first = self.settings.first.get_or_insert_with(|| {
                let f = Found::default();
                let (out, ctx) = (f.clone(), ctx.clone());
                std::thread::spawn(move || { let v = setup::find(&Self::home(), &setup::command()); *out.lock().unwrap() = Some(v); ctx.request_repaint() });
                f
            }).clone();
            let Some(v) = first.lock().unwrap().clone() else { return };
            self.settings.told = true;
            let names = self.led_away(&v).iter().map(|a| a.name).collect::<Vec<_>>();
            if names.is_empty() { return }
            kit::toast::info(ctx, format!("{} still {} another copy of Composer, maybe an older one.", names.join(" and "), if names.len() == 1 { "starts" } else { "start" }));
            kit::toast::and(ctx, "Use This One...", crate::AI_HERE);
            kit::toast::and(ctx, "Leave It", crate::AI_LEFT);
            kit::toast::stay(ctx, 60.0);
        }
        let (here, left) = (kit::toast::pressed(ctx, crate::AI_HERE), kit::toast::pressed(ctx, crate::AI_LEFT));
        if !here && !left { return }
        let found = self.settings.first.as_ref().and_then(|f| f.lock().unwrap().clone()).unwrap_or_default();
        if here {
            self.settings.apps = None;
            self.open(Tab::Ai);
            return
        }
        let left: Vec<String> = self.led_away(&found).into_iter().map(Self::left_as).collect();
        let mut d = self.desk.get();
        d.keep.ai_left.extend(left);
        d.changed();
        cx.ok("It stays as it is. Settings, Connect an AI changes it any time");
    }
    fn left_as(a: &App) -> String { format!("{} > {}", a.name, setup::command().display()) }
    fn led_away<'a>(&self, all: &'a [App]) -> Vec<&'a App> {
        let left = self.desk.get().keep.ai_left.clone();
        all.iter().filter(|a| a.here && a.state == State::Other && !left.contains(&Self::left_as(a))).collect()
    }
    fn join(&mut self, i: usize, add: bool, ctx: &Context) {
        let Some(app) = self.settings.apps.as_ref().and_then(|f| f.lock().unwrap().as_ref().and_then(|v| v.get(i).cloned())) else { return };
        let (said, ctx) = (self.settings.said.clone(), ctx.clone());
        std::thread::spawn(move || {
            let c = setup::command();
            let r = if add { app.add(&c) } else { app.remove(&c) };
            log().push(Entry::new(if r.is_ok() { Level::Info } else { Level::Error }, Source::App, "ai setup", &format!("{} {}: {}", if add { "add to" } else { "remove from" }, app.name, r.as_ref().map_or_else(|e| e.as_str(), |()| "done"))));
            *said.lock().unwrap() = Some(r.map(|()| if add { format!("Added to {}. Start a new chat there", app.name) } else { format!("Removed from {}", app.name) }));
            ctx.request_repaint();
        });
    }
    fn ai_ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let c = colors();
        if let Some(r) = self.settings.said.lock().unwrap().take() { match r { Ok(t) => {
            // What was said about an AI at the start may not be true any more: it is looked at again.
            kit::toast::close(ui.ctx(), crate::AI_HERE);
            (self.settings.told, self.settings.first) = (false, None);
            cx.ok(t)
        } Err(e) => cx.error(&AreaError::internal(e)) } self.settings.apps = None; self.settings.show_change = None }
        let (access, clients, last, calls, door) = { let d = self.desk.get(); (d.keep.ai, d.ai.clients.clone(), d.ai.last.clone(), d.ai.calls, d.ai.door.clone()) };
        self.own_ai_ui(ui, cx);
        controls::heading(ui, "Another AI joins this window");
        wrap(ui, "The other way round: you talk to an AI in its own program, and it works in this window with you: same project, same log. You see everything it does. It uses the sign-in it has there.");
        controls::heading(ui, "What it may do");
        let mut a = access;
        if controls::segments(ui, &mut a, &[(Access::Off, "Off"), (Access::Look, "AI can look"), (Access::Change, "AI can change things")]) && a != access {
            if a == Access::Change { self.settings.ask = Some(Ask::new("Let an AI change things?", "An AI that is connected can then change the open project. It still has to ask before it removes or overwrites something, but it is the AI that tells us you said yes. Make a backup first.", "Allow changes", What::Allow)) } else { self.allow(a) }
        }
        controls::heading(ui, "Connected now");
        match &door { Some(Err(e)) => states::note(ui, Icon::Warning, e), None if access != Access::Off && cx.ops.session().is_some() => { controls::hint(ui, "Getting ready..."); } _ => {} }
        if clients.is_empty() { controls::hint(ui, if access == Access::Off { "Switched off." } else { "Nobody yet." }); }
        for k in &clients { ui.horizontal(|ui| { Icon::Online.show_with(ui, 10.0, c.ok); ui.label(&k.name); controls::hint(ui, &format!("since {}", clock(k.since))); }); }
        if let Some((at, who, what, ok)) = &last { controls::hint(ui, &format!("Last: {who} ran {what} at {}{}. {calls} in all.", clock(*at), if *ok { "" } else { ", which was refused or failed" })); }

        let command = setup::command();
        controls::heading(ui, "Connect it to an AI on this computer");
        if !command.is_file() { states::note(ui, Icon::Warning, "This program was moved or taken away while it was open. Close it and open it again.") }
        let found = self.look_for(ui.ctx());
        let list = found.lock().unwrap().clone();
        match list {
            None => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Looking for AI programs..."); }); }
            Some(v) => {
                controls::hint(ui, "Pick your AI and press Connect — Composer adds itself to that program's settings and leaves the rest of its file exactly as it was. For anything else, copy the prompt below.");
                for (i, a) in v.iter().enumerate() { ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        Icon::Ai.show(ui);
                        ui.label(a.name);
                        match &a.state { State::Yes => { controls::badge(ui, "Connected", c.ok); } State::Other => { controls::badge(ui, "Leads elsewhere", c.warn); } _ if !a.here => { controls::hint(ui, "not found here"); } _ => {} }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if matches!(a.state, State::Yes) {
                                if button(ui, Icon::None, "Disconnect").clicked() { self.settings.ask = Some(Ask::new(format!("Disconnect from {}?", a.name), format!("Takes the entry \"{}\" out of {}. The rest of the file stays as it is.", setup::NAME, a.file.display()), "Disconnect", What::Leave(i))) }
                            } else if !a.here {
                                if button(ui, Icon::Copy, "Copy setup").clicked() { ui.ctx().copy_text(format!("Add this {}:\n{}", a.place(), a.change(&command))); cx.ok(format!("Copied. Paste it into {}", a.name)) }
                            } else if matches!(a.state, State::Stuck(_)) {
                                button_with(ui, Icon::None, "Connect", Tone::Normal, false, "Its settings file cannot be changed safely");
                            } else {
                                if button_with(ui, Icon::None, "Connect", Tone::Primary, command.is_file(), "This program was moved while it was open").clicked() { self.settings.ask = Some(Ask::new(format!("Connect to {}?", a.name), format!("Adds this {}:\n\n{}", a.place(), a.change(&command)), "Connect", What::Join(i))) }
                                if controls::link(ui, "What changes?").clicked() { self.settings.show_change = if self.settings.show_change == Some(i) { None } else { Some(i) } }
                            }
                        });
                    });
                    if let State::Stuck(w) = &a.state { controls::hint(ui, w); }
                    if self.settings.show_change == Some(i) { controls::hint(ui, &format!("This is added {}:", a.place())); controls::code(ui, &a.change(&command)); }
                }); }
            }
        }
        controls::heading(ui, "Or paste this into any AI");
        let p = setup::prompt(&command);
        ui.horizontal(|ui| { if button_with(ui, Icon::Copy, "Copy prompt", Tone::Primary, true, "").clicked() { ui.ctx().copy_text(p.clone()); cx.ok("Copied. Paste it into your AI") } controls::hint(ui, "It has no password, key, name or address in it."); });
        ui.add_space(4.0);
        egui::Frame::new().fill(c.input).corner_radius(CornerRadius::same(6)).inner_margin(8.0).show(ui, |ui| controls::code(ui, &p));
    }

    fn about_ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let s = cx.ops.status();
        about(ui, "Composer", "An independent, native program for Control4 systems. It is not made or supported by Control4.");
        ui.add_space(6.0);
        let mut rows = vec![("Program", env!("CARGO_PKG_VERSION").to_string()), ("Built", built()), ("Computer", format!("{} {}", std::env::consts::OS, std::env::consts::ARCH))];
        rows.retain(|r| !r.1.is_empty());
        if s["state"] == "connected" { rows.push(("Project", if cx.shared.project.is_empty() { s["director"]["name"].as_str().unwrap_or("").into() } else { cx.shared.project.clone() })); rows.push(("Director version", s["director"]["version"].as_str().unwrap_or("").into())); }
        for (k, v) in &rows { controls::row(ui, k, |ui| controls::value(ui, v)); }
        if button(ui, Icon::Copy, "Copy").clicked() { ui.ctx().copy_text(rows.iter().map(|(k, v)| format!("{k}: {v}\n")).collect()); cx.ok("Copied") }
    }
}
/// When this copy of the program was made: the time its file was written. Two copies with the same number are told
/// apart by it.
fn built() -> String {
    std::env::current_exe().and_then(std::fs::metadata).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|t| kit::when::secs(t.as_secs() as i64).full()).unwrap_or_default()
}
fn clock(t: i64) -> String { kit::when::secs(t).time() }
/// A heading that opens and closes what is under it.
fn folded(ui: &mut Ui, open: &mut bool, text: &str) -> egui::Response {
    let mut r = button_with(ui, if *open { Icon::Collapse } else { Icon::Expand }, text, Tone::Quiet, true, "");
    if r.clicked() { *open ^= true; r.mark_changed() }
    r
}
fn slider(ui: &mut Ui, v: &mut f32, from: f32, to: f32, name: &str) -> egui::Response {
    let c = colors();
    ui.spacing_mut().slider_width = 220.0;
    ui.visuals_mut().widgets.inactive.bg_fill = c.line_strong;
    ui.visuals_mut().selection.bg_fill = c.accent;
    controls::named(ui.add(egui::Slider::new(v, from..=to).show_value(false).trailing_fill(true)), name)
}

/// A small picture of a theme.
fn tile(ui: &mut Ui, name: &str, s: &Shades, on: bool) -> egui::Response {
    let (c, k) = (colors(), &s.colors);
    // Wide enough for the longest name that comes with the program ("Follow the Computer").
    let (r, resp) = ui.allocate_exact_size(vec2(112.0, 62.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    let p = ui.painter();
    let top = Rect::from_min_size(r.min, vec2(r.width(), 42.0));
    p.rect_filled(top, CornerRadius::same(6), s.blend.map_or(k.pane, |b| crate::veil::between(b.pane[0], b.pane[1])));
    if let Some(b) = s.blend { for (x, col) in [(0.0, b.pane[0]), (1.0, b.pane[1])] { let w = top.width() / 3.0; let x = top.left() + x * (top.width() - w); p.rect_filled(Rect::from_min_size(egui::pos2(x, top.top()), vec2(w, top.height())), CornerRadius::same(6), col); } }
    for (i, (w, col)) in [(46.0, k.strong), (34.0, k.muted)].into_iter().enumerate() { p.rect_filled(Rect::from_min_size(top.min + vec2(10.0, 9.0 + i as f32 * 8.0), vec2(w, 3.0)), CornerRadius::same(1), col); }
    p.rect_filled(Rect::from_min_size(top.min + vec2(10.0, 27.0), vec2(26.0, 8.0)), CornerRadius::same(3), k.accent);
    p.rect_filled(Rect::from_min_size(top.min + vec2(42.0, 27.0), vec2(36.0, 8.0)), CornerRadius::same(3), k.select);
    p.rect_stroke(top, CornerRadius::same(6), Stroke::new(if on { 2.0 } else { 1.0 }, if on { c.accent } else if resp.hovered() || resp.has_focus() { c.strong } else { c.line_strong }), if on { StrokeKind::Outside } else { StrokeKind::Inside });
    let g = p.layout(name.into(), small(), if on { c.strong } else { c.muted }, 400.0);
    let g = if g.size().x > r.width() { let mut j = egui::text::LayoutJob::simple_singleline(name.into(), small(), c.muted); j.wrap = egui::text::TextWrapping::truncate_at_width(r.width()); p.layout_job(j) } else { g };
    p.galley(egui::pos2(r.center().x - g.size().x / 2.0, r.bottom() - 16.0), g, c.muted);
    resp
}
