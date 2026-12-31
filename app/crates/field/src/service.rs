//! Everything behind the screen, and the ops an AI reaches. One [`Service`] for the program;
//! tests make their own on a folder and a server of theirs.
use crate::disk;
use crate::github::{Code, Github, Keychain, Notice, Poll, Release, Token, Trouble, good_repo, issue_page};
use crate::report::{Kind, Report, State, Store, now, version};
use crate::scrub::{Names, base_of};
use crate::update::{self, BUILT_IN, Versions};
use area::c4_ctx::{Args, c4_core::xml::Element};
use area::{AreaError, AreaResult, Ctx, OpInfo, Value, json};
use area::log::{Entry, Level, Source, log};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;

pub const KEY: &str = "field";
/// The public page of the program: downloads, new versions, notices, and problems that people tell of.
/// The homeowner edition is its own project, so it tracks its own repository for all of these.
#[cfg(not(feature = "owner"))]
pub const PUBLIC: &str = "spongebobmoviept-lab/RuthlessComposer";
#[cfg(feature = "owner")]
pub const PUBLIC: &str = "spongebobmoviept-lab/RuthlessComposerOwner";
pub const OPS: &[OpInfo] = &[
    OpInfo::read("status", "Problem reports, GitHub and updates at a glance: what is connected, what waits, which version runs. update has when new versions were last looked for (checked), the last look that failed with its reason (check_failed, null once one works) and when it looks again by itself (next_check); times in milliseconds since 1970"),
    OpInfo::read("reports", "Reports on this computer, newest first").args("{ limit?: number }"),
    OpInfo::read("report", "One report exactly as it is or will be sent: title, text and log, with every customer name taken out").args("{ id: string }"),
    OpInfo::write("report_prepare", "Make a report from a note and the last log lines, cleaned. Nothing is sent: look at it, then use report_send").args("{ note: string }"),
    OpInfo::write("report_send", "Send a prepared or waiting report to the private repository. Without internet it is sent later").args("{ id: string }"),
    OpInfo::write("report_public", "Get a report ready for the public page: gives the address of the form and the text to paste there. Nothing is sent; a person looks at it in the browser and presses Create").args("{ id: string }"),
    OpInfo::read("notices", "What the maker of the program tells everybody now, such as a known problem in this version"),
    OpInfo::write("news", "Look every hour for new versions and notices on the public page, or not").args("{ on: boolean }"),
    OpInfo::write("report_delete", "Delete a report from this computer. One that was sent stays on GitHub").args("{ id: string, confirm: true }"),
    OpInfo::write("auto", "Send crash reports by themselves, or not").args("{ on: boolean }"),
    OpInfo::write("hide_words", "Words that are taken out of every report, besides the names of the project. Replaces the list").args("{ words: string[] }"),
    OpInfo::read("learn_names", "Read the names of the open system again, so that they can be taken out of reports"),
    OpInfo::write("github_connect", "Start signing in to GitHub: gives a short code that a person types on github.com on any device"),
    OpInfo::write("github_cancel", "Stop a sign-in that was started"),
    OpInfo::read("github_repositories", "The private repositories the sign-in can open"),
    OpInfo::write("github_repository", "Choose the private repository for reports and updates. One that is not private is refused").args("{ name: \"owner/name\" }"),
    OpInfo::write("github_disconnect", "Forget the GitHub sign-in on this computer").args("{ confirm: true }"),
    OpInfo::write("update_check", "Look for a newer version: in the folder for updates, and in the private repository when it is connected"),
    OpInfo::write("update_folder", "Where new versions are put: a folder of this computer or of the network. Empty: the folder of the program. ready: get a new one ready by itself, so that the next start has it").args("{ folder?: string, ready?: boolean }"),
    OpInfo::write("update_install", "Download a newer, checksum-checked version and get it ready for the next start; the one before is kept. This does not restart the program: a person applies the ready version by restarting it").args("{ version: string }"),
    OpInfo::write("update_here", "This copy was started beside the installed one and gets no new version by itself: make it the installed one. A person does this, in Composer").person(),
    OpInfo::write("update_back", "Use the version before again from the next start").args("{ confirm: true }"),
    OpInfo::write("update_restart", "Close the program and start the version that is ready. Only a person does this, in Composer; an AI can get a version ready (update_install) but never restart the program").args("{ confirm: true }").person(),
];

/// For the tests: the client id of the GitHub registration is no secret, it is public by design.
const CLIENT: Option<&str> = option_env!("COMPOSER_GITHUB_CLIENT_ID");

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved { client_id: String, repo: String, login: String, no_auto: bool, checked: u64, /** Where new versions are put; empty: the folder of the program. */ folder: String, no_ready: bool, /** Do not look at the public page by itself. */ no_news: bool, /** Testers only: also offer pre-releases (test versions). No control on the page; set by hand or by the environment variable. */ tests: bool, /** What was told already: notices by number, the last new version, the last crash. */ told: Vec<u64>, told_version: String, told_failed: String, told_crash: String }

#[derive(Default)]
struct Now {
    saved: Saved,
    token: Option<Token>,
    /// The token was looked for in the keychain.
    looked: bool,
    /// It could not be put into the keychain: it lasts until the program closes.
    memory_only: bool,
    signing: Option<(Code, Instant)>,
    ended: bool,
    trouble: String,
    releases: Vec<Release>,
    /// From the public page: versions, and what the owner tells everybody.
    open: Vec<Release>,
    notices: Vec<Notice>,
    /// When the public page is looked at next.
    news: Option<Instant>,
    news_failed: u32,
    /// The last look for a new version that did not work: when, and why. Gone with the next one that does.
    missed: Option<(u64, String)>,
    /// The versions in the folder for updates, and one that could not be used: it is not tried again and again.
    here: Vec<Release>,
    spoiled: String,
    /// Downloading: version, bytes, all bytes.
    loading: Option<(String, u64, u64)>,
    retry: Option<Instant>,
    failures: u32,
    /// Updates were looked for since the program started.
    checked: Option<Instant>,
}

/// Something to tell the person, once.
#[derive(Clone, Debug, PartialEq)]
pub enum News { Notice(Notice), Crash(String), Version(String), /** This version was started and did not come up: the one before it runs again. */ Failed(String) }

pub struct Service {
    config: PathBuf,
    state: PathBuf,
    pub store: Store,
    pub versions: Versions,
    github: Github,
    keychain: Box<dyn Keychain>,
    /// The public page, if this program has one.
    public: OnceLock<String>,
    now: Mutex<Now>,
    names: Mutex<Names>,
    /// Only one upload and one download at a time.
    sending: Mutex<()>,
    installing: Mutex<()>,
    /// Restart to Update went through: this window closes, and the next one is starting already.
    pub leaving: AtomicBool,
    /// Goes up when something changed that is on screen.
    pub changes: AtomicU64,
    redraw: OnceLock<egui::Context>,
    bell: (Mutex<bool>, Condvar),
}

static SERVICE: OnceLock<Arc<Service>> = OnceLock::new();
/// The one of the program.
pub fn service() -> &'static Arc<Service> { SERVICE.get_or_init(|| Service::new(disk::config_dir(), disk::state_dir(), disk::app_dir(), Github::new(), Box::new(crate::github::System))) }

pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let s = service().clone();
    if !OPS.iter().any(|o| o.name == op) { return Err(AreaError::unknown_op(KEY, op)) }
    if op == "learn_names" { return s.learn(ctx).await }
    // The names as they are now, so that one that was just typed is known too.
    if op == "report_prepare" && ctx.is_connected() { let _ = s.learn(ctx).await; }
    let op = op.to_string();
    Handle::current().spawn_blocking(move || s.call(&op, args)).await.map_err(|_| AreaError::internal("This part of the program stopped. It is written down as a crash."))?
}

fn say(level: Level, op: &str, text: &str) { log().push(Entry::new(level, Source::App, op, text).area(KEY)); }
/// What GitHub and the folder have, each version once: the one in the folder needs no download.
fn both(n: &Now) -> Vec<Release> { let mut v = n.here.clone(); for r in n.releases.iter().chain(&n.open) { if !v.iter().any(|h| h.version == r.version) { v.push(r.clone()) } } v }
fn refuse<T>(s: impl Into<String>) -> Result<T, AreaError> { Err(AreaError::conflict(s.into())) }
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
fn from(t: Trouble) -> AreaError { match &t { Trouble::Offline(_) | Trouble::Wait(_) => AreaError::new(503, "offline", t.to_string()), _ => AreaError::conflict(t.to_string()) } }

impl Service {
    pub fn new(config: PathBuf, state: PathBuf, app: PathBuf, github: Github, keychain: Box<dyn Keychain>) -> Arc<Service> {
        let saved: Saved = std::fs::read(config.join("field.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let names = Names::load(&state.join("names.json"));
        Arc::new(Service { store: Store(state.join("reports")), versions: Versions(app), config, state, github, keychain, public: OnceLock::new(), now: Mutex::new(Now { saved, ..Now::default() }), names: Mutex::new(names), sending: Mutex::default(), installing: Mutex::default(), leaving: AtomicBool::new(false), changes: AtomicU64::new(1), redraw: OnceLock::new(), bell: (Mutex::new(false), Condvar::new()) })
    }
    /// The version that the next start brings, when it is a newer one.
    pub fn ready(&self) -> Option<String> {
        if self.versions.visiting() { return None }
        let c = self.versions.choice();
        (c.using != self.running() && update::newer(&[Release { version: c.using.clone(), ..Release::default() }], version()).len() == 1).then_some(c.using)
    }
    /// This program has a public page: new versions and notices are read there without signing in.
    pub fn open_to_all(&self, repo: &str) { let _ = self.public.set(repo.into()); }
    pub fn public(&self) -> Option<&str> { self.public.get().map(String::as_str) }
    /// The notices that matter to this version.
    pub fn notices(&self) -> Vec<Notice> { lock(&self.now).notices.iter().filter(|n| update::number(&n.fixed).is_none_or(|f| update::number(version()).is_none_or(|v| v < f))).cloned().collect() }
    /// The next thing to tell the person, each of them only once: a notice, a crash of the last time, a new version.
    /// An important notice comes again at the next start until it was answered with [`Service::heard`].
    /// `skip`: important ones that were shown since the start.
    pub fn news(&self, skip: &[u64]) -> Option<News> {
        if self.leaving.load(Ordering::Relaxed) { return None }
        self.public()?;
        if let Some(n) = self.notices().into_iter().find(|n| !skip.contains(&n.number) && !lock(&self.now).saved.told.contains(&n.number)) { return Some(News::Notice(n)) }
        let private = { let n = lock(&self.now); !n.saved.login.is_empty() && !n.saved.repo.is_empty() };
        if !private && let Some(r) = self.store.all().into_iter().find(|r| r.kind != Kind::Problem && r.state == State::Waiting) && lock(&self.now).saved.told_crash.as_str() < r.id.as_str() { return Some(News::Crash(r.id)) }
        // Somebody pressed Restart to Update and got the old version back: without a word that looks like nothing happened.
        let failed = if self.versions.visiting() { String::new() } else { self.versions.choice().failed };
        if !failed.is_empty() && lock(&self.now).saved.told_failed != failed { return Some(News::Failed(failed)) }
        if no_launcher().is_some() || self.ready().is_some() { return None }
        let n = lock(&self.now);
        let v = update::newer(&both(&n), version()).into_iter().find(|r| r.files.iter().any(|f| f.name == update::file_name(&r.version)))?;
        // One that did not start here is not offered again as if it was new. It stands on the page Updates, with what happened.
        (n.loading.is_none() && n.saved.told_version != v.version && self.versions.choice().failed != v.version).then_some(News::Version(v.version))
    }
    /// It was told, and is not told again.
    pub fn heard(&self, what: &News) {
        let mut n = lock(&self.now);
        match what {
            News::Notice(x) => { if !n.saved.told.contains(&x.number) { n.saved.told.push(x.number) } let extra = n.saved.told.len().saturating_sub(200); n.saved.told.drain(..extra); }
            News::Crash(id) => n.saved.told_crash = id.clone(),
            News::Version(v) => n.saved.told_version = v.clone(),
            News::Failed(v) => n.saved.told_failed = v.clone(),
        }
        let _ = self.save(&n);
    }
    /// Testers only: also offer pre-releases (test versions). On when the environment variable
    /// COMPOSER_TEST_VERSIONS is set to anything but 0/false/no, or when "tests": true is in the saved
    /// settings file. There is no control for this on the page, so ordinary users never see test versions.
    fn tests(&self) -> bool {
        if let Some(v) = std::env::var_os("COMPOSER_TEST_VERSIONS") {
            let v = v.to_string_lossy();
            if !v.is_empty() && v != "0" && !v.eq_ignore_ascii_case("false") && !v.eq_ignore_ascii_case("no") { return true }
        }
        lock(&self.now).saved.tests
    }
    /// Read the public page. `quiet`: by itself, so no internet is no trouble worth a word.
    fn read_public(&self) -> Result<(), Trouble> {
        let Some(repo) = self.public() else { return Ok(()) };
        let notices = self.github.notices(repo)?;
        let open = self.github.releases(None, repo, self.tests())?;
        let mut n = lock(&self.now);
        n.notices = notices;
        n.open = open;
        n.saved.checked = now();
        n.news_failed = 0;
        n.missed = None;
        n.news = Some(Instant::now() + Duration::from_secs(3600));
        let _ = self.save(&n);
        drop(n);
        self.changed();
        Ok(())
    }
    /// Look at the public page when it is time. That it failed is no message, because nobody asked: it stands on the page Updates.
    fn tick_public(&self) -> Option<Duration> {
        self.public()?;
        let due = { let n = lock(&self.now); if n.saved.no_news { return None } n.news.map_or(Duration::ZERO, |t| t.saturating_duration_since(Instant::now())) };
        if !due.is_zero() { return Some(due) }
        if let Err(t) = self.read_public() {
            let mut n = lock(&self.now);
            n.news_failed += 1;
            let why = t.to_string();
            let s = match t { Trouble::Wait(s) => s.max(60), _ => [60, 300, 900, 3600][(n.news_failed as usize - 1).min(3)] };
            n.news = Some(Instant::now() + Duration::from_secs(s));
            n.missed = Some((now(), why));
            drop(n);
            self.changed();
            return Some(Duration::from_secs(s))
        }
        Some(Duration::from_secs(3600))
    }
    /// The form of the public page, and the report for the clipboard. The person sees the text here
    /// before, and once more in the browser, where Create is pressed.
    fn public_form(&self, id: &str) -> AreaResult {
        let Some(repo) = self.public() else { return refuse("This program has no public page. Save the report as a file instead.") };
        let mut r = self.store.get(id).ok_or_else(|| AreaError::not_found("This report is not on the computer any more."))?;
        let ready = match &r.ready { Some(x) => x.clone(), None => r.clean(&lock(&self.names)).map_err(AreaError::conflict)? };
        let there = format!("`{}` in this repository", r.log_path());
        let page = issue_page(repo, &ready.title);
        // GitHub takes 65536 letters. The end of the log is what matters.
        let body = ready.body.replace(&there, "below");
        let mut log = ready.log.replace("```", "'''");
        let room = 60_000usize.saturating_sub(body.len()).max(2_000);
        if log.len() > room { let mut a = log.len() - room; while !log.is_char_boundary(a) { a += 1 } log = format!("(the beginning is left out)\n{}", &log[a..]) }
        let text = format!("{body}\n<details><summary>Log</summary>\n\n```\n{}\n```\n</details>\n", log.trim_end());
        r.ready = Some(ready);
        r.state = State::Opened;
        // Only the cleaned text is needed from here on.
        r.entries.clear(); r.message.clear(); r.note.clear();
        self.store.put(&r)?;
        Ok(json!({ "id": id, "page": page, "text": text }))
    }
    pub fn attach(&self, ctx: &egui::Context) { let _ = self.redraw.set(ctx.clone()); }
    fn changed(&self) { self.changes.fetch_add(1, Ordering::Relaxed); if let Some(c) = self.redraw.get() { c.request_repaint() } }
    fn save(&self, n: &Now) -> Result<(), AreaError> { disk::write_private(&self.config.join("field.json"), &serde_json::to_vec_pretty(&n.saved)?)?; Ok(()) }
    fn client(n: &Now) -> Option<String> { if !n.saved.client_id.is_empty() { Some(n.saved.client_id.clone()) } else { CLIENT.filter(|c| !c.is_empty()).map(str::to_string) } }

    // ------------------------------------------------------------ names

    /// Read every name of the open system. Only when all of it was read do reports carry text.
    pub async fn learn(&self, ctx: &Ctx) -> AreaResult {
        if !ctx.is_connected() { return refuse("No controller is connected. The names that were read before are still known.") }
        let items = ctx.items_fresh().await?;
        let mut found: Vec<(String, &'static str)> = items.flat.iter().filter(|i| i.item_type.as_deref() != Some("9")).map(|i| (i.name.clone(), base_of(i.item_type.as_deref().unwrap_or(""), i.driver.as_deref().unwrap_or("")))).collect();
        let d = ctx.director().await?;
        let mut missing: Vec<&str> = vec![];
        let agent = |file: &str| items.of_type(9).into_iter().find(|n| n.driver_file.as_deref().unwrap_or("").to_lowercase().contains(file)).map(|n| n.id);
        // A project without one of these agents has none of its names.
        match d.get_variables(true).await.and_then(|r| r.check()) { Ok(r) => collect(&r.root, "Variable", &mut found), Err(_) => missing.push("variables") }
        if let Some(id) = agent("agent_adv_lighting") { match d.get_scene_list(id).await.and_then(|r| r.check()) { Ok(r) => collect(&r.root, "Scene", &mut found), Err(_) => missing.push("scenes") } }
        if let Some(id) = agent("agent_timer") { match d.agent_request(id, "GetTimers", &[]).await.and_then(|r| r.check()) { Ok(r) => collect(&r.root, "Timer", &mut found), Err(_) => missing.push("timers") } }
        if agent("agent_scheduler").is_some() { match d.get_schedules().await.and_then(|r| r.check()) { Ok(r) => collect(&r.root, "Schedule", &mut found), Err(_) => missing.push("schedules") } }
        // Where the house is.
        let mut place = vec![];
        for id in items.flat.iter().filter(|i| i.item_type.as_deref() == Some("1")).filter_map(|i| i.id.parse().ok()) { match d.get_item(id).await.and_then(|r| r.check()) { Ok(r) => places(&r.root, &mut place), Err(_) => missing.push("project") } }
        let os = ctx.status()["director"]["version"].as_str().unwrap_or("").to_string();
        let count = found.len();
        self.know(found, place, &os, missing.is_empty())?;
        if !missing.is_empty() { return Err(AreaError::new(502, "names_missing", format!("Not every name could be read ({}). Until that works, reports carry no text of this system.", missing.join(", ")))) }
        Ok(json!({ "names": count }))
    }
    pub fn know(&self, found: Vec<(String, &'static str)>, places: Vec<String>, os: &str, all: bool) -> Result<(), AreaError> {
        let mut n = lock(&self.names);
        for (name, base) in found { if matches!(base, "Project" | "Site" | "Building") { n.add_customer(&name, base) } else { n.add(&name, base) } }
        for p in places { n.add_customer(&p, "Place") }
        n.controller = os.into();
        if all { n.learned = now() }
        n.save(&self.state.join("names.json"))?;
        Ok(())
    }

    // ------------------------------------------------------------ the ops

    pub fn call(&self, op: &str, args: Value) -> AreaResult {
        let args = Args::new(args);
        let sure = |what: &str| if args.bool_or("confirm", false)? { Ok(()) } else { Err(AreaError::bad_request(format!("{what} Call it again with confirm: true."))) };
        let r = match op {
            "status" => return Ok(self.status()),
            "reports" => return Ok(json!({ "reports": self.store.all().iter().take(args.i64_or("limit", 200)?.clamp(1, 1000) as usize).filter(|r| r.state != State::Draft).map(brief).collect::<Vec<_>>() })),
            "report" => return self.show(args.str("id")?),
            "report_prepare" => self.prepare(args.str("note")?),
            "report_send" => self.release(args.str("id")?),
            "report_public" => self.public_form(args.str("id")?),
            "notices" => return Ok(json!({ "notices": self.notices() })),
            "news" => { let on = args.bool("on")?; let mut n = lock(&self.now); n.saved.no_news = !on; n.news = None; self.save(&n)?; drop(n); self.ring(); Ok(json!({ "on": on })) }
            "report_delete" => { sure("The report is deleted from this computer.")?; let id = args.str("id")?; let _one = lock(&self.sending); if self.store.remove(id) { Ok(json!({ "deleted": id })) } else { Err(AreaError::not_found("This report is not on the computer any more.")) } }
            "auto" => { let on = args.bool("on")?; let mut n = lock(&self.now); n.saved.no_auto = !on; self.save(&n)?; drop(n); self.ring(); Ok(json!({ "on": on })) }
            "hide_words" => { let w: Vec<String> = args.parse_key("words")?; let mut n = lock(&self.names); n.set_hide(w); n.save(&self.state.join("names.json"))?; Ok(json!({ "words": n.hide })) }
            "github_connect" => self.connect(),
            "github_cancel" => { lock(&self.now).signing = None; Ok(json!({ "signing": false })) }
            "update_here" => { if let Some(why) = no_launcher() { return refuse(why) } self.versions.settle(self::version()).map_err(AreaError::internal)?; self.ring(); self.changed(); Ok(json!({ "installed": self::version() })) }
            "update_folder" => self.set_folder(args.opt_str("folder")?, args.opt_bool("ready")?),
            "github_repositories" => { let t = self.token().map_err(from)?; return Ok(json!({ "repositories": self.github.repositories(&t).map_err(|e| self.note(e))? })) }
            "github_repository" => self.choose(args.str("name")?.trim()),
            "github_disconnect" => { sure("The GitHub sign-in is forgotten on this computer; reports wait until it is connected again.")?; self.disconnect() }
            "update_check" => self.check(),
            "update_install" => self.install(args.str("version")?),
            "update_back" => { sure("The version before is used from the next start.")?; self.back() }
            "update_restart" => { sure("The program closes and starts again.")?; self.restart() }
            _ => Err(AreaError::unknown_op(KEY, op)),
        };
        self.changed();
        r
    }

    pub fn status(&self) -> Value {
        let all = self.store.all();
        let count = |f: &dyn Fn(&State) -> bool| all.iter().filter(|r| f(&r.state)).count();
        let names = lock(&self.names);
        let n = lock(&self.now);
        let connected = n.token.is_some() || !n.looked && !n.saved.login.is_empty();
        let state = if n.signing.is_some() { "signing" } else if n.ended { "ended" } else if connected { "connected" } else { "none" };
        let c = self.versions.choice();
        let newer = update::newer(&both(&n), version());
        json!({
            "github": { "state": state, "login": n.saved.login, "repository": n.saved.repo, "code": n.signing.as_ref().map(|(c, _)| json!({ "code": c.user, "page": c.page, "until": c.until })), "with_code": Self::client(&n).is_some(), "until_closed": n.memory_only },
            "public": self.public().unwrap_or(""), "news": !n.saved.no_news, "notices": n.notices.iter().filter(|x| update::number(&x.fixed).is_none_or(|f| update::number(version()).is_none_or(|v| v < f))).collect::<Vec<_>>(),
            "auto": !n.saved.no_auto, "trouble": n.trouble,
            "waiting": count(&|s| *s == State::Waiting), "held": count(&|s| matches!(s, State::Held { .. })),
            "hide": names.hide, "names": names.names.len(),
            "update": {
                "version": version(), "checked": n.saved.checked,
                // The last look that did not work, until one does, and when it is looked at again by itself.
                "check_failed": n.missed.as_ref().map(|(at, why)| json!({ "at": at, "why": why })),
                "next_check": if n.saved.no_news || self.public().is_none() { None } else { n.news.map(|t| now() + t.saturating_duration_since(Instant::now()).as_millis() as u64) },
                "newer": newer.iter().map(|r| json!({ "version": r.version, "title": r.title, "notes": r.notes, "date": r.date, "here": r.files.iter().any(|f| f.name == update::file_name(&r.version)) })).collect::<Vec<_>>(),
                "folder": self.folder(&n), "own_folder": !n.saved.folder.is_empty(), "by_itself": !n.saved.no_ready, "spoiled": n.spoiled,
                "loading": n.loading.as_ref().map(|(v, a, b)| json!({ "version": v, "done": a, "size": b })),
                "next": if self.versions.visiting() || c.using.is_empty() || c.using == self.running() { Value::Null } else { json!(if c.using == BUILT_IN { builtin() } else { c.using.clone() }) },
                "back": self.before().map(|b| if b == BUILT_IN { builtin() } else { b }), "failed": c.failed, "off": no_launcher(),
                "beside": self.versions.visiting(),
                "starter": if self.versions.visiting() { None } else { starter(&c) },
            },
        })
    }

    // ------------------------------------------------------------ reports

    fn prepare(&self, note: &str) -> AreaResult {
        if note.trim().is_empty() { return Err(AreaError::bad_request("Write what happened first.")) }
        for r in self.store.all() { if r.state == State::Draft { self.store.remove(&r.id); } }
        let names = lock(&self.names).clone();
        let mut r = Report::new(Kind::Problem, note, "", "", "").with_log();
        r.state = State::Draft;
        r.controller = names.controller.clone();
        r.ready = Some(r.clean(&names).map_err(AreaError::internal)?);
        self.store.put(&r)?;
        self.show(&r.id)
    }
    fn show(&self, id: &str) -> AreaResult {
        let r = self.store.get(id).ok_or_else(|| AreaError::not_found("This report is not on the computer any more."))?;
        let mut v = brief(&r);
        let ready = match &r.ready { Some(x) => Ok(x.clone()), None => r.clean(&lock(&self.names)) };
        match ready { Ok(x) => { v["title"] = json!(x.title); v["text"] = json!(x.body); v["log"] = json!(x.log); v["strict"] = json!(x.strict); v["log_file"] = json!(r.log_path()) } Err(e) => v["trouble"] = json!(e) }
        Ok(v)
    }
    /// The person has seen it and wants it sent.
    fn release(&self, id: &str) -> AreaResult {
        {
            let _one = lock(&self.sending);
            let mut r = self.store.get(id).ok_or_else(|| AreaError::not_found("This report is not on the computer any more."))?;
            if let State::Sent { .. } | State::Opened = r.state { return self.show(id) }
            r.state = State::Waiting;
            self.store.put(&r)?;
        }
        match self.send(id) { Ok(()) => {} Err(t) => { let e = self.note(t); say(Level::Info, "report", &format!("waits: {}", e.message)); } }
        self.ring();
        self.show(id)
    }
    /// Keep a crash and try to send it.
    pub fn keep_crash(&self, mut r: Report) -> std::io::Result<String> {
        if r.controller.is_empty() && r.connected > 0 { r.controller = lock(&self.names).controller.clone() }
        let id = { let _one = lock(&self.sending); self.store.add_crash(r)? };
        self.changed();
        self.ring();
        Ok(id)
    }
    /// Upload one report. Every step can be done twice without harm, so a broken connection never
    /// leaves two issues.
    fn send(&self, id: &str) -> Result<(), Trouble> {
        let _one = lock(&self.sending);
        let Some(mut r) = self.store.get(id) else { return Ok(()) };
        if r.state != State::Waiting { return Ok(()) }
        let t = self.token()?;
        let repo = lock(&self.now).saved.repo.clone();
        if repo.is_empty() { return Err(Trouble::Stop("Choose the private repository first.".into())) }
        self.github.must_be_private(&t, &repo)?;
        // What a person has seen is sent as it was shown. A crash is cleaned now, with every name known by now.
        let ready = match &r.ready { Some(x) => x.clone(), None => match r.clean(&lock(&self.names)) {
            Ok(x) => x,
            Err(why) => { say(Level::Error, "report", &why); r.state = State::Held { why }; let _ = self.store.put(&r); self.changed(); return Ok(()) }
        } };
        let again = r.tried;
        r.tried = true;
        let _ = self.store.put(&r);
        let own = format!("report:{}", r.id);
        let label = if r.kind == Kind::Problem { "problem".to_string() } else { format!("crash-{}", r.signature) };
        let there = if again || r.kind != Kind::Problem { self.github.issues(&t, &repo, &label)? } else { vec![] };
        let done = there.iter().find(|(_, _, b)| b.contains(&own));
        let (issue, url) = if let Some((n, u, _)) = done { (*n, u.clone()) } else {
            self.github.put_file(&t, &repo, &r.log_path(), &ready.log)?;
            match there.first().filter(|_| r.kind != Kind::Problem) {
                Some((n, u, body)) => { self.github.change_issue(&t, &repo, *n, &counted(body, &r))?; (*n, u.clone()) }
                None => {
                    let body = if r.kind == Kind::Problem { ready.body.clone() } else { counted(&ready.body, &r) };
                    let labels: Vec<&str> = if r.kind == Kind::Problem { vec!["problem"] } else { vec!["crash", &label] };
                    self.github.new_issue(&t, &repo, &ready.title, &body, &labels)?
                }
            }
        };
        r.ready = Some(ready);
        r.state = State::Sent { issue, url };
        // It is on GitHub now; the lines with the real names are not needed any more.
        r.entries.clear();
        r.message.clear();
        r.note.clear();
        self.store.put(&r).map_err(|e| Trouble::Stop(format!("The report was sent, but could not be marked as sent: {e}")))?;
        say(Level::Info, "report", &format!("sent as issue {issue}"));
        self.changed();
        Ok(())
    }
    /// What went wrong, for the status line. The way on is decided here too.
    fn note(&self, t: Trouble) -> AreaError {
        let mut n = lock(&self.now);
        n.trouble = t.to_string();
        if t == Trouble::SignIn { n.ended = true; n.token = None; n.looked = true }
        drop(n);
        self.changed();
        from(t)
    }

    // ------------------------------------------------------------ GitHub

    fn token(&self) -> Result<Token, Trouble> {
        let mut n = lock(&self.now);
        if n.token.is_none() && !n.looked {
            n.looked = true;
            if !n.saved.login.is_empty() { match self.keychain.get() { Ok(t) => { n.ended = t.is_none(); n.token = t } Err(_) => { (n.looked, n.ended) = (false, true); return Err(Trouble::Stop("The keychain of this computer is locked or missing, so the GitHub sign-in cannot be read. Unlock it, or connect GitHub again.".into())) } } }
        }
        let Some(t) = n.token.clone() else { return Err(if n.ended { Trouble::SignIn } else { Trouble::Stop("Connect GitHub first.".into()) }) };
        if t.until == 0 || t.until > now() / 1000 + 300 { return Ok(t) }
        let (Some(c), false) = (Self::client(&n), t.refresh.is_empty()) else { return if t.until > now() / 1000 { Ok(t) } else { Err(Trouble::SignIn) } };
        // Held while asking: a renewal key works only once.
        let new = self.github.renew(&c, &t.refresh)?;
        n.memory_only = self.keychain.set(&new).is_err();
        n.token = Some(new.clone());
        Ok(new)
    }
    fn connect(&self) -> AreaResult {
        let Some(c) = Self::client(&lock(&self.now)) else { return refuse("This build has no GitHub registration, so signing in with a code is not possible. Use a key for one repository instead.") };
        let code = self.github.start(&c).map_err(from)?;
        let v = json!({ "code": code.user, "page": code.page, "until": code.until });
        let mut n = lock(&self.now);
        let first = Instant::now() + Duration::from_secs(code.every);
        n.signing = Some((code, first));
        n.trouble.clear();
        drop(n);
        self.ring();
        Ok(v)
    }
    /// A key typed by the person. Not an op: it must never pass through an AI or the log.
    pub fn connect_with_key(&self, key: &str) -> Result<String, String> { self.signed_in(Token { token: key.trim().into(), refresh: String::new(), until: 0 }).map_err(|t| if t == Trouble::SignIn { "GitHub does not know this key.".into() } else { t.to_string() }) }
    fn signed_in(&self, t: Token) -> Result<String, Trouble> {
        let who = self.github.who(&t)?;
        let mut n = lock(&self.now);
        n.memory_only = self.keychain.set(&t).is_err();
        (n.token, n.looked, n.ended, n.signing) = (Some(t), true, false, None);
        if n.saved.login != who { n.saved.repo.clear(); n.releases.clear() }
        n.saved.login = who.clone();
        n.trouble.clear();
        let _ = self.save(&n);
        drop(n);
        say(Level::Info, "github", "connected");
        self.changed();
        self.ring();
        Ok(who)
    }
    fn choose(&self, name: &str) -> AreaResult {
        if !good_repo(name) { return Err(AreaError::bad_request("Type the repository as owner/name.")) }
        let t = self.token().map_err(from)?;
        self.github.must_be_private(&t, name).map_err(|e| self.note(e))?;
        let mut n = lock(&self.now);
        n.saved.repo = name.into();
        (n.saved.checked, n.checked) = (0, None);
        n.releases.clear();
        n.trouble.clear();
        self.save(&n)?;
        drop(n);
        self.ring();
        Ok(json!({ "repository": name, "private": true }))
    }
    fn disconnect(&self) -> AreaResult {
        let gone = self.keychain.clear();
        let mut n = lock(&self.now);
        let was_memory = n.memory_only;
        (n.token, n.looked, n.ended, n.signing, n.memory_only) = (None, true, false, None, false);
        (n.saved.login, n.saved.repo) = Default::default();
        n.releases.clear();
        n.trouble.clear();
        self.save(&n)?;
        if gone.is_err() && !was_memory { return refuse("The program has forgotten the sign-in, but the keychain of this computer did not answer. Remove the entry \"c4composer\" there.") }
        Ok(json!({ "connected": false }))
    }

    // ------------------------------------------------------------ updates

    fn folder(&self, n: &Now) -> PathBuf { if n.saved.folder.is_empty() { self.versions.0.join("new") } else { PathBuf::from(&n.saved.folder) } }
    fn set_folder(&self, folder: Option<&str>, ready: Option<bool>) -> AreaResult {
        let mut n = lock(&self.now);
        if let Some(f) = folder.map(str::trim) {
            if !f.is_empty() && !std::path::Path::new(f).is_dir() { return Err(AreaError::bad_request(format!("There is no folder {f}, or it cannot be opened from here."))) }
            n.saved.folder = f.into();
        }
        if let Some(r) = ready { n.saved.no_ready = !r }
        self.save(&n)?;
        n.here = update::in_folder(&self.folder(&n));
        n.spoiled.clear();
        let r = json!({ "folder": self.folder(&n), "by_itself": !n.saved.no_ready });
        drop(n);
        self.ring();
        Ok(r)
    }
    /// Look in the folder, and get a newer version ready next to this one. The running program is never touched:
    /// the next start has it, on trial like any other.
    pub fn look_here(&self) {
        let folder = self.folder(&lock(&self.now));
        let found = update::in_folder(&folder);
        let new = {
            let mut n = lock(&self.now);
            let new = update::newer(&found, version()).into_iter().next().map(|r| r.version);
            let changed = n.here.len() != found.len() || n.here.iter().zip(&found).any(|(a, b)| a.version != b.version);
            n.here = found;
            if changed { n.spoiled.clear(); drop(n); self.changed(); n = lock(&self.now) }
            new.filter(|v| !n.saved.no_ready && n.spoiled != *v)
        };
        let Some(v) = new else { return };
        let c = self.versions.choice();
        // Ready already; it was tried and did not start; or the person went back from it.
        if no_launcher().is_some() || self.versions.visiting() || [&c.using, &c.failed, &c.back].contains(&&v) { return }
        if let Err(e) = self.install(&v) { say(Level::Error, "update", &e.message); lock(&self.now).spoiled = v }
        self.changed();
    }
    fn check(&self) -> AreaResult {
        let r = self.check_now();
        if let Err(e) = &r { lock(&self.now).missed = Some((now(), e.message.clone())); self.changed() }
        r
    }
    fn check_now(&self) -> AreaResult {
        self.look_here();
        let connected = { let n = lock(&self.now); !n.saved.repo.is_empty() && !n.saved.login.is_empty() };
        let all = if connected {
            let t = self.token().map_err(from)?;
            let repo = lock(&self.now).saved.repo.clone();
            self.github.must_be_private(&t, &repo).map_err(|e| self.note(e))?;
            self.github.releases(Some(&t), &repo, self.tests()).map_err(|e| self.note(e))?
        } else { vec![] };
        // Somebody asked, so it is said when it does not work.
        self.read_public().map_err(from)?;
        let mut n = lock(&self.now);
        n.releases = all;
        let new = update::newer(&both(&n), version());
        n.saved.checked = now();
        n.checked = Some(Instant::now());
        n.missed = None;
        n.trouble.clear();
        self.save(&n)?;
        Ok(json!({ "version": version(), "newer": new.iter().map(|r| json!({ "version": r.version, "title": r.title, "notes": r.notes, "date": r.date })).collect::<Vec<_>>() }))
    }
    fn install(&self, v: &str) -> AreaResult {
        if let Some(why) = no_launcher() { return refuse(why) }
        let Ok(_one) = self.installing.try_lock() else { return refuse("An update is being installed already.") };
        let r = self.install_now(v);
        lock(&self.now).loading = None;
        r
    }
    fn install_now(&self, v: &str) -> AreaResult {
        let here = update::newer(&update::in_folder(&self.folder(&lock(&self.now))), version()).into_iter().find(|r| r.version == v);
        if let Some(f) = here.as_ref().and_then(|r| r.files.first()) {
            // Copied first: what is checked is what is unpacked, whatever happens in the folder meanwhile.
            let part = self.versions.0.join("download.part");
            std::fs::create_dir_all(&self.versions.0)?;
            lock(&self.now).loading = Some((v.into(), 0, f.size));
            self.changed();
            let r = (|| {
                std::fs::copy(&f.url, &part)?;
                if update::sha256(&part)? != f.digest { return refuse(format!("The file of version {v} in the folder for updates is damaged (the checksums differ). It was not installed.")) }
                self.versions.unpack(&part, v).map_err(AreaError::conflict)?;
                self.versions.switch(v, &self.running(), &builtin(), true).map_err(AreaError::conflict)
            })();
            let _ = std::fs::remove_file(&part);
            r?;
            say(Level::Info, "update", &format!("version {v} is ready for the next start"));
            return Ok(json!({ "version": v, "kept": version(), "next_start": true }));
        }
        // Read again: the list on screen may be old, and the files are only in a fresh one. The private repository first.
        let (repo, private) = { let n = lock(&self.now); (n.saved.repo.clone(), !n.saved.repo.is_empty() && !n.saved.login.is_empty() && !n.ended) };
        let mut t = None;
        let mut found = None;
        if private || self.public().is_none() {
            let key = self.token().map_err(from)?;
            let all = self.github.releases(Some(&key), &repo, self.tests()).map_err(|e| self.note(e))?;
            found = update::newer(&all, version()).into_iter().find(|r| r.version == v);
            t = Some(key);
        }
        if let Some(rel) = found { return self.load(v, &rel, t.as_ref()).map_err(|e| e.0) }
        let Some(p) = self.public() else { return Err(AreaError::not_found(format!("There is no newer version {v} in the repository."))) };
        let at_the_page = |mut r: Release| { r.files = r.files.iter().map(|f| self.github.direct(p, &r, f).unwrap_or_else(|| f.clone())).collect(); r };
        // The version is known since the last look: its files are taken as they were listed then, without asking for the list again.
        let seen = lock(&self.now).open.iter().find(|r| r.version == v && update::newer(std::slice::from_ref(r), version()).len() == 1).cloned();
        let first = match seen { Some(r) => match self.load(v, &at_the_page(r), None) { Ok(done) => return Ok(done), Err((e, false)) => return Err(e), Err((e, true)) => Some(e) }, None => None };
        // It may be another file by now, or gone: the list is read again.
        let all = match (self.github.releases(None, p, self.tests()), first) { (Ok(all), _) => all, (Err(_), Some(e)) => return Err(e), (Err(t), None) => return Err(from(t)) };
        let Some(rel) = update::newer(&all, version()).into_iter().find(|r| r.version == v) else { return Err(AreaError::not_found(format!("There is no newer version {v} in the repository."))) };
        self.load(v, &at_the_page(rel), None).map_err(|e| e.0)
    }
    /// Download a version, check it, and get it ready. True with what went wrong: a fresh list of its files could help.
    fn load(&self, v: &str, rel: &Release, t: Option<&Token>) -> Result<Value, (AreaError, bool)> {
        let no = |s: String| (AreaError::conflict(s), false);
        let name = update::file_name(v);
        let find = |n: &str| rel.files.iter().find(|f| f.name == n).cloned();
        let file = find(&name).ok_or_else(|| no(format!("Version {v} has no file for this computer ({}).", update::platform())))?;
        let list = find(update::SUMS).ok_or_else(|| no(format!("Version {v} has no list of checksums, so it cannot be checked. It was not installed.")))?;
        let mut sums = Vec::new();
        self.github.download(t, &list, |b| if sums.len() > 1 << 20 { Err(std::io::Error::other("too long")) } else { sums.extend_from_slice(b); Ok(()) }).map_err(|t| (from(t), true))?;
        let want = update::sum_of(&String::from_utf8_lossy(&sums), &name).ok_or_else(|| no(format!("The checksum of version {v} is missing. It was not installed.")))?;
        let part = self.versions.0.join("download.part");
        std::fs::create_dir_all(&self.versions.0).map_err(|e| (e.into(), false))?;
        lock(&self.now).loading = Some((v.into(), 0, file.size));
        self.changed();
        let mut again = false;
        let r = (|| {
            use std::io::Write;
            let mut f = std::fs::File::create(&part)?;
            let (mut got, mut shown) = (0u64, Instant::now());
            self.github.download(t, &file, |b| {
                f.write_all(b)?;
                got += b.len() as u64;
                if shown.elapsed() > Duration::from_millis(150) { shown = Instant::now(); if let Some(l) = &mut lock(&self.now).loading { l.1 = got } self.changed() }
                Ok(())
            }).map_err(|t| { again = true; from(t) })?;
            f.sync_all()?;
            let have = update::sha256(&part)?;
            if have != want || !file.digest.is_empty() && file.digest != have { again = true; return refuse("The file that came is not the one that was released (the checksums differ). It was not installed.") }
            self.versions.unpack(&part, v).map_err(AreaError::conflict)?;
            self.versions.switch(v, &self.running(), &builtin(), true).map_err(AreaError::conflict)
        })();
        let _ = std::fs::remove_file(&part);
        r.map_err(|e| (e, again))?;
        say(Level::Info, "update", &format!("version {v} is ready for the next start"));
        Ok(json!({ "version": v, "kept": version(), "next_start": true }))
    }
    /// The version this process is, as the launcher calls it.
    fn running(&self) -> String { if std::env::var("COMPOSER_RUNS").is_ok_and(|r| r != BUILT_IN) { version().into() } else { BUILT_IN.into() } }
    /// What "go back" would give.
    fn before(&self) -> Option<String> {
        if self.versions.visiting() { return None }
        let c = self.versions.choice();
        // An update was installed but not started yet: going back means staying with this one.
        let b = if !c.using.is_empty() && c.using != self.running() { self.running() } else { c.back };
        (!b.is_empty() && no_launcher().is_none() && self.versions.has(&b) && (b != self.running() || c.using != b)).then_some(b)
    }
    fn back(&self) -> AreaResult {
        if let Some(why) = no_launcher() { return refuse(why) }
        let Some(b) = self.before() else { return refuse("There is no version before this one on the computer.") };
        let from_ = self.versions.choice().using;
        self.versions.switch(&b, if from_.is_empty() { BUILT_IN } else { &from_ }, &builtin(), false).map_err(AreaError::conflict)?;
        Ok(json!({ "version": if b == BUILT_IN { builtin() } else { b }, "next_start": true }))
    }
    fn restart(&self) -> AreaResult {
        let (Some(l), Some(c)) = (std::env::var_os("COMPOSER_LAUNCHER"), self.redraw.get()) else { return refuse(no_launcher().unwrap_or("Close the window and start the program again.")) };
        let left = area::c4_ctx::work::now();
        if !left.is_empty() { return refuse(&format!("Not finished yet: {}. Restart when it is done. The new version also starts by itself the next time.", left.join(", "))) }
        start_again(std::path::Path::new(&l)).map_err(|e| AreaError::internal(format!("The program could not be started again: {e}. Nothing was closed.")))?;
        // What there is to tell from here on is for the window that comes, not for the one that goes.
        self.leaving.store(true, Ordering::Relaxed);
        // The new one is on its way: closing asks nothing more (`ui_shell::SURE`).
        c.data_mut(|d| { d.insert_temp(egui::Id::unique("shell.sure_to_close"), true); });
        c.send_viewport_cmd(egui::ViewportCommand::Close);
        c.request_repaint();
        Ok(json!({ "restarting": true }))
    }

    // ------------------------------------------------------------ in the background

    /// Something is to be done: wake the worker.
    pub fn ring(&self) { lock(&self.now).retry = None; *self.bell.0.lock().unwrap_or_else(|e| e.into_inner()) = true; self.bell.1.notify_all() }
    /// Do what is due. Says how long nothing is due after that.
    pub fn tick(&self) -> Duration {
        const LONG: Duration = Duration::from_secs(3600);
        let mut next = LONG;
        if let Some(d) = self.tick_sign_in() { next = next.min(d) }
        self.look_here();
        if let Some(d) = self.tick_public() { next = next.min(d) }
        next = next.min(Duration::from_secs(60));
        let (ready, auto, waits) = { let n = lock(&self.now); let on = !n.saved.repo.is_empty() && !n.saved.login.is_empty() && !n.ended; (on, !n.saved.no_auto, n.retry.map(|t| t.saturating_duration_since(Instant::now())).filter(|d| !d.is_zero())) };
        // Say early that the sign-in cannot be read, not first when something has to be sent.
        if !ready || !lock(&self.now).looked && self.token().is_err_and(|t| { self.note(t); true }) { return next }
        if let Some(d) = waits { return next.min(d) }
        let mut result = Ok(());
        for r in self.store.all().into_iter().rev().filter(|r| r.state == State::Waiting && (auto || r.kind == Kind::Problem)) { result = self.send(&r.id); if result.is_err() { break } }
        let old = lock(&self.now).checked.is_none_or(|t| t.elapsed() > Duration::from_secs(86_400));
        if result.is_ok() && old { result = match self.check() { Err(e) if e.code == "offline" => Err(Trouble::Offline(e.message)), Err(_) => { lock(&self.now).checked = Some(Instant::now()); Ok(()) } Ok(_) => { self.changed(); Ok(()) } } }
        match result {
            Ok(()) => { let mut n = lock(&self.now); n.failures = 0; n.retry = None; if !n.trouble.is_empty() { n.trouble.clear(); drop(n); self.changed() } }
            Err(t) => {
                let wait = { let mut n = lock(&self.now); n.failures += 1; let s = match &t { Trouble::Wait(s) => *s, Trouble::Offline(_) => [30, 60, 300, 900][(n.failures as usize - 1).min(3)], _ => 3600 }; n.retry = Some(Instant::now() + Duration::from_secs(s)); Duration::from_secs(s) };
                let _ = self.note(t);
                next = next.min(wait);
            }
        }
        next
    }
    fn tick_sign_in(&self) -> Option<Duration> {
        let (code, client) = { let n = lock(&self.now); let (c, at) = n.signing.as_ref()?; let left = at.saturating_duration_since(Instant::now()); if !left.is_zero() { return Some(left) } (c.clone(), Self::client(&n)?) };
        let r = if now() / 1000 > code.until { Err(Trouble::Stop("The code has run out. Start again to get a new one.".into())) } else { self.github.poll(&client, &code.device) };
        // Cancelled or started again while GitHub was asked: that answer is for nobody.
        if lock(&self.now).signing.as_ref().is_none_or(|(c, _)| c.device != code.device) { return None }
        let again = |extra: u64| { let d = Duration::from_secs(code.every + extra); if let Some((c, at)) = &mut lock(&self.now).signing { c.every += extra; *at = Instant::now() + d } Some(d) };
        match r {
            Ok(Poll::NotYet) | Err(Trouble::Offline(_)) | Err(Trouble::Wait(_)) => again(0),
            Ok(Poll::Slower) => again(5),
            Ok(Poll::Done(t)) => { if let Err(e) = self.signed_in(t) { lock(&self.now).signing = None; self.note(e); } None }
            Err(e) => { lock(&self.now).signing = None; self.note(e); None }
        }
    }
    /// The worker of the program. Sleeps until something is due.
    pub fn work(self: Arc<Self>) {
        self.store.tidy();
        loop {
            let d = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.tick())).unwrap_or(Duration::from_secs(3600));
            let mut rung = self.bell.0.lock().unwrap_or_else(|e| e.into_inner());
            if !*rung { rung = self.bell.1.wait_timeout(rung, d.max(Duration::from_millis(200))).unwrap_or_else(|e| e.into_inner()).0 }
            *rung = false;
        }
    }
}

/// The app a launcher lies in on a Mac: `<app>/Contents/MacOS/composer`.
fn bundle(launcher: &std::path::Path) -> Option<&std::path::Path> {
    let macos = launcher.parent().filter(|d| d.ends_with("Contents/MacOS"))?;
    macos.parent()?.parent().filter(|a| a.extension().is_some_and(|e| e == "app"))
}
fn start_again(launcher: &std::path::Path) -> std::io::Result<()> {
    // Started by its file alone, a Mac does not know that Composer runs, and the next click on it opens a second one.
    if cfg!(target_os = "macos") && let Some(app) = bundle(launcher) {
        let mut c = std::process::Command::new("/usr/bin/open");
        c.arg("-n").arg(app).args(["--env", "COMPOSER_AFTER=1"]).stdin(std::process::Stdio::null());
        // It would start with the usual folders, whatever this one was started with.
        for k in ["HOME", "COMPOSER_CONFIG", "C4COMPOSER_CONFIG_DIR", "COMPOSER_SOCKET", "COMPOSER_TEST_VERSIONS", "XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_STATE_HOME"] {
            if let Some(v) = std::env::var_os(k) { let mut s = std::ffi::OsString::from(format!("{k}=")); s.push(v); c.arg("--env").arg(s); }
        }
        // It ends as soon as the app was started. An older macOS may not know `--env`: then the way it always was.
        if c.status().is_ok_and(|s| s.success()) { return Ok(()) }
    }
    // `composer::only_one`: the new one waits until this window is gone.
    std::process::Command::new(launcher).env("COMPOSER_AFTER", "1").stdin(std::process::Stdio::null()).spawn().map(|_| ())
}
#[test]
fn the_app_around_a_launcher() {
    use std::path::Path;
    assert_eq!(bundle(Path::new("/Applications/Composer.app/Contents/MacOS/composer")), Some(Path::new("/Applications/Composer.app")));
    for no in ["/usr/bin/composer", "/home/a/composer-0.2.30/composer", "/tmp/Contents/MacOS/composer"] { assert_eq!(bundle(Path::new(no)), None, "{no}") }
}
/// Why this copy cannot be updated, if so.
fn no_launcher() -> Option<&'static str> { if std::env::var_os("COMPOSER_LAUNCHER").is_some() { None } else { Some("This copy was started without its launcher, so it cannot be replaced. Install the packaged program to get updates.") } }
/// The small program that starts this one came with the package and is not replaced by an update. From 0.2.28 on it hands over to the
/// one of the update; what a person has to know is where that does not work.
fn starter(c: &update::Choice) -> Option<String> {
    let updated = std::env::var("COMPOSER_RUNS").is_ok_and(|r| r != BUILT_IN);
    if no_launcher().is_some() || !updated { return None }
    if std::env::var_os("COMPOSER_LAUNCHER_HANDS_OVER").is_none() { return Some(format!("The program is version {}, but the small file that starts it is still the one of the package you installed ({}). An update does not replace that file. It works; to get the new one as well, install the package of this version by hand once.", version(), builtin())) }
    c.launcher.starts_with(&format!("{} bad ", version())).then(|| format!("The starter that came with version {} did not work here, so the one of the package you installed ({}) starts the program, as before.", version(), builtin()))
}
fn builtin() -> String { std::env::var("COMPOSER_BUILT_IN").unwrap_or_else(|_| version().into()) }

fn brief(r: &Report) -> Value {
    let (state, why, url, issue) = match &r.state { State::Draft => ("draft", None, None, None), State::Opened => ("opened", None, None, None), State::Waiting => ("waiting", None, None, None), State::Sent { issue, url } => ("sent", None, Some(url.clone()), Some(*issue)), State::Held { why } => ("held", Some(why.clone()), None, None) };
    json!({ "id": r.id, "ms": r.ms, "kind": r.kind, "kind_name": r.kind.name(), "title": r.ready.as_ref().map(|x| x.title.clone()).unwrap_or_else(|| if r.kind == Kind::Problem { r.note.lines().next().unwrap_or("").into() } else if r.place.is_empty() { r.kind.name().into() } else { format!("{} at {}", r.kind.name(), r.place) }), "count": r.count, "state": state, "why": why, "url": url, "issue": issue })
}
/// The text of the issue with this report added to its count.
fn counted(body: &str, r: &Report) -> String {
    static HEAD: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(?s)^Seen (\d+) times?\. [^\n]*\n<!-- seen ([^\n]*) -->\n\n").unwrap());
    let (n, ids, rest) = match HEAD.captures(body) { Some(c) => (c[1].parse::<u32>().unwrap_or(1), c[2].to_string(), &body[c[0].len()..]), None => (if body.contains(&format!("report:{}", r.id)) { 0 } else { 1 }, String::new(), body) };
    let at = chrono::DateTime::from_timestamp_millis(r.ms as i64).unwrap_or_default();
    let n = n + r.count;
    // The last hundred are enough to notice one that was sent twice.
    let mut ids: Vec<String> = ids.split(' ').filter(|s| !s.is_empty()).map(str::to_string).collect();
    ids.push(format!("report:{}", r.id));
    if ids.len() > 100 { ids.drain(..ids.len() - 100); }
    format!("Seen {n} time{}. Last on {} UTC with version {} on {}.\n<!-- seen {} -->\n\n{rest}", if n == 1 { "" } else { "s" }, at.format("%Y-%m-%d %H:%M"), r.app, r.computer, ids.join(" "))
}
/// Every name in an answer of the controller, wherever it stands.
fn collect(root: &Element, base: &'static str, out: &mut Vec<(String, &'static str)>) {
    let is_name = |k: &str| { let k = k.to_lowercase(); k.contains("name") || k == "description" || k == "label" };
    let mut put = |s: &str, base: &'static str| if !s.trim().is_empty() && s.len() < 200 { out.push((s.trim().to_string(), base)) };
    for e in root.descendants() {
        if is_name(&e.name) { put(&e.text, base) }
        for (k, v) in &e.attrs { if is_name(k) { put(v, base) } }
        // A variable of text may hold anything somebody typed.
        if base == "Variable" && e.name == "variable" && e.text.chars().filter(|c| c.is_alphabetic()).count() > 3 { put(&e.text, "Text") }
    }
}
fn places(root: &Element, out: &mut Vec<String>) {
    for e in root.descendants() {
        let k = e.name.to_lowercase();
        if ["city", "address", "owner", "customer", "dealer", "email", "phone", "zip", "street", "notes", "contact"].iter().any(|w| k.contains(w)) && (3..300).contains(&e.text.trim().len()) { out.push(e.text.trim().to_string()) }
    }
}

/// For the screen: the shapes of the answers.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Status { pub github: GithubState, pub public: String, pub news: bool, pub notices: Vec<Notice>, pub auto: bool, pub trouble: String, pub waiting: usize, pub held: usize, pub hide: Vec<String>, pub names: usize, pub update: UpdateState }
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct GithubState { pub state: String, pub login: String, pub repository: String, pub code: Option<HashMap<String, Value>>, pub with_code: bool, pub until_closed: bool }
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct UpdateState { pub version: String, pub checked: u64, pub check_failed: Option<Missed>, pub next_check: Option<u64>, pub newer: Vec<NewVersion>, pub loading: Option<Loading>, pub next: Option<String>, pub back: Option<String>, pub failed: String, /** What there is to know of the small program that starts this one. */ pub starter: Option<String>, /** Started beside the installed one: no new version comes by itself. */ pub beside: bool, pub off: Option<String>, pub folder: String, pub own_folder: bool, pub by_itself: bool, pub spoiled: String }
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Missed { pub at: u64, pub why: String }
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct NewVersion { pub version: String, pub title: String, pub notes: String, pub date: String, pub here: bool }
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Loading { pub version: String, pub done: u64, pub size: u64 }
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Reports { pub reports: Vec<Line> }
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Line { pub id: String, pub ms: u64, pub kind: String, pub kind_name: String, pub title: String, pub count: u32, pub state: String, pub why: Option<String>, pub url: Option<String>, pub issue: Option<u64>, pub text: String, pub log: String, pub log_file: String, pub strict: bool, pub trouble: Option<String> }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_found_wherever_the_controller_puts_them() {
        let x = Element::parse("<r><variable name=\"QUAGGA_AWAY\" type=\"1\">Okapi party</variable><AdvScene><scene_id>4</scene_id><name>Wombat Night</name></AdvScene><entry><EventName>Numbat Morning</EventName><hour>7</hour></entry></r>").unwrap();
        let mut v = vec![];
        collect(&x, "Variable", &mut v);
        for n in ["QUAGGA_AWAY", "Okapi party", "Wombat Night", "Numbat Morning"] { assert!(v.iter().any(|(s, _)| s == n), "{n}") }
        assert!(!v.iter().any(|(s, _)| s == "7" || s == "4"));
        let mut p = vec![];
        places(&Element::parse("<item><city_name>Zembla</city_name><temperature_scale>F</temperature_scale><zipcode>02139</zipcode></item>").unwrap(), &mut p);
        assert_eq!(p, ["Zembla", "02139"]);
    }
    /// An AI may check for and get an update ready, but only a person restarts to apply it.
    #[test]
    fn an_ai_may_ready_an_update_but_only_a_person_restarts() {
        let op = |name| OPS.iter().find(|o| o.name == name).unwrap_or_else(|| panic!("no op {name}"));
        assert!(op("update_restart").person, "an AI must never be able to restart the program");
        assert!(!op("update_check").person, "an AI may look for a newer version");
        assert!(!op("update_install").person, "an AI may get a newer version ready for the next start");
        assert!(op("update_install").write, "getting a version ready is a change, so it needs the person's Change permission");
    }
}
