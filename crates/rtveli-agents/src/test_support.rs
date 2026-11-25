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
    // Cargo runs a test with its own package's variables set (`CARGO_MANIFEST_DIR` and the rest).
    // Passed on, they reach the build scripts of this build, and `ring`'s watches
    // `CARGO_MANIFEST_DIR`: it and everything above it (rustls, ureq, rtveli-agents, the crate
    // under test) would rebuild here, and again at the next `cargo test`, every time.
    for (name, _) in std::env::vars_os() {
        let name = name.to_string_lossy();
        if is_package_variable(&name) {
            build.env_remove(name.as_ref());
        }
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

/// A variable Cargo sets for the one package it builds or runs, as opposed to one that configures
/// Cargo itself (`CARGO`, `CARGO_HOME`, `CARGO_TARGET_DIR`, `CARGO_BUILD_*`…), which stays.
fn is_package_variable(name: &str) -> bool {
    matches!(
        name,
        "CARGO_MANIFEST_DIR"
            | "CARGO_MANIFEST_PATH"
            | "CARGO_MANIFEST_LINKS"
            | "CARGO_CRATE_NAME"
            | "CARGO_BIN_NAME"
            | "CARGO_PRIMARY_PACKAGE"
            | "CARGO_TARGET_TMPDIR"
            | "OUT_DIR"
    ) || name.starts_with("CARGO_PKG_")
        || name.starts_with("CARGO_BIN_EXE_")
}

#[cfg(test)]
mod tests {
    use super::is_package_variable;

    #[test]
    fn only_the_tested_packages_own_variables_are_left_out_of_the_inner_build() {
        for name in ["CARGO_MANIFEST_DIR", "CARGO_PKG_NAME", "CARGO_BIN_EXE_fake_agent", "OUT_DIR"] {
            assert!(is_package_variable(name), "{name}");
        }
        for name in ["CARGO", "CARGO_HOME", "CARGO_TARGET_DIR", "CARGO_BUILD_JOBS", "RUSTFLAGS", "PATH"] {
            assert!(!is_package_variable(name), "{name}");
        }
    }
}
