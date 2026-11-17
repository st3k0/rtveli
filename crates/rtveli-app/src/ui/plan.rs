//! A message's plan: the tasks an agent's turn put up to answer it (a channel lead splitting the
//! work), under that message, with where each stands now. Drawn from the board's tasks, so it
//! moves as they do; pressing one opens it.

use rtveli_core::model::{MessageId, Task, TaskStatus};
use rtveli_i18n::{tr, trf};
use rune::{El, col, row, text};
use rune_kit::Kit;

use super::{avatar, icons};
use crate::app::App;

/// The plan answering one of `messages`, if an agent made one: the tasks asked in them.
pub fn view(app: &App, messages: &[MessageId], k: &Kit) -> Option<El> {
    let tasks: Vec<&Task> =
        app.core.tasks().iter().filter(|t| t.asked_in.is_some_and(|m| messages.contains(&m))).collect();
    let first = tasks.first()?.asked_in?;
    let done = tasks.iter().filter(|t| t.status == TaskStatus::Done).count();
    let mut card = col()
        .key(format!("plan-{}", first.0))
        .w_full()
        .max_w(620.0)
        .gap(4.0)
        .padding(12.0)
        .radius(k.radius.lg)
        .fill(super::style::subtle(k))
        .border(1.0, k.c.border_weak)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .pb(4.0)
                .child(rune::icon(&icons::LIST_TODO, 14.0).color(k.c.text_muted))
                .child(text(tr("Plan")).font(k.ty.small_medium).color(k.c.text_muted))
                .child(rune::spacer())
                .child(
                    text(trf(
                        "{done} of {total} done",
                        &[("done", &done.to_string()), ("total", &tasks.len().to_string())],
                    ))
                    .font(k.ty.small)
                    .color(k.c.text_faint),
                ),
        );
    for task in tasks {
        card = card.child(step(app, task, k));
    }
    Some(row().w_full().justify_center().child(card))
}

/// One task: whether it's done, what it is, who does it, where it stands.
fn step(app: &App, task: &Task, k: &Kit) -> El {
    let id = task.id;
    let (glyph, color) = match task.status {
        TaskStatus::Done => (&icons::CHECK, k.c.success.fg),
        TaskStatus::Review => (&icons::CIRCLE_ALERT, k.c.warning.fg),
        TaskStatus::Doing => (&icons::ROTATE_CCW, k.c.info.fg),
        TaskStatus::Todo => (&icons::SQUARE, k.c.text_faint),
    };
    let done = task.status == TaskStatus::Done;
    let mut line = row()
        .key(format!("plan-task-{}", id.0))
        .role("button")
        .label(task.spec.title.clone())
        .focusable(true)
        .w_full()
        .px(6.0)
        .py(5.0)
        .gap(8.0)
        .radius(8.0)
        .center_y()
        .child(rune::icon(glyph, 14.0).color(color))
        .child(
            text(format!("#{} {}", id.0, task.spec.title))
                .font(k.ty.ui)
                .color(if done { k.c.text_muted } else { k.c.text_base })
                .truncate()
                .grow(1.0)
                .shrink(),
        );
    if let Some(agent) = task.spec.assignee.and_then(|a| app.core.agent(a)) {
        line = line
            .child(avatar::agent(app, agent.id, super::style::FACE_INLINE))
            .child(text(agent.name().to_string()).font(k.ty.small).color(k.c.text_muted));
    }
    line = line
        .child(text(status_word(task.status)).font(k.ty.small).color(color))
        .on_press(move |s: &mut App| s.edit_task(id));
    k.interactive(line)
}

/// Where a task stands, in words: its status as the board names it.
pub fn status_word(status: TaskStatus) -> String {
    match status {
        TaskStatus::Todo => tr("To do"),
        TaskStatus::Doing => tr("Doing"),
        TaskStatus::Review => tr("In review"),
        TaskStatus::Done => tr("Done"),
    }
}
