//! The workflow form's state and the actions on workflows and their runs.

use rtveli_core::model::{
    AgentId, ChannelId, ChannelKind, GitHubEvent, Point, Run, RunId, Schedule, Step, StepId, StepKind, Thread, Trigger,
    WaitFor, Weekday, Workflow, WorkflowId, WorkflowSpec,
};
use rtveli_core::workflow_file::Origin;
use rtveli_core::{Command, Outcome};
use rtveli_i18n::{tr, trf};
use rune::TextEdit;

use super::people::Secret;
use super::workflow_canvas::{Camera, CanvasDrag, History, Node, Selected};
use super::{App, Pane, focused};

/// What `copied` holds once a workflow's webhook address is copied.
pub const WORKFLOW_HOOK_COPIED: &str = "workflow-hook-address";

/// What starts a workflow besides Run now, as the Start panel offers it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum When {
    #[default]
    Hand,
    Schedule,
    GitHub,
    Webhook,
    /// A trigger from a newer build: kept as it is, and not offered to change.
    Unknown,
}

impl When {
    pub const ALL: [When; 4] = [When::Hand, When::Schedule, When::GitHub, When::Webhook];

    /// The word its choice's key ends in: `workflow-when-{word}`.
    pub fn word(self) -> &'static str {
        match self {
            When::Hand => "hand",
            When::Schedule => "schedule",
            When::GitHub => "github",
            When::Webhook => "webhook",
            When::Unknown => "unknown",
        }
    }

    pub fn of(trigger: Option<&Trigger>) -> When {
        match trigger {
            None => When::Hand,
            Some(Trigger::Schedule(_)) => When::Schedule,
            Some(Trigger::GitHub { .. }) => When::GitHub,
            Some(Trigger::Webhook {}) => When::Webhook,
            Some(Trigger::Unknown) => When::Unknown,
        }
    }
}

/// The workflow form's fields.
#[derive(Default)]
pub struct WorkflowEditor {
    /// The workflow being edited; `None` for a new one.
    pub workflow: Option<WorkflowId>,
    pub name: TextEdit,
    pub channel: Option<ChannelId>,
    pub when: When,
    pub days: Vec<Weekday>,
    /// "09:00".
    pub time: TextEdit,
    /// A GitHub trigger's repository (`owner/name`), and the label it may ask for; kept as typed
    /// when another trigger is chosen, so choosing GitHub again loses neither.
    pub repo: TextEdit,
    pub label: TextEdit,
    /// It starts on new pull requests rather than new issues.
    pub pull_requests: bool,
    /// The webhook address made just now, shown once: when the workflow was saved starting from
    /// its webhook, or a new address was made.
    pub hook: Option<Secret>,
    /// Make a new address was pressed once, waiting for the second press.
    pub confirm_renew: bool,
    /// The step whose Insert field menu is open.
    pub fields_menu: Option<usize>,
    /// Every card on the canvas, in the order they were added; `first` and each step's `next`
    /// chain them from Start, which is the order they run in, and branches lead off the chain.
    pub steps: Vec<StepFields>,
    pub first: Option<usize>,
    /// Where Start sits; a workflow saved without a place for it opens with it above its first
    /// step.
    pub start_at: Point,
    pub camera: Camera,
    pub drag: Option<CanvasDrag>,
    /// Where the canvas, the palette and each kind's chip (or its row in the "Add a step"
    /// menu) were drawn, in window points.
    pub viewport: [f32; 4],
    pub palette: [f32; 4],
    pub chips: [[f32; 4]; StepType::PALETTE.len()],
    /// The narrow palette's "Add a step" menu is open.
    pub add_menu: bool,
    /// The width of the canvas and panel together, as last drawn.
    pub body_width: f32,
    /// The docked panel hidden; the narrow pane's floating panel shown.
    pub panel_hidden: bool,
    pub selected: Option<Selected>,
    /// The cards selected together, when there are two or more; `selected` is then `None`.
    pub group: Vec<Node>,
    /// The card whose press a drag just answered, so the press that follows the drag's release
    /// in the same frame doesn't select it again. `App::poll` clears it at the next frame.
    pub pressed: Option<Node>,
    /// The serial the next new step gets.
    pub next_serial: u32,
    /// The largest step id seen since the editor opened; a new step's goes above it, and it
    /// never comes down, so a removed step's id isn't given out again.
    pub last_id: u32,
    pub hover_card: Option<Node>,
    /// The line under the pointer: `Selected::Line` or `Selected::Branch`.
    pub hover_line: Option<Selected>,
    /// Where the zoom and undo controls were drawn, in window points.
    pub zoom_rect: [f32; 4],
    pub panel_floating: bool,
    pub paused: bool,
    pub confirm_delete: bool,
    pub error: Option<String>,
    /// Its latest runs, newest first, as last read; why they couldn't be read.
    pub runs: Vec<Run>,
    pub runs_error: Option<String>,
    /// The past run picked in the panel, whose end the canvas marks in place of the live run.
    pub selected_run: Option<RunId>,
    /// Undo and redo; a new editor starts with none.
    pub history: History,
    /// A new workflow's start chooser is done with: Blank, a template or a file was chosen. Undo
    /// puts it back.
    pub started: bool,
    /// Where a new workflow's steps came from, when a template or a file filled them: which
    /// words its Agents group and Paused use.
    pub origin: Option<Origin>,
    /// The slots ([`StepFields::slot`]) someone picked an agent for in the Agents group: a new
    /// channel keeps those picks when it has the agent.
    pub hand_picks: Vec<String>,
    /// Why the last file couldn't be imported, under Import a file.
    pub import_error: Option<String>,
    /// What an export or an import just did, in the footer: "Saved to notes.rtveli-workflow.json."
    pub notice: Option<String>,
}

/// One step's fields.
pub struct StepFields {
    /// The step's id, kept so it stays the same step when saved. A step added in the editor gets
    /// one at once, so a branch can lead to it before it's saved.
    pub id: StepId,
    /// Where it sits on the canvas.
    pub at: Point,
    /// The step that runs after it; `None` ends the workflow.
    pub next: Option<usize>,
    /// Where the run goes if an approval is rejected, an agent's step fails or its answer is
    /// no; `None` stops it. Waits and posts have none.
    pub branch: Option<usize>,
    /// A Run at once's lines after the first (which is `next`): where each starts, `None` for
    /// one that leads nowhere. Empty for other kinds.
    pub also: Vec<Option<usize>>,
    /// Which card it is while the editor is open, for its keys: unlike its index it stays the
    /// same when another step is removed, and unlike `id` a new step has one.
    pub serial: u32,
    pub kind: StepType,
    pub agent: Option<AgentId>,
    /// What to do, check, ask or post; unused by a Wait.
    pub text: TextEdit,
    /// A Wait's: until a time of day rather than for some minutes. Both are kept as typed, so
    /// switching back and forth loses neither.
    pub until: bool,
    pub minutes: TextEdit,
    pub time: TextEdit,
    /// The agent a template or an imported file names for it (a role like "Writer", or the
    /// agent's name where the file came from), while the workflow is new: one pick in the Agents
    /// group fills every step naming it.
    pub slot: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepType {
    Ask,
    Decide,
    Approve,
    Wait,
    Post,
    /// "Run at once": its lines run at the same time.
    Split,
    /// "Wait for all": where a Run at once's lines meet. It comes with its Split, never alone.
    Join,
}

impl StepType {
    /// The kinds that are one card each, in the palette's order.
    #[cfg(test)]
    pub const ALL: [StepType; 5] = [StepType::Ask, StepType::Decide, StepType::Approve, StepType::Wait, StepType::Post];

    /// The palette's chips, in order: each kind of card, and Run at once, which brings its Wait
    /// for all.
    pub const PALETTE: [StepType; 6] =
        [StepType::Ask, StepType::Decide, StepType::Approve, StepType::Wait, StepType::Post, StepType::Split];

    /// Its place in [`Self::PALETTE`], which is its chip's.
    pub fn index(self) -> usize {
        Self::PALETTE.iter().position(|&k| k == self).unwrap_or(0)
    }

    /// The word its keys use: `palette-{word}`, `palette-add-{word}`.
    pub fn word(self) -> &'static str {
        match self {
            StepType::Ask => "ask",
            StepType::Decide => "decide",
            StepType::Approve => "approval",
            StepType::Wait => "wait",
            StepType::Post => "post",
            StepType::Split => "split",
            StepType::Join => "join",
        }
    }

    /// Whether an agent does it.
    pub fn has_agent(self) -> bool {
        matches!(self, StepType::Ask | StepType::Decide)
    }

    /// Whether it can go elsewhere than its next step: when it fails, is rejected or answered no.
    pub fn has_branch(self) -> bool {
        matches!(self, StepType::Ask | StepType::Decide | StepType::Approve)
    }
}

/// How long a new Wait waits, and the time a Wait until starts at.
const MINUTES: &str = "30";
const TIME: &str = "09:00";

impl StepFields {
    pub(super) fn new(kind: StepType, agent: Option<AgentId>) -> StepFields {
        StepFields {
            id: StepId::default(),
            at: Point::default(),
            next: None,
            branch: None,
            also: Vec::new(),
            serial: 0,
            kind,
            agent: agent.filter(|_| kind.has_agent()),
            text: TextEdit::new(""),
            until: false,
            minutes: TextEdit::new(MINUTES),
            time: TextEdit::new(TIME),
            slot: None,
        }
    }

    fn of(step: &Step) -> StepFields {
        let kind = match step.kind {
            StepKind::Ask { .. } => StepType::Ask,
            StepKind::Decide { .. } => StepType::Decide,
            StepKind::Approve { .. } => StepType::Approve,
            StepKind::Wait { .. } => StepType::Wait,
            StepKind::Post { .. } => StepType::Post,
            StepKind::Split { .. } => StepType::Split,
            StepKind::Join {} => StepType::Join,
        };
        let (until, minutes, time) = match step.kind {
            StepKind::Wait { wait: WaitFor::Minutes { minutes } } => (false, minutes.to_string(), TIME.to_string()),
            StepKind::Wait { wait: WaitFor::Until { hour, minute } } => {
                (true, MINUTES.to_string(), format!("{hour:02}:{minute:02}"))
            }
            _ => (false, MINUTES.to_string(), TIME.to_string()),
        };
        StepFields {
            id: step.id,
            at: step.at.unwrap_or_default(),
            next: None,
            branch: None,
            also: Vec::new(),
            serial: 0,
            kind,
            agent: step.agent(),
            text: TextEdit::new(step.text()),
            until,
            minutes: TextEdit::new(minutes),
            time: TextEdit::new(time),
            slot: None,
        }
    }

    /// A copy with the same fields and none of their focus or typing history.
    pub(super) fn copy(&self) -> StepFields {
        StepFields {
            id: self.id,
            at: self.at,
            next: self.next,
            branch: self.branch,
            also: self.also.clone(),
            serial: self.serial,
            kind: self.kind,
            agent: self.agent,
            text: TextEdit::new(self.text.text.clone()),
            until: self.until,
            minutes: TextEdit::new(self.minutes.text.clone()),
            time: TextEdit::new(self.time.text.clone()),
            slot: self.slot.clone(),
        }
    }

    /// How long a Wait waits, as typed; `None` when it can't be read.
    pub fn wait(&self) -> Option<WaitFor> {
        if self.until {
            parse_time(&self.time.text).map(|(hour, minute)| WaitFor::Until { hour, minute })
        } else {
            self.minutes.text.trim().parse().ok().map(|minutes| WaitFor::Minutes { minutes })
        }
    }
}

impl WorkflowEditor {
    fn for_new(channel: Option<ChannelId>) -> WorkflowEditor {
        let mut editor = WorkflowEditor {
            name: focused(""),
            channel,
            days: vec![Weekday::Monday],
            time: TextEdit::new("09:00"),
            ..WorkflowEditor::default()
        };
        editor.lay_out(&[]);
        editor
    }

    fn for_workflow(workflow: &Workflow) -> WorkflowEditor {
        WorkflowEditor { workflow: Some(workflow.id), ..WorkflowEditor::of_spec(&workflow.spec) }
    }

    /// The fields for `spec`, as a workflow not saved yet: what [`Self::for_workflow`] opens, and
    /// what a template or a file fills a new workflow with.
    pub(super) fn of_spec(spec: &WorkflowSpec) -> WorkflowEditor {
        let (days, time) = match spec.schedule() {
            Some(s) => (s.days.clone(), format!("{:02}:{:02}", s.hour, s.minute)),
            None => (vec![Weekday::Monday], "09:00".to_string()),
        };
        let (repo, label, pull_requests) = match &spec.trigger {
            Some(Trigger::GitHub { repo, event, label }) => {
                (repo.clone(), label.clone().unwrap_or_default(), *event == GitHubEvent::PullRequestOpened)
            }
            _ => (String::new(), String::new(), false),
        };
        let mut steps: Vec<_> = spec.steps.iter().map(StepFields::of).collect();
        let count = steps.len();
        for (i, step) in steps.iter_mut().enumerate() {
            step.next = spec.next_of(i);
            step.branch = spec.steps[i].branch().and_then(|id| spec.step_index(id));
            step.also = spec.steps[i].also().iter().map(|&id| spec.step_index(id)).collect();
            step.serial = i as u32;
        }
        let mut editor = WorkflowEditor {
            name: focused(&spec.name),
            channel: Some(spec.channel),
            when: When::of(spec.trigger.as_ref()),
            days,
            time: TextEdit::new(time),
            repo: TextEdit::new(repo),
            label: TextEdit::new(label),
            pull_requests,
            steps,
            first: (count > 0).then_some(0),
            next_serial: count as u32,
            last_id: spec.steps.iter().map(|s| s.id.0).max().unwrap_or(0),
            paused: !spec.enabled,
            ..WorkflowEditor::default()
        };
        let placed: Vec<bool> = spec.steps.iter().map(|s| s.at.is_some()).collect();
        editor.lay_out(&placed);
        if let Some(at) = spec.start_at {
            editor.start_at = at;
        }
        editor
    }

    /// Every field in one line, valid or not, to tell whether the form changed since it opened.
    pub(crate) fn print(&self) -> String {
        let steps: Vec<_> = self
            .steps
            .iter()
            .map(|s| {
                let wait = (s.until, s.minutes.text.as_str(), s.time.text.as_str());
                (s.kind, s.agent, s.text.text.as_str(), wait, s.at, s.next, s.branch, &s.also)
            })
            .collect();
        let fields = (&self.name.text, self.channel, self.when, &self.days, &self.time.text, self.paused);
        let github = (&self.repo.text, &self.label.text, self.pull_requests);
        format!("{:?}", (fields, github, steps, self.first, self.start_at))
    }

    /// The workflow the form describes, or what to fix first. Steps are saved in the order they're
    /// numbered (see `order`), which the model puts them in; `name_of` names an agent for a step
    /// nothing reaches.
    pub fn spec(&self, name_of: impl Fn(AgentId) -> Option<String>) -> Result<WorkflowSpec, String> {
        let channel = self.channel.ok_or_else(|| tr("Choose the channel it runs in."))?;
        let trigger = match self.when {
            When::Schedule => {
                let (hour, minute) = parse_time(&self.time.text).ok_or_else(|| tr("Enter the time like 09:00."))?;
                if self.days.is_empty() {
                    return Err(tr("Choose at least one day."));
                }
                Some(Trigger::Schedule(Schedule { days: self.days.clone(), hour, minute }))
            }
            // The core checks the repository's name and the label's length, in the same words.
            _ => self.trigger(),
        };
        let order = self.order();
        if let Some(loose) = self.steps.iter().enumerate().find(|(i, _)| !order.contains(i)).map(|(_, s)| s) {
            let name = match loose.kind {
                StepType::Ask => loose.agent.and_then(&name_of).unwrap_or_else(|| tr("Ask an agent")),
                StepType::Decide => loose.agent.and_then(&name_of).unwrap_or_else(|| tr("Let an agent decide")),
                StepType::Approve => tr("Your approval"),
                StepType::Wait => tr("Wait"),
                StepType::Post => tr("Post a message"),
                StepType::Split => tr("Run at once"),
                StepType::Join => tr("Wait for all"),
            };
            return Err(trf(
                "\u{201c}{name}\u{201d} isn't connected to the other steps. Connect it or remove it.",
                &[("name", &name)],
            ));
        }
        let (graph, cards) = self.graph(|i| self.steps[i].id);
        let steps = graph
            .steps
            .into_iter()
            .zip(cards)
            .map(|(linked, i)| {
                let step = &self.steps[i];
                let branch = linked.branch();
                let text = step.text.text.clone();
                let number = order.iter().position(|&o| o == i).map_or(0, |p| p + 1);
                let kind = match (step.kind, step.agent) {
                    (StepType::Ask | StepType::Decide, None) if step.slot.is_some() => {
                        let slot = step.slot.clone().unwrap_or_default();
                        return Err(trf("Choose an agent for \u{201c}{slot}\u{201d}.", &[("slot", &slot)]));
                    }
                    (StepType::Ask | StepType::Decide, None) => {
                        return Err(trf("Choose the agent for step {number}.", &[("number", &number.to_string())]));
                    }
                    (StepType::Ask, Some(agent)) => StepKind::Ask { agent, text, on_fail: branch },
                    (StepType::Decide, Some(agent)) => StepKind::Decide { agent, question: text, on_no: branch },
                    (StepType::Approve, _) => StepKind::Approve { text, on_reject: branch },
                    (StepType::Post, _) => StepKind::Post { text },
                    // A line that leads nowhere can't be saved: the model has no word for it.
                    (StepType::Split, _) if step.next.is_none() || step.also.contains(&None) => {
                        return Err(trf(
                            "A line from step {number} never reaches Wait for all.",
                            &[("number", &number.to_string())],
                        ));
                    }
                    (StepType::Split | StepType::Join, _) => linked.kind.clone(),
                    // The core checks a wait it can read; one it can't gets the same words.
                    (StepType::Wait, _) => match step.wait() {
                        Some(wait) => StepKind::Wait { wait },
                        None if step.until => {
                            return Err(trf(
                                "Step {number} needs a time between 00:00 and 23:59.",
                                &[("number", &number.to_string())],
                            ));
                        }
                        None => {
                            return Err(trf(
                                "Step {number} can wait from 1 minute to 7 days.",
                                &[("number", &number.to_string())],
                            ));
                        }
                    },
                };
                Ok(Step { at: Some(step.at), kind, ..linked })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut spec = WorkflowSpec {
            name: self.name.text.clone(),
            channel,
            trigger,
            steps,
            enabled: !self.paused,
            start_at: Some(self.start_at),
        };
        spec.put_in_order();
        // The core checks it all again; the lines' errors are said here in the person's words.
        if let Some(words) = spec.validate().err().as_ref().and_then(super::workflow_canvas::split_error) {
            return Err(words);
        }
        Ok(spec)
    }
}

impl WorkflowEditor {
    /// The trigger the form describes, as far as it can be read: a schedule whose time can't be
    /// read yet is none, for the Start card to say "When you press Run now" until it can.
    pub fn trigger(&self) -> Option<Trigger> {
        match self.when {
            When::Hand => None,
            When::Schedule => parse_time(&self.time.text)
                .filter(|_| !self.days.is_empty())
                .map(|(hour, minute)| Trigger::Schedule(Schedule { days: self.days.clone(), hour, minute })),
            When::GitHub => Some(Trigger::GitHub {
                repo: self.repo.text.trim().to_string(),
                event: if self.pull_requests { GitHubEvent::PullRequestOpened } else { GitHubEvent::IssueOpened },
                label: Some(self.label.text.trim().to_string()).filter(|l| !l.is_empty()),
            }),
            When::Webhook => Some(Trigger::Webhook {}),
            // Saved as it came: the core keeps what it stands for.
            When::Unknown => Some(Trigger::Unknown),
        }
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
            .map(|c| c.id);
        self.workflow_editor = WorkflowEditor::for_new(channel);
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

    /// Press a past run to mark where it ended on the canvas; press it again to stop. The run
    /// going on now isn't picked: the canvas shows it already.
    pub fn select_workflow_run(&mut self, run: RunId) {
        let editor = &mut self.workflow_editor;
        let active = editor.workflow.and_then(|w| self.core.active_run(w)).map(|r| r.id);
        if Some(run) == active {
            return;
        }
        editor.selected_run = if editor.selected_run == Some(run) { None } else { Some(run) };
    }

    /// Back from a past run to the run going on now, if there is one.
    pub fn clear_workflow_run(&mut self) {
        self.workflow_editor.selected_run = None;
    }

    /// The run the canvas shows: the past one picked in the panel, else the one going on now.
    /// True for a past one.
    pub fn shown_run(&self) -> Option<(&Run, bool)> {
        let editor = &self.workflow_editor;
        let picked = editor.selected_run.and_then(|id| editor.runs.iter().find(|r| r.id == id));
        if let Some(run) = picked {
            return Some((run, true));
        }
        self.core.active_run(editor.workflow?).map(|run| (run, false))
    }

    /// The pill's Show: bring the card the run going on now is at into the middle, selected.
    pub fn show_run_card(&mut self) {
        let Some(step) = self.shown_run().filter(|(_, past)| !past).and_then(|(run, _)| self.run_card(run)) else {
            return;
        };
        self.workflow_editor.centre_on(Node::Step(step));
        self.select_card(Node::Step(step));
    }

    /// A row of a run's steps in the panel: select its card, brought to the middle when it's out
    /// of view.
    pub fn show_path_step(&mut self, step: usize) {
        let editor = &mut self.workflow_editor;
        let camera = &editor.camera;
        if !editor.in_view_at(Node::Step(step), camera.offset, camera.zoom, camera.size) {
            editor.centre_on(Node::Step(step));
        }
        self.select_card(Node::Step(step));
    }

    /// The card `run` is (or ended) at: the draft's step with its step's id, or for a run saved
    /// before steps had ids, the step at its place in the saved workflow. `None` when the draft
    /// has no such step, because it was removed.
    pub fn run_card(&self, run: &Run) -> Option<usize> {
        self.card_at(run.step_id, run.step)
    }

    /// The card a line of a run is at, as [`Self::run_card`] finds a run's.
    pub fn thread_card(&self, thread: &Thread) -> Option<usize> {
        self.card_at(thread.step_id, thread.step)
    }

    fn card_at(&self, step_id: StepId, step: usize) -> Option<usize> {
        let editor = &self.workflow_editor;
        let id = if step_id == StepId::default() {
            let saved = self.core.workflow(editor.workflow?)?;
            saved.spec.steps.get(step)?.id
        } else {
            step_id
        };
        if id == StepId::default() {
            return (step < editor.steps.len()).then_some(step);
        }
        editor.steps.iter().position(|s| s.id == id)
    }

    pub fn set_workflow_channel(&mut self, channel: ChannelId) {
        let editor = &mut self.workflow_editor;
        editor.channel = Some(channel);
        // Agents from another channel can't do steps here. A new workflow's slots are matched
        // again as a whole, keeping the picks made by hand.
        let members = self.core.channel(channel).map(|c| c.spec.members.clone()).unwrap_or_default();
        let new = editor.workflow.is_none();
        for step in editor.steps.iter_mut().filter(|s| !(new && s.slot.is_some())) {
            if step.agent.is_some_and(|a| !members.contains(&a)) {
                step.agent = members.first().copied();
            }
        }
        self.match_slots();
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

    pub fn save_workflow(&mut self) {
        // What changed just now is its own undo step, before the save takes ids for new steps.
        self.workflow_editor.record();
        let core = &self.core;
        let spec = match self.workflow_editor.spec(|a| core.agent(a).map(|a| a.name().to_string())) {
            Ok(spec) => spec,
            Err(why) => return self.workflow_editor.error = Some(why),
        };
        let command = match self.workflow_editor.workflow {
            Some(workflow) => Command::UpdateWorkflow { workflow, spec },
            None => Command::CreateWorkflow { spec },
        };
        match self.core.execute(command) {
            Ok(outcome) => {
                match outcome {
                    Outcome::WorkflowCreated(id) => self.workflow_editor.workflow = Some(id),
                    Outcome::WorkflowHook { workflow, token } => {
                        self.workflow_editor.workflow = Some(workflow);
                        self.show_workflow_hook(workflow, &token);
                    }
                    _ => {}
                }
                // An address shown before belonged to a webhook it no longer starts from.
                if self.workflow_editor.when != When::Webhook {
                    self.workflow_editor.hook = None;
                }
                self.workflow_editor.confirm_renew = false;
                self.keep_step_ids();
                self.workflow_editor.saved();
                self.workflow_editor.error = None;
                self.form_kept();
            }
            Err(e) => self.workflow_editor.error = Some(e.to_string()),
        }
    }

    /// The core gives a step without an id one as it saves it: take them back, so each step keeps
    /// its own on the next save rather than ids following the order. The saved steps are in the
    /// editor's `order`.
    fn keep_step_ids(&mut self) {
        let Some(saved) = self.workflow_editor.workflow.and_then(|id| self.core.workflow(id)) else { return };
        let ids: Vec<_> = saved.spec.steps.iter().map(|s| s.id).collect();
        let editor = &mut self.workflow_editor;
        for (i, id) in editor.order().into_iter().zip(ids) {
            editor.steps[i].id = id;
            editor.last_id = editor.last_id.max(id.0);
        }
    }

    /// Save the form, then start the workflow and show its channel.
    pub fn run_workflow(&mut self) {
        self.run_saved(None);
    }

    /// Save the form, then start the workflow at the step with `serial`, or at its first, and
    /// show its channel.
    pub(super) fn run_saved(&mut self, serial: Option<u32>) {
        self.save_workflow();
        if self.workflow_editor.error.is_some() {
            return;
        }
        let Some(workflow) = self.workflow_editor.workflow else { return };
        // Saving gave new steps their ids: the step's is read after it.
        let from_step = match serial {
            Some(serial) => match self.workflow_editor.steps.iter().find(|s| s.serial == serial) {
                Some(step) => Some(step.id),
                None => return,
            },
            None => None,
        };
        match self.core.execute(Command::RunWorkflow { workflow, from_step }) {
            Ok(_) => {
                if let Some(channel) = self.core.workflow(workflow).map(|w| w.spec.channel) {
                    self.open_channel(channel);
                }
            }
            Err(e) => self.workflow_editor.error = Some(e.to_string()),
        }
    }

    /// Show a webhook address just made, once: the server's address, the workflow's, and the
    /// token, which is never shown again.
    fn show_workflow_hook(&mut self, workflow: WorkflowId, token: &str) {
        let base = self.core.server_url().unwrap_or_default();
        let address = format!("{base}/api/workflows/{}/hook/{token}", workflow.0);
        let name = self.core.workflow(workflow).map(|w| w.name().to_string()).unwrap_or_default();
        self.workflow_editor.hook = Some(Secret { name, address });
        self.copied = None;
    }

    pub fn copy_workflow_hook(&mut self, tx: &mut rune::Tx) {
        if let Some(secret) = self.workflow_editor.hook.clone() {
            self.copy(WORKFLOW_HOOK_COPIED.into(), &secret.address, tx);
        }
    }

    /// The first press asks; the second makes a new address, shown once, and the old one stops
    /// working at once.
    pub fn renew_workflow_hook(&mut self) {
        let Some(workflow) = self.workflow_editor.workflow else { return };
        if !self.workflow_editor.confirm_renew {
            self.workflow_editor.confirm_renew = true;
            return;
        }
        self.workflow_editor.confirm_renew = false;
        match self.core.execute(Command::RenewWorkflowHook { workflow }) {
            Ok(Outcome::WorkflowHook { workflow, token }) => {
                self.show_workflow_hook(workflow, &token);
                self.workflow_editor.error = None;
            }
            Ok(other) => {
                self.workflow_editor.error =
                    Some(trf("The server answered {answer}.", &[("answer", &format!("{other:?}"))]))
            }
            Err(e) => self.workflow_editor.error = Some(e.to_string()),
        }
    }

    pub fn cancel_renew_workflow_hook(&mut self) {
        self.workflow_editor.confirm_renew = false;
    }

    /// Ask GitHub again now rather than within the minute.
    pub fn check_github_again(&mut self) {
        let Some(workflow) = self.workflow_editor.workflow else { return };
        if let Err(e) = self.core.execute(Command::CheckGitHub { workflow }) {
            self.workflow_editor.error = Some(e.to_string());
        }
    }

    pub fn set_workflow_when(&mut self, when: When) {
        self.workflow_editor.when = when;
    }

    /// Open or close the Insert field menu by step `i`'s text.
    pub fn toggle_fields_menu(&mut self, i: usize) {
        let editor = &mut self.workflow_editor;
        editor.fields_menu = if editor.fields_menu == Some(i) { None } else { Some(i) };
    }

    pub fn close_fields_menu(&mut self) {
        self.workflow_editor.fields_menu = None;
    }

    /// Put `{{name}}` where the caret was in the open menu's step text, and give the text its
    /// focus back, after it.
    pub fn insert_field(&mut self, name: &str) {
        let editor = &mut self.workflow_editor;
        let Some(step) = editor.fields_menu.take().and_then(|i| editor.steps.get_mut(i)) else { return };
        step.text.insert(&format!("{{{{{name}}}}}"));
        step.text.focused = true;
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
    fn steps_are_numbered_by_their_place_in_a_saved_workflow() {
        use rtveli_core::model::Next;
        let ask = |id, text: &str, on_fail| Step {
            id: StepId(id),
            kind: StepKind::Ask { agent: AgentId(1), text: text.into(), on_fail },
            ..Step::approve("")
        };
        // As the web form lists them: A fails to D; B ends, a rejection goes to C; C goes on to D.
        let reject = StepKind::Approve { text: "B".into(), on_reject: Some(StepId(3)) };
        let steps = vec![
            ask(1, "A", Some(StepId(4))),
            Step { id: StepId(2), next: Next::End, kind: reject, ..Step::approve("") },
            ask(3, "C", None),
            ask(4, "D", None),
        ];
        let mut spec = WorkflowSpec {
            name: "Ship".into(),
            channel: ChannelId(1),
            trigger: None,
            steps,
            enabled: true,
            start_at: None,
        };
        spec.put_in_order();
        let workflow = Workflow { id: WorkflowId(1), spec: spec.clone() };
        let editor = WorkflowEditor::for_workflow(&workflow);
        let numbers: Vec<_> = (0..4).map(|i| editor.number(i)).collect();
        assert_eq!(numbers, [Some(1), Some(2), Some(3), Some(4)]);
        let saved = editor.spec(|_| None).unwrap_or_else(|e| panic!("{e}"));
        let links = |spec: &WorkflowSpec| spec.steps.iter().map(|s| (s.id, s.next, s.branch())).collect::<Vec<_>>();
        assert_eq!(links(&saved), links(&spec), "saved again as it was");
    }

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
