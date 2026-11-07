//! The prompt builder: what an agent is told at the start of a session.
//!
//! Provider sessions are disposable (a restart, a crash, a changed provider all start a new one),
//! so the first prompt of every session carries the agent's instructions and a summary of the
//! stored conversation. Later prompts in the same session are sent as typed.

use std::fmt::Write as _;

use rtveli_model::{Agent, Message, MessageBody};

/// At most this many earlier messages are replayed into a new session.
const HISTORY_MESSAGES: usize = 30;
/// Each replayed message is cut to this many characters.
const MESSAGE_CHARS: usize = 1_500;

/// The first prompt of a new session: instructions, then the conversation so far, then `text`.
/// With no instructions and no history it is just `text`.
pub fn first_prompt(agent: &Agent, history: &[Message], text: &str) -> String {
    let instructions = agent.spec.instructions.trim();
    let lines: Vec<String> = history.iter().filter_map(|m| history_line(agent.name(), &m.body)).collect();
    if instructions.is_empty() && lines.is_empty() {
        return text.to_string();
    }

    let mut prompt = format!("You are {}, an AI agent working for the user in the Rtveli app.\n", agent.name());
    if !instructions.is_empty() {
        let _ = write!(prompt, "\nYour instructions:\n{instructions}\n");
    }
    if !lines.is_empty() {
        let skip = lines.len().saturating_sub(HISTORY_MESSAGES);
        prompt.push_str("\nYour conversation with the user so far, restored from Rtveli's history:\n");
        if skip > 0 {
            let _ = writeln!(prompt, "({skip} earlier messages left out)");
        }
        for line in &lines[skip..] {
            prompt.push_str(line);
            prompt.push('\n');
        }
    }
    let _ = write!(prompt, "\nThe user's new message:\n{text}");
    prompt
}

/// One message as a line of the replayed conversation; `None` for what isn't worth replaying.
fn history_line(agent_name: &str, body: &MessageBody) -> Option<String> {
    let line = match body {
        MessageBody::User { text } => format!("User: {}", clip(text)),
        MessageBody::Agent { text } => format!("{agent_name}: {}", clip(text)),
        MessageBody::Tool(call) => format!("[{agent_name} used a tool: {} ({})]", call.title, call.status.label()),
        MessageBody::Thought { .. } | MessageBody::Notice { .. } | MessageBody::Error { .. } => return None,
    };
    Some(line)
}

fn clip(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().nth(MESSAGE_CHARS) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use rtveli_model::{AgentId, AgentSpec, MessageId, Timestamp, ToolCall, ToolStatus};

    use super::*;

    fn ada(instructions: &str) -> Agent {
        Agent {
            id: AgentId(1),
            spec: AgentSpec { name: "Ada".into(), instructions: instructions.into(), ..AgentSpec::default() },
        }
    }

    fn message(body: MessageBody) -> Message {
        Message { id: MessageId(0), agent: AgentId(1), at: Timestamp(0), body }
    }

    #[test]
    fn a_first_message_with_nothing_to_restore_is_sent_as_typed() {
        assert_eq!(first_prompt(&ada(""), &[], "Fix the test"), "Fix the test");
    }

    #[test]
    fn instructions_and_history_come_before_the_new_message() {
        let history = [
            message(MessageBody::User { text: "What's broken?".into() }),
            message(MessageBody::Thought { text: "private".into() }),
            message(MessageBody::Tool(ToolCall {
                title: "Run tests".into(),
                status: ToolStatus::Failed,
                ..ToolCall::default()
            })),
            message(MessageBody::Agent { text: "The sign-in test fails.".into() }),
            message(MessageBody::Error { text: "Ada stopped".into() }),
        ];
        let prompt = first_prompt(&ada("You fix bugs. Be brief."), &history, "Fix it");
        let expected = "You are Ada, an AI agent working for the user in the Rtveli app.\n\
            \nYour instructions:\nYou fix bugs. Be brief.\n\
            \nYour conversation with the user so far, restored from Rtveli's history:\n\
            User: What's broken?\n\
            [Ada used a tool: Run tests (failed)]\n\
            Ada: The sign-in test fails.\n\
            \nThe user's new message:\nFix it";
        assert_eq!(prompt, expected);
    }

    #[test]
    fn long_histories_are_trimmed_to_the_latest_messages() {
        let history: Vec<Message> =
            (0..40).map(|i| message(MessageBody::User { text: format!("m{i} {}", "x".repeat(2_000)) })).collect();
        let prompt = first_prompt(&ada(""), &history, "next");
        assert!(prompt.contains("(10 earlier messages left out)"));
        assert!(!prompt.contains("User: m9 ") && prompt.contains("User: m10 "));
        assert!(prompt.contains("…"), "long messages are clipped");
        assert!(prompt.len() < 30 * (MESSAGE_CHARS + 20) + 500);
    }
}
