//! Ask several, pick one: the same request to two or three agents at once, each on its own, with
//! a card that shows how each went side by side. Keeping one takes the others' branches back to
//! where they started.

use rtveli_model::{AgentId, AttachmentId, Attempt, AttemptStatus, Author, Changes, ChannelId, MessageBody, MessageId};
use rtveli_store::StoreError;

use super::Core;
use super::turns::{SessionKey, Work};
use crate::command::{CoreError, Outcome};
use crate::git::{self, Repo};

/// How many agents one request may go to at once.
const MOST_ATTEMPTS: usize = 3;

impl Core {
    pub(super) fn send_attempts(
        &mut self,
        channel_id: ChannelId,
        text: &str,
        attachments: &[AttachmentId],
        agents: &[AgentId],
    ) -> Result<Outcome, CoreError> {
        let text = text.trim();
        if text.is_empty() && attachments.is_empty() {
            return Err(CoreError::EmptyMessage);
        }
        let mut chosen: Vec<AgentId> = Vec::new();
        for &agent in agents {
            if !chosen.contains(&agent) {
                chosen.push(agent);
            }
        }
        if !(2..=MOST_ATTEMPTS).contains(&chosen.len()) {
            return Err(CoreError::AttemptsNeedTwo);
        }
        let channel = self.channel(channel_id).cloned().ok_or(StoreError::NoSuchChannel(channel_id))?;
        self.may_ask(&chosen)?;
        for &agent in &chosen {
            let name = self.agent_name(agent);
            if !channel.is_member(agent) {
                return Err(CoreError::NotInChannel { agent: name, channel: channel.name().to_string() });
            }
            // Each attempt is told apart by its branch: an agent with other work going would mix it in.
            if self.agent_status(agent).is_busy() || self.queue.keys().any(|k| k.agent == agent) {
                return Err(CoreError::AttemptBusy { name });
            }
        }
        // Agents without a branch of their own work in their folder: two in one would collide.
        let in_folders: Vec<(AgentId, std::path::PathBuf)> = chosen
            .iter()
            .filter_map(|&a| self.agent(a))
            .filter(|a| !(a.spec.isolated && Repo::of(&a.spec.folder).is_some()))
            .map(|a| (a.id, a.spec.folder.clone()))
            .collect();
        for (i, (a, folder)) in in_folders.iter().enumerate() {
            if let Some((b, _)) = in_folders[i + 1..].iter().find(|(_, other)| same_place(folder, other)) {
                return Err(CoreError::SharedFolder { a: self.agent_name(*a), b: self.agent_name(*b) });
            }
        }

        let attachments = self.attachments_of(attachments)?;
        let author = self.actor.clone();
        let from = match &author {
            Author::Person(person) => Some(person.name.clone()),
            _ => None,
        };
        let names: Vec<String> = chosen.iter().map(|&a| self.agent_name(a)).collect();
        let texts: Vec<(AgentId, String)> = chosen
            .iter()
            .map(|&a| {
                let others: Vec<&str> =
                    chosen.iter().zip(&names).filter(|(o, _)| **o != a).map(|(_, n)| n.as_str()).collect();
                let note = format!(
                    "{} {} trying this too, each on their own. Do it fully yourself; the people here will compare \
                     and keep one.",
                    others.join(" and "),
                    if others.len() == 1 { "is" } else { "are" }
                );
                (a, format!("{}\n\n{note}", self.work_text(a, text, None, &attachments)))
            })
            .collect();
        let attempts: Vec<Attempt> = chosen
            .iter()
            .map(|&a| Attempt {
                agent: self.agent_ref(a),
                status: AttemptStatus::Running,
                answer: None,
                changes: None,
                spent: None,
                start: None,
            })
            .collect();
        let conversation =
            self.conversations.get_mut(&(channel_id, None)).ok_or(StoreError::NoSuchChannel(channel_id))?;
        let body = MessageBody::User {
            text: text.to_string(),
            attachments,
            reply_to: None,
            edited: None,
            steered: Vec::new(),
        };
        let id = conversation.push(&self.store, author, body)?.id;
        let card = MessageBody::Attempts { text: text.to_string(), attempts, kept: None, by: None };
        let card = conversation.push(&self.store, Author::System, card)?.id;
        for (agent, text) in texts {
            let key = SessionKey::main(agent, channel_id);
            self.queue.push_back(key, Work::Attempt { id, card, text, from: from.clone() });
            self.start_next(key);
        }
        Ok(Outcome::Sent { to: chosen })
    }

    /// An attempt's turn started: note where its branch was, to go back to.
    pub(super) fn attempt_started(&mut self, key: SessionKey, card: MessageId) {
        let start = self.branches.get(&key.agent).and_then(|(b, _)| git::head_of(&b.worktree).ok());
        self.edit_attempt(key, card, |attempt| attempt.start = start);
    }

    /// An attempt's turn ended: what it answered, changed and spent goes on the card.
    pub(super) fn attempt_ended(&mut self, key: SessionKey, card: MessageId, seen: Option<MessageId>, ok: bool) {
        let mine: Vec<&rtveli_model::Message> = self
            .conversations
            .get(&key.at())
            .map(|c| {
                c.messages()
                    .iter()
                    .filter(|m| seen.is_none_or(|s| m.id > s) && m.author.agent() == Some(key.agent))
                    .collect()
            })
            .unwrap_or_default();
        let answer: Vec<String> = mine
            .iter()
            .filter_map(
                |m| if let MessageBody::Agent { text } = &m.body { Some(text.trim().to_string()) } else { None },
            )
            .filter(|t| !t.is_empty())
            .collect();
        let spent = mine.iter().rev().find_map(|m| m.spent);
        let tree = self.branches.get(&key.agent).map(|(b, _)| b.worktree.clone());
        let start = self.attempt_of(key.channel, card, key.agent).and_then(|a| a.start);
        let changes = match (tree, start) {
            (Some(tree), Some(start)) => git::changes_since(&tree, &start).ok().map(|s| Changes {
                files: s.files,
                insertions: s.insertions,
                deletions: s.deletions,
            }),
            _ => None,
        };
        self.edit_attempt(key, card, |attempt| {
            attempt.status = if ok { AttemptStatus::Done } else { AttemptStatus::Failed };
            attempt.answer = (!answer.is_empty()).then(|| answer.join("\n\n"));
            attempt.spent = spent;
            attempt.changes = changes;
        });
    }

    pub(super) fn keep_attempt(
        &mut self,
        channel: ChannelId,
        card: MessageId,
        agent: AgentId,
        merge: bool,
    ) -> Result<(), CoreError> {
        let attempts =
            match self.conversations.get(&(channel, None)).and_then(|c| c.messages().iter().find(|m| m.id == card)) {
                Some(rtveli_model::Message { body: MessageBody::Attempts { attempts, kept: None, .. }, .. }) => {
                    attempts.clone()
                }
                _ => return Err(CoreError::NoSuchAttempts),
            };
        if !attempts.iter().any(|a| a.agent.id == agent) {
            return Err(CoreError::NoSuchAttempts);
        }
        if attempts.iter().any(|a| a.status == AttemptStatus::Running) {
            return Err(CoreError::AttemptsRunning);
        }
        let kept = self.agent_name(agent);
        let by = match &self.actor {
            Author::Person(person) => person.name.clone(),
            _ => "The user".to_string(),
        };
        // The others go back to where they started, where they have a branch to go back on.
        for other in attempts.iter().filter(|a| a.agent.id != agent) {
            let name = other.agent.name.clone();
            let tree = self.branches.get(&other.agent.id).map(|(b, _)| b.worktree.clone());
            let note = match (tree, &other.start) {
                (Some(tree), Some(start)) => match git::reset_to(&tree, start) {
                    Ok(()) => {
                        self.refresh_branch(other.agent.id);
                        format!("{name}'s attempt wasn't kept: its branch went back to where it started.")
                    }
                    Err(e) => format!("{name}'s attempt wasn't kept, but its branch couldn't go back: {e}"),
                },
                _ => format!("{name}'s attempt wasn't kept. It has no branch of its own, so what it changed stays."),
            };
            self.note(channel, note);
            if let Some(live) = self.live.get_mut(&SessionKey::main(other.agent.id, channel)) {
                live.edits
                    .push(format!("{by} kept {kept}'s attempt, not yours, so what you changed for it was taken back."));
            }
        }
        if let Some(conversation) = self.conversations.get_mut(&(channel, None)) {
            conversation.edit(card, |body| {
                if let MessageBody::Attempts { kept, by: who, .. } = body {
                    *kept = Some(agent);
                    *who = Some(by.clone());
                }
            });
        }
        self.log(
            rtveli_model::ActivityKind::Merge,
            format!("Kept {kept}'s attempt ({})", self.place_label(SessionKey::main(agent, channel))),
        );
        self.note(channel, format!("{by} kept {kept}'s attempt."));
        if merge {
            self.merge_branch(agent)?;
        }
        Ok(())
    }

    fn attempt_of(&self, channel: ChannelId, card: MessageId, agent: AgentId) -> Option<Attempt> {
        let message = self.conversations.get(&(channel, None))?.messages().iter().find(|m| m.id == card)?;
        let MessageBody::Attempts { attempts, .. } = &message.body else { return None };
        attempts.iter().find(|a| a.agent.id == agent).cloned()
    }

    fn edit_attempt(&mut self, key: SessionKey, card: MessageId, change: impl FnOnce(&mut Attempt)) {
        if let Some(conversation) = self.conversations.get_mut(&key.at()) {
            conversation.edit(card, |body| {
                if let MessageBody::Attempts { attempts, .. } = body
                    && let Some(attempt) = attempts.iter_mut().find(|a| a.agent.id == key.agent)
                {
                    change(attempt);
                }
            });
        }
    }
}

fn same_place(a: &std::path::Path, b: &std::path::Path) -> bool {
    a == b || (a.canonicalize().ok().is_some() && a.canonicalize().ok() == b.canonicalize().ok())
}
