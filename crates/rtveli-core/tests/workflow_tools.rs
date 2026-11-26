//! Workflow tools against the scripted fake agent: running from a step, workflows made from
//! templates, and a workflow exported and imported again.

// Test helpers may panic: a failed setup is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_agents::test_support::fake_agent;
use rtveli_core::model::{
    AgentId, AgentSpec, ChannelId, ChannelSpec, MessageBody, Next, Point, Provider, Run, RunStatus, Step, StepId,
    StepKind, StepOutcome, ThreadStatus, Trigger, WorkflowId, WorkflowSpec,
};
use rtveli_core::workflow_file::{self, Origin};
use rtveli_core::{Command, Core, CoreError, Outcome};

fn spec(name: &str, folder: &Path) -> AgentSpec {
    let provider = Provider::Custom { command: format!("\"{}\"", fake_agent().display()) };
    AgentSpec { name: name.into(), provider, folder: folder.join(name), fallback: None, ..AgentSpec::default() }
}

fn create(core: &mut Core, name: &str, folder: &Path) -> AgentId {
    match core.execute(Command::CreateAgent { spec: spec(name, folder) }) {
        Ok(Outcome::AgentCreated(id)) => id,
        other => panic!("create: {other:?}"),
    }
}

/// Ada and Beka in #harvest.
fn team(core: &mut Core, dir: &Path) -> (AgentId, AgentId, ChannelId) {
    let ada = create(core, "Ada", dir);
    let beka = create(core, "Beka", dir);
    let spec = ChannelSpec { name: "harvest".into(), topic: "".into(), members: vec![ada, beka], lead: None };
    match core.execute(Command::CreateChannel { spec }) {
        Ok(Outcome::ChannelCreated(id)) => (ada, beka, id),
        other => panic!("channel: {other:?}"),
    }
}

/// Steps with ids 1, 2, 3… in this order, each going on to the following one unless `next` says
/// otherwise.
fn flow(channel: ChannelId, steps: Vec<(StepKind, Next)>) -> WorkflowSpec {
    let steps = steps
        .into_iter()
        .enumerate()
        .map(|(i, (kind, next))| Step { id: StepId(i as u32 + 1), at: None, kind, next })
        .collect();
    WorkflowSpec { name: "Harvest".into(), channel, trigger: None, steps, enabled: true, start_at: None }
}

fn ask(agent: AgentId, text: &str) -> StepKind {
    StepKind::Ask { agent, text: text.into(), on_fail: None }
}

fn post(text: &str) -> StepKind {
    StepKind::Post { text: text.into() }
}

fn create_workflow(core: &mut Core, spec: WorkflowSpec) -> WorkflowId {
    match core.execute(Command::CreateWorkflow { spec }) {
        Ok(Outcome::WorkflowCreated(id)) => id,
        other => panic!("workflow: {other:?}"),
    }
}

fn run_from(core: &mut Core, workflow: WorkflowId, step: u32) -> Result<Outcome, CoreError> {
    core.execute(Command::RunWorkflow { workflow, from_step: Some(StepId(step)) })
}

fn settle(core: &mut Core) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        core.poll();
        if !core.any_busy() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out");
}

fn run_of(core: &Core, workflow: WorkflowId) -> Run {
    core.last_run(workflow).cloned().unwrap_or_else(|| panic!("no run"))
}

/// The path: each step, the thread that went through it, and how it went.
fn path(run: &Run) -> Vec<(u32, u32, StepOutcome)> {
    run.path.iter().map(|s| (s.step.0, s.thread, s.outcome.clone())).collect()
}

fn notices(core: &Core, channel: ChannelId) -> Vec<String> {
    core.messages(channel)
        .iter()
        .filter_map(|m| if let MessageBody::Notice { text } = &m.body { Some(text.clone()) } else { None })
        .collect()
}

fn asked(core: &Core, channel: ChannelId) -> Vec<String> {
    core.messages(channel)
        .iter()
        .filter_map(|m| if let MessageBody::WorkflowStep { text, .. } = &m.body { Some(text.clone()) } else { None })
        .collect()
}

// Running from a step

#[test]
fn a_run_from_step_three_runs_three_and_on_but_not_one_or_two() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, beka, harvest) = team(&mut core, dir.path());
    let report = create_workflow(
        &mut core,
        flow(
            harvest,
            vec![
                (ask(ada, "Pick the grapes."), Next::Following),
                (ask(beka, "Wash the crates."), Next::Following),
                (post("Pressing {{trigger.title}} now."), Next::Following),
                (ask(ada, "Press the grapes."), Next::Following),
            ],
        ),
    );

    let Ok(Outcome::RunStarted(run)) = run_from(&mut core, report, 3) else { panic!("run") };
    settle(&mut core);
    let done = run_of(&core, report);
    assert_eq!(done.id, run);
    assert_eq!((done.status, done.from_step, &done.event), (RunStatus::Done, Some(StepId(3)), &None));
    assert_eq!(path(&done), [(3, 0, StepOutcome::Done), (4, 0, StepOutcome::Done)]);
    assert_eq!(done.path[0].number, 3, "the run says where it started");
    assert_eq!(asked(&core, harvest), ["Press the grapes."], "steps 1 and 2 never ran");
    let notes = notices(&core, harvest);
    assert!(notes.contains(&"Workflow \u{201c}Harvest\u{201d} started by hand at step 3.".to_string()), "{notes:?}");
    assert!(notes.contains(&"Pressing  now.".to_string()), "trigger fields are empty: {notes:?}");
    assert_eq!(core.workflow_runs(report).unwrap()[0].from_step, Some(StepId(3)), "kept with the run");

    // Run now still starts at the first step.
    core.execute(Command::RunWorkflow { workflow: report, from_step: None }).unwrap();
    settle(&mut core);
    let again = run_of(&core, report);
    assert_eq!((again.from_step, again.path[0].step), (None, StepId(1)));
}

#[test]
fn a_run_from_a_step_on_one_line_runs_only_that_line_then_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, beka, harvest) = team(&mut core, dir.path());
    // Step 1 splits into lines at steps 2 and 3, which meet at step 4; step 5 posts "In."
    let workflow = create_workflow(
        &mut core,
        flow(
            harvest,
            vec![
                (StepKind::Split { also: vec![StepId(3)] }, Next::Following),
                (ask(ada, "Pick the grapes."), Next::Step(StepId(4))),
                (ask(beka, "Wash the crates."), Next::Following),
                (StepKind::Join {}, Next::Following),
                (post("In."), Next::Following),
            ],
        ),
    );

    run_from(&mut core, workflow, 3).unwrap();
    let run = run_of(&core, workflow);
    let threads: Vec<(u32, u32, ThreadStatus)> = run.threads.iter().map(|t| (t.id, t.step_id.0, t.status)).collect();
    assert_eq!(threads, [(2, 3, ThreadStatus::Running)], "the second line alone");
    settle(&mut core);
    let run = run_of(&core, workflow);
    assert_eq!(run.status, RunStatus::Done);
    assert_eq!(path(&run), [(3, 2, StepOutcome::Done), (4, 0, StepOutcome::Done), (5, 0, StepOutcome::Done)]);
    assert_eq!(asked(&core, harvest), ["Wash the crates."], "the first line never ran");
    assert!(notices(&core, harvest).contains(&"In.".to_string()));
}

#[test]
fn a_run_cant_start_at_a_missing_step_a_wait_for_all_or_while_one_is_going() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, beka, harvest) = team(&mut core, dir.path());
    let workflow = create_workflow(
        &mut core,
        flow(
            harvest,
            vec![
                (StepKind::Split { also: vec![StepId(3)] }, Next::Following),
                (ask(ada, "Pick the grapes."), Next::Step(StepId(4))),
                (ask(beka, "Wash the crates."), Next::Following),
                (StepKind::Join {}, Next::Following),
                (StepKind::Approve { text: "Press them?".into(), on_reject: None }, Next::Following),
            ],
        ),
    );
    let refused = |core: &mut Core, step| run_from(core, workflow, step).unwrap_err().to_string();
    assert_eq!(refused(&mut core, 9), "That step isn't in the workflow any more.");
    assert_eq!(
        refused(&mut core, 4),
        "A run can't start at a Wait for all. Start it at a step on one of the lines before it, or after it."
    );
    assert!(core.last_run(workflow).is_none(), "nothing started");

    run_from(&mut core, workflow, 5).unwrap();
    assert_eq!(run_of(&core, workflow).status, RunStatus::AwaitingApproval);
    assert_eq!(refused(&mut core, 2), "\u{201c}Harvest\u{201d} is already running. Wait for it to finish, or stop it.");
}

#[test]
fn changing_the_lines_of_a_run_started_on_one_stops_it_but_rewording_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (_, _, harvest) = team(&mut core, dir.path());
    let approve = |text: &str| StepKind::Approve { text: text.into(), on_reject: None };
    let workflow = create_workflow(
        &mut core,
        flow(
            harvest,
            vec![
                (StepKind::Split { also: vec![StepId(3)] }, Next::Following),
                (approve("Order the crates?"), Next::Step(StepId(4))),
                (approve("Call the pickers?"), Next::Following),
                (StepKind::Join {}, Next::Following),
                (post("In."), Next::Following),
            ],
        ),
    );
    run_from(&mut core, workflow, 3).unwrap();

    let mut edited = core.workflow(workflow).unwrap().spec.clone();
    edited.steps[2].kind = approve("Call all the pickers?");
    core.execute(Command::UpdateWorkflow { workflow, spec: edited.clone() }).unwrap();
    assert_eq!(core.active_run(workflow).map(|r| r.status), Some(RunStatus::AwaitingApproval), "same lines");

    // The lines swap places: the run's thread is the second line's, now the first.
    edited.steps[0].kind = StepKind::Split { also: vec![StepId(2)] };
    edited.steps[0].next = Next::Step(StepId(3));
    core.execute(Command::UpdateWorkflow { workflow, spec: edited }).unwrap();
    assert_eq!(run_of(&core, workflow).status, RunStatus::Cancelled);
    assert_eq!(
        notices(&core, harvest).last().map(String::as_str),
        Some("Workflow \u{201c}Harvest\u{201d} stopped: the steps it was running at once were changed.")
    );
}

// Templates and files

#[test]
fn every_template_saves_once_its_slots_are_filled_and_a_repository_set() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, beka, harvest) = team(&mut core, dir.path());
    for template in workflow_file::workflow_templates() {
        let slots = template.file.slots();
        let channel = core.channel(harvest).unwrap().clone();
        let suggested = workflow_file::suggest(&slots, workflow_file::members_of(&channel, core.agents()));
        assert!(suggested.iter().all(Option::is_none), "two agents, none named for a role: the person picks");
        let picks: BTreeMap<String, AgentId> = slots.into_iter().zip([ada, beka]).map(|(s, a)| (s.name, a)).collect();
        let mut spec = workflow_file::into_spec(&template.file, &picks, harvest, Origin::Template).unwrap();
        if matches!(spec.trigger, Some(Trigger::GitHub { .. })) {
            let refused = core.execute(Command::CreateWorkflow { spec: spec.clone() }).unwrap_err();
            assert_eq!(
                refused.to_string(),
                "Write the repository as owner/name, like st3k0/rtveli.",
                "{}",
                template.id
            );
        }
        if let Some(Trigger::GitHub { repo, .. }) = &mut spec.trigger {
            *repo = "st3k0/harvest".into();
        }
        let workflow = create_workflow(&mut core, spec);
        let saved = core.workflow(workflow).unwrap();
        assert!(saved.spec.enabled, "{} isn't paused", template.id);
        assert_eq!(saved.spec.steps.len(), template.file.steps.len());
    }
}

#[test]
fn a_workflow_exported_and_imported_keeps_its_steps_links_branches_and_places() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, beka, harvest) = team(&mut core, dir.path());
    let mut spec = flow(
        harvest,
        vec![
            (StepKind::Ask { agent: ada, text: "Write the notes.".into(), on_fail: Some(StepId(5)) }, Next::Following),
            (StepKind::Decide { agent: beka, question: "Good?".into(), on_no: Some(StepId(1)) }, Next::Following),
            (StepKind::Approve { text: "Publish?".into(), on_reject: Some(StepId(1)) }, Next::Following),
            (post("Published."), Next::End),
            (post("Ada couldn't write them."), Next::End),
        ],
    );
    for (i, step) in spec.steps.iter_mut().enumerate() {
        step.at = Some(Point { x: 0, y: 160 * i as i32 });
    }
    spec.start_at = Some(Point { x: 0, y: -160 });
    let original = create_workflow(&mut core, spec);
    let saved = core.workflow(original).unwrap().spec.clone();

    let channel = core.channel(harvest).unwrap().clone();
    let file = workflow_file::to_file(&saved, core.agents(), Some(channel.name())).unwrap();
    let text = file.to_json();
    let read = workflow_file::from_file(&text).unwrap();
    assert_eq!(workflow_file::hinted_channel(&read, core.channels()), Some(harvest));
    let slots = read.slots();
    let suggested = workflow_file::suggest(&slots, workflow_file::members_of(&channel, core.agents()));
    assert_eq!(suggested, [Some(ada), Some(beka)], "the same names, here too");
    let picks = slots.into_iter().zip(suggested).map(|(s, a)| (s.name, a.unwrap())).collect();
    let imported = workflow_file::into_spec(&read, &picks, harvest, Origin::Import).unwrap();
    let copy = create_workflow(&mut core, imported);

    let copied = core.workflow(copy).unwrap().spec.clone();
    assert!(!copied.enabled, "an import starts paused");
    assert_eq!(copied.steps, saved.steps);
    assert_eq!(copied.start_at, saved.start_at);
}
