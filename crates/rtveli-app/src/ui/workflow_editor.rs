//! The workflow editor: its steps on a canvas, the panel beside it with the workflow's name,
//! channel and how it starts, and the footer to save, run now, or delete.

use rtveli_core::model::{ChannelKind, Run, RunStatus, RunTrigger, ThreadStatus, Timestamp};
use rtveli_core::workflow_file::Origin;
use rtveli_i18n::{mark, tr, trf, trn};
use rune::{Cx, El, col, el, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Checkbox, IconButton, IconButtonVariant, Kit, TextInput};

use super::{form, header_bar, icons, separator, style};
use crate::app::{App, Node, StepType, When, WorkflowEditor};

/// The docked panel's width.
const PANEL: f32 = 320.0;

pub fn view(app: &App, k: &Kit, cx: &Cx<App>) -> El {
    let editor = &app.workflow_editor;
    let editing = editor.workflow.and_then(|id| app.core.workflow(id));
    let title = editing.map_or_else(|| mark("New workflow").to_string(), |w| trf("Edit {name}", &[("name", w.name())]));
    let mut header = header_bar("workflow-editor-header").child(style::header_title(tr(&title), k)).child(spacer());
    // Owners only, as the server's download is. An icon: the footer already has Delete, Run now
    // and Save.
    if editing.is_some() && app.core.place().can_manage() {
        header = header.child(
            IconButton::new(&icons::DOWNLOAD)
                .variant(IconButtonVariant::GhostMuted)
                .label(tr("Export…"))
                .help(tr("Export…"))
                .on_press_tx(App::export_open_workflow)
                .build(k)
                .key("workflow-export"),
        );
    }
    let header = header.child(
        IconButton::new(&icons::PANEL_RIGHT)
            .variant(IconButtonVariant::GhostMuted)
            .label(tr("Show or hide the panel"))
            .help(tr("Show or hide the panel"))
            .on_press(App::toggle_workflow_panel)
            .build(k)
            .key("workflow-panel-toggle"),
    );
    // The pane's width as layout gives it, on the first frame too (before `body_width` hears of
    // it), so a narrow window never shows the panel docked for a frame.
    let width = cx.layout_with("workflow-body", |r| r[2]).unwrap_or(editor.body_width);
    let narrow = WorkflowEditor::narrow_at(width);
    let mut body = row()
        .key("workflow-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_drawn_layout(App::workflow_body_drawn)
        .child(super::workflow_canvas::view(app, k, cx));
    if narrow && editor.panel_floating {
        let width = 320.0_f32.min(width - 48.0);
        let close = IconButton::new(&icons::X)
            .variant(IconButtonVariant::GhostMuted)
            .label(tr("Close"))
            .on_press(App::close_workflow_panel)
            .build(k)
            .key("workflow-panel-close");
        // Over the canvas, so solid whatever the window's Transparency.
        let panel = panel(app, k).fill(k.c.surface_raised).w(width).radius(style::R_CARD).border(1.0, k.c.border_weak);
        let floating = el()
            .pin(None, Some(style::S), Some(style::S), Some(style::S))
            .w(width)
            .child(panel)
            .child(close.absolute(width - 40.0, style::S));
        // Over the canvas's palette and zoom controls, which are raised over the cards.
        body = body.child(style::float(floating).raise());
    } else if !narrow && !editor.panel_hidden {
        body = body
            .child(el().w(1.0).h_full().fill(k.c.border_weak))
            .child(panel(app, k).fill(style::side_fill(k)).w(PANEL));
    }
    col()
        .key("workflow-editor")
        .on_key(|s: &mut App, key, _| s.workflow_duplicate_key(key))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(header)
        .child(separator(k))
        .child(body)
        .child(separator(k))
        .child(footer(app, narrow, k))
}

/// The side panel: the selected step, Start, or the workflow's name, channel and how it starts,
/// then its runs. Its fill is up to where it sits: docked beside the canvas, or floating over it.
fn panel(app: &App, k: &Kit) -> El {
    let editor = &app.workflow_editor;
    if editor.selected_start() {
        return col().key("workflow-panel").h_full().child(super::scrolling(
            "workflow-panel-scroll",
            super::workflow_start::panel(app, k),
            k,
        ));
    }
    if let Some(step) = editor.selected_step() {
        return col().key("workflow-panel").h_full().child(super::scrolling(
            "workflow-panel-scroll",
            inspector(app, step, k),
            k,
        ));
    }
    if editor.group.len() > 1 {
        return col().key("workflow-panel").h_full().child(super::scrolling("workflow-panel-scroll", group(app, k), k));
    }
    let name = TextInput::new(&editor.name)
        .placeholder(tr("Weekly report"))
        .label(tr("Name"))
        .width(None)
        .on_edit(|s: &mut App| &mut s.workflow_editor.name)
        .build(k)
        .key("workflow-name");
    let mut fields = col().w_full().padding(style::L).gap(style::XL);
    fields = fields.child(form::field(mark("Name"), mark("What the workflow does, in a few words."), name, k));
    fields = fields.child(channel_picker(app, k));
    if let Some(agents) = super::workflow_starter::agents(app, k) {
        fields = fields.child(agents);
    }
    fields = fields.child(super::workflow_start::summary(app, k));
    // An imported workflow starts paused, and says why while it would start by itself.
    let imported = editor.workflow.is_none() && editor.origin == Some(Origin::Import) && editor.when != When::Hand;
    let paused_help = if imported {
        tr("Imported workflows start paused. Check the steps, then untick this to let it start by itself.")
    } else {
        tr("A paused workflow keeps how it starts but doesn't start by itself. Run now still works.")
    };
    fields = fields.child(form::described(
        Checkbox::new(editor.paused)
            .label(tr("Paused"))
            .on_toggle(|s: &mut App| s.workflow_editor.paused = !s.workflow_editor.paused)
            .build(k)
            .key("workflow-paused"),
        &paused_help,
        k,
    ));
    if let Some(id) = editor.workflow {
        // The run going on now, step by step, under how it stands.
        let mut status = col().w_full().gap(style::S).child(status_line(app, id, k));
        if let Some(steps) = app.core.active_run(id).and_then(|run| super::workflow_path::list(app, run, k)) {
            status = status.child(steps);
        }
        fields = fields.child(status).child(past_runs(app, k));
    }
    col().key("workflow-panel").h_full().child(super::scrolling("workflow-panel-scroll", fields, k))
}

/// "Step 2 · Ask an agent", or "Not connected · …" for a step off the chain.
fn step_title(app: &App, step: usize) -> String {
    let editor = &app.workflow_editor;
    let Some(fields) = editor.steps.get(step) else { return String::new() };
    match editor.number(step) {
        Some(n) => super::workflow_kinds::title(fields.kind, n),
        None => trf("Not connected \u{b7} {name}", &[("name", &step_name(app, step))]),
    }
}

/// Who does a step: its agent's name, "Your approval", or for a Wait or a Post its kind.
fn step_name(app: &App, step: usize) -> String {
    match app.workflow_editor.steps.get(step) {
        Some(s) if s.kind == StepType::Approve => tr("Your approval"),
        Some(s) if s.kind.has_agent() => {
            s.agent.and_then(|a| app.core.agent(a)).map(|a| a.name().to_string()).unwrap_or_default()
        }
        Some(s) => super::workflow_kinds::kind_words(s.kind).1,
        None => String::new(),
    }
}

/// A choice of the step that runs next: "Step 3 · Rusa", or "Not connected · Rusa".
pub(super) fn next_label(app: &App, step: usize) -> String {
    let name = step_name(app, step);
    match app.workflow_editor.number(step) {
        Some(n) => trf("Step {number} \u{b7} {name}", &[("number", &n.to_string()), ("name", &name)]),
        None => trf("Not connected \u{b7} {name}", &[("name", &name)]),
    }
}

/// The selected step: who does it, what to do, what comes after, and removing it.
fn inspector(app: &App, i: usize, k: &Kit) -> El {
    let editor = &app.workflow_editor;
    let Some(step) = editor.steps.get(i) else { return el() };
    let back = Button::new(tr("Workflow"))
        .variant(ButtonVariant::GhostMuted)
        .icon(&icons::CHEVRON_LEFT)
        .on_press(App::deselect_canvas)
        .build(k)
        .key("workflow-back");
    let mut fields =
        col().key("workflow-inspector").w_full().padding(style::L).gap(style::XL).child(row().child(back)).child(
            text(step_title(app, i)).key("inspector-title").font(k.ty.ui_medium).color(k.c.text_base).wrap().w_full(),
        );
    if step.kind.has_agent() {
        let members: Vec<_> = editor
            .channel
            .and_then(|c| app.core.channel(c))
            .map(|c| c.spec.members.iter().filter_map(|&a| app.core.agent(a)).collect())
            .unwrap_or_default();
        let agents = if members.is_empty() {
            text(tr("This channel has no agents yet.")).font(k.ty.small).color(k.c.warning.fg).wrap().w_full()
        } else {
            let mut chips = row().key("step-agents").w_full().gap(style::S).flex_wrap();
            for agent in members {
                let id = agent.id;
                chips = chips.child(form::chip(
                    format!("step-agent-{}", id.0),
                    agent.name().to_string(),
                    step.agent == Some(id),
                    Some(super::avatar::agent(app, id, style::FACE_INLINE)),
                    Box::new(move |s: &mut App| s.set_step_agent(i, id)),
                    k,
                ));
            }
            chips
        };
        fields = fields.child(form::group(mark("Agent"), "", agents, k));
    }
    fields = fields.child(super::workflow_kinds::field(app, i, k));
    // A Run at once's first line is its `next`: it lists its lines itself.
    if step.kind == StepType::Split {
        return fields.child(step_actions(app, i, k));
    }
    let mut next = col().key("step-next").w_full().gap(2.0).child(
        choice("step-next-none".into(), tr("Nothing, the workflow ends here"), step.next.is_none(), k)
            .on_press(move |s: &mut App| s.set_step_next(i, None)),
    );
    for j in (0..editor.steps.len()).filter(|&j| j != i && !editor.would_loop(Node::Step(i), j)) {
        next = next.child(
            choice(format!("step-next-{}", editor.steps[j].serial), next_label(app, j), step.next == Some(j), k)
                .on_press(move |s: &mut App| s.set_step_next(i, Some(j))),
        );
    }
    let (label, help) = super::workflow_kinds::next_words(step.kind);
    fields = fields.child(form::group(label, help, next, k));
    if let Some((label, help)) = super::workflow_kinds::branch_words(step.kind) {
        fields = fields.child(branch_list(app, i, label, help, k));
    }
    fields.child(step_actions(app, i, k))
}

/// Running from the step and duplicating it, for someone who may, and removing it. Run from this
/// step stays while it can't run, and says why under the row.
fn step_actions(app: &App, i: usize, k: &Kit) -> El {
    let mut actions = row().gap(style::S).flex_wrap();
    let why = if app.offers_run_from(i) { app.run_from_why() } else { None };
    if app.offers_run_from(i) {
        actions = actions.child(
            Button::new(tr("Run from this step"))
                .variant(ButtonVariant::Neutral)
                .icon(&icons::PLAY)
                .disabled(why.is_some())
                .on_press(move |s: &mut App| s.run_from_step(i))
                .build(k)
                .key("step-run-from"),
        );
    }
    // A Run at once or a Wait for all alone makes a copy that could never be connected.
    if app.core.place().can_manage() && !app.workflow_editor.alone_of_pair(i, &[i]) {
        actions = actions.child(
            Button::new(tr("Duplicate step"))
                .variant(ButtonVariant::GhostMuted)
                .icon(&icons::COPY)
                .on_press(|s: &mut App| {
                    s.duplicate_steps();
                })
                .build(k)
                .key("step-duplicate"),
        );
    }
    let actions = actions.child(
        Button::new(tr("Remove step"))
            .variant(ButtonVariant::GhostMuted)
            .icon(&icons::TRASH_2)
            .on_press(move |s: &mut App| s.remove_canvas_step(i))
            .build(k)
            .key("step-remove"),
    );
    let Some(why) = why else { return actions };
    col()
        .w_full()
        .gap(style::S)
        .child(actions)
        .child(text(why).key("step-run-from-why").font(k.ty.small).color(k.c.text_muted).wrap().w_full())
}

/// A choice in one of the inspector's lists of steps.
fn choice(key: String, label: String, chosen: bool, k: &Kit) -> El {
    style::list_row(key, label.clone(), chosen, k)
        .child(text(label).font(k.ty.ui).color(k.c.text_base).truncate().shrink())
}

/// Where step `i` goes when it's rejected, fails or is answered no: "Stop the workflow", or
/// any other step.
fn branch_list(app: &App, i: usize, label: &str, help: &str, k: &Kit) -> El {
    let editor = &app.workflow_editor;
    let mut branch = col().key("step-branch").w_full().gap(2.0).child(
        choice("step-branch-none".into(), tr("Stop the workflow"), editor.branch_of(i).is_none(), k)
            .on_press(move |s: &mut App| s.set_step_branch(i, None)),
    );
    for j in (0..editor.steps.len()).filter(|&j| j != i) {
        branch = branch.child(
            choice(
                format!("step-branch-{}", editor.steps[j].serial),
                next_label(app, j),
                editor.branch_of(i) == Some(j),
                k,
            )
            .on_press(move |s: &mut App| s.set_step_branch(i, Some(j))),
        );
    }
    form::group(label, help, branch, k)
}

/// Several cards selected: how many, and what can be done to them all.
fn group(app: &App, k: &Kit) -> El {
    // Start can be among them, but it isn't a step.
    let count = app.workflow_editor.picked_steps().len();
    let back = Button::new(tr("Workflow"))
        .variant(ButtonVariant::GhostMuted)
        .icon(&icons::CHEVRON_LEFT)
        .on_press(App::deselect_canvas)
        .build(k)
        .key("workflow-back");
    let duplicate = Button::new(tr("Duplicate"))
        .variant(ButtonVariant::Neutral)
        .icon(&icons::COPY)
        .on_press(|s: &mut App| {
            s.duplicate_steps();
        })
        .build(k)
        .key("workflow-duplicate");
    let remove = Button::new(tr("Remove steps"))
        .variant(ButtonVariant::GhostMuted)
        .icon(&icons::TRASH_2)
        .on_press(App::remove_selected_steps)
        .build(k)
        .key("workflow-remove-selected");
    col()
        .key("workflow-group")
        .w_full()
        .padding(style::L)
        .gap(style::XL)
        .child(row().child(back))
        .child(
            col()
                .w_full()
                .gap(style::S)
                .child(
                    text(trn(
                        count as u64,
                        "{count} step selected",
                        "{count} steps selected",
                        &[("count", &count.to_string())],
                    ))
                    .key("workflow-group-title")
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .wrap()
                    .w_full(),
                )
                .child(
                    text(tr("Drag one to move them all. Shift-click a step to add it or take it away."))
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .wrap()
                        .w_full(),
                ),
        )
        .child(row().gap(style::S).flex_wrap().child(duplicate).child(remove))
}

/// Delete at the left; the save error, Run now, Cancel and Save at the right.
fn footer(app: &App, narrow: bool, k: &Kit) -> El {
    let editor = &app.workflow_editor;
    let editing = editor.workflow.and_then(|id| app.core.workflow(id));
    let mut bar = row().key("workflow-actions").w_full().px(style::PAGE).py(style::M).gap(style::S).center_y();
    if let Some(workflow) = editing {
        bar = if editor.confirm_delete {
            bar.child(
                text(trf("Delete \u{201c}{name}\u{201d} and its runs?", &[("name", workflow.name())]))
                    .font(k.ty.ui)
                    .color(k.c.danger.fg)
                    .wrap()
                    .shrink(),
            )
            .child(
                Button::new(tr("Delete"))
                    .variant(ButtonVariant::Danger)
                    .on_press(App::delete_workflow)
                    .build(k)
                    .key("workflow-confirm-delete"),
            )
        } else if narrow {
            bar.child(
                IconButton::new(&icons::TRASH_2)
                    .variant(IconButtonVariant::GhostMuted)
                    .label(tr("Delete workflow"))
                    .help(tr("Delete workflow"))
                    .on_press(App::delete_workflow)
                    .build(k)
                    .key("workflow-delete"),
            )
        } else {
            bar.child(
                Button::new(tr("Delete workflow"))
                    .variant(ButtonVariant::GhostMuted)
                    .icon(&icons::TRASH_2)
                    .on_press(App::delete_workflow)
                    .build(k)
                    .key("workflow-delete"),
            )
        };
    }
    bar = bar.child(spacer());
    if let Some(error) = &editor.error {
        bar =
            bar.child(text(error.clone()).key("workflow-error").font(k.ty.small).color(k.c.danger.fg).wrap().shrink());
    } else if let Some(notice) = &editor.notice {
        bar = bar
            .child(text(notice.clone()).key("workflow-notice").font(k.ty.small).color(k.c.text_muted).wrap().shrink());
    }
    bar = bar.child(
        Button::new(tr("Run now"))
            .variant(ButtonVariant::Neutral)
            .on_press(App::run_workflow)
            .build(k)
            .key("workflow-run"),
    );
    if app.selected.is_some() {
        bar = bar.child(
            Button::new(tr("Cancel"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(App::close_editor)
                .build(k)
                .key("workflow-cancel"),
        );
    }
    bar.child(
        Button::new(if editing.is_some() { tr("Save") } else { tr("Create workflow") })
            .variant(ButtonVariant::Submit)
            .on_press(App::save_workflow)
            .build(k)
            .key("workflow-save"),
    )
}

fn channel_picker(app: &App, k: &Kit) -> El {
    let groups: Vec<_> = app.core.channels().iter().filter(|c| c.kind == ChannelKind::Group).collect();
    if groups.is_empty() {
        let note = text(tr("Create a channel first: workflows run in one, with its agents."))
            .key("workflow-channel")
            .font(k.ty.ui)
            .color(k.c.warning.fg)
            .wrap()
            .w_full();
        return form::group(mark("Channel"), mark("Steps are posted here, and its agents do them."), note, k);
    }
    let mut chips = row().key("workflow-channel").w_full().gap(style::S).flex_wrap();
    for channel in groups {
        let id = channel.id;
        chips = chips.child(form::chip(
            format!("workflow-channel-{}", id.0),
            format!("#{}", channel.name()),
            app.workflow_editor.channel == Some(id),
            None,
            Box::new(move |s: &mut App| s.set_workflow_channel(id)),
            k,
        ));
    }
    form::group(mark("Channel"), mark("Steps are posted here, and its agents do them."), chips, k)
}

/// A run's colour, for its dot: info while it runs, warning while it waits, then how it ended.
pub(super) fn run_color(status: RunStatus, k: &Kit) -> rune::Color {
    match status {
        RunStatus::Running => k.c.info.fg,
        RunStatus::AwaitingApproval => k.c.warning.fg,
        RunStatus::Done => k.c.success.fg,
        RunStatus::Rejected | RunStatus::Cancelled => k.c.text_muted,
        RunStatus::Failed => k.c.danger.fg,
    }
}

/// When a run started and how: "Mon 09:00 on schedule", "14:02 by hand".
pub(super) fn run_when(app: &App, run: &Run) -> String {
    let time = app.core.local_time(run.started_at);
    let from = super::workflow_path::start_number(app, run);
    if let (RunTrigger::Manual, Some(n)) = (run.trigger, from) {
        return trf("{time} by hand, from step {number}", &[("time", &time), ("number", &n.to_string())]);
    }
    match run.trigger {
        RunTrigger::Schedule => trf("{time} on schedule", &[("time", &time)]),
        RunTrigger::Manual => trf("{time} by hand", &[("time", &time)]),
        RunTrigger::GitHub => trf("{time} from GitHub", &[("time", &time)]),
        RunTrigger::Webhook => trf("{time} from a webhook", &[("time", &time)]),
        RunTrigger::Unknown => trf("{time} some other way", &[("time", &time)]),
    }
}

/// Its latest runs: when each started, how, how it ended, and how long it took. Press one that's
/// over to mark on the canvas where it ended; the one going on now shows there already.
fn past_runs(app: &App, k: &Kit) -> El {
    let editor = &app.workflow_editor;
    let active = editor.workflow.and_then(|w| app.core.active_run(w)).map(|r| r.id);
    let mut list = col().key("workflow-runs").w_full().gap(0.0);
    if let Some(error) = &editor.runs_error {
        list = list.child(text(error.clone()).font(k.ty.small).color(k.c.danger.fg).wrap().w_full());
    } else if editor.runs.is_empty() {
        list = list.child(text(tr("No runs yet.")).font(k.ty.small).color(k.c.text_muted));
    }
    for run in &editor.runs {
        let step = (run.step + 1).to_string();
        let step = [("step", step.as_str())];
        let word = match run.status {
            RunStatus::Running => match run.resume_at {
                Some(at) => trf("Waiting until {time}", &[("time", &super::time::until(at, Timestamp::now()))]),
                None => tr("Running"),
            },
            RunStatus::AwaitingApproval => trf("Waiting for approval at step {step}", &step),
            RunStatus::Done => tr("Done"),
            RunStatus::Rejected => trf("Rejected at step {step}", &step),
            RunStatus::Failed => trf("Failed at step {step}", &step),
            RunStatus::Cancelled => trf("Stopped at step {step}", &step),
        };
        let when = run_when(app, run);
        let took = run.finished_at.map(|end| format!(" · {}", took(end.0 - run.started_at.0))).unwrap_or_default();
        let outcome = format!("{word}{took}");
        let id = run.id;
        // The start time is never cut; how it went takes what's left, cut if need be, and goes
        // under the time when less than a word's room is left.
        let started = row()
            .gap(8.0)
            .center_y()
            .child(rune::el().size(7.0, 7.0).radius(4.0).fill(run_color(run.status, k)))
            .child(text(when.clone()).font(k.ty.small).color(k.c.text_base));
        let line = row().w_full().gaps(2.0, 8.0).center_y().flex_wrap().child(started).child(
            text(outcome.clone())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .w(64.0)
                .grow(1.0)
                .align(rune::Align::End),
        );
        let mut item =
            col().key(format!("workflow-run-{}", id.0)).w_full().gap(2.0).padding(8.0).radius(style::R_ROW).child(line);
        let chosen = editor.selected_run == Some(id);
        if chosen {
            let end = app.core.local_time(run.finished_at.unwrap_or(run.started_at));
            let second = if run.status == RunStatus::Done {
                trf("Finished {time}", &[("time", &end)])
            } else if app.run_card(run).is_none() {
                tr("Its step is no longer in this workflow.")
            } else {
                trf("Ended {time}", &[("time", &end)])
            };
            item = item.fill(style::selected(k)).child(
                text(second)
                    .key(format!("workflow-run-{}-end", id.0))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap()
                    .w_full()
                    .pl(15.0),
            );
        }
        if Some(id) != active {
            item = item
                .role("button")
                .label(format!("{when}, {outcome}"))
                .focusable(true)
                .checked(chosen)
                .hover(style::hovered(k))
                .on_press(move |s: &mut App| s.select_workflow_run(id));
        }
        list = list.child(item);
        if let Some(steps) = super::workflow_path::list(app, run, k).filter(|_| chosen) {
            list = list.child(steps.pl(15.0));
        }
    }
    form::group(mark("Past runs"), mark("The latest 20, newest first."), list, k)
}

/// "12 s", "4 min", "2 h 5 min".
fn took(millis: i64) -> String {
    let seconds = (millis / 1000).max(0);
    match seconds {
        s if s < 60 => trf("{seconds} s", &[("seconds", &s.to_string())]),
        s if s < 3600 => trf("{minutes} min", &[("minutes", &(s / 60).to_string())]),
        s => trf(
            "{hours} h {minutes} min",
            &[("hours", &(s / 3600).to_string()), ("minutes", &((s % 3600) / 60).to_string())],
        ),
    }
}

fn status_line(app: &App, workflow: rtveli_core::model::WorkflowId, k: &Kit) -> El {
    let mut parts = Vec::new();
    if let Some(next) = app.core.next_run_at(workflow) {
        parts.push(trf("Next run {time}", &[("time", &app.core.local_time(next))]));
    }
    if let Some(run) = app.core.last_run(workflow) {
        // One line waiting for you while another works is waiting all the same: name its step.
        let waiting = run.live_threads().into_iter().find(|t| t.status == ThreadStatus::AwaitingApproval);
        let state = match (run.status, waiting) {
            (RunStatus::Running | RunStatus::AwaitingApproval, Some(thread)) => {
                trf("waiting for your approval (step {step})", &[("step", &(thread.step + 1).to_string())])
            }
            (RunStatus::Running | RunStatus::AwaitingApproval, _) => match run.resume_at {
                Some(at) => trf("waiting until {time}", &[("time", &super::time::until(at, Timestamp::now()))]),
                None => tr("running now"),
            },
            (RunStatus::Done, _) => tr("last run finished"),
            (RunStatus::Rejected, _) => tr("last run rejected"),
            (RunStatus::Failed, _) => tr("last run failed"),
            (RunStatus::Cancelled, _) => tr("last run stopped"),
        };
        parts.push(state);
    }
    let line = if parts.is_empty() { tr("Not run yet.") } else { parts.join(" · ") };
    text(line).key("workflow-status").font(k.ty.small).color(k.c.text_muted).wrap().w_full()
}
