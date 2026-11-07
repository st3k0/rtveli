//! Helpers for other crates' tests (feature `test-support`).

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

/// The scripted fake agent (`src/bin/fake_agent.rs`), built on first use.
///
/// Cargo only builds a package's binaries for that package's own tests, so tests elsewhere in
/// the workspace build it here once per test process.
pub fn fake_agent() -> PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        let mut build = Command::new(cargo);
        build.args(["build", "--quiet", "--bin", "fake_agent", "--manifest-path", manifest]);
        if !cfg!(debug_assertions) {
            build.arg("--release");
        }
        let output = build.output().unwrap_or_else(|e| panic!("could not run cargo to build the fake agent: {e}"));
        assert!(
            output.status.success(),
            "building the fake agent failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        // Test binaries live in target/<profile>/deps; the fake agent one level up.
        let exe = std::env::current_exe().unwrap_or_else(|e| panic!("no test executable path: {e}"));
        let profile_dir =
            exe.parent().and_then(|deps| deps.parent()).unwrap_or_else(|| panic!("odd test path {exe:?}"));
        let path = profile_dir.join(format!("fake_agent{}", std::env::consts::EXE_SUFFIX));
        assert!(path.exists(), "fake agent not found at {}", path.display());
        path
    })
    .clone()
}
