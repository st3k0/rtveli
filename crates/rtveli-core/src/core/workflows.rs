//! Workflows: saved steps that run in a channel, by hand, on a schedule or from a trigger
//! ([`super::triggers`]), with approval gates.
//!
//! A run starts at the first step and goes on by each step's `next`. An `Ask` step posts the step
//! in the channel and queues it for the agent; the step is done when that turn ends well (a failed
//! or stopped turn goes to the step's `on_fail`, or fails the run). An `Approve` step posts an
//! approval card and waits, as long as it takes and across restarts, for the user's answer (a
//! rejection goes to `on_reject`, or ends the run). A `Decide` step asks an agent like an `Ask`,
//! and the first word of its turn's first reply that starts with yes or no picks the way: yes by
//! `next`, no by `on_no` (or the run stops).
//! A `Wait` step keeps the run running with a `resume_at`, which [`Core::poll`] goes on from, across
//! restarts too. A `Post` step posts a notice and goes on at once.
//!
//! A `Split` runs two to four lines of steps at once, which meet at a `Join`: see
//! [`super::workflow_runs`], which takes runs from step to step.
//!
//! A run follows its steps by id, so editing the workflow mid-run keeps it on the same steps;
//! removing one it is on, changing its kind, or changing the lines of a Run at once it is inside
//! stops the run. Branches can loop, so a step runs
//! at most [`MAX_STEP_RUNS`](super::workflow_runs::MAX_STEP_RUNS) times in one run. Runs are stored as they go, with their path: every
//! step they went through and how it went.

use rtveli_model::{
    Author, ChannelId, MessageBody, Next, Run, RunId, RunStatus, RunTrigger, Step, StepId, StepKind, Thread,
    ThreadStatus, Timestamp, Trigger, TriggerEvent, Workflow, WorkflowId, WorkflowSpec,
};
use rtveli_store::StoreError;

use super::Core;
use super::workflow_runs::reopen_step;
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
        schedule::next_after(workflow.spec.schedule()?, since.max(Timestamp::now()), &self.tz)
    }

    /// A time as the user reads it, in the schedules' time zone: "Mon 9 Nov 09:00".
    pub fn local_time(&self, at: Timestamp) -> String {
        crate::workspace::time_in(at, &self.tz)
    }

    // Changing

    /// Save a new workflow. Returns it, and the token of its webhook address if it starts from
    /// one (shown once).
    pub(super) fn create_workflow(&mut self, spec: &WorkflowSpec) -> Result<(WorkflowId, Option<String>), CoreError> {
        let mut spec = self.checked_workflow(spec, &[], 0)?;
        if spec.trigger == Some(Trigger::Unknown) {
            spec.trigger = None;
        }
        let workflow = self.store.create_workflow(&spec)?;
        // Nothing is due from before it existed.
        self.store.set_last_fired(workflow.id, Timestamp::now())?;
        tracing::info!(workflow = %workflow.id, name = workflow.name(), "workflow created");
        let id = workflow.id;
        self.workflows.push(workflow);
        let token = self.trigger_changed(id, None, Some(&spec))?;
        Ok((id, token))
    }

    /// Save a workflow's changes. Returns the token of a webhook address made because it now
    /// starts from one (shown once).
    pub(super) fn update_workflow(&mut self, id: WorkflowId, spec: &WorkflowSpec) -> Result<Option<String>, CoreError> {
        let before = self.workflow(id).ok_or(StoreError::NoSuchWorkflow(id))?.spec.clone();
        // A new step never takes the id of a step removed since, which a run may still name.
        let last_id = self.store.last_step_id(id)?;
        let mut spec = self.checked_workflow(spec, &before.steps, last_id)?;
        if spec.trigger == Some(Trigger::Unknown) {
            // A client that doesn't know the trigger keeps it as it is, unless it's a schedule,
            // which every client shows: sending none then means none.
            spec.trigger = before.trigger.clone().filter(|t| t.schedule().is_none());
        }
        let updated = self.store.update_workflow(id, &spec)?;
        if before.schedule() != spec.schedule() || (!before.enabled && spec.enabled) {
            // A new or resumed schedule starts from now, not from times already past.
            self.store.set_last_fired(id, Timestamp::now())?;
        }
        let after = updated.spec.clone();
        if let Some(workflow) = self.workflows.iter_mut().find(|w| w.id == id) {
            *workflow = updated;
        }
        let token = self.trigger_changed(id, Some(&before), Some(&after))?;
        self.carry_runs_over(id, &before, &after);
        Ok(token)
    }

    /// An active run keeps its threads' steps, which may now sit elsewhere in the list. If one
    /// is gone, or no longer the kind its thread is doing (an approval it waits on is now an
    /// ask), the run can't go on.
    fn carry_runs_over(&mut self, id: WorkflowId, before: &WorkflowSpec, after: &WorkflowSpec) {
        let (before, after) = (before.clone(), after.clone());
        let Some(run) = self.runs.iter().find(|r| r.workflow == id).cloned() else { return };
        let kind =
            |spec: &WorkflowSpec, t: &Thread| spec.thread_step(t).map(|i| std::mem::discriminant(&spec.steps[i].kind));
        let wait = |spec: &WorkflowSpec, t: &Thread| match spec.thread_step(t).map(|i| &spec.steps[i].kind) {
            Some(StepKind::Wait { wait }) => Some(*wait),
            _ => None,
        };
        let mut moved = Vec::new();
        for thread in &run.threads {
            let Some(index) = after.thread_step(thread) else {
                self.finish_from(run.id, thread.id, RunStatus::Cancelled, "the step it was on was removed");
                return;
            };
            if kind(&before, thread) != kind(&after, thread) {
                self.finish_from(run.id, thread.id, RunStatus::Cancelled, "the step it was on was changed");
                return;
            }
            // A wait it is in the middle of now counts from when the step started; a time
            // already past goes on at the next poll.
            let retimed = match (thread.resume_at, wait(&before, thread), wait(&after, thread)) {
                (Some(_), Some(old), Some(new)) if old != new => {
                    let open = run.path.iter().rev().find(|s| s.thread == thread.id).filter(|s| s.outcome.is_open());
                    self.wait_ends(new, open.map_or(run.started_at, |s| s.started_at))
                }
                _ => None,
            };
            if index != thread.step || retimed.is_some() {
                moved.push((thread.id, index, retimed));
            }
        }
        if lines_changed(&before, &after, &run) {
            self.finish(run.id, RunStatus::Cancelled, "the steps it was running at once were changed");
            return;
        }
        if !moved.is_empty() {
            self.update_run(run.id, |run| {
                for (id, index, retimed) in moved {
                    if let Some(thread) = run.threads.iter_mut().find(|t| t.id == id) {
                        thread.step = index;
                        thread.resume_at = retimed.or(thread.resume_at);
                    }
                }
            });
        }
    }

    pub(super) fn delete_workflow(&mut self, id: WorkflowId) -> Result<(), CoreError> {
        if let Some(run) = self.active_run(id).map(|r| r.id) {
            self.finish(run, RunStatus::Cancelled, "the workflow was deleted");
        }
        let before = self.workflow(id).map(|w| w.spec.clone());
        self.store.delete_workflow(id)?;
        self.workflows.retain(|w| w.id != id);
        self.last_runs.remove(&id);
        self.trigger_changed(id, before.as_ref(), None)?;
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
                StepKind::Ask { text, .. }
                | StepKind::Approve { text, .. }
                | StepKind::Decide { question: text, .. }
                | StepKind::Post { text } => *text = text.trim().to_string(),
                StepKind::Wait { .. } | StepKind::Split { .. } | StepKind::Join {} => {}
            }
        }
        let last_id = renumber_reused_ids(&mut spec.steps, saved, last_id);
        give_step_ids(&mut spec.steps, last_id);
        spec.put_in_order();
        match &mut spec.trigger {
            Some(Trigger::Schedule(schedule)) => {
                schedule.days.sort();
                schedule.days.dedup();
            }
            Some(Trigger::GitHub { repo, label, .. }) => {
                *repo = repo.trim().trim_end_matches('/').to_string();
                *label = label.as_deref().map(str::trim).filter(|l| !l.is_empty()).map(String::from);
            }
            Some(Trigger::Webhook {} | Trigger::Unknown) | None => {}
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

    /// Start a run now, with what started it from its trigger, if that did, at its first step or
    /// at `from_step`. One run per workflow at a time.
    pub(super) fn start_run(
        &mut self,
        workflow: WorkflowId,
        trigger: RunTrigger,
        event: Option<TriggerEvent>,
        from_step: Option<StepId>,
    ) -> Result<RunId, CoreError> {
        let flow = self.workflow(workflow).cloned().ok_or(StoreError::NoSuchWorkflow(workflow))?;
        if self.active_run(workflow).is_some() {
            return Err(CoreError::WorkflowBusy { name: flow.name().to_string() });
        }
        let (index, thread) = match from_step {
            Some(step) => start_at(&flow.spec, step)?,
            None => (0, 0),
        };
        let run = self.store.create_run(workflow, trigger, event.as_ref(), from_step)?;
        let summary = event.as_ref().map(|e| e.summary.as_str()).filter(|s| !s.is_empty());
        let how = match (trigger, summary) {
            (RunTrigger::Schedule, _) => "on schedule".to_string(),
            (RunTrigger::Manual, _) => "by hand".to_string(),
            (RunTrigger::GitHub, Some(summary)) => format!("by GitHub: {summary}"),
            (RunTrigger::GitHub, None) => "by GitHub".to_string(),
            (RunTrigger::Webhook, Some(summary)) => format!("by a webhook: {summary}"),
            (RunTrigger::Webhook, None) => "by a webhook".to_string(),
            (RunTrigger::Unknown, _) => "by a way this version doesn't know".to_string(),
        };
        let at = if from_step.is_some() { format!(" at step {}", index + 1) } else { String::new() };
        tracing::info!(workflow = %workflow, run = %run.id, how, at, "workflow run started");
        self.note(flow.spec.channel, format!("Workflow \u{201c}{}\u{201d} started {how}{at}.", flow.name()));
        let id = run.id;
        let step_id = flow.spec.steps.get(index).map_or_else(StepId::default, |s| s.id);
        let first = Thread { id: thread, step_id, step: index, status: ThreadStatus::Running, resume_at: None };
        self.runs.push(Run { threads: vec![first], ..run });
        self.advance(id, thread, index, None);
        Ok(id)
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

    // Schedules

    /// Start every scheduled workflow that is due at `now`. [`Core::poll`] calls this with the
    /// clock; tests call it with any time. Returns whether anything started.
    pub fn run_due_workflows(&mut self, now: Timestamp) -> bool {
        let mut started = false;
        let scheduled: Vec<Workflow> =
            self.workflows.iter().filter(|w| w.spec.enabled && w.spec.schedule().is_some()).cloned().collect();
        for flow in scheduled {
            let Some(schedule) = flow.spec.schedule() else { continue };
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
                    match self.start_run(flow.id, RunTrigger::Schedule, None, None) {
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

    /// Runs found in the store at start: those whose every thread waits for approval, on a
    /// Wait step (going on at the next poll if its time passed while closed), or at its Wait for
    /// all keep waiting, with the times each step has run counted from their paths; those with a
    /// thread that was mid-step lost its agent's session and stop, saying so. A run saved before
    /// steps could run at once is on one thread.
    pub(super) fn restore_runs(&mut self) -> Result<(), StoreError> {
        for workflow in &self.workflows {
            if let Some(run) = self.store.latest_run(workflow.id)? {
                self.last_runs.insert(workflow.id, run);
            }
        }
        for mut run in self.store.active_runs()? {
            let id = run.id;
            run.threads = run.live_threads();
            let spec = self.workflow(run.workflow).map(|w| w.spec.clone());
            let (mut cut_short, mut lost) = (None, None);
            for thread in &mut run.threads {
                let was_waiting = thread.status != ThreadStatus::Running || thread.resume_at.is_some();
                let index = spec.as_ref().and_then(|spec| Some((spec, spec.thread_step(thread)?)));
                let waiting = match index {
                    Some((spec, index)) if was_waiting => {
                        thread.step = index;
                        match spec.steps[index].kind {
                            StepKind::Approve { .. } => thread.status == ThreadStatus::AwaitingApproval,
                            StepKind::Wait { .. } => thread.resume_at.is_some(),
                            StepKind::Join {} => thread.status == ThreadStatus::Arrived,
                            _ => false,
                        }
                    }
                    _ => false,
                };
                if !was_waiting {
                    cut_short = cut_short.or(Some(thread.clone()));
                } else if !waiting {
                    lost = lost.or(Some(thread.id));
                }
            }
            run.sum_up();
            if let Some(thread) = &cut_short {
                reopen_step(&mut run, thread);
            } else if lost.is_none() {
                // The times each step has run so far count toward its limit after a restart too.
                for step in run.path.iter().filter(|s| s.step != StepId::default()) {
                    *self.step_counts.entry((id, step.step)).or_insert(0) += 1;
                }
            }
            self.runs.push(run);
            if let Some(thread) = cut_short {
                self.finish_from(id, thread.id, RunStatus::Failed, "Rtveli closed in the middle of a step");
            } else if let Some(thread) = lost {
                self.finish_from(id, thread, RunStatus::Failed, "the step it was waiting on was removed");
            }
        }
        Ok(())
    }

    /// Post a message; its id, or `None` (logged) if it couldn't be stored.
    pub(super) fn post(
        &mut self,
        channel: ChannelId,
        author: Author,
        body: MessageBody,
    ) -> Option<rtveli_model::MessageId> {
        let conversation = self.conversations.get_mut(&(channel, None))?;
        match conversation.push(&self.store, author, body) {
            Ok(message) => Some(message.id),
            Err(e) => {
                tracing::error!(%channel, "could not store a message: {e}");
                None
            }
        }
    }
}

/// Where a run started at `step` begins: the step's place in the list, and its thread, which is
/// the line's (1 to 4) when the step is on one line of a Run at once, so only that line runs and
/// its Wait for all goes on once it arrives. A Wait for all, or a step nothing leads to, is no
/// place to start.
fn start_at(spec: &WorkflowSpec, step: StepId) -> Result<(usize, u32), CoreError> {
    let index = spec.step_index(step).ok_or(CoreError::NoSuchStep)?;
    if matches!(spec.steps[index].kind, StepKind::Join {}) {
        return Err(CoreError::StartAtJoin);
    }
    if !spec.numbered().contains(&index) {
        return Err(CoreError::StartUnconnected { number: index + 1 });
    }
    let splits = (0..spec.steps.len()).filter(|&i| matches!(spec.steps[i].kind, StepKind::Split { .. }));
    let line = splits
        .flat_map(|split| (0..spec.lines_of(split).len()).map(move |line| (split, line)))
        .find(|&(split, line)| spec.line_steps(split, line).contains(&index))
        .map(|(_, line)| line);
    // Threads number lines from 1, as `split` does; there are at most four.
    let thread = line.map_or(0, |line| line as u32 + 1);
    Ok((index, thread))
}

/// Whether an edit changed the Run at once `run` is inside: its Split or Join removed or no
/// longer one, its lines added, removed or reordered, or a thread's step moved out of its line.
/// The run's threads are its lines, by number, so it can't carry on with others.
fn lines_changed(before: &WorkflowSpec, after: &WorkflowSpec, run: &Run) -> bool {
    if run.threads.iter().all(|t| t.id == 0) {
        return false;
    }
    let split_at = |spec: &WorkflowSpec, id: StepId| {
        spec.step_index(id).filter(|&i| matches!(spec.steps[i].kind, StepKind::Split { .. }))
    };
    // The run is inside the Split it last went through before its lines started; a run started
    // on one line never went through it, so it's inside the Split that line belongs to.
    let Some((split, old)) = run
        .path
        .iter()
        .rev()
        .filter(|s| s.thread == 0)
        .find_map(|s| Some((s.step, split_at(before, s.step)?)))
        .or_else(|| split_of_start(before, run))
    else {
        return false;
    };
    let Some(new) = split_at(after, split) else { return true };
    let ids = |spec: &WorkflowSpec, places: Vec<Option<usize>>| -> Vec<Option<StepId>> {
        places.into_iter().map(|p| p.map(|i| spec.steps[i].id)).collect()
    };
    let join = |spec: &WorkflowSpec, at: usize| spec.join_of(at).map(|i| spec.steps[i].id);
    if ids(before, before.lines_of(old)) != ids(after, after.lines_of(new)) || join(before, old) != join(after, new) {
        return true;
    }
    run.threads.iter().filter(|t| t.status != ThreadStatus::Arrived).any(|t| {
        match ((t.id as usize).checked_sub(1), after.thread_step(t)) {
            (Some(line), Some(at)) => !after.line_steps(new, line).contains(&at),
            _ => true,
        }
    })
}

/// For a run started on one line, the Split that line belongs to, by id and place: the one
/// whose line by the thread's number holds the step the thread is on now.
fn split_of_start(spec: &WorkflowSpec, run: &Run) -> Option<(StepId, usize)> {
    run.from_step?;
    let thread = run.threads.iter().find(|t| t.id != 0 && t.status != ThreadStatus::Arrived)?;
    let (at, line) = (spec.thread_step(thread)?, (thread.id as usize).checked_sub(1)?);
    (0..spec.steps.len())
        .filter(|&i| matches!(spec.steps[i].kind, StepKind::Split { .. }))
        .find(|&i| line < spec.lines_of(i).len() && spec.line_steps(i, line).contains(&at))
        .map(|i| (spec.steps[i].id, i))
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
            StepKind::Ask { on_fail: Some(id), .. }
            | StepKind::Approve { on_reject: Some(id), .. }
            | StepKind::Decide { on_no: Some(id), .. } => moved(id),
            StepKind::Split { also } => also.iter_mut().for_each(moved),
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
