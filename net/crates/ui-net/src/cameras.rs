//! Cameras side by side, and everything about one: picture, streams, clock, network, moving it.
use crate::Go;
use crate::list::{Device, List, ago};
use area::{Cx, Job, Jobs, Value, json};
use c4_area_net::video::{State, Viewer};
use egui::{Align, Align2, Color32, ColorImage, CornerRadius, Layout, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2};
use kit::theme::{body_medium, mono, small};
use kit::{Icon, Size, colors, controls, pane, scroll, split, states};
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub fn is_camera(d: &Device) -> bool { d.kind == "camera" || d.kind == "doorstation" || d.onvif }

/// It gives its picture only to the UniFi console it belongs to.
fn in_protect(d: &Device) -> bool { d.kind == "camera" && d.maker == "Ubiquiti" && !d.onvif }

/// The picture of one camera.
#[derive(Default)]
struct Picture { texture: Option<TextureHandle>, asked: Option<Job>, decoding: Option<mpsc::Receiver<Option<ColorImage>>>, at: Option<Instant>, tried: Option<Instant>, error: String, refused: bool }
/// The live video of the chosen camera. One question starts it; from then on it brings its pictures by itself.
struct Film { ip: String, since: Instant, asked: Option<Job>, viewer: Option<Viewer>, /** The picture on screen is of the video. */ live: bool, size: (usize, usize), /** Why there is none. */ why: String, over: bool }
impl Film { fn new(ip: &str) -> Film { Film { ip: ip.into(), since: Instant::now(), asked: None, viewer: None, live: false, size: (0, 0), why: String::new(), over: false } } }
/// So long the first single picture may take before the video is asked for as well. It tells whether the sign-in is right.
const FIRST: Duration = Duration::from_millis(1500);
enum Todo { SignIn(String), SignOut(String), Move, Test }

/// A camera of the open project, as its driver has it. The password stays in the engine.
#[derive(Clone, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
struct Own { id: i64, name: String, room: String, address: String, user: String, sign_in: bool, video: String, error: String }
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Owns { cameras: Vec<Own> }
/// "Front Door Camera" in the project is "front door" on the network.
fn bare(name: &str) -> String { name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !matches!(*w, "" | "camera" | "cam")).collect::<Vec<_>>().join(" ") }
/// Which of these is it? Its address says it, or its name when only one has that name.
fn match_of<'a>(all: &'a [Own], ip: &str, name: &str) -> Option<&'a Own> {
    let mut at = all.iter().filter(|o| o.address == ip);
    if let (Some(o), None) = (at.next(), at.next()) { return Some(o) }
    let name = bare(name);
    let mut same = all.iter().filter(|o| !name.is_empty() && bare(&o.name) == name);
    match (same.next(), same.next()) { (o, None) => o, _ => None }
}

#[derive(Default)]
pub struct Cameras {
    selected: String,
    pictures: HashMap<String, Picture>,
    info: HashMap<String, Result<Value, String>>,
    reading: Vec<(String, Job)>,
    jobs: Jobs<Todo>,
    user: String,
    password: String,
    keep: bool,
    all: bool,
    paused: bool,
    test: Option<Result<Value, String>>,
    testing: bool,
    /// The camera of the project whose video is tested, 0: a found one.
    tested: i64,
    held: bool,
    /// Not asked: from an earlier scan.
    idle: Vec<String>,
    /// Not asked: only UniFi Protect shows them.
    protect: Vec<String>,
    /// The cameras of the open project.
    own: std::sync::Arc<Owns>,
    /// Which of them a found one is, when a person said so.
    said: HashMap<String, i64>,
    /// These show the picture that the driver of the project takes.
    through: HashMap<String, i64>,
    film: Option<Film>,
    /// A person wants the video tried again, whatever came of it.
    once_more: bool,
}

impl Cameras {
    pub fn open(&mut self, ip: &str) { self.choose(ip) }
    fn own_of(&self, d: &Device) -> Option<Own> { self.said.get(&d.ip).and_then(|id| self.own.cameras.iter().find(|o| o.id == *id)).or_else(|| match_of(&self.own.cameras, &d.ip, &d.label())).cloned() }
    fn use_own(&mut self, cx: &Cx, ip: &str, o: &Own) { self.jobs.start(Todo::SignIn(ip.into()), cx.run("net", "camera_sign_in_project", json!({ "address": ip, "id": o.id, "remember": self.keep }))) }
    fn choose(&mut self, ip: &str) { if self.selected != ip { self.selected = ip.into(); self.test = None; self.password.clear() } }
    fn read(&mut self, cx: &Cx, ip: &str) { if !self.reading.iter().any(|(i, _)| i == ip) { self.reading.push((ip.into(), cx.run("net", "camera", json!({ "address": ip })))) } }
    /// The list may be of an earlier day, and this may be another house by now: such a camera is asked
    /// when somebody clicks it, and never one that this computer could not reach.
    fn may_ask(&self, d: &Device) -> bool { d.mark != "unchecked" || d.ip == self.selected && !d.over.is_empty() }
    fn signed(&self, ip: &str) -> bool { self.info.get(ip).is_some_and(|r| r.as_ref().is_ok_and(|c| c["signed_in"] == true)) }

    fn poll(&mut self, cx: &mut Cx) {
        let (info, pictures) = (&mut self.info, &mut self.pictures);
        self.reading.retain_mut(|(ip, j)| match j.take() {
            Some(r) => {
                info.insert(ip.clone(), r.map_err(|e| e.message));
                // Read again: then a picture is worth another try, too.
                if let Some(p) = pictures.get_mut(ip) { p.refused = false; p.error.clear(); p.tried = None }
                false
            }
            None => true,
        });
        for (t, r) in self.jobs.done() {
            match (t, r) {
                (Todo::SignIn(ip), Ok(v)) => { if v["camera"]["signed_in"] == true && self.selected == ip { self.password.clear(); crate::signed_in(cx, &v, self.keep) } self.info.insert(ip.clone(), Ok(v["camera"].clone())); self.pictures.remove(&ip); }
                (Todo::SignOut(ip), Ok(_)) => { self.info.remove(&ip); self.pictures.remove(&ip); }
                (Todo::Test, r) => { self.testing = false; self.test = Some(r.map_err(|e| e.message)) }
                (Todo::Move, Ok(_)) => {}
                (_, Err(e)) => cx.error(&e),
            }
        }
    }
    /// The video of the chosen camera: start it, take its pictures. True: it runs, so no single ones are needed.
    fn film(&mut self, cx: &Cx, ip: &str) -> bool {
        if self.film.as_ref().is_none_or(|f| f.ip != ip) { self.film = Some(Film::new(ip)) }
        let Some(f) = &mut self.film else { return false };
        let p = self.pictures.entry(ip.into()).or_default();
        let answer = f.asked.as_mut().and_then(|j| j.take());
        if answer.is_some() { f.asked = None }
        match answer {
            Some(Ok(v)) if v["state"] == "stopped" => (f.over, f.why) = (true, v["why"].as_str().unwrap_or("").into()),
            Some(Ok(v)) => { let wake = cx.ctx.clone(); f.viewer = v["stream"].as_u64().and_then(|n| Viewer::new(n, move || wake.request_repaint())); f.over = f.viewer.is_none() }
            Some(Err(e)) => (f.over, f.why) = (true, e.message),
            None => {}
        }
        if let Some(v) = &mut f.viewer {
            if let Some(i) = v.newest() { f.live = true; p.error.clear(); p.at = Some(Instant::now()); show(&mut p.texture, cx.ctx, ip, ColorImage::from_rgba_premultiplied([i.width, i.height], &i.rgba)) }
            let now = v.now();
            match now.state {
                State::Starting => {}
                State::Playing => (f.size, f.why) = ((now.width, now.height), String::new()),
                // The engine tries it again by itself.
                State::Waiting => (f.live, f.why) = (false, now.why),
                State::Stopped => (f.live, f.over, f.why, f.viewer) = (false, true, now.why, None),
                State::Ended => { *f = Film::new(ip); cx.ctx.request_repaint() }
            }
        } else if f.asked.is_none() && !f.over && (p.texture.is_some() || !p.error.is_empty() || f.since.elapsed() > FIRST) {
            let mut ask = match self.through.get(ip) { Some(id) => json!({ "id": id }), None => json!({ "address": ip }) };
            if std::mem::take(&mut self.once_more) { ask["again"] = json!(true) }
            f.asked = Some(cx.run("net", "camera_live", ask))
        }
        f.live
    }
    /// What the large picture is, in one line.
    fn says(&self, ip: &str) -> String {
        let Some(f) = self.film.as_ref().filter(|f| f.ip == ip) else { return String::new() };
        if f.live { format!("Live video, {} x {}", f.size.0, f.size.1) } else if self.pictures.get(ip).is_none_or(|p| p.texture.is_none()) { String::new() } else if f.why.is_empty() { "Single pictures, about one every second.".into() } else { format!("No live video now. {}", f.why) }
    }
    /// Ask for the next picture when it is time; at most four cameras at once.
    fn picture(&mut self, cx: &Cx, ip: &str, every: Duration) {
        let busy = self.pictures.values().filter(|p| p.asked.is_some()).count();
        let through = self.through.get(ip).copied();
        let signed = self.signed(ip) || through.is_some();
        let paused = self.paused;
        let refused = self.pictures.get(ip).is_some_and(|p| p.refused);
        let live = if self.selected != ip { false } else if signed && !paused && !refused { self.film(cx, ip) } else { self.film = None; false };
        let p = self.pictures.entry(ip.into()).or_default();
        if let Some(r) = p.asked.as_mut().and_then(|j| j.take()) {
            p.asked = None;
            match r {
                Ok(v) => { let data = v["data"].as_str().unwrap_or("").to_string(); p.decoding = Some(unpack(data, cx.ctx.clone())) }
                // Never again by itself after a refusal: some cameras lock after a few wrong tries.
                Err(e) => (p.refused, p.error) = (e.code.starts_with("sign_in") || e.code == "other_device", e.message),
            }
        }
        if let Some(image) = p.decoding.as_ref().and_then(|t| t.try_recv().ok()) {
            p.decoding = None;
            match image { _ if live => {} Some(i) => { p.error.clear(); p.at = Some(Instant::now()); show(&mut p.texture, cx.ctx, ip, i) } None => p.error = "The picture could not be read.".into() }
        }
        let wait = if p.error.is_empty() { every } else { Duration::from_secs(10) };
        // The video wakes this page for every picture of it.
        let runs = signed && !paused && !p.refused && !live;
        if runs && busy < 4 && p.asked.is_none() && p.decoding.is_none() && p.tried.is_none_or(|t| t.elapsed() >= wait) { p.tried = Some(Instant::now()); p.asked = Some(match through { Some(id) => cx.run("net", "project_camera_picture", json!({ "id": id })), None => cx.run("net", "camera_picture", json!({ "address": ip })) }) }
        if runs { cx.ctx.request_repaint_after(Duration::from_millis(150)) }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, go: &mut Option<Go>) {
        self.poll(cx);
        if self.selected.is_empty() { self.film = None }
        if cx.ops.is_connected() { if let Some(v) = cx.ops.read::<Owns>("net", "project_cameras", json!({})).value { self.own = v } } else if !self.own.cameras.is_empty() || !self.through.is_empty() { (self.own, self.through, self.said) = Default::default() }
        let cams: Vec<Device> = list.rows.iter().filter(|d| is_camera(d) && d.mark != "gone").cloned().collect();
        controls::pane_title(ui, "Cameras", |ui| if !cams.is_empty() && controls::icon_toggle(ui, if self.paused { Icon::Play } else { Icon::Pause }, if self.paused { "Let the pictures run" } else { "Hold the pictures" }, self.paused).clicked() { self.paused ^= true });
        if cams.is_empty() && self.own.cameras.is_empty() {
            if crate::nothing(ui, Icon::Camera, "No cameras yet", "Scan the network first. Cameras with ONVIF, Hikvision and Luma are found by themselves.", (Icon::Search, "Scan the network")) { *go = Some(Go::Scan) }
            return;
        }
        crate::words::line(ui, &crate::words::CAMERAS);
        // What the project has already, taken over with one click.
        let ready: Vec<(String, Own, bool)> = cams.iter().filter(|d| !self.signed(&d.ip) && !self.through.contains_key(&d.ip)).filter_map(|d| {
            let (o, p) = (self.own_of(d)?, in_protect(d));
            (p && o.error.is_empty() || !p && o.sign_in && self.info.get(&d.ip).is_some_and(Result::is_ok)).then(|| (d.ip.clone(), o, p))
        }).collect();
        if !ready.is_empty() { controls::toolbar(ui, |ui| {
            Icon::Controller.show_with(ui, 14.0, colors().info);
            let n = ready.len();
            if controls::button(ui, Icon::Unlock, "Use them").on_hover_text("Each camera gets the user name and password that its own driver has. Nothing in the project changes").clicked() { for (ip, o, p) in &ready { if *p { self.through.insert(ip.clone(), o.id); } else { self.use_own(cx, ip, o) } } }
            controls::hint(ui, &if n == 1 { "The project has the sign-in for 1 of these cameras.".to_string() } else { format!("The project has the sign-ins for {n} of these cameras.") });
        }) }
        self.protect = cams.iter().filter(|d| in_protect(d)).map(|d| d.ip.clone()).collect();
        for d in cams.iter().filter(|d| !in_protect(d)) {
            // Its address does not belong here: a question would go to the router, and maybe to another house.
            if let Some(p) = d.problems.iter().find(|p| p.starts_with("Wrong subnet") || p.starts_with("It gave itself")) { self.info.insert(d.ip.clone(), Err(p.clone())); continue }
            if self.info.get(&d.ip).is_some_and(|i| i.as_ref().is_err_and(|e| e.starts_with("Wrong subnet"))) { self.info.remove(&d.ip); }
            if !self.info.contains_key(&d.ip) && self.reading.len() < 4 && self.may_ask(d) { self.read(cx, &d.ip) } }
        self.idle = cams.iter().filter(|d| !in_protect(d) && !self.may_ask(d)).map(|d| d.ip.clone()).collect();
        if !self.idle.is_empty() {
            controls::toolbar(ui, |ui| {
                controls::hint(ui, &if list.scanned > 0 { format!("From the scan of {}.", ago(list.scanned)) } else { "From an earlier scan.".into() });
                if controls::button_with(ui, Icon::Refresh, "Scan again", controls::Tone::Primary, !list.status.running, "It is running").clicked() { *go = Some(Go::Scan) }
            });
        }
        let one = cams.iter().find(|d| d.ip == self.selected).cloned();
        match one {
            None => self.grid(ui, cx, &cams, go),
            Some(d) => {
                let [left, right] = split::columns(ui, "net.cameras", [Size::Rest(300.0), Size::Fixed(420.0, 330.0)]);
                pane(ui, left, |ui| self.grid(ui, cx, &cams, go));
                pane(ui, right, |ui| self.detail(ui, cx, &d, &cams, list, go));
            }
        }
    }

    fn grid(&mut self, ui: &mut Ui, cx: &mut Cx, cams: &[Device], go: &mut Option<Go>) {
        let c = colors();
        scroll(ui, "cameras", |ui| controls::padded(ui, |ui| {
            let gap = 10.0;
            let w = ui.available_width();
            let n = ((w + gap) / (270.0 + gap)).floor().max(1.0).min(cams.len().max(2) as f32);
            let size = vec2((w - gap * (n - 1.0)) / n, ((w - gap * (n - 1.0)) / n) * 9.0 / 16.0 + 34.0);
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            for line in cams.chunks(n as usize) {
                ui.horizontal(|ui| for d in line {
                    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                    if !ui.is_rect_visible(r) { continue }
                    let name = d.label();
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Camera {name}")));
                    let on = d.ip == self.selected;
                    let shot = Rect::from_min_size(r.min, vec2(r.width(), r.height() - 34.0));
                    ui.painter().rect_filled(r, CornerRadius::same(6), c.raised);
                    self.picture(cx, &d.ip, Duration::from_millis(if on { 700 } else { 2000 }));
                    self.paint(ui, shot, &d.ip, CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 });
                    let p = ui.painter();
                    let mut job = egui::text::LayoutJob::simple_singleline(name, body_medium(), c.strong);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 130.0);
                    let g = p.layout_job(job);
                    p.galley(pos2(r.left() + 10.0, shot.bottom() + 17.0 - g.size().y / 2.0), g, c.strong);
                    p.text(pos2(r.right() - 10.0, shot.bottom() + 17.0), Align2::RIGHT_CENTER, &d.ip, small(), c.muted);
                    ui.painter().rect_stroke(r, CornerRadius::same(6), Stroke::new(if on { 2.0 } else { 1.0 }, if on { c.accent } else if resp.hovered() { c.line_strong } else { c.line }), StrokeKind::Inside);
                    if resp.clicked() { if on { self.choose("") } else { self.choose(&d.ip) } }
                });
            }
            self.rest(ui, cx, cams, go);
        }));
    }
    /// Cameras of the project that no scan found: their address may be old, or they stand behind a recorder.
    fn rest(&mut self, ui: &mut Ui, cx: &mut Cx, cams: &[Device], go: &mut Option<Go>) {
        let taken: Vec<i64> = cams.iter().filter_map(|d| self.own_of(d)).map(|o| o.id).collect();
        let rest: Vec<Own> = self.own.cameras.iter().filter(|o| !taken.contains(&o.id)).cloned().collect();
        if rest.is_empty() { return }
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        controls::heading(ui, &format!("In the project, not found here ({})", rest.len()));
        if cams.is_empty() { ui.horizontal(|ui| { controls::hint(ui, "A scan looks for them."); if controls::button(ui, Icon::Search, "Scan the network").clicked() { *go = Some(Go::Scan) } }); }
        for o in rest { controls::card(ui, "", |ui| { self.of_project(ui, cx, &o, None) }) }
    }
    /// What the driver of the project has about a camera: address, sign-in, video, and a test of it.
    fn of_project(&mut self, ui: &mut Ui, cx: &mut Cx, o: &Own, found: Option<&Device>) {
        ui.horizontal(|ui| {
            Icon::Camera.show(ui);
            ui.label(RichText::new(&o.name).font(body_medium()).color(colors().strong));
            controls::hint(ui, &[o.room.as_str(), o.address.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("   "));
        });
        if !o.error.is_empty() { states::note(ui, Icon::Warning, &format!("Its driver does not answer. {}", o.error)); return }
        controls::hint(ui, &if o.sign_in { format!("The driver has a sign-in: {}.", o.user) } else { "The driver has no sign-in.".into() });
        if let Some(d) = found && !o.address.is_empty() && o.address != d.ip { controls::hint(ui, &if in_protect(d) { format!("The driver takes the picture from {}, the console.", o.address) } else { format!("The driver looks for it at {}, and here it is at {}.", o.address, d.ip) }) ; }
        if o.video.is_empty() { controls::hint(ui, "The driver gives no video address."); return }
        ui.horizontal(|ui| ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if controls::button_with(ui, Icon::Play, "Test", controls::Tone::Normal, !self.testing && o.video.starts_with("rtsp://"), if self.testing { "A test is running" } else { "This video goes over the web port. The test only knows RTSP" }).clicked() { (self.testing, self.test, self.tested) = (true, None, o.id); self.jobs.start(Todo::Test, cx.run("net", "project_camera_test", json!({ "id": o.id }))) }
            if controls::icon_button(ui, Icon::Copy, "Copy the video address").clicked() { ui.ctx().copy_text(o.video.clone()); cx.ok("Copied, without the sign-in") }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(RichText::new(&o.video).font(mono()).color(colors().text)).truncate().selectable(true)));
        }));
        if self.tested == o.id { self.verdict(ui) }
    }
    /// How the test of a video goes or went.
    fn verdict(&self, ui: &mut Ui) {
        if self.testing { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Playing it for a few seconds...") }); }
        match &self.test {
            Some(Ok(t)) => { let ok = t["ok"] == true; states::note(ui, if ok { Icon::Ok } else { Icon::Error }, t["verdict"].as_str().unwrap_or("")); if ok { controls::hint(ui, &format!("{:.0} pictures a second, the first one {}", t["fps"].as_f64().unwrap_or(0.0), match t["first_picture_ms"].as_f64() { Some(m) if m >= 100.0 => format!("after {:.1} s", m / 1000.0), Some(_) => "at once".into(), None => "at a time that is not known".into() })); } }
            Some(Err(e)) => states::note(ui, Icon::Error, e),
            None => {}
        }
    }
    /// The driver of the project beside a found camera, or the question which one it is.
    fn beside(&mut self, ui: &mut Ui, cx: &mut Cx, d: &Device) {
        if self.own.cameras.is_empty() { return }
        controls::heading(ui, "In the project");
        let own = self.own_of(d);
        if let Some(o) = &own { self.of_project(ui, cx, o, Some(d)) }
        let mut pick = own.map_or(0, |o| o.id);
        let all: Vec<(i64, String)> = std::iter::once((0, "Choose its camera in the project".to_string())).chain(self.own.cameras.iter().map(|o| (o.id, if o.room.is_empty() { o.name.clone() } else { format!("{}, {}", o.name, o.room) }))).collect();
        let named: Vec<(i64, &str)> = all.iter().map(|(i, n)| (*i, n.as_str())).collect();
        if controls::choice(ui, "Which camera of the project is it?", &mut pick, &named, 0.0) { self.said.insert(d.ip.clone(), pick); self.through.remove(&d.ip); self.pictures.remove(&d.ip); }
    }
    fn paint(&self, ui: &mut Ui, r: Rect, ip: &str, round: CornerRadius) {
        let c = colors();
        ui.painter().rect_filled(r, round, c.input);
        let middle = |icon: Icon, text: &str, ink: Color32| { icon.paint(ui.painter(), r.center() - vec2(0.0, 12.0), 24.0, ink); let g = ui.painter().layout(text.into(), small(), c.muted, r.width() - 24.0); ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.center().y + 8.0), g, c.muted); };
        let pic = self.pictures.get(ip);
        if let Some(t) = pic.and_then(|p| p.texture.as_ref()) {
            let s = t.resolution_vec2();
            let k = (r.width() / s.x).min(r.height() / s.y);
            let at = Rect::from_center_size(r.center(), s * k);
            if (at.width() - r.width()).abs() < 3.0 { egui::Image::new(t).corner_radius(round).paint_at(ui, r) } else { egui::Image::new(t).paint_at(ui, at) }
            // An old picture must not look like a live one.
            if let Some(p) = pic && !p.error.is_empty() { let g = ui.painter().layout_no_wrap(format!("Not live: {} s old", p.at.map_or(0, |a| a.elapsed().as_secs())), small(), c.warn); let b = Rect::from_min_size(r.min + vec2(8.0, 8.0), g.size() + vec2(12.0, 6.0)); ui.painter().rect_filled(b, CornerRadius::same(4), c.window); ui.painter().galley(b.min + vec2(6.0, 3.0), g, c.warn); }
            return;
        }
        match (self.info.get(ip), pic) {
            (_, Some(p)) if self.through.contains_key(ip) && !p.error.is_empty() => middle(Icon::Warning, &p.error, c.warn),
            _ if self.through.contains_key(ip) => { states::spinner(ui, r.center(), 20.0) }
            _ if self.protect.iter().any(|i| i == ip) => middle(Icon::Camera, "In UniFi Protect", c.muted),
            (Some(Err(e)), _) => middle(Icon::Offline, e, c.warn),
            (Some(Ok(v)), _) if v["signed_in"] != true => middle(Icon::Lock, "Sign in to see it", c.muted),
            (_, Some(p)) if !p.error.is_empty() => middle(Icon::Warning, &p.error, c.warn),
            (None, _) if self.idle.iter().any(|i| i == ip) => middle(Icon::Help, "Not checked now", c.muted),
            (Some(Ok(_)), _) if self.paused => middle(Icon::Pause, "On hold", c.muted),
            _ => { states::spinner(ui, r.center(), 20.0) }
        }
    }

    fn detail(&mut self, ui: &mut Ui, cx: &mut Cx, d: &Device, cams: &[Device], list: &List, go: &mut Option<Go>) {
        let ip = d.ip.clone();
        let mut close = false;
        controls::pane_title(ui, &d.label(), |ui| {
            close = controls::icon_button(ui, Icon::Close, "Close").clicked();
            if controls::icon_button(ui, Icon::Refresh, "Read it again").clicked() { self.read(cx, &ip); (self.film, self.once_more) = (None, true) }
            if controls::icon_button(ui, Icon::List, "Show it in the device list").clicked() { *go = Some(Go::Device(d.id)) }
        });
        if close { self.choose(""); return }
        let info = self.info.get(&ip).cloned();
        let running = list.status.running;
        let scan = |ui: &mut Ui| controls::button_with(ui, Icon::Refresh, "Scan again", controls::Tone::Normal, !running, "It is running").clicked();
        scroll(ui, "camera", |ui| controls::padded(ui, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_width() * 9.0 / 16.0), Sense::hover());
            self.paint(ui, r, &ip, CornerRadius::same(5));
            ui.add_space(4.0);
            // Always the same room for it: what stands below must not move away under the mouse.
            let (says, top) = (self.says(&ip), ui.cursor().top());
            // In a part of its own: without it, every button below gets another number when the words come, and a click under way is lost.
            ui.scope(|ui| if !says.is_empty() { controls::hint(ui, &says); });
            ui.add_space((top + 36.0 - ui.cursor().top()).max(0.0));
            let protect = in_protect(d);
            let own = self.own_of(d);
            if protect && !self.through.contains_key(&ip) {
                states::note(ui, Icon::Help, "A UniFi camera gives its picture only to the UniFi console it belongs to. The driver of the project can show it here, too.");
                ui.horizontal_wrapped(|ui| {
                    if let Some(o) = own.as_ref().filter(|o| o.error.is_empty()) && controls::primary(ui, Icon::Camera, "Show the picture of the project").clicked() { self.through.insert(ip.clone(), o.id); }
                    // The console itself, when it was found.
                    if let Some(url) = list.rows.iter().find(|c| c.maker == "Ubiquiti" && matches!(c.kind.as_str(), "recorder" | "router" | "controller")).and_then(crate::scan::page) && controls::button(ui, Icon::Jump, "Open the UniFi console").on_hover_text(url).clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(url)) }
                });
                if own.is_none() && !cx.ops.is_connected() { controls::hint(ui, "Connect to the system first: then the sign-in of its camera drivers is used."); }
            }
            self.beside(ui, cx, d);
            let v = match info { _ if protect => Value::Null, None if self.idle.contains(&ip) => { states::note(ui, Icon::Help, "This computer could not reach it in the last scan. Scan again to see whether that changed."); return } None => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Asking the camera...") }); return } Some(Err(e)) => { states::note(ui, Icon::Error, &e); if scan(ui) { *go = Some(Go::Scan) } return } Some(Ok(v)) => v };
            let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
            if let Some(p) = self.pictures.get(&ip).filter(|p| p.refused) {
                states::note(ui, Icon::Warning, &p.error);
                if controls::button(ui, Icon::Lock, "Sign in again").clicked() { self.jobs.start(Todo::SignOut(ip.clone()), cx.run("net", "camera_sign_out", json!({ "address": ip }))) }
            }
            if !s("note").is_empty() { states::note(ui, Icon::Warning, &s("note")) }
            if v["ptz"] == true { self.moves(ui, cx, &ip, &v) }
            if v["signed_in"] != true && !protect { self.sign_in(ui, cx, &ip, cams, own.as_ref()) }
            if let Some(off) = v["clock_off"].as_i64().filter(|o| o.abs() >= 10) { states::note(ui, Icon::Clock, &format!("Its clock is {} {}. Recordings will carry the wrong time.", span(off.abs()), if off > 0 { "ahead" } else { "behind" })) }
            for m in v["missing"].as_array().into_iter().flatten() { states::note(ui, Icon::Help, &format!("Could not be read. {}", m.as_str().unwrap_or(""))) }

            if let Some(all) = v["profiles"].as_array().filter(|p| !p.is_empty()) {
                controls::heading(ui, "Video streams");
                for p in all {
                    let t = |k: &str| p[k].as_str().unwrap_or("");
                    controls::card(ui, "", |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(t("name")).font(body_medium()).color(colors().strong));
                            controls::hint(ui, &format!("{} {} x {}, {} pictures a second", t("codec"), p["width"], p["height"], p["fps"]));
                        });
                        ui.horizontal(|ui| {
                            let stream = t("stream").to_string();
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if controls::button_with(ui, Icon::Play, "Test", controls::Tone::Normal, !self.testing && !stream.is_empty(), "A test is running").clicked() { (self.testing, self.test, self.tested) = (true, None, 0); self.jobs.start(Todo::Test, cx.run("net", "stream_test", json!({ "url": stream }))) }
                                if controls::icon_button(ui, Icon::Copy, "Copy the video address").clicked() { ui.ctx().copy_text(stream.clone()); cx.ok("Copied, without the sign-in") }
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(RichText::new(&stream).font(mono()).color(colors().text)).truncate().selectable(true)));
                            });
                        });
                    });
                }
                if self.tested == 0 { self.verdict(ui) }
            }
            controls::heading(ui, "About");
            let line = |ui: &mut Ui, k: &str, t: String| if !t.is_empty() { controls::row(ui, k, |ui| { controls::value(ui, &t); }) };
            line(ui, "Maker", if s("maker").is_empty() { d.maker.clone() } else { s("maker") });
            line(ui, "Model", if s("model").is_empty() { d.model.clone() } else { s("model") });
            line(ui, "Firmware", if s("firmware").is_empty() { d.firmware.clone() } else { s("firmware") });
            line(ui, "Serial number", s("serial"));
            line(ui, "MAC address", d.mac.clone());
            for n in v["network"].as_array().into_iter().flatten() {
                line(ui, "Address", format!("{}/{}, {}", n["address"].as_str().unwrap_or("?"), n["prefix"], match n["dhcp"].as_bool() { Some(true) => "from the router (DHCP)", Some(false) => "fixed in the camera", None => "fixed or not: it does not say" }));
                line(ui, "Router", n["gateway"].as_str().unwrap_or("").into());
                line(ui, "DNS", n["dns"].as_str().unwrap_or("").into());
            }
            line(ui, "Its clock", if s("clock").is_empty() { String::new() } else { format!("{}{}", s("clock"), if s("time_from") == "NTP" { ", set from the internet" } else { ", set by hand" }) });
            if v["signed_in"] == true { ui.add_space(6.0); ui.horizontal(|ui| { controls::hint(ui, &format!("Signed in as {}.", s("user"))); if controls::link(ui, "Sign out").clicked() { self.jobs.start(Todo::SignOut(ip.clone()), cx.run("net", "camera_sign_out", json!({ "address": ip }))) } }); }
        }));
    }

    fn sign_in(&mut self, ui: &mut Ui, cx: &mut Cx, ip: &str, cams: &[Device], own: Option<&Own>) {
        controls::card(ui, "Sign in to the camera", |ui| {
            if let Some(o) = own.filter(|o| o.sign_in) {
                let busy = self.jobs.running(|t| matches!(t, Todo::SignIn(_)));
                if controls::button_with(ui, Icon::Controller, "Use the sign-in of the project", controls::Tone::Primary, !busy, "Signing in...").on_hover_text(format!("{} from the driver of {}", o.user, o.name)).clicked() { self.use_own(cx, ip, o) }
                controls::hint(ui, "Or type one:");
            }
            controls::field(ui, &mut self.user, "User name", 0.0);
            let r = controls::password(ui, &mut self.password, "Password", 0.0);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let others: Vec<String> = cams.iter().filter(|d| d.ip != ip && !self.signed(&d.ip) && self.info.get(&d.ip).is_some_and(Result::is_ok)).map(|d| d.ip.clone()).collect();
            controls::switch(ui, &mut self.keep, "Remember it on this computer");
            if !others.is_empty() { controls::switch(ui, &mut self.all, &format!("Use it for the other {} cameras too", others.len())); }
            ui.horizontal(|ui| {
                let busy = self.jobs.running(|t| matches!(t, Todo::SignIn(_)));
                let ok = !self.user.trim().is_empty() && !self.password.is_empty() && !busy;
                if (controls::button_with(ui, Icon::Unlock, "Sign in", controls::Tone::Primary, ok, "Type the user name and the password").clicked() || enter) && ok {
                    let mut to = vec![ip.to_string()];
                    if self.all { to.extend(others) }
                    for ip in to { let j = cx.run("net", "camera_sign_in", json!({ "address": ip, "user": self.user, "password": self.password, "remember": self.keep })); self.jobs.start(Todo::SignIn(ip), j) }
                }
                if busy { states::busy(ui) }
            });
        });
        ui.add_space(4.0);
    }

    /// Hold to move, let go to stop.
    fn moves(&mut self, ui: &mut Ui, cx: &mut Cx, ip: &str, v: &Value) {
        let c = colors();
        ui.horizontal(|ui| {
            let side = 104.0;
            let (r, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
            ui.painter().circle(r.center(), side / 2.0, c.raised, Stroke::new(1.0, c.line));
            let mut down = None;
            let mut key = |ui: &mut Ui, at: Rect, icon: Icon, name: &'static str, what: &'static str| {
                let resp = ui.interact(at, ui.scope_id().with(what), Sense::click_and_drag());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                if resp.is_pointer_button_down_on() { down = Some(what) }
                if resp.hovered() || resp.is_pointer_button_down_on() { ui.painter().circle_filled(at.center(), at.width() / 2.0, if resp.is_pointer_button_down_on() { c.accent_soft } else { c.hover }); }
                icon.paint(ui.painter(), at.center(), 16.0, if resp.is_pointer_button_down_on() { c.accent } else { c.text });
            };
            for (dx, dy, icon, name, what) in [(-1.0, 0.0, Icon::Left, "Move left", "left"), (1.0, 0.0, Icon::Right, "Move right", "right"), (0.0, -1.0, Icon::Up, "Move up", "up"), (0.0, 1.0, Icon::Down, "Move down", "down")] { key(ui, Rect::from_center_size(r.center() + vec2(dx, dy) * 34.0, vec2(32.0, 32.0)), icon, name, what) }
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    for (icon, name, what) in [(Icon::Remove, "Zoom out", "out"), (Icon::Add, "Zoom in", "in")] { let (b, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover()); ui.painter().circle(b.center(), 15.5, c.raised, Stroke::new(1.0, c.line)); key(ui, b, icon, name, what) }
                    controls::hint(ui, "Zoom");
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if controls::button(ui, Icon::None, "Home").clicked() { self.jobs.start(Todo::Move, cx.run("net", "camera_move", json!({ "address": ip, "go": "home" }))) }
                    for p in v["presets"].as_array().into_iter().flatten() { if controls::button(ui, Icon::None, p[1].as_str().unwrap_or("?")).clicked() { self.jobs.start(Todo::Move, cx.run("net", "camera_move", json!({ "address": ip, "go": "preset", "preset": p[0] }))) } }
                });
            });
            if let Some(d) = down && !self.held { self.held = true; self.jobs.start(Todo::Move, cx.run("net", "camera_move", json!({ "address": ip, "go": d }))) }
            if down.is_none() && self.held { self.held = false; self.jobs.start(Todo::Move, cx.run("net", "camera_move", json!({ "address": ip, "go": "stop" }))) }
        });
        ui.add_space(4.0);
    }
}

fn span(s: i64) -> String { match s { ..120 => format!("{s} seconds"), 120..7200 => format!("{} minutes", s / 60), 7200..172_800 => format!("{} hours", s / 3600), _ => format!("{} days", s / 86400) } }
/// Beside the screen, so that it does not stand still meanwhile.
fn unpack(data: String, ctx: egui::Context) -> mpsc::Receiver<Option<ColorImage>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || { let _ = tx.send(decode(&data)); ctx.request_repaint() });
    rx
}
fn show(at: &mut Option<TextureHandle>, ctx: &egui::Context, name: &str, i: ColorImage) { match at { Some(t) => t.set(i, Default::default()), None => *at = Some(ctx.load_texture(name, i, Default::default())) } }
/// Small enough for the screen: a 4K picture every second would be too much work for it.
fn decode(data: &str) -> Option<ColorImage> {
    use base64::Engine as _;
    let b = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().ok()?;
    let mut l = image::Limits::default();
    (l.max_image_width, l.max_image_height, l.max_alloc) = (Some(10_000), Some(10_000), Some(300 << 20));
    reader.limits(l);
    let i = reader.decode().ok()?;
    let i = if i.width() > 1280 { i.thumbnail(1280, 1280) } else { i }.to_rgb8();
    Some(ColorImage::from_rgb([i.width() as usize, i.height() as usize], &i))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_found_camera_is_the_one_of_the_project() {
        let o = |id, name: &str, address: &str| Own { id, name: name.into(), address: address.into(), ..Default::default() };
        // Two of them stand behind one console: there only the name says which one it is.
        let all = [o(1, "Front Door Camera", "10.0.0.4"), o(2, "Driveway Cam", "10.0.0.4"), o(3, "Pool", "10.0.0.30")];
        assert_eq!(match_of(&all, "10.0.0.30", "CAM-4K").map(|o| o.id), Some(3));
        assert_eq!(match_of(&all, "10.0.0.51", "front-door").map(|o| o.id), Some(1));
        assert_eq!(match_of(&all, "10.0.0.4", "UniFi console").map(|o| o.id), None, "the console is no camera");
        assert_eq!(match_of(&[o(1, "Camera", ""), o(2, "Camera", "")], "10.0.0.9", "Camera").map(|o| o.id), None, "a name that says nothing");
    }
}
