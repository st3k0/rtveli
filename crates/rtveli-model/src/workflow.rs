use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{AgentId, ChannelId, Timestamp};

/// The longest workflow name we accept.
pub const MAX_WORKFLOW_NAME_LEN: usize = 60;

/// The longest a Wait step waits for, in minutes: a week.
pub const MAX_WAIT_MINUTES: u32 = 7 * 24 * 60;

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
    /// Where the Start card sits on a canvas, if someone placed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_at: Option<Point>,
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

/// One step of a workflow. A run starts at the first step and goes on by each step's `next`,
/// which is the following step in the list unless it says otherwise; branches send it elsewhere
/// when an approval is rejected or a step fails. The id names the step for links and runs, so it
/// stays the same step across edits; the position is for canvases.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// Unique within its workflow once saved; 0 until the core gives it one.
    #[serde(default)]
    pub id: StepId,
    /// Where the step sits on a canvas, if someone placed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Point>,
    #[serde(flatten)]
    pub kind: StepKind,
    /// Where the run goes once this step is done.
    #[serde(default, skip_serializing_if = "Next::is_following")]
    pub next: Next,
}

/// What a step does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StepKind {
    /// An agent in the channel does something; the step is done when its turn ends well. If the
    /// turn fails, the run goes to `on_fail`, or ends as failed.
    Ask {
        agent: AgentId,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_fail: Option<StepId>,
    },
    /// The run waits until the user approves (on to the next step) or rejects (to `on_reject`, or
    /// the run ends as rejected).
    Approve {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_reject: Option<StepId>,
    },
    /// An agent in the channel answers a yes-or-no `question`. "Yes" goes on by the step's `next`,
    /// "no" to `on_no`, or ends the run. An answer that is neither, or a turn that fails, fails
    /// the run.
    Decide {
        agent: AgentId,
        question: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_no: Option<StepId>,
    },
    /// The run waits, then goes on.
    Wait { wait: WaitFor },
    /// The workflow posts `text` in its channel and goes on at once. It mentions no one: an
    /// `@name` in it starts no agent.
    Post { text: String },
}

/// How long a Wait step waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WaitFor {
    /// This many minutes, 1 to [`MAX_WAIT_MINUTES`].
    Minutes { minutes: u32 },
    /// Until the next time the clock says this, in the computer's local time zone, as schedules
    /// go by.
    Until { hour: u8, minute: u8 },
}

impl WaitFor {
    /// Whether a person could have meant it: 1 minute to a week, or a real time of day.
    pub fn is_valid(&self) -> bool {
        match *self {
            WaitFor::Minutes { minutes } => (1..=MAX_WAIT_MINUTES).contains(&minutes),
            WaitFor::Until { hour, minute } => hour <= 23 && minute <= 59,
        }
    }
}

/// Where a run goes after a step. In JSON: absent for the following step, `"end"`, or a step id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Next {
    /// The following step in the list, or the end of the run after the last one.
    #[default]
    Following,
    /// The run is done.
    End,
    /// The step with this id.
    Step(StepId),
}

impl Next {
    pub fn is_following(&self) -> bool {
        *self == Next::Following
    }
}

impl Serialize for Next {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            // Steps leave it out; this is for a `Next` written on its own.
            Next::Following => serializer.serialize_none(),
            Next::End => serializer.serialize_str("end"),
            Next::Step(id) => serializer.serialize_u32(id.0),
        }
    }
}

impl<'de> Deserialize<'de> for Next {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Step(u32),
            Word(String),
            Nothing(()),
        }
        match Raw::deserialize(deserializer)? {
            Raw::Step(id) => Ok(Next::Step(StepId(id))),
            Raw::Word(word) if word == "end" => Ok(Next::End),
            Raw::Word(word) => Err(serde::de::Error::custom(format!("unknown next step \"{word}\""))),
            Raw::Nothing(()) => Ok(Next::Following),
        }
    }
}

/// A step's id within its workflow. 0 means it hasn't been given one yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StepId(pub u32);

/// A position on a canvas, in whole units so the model stays `Eq`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Step {
    /// A step asking `agent` to do `text`, with no id or position yet.
    pub fn ask(agent: AgentId, text: impl Into<String>) -> Step {
        let kind = StepKind::Ask { agent, text: text.into(), on_fail: None };
        Step { id: StepId::default(), at: None, kind, next: Next::Following }
    }

    /// A step waiting for the user to approve `text`, with no id or position yet.
    pub fn approve(text: impl Into<String>) -> Step {
        let kind = StepKind::Approve { text: text.into(), on_reject: None };
        Step { id: StepId::default(), at: None, kind, next: Next::Following }
    }

    /// What the step asks for, asks or posts, whatever its kind; empty for a Wait.
    pub fn text(&self) -> &str {
        match &self.kind {
            StepKind::Ask { text, .. } | StepKind::Approve { text, .. } | StepKind::Post { text } => text,
            StepKind::Decide { question, .. } => question,
            StepKind::Wait { .. } => "",
        }
    }

    /// Where the run goes other than by `next`: an approval rejected (`on_reject`), an agent's
    /// turn failed (`on_fail`), or an agent answered no (`on_no`). `None` ends the run.
    pub fn branch(&self) -> Option<StepId> {
        match self.kind {
            StepKind::Ask { on_fail, .. } => on_fail,
            StepKind::Approve { on_reject, .. } => on_reject,
            StepKind::Decide { on_no, .. } => on_no,
            StepKind::Wait { .. } | StepKind::Post { .. } => None,
        }
    }

    /// The agent the step asks, if it asks one.
    pub fn agent(&self) -> Option<AgentId> {
        match self.kind {
            StepKind::Ask { agent, .. } | StepKind::Decide { agent, .. } => Some(agent),
            StepKind::Approve { .. } | StepKind::Wait { .. } | StepKind::Post { .. } => None,
        }
    }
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
            let number = i + 1;
            match step.kind {
                StepKind::Wait { wait: wait @ WaitFor::Minutes { .. } } if !wait.is_valid() => {
                    return Err(WorkflowError::WaitInvalid(number));
                }
                StepKind::Wait { wait } if !wait.is_valid() => return Err(WorkflowError::WaitTimeInvalid(number)),
                StepKind::Wait { .. } => {}
                _ if step.text().trim().is_empty() => return Err(WorkflowError::StepEmpty(number)),
                _ => {}
            }
        }
        self.validate_paths()?;
        if let Some(schedule) = &self.schedule
            && (schedule.hour > 23 || schedule.minute > 59)
        {
            return Err(WorkflowError::TimeInvalid);
        }
        Ok(())
    }

    /// Every link leads to a step that exists, every step can be reached from the first, and
    /// `next` links alone never go round in a circle (a loop through a branch is fine: someone
    /// rejecting, or a step failing, is what sends the run round).
    fn validate_paths(&self) -> Result<(), WorkflowError> {
        let gone = |id: Option<StepId>| id.is_some_and(|id| self.step_index(id).is_none());
        for (i, step) in self.steps.iter().enumerate() {
            let number = i + 1;
            if let Next::Step(id) = step.next
                && gone(Some(id))
            {
                return Err(WorkflowError::NextGone(number));
            }
            if gone(step.branch()) {
                return Err(match step.kind {
                    StepKind::Approve { .. } => WorkflowError::RejectGone(number),
                    StepKind::Decide { .. } => WorkflowError::NoGone(number),
                    // Only those three have a branch; a Wait or a Post never gets here.
                    StepKind::Ask { .. } | StepKind::Wait { .. } | StepKind::Post { .. } => {
                        WorkflowError::FailGone(number)
                    }
                });
            }
        }
        let mut reached = vec![false; self.steps.len()];
        let mut to_visit = vec![0];
        while let Some(i) = to_visit.pop() {
            if std::mem::replace(&mut reached[i], true) {
                continue;
            }
            let branch = self.steps[i].branch().and_then(|id| self.step_index(id));
            to_visit.extend(self.next_of(i).into_iter().chain(branch));
        }
        if let Some(i) = reached.iter().position(|&r| !r) {
            return Err(WorkflowError::Unreachable(i + 1));
        }
        for start in 0..self.steps.len() {
            let mut circle = vec![start + 1];
            let mut at = start;
            while let Some(next) = self.next_of(at) {
                if next == start {
                    return Err(WorkflowError::Circle(circle));
                }
                if circle.len() > self.steps.len() {
                    // Round a circle that `start` isn't on; a later start finds it.
                    break;
                }
                circle.push(next + 1);
                at = next;
            }
        }
        Ok(())
    }

    /// Where the step with this id is in the list. Id 0 names no step: it's a step not yet saved.
    pub fn step_index(&self, id: StepId) -> Option<usize> {
        if id == StepId::default() {
            return None;
        }
        self.steps.iter().position(|s| s.id == id)
    }

    /// The step a run goes on to once the step at `index` is done; `None` when the run is done.
    pub fn next_of(&self, index: usize) -> Option<usize> {
        match self.steps.get(index)?.next {
            Next::Following => (index + 1 < self.steps.len()).then_some(index + 1),
            Next::End => None,
            Next::Step(id) => self.step_index(id),
        }
    }

    /// The step `run` is on, found by its id (by its place in the list for runs saved before
    /// steps had ids); `None` if it was removed.
    pub fn step_of(&self, run: &Run) -> Option<usize> {
        if run.step_id == StepId::default() {
            (run.step < self.steps.len()).then_some(run.step)
        } else {
            self.step_index(run.step_id)
        }
    }

    /// The steps something reaches from the first, in the order every client numbers them: the
    /// chain the first step's `next` links make, then each step only a branch reaches, by its
    /// source's place in this order, followed by the steps it goes on to. As places in the list.
    pub fn numbered(&self) -> Vec<usize> {
        let mut placed = vec![false; self.steps.len()];
        let mut order = Vec::new();
        let mut follow = |from: Option<usize>, order: &mut Vec<usize>| {
            let mut at = from;
            while let Some(i) = at.filter(|&i| !std::mem::replace(&mut placed[i], true)) {
                order.push(i);
                at = self.next_of(i);
            }
        };
        follow((!self.steps.is_empty()).then_some(0), &mut order);
        let mut k = 0;
        while k < order.len() {
            follow(self.steps[order[k]].branch().and_then(|id| self.step_index(id)), &mut order);
            k += 1;
        }
        order
    }

    /// Put the steps in the order [`numbered`](Self::numbered) gives, steps nothing reaches last,
    /// and write each `next` again for the new order: `Following` where it now goes on to the
    /// step after it in the list, `End` or the step's id otherwise. A link to a step that isn't
    /// there is kept, for validation to report. Steps need their ids first.
    pub fn put_in_order(&mut self) {
        let mut order = self.numbered();
        let loose: Vec<usize> = (0..self.steps.len()).filter(|i| !order.contains(i)).collect();
        order.extend(loose);
        // Where each step goes on to, before anything moves: `None` ends the run.
        let goes: Vec<Option<Option<StepId>>> = (0..self.steps.len())
            .map(|i| match self.steps[i].next {
                Next::Step(id) if self.step_index(id).is_none() => None,
                _ => Some(self.next_of(i).map(|n| self.steps[n].id)),
            })
            .collect();
        let mut steps: Vec<Step> = order.iter().map(|&i| self.steps[i].clone()).collect();
        let ids: Vec<StepId> = steps.iter().map(|s| s.id).collect();
        for (p, step) in steps.iter_mut().enumerate() {
            let following = ids.get(p + 1).copied();
            step.next = match goes[order[p]] {
                None => step.next,
                Some(to) if to == following => Next::Following,
                Some(Some(id)) => Next::Step(id),
                Some(None) => Next::End,
            };
        }
        self.steps = steps;
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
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
    #[error("Step {0} goes on to a step that was removed.")]
    NextGone(usize),
    #[error("If step {0} is rejected, it goes to a step that was removed.")]
    RejectGone(usize),
    #[error("If step {0} fails, it goes to a step that was removed.")]
    FailGone(usize),
    #[error("If the answer to step {0} is no, it goes to a step that was removed.")]
    NoGone(usize),
    #[error("Step {0} can wait from 1 minute to 7 days.")]
    WaitInvalid(usize),
    #[error("Step {0} needs a time between 00:00 and 23:59.")]
    WaitTimeInvalid(usize),
    #[error("Nothing leads to step {0}. Connect it to another step or remove it.")]
    Unreachable(usize),
    /// The step numbers in the circle, in the order the run would go round it.
    #[error("{}", circle_text(.0))]
    Circle(Vec<usize>),
}

fn circle_text(steps: &[usize]) -> String {
    match steps {
        [one] => format!("Step {one} goes on to itself, so the workflow would never end. Have it go on elsewhere."),
        _ => format!(
            "Steps {} go on to each other in a circle, so the workflow would never end. Have one of them go on \
             elsewhere.",
            number_list(steps)
        ),
    }
}

/// "2, 3 and 4".
fn number_list(numbers: &[usize]) -> String {
    let words: Vec<String> = numbers.iter().map(usize::to_string).collect();
    match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => words.concat(),
    }
}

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
    /// Every step the run has gone through, in order, a step once each time it ran. Empty for
    /// runs from before paths were kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<RunStep>,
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
    fn an_outcome_from_a_newer_build_reads_as_unknown() {
        let newer: StepOutcome = serde_json::from_str(r#"{"type":"skipped","by":"Ada"}"#).unwrap();
        assert_eq!(newer, StepOutcome::Unknown);
        let json = serde_json::to_string(&StepOutcome::Unknown).unwrap();
        assert_eq!(json, r#"{"type":"unknown"}"#);
        assert_eq!(serde_json::from_str::<StepOutcome>(&json).unwrap(), StepOutcome::Unknown);
        let failed = StepOutcome::Failed { why: "no reply".into() };
        let json = serde_json::to_string(&failed).unwrap();
        assert_eq!(serde_json::from_str::<StepOutcome>(&json).unwrap(), failed, "known outcomes still decode");
        assert!(!StepOutcome::Unknown.is_open());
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
            start_at: None,
        };
        let ask = Step::ask(AgentId(1), "Write the report.");
        assert_eq!(spec(vec![ask.clone()], Some(weekly(&[Weekday::Monday], 9, 0))).validate(), Ok(()));
        assert_eq!(spec(vec![], None).validate(), Err(WorkflowError::NoSteps));
        let blank = Step::approve(" ");
        assert_eq!(spec(vec![ask.clone(), blank], None).validate(), Err(WorkflowError::StepEmpty(2)));
        assert_eq!(spec(vec![ask], Some(weekly(&[], 24, 0))).validate(), Err(WorkflowError::TimeInvalid));
    }

    #[test]
    fn steps_and_statuses_round_trip() {
        let step = Step { id: StepId(2), ..Step::approve("Publish it?") };
        assert_eq!(serde_json::to_string(&step).unwrap(), r#"{"id":2,"type":"approve","text":"Publish it?"}"#);
        for status in [RunStatus::Running, RunStatus::AwaitingApproval, RunStatus::Cancelled] {
            assert_eq!(RunStatus::parse(status.as_str()), Some(status));
        }
    }

    #[test]
    fn decide_wait_and_post_steps_round_trip() {
        let decide = Step {
            id: StepId(1),
            kind: StepKind::Decide { agent: AgentId(7), question: "Ready?".into(), on_no: Some(StepId(3)) },
            ..Step::approve("")
        };
        let minutes = Step {
            id: StepId(2),
            kind: StepKind::Wait { wait: WaitFor::Minutes { minutes: 30 } },
            ..Step::approve("")
        };
        let until = Step {
            id: StepId(3),
            kind: StepKind::Wait { wait: WaitFor::Until { hour: 9, minute: 5 } },
            ..Step::approve("")
        };
        let post = Step { id: StepId(4), kind: StepKind::Post { text: "Done for today.".into() }, ..Step::approve("") };
        let steps = vec![decide, minutes, until, post];
        let json = serde_json::to_string(&steps).unwrap();
        assert_eq!(
            json,
            r#"[{"id":1,"type":"decide","agent":7,"question":"Ready?","on_no":3},{"id":2,"type":"wait","wait":{"type":"minutes","minutes":30}},{"id":3,"type":"wait","wait":{"type":"until","hour":9,"minute":5}},{"id":4,"type":"post","text":"Done for today."}]"#
        );
        assert_eq!(serde_json::from_str::<Vec<Step>>(&json).unwrap(), steps);
        assert_eq!(
            (steps[0].agent(), steps[0].branch(), steps[0].text()),
            (Some(AgentId(7)), Some(StepId(3)), "Ready?")
        );
        assert_eq!((steps[1].agent(), steps[1].branch(), steps[1].text()), (None, None, ""));
        assert_eq!((steps[3].agent(), steps[3].branch(), steps[3].text()), (None, None, "Done for today."));

        let decided = StepOutcome::Decided { yes: false };
        assert_eq!(serde_json::to_string(&decided).unwrap(), r#"{"type":"decided","yes":false}"#);
        assert!(!decided.is_open());
    }

    #[test]
    fn decide_wait_and_post_steps_are_checked() {
        let decide = |question: &str, on_no| StepKind::Decide { agent: AgentId(1), question: question.into(), on_no };
        let wait = |wait| Step { kind: StepKind::Wait { wait }, ..Step::approve("") };
        let minutes = |minutes| wait(WaitFor::Minutes { minutes });
        let first = Step::ask(AgentId(1), "Write.");

        let mut spec = steps(vec![
            Step { kind: decide("Ready?", Some(StepId(3))), ..Step::approve("") },
            minutes(MAX_WAIT_MINUTES),
            Step { next: Next::End, kind: StepKind::Post { text: "Not yet.".into() }, ..Step::approve("") },
        ]);
        spec.steps[1].next = Next::End;
        assert_eq!(spec.validate(), Ok(()), "step 3 is reached by the answer no");

        let mut gone = spec.clone();
        gone.steps[0].kind = decide("Ready?", Some(StepId(9)));
        assert_eq!(gone.validate(), Err(WorkflowError::NoGone(1)));
        assert_eq!(
            WorkflowError::NoGone(1).to_string(),
            "If the answer to step 1 is no, it goes to a step that was removed."
        );
        let mut stranded = spec.clone();
        stranded.steps[0].kind = decide("Ready?", None);
        assert_eq!(stranded.validate(), Err(WorkflowError::Unreachable(3)));
        let mut blank = spec.clone();
        blank.steps[0].kind = decide(" ", Some(StepId(3)));
        assert_eq!(blank.validate(), Err(WorkflowError::StepEmpty(1)));
        let mut blank = spec.clone();
        blank.steps[2].kind = StepKind::Post { text: "\n".into() };
        assert_eq!(blank.validate(), Err(WorkflowError::StepEmpty(3)));

        for bad in [minutes(0), minutes(MAX_WAIT_MINUTES + 1)] {
            assert_eq!(steps(vec![first.clone(), bad]).validate(), Err(WorkflowError::WaitInvalid(2)));
        }
        assert_eq!(WorkflowError::WaitInvalid(2).to_string(), "Step 2 can wait from 1 minute to 7 days.");
        assert_eq!(steps(vec![minutes(1)]).validate(), Ok(()));
        for (hour, minute) in [(24, 0), (9, 60)] {
            let late = wait(WaitFor::Until { hour, minute });
            assert_eq!(steps(vec![first.clone(), late]).validate(), Err(WorkflowError::WaitTimeInvalid(2)));
        }
        assert_eq!(WorkflowError::WaitTimeInvalid(2).to_string(), "Step 2 needs a time between 00:00 and 23:59.");
        assert_eq!(steps(vec![wait(WaitFor::Until { hour: 23, minute: 59 })]).validate(), Ok(()));
    }

    #[test]
    fn workflows_and_runs_from_before_these_kinds_still_load() {
        let steps: Vec<Step> =
            serde_json::from_str(r#"[{"id":1,"type":"ask","agent":1,"text":"Write it.","on_fail":2},{"id":2,"type":"approve","text":"Ship?"}]"#)
                .unwrap();
        assert_eq!(steps[0].branch(), Some(StepId(2)));
        let run: Run = serde_json::from_str(
            r#"{"id":1,"workflow":1,"trigger":"manual","status":"running","step":0,"step_id":1,"started_at":5,"finished_at":null}"#,
        )
        .unwrap();
        assert_eq!(run.resume_at, None);
        let json = serde_json::to_string(&run).unwrap();
        assert!(!json.contains("resume_at"), "left out unless waiting: {json}");
    }

    #[test]
    fn steps_saved_without_an_id_or_position_still_load() {
        let steps: Vec<Step> =
            serde_json::from_str(r#"[{"type":"ask","agent":1,"text":"Write it."},{"type":"approve","text":"Ship?"}]"#)
                .unwrap();
        assert_eq!(steps, vec![Step::ask(AgentId(1), "Write it."), Step::approve("Ship?")]);
    }

    #[test]
    fn step_positions_round_trip() {
        let step = Step { id: StepId(3), at: Some(Point { x: -40, y: 120 }), ..Step::ask(AgentId(7), "Review it.") };
        let json = serde_json::to_string(&step).unwrap();
        assert_eq!(json, r#"{"id":3,"at":{"x":-40,"y":120},"type":"ask","agent":7,"text":"Review it."}"#);
        assert_eq!(serde_json::from_str::<Step>(&json).unwrap(), step);
    }

    fn steps(steps: Vec<Step>) -> WorkflowSpec {
        let steps = steps.into_iter().enumerate().map(|(i, s)| Step { id: StepId(i as u32 + 1), ..s }).collect();
        WorkflowSpec {
            name: "Release".into(),
            channel: ChannelId(1),
            schedule: None,
            steps,
            enabled: true,
            start_at: None,
        }
    }

    #[test]
    fn next_and_branches_are_left_out_unless_set_and_old_steps_load() {
        let plain = Step { id: StepId(1), ..Step::ask(AgentId(7), "Fix it.") };
        assert_eq!(serde_json::to_string(&plain).unwrap(), r#"{"id":1,"type":"ask","agent":7,"text":"Fix it."}"#);

        let fix = Step {
            next: Next::Step(StepId(2)),
            kind: StepKind::Ask { agent: AgentId(7), text: "Fix it.".into(), on_fail: Some(StepId(4)) },
            ..plain
        };
        let gate = Step {
            id: StepId(2),
            next: Next::End,
            kind: StepKind::Approve { text: "Ship?".into(), on_reject: Some(StepId(1)) },
            ..Step::approve("")
        };
        let json = serde_json::to_string(&[&fix, &gate]).unwrap();
        assert_eq!(
            json,
            r#"[{"id":1,"type":"ask","agent":7,"text":"Fix it.","on_fail":4,"next":2},{"id":2,"type":"approve","text":"Ship?","on_reject":1,"next":"end"}]"#
        );
        assert_eq!(serde_json::from_str::<Vec<Step>>(&json).unwrap(), vec![fix, gate]);

        let old: Step = serde_json::from_str(r#"{"id":3,"type":"approve","text":"Ship?"}"#).unwrap();
        assert_eq!((old.next, old.branch()), (Next::Following, None));
        assert!(serde_json::from_str::<Step>(r#"{"type":"approve","text":"Ship?","next":"later"}"#).is_err());
    }

    #[test]
    fn runs_go_on_by_next_and_find_their_step_by_id() {
        let mut spec =
            steps(vec![Step::ask(AgentId(1), "Write."), Step::approve("Ship?"), Step::ask(AgentId(2), "Fix.")]);
        spec.steps[1].next = Next::End;
        spec.steps[2].next = Next::Step(StepId(2));
        assert_eq!(
            (spec.next_of(0), spec.next_of(1), spec.next_of(2), spec.next_of(9)),
            (Some(1), None, Some(1), None)
        );
        assert_eq!((spec.step_index(StepId(3)), spec.step_index(StepId(0))), (Some(2), None));

        let run = Run {
            id: RunId(1),
            workflow: WorkflowId(1),
            trigger: RunTrigger::Manual,
            status: RunStatus::Running,
            step: 0,
            step_id: StepId(3),
            started_at: Timestamp(0),
            finished_at: None,
            resume_at: None,
            path: Vec::new(),
        };
        assert_eq!(spec.step_of(&run), Some(2), "by id, whatever the index says");
        assert_eq!(spec.step_of(&Run { step_id: StepId(9), ..run.clone() }), None, "removed");
        assert_eq!(spec.step_of(&Run { step_id: StepId(0), step: 1, ..run }), Some(1), "saved before ids");
    }

    #[test]
    fn branches_must_lead_somewhere_and_reach_every_step() {
        let reject_to = |target| StepKind::Approve { text: "Ship?".into(), on_reject: Some(StepId(target)) };
        let mut spec =
            steps(vec![Step::ask(AgentId(1), "Write."), Step::approve("Ship?"), Step::ask(AgentId(2), "Fix.")]);
        // Step 3 runs only when step 2 is rejected, then goes back to it.
        spec.steps[1].next = Next::End;
        spec.steps[1].kind = reject_to(3);
        spec.steps[2].next = Next::Step(StepId(2));
        assert_eq!(spec.validate(), Ok(()));

        let mut gone = spec.clone();
        gone.steps[2].next = Next::Step(StepId(9));
        assert_eq!(gone.validate(), Err(WorkflowError::NextGone(3)));
        let mut gone = spec.clone();
        gone.steps[1].kind = reject_to(9);
        assert_eq!(gone.validate(), Err(WorkflowError::RejectGone(2)));
        let mut gone = spec.clone();
        gone.steps[0].kind = StepKind::Ask { agent: AgentId(1), text: "Write.".into(), on_fail: Some(StepId(9)) };
        assert_eq!(gone.validate(), Err(WorkflowError::FailGone(1)));
        assert_eq!(WorkflowError::FailGone(1).to_string(), "If step 1 fails, it goes to a step that was removed.");

        let mut stranded = spec.clone();
        stranded.steps[1].kind = reject_to(1);
        assert_eq!(stranded.validate(), Err(WorkflowError::Unreachable(3)));
        assert_eq!(
            WorkflowError::Unreachable(3).to_string(),
            "Nothing leads to step 3. Connect it to another step or remove it."
        );
    }

    #[test]
    fn next_links_alone_may_not_go_round_in_a_circle() {
        let mut spec = steps(vec![
            Step::ask(AgentId(1), "Write."),
            Step::ask(AgentId(2), "Check."),
            Step::ask(AgentId(3), "Fix."),
        ]);
        spec.steps[2].next = Next::Step(StepId(2));
        assert_eq!(spec.validate(), Err(WorkflowError::Circle(vec![2, 3])));
        spec.steps[0].next = Next::Step(StepId(1));
        assert_eq!(spec.validate(), Err(WorkflowError::Unreachable(2)));
        spec.steps[0].next = Next::Following;
        spec.steps[1].next = Next::Following;
        spec.steps[2].next = Next::Step(StepId(1));
        assert_eq!(spec.validate(), Err(WorkflowError::Circle(vec![1, 2, 3])));
        assert_eq!(
            WorkflowError::Circle(vec![1, 2, 3]).to_string(),
            "Steps 1, 2 and 3 go on to each other in a circle, so the workflow would never end. Have one of them \
             go on elsewhere."
        );
        assert_eq!(
            WorkflowError::Circle(vec![2]).to_string(),
            "Step 2 goes on to itself, so the workflow would never end. Have it go on elsewhere."
        );
    }

    #[test]
    fn steps_are_put_in_order_by_the_chain_then_the_branches() {
        let ask = |text: &str, on_fail| StepKind::Ask { agent: AgentId(7), text: text.into(), on_fail };
        // As the web form lists them: A fails to D; B ends, a rejection goes to C; C goes on to D.
        let mut spec = steps(vec![
            Step { kind: ask("A", Some(StepId(4))), ..Step::approve("") },
            Step {
                next: Next::End,
                kind: StepKind::Approve { text: "B".into(), on_reject: Some(StepId(3)) },
                ..Step::approve("")
            },
            Step { kind: ask("C", None), ..Step::approve("") },
            Step { kind: ask("D", None), ..Step::approve("") },
        ]);
        assert_eq!(spec.numbered(), [0, 1, 3, 2]);
        spec.put_in_order();
        let saved: Vec<_> = spec.steps.iter().map(|s| (s.text(), s.next)).collect();
        assert_eq!(saved, [("A", Next::Following), ("B", Next::End), ("D", Next::End), ("C", Next::Step(StepId(4)))]);
        assert_eq!(spec.validate(), Ok(()));
        let again = spec.clone();
        spec.put_in_order();
        assert_eq!(spec, again, "already in order");
    }

    #[test]
    fn steps_nothing_reaches_go_last_and_broken_links_stay() {
        let mut spec = steps(vec![Step::approve("A"), Step::approve("B"), Step::approve("C")]);
        spec.steps[0].next = Next::Step(StepId(3));
        spec.steps[1].next = Next::Step(StepId(9));
        spec.put_in_order();
        let saved: Vec<_> = spec.steps.iter().map(|s| (s.text(), s.next)).collect();
        assert_eq!(saved, [("A", Next::Following), ("C", Next::End), ("B", Next::Step(StepId(9)))]);
        assert_eq!(spec.validate(), Err(WorkflowError::NextGone(3)));
    }
}
