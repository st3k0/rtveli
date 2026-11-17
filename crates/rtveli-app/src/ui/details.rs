//! The details beside a chat, inside its card. For an agent: who it is and how it's doing, what
//! it's on now, an About card (what it runs on, its folder, its context and plan use), its
//! branch, tasks, memory and standing permissions. For a group channel: its topic, members (with
//! what each is on), tasks and workflows. Each part folds.

use rtveli_core::model::{Agent, AgentId, Channel, ChannelKind, Task, TaskStatus};
use rtveli_i18n::{mark, tr, trf, trn};
use rune::{Color, El, col, el, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{activity, avatar, chat, header_bar, icons, logos, memory, panes, rules, status_color, status_label, tone};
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
        .child(text(tr("Details")).font(k.ty.small_medium).color(k.c.text_faint))
        .child(spacer())
        .child(panes::right_toggle(app, k));
    col()
        .key("details")
        .w_full()
        .h_full()
        .child(bar)
        .child(super::scrolling("details-body", col().w_full().px(14.0).pb(16.0).gap(16.0).children(parts)))
}

fn agent_parts(app: &App, agent: &Agent, channel: &Channel, k: &Kit) -> Vec<El> {
    let id = agent.id;
    let manage = app.core.place().can_manage();
    let status = app.core.status(id, channel.id);
    let mut hero = col().key("details-agent").w_full().gap(10.0).child(
        row()
            .w_full()
            .gap(12.0)
            .center_y()
            .child(avatar::agent_with_status(app, id, status, 48.0, k.c.bg_base, k))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(4.0)
                    .child(text(agent.name().to_string()).font(k.ty.body_medium).color(k.c.text_base).truncate())
                    .child(row().child(status_pill(status_color(status, k), &tr(status_label(status)), k))),
            ),
    );
    if app.core.is_paused(id) {
        let waiting: usize = app.core.channels().iter().map(|c| app.core.queued(id, c.id)).sum();
        let note = if waiting > 0 {
            trn(waiting as u64, "Paused. {n} thing waits for it.", "Paused. {n} things wait for it.", &[])
        } else {
            tr("Paused. It starts nothing new until resumed.")
        };
        hero = hero.child(text(note).key("details-paused").font(k.ty.small).color(k.c.warning.fg).wrap().w_full());
    }
    if !agent.role().is_empty() {
        hero = hero.child(text(agent.role().to_string()).font(k.ty.small).color(k.c.text_muted).wrap().w_full());
    }
    let mut buttons = row().gap(6.0).flex_wrap();
    if manage {
        buttons = buttons.child(
            Button::new(tr("Edit agent"))
                .variant(ButtonVariant::Neutral)
                .icon(&icons::PENCIL)
                .on_press(move |s: &mut App| s.edit_agent(id))
                .build(k)
                .key("edit-agent"),
        );
        let paused = app.core.is_paused(id);
        let (label, help) = if paused {
            (tr("Resume"), tr("Start what waits for it again"))
        } else {
            (tr("Pause"), tr("Let it finish this turn, then start nothing new until resumed"))
        };
        buttons = buttons.child(
            Button::new(label)
                .variant(ButtonVariant::Neutral)
                .help(help)
                .on_press(move |s: &mut App| s.pause_agent(id, !paused))
                .build(k)
                .key("details-pause"),
        );
    }
    hero = hero.child(buttons.child(export_button(k)));
    let mut parts = vec![hero];

    // What it's on now, while it works or work waits for it.
    let waiting = app.core.queued(id, channel.id);
    if status.is_busy() || waiting > 0 {
        let doing = activity::doing_now(app, id, channel).unwrap_or_else(|| tr(status_label(status)));
        let mut now = row()
            .key("details-now")
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(10.0)
            .radius(10.0)
            .center_y()
            .fill(k.c.info.bg)
            .child(if status.is_busy() {
                rune_kit::Spinner::new().size(12.0).color(k.c.info.fg).build(k)
            } else {
                icon(&icons::LIST_TODO, 14.0).color(k.c.info.fg)
            })
            .child(text(doing).font(k.ty.small).color(k.c.text_base).wrap().grow(1.0).shrink());
        if waiting > 0 {
            now = now.child(
                text(trn(waiting as u64, "{n} waiting", "{n} waiting", &[])).font(k.ty.small).color(k.c.text_muted),
            );
        }
        parts.push(now);
    }

    // About: what it runs on, where, and how much it has used.
    let mut about = Vec::new();
    let logo = match app.core.active_provider(id).map(|p| p.kind()) {
        Some(kind) => logos::logo(kind, 15.0, k),
        None => icon(&icons::BOT, 15.0).color(k.c.text_faint),
    };
    about.push(fact_row("details-provider", logo, tr("Runs on"), text_value(chat::provider_line(app, id), k), k));
    about.push(fact_row(
        "details-folder",
        icon(&icons::FOLDER_OPEN, 15.0).color(k.c.text_faint),
        tr("Folder"),
        text_value(super::tidy_path(&agent.spec.folder), k),
        k,
    ));
    if let Some(usage) = app.core.usage(id, channel.id) {
        let used = if usage.size == 0 { 0.0 } else { usage.used as f32 / usage.size as f32 };
        about.push(fact_row(
            "usage",
            icon(&icons::BRAIN, 15.0).color(k.c.text_faint),
            tr("Context"),
            meter(used, chat::usage_label(usage), k),
            k,
        ));
    }
    if let Some(kind) = app.core.active_provider(id).map(|p| p.kind()) {
        let windows = app.core.plan_usage(kind);
        if !windows.is_empty() {
            let mut bars = col().w_full().gap(8.0);
            for w in windows {
                let percent = format!("{:.0}%", w.used_percent);
                let label = match w.resets_at {
                    Some(at) => trf(
                        "{window} {percent} · until {time}",
                        &[("window", &w.label), ("percent", &percent), ("time", &app.core.local_time(at))],
                    ),
                    None => format!("{} {percent}", w.label),
                };
                bars = bars.child(meter(w.used_percent / 100.0, label, k));
            }
            about.push(fact_row(
                "details-plan",
                icon(&icons::CHART_COLUMN, 15.0).color(k.c.text_faint),
                tr("Plan used"),
                bars,
                k,
            ));
        }
    }
    parts.push(group(&tr("About"), card(about, k), k));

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
                    .icon(&icons::GIT_BRANCH)
                    .on_press(move |s: &mut App| s.open_changes(id))
                    .build(k)
                    .key("details-review"),
            ),
        );
        parts.push(section(app, mark("Branch"), None, card(vec![body.padding(12.0)], k), k));
    }

    let tasks: Vec<&Task> = app
        .core
        .tasks()
        .iter()
        .filter(|t| t.status != TaskStatus::Done)
        .filter(|t| t.spec.assignee == Some(id) || t.spec.channel == Some(channel.id))
        .collect();
    if !tasks.is_empty() {
        parts.push(section(app, mark("Tasks"), Some(tasks.len()), task_list(app, &tasks, k), k));
    }
    parts.push(section(app, mark("Memory"), None, memory::view(app, Some(id), k), k));
    parts.push(section(app, mark("Permissions"), None, rules::list(app, Some(id), k), k));
    parts
}

fn channel_parts(app: &App, channel: &Channel, k: &Kit) -> Vec<El> {
    let manage = app.core.place().can_manage();
    let topic = if channel.spec.topic.is_empty() { tr("No topic") } else { channel.spec.topic.clone() };
    let mut hero = col()
        .key("details-channel")
        .w_full()
        .gap(10.0)
        .child(
            row()
                .gap(12.0)
                .center_y()
                .child(
                    row()
                        .size(48.0, 48.0)
                        .radius(14.0)
                        .fill(tone(k, 0.08))
                        .center()
                        .child(icon(&icons::HASH, 22.0).color(k.c.text_muted)),
                )
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(4.0)
                        .child(text(channel.name().to_string()).font(k.ty.body_medium).color(k.c.text_base).truncate())
                        .child(
                            text(trn(channel.spec.members.len() as u64, "{n} agent", "{n} agents", &[]))
                                .font(k.ty.small)
                                .color(k.c.text_muted),
                        ),
                ),
        )
        .child(text(topic).font(k.ty.small).color(k.c.text_muted).wrap().w_full());
    let mut buttons = row().gap(6.0).flex_wrap();
    if manage {
        buttons = buttons.child(
            Button::new(tr("Edit channel"))
                .variant(ButtonVariant::Neutral)
                .icon(&icons::PENCIL)
                .on_press(App::edit_channel)
                .build(k)
                .key("edit-channel"),
        );
    }
    hero = hero.child(buttons.child(export_button(k)));
    let mut parts = vec![hero];

    let members: Vec<&Agent> = channel.spec.members.iter().filter_map(|&a| app.core.agent(a)).collect();
    let mut list = col().key("members").w_full().gap(1.0);
    if members.is_empty() {
        list = list.child(text(tr("No agents here yet.")).font(k.ty.small).color(k.c.text_muted).px(6.0).py(4.0));
    }
    for agent in &members {
        list = list.child(member(app, agent.id, channel, k));
    }
    if manage {
        let add = row()
            .key("add-member")
            .role("button")
            .label(tr("Add an agent"))
            .focusable(true)
            .w_full()
            .px(6.0)
            .py(6.0)
            .gap(10.0)
            .radius(8.0)
            .center_y()
            .child(row().size(28.0, 28.0).center().child(icon(&icons::PLUS, 15.0).color(k.c.text_muted)))
            .child(text(tr("Add an agent")).font(k.ty.ui).color(k.c.text_muted))
            .on_press(App::edit_channel);
        list = list.child(k.interactive(add));
    }
    parts.push(section(app, mark("Members"), Some(members.len()), list, k));

    let tasks: Vec<&Task> = app
        .core
        .tasks()
        .iter()
        .filter(|t| t.status != TaskStatus::Done && t.spec.channel == Some(channel.id))
        .collect();
    if !tasks.is_empty() {
        parts.push(section(app, mark("Tasks"), Some(tasks.len()), task_list(app, &tasks, k), k));
    }
    let workflows: Vec<_> = app.core.workflows().iter().filter(|w| w.spec.channel == channel.id).collect();
    if !workflows.is_empty() {
        let count = workflows.len();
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
        parts.push(section(app, mark("Workflows"), Some(count), list, k));
    }
    parts
}

/// A member: face, name (and Lead), what it's on or how it is; pressing it opens its direct
/// messages.
fn member(app: &App, agent: AgentId, channel: &Channel, k: &Kit) -> El {
    let Some(a) = app.core.agent(agent) else { return col() };
    let status = app.core.status(agent, channel.id);
    let face = avatar::agent_with_status(app, agent, status, 28.0, k.c.bg_base, k);
    let mut name = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(text(a.name().to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink());
    if channel.spec.lead == Some(agent) {
        name = name.child(
            text(tr("Lead"))
                .key(format!("lead-badge-{}", agent.0))
                .font(k.ty.text_xsmall_medium)
                .color(k.c.info.fg)
                .px(6.0)
                .py(1.0)
                .radius(6.0)
                .fill(k.c.info.bg)
                .help(tr("Messages that mention nobody go to it.")),
        );
    }
    let busy = status.is_busy();
    let line = activity::doing_now(app, agent, channel).filter(|_| busy).unwrap_or_else(|| tr(status_label(status)));
    let line = text(line).font(k.ty.small).color(if busy { k.c.info.fg } else { k.c.text_faint }).truncate();
    let row = row()
        .key(format!("member-{}", agent.0))
        .role("button")
        .label(a.name().to_string())
        .focusable(true)
        .w_full()
        .px(6.0)
        .py(5.0)
        .gap(10.0)
        .radius(8.0)
        .center_y()
        .child(face)
        .child(col().grow(1.0).shrink().min_w(0.0).gap(1.0).child(name).child(line))
        .on_press(move |s: &mut App| s.open_agent(agent));
    k.interactive(row)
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
            .child(text(super::plan::status_word(task.status)).font(k.ty.small).color(color))
            .help(format!("{} · {who}", super::plan::status_word(task.status))),
        );
    }
    list
}

/// A part that folds, with how many things it holds; its open state is kept per title.
fn section(app: &App, title: &'static str, count: Option<usize>, body: El, k: &Kit) -> El {
    let open = !app.details_closed.contains(title);
    let key = format!("details-{}", title.to_lowercase());
    let mut head = row()
        .key(format!("{key}-toggle"))
        .role("button")
        .label(tr(title))
        .focusable(true)
        .expanded(open)
        .w_full()
        .py(4.0)
        .gap(6.0)
        .center_y()
        .child(text(tr(title)).font(k.ty.small_medium).color(k.c.text_muted));
    if let Some(count) = count {
        head = head.child(text(count.to_string()).font(k.ty.small).color(k.c.text_faint));
    }
    let head = head
        .child(spacer())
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

/// A titled part that doesn't fold.
fn group(title: &str, body: El, k: &Kit) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(text(title.to_string()).font(k.ty.small_medium).color(k.c.text_muted).py(4.0))
        .child(body)
}

/// Rows in a bordered card, a line between each.
fn card(rows: Vec<El>, k: &Kit) -> El {
    let mut out = col().w_full().radius(10.0).fill(tone(k, 0.025)).border(1.0, k.c.border_weak);
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            out = out.child(el().w_full().h(1.0).fill(k.c.border_weak));
        }
        out = out.child(r);
    }
    out
}

/// A card row: an icon, what it is, and its value under it.
fn fact_row(key: &str, glyph: El, label: String, value: El, k: &Kit) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .px(12.0)
        .py(10.0)
        .gap(10.0)
        .items_start()
        .child(row().size(16.0, 18.0).center().child(glyph))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(3.0)
                .child(text(label).font(k.ty.text_xsmall_medium).color(k.c.text_faint))
                .child(value),
        )
}

fn text_value(line: String, k: &Kit) -> El {
    text(line).font(k.ty.small).color(k.c.text_base).wrap().w_full()
}

/// A thin bar `used` (0 to 1) full, with its words under it; amber past 80%.
fn meter(used: f32, words: String, k: &Kit) -> El {
    let used = used.clamp(0.0, 1.0);
    let color = if used >= 0.8 { k.c.warning.fg } else { k.c.info.fg };
    let mut bar = row().w_full().h(4.0).radius(2.0).fill(tone(k, 0.1));
    if used > 0.0 {
        bar = bar.child(el().h_full().grow(used).radius(2.0).fill(color));
    }
    if used < 1.0 {
        bar = bar.child(el().h_full().grow(1.0 - used));
    }
    col().w_full().gap(4.0).child(text(words).font(k.ty.small).color(k.c.text_base).wrap().w_full()).child(bar)
}

/// How the agent is, as a dot and a word in a soft pill.
fn status_pill(color: Color, word: &str, k: &Kit) -> El {
    row()
        .gap(6.0)
        .center_y()
        .px(8.0)
        .py(2.0)
        .radius(10.0)
        .fill(tone(k, 0.06))
        .child(super::dot(color, 7.0))
        .child(text(word.to_string()).key("status").font(k.ty.small).color(k.c.text_muted))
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
