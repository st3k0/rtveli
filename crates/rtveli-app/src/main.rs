//! Rtveli's desktop window.
//!
//! - `cargo run -p rtveli-app` opens the app on your data (`RTVELI_DATA_DIR` picks another place).
//! - `cargo run -p rtveli-app -- --snap shot.png --scene chat` renders a preview scene headless.
//! - `RTVELI_LOG=debug` logs what the agents and core do, to stderr.
//! - `rtveli --mcp` is the team tools' MCP server, which agents start themselves. It lives in this
//!   binary so the app is one program to ship.

mod app;
mod scenes;
mod ui;

use std::io::{self, BufReader};
use std::process::ExitCode;
use std::sync::Arc;

use rtveli_core::{Core, paths};
use rune::{AppSpec, Tx};
use tracing_subscriber::EnvFilter;

use crate::app::App;

/// The argument that runs this binary as the team tools' MCP server.
const MCP_FLAG: &str = "--mcp";

/// Rune's flags for headless runs (snapshots, layout dumps). Those must not touch real data.
const HEADLESS_FLAGS: &[&str] =
    &["--snap", "--tree", "--frames", "--trace", "--strip", "--list-scenes", "--first-pixels"];

fn headless() -> bool {
    std::env::args().any(|a| HEADLESS_FLAGS.contains(&a.as_str()))
}

fn init() -> App {
    let noop = Arc::new(|| {});
    if headless() {
        return App::new(preview_core());
    }
    let path = paths::data_dir().join(paths::DATABASE_FILE);
    match Core::open(&path, noop) {
        Ok(mut core) => {
            let error = enable_team_tools(&mut core).err();
            let mut app = App::new(core);
            app.error = error;
            app
        }
        Err(e) => {
            tracing::error!(path = %path.display(), "could not open the database: {e}");
            let mut app = App::new(preview_core());
            app.error =
                Some(format!("Could not open your data at {}: {e}. Nothing you do now will be saved.", path.display()));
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

/// Agents get the team tools by starting this same program with `--mcp`.
fn enable_team_tools(core: &mut Core) -> Result<(), String> {
    let program = std::env::current_exe().map_err(|e| format!("Team tools are off: {e}"))?;
    core.enable_team_tools(program, vec![MCP_FLAG.into()])
        .map_err(|e| format!("Team tools are off, so agents can't hand off work: {e}"))
}

/// Agents wake the window from their own threads; `poll` then applies what they reported.
fn setup(app: &mut App, wake: rune::Waker) {
    app.core.set_wake(wake);
}

fn poll(app: &mut App, _time: f64, _tx: &mut Tx) -> bool {
    app.core.poll()
}

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some(MCP_FLAG) {
        return serve_team_tools();
    }
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_env("RTVELI_LOG").unwrap_or_else(|_| EnvFilter::new("warn")))
        .with_writer(std::io::stderr)
        .init();
    rune::run(AppSpec::<App> {
        scenes: scenes::SCENES,
        setup: Some(setup),
        poll: Some(poll),
        min_size: Some((720.0, 480.0)),
        ..AppSpec::new("Rtveli", (1040.0, 700.0), init, ui::view)
    });
    ExitCode::SUCCESS
}

/// `rtveli --mcp`: speak MCP on stdin and stdout for an agent, relaying to the window's hub.
/// Nothing else may write to stdout here.
fn serve_team_tools() -> ExitCode {
    let (Ok(addr), Ok(token)) = (std::env::var(rtveli_hub::ENV_ADDR), std::env::var(rtveli_hub::ENV_TOKEN)) else {
        eprintln!("rtveli --mcp is started by Rtveli's agents, not by hand.");
        return ExitCode::FAILURE;
    };
    match rtveli_hub::shim::run(BufReader::new(io::stdin().lock()), io::stdout().lock(), &addr, &token) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rtveli --mcp: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
