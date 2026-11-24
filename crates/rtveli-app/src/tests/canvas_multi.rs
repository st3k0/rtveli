//! Several steps at once on the workflow canvas, and duplicating them: pressed, dragged and typed
//! in the headless runtime.

use rtveli_core::model::{Point, StepId};
use rune::{Key, Mods, PhysicalInput, Runtime};

use super::{at, canvas, chord, connect, drag, focused, key, press, runtime, set, steps_back, text_of, visible};
use crate::app::{App, Node, Selected};
use crate::scenes;

fn hold(rt: &mut Runtime<App>, mods: Mods) {
    rt.physical_input(PhysicalInput::Modifiers(mods));
    rt.frame(1.0 / 60.0);
}

const SHIFT: Mods = Mods { shift: true, cmd: false, alt: false, ctrl: false, logo: false };
const COMMAND: Mods = Mods { shift: false, cmd: true, alt: false, ctrl: false, logo: false };
const NONE: Mods = Mods { shift: false, cmd: false, alt: false, ctrl: false, logo: false };

/// Press these cards, the first alone and the rest with Shift.
fn pick(rt: &mut Runtime<App>, keys: &[&str]) {
    press(rt, keys[0]);
    hold(rt, SHIFT);
    for key in &keys[1..] {
        press(rt, key);
    }
    hold(rt, NONE);
}

fn cards(rt: &Runtime<App>) -> Vec<Node> {
    let mut cards = rt.state.workflow_editor.cards();
    cards.sort_by_key(|n| match n {
        Node::Start => 0,
        Node::Step(i) => i + 1,
    });
    cards
}

fn place(rt: &Runtime<App>, node: Node) -> [f32; 2] {
    rt.state.workflow_editor.place(node)
}

fn undo(rt: &mut Runtime<App>) {
    chord(rt, 'z', COMMAND);
}

#[test]
fn shift_or_command_click_adds_a_step_and_takes_it_away() {
    let mut rt = canvas(scenes::workflow_branch);
    pick(&mut rt, &["workflow-step-1", "workflow-step-2"]);
    assert_eq!(cards(&rt), [Node::Step(1), Node::Step(2)]);
    assert_eq!(rt.state.workflow_editor.selected, None, "no one step shows in the panel");
    assert!(visible(&rt, "workflow-group-title") && !visible(&rt, "workflow-inspector"));
    hold(&mut rt, COMMAND);
    press(&mut rt, "workflow-start");
    hold(&mut rt, NONE);
    assert_eq!(cards(&rt), [Node::Start, Node::Step(1), Node::Step(2)], "⌘-click adds Start too");
    hold(&mut rt, SHIFT);
    press(&mut rt, "workflow-start");
    press(&mut rt, "workflow-step-1");
    hold(&mut rt, NONE);
    assert_eq!(rt.state.workflow_editor.selected, Some(Selected::Card(Node::Step(2))), "one left shows alone");
    assert!(visible(&rt, "workflow-inspector"));
    pick(&mut rt, &["workflow-step-0", "workflow-step-3"]);
    press(&mut rt, "workflow-step-3");
    assert_eq!(cards(&rt), [Node::Step(3)], "a plain click selects only the card");
    rt.state.workflow_editor.select(Some(Selected::Line(Node::Start)));
    hold(&mut rt, SHIFT);
    press(&mut rt, "workflow-step-0");
    hold(&mut rt, NONE);
    assert_eq!(rt.state.workflow_editor.selected, Some(Selected::Card(Node::Step(0))), "the line isn't kept");
}

#[test]
fn command_a_selects_every_step_but_not_in_a_text_field() {
    let mut rt = canvas(scenes::workflow_branch);
    press(&mut rt, "workflow-step-0");
    chord(&mut rt, 'a', COMMAND);
    assert_eq!(cards(&rt), (0..4).map(Node::Step).collect::<Vec<_>>());
    key(&mut rt, Key::Escape, false);
    assert!(cards(&rt).is_empty(), "Escape clears the selection");
    press(&mut rt, "workflow-name");
    chord(&mut rt, 'a', COMMAND);
    assert!(cards(&rt).is_empty(), "⌘A in the name selects its text");
}

#[test]
fn a_shift_drag_on_the_background_boxes_steps_and_a_plain_one_pans() {
    let mut rt = canvas(scenes::workflow_branch);
    press(&mut rt, "workflow-step-3");
    let (x, y1) = at(&rt, "workflow-step-1");
    let (_, y2) = at(&rt, "workflow-step-2");
    let left = x - 250.0;
    hold(&mut rt, SHIFT);
    rt.pointer_move(left, y1 - 10.0);
    rt.pointer_down(left, y1 - 10.0);
    for i in 1..=8 {
        let t = i as f32 / 8.0;
        rt.pointer_move(left + (x - left) * t, y1 - 10.0 + (y2 - y1 + 10.0) * t);
        rt.frame(1.0 / 60.0);
    }
    assert!(visible(&rt, "workflow-select-box"), "the box shows while it's drawn");
    assert!(rt.state.workflow_editor.is_picked(Node::Step(2)), "a card it touches shows selected at once");
    assert!(!rt.state.workflow_editor.is_picked(Node::Step(0)));
    rt.pointer_up(x, y2);
    rt.frame(1.0 / 60.0);
    hold(&mut rt, NONE);
    assert!(!visible(&rt, "workflow-select-box"));
    assert_eq!(cards(&rt), [Node::Step(1), Node::Step(2), Node::Step(3)], "added to the selection");

    let offset = rt.state.workflow_editor.camera.offset;
    drag(&mut rt, (left, y1), (left + 40.0, y1 + 30.0));
    assert_ne!(rt.state.workflow_editor.camera.offset, offset, "a plain drag pans");
    assert_eq!(cards(&rt).len(), 3, "and selects nothing");
}

#[test]
fn dragging_one_of_several_moves_them_all_in_one_undo_step() {
    let mut rt = canvas(scenes::workflow_branch);
    pick(&mut rt, &["workflow-step-1", "workflow-step-2"]);
    let [a, b, c] = [Node::Step(0), Node::Step(1), Node::Step(2)].map(|n| place(&rt, n));
    let before = steps_back(&mut rt);
    let (x, y) = at(&rt, "workflow-step-2");
    drag(&mut rt, (x, y), (x + 40.0, y + 60.0));
    let (nb, nc) = (place(&rt, Node::Step(1)), place(&rt, Node::Step(2)));
    assert_ne!(nc, c, "the dragged card moved");
    assert_eq!([nb[0] - b[0], nb[1] - b[1]], [nc[0] - c[0], nc[1] - c[1]], "the other moved as far");
    assert_eq!(nc[0] % 16.0, 0.0, "the dragged card lands on the grid");
    assert_eq!(place(&rt, Node::Step(0)), a, "an unselected card stays");
    assert_eq!(cards(&rt), [Node::Step(1), Node::Step(2)], "both stay selected");
    assert_eq!(steps_back(&mut rt), before + 1);
    undo(&mut rt);
    assert_eq!((place(&rt, Node::Step(1)), place(&rt, Node::Step(2))), (b, c));

    let (x, y) = at(&rt, "workflow-step-1");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 30.0, y + 30.0);
    rt.pointer_move(x + 60.0, y + 60.0);
    rt.frame(1.0 / 60.0);
    assert_ne!(place(&rt, Node::Step(2)), c, "the other follows the pointer");
    rt.key(rune::KeyEvent { key: Key::Escape, mods: NONE });
    rt.pointer_up(x + 60.0, y + 60.0);
    rt.frame(1.0 / 60.0);
    assert_eq!((place(&rt, Node::Step(1)), place(&rt, Node::Step(2))), (b, c), "Escape puts both back");
}

#[test]
fn arrows_move_every_selected_card_in_one_undo_step() {
    let mut rt = canvas(scenes::workflow_branch);
    pick(&mut rt, &["workflow-start", "workflow-step-3"]);
    let (s, d) = (place(&rt, Node::Start), place(&rt, Node::Step(3)));
    let before = steps_back(&mut rt);
    key(&mut rt, Key::Right, false);
    rt.key(rune::KeyEvent { key: Key::Down, mods: SHIFT });
    rt.frame(1.0 / 60.0);
    let moved = |p: [f32; 2]| [p[0] + 16.0, p[1] + 64.0];
    assert_eq!(place(&rt, Node::Start), moved(s));
    assert_eq!(place(&rt, Node::Step(3)), moved(d), "Shift moves four times as far");
    assert_eq!(steps_back(&mut rt), before + 1);
    undo(&mut rt);
    assert_eq!((place(&rt, Node::Start), place(&rt, Node::Step(3))), (s, d));
}

#[test]
fn delete_removes_every_selected_step_but_start_and_mends_the_links() {
    let mut rt = canvas(scenes::workflow_branch);
    pick(&mut rt, &["workflow-start", "workflow-step-0", "workflow-step-1"]);
    let before = steps_back(&mut rt);
    key(&mut rt, Key::Delete, false);
    let editor = &rt.state.workflow_editor;
    let ids: Vec<StepId> = editor.steps.iter().map(|s| s.id).collect();
    assert_eq!(ids, [StepId(3), StepId(4)], "both steps went, and Start stayed");
    assert_eq!(editor.first, Some(0), "Start goes on to the approval");
    assert_eq!(editor.steps[0].next, Some(1));
    assert_eq!(editor.steps[0].branch, None, "the branch to a removed step stops the workflow");
    assert!(cards(&rt).is_empty());
    assert_eq!(steps_back(&mut rt), before + 1);
    undo(&mut rt);
    assert_eq!(rt.state.workflow_editor.steps.len(), 4, "one undo brings both back");
    assert_eq!(rt.state.workflow_editor.steps[2].branch, Some(0));

    pick(&mut rt, &["workflow-step-0", "workflow-step-1"]);
    press(&mut rt, "workflow-remove-selected");
    assert_eq!(rt.state.workflow_editor.steps.len(), 2, "the panel's Remove steps does the same");
    pick(&mut rt, &["workflow-start"]);
    key(&mut rt, Key::Delete, false);
    assert_eq!(rt.state.workflow_editor.steps.len(), 2, "Start alone is never removed");
}

#[test]
fn duplicating_copies_steps_with_links_inside_remapped_and_links_out_kept() {
    let mut rt = canvas(scenes::workflow_branch);
    pick(&mut rt, &["workflow-step-1", "workflow-step-2"]);
    let before = steps_back(&mut rt);
    chord(&mut rt, 'd', COMMAND);
    let editor = &rt.state.workflow_editor;
    assert_eq!(editor.steps.len(), 6);
    let (review, approve) = (&editor.steps[4], &editor.steps[5]);
    assert_eq!((review.id, approve.id), (StepId(5), StepId(6)), "fresh ids");
    assert_eq!(
        (review.text.text.as_str(), review.kind, review.agent),
        ("Review today's changes.", editor.steps[1].kind, editor.steps[1].agent)
    );
    assert_eq!(review.next, Some(5), "the review's copy goes on to the approval's copy");
    assert_eq!(approve.next, Some(3), "the approval's copy goes on to the deploy, as the original");
    assert_eq!(approve.branch, Some(0), "and is sent back to the fix when rejected");
    let was = editor.steps[1].at;
    assert_eq!(review.at, Point { x: was.x + 32, y: was.y + 32 });
    assert!(!editor.reached(4), "nothing leads to the copies");
    assert_eq!(cards(&rt), [Node::Step(4), Node::Step(5)], "the copies are selected");
    assert_eq!(steps_back(&mut rt), before + 1);
    press(&mut rt, "workflow-save");
    let error = rt.state.workflow_editor.error.clone().unwrap_or_default();
    assert!(error.contains("isn't connected"), "saving says so: {error}");
    undo(&mut rt);
    assert_eq!(rt.state.workflow_editor.steps.len(), 4, "one undo takes both copies away");
    assert!(cards(&rt).is_empty(), "the copies leave the selection");

    pick(&mut rt, &["workflow-step-0", "workflow-step-3"]);
    press(&mut rt, "workflow-duplicate");
    assert_eq!(rt.state.workflow_editor.steps.len(), 6, "the panel's Duplicate does the same");
    undo(&mut rt);
    press(&mut rt, "workflow-step-3");
    press(&mut rt, "step-duplicate");
    let editor = &rt.state.workflow_editor;
    assert_eq!(editor.steps.len(), 5);
    assert_eq!(editor.steps[4].id, StepId(9), "an id never given out before");
    assert_eq!(editor.selected, Some(Selected::Card(Node::Step(4))), "the copy shows in the panel");
}

#[test]
fn members_pick_one_card_and_duplicate_nothing() {
    let server = rtveli_server::test_support::demo_server();
    let mut rt = runtime(App::new(connect(&server, &server.member)));
    let Some(id) = rt.state.core.workflows().first().map(|w| w.id) else { panic!("the demo has a workflow") };
    set(&mut rt, |app| app.edit_workflow(id));
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    pick(&mut rt, &["workflow-step-0", "workflow-step-1"]);
    assert_eq!(cards(&rt), [Node::Step(1)], "Shift-click selects just the card");
    assert!(!visible(&rt, "step-duplicate"));
    chord(&mut rt, 'a', COMMAND);
    assert_eq!(cards(&rt), [Node::Step(1)], "⌘A does nothing");
    let steps = rt.state.workflow_editor.steps.len();
    chord(&mut rt, 'd', COMMAND);
    assert_eq!(rt.state.workflow_editor.steps.len(), steps, "⌘D does nothing");
}

#[test]
fn the_group_heading_counts_steps_only_in_the_right_plural() {
    let mut rt = canvas(scenes::workflow_branch);
    let title = |rt: &Runtime<App>| text_of(rt, "workflow-group-title");
    pick(&mut rt, &["workflow-start", "workflow-step-1"]);
    assert_eq!(title(&rt).as_deref(), Some("1 step selected"), "Start isn't a step");
    hold(&mut rt, SHIFT);
    press(&mut rt, "workflow-step-2");
    hold(&mut rt, NONE);
    assert_eq!(cards(&rt).len(), 3);
    assert_eq!(title(&rt).as_deref(), Some("2 steps selected"));
}

/// A copy lies 32 right and 32 down over its original, drawn on top: a line or branch let go
/// where both are goes to the copy.
#[test]
fn a_line_or_branch_dropped_where_cards_overlap_goes_to_the_one_on_top() {
    let mut rt = canvas(scenes::workflow_branch);
    press(&mut rt, "workflow-step-3");
    chord(&mut rt, 'd', COMMAND);
    let copy = &rt.state.workflow_editor.steps[4];
    assert_eq!(
        copy.at,
        Point { x: rt.state.workflow_editor.steps[3].at.x + 32, y: rt.state.workflow_editor.steps[3].at.y + 32 }
    );
    let on_both = at(&rt, &format!("workflow-step-{}", copy.serial));
    let branch = at(&rt, "workflow-step-0-branch");
    drag(&mut rt, branch, on_both);
    assert_eq!(rt.state.workflow_editor.branch_of(0), Some(4), "the branch goes to the copy");
    let line = at(&rt, "workflow-start-out");
    drag(&mut rt, line, on_both);
    assert_eq!(rt.state.workflow_editor.next_of(Node::Start), Some(4), "and so does Start's line");
}

#[test]
fn command_d_duplicates_from_anywhere_in_the_editor_but_a_text_field_or_a_sheet() {
    let mut rt = canvas(scenes::workflow_branch);
    press(&mut rt, "workflow-step-3");
    press(&mut rt, "step-duplicate");
    assert_eq!(rt.state.workflow_editor.steps.len(), 5);
    assert_eq!(focused(&rt).as_deref(), Some("step-duplicate"), "focus stays on the panel's button");
    chord(&mut rt, 'd', COMMAND);
    assert_eq!(rt.state.workflow_editor.steps.len(), 6, "⌘D there duplicates again");
    assert_eq!(rt.state.workflow_editor.selected, Some(Selected::Card(Node::Step(5))));

    press(&mut rt, "step-text");
    chord(&mut rt, 'd', COMMAND);
    assert_eq!(rt.state.workflow_editor.steps.len(), 6, "a text field keeps ⌘D");

    press(&mut rt, "workflow-step-0");
    set(&mut rt, |app| app.shortcuts = true);
    chord(&mut rt, 'd', COMMAND);
    assert_eq!(rt.state.workflow_editor.steps.len(), 6, "nothing changes under the shortcut sheet");
}

/// A card dragged past the canvas's edge, under the docked panel, and let go over its hidden
/// part gets no press: the next Space on it is its own.
#[test]
fn space_on_a_card_let_go_under_the_panel_selects_it() {
    let mut rt = canvas(scenes::workflow_branch);
    let Some(edge) = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("workflow-canvas"))
        .map(|e| e.visible[0] + e.visible[2])
    else {
        panic!("the canvas shows")
    };
    let (x, y) = at(&rt, "workflow-step-3");
    drag(&mut rt, (x, y), (edge + 40.0, y));
    assert_eq!(focused(&rt).as_deref(), Some("workflow-step-3"));
    set(&mut rt, |app| app.workflow_editor.select(None));
    key(&mut rt, Key::Text(" ".into()), false);
    assert_eq!(rt.state.workflow_editor.selected, Some(Selected::Card(Node::Step(3))), "Space selects it");
}
