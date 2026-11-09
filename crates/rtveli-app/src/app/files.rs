//! Files attached to the message being written: chosen with the paper clip or dropped on the
//! chat, kept by the workspace at once, and sent with the message.

use std::path::{Path, PathBuf};

use rtveli_core::model::{Attachment, AttachmentId};
use rtveli_i18n::{tr, trf};
use rune::{FileDialogOptions, Tx};

use super::App;

impl App {
    /// Ask for a file to attach.
    pub fn choose_attachment(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: tr("Attach a file"), ..FileDialogOptions::default() };
        tx.open_file(options, |s: &mut App, answer, _| match answer {
            Ok(Some(path)) => s.attach_files(&[path]),
            Ok(None) => {}
            Err(e) => s.error = Some(e.to_string()),
        });
    }

    /// Attach these files to the message being written. One that can't be read or is too big
    /// says so; the others are attached.
    pub fn attach_files(&mut self, paths: &[PathBuf]) {
        for path in paths {
            match self.attach_file(path) {
                Ok(attachment) => self.attaching.push(attachment),
                Err(e) => self.error = Some(e),
            }
        }
    }

    fn attach_file(&mut self, path: &Path) -> Result<Attachment, String> {
        let name = path.file_name().map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned());
        let size = std::fs::metadata(path)
            .map_err(|e| trf("Could not read {name}: {error}", &[("name", &name), ("error", &e.to_string())]))?
            .len();
        if path.is_dir() {
            return Err(trf("{name} is a folder; attach the files in it.", &[("name", &name)]));
        }
        if size > Attachment::MAX_SIZE {
            let max = Attachment::MAX_SIZE / (1024 * 1024);
            return Err(trf(
                "{name} is too big to attach: files can be up to {max} MB.",
                &[("name", &name), ("max", &max.to_string())],
            ));
        }
        let bytes = std::fs::read(path)
            .map_err(|e| trf("Could not read {name}: {error}", &[("name", &name), ("error", &e.to_string())]))?;
        self.core.attach(&name, &bytes).map_err(|e| e.to_string())
    }

    pub fn remove_attachment(&mut self, id: AttachmentId) {
        self.attaching.retain(|a| a.id != id);
    }
}
