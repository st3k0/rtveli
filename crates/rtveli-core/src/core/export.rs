//! A chat as Markdown: every message from the first, under its day, with who wrote it and when.
//! Tool steps are one line each; thoughts are left out.

use std::fmt::Write as _;

use rtveli_model::{Author, Channel, ChannelId, ChannelKind, Message, MessageBody, Timestamp};
use rtveli_store::StoreError;

use super::Core;
use crate::command::CoreError;

impl Core {
    /// The whole chat, as Markdown.
    pub fn export_chat(&self, channel: ChannelId) -> Result<String, CoreError> {
        let chat = self.channel(channel).ok_or(StoreError::NoSuchChannel(channel))?;
        let messages = self.store.recent_messages(channel, None, usize::MAX)?;
        Ok(chat_markdown(chat, &messages, &self.tz, Timestamp::now()))
    }
}

pub(crate) fn chat_markdown(chat: &Channel, messages: &[Message], tz: &jiff::tz::TimeZone, now: Timestamp) -> String {
    let at = |t: Timestamp| jiff::Timestamp::from_millisecond(t.0).unwrap_or_default().to_zoned_datetime(tz.clone());
    let mut out = String::new();
    let title = match chat.kind {
        ChannelKind::Group => format!("#{}", chat.name()),
        ChannelKind::Direct => format!("Chat with {}", chat.name()),
    };
    let _ = writeln!(out, "# {title}\n");
    if !chat.spec.topic.trim().is_empty() {
        let _ = writeln!(out, "{}\n", chat.spec.topic.trim());
    }
    let _ = writeln!(out, "Exported from Rtveli on {}.\n", at(now).strftime("%Y-%m-%d %H:%M"));
    let (mut day, mut last) = (String::new(), None::<String>);
    for message in messages {
        if matches!(message.body, MessageBody::Thought { .. }) {
            continue;
        }
        let when = at(message.at);
        let today = when.strftime("%A %-d %B %Y").to_string();
        if today != day {
            let _ = writeln!(out, "## {today}\n");
            day = today;
            last = None;
        }
        let who = message.author.name().to_string();
        let edited = matches!(message.body, MessageBody::User { edited: Some(_), .. });
        let speaks =
            matches!(message.body, MessageBody::User { .. } | MessageBody::Agent { .. } | MessageBody::Question { .. });
        // A heading for each new speaker; their next messages follow under it.
        if speaks && (last.as_deref() != Some(&who) || edited) && message.author != Author::System {
            let mark = if edited { " (edited)" } else { "" };
            let _ = writeln!(out, "**{who}** · {}{mark}\n", when.strftime("%H:%M"));
            last = Some(who.clone());
        } else if !speaks {
            last = None;
        }
        let _ = writeln!(out, "{}\n", body(message, &who));
    }
    out
}

fn body(message: &Message, who: &str) -> String {
    match &message.body {
        MessageBody::User { text, attachments, reply_to, .. } => {
            let mut lines = Vec::new();
            if let Some(reply) = reply_to {
                lines.push(format!("> Replying to {}: {}", reply.author, reply.text));
                lines.push(String::new());
            }
            if !text.trim().is_empty() {
                lines.push(text.trim().to_string());
            }
            if !attachments.is_empty() {
                let names: Vec<&str> = attachments.iter().map(|a| a.name.as_str()).collect();
                lines.push(format!("*Attached: {}*", names.join(", ")));
            }
            lines.join("\n")
        }
        MessageBody::Agent { text } => text.trim().to_string(),
        MessageBody::Tool(call) => {
            let files: Vec<&str> = call.edits.iter().map(|e| e.path.as_str()).collect();
            let changed = if files.is_empty() { String::new() } else { format!(", changed {}", files.join(", ")) };
            format!("- *{who}: {} ({}{changed})*", call.title, call.status.label())
        }
        MessageBody::Handoff { to, task, .. } => format!("**{who} handed {} a task:** {}", to.name, task.trim()),
        MessageBody::Checkpoint { commit, files, insertions, deletions } => {
            let short: String = commit.chars().take(7).collect();
            format!("*Checkpoint {short}: {files} files, +{insertions} −{deletions}*")
        }
        MessageBody::WorkflowStep { workflow, to, text, .. } => {
            format!("**Workflow “{workflow}”, for {}:** {}", to.name, text.trim())
        }
        MessageBody::Approval { workflow, text, approved, note, .. } => {
            let state = match approved {
                Some(true) => "approved",
                Some(false) => "rejected",
                None => "waiting",
            };
            let note = note.as_ref().map(|n| format!(" \u{2014} {}", n.trim())).unwrap_or_default();
            format!("**Approval for “{workflow}” ({state}):** {}{note}", text.trim())
        }
        MessageBody::Plan { text, steps, state, by } => {
            let mut out = format!("**{who}'s plan ({}):** {}", plan_state_word(*state), text.trim());
            if let Some(by) = by {
                let _ = write!(out, " *({by})*");
            }
            for (i, step) in steps.iter().enumerate() {
                let mark = match step.status {
                    rtveli_model::StepStatus::Done => "x",
                    _ => " ",
                };
                let _ = write!(out, "\n{}. [{mark}] {}", i + 1, step.text);
            }
            out
        }
        MessageBody::ThreadReport { title, summary, outcome, .. } => format!("*{}*", outcome.line(who, title, summary)),
        MessageBody::SecretAsk { name, why, answer, .. } => {
            let answer = match answer {
                Some(answer) if answer.kept => format!(" *({} let it use the one there)*", answer.by),
                Some(answer) if answer.set => format!(" *({} set it)*", answer.by),
                Some(answer) => format!(" *({} said no)*", answer.by),
                None => String::new(),
            };
            format!("**{who} asked for the secret {name}:** {}{answer}", why.trim())
        }
        MessageBody::Attempts { text, attempts, kept, by } => {
            let mut out = format!("**Asked of several:** {}", text.trim());
            for attempt in attempts {
                let mark = if *kept == Some(attempt.agent.id) { " (kept)" } else { "" };
                let answer = attempt.answer.as_deref().unwrap_or("(no answer)");
                let _ = write!(out, "\n\n**{}{mark}:** {}", attempt.agent.name, answer.trim());
            }
            if let Some(by) = by {
                let _ = write!(out, "\n\n*Kept by {by}.*");
            }
            out
        }
        MessageBody::Question { text, options, answer } => {
            let mut out = format!("**Question:** {}", text.trim());
            if !options.is_empty() {
                let _ = write!(out, " ({})", options.join(" / "));
            }
            if let Some(answer) = answer {
                let _ = write!(out, "\n\n**{} answered:** {}", answer.by, answer.text);
            }
            out
        }
        MessageBody::Notice { text } => format!("*{}*", text.trim()),
        MessageBody::Error { text } => format!("**Error:** {}", text.trim()),
        MessageBody::Thought { .. } => String::new(),
    }
}

/// How a plan stands, in a word for the export.
fn plan_state_word(state: rtveli_model::PlanState) -> &'static str {
    match state {
        rtveli_model::PlanState::Proposed => "waiting for approval",
        rtveli_model::PlanState::Approved => "approved",
        rtveli_model::PlanState::Revised => "changes asked",
        rtveli_model::PlanState::Discarded => "discarded",
        rtveli_model::PlanState::Done => "done",
        rtveli_model::PlanState::Stopped => "stopped",
    }
}
