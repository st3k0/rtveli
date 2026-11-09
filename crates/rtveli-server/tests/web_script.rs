//! The web client's script parses: a syntax error stops the whole client from loading, and nothing
//! else here would notice. Skipped where Node isn't installed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::process::Command;

#[test]
fn the_web_client_parses() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/web/app.js");
    let Ok(out) = Command::new("node").arg("--check").arg(&script).output() else {
        eprintln!("node isn't installed: not checked");
        return;
    };
    assert!(out.status.success(), "app.js doesn't parse:\n{}", String::from_utf8_lossy(&out.stderr));
}
