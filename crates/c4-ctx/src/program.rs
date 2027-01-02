//! The one way an op runs, whoever asks: a click, a test or an AI.
//!
//! [`Program::run`] looks the op up, refuses what may not be done (a look-only system, something
//! only a person may do), runs it with a time limit, catches a crash, writes the log entry with
//! the cause, notes the change for [`Changes`](crate::Changes), and keeps the undo step when the
//! op says how to go back.
//!
//! An op that can be taken back answers with `"undo": [{ "op": .., "args": {..} }]` (add `"area"`
//! when it is another one), to be run in that order. A change that cannot be taken back answers with `no_undo`, the reason in
//! words ([`crate::noted`] sees to it), and leaves a mark in the list.

use crate::log::{log, redact_json, Entry, Level, Source};
use crate::moves::Moves;
use crate::known::Known;
use crate::undo::{Call, End, Step};
use crate::{json, AreaError, AreaResult, Ctx, OpInfo, Value};
use c4_core::guard::{Practice, PRACTICE};
use c4_core::line::{read_as, Reader, Urgency};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::Instrument;

/// The future of an op.
pub type OpFuture = Pin<Box<dyn Future<Output = AreaResult> + Send>>;

/// The ops of one area crate. Make it with [`op_set!`](crate::op_set).
#[derive(Clone, Copy)]
pub struct OpSet {
    /// Area key.
    pub key: &'static str,
    /// Its ops.
    pub ops: &'static [OpInfo],
    /// Runs one.
    pub dispatch: fn(String, Value, Ctx) -> OpFuture,
}

/// `op_set!(c4_area_system)`: everything the crate offers, called directly in this process.
#[macro_export]
macro_rules! op_set {
    ($krate:path) => {{
        use $krate as area;
        $crate::OpSet {
            key: area::KEY,
            ops: area::OPS,
            dispatch: |op, args, ctx| Box::pin(async move { area::dispatch(&op, args, &ctx).await }),
        }
    }};
}

/// Who asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// A click, a key, a test.
    Person,
    /// An AI through MCP.
    Ai,
}

/// How to run an op.
#[derive(Clone, Copy, Debug)]
pub struct Run {
    /// Who asks.
    pub who: Who,
    /// The click or AI call it belongs to; 0: none.
    pub cause: u64,
    /// Practice: say what would be sent, change nothing.
    pub practice: bool,
    /// Keep the undo step the op answers with. A screen that keeps its own steps leaves it off.
    pub keep_undo: bool,
    /// Longest time.
    pub timeout: Duration,
}

/// The connection ended in the middle of a change: nobody knows whether it was done.
pub const CUT: &str = "The connection to the controller was lost during this change, so it may not have been done. Look before you repeat it.";

impl Run {
    /// A person's click.
    pub fn person(cause: u64) -> Run {
        Run {
            who: Who::Person,
            cause,
            practice: false,
            keep_undo: false,
            timeout: Duration::from_secs(120),
        }
    }
    /// An AI's call.
    pub fn ai(cause: u64) -> Run {
        Run {
            who: Who::Ai,
            keep_undo: true,
            ..Run::person(cause)
        }
    }
    /// Change nothing.
    pub fn practice(mut self, on: bool) -> Run {
        self.practice = on;
        self
    }
}

/// One step of [`Program::batch`].
#[derive(Clone, Debug, serde::Deserialize)]
pub struct BatchStep {
    /// Area key.
    pub area: String,
    /// Op name.
    pub op: String,
    /// Its arguments. `"$2.path.to.field"` (step number) or `{"$from": "NAME.path.to.field"}` anywhere
    /// in it stands for a value of an earlier step's result.
    #[serde(default)]
    pub args: Value,
    /// A name for the result. Without it: the number of the step, from 1.
    #[serde(default, rename = "as")]
    pub name: Option<String>,
}

/// The threads the ops run on. The dispatch of a large area needs more stack than the usual 2 MiB in
/// a debug build (one took 2.5 MiB), and running out of it ends the whole program.
fn workers() -> &'static tokio::runtime::Runtime {
    static OPS: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    OPS.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(3)
            .thread_name("ops")
            .thread_stack_size(16 << 20)
            .enable_all()
            .build()
            .expect("the threads for the ops start")
    })
}

/// The session and the ops of this build. Cheap to clone.
#[derive(Clone)]
pub struct Program {
    ctx: Ctx,
    sets: Arc<Vec<OpSet>>,
}

impl Program {
    /// These ops on this session. The ops of the session itself ([`crate::session`]) are always
    /// there; the first set with a key wins.
    pub fn new(ctx: Ctx, sets: Vec<OpSet>) -> Program {
        let mut all: Vec<OpSet> = Vec::new();
        for s in sets.into_iter().chain([op_set!(crate::session)]) {
            if !all.iter().any(|x| x.key == s.key) {
                all.push(s);
            }
        }
        Program {
            ctx,
            sets: Arc::new(all),
        }
    }

    /// The session.
    pub fn ctx(&self) -> &Ctx {
        &self.ctx
    }

    /// The same program on another view of the session (a practice run).
    pub fn on(&self, ctx: Ctx) -> Program {
        Program {
            ctx,
            sets: self.sets.clone(),
        }
    }

    /// Every op, by area.
    pub fn sets(&self) -> &[OpSet] {
        &self.sets
    }

    /// One op. An error names the ones that are close.
    pub fn find(&self, area: &str, op: &str) -> AreaResult<(OpSet, OpInfo)> {
        let Some(set) = self.sets.iter().find(|s| s.key == area) else {
            let keys: Vec<&str> = self.sets.iter().map(|s| s.key).collect();
            return Err(AreaError::new(
                404,
                "unknown_area",
                format!("There is no area '{area}' in this build. Areas: {}.", keys.join(", ")),
            ));
        };
        if let Some(info) = set.ops.iter().find(|o| o.name == op) {
            return Ok((*set, *info));
        }
        // The name may be right and the area wrong.
        let elsewhere: Vec<String> = self
            .sets
            .iter()
            .flat_map(|s| s.ops.iter().map(move |o| (s.key, o.name)))
            .filter(|(k, n)| {
                *n == op || (*k == area && (n.contains(op) || op.split('_').any(|w| w.len() > 3 && n.contains(w))))
            })
            .take(6)
            .map(|(k, n)| format!("{k}/{n}"))
            .collect();
        Err(AreaError::new(
            404,
            "unknown_op",
            if elsewhere.is_empty() {
                format!("Area '{area}' has no op '{op}'.")
            } else {
                format!("Area '{area}' has no op '{op}'. Did you mean {}?", elsewhere.join(", "))
            },
        ))
    }

    /// What may not be run, before anything is started.
    fn allowed(&self, info: &OpInfo, run: &Run) -> AreaResult<()> {
        if info.person && run.who == Who::Ai {
            return Err(AreaError::new(
                403,
                "person_only",
                format!(
                    "Only a person can do this, in the program: {}.",
                    info.summary.trim_end_matches('.')
                ),
            ));
        }
        if info.write && !info.is_local() && !run.practice && self.ctx.is_read_only() {
            return Err(self.ctx.look_only_why());
        }
        Ok(())
    }

    /// Run one op.
    pub async fn run(&self, area: &str, op: &str, args: Value, run: Run) -> AreaResult {
        let started = Instant::now();
        let args = if args.is_null() { json!({}) } else { args };
        let shown = redact_json(&args);
        let mut before = Value::Null;
        let history = self.ctx.undo().clone();
        let project = history.project();
        let mut writing = None;
        let done = async {
            let mut run = run;
            if (area, op) == ("session", "project_restore") {
                // The controller may take minutes to load a project; stopping halfway helps nobody.
                run.timeout = run.timeout.max(Duration::from_secs(900));
            }
            if !args.is_object() {
                return Err(AreaError::bad_request("The arguments must be a JSON object."));
            }
            let (set, info) = self.find(area, op)?;
            self.allowed(&info, &run)?;
            if run.practice && info.write {
                self.rehearse(set, info, args.clone(), &run).await
            } else {
                let there = info.write && !info.is_local() && self.ctx.live().is_some();
                writing = info.write.then(|| history.writing());
                before = self.before(area, op, &args, &run).await;
                self.start(set, info, args.clone(), &run, self.ctx.clone())
                    .await
                    .map_err(|mut e| {
                        if info.write && e.code == "timeout" {
                            e.message = format!(
                                "{} The change may have happened all the same: look before you repeat it.",
                                e.message
                            );
                        }
                        if there && e.code == "director_unreachable" {
                            e.message = CUT.into();
                        }
                        if e.code == "bad_request" && !info.args.is_empty() && run.who == Who::Ai {
                            e.message = format!("{} ({area}/{op} takes {})", e.message, info.args);
                        }
                        e
                    })
            }
        }
        .await;
        drop(writing);
        let info = self.find(area, op).ok().map(|(_, i)| i);
        let write = info.is_some_and(|i| i.write) && !run.practice;
        if write {
            // Also after an error: it may have done a part.
            self.ctx.wrote(area);
        }
        if let (true, Ok(v)) = (write, &done) {
            self.ctx
                .changes()
                .op(area, op, &args, if run.who == Who::Ai { "ai" } else { "person" });
            if run.keep_undo {
                let (title, by_ai) = (title_of(info.as_ref(), &args, v), run.who == Who::Ai);
                if let Some(back) = undo_calls(area, v).or_else(|| known_way_back(area, op, &before, v)) {
                    let again = vec![Call::new(area, op, args.clone())];
                    self.keep(Step { title, back, again, by_ai, stays: vec![] }, project).await;
                } else if let Some(why) = v["no_undo"].as_str() {
                    self.keep(Step::mark(title, why.into(), by_ai), project).await;
                }
            }
        }
        // What was done before it stopped can be taken back too.
        if let (true, Err(e)) = (write && run.keep_undo, &done) {
            if let Some(back) = e.detail.as_ref().and_then(|d| undo_calls(area, d)) {
                let title = format!("unfinished: {}", title_of(info.as_ref(), &args, &Value::Null));
                let again = vec![Call::new(area, op, args.clone())];
                self.keep(Step { title, back, again, by_ai: run.who == Who::Ai, stays: vec![] }, project).await;
            }
        }
        // The arguments of a quiet op (what somebody searched for, a customer's name) stay out of the log.
        let shown = if shown == json!({}) || info.as_ref().is_some_and(|i| i.quiet) {
            String::new()
        } else {
            shown.to_string()
        };
        let practice = if run.practice && info.is_some_and(|i| i.write) {
            "practice "
        } else {
            ""
        };
        let (level, text) = match &done {
            Ok(_) => (Level::Info, format!("{practice}{shown}")),
            Err(e) => {
                // No fault: nothing is connected, it is for a person, it is look only, or something outside could not
                // be reached right now. The window's own log goes by the same rule for reach.
                let quiet = matches!(e.code.as_str(), "not_connected" | "person_only" | "read_only") || e.only_reach();
                (
                    if quiet { Level::Warn } else { Level::Error },
                    format!("{} [{}] {practice}{shown}", e.message, e.code),
                )
            }
        };
        let mut e = Entry::new(
            level,
            if run.who == Who::Ai { Source::Mcp } else { Source::Op },
            op,
            &text,
        )
        .area(area);
        (e.cause, e.took) = (run.cause, Some(started.elapsed().as_millis() as u32));
        log().push(e);
        done
    }

    /// Put a step on the undo list, with what its things are now that it is done. `project`: [`crate::History::project`]
    /// before the change.
    pub async fn keep(&self, step: Step, project: u64) {
        let h = self.ctx.undo();
        if step.is_mark() {
            // It never runs, so nobody has to know its things.
            return h.push(step, project, None, false);
        }
        let was = h.writes();
        // Mostly the op has just read the project after its last change, and then that is the one of now.
        let seen = self.ctx.items_sure().await.ok();
        h.push(step, project, seen.as_deref(), !was.1 && h.writes() == was);
    }

    /// What has to be known before a change to take it back, for the ops in [`known_way_back`].
    async fn before(&self, area: &str, op: &str, args: &Value, run: &Run) -> Value {
        if run.keep_undo && (area, op) == ("system", "rename") {
            if let (Some(id), Ok(items)) = (args["id"].as_i64(), self.ctx.items().await) {
                return items
                    .by_id(id)
                    .map_or(Value::Null, |n| json!({ "id": id, "name": n.name }));
            }
        }
        Value::Null
    }

    /// On a task of its own: a caller that goes away does not stop a change halfway, and a crash
    /// stays with this op.
    async fn start(&self, set: OpSet, info: OpInfo, args: Value, run: &Run, ctx: Ctx) -> AreaResult {
        let name = format!("{}/{}", set.key, info.name);
        let span = tracing::info_span!(target: "c4::op", "op", cause = run.cause, area = %set.key, op = %info.name);
        // What a person changes goes first, what an AI reads goes behind what a person looks at.
        let who = Reader::new(match (info.write, run.who) {
            (true, _) => Urgency::First,
            (false, Who::Person) => Urgency::Looking,
            (false, Who::Ai) => Urgency::Background,
        });
        let given = args.clone();
        let mut args = args;
        // An AI that only wants to look does not decide what the person can do with the system tomorrow.
        if run.who == Who::Ai && matches!(&*info.name, "connect" | "remote_connect" | "look_only") && matches!(set.key, "session" | "shell") { args["for_now"] = json!(true) }
        let work = (set.dispatch)(info.name.to_string(), args, ctx);
        let task = workers().spawn(async move { read_as(&who, crate::noted(set.key, info, &given, work)).await }.instrument(span));
        let abort = task.abort_handle();
        match tokio::time::timeout(run.timeout, task).await {
            Ok(Ok(r)) => r,
            Ok(Err(e)) if e.is_panic() => Err(AreaError::internal(format!(
                "\"{name}\" crashed. This is a bug in the program; the controller was not asked again."
            ))),
            Ok(Err(_)) => Err(AreaError::internal(format!("\"{name}\" was canceled."))),
            Err(_) => {
                abort.abort();
                Err(AreaError::new(
                    504,
                    "timeout",
                    format!(
                        "The controller did not finish \"{name}\" in {} seconds.",
                        run.timeout.as_secs()
                    ),
                ))
            }
        }
    }

    /// A practice run: the op itself with a session that stops at the first change.
    async fn rehearse(&self, set: OpSet, info: OpInfo, mut args: Value, run: &Run) -> AreaResult {
        let what = info.summary.trim_end_matches('.');
        let mut out = json!({ "practice": true, "changed": false, "does": format!("{what}.") });
        if !info.destroys.is_empty() {
            out["loses"] = json!(info.destroys);
        }
        if info.is_local() {
            out["note"] = json!("This works on files of this computer and was not tried.");
            return Ok(out);
        }
        // Some ops can plan by themselves and say more.
        if info.args.contains("dry_run") {
            args["dry_run"] = json!(true);
        } else if info.args.contains("confirm") {
            // Its own "are you sure" would stop it before it gets to the first change.
            args["confirm"] = json!(true);
        }
        let held = Arc::new(Practice::default());
        let fut = (set.dispatch)(info.name.to_string(), args, self.ctx.practice(held.clone()));
        let span =
            tracing::info_span!(target: "c4::op", "practice", cause = run.cause, area = %set.key, op = %info.name);
        // The session carries the practice run itself; the scope is for a file service an op opens
        // on its own.
        let task = workers().spawn(PRACTICE.scope(held.clone(), fut).instrument(span));
        let abort = task.abort_handle();
        let done = match tokio::time::timeout(run.timeout, task).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => Err(AreaError::internal("The practice run crashed. Nothing was changed.")),
            Err(_) => {
                abort.abort();
                Err(AreaError::new(
                    504,
                    "timeout",
                    "The practice run took too long. Nothing was changed.",
                ))
            }
        };
        let stopped = held.stopped();
        match done {
            // It planned by itself.
            Ok(v) if stopped.is_empty() => {
                if v.get("dry_run").and_then(Value::as_bool) == Some(true) {
                    out["plan"] = v;
                } else {
                    out["note"] = json!("There is nothing to change: it is already like that.");
                    out["result"] = v;
                }
            }
            // Refused before any change: that is what would happen for real too.
            Err(e) if stopped.is_empty() => return Err(e),
            _ => {
                out["first_change"] = json!(stopped[0]);
                out["note"] = json!("Checked against the controller up to its first change, which was not sent. More steps may follow it.");
            }
        }
        Ok(out)
    }

    /// Many ops in one go, in order. Nothing starts when one of them is not possible at all
    /// (unknown op, a reference to nothing). Stops at the first error. Undone as one step.
    pub async fn batch(&self, steps: Vec<BatchStep>, run: Run) -> AreaResult {
        if steps.is_empty() || steps.len() > 500 {
            return Err(AreaError::bad_request("A batch has 1 to 500 steps."));
        }
        let names: Vec<String> = steps
            .iter()
            .enumerate()
            .map(|(i, s)| s.name.clone().unwrap_or_else(|| (i + 1).to_string()))
            .collect();
        for (i, s) in steps.iter().enumerate() {
            let at = |mut e: AreaError| {
                e.message = format!(
                    "Step {} ({}/{}): {} Nothing was started.",
                    i + 1,
                    s.area,
                    s.op,
                    e.message
                );
                e
            };
            let (_, info) = self.find(&s.area, &s.op).map_err(at)?;
            self.allowed(&info, &run).map_err(at)?;
            if !(s.args.is_object() || s.args.is_null()) {
                return Err(at(AreaError::bad_request("args must be a JSON object.")));
            }
            if names[..i].contains(&names[i]) || names[i].contains('.') {
                return Err(at(AreaError::bad_request(format!(
                    "the name '{}' is used twice or has a dot in it.",
                    names[i]
                ))));
            }
            for r in references(&s.args) {
                let from = r.split('.').next().unwrap_or("");
                if !names[..i].iter().any(|n| n == from) {
                    return Err(at(AreaError::bad_request(format!(
                        "'$from': \"{r}\" does not name an earlier step."
                    ))));
                }
            }
        }
        // Until the last step is through nobody reads what is on screen again after each one.
        let _long = (!run.practice).then(|| self.ctx.undo().long());
        let project = self.ctx.undo().project();
        let mut results: Vec<(String, Value)> = Vec::new();
        let mut rows: Vec<Value> = Vec::new();
        let (mut back, mut again, mut stays) = (Vec::new(), Vec::new(), Vec::new());
        let mut failed: Option<Value> = None;
        let mut last_error = None;
        for (i, s) in steps.iter().enumerate() {
            let info = self.find(&s.area, &s.op)?.1;
            let args = match resolve(&s.args, &results) {
                Ok(a) => a,
                Err(why) if run.practice => {
                    rows.push(json!({ "step": names[i], "op": format!("{}/{}", s.area, s.op), "not_checked": why }));
                    continue;
                }
                Err(why) => {
                    failed = Some(json!({ "step": names[i], "op": format!("{}/{}", s.area, s.op), "error": why }));
                    break;
                }
            };
            // One undo step for the whole batch.
            let before = if run.practice {
                Value::Null
            } else {
                self.before(&s.area, &s.op, &args, &run).await
            };
            match self
                .run(
                    &s.area,
                    &s.op,
                    args.clone(),
                    Run {
                        keep_undo: false,
                        ..run
                    },
                )
                .await
            {
                Ok(v) => {
                    if info.write && !run.practice {
                        match undo_calls(&s.area, &v).or_else(|| known_way_back(&s.area, &s.op, &before, &v)) {
                            Some(mut u) => {
                                u.append(&mut back);
                                back = u;
                            }
                            None => stays.extend(v["no_undo"].as_str().map(|why| format!("{}: {why}", title_of(Some(&info), &args, &v)))),
                        }
                        again.push(Call::new(&s.area, &s.op, args));
                    }
                    rows.push(json!({ "step": names[i], "op": format!("{}/{}", s.area, s.op), "result": v }));
                    if !(run.practice && info.write) {
                        results.push((names[i].clone(), v));
                    }
                }
                Err(e) => {
                    if let Some(mut u) = e.detail.as_ref().filter(|_| info.write && !run.practice).and_then(|d| undo_calls(&s.area, d)) {
                        u.append(&mut back);
                        back = u;
                        again.push(Call::new(&s.area, &s.op, args));
                    }
                    failed = Some(
                        json!({ "step": names[i], "op": format!("{}/{}", s.area, s.op), "error": e.message, "code": e.code }),
                    );
                    last_error = Some(e);
                    break;
                }
            }
        }
        let changed = again.len();
        let (undoable, some_stay) = (!back.is_empty(), !stays.is_empty());
        if run.keep_undo && (undoable || some_stay) {
            let (by_ai, mut title) = (run.who == Who::Ai, format!("{changed} changes in one go"));
            if undoable && some_stay {
                title += &format!(", {} of them for good", stays.len());
            }
            let step = if undoable { Step { title, back, again, by_ai, stays } } else { Step::mark(title, stays.join("; "), by_ai) };
            self.keep(step, project).await;
        }
        let mut out = json!({ "ok": failed.is_none(), "steps": steps.len(), "done": rows.len(), "results": rows });
        if run.practice {
            out["practice"] = json!(true);
        } else if changed > 0 {
            out["undo"] = json!(match (undoable, some_stay) {
                (true, false) => "one step (c4_undo)",
                (true, true) => "one step (c4_undo), but some of these ops cannot be taken back: see no_undo in their results",
                (false, true) => "not possible for these ops: see no_undo in their results",
                (false, false) => "there is nothing to take back",
            });
        }
        if let Some(f) = failed {
            out["failed"] = f.clone();
            out["not_started"] = json!(steps.len() - rows.len() - 1);
            let status = last_error.as_ref().map_or(400, |e| e.status);
            let code = last_error.map_or("bad_request".to_string(), |e| e.code);
            let done = rows.len();
            return Err(AreaError::new(
                status,
                code,
                format!(
                    "Step {} ({}) failed: {} {}",
                    f["step"].as_str().unwrap_or(""),
                    f["op"].as_str().unwrap_or(""),
                    f["error"].as_str().unwrap_or(""),
                    if done == 0 {
                        "Nothing before it.".to_string()
                    } else {
                        format!("The {done} before it are done; the rest was not started.")
                    }
                ),
            )
            .with_detail(out));
        }
        Ok(out)
    }

    /// Take the last change back (`undo`), or do it again. Answers with its title. When the last change cannot be taken back
    /// nothing is done: the one before it is only taken back by [`Program::undo_older`].
    pub async fn undo(&self, undo: bool, run: Run) -> AreaResult {
        let (marks, below) = self.ctx.undo().marks();
        if undo && !marks.is_empty() {
            return Err(AreaError::new(409, "cannot_undo", passed_over(&marks, below.as_ref())).with_detail(json!({
                "cannot_be_undone": marks.iter().map(Step::shown).collect::<Vec<_>>(), "before_it": below.map(|b| b.title),
            })));
        }
        self.step(undo, run).await
    }
    /// Take back the newest change that can be taken back, and leave the ones after it that cannot. Only for somebody who
    /// was told about those.
    pub async fn undo_older(&self, run: Run) -> AreaResult {
        self.step(true, run).await
    }
    async fn step(&self, undo: bool, run: Run) -> AreaResult {
        let h = self.ctx.undo().clone();
        if h.busy() {
            return Err(AreaError::conflict("Another undo is still running."));
        }
        let Some((step, known)) = h.begin(undo) else {
            return Err(AreaError::conflict(if undo {
                "There is nothing to undo."
            } else {
                "There is nothing to do again."
            }));
        };
        let _long = h.long();
        // The step goes back into the history also when this future is dropped halfway.
        let mut held = Held { step: Some((h.clone(), step.clone(), known.clone(), undo)), started: false };
        let calls = if undo { &step.back } else { &step.again };
        // What only changes files of this computer needs no project.
        let here = calls.iter().all(|c| self.find(&c.area, &c.op).is_ok_and(|(_, i)| i.is_local() || !i.write));
        if !here {
            // Is it still about the same things? Everything is read from the controller now, not taken from memory.
            let now = match self.ctx.items_fresh().await {
                Ok(now) => now,
                Err(mut e) => {
                    let not = if undo { "Not undone" } else { "Not done again" };
                    e.message = format!("{not}, nothing was changed: the project could not be read to see if \"{}\" still fits. {}", step.title, e.message);
                    return Err(e);
                }
            };
            held.started = true;
            h.may_run(&step.title, undo, known.as_ref(), &now)?;
        }
        held.started = true;
        let (mut moves, mut ways) = (Moves::default(), Vec::new());
        let mut not_back: Vec<Value> = if undo { step.stays.iter().map(|s| json!(s)).collect() } else { vec![] };
        for (n, c) in calls.iter().enumerate() {
            // What an earlier call of this step made again has another number now.
            let mut args = c.args.clone();
            moves.apply(&c.op, &mut args);
            match self
                .run(
                    &c.area,
                    &c.op,
                    args,
                    Run {
                        keep_undo: false,
                        ..run
                    },
                )
                .await
            {
                Ok(out) => {
                    moves.learn(&c.op, &c.args, &out);
                    ways.push(undo_calls(&c.area, &out));
                    not_back.extend(out["not_back"].as_array().into_iter().flatten().cloned());
                }
                Err(mut e) => {
                    let again = n > 0 && h.whole().is_none();
                    let part = if n > 0 {
                        let word = if undo { "Undo" } else { "Redo" };
                        format!(" {n} of {} parts were already done.{}", calls.len(), if again { format!(" {word} again tries the rest once more.") } else { String::new() })
                    } else {
                        String::new()
                    };
                    e.message = format!(
                        "Could not {} \"{}\": {}{part}",
                        if undo { "undo" } else { "redo" },
                        step.title,
                        e.message
                    );
                    if again {
                        // What is left, with the numbers of now.
                        let mut rest = step.clone();
                        for (op, args) in calls_of(&mut rest.back).into_iter().chain(calls_of(&mut rest.again)) {
                            moves.apply(op, args);
                        }
                        let left = if undo { &mut rest.back } else { &mut rest.again };
                        let all = std::mem::take(left);
                        *left = all[n..].to_vec();
                        // Its answers named what does not come back, and nobody asks them again.
                        rest.stays.extend(not_back.iter().skip(step.stays.len()).filter_map(|t| t.as_str().map(str::to_string)));
                        h.follow(moves, undo);
                        let seen = if here { None } else { self.ctx.items_fresh().await.ok() };
                        held.part(rest, all, seen.as_deref());
                    } else {
                        h.follow(moves, undo);
                    }
                    return Err(e);
                }
            }
        }
        // The answers know best how this is turned around: what was made again has another number.
        let turned = ways.into_iter().collect::<Option<Vec<_>>>().map(|w| w.into_iter().rev().flatten().collect::<Vec<Call>>());
        let mut now = step.clone();
        // The rest of a step that broke off: all of it is what can be turned around, and only a part has answered now.
        let whole = h.whole();
        let turned = turned.filter(|_| whole.is_none());
        if let Some(all) = whole {
            if undo { now.back = all } else { now.again = all }
        }
        for (op, args) in calls_of(&mut now.back).into_iter().chain(calls_of(&mut now.again)) {
            moves.apply(op, args);
        }
        if let Some(mut turned) = turned {
            if undo {
                now.again = turned;
            } else {
                moves.between(calls_of(&mut step.back.clone()), calls_of(&mut turned));
                now.back = turned;
            }
        }
        h.follow(moves, undo);
        let seen = if here { None } else { self.ctx.items_sure().await.ok() };
        held.ran(now, seen.as_deref());
        let mut said = json!({ if undo { "undone" } else { "done_again" }: step.title, "calls": calls.len() });
        // Of an undo: what is not as it was. (Doing a delete again says what its own undo cannot bring back.)
        if undo || !not_back.is_empty() {
            said["not_back"] = json!(not_back);
        }
        Ok(said)
    }
}
/// Why Undo does nothing, and what it could do.
fn passed_over(marks: &[Step], below: Option<&Step>) -> String {
    let last = match marks {
        [one] => format!("The last change cannot be undone: {}.", quoted(one)),
        all => format!("The last {} changes cannot be undone: {}.", all.len(), all.iter().map(quoted).collect::<Vec<_>>().join("; ")),
    };
    let next = match below {
        Some(b) => format!("The change before {} is \"{}\". Ask the person if that one shall be taken back all the same, and only then call again with older: true.", if marks.len() == 1 { "it" } else { "them" }, b.title),
        None => "There is no other change in the list.".to_string(),
    };
    format!("Nothing was changed. {last} {next}")
}
fn quoted(s: &Step) -> String {
    format!("\"{}\" ({})", s.title, s.stays.join("; ").trim_end_matches('.'))
}
fn calls_of(l: &mut [Call]) -> Vec<(&str, &mut Value)> {
    l.iter_mut().map(|c| (c.op.as_str(), &mut c.args)).collect()
}

struct Held {
    step: Option<(crate::History, Step, Option<Known>, bool)>,
    /// From here on it is set aside when it does not come to its end.
    started: bool,
}
impl Held {
    fn part(&mut self, rest: Step, all: Vec<Call>, seen: Option<&crate::Items>) {
        if let Some((h, _, _, undo)) = self.step.take() {
            h.finish(rest, None, undo, End::Part(all, seen));
        }
    }
    fn ran(&mut self, now: Step, seen: Option<&crate::Items>) {
        if let Some((h, _, _, undo)) = self.step.take() {
            h.finish(now, None, undo, End::Ran(seen));
        }
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        if let Some((h, s, known, undo)) = self.step.take() {
            h.finish(s, known, undo, if self.started { End::Failed } else { End::NotRun });
        }
    }
}

/// The value `{"$from": "NAME.path"}` or `"$2.path.to.field"` points to, as `NAME.path`.
fn reference(v: &Value) -> Option<String> {
    match v {
        Value::Object(o) if o.len() == 1 => Some(o.get("$from")?.as_str().unwrap_or("").to_string()),
        Value::String(s) => {
            let r = s.strip_prefix('$')?;
            let (n, path) = r.split_once('.')?;
            let ok = !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit())
                && !path.is_empty()
                && !path.bytes().all(|b| b.is_ascii_digit())
                && path
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.');
            ok.then(|| r.to_string())
        }
        _ => None,
    }
}

/// The calls that take a change back, from the answer of the op.
fn undo_calls(area: &str, answer: &Value) -> Option<Vec<Call>> {
    let list = answer.get("undo")?.as_array()?;
    let calls: Option<Vec<Call>> = list
        .iter()
        .map(|c| {
            Some(Call::new(
                c.get("area").and_then(Value::as_str).unwrap_or(area),
                c.get("op")?.as_str()?,
                c.get("args").cloned().unwrap_or(json!({})),
            ))
        })
        .collect();
    calls.filter(|c| !c.is_empty())
}

/// The way back for simple ops whose answer does not say it yet. An answer with `undo` wins.
/// Adding something is not here on purpose: taking it back would also remove what a person has put
/// into it since. Only the area can check that.
fn known_way_back(area: &str, op: &str, before: &Value, answer: &Value) -> Option<Vec<Call>> {
    let is = (area, op) == ("system", "rename") && before.is_object() && answer["unchanged"] != json!(true);
    is.then(|| vec![Call::new(area, op, before.clone())])
}

/// A name for the step of an op whose help does not begin with one. The help of an op that cannot be taken lightly begins
/// with a warning.
fn own_title(info: &OpInfo) -> Option<String> {
    let rest = info.summary.strip_prefix("DESTROYS").map(|r| r.trim_start_matches([':', ' ']));
    if rest.is_none() {
        return Some(match info.name {
            "scene_member_remove" => "Take a light out of a scene",
            "scene_lights_put" => "Put lights in a scene",
            "setting_set" => "Change a setting of an agent",
            "server_event" => "Change the events of the intercom",
            "intercom_ring_set" => "Change how long a call rings",
            "touch_screen_set" => "Change the touch screens",
            "favorites" => "Change the favorites of a room",
            "color_order" => "Change the order of the Color presets",
            "history_set" => "Change how long the history is kept",
            _ => return None,
        }.into());
    }
    let rest = rest?;
    Some(match info.name {
        "macro_delete" => "Deleted the macro".into(),
        "agent_remove" => "Removed the agent".into(),
        "button_screen_remove" => "Deleted the button screen".into(),
        "user_remove" => "Removed the user".into(),
        "intercom_device_remove" => "Deleted the intercom device".into(),
        "daylight_remove" => "Deleted the Daylight program".into(),
        "screensaver_photo_remove" => "Deleted photos of the Screen Saver".into(),
        "announcement_file_remove" => "Deleted the file".into(),
        "restore_start" => "Put a backup in the place of the project".into(),
        // One that nobody named yet: the help without its warning.
        _ => { let mut c = rest.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default() }
    })
}

/// `Rename an item "Den"`. An answer can say it better itself: `undo_title`, or the name of what it changed.
pub fn title_of(info: Option<&OpInfo>, args: &Value, answer: &Value) -> String {
    if let Some(t) = answer["undo_title"].as_str() {
        return t.to_string();
    }
    let what = info.map_or("Change".into(), |i| own_title(i).unwrap_or_else(|| i.summary.to_string()));
    // One op for new and for changed: "Create a message (no id) or change one". With a number it changed one.
    let changes = what.contains("or change") && ["id", "event_id"].iter().any(|k| args.get(*k).is_some_and(|v| !v.is_null()));
    let what = what.split(['.', ':', '(', ',']).next().unwrap_or(&what).trim();
    let what = &if changes { ["Create ", "Add "].iter().find_map(|w| what.strip_prefix(w)).map_or(what.to_string(), |w| format!("Change {w}")) } else { what.to_string() };
    let mut first = what.chars();
    let what = &first.next().map(|f| f.to_uppercase().chain(first).collect::<String>()).unwrap_or_default();
    match ["name", "title", "username"].iter().find_map(|k| args.get(*k).or_else(|| answer.get(*k))?.as_str()).filter(|n| !n.is_empty()) {
        Some(n) => format!("{what} \"{n}\""),
        None => what.to_string(),
    }
}

fn references(v: &Value) -> Vec<String> {
    if let Some(r) = reference(v) {
        return vec![r];
    }
    match v {
        Value::Object(o) => o.values().flat_map(references).collect(),
        Value::Array(a) => a.iter().flat_map(references).collect(),
        _ => vec![],
    }
}

fn resolve(v: &Value, results: &[(String, Value)]) -> Result<Value, String> {
    if let Some(path) = reference(v) {
        let mut parts = path.split('.');
        let from = parts.next().unwrap_or("");
        let mut at = results
            .iter()
            .find(|(n, _)| n == from)
            .map(|(_, v)| v)
            .ok_or_else(|| format!("It needs the result of step {from}, which has none."))?;
        for p in parts {
            at = match at {
                Value::Array(a) => p.parse::<usize>().ok().and_then(|i| a.get(i)),
                other => other.get(p),
            }
            .ok_or_else(|| format!("The result of step {from} has no \"{path}\"."))?;
        }
        return Ok(at.clone());
    }
    Ok(match v {
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, v)| Ok((k.clone(), resolve(v, results)?)))
                .collect::<Result<_, String>>()?,
        ),
        Value::Array(a) => Value::Array(a.iter().map(|v| resolve(v, results)).collect::<Result<_, String>>()?),
        v => v.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An online service that cannot be reached is a warning in the log, for a person and for an AI. An answer that came
    /// but is wrong stays an error.
    #[tokio::test]
    async fn what_cannot_be_reached_is_a_warning_in_the_log() {
        const OPS: &[OpInfo] = &[OpInfo::read("ask", "Fails the way its argument says.").args("{ code: string }")];
        let set = OpSet { key: "far", ops: OPS, dispatch: |_, a, _| Box::pin(async move { Err(AreaError::new(502, a["code"].as_str().unwrap_or(""), format!("said {}", a["code"]))) }) };
        let dir = std::env::temp_dir().join(format!("c4-ctx-reach-{}", std::process::id()));
        let p = Program::new(Ctx::new(crate::CtxConfig { target: None, auto_connect: false, reconnect: false, data_dir: dir, ..Default::default() }), vec![set]);
        for (code, who, level) in [("no_reach", Run::ai(0), Level::Warn), ("offline", Run::person(0), Level::Warn), ("no_answer", Run::ai(0), Level::Warn), ("strange_answer", Run::ai(0), Level::Error), ("internal", Run::person(0), Level::Error)] {
            let e = p.run("far", "ask", json!({ "code": code }), who).await.unwrap_err();
            let said = format!("said \"{code}\" [{code}]");
            let kept = log().find(&crate::log::Filter::default(), 400).into_iter().rev().find(|e| e.text.starts_with(&said)).unwrap_or_else(|| panic!("{code} is not in the log"));
            assert_eq!((kept.level, e.only_reach()), (level, level == Level::Warn), "{code}");
        }
    }

    #[test]
    fn an_undo_step_is_called_by_what_it_changed() {
        let t = |a: Value, v: Value| title_of(None, &a, &v);
        assert_eq!(t(json!({ "name": "Den" }), json!({ "name": "Office" })), "Change \"Den\"");
        assert_eq!(t(json!({ "id": 3 }), json!({ "name": "Porch" })), "Change \"Porch\"");
        assert_eq!(t(json!({ "id": 3 }), json!({ "name": "" })), "Change");
        let save = OpInfo::write("message_save", "Create a message (no id) or change one; what is not given stays");
        let t2 = |a: Value| title_of(Some(&save), &a, &json!({ "name": "Leak" }));
        assert_eq!((t2(json!({})), t2(json!({ "id": 4 }))), ("Create a message \"Leak\"".to_string(), "Change a message \"Leak\"".to_string()));
        let gone = |name, help| title_of(Some(&OpInfo::write(name, help)), &json!({ "id": 1 }), &json!({ "name": "House Asleep" }));
        assert_eq!(gone("macro_delete", "DESTROYS: delete a macro and its script. More"), "Deleted the macro \"House Asleep\"");
        assert_eq!(gone("new_one", "DESTROYS: delete a thing. More"), "Delete a thing \"House Asleep\"");
        assert_eq!(t(json!({}), json!({ "undo_title": "Swap two devices" })), "Swap two devices");
    }
    #[test]
    fn later_steps_use_earlier_results() {
        let done = [
            ("1".to_string(), json!({ "id": 7 })),
            ("den".to_string(), json!({ "items": [{ "id": 9 }] })),
        ];
        let got = resolve(
            &json!({ "a": "$1.id", "b": [{ "$from": "den.items.0.id" }], "c": "$5 off", "d": "$1.50" }),
            &done,
        );
        assert_eq!(got.unwrap(), json!({ "a": 7, "b": [9], "c": "$5 off", "d": "$1.50" }));
        assert!(resolve(&json!("$1.name"), &done).is_err());
        assert!(resolve(&json!("$3.id"), &done).is_err());
    }
}
