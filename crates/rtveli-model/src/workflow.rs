use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{AgentId, ChannelId, Timestamp};

/// The longest workflow name we accept.
pub const MAX_WORKFLOW_NAME_LEN: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WorkflowId(pub i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RunId(pub i64);

impl fmt::Display for WorkflowId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "workflow#{}", self.0)
    }
}

impl fmt::Display for RunId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "run#{}", self.0)
    }
}

/// A saved process that runs in one channel: steps for agents, with approval gates between them,
/// started by hand or on a schedule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workflow {
    pub id: WorkflowId,
    #[serde(flatten)]
    pub spec: WorkflowSpec,
}

impl Workflow {
    pub fn name(&self) -> &str {
        &self.spec.name
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowSpec {
    pub name: String,
    /// Where it runs: steps are posted, and agents work, here.
    pub channel: ChannelId,
    /// When it runs by itself; `None` runs only when started by hand.
    pub schedule: Option<Schedule>,
    pub steps: Vec<Step>,
    /// A paused workflow keeps its schedule but doesn't run on it.
    pub enabled: bool,
}

/// Some days of the week at a time of day, in the computer's local time zone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    /// The days it runs; empty means every day.
    pub days: Vec<Weekday>,
    pub hour: u8,
    pub minute: u8,
}

impl Schedule {
    /// "Mondays at 09:00", "Every day at 18:30", "Mon, Wed, Fri at 08:15".
    pub fn describe(&self) -> String {
        let at = format!("{:02}:{:02}", self.hour, self.minute);
        let mut days = self.days.clone();
        days.sort();
        days.dedup();
        match days.as_slice() {
            [] => format!("Every day at {at}"),
            [day] => format!("{}s at {at}", day.name()),
            many if many.len() == 7 => format!("Every day at {at}"),
            many if many == Weekday::WORKDAYS => format!("Weekdays at {at}"),
            many => format!("{} at {at}", many.iter().map(|d| d.short()).collect::<Vec<_>>().join(", ")),
        }
    }

    /// Whether the schedule runs on `day`.
    pub fn runs_on(&self, day: Weekday) -> bool {
        self.days.is_empty() || self.days.contains(&day)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Weekday {
    pub const ALL: [Weekday; 7] = [
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
        Weekday::Sunday,
    ];
    const WORKDAYS: &'static [Weekday] =
        &[Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday, Weekday::Thursday, Weekday::Friday];

    pub fn name(self) -> &'static str {
        match self {
            Weekday::Monday => "Monday",
            Weekday::Tuesday => "Tuesday",
            Weekday::Wednesday => "Wednesday",
            Weekday::Thursday => "Thursday",
            Weekday::Friday => "Friday",
            Weekday::Saturday => "Saturday",
            Weekday::Sunday => "Sunday",
        }
    }

    pub fn short(self) -> &'static str {
        &self.name()[..3]
    }
}

/// One step of a workflow.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Step {
    /// An agent in the channel does something; the step is done when its turn ends.
    Ask { agent: AgentId, text: String },
    /// The run waits until the user approves (on to the next step) or rejects (the run ends).
    Approve { text: String },
}

impl WorkflowSpec {
    /// Check the fields a user typed. Whether the agents are in the channel is the core's job.
    pub fn validate(&self) -> Result<(), WorkflowError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(WorkflowError::NameEmpty);
        }
        if name.chars().count() > MAX_WORKFLOW_NAME_LEN {
            return Err(WorkflowError::NameTooLong);
        }
        if self.steps.is_empty() {
            return Err(WorkflowError::NoSteps);
        }
        for (i, step) in self.steps.iter().enumerate() {
            let text = match step {
                Step::Ask { text, .. } | Step::Approve { text } => text,
            };
            if text.trim().is_empty() {
                return Err(WorkflowError::StepEmpty(i + 1));
            }
        }
        if let Some(schedule) = &self.schedule
            && (schedule.hour > 23 || schedule.minute > 59)
        {
            return Err(WorkflowError::TimeInvalid);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WorkflowError {
    #[error("Give the workflow a name.")]
    NameEmpty,
    #[error("Keep the name to {MAX_WORKFLOW_NAME_LEN} characters or fewer.")]
    NameTooLong,
    #[error("Add at least one step.")]
    NoSteps,
    #[error("Step {0} needs some text.")]
    StepEmpty(usize),
    #[error("Choose a time between 00:00 and 23:59.")]
    TimeInvalid,
}

/// One run of a workflow.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub id: RunId,
    pub workflow: WorkflowId,
    pub trigger: RunTrigger,
    pub status: RunStatus,
    /// The step running or waiting now (or the last one, once the run is over).
    pub step: usize,
    pub started_at: Timestamp,
    pub finished_at: Option<Timestamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunTrigger {
    Schedule,
    Manual,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn weekly(days: &[Weekday], hour: u8, minute: u8) -> Schedule {
        Schedule { days: days.to_vec(), hour, minute }
    }

    #[test]
    fn schedules_read_like_people_say_them() {
        assert_eq!(weekly(&[Weekday::Monday], 9, 0).describe(), "Mondays at 09:00");
        assert_eq!(weekly(&[], 18, 30).describe(), "Every day at 18:30");
        assert_eq!(weekly(Weekday::WORKDAYS, 8, 0).describe(), "Weekdays at 08:00");
        assert_eq!(weekly(&[Weekday::Friday, Weekday::Monday], 7, 5).describe(), "Mon, Fri at 07:05");
    }

    #[test]
    fn workflows_need_a_name_steps_and_a_real_time() {
        let spec = |steps: Vec<Step>, schedule: Option<Schedule>| WorkflowSpec {
            name: "Weekly report".into(),
            channel: ChannelId(1),
            schedule,
            steps,
            enabled: true,
        };
        let ask = Step::Ask { agent: AgentId(1), text: "Write the report.".into() };
        assert_eq!(spec(vec![ask.clone()], Some(weekly(&[Weekday::Monday], 9, 0))).validate(), Ok(()));
        assert_eq!(spec(vec![], None).validate(), Err(WorkflowError::NoSteps));
        let blank = Step::Approve { text: " ".into() };
        assert_eq!(spec(vec![ask.clone(), blank], None).validate(), Err(WorkflowError::StepEmpty(2)));
        assert_eq!(spec(vec![ask], Some(weekly(&[], 24, 0))).validate(), Err(WorkflowError::TimeInvalid));
    }

    #[test]
    fn steps_and_statuses_round_trip() {
        let step = Step::Approve { text: "Publish it?".into() };
        assert_eq!(serde_json::to_string(&step).unwrap(), r#"{"type":"approve","text":"Publish it?"}"#);
        for status in [RunStatus::Running, RunStatus::AwaitingApproval, RunStatus::Cancelled] {
            assert_eq!(RunStatus::parse(status.as_str()), Some(status));
        }
    }
}
