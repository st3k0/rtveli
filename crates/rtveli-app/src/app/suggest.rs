//! Suggestions while writing: after an `@`, the channel's agents and the files in their folders;
//! a `/` at the start, the skills. The arrows choose, Tab or Return puts it in, Escape closes the
//! list.

use rtveli_core::model::{AgentId, ChannelId, ChannelKind, MENTION_ALL};
use rune::{Key, KeyEvent};

use super::{App, focused};

/// The most suggestions shown.
const SHOWN: usize = 8;

#[derive(Default)]
pub struct Suggest {
    /// The highlighted suggestion.
    pub chosen: usize,
    /// The `@` the person closed the list at.
    closed: Option<usize>,
    /// The open channel's files, fetched when an `@` is typed.
    files: Option<(ChannelId, Vec<String>)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Suggestion {
    Agent(AgentId, String),
    /// Everyone in the channel.
    All,
    File(String),
    /// A skill, with what it's for.
    Skill(String, String),
}

impl Suggestion {
    /// What goes after the `@`.
    pub fn text(&self) -> &str {
        match self {
            Suggestion::Agent(_, name) => name,
            Suggestion::All => MENTION_ALL,
            Suggestion::File(path) => path,
            Suggestion::Skill(name, _) => name,
        }
    }

    /// The sign it goes after.
    fn sign(&self) -> char {
        if matches!(self, Suggestion::Skill(..)) { '/' } else { '@' }
    }
}

impl App {
    /// A skill being named: `/` at the start, the caret still in its first word.
    fn skill_at(&self) -> Option<&str> {
        let text = &self.composer.text;
        let before = text.get(..self.composer.focus.min(text.len()))?;
        let typed = before.strip_prefix('/')?;
        (!typed.contains(char::is_whitespace)).then_some(typed)
    }

    /// The sign (`@`, or the `/` of a skill) the caret is after (its byte offset), and what's
    /// typed after it.
    fn mention_at(&self) -> Option<(usize, &str)> {
        if let Some(typed) = self.skill_at() {
            return Some((0, typed));
        }
        let text = &self.composer.text;
        let caret = self.composer.focus.min(text.len());
        let before = text.get(..caret)?;
        let at = before.rfind('@')?;
        let typed = &before[at + 1..];
        let starts_word = before[..at].chars().next_back().is_none_or(|c| c.is_whitespace() || "([{".contains(c));
        (starts_word && !typed.contains(char::is_whitespace)).then_some((at, typed))
    }

    /// What the list offers for the `@` being typed: agents first, then files.
    pub fn suggestions(&self) -> Vec<Suggestion> {
        let (Some((at, typed)), Some(channel)) = (self.mention_at(), self.selected_channel()) else {
            return Vec::new();
        };
        if self.suggest.closed == Some(at) {
            return Vec::new();
        }
        let query = typed.to_lowercase();
        if self.skill_at().is_some() {
            return self
                .core
                .skills()
                .iter()
                .filter(|s| s.spec.name.starts_with(&query))
                .take(SHOWN)
                .map(|s| Suggestion::Skill(s.spec.name.clone(), s.spec.description.clone()))
                .collect();
        }
        let mut out = Vec::new();
        if channel.kind == ChannelKind::Group {
            for agent in channel.spec.members.iter().filter_map(|&a| self.core.agent(a)) {
                if agent.name().to_lowercase().starts_with(&query) {
                    out.push(Suggestion::Agent(agent.id, agent.name().to_string()));
                }
            }
            if channel.spec.members.len() > 1 && MENTION_ALL.starts_with(&query) {
                out.push(Suggestion::All);
            }
        }
        if let Some((files_of, files)) = &self.suggest.files
            && *files_of == channel.id
            && !query.is_empty()
        {
            let mut ranked: Vec<(u8, &String)> =
                files.iter().filter_map(|path| Some((rank(path, &query)?, path))).collect();
            ranked.sort_by_key(|(score, path)| (*score, path.len()));
            out.extend(ranked.into_iter().take(SHOWN).map(|(_, path)| Suggestion::File(path.clone())));
        }
        out.truncate(SHOWN);
        out
    }

    /// The composer's keys, before it edits: the list's, while it shows.
    pub fn suggest_key(&mut self, key: &KeyEvent) -> bool {
        if let Key::Text(typed) = &key.key {
            self.suggest.chosen = 0;
            // A new sign opens the list again, even where it was closed before.
            if typed.contains(['@', '/']) {
                self.suggest.closed = None;
            }
            if typed.contains('@') {
                self.load_files();
            }
            return false;
        }
        let count = self.suggestions().len();
        if count == 0 {
            return false;
        }
        match key.key {
            Key::Down => self.suggest.chosen = (self.suggest.chosen + 1) % count,
            Key::Up => self.suggest.chosen = (self.suggest.chosen + count - 1) % count,
            Key::Tab | Key::Enter => self.accept_suggestion(self.suggest.chosen),
            Key::Escape => self.suggest.closed = self.mention_at().map(|(at, _)| at),
            _ => return false,
        }
        true
    }

    /// Put suggestion `i` in place of what's typed after the `@`.
    pub fn accept_suggestion(&mut self, i: usize) {
        let Some(chosen) = self.suggestions().into_iter().nth(i.min(SHOWN)) else { return };
        let Some((at, typed)) = self.mention_at() else { return };
        let end = at + 1 + typed.len();
        let text = &self.composer.text;
        let rest = text[end..].trim_start();
        let new = format!("{}{}{} {rest}", &text[..at], chosen.sign(), chosen.text());
        let caret = at + 1 + chosen.text().len() + 1;
        self.composer = focused(&new);
        self.composer.anchor = caret;
        self.composer.focus = caret;
        self.suggest.chosen = 0;
    }

    /// The open channel's files, for the list (fetched again each time an `@` is typed: they
    /// change as agents work).
    fn load_files(&mut self) {
        let Some(channel) = self.selected else { return };
        match self.core.files(channel) {
            Ok(files) => self.suggest.files = Some((channel, files)),
            Err(e) => tracing::warn!("could not list the files: {e}"),
        }
    }
}

/// How well `path` matches `query` (lower is better): its name starts with it, has it, its path
/// has it, or has its letters in order. `None`: not at all.
fn rank(path: &str, query: &str) -> Option<u8> {
    let lower = path.to_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    if name.starts_with(query) {
        Some(0)
    } else if name.contains(query) {
        Some(1)
    } else if lower.contains(query) {
        Some(2)
    } else {
        let mut letters = lower.chars();
        query.chars().all(|q| letters.any(|c| c == q)).then_some(3)
    }
}

#[cfg(test)]
mod tests {
    use super::rank;

    #[test]
    fn names_rank_before_paths_before_scattered_letters() {
        assert_eq!(rank("src/session.rs", "sess"), Some(0));
        assert_eq!(rank("src/user_session.rs", "sess"), Some(1));
        assert_eq!(rank("session/mod.rs", "sess"), Some(2));
        assert_eq!(rank("src/store.rs", "ssr"), Some(3));
        assert_eq!(rank("README.md", "zz"), None);
    }
}
