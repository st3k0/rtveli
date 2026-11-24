//! A run's path on the workflow canvas and in the panel: the cards it ran more than once, the
//! lines it took, and its steps one by one.

use rune::Runtime;

use super::{assert_on_screen, canvas, live_run, press, set, words};
use crate::app::{App, Node, Selected};
use crate::scenes;
use crate::ui::workflow_path::Path;

/// The rows of `run`'s step-by-step list, as they read.
fn rows(rt: &Runtime<App>, run: rtveli_core::model::RunId) -> Vec<String> {
    (0..).map_while(|n| words(rt, &format!("workflow-path-{}-{n}", run.0))).collect()
}

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no `{key}` on screen")).rect
}

fn keys_with(rt: &Runtime<App>, part: &str) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key).filter(|k| k.contains(part)).collect()
}

#[test]
fn a_looped_past_run_counts_its_cards_and_lights_the_lines_it_took() {
    let rt = canvas(scenes::workflow_path);
    for card in 0..3 {
        assert_eq!(words(&rt, &format!("workflow-step-{card}-count")).as_deref(), Some("2×"), "card {card}");
    }
    assert!(words(&rt, "workflow-step-3-count").is_none(), "the deploy ran once");
    let count = rect(&rt, "workflow-step-0-count");
    assert!(count[0] - rect(&rt, "workflow-step-0")[0] < 16.0, "the count leads the card's head: {count:?}");
    let path = Path::of(&rt.state);
    assert_eq!((0..4).map(|i| path.visits(i)).collect::<Vec<_>>(), [2, 2, 2, 1]);
    for (from, to, branch) in [(0, 1, false), (1, 2, false), (2, 0, true), (2, 3, false)] {
        assert!(path.took(from, to, branch), "{from} to {to}");
    }
    assert!(!path.took(2, 0, false) && !path.took(0, 2, false), "only the lines it took");
    assert!(path.took_line(Node::Start, 0), "it started from Start");
    assert!((1..4).all(|i| !path.took_line(Node::Start, i)), "Start leads only to the first step");
}

#[test]
fn a_runs_steps_list_its_path_and_pressing_one_selects_its_card() {
    let mut rt = canvas(scenes::workflow_path);
    let Some(run) = rt.state.workflow_editor.selected_run else { panic!("the scene picks the run") };
    let rows = rows(&rt, run);
    let expected = [
        "Step 1, Rusa: Done, ",
        "Step 2, Dato: Done, ",
        "Step 3, Your approval: Rejected: “Bump the version first.”, ",
        "Step 1, Rusa: Done, ",
        "Step 2, Dato: Done, ",
        "Step 3, Your approval: Approved, ",
        "Step 4, Rusa: Done, ",
    ];
    assert_eq!(rows.len(), expected.len(), "{rows:?}");
    for (row, start) in rows.iter().zip(expected) {
        assert!(row.starts_with(start), "{row:?} starts {start:?}");
    }
    let who = |rt: &Runtime<App>, n: usize| words(rt, &format!("workflow-path-{}-{n}-who", run.0));
    assert_eq!(who(&rt, 2).as_deref(), Some("Step 3 · Your approval"));
    assert_eq!(who(&rt, 6).as_deref(), Some("Step 4 · Rusa"));
    press(&mut rt, &format!("workflow-path-{}-4", run.0));
    assert_eq!(rt.state.workflow_editor.selected, Some(Selected::Card(Node::Step(1))));
    assert_eq!(rt.state.workflow_editor.selected_run, Some(run), "the run still shows");
}

#[test]
fn a_step_taken_out_only_of_the_draft_still_names_its_agent() {
    let mut rt = canvas(scenes::workflow_path);
    let Some(run) = rt.state.workflow_editor.selected_run else { panic!("the scene picks the run") };
    let who = |rt: &Runtime<App>| words(rt, &format!("workflow-path-{}-6-who", run.0));
    press(&mut rt, "workflow-step-3");
    press(&mut rt, "step-remove");
    assert_eq!(who(&rt).as_deref(), Some("Step 4 · Rusa"), "the saved workflow still has it");
    press(&mut rt, "workflow-save");
    assert_eq!(who(&rt).as_deref(), Some("Step 4 · No longer in this workflow"));
}

#[test]
fn a_cards_count_follows_the_live_runs_chip() {
    let rt = canvas(scenes::workflow_path_live);
    assert_eq!(words(&rt, "workflow-step-1-count").as_deref(), Some("2×"), "Dato reviews again");
    let count = rect(&rt, "workflow-step-1-count");
    let chip = rect(&rt, "workflow-step-1-run");
    assert!(count[0] >= chip[0] + chip[2], "the count follows the run's chip: {count:?} {chip:?}");
}

#[test]
fn an_old_run_without_a_path_marks_only_where_it_ended() {
    let mut rt = canvas(scenes::workflow_past_run);
    set(&mut rt, |app| app.workflow_editor.runs.iter_mut().for_each(|r| r.path.clear()));
    assert_on_screen(&rt, &["workflow-step-1-run"]);
    assert!(keys_with(&rt, "-count").is_empty(), "no counts");
    assert!(keys_with(&rt, "workflow-path-").is_empty(), "no list");
    let path = Path::of(&rt.state);
    assert!((0..3).all(|i| path.visits(i) == 0) && !path.took(0, 1, false), "nothing ringed or lit");
    assert!(!path.took_line(Node::Start, 0), "nor Start's line");
}

#[test]
fn the_live_runs_list_grows_as_it_advances() {
    let mut rt = canvas(scenes::workflow_waiting);
    let Some((run, ..)) = live_run(&rt) else { panic!("Release waits") };
    let before = rows(&rt, run);
    assert_eq!(before.len(), 3, "{before:?}");
    assert!(before[2].starts_with("Step 3, Your approval: Waiting for you, "), "{before:?}");
    press(&mut rt, &format!("canvas-approve-{}", run.0));
    let after = rows(&rt, run);
    assert_eq!(after.len(), 4, "{after:?}");
    assert!(after[2].starts_with("Step 3, Your approval: Approved, "), "{after:?}");
    assert!(after[3].starts_with("Step 4, Rusa: Working, "), "{after:?}");
}
