// On Windows, build as a GUI program so launching the app never opens a console window.
// Headless/CLI modes (the AI tools pipe, --steps) talk over stdio pipes their parent provides,
// which still work; everything is also written to the log file, so no console is needed.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use area::{Live, Ops, log};
use composer::{App, modules, pilot::Pilot, saved};
use std::path::PathBuf;

const HELP: &str = "composer [options]
  --area KEY         start on this screen (system, connections, script, ...)
  --size WxH         window size (default: as it was the last time, at first 1440x900)
  --at X,Y           where the window opens
  --max              as large as the screen
  --item ID          open this item of the project
  --theme NAME       dark, light, black, classic
  --tape FILE        use a recorded session instead of a controller
  --record FILE      write down what the controller answers, with made-up names
  --steps STEPS      work the program by name, then close it (see src/pilot.rs)
  --steps -          the same from standard input, one JSON line per step, each answered (see src/hand.rs)
  --shot FILE        save a picture after the steps
  --gallery          every widget on one page
  --log              also print the log here
  --mcp              no window: the connection for an AI (composer --mcp --help says more)
The controller comes from C4_HOST, C4_CERT and C4_KEY, or from the start screen.";

#[cfg(feature = "ui-shell")]
fn ask_up() -> bool { ui_shell::door::ask_up() }
#[cfg(not(feature = "ui-shell"))]
fn ask_up() -> bool { false }

fn main() -> eframe::Result {
    // Before anything else: a virtual Director starts this program for every driver it unpacks, in place of a shell with a window.
    if let Some(code) = c4_area_lab::shell::as_shell() { std::process::exit(code) }
    area::c4_ctx::c4_core::cloud::ensure_control4_files();
    // An AI that writes a plan starts this program once more for its tools: no window, only a pipe.
    #[cfg(feature = "ui-plan")]
    if std::env::args().nth(1).as_deref() == Some(ui_plan::tools::FLAG) {
        if let Err(e) = ui_plan::tools::serve(std::env::args().nth(2)) { eprintln!("{e}"); std::process::exit(1) }
        return Ok(());
    }
    // What an AI starts: it joins the window that is open, or works by itself when there is none.
    if std::env::args().nth(1).as_deref() == Some("--mcp") {
        std::process::exit(if c4_mcp::cli::run(std::env::args_os().skip(2).collect()) == std::process::ExitCode::SUCCESS { 0 } else { 1 });
    }
    // The network tools for a window in a closed test network: this one stands in the real one.
    #[cfg(all(unix, feature = "ui-net"))]
    if std::env::args().nth(1).as_deref() == Some(ui_net::outside::FLAG) {
        if let Err(e) = ui_net::outside::serve(&std::env::args().nth(2).unwrap_or_else(|| "show".into())) { eprintln!("{e}"); std::process::exit(1) }
        return Ok(());
    }
    let mut args = std::env::args().skip(1);
    let (mut at, mut max, mut item, mut hand) = (None::<(f32, f32)>, false, None::<i64>, false);
    let (mut area, mut size, mut theme, mut tape, mut record, mut steps, mut gallery, mut print) = (None, None::<(f32, f32)>, None, None, None::<PathBuf>, String::new(), false, false);
    while let Some(a) = args.next() {
        let mut next = || args.next().unwrap_or_else(|| { eprintln!("{a} needs a value\n{HELP}"); std::process::exit(2) });
        match a.as_str() {
            "--area" => area = Some(next()),
            "--size" => { let v = next(); size = v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).or(size) }
            "--at" => at = next().split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))),
            "--max" => max = true,
            "--item" => item = next().parse().ok(),
            "--theme" => theme = Some(next()),
            "--tape" => tape = Some(PathBuf::from(next())),
            "--record" => record = Some(PathBuf::from(next())),
            "--steps" => match next() { s if s == "-" => hand = true, s => steps = s + ";" + &steps },
            "--shot" => steps += &format!(";shot:{}", next()),
            "--gallery" => gallery = true,
            "--log" => print = true,
            "--help" | "-h" => { println!("{HELP}"); return Ok(()) }
            _ => { eprintln!("unknown option {a}\n{HELP}"); std::process::exit(2) }
        }
    }
    // However the window ends, even torn away together with its screen: what it started ends with it.
    struct End;
    impl Drop for End { fn drop(&mut self) { c4_ai::end_all() } }
    let _end = End;
    // A second click on the icon. With options it is a test or a wish of its own: that opens a window in any case.
    let _only = if std::env::args_os().len() > 1 { None } else {
        match composer::only_one::place(&saved::config_dir(), std::env::var_os(composer::only_one::AFTER).is_some(), ask_up) {
            composer::only_one::Place::Mine(f) => f,
            composer::only_one::Place::Shown => return Ok(()),
        }
    };
    // Steps that are clicked by themselves cannot click in a window of the system.
    kit::files::system(steps.is_empty() && !hand);
    log::install();
    if let Err(e) = log::log().to_file(saved::log_dir()) { eprintln!("the log file cannot be written: {e}") }
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| { log::log().push(log::Entry::new(log::Level::Error, log::Source::App, "panic", &format!("{p}\n{}", std::backtrace::Backtrace::force_capture()))); old(p) }));

    use composer::window::{self, LEAST, Stood};
    // As it stood the last time, unless this start says something about it. A run by steps is the same every time.
    let by_itself = hand || !steps.trim_matches([';', ' ']).is_empty();
    let stood = if by_itself || size.is_some() || at.is_some() || max { Stood { size: size.unwrap_or(window::FIRST), max, ..Default::default() } } else { saved::Saved::load(&saved::config_dir()).window.unwrap_or_default() };
    // The window title carries the edition too, so the homeowner build is never mistaken for the dealer one.
    #[cfg(feature = "owner")]
    const TITLE: &str = "Composer — Homeowner Edition";
    #[cfg(not(feature = "owner"))]
    const TITLE: &str = "Composer";
    let mut viewport = stood.begin(egui::ViewportBuilder::default().with_min_inner_size([LEAST.0, LEAST.1]).with_title(TITLE).with_app_id("c4composer"));
    if let Some((x, y)) = at { viewport = viewport.with_position([x, y]) }
    // On Windows and on a Mac the program file and the app carry it. The picture is made by package/macos/icon.py.
    #[cfg(target_os = "linux")]
    if let Ok(i) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")) { viewport = viewport.with_icon(i) }
    let slot = std::sync::Arc::new(std::sync::Mutex::new(None::<Ops>));
    let keep = slot.clone();
    let recording = record.is_some();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| eframe::run_native(TITLE, eframe::NativeOptions { viewport, ..Default::default() }, Box::new(move |cc| {
        composer::display::watch(cc);
        composer::parting::listen(cc);
        window::put_right(cc, &stood);
        let tape = tape.map(|p| area::record::Recording::load(&p).map_err(|e| format!("{}: {e}", p.display()))).transpose()?;
        let mut app = App::new(&cc.egui_ctx, modules::modules(), |sets| match tape {
            Some(t) => Ops::recorded(t),
            None => Ops::live(Live { ctx: area::Ctx::from_env(), sets }, recording),
        }, Some(saved::config_dir()));
        if !by_itself {
            // Not held on to: the window is gone when it is closed.
            let w = cc.winit_window().map(std::sync::Arc::downgrade);
            if cfg!(target_os = "macos") { app.keep_window_asking(move || w.as_ref().and_then(|w| w.upgrade()).is_some_and(|w| w.is_maximized())) } else { app.keep_window(stood.max) }
        }
        *keep.lock().unwrap() = Some(app.ops.clone());
        if let Some(a) = &area && !app.show_area(a) { return Err(format!("this build has no screen \"{a}\"").into()) }
        if let Some(id) = item { composer::live::open_again(&mut app, id) }
        if let Some(t) = theme { let p = kit::theme::Preset::named(&t).ok_or("no such theme")?; app.set_theme(&cc.egui_ctx, |t| t.preset = p) }
        if hand { let o = app.ops.clone(); cc.egui_ctx.add_plugin(composer::hand::Hand::new(&cc.egui_ctx, move || o.running())) }
        if !steps.trim_matches([';', ' ']).is_empty() { let o = app.ops.clone(); cc.egui_ctx.add_plugin(Pilot::new(&steps, move || o.running() > 0)?) }
        Ok(Box::new(if gallery { app.gallery() } else { app }))
    }))));
    // The window library cannot go on without a screen: some versions of it panic, some give an error.
    let r = match r {
        Ok(Err(_)) | Err(_) if composer::display::gone() => composer::display::over(),
        Ok(r) => r,
        Err(p) => std::panic::resume_unwind(p),
    };
    let ops = slot.lock().unwrap().take();
    if let (Some(path), Some(rec)) = (record, ops.as_ref().and_then(|o| o.recording())) { match rec.save(&path) { Ok(()) => println!("recorded {} answers to {}", rec.answers.len(), path.display()), Err(e) => eprintln!("{}: {e}", path.display()) } }
    if print { for e in log::log().find(&log::Filter::default(), log::KEEP) { println!("{}", e.line()) } }
    if composer::pilot::failed() { std::process::exit(3) }
    if let Err(e) = r {
        log::log().push(log::Entry::new(log::Level::Error, log::Source::App, "window", &e.to_string()));
        if composer::display::opened() { eprintln!("Composer had to close: {e}") } else { eprintln!("Composer could not open its window. Is there a screen? ({e})") }
        drop(_end);
        std::process::exit(1)
    }
    Ok(())
}
