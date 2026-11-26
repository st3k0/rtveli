//! What a hand does on the workflow canvas: presses, drags, keys, scrolls and pinches, and the
//! panel's toggles.

use rtveli_core::model::Point;
use rune::{Drag, Key, KeyEvent, MagnifyEvent, Phase, Tx, WheelEvent};

use super::{CanvasDrag, GRID, LINE_HIT, NEAR, Node, STEP_H, STEP_W, Selected, ZOOM_STEP, snap};
use crate::app::App;
use crate::app::workflow::{StepFields, StepType};

impl App {
    fn new_step(&self, kind: StepType) -> StepFields {
        let agent = self
            .workflow_editor
            .channel
            .and_then(|c| self.core.channel(c))
            .and_then(|c| c.spec.members.first().copied());
        StepFields::new(kind, agent)
    }

    /// A step from the palette, after the chain's last card.
    pub fn add_canvas_step(&mut self, kind: StepType) {
        let editor = &self.workflow_editor;
        let last = editor.last();
        let at = editor.after(last);
        let step = StepFields { at, ..self.new_step(kind) };
        self.workflow_editor.add(step, (last, 0));
    }

    /// Press a card to show it in the panel; Start shows the workflow's own fields.
    pub fn select_card(&mut self, node: Node) {
        self.workflow_editor.select(Some(Selected::Card(node)));
    }

    /// Back from a step to the workflow's own fields.
    pub fn deselect_canvas(&mut self) {
        self.workflow_editor.select(None);
    }

    /// The selected step goes on to `to`, or ends the workflow.
    pub fn set_step_next(&mut self, step: usize, to: Option<usize>) {
        self.workflow_editor.reconnect(Node::Step(step), to);
    }

    /// The step goes to `to` if it's rejected or fails, or stops the workflow.
    pub fn set_step_branch(&mut self, step: usize, to: Option<usize>) {
        self.workflow_editor.set_branch(step, to);
    }

    pub fn remove_canvas_step(&mut self, step: usize) {
        self.workflow_editor.remove_step(step);
    }

    /// The step panel's agent: picked for this step alone, it's no longer tied to the role a
    /// template or a file named, so the Agents group and a new channel leave it be.
    pub fn set_step_agent(&mut self, step: usize, agent: rtveli_core::model::AgentId) {
        if let Some(step) = self.workflow_editor.steps.get_mut(step) {
            step.agent = Some(agent);
            step.slot = None;
        }
    }

    /// A Wait waits until a time of day, or for some minutes.
    pub fn set_step_wait_until(&mut self, step: usize, until: bool) {
        if let Some(step) = self.workflow_editor.steps.get_mut(step).filter(|s| s.kind == StepType::Wait) {
            step.until = until;
        }
    }

    pub fn remove_selected_line(&mut self) {
        if matches!(self.workflow_editor.selected, Some(Selected::Line(_) | Selected::Branch(_) | Selected::Also(..))) {
            self.workflow_editor.remove_selected();
        }
    }

    /// Escape on the workflow editor: a rejection being written on a card goes, then a selection
    /// goes back to the workflow and the floating panel closes, then a past run stops showing.
    /// False when there was none of these, so Escape can close the editor.
    pub fn workflow_escape(&mut self) -> bool {
        if self.canvas_shows_rejection() {
            self.cancel_rejecting();
            return true;
        }
        let editor = &mut self.workflow_editor;
        let floating = editor.narrow() && editor.panel_floating;
        if editor.selected.is_some() || !editor.group.is_empty() || floating {
            editor.select(None);
            if floating {
                editor.panel_floating = false;
            }
            return true;
        }
        editor.selected_run.take().is_some()
    }

    /// Whether the canvas shows the rejection being written: on the card of the run going on now
    /// (no past run is picked), at the step it waits at. One written in the chat for a run the
    /// canvas doesn't show isn't the canvas's to close.
    fn canvas_shows_rejection(&self) -> bool {
        let Some(((run, step), _)) = &self.rejecting else { return false };
        let Some((shown, false)) = self.shown_run() else { return false };
        shown.id == *run && self.waits_at(shown.id, *step) && self.workflow_editor.steps.iter().any(|s| s.id == *step)
    }

    /// Keys on the canvas, with `focused` the key of what has focus. They act only while focus
    /// is on the canvas itself, a card or a branch's label: on any other control in it (a card's
    /// Approve, the zoom buttons, the palette, the run's pill) they stay that control's, so
    /// Backspace there doesn't take the selected step away. Delete takes the selection away,
    /// arrows move the selected cards (four times as far with Shift), ⌘A selects every step, ⌘= ⌘-
    /// ⌘0 zoom, Escape goes back. ⌘D is the editor's (`workflow_duplicate_key`).
    pub fn canvas_key(&mut self, key: &KeyEvent, focused: Option<&str>) -> bool {
        if !focused.is_none_or(canvas_owns_keys) {
            return false;
        }
        let nudge = match key.key {
            Key::Left => Some([-1, 0]),
            Key::Right => Some([1, 0]),
            Key::Up => Some([0, -1]),
            Key::Down => Some([0, 1]),
            _ => None,
        };
        if let Some([dx, dy]) = nudge {
            let by = if key.mods.shift { 4 * GRID as i32 } else { GRID as i32 };
            return self.workflow_editor.nudge_picked([dx * by, dy * by]);
        }
        let plain = !key.mods.shift && !key.mods.alt;
        if plain && key.is_command('a') {
            return self.select_every_step();
        }
        let editor = &mut self.workflow_editor;
        match key.key {
            Key::Backspace | Key::Delete => editor.remove_selected(),
            Key::Escape => self.workflow_escape(),
            _ if key.is_command('=') || key.is_command('+') => {
                self.zoom_canvas(true);
                true
            }
            _ if key.is_command('-') => {
                self.zoom_canvas(false);
                true
            }
            _ if key.is_command('0') => {
                self.fit_canvas();
                true
            }
            _ => false,
        }
    }

    /// Press a branch's label to select its line.
    pub fn select_branch(&mut self, step: usize) {
        if self.workflow_editor.branch_of(step).is_some() {
            self.workflow_editor.select(Some(Selected::Branch(step)));
        }
    }

    /// The pointer over the canvas: the line near it lights.
    pub fn hover_canvas(&mut self, at: Option<[f32; 2]>, tx: &mut Tx) {
        let editor = &mut self.workflow_editor;
        let line = at.and_then(|q| editor.link_near(editor.camera.world(q), LINE_HIT / editor.camera.zoom));
        if line == editor.hover_line {
            tx.live_only();
        } else {
            editor.hover_line = line;
        }
    }

    pub fn hover_workflow_card(&mut self, node: Node, inside: bool) {
        let editor = &mut self.workflow_editor;
        if inside {
            editor.hover_card = Some(node);
        } else if editor.hover_card == Some(node) {
            editor.hover_card = None;
        }
    }

    /// A card follows the pointer and lands on the grid, or where it was dropped with ⌥ held; the
    /// other selected cards move with it. Shift or ⌘ adds the card to the selection or takes it
    /// away, and one taken away doesn't move.
    pub fn drag_card(&mut self, node: Node, d: &mut Drag, tx: &mut Tx) {
        let adding = (tx.mods().shift || tx.mods().cmd) && self.may_edit_workflow();
        let editor = &mut self.workflow_editor;
        match d.phase {
            Phase::Down => {
                editor.pressed = None;
                let picked = editor.cards().contains(&node);
                if adding {
                    editor.toggle_card(node);
                } else if !picked {
                    editor.select(Some(Selected::Card(node)));
                }
                if editor.cards().contains(&node) {
                    let [x, y] = editor.place(node);
                    let from = Point { x: x as i32, y: y as i32 };
                    editor.drag = Some(CanvasDrag::Card { node, from, alone: picked && !adding });
                }
            }
            Phase::Move => {
                tx.instant();
                if let Some(CanvasDrag::Card { from, .. }) = editor.drag {
                    let z = editor.camera.zoom;
                    let at = Point { x: from.x + (d.dx / z) as i32, y: from.y + (d.dy / z) as i32 };
                    editor.move_picked(node, at);
                }
            }
            Phase::Up => {
                if let Some(CanvasDrag::Card { from, alone, .. }) = editor.drag.take() {
                    let [x, y] = editor.place(node);
                    let at = if d.cancelled() {
                        from
                    } else if tx.mods().alt {
                        Point { x: x as i32, y: y as i32 }
                    } else {
                        Point { x: snap(x), y: snap(y) }
                    };
                    editor.move_picked(node, at);
                    if alone && !d.cancelled() && d.dx.abs() < 4.0 && d.dy.abs() < 4.0 {
                        editor.select(Some(Selected::Card(node)));
                    }
                }
                // Let go over the card, the release presses it too: this drag has answered it.
                let over = d.x >= 0.0 && d.y >= 0.0 && d.x < d.w && d.y < d.h;
                editor.pressed = (over && !d.cancelled()).then_some(node);
            }
        }
    }

    /// A line drawn from `from`'s out-port (a Run at once's `line`th). One already there is
    /// picked up once the pointer moves, and put back unless it's dropped on a step that can take
    /// it. A press that doesn't move selects the card instead: the port covers part of its bottom
    /// edge.
    pub fn drag_line(&mut self, from: Node, line: usize, d: &mut Drag, tx: &mut Tx) {
        let editor = &mut self.workflow_editor;
        let start = editor.out_port_at(from, line);
        let z = editor.camera.zoom;
        let to = [start[0] + d.dx / z, start[1] + d.dy / z];
        let moved = d.dx.abs() >= 4.0 || d.dy.abs() >= 4.0;
        match d.phase {
            Phase::Down => {
                let was = editor.line_to(from, line);
                editor.drag = Some(CanvasDrag::Line { from, line, to: start, was });
            }
            Phase::Move => {
                tx.instant();
                if moved {
                    editor.set_line(from, line, None);
                }
                if let Some(CanvasDrag::Line { to: end, .. }) = &mut editor.drag {
                    *end = to;
                }
            }
            Phase::Up => {
                let Some(CanvasDrag::Line { was, .. }) = editor.drag.take() else { return };
                let target = editor.step_at(to).filter(|&s| editor.can_connect(from, s));
                match target {
                    Some(step) if moved && !d.cancelled() => editor.set_line(from, line, Some(step)),
                    _ => editor.set_line(from, line, was),
                }
                if !moved && !d.cancelled() {
                    editor.select(Some(Selected::Card(from)));
                }
            }
        }
    }

    /// A branch drawn from step `from`'s right edge, as `drag_line` draws a line: to any other
    /// step, since a loop through a branch is how a rejected step goes back.
    pub fn drag_branch(&mut self, from: usize, d: &mut Drag, tx: &mut Tx) {
        let editor = &mut self.workflow_editor;
        let start = editor.branch_port(from);
        let z = editor.camera.zoom;
        let to = [start[0] + d.dx / z, start[1] + d.dy / z];
        let moved = d.dx.abs() >= 4.0 || d.dy.abs() >= 4.0;
        match d.phase {
            Phase::Down => {
                let was = editor.branch_of(from);
                editor.drag = Some(CanvasDrag::Branch { from, to: start, was });
            }
            Phase::Move => {
                tx.instant();
                if moved {
                    editor.set_branch(from, None);
                }
                if let Some(CanvasDrag::Branch { to: end, .. }) = &mut editor.drag {
                    *end = to;
                }
            }
            Phase::Up => {
                let Some(CanvasDrag::Branch { was, .. }) = editor.drag.take() else { return };
                match editor.step_at(to).filter(|&s| s != from) {
                    Some(step) if moved && !d.cancelled() => editor.set_branch(from, Some(step)),
                    _ => editor.set_branch(from, was),
                }
                if !moved && !d.cancelled() {
                    editor.select(Some(Selected::Card(Node::Step(from))));
                }
            }
        }
    }

    /// A step dragged from the palette, or with `from_menu` from the "Add a step" menu, which
    /// closes once it's let go. Its chip's (or row's) drawn rect is `chips[kind.index()]`.
    pub fn drag_new_step(&mut self, kind: StepType, from_menu: bool, d: &mut Drag, tx: &mut Tx) {
        let editor = &self.workflow_editor;
        let rect = editor.chips.get(kind.index()).copied().unwrap_or_default();
        let view = editor.viewport;
        let at = [rect[0] + d.start_x + d.dx - view[0], rect[1] + d.start_y + d.dy - view[1]];
        // As near on screen at any zoom.
        let into = editor.line_near(editor.camera.world(at), NEAR / editor.camera.zoom);
        match d.phase {
            Phase::Down => {
                self.workflow_editor.drag = Some(CanvasDrag::New { kind, at, into: None, from_menu: false });
            }
            Phase::Move => {
                tx.instant();
                self.workflow_editor.drag = Some(CanvasDrag::New { kind, at, into, from_menu });
            }
            Phase::Up => {
                self.workflow_editor.drag = None;
                let on_chip = d.x >= 0.0 && d.y >= 0.0 && d.x < d.w && d.y < d.h;
                // A press on a menu row adds the step by its own press, which closes the menu.
                if from_menu && !(on_chip && !d.cancelled()) {
                    self.workflow_editor.add_menu = false;
                }
                let in_view = at[0] >= 0.0 && at[1] >= 0.0 && at[0] < view[2] && at[1] < view[3];
                let window = [at[0] + view[0], at[1] + view[1]];
                // Released on the chip, it's a press, which adds the step itself; on the other
                // controls, nothing.
                if d.cancelled() || on_chip || !in_view || self.workflow_editor.over_controls(window) {
                    return;
                }
                let editor = &self.workflow_editor;
                let p = editor.camera.world(at);
                let at = Point { x: snap(p[0] - STEP_W / 2.0), y: snap(p[1] - STEP_H / 2.0) };
                let into = into.unwrap_or_else(|| (editor.last(), 0));
                let step = StepFields { at, ..self.new_step(kind) };
                self.workflow_editor.add(step, into);
            }
        }
    }

    /// Dragging the background pans, or with Shift draws a box that selects steps; a click on
    /// it selects the line there, or nothing.
    pub fn drag_canvas(&mut self, d: &mut Drag, tx: &mut Tx) {
        let boxing = matches!(self.workflow_editor.drag, Some(CanvasDrag::Select { .. }));
        if boxing || d.phase == Phase::Down && tx.mods().shift && self.may_edit_workflow() {
            self.drag_box(d, tx);
            return;
        }
        let editor = &mut self.workflow_editor;
        match d.phase {
            Phase::Down => editor.drag = Some(CanvasDrag::Pan { from: editor.camera.offset }),
            Phase::Move | Phase::Up => {
                tx.instant();
                let Some(CanvasDrag::Pan { from }) = editor.drag else { return };
                let offset = if d.cancelled() { from } else { [from[0] + d.dx, from[1] + d.dy] };
                editor.camera.set(offset, editor.camera.zoom);
                editor.camera.moved |= offset != from;
                if d.phase == Phase::Up {
                    editor.drag = None;
                    if !d.cancelled() && d.dx.abs() < 4.0 && d.dy.abs() < 4.0 {
                        let link = editor.link_near(editor.camera.world([d.x, d.y]), LINE_HIT / editor.camera.zoom);
                        editor.select(link);
                    }
                }
            }
        }
    }

    /// Scrolling pans; with ⌘ it zooms about the pointer.
    pub fn scroll_canvas(&mut self, e: WheelEvent, tx: &mut Tx) -> bool {
        tx.instant();
        let camera = &mut self.workflow_editor.camera;
        camera.moved = true;
        if e.mods.cmd {
            camera.zoom_about([e.x, e.y], (e.dy * 0.01).exp());
        } else {
            camera.set([camera.offset[0] + e.dx, camera.offset[1] + e.dy], camera.zoom);
        }
        true
    }

    /// A pinch zooms about the pointer.
    pub fn pinch_canvas(&mut self, e: MagnifyEvent, tx: &mut Tx) -> bool {
        tx.instant();
        self.workflow_editor.camera.moved = true;
        self.workflow_editor.camera.zoom_about([e.x, e.y], 1.0 + e.delta);
        true
    }

    /// The zoom buttons: by one step about the viewport's middle.
    pub fn zoom_canvas(&mut self, zoom_in: bool) {
        let camera = &mut self.workflow_editor.camera;
        let middle = [camera.size[0] / 2.0, camera.size[1] / 2.0];
        camera.moved = true;
        camera.zoom_about(middle, if zoom_in { ZOOM_STEP } else { 1.0 / ZOOM_STEP });
    }

    pub fn fit_canvas(&mut self) {
        self.workflow_editor.fit();
    }

    /// The viewport was drawn at `rect` (window points): keep the camera on it, framing the cards
    /// again unless it was moved since they were framed.
    pub fn canvas_drawn(&mut self, rect: [f32; 4], tx: &mut Tx) {
        tx.instant();
        let editor = &mut self.workflow_editor;
        editor.viewport = rect;
        editor.camera.size = [rect[2], rect[3]];
        if !editor.camera.moved {
            editor.fit();
        } else {
            let camera = &mut editor.camera;
            camera.set(camera.offset, camera.zoom);
        }
    }

    /// A kind's palette chip, or its row in the "Add a step" menu, was drawn at `rect`.
    pub fn palette_chip_drawn(&mut self, kind: StepType, rect: [f32; 4]) {
        if let Some(r) = self.workflow_editor.chips.get_mut(kind.index()) {
            *r = rect;
        }
    }

    /// The palette was drawn at `rect`: as one "Add a step" chip, or with `wide`, a chip for each
    /// kind, when the "Add a step" menu has nothing to drop from and closes.
    pub fn palette_drawn(&mut self, rect: [f32; 4], wide: bool) {
        let editor = &mut self.workflow_editor;
        editor.palette = rect;
        if wide {
            editor.add_menu = false;
        }
    }

    /// The narrow palette's "Add a step" chip opens or closes its menu.
    pub fn toggle_add_menu(&mut self) {
        self.workflow_editor.add_menu = !self.workflow_editor.add_menu;
    }

    /// ↓ on the "Add a step" chip opens its menu. Whether it did.
    pub fn open_add_menu(&mut self) -> bool {
        let editor = &mut self.workflow_editor;
        !std::mem::replace(&mut editor.add_menu, true)
    }

    pub fn close_add_menu(&mut self) {
        self.workflow_editor.add_menu = false;
    }

    /// A row of the "Add a step" menu: the step goes after the last, as a chip's press adds it,
    /// and the menu closes.
    pub fn add_step_from_menu(&mut self, kind: StepType) {
        self.workflow_editor.add_menu = false;
        self.add_canvas_step(kind);
    }

    pub fn zoom_drawn(&mut self, rect: [f32; 4]) {
        self.workflow_editor.zoom_rect = rect;
    }

    pub fn workflow_body_drawn(&mut self, rect: [f32; 4]) {
        self.workflow_editor.body_width = rect[2];
    }

    /// Show or hide the side panel. When the pane is narrow it floats, and starts hidden.
    pub fn toggle_workflow_panel(&mut self) {
        let editor = &mut self.workflow_editor;
        if editor.narrow() {
            editor.panel_floating = !editor.panel_floating;
        } else {
            editor.panel_hidden = !editor.panel_hidden;
        }
    }

    /// The floating panel's X.
    pub fn close_workflow_panel(&mut self) {
        self.workflow_editor.panel_floating = false;
        self.workflow_editor.select(None);
    }
}

/// Whether the element keyed `key` is the canvas, a card (`workflow-start`,
/// `workflow-step-{serial}`) or a branch's label, whose keys are the canvas's.
fn canvas_owns_keys(key: &str) -> bool {
    if key == "workflow-canvas" || key == "workflow-start" {
        return true;
    }
    let Some(rest) = key.strip_prefix("workflow-step-") else { return false };
    let serial = rest.strip_suffix("-branch-label").unwrap_or(rest);
    !serial.is_empty() && serial.bytes().all(|b| b.is_ascii_digit())
}
