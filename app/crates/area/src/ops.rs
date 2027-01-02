//! The bridge between drawing and the controller. Ops run on worker threads; drawing only ever
//! looks at what has already arrived.
use crate::log::{self, Entry, Level, Source, log};
use crate::record::Recording;
use crate::{AreaError, AreaResult, Ctx, LiveEvent, OpInfo, Value, json};
use c4_ctx::{Reader, Urgency};
use kit::states;
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tracing::Instrument;

type Fut = Pin<Box<dyn Future<Output = AreaResult> + Send>>;
/// The ops of one area crate. Make it with [`op_set!`](crate::op_set).
#[derive(Clone, Copy)]
pub struct OpSet { pub key: &'static str, pub ops: &'static [OpInfo], pub dispatch: fn(String, Value, Ctx) -> Fut }
/// `op_set!(c4_area_system)`: everything the crate offers, called directly in this process.
#[macro_export]
macro_rules! op_set {
    ($krate:ident) => {
        $crate::OpSet { key: $krate::KEY, ops: $krate::OPS, dispatch: |op, args, ctx| Box::pin(async move { $krate::dispatch(&op, args, &ctx).await }) }
    };
}

/// A controller session with the ops that are built in.
pub struct Live { pub ctx: Ctx, pub sets: Vec<OpSet> }

enum Backend { Live(Live), Tape(Mutex<Recording>) }

struct Slot {
    area: String,
    value: Option<Arc<dyn Any + Send + Sync>>,
    error: Option<AreaError>,
    busy: bool,
    /// Something changed since it was read: read again the next time it is looked at.
    stale: bool,
    started: Instant,
    used: Instant,
    /// When the value came.
    at: Option<Instant>,
    /// The last read failed only for reach (`AreaError::only_reach`), or it is one of [`FAR`] and failed, then: it is not
    /// asked again by itself for a while.
    away: Option<Instant>,
    /// Ends the read that runs.
    halt: Option<Halt>,
    /// How soon the read that runs is needed: while nobody looks at it, what is on screen goes before it.
    who: Reader,
}
/// Ends something that runs, see [`Job::stop`].
type Halt = Arc<tokio::sync::Notify>;
/// An op of a recording that takes its time: see [`Recording::slow`].
struct Late { id: u64, #[cfg_attr(not(any(test, feature = "testing")), allow(dead_code))] name: String, go: Box<dyn FnOnce(bool) + Send> }
struct Inner {
    backend: Backend,
    rt: OnceLock<tokio::runtime::Handle>,
    slots: Mutex<HashMap<(String, TypeId), Slot>>,
    events: Mutex<Vec<LiveEvent>>,
    wants: Mutex<Vec<&'static str>>,
    redraw: OnceLock<egui::Context>,
    tape: Option<Mutex<Recording>>,
    running: std::sync::atomic::AtomicUsize,
    late: Mutex<Vec<Late>>,
    /// Changes of the person that nothing takes back, on their way into the undo list.
    stays: Mutex<Vec<crate::undo::Stays>>,
    /// When the frame before this one began.
    frame: Mutex<Option<Instant>>,
    /// The changes of the window that take many calls and run now: how many, and since when. See [`Ops::hold`].
    held: Mutex<Option<(usize, Instant)>>,
}
/// What is on screen is not read again before this is dropped. See [`Ops::hold`].
pub(crate) struct Hold(Ops);
impl Drop for Hold {
    fn drop(&mut self) {
        let mut h = self.0.0.held.lock().unwrap();
        *h = h.take().filter(|(n, _)| *n > 1).map(|(n, since)| (n - 1, since));
        drop(h);
        self.0.wake();
    }
}

/// The controller, for areas. Cheap to clone; every clone is the same one.
#[derive(Clone)]
pub struct Ops(Arc<Inner>);

/// Longest time one op may run.
const TIMEOUT: Duration = Duration::from_secs(120);
/// A change of many calls (undo, a batch, deleting a device) is read once when it is through: a Director answers one call at
/// a time, so what is read in between only makes it longer, and is out of date with the next step. One that takes longer
/// than this is shown on its way.
const HOLD: Duration = Duration::from_secs(45);
/// The changes of one op that take many calls, each with events of its own.
const LONG: &[(&str, &str)] = &[("system", "remove"), ("system", "put_back"), ("system", "add_device"), ("system", "add_location")];
/// Reads whose answer is that of a service on the internet. When one fails, whatever the reason (also an answer that
/// came and is wrong, which is an error in the log), it is not asked again by itself for a while: nothing that changes in
/// the house changes that answer, and the same error after every change fills the log.
const FAR: &[(&str, &str)] = &[("tools", "update_versions")];
/// Director events after which what was read may be wrong. The ones that come all the time
/// (`OnVariableChanged`, `OnDeviceDataChanged`, `OnItemDataChanged`, `OnAlive`) are not here:
/// an area that shows such values asks for the event itself.
const CHANGES: &[&str] = &["OnItemAdded", "OnItemRemoved", "OnItemMoved", "OnItemNameChanged", "OnProject", "OnCodeItem", "OnBinding", "OnNetworkBindingAdded", "OnNetworkBindingRemoved", "OnNetworkBindingAddressChanged", "OnVariableAdded", "OnVariableRemoved", "OnVariableRenamed", "OnVariableBinding", "OnUserVariableAdded", "OnEvent", "OnDriver", "OnDeviceIdentified", "OnMediaDevice", "OnMediaInfo"];

impl Ops {
    /// On a controller. Starts its own worker threads.
    pub fn live(live: Live, tape: bool) -> Ops {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).thread_name("ops").thread_stack_size(16 << 20).enable_all().build().expect("worker threads");
        let ops = Self::make(Backend::Live(live), tape.then(Recording::default));
        let _ = ops.0.rt.set(rt.handle().clone());
        let me = ops.clone();
        std::thread::Builder::new().name("ops-main".into()).spawn(move || rt.block_on(me.pump())).expect("worker threads");
        ops
    }
    /// On a recorded session: answers at once, no threads, no controller.
    pub fn recorded(r: Recording) -> Ops { Self::make(Backend::Tape(Mutex::new(r)), None) }
    fn make(backend: Backend, tape: Option<Recording>) -> Ops {
        Ops(Arc::new(Inner { backend, rt: OnceLock::new(), slots: Mutex::default(), events: Mutex::default(), wants: Mutex::default(), redraw: OnceLock::new(), tape: tape.map(Mutex::new), running: Default::default(), late: Mutex::default(), stays: Mutex::default(), frame: Mutex::default(), held: Mutex::default() }))
    }
    /// The window to wake when something arrives.
    pub fn attach(&self, ctx: &egui::Context) { let _ = self.0.redraw.set(ctx.clone()); }
    fn wake(&self) { if let Some(c) = self.0.redraw.get() { c.request_repaint() } }

    /// What is on screen stays as it is until the answer is dropped, and is then read once. What was never read is read all
    /// the same.
    pub(crate) fn hold(&self) -> Hold {
        let mut h = self.0.held.lock().unwrap();
        *h = Some(h.map_or((1, Instant::now()), |(n, since)| (n + 1, since)));
        Hold(self.clone())
    }
    /// A change of many calls runs, here or for an AI, and did not take too long yet.
    fn holds(&self) -> bool {
        let here = self.0.held.lock().unwrap().map(|h| h.1);
        let far = self.session().and_then(|c| c.undo().long_since());
        [here, far].into_iter().flatten().any(|t| t.elapsed() < HOLD)
    }

    /// Every op that is built in, by area.
    pub fn list(&self) -> Vec<(&'static str, &'static [OpInfo])> { match &self.0.backend { Backend::Live(l) => l.sets.iter().map(|s| (s.key, s.ops)).collect(), Backend::Tape(_) => vec![] } }
    /// The session: `{ state, host, director: { name, version }, error, .. }`.
    pub fn status(&self) -> Value { match &self.0.backend { Backend::Live(l) => l.ctx.status(), Backend::Tape(r) => r.lock().unwrap().status.clone() } }
    pub fn is_connected(&self) -> bool { match &self.0.backend { Backend::Live(l) => l.ctx.is_connected(), Backend::Tape(r) => r.lock().unwrap().status["state"] == "connected" } }
    /// The session itself, for the shell (connect, switch system). `None` on a recording.
    pub fn session(&self) -> Option<&Ctx> { match &self.0.backend { Backend::Live(l) => Some(&l.ctx), Backend::Tape(_) => None } }
    /// The session with every op of this window, the way a server for an AI wants them (`c4_ctx::Program`). `None` on a
    /// recording.
    pub fn program(&self) -> Option<c4_ctx::Program> {
        let Backend::Live(l) = &self.0.backend else { return None };
        Some(c4_ctx::Program::new(l.ctx.clone(), l.sets.iter().map(|s| c4_ctx::OpSet { key: s.key, ops: s.ops, dispatch: s.dispatch }).collect()))
    }
    /// Ops running now.
    pub fn running(&self) -> usize { self.0.running.load(std::sync::atomic::Ordering::Relaxed) }
    /// What was recorded so far (with `composer --record`).
    pub fn recording(&self) -> Option<Recording> {
        let mut r = self.0.tape.as_ref()?.lock().unwrap().clone();
        r.status = self.status();
        Some(r)
    }

    /// Ask for something. Answers at once: the first time with "loading", later with the value.
    /// Call it in every frame that shows it; the controller is asked once, and again after
    /// anything changed. While it is read again the old value stays.
    ///
    /// ```ignore
    /// let tree = cx.ops.read::<TreeReply>("system", "tree", json!({}));
    /// let Some(tree) = tree.show(ui, cx.ops, "Reading the project...") else { return };
    /// ```
    pub fn read<T: serde::de::DeserializeOwned + Send + Sync + 'static>(&self, area: &str, op: &str, args: Value) -> Loaded<T> {
        let args = if args.is_null() { json!({}) } else { args };
        let name = format!("{area}/{op} {args}");
        let key = (name.clone(), TypeId::of::<T>());
        let holds = self.holds();
        let mut slots = self.0.slots.lock().unwrap();
        let now = Instant::now();
        let start = match slots.get_mut(&key) {
            Some(s) => { s.used = now; s.who.hurry(Urgency::Looking); s.stale && !s.busy && !(holds && s.value.is_some()) && (now - s.started > Duration::from_millis(250) || matches!(self.0.backend, Backend::Tape(_))) }
            None => {
                if slots.len() > 600 && let Some(old) = slots.iter().filter(|(_, s)| !s.busy).min_by_key(|(_, s)| s.used).map(|(k, _)| k.clone()) { slots.remove(&old); }
                slots.insert(key.clone(), Slot { area: area.into(), value: None, error: None, busy: false, stale: false, started: now, used: now, at: None, away: None, halt: None, who: Reader::new(Urgency::Looking) });
                true
            }
        };
        if start {
            let s = slots.get_mut(&key).unwrap();
            (s.busy, s.stale, s.started) = (true, false, now);
            let again = s.value.is_some();
            let halt = Halt::default();
            s.halt = Some(halt.clone());
            s.who = Reader::new(Urgency::Looking);
            let who = s.who.clone();
            drop(slots);
            let (me, k, far) = (self.clone(), key.clone(), FAR.contains(&(area, op)));
            self.go(area, op, args, again, halt, who, move |r| {
                let r = r.and_then(|v| decode::<T>(v));
                let mut slots = me.0.slots.lock().unwrap();
                if let Some(s) = slots.get_mut(&k) {
                    (s.busy, s.halt) = (false, None);
                    match r {
                        Ok(v) => { s.value = Some(v); s.at = Some(Instant::now()); (s.error, s.away) = (None, None) }
                        // Nobody looks at it any more. Whoever does later gets it read then.
                        Err(e) if e.code == STOPPED => s.stale = true,
                        Err(e) => { s.away = (e.only_reach() || far && e.status >= 500).then(Instant::now); s.error = Some(e) }
                    }
                }
            });
            slots = self.0.slots.lock().unwrap();
        } else if slots[&key].stale && !slots[&key].busy && let Some(c) = self.0.redraw.get() { c.request_repaint_after(Duration::from_millis(260)) }
        let s = &slots[&key];
        // Out of date is as good as being read: seen live, an answer from the middle of a change was taken for the end of it.
        Loaded { value: s.value.clone().and_then(|v| v.downcast().ok()), error: s.error.clone(), busy: s.busy || s.stale, at: s.at, name }
    }
    /// What was read before, without asking for anything: for something that hangs on in every frame and must not cost a
    /// call after every change.
    pub fn known<T: Send + Sync + 'static>(&self, area: &str, op: &str, args: &Value) -> Option<(Arc<T>, Option<Duration>)> {
        let slots = self.0.slots.lock().unwrap();
        let s = slots.get(&(format!("{area}/{op} {args}"), TypeId::of::<T>()))?;
        Some((s.value.clone()?.downcast().ok()?, s.at.map(|t| t.elapsed())))
    }
    /// Whether this program has the ops of an area. A recording has them all.
    pub fn has(&self, area: &str) -> bool { match &self.0.backend { Backend::Live(l) => l.sets.iter().any(|s| s.key == area), Backend::Tape(_) => true } }
    /// Read again everything of an area, or of one op (`"system/item"`), or everything (`""`). For when somebody asks for
    /// it (Refresh, Try again) or a page knows that this very thing is old: it is read at once.
    pub fn refresh(&self, what: &str) { self.old(what, true) }
    /// Something in the house changed, or may have: everything on screen is read again. Not what could not be reached
    /// a moment ago (an online service, OvrC, a camera): a light that was switched does not bring the internet back, and
    /// seen live this asked Control4 for its versions twice a minute, all day. That is asked again by itself after
    /// [`AreaError::ASK_AGAIN`], at once by a click, and at once after a change in its own area `by` (a sign-in).
    pub fn changed(&self, by: &str) {
        for s in self.0.slots.lock().unwrap().values_mut().filter(|s| !by.is_empty() && s.area == by) { s.away = None }
        self.old("", false)
    }
    fn old(&self, what: &str, asked: bool) {
        for ((name, _), s) in self.0.slots.lock().unwrap().iter_mut() {
            if !(what.is_empty() || s.area == what || name.starts_with(what)) { continue }
            if asked { s.away = None }
            if s.away.is_none_or(|t| t.elapsed() >= AreaError::ASK_AGAIN) { s.stale = true }
        }
        self.wake();
    }
    /// Once in every frame, before anything is drawn. A read that the last frame did not ask for belongs to a page that was
    /// left: it goes on, but what is on screen goes before it, until somebody looks at it again.
    pub fn new_frame(&self) {
        let Some(last) = self.0.frame.lock().unwrap().replace(Instant::now()) else { return };
        for s in self.0.slots.lock().unwrap().values().filter(|s| s.busy && s.used < last) { s.who.set(Urgency::Background) }
    }
    /// The page that shows this was left: a read of it that still runs is stopped, so that what is looked at now does not
    /// wait behind it. `what` as for [`Ops::refresh`]: `"tools/programming"`. It is read when somebody looks again.
    pub fn leave(&self, what: &str) {
        let halts: Vec<Halt> = self.0.slots.lock().unwrap().iter().filter(|((name, _), s)| s.busy && (s.area == what || name.starts_with(what))).filter_map(|(_, s)| s.halt.clone()).collect();
        for h in halts { self.halt(&h) }
    }
    fn halt(&self, h: &Halt) {
        h.notify_one();
        // On a recording nothing runs: what is held back ends here.
        let id = Arc::as_ptr(h) as u64;
        let late = { let mut l = self.0.late.lock().unwrap(); l.iter().position(|l| l.id == id).map(|i| l.remove(i)) };
        if let Some(l) = late { (l.go)(false); self.wake() }
    }
    /// Forget everything: another system was opened.
    pub fn forget(&self) { self.0.slots.lock().unwrap().clear(); self.wake() }

    /// Start an op that changes something (or a read you want once). When a change is done, or
    /// failed, everything on screen is read again by itself.
    pub fn run(&self, area: &str, op: &str, args: Value) -> Job { self.run_as(area, op, args, "person") }
    /// The same, saying who asked: `"person"` or `"ai"`. A change that worked is noted for "what changed since" under
    /// that name.
    pub fn run_as(&self, area: &str, op: &str, args: Value, who: &'static str) -> Job { self.send(area, op, args, who, false) }
    /// A step of Undo or Redo. What it is about may have been deleted since: no fault, the history says so itself.
    pub(crate) fn run_step(&self, area: &str, op: &str, args: Value, who: &'static str) -> Job { self.send(area, op, args, who, true) }
    fn send(&self, area: &str, op: &str, args: Value, who: &'static str, again: bool) -> Job {
        let slot = Arc::new(Mutex::new(None));
        let (out, me, by, name, sent) = (slot.clone(), self.clone(), area.to_string(), op.to_string(), args.clone());
        let info = self.list().iter().find(|(k, _)| *k == area).and_then(|(_, o)| o.iter().find(|o| o.name == op).copied());
        let write = info.is_none_or(|i| i.write);
        // Whoever notes what an undo step is about sees by this that something else changed meanwhile.
        let writing = self.session().filter(|_| write).map(|c| c.undo().writing());
        let there = write && info.is_some_and(|i| !i.is_local()) && self.session().is_some_and(|c| c.live().is_some());
        // Given back after everything was marked to be read again, so that this is one reading.
        let hold = LONG.contains(&(area, op)).then(|| self.hold());
        let halt = Halt::default();
        let reader = Reader::new(if write { Urgency::First } else { Urgency::Looking });
        self.go(area, op, args, again, halt.clone(), reader, move |mut r| {
            drop(writing);
            // No answer is not "nothing happened": seen live, a room was added and only the reply was late.
            if let Err(e) = &mut r && write && e.code == "timeout" { e.message = "The controller did not answer in time. The change may have happened all the same: everything is being read again, look before you repeat it.".into() }
            if let Err(e) = &mut r && there && e.code == "director_unreachable" { e.message = c4_ctx::CUT.into() }
            if let Err(e) = &mut r && write && e.code == STOPPED { e.message = "Stopped. What was done until then stays; everything is being read again.".into() }
            // A change without an answer counts too: it may have happened.
            let sure = r.is_ok();
            let worked = sure || r.as_ref().is_err_and(|e| e.code == "timeout" || e.code == STOPPED);
            // An AI's own is noted where its call came in, and Undo says itself what it could not bring back.
            if !again && who == "person" && let Ok(v) = &r && let Some(why) = v["no_undo"].as_str() {
                let title = c4_ctx::title_of(info.as_ref(), &sent, v);
                me.0.stays.lock().unwrap().push(crate::undo::Stays { title, why: why.into(), call: crate::Call::new(&by, &name, sent.clone()), at: Instant::now() });
            }
            *out.lock().unwrap() = Some(r);
            // What the other areas kept of the project goes first, or the same old answer comes again.
            if write && by == "system" && name == "set_project" { for ((n, _), s) in me.0.slots.lock().unwrap().iter_mut() { if n.starts_with("system/project ") { s.at = None } } }
            if write {
                if let Some(c) = me.session() { c.wrote(&by); if worked { c.changes().op(&by, &name, &sent, who) } }
                // A press on the remote: the controller's own events tell what it changed, and a fast finger does not wait
                // behind everything on screen being read again. Without an answer nobody knows, so then it is read.
                if !(sure && by == "navigator" && name == "key") { me.changed(&by) }
            }
            drop(hold);
        });
        Job { area: area.into(), op: op.into(), slot, done: false, ops: self.clone(), halt }
    }
    pub(crate) fn stays(&self) -> Vec<crate::undo::Stays> { std::mem::take(&mut *self.0.stays.lock().unwrap()) }
    /// These work on files of this computer (a plan, the name of a backup): no project is needed for them.
    pub(crate) fn only_here(&self, calls: &[crate::Call]) -> bool {
        let all = self.list();
        calls.iter().all(|c| all.iter().find(|(k, _)| *k == c.area).and_then(|(_, o)| o.iter().find(|o| o.name == c.op)).is_some_and(|o| o.is_local() || !o.write))
    }
    /// The whole project, read from the controller now. For the undo list only: areas use ops. `None` on a recording.
    pub(crate) fn project_now(&self) -> Option<Task<AreaResult<Arc<c4_ctx::Items>>>> {
        let ctx = self.session()?.clone();
        Some(self.spawn(async move { ctx.items_fresh().await }))
    }
    /// The whole project as it is after everything that was changed until now. What was read since the last change is good
    /// for that. For noting what a step is about, not for the check before one runs. `None` on a recording.
    pub(crate) fn project_known(&self) -> Option<Task<AreaResult<Arc<c4_ctx::Items>>>> {
        let ctx = self.session()?.clone();
        Some(self.spawn(async move { ctx.items_sure().await }))
    }
    /// Run anything else on the worker threads (a file, a search). Not for controller calls:
    /// those are ops, so that an AI can do them too.
    pub fn spawn<T: Send + 'static>(&self, f: impl Future<Output = T> + Send + 'static) -> Task<T> {
        let slot = Arc::new(Mutex::new(None));
        if let Some(rt) = self.0.rt.get() { let (out, me) = (slot.clone(), self.clone()); rt.spawn(async move { let v = f.await; *out.lock().unwrap() = Some(v); me.wake() }); }
        Task { slot, _t: PhantomData }
    }

    /// `again`: it was on screen and is read once more, or done once more by Undo or Redo.
    #[allow(clippy::too_many_arguments)]
    fn go(&self, area: &str, op: &str, args: Value, again: bool, halt: Halt, who: Reader, done: impl FnOnce(AreaResult) + Send + 'static) {
        // The log has what the system said, the person gets it in words. The connect page has words of its own for it.
        let own = area == "shell";
        let done = move |r: AreaResult| done(if own { r } else { r.map_err(in_words) });
        let cause = log::cause();
        let (area, op) = (area.to_string(), op.to_string());
        let shown = log::redact_json(&args);
        let l = match &self.0.backend {
            Backend::Tape(t) if t.lock().unwrap().is_slow(&area, &op) => {
                let (me, name, started, id) = (self.clone(), format!("{area}/{op}"), Instant::now(), Arc::as_ptr(&halt) as u64);
                let go = Box::new(move |on: bool| {
                    let Backend::Tape(t) = &me.0.backend else { return };
                    let r = if on { t.lock().unwrap().answer(&area, &op, &args) } else { stopped() };
                    finish(&area, &op, &shown, cause, started, &r, false, again);
                    // Kept until here, so that no other one gets its number.
                    drop(halt);
                    done(r)
                });
                return self.0.late.lock().unwrap().push(Late { id, name, go });
            }
            Backend::Tape(r) => { let r = r.lock().unwrap().answer(&area, &op, &args); finish(&area, &op, &shown, cause, Instant::now(), &r, false, again); return done(r) }
            Backend::Live(l) => l,
        };
        let set = l.sets.iter().find(|s| s.key == area).copied();
        let quiet = set.is_some_and(|s| s.ops.iter().any(|o| o.name == op && o.quiet));
        let (ctx, me) = (l.ctx.clone(), self.clone());
        self.0.running.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let span = tracing::info_span!(target: "c4::op", "op", cause, area = %area, op = %op);
        self.0.rt.get().expect("worker threads").spawn(async move {
            let started = Instant::now();
            let r = match set {
                None => Err(AreaError::new(404, "area_missing", format!("This build of the program does not have the part \"{area}\"."))),
                Some(set) => {
                    let work = (set.dispatch)(op.clone(), args.clone(), ctx);
                    let work = match set.ops.iter().find(|o| o.name == op) { Some(o) => { let (o, given) = (*o, args.clone()); Box::pin(async move { c4_ctx::noted(set.key, o, &given, work).await }) as Fut } None => work };
                    // Said inside the task: a task does not know who started it.
                    let task = tokio::spawn(async move { c4_ctx::read_as(&who, work).await }.instrument(span));
                    let abort = task.abort_handle();
                    let over = tokio::select! { r = tokio::time::timeout(TIMEOUT, task) => Some(r), () = halt.notified() => None };
                    match over {
                        None => { abort.abort(); stopped() }
                        Some(Ok(Ok(r))) => r,
                        Some(Ok(Err(e))) if e.is_panic() => Err(AreaError::internal(format!("The action \"{area}/{op}\" crashed. This is a bug in the program; the controller was not asked again."))),
                        Some(Ok(Err(_))) => Err(AreaError::internal(format!("The action \"{area}/{op}\" was canceled."))),
                        Some(Err(_)) => { abort.abort(); Err(AreaError::new(504, "timeout", format!("The controller did not finish \"{area}/{op}\" in {} seconds.", TIMEOUT.as_secs()))) }
                    }
                }
            };
            if !quiet || r.is_err() { finish(&area, &op, &shown, cause, started, &r, quiet, again) }
            if let Some(t) = &me.0.tape && !r.as_ref().is_err_and(|e| e.code == STOPPED) { t.lock().unwrap().add(&area, &op, &args, &r) }
            done(r);
            me.0.running.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            me.wake();
        });
    }

    async fn pump(self) {
        let Backend::Live(l) = &self.0.backend else { return };
        let mut hub = l.ctx.hub();
        let mut was = String::new();
        loop {
            match hub.recv().await {
                Ok(m) => {
                    match m.kind {
                        "event" => { log().push(Entry::new(Level::Debug, Source::Director, &m.name, "event")); }
                        "status" => {
                            let s = m.data["state"].as_str().unwrap_or("").to_string();
                            if s != was { log().push(Entry::new(Level::Info, Source::App, "session", &format!("{s}{}", m.data["error"].as_str().map(|e| format!(": {e}")).unwrap_or_default()))); }
                            // A new session: everything may be different.
                            if s == "connected" && was != s { self.changed("") }
                            was = s;
                        }
                        // A driver was slow to start and says only now what its device can do.
                        "area" if m.name == "programming.declared" => for what in ["programming/events", "programming/actions", "programming/suggest"] { self.refresh(what) },
                        _ => {}
                    }
                    if m.kind == "event" && CHANGES.iter().any(|c| m.name.starts_with(c)) { self.changed("") }
                    self.put(LiveEvent { kind: m.kind, name: m.name.clone(), data: m.data.clone() });
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => { log().push(Entry::new(Level::Warn, Source::App, "events", &format!("{n} events were missed; reading again"))); self.changed("") }
                Err(_) => return,
            }
        }
    }
    /// Hand an event to the areas, as if the controller had sent it (tests use this).
    pub fn put(&self, e: LiveEvent) {
        // The window is only woken for events somebody on screen asked for.
        if e.kind != "status" && !self.0.wants.lock().unwrap().iter().any(|w| e.name.starts_with(w)) { return }
        let mut q = self.0.events.lock().unwrap();
        if q.len() < 5000 { q.push(e) }
        drop(q);
        self.wake();
    }
    /// The program: which events the areas want, and the ones that came in.
    pub fn want_events(&self, names: Vec<&'static str>) { *self.0.wants.lock().unwrap() = names }
    pub fn take_events(&self) -> Vec<LiveEvent> { std::mem::take(&mut *self.0.events.lock().unwrap()) }
}

/// The code of an op that was ended by [`Job::stop`] or [`Ops::leave`]: nothing is wrong.
pub const STOPPED: &str = "stopped";
/// What the connection or the disk of this computer said, for a person.
fn in_words(mut e: AreaError) -> AreaError {
    if matches!(e.code.as_str(), "director_unreachable" | "timeout") || e.message.starts_with("file error") { e.message = c4_ctx::in_words(&e.message) }
    e
}
fn stopped() -> AreaResult { Err(AreaError::new(409, STOPPED, "Stopped.")) }

fn decode<T: serde::de::DeserializeOwned + Send + Sync + 'static>(v: Value) -> AreaResult<Arc<dyn Any + Send + Sync>> {
    // Plain JSON is kept as it is.
    let mut v = Some(v);
    if TypeId::of::<T>() == TypeId::of::<Value>() { return Ok(Arc::new(v.take().unwrap())) }
    serde_json::from_value::<T>(v.take().unwrap()).map(|t| Arc::new(t) as _).map_err(|e| AreaError::internal(format!("The answer has another shape than expected: {e}")))
}
#[allow(clippy::too_many_arguments)]
fn finish(area: &str, op: &str, args: &Value, cause: u64, started: Instant, r: &AreaResult, quiet: bool, again: bool) {
    let mut args = args.to_string();
    if args == "{}" { args.clear() }
    let mut e = match r {
        Ok(_) => Entry::new(Level::Info, Source::Op, op, &args),
        // No fault: a form that is not filled in yet (what is missing stands on the screen), and something on screen that
        // was deleted a moment ago (the list that is read with it leaves it out).
        Err(e) if quiet && e.code == "bad_request" || again && e.code == "not_found" => Entry::new(Level::Debug, Source::Op, op, &format!("{} {args}", e.message)),
        Err(e) if e.code == STOPPED => Entry::new(Level::Info, Source::Op, op, &format!("{} {args}", e.message)),
        // A failure that is only about reach — nothing is connected, the session is read-only, or something outside
        // (an online service, OvrC, a camera) could not be reached right now, see `AreaError::only_reach` — is a Warn,
        // not an Error: it is no fault in the project and must not raise the error count. A real fault is an Error.
        Err(e) => Entry::new(if matches!(e.code.as_str(), "not_connected" | "read_only") || e.only_reach() || matches!(e.status, 401 | 409) { Level::Warn } else { Level::Error }, Source::Op, op, &format!("{} [{}] {args}", e.message, e.code)),
    };
    (e.area, e.cause, e.took) = (area.into(), cause, Some(started.elapsed().as_millis() as u32));
    log().push(e);
}

/// What is known about something that was asked for.
pub struct Loaded<T> {
    pub value: Option<Arc<T>>,
    /// The last read failed. An older value may still be there.
    pub error: Option<AreaError>,
    pub busy: bool,
    /// When the value came. `None`: there is none yet.
    pub at: Option<Instant>,
    name: String,
}
impl<T> Loaded<T> {
    /// The usual way to show it: a spinner the first time, an error with "Try again", or the value.
    pub fn show(self, ui: &mut egui::Ui, ops: &Ops, reading: &str) -> Option<Arc<T>> {
        if self.value.is_some() { return self.value }
        match self.error {
            Some(e) if !self.busy => { if states::error(ui, if e.code == "not_connected" { "Not connected" } else { "This could not be read" }, &e.message) { ops.refresh(&self.name) } }
            _ => states::loading(ui, reading),
        }
        None
    }
    /// How old the value is.
    pub fn age(&self) -> Option<Duration> { self.at.map(|t| t.elapsed()) }
    /// "Read 5 min ago", and while it is read again "Read 5 min ago, reading again" with the dots that move. For a list that
    /// shows at once what was read the last time. When reading again failed it says that, and a click tries once more.
    /// Quiet while the value is new. Put it into the toolbar, before [`Loaded::show`], which takes the value.
    pub fn mark(&self, ui: &mut egui::Ui, ops: &Ops) {
        let Some(age) = self.age() else { return };
        let old = if age.as_secs() < 60 { "Read just now".to_string() } else { format!("Read {} ago", kit::when::lasts(if age.as_secs() < 3600 { (age.as_secs() / 60 * 60) as f64 } else { age.as_secs_f64() })) };
        if let (Some(e), false) = (&self.error, self.busy) {
            if kit::link(ui, &format!("{old}. Reading again failed: try again")).on_hover_text(&e.message).clicked() { ops.refresh(&self.name) }
        } else if self.busy { states::busy(ui); kit::hint(ui, &format!("{old}, reading again")); }
        else if age.as_secs() >= 60 { kit::hint(ui, &old); }
    }
}

/// A change that is running. Keep it, and ask in every frame.
pub struct Job { pub area: String, pub op: String, slot: Arc<Mutex<Option<AreaResult>>>, done: bool, ops: Ops, halt: Halt }
impl Job {
    /// The result, once.
    pub fn take(&mut self) -> Option<AreaResult> { let r = self.slot.lock().unwrap().take(); self.done |= r.is_some(); r }
    pub fn running(&self) -> bool { !self.done && self.slot.lock().unwrap().is_none() }
    /// End it. Its result comes as an error with the code [`STOPPED`]; what it did until then stays. Only for work that may
    /// be ended half way (a check, a list, one device after the other), never for an update or a restore.
    pub fn stop(&self) { if self.running() { self.ops.halt(&self.halt) } }
}
/// Work that is not an op. See [`Ops::spawn`].
pub struct Task<T> { slot: Arc<Mutex<Option<T>>>, _t: PhantomData<T> }
impl<T> Task<T> { pub fn take(&mut self) -> Option<T> { self.slot.lock().unwrap().take() } }

/// Several changes at once, each with your own note of what it was for.
///
/// ```ignore
/// self.jobs.start(Todo::Rename(id), cx.run("system", "rename", json!({"id": id, "name": name})));
/// for (todo, r) in self.jobs.done() { match (todo, r) { (_, Err(e)) => cx.error(&e), (Todo::Rename(id), Ok(_)) => cx.ok("Renamed") } }
/// ```
pub struct Jobs<K>(Vec<(K, Job)>);
impl<K> Default for Jobs<K> { fn default() -> Self { Jobs(Vec::new()) } }
impl<K> Jobs<K> {
    pub fn start(&mut self, what: K, job: Job) { self.0.push((what, job)) }
    pub fn any(&self) -> bool { !self.0.is_empty() }
    pub fn running(&self, is: impl Fn(&K) -> bool) -> bool { self.0.iter().any(|(k, _)| is(k)) }
    /// End the ones it says yes to. See [`Job::stop`].
    pub fn stop(&self, is: impl Fn(&K) -> bool) { for (k, j) in &self.0 { if is(k) { j.stop() } } }
    /// The ones that finished since the last call.
    pub fn done(&mut self) -> Vec<(K, AreaResult)> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.0.len() { if let Some(r) = self.0[i].1.take() { out.push((self.0.remove(i).0, r)) } else { i += 1 } }
        out
    }
}

#[cfg(any(test, feature = "testing"))]
impl Ops {
    /// Every op that was asked for on a recording.
    pub fn asked(&self) -> Vec<(String, String, Value)> { match &self.0.backend { Backend::Tape(r) => r.lock().unwrap().asked.clone(), Backend::Live(_) => vec![] } }
    /// Let the ops of this name answer that a recording holds back ([`Recording::slow`]). How many there were.
    pub fn answer(&self, area: &str, op: &str) -> usize {
        let name = format!("{area}/{op}");
        let now: Vec<Late> = { let mut l = self.0.late.lock().unwrap(); let (a, b) = std::mem::take(&mut *l).into_iter().partition(|l| l.name == name); *l = b; a };
        let n = now.len();
        for l in now { (l.go)(true) }
        self.wake();
        n
    }
    /// As if everything on screen had been read this much earlier.
    pub fn grow_old(&self, by: Duration) { for s in self.0.slots.lock().unwrap().values_mut() { s.at = s.at.and_then(|t| t.checked_sub(by)); s.away = s.away.and_then(|t| t.checked_sub(by)); } }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_fault_is_an_error_in_the_log() {
        let level = |code: &str, status: u16, quiet: bool, again: bool| {
            let said = format!("{code} {quiet} {again}");
            finish("sample", "thing", &json!({}), 0, Instant::now(), &Err(AreaError::new(status, code, said.clone())), quiet, again);
            log().find(&crate::log::Filter::default(), 400).into_iter().rev().find(|e| e.text.starts_with(&said)).unwrap().level
        };
        // It was on screen and is gone now: deleted. Asked for the first time it is a fault.
        assert_eq!((level("not_found", 404, false, true), level("not_found", 404, false, false)), (Level::Debug, Level::Error));
        // A form that is not filled in yet.
        assert_eq!((level("bad_request", 400, true, false), level("bad_request", 400, false, false)), (Level::Debug, Level::Error));
        assert_eq!(level("internal", 500, true, true), Level::Error);
        // Only about reach, not a fault: Control4's online version list could not be reached, nothing is
        // connected. A Warn, so it never raises the error count on the screen. A real fault stays an Error.
        assert_eq!((level("no_reach", 503, false, false), level("not_connected", 503, false, false)), (Level::Warn, Level::Warn));
        // The same for the others that are read from outside: OvrC, the driver database, a camera, the internet.
        for code in ["no_answer", "cannot_reach", "offline", "no_internet", "nothing_listens", "unreachable", "closed", "device_unreachable"] { assert_eq!(level(code, 502, false, false), Level::Warn, "{code}") }
        // An answer that came but is wrong, and a sign-in that is needed first (its own status says so).
        assert_eq!((level("strange_answer", 502, false, false), level("no_list", 502, false, false), level("not_signed_in", 401, false, false)), (Level::Error, Level::Error, Level::Warn));
        // The message that is shown for a click goes into the log by the same rule.
        assert_eq!((crate::shown_as(&AreaError::new(504, "no_answer", "No answer from OvrC.")), crate::shown_as(&AreaError::new(502, "strange_answer", "?"))), (Level::Warn, Level::Error));
    }
    /// The owner, 2027-01-01: a blocked update check filled the log, twice a minute. What could not be reached is not
    /// asked again because something in the house changed, only after ten minutes, by a click, or after a change in its
    /// own area. Everything else is read again after every change, as before.
    #[test]
    fn what_could_not_be_reached_is_not_asked_again_by_itself() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        const fn op(name: &'static str, write: bool) -> OpInfo { OpInfo { name, summary: "Counts how often it was asked.", args: "", write, destroys: "", person: false, local: false, example: "", quiet: false } }
        static FAR: AtomicUsize = AtomicUsize::new(0);
        static ODD: AtomicUsize = AtomicUsize::new(0);
        static NEAR: AtomicUsize = AtomicUsize::new(0);
        static LIST: AtomicUsize = AtomicUsize::new(0);
        let ctx = Ctx::new(crate::CtxConfig { target: None, default_identity: None, auto_connect: false, reconnect: false, data_dir: std::env::temp_dir().join("composer-area-test"), ..Default::default() });
        // The check for a newer OS itself, with an answer of Control4 that nobody can read: an error, and still not asked
        // for again after every change.
        const LIST_OPS: &[OpInfo] = &[op("update_versions", false)];
        let list = OpSet { key: "tools", ops: LIST_OPS, dispatch: |_, _, _| Box::pin(async { LIST.fetch_add(1, SeqCst); Err(AreaError::new(502, "no_list", "Control4's list of versions came in a form this program does not know.")) }) };
        const FAR_OPS: &[OpInfo] = &[op("versions", false), op("wrong", false), op("sign_in", true)];
        const NEAR_OPS: &[OpInfo] = &[op("tree", false), op("rename", true)];
        let far = OpSet { key: "far", ops: FAR_OPS, dispatch: |op, _, _| Box::pin(async move { match op.as_str() {
            "versions" => { FAR.fetch_add(1, SeqCst); Err(AreaError::no_reach("The list of versions could not be read: Connection refused")) }
            "wrong" => { ODD.fetch_add(1, SeqCst); Err(AreaError::new(502, "no_list", "The list came in a form this program does not know.")) }
            _ => Ok(json!({})),
        } }) };
        let near = OpSet { key: "house", ops: NEAR_OPS, dispatch: |op, _, _| Box::pin(async move { if op == "tree" { NEAR.fetch_add(1, SeqCst); } Ok(json!({})) }) };
        let ops = Ops::live(Live { ctx, sets: vec![far, near, list] }, false);
        // As a page does it, in every frame.
        let frames = || { for _ in 0..80 { for (a, o) in [("far", "versions"), ("far", "wrong"), ("house", "tree"), ("tools", "update_versions")] { let _ = ops.read::<Value>(a, o, json!({})); } std::thread::sleep(Duration::from_millis(5)) } (FAR.load(SeqCst), ODD.load(SeqCst), NEAR.load(SeqCst)) };
        let end = |mut j: Job| { for _ in 0..500 { if j.take().is_some() { return } std::thread::sleep(Duration::from_millis(5)) } panic!("it does not end") };
        assert_eq!(frames(), (1, 1, 1));
        let shown = ops.read::<Value>("far", "versions", json!({}));
        assert!(shown.error.is_some_and(|e| e.only_reach()) && !shown.busy, "it says that it failed, and does not look busy");
        // Events of the controller, a new session, a change somewhere else: the house is read again, and the answer that was
        // wrong too. The service that is away is left alone.
        ops.changed("");
        assert_eq!(frames(), (1, 2, 2));
        end(ops.run("house", "rename", json!({})));
        assert_eq!(frames(), (1, 3, 3));
        // A click: Refresh for everything, or Try again on the page.
        ops.refresh("");
        assert_eq!(frames(), (2, 4, 4));
        ops.changed("");
        assert_eq!(frames(), (2, 5, 5));
        ops.refresh("far/versions");
        assert_eq!(frames(), (3, 5, 5));
        // A change in its own area: a sign-in may have brought it back.
        end(ops.run("far", "sign_in", json!({})));
        assert_eq!(frames(), (4, 6, 6));
        // Nine minutes later it still waits, after ten it is asked with the next change.
        ops.grow_old(Duration::from_secs(9 * 60));
        ops.changed("");
        assert_eq!(frames(), (4, 7, 7));
        ops.grow_old(Duration::from_secs(61));
        ops.changed("");
        assert_eq!(frames(), (5, 8, 8));
        // The list that nobody could read: at the start, with Refresh, and after the ten minutes.
        assert_eq!(LIST.load(SeqCst), 3);
        assert!(ops.read::<Value>("tools", "update_versions", json!({})).error.is_some_and(|e| !e.only_reach()));
    }
    /// In the program itself, with an op that never ends. Nothing is connected.
    #[test]
    fn a_running_op_can_be_stopped() {
        const OPS: &[OpInfo] = &[OpInfo { name: "wait", summary: "Waits.", args: "", write: true, destroys: "", person: false, local: false, example: "", quiet: false }];
        struct Gone(Arc<std::sync::atomic::AtomicBool>);
        impl Drop for Gone { fn drop(&mut self) { self.0.store(true, std::sync::atomic::Ordering::Relaxed) } }
        static BEGAN: Mutex<Option<Arc<std::sync::atomic::AtomicBool>>> = Mutex::new(None);
        let ctx = Ctx::new(crate::CtxConfig { target: None, default_identity: None, auto_connect: false, reconnect: false, data_dir: std::env::temp_dir().join("composer-area-test"), ..Default::default() });
        let set = OpSet { key: "sample", ops: OPS, dispatch: |_, _, _| Box::pin(async {
            let gone = Arc::new(std::sync::atomic::AtomicBool::new(false));
            *BEGAN.lock().unwrap() = Some(gone.clone());
            let _gone = Gone(gone);
            std::future::pending::<AreaResult>().await
        }) };
        let ops = Ops::live(Live { ctx, sets: vec![set] }, false);
        let until = |f: &mut dyn FnMut() -> bool| { for _ in 0..500 { if f() { return true } std::thread::sleep(Duration::from_millis(10)) } false };
        let mut job = ops.run("sample", "wait", json!({}));
        assert!(until(&mut || BEGAN.lock().unwrap().is_some()) && job.running());
        job.stop();
        let mut said = None;
        assert!(until(&mut || { said = job.take(); said.is_some() }));
        assert_eq!(said.unwrap().unwrap_err().code, STOPPED);
        // The work itself ended, not only the waiting for it.
        assert!(until(&mut || BEGAN.lock().unwrap().as_ref().unwrap().load(std::sync::atomic::Ordering::Relaxed)));
    }
    /// After a change everything on screen is read again. After a key of the remote it is not, unless it failed: the
    /// controller's own events tell what it did, and the next press must not wait behind all that.
    #[test]
    fn a_key_of_the_remote_reads_nothing_again() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
        const fn op(name: &'static str, write: bool) -> OpInfo { OpInfo { name, summary: "Counts how often it was read.", args: "", write, destroys: "", person: false, local: false, example: "", quiet: false } }
        const OPS: &[OpInfo] = &[op("room", false), op("key", true), op("source", true)];
        static READ: AtomicUsize = AtomicUsize::new(0);
        static FAILS: AtomicBool = AtomicBool::new(false);
        let ctx = Ctx::new(crate::CtxConfig { target: None, default_identity: None, auto_connect: false, reconnect: false, data_dir: std::env::temp_dir().join("composer-area-test"), ..Default::default() });
        let set = OpSet { key: "navigator", ops: OPS, dispatch: |op, _, _| Box::pin(async move { if op == "room" { READ.fetch_add(1, SeqCst); } if FAILS.load(SeqCst) && op == "key" { Err(AreaError::conflict("no")) } else { Ok(json!({})) } }) };
        let ops = Ops::live(Live { ctx, sets: vec![set] }, false);
        let look = || { for _ in 0..500 { if ops.read::<Value>("navigator", "room", json!({})).value.is_some() && !ops.read::<Value>("navigator", "room", json!({})).busy { break } std::thread::sleep(Duration::from_millis(5)) } READ.load(SeqCst) };
        let press = |op: &str| { let mut j = ops.run("navigator", op, json!({})); for _ in 0..500 { if j.take().is_some() { break } std::thread::sleep(Duration::from_millis(5)) } std::thread::sleep(Duration::from_millis(50)); look() };
        assert_eq!(look(), 1);
        assert_eq!(press("key"), 1);
        assert_eq!(press("source"), 2, "any other change is read back");
        FAILS.store(true, SeqCst);
        assert_eq!(press("key"), 3, "nobody knows what a failed press did");
    }
    /// While a change of many calls runs, what is on screen is not read again after each of them, but once at the end. What
    /// was never read is read all the same.
    #[test]
    fn what_is_on_screen_waits_for_the_end_of_a_long_change() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        const fn op(name: &'static str, write: bool) -> OpInfo { OpInfo { name, summary: "Counts how often it was read.", args: "", write, destroys: "", person: false, local: false, example: "", quiet: false } }
        const OPS: &[OpInfo] = &[op("tree", false), op("rename", true), op("remove", true)];
        static READ: AtomicUsize = AtomicUsize::new(0);
        static GO: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(0);
        let ctx = Ctx::new(crate::CtxConfig { target: None, default_identity: None, auto_connect: false, reconnect: false, data_dir: std::env::temp_dir().join("composer-area-test"), ..Default::default() });
        let far = ctx.undo().clone();
        let set = OpSet { key: "system", ops: OPS, dispatch: |op, _, _| Box::pin(async move { match op.as_str() { "tree" => { READ.fetch_add(1, SeqCst); } "remove" => GO.acquire().await.unwrap().forget(), _ => {} } Ok(json!({})) }) };
        let ops = Ops::live(Live { ctx, sets: vec![set] }, false);
        // As a page does it, in every frame.
        let frames = |n: usize| { for _ in 0..n { let _ = ops.read::<Value>("system", "tree", json!({})); std::thread::sleep(Duration::from_millis(5)) } READ.load(SeqCst) };
        let end = |mut j: Job| { for _ in 0..500 { if j.take().is_some() { return } std::thread::sleep(Duration::from_millis(5)) } panic!("it does not end") };
        assert_eq!(frames(100), 1);
        // The steps of one undo in the window.
        let hold = ops.hold();
        for _ in 0..3 { end(ops.run_step("system", "rename", json!({}), "person")); assert_eq!(frames(80), 1, "a step is no reason to read") }
        assert!(ops.read::<Value>("system", "tree", json!({})).busy, "what is shown is not the last word");
        assert!((0..200).any(|_| { std::thread::sleep(Duration::from_millis(5)); ops.read::<Value>("system", "tree", json!({ "other": 1 })).value.is_some() }), "what was never read does not wait");
        let was = READ.load(SeqCst);
        drop(hold);
        assert_eq!(frames(100), was + 1, "once, at the end");
        // An undo or a batch of an AI in the same program.
        let (one, two) = (far.long(), far.long());
        ops.refresh("");
        assert_eq!(frames(80), was + 1);
        drop(one);
        assert_eq!(frames(80), was + 1, "the other one still runs");
        drop(two);
        assert_eq!(frames(100), was + 2);
        // One op of many calls: the controller tells of each thing that goes.
        let job = ops.run("system", "remove", json!({}));
        ops.refresh("");
        assert_eq!(frames(80), was + 2);
        GO.add_permits(1);
        end(job);
        assert_eq!(frames(100), was + 3);
        // One that takes too long is shown on its way.
        *ops.0.held.lock().unwrap() = Some((1, Instant::now().checked_sub(HOLD).unwrap()));
        ops.refresh("");
        assert_eq!(frames(100), was + 4);
    }
    /// What a button does goes first, what is on screen next, and what was left last.
    #[test]
    fn what_is_looked_at_goes_first() {
        const fn op(name: &'static str, write: bool) -> OpInfo { OpInfo { name, summary: "Says how much it hurries.", args: "", write, destroys: "", person: false, local: false, example: "", quiet: false } }
        const OPS: &[OpInfo] = &[op("page", false), op("press", true)];
        static WHO: Mutex<Vec<(String, Reader)>> = Mutex::new(Vec::new());
        let ctx = Ctx::new(crate::CtxConfig { target: None, default_identity: None, auto_connect: false, reconnect: false, data_dir: std::env::temp_dir().join("composer-area-test"), ..Default::default() });
        let set = OpSet { key: "sample", ops: OPS, dispatch: |op, _, _| Box::pin(async move {
            WHO.lock().unwrap().push((op, c4_ctx::c4_core::line::reader().expect("it is said who reads")));
            std::future::pending::<AreaResult>().await
        }) };
        let ops = Ops::live(Live { ctx, sets: vec![set] }, false);
        let who = |name: &str| { for _ in 0..500 { if let Some((_, r)) = WHO.lock().unwrap().iter().find(|w| w.0 == name) { return r.clone() } std::thread::sleep(Duration::from_millis(10)) } panic!("\"{name}\" never ran") };
        let look = || { let _ = ops.read::<Value>("sample", "page", json!({})); };
        ops.new_frame();
        look();
        let page = who("page");
        ops.new_frame();
        look();
        ops.new_frame();
        assert_eq!(page.urgency(), Urgency::Looking, "it is in every frame");
        ops.new_frame();
        assert_eq!(page.urgency(), Urgency::Background, "the last frame did not show it");
        look();
        assert_eq!(page.urgency(), Urgency::Looking, "somebody came back to it");
        let _press = ops.run("sample", "press", json!({}));
        assert_eq!(who("press").urgency(), Urgency::First);
    }
}
