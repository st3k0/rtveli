//! The workflow form: name, channel, schedule and steps; save, run now, or delete.

use rtveli_core::model::{ChannelKind, RunStatus, Weekday};
use rtveli_i18n::{mark, tr, trf};
use rune::{El, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Kit, SegmentedControl, TextArea, TextInput};

use super::form::{self, Delete};
use crate::app::{App, StepKind};

pub fn view(app: &App, k: &Kit) -> El {
    let editor = &app.workflow_editor;
    let editing = editor.workflow.and_then(|id| app.core.workflow(id));
    let title = editing.map_or_else(|| mark("New workflow").to_string(), |w| trf("Edit {name}", &[("name", w.name())]));

    let name = TextInput::new(&editor.name)
        .placeholder(tr("Weekly report"))
        .label(tr("Name"))
        .width(None)
        .on_edit(|s: &mut App| &mut s.workflow_editor.name)
        .build(k)
        .key("workflow-name");
    let mut fields = vec![form::field(mark("Name"), mark("What the workflow does, in a few words."), name, k)];
    fields.push(channel_picker(app, k));
    fields.extend(schedule_fields(app, k));
    fields.push(steps(app, k));
    let paused = form::described(
        Checkbox::new(editor.paused)
            .label(tr("Paused"))
            .on_toggle(|s: &mut App| s.workflow_editor.paused = !s.workflow_editor.paused)
            .build(k)
            .key("workflow-paused"),
        &tr("A paused workflow keeps its schedule but doesn't run on it."),
        k,
    );
    fields.push(paused);
    if let Some(id) = editor.workflow {
        fields.push(status_line(app, id, k));
        fields.push(past_runs(app, k));
    }
    if let Some(error) = &editor.error {
        fields.push(form::error("workflow-error", error, k));
    }
    let delete = editing.map(|w| Delete {
        question: trf("Delete \u{201c}{name}\u{201d} and its runs?", &[("name", w.name())]),
        label: mark("Delete workflow"),
        confirming: editor.confirm_delete,
        press: App::delete_workflow,
    });
    let save = if editing.is_some() { mark("Save") } else { mark("Create workflow") };
    let mut actions = form::actions("workflow", save, App::save_workflow, app.selected.is_some(), delete, k);
    actions = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            Button::new(tr("Run now"))
                .variant(ButtonVariant::Neutral)
                .on_press(App::run_workflow)
                .build(k)
                .key("workflow-run"),
        )
        .child(actions.grow(1.0));
    fields.push(actions);
    form::page("workflow-editor", &title, fields, k)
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
    let labels: Vec<String> = groups.iter().map(|c| format!("#{}", c.name())).collect();
    let ids: Vec<_> = groups.iter().map(|c| c.id).collect();
    let chosen = ids.iter().position(|&id| Some(id) == app.workflow_editor.channel);
    let picker = SegmentedControl::new(&labels, chosen)
        .label(tr("Channel"))
        .fit()
        .on_pick(move |s: &mut App, i: usize, _| {
            if let Some(&channel) = ids.get(i) {
                s.set_workflow_channel(channel);
            }
        })
        .build(k)
        .key("workflow-channel");
    form::field(mark("Channel"), mark("Steps are posted here, and its agents do them."), picker, k)
}

fn schedule_fields(app: &App, k: &Kit) -> Vec<El> {
    let editor = &app.workflow_editor;
    let when = SegmentedControl::new(&[tr("By hand"), tr("On a schedule")], Some(usize::from(editor.scheduled)))
        .label(tr("When"))
        .fit()
        .on_pick(|s: &mut App, i: usize, _| s.workflow_editor.scheduled = i == 1)
        .build(k)
        .key("workflow-when");
    let help = mark(
        "Schedules use this computer's time. A run missed by less than a day (asleep, or Rtveli closed) \
         happens when Rtveli is next open.",
    );
    let mut out = vec![form::field(mark("When"), help, when, k)];
    if editor.scheduled {
        let mut days = row().key("workflow-days").w_full().gap(14.0).wrap();
        for day in Weekday::ALL {
            days = days.child(
                Checkbox::new(editor.days.contains(&day))
                    .label(day_short(day))
                    .on_toggle(move |s: &mut App| s.toggle_day(day))
                    .build(k)
                    .key(format!("workflow-day-{}", day.short().to_lowercase())),
            );
        }
        out.push(form::group(mark("Days"), "", days, k));
        let time = TextInput::new(&editor.time)
            .placeholder("09:00")
            .label(tr("Time"))
            .width(Some(120.0))
            .on_edit(|s: &mut App| &mut s.workflow_editor.time)
            .build(k)
            .key("workflow-time");
        out.push(form::field(mark("Time"), mark("24-hour, like 09:00 or 18:30."), time, k));
    }
    out
}

fn steps(app: &App, k: &Kit) -> El {
    let editor = &app.workflow_editor;
    let members: Vec<_> = editor
        .channel
        .and_then(|c| app.core.channel(c))
        .map(|c| c.spec.members.iter().filter_map(|&a| app.core.agent(a)).collect())
        .unwrap_or_default();
    let mut list = col().key("workflow-steps").w_full().gap(14.0);
    for (i, step) in editor.steps.iter().enumerate() {
        let kind = SegmentedControl::new(
            &[tr("Ask an agent"), tr("Approval")],
            Some(usize::from(step.kind == StepKind::Approve)),
        )
        .label(tr("Step kind"))
        .fit()
        .on_pick(move |s: &mut App, choice: usize, _| {
            if let Some(step) = s.workflow_editor.steps.get_mut(i) {
                step.kind = if choice == 1 { StepKind::Approve } else { StepKind::Ask };
            }
        })
        .build(k)
        .key(format!("step-{i}-kind"));
        let header = row()
            .w_full()
            .gap(10.0)
            .center_y()
            .child(
                text(trf("Step {number}", &[("number", &(i + 1).to_string())]))
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base),
            )
            .child(kind)
            .child(spacer())
            .child(
                Button::new(tr("Remove"))
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(move |s: &mut App| s.remove_step(i))
                    .build(k)
                    .key(format!("step-{i}-remove")),
            );
        let mut card =
            col().w_full().gap(8.0).padding(12.0).radius(k.radius.lg).border(1.0, k.c.border_weak).child(header);
        if step.kind == StepKind::Ask {
            if members.is_empty() {
                card = card.child(text(tr("This channel has no agents yet.")).font(k.ty.small).color(k.c.warning.fg));
            } else {
                let names: Vec<&str> = members.iter().map(|a| a.name()).collect();
                let ids: Vec<_> = members.iter().map(|a| a.id).collect();
                let chosen = ids.iter().position(|&id| Some(id) == step.agent);
                card = card.child(
                    SegmentedControl::new(&names, chosen)
                        .label(tr("Agent"))
                        .fit()
                        .on_pick(move |s: &mut App, choice: usize, _| {
                            if let (Some(step), Some(&agent)) = (s.workflow_editor.steps.get_mut(i), ids.get(choice)) {
                                step.agent = Some(agent);
                            }
                        })
                        .build(k)
                        .key(format!("step-{i}-agent")),
                );
            }
        }
        let placeholder = match step.kind {
            StepKind::Ask => tr("What to do. For example: Write this week's report in report.md, from the git log."),
            StepKind::Approve => tr("What to check before going on. For example: Read report.md. Publish it?"),
        };
        card = card.child(
            TextArea::new(&step.text)
                .placeholder(placeholder)
                .label(trf("Step {number} text", &[("number", &(i + 1).to_string())]))
                .width(None)
                .rows(3)
                .on_edit(move |s: &mut App| &mut s.workflow_editor.steps[i].text)
                .build(k)
                .key(format!("step-{i}-text")),
        );
        list = list.child(card);
    }
    let add = row()
        .gap(8.0)
        .child(
            Button::new(tr("Add a step"))
                .variant(ButtonVariant::Neutral)
                .on_press(|s: &mut App| s.add_step(StepKind::Ask))
                .build(k)
                .key("add-ask-step"),
        )
        .child(
            Button::new(tr("Add an approval"))
                .variant(ButtonVariant::Neutral)
                .on_press(|s: &mut App| s.add_step(StepKind::Approve))
                .build(k)
                .key("add-approval-step"),
        );
    list = list.child(add);
    form::group(
        mark("Steps"),
        mark("Each step waits for the one before. An approval waits for you, as long as it takes."),
        list,
        k,
    )
}

/// Its latest runs: when each started, how, how it ended, and how long it took.
fn past_runs(app: &App, k: &Kit) -> El {
    use rtveli_core::model::RunTrigger;
    let editor = &app.workflow_editor;
    let mut list = col().key("workflow-runs").w_full().gap(0.0);
    if let Some(error) = &editor.runs_error {
        list = list.child(text(error.clone()).font(k.ty.small).color(k.c.danger.fg).wrap().w_full());
    } else if editor.runs.is_empty() {
        list = list.child(text(tr("No runs yet.")).font(k.ty.small).color(k.c.text_muted));
    }
    for run in &editor.runs {
        let step = (run.step + 1).to_string();
        let step = [("step", step.as_str())];
        let (word, color) = match run.status {
            RunStatus::Running => (tr("Running"), k.c.info.fg),
            RunStatus::AwaitingApproval => (trf("Waiting for approval at step {step}", &step), k.c.warning.fg),
            RunStatus::Done => (tr("Done"), k.c.success.fg),
            RunStatus::Rejected => (trf("Rejected at step {step}", &step), k.c.text_muted),
            RunStatus::Failed => (trf("Failed at step {step}", &step), k.c.danger.fg),
            RunStatus::Cancelled => (trf("Stopped at step {step}", &step), k.c.text_muted),
        };
        let time = app.core.local_time(run.started_at);
        let when = match run.trigger {
            RunTrigger::Schedule => trf("{time} on schedule", &[("time", &time)]),
            RunTrigger::Manual => trf("{time} by hand", &[("time", &time)]),
        };
        let took = run.finished_at.map(|end| format!(" · {}", took(end.0 - run.started_at.0))).unwrap_or_default();
        list = list.child(
            row()
                .key(format!("workflow-run-{}", run.id.0))
                .w_full()
                .gap(8.0)
                .py(6.0)
                .center_y()
                .child(rune::el().size(7.0, 7.0).radius(4.0).fill(color))
                .child(text(when).font(k.ty.small).color(k.c.text_base).shrink())
                .child(spacer())
                .child(text(format!("{word}{took}")).font(k.ty.small).color(k.c.text_muted)),
        );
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

/// A day's short name, as the schedule's checkboxes show it.
fn day_short(day: Weekday) -> String {
    match day {
        Weekday::Monday => tr("Mon"),
        Weekday::Tuesday => tr("Tue"),
        Weekday::Wednesday => tr("Wed"),
        Weekday::Thursday => tr("Thu"),
        Weekday::Friday => tr("Fri"),
        Weekday::Saturday => tr("Sat"),
        Weekday::Sunday => tr("Sun"),
    }
}

fn status_line(app: &App, workflow: rtveli_core::model::WorkflowId, k: &Kit) -> El {
    let mut parts = Vec::new();
    if let Some(next) = app.core.next_run_at(workflow) {
        parts.push(trf("Next run {time}", &[("time", &app.core.local_time(next))]));
    }
    if let Some(run) = app.core.last_run(workflow) {
        let state = match run.status {
            RunStatus::Running => tr("running now"),
            RunStatus::AwaitingApproval => {
                trf("waiting for your approval (step {step})", &[("step", &(run.step + 1).to_string())])
            }
            RunStatus::Done => tr("last run finished"),
            RunStatus::Rejected => tr("last run rejected"),
            RunStatus::Failed => tr("last run failed"),
            RunStatus::Cancelled => tr("last run stopped"),
        };
        parts.push(state);
    }
    let line = if parts.is_empty() { tr("Not run yet.") } else { parts.join(" · ") };
    text(line).key("workflow-status").font(k.ty.small).color(k.c.text_muted).wrap().w_full()
}
