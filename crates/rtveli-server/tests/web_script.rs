//! The web client's scripts parse: a syntax error stops the whole client from loading, and nothing
//! else here would notice. Skipped where Node isn't installed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::process::Command;

#[test]
fn the_web_client_parses() {
    for file in [
        "app.js",
        "workflow.js",
        "workflow_panel.js",
        "workflow_runs.js",
        "workflow_pointer.js",
        "workflow_undo.js",
        "workflow_select.js",
        "workflow_kinds.js",
        "workflow_split.js",
        "workflow_start.js",
        "workflow_tools.js",
    ] {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/web").join(file);
        let Ok(out) = Command::new("node").arg("--check").arg(&script).output() else {
            eprintln!("node isn't installed: not checked");
            return;
        };
        assert!(out.status.success(), "{file} doesn't parse:\n{}", String::from_utf8_lossy(&out.stderr));
    }
}
