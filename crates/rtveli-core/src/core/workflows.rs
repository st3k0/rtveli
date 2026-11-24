//! Workflows: saved steps that run in a channel, by hand or on a schedule, with approval gates.
//!
//! A run works through its steps in order. An `Ask` step posts the step in the channel and queues
//! it for the agent; the step is done when that turn ends well (a failed or stopped turn fails the
//! run). An `Approve` step posts an approval card and waits, as long as it takes and across
//! restarts, for the user's answer. Runs are stored as they go.

use rtveli_model::{
    ActivityKind, AgentRef, Author, ChannelId, MessageBody, Run, RunId, RunStatus, RunTrigger, Step, StepId, StepKind,
    Timestamp, Workflow, WorkflowId, WorkflowSpec,
};
use rtveli_store::StoreError;

use super::Core;
use super::turns::{SessionKey, Work};
use crate::command::CoreError;
use crate::schedule::{self, Due};

/// How many of a workflow's runs its page lists.
pub const RUN_HISTORY: usize = 20;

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
        let spec = self.checked_workflow(spec)?;
        let workflow = self.store.create_workflow(&spec)?;
        // Nothing is due from before it existed.
        self.store.set_last_fired(workflow.id, Timestamp::now())?;
        tracing::info!(workflow = %workflow.id, name = workflow.name(), "workflow created");
        let id = workflow.id;
        self.workflows.push(workflow);
        Ok(id)
    }

    pub(super) fn update_workflow(&mut self, id: WorkflowId, spec: &WorkflowSpec) -> Result<(), CoreError> {
        let spec = self.checked_workflow(spec)?;
        let before = self.workflow(id).ok_or(StoreError::NoSuchWorkflow(id))?.spec.clone();
        let updated = self.store.update_workflow(id, &spec)?;
        if before.schedule != spec.schedule || (!before.enabled && spec.enabled) {
            // A new or resumed schedule starts from now, not from times already past.
            self.store.set_last_fired(id, Timestamp::now())?;
        }
        if let Some(workflow) = self.workflows.iter_mut().find(|w| w.id == id) {
            *workflow = updated;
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

    /// Validate and tidy a workflow: its channel exists and every agent it asks is in it.
    fn checked_workflow(&self, spec: &WorkflowSpec) -> Result<WorkflowSpec, CoreError> {
        let mut spec = spec.clone();
        spec.name = spec.name.trim().to_string();
        for step in &mut spec.steps {
            match &mut step.kind {
                StepKind::Ask { text, .. } | StepKind::Approve { text } => *text = text.trim().to_string(),
            }
        }
        give_step_ids(&mut spec.steps);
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
        self.advance(id);
        Ok(id)
    }

    /// Run the step the run is on, or finish when there are none left.
    fn advance(&mut self, run_id: RunId) {
        let Some(run) = self.runs.iter().find(|r| r.id == run_id).cloned() else { return };
        let Some(flow) = self.workflow(run.workflow).cloned() else {
            return self.finish(run_id, RunStatus::Failed, "the workflow is gone");
        };
        let channel = flow.spec.channel;
        let Some(step) = flow.spec.steps.get(run.step).cloned() else {
            return self.finish(run_id, RunStatus::Done, "");
        };
        let number = run.step + 1;
        let status = match step.kind {
            StepKind::Ask { agent, text } => {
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
                let work = Work::Workflow { id, run: run_id, workflow: flow.name().to_string(), text };
                self.queue.push_back(key, work);
                self.start_next(key);
                RunStatus::Running
            }
            StepKind::Approve { text } => {
                let body =
                    MessageBody::Approval { workflow: flow.name().to_string(), run: run_id, text, approved: None };
                if self.post(channel, Author::System, body).is_none() {
                    return self.finish(run_id, RunStatus::Failed, "its approval could not be saved");
                }
                RunStatus::AwaitingApproval
            }
        };
        self.update_run(run_id, |run| run.status = status);
    }

    /// The agent's turn for the run's current step ended: on to the next step, or fail the run.
    pub(super) fn step_done(&mut self, run_id: RunId, ok: bool, why: &str) {
        let Some(run) = self.runs.iter().find(|r| r.id == run_id) else { return };
        if run.status != RunStatus::Running {
            return;
        }
        if !ok {
            let number = run.step + 1;
            return self.finish(run_id, RunStatus::Failed, &format!("step {number} didn't finish: {why}"));
        }
        self.update_run(run_id, |run| run.step += 1);
        self.advance(run_id);
    }

    /// The user approved or rejected the step the run waits on.
    pub(super) fn answer_approval(&mut self, run_id: RunId, approve: bool) -> Result<(), CoreError> {
        let run = self.runs.iter().find(|r| r.id == run_id).cloned().ok_or(CoreError::NoSuchRun)?;
        if run.status != RunStatus::AwaitingApproval {
            return Err(CoreError::NoSuchRun);
        }
        let channel = self.workflow(run.workflow).map(|w| w.spec.channel);
        let name = self.workflow(run.workflow).map_or_else(String::new, |w| w.name().to_string());
        let verb = if approve { "Approved" } else { "Rejected" };
        self.log(ActivityKind::Approval, format!("{verb} step {} of \u{201c}{name}\u{201d}", run.step + 1));
        if let Some(conversation) = channel.and_then(|c| self.conversations.get_mut(&c)) {
            conversation.edit_last(
                |body| matches!(body, MessageBody::Approval { run, approved: None, .. } if *run == run_id),
                |body| {
                    if let MessageBody::Approval { approved, .. } = body {
                        *approved = Some(approve);
                    }
                },
            );
        }
        if approve {
            self.update_run(run_id, |run| {
                run.step += 1;
                run.status = RunStatus::Running;
            });
            self.advance(run_id);
        } else {
            self.finish(run_id, RunStatus::Rejected, "");
        }
        self.flush();
        Ok(())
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
        self.last_runs.insert(run.workflow, run);
    }

    fn update_run(&mut self, run_id: RunId, change: impl FnOnce(&mut Run)) {
        let Some(run) = self.runs.iter_mut().find(|r| r.id == run_id) else { return };
        change(run);
        if let Err(e) = self.store.update_run(run) {
            tracing::error!(run = %run_id, "could not store a run: {e}");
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

    /// Runs found in the store at start: those waiting for approval keep waiting; those that were
    /// mid-step lost their agent's session and stop, saying so.
    pub(super) fn restore_runs(&mut self) -> Result<(), StoreError> {
        for workflow in &self.workflows {
            if let Some(run) = self.store.latest_run(workflow.id)? {
                self.last_runs.insert(workflow.id, run);
            }
        }
        for run in self.store.active_runs()? {
            let waiting = run.status == RunStatus::AwaitingApproval;
            let id = run.id;
            self.runs.push(run);
            if !waiting {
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

/// Give every step without an id, or with an id an earlier step already has, a fresh one, so ids
/// are unique within the workflow and steps that had one keep it across edits.
fn give_step_ids(steps: &mut [Step]) {
    let mut taken: std::collections::HashSet<StepId> = steps.iter().map(|s| s.id).collect();
    let mut seen = std::collections::HashSet::new();
    let mut last = steps.iter().map(|s| s.id.0).max().unwrap_or(0);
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
