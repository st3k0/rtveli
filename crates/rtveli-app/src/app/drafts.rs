//! What's being written in each chat, kept on this computer so it survives a restart. Drafts
//! are never synced: they live in `drafts.json` in the data folder, one set per workspace, and
//! are written when the open chat changes, when the window closes, and a moment after typing
//! stops.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use rtveli_core::Place;
use rtveli_core::model::{Attachment, ChannelId, MessageId, Reply};
use serde::{Deserialize, Serialize};

use super::App;

/// How long typing has to stop, in seconds, before what's written is kept.
const KEEP_AFTER: f64 = 2.0;

/// A message being written in a chat: its words, files and what it answers. Plan first, its own
/// model and Ask several are choices for one send, and aren't part of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Already copied into the workspace by `Workspace::attach`, so keeping them is enough.
    #[serde(default, rename = "files", skip_serializing_if = "Vec::is_empty")]
    pub attaching: Vec<Attachment>,
    #[serde(default, rename = "reply", skip_serializing_if = "Option::is_none")]
    pub replying: Option<Reply>,
}

impl Draft {
    /// Whitespace alone is no draft.
    pub(super) fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.attaching.is_empty() && self.replying.is_none()
    }

    /// What the list says of it after "Draft:": its words on one line, else its files' names.
    /// Empty for a reply with nothing written yet.
    pub fn line(&self) -> String {
        let words = self.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !words.is_empty() {
            return words;
        }
        self.attaching.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
    }
}

impl App {
    /// Which workspace the drafts belong to: this computer's, or a server's as one person sees
    /// it. Two servers' chat 3 are different chats.
    fn drafts_key(&self) -> String {
        match self.core.place() {
            Place::Here => "local".into(),
            Place::Server { address, me, .. } => format!("{address}#{}", me.id.0),
        }
    }

    /// Every draft as it stands, the open chat's words included.
    fn drafts_now(&self) -> HashMap<ChannelId, Draft> {
        let mut all = self.drafts.clone();
        if let Some(open) = self.selected {
            let draft = Draft {
                text: self.composer.text.clone(),
                attaching: self.attaching.clone(),
                replying: self.replying.clone(),
            };
            if draft.is_empty() {
                all.remove(&open);
            } else {
                all.insert(open, draft);
            }
        }
        all.retain(|channel, _| self.core.channel(*channel).is_some());
        all
    }

    /// Write this workspace's drafts to the data folder.
    pub(super) fn keep_drafts(&mut self) {
        self.draft_seen = self.composer_print();
        self.draft_typed = None;
        if let Some(places) = &self.places {
            places.save_drafts(&self.drafts_key(), &self.drafts_now());
        }
    }

    /// This workspace's drafts as last kept, without the chats, files and replies it no longer
    /// has.
    pub(super) fn kept_drafts(&self) -> HashMap<ChannelId, Draft> {
        let Some(places) = &self.places else { return HashMap::new() };
        let here = matches!(self.core.place(), Place::Here);
        places
            .drafts(&self.drafts_key())
            .into_iter()
            .filter_map(|(channel, mut draft)| {
                self.core.channel(channel)?;
                // A server's files are fetched when shown, so only this computer's can be checked.
                if here {
                    draft.attaching.retain(|a| self.core.attachment_local(a).is_some());
                }
                if draft.replying.as_ref().is_some_and(|r| self.reply_gone(channel, r.message)) {
                    draft.replying = None;
                }
                (!draft.is_empty()).then_some((channel, draft))
            })
            .collect()
    }

    /// Whether the message a draft replies to is gone from its chat. A server sends a chat's
    /// messages only once it's shown, so until then nothing can be told.
    fn reply_gone(&self, channel: ChannelId, message: MessageId) -> bool {
        let held = self.core.messages(channel);
        match held.first() {
            None => matches!(self.core.place(), Place::Here),
            Some(first) if message < first.id => !self.core.has_earlier(channel),
            Some(_) => !held.iter().any(|m| m.id == message),
        }
    }

    /// The window is closing: what's written anywhere is kept.
    pub fn closing(&mut self) {
        self.keep_drafts();
    }

    /// Called each frame with the window's clock: what's typed in the open chat is kept once
    /// typing has stopped for a moment. How long until then, while something waits.
    pub fn keep_drafts_soon(&mut self, now: f64) -> Option<Duration> {
        let print = self.composer_print();
        if print != self.draft_seen {
            self.draft_seen = print;
            self.draft_typed = Some(now);
        }
        let left = self.draft_typed? + KEEP_AFTER - now;
        if left > 0.0 {
            return Some(Duration::from_secs_f64(left));
        }
        self.keep_drafts();
        None
    }

    /// The open chat's message box in one number, to tell when it changes.
    fn composer_print(&self) -> u64 {
        let mut hash = DefaultHasher::new();
        self.selected.map(|c| c.0).hash(&mut hash);
        self.composer.text.hash(&mut hash);
        for file in &self.attaching {
            file.id.0.hash(&mut hash);
        }
        self.replying.as_ref().map(|r| r.message.0).hash(&mut hash);
        hash.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_reads_as_one_line_of_words_or_its_files() {
        let file = |name: &str| Attachment {
            id: rtveli_core::model::AttachmentId(1),
            name: name.into(),
            size: 1,
            path: name.into(),
        };
        let words = Draft { text: "  Ship it\n\n on   Friday ".into(), ..Draft::default() };
        assert_eq!(words.line(), "Ship it on Friday");
        let files = Draft { attaching: vec![file("plan.md"), file("shot.png")], ..Draft::default() };
        assert_eq!(files.line(), "plan.md, shot.png");
        assert!(Draft { text: " \n ".into(), ..Draft::default() }.is_empty(), "whitespace is no draft");
    }
}
