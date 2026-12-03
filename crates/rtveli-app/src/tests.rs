//! The window driven through Rune's headless runtime: real layout, real presses.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_agents::test_support::{fake_agent, rtveli_mcp};
use rtveli_core::model::{
    AgentId, AgentSpec, Attachment, ChannelId, ChannelKind, ChannelSpec, Effort, Look, MessageBody, Provider,
    ProviderKind, Shape, Swatch,
};
use rtveli_core::{Command, Core, Outcome};
use rune::{Env, Runtime, TextEdit};
use serde_json::json;

use crate::app::{App, Pane, Places};
use crate::{poll, scenes, ui};

mod access;
mod accounts;
mod canvas_multi;
mod compaction;
mod diagrams;
mod run_path;
mod secrets;
mod split;
mod threads;
mod triggers;
mod update;
mod usage;
mod workflow_kinds;
mod workflow_tools;

const SIZE: (f32, f32) = (1240.0, 760.0);
/// Wide enough that the workflow canvas beside its panel has room for every palette chip.
const WIDE: (f32, f32) = (1440.0, 760.0);

fn runtime(app: App) -> Runtime<App> {
    let mut rt = Runtime::new(app, ui::view, SIZE, Env::new(true, 2.0));
    rt.poll = Some(poll);
    rt.on_key = Some(crate::on_key);
    rt.frame(0.0);
    rt
}

fn preview(scene: fn(&mut App)) -> Runtime<App> {
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    scene(&mut app);
    runtime(app)
}

/// Take no more of the workspace's news, for a test that counts what an input alone builds
/// again. Maths typeset for any window is news once in every window of the program (rune-kit
/// counts it in one place), another test's included, and news builds the window again.
fn take_no_news(rt: &mut Runtime<App>) {
    rt.poll = None;
}

/// Change the app's state from a test, then redraw.
fn set(rt: &mut Runtime<App>, change: impl FnOnce(&mut App)) {
    change(&mut rt.state);
    rt.invalidate();
    rt.frame(1.0 / 60.0);
}

fn press(rt: &mut Runtime<App>, key: &str) {
    // Scroll it into view first, as a person would: long forms scroll.
    rt.accessibility_action(key, rune::accesskit::Action::ScrollIntoView, None);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let Some((x, y)) = rt.find(key) else { panic!("no `{key}` on screen") };
    // Hover first, as a real pointer does: some controls only take a press under the pointer.
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

/// Whether the element keyed `key` shows in the window: laid out and not scrolled out of view.
fn visible(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting && e.visible[2] > 0.0 && e.visible[3] > 0.0)
}

fn assert_on_screen(rt: &Runtime<App>, keys: &[&str]) {
    for key in keys {
        assert!(rt.find(key).is_some(), "`{key}` is on screen");
    }
}

#[test]
fn every_scene_lays_out_its_parts() {
    assert_on_screen(
        &preview(scenes::welcome),
        &["sidebar", "rail-new", "topbar", "workspace-menu", "agent-editor", "agent-name", "agent-save"],
    );
    assert_on_screen(
        &preview(scenes::chat),
        &["agent-1", "agent-2", "chat-header", "usage", "messages", "diff-3-0", "send"],
    );
    assert_on_screen(
        &preview(scenes::permission),
        &["permission-1", "perm-1-allow", "perm-1-always", "perm-1-reject", "perm-1-rule", "stop"],
    );
    assert_on_screen(&preview(scenes::team), &["channel-3", "members", "edit-channel", "steps-toggle-2", "diff-2-0"]);
    assert_on_screen(
        &preview(scenes::agent_editor),
        &["agent-avatar", "agent-colors", "agent-shapes", "agent-name", "agent-model-button", "agent-delete"],
    );
    assert_on_screen(
        &preview(scenes::agent_access),
        &["agent-access", "agent-access-ask", "agent-access-workspace", "agent-access-full", "agent-access-line"],
    );
    assert_on_screen(&preview(scenes::agent_access_about), &["details-provider", "about-access", "about-asked-by"]);
    assert_on_screen(&preview(scenes::owners_only), &["composer", "send", "route", "about-asked-by"]);
    assert_on_screen(
        &preview(scenes::model_picker),
        &["model-picker", "provider-claude_code", "model-search", "model-default", "model-1", "agent-effort"],
    );
    assert_on_screen(
        &preview(scenes::channel_editor),
        &["channel-name", "channel-topic", "member-1", "member-2", "channel-delete"],
    );
    assert_on_screen(&preview(scenes::steer), &["steered-6", "steer-send", "aside-send", "route"]);
    assert_on_screen(&preview(scenes::aside), &["aside-1", "aside-1-head", "aside-1-answer", "aside-1-close"]);
    assert_on_screen(&preview(scenes::diagrams), &["messages", "message-2", "code-2-0-diagram", "code-2-0-copy"]);
    assert_on_screen(
        &preview(scenes::threads),
        &["thread-line-1", "thread-line-3", "thread-line-4", "details-threads", "composer-thread", "team-strip"],
    );
    assert_on_screen(
        &preview(scenes::thread_pane),
        &[
            "thread-pane",
            "thread-header",
            "thread-title",
            "thread-menu",
            "thread-parent",
            "thread-strip",
            "thread-stop",
        ],
    );
    assert_on_screen(
        &preview(scenes::compaction),
        &["team-strip", "team-1", "details-now", "usage", "about-compact", "about-compacted", "about-compact-at"],
    );
    assert_on_screen(
        &preview(scenes::accounts),
        &["accounts-intro", "accounts-claude_code", "account-own-claude_code", "accounts-codex", "account-new-codex"],
    );
    assert_on_screen(&preview(scenes::accounts_sign_in), &["account-form", "account-command", "account-done"]);
    assert_on_screen(
        &preview(scenes::accounts_form),
        &["account-form", "account-name", "account-sign-in", "account-secret-trigger", "account-save"],
    );
    assert_on_screen(
        &preview(scenes::phones),
        &["phones-switch", "phones-warning", "phones-address", "phone-1", "phone-2", "phone-pair", "phone-code"],
    );
    assert_on_screen(&preview(scenes::settings), &["setting-notifications", "setting-auto-update", "auto-update"]);
    assert_on_screen(
        &preview(scenes::usage),
        &[
            "usage-range",
            "usage-today",
            "usage-total",
            "usage-most",
            "usage-plans",
            "budgets",
            "budget-new",
            "usage-over-time",
            "usage-days",
            "usage-day-readout",
            "usage-ticks",
            "usage-agents",
            "usage-channels",
            "usage-unpriced-hint",
            "usage-models",
            "price-new",
        ],
    );
    assert_on_screen(&preview(scenes::usage_quarter), &["usage-day-89", "usage-cost-note", "budget-form"]);
    assert_on_screen(&preview(scenes::usage_empty), &["usage-empty", "usage-plans", "budgets"]);
    assert_on_screen(&preview(scenes::about_up_to_date), &["about-version", "update-status", "update-check"]);
    assert_on_screen(&preview(scenes::about_update_ready), &["update-status", "update-restart", "update-notes"]);
    assert_on_screen(
        &preview(scenes::about_update_busy),
        &["update-confirm", "update-cancel", "update-confirm-yes", "update-notes"],
    );
    assert_on_screen(&preview(scenes::about_update_failed), &["update-status", "update-check"]);
    assert_on_screen(&preview(scenes::about_update_source), &["update-status"]);
    assert_on_screen(&preview(scenes::about_update_installing), &["update-status", "update-restart"]);
    assert_on_screen(
        &preview(scenes::about_update_install_failed),
        &["update-status", "update-restart", "update-notes"],
    );
    assert_on_screen(&preview(scenes::about_update_move), &["update-status"]);
    assert_on_screen(&preview(scenes::update_notice), &["rail-help-update", "help-update", "help-whats-new"]);
}

#[test]
fn the_workflow_scenes_lay_out_their_parts() {
    assert_on_screen(
        &canvas(scenes::workflow),
        &[
            "workflow-name",
            "workflow-channel",
            "workflow-start-summary",
            "workflow-start",
            "workflow-step-0",
            "workflow-step-1-out",
            "workflow-step-2-in",
            "palette-ask",
            "palette-approval",
            "workflow-fit",
            "workflow-run",
        ],
    );
    assert_on_screen(&canvas(scenes::workflow_new), &["workflow-start", "workflow-slot", "palette-ask"]);
    assert_on_screen(
        &canvas(scenes::workflow_starter),
        &["workflow-starter", "workflow-template-release", "workflow-import"],
    );
    assert_on_screen(
        &canvas(scenes::workflow_match),
        &["workflow-match", "workflow-match-1", "workflow-match-2-note", "workflow-step-1"],
    );
    assert_on_screen(&canvas(scenes::workflow_run_from), &["workflow-export", "workflow-path-1-start-note"]);
    assert_on_screen(&preview(scenes::workflow_many), &["workflow-step-39", "workflow-zoom"]);
    assert_on_screen(
        &preview(scenes::workflow_multi),
        &["workflow-group-title", "workflow-duplicate", "workflow-remove-selected"],
    );
    assert_on_screen(&preview(scenes::workflow_running), &["workflow-step-0-run"]);
    assert_on_screen(
        &preview(scenes::workflow_waiting),
        &["workflow-step-2-run", "canvas-approve-1", "canvas-reject-1"],
    );
    assert_on_screen(
        &preview(scenes::workflow_past_run),
        &["workflow-step-1-run", "workflow-run-pill", "workflow-run-clear"],
    );
    let mut approval = preview(scenes::approval);
    assert_on_screen(&approval, &["approve-1", "reject-1"]);
    press(&mut approval, "rail-workflows");
    assert_on_screen(&approval, &["workflow-1"]);
}

/// A workflow open on its canvas, framed.
/// A workflow scene in a window wide enough for the palette's chip of every kind beside the
/// docked panel, its first frames drawn.
fn canvas(scene: fn(&mut App)) -> Runtime<App> {
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    scene(&mut app);
    let mut rt = Runtime::new(app, ui::view, WIDE, Env::new(true, 2.0));
    rt.poll = Some(poll);
    rt.on_key = Some(crate::on_key);
    rt.frame(0.0);
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

/// Press at `from`, move to `to` in a few steps as a hand does, and let go.
fn drag(rt: &mut Runtime<App>, from: (f32, f32), to: (f32, f32)) {
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    for i in 1..=8 {
        let t = i as f32 / 8.0;
        rt.pointer_move(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(to.0, to.1);
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
}

fn at(rt: &Runtime<App>, key: &str) -> (f32, f32) {
    rt.find(key).unwrap_or_else(|| panic!("no `{key}` on screen"))
}

/// The workflow's steps as saved, by their first words.
fn saved_steps(rt: &Runtime<App>) -> Vec<String> {
    let workflow = &rt.state.core.workflows()[0];
    workflow.spec.steps.iter().map(|s| s.text().split_whitespace().take(2).collect::<Vec<_>>().join(" ")).collect()
}

#[test]
fn moving_a_card_moves_where_its_step_is_saved() {
    use rtveli_core::model::Point;
    let mut rt = canvas(scenes::workflow);
    let zoom = rt.state.workflow_editor.camera.zoom;
    let was = rt.state.workflow_editor.steps[1].at;
    let (x, y) = at(&rt, "workflow-step-1");
    drag(&mut rt, (x, y), (x + 40.0, y + 60.0));
    let snap = |v: f32| ((v / 16.0).round() * 16.0) as i32;
    let moved = Point { x: snap(was.x as f32 + 40.0 / zoom), y: snap(was.y as f32 + 60.0 / zoom) };
    assert_eq!(rt.state.workflow_editor.steps[1].at, moved, "it lands on the grid where it was dropped");
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    assert_eq!(rt.state.core.workflows()[0].spec.steps[1].at, Some(moved));
}

#[test]
fn dragging_start_moves_it_and_it_opens_where_it_was_put() {
    use rtveli_core::model::Point;
    let mut rt = canvas(scenes::workflow);
    let zoom = rt.state.workflow_editor.camera.zoom;
    let was = rt.state.workflow_editor.start_at;
    let (x, y) = at(&rt, "workflow-start");
    drag(&mut rt, (x, y), (x - 120.0, y + 30.0));
    let snap = |v: f32| ((v / 16.0).round() * 16.0) as i32;
    let moved = Point { x: snap(was.x as f32 - 120.0 / zoom), y: snap(was.y as f32 + 30.0 / zoom) };
    assert_eq!(rt.state.workflow_editor.start_at, moved, "it lands on the grid where it was dropped");
    let spec = rt.state.workflow_editor.spec(|_| None).map(|s| s.start_at);
    assert_eq!(spec, Ok(Some(moved)));
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    let id = rt.state.core.workflows()[0].id;
    set(&mut rt, |app| app.edit_workflow(id));
    assert_eq!(rt.state.workflow_editor.start_at, moved, "reopened, Start is where it was put");
}

#[test]
fn a_card_dropped_with_option_held_stays_off_the_grid() {
    use rtveli_core::model::Point;
    let mut rt = canvas(scenes::workflow);
    let zoom = rt.state.workflow_editor.camera.zoom;
    let was = rt.state.workflow_editor.steps[1].at;
    let (x, y) = at(&rt, "workflow-step-1");
    let option = |alt| rune::PhysicalInput::Modifiers(rune::Mods { alt, ..Default::default() });
    rt.physical_input(option(true));
    drag(&mut rt, (x, y), (x + 40.0, y + 60.0));
    rt.physical_input(option(false));
    rt.frame(1.0 / 60.0);
    let dropped = Point { x: was.x + (40.0 / zoom) as i32, y: was.y + (60.0 / zoom) as i32 };
    assert_ne!(dropped.x % 16, 0, "the test drops it off the grid");
    assert_eq!(rt.state.workflow_editor.steps[1].at, dropped);
}

#[test]
fn escape_puts_a_dragged_card_back() {
    let mut rt = canvas(scenes::workflow);
    let was = rt.state.workflow_editor.steps[1].at;
    let (x, y) = at(&rt, "workflow-step-1");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 30.0, y + 30.0);
    rt.pointer_move(x + 60.0, y + 60.0);
    rt.frame(1.0 / 60.0);
    assert_ne!(rt.state.workflow_editor.steps[1].at, was, "it follows the pointer");
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    rt.pointer_up(x + 60.0, y + 60.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.workflow_editor.steps[1].at, was);
    assert_eq!(rt.state.pane, Pane::WorkflowEditor, "Escape ended the drag, not the editor");
}

#[test]
fn dragging_from_the_palette_adds_a_step_where_it_drops() {
    let mut rt = canvas(scenes::workflow);
    let (x, y) = at(&rt, "workflow-step-1");
    // Onto empty canvas beside the chain: it goes after the last step.
    let chip = at(&rt, "palette-approval");
    drag(&mut rt, chip, (x + 200.0, y));
    assert_eq!(rt.state.workflow_editor.steps.len(), 4);
    assert_eq!(rt.state.workflow_editor.chain(), [0, 1, 2, 3]);
    // Onto the line between the first two steps: it goes into it.
    let (a, b) = (at(&rt, "workflow-step-0-out"), at(&rt, "workflow-step-1-in"));
    let chip = at(&rt, "palette-ask");
    drag(&mut rt, chip, ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
    assert_eq!(rt.state.workflow_editor.chain(), [0, 4, 1, 2, 3]);
    // A press adds one after the last.
    press(&mut rt, "palette-ask");
    assert_eq!(rt.state.workflow_editor.chain(), [0, 4, 1, 2, 3, 5]);
}

#[test]
fn connecting_cards_changes_the_order_steps_run_in() {
    let mut rt = canvas(scenes::workflow);
    assert_eq!(saved_steps(&rt), ["Write this", "Read `notes.md`.", "Commit `notes.md`"]);
    let (x, y) = at(&rt, "workflow-step-1");
    // A line picked up and dropped on nothing goes back.
    let port = at(&rt, "workflow-step-1-out");
    drag(&mut rt, port, (x + 200.0, y));
    assert_eq!(rt.state.workflow_editor.chain(), [0, 1, 2]);
    // Take the approval's line away: the last step is loose, and can't be saved.
    let middle = between(&rt, "workflow-step-1-out", "workflow-step-2-in");
    click(&mut rt, middle);
    press(&mut rt, "workflow-line-remove");
    press(&mut rt, "workflow-save");
    assert_eq!(
        rt.state.workflow_editor.error.as_deref(),
        Some("\u{201c}Rusa\u{201d} isn't connected to the other steps. Connect it or remove it.")
    );
    // The first step goes on to the last, then the last to the approval.
    let (from, to) = (at(&rt, "workflow-step-0-out"), at(&rt, "workflow-step-2-in"));
    drag(&mut rt, from, to);
    let (from, to) = (at(&rt, "workflow-step-2-out"), at(&rt, "workflow-step-1-in"));
    drag(&mut rt, from, to);
    assert_eq!(rt.state.workflow_editor.chain(), [0, 2, 1]);
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    assert_eq!(saved_steps(&rt), ["Write this", "Commit `notes.md`", "Read `notes.md`."]);
}

#[test]
fn pressing_an_out_port_selects_its_card_and_keeps_the_line() {
    use crate::app::{Node, Selected};
    let mut rt = canvas(scenes::workflow);
    let before = rt.state.workflow_editor.spec(|_| None);
    let port = at(&rt, "workflow-step-1-out");
    click(&mut rt, port);
    assert_eq!(rt.state.workflow_editor.chain(), [0, 1, 2]);
    assert_eq!(rt.state.workflow_editor.spec(|_| None), before);
    assert_eq!(rt.state.workflow_editor.selected, Some(Selected::Card(Node::Step(1))));
}

#[test]
fn steps_keep_their_ids_when_reordered_after_creating() {
    let mut rt = canvas(scenes::workflow_new);
    set(&mut rt, |app| app.workflow_editor.name = TextEdit::new("Notes"));
    press(&mut rt, "palette-ask");
    press(&mut rt, "palette-approval");
    for i in 0..2 {
        set(&mut rt, |app| app.workflow_editor.steps[i].text = TextEdit::new(format!("Step {i}")));
    }
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    let (a, b) = (rt.state.workflow_editor.steps[0].id, rt.state.workflow_editor.steps[1].id);
    assert!(a.0 != 0 && b.0 != 0 && a != b, "the core's ids came back: {a:?} {b:?}");
    // B goes first, then A.
    press(&mut rt, "workflow-step-0");
    press(&mut rt, "step-next-none");
    let (from, to) = (at(&rt, "workflow-start-out"), at(&rt, "workflow-step-1-in"));
    drag(&mut rt, from, to);
    press(&mut rt, "workflow-step-1");
    press(&mut rt, "step-next-0");
    assert_eq!(rt.state.workflow_editor.chain(), [1, 0]);
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    let saved: Vec<_> = rt.state.core.workflows()[0].spec.steps.iter().map(|s| (s.id, s.text().to_string())).collect();
    assert_eq!(saved, [(b, "Step 1".to_string()), (a, "Step 0".to_string())]);
}

#[test]
fn selecting_a_step_shows_the_panel_it_was_hidden() {
    let mut rt = canvas(scenes::workflow);
    press(&mut rt, "workflow-panel-toggle");
    assert!(!visible(&rt, "workflow-panel"));
    press(&mut rt, "workflow-step-0");
    assert!(visible(&rt, "workflow-inspector"));
}

#[test]
fn a_palette_drop_catches_a_line_as_near_on_screen_at_any_zoom() {
    let mut rt = canvas(scenes::workflow);
    for _ in 0..3 {
        press(&mut rt, "workflow-zoom-in");
    }
    let zoom = rt.state.workflow_editor.camera.zoom;
    assert!(zoom > 1.5, "zoomed in: {zoom}");
    let (x, y) = between(&rt, "workflow-step-0-out", "workflow-step-1-in");
    // 24 points to the side is too far, whatever the zoom: it goes after the last step.
    let chip = at(&rt, "palette-ask");
    drag(&mut rt, chip, (x + 24.0, y));
    assert_eq!(rt.state.workflow_editor.chain(), [0, 1, 2, 3]);
    // 10 points to the side goes into the line.
    let (x, y) = between(&rt, "workflow-step-0-out", "workflow-step-1-in");
    let chip = at(&rt, "palette-approval");
    drag(&mut rt, chip, (x + 10.0, y));
    assert_eq!(rt.state.workflow_editor.chain(), [0, 4, 1, 2, 3]);
}

/// The key of the element with keyboard focus.
fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused && !e.exiting).and_then(|e| e.key)
}

#[test]
fn focus_stays_on_its_step_when_another_goes() {
    let mut rt = canvas(scenes::workflow);
    for _ in 0..80 {
        if focused(&rt).as_deref() == Some("workflow-step-2") {
            break;
        }
        key(&mut rt, rune::Key::Tab, false);
    }
    assert_eq!(focused(&rt).as_deref(), Some("workflow-step-2"), "Tab reaches the third step");
    set(&mut rt, |app| app.remove_canvas_step(1));
    assert_eq!(focused(&rt).as_deref(), Some("workflow-step-2"), "the same card keeps focus");
    assert_eq!(rt.state.workflow_editor.steps[1].text.text, "Commit `notes.md` and post a one-line summary.");
}

/// A press at a point, as a hand does.
fn click(rt: &mut Runtime<App>, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn between(rt: &Runtime<App>, a: &str, b: &str) -> (f32, f32) {
    let (a, b) = (at(rt, a), at(rt, b));
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

#[test]
fn a_selected_step_shows_in_the_panel_and_its_edits_save() {
    use rtveli_core::model::AgentId;
    let mut rt = canvas(scenes::workflow);
    press(&mut rt, "workflow-step-0");
    assert!(visible(&rt, "workflow-inspector") && !visible(&rt, "workflow-name"), "the inspector replaces the form");
    assert_eq!(rt.find("inspector-title").map(|_| ()), Some(()));
    press(&mut rt, "step-agent-2");
    set(&mut rt, |app| app.workflow_editor.steps[0].text = TextEdit::new("Write the notes."));
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    let step = &rt.state.core.workflows()[0].spec.steps[0];
    assert_eq!((step.agent(), step.text()), (Some(AgentId(2)), "Write the notes."));
    press(&mut rt, "workflow-back");
    assert!(visible(&rt, "workflow-name"), "back to the workflow's own fields");
}

#[test]
fn removing_a_step_joins_the_ones_around_it() {
    let mut rt = canvas(scenes::workflow);
    press(&mut rt, "workflow-step-1");
    press(&mut rt, "step-remove");
    assert_eq!(rt.state.workflow_editor.chain(), [0, 1]);
    assert!(!visible(&rt, "workflow-inspector"));
    press(&mut rt, "workflow-save");
    assert_eq!(saved_steps(&rt), ["Write this", "Commit `notes.md`"]);
}

#[test]
fn goes_on_to_reconnects_the_steps() {
    let mut rt = canvas(scenes::workflow);
    press(&mut rt, "workflow-step-0");
    press(&mut rt, "step-next-2");
    assert_eq!(rt.state.workflow_editor.chain(), [0, 2], "the approval is left loose");
    // The approval still goes on to the last step, so the last can't go back to it.
    press(&mut rt, "workflow-step-2");
    assert!(rt.find("step-next-1").is_none(), "2 → 1 → 2 would never end");
    press(&mut rt, "workflow-step-1");
    press(&mut rt, "step-next-none");
    press(&mut rt, "workflow-step-2");
    press(&mut rt, "step-next-1");
    assert_eq!(rt.state.workflow_editor.chain(), [0, 2, 1]);
    press(&mut rt, "workflow-save");
    assert_eq!(saved_steps(&rt), ["Write this", "Commit `notes.md`", "Read `notes.md`."]);
}

#[test]
fn a_line_can_be_selected_and_taken_away() {
    use crate::app::{Node, Selected};
    let mut rt = canvas(scenes::workflow);
    let middle = between(&rt, "workflow-step-0-out", "workflow-step-1-in");
    click(&mut rt, middle);
    assert_eq!(rt.state.workflow_editor.selected, Some(Selected::Line(Node::Step(0))));
    press(&mut rt, "workflow-line-remove");
    assert_eq!(rt.state.workflow_editor.chain(), [0]);
    // Delete takes a selected line away too.
    let middle = between(&rt, "workflow-start-out", "workflow-step-0-in");
    click(&mut rt, middle);
    assert_eq!(rt.state.workflow_editor.selected, Some(Selected::Line(Node::Start)));
    key(&mut rt, rune::Key::Delete, false);
    assert_eq!(rt.state.workflow_editor.first, None);
}

/// The workflow's steps as saved: each one's id, where it goes next, and where it branches to.
fn saved_links(rt: &Runtime<App>) -> Vec<(u32, rtveli_core::model::Next, Option<u32>)> {
    let workflow = &rt.state.core.workflows()[0];
    workflow.spec.steps.iter().map(|s| (s.id.0, s.next, s.branch().map(|b| b.0))).collect()
}

#[test]
fn dragging_from_a_branch_port_to_a_card_sends_a_rejection_there() {
    use rtveli_core::model::StepKind;
    let mut rt = canvas(scenes::workflow);
    let first = rt.state.workflow_editor.steps[0].id;
    let (from, to) = (at(&rt, "workflow-step-1-branch"), at(&rt, "workflow-step-0"));
    drag(&mut rt, from, to);
    assert_eq!(rt.state.workflow_editor.branch_of(1), Some(0));
    assert_eq!(rt.state.workflow_editor.chain(), [0, 1, 2], "the main chain stays");
    let spec = rt.state.workflow_editor.spec(|_| None).map(|s| s.steps[1].kind.clone());
    assert!(matches!(spec, Ok(StepKind::Approve { on_reject: Some(id), .. }) if id == first), "{spec:?}");
    assert_on_screen(&rt, &["workflow-step-1-branch-label"]);
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    assert_eq!(rt.state.core.workflows()[0].spec.steps[1].branch(), Some(first));
}

#[test]
fn the_inspector_sets_and_clears_a_branch() {
    let mut rt = canvas(scenes::workflow);
    press(&mut rt, "workflow-step-0");
    assert_on_screen(&rt, &["step-branch-none", "step-branch-1", "step-branch-2"]);
    assert!(rt.find("step-branch-0").is_none(), "a step can't branch to itself");
    press(&mut rt, "step-branch-2");
    assert_eq!(rt.state.workflow_editor.branch_of(0), Some(2));
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    let last = rt.state.core.workflows()[0].spec.steps[2].id;
    assert_eq!(rt.state.core.workflows()[0].spec.steps[0].branch(), Some(last), "if it fails, the last step");
    press(&mut rt, "step-branch-none");
    assert_eq!(rt.state.workflow_editor.branch_of(0), None);
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.core.workflows()[0].spec.steps[0].branch(), None);
}

#[test]
fn a_step_only_a_branch_reaches_saves_after_the_chain() {
    use rtveli_core::model::Next;
    let mut rt = canvas(scenes::workflow);
    press(&mut rt, "palette-ask");
    set(&mut rt, |app| app.workflow_editor.steps[3].text = TextEdit::new("Say what went wrong."));
    // The last step ends the workflow, so the new one is reached only if the first fails.
    press(&mut rt, "workflow-step-2");
    press(&mut rt, "step-next-none");
    press(&mut rt, "workflow-save");
    assert!(rt.state.workflow_editor.error.is_some(), "nothing reaches the new step yet");
    press(&mut rt, "workflow-step-0");
    press(&mut rt, "step-branch-3");
    assert_eq!(rt.state.workflow_editor.number(3), Some(4), "numbered after the chain");
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    let links = saved_links(&rt);
    let new = links[3].0;
    assert_eq!(links[0].2, Some(new), "step 1 goes to it if it fails");
    assert_eq!(links[2].1, Next::End, "step 3 ends the workflow rather than going on to it");
    assert_eq!(links[3].1, Next::Following, "it's last, so it ends the workflow too");
}

#[test]
fn removing_a_branchs_step_sets_the_branch_back_to_stop() {
    let mut rt = canvas(scenes::workflow);
    press(&mut rt, "workflow-step-1");
    press(&mut rt, "step-branch-2");
    press(&mut rt, "workflow-step-2");
    press(&mut rt, "step-remove");
    assert_eq!(rt.state.workflow_editor.branch_of(1), None);
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None, "no step that was removed is left behind");
    assert_eq!(saved_links(&rt).iter().map(|l| l.2).collect::<Vec<_>>(), [None, None]);
}

#[test]
fn a_selected_branch_can_be_set_back_to_stop() {
    use crate::app::Selected;
    let mut rt = canvas(scenes::workflow);
    press(&mut rt, "workflow-step-1");
    press(&mut rt, "step-branch-0");
    press(&mut rt, "workflow-step-1-branch-label");
    assert_eq!(rt.state.workflow_editor.selected, Some(Selected::Branch(1)));
    press(&mut rt, "workflow-line-remove");
    assert_eq!(rt.state.workflow_editor.branch_of(1), None);
    assert_eq!(rt.state.workflow_editor.chain(), [0, 1, 2], "the chain stays");
}

#[test]
fn a_main_line_never_closes_a_circle() {
    let mut rt = canvas(scenes::workflow);
    let (from, to) = (at(&rt, "workflow-step-2-out"), at(&rt, "workflow-step-0-in"));
    drag(&mut rt, from, to);
    assert_eq!(rt.state.workflow_editor.next_of(crate::app::Node::Step(2)), None, "0 → 1 → 2 → 0 never ends");
    assert!(!rt.state.workflow_editor.can_connect(crate::app::Node::Step(2), 0), "its in-port doesn't light");
    // A branch may go back: someone rejecting is what sends the run round.
    let (from, to) = (at(&rt, "workflow-step-2-branch"), at(&rt, "workflow-step-0-in"));
    drag(&mut rt, from, to);
    assert_eq!(rt.state.workflow_editor.branch_of(2), Some(0));
}

#[test]
fn a_new_step_can_be_a_branch_target_before_it_is_saved() {
    let mut rt = canvas(scenes::workflow);
    press(&mut rt, "palette-approval");
    set(&mut rt, |app| app.workflow_editor.steps[3].text = TextEdit::new("Look again?"));
    let id = rt.state.workflow_editor.steps[3].id;
    assert!(id.0 > 3, "it has its own id already: {id:?}");
    let (from, to) = (at(&rt, "workflow-step-0-branch"), at(&rt, "workflow-step-3"));
    drag(&mut rt, from, to);
    assert_eq!(rt.state.workflow_editor.branch_of(0), Some(3));
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    let links = saved_links(&rt);
    assert_eq!((links[3].0, links[0].2), (id.0, Some(id.0)), "the core kept the id it was given");
}

/// The run going on in the open workflow: its id, step and status.
fn live_run(rt: &Runtime<App>) -> Option<(rtveli_core::model::RunId, usize, rtveli_core::model::RunStatus)> {
    let workflow = rt.state.workflow_editor.workflow?;
    rt.state.core.active_run(workflow).map(|r| (r.id, r.step, r.status))
}

/// What the element keyed `key` reads as: its text, or its label.
fn words(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.text.or(e.label))
}

#[test]
fn approving_on_the_card_moves_the_run_on() {
    use rtveli_core::model::RunStatus;
    let mut rt = canvas(scenes::workflow_waiting);
    let Some((run, 2, RunStatus::AwaitingApproval)) = live_run(&rt) else { panic!("Release waits at step 3") };
    assert_on_screen(&rt, &["workflow-step-2-run"]);
    assert_eq!(words(&rt, "workflow-step-2").as_deref(), Some("Step 3, waiting for you"));
    press(&mut rt, &format!("canvas-approve-{}", run.0));
    assert_eq!(live_run(&rt), Some((run, 3, RunStatus::Running)), "on to the deploy");
    assert_eq!(rt.state.workflow_editor.selected, None, "the press didn't select the card");
    assert!(rt.find("workflow-step-2-run").is_none(), "the mark moved with the run");
    assert_on_screen(&rt, &["workflow-step-3-run"]);
}

#[test]
fn rejecting_on_the_card_takes_the_branch_with_the_note() {
    use rtveli_core::model::RunStatus;
    let mut rt = canvas(scenes::workflow_waiting);
    let Some((run, ..)) = live_run(&rt) else { panic!("Release waits") };
    press(&mut rt, &format!("canvas-reject-{}", run.0));
    let note = format!("canvas-reject-note-{}", run.0);
    assert_on_screen(&rt, &[&note, &format!("canvas-reject-cancel-{}", run.0)]);
    assert!(rt.find(&format!("canvas-approve-{}", run.0)).is_none(), "the note takes the buttons' place");
    assert!(rt.find("workflow-step-2-out").is_none() && rt.find("workflow-step-2-branch").is_none(), "no ports");
    assert_eq!(rt.state.workflow_editor.selected, None, "the press didn't select the card");
    rt.key(rune::KeyEvent { key: rune::Key::Text("Wait for the fix.".into()), mods: rune::Mods::default() });
    rt.frame(1.0 / 60.0);
    press(&mut rt, &format!("canvas-reject-send-{}", run.0));
    assert_eq!(live_run(&rt), Some((run, 0, RunStatus::Running)), "back to Rusa's fix");
    let Some(channel) = rt.state.workflow_editor.channel else { panic!("Release posts in #harvest") };
    let answer = rt.state.core.messages(channel).iter().find_map(|m| match &m.body {
        MessageBody::Approval { run: r, approved, note, .. } if *r == run => Some((*approved, note.clone())),
        _ => None,
    });
    assert_eq!(answer, Some((Some(false), Some("Wait for the fix.".into()))));
    assert_on_screen(&rt, &["workflow-step-0-run", "workflow-step-2-out"]);
}

#[test]
fn escape_closes_the_cards_note_and_sends_nothing() {
    let mut rt = canvas(scenes::workflow_waiting);
    let Some((run, ..)) = live_run(&rt) else { panic!("Release waits") };
    let reject = format!("canvas-reject-{}", run.0);
    press(&mut rt, &reject);
    key(&mut rt, rune::Key::Escape, false);
    assert!(rt.state.rejecting.is_none());
    assert_on_screen(&rt, &[&format!("canvas-approve-{}", run.0), &reject, "workflow-step-2-out"]);
    assert_eq!(focused(&rt).as_deref(), Some(reject.as_str()), "focus goes back to Reject");
    assert_eq!(rt.state.pane, Pane::WorkflowEditor, "Escape only closed the note");
    assert!(live_run(&rt).is_some_and(|(_, step, _)| step == 2), "nothing was sent");
}

#[test]
fn a_past_run_marks_where_it_ended_until_let_go() {
    let mut rt = canvas(scenes::workflow_past_run);
    let runs: Vec<_> = rt.state.workflow_editor.runs.iter().map(|r| r.id).collect();
    let [rejected, done] = runs[..] else { panic!("two past runs") };
    assert_eq!(rt.state.workflow_editor.selected_run, Some(rejected), "the scene picks the rejected one");
    assert_eq!(words(&rt, "workflow-step-1").as_deref(), Some("Step 2, rejected here"));
    press(&mut rt, "workflow-run-clear");
    assert_eq!(rt.state.workflow_editor.selected_run, None);
    assert!(rt.find("workflow-step-1-run").is_none() && rt.find("workflow-run-pill").is_none());

    let row = format!("workflow-run-{}", rejected.0);
    press(&mut rt, &row);
    assert_on_screen(&rt, &["workflow-step-1-run", "workflow-run-pill"]);
    assert!(words(&rt, &format!("{row}-end")).is_some_and(|w| w.starts_with("Ended ")));
    press(&mut rt, &row);
    assert_eq!(rt.state.workflow_editor.selected_run, None, "pressed again, it lets go");

    // A run that went through marks no card; the panel says when it finished.
    let finished = format!("workflow-run-{}", done.0);
    press(&mut rt, &finished);
    assert!(
        rt.elements()
            .iter()
            .all(|e| e.exiting
                || !e.key.as_deref().is_some_and(|k| k.starts_with("workflow-step-") && k.ends_with("-run"))),
        "no chip"
    );
    assert!(words(&rt, &format!("{finished}-end")).is_some_and(|w| w.starts_with("Finished ")));

    // Escape lets go of a selected card first, then the run.
    press(&mut rt, &row);
    press(&mut rt, "workflow-step-0");
    key(&mut rt, rune::Key::Escape, false);
    assert_eq!(rt.state.workflow_editor.selected, None);
    assert_eq!(rt.state.workflow_editor.selected_run, Some(rejected), "the run still shows");
    key(&mut rt, rune::Key::Escape, false);
    assert_eq!(rt.state.workflow_editor.selected_run, None);
    assert_eq!(rt.state.pane, Pane::WorkflowEditor);
}

#[test]
fn the_run_going_on_now_isnt_picked_in_the_panel() {
    let mut rt = canvas(scenes::workflow_waiting);
    let Some((run, ..)) = live_run(&rt) else { panic!("Release waits") };
    press(&mut rt, &format!("workflow-run-{}", run.0));
    assert_eq!(rt.state.workflow_editor.selected_run, None);
    assert_on_screen(&rt, &["workflow-step-2-run"]);
}

#[test]
fn a_run_whose_step_was_removed_marks_nothing_and_the_panel_says_so() {
    let mut rt = canvas(scenes::workflow_past_run);
    let Some(run) = rt.state.workflow_editor.selected_run else { panic!("the scene picks a run") };
    press(&mut rt, "workflow-step-1");
    press(&mut rt, "step-remove");
    assert!(
        rt.elements()
            .iter()
            .all(|e| e.exiting
                || !e.key.as_deref().is_some_and(|k| k.starts_with("workflow-step-") && k.ends_with("-run"))),
        "no chip"
    );
    assert_on_screen(&rt, &["workflow-run-pill"]);
    let end = words(&rt, &format!("workflow-run-{}-end", run.0));
    assert_eq!(end.as_deref(), Some("Its step is no longer in this workflow."));
}

#[test]
fn the_run_on_the_canvas_never_makes_the_workflow_unsaved() {
    let mut rt = canvas(scenes::workflow_waiting);
    let Some((run, ..)) = live_run(&rt) else { panic!("Release waits") };
    press(&mut rt, &format!("canvas-reject-{}", run.0));
    key(&mut rt, rune::Key::Escape, false);
    let mut rt2 = canvas(scenes::workflow_past_run);
    press(&mut rt2, "workflow-run-clear");
    for rt in [&mut rt, &mut rt2] {
        let mut unchanged = false;
        set(rt, |app| unchanged = app.may_leave());
        assert!(unchanged, "leaving asks nothing");
    }
}

/// The approval in the harvest notes' chat, as it was answered.
fn approval_answer(rt: &Runtime<App>) -> Option<(Option<bool>, Option<String>)> {
    let channel = rt.state.selected?;
    rt.state.core.messages(channel).iter().find_map(|m| match &m.body {
        MessageBody::Approval { approved, note, .. } => Some((*approved, note.clone())),
        _ => None,
    })
}

#[test]
fn rejecting_with_a_note_sends_it() {
    let mut rt = preview(scenes::approval);
    press(&mut rt, "reject-1");
    assert_on_screen(&rt, &["reject-note-1", "reject-send-1", "reject-cancel-1"]);
    assert!(rt.find("approve-1").is_none(), "the field takes the buttons' place");
    assert_eq!(rt.state.rejecting.as_ref().map(|(_, note)| note.focused), Some(true), "the field has focus");
    rt.key(rune::KeyEvent { key: rune::Key::Text("Add the open reviews.".into()), mods: rune::Mods::default() });
    rt.frame(1.0 / 60.0);
    rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: rune::Mods { shift: true, ..rune::Mods::default() } });
    rt.key(rune::KeyEvent { key: rune::Key::Text("Then ship.".into()), mods: rune::Mods::default() });
    rt.frame(1.0 / 60.0);
    assert_eq!(approval_answer(&rt), Some((None, None)), "Shift+Return starts a new line");
    key(&mut rt, rune::Key::Enter, false);
    assert_eq!(approval_answer(&rt), Some((Some(false), Some("Add the open reviews.\nThen ship.".into()))));
    assert!(rt.state.rejecting.is_none());
}

#[test]
fn escape_or_cancel_puts_approve_and_reject_back() {
    let mut rt = preview(scenes::approval);
    press(&mut rt, "reject-1");
    key(&mut rt, rune::Key::Escape, false);
    assert!(rt.state.rejecting.is_none());
    assert_on_screen(&rt, &["approve-1", "reject-1"]);
    assert_eq!(focused(&rt).as_deref(), Some("reject-1"), "focus goes back to Reject");
    assert_eq!(approval_answer(&rt), Some((None, None)), "nothing was sent");
    press(&mut rt, "reject-1");
    press(&mut rt, "reject-cancel-1");
    assert_on_screen(&rt, &["approve-1", "reject-1"]);
    // Rejected with nothing written, it sends no note.
    press(&mut rt, "reject-1");
    press(&mut rt, "reject-send-1");
    assert_eq!(approval_answer(&rt), Some((Some(false), None)));
}

#[test]
fn rejecting_from_waiting_on_you_sends_the_note() {
    use rtveli_core::Need;
    let mut rt = preview(scenes::needs);
    let Some((channel, run, step)) = rt.state.core.needs().into_iter().find_map(|n| match n {
        Need::Approval { channel, run, step: Some(step), .. } => Some((channel, run, step)),
        _ => None,
    }) else {
        panic!("the scene waits on an approval")
    };
    let need = format!("need-approval-{}-{}", run.0, step.0);
    press(&mut rt, &format!("{need}-reject"));
    assert_on_screen(
        &rt,
        &[&format!("{need}-reject-note"), &format!("{need}-reject-send"), &format!("{need}-reject-cancel")],
    );
    rt.key(rune::KeyEvent { key: rune::Key::Text("  Not yet.  ".into()), mods: rune::Mods::default() });
    key(&mut rt, rune::Key::Enter, false);
    let answer = rt.state.core.messages(channel).iter().find_map(|m| match &m.body {
        MessageBody::Approval { run: r, approved, note, .. } if *r == run => Some((*approved, note.clone())),
        _ => None,
    });
    assert_eq!(answer, Some((Some(false), Some("Not yet.".into()))), "the note is sent trimmed");
}

/// A workflow in the open chat that asks twice in a row, and its run, waiting at the first ask.
fn two_approvals(rt: &mut Runtime<App>) -> (rtveli_core::model::WorkflowId, rtveli_core::model::RunId) {
    use rtveli_core::model::{Step, WorkflowSpec};
    let Some(channel) = rt.state.selected else { panic!("a chat is open") };
    let spec = WorkflowSpec {
        name: "Two checks".into(),
        channel,
        trigger: None,
        steps: vec![Step::approve("Is the menu right?"), Step::approve("Are the prices right?")],
        enabled: true,
        start_at: None,
    };
    let mut ids = None;
    set(rt, |app| {
        let Ok(Outcome::WorkflowCreated(workflow)) = app.core.execute(Command::CreateWorkflow { spec }) else {
            panic!("workflow")
        };
        let Ok(Outcome::RunStarted(run)) = app.core.execute(Command::RunWorkflow { workflow, from_step: None }) else {
            panic!("run")
        };
        app.poll();
        ids = Some((workflow, run));
    });
    let Some(ids) = ids else { panic!("made") };
    ids
}

/// The step id the run waits at, as the core sets it.
fn waiting_at(rt: &Runtime<App>, workflow: rtveli_core::model::WorkflowId) -> rtveli_core::model::StepId {
    let Some(run) = rt.state.core.active_run(workflow) else { panic!("the run waits") };
    assert_ne!(run.step_id, rtveli_core::model::StepId::default());
    run.step_id
}

#[test]
fn every_approval_card_names_the_step_it_answers() {
    use rtveli_core::Need;
    let mut rt = preview(scenes::needs);
    let Some((workflow, run)) = rt.state.core.needs().into_iter().find_map(|n| match n {
        Need::Approval { workflow, run, .. } => Some((workflow, run)),
        _ => None,
    }) else {
        panic!("the scene waits on an approval")
    };
    let step = waiting_at(&rt, workflow);
    press(&mut rt, &format!("need-approval-{}-{}-reject", run.0, step.0));
    assert_eq!(rt.state.rejecting.as_ref().map(|(at, _)| *at), Some((run, step)), "Waiting on you");

    let mut rt = preview(scenes::approval);
    let workflow = rtveli_core::model::WorkflowId(1);
    let step = waiting_at(&rt, workflow);
    press(&mut rt, "reject-1");
    assert_eq!(rt.state.rejecting.as_ref().map(|(at, _)| *at), Some((rtveli_core::model::RunId(1), step)), "chat");

    let mut rt = canvas(scenes::workflow_waiting);
    let Some((run, ..)) = live_run(&rt) else { panic!("Release waits") };
    let Some(workflow) = rt.state.workflow_editor.workflow else { panic!("Release is open") };
    let step = waiting_at(&rt, workflow);
    press(&mut rt, &format!("canvas-reject-{}", run.0));
    assert_eq!(rt.state.rejecting.as_ref().map(|(at, _)| *at), Some((run, step)), "canvas");
}

#[test]
fn a_note_for_one_approval_doesnt_reach_the_next() {
    let mut rt = preview(scenes::approval);
    let (workflow, run) = two_approvals(&mut rt);
    let first = waiting_at(&rt, workflow);
    press(&mut rt, &format!("reject-{}", run.0));
    rt.key(rune::KeyEvent { key: rune::Key::Text("Not the old menu.".into()), mods: rune::Mods::default() });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.rejecting.as_ref().map(|(at, note)| (*at, note.text.as_str())),
        Some(((run, first), "Not the old menu."))
    );
    set(&mut rt, |app| {
        let answer = Command::AnswerApproval { run, step: Some(first), approve: true, note: None };
        assert!(app.core.execute(answer).is_ok());
    });
    assert_ne!(waiting_at(&rt, workflow), first, "on to the second ask");
    assert!(rt.state.rejecting.is_none(), "the note went with the first ask");
    assert_on_screen(&rt, &[&format!("approve-{}", run.0), &format!("reject-{}", run.0)]);
    assert!(rt.find(&format!("reject-note-{}", run.0)).is_none(), "the second ask shows no note");
}

#[test]
fn escape_on_the_canvas_keeps_a_note_it_doesnt_show() {
    let mut rt = preview(scenes::approval);
    let (workflow, first_run) = two_approvals(&mut rt);
    // The first run goes through, so it's a past one; the second waits.
    set(&mut rt, |app| {
        for _ in 0..2 {
            let answer = Command::AnswerApproval { run: first_run, step: None, approve: true, note: None };
            assert!(app.core.execute(answer).is_ok());
        }
    });
    let mut started = None;
    set(&mut rt, |app| {
        if let Ok(Outcome::RunStarted(run)) = app.core.execute(Command::RunWorkflow { workflow, from_step: None }) {
            started = Some(run);
        }
    });
    let Some(run) = started else { panic!("a second run") };
    press(&mut rt, &format!("reject-{}", run.0));
    rt.key(rune::KeyEvent { key: rune::Key::Text("Check the wine list.".into()), mods: rune::Mods::default() });
    rt.frame(1.0 / 60.0);
    set(&mut rt, |app| app.edit_workflow(workflow));
    press(&mut rt, &format!("workflow-run-{}", first_run.0));
    assert_eq!(rt.state.workflow_editor.selected_run, Some(first_run));
    key(&mut rt, rune::Key::Escape, false);
    assert_eq!(rt.state.workflow_editor.selected_run, None, "the past run stops showing");
    let note = rt.state.rejecting.as_ref().map(|((r, _), note)| (*r, note.text.clone()));
    assert_eq!(note, Some((run, "Check the wine list.".into())), "the note written in the chat stays");
}

#[test]
fn keys_on_a_cards_buttons_leave_the_step_alone() {
    let mut rt = canvas(scenes::workflow_waiting);
    let Some((run, ..)) = live_run(&rt) else { panic!("Release waits") };
    set(&mut rt, |app| app.select_card(crate::app::Node::Step(2)));
    let at = rt.state.workflow_editor.place(crate::app::Node::Step(2));
    let approve = format!("canvas-approve-{}", run.0);
    for _ in 0..120 {
        if focused(&rt).as_deref() == Some(approve.as_str()) {
            break;
        }
        key(&mut rt, rune::Key::Tab, false);
    }
    assert_eq!(focused(&rt).as_deref(), Some(approve.as_str()), "Tab reaches Approve");
    key(&mut rt, rune::Key::Backspace, false);
    key(&mut rt, rune::Key::Delete, false);
    key(&mut rt, rune::Key::Left, false);
    assert_eq!(rt.state.workflow_editor.steps.len(), 4, "the step is still there");
    assert_eq!(rt.state.workflow_editor.place(crate::app::Node::Step(2)), at, "and where it was");
    assert!(live_run(&rt).is_some_and(|(_, step, _)| step == 2), "nothing was answered");
}

#[test]
fn keys_on_the_canvas_controls_leave_the_step_alone() {
    let mut rt = canvas(scenes::workflow_past_run);
    let step = crate::app::Node::Step(1);
    for control in ["workflow-zoom-in", "palette-ask", "workflow-run-clear"] {
        set(&mut rt, |app| app.select_card(step));
        let at = rt.state.workflow_editor.place(step);
        for _ in 0..120 {
            if focused(&rt).as_deref() == Some(control) {
                break;
            }
            key(&mut rt, rune::Key::Tab, false);
        }
        assert_eq!(focused(&rt).as_deref(), Some(control), "Tab reaches {control}");
        key(&mut rt, rune::Key::Backspace, false);
        key(&mut rt, rune::Key::Delete, false);
        key(&mut rt, rune::Key::Right, false);
        assert_eq!(rt.state.workflow_editor.steps.len(), 3, "{control}: the step is still there");
        assert_eq!(rt.state.workflow_editor.place(step), at, "{control}: and where it was");
    }
    // On the card itself, the keys are the canvas's.
    press(&mut rt, "workflow-step-1");
    key(&mut rt, rune::Key::Delete, false);
    assert_eq!(rt.state.workflow_editor.steps.len(), 2);
}

#[test]
fn an_approval_is_answered_once() {
    use rtveli_core::model::{RunId, RunStatus, WorkflowId};
    let mut rt = preview(scenes::approval);
    let at = rt.state.approval_at(RunId(1), None);
    // Answered and not yet moved on (a server takes a moment): the buttons are off.
    set(&mut rt, |app| {
        app.answering.insert(at);
    });
    let off =
        |rt: &Runtime<App>, key: &str| rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.focusable);
    assert!(off(&rt, "approve-1") && off(&rt, "reject-1"), "both buttons are off");
    press(&mut rt, "approve-1");
    assert_eq!(rt.state.core.active_run(WorkflowId(1)).map(|r| r.status), Some(RunStatus::AwaitingApproval));
    set(&mut rt, |app| {
        app.answering.clear();
        // Two presses before the window draws again: one answer goes.
        app.answer_approval(at, true, None);
        app.answer_approval(at, true, None);
    });
    assert_eq!(rt.state.error, None);
    assert_eq!(rt.state.core.active_run(WorkflowId(1)).map(|r| (r.status, r.step)), Some((RunStatus::Running, 2)));
    // An answer to an approval that was already answered is refused, and says so.
    set(&mut rt, |app| app.answer_approval(at, true, None));
    assert_eq!(rt.state.error.as_deref(), Some("That approval was already answered."));
}

#[test]
fn a_rejected_approval_shows_its_note() {
    let rt = preview(scenes::approval_rejected);
    let note = rt.elements().into_iter().any(|e| e.key.as_deref().is_some_and(|k| k.ends_with("-note")));
    assert!(note, "the note shows under Rejected");
}

#[test]
fn delete_takes_a_selected_step_away_but_not_from_a_text_field() {
    let mut rt = canvas(scenes::workflow);
    press(&mut rt, "workflow-step-0");
    press(&mut rt, "step-text");
    key(&mut rt, rune::Key::Backspace, false);
    key(&mut rt, rune::Key::Delete, false);
    assert_eq!(rt.state.workflow_editor.steps.len(), 3, "the keys edited the text");
    press(&mut rt, "workflow-step-1");
    key(&mut rt, rune::Key::Delete, false);
    assert_eq!(rt.state.workflow_editor.steps.len(), 2);
}

#[test]
fn fit_keeps_the_cards_readable() {
    let rt = canvas(scenes::workflow_many);
    let zoom = rt.state.workflow_editor.camera.zoom;
    assert!(zoom >= 0.75, "40 steps scroll down rather than shrink: {zoom}");
    assert!(visible(&rt, "workflow-step-0"), "the first step shows at the top");
}

/// The workflow scene in a window too narrow for the panel beside the canvas.
fn narrow_canvas() -> Runtime<App> {
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    scenes::workflow(&mut app);
    let mut rt = Runtime::new(app, ui::view, (760.0, 560.0), Env::new(true, 2.0));
    rt.poll = Some(poll);
    rt.on_key = Some(crate::on_key);
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

/// A narrow window's very first frame already has the panel out of the way, rather than docked
/// for a frame until the pane's width is known.
#[test]
fn a_narrow_windows_first_frame_has_no_docked_panel() {
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    scenes::workflow(&mut app);
    let mut rt = Runtime::new(app, ui::view, (760.0, 560.0), Env::new(true, 2.0));
    rt.frame(0.0);
    assert!(rt.find("workflow-canvas").is_some());
    assert!(!visible(&rt, "workflow-panel"), "the first frame floats it, closed until wanted");
}

#[test]
fn the_narrow_panel_floats_open_on_a_selection_and_closes() {
    let mut rt = narrow_canvas();
    assert!(rt.state.workflow_editor.narrow());
    assert!(!visible(&rt, "workflow-panel"), "closed until wanted");
    assert!(rt.state.workflow_editor.camera.zoom >= 0.75);
    press(&mut rt, "workflow-step-0");
    assert!(visible(&rt, "workflow-inspector"));
    key(&mut rt, rune::Key::Escape, false);
    assert!(!visible(&rt, "workflow-panel"), "Escape closes it");
    assert_eq!(rt.state.pane, Pane::WorkflowEditor, "and leaves the editor open");
    press(&mut rt, "workflow-panel-toggle");
    assert!(visible(&rt, "workflow-name"));
    press(&mut rt, "workflow-panel-close");
    assert!(!visible(&rt, "workflow-panel"));
}

/// A run waiting at a card out of view says so in the canvas's corner; Show pans to the card,
/// at the same zoom, and selects it, and the pill goes once the card is in view.
#[test]
fn show_brings_a_waiting_card_out_of_view_into_view() {
    use crate::app::{Node, Selected};
    let mut rt = preview(scenes::workflow_waiting);
    let run = rt.state.shown_run().map(|(run, _)| run.clone());
    let Some(card) = run.and_then(|run| rt.state.run_card(&run)) else { panic!("the run waits at a card") };
    let shows = |editor: &crate::app::WorkflowEditor| {
        let camera = &editor.camera;
        editor.in_view_at(Node::Step(card), camera.offset, camera.zoom, camera.size)
    };
    assert!(shows(&rt.state.workflow_editor));
    assert!(rt.find("workflow-run-show").is_none(), "no pill while the card shows");
    set(&mut rt, |app| {
        let camera = &mut app.workflow_editor.camera;
        camera.moved = true;
        camera.offset = [camera.offset[0] - 2000.0, camera.offset[1]];
    });
    assert!(!shows(&rt.state.workflow_editor));
    let zoom = rt.state.workflow_editor.camera.zoom;
    press(&mut rt, "workflow-run-show");
    let editor = &rt.state.workflow_editor;
    assert!(shows(editor), "the card is in view");
    assert_eq!(editor.selected, Some(Selected::Card(Node::Step(card))), "and selected");
    assert_eq!(editor.camera.zoom, zoom, "at the same zoom");
    assert!(rt.find("workflow-run-show").is_none(), "the pill goes");
}

#[test]
fn approving_from_the_channel_moves_the_run_on() {
    use rtveli_core::model::RunStatus;
    let mut rt = preview(scenes::approval);
    let workflow = rtveli_core::model::WorkflowId(1);
    assert_eq!(rt.state.core.active_run(workflow).map(|r| r.status), Some(RunStatus::AwaitingApproval));
    press(&mut rt, "approve-1");
    // The next step went to Rusa's (preview) session.
    assert_eq!(rt.state.core.active_run(workflow).map(|r| (r.status, r.step)), Some((RunStatus::Running, 2)));
    assert!(rt.find("approve-1").is_none(), "the buttons go once answered");
}

/// A workflow's page lists its runs, and follows the latest as it moves on.
#[test]
fn a_workflows_past_runs_show_and_follow_the_latest() {
    use rtveli_core::model::{RunId, RunStatus, WorkflowId};
    let mut rt = preview(scenes::approval);
    set(&mut rt, |app| app.edit_workflow(WorkflowId(1)));
    assert_on_screen(&rt, &["workflow-runs", "workflow-run-1"]);
    assert_eq!(rt.state.workflow_editor.runs[0].status, RunStatus::AwaitingApproval);

    set(&mut rt, |app| {
        let _ = app.core.execute(Command::AnswerApproval { run: RunId(1), step: None, approve: false, note: None });
        app.poll();
    });
    assert_eq!(rt.state.workflow_editor.runs[0].status, RunStatus::Rejected, "the list followed");
    assert_on_screen(&rt, &["workflow-run-1"]);
}

#[test]
fn the_workflow_form_checks_the_time_and_saves_a_schedule() {
    use rtveli_core::model::Weekday;
    let mut rt = preview(scenes::workflow);
    press(&mut rt, "workflow-start-summary");
    assert_on_screen(&rt, &["workflow-start-panel", "workflow-when-schedule", "workflow-day-mon", "workflow-time"]);
    set(&mut rt, |app| app.workflow_editor.time = TextEdit::new("9 am"));
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error.as_deref(), Some("Enter the time like 09:00."));
    set(&mut rt, |app| app.workflow_editor.time = TextEdit::new("8:30"));
    press(&mut rt, "workflow-day-fri");
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    let schedule = rt.state.core.workflows()[0].spec.schedule().cloned().unwrap_or_else(|| panic!("no schedule"));
    assert_eq!((schedule.days, schedule.hour, schedule.minute), (vec![Weekday::Monday, Weekday::Friday], 8, 30));
}

#[test]
fn answering_a_permission_clears_the_card_and_notes_the_answer() {
    let mut rt = preview(scenes::permission);
    press(&mut rt, "perm-1-allow");
    let Some(channel) = rt.state.selected else { panic!("no channel open") };
    assert!(rt.state.core.permissions(channel).is_empty());
    assert!(rt.find("permission-1").is_none());
    let last = rt.state.core.messages(channel).last().map(|m| m.body.clone());
    assert_eq!(last, Some(MessageBody::Notice { text: "Allow once: Run `cargo test`".into() }));
}

#[test]
fn always_allow_saves_a_rule_that_settings_lists_and_removes() {
    let mut rt = preview(scenes::permission);
    let Some(channel) = rt.state.selected else { panic!("no channel open") };
    press(&mut rt, "perm-1-rule");
    assert!(rt.state.core.permissions(channel).is_empty(), "the waiting question is answered");
    let last = rt.state.core.messages(channel).last().map(|m| m.body.clone());
    assert_eq!(last, Some(MessageBody::Notice { text: "Allowed by your rule: Run `cargo test`".into() }));
    let rule = rt.state.core.rules()[0].clone();
    assert_eq!((rule.agent, rule.pattern.as_str(), rule.allow), (Some(AgentId(1)), "Run `cargo test`", true));

    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-tab-permissions");
    assert_on_screen(&rt, &[&format!("rule-{}", rule.id.0), "rule-pattern", "rule-allow"]);
    press(&mut rt, "rule-allow");
    assert!(rt.state.rule_form.error.as_deref().is_some_and(|e| e.starts_with("Write what the rule answers")));
    set(&mut rt, |app| app.rule_form.pattern = TextEdit::new("Run `rm*"));
    press(&mut rt, "rule-refuse");
    assert_eq!(rt.state.rule_form.error, None);
    assert_eq!(rt.state.core.rules().len(), 2);
    press(&mut rt, &format!("rule-remove-{}", rule.id.0));
    assert_eq!(rt.state.core.rules().len(), 2, "the first press only asks");
    press(&mut rt, &format!("rule-remove-{}", rule.id.0));
    let left: Vec<_> = rt.state.core.rules().iter().map(|r| (r.agent, r.allow)).collect();
    assert_eq!(left, [(None, false)]);
}

#[test]
fn the_sidebar_opens_channels_and_direct_messages() {
    let mut rt = preview(scenes::team);
    press(&mut rt, "agent-2");
    let open = rt.state.selected_channel().map(|c| (c.kind, c.name().to_string()));
    assert_eq!(open, Some((ChannelKind::Direct, "Dato".into())));
    press(&mut rt, "channel-3");
    assert_eq!(rt.state.selected_channel().map(|c| c.name()), Some("harvest"));
}

#[test]
fn the_agent_form_creates_an_agent_and_opens_its_direct_channel() {
    let dir = tempfile::tempdir().unwrap();
    let mut rt = preview(scenes::welcome);
    set(&mut rt, |app| {
        app.agent_editor.name = TextEdit::new("Eka");
        app.agent_editor.name_changed();
    });
    assert!(rt.state.agent_editor.folder.text.ends_with("Eka"), "the suggested folder follows the name");
    set(&mut rt, |app| app.set_folder(dir.path().join("eka")));
    press(&mut rt, "agent-save");

    assert_eq!(rt.state.pane, Pane::Chat);
    let open = rt.state.selected_channel().map(|c| (c.kind, c.name().to_string()));
    assert_eq!(open, Some((ChannelKind::Direct, "Eka".into())));
    assert_on_screen(&rt, &["agent-1", "hint", "composer"]);
}

/// Settings → Activity lists who decided what, filters by kind, and saves what it shows as CSV.
#[test]
fn the_activity_page_filters_and_saves_csv() {
    use rtveli_core::model::{ActivityKind, Role};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.invite("Keti", Role::Member).unwrap();
    let keti = core.people().unwrap()[0].id;
    core.remove_person(keti).unwrap();
    let mut rt = runtime(App::new(core));
    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-tab-activity");
    assert_on_screen(&rt, &["activity-filters", "activity-list", "activity-export", "activity-1", "activity-2"]);

    press(&mut rt, "activity-kind-removal");
    assert_eq!(rt.state.shown_activity().iter().map(|a| a.kind).collect::<Vec<_>>(), [ActivityKind::Removal]);
    assert!(rt.find("activity-1").is_none(), "the invite is filtered out");
    press(&mut rt, "activity-kind-merge");
    assert_on_screen(&rt, &["activity-list"]);
    assert!(rt.state.shown_activity().is_empty());
    press(&mut rt, "activity-kind-all");

    press(&mut rt, "activity-export");
    let asked = rt.file_dialog().map(|(kind, options)| (kind, options.file_name.clone()));
    assert_eq!(asked, Some((rune::FileDialogKind::Save, Some("rtveli-activity.csv".to_string()))));
    let path = dir.path().join("log.csv");
    set(&mut rt, |app| app.save_activity(&path));
    let csv = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[0], "at,who,kind,what");
    assert!(
        lines[1].ends_with(",You,invite,Invited Keti as a member") && lines[2].ends_with(",You,removal,Removed Keti"),
        "{csv}"
    );
    assert_on_screen(&rt, &["activity-saved"]);
}

#[test]
fn choose_opens_a_folder_picker() {
    let mut rt = preview(scenes::welcome);
    press(&mut rt, "agent-more");
    press(&mut rt, "agent-choose-folder");
    let asked = rt.file_dialog().map(|(kind, options)| (kind, options.title.clone()));
    assert_eq!(asked, Some((rune::FileDialogKind::Folder, "Choose the agent's folder".to_string())));
}

#[test]
fn an_ollama_agent_needs_a_model() {
    let mut rt = preview(scenes::welcome);
    set(&mut rt, |app| app.agent_editor.name = TextEdit::new("Llama"));
    press(&mut rt, "agent-model-button");
    press(&mut rt, "provider-ollama");
    press(&mut rt, "model-search");
    set(&mut rt, |app| {
        if let Some(picker) = &mut app.agent_editor.picker {
            picker.search = TextEdit::new("gemma4:e4b");
        }
    });
    press(&mut rt, "model-use");
    assert!(rt.state.agent_editor.picker.is_none(), "choosing closes the picker");
    set(&mut rt, |app| app.agent_editor.provider.model = TextEdit::new(""));
    press(&mut rt, "agent-save");
    assert_eq!(rt.state.agent_editor.error.as_deref(), Some("Enter the model to use, such as llama3.2."));
    set(&mut rt, |app| app.agent_editor.provider.model = TextEdit::new("gemma4:e4b"));
    press(&mut rt, "agent-save");
    assert_eq!(rt.state.core.agents()[0].spec.provider, Provider::Ollama { model: "gemma4:e4b".into() });
}

#[test]
fn the_picker_chooses_a_model_and_an_effort() {
    let mut rt = preview(scenes::model_picker);
    press(&mut rt, "model-0");
    assert!(rt.state.agent_editor.picker.is_none());
    assert_eq!(rt.state.agent_editor.provider.model.text, "opus");
    press(&mut rt, "agent-save");
    let rusa = rt.state.core.agent(AgentId(1)).map(|a| a.spec.clone()).unwrap_or_else(|| panic!("no Rusa"));
    assert_eq!(rusa.provider, Provider::ClaudeCode { model: Some("opus".into()) });
    assert_eq!(rusa.effort, Some(Effort::High));
    // Back to the default model; pressing outside the picker closes it.
    press(&mut rt, "edit-agent");
    press(&mut rt, "agent-model-button");
    press(&mut rt, "model-default");
    assert_eq!(rt.state.agent_editor.provider.model.text, "");
    press(&mut rt, "agent-model-button");
    // Anywhere outside the picker: the window's bottom-right corner.
    rt.pointer_down(SIZE.0 - 10.0, SIZE.1 - 10.0);
    rt.pointer_up(SIZE.0 - 10.0, SIZE.1 - 10.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.agent_editor.picker.is_none(), "pressing outside closes the picker");
}

#[test]
fn an_agent_gets_the_look_chosen_or_suggested() {
    let mut rt = preview(scenes::welcome);
    press(&mut rt, "template-1");
    assert_eq!(rt.state.agent_editor.name.text, "Reviewer");
    assert!(rt.state.agent_editor.folder.text.ends_with("Reviewer"));
    press(&mut rt, "template-2");
    assert_eq!(rt.state.agent_editor.name.text, "Writer", "a suggestion's name gives way to the next");
    press(&mut rt, "color-3");
    press(&mut rt, "shape-6");
    set(&mut rt, |app| app.set_folder(std::env::temp_dir().join("rtveli-ui-look").join("Writer")));
    press(&mut rt, "agent-save");
    let look = rt.state.core.agents()[0].spec.look;
    assert_eq!(look, Some(Look { shape: Shape::Gem, color: Swatch::Amber }));
}

#[test]
fn the_form_sets_a_model_and_a_fallback() {
    let mut rt = preview(scenes::agent_editor);
    press(&mut rt, "agent-more");
    assert_on_screen(&rt, &["agent-model-button", "agent-fallback-button", "agent-folder"]);
    set(&mut rt, |app| app.agent_editor.provider.model = TextEdit::new("haiku"));
    press(&mut rt, "agent-save");
    let rusa = rt.state.core.agent(AgentId(1)).map(|a| a.spec.clone()).unwrap_or_else(|| panic!("no Rusa"));
    assert_eq!(rusa.provider, Provider::ClaudeCode { model: Some("haiku".into()) });
    assert_eq!(rusa.fallback, Some(Provider::Codex { model: Some("gpt-6-luna".into()) }));
}

#[test]
fn an_openai_compatible_agent_asks_for_its_address_and_key_variable() {
    let mut rt = preview(scenes::welcome);
    set(&mut rt, |app| {
        app.agent_editor.name = TextEdit::new("Router");
        app.agent_editor.provider.kind = ProviderKind::OpenAi;
        app.agent_editor.provider.model = TextEdit::new("openai/gpt-x");
        app.agent_editor.provider.base_url = TextEdit::new("https://openrouter.ai/api/v1");
        app.agent_editor.provider.api_key_env = TextEdit::new("OPENROUTER_API_KEY");
    });
    assert_on_screen(&rt, &["agent-base-url", "agent-api-key-env"]);
    press(&mut rt, "agent-save");
    let provider = rt.state.core.agents().first().map(|a| a.spec.provider.clone());
    assert_eq!(
        provider,
        Some(Provider::OpenAi {
            base_url: "https://openrouter.ai/api/v1".into(),
            model: "openai/gpt-x".into(),
            api_key_env: Some("OPENROUTER_API_KEY".into()),
        })
    );
}

#[test]
fn the_form_shows_why_it_cannot_save() {
    let mut rt = preview(scenes::welcome);
    set(&mut rt, |app| app.agent_editor.name = TextEdit::new("two words"));
    press(&mut rt, "agent-save");
    assert_eq!(rt.state.pane, Pane::AgentEditor);
    assert!(rt.state.agent_editor.error.as_deref().is_some_and(|e| e.starts_with("Start the name with a letter")));
    assert_on_screen(&rt, &["agent-error"]);
}

#[test]
fn the_channel_form_creates_a_channel_with_the_chosen_agents() {
    let mut rt = preview(scenes::chat);
    press(&mut rt, "rail-new");
    press(&mut rt, "new-channel");
    set(&mut rt, |app| app.channel_editor.name = TextEdit::new("#review"));
    press(&mut rt, "member-2");
    press(&mut rt, "channel-save");
    let channel = rt.state.selected_channel().cloned().unwrap_or_else(|| panic!("no channel open"));
    assert_eq!(channel.kind, ChannelKind::Group);
    assert_eq!((channel.name(), channel.spec.members.as_slice()), ("review", [AgentId(2)].as_slice()));
}

#[test]
fn deleting_asks_first() {
    let mut rt = preview(scenes::agent_editor);
    press(&mut rt, "agent-delete");
    assert_eq!(rt.state.core.agents().len(), 2, "the first press only asks");
    press(&mut rt, "agent-confirm-delete");
    assert_eq!(rt.state.core.agents().len(), 1);

    let mut rt = preview(scenes::channel_editor);
    press(&mut rt, "channel-delete");
    press(&mut rt, "channel-confirm-delete");
    assert!(rt.state.core.channels().iter().all(|c| c.kind == ChannelKind::Direct));
}

#[test]
fn an_agents_finished_steps_fold_into_one_line_that_opens() {
    let mut rt = preview(scenes::team);
    assert!(rt.find("message-4").is_none(), "finished steps are folded");
    assert_on_screen(&rt, &["diff-2-0"]);
    press(&mut rt, "steps-toggle-2");
    assert_on_screen(&rt, &["message-2", "message-3", "message-4", "diff-2-0"]);
    press(&mut rt, "steps-toggle-2");
    assert!(rt.find("message-4").is_none());
}

#[test]
fn an_empty_channel_offers_its_agents() {
    let mut rt = preview(scenes::welcome);
    let rusa = add_agent(&mut rt.state, "Rusa", fake(), Path::new("/tmp/rtveli-ui"));
    set(&mut rt, |app| app.open_agent(rusa));
    press(&mut rt, &format!("start-{}", rusa.0));
    assert_eq!(rt.state.composer.text, "@Rusa ");
}

#[test]
fn the_rail_switches_the_list_and_shows_providers_and_settings() {
    let mut rt = preview(scenes::team);
    assert_on_screen(
        &rt,
        &["rail", "rail-new", "rail-chats", "rail-agents", "rail-tasks", "rail-workflows", "rail-settings"],
    );
    // Rusa runs on Claude Code and Dato on Codex: their providers sit on the rail.
    assert_on_screen(&rt, &["rail-provider-claude_code", "rail-provider-codex"]);
    assert!(rt.find("rail-provider-gemini").is_none(), "nobody runs on Gemini");
    assert_on_screen(&rt, &["channel-3", "agent-1"]);

    // Agents: every agent, not the chats.
    press(&mut rt, "rail-agents");
    assert_on_screen(&rt, &["roster-1", "roster-2"]);
    assert!(rt.find("channel-3").is_none());
    press(&mut rt, "roster-2");
    assert_eq!(rt.state.selected, rt.state.core.direct_channel(AgentId(2)), "an agent opens its direct messages");

    press(&mut rt, "rail-workflows");
    assert!(rt.find("channel-3").is_none() && rt.find("roster-1").is_none());
    press(&mut rt, "rail-provider-codex");
    assert_eq!(rt.state.pane, Pane::Settings);
    assert_on_screen(
        &rt,
        &["provider-row-claude_code", "provider-row-cline", "provider-row-custom", "provider-load-codex"],
    );
    press(&mut rt, "rail-chats");
    assert_eq!(rt.state.pane, Pane::Chat);
}

#[test]
fn a_rail_button_names_itself_beside_it_on_hover() {
    let mut rt = preview(scenes::chat);
    let Some(button) = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("rail-agents")).map(|e| e.rect)
    else {
        panic!("no `rail-agents` on screen")
    };
    let (x, y) = (button[0] + button[2] / 2.0, button[1] + button[3] / 2.0);
    rt.pointer_move(x, y);
    // Past the tooltip's delay.
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    let Some((words, [tx, ty, _, th])) = rt.help_tooltip() else { panic!("no tooltip after resting on the button") };
    assert_eq!(words, "Agents");
    // On a vertical rail it opens to the right, not over the button below.
    assert!(tx >= button[0] + button[2], "the tooltip starts right of the button ({tx} vs {button:?})");
    assert!(ty < y && ty + th > y, "the tooltip lines up with the button ({ty}+{th} around {y})");
}

#[test]
fn an_avatar_blinks_on_hover_without_rebuilding_the_view() {
    let mut rt = preview(scenes::agent_editor);
    // Debug builds re-run the view once after a live-only event to check it; that's not a rebuild.
    rt.check_live_only(false);
    rt.pointer_move(1.0, 700.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    take_no_news(&mut rt);
    let commits = rt.stats.commits;
    let (x, y) = at(&rt, "agent-avatar");
    rt.pointer_move(x, y);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.stats.commits, commits, "the blink moves only live values");
    assert!(visible(&rt, "agent-avatar"));
}

#[test]
fn only_the_avatar_under_the_pointer_blinks() {
    let mut rt = preview(scenes::team);
    rt.pointer_move(1.0, 700.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    // Rusa's first message: her 32-point avatar, the highest in the chat column. She shows twice
    // more at that size (her next message and her row in the list), and those mustn't blink.
    let mut faces: Vec<[f32; 4]> = rt
        .elements()
        .into_iter()
        .map(|e| e.rect)
        .filter(|r| {
            (r[2] - 32.0).abs() < 0.5 && (r[3] - 32.0).abs() < 0.5 && r[0] > 280.0 && r[0] < 700.0 && r[1] > 90.0
        })
        .collect();
    faces.sort_by(|a, b| a[1].total_cmp(&b[1]));
    let Some(&face) = faces.first() else { panic!("no avatar in the chat") };
    // A 32-point avatar's eyes: the pills whose offsets the blink moves.
    let blinking = |rt: &Runtime<App>| -> Vec<[f32; 4]> {
        rt.elements()
            .into_iter()
            .filter(|e| e.moving && (e.rect[2] - 32.0 * 0.085).abs() < 0.1 && (e.rect[3] - 32.0 * 0.2).abs() < 0.1)
            .map(|e| e.rect)
            .collect()
    };
    assert!(blinking(&rt).is_empty(), "no eyes move before the pointer arrives");
    rt.pointer_move(face[0] + 16.0, face[1] + 16.0);
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    let eyes = blinking(&rt);
    assert_eq!(eyes.len(), 4, "the hovered avatar's eyes close, both halves of both: {eyes:?}");
    for r in &eyes {
        let inside =
            r[0] >= face[0] && r[0] + r[2] <= face[0] + face[2] && r[1] >= face[1] && r[1] + r[3] <= face[1] + face[3];
        assert!(inside, "only the hovered avatar blinks: {r:?} is outside {face:?}");
    }
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert!(blinking(&rt).is_empty(), "and its eyes open again");
}

#[test]
fn a_press_on_an_avatar_reaches_its_row() {
    let mut rt = preview(scenes::chat);
    let Some(row) = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("agent-2")).map(|e| e.rect) else {
        panic!("no `agent-2` on screen")
    };
    let dato = rt.state.core.direct_channel(rtveli_core::model::AgentId(2));
    assert_ne!(rt.state.selected, dato, "Rusa's chat is open first");
    // The avatar sits at the row's left, before its name: the press lands on it, and blinks it.
    click(&mut rt, (row[0] + 20.0, row[1] + row[3] / 2.0));
    assert_eq!(rt.state.selected, dato, "pressing Dato's avatar opens his chat");
}

#[test]
fn the_side_panes_fold_away_and_come_back() {
    let mut rt = preview(scenes::chat);
    assert_on_screen(&rt, &["left", "sidebar", "right", "details", "details-agent", "edit-agent", "usage"]);
    // The list: its own button, then the one the header shows in its place, then ⇧⌘B.
    press(&mut rt, "toggle-left");
    assert!(rt.find("sidebar").is_none());
    press(&mut rt, "toggle-left");
    assert_on_screen(&rt, &["sidebar"]);
    chord(&mut rt, 'b', rune::Mods { cmd: true, shift: true, ..rune::Mods::default() });
    assert!(rt.find("sidebar").is_none());
    press(&mut rt, "rail-chats");
    assert_on_screen(&rt, &["sidebar"]);
    // The details: the header's button, and ⌥⌘I.
    press(&mut rt, "toggle-right");
    assert!(rt.find("details").is_none());
    chord(&mut rt, 'i', rune::Mods { cmd: true, alt: true, ..rune::Mods::default() });
    assert_on_screen(&rt, &["details"]);
    // Parts of the details fold.
    press(&mut rt, "details-memory-toggle");
    assert!(rt.find("agent-memory").is_none());
    press(&mut rt, "details-memory-toggle");
    assert_on_screen(&rt, &["agent-memory"]);
}

#[test]
fn dragging_a_pane_edge_resizes_it_and_far_enough_folds_it() {
    let mut rt = preview(scenes::chat);
    let (x, y) = rt.find("left-grip").unwrap_or_else(|| panic!("no grip"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 40.0, y);
    rt.pointer_up(x + 40.0, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.left.width(), 312.0);
    let (x, y) = rt.find("left-grip").unwrap_or_else(|| panic!("no grip"));
    rt.pointer_down(x, y);
    rt.pointer_move(x - 250.0, y);
    rt.pointer_up(x - 250.0, y);
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.left.is_open(), "dragged below half its narrowest, it folds away");
}

/// A pane's edge is a splitter a screen reader or the arrow keys can move too, and the width it
/// is left at is kept.
#[test]
fn a_pane_edge_steps_from_the_keyboard_and_a_screen_reader() {
    use rune::accesskit::{Action, ActionData};
    let mut rt = preview(scenes::chat);
    let start = rt.state.left.width();
    assert!(rt.accessibility_action("left-grip", Action::Increment, None));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.left.width(), start + 8.0, "an increment widens the list a step");
    assert!(rt.accessibility_action("left-grip", Action::SetValue, Some(ActionData::NumericValue(300.0))));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.left.width(), 300.0);
    assert_eq!(rt.state.prefs.left.as_ref().map(|p| p.width), Some(300.0), "the width is kept");

    assert!(rt.accessibility_action("left-grip", Action::Focus, None));
    rt.frame(1.0 / 60.0);
    assert_eq!(focused(&rt).as_deref(), Some("left-grip"));
    key(&mut rt, rune::Key::Left, false);
    assert_eq!(rt.state.left.width(), 292.0, "Left narrows it");
    key(&mut rt, rune::Key::Right, false);
    key(&mut rt, rune::Key::Right, false);
    assert_eq!(rt.state.left.width(), 308.0, "Right widens it");

    // The details sit to the right of their edge: the arrows move the edge, so Left widens them,
    // while a screen reader's increment still means wider.
    let start = rt.state.right.width();
    assert!(rt.accessibility_action("right-grip", Action::Focus, None));
    rt.frame(1.0 / 60.0);
    assert_eq!(focused(&rt).as_deref(), Some("right-grip"));
    key(&mut rt, rune::Key::Left, false);
    assert_eq!(rt.state.right.width(), start + 8.0, "Left moves the edge left, widening the details");
    key(&mut rt, rune::Key::Right, false);
    assert_eq!(rt.state.right.width(), start, "Right moves it back");
    assert!(rt.accessibility_action("right-grip", Action::Increment, None));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.right.width(), start + 8.0, "an increment widens the details");
}

/// The chat list is one Tab stop: the arrows, Home, End and a name's first letter move along it
/// without opening anything, and Return opens the chat focused.
#[test]
fn the_chat_list_moves_on_its_keys_and_opens_on_return() {
    use crate::app::ChatRef;
    let mut rt = preview(scenes::team);
    let chats = rt.state.chat_order();
    let row_key = |chat: &ChatRef| match chat {
        ChatRef::Channel(id) => format!("channel-{}", id.0),
        ChatRef::Agent(id) => format!("agent-{}", id.0),
    };
    let keys: Vec<String> = chats.iter().map(row_key).collect();
    assert!(keys.len() >= 3, "the team has a few chats: {keys:?}");
    let open = rt.state.selected;
    for _ in 0..80 {
        if focused(&rt).is_some_and(|k| keys.contains(&k)) {
            break;
        }
        key(&mut rt, rune::Key::Tab, false);
    }
    let Some(first) = focused(&rt).filter(|k| keys.contains(k)) else { panic!("Tab reaches the list") };
    assert!(rt.find(&first).is_some());

    key(&mut rt, rune::Key::Home, false);
    assert_eq!(focused(&rt).as_ref(), keys.first());
    key(&mut rt, rune::Key::Down, false);
    assert_eq!(focused(&rt).as_ref(), keys.get(1));
    assert_eq!(rt.state.selected, open, "moving along the list opens nothing");
    key(&mut rt, rune::Key::End, false);
    assert_eq!(focused(&rt).as_ref(), keys.last());
    assert_eq!(rt.state.selected, open);

    // Typing a name's first letter goes to it.
    let name = |chat: &ChatRef| match chat {
        ChatRef::Channel(id) => rt.state.core.channel(*id).map(|c| c.name().to_lowercase()),
        ChatRef::Agent(id) => rt.state.core.agent(*id).map(|a| a.name().to_lowercase()),
    };
    let names: Vec<String> = chats.iter().map(|c| name(c).unwrap_or_default()).collect();
    let channels: Vec<_> = chats
        .iter()
        .map(|chat| match chat {
            ChatRef::Channel(id) => Some(*id),
            ChatRef::Agent(id) => rt.state.core.direct_channel(*id),
        })
        .collect();
    let initial = |n: &String| n.chars().next();
    let Some(target) = (0..names.len() - 1)
        .find(|&i| channels[i] != open && names.iter().filter(|n| initial(n) == initial(&names[i])).count() == 1)
    else {
        panic!("a chat whose name starts with a letter of its own: {names:?}")
    };
    let letter = initial(&names[target]).map(String::from).unwrap_or_default();
    key(&mut rt, rune::Key::Text(letter), false);
    assert_eq!(focused(&rt).as_ref(), keys.get(target), "typing {:?} goes to it", names[target]);
    assert_eq!(rt.state.selected, open);

    key(&mut rt, rune::Key::Enter, false);
    assert_eq!(rt.state.selected, channels[target], "Return opens it");
}

/// What's being written stays with its chat: another chat starts empty, the list says a draft
/// waits, and coming back brings the words back.
#[test]
fn a_message_being_written_waits_in_its_chat() {
    let said = |rt: &Runtime<App>, words: &str| rt.elements().into_iter().any(|e| e.text.as_deref() == Some(words));
    let mut rt = preview(scenes::team);
    let dato = rt.state.core.direct_channel(AgentId(2)).unwrap();
    press(&mut rt, "channel-3");
    set(&mut rt, |app| app.composer = TextEdit::new("Ship it\n\non   Friday"));
    press(&mut rt, "agent-2");
    assert_eq!(rt.state.composer.text, "", "another chat starts with an empty box");
    assert!(visible(&rt, "draft-3") && said(&rt, "Draft:"), "the list marks what waits in #harvest");
    assert!(said(&rt, "Ship it on Friday"), "on one line");

    set(&mut rt, |app| app.composer = TextEdit::new("Review it first"));
    press(&mut rt, "channel-3");
    assert_eq!(rt.state.composer.text, "Ship it\n\non   Friday");
    assert!(visible(&rt, &format!("draft-{}", dato.0)) && said(&rt, "Review it first"), "and what waits with Dato");
    assert!(rt.find("draft-3").is_none(), "the open chat's words are in its box, not in the list");

    // Emptied, nothing waits.
    set(&mut rt, |app| app.composer = TextEdit::new(""));
    press(&mut rt, "agent-2");
    assert_eq!(rt.state.composer.text, "Review it first");
    assert!(rt.state.drafts.is_empty());
}

/// A reply with nothing written yet, or files alone, still show as a draft.
#[test]
fn a_draft_of_files_or_a_reply_says_so_in_the_list() {
    let said = |rt: &Runtime<App>, words: &str| rt.elements().into_iter().any(|e| e.text.as_deref() == Some(words));
    let mut rt = preview(scenes::drafts);
    assert!(said(&rt, "deposit-rules.md, booking-form.png"), "every file's name");
    let harvest = rt.state.core.channels().iter().find(|c| c.name() == "harvest").map(|c| c.id).unwrap();
    let last = rt.state.core.messages(harvest).last().unwrap().id;
    press(&mut rt, "channel-3");
    set(&mut rt, |app| {
        app.composer = TextEdit::new("");
        app.reply_to(last);
    });
    press(&mut rt, "agent-1");
    assert!(visible(&rt, "draft-3") && said(&rt, "Replying to Dato"));
}

/// Pinning from a row's menu puts the chat first, with a pin and a line under the pins, and ⌘1
/// opens it; unpinning puts it back where activity has it.
#[test]
fn a_pinned_chat_comes_first_and_cmd_1_opens_it() {
    use crate::app::ChatRef;
    let mut rt = preview(scenes::team);
    let before = rt.state.chat_order();
    let dato = rt.state.core.direct_channel(AgentId(2)).unwrap();
    assert_ne!(before.first(), Some(&ChatRef::Agent(AgentId(2))));
    assert!(rt.find("sidebar-pinned-end").is_none());

    right_click(&mut rt, "agent-2");
    pick(&mut rt, "Pin chat");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.core.pinned(), &[dato]);
    assert_eq!(rt.state.chat_order().first(), Some(&ChatRef::Agent(AgentId(2))));
    assert_on_screen(&rt, &[&format!("pinned-{}", dato.0), "sidebar-pinned-end"]);
    let label = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("agent-2")).and_then(|e| e.label);
    assert_eq!(label.as_deref(), Some("Dato, pinned"));
    let (pin, row) = (rt.find(&format!("pinned-{}", dato.0)).unwrap(), rt.find("channel-3").unwrap());
    assert!(pin.1 < row.1, "the pinned row is above the rest");

    key(&mut rt, rune::Key::Command('1'), true);
    assert_eq!(rt.state.selected, Some(dato), "⌘1 opens the first pin");

    right_click(&mut rt, "agent-2");
    pick(&mut rt, "Unpin chat");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.core.pinned().is_empty());
    assert_eq!(rt.state.chat_order(), before, "back in its place");
    assert!(rt.find("sidebar-pinned-end").is_none() && rt.find(&format!("pinned-{}", dato.0)).is_none());
}

/// The details' ⋯ menu pins the open chat, and a channel's row menu unpins it.
#[test]
fn the_open_chat_is_pinned_from_the_details_menu() {
    let mut rt = preview(scenes::team);
    press(&mut rt, "channel-3");
    press(&mut rt, "details-more");
    press(&mut rt, "details-pin");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.is_pinned(ChannelId(3)) && !rt.state.details_menu, "pinned, and the menu closed");
    right_click(&mut rt, "channel-3");
    pick(&mut rt, "Unpin");
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.is_pinned(ChannelId(3)));
}

/// Drafts are kept in the data folder: what was written in a chat is there after a restart, the
/// open chat's words in its box, and a message sent is no draft any more, in the file too.
#[test]
fn a_draft_survives_a_restart_and_sending_clears_it() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let data = dir.path().join("data");
    let open = || {
        let core = Core::open(&db, Arc::new(|| {})).unwrap_or_else(|e| panic!("open: {e}"));
        runtime(App::with(Box::new(core), Some(Places::new(data.clone(), false))))
    };
    let kept = || Places::new(data.clone(), false).drafts("local");

    let mut rt = open();
    let rusa = add_agent(&mut rt.state, "Rusa", fake(), dir.path());
    let dato = add_agent(&mut rt.state, "Dato", fake(), dir.path());
    let (rusa_chat, dato_chat) =
        (rt.state.core.direct_channel(rusa).unwrap(), rt.state.core.direct_channel(dato).unwrap());
    press(&mut rt, &format!("agent-{}", rusa.0));
    set(&mut rt, |app| app.composer = TextEdit::new("hello from the window"));
    press(&mut rt, &format!("agent-{}", dato.0));
    assert_eq!(kept().get(&rusa_chat).map(|d| d.text.as_str()), Some("hello from the window"), "kept on switching");

    // Typing in the open chat is kept once it stops for a moment.
    set(&mut rt, |app| app.composer = TextEdit::new("Review it first"));
    assert!(!kept().contains_key(&dato_chat), "not on every key");
    rt.frame(2.5);
    rt.frame(1.0 / 60.0);
    assert_eq!(kept().get(&dato_chat).map(|d| d.text.as_str()), Some("Review it first"));
    drop(rt);

    let mut rt = open();
    assert_eq!(rt.state.selected, Some(rusa_chat), "the first chat opens");
    assert_eq!(rt.state.composer.text, "hello from the window", "with its words in the box");
    assert_on_screen(&rt, &[&format!("draft-{}", dato_chat.0)]);

    press(&mut rt, "send");
    assert!(rt.state.composer.text.is_empty(), "not sent: {:?}", rt.state.error);
    assert!(!kept().contains_key(&rusa_chat), "sent, it's gone from the file");
    assert!(kept().contains_key(&dato_chat), "the other chat's stays");
    pump(&mut rt, Duration::from_secs(10), |app| !app.core.any_busy());
    drop(rt);

    // A file that can't be read starts the window without drafts.
    std::fs::write(data.join("drafts.json"), "{ not json").unwrap();
    let rt = open();
    assert!(rt.state.drafts.is_empty() && rt.state.composer.text.is_empty());
}

/// Leaving a form that changed takes two tries, by any way out; one that didn't change, or was
/// saved, just closes.
#[test]
fn leaving_a_changed_form_asks_first() {
    let mut rt = preview(scenes::channel_editor);
    press(&mut rt, "channel-cancel");
    assert_eq!(rt.state.pane, Pane::Chat, "nothing changed, nothing to ask");

    let mut rt = preview(scenes::channel_editor);
    set(&mut rt, |app| app.channel_editor.topic = TextEdit::new("Ship v3"));
    press(&mut rt, "channel-cancel");
    assert_eq!(rt.state.pane, Pane::ChannelEditor, "the first try only asks");
    assert_on_screen(&rt, &["unsaved", "unsaved-keep", "unsaved-discard"]);
    press(&mut rt, "unsaved-keep");
    assert!(rt.find("unsaved").is_none());
    assert_eq!(rt.state.channel_editor.topic.text, "Ship v3", "the words are still there");

    // Another way out asks too; the same way again discards.
    press(&mut rt, "agent-2");
    assert_eq!(rt.state.pane, Pane::ChannelEditor);
    assert_on_screen(&rt, &["unsaved"]);
    press(&mut rt, "agent-2");
    assert_eq!(rt.state.pane, Pane::Chat);
    assert_eq!(rt.state.selected_channel().map(|c| c.name()), Some("Dato"));
    assert!(rt.find("unsaved").is_none());

    // Changing it more after being asked is asked about again.
    let mut rt = preview(scenes::agent_editor);
    set(&mut rt, |app| app.agent_editor.instructions = TextEdit::new("You fix failing tests."));
    press(&mut rt, "rail-settings");
    set(&mut rt, |app| app.agent_editor.instructions = TextEdit::new("You fix failing tests, fast."));
    press(&mut rt, "rail-settings");
    assert_eq!(rt.state.pane, Pane::AgentEditor);
    press(&mut rt, "unsaved-discard");
    assert_eq!(rt.state.pane, Pane::Chat);

    // Saving isn't leaving.
    let mut rt = preview(scenes::channel_editor);
    set(&mut rt, |app| app.channel_editor.topic = TextEdit::new("Ship v3"));
    press(&mut rt, "channel-save");
    assert_eq!(rt.state.pane, Pane::Chat);
    assert_eq!(rt.state.selected_channel().map(|c| c.spec.topic.as_str()), Some("Ship v3"));
}

#[test]
fn the_details_float_over_the_chat_in_a_narrow_window() {
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    scenes::chat(&mut app);
    let mut rt = Runtime::new(app, ui::view, (900.0, 700.0), Env::new(true, 2.0));
    rt.on_key = Some(crate::on_key);
    rt.frame(0.0);
    rt.frame(0.0);
    assert!(rt.state.is_narrow() && rt.find("details").is_none(), "narrow windows start without them");
    press(&mut rt, "toggle-right");
    assert_on_screen(&rt, &["details"]);
    assert!(rt.state.right.is_open(), "the wide-window choice stays");
    key(&mut rt, rune::Key::Escape, false);
    assert!(rt.find("details").is_none(), "Escape puts them away");
}

#[test]
fn a_group_channel_lists_its_members_in_the_details() {
    let mut rt = preview(scenes::team);
    assert_on_screen(&rt, &["details-channel", "members", "member-1", "member-2", "edit-channel"]);
    press(&mut rt, "member-2");
    assert_eq!(rt.state.selected, rt.state.core.direct_channel(AgentId(2)));
}

/// The tool call `call_id` in the open chat.
fn call(rt: &Runtime<App>, call_id: &str) -> rtveli_core::model::MessageId {
    let channel = rt.state.selected.unwrap_or_else(|| panic!("no chat open"));
    rt.state
        .core
        .messages(channel)
        .iter()
        .find(|m| matches!(&m.body, rtveli_core::model::MessageBody::Tool(c) if c.call_id == call_id))
        .map(|m| m.id)
        .unwrap_or_else(|| panic!("no call {call_id}"))
}

#[test]
fn a_step_opens_to_what_it_ran_and_printed_and_a_failed_one_starts_open() {
    let mut rt = preview(scenes::chat);
    let (failed, passed) = (call(&rt, "t1"), call(&rt, "t3"));
    press(&mut rt, &format!("steps-toggle-{}", failed.0));
    assert_on_screen(&rt, &[&format!("step-input-{}", failed.0), &format!("step-output-{}", failed.0)]);
    assert!(rt.find(&format!("step-output-{}", passed.0)).is_none(), "a step that went fine stays shut");
    press(&mut rt, &format!("step-{}", passed.0));
    assert_on_screen(&rt, &[&format!("step-output-{}", passed.0)]);
    press(&mut rt, &format!("step-{}", failed.0));
    assert!(rt.find(&format!("step-output-{}", failed.0)).is_none());
}

#[test]
fn a_reply_offers_copy_quote_and_ask_again_under_the_pointer() {
    let mut rt = preview(scenes::chat);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let turn = call(&rt, "t1");
    assert!(rt.find(&format!("actions-{}", turn.0)).is_none(), "hidden until the pointer comes");
    let (x, y) = rt.find(&format!("said-{}", turn.0)).unwrap_or_else(|| panic!("no turn"));
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert_on_screen(&rt, &[&format!("copy-{}", turn.0), &format!("quote-{}", turn.0), &format!("retry-{}", turn.0)]);
    press(&mut rt, &format!("copy-{}", turn.0));
    let copied = clipboard.text().map(|t| t.to_string()).unwrap_or_default();
    assert!(copied.starts_with("Fixed. The booking check used `<`"), "{copied}");
    press(&mut rt, &format!("quote-{}", turn.0));
    assert!(rt.state.composer.text.starts_with("> Fixed."), "{}", rt.state.composer.text);

    let channel = rt.state.selected.unwrap_or_else(|| panic!("no chat"));
    let before = rt.state.core.messages(channel).len();
    set(&mut rt, |app| app.composer = TextEdit::new(""));
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    press(&mut rt, &format!("retry-{}", turn.0));
    let asked = rt.state.core.messages(channel)[before..].iter().find_map(|m| m.body.text().map(String::from));
    assert_eq!(asked.as_deref(), Some("The booking test fails. Can you fix it?"), "asked again");
}

/// Reply under the pointer: the message box says what it answers, Esc lets go, and once sent the
/// reply shows a quote that goes back to the original.
#[test]
fn a_reply_shows_what_it_answers_and_goes_back_to_it() {
    use rtveli_core::model::Reply;
    let mut rt = preview(scenes::chat);
    let turn = call(&rt, "t1");
    let channel = rt.state.selected.unwrap_or_else(|| panic!("no chat"));
    let (x, y) = rt.find(&format!("said-{}", turn.0)).unwrap_or_else(|| panic!("no turn"));
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    press(&mut rt, &format!("reply-{}", turn.0));
    let answered = rt.state.replying.as_ref().map(|r| (r.author.clone(), r.text.starts_with("Fixed.")));
    assert_eq!(answered, Some(("Rusa".to_string(), true)));
    assert_on_screen(&rt, &["replying", "replying-cancel"]);
    key(&mut rt, rune::Key::Escape, false);
    assert!(rt.state.replying.is_none() && rt.find("replying").is_none(), "Esc lets go of the reply");

    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    press(&mut rt, &format!("reply-{}", turn.0));
    let original = rt.state.replying.as_ref().map(|r| r.message).unwrap_or_else(|| panic!("not replying"));
    set(&mut rt, |app| app.composer = TextEdit::new("Why `>=`?"));
    press(&mut rt, "send");
    assert!(rt.state.replying.is_none(), "sent, the box is free again");
    let sent = rt.state.core.messages(channel).iter().rfind(|m| m.author.is_person()).cloned().unwrap();
    let MessageBody::User { reply_to: Some(Reply { message, .. }), .. } = &sent.body else { panic!("not a reply") };
    assert_eq!(*message, original);
    let quote = format!("quote-of-{}", sent.id.0);
    assert_on_screen(&rt, &[quote.as_str()]);
    press(&mut rt, &quote);
    assert_eq!(rt.state.highlight, Some(original), "the original is marked");
}

/// Edit your message in place: Escape lets go, Save changes it and marks it edited.
#[test]
fn your_message_is_edited_in_place() {
    let mut rt = preview(scenes::chat);
    let channel = rt.state.selected.unwrap_or_else(|| panic!("no chat"));
    let mine = rt.state.core.messages(channel).iter().find(|m| m.author.is_person()).map(|m| m.id).unwrap();
    let hover = |rt: &mut Runtime<App>| {
        let (x, y) = rt.find(&format!("said-{}", mine.0)).unwrap_or_else(|| panic!("no message"));
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
    };
    hover(&mut rt);
    press(&mut rt, &format!("edit-{}", mine.0));
    assert_on_screen(&rt, &["edit-box", "edit-text", "edit-save", "edit-cancel"]);
    assert_eq!(
        rt.state.editing.as_ref().map(|(_, f)| f.text.clone()).as_deref(),
        Some("The booking test fails. Can you fix it?")
    );
    key(&mut rt, rune::Key::Escape, false);
    assert!(rt.state.editing.is_none() && rt.find("edit-box").is_none(), "Escape lets go");

    hover(&mut rt);
    press(&mut rt, &format!("edit-{}", mine.0));
    set(&mut rt, |app| app.editing.as_mut().unwrap().1 = TextEdit::new("The sign-out test fails. Can you fix it?"));
    press(&mut rt, "edit-save");
    assert!(rt.state.editing.is_none(), "{:?}", rt.state.error);
    let body = rt.state.core.messages(channel).iter().find(|m| m.id == mine).unwrap().body.clone();
    assert_eq!(body.text(), Some("The sign-out test fails. Can you fix it?"));
    let time = format!("time-{}", mine.0);
    assert_on_screen(&rt, &[time.as_str()]);
    let shown = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(time.as_str())).and_then(|e| e.text);
    assert!(shown.as_deref().is_some_and(|t| t.starts_with("edited · ")), "{shown:?}");
}

#[test]
fn a_right_click_opens_the_same_actions() {
    let mut rt = preview(scenes::chat);
    let turn = call(&rt, "t1");
    let (x, y) = rt.find(&format!("said-{}", turn.0)).unwrap_or_else(|| panic!("no turn"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.menu.as_ref().and_then(|m| m.said()).map(|s| s.anchor), Some(turn));
    assert!(rt.state.menu.as_ref().and_then(|m| m.said()).is_some_and(|s| s.retry.is_some()));
}

/// A right-click on `key`, then a frame for its menu to open.
fn right_click(rt: &mut Runtime<App>, key: &str) {
    let Some((x, y)) = rt.find(key) else { panic!("no `{key}` on screen") };
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
}

/// Press the menu item that says `words`.
fn pick(rt: &mut Runtime<App>, words: &str) {
    let item = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && (e.label.as_deref() == Some(words) || e.text.as_deref() == Some(words)))
        .unwrap_or_else(|| panic!("no item says {words:?}"));
    let (x, y) = (item.rect[0] + item.rect[2] / 2.0, item.rect[1] + item.rect[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

/// A chat in the list has a menu: Mark as read clears what's unread without opening it.
#[test]
fn a_chat_in_the_list_is_marked_read_from_its_menu() {
    use crate::app::MenuTarget;
    let mut rt = preview(scenes::team);
    let news =
        rt.state.core.channels().iter().map(|c| c.id).find(|&c| rt.state.core.unread(c) > 0).expect("a chat with news");
    right_click(&mut rt, &format!("channel-{}", news.0));
    assert_eq!(rt.state.menu.as_ref().map(|m| m.target.clone()), Some(MenuTarget::Chat(news)));
    pick(&mut rt, "Mark as read");
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.core.unread(news), 0, "read from the menu");
}

/// A provider on the rail has a menu: Check sign-in checks it.
#[test]
fn a_provider_is_checked_from_its_menu() {
    use crate::app::MenuTarget;
    let mut rt = preview(scenes::chat);
    let key = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .find(|k| k.starts_with("rail-provider-"))
        .expect("a provider on the rail");
    right_click(&mut rt, &key);
    assert!(matches!(rt.state.menu.as_ref().map(|m| &m.target), Some(MenuTarget::Provider(_))));
    pick(&mut rt, "Provider settings");
    assert_eq!(rt.state.pane, Pane::Settings);
    assert!(rt.state.menu.is_none(), "choosing closes the menu");
}

/// The Marketplace adds an app's MCP server to the agents chosen, once; a skill, once; and
/// starts an agent from a ready-made one.
#[test]
fn the_marketplace_adds_apps_skills_and_agents() {
    use crate::app::MarketTab;
    let mut rt = preview(scenes::team);
    press(&mut rt, "rail-market");
    assert_eq!(rt.state.pane, Pane::Market);
    let rusa = rt.state.core.agents()[0].id;
    let servers = |rt: &Runtime<App>| rt.state.core.agent(rusa).map_or(0, |a| a.spec.mcp_servers.len());
    let before = servers(&rt);
    press(&mut rt, "market-install-github");
    press(&mut rt, &format!("market-agent-github-{}", rusa.0));
    press(&mut rt, "market-add-github");
    assert_eq!(servers(&rt), before + 1, "GitHub is added to Rusa");
    assert_eq!(rt.state.agents_with_app("github"), vec![rusa]);
    set(&mut rt, |app| {
        app.toggle_market_app("github");
        app.toggle_market_agent(rusa);
        app.add_app("github");
    });
    assert_eq!(servers(&rt), before + 1, "not twice");

    press(&mut rt, "market-tab/segment2");
    assert_eq!(rt.state.market.tab, MarketTab::Skills);
    let skills = rt.state.core.skills().len();
    press(&mut rt, "market-install-changelog");
    assert_eq!(rt.state.core.skills().len(), skills + 1);
    set(&mut rt, |app| app.add_skill("changelog"));
    assert_eq!(rt.state.core.skills().len(), skills + 1, "not twice");

    press(&mut rt, "market-tab/segment1");
    press(&mut rt, "market-install-planner");
    assert_eq!(rt.state.pane, Pane::AgentEditor);
    assert_eq!(rt.state.agent_editor.name.text, "Planner");
}

/// An app with a mark shows it on its tile on the Marketplace, rather than its initial.
#[test]
fn the_marketplace_shows_an_apps_logo() {
    let mut rt = preview(scenes::team);
    press(&mut rt, "rail-market");
    assert_on_screen(&rt, &["market-logo-github", "market-logo-filesystem", "market-logo-playwright"]);
    assert!(rt.find("market-initial-github").is_none(), "GitHub has a mark, not a letter");
}

/// The rail's ? opens Help: the shortcuts, the documentation, reporting a problem, and What's new.
#[test]
fn help_opens_from_the_rail() {
    let mut rt = preview(scenes::chat);
    press(&mut rt, "rail-help");
    assert_on_screen(&rt, &["help-shortcuts", "help-docs", "help-report", "help-whats-new"]);
    press(&mut rt, "help-whats-new");
    assert_on_screen(&rt, &["whats-new-dialog"]);
    assert!(!rt.state.help_menu);
    key(&mut rt, rune::Key::Escape, false);
    assert!(!rt.state.whats_new, "Escape closes it");
    press(&mut rt, "rail-help");
    press(&mut rt, "help-shortcuts");
    assert!(rt.state.shortcuts);
    assert!(crate::app::help::issue_url().contains("body=Rtveli%20"), "{}", crate::app::help::issue_url());
}

#[test]
fn up_brings_back_your_last_message_and_escape_stops_the_agents() {
    let mut rt = preview(scenes::chat);
    key(&mut rt, rune::Key::Up, false);
    assert_eq!(rt.state.composer.text, "The booking test fails. Can you fix it?");
    let mut rt = preview(scenes::permission);
    let channel = rt.state.selected.unwrap_or_else(|| panic!("no chat"));
    assert!(!rt.state.core.busy(channel).is_empty(), "Rusa is working");
    assert!(!rt.state.core.permissions(channel).is_empty(), "Rusa asks");
    key(&mut rt, rune::Key::Escape, false);
    assert!(rt.state.core.permissions(channel).is_empty(), "stopping the turn dismissed its question");
}

#[test]
fn pasted_files_are_attached() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("trace.txt");
    std::fs::write(&file, "panic at session.rs:42").unwrap();
    let mut rt = preview(scenes::chat);
    rt.paste_content(rune::ClipboardContent::new("").with_files([file]));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.attaching.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["trace.txt"]);
}

#[test]
fn links_open_and_names_go_to_their_agents() {
    use crate::ui::message::link_mentions;
    let agents = [("Rusa".to_string(), AgentId(1)), ("Dato".to_string(), AgentId(2))];
    assert_eq!(link_mentions("ask @Dato, not @Lin", &agents), "ask [@Dato](rtveli://agent/2), not @Lin");
    assert_eq!(link_mentions("`@Rusa` and\n```\n@Rusa\n```\n", &agents), "`@Rusa` and\n```\n@Rusa\n```\n");
    assert_eq!(link_mentions("mail me@Rusa.com", &agents), "mail me@Rusa.com");

    let mut rt = preview(scenes::chat);
    set(&mut rt, |app| {
        let mut tx = rune::Tx::default();
        app.open_link("rtveli://agent/2", &mut tx);
    });
    assert_eq!(rt.state.selected, rt.state.core.direct_channel(AgentId(2)));
}

/// What the panel told the pages once: each tab's address, whether something covers them, and
/// what they were asked to do.
type Synced = (Vec<String>, bool, Vec<crate::app::browser::PageCommand>);

/// Stands in for the system's web views: what the panel asked of them, and what pages say back.
/// Agents' scripts get `scripts`' answers in turn, as a web view hands them over (JSON-encoded
/// JSON text); with none left, they wait.
#[derive(Default)]
struct FakePages {
    log: std::rc::Rc<std::cell::RefCell<Vec<Synced>>>,
    say: std::rc::Rc<std::cell::RefCell<Vec<crate::app::PageEvent>>>,
    scripts: std::rc::Rc<std::cell::RefCell<std::collections::VecDeque<serde_json::Value>>>,
    ran: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
}

impl crate::app::Pages for FakePages {
    fn sync(&mut self, browser: &mut crate::app::Browser, covered: bool) -> Vec<crate::app::PageEvent> {
        let commands = browser.commands.drain(..).map(|(_, c)| c).collect();
        let urls = browser.tabs.iter().map(|t| t.url.clone()).collect();
        self.log.borrow_mut().push((urls, covered, commands));
        let mut events = std::mem::take(&mut *self.say.borrow_mut());
        let now = Instant::now();
        let mut waiting = Vec::new();
        for job in std::mem::take(&mut browser.jobs) {
            let ready = job.not_before.is_none_or(|at| now >= at);
            let answer = if ready { self.scripts.borrow_mut().pop_front() } else { None };
            match answer {
                Some(answer) => {
                    self.ran.borrow_mut().push(job.script.clone());
                    let wrapped = serde_json::Value::String(answer.to_string()).to_string();
                    events.push(crate::app::PageEvent::Answer { job: job.id, result: Ok(wrapped) });
                }
                None => waiting.push(job),
            }
        }
        browser.jobs = waiting;
        events
    }
}

#[test]
fn an_agent_opens_reads_and_clicks_through_a_page_in_its_own_tab() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    let mut app = App::new(core);
    let rusa = add_agent(&mut app, "Rusa", fake(), dir.path());
    let mut spec = app.core.agent(rusa).unwrap().spec.clone();
    spec.browser = true;
    app.core.execute(Command::UpdateAgent { agent: rusa, spec }).unwrap();
    let pages = FakePages::default();
    let (scripts, ran) = (pages.scripts.clone(), pages.ran.clone());
    app.pages = Some(Box::new(pages));
    app.browser.available = true;
    let own = app.core.direct_channel(rusa).unwrap();
    app.open_channel(own);
    let mut rt = runtime(app);
    rt.frame(1.0 / 60.0);

    let page = json!({
        "title": "Harvest tastings", "url": "http://localhost:5173/", "text": "Book a tasting", "cut": false,
        "controls": [{ "ref": "e1", "role": "button", "name": "Book" }]
    });
    let booked = json!({ "title": "Booked", "url": "http://localhost:5173/booked", "text": "See you Friday", "cut": false, "controls": [] });
    scripts.borrow_mut().extend([page, json!({ "ok": true }), booked]);
    let text = format!(
        "Check the app\nmcp open_page {}\nmcp click {}",
        json!({ "url": "http://localhost:5173" }),
        json!({ "ref": "e1" })
    );
    set(&mut rt, |app| app.composer = TextEdit::new(&text));
    press(&mut rt, "send");
    pump(&mut rt, Duration::from_secs(20), |app| !app.core.any_busy() && app.core.messages(own).len() > 2);

    let said: String = rt
        .state
        .core
        .messages(own)
        .iter()
        .filter_map(|m| if let MessageBody::Agent { text } = &m.body { Some(text.clone()) } else { None })
        .collect();
    assert!(said.contains("Tool said: Harvest tastings \u{2014} http://localhost:5173/"), "{said}");
    assert!(said.contains("[e1] button \"Book\""), "the controls, numbered: {said}");
    assert!(
        said.contains("Tool said: Booked \u{2014} http://localhost:5173/booked"),
        "read again after the click: {said}"
    );
    let ran = ran.borrow();
    assert!(
        ran[0].contains("snapshot()") && ran[1].contains("click(\"e1\")") && ran[2].contains("snapshot()"),
        "{ran:?}"
    );

    // Its own tab, shown, with the panel open for the person to watch.
    let browser = &rt.state.browser;
    assert!(browser.open);
    let tab = browser.tab().unwrap();
    assert_eq!((tab.agent, tab.url.as_str()), (Some(rusa), "http://localhost:5173"));
    assert_on_screen(&rt, &["browser-tab-0"]);
}

#[test]
fn the_browser_panel_opens_pages_in_tabs() {
    use crate::app::PageEvent;
    use crate::app::browser::PageCommand;
    let mut rt = preview(scenes::chat);
    let pages = FakePages::default();
    let (log, say) = (pages.log.clone(), pages.say.clone());
    set(&mut rt, |app| {
        app.pages = Some(Box::new(pages));
        app.browser.available = true;
    });
    press(&mut rt, "topbar-browser");
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.browser.open);
    assert_on_screen(&rt, &["browser-tabs", "browser-address", "browser-page", "browser-back", "browser-new-tab"]);
    assert!(rt.state.browser.page.is_some(), "the page area was laid out, for the page to go over it");

    set(&mut rt, |app| app.browser.address = TextEdit::new("localhost:5173"));
    press(&mut rt, "browser-reload");
    set(&mut rt, |app| app.go_to_address());
    assert_eq!(rt.state.browser.tab().map(|t| t.url.as_str()), Some("http://localhost:5173"));
    press(&mut rt, "browser-reload");
    rt.frame(1.0 / 60.0);
    let last = log.borrow().last().cloned().unwrap();
    assert_eq!(last.0, ["http://localhost:5173"]);
    assert!(log.borrow().iter().any(|(_, _, c)| c.contains(&PageCommand::Reload)));

    // The page names itself and goes on; a link that opens a window opens a tab.
    let tab = rt.state.browser.tabs[0].id;
    say.borrow_mut().push(PageEvent::Title { tab, title: "Harvest".into() });
    say.borrow_mut().push(PageEvent::NewTab { url: "http://localhost:5173/help".into() });
    set(&mut rt, |_| {});
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.browser.tabs[0].label(), "Harvest");
    assert_eq!((rt.state.browser.tabs.len(), rt.state.browser.active), (2, 1));
    press(&mut rt, "browser-tab-0");
    assert_eq!(rt.state.browser.active, 0);
    press(&mut rt, "browser-tab-1-close");
    assert_eq!(rt.state.browser.tabs.len(), 1);

    // A menu over the window: the page steps aside, which the system would draw over it.
    set(&mut rt, |app| app.help_menu = true);
    rt.frame(1.0 / 60.0);
    assert!(log.borrow().last().is_some_and(|(_, covered, _)| *covered));
    set(&mut rt, |app| app.help_menu = false);
    rt.frame(1.0 / 60.0);
    assert!(log.borrow().last().is_some_and(|(_, covered, _)| !*covered));

    // Links in a chat open here, in a new tab.
    set(&mut rt, |app| {
        let mut tx = rune::Tx::default();
        app.open_link("https://example.com/docs", &mut tx);
    });
    assert_eq!(rt.state.browser.tab().map(|t| t.url.as_str()), Some("https://example.com/docs"));

    press(&mut rt, "browser-hide");
    assert!(!rt.state.browser.open && rt.state.browser.tabs.len() == 2, "hiding keeps the tabs");
}

#[test]
fn addresses_in_code_open_in_the_panel() {
    use crate::ui::message::{code_address, link_addresses, local_address_in};
    assert_eq!(code_address("localhost:5173").as_deref(), Some("http://localhost:5173"));
    assert_eq!(code_address("0.0.0.0:3000/api").as_deref(), Some("http://localhost:3000/api"));
    assert_eq!(code_address("http://0.0.0.0:8000").as_deref(), Some("http://localhost:8000"));
    assert_eq!(code_address("https://example.com/docs").as_deref(), Some("https://example.com/docs"));
    for not in ["Cargo.toml", "src/booking.rs", "localhost", "cargo test", "fits(&self)", "https://", "<="] {
        assert_eq!(code_address(not), None, "{not}");
    }
    assert_eq!(
        link_addresses("Runs at `localhost:5173`, see `src/main.rs` and `x"),
        "Runs at [`localhost:5173`](http://localhost:5173), see `src/main.rs` and `x"
    );
    assert_eq!(link_addresses("```\n`localhost:1`\n```\n"), "```\n`localhost:1`\n```\n", "code blocks stay");
    let printed = "  VITE v6  ready\n  \u{279c}  Local:   http://localhost:5173/\n  Network: http://192.168.1.4:5173/";
    assert_eq!(local_address_in(printed).as_deref(), Some("http://localhost:5173/"));
    assert_eq!(local_address_in("fetch(\"https://api.example.com\")"), None, "only this computer's");

    // The block the dev server printed has its own Open, which opens beside the chat.
    let mut rt = preview(scenes::browser_panel);
    set(&mut rt, |app| app.close_tab(0));
    let open = rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.starts_with("code-") && k.ends_with("-open"));
    let Some(open) = open else { panic!("no Open on the dev server's block") };
    press(&mut rt, &open);
    assert_eq!(rt.state.browser.tab().map(|t| t.url.as_str()), Some("http://localhost:5173/"));
}

#[test]
fn without_pages_links_open_in_the_persons_browser() {
    let mut rt = preview(scenes::chat);
    set(&mut rt, |app| {
        let mut tx = rune::Tx::default();
        app.open_link("https://example.com/docs", &mut tx);
    });
    assert!(rt.state.browser.tabs.is_empty() && !rt.state.browser.open);
    press(&mut rt, "topbar-browser");
    set(&mut rt, |app| app.browser.address = TextEdit::new("not an address"));
    set(&mut rt, |app| app.go_to_address());
    assert!(rt.state.error.as_deref().is_some_and(|e| e.contains("isn't a web address")));
    set(&mut rt, |app| app.browser.address = TextEdit::new("example.com"));
    set(&mut rt, |app| app.go_to_address());
    assert_on_screen(&rt, &["browser-page-outside"]);
}

#[test]
fn a_diff_folds_and_its_file_opens() {
    let mut rt = preview(scenes::chat);
    let (edit, first) = (call(&rt, "t2"), call(&rt, "t1"));
    press(&mut rt, &format!("steps-toggle-{}", first.0));
    press(&mut rt, &format!("diff-fold-{}-0", edit.0));
    assert!(rt.state.folded_diffs.contains(&(edit, 0)));
    press(&mut rt, &format!("diff-path-{}-0", edit.0));
    let crate::app::Opener::Record(opened) = &rt.state.opener else { panic!("opened for real") };
    assert!(opened.last().is_some_and(|p| p.ends_with("src/booking.rs")), "{opened:?}");
}

#[test]
fn a_button_brings_you_back_to_the_latest() {
    // A short window, so the conversation scrolls.
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    scenes::chat(&mut app);
    let channel = app.selected.unwrap_or_else(|| panic!("no chat"));
    for i in 0..8 {
        app.core.execute(Command::send(channel, format!("Note {i}: and the docs, please."))).unwrap();
    }
    let mut rt = Runtime::new(app, ui::view, (1240.0, 480.0), Env::new(true, 2.0));
    rt.poll = Some(poll);
    let frames = |rt: &mut Runtime<App>| {
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
    };
    frames(&mut rt);
    assert_eq!(rt.state.seen, rt.state.core.messages(channel).len(), "the conversation said it shows its end");
    assert!(rt.find("jump-latest").is_none(), "at the end, nothing to jump to");

    // Wheel up over the conversation, as a person would.
    let (x, y) = rt.find("conversation").unwrap();
    rt.wheel(x, y, 400.0);
    frames(&mut rt);
    assert_eq!(rt.scroll_at_bottom("conversation"), Some(false), "the wheel scrolled up");
    assert!(!rt.state.at_bottom);
    assert_on_screen(&rt, &["jump-latest"]);
    assert_eq!(rt.state.unseen(), 0);

    // A message comes meanwhile: the button counts it.
    set(&mut rt, |app| {
        app.core.execute(Command::send(channel, "One more thing")).unwrap();
    });
    frames(&mut rt);
    assert!(rt.state.unseen() >= 1, "unseen: {}", rt.state.unseen());

    press(&mut rt, "jump-latest");
    frames(&mut rt);
    assert_eq!(rt.scroll_at_bottom("conversation"), Some(true));
    assert!(rt.state.at_bottom && rt.state.unseen() == 0);
    assert!(rt.find("jump-latest").is_none());
}

#[test]
fn chats_list_the_latest_conversation_first() {
    let rt = preview(scenes::team);
    let channel = rt.state.core.channels().iter().find(|c| c.name() == "harvest").map(|c| c.id).unwrap();
    let harvest = rt.find(&format!("channel-{}", channel.0)).unwrap().1;
    let rusa = rt.find("agent-1").unwrap().1;
    assert!(harvest < rusa, "#harvest has the latest message, so it comes first");
}

#[test]
fn search_narrows_the_sidebar() {
    let mut rt = preview(scenes::team);
    assert_on_screen(&rt, &["agent-1", "agent-2", "channel-3"]);
    set(&mut rt, |app| app.search = TextEdit::new("dat"));
    assert_on_screen(&rt, &["agent-2"]);
    assert!(rt.find("agent-1").is_none() && rt.find("channel-3").is_none());
}

#[test]
fn a_message_nobody_was_mentioned_in_gets_a_hint() {
    let mut rt = preview(scenes::team);
    set(&mut rt, |app| app.composer = TextEdit::new("thanks, both"));
    press(&mut rt, "send");
    assert_on_screen(&rt, &["send-hint"]);
}

#[test]
fn unread_news_shows_until_you_look_and_notifies_only_in_the_background() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&dir.path().join("rtveli.db"));
    let rusa = add_agent(&mut app, "Rusa", fake(), dir.path());
    let dato = add_agent(&mut app, "Dato", fake(), dir.path());
    app.open_agent(dato);
    let (rusa_dm, dato_dm) = (app.core.direct_channel(rusa).unwrap(), app.core.direct_channel(dato).unwrap());
    let mut rt = runtime(app);
    let titles = |app: &App| app.notifier.sent().iter().map(|a| a.title.clone()).collect::<Vec<_>>();

    // You're away, looking at Dato, while Rusa is asked something.
    set(&mut rt, |app| app.focused = false);
    rt.state.core.execute(Command::send(rusa_dm, "permission please")).unwrap();
    pump(&mut rt, Duration::from_secs(10), |app| !app.core.permissions(rusa_dm).is_empty());
    let asked = rt.state.notifier.sent().iter().find(|a| a.title == "Rusa asks to").cloned();
    assert_eq!(asked.map(|a| a.body), Some("Run `ls`".into()));
    let allow = rt.state.core.permissions(rusa_dm)[0].1.options[0].id.clone();
    rt.state
        .core
        .execute(Command::AnswerPermission { channel: rusa_dm, agent: rusa, option_id: Some(allow), thread: None })
        .unwrap();
    pump(&mut rt, Duration::from_secs(10), |app| !app.core.any_busy());
    rt.frame(1.0 / 60.0);
    let news: Vec<String> =
        titles(&rt.state).into_iter().filter(|t| t.starts_with("Rusa") && t != "Rusa asks to").collect();
    assert_eq!(news.len(), 1, "one notification once Rusa finished: {:?}", titles(&rt.state));
    assert!(rt.state.core.unread(rusa_dm) > 0);
    assert_on_screen(&rt, &[&format!("unread-{}", rusa_dm.0), "rail-unread"]);

    // Coming back doesn't read Rusa's chat; opening it does.
    set(&mut rt, |app| app.focus_changed(true));
    assert!(rt.state.core.unread(rusa_dm) > 0);
    press(&mut rt, &format!("agent-{}", rusa.0));
    assert_eq!(rt.state.core.unread(rusa_dm), 0);
    assert!(rt.find(&format!("unread-{}", rusa_dm.0)).is_none() && rt.find("rail-unread").is_none());

    // What comes in where you're looking, while you look, is read and not notified.
    let told = rt.state.notifier.sent().len();
    rt.state.core.execute(Command::send(rusa_dm, "and again")).unwrap();
    pump(&mut rt, Duration::from_secs(10), |app| !app.core.any_busy());
    rt.frame(1.0 / 60.0);
    assert_eq!((rt.state.core.unread(rusa_dm), rt.state.notifier.sent().len()), (0, told));
    assert_eq!(rt.state.core.unread(dato_dm), 0);
}

#[test]
fn notifications_turn_off_and_stay_off() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::new(dir.path().to_path_buf(), false);
    assert!(places.prefs().notifications, "on unless turned off");
    let mut app = App::with(Box::new(Core::in_memory(Arc::new(|| {})).unwrap()), Some(places));
    app.notifier = crate::app::Notifier::System;
    let mut rt = runtime(app);
    press(&mut rt, "rail-settings");
    press(&mut rt, "notifications");
    assert!(!rt.state.notifications_on());
    assert!(!Places::new(dir.path().to_path_buf(), false).prefs().notifications, "kept");
    press(&mut rt, "notifications");
    assert!(rt.state.notifications_on() && Places::new(dir.path().to_path_buf(), false).prefs().notifications);
}

#[test]
fn notifications_turned_off_before_preferences_had_a_file_stay_off() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notifications-off"), "").unwrap();
    let places = Places::new(dir.path().to_path_buf(), false);
    assert!(!places.prefs().notifications);
    places.save_prefs(&places.prefs());
    assert!(!dir.path().join("notifications-off").exists(), "the file says it now");
    assert!(!places.prefs().notifications);
}

#[test]
fn text_comes_in_three_sizes_and_code() {
    use crate::app::TextSize;
    let sizes = |size| {
        let k = ui::kit(false, size, crate::app::Accent::default());
        let t = &k.ty;
        let mut text: Vec<f32> = [
            t.ui,
            t.ui_medium,
            t.ui_compact,
            t.small,
            t.small_medium,
            t.body,
            t.body_medium,
            t.text_small,
            t.text_small_medium,
            t.text_xsmall,
            t.text_xsmall_medium,
        ]
        .iter()
        .map(|s| s.size)
        .collect();
        text.sort_by(f32::total_cmp);
        text.dedup();
        (text, t.mono.size, ui::title(k).size)
    };
    assert_eq!(sizes(TextSize::Default), (vec![11.0, 13.0], 12.0, 15.0));
    assert_eq!(sizes(TextSize::Large), (vec![13.0, 15.0], 14.0, 17.0), "Large adds two points to each");
}

#[test]
fn appearance_text_size_and_panes_are_kept_for_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let open = || {
        let places = Places::new(dir.path().to_path_buf(), false);
        let mut app = App::with(Box::new(Core::in_memory(Arc::new(|| {})).unwrap()), Some(places));
        scenes::chat(&mut app);
        runtime(app)
    };
    let mut rt = open();
    press(&mut rt, "rail-settings");
    assert_on_screen(&rt, &["settings-nav", "settings-tab-general", "theme", "text-size"]);
    set(&mut rt, |app| app.set_theme(crate::app::Theme::Light));
    set(&mut rt, |app| app.set_text_size(crate::app::TextSize::Large));
    press(&mut rt, "settings-back");
    press(&mut rt, "toggle-right");
    let rt = open();
    assert_eq!(rt.state.prefs.theme, crate::app::Theme::Light);
    assert_eq!(rt.state.prefs.text_size, crate::app::TextSize::Large);
    assert!(!rt.state.right.is_open() && rt.find("details").is_none(), "the details stay folded");
}

#[test]
fn settings_open_on_the_part_asked_for() {
    let mut rt = preview(scenes::team);
    press(&mut rt, "rail-settings");
    for tab in crate::app::SettingsTab::ALL {
        if tab == crate::app::SettingsTab::Webhooks {
            assert!(rt.find("settings-tab-webhooks").is_none(), "webhooks are a server's");
            continue;
        }
        press(&mut rt, &format!("settings-tab-{}", tab.id()));
        assert_eq!(rt.state.settings_tab, tab);
        assert_on_screen(&rt, &[&format!("settings-page-{}", tab.id())]);
    }
    press(&mut rt, "settings-back");
    assert_eq!(rt.state.pane, Pane::Chat);
    press(&mut rt, "rail-provider-codex");
    assert_eq!((rt.state.pane, rt.state.settings_tab), (Pane::Settings, crate::app::SettingsTab::Providers));
}

#[test]
fn people_add_and_forget_what_agents_remember() {
    let mut rt = preview(scenes::agent_editor);
    assert_on_screen(&rt, &["agent-memory", "memory-text", "memory-add"]);
    let rusa = rt.state.agent_editor.agent.unwrap_or_else(|| panic!("no agent open"));
    set(&mut rt, |app| app.memory_form.text = TextEdit::new("Tests run with cargo test"));
    press(&mut rt, "memory-add");
    let note = rt.state.core.memories()[0].clone();
    assert_eq!((note.agent, note.text.as_str()), (Some(rusa), "Tests run with cargo test"));
    assert_on_screen(&rt, &[&format!("memory-{}", note.id.0)]);

    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-tab-memory");
    assert_on_screen(&rt, &["team-memory"]);
    assert!(rt.find(&format!("memory-{}", note.id.0)).is_none(), "Rusa's notes aren't the team's");
    press(&mut rt, "memory-add");
    assert_eq!(rt.state.memory_form.error.as_deref(), Some("Write what to remember."));
    set(&mut rt, |app| app.memory_form.text = TextEdit::new("We ship on Fridays"));
    press(&mut rt, "memory-add");
    let team = rt.state.core.memories().iter().find(|m| m.agent.is_none()).cloned().unwrap_or_else(|| panic!("none"));
    press(&mut rt, &format!("memory-forget-{}", team.id.0));
    assert_eq!(rt.state.core.memories().len(), 2, "the first press only asks");
    press(&mut rt, &format!("memory-forget-{}", team.id.0));
    assert_eq!(rt.state.core.memories().len(), 1);
}

/// The Waiting on you page lists what every chat holds up, and each card answers its own.
#[test]
fn what_waits_on_you_is_answered_from_one_page() {
    use rtveli_core::Need;
    use rtveli_core::model::{RunStatus, TaskStatus};
    let mut rt = preview(scenes::needs);
    assert_eq!(rt.state.pane, Pane::Needs);
    assert_on_screen(&rt, &["needs", "needs-holding", "needs-over", "rail-needs", "rail-needs-count", "left"]);
    let needs = rt.state.core.needs();
    assert_eq!(needs.len(), 5, "{needs:?}");
    assert_eq!(rt.state.notifier.sent(), [], "what was there when the window opened isn't news");

    // Each kind, answered where it's listed; the chat that holds it never opens.
    let open = rt.state.selected;
    for need in &needs {
        match need {
            Need::Permission { channel, agent, .. } => {
                press(&mut rt, &format!("need-permission-{}-{}-allow", channel.0, agent.0));
                assert!(rt.state.core.permissions(*channel).is_empty(), "allowed");
            }
            Need::Question { channel, message, .. } => {
                press(&mut rt, &format!("need-question-{}-option-0", message.0));
                let answered = rt.state.core.messages(*channel).iter().any(|m| {
                    m.id == *message
                        && matches!(&m.body, MessageBody::Question { answer: Some(a), .. } if a.text == "Squash")
                });
                assert!(answered, "the option pressed is the answer");
            }
            Need::Approval { workflow, run, step, .. } => {
                let step = step.map(|s| format!("-{}", s.0)).unwrap_or_default();
                press(&mut rt, &format!("need-approval-{}{step}-approve", run.0));
                let status = rt.state.core.active_run(*workflow).map(|r| r.status);
                assert_eq!(status, Some(RunStatus::Running), "approved: on to the next step");
            }
            Need::Secret { channel, message, .. } => {
                press(&mut rt, &format!("need-secret-{}-no", message.0));
                let declined = rt.state.core.messages(*channel).iter().any(|m| {
                    m.id == *message && matches!(&m.body, MessageBody::SecretAsk { answer: Some(a), .. } if !a.set)
                });
                assert!(declined, "No declines it");
            }
            Need::Review { task, .. } => {
                press(&mut rt, &format!("need-review-{}-done", task.0));
                let status = rt.state.core.tasks().iter().find(|t| t.id == *task).map(|t| t.status);
                assert_eq!(status, Some(TaskStatus::Done));
            }
            other => panic!("the scene has none of these: {other:?}"),
        }
    }
    assert_eq!(rt.state.error, None);
    assert_eq!((rt.state.pane, rt.state.selected), (Pane::Needs, open), "still on the page");
    assert_eq!(rt.state.core.needs(), []);
    assert_on_screen(&rt, &["needs-nothing"]);
    assert!(rt.find("rail-needs-count").is_none(), "nothing left to count");

    // Esc goes back to the chat, ⌘0 comes back, and a section of the rail leaves again.
    key(&mut rt, rune::Key::Escape, false);
    assert_eq!(rt.state.pane, Pane::Chat);
    key(&mut rt, rune::Key::Command('0'), true);
    assert_eq!(rt.state.pane, Pane::Needs);
    press(&mut rt, "rail-chats");
    assert_eq!(rt.state.pane, Pane::Chat);
    press(&mut rt, "rail-needs");
    assert_eq!(rt.state.pane, Pane::Needs);
}

/// A question is answered in words on the page, and its card leads to the chat it was asked in.
#[test]
fn a_question_is_answered_in_words_or_opened_in_its_chat() {
    use rtveli_core::Need;
    let mut rt = preview(scenes::needs);
    let Some(Need::Question { channel, message, .. }) =
        rt.state.core.needs().into_iter().find(|n| matches!(n, Need::Question { .. }))
    else {
        panic!("the scene has a question")
    };
    let answer = format!("need-question-{}-answer", message.0);
    press(&mut rt, &answer);
    assert_eq!(rt.state.core.needs().len(), 5, "nothing typed, nothing answered");
    set(&mut rt, |app| {
        app.answers.insert(message, TextEdit::new("Keep the last two"));
    });
    press(&mut rt, &answer);
    let said = rt.state.core.messages(channel).iter().find(|m| m.id == message).map(|m| m.body.clone());
    assert!(
        matches!(&said, Some(MessageBody::Question { answer: Some(a), .. }) if a.text == "Keep the last two"),
        "{said:?}"
    );

    let Some(Need::Permission { channel: own, agent, .. }) =
        rt.state.core.needs().into_iter().find(|n| matches!(n, Need::Permission { .. }))
    else {
        panic!("the scene has a permission question")
    };
    press(&mut rt, &format!("need-permission-{}-{}-chat", own.0, agent.0));
    assert_eq!((rt.state.pane, rt.state.selected), (Pane::Chat, Some(own)), "its chat opens");
}

#[test]
fn tasks_are_put_up_started_finished_and_deleted_on_the_board() {
    use rtveli_core::model::TaskStatus;
    let mut rt = preview(scenes::team);
    press(&mut rt, "rail-tasks");
    assert_on_screen(&rt, &["board", "board-todo", "board-review", "board-new"]);
    press(&mut rt, "board-new");
    press(&mut rt, "task-save");
    assert_eq!(rt.state.task_form.error.as_deref().map(|e| e.starts_with("Give the task a title")), Some(true));
    let rusa = rt.state.core.agents()[0].id;
    set(&mut rt, |app| app.task_form.title = TextEdit::new("Fix sign-in"));
    press(&mut rt, &format!("task-assignee-{}", rusa.0));
    press(&mut rt, "task-save");
    let task = rt.state.core.tasks()[0].clone();
    assert_eq!(
        (task.spec.title.as_str(), task.spec.assignee, task.status),
        ("Fix sign-in", Some(rusa), TaskStatus::Todo)
    );
    assert_on_screen(&rt, &[&format!("task-{}", task.id.0)]);
    assert!(rt.find("left").is_none(), "the board takes the list's place");

    press(&mut rt, &format!("task-start-{}", task.id.0));
    assert_eq!(rt.state.core.tasks()[0].status, TaskStatus::Doing);
    let dm = rt.state.core.direct_channel(rusa).unwrap_or_else(|| panic!("no channel"));
    let posted = rt.state.core.messages(dm).last().and_then(|m| m.body.text().map(String::from));
    assert_eq!(posted.as_deref(), Some("**Task:** Fix sign-in"), "posted in Rusa's own chat");

    set(&mut rt, |app| {
        let _ = app.core.execute(rtveli_core::Command::MoveTask { task: task.id, status: TaskStatus::Review });
    });
    press(&mut rt, &format!("task-done-{}", task.id.0));
    assert_eq!(rt.state.core.tasks()[0].status, TaskStatus::Done);

    press(&mut rt, &format!("task-{}", task.id.0));
    assert_eq!(rt.state.task_form.editing, Some(task.id));
    press(&mut rt, "task-delete");
    assert_eq!(rt.state.core.tasks().len(), 1, "the first press only asks");
    assert_eq!(rt.state.task_form.editing, Some(task.id), "and its form stays open");
    press(&mut rt, "task-delete");
    assert!(rt.state.core.tasks().is_empty());
    assert_eq!(rt.state.task_form.editing, None);
}

#[test]
fn importing_issues_says_what_happened() {
    let mut rt = preview(scenes::team);
    press(&mut rt, "rail-tasks");
    press(&mut rt, "board-import");
    let rusa = rt.state.core.agents()[0].id;
    press(&mut rt, &format!("import-from-{}", rusa.0));
    // The preview's folder isn't a GitHub repository (or gh isn't there): the board says so.
    assert_on_screen(&rt, &["import-note"]);
    let note = rt.state.import.note.clone().unwrap_or_default();
    assert!(note.contains("GitHub CLI"), "{note}");
    assert!(!rt.state.import.choosing);
}

#[test]
fn plan_usage_shows_on_the_rail_and_in_settings() {
    let mut rt = preview(scenes::team);
    assert_on_screen(&rt, &["rail-usage-claude_code", "rail-usage-codex"]);
    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-tab-providers");
    assert_on_screen(&rt, &["provider-usage-claude_code", "provider-usage-codex"]);
    assert!(rt.find("provider-usage-gemini").is_none(), "nothing said, nothing shown");
    assert_eq!(
        crate::ui::plan_usage_text(&rt.state, rtveli_core::model::ProviderKind::Codex).as_deref(),
        Some("5-hour 18% · Weekly 41%")
    );
}

/// Settings → Providers checks a program's sign-in without holding up the window, then says what
/// it found; Hermes is listed with the rest.
#[test]
fn a_provider_check_shows_what_it_found() {
    use rtveli_core::model::{CheckState, ProviderCheck, ProviderKind, Timestamp};
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.set_checker(Arc::new(|kind| {
        std::thread::sleep(Duration::from_millis(100));
        Some(ProviderCheck {
            provider: kind,
            state: CheckState::Ready,
            detail: "Signed in with claude.ai, on a team plan.".into(),
            version: Some("2.1.319".into()),
            at: Timestamp::now(),
        })
    }));
    let mut rt = runtime(App::new(core));
    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-tab-providers");
    assert!(rt.find("provider-row-hermes").is_some(), "Hermes is a provider");
    assert!(rt.find("provider-check-ollama").is_none(), "Ollama isn't a program to check");
    press(&mut rt, "provider-check-claude_code");
    rt.frame(1.0 / 60.0);
    assert_on_screen(&rt, &["provider-checking-claude_code"]);
    pump(&mut rt, Duration::from_secs(5), |app| app.core.provider_check(ProviderKind::ClaudeCode).is_some());
    rt.frame(1.0 / 60.0);
    assert_on_screen(&rt, &["provider-checked-claude_code"]);
    assert!(rt.find("provider-checking-claude_code").is_none());
}

#[test]
fn skills_are_written_in_settings_and_suggested_after_a_slash() {
    let mut rt = preview(scenes::chat);
    let shown = |app: &App| app.suggestions().into_iter().map(|s| s.text().to_string()).collect::<Vec<_>>();
    key(&mut rt, rune::Key::Text("/".into()), false);
    assert_eq!(shown(&rt.state), ["explain", "fix-tests", "review"]);
    key(&mut rt, rune::Key::Text("re".into()), false);
    key(&mut rt, rune::Key::Enter, false);
    assert_eq!(rt.state.composer.text, "/review ", "Return chose the skill");

    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-tab-skills");
    assert_on_screen(&rt, &["skills", "skill-new"]);
    press(&mut rt, "skill-new");
    set(&mut rt, |app| {
        app.skill_form.name = TextEdit::new("Deploy");
        app.skill_form.description = TextEdit::new("Ship it");
    });
    press(&mut rt, "skill-save");
    assert_eq!(
        rt.state.skill_form.error.as_deref().map(|e| e.starts_with("Write the skill's instructions")),
        Some(true)
    );
    set(&mut rt, |app| app.skill_form.text = TextEdit::new("Run make deploy and report."));
    press(&mut rt, "skill-save");
    let deploy = rt.state.core.skills().iter().find(|s| s.spec.name == "deploy").map(|s| s.id);
    let Some(deploy) = deploy else { panic!("not saved: {:?}", rt.state.skill_form.error) };
    press(&mut rt, &format!("skill-edit-{}", deploy.0));
    set(&mut rt, |app| app.skill_form.description = TextEdit::new("Ship to production"));
    press(&mut rt, "skill-save");
    assert_eq!(
        rt.state.core.skills().iter().find(|s| s.id == deploy).map(|s| s.spec.description.as_str()),
        Some("Ship to production")
    );
    press(&mut rt, &format!("skill-delete-{}", deploy.0));
    assert_eq!(rt.state.core.skills().len(), 4, "the first press only asks");
    press(&mut rt, &format!("skill-delete-{}", deploy.0));
    assert_eq!(rt.state.core.skills().len(), 3);
}

#[test]
fn an_at_sign_suggests_agents_and_files() {
    let mut rt = preview(scenes::team);
    let Some(channel) = rt.state.selected else { panic!("no channel open") };
    let rusa = rt.state.core.agents()[0].spec.folder.clone();
    std::fs::create_dir_all(rusa.join("src")).unwrap();
    std::fs::write(rusa.join("src/session.rs"), "").unwrap();
    let said = rt.state.core.messages(channel).len();
    let shown = |app: &App| app.suggestions().into_iter().map(|s| s.text().to_string()).collect::<Vec<_>>();

    key(&mut rt, rune::Key::Text("@".into()), false);
    assert_eq!(shown(&rt.state), ["Rusa", "Dato", "all"]);
    assert_on_screen(&rt, &["suggestions", "suggest-option-0"]);
    key(&mut rt, rune::Key::Text("da".into()), false);
    key(&mut rt, rune::Key::Enter, false);
    assert_eq!(rt.state.composer.text, "@Dato ", "Return chose; it didn't send");
    assert_eq!(rt.state.core.messages(channel).len(), said);

    key(&mut rt, rune::Key::Text("@sess".into()), false);
    // The preview's folders are shared with other previews: other files may be there too.
    assert_eq!(shown(&rt.state).first().map(String::as_str), Some("src/session.rs"));
    key(&mut rt, rune::Key::Tab, false);
    assert_eq!(rt.state.composer.text, "@Dato @src/session.rs ");

    key(&mut rt, rune::Key::Text("@".into()), false);
    key(&mut rt, rune::Key::Escape, false);
    assert!(rt.state.suggestions().is_empty() && rt.find("suggestions").is_none(), "Escape closes it");
    key(&mut rt, rune::Key::Backspace, false);
    key(&mut rt, rune::Key::Text("@".into()), false);
    assert!(!rt.state.suggestions().is_empty(), "a new @ opens it again");
    press(&mut rt, "suggest-option-1");
    assert_eq!(rt.state.composer.text, "@Dato @src/session.rs @Dato ", "a press chooses too");
    key(&mut rt, rune::Key::Text("x".into()), false);
    assert!(rt.state.composer.text.ends_with("@Dato x"), "the message box kept the keys: {}", rt.state.composer.text);
}

#[test]
fn files_are_attached_shown_and_sent() {
    let dir = tempfile::tempdir().unwrap();
    let shot = dir.path().join("login.png");
    std::fs::write(&shot, b"png").unwrap();
    let mut rt = preview(scenes::chat);
    let Some(channel) = rt.state.selected else { panic!("no channel open") };
    assert_on_screen(&rt, &["attach"]);

    set(&mut rt, |app| app.attach_files(&[shot.clone(), dir.path().to_path_buf()]));
    assert_eq!(rt.state.error.as_deref().map(|e| e.contains("is a folder")), Some(true));
    let id = rt.state.attaching[0].id;
    assert_on_screen(&rt, &[&format!("attaching-{}", id.0), "send"]);

    // Taken off, put back, then sent alone.
    press(&mut rt, &format!("attaching-remove-{}", id.0));
    assert!(rt.state.attaching.is_empty());
    set(&mut rt, |app| app.attach_files(std::slice::from_ref(&shot)));
    press(&mut rt, "send");
    assert!(rt.state.attaching.is_empty(), "the composer clears");
    let last = rt.state.core.messages(channel).iter().rev().find(|m| m.author.agent().is_none()).cloned();
    let Some(last) = last else { panic!("nothing sent") };
    assert_eq!(last.body.attachments().iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["login.png"]);
    assert_on_screen(&rt, &[&format!("attachment-{}-0", last.id.0)]);
}

fn chord(rt: &mut Runtime<App>, c: char, mods: rune::Mods) {
    rt.key(rune::KeyEvent { key: rune::Key::Command(c), mods });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

fn key(rt: &mut Runtime<App>, key: rune::Key, cmd: bool) {
    rt.key(rune::KeyEvent { key, mods: rune::Mods { cmd, ..rune::Mods::default() } });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

/// A first start lists each agent program and how it stands; a ready one starts the first
/// agent's form, and the demo agent is one press away.
#[test]
fn the_first_run_checklist_picks_a_program_or_makes_a_demo_agent() {
    use rtveli_core::model::ProviderKind;
    let mut rt = preview(scenes::welcome);
    assert_on_screen(&rt, &["first-run", "first-run-claude_code", "first-run-use-codex", "first-run-demo"]);
    assert!(rt.find("first-run-use-grok").is_none(), "signed out: nothing to use yet");
    press(&mut rt, "first-run-use-codex");
    assert_eq!(rt.state.agent_editor.provider.kind, ProviderKind::Codex);
    assert_on_screen(&rt, &["first-run-use-codex"]);

    press(&mut rt, "first-run-demo");
    let demo = rt.state.core.agents().iter().find(|a| a.name() == "Demo").map(|a| a.id);
    assert!(demo.is_some(), "the demo agent is made");
    assert_eq!(rt.state.selected, demo.and_then(|d| rt.state.core.direct_channel(d)), "and its chat opens");
    assert!(rt.find("first-run").is_none(), "the checklist is for the first start only");
}

/// The main screens' words go through translation: with every string marked, the rail, the
/// Settings tabs and sections, the message box and where a message goes all come out marked.
#[test]
fn the_main_screens_go_through_translation() {
    rtveli_i18n::use_marked();
    let mut rt = preview(scenes::team);
    let shown = |rt: &Runtime<App>, key: &str| {
        let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key));
        e.and_then(|e| e.text.or(e.label)).unwrap_or_default()
    };
    let route = shown(&rt, "route");
    assert_eq!(route, "\u{27e6}Type @ to ask an agent (@all for everyone) or to name a file.\u{27e7}");
    assert!(shown(&rt, "rail-chats").starts_with('\u{27e6}'), "{}", shown(&rt, "rail-chats"));
    press(&mut rt, "rail-settings");
    assert_eq!(shown(&rt, "settings-tab-general"), "\u{27e6}General\u{27e7}");
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(texts.contains(&"\u{27e6}Appearance\u{27e7}".to_string()), "{texts:?}");
    assert!(texts.contains(&"\u{27e6}Language\u{27e7}".to_string()), "{texts:?}");
    assert_on_screen(&rt, &["language-trigger"]);
    rtveli_i18n::use_language(&rtveli_i18n::LANGUAGES[0]);
    assert_eq!(rtveli_i18n::tr("General"), "General", "English again");
}

/// When a workflow runs is said in the person's words, in the sidebar, on Start and in the panel
/// alike, not in the English the core keeps for logs.
#[test]
fn a_schedule_is_said_in_the_persons_words() {
    rtveli_i18n::use_marked();
    let rt = preview(scenes::workflow);
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    let said = texts.iter().filter(|t| *t == "\u{27e6}Mondays at 09:00\u{27e7}").count();
    rtveli_i18n::use_language(&rtveli_i18n::LANGUAGES[0]);
    assert_eq!(said, 3, "the sidebar's row, Start and the panel's When: {texts:?}");
    assert!(!texts.iter().any(|t| t == "Mondays at 09:00"), "{texts:?}");
}

/// Every control on a screen has a key of its own: tests (and people's scripts) find a control by
/// its key, and a second one with the same key would be pressed in its place.
#[test]
fn keys_are_unique_on_every_scene() {
    let mut twice = Vec::new();
    for (name, scene) in scenes::SCENES {
        let rt = preview(*scene);
        let mut seen = std::collections::BTreeMap::<String, usize>::new();
        for e in rt.elements() {
            // `input` is the kit's own name for the field inside a text input, which is keyed
            // around it.
            if let Some(key) = e.key.filter(|k| e.focusable && !e.exiting && k != "input") {
                // A kit segmented control keys its segments inside its own key, and tests press
                // them by that path (`theme/segment0`).
                let key = match e.path.rsplit_once('/') {
                    Some((parent, _)) if key.starts_with("segment") => {
                        format!("{}/{key}", parent.rsplit('/').next().unwrap_or(parent))
                    }
                    _ => key,
                };
                *seen.entry(key).or_default() += 1;
            }
        }
        twice.extend(seen.into_iter().filter(|(_, n)| *n > 1).map(|(key, n)| format!("{name}: `{key}` ×{n}")));
    }
    assert!(twice.is_empty(), "keys used by more than one control:\n{}", twice.join("\n"));
}

/// No screen shows a string the translators have unmarked: with every translated string marked,
/// none of the template's strings is on screen as plain English. (A string drawn without `tr`
/// would be.)
#[test]
fn every_screen_shows_its_words_translated() {
    let template: std::collections::BTreeMap<String, serde_json::Value> =
        serde_json::from_str(include_str!("../../../locales/template.json")).unwrap();
    // Data that happens to read like a string the clients translate: the demo's tasks and
    // workflows (also used as placeholder examples), a permission's options (the agent's own
    // words), and who did what as the activity log keeps it.
    let data = |scene: &str, said: &str| {
        // "Release" is the demo's workflow, and a template's title too.
        ["Open the autumn bookings by Friday", "Weekly report", "Fix the failing sign-in test", "Release"]
            .contains(&said)
            || (scene, said) == ("permission", "Reject")
            || (scene, said) == ("activity", "You")
            // Accounts' names, which read like the name field's example.
            || (scene.starts_with("accounts") && ["Work", "Team"].contains(&said))
            // The Marketplace's listings are the catalog's names, as written there.
            || (scene.starts_with("market") && rtveli_core::catalog().apps.iter().any(|a| a.name == said))
    };
    rtveli_i18n::use_marked();
    let mut plain = Vec::new();
    for (name, scene) in scenes::SCENES {
        let rt = preview(*scene);
        for e in rt.elements() {
            for said in [e.text, e.label].into_iter().flatten() {
                if template.get(&said).is_some_and(serde_json::Value::is_string) && !data(name, &said) {
                    plain.push(format!("{name}: {said:?} ({})", e.key.clone().unwrap_or_default()));
                }
            }
        }
    }
    rtveli_i18n::use_language(&rtveli_i18n::LANGUAGES[0]);
    plain.sort();
    plain.dedup();
    assert!(plain.is_empty(), "shown untranslated:\n{}", plain.join("\n"));
}

/// The language chosen is kept with the window's preferences.
#[test]
fn the_language_choice_is_kept() {
    let mut rt = preview(scenes::settings);
    assert_eq!(rt.state.prefs.language, None, "the system's at first");
    set(&mut rt, |app| app.set_language(Some("en".into())));
    assert_eq!(rt.state.prefs.language.as_deref(), Some("en"));
    let json = serde_json::to_string(&rt.state.prefs).unwrap();
    assert!(json.contains(r#""language":"en""#), "{json}");
}

/// Settings → General lists the languages under its field: picking one closes the list and
/// speaks it; Escape closes the list without a change.
#[test]
fn the_language_list_picks_a_language() {
    let mut rt = preview(scenes::settings);
    assert!(rt.find("language-content").is_none(), "closed until pressed");
    press(&mut rt, "language-trigger");
    assert_on_screen(&rt, &["language-content", "option0", "option1"]);
    press(&mut rt, "option1");
    assert_eq!(rt.state.prefs.language.as_deref(), Some(rtveli_i18n::LANGUAGES[0].id));
    assert!(!rt.state.language_menu && rt.find("language-content").is_none(), "picking closes it");
    press(&mut rt, "language-trigger");
    key(&mut rt, rune::Key::Escape, false);
    assert!(!rt.state.language_menu, "Escape closes it");
    assert_eq!(rt.state.prefs.language.as_deref(), Some(rtveli_i18n::LANGUAGES[0].id), "and changes nothing");
    press(&mut rt, "language-trigger");
    press(&mut rt, "option0");
    assert_eq!(rt.state.prefs.language, None, "back to the system's");
    rtveli_i18n::use_language(&rtveli_i18n::LANGUAGES[0]);
}

/// A shortcut that leaves Settings while the language list is open takes the list with it: nothing
/// is left covering the window, and Settings opens again with the list closed.
#[test]
fn leaving_settings_takes_the_language_list_away() {
    let mut rt = preview(scenes::settings);
    press(&mut rt, "language-trigger");
    assert!(rt.state.covered(), "the open list covers the window");
    key(&mut rt, rune::Key::Command('1'), true);
    assert_ne!(rt.state.pane, crate::app::Pane::Settings, "⌘1 opens the first chat");
    assert!(!rt.state.covered() && !rt.state.page_covered(), "no list is left over the window");
    set(&mut rt, |app| app.open_settings());
    assert!(rt.find("language-content").is_none(), "Settings opens with the list closed");
}

/// Settings → General picks the accent, which colours the window's buttons at once and is kept
/// with the preferences; on a Mac, Transparency turns on and off the same way.
#[test]
fn the_accent_and_transparency_are_chosen_and_kept() {
    use crate::app::Accent;
    let mut rt = preview(scenes::settings);
    assert_eq!(rt.state.prefs.accent, Accent::Grape, "grape at first");
    press(&mut rt, "accent-wine");
    assert_eq!(rt.state.prefs.accent, Accent::Wine);
    let json = serde_json::to_string(&rt.state.prefs).unwrap();
    assert!(json.contains(r#""accent":"wine""#), "{json}");
    let send = ui::kit(false, crate::app::TextSize::Default, Accent::Wine).c.bg_accent;
    assert_eq!(send, ui::accent_tones(Accent::Wine, false).0, "the kit takes the accent's fill");
    if cfg!(target_os = "macos") {
        assert!(!rt.state.prefs.transparent, "opaque at first");
        press(&mut rt, "transparency");
        assert!(rt.state.prefs.transparent);
    } else {
        assert!(rt.find("transparency").is_none(), "only a Mac window shows what's behind it");
    }
}

/// With Transparency on, the chat's card, the details and the list all let the desktop through,
/// the list and the details darker than the chat; a dialog over the window stays solid.
#[test]
fn transparency_shows_the_desktop_through_the_chat_and_its_panes() {
    if !cfg!(target_os = "macos") {
        return;
    }
    let mut rt = preview(scenes::chat);
    for dark in [false, true] {
        rt.state.prefs.transparent = true;
        let k = ui::window_kit(&rt.state, dark);
        assert!(ui::style::clear(k));
        for (what, fill) in [
            ("the window", k.c.page),
            ("the card", k.c.bg_base),
            ("the list", ui::style::list_fill(k)),
            ("the details", ui::style::side_fill(k)),
            ("a block on the card", ui::style::subtle(k)),
        ] {
            assert!(fill.a < 1.0, "{what} lets the desktop through (dark: {dark})");
        }
        let lightness = |c: rune::Color| c.to_oklab()[0];
        assert!(
            lightness(k.c.bg_base) > lightness(ui::style::side_fill(k)),
            "the details are tinted darker than the chat"
        );
        assert!(lightness(k.c.bg_base) > lightness(ui::style::list_fill(k)), "the list is tinted darker than the chat");
        let sheet = ui::style::solid(k);
        assert!(
            !ui::style::clear(&sheet) && sheet.c.bg_base.a == 1.0 && sheet.c.layer_01.a == 1.0,
            "a dialog is solid"
        );
        rt.state.prefs.transparent = false;
        assert!(!ui::style::clear(ui::window_kit(&rt.state, dark)), "off, the window is opaque");
    }
}

/// The window's own keys: the shortcut sheet, ⌘1–⌘9 down the list, ⌘N, ⌘F, and Esc back to the
/// chat from a page.
#[test]
fn shortcuts_open_chats_pages_and_the_sheet() {
    use crate::app::{ChatRef, Pane};
    let mut rt = preview(scenes::team);
    key(&mut rt, rune::Key::Command('/'), true);
    assert_on_screen(&rt, &["shortcuts-dialog", "shortcut-0"]);
    key(&mut rt, rune::Key::Escape, false);
    assert!(rt.find("shortcuts-dialog").is_none(), "Esc closes the sheet");

    let order = rt.state.chat_order();
    let channel_of = |app: &App, chat: ChatRef| match chat {
        ChatRef::Channel(id) => Some(id),
        ChatRef::Agent(id) => app.core.direct_channel(id),
    };
    key(&mut rt, rune::Key::Command('2'), true);
    assert_eq!(rt.state.selected, channel_of(&rt.state, order[1]), "⌘2 opens the second chat");
    key(&mut rt, rune::Key::Command('1'), true);
    assert_eq!(rt.state.selected, channel_of(&rt.state, order[0]));
    let before = rt.state.selected;
    key(&mut rt, rune::Key::Command('9'), true);
    assert_eq!(rt.state.selected, before, "no ninth chat, nothing happens");

    key(&mut rt, rune::Key::Command('n'), true);
    assert_eq!(rt.state.pane, Pane::AgentEditor);
    key(&mut rt, rune::Key::Escape, false);
    assert_eq!(rt.state.pane, Pane::AgentEditor, "the first Esc leaves the name field");
    key(&mut rt, rune::Key::Escape, false);
    assert_eq!(rt.state.pane, Pane::Chat, "the next goes back from the agent page");

    press(&mut rt, "rail-settings");
    assert_eq!(rt.state.pane, Pane::Settings);
    key(&mut rt, rune::Key::Escape, false);
    assert_eq!(rt.state.pane, Pane::Chat, "and from Settings");

    key(&mut rt, rune::Key::Command('f'), true);
    assert_on_screen(&rt, &["palette", "palette-input"]);
}

#[test]
fn the_palette_goes_to_chats_and_finds_what_was_said() {
    let mut rt = preview(scenes::team);
    key(&mut rt, rune::Key::Command('k'), true);
    assert_on_screen(&rt, &["palette", "palette-input", "palette-item-0"]);
    let titles = |app: &App| app.palette_items().into_iter().map(|i| i.title).collect::<Vec<_>>();
    assert!(titles(&rt.state).contains(&"Settings".to_string()), "{:?}", titles(&rt.state));

    // Names first; the arrows choose and Return goes.
    key(&mut rt, rune::Key::Text("dat".into()), false);
    assert_eq!(titles(&rt.state).first().map(String::as_str), Some("Dato"), "{:?}", titles(&rt.state));
    key(&mut rt, rune::Key::Down, false);
    key(&mut rt, rune::Key::Up, false);
    key(&mut rt, rune::Key::Enter, false);
    assert!(rt.state.palette.is_none());
    assert_eq!(rt.state.selected_channel().map(|c| c.name()), Some("Dato"));

    // What was said: the message in its channel, marked.
    key(&mut rt, rune::Key::Command('k'), true);
    set(&mut rt, |app| {
        if let Some(palette) = &mut app.palette {
            palette.query = TextEdit::new("booking test fails");
        }
        app.palette_edited();
    });
    let items = rt.state.palette_items();
    let hit = items.iter().position(|i| matches!(i.target, crate::app::Target::Message(_)));
    let Some(hit) = hit else { panic!("no message found: {items:?}") };
    assert!(items[hit].title.contains("booking test fails"), "{:?}", items[hit]);
    press(&mut rt, &format!("palette-item-{hit}"));
    assert_eq!(rt.state.selected_channel().map(|c| c.name()), Some("harvest"));
    let marked = rt.state.highlight.unwrap_or_else(|| panic!("nothing marked"));
    assert_on_screen(&rt, &[&format!("message-{}", marked.0)]);

    key(&mut rt, rune::Key::Command('k'), true);
    key(&mut rt, rune::Key::Escape, false);
    assert!(rt.state.palette.is_none(), "Escape closes it");
}

/// Poll and draw frames until `done`, as the window does when an agent wakes it, then land what
/// those frames set moving.
///
/// The app's window shows what a poll brings at once; this bare `Runtime` grows it in over several
/// frames instead. How many of them have passed when `done` turns true is down to timing: on a
/// busy machine a whole turn arrives in one poll, and a card it brought is still a few points
/// tall, everything in it clipped away, when the test looks. Landed, what's on screen is what the
/// state says, however the news was spread over the frames.
///
/// Landing also takes a chat that follows its end back there, as returning to the window does: a
/// test that scrolls a conversation up and then waits here finds it at the latest message again.
fn pump(rt: &mut Runtime<App>, limit: Duration, done: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while start.elapsed() < limit {
        rt.frame(1.0 / 60.0);
        if done(&rt.state) {
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out; messages: {:?}", rt.state.selected.map(|id| rt.state.core.messages(id).to_vec()));
}

fn open(db: &Path) -> App {
    App::new(Core::open(db, Arc::new(|| {})).unwrap_or_else(|e| panic!("open: {e}")))
}

fn add_agent(app: &mut App, name: &str, provider: Provider, folder: &Path) -> AgentId {
    let spec = AgentSpec {
        name: name.into(),
        instructions: String::new(),
        provider,
        folder: folder.join(name),
        fallback: None,
        ..AgentSpec::default()
    };
    match app.core.execute(Command::CreateAgent { spec }) {
        Ok(Outcome::AgentCreated(id)) => id,
        other => panic!("create: {other:?}"),
    }
}

fn fake() -> Provider {
    Provider::Custom { command: format!("\"{}\"", fake_agent().display()) }
}

/// End to end through the window and a real agent process: type, press Send, watch the reply
/// stream in, then reopen the app and find the conversation still there.
///
/// Uses the fake agent. `RTVELI_E2E_AGENT=claude` uses Claude Code (needs a signed-in `claude`).
#[test]
fn a_message_streams_a_reply_and_the_conversation_survives_a_restart() {
    let claude = std::env::var("RTVELI_E2E_AGENT").as_deref() == Ok("claude");
    let (provider, prompt, expected, limit) = if claude {
        (Provider::default(), "Reply with exactly: Rtveli works.", "Rtveli works", Duration::from_secs(180))
    } else {
        (fake(), "hello from the window", "You said: hello from the window", Duration::from_secs(10))
    };
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");

    let mut app = open(&db);
    let rusa = add_agent(&mut app, "Rusa", provider, dir.path());
    app.open_agent(rusa);
    let channel = app.selected.unwrap_or_else(|| panic!("no channel open"));
    let mut rt = runtime(app);

    set(&mut rt, |app| app.composer = TextEdit::new(prompt));
    press(&mut rt, "send");
    assert!(rt.state.core.status(rusa, channel).is_busy(), "not sent: {:?}", rt.state.error);
    assert!(rt.state.composer.text.is_empty(), "the composer clears on send");
    assert_on_screen(&rt, &["team-strip", "team-stop"]);

    pump(&mut rt, limit, |app| !app.core.any_busy());
    let reply = |app: &App| {
        app.core.messages(channel).iter().find_map(|m| match &m.body {
            MessageBody::Agent { text } => Some(text.clone()),
            _ => None,
        })
    };
    assert!(reply(&rt.state).is_some_and(|r| r.contains(expected)), "reply: {:?}", reply(&rt.state));
    drop(rt);

    let reopened = runtime(open(&db));
    assert_eq!(reopened.state.selected, Some(channel), "the first channel opens on start");
    let first = reopened.state.core.messages(channel).first().map(|m| m.body.clone());
    assert_eq!(first, Some(MessageBody::user(prompt)));
    assert!(reply(&reopened.state).is_some_and(|r| r.contains(expected)));
    assert_on_screen(&reopened, &["message-1", "message-2"]);
}

/// A handoff from the window: the user asks Rusa in a channel, Rusa hands off through the team
/// tools, and Dato answers, all on screen.
#[test]
fn a_handoff_shows_up_in_the_channel() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    let mut app = App::new(core);
    let rusa = add_agent(&mut app, "Rusa", fake(), dir.path());
    let dato = add_agent(&mut app, "Dato", fake(), dir.path());
    let spec = ChannelSpec { name: "harvest".into(), topic: String::new(), members: vec![rusa, dato], lead: None };
    let Ok(Outcome::ChannelCreated(harvest)) = app.core.execute(Command::CreateChannel { spec }) else {
        panic!("channel")
    };
    app.open_channel(harvest);
    let mut rt = runtime(app);

    let text = format!("@Rusa over to Dato\nmcp handoff {}", serde_json::json!({ "to": "Dato", "task": "Check it" }));
    set(&mut rt, |app| app.composer = TextEdit::new(&text));
    press(&mut rt, "send");
    pump(&mut rt, Duration::from_secs(20), |app| {
        !app.core.any_busy() && app.core.messages(harvest).iter().any(|m| m.author.agent() == Some(dato))
    });
    let messages = rt.state.core.messages(harvest);
    let handoff = messages.iter().find(|m| matches!(m.body, MessageBody::Handoff { .. }));
    let Some(handoff) = handoff else { panic!("no handoff in the channel") };
    let key = format!("message-{}", handoff.id.0);
    assert_on_screen(&rt, &[key.as_str()]);
}

/// The window on a server: connect with an invite link, work with the team as a member, then
/// disconnect back to this computer's workspace.
#[test]
fn the_window_connects_to_a_server_and_back() {
    let server = rtveli_server::test_support::demo_server();
    let dir = tempfile::tempdir().unwrap();
    let places = Places::new(dir.path().to_path_buf(), false);
    let (here, _) = places.open_here(Arc::new(|| {})).unwrap();
    let mut rt = runtime(App::with(Box::new(here), Some(places.clone())));
    assert_on_screen(&rt, &["rail-settings", "rail-new"]);

    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-tab-workspace");
    press(&mut rt, "open-connect");
    set(&mut rt, |app| app.connect.link = TextEdit::new("not a link"));
    press(&mut rt, "connect-save");
    assert!(rt.state.connect.error.as_deref().is_some_and(|e| e.contains("isn't an invite link")));
    let link = server.link(&server.member);
    set(&mut rt, |app| app.connect.link = TextEdit::new(&link));
    press(&mut rt, "connect-save");
    assert_eq!(rt.state.pane, Pane::Chat, "connected: {:?}", rt.state.connect.error);
    assert!(places.saved_link().is_some(), "the next start goes back there");
    assert!(rt.find("rail-new").is_none() && rt.find("edit-channel").is_none(), "members don't manage");
    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-tab-workspace");
    assert_on_screen(&rt, &["server", "disconnect"]);
    press(&mut rt, "rail-chats");

    let booking = rt.state.core.channels().iter().find(|c| c.name() == "booking-app").map(|c| c.id).unwrap();
    let giorgi = rt.state.core.agents().iter().find(|a| a.name() == "Giorgi").map(|a| a.id).unwrap();
    press(&mut rt, &format!("channel-{}", booking.0));
    set(&mut rt, |app| app.composer = TextEdit::new("@Giorgi fix the failing booking test"));
    press(&mut rt, "send");
    pump(&mut rt, Duration::from_secs(20), |app| {
        app.core
            .messages(booking)
            .iter()
            .any(|m| m.author.agent() == Some(giorgi) && matches!(m.body, MessageBody::Agent { .. }))
    });

    press(&mut rt, "rail-settings");
    press(&mut rt, "disconnect");
    assert_eq!(rt.state.core.place(), rtveli_core::Place::Here);
    assert!(places.saved_link().is_none());
    press(&mut rt, "rail-settings");
    assert_on_screen(&rt, &["open-connect"]);
}

/// Export chat, in the details' more menu: it asks where, then saves the chat as Markdown.
#[test]
fn a_chat_is_saved_as_markdown() {
    let dir = tempfile::tempdir().unwrap();
    let mut rt = preview(scenes::team);
    press(&mut rt, "details-more");
    press(&mut rt, "export-chat");
    let asked = rt.file_dialog().map(|(kind, options)| (kind, options.file_name.clone()));
    assert_eq!(asked, Some((rune::FileDialogKind::Save, Some("harvest.md".to_string()))));
    let path = dir.path().join("harvest.md");
    set(&mut rt, |app| app.save_chat(&path));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("# #harvest\n\nOpen the autumn bookings by Friday\n"), "{text}");
    assert!(text.contains("**Rusa** · "), "{text}");
}

/// Settings → Workspace backs this computer's workspace up, and restores a backup (which asks
/// first), setting what was there aside.
#[test]
fn a_backup_is_made_and_restored_from_settings() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::new(dir.path().join("data"), false);
    let (here, _) = places.open_here(Arc::new(|| {})).unwrap();
    let mut app = App::with(Box::new(here), Some(places.clone()));
    let spec = |name: &str| AgentSpec {
        name: name.into(),
        provider: fake(),
        folder: dir.path().join(name),
        ..AgentSpec::default()
    };
    app.core.execute(Command::CreateAgent { spec: spec("Rusa") }).unwrap();
    let mut rt = runtime(app);
    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-tab-workspace");
    assert_on_screen(&rt, &["backups", "backup-make", "backup-restore"]);
    press(&mut rt, "backup-make");
    assert_eq!(rt.file_dialog().map(|(kind, _)| kind), Some(rune::FileDialogKind::Folder));
    let backups = dir.path().join("backups");
    set(&mut rt, |app| app.back_up_into(&backups));
    assert_eq!(rt.state.backup.error, None);
    assert!(rt.find("backup-done").is_some(), "{:?}", rt.state.backup.done);
    let made = std::fs::read_dir(&backups).unwrap().next().unwrap().unwrap().path();
    assert!(made.file_name().unwrap().to_string_lossy().starts_with("Rtveli backup "));

    // Something added after the backup goes away when it's restored, and is kept aside.
    set(&mut rt, |app| {
        app.core.execute(Command::CreateAgent { spec: spec("Later") }).unwrap();
    });
    set(&mut rt, |app| app.pick_backup(dir.path().to_path_buf()));
    assert!(rt.state.backup.error.as_deref().is_some_and(|e| e.contains("isn't a Rtveli backup")));
    // A draft here is for this workspace's chat; the restored one numbers its chats its own way.
    let later = rt.state.core.agents().iter().find(|a| a.name() == "Later").map(|a| a.id).unwrap();
    let later_chat = rt.state.core.direct_channel(later).unwrap();
    press(&mut rt, "rail-chats");
    press(&mut rt, &format!("agent-{}", later.0));
    set(&mut rt, |app| app.composer = TextEdit::new("Only for Later"));
    rt.frame(2.5);
    rt.frame(1.0 / 60.0);
    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-tab-workspace");
    assert!(places.drafts("local").contains_key(&later_chat), "kept before the restore");
    set(&mut rt, |app| app.pick_backup(made.clone()));
    assert_on_screen(&rt, &["backup-confirm", "backup-cancel"]);
    assert_eq!(rt.state.core.agents().len(), 2, "nothing changes before the second press");
    press(&mut rt, "backup-confirm-yes");
    let names: Vec<String> = rt.state.core.agents().iter().map(|a| a.name().to_string()).collect();
    assert_eq!(names, ["Rusa"]);
    let aside = std::fs::read_dir(places.data())
        .unwrap()
        .filter_map(Result::ok)
        .find(|e| e.file_name().to_string_lossy().starts_with("before-restore-"));
    assert!(aside.is_some_and(|e| e.path().join("rtveli.db").exists()), "what was there is kept");
    assert_on_screen(&rt, &["backup-done"]);
    assert!(places.drafts("local").is_empty(), "no draft lands in the restored workspace's chats");
    assert!(rt.state.composer.text.is_empty());
}

/// Settings on a server you own: its people, an invite whose link copies and signs them in,
/// and removing them (which asks first). Members see the people but can't change them, and their
/// list follows the owner's changes.
#[test]
fn owners_invite_and_remove_people_from_settings() {
    let server = rtveli_server::test_support::demo_server();
    let mut rt = runtime(App::new(connect(&server, &server.owner)));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let mut member = runtime(App::new(connect(&server, &server.member)));
    set(&mut member, |app| app.open_settings_tab(crate::app::SettingsTab::Workspace));

    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-tab-workspace");
    assert_eq!(rt.state.core.team().len(), 2);
    assert_on_screen(&rt, &["people", "invite-name", "invite"]);

    set(&mut rt, |app| app.people.name = TextEdit::new("Gio"));
    press(&mut rt, "invite");
    assert_eq!(rt.state.people.error, None);
    let gio = rt.state.core.team().iter().find(|p| p.name == "Gio").map(|p| p.id).unwrap();
    assert_on_screen(&rt, &["invited", "invited-copy", &format!("person-{}", gio.0)]);
    press(&mut rt, "invited-copy");
    let link = clipboard.text().map(|t| t.to_string()).unwrap_or_default();
    let joined = connect_link(&link).unwrap();
    assert_eq!(rtveli_core::Workspace::place(&joined).me().map(|p| p.name.clone()).as_deref(), Some("Gio"));
    pump(&mut member, Duration::from_secs(20), |app| app.core.team().iter().any(|p| p.id == gio));
    assert_on_screen(&member, &[&format!("person-{}", gio.0)]);

    let remove = format!("person-remove-{}", gio.0);
    press(&mut rt, &remove);
    assert!(rt.state.core.team().iter().any(|p| p.id == gio), "the first press asks");
    press(&mut rt, &remove);
    assert!(rt.state.core.team().iter().all(|p| p.id != gio));
    assert!(connect_link(&link).is_err(), "their link stops working");
    pump(&mut member, Duration::from_secs(20), |app| app.core.team().iter().all(|p| p.id != gio));

    // The link goes once you leave the part.
    press(&mut rt, "settings-tab-general");
    assert!(rt.state.people.invited.is_none());

    assert!(member.find("invite").is_none() && member.find("invite-name").is_none(), "members don't invite");
    let me = member.state.core.place().me().map(|p| p.id).unwrap();
    assert!(member.find(&format!("person-remove-{}", me.0)).is_none());
}

/// Webhooks from desktop Settings: make one for an agent (its address shows once, and works),
/// then delete it (which asks first).
#[test]
fn owners_make_and_delete_webhooks_from_settings() {
    let server = rtveli_server::test_support::demo_server();
    let mut rt = runtime(App::new(connect(&server, &server.owner)));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-tab-webhooks");
    assert_on_screen(&rt, &["hooks", "hook-name", "hook-create"]);

    press(&mut rt, "hook-create");
    assert!(rt.state.hooks.error.is_some(), "a webhook needs a name");
    let giorgi = rt.state.core.agents().iter().find(|a| a.name() == "Giorgi").map(|a| a.id).unwrap();
    set(&mut rt, |app| app.hooks.name = TextEdit::new("GitHub issues"));
    press(&mut rt, &format!("hook-assignee-{}", giorgi.0));
    press(&mut rt, "hook-start");
    assert!(rt.state.hooks.start);
    press(&mut rt, "hook-create");
    assert_eq!(rt.state.hooks.error, None);
    let hook = rt.state.core.hooks().iter().find(|h| h.spec.name == "GitHub issues").cloned().unwrap();
    assert_eq!((hook.spec.assignee, hook.spec.start), (Some(giorgi), true));
    press(&mut rt, "hook-made-copy");
    let address = clipboard.text().map(|t| t.to_string()).unwrap_or_default();
    assert!(address.starts_with(&format!("{}/api/hooks/", server.url)), "{address}");

    // Posting to it puts a task on the board.
    let posted = ureq::post(&address).send_json(serde_json::json!({ "title": "Flaky login test" })).unwrap();
    assert!(posted.status().is_success());
    pump(&mut rt, Duration::from_secs(20), |app| app.core.tasks().iter().any(|t| t.spec.title == "Flaky login test"));

    let delete = format!("hook-delete-{}", hook.id.0);
    press(&mut rt, &delete);
    assert!(!rt.state.core.hooks().is_empty(), "the first press asks");
    press(&mut rt, &delete);
    assert!(rt.state.core.hooks().iter().all(|h| h.id != hook.id));
    let gone = ureq::post(&address).send_json(serde_json::json!({ "title": "x" }));
    assert!(matches!(gone, Err(ureq::Error::StatusCode(404))), "its address stops working: {gone:?}");
}

fn connect(server: &rtveli_server::test_support::TestServer, token: &str) -> rtveli_remote::Remote {
    connect_link(&server.link(token)).unwrap()
}

fn connect_link(link: &str) -> Result<rtveli_remote::Remote, String> {
    let link = rtveli_remote::Link::parse(link).map_err(|e| e.to_string())?;
    rtveli_remote::Remote::connect(link, Arc::new(|| {})).map_err(|e| e.to_string())
}

/// A git repository with one commit (`app.txt`), in `dir`.
fn git_repo(dir: &Path) -> std::path::PathBuf {
    let repo = dir.join("app");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git").arg("-C").arg(&repo).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.email", "test@example.com"]);
    git(&["config", "user.name", "Test"]);
    git(&["config", "commit.gpgsign", "false"]);
    std::fs::write(repo.join("app.txt"), "one\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "first"]);
    repo
}

/// An isolated fake agent working in `repo`.
fn isolated(app: &mut App, name: &str, repo: &Path) -> AgentId {
    let spec = AgentSpec {
        name: name.into(),
        provider: fake(),
        folder: repo.to_path_buf(),
        isolated: true,
        ..AgentSpec::default()
    };
    match app.core.execute(Command::CreateAgent { spec }) {
        Ok(Outcome::AgentCreated(id)) => id,
        other => panic!("create: {other:?}"),
    }
}

/// An agent on a branch of its own: what it writes lands on its branch, and the chat says so.
#[test]
fn an_isolated_agents_branch_shows_in_its_chat() {
    let dir = tempfile::tempdir().unwrap();
    let repo = git_repo(dir.path());
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    let rusa = isolated(&mut app, "Rusa", &repo);
    app.open_agent(rusa);
    let mut rt = runtime(app);
    set(&mut rt, |app| app.composer = TextEdit::new("write app.txt changed"));
    press(&mut rt, "send");
    pump(&mut rt, Duration::from_secs(20), |app| !app.core.any_busy());

    let branch = rt.state.core.branch_of(rusa).unwrap();
    assert_eq!((branch.name.as_str(), branch.base.as_str(), branch.changes.files), ("rtveli/rusa", "main", 1));
    assert_eq!(std::fs::read_to_string(repo.join("app.txt")).unwrap(), "one\n", "your checkout is untouched");
    assert_on_screen(&rt, &["branch"]);
}

/// A branch's pull request shows in Changes with how its checks stand, as GitHub last said.
#[cfg(unix)]
#[test]
fn changes_show_the_pull_request_and_its_checks() {
    let dir = tempfile::tempdir().unwrap();
    let repo = git_repo(dir.path());
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    let rusa = isolated(&mut app, "Rusa", &repo);
    let channel = app.core.direct_channel(rusa).unwrap();
    app.core.execute(Command::send(channel, "write app.txt from Rusa")).unwrap();
    let answer = dir.path().join("pr.json");
    std::fs::write(&answer, r#"{"state":"OPEN","headRefOid":"abc","statusCheckRollup":[{"__typename":"CheckRun","name":"test","status":"COMPLETED","conclusion":"FAILURE"}]}"#).unwrap();
    let gh = dir.path().join("gh");
    std::fs::write(&gh, format!("#!/bin/sh\ncat '{}'\n", answer.display())).unwrap();
    std::fs::set_permissions(&gh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let core = app.core.local().unwrap();
    core.set_gh(gh);
    core.follow_pull_request(rusa, "https://github.com/acme/app/pull/7").unwrap();
    app.open_agent(rusa);
    let mut rt = runtime(app);
    pump(&mut rt, Duration::from_secs(20), |app| {
        !app.core.any_busy()
            && app.core.branch_of(rusa).and_then(|b| b.pull_request).is_some_and(|p| !p.failing.is_empty())
    });
    pump(&mut rt, Duration::from_secs(20), |app| !app.core.any_busy());

    press(&mut rt, "branch");
    assert_on_screen(&rt, &["pull-request", "pull-request-state", "pull-request-open"]);
    let state = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("pull-request-state")).and_then(|e| e.text);
    assert_eq!(state.as_deref(), Some("checks failing: test"));
}

/// Reviewing branches: open the changes from the chat, merge one, meet a conflict on the other
/// and offer a rebase, and discard (which asks first).
#[test]
fn branches_are_reviewed_merged_and_discarded_from_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let repo = git_repo(dir.path());
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    let rusa = isolated(&mut app, "Rusa", &repo);
    let dato = isolated(&mut app, "Dato", &repo);
    for (agent, text) in [(rusa, "write app.txt from Rusa"), (dato, "write app.txt from Dato")] {
        let channel = app.core.direct_channel(agent).unwrap();
        app.core.execute(Command::send(channel, text)).unwrap();
    }
    app.open_agent(rusa);
    let mut rt = runtime(app);
    pump(&mut rt, Duration::from_secs(20), |app| !app.core.any_busy());

    press(&mut rt, "branch");
    assert_eq!(rt.state.pane, Pane::Changes);
    let first_diff = format!("diff-{}-0", i64::MIN + rusa.0);
    assert_on_screen(&rt, &["changes", &first_diff, "changes-merge", "changes-pr", "changes-discard"]);
    press(&mut rt, "changes-merge");
    assert_eq!(std::fs::read_to_string(repo.join("app.txt")).unwrap(), "from Rusa\n");
    assert_on_screen(&rt, &["changes-empty"]);

    set(&mut rt, |app| app.open_changes(dato));
    press(&mut rt, "changes-merge");
    assert!(rt.state.changes.as_ref().unwrap().conflict);
    assert_on_screen(&rt, &["changes-error", "changes-rebase"]);

    press(&mut rt, "changes-discard");
    assert_on_screen(&rt, &["changes-confirm", "changes-cancel"]);
    assert_eq!(rt.state.core.branch_of(dato).unwrap().changes.files, 1, "nothing goes before the second press");
    press(&mut rt, "changes-confirm-yes");
    assert_eq!(rt.state.core.branch_of(dato).unwrap().changes.files, 0);

    // Asking to rebase posts the request in Dato's chat.
    set(&mut rt, |app| app.open_changes(dato));
    set(&mut rt, |app| {
        if let Some(view) = &mut app.changes {
            view.error = Some("These files changed on both sides: app.txt.".into());
            view.conflict = true;
        }
    });
    press(&mut rt, "changes-rebase");
    let channel = rt.state.core.direct_channel(dato).unwrap();
    assert_eq!(rt.state.selected, Some(channel));
    let asked = rt
        .state
        .core
        .messages(channel)
        .iter()
        .any(|m| matches!(&m.body, MessageBody::User { text, .. } if text.contains("git rebase main")));
    assert!(asked);
}

/// A page scrolls to its very end, margin included: the Providers list's last row comes up
/// clear of the window's bottom edge, not flush against it (or cut off, with nothing to scroll).
#[test]
fn settings_scroll_to_their_end_margin_and_all() {
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    scenes::team(&mut app);
    // Opening Providers looks for Browse, and its answer adds a line to the last row: a pretend
    // Browse answers the same on every computer, and the scrolling waits for it, or a slow
    // machine grows the page under a scroll that has already ended.
    app.core.local().unwrap().set_browse_work(Arc::new(PretendBrowse::default()));
    app.open_settings_tab(crate::app::SettingsTab::Providers);
    let height = 600.0;
    let mut rt = Runtime::new(app, ui::view, (1240.0, height), Env::new(true, 2.0));
    rt.poll = Some(poll);
    pump(&mut rt, Duration::from_secs(5), |app| app.core.browse_state().is_some());
    rt.frame(0.0);
    // The middle of what shows: the form's own runs past the window's foot.
    let (x, y) = rt.find("settings-page-providers-scroll").unwrap();
    rt.pointer_move(x, y);
    for _ in 0..20 {
        rt.wheel_xy(x, y, 0.0, -200.0);
        rt.frame(1.0 / 60.0);
    }
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    let last = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("browser-row")).unwrap().rect;
    let bottom = last[1] + last[3];
    assert!(bottom <= height - 20.0, "the last row ends at {bottom}, in a {height} window");
    assert_eq!(rt.scroll_at_bottom("settings-page-providers-form"), Some(true));
}

/// With a real mouse: the strip stays while the pointer travels from the reply up to it, a
/// click on Copy works, and the strip goes once the pointer leaves the reply.
#[test]
fn the_action_strip_follows_a_real_mouse() {
    let mut rt = preview(scenes::chat);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let turn = call(&rt, "t1");
    let (x, y) = rt.find(&format!("said-{}", turn.0)).unwrap();
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    let copy = format!("copy-{}", turn.0);
    let (cx, cy) = rt.find(&copy).unwrap_or_else(|| panic!("no strip under the pointer"));
    // The way there, a step at a time, as a hand moves.
    for i in 1..=12 {
        let t = i as f32 / 12.0;
        rt.pointer_move(x + (cx - x) * t, y + (cy - y) * t);
        rt.frame(1.0 / 60.0);
        assert!(rt.find(&copy).is_some(), "the strip went on the way to it, at step {i}");
    }
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.frame(1.0 / 60.0);
    let copied = clipboard.text().map(|t| t.to_string()).unwrap_or_default();
    assert!(copied.starts_with("Fixed."), "a click copies: {copied:?}");

    let (composer_x, composer_y) = rt.find("composer").unwrap();
    rt.pointer_move(composer_x, composer_y);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.find(&copy).is_none(), "the strip goes with the pointer");
}

/// Every scrolling part, in every scene and every part of Settings, in a short window: wheeled to
/// its end, nothing inside it is still cut off at its bottom edge. Padding on a scroller itself,
/// or a list stretched to the scroller's height, fails this.
#[test]
fn every_scroller_reaches_its_end() {
    /// The least room left under the last thing, scrolled to the end.
    const MARGIN: f32 = 6.0;
    // An open popover holds the wheel, as it should: the model picker's, the palette's, the
    // shortcut sheet's, the workflow canvas's "Add a step" menu, a step's Insert field menu, and
    // every open menu's.
    type Case = (String, Box<dyn Fn(&mut App)>);
    let mut cases: Vec<Case> = scenes::SCENES
        .iter()
        .filter(|(name, _)| {
            !matches!(
                *name,
                "model-picker"
                    | "palette"
                    | "shortcuts"
                    | "workflow-kinds-narrow"
                    | "workflow-fields"
                    | "update-notice"
            ) && !name.ends_with("-menu")
        })
        .map(|&(name, scene)| (name.to_string(), Box::new(scene) as Box<dyn Fn(&mut App)>))
        .collect();
    for tab in crate::app::SettingsTab::ALL {
        cases.push((
            format!("settings-{}", tab.id()),
            Box::new(move |app: &mut App| {
                scenes::team(app);
                app.open_settings_tab(tab);
            }),
        ));
    }
    for (name, scene) in cases {
        let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
        scene(&mut app);
        let mut rt = Runtime::new(app, ui::view, (1240.0, 360.0), Env::new(true, 2.0));
        rt.poll = Some(poll);
        rt.frame(0.0);
        let scrollers: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key.filter(|k| k == "conversation" || k == "details-body" || k.ends_with("-scroll")))
            .collect();
        for key in scrollers {
            let Some((x, y)) = rt.find(&key) else { continue };
            for _ in 0..30 {
                rt.wheel(x, y, -400.0);
                rt.frame(1.0 / 60.0);
            }
            for _ in 0..10 {
                rt.frame(1.0 / 60.0);
            }
            let elements = rt.elements();
            let Some(scroller) = elements.iter().find(|e| e.key.as_deref() == Some(key.as_str())) else { continue };
            let bottom = scroller.visible[1] + scroller.visible[3];
            let inside = format!("{}/", scroller.path);
            // What the content wrapper holds: two levels in, past the padding. A scroller inside
            // it (an update's notes in About) clips its own content, and isn't this one's.
            let content = |e: &&rune::ElementInfo| {
                e.path.strip_prefix(&inside).is_some_and(|rest| rest.contains('/') && !rest.contains("-scroll-area/"))
                    && !e.exiting
            };
            let short: Vec<String> = elements
                .iter()
                .filter(content)
                .filter(|e| e.rect[3] > 0.0 && e.rect[1] + e.rect[3] > bottom - MARGIN)
                .map(|e| format!("{} ({:?})", e.key.clone().unwrap_or_else(|| e.path.clone()), e.rect))
                .collect();
            assert!(short.is_empty(), "{name}: {key} ends flush or cut off at its bottom, at {bottom}: {short:?}");
        }
    }
}

/// Scrolling to the top of a long chat brings its older messages in front, a page at a time,
/// without moving what you were reading, until the first message.
#[test]
fn scrolling_up_loads_older_messages() {
    let server = rtveli_server::test_support::demo_server_with(rtveli_server::limits::Rates::unlimited());
    let mut remote = connect(&server, &server.owner);
    // A channel of its own: the demo's channels start with history in them.
    let spec = ChannelSpec { name: "notes".into(), topic: String::new(), members: Vec::new(), lead: None };
    let Ok(Outcome::ChannelCreated(notes)) =
        rtveli_core::Workspace::execute(&mut remote, Command::CreateChannel { spec })
    else {
        panic!("a channel")
    };
    for i in 0..420 {
        rtveli_core::Workspace::execute(&mut remote, Command::send(notes, format!("note {i}"))).unwrap();
    }
    let mut app = App::new(remote);
    app.open_channel(notes);
    let mut rt = runtime(app);
    let frames = |rt: &mut Runtime<App>| {
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
    };
    frames(&mut rt);
    let held = |rt: &Runtime<App>| rt.state.core.messages(notes).len();
    assert_eq!(held(&rt), 300);
    assert!(!visible(&rt, "earlier"), "far below, at the latest");

    let first = rt.state.core.messages(notes)[0].id;
    let (x, y) = rt.find("conversation").unwrap();
    for _ in 0..200 {
        rt.wheel(x, y, 2_000.0);
        rt.frame(1.0 / 60.0);
        if held(&rt) > 300 {
            break;
        }
    }
    frames(&mut rt);
    assert_eq!(held(&rt), 400, "reaching the top loaded a page");
    assert!(visible(&rt, &format!("message-{}", first.0)), "what was at the top is still on screen");
    assert!(!visible(&rt, "earlier"), "and the next page waits above it");

    for _ in 0..200 {
        rt.wheel(x, y, 2_000.0);
        rt.frame(1.0 / 60.0);
        if held(&rt) > 400 {
            break;
        }
    }
    frames(&mut rt);
    assert_eq!(held(&rt), 420);
    assert!(!rt.state.core.has_earlier(notes));
    assert!(rt.find("earlier").is_none(), "that was the first message");
}

/// A search hit from long ago, before what the chat holds: going to it brings everything back
/// to it, and it shows, marked.
#[test]
fn search_goes_to_messages_from_long_ago() {
    let server = rtveli_server::test_support::demo_server_with(rtveli_server::limits::Rates::unlimited());
    let mut remote = connect(&server, &server.owner);
    let docs = rtveli_core::Workspace::channels(&remote).iter().find(|c| c.name() == "docs").map(|c| c.id).unwrap();
    rtveli_core::Workspace::execute(&mut remote, Command::send(docs, "the zebra migration plan")).unwrap();
    for i in 0..450 {
        rtveli_core::Workspace::execute(&mut remote, Command::send(docs, format!("note {i}"))).unwrap();
    }
    let mut app = App::new(remote);
    app.open_channel(docs);
    let mut rt = runtime(app);
    assert_eq!(rt.state.core.messages(docs).len(), 300);

    key(&mut rt, rune::Key::Command('k'), true);
    set(&mut rt, |app| {
        if let Some(palette) = &mut app.palette {
            palette.query = TextEdit::new("zebra");
        }
        app.palette_edited();
    });
    let items = rt.state.palette_items();
    let Some(hit) = items.iter().position(|i| matches!(i.target, crate::app::Target::Message(_))) else {
        panic!("no message found: {items:?}")
    };
    press(&mut rt, &format!("palette-item-{hit}"));
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let marked = rt.state.highlight.unwrap_or_else(|| panic!("nothing marked"));
    assert!(rt.state.core.messages(docs).iter().any(|m| m.id == marked), "brought back to it");
    assert!(rt.state.core.messages(docs).len() < 300 + 200, "in one reach, not every page");
    assert!(visible(&rt, &format!("message-{}", marked.0)), "and it shows");
}

/// A message with a picture and a file. `send` puts them in the open chat.
fn send_files(
    rt: &mut Runtime<App>,
    send: impl FnOnce(&mut App) -> (Attachment, Attachment),
) -> (Attachment, Attachment) {
    let sent = send(&mut rt.state);
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    sent
}

/// What a picture attachment holds: a real PNG.
fn png() -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/shots/chat.png")).unwrap()
}

fn attach_and_send(app: &mut App) -> (Attachment, Attachment) {
    let channel = app.selected.unwrap();
    let picture = app.core.attach("login.png", &png()).unwrap();
    let notes = app.core.attach("notes.txt", b"ship it").unwrap();
    let attachments = vec![picture.id, notes.id];
    app.core
        .execute(Command::Send {
            channel,
            text: "here".into(),
            attachments,
            reply_to: None,
            model: None,
            plan: false,
            thread: None,
        })
        .unwrap();
    (picture, notes)
}

/// The attachment element of the last message holding `attachment`.
fn attachment_key(rt: &Runtime<App>, attachment: &Attachment) -> String {
    let channel = rt.state.selected.unwrap();
    let message = rt
        .state
        .core
        .messages(channel)
        .iter()
        .rev()
        .find(|m| m.body.attachments().iter().any(|a| a.id == attachment.id));
    let message = message.unwrap_or_else(|| panic!("no message with {}", attachment.name));
    let i = message.body.attachments().iter().position(|a| a.id == attachment.id).unwrap();
    format!("attachment-{}-{i}", message.id.0)
}

fn opened(rt: &Runtime<App>) -> Vec<std::path::PathBuf> {
    let crate::app::Opener::Record(opened) = &rt.state.opener else { panic!("opened for real") };
    opened.clone()
}

/// On this computer: a picture shows as itself and a file as a chip, and each opens in its app.
#[test]
fn attachments_show_and_open_here() {
    let mut rt = preview(scenes::chat);
    let (picture, notes) = send_files(&mut rt, attach_and_send);
    let thumb = attachment_key(&rt, &picture);
    pump(&mut rt, Duration::from_secs(10), |app| app.thumbnail(&picture).is_some());
    assert!(visible(&rt, &thumb));
    let (w, _) = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(thumb.as_str()))
        .map(|e| (e.rect[2], e.rect[3]))
        .unwrap();
    assert_eq!(w, crate::app::THUMBNAIL_WIDTH, "a picture, not a chip");

    let chip = attachment_key(&rt, &notes);
    press(&mut rt, &thumb);
    press(&mut rt, &chip);
    assert_eq!(opened(&rt), vec![picture.path.clone(), notes.path.clone()]);
}

/// On a server: the picture comes here in the background and shows; opening a file brings it here
/// first. The server's own paths are never opened.
#[test]
fn attachments_from_a_server_come_here_to_show_and_open() {
    let server = rtveli_server::test_support::demo_server();
    let mut app = App::new(connect(&server, &server.owner));
    let docs = app.core.channels().iter().find(|c| c.name() == "docs").map(|c| c.id).unwrap();
    app.open_channel(docs);
    let mut rt = runtime(app);
    let (picture, notes) = send_files(&mut rt, attach_and_send);
    pump(&mut rt, Duration::from_secs(20), |app| {
        app.core.messages(docs).iter().any(|m| m.body.attachments().len() == 2)
    });
    pump(&mut rt, Duration::from_secs(20), |app| app.thumbnail(&picture).is_some());
    let thumb = attachment_key(&rt, &picture);
    assert!(visible(&rt, &thumb));

    let chip = attachment_key(&rt, &notes);
    press(&mut rt, &chip);
    let opened = opened(&rt);
    assert_eq!(opened.len(), 1);
    assert_ne!(opened[0], notes.path, "a copy here, not the server's file");
    assert_eq!(std::fs::read(&opened[0]).unwrap(), b"ship it");
}

/// An agent that falls over twice in a row shows it stopped with its work waiting, and Restart
/// gets it going again.
#[test]
fn an_agent_that_stopped_twice_is_restarted_from_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    let spec =
        AgentSpec { name: "Rusa".into(), provider: fake(), folder: dir.path().to_path_buf(), ..AgentSpec::default() };
    let Ok(Outcome::AgentCreated(rusa)) = app.core.execute(Command::CreateAgent { spec }) else { panic!("no agent") };
    app.open_agent(rusa);
    let mut rt = runtime(app);
    set(&mut rt, |app| app.composer = TextEdit::new("[crash:2] fix the failing test"));
    press(&mut rt, "send");
    let stopped = format!("team-{}", rusa.0);
    pump(&mut rt, Duration::from_secs(20), |app| {
        let channel = app.selected.unwrap();
        app.core.status(rusa, channel) == rtveli_core::Status::Stopped && app.core.queued(rusa, channel) == 1
    });
    rt.frame(1.0 / 60.0);
    assert!(visible(&rt, &stopped), "the strip says it stopped");

    press(&mut rt, &format!("restart-{}", rusa.0));
    pump(&mut rt, Duration::from_secs(20), |app| {
        let channel = app.selected.unwrap();
        !app.core.any_busy()
            && app.core.messages(channel).iter().any(|m| m.body.text().is_some_and(|t| t.contains("started it again")))
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find(&stopped).is_none(), "and it's going again");
}

/// A turn shows what it spent; Usage adds it up, and pricing the model there makes
/// the next turn cost money.
#[test]
fn usage_shows_what_turns_spent_and_prices_make_it_money() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    let spec =
        AgentSpec { name: "Rusa".into(), provider: fake(), folder: dir.path().to_path_buf(), ..AgentSpec::default() };
    let Ok(Outcome::AgentCreated(rusa)) = app.core.execute(Command::CreateAgent { spec }) else { panic!("no agent") };
    app.open_agent(rusa);
    let mut rt = runtime(app);
    let ask = |rt: &mut Runtime<App>, text: &str| {
        set(rt, |app| app.composer = TextEdit::new(text));
        press(rt, "send");
        pump(rt, Duration::from_secs(20), |app| {
            let channel = app.selected.unwrap();
            !app.core.any_busy() && app.core.messages(channel).last().is_some_and(|m| m.spent.is_some())
        });
    };
    ask(&mut rt, "fix the failing test");
    let channel = rt.state.selected.unwrap();
    let first = rt.state.core.messages(channel).iter().find(|m| m.author.agent() == Some(rusa)).map(|m| m.id).unwrap();
    let spent = format!("spent-{}", first.0);
    assert!(rt.find(&spent).is_some(), "the turn says what it spent");

    press(&mut rt, "rail-usage");
    assert!(rt.find("left").is_none(), "Usage takes the list's place, as the Marketplace does");
    assert_on_screen(
        &rt,
        &["usage-total-label", "usage-days", "usage-day-29", "usage-model-custom-default", "price-new"],
    );
    assert_eq!(rt.state.usage.report.as_ref().map(|r| r.total.tokens.total()), Some(1_500));
    assert_eq!(text_of(&rt, "usage-total-label").as_deref(), Some("1.5k tokens"), "no price, so no money yet");
    assert!(rt.find("price-form").is_none(), "the form waits to be asked for");

    press(&mut rt, "usage-price-custom-default");
    assert_on_screen(&rt, &["price-form", "price-cancel"]);
    assert_eq!(rt.state.usage.form.model.text, "custom/default");
    set(&mut rt, |app| {
        app.usage.form.input = TextEdit::new("3");
        app.usage.form.output = TextEdit::new("abc");
    });
    press(&mut rt, "price-save");
    assert!(rt.state.usage.form.error.is_some(), "prices are numbers");
    set(&mut rt, |app| app.usage.form.output = TextEdit::new("$15"));
    press(&mut rt, "price-save");
    assert_eq!(rt.state.usage.form.error, None);
    assert_on_screen(&rt, &["usage-unprice-custom-default", "price-new"]);
    assert!(rt.find("price-form").is_none(), "saved, the form closes");

    press(&mut rt, "rail-chats");
    set(&mut rt, |app| app.open_agent(rusa));
    ask(&mut rt, "and the docs");
    let last = rt.state.core.messages(channel).last().and_then(|m| m.spent).unwrap();
    assert_eq!(last.cost_micros, Some(3_000 + 600 + 4_500), "1,000 fresh and 200 cached at $3, 300 at $15");
}

/// A budget set in Usage holds the agent's next turn once it's reached; the chat says
/// so, and "Continue once" lets one more through.
#[test]
fn a_budget_holds_work_and_continue_once_lets_one_turn_through() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    let spec =
        AgentSpec { name: "Rusa".into(), provider: fake(), folder: dir.path().to_path_buf(), ..AgentSpec::default() };
    let Ok(Outcome::AgentCreated(rusa)) = app.core.execute(Command::CreateAgent { spec }) else { panic!("no agent") };
    let mut rt = runtime(app);

    press(&mut rt, "rail-usage");
    assert_on_screen(&rt, &["budgets", "budget-new"]);
    assert!(rt.find("budget-form").is_none(), "the form waits to be asked for");
    press(&mut rt, "budget-new");
    assert_on_screen(&rt, &["budget-form", "budget-scope-workspace", "budget-cancel"]);
    press(&mut rt, &format!("budget-scope-{}", rusa.0));
    set(&mut rt, |app| app.usage.budget.amount = TextEdit::new("lots"));
    press(&mut rt, "budget-save");
    assert!(rt.state.usage.budget.error.is_some(), "an amount is a number");
    set(&mut rt, |app| app.usage.budget.amount = TextEdit::new("1.5k"));
    press(&mut rt, "budget-save");
    assert_eq!(rt.state.usage.budget.error, None);
    let row = format!("budget-{}", rusa.0);
    assert_on_screen(&rt, &[row.as_str(), "budget-new"]);
    assert!(rt.find("budget-form").is_none(), "saved, the form closes");
    let budgets = &rt.state.usage.report.as_ref().unwrap().budgets;
    assert_eq!(budgets.len(), 1);
    assert_eq!(budgets[0].budget.limit, rtveli_core::model::Limit::Tokens(1_500));

    press(&mut rt, "rail-chats");
    set(&mut rt, |app| app.open_agent(rusa));
    let channel = rt.state.selected.unwrap();
    let replies = |app: &App| app.core.messages(channel).iter().filter(|m| m.author.agent() == Some(rusa)).count();
    let send = |rt: &mut Runtime<App>, text: &str| {
        set(rt, |app| app.composer = TextEdit::new(text));
        press(rt, "send");
    };
    send(&mut rt, "fix the failing test");
    pump(&mut rt, Duration::from_secs(20), |app| !app.core.any_busy() && replies(app) == 1);

    // 1,500 spent: the next one waits, and the chat says why.
    send(&mut rt, "and the docs");
    let held = format!("team-{}", rusa.0);
    let once = format!("continue-once-{}", rusa.0);
    pump(&mut rt, Duration::from_secs(5), |app| app.core.budget_hold(rusa).is_some());
    rt.frame(1.0 / 60.0);
    assert_on_screen(&rt, &[held.as_str(), once.as_str()]);
    assert_eq!(replies(&rt.state), 1, "it didn't start");

    press(&mut rt, &once);
    pump(&mut rt, Duration::from_secs(20), |app| !app.core.any_busy() && replies(app) == 2);
    rt.frame(1.0 / 60.0);
    assert!(rt.find(&held).is_none(), "nothing waits now");

    // Removed, nothing holds it.
    press(&mut rt, "rail-usage");
    press(&mut rt, &format!("budget-remove-{}", rusa.0));
    assert_eq!(rt.state.usage.report.as_ref().unwrap().budgets.len(), 1, "the first press only asks");
    press(&mut rt, &format!("budget-remove-{}", rusa.0));
    assert!(rt.state.usage.report.as_ref().unwrap().budgets.is_empty());
    press(&mut rt, "rail-chats");
    set(&mut rt, |app| app.open_agent(rusa));
    send(&mut rt, "and the changelog");
    pump(&mut rt, Duration::from_secs(20), |app| !app.core.any_busy() && replies(app) == 3);
}

/// An agent's question shows as a card; pressing an answer marks it and the agent hears it.
#[test]
fn a_question_card_takes_an_answer_and_the_agent_hears_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    let mut app = App::new(core);
    let spec =
        AgentSpec { name: "Rusa".into(), provider: fake(), folder: dir.path().to_path_buf(), ..AgentSpec::default() };
    let Ok(Outcome::AgentCreated(rusa)) = app.core.execute(Command::CreateAgent { spec }) else { panic!("no agent") };
    app.open_agent(rusa);
    let mut rt = runtime(app);
    set(&mut rt, |app| {
        app.composer = TextEdit::new(r#"mcp ask_person {"question": "Ship on Friday?", "options": ["Yes", "Not yet"]}"#)
    });
    press(&mut rt, "send");
    pump(&mut rt, Duration::from_secs(20), |app| {
        let channel = app.selected.unwrap();
        !app.core.any_busy()
            && app.core.messages(channel).iter().any(|m| matches!(m.body, MessageBody::Question { .. }))
    });
    let channel = rt.state.selected.unwrap();
    let id =
        rt.state.core.messages(channel).iter().find(|m| matches!(m.body, MessageBody::Question { .. })).unwrap().id;
    assert_on_screen(&rt, &[&format!("question-{}-option-1", id.0), &format!("question-{}-text", id.0)]);

    press(&mut rt, &format!("question-{}-option-1", id.0));
    pump(&mut rt, Duration::from_secs(20), |app| {
        !app.core.any_busy()
            && app
                .core
                .messages(channel)
                .iter()
                .any(|m| m.body.text().is_some_and(|t| t.contains("answered your question")))
    });
    assert_on_screen(&rt, &[&format!("question-{}-answered", id.0)]);
    assert!(rt.find(&format!("question-{}-option-0", id.0)).is_none(), "answered once");
}

/// MCP servers of an agent's own, from its page: a bad one is refused, a good one kept with the
/// agent, and removed again.
#[test]
fn an_agent_gets_mcp_servers_of_its_own_from_its_page() {
    let mut rt = preview(scenes::chat);
    let rusa = rt.state.core.agents().iter().find(|a| a.name() == "Rusa").map(|a| a.id).unwrap();
    set(&mut rt, |app| app.edit_agent(rusa));
    press(&mut rt, "agent-more");
    assert_on_screen(&rt, &["agent-mcp", "agent-mcp-name", "agent-mcp-source", "agent-mcp-add"]);

    set(&mut rt, |app| {
        app.agent_editor.mcp_name = TextEdit::new("rtveli");
        app.agent_editor.mcp_source = TextEdit::new("npx server");
    });
    press(&mut rt, "agent-mcp-add");
    assert!(rt.state.agent_editor.error.as_deref().is_some_and(|e| e.contains("another")), "rtveli is taken");
    set(&mut rt, |app| {
        app.agent_editor.mcp_name = TextEdit::new("github");
        app.agent_editor.mcp_source = TextEdit::new("npx -y @modelcontextprotocol/server-github");
    });
    press(&mut rt, "agent-mcp-add");
    set(&mut rt, |app| {
        app.agent_editor.mcp_name = TextEdit::new("docs");
        app.agent_editor.mcp_source = TextEdit::new("https://mcp.example.com/mcp");
    });
    press(&mut rt, "agent-mcp-add");
    assert_eq!(rt.state.agent_editor.error, None);
    assert_on_screen(&rt, &["agent-mcp-0", "agent-mcp-1"]);
    press(&mut rt, "agent-save");
    let kept: Vec<String> =
        rt.state.core.agent(rusa).unwrap().spec.mcp_servers.iter().map(|s| s.name.clone()).collect();
    assert_eq!(kept, ["github", "docs"]);

    set(&mut rt, |app| app.edit_agent(rusa));
    assert!(rt.state.agent_editor.more, "an agent with servers opens with them showing");
    press(&mut rt, "agent-mcp-remove-0");
    press(&mut rt, "agent-save");
    let kept: Vec<String> =
        rt.state.core.agent(rusa).unwrap().spec.mcp_servers.iter().map(|s| s.name.clone()).collect();
    assert_eq!(kept, ["docs"]);
}

/// Browse on a pretend computer: missing until set up, then connected.
#[derive(Default)]
struct PretendBrowse {
    installed: std::sync::Mutex<bool>,
}

impl rtveli_core::BrowseWork for PretendBrowse {
    fn locate(&self) -> Option<std::path::PathBuf> {
        self.installed.lock().unwrap().then(|| "/home/nino/.local/bin/browse".into())
    }
    fn install(&self) -> Result<std::path::PathBuf, String> {
        *self.installed.lock().unwrap() = true;
        Ok("/home/nino/.local/bin/browse".into())
    }
    fn finish(&self, _program: &std::path::Path) -> Result<(), String> {
        Ok(())
    }
    fn status(&self, _program: &std::path::Path) -> rtveli_agents::browse::BrowseStatus {
        rtveli_agents::browse::BrowseStatus {
            version: Some("0.1.5".into()),
            connected: true,
            unpaired: false,
            step: None,
        }
    }
    fn pause(&self) {}
}

#[test]
fn browse_is_set_up_with_one_button() {
    let mut rt = preview(scenes::chat);
    set(&mut rt, |app| app.core.local().unwrap().set_browse_work(Arc::new(PretendBrowse::default())));
    set(&mut rt, |app| app.open_settings_tab(crate::app::SettingsTab::Providers));
    pump(&mut rt, Duration::from_secs(5), |app| app.core.browse_state().is_some());
    rt.frame(1.0 / 60.0);
    let said = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("browser-state"))
            .and_then(|e| e.text)
            .unwrap_or_default()
    };
    assert_eq!(said(&rt), "Not installed.", "Providers looked at Browse when it opened");
    assert_on_screen(&rt, &["browser-setup"]);
    press(&mut rt, "browser-setup");
    pump(&mut rt, Duration::from_secs(5), |app| app.core.browse_state().is_some_and(|s| s.is_connected()));
    rt.frame(1.0 / 60.0);
    assert_eq!(said(&rt), "Connected to your browser (Browse 0.1.5).");
}

#[test]
fn an_agent_may_use_the_browser_from_its_page() {
    let mut rt = preview(scenes::chat);
    let rusa = rt.state.core.agents().iter().find(|a| a.name() == "Rusa").map(|a| a.id).unwrap();
    set(&mut rt, |app| app.edit_agent(rusa));
    press(&mut rt, "agent-more");
    press(&mut rt, "agent-browser");
    press(&mut rt, "agent-save");
    let spec = rt.state.core.agent(rusa).unwrap().spec.clone();
    assert!(spec.browser && !spec.browse, "the browser beside the chat");

    // Chrome through Browse instead: choosing it looks for Browse.
    set(&mut rt, |app| app.edit_agent(rusa));
    press(&mut rt, "agent-more");
    set(&mut rt, |app| app.core.local().unwrap().set_browse_work(Arc::new(PretendBrowse::default())));
    press(&mut rt, "agent-browse");
    assert!(rt.state.core.local().unwrap().browse_running(), "turning it on looks at Browse");
    pump(&mut rt, Duration::from_secs(5), |app| app.core.browse_state().is_some());
    rt.frame(1.0 / 60.0);
    assert_on_screen(&rt, &["agent-browse-state", "agent-browse-setup"]);
    press(&mut rt, "agent-save");
    assert!(rt.state.core.agent(rusa).unwrap().spec.uses_browse());

    // Off, Browse goes with it.
    set(&mut rt, |app| app.edit_agent(rusa));
    press(&mut rt, "agent-more");
    press(&mut rt, "agent-browser");
    press(&mut rt, "agent-save");
    let spec = rt.state.core.agent(rusa).unwrap().spec.clone();
    assert!(!spec.browser && !spec.browse);
}

/// Choosing a channel's lead, and the lead's plan under the message it answered: its tasks,
/// moving as they do, each opening when pressed.
#[test]
fn a_channel_lead_is_chosen_and_its_plan_shows_under_the_message() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    let mut app = App::new(core);
    let agent = |app: &mut App, name: &str| {
        let spec =
            AgentSpec { name: name.into(), provider: fake(), folder: dir.path().join(name), ..AgentSpec::default() };
        let Ok(Outcome::AgentCreated(id)) = app.core.execute(Command::CreateAgent { spec }) else { panic!("no agent") };
        id
    };
    let rusa = agent(&mut app, "Rusa");
    let dato = agent(&mut app, "Dato");
    let spec = ChannelSpec { name: "harvest".into(), topic: String::new(), members: vec![rusa, dato], lead: None };
    let Ok(Outcome::ChannelCreated(harvest)) = app.core.execute(Command::CreateChannel { spec }) else { panic!() };
    app.open_channel(harvest);
    let mut rt = runtime(app);

    set(&mut rt, |app| app.edit_channel());
    assert_on_screen(&rt, &["channel-lead", "lead-none"]);
    press(&mut rt, &format!("lead-{}", rusa.0));
    press(&mut rt, "channel-save");
    assert_eq!(rt.state.core.channel(harvest).and_then(|c| c.spec.lead), Some(rusa));
    assert_on_screen(&rt, &[&format!("lead-badge-{}", rusa.0)]);

    set(&mut rt, |app| {
        app.composer = TextEdit::new(
            "ship the login fix\nmcp create_task {\"title\": \"Fix the expiry check\", \"assignee\": \"Rusa\"}\nmcp create_task {\"title\": \"Review the fix\", \"assignee\": \"Dato\"}",
        )
    });
    press(&mut rt, "send");
    pump(&mut rt, Duration::from_secs(20), |app| !app.core.any_busy() && app.core.tasks().len() == 2);
    let asked = rt.state.core.tasks()[0].asked_in.unwrap();
    let review = rt.state.core.tasks()[1].id;
    assert_on_screen(&rt, &[&format!("plan-{}", asked.0), &format!("plan-task-{}", review.0)]);

    // The plan moves with the board.
    set(&mut rt, |app| {
        app.core.execute(Command::MoveTask { task: review, status: rtveli_core::model::TaskStatus::Done }).unwrap();
    });
    press(&mut rt, &format!("plan-task-{}", review.0));
    assert_eq!(rt.state.task_form.editing, Some(review), "it opens");
}

/// A branch that needs a review, from the window: the agent page sets it, Changes shows where
/// the review stands, Merge waits for an approval, asking for changes needs a note.
#[test]
fn a_branch_is_reviewed_and_merged_from_the_changes_pane() {
    let dir = tempfile::tempdir().unwrap();
    let repo = git_repo(dir.path());
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    let rusa = isolated(&mut app, "Rusa", &repo);
    app.edit_agent(rusa);
    let mut rt = runtime(app);
    press(&mut rt, "agent-more");
    press(&mut rt, "agent-needs-review");
    press(&mut rt, "agent-save");
    assert!(rt.state.core.agent(rusa).unwrap().spec.needs_review);

    set(&mut rt, |app| {
        let channel = app.core.direct_channel(rusa).unwrap();
        app.core.execute(Command::send(channel, "write app.txt changed")).unwrap();
    });
    pump(&mut rt, Duration::from_secs(20), |app| !app.core.any_busy());
    set(&mut rt, |app| app.open_changes(rusa));
    assert_on_screen(&rt, &["review", "review-status", "review-approve", "review-changes"]);
    press(&mut rt, "changes-merge");
    assert_eq!(std::fs::read_to_string(repo.join("app.txt")).unwrap(), "one\n", "Merge waits for a review");

    press(&mut rt, "review-changes");
    assert!(rt.state.changes.as_ref().and_then(|c| c.error.as_deref()).is_some_and(|e| e.contains("what to change")));
    set(&mut rt, |app| app.review_note = TextEdit::new("Looks right."));
    press(&mut rt, "review-approve");
    assert!(
        rt.state.core.branch_of(rusa).and_then(|b| b.review).is_some_and(|r| r.approved && r.note == "Looks right.")
    );
    press(&mut rt, "changes-merge");
    assert_eq!(std::fs::read_to_string(repo.join("app.txt")).unwrap(), "changed\n", "approved, it merges");
}

/// The text of the element keyed `key`, as laid out.
fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

/// The rail's + opens a menu of what can be made; choosing one closes it and opens its form.
#[test]
fn the_rail_plus_makes_channels_agents_tasks_and_workflows() {
    let mut rt = preview(scenes::chat);
    assert!(rt.find("new-agent").is_none(), "the menu is closed until + is pressed");
    press(&mut rt, "rail-new");
    assert_on_screen(&rt, &["new-channel", "new-agent", "new-task", "new-workflow"]);
    press(&mut rt, "new-agent");
    assert_eq!(rt.state.pane, Pane::AgentEditor);
    assert!(!rt.state.create_menu && rt.find("new-channel").is_none(), "choosing closes the menu");
    press(&mut rt, "rail-new");
    press(&mut rt, "create-scrim");
    assert!(!rt.state.create_menu, "a press outside closes it");

    // The keyboard works it too: Escape closes it, the arrows and Return choose from it.
    press(&mut rt, "rail-new");
    key(&mut rt, rune::Key::Escape, false);
    assert!(!rt.state.create_menu && rt.find("new-channel").is_none(), "Escape closes it");
    set(&mut rt, |app| app.discard_form());
    press(&mut rt, "rail-new");
    key(&mut rt, rune::Key::Down, false);
    key(&mut rt, rune::Key::Enter, false);
    assert!(!rt.state.create_menu, "Return chose a row");
    assert_ne!(rt.state.pane, Pane::Chat, "and its page opened");
    let titles: Vec<String> = {
        set(&mut rt, |app| app.discard_form());
        key(&mut rt, rune::Key::Command('k'), true);
        rt.state.palette_items().into_iter().map(|i| i.title).collect()
    };
    assert!(titles.contains(&"New task".to_string()), "the palette makes tasks too: {titles:?}");
}

/// The tile at the foot of the rail names the workspace; its menu goes to the workspace's
/// settings.
#[test]
fn the_rail_names_the_workspace_and_opens_its_settings() {
    let mut rt = preview(scenes::chat);
    let label = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("workspace-menu")).and_then(|e| e.label);
    assert_eq!(label.as_deref(), Some("This computer"));
    press(&mut rt, "workspace-menu");
    assert_on_screen(&rt, &["place-menu", "workspace-settings"]);
    press(&mut rt, "workspace-settings");
    assert_eq!((rt.state.pane, rt.state.settings_tab), (Pane::Settings, crate::app::SettingsTab::Workspace));
    assert!(!rt.state.workspace_menu);
    press(&mut rt, "workspace-menu");
    key(&mut rt, rune::Key::Escape, false);
    assert!(!rt.state.workspace_menu, "Escape closes it");
}

/// Above the composer, a row for each agent at work or holding a task of the latest plan, with
/// the step it's running; it folds to its header, and goes when nothing is under way.
#[test]
fn the_strip_above_the_composer_says_who_is_at_work() {
    let mut rt = preview(scenes::at_work);
    assert_on_screen(&rt, &["team-strip", "team-1", "team-2", "team-stop", "team-progress"]);
    let doing = text_of(&rt, "team-doing-2").unwrap_or_default();
    assert!(doing.contains("cargo test booking"), "Dato's running step: {doing:?}");
    assert_eq!(text_of(&rt, "team-progress").as_deref(), Some("1/2 done"));
    press(&mut rt, "team-toggle");
    assert!(rt.find("team-2").is_none() && rt.find("team-strip").is_some(), "folded to its header");
    press(&mut rt, "team-toggle");
    assert_on_screen(&rt, &["team-2"]);
    // The Agents list says what each is on, too.
    press(&mut rt, "rail-agents");
    assert_on_screen(&rt, &["roster-2"]);

    assert!(preview(scenes::chat).find("team-strip").is_none(), "nothing under way, no strip");
}

/// A chat has one Stop, and says who's at work once: the strip's while it lists someone working,
/// the message box's otherwise. An agent that asks is its card, not a row too. Stop all shows
/// only where it would stop more than the chat's own.
#[test]
fn a_chat_says_who_is_at_work_once_and_has_one_stop() {
    let rt = preview(scenes::at_work);
    assert_on_screen(&rt, &["team-stop"]);
    assert!(rt.find("stop").is_none(), "the message box doesn't repeat the strip's Stop");
    assert!(rt.find("busy").is_none(), "nor the conversation the strip's rows");
    assert!(rt.find("stop-all").is_none(), "nothing is at work outside this chat");

    // Looking at another chat, Stop all is what reaches the one at work.
    let mut rt = preview(scenes::at_work);
    press(&mut rt, "agent-1");
    assert_on_screen(&rt, &["stop-all"]);
    assert!(rt.find("team-stop").is_none() && rt.find("stop").is_none(), "nobody works here");

    // Rusa asks: her card says so, the strip doesn't list her, and Stop is in the message box.
    let rt = preview(scenes::permission);
    assert_on_screen(&rt, &["permission-1", "stop"]);
    assert!(rt.find("team-strip").is_none() && rt.find("team-1").is_none());
    assert!(rt.find("stop-all").is_none());
}

/// What a phone does, from a thread of its own, while the window keeps drawing: its requests
/// are answered on the window's thread.
fn phone<T: Send + 'static>(rt: &mut Runtime<App>, ask: impl FnOnce() -> T + Send + 'static) -> T {
    let asking = std::thread::spawn(ask);
    let start = Instant::now();
    while !asking.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(20), "the phone was never answered");
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    asking.join().unwrap()
}

/// A request as a phone sends it: the answer's status and JSON.
fn phone_asks(
    rt: &mut Runtime<App>,
    link: &rtveli_remote::Link,
    path: &str,
    body: Option<serde_json::Value>,
) -> (u16, serde_json::Value) {
    let (address, bearer) = (format!("{}{path}", link.server), format!("Bearer {}", link.token));
    phone(rt, move || {
        let http: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let mut response = match body {
            Some(body) => http.post(address).header("Authorization", bearer).send_json(body).unwrap(),
            None => http.get(address).header("Authorization", bearer).call().unwrap(),
        };
        (response.status().as_u16(), response.body_mut().read_json().unwrap_or(serde_json::Value::Null))
    })
}

/// The desktop app, shared with a phone: the phone signs in with its link as an owner, what it
/// sends runs this computer's agents and shows in the window under its name, what's typed at
/// the computer reaches the phone, and removing the phone or switching off ends it.
#[test]
fn a_paired_phone_works_with_this_computers_agents() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    let rusa = add_agent(&mut app, "Rusa", fake(), dir.path());
    let spec = ChannelSpec { name: "notes".into(), topic: String::new(), members: vec![rusa], lead: None };
    let Ok(Outcome::ChannelCreated(notes)) = app.core.execute(Command::CreateChannel { spec }) else {
        panic!("channel")
    };
    app.open_agent(rusa);
    let direct = app.selected.unwrap();
    let mut rt = runtime(app);

    set(&mut rt, |app| {
        app.share_with_phones("127.0.0.1:0".parse().unwrap());
        app.phones.name = TextEdit::new("Mirian's iPhone");
        app.pair_phone();
    });
    let link = rtveli_remote::Link::parse(&rt.state.phones.paired.as_ref().unwrap().link).unwrap();

    // The phone signs in: an owner, on someone's own computer.
    let (status, state) = phone_asks(&mut rt, &link, "/api/state", None);
    assert_eq!(status, 200, "{state}");
    assert_eq!((&state["me"]["name"], &state["me"]["role"]), (&json!("Mirian's iPhone"), &json!("owner")));
    assert_eq!(state["desktop"], true);
    assert_eq!(phone_asks(&mut rt, &link, "/", None).0, 200, "a browser gets the web client");

    // What it sends runs the agent here, and the window shows it under the phone's name.
    let send = json!({ "command": "send", "channel": direct.0, "text": "hello from the phone" });
    assert_eq!(phone_asks(&mut rt, &link, "/api/command", Some(send)).0, 200);
    pump(&mut rt, Duration::from_secs(20), |app| {
        !app.core.any_busy()
            && app
                .core
                .messages(direct)
                .iter()
                .any(|m| matches!(&m.body, MessageBody::Agent { text } if text.contains("hello from the phone")))
    });
    let first = rt.state.core.messages(direct).first().cloned().unwrap();
    assert_eq!(first.author.person_name(), Some("Mirian's iPhone"));
    assert!(rt.elements().into_iter().any(|e| e.text.as_deref() == Some("Mirian's iPhone")), "its name is on screen");
    let (_, history) = phone_asks(&mut rt, &link, &format!("/api/channels/{}", direct.0), None);
    assert!(history["messages"].as_array().is_some_and(|m| m.len() >= 2), "the phone reads the reply: {history}");

    // What's typed at the computer is pushed to the phone's events socket.
    let events = format!("{}/api/events?token={}", link.server.replacen("http://", "ws://", 1), link.token);
    let (connected, on_connect) = std::sync::mpsc::channel();
    let listening = std::thread::spawn(move || {
        let (mut socket, _) = tungstenite::connect(events).unwrap();
        connected.send(()).unwrap();
        loop {
            if let tungstenite::Message::Text(frame) = socket.read().unwrap() {
                return frame.to_string();
            }
        }
    });
    pump(&mut rt, Duration::from_secs(20), |_| on_connect.try_recv().is_ok());
    // Nobody is mentioned in #notes, so no agent stirs: only the command itself is news.
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!listening.is_finished(), "nothing is pushed while nothing changes");
    set(&mut rt, |app| app.open_channel(notes));
    set(&mut rt, |app| app.composer = TextEdit::new("typed at the computer"));
    press(&mut rt, "send");
    let frame: serde_json::Value = serde_json::from_str(&phone(&mut rt, move || listening.join().unwrap())).unwrap();
    assert!(frame["version"].as_u64().is_some_and(|v| v > 0), "{frame}");
    let (_, history) = phone_asks(&mut rt, &link, &format!("/api/channels/{}", notes.0), None);
    assert_eq!(history["messages"][0]["author"]["kind"], "user", "the computer's own person wrote it: {history}");

    // Removing the phone ends its link at once.
    let id = rt.state.phones.people[0].id;
    set(&mut rt, |app| {
        app.unpair_phone(id);
        app.unpair_phone(id);
    });
    assert_eq!(phone_asks(&mut rt, &link, "/api/state", None).0, 401);

    // And switched off, nothing listens.
    set(&mut rt, App::stop_phones);
    let refused = ureq::get(format!("{}/api/state", link.server)).call();
    assert!(matches!(refused, Err(ureq::Error::Io(_) | ureq::Error::ConnectionFailed)), "{refused:?}");
}

/// Maths typeset for a window is that window's to draw again, not news for phones: they
/// typeset their own, and would fetch everything again for nothing. rune-kit says maths changed
/// to every window in the program when any of it is typeset, so another window's will do.
#[test]
fn maths_typeset_in_the_window_tells_phones_nothing() {
    let mut rt = runtime(App::new(Core::in_memory(Arc::new(|| {})).unwrap()));
    set(&mut rt, |app| app.share_with_phones("127.0.0.1:0".parse().unwrap()));
    let told = rt.state.phones.told_times();

    // From here the shared window takes no news until maths has been typeset somewhere: what
    // this sees finish, that window hasn't seen.
    let typeset = rune_kit::math::Client::default();
    let mut other = preview(scenes::chat);
    let (channel, rusa) = (other.state.selected.unwrap(), other.state.core.agents()[0].id);
    // Maths no other test shows: typeset once, it's kept for the whole program.
    let reply = r"The cask holds $$ V = \pi r^2 h \cdot \tfrac{7}{11} $$ litres.";
    let event = rtveli_core::SessionEvent::MessageChunk(reply.into());
    other.state.core.local().unwrap().apply_event(rusa, channel, event).unwrap();
    pump(&mut other, Duration::from_secs(20), |_| typeset.changed());

    assert!(rt.state.poll(), "the window draws again, with the maths");
    assert_eq!(rt.state.phones.told_times(), told, "nothing phones show changed");

    // What they do show still reaches them.
    let spec = ChannelSpec { name: "notes".into(), topic: String::new(), members: vec![], lead: None };
    rt.state.core.execute(Command::CreateChannel { spec }).unwrap();
    rt.state.poll();
    assert_eq!(rt.state.phones.told_times(), told + 1);
}

/// Settings → Workspace → Phones, by its buttons: off until switched on, a phone paired by
/// name with its code and link shown once, removed in two presses, and switched off again.
#[test]
fn the_phones_card_pairs_and_removes() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::new(dir.path().to_path_buf(), false);
    let (here, _) = places.open_here(Arc::new(|| {})).unwrap();
    let mut app = App::with(Box::new(here), Some(places.clone()));
    // Any free port, on this computer only: a test opens nothing to the network.
    app.prefs.phones.port = 0;
    app.phones.local_only = true;
    let mut rt = runtime(app);
    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-tab-workspace");
    assert_on_screen(&rt, &["phones-switch", "phones-warning"]);
    assert!(!rt.state.phones.serving() && rt.find("phone-pair").is_none(), "off until asked for");

    press(&mut rt, "phones-switch");
    assert!(rt.state.phones.serving(), "{:?}", rt.state.phones.error);
    assert!(places.prefs().phones.on, "the next start lets phones in again");
    assert_on_screen(&rt, &["phones-address", "phone-name", "phone-pair"]);
    assert!(rt.state.phones.address.as_deref().is_some_and(|a| a.starts_with("http://127.0.0.1:")));

    press(&mut rt, "phone-pair");
    assert!(rt.state.phones.error.is_some() && rt.state.phones.paired.is_none(), "a phone needs a name");
    set(&mut rt, |app| app.phones.name = TextEdit::new("Mirian's iPhone"));
    press(&mut rt, "phone-pair");
    let paired = rt.state.phones.paired.clone().unwrap_or_else(|| panic!("not paired: {:?}", rt.state.phones.error));
    let id = rt.state.phones.people[0].id;
    let row = format!("phone-{}", id.0);
    assert_on_screen(&rt, &[row.as_str(), "phone-code", "phone-link", "phone-link-copy"]);
    press(&mut rt, "phone-link-copy");
    assert_eq!(rt.state.copied.as_deref(), Some(crate::app::PHONE_COPIED));
    let link = rtveli_remote::Link::parse(&paired.link).unwrap();
    assert_eq!(phone_asks(&mut rt, &link, "/api/state", None).0, 200);

    // The code and the link are shown once: leaving the part forgets them, not the phone.
    press(&mut rt, "settings-tab-general");
    press(&mut rt, "settings-tab-workspace");
    assert!(rt.find("phone-code").is_none() && rt.find("phone-link").is_none());
    assert_on_screen(&rt, &[row.as_str()]);

    // Removing takes two presses, and ends the link.
    let remove = format!("phone-remove-{}", id.0);
    press(&mut rt, &remove);
    assert_eq!(phone_asks(&mut rt, &link, "/api/state", None).0, 200, "the first press only asks");
    press(&mut rt, &remove);
    assert!(rt.find(&row).is_none());
    assert_eq!(phone_asks(&mut rt, &link, "/api/state", None).0, 401);

    press(&mut rt, "phones-switch");
    assert!(!rt.state.phones.serving() && !places.prefs().phones.on);
    assert!(rt.find("phone-pair").is_none());
}

/// The strip lists what waits for a busy agent: it moves up, comes out, and the agent pauses
/// after its turn and resumes, all from the strip's buttons.
#[test]
fn the_queue_list_moves_takes_out_and_pauses() {
    let mut rt = preview(scenes::queue);
    let channel = rt.state.selected.unwrap_or_else(|| panic!("no chat"));
    let dato = rt.state.core.agents()[1].id;
    let waiting = |rt: &Runtime<App>| rt.state.core.waiting(dato, channel).iter().map(|w| w.id).collect::<Vec<_>>();
    let [first, second] = waiting(&rt)[..] else { panic!("two waiting: {:?}", waiting(&rt)) };
    assert_on_screen(
        &rt,
        &[
            &format!("queued-{}", first.0),
            &format!("queued-{}-down", first.0),
            &format!("queued-{}-up", second.0),
            &format!("queued-{}-now", second.0),
            &format!("pause-{}", dato.0),
        ],
    );
    assert!(rt.find(&format!("queued-{}-up", first.0)).is_none(), "the first can't go sooner");
    assert!(
        text_of(&rt, &format!("queued-{}-preview", first.0)).is_some_and(|t| t.contains("last slot of the day")),
        "it says what waits"
    );

    press(&mut rt, &format!("queued-{}-up", second.0));
    assert_eq!(waiting(&rt), [second, first]);
    press(&mut rt, &format!("queued-{}-cancel", first.0));
    assert_eq!(waiting(&rt), [second]);
    assert!(rt.find(&format!("queued-{}", first.0)).is_none());

    press(&mut rt, &format!("pause-{}", dato.0));
    assert!(rt.state.core.is_paused(dato));
    press(&mut rt, &format!("resume-{}", dato.0));
    assert!(!rt.state.core.is_paused(dato));
}

/// Fork from here, under the pointer: a new chat with the history up to that turn opens.
#[test]
fn fork_from_here_opens_a_new_chat_with_the_history_so_far() {
    let mut rt = preview(scenes::chat);
    let channel = rt.state.selected.unwrap_or_else(|| panic!("no chat"));
    let turn = call(&rt, "t1");
    let (x, y) = rt.find(&format!("said-{}", turn.0)).unwrap_or_else(|| panic!("no turn"));
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    press(&mut rt, &format!("fork-{}", turn.0));
    let forked = rt.state.selected.unwrap_or_else(|| panic!("nothing open"));
    assert_ne!(forked, channel, "the fork opened");
    assert_eq!(rt.state.selected_channel().map(|c| c.name().to_string()).as_deref(), Some("Rusa-fork"));
    let texts: Vec<String> =
        rt.state.core.messages(forked).iter().filter_map(|m| m.body.text().map(String::from)).collect();
    assert_eq!(texts.first().map(String::as_str), Some("The booking test fails. Can you fix it?"));
    assert!(texts.last().is_some_and(|t| t.starts_with("Forked from #Rusa")), "{texts:?}");
}

/// The model chip shows for a message to one agent, lists its models, and the message goes
/// with the one picked; the turn says which model answered.
#[test]
fn the_model_chip_picks_a_model_for_one_message() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&dir.path().join("rtveli.db"));
    let ada = add_agent(&mut app, "Ada", fake(), dir.path());
    let channel = app.core.direct_channel(ada).unwrap_or_else(|| panic!("no chat"));
    app.open_channel(channel);
    let mut rt = runtime(app);
    // Its models are known once it has started.
    set(&mut rt, |app| app.composer = TextEdit::new("hello"));
    press(&mut rt, "send");
    pump(&mut rt, Duration::from_secs(20), |app| !app.core.any_busy() && app.core.messages(channel).len() >= 2);

    press(&mut rt, "model-chip");
    assert_on_screen(&rt, &["model-menu", "model-own", "model-1"]);
    press(&mut rt, "model-1");
    assert_eq!(rt.state.composer_model.as_deref(), Some("fake-2"));
    assert!(rt.find("model-menu").is_none(), "the menu closes");
    set(&mut rt, |app| app.composer = TextEdit::new("again"));
    press(&mut rt, "send");
    assert_eq!(rt.state.composer_model, None, "it was for that message alone");
    pump(&mut rt, Duration::from_secs(20), |app| {
        !app.core.any_busy() && app.core.messages(channel).iter().any(|m| m.model.as_deref() == Some("fake-2"))
    });
    let answered = rt.state.core.messages(channel).iter().find(|m| m.model.is_some()).map(|m| m.id);
    assert!(answered.is_some());
    assert!(
        rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("answered-by-"))),
        "the turn says which model answered"
    );
}

/// A plan waiting in the chat: Change… opens a field for what to change, and sending it asks the
/// agent for a new plan; the Plan first chip asks for one with the next message.
#[test]
fn a_plan_card_is_changed_from_the_chat_and_messages_can_ask_for_one() {
    use rtveli_core::model::PlanState;
    let mut rt = preview(scenes::plan_first);
    let channel = rt.state.selected.unwrap_or_else(|| panic!("no chat"));
    let card = |rt: &Runtime<App>| {
        rt.state.core.messages(channel).iter().rev().find_map(|m| match &m.body {
            MessageBody::Plan { state, .. } => Some((m.id, *state)),
            _ => None,
        })
    };
    let (id, state) = card(&rt).unwrap_or_else(|| panic!("no plan"));
    assert_eq!(state, PlanState::Proposed);
    assert_on_screen(
        &rt,
        &[&format!("plan-{}-approve", id.0), &format!("plan-{}-change", id.0), &format!("plan-{}-step-3", id.0)],
    );
    assert!(
        rt.state.core.needs().iter().any(|n| matches!(n, rtveli_core::Need::Plan { message, .. } if *message == id))
    );

    press(&mut rt, &format!("plan-{}-change", id.0));
    assert_on_screen(&rt, &[&format!("plan-{}-note", id.0)]);
    set(&mut rt, |app| {
        app.answers.insert(id, TextEdit::new("Ask about refunds first"));
    });
    press(&mut rt, &format!("plan-{}-send", id.0));
    let revised = rt.state.core.messages(channel).iter().find(|m| m.id == id).map(|m| m.body.clone());
    assert!(matches!(revised, Some(MessageBody::Plan { state: PlanState::Revised, .. })), "{revised:?}");
    assert!(rt.find(&format!("plan-{}-approve", id.0)).is_none(), "answered");

    press(&mut rt, "plan-chip");
    assert!(rt.state.composer_plan);
    set(&mut rt, |app| app.composer = TextEdit::new("@Dato plan the release"));
    press(&mut rt, "send");
    assert!(!rt.state.composer_plan, "for that message alone");
}

/// Ask several: the chip picks the channel's agents, the message goes to them at once, and the
/// card keeps one.
#[test]
fn ask_several_sends_to_the_agents_picked_and_keeps_one() {
    let mut rt = preview(scenes::several);
    let channel = rt.state.selected.unwrap_or_else(|| panic!("no chat"));
    let (rusa, dato) = (rt.state.core.agents()[0].id, rt.state.core.agents()[1].id);
    let card = |rt: &Runtime<App>| {
        rt.state.core.messages(channel).iter().rev().find_map(|m| match &m.body {
            MessageBody::Attempts { kept, .. } => Some((m.id, *kept)),
            _ => None,
        })
    };
    let (id, kept) = card(&rt).unwrap_or_else(|| panic!("no card"));
    assert_eq!(kept, None);
    assert_on_screen(
        &rt,
        &[&format!("attempt-{}-{}-keep", id.0, rusa.0), &format!("attempt-{}-{}-keep", id.0, dato.0)],
    );
    press(&mut rt, &format!("attempt-{}-{}-keep", id.0, dato.0));
    assert_eq!(card(&rt).map(|(_, kept)| kept), Some(Some(dato)));
    assert!(rt.find(&format!("attempt-{}-{}-keep", id.0, rusa.0)).is_none(), "chosen");

    press(&mut rt, "several-chip");
    assert_eq!(rt.state.asking_several, Some(vec![rusa, dato]), "the first two, to start with");
    press(&mut rt, &format!("several-{}", dato.0));
    assert_eq!(rt.state.asking_several, Some(vec![rusa]));
    press(&mut rt, &format!("several-{}", dato.0));
    set(&mut rt, |app| app.composer = TextEdit::new("Try the group bookings page"));
    press(&mut rt, "send");
    assert_eq!(rt.state.asking_several, None);
    let (newer, _) = card(&rt).unwrap_or_else(|| panic!("no card"));
    assert!(newer > id, "a new card for the new message");
}

/// The workflow being edited, every field in one line.
fn draft(rt: &Runtime<App>) -> String {
    rt.state.workflow_editor.print()
}

/// `change` makes a change Undo takes back and Redo makes again.
fn undoes_and_redoes(rt: &mut Runtime<App>, what: &str, change: impl FnOnce(&mut Runtime<App>)) {
    let before = draft(rt);
    change(rt);
    let after = draft(rt);
    assert_ne!(before, after, "{what} changes the workflow");
    press(rt, "workflow-undo");
    assert_eq!(draft(rt), before, "{what} is undone");
    press(rt, "workflow-redo");
    assert_eq!(draft(rt), after, "{what} is done again");
}

/// How many steps Undo can go back, once the next frame has looked at the last change.
fn steps_back(rt: &mut Runtime<App>) -> usize {
    rt.frame(1.0 / 60.0);
    rt.state.workflow_editor.history_len()
}

fn type_text(rt: &mut Runtime<App>, text: &str) {
    rt.key(rune::KeyEvent { key: rune::Key::Text(text.into()), mods: rune::Mods::default() });
    rt.frame(1.0 / 60.0);
}

/// Whether the history leaves nothing to save.
fn workflow_unchanged(rt: &mut Runtime<App>) -> bool {
    let mut unchanged = false;
    set(rt, |app| {
        unchanged = app.may_leave();
        app.keep_editing();
    });
    unchanged
}

#[test]
fn every_change_on_the_canvas_undoes_and_redoes() {
    let mut rt = canvas(scenes::workflow);
    assert_on_screen(&rt, &["workflow-undo", "workflow-redo"]);
    undoes_and_redoes(&mut rt, "adding a step", |rt| press(rt, "palette-ask"));
    undoes_and_redoes(&mut rt, "drawing a branch", |rt| {
        let (from, to) = (at(rt, "workflow-step-1-branch"), at(rt, "workflow-step-0"));
        drag(rt, from, to);
    });
    undoes_and_redoes(&mut rt, "moving a card", |rt| {
        let (x, y) = at(rt, "workflow-step-1");
        drag(rt, (x, y), (x + 300.0, y));
    });
    undoes_and_redoes(&mut rt, "moving Start", |rt| {
        let (x, y) = at(rt, "workflow-start");
        drag(rt, (x, y), (x - 80.0, y));
    });
    undoes_and_redoes(&mut rt, "connecting a line", |rt| {
        let (from, to) = (at(rt, "workflow-step-0-out"), at(rt, "workflow-step-2-in"));
        drag(rt, from, to);
    });
    undoes_and_redoes(&mut rt, "taking a line away", |rt| {
        let middle = between(rt, "workflow-step-2-out", "workflow-step-3-in");
        click(rt, middle);
        press(rt, "workflow-line-remove");
    });
    undoes_and_redoes(&mut rt, "removing a step", |rt| {
        press(rt, "workflow-step-2");
        key(rt, rune::Key::Delete, false);
    });
    undoes_and_redoes(&mut rt, "dropping a step", |rt| {
        let (x, y) = at(rt, "workflow-step-0");
        let chip = at(rt, "palette-approval");
        drag(rt, chip, (x + 200.0, y));
    });
    // A drag put back with Escape adds nothing.
    let steps = steps_back(&mut rt);
    let (x, y) = at(&rt, "workflow-step-0");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 60.0, y + 60.0);
    rt.frame(1.0 / 60.0);
    key(&mut rt, rune::Key::Escape, false);
    rt.pointer_up(x + 60.0, y + 60.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(steps_back(&mut rt), steps, "a cancelled drag is no step");
}

#[test]
fn every_choice_in_the_panel_undoes_and_redoes() {
    let mut rt = canvas(scenes::workflow);
    let members = rt.state.workflow_editor.steps[0].agent.into_iter().collect();
    let spec = ChannelSpec { name: "cellar".into(), topic: String::new(), members, lead: None };
    let mut cellar = None;
    set(&mut rt, |app| {
        if let Ok(Outcome::ChannelCreated(id)) = app.core.execute(Command::CreateChannel { spec }) {
            cellar = Some(id);
        }
    });
    let Some(cellar) = cellar else { panic!("a second channel") };
    press(&mut rt, "workflow-step-0");
    undoes_and_redoes(&mut rt, "an agent", |rt| press(rt, "step-agent-2"));
    undoes_and_redoes(&mut rt, "goes on to", |rt| press(rt, "step-next-2"));
    undoes_and_redoes(&mut rt, "a branch picked", |rt| press(rt, "step-branch-1"));
    press(&mut rt, "workflow-back");
    undoes_and_redoes(&mut rt, "a channel", |rt| press(rt, &format!("workflow-channel-{}", cellar.0)));
    undoes_and_redoes(&mut rt, "paused", |rt| press(rt, "workflow-paused"));
    press(&mut rt, "workflow-start-summary");
    undoes_and_redoes(&mut rt, "a day", |rt| press(rt, "workflow-day-tue"));
    undoes_and_redoes(&mut rt, "when", |rt| press(rt, "workflow-when-github"));
    undoes_and_redoes(&mut rt, "pull requests", |rt| press(rt, "workflow-github-event-pr"));
}

#[test]
fn typing_is_one_step_a_field_and_arrow_moves_one_a_card() {
    let mut rt = canvas(scenes::workflow);
    let opened = rt.state.workflow_editor.name.text.clone();
    press(&mut rt, "workflow-name");
    type_text(&mut rt, "A");
    type_text(&mut rt, "B");
    let typed = rt.state.workflow_editor.name.text.clone();
    press(&mut rt, "workflow-start-summary");
    press(&mut rt, "workflow-time");
    type_text(&mut rt, "1");
    press(&mut rt, "workflow-back");
    press(&mut rt, "workflow-name");
    type_text(&mut rt, "C");
    assert_eq!(steps_back(&mut rt), 3, "a step for each visit to a field");
    press(&mut rt, "workflow-undo");
    assert_eq!(rt.state.workflow_editor.name.text, typed);
    press(&mut rt, "workflow-undo");
    assert_eq!(rt.state.workflow_editor.time.text, "09:00");
    press(&mut rt, "workflow-undo");
    assert_eq!(rt.state.workflow_editor.name.text, opened);
    // After an undo, typing in the same field starts a new step.
    press(&mut rt, "workflow-redo");
    press(&mut rt, "workflow-name");
    type_text(&mut rt, "D");
    type_text(&mut rt, "E");
    press(&mut rt, "workflow-undo");
    assert_eq!(rt.state.workflow_editor.name.text, typed);

    let step = crate::app::Node::Step(1);
    let was = rt.state.workflow_editor.place(step);
    press(&mut rt, "workflow-step-1");
    let steps = steps_back(&mut rt);
    for _ in 0..3 {
        key(&mut rt, rune::Key::Right, false);
    }
    assert_eq!(steps_back(&mut rt), steps + 1, "arrow moves of one card are one step");
    press(&mut rt, "workflow-step-0");
    press(&mut rt, "workflow-step-1");
    key(&mut rt, rune::Key::Down, false);
    assert_eq!(steps_back(&mut rt), steps + 2, "selecting again starts another");
    chord(&mut rt, 'z', rune::Mods { cmd: true, ..rune::Mods::default() });
    chord(&mut rt, 'z', rune::Mods { cmd: true, ..rune::Mods::default() });
    assert_eq!(rt.state.workflow_editor.place(step), was);
    chord(&mut rt, 'z', rune::Mods { cmd: true, shift: true, ..rune::Mods::default() });
    assert_eq!(rt.state.workflow_editor.place(step), [was[0] + 48.0, was[1]], "⇧⌘Z redoes");
}

#[test]
fn undoing_back_to_the_saved_workflow_leaves_nothing_to_save() {
    let mut rt = canvas(scenes::workflow);
    press(&mut rt, "workflow-paused");
    assert!(!workflow_unchanged(&mut rt));
    press(&mut rt, "workflow-undo");
    assert!(workflow_unchanged(&mut rt), "back as it opened");
    // Saving keeps the history: undoing then is a change to save.
    press(&mut rt, "workflow-redo");
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    assert!(workflow_unchanged(&mut rt));
    press(&mut rt, "workflow-undo");
    assert!(!rt.state.workflow_editor.paused);
    assert!(!workflow_unchanged(&mut rt), "undone after saving, there's something to save");
    press(&mut rt, "workflow-redo");
    assert!(workflow_unchanged(&mut rt));
}

#[test]
fn a_new_change_clears_redo() {
    let mut rt = canvas(scenes::workflow);
    press(&mut rt, "palette-ask");
    press(&mut rt, "workflow-undo");
    assert!(rt.state.workflow_editor.can_redo());
    press(&mut rt, "palette-approval");
    assert!(!rt.state.workflow_editor.can_redo());
    let off = rt.elements().iter().any(|e| e.key.as_deref() == Some("workflow-redo") && !e.focusable);
    assert!(off, "Redo is off");
    press(&mut rt, "workflow-redo");
    assert_eq!(rt.state.workflow_editor.steps.len(), 4);
}

#[test]
fn opening_a_workflow_starts_its_history_afresh() {
    let mut rt = canvas(scenes::workflow);
    let id = rt.state.core.workflows()[0].id;
    press(&mut rt, "workflow-paused");
    press(&mut rt, "workflow-save");
    assert_eq!(rt.state.workflow_editor.error, None);
    assert!(rt.state.workflow_editor.can_undo());
    set(&mut rt, |app| app.new_workflow());
    assert!(!rt.state.workflow_editor.can_undo());
    assert!(rt.find("workflow-history").is_none(), "a new workflow shows no undo until it changes");
    press(&mut rt, "palette-ask");
    assert_on_screen(&rt, &["workflow-undo", "workflow-redo"]);
    press(&mut rt, "workflow-undo");
    set(&mut rt, |app| app.edit_workflow(id));
    assert_eq!(rt.state.workflow_editor.workflow, Some(id));
    assert!(!rt.state.workflow_editor.can_undo() && !rt.state.workflow_editor.can_redo());
}

#[test]
fn command_z_in_a_text_field_undoes_its_typing_not_the_canvas() {
    let mut rt = canvas(scenes::workflow);
    press(&mut rt, "palette-ask");
    press(&mut rt, "step-text");
    type_text(&mut rt, "Taste the wine.");
    chord(&mut rt, 'z', rune::Mods { cmd: true, ..rune::Mods::default() });
    assert_eq!(rt.state.workflow_editor.steps.len(), 4, "the step stays");
    assert_eq!(rt.state.workflow_editor.steps[3].text.text, "", "the field took its typing back");
    // Typed and taken back is no step: the next undo takes the step away.
    press(&mut rt, "workflow-step-3");
    chord(&mut rt, 'z', rune::Mods { cmd: true, ..rune::Mods::default() });
    assert_eq!(rt.state.workflow_editor.steps.len(), 3);
}

#[test]
fn a_frame_with_no_change_keeps_no_copy_of_the_workflow() {
    let mut rt = canvas(scenes::workflow);
    let steps = steps_back(&mut rt);
    let kept = rt.state.workflow_editor.snapshots();
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.workflow_editor.snapshots(), kept, "drawing the same workflow copies nothing");
    assert_eq!(steps_back(&mut rt), steps);
    press(&mut rt, "palette-ask");
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.workflow_editor.snapshots(), kept + 1, "a change is kept once");
    assert_eq!(steps_back(&mut rt), steps + 1);
}

#[test]
fn command_z_under_a_sheet_or_menu_leaves_the_canvas_alone() {
    let mut rt = canvas(scenes::workflow);
    let opened = draft(&rt);
    press(&mut rt, "palette-ask");
    let changed = draft(&rt);
    let command = rune::Mods { cmd: true, ..rune::Mods::default() };
    let shift = rune::Mods { shift: true, ..command };
    type Open = fn(&mut App);
    let opens: [(&str, Open); 3] = [
        ("the shortcut sheet", App::toggle_shortcuts),
        ("the + menu", App::toggle_create_menu),
        ("the palette", App::toggle_palette),
    ];
    for (what, open) in opens {
        set(&mut rt, open);
        chord(&mut rt, 'z', command);
        assert_eq!(draft(&rt), changed, "⌘Z under {what} undoes nothing");
        set(&mut rt, open);
    }
    chord(&mut rt, 'z', command);
    assert_eq!(draft(&rt), opened, "with nothing open, ⌘Z undoes");
    for (what, open) in opens {
        set(&mut rt, open);
        chord(&mut rt, 'z', shift);
        assert_eq!(draft(&rt), opened, "⇧⌘Z under {what} redoes nothing");
        set(&mut rt, open);
    }
    chord(&mut rt, 'z', shift);
    assert_eq!(draft(&rt), changed, "with nothing open, ⇧⌘Z redoes");
}

#[test]
fn a_step_undone_and_added_again_gets_a_new_id() {
    let mut rt = canvas(scenes::workflow);
    press(&mut rt, "palette-ask");
    let first = rt.state.workflow_editor.steps[3].id;
    press(&mut rt, "workflow-undo");
    press(&mut rt, "palette-ask");
    let second = rt.state.workflow_editor.steps[3].id;
    assert!(second.0 > first.0, "{second:?} comes after {first:?}");
}

#[test]
fn members_have_no_undo() {
    let server = rtveli_server::test_support::demo_server();
    let mut rt = runtime(App::new(connect(&server, &server.member)));
    let Some(id) = rt.state.core.workflows().first().map(|w| w.id) else { panic!("the demo has a workflow") };
    set(&mut rt, |app| app.edit_workflow(id));
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.pane, Pane::WorkflowEditor);
    assert!(rt.find("workflow-history").is_none() && rt.find("workflow-undo").is_none());
    set(&mut rt, |app| app.add_canvas_step(crate::app::StepType::Ask));
    let steps = rt.state.workflow_editor.steps.len();
    chord(&mut rt, 'z', rune::Mods { cmd: true, ..rune::Mods::default() });
    assert_eq!(rt.state.workflow_editor.steps.len(), steps, "⌘Z does nothing");
    assert!(rt.find("workflow-undo").is_none());
}

// Steering and side questions

/// Whether your message saying `text` in `channel` went into the work under way.
fn steered(app: &App, channel: rtveli_core::model::ChannelId, text: &str) -> bool {
    app.core
        .messages(channel)
        .iter()
        .any(|m| matches!(&m.body, MessageBody::User { text: t, steered, .. } if t == text && !steered.is_empty()))
}

/// A preview session's answer to steer `id`: the words went into the turn.
fn land_steer(rt: &mut Runtime<App>, agent: AgentId, channel: rtveli_core::model::ChannelId, id: u64) {
    let Some(core) = rt.state.core.local() else { panic!("a local core") };
    core.apply_event(agent, channel, rtveli_core::SessionEvent::Steered { id, injected: true }).unwrap();
    rt.frame(1.0 / 60.0);
}

fn enter(rt: &mut Runtime<App>, mods: rune::Mods) {
    rt.key(rune::KeyEvent { key: rune::Key::Enter, mods });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

/// An agent at work, waiting for a permission answer mid-turn: Steer beside Send adds the message
/// to that turn, which carries on with it.
#[test]
fn steer_in_the_message_box_adds_to_the_work_under_way() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&dir.path().join("rtveli.db"));
    let steerable = Provider::Custom { command: format!("\"{}\" --steerable", fake_agent().display()) };
    let ada = add_agent(&mut app, "Ada", steerable, dir.path());
    app.open_agent(ada);
    let channel = app.selected.unwrap_or_else(|| panic!("no chat"));
    let mut rt = runtime(app);
    assert!(rt.find("steer-send").is_none(), "nothing runs to steer");

    rt.state.core.execute(Command::send(channel, "permission please")).unwrap();
    pump(&mut rt, Duration::from_secs(10), |app| !app.core.permissions(channel).is_empty());
    rt.frame(1.0 / 60.0);
    assert_on_screen(&rt, &["steer-send", "aside-send"]);
    assert!(text_of(&rt, "route").is_some_and(|t| t.contains("Ada is working")), "{:?}", text_of(&rt, "route"));

    set(&mut rt, |app| app.composer = TextEdit::new("Use the blue one."));
    press(&mut rt, "steer-send");
    assert!(rt.state.composer.text.is_empty(), "the box clears");
    assert!(rt.state.error.is_none(), "error: {:?}", rt.state.error);
    assert_eq!(rt.state.core.queued(ada, channel), 0, "it doesn't wait its turn");
    // Marked once the agent says it took the words.
    pump(&mut rt, Duration::from_secs(10), |app| steered(app, channel, "Use the blue one."));
    rt.frame(1.0 / 60.0);
    assert_on_screen(&rt, &[&format!("steered-{}", rt.state.core.messages(channel).last().unwrap().id.0)]);

    let allow = rt.state.core.permissions(channel)[0].1.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
    rt.state.core.execute(Command::AnswerPermission { channel, agent: ada, option_id: allow, thread: None }).unwrap();
    pump(&mut rt, Duration::from_secs(10), |app| !app.core.any_busy());
    let said: String = rt
        .state
        .core
        .messages(channel)
        .iter()
        .filter_map(|m| match &m.body {
            MessageBody::Agent { text } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert!(said.contains("Steered: ") && said.contains("Use the blue one."), "{said}");
}

/// ⌘Return steers what's written; with nothing at work it sends as usual.
#[test]
fn command_return_steers_and_otherwise_sends() {
    let mut rt = preview(scenes::steer);
    let channel = rt.state.selected.unwrap_or_else(|| panic!("no chat"));
    let dato = rt.state.core.agents()[1].id;
    set(&mut rt, |app| app.composer.focused = true);
    enter(&mut rt, rune::Mods { cmd: true, ..rune::Mods::default() });
    assert!(rt.state.error.is_none(), "error: {:?}", rt.state.error);
    assert_eq!(rt.state.core.queued(dato, channel), 0, "it doesn't wait its turn");
    assert!(rt.state.composer.text.is_empty());
    // The scene steered once already (steer 0); the preview session takes this one (steer 1).
    land_steer(&mut rt, dato, channel, 1);
    assert!(steered(&rt.state, channel, "@Dato and keep the old test names"));

    // Asked for a plan first, it can't steer, and says why rather than sending.
    set(&mut rt, |app| {
        app.composer = TextEdit::new("@Dato plan it first");
        app.composer.focused = true;
        app.composer_plan = true;
    });
    let before = rt.state.core.messages(channel).len();
    enter(&mut rt, rune::Mods { cmd: true, ..rune::Mods::default() });
    assert_eq!(rt.state.core.messages(channel).len(), before, "nothing went");
    assert!(text_of(&rt, "send-hint").is_some_and(|t| t.contains("can't plan first")), "{:?}", rt.state.hint);
    assert_eq!(rt.state.composer.text, "@Dato plan it first", "the words stay");

    // So with an agent that always plans first: Steer is off, and Return only queues.
    set(&mut rt, |app| {
        app.composer_plan = false;
        app.hint = None;
        let spec = AgentSpec { plan_first: true, ..app.core.agent(dato).unwrap().spec.clone() };
        app.core.execute(Command::UpdateAgent { agent: dato, spec }).unwrap();
        app.composer = TextEdit::new("@Dato one more thing");
        app.composer.focused = true;
    });
    assert!(rt.state.core.agent(dato).unwrap().spec.plan_first);
    assert_eq!(rt.state.steering(), Some(crate::app::Steering::Off(dato)));
    assert!(text_of(&rt, "route").is_some_and(|t| !t.contains("adds it to the work")), "{:?}", text_of(&rt, "route"));
    enter(&mut rt, rune::Mods { cmd: true, ..rune::Mods::default() });
    assert_eq!(rt.state.core.messages(channel).len(), before, "nothing went");
    assert!(text_of(&rt, "send-hint").is_some_and(|t| t.contains("can't plan first")), "{:?}", rt.state.hint);
}

/// A waiting message steered in from the strip: out of the queue, into the turn, marked.
#[test]
fn steer_in_the_queue_moves_a_waiting_message_into_the_work() {
    let mut rt = preview(scenes::queue);
    let channel = rt.state.selected.unwrap_or_else(|| panic!("no chat"));
    let dato = rt.state.core.agents()[1].id;
    let waiting = |rt: &Runtime<App>| rt.state.core.waiting(dato, channel).iter().map(|w| w.id).collect::<Vec<_>>();
    let [first, second] = waiting(&rt)[..] else { panic!("two waiting: {:?}", waiting(&rt)) };
    assert_on_screen(&rt, &[&format!("queued-{}-steer", first.0), &format!("queued-{}-steer", second.0)]);

    press(&mut rt, &format!("queued-{}-steer", second.0));
    assert_eq!(waiting(&rt), [first], "error: {:?}", rt.state.error);
    land_steer(&mut rt, dato, channel, 0);
    assert!(steered(&rt.state, channel, "@Dato and check the group bookings page on a phone."));
    assert!(!steered(&rt.state, channel, "@Dato then add a test for the last slot of the day."));
}

/// ⌥Return asks the agent on the side: a card shows the answer, the chat gets nothing, and
/// Close puts it away.
#[test]
fn option_return_asks_on_the_side_and_close_dismisses() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&dir.path().join("rtveli.db"));
    let ada = add_agent(&mut app, "Ada", fake(), dir.path());
    app.open_agent(ada);
    let channel = app.selected.unwrap_or_else(|| panic!("no chat"));
    let mut rt = runtime(app);
    rt.state.core.execute(Command::send(channel, "hello")).unwrap();
    pump(&mut rt, Duration::from_secs(10), |app| !app.core.any_busy());
    let before = rt.state.core.messages(channel).len();

    set(&mut rt, |app| {
        app.composer = TextEdit::new("answer Forty-two.");
        app.composer.focused = true;
    });
    enter(&mut rt, rune::Mods { alt: true, ..rune::Mods::default() });
    assert!(rt.state.composer.text.is_empty(), "the question moves into the card");
    let card = format!("aside-{}", ada.0);
    assert_on_screen(&rt, &[card.as_str(), &format!("{card}-head"), &format!("{card}-close")]);
    pump(&mut rt, Duration::from_secs(10), |app| {
        app.core.side_questions().iter().any(|q| q.state == rtveli_core::SideState::Answered)
    });
    rt.frame(1.0 / 60.0);
    assert_on_screen(&rt, &[&format!("{card}-answer"), &format!("{card}-copy"), &format!("{card}-text")]);
    let answer = rt.state.side_answer(channel, ada).map(|q| q.answer);
    assert_eq!(answer.as_deref(), Some("Forty-two."));
    assert_eq!(rt.state.core.messages(channel).len(), before, "nothing new in the chat");

    press(&mut rt, &format!("{card}-close"));
    assert!(rt.state.core.side_questions().is_empty(), "closing puts the answer away");
    assert!(rt.find(&card).is_none());
}

/// Ask on the side with nothing written opens the card to ask in; Return there asks, and Escape
/// in its field closes it.
#[test]
fn the_side_card_asks_from_its_own_field() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&dir.path().join("rtveli.db"));
    let ada = add_agent(&mut app, "Ada", fake(), dir.path());
    app.open_agent(ada);
    let channel = app.selected.unwrap_or_else(|| panic!("no chat"));
    let mut rt = runtime(app);
    let card = format!("aside-{}", ada.0);

    press(&mut rt, "aside-send");
    assert_on_screen(&rt, &[&format!("{card}-text"), &format!("{card}-ask")]);
    assert!(rt.state.asides.field.focused && !rt.state.composer.focused, "the keyboard goes to the card");
    type_text(&mut rt, "answer Yes.");
    rt.frame(1.0 / 60.0);
    enter(&mut rt, rune::Mods::default());
    pump(&mut rt, Duration::from_secs(10), |app| {
        app.side_answer(channel, ada).is_some_and(|q| q.state == rtveli_core::SideState::Answered)
    });
    assert!(rt.state.core.messages(channel).is_empty(), "the chat stays empty");

    set(&mut rt, |app| app.asides.field.focused = true);
    key(&mut rt, rune::Key::Escape, false);
    assert!(rt.find(&card).is_none(), "Escape closes it");
    assert!(rt.state.core.side_questions().is_empty());
}

/// An agent on a workflow's step can't be steered: Steer stays, off, and says so.
#[test]
fn steer_is_off_during_a_workflow_step() {
    use rtveli_core::model::{Step, WorkflowSpec};
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&dir.path().join("rtveli.db"));
    let ada = add_agent(&mut app, "Ada", fake(), dir.path());
    let spec = ChannelSpec { name: "launch".into(), topic: String::new(), members: vec![ada], lead: None };
    let Ok(Outcome::ChannelCreated(launch)) = app.core.execute(Command::CreateChannel { spec }) else {
        panic!("channel")
    };
    let spec = WorkflowSpec {
        name: "Check".into(),
        channel: launch,
        trigger: None,
        steps: vec![Step::ask(ada, "Look, with permission please.")],
        enabled: true,
        start_at: None,
    };
    let Ok(Outcome::WorkflowCreated(check)) = app.core.execute(Command::CreateWorkflow { spec }) else {
        panic!("workflow")
    };
    app.open_channel(launch);
    let mut rt = runtime(app);
    rt.state.core.execute(Command::RunWorkflow { workflow: check, from_step: None }).unwrap();
    pump(&mut rt, Duration::from_secs(10), |app| !app.core.permissions(launch).is_empty());

    set(&mut rt, |app| {
        app.composer = TextEdit::new("Faster, please.");
        app.composer.focused = true;
    });
    assert_on_screen(&rt, &["steer-send"]);
    assert!(text_of(&rt, "route").is_some_and(|t| t.contains("on a step of “Check”")), "{:?}", text_of(&rt, "route"));
    let before = rt.state.core.messages(launch).len();
    press(&mut rt, "steer-send");
    assert_eq!(rt.state.core.messages(launch).len(), before, "the button is off");
    set(&mut rt, |app| app.composer.focused = true);
    enter(&mut rt, rune::Mods { cmd: true, ..rune::Mods::default() });
    assert_eq!(rt.state.core.messages(launch).len(), before, "and so is ⌘Return");
    assert!(
        text_of(&rt, "send-hint").is_some_and(|t| t.contains("can't steer a workflow step")),
        "{:?} {:?}",
        rt.state.hint,
        rt.state.error
    );
    assert_eq!(rt.state.composer.text, "Faster, please.", "the words stay");
    rt.state.core.execute(Command::StopAll).unwrap();
    pump(&mut rt, Duration::from_secs(10), |app| !app.core.any_busy());
}

/// In a narrow window a waiting turn keeps ✕ and puts its other buttons, Steer among them, in a
/// menu; the message box's Steer keeps only its icon.
#[test]
fn a_narrow_window_puts_the_queue_buttons_in_a_menu() {
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    scenes::queue(&mut app);
    let mut rt = Runtime::new(app, ui::view, (900.0, 700.0), Env::new(true, 2.0));
    rt.poll = Some(poll);
    rt.on_key = Some(crate::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.is_narrow());
    let channel = rt.state.selected.unwrap_or_else(|| panic!("no chat"));
    let dato = rt.state.core.agents()[1].id;
    let second = rt.state.core.waiting(dato, channel)[1].id;
    let row = format!("queued-{}", second.0);
    assert_on_screen(&rt, &[&format!("{row}-more"), &format!("{row}-cancel")]);
    assert!(rt.find(&format!("{row}-now")).is_none() && rt.find(&format!("{row}-steer")).is_none());

    press(&mut rt, &format!("{row}-more"));
    assert_on_screen(&rt, &[&format!("{row}-up"), &format!("{row}-steer"), &format!("{row}-now")]);
    press(&mut rt, &format!("{row}-steer"));
    assert!(rt.state.queue_menu.is_none());
    land_steer(&mut rt, dato, channel, 0);
    assert!(steered(&rt.state, channel, "@Dato and check the group bookings page on a phone."));

    set(&mut rt, |app| app.composer = TextEdit::new("@Dato one more thing"));
    assert_on_screen(&rt, &["steer-send"]);
    let width = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("steer-send")).map(|e| e.visible[2]);
    assert!(width.is_some_and(|w| w < 40.0), "only its icon shows: {width:?}");
}

/// ⌥Return is always the side question's: with no one agent to ask, it says so and posts nothing.
#[test]
fn option_return_without_one_agent_posts_nothing() {
    let mut rt = preview(scenes::team);
    let channel = rt.state.selected.unwrap_or_else(|| panic!("no chat"));
    set(&mut rt, |app| {
        app.composer = TextEdit::new("@all is this private?");
        app.composer.focused = true;
    });
    let before = rt.state.core.messages(channel).len();
    enter(&mut rt, rune::Mods { alt: true, ..rune::Mods::default() });
    assert_eq!(rt.state.core.messages(channel).len(), before, "nothing went to the chat");
    assert_eq!(rt.state.composer.text, "@all is this private?");
    assert!(text_of(&rt, "send-hint").is_some_and(|t| t.contains("needs one agent")), "{:?}", rt.state.hint);
}
