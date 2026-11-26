//! Scenes with workflows that start by themselves: Start's panel for a schedule, and a workflow
//! started by new issues on GitHub, which a made-up GitHub answers (no `gh` runs).

use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_core::model::{GitHubEvent, Step, Timestamp, Trigger, WatchProblem, WorkflowId, WorkflowSpec};
use rtveli_core::{Command, GitHubItem, Outcome};

use super::{core, harvest_with_notes, workflow};
use crate::app::{App, Node};

/// The harvest notes with Start selected: its panel, with the schedule's days and time.
pub fn workflow_start(app: &mut App) {
    workflow(app);
    app.select_card(Node::Start);
}

/// Triage, started by a new issue labelled bug: #42 started a run, #43 had no label. Start is
/// selected, its panel watching GitHub with both in its last seen.
pub fn workflow_github(app: &mut App) {
    let workflow = triage(app, None);
    app.edit_workflow(workflow);
    app.select_card(Node::Start);
}

/// Triage with its run from #42 going: its steps start with what started it.
pub fn workflow_github_run(app: &mut App) {
    let workflow = triage(app, None);
    app.edit_workflow(workflow);
}

/// Triage when GitHub's CLI isn't signed in: Start says so, and its panel offers Check again.
pub fn workflow_github_problem(app: &mut App) {
    let workflow = triage(app, Some(WatchProblem::SignedOut));
    app.edit_workflow(workflow);
    app.select_card(Node::Start);
}

/// Triage started by hand at its approval, step 2: the run says where it started, and that the
/// approval's `{{trigger.number}}` is empty.
pub fn workflow_run_from(app: &mut App) {
    let workflow = triage(app, Some(WatchProblem::SignedOut));
    let from_step = app.core.workflow(workflow).and_then(|w| w.spec.steps.get(1)).map(|s| s.id);
    if let Err(e) = app.core.execute(Command::RunWorkflow { workflow, from_step }) {
        panic!("preview run: {e}");
    }
    app.poll();
    app.edit_workflow(workflow);
}

/// Triage's first step selected, with its Insert field menu open.
pub fn workflow_fields(app: &mut App) {
    let workflow = triage(app, Some(WatchProblem::SignedOut));
    app.edit_workflow(workflow);
    app.select_card(Node::Step(0));
    app.toggle_fields_menu(0);
}

/// Triage in #harvest, started by new issues labelled bug in st3k0/rtveli, after its first check
/// of a GitHub that answers with #42 (labelled bug) and #43 (no label, closed again), both opened
/// just now, or with `problem`.
fn triage(app: &mut App, problem: Option<WatchProblem>) -> WorkflowId {
    let (harvest, rusa) = harvest_with_notes(app);
    core(app).set_github_lister(Arc::new(move |_| match &problem {
        Some(problem) => Err(problem.clone()),
        None => Ok(vec![
            issue(42, "Fix the booking time", &["bug"], true),
            issue(43, "A typo on the tasting menu", &[], false),
        ]),
    }));
    let spec = WorkflowSpec {
        name: "Triage".into(),
        channel: harvest,
        trigger: Some(Trigger::GitHub {
            repo: "st3k0/rtveli".into(),
            event: GitHubEvent::IssueOpened,
            label: Some("bug".into()),
        }),
        steps: vec![
            Step::ask(rusa, "Find what causes {{trigger.title}} ({{trigger.url}}) and say how to fix it."),
            Step::approve("Open a pull request for #{{trigger.number}}?"),
        ],
        enabled: true,
        start_at: None,
    };
    let Ok(Outcome::WorkflowCreated(workflow)) = app.core.execute(Command::CreateWorkflow { spec }) else {
        panic!("preview workflow")
    };
    // The first check runs off the core's thread; wait for its answer.
    let until = Instant::now() + Duration::from_secs(5);
    while app.core.github_watch(workflow).is_none_or(|w| w.checked_at.is_none() && w.problem.is_none()) {
        assert!(Instant::now() < until, "the preview's GitHub answers");
        app.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    workflow
}

/// An issue opened just now; `open: false` closed again already, so a missing label is final at
/// once rather than waited for.
fn issue(number: u64, title: &str, labels: &[&str], open: bool) -> GitHubItem {
    GitHubItem {
        number,
        title: title.into(),
        body: String::new(),
        author: "nino".into(),
        url: format!("https://github.com/st3k0/rtveli/issues/{number}"),
        labels: labels.iter().map(|l| l.to_string()).collect(),
        created_at: Timestamp::now(),
        open,
    }
}
