//! The workflow form's state and the actions on workflows and their runs.

use rtveli_core::model::{
    AgentId, ChannelId, ChannelKind, Run, Schedule, Step, Weekday, Workflow, WorkflowId, WorkflowSpec,
};
use rtveli_core::{Command, Outcome};
use rtveli_i18n::{tr, trf};
use rune::TextEdit;

use super::{App, Pane, focused};

/// The workflow form's fields.
#[derive(Default)]
pub struct WorkflowEditor {
    /// The workflow being edited; `None` for a new one.
    pub workflow: Option<WorkflowId>,
    pub name: TextEdit,
    pub channel: Option<ChannelId>,
    pub scheduled: bool,
    pub days: Vec<Weekday>,
    /// "09:00".
    pub time: TextEdit,
    pub steps: Vec<StepFields>,
    pub paused: bool,
    pub confirm_delete: bool,
    pub error: Option<String>,
    /// Its latest runs, newest first, as last read; why they couldn't be read.
    pub runs: Vec<Run>,
    pub runs_error: Option<String>,
}

/// One step's fields.
pub struct StepFields {
    pub kind: StepKind,
    pub agent: Option<AgentId>,
    pub text: TextEdit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    Ask,
    Approve,
}

impl StepFields {
    fn new(kind: StepKind, agent: Option<AgentId>) -> StepFields {
        StepFields { kind, agent, text: TextEdit::new("") }
    }

    fn of(step: &Step) -> StepFields {
        match step {
            Step::Ask { agent, text } => {
                StepFields { kind: StepKind::Ask, agent: Some(*agent), text: TextEdit::new(text.as_str()) }
            }
            Step::Approve { text } => {
                StepFields { kind: StepKind::Approve, agent: None, text: TextEdit::new(text.as_str()) }
            }
        }
    }
}

impl WorkflowEditor {
    fn for_new(channel: Option<ChannelId>, agent: Option<AgentId>) -> WorkflowEditor {
        WorkflowEditor {
            name: focused(""),
            channel,
            days: vec![Weekday::Monday],
            time: TextEdit::new("09:00"),
            steps: vec![StepFields::new(StepKind::Ask, agent)],
            ..WorkflowEditor::default()
        }
    }

    fn for_workflow(workflow: &Workflow) -> WorkflowEditor {
        let spec = &workflow.spec;
        let (days, time) = match &spec.schedule {
            Some(s) => (s.days.clone(), format!("{:02}:{:02}", s.hour, s.minute)),
            None => (vec![Weekday::Monday], "09:00".to_string()),
        };
        WorkflowEditor {
            workflow: Some(workflow.id),
            name: focused(&spec.name),
            channel: Some(spec.channel),
            scheduled: spec.schedule.is_some(),
            days,
            time: TextEdit::new(time),
            steps: spec.steps.iter().map(StepFields::of).collect(),
            paused: !spec.enabled,
            ..WorkflowEditor::default()
        }
    }

    /// Every field in one line, valid or not, to tell whether the form changed since it opened.
    pub(super) fn print(&self) -> String {
        let steps: Vec<_> = self.steps.iter().map(|s| (s.kind, s.agent, s.text.text.as_str())).collect();
        format!(
            "{:?}",
            (&self.name.text, self.channel, self.scheduled, &self.days, &self.time.text, steps, self.paused)
        )
    }

    /// The workflow the form describes, or what to fix first.
    pub fn spec(&self) -> Result<WorkflowSpec, String> {
        let channel = self.channel.ok_or_else(|| tr("Choose the channel it runs in."))?;
        let schedule = if self.scheduled {
            let (hour, minute) = parse_time(&self.time.text).ok_or_else(|| tr("Enter the time like 09:00."))?;
            if self.days.is_empty() {
                return Err(tr("Choose at least one day."));
            }
            Some(Schedule { days: self.days.clone(), hour, minute })
        } else {
            None
        };
        let steps = self
            .steps
            .iter()
            .enumerate()
            .map(|(i, step)| match step.kind {
                StepKind::Ask => match step.agent {
                    Some(agent) => Ok(Step::Ask { agent, text: step.text.text.clone() }),
                    None => Err(trf("Choose the agent for step {number}.", &[("number", &(i + 1).to_string())])),
                },
                StepKind::Approve => Ok(Step::Approve { text: step.text.text.clone() }),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(WorkflowSpec { name: self.name.text.clone(), channel, schedule, steps, enabled: !self.paused })
    }
}

/// "9:00", "09:00" or "21:30" as hours and minutes.
pub fn parse_time(text: &str) -> Option<(u8, u8)> {
    let (hour, minute) = text.trim().split_once(':')?;
    let (hour, minute): (u8, u8) = (hour.trim().parse().ok()?, minute.trim().parse().ok()?);
    (hour < 24 && minute < 60 && text.trim().len() <= 5).then_some((hour, minute))
}

impl App {
    /// A new workflow, in the open group channel if there is one.
    pub fn new_workflow(&mut self) {
        if !self.may_leave() {
            return;
        }
        self.section = super::Section::Workflows;
        let channel = self
            .selected_channel()
            .filter(|c| c.kind == ChannelKind::Group)
            .or_else(|| self.core.channels().iter().find(|c| c.kind == ChannelKind::Group))
            .map(|c| (c.id, c.spec.members.first().copied()));
        self.workflow_editor = WorkflowEditor::for_new(channel.map(|c| c.0), channel.and_then(|c| c.1));
        self.pane = Pane::WorkflowEditor;
        self.error = None;
        self.form_kept();
    }

    pub fn edit_workflow(&mut self, id: WorkflowId) {
        if !self.may_leave() {
            return;
        }
        self.section = super::Section::Workflows;
        if let Some(workflow) = self.core.workflow(id) {
            self.workflow_editor = WorkflowEditor::for_workflow(workflow);
            self.pane = Pane::WorkflowEditor;
            self.error = None;
            self.form_kept();
            self.load_workflow_runs();
        }
    }

    /// Read the open workflow's runs again.
    pub fn load_workflow_runs(&mut self) {
        let Some(id) = self.workflow_editor.workflow else { return };
        match self.core.workflow_runs(id) {
            Ok(runs) => {
                self.workflow_editor.runs = runs;
                self.workflow_editor.runs_error = None;
            }
            Err(e) => self.workflow_editor.runs_error = Some(e.to_string()),
        }
    }

    /// When the open workflow's latest run moved on (it started, went to another step, ended),
    /// its list of runs is read again.
    pub(super) fn follow_workflow_runs(&mut self) -> bool {
        if self.pane != Pane::WorkflowEditor || self.workflow_editor.runs_error.is_some() {
            return false;
        }
        let Some(id) = self.workflow_editor.workflow else { return false };
        let latest = self.core.last_run(id).map(|r| (r.id, r.status, r.step));
        let listed = self.workflow_editor.runs.first().map(|r| (r.id, r.status, r.step));
        if latest == listed {
            return false;
        }
        self.load_workflow_runs();
        true
    }

    pub fn set_workflow_channel(&mut self, channel: ChannelId) {
        let editor = &mut self.workflow_editor;
        editor.channel = Some(channel);
        // Agents from another channel can't do steps here.
        let members = self.core.channel(channel).map(|c| c.spec.members.clone()).unwrap_or_default();
        for step in &mut editor.steps {
            if step.agent.is_some_and(|a| !members.contains(&a)) {
                step.agent = members.first().copied();
            }
        }
    }

    pub fn toggle_day(&mut self, day: Weekday) {
        let days = &mut self.workflow_editor.days;
        match days.iter().position(|&d| d == day) {
            Some(i) => {
                days.remove(i);
            }
            None => {
                days.push(day);
                days.sort();
            }
        }
    }

    pub fn add_step(&mut self, kind: StepKind) {
        let agent = self
            .workflow_editor
            .channel
            .and_then(|c| self.core.channel(c))
            .and_then(|c| c.spec.members.first().copied());
        self.workflow_editor.steps.push(StepFields::new(kind, agent));
    }

    pub fn remove_step(&mut self, index: usize) {
        if index < self.workflow_editor.steps.len() {
            self.workflow_editor.steps.remove(index);
        }
    }

    pub fn save_workflow(&mut self) {
        let spec = match self.workflow_editor.spec() {
            Ok(spec) => spec,
            Err(why) => return self.workflow_editor.error = Some(why),
        };
        let command = match self.workflow_editor.workflow {
            Some(workflow) => Command::UpdateWorkflow { workflow, spec },
            None => Command::CreateWorkflow { spec },
        };
        match self.core.execute(command) {
            Ok(Outcome::WorkflowCreated(id)) => {
                self.workflow_editor.workflow = Some(id);
                self.workflow_editor.error = None;
                self.form_kept();
            }
            Ok(_) => {
                self.workflow_editor.error = None;
                self.form_kept();
            }
            Err(e) => self.workflow_editor.error = Some(e.to_string()),
        }
    }

    /// Save the form, then start the workflow and show its channel.
    pub fn run_workflow(&mut self) {
        self.save_workflow();
        if self.workflow_editor.error.is_some() {
            return;
        }
        let Some(workflow) = self.workflow_editor.workflow else { return };
        match self.core.execute(Command::RunWorkflow { workflow }) {
            Ok(_) => {
                if let Some(channel) = self.core.workflow(workflow).map(|w| w.spec.channel) {
                    self.open_channel(channel);
                }
            }
            Err(e) => self.workflow_editor.error = Some(e.to_string()),
        }
    }

    pub fn delete_workflow(&mut self) {
        let Some(workflow) = self.workflow_editor.workflow else { return };
        if !self.workflow_editor.confirm_delete {
            self.workflow_editor.confirm_delete = true;
            return;
        }
        if let Err(e) = self.core.execute(Command::DeleteWorkflow { workflow }) {
            self.workflow_editor.error = Some(e.to_string());
            return;
        }
        self.form_done();
        self.close_editor();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_as_people_type_them() {
        assert_eq!(parse_time("09:00"), Some((9, 0)));
        assert_eq!(parse_time(" 9:05 "), Some((9, 5)));
        assert_eq!(parse_time("21:30"), Some((21, 30)));
        assert_eq!(parse_time("24:00"), None);
        assert_eq!(parse_time("9"), None);
        assert_eq!(parse_time("09:000"), None);
    }
}
