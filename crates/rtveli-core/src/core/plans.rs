//! Plan first, then act: an agent asked to plan proposes its steps on a card and waits. Someone
//! approves it (the agent carries it out, and the card's steps move as it does), asks for changes
//! (it plans again), or discards it. While a card waits, nothing else starts for that agent there.

use rtveli_model::{Author, ChannelId, Message, MessageBody, MessageId, PlanState, PlanStep, StepStatus, ToolCall};

use super::Core;
use super::turns::{SessionKey, Work};
use crate::command::{CoreError, PlanAnswer};

/// How long a plan's one-line summary may get.
const SUMMARY_CHARS: usize = 160;

impl Core {
    /// A plan from the agent waits for an answer in the channel: nothing else starts for it there.
    pub(super) fn plan_waiting(&self, key: SessionKey) -> bool {
        self.conversations.get(&key.at()).is_some_and(|c| c.messages().iter().any(|m| proposed_by(m, key)))
    }

    /// The plans waiting for an answer, everywhere, threads too: (channel, agent, card, summary).
    pub fn plans_waiting(&self) -> Vec<(ChannelId, rtveli_model::AgentId, MessageId, String)> {
        let mut out = Vec::new();
        for ((channel, _), conversation) in &self.conversations {
            for m in conversation.messages() {
                if let (MessageBody::Plan { text, state: PlanState::Proposed, .. }, Some(agent)) =
                    (&m.body, m.author.agent())
                {
                    out.push((*channel, agent, m.id, text.clone()));
                }
            }
        }
        out.sort_by_key(|(_, _, id, _)| *id);
        out
    }

    /// `propose_plan`: post the plan as a card for the people here to answer.
    pub(super) fn propose_plan(
        &mut self,
        key: SessionKey,
        summary: &str,
        steps: Vec<String>,
    ) -> Result<String, String> {
        if !self.live.get(&key).is_some_and(|l| l.planning) {
            return Err(
                "Propose a plan only when you're asked to plan first. Otherwise, do what you were asked.".into()
            );
        }
        if self.plan_waiting(key) {
            return Ok("Your plan is already up for approval. End your turn now.".into());
        }
        let steps: Vec<PlanStep> = steps.into_iter().map(PlanStep::new).collect();
        self.post_plan(key, summary, steps).map_err(|e| e.to_string())?;
        if let Some(live) = self.live.get_mut(&key) {
            live.proposed = true;
        }
        Ok("Your plan is up for approval. End your turn now: you'll carry it out once it's approved, or hear what \
            to change."
            .into())
    }

    fn post_plan(&mut self, key: SessionKey, summary: &str, steps: Vec<PlanStep>) -> Result<(), CoreError> {
        let author = Author::Agent(self.agent_ref(key.agent));
        let conversation = self.conversations.get_mut(&key.at()).ok_or(CoreError::NoSuchPlan)?;
        let text = cut(summary.trim(), SUMMARY_CHARS);
        conversation.push(
            &self.store,
            author,
            MessageBody::Plan { text, steps, state: PlanState::Proposed, by: None },
        )?;
        Ok(())
    }

    /// A turn that planned ended. Without `propose_plan` (an agent without the team tools, or one
    /// that only wrote its plan), what it said this turn becomes the card. One stopped for
    /// changing things leaves no card.
    pub(super) fn planning_ended(&mut self, key: SessionKey, proposed: bool, tripped: bool, seen: Option<MessageId>) {
        if proposed || tripped || self.plan_waiting(key) {
            return;
        }
        let said: Vec<String> = self
            .conversations
            .get(&key.at())
            .map(|c| {
                c.messages()
                    .iter()
                    .filter(|m| seen.is_none_or(|s| m.id > s) && m.author.agent() == Some(key.agent))
                    .filter_map(|m| if let MessageBody::Agent { text } = &m.body { Some(text.clone()) } else { None })
                    .collect()
            })
            .unwrap_or_default();
        let said = said.join("\n");
        if said.trim().is_empty() {
            return;
        }
        let (summary, steps) = read_plan(&said);
        if let Err(e) = self.post_plan(key, &summary, steps) {
            tracing::error!("could not post a plan: {e}");
        }
    }

    /// A turn that planned changed files anyway: on a branch of its own, they go. Without one,
    /// nothing can take them back, and the chat says so.
    pub(super) fn undo_planning(&mut self, key: SessionKey) {
        let name = self.agent_ref(key.agent).name;
        let text = match self.tree_of(key) {
            Some(tree) => match crate::git::reset_to(&tree, "HEAD") {
                Ok(()) => format!("What {name} changed while planning is undone: its branch is as it was."),
                Err(e) => {
                    tracing::warn!(agent = %key.agent, "could not undo a planning turn's changes: {e}");
                    format!("Rtveli couldn't undo what {name} changed while planning: {e}")
                }
            },
            None => format!("{name} has no branch of its own, so what it changed while planning stays. Check it."),
        };
        self.note_at(key.at(), text);
    }

    /// The turn that carried out the plan on `card` ended: done, or stopped.
    pub(super) fn plan_carried_out(&mut self, at: super::turns::At, card: MessageId, ok: bool) {
        if let Some(conversation) = self.conversations.get_mut(&at) {
            conversation.edit(card, |body| {
                if let MessageBody::Plan { state, steps, .. } = body {
                    *state = if ok { PlanState::Done } else { PlanState::Stopped };
                    if ok {
                        for step in steps.iter_mut() {
                            step.status = StepStatus::Done;
                        }
                    }
                }
            });
        }
    }

    pub(super) fn answer_plan(
        &mut self,
        channel: ChannelId,
        message: MessageId,
        answer: PlanAnswer,
    ) -> Result<(), CoreError> {
        let at = self.holding(channel, message).ok_or(CoreError::NoSuchPlan)?;
        let card = self
            .conversations
            .get(&at)
            .and_then(|c| c.messages().iter().find(|m| m.id == message))
            .filter(|m| matches!(m.body, MessageBody::Plan { state: PlanState::Proposed, .. }))
            .cloned()
            .ok_or(CoreError::NoSuchPlan)?;
        let agent = card.author.agent().ok_or(CoreError::NoSuchPlan)?;
        let MessageBody::Plan { steps, .. } = &card.body else { return Err(CoreError::NoSuchPlan) };
        let by = match &self.actor {
            Author::Person(person) => person.name.clone(),
            _ => "The user".to_string(),
        };
        let key = SessionKey { agent, channel, thread: at.1 };
        let (state, work) = match &answer {
            PlanAnswer::Approve => {
                let list: Vec<String> =
                    steps.iter().enumerate().map(|(i, s)| format!("{}. {}", i + 1, s.text)).collect();
                let text = format!("{by} approved your plan. Carry it out now:\n{}", list.join("\n"));
                (PlanState::Approved, Some(Work::Plan { card: message, text, plan: false }))
            }
            PlanAnswer::Edit { note } => {
                let note = note.trim();
                if note.is_empty() {
                    return Err(CoreError::ChangesWithoutNote);
                }
                let text = format!("{by} wants changes to your plan: {note}");
                (PlanState::Revised, Some(Work::Plan { card: message, text, plan: true }))
            }
            PlanAnswer::Discard => (PlanState::Discarded, None),
        };
        if let Some(conversation) = self.conversations.get_mut(&at) {
            conversation.edit(message, |body| {
                if let MessageBody::Plan { state: shown, by: who, .. } = body {
                    *shown = state;
                    *who = Some(by.clone());
                }
            });
        }
        let word = match answer {
            PlanAnswer::Approve => "Approved",
            PlanAnswer::Edit { .. } => "Asked for changes to",
            PlanAnswer::Discard => "Discarded",
        };
        let place = self.place_label(key);
        self.log(
            rtveli_model::ActivityKind::Approval,
            format!("{word} {}'s plan ({place})", self.agent_ref(agent).name),
        );
        match work {
            Some(work) => self.queue.push_front(key, work),
            None => {
                if let Some(live) = self.live.get_mut(&key) {
                    live.edits.push(format!("{by} discarded your plan. Don't carry it out."));
                }
            }
        }
        self.start_next(key);
        // A thread whose plan was discarded, with nothing else to do, stops there.
        if let Some(thread) = key.thread {
            self.thread_turn_ended(thread, Some("cancelled"));
        }
        Ok(())
    }
}

/// Whether `m` is the agent's plan, still waiting for an answer.
fn proposed_by(m: &Message, key: SessionKey) -> bool {
    m.author.agent() == Some(key.agent) && matches!(m.body, MessageBody::Plan { state: PlanState::Proposed, .. })
}

/// The steps the agent reports as it works, on the approved card: their progress when they are
/// the same steps, else the agent's own list.
pub(super) fn follow(shown: &mut Vec<PlanStep>, reported: Vec<PlanStep>) {
    if shown.len() == reported.len() {
        for (step, now) in shown.iter_mut().zip(reported) {
            step.status = now.status;
        }
    } else {
        *shown = reported;
    }
}

/// A tool call that changes files: the kind a turn that plans may not make.
pub(super) fn changes_files(call: &ToolCall) -> bool {
    matches!(call.kind.as_str(), "edit" | "delete" | "move") || !call.edits.is_empty()
}

/// A plan written as a reply: its first line that isn't a step is the summary, and its numbered
/// or bulleted lines are the steps. A reply with no steps is all summary.
pub(super) fn read_plan(said: &str) -> (String, Vec<PlanStep>) {
    let mut summary: Option<String> = None;
    let mut steps = Vec::new();
    for line in said.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match step_of(line) {
            Some(step) => steps.push(PlanStep::new(step)),
            None if summary.is_none() => summary = Some(line.trim_start_matches('#').trim().to_string()),
            None => {}
        }
    }
    let summary = summary.unwrap_or_else(|| "A plan".to_string());
    (cut(&summary, SUMMARY_CHARS), steps)
}

/// "1. Read it", "2) Fix it", "- Test it", "* Ship it": the step's words.
fn step_of(line: &str) -> Option<String> {
    let rest = if let Some(rest) = line.strip_prefix(['-', '*', '•']) {
        rest
    } else {
        let digits = line.chars().take_while(char::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        line[digits..].strip_prefix(['.', ')'])?
    };
    let rest = rest.trim();
    (!rest.is_empty()).then(|| rest.to_string())
}

fn cut(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().count() > max {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_written_plan_reads_as_a_summary_and_steps() {
        let (summary, steps) = read_plan(
            "## Fix the booking check\n\n1. Read `src/booking.rs`\n2) Change `<` to `<=`\n- Run the tests\n\nThat's it.",
        );
        assert_eq!(summary, "Fix the booking check");
        let steps: Vec<&str> = steps.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(steps, ["Read `src/booking.rs`", "Change `<` to `<=`", "Run the tests"]);
        let (summary, steps) = read_plan("Just look at it and tell me.");
        assert_eq!((summary.as_str(), steps.len()), ("Just look at it and tell me.", 0));
    }
}
