//! Files people can mention with `@` (`@src/session.rs`): those in the folders a channel's
//! agents work in. An agent a message goes to is told which of the files it names it has.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command as Process;

use rtveli_model::{Agent, ChannelId, file_mentions};

use super::Core;
use crate::CoreError;

/// The most files listed for a channel.
pub const FILES_LIMIT: usize = 20_000;
/// Folders a listing without git skips: dependencies and build output.
const SKIPPED: [&str; 6] = ["node_modules", "target", "dist", "build", "vendor", "__pycache__"];

impl Core {
    /// The files in the folders the channel's agents work in, relative to those folders, sorted
    /// (at most [`FILES_LIMIT`]). In a git repository, git's view: what's tracked and what isn't
    /// ignored.
    pub fn files(&self, channel: ChannelId) -> Result<Vec<String>, CoreError> {
        let channel = self.channel(channel).ok_or(rtveli_store::StoreError::NoSuchChannel(channel))?;
        let mut all = BTreeSet::new();
        for agent in channel.spec.members.iter().filter_map(|&a| self.agent(a)) {
            all.extend(list_files(&self.place_of(agent)));
            if all.len() >= FILES_LIMIT {
                break;
            }
        }
        Ok(all.into_iter().take(FILES_LIMIT).collect())
    }

    /// What an agent is told about the files a message names that are in its folder.
    pub(super) fn file_note(&self, agent: &Agent, text: &str) -> String {
        let place = self.place_of(agent);
        let found: Vec<String> = file_mentions(text).into_iter().filter(|path| place.join(path).exists()).collect();
        if found.is_empty() {
            return String::new();
        }
        let mut note = String::from("\n\nFiles mentioned (paths from your working folder; read them):");
        for path in found {
            note.push_str(&format!("\n- {path}"));
        }
        note
    }
}

fn list_files(folder: &Path) -> Vec<String> {
    let listed = Process::new("git")
        .arg("-C")
        .arg(folder)
        .args(["ls-files", "--cached", "--others", "--exclude-standard", "-z"])
        .output();
    match listed {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout)
            .split('\0')
            .filter(|p| !p.is_empty())
            .take(FILES_LIMIT)
            .map(String::from)
            .collect(),
        _ => walk(folder),
    }
}

/// Every file under `folder`, without hidden ones or the [`SKIPPED`] folders.
fn walk(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || SKIPPED.contains(&name.as_str()) {
                continue;
            }
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => pending.push(path),
                Ok(kind) if kind.is_file() => {
                    if let Ok(relative) = path.strip_prefix(folder) {
                        found.push(relative.to_string_lossy().replace('\\', "/"));
                    }
                    if found.len() >= FILES_LIMIT {
                        return found;
                    }
                }
                _ => {}
            }
        }
    }
    found
}
