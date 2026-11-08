//! The task board: To do, Doing, In review and Done, each task a card with who does it (and the
//! branch their work is on), and what can happen to it next. A form above writes a task.

use rtveli_core::model::{ChannelKind, Task, TaskStatus};
use rune::{El, ScrollSpec, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit, TextArea, TextInput};

use super::{avatar, chat, form, header_bar, separator, tone};
use crate::app::App;

pub fn view(app: &App, k: &Kit) -> El {
    let header = header_bar("board-header")
        .child(text("Board").font(k.ty.ui_medium).color(k.c.text_base))
        .child(spacer())
        .children(app.core.place().can_manage().then(|| {
            Button::new("Import GitHub issues")
                .variant(ButtonVariant::GhostMuted)
                .on_press(App::toggle_import)
                .build(k)
                .key("board-import")
        }))
        .child(
            Button::new("New task").variant(ButtonVariant::Submit).on_press(App::new_task).build(k).key("board-new"),
        );
    let mut body = col().key("board").w_full().padding(20.0).gap(16.0);
    if app.import.choosing {
        let mut whose = row()
            .key("import-choose")
            .w_full()
            .gap(6.0)
            .flex_wrap()
            .center_y()
            .child(text("The open issues of the repository of").font(k.ty.small).color(k.c.text_muted));
        for agent in app.core.agents() {
            let id = agent.id;
            whose = whose.child(
                Button::new(agent.name())
                    .on_press(move |s: &mut App| s.import_issues(id))
                    .build(k)
                    .key(format!("import-from-{}", id.0)),
            );
        }
        body = body.child(whose);
    }
    if let Some(note) = &app.import.note {
        body = body.child(text(note.clone()).key("import-note").font(k.ty.small).color(k.c.text_muted).wrap().w_full());
    }
    if app.task_form.open {
        body = body.child(task_form(app, k));
    }
    let mut columns = row().w_full().gap(12.0).items_start();
    for status in TaskStatus::ALL {
        let tasks: Vec<&Task> = app.core.tasks().iter().filter(|t| t.status == status).collect();
        let mut column = col()
            .key(format!("board-{}", status.as_str()))
            .grow(1.0)
            .min_w(0.0)
            .gap(8.0)
            .padding(10.0)
            .radius(12.0)
            .fill(tone(k, 0.03))
            .child(
                row()
                    .gap(6.0)
                    .center_y()
                    .child(text(status.label()).font(k.ty.small_medium).color(k.c.text_muted))
                    .child(text(tasks.len().to_string()).font(k.ty.small).color(k.c.text_faint)),
            );
        if tasks.is_empty() {
            column = column.child(text("Nothing here.").font(k.ty.small).color(k.c.text_faint).py(6.0));
        }
        for task in tasks {
            column = column.child(card(app, task, k));
        }
        columns = columns.child(column);
    }
    body = body.child(columns);
    col()
        .key("board-pane")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(header)
        .child(separator(k))
        .child(body.scroll(ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0))
}

fn card(app: &App, task: &Task, k: &Kit) -> El {
    let id = task.id;
    let mut out = col()
        .key(format!("task-{}", id.0))
        .role("button")
        .label(task.spec.title.clone())
        .help("Edit")
        .w_full()
        .padding(10.0)
        .gap(8.0)
        .radius(10.0)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_weak)
        .child(text(task.spec.title.clone()).font(k.ty.ui_medium).color(k.c.text_base).wrap().w_full());
    if !task.spec.notes.is_empty() {
        let first = task.spec.notes.lines().next().unwrap_or_default().to_string();
        out = out.child(text(first).font(k.ty.small).color(k.c.text_muted).truncate().w_full());
    }
    let mut who = row().gap(6.0).center_y();
    match task.spec.assignee.and_then(|a| app.core.agent(a)) {
        Some(agent) => {
            who = who
                .child(avatar::agent(app, agent.id, 18.0))
                .child(text(agent.name().to_string()).font(k.ty.small).color(k.c.text_muted));
            if let Some(branch) = app.core.branch_of(agent.id) {
                who = who.child(chat::branch_pill(&branch, k));
            }
        }
        None => who = who.child(text("Nobody yet").font(k.ty.small).color(k.c.text_faint)),
    }
    out = out.child(who);
    if let Some(source) = &task.spec.source {
        out = out.child(text(source.clone()).font(k.ty.small).color(k.c.text_faint).truncate().w_full());
    }
    let button = |label: &str, key: &str, variant: ButtonVariant, press: Box<dyn Fn(&mut App)>| {
        Button::new(label)
            .variant(variant)
            .on_press(move |s: &mut App| press(s))
            .build(k)
            .key(format!("task-{key}-{}", id.0))
    };
    let mut actions = row().gap(4.0).flex_wrap();
    match task.status {
        TaskStatus::Todo if task.spec.assignee.is_some() => {
            actions =
                actions.child(button("Start", "start", ButtonVariant::Submit, Box::new(move |s| s.start_task(id))));
        }
        TaskStatus::Todo => {}
        TaskStatus::Doing => {
            actions = actions.child(button(
                "Open chat",
                "chat",
                ButtonVariant::Neutral,
                Box::new(move |s| s.open_task_chat(id)),
            ));
        }
        TaskStatus::Review => {
            actions = actions
                .child(button(
                    "Done",
                    "done",
                    ButtonVariant::Submit,
                    Box::new(move |s| s.move_task(id, TaskStatus::Done)),
                ))
                .child(button("Open chat", "chat", ButtonVariant::Neutral, Box::new(move |s| s.open_task_chat(id))))
                .child(button(
                    "Back to To do",
                    "todo",
                    ButtonVariant::GhostMuted,
                    Box::new(move |s| s.move_task(id, TaskStatus::Todo)),
                ));
        }
        TaskStatus::Done => {
            actions = actions.child(button(
                "Reopen",
                "reopen",
                ButtonVariant::GhostMuted,
                Box::new(move |s| s.move_task(id, TaskStatus::Todo)),
            ));
        }
    }
    // Pressing the card (not a button on it) opens it to edit.
    k.interactive(out.child(actions).on_press(move |s: &mut App| s.edit_task(id)))
}

/// The task being written: its title, notes, who does it and where.
fn task_form(app: &App, k: &Kit) -> El {
    let editor = &app.task_form;
    let title = TextInput::new(&editor.title)
        .placeholder("Fix the failing sign-in test")
        .width(None)
        .on_edit(|s: &mut App| &mut s.task_form.title)
        .on_submit(|s: &mut App, _| s.save_task())
        .build(k)
        .key("task-title");
    let notes = TextArea::new(&editor.notes)
        .placeholder("Where, how, and what done looks like.")
        .rows(3)
        .width(None)
        .on_edit(|s: &mut App| &mut s.task_form.notes)
        .build(k)
        .key("task-notes");
    let chip = |key: String, label: String, chosen: bool, face: Option<El>, press: Box<dyn Fn(&mut App)>| {
        let mut chip = row()
            .key(key)
            .role("button")
            .label(label.clone())
            .gap(6.0)
            .px(10.0)
            .py(5.0)
            .radius(14.0)
            .center_y()
            .border(1.0, if chosen { k.c.text_base } else { k.c.border_weak })
            .on_press(move |s: &mut App| press(s));
        if let Some(face) = face {
            chip = chip.child(face);
        }
        chip = chip.child(text(label).font(k.ty.small_medium).color(k.c.text_base));
        if chosen { chip.fill(tone(k, 0.08)) } else { k.interactive(chip) }
    };
    let mut who = row().gap(6.0).flex_wrap().child(chip(
        "task-nobody".into(),
        "Nobody yet".into(),
        editor.assignee.is_none(),
        None,
        Box::new(|s| s.choose_task_assignee(None)),
    ));
    for agent in app.core.agents() {
        let id = agent.id;
        who = who.child(chip(
            format!("task-assignee-{}", id.0),
            agent.name().to_string(),
            editor.assignee == Some(id),
            Some(avatar::agent(app, id, 16.0)),
            Box::new(move |s| s.choose_task_assignee(Some(id))),
        ));
    }
    let mut place = row().gap(6.0).flex_wrap().child(chip(
        "task-place-own".into(),
        "Its agent's own chat".into(),
        editor.channel.is_none(),
        None,
        Box::new(|s| s.choose_task_channel(None)),
    ));
    for channel in app.core.channels().iter().filter(|c| c.kind == ChannelKind::Group) {
        let id = channel.id;
        place = place.child(chip(
            format!("task-place-{}", id.0),
            format!("#{}", channel.name()),
            editor.channel == Some(id),
            None,
            Box::new(move |s| s.choose_task_channel(Some(id))),
        ));
    }
    let mut out = col()
        .key("task-form")
        .w_full()
        .max_w(720.0)
        .padding(14.0)
        .gap(10.0)
        .radius(12.0)
        .fill(tone(k, 0.03))
        .border(1.0, k.c.border_weak)
        .child(title)
        .child(notes)
        .child(text("Who does it").font(k.ty.small_medium).color(k.c.text_muted))
        .child(who)
        .child(text("Where it's worked on").font(k.ty.small_medium).color(k.c.text_muted))
        .child(place);
    if let Some(error) = &editor.error {
        out = out.child(form::error("task-error", error, k));
    }
    let mut buttons = row().w_full().gap(8.0);
    if let Some(id) = editor.editing.filter(|_| app.core.place().can_manage()) {
        buttons = buttons.child(
            Button::new("Delete task")
                .variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut App| {
                    s.delete_task(id);
                    s.cancel_task();
                })
                .build(k)
                .key("task-delete"),
        );
    }
    out.child(
        buttons
            .child(spacer())
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(App::cancel_task)
                    .build(k)
                    .key("task-cancel"),
            )
            .child(
                Button::new(if editor.editing.is_some() { "Save" } else { "Put it on the board" })
                    .variant(ButtonVariant::Submit)
                    .on_press(App::save_task)
                    .build(k)
                    .key("task-save"),
            ),
    )
}
