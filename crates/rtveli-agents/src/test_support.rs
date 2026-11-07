//! Helpers for other crates' tests (feature `test-support`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, OnceLock};

/// The scripted fake agent (`src/bin/fake_agent.rs`), built on first use.
pub fn fake_agent() -> PathBuf {
    workspace_binary("rtveli-agents", "fake_agent")
}

/// The scripted demo agent (`src/bin/demo_agent.rs`), built on first use.
pub fn demo_agent() -> PathBuf {
    workspace_binary("rtveli-agents", "demo_agent")
}

/// The team-tools MCP server (`rtveli-hub`'s `rtveli-mcp`), built on first use.
pub fn rtveli_mcp() -> PathBuf {
    workspace_binary("rtveli-hub", "rtveli-mcp")
}

/// A binary from this workspace, built once per test process.
///
/// Cargo only builds a package's binaries for that package's own tests, so tests elsewhere in
/// the workspace build the ones they need here.
pub fn workspace_binary(package: &str, bin: &str) -> PathBuf {
    static BUILT: OnceLock<Mutex<HashMap<String, PathBuf>>> = OnceLock::new();
    let mut built = BUILT.get_or_init(Mutex::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(path) = built.get(bin) {
        return path.clone();
    }
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml");
    let mut build = Command::new(cargo);
    build.args(["build", "--quiet", "--package", package, "--bin", bin, "--manifest-path", manifest]);
    if !cfg!(debug_assertions) {
        build.arg("--release");
    }
    let output = build.output().unwrap_or_else(|e| panic!("could not run cargo to build {bin}: {e}"));
    assert!(output.status.success(), "building {bin} failed:\n{}", String::from_utf8_lossy(&output.stderr));
    // Test binaries live in target/<profile>/deps; workspace binaries one level up.
    let exe = std::env::current_exe().unwrap_or_else(|e| panic!("no test executable path: {e}"));
    let profile_dir = exe.parent().and_then(|deps| deps.parent()).unwrap_or_else(|| panic!("odd test path {exe:?}"));
    let path = profile_dir.join(format!("{bin}{}", std::env::consts::EXE_SUFFIX));
    assert!(path.exists(), "{bin} not found at {}", path.display());
    built.insert(bin.to_string(), path.clone());
    path
}
