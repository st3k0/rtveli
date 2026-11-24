use rtveli_model::{
    ChannelId, Point, Run, RunId, RunStatus, RunTrigger, Schedule, Step, StepId, Timestamp, Workflow, WorkflowId,
    WorkflowSpec,
};
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::{Result, Store, StoreError};

/// The parts of a workflow kept as JSON: nothing queries inside them.
#[derive(Serialize, Deserialize)]
struct Definition {
    schedule: Option<Schedule>,
    steps: Vec<Step>,
    enabled: bool,
    // Older definitions were saved before the Start card could be placed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start_at: Option<Point>,
}

const RUN_COLUMNS: &str = "id, workflow_id, trigger, status, step, started_at, finished_at, step_id";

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
                    schedule: definition.schedule,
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
            .execute(params![spec.name, spec.channel.0, definition_json(spec)?, now])
            .map_err(|e| match e.sqlite_error_code() {
                Some(rusqlite::ErrorCode::ConstraintViolation) => StoreError::NoSuchChannel(spec.channel),
                _ => e.into(),
            })?;
        Ok(Workflow { id: WorkflowId(self.conn.last_insert_rowid()), spec: spec.clone() })
    }

    pub fn update_workflow(&self, id: WorkflowId, spec: &WorkflowSpec) -> Result<Workflow> {
        let changed = self
            .conn
            .prepare_cached(
                "UPDATE workflows SET name = ?2, channel_id = ?3, definition = ?4, updated_at = ?5 WHERE id = ?1",
            )?
            .execute(params![id.0, spec.name, spec.channel.0, definition_json(spec)?, Timestamp::now().0])?;
        if changed == 0 {
            return Err(StoreError::NoSuchWorkflow(id));
        }
        Ok(Workflow { id, spec: spec.clone() })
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

    pub fn create_run(&self, workflow: WorkflowId, trigger: RunTrigger) -> Result<Run> {
        let at = Timestamp::now();
        let status = RunStatus::Running;
        self.conn
            .prepare_cached(
                "INSERT INTO workflow_runs (workflow_id, trigger, status, step, started_at) VALUES (?1, ?2, ?3, 0, ?4)",
            )?
            .execute(params![workflow.0, trigger_text(trigger), status.as_str(), at.0])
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
        })
    }

    /// Save a run's status, step and end.
    pub fn update_run(&self, run: &Run) -> Result<()> {
        self.conn
            .prepare_cached(
                "UPDATE workflow_runs SET status = ?2, step = ?3, step_id = ?4, finished_at = ?5 WHERE id = ?1",
            )?
            .execute(params![
                run.id.0,
                run.status.as_str(),
                run.step as i64,
                run.step_id.0,
                run.finished_at.map(|t| t.0)
            ])?;
        Ok(())
    }

    /// Runs that are under way or waiting for approval.
    pub fn active_runs(&self) -> Result<Vec<Run>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {RUN_COLUMNS} FROM workflow_runs WHERE status IN ('running', 'awaiting_approval') ORDER BY id"
        ))?;
        let rows = stmt.query_map([], RunRow::read)?;
        rows.map(|row| row?.into_run()).collect()
    }

    /// The workflow's latest `limit` runs, newest first.
    pub fn runs(&self, workflow: WorkflowId, limit: usize) -> Result<Vec<Run>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {RUN_COLUMNS} FROM workflow_runs WHERE workflow_id = ?1 ORDER BY id DESC LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![workflow.0, limit as i64], RunRow::read)?;
        rows.map(|row| row?.into_run()).collect()
    }

    /// The workflow's latest run, if it has run.
    pub fn latest_run(&self, workflow: WorkflowId) -> Result<Option<Run>> {
        self.conn
            .prepare_cached(&format!(
                "SELECT {RUN_COLUMNS} FROM workflow_runs WHERE workflow_id = ?1 ORDER BY id DESC LIMIT 1"
            ))?
            .query_row([workflow.0], RunRow::read)
            .optional()?
            .map(RunRow::into_run)
            .transpose()
    }
}

fn definition_json(spec: &WorkflowSpec) -> Result<String> {
    let definition = Definition {
        schedule: spec.schedule.clone(),
        steps: spec.steps.clone(),
        enabled: spec.enabled,
        start_at: spec.start_at,
    };
    Ok(serde_json::to_string(&definition)?)
}

fn trigger_text(trigger: RunTrigger) -> &'static str {
    match trigger {
        RunTrigger::Schedule => "schedule",
        RunTrigger::Manual => "manual",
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
        })
    }

    fn into_run(self) -> Result<Run> {
        let status = RunStatus::parse(&self.status).ok_or_else(|| {
            serde_json::Error::io(std::io::Error::other(format!("unknown run status {}", self.status)))
        })?;
        Ok(Run {
            id: RunId(self.id),
            workflow: WorkflowId(self.workflow),
            trigger: if self.trigger == "schedule" { RunTrigger::Schedule } else { RunTrigger::Manual },
            status,
            step: usize::try_from(self.step).unwrap_or(0),
            step_id: StepId(self.step_id),
            started_at: Timestamp(self.started_at),
            finished_at: self.finished_at.map(Timestamp),
        })
    }
}
