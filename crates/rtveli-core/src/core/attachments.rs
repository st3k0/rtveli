//! Files people attach to messages: Rtveli keeps a copy of each, in a folder of its own beside
//! the database, and tells the agents a message goes to where to read them.

use rtveli_model::{Attachment, AttachmentId};

use super::Core;
use crate::CoreError;

impl Core {
    /// Keep a copy of a file to attach to a message. `name` is the file's name; any folders in
    /// it are dropped.
    pub fn attach(&mut self, name: &str, bytes: &[u8]) -> Result<Attachment, CoreError> {
        let name = file_name(name);
        let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if size > Attachment::MAX_SIZE {
            return Err(CoreError::AttachmentTooBig { name });
        }
        let token = rtveli_hub::new_token().map_err(|e| CoreError::Io(e.to_string()))?;
        let folder = self.attachments.join(&token[..16]);
        let path = folder.join(&name);
        std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(&path, bytes))
            .map_err(|e| CoreError::Io(format!("Could not keep {name}: {e}")))?;
        Ok(self.store.create_attachment(&name, size, &path)?)
    }

    /// An attachment, if Rtveli kept it.
    pub fn attachment(&self, id: AttachmentId) -> Result<Option<Attachment>, CoreError> {
        Ok(self.store.attachment(id)?)
    }

    /// The attachments a message names, all of which must exist.
    pub(super) fn attachments_of(&self, ids: &[AttachmentId]) -> Result<Vec<Attachment>, CoreError> {
        ids.iter().map(|&id| self.store.attachment(id)?.ok_or(CoreError::NoSuchAttachment)).collect()
    }
}

/// A file's name, safe to save: its last part, without control characters.
fn file_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string();
    if clean.is_empty() || clean == "." || clean == ".." { "file".into() } else { clean }
}

/// What agents are told about the files attached to a message.
pub(super) fn attachment_note(attachments: &[Attachment]) -> String {
    if attachments.is_empty() {
        return String::new();
    }
    let mut note = String::from("\n\nAttached files (read them from these paths):");
    for a in attachments {
        note.push_str(&format!("\n- {} ({}): {}", a.name, a.size_label(), a.path.display()));
    }
    note
}

#[cfg(test)]
mod tests {
    use super::file_name;

    #[test]
    fn names_lose_their_folders() {
        assert_eq!(file_name("../../etc/passwd"), "passwd");
        assert_eq!(file_name(r"C:\\Users\\me\\shot.png"), "shot.png");
        assert_eq!(file_name(".."), "file");
        assert_eq!(file_name("  "), "file");
        assert_eq!(file_name("design v2.png"), "design v2.png");
    }
}
