//! A new workflow's start chooser and templates, matching their agents to a channel's, exporting
//! a workflow to a file and importing one, and starting a run from one of its steps.

use rtveli_core::model::{AgentId, AgentSpec, ChannelId, ChannelSpec, StepKind, Trigger};
use rtveli_core::workflow_file::from_file;
use rtveli_core::{Command, Outcome};
use rune::{FileDialogKind, Runtime};

use super::{assert_on_screen, canvas, connect, fake, press, right_click, runtime, set, visible, words};
use crate::app::{App, Node, Pane};
use crate::scenes;

fn agent(rt: &Runtime<App>, name: &str) -> AgentId {
    rt.state.core.agents().iter().find(|a| a.name() == name).map(|a| a.id).unwrap_or_else(|| panic!("no {name}"))
}

/// Who does each step of the workflow being edited, by step.
fn agents(rt: &Runtime<App>) -> Vec<Option<AgentId>> {
    rt.state.workflow_editor.steps.iter().map(|s| s.agent).collect()
}

fn channel(rt: &mut Runtime<App>, name: &str, members: Vec<AgentId>) -> ChannelId {
    let spec = ChannelSpec { name: name.into(), topic: String::new(), members, lead: None };
    let mut made = None;
    set(rt, |app| {
        if let Ok(Outcome::ChannelCreated(id)) = app.core.execute(Command::CreateChannel { spec }) {
            made = Some(id);
        }
    });
    made.unwrap_or_else(|| panic!("channel {name}"))
}

/// Answer the file dialog that's open with `path`, and let its answer run.
fn answer(rt: &mut Runtime<App>, path: &std::path::Path) {
    rt.resolve_file_dialog(Some(path.to_path_buf())).unwrap_or_else(|e| panic!("{e:?}"));
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
}

/// Release from the chooser: its two roles aren't anyone's name in #harvest, so saving asks for
/// them; with Rusa and Dato picked, it's created with them, and not paused.
#[test]
fn a_template_is_created_with_the_agents_picked_for_it() {
    let mut rt = canvas(scenes::workflow_starter);
    assert_on_screen(
        &rt,
        &[
            "workflow-starter",
            "workflow-template-blank",
            "workflow-template-weekly-notes",
            "workflow-template-answer-issues",
            "workflow-template-review-prs",
            "workflow-template-release",
            "workflow-import",
        ],
    );
    assert!(rt.find("workflow-slot").is_none(), "the chooser stands in for the empty slot");
    press(&mut rt, "workflow-template-release");
    assert!(rt.find("workflow-starter").is_none());
    assert_eq!(rt.state.workflow_editor.name.text, "Release");
    assert_eq!(rt.state.workflow_editor.steps.len(), 4);
    assert_on_screen(&rt, &["workflow-match-1", "workflow-match-2", "workflow-match-1-note", "workflow-match-2-note"]);
    assert_eq!(words(&rt, "workflow-match-1-note").as_deref(), Some("Choose an agent for this."));
    press(&mut rt, "workflow-save");
    assert_eq!(words(&rt, "workflow-error").as_deref(), Some("Choose an agent for \u{201c}Developer\u{201d}."));

    let (rusa, dato) = (agent(&rt, "Rusa"), agent(&rt, "Dato"));
    press(&mut rt, &format!("workflow-match-1-{}", rusa.0));
    press(&mut rt, &format!("workflow-match-2-{}", dato.0));
    assert!(rt.find("workflow-match-1-note").is_none() && rt.find("workflow-match-2-note").is_none());
    assert_eq!(agents(&rt), [Some(rusa), Some(dato), None, Some(rusa)], "one pick fills every step naming it");
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    let id = rt.state.workflow_editor.workflow.expect("created");
    let saved = rt.state.core.workflow(id).expect("saved").spec.clone();
    assert_eq!(saved.name, "Release");
    assert!(saved.enabled, "a template isn't paused");
    let done_by: Vec<_> = saved.steps.iter().map(|s| s.agent()).collect();
    assert_eq!(done_by, [Some(rusa), Some(dato), None, Some(rusa)]);
    assert!(matches!(saved.steps[2].kind, StepKind::Approve { .. }));
    assert!(rt.find("workflow-match").is_none(), "once it's created, agents are per step");
}

/// Choosing a template is one undo step: Undo brings the chooser back. Blank shows the empty slot.
#[test]
fn undo_after_a_template_brings_the_chooser_back() {
    let mut rt = canvas(scenes::workflow_starter);
    press(&mut rt, "workflow-template-weekly-notes");
    assert_eq!(rt.state.workflow_editor.steps.len(), 3);
    assert!(matches!(rt.state.workflow_editor.trigger(), Some(Trigger::Schedule(_))));
    press(&mut rt, "workflow-undo");
    assert!(rt.state.workflow_editor.steps.is_empty());
    assert_on_screen(&rt, &["workflow-starter"]);
    press(&mut rt, "workflow-template-blank");
    assert!(rt.find("workflow-starter").is_none());
    assert_on_screen(&rt, &["workflow-slot"]);
}

/// A new channel matches the slots again: a pick made by hand stays while that channel has the
/// agent, a slot named like an agent gets it, and a channel of one gives that one to all.
#[test]
fn a_new_channel_matches_again_and_keeps_picks_made_by_hand() {
    let dir = tempfile::tempdir().unwrap();
    let mut rt = canvas(scenes::workflow_starter);
    let (rusa, dato) = (agent(&rt, "Rusa"), agent(&rt, "Dato"));
    let spec =
        AgentSpec { name: "Reviewer".into(), provider: fake(), folder: dir.path().join("r"), ..AgentSpec::default() };
    let mut reviewer = None;
    set(&mut rt, |app| {
        if let Ok(Outcome::AgentCreated(id)) = app.core.execute(Command::CreateAgent { spec }) {
            reviewer = Some(id);
        }
    });
    let reviewer = reviewer.expect("Reviewer");
    let cellar = channel(&mut rt, "cellar", vec![dato, rusa, reviewer]);
    let solo = channel(&mut rt, "solo", vec![rusa]);
    let harvest = rt.state.workflow_editor.channel.expect("#harvest");

    press(&mut rt, "workflow-template-release");
    press(&mut rt, &format!("workflow-match-1-{}", dato.0));
    press(&mut rt, &format!("workflow-channel-{}", cellar.0));
    assert_eq!(agents(&rt), [Some(dato), Some(reviewer), None, Some(dato)], "Dato kept; Reviewer by name");
    press(&mut rt, &format!("workflow-channel-{}", solo.0));
    assert_eq!(agents(&rt), [Some(rusa), Some(rusa), None, Some(rusa)], "the only agent there");
    press(&mut rt, &format!("workflow-channel-{}", harvest.0));
    assert_eq!(agents(&rt), [None; 4], "nobody's called Developer or Reviewer in #harvest");
}

/// A channel without agents says so in place of the rows, and offers to add one.
#[test]
fn a_channel_without_agents_offers_to_add_one() {
    let mut rt = canvas(scenes::workflow_starter);
    let empty = channel(&mut rt, "empty", Vec::new());
    press(&mut rt, &format!("workflow-channel-{}", empty.0));
    press(&mut rt, "workflow-template-weekly-notes");
    assert_on_screen(&rt, &["workflow-match-add"]);
    assert!(rt.find("workflow-match-1").is_none());
    press(&mut rt, "workflow-match-add");
    press(&mut rt, "workflow-match-add");
    assert_eq!(rt.state.pane, Pane::AgentEditor, "asked once about the unsaved workflow, then went");
}

/// Export… writes the saved workflow to a file Import reads back; with unsaved changes it still
/// writes the saved one, and says so.
#[test]
fn export_writes_a_file_import_reads_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut rt = canvas(scenes::workflow);
    press(&mut rt, "workflow-export");
    let asked = rt.file_dialog().map(|(kind, options)| (kind, options.file_name.clone()));
    assert_eq!(asked, Some((FileDialogKind::Save, Some("harvest-notes.rtveli-workflow.json".to_string()))));
    let path = dir.path().join("harvest-notes.rtveli-workflow.json");
    answer(&mut rt, &path);
    assert_eq!(words(&rt, "workflow-notice").as_deref(), Some("Saved to harvest-notes.rtveli-workflow.json."));
    let file = from_file(&std::fs::read_to_string(&path).unwrap()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(file.name, "Harvest notes");
    assert_eq!(file.channel.as_deref(), Some("harvest"));
    assert_eq!(file.steps.len(), 3);
    assert_eq!(file.slots().iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Rusa"]);

    // Changed and not saved, then exported from its menu in the list: the saved version.
    press(&mut rt, "workflow-paused");
    let id = rt.state.workflow_editor.workflow.expect("saved");
    right_click(&mut rt, &format!("workflow-{}", id.0));
    press(&mut rt, "workflow-menu-export");
    assert_eq!(rt.file_dialog().map(|(kind, _)| kind), Some(FileDialogKind::Save));
    let again = dir.path().join("again.json");
    answer(&mut rt, &again);
    assert_eq!(
        words(&rt, "workflow-notice").as_deref(),
        Some("Exported the saved version. Save to include your changes.")
    );
    assert!(rt.state.workflow_editor.paused, "the change is still in the editor");
    assert_eq!(from_file(&std::fs::read_to_string(&again).unwrap()), Ok(file));
}

/// Import a file… says what's wrong with a file that isn't one, or is from a newer Rtveli, and
/// keeps the chooser; a good one fills the editor, paused, its agents matched by name.
#[test]
fn importing_a_file_fills_the_editor_paused_or_says_whats_wrong() {
    let dir = tempfile::tempdir().unwrap();
    let garbage = dir.path().join("notes.txt");
    std::fs::write(&garbage, "Buy grapes.").unwrap();
    let newer = dir.path().join("newer.rtveli-workflow.json");
    std::fs::write(&newer, r#"{"rtveli_workflow": 2, "name": "Later", "steps": []}"#).unwrap();
    let good = dir.path().join("tasting.rtveli-workflow.json");
    let text = serde_json::json!({
        "rtveli_workflow": 1,
        "name": "Tasting notes",
        "channel": "Harvest",
        "trigger": { "type": "schedule", "days": ["friday"], "hour": 17, "minute": 30 },
        "steps": [
            { "id": 1, "type": "ask", "agent": "rusa", "text": "Write the tasting notes." },
            { "id": 2, "type": "ask", "agent": "Ada", "text": "Check them." }
        ]
    });
    std::fs::write(&good, text.to_string()).unwrap();

    let mut rt = canvas(scenes::workflow_starter);
    for (path, error) in [
        (&garbage, "This isn't a Rtveli workflow file."),
        (&newer, "This workflow was saved by a newer Rtveli. Update Rtveli to import it."),
    ] {
        press(&mut rt, "workflow-import");
        let asked = rt.file_dialog().map(|(kind, options)| (kind, options.title.clone()));
        assert_eq!(asked, Some((FileDialogKind::Open, "Import a workflow".to_string())));
        answer(&mut rt, path);
        assert_eq!(words(&rt, "workflow-import-error").as_deref(), Some(error));
        assert_on_screen(&rt, &["workflow-starter"]);
    }
    set(&mut rt, |app| app.import_workflow_from(&dir.path().join("missing.json")));
    let missing = words(&rt, "workflow-import-error").unwrap_or_default();
    assert!(missing.starts_with("Couldn't read missing.json: "), "{missing}");

    press(&mut rt, "workflow-import");
    answer(&mut rt, &good);
    let editor = &rt.state.workflow_editor;
    assert!(rt.find("workflow-starter").is_none() && editor.import_error.is_none());
    assert_eq!(editor.name.text, "Tasting notes");
    assert!(editor.paused, "an imported workflow starts paused");
    assert!(matches!(editor.trigger(), Some(Trigger::Schedule(_))));
    let rusa = agent(&rt, "Rusa");
    assert_eq!(agents(&rt), [Some(rusa), None], "rusa is Rusa, ignoring case; nobody's Ada");
    assert_eq!(
        words(&rt, "workflow-match-2-note").as_deref(),
        Some("No agent named \u{201c}Ada\u{201d} in #harvest. Choose one.")
    );
    let help = "Imported workflows start paused. Check the steps, then untick this to let it start by itself.";
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(help)), "Paused says why");
}

/// Run from this step on step 3 starts the run there, and the run says so.
#[test]
fn run_from_a_step_starts_there_and_the_run_says_so() {
    let mut rt = canvas(scenes::workflow);
    let id = rt.state.workflow_editor.workflow.expect("saved");
    set(&mut rt, |app| app.select_card(Node::Step(2)));
    press(&mut rt, "step-run-from");
    assert_eq!(rt.state.pane, Pane::Chat, "the run's channel opens");
    let run = rt.state.core.active_run(id).expect("a run").clone();
    let third = rt.state.core.workflow(id).expect("saved").spec.steps[2].id;
    assert_eq!((run.from_step, run.step), (Some(third), 2));

    set(&mut rt, |app| app.edit_workflow(id));
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    assert_on_screen(&rt, &[&format!("workflow-path-{}-start", run.id.0)]);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Started at step 3 by hand")));
    // In Past runs, the run going on now is listed by when and how it started.
    let listed = rt.elements().into_iter().filter_map(|e| e.text).find(|t| t.ends_with("by hand, from step 3"));
    assert!(listed.is_some(), "Past runs say where it started");
}

/// While a run is going, Run from this step stays in the panel but can't be pressed, says why,
/// and isn't in the card's menu, which still duplicates and removes.
#[test]
fn run_from_a_step_waits_while_a_run_is_going() {
    let mut rt = canvas(scenes::workflow_running);
    let id = rt.state.workflow_editor.workflow.expect("saved");
    let before = rt.state.core.active_run(id).map(|r| r.id);
    set(&mut rt, |app| app.select_card(Node::Step(1)));
    assert_on_screen(&rt, &["step-run-from", "step-run-from-why"]);
    assert_eq!(
        words(&rt, "step-run-from-why").as_deref(),
        Some("It's already running. Wait for it to finish, or stop it.")
    );
    press(&mut rt, "step-run-from");
    assert_eq!(rt.state.pane, Pane::WorkflowEditor, "nothing ran");
    assert_eq!(rt.state.core.active_run(id).map(|r| r.id), before);

    right_click(&mut rt, "workflow-step-2");
    assert_eq!(rt.state.workflow_editor.selected_step(), Some(2), "a right-click selects the card");
    assert!(!visible(&rt, "workflow-step-menu-run"));
    assert_on_screen(&rt, &["workflow-step-menu-duplicate", "workflow-step-menu-remove"]);
    let steps = rt.state.workflow_editor.steps.len();
    press(&mut rt, "workflow-step-menu-duplicate");
    assert_eq!(rt.state.workflow_editor.steps.len(), steps + 1);
}

/// A step given its own agent in the step panel leaves its role: the Agents group and a new
/// channel no longer touch it.
#[test]
fn picking_a_steps_own_agent_unties_it_from_its_role() {
    let dir = tempfile::tempdir().unwrap();
    let mut rt = canvas(scenes::workflow_starter);
    let (rusa, dato) = (agent(&rt, "Rusa"), agent(&rt, "Dato"));
    let spec =
        AgentSpec { name: "Reviewer".into(), provider: fake(), folder: dir.path().join("r"), ..AgentSpec::default() };
    set(&mut rt, |app| {
        app.core.execute(Command::CreateAgent { spec }).unwrap_or_else(|e| panic!("{e}"));
    });
    let reviewer = agent(&rt, "Reviewer");
    let cellar = channel(&mut rt, "cellar", vec![rusa, dato, reviewer]);
    press(&mut rt, "workflow-template-release");
    set(&mut rt, |app| app.select_card(Node::Step(1)));
    press(&mut rt, &format!("step-agent-{}", dato.0));
    assert_eq!(rt.state.workflow_editor.steps[1].slot, None);
    set(&mut rt, |app| app.deselect_canvas());
    assert!(rt.find("workflow-match-2").is_none(), "Reviewer names no step now");
    press(&mut rt, &format!("workflow-channel-{}", cellar.0));
    assert_eq!(agents(&rt)[1], Some(dato), "not matched to the agent called Reviewer");
}

/// Undo back to the chooser leaves nothing of the file it took back.
#[test]
fn undo_to_the_chooser_forgets_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("odd.json");
    let text = serde_json::json!({
        "rtveli_workflow": 1, "name": "Odd", "trigger": { "type": "carrier_pigeon" },
        "steps": [{ "id": 1, "type": "ask", "agent": "Ada", "text": "Coo." }]
    });
    std::fs::write(&path, text.to_string()).unwrap();
    let mut rt = canvas(scenes::workflow_starter);
    set(&mut rt, |app| app.import_workflow_from(&path));
    assert_eq!(
        words(&rt, "workflow-notice").as_deref(),
        Some("This file starts in a way this Rtveli doesn't know, so it starts by hand.")
    );
    press(&mut rt, "workflow-undo");
    assert_on_screen(&rt, &["workflow-starter"]);
    let editor = &rt.state.workflow_editor;
    assert!(editor.notice.is_none() && editor.origin.is_none() && editor.hand_picks.is_empty());
    assert!(rt.find("workflow-notice").is_none());
}

/// Exporting and the step menu are for owners: a member sees neither.
#[test]
fn members_get_no_export_and_no_step_menu() {
    let server = rtveli_server::test_support::demo_server();
    let mut rt = runtime(App::new(connect(&server, &server.member)));
    let id = rt.state.core.workflows().first().map(|w| w.id).expect("the demo has a workflow");
    set(&mut rt, |app| app.edit_workflow(id));
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.find("workflow-export").is_none());
    right_click(&mut rt, "workflow-step-0");
    assert!(rt.state.menu.is_none(), "no menu on a step");
    right_click(&mut rt, &format!("workflow-{}", id.0));
    assert!(rt.state.menu.is_some());
    assert!(!visible(&rt, "workflow-menu-export"));
}

/// A Run at once or a Wait for all isn't duplicated without its partner: not from its card's
/// menu, the step panel or ⌘D. Selected together, the pair is.
#[test]
fn a_run_at_once_isnt_duplicated_alone() {
    use crate::app::StepType;
    let mut rt = canvas(scenes::workflow_split);
    let at = |rt: &Runtime<App>, kind| rt.state.workflow_editor.steps.iter().position(|s| s.kind == kind).unwrap();
    let (split, join) = (at(&rt, StepType::Split), at(&rt, StepType::Join));
    let steps = rt.state.workflow_editor.steps.len();
    for one in [split, join] {
        let key = format!("workflow-step-{}", rt.state.workflow_editor.steps[one].serial);
        right_click(&mut rt, &key);
        assert_on_screen(&rt, &["workflow-step-menu-remove"]);
        assert!(!visible(&rt, "workflow-step-menu-duplicate"));
        set(&mut rt, |app| app.close_menu());
        assert_eq!(rt.state.workflow_editor.selected_step(), Some(one));
        assert!(!visible(&rt, "step-duplicate"), "nor in the step panel");
        let mut copied = true;
        set(&mut rt, |app| copied = app.duplicate_steps());
        assert!(!copied && rt.state.workflow_editor.steps.len() == steps, "⌘D does nothing");
    }
    set(&mut rt, |app| {
        app.deselect_canvas();
        app.workflow_editor.group = vec![Node::Step(split), Node::Step(join)];
        assert!(app.duplicate_steps());
    });
    assert_eq!(rt.state.workflow_editor.steps.len(), steps + 2, "the pair is copied together");
}
