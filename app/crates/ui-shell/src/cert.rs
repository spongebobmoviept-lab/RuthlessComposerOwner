//! The dealer certificate: what it is, in the same words wherever it is asked for, and choosing its files at once. What
//! was chosen is looked at first (`proof.rs`): only two files that belong together, and are still good, take the place of
//! the ones in use. A key is never shown or logged.
use crate::proof::{self, Facts, Kind, Seen, called};
use crate::{Tone, button, button_with};
use egui::{RichText, Ui};
use kit::theme::small;
use kit::{Files, Icon, colors, controls, dialog, states};
use std::path::{Path, PathBuf};

pub(crate) const ABOUT: &str = "This computer needs a dealer certificate: controllers only answer dealers. Sign in under Remote System and the program gets it from Control4.";
/// Where they come from: the question nobody can answer by looking at the two boxes.
const FROM: &str = "The easy way: sign in under Remote System. Control4 checks your dealer account and gives this computer a certificate of its own.\nWith files: a certificate and its key, two files that end in .pem, or one locked file that ends in .p12 or .pfx and its password. A third file, often called cacert.pem, is not needed.\nWithout a certificate, Plan, Network, OvrC and Guides still work.";
/// The settings folder of this program. `COMPOSER_CONFIG` puts all of it in one place (tests, trying it out).
pub(crate) fn own() -> PathBuf { std::env::var_os("COMPOSER_CONFIG").map_or_else(area::c4_ctx::c4_core::cloud::config_dir, PathBuf::from) }
/// The program's own certificate, made on first run if it is not there: a root authority of its own
/// and a client certificate signed by it, both in the settings folder, the key never leaving this
/// computer. A controller that has the patch installed answers it; no dealer sign-in is involved.
#[cfg(feature = "owner")]
pub(crate) fn own_identity() -> Option<area::c4_ctx::c4_core::Identity> { identity_in(&own()) }
/// The same, in a given settings folder (tests, and callers that already know it).
#[cfg(feature = "owner")]
pub(crate) fn identity_in(settings: &Path) -> Option<area::c4_ctx::c4_core::Identity> {
    let folder = area::c4_ctx::c4_core::identity::folder(settings);
    let _ = area::c4_ctx::c4_core::identity::ensure(&folder);
    area::c4_ctx::c4_core::identity::client(&folder).ok()
}
/// The password the community Control4 jailbreak (github.com/black-ops-drivers/Control4.Jailbreak)
/// locks its `composer.p12` with. It is a fixed constant baked into that open-source tool, the same
/// for everyone who uses it (its `Constants.cs`), not a secret and not per-machine — which is the
/// only reason the certificate can be opened without the person typing anything.
#[cfg(feature = "owner")]
const JAILBREAK_PW: &str = "R8lvpqtgYiAeyO8j8Pyd";
/// A certificate the jailbreak already put on this computer, opened for the person. In owner mode,
/// when they have chosen none of their own, a homeowner who used the jailbreak then just connects:
/// no Settings, no password. If the file is not there — or a different tool made it with a different
/// password — this gives back nothing and the usual paths (their own files, then this computer's own
/// certificate) take over. The certificate and its key are written into the settings folder the same
/// way choosing the file by hand would, so nothing special is remembered.
#[cfg(feature = "owner")]
pub(crate) fn jailbreak_identity() -> Option<area::c4_ctx::c4_core::Identity> { jailbreak_from(&jailbreak_paths(), &own()) }
/// Where the jailbreak leaves `composer.p12`: under `%AppData%\Control4\Composer`. It is a Windows
/// program, so on a Mac or Linux this is empty and nothing is looked for.
#[cfg(feature = "owner")]
fn jailbreak_paths() -> Vec<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Control4").join("Composer").join("composer.p12")).into_iter().collect()
}
/// Open the first of `paths` that is a good jailbreak certificate, into `dir`. An expired, missing or
/// unreadable one, or one locked with another password, is passed over — never an error.
#[cfg(feature = "owner")]
fn jailbreak_from(paths: &[PathBuf], dir: &Path) -> Option<area::c4_ctx::c4_core::Identity> {
    for p in paths {
        let Ok(v) = opened(p, &[], JAILBREAK_PW, dir) else { continue };
        let [cert, key] = &v[..] else { continue };
        if proof::check(&cert.display().to_string(), &key.display().to_string()).is_ok_and(|f| f.good()) {
            return Some(area::c4_ctx::c4_core::Identity::new(cert.clone(), key.clone()));
        }
    }
    None
}
/// How many are listed to pick from.
const LIST: usize = 6;
/// The certificate and its key.
pub(crate) type Pair = (String, String);

/// A locked file that waits for its password. The password is used once and not kept.
struct Locked { file: PathBuf, /** What was chosen together with it. */ with: Vec<PathBuf>, password: String, error: String, fresh: bool }
/// One that can be taken.
#[derive(Clone, Debug, PartialEq)]
enum Find { Pair(PathBuf, PathBuf, Facts), Locked(PathBuf) }
impl Find { fn path(&self) -> &Path { match self { Find::Pair(c, ..) => c, Find::Locked(p) => p } } }
/// What the boxes keep between two frames.
#[derive(Default)]
pub(crate) struct Pick {
    files: Option<Files<()>>,
    locked: Option<Locked>,
    /// What came of choosing or looking.
    said: String,
    /// It went wrong: said in red.
    wrong: bool,
    /// More than one was found: which one?
    list: Vec<Find>,
    /// Chosen or typed, but not good as it is. What is in use stays in use until this is.
    draft: Option<Pair>,
    from: bool,
    /// The one that was in use before.
    before: Option<Pair>,
}
impl Pick {
    pub fn asking(&self) -> bool { self.files.is_some() || self.locked.is_some() }
    /// Something was begun here that is not in order yet.
    pub fn open(&self) -> bool { self.draft.is_some() || !self.list.is_empty() || self.wrong || self.asking() }
    /// Chosen or typed, and not good: a connection would not take it.
    pub fn pending(&self) -> bool { self.draft.is_some() }
    /// Several were found and one is to be picked: that needs the room.
    pub fn picking(&self) -> bool { !self.list.is_empty() }
    /// What came of looking, for the line that stands there when all is in order.
    pub fn said(&self) -> &str { if self.wrong { "" } else { &self.said } }
    pub fn fresh(&mut self) { *self = Pick { before: self.before.take(), ..Default::default() } }
    fn say(&mut self, wrong: bool, t: impl Into<String>) { self.said = t.into(); self.wrong = wrong }
}
/// Whose certificate it is and how long it is good, or what is wrong with the two files. `demo`: no names.
pub(crate) fn state(ui: &mut Ui, pair: &Pair, demo: bool) {
    match &*proof::checked(&pair.0, &pair.1) {
        Err(b) => states::note(ui, Icon::Error, &b.text),
        Ok(f) => states::note(ui, if !f.good() { Icon::Error } else if f.soon() { Icon::Warning } else { Icon::Ok }, &if demo || f.name.is_empty() { f.says() } else { format!("{}\n{}", f.name, f.says()) }),
    }
}
/// A box for a file. The name is what tells it from another, so that is what stands there; the whole path while somebody
/// types in it, and when the pointer rests on it.
fn path_box(ui: &mut Ui, path: &mut String, hint: &str, w: f32) -> bool {
    // An id of its own: the notes above come and go while somebody types, and the cursor would go with the count to the next box.
    let me = egui::Id::unique(("cert box", ui.layer_id(), hint));
    let typing = ui.data(|d| d.get_temp::<egui::Id>(me)).is_some_and(|id| ui.memory(|m| m.has_focus(id)));
    let mut short = if typing || path.trim().is_empty() { path.clone() } else { called(Path::new(path.trim())) };
    let before = short.clone();
    let r = ui.scope_builder(egui::UiBuilder::new().scope_id(me.with("in")), |ui| controls::field(ui, &mut short, hint, w)).inner;
    ui.data_mut(|d| d.insert_temp(me, r.id));
    let new = short != before;
    if new { *path = short }
    if !path.trim().is_empty() && !typing { r.on_hover_text(path.as_str()); }
    new
}
/// The two boxes, with the file window behind their buttons. `now`: the pair in use. Given back: the pair that is used from
/// now on, once, when it is good.
pub(crate) fn boxes(ui: &mut Ui, now: Option<&Pair>, pick: &mut Pick, demo: bool) -> Option<Pair> {
    let mut take = None;
    let mut pair = pick.draft.clone().or_else(|| now.cloned()).unwrap_or_default();
    let mut typed = false;
    for (is_cert, label, name) in [(true, "Certificate file", "Choose the certificate file"), (false, "Key file", "Choose the key file")] {
        ui.label(RichText::new(label).font(small()).color(colors().muted));
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 112.0).max(80.0);
            typed |= path_box(ui, if is_cert { &mut pair.0 } else { &mut pair.1 }, if is_cert { "/folder/client-cert.pem" } else { "/folder/client-key.pem" }, w);
            // Both can be chosen in one go: which is which is seen from the files.
            if controls::named(button(ui, Icon::Open, "Choose..."), name).clicked() { pick.said.clear(); pick.wrong = false; pick.files = Some(Files::many("Choose the certificate and its key", "Choose", ()).kind("Certificates and keys", &["pem", "crt", "cer", "key", "p12", "pfx"]).help("Mark both files, or only one: the other is found beside it.")) }
        });
    }
    if typed {
        pick.said.clear();
        pick.wrong = false;
        pick.draft = (now != Some(&pair)).then(|| pair.clone());
        if proof::check(&pair.0, &pair.1).is_ok_and(|f| f.good()) && pick.draft.is_some() { take = Some(pair.clone()) }
    }
    if pick.wrong { states::note(ui, Icon::Error, &pick.said) }
    let empty = |p: &Pair| p.0.trim().is_empty() && p.1.trim().is_empty();
    if !empty(&pair) && !(pick.wrong && pick.draft.is_none() && now.is_none()) { state(ui, &pair, demo) }
    let known = proof::checked(&pair.0, &pair.1);
    let swapped = known.as_ref().as_ref().is_err_and(|b| b.swapped);
    let over = pick.draft.is_some() && known.as_ref().as_ref().is_ok_and(|f| !f.good());
    let back = pick.draft.is_some() && now.is_some_and(|n| !empty(n));
    if swapped || over || back { ui.horizontal_wrapped(|ui| {
        if swapped && button(ui, Icon::Refresh, "Swap them").clicked() { take = Some((pair.1.clone(), pair.0.clone())) }
        // The day in it, or the clock of this computer, may be what is wrong: the last word is the person's.
        if over && button(ui, Icon::None, "Use it all the same").clicked() { take = Some(pair.clone()) }
        if back && button(ui, Icon::Undo, "Keep the one in use").clicked() { pick.fresh() }
    }); }
    ui.horizontal_wrapped(|ui| {
        if controls::link(ui, "Look on this computer").on_hover_text("Looks in your own folders, two deep, for a certificate with its key, and for .p12 and .pfx files. Nothing is sent anywhere.").clicked() {
            let places = kit::files::places();
            let names = places.iter().take(4).map(|p| p.0.as_str()).collect::<Vec<_>>().join(", ");
            let (v, alone) = find(places.into_iter().map(|p| p.1).chain([own()]));
            (pick.list, pick.from) = (vec![], false);
            match &v[..] {
                [] => pick.say(true, format!("No certificate with its key was found in {names} and the folders in them.{} Copy your files into one of these folders and look again, or take them with \"Choose...\".", if alone.is_empty() { String::new() } else { format!(" Seen, but not enough: {}.", alone.join(", ")) })),
                [Find::Pair(c, k, f)] if f.good() => { pick.say(false, format!("Found in {}.", folder(c))); take = Some(text(c, k)) }
                _ => { pick.say(false, if v.len() == 1 { "One was found:".to_string() } else { format!("{} were found. Which one?", v.len()) }); pick.list = v }
            }
        }
        if controls::link(ui, "Where do I get them?").clicked() { pick.from ^= true }
        if let Some(b) = pick.before.clone().filter(|b| now != Some(b) && pick.draft.is_none() && proof::checked(&b.0, &b.1).is_ok()) && controls::link(ui, "Use the one before again").on_hover_text(&b.0).clicked() { pick.said.clear(); take = Some(b) }
    });
    if pick.from { for t in FROM.split('\n') { controls::hint(ui, t); } }
    if !pick.wrong && !pick.said.is_empty() { controls::hint(ui, &pick.said); }
    let mut chosen: Option<Vec<PathBuf>> = None;
    let more = pick.list.len().saturating_sub(LIST);
    for f in pick.list.iter().take(LIST) {
        ui.push_id(f.path(), |ui| ui.horizontal(|ui| {
            let n = called(f.path());
            if controls::named(button(ui, Icon::None, "Use"), &format!("Use {n}")).clicked() { chosen = Some(match f { Find::Pair(c, k, _) => vec![c.clone(), k.clone()], Find::Locked(p) => vec![p.clone()] }) }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add(egui::Label::new(RichText::new(n).color(colors().strong)).truncate()).on_hover_text(f.path().display().to_string());
                let t = match f { Find::Locked(_) => "Needs its password".to_string(), Find::Pair(_, _, f) if f.ended() => format!("Ended on {}", proof::day(f.until)), Find::Pair(_, _, f) => format!("Good until {}", proof::day(f.until)) };
                ui.add(egui::Label::new(RichText::new(format!("{t}, in {}", folder(f.path()))).font(small()).color(colors().muted)).truncate());
            });
        }));
    }
    if more > 0 { controls::hint(ui, &format!("And {more} more. Take one of those with \"Choose...\".")); }
    if let Some((_, paths)) = Files::show(&mut pick.files, ui.ctx()) { chosen = Some(paths) }
    if let Some(p) = unlock(ui.ctx(), &mut pick.locked) { chosen = Some(p) }
    if let Some(paths) = chosen { take = choose(&paths, &pair, pick) }
    if let Some(t) = &mut take {
        proof::forget();
        if let Some(own) = adopt(t, &own()) { *t = own; pick.say(false, "A copy is kept in the settings folder of this program. The files you chose are not needed there any more.") }
        ui.ctx().request_repaint();
        (pick.draft, pick.list, pick.wrong) = (None, vec![], false);
        if let Some(n) = now.filter(|n| **n != *t && !empty(n)) { pick.before = Some(n.clone()) }
    }
    take
}
fn text(c: &Path, k: &Path) -> Pair { (c.display().to_string(), k.display().to_string()) }
/// "Downloads/c4-certs": enough to know the place again.
fn folder(p: &Path) -> String { let v: Vec<String> = p.parent().into_iter().flat_map(|d| d.components()).map(|c| c.as_os_str().to_string_lossy().into_owned()).collect(); v[v.len().saturating_sub(2)..].join("/").replace("//", "/") }

/// Which certificate goes with which key. Of several certificates for one key the one that is good longest.
fn fit(certs: &[Seen], keys: &[Seen]) -> Vec<(Seen, Seen)> {
    let mut out: Vec<(Seen, Seen)> = vec![];
    for k in keys {
        let mut c: Vec<&Seen> = certs.iter().filter(|c| c.cert.is_some() && k.opens(c)).collect();
        // The same file before another one: one file may hold both.
        c.sort_by_key(|c| (std::cmp::Reverse(c.cert.as_ref().map_or(0, |f| f.until)), c.path != k.path));
        // Two copies of one key are one.
        if let Some(c) = c.first() && !out.iter().any(|o| o.0.cert == c.cert) { out.push(((*c).clone(), k.clone())) }
    }
    out
}
fn list(d: &Path) -> Vec<PathBuf> { std::fs::read_dir(d).into_iter().flatten().flatten().take(400).map(|e| e.path()).collect() }
fn likely(p: &Path, ends: &[&str]) -> bool { p.extension().is_some_and(|e| ends.iter().any(|x| e.eq_ignore_ascii_case(x))) }
const ENDS: [&str; 6] = ["pem", "crt", "cer", "key", "p12", "pfx"];
fn seen(paths: impl IntoIterator<Item = PathBuf>) -> Vec<Seen> { paths.into_iter().map(|p| proof::look(&p)).collect() }

/// What was chosen, whatever it was: the pair to use, or what is still needed goes into `pick`. `was`: what stands in the
/// boxes. Nothing in use is touched here.
fn choose(paths: &[PathBuf], was: &Pair, pick: &mut Pick) -> Option<Pair> { choose_in(paths, was, pick, &own()) }
fn choose_in(paths: &[PathBuf], was: &Pair, pick: &mut Pick, own: &Path) -> Option<Pair> {
    pick.said.clear();
    (pick.wrong, pick.list) = (false, vec![]);
    let all = seen(paths.iter().cloned());
    let mut two = fit(&all, &all);
    // The other one lies beside it, or stands in its box already.
    if two.is_empty() {
        let mut dirs: Vec<&Path> = paths.iter().filter_map(|p| p.parent()).collect();
        dirs.dedup();
        let near = seen(dirs.into_iter().flat_map(list).filter(|p| likely(p, &ENDS) && !paths.contains(p)));
        let there = seen([&was.0, &was.1].into_iter().filter(|p| !p.trim().is_empty()).map(|p| PathBuf::from(p.trim())));
        for more in [&near, &there] { if two.is_empty() { two = fit(&all, more); two.extend(fit(more, &all)) } }
        // Only the file of the issuer was chosen: the certificate it issued is meant.
        if two.is_empty() { two = fit(&near, &near); two.retain(|(c, _)| c.cert.as_ref().is_some_and(|f| !f.by.is_empty() && all.iter().any(|a| a.cert.as_ref().is_some_and(|a| a.name == f.by)))) }
    }
    if two.len() > 1 {
        pick.say(false, format!("{} certificates with their keys were chosen. Which one?", two.len()));
        pick.list = two.into_iter().filter_map(|(c, k)| Some(Find::Pair(c.path.clone(), k.path.clone(), c.cert?))).collect();
        return None;
    }
    if let Some((c, k)) = two.pop() {
        let f = c.cert.clone()?;
        let pair = match (written(&c, own), written(&k, own)) { (Ok(c), Ok(k)) => text(&c, &k), (Err(e), _) | (_, Err(e)) => { pick.say(true, e); return None } };
        if !f.good() { pick.draft = Some(pair); return None }
        return Some(pair);
    }
    if let Some(l) = all.iter().find(|s| matches!(s.kind, Kind::Locked | Kind::LockedKey)) {
        pick.locked = Some(Locked { file: l.path.clone(), with: paths.iter().filter(|p| **p != l.path).cloned().collect(), password: String::new(), error: String::new(), fresh: true });
        return None;
    }
    let (certs, keys): (Vec<&Seen>, Vec<&Seen>) = (all.iter().filter(|s| s.cert.is_some()).collect(), all.iter().filter(|s| s.is_key()).collect());
    let at = |s: &Seen| s.path.display().to_string();
    match (&certs[..], &keys[..]) {
        // Chosen as they were, the reason stands under the boxes.
        ([c], [k]) => pick.draft = Some((at(c), at(k))),
        ([c], []) => pick.draft = Some((at(c), String::new())),
        ([], [k]) => pick.draft = Some((String::new(), at(k))),
        ([], []) => { let t = all.first().map(proof::advice).unwrap_or_default(); pick.say(true, t) }
        (_, []) => pick.say(true, "These are certificates without a key. Choose the key file, too: the certificate that belongs to it is found by itself."),
        _ => pick.say(true, "None of these certificates belongs to a key among these files. Choose the key that was made with your certificate."),
    }
    None
}
/// Where the text of it lies. One of bare bytes is written into the settings folder as text; the file itself stays as it is.
fn written(s: &Seen, own: &Path) -> Result<PathBuf, String> {
    if s.kind != Kind::Bytes { return Ok(s.path.clone()) }
    let (cert, t, mark) = proof::as_text(&s.path)?;
    keep(own, if cert { "cert" } else { "key" }, &mark, &t)
}
/// The pair is used from the settings folder: the files that were chosen may lie on a stick, or in Downloads. `None`: it is
/// there already, or it cannot be written, and then the files are used where they are.
fn adopt(p: &Pair, own: &Path) -> Option<Pair> {
    if Path::new(p.0.trim()).starts_with(own) && Path::new(p.1.trim()).starts_with(own) { return None }
    let (c, k, mark) = proof::copy(&p.0, &p.1)?;
    Some(text(&keep(own, "cert", &mark, &c).ok()?, &keep(own, "key", &mark, &k).ok()?))
}
/// Keep a certificate that Control4 just gave, with its key, and say how long it is good. The one in use before stays on the disk.
pub(crate) fn issued(cert: &str, key: &str, own: &Path) -> Result<(Pair, Facts), String> {
    let f = proof::facts(cert).ok_or("What Control4 sent is not a certificate.")?;
    let p = text(&keep(own, "cert", &f.print, cert.as_bytes())?, &keep(own, "key", &f.print, key.as_bytes())?);
    proof::check(&p.0, &p.1).map(|f| (p, f)).map_err(|b| b.text)
}
/// A new name for every certificate: the one in use is never written over.
fn keep(own: &Path, what: &str, mark: &str, t: &[u8]) -> Result<PathBuf, String> {
    let p = own.join(format!("dealer-{what}-{mark}.pem"));
    private(&p, t).map_err(|e| format!("The files could not be written into {}: {e}.", own.display()))?;
    Ok(p)
}
/// Asks for the password of a locked file, and makes the files out of it. Given back: what is chosen now.
fn unlock(ctx: &egui::Context, slot: &mut Option<Locked>) -> Option<Vec<PathBuf>> {
    let l = slot.as_mut()?;
    let (mut yes, mut enter, mut no) = (false, false, false);
    let open = dialog::show(ctx, "Open the locked file", 420.0, |ui| {
        ui.label(called(&l.file));
        let f = controls::password(ui, &mut l.password, "Password of this file", 0.0);
        if std::mem::take(&mut l.fresh) { f.request_focus() }
        if f.changed() { l.error.clear() }
        enter = f.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if !l.error.is_empty() { states::note(ui, Icon::Error, &l.error) }
        controls::hint(ui, "The certificate and its key are written into the settings folder of this program, for you alone. The password is used once and not kept.");
    }, |ui| {
        yes = button_with(ui, Icon::None, "Open", Tone::Primary, true, "").clicked();
        no = button_with(ui, Icon::None, "Cancel", Tone::Normal, true, "").clicked();
    });
    if yes || enter {
        let password = crate::desk::Secret(std::mem::take(&mut l.password));
        match opened(&l.file, &l.with, &password.0, &own()) {
            Ok(v) => { *slot = None; return Some(v) }
            Err(e) => { l.error = e; l.fresh = true }
        }
    } else if no || !open { *slot = None }
    None
}
/// The files out of a locked one, in `dir`, under a name of their own. Whether they are still good is said by the boxes, like
/// for a pair.
fn opened(file: &Path, with: &[PathBuf], password: &str, dir: &Path) -> Result<Vec<PathBuf>, String> {
    let all = std::fs::read(file).map_err(|e| format!("The file could not be read: {e}."))?;
    if proof::look(file).kind == Kind::LockedKey {
        let (t, mark) = proof::open_key(&all, password)?;
        let key = keep(dir, "key", &mark, &t)?;
        // Its certificate was chosen with it, lies beside it, or is in the same file.
        let near = seen(with.iter().cloned().chain([file.to_path_buf()]).chain(file.parent().into_iter().flat_map(list).filter(|p| likely(p, &ENDS))));
        return Ok(fit(&near, &[proof::look(&key)]).into_iter().map(|(c, _)| c.path).chain([key.clone()]).collect());
    }
    let o = proof::open_locked(&all, password)?;
    Ok(vec![keep(dir, "cert", &o.facts.print, &o.cert)?, keep(dir, "key", &o.facts.print, &o.key)?])
}
/// Writes a file that only this person can read.
pub(crate) fn private(p: &Path, t: &[u8]) -> std::io::Result<()> {
    if let Some(d) = p.parent() { std::fs::create_dir_all(d)? }
    let part = p.with_extension("part");
    let _ = std::fs::remove_file(&part);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    std::io::Write::write_all(&mut o.open(&part)?, t)?;
    std::fs::rename(&part, p)
}
/// Every certificate with its key and every locked file, in these folders and the ones in them: the one that is good longest
/// first. And what was seen that is not enough.
fn find(places: impl Iterator<Item = PathBuf>) -> (Vec<Find>, Vec<String>) {
    let hidden = |p: &Path| p.file_name().is_none_or(|n| n.to_string_lossy().starts_with('.'));
    let mut dirs: Vec<PathBuf> = vec![];
    for p in places { for d in list(&p).into_iter().filter(|d| d.is_dir() && !hidden(d)).chain([p.clone()]) { if !dirs.contains(&d) { dirs.push(d) } } }
    let (mut out, mut alone): (Vec<Find>, Vec<String>) = (vec![], vec![]);
    for d in dirs {
        let all = seen(list(&d).into_iter().filter(|p| likely(p, &ENDS) && p.is_file()));
        let two = fit(&all, &all);
        for s in &all {
            let part = two.iter().any(|(c, k)| c.path == s.path || k.path == s.path);
            // A key with a password is as good as a locked file where its certificate may lie beside it.
            if s.kind == Kind::Locked || s.kind == Kind::LockedKey && all.iter().any(|c| c.cert.is_some() && !two.iter().any(|t| t.0.path == c.path)) { out.push(Find::Locked(s.path.clone())) }
            else if !part && s.cert.is_some() { alone.push(format!("{} (a certificate without its key)", s.called())) }
            else if !part && s.is_key() { alone.push(format!("{} (a key{})", s.called(), if s.kind == Kind::LockedKey { " with a password" } else { " without its certificate" })) }
        }
        // The same one in two folders is one.
        for (c, k) in two { if let Some(f) = c.cert && !out.iter().any(|o| matches!(o, Find::Pair(_, _, x) if x.print == f.print)) { out.push(Find::Pair(c.path, k.path, f)) } }
    }
    out.sort_by_key(|f| { let (group, until) = match f { Find::Pair(_, _, f) if f.good() => (0, -f.until), Find::Locked(_) => (1, 0), Find::Pair(_, _, f) => (2, -f.until) }; (group, until, called(f.path())) });
    alone.truncate(4);
    (out, alone)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::proof::made::{Made, cert};
    fn dir() -> (tempfile::TempDir, PathBuf) { let d = tempfile::tempdir().unwrap(); let own = d.path().join("own"); (d, own) }
    fn put(d: &Path, n: &str, t: &[u8]) -> PathBuf { let p = n.split('/').fold(d.to_path_buf(), |p, s| p.join(s)); std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(&p, t).unwrap(); p }
    fn chosen(paths: &[&PathBuf], own: &Path) -> (Option<Pair>, Pick) { let mut p = Pick::default(); let v: Vec<PathBuf> = paths.iter().map(|p| (*p).clone()).collect(); (choose_in(&v, &Pair::default(), &mut p, own), p) }
    fn two(m: &Made, d: &Path, sub: &str) -> (PathBuf, PathBuf) { (put(d, &format!("{sub}/client-cert.pem"), &m.cert_pem()), put(d, &format!("{sub}/client-key.pem"), &m.key_pem())) }

    #[test]
    fn three_files_or_one_of_them_give_the_pair() {
        let (t, own) = dir();
        let (a, ca) = (cert("Made Up Dealer", -10, 800), cert("Made Up Issuer", -10, 4000));
        let (c, k) = two(&a, t.path(), "certs");
        let x = put(t.path(), "certs/cacert.pem", &ca.cert_pem());
        let want = Some(text(&c, &k));
        for v in [vec![&x, &k, &c], vec![&c], vec![&k], vec![&x, &k], vec![&c, &x]] { assert_eq!(chosen(&v, &own).0, want, "{v:?}") }
        assert_eq!(find([t.path().to_path_buf()].into_iter()).0, [Find::Pair(c, k, proof::look(&put(t.path(), "copy", &a.cert_pem())).cert.unwrap())], "found one folder further in, the issuer's file is not in the way");
        let one = put(t.path(), "one/both.pem", &[a.key_pem(), a.cert_pem()].concat());
        assert_eq!(chosen(&[&one], &own).0, Some(text(&one, &one)), "one file with both in it");
    }
    #[test]
    fn what_cannot_be_used_says_so_and_changes_nothing() {
        let (t, own) = dir();
        let d = t.path();
        let (zip, notes) = (put(d, "a/certs.zip", b"PK\x03\x04rest"), put(d, "a/notes.pem", b"hello"));
        for (f, w) in [(&zip, "Unpack it first"), (&notes, "has no certificate and no key")] { let (r, p) = chosen(&[f], &own); assert!(r.is_none() && p.wrong && p.draft.is_none() && p.said.contains(w), "{}", p.said) }
        // A key that belongs to another, one that is alone, and one that has ended: they stand in the boxes, not in use.
        let (a, b, old) = (cert("a", -10, 800), cert("b", -10, 800), cert("old", -400, -20));
        let (c, k) = (put(d, "b/cert.pem", &a.cert_pem()), put(d, "b/key.pem", &b.key_pem()));
        let (r, p) = chosen(&[&c, &k], &own);
        assert_eq!((r, p.draft), (None, Some(text(&c, &k))));
        let (r, p) = chosen(&[&c], &own);
        assert_eq!((r, p.draft), (None, Some((c.display().to_string(), String::new()))));
        let (c, k) = two(&old, d, "old");
        let (r, p) = chosen(&[&c, &k], &own);
        assert_eq!((r, p.draft), (None, Some(text(&c, &k))));
        assert!(!own.exists(), "nothing was written");
    }
    #[test]
    fn a_locked_file_never_writes_over_the_one_in_use() {
        let (t, own) = dir();
        let (a, b, old) = (cert("a", -10, 800), cert("b", -10, 800), cert("old", -400, -20));
        let first = opened(&put(t.path(), "a.p12", &a.p12("one", true)), &[], "one", &own).unwrap();
        let was = std::fs::read(&first[0]).unwrap();
        let second = opened(&put(t.path(), "b.pfx", &b.p12("two", false)), &[], "two", &own).unwrap();
        assert!(first != second && std::fs::read(&first[0]).unwrap() == was);
        assert!(proof::check(&first[0].display().to_string(), &first[1].display().to_string()).is_ok());
        let count = || std::fs::read_dir(&own).unwrap().count();
        assert_eq!(count(), 4);
        assert!(opened(&put(t.path(), "b.pfx", &b.p12("two", false)), &[], "three", &own).unwrap_err().contains("password"));
        assert_eq!(count(), 4, "refused: nothing written");
        // One that has ended is opened, and stands in the boxes with the day: not in use.
        let v = opened(&put(t.path(), "old.p12", &old.p12("x", false)), &[], "x", &own).unwrap();
        let (r, p) = chosen(&v.iter().collect::<Vec<_>>(), &own);
        assert!(r.is_none() && p.draft.is_some());
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&first[1]).unwrap().permissions()) & 0o777, 0o600);
        // A key with a password of its own, and its certificate beside it.
        let c = put(t.path(), "k/cert.pem", &a.cert_pem());
        let k = put(t.path(), "k/key.pem", &a.key.private_key_to_pem_pkcs8_passphrase(openssl::symm::Cipher::aes_256_cbc(), b"made up").unwrap());
        let (r, p) = chosen(&[&k], &own);
        assert!(r.is_none() && p.locked.is_some());
        let v = opened(&k, &[], "made up", &own).unwrap();
        assert_eq!(chosen(&v.iter().collect::<Vec<_>>(), &own).0, Some((c.display().to_string(), v[1].display().to_string())));
    }
    #[test]
    fn what_control4_gave_is_kept_and_checked() {
        let (_t, own) = dir();
        let (a, b) = (cert("Made Up Dealer", -1, 1095), cert("b", -1, 1095));
        let s = |v: Vec<u8>| String::from_utf8(v).unwrap();
        let ((c, k), f) = issued(&s(a.cert_pem().to_vec()), &s(a.key_pem().to_vec()), &own).unwrap();
        assert!(f.good() && proof::check(&c, &k).is_ok() && Path::new(&c).starts_with(&own));
        assert!(issued(&s(a.cert_pem().to_vec()), &s(b.key_pem().to_vec()), &own).is_err(), "a key of another");
        assert!(issued("hello", "hello", &own).is_err());
    }
    #[test]
    fn a_pair_is_kept_so_the_files_can_go() {
        let (t, own) = dir();
        let (a, ca) = (cert("Made Up Dealer", -10, 800), cert("Made Up Issuer", -10, 4000));
        let (c, k) = two(&a, t.path(), "stick");
        let p = adopt(&text(&c, &k), &own).unwrap();
        std::fs::remove_dir_all(t.path().join("stick")).unwrap();
        assert!(proof::check(&p.0, &p.1).is_ok());
        assert_eq!(adopt(&p, &own), None, "it is there already");
        // One file with the key and both certificates: the certificate file has no key in it.
        let one = put(t.path(), "one.pem", &[a.key_pem(), a.cert_pem(), ca.cert_pem()].concat());
        let p = adopt(&text(&one, &one), &own).unwrap();
        assert!(proof::check(&p.0, &p.1).is_ok() && !std::fs::read_to_string(&p.0).unwrap().contains("PRIVATE KEY"));
        assert_eq!(adopt(&(c.display().to_string(), k.display().to_string()), &own), None, "gone: nothing to keep");
    }
    #[test]
    fn a_key_with_a_password_beside_its_certificate_is_offered() {
        let (t, _) = dir();
        let a = cert("a", -10, 800);
        put(t.path(), "k/client-cert.pem", &a.cert_pem());
        let k = put(t.path(), "k/client-key.pem", &a.key.private_key_to_pem_pkcs8_passphrase(openssl::symm::Cipher::aes_256_cbc(), b"made up").unwrap());
        assert_eq!(find([t.path().to_path_buf()].into_iter()).0, [Find::Locked(k)]);
    }
    #[test]
    fn bare_bytes_are_written_as_text() {
        let (t, own) = dir();
        let a = cert("a", -10, 800);
        let c = put(t.path(), "good.cer", &a.cert.to_der().unwrap());
        let k = put(t.path(), "good.key", &a.key_pem());
        let (c, k) = (chosen(&[&c, &k], &own).0.unwrap(), k.display().to_string());
        assert!(c.0.ends_with(".pem") && c.1 == k && proof::check(&c.0, &c.1).is_ok());
    }
    #[test]
    fn looking_lists_all_there_is() {
        let (t, _) = dir();
        let (a, b, old, lone) = (cert("a", -10, 100), cert("b", -10, 800), cert("old", -400, -20), cert("lone", -10, 800));
        // Several pairs side by side in one folder, a locked file, and one whose key is not there.
        for (n, m) in [("a", &a), ("b", &b), ("old", &old)] { put(t.path(), &format!("x/{n}.pem"), &m.cert_pem()); put(t.path(), &format!("x/{n}.key.pem"), &m.key_pem()); }
        put(t.path(), "x/shop.p12", &a.p12("x", false));
        put(t.path(), "x/lone.pem", &lone.cert_pem());
        put(t.path(), "copy/b.pem", &b.cert_pem());
        put(t.path(), "copy/b.key", &b.key_pem());
        let (v, alone) = find([t.path().to_path_buf()].into_iter());
        assert_eq!(v.iter().map(|f| called(f.path())).collect::<Vec<_>>(), ["b.pem", "a.pem", "shop.p12", "old.pem"]);
        assert_eq!(alone, ["lone.pem (a certificate without its key)"]);
    }
    #[cfg(feature = "owner")]
    #[test]
    fn a_jailbreak_certificate_is_opened_with_no_password_typed() {
        let (t, own) = dir();
        // A good certificate locked with the jailbreak's own fixed password: opened on its own.
        let p = put(t.path(), "composer.p12", &cert("home", -10, 800).p12(JAILBREAK_PW, false));
        assert!(jailbreak_from(&[p], &own).is_some(), "the jailbreak's certificate opens without the person typing anything");
        // Passed over, never an error: another tool's password, an ended certificate, a file that is not there.
        let other = put(t.path(), "other.p12", &cert("x", -10, 800).p12("some other password", false));
        assert!(jailbreak_from(&[other], &own).is_none(), "a certificate locked with a different password is left alone");
        let ended = put(t.path(), "ended.p12", &cert("old", -400, -20).p12(JAILBREAK_PW, false));
        assert!(jailbreak_from(&[ended], &own).is_none(), "an ended certificate is not used");
        assert!(jailbreak_from(&[t.path().join("not-there.p12")], &own).is_none(), "a missing file is not an error");
    }
    // Live check against a real controller. Ignored by default (CI never runs it). Give it a
    // composer.p12 locked with the jailbreak's own password at JB_P12 and the controller at C4_HOST;
    // it proves the auto-detect opens that file AND the certificate it yields connects, read-only.
    //   JB_P12=/path/composer.p12 C4_HOST=<controller> cargo test -p ui-shell --features owner \
    //     -- --ignored --nocapture live_jailbreak_autodetect_connects
    #[cfg(feature = "owner")]
    #[test]
    #[ignore]
    fn live_jailbreak_autodetect_connects() {
        use area::c4_ctx::c4_core;
        let host = std::env::var("C4_HOST").expect("set C4_HOST to the controller");
        let p12 = PathBuf::from(std::env::var("JB_P12").expect("set JB_P12 to a jailbreak-password composer.p12"));
        let t = dir().0;
        let id = jailbreak_from(&[p12], &t.path().join("cfg")).expect("auto-detect opened the jailbreak-password certificate");
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let said = rt
            .block_on(async {
                let d = c4_core::Director::connect(&host, c4_core::DIRECTOR_PORT, &id).await?;
                let info = d.director_info().await?;
                c4_core::Result::Ok(c4_core::decode::director_info(&info.root))
            })
            .expect("connected to the controller with the auto-detected certificate");
        println!("LIVE OK: auto-detected jailbreak certificate connected to director '{}' (item {})", said.name, said.dev_id);
    }
}
