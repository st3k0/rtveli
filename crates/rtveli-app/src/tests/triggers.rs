//! What starts a workflow, from the Start panel: GitHub's fields, a webhook's address (shown once,
//! on a server only), the latest deliveries, fields to insert in a step, and what started a run.

use std::sync::Arc;
use std::time::Duration;

use rtveli_core::model::{GitHubEvent, RunTrigger, Trigger};
use rune::{Runtime, TextEdit};

use super::{assert_on_screen, connect, press, preview, pump, runtime, set, visible, words};
use crate::app::{App, Node, When};
use crate::scenes;

/// A GitHub that has nothing new, so saving a GitHub trigger runs no `gh`.
fn quiet_github(rt: &mut Runtime<App>) {
    set(rt, |app| {
        if let Some(core) = app.core.local() {
            core.set_github_lister(Arc::new(|_| Ok(Vec::new())));
        }
    });
}

/// What the element keyed `key` says, read out: its time and what came of it, for a delivery.
fn said(rt: &Runtime<App>, key: &str) -> String {
    words(rt, key).unwrap_or_else(|| panic!("no `{key}` on screen"))
}

#[test]
fn the_start_scenes_lay_out_their_parts() {
    assert_on_screen(
        &preview(scenes::workflow_start),
        &["workflow-start-panel", "start-title", "workflow-back", "workflow-when-hand", "workflow-day-mon"],
    );
    assert_on_screen(
        &preview(scenes::workflow_github),
        &[
            "workflow-when-github",
            "workflow-github-event",
            "workflow-github-repo",
            "workflow-github-label",
            "workflow-github-status",
            "workflow-deliveries",
        ],
    );
    assert_on_screen(&preview(scenes::workflow_github_problem), &["workflow-github-retry", "workflow-start-line"]);
    assert_on_screen(&preview(scenes::workflow_fields), &["step-fields-menu", "step-field-run-started"]);
}

#[test]
fn choosing_github_saves_its_repository_event_and_label() {
    let mut rt = preview(scenes::workflow);
    quiet_github(&mut rt);
    press(&mut rt, "workflow-start-summary");
    press(&mut rt, "workflow-when-github");
    assert_eq!(words(&rt, "workflow-github-status").as_deref(), Some("Rtveli starts watching when you save."));
    set(&mut rt, |app| {
        app.workflow_editor.repo = TextEdit::new(" st3k0/rtveli ");
        app.workflow_editor.label = TextEdit::new("bug");
    });
    press(&mut rt, "workflow-github-event-pr");
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    let saved = rt.state.core.workflows()[0].spec.trigger.clone();
    assert_eq!(
        saved,
        Some(Trigger::GitHub {
            repo: "st3k0/rtveli".into(),
            event: GitHubEvent::PullRequestOpened,
            label: Some("bug".into())
        })
    );
    assert_eq!(words(&rt, "workflow-start-line").as_deref(), Some("New pull requests labelled bug in st3k0/rtveli"));
    assert_ne!(words(&rt, "workflow-github-status").as_deref(), Some("Rtveli starts watching when you save."));
}

#[test]
fn a_repository_not_written_as_owner_slash_name_is_refused() {
    let mut rt = preview(scenes::workflow);
    quiet_github(&mut rt);
    press(&mut rt, "workflow-start-summary");
    press(&mut rt, "workflow-when-github");
    set(&mut rt, |app| app.workflow_editor.repo = TextEdit::new("rtveli"));
    press(&mut rt, "workflow-save");
    assert_eq!(words(&rt, "workflow-error").as_deref(), Some("Write the repository as owner/name, like st3k0/rtveli."));
    assert!(rt.state.core.workflows()[0].spec.schedule().is_some(), "nothing was saved");
}

#[test]
fn a_webhook_cant_be_chosen_on_this_computer() {
    let mut rt = preview(scenes::workflow_start);
    press(&mut rt, "workflow-when-webhook");
    assert_eq!(rt.state.workflow_editor.when, When::Schedule, "it takes no press");
    assert!(rt.find("workflow-webhook-local").is_some());
}

/// On a server an owner gets the address once, can make a new one (asked first), and sees what
/// reached it; a member sees how it starts and what reached it, and no address.
#[test]
fn a_webhooks_address_shows_once_and_only_to_owners() {
    let server = rtveli_server::test_support::demo_server();
    let mut rt = runtime(App::new(connect(&server, &server.owner)));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let release = rt.state.core.workflows().iter().find(|w| w.name() == "Release").map(|w| w.id).unwrap();
    set(&mut rt, |app| app.edit_workflow(release));
    press(&mut rt, "workflow-start-summary");
    press(&mut rt, "workflow-when-webhook");
    assert!(visible(&rt, "workflow-webhook-unsaved"));
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    assert_on_screen(&rt, &["workflow-webhook-made"]);
    press(&mut rt, "workflow-webhook-made-copy");
    let address = clipboard.text().map(|t| t.to_string()).unwrap_or_default();
    assert!(address.starts_with(&format!("{}/api/workflows/{}/hook/", server.url, release.0)), "{address}");

    // A delivery starts a run, which says what started it, and shows among the deliveries.
    let posted = ureq::post(&address).send_json(serde_json::json!({ "title": "Nightly failed" })).unwrap();
    assert!(posted.status().is_success());
    pump(&mut rt, Duration::from_secs(20), |app| !app.core.deliveries(release).is_empty());
    rt.frame(1.0 / 60.0);
    assert!(said(&rt, "workflow-delivery-0").ends_with(", Started a run: Nightly failed"));
    let run = rt.state.core.last_run(release).cloned().unwrap();
    assert_eq!(run.trigger, RunTrigger::Webhook);

    // Opened again, the address is hidden; a new one is asked for first.
    set(&mut rt, |app| app.edit_workflow(release));
    press(&mut rt, "workflow-start");
    assert_on_screen(&rt, &["workflow-webhook-address", "workflow-webhook-renew"]);
    assert!(!visible(&rt, "workflow-webhook-made"));
    press(&mut rt, "workflow-webhook-renew");
    assert_on_screen(&rt, &["workflow-webhook-renew-confirm", "workflow-webhook-renew-cancel"]);
    press(&mut rt, "workflow-webhook-renew-confirm");
    assert_on_screen(&rt, &["workflow-webhook-made"]);
    let renewed = rt.state.workflow_editor.hook.clone().map(|h| h.address).unwrap_or_default();
    assert!(renewed != address && renewed.starts_with(&format!("{}/api/workflows/", server.url)), "{renewed}");
    let old = ureq::post(&address).send_json(serde_json::json!({ "title": "x" }));
    assert!(old.is_err(), "the old address stops working: {old:?}");

    let mut member = runtime(App::new(connect(&server, &server.member)));
    pump(&mut member, Duration::from_secs(20), |app| !app.core.deliveries(release).is_empty());
    set(&mut member, |app| {
        app.edit_workflow(release);
        app.select_card(Node::Start);
    });
    assert_eq!(words(&member, "workflow-start-words").as_deref(), Some("Starts when its webhook is called."));
    assert_on_screen(&member, &["workflow-deliveries", "workflow-delivery-0"]);
    for key in ["workflow-webhook-address", "workflow-webhook-renew", "workflow-webhook-made", "workflow-when-webhook"]
    {
        assert!(member.find(key).is_none(), "a member sees no `{key}`");
    }
}

#[test]
fn insert_field_puts_the_field_at_the_caret() {
    let mut rt = preview(scenes::workflow);
    quiet_github(&mut rt);
    set(&mut rt, |app| {
        app.workflow_editor.when = When::GitHub;
        app.select_card(Node::Step(0));
        let mut text = TextEdit::new("Look at  now");
        text.set_caret(8);
        app.workflow_editor.steps[0].text = text;
    });
    press(&mut rt, "step-insert-field");
    assert_on_screen(&rt, &["step-fields-menu", "step-field-trigger-title", "step-field-run-started"]);
    press(&mut rt, "step-field-trigger-title");
    let text = &rt.state.workflow_editor.steps[0].text;
    assert_eq!(text.text, "Look at {{trigger.title}} now");
    assert_eq!(text.range(), (25, 25), "the caret after it");
    assert!(rt.find("step-fields-menu").is_none(), "the menu closed");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.workflow_editor.steps[0].text.focused, "the text has its focus back");
    assert_eq!(super::focused(&rt).as_deref(), Some("input"), "its field, not the menu's button");
}

#[test]
fn a_trigger_field_in_a_workflow_run_by_hand_is_warned_about() {
    let mut rt = preview(scenes::workflow);
    set(&mut rt, |app| {
        app.workflow_editor.when = When::Hand;
        app.workflow_editor.steps[0].text = TextEdit::new("Fix {{trigger.title}}");
        app.select_card(Node::Step(0));
    });
    assert_eq!(
        words(&rt, "step-fields-note").as_deref(),
        Some("This workflow starts by hand, so {{trigger.title}} will be empty.")
    );
    press(&mut rt, "step-insert-field");
    assert!(rt.find("step-field-trigger-title").is_none(), "by hand, only the run's fields");
}

#[test]
fn what_github_brought_is_listed_and_starts_the_runs_steps() {
    let rt = preview(scenes::workflow_github);
    // Both were seen in one check; which is listed first is the core's to say.
    let seen = [said(&rt, "workflow-delivery-0"), said(&rt, "workflow-delivery-1")];
    assert!(seen.iter().any(|s| s.ends_with(", Ignored: #43 has no label bug")), "{seen:?}");
    assert!(seen.iter().any(|s| s.ends_with(", Started a run: #42 Fix the booking time")), "{seen:?}");

    let rt = preview(scenes::workflow_github_run);
    let run = rt.state.core.last_run(rt.state.workflow_editor.workflow.unwrap()).cloned().unwrap();
    let start = format!("workflow-path-{}-start-link", run.id.0);
    assert_eq!(words(&rt, &start).as_deref(), Some("Started by GitHub: #42 Fix the booking time"));
}
