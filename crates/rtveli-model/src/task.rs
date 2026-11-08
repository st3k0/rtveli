//! Tasks on the board: work with a title, notes and an agent to do it, moving from To do through
//! Doing (the agent works on it) and In review (its turn ended; a person checks) to Done.

use serde::{Deserialize, Serialize};

use crate::{AgentId, ChannelId, MessageId, Timestamp};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: TaskId,
    #[serde(flatten)]
    pub spec: TaskSpec,
    pub status: TaskStatus,
    /// The message that started it, once started: its turn ending moves the task on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<MessageId>,
    /// The message whose turn put it up, when an agent did: the chat shows it there, as that
    /// message's plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_in: Option<MessageId>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TaskId(pub i64);

/// What people (or agents) choose about a task.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSpec {
    pub title: String,
    #[serde(default)]
    pub notes: String,
    /// Who does it.
    #[serde(default)]
    pub assignee: Option<AgentId>,
    /// Where it's worked on; the assignee's direct channel when `None`.
    #[serde(default)]
    pub channel: Option<ChannelId>,
    /// Where it came from, as a link (a GitHub issue).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    #[default]
    Todo,
    Doing,
    Review,
    Done,
}

impl TaskStatus {
    pub const ALL: [TaskStatus; 4] = [TaskStatus::Todo, TaskStatus::Doing, TaskStatus::Review, TaskStatus::Done];

    pub fn label(self) -> &'static str {
        match self {
            TaskStatus::Todo => "To do",
            TaskStatus::Doing => "Doing",
            TaskStatus::Review => "In review",
            TaskStatus::Done => "Done",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Todo => "todo",
            TaskStatus::Doing => "doing",
            TaskStatus::Review => "review",
            TaskStatus::Done => "done",
        }
    }

    pub fn parse(s: &str) -> Option<TaskStatus> {
        TaskStatus::ALL.into_iter().find(|t| t.as_str() == s)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TaskError {
    #[error("Give the task a title of up to {max} characters, on one line.", max = TaskSpec::MAX_TITLE)]
    BadTitle,
    #[error("Keep the notes to {max} characters.", max = TaskSpec::MAX_NOTES)]
    NotesTooLong,
    #[error("Choose who does it first.")]
    NoAssignee,
}

impl TaskSpec {
    pub const MAX_TITLE: usize = 200;
    pub const MAX_NOTES: usize = 8_000;

    /// Trimmed.
    pub fn normalized(&self) -> TaskSpec {
        TaskSpec {
            title: self.title.trim().to_string(),
            notes: self.notes.trim().to_string(),
            source: self.source.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from),
            ..self.clone()
        }
    }

    pub fn validate(&self) -> Result<(), TaskError> {
        if self.title.is_empty() || self.title.contains('\n') || self.title.chars().count() > Self::MAX_TITLE {
            return Err(TaskError::BadTitle);
        }
        if self.notes.chars().count() > Self::MAX_NOTES {
            return Err(TaskError::NotesTooLong);
        }
        Ok(())
    }
}

/// A webhook that puts tasks on the board: anything that can post JSON (GitHub's issue events, a
/// script) reaches it at a secret address. Its tasks go to its agent and channel, and start at
/// once if it says so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hook {
    pub id: HookId,
    #[serde(flatten)]
    pub spec: HookSpec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct HookId(pub i64);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookSpec {
    /// What it's for ("GitHub issues").
    pub name: String,
    #[serde(default)]
    pub assignee: Option<AgentId>,
    #[serde(default)]
    pub channel: Option<ChannelId>,
    /// Start its tasks at once (they need an assignee).
    #[serde(default)]
    pub start: bool,
}

/// What a webhook's JSON asks for, as a task: a title, notes and a link. GitHub's issue events
/// (an opened issue); otherwise `title`, with `notes` (or `body`) and `url` (or `source`). `None`
/// for anything else, which is ignored.
pub fn task_from_payload(payload: &serde_json::Value) -> Option<(String, String, Option<String>)> {
    let text = |value: &serde_json::Value, key: &str| value.get(key).and_then(|v| v.as_str()).map(str::to_string);
    if let Some(issue) = payload.get("issue") {
        if payload.get("action").and_then(|a| a.as_str()) != Some("opened") {
            return None;
        }
        let number = issue.get("number").and_then(serde_json::Value::as_i64)?;
        let title = format!("#{number} {}", text(issue, "title")?);
        return Some((title, text(issue, "body").unwrap_or_default(), text(issue, "html_url")));
    }
    let title = text(payload, "title")?;
    let notes = text(payload, "notes").or_else(|| text(payload, "body")).unwrap_or_default();
    Some((title, notes, text(payload, "url").or_else(|| text(payload, "source"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webhooks_read_github_issues_and_plain_json() {
        use serde_json::json;
        let opened = json!({ "action": "opened", "issue": { "number": 12, "title": "Sign-in fails", "body": "Since 1.4", "html_url": "https://github.com/a/b/issues/12" } });
        assert_eq!(
            task_from_payload(&opened),
            Some(("#12 Sign-in fails".into(), "Since 1.4".into(), Some("https://github.com/a/b/issues/12".into())))
        );
        assert_eq!(task_from_payload(&json!({ "action": "closed", "issue": { "number": 12, "title": "x" } })), None);
        let plain = json!({ "title": "Nightly build failed", "body": "See the log", "url": "https://ci/1" });
        assert_eq!(
            task_from_payload(&plain),
            Some(("Nightly build failed".into(), "See the log".into(), Some("https://ci/1".into())))
        );
        assert_eq!(task_from_payload(&json!({ "zen": "Keep it logically awesome." })), None, "GitHub's ping");
    }

    #[test]
    fn titles_are_one_line_and_statuses_read_back() {
        let spec = TaskSpec { title: "  Fix sign-in  ".into(), notes: " see #12 ".into(), ..TaskSpec::default() };
        let spec = spec.normalized();
        assert_eq!((spec.title.as_str(), spec.notes.as_str(), spec.validate()), ("Fix sign-in", "see #12", Ok(())));
        let two_lines = TaskSpec { title: "a\nb".into(), ..TaskSpec::default() };
        assert_eq!(two_lines.validate(), Err(TaskError::BadTitle));
        for status in TaskStatus::ALL {
            assert_eq!(TaskStatus::parse(status.as_str()), Some(status));
        }
    }
}
