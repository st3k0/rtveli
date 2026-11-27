//! The team tools' core end: each call arrives through the [`Hub`] with a session token, and runs
//! here as the agent of that session, in its channel, within Rtveli's limits.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rtveli_agents::{McpServer, Wake};
use rtveli_hub::{ENV_ADDR, ENV_PAGES, ENV_THREAD, ENV_TOKEN, Hub, SERVER_NAME, tools};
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
/// How many search hits an agent gets back.
const SEARCH_HITS: usize = 10;
/// How much of a branch's diff an agent reads at once.
const BRANCH_CHARS: usize = 12_000;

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

    /// The MCP server entry for a session holding `token`; with `pages`, it lists the browser
    /// panel's tools too; `in_thread`, it leaves out starting threads, since threads are one
    /// level deep.
    pub(super) fn server(&self, token: &str, pages: bool, in_thread: bool) -> McpServer {
        let mut env = vec![(ENV_ADDR.into(), self.hub.addr().to_string()), (ENV_TOKEN.into(), token.into())];
        if pages {
            env.push((ENV_PAGES.into(), "1".into()));
        }
        if in_thread {
            env.push((ENV_THREAD.into(), "1".into()));
        }
        McpServer::Stdio {
            name: SERVER_NAME.into(),
            command: self.program.clone(),
            args: self.args.clone(),
            env: env.into(),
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
            // The browser panel's tools wait for the app, which owns the pages.
            if tools::PAGE_TOOLS.contains(&call.tool.as_str()) {
                match self.team.as_ref().and_then(|t| t.tokens.get(&call.token)).copied() {
                    Some(key) => self.page_call(key, call),
                    None => call.answer(Err("This session has ended.".into())),
                }
                continue;
            }
            // Whatever the agent passes is kept or posted with secrets' values hidden.
            let mut arguments = call.arguments.clone();
            super::secrets::redact_value(&self.secrets.redactor, &mut arguments);
            let result = self.run_tool(&call.token, &call.tool, &arguments);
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
            tools::ASK_PERSON => {
                let options: Vec<String> = args
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|o| {
                        o.iter()
                            .filter_map(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default();
                self.ask_person(key, text("question")?, options)
            }
            tools::ASK_FOR_SECRET => self.ask_for_secret(key, text("name")?, text("why")?),
            tools::SEARCH_MESSAGES => self.search_by_agent(key, text("query")?),
            tools::PROPOSE_PLAN => {
                let steps: Vec<String> = args
                    .get("steps")
                    .and_then(Value::as_array)
                    .map(|s| {
                        s.iter()
                            .filter_map(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default();
                self.propose_plan(key, text("summary")?, steps)
            }
            tools::GET_TASK => {
                let id = args.get("id").and_then(Value::as_i64).ok_or("Give `id`, the task's number.")?;
                self.task_details(rtveli_model::TaskId(id))
            }
            tools::LIST_MEMORIES => Ok(self.list_memories(key)),
            tools::FORGET => {
                let id = args.get("id").and_then(Value::as_i64).ok_or("Give `id`, the note's number.")?;
                self.forget_by_agent(key, rtveli_model::MemoryId(id))
            }
            tools::REVIEW_BRANCH => {
                let approve = args.get("approve").and_then(Value::as_bool).ok_or("Give `approve`: true or false.")?;
                let note = args.get("note").and_then(Value::as_str).unwrap_or_default();
                self.review_by_agent(key, text("agent")?, approve, note)
            }
            tools::READ_BRANCH => {
                let whose = args.get("agent").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
                self.read_branch(key, whose)
            }
            tools::START_THREADS => {
                let pieces: Vec<(String, String)> = args
                    .get("threads")
                    .and_then(Value::as_array)
                    .ok_or("Give `threads`: a list of { title, brief }.")?
                    .iter()
                    .map(|piece| {
                        let field =
                            |name: &str| piece.get(name).and_then(Value::as_str).unwrap_or_default().to_string();
                        (field("title"), field("brief"))
                    })
                    .collect();
                self.start_threads_by_agent(key, pieces)
            }
            tools::LIST_THREADS => Ok(self.list_threads(key)),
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
        self.allow_handoffs(channel.id, depth, 1)?;

        let from = self.agent_ref(key.agent);
        // Handing changes over for review: the task says where they are.
        let (branch, note) = match review.then(|| self.review_note(key.agent)).flatten() {
            Some((branch, note)) => (Some(branch), note),
            None => (None, String::new()),
        };
        let task = format!("{task}{note}");
        let task = task.as_str();
        let conversation = self.conversations.get_mut(&key.at()).ok_or("This channel no longer exists.")?;
        let body = MessageBody::Handoff { to: target.clone(), task: task.to_string(), branch };
        let id = conversation.push(&self.store, Author::Agent(from.clone()), body).map_err(|e| e.to_string())?.id;
        // From inside a thread, the work stays in that thread.
        let target_key = SessionKey { agent: target.id, ..key };
        let busy = self.session_status(target_key).is_busy();
        self.queue.push_back(target_key, Work::Handoff { id, from: from.name, task: task.to_string(), depth });
        self.start_next(target_key);
        let when = if busy { "They are busy, so it waits until they finish." } else { "They are starting on it." };
        Ok(format!("Handed to {}. {when} They will reply in {here}; you don't need to wait for them.", target.name))
    }

    /// Whether `count` more pieces of work may be handed on in the channel, `depth` handoffs deep
    /// in their chain; if so, they're counted against its hourly limit. A thread an agent starts
    /// counts as a handoff.
    pub(super) fn allow_handoffs(
        &mut self,
        channel: rtveli_model::ChannelId,
        depth: u8,
        count: usize,
    ) -> Result<(), String> {
        if depth > MAX_HANDOFF_DEPTH {
            return Err(format!(
                "This work has been handed on {MAX_HANDOFF_DEPTH} times already, Rtveli's limit. Finish it yourself, \
                 or tell the user what is left."
            ));
        }
        let here = self.channel(channel).map(|c| format!("#{}", c.name())).unwrap_or_default();
        let team = self.team.as_mut().ok_or("Team tools are off.")?;
        let recent = team.handoffs.entry(channel).or_default();
        let now = Instant::now();
        while recent.front().is_some_and(|&t| now.duration_since(t) > HOUR) {
            recent.pop_front();
        }
        if recent.len() + count > MAX_HANDOFFS_PER_HOUR {
            return Err(format!(
                "{here} has had {MAX_HANDOFFS_PER_HOUR} handoffs in the last hour, Rtveli's limit. Finish the work \
                 yourself, or tell the user what is left."
            ));
        }
        recent.extend(std::iter::repeat_n(now, count));
        Ok(())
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
        if let Some(conversation) = self.conversations.get_mut(&key.at()) {
            conversation.push(&self.store, author, MessageBody::Notice { text }).map_err(|e| e.to_string())?;
        }
        Ok(if team { "Noted for the whole team.".into() } else { "Noted. Your next sessions start with it.".into() })
    }

    /// Post the agent's question as a card; the answer comes back to it as a new message.
    fn ask_person(&mut self, key: SessionKey, question: &str, options: Vec<String>) -> Result<String, String> {
        let author = Author::Agent(self.agent_ref(key.agent));
        let here = self.channel(key.channel).map(|c| c.name().to_string()).unwrap_or_default();
        let conversation = self.conversations.get_mut(&key.at()).ok_or("This channel no longer exists.")?;
        let body = MessageBody::Question { text: question.into(), options, answer: None };
        conversation.push(&self.store, author, body).map_err(|e| e.to_string())?;
        Ok(format!(
            "Asked in #{here}. The answer comes to you as a new message when someone gives it; until then, carry on \
             with what doesn't depend on it, or end your turn."
        ))
    }

    /// Someone answered an agent's question: it's marked on the card, and the agent hears it.
    pub(super) fn answer_question(
        &mut self,
        channel: rtveli_model::ChannelId,
        message: rtveli_model::MessageId,
        answer: &str,
    ) -> Result<(), crate::CoreError> {
        let answer = answer.trim();
        if answer.is_empty() {
            return Err(crate::CoreError::EmptyAnswer);
        }
        let by = match &self.actor {
            Author::Person(person) => person.name.clone(),
            _ => "The user".to_string(),
        };
        let from = match &self.actor {
            Author::Person(person) => Some(person.name.clone()),
            _ => None,
        };
        let at = self.holding(channel, message).ok_or(crate::CoreError::NoSuchQuestion)?;
        let conversation = self.conversations.get_mut(&at).ok_or(crate::CoreError::NoSuchQuestion)?;
        let (asker, question) = conversation
            .answer_question(message, rtveli_model::Answer { text: answer.into(), by: by.clone() })
            .ok_or(crate::CoreError::NoSuchQuestion)?;
        let text = format!("{by} answered your question (\"{question}\"): {answer}");
        let key = SessionKey { agent: asker, channel, thread: at.1 };
        self.queue.push_back(key, Work::Message { id: message, text, from, model: None, plan: false });
        self.start_next(key);
        Ok(())
    }

    /// What was said in the agent's channels that matches `query`, best first.
    fn search_by_agent(&mut self, key: SessionKey, query: &str) -> Result<String, String> {
        let hits = self.search(query).map_err(|e| e.to_string())?;
        let mine = |channel| self.channel(channel).is_some_and(|c| c.is_member(key.agent));
        let lines: Vec<String> = hits
            .into_iter()
            .filter(|hit| mine(hit.channel))
            .take(SEARCH_HITS)
            .map(|hit| {
                let place = self.channel(hit.channel).map(|c| c.name().to_string()).unwrap_or_default();
                let who = match &hit.author {
                    Author::Agent(agent) => agent.name.clone(),
                    Author::Person(person) => person.name.clone(),
                    Author::User => "User".into(),
                    Author::System => "Rtveli".into(),
                };
                let snippet = hit.snippet.replace([rtveli_model::SearchHit::MARK, rtveli_model::SearchHit::END], "");
                format!("- #{place}, {who}, {}: {}", self.local_time(hit.at), snippet.trim())
            })
            .collect();
        Ok(if lines.is_empty() {
            format!("Nothing in your channels matches \"{query}\".")
        } else {
            format!("In your channels, best first:\n{}", lines.join("\n"))
        })
    }

    /// The agent's notes and the team's, numbered, to forget one.
    fn list_memories(&self, key: SessionKey) -> String {
        let line = |m: &&rtveli_model::Memory| format!("- #{}: {}", m.id.0, m.text);
        let mine: Vec<String> = self.memories.iter().filter(|m| m.agent == Some(key.agent)).map(|m| line(&m)).collect();
        let team: Vec<String> = self.memories.iter().filter(|m| m.agent.is_none()).map(|m| line(&m)).collect();
        let part = |title: &str, lines: Vec<String>| {
            if lines.is_empty() { format!("{title}: none.") } else { format!("{title}:\n{}", lines.join("\n")) }
        };
        format!("{}\n{}", part("Your notes", mine), part("The team's notes", team))
    }

    /// Forget one of the agent's notes, or a team note; the channel says so.
    fn forget_by_agent(&mut self, key: SessionKey, id: rtveli_model::MemoryId) -> Result<String, String> {
        let memory = self
            .memories
            .iter()
            .find(|m| m.id == id && (m.agent == Some(key.agent) || m.agent.is_none()))
            .cloned()
            .ok_or("You have no note with that number. Use list_memories to see them.")?;
        self.forget(id).map_err(|e| e.to_string())?;
        let name = self.agent_name(key.agent);
        let text = format!("{name} forgot: {}", memory.text);
        let author = Author::Agent(self.agent_ref(key.agent));
        if let Some(conversation) = self.conversations.get_mut(&key.at()) {
            conversation.push(&self.store, author, MessageBody::Notice { text }).map_err(|e| e.to_string())?;
        }
        Ok("Forgotten.".into())
    }

    /// What an agent's branch (the asking agent's, unless another is named) changed since it
    /// forked, as unified diffs, cut short when long.
    fn read_branch(&self, key: SessionKey, whose: Option<&str>) -> Result<String, String> {
        let agent = match whose {
            Some(name) => {
                let wanted = name.trim_start_matches('@').to_lowercase();
                self.agents
                    .iter()
                    .find(|a| a.name().to_lowercase() == wanted)
                    .ok_or(format!("No agent is named {name}."))?
            }
            None => self.agent(key.agent).ok_or("You no longer exist.")?,
        };
        let branch = self.branch(agent.id).ok_or(format!(
            "{} doesn't work on a branch of its own, so there's nothing to read: its changes are in its folder.",
            agent.name()
        ))?;
        let head = format!("{}'s branch {} (forked from {}):", agent.name(), branch.name, branch.base_branch);
        let files = self.changes(agent.id).map_err(|e| e.to_string())?;
        if files.is_empty() {
            return Ok(format!("{head} nothing changed yet."));
        }
        let mut out = format!("{head} {} files changed.\n", files.len());
        for file in &files {
            let diff = file.diff.as_deref().unwrap_or_default();
            out.push_str(&format!("\n--- {}\n{diff}", file.path));
            if out.len() > BRANCH_CHARS {
                let cut = out.char_indices().nth(BRANCH_CHARS).map_or(out.len(), |(i, _)| i);
                out.truncate(cut);
                out.push_str("\n… cut short: ask for one file's changes by reading it, or review the rest yourself.");
                break;
            }
        }
        Ok(out)
    }

    /// An agent's verdict on another's branch; the channel it's in hears it.
    fn review_by_agent(&mut self, key: SessionKey, whose: &str, approve: bool, note: &str) -> Result<String, String> {
        let wanted = whose.trim_start_matches('@').to_lowercase();
        let agent = self
            .agents
            .iter()
            .find(|a| a.name().to_lowercase() == wanted)
            .map(|a| a.id)
            .ok_or(format!("No agent is named {whose}."))?;
        if agent == key.agent {
            return Err("You can't review your own branch: ask another agent, or a person.".into());
        }
        let by = self.agent_name(key.agent);
        self.review_branch(agent, approve, note, &by, Some(key.channel)).map_err(|e| e.to_string())?;
        Ok(if approve {
            format!("Approved {whose}'s branch as it is now.")
        } else {
            format!("Asked {whose} for changes; it's on them now.")
        })
    }

    fn post_message(&mut self, key: SessionKey, text: &str) -> Result<String, String> {
        let author = Author::Agent(self.agent_ref(key.agent));
        let name = self.channel(key.channel).map(|c| c.name().to_string()).unwrap_or_default();
        let conversation = self.conversations.get_mut(&key.at()).ok_or("This channel no longer exists.")?;
        conversation.push(&self.store, author, MessageBody::Agent { text: text.into() }).map_err(|e| e.to_string())?;
        Ok(format!("Posted in #{name}."))
    }

    fn read_channel(&self, key: SessionKey, limit: u64) -> String {
        let Some(reader) = self.agent(key.agent) else { return String::new() };
        let limit = usize::try_from(limit.clamp(1, 100)).unwrap_or(20);
        // In a thread, the thread's.
        let messages = self.conversations.get(&key.at()).map_or(&[][..], crate::conversation::Conversation::messages);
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
