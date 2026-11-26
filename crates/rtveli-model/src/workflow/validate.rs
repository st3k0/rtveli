//! Checking a workflow before it is saved: its name, its steps, and that its links make a path a
//! run can follow.

use super::{
    MAX_LABEL_LEN, MAX_WORKFLOW_NAME_LEN, Next, StepId, StepKind, Trigger, WaitFor, WorkflowSpec, is_repo_name,
};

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
                StepKind::Wait { .. } | StepKind::Split { .. } | StepKind::Join {} => {}
                _ if step.text().trim().is_empty() => return Err(WorkflowError::StepEmpty(number)),
                _ => {}
            }
        }
        self.validate_paths()?;
        match &self.trigger {
            Some(Trigger::Schedule(schedule)) if schedule.hour > 23 || schedule.minute > 59 => {
                return Err(WorkflowError::TimeInvalid);
            }
            Some(Trigger::GitHub { repo, .. }) if !is_repo_name(repo) => return Err(WorkflowError::RepoInvalid),
            Some(Trigger::GitHub { label: Some(label), .. }) if label.chars().count() > MAX_LABEL_LEN => {
                return Err(WorkflowError::LabelTooLong);
            }
            _ => {}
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
                    // Only those three have a branch; no other kind gets here.
                    StepKind::Ask { .. }
                    | StepKind::Wait { .. }
                    | StepKind::Post { .. }
                    | StepKind::Split { .. }
                    | StepKind::Join {} => WorkflowError::FailGone(number),
                });
            }
            if step.also().iter().any(|&id| gone(Some(id))) {
                return Err(WorkflowError::LineGone(number));
            }
        }
        let mut reached = vec![false; self.steps.len()];
        let mut to_visit = vec![0];
        while let Some(i) = to_visit.pop() {
            if std::mem::replace(&mut reached[i], true) {
                continue;
            }
            let branch = self.steps[i].branch().and_then(|id| self.step_index(id));
            let also = self.steps[i].also().iter().filter_map(|&id| self.step_index(id));
            to_visit.extend(self.next_of(i).into_iter().chain(branch).chain(also));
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
        self.validate_splits()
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
    #[error("Write the repository as owner/name, like st3k0/rtveli.")]
    RepoInvalid,
    #[error("Keep the label to {MAX_LABEL_LEN} characters or fewer.")]
    LabelTooLong,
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
    #[error("A line from step {0} goes to a step that was removed.")]
    LineGone(usize),
    #[error("Step {0} needs two to four lines to run at once.")]
    SplitLines(usize),
    #[error("Two lines from step {0} start at the same step. Give each line its own steps.")]
    SplitSameStart(usize),
    #[error("A Run at once can't be inside another one yet.")]
    SplitInSplit,
    #[error("A line from step {0} never reaches Wait for all.")]
    LineNoJoin(usize),
    #[error("The lines from step {0} must all meet at the same Wait for all.")]
    SplitTwoJoins(usize),
    #[error("Step {0} is a Wait for all, so only the lines of its Run at once can lead to it.")]
    JoinAlone(usize),
    #[error("Step {0} is a Wait for all that more than one Run at once leads to. Give each its own.")]
    JoinShared(usize),
    #[error("Step {0} is on more than one line that runs at once. Give each line its own steps.")]
    LinesShare(usize),
    #[error(
        "Step {0} is on a line that runs at once, so it can only go on along its line, to its Wait for all, or stop."
    )]
    LeavesLine(usize),
    #[error("Step {0} is on a line that runs at once, so only steps on that line can lead to it.")]
    EntersLine(usize),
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
