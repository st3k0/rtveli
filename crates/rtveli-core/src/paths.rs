//! Where Rtveli keeps things on disk.

use std::path::PathBuf;

use directories::{ProjectDirs, UserDirs};

/// The database file's name inside [`data_dir`].
pub const DATABASE_FILE: &str = "rtveli.db";

/// Rtveli's own data (the database). `RTVELI_DATA_DIR` overrides it, for development and tests.
///
/// macOS: `~/Library/Application Support/run.rtveli.Rtveli`; Linux: `~/.local/share/rtveli`.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("RTVELI_DATA_DIR") {
        return PathBuf::from(dir);
    }
    ProjectDirs::from("run", "rtveli", "Rtveli")
        .map(|dirs| dirs.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".rtveli"))
}

/// A suggested folder for a new agent: `~/Rtveli/<name>`. Visible, because the agent's work is
/// the user's work.
pub fn default_agent_folder(name: &str) -> PathBuf {
    let home = UserDirs::new().map_or_else(|| PathBuf::from("."), |dirs| dirs.home_dir().to_path_buf());
    let name = if name.trim().is_empty() { "agent" } else { name.trim() };
    home.join("Rtveli").join(name)
}
