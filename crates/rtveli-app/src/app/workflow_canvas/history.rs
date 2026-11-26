//! Undo and redo for the workflow being edited. The history keeps whole drafts. Rather than
//! each action pushing one, the draft is compared with how it was last seen at the start of
//! every frame (`App::poll`), before that frame's input is handled, so every way of changing it
//! (a drag, a key, a panel's picker, typing) is caught in one place, and the focus and selection
//! a change was made with are what that look sees. A drag counts once it's dropped; typing in
//! one field, and arrow moves of one card, join the step before them.

use rtveli_core::model::{AgentId, ChannelId, Point, StepId, Weekday};
use rune::{KeyEvent, TextEdit};

use super::{Node, Selected};
use crate::app::workflow::{StepFields, StepType, When, WorkflowEditor};
use crate::app::{App, Pane};

/// How many steps back undo goes.
const DEPTH: usize = 100;

/// Everything about the workflow that undo puts back: not the camera, the selection or a run.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    name: String,
    channel: Option<ChannelId>,
    when: When,
    days: Vec<Weekday>,
    time: String,
    repo: String,
    label: String,
    pull_requests: bool,
    paused: bool,
    steps: Vec<StepDraft>,
    first: Option<usize>,
    start_at: Point,
    started: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct StepDraft {
    id: StepId,
    at: Point,
    next: Option<usize>,
    branch: Option<usize>,
    also: Vec<Option<usize>>,
    serial: u32,
    kind: StepType,
    agent: Option<AgentId>,
    text: String,
    until: bool,
    minutes: String,
    time: String,
    slot: Option<String>,
}

impl StepDraft {
    /// Its text fields, in the order [`Field::of`] numbers them.
    fn texts(&self) -> [&String; 3] {
        [&self.text, &self.minutes, &self.time]
    }

    fn texts_mut(&mut self) -> [&mut String; 3] {
        [&mut self.text, &mut self.minutes, &mut self.time]
    }
}

/// A text field of the draft: the workflow's name, its time, or one of a step's by its serial
/// (its text, a Wait's minutes or its time).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Name,
    Time,
    Repo,
    Label,
    Text(u32),
    Minutes(u32),
    Until(u32),
}

impl Field {
    /// A step's `n`th text field, as [`StepDraft::texts`] lists them.
    fn of(serial: u32, n: usize) -> Field {
        match n {
            0 => Field::Text(serial),
            1 => Field::Minutes(serial),
            _ => Field::Until(serial),
        }
    }
}

/// A change the next one joins when it's more of the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Run {
    Typing(Field),
    Nudge(Node),
}

#[derive(Default)]
pub struct History {
    undo: Vec<Draft>,
    redo: Vec<Draft>,
    /// The draft as last seen: what the next change is a change from. `None` until the editor
    /// is first seen, which is how it opened.
    seen: Option<Draft>,
    run: Option<Run>,
    /// The field with focus, and the selection, as last seen: a run ends when either changes.
    field: Option<Field>,
    selected: Option<Selected>,
    group: Vec<Node>,
    /// The card an arrow key just moved, for the next look to join it to the moves before.
    pub(super) nudged: Option<Node>,
    #[cfg(test)]
    snapshots: usize,
}

/// Whether Undo and Redo have something to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Undoable {
    pub undo: bool,
    pub redo: bool,
}

impl WorkflowEditor {
    fn draft(&self) -> Draft {
        Draft {
            name: self.name.text.clone(),
            channel: self.channel,
            when: self.when,
            days: self.days.clone(),
            time: self.time.text.clone(),
            repo: self.repo.text.clone(),
            label: self.label.text.clone(),
            pull_requests: self.pull_requests,
            paused: self.paused,
            steps: self
                .steps
                .iter()
                .map(|s| StepDraft {
                    id: s.id,
                    at: s.at,
                    next: s.next,
                    branch: s.branch,
                    also: s.also.clone(),
                    serial: s.serial,
                    kind: s.kind,
                    agent: s.agent,
                    text: s.text.text.clone(),
                    until: s.until,
                    minutes: s.minutes.text.clone(),
                    time: s.time.text.clone(),
                    slot: s.slot.clone(),
                })
                .collect(),
            first: self.first,
            start_at: self.start_at,
            started: self.started,
        }
    }

    /// Whether the draft is still `seen`, compared in place: this runs every frame (on runs and
    /// while panning too), so it builds nothing.
    fn is(&self, seen: &Draft) -> bool {
        self.name.text == seen.name
            && self.channel == seen.channel
            && self.when == seen.when
            && self.days == seen.days
            && self.time.text == seen.time
            && self.repo.text == seen.repo
            && self.label.text == seen.label
            && self.pull_requests == seen.pull_requests
            && self.paused == seen.paused
            && self.first == seen.first
            && self.start_at == seen.start_at
            && self.started == seen.started
            && self.steps.len() == seen.steps.len()
            && self.steps.iter().zip(&seen.steps).all(|(s, d)| {
                s.id == d.id
                    && s.at == d.at
                    && s.next == d.next
                    && s.branch == d.branch
                    && s.also == d.also
                    && s.serial == d.serial
                    && s.kind == d.kind
                    && s.agent == d.agent
                    && s.text.text == d.text
                    && s.until == d.until
                    && s.minutes.text == d.minutes
                    && s.time.text == d.time
                    && s.slot == d.slot
            })
    }

    fn focused_field(&self) -> Option<Field> {
        if self.name.focused {
            return Some(Field::Name);
        }
        if self.time.focused {
            return Some(Field::Time);
        }
        if self.repo.focused {
            return Some(Field::Repo);
        }
        if self.label.focused {
            return Some(Field::Label);
        }
        self.steps
            .iter()
            .find_map(|s| [&s.text, &s.minutes, &s.time].iter().position(|t| t.focused).map(|n| Field::of(s.serial, n)))
    }

    /// Look at the draft: what changed since it was last seen becomes an undo step, or joins
    /// the one before. Nothing counts while a drag lasts. True when the history changed.
    pub(crate) fn record(&mut self) -> bool {
        if self.drag.is_some() {
            return false;
        }
        let field = self.focused_field();
        if field != self.history.field {
            self.history.field = field;
            if matches!(self.history.run, Some(Run::Typing(_))) {
                self.history.run = None;
            }
        }
        if self.selected != self.history.selected || self.group != self.history.group {
            self.history.selected = self.selected;
            self.history.group.clone_from(&self.group);
            if matches!(self.history.run, Some(Run::Nudge(_))) {
                self.history.run = None;
            }
        }
        let nudged = self.history.nudged.take();
        if self.history.seen.as_ref().is_some_and(|seen| self.is(seen)) {
            return false;
        }
        let now = self.snapshot();
        let Some(seen) = self.history.seen.take() else {
            self.history.seen = Some(now);
            return false;
        };
        let run = match nudged {
            Some(node) => Some(Run::Nudge(node)),
            None => typed(&seen, &now).map(Run::Typing),
        };
        let joins = run.is_some() && run == self.history.run;
        self.history.run = run;
        if joins {
            // Typed and taken back again (a field's own undo): the step it began is no change.
            if self.history.undo.last() == Some(&now) {
                self.history.undo.pop();
                self.history.run = None;
            }
            self.history.seen = Some(now);
            return true;
        }
        self.history.seen = Some(now);
        let history = &mut self.history;
        history.undo.push(seen);
        if history.undo.len() > DEPTH {
            history.undo.remove(0);
        }
        history.redo.clear();
        true
    }

    /// The draft, kept as it is now. Only a change builds one: `record` checks `is` first.
    fn snapshot(&mut self) -> Draft {
        #[cfg(test)]
        {
            self.history.snapshots += 1;
        }
        self.draft()
    }

    /// Whether Undo and Redo have something to do. A change made since the draft was last seen
    /// counts already: the next frame's poll records it, but a window at rest draws no next
    /// frame. One comparison answers both, so the view asks once.
    pub fn undoable(&self) -> Undoable {
        let pending = self.history.seen.as_ref().is_some_and(|seen| !self.is(seen));
        Undoable {
            undo: !self.history.undo.is_empty() || pending,
            // A change since the last undo leaves nothing to redo.
            redo: !self.history.redo.is_empty() && !pending,
        }
    }

    #[cfg(test)]
    pub fn can_undo(&self) -> bool {
        self.undoable().undo
    }

    #[cfg(test)]
    pub fn can_redo(&self) -> bool {
        self.undoable().redo
    }

    #[cfg(test)]
    pub fn history_len(&self) -> usize {
        self.history.undo.len()
    }

    /// How many times the draft was kept whole, to show a frame with no change keeps none.
    #[cfg(test)]
    pub fn snapshots(&self) -> usize {
        self.history.snapshots
    }

    fn undo(&mut self) -> bool {
        if self.drag.is_some() {
            return false;
        }
        self.record();
        let Some(draft) = self.history.undo.pop() else { return false };
        let now = self.snapshot();
        self.history.redo.push(now);
        self.restore(draft);
        true
    }

    fn redo(&mut self) -> bool {
        if self.drag.is_some() {
            return false;
        }
        self.record();
        let Some(draft) = self.history.redo.pop() else { return false };
        let now = self.snapshot();
        self.history.undo.push(now);
        self.restore(draft);
        true
    }

    /// The workflow was just saved, and its new steps may have taken ids: the history goes on
    /// from here, and earlier drafts give the same cards the same ids.
    pub(crate) fn saved(&mut self) {
        let ids: Vec<(u32, StepId)> = self.steps.iter().map(|s| (s.serial, s.id)).collect();
        let history = &mut self.history;
        for draft in history.undo.iter_mut().chain(history.redo.iter_mut()) {
            for step in &mut draft.steps {
                if let Some(&(_, id)) = ids.iter().find(|(serial, _)| *serial == step.serial) {
                    step.id = id;
                }
            }
        }
        history.run = None;
        self.history.seen = Some(self.snapshot());
    }

    /// Put `draft` back. The selection stays on the same card or line if it's still there; the
    /// camera stays where it is. Fields keep their focus.
    fn restore(&mut self, draft: Draft) {
        let serial = |i: usize, steps: &[StepFields]| steps.get(i).map(|s| s.serial);
        let group: Vec<Option<u32>> = self
            .group
            .iter()
            .filter_map(|&node| match node {
                Node::Start => Some(None),
                Node::Step(i) => serial(i, &self.steps).map(Some),
            })
            .collect();
        let kept = self.selected.and_then(|selected| {
            Some(match selected {
                Selected::Card(Node::Start) => Kept::Card(None),
                Selected::Card(Node::Step(i)) => Kept::Card(Some(serial(i, &self.steps)?)),
                Selected::Line(Node::Start) => Kept::Line(None),
                Selected::Line(Node::Step(i)) => Kept::Line(Some(serial(i, &self.steps)?)),
                Selected::Branch(i) => Kept::Branch(serial(i, &self.steps)?),
                Selected::Also(i, line) => Kept::Also(serial(i, &self.steps)?, line),
            })
        });
        self.history.seen = Some(draft.clone());
        self.history.run = None;
        if self.name.text != draft.name {
            self.name.replace_text(draft.name);
        }
        if self.time.text != draft.time {
            self.time.replace_text(draft.time);
        }
        if self.repo.text != draft.repo {
            self.repo.replace_text(draft.repo);
        }
        if self.label.text != draft.label {
            self.label.replace_text(draft.label);
        }
        self.pull_requests = draft.pull_requests;
        self.channel = draft.channel;
        self.when = draft.when;
        self.days = draft.days;
        self.paused = draft.paused;
        self.first = draft.first;
        self.start_at = draft.start_at;
        self.started = draft.started;
        // Back at the chooser, nothing of the template or file it took back is left.
        if !self.started {
            self.notice = None;
            self.origin = None;
            self.hand_picks.clear();
        }
        let mut old = std::mem::take(&mut self.steps);
        // A field kept, so it keeps its focus and its own undo, with the draft's words.
        let keep = |edit: Option<TextEdit>, words: String| match edit {
            Some(mut edit) => {
                if edit.text != words {
                    edit.replace_text(words);
                }
                edit
            }
            None => TextEdit::new(words),
        };
        self.steps = draft
            .steps
            .into_iter()
            .map(|d| {
                let was = old.iter().position(|s| s.serial == d.serial).map(|j| old.swap_remove(j));
                let (text, minutes, time) = match was {
                    Some(s) => (Some(s.text), Some(s.minutes), Some(s.time)),
                    None => (None, None, None),
                };
                StepFields {
                    id: d.id,
                    at: d.at,
                    next: d.next,
                    branch: d.branch,
                    also: d.also,
                    serial: d.serial,
                    kind: d.kind,
                    agent: d.agent,
                    text: keep(text, d.text),
                    until: d.until,
                    minutes: keep(minutes, d.minutes),
                    time: keep(time, d.time),
                    slot: d.slot,
                }
            })
            .collect();
        let index = |serial: u32| self.steps.iter().position(|s| s.serial == serial);
        let node = |serial: Option<u32>| match serial {
            None => Some(Node::Start),
            Some(serial) => index(serial).map(Node::Step),
        };
        self.selected = match kept {
            Some(Kept::Card(card)) => node(card).map(Selected::Card),
            Some(Kept::Line(from)) => node(from).filter(|&n| self.next_of(n).is_some()).map(Selected::Line),
            Some(Kept::Branch(from)) => index(from).filter(|&i| self.branch_of(i).is_some()).map(Selected::Branch),
            Some(Kept::Also(from, line)) => {
                index(from).filter(|&i| self.line_to(Node::Step(i), line).is_some()).map(|i| Selected::Also(i, line))
            }
            None => None,
        };
        // Steps the draft doesn't have go from the selection; one left is selected alone.
        let cards: Vec<Node> = group.into_iter().filter_map(node).collect();
        self.group.clear();
        match cards[..] {
            [] => {}
            [one] => self.selected = Some(Selected::Card(one)),
            _ => self.group = cards,
        }
        self.history.selected = self.selected;
        self.history.group.clone_from(&self.group);
        self.hover_card = None;
        self.hover_line = None;
    }
}

/// The selection by the cards' serials, which stay the same while their indices move.
enum Kept {
    Card(Option<u32>),
    Line(Option<u32>),
    Branch(u32),
    Also(u32, usize),
}

/// The text field that is all that changed from `old` to `new`, if that's what happened.
fn typed(old: &Draft, new: &Draft) -> Option<Field> {
    if old.name != new.name {
        let mut probe = old.clone();
        probe.name.clone_from(&new.name);
        return (probe == *new).then_some(Field::Name);
    }
    if old.time != new.time {
        let mut probe = old.clone();
        probe.time.clone_from(&new.time);
        return (probe == *new).then_some(Field::Time);
    }
    if old.repo != new.repo {
        let mut probe = old.clone();
        probe.repo.clone_from(&new.repo);
        return (probe == *new).then_some(Field::Repo);
    }
    if old.label != new.label {
        let mut probe = old.clone();
        probe.label.clone_from(&new.label);
        return (probe == *new).then_some(Field::Label);
    }
    if old.steps.len() != new.steps.len() {
        return None;
    }
    let (i, n) = old
        .steps
        .iter()
        .zip(&new.steps)
        .enumerate()
        .find_map(|(i, (a, b))| a.texts().into_iter().zip(b.texts()).position(|(a, b)| a != b).map(|n| (i, n)))?;
    let mut probe = old.clone();
    probe.steps[i].texts_mut()[n].clone_from(new.steps[i].texts()[n]);
    (probe == *new).then_some(Field::of(new.steps[i].serial, n))
}

impl App {
    /// Whether the workflow can be changed from here: members only look.
    pub(super) fn may_edit_workflow(&self) -> bool {
        self.core.place().can_manage()
    }

    pub fn undo_workflow(&mut self) {
        if self.may_edit_workflow() {
            self.workflow_editor.undo();
        }
    }

    pub fn redo_workflow(&mut self) {
        if self.may_edit_workflow() {
            self.workflow_editor.redo();
        }
    }

    /// What the undo buttons can do, or `None` where they don't show: not for members, nor on a
    /// new workflow before it changes.
    pub fn workflow_history(&self) -> Option<Undoable> {
        if !self.may_edit_workflow() {
            return None;
        }
        let editor = &self.workflow_editor;
        let can = editor.undoable();
        (editor.workflow.is_some() || can.undo || can.redo).then_some(can)
    }

    /// ⌘Z and ⇧⌘Z (off macOS Ctrl+Z, and Ctrl+Shift+Z or Ctrl+Y) anywhere in the workflow
    /// editor. A text field with focus never passes them on: there they undo its typing. Under a
    /// sheet or menu they do nothing, so the canvas can't change out of sight.
    pub fn workflow_history_key(&mut self, key: &KeyEvent) -> bool {
        if self.pane != Pane::WorkflowEditor || !self.may_edit_workflow() || key.mods.alt || self.covered() {
            return false;
        }
        let y = key.is_command('y') && !key.mods.shift && !cfg!(target_os = "macos");
        if key.is_command('z') && key.mods.shift || y {
            self.workflow_editor.redo();
            true
        } else if key.is_command('z') {
            self.workflow_editor.undo();
            true
        } else {
            false
        }
    }
}
