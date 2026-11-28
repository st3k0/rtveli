use rtveli_model::{
    ChannelId, Point, Run, RunId, RunStatus, RunStep, RunTrigger, Schedule, Step, StepId, StepOutcome, Thread,
    Timestamp, Trigger, TriggerEvent, Workflow, WorkflowId, WorkflowSpec,
};
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::{Result, Store, StoreError};

/// The parts of a workflow kept as JSON: nothing queries inside them.
#[derive(Serialize, Deserialize)]
struct Definition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trigger: Option<Trigger>,
    /// Definitions saved before triggers kept only a schedule; it reads as the trigger.
    #[serde(default, skip_serializing)]
    schedule: Option<Schedule>,
    steps: Vec<Step>,
    enabled: bool,
    // Older definitions were saved before the Start card could be placed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start_at: Option<Point>,
    /// The highest step id the workflow has ever used, so a removed step's id, which past runs
    /// may still name, never goes to a new step. 0 in definitions saved before it was kept.
    #[serde(default)]
    last_step_id: u32,
}

const RUN_COLUMNS: &str =
    "id, workflow_id, trigger, status, step, started_at, finished_at, step_id, resume_at, threads, event, from_step";

impl Store {
    /// Every workflow, in the order they were created.
    pub fn workflows(&self) -> Result<Vec<Workflow>> {
        let mut stmt =
            self.conn.prepare_cached("SELECT id, name, channel_id, definition FROM workflows ORDER BY id")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?))
        })?;
        rows.map(|row| {
            let (id, name, channel, definition) = row?;
            let definition: Definition = serde_json::from_str(&definition)?;
            Ok(Workflow {
                id: WorkflowId(id),
                spec: WorkflowSpec {
                    name,
                    channel: ChannelId(channel),
                    trigger: definition.trigger.or(definition.schedule.map(Trigger::Schedule)),
                    steps: definition.steps,
                    enabled: definition.enabled,
                    start_at: definition.start_at,
                },
            })
        })
        .collect()
    }

    pub fn create_workflow(&self, spec: &WorkflowSpec) -> Result<Workflow> {
        let now = Timestamp::now().0;
        self.conn
            .prepare_cached(
                "INSERT INTO workflows (name, channel_id, definition, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
            )?
            .execute(params![spec.name, spec.channel.0, definition_json(spec, 0)?, now])
            .map_err(|e| match e.sqlite_error_code() {
                Some(rusqlite::ErrorCode::ConstraintViolation) => StoreError::NoSuchChannel(spec.channel),
                _ => e.into(),
            })?;
        Ok(Workflow { id: WorkflowId(self.conn.last_insert_rowid()), spec: spec.clone() })
    }

    /// Save the workflow's new name, channel and definition. Its mark of step ids ever used only
    /// goes up.
    pub fn update_workflow(&self, id: WorkflowId, spec: &WorkflowSpec) -> Result<Workflow> {
        let (stored, _) = self.stored_definition(id)?;
        let changed = self
            .conn
            .prepare_cached(
                "UPDATE workflows SET name = ?2, channel_id = ?3, definition = ?4, updated_at = ?5 WHERE id = ?1",
            )?
            .execute(params![
                id.0,
                spec.name,
                spec.channel.0,
                definition_json(spec, stored.last_step_id)?,
                Timestamp::now().0
            ])?;
        if changed == 0 {
            return Err(StoreError::NoSuchWorkflow(id));
        }
        Ok(Workflow { id, spec: spec.clone() })
    }

    /// The highest step id the workflow has ever used: in its steps, in its stored mark, as the
    /// step one of its runs is on or ended at, or anywhere in a run's path. Stored as its mark when that is higher, so
    /// the mark covers ids from before it was kept.
    pub fn last_step_id(&self, id: WorkflowId) -> Result<u32> {
        let (mut definition, runs) = self.stored_definition(id)?;
        let mark = definition.steps.iter().map(|s| s.id.0).chain([definition.last_step_id, runs]).max().unwrap_or(0);
        if mark > definition.last_step_id {
            definition.last_step_id = mark;
            self.conn
                .prepare_cached("UPDATE workflows SET definition = ?2 WHERE id = ?1")?
                .execute(params![id.0, serde_json::to_string(&definition)?])?;
        }
        Ok(mark)
    }

    /// The workflow's stored definition, and the highest step id its runs name, where they are or
    /// anywhere on their paths (0 if none).
    fn stored_definition(&self, id: WorkflowId) -> Result<(Definition, u32)> {
        let (definition, runs): (String, u32) = self
            .conn
            .prepare_cached(
                "SELECT definition, MAX( \
                     (SELECT COALESCE(MAX(step_id), 0) FROM workflow_runs WHERE workflow_id = ?1), \
                     (SELECT COALESCE(MAX(s.step_id), 0) FROM workflow_run_steps s \
                      JOIN workflow_runs r ON r.id = s.run_id WHERE r.workflow_id = ?1)) \
                 FROM workflows WHERE id = ?1",
            )?
            .query_row([id.0], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .ok_or(StoreError::NoSuchWorkflow(id))?;
        Ok((serde_json::from_str(&definition)?, runs))
    }

    /// Delete a workflow and its runs.
    pub fn delete_workflow(&self, id: WorkflowId) -> Result<()> {
        let changed = self.conn.prepare_cached("DELETE FROM workflows WHERE id = ?1")?.execute([id.0])?;
        if changed == 0 {
            return Err(StoreError::NoSuchWorkflow(id));
        }
        Ok(())
    }

    /// When the schedule last started the workflow, if ever.
    pub fn last_fired(&self, id: WorkflowId) -> Result<Option<Timestamp>> {
        let fired: Option<Option<i64>> = self
            .conn
            .prepare_cached("SELECT last_fired FROM workflows WHERE id = ?1")?
            .query_row([id.0], |r| r.get(0))
            .optional()?;
        Ok(fired.ok_or(StoreError::NoSuchWorkflow(id))?.map(Timestamp))
    }

    pub fn set_last_fired(&self, id: WorkflowId, at: Timestamp) -> Result<()> {
        self.conn.prepare_cached("UPDATE workflows SET last_fired = ?2 WHERE id = ?1")?.execute(params![id.0, at.0])?;
        Ok(())
    }

    // Runs

    /// A new run, started by `trigger`; `event` is what started one from GitHub or a webhook, and
    /// `from_step` the step one started by hand at, if not the first.
    pub fn create_run(
        &self,
        workflow: WorkflowId,
        trigger: RunTrigger,
        event: Option<&TriggerEvent>,
        from_step: Option<StepId>,
    ) -> Result<Run> {
        let at = Timestamp::now();
        let status = RunStatus::Running;
        let event_json = event.map(serde_json::to_string).transpose()?;
        self.conn
            .prepare_cached(
                "INSERT INTO workflow_runs (workflow_id, trigger, status, step, started_at, event, from_step) \
                 VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6)",
            )?
            .execute(params![
                workflow.0,
                trigger_text(trigger),
                status.as_str(),
                at.0,
                event_json,
                from_step.map(|s| s.0)
            ])
            .map_err(|e| match e.sqlite_error_code() {
                Some(rusqlite::ErrorCode::ConstraintViolation) => StoreError::NoSuchWorkflow(workflow),
                _ => e.into(),
            })?;
        Ok(Run {
            id: RunId(self.conn.last_insert_rowid()),
            workflow,
            trigger,
            status,
            step: 0,
            step_id: StepId::default(),
            started_at: at,
            finished_at: None,
            resume_at: None,
            path: Vec::new(),
            threads: Vec::new(),
            event: event.cloned(),
            from_step,
        })
    }

    /// Write a run as it is, with its own start, status and path: a past run put in as it went,
    /// like the demo workspace's. Returns its id; the run's own `id` is ignored.
    pub fn insert_run(&mut self, run: &Run) -> Result<RunId> {
        let event_json = run.event.as_ref().map(serde_json::to_string).transpose()?;
        self.conn
            .prepare_cached(
                "INSERT INTO workflow_runs (workflow_id, trigger, status, step, started_at, event, from_step) \
                 VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6)",
            )?
            .execute(params![
                run.workflow.0,
                trigger_text(run.trigger),
                run.status.as_str(),
                run.started_at.0,
                event_json,
                run.from_step.map(|s| s.0)
            ])
            .map_err(|e| match e.sqlite_error_code() {
                Some(rusqlite::ErrorCode::ConstraintViolation) => StoreError::NoSuchWorkflow(run.workflow),
                _ => e.into(),
            })?;
        let id = RunId(self.conn.last_insert_rowid());
        self.update_run(&Run { id, ..run.clone() })?;
        Ok(id)
    }

    /// Save a run's status, step, threads, end and path, together, so the path never disagrees with the
    /// run. A path only grows, and only its last steps change, but every step is written so one
    /// missed save is caught up by the next.
    pub fn update_run(&mut self, run: &Run) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.prepare_cached(
            "UPDATE workflow_runs SET status = ?2, step = ?3, step_id = ?4, finished_at = ?5, resume_at = ?6, \
             threads = ?7 WHERE id = ?1",
        )?
        .execute(params![
            run.id.0,
            run.status.as_str(),
            run.step as i64,
            run.step_id.0,
            run.finished_at.map(|t| t.0),
            run.resume_at.map(|t| t.0),
            (!run.threads.is_empty()).then(|| serde_json::to_string(&run.threads)).transpose()?
        ])?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO workflow_run_steps
                     (run_id, seq, step_id, number, started_at, finished_at, outcome, thread)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT (run_id, seq) DO UPDATE SET
                     step_id = excluded.step_id, number = excluded.number, started_at = excluded.started_at,
                     finished_at = excluded.finished_at, outcome = excluded.outcome, thread = excluded.thread",
            )?;
            for (seq, step) in run.path.iter().enumerate() {
                stmt.execute(params![
                    run.id.0,
                    seq as i64,
                    step.step.0,
                    step.number as i64,
                    step.started_at.0,
                    step.finished_at.map(|t| t.0),
                    serde_json::to_string(&step.outcome)?,
                    step.thread
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Runs that are under way or waiting for approval.
    pub fn active_runs(&self) -> Result<Vec<Run>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {RUN_COLUMNS} FROM workflow_runs WHERE status IN ('running', 'awaiting_approval') ORDER BY id"
        ))?;
        let rows = stmt.query_map([], RunRow::read)?;
        rows.map(|row| self.with_path(row?.into_run()?)).collect()
    }

    /// The workflow's latest `limit` runs, newest first.
    pub fn runs(&self, workflow: WorkflowId, limit: usize) -> Result<Vec<Run>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {RUN_COLUMNS} FROM workflow_runs WHERE workflow_id = ?1 ORDER BY id DESC LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![workflow.0, limit as i64], RunRow::read)?;
        rows.map(|row| self.with_path(row?.into_run()?)).collect()
    }

    /// The workflow's latest run, if it has run.
    pub fn latest_run(&self, workflow: WorkflowId) -> Result<Option<Run>> {
        self.conn
            .prepare_cached(&format!(
                "SELECT {RUN_COLUMNS} FROM workflow_runs WHERE workflow_id = ?1 ORDER BY id DESC LIMIT 1"
            ))?
            .query_row([workflow.0], RunRow::read)
            .optional()?
            .map(|row| self.with_path(row.into_run()?))
            .transpose()
    }

    /// `run` with the steps it went through, in order.
    fn with_path(&self, mut run: Run) -> Result<Run> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT step_id, number, started_at, finished_at, outcome, thread FROM workflow_run_steps
             WHERE run_id = ?1 ORDER BY seq",
        )?;
        let rows = stmt.query_map([run.id.0], |r| {
            Ok((
                r.get::<_, u32>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, u32>(5)?,
            ))
        })?;
        run.path = rows
            .map(|row| {
                let (step, number, started_at, finished_at, outcome, thread) = row?;
                Ok(RunStep {
                    step: StepId(step),
                    number: usize::try_from(number).unwrap_or(0),
                    started_at: Timestamp(started_at),
                    finished_at: finished_at.map(Timestamp),
                    // An outcome that doesn't decode, from a newer build or a damaged row, is
                    // shown as unknown rather than stopping the workspace opening.
                    outcome: serde_json::from_str::<StepOutcome>(&outcome).unwrap_or(StepOutcome::Unknown),
                    thread,
                })
            })
            .collect::<Result<_>>()?;
        Ok(run)
    }
}

/// The definition to store for `spec`, its mark of step ids raised from `last_step_id` to cover
/// its steps.
fn definition_json(spec: &WorkflowSpec, last_step_id: u32) -> Result<String> {
    let definition = Definition {
        trigger: spec.trigger.clone(),
        schedule: None,
        steps: spec.steps.clone(),
        enabled: spec.enabled,
        start_at: spec.start_at,
        last_step_id: spec.steps.iter().map(|s| s.id.0).fold(last_step_id, u32::max),
    };
    Ok(serde_json::to_string(&definition)?)
}

/// The column's word: runs from GitHub or a webhook are "manual" there, and their event says
/// which (see migration 32).
fn trigger_text(trigger: RunTrigger) -> &'static str {
    match trigger {
        RunTrigger::Schedule => "schedule",
        RunTrigger::Manual | RunTrigger::GitHub | RunTrigger::Webhook | RunTrigger::Unknown => "manual",
    }
}

struct RunRow {
    id: i64,
    workflow: i64,
    trigger: String,
    status: String,
    step: i64,
    started_at: i64,
    finished_at: Option<i64>,
    step_id: u32,
    resume_at: Option<i64>,
    threads: Option<String>,
    event: Option<String>,
    from_step: Option<u32>,
}

impl RunRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<RunRow> {
        Ok(RunRow {
            id: row.get(0)?,
            workflow: row.get(1)?,
            trigger: row.get(2)?,
            status: row.get(3)?,
            step: row.get(4)?,
            started_at: row.get(5)?,
            finished_at: row.get(6)?,
            step_id: row.get(7)?,
            resume_at: row.get(8)?,
            threads: row.get(9)?,
            event: row.get(10)?,
            from_step: row.get(11)?,
        })
    }

    fn into_run(self) -> Result<Run> {
        let status = RunStatus::parse(&self.status).ok_or_else(|| {
            serde_json::Error::io(std::io::Error::other(format!("unknown run status {}", self.status)))
        })?;
        let event = self.event.as_deref().and_then(|e| read_event(self.id, e));
        let trigger = match &event {
            Some(event) => event.kind,
            None if self.trigger == "schedule" => RunTrigger::Schedule,
            None => RunTrigger::Manual,
        };
        Ok(Run {
            id: RunId(self.id),
            workflow: WorkflowId(self.workflow),
            trigger,
            status,
            step: usize::try_from(self.step).unwrap_or(0),
            step_id: StepId(self.step_id),
            started_at: Timestamp(self.started_at),
            finished_at: self.finished_at.map(Timestamp),
            resume_at: self.resume_at.map(Timestamp),
            path: Vec::new(),
            // NULL for runs saved before steps could run at once: `Run::live_threads` reads them.
            threads: self.threads.as_deref().map(|t| read_threads(self.id, t)).unwrap_or_default(),
            event,
            from_step: self.from_step.map(StepId),
        })
    }
}

/// What started a run from its trigger, or `None` when the column can't be read: the run then
/// shows as started by hand, with empty fields, rather than stopping the workspace opening.
fn read_event(run: i64, json: &str) -> Option<TriggerEvent> {
    serde_json::from_str(json)
        .map_err(|e| tracing::warn!(run, error = %e, "couldn't read what started a workflow run"))
        .ok()
}

/// A run's threads, or none when the column can't be read (damaged, or holding a thread status
/// from a newer build): the run then goes by its summary fields, as runs from before threads do,
/// rather than stopping the workspace opening.
fn read_threads(run: i64, json: &str) -> Vec<Thread> {
    serde_json::from_str(json).unwrap_or_else(|e| {
        tracing::warn!(run, error = %e, "couldn't read a workflow run's threads; going by its summary instead");
        Vec::new()
    })
}
