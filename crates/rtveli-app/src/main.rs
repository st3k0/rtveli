//! Rtveli's desktop window.
//!
//! - `cargo run -p rtveli-app` opens the app on your data (`RTVELI_DATA_DIR` picks another place).
//! - `cargo run -p rtveli-app -- --snap shot.png --scene chat` renders a preview scene headless;
//!   with `--connect LINK` too, on that server's workspace (the `people` scene shows its people).
//! - `RTVELI_LOG=debug` logs what the agents and core do, to stderr.
//! - `cargo run -p rtveli-app -- --demo` opens a separate demo workspace with scripted agents,
//!   channels and workflows (`RTVELI_DEMO=1` works too). Those agents are `rtveli --demo-agent`.
//! - `cargo run -p rtveli-app -- --connect https://rtveli.example.com/#token=…` opens a server's
//!   workspace, and remembers it for the next start. Disconnect in Settings to come back.
//! - `rtveli --version` prints the version and exits.
//! - `rtveli --mcp` is the team tools' MCP server, which agents start themselves. It lives in this
//!   binary so the app is one program to ship.

mod app;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod pages;
mod scenes;
mod ui;

use std::io::{self, BufReader};
use std::process::ExitCode;
use std::sync::Arc;

use rtveli_core::{Core, Workspace, demo, paths};
use rtveli_remote::Link;
use rune::{AppSpec, KeyEvent, Tx};
use tracing_subscriber::EnvFilter;

use crate::app::{App, MCP_FLAG, Notifier, Opener, Places};

/// Rune's flags for headless runs (snapshots, layout dumps). Those must not touch real data.
const HEADLESS_FLAGS: &[&str] =
    &["--snap", "--tree", "--frames", "--trace", "--strip", "--list-scenes", "--first-pixels"];

fn headless() -> bool {
    std::env::args().any(|a| HEADLESS_FLAGS.contains(&a.as_str()))
}

/// Whether this is the demo workspace.
fn demo_mode() -> bool {
    std::env::args().any(|a| a == "--demo") || std::env::var("RTVELI_DEMO").as_deref() == Ok("1")
}

/// The link given with `--connect`, if any.
fn connect_arg() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == "--connect").and_then(|i| args.get(i + 1).cloned())
}

/// Open the workspace: a server's when asked for (or connected to last time), else this
/// computer's.
fn init() -> App {
    if headless() {
        return preview();
    }
    let mut app = open();
    app.apply_language();
    app.notifier = if app.prefs.notifications { Notifier::System } else { Notifier::Off };
    app.opener = Opener::System;
    // Phones paired before come back when the switch was left on.
    app.resume_phones();
    // A Mac app from a release looks for new versions; a build from source doesn't.
    app.start_updates();
    if app.first_run() {
        app.check_programs();
    }
    app
}

/// The workspace to show: the server connected to last (or named), else this computer's.
fn open() -> App {
    let data = if demo_mode() { paths::data_dir().join("demo") } else { paths::data_dir() };
    let places = Places::new(data, demo_mode());
    // In the chosen language from the start: what goes wrong while opening says so in it.
    rtveli_i18n::use_language(rtveli_i18n::pick(places.prefs().language.as_deref(), &rtveli_i18n::system_languages()));
    let mut problem = None;
    let link = match connect_arg().map(|text| Link::parse(&text)) {
        Some(Ok(link)) => {
            if let Err(e) = places.save_link(&link) {
                tracing::warn!("could not remember the server: {e}");
            }
            Some(link)
        }
        Some(Err(e)) => {
            problem = Some(e.to_string());
            None
        }
        None => places.saved_link(),
    };
    if let Some(link) = link {
        let server = link.host().to_string();
        match places.open_server(link, Arc::new(|| {})) {
            Ok(remote) => return App::with(remote, Some(places)),
            Err(e) => {
                problem = Some(rtveli_i18n::trf(
                    "{error} Showing this computer's workspace; connect again from the sidebar.",
                    &[("error", &e)],
                ));
                tracing::warn!(%server, "could not connect");
            }
        }
    }
    let (core, opened) = match places.open_here(Arc::new(|| {})) {
        Ok((core, opened)) => (Box::new(core) as Box<dyn Workspace>, opened),
        Err(e) => (Box::new(preview_core()) as Box<dyn Workspace>, Some(e)),
    };
    let mut app = App::with(core, Some(places));
    app.error = problem.or(opened);
    app
}

/// What headless runs draw: an in-memory workspace, or with `--connect`, that server's (nothing
/// is saved, so the next start doesn't go there).
fn preview() -> App {
    let Some(text) = connect_arg() else { return App::new(preview_core()) };
    match Link::parse(&text)
        .map_err(|e| e.to_string())
        .and_then(|link| rtveli_remote::Remote::connect(link, Arc::new(|| {})).map_err(|e| e.to_string()))
    {
        Ok(remote) => App::new(remote),
        Err(e) => {
            let mut app = App::new(preview_core());
            app.error = Some(e);
            app
        }
    }
}

fn preview_core() -> Core {
    match Core::in_memory(Arc::new(|| {})) {
        Ok(core) => core,
        // An in-memory SQLite database only fails to open when memory is gone.
        Err(e) => panic!("could not create an in-memory database: {e}"),
    }
}

/// Agents wake the window from their own threads; `poll` then applies what they reported.
fn setup(app: &mut App, wake: rune::Waker) {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    NATIVE.with(|native| native.borrow_mut().wake = Some(wake.clone()));
    app.math.set_waker(wake.clone());
    app.set_wake(wake);
}

fn poll(app: &mut App, time: f64, tx: &mut Tx) -> bool {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    start_pages(app);
    let mut changed = app.poll();
    // What's typed is kept a moment after typing stops: the window wakes then to write it.
    if let Some(wait) = app.keep_drafts_soon(time) {
        tx.wake_after(wait);
    }
    // A look for a new version, when one is due; the window wakes to ask again.
    let (looked, wait) = app.updates_soon();
    changed |= looked;
    if let Some(wait) = wait {
        tx.wake_after(wait);
    }
    // Restart to update put the new version in place: quit, and start again (the same arguments,
    // so `--demo` stays), opening the new bundle at the same path once this process has exited.
    // Quitting skips `on_close`, so drafts are kept first.
    if app.take_relaunch() {
        app.closing();
        tx.relaunch();
    }
    changed
}

/// The window and what wakes it, as Rune hands them over: the browser panel's pages are made
/// with them. Only the UI thread touches either.
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[derive(Default)]
struct Native {
    window: Option<rune::WindowHandle>,
    wake: Option<rune::Waker>,
    /// A window came (or came again) since the pages were made.
    fresh: bool,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
thread_local! {
    static NATIVE: std::cell::RefCell<Native> = std::cell::RefCell::default();
}

/// Once there's a window, the browser panel can show pages: in it, over the panel.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn start_pages(app: &mut App) {
    NATIVE.with(|native| {
        let mut native = native.borrow_mut();
        if !native.fresh {
            return;
        }
        if let (Some(window), Some(wake)) = (native.window.clone(), native.wake.clone()) {
            native.fresh = false;
            app.pages = Some(Box::new(pages::WebPages::new(window, wake)));
            app.browser.available = true;
        }
    });
}

/// Keys no control took: Cmd+K opens the palette (and closes it), ⇧⌘B folds the list away and
/// ⌥⌘I the details; the rest are on the shortcut sheet (⌘/, `app::SHORTCUTS`).
pub(crate) fn on_key(app: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    let plain = !key.mods.shift && !key.mods.alt;
    if key.is_command('k') && plain {
        app.toggle_palette();
        return true;
    }
    if key.is_command('/') || key.is_command('?') {
        app.toggle_shortcuts();
        return true;
    }
    if key.is_command('f') && plain {
        app.search();
        return true;
    }
    if key.is_command('n') && plain && app.core.place().can_manage() {
        app.new_agent();
        return true;
    }
    if key.is_command('0') && plain {
        app.open_needs();
        return true;
    }
    if plain && let rune::Key::Command(digit @ '1'..='9') = key.key {
        return app.open_nth_chat(digit as usize - '0' as usize);
    }
    if app.workflow_history_key(key) {
        return true;
    }
    // With a control focused, the editor heard ⌘D first; a text field keeps it.
    if tx.focused().is_none() && app.workflow_duplicate_key(key) {
        return true;
    }
    if key.key == rune::Key::Escape && !key.mods.cmd && plain {
        return app.escape();
    }
    if rune_kit::shell::is_sidebar_toggle(key) {
        app.toggle_left();
        return true;
    }
    if key.is_command('i') && key.mods.alt && !key.mods.shift {
        app.toggle_right();
        return true;
    }
    if key.is_command('b') && key.mods.alt && !key.mods.shift {
        app.toggle_panel();
        return true;
    }
    false
}

fn on_focus(app: &mut App, focused: bool, _tx: &mut Tx) {
    app.focus_changed(focused);
}

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some(MCP_FLAG) => return serve_team_tools(),
        Some(demo::AGENT_FLAG) => return serve_demo_agent(),
        Some("--version" | "-V") => {
            println!("rtveli {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_env("RTVELI_LOG").unwrap_or_else(|_| EnvFilter::new("warn")))
        .with_writer(std::io::stderr)
        .init();
    // The Dock shows Rtveli's own icon: a program run as it is, outside a bundle, has none.
    if let Err(error) = rune::set_app_icon(include_bytes!("../../../assets/logo/rtveli-app-icon.svg").as_slice()) {
        tracing::warn!(%error, "the Dock icon wasn't set");
    }
    rune::App::new(AppSpec::<App> {
        scenes: scenes::SCENES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        min_size: Some((720.0, 480.0)),
        ..AppSpec::new(if demo_mode() { "Rtveli Demo" } else { "Rtveli" }, (1240.0, 760.0), init, ui::view)
    })
    .on_focus(on_focus)
    .on_close(|app, _| app.closing())
    .on_window(|window| {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        NATIVE.with(|native| {
            let mut native = native.borrow_mut();
            native.window = Some(window.clone());
            native.fresh = true;
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = window;
    })
    // A Mac window is made able to show what's behind it, so Transparency turns on and off at
    // once; with it off, the window's colour is drawn opaque over everything.
    .window_options(rune::WindowOptions { transparent: cfg!(target_os = "macos"), ..rune::WindowOptions::default() })
    .run();
    ExitCode::SUCCESS
}

/// `rtveli --demo-agent`: a scripted agent that answers like a teammate, over ACP on stdin and
/// stdout.
fn serve_demo_agent() -> ExitCode {
    use rtveli_agents::scripted::{self, Options, Persona};
    let options = Options {
        persona: Persona::Demo,
        delay: std::time::Duration::from_millis(35),
        limited: false,
        resumable: false,
        mcp_http: false,
        steerable: false,
        compacts: scripted::Compacts::No,
    };
    match scripted::run(BufReader::new(io::stdin()), io::stdout().lock(), &options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rtveli --demo-agent: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `rtveli --mcp`: speak MCP on stdin and stdout for an agent, relaying to the window's hub.
/// Nothing else may write to stdout here.
fn serve_team_tools() -> ExitCode {
    let (Ok(addr), Ok(token)) = (std::env::var(rtveli_hub::ENV_ADDR), std::env::var(rtveli_hub::ENV_TOKEN)) else {
        eprintln!("rtveli --mcp is started by Rtveli's agents, not by hand.");
        return ExitCode::FAILURE;
    };
    match rtveli_hub::shim::run(
        BufReader::new(io::stdin().lock()),
        io::stdout().lock(),
        &addr,
        &token,
        rtveli_hub::pages_from_env(),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rtveli --mcp: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
