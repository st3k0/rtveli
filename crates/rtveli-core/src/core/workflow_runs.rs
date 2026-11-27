//! Running a workflow: taking each thread of a run from step to step.
//!
//! A run is on one thread until a Split ("Run at once") starts one thread per line, numbered 1 to
//! 4 in the lines' order; each goes its own way, and the agents' work for them queues like any
//! other. A thread that reaches the Join ("Wait for all") waits there until every other thread
//! has arrived, and then one thread, 0, goes on. A thread that fails, is rejected without a
//! branch, answers no without one, or reaches the end ends the whole run, and the others stop
//! with it. Work for a step names the step, so its turn ending finds its thread.

use rtveli_model::{
    ActivityKind, AgentId, AgentRef, Author, MessageBody, MessageId, Run, RunId, RunStatus, RunStep, Schedule, StepId,
    StepKind, StepOutcome, Thread, ThreadStatus, Timestamp, WaitFor, Workflow, WorkflowSpec,
};

use super::Core;
use super::turns::{SessionKey, Work};
use crate::command::CoreError;
use crate::prompt::Branched;
use crate::schedule;

/// The most times one step runs in one run; a loop through a branch stops there.
pub const MAX_STEP_RUNS: u32 = 5;

/// The most characters of a "no" the step it leads to is told.
const ANSWER_CHARS: usize = 280;

/// The step of a run a piece of work is for: its turn ending moves on the thread on that step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RunAt {
    pub run: RunId,
    pub step: StepId,
}

/// The turn that did a run's step: whose turn it was, and the last channel message before it
/// started. Its replies are that agent's messages after this one, whoever the step names now.
#[derive(Clone, Copy, Debug)]
pub(super) struct StepTurn {
    pub agent: AgentId,
    pub after: Option<MessageId>,
}

impl Core {
    /// Move the run's `thread` to the step at `index` and run it; `branched` says why when a
    /// branch led here.
    pub(super) fn advance(&mut self, run_id: RunId, thread: u32, index: usize, branched: Option<Branched>) {
        let Some(run) = self.runs.iter().find(|r| r.id == run_id).cloned() else { return };
        if !run.threads.iter().any(|t| t.id == thread) {
            return;
        }
        let Some(flow) = self.workflow(run.workflow).cloned() else {
            return self.finish(run_id, RunStatus::Failed, "the workflow is gone");
        };
        let channel = flow.spec.channel;
        let Some(step) = flow.spec.steps.get(index).cloned() else {
            return self.finish_from(run_id, thread, RunStatus::Failed, "the step it was going on to was removed");
        };
        let mut thread = thread;
        if let StepKind::Join {} = step.kind {
            let waiting = run.threads.iter().any(|t| t.id != thread && t.status != ThreadStatus::Arrived);
            if waiting {
                return self.update_run(run_id, |run| {
                    if let Some(t) = run.threads.iter_mut().find(|t| t.id == thread) {
                        *t = Thread { status: ThreadStatus::Arrived, ..at_step(t.id, index, step.id) };
                    }
                });
            }
            // Every line is here: one thread goes on.
            thread = 0;
            self.change_run(run_id, |run| run.threads = vec![at_step(0, index, step.id)]);
        }
        let number = index + 1;
        // Steps without ids were saved before branches, so they can't go round.
        let used_up = step.id != StepId::default() && {
            let count = self.step_counts.entry((run_id, step.id)).or_insert(0);
            *count += 1;
            *count > MAX_STEP_RUNS
        };
        let outcome = match step.kind {
            StepKind::Approve { .. } | StepKind::Wait { .. } => StepOutcome::Waiting,
            _ => StepOutcome::Running,
        };
        let to_step = |run: &mut Run| {
            if let Some(t) = run.threads.iter_mut().find(|t| t.id == thread) {
                *t = at_step(thread, index, step.id);
            }
            // A step that has run its last time doesn't start again, so the path doesn't show it.
            if !used_up {
                let started_at = Timestamp::now();
                run.path.push(RunStep { step: step.id, number, started_at, finished_at: None, outcome, thread });
            }
        };
        if used_up {
            // The run's end stores it, with the step before closed, in one write.
            self.change_run(run_id, to_step);
            let why = format!("step {number} ran {MAX_STEP_RUNS} times in this run");
            return self.finish_from(run_id, thread, RunStatus::Failed, &why);
        }
        match step.kind {
            // These close at once, stored with what comes next, like any step that closes.
            StepKind::Post { ref text } => {
                self.change_run(run_id, to_step);
                let body = MessageBody::Notice { text: self.filled(&run, text) };
                if self.post(channel, Author::System, body).is_none() {
                    return self.finish_from(run_id, thread, RunStatus::Failed, "its message could not be saved");
                }
                self.change_run(run_id, |run| end_step(run, thread, StepOutcome::Done));
                return self.go_on(run_id, thread, &flow.spec, index);
            }
            StepKind::Join {} => {
                self.change_run(run_id, to_step);
                self.change_run(run_id, |run| end_step(run, thread, StepOutcome::Done));
                return self.go_on(run_id, thread, &flow.spec, index);
            }
            StepKind::Split { .. } => {
                self.change_run(run_id, to_step);
                self.change_run(run_id, |run| end_step(run, thread, StepOutcome::Done));
                return self.split(run_id, thread, &flow.spec, index);
            }
            _ => {}
        }
        self.update_run(run_id, to_step);
        let decide = matches!(step.kind, StepKind::Decide { .. });
        let status = match step.kind {
            StepKind::Ask { agent, text: written, .. } | StepKind::Decide { agent, question: written, .. } => {
                // The channel shows the fields as they are; the agent gets them quoted.
                let text = self.filled(&run, &written);
                let (asked, quoted) = self.filled_for_agent(&run, &written);
                let quoted = quoted || branched.as_ref().is_some_and(|b| b.line().contains('⟦'));
                let asked = if quoted { format!("{asked}\n\n{}", crate::prompt::QUOTED_LINE) } else { asked };
                let Some(name) = self.agent(agent).map(|a| a.name().to_string()) else {
                    let why = format!("step {number}'s agent was deleted");
                    return self.finish_from(run_id, thread, RunStatus::Failed, &why);
                };
                if !self.channel(channel).is_some_and(|c| c.is_member(agent)) {
                    let why = format!("{name} isn't in the channel any more");
                    return self.finish_from(run_id, thread, RunStatus::Failed, &why);
                }
                let body = MessageBody::WorkflowStep {
                    workflow: flow.name().to_string(),
                    run: run_id,
                    to: AgentRef { id: agent, name },
                    text: text.clone(),
                };
                let Some(id) = self.post(channel, Author::System, body) else {
                    return self.finish_from(run_id, thread, RunStatus::Failed, "its step could not be saved");
                };
                let key = SessionKey::main(agent, channel);
                let at = RunAt { run: run_id, step: step.id };
                let work = Work::Workflow { id, at, workflow: flow.name().to_string(), text: asked, branched, decide };
                self.queue.push_back(key, work);
                self.start_next(key);
                ThreadStatus::Running
            }
            StepKind::Approve { text, .. } => {
                let body = MessageBody::Approval {
                    workflow: flow.name().to_string(),
                    run: run_id,
                    step: (step.id != StepId::default()).then_some(step.id),
                    text: self.filled(&run, &text),
                    approved: None,
                    note: None,
                };
                if self.post(channel, Author::System, body).is_none() {
                    return self.finish_from(run_id, thread, RunStatus::Failed, "its approval could not be saved");
                }
                ThreadStatus::AwaitingApproval
            }
            StepKind::Wait { wait } => {
                let Some(resume_at) = self.wait_ends(wait, Timestamp::now()) else {
                    let why = format!("step {number} has no time to wait until");
                    return self.finish_from(run_id, thread, RunStatus::Failed, &why);
                };
                return self.update_run(run_id, |run| {
                    if let Some(t) = run.threads.iter_mut().find(|t| t.id == thread) {
                        t.resume_at = Some(resume_at);
                    }
                });
            }
            // Gone on from above.
            StepKind::Post { .. } | StepKind::Split { .. } | StepKind::Join {} => return,
        };
        self.update_run(run_id, |run| {
            if let Some(t) = run.threads.iter_mut().find(|t| t.id == thread) {
                t.status = status;
            }
        });
    }

    /// A step's text as the run sends it: `{{trigger.<name>}}` filled with the field that started
    /// the run (empty when it has none, or started by hand) and `{{run.started}}` with when it
    /// started, in the computer's time.
    pub(super) fn filled(&self, run: &Run, text: &str) -> String {
        rtveli_model::fill_fields(text, run.event.as_ref(), &self.local_time(run.started_at))
    }

    /// A step's text as an agent reads it: [`Self::filled`], with each trigger field quoted
    /// between ⟦ and ⟧, and whether any was.
    fn filled_for_agent(&self, run: &Run, text: &str) -> (String, bool) {
        rtveli_model::fill_fields_quoted(text, run.event.as_ref(), &self.local_time(run.started_at))
    }

    /// The Split at `index` is done: `thread` makes way for one thread per line, all in place
    /// before any of them starts, so a line that arrives at once waits for the others.
    fn split(&mut self, run_id: RunId, thread: u32, flow: &WorkflowSpec, index: usize) {
        let starts: Option<Vec<usize>> = flow.lines_of(index).into_iter().collect();
        let Some(starts) = starts.filter(|s| s.len() >= 2) else {
            let why = format!("step {}'s lines lead to steps that were removed", index + 1);
            return self.finish_from(run_id, thread, RunStatus::Failed, &why);
        };
        let lines: Vec<(u32, usize)> = (1..).zip(starts).collect();
        self.change_run(run_id, |run| {
            run.threads.retain(|t| t.id != thread);
            run.threads.extend(lines.iter().map(|&(id, start)| at_step(id, start, flow.steps[start].id)));
        });
        for (id, start) in lines {
            self.advance(run_id, id, start, None);
        }
    }

    /// When a wait that starts at `from` is over; `None` for a time of day that never comes.
    pub(super) fn wait_ends(&self, wait: WaitFor, from: Timestamp) -> Option<Timestamp> {
        match wait {
            WaitFor::Minutes { minutes } => Some(Timestamp(from.0 + i64::from(minutes) * 60_000)),
            WaitFor::Until { hour, minute } => {
                let daily = Schedule { days: Vec::new(), hour, minute };
                schedule::next_after(&daily, from, &self.tz)
            }
        }
    }

    /// Take every thread whose wait is over at `now` on to its next step. [`Core::poll`] calls
    /// this with the clock; tests call it with any time. Returns whether any went on.
    pub fn resume_waiting_runs(&mut self, now: Timestamp) -> bool {
        let due: Vec<(RunId, u32)> = self
            .runs
            .iter()
            .flat_map(|r| r.threads.iter().filter(|t| t.resume_at.is_some_and(|at| at <= now)).map(|t| (r.id, t.id)))
            .collect();
        for &(run_id, thread) in &due {
            // Stored with the next step's start or the run's end.
            self.change_run(run_id, |run| {
                if let Some(t) = run.threads.iter_mut().find(|t| t.id == thread && t.resume_at.is_some()) {
                    t.resume_at = None;
                    end_step(run, thread, StepOutcome::Done);
                }
            });
            if let Some((flow, index)) = self.current_step(run_id, thread) {
                self.go_on(run_id, thread, &flow.spec, index);
            }
        }
        if !due.is_empty() {
            self.flush();
        }
        !due.is_empty()
    }

    /// The thread's step went well: on to its next step, or the run is done.
    fn go_on(&mut self, run_id: RunId, thread: u32, flow: &WorkflowSpec, index: usize) {
        match flow.next_of(index) {
            Some(next) => self.advance(run_id, thread, next, None),
            None => self.finish_from(run_id, thread, RunStatus::Done, ""),
        }
    }

    /// Whether the step at `index` has run as many times as one run allows, so going to it stops
    /// the run instead: its branch note would announce a step that never comes.
    fn used_up(&self, run_id: RunId, flow: &WorkflowSpec, index: usize) -> bool {
        flow.steps
            .get(index)
            .is_some_and(|step| self.step_counts.get(&(run_id, step.id)).is_some_and(|&count| count >= MAX_STEP_RUNS))
    }

    /// The workflow and the step the run's `thread` is on now; `None` if the run or the thread is
    /// gone, or (the run failed, saying why) if the workflow or the step was removed.
    pub(super) fn current_step(&mut self, run_id: RunId, thread: u32) -> Option<(Workflow, usize)> {
        let run = self.runs.iter().find(|r| r.id == run_id)?;
        let at = run.threads.iter().find(|t| t.id == thread)?.clone();
        let Some(flow) = self.workflow(run.workflow).cloned() else {
            self.finish(run_id, RunStatus::Failed, "the workflow is gone");
            return None;
        };
        let Some(index) = flow.spec.thread_step(&at) else {
            self.finish_from(run_id, thread, RunStatus::Failed, "the step it was on was removed");
            return None;
        };
        Some((flow, index))
    }

    /// The agent's turn for the run's step `at` ended: its thread goes on to the next step, to
    /// the step's `on_fail` if the turn failed, or fails the run. `turn` is the turn that ended,
    /// when one did: a Decide step reads its answer from it.
    pub(super) fn step_done(&mut self, at: RunAt, ok: bool, why: &str, turn: Option<StepTurn>) {
        let Some(run) = self.runs.iter().find(|r| r.id == at.run) else { return };
        let working = |t: &&Thread| t.status == ThreadStatus::Running && t.resume_at.is_none();
        let Some(thread) = run.threads.iter().filter(working).find(|t| t.step_id == at.step).map(|t| t.id) else {
            return;
        };
        let run_id = at.run;
        let Some((flow, index)) = self.current_step(run_id, thread) else { return };
        let number = index + 1;
        let step = &flow.spec.steps[index];
        if let (true, StepKind::Decide { question, .. }) = (ok, &step.kind) {
            return self.decided(run_id, thread, &flow, index, question, turn);
        }
        // The step closes here and is stored with whatever comes next: the next step's start or
        // the run's end.
        if ok {
            self.change_run(run_id, |run| end_step(run, thread, StepOutcome::Done));
            return self.go_on(run_id, thread, &flow.spec, index);
        }
        let failed = StepOutcome::Failed { why: why.trim().trim_end_matches('.').to_string() };
        self.change_run(run_id, |run| end_step(run, thread, failed));
        // A Decide's branch is where "no" goes, not where a failed turn goes.
        let branch = if matches!(step.kind, StepKind::Decide { .. }) { None } else { step.branch() };
        let Some(target) = branch.and_then(|id| flow.spec.step_index(id)) else {
            let why = format!("step {number} didn't finish: {why}");
            return self.finish_from(run_id, thread, RunStatus::Failed, &why);
        };
        let why = why.trim().trim_end_matches('.');
        if !self.used_up(run_id, &flow.spec, target) {
            self.note(
                flow.spec.channel,
                format!(
                    "Workflow \u{201c}{}\u{201d} {} step {}: step {number} didn't finish ({why}).",
                    flow.name(),
                    direction(index, target),
                    target + 1
                ),
            );
        }
        self.advance(run_id, thread, target, Some(Branched::Failed { step: number, why: why.to_string() }));
    }

    /// The `turn` on the thread's Decide step, at `index`, asking `question`, ended well. The
    /// first of its replies, in order, whose first word is yes or no decides (a reply comes in
    /// pieces around tool calls): yes goes on by `next`, no to `on_no` or ends the run as
    /// stopped, and a turn with neither fails the run.
    fn decided(
        &mut self,
        run_id: RunId,
        thread: u32,
        flow: &Workflow,
        index: usize,
        question: &str,
        turn: Option<StepTurn>,
    ) {
        let (number, channel) = (index + 1, flow.spec.channel);
        let answer = turn.zip(self.conversations.get(&(channel, None))).and_then(|(turn, conversation)| {
            conversation
                .messages()
                .iter()
                .filter(|m| turn.after.is_none_or(|after| m.id > after) && m.author.agent() == Some(turn.agent))
                .find_map(|m| match &m.body {
                    MessageBody::Agent { text } => yes_or_no(text).map(|yes| (yes, text.clone(), turn.agent)),
                    _ => None,
                })
        });
        let Some((yes, reply, agent)) = answer else {
            let why = format!("step {number}'s answer wasn't yes or no");
            return self.finish_from(run_id, thread, RunStatus::Failed, &why);
        };
        // Stored with the next step's start or the run's end.
        self.change_run(run_id, |run| end_step(run, thread, StepOutcome::Decided { yes }));
        let name = self.agent(agent).map_or_else(|| "The agent".to_string(), |a| a.name().to_string());
        let target = if yes {
            flow.spec.next_of(index)
        } else {
            flow.spec.steps[index].branch().and_then(|id| flow.spec.step_index(id))
        };
        let Some(target) = target else {
            return if yes {
                self.finish_from(run_id, thread, RunStatus::Done, "")
            } else {
                self.finish_from(run_id, thread, RunStatus::Cancelled, &format!("{name} answered no"))
            };
        };
        if !self.used_up(run_id, &flow.spec, target) {
            self.note(
                channel,
                format!(
                    "Workflow \u{201c}{}\u{201d} {} step {}: {name} answered {}.",
                    flow.name(),
                    direction(index, target),
                    target + 1,
                    if yes { "yes" } else { "no" }
                ),
            );
        }
        // The step a "no" leads to is told what was asked and why not.
        let question = match self.runs.iter().find(|r| r.id == run_id) {
            Some(run) => self.filled_for_agent(run, question).0,
            None => question.to_string(),
        };
        let branched = (!yes).then(|| Branched::Decided {
            agent: name,
            question: one_line(&question, usize::MAX),
            answer: one_line(&reply, ANSWER_CHARS),
        });
        self.advance(run_id, thread, target, branched);
    }

    /// The user approved or rejected an approval the run waits on, saying why if `note` isn't
    /// blank. An answer naming its `step` is refused unless a thread of the run waits on that
    /// very step, so a second press, or an answer drafted earlier, never answers a later
    /// approval of the same run. One that doesn't is for the one approval the run waits on.
    pub(super) fn answer_approval(
        &mut self,
        run_id: RunId,
        step: Option<StepId>,
        approve: bool,
        note: Option<String>,
    ) -> Result<(), CoreError> {
        let run = self.runs.iter().find(|r| r.id == run_id).cloned();
        let waiting: Vec<(Thread, Option<StepId>)> = run
            .iter()
            .flat_map(|run| run.threads.iter().map(move |t| (run, t)))
            .filter(|(_, t)| t.status == ThreadStatus::AwaitingApproval)
            .map(|(run, t)| (t.clone(), self.waiting_step(run, t)))
            .collect();
        let (run, (thread, waits_at)) = match (run, step) {
            (None, Some(_)) => return Err(CoreError::ApprovalAnswered),
            (None, None) => return Err(CoreError::NoSuchRun),
            (Some(run), Some(step)) => match waiting.into_iter().find(|(_, at)| *at == Some(step)) {
                Some(waiting) => (run, waiting),
                None => return Err(CoreError::ApprovalAnswered),
            },
            (Some(run), None) => match <[_; 1]>::try_from(waiting) {
                Ok([waiting]) => (run, waiting),
                Err(waiting) if waiting.is_empty() => return Err(CoreError::NoSuchRun),
                Err(_) => return Err(CoreError::ApprovalAmbiguous),
            },
        };
        let thread = thread.id;
        // A note says why a step is rejected; one with an approval would go unseen.
        let note = note.map(|n| n.trim().to_string()).filter(|n| !approve && !n.is_empty());
        let channel = self.workflow(run.workflow).map(|w| w.spec.channel);
        let name = self.workflow(run.workflow).map_or_else(String::new, |w| w.name().to_string());
        let verb = if approve { "Approved" } else { "Rejected" };
        let number = run.threads.iter().find(|t| t.id == thread).map_or(run.step, |t| t.step) + 1;
        self.log(ActivityKind::Approval, format!("{verb} step {number} of \u{201c}{name}\u{201d}"));
        if let Some(conversation) = channel.and_then(|c| self.conversations.get_mut(&(c, None))) {
            conversation.edit_last(
                |body| {
                    matches!(body, MessageBody::Approval { run, step, approved: None, .. }
                        if *run == run_id && step.is_none_or(|step| Some(step) == waits_at))
                },
                |body| {
                    if let MessageBody::Approval { approved, note: said, .. } = body {
                        *approved = Some(approve);
                        *said = note.clone();
                    }
                },
            );
        }
        let answer = if approve { StepOutcome::Approved } else { StepOutcome::Rejected { note: note.clone() } };
        // Stored with the next step's start or the run's end, which every path below goes on to.
        self.change_run(run_id, |run| {
            if let Some(t) = run.threads.iter_mut().find(|t| t.id == thread) {
                t.status = ThreadStatus::Running;
            }
            end_step(run, thread, answer);
        });
        if let Some((flow, index)) = self.current_step(run_id, thread) {
            let step = &flow.spec.steps[index];
            let target = step.branch().and_then(|id| flow.spec.step_index(id));
            match (approve, target) {
                (true, _) => self.go_on(run_id, thread, &flow.spec, index),
                (false, None) => self.finish_from(run_id, thread, RunStatus::Rejected, ""),
                (false, Some(target)) => {
                    if !self.used_up(run_id, &flow.spec, target) {
                        self.note(
                            flow.spec.channel,
                            format!(
                                "Workflow \u{201c}{}\u{201d} {} step {}: {} rejected step {}.",
                                flow.name(),
                                direction(index, target),
                                target + 1,
                                self.answerer(),
                                index + 1
                            ),
                        );
                    }
                    let approval = match self.runs.iter().find(|r| r.id == run_id) {
                        Some(run) => self.filled_for_agent(run, step.text()).0,
                        None => step.text().to_string(),
                    };
                    let branched = Branched::Rejected { approval, note };
                    self.advance(run_id, thread, target, Some(branched));
                }
            }
        }
        self.flush();
        Ok(())
    }

    /// Who answered an approval, as a run's notices name them: a person on a shared workspace by
    /// name, since everyone there reads the notice, and "you" at this computer.
    fn answerer(&self) -> String {
        match &self.actor {
            Author::Person(person) => person.name.clone(),
            _ => "you".into(),
        }
    }

    /// The id of the step `thread` of `run` is on; for runs saved before steps had ids, the id
    /// its step has now.
    fn waiting_step(&self, run: &Run, thread: &Thread) -> Option<StepId> {
        if thread.step_id != StepId::default() {
            return Some(thread.step_id);
        }
        let spec = &self.workflow(run.workflow)?.spec;
        spec.thread_step(thread).map(|index| spec.steps[index].id)
    }

    /// Whether the run's step `at` is a Decide step: work for it that starts again (on a
    /// fallback provider, or after the program fell over) is still asked for yes or no.
    pub(super) fn on_decide_step(&self, at: RunAt) -> bool {
        let Some(run) = self.runs.iter().find(|r| r.id == at.run) else { return false };
        let Some(spec) = self.workflow(run.workflow).map(|w| &w.spec) else { return false };
        let place = run.threads.iter().find(|t| t.step_id == at.step).and_then(|t| spec.thread_step(t));
        place.is_some_and(|i| matches!(spec.steps[i].kind, StepKind::Decide { .. }))
    }

    /// Someone took the run's step `at` out of the queue: the run stops, rather than going where
    /// a failed step goes.
    pub(super) fn cancel_run(&mut self, at: RunAt, why: &str) {
        let thread =
            self.runs.iter().find(|r| r.id == at.run).and_then(|r| r.threads.iter().find(|t| t.step_id == at.step));
        match thread.map(|t| t.id) {
            Some(thread) => self.finish_from(at.run, thread, RunStatus::Cancelled, why),
            None => self.finish(at.run, RunStatus::Cancelled, why),
        }
    }

    /// End a run, store it, and say so in its channel.
    pub(super) fn finish(&mut self, run_id: RunId, status: RunStatus, why: &str) {
        self.end_run(run_id, None, status, why);
    }

    /// End a run because of what happened on its `thread`, whose step takes the run's outcome;
    /// the other threads' steps stop.
    pub(super) fn finish_from(&mut self, run_id: RunId, thread: u32, status: RunStatus, why: &str) {
        self.end_run(run_id, Some(thread), status, why);
    }

    fn end_run(&mut self, run_id: RunId, by: Option<u32>, status: RunStatus, why: &str) {
        let Some(index) = self.runs.iter().position(|r| r.id == run_id) else { return };
        let mut run = self.runs.remove(index);
        let by = by.and_then(|id| run.threads.iter().find(|t| t.id == id)).cloned();
        let others = by.as_ref().is_some_and(|by| run.threads.iter().any(|t| t.id != by.id));
        if let Some(by) = &by {
            (run.step, run.step_id) = (by.step, by.step_id);
        }
        run.status = status;
        run.finished_at = Some(Timestamp::now());
        run.resume_at = None;
        run.threads.clear();
        // The steps still going end with the run, its own taking its outcome; one already
        // answered or finished keeps its outcome.
        let outcome = match status {
            RunStatus::Done => StepOutcome::Done,
            RunStatus::Rejected => StepOutcome::Rejected { note: None },
            RunStatus::Failed => StepOutcome::Failed { why: why.to_string() },
            RunStatus::Cancelled | RunStatus::Running | RunStatus::AwaitingApproval => StepOutcome::Stopped,
        };
        let now = Timestamp::now();
        for step in run.path.iter_mut().filter(|s| s.outcome.is_open()) {
            let own = by.as_ref().is_none_or(|by| by.id == step.thread);
            step.outcome = if own { outcome.clone() } else { StepOutcome::Stopped };
            step.finished_at = Some(now);
        }
        if let Err(e) = self.store.update_run(&run) {
            tracing::error!(run = %run.id, "could not store a run: {e}");
        }
        // Work still waiting for this run's steps goes too, and turns still doing one stop.
        self.queue.retain_work(|w| w.run().map(|at| at.run) != Some(run_id));
        self.stop_run_turns(run_id);
        if let Some(flow) = self.workflow(run.workflow).cloned() {
            let name = flow.name();
            let number = run.step + 1;
            let mut text = match status {
                RunStatus::Done if others => format!("Workflow \u{201c}{name}\u{201d} finished at step {number}."),
                RunStatus::Done => format!("Workflow \u{201c}{name}\u{201d} finished."),
                RunStatus::Rejected => {
                    format!("Workflow \u{201c}{name}\u{201d} stopped: {} rejected step {number}.", self.answerer())
                }
                RunStatus::Cancelled if why.is_empty() => format!("Workflow \u{201c}{name}\u{201d} was stopped."),
                _ => format!("Workflow \u{201c}{name}\u{201d} stopped: {why}."),
            };
            if others {
                text.push_str(" The steps running at once with it stopped too.");
            }
            self.note(flow.spec.channel, text);
        }
        tracing::info!(run = %run.id, status = status.as_str(), "workflow run ended");
        self.step_counts.retain(|(run, _), _| *run != run_id);
        self.last_runs.insert(run.workflow, run);
    }

    /// Change the run and store it.
    pub(super) fn update_run(&mut self, run_id: RunId, change: impl FnOnce(&mut Run)) {
        let Some(run) = self.runs.iter_mut().find(|r| r.id == run_id) else { return };
        change(run);
        run.sum_up();
        if let Err(e) = self.store.update_run(run) {
            tracing::error!(run = %run_id, "could not store a run: {e}");
        }
    }

    /// Change the run without storing it, for a step that closes when the next one starts: the
    /// caller goes on to [`Self::advance`] or [`Self::finish`], whose write stores both, so a
    /// stored path never ends in a closed step while its run is still on it.
    pub(super) fn change_run(&mut self, run_id: RunId, change: impl FnOnce(&mut Run)) {
        if let Some(run) = self.runs.iter_mut().find(|r| r.id == run_id) {
            change(run);
            run.sum_up();
        }
    }
}

/// A thread running on the step at `index`, with id `step`.
fn at_step(id: u32, index: usize, step: StepId) -> Thread {
    Thread { id, step_id: step, step: index, status: ThreadStatus::Running, resume_at: None }
}

/// End the thread's latest step with `outcome`, now, if it is still going.
pub(super) fn end_step(run: &mut Run, thread: u32, outcome: StepOutcome) {
    if let Some(last) = run.path.iter_mut().rev().find(|s| s.thread == thread).filter(|s| s.outcome.is_open()) {
        last.outcome = outcome;
        last.finished_at = Some(Timestamp::now());
    }
}

/// Give a thread that stopped mid-step an open entry for the step it is on, so ending the run
/// fails that entry. Builds before one write closed a step and opened the next could stop between
/// the two, leaving the path's last step closed (Done, Approved) while the run went on: that
/// thread gets a new entry for its step, starting when its last one finished, which the run's end
/// then marks failed.
pub(super) fn reopen_step(run: &mut Run, thread: &Thread) {
    let last = run.path.iter().rev().find(|s| s.thread == thread.id);
    if last.is_some_and(|step| step.outcome.is_open()) {
        return;
    }
    let started_at = last.and_then(|step| step.finished_at).unwrap_or(run.started_at);
    run.path.push(RunStep {
        step: thread.step_id,
        number: thread.step + 1,
        started_at,
        finished_at: None,
        outcome: StepOutcome::Running,
        thread: thread.id,
    });
}

/// What a reply to a Decide step answers, by its first word, whatever its case: `Some(true)` for
/// yes, y, yeah or yep, `Some(false)` for no, n or nope. Quotes, markdown emphasis and a leading
/// "Answer:" before it, and punctuation after it, don't count.
fn yes_or_no(reply: &str) -> Option<bool> {
    let decoration = |c: char| c.is_whitespace() || "\"'\u{201c}\u{201d}\u{2018}\u{2019}`*_#>".contains(c);
    let mut rest = reply.trim_start_matches(decoration);
    if let Some(label) = rest.get(..7).filter(|label| label.eq_ignore_ascii_case("answer:")) {
        rest = rest[label.len()..].trim_start_matches(decoration);
    }
    let (word, tail) = rest.split_at(rest.find(|c: char| !c.is_alphabetic()).unwrap_or(rest.len()));
    // The word ends at punctuation or a space: "N/A" and "No-one" aren't answers.
    if tail
        .chars()
        .next()
        .is_some_and(|c| !c.is_whitespace() && !".,!?;:)\u{2014}\u{2013}\"'\u{201d}\u{2019}*_".contains(c))
    {
        return None;
    }
    match word.to_lowercase().as_str() {
        "yes" | "y" | "yeah" | "yep" => Some(true),
        "no" | "n" | "nope" => Some(false),
        _ => None,
    }
}

/// `text` on one line, its runs of spaces and line breaks made one space, cut after a whole word
/// to at most `max` characters.
fn one_line(text: &str, max: usize) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().count() <= max {
        return words;
    }
    let cut: String = words.chars().take(max.saturating_sub(1)).collect();
    let whole = if words[cut.len()..].starts_with(' ') {
        cut.as_str()
    } else {
        cut.rsplit_once(' ').map_or(cut.as_str(), |(whole, _)| whole)
    };
    format!("{}\u{2026}", whole.trim_end())
}

/// "goes back to" a step at or before `from` in the list, "goes on to" one after it.
fn direction(from: usize, to: usize) -> &'static str {
    if to <= from { "goes back to" } else { "goes on to" }
}

#[cfg(test)]
mod tests {
    use super::{one_line, yes_or_no};

    #[test]
    fn an_answer_is_read_from_its_first_word_whatever_dresses_it() {
        let yes = [
            "Yes",
            "yes.",
            "  YES, all tests pass.",
            "**Yes**",
            "_yes_",
            "\"Yes\"",
            "\u{201c}Yes\u{201d} \u{2014} ok",
            "y",
            "Yeah",
            "yep!",
        ];
        for reply in yes {
            assert_eq!(yes_or_no(reply), Some(true), "{reply:?}");
        }
        let no = [
            "No",
            "no.",
            "NO!",
            "Nope, two fail.",
            "n",
            "Answer: No",
            "**Answer:** no",
            "answer:  *No.*",
            "No\nTwo fail.",
        ];
        for reply in no {
            assert_eq!(yes_or_no(reply), Some(false), "{reply:?}");
        }
        let neither = [
            "",
            "Yesterday it passed.",
            "Nothing failed.",
            "N/A",
            "Maybe",
            "You said: yes",
            "Answer is yes",
            "Not yet.",
        ];
        for reply in neither {
            assert_eq!(yes_or_no(reply), None, "{reply:?}");
        }
    }

    #[test]
    fn a_long_answer_is_cut_to_one_short_line() {
        assert_eq!(one_line("No.\n\nTwo   tests fail.", 280), "No. Two tests fail.");
        assert_eq!(one_line("No, the build is red", 10), "No, the\u{2026}");
    }
}
