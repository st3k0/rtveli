//! Where Rtveli keeps things on disk.

use std::path::PathBuf;

use directories::{ProjectDirs, UserDirs};

/// The database file's name inside [`data_dir`].
pub const DATABASE_FILE: &str = "rtveli.db";
/// The folder beside the database that keeps attached files.
pub const ATTACHMENTS_FOLDER: &str = "attachments";
/// The vault's key, beside the database: 32 random bytes, readable by its owner only. Backups
/// leave it out.
pub const VAULT_KEY_FILE: &str = "vault.key";

/// Write `bytes` to `path`, readable and writable by its owner only (0600 on Unix): for files
/// that hold a key or a token. The folder is made as needed.
pub fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    // A file that was there keeps its old mode through `open`: narrow it before writing.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(bytes)?;
    file.sync_all()
}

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
