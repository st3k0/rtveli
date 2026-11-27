//! Backing up this computer's workspace, and restoring one: from Settings → Workspace.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rtveli_core::Core;
use rtveli_core::backup::{self, BackupMade};
use rtveli_i18n::{tr, trf, trn};
use rune::{FileDialogOptions, Tx};

use super::App;

#[derive(Default)]
pub struct BackupView {
    /// What the last backup or restore did.
    pub done: Option<String>,
    pub error: Option<String>,
    /// A backup chosen to restore, waiting for the second press.
    pub restoring: Option<PathBuf>,
    /// Secrets the last restore brought back without their values, to set again.
    pub unreadable: usize,
}

/// "2026-11-09 0130", in the computer's time zone: for folder names.
fn stamp() -> String {
    jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H%M").to_string()
}

impl App {
    /// Ask where the backup goes: a folder of its own is made there.
    pub fn choose_backup_place(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: tr("Choose where the backup goes"), ..FileDialogOptions::default() };
        tx.open_folder(options, |s: &mut App, answer, _| match answer {
            Ok(Some(parent)) => s.back_up_into(&parent),
            Ok(None) => {}
            Err(e) => s.backup.error = Some(e.to_string()),
        });
    }

    /// Back this computer's workspace up into a new folder in `parent`.
    pub fn back_up_into(&mut self, parent: &Path) {
        let folder = parent.join(format!("Rtveli backup {}", stamp()));
        let Some(core) = self.core.local() else {
            self.backup.error = Some(tr("Only this computer's workspace backs up from here."));
            return;
        };
        match core.backup(&folder) {
            Ok(BackupMade { folder, files, .. }) => {
                self.backup.unreadable = 0;
                self.backup.done = Some(trn(
                    files as u64,
                    "Backed up, with {n} attached file, to {folder}.",
                    "Backed up, with {n} attached files, to {folder}.",
                    &[("folder", &folder.display().to_string())],
                ));
                self.backup.error = None;
            }
            Err(e) => self.backup.error = Some(e.to_string()),
        }
    }

    /// Ask which backup to restore. Restoring waits for a second press.
    pub fn choose_backup_to_restore(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: tr("Choose a Rtveli backup folder"), ..FileDialogOptions::default() };
        tx.open_folder(options, |s: &mut App, answer, _| match answer {
            Ok(Some(folder)) => s.pick_backup(folder),
            Ok(None) => {}
            Err(e) => s.backup.error = Some(e.to_string()),
        });
    }

    pub fn pick_backup(&mut self, folder: PathBuf) {
        if backup::is_backup(&folder) {
            self.backup.restoring = Some(folder);
            self.backup.error = None;
        } else {
            self.backup.error = Some(trf(
                "{folder} isn't a Rtveli backup: it has no rtveli.db.",
                &[("folder", &folder.display().to_string())],
            ));
        }
    }

    pub fn cancel_restore(&mut self) {
        self.backup.restoring = None;
    }

    /// Put the chosen backup in place of this computer's workspace. Its agents stop; what was
    /// here is set aside in the data folder, and the restored workspace opens.
    pub fn restore_backup(&mut self) {
        let (Some(folder), Some(places)) = (self.backup.restoring.take(), self.places.clone()) else { return };
        // Nothing may have the database open while it's replaced.
        match Core::in_memory(Arc::new(|| {})) {
            Ok(placeholder) => self.core = Box::new(placeholder),
            Err(e) => {
                self.backup.error = Some(e.to_string());
                return;
            }
        }
        // This computer's drafts are kept by chat number, and the restored workspace numbers its
        // chats its own way: a draft for #ops would come back in whatever is chat 3 there.
        self.drafts.clear();
        places.save_drafts("local", &std::collections::HashMap::new());
        let restored = backup::restore(&folder, places.data(), &stamp());
        match places.open_here(self.wake.clone()) {
            Ok((core, problem)) => {
                self.core = Box::new(core);
                self.start();
                self.error = problem;
                // The restored workspace has its own phones, and its own count of commands.
                self.phones_changed_workspace();
                // Stay where the restore was asked for, to see how it went.
                self.open_settings_tab(super::SettingsTab::Workspace);
            }
            Err(e) => self.error = Some(e),
        }
        match restored {
            Ok(aside) => {
                // Backups don't carry values: what came back has to be set again.
                self.backup.unreadable = self.core.secrets().iter().filter(|s| s.unreadable).count();
                self.backup.done = Some(trf(
                    "Restored. What was here before is kept in {folder}.",
                    &[("folder", &aside.display().to_string())],
                ));
                self.backup.error = None;
            }
            Err(e) => self.backup.error = Some(e),
        }
    }
}
