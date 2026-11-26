//! Several cards at once: picking them (Shift- or ⌘-click, a box drawn with Shift, ⌘A) and what
//! is done to them together: moving, removing and duplicating. Only someone who may change the
//! workflow picks more than one.

use rtveli_core::model::{Point, StepId};
use rune::{Drag, KeyEvent, Phase, Tx};

use super::{CanvasDrag, Node, STEP_H, STEP_W, Selected, snap};
use crate::app::workflow::{StepFields, StepType, WorkflowEditor};
use crate::app::{App, Pane};

/// How far a copy sits from the step it copies, right and down.
const COPY_OFFSET: i32 = 32;

impl WorkflowEditor {
    /// Every card selected: the one, or the several.
    pub fn cards(&self) -> Vec<Node> {
        match self.selected {
            Some(Selected::Card(node)) => vec![node],
            _ => self.group.clone(),
        }
    }

    /// The steps selected, by index, Start left out.
    pub fn picked_steps(&self) -> Vec<usize> {
        let mut steps: Vec<usize> = self
            .cards()
            .into_iter()
            .filter_map(|node| match node {
                Node::Step(i) if i < self.steps.len() => Some(i),
                _ => None,
            })
            .collect();
        steps.sort_unstable();
        steps
    }

    /// Whether a card shows as selected: picked, or touched by the box being drawn.
    pub fn is_picked(&self, node: Node) -> bool {
        self.selected == Some(Selected::Card(node))
            || self.group.contains(&node)
            || matches!(node, Node::Step(i) if self.in_box(i))
    }

    /// Select just these cards. One shows in the panel as a press does; several show there as a
    /// group.
    pub(crate) fn set_cards(&mut self, cards: Vec<Node>) {
        let mut unique: Vec<Node> = Vec::with_capacity(cards.len());
        for node in cards {
            if !unique.contains(&node) {
                unique.push(node);
            }
        }
        match unique[..] {
            [] => self.select(None),
            [one] => self.select(Some(Selected::Card(one))),
            _ => {
                self.select(None);
                self.group = unique;
                self.panel_floating = true;
                self.panel_hidden = false;
            }
        }
    }

    /// Add a card to the selection, or take it away.
    pub(super) fn toggle_card(&mut self, node: Node) {
        let mut cards = self.cards();
        match cards.iter().position(|&n| n == node) {
            Some(k) => {
                cards.remove(k);
            }
            None => cards.push(node),
        }
        self.set_cards(cards);
    }

    /// Move the selected cards together so that `node`, one of them, is at `at`.
    pub(super) fn move_picked(&mut self, node: Node, at: Point) {
        let [x, y] = self.place(node);
        let by = [at.x - x as i32, at.y - y as i32];
        let mut cards = self.cards();
        if !cards.contains(&node) {
            cards = vec![node];
        }
        for card in cards {
            let [x, y] = self.place(card);
            self.move_to(card, Point { x: x as i32 + by[0], y: y as i32 + by[1] });
        }
    }

    /// The arrow keys: the selected cards move `by`, the first of them onto the grid first, so
    /// they keep their places to each other. False with none selected.
    pub(super) fn nudge_picked(&mut self, by: [i32; 2]) -> bool {
        let Some(&first) = self.cards().first() else { return false };
        let [x, y] = self.place(first);
        self.move_picked(first, Point { x: snap(x) + by[0], y: snap(y) + by[1] });
        self.history.nudged = Some(first);
        true
    }

    /// Take the selected steps away, each as removing one does: the cards before it go on to the
    /// one after, and branches to it stop the workflow. A Run at once and its Wait for all go
    /// together. Start stays. False when no step is selected.
    pub(super) fn remove_picked(&mut self) -> bool {
        let mut steps = self.picked_steps();
        if steps.is_empty() {
            return false;
        }
        steps.extend(steps.clone().into_iter().filter_map(|i| self.partner(i)));
        steps.sort_unstable();
        steps.dedup();
        // From the last, so the indices still to go stay where they are.
        for &i in steps.iter().rev() {
            self.remove_one(i);
        }
        self.select(None);
        true
    }

    /// Copy the selected steps (never Start), a little right of and below them, with fresh ids
    /// above any seen. Links between them go to the copies; a link out of them goes where the
    /// original's does, so a copy goes on as its original does. Nothing leads to the copies, and
    /// they become the selection, to be dragged into place. False when no step is selected, or
    /// when a Run at once or a Wait for all is selected without its partner: a lone copy of one
    /// could never be connected.
    pub(super) fn duplicate_picked(&mut self) -> bool {
        let originals = self.picked_steps();
        if originals.is_empty() || originals.iter().any(|&i| self.alone_of_pair(i, &originals)) {
            return false;
        }
        let first = self.steps.len();
        let copy_of = |j: usize| originals.iter().position(|&o| o == j).map_or(j, |k| first + k);
        let mut id = self.steps.iter().map(|s| s.id.0).fold(self.last_id, u32::max);
        let mut copies = Vec::with_capacity(originals.len());
        for &i in &originals {
            let step = &self.steps[i];
            id = id.saturating_add(1);
            let at = Point { x: snap((step.at.x + COPY_OFFSET) as f32), y: snap((step.at.y + COPY_OFFSET) as f32) };
            copies.push(StepFields {
                id: StepId(id),
                at,
                next: step.next.map(copy_of),
                branch: step.branch.map(copy_of),
                also: step.also.iter().map(|to| to.map(copy_of)).collect(),
                serial: self.next_serial,
                ..step.copy()
            });
            self.next_serial += 1;
        }
        self.last_id = id;
        self.steps.extend(copies);
        self.set_cards((first..self.steps.len()).map(Node::Step).collect());
        true
    }

    /// Whether step `i` is a Run at once or a Wait for all whose partner isn't among `picked`.
    pub fn alone_of_pair(&self, i: usize, picked: &[usize]) -> bool {
        let paired = self.steps.get(i).is_some_and(|s| matches!(s.kind, StepType::Split | StepType::Join));
        paired && self.partner(i).is_none_or(|p| !picked.contains(&p))
    }

    /// The box being drawn, in viewport points: its corner and size.
    pub fn select_box(&self) -> Option<[f32; 4]> {
        let Some(CanvasDrag::Select { from, to }) = self.drag else { return None };
        Some([from[0].min(to[0]), from[1].min(to[1]), (to[0] - from[0]).abs(), (to[1] - from[1]).abs()])
    }

    /// Whether step `i`'s card touches the box being drawn.
    fn in_box(&self, i: usize) -> bool {
        let Some([x, y, w, h]) = self.select_box() else { return false };
        let ([x0, y0], [x1, y1]) = (self.camera.world([x, y]), self.camera.world([x + w, y + h]));
        let [cx, cy] = self.place(Node::Step(i));
        i < self.steps.len() && cx <= x1 && cx + STEP_W >= x0 && cy <= y1 && cy + STEP_H >= y0
    }
}

impl App {
    /// ⌘A on the canvas: every step, not Start.
    pub fn select_every_step(&mut self) -> bool {
        if !self.may_edit_workflow() {
            return false;
        }
        let editor = &mut self.workflow_editor;
        editor.set_cards((0..editor.steps.len()).map(Node::Step).collect());
        true
    }

    /// ⌘D, or the panel's Duplicate: copy the selected steps.
    pub fn duplicate_steps(&mut self) -> bool {
        self.may_edit_workflow() && self.workflow_editor.duplicate_picked()
    }

    /// ⌘D anywhere in the workflow editor: on the canvas, on a panel's button, or with nothing
    /// focused. A focused text field keeps its keys, so it never gets here from one; under a
    /// sheet or menu it does nothing, so the canvas can't change out of sight.
    pub fn workflow_duplicate_key(&mut self, key: &KeyEvent) -> bool {
        let plain = !key.mods.shift && !key.mods.alt;
        plain && key.is_command('d') && self.pane == Pane::WorkflowEditor && !self.covered() && self.duplicate_steps()
    }

    /// The panel's Remove steps.
    pub fn remove_selected_steps(&mut self) {
        if self.may_edit_workflow() {
            self.workflow_editor.remove_picked();
        }
    }

    /// A card's press (or Return on it) selects just it, unless the drag the press ended has
    /// already answered it.
    pub fn press_card(&mut self, node: Node) {
        if self.workflow_editor.pressed.take() != Some(node) {
            self.select_card(node);
        }
    }

    /// A box drawn on the background with Shift: the steps it touches are added to the selection
    /// when it's let go. Escape drops it.
    pub(super) fn drag_box(&mut self, d: &mut Drag, tx: &mut Tx) {
        tx.instant();
        let editor = &mut self.workflow_editor;
        match d.phase {
            Phase::Down => editor.drag = Some(CanvasDrag::Select { from: [d.x, d.y], to: [d.x, d.y] }),
            Phase::Move => {
                if let Some(CanvasDrag::Select { to, .. }) = &mut editor.drag {
                    *to = [d.x, d.y];
                }
            }
            Phase::Up => {
                if let Some(CanvasDrag::Select { to, .. }) = &mut editor.drag {
                    *to = [d.x, d.y];
                }
                let touched: Vec<Node> =
                    (0..editor.steps.len()).filter(|&i| editor.in_box(i)).map(Node::Step).collect();
                editor.drag = None;
                if !d.cancelled() {
                    let mut cards = editor.cards();
                    cards.extend(touched);
                    editor.set_cards(cards);
                }
            }
        }
    }
}
