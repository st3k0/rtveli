//! Scenes with every kind of workflow step: asking, deciding, approving, waiting, posting, and
//! running steps at once.

use rtveli_core::model::{Next, Step, StepId, StepKind, WaitFor, WorkflowId, WorkflowSpec};
use rtveli_core::{Command, Outcome, SessionEvent};

use super::{agent_named, event, harvest_with_notes, turn};
use crate::app::App;

/// Nightly check in #harvest: Rusa fixes what fails, Dato decides whether every test passed (no
/// goes back to Rusa), you approve the tag, it waits half an hour and posts a note.
pub fn workflow_kinds(app: &mut App) {
    let workflow = nightly(app);
    app.edit_workflow(workflow);
}

/// Nightly check in a narrow window, with the "Add a step" menu open under its chip.
pub fn workflow_kinds_narrow(app: &mut App) {
    workflow_kinds(app);
    app.toggle_add_menu();
}

/// Nightly check just started: Rusa is at work on its first step.
pub(crate) fn nightly_running(app: &mut App) -> WorkflowId {
    let workflow = nightly(app);
    let Some(harvest) = app.core.workflow(workflow).map(|w| w.spec.channel) else { panic!("preview workflow") };
    let (Some(rusa), Some(dato)) = (agent_named(app, "Rusa"), agent_named(app, "Dato")) else { panic!("preview team") };
    for agent in [rusa, dato] {
        event(app, agent, harvest, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    }
    if let Err(e) = app.core.execute(Command::RunWorkflow { workflow, from_step: None }) {
        panic!("preview run: {e}");
    }
    workflow
}

/// Nightly check running: Rusa fixed, Dato answered yes, you approved, and the run waits its
/// half hour before posting.
pub fn workflow_waiting_wait(app: &mut App) {
    let workflow = nightly_running(app);
    let Some(harvest) = app.core.workflow(workflow).map(|w| w.spec.channel) else { return };
    let (Some(rusa), Some(dato)) = (agent_named(app, "Rusa"), agent_named(app, "Dato")) else { return };
    turn(app, rusa, harvest, "Fixed the flaky booking test; the suite is green.");
    turn(app, dato, harvest, "Yes. All 214 tests pass.");
    let Some(run) = app.core.active_run(workflow).map(|r| r.id) else { panic!("preview run waits for approval") };
    if let Err(e) = app.core.execute(Command::AnswerApproval { run, step: None, approve: true, note: None }) {
        panic!("preview answer: {e}");
    }
    app.poll();
    app.edit_workflow(workflow);
}

/// The Nightly check workflow, with one step of each kind.
fn nightly(app: &mut App) -> WorkflowId {
    let (harvest, rusa) = harvest_with_notes(app);
    let Some(dato) = agent_named(app, "Dato") else { panic!("preview team has Dato") };
    let question = "Did every test pass? Run `cargo test` to check.".to_string();
    let steps = vec![
        Step { id: StepId(1), ..Step::ask(rusa, "Run the test suite and fix anything that fails.") },
        Step {
            id: StepId(2),
            kind: StepKind::Decide { agent: dato, question, on_no: Some(StepId(1)) },
            ..Step::approve("")
        },
        Step { id: StepId(3), ..Step::approve("Tag v3.1.0 for tonight's release?") },
        Step { id: StepId(4), kind: StepKind::Wait { wait: WaitFor::Minutes { minutes: 30 } }, ..Step::approve("") },
        Step {
            id: StepId(5),
            kind: StepKind::Post { text: "v3.1.0 is tagged. The release notes are in `notes.md`.".into() },
            ..Step::approve("")
        },
    ];
    let spec = WorkflowSpec {
        name: "Nightly check".into(),
        channel: harvest,
        trigger: None,
        steps,
        enabled: true,
        start_at: None,
    };
    let Ok(Outcome::WorkflowCreated(id)) = app.core.execute(Command::CreateWorkflow { spec }) else {
        panic!("preview workflow")
    };
    id
}

/// Release day in #harvest, two lines at once: Dato reviews the changes and you approve them,
/// while Rusa writes the notes; once both are done it posts that v3.1.0 is out.
pub fn workflow_split(app: &mut App) {
    let workflow = release_day(app);
    app.edit_workflow(workflow);
}

/// Release day running on both lines: Dato reviewed and the approval waits for you on the first,
/// while Rusa is still writing the notes on the second.
pub fn workflow_split_live(app: &mut App) {
    let workflow = release_day(app);
    let Some(harvest) = app.core.workflow(workflow).map(|w| w.spec.channel) else { panic!("preview workflow") };
    let (Some(rusa), Some(dato)) = (agent_named(app, "Rusa"), agent_named(app, "Dato")) else { panic!("preview team") };
    for agent in [rusa, dato] {
        event(app, agent, harvest, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    }
    if let Err(e) = app.core.execute(Command::RunWorkflow { workflow, from_step: None }) {
        panic!("preview run: {e}");
    }
    turn(app, dato, harvest, "The changes look right. Two small fixes are in.");
    app.poll();
    app.edit_workflow(workflow);
}

/// The Release day workflow: a Run at once whose first line asks Dato to review and you to
/// approve, and whose second asks Rusa for the notes; they meet, then a message is posted.
fn release_day(app: &mut App) -> WorkflowId {
    let (harvest, rusa) = harvest_with_notes(app);
    let Some(dato) = agent_named(app, "Dato") else { panic!("preview team has Dato") };
    let step = |id, kind| Step { id: StepId(id), kind, ..Step::approve("") };
    let steps = vec![
        step(1, StepKind::Split { also: vec![StepId(4)] }),
        Step { id: StepId(2), ..Step::ask(dato, "Review today's changes.") },
        Step { id: StepId(3), next: Next::Step(StepId(5)), ..Step::approve("Ship v3.1.0 to production?") },
        Step { id: StepId(4), ..Step::ask(rusa, "Write this week's release notes in notes.md.") },
        step(5, StepKind::Join {}),
        step(6, StepKind::Post { text: "v3.1.0 is out. The notes are in `notes.md`.".into() }),
    ];
    let spec = WorkflowSpec {
        name: "Release day".into(),
        channel: harvest,
        trigger: None,
        steps,
        enabled: true,
        start_at: None,
    };
    match app.core.execute(Command::CreateWorkflow { spec }) {
        Ok(Outcome::WorkflowCreated(id)) => id,
        other => panic!("preview workflow: {other:?}"),
    }
}

/// `name` says `reply` in #harvest and ends its turn, as a test's agent does.
#[cfg(test)]
pub(crate) fn harvest_turn(app: &mut App, name: &str, reply: &str) {
    let harvest = app.core.channels().iter().find(|c| c.name() == "harvest").map(|c| c.id);
    let (Some(harvest), Some(agent)) = (harvest, agent_named(app, name)) else { panic!("preview team has {name}") };
    turn(app, agent, harvest, reply);
    app.poll();
}
