//! Runs of a workflow: where each is, and the path it took.

use serde::{Deserialize, Serialize};

use super::{RunId, StepId, TriggerEvent, WorkflowId};
use crate::Timestamp;

/// One run of a workflow.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub id: RunId,
    pub workflow: WorkflowId,
    pub trigger: RunTrigger,
    pub status: RunStatus,
    /// Where the step running or waiting now (or the last one, once the run is over) is in the
    /// list, for showing "at step 2".
    pub step: usize,
    /// That step's id, which the run follows when the workflow is edited. 0 for runs saved before
    /// steps had ids: they go by `step`.
    #[serde(default)]
    pub step_id: StepId,
    pub started_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    /// When a run on a Wait step goes on; `None` when it isn't waiting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_at: Option<Timestamp>,
    /// Every step the run has gone through, in the order they started, a step once each time it
    /// ran. Empty for runs from before paths were kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<RunStep>,
    /// Where the run is: one thread, or one per line while steps run at once. `step`, `step_id`,
    /// `status` and `resume_at` above sum them up, for clients that show one place. Empty once
    /// the run is over, and in runs saved before steps could run at once: [`Run::live_threads`]
    /// reads those as one thread.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub threads: Vec<Thread>,
    /// What started a run from GitHub or a webhook: a summary and the fields its steps read
    /// (`{{trigger.title}}`). `None` for a run by hand or on schedule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<TriggerEvent>,
    /// The step a run started by hand at, when someone started it there rather than at the
    /// first. Its number then is the first step in `path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_step: Option<StepId>,
}

/// One line of a run: where it is and what it waits for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    /// 0 outside a Run at once; 1 to 4 for its first to fourth line ([`line_letter`]).
    pub id: u32,
    /// The step it is on, by id, and its place in the list, as a run's `step_id` and `step`.
    pub step_id: StepId,
    pub step: usize,
    pub status: ThreadStatus,
    /// When a thread on a Wait step goes on; `None` when it isn't waiting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_at: Option<Timestamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadStatus {
    /// On a step: an agent working, a message posting, or a Wait step waiting for its time.
    Running,
    AwaitingApproval,
    /// At its Wait for all, waiting for the other lines.
    Arrived,
}

impl Run {
    /// Its threads; for an active run saved before steps could run at once, one thread made from
    /// its `step`, `step_id`, `status` and `resume_at`.
    pub fn live_threads(&self) -> Vec<Thread> {
        if !self.threads.is_empty() || !self.status.is_active() {
            return self.threads.clone();
        }
        let status = match self.status {
            RunStatus::AwaitingApproval => ThreadStatus::AwaitingApproval,
            _ => ThreadStatus::Running,
        };
        vec![Thread { id: 0, step_id: self.step_id, step: self.step, status, resume_at: self.resume_at }]
    }

    /// Whether an approval waits for you: any live thread awaiting one, even while other lines
    /// work. `status` says `AwaitingApproval` only when every line waits.
    pub fn awaits_approval(&self) -> bool {
        self.status.is_active() && self.live_threads().iter().any(|t| t.status == ThreadStatus::AwaitingApproval)
    }

    /// Set `step`, `step_id`, `status` and `resume_at` from the threads: the first that hasn't
    /// arrived at its Wait for all (the first, if all have) gives its place, and the run awaits
    /// approval when every thread that hasn't arrived does. A run that is over keeps them.
    pub fn sum_up(&mut self) {
        if !self.status.is_active() {
            return;
        }
        let going = || self.threads.iter().filter(|t| t.status != ThreadStatus::Arrived);
        let Some(first) = going().next().or(self.threads.first()) else { return };
        let awaiting = going().next().is_some() && going().all(|t| t.status == ThreadStatus::AwaitingApproval);
        let (step, step_id, resume_at) = (first.step, first.step_id, first.resume_at);
        self.status = if awaiting { RunStatus::AwaitingApproval } else { RunStatus::Running };
        self.step = step;
        self.step_id = step_id;
        self.resume_at = resume_at;
    }
}

/// One time a run went through a step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunStep {
    pub step: StepId,
    /// The step's place in the list when it ran, from 1, so "step 3" stays true after edits.
    pub number: usize,
    pub started_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    pub outcome: StepOutcome,
    /// The thread that went through it ([`Thread::id`]): 0 outside a Run at once.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub thread: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// How a run's time on one step went.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StepOutcome {
    /// An agent is working on the step.
    Running,
    /// An approval is waiting for the user, or a Wait step for its time.
    Waiting,
    /// The agent finished the step, the wait is over, or the message was posted.
    Done,
    /// The agent answered a Decide step's question.
    Decided {
        yes: bool,
    },
    Approved,
    Rejected {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    Failed {
        why: String,
    },
    /// The run was stopped, or the step was removed or changed, while it was on the step.
    Stopped,
    /// An outcome this build doesn't know, from a newer one, so a path from a newer build still
    /// loads rather than stopping the workspace opening.
    #[serde(other)]
    Unknown,
}

impl StepOutcome {
    /// Whether the step is still going: an agent working on it, or an approval waiting.
    pub fn is_open(&self) -> bool {
        matches!(self, StepOutcome::Running | StepOutcome::Waiting)
    }
}

/// How a run started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunTrigger {
    Schedule,
    Manual,
    /// A new issue or pull request its GitHub trigger saw.
    #[serde(rename = "github")]
    GitHub,
    /// A delivery to its webhook.
    Webhook,
    /// A way of starting from a newer build, shown plainly.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Running,
    AwaitingApproval,
    Done,
    Rejected,
    Failed,
    Cancelled,
}

impl RunStatus {
    pub fn is_active(self) -> bool {
        matches!(self, RunStatus::Running | RunStatus::AwaitingApproval)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            RunStatus::Running => "running",
            RunStatus::AwaitingApproval => "awaiting_approval",
            RunStatus::Done => "done",
            RunStatus::Rejected => "rejected",
            RunStatus::Failed => "failed",
            RunStatus::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<RunStatus> {
        [
            RunStatus::Running,
            RunStatus::AwaitingApproval,
            RunStatus::Done,
            RunStatus::Rejected,
            RunStatus::Failed,
            RunStatus::Cancelled,
        ]
        .into_iter()
        .find(|status| status.as_str() == s)
    }
}
