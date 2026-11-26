//! A new workflow's start chooser, templates and files: Blank, a template or an imported file
//! fills the editor, and the Agents group matches the agents they name to the channel's. Also
//! exporting a saved workflow to a file, and starting a run from one of its steps.

use std::collections::BTreeMap;
use std::path::Path;

use rtveli_core::model::{AgentId, ChannelKind, WorkflowId};
use rtveli_core::workflow_file::{
    self, Damage, FileError, MAX_FILE_BYTES, MAX_FILE_STEPS, Origin, Part, Slot, WorkflowFile, from_file,
    hinted_channel, into_spec, members_of, suggest, to_file,
};
use rtveli_i18n::{tr, trf};
use rune::{FileDialogOptions, PointerPress, Tx};

use super::workflow::{StepType, WorkflowEditor};
use super::workflow_canvas::Node;
use super::{App, MenuTarget, Pane};

impl WorkflowEditor {
    /// Whether the canvas shows the start chooser: a new workflow with no steps, before Blank, a
    /// template or a file was chosen.
    pub fn shows_starter(&self) -> bool {
        self.workflow.is_none() && self.steps.is_empty() && !self.started
    }

    /// The agents its steps name, each once, in the order the steps are numbered (loose steps
    /// last): the Agents group's rows. Only a new workflow has them.
    pub fn slots(&self) -> Vec<String> {
        if self.workflow.is_some() {
            return Vec::new();
        }
        let order = self.order();
        let loose = (0..self.steps.len()).filter(|i| !order.contains(i));
        let mut slots: Vec<String> = Vec::new();
        for i in order.iter().copied().chain(loose) {
            if let Some(slot) = self.steps[i].slot.as_ref().filter(|s| !slots.contains(s)) {
                slots.push(slot.clone());
            }
        }
        slots
    }

    /// Who does the steps naming `slot`: the first such step's agent.
    pub fn slot_pick(&self, slot: &str) -> Option<AgentId> {
        self.steps.iter().find(|s| s.slot.as_deref() == Some(slot)).and_then(|s| s.agent)
    }

    fn set_slot(&mut self, slot: &str, agent: Option<AgentId>) {
        for step in self.steps.iter_mut().filter(|s| s.slot.as_deref() == Some(slot)) {
            step.agent = agent;
        }
    }
}

/// What went wrong with a workflow file, in the person's words.
pub fn file_error_words(error: &FileError) -> String {
    match error {
        FileError::NotAWorkflow => tr("This isn't a Rtveli workflow file."),
        FileError::Newer => tr("This workflow was saved by a newer Rtveli. Update Rtveli to import it."),
        FileError::Damaged(damage) => trf("This workflow file is damaged: {why}.", &[("why", &damage_words(damage))]),
        FileError::TooManySteps(count) => trf(
            "This workflow file has more steps than Rtveli can open ({count}; up to {most}).",
            &[("count", &count.to_string()), ("most", &MAX_FILE_STEPS.to_string())],
        ),
        FileError::TooBig => trf(
            "This file is too big to be a workflow: workflow files are up to {size} KB.",
            &[("size", &(MAX_FILE_BYTES / 1024).to_string())],
        ),
        FileError::NoAgent(number) => {
            trf("Step {number} has no agent. Choose one, then export.", &[("number", &number.to_string())])
        }
        FileError::NoPick(slot) => trf("Choose an agent for \u{201c}{slot}\u{201d}.", &[("slot", slot)]),
    }
}

/// What's wrong with a damaged file, to follow "This workflow file is damaged:".
fn damage_words(damage: &Damage) -> String {
    let step = |step: &usize| step.to_string();
    match damage {
        Damage::BadVersion => tr("its version isn't one Rtveli writes"),
        Damage::NoName => tr("it has no name"),
        Damage::BadChannel => tr("its channel isn't a name"),
        Damage::BadTrigger => tr("how it starts can't be read"),
        Damage::BadStartAt => tr("where its Start card sits can't be read"),
        Damage::NoSteps => tr("it has no steps"),
        Damage::NotAStep { step: n } => trf("step {step} isn't a step", &[("step", &step(n))]),
        Damage::NoType { step: n } => trf("step {step} has no type", &[("step", &step(n))]),
        Damage::UnknownKind { step: n } => {
            trf("step {step} is a kind of step this Rtveli doesn't know", &[("step", &step(n))])
        }
        Damage::NoId { step: n } => trf("step {step} has no id", &[("step", &step(n))]),
        Damage::Missing { step: n, what } => {
            let what = match what {
                Part::Text => tr("text"),
                Part::Question => tr("question"),
                Part::Agent => tr("agent"),
                Part::Wait => tr("time to wait"),
                Part::Lines => tr("lines"),
            };
            trf("step {step} has no {what}", &[("step", &step(n)), ("what", &what)])
        }
        Damage::Unreadable { step: n } => trf("step {step} can't be read", &[("step", &step(n))]),
        Damage::DuplicateId { id } => trf("two steps have the id {id}", &[("id", &id.to_string())]),
        Damage::DanglingLink { step: n, .. } => {
            trf("step {step} goes to a step that isn't in the file", &[("step", &step(n))])
        }
        Damage::SplitInSplit { step: n } => {
            trf("step {step} is a Run at once inside another one", &[("step", &step(n))])
        }
    }
}

/// A file's name, for saying where it went: the name alone, not its folder.
fn shown_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// The file dialog's filter for workflow files.
fn filtered(options: FileDialogOptions) -> FileDialogOptions {
    options.filter(tr("Rtveli workflow"), &["json"])
}

impl App {
    /// Blank in the start chooser: just the Start card, with today's empty slot.
    pub fn start_blank(&mut self) {
        let editor = &mut self.workflow_editor;
        editor.started = true;
        editor.origin = None;
        editor.import_error = None;
    }

    /// A template in the start chooser: the editor fills with its name, trigger and steps, its
    /// agents matched to the channel's.
    pub fn start_from_template(&mut self, id: &str) {
        let Some(offered) = super::templates::template(id) else { return };
        self.fill_from_file(&offered.template.file, Origin::Template, offered.title);
    }

    /// Fill the new workflow from `file`, in one undo step: its name, trigger, steps and their
    /// places, and each agent it names matched to the channel's. An imported file picks the
    /// channel it names, when there's one by that name here, and starts paused.
    pub fn fill_from_file(&mut self, file: &WorkflowFile, origin: Origin, name: String) {
        let hinted = match origin {
            Origin::Import => {
                hinted_channel(file, self.core.channels().iter().filter(|c| c.kind == ChannelKind::Group))
            }
            Origin::Template => None,
        };
        let channel = hinted.or(self.workflow_editor.channel);
        // Every slot gets a stand-in for now: the steps are made first, and matched after.
        let stand_ins: BTreeMap<String, AgentId> = file.slots().into_iter().map(|s| (s.name, AgentId(0))).collect();
        let spec = match into_spec(file, &stand_ins, channel.unwrap_or(rtveli_core::model::ChannelId(0)), origin) {
            Ok(spec) => spec,
            Err(e) => {
                self.workflow_editor.import_error = Some(file_error_words(&e));
                return;
            }
        };
        let filled = WorkflowEditor::of_spec(&spec);
        let editor = &mut self.workflow_editor;
        editor.name.replace_text(name);
        editor.channel = channel;
        editor.when = filled.when;
        editor.days = filled.days;
        editor.time.replace_text(filled.time.text.clone());
        editor.repo.replace_text(filled.repo.text.clone());
        editor.label.replace_text(filled.label.text.clone());
        editor.pull_requests = filled.pull_requests;
        editor.paused = filled.paused;
        editor.steps = filled.steps;
        editor.first = filled.first;
        editor.start_at = filled.start_at;
        editor.next_serial = filled.next_serial;
        editor.last_id = editor.last_id.max(filled.last_id);
        // The file's steps are made in its order, one card each.
        for (step, from) in editor.steps.iter_mut().zip(&file.steps) {
            step.slot = from.kind.agent().map(String::from);
            step.agent = None;
        }
        editor.started = true;
        editor.origin = Some(origin);
        editor.hand_picks.clear();
        editor.import_error = None;
        editor.notice = file
            .trigger_unknown
            .then(|| tr("This file starts in a way this Rtveli doesn't know, so it starts by hand."));
        editor.select(None);
        editor.fit();
        self.match_slots();
        // A step with nobody to do it would be hidden behind the narrow window's panel toggle.
        let editor = &mut self.workflow_editor;
        if editor.narrow() && editor.slots().iter().any(|slot| editor.slot_pick(slot).is_none()) {
            editor.panel_floating = true;
        }
    }

    /// Match each slot to the channel's agents again: by name, else the channel's only agent,
    /// else nobody. A pick made by hand stays while the channel has its agent.
    pub(super) fn match_slots(&mut self) {
        let slots = self.workflow_editor.slots();
        if slots.is_empty() {
            return;
        }
        let agents = self.core.agents();
        let members = self
            .workflow_editor
            .channel
            .and_then(|c| self.core.channel(c))
            .map(|c| members_of(c, agents))
            .unwrap_or_default();
        let wanted: Vec<Slot> = slots.iter().map(|name| Slot { name: name.clone(), steps: 0 }).collect();
        let picks = suggest(&wanted, members.iter().copied());
        let editor = &mut self.workflow_editor;
        for (slot, pick) in slots.iter().zip(picks) {
            let kept = editor.slot_pick(slot).filter(|a| members.iter().any(|m| m.id == *a));
            if editor.hand_picks.contains(slot) && kept.is_some() {
                editor.set_slot(slot, kept);
            } else {
                editor.hand_picks.retain(|s| s != slot);
                editor.set_slot(slot, pick);
            }
        }
    }

    /// An agent chosen for a slot in the Agents group: every step naming it gets that agent.
    pub fn pick_slot_agent(&mut self, slot: &str, agent: AgentId) {
        let editor = &mut self.workflow_editor;
        editor.set_slot(slot, Some(agent));
        if !editor.hand_picks.iter().any(|s| s == slot) {
            editor.hand_picks.push(slot.to_string());
        }
    }

    /// Import a file… in the start chooser: ask which file.
    pub fn import_workflow(&mut self, tx: &mut Tx) {
        let options = filtered(FileDialogOptions { title: tr("Import a workflow"), ..FileDialogOptions::default() });
        tx.open_file(options, |s: &mut App, answer, _| match answer {
            Ok(Some(path)) => s.import_workflow_from(&path),
            Ok(None) => {}
            Err(e) => s.workflow_editor.import_error = Some(e.to_string()),
        });
    }

    /// The palette's Import a workflow…: a new workflow, then the file dialog.
    pub fn new_workflow_from_file(&mut self, tx: &mut Tx) {
        self.new_workflow();
        if self.pane == Pane::WorkflowEditor && self.workflow_editor.shows_starter() {
            self.import_workflow(tx);
        }
    }

    /// Fill the new workflow from the file at `path`; what's wrong with it shows under Import a
    /// file…, and the chooser stays.
    pub fn import_workflow_from(&mut self, path: &Path) {
        let couldnt = |e: &dyn std::fmt::Display| {
            trf("Couldn't read {file}: {why}", &[("file", &shown_name(path)), ("why", &e.to_string())])
        };
        let read = std::fs::metadata(path).map_err(|e| couldnt(&e)).and_then(|meta| {
            // Not read whole when it's too big to be one.
            if meta.len() > MAX_FILE_BYTES as u64 {
                return Err(file_error_words(&FileError::TooBig));
            }
            let bytes = std::fs::read(path).map_err(|e| couldnt(&e))?;
            let text = String::from_utf8(bytes).map_err(|_| file_error_words(&FileError::NotAWorkflow))?;
            from_file(&text).map_err(|e| file_error_words(&e))
        });
        match read {
            Ok(file) => {
                let name = file.name.clone();
                self.fill_from_file(&file, Origin::Import, name);
            }
            Err(why) => self.workflow_editor.import_error = Some(why),
        }
    }

    /// Export… in the editor's header: ask where to save the open workflow's file.
    pub fn export_open_workflow(&mut self, tx: &mut Tx) {
        if let Some(workflow) = self.workflow_editor.workflow {
            self.ask_export(workflow, tx);
        }
    }

    /// Export… in a workflow's menu in the list: open it, then ask where to save its file, so
    /// what the export did shows in its editor.
    pub fn export_workflow(&mut self, workflow: WorkflowId, tx: &mut Tx) {
        self.menu = None;
        if self.pane != Pane::WorkflowEditor || self.workflow_editor.workflow != Some(workflow) {
            self.edit_workflow(workflow);
        }
        if self.pane == Pane::WorkflowEditor && self.workflow_editor.workflow == Some(workflow) {
            self.ask_export(workflow, tx);
        }
    }

    fn ask_export(&mut self, workflow: WorkflowId, tx: &mut Tx) {
        if !self.core.place().can_manage() {
            return;
        }
        let Some(saved) = self.core.workflow(workflow) else { return };
        let options = filtered(FileDialogOptions {
            title: tr("Export the workflow"),
            file_name: Some(workflow_file::file_name(saved.name())),
            ..FileDialogOptions::default()
        });
        tx.save_file(options, move |s: &mut App, answer, _| match answer {
            Ok(Some(path)) => s.save_workflow_file(workflow, &path),
            Ok(None) => {}
            Err(e) => s.workflow_editor.error = Some(e.to_string()),
        });
    }

    /// Write the workflow as saved to `path`: unsaved changes in the editor aren't in it, and
    /// the footer says so.
    pub fn save_workflow_file(&mut self, workflow: WorkflowId, path: &Path) {
        let Some(saved) = self.core.workflow(workflow) else { return };
        let channel = self.core.channel(saved.spec.channel).map(|c| c.name().to_string());
        let written = to_file(&saved.spec, self.core.agents(), channel.as_deref())
            .map_err(|e| file_error_words(&e))
            .and_then(|file| {
                std::fs::write(path, file.to_json()).map_err(|e| {
                    trf("Couldn't save {file}: {why}", &[("file", &shown_name(path)), ("why", &e.to_string())])
                })
            });
        let editing = self.pane == Pane::WorkflowEditor && self.workflow_editor.workflow == Some(workflow);
        let unsaved = editing && self.form_opened != self.form_print();
        match written {
            Ok(()) => {
                let notice = if unsaved {
                    tr("Exported the saved version. Save to include your changes.")
                } else {
                    trf("Saved to {file}.", &[("file", &shown_name(path))])
                };
                self.workflow_editor.notice = Some(notice);
                self.workflow_editor.error = None;
            }
            Err(why) => self.workflow_editor.error = Some(why),
        }
    }

    /// Whether step `step` offers Run from this step: to someone who may run it, for a
    /// connected step that isn't a Wait for all.
    pub fn offers_run_from(&self, step: usize) -> bool {
        let editor = &self.workflow_editor;
        self.core.place().can_manage()
            && editor.number(step).is_some()
            && editor.steps.get(step).is_some_and(|s| s.kind != StepType::Join)
    }

    /// Why Run from this step can't run now: a run is going, or a new workflow can't be saved.
    pub fn run_from_why(&self) -> Option<String> {
        let editor = &self.workflow_editor;
        match editor.workflow {
            Some(workflow) => {
                self.core.active_run(workflow).map(|_| tr("It's already running. Wait for it to finish, or stop it."))
            }
            None => editor.spec(|a| self.core.agent(a).map(|a| a.name().to_string())).err(),
        }
    }

    /// Run from this step: save, then start a run at step `step`, and show its channel.
    pub fn run_from_step(&mut self, step: usize) {
        self.menu = None;
        let Some(serial) = self.workflow_editor.steps.get(step).map(|s| s.serial) else { return };
        self.run_saved(Some(serial));
    }

    /// A right-click on step `step`'s card: it's selected, and its menu opens.
    pub fn open_step_menu(&mut self, step: usize, at: PointerPress) {
        // Everything in it changes the workflow, which only owners may.
        if !self.core.place().can_manage() {
            return;
        }
        let Some(serial) = self.workflow_editor.steps.get(step).map(|s| s.serial) else { return };
        self.select_card(Node::Step(step));
        self.open_context(MenuTarget::WorkflowStep(serial), at);
    }
}
