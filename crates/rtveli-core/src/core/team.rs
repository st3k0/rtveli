//! The team tools' core end: each call arrives through the [`Hub`] with a session token, and runs
//! here as the agent of that session, in its channel, within Rtveli's limits.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rtveli_agents::{McpServer, Wake};
use rtveli_hub::{ENV_ADDR, ENV_TOKEN, Hub, SERVER_NAME, tools};
use rtveli_model::{AgentRef, Author, ChannelKind, MessageBody};
use serde_json::Value;

use super::Core;
use super::turns::{SessionKey, Work};
use crate::prompt;

/// How many times work may be handed on in one chain (Ada → Linus → Grace → …).
pub const MAX_HANDOFF_DEPTH: u8 = 4;
/// How many handoffs a channel may have in an hour. Stops agents from burning through a plan
/// by handing work back and forth.
pub const MAX_HANDOFFS_PER_HOUR: usize = 20;
const HOUR: Duration = Duration::from_secs(60 * 60);

pub(super) struct Team {
    hub: Hub,
    /// The MCP server program agents start, and its arguments.
    program: PathBuf,
    args: Vec<String>,
    /// Session token → the session it speaks for.
    pub(super) tokens: HashMap<String, SessionKey>,
    /// Recent handoffs per channel, for the hourly limit.
    handoffs: HashMap<rtveli_model::ChannelId, VecDeque<Instant>>,
}

impl Team {
    pub(super) fn start(program: PathBuf, args: Vec<String>, wake: Wake) -> io::Result<Team> {
        Ok(Team { hub: Hub::start(wake)?, program, args, tokens: HashMap::new(), handoffs: HashMap::new() })
    }

    /// The MCP server entry for a session holding `token`.
    pub(super) fn server(&self, token: &str) -> McpServer {
        McpServer {
            name: SERVER_NAME.into(),
            command: self.program.clone(),
            args: self.args.clone(),
            env: vec![(ENV_ADDR.into(), self.hub.addr().to_string()), (ENV_TOKEN.into(), token.into())],
        }
    }
}

impl Core {
    /// Answer every waiting tool call. Returns whether there were any.
    pub(super) fn serve_team_calls(&mut self) -> bool {
        let Some(team) = &self.team else { return false };
        let calls: Vec<_> = std::iter::from_fn(|| team.hub.try_call()).collect();
        let any = !calls.is_empty();
        for call in calls {
            let result = self.run_tool(&call.token, &call.tool, &call.arguments);
            if let Err(why) = &result {
                tracing::info!(tool = call.tool, "team tool refused: {why}");
            }
            call.answer(result);
        }
        any
    }

    fn run_tool(&mut self, token: &str, tool: &str, args: &Value) -> Result<String, String> {
        let key = self.team.as_ref().and_then(|t| t.tokens.get(token)).copied().ok_or("This session has ended.")?;
        tracing::info!(agent = %key.agent, channel = %key.channel, tool, "team tool");
        let text = |name: &str| {
            args.get(name)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or(format!("Give `{name}`."))
        };
        match tool {
            tools::HANDOFF => {
                let review = args.get("review").and_then(Value::as_bool).unwrap_or(false);
                self.handoff(key, text("to")?, text("task")?, review)
            }
            tools::POST_MESSAGE => self.post_message(key, text("text")?),
            tools::READ_CHANNEL => Ok(self.read_channel(key, args.get("limit").and_then(Value::as_u64).unwrap_or(20))),
            tools::LIST_MEMBERS => Ok(self.list_members(key)),
            tools::CREATE_TASK => {
                let notes = args.get("notes").and_then(Value::as_str).unwrap_or_default();
                let assignee = args.get("assignee").and_then(Value::as_str).filter(|s| !s.trim().is_empty());
                self.create_task_by_agent(key, text("title")?, notes, assignee)
            }
            tools::LIST_TASKS => Ok(self.list_tasks(args.get("status").and_then(Value::as_str))),
            tools::UPDATE_TASK => {
                let id = args.get("id").and_then(Value::as_i64).ok_or("Give `id`, the task's number.")?;
                let status = args.get("status").and_then(Value::as_str);
                let note = args.get("note").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
                self.update_task_by_agent(key, rtveli_model::TaskId(id), status, note)
            }
            tools::REMEMBER => {
                let team = args.get("team").and_then(Value::as_bool).unwrap_or(false);
                self.remember_by_agent(key, text("note")?, team)
            }
            other => Err(format!("There is no tool called {other}.")),
        }
    }

    fn handoff(&mut self, key: SessionKey, to: &str, task: &str, review: bool) -> Result<String, String> {
        let channel = self.channel(key.channel).cloned().ok_or("This channel no longer exists.")?;
        let here = format!("#{}", channel.name());
        if channel.kind == ChannelKind::Direct {
            return Err("Handoffs work in group channels, and this is your direct channel with the user. Ask the \
                        user to bring you and the other agent into a channel."
                .into());
        }
        let wanted = to.trim_start_matches('@').to_lowercase();
        let target = channel
            .spec
            .members
            .iter()
            .filter_map(|&m| self.agent(m))
            .find(|a| a.name().to_lowercase() == wanted)
            .ok_or(format!("No agent named {to} is in {here}. Use list_members to see who is."))?;
        if target.id == key.agent {
            return Err("That's you. Do the task yourself, or hand it to another agent.".into());
        }
        let target = AgentRef { id: target.id, name: target.name().to_string() };
        let depth = self.live.get(&key).map_or(0, |l| l.depth) + 1;
        if depth > MAX_HANDOFF_DEPTH {
            return Err(format!(
                "This work has been handed on {MAX_HANDOFF_DEPTH} times already, Rtveli's limit. Finish it yourself, \
                 or tell the user what is left."
            ));
        }
        let team = self.team.as_mut().ok_or("Team tools are off.")?;
        let recent = team.handoffs.entry(channel.id).or_default();
        let now = Instant::now();
        while recent.front().is_some_and(|&t| now.duration_since(t) > HOUR) {
            recent.pop_front();
        }
        if recent.len() >= MAX_HANDOFFS_PER_HOUR {
            return Err(format!(
                "{here} has had {MAX_HANDOFFS_PER_HOUR} handoffs in the last hour, Rtveli's limit. Finish the work \
                 yourself, or tell the user what is left."
            ));
        }
        recent.push_back(now);

        let from = self.agent_ref(key.agent);
        // Handing changes over for review: the task says where they are.
        let (branch, note) = match review.then(|| self.review_note(key.agent)).flatten() {
            Some((branch, note)) => (Some(branch), note),
            None => (None, String::new()),
        };
        let task = format!("{task}{note}");
        let task = task.as_str();
        let conversation = self.conversations.get_mut(&key.channel).ok_or("This channel no longer exists.")?;
        let body = MessageBody::Handoff { to: target.clone(), task: task.to_string(), branch };
        let id = conversation.push(&self.store, Author::Agent(from.clone()), body).map_err(|e| e.to_string())?.id;
        let target_key = SessionKey { agent: target.id, channel: key.channel };
        let busy = self.status(target.id, key.channel).is_busy();
        self.queue.entry(target_key).or_default().push_back(Work::Handoff {
            id,
            from: from.name,
            task: task.to_string(),
            depth,
        });
        self.start_next(target_key);
        let when = if busy { "They are busy, so it waits until they finish." } else { "They are starting on it." };
        Ok(format!("Handed to {}. {when} They will reply in {here}; you don't need to wait for them.", target.name))
    }

    /// An agent keeps a note; the channel says so, so people know what it will remember.
    fn remember_by_agent(&mut self, key: SessionKey, note: &str, team: bool) -> Result<String, String> {
        let memory = self.remember((!team).then_some(key.agent), note).map_err(|e| e.to_string())?;
        let name = self.agent_name(key.agent);
        let text = if team {
            format!("{name} noted for the team: {}", memory.text)
        } else {
            format!("{name} will remember: {}", memory.text)
        };
        let author = Author::Agent(self.agent_ref(key.agent));
        if let Some(conversation) = self.conversations.get_mut(&key.channel) {
            conversation.push(&self.store, author, MessageBody::Notice { text }).map_err(|e| e.to_string())?;
        }
        Ok(if team { "Noted for the whole team.".into() } else { "Noted. Your next sessions start with it.".into() })
    }

    fn post_message(&mut self, key: SessionKey, text: &str) -> Result<String, String> {
        let author = Author::Agent(self.agent_ref(key.agent));
        let name = self.channel(key.channel).map(|c| c.name().to_string()).unwrap_or_default();
        let conversation = self.conversations.get_mut(&key.channel).ok_or("This channel no longer exists.")?;
        conversation.push(&self.store, author, MessageBody::Agent { text: text.into() }).map_err(|e| e.to_string())?;
        Ok(format!("Posted in #{name}."))
    }

    fn read_channel(&self, key: SessionKey, limit: u64) -> String {
        let Some(reader) = self.agent(key.agent) else { return String::new() };
        let limit = usize::try_from(limit.clamp(1, 100)).unwrap_or(20);
        let messages = self.messages(key.channel);
        let lines: Vec<String> = messages[messages.len().saturating_sub(limit)..]
            .iter()
            .filter_map(|m| prompt::history_line(m, reader))
            .collect();
        if lines.is_empty() { "No messages yet.".into() } else { lines.join("\n") }
    }

    fn list_members(&self, key: SessionKey) -> String {
        let Some(channel) = self.channel(key.channel) else { return String::new() };
        let mut lines = vec![format!("Agents in #{}:", channel.name())];
        for agent in channel.spec.members.iter().filter_map(|&m| self.agent(m)) {
            let you = if agent.id == key.agent { " (you)" } else { "" };
            let role = if agent.role().is_empty() { String::new() } else { format!(": {}", agent.role()) };
            let status = match self.status(agent.id, key.channel) {
                s if s.is_busy() => "busy",
                _ => "free",
            };
            lines.push(format!("- {}{you}{role} ({}, {status})", agent.name(), agent.spec.provider.label()));
        }
        lines.join("\n")
    }
}
