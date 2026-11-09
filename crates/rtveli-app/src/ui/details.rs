//! The details beside a chat. For an agent: who it is and what it runs on, how much of its
//! context and plan it has used, its branch, its tasks, what it remembers and its standing
//! permissions. For a group channel: its topic, members, tasks and workflows. Each part folds.

use rtveli_core::model::{Agent, AgentId, Channel, ChannelKind, Task, TaskStatus};
use rtveli_i18n::{mark, tr, trf, trn};
use rune::{El, col, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{avatar, chat, header_bar, icons, memory, panes, rules, status_color, status_label, tone};
use crate::app::App;

pub fn view(app: &App, channel: &Channel, k: &Kit) -> El {
    let parts = match channel.kind {
        ChannelKind::Direct => match channel.spec.members.first().and_then(|&a| app.core.agent(a)) {
            Some(agent) => agent_parts(app, agent, channel, k),
            None => Vec::new(),
        },
        ChannelKind::Group => channel_parts(app, channel, k),
    };
    let bar = header_bar("details-header")
        .px(12.0)
        .child(text(tr("Details")).font(k.ty.ui_medium).color(k.c.text_base))
        .child(spacer())
        .child(panes::right_toggle(app, k));
    col()
        .key("details")
        .w_full()
        .h_full()
        .fill(k.c.surface_base)
        .child(bar)
        .child(super::scrolling("details-body", col().w_full().px(14.0).pb(16.0).gap(14.0).children(parts)))
}

fn agent_parts(app: &App, agent: &Agent, channel: &Channel, k: &Kit) -> Vec<El> {
    let id = agent.id;
    let manage = app.core.place().can_manage();
    let status = app.core.status(id, channel.id);
    let mut card =
        col().key("details-agent").w_full().gap(10.0).child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .child(avatar::agent_with_status(app, id, status, 40.0, k.c.surface_base, k))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(agent.name().to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
                        .child(row().gap(6.0).center_y().child(super::dot(status_color(status, k), 7.0)).child(
                            text(tr(status_label(status))).key("status").font(k.ty.small).color(k.c.text_muted),
                        )),
                ),
        );
    if !agent.role().is_empty() {
        card = card.child(text(agent.role().to_string()).font(k.ty.small).color(k.c.text_muted).wrap().w_full());
    }
    card = card
        .child(fact(&icons::BOT, chat::provider_line(app, id), k))
        .child(fact(&icons::FOLDER_OPEN, super::tidy_path(&agent.spec.folder), k).key("details-folder"));
    if let Some(usage) = app.core.usage(id, channel.id) {
        card = card.child(
            fact(&icons::BRAIN, trf("Context: {usage}", &[("usage", &chat::usage_label(usage))]), k).key("usage"),
        );
    }
    if let Some(kind) = app.core.active_provider(id).map(|p| p.kind())
        && let Some(plan) = super::plan_usage_text(app, kind)
    {
        card = card.child(fact(&icons::INFO, trf("Plan used: {plan}", &[("plan", &plan)]), k).key("details-plan"));
    }
    let mut buttons = row().gap(8.0).flex_wrap();
    if manage {
        buttons = buttons.child(
            Button::new(tr("Edit agent"))
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut App| s.edit_agent(id))
                .build(k)
                .key("edit-agent"),
        );
    }
    card = card.child(buttons.child(export_button(k)));
    let mut parts = vec![card];

    if let Some(branch) = app.core.branch_of(id) {
        let changes = branch.changes;
        let mut body = col().w_full().gap(8.0).child(chat::branch_pill(&branch, k).key("details-branch"));
        let summary = if changes.files == 0 {
            trf("Nothing changed since it forked from {base}.", &[("base", &branch.base)])
        } else {
            trn(
                u64::from(changes.files),
                "{n} file changed since it forked from {base}.",
                "{n} files changed since it forked from {base}.",
                &[("base", &branch.base)],
            )
        };
        body = body.child(text(summary).font(k.ty.small).color(k.c.text_muted).wrap().w_full());
        body = body.child(
            row().child(
                Button::new(tr("Review changes"))
                    .variant(ButtonVariant::Neutral)
                    .on_press(move |s: &mut App| s.open_changes(id))
                    .build(k)
                    .key("details-review"),
            ),
        );
        parts.push(section(app, mark("Branch"), body, k));
    }

    let tasks: Vec<&Task> = app
        .core
        .tasks()
        .iter()
        .filter(|t| t.status != TaskStatus::Done)
        .filter(|t| t.spec.assignee == Some(id) || t.spec.channel == Some(channel.id))
        .collect();
    if !tasks.is_empty() {
        parts.push(section(app, mark("Tasks"), task_list(app, &tasks, k), k));
    }
    parts.push(section(app, mark("Memory"), memory::view(app, Some(id), k), k));
    parts.push(section(app, mark("Permissions"), rules::list(app, Some(id), k), k));
    parts
}

fn channel_parts(app: &App, channel: &Channel, k: &Kit) -> Vec<El> {
    let manage = app.core.place().can_manage();
    let topic = if channel.spec.topic.is_empty() { tr("No topic") } else { channel.spec.topic.clone() };
    let mut card = col()
        .key("details-channel")
        .w_full()
        .gap(8.0)
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(
                    row()
                        .size(40.0, 40.0)
                        .radius(12.0)
                        .fill(tone(k, 0.08))
                        .center()
                        .child(icon(&icons::HASH, 20.0).color(k.c.text_muted)),
                )
                .child(text(channel.name().to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink()),
        )
        .child(text(topic).font(k.ty.small).color(k.c.text_muted).wrap().w_full());
    let mut buttons = row().gap(8.0).flex_wrap();
    if manage {
        buttons = buttons.child(
            Button::new(tr("Edit channel"))
                .variant(ButtonVariant::Neutral)
                .on_press(App::edit_channel)
                .build(k)
                .key("edit-channel"),
        );
    }
    card = card.child(buttons.child(export_button(k)));
    let mut parts = vec![card];

    let members: Vec<&Agent> = channel.spec.members.iter().filter_map(|&a| app.core.agent(a)).collect();
    let mut list = col().key("members").w_full().gap(1.0);
    if members.is_empty() {
        list = list.child(text(tr("No agents here yet.")).font(k.ty.small).color(k.c.text_muted));
    }
    for agent in members {
        list = list.child(member(app, agent.id, channel, k));
    }
    parts.push(section(app, mark("Members"), list, k));

    let tasks: Vec<&Task> = app
        .core
        .tasks()
        .iter()
        .filter(|t| t.status != TaskStatus::Done && t.spec.channel == Some(channel.id))
        .collect();
    if !tasks.is_empty() {
        parts.push(section(app, mark("Tasks"), task_list(app, &tasks, k), k));
    }
    let workflows: Vec<_> = app.core.workflows().iter().filter(|w| w.spec.channel == channel.id).collect();
    if !workflows.is_empty() {
        let mut list = col().w_full().gap(1.0);
        for workflow in workflows {
            let id = workflow.id;
            list = list.child(link_row(
                format!("details-workflow-{}", id.0),
                rune::icon(&icons::WORKFLOW, 16.0).color(k.c.text_muted),
                workflow.name(),
                move |s: &mut App| s.edit_workflow(id),
                k,
            ));
        }
        parts.push(section(app, mark("Workflows"), list, k));
    }
    parts
}

/// A member with how they're doing; pressing one opens their direct messages.
fn member(app: &App, agent: AgentId, channel: &Channel, k: &Kit) -> El {
    let Some(a) = app.core.agent(agent) else { return col() };
    let status = app.core.status(agent, channel.id);
    let face = avatar::agent_with_status(app, agent, status, 24.0, k.c.surface_base, k);
    let mut line = link_row(format!("member-{}", agent.0), face, a.name(), move |s: &mut App| s.open_agent(agent), k);
    if channel.spec.lead == Some(agent) {
        line = line.child(
            text(tr("Lead"))
                .key(format!("lead-badge-{}", agent.0))
                .font(k.ty.small_medium)
                .color(k.c.info.fg)
                .help(tr("Messages that mention nobody go to it.")),
        );
    }
    line.child(text(tr(status_label(status))).font(k.ty.small).color(k.c.text_faint))
}

fn task_list(app: &App, tasks: &[&Task], k: &Kit) -> El {
    let mut list = col().w_full().gap(1.0);
    for task in tasks {
        let id = task.id;
        let color = match task.status {
            TaskStatus::Review => k.c.warning.fg,
            TaskStatus::Doing => k.c.info.fg,
            _ => k.c.text_faint,
        };
        let who = task
            .spec
            .assignee
            .and_then(|a| app.core.agent(a))
            .map_or_else(|| tr("nobody yet"), |a| a.name().to_string());
        list = list.child(
            link_row(
                format!("details-task-{}", id.0),
                super::dot(color, 8.0).mx(4.0),
                &task.spec.title,
                move |s: &mut App| s.edit_task(id),
                k,
            )
            .help(format!("{} · {who}", super::plan::status_word(task.status))),
        );
    }
    list
}

/// A part that folds; its open state is kept per title.
fn section(app: &App, title: &'static str, body: El, k: &Kit) -> El {
    let open = !app.details_closed.contains(title);
    let key = format!("details-{}", title.to_lowercase());
    let head = row()
        .key(format!("{key}-toggle"))
        .role("button")
        .label(tr(title))
        .focusable(true)
        .expanded(open)
        .w_full()
        .py(4.0)
        .gap(4.0)
        .center_y()
        .child(text(tr(title)).font(k.ty.small_medium).color(k.c.text_muted))
        .child(icon(if open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT }, 13.0).color(k.c.text_faint))
        .on_press(move |s: &mut App| {
            if !s.details_closed.remove(title) {
                s.details_closed.insert(title);
            }
        });
    let mut part = col().key(key).w_full().gap(6.0).child(head);
    if open {
        part = part.child(body);
    }
    part
}

/// An icon and a line of muted text.
fn fact(glyph: &'static rune::Icon, line: String, k: &Kit) -> El {
    row()
        .w_full()
        .gap(8.0)
        .child(icon(glyph, 15.0).color(k.c.text_faint))
        .child(text(line).font(k.ty.small).color(k.c.text_muted).wrap().grow(1.0).shrink())
}

/// A pressable row: a face, a name.
fn link_row(key: String, face: El, name: &str, press: impl Fn(&mut App) + 'static, k: &Kit) -> El {
    let row = row()
        .key(key)
        .role("button")
        .label(name.to_string())
        .focusable(true)
        .w_full()
        .px(6.0)
        .py(5.0)
        .gap(8.0)
        .radius(8.0)
        .center_y()
        .child(face)
        .child(text(name.to_string()).font(k.ty.ui).color(k.c.text_base).truncate().grow(1.0).shrink())
        .on_press(press);
    k.interactive(row)
}

/// Save the open chat as Markdown.
fn export_button(k: &Kit) -> El {
    Button::new(tr("Export chat…"))
        .variant(ButtonVariant::GhostMuted)
        .on_press_tx(App::export_chat)
        .build(k)
        .key("export-chat")
}
