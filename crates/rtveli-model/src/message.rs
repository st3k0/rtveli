use serde::{Deserialize, Serialize};

use crate::{AgentId, ChannelId, PersonId, PersonRef, RunId, StepId, ThreadId, ThreadOutcome, Timestamp};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MessageId(pub i64);

/// One entry in a channel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: MessageId,
    pub channel: ChannelId,
    /// The thread it's in; `None` in the main chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<ThreadId>,
    pub author: Author,
    pub at: Timestamp,
    pub body: MessageBody,
    /// What the turn this message ends spent: on an agent's last entry of a turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spent: Option<crate::Spend>,
    /// The model that answered, on a turn given a model of its own rather than the agent's: on
    /// the same entry as `spent`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl Message {
    /// Whether it is news for `reader` (`None`: the person at this computer), the kind that
    /// makes a channel unread and is worth a notification: what an agent or someone else said, an
    /// error, a handoff, a workflow's request or question. Tool steps, thoughts, notes and
    /// checkpoints aren't, and neither is what the reader wrote.
    pub fn is_news_for(&self, reader: Option<PersonId>) -> bool {
        let theirs = match (&self.author, reader) {
            (Author::User, None) => true,
            (Author::Person(person), Some(me)) => person.id == me,
            _ => false,
        };
        !theirs
            && matches!(
                self.body,
                MessageBody::User { .. }
                    | MessageBody::Agent { .. }
                    | MessageBody::Error { .. }
                    | MessageBody::Handoff { .. }
                    | MessageBody::WorkflowStep { .. }
                    | MessageBody::Approval { .. }
                    | MessageBody::Question { .. }
                    | MessageBody::Plan { .. }
                    | MessageBody::ThreadReport { .. }
            )
    }
}

/// Who an entry is from. An agent's name is kept with it, so the history still reads well after
/// the agent is renamed or deleted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Author {
    /// The person at this computer (the desktop app).
    User,
    /// Someone on a shared workspace, through the server.
    Person(PersonRef),
    Agent(AgentRef),
    /// Rtveli itself.
    System,
}

impl Author {
    /// Whether a person wrote it (at this computer or through the server).
    pub fn is_person(&self) -> bool {
        matches!(self, Author::User | Author::Person(_))
    }

    /// A person's name, for what they wrote; "You" at this computer.
    /// Who wrote it, as a reply names them: a person, an agent, or Rtveli.
    pub fn name(&self) -> &str {
        match self {
            Author::Agent(agent) => &agent.name,
            Author::System => "Rtveli",
            other => other.person_name().unwrap_or("You"),
        }
    }

    pub fn person_name(&self) -> Option<&str> {
        match self {
            Author::User => Some("You"),
            Author::Person(person) => Some(&person.name),
            Author::Agent(_) | Author::System => None,
        }
    }

    pub fn agent(&self) -> Option<AgentId> {
        match self {
            Author::Agent(agent) => Some(agent.id),
            Author::User | Author::Person(_) | Author::System => None,
        }
    }
}

/// An agent as named at the time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRef {
    pub id: AgentId,
    pub name: String,
}

/// What a reply answers: the message, who wrote it, and the start of what they said, kept with
/// the reply so it shows even when the original is too far back to be loaded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub message: MessageId,
    pub author: String,
    pub text: String,
}

impl Reply {
    /// How much of the original a reply keeps.
    pub const QUOTE_CHARS: usize = 200;

    /// A reply to `message`: its author's name, and its words cut to a quote on one line.
    pub fn to(message: &Message) -> Reply {
        let words = message.body.text().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        let mut text: String = words.chars().take(Reply::QUOTE_CHARS).collect();
        if words.chars().count() > Reply::QUOTE_CHARS {
            text.push('…');
        }
        Reply { message: message.id, author: message.author.name().to_string(), text }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MessageBody {
    /// Something the user wrote, with the files they attached.
    User {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
        /// The message it answers, as it was when answered.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<Reply>,
        /// When its writer last changed it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        edited: Option<Timestamp>,
        /// The agents whose running turn it went into, as guidance for the work under way, rather
        /// than waiting for a turn of its own. An agent is named once the words reached it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        steered: Vec<AgentId>,
    },
    /// An agent's visible reply.
    Agent { text: String },
    /// An agent's reasoning, when the provider shares it.
    Thought { text: String },
    /// A tool an agent ran: reading a file, running a command, editing.
    Tool(ToolCall),
    /// The author handed a task to another agent in the channel; `branch` when it handed its
    /// changes over for review.
    Handoff {
        to: AgentRef,
        task: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
    },
    /// An isolated agent's turn left changes, saved as a commit on its branch.
    Checkpoint { commit: String, files: u32, insertions: u32, deletions: u32 },
    /// A workflow's step for an agent.
    WorkflowStep { workflow: String, run: RunId, to: AgentRef, text: String },
    /// A workflow waits for the user's approval; `approved` is filled in when they answer, with
    /// `note` if they said why. `step` is the approval step it asks about, so an answer can name
    /// it (none on approvals posted before steps were named).
    Approval {
        workflow: String,
        run: RunId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<StepId>,
        text: String,
        approved: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// The author (an agent) asks the people here something; `answer` is filled in when someone
    /// answers, and the agent hears it as a new message.
    Question {
        text: String,
        /// Answers to pick from, if the agent offered some; any answer may be typed.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        options: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answer: Option<Answer>,
    },
    /// The author (an agent) asks an owner for a secret it needs (`ask_for_secret`). An owner
    /// sets it, which keeps it in the vault for that agent, or declines; the value is never in
    /// the message. `exists`: a secret by that name was there when it asked, so setting it means
    /// replacing it.
    SecretAsk {
        name: String,
        why: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        exists: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answer: Option<SecretAnswer>,
    },
    /// The author (an agent) proposes how it will do what it was asked, and does nothing until
    /// someone approves it; its steps move as the approved plan is carried out.
    Plan {
        /// What the plan does, in a line.
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        steps: Vec<PlanStep>,
        state: PlanState,
        /// Who approved, changed or discarded it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
    },
    /// One request put to several agents at once, each on its own: how each attempt went, side
    /// by side, until someone keeps one.
    Attempts {
        /// What was asked.
        text: String,
        attempts: Vec<Attempt>,
        /// The agent whose attempt was kept.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kept: Option<AgentId>,
        /// Who kept it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
    },
    /// A thread's first run ended: one line in the main chat, by the thread's agent. `title` is
    /// kept so the line still reads once the thread is deleted.
    ThreadReport {
        thread: ThreadId,
        title: String,
        /// The first line of the thread's last answer; empty when it stopped or failed.
        summary: String,
        outcome: ThreadOutcome,
    },
    /// A note from Rtveli ("Stopped.").
    Notice { text: String },
    /// Something went wrong ("Claude Code stopped (exit code 1)").
    Error { text: String },
}

impl MessageBody {
    /// What a person wrote, with nothing attached.
    pub fn user(text: impl Into<String>) -> MessageBody {
        MessageBody::User {
            text: text.into(),
            attachments: Vec::new(),
            reply_to: None,
            edited: None,
            steered: Vec::new(),
        }
    }

    /// The files attached to it.
    pub fn attachments(&self) -> &[Attachment] {
        match self {
            MessageBody::User { attachments, .. } => attachments,
            _ => &[],
        }
    }

    /// A stable name for storage and logs.
    pub fn kind(&self) -> &'static str {
        match self {
            MessageBody::User { .. } => "user",
            MessageBody::Agent { .. } => "agent",
            MessageBody::Thought { .. } => "thought",
            MessageBody::Tool(_) => "tool",
            MessageBody::Handoff { .. } => "handoff",
            MessageBody::Checkpoint { .. } => "checkpoint",
            MessageBody::WorkflowStep { .. } => "workflow_step",
            MessageBody::Approval { .. } => "approval",
            MessageBody::Question { .. } => "question",
            MessageBody::SecretAsk { .. } => "secret_ask",
            MessageBody::Plan { .. } => "plan",
            MessageBody::Attempts { .. } => "attempts",
            MessageBody::ThreadReport { .. } => "thread_report",
            MessageBody::Notice { .. } => "notice",
            MessageBody::Error { .. } => "error",
        }
    }

    /// The text of a text entry (a handoff's task); `None` for a tool call.
    pub fn text(&self) -> Option<&str> {
        match self {
            MessageBody::User { text, .. }
            | MessageBody::Agent { text }
            | MessageBody::Thought { text }
            | MessageBody::Notice { text }
            | MessageBody::Error { text }
            | MessageBody::Handoff { task: text, .. }
            | MessageBody::WorkflowStep { text, .. }
            | MessageBody::Approval { text, .. }
            | MessageBody::Question { text, .. }
            | MessageBody::SecretAsk { why: text, .. }
            | MessageBody::Plan { text, .. }
            | MessageBody::Attempts { text, .. }
            | MessageBody::ThreadReport { summary: text, .. } => Some(text),
            MessageBody::Tool(_) | MessageBody::Checkpoint { .. } => None,
        }
    }

    /// One short line for a list of conversations: "Fixed, and handed the review to Linus.",
    /// "Edit src/session.rs", "handed a task to Linus". At most `max` characters.
    pub fn summary(&self, max: usize) -> String {
        let line = match self {
            MessageBody::Tool(call) if call.title.is_empty() => call.kind.clone(),
            MessageBody::Tool(call) => call.title.clone(),
            MessageBody::Handoff { to, .. } => format!("handed a task to {}", to.name),
            MessageBody::Checkpoint { files, .. } => {
                format!("saved a checkpoint ({files} {})", if *files == 1 { "file" } else { "files" })
            }
            MessageBody::WorkflowStep { workflow, to, .. } => format!("{workflow}: a step for {}", to.name),
            MessageBody::Approval { workflow, approved: None, .. } => format!("{workflow} waits for approval"),
            MessageBody::Approval { workflow, .. } => format!("{workflow}: answered"),
            MessageBody::Question { text, answer: None, .. } => format!("asks: {text}"),
            MessageBody::SecretAsk { name, answer: None, .. } => format!("asks for the secret {name}"),
            MessageBody::SecretAsk { name, answer: Some(answer), .. } if answer.set => format!("got the secret {name}"),
            MessageBody::SecretAsk { name, .. } => format!("asked for the secret {name}"),
            MessageBody::Plan { text, state: PlanState::Proposed, .. } => format!("plans: {text}"),
            MessageBody::Attempts { attempts, kept: None, .. } => {
                let names: Vec<&str> = attempts.iter().map(|a| a.agent.name.as_str()).collect();
                format!("{} are trying", names.join(", "))
            }
            MessageBody::ThreadReport { title, summary, outcome, .. } => match outcome {
                ThreadOutcome::Done if summary.is_empty() => format!("finished \u{201c}{title}\u{201d}"),
                ThreadOutcome::Done => format!("finished \u{201c}{title}\u{201d}: {summary}"),
                ThreadOutcome::Stopped => format!("stopped \u{201c}{title}\u{201d}"),
                ThreadOutcome::Failed => format!("ran into a problem in \u{201c}{title}\u{201d}"),
            },
            other => other.text().unwrap_or_default().to_string(),
        };
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.chars().count() <= max {
            return line;
        }
        let cut: String = line.chars().take(max.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    }
}

/// An owner's answer to an agent's ask for a secret: set (the value went to the vault, never
/// here), kept (the agent uses the one already there), or declined.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretAnswer {
    /// The agent has it now: set, or kept.
    pub set: bool,
    /// It was kept as it was, rather than set: `set` too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
    /// Who answered, as named then.
    pub by: String,
}

/// Someone's answer to an agent's question.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub text: String,
    /// Who answered, as named then.
    pub by: String,
}

/// A tool call as the agent reported it, updated in place as it progresses.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    /// The agent's id for the call, unique within its session.
    pub call_id: String,
    pub title: String,
    /// What sort of tool: `read`, `edit`, `execute`, `search`, `fetch`, `think`, `other`...
    pub kind: String,
    pub status: ToolStatus,
    /// File changes the call made or proposes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<FileEdit>,
    /// What it was given: the command it ran, or its arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    /// What it printed or returned, the end of it when long (see [`ToolCall::keep_output`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

impl ToolCall {
    /// What Browse asks the person to do, when this call is Browse handing them a browser tab (a
    /// sign-in, a code, a payment): its own `handoff` tool, or an `execute` script that calls
    /// `handoff(…)`, as it gives every program but OpenCode. Empty when it doesn't say.
    pub fn browse_handoff(&self) -> Option<String> {
        let tool = browse_tool(&self.title)?;
        let input: Option<serde_json::Value> = self.input.as_deref().and_then(|i| serde_json::from_str(i).ok());
        match tool {
            "handoff" => Some(
                input
                    .as_ref()
                    .and_then(|i| i.get("message")?.as_str())
                    .map(|m| m.trim().to_string())
                    .unwrap_or_default(),
            ),
            "execute" => {
                let script = match &input {
                    Some(input) => strings(input).find(|s| s.contains("handoff("))?,
                    None => self.input.as_deref().filter(|i| i.contains("handoff("))?,
                };
                Some(handoff_message(script).unwrap_or_default())
            }
            _ => None,
        }
    }

    /// The most of a call's output kept, in bytes.
    pub const OUTPUT_LIMIT: usize = 16 * 1024;

    /// `output` as kept: its last [`Self::OUTPUT_LIMIT`] bytes, from a line start, under a
    /// line that says the rest was cut. The end is what matters: the error, the summary.
    pub fn keep_output(output: &str) -> String {
        let output = output.trim_end();
        if output.len() <= Self::OUTPUT_LIMIT {
            return output.to_string();
        }
        let mut start = output.len() - Self::OUTPUT_LIMIT;
        while !output.is_char_boundary(start) {
            start += 1;
        }
        let tail = &output[start..];
        let tail = tail.find('\n').map_or(tail, |i| &tail[i + 1..]);
        format!("\u{2026} earlier output cut\n{tail}")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    #[default]
    Pending,
    InProgress,
    Completed,
    Failed,
}

impl ToolStatus {
    /// From an ACP status string; unknown values count as pending.
    pub fn from_acp(status: &str) -> ToolStatus {
        match status {
            "in_progress" => ToolStatus::InProgress,
            "completed" => ToolStatus::Completed,
            "failed" => ToolStatus::Failed,
            _ => ToolStatus::Pending,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ToolStatus::Pending => "pending",
            ToolStatus::InProgress => "running",
            ToolStatus::Completed => "done",
            ToolStatus::Failed => "failed",
        }
    }

    pub fn is_finished(self) -> bool {
        matches!(self, ToolStatus::Completed | ToolStatus::Failed)
    }
}

/// The Browse tool a call's title names: `mcp__browse__handoff` as most programs title MCP tools,
/// `browse_handoff` as OpenCode does.
fn browse_tool(title: &str) -> Option<&str> {
    let title = title.trim();
    let server = crate::McpServerSpec::BROWSE;
    title
        .strip_prefix("mcp__")
        .and_then(|t| t.strip_prefix(server))
        .and_then(|t| t.strip_prefix("__"))
        .or_else(|| title.strip_prefix(server).and_then(|t| t.strip_prefix('_')))
}

/// Every string in a tool's arguments, however deep.
fn strings(value: &serde_json::Value) -> Box<dyn Iterator<Item = &str> + '_> {
    match value {
        serde_json::Value::String(s) => Box::new(std::iter::once(s.as_str())),
        serde_json::Value::Array(items) => Box::new(items.iter().flat_map(strings)),
        serde_json::Value::Object(fields) => Box::new(fields.values().flat_map(strings)),
        _ => Box::new(std::iter::empty()),
    }
}

/// The message a script's first `handoff("…")` passes, written as a string literal or as
/// `handoff({ message: "…" })`.
fn handoff_message(script: &str) -> Option<String> {
    let (_, after) = script.split_once("handoff(")?;
    let mut rest = after.trim_start();
    if rest.starts_with('{') {
        rest = rest.split_once("message")?.1.trim_start().strip_prefix(':')?.trim_start();
    }
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\'' | '`'))?;
    let mut text = String::new();
    let mut chars = rest[quote.len_utf8()..].chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => text.push(chars.next()?),
            c if c == quote => return Some(text.trim().to_string()),
            c => text.push(c),
        }
    }
    None
}

/// One file's change: the whole old and new text, as ACP reports it (`old_text` is `None` for a
/// new file), or a patch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEdit {
    pub path: String,
    pub old_text: Option<String>,
    pub new_text: String,
    /// The change as unified-diff hunks, when the agent reports a patch rather than whole texts
    /// (Codex). Then `old_text` is `None` and `new_text` empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
}

impl FileEdit {
    /// A change given as whole texts; `old` is `None` for a new file.
    pub fn texts(path: impl Into<String>, old: Option<&str>, new: impl Into<String>) -> FileEdit {
        FileEdit { path: path.into(), old_text: old.map(String::from), new_text: new.into(), diff: None }
    }

    /// A change given as unified-diff hunks.
    pub fn patch(path: impl Into<String>, diff: impl Into<String>) -> FileEdit {
        FileEdit { path: path.into(), old_text: None, new_text: String::new(), diff: Some(diff.into()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browse_handing_a_tab_to_the_person_is_recognised_in_either_form() {
        let call = |title: &str, input: &str| ToolCall {
            title: title.into(),
            input: Some(input.into()),
            ..ToolCall::default()
        };
        let own = call("mcp__browse__handoff", r#"{"message":" Sign in to GitHub, then press Continue. ","tab":"t1"}"#);
        assert_eq!(own.browse_handoff().as_deref(), Some("Sign in to GitHub, then press Continue."));
        assert_eq!(call("browse_handoff", "{}").browse_handoff().as_deref(), Some(""), "as OpenCode titles it");

        let script = r#"{"code":"await page.goto('https://bank.example');\nawait handoff('Approve the payment in your bank\\'s app');"}"#;
        assert_eq!(
            call("mcp__browse__execute", script).browse_handoff().as_deref(),
            Some("Approve the payment in your bank's app")
        );
        let object = r#"{"code":"await handoff({ message: \"Enter the code we texted you\", tab })"}"#;
        assert_eq!(
            call("mcp__browse__execute", object).browse_handoff().as_deref(),
            Some("Enter the code we texted you")
        );
        let unsaid = r#"{"code":"await handoff(reason)"}"#;
        assert_eq!(call("mcp__browse__execute", unsaid).browse_handoff().as_deref(), Some(""));

        assert_eq!(call("mcp__browse__execute", r#"{"code":"await page.click('Save')"}"#).browse_handoff(), None);
        assert_eq!(call("mcp__browse__navigate", r#"{"url":"https://example.com"}"#).browse_handoff(), None);
        assert_eq!(call("mcp__rtveli__handoff", r#"{"message":"x"}"#).browse_handoff(), None, "Rtveli's own handoff");
        assert_eq!(call("mcp__browser__handoff", r#"{"message":"x"}"#).browse_handoff(), None);
    }

    #[test]
    fn summaries_are_one_short_line() {
        let long = MessageBody::Agent {
            text: "Fixed it.\n\nThe   expiry check was off by one, so tokens lived a second too long.".into(),
        };
        assert_eq!(long.summary(30), "Fixed it. The expiry check wa…");
        assert_eq!(long.summary(200), "Fixed it. The expiry check was off by one, so tokens lived a second too long.");
        let to = AgentRef { id: AgentId(2), name: "Linus".into() };
        assert_eq!(
            MessageBody::Handoff { to, task: "Review".into(), branch: None }.summary(80),
            "handed a task to Linus"
        );
        let call = ToolCall { title: "Run `cargo test`".into(), kind: "execute".into(), ..ToolCall::default() };
        assert_eq!(MessageBody::Tool(call).summary(80), "Run `cargo test`");
    }

    #[test]
    fn long_output_keeps_its_end_from_a_line_start() {
        assert_eq!(ToolCall::keep_output("ok\n"), "ok");
        let long: String = (0..4000).map(|i| format!("line {i}\n")).collect();
        let kept = ToolCall::keep_output(&long);
        assert!(kept.starts_with("\u{2026} earlier output cut\nline "), "{}", &kept[..40]);
        assert!(kept.ends_with("line 3999") && kept.len() <= ToolCall::OUTPUT_LIMIT + 40);
    }

    #[test]
    fn bodies_round_trip_through_json() {
        let bodies = [
            MessageBody::user("hi"),
            MessageBody::Tool(ToolCall {
                call_id: "t1".into(),
                title: "Edit main.rs".into(),
                kind: "edit".into(),
                status: ToolStatus::Completed,
                edits: vec![FileEdit::texts("/p/main.rs", None, "fn main() {}")],
                input: Some("cargo fmt".into()),
                output: Some("done".into()),
            }),
            MessageBody::Handoff {
                to: AgentRef { id: AgentId(2), name: "Linus".into() },
                task: "Review it".into(),
                branch: None,
            },
            MessageBody::Checkpoint { commit: "abc".into(), files: 2, insertions: 3, deletions: 1 },
            MessageBody::Error { text: "boom".into() },
        ];
        for body in bodies {
            let json = serde_json::to_string(&body).unwrap();
            assert_eq!(serde_json::from_str::<MessageBody>(&json).unwrap(), body, "{json}");
        }
    }

    #[test]
    fn statuses_come_from_acp_strings() {
        assert_eq!(ToolStatus::from_acp("in_progress"), ToolStatus::InProgress);
        assert_eq!(ToolStatus::from_acp("whatever"), ToolStatus::Pending);
        assert!(ToolStatus::Failed.is_finished());
    }
}

/// A file attached to a message. Rtveli keeps a copy of its own at `path` (on the machine that
/// runs the agents), which agents read; clients refer to it by `id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub id: AttachmentId,
    pub name: String,
    /// In bytes.
    pub size: u64,
    pub path: std::path::PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AttachmentId(pub i64);

impl Attachment {
    /// The largest file Rtveli takes, in bytes.
    pub const MAX_SIZE: u64 = 25 * 1024 * 1024;

    /// Whether it's a picture, by its name.
    pub fn is_image(&self) -> bool {
        let lower = self.name.to_lowercase();
        [".png", ".jpg", ".jpeg", ".gif", ".webp"].iter().any(|ext| lower.ends_with(ext))
    }

    /// "240 KB", "3.1 MB".
    pub fn size_label(&self) -> String {
        match self.size {
            s if s < 1024 => format!("{s} B"),
            s if s < 1024 * 1024 => format!("{} KB", s.div_ceil(1024)),
            s => format!("{:.1} MB", s as f64 / (1024.0 * 1024.0)),
        }
    }
}

/// A message that matched a search, with the words around the match. The matched words are
/// between [`SearchHit::MARK`] and [`SearchHit::END`] in `snippet`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    pub channel: ChannelId,
    pub message: MessageId,
    pub author: Author,
    pub at: Timestamp,
    pub snippet: String,
}

impl SearchHit {
    pub const MARK: char = '\u{2}';
    pub const END: char = '\u{3}';

    /// The snippet as runs of text, each saying whether it matched.
    pub fn runs(&self) -> Vec<(&str, bool)> {
        let mut runs = Vec::new();
        for (i, part) in self.snippet.split(Self::MARK).enumerate() {
            match part.split_once(Self::END) {
                Some((matched, rest)) if i > 0 => {
                    runs.push((matched, true));
                    runs.push((rest, false));
                }
                _ => runs.push((part, false)),
            }
        }
        runs.retain(|(text, _)| !text.is_empty());
        runs
    }
}

/// One step of an agent's plan, and how far it got.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanStep {
    pub text: String,
    #[serde(default)]
    pub status: StepStatus,
}

impl PlanStep {
    pub fn new(text: impl Into<String>) -> PlanStep {
        PlanStep { text: text.into(), status: StepStatus::Pending }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    #[default]
    Pending,
    Running,
    Done,
}

impl StepStatus {
    /// From the words agents use: ACP's `in_progress`, Codex's `inProgress`, `completed`.
    pub fn from_agent(word: &str) -> StepStatus {
        match word.to_ascii_lowercase().replace('_', "").as_str() {
            "inprogress" | "running" => StepStatus::Running,
            "completed" | "done" => StepStatus::Done,
            _ => StepStatus::Pending,
        }
    }
}

/// Where a proposed plan stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanState {
    /// It waits for someone to approve it, ask for changes or discard it; the agent waits too.
    Proposed,
    /// Approved, and being carried out.
    Approved,
    /// Someone asked for changes; a new plan follows.
    Revised,
    Discarded,
    /// Carried out.
    Done,
    /// Approved, but its turn was stopped or failed.
    Stopped,
}

/// One agent's go at a request several were asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attempt {
    pub agent: AgentRef,
    pub status: AttemptStatus,
    /// What it answered, once its turn ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    /// What it changed on its branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<Changes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spent: Option<crate::Spend>,
    /// The commit its branch was on when it started, to go back to if it isn't kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttemptStatus {
    /// Waiting for its turn, or at work.
    Running,
    Done,
    /// Its turn was stopped or failed.
    Failed,
}

/// Files changed, and lines added and taken out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    pub files: u32,
    pub insertions: u32,
    pub deletions: u32,
}
