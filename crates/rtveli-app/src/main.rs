//! Rtveli's desktop window.
//!
//! - `cargo run -p rtveli-app` opens the app on your data (`RTVELI_DATA_DIR` picks another place).
//! - `cargo run -p rtveli-app -- --snap shot.png --scene chat` renders a preview scene headless.
//! - `RTVELI_LOG=debug` logs what the agents and core do, to stderr.

mod app;
mod scenes;
mod ui;

use std::sync::Arc;

use rtveli_core::{Core, paths};
use rune::{AppSpec, Tx};
use tracing_subscriber::EnvFilter;

use crate::app::App;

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
        Ok(core) => App::new(core),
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

/// Agents wake the window from their own threads; `poll` then applies what they reported.
fn setup(app: &mut App, wake: rune::Waker) {
    app.core.set_wake(wake);
}

fn poll(app: &mut App, _time: f64, _tx: &mut Tx) -> bool {
    app.core.poll()
}

fn main() {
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
}

#[cfg(test)]
mod tests;
