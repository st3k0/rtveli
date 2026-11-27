//! Compacting agents' contexts: shortening a session's context before it fills, between turns.
//!
//! A provider with a compaction of its own runs it (Claude Code's `/compact`, Codex's
//! `thread/compact/start`); a chat API's model summarises its earlier messages; any other agent
//! writes notes on its work, and a fresh session starts from them and the last few messages. It
//! happens when a turn ends with the context past the agent's `compact_at`, or when someone asks
//! ([`Command::CompactAgent`](crate::Command::CompactAgent)): never mid-turn, and before the next
//! waiting work. A provider that compacts by itself is noticed and said, not compacted again.

use std::collections::{HashMap, HashSet};

use rtveli_agents::{SessionCommand, Summary, ToolCallUpdate};
use rtveli_model::{AgentId, Author, MessageBody, Timestamp, ToolCall, ToolStatus};
use rtveli_store::{SavedSession, StoreError};
use serde::{Deserialize, Serialize};

use super::Core;
use super::turns::{Live, SessionKey};
use crate::command::{CoreError, Outcome};
use crate::prompt::{NOTES_ASK, RECENT_MESSAGES, SUMMARY_ASK, SUMMARY_PREFACE};

/// How a context was compacted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompactHow {
    /// The provider's own compaction, which Rtveli asked for.
    Native,
    /// The provider compacted by itself, unasked.
    Provider,
    /// The agent wrote notes on its work, and a fresh session started from them.
    Notes,
    /// The chat model summarised the earlier messages.
    Summary,
}

/// A session's compaction, as clients show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compaction {
    pub at: Timestamp,
    pub how: CompactHow,
    /// The context in use before, in tokens, where known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<u64>,
    /// And after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u64>,
    /// Rtveli started it because the context passed the agent's `compact_at`, not a person.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic: bool,
}

impl Compaction {
    /// The chat's line for it: "Rusa compacted its context: 182k → 24k tokens."
    pub fn describe(&self, name: &str) -> String {
        let change = match (self.before, self.after) {
            (Some(before), Some(after)) => format!(": {} \u{2192} {} tokens", tokens(before), tokens(after)),
            (Some(before), None) => format!(" (its context was {} tokens)", tokens(before)),
            _ => String::new(),
        };
        match self.how {
            CompactHow::Native => format!("{name} compacted its context{change}."),
            CompactHow::Provider => format!("{name} compacted its context by itself{change}."),
            CompactHow::Notes => format!("{name} started afresh with notes{change}."),
            CompactHow::Summary => format!("{name} summarised its earlier messages{change}."),
        }
    }
}

/// A count of tokens as people read it: 950, 24k, 1.2M.
fn tokens(n: u64) -> String {
    if n >= 1_000_000 {
        let tenths = (n + 50_000) / 100_000;
        if tenths.is_multiple_of(10) {
            format!("{}M", tenths / 10)
        } else {
            format!("{}.{}M", tenths / 10, tenths % 10)
        }
    } else if n >= 1_000 {
        format!("{}k", (n + 500) / 1_000)
    } else {
        n.to_string()
    }
}

/// What the core keeps about compacting, in memory.
#[derive(Default)]
pub(super) struct Compactions {
    /// Sessions to compact before their next work; `true` when Rtveli decided to.
    wanted: HashMap<SessionKey, bool>,
    /// Each session's last compaction since the core started.
    last: HashMap<SessionKey, Compaction>,
    /// Agents whose provider said nothing of its context window by the end of their last turn.
    no_window: HashSet<AgentId>,
    /// The context in use after each session's last compaction (or failed automatic one), or
    /// `None` until the provider next says: Rtveli compacts by itself again only once it has
    /// grown by [`REGROWTH_PERCENT`] of the window past it.
    floor: HashMap<SessionKey, Option<u64>>,
}

/// How much of the window a context must grow by, past its size after the last compaction, before
/// Rtveli compacts it by itself again: one that stays full anyway isn't compacted after every turn.
pub(super) const REGROWTH_PERCENT: u64 = 10;

impl Compactions {
    pub fn drop_wish(&mut self, key: SessionKey) {
        self.wanted.remove(&key);
    }

    pub fn drop_wishes_where(&mut self, which: &impl Fn(&SessionKey) -> bool) {
        self.wanted.retain(|k, _| !which(k));
    }

    pub fn done(&mut self, key: SessionKey, compaction: Compaction) {
        self.last.insert(key, compaction);
    }

    pub fn wanted(&self) -> impl Iterator<Item = &SessionKey> {
        self.wanted.keys()
    }

    /// The provider said how much context the session uses: the size to grow from, if it was
    /// waited for.
    pub fn usage_said(&mut self, key: SessionKey, used: u64) {
        if let Some(floor @ None) = self.floor.get_mut(&key) {
            *floor = Some(used);
        }
    }
}

/// A compaction running in a session, in place of a turn.
#[derive(Clone, Debug)]
pub(crate) struct Running {
    pub how: CompactHow,
    pub automatic: bool,
    pub before: Option<u64>,
    pub after: Option<u64>,
    /// The provider said it finished.
    pub done: bool,
    /// Why it couldn't, as the provider said.
    pub failed: Option<String>,
    /// What the agent wrote meanwhile: its notes, when it writes them.
    pub text: String,
    /// The step that shows the notes in the chat.
    pub step: Option<String>,
    /// The provider found nothing to compact yet.
    pub nothing: bool,
    /// How the turn before it ended, for a thread whose run settles once it's done.
    pub after_turn: Option<String>,
}

/// How it ended.
enum Ended {
    Done,
    Stopped,
    Failed(String),
    /// Nothing to compact yet: not a failure.
    Nothing,
}

impl Core {
    /// `Command::CompactAgent`: compact the agent's context in the chat or thread once its turn
    /// is over, before anything waiting.
    pub(super) fn compact_now(&mut self, key: SessionKey) -> Result<Outcome, CoreError> {
        let name = self.agent(key.agent).ok_or(StoreError::NoSuchAgent(key.agent))?.name().to_string();
        self.channel(key.channel).ok_or(StoreError::NoSuchChannel(key.channel))?;
        if let Some(thread) = key.thread {
            self.thread(thread).filter(|t| t.channel == key.channel).ok_or(CoreError::NoSuchThread)?;
        }
        if self.compactions.wanted.contains_key(&key) || self.is_compacting(key) {
            return Err(CoreError::AlreadyCompacting { name });
        }
        if !self.live.get(&key).is_some_and(Live::has_context) {
            return Err(CoreError::NothingToCompact { name });
        }
        self.compactions.wanted.insert(key, false);
        self.start_next(key);
        self.flush();
        Ok(Outcome::Done)
    }

    /// A turn ended as turns do: past the agent's `compact_at`, its context is compacted before
    /// anything else. Not when its provider just did by itself, and not without a window to
    /// measure against (the agent's state says so).
    pub(super) fn consider_compacting(&mut self, key: SessionKey) {
        let Some(at) = self.agent(key.agent).and_then(|a| a.spec.compact_at) else {
            self.compactions.no_window.remove(&key.agent);
            return;
        };
        let Some(live) = self.live.get(&key) else { return };
        // Done by the provider just now.
        if live.provider_compacted {
            return;
        }
        match live.usage {
            Some(usage) if usage.size > 0 => {
                self.compactions.no_window.remove(&key.agent);
                let full = usage.used.saturating_mul(100) >= u64::from(at).saturating_mul(usage.size);
                // Compacted (or tried) already, it waits to grow again: or it'd go after every turn.
                let regrown = match self.compactions.floor.get(&key) {
                    Some(Some(floor)) => usage.used >= floor.saturating_add(usage.size * REGROWTH_PERCENT / 100),
                    Some(None) => false,
                    None => true,
                };
                if full && regrown {
                    tracing::info!(agent = %key.agent, channel = %key.channel, thread = ?key.thread, used = usage.used, size = usage.size, "context past compact_at");
                    // Someone's wish to compact stays theirs.
                    self.compactions.wanted.entry(key).or_insert(true);
                }
            }
            _ => {
                self.compactions.no_window.insert(key.agent);
            }
        }
    }

    /// Start the compaction the session waits for. `Ok(true)` when it started, or waits its
    /// turn (paused, held by a budget, no place for the thread), and so does the work behind it;
    /// `Ok(false)` when none waits, or there's nothing to compact and the wish goes.
    pub(super) fn try_compacting(&mut self, key: SessionKey) -> Result<bool, CoreError> {
        let Some(&automatic) = self.compactions.wanted.get(&key) else { return Ok(false) };
        if self.paused.contains(&key.agent) || !self.thread_may_start(key) {
            return Ok(true);
        }
        if !self.live.get(&key).is_some_and(Live::has_context) {
            self.compactions.wanted.remove(&key);
            return Ok(false);
        }
        // A budget holds it as it holds a turn, but a compaction never uses up a Continue once:
        // that's for the work waiting, which goes first.
        if let Some(reason) = self.budget_reached(key.agent) {
            if self.continue_once.contains(&key.agent) && self.queue.has_waiting(&key) {
                return Ok(false);
            }
            self.hold_for_budget(key, reason);
            return Ok(true);
        }
        self.compactions.wanted.remove(&key);
        let agent = self.agent(key.agent).cloned().ok_or(StoreError::NoSuchAgent(key.agent))?;
        let chat_api = !self.provider_of(&agent).has_tools();
        let by = self.agent_ref(key.agent);
        // A chat model's summary follows what the session stands on: its instructions and where
        // it is, without the history its first prompt restored.
        let opening = if chat_api { self.standing_prompt(key)? } else { String::new() };
        let live = self.live.get_mut(&key).ok_or(StoreError::NoSuchAgent(key.agent))?;
        let after_turn = live.turn_ended_with.clone();
        let how = match (live.native_compact, chat_api) {
            (true, _) => CompactHow::Native,
            (false, true) => CompactHow::Summary,
            (false, false) => CompactHow::Notes,
        };
        let command = match how {
            CompactHow::Notes => SessionCommand::Prompt(NOTES_ASK.into()),
            _ => SessionCommand::Compact(Summary {
                ask: SUMMARY_ASK.into(),
                preface: SUMMARY_PREFACE.into(),
                keep: RECENT_MESSAGES,
                opening,
            }),
        };
        if !live.send(command) {
            return Err(CoreError::Io(format!("{} has stopped.", by.name)));
        }
        let step = (how == CompactHow::Notes).then(|| format!("rtveli-notes-{}", Timestamp::now().0));
        live.working = true;
        live.last_stop = None;
        live.task = Some("Compacting its context".into());
        live.run = None;
        live.origin = None;
        live.depth = 0;
        live.compaction = Some(Running {
            how,
            automatic,
            before: live.usage.map(|u| u.used),
            after: None,
            done: false,
            failed: None,
            text: String::new(),
            step: step.clone(),
            nothing: false,
            after_turn,
        });
        // The notes show as a step of the agent's, not as what it said.
        if let Some(step) = step
            && let Some(conversation) = self.conversations.get_mut(&key.at())
        {
            let call = ToolCall {
                call_id: step,
                title: "Write notes on the work so far".into(),
                kind: "think".into(),
                status: ToolStatus::InProgress,
                ..ToolCall::default()
            };
            conversation.tool_call(&self.store, &by, call)?;
        }
        tracing::info!(agent = %key.agent, channel = %key.channel, thread = ?key.thread, ?how, automatic, "compacting");
        Ok(true)
    }

    /// The compaction's turn ended: say how it went (a failure leaves the session as it was),
    /// record what it spent, and start what waits.
    pub(super) fn compaction_ended(&mut self, key: SessionKey, next: bool) {
        self.crashes.remove(&key);
        let name = self.agent_ref(key.agent).name;
        let kind = self.agent(key.agent).map(|a| self.provider_of(a).kind());
        let Some(live) = self.live.get_mut(&key) else { return };
        let Some(running) = live.compaction.take() else { return };
        let stop = live.last_stop.take().unwrap_or_default();
        let limit = live.limit.take();
        live.task = None;
        let used = live.usage.map(|u| u.used);
        let notes = running.text.trim().to_string();
        // A provider's own compaction that didn't say it finished, and left the context no
        // smaller, didn't work: that session writes notes next time instead.
        let shortened = match (running.before, used) {
            (Some(before), Some(now)) => now < before,
            _ => true,
        };
        let ended = match (stop.as_str(), &running.failed) {
            ("cancelled", _) => Ended::Stopped,
            _ if limit.is_some() => Ended::Failed("its plan hit its limit".into()),
            (_, Some(why)) => Ended::Failed(why.clone()),
            _ if running.nothing => Ended::Nothing,
            ("error", None) => Ended::Failed("its turn ended with an error".into()),
            _ if running.how == CompactHow::Notes && notes.is_empty() => Ended::Failed("it wrote no notes".into()),
            _ if running.how == CompactHow::Native && !running.done && !shortened => {
                live.native_compact = false;
                Ended::Failed("it didn't shorten it".into())
            }
            _ => Ended::Done,
        };
        // Tried by itself and failed: not again until the context has grown more.
        if running.automatic && matches!(ended, Ended::Failed(_)) {
            self.compactions.floor.insert(key, used);
        }
        if let Some(step) = &running.step
            && let Some(conversation) = self.conversations.get_mut(&key.at())
        {
            let done = matches!(ended, Ended::Done);
            let update = ToolCallUpdate {
                call_id: step.clone(),
                status: Some(if done { ToolStatus::Completed } else { ToolStatus::Failed }),
                output: Some(notes.clone()).filter(|n| done && !n.is_empty()),
                ..ToolCallUpdate::default()
            };
            conversation.tool_update(key.agent, &update);
        }
        let (body, compaction) = match ended {
            // Too early to compact: said only to someone who asked.
            Ended::Nothing if running.automatic => (None, None),
            Ended::Nothing => {
                let text = format!("{name} had nothing to compact yet.");
                (Some(MessageBody::Notice { text }), None)
            }
            Ended::Stopped => {
                let text = format!("{name} stopped compacting its context, so its session is as it was.");
                (Some(MessageBody::Notice { text }), None)
            }
            Ended::Failed(why) => {
                let why = why.trim().trim_end_matches('.');
                let text = format!("{name} couldn't compact its context: {why}. Its session is as it was.");
                (Some(MessageBody::Error { text }), None)
            }
            Ended::Done => {
                let compaction = Compaction {
                    at: Timestamp::now(),
                    how: running.how,
                    before: running.before,
                    after: running.after.filter(|_| running.how != CompactHow::Notes),
                    automatic: running.automatic,
                };
                (Some(MessageBody::Notice { text: compaction.describe(&name) }), Some(compaction))
            }
        };
        self.say_about_compaction(key, body);
        self.record_compaction_spend(key);
        if let Some(compaction) = compaction {
            // The size it grows from: its own, after, where the provider said; else its next word.
            let floor = if compaction.how == CompactHow::Notes { None } else { compaction.after };
            self.compactions.floor.insert(key, floor);
            if compaction.how == CompactHow::Notes {
                self.start_afresh(key, kind.map(|k| k.id().to_string()).unwrap_or_default(), notes);
            }
            tracing::info!(agent = %key.agent, channel = %key.channel, thread = ?key.thread, how = ?compaction.how, before = ?compaction.before, after = ?compaction.after, "compacted");
            self.compactions.done(key, compaction);
        }
        if let Some(limit) = limit {
            self.fall_back_between_turns(key, &limit);
        } else if next {
            self.start_blocked_by(key);
            self.start_next(key);
        }
        self.compaction_settles(key, running.after_turn.as_deref());
    }

    /// The program stopped mid-compaction: it says so, what it spent counts, and a thread's run
    /// settles. Work waiting goes on once the program is started again.
    pub(super) fn compaction_cut_short(&mut self, key: SessionKey) {
        let name = self.agent_ref(key.agent).name;
        let Some(live) = self.live.get_mut(&key) else { return };
        let Some(running) = live.compaction.take() else { return };
        live.task = None;
        if let Some(step) = &running.step
            && let Some(conversation) = self.conversations.get_mut(&key.at())
        {
            let update =
                ToolCallUpdate { call_id: step.clone(), status: Some(ToolStatus::Failed), ..ToolCallUpdate::default() };
            conversation.tool_update(key.agent, &update);
        }
        let text = format!("{name} stopped while compacting its context, so it wasn't compacted.");
        self.say_about_compaction(key, Some(MessageBody::Error { text }));
        self.record_compaction_spend(key);
        self.compaction_settles(key, running.after_turn.as_deref());
    }

    /// Rtveli's line about the agent, as its other notices are, so a chat's preview doesn't name
    /// the agent twice.
    fn say_about_compaction(&mut self, key: SessionKey, body: Option<MessageBody>) {
        let Some(body) = body else { return };
        if let Some(Err(e)) = self.conversations.get_mut(&key.at()).map(|c| c.push(&self.store, Author::System, body)) {
            tracing::error!("could not store how a compaction went: {e}");
        }
    }

    /// A thread's run is over once its compaction is, however it was started: as the turn before
    /// it ended, if one did.
    fn compaction_settles(&mut self, key: SessionKey, after_turn: Option<&str>) {
        if let Some(thread) = key.thread {
            self.thread_turn_ended(thread, Some(after_turn.unwrap_or("end_turn")));
            self.start_waiting_threads(key.agent);
        }
    }

    /// Keep the notes for the agent's next session there, which starts afresh from them: its
    /// session ends, and isn't picked up again.
    fn start_afresh(&mut self, key: SessionKey, provider: String, notes: String) {
        let saved = SavedSession { provider, session_id: String::new(), seen: None, notes: Some(notes), account: None };
        let kept = match key.thread {
            Some(thread) => self.store.save_thread_session(key.agent, thread, &saved),
            None => self.store.save_session(key.agent, key.channel, &saved),
        };
        if let Err(e) = kept {
            tracing::error!("could not keep an agent's notes: {e}");
        }
        self.end_sessions_where(|k| *k == key);
    }

    /// What a compaction spent goes to the ledger like a turn's. No message shows it: the line
    /// saying how it went is Rtveli's, not the agent's.
    fn record_compaction_spend(&mut self, key: SessionKey) {
        let Some(live) = self.live.get_mut(&key) else { return };
        let tokens = std::mem::take(&mut live.tokens);
        let picked = live.model.clone();
        if tokens.is_empty() {
            return;
        }
        let Some(record) = self.priced(key.agent, key.channel, tokens, picked) else { return };
        if let Err(e) = self.store.record_usage(&record) {
            tracing::error!("could not record a compaction's spending: {e}");
        }
    }

    /// Whether the session is compacting its context now, asked to or by itself.
    pub(super) fn is_compacting(&self, key: SessionKey) -> bool {
        self.live.get(&key).is_some_and(|l| l.compaction.is_some() || l.provider_compacting)
    }

    /// Whether the agent is compacting its context in the channel's main chat now.
    pub fn compacting(&self, agent: AgentId, channel: rtveli_model::ChannelId) -> bool {
        self.is_compacting(SessionKey::main(agent, channel))
    }

    /// The agent's last compaction in the channel's main chat since Rtveli started.
    pub fn compacted(&self, agent: AgentId, channel: rtveli_model::ChannelId) -> Option<&Compaction> {
        self.compactions.last.get(&SessionKey::main(agent, channel))
    }

    /// Whether the agent is compacting its context in a thread now.
    pub fn thread_compacting(&self, agent: AgentId, thread: rtveli_model::ThreadId) -> bool {
        self.thread(thread)
            .is_some_and(|t| self.is_compacting(SessionKey { agent, channel: t.channel, thread: Some(thread) }))
    }

    /// The agent's last compaction in a thread since Rtveli started.
    pub fn thread_compacted(&self, agent: AgentId, thread: rtveli_model::ThreadId) -> Option<&Compaction> {
        let channel = self.thread(thread)?.channel;
        self.compactions.last.get(&SessionKey { agent, channel, thread: Some(thread) })
    }

    /// Why Rtveli won't compact the agent's context by itself although its `compact_at` asks:
    /// its provider says nothing of how big its context window is.
    pub fn compact_off(&self, agent: AgentId) -> Option<String> {
        let a = self.agent(agent).filter(|a| a.spec.compact_at.is_some())?;
        self.compactions.no_window.contains(&agent).then(|| {
            format!(
                "{}'s provider doesn't say how big its context window is, so Rtveli won't compact it by itself. \
                 Compact it by hand when it gets long.",
                a.name()
            )
        })
    }

    /// The sessions of the agent waiting to compact: they go when it's resumed or let through.
    pub(super) fn compactions_waiting(&self, agent: AgentId) -> Vec<SessionKey> {
        self.compactions.wanted().filter(|k| k.agent == agent).copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chat_says_how_a_context_was_compacted() {
        let compaction = |how, before, after| Compaction { at: Timestamp(0), how, before, after, automatic: true };
        let native = compaction(CompactHow::Native, Some(182_000), Some(24_000));
        assert_eq!(native.describe("Rusa"), "Rusa compacted its context: 182k \u{2192} 24k tokens.");
        let notes = compaction(CompactHow::Notes, Some(182_400), None);
        assert_eq!(notes.describe("Rusa"), "Rusa started afresh with notes (its context was 182k tokens).");
        let summary = compaction(CompactHow::Summary, Some(1_240_000), Some(950));
        assert_eq!(summary.describe("Rusa"), "Rusa summarised its earlier messages: 1.2M \u{2192} 950 tokens.");
        let unasked = compaction(CompactHow::Provider, None, None);
        assert_eq!(unasked.describe("Rusa"), "Rusa compacted its context by itself.");
        assert_eq!(tokens(2_000_000), "2M");
    }
}
