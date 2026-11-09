//! Settings → Activity: the log of who decided what, filtered by kind, and saved as CSV.

use std::path::{Path, PathBuf};

use rtveli_core::model::{Activity, ActivityKind, activity_csv};
use rtveli_i18n::{tr, trf};
use rune::{FileDialogOptions, Tx};

use super::App;

#[derive(Default)]
pub struct ActivityView {
    /// The latest entries, newest first, once read.
    pub entries: Option<Vec<Activity>>,
    pub error: Option<String>,
    /// Only this kind; `None`: all.
    pub kind: Option<ActivityKind>,
    /// Where the last export went.
    pub saved: Option<PathBuf>,
}

impl App {
    pub fn load_activity(&mut self) {
        match self.core.activity() {
            Ok(entries) => {
                self.activity.entries = Some(entries);
                self.activity.error = None;
            }
            Err(e) => self.activity.error = Some(e.to_string()),
        }
    }

    pub fn filter_activity(&mut self, kind: Option<ActivityKind>) {
        self.activity.kind = kind;
    }

    /// The entries the filter lets through, newest first.
    pub fn shown_activity(&self) -> Vec<&Activity> {
        let kind = self.activity.kind;
        self.activity.entries.iter().flatten().filter(|a| kind.is_none_or(|k| a.kind == k)).collect()
    }

    /// Ask where to save what's shown as CSV.
    pub fn export_activity(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: tr("Save the activity log"),
            file_name: Some("rtveli-activity.csv".into()),
            ..FileDialogOptions::default()
        }
        .filter("CSV", &["csv"]);
        tx.save_file(options, |s: &mut App, answer, _| match answer {
            Ok(Some(path)) => s.save_activity(&path),
            Ok(None) => {}
            Err(e) => s.activity.error = Some(e.to_string()),
        });
    }

    pub fn save_activity(&mut self, path: &Path) {
        let shown: Vec<Activity> = self.shown_activity().into_iter().cloned().collect();
        match std::fs::write(path, activity_csv(&shown)) {
            Ok(()) => {
                self.activity.saved = Some(path.to_path_buf());
                self.activity.error = None;
            }
            Err(e) => {
                self.activity.error = Some(trf(
                    "Could not save {file}: {error}",
                    &[("file", &path.display().to_string()), ("error", &e.to_string())],
                ))
            }
        }
    }
}
