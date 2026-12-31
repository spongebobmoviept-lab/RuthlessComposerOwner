//! The frame around the areas: menu bar, navigation, status bar, docked panel.
use crate::app::{App, MENU_ONLY, RAIL, go_key};
use area::{Command, Place};
use egui::{Align, Align2, CornerRadius, FontId, Layout, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use kit::theme::{medium, semibold, small};
use kit::{Icon, Size, colors, controls, drag, menu, pane, sizes, split, states};

/// Every menu with its lines in groups, the same on every page and in Composer's order. Ids of commands, `"/Theme"` for a
/// submenu, `"*"` for the lines of the open page. A line stands where this says, whatever menu its owner gave it; one that
/// is not here and has the menu comes with the open page's.
pub(crate) const MENUS: &[(&str, &[&[&str]])] = &[
    ("File", &[&["shell.connect", "/Recent Systems", "shell.disconnect", "shell.look_only"], &["tools.clear_project", "shell.load"], &["shell.backup", "shell.backup_as"], &["app.refresh", "shell.refresh_navigators", "tools.check"], &["*"], &["shell.settings", "shell.exit"]]),
    ("Edit", &[&["app.undo", "app.redo", "app.history"], &["*"], &["app.find"]]),
    ("View", &[&["shell.palette"], &["system.rooms", "system.devices", "system.expand", "system.pane", "system.pictures", "actions.rooms", "actions.devices", "actions.all"], &["*"], &["shell.appearance", "/Theme", "/Row Height", "app.narrow"], &["shell.demo"]]),
    ("Media", &[&["media.clear"], &["media.export_list", "media.import_list", "media.export_playlists", "media.import_playlists", "media.import_dvd"], &["media.new_playlist", "media.delete_playlist", "media.rename_playlist"], &["*"]]),
    ("Driver", &[&["drivers.new", "drivers.copy", "drivers.workshop", "drivers.bench", "drivers.import", "drivers.manage", "drivers.find", "drivers.discovered", "drivers.shelf", "drivers.import_folder"], &["drivers.auto_update", "drivers.backup", "drivers.folders"], &["*"]]),
    ("Go", &[&["app.back", "app.forward"]]),
    ("Tools", &[&["tools.c4.sysman", "tools.zigbee", "tools.detective", "tools.toolbox", "tools.maintenance", "/Network Tools", "tools.report"], &["tools.logs", "shell.log"], &["shell.sign_ins", "shell.account", "ovrc.account_services", "tools.system", "tools.update", "tools.migrate"], &["tools.variables", "tools.backup", "tools.compare", "tools.reach", "tools.console"], &["*"]]),
    ("Help", &[&["shell.shortcuts", "app.docs"], &["field.report", "field.reports"], &["field.updates", "shell.reset_layout"], &["shell.coming", "shell.ai"], &["shell.about"], &["*"]]),
];
/// What a button of the navigation is for, in one sentence.
const ABOUT: &[(&str, &str)] = &[
    ("system", "Rooms and devices, and their properties"), ("connections", "What is wired to what, and network addresses"), ("media", "Music, movies, channels and playlists"),
    ("agents", "Scenes, schedules, timers, notifications"), ("script", "Scripts: when this happens, do that"), ("navigator", "What the touch screens show. Clicks here work the real house"),
    ("drivers", "Driver files: on this computer, online, in this project"), ("net", "Scan and test the network, Control4 or not"), ("ovrc", "Every customer in the cloud: their devices, restarts, outlets and registering"), ("tools", "Diagnostics, logs, backups and reports"), ("plan", "Design a house before the controller is there"),
];
/// Whether the table has a line of its own for this command.
pub fn placed(k: &Command) -> bool { MENUS.iter().any(|(_, g)| g.iter().any(|g| g.contains(&k.id))) }
/// The letter that picks a line of an open menu: the first of its name that no line above it has.
fn letter(title: &str, taken: &mut String) -> Option<char> {
    let l = title.chars().filter(char::is_ascii_alphabetic).map(|c| c.to_ascii_lowercase()).find(|c| !taken.contains(*c))?;
    taken.push(l);
    Some(l)
}
/// The submenu a command stands in: `"Theme"`.
fn sub_of(k: &Command) -> Option<&str> { k.menu.split_once('/').map(|m| m.1) }

fn part(ui: &mut Ui, r: Rect, name: &str, layout: Layout) -> Ui { ui.new_child(UiBuilder::new().id_salt(name).max_rect(r).layout(layout)) }

/// The pane beside a page (the actions beside a script) at first: a third of the room, and never so wide that the page and
/// its own panes do not fit any more. The line between them can be moved.
fn beside(width: f32) -> [Size; 2] { [Size::Rest(580.0), Size::Fixed((width * 0.31).clamp(220.0, 400.0), 220.0)] }

/// Two signs of life of a controller did not come: the line is frozen, or it is very busy. The connection itself is given up later.
const SILENT: u64 = 11_000;
impl App {
    pub(crate) fn frame(&mut self, ui: &mut Ui) {
        let c = colors();
        let ctx = ui.ctx().clone();
        let all = ui.max_rect();
        ui.painter().rect_filled(all, CornerRadius::ZERO, c.window);
        // Homeowner edition: a standing band across the very top, so you always know which edition this is
        // and never confuse it with the dealer program. The dealer build has no band (band_h = 0).
        #[cfg(feature = "owner")]
        let band_h = 26.0;
        #[cfg(not(feature = "owner"))]
        let band_h = 0.0;
        #[cfg(feature = "owner")]
        {
            let band = Rect::from_min_size(all.min, vec2(all.width(), band_h));
            ui.painter().rect_filled(band, CornerRadius::ZERO, c.warn);
            ui.painter().text(band.center(), Align2::CENTER_CENTER, "HOMEOWNER EDITION — programming your own Control4 system", FontId::new(13.0, egui::FontFamily::Proportional), egui::Color32::BLACK);
            ui.painter().hline(band.x_range(), band.bottom() - 0.5, Stroke::new(1.0, c.line));
        }
        let top = Rect::from_min_size(pos2(all.left(), all.top() + band_h), vec2(all.width(), 34.0));
        let foot = Rect::from_min_max(pos2(all.left(), all.bottom() - 26.0), all.max);
        let nav = Rect::from_min_max(pos2(all.left(), top.bottom()), pos2(all.left() + if self.narrow { 50.0 } else { 100.0 }, foot.top()));
        let mut main = Rect::from_min_max(pos2(nav.right(), top.bottom()), pos2(all.right(), foot.top()));
        self.menu_bar(ui, top);
        self.navigation(ui, nav);
        self.status_bar(ui, foot);
        ui.painter().vline(main.left() - 0.5, main.y_range(), Stroke::new(1.0, c.line));
        main.min.x += 0.5;
        if self.shell.as_ref().is_some_and(|s| s.dock().is_some()) {
            let h = self.shell.as_ref().and_then(|s| s.dock()).unwrap_or(220.0);
            let mut u = part(ui, main, "dock", Layout::top_down(Align::LEFT));
            let [up, down] = split::rows(&mut u, "app.dock", [Size::Rest(200.0), Size::Fixed(h, 90.0)]);
            main = up;
            pane(ui, down, |ui| self.with(&ctx, |_, shell, cx| if let Some(s) = shell { s.dock_ui(ui, cx) }));
        }
        self.where_line(ui, &mut main);
        let mut u = part(ui, main, "main", Layout::top_down(Align::LEFT));
        u.shrink_clip_rect(main);
        self.main(&mut u);
        self.over(&ctx);
        self.with(&ctx, |_, shell, cx| if let Some(s) = shell { s.overlay(&ctx, cx) });
    }

    /// A page without a button at the left (the manuals, Find in Project, Issues and Updates) says what it is and leads back:
    /// nothing at the left is lit there.
    fn where_line(&mut self, ui: &mut Ui, main: &mut Rect) {
        let Some(a) = self.slots.get(self.page).map(|s| &s.area).filter(|a| !RAIL.iter().copied().flatten().any(|k| *k == a.key())) else { return };
        let (c, icon, name) = (colors(), a.icon(), a.name());
        let to = self.trail.last().copied().filter(|k| *k != a.key()).or_else(|| self.slots.iter().map(|s| s.area.key()).find(|k| *k == "system"));
        let Some(to) = to else { return };
        let r = Rect::from_min_size(main.min, vec2(main.width(), 28.0));
        main.min.y = r.bottom();
        ui.painter().rect_filled(r, CornerRadius::ZERO, c.raised);
        ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, c.line));
        let mut u = part(ui, r.shrink2(vec2(10.0, 2.0)), "where", Layout::left_to_right(Align::Center));
        let keys = if self.trail.is_empty() { String::new() } else { kit::keys::of(ui.ctx(), "app.back").map(|k| format!(" ({k})")).unwrap_or_default() };
        let back = controls::button_with(&mut u, Icon::Left, &format!("Back to {}", self.name_of(to)), controls::Tone::Quiet, true, "").on_hover_text(format!("To the page you came from{keys}")).clicked();
        u.add_space(6.0);
        icon.show(&mut u);
        u.label(egui::RichText::new(format!("You are in {name}")).color(c.muted));
        if back { let id = if self.trail.is_empty() { None } else { Some("app.back") }; match id { Some(id) => self.publish(area::Msg::Run(id.into())), None => self.publish(area::Msg::Show(to)) } ui.ctx().request_repaint() }
    }

    fn main(&mut self, ui: &mut Ui) {
        // Without a session there is nothing an area could show. The guides and the plans are there all the same.
        let state = self.ops.status();
        if !self.slots.get(self.page).is_some_and(|s| s.area.alone()) && state["state"] != "connected" && (state["configured"] != true || state["wanted"] == false || !state["error"].is_null()) {
            let ctx = ui.ctx().clone();
            let r = ui.max_rect();
            let done = pane(ui, r, |ui| self.with(&ctx, |_, shell, cx| shell.as_mut().is_some_and(|s| s.start(ui, cx))));
            if !done { self.plain_start(ui, &state) }
            return;
        }
        let shown = self.shown();
        if shown.len() == 1 { let r = ui.max_rect(); pane(ui, r, |ui| self.draw(ui, shown[0])); return }
        let [page, side] = split::columns(ui, "app.beside", beside(ui.available_width()));
        pane(ui, page, |ui| self.draw(ui, shown[0]));
        pane(ui, side, |ui| self.draw(ui, shown[1]));
    }

    /// Used until the shell brings its own start screen.
    fn plain_start(&mut self, ui: &mut Ui, state: &area::Value) {
        let c = colors();
        let r = Rect::from_center_size(ui.max_rect().center() - vec2(0.0, 40.0), vec2(420.0, 300.0));
        let mut u = part(ui, r, "start", Layout::top_down(Align::LEFT));
        let ui = &mut u;
        ui.label(egui::RichText::new("Connect to a system").font(FontId::new(22.0, semibold())).color(c.strong));
        ui.add_space(2.0);
        if let Some(e) = state["error"].as_str() { states::note(ui, Icon::Error, &area::c4_ctx::in_words(e)) }
        if self.host.is_empty() && let Some(h) = state["host"].as_str() { self.host = h.into() }
        let busy = self.connecting.is_some() || state["state"] == "connecting";
        if let Some(r) = self.connecting.as_mut().and_then(|t| t.take()) { self.connecting = None; if let Err(e) = r { kit::toast::error(ui.ctx(), e) } }
        ui.add_space(6.0);
        controls::hint(ui, "Address or name on this network");
        let f = controls::field(ui, &mut self.host, "controller.local", 0.0);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let ready = !busy && !self.host.trim().is_empty();
            let go = controls::button_with(ui, Icon::Connect, "Connect", controls::Tone::Primary, ready, "Type an address first").clicked() || f.lost_focus() && ready && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if busy { states::busy(ui); controls::hint(ui, "Connecting..."); }
            if go && let Some(s) = self.ops.session().cloned() { let h = self.host.trim().to_string(); self.connecting = Some(self.ops.spawn(async move { s.connect(&h, None, None).await.map(|_| ()).map_err(|e| e.message) })) }
        });
        if state["has_identity"] == false { ui.add_space(10.0); states::note(ui, Icon::Info, "No dealer certificate yet. Sign in under Remote System with \"Keep me signed in\" and the program gets one from Control4 when you connect, or start it with C4_CERT and C4_KEY set to the two files.") }
    }

    fn menu_bar(&mut self, ui: &mut Ui, r: Rect) {
        let c = colors();
        let ctx = ui.ctx().clone();
        ui.painter().rect_filled(r, CornerRadius::ZERO, c.raised);
        ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, c.line));
        let all = self.commands(&ctx);
        // Every button that has the name of a command shows its key.
        area::know_keys(&ctx, &all, &self.shared.go);
        let mut go: Option<Command> = None;
        let mut u = part(ui, r.shrink2(vec2(8.0, 3.0)), "menus", Layout::left_to_right(Align::Center));
        u.spacing_mut().item_spacing.x = 1.0;
        // Alt and the letter that is underlined opens a menu, as in Composer. Not on a Mac: there Option types signs.
        let bars = self.menus_by_key(&ctx);
        let mut turn: Option<usize> = bars;
        let mut heads: Vec<egui::Response> = vec![];
        let under = u.layer_id();
        egui::MenuBar::new().style(|s: &mut egui::Style| { egui::containers::menu::menu_style(s); s.spacing.button_padding = vec2(9.0, 3.0) }).ui(&mut u, |ui| for (n, (m, groups)) in MENUS.iter().enumerate() {
            let mine = |k: &&Command| k.menu == *m || k.menu.strip_prefix(m).is_some_and(|r| r.starts_with('/'));
            let name = menu::underlined(m, m.chars().next(), c.text);
            let head = ui.menu_button(name, |ui| {
                ui.set_min_width(230.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                // Higher than the window: it scrolls, and nothing of it is out of reach.
                let most = (ui.ctx().content_rect().bottom() - ui.max_rect().top() - 16.0).max(80.0);
                egui::ScrollArea::vertical().max_height(most).show(ui, |ui| {
                let mut any = false;
                let (mut inside, mut taken) = (false, String::new());
                let mut group = |ui: &mut Ui, lines: Vec<Line>| {
                    if lines.is_empty() { return }
                    if any { menu::separator(ui) }
                    any = true;
                    for l in lines { match l {
                        Line::One(k) => if line(ui, k, letter(&k.title, &mut taken)) { go = Some(k.clone()) },
                        Line::Sub(name, all) => inside |= menu::sub_line(ui, name, |ui| { let mut taken = String::new(); for k in all { if line(ui, k, letter(&k.title, &mut taken)) { go = Some(k.clone()) } } }),
                    } }
                };
                if *m == "Go" {
                    let pages: Vec<&Command> = all.iter().filter(|k| k.menu == "Go").collect();
                    for keys in RAIL.iter().copied().chain([&MENU_ONLY[..]]) { group(ui, pages.iter().filter(|k| self.slots.iter().any(|s| s.area.name() == k.title && keys.contains(&s.area.key()))).map(|k| Line::One(k)).collect()) }
                }
                for g in *groups {
                    let mut lines = vec![];
                    for id in *g {
                        if let Some(name) = id.strip_prefix('/') {
                            let inside: Vec<&Command> = all.iter().filter(mine).filter(|k| sub_of(k).is_some_and(|s| s.eq_ignore_ascii_case(name))).collect();
                            if !inside.is_empty() { lines.push(Line::Sub(name, inside)) }
                        } else if *id == "*" { lines.extend(all.iter().filter(mine).filter(|k| !placed(k) && sub_of(k).is_none()).map(Line::One)) }
                        else { lines.extend(all.iter().filter(|k| k.id == *id).take(1).map(Line::One)) }
                    }
                    group(ui, lines)
                }
                // Left and right go to the menu beside it, unless they are for a menu inside this one.
                let on = ui.memory(|m| m.focused()).and_then(|f| ui.ctx().read_response(f)).map(|r| r.layer_id);
                if !inside && on.is_none_or(|l| l == ui.layer_id() || l == under) {
                    let k = |k| ui.input(|i| i.key_pressed(k) && i.modifiers.is_none());
                    if k(egui::Key::ArrowRight) { turn = Some((n + 1) % MENUS.len()) } else if k(egui::Key::ArrowLeft) { turn = Some((n + MENUS.len() - 1) % MENUS.len()) }
                }
                });
            });
            heads.push(head.response);
        });
        if let Some(h) = turn.and_then(|n| heads.get(n)) {
            let id = egui::Popup::default_response_id(h);
            if bars.is_some() && egui::Popup::is_id_open(&ctx, id) { egui::Popup::close_id(&ctx, id) } else { egui::Popup::open_id(&ctx, id); h.request_focus() }
            ctx.request_repaint();
        }
        // Back and forward beside the menus; undo, redo and Find Anything at the right; the house in the room between.
        let here = self.area_key();
        let mut tool = |u: &mut Ui, id: &str| {
            // The page's own way back comes first (from item to item, from guide to guide), as with the key.
            let own = id.strip_prefix("app").and_then(|w| all.iter().find(|c| c.off.is_none() && c.id.strip_prefix(here) == Some(w))).filter(|_| matches!(id, "app.back" | "app.forward"));
            let Some(k) = own.or_else(|| all.iter().find(|c| c.id == id)) else { return };
            let tip = k.shortcut.map_or(k.title.clone(), |s| format!("{} ({})", k.title, kit::menu::keys(&ctx, &s)));
            let b = u.add_enabled_ui(k.off.is_none(), |ui| controls::icon_button(ui, k.icon, &tip)).inner;
            if b.clicked() { go = Some(k.clone()) }
        };
        let from = heads.last().map_or(r.left() + 8.0, |h| h.rect.right() + 10.0);
        let mut u = part(ui, Rect::from_min_max(pos2(from, r.top() + 3.0), pos2(r.right(), r.bottom() - 3.0)), "back", Layout::left_to_right(Align::Center));
        u.spacing_mut().item_spacing.x = 2.0;
        for id in ["app.back", "app.forward"] { tool(&mut u, id) }
        let from = u.min_rect().right() + 12.0;
        let mut u = part(ui, r.shrink2(vec2(8.0, 3.0)), "tools", Layout::right_to_left(Align::Center));
        u.spacing_mut().item_spacing.x = 2.0;
        // Large text in a small window: the finder is only its picture then, and what stands in a menu too goes first.
        const TOOL: f32 = 32.0;
        let room = r.right() - 8.0 - from;
        let tools: &[&str] = if room > TOOL * 5.0 + 8.0 { &["shell.refresh_navigators", "app.refresh", "app.redo", "app.undo"] } else if room > TOOL * 3.0 + 8.0 { &["app.redo", "app.undo"] } else { &[] };
        for id in tools { tool(&mut u, id) }
        let wide = if r.width() > 1180.0 { 210.0 } else if room > TOOL * tools.len() as f32 + 126.0 { 118.0 } else { 28.0 };
        if let Some(k) = all.iter().find(|c| c.id == "shell.palette") { u.add_space(8.0); if finder(&mut u, wide, k) { go = Some(k.clone()) } }
        let to = u.min_rect().left() - 12.0;
        if house(ui, Rect::from_min_max(pos2(from, r.top() + 4.0), pos2(to, r.bottom() - 5.0)), r.center().x, &self.shared.project, &self.ops.status()) { go = all.iter().find(|c| c.id == "shell.connect").cloned() }
        if let Some(k) = go { self.learn(&ctx, false, &k); self.run(&ctx, &k) }
        enum Line<'a> { One(&'a Command), Sub(&'a str, Vec<&'a Command>) }
        fn line(ui: &mut Ui, k: &Command, letter: Option<char>) -> bool {
            // A key the page handles itself is written there too: it works where the keyboard is.
            let s = k.shortcut.map_or_else(|| k.shown_key.to_string(), |s| kit::menu::keys(ui.ctx(), &s));
            let r = menu::item_letter(ui, k.icon, &k.title, &s, k.checked, k.off.as_deref().unwrap_or(""), letter);
            // One that cannot run says why when its letter is pressed.
            let by_key = !ui.is_sizing_pass() && letter.and_then(|l| egui::Key::from_name(&l.to_uppercase().to_string())).is_some_and(|k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k)));
            if by_key { ui.close() }
            let hit = r.clicked() || by_key;
            if !k.about.is_empty() && k.off.is_none() { r.on_hover_text(k.about); }
            hit
        }
    }

    /// The menu that Alt and a letter asks for, and that letter is not typed anywhere.
    fn menus_by_key(&self, ctx: &egui::Context) -> Option<usize> {
        if cfg!(target_os = "macos") || ctx.memory(|m| m.top_modal_layer().is_some()) { return None }
        let n = ctx.input_mut(|i| MENUS.iter().position(|(m, _)| egui::Key::from_name(&m[..1]).is_some_and(|k| i.modifiers.alt && !i.modifiers.ctrl && !i.modifiers.shift && i.consume_key(egui::Modifiers::ALT, k))))?;
        // Some systems send the letter as text as well.
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t.eq_ignore_ascii_case(&MENUS[n].0[..1]))));
        Some(n)
    }

    fn navigation(&mut self, ui: &mut Ui, r: Rect) {
        let c = colors();
        ui.painter().rect_filled(r, CornerRadius::ZERO, c.raised);
        let on = self.ops.is_connected();
        let count = RAIL.iter().flat_map(|g| g.iter()).filter(|k| self.slots.iter().any(|s| s.area.key() == **k)).count();
        const GAP: f32 = 13.0;
        let h = if self.narrow { 46.0f32 } else { 66.0 }.min((r.height() - 12.0 - GAP) / count.max(1) as f32);
        let mut y = r.top() + 6.0;
        for (g, keys) in RAIL.iter().enumerate() {
            if g > 0 && y > r.top() + 6.0 { ui.painter().hline(r.shrink2(vec2(12.0, 0.0)).x_range(), y + 5.0, Stroke::new(1.0, c.line_strong)); y += GAP - 2.0 }
            for key in *keys {
                let Some(i) = self.slots.iter().position(|s| s.area.key() == *key && s.area.place() == Place::Page) else { continue };
                let a = &self.slots[i].area;
                let b = Rect::from_min_size(pos2(r.left() + 5.0, y), vec2(r.width() - 10.0, h - 3.0));
                y += h;
                let me = ui.scope_id().with(("nav", a.key()));
                let resp = ui.interact(b, me, Sense::click());
                let here = i == self.page;
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, here, format!("Go to {}", a.name())));
                let p = ui.painter();
                if here { p.rect_filled(b, CornerRadius::same(7), c.accent_soft); p.rect_filled(Rect::from_min_size(b.min + vec2(-5.0, 9.0), vec2(3.0, b.height() - 18.0)), CornerRadius { ne: 2, se: 2, nw: 0, sw: 0 }, c.accent); }
                else if resp.hovered() { p.rect_filled(b, CornerRadius::same(7), c.hover); }
                if resp.has_focus() { p.rect_stroke(b, CornerRadius::same(7), Stroke::new(1.5, c.focus), egui::StrokeKind::Inside); }
                // Nothing to see there before a system is open: it can be clicked, and it looks like it.
                let waits = !on && !a.alone();
                let ink = if here { c.strong } else if waits { c.faint } else if resp.hovered() { c.text } else { c.muted };
                let hue = if here || resp.hovered() { a.icon().hue() } else if waits { c.faint } else { a.icon().hue().lerp_to_gamma(c.muted, 0.35) };
                if self.narrow { a.icon().paint(p, b.center(), 20.0, hue) }
                else {
                    let font = FontId::new(small().size, if here { medium() } else { egui::FontFamily::Proportional });
                    // The whole name: on two lines when it is two words, as long as the button is high enough for both.
                    let (one, two) = a.name().split_once(' ').unwrap_or((a.name(), ""));
                    let row = ui.fonts_mut(|f| f.row_height(&font));
                    let lines: Vec<&str> = if two.is_empty() { vec![one] } else if b.height() >= 23.0 + 2.0 * row { vec![one, two] } else { vec![a.name()] };
                    let pic = 20.0f32.min(b.height() - lines.len() as f32 * row - 3.0);
                    let top = b.top() + (b.height() - lines.len() as f32 * row - pic.max(0.0) - 1.0) / 2.0;
                    if pic >= 11.0 { a.icon().paint(p, pos2(b.center().x, top + pic / 2.0), pic, hue) }
                    for (n, t) in lines.iter().enumerate() {
                        let g = p.layout_no_wrap(t.to_string(), font.clone(), ink);
                        // A long name on one line, or very large text: smaller instead of cut.
                        let g = if g.size().x > b.width() - 2.0 { p.layout_no_wrap(t.to_string(), FontId::new((font.size * (b.width() - 2.0) / g.size().x).max(6.0), font.family.clone()), ink) } else { g };
                        p.galley(pos2(b.center().x - g.size().x / 2.0, top + pic.max(0.0) + 1.0 + n as f32 * row + (row - g.size().y) / 2.0), g, ink);
                    }
                }
                // Held over a screen for a moment: go there, still holding.
                let go = resp.clicked() || drag::rests_on(ui, me, b);
                let keys = self.shared.go.iter().find(|g| g.1 == a.name()).map(|g| format!(" ({})", kit::menu::keys(ui.ctx(), &g.0))).unwrap_or_default();
                let tip = format!("{}{keys}\n{}{}", a.name(), ABOUT.iter().find(|t| t.0 == a.key()).map_or("", |t| t.1), if waits { "\nOpens after you connect" } else { "" });
                resp.on_hover_text(tip);
                if go {
                    if !here { let c = go_key(self.slots[i].area.key()).map(|k| Command::new("app.go", self.slots[i].area.name(), Icon::None).key(egui::Modifiers::COMMAND, k)); if let Some(c) = c { self.learn(ui.ctx(), false, &c) } }
                    self.go(i)
                }
            }
        }
    }

    fn status_bar(&mut self, ui: &mut Ui, r: Rect) {
        let c = colors();
        let ctx = ui.ctx().clone();
        ui.painter().rect_filled(r, CornerRadius::ZERO, c.window);
        ui.painter().hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, c.line));
        let s = self.ops.status();
        self.was_open = s["state"] == "connected" || self.was_open && s["wanted"] == true;
        let silent = s["silent_ms"].as_u64().filter(|_| s["state"] == "connected");
        // Nothing is drawn while nothing comes, so it looks again when the sign of life is overdue.
        if let Some(ms) = silent { ctx.request_repaint_after(std::time::Duration::from_millis(SILENT.saturating_sub(ms).max(1000))) }
        let (ink, text) = match s["state"].as_str() {
            Some("connected") if silent.is_some_and(|ms| ms >= SILENT) => (c.warn, format!("The controller has not answered for {} seconds", silent.unwrap_or(0) / 1000)),
            // One text: a stand-in name of Demo Mode is longer or shorter, and nothing behind it may be run over.
            Some("connected") => (c.ok, format!("Connected to {}{}", s["host"].as_str().unwrap_or("the controller"), s["director"]["version"].as_str().map(|v| format!(", OS {v}")).unwrap_or_default())),
            Some("connecting") => (c.warn, "Connecting...".into()),
            _ if s["error"].is_string() => (c.danger, if self.was_open { "Connection lost" } else { "Could not connect" }.into()),
            _ => (c.faint, "Disconnected".into()),
        };
        // The right side first: it is always whole, and the left one has the rest.
        let mut u = part(ui, r.shrink2(vec2(12.0, 2.0)), "right", Layout::right_to_left(Align::Center));
        if self.settings.flag("app.debug") {
            let worst = self.times.iter().map(|t| t.1).fold(0.0, f32::max);
            controls::hint(&mut u, &format!("{} frames/s, slowest {worst:.1} ms", self.times.len()));
        }
        self.with(&ctx, |_, shell, cx| if let Some(s) = shell { s.status(&mut u, cx) });
        let end = u.min_rect().left() - 14.0;
        let mut u = part(ui, Rect::from_min_max(r.min + vec2(12.0, 2.0), pos2(end.max(r.left() + 12.0), r.bottom() - 2.0)), "left", Layout::left_to_right(Align::Center));
        let (d, resp) = u.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
        u.painter().circle_filled(d.center(), 4.0, ink);
        if let Some(e) = s["error"].as_str() { resp.on_hover_text(area::c4_ctx::in_words(e)); }
        // Point at it for the details of the connection, click for the rest (About).
        let said = u.add(egui::Label::new(egui::RichText::new(&text).font(small()).color(c.muted)).truncate().sense(Sense::click()));
        if s["state"] == "connected" {
            let t = |k: &str| s["director"][k].as_str().unwrap_or("").to_string();
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
            let since = s["since_ms"].as_u64().filter(|t| *t > 0 && *t <= now).map(|t| (now - t) / 60_000).map(|m| match m { 0 => "less than a minute".to_string(), 1 => "1 minute".into(), 2..=119 => format!("{m} minutes"), _ => format!("{} hours", m / 60) }).unwrap_or_default();
            let mut lines = vec![format!("Address: {}:{}", s["host"].as_str().unwrap_or(""), s["port"].as_u64().unwrap_or(5021))];
            for (k, v) in [("Controller", t("name")), ("Its id", t("uuid")), ("OS", t("version")), ("Secured with", s["tls"].as_str().unwrap_or("").to_string()), ("Connected for", since)] { if !v.is_empty() && v != "Unknown" { lines.push(format!("{k}: {v}")) } }
            lines.push(if s["route"] == "remote" { "Reached through the account".into() } else { "Reached on this network".into() });
            if s["read_only"] == true { lines.push("Look only: nothing on it can be changed from this program".into()) }
            if said.on_hover_text(lines.join("\n")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { self.publish(area::Msg::Run("shell.about".into())); ctx.request_repaint() }
        }
        if let Some(t) = if self.undo.busy() { Some("Undo or Redo is running") } else { (self.ops.running() > 0).then_some("Working") } { states::busy(&mut u); if u.available_width() > 150.0 { controls::hint(&mut u, t); } }
        // What an area wants to be known on every page. A click goes there.
        for (key, text) in self.shared.notes.clone() {
            let r = u.add(egui::Label::new(egui::RichText::new(&text).font(small()).color(c.accent_hover)).truncate().sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
            if r.clicked() && let Some(p) = self.slots.iter().find(|p| p.area.key() == key) { let k = p.area.key(); self.publish(area::Msg::Show(k)); ctx.request_repaint() }
        }
        // The key of what was just done with the mouse. It is only a tip: without room for a few words it is not there.
        if let Some((until, text)) = &self.told {
            if ctx.input(|i| i.time) >= *until { self.told = None }
            else if u.available_width() > 110.0 { u.add_space(6.0); Icon::Keyboard.show_with(&mut u, 14.0, c.accent_hover); u.add(egui::Label::new(egui::RichText::new(text).font(small()).color(c.text)).truncate()); }
        }
    }
}

/// The box that is always there: it looks like what it opens, a field to type in.
fn finder(ui: &mut Ui, width: f32, k: &Command) -> bool {
    let c = colors();
    let (r, resp) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click());
    let keys = k.shortcut.map(|s| menu::keys(ui.ctx(), &s)).unwrap_or_default();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Find Anything"));
    let hot = resp.hovered() || resp.has_focus();
    ui.painter().rect(r, CornerRadius::same(6), c.input, Stroke::new(1.0, if hot { c.accent } else { c.line_strong }), egui::StrokeKind::Inside);
    Icon::Search.paint(ui.painter(), pos2(r.left() + 14.0, r.center().y), 13.0, if hot { c.text } else { c.muted });
    if width > 40.0 { ui.painter().text(pos2(r.left() + 26.0, r.center().y), Align2::LEFT_CENTER, "Find Anything", FontId::new(small().size, medium()), if hot { c.text } else { c.muted }); }
    if width > 170.0 { ui.painter().text(pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, &keys, small(), c.faint); }
    resp.on_hover_text(format!("Type a command, a page, a room, a device or a customer ({keys})")).clicked()
}
/// Which house is open: its name with a picture of a house, in the middle as long as there is room. A click changes it.
fn house(ui: &mut Ui, room: Rect, middle: f32, project: &str, state: &area::Value) -> bool {
    let c = colors();
    let on = state["state"] == "connected";
    let name = if project.is_empty() { state["director"]["name"].as_str().unwrap_or("") } else { project };
    let (name, ink) = if !on || name.is_empty() { ("No system open", c.muted) } else if name == "Unknown" { ("A system without a name", c.strong) } else { (name, c.strong) };
    if room.width() < 70.0 { return false }
    let mut job = egui::text::LayoutJob::simple_singleline(name.into(), FontId::new(sizes().font + 1.0, semibold()), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width((room.width() - 42.0).min(320.0));
    let g = ui.painter().layout_job(job);
    let w = g.size().x + 42.0;
    let x = (middle - w / 2.0).clamp(room.left(), (room.right() - w).max(room.left()));
    let r = Rect::from_min_size(pos2(x, room.top()), vec2(w, room.height()));
    let resp = ui.interact(r, ui.scope_id().with("house"), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, if on { format!("Open system: {name}") } else { name.to_string() }));
    let hot = resp.hovered() || resp.has_focus();
    ui.painter().rect(r, CornerRadius::same(6), if hot { c.hover } else if on { c.accent_soft } else { c.raised }, Stroke::new(1.0, if hot { c.accent } else { c.line_strong }), egui::StrokeKind::Inside);
    Icon::Building.paint(ui.painter(), pos2(r.left() + 16.0, r.center().y), 15.0, if on { Icon::Building.hue() } else { c.faint });
    ui.painter().galley(pos2(r.left() + 29.0, r.center().y - g.size().y / 2.0), g, ink);
    let tip = if on { format!("You are in this house: {name}\n{}{}\nClick to go to another one", state["host"].as_str().unwrap_or(""), if state["read_only"] == true { ", look only" } else { "" }) } else { "Click to choose a system".into() };
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

#[cfg(all(test, feature = "ui-shell", feature = "ui-system", feature = "ui-script", feature = "ui-tools"))]
mod tests {
    use super::*;
    use area::{Ops, record::Recording};
    /// Every page in turn, with its commands and those of the frame: nothing is lost between the menus, every page
    /// can be reached, one key does one thing, and the words that were given up do not come back.
    #[test]
    fn every_command_has_its_place() {
        let ctx = egui::Context::default();
        let rec = Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/crates/ui-system/tests/session.json")).unwrap();
        let mut app = App::new(&ctx, crate::modules::modules(), |_| Ops::recorded(rec), None);
        let mut wrong: Vec<String> = vec![];
        let pages: Vec<&'static str> = app.slots.iter().map(|s| s.area.key()).collect();
        for p in &pages { if !RAIL.iter().copied().flatten().chain(&MENU_ONLY).any(|k| k == p) && app.slots.iter().find(|s| s.area.key() == *p).unwrap().area.place() == Place::Page { wrong.push(format!("the page {p} is in no list")) } }
        for page in pages {
            if !app.show_area(page) { continue }
            let all = app.commands(&ctx);
            for k in all.iter().filter(|k| !k.menu.is_empty()) {
                let top = k.menu.split('/').next().unwrap();
                let there = MENUS.iter().find(|m| m.0 == top).is_some_and(|(m, groups)| *m == "Go" || match sub_of(k) {
                    Some(s) => groups.iter().any(|g| g.iter().any(|i| i.strip_prefix('/').is_some_and(|n| n.eq_ignore_ascii_case(s)))),
                    None => placed(k) || groups.iter().any(|g| g.contains(&"*")),
                });
                if !there { wrong.push(format!("{page}: {} ({}) is shown nowhere", k.id, k.menu)) }
            }
            for (i, k) in all.iter().enumerate() {
                if let Some(s) = k.shortcut && let Some(o) = all[..i].iter().find(|o| o.shortcut == Some(s) && o.id != k.id) { wrong.push(format!("{page}: {} and {} have one key", o.id, k.id)) }
                for old in ["Take out", "Read again", "Swap", "Check project", "device functions", "program steps", "Live Log"] { if k.title.to_lowercase().contains(&old.to_lowercase()) { wrong.push(format!("{page}: \"{}\" ({}) is an old word", k.title, k.id)) } }
            }
        }
        // Every word of Composer leads to a command or a page that is there, from some page.
        app.show_area("system");
        let mut ids: Vec<&'static str> = app.commands(&ctx).iter().map(|k| k.id).collect();
        ids.extend(app.elsewhere(&ctx).iter().map(|k| k.0.id));
        for (word, _, to) in ui_shell::composer_words::WORDS { match to {
            ui_shell::composer_words::To::Run(id) if !ids.contains(id) => wrong.push(format!("{word} leads to {id}, which is not there")),
            ui_shell::composer_words::To::Page(p) if !RAIL.iter().copied().flatten().chain(&MENU_ONLY).any(|k| k == p) => wrong.push(format!("{word} leads to the page {p}, which is not there")),
            _ => {}
        } }
        wrong.sort();
        wrong.dedup();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
