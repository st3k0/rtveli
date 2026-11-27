//! Backups: the database, copied consistently while it's open (`VACUUM INTO`), and the attached
//! files, in a folder of their own. Restoring puts them back in a data folder, the data that was
//! there set aside first. Agents' folders and branches are their repositories' to keep. Secrets
//! aren't carried: the copy has their names without their values, and the vault's key stays in
//! the data folder, so after a restore each secret shows as unreadable until it's set again.

use std::path::{Path, PathBuf};

use crate::paths::{ATTACHMENTS_FOLDER, DATABASE_FILE};

/// What a backup holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupMade {
    pub folder: PathBuf,
    /// The attached files copied, and their bytes.
    pub files: usize,
    pub bytes: u64,
}

const README: &str = "This is a backup of a Rtveli workspace: its database (rtveli.db) and the files attached to \
its messages (attachments/). Agents' folders and branches aren't in it: they live in your repositories. \
Secrets' values aren't in it either: set them again after restoring.\n\n\
To restore it in the desktop app: Settings > Workspace > Restore from a backup. On a server: stop it, put \
rtveli.db and attachments/ in its data folder (keeping the old ones somewhere else), and start it.\n";

/// Copy everything under `from` into `to`, made as needed. Returns the files and bytes copied.
pub fn copy_tree(from: &Path, to: &Path) -> std::io::Result<(usize, u64)> {
    let (mut files, mut bytes) = (0, 0);
    if !from.exists() {
        return Ok((0, 0));
    }
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            let (f, b) = copy_tree(&entry.path(), &target)?;
            files += f;
            bytes += b;
        } else {
            bytes += std::fs::copy(entry.path(), &target)?;
            files += 1;
        }
    }
    Ok((files, bytes))
}

/// Back up `store` and the `attachments` beside it into `folder` (new, or empty).
pub(crate) fn backup_store(
    store: &rtveli_store::Store,
    attachments: &Path,
    folder: &Path,
) -> Result<BackupMade, crate::CoreError> {
    let io = |e: std::io::Error| crate::CoreError::Io(format!("Could not back up to {}: {e}", folder.display()));
    if folder.exists() && std::fs::read_dir(folder).map_err(io)?.next().is_some() {
        return Err(crate::CoreError::Io(format!(
            "{} isn't empty: choose a new folder for the backup.",
            folder.display()
        )));
    }
    std::fs::create_dir_all(folder).map_err(io)?;
    store.backup_to(&folder.join(DATABASE_FILE))?;
    std::fs::write(folder.join("README.txt"), README).map_err(io)?;
    let (files, bytes) = copy_tree(attachments, &folder.join(ATTACHMENTS_FOLDER)).map_err(io)?;
    Ok(BackupMade { folder: folder.to_path_buf(), files, bytes })
}

/// Back up the workspace kept in the data folder `data`, opening only its database: safe while a
/// server has it open, as nothing else of the workspace starts.
pub fn backup_data(data: &Path, folder: &Path) -> Result<BackupMade, crate::CoreError> {
    let database = data.join(DATABASE_FILE);
    if !database.exists() {
        return Err(crate::CoreError::Io(format!("There's no workspace in {}.", data.display())));
    }
    let store = rtveli_store::Store::open(&database)?;
    backup_store(&store, &data.join(ATTACHMENTS_FOLDER), folder)
}

/// Whether `folder` holds a backup: a database with SQLite's header.
pub fn is_backup(folder: &Path) -> bool {
    let mut header = [0u8; 16];
    std::fs::File::open(folder.join(DATABASE_FILE))
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut header))
        .is_ok_and(|()| &header == b"SQLite format 3\0")
}

/// Put the backup in `folder` into the data folder `data`, which nothing may have open. What was
/// there goes into `data/before-restore-<stamp>` first, and comes back if the restore fails.
/// Returns where it went.
pub fn restore(folder: &Path, data: &Path, stamp: &str) -> Result<PathBuf, String> {
    if !is_backup(folder) {
        return Err(format!("{} isn't a Rtveli backup: it has no {DATABASE_FILE}.", folder.display()));
    }
    let aside = data.join(format!("before-restore-{stamp}"));
    std::fs::create_dir_all(&aside).map_err(|e| format!("Could not make {}: {e}", aside.display()))?;
    let current = [
        DATABASE_FILE.to_string(),
        format!("{DATABASE_FILE}-wal"),
        format!("{DATABASE_FILE}-shm"),
        ATTACHMENTS_FOLDER.to_string(),
    ];
    let moved: Vec<&String> = current.iter().filter(|name| data.join(name).exists()).collect();
    for name in &moved {
        std::fs::rename(data.join(name), aside.join(name)).map_err(|e| format!("Could not set {name} aside: {e}"))?;
    }
    let put_back = || {
        for name in &moved {
            let _ = std::fs::remove_dir_all(data.join(name)).or_else(|_| std::fs::remove_file(data.join(name)));
            let _ = std::fs::rename(aside.join(name), data.join(name));
        }
    };
    let copied = std::fs::copy(folder.join(DATABASE_FILE), data.join(DATABASE_FILE))
        .and_then(|_| copy_tree(&folder.join(ATTACHMENTS_FOLDER), &data.join(ATTACHMENTS_FOLDER)));
    if let Err(e) = copied {
        put_back();
        return Err(format!("Could not restore the backup, so your data is as it was: {e}"));
    }
    Ok(aside)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_restore_sets_the_old_data_aside_and_refuses_what_isnt_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let (data, backup) = (dir.path().join("data"), dir.path().join("backup"));
        std::fs::create_dir_all(data.join(ATTACHMENTS_FOLDER)).unwrap();
        std::fs::write(data.join(DATABASE_FILE), b"SQLite format 3\0old").unwrap();
        std::fs::write(data.join(ATTACHMENTS_FOLDER).join("old.png"), b"old").unwrap();
        std::fs::create_dir_all(backup.join(ATTACHMENTS_FOLDER).join("1")).unwrap();
        std::fs::write(backup.join(ATTACHMENTS_FOLDER).join("1").join("new.png"), b"new").unwrap();

        assert!(restore(&backup, &data, "1").unwrap_err().contains("isn't a Rtveli backup"));
        std::fs::write(backup.join(DATABASE_FILE), b"SQLite format 3\0new").unwrap();
        let aside = restore(&backup, &data, "2").unwrap();
        assert_eq!(std::fs::read(data.join(DATABASE_FILE)).unwrap(), b"SQLite format 3\0new");
        assert!(data.join(ATTACHMENTS_FOLDER).join("1").join("new.png").exists());
        assert!(!data.join(ATTACHMENTS_FOLDER).join("old.png").exists(), "the old files went aside");
        assert_eq!(std::fs::read(aside.join(DATABASE_FILE)).unwrap(), b"SQLite format 3\0old");
        assert!(aside.join(ATTACHMENTS_FOLDER).join("old.png").exists());
    }
}
