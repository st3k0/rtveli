//! Where Rtveli keeps things on disk.

use std::path::PathBuf;

use directories::{ProjectDirs, UserDirs};

/// The database file's name inside [`data_dir`].
pub const DATABASE_FILE: &str = "rtveli.db";
/// The folder beside the database that keeps attached files.
pub const ATTACHMENTS_FOLDER: &str = "attachments";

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

/// Where new agents' folders go: `~/Rtveli`. Visible, because the agent's work is the user's work.
pub fn agents_folder() -> PathBuf {
    let home = UserDirs::new().map_or_else(|| PathBuf::from("."), |dirs| dirs.home_dir().to_path_buf());
    home.join("Rtveli")
}

/// A suggested folder for a new agent: `<base>/<name>`.
pub fn agent_folder_in(base: &std::path::Path, name: &str) -> PathBuf {
    let name = if name.trim().is_empty() { "agent" } else { name.trim() };
    base.join(name)
}

/// A suggested folder for a new agent on this computer: `~/Rtveli/<name>`.
pub fn default_agent_folder(name: &str) -> PathBuf {
    agent_folder_in(&agents_folder(), name)
}
