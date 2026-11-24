//! Workflows: saved steps that run in a channel, by hand or on a schedule, with approval gates.
//!
//! A run starts at the first step and goes on by each step's `next`. An `Ask` step posts the step
//! in the channel and queues it for the agent; the step is done when that turn ends well (a failed
//! or stopped turn goes to the step's `on_fail`, or fails the run). An `Approve` step posts an
//! approval card and waits, as long as it takes and across restarts, for the user's answer (a
//! rejection goes to `on_reject`, or ends the run). A run follows its step by id, so editing the
//! workflow mid-run keeps it on the same step; removing that step, or changing its kind, stops the
//! run. Branches can loop, so a step runs at most
//! [`MAX_STEP_RUNS`] times in one run. Runs are stored as they go, with their path: every step
//! they went through and how it went.

use rtveli_model::{
    ActivityKind, AgentRef, Author, ChannelId, MessageBody, Next, Run, RunId, RunStatus, RunStep, RunTrigger, Step,
    StepId, StepKind, StepOutcome, Timestamp, Workflow, WorkflowId, WorkflowSpec,
};
use rtveli_store::StoreError;

use super::Core;
use super::turns::{SessionKey, Work};
use crate::command::CoreError;
use crate::prompt::Branched;
use crate::schedule::{self, Due};

/// How many of a workflow's runs its page lists.
pub const RUN_HISTORY: usize = 20;

/// The most times one step runs in one run; a loop through a branch stops there.
pub const MAX_STEP_RUNS: u32 = 5;

impl Core {
    // Reading

    pub fn workflows(&self) -> &[Workflow] {
        &self.workflows
    }

    pub fn workflow(&self, id: WorkflowId) -> Option<&Workflow> {
        self.workflows.iter().find(|w| w.id == id)
    }

    /// The workflow's run that is under way or waiting for approval, if any.
    pub fn active_run(&self, workflow: WorkflowId) -> Option<&Run> {
        self.runs.iter().find(|r| r.workflow == workflow)
    }

    /// Its latest runs, newest first: what a workflow's page lists.
    pub fn workflow_runs(&self, workflow: WorkflowId) -> Result<Vec<Run>, CoreError> {
        self.workflow(workflow).ok_or(StoreError::NoSuchWorkflow(workflow))?;
        Ok(self.store.runs(workflow, RUN_HISTORY)?)
    }

    /// The workflow's latest run, active or over.
    pub fn last_run(&self, workflow: WorkflowId) -> Option<&Run> {
        self.active_run(workflow).or_else(|| self.last_runs.get(&workflow))
    }

    /// When the schedule next starts the workflow (`None`: no schedule, or paused).
    pub fn next_run_at(&self, workflow: WorkflowId) -> Option<Timestamp> {
        let workflow = self.workflow(workflow).filter(|w| w.spec.enabled)?;
        let since = self.store.last_fired(workflow.id).ok().flatten().unwrap_or_else(Timestamp::now);
        schedule::next_after(workflow.spec.schedule.as_ref()?, since.max(Timestamp::now()), &self.tz)
    }

    /// A time as the user reads it, in the schedules' time zone: "Mon 9 Nov 09:00".
    pub fn local_time(&self, at: Timestamp) -> String {
        crate::workspace::time_in(at, &self.tz)
    }

    // Changing

    pub(super) fn create_workflow(&mut self, spec: &WorkflowSpec) -> Result<WorkflowId, CoreError> {
        let spec = self.checked_workflow(spec, &[], 0)?;
        let workflow = self.store.create_workflow(&spec)?;
        // Nothing is due from before it existed.
        self.store.set_last_fired(workflow.id, Timestamp::now())?;
        tracing::info!(workflow = %workflow.id, name = workflow.name(), "workflow created");
        let id = workflow.id;
        self.workflows.push(workflow);
        Ok(id)
    }

    pub(super) fn update_workflow(&mut self, id: WorkflowId, spec: &WorkflowSpec) -> Result<(), CoreError> {
        let before = self.workflow(id).ok_or(StoreError::NoSuchWorkflow(id))?.spec.clone();
        // A new step never takes the id of a step removed since, which a run may still name.
        let last_id = self.store.last_step_id(id)?;
        let spec = self.checked_workflow(spec, &before.steps, last_id)?;
        let updated = self.store.update_workflow(id, &spec)?;
        if before.schedule != spec.schedule || (!before.enabled && spec.enabled) {
            // A new or resumed schedule starts from now, not from times already past.
            self.store.set_last_fired(id, Timestamp::now())?;
        }
        let after = updated.spec.clone();
        if let Some(workflow) = self.workflows.iter_mut().find(|w| w.id == id) {
            *workflow = updated;
        }
        // An active run keeps its step, which may now sit elsewhere in the list. If the step is
        // gone, or no longer the kind the run is doing (an approval it waits on is now an ask),
        // the run can't go on.
        let Some(run) = self.runs.iter().find(|r| r.workflow == id).cloned() else { return Ok(()) };
        let kind = |spec: &WorkflowSpec| spec.step_of(&run).map(|i| std::mem::discriminant(&spec.steps[i].kind));
        match after.step_of(&run) {
            None => self.finish(run.id, RunStatus::Cancelled, "the step it was on was removed"),
            Some(_) if kind(&before) != kind(&after) => {
                self.finish(run.id, RunStatus::Cancelled, "the step it was on was changed")
            }
            Some(index) if index != run.step => self.update_run(run.id, |run| run.step = index),
            Some(_) => {}
        }
        Ok(())
    }

    pub(super) fn delete_workflow(&mut self, id: WorkflowId) -> Result<(), CoreError> {
        if let Some(run) = self.active_run(id).map(|r| r.id) {
            self.finish(run, RunStatus::Cancelled, "the workflow was deleted");
        }
        self.store.delete_workflow(id)?;
        self.workflows.retain(|w| w.id != id);
        self.last_runs.remove(&id);
        Ok(())
    }

    /// Validate and tidy a workflow: its channel exists and every agent it asks is in it. Steps
    /// that aren't among the `saved` ones get ids above `last_id`, the highest the workflow ever
    /// used, when they have none or one it used before; the steps are put in the order every
    /// client numbers them.
    fn checked_workflow(&self, spec: &WorkflowSpec, saved: &[Step], last_id: u32) -> Result<WorkflowSpec, CoreError> {
        let mut spec = spec.clone();
        spec.name = spec.name.trim().to_string();
        for step in &mut spec.steps {
            match &mut step.kind {
                StepKind::Ask { text, .. } | StepKind::Approve { text, .. } => *text = text.trim().to_string(),
            }
        }
        let last_id = renumber_reused_ids(&mut spec.steps, saved, last_id);
        give_step_ids(&mut spec.steps, last_id);
        spec.put_in_order();
        if let Some(schedule) = &mut spec.schedule {
            schedule.days.sort();
            schedule.days.dedup();
        }
        spec.validate()?;
        let channel = self.channel(spec.channel).ok_or(StoreError::NoSuchChannel(spec.channel))?;
        for step in &spec.steps {
            if let Some(agent) = step.agent()
                && !channel.is_member(agent)
            {
                let name = self.agent(agent).map_or_else(|| "That agent".to_string(), |a| a.name().to_string());
                return Err(CoreError::NotInChannel { agent: name, channel: channel.name().to_string() });
            }
        }
        Ok(spec)
    }

    /// Start a run now. One run per workflow at a time.
    pub(super) fn start_run(&mut self, workflow: WorkflowId, trigger: RunTrigger) -> Result<RunId, CoreError> {
        let flow = self.workflow(workflow).cloned().ok_or(StoreError::NoSuchWorkflow(workflow))?;
        if self.active_run(workflow).is_some() {
            return Err(CoreError::WorkflowBusy { name: flow.name().to_string() });
        }
        let run = self.store.create_run(workflow, trigger)?;
        let how = match trigger {
            RunTrigger::Schedule => "on schedule",
            RunTrigger::Manual => "by hand",
        };
        tracing::info!(workflow = %workflow, run = %run.id, how, "workflow run started");
        self.note(flow.spec.channel, format!("Workflow \u{201c}{}\u{201d} started {how}.", flow.name()));
        let id = run.id;
        self.runs.push(run);
        self.advance(id, 0, None);
        Ok(id)
    }

    /// Move the run to the step at `index` and run it; `branched` says why when a branch led here.
    fn advance(&mut self, run_id: RunId, index: usize, branched: Option<Branched>) {
        let Some(run) = self.runs.iter().find(|r| r.id == run_id).cloned() else { return };
        let Some(flow) = self.workflow(run.workflow).cloned() else {
            return self.finish(run_id, RunStatus::Failed, "the workflow is gone");
        };
        let channel = flow.spec.channel;
        let Some(step) = flow.spec.steps.get(index).cloned() else {
            return self.finish(run_id, RunStatus::Failed, "the step it was going on to was removed");
        };
        let number = index + 1;
        // Steps without ids were saved before branches, so they can't go round.
        let used_up = step.id != StepId::default() && {
            let count = self.step_counts.entry((run_id, step.id)).or_insert(0);
            *count += 1;
            *count > MAX_STEP_RUNS
        };
        let outcome = match step.kind {
            StepKind::Ask { .. } => StepOutcome::Running,
            StepKind::Approve { .. } => StepOutcome::Waiting,
        };
        let to_step = |run: &mut Run| {
            run.step = index;
            run.step_id = step.id;
            // A step that has run its last time doesn't start again, so the path doesn't show it.
            if !used_up {
                let started_at = Timestamp::now();
                run.path.push(RunStep { step: step.id, number, started_at, finished_at: None, outcome });
            }
        };
        if used_up {
            // The run's end stores it, with the step before closed, in one write.
            self.change_run(run_id, to_step);
            return self.finish(
                run_id,
                RunStatus::Failed,
                &format!("step {number} ran {MAX_STEP_RUNS} times in this run"),
            );
        }
        self.update_run(run_id, to_step);
        let status = match step.kind {
            StepKind::Ask { agent, text, .. } => {
                let Some(name) = self.agent(agent).map(|a| a.name().to_string()) else {
                    return self.finish(run_id, RunStatus::Failed, &format!("step {number}'s agent was deleted"));
                };
                if !self.channel(channel).is_some_and(|c| c.is_member(agent)) {
                    return self.finish(run_id, RunStatus::Failed, &format!("{name} isn't in the channel any more"));
                }
                let body = MessageBody::WorkflowStep {
                    workflow: flow.name().to_string(),
                    run: run_id,
                    to: AgentRef { id: agent, name },
                    text: text.clone(),
                };
                let Some(id) = self.post(channel, Author::System, body) else {
                    return self.finish(run_id, RunStatus::Failed, "its step could not be saved");
                };
                let key = SessionKey { agent, channel };
                let work = Work::Workflow { id, run: run_id, workflow: flow.name().to_string(), text, branched };
                self.queue.push_back(key, work);
                self.start_next(key);
                RunStatus::Running
            }
            StepKind::Approve { text, .. } => {
                let body = MessageBody::Approval {
                    workflow: flow.name().to_string(),
                    run: run_id,
                    step: (step.id != StepId::default()).then_some(step.id),
                    text,
                    approved: None,
                    note: None,
                };
                if self.post(channel, Author::System, body).is_none() {
                    return self.finish(run_id, RunStatus::Failed, "its approval could not be saved");
                }
                RunStatus::AwaitingApproval
            }
        };
        self.update_run(run_id, |run| run.status = status);
    }

    /// The run's step went well: on to its next step, or done.
    fn go_on(&mut self, run_id: RunId, flow: &WorkflowSpec, index: usize) {
        match flow.next_of(index) {
            Some(next) => self.advance(run_id, next, None),
            None => self.finish(run_id, RunStatus::Done, ""),
        }
    }

    /// Whether the step at `index` has run as many times as one run allows, so going to it stops
    /// the run instead: its branch note would announce a step that never comes.
    fn used_up(&self, run_id: RunId, flow: &WorkflowSpec, index: usize) -> bool {
        flow.steps
            .get(index)
            .is_some_and(|step| self.step_counts.get(&(run_id, step.id)).is_some_and(|&count| count >= MAX_STEP_RUNS))
    }

    /// The workflow and the step the run is on now; `None` (the run failed, saying why) if either
    /// was removed.
    fn current_step(&mut self, run: &Run) -> Option<(Workflow, usize)> {
        let Some(flow) = self.workflow(run.workflow).cloned() else {
            self.finish(run.id, RunStatus::Failed, "the workflow is gone");
            return None;
        };
        let Some(index) = flow.spec.step_of(run) else {
            self.finish(run.id, RunStatus::Failed, "the step it was on was removed");
            return None;
        };
        Some((flow, index))
    }

    /// The agent's turn for the run's current step ended: on to the next step, to the step's
    /// `on_fail` if the turn failed, or fail the run.
    pub(super) fn step_done(&mut self, run_id: RunId, ok: bool, why: &str) {
        let Some(run) = self.runs.iter().find(|r| r.id == run_id).cloned() else { return };
        if run.status != RunStatus::Running {
            return;
        }
        let Some((flow, index)) = self.current_step(&run) else { return };
        let number = index + 1;
        // The step closes here and is stored with whatever comes next: the next step's start or
        // the run's end.
        if ok {
            self.change_run(run_id, |run| end_step(run, StepOutcome::Done));
            return self.go_on(run_id, &flow.spec, index);
        }
        let failed = StepOutcome::Failed { why: why.trim().trim_end_matches('.').to_string() };
        self.change_run(run_id, |run| end_step(run, failed));
        let Some(target) = flow.spec.steps[index].branch().and_then(|id| flow.spec.step_index(id)) else {
            return self.finish(run_id, RunStatus::Failed, &format!("step {number} didn't finish: {why}"));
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
        self.advance(run_id, target, Some(Branched::Failed { step: number, why: why.to_string() }));
    }

    /// The user approved or rejected the step the run waits on, saying why if `note` isn't blank.
    /// An answer naming its `step` is refused unless the run waits on that very step, so a second
    /// press, or an answer drafted earlier, never answers a later approval of the same run.
    pub(super) fn answer_approval(
        &mut self,
        run_id: RunId,
        step: Option<StepId>,
        approve: bool,
        note: Option<String>,
    ) -> Result<(), CoreError> {
        let waiting = self.runs.iter().find(|r| r.id == run_id && r.status == RunStatus::AwaitingApproval).cloned();
        let run = match (waiting, step) {
            (Some(run), Some(step)) if self.waiting_step(&run) != Some(step) => {
                return Err(CoreError::ApprovalAnswered);
            }
            (Some(run), _) => run,
            (None, Some(_)) => return Err(CoreError::ApprovalAnswered),
            (None, None) => return Err(CoreError::NoSuchRun),
        };
        // A note says why a step is rejected; one with an approval would go unseen.
        let note = note.map(|n| n.trim().to_string()).filter(|n| !approve && !n.is_empty());
        let channel = self.workflow(run.workflow).map(|w| w.spec.channel);
        let name = self.workflow(run.workflow).map_or_else(String::new, |w| w.name().to_string());
        let verb = if approve { "Approved" } else { "Rejected" };
        self.log(ActivityKind::Approval, format!("{verb} step {} of \u{201c}{name}\u{201d}", run.step + 1));
        if let Some(conversation) = channel.and_then(|c| self.conversations.get_mut(&c)) {
            conversation.edit_last(
                |body| matches!(body, MessageBody::Approval { run, approved: None, .. } if *run == run_id),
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
            run.status = RunStatus::Running;
            end_step(run, answer);
        });
        if let Some((flow, index)) = self.current_step(&run) {
            let step = &flow.spec.steps[index];
            let target = step.branch().and_then(|id| flow.spec.step_index(id));
            match (approve, target) {
                (true, _) => self.go_on(run_id, &flow.spec, index),
                (false, None) => self.finish(run_id, RunStatus::Rejected, ""),
                (false, Some(target)) => {
                    if !self.used_up(run_id, &flow.spec, target) {
                        self.note(
                            flow.spec.channel,
                            format!(
                                "Workflow \u{201c}{}\u{201d} {} step {}: you rejected step {}.",
                                flow.name(),
                                direction(index, target),
                                target + 1,
                                index + 1
                            ),
                        );
                    }
                    let branched = Branched::Rejected { approval: step.text().to_string(), note };
                    self.advance(run_id, target, Some(branched));
                }
            }
        }
        self.flush();
        Ok(())
    }

    /// The id of the step `run` is on; for runs saved before steps had ids, the id its step has
    /// now.
    fn waiting_step(&self, run: &Run) -> Option<StepId> {
        if run.step_id != StepId::default() {
            return Some(run.step_id);
        }
        let spec = &self.workflow(run.workflow)?.spec;
        spec.step_of(run).map(|index| spec.steps[index].id)
    }

    /// Someone took the run's step out of the queue: the run stops, rather than going where a
    /// failed step goes.
    pub(super) fn cancel_run(&mut self, run_id: RunId, why: &str) {
        self.finish(run_id, RunStatus::Cancelled, why);
    }

    /// Stop the active runs in `channel` (all channels: `None`).
    pub(super) fn cancel_runs(&mut self, channel: Option<ChannelId>) {
        let runs: Vec<RunId> = self
            .runs
            .iter()
            .filter(|r| channel.is_none() || self.workflow(r.workflow).map(|w| w.spec.channel) == channel)
            .map(|r| r.id)
            .collect();
        for run in runs {
            self.finish(run, RunStatus::Cancelled, "");
        }
    }

    /// End a run, store it, and say so in its channel.
    fn finish(&mut self, run_id: RunId, status: RunStatus, why: &str) {
        let Some(index) = self.runs.iter().position(|r| r.id == run_id) else { return };
        let mut run = self.runs.remove(index);
        run.status = status;
        run.finished_at = Some(Timestamp::now());
        // The step still going ends with the run; one already answered or finished keeps its
        // outcome.
        let outcome = match status {
            RunStatus::Done => StepOutcome::Done,
            RunStatus::Rejected => StepOutcome::Rejected { note: None },
            RunStatus::Failed => StepOutcome::Failed { why: why.to_string() },
            RunStatus::Cancelled | RunStatus::Running | RunStatus::AwaitingApproval => StepOutcome::Stopped,
        };
        end_step(&mut run, outcome);
        if let Err(e) = self.store.update_run(&run) {
            tracing::error!(run = %run.id, "could not store a run: {e}");
        }
        // Work still waiting for this run's step goes too.
        self.queue.retain_work(|w| w.run() != Some(run_id));
        if let Some(flow) = self.workflow(run.workflow).cloned() {
            let name = flow.name();
            let text = match status {
                RunStatus::Done => format!("Workflow \u{201c}{name}\u{201d} finished."),
                RunStatus::Rejected => {
                    format!("Workflow \u{201c}{name}\u{201d} stopped: you rejected step {}.", run.step + 1)
                }
                RunStatus::Cancelled if why.is_empty() => format!("Workflow \u{201c}{name}\u{201d} was stopped."),
                _ => format!("Workflow \u{201c}{name}\u{201d} stopped: {why}."),
            };
            self.note(flow.spec.channel, text);
        }
        tracing::info!(run = %run.id, status = status.as_str(), "workflow run ended");
        self.step_counts.retain(|(run, _), _| *run != run_id);
        self.last_runs.insert(run.workflow, run);
    }

    fn update_run(&mut self, run_id: RunId, change: impl FnOnce(&mut Run)) {
        let Some(run) = self.runs.iter_mut().find(|r| r.id == run_id) else { return };
        change(run);
        if let Err(e) = self.store.update_run(run) {
            tracing::error!(run = %run_id, "could not store a run: {e}");
        }
    }

    /// Change the run without storing it, for a step that closes when the next one starts: the
    /// caller goes on to [`Self::advance`] or [`Self::finish`], whose write stores both, so a
    /// stored path never ends in a closed step while its run is still on it.
    fn change_run(&mut self, run_id: RunId, change: impl FnOnce(&mut Run)) {
        if let Some(run) = self.runs.iter_mut().find(|r| r.id == run_id) {
            change(run);
        }
    }

    // Schedules

    /// Start every scheduled workflow that is due at `now`. [`Core::poll`] calls this with the
    /// clock; tests call it with any time. Returns whether anything started.
    pub fn run_due_workflows(&mut self, now: Timestamp) -> bool {
        let mut started = false;
        let scheduled: Vec<Workflow> =
            self.workflows.iter().filter(|w| w.spec.enabled && w.spec.schedule.is_some()).cloned().collect();
        for flow in scheduled {
            let Some(schedule) = &flow.spec.schedule else { continue };
            let since = match self.store.last_fired(flow.id) {
                Ok(since) => since.unwrap_or(now),
                Err(e) => {
                    tracing::error!(workflow = %flow.id, "could not read the schedule: {e}");
                    continue;
                }
            };
            match schedule::due(schedule, since, now, &self.tz) {
                Some(Due::Now(_)) => {
                    let _ = self.store.set_last_fired(flow.id, now);
                    match self.start_run(flow.id, RunTrigger::Schedule) {
                        Ok(_) => started = true,
                        Err(CoreError::WorkflowBusy { .. }) => self.note(
                            flow.spec.channel,
                            format!(
                                "Workflow \u{201c}{}\u{201d} skipped a scheduled run: the last one is still going.",
                                flow.name()
                            ),
                        ),
                        Err(e) => tracing::error!(workflow = %flow.id, "scheduled run failed to start: {e}"),
                    }
                }
                Some(Due::Missed(at)) => {
                    tracing::info!(workflow = %flow.id, missed = at.0, "skipped a run missed long ago");
                    let _ = self.store.set_last_fired(flow.id, now);
                }
                Some(Due::Later(_)) | None => {}
            }
        }
        started
    }

    /// Workflows as the store has them, with ids for steps saved before steps had them and in the
    /// order every client numbers them, so every client can link to their steps. A workflow that
    /// changed is stored again.
    pub(super) fn load_workflows(&mut self) -> Result<(), StoreError> {
        self.workflows = self.store.workflows()?;
        for workflow in &mut self.workflows {
            let last_id = self.store.last_step_id(workflow.id)?;
            let mut spec = workflow.spec.clone();
            give_step_ids(&mut spec.steps, last_id);
            spec.put_in_order();
            if spec != workflow.spec {
                if let Err(e) = self.store.update_workflow(workflow.id, &spec) {
                    tracing::error!(workflow = %workflow.id, "could not store a workflow's step ids: {e}");
                }
                workflow.spec = spec;
            }
        }
        Ok(())
    }

    /// Runs found in the store at start: those waiting for approval keep waiting, with the times
    /// each step has run counted from their paths; those that were mid-step lost their agent's
    /// session and stop, saying so.
    pub(super) fn restore_runs(&mut self) -> Result<(), StoreError> {
        for workflow in &self.workflows {
            if let Some(run) = self.store.latest_run(workflow.id)? {
                self.last_runs.insert(workflow.id, run);
            }
        }
        for mut run in self.store.active_runs()? {
            let id = run.id;
            let step = self.workflow(run.workflow).and_then(|w| Some((w, w.spec.step_of(&run)?)));
            let waiting = match step {
                Some((flow, index)) if run.status == RunStatus::AwaitingApproval => {
                    run.step = index;
                    matches!(flow.spec.steps[index].kind, StepKind::Approve { .. })
                }
                _ => false,
            };
            let lost = run.status == RunStatus::AwaitingApproval && !waiting;
            // The times each step has run so far count toward its limit after a restart too.
            if waiting {
                for step in run.path.iter().filter(|s| s.step != StepId::default()) {
                    *self.step_counts.entry((id, step.step)).or_insert(0) += 1;
                }
            }
            if !waiting && !lost {
                reopen_step(&mut run);
            }
            self.runs.push(run);
            if lost {
                self.finish(id, RunStatus::Failed, "the step it was waiting on was removed");
            } else if !waiting {
                self.finish(id, RunStatus::Failed, "Rtveli closed in the middle of a step");
            }
        }
        Ok(())
    }

    /// Post a message; its id, or `None` (logged) if it couldn't be stored.
    fn post(&mut self, channel: ChannelId, author: Author, body: MessageBody) -> Option<rtveli_model::MessageId> {
        let conversation = self.conversations.get_mut(&channel)?;
        match conversation.push(&self.store, author, body) {
            Ok(message) => Some(message.id),
            Err(e) => {
                tracing::error!(%channel, "could not store a message: {e}");
                None
            }
        }
    }
}

/// End the run's latest step with `outcome`, now, if it is still going.
fn end_step(run: &mut Run, outcome: StepOutcome) {
    if let Some(last) = run.path.last_mut().filter(|step| step.outcome.is_open()) {
        last.outcome = outcome;
        last.finished_at = Some(Timestamp::now());
    }
}

/// Give a run that stopped mid-step an open entry for the step it is on, so ending the run fails
/// that entry. Builds before one write closed a step and opened the next could stop between the
/// two, leaving the path's last step closed (Done, Approved) while the run went on: that run gets
/// a new entry for its step, starting when the last one finished, which the run's end then marks
/// failed.
fn reopen_step(run: &mut Run) {
    if run.path.last().is_some_and(|step| step.outcome.is_open()) {
        return;
    }
    let started_at = run.path.last().and_then(|step| step.finished_at).unwrap_or(run.started_at);
    run.path.push(RunStep {
        step: run.step_id,
        number: run.step + 1,
        started_at,
        finished_at: None,
        outcome: StepOutcome::Running,
    });
}

/// "goes back to" a step at or before `from` in the list, "goes on to" one after it.
fn direction(from: usize, to: usize) -> &'static str {
    if to <= from { "goes back to" } else { "goes on to" }
}

/// Give each step that isn't one of the `saved` ones but has an id the workflow used before (at
/// or below `last_id`) a fresh one above it, and point every link to it at the new id: past runs
/// may name the old id, which belonged to a step since removed. A second step sending the same
/// reused id gets none here and a fresh one from [`give_step_ids`]. Returns the new mark.
fn renumber_reused_ids(steps: &mut [Step], saved: &[Step], last_id: u32) -> u32 {
    let mut last = last_id;
    let mut renamed = std::collections::HashMap::new();
    for step in steps.iter_mut() {
        let id = step.id;
        if id == StepId::default() || id.0 > last_id || saved.iter().any(|s| s.id == id) {
            continue;
        }
        if renamed.contains_key(&id) {
            step.id = StepId::default();
            continue;
        }
        last = last.saturating_add(1);
        step.id = StepId(last);
        renamed.insert(id, step.id);
    }
    if renamed.is_empty() {
        return last;
    }
    let moved = |id: &mut StepId| {
        if let Some(&new) = renamed.get(id) {
            *id = new;
        }
    };
    for step in steps.iter_mut() {
        if let Next::Step(id) = &mut step.next {
            moved(id);
        }
        match &mut step.kind {
            StepKind::Ask { on_fail: Some(id), .. } | StepKind::Approve { on_reject: Some(id), .. } => moved(id),
            _ => {}
        }
    }
    last
}

/// Give every step without an id, or with an id an earlier step already has, a fresh one above
/// `last_id` and every id here, so ids are unique within the workflow and steps that had one keep
/// it across edits.
fn give_step_ids(steps: &mut [Step], last_id: u32) {
    let mut taken: std::collections::HashSet<StepId> = steps.iter().map(|s| s.id).collect();
    let mut seen = std::collections::HashSet::new();
    let mut last = steps.iter().map(|s| s.id.0).max().unwrap_or(0).max(last_id);
    for step in steps {
        if step.id == StepId::default() || !seen.insert(step.id) {
            // Past the largest id, or, if a client sent the largest there is, the lowest free one.
            let fresh =
                last.checked_add(1).unwrap_or_else(|| (1..).find(|n| !taken.contains(&StepId(*n))).unwrap_or(0));
            last = last.max(fresh);
            step.id = StepId(fresh);
            taken.insert(step.id);
            seen.insert(step.id);
        }
    }
}
