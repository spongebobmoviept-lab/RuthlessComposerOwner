//! What every screen of the program gets.
//!
//! * [`Area`]: a screen (System Design, Connections, ...) or a pane of one.
//! * [`Cx`]: handed to every call of an area: the controller through [`Ops`], what is selected
//!   everywhere ([`Shared`]), messages to other areas, undo, settings, toasts.
//! * [`Module`]: what an owner's crate hands to the program: its areas and its ops.
//! * [`log`]: the one log of the program.
//! * [`record`]: recorded sessions, so tests need no controller.
//!
//! The rule for drawing: never wait. `cx.read(..)` answers at once with what is known, and the
//! frame is drawn again when the controller has answered.
pub mod log;
pub mod ops;
pub mod record;
pub mod script;
mod house;
mod kinds;
mod run;
mod signal;
#[cfg(feature = "testing")]
pub mod testing;
mod undo;

pub use c4_ctx::{self, AreaError, AreaResult, Ctx, CtxConfig, OpInfo, Value, json};
pub use ops::{Job, Jobs, Live, Loaded, OpSet, Ops, STOPPED};
pub use script::{Action, EventRef, ScriptPos, StepKind};
pub use house::{follow_house, know_keys};
pub use kinds::kind_name;
pub use run::Run;
pub use signal::Signal;
pub use undo::{Call, Far, Step, Undo, said};

use egui::{Context, KeyboardShortcut, Ui};
use kit::{Icon, toast};
use std::collections::BTreeMap;

/// Where an area is shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    /// A screen of its own, with a button in the navigation.
    Page,
    /// A pane at the right of another area's page (`actions` beside `script`).
    Beside(&'static str),
    /// A page that is opened from the menu only (Settings, Account).
    Hidden,
}

/// One thing the user can do: it appears in the menu, has the shortcut, and can be run by name
/// from tests and from an AI.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    /// `"system.rename"`. The part before the dot is the area key.
    pub id: &'static str,
    pub title: String,
    pub icon: Icon,
    /// The menu it stands in: `"Edit"`, `"View"`. Empty: in no menu, but it can still be run.
    pub menu: &'static str,
    pub shortcut: Option<KeyboardShortcut>,
    /// A second key for the same thing. The menu shows the first one, the list of keys (F1) both.
    pub also_key: Option<KeyboardShortcut>,
    /// A key that the page handles itself and that is only written in the menu, because it works where the keyboard is
    /// and not everywhere: `"Del"`. Nothing in the frame acts on it.
    pub shown_key: &'static str,
    /// One sentence for a command that is easily misread, shown when the pointer rests on it in a menu.
    pub about: &'static str,
    /// Why it cannot be run now, in plain words. `None`: it can.
    pub off: Option<String>,
    pub checked: Option<bool>,
}
impl Command {
    pub fn new(id: &'static str, title: impl Into<String>, icon: Icon) -> Command { Command { id, title: title.into(), icon, menu: "", shortcut: None, also_key: None, shown_key: "", about: "", off: None, checked: None } }
    pub fn menu(mut self, menu: &'static str) -> Self { self.menu = menu; self }
    pub fn key(mut self, modifiers: egui::Modifiers, key: egui::Key) -> Self { self.shortcut = Some(KeyboardShortcut::new(modifiers, key)); self }
    pub fn or_key(mut self, modifiers: egui::Modifiers, key: egui::Key) -> Self { self.also_key = Some(KeyboardShortcut::new(modifiers, key)); self }
    pub fn shows_key(mut self, key: &'static str) -> Self { self.shown_key = key; self }
    pub fn about(mut self, text: &'static str) -> Self { self.about = text; self }
    /// Switched off unless `ok`; `why` is shown to the user.
    pub fn only_if(mut self, ok: bool, why: &str) -> Self { if !ok { self.off = Some(why.to_string()) } self }
    pub fn checked(mut self, on: bool) -> Self { self.checked = Some(on); self }
}

/// What areas tell each other. Send with [`Cx::publish`]; every area whose
/// [`Area::accepts`] says yes gets it in [`Area::receive`] on the next frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    /// Go to a project item. `area` empty: stay on this screen if it can show items.
    OpenItem { area: &'static str, id: i64 },
    /// Go to the script of an event, and to one of its steps.
    OpenScript { event: EventRef, step: Option<i64> },
    /// Put this action into the script that is open, at `Shared::position`.
    Insert(Action),
    /// Show this step of a script in the actions pane, to change it.
    EditStep { event: EventRef, step: i64, action: Action },
    /// Replace the step that was sent with `EditStep`.
    ReplaceStep { event: EventRef, step: i64, action: Action },
    /// Show another screen.
    Show(&'static str),
    /// Run a command by its id.
    Run(String),
    /// Look for this everywhere (the Find screen).
    Find(String),
    /// Anything else between two areas that know each other.
    Other { to: &'static str, what: &'static str, data: Value },
}

/// What is selected and open, for every area to read. Change it when the user does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shared {
    /// Name of the open project; empty until it was read.
    pub project: String,
    /// The project items selected last, on any screen.
    pub items: Vec<i64>,
    /// The event whose script is open.
    pub event: Option<EventRef>,
    /// Where the next action goes in that script.
    pub position: ScriptPos,
    /// The pages there are, in their order.
    pub pages: Vec<PageInfo>,
    /// Every command there is now, with the name of its page; empty: of the open page or of the whole
    /// program. Only fresh for who sets `wants_commands` in every frame (the command search, an AI).
    pub commands: Vec<(Command, String)>,
    pub wants_commands: bool,
    /// The keys that go to a screen, with its name, in their order.
    pub go: Vec<(KeyboardShortcut, String)>,
    /// Clicked while no system was open: this page opens as soon as one is.
    pub after_connect: Option<&'static str>,
    /// A short notice of an area for the status bar, on every page: `"1 driver update is waiting"`. By area key; a click
    /// goes to that area. Take it out when it no longer holds.
    pub notes: BTreeMap<&'static str, String>,
}
impl Shared {
    /// Another project: nothing is selected or open any more.
    pub fn leave(&mut self) { *self = Shared { pages: std::mem::take(&mut self.pages), go: std::mem::take(&mut self.go), after_connect: self.after_connect, ..Default::default() } }
}
/// A page as others name it.
#[derive(Clone, Debug, PartialEq)]
pub struct PageInfo { pub key: &'static str, pub name: String, pub icon: Icon, /// Also there without a controller.
    pub alone: bool }

/// Small things an area remembers between runs. Never put secrets here.
#[derive(Clone, Debug, Default)]
pub struct Settings { pub all: BTreeMap<String, Value>, pub changed: bool }
impl Settings {
    pub fn get(&self, key: &str) -> Option<&Value> { self.all.get(key) }
    pub fn flag(&self, key: &str) -> bool { self.get(key).and_then(Value::as_bool).unwrap_or(false) }
    /// Keys start with the area key: `"system.show_hidden"`.
    pub fn set(&mut self, key: &str, value: impl Into<Value>) {
        let v = value.into();
        if self.all.get(key) != Some(&v) { self.all.insert(key.to_string(), v); self.changed = true }
    }
}

/// Given to every call of an area.
pub struct Cx<'a> {
    pub ctx: &'a Context,
    pub ops: &'a Ops,
    pub shared: &'a mut Shared,
    pub settings: &'a mut Settings,
    pub undo: &'a mut Undo,
    pub outbox: &'a mut Vec<Msg>,
}
/// How bad the log takes an error that is shown to the person.
fn shown_as(e: &AreaError) -> log::Level { if e.only_reach() { log::Level::Warn } else { log::Level::Error } }
impl Cx<'_> {
    /// What the controller says, as JSON. See [`Ops::read`].
    pub fn read(&self, area: &str, op: &str, args: Value) -> Loaded<Value> { self.ops.read(area, op, args) }
    /// Start a change. Keep the [`Job`] and ask it for the result.
    pub fn run(&self, area: &str, op: &str, args: Value) -> Job { self.ops.run(area, op, args) }
    pub fn publish(&mut self, m: Msg) { self.outbox.push(m); self.ctx.request_repaint() }
    pub fn ok(&self, text: impl Into<String>) { toast::ok(self.ctx, text) }
    /// Show an error to the user, in the words the op gave it, and log it. What only could not be reached is shown the
    /// same way, and is a warning in the log: it does not raise the error count.
    pub fn error(&self, e: &AreaError) { log::log().push(log::Entry::new(shown_as(e), log::Source::Ui, "shown", &e.message)); toast::error(self.ctx, e.message.clone()) }
    /// Remember how to take a change back. Call it when the change is confirmed, not before.
    pub fn did(&mut self, title: impl Into<String>, back: Call, again: Call) { self.undo.push(Step { title: title.into(), back: vec![back], again: vec![again] }) }
}

/// One live event: from the Director, from the session, or from an op that reports progress.
#[derive(Clone, Debug)]
pub struct LiveEvent {
    /// `"event"`, `"status"` or `"area"`.
    pub kind: &'static str,
    /// `OnVariableChanged`, `status`, `tools.backup`.
    pub name: String,
    pub data: Value,
}

/// A screen, or a pane of one.
#[allow(unused_variables)]
pub trait Area {
    /// Short and fixed: `"system"`.
    fn key(&self) -> &'static str;
    /// What the user reads: `"System Design"`.
    fn name(&self) -> &'static str;
    fn icon(&self) -> Icon;
    fn place(&self) -> Place { Place::Page }
    /// Order in the navigation, small first.
    fn order(&self) -> i32 { 50 }
    /// The page is of use without a controller, too.
    fn alone(&self) -> bool { false }
    /// Draw. Fills the rectangle it gets. Never waits.
    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx);
    /// Windows of this area that may stand over any page. Called in every frame for every area, also while another page is
    /// open: with nothing to show it must do nothing and ask for nothing.
    fn over(&mut self, ctx: &Context, cx: &mut Cx) {}
    /// What the user can do now. Asked while the area is on screen.
    fn commands(&self, cx: &Cx) -> Vec<Command> { Vec::new() }
    /// What can be done from every screen, for example open one of its pages. Asked while the area is
    /// not on screen; running one shows the area first.
    fn anywhere(&self) -> Vec<Command> { Vec::new() }
    /// Run one of them.
    fn run(&mut self, id: &str, cx: &mut Cx) {}
    /// Which messages this area wants.
    fn accepts(&self, m: &Msg) -> bool { false }
    fn receive(&mut self, m: Msg, cx: &mut Cx) {}
    /// The live events this area wants, by the start of their name (`"OnVariableChanged"`,
    /// `"tools."`). Reads are refreshed by themselves; this is for values that move.
    fn events(&self) -> &'static [&'static str] { &[] }
    fn on_event(&mut self, e: &LiveEvent, cx: &mut Cx) {}
}

/// What the shell owner adds to the frame around the areas. Everything is optional.
#[allow(unused_variables)]
pub trait Shell {
    /// Shown instead of the areas while there is no session. Return `false` for the plain one.
    fn start(&mut self, ui: &mut Ui, cx: &mut Cx) -> bool { false }
    /// More at the right end of the status bar, from the edge inwards.
    fn status(&mut self, ui: &mut Ui, cx: &mut Cx) {}
    /// A docked panel at the bottom (Live Log). Return its wanted height while it is open.
    fn dock(&self) -> Option<f32> { None }
    fn dock_ui(&mut self, ui: &mut Ui, cx: &mut Cx) {}
    /// Dialogs over everything (Settings, Connect an AI).
    fn overlay(&mut self, ctx: &Context, cx: &mut Cx) {}
    fn commands(&self, cx: &Cx) -> Vec<Command> { Vec::new() }
    /// Whether File > Exit would ask something now: then the button of the window asks it too.
    fn asks_at_exit(&self, cx: &Cx) -> bool { false }
    fn run(&mut self, id: &str, cx: &mut Cx) {}
    /// `Msg::Other { to: "shell", what, data }`. `connect` (`{ address, name? }`): open this system, after the question whether
    /// the open one can be left.
    fn receive(&mut self, what: &str, data: &Value, cx: &mut Cx) {}
}

/// What one owner's crate gives to the program: `pub fn module() -> Module`.
#[derive(Default)]
pub struct Module { pub areas: Vec<Box<dyn Area>>, pub ops: Vec<OpSet>, pub shell: Option<Box<dyn Shell>> }
impl Module {
    pub fn new() -> Module { Module::default() }
    pub fn area(mut self, a: impl Area + 'static) -> Self { self.areas.push(Box::new(a)); self }
    /// `ops(op_set!(c4_area_system))`
    pub fn ops(mut self, o: OpSet) -> Self { self.ops.push(o); self }
    pub fn shell(mut self, s: impl Shell + 'static) -> Self { self.shell = Some(Box::new(s)); self }
}
