//! Attachments on a server, brought to this computer: to show a picture, or open a file. Each is
//! downloaded once into a folder of the server's own under the system's temporary folder. A
//! picture comes in the background and wakes the window; opening a file waits for it.
//!
//! An attachment's `path` is where the *server* keeps it, so it's never used here, even when the
//! server runs on this computer.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use rtveli_core::Wake;
use rtveli_core::model::{Attachment, AttachmentId};

use crate::http::Http;
use crate::{Link, RemoteError};

pub(crate) struct Files {
    folder: PathBuf,
    http: Http,
    wake: Arc<Mutex<Wake>>,
    /// Downloads under way, and those that failed (not tried again in the background).
    busy: Arc<Mutex<Busy>>,
}

#[derive(Default)]
struct Busy {
    fetching: HashSet<AttachmentId>,
    failed: HashSet<AttachmentId>,
}

impl Files {
    pub fn new(link: &Link, http: Http, wake: Wake) -> Files {
        let server: String =
            link.host().chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '_' }).collect();
        Files {
            folder: std::env::temp_dir().join("rtveli-attachments").join(server),
            http,
            wake: Arc::new(Mutex::new(wake)),
            busy: Arc::default(),
        }
    }

    pub fn set_wake(&self, wake: Wake) {
        *self.wake.lock().unwrap_or_else(PoisonError::into_inner) = wake;
    }

    /// Where the attachment's copy goes, under its own name so it opens in the right app.
    /// It goes under its id and the random folder the server keeps it in, so a new database's
    /// attachment 1 isn't taken for an old one's.
    fn path(&self, attachment: &Attachment) -> PathBuf {
        let clean = |s: &str| -> String {
            s.chars().map(|c| if c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') { c } else { '_' }).collect()
        };
        let kept = attachment.path.parent().and_then(Path::file_name).map(|f| clean(&f.to_string_lossy()));
        self.folder.join(format!("{}-{}", attachment.id.0, kept.unwrap_or_default())).join(clean(&attachment.name))
    }

    /// The copy, if it's here.
    pub fn local(&self, attachment: &Attachment) -> Option<PathBuf> {
        let path = self.path(attachment);
        path.is_file().then_some(path)
    }

    /// Download it in the background, once, and wake the window when it's in.
    pub fn fetch(&self, attachment: &Attachment) {
        if self.local(attachment).is_some() {
            return;
        }
        {
            let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
            if busy.failed.contains(&attachment.id) || !busy.fetching.insert(attachment.id) {
                return;
            }
        }
        let (http, path, busy, wake) = (self.http.clone(), self.path(attachment), self.busy.clone(), self.wake.clone());
        let id = attachment.id;
        let spawned = thread::Builder::new().name("rtveli-attachment".into()).spawn(move || {
            let result = download(&http, id, &path);
            let mut busy = busy.lock().unwrap_or_else(PoisonError::into_inner);
            busy.fetching.remove(&id);
            if let Err(e) = result {
                tracing::warn!(attachment = id.0, "could not download: {e}");
                busy.failed.insert(id);
            }
            drop(busy);
            (wake.lock().unwrap_or_else(PoisonError::into_inner))();
        });
        if let Err(e) = spawned {
            tracing::warn!("could not start a download: {e}");
            self.busy.lock().unwrap_or_else(PoisonError::into_inner).fetching.remove(&id);
        }
    }

    /// The copy, downloading it now if it isn't here.
    pub fn get(&self, attachment: &Attachment) -> Result<PathBuf, RemoteError> {
        if let Some(path) = self.local(attachment) {
            return Ok(path);
        }
        let path = self.path(attachment);
        download(&self.http, attachment.id, &path)?;
        self.busy.lock().unwrap_or_else(PoisonError::into_inner).failed.remove(&attachment.id);
        Ok(path)
    }
}

/// The attachment's bytes, written whole or not at all.
fn download(http: &Http, id: AttachmentId, path: &Path) -> Result<(), RemoteError> {
    let bytes = http.get_bytes(&format!("/api/attachments/{}", id.0), Attachment::MAX_SIZE + 1)?;
    let failed = |e: std::io::Error| RemoteError::Refused(format!("Could not keep the file here: {e}"));
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(failed)?;
    }
    let partial = path.with_extension("part");
    std::fs::write(&partial, bytes).map_err(failed)?;
    std::fs::rename(&partial, path).map_err(failed)
}
