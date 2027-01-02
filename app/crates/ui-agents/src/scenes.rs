//! Advanced Lighting: the scenes at the left, the open scene at the right.
//!
//! Lights are edited in bulk: select one or many rows and the panel under the table changes all
//! of them. No dragging is needed anywhere.
use crate::color;
use crate::gone::Of;
use crate::parts::{self, Told, helped, keys, small};
use crate::scene_file::Bring;
use crate::typed::{self, After, Cell, Go, Options};
use crate::work::{Batch, Part, Plan, Then, Work, b, count, i, list, ms, s, secs};
use area::script::EventRef;
use area::{Cx, Msg, Value, json};
use egui::Ui;
use kit::props::Kind;
use kit::{Column, Files, Icon, Prop, Size, Table, controls, menu, pane, split, states, tabs};
use std::borrow::Cow;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Default)]
enum Tab { #[default] Loads, Rooms, Settings }
/// Loads that are being chosen for a scene, and what they get in it.
#[derive(Default)]
struct Adding { table: Table, level: String, rate: String, /** Not in the toggle scene of this one: it gets the same loads otherwise. */ alone: bool }
/// A scene that was told to move: its state is read again once a second until it is `to` (or, for a ramp, another one).
struct Watch { scene: i64, was: bool, to: Option<bool>, next: f64, until: f64 }
#[derive(Default)]
pub struct Scenes { /** Another page asked for the scene with this name. */ named: Option<String>, /** The frame this page was last drawn in. */ drawn: u64, /** The levels of every load over time are shown. */ graphs: bool, /** The Graphs window's time scale and whether all loads share one chart. */ chart: crate::chart::View, list: Table, room: i64, light: Option<i64>, tab: Tab, loads: Table, grid: Told, form: Told, add: Option<Adding>, /** Scenes being chosen that get the button colors of the open one. */ same: Option<Table>, /** A file being chosen: scenes to save (all when empty), or none to bring some in. */ file: Option<Files<Option<Vec<i64>>>>, bring: Option<Bring>, /** The scene that is dimmed or brightened while a button is held. */ ramping: Option<i64>, /** The scene that was just deleted, while the list still has it. */ gone: Option<i64>, /** The scene that was just made, until the list has it, and whether it asks for its loads. */ made: Option<(i64, bool)>, /** The scene whose first load was selected when it opened. */ first: Option<i64>, /** Rows of actions that were just added: they are selected as soon as the scene has them. */ added: Vec<i64>, /** The keys belong to the loads, not to the list of scenes. */ in_loads: bool, /** The columns the list of loads had last. */ cols: Vec<&'static str>, /** The cell of the loads that is being typed in. */ cell: Option<Cell>, watch: Option<Watch>, /** The scene without a toggle that somebody wants to deactivate. */ off: Option<i64> }

/// The part of the driver file this page belongs to, for its words.
const FILE: &str = "adv_lighting";
fn says(word: &str) -> &'static str { c4_area_agents::words::says(FILE, word) }
const LIST: &[Column] = &[Column::new("name", "Scene", 180.0).grow(), Column::new("n", "Loads", 60.0).right()];
/// In Composer's order.
const LOADS: &[Column] = &[
    Column::new("both", "Name", 130.0).grow(), Column::new("name", "Name", 130.0).grow(), Column::new("room", "Room", 96.0), Column::new("step", "Action", 62.0), Column::new("delay", "Delay", 58.0).right(), Column::new("track", "Brightness Tracking", 143.0),
    Column::new("rate", "Brightness Rate", 108.0).right(), Column::new("level", "Level", 70.0).right(), Column::new("preset", "Brightness Preset", 134.0), Column::new("hold", "Hold Ramp/Fade", 122.0), Column::new("color", "Color", 108.0),
];
const PICK: &[Column] = &[Column::new("name", "Name", 200.0).grow(), Column::new("room", "Room", 150.0), Column::new("type", "Type", 76.0)];
const LEVEL: &[(&str, &str)] = &[("4", "At Scene Final Level"), ("3", "On at Level"), ("2", "Is On"), ("1", "Is Off"), ("0", "Don't Track")];
const COLOR: &[(&str, &str)] = &[("2", "Scene Final Color"), ("1", "Specific Color"), ("0", "Don't Track")];
const SPEED: &[(&str, &str)] = &[("0", "Off"), ("1", "Low"), ("2", "Medium"), ("3", "Med-high"), ("4", "High")];
const ON: &[(&str, &str)] = &[("0", "Off"), ("100", "On")];
/// The columns that fit. What a scene does not use (a second action, a preset, a color) is left out; then the ones a
/// dealer fills in most often stay longest. Without room for its room, that stands behind the name.
fn columns(width: f32, rows: &[Row]) -> Vec<Column> {
    let used = |f: &dyn Fn(&Row) -> bool| rows.iter().any(f);
    let (steps, colors, follows, presets) = (used(&|r| r.of > 1), used(&|r| b(r.e, "color_enabled")), used(&|r| i(r.e, "level_preset_id") != 0), used(&|r| !list(r.m, "level_presets").is_empty()));
    let mut want = vec!["name", "level", "room", "rate"];
    if steps { want.insert(2, "step") }
    if colors { want.insert(2, "color") }
    if follows { want.push("preset") }
    want.extend(["delay", "track", "hold"]);
    if presets && !follows { want.push("preset") }
    let mut left = width;
    let mut keep = vec![];
    for k in want { let w = LOADS.iter().find(|c| c.key == k).map_or(0.0, |c| c.width); if w <= left { left -= w; keep.push(k) } else if keep.len() < 2 { keep.push(k) } else { break } }
    if !keep.contains(&"room") { keep[0] = "both" }
    LOADS.iter().filter(|c| keep.contains(&c.key)).copied().collect()
}
fn options(o: &[(&str, &str)]) -> Vec<(String, String)> { o.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }

/// One row: a light and one of its timed actions.
struct Row<'a> { m: &'a Value, e: &'a Value, step: i64, of: usize }
impl Row<'_> {
    fn device(&self) -> i64 { i(self.m, "device_id") }
    fn id(&self) -> i64 { self.device() * 100 + self.step }
    fn load(&self) -> &str { s(self.m, "load") }
    fn dims(&self) -> bool { !matches!(self.load(), "switch" | "fan") }
    fn colored(&self) -> bool { b(self.m, "colors") || !self.m["whites"].is_null() }
    /// The level in the words of this light: percent, on or off, or the speed of a fan.
    fn level(&self) -> String { said_level(self.load(), i(self.e, "level")) }
    /// "Cans", or "Cans in Kitchen" when more than one of `all` has that name.
    fn called(&self, all: &[&Row]) -> String { let n = s(self.m, "name"); if all.iter().any(|r| r.device() != self.device() && s(r.m, "name") == n) { format!("{n} in {}", s(self.m, "room")) } else { n.into() } }
    /// The columns that can be typed in, for this load.
    fn takes(&self, key: &str) -> bool { match key { "level" => true, "rate" => self.dims() && b(self.e, "level_enabled"), "delay" => !b(self.m, "one_action"), _ => false } }
    fn choices(&self) -> Option<Options> { match self.load() { "fan" => Some(SPEED), "switch" => Some(ON), _ => None } }
    /// The value of a cell as it is typed.
    fn plain(&self, key: &str) -> String { match key { "level" if self.load() == "switch" => (i(self.e, "level").signum() * 100).to_string(), "level" => i(self.e, "level").to_string(), k => secs(i(self.e, wire(k))) } }
    /// Why it gets no action more or less, empty when it can.
    fn fixed(&self) -> &'static str { if b(self.m, "flash") { "A flashing load has two actions of its own" } else if b(self.m, "one_action") { "This load takes only one action" } else { "" } }
}
/// What the op calls a column.
fn wire(key: &str) -> &str { if key == "rate" { "level_rate" } else { key } }
fn said_level(load: &str, n: i64) -> String { match load { "fan" => SPEED.get(n as usize).map_or("Off", |x| x.1).into(), "switch" => if n > 0 { "On" } else { "Off" }.into(), _ => format!("{n} %") } }
fn rows(scene: &Value) -> Vec<Row<'_>> { list(scene, "members").iter().flat_map(|m| { let of = list(m, "elements").len(); list(m, "elements").iter().enumerate().map(move |(n, e)| Row { m, e, step: n as i64, of }) }).collect() }

impl Scenes {
    /// Another page asked for this scene.
    pub fn go(&mut self, id: i64) { self.list.filter.clear(); (self.light, self.room) = (None, 0); self.list.select(id); self.reset() }
    /// The same by its name, as soon as the scenes are read.
    pub fn go_to(&mut self, name: String) { self.named = Some(name) }
    /// Once a frame, on every agent's screen: the end of a ramp. egui itself forgets a press after
    /// 0.8 seconds or a small move, so the mouse button is asked.
    pub fn let_go(&mut self, cx: &Cx, work: &mut Work) {
        if let Some(v) = work.take(Then::Gone) { self.gone = v["scene_id"].as_i64() }
        if self.ramping.is_some() && !cx.ctx.input(|i| i.pointer.primary_down()) && let Some(id) = self.ramping.take() {
            work.go(cx, Plan::new("scene_ramp", json!({ "scene_id": id, "action": "stop" }), ""))
        }
    }
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, agent: i64) {
        for then in [Then::ShowScene, Then::NewScene] { if let Some(v) = work.take(then) { self.made = Some((v["scenes"][0]["scene_id"].as_i64().unwrap_or(i(&v, "scene_id")), then == Then::NewScene)) } }
        while let Some(v) = work.take(Then::Action) { self.added.push(i(&v, "device_id") * 100 + i(&v, "elements") - 1) }
        let [left, main] = split::columns(ui, "agents.scenes", [Size::Fixed(270.0, 200.0), Size::Rest(420.0)]);
        let answer = cx.ops.read::<Value>("agents", "scenes", json!({}));
        // While a scene is deleted, and until the list without it is here, that scene is not asked for: the
        // controller would answer "No such scene", and the page would count an error for a delete that worked.
        let going = work.busy("scene_delete");
        let Some(all) = answer.show(ui, cx.ops, "Reading the scenes...") else { return };
        if let Some(n) = self.named.take() && let Some(x) = list(&all, "scenes").iter().find(|x| s(x, "name").eq_ignore_ascii_case(&n)) { self.go(i(x, "scene_id")) }
        // Back from another page: a button may have been connected there meanwhile.
        let pass = ui.ctx().cumulative_pass_nr();
        if pass > self.drawn + 2 { cx.ops.refresh("agents/scene_buttons ") }
        self.drawn = pass;
        if self.gone.is_some_and(|g| !list(&all, "scenes").iter().any(|x| i(x, "scene_id") == g)) { self.gone = None }
        // What was just made is opened as soon as the list has it; until then no button works on another scene.
        if let Some((id, empty)) = self.made && list(&all, "scenes").iter().any(|x| i(x, "scene_id") == id) {
            self.made = None;
            // It is shown, also when what was looked for before would hide it.
            self.list.filter.clear(); (self.light, self.room) = (None, 0);
            self.list.select(id); self.reset(); if empty { self.add = Some(Adding::default()) }
        }
        self.watching(cx, work, &all);
        pane(ui, left, |ui| self.left(ui, cx, work, &all, agent));
        pane(ui, main, |ui| match self.list.one() {
            _ if self.made.is_some() => states::loading(ui, "Reading the new scene..."),
            Some(id) if going || Some(id) == self.gone => states::loading(ui, "Deleting the scene..."),
            Some(id) if list(&all, "scenes").iter().any(|x| i(x, "scene_id") == id) => self.scene_pane(ui, cx, work, &all, id, agent),
            _ => states::empty(ui, Icon::Scene, "No scene selected", "Select a scene at the left, or add one."),
        });
        if !going && self.gone.is_none() && self.made.is_none() { self.add_dialog(cx, work); self.same_dialog(cx, work, &all); self.off_dialog(cx, work); self.graphs_window(cx) }
        if let Some((what, paths)) = Files::show(&mut self.file, cx.ctx) {
            // When it is there already, the person said in the window that it may go.
            let (path, there) = (paths[0].to_string_lossy().into_owned(), paths[0].exists());
            match what {
                None => self.bring = Some(Bring::new(path)),
                Some(ids) => { let mut a = json!({ "path": path, "replace": there }); if !ids.is_empty() { a["scene_ids"] = json!(ids) } work.go(cx, Plan::new("scene_export", a, format!("Saved to {path}"))) }
            }
        }
        if let Some(mut b) = self.bring.take() && b.show(cx, work) { self.bring = Some(b) }
    }

    fn left(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, all: &Arc<Value>, agent: i64) {
        let open = self.list.one().and_then(|id| list(all, "scenes").iter().find(|x| i(x, "scene_id") == id)).map(|x| (i(x, "scene_id"), s(x, "name")));
        // In a narrow pane they stand in "More".
        let named = ui.available_width() > 225.0;
        controls::toolbar(ui, |ui| {
            if controls::button(ui, Icon::Add, "Add scene").clicked() { add_scene(work) }
            menu::button(ui, Icon::More, "More", |ui| {
                if !named && let Some((id, name)) = open {
                    if menu::item(ui, Icon::Duplicate, "Copy...", "").clicked() { copy(work, all, id, name) }
                    if menu::item(ui, Icon::Rename, "Rename...", "F2").clicked() { rename(work, id, name) }
                    if menu::danger(ui, Icon::Delete, "Delete...", "Del").clicked() { delete(work, agent, id, name) }
                    menu::separator(ui);
                }
                if menu::item(ui, Icon::Download, "Import Scenes...", "").clicked() { self.file = Some(Files::open("Import Scenes", "Open", None).kind("Lighting scenes", &["scenes"])) }
                let none = if list(all, "scenes").is_empty() { "There are no scenes" } else { "" };
                if menu::item_with(ui, Icon::Export, "Export Scenes...", "", None, none).clicked() { self.file = Some(Files::save("Export Scenes", "Lighting scenes", Some(vec![])).kind("Lighting scenes", &["scenes"])) }
                menu::separator(ui);
                if menu::item(ui, Icon::Sync, "Sync All Scenes", "").clicked() { sync(work, None) }
            });
        });
        if named { controls::toolbar(ui, |ui| {
            for (k, t) in ["Copy", "Rename", "Delete"].into_iter().enumerate() {
                if controls::button_with(ui, Icon::None, t, controls::Tone::Quiet, open.is_some(), "Select a scene first").clicked() && let Some((id, name)) = open { match k { 0 => copy(work, all, id, name), 1 => rename(work, id, name), _ => delete(work, agent, id, name) } }
            }
        }); }
        controls::toolbar(ui, |ui| { controls::search(ui, &mut self.list.filter, "Find a scene", 0.0); });
        let lights = cx.ops.read::<Value>("agents", "scene_lights", json!({})).value;
        if let Some(l) = &lights {
            let mut rooms: Vec<(i64, &str)> = list(l, "lights").iter().map(|x| (i(x, "room_id"), s(x, "room"))).collect();
            rooms.sort_by(|a, b| kit::table::natural(a.1, b.1)); rooms.dedup(); rooms.insert(0, (0, "By Room"));
            controls::toolbar(ui, |ui| {
                let on = self.light.is_some() || self.room != 0;
                let half = ((ui.available_width() - 8.0 - if on { 32.0 } else { 0.0 }) / 2.0).clamp(56.0, 112.0);
                controls::choice(ui, "By Room", &mut self.room, &rooms, half);
                let items: Vec<kit::Item> = list(l, "lights").iter().map(|x| kit::Item::new(i(x, "id"), s(x, "name"), s(x, "room"), load(x))).collect();
                kit::pickers::pick(ui, "scene light", &mut self.light, &items, "By Device", half);
                if on && controls::icon_button(ui, Icon::Close, "Clear Filters").clicked() { (self.light, self.room) = (None, 0) }
            });
        }
        let has = |x: &Value, k: &str, id: i64| list(x, k).iter().any(|v| v.as_i64() == Some(id));
        let show: Vec<&Value> = list(all, "scenes").iter().filter(|x| (self.room == 0 || has(x, "room_ids", self.room)) && self.light.is_none_or(|l| has(x, "member_ids", l))).collect();
        let out = self.list.view(LIST, show.len(), |r| i(show[r], "scene_id")).single().empty(if list(all, "scenes").is_empty() { "No scenes yet." } else { "No scene fits." })
            .icon(|r| (Icon::Scene, if b(show[r], "is_active") { None } else { Some(kit::colors().faint) }))
            .text(|r, c| if c == 0 { Cow::from(s(show[r], "name")) } else { list(show[r], "member_ids").len().to_string().into() }).show(ui);
        // What is open is in the list: no button and no key works on a scene that nobody sees.
        let shown: Vec<i64> = self.list.shown().iter().filter_map(|r| show.get(*r)).map(|x| i(x, "scene_id")).collect();
        let hidden = self.made.is_none() && self.list.one().is_none_or(|id| !shown.contains(&id));
        if hidden && (self.list.one().is_some() || !shown.is_empty()) {
            match shown.first() { Some(id) => self.list.select(*id), None => (self.list.selected.clear(), self.list.cursor = None).0 }
            self.reset(); ui.ctx().request_repaint();
        } else if out.changed { self.reset() }
        out.menu(|ui, id| {
            let Some(x) = show.iter().find(|x| i(x, "scene_id") == id) else { return };
            let name = s(x, "name");
            if menu::item(ui, Icon::Rename, "Rename...", "F2").clicked() { rename(work, id, name) }
            if menu::item(ui, Icon::Duplicate, "Copy...", "").clicked() { copy(work, all, id, name) }
            if menu::item(ui, Icon::AreaProgramming, "Open in Programming", "").clicked() { program(cx, agent, id, name) }
            if menu::item(ui, Icon::Export, "Export Scene...", "").clicked() { self.file = Some(Files::save("Export Scene", name, Some(vec![id])).kind("Lighting scenes", &["scenes"])) }
            menu::separator(ui);
            if menu::danger(ui, Icon::Delete, "Delete...", "Del").clicked() { delete(work, agent, id, name) }
        });
        if out.focused || out.changed { self.in_loads = false }
        if (out.focused || !self.in_loads && keys(ui, false)) && let Some(x) = self.list.one().and_then(|id| show.iter().find(|x| i(x, "scene_id") == id)) {
            if ui.input(|k| k.key_pressed(egui::Key::F2)) { rename(work, i(x, "scene_id"), s(x, "name")) }
            if ui.input(|k| k.key_pressed(egui::Key::Delete)) { delete(work, agent, i(x, "scene_id"), s(x, "name")) }
        }
    }
    fn reset(&mut self) { self.cell = None; self.loads.selected.clear(); self.grid.reset(); self.form.reset(); self.first = None; self.added.clear() }

    /// After a scene was told to move, its state is read again once a second, until it is what was asked for or the
    /// lights have had their time. The controller itself does not tell when a scene becomes active.
    fn watching(&mut self, cx: &Cx, work: &Work, all: &Value) {
        let Some(w) = &mut self.watch else { return };
        let now = cx.ctx.input(|k| k.time);
        let is = list(all, "scenes").iter().find(|x| i(x, "scene_id") == w.scene).map(|x| b(x, "is_active"));
        let there = match w.to { Some(to) => is == Some(to), None => is.is_some_and(|a| a != w.was) };
        if self.list.one() != Some(w.scene) || is.is_none() || now > w.until || there && w.next > 0.0 { self.watch = None; return }
        if now >= w.next && !work.busy("scene_run") { w.next = now + 1.0; cx.ops.refresh("agents/scenes "); cx.ops.refresh("agents/scene ") }
        cx.ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    /// The longest a load of the scene takes, and a little more for the controller.
    fn watch(&mut self, cx: &Cx, scene: &Value, id: i64, to: Option<bool>) {
        let longest = rows(scene).iter().map(|r| i(r.e, "delay") + i(r.e, "level_rate").max(i(r.e, "color_rate"))).max().unwrap_or(0) as f64 / 1000.0;
        let ramp = if to.is_none() { i(scene, "hold_rate_up").max(i(scene, "hold_rate_down")) as f64 / 1000.0 } else { 0.0 };
        let now = cx.ctx.input(|k| k.time);
        self.watch = Some(Watch { scene: id, was: b(scene, "is_active"), to, next: 0.0, until: now + longest.max(ramp) + 5.0 });
    }

    fn scene_pane(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, all: &Arc<Value>, id: i64, agent: i64) {
        let Some(scene) = cx.ops.read::<Value>("agents", "scene", json!({ "scene_id": id })).show(ui, cx.ops, "Reading the scene...") else { return };
        let name = s(&scene, "name").to_string();
        let active = list(all, "scenes").iter().find(|x| i(x, "scene_id") == id).map_or(b(&scene, "is_active"), |x| b(x, "is_active"));
        controls::toolbar(ui, |ui| {
            ui.label(egui::RichText::new(&name).font(egui::FontId::new(kit::sizes().title, kit::theme::semibold())).color(kit::colors().strong));
            let c = kit::colors();
            controls::badge(ui, if active { "Active" } else { "Inactive" }, if active { c.ok } else { c.muted }).on_hover_text(if i(&scene, "track_mode") == 1 { "Active when any of its loads matches" } else { "Active when all its loads match" });
            if self.watch.is_some() { states::busy(ui) }
            if controls::button(ui, Icon::AreaProgramming, "Open in Programming").on_hover_text("The script that runs when this scene becomes active").clicked() { program(cx, agent, id, &name) }
        });
        let ready = !list(&scene, "members").is_empty();
        let ramp = ready && b(&scene, "ramp_capable");
        let back = b(&scene, "off_toggle") || !scene["toggle_id"].is_null();
        controls::toolbar(ui, |ui| {
            const MOVES: &str = "Moves the real lights now";
            const HOLD: &str = "Moves the real lights now. Hold it down, like a keypad button";
            let run = |a: &str, t: &str| Plan::new("scene_run", json!({ "scene_id": id, "action": a }), format!("{t} sent"));
            let why = "Add a load first";
            if controls::button_with(ui, Icon::Play, "Activate", controls::Tone::Primary, ready, why).on_hover_text(MOVES).clicked() { work.go(cx, run("activate", "Activate")); self.watch(cx, &scene, id, Some(true)) }
            // Without a toggle the controller does nothing at all: the page asks what it should do.
            if controls::button_with(ui, Icon::Stop, "Deactivate", controls::Tone::Normal, ready, why).on_hover_text(MOVES).clicked() { if back { work.go(cx, run("deactivate", "Deactivate")); self.watch(cx, &scene, id, Some(false)) } else { self.off = Some(id) } }
            // Held like a keypad button: it ramps until the mouse button is let go (see `let_go`).
            let tight = ui.available_width() < 230.0;
            for (a, t, icon) in [("up", "Ramp Up", Icon::Up), ("down", "Ramp Down", Icon::Down)] {
                // One hint at a time: how to use it, or why it is off.
                let r = if tight { ui.add_enabled_ui(ramp, |ui| controls::icon_button(ui, icon, t)).inner } else { let r = controls::button_with(ui, icon, t, controls::Tone::Quiet, ramp, if ready { "No load of this scene can ramp" } else { why }); if ramp { r.on_hover_text(HOLD) } else { r } };
                if r.is_pointer_button_down_on() && self.ramping.is_none() { self.ramping = Some(id); self.watch(cx, &scene, id, None); work.go(cx, Plan::new("scene_ramp", json!({ "scene_id": id, "action": a }), "")) }
            }
            if !ready { small(ui, why) }
            if work.busy("scene_apply") || work.busy("scene_element_set") { states::busy(ui) }
        });
        if ready && !back { self.wired(ui, cx, work, id) }
        tabs(ui, "scene", &mut self.tab, &[(Tab::Loads, "Loads"), (Tab::Rooms, "Rooms"), (Tab::Settings, "Scene settings")]);
        match self.tab { Tab::Loads => self.lights(ui, cx, work, &scene, id), Tab::Rooms => rooms(ui, cx, work, id), Tab::Settings => self.settings(ui, cx, work, &scene, all, id) }
    }

    /// A keypad button toggles a scene that has nothing to toggle to: it activates it on every press and never turns it off.
    /// Nothing else says so, not where the button is connected either.
    fn wired(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, id: i64) {
        let Some(all) = cx.ops.read::<Value>("agents", "scene_buttons", json!({ "scene_id": id })).value else { return };
        let on: Vec<String> = list(&all, "buttons").iter().filter(|w| s(w, "press") == "Toggle").map(|w| format!("{}, {}", s(w, "name"), s(w, "button").trim_end_matches(" Button Link"))).collect();
        if on.is_empty() { return }
        controls::padded(ui, |ui| {
            states::note(ui, Icon::Warning, &format!("{} {} this scene, but it has no Toggle Scene: a second press does not turn it off.", on.join("; "), if on.len() == 1 { "toggles" } else { "toggle" }));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let busy = work.busy("scene_toggle_set") || work.busy("scene_toggle_create");
                if !os3(cx) && controls::button_with(ui, Icon::None, "Use Default Off Toggle", controls::Tone::Normal, !busy, "Saving").on_hover_text("A second press turns the loads of this scene off").clicked() { work.go(cx, Plan::new("scene_toggle_set", json!({ "scene_id": id, "to": "off" }), "Default Off Toggle is set")) }
                if controls::button_with(ui, Icon::None, "Create Custom", controls::Tone::Quiet, !busy, "Saving").on_hover_text(says("Create Custom")).clicked() { work.go(cx, custom(id)) }
            });
            ui.add_space(4.0);
        });
    }

    fn lights(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, scene: &Value, id: i64) {
        let rows = rows(scene);
        if self.first != Some(id) && let Some(r) = rows.first() { self.first = Some(id); if self.loads.selected.is_empty() { self.loads.select(r.id()); self.grid.reset() } }
        // A new action is the one that is meant from now on, and no button works on the old one until it is here.
        let coming = work.busy("scene_element_add") || !self.added.is_empty();
        if !work.busy("scene_element_add") && !self.added.is_empty() && self.added.iter().all(|a| rows.iter().any(|r| r.id() == *a)) {
            self.loads.selected = self.added.drain(..).collect();
            self.loads.cursor = self.loads.selected.first().copied();
            self.grid.reset();
        }
        let picked: Vec<&Row> = rows.iter().filter(|r| self.loads.selected.contains(&r.id())).collect();
        let mut devices: Vec<i64> = picked.iter().map(|r| r.device()).collect();
        devices.dedup();
        let mut graphs = false;
        let mut more = |ui: &mut Ui, work: &mut Work| {
            graphs |= controls::button_with(ui, Icon::None, "Graphs", controls::Tone::Quiet, !rows.is_empty(), "Add a load first").on_hover_text("The level of every load over time: its delays and rates").clicked();
            for (what, t, ok) in [("levels", "Get Light Brightness", "Levels taken from the lights"), ("colors", "Get Light Color", "Colors taken from the lights")] {
                let none = if rows.is_empty() { "Add a load first" } else if what == "colors" && !rows.iter().any(Row::colored) { "No load of this scene has a color" } else { "" };
                if controls::button_with(ui, Icon::None, t, controls::Tone::Quiet, none.is_empty(), none).on_hover_text("For every load of the scene, what it does right now").clicked() { work.go(cx, Plan::new("scene_capture", json!({ "scene_id": id, "what": what }), ok).back_with(restore(id, &rows, what)).linked()) }
            }
        };
        controls::toolbar(ui, |ui| {
            if controls::button(ui, Icon::Add, "Add Loads").clicked() { self.add = Some(Adding::default()) }
            let on = !devices.is_empty();
            if controls::button_with(ui, Icon::Delete, "Remove", controls::Tone::Quiet, on, "Select a load first").on_hover_text("Takes the selected loads out of the scene").clicked() { take_out(cx, work, id, &devices) }
            ui.separator();
            let fixed = if on { picked.iter().map(|r| if r.of >= 16 { "A load has 16 actions at most" } else { r.fixed() }).find(|w| !w.is_empty()).unwrap_or("") } else { "Select a load first" };
            if controls::button_with(ui, Icon::None, "Add Action", controls::Tone::Quiet, fixed.is_empty(), fixed).on_hover_text("One more timed step for the selected loads").clicked() { add_action(cx, work, id, &rows, &devices) }
            let extra = picked.len() == 1 && picked[0].of > 1;
            let fixed = if coming { "The new action is on its way" } else if extra { picked[0].fixed() } else { "Select one row of a load that has more than one action" };
            if controls::button_with(ui, Icon::None, "Remove Action", controls::Tone::Quiet, fixed.is_empty(), fixed).clicked() { work.go(cx, Plan::new("scene_element_remove", json!({ "scene_id": id, "device_id": picked[0].device(), "element": picked[0].step }), "Action removed")) }
            ui.separator();
            more(ui, work)
        });
        self.graphs |= graphs;
        // Undo took the loads away: a cell that was open must not come back with them.
        if rows.is_empty() { self.cell = None; states::empty(ui, Icon::Light, "No loads in this scene", "Use Add Loads to choose them."); return }
        let h = ui.available_height();
        let [top, bottom] = split::rows(ui, "agents.scene", [Size::Rest(140.0), Size::Fixed((h * 0.5).clamp(170.0, 330.0), 120.0)]);
        pane(ui, top, |ui| {
            let cols = columns(ui.available_width(), &rows);
            self.other_columns(&cols);
            // Sorted by a column, the lights change places, never the actions of one light: they stay under it, first to last.
            let places = self.loads.sort.filter(|(c, _)| *c < cols.len()).map(|(c, up)| places(&rows, cols[c].key, up));
            // Enter opens the next cell. While nothing is typed in that one, Ctrl+Z means the change just made, not its text.
            let table = ui.scope_id().with("table");
            if self.cell.as_ref().is_some_and(|c| c.value().is_none()) && ui.input_mut(|k| k.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
                self.cell = None;
                ui.memory_mut(|m| m.request_focus(table));
                cx.undo.undo(cx.ops);
            }
            let (open, mut over, mut after) = (&mut self.cell, None, None);
            let out = self.loads.view(&cols, rows.len(), |r| rows[r].id()).empty("No load fits.")
                .icon(|r| (if rows[r].load() == "fan" { Icon::Fan } else { Icon::Light }, Some(kit::colors().muted)))
                .number(|r, _| places.as_ref().map(|p| p[r]))
                .text(|r, c| cell(&rows[r], cols[c].key))
                .cell(|ui, r, c| {
                    let here = (rows[r].id(), cols[c].key);
                    if ui.input(|k| k.pointer.interact_pos()).is_some_and(|p| ui.max_rect().expand2(egui::vec2(9.0, 0.0)).contains(p)) { over = Some(here) }
                    if let Some(e) = open.as_mut().filter(|e| (e.row, e.key) == here) { after = e.show(ui, &format!("{} of {}", cols[c].title, s(rows[r].m, "name"))); return true }
                    if cols[c].key != "color" || !b(rows[r].e, "color_enabled") { return false }
                    swatch(ui, &rows[r], wide(cx)); true
                }).show(ui);
            if out.focused { self.in_loads = true }
            if out.changed { self.grid.reset() }
            // The table gets the keys back when a cell closes, so the arrows and the next digit go on there.
            if self.cell.as_mut().is_some_and(Cell::lost) && after.is_none() { after = Some(After::Save(Go::Away)) }
            if let Some(a) = after { if !self.typed(cx, work, id, &rows, &cols, a) && self.cell.is_none() { ui.memory_mut(|m| m.request_focus(table)) } }
            else if self.cell.is_none() {
                // Twice on a cell opens that one; F2 or a digit opens the level.
                if let Some(at) = out.activated && ui.input(|k| k.pointer.any_released()) && let Some((_, key)) = over.filter(|o| o.0 == at) { self.open_cell(&rows, at, key, None) }
                else if self.in_loads && keys(ui, out.focused) {
                    let typed = typed::digits(ui);
                    if typed.is_some() || ui.input(|k| k.key_pressed(egui::Key::F2)) {
                        let first = self.loads.shown().iter().filter_map(|n| rows.get(*n)).map(Row::id).find(|r| self.loads.selected.contains(r));
                        if let Some(at) = self.loads.cursor.filter(|c| self.loads.selected.contains(c)).or(first) { self.open_cell(&rows, at, "level", typed.as_deref()) }
                    }
                }
            }
            out.menu(|ui, row| {
                let d = row / 100;
                let free = rows.iter().find(|r| r.id() == row).is_some_and(|r| r.fixed().is_empty() && r.of < 16);
                if free && menu::item(ui, Icon::Add, "Add Action", "").clicked() { add_action(cx, work, id, &rows, &[d]) }
                if menu::item(ui, Icon::AreaSystem, "Show in System Design", "").clicked() { cx.publish(Msg::OpenItem { area: "system", id: d }) }
                menu::separator(ui);
                if menu::item(ui, Icon::Delete, "Remove from the scene", "").clicked() { take_out(cx, work, id, &[d]) }
            });
        });
        pane(ui, bottom, |ui| {
            let picked: Vec<&Row> = rows.iter().filter(|r| self.loads.selected.contains(&r.id())).collect();
            let title = match picked.len() { 0 => "Selected Loads".to_string(), 1 if picked[0].of > 1 => format!("{}, action {}", s(picked[0].m, "name"), picked[0].step + 1), 1 => s(picked[0].m, "name").to_string(), n => format!("{n} rows: a change goes to all of them") };
            controls::pane_title(ui, &title, |_| {});
            if picked.is_empty() { states::empty(ui, Icon::Light, "Select one or more loads", &kit::keys::named("Hold Ctrl or Shift to select several and change them together.")); return }
            kit::scroll(ui, "light values", |ui| controls::padded(ui, |ui| {
                let mut c = mixed_level(ui, &picked).map(|v| ("level".to_string(), v));
                let shared = if picked.iter().all(|r| r.colored()) { cx.ops.read::<Value>("agents", "color_presets", json!({})).value } else { None };
                let props = values(&picked, wide(cx), shared.as_deref().map(|v| list(v, "presets")).unwrap_or(&[]));
                let under = under(&props, picked.len() > 1);
                if let Some(x) = self.grid.show(ui, "values", &props, |k| under.get(k).map_or("", |t| t.as_str())) { c = Some((x.key, x.value)) }
                if let Some((k, v)) = c { change(cx, work, id, &picked, &k, &v) }
                follows(ui, cx, &picked);
            }));
        });
    }

    /// Another scene can have other columns: each gets its own width then, and the list stays sorted by the same one.
    fn other_columns(&mut self, cols: &[Column]) {
        let now: Vec<&str> = cols.iter().map(|c| c.key).collect();
        if self.cols == now { return }
        let was = std::mem::replace(&mut self.cols, now);
        if was.is_empty() { return }
        let old = std::mem::take(&mut self.loads);
        // The name stands under two keys: with its room and without.
        let name = |k: &str| if k == "both" { "name" } else { k }.to_string();
        self.loads.sort = old.sort.and_then(|(n, up)| Some((self.cols.iter().position(|k| name(k) == name(was.get(n).copied().unwrap_or("")))?, up)));
        (self.loads.selected, self.loads.cursor, self.loads.filter, self.loads.rows) = (old.selected, old.cursor, old.filter, old.rows);
    }
    /// The rows a cell stands for: every selected one when its own is among them.
    fn meant<'a, 'b>(&self, rows: &'b [Row<'a>], at: i64) -> Vec<&'b Row<'a>> { let many = self.loads.selected.contains(&at); rows.iter().filter(|r| if many { self.loads.selected.contains(&r.id()) } else { r.id() == at }).collect() }
    fn open_cell(&mut self, rows: &[Row], at: i64, key: &'static str, typed: Option<&str>) {
        let Some(r) = rows.iter().find(|r| r.id() == at && r.takes(key)) else { return };
        // Loads of different kinds have no list in common: they take a number, as in the panel.
        let list = if key == "level" && !mixed(&self.meant(rows, at)) { r.choices() } else { None };
        self.cell = Some(Cell::open(at, key, r.plain(key), list, typed));
    }
    /// The end of typing in a cell. True when somebody clicked elsewhere: the keys belong there now.
    fn typed(&mut self, cx: &Cx, work: &mut Work, id: i64, rows: &[Row], cols: &[Column], after: After) -> bool {
        let Some(mut c) = self.cell.take() else { return false };
        let After::Save(go) = after else { return false };
        let picked = self.meant(rows, c.row);
        if let Some(v) = c.value() {
            match changes(id, &picked, wire(c.key), &v, wide(cx)) {
                Err(why) if go == Go::Away => { kit::toast::error(cx.ctx, format!("{why} Nothing was changed.")); return true }
                Err(why) => { c.refuse(why); self.cell = Some(c); return false }
                Ok(b) => work.all(cx, b),
            }
        }
        if go == Go::Away { return true }
        let many = picked.len() > 1;
        let order: Vec<&Row> = self.loads.shown().iter().filter_map(|n| rows.get(*n)).collect();
        let Some(place) = order.iter().position(|r| r.id() == c.row) else { return false };
        let can = |r: &Row| cols.iter().map(|k| k.key).filter(|k| r.takes(k)).collect::<Vec<_>>();
        let next = match go {
            Go::Down if many => None,
            Go::Down => order.iter().enumerate().skip(place + 1).find(|(_, r)| r.takes(c.key)).map(|(n, _)| (n, c.key)),
            _ => {
                let (here, back) = (can(order[place]), go == Go::Back);
                let k = here.iter().position(|k| *k == c.key).unwrap_or(0);
                let beside = if back { k.checked_sub(1) } else { Some(k + 1) }.and_then(|k| here.get(k)).map(|k| (place, *k));
                let other = || if back { (0..place).rev().find_map(|n| can(order[n]).last().map(|k| (n, *k))) } else { (place + 1..order.len()).find_map(|n| can(order[n]).first().map(|k| (n, *k))) };
                beside.or_else(|| if many { None } else { other() })
            }
        };
        let Some((n, key)) = next else { return false };
        let to = order[n].id();
        if to != c.row { self.loads.select(to); self.loads.rows.reveal(n); self.grid.reset() }
        self.open_cell(rows, to, key, None);
        false
    }

    fn settings(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, scene: &Value, all: &Arc<Value>, id: i64) {
        let off = b(scene, "off_toggle");
        let toggle = scene["toggle_id"].as_i64();
        let mut others: Vec<(String, String)> = vec![("".into(), "None".into())];
        if off || !os3(cx) { others.push(("off".into(), "Default Off Toggle".into())) }
        // No toggle scene yet: let them make one right here, the same lights all off, instead of only pointing at a scene that already exists.
        if toggle.is_none() { others.push(("new".into(), "Create toggle scene (same lights, all off)".into())) }
        others.extend(list(all, "scenes").iter().filter(|x| i(x, "scene_id") != id).map(|x| (i(x, "scene_id").to_string(), s(x, "name").to_string())));
        let hold = Kind::Number { min: Some(0.0), max: Some(3600.0), whole: false };
        let any = i(scene, "track_mode") == 1;
        let mut props = vec![
            helped(Prop::new("hold_rate_up", "Up", secs(i(scene, "hold_rate_up")), hold.clone()).group("Hold Rates (sec)"), "From 0 to 100 % while a button is held"),
            helped(Prop::new("hold_rate_down", "Down", secs(i(scene, "hold_rate_down")), hold).group("Hold Rates (sec)"), "From 100 to 0 % while a button is held"),
            Prop::new("track_mode", "Tracking", i(scene, "track_mode").to_string(), Kind::Choice(vec![("0".into(), "All Loads".into()), ("1".into(), "Any Load".into())])).group("Scene"),
            Prop::new("second", "Toggle Scene", if off { "off".into() } else { toggle.map(|t| t.to_string()).unwrap_or_default() }, Kind::Choice(others)).group("Scene"),
        ];
        if !scene["lock_loads"].is_null() { props.push(helped(Prop::new("lock_loads", "Lock Loads", b(scene, "lock_loads").to_string(), Kind::Bool).group("Scene"), "In the app and on the screens. A scene with a toggle scene is always locked")) }
        // Composer's "Run as Navigator": the scene shows for the people who live here.
        if !scene["user_defined"].is_null() { props.push(helped(Prop::new("user_defined", "Run as Navigator", b(scene, "user_defined").to_string(), Kind::Bool).group("Scene"), "The people who live here can see this scene and run it from their app and touch screens")) }
        for (button, t) in [("top", "Top"), ("bottom", "Bottom"), ("toggle", "Toggle")] {
            for (state, t2) in [("active", "Active"), ("inactive", "Inactive")] { props.push(Prop::new(format!("{button}.{state}"), format!("{t}, {t2}"), format!("#{}", s(&scene["colors"][button], state)), Kind::Color).group("Keypad Button Colors")) }
        }
        kit::scroll(ui, "scene settings", |ui| controls::padded(ui, |ui| {
            if let Some(c) = self.form.show(ui, "scene form", &props, |k| match k { "track_mode" if any => "Active when any of its loads matches", "track_mode" => "Active when all its loads match", "second" => says("Toggle Scene"), "lock_loads" => says("Lock Loads"), "user_defined" => "The people who live here can see this scene and run it in their app", _ => "" }) {
                let old = props.iter().find(|p| p.key == c.key).map(|p| p.value.clone()).unwrap_or_default();
                if c.key == "second" {
                    if c.value == "new" { return work.go(cx, custom(id)); }
                    let to = if c.value == "off" { json!("off") } else { json!(c.value.parse::<i64>().ok()) };
                    return work.go(cx, Plan::new("scene_toggle_set", json!({ "scene_id": id, "to": to }), "Scene saved"));
                }
                if c.key == "lock_loads" {
                    let lock = c.value == "true";
                    let p = Plan::new("scene_lock_loads", json!({ "scene_id": id, "lock": lock }), if lock { "Loads locked" } else { "Loads unlocked" });
                    return match toggle.filter(|_| !lock) { Some(t) => work.really("Unlock the loads?", format!("The controller takes the toggle scene away: a second press does not run {} any more.", scene_name(all, t)), "Unlock", p), None => work.go(cx, p) };
                }
                if c.key == "user_defined" {
                    let on = c.value == "true";
                    let plan = |v: bool| json!({ "scene_id": id, "field": "user_defined", "value": v });
                    return work.go(cx, Plan::new("scene_set", plan(on), if on { "Scene shows in the app" } else { "Scene hidden from the app" }).back(plan(!on)));
                }
                let args = |v: &str| match c.key.split_once('.') {
                    Some((button, state)) => json!({ "scene_id": id, "field": "color", "button": button, "state": state, "value": v.trim_start_matches('#') }),
                    None if c.key.starts_with("hold") => json!({ "scene_id": id, "field": c.key, "value": ms(v) }),
                    None => json!({ "scene_id": id, "field": c.key, "value": v.parse::<i64>().ok() }),
                };
                work.go(cx, Plan::new("scene_set", args(&c.value), "Scene saved").back(args(&old)));
            }
            if let Some(t) = toggle.and_then(|t| list(all, "scenes").iter().find(|x| i(x, "scene_id") == t)) {
                // A toggle scene does not get the lights that come later.
                let left: Vec<&str> = list(scene, "members").iter().filter(|m| !list(t, "member_ids").contains(&m["device_id"])).map(|m| s(m, "name")).collect();
                if !left.is_empty() {
                    states::note(ui, Icon::Info, &format!("Not in {}: {}. A second press leaves {} as it is.", s(t, "name"), left.join(", "), if left.len() == 1 { "this load" } else { "each of these loads" }));
                    let ids: Vec<(i64, String)> = list(scene, "members").iter().filter(|m| !list(t, "member_ids").contains(&m["device_id"])).map(|m| (i(m, "device_id"), s(m, "name").to_string())).collect();
                    if controls::button_with(ui, Icon::Add, &format!("Add {} to {}", if ids.len() == 1 { "it" } else { "them" }, s(t, "name")), controls::Tone::Normal, !work.any(), "Something is being saved").clicked() { work.all(cx, added(i(t, "scene_id"), &ids, None, None, |_| "dimmer")) }
                }
            }
            ui.add_space(8.0);
            let none = toggle.is_none();
            ui.horizontal(|ui| {
                if controls::button_with(ui, Icon::Add, "Create Custom", controls::Tone::Normal, none && !list(scene, "members").is_empty(), if none { "Add a load first" } else { "The scene has a toggle scene. Choose None above first" }).on_hover_text("Change it as you like afterwards").clicked() { work.go(cx, custom(id)) }
                small(ui, says("Create Custom"));
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if controls::button_with(ui, Icon::Color, "Apply To...", controls::Tone::Normal, list(all, "scenes").len() > 1, "There is no other scene").on_hover_text("The same button colors in other scenes").clicked() { self.same = Some(Table::default()) }
                if controls::button(ui, Icon::Sync, "Sync This Scene").on_hover_text("Writes the scene into its lights and keypads again").clicked() { sync(work, Some(id)) }
            });
        }));
    }

    fn add_dialog(&mut self, cx: &mut Cx, work: &mut Work) {
        let (Some(mut a), Some(id)) = (self.add.take(), self.list.one()) else { return };
        // The names are there at once; what each load is takes a moment longer.
        let lights = cx.ops.read::<Value>("agents", "scene_lights", json!({})).value;
        let types = cx.ops.read::<Value>("agents", "scene_lights", json!({ "types": true })).value;
        let kind = |d: i64| types.iter().flat_map(|t| list(t, "lights")).find(|l| i(l, "id") == d).map(|l| s(l, "load"));
        let scene = cx.ops.read::<Value>("agents", "scene", json!({ "scene_id": id })).value;
        let inside: Vec<i64> = scene.iter().flat_map(|x| list(x, "members")).map(|m| i(m, "device_id")).collect();
        let free: Vec<&Value> = lights.iter().flat_map(|l| list(l, "lights")).filter(|l| !inside.contains(&i(l, "id"))).collect();
        let toggle: Option<(i64, String)> = scene.as_ref().and_then(|x| x["toggle_id"].as_i64()).and_then(|t| { let all = cx.ops.read::<Value>("agents", "scenes", json!({})).value?; let n = list(&all, "scenes").iter().find(|x| i(x, "scene_id") == t).map(|x| s(x, "name").to_string())?; Some((t, n)) });
        let (level, rate) = (number(&a.level, 100.0), number(&a.rate, 86_400.0));
        let bad = if level.is_err() { "Level needs a number up to 100" } else if rate.is_err() { "Brightness Rate needs seconds, like 2 or 0.75" } else if types.is_none() && !(a.level.trim().is_empty() && a.rate.trim().is_empty()) { "Reading what each load is..." } else { "" };
        let n = a.table.selected.len();
        let why = if !bad.is_empty() { bad } else if n == 0 { "Select a load first" } else { "" };
        let (mut add, mut twice, mut close, mut only, mut one) = (false, false, false, None, false);
        let title = format!("Add Loads{}", scene.as_ref().map(|x| format!(" to {}", s(x, "name"))).unwrap_or_default());
        let open = parts::window(cx.ctx, &title, 540.0, |ui| {
            // Ctrl+A means the loads in the list, also from the find box: that is what this window is for.
            let all = ui.input_mut(|k| k.consume_key(egui::Modifiers::COMMAND, egui::Key::A));
            controls::start_here(controls::search(ui, &mut a.table.filter, "Find a load or a room", 0.0));
            ui.add_space(4.0);
            ui.allocate_ui(egui::vec2(ui.available_width(), 300.0), |ui| {
                ui.set_min_height(300.0);
                twice = a.table.view(PICK, free.len(), |r| i(free[r], "id")).icon(|r| (load(free[r]), None))
                    .text(|r, c| if c == 2 { match kind(i(free[r], "id")) { Some("switch") => "Switch", Some("fan") => "Fan", Some("dimmer") => "Dimmer", _ => "" }.into() } else { s(free[r], PICK[c].key).into() }).empty("Every load is in the scene already.").show(ui).activated.is_some();
            });
            let shown: Vec<i64> = a.table.shown().iter().filter_map(|r| free.get(*r)).map(|l| i(l, "id")).collect();
            ui.horizontal(|ui| {
                if controls::link(ui, &format!("Select all {}", shown.len())).clicked() || all { a.table.selected = shown.iter().copied().collect() }
                small(ui, &kit::keys::named("Shift or Ctrl selects several, Ctrl+A all. Enter adds them."));
            });
            if let [x] = shown[..] { only = Some(x) }
            ui.add_space(6.0);
            for (t, text, unit) in [("Level", &mut a.level, "%"), ("Brightness Rate", &mut a.rate, "s")] {
                controls::row(ui, t, |ui| { controls::named(controls::field(ui, text, "", 70.0), t); controls::hint(ui, unit); small(ui, "Empty: as the light has it") });
            }
            if let Some((_, name)) = &toggle { let mut on = !a.alone; if controls::switch(ui, &mut on, &format!("Also add them to its toggle scene {name}")).on_hover_text("Without this, a second press leaves these loads as they are").changed() { a.alone = !on } }
        }, |ui, enter| {
            add = controls::button_with(ui, Icon::Add, &if n == 0 { "Add".into() } else { format!("Add {}", count(n, "load", "loads")) }, controls::Tone::Primary, why.is_empty(), why).clicked() || enter && why.is_empty();
            close = controls::button(ui, Icon::Close, "Cancel").clicked();
            one = enter && n == 0 && bad.is_empty();
            parts::why(ui, why);
        });
        // Enter with nothing selected takes the only one that is left in the list.
        if one && let Some(x) = only { a.table.selected = [x].into(); add = true }
        if (add || twice && bad.is_empty()) && !a.table.selected.is_empty() {
            let ids: Vec<(i64, String)> = free.iter().filter(|l| a.table.selected.contains(&i(l, "id"))).map(|l| (i(l, "id"), s(l, "name").to_string())).collect();
            let mut b = added(id, &ids, level.ok().flatten(), rate.ok().flatten(), |d| match kind(d) { Some("fan") => "fan", Some("switch") => "switch", _ => "dimmer" });
            if let Some((t, name)) = toggle.filter(|_| !a.alone) { b.parts.push_back(also(t, &name, &ids)) }
            work.all(cx, b);
        } else if open && !close { self.add = Some(a) }
    }
    fn graphs_window(&mut self, cx: &mut Cx) {
        if !self.graphs { return }
        let Some(scene) = self.list.one().and_then(|id| cx.ops.read::<Value>("agents", "scene", json!({ "scene_id": id })).value) else { self.graphs = false; return };
        self.graphs = crate::chart::window(cx.ctx, &scene, &mut self.chart);
    }
    /// Deactivate on a scene that has no toggle: the controller would do nothing at all.
    fn off_dialog(&mut self, cx: &mut Cx, work: &mut Work) {
        let Some(id) = self.off.filter(|id| self.list.one() == Some(*id)) else { self.off = None; return };
        let (old, mut off, mut own, mut no) = (os3(cx), false, false, false);
        let open = parts::window(cx.ctx, "This scene has no Toggle Scene", 470.0, |ui| { ui.label("Deactivate and a second press do nothing until you choose one."); ui.add_space(4.0); small(ui, &format!("Create Custom: {}", lower(says("Create Custom")))) }, |ui, enter| {
            if !old { off = controls::button_with(ui, Icon::None, "Use Default Off Toggle", controls::Tone::Primary, true, "").on_hover_text("Turns the real lights of this scene off now").clicked() || enter }
            own = controls::button_with(ui, Icon::None, "Create Custom", if old { controls::Tone::Primary } else { controls::Tone::Normal }, true, "").on_hover_text(says("Create Custom")).clicked() || old && enter;
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        if off {
            // The second one goes only when the first one worked.
            work.go(cx, Plan::new("scene_toggle_set", json!({ "scene_id": id, "to": "off" }), "Default Off Toggle is set").and_then(Plan::new("scene_run", json!({ "scene_id": id, "action": "deactivate" }), "Deactivate sent")));
            if let Some(scene) = cx.ops.read::<Value>("agents", "scene", json!({ "scene_id": id })).value { self.watch(cx, &scene, id, Some(false)) }
        }
        if own { work.go(cx, custom(id)) }
        if off || own || no || !open { self.off = None }
    }
    fn same_dialog(&mut self, cx: &mut Cx, work: &mut Work, all: &Value) {
        let (Some(mut t), Some(id)) = (self.same.take(), self.list.one()) else { return };
        let Some(scene) = cx.ops.read::<Value>("agents", "scene", json!({ "scene_id": id })).value else { return };
        let others: Vec<&Value> = list(all, "scenes").iter().filter(|x| i(x, "scene_id") != id).collect();
        let (n, mut yes, mut close) = (t.selected.len(), false, false);
        let open = crate::parts::window(cx.ctx, &format!("Apply the button colors of {} to", s(&scene, "name")), 460.0, |ui| {
            // Ctrl+A means the scenes in the list, also from the find box, as in Add Loads.
            let every = ui.input_mut(|k| k.consume_key(egui::Modifiers::COMMAND, egui::Key::A));
            controls::toolbar(ui, |ui| {
                controls::start_here(controls::search(ui, &mut t.filter, "Find a scene", 0.0));
            });
            ui.allocate_ui(egui::vec2(ui.available_width(), 300.0), |ui| {
                ui.set_min_height(300.0);
                t.view(&LIST[..1], others.len(), |r| i(others[r], "scene_id")).icon(|_| (Icon::Scene, None)).text(|r, _| s(others[r], "name").into()).show(ui);
            });
            if every { t.selected = t.shown().iter().filter_map(|r| others.get(*r)).map(|x| i(x, "scene_id")).collect() }
            controls::hint(ui, &kit::keys::named("Shift or Ctrl selects several, Ctrl+A all. Enter applies."));
        }, |ui, enter| {
            yes = controls::button_with(ui, Icon::Check, &if n == 0 { "Apply".into() } else { format!("Apply to {}", count(n, "scene", "scenes")) }, controls::Tone::Primary, n > 0, "Select a scene first").clicked() || enter && n > 0;
            close = controls::button(ui, Icon::Close, "Cancel").clicked();
        });
        if yes {
            let ids: Vec<i64> = others.iter().map(|x| i(x, "scene_id")).filter(|x| t.selected.contains(x)).collect();
            work.go(cx, Plan::new("scene_colors_put", json!({ "scene_ids": ids, "colors": scene["colors"] }), format!("Button colors applied to {}", count(n, "scene", "scenes"))));
        } else if open && !close { self.same = Some(t) }
    }
}

/// The rooms whose screens show the scene, each with a switch. A room that does not answer the controller gets
/// no switch: the op says why, and what to do about it, in `silent`.
fn rooms(ui: &mut Ui, cx: &mut Cx, work: &mut Work, id: i64) {
    let Some(all) = cx.ops.read::<Value>("agents", "scene_rooms", json!({ "scene_id": id })).show(ui, cx.ops, "Reading the rooms...") else { return };
    let rooms = list(&all, "rooms");
    if rooms.is_empty() { states::empty(ui, Icon::Room, "No rooms yet", "Add a room in System Design first."); return }
    // An older answer has no "answers": every room in it answered.
    let answers = |r: &Value| r["answers"].as_bool().unwrap_or(true);
    let (on, can, busy) = (rooms.iter().filter(|r| b(r, "shown")).count(), rooms.iter().filter(|r| answers(r)).count(), work.busy("scene_rooms_set"));
    let set = |cx: &Cx, work: &mut Work, rooms: Vec<i64>, show: bool, ok: String| work.go(cx, Plan::new("scene_rooms_set", json!({ "scene_id": id, "rooms": rooms, "shown": show }), ok));
    controls::toolbar(ui, |ui| {
        let those = |show: bool| rooms.iter().filter(|r| answers(r) && b(r, "shown") != show).map(|r| i(r, "id")).collect::<Vec<_>>();
        let none = if can == 0 { "No room answers" } else if busy { "Saving" } else { "" };
        if controls::button_with(ui, Icon::Eye, "Show in all", controls::Tone::Quiet, none.is_empty() && on < can, if none.is_empty() { "All of them show it" } else { none }).clicked() { set(cx, work, those(true), true, "Shown in all rooms".into()) }
        if controls::button_with(ui, Icon::Hidden, "Hide in all", controls::Tone::Quiet, none.is_empty() && on > 0, if none.is_empty() { "None of them shows it" } else { none }).clicked() { set(cx, work, those(false), false, "Hidden in all rooms".into()) }
        controls::hint(ui, &shown_in(on, can, rooms.len()));
        if busy { states::busy(ui) }
    });
    // The floor is said only when there is more than one: two of them can have a "Bath".
    let floors = rooms.iter().any(|r| r["floor"] != rooms[0]["floor"]);
    kit::scroll(ui, "scene rooms", |ui| controls::padded(ui, |ui| {
        if !s(&all, "silent").is_empty() {
            states::note(ui, Icon::Warning, s(&all, "silent"));
            if controls::button(ui, Icon::AreaSystem, "Open System Design").clicked() && let Some(r) = rooms.iter().find(|r| !answers(r)) { cx.publish(Msg::OpenItem { area: "system", id: i(r, "id") }) }
            ui.add_space(8.0);
        }
        if can > 0 { controls::hint(ui, "The screens and the app show the scene in these rooms, below the scenes a room has already. The order is changed at the room, in System Design."); }
        ui.add_space(4.0);
        for r in rooms { ui.horizontal(|ui| {
            let (name, mut show) = (s(r, "name"), b(r, "shown"));
            ui.add_enabled_ui(!busy && answers(r), |ui| if controls::switch_named(ui, &mut show, name, &format!("Shown in {name}")).changed() { set(cx, work, vec![i(r, "id")], show, format!("{} in {name}", if show { "Shown" } else { "Hidden" })) });
            let lights = match i(r, "lights") { 0 => String::new(), n => count(n as usize, "load", "loads") };
            let more: Vec<&str> = [if floors { s(r, "floor") } else { "" }, &lights, if answers(r) { "" } else { "does not answer" }].into_iter().filter(|t| !t.is_empty()).collect();
            if !more.is_empty() { controls::hint(ui, &more.join(", ")); }
        }); }
    }));
}
/// The line over the rooms: how many show the scene, of those that can be asked.
fn shown_in(on: usize, can: usize, all: usize) -> String {
    match all - can {
        0 => format!("Shown in {on} of {}", count(all, "room", "rooms")),
        _ if can == 0 && all == 1 => "The room does not answer".into(),
        _ if can == 0 => format!("None of the {all} rooms answers"),
        1 => format!("Shown in {on} of {}; 1 room does not answer", count(can, "room", "rooms")),
        quiet => format!("Shown in {on} of {}; {quiet} rooms do not answer", count(can, "room", "rooms")),
    }
}
fn scene_name(all: &Value, id: i64) -> &str { list(all, "scenes").iter().find(|x| i(x, "scene_id") == id).map_or("the scene", |x| s(x, "name")) }
fn os3(cx: &Cx) -> bool { s(&cx.ops.status()["director"], "version").starts_with('3') }
fn rename(w: &mut Work, id: i64, name: &str) { w.name("Rename the scene", name, "Rename", "name", Plan::new("scene_rename", json!({ "scene_id": id }), "Renamed to {}")) }
fn copy(w: &mut Work, all: &Value, id: i64, name: &str) {
    let free = parts::free_name(name, list(all, "scenes").iter().map(|x| s(x, "name")), 0);
    w.name("Copy the scene", &free, "Copy", "name", Plan::new("scene_duplicate", json!({ "scene_id": id, "name": free }), "Copied to {}").then(Then::ShowScene))
}
fn custom(id: i64) -> Plan { Plan::new("scene_toggle_create", json!({ "scene_id": id }), "Toggle scene made. It is the scene's Toggle Scene now") }
pub fn add_scene(w: &mut Work) { w.name("Add a lighting scene", "", "Add", "name", Plan::new("scene_add", json!({}), "Added {}").then(Then::NewScene)) }
fn lower(t: &str) -> String { let mut c = t.chars(); c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default() }
/// The script of the scene: the first of its events that has one, or "becomes active". A scene has five numbers for its
/// events: 0 active, 1 inactive, 4 invoked.
fn program(cx: &mut Cx, agent: i64, id: i64, name: &str) {
    let uses = cx.ops.read::<Value>("agents", "uses", json!({ "agent": agent, "id": id })).value;
    let own: Vec<i64> = uses.iter().flat_map(|u| list(u, "own_scripts")).map(|o| i(o, "event")).collect();
    let event = [0, 1, 4].into_iter().map(|n| id * 5 + n).find(|e| own.contains(e)).unwrap_or(id * 5);
    cx.publish(Msg::OpenScript { event: EventRef { device: agent, event, variable: None, title: name.into() }, step: None })
}
/// A number that may be left empty: `""` is none, `40`, `40 %` and `0.75 s` are numbers.
fn number(t: &str, most: f64) -> Result<Option<f64>, ()> {
    let t = t.trim().trim_end_matches(['%', 's']).trim();
    if t.is_empty() { return Ok(None) }
    t.parse::<f64>().ok().filter(|n| (0.0..=most).contains(n)).map(Some).ok_or(())
}
/// What a load can take of one level for many: a dimmer the number, a switch off or on, a fan only off, because its
/// numbers are speeds.
fn takes(load: &str, level: i64) -> Option<i64> { match load { "fan" => (level == 0).then_some(0), "switch" => Some(if level > 0 { 100 } else { 0 }), _ => Some(level) } }
/// Loads that come into a scene, with their level and rate: one change, taken back by taking them out.
fn added(id: i64, loads: &[(i64, String)], level: Option<f64>, rate: Option<f64>, kind: impl Fn(i64) -> &'static str) -> Batch {
    let ids: Vec<i64> = loads.iter().map(|l| l.0).collect();
    let words = count(ids.len(), "load", "loads");
    let mut parts = vec![Part { name: String::new(), op: "scene_members_add", args: json!({ "scene_id": id, "device_ids": ids }), back: vec![("scene_member_remove", json!({ "scene_id": id, "device_ids": ids }))] }];
    let mut fans = 0;
    for (d, name) in loads {
        let mut set = json!({});
        if let Some(l) = level { match takes(kind(*d), l.round() as i64) { Some(l) => set["level"] = l.into(), None => fans += 1 } }
        if let Some(r) = rate && kind(*d) == "dimmer" { set["level_rate"] = ((r * 1000.0).round() as i64).into() }
        if set.as_object().is_some_and(|s| !s.is_empty()) { parts.push(Part { name: name.clone(), op: "scene_apply", args: json!({ "scene_id": id, "device_ids": [d], "element": 0, "set": set }), back: vec![] }) }
    }
    let mut b = Batch::new(parts, format!("Added {words}")).chain_first();
    b.also = left_out(fans);
    b
}
/// The same loads in the toggle scene, so that a second press moves them too.
fn also(toggle: i64, name: &str, loads: &[(i64, String)]) -> Part {
    let ids: Vec<i64> = loads.iter().map(|l| l.0).collect();
    Part { name: name.into(), op: "scene_members_add", args: json!({ "scene_id": toggle, "device_ids": ids }), back: vec![("scene_member_remove", json!({ "scene_id": toggle, "device_ids": ids }))] }
}
fn left_out(fans: usize) -> String { if fans == 0 { String::new() } else { format!("{} left as it is: a fan only follows 0", if fans == 1 { "1 fan was".to_string() } else { format!("{fans} fans were") }) } }
fn load(l: &Value) -> Icon { if s(l, "kind") == "fan" { Icon::Fan } else { Icon::Light } }
fn delete(w: &mut Work, agent: i64, id: i64, name: &str) { w.gone(format!("Delete {name}?"), format!("The scene goes, with the values of its loads, its buttons and the script lines about it. {}", parts::BACK), "Delete", Of::Thing(agent, id), Plan::new("scene_delete", json!({ "scene_id": id }), format!("Deleted {name}")).then(Then::Gone)) }
fn sync(w: &mut Work, id: Option<i64>) { w.really(if id.is_some() { "Sync This Scene?" } else { "Sync All Scenes?" }, if id.is_some() { "Its values are written into the lights and keypads again. This can take a while and the controller does not report when it is done." } else { "The values of all scenes are written into the lights and keypads again. This can take a while and the controller does not report when it is done." }, "Sync", Plan::new("scene_sync", id.map(|i| json!({ "scene_id": i })).unwrap_or(json!({})), "Sent")) }
/// One more action for each load, as one change.
fn add_action(cx: &Cx, w: &mut Work, id: i64, rows: &[Row], devices: &[i64]) {
    let name = |d: i64| rows.iter().find(|r| r.device() == d).map_or("", |r| s(r.m, "name")).to_string();
    let parts = devices.iter().map(|d| Part { name: name(*d), op: "scene_element_add", args: json!({ "scene_id": id, "device_id": d }), back: vec![] }).collect();
    w.all(cx, Batch::new(parts, if devices.len() == 1 { "Action added".into() } else { format!("Action added to {} loads", devices.len()) }).then(Then::Action))
}
/// No question: Ctrl+Z brings them back with their values.
fn take_out(cx: &Cx, w: &mut Work, id: i64, devices: &[i64]) { w.go(cx, Plan::new("scene_member_remove", json!({ "scene_id": id, "device_ids": devices }), format!("{} removed from the scene", count(devices.len(), "load", "loads")))) }
/// The calls that put the values back that taking the current ones replaced.
fn restore(id: i64, rows: &[Row], what: &str) -> Vec<(&'static str, Value)> {
    rows.iter().map(|r| ("scene_apply", json!({ "scene_id": id, "device_ids": [r.device()], "element": r.step, "set": old(r, &json!({ (if what == "levels" { "level" } else { "color" }): null })) }))).collect()
}
/// What puts back the values that `set` changes. A preset of the light goes back as that preset.
fn old(r: &Row, set: &Value) -> Value {
    let own = |k: &str| i(r.e, k) == 0;
    set.as_object().into_iter().flatten().map(|(k, _)| match k.as_str() {
        "level" | "level_preset_id" if own("level_preset_id") => ("level".to_string(), r.e["level"].clone()),
        "level" | "level_preset_id" => ("level_preset_id".into(), r.e["level_preset_id"].clone()),
        "color" | "color_preset" if own("color_preset_id") => ("color".into(), json!({ "x": r.e["color_x"], "y": r.e["color_y"] })),
        "color" | "color_preset" => ("color_preset".into(), json!({ "id": r.e["color_preset_id"], "origin": r.e["color_preset_origin"] })),
        _ => (k.clone(), r.e.get(k).or(r.m.get(k)).cloned().unwrap_or_default()),
    }).collect::<serde_json::Map<_, _>>().into()
}
/// The preset of the light that a step follows: its name, empty for a value of the scene itself.
fn preset<'a>(r: &Row<'a>, what: &str) -> &'a str {
    let id = i(r.e, &format!("{what}_preset_id"));
    if id == 0 { return "" }
    if what == "color" && i(r.e, "color_preset_origin") == 2 { return "Color agent" }
    list(r.m, &format!("{what}_presets")).iter().find(|p| i(p, "id") == id).map(|p| s(p, "name")).unwrap_or("Preset")
}
/// Where a value can come from: the scene itself, or a preset that every selected light has.
fn sources(picked: &[&Row], what: &str, shared: &[Value]) -> Vec<(String, String)> {
    let key = format!("{what}_presets");
    let has = |r: &Row, p: &Value| list(r.m, &key).iter().any(|q| q["id"] == p["id"] && q["name"] == p["name"]);
    let mut o = vec![("0".to_string(), "None".to_string())];
    o.extend(list(picked[0].m, &key).iter().filter(|p| picked.iter().all(|r| has(r, p))).map(|p| (i(p, "id").to_string(), s(p, "name").to_string())));
    // One of the Color agent only when every one of them can show it.
    let shows = |r: &Row, p: &Value| match p["kelvin"].as_i64() { Some(k) => b(r.m, "colors") || r.m["whites"][0].as_i64().zip(r.m["whites"][1].as_i64()).is_some_and(|(a, z)| (a..=z).contains(&k)), None => b(r.m, "colors") };
    o.extend(shared.iter().filter(|p| picked.iter().all(|r| shows(r, p))).map(|p| (format!("{AGENT}{}", i(p, "id")), format!("{}{} (Color agent)", s(p, "name"), if b(p, "cut") { "..." } else { "" }))));
    let now = source(picked[0], what);
    if !o.iter().any(|x| x.0 == now) { o.push((now, preset(picked[0], what).to_string())) }
    o
}
/// Before the number of a preset of the Color agent.
const AGENT: &str = "agent:";
/// `0`, the number of a preset, or `agent:5` for one of the color agent.
fn source(r: &Row, what: &str) -> String { if what == "color" && i(r.e, "color_preset_id") != 0 && i(r.e, "color_preset_origin") == 2 { format!("{AGENT}{}", i(r.e, "color_preset_id")) } else { i(r.e, &format!("{what}_preset_id")).to_string() } }

fn cell<'a>(r: &Row<'a>, key: &str) -> Cow<'a, str> {
    let (m, e) = (r.m, r.e);
    let on = |k: &str, t: String| if b(e, k) { t.into() } else { Cow::from("-") };
    match key {
        "name" => s(m, "name").into(), "room" => s(m, "room").into(), "both" => format!("{}, {}", s(m, "name"), s(m, "room")).into(),
        "step" => if r.of > 1 { format!("{} of {}", r.step + 1, r.of).into() } else { "".into() },
        "delay" => format!("{} s", secs(i(e, "delay"))).into(),
        "level" => on("level_enabled", r.level()), "rate" => if r.dims() { on("level_enabled", format!("{} s", secs(i(e, "level_rate")))) } else { "-".into() },
        "preset" => match preset(r, "level") { "" => "-".into(), p => p.into() },
        "color" => on("color_enabled", String::new()),
        "track" => match i(m, "track_level_tracking") { 3 => format!("On at {} %", i(m, "track_level")).into(), n => LEVEL.iter().find(|l| l.0 == n.to_string()).map_or("", |l| l.1).into() },
        _ if r.load() == "fan" => "-".into(),
        _ => if b(m, "ignore_ramp") { "Leave out".into() } else { "Include".into() },
    }
}
/// Where each row stands when the list is sorted by a column: the lights in the order of that column (by their first
/// action), each with its actions below it in their own order, whichever way the column is sorted.
fn places(rows: &[Row], key: &str, up: bool) -> Vec<i64> {
    let mut lights: Vec<(i64, Cow<str>)> = rows.iter().filter(|r| r.step == 0).map(|r| (r.device(), cell(r, key))).collect();
    lights.sort_by(|a, b| kit::table::natural(&a.1, &b.1));
    rows.iter().map(|r| lights.iter().position(|l| l.0 == r.device()).unwrap_or(0) as i64 * 100 + if up { r.step } else { 99 - r.step }).collect()
}
fn wide(cx: &Cx) -> bool { color::wide(s(&cx.ops.status()["director"], "version")) }
fn swatch(ui: &mut Ui, r: &Row, wide: bool) {
    let (e, preset) = (r.e, preset(r, "color"));
    let hex = color::hex(e["color_x"].as_f64().unwrap_or(0.0), e["color_y"].as_f64().unwrap_or(0.0), wide);
    let (r, _) = ui.allocate_exact_size(egui::vec2(26.0, 14.0), egui::Sense::hover());
    ui.painter().rect(r, 4.0, kit::theme::parse_hex(&hex).unwrap_or_default(), egui::Stroke::new(1.0, kit::colors().line), egui::StrokeKind::Inside);
    if !preset.is_empty() { controls::hint(ui, preset); } else if i(e, "color_mode") == 1 && i(e, "color_temperature") > 0 { controls::hint(ui, &format!("{} K", i(e, "color_temperature"))); }
}
const FOLLOWS: &str = "A preset is set at the light in System Design, or in the Color agent. Change it there and the scene follows";
/// The way to where the preset of the selected light is changed.
fn follows(ui: &mut Ui, cx: &mut Cx, picked: &[&Row]) {
    let [r] = picked else { return };
    let (level, color) = (i(r.e, "level_preset_id") != 0, i(r.e, "color_preset_id") != 0);
    let agent = color && i(r.e, "color_preset_origin") == 2;
    if (level || color && !agent) && controls::link(ui, &format!("Change the presets of {}", s(r.m, "name"))).clicked() { cx.publish(Msg::OpenItem { area: "system", id: r.device() }) }
    if agent && controls::link(ui, "Change the presets of the Color agent").clicked() && let Some(id) = parts::agent(cx, "agent_color") { cx.publish(Msg::OpenItem { area: "agents", id }) }
}
/// Loads that have no level in common: a dimmer takes percent, a switch is on or off, a fan has speeds.
fn mixed(picked: &[&Row]) -> bool { let sort = |r: &Row| match r.load() { "fan" => 0, "switch" => 1, _ => 2 }; picked.iter().any(|r| sort(r) != sort(picked[0])) }
/// One Level for loads of different kinds: a number, and Off beside it.
fn mixed_level(ui: &mut Ui, picked: &[&Row]) -> Option<String> {
    if !mixed(picked) { return None }
    let mut out = None;
    let now: Vec<i64> = picked.iter().map(|r| i(r.e, "level")).collect();
    let now = if now.iter().all(|n| *n == now[0]) { now[0].to_string() } else { String::new() };
    parts::line(ui, "Level", |ui| {
        if let Some(t) = controls::typed(ui, "Level", &now, "They differ", 100.0) { out = Some(t.trim().trim_end_matches('%').trim().to_string()) }
        controls::hint(ui, "%");
        if controls::button(ui, Icon::None, "Off").clicked() { out = Some("0".into()) }
    });
    let fans = picked.iter().any(|r| r.load() == "fan");
    parts::below(ui, match (fans, picked.iter().any(|r| r.load() == "switch")) { (false, _) => "Dimmers take the number. Switches go off at 0, on at anything else.", (true, true) => "Dimmers take the number. Switches go off at 0, on at anything else. Fans only follow 0. Select a fan alone to set its speed.", _ => "Fans only follow 0. Select a fan alone to set its speed." });
    out
}
/// The values of the selected rows. A value they do not share is empty.
/// `shared`: the presets of the Color agent.
fn values(picked: &[&Row], wide: bool, shared: &[Value]) -> Vec<Prop> {
    let same = |f: &dyn Fn(&Row) -> String| { let v = f(picked[0]); if picked.iter().all(|r| f(r) == v) { v } else { String::new() } };
    let time = Kind::Number { min: Some(0.0), max: Some(86400.0), whole: false };
    let every = |f: &dyn Fn(&Row) -> bool| picked.iter().all(|r| f(r));
    let (fan, switch) = (every(&|r| r.load() == "fan"), every(&|r| r.load() == "switch"));
    let (light, tint, track) = ("", "Color", "Tracking");
    // What a preset of the light decides is not for the scene to say.
    let own = |what: &str| picked.iter().any(|r| i(r.e, &format!("{what}_preset_id")) == 0);
    let mut v = Vec::new();
    // Only a light with color can do without a level.
    let (colored, leveled) = (every(&|r| r.colored()), every(&|r| b(r.e, "level_enabled")));
    // The level always stands first, with its real number, also while a preset decides it.
    let level = |k: Kind| Prop::new("level", "Level", same(&|r| if switch { i(r.e, "level").signum() * 100 } else { i(r.e, "level") }.to_string()), k).group(light);
    if fan { v.push(level(Kind::Choice(options(SPEED)))) }
    else if switch { v.push(level(Kind::Choice(options(ON)))) }
    else if !mixed(picked) { v.push(level(Kind::Number { min: Some(0.0), max: Some(100.0), whole: true }).unit("%").says("Or select loads in the list and type a number")) }
    if every(&|r| r.dims() && !list(r.m, "level_presets").is_empty()) { v.push(helped(Prop::new("level_preset_id", "Brightness Preset", same(&|r| source(r, "level")), Kind::Choice(sources(picked, "level", &[]))).group(light), FOLLOWS)) }
    // Only what dims has a rate: a switch among them does not make it differ.
    let mut rates: Vec<String> = picked.iter().filter(|r| r.dims()).map(|r| secs(i(r.e, "level_rate"))).collect();
    rates.dedup();
    if let Some(rate) = rates.pop().map(|r| if rates.is_empty() { r } else { String::new() }) { v.push(Prop::new("level_rate", "Brightness Rate", rate, time.clone()).unit("s").group(light)) }
    if every(&|r| !b(r.m, "one_action")) { v.push(Prop::new("delay", "Delay", same(&|r| secs(i(r.e, "delay"))), time.clone()).unit("s").group(light)) }
    if colored || !leveled { v.push(helped(Prop::new("level_enabled", "Brightness Enabled", same(&|r| b(r.e, "level_enabled").to_string()), Kind::Bool).group(light), "Off: the scene leaves the level of this load alone")) }
    if colored {
        v.push(helped(Prop::new("color_enabled", "Color Enabled", same(&|r| b(r.e, "color_enabled").to_string()), Kind::Bool).group(tint), "Off: the scene leaves the color of this load alone"));
        if picked.iter().any(|r| b(r.e, "color_enabled")) {
            v.push(helped(Prop::new("color_preset", "Color Preset", same(&|r| source(r, "color")), Kind::Choice(sources(picked, "color", shared))).group(tint), FOLLOWS));
            if own("color") {
                if every(&|r| b(r.m, "colors")) { v.push(Prop::new("color", "Color", same(&|r| color::hex(r.e["color_x"].as_f64().unwrap_or(0.0), r.e["color_y"].as_f64().unwrap_or(0.0), wide)), Kind::Color).group(tint)) }
                if let Some((from, to)) = whites(picked) { v.push(Prop::new("kelvin", "Color Temperature", same(&|r| if i(r.e, "color_mode") == 1 { i(r.e, "color_temperature").to_string() } else { String::new() }), Kind::Number { min: Some(from as f64), max: Some(to as f64), whole: true }).unit("K").group(tint)) }
            }
            // The other lights change their color at once, or together with the brightness.
            if every(&|r| match i(r.m, "color_fade") { 0 => false, 1 => !b(r.e, "level_enabled"), _ => true }) { v.push(Prop::new("color_rate", "Color Rate", same(&|r| secs(i(r.e, "color_rate"))), time).unit("s").group(tint)) }
        }
    }
    let at_one = |k: &str, n: i64| picked.iter().any(|r| i(r.m, k) == n);
    v.push(Prop::new("track_level_tracking", "Brightness Tracking", same(&|r| i(r.m, "track_level_tracking").to_string()), Kind::Choice(options(LEVEL).into_iter().filter(|o| o.0 != "3" || every(&|r| r.dims()) || at_one("track_level_tracking", 3)).collect())).group(track));
    if at_one("track_level_tracking", 3) { v.push(Prop::new("track_level", "On at Level", same(&|r| i(r.m, "track_level").to_string()), Kind::Number { min: Some(0.0), max: Some(100.0), whole: true }).unit("%").group(track)) }
    // Which color "Specific Color" means cannot be set, not in Composer either.
    if colored { v.push(Prop::new("track_color_tracking", "Color Tracking", same(&|r| i(r.m, "track_color_tracking").to_string()), Kind::Choice(options(COLOR).into_iter().filter(|o| o.0 != "1" || at_one("track_color_tracking", 1)).collect())).group(track)) }
    if every(&|r| r.load() != "fan" && !b(r.m, "one_action")) { v.push(Prop::new("ignore_ramp", "Leave out of Hold Ramp/Fade", same(&|r| b(r.m, "ignore_ramp").to_string()), Kind::Bool).group(track)) }
    if every(&|r| r.load() != "fan" && b(r.m, "can_flash")) { v.push(helped(Prop::new("flash", "Flash", same(&|r| b(r.m, "flash").to_string()), Kind::Bool).group(track), "On and off, again and again. The load gets two actions for it, in place of those it has")) }
    // Nothing to show (the rows differ, or a color that is not white) is not a mistake.
    for p in &mut v { if p.value.is_empty() && matches!(p.kind, Kind::Number { .. }) { p.kind = Kind::Text; p.help = match (p.key.as_str(), whites(picked)) { ("kelvin", Some((from, to))) => format!("From {from} to {to}"), _ => "The selected loads differ".into() } } }
    v
}
/// The line under each value: what it does, and that the selected loads differ where the field is empty for it.
fn under(props: &[Prop], several: bool) -> std::collections::HashMap<String, String> {
    props.iter().map(|p| {
        let what = says(match p.key.as_str() { "level_preset_id" => "Brightness Preset", "level_rate" => "Brightness Rate", "track_level_tracking" => "Brightness Tracking", "ignore_ramp" => "Leave out of Hold Ramp/Fade", "color_preset" => "Color Preset", _ => "" });
        // An empty color temperature can also be a color that is not white.
        let differ = several && p.value.is_empty() && p.key != "kelvin";
        (p.key.clone(), match (differ, what) { (false, w) => w.to_string(), (true, "") => "They differ".into(), (true, w) => format!("They differ. {w}") })
    }).collect()
}
/// The whites that all of them can show.
fn whites(picked: &[&Row]) -> Option<(i64, i64)> {
    let all: Vec<(i64, i64)> = picked.iter().filter_map(|r| r.m["whites"][0].as_i64().zip(r.m["whites"][1].as_i64())).collect();
    let both = (all.iter().map(|w| w.0).max()?, all.iter().map(|w| w.1).min()?);
    (all.len() == picked.len() && both.0 < both.1).then_some(both)
}
/// The op's fields for one change in the panel.
fn set_of(key: &str, v: &str, wide: bool) -> Value {
    match key {
        "delay" | "level_rate" | "color_rate" => json!({ key: ms(v) }),
        "color" => { let (x, y) = color::xy(v, wide); json!({ "color": { "x": x, "y": y }, "color_mode": 0 }) }
        "kelvin" => { let (x, y) = color::white(v.parse().unwrap_or(3000.0)); json!({ "color": { "x": x, "y": y }, "color_mode": 1 }) }
        "level_enabled" | "color_enabled" | "ignore_ramp" | "flash" => json!({ key: v == "true" }),
        "color_preset" => { let agent = v.strip_prefix(AGENT); json!({ key: { "id": agent.unwrap_or(v).parse::<i64>().unwrap_or(0), "origin": if agent.is_some() { 2 } else { 1 } } }) }
        _ => json!({ key: v.parse::<i64>().unwrap_or(0) }),
    }
}
/// What a field is called, for the name of a step in Undo.
fn field(key: &str) -> &'static str { match key { "level" => "Level", "level_preset_id" => "Brightness Preset", "level_rate" => "Brightness Rate", "delay" => "Delay", "color_rate" => "Color Rate", "color" | "kelvin" => "Color", "color_preset" => "Color Preset", "track_level_tracking" | "track_level" => "Brightness Tracking", "track_color_tracking" => "Color Tracking", "ignore_ramp" => "Hold Ramp/Fade", "flash" => "Flash", "color_enabled" => "Color Enabled", _ => "Brightness Enabled" } }
/// One change in the panel or in the grid, for every selected row: one message, and one step in Undo.
fn change(cx: &Cx, work: &mut Work, id: i64, picked: &[&Row], key: &str, v: &str) {
    match changes(id, picked, key, v, wide(cx)) { Err(why) => kit::toast::error(cx.ctx, why), Ok(b) => work.all(cx, b) }
}
fn changes(id: i64, picked: &[&Row], key: &str, v: &str, wide: bool) -> Result<Batch, String> {
    let (least, most) = match key { "level" | "track_level" => (0, 100), "kelvin" => whites(picked).unwrap_or((1700, 10_000)), "delay" | "level_rate" | "color_rate" => (0, 86_400), _ => (0, i64::MAX) };
    if most < i64::MAX && !v.parse::<f64>().is_ok_and(|n| (least as f64..=most as f64).contains(&n)) { return Err(if least > 0 { format!("That needs a number from {least} to {most}.") } else { format!("That needs a number up to {most}.") }) }
    let mix = mixed(picked);
    let (mut parts, mut fans) = (vec![], 0);
    for r in picked {
        let set = match (key, v) {
            // Away from a preset: each light keeps the value it has, as one of the scene.
            ("level_preset_id", "0") => { if source(r, "level") == "0" { continue } json!({ "level": r.e["level"] }) }
            ("color_preset", "0") => { if source(r, "color") == "0" { continue } json!({ "color": { "x": r.e["color_x"], "y": r.e["color_y"] } }) }
            ("level", _) => {
                let level = v.parse::<f64>().unwrap_or(0.0).round() as i64;
                let Some(level) = (if mix { takes(r.load(), level) } else { Some(level) }) else { fans += 1; continue };
                // A level that is given is meant to be used.
                if b(r.e, "level_enabled") { json!({ "level": level }) } else { json!({ "level": level, "level_enabled": true }) }
            }
            ("level_rate", _) if !r.dims() => continue,
            ("delay", _) if b(r.m, "one_action") => continue,
            _ => set_of(key, v, wide),
        };
        // The answer says how flashing is taken back: it changes the actions too.
        let back = if key == "flash" { vec![] } else { vec![("scene_apply", json!({ "scene_id": id, "device_ids": [r.device()], "element": r.step, "set": old(r, &set) }))] };
        parts.push(Part { name: r.called(picked), op: "scene_apply", args: json!({ "scene_id": id, "device_ids": [r.device()], "element": r.step, "set": set }), back });
    }
    let word = field(key);
    let mut loads: Vec<i64> = picked.iter().map(|r| r.device()).collect();
    loads.dedup();
    let who = if loads.len() == 1 { s(picked[0].m, "name").to_string() } else { count(loads.len(), "load", "loads") };
    let ends = if key == "level" && loads.len() == 1 && picked.len() == 1 { (picked[0].level(), said_level(picked[0].load(), v.parse::<f64>().unwrap_or(0.0).round() as i64)) } else { Default::default() };
    let title = area::said("change", &format!("{word} of {who}"), &ends.0, &ends.1);
    let one = parts.len() == 1 && fans == 0;
    let mut batch = Batch::new(parts, title);
    // One value of one load: the grid shows it.
    if one { batch = batch.quiet() } else { let mut n: Vec<&str> = batch.parts.iter().map(|p| p.name.as_str()).collect(); n.dedup(); batch.ok = if n.is_empty() { String::new() } else { format!("{} saved", count(n.len(), "load", "loads")) } }
    batch.also = left_out(fans);
    Ok(batch)
}

#[cfg(test)]
mod tests {
    /// Sorted by Level, the two actions of the chandelier used to end up with another light between them.
    #[test]
    fn an_empty_field_says_that_the_loads_differ() {
        use super::{Kind, Prop, under};
        let p = |k: &str, v: &str| Prop::new(k, k, v, Kind::Text);
        let u = under(&[p("level_rate", ""), p("delay", ""), p("kelvin", ""), p("track_level", "4")], true);
        assert!(u["level_rate"].starts_with("They differ. ") && u["delay"] == "They differ" && u["kelvin"].is_empty() && u["track_level"].is_empty());
        assert!(!under(&[p("level_rate", "")], false)["level_rate"].contains("differ"));
    }
    #[test]
    fn sorting_keeps_the_actions_of_a_light_together() {
        use super::{places, rows};
        let scene = area::json!({ "members": [
            { "device_id": 30, "name": "Chandelier", "load": "dimmer", "elements": [{ "level": 80, "level_enabled": true }, { "level": 10, "level_enabled": true }] },
            { "device_id": 32, "name": "Island", "load": "dimmer", "elements": [{ "level": 40, "level_enabled": true }] },
            { "device_id": 36, "name": "Sconces", "load": "dimmer", "elements": [{ "level": 100, "level_enabled": true }] } ] });
        let rows = rows(&scene);
        let order = |up: bool| { let p = places(&rows, "level", up); let mut o: Vec<usize> = (0..rows.len()).collect(); o.sort_by_key(|r| if up { p[*r] } else { -p[*r] }); o.iter().map(|r| format!("{} {}", rows[*r].device(), rows[*r].step + 1)).collect::<Vec<_>>() };
        // Up: 40 % (Island), 80 % (Chandelier, with its second action right below), 100 %.
        assert_eq!(order(true), ["32 1", "30 1", "30 2", "36 1"]);
        assert_eq!(order(false), ["36 1", "30 1", "30 2", "32 1"]);
    }
    #[test]
    fn the_rooms_line_counts_only_rooms_that_answer() {
        use super::shown_in;
        assert_eq!(shown_in(2, 13, 13), "Shown in 2 of 13 rooms");
        assert_eq!(shown_in(1, 1, 14), "Shown in 1 of 1 room; 13 rooms do not answer");
        assert_eq!(shown_in(0, 12, 13), "Shown in 0 of 12 rooms; 1 room does not answer");
        assert_eq!(shown_in(0, 0, 13), "None of the 13 rooms answers");
        assert_eq!(shown_in(0, 0, 1), "The room does not answer");
    }
}
