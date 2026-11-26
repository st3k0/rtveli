//! Running steps at once on the workflow canvas and in its panel: a Run at once added with its
//! Wait for all, its lines added and removed, saved as it was, and a run going along both lines.

use rtveli_core::model::{MessageBody, Next, StepId, StepKind};
use rtveli_core::{Command, Need};
use rune::Runtime;

use super::{assert_on_screen, at, canvas, drag, live_run, press, set, visible, words};
use crate::app::{App, Node, Selected, StepType};
use crate::scenes;
use crate::scenes::kinds::harvest_turn;
use crate::ui::workflow_path::Path;

fn kinds(rt: &Runtime<App>) -> Vec<StepType> {
    rt.state.workflow_editor.steps.iter().map(|s| s.kind).collect()
}

/// The open workflow as saved: each step's id, what it does and where it goes next.
fn saved(rt: &Runtime<App>) -> Vec<(StepId, StepKind, Next)> {
    let Some(id) = rt.state.workflow_editor.workflow else { panic!("a saved workflow is open") };
    let Some(workflow) = rt.state.core.workflow(id) else { panic!("it's saved") };
    workflow.spec.steps.iter().map(|s| (s.id, s.kind.clone(), s.next)).collect()
}

/// Where canvas point `p` shows in the window.
fn on_screen(rt: &Runtime<App>, p: [f32; 2]) -> (f32, f32) {
    let editor = &rt.state.workflow_editor;
    let (camera, view) = (&editor.camera, editor.viewport);
    (view[0] + p[0] * camera.zoom + camera.offset[0], view[1] + p[1] * camera.zoom + camera.offset[1])
}

/// The rows of `run`'s step-by-step list, as they read.
fn rows(rt: &Runtime<App>, run: rtveli_core::model::RunId) -> Vec<String> {
    (0..).map_while(|n| words(rt, &format!("workflow-path-{}-{n}", run.0))).collect()
}

#[test]
fn the_split_scenes_lay_out_their_parts() {
    assert_on_screen(
        &canvas(scenes::workflow_split),
        &[
            "palette-split",
            "workflow-step-0-out",
            "workflow-step-0-out-1",
            "workflow-step-0-line-0-label",
            "workflow-step-0-line-1-label",
            "workflow-step-4-in",
        ],
    );
    let Some(run) = live_run(&canvas(scenes::workflow_split_live)).map(|(run, ..)| run) else { panic!("it runs") };
    assert_on_screen(
        &canvas(scenes::workflow_split_live),
        &["workflow-step-2-run", "workflow-step-3-run", &format!("canvas-approve-{}-a", run.0)],
    );
}

#[test]
fn run_at_once_adds_both_cards_with_their_lines_connected() {
    let mut rt = canvas(scenes::workflow_new);
    press(&mut rt, "palette-split");
    assert_eq!(kinds(&rt), [StepType::Split, StepType::Join]);
    let editor = &rt.state.workflow_editor;
    assert_eq!(editor.selected_step(), Some(0), "the Run at once is selected");
    assert_eq!(editor.lines_of(0), [Some(1), Some(1)], "both lines go straight to Wait for all");
    assert_eq!(editor.join_of(0), Some(1));
    assert_eq!(editor.steps[1].at.y - editor.steps[0].at.y, 3 * 144, "three rows below");
    assert_eq!(editor.chain(), [0, 1]);
    assert_on_screen(&rt, &["workflow-step-0-out", "workflow-step-0-out-1", "split-count", "split-add"]);
    assert_eq!(words(&rt, "split-count").as_deref(), Some("2 lines run at the same time"));
    // A step dragged onto the second line goes on it.
    let Some(middle) = rt.state.workflow_editor.line_middle(Node::Step(0), 1) else { panic!("line B is drawn") };
    let chip = at(&rt, "palette-ask");
    let to = on_screen(&rt, middle);
    drag(&mut rt, chip, to);
    assert_eq!(kinds(&rt), [StepType::Split, StepType::Join, StepType::Ask]);
    assert_eq!(rt.state.workflow_editor.lines_of(0), [Some(1), Some(2)], "line B starts at the new step");
    assert_eq!(rt.state.workflow_editor.steps[2].next, Some(1), "and it goes on to Wait for all");
}

#[test]
fn a_chain_is_added_and_one_removed_with_its_steps() {
    let mut rt = canvas(scenes::workflow_split);
    press(&mut rt, "workflow-step-0");
    press(&mut rt, "split-add");
    press(&mut rt, "split-add");
    assert_eq!(rt.state.workflow_editor.lines_of(0), [Some(1), Some(3), Some(4), Some(4)], "C and D go to the join");
    assert!(rt.find("split-add").is_none(), "four lines at most");
    assert_eq!(words(&rt, "split-count").as_deref(), Some("4 lines run at the same time"));
    press(&mut rt, "split-remove-3");
    assert_eq!(rt.state.workflow_editor.lines_of(0).len(), 3);
    // Line B is Rusa's notes: it goes with its step.
    press(&mut rt, "split-remove-1");
    assert_eq!(kinds(&rt), [StepType::Split, StepType::Ask, StepType::Approve, StepType::Join, StepType::Post]);
    assert_eq!(rt.state.workflow_editor.lines_of(0), [Some(1), Some(3)]);
    assert!(rt.find("split-remove-0").is_none(), "two lines stay");
    assert_eq!(rt.state.workflow_editor.selected_step(), Some(0), "the Run at once stays selected");
}

#[test]
fn removing_either_card_removes_both() {
    let mut rt = canvas(scenes::workflow_split);
    press(&mut rt, "workflow-step-0");
    press(&mut rt, "step-remove");
    assert_eq!(kinds(&rt), [StepType::Ask, StepType::Approve, StepType::Ask, StepType::Post]);
    let editor = &rt.state.workflow_editor;
    assert_eq!(editor.chain(), [0, 1, 3], "Start goes on to Dato, and the approval to the post");
    assert_eq!(editor.steps[2].next, Some(3), "Rusa's step goes on to the post, unconnected");

    let mut rt = canvas(scenes::workflow_split);
    press(&mut rt, "workflow-step-4");
    super::key(&mut rt, rune::Key::Delete, false);
    assert!(!kinds(&rt).iter().any(|k| matches!(k, StepType::Split | StepType::Join)), "{:?}", kinds(&rt));
}

#[test]
fn a_workflow_with_a_split_is_saved_as_it_was() {
    let mut rt = canvas(scenes::workflow_split);
    let before = saved(&rt);
    assert!(matches!(&before[0].1, StepKind::Split { also } if also == &[StepId(4)]), "{before:?}");
    let draft = rt.state.workflow_editor.spec(|_| None).unwrap_or_else(|e| panic!("{e}"));
    let draft: Vec<_> = draft.steps.iter().map(|s| (s.id, s.kind.clone(), s.next)).collect();
    assert_eq!(draft, before, "the form reads back what it opened");
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    assert_eq!(saved(&rt), before, "and saves it so");
    let id = rt.state.core.workflows().iter().find(|w| w.name() == "Release day").map(|w| w.id);
    set(&mut rt, |app| app.edit_workflow(id.unwrap_or_else(|| panic!("saved"))));
    assert_eq!(rt.state.workflow_editor.lines_of(0), [Some(1), Some(3)], "reopened with both lines");
}

#[test]
fn both_lines_show_live_and_one_lines_approval_is_answered_on_its_card() {
    let mut rt = canvas(scenes::workflow_split_live);
    let Some((run, ..)) = live_run(&rt) else { panic!("Release day runs") };
    assert_eq!(words(&rt, "workflow-step-3").as_deref(), Some("Step 4, working"), "Rusa on line B");
    assert_eq!(words(&rt, "workflow-step-2").as_deref(), Some("Step 3, waiting for you"), "you on line A");
    assert!(rt.find(&format!("canvas-approve-{}", run.0)).is_none(), "keyed by its line");
    press(&mut rt, &format!("canvas-approve-{}-a", run.0));
    let Some(harvest) = rt.state.workflow_editor.channel else { panic!("it posts in #harvest") };
    let answered = rt.state.core.messages(harvest).iter().find_map(|m| match &m.body {
        MessageBody::Approval { run: r, step, approved, .. } if *r == run => Some((*step, *approved)),
        _ => None,
    });
    assert_eq!(answered, Some((Some(StepId(3)), Some(true))), "its own step answered");
    assert_eq!(rt.state.workflow_editor.selected, None, "the press didn't select the card");
    assert!(rt.find("workflow-step-2-run").is_none(), "line A left the approval");
    assert_on_screen(&rt, &["workflow-step-3-run"]);
}

#[test]
fn wait_for_all_says_how_many_lines_are_there() {
    let mut rt = canvas(scenes::workflow_split_live);
    let Some((run, ..)) = live_run(&rt) else { panic!("Release day runs") };
    press(&mut rt, &format!("canvas-approve-{}-a", run.0));
    assert_on_screen(&rt, &["workflow-step-4-run"]);
    assert_eq!(words(&rt, "workflow-step-4").as_deref(), Some("Step 5, 1 of 2 here"));
    set(&mut rt, |app| harvest_turn(app, "Rusa", "The notes are in `notes.md`."));
    assert!(live_run(&rt).is_none(), "both here: it went on, posted, and finished");
    assert!(rt.find("workflow-step-4-run").is_none());
}

#[test]
fn the_runs_steps_carry_their_lines_letters() {
    let rt = canvas(scenes::workflow_split_live);
    let Some((run, ..)) = live_run(&rt) else { panic!("Release day runs") };
    let rows = rows(&rt, run);
    let expected = [
        "Step 1, Run at once: Done, ",
        "Step 2A, Dato: Done, ",
        "Step 4B, Rusa: Working, ",
        "Step 3A, Your approval: Waiting for you, ",
    ];
    assert_eq!(rows.len(), expected.len(), "{rows:?}");
    for (row, start) in rows.iter().zip(expected) {
        assert!(row.starts_with(start), "{row:?} starts {start:?}");
    }
    let path = Path::of(&rt.state);
    for (from, to) in [(0, 1), (0, 3), (1, 2)] {
        assert!(path.took(from, to, false), "{from} to {to}");
    }
    assert!(!path.took(3, 2, false) && !path.took(1, 3, false), "the lines aren't run into each other");
}

#[test]
fn a_lines_error_is_said_in_the_persons_words() {
    rtveli_i18n::use_marked();
    let mut rt = canvas(scenes::workflow_new);
    // Marked words are too wide for the palette's chips.
    set(&mut rt, |app| {
        app.workflow_editor.name.replace_text("Release day");
        app.add_canvas_step(StepType::Split);
    });
    press(&mut rt, "workflow-save");
    let error = rt.state.workflow_editor.error.clone();
    rtveli_i18n::use_language(&rtveli_i18n::LANGUAGES[0]);
    let said = "\u{27e6}Two lines from step 1 start at the same step. Give each line its own steps.\u{27e7}";
    assert_eq!(error.as_deref(), Some(said), "both lines still go straight to Wait for all");
}

#[test]
fn two_lines_approvals_wait_on_you_as_two_cards() {
    let mut rt = canvas(scenes::workflow_split);
    let Some(workflow) = rt.state.workflow_editor.workflow else { panic!("Release day is open") };
    let Some(mut spec) = rt.state.core.workflow(workflow).map(|w| w.spec.clone()) else { panic!("saved") };
    // Both lines start with an approval.
    spec.steps[1].kind = StepKind::Approve { text: "Review today's changes?".into(), on_reject: None };
    spec.steps[3].kind = StepKind::Approve { text: "Publish the notes?".into(), on_reject: None };
    set(&mut rt, |app| {
        for command in [Command::UpdateWorkflow { workflow, spec }, Command::RunWorkflow { workflow, from_step: None }]
        {
            if let Err(e) = app.core.execute(command) {
                panic!("{e}");
            }
        }
        app.open_needs();
    });
    let Some((run, ..)) = live_run_of(&rt, workflow) else { panic!("it runs") };
    let steps: Vec<_> = rt
        .state
        .core
        .needs()
        .into_iter()
        .filter_map(|n| match n {
            Need::Approval { run: r, step, .. } if r == run => step,
            _ => None,
        })
        .collect();
    assert_eq!(steps, [StepId(2), StepId(4)], "one need for each line's approval");
    let card = |step: u32| format!("need-approval-{}-{step}", run.0);
    assert!(visible(&rt, &card(2)) && visible(&rt, &card(4)), "two cards");
    press(&mut rt, &format!("{}-approve", card(4)));
    let threads = rt.state.core.active_run(workflow).map(|r| r.threads.clone()).unwrap_or_default();
    let arrived: Vec<_> = threads.iter().map(|t| (t.id, t.step_id, t.status)).collect();
    use rtveli_core::model::ThreadStatus;
    assert_eq!(
        arrived,
        [(1, StepId(2), ThreadStatus::AwaitingApproval), (2, StepId(5), ThreadStatus::Arrived)],
        "the notes' line went on; the review still waits"
    );
    assert!(visible(&rt, &card(2)) && rt.find(&card(4)).is_none(), "its card went, the other stays");
}

fn live_run_of(
    rt: &Runtime<App>,
    workflow: rtveli_core::model::WorkflowId,
) -> Option<(rtveli_core::model::RunId, rtveli_core::model::RunStatus)> {
    rt.state.core.active_run(workflow).map(|r| (r.id, r.status))
}

#[test]
fn a_second_lines_line_is_selected_and_removed() {
    let mut rt = canvas(scenes::workflow_new);
    press(&mut rt, "palette-split");
    set(&mut rt, |app| app.workflow_editor.select(Some(Selected::Also(0, 1))));
    assert_on_screen(&rt, &["workflow-line-remove"]);
    press(&mut rt, "workflow-line-remove");
    assert_eq!(rt.state.workflow_editor.lines_of(0), [Some(1), None], "line B leads nowhere");
    press(&mut rt, "workflow-save");
    let said = "A line from step 1 never reaches Wait for all.";
    assert_eq!(rt.state.workflow_editor.error.as_deref(), Some(said));
}

#[test]
fn one_line_waiting_for_approval_says_waiting_while_the_other_works() {
    use rtveli_core::model::RunStatus;
    let mut rt = canvas(scenes::workflow_split_live);
    let Some(run) = rt.state.workflow_editor.workflow.and_then(|w| rt.state.core.active_run(w)) else { panic!("runs") };
    assert!(run.status == RunStatus::Running && run.awaits_approval(), "line A waits, Rusa writes on line B");
    let status = words(&rt, "workflow-status").unwrap_or_default();
    assert!(status.contains("waiting for your approval (step 3)"), "{status:?}");
    set(&mut rt, |app| app.show_section(crate::app::Section::Workflows));
    assert!(
        rt.elements().iter().any(|e| e.text.as_deref() == Some("Waiting for approval") && !e.exiting),
        "the sidebar's row says it waits"
    );
}

#[test]
fn a_line_at_wait_for_all_lights_its_last_line_there() {
    let mut rt = canvas(scenes::workflow_split_live);
    let card = |rt: &Runtime<App>, id: u32| rt.state.workflow_editor.steps.iter().position(|s| s.id == StepId(id));
    let (Some(notes), Some(join)) = (card(&rt, 4), card(&rt, 5)) else { panic!("Rusa's step and Wait for all") };
    assert!(!Path::of(&rt.state).took(notes, join, false), "Rusa is still writing");
    set(&mut rt, |app| harvest_turn(app, "Rusa", "The notes are in `notes.md`."));
    assert!(live_run(&rt).is_some(), "line B waits at Wait for all for line A's approval");
    assert!(Path::of(&rt.state).took(notes, join, false), "line B went to Wait for all");
}
