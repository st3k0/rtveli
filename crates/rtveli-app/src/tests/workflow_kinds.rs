//! Deciding, waiting and posting steps on the workflow canvas and in its panel: added from the
//! palette or its menu, edited, saved as they were, and shown while a run goes through them.

use rtveli_core::model::{Next, RunStatus, Step, StepId, StepKind, WaitFor};
use rune::{Key, Runtime};

use super::{assert_on_screen, at, canvas, drag, focused, key, live_run, press, preview, set, visible, words};
use crate::app::{App, StepType};
use crate::scenes;
use crate::scenes::kinds::harvest_turn;

/// The kinds of the cards on the canvas, in the order they were added.
fn kinds(rt: &Runtime<App>) -> Vec<StepType> {
    rt.state.workflow_editor.steps.iter().map(|s| s.kind).collect()
}

/// The open workflow as saved: each step's id, what it does and where it goes next.
fn saved(rt: &Runtime<App>) -> Vec<(StepId, StepKind, Next)> {
    let Some(id) = rt.state.workflow_editor.workflow else { panic!("a saved workflow is open") };
    let Some(workflow) = rt.state.core.workflow(id) else { panic!("it's saved") };
    workflow.spec.steps.iter().map(|s| (s.id, s.kind.clone(), s.next)).collect()
}

fn step(rt: &Runtime<App>, n: usize) -> Step {
    let Some(id) = rt.state.workflow_editor.workflow else { panic!("a saved workflow is open") };
    let Some(workflow) = rt.state.core.workflow(id) else { panic!("it's saved") };
    workflow.spec.steps[n].clone()
}

/// Whether some text on screen reads exactly `words`.
fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

#[test]
fn the_kinds_scenes_lay_out_their_parts() {
    assert_on_screen(
        &canvas(scenes::workflow_kinds),
        &[
            "palette-ask",
            "palette-decide",
            "palette-approval",
            "palette-wait",
            "palette-post",
            "workflow-step-1-next-label",
            "workflow-step-1-branch-label",
        ],
    );
    assert_on_screen(&preview(scenes::workflow_kinds_narrow), &["palette-add", "palette-add-menu", "palette-add-post"]);
    assert_on_screen(&canvas(scenes::workflow_waiting_wait), &["workflow-step-3-run", "workflow-status"]);
}

#[test]
fn every_kind_is_added_from_the_palette() {
    let mut rt = canvas(scenes::workflow_new);
    assert!(rt.find("palette-add").is_none(), "a wide canvas shows every kind");
    for kind in StepType::ALL {
        press(&mut rt, &format!("palette-{}", kind.word()));
        let last = rt.state.workflow_editor.steps.len() - 1;
        assert_eq!(rt.state.workflow_editor.selected_step(), Some(last), "the new {kind:?} is selected");
    }
    assert_eq!(kinds(&rt), StepType::ALL);
    assert_eq!(rt.state.workflow_editor.chain(), [0, 1, 2, 3, 4], "each goes after the last");
    // Dragged onto the canvas, beside the chain.
    let (x, y) = at(&rt, "workflow-step-2");
    let chip = at(&rt, "palette-decide");
    drag(&mut rt, chip, (x + 240.0, y));
    assert_eq!(kinds(&rt).last(), Some(&StepType::Decide));
}

#[test]
fn every_kind_is_added_from_the_add_a_step_menu() {
    let mut rt = preview(scenes::workflow_new);
    assert!(rt.find("palette-ask").is_none(), "a narrow canvas has one chip");
    for kind in StepType::ALL {
        press(&mut rt, "palette-add");
        assert!(visible(&rt, "palette-add-menu"), "the chip opens its menu");
        press(&mut rt, &format!("palette-add-{}", kind.word()));
        assert!(!visible(&rt, "palette-add-menu"), "a row closes it");
        let last = rt.state.workflow_editor.steps.len() - 1;
        assert_eq!(rt.state.workflow_editor.selected_step(), Some(last), "the new {kind:?} is selected");
    }
    assert_eq!(kinds(&rt), StepType::ALL);
    // A row dragged out hides the menu, drops its step where it's let go, and closes the menu.
    press(&mut rt, "palette-add");
    let (x, y) = at(&rt, "workflow-step-0");
    let row = at(&rt, "palette-add-wait");
    drag(&mut rt, row, (x + 260.0, y + 40.0));
    assert_eq!(kinds(&rt).len(), 6);
    assert_eq!(kinds(&rt).last(), Some(&StepType::Wait));
    assert!(!rt.state.workflow_editor.add_menu && !visible(&rt, "palette-add-menu"), "the menu closed");
}

#[test]
fn the_add_a_step_menu_works_from_the_keyboard() {
    let mut rt = preview(scenes::workflow_new);
    for _ in 0..40 {
        if focused(&rt).as_deref() == Some("palette-add") {
            break;
        }
        key(&mut rt, Key::Tab, false);
    }
    assert_eq!(focused(&rt).as_deref(), Some("palette-add"), "Tab reaches the chip");
    key(&mut rt, Key::Down, false);
    assert!(visible(&rt, "palette-add-menu"), "↓ opens the menu");
    assert_eq!(focused(&rt).as_deref(), Some("palette-add-ask"), "on its first row");
    key(&mut rt, Key::Down, false);
    assert_eq!(focused(&rt).as_deref(), Some("palette-add-decide"));
    key(&mut rt, Key::End, false);
    assert_eq!(focused(&rt).as_deref(), Some("palette-add-post"));
    key(&mut rt, Key::Escape, false);
    assert!(!visible(&rt, "palette-add-menu"), "Escape closes it");
    assert_eq!(focused(&rt).as_deref(), Some("palette-add"), "and gives focus back to the chip");
    assert!(rt.state.workflow_editor.steps.is_empty(), "nothing was added");
    key(&mut rt, Key::Down, false);
    key(&mut rt, Key::Enter, false);
    assert_eq!(kinds(&rt), [StepType::Ask], "Enter adds the focused row's kind");
}

#[test]
fn all_five_kinds_save_as_they_were() {
    let mut rt = canvas(scenes::workflow_kinds);
    let before = saved(&rt);
    let kinds: Vec<_> = before.iter().map(|(_, kind, _)| std::mem::discriminant(kind)).collect();
    assert_eq!(kinds.len(), 5);
    assert!(kinds.windows(2).all(|w| w[0] != w[1]), "one of each kind");
    let spec = rt.state.workflow_editor.spec(|_| None).unwrap_or_else(|e| panic!("{e}"));
    let again: Vec<_> = spec.steps.iter().map(|s| (s.id, s.kind.clone(), s.next)).collect();
    // The saved steps leave `next` to the following step; the form writes every link out.
    let follows = |steps: &[(StepId, StepKind, Next)]| -> Vec<(StepId, StepKind)> {
        steps.iter().map(|(id, kind, _)| (*id, kind.clone())).collect()
    };
    assert_eq!(follows(&again), follows(&before), "the form reads every kind as it is");
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    assert_eq!(follows(&saved(&rt)), follows(&before), "and saving changes none of them");
    assert!(rt.state.may_leave(), "nothing is left unsaved");
}

#[test]
fn each_kinds_fields_save() {
    use rtveli_core::model::AgentId;
    let mut rt = canvas(scenes::workflow_kinds);
    // The decision: its agent and question.
    press(&mut rt, "workflow-step-1");
    assert_eq!(words(&rt, "inspector-title").as_deref(), Some("Step 2 · Let an agent decide"));
    assert!(shows(&rt, "If yes, go to") && shows(&rt, "If no, go to"));
    press(&mut rt, "step-agent-1");
    set(&mut rt, |app| app.workflow_editor.steps[1].text.replace_text("Is the build green?"));
    // The post, below the fold: brought into view and selected, as its row in a run's steps does.
    set(&mut rt, |app| app.show_path_step(4));
    assert_eq!(words(&rt, "inspector-title").as_deref(), Some("Step 5 · Post a message"));
    assert!(rt.find("step-branch").is_none() && rt.find("step-agents").is_none(), "a post has neither");
    set(&mut rt, |app| app.workflow_editor.steps[4].text.replace_text("Tagged."));
    // The wait: typed minutes.
    press(&mut rt, "workflow-step-3");
    assert_eq!(words(&rt, "inspector-title").as_deref(), Some("Step 4 · Wait"));
    press(&mut rt, "step-wait-minutes");
    key(&mut rt, Key::Backspace, false);
    super::type_text(&mut rt, "5");
    assert!(shows(&rt, "Wait 35 minutes"), "the card says how long");
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    let decide = step(&rt, 1).kind;
    assert!(
        matches!(&decide, StepKind::Decide { agent: AgentId(1), question, on_no: Some(StepId(1)) } if question == "Is the build green?"),
        "{decide:?}"
    );
    assert_eq!(step(&rt, 3).kind, StepKind::Wait { wait: WaitFor::Minutes { minutes: 35 } });
    assert_eq!(step(&rt, 4).kind, StepKind::Post { text: "Tagged.".into() });
}

#[test]
fn a_decisions_no_goes_where_it_is_dragged_or_picked() {
    let mut rt = canvas(scenes::workflow_kinds);
    assert_on_screen(&rt, &["workflow-step-1-next-label", "workflow-step-1-branch-label"]);
    assert!(shows(&rt, "Yes") && shows(&rt, "If no"), "its line says Yes, its branch If no");
    assert_eq!(rt.state.workflow_editor.branch_of(1), Some(0), "no goes back to Rusa");
    for step in [3, 4] {
        assert!(rt.find(&format!("workflow-step-{step}-branch")).is_none(), "a wait or a post has no branch");
    }
    // By the picker: to the post.
    press(&mut rt, "workflow-step-1");
    press(&mut rt, "step-branch-4");
    assert_eq!(rt.state.workflow_editor.branch_of(1), Some(4));
    // By a drag from its right edge: to the approval.
    let (from, to) = (at(&rt, "workflow-step-1-branch"), at(&rt, "workflow-step-2"));
    drag(&mut rt, from, to);
    assert_eq!(rt.state.workflow_editor.branch_of(1), Some(2));
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    let approval = step(&rt, 2).id;
    assert!(matches!(step(&rt, 1).kind, StepKind::Decide { on_no: Some(id), .. } if id == approval));
    // Back to stopping the run.
    press(&mut rt, "workflow-step-1");
    press(&mut rt, "step-branch-none");
    press(&mut rt, "workflow-save");
    assert!(matches!(step(&rt, 1).kind, StepKind::Decide { on_no: None, .. }));
}

#[test]
fn a_wait_switches_between_for_and_until_and_says_what_to_fix() {
    let mut rt = canvas(scenes::workflow_kinds);
    press(&mut rt, "workflow-step-3");
    assert!(visible(&rt, "step-wait-minutes") && rt.find("step-wait-time").is_none(), "For, in minutes");
    for typed in ["0", "a week"] {
        set(&mut rt, |app| app.workflow_editor.steps[3].minutes.replace_text(typed));
        press(&mut rt, "workflow-save");
        assert_eq!(
            words(&rt, "workflow-error").as_deref(),
            Some("Step 4 can wait from 1 minute to 7 days."),
            "{typed:?} isn't a wait"
        );
    }
    press(&mut rt, "step-wait-1");
    assert!(visible(&rt, "step-wait-time") && rt.find("step-wait-minutes").is_none(), "Until, a time");
    set(&mut rt, |app| app.workflow_editor.steps[3].time.replace_text("25:00"));
    press(&mut rt, "workflow-save");
    assert_eq!(words(&rt, "workflow-error").as_deref(), Some("Step 4 needs a time between 00:00 and 23:59."));
    set(&mut rt, |app| app.workflow_editor.steps[3].time.replace_text("07:30"));
    assert!(shows(&rt, "Wait until 07:30"), "the card says until when");
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    assert_eq!(step(&rt, 3).kind, StepKind::Wait { wait: WaitFor::Until { hour: 7, minute: 30 } });
    // Back to For: the minutes typed before are still there.
    press(&mut rt, "step-wait-0");
    assert_eq!(rt.state.workflow_editor.steps[3].minutes.text, "a week");
}

#[test]
fn a_waiting_wait_says_until_when_on_its_card_in_the_corner_and_in_the_panel() {
    let mut rt = canvas(scenes::workflow_waiting_wait);
    let Some((_, 3, RunStatus::Running)) = live_run(&rt) else { panic!("the run is at the wait") };
    let Some(workflow) = rt.state.workflow_editor.workflow else { panic!("open") };
    let Some(at) = rt.state.core.active_run(workflow).and_then(|r| r.resume_at) else { panic!("it waits") };
    // Today it says just the time; another day, the weekday too.
    let time = crate::ui::time::until(at, rtveli_core::model::Timestamp::now());
    let waiting = format!("Waiting until {time}");
    assert_eq!(words(&rt, "workflow-step-3").as_deref(), Some(format!("Step 4, waiting until {time}").as_str()));
    assert!(shows(&rt, &waiting), "its chip says until when");
    assert!(words(&rt, "workflow-status").is_some_and(|w| w.contains(&format!("waiting until {time}"))));
    // The run's steps: the decision answered yes, the wait still waiting.
    let Some(run) = rt.state.core.active_run(workflow).map(|r| r.id) else { panic!("running") };
    let row = |rt: &Runtime<App>, n: usize| words(rt, &format!("workflow-path-{}-{n}", run.0)).unwrap_or_default();
    assert!(row(&rt, 1).starts_with("Step 2, Dato: Answered yes"), "{}", row(&rt, 1));
    assert!(row(&rt, 3).starts_with(&format!("Step 4, Wait: {waiting}")), "{}", row(&rt, 3));
    // Out of view, the corner says the same, by a clock.
    set(&mut rt, |app| app.workflow_editor.centre_on(crate::app::Node::Start));
    set(&mut rt, |app| {
        let camera = &mut app.workflow_editor.camera;
        camera.offset[1] += 2000.0;
    });
    set(&mut rt, |app| app.zoom_canvas(true));
    assert_on_screen(&rt, &["workflow-run-where"]);
    assert!(shows(&rt, &waiting), "the pill says until when");
}

#[test]
fn a_decision_at_work_shows_working_and_a_no_goes_by_its_branch() {
    let mut rt = canvas(|app| {
        let workflow = scenes::kinds::nightly_running(app);
        harvest_turn(app, "Rusa", "Fixed it.");
        app.edit_workflow(workflow);
    });
    let Some(workflow) = rt.state.workflow_editor.workflow else { panic!("open") };
    assert_eq!(words(&rt, "workflow-step-1").as_deref(), Some("Step 2, working"));
    assert_on_screen(&rt, &["workflow-step-1-run"]);
    // Dato says no: back to Rusa, by the branch.
    set(&mut rt, |app| harvest_turn(app, "Dato", "No. Two booking tests still fail."));
    assert!(matches!(live_run(&rt), Some((_, 0, RunStatus::Running))), "back at Rusa's step");
    let Some(run) = rt.state.core.active_run(workflow).cloned() else { panic!("running") };
    let row = words(&rt, &format!("workflow-path-{}-1", run.id.0)).unwrap_or_default();
    assert!(row.starts_with("Step 2, Dato: Answered no"), "{row}");
    let path = crate::ui::workflow_path::Path::of(&rt.state);
    assert!(path.took(1, 0, true), "the no went by the branch");
}

/// The words shown inside the element keyed `key`.
fn words_in(rt: &Runtime<App>, key: &str) -> Vec<String> {
    let elements = rt.elements();
    let Some(path) = elements.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.path.clone())
    else {
        panic!("no `{key}` on screen")
    };
    elements.into_iter().filter(|e| !e.exiting && e.path.starts_with(&path)).filter_map(|e| e.text).collect()
}

#[test]
fn a_waiting_run_says_until_when_in_the_sidebar_and_past_runs() {
    let rt = canvas(scenes::workflow_waiting_wait);
    let Some(workflow) = rt.state.workflow_editor.workflow else { panic!("open") };
    let Some(run) = rt.state.core.active_run(workflow).cloned() else { panic!("it waits") };
    let Some(at) = run.resume_at else { panic!("at the wait") };
    let waiting = format!("Waiting until {}", crate::ui::time::until(at, rtveli_core::model::Timestamp::now()));
    let row = words_in(&rt, &format!("workflow-{}", workflow.0));
    assert!(row.contains(&waiting) && !row.iter().any(|w| w == "Running"), "the sidebar row: {row:?}");
    let past = words_in(&rt, &format!("workflow-run-{}", run.id.0));
    assert!(past.contains(&waiting) && !past.iter().any(|w| w == "Running"), "its past run: {past:?}");
}

#[test]
fn the_palette_folds_before_its_chips_run_out_of_room() {
    let (mut wide, mut narrow) = (false, false);
    // Canvases from 632 to 690 points wide, across where the chips stop fitting in English.
    for window in (1290..1350).step_by(4) {
        let mut app = App::new(rtveli_core::Core::in_memory(std::sync::Arc::new(|| {})).unwrap());
        scenes::workflow_kinds(&mut app);
        let mut rt = Runtime::new(app, crate::ui::view, (window as f32, 760.0), rune::Env::new(true, 2.0));
        rt.poll = Some(super::poll);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        let editor = &rt.state.workflow_editor;
        if rt.find("palette-add").is_some() {
            narrow = true;
            continue;
        }
        wide = true;
        let right = editor.palette[0] - crate::ui::style::M + editor.camera.size[0];
        for chip in editor.chips {
            assert_eq!(chip[1], editor.chips[0][1], "the chips share a line at {window}");
            assert!(chip[0] + chip[2] <= right - crate::ui::style::M, "{chip:?} fits in a canvas ending at {right}");
        }
    }
    assert!(wide && narrow, "both palettes were seen");
}
