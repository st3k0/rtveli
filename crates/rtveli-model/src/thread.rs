//! Threads: side conversations with one agent, started from a message in a chat. Each runs in a
//! session of its own beside the main chat, is kept with the chat, and reports back to it when
//! its first run is done.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{AgentId, Author, ChannelId, MessageId, Timestamp};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ThreadId(pub i64);

impl fmt::Display for ThreadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "thread#{}", self.0)
    }
}

/// A thread in a chat: whose it is, where it started, and what it's for. (Named so as not to
/// be mistaken for a workflow run's [`Thread`](crate::Thread), one of its lines.)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatThread {
    pub id: ThreadId,
    pub channel: ChannelId,
    /// The message in the main chat it started from.
    pub parent: MessageId,
    /// Whose thread it is; others join by handoff or an @mention inside it.
    pub agent: AgentId,
    /// What it's for, in a line of at most [`ChatThread::MAX_TITLE`] characters.
    pub title: String,
    pub started_by: Author,
    /// The `start_threads` call it came from, when an agent split its work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<u64>,
    /// The branch of its own it works on (`rtveli-threads/rusa/fix-csv-export`), for an isolated
    /// agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    pub created_at: Timestamp,
}

impl ChatThread {
    /// The longest title, in characters.
    pub const MAX_TITLE: usize = 80;
    /// The longest summary a report keeps, in characters.
    pub const MAX_SUMMARY: usize = 140;

    /// A title from what someone wrote: its first line that says something, cut to
    /// [`ChatThread::MAX_TITLE`]. Empty when there are no words.
    pub fn title_from(text: &str) -> String {
        first_line(text, ChatThread::MAX_TITLE)
    }

    /// A report's summary from the thread's last answer: its first line that says something,
    /// cut to [`ChatThread::MAX_SUMMARY`], Markdown markers at its start left out.
    pub fn summary_from(text: &str) -> String {
        let line = text.lines().map(str::trim).find(|l| !l.trim_start_matches(['#', '*', '-', '>', ' ']).is_empty());
        let line = line.unwrap_or_default().trim_start_matches(['#', '>', ' ']);
        first_line(line, ChatThread::MAX_SUMMARY)
    }
}

/// The first line of `text` with words in it, whitespace folded, cut to `max` characters with
/// an ellipsis.
fn first_line(text: &str, max: usize) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let cut: String = line.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// Where a thread stands, as clients show it: worked out from its sessions and how its last
/// turn ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadState {
    /// Work waits for its turn: the agent already works on as many threads as it may at once.
    Waiting,
    Working,
    /// The agent asks someone something in it: a permission question, a question or a plan.
    Asking,
    Done,
    Stopped,
    Failed,
}

/// How a thread's run ended, as its report says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadOutcome {
    Done,
    Stopped,
    Failed,
}

impl ThreadOutcome {
    /// A stable name for storage.
    pub fn id(self) -> &'static str {
        match self {
            ThreadOutcome::Done => "done",
            ThreadOutcome::Stopped => "stopped",
            ThreadOutcome::Failed => "failed",
        }
    }

    pub fn from_id(id: &str) -> Option<ThreadOutcome> {
        match id {
            "done" => Some(ThreadOutcome::Done),
            "stopped" => Some(ThreadOutcome::Stopped),
            "failed" => Some(ThreadOutcome::Failed),
            _ => None,
        }
    }

    pub fn state(self) -> ThreadState {
        match self {
            ThreadOutcome::Done => ThreadState::Done,
            ThreadOutcome::Stopped => ThreadState::Stopped,
            ThreadOutcome::Failed => ThreadState::Failed,
        }
    }

    /// The report's line in the main chat: "Rusa finished “Fix CSV export”: Export now quotes
    /// fields with commas."
    pub fn line(self, agent: &str, title: &str, summary: &str) -> String {
        match self {
            ThreadOutcome::Done if summary.is_empty() => format!("{agent} finished \u{201c}{title}\u{201d}."),
            ThreadOutcome::Done => format!("{agent} finished \u{201c}{title}\u{201d}: {summary}"),
            ThreadOutcome::Stopped => format!("{agent} stopped \u{201c}{title}\u{201d}."),
            ThreadOutcome::Failed => format!("{agent} ran into a problem in \u{201c}{title}\u{201d}."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_the_first_line_cut_short() {
        assert_eq!(ChatThread::title_from("\n  Fix the CSV export \nand more"), "Fix the CSV export");
        let long = "word ".repeat(30);
        let title = ChatThread::title_from(&long);
        assert_eq!(title.chars().count(), ChatThread::MAX_TITLE);
        assert!(title.ends_with('…'));
    }

    #[test]
    fn summaries_skip_markdown_markers() {
        assert_eq!(ChatThread::summary_from("## Done\n\nmore"), "Done");
        assert_eq!(ChatThread::summary_from("\n> Export now quotes fields."), "Export now quotes fields.");
    }

    #[test]
    fn reports_say_how_the_thread_ended() {
        let line = |o: ThreadOutcome| o.line("Rusa", "Fix CSV export", "Export now quotes fields with commas.");
        assert_eq!(line(ThreadOutcome::Done), "Rusa finished “Fix CSV export”: Export now quotes fields with commas.");
        assert_eq!(line(ThreadOutcome::Stopped), "Rusa stopped “Fix CSV export”.");
        assert_eq!(line(ThreadOutcome::Failed), "Rusa ran into a problem in “Fix CSV export”.");
    }
}
