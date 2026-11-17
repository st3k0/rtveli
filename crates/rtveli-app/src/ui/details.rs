//! The details beside a chat, inside its card. For an agent: who it is and how it's doing, what
//! it's on now, an About card (what it runs on, its folder, its context and plan use), its
//! branch, tasks, memory and standing permissions. For a group channel: its topic, members (with
//! what each is on), tasks and workflows. Each part folds.

use rtveli_core::model::{Agent, AgentId, Channel, ChannelKind, Task, TaskStatus};
use rtveli_i18n::{mark, tr, trf, trn};
use rune::{El, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::style::{self, Fold, L, M, S, Tone, XL};
use super::{activity, avatar, chat, icons, logos, memory, rules, status_color, status_label};
use crate::app::App;

pub fn view(app: &App, channel: &Channel, k: &Kit) -> El {
    let parts = match channel.kind {
        ChannelKind::Direct => match channel.spec.members.first().and_then(|&a| app.core.agent(a)) {
            Some(agent) => agent_parts(app, agent, channel, k),
            None => Vec::new(),
        },
        ChannelKind::Group => channel_parts(app, channel, k),
    };
    // No header of its own: the chat's header has the button that shows and hides it, so the
    // pane starts with who or what it's about.
    col()
        .key("details")
        .w_full()
        .h_full()
        .child(super::scrolling("details-body", col().w_full().px(L).pt(L).pb(L).gap(XL).children(parts)))
}

fn agent_parts(app: &App, agent: &Agent, channel: &Channel, k: &Kit) -> Vec<El> {
    let id = agent.id;
    let manage = app.core.place().can_manage();
    let status = app.core.status(id, channel.id);
    let mut hero = col().key("details-agent").w_full().gap(M).child(
        row()
            .w_full()
            .gap(M)
            .center_y()
            .child(avatar::agent_with_status(app, id, status, style::FACE_HERO, k.c.bg_base, k))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(4.0)
                    .child(text(agent.name().to_string()).font(super::title(k)).color(k.c.text_base).truncate())
                    .child(row().child(style::status_tag(status_color(status, k), tr(status_label(status)), k))),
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
    let mut buttons = row().gap(S).flex_wrap();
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
            .px(M)
            .py(style::ROW_PY)
            .gap(10.0)
            .radius(style::R_ROW)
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
        Some(kind) => logos::logo(kind, 16.0, k),
        None => icon(&icons::BOT, 16.0).color(k.c.icon_muted),
    };
    about.push(fact_row("details-provider", logo, tr("Runs on"), text_value(chat::provider_line(app, id), k), k));
    about.push(fact_row(
        "details-folder",
        icon(&icons::FOLDER_OPEN, 16.0).color(k.c.icon_muted),
        tr("Folder"),
        // One line, cut in the middle: the folder's own name, at the end, is the part people know.
        text(super::tidy_path(&agent.spec.folder))
            .font(k.ty.ui)
            .color(k.c.text_base)
            .truncate_middle()
            .w_full()
            .help(super::tidy_path(&agent.spec.folder)),
        k,
    ));
    if let Some(usage) = app.core.usage(id, channel.id) {
        let used = if usage.size == 0 { 0.0 } else { usage.used as f32 / usage.size as f32 };
        about.push(fact_row(
            "usage",
            icon(&icons::BRAIN, 16.0).color(k.c.icon_muted),
            tr("Context"),
            meter(used, chat::usage_label(usage), k),
            k,
        ));
    }
    if let Some(kind) = app.core.active_provider(id).map(|p| p.kind()) {
        let windows = app.core.plan_usage(kind);
        if !windows.is_empty() {
            let mut bars = col().w_full().gap(10.0);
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
                icon(&icons::CHART_COLUMN, 16.0).color(k.c.icon_muted),
                tr("Plan used"),
                bars,
                k,
            ));
        }
    }
    parts.push(style::section("details-about".into(), tr("About"), None, style::card_list(about, k), k));

    if let Some(branch) = app.core.branch_of(id) {
        let changes = branch.changes;
        let mut body = col().w_full().gap(S).child(chat::branch_pill(&branch, k).key("details-branch"));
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
        parts.push(section(app, mark("Branch"), None, style::card(k).padding(M).child(body), k));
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
        .gap(M)
        .child(
            row().gap(M).center_y().child(style::icon_tile(&icons::HASH, style::FACE_HERO, k)).child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(4.0)
                    .child(text(channel.name().to_string()).font(super::title(k)).color(k.c.text_base).truncate())
                    .child(
                        text(trn(channel.spec.members.len() as u64, "{n} agent", "{n} agents", &[]))
                            .font(k.ty.small)
                            .color(k.c.text_muted),
                    ),
            ),
        )
        .child(text(topic).font(k.ty.small).color(k.c.text_muted).wrap().w_full());
    let mut buttons = row().gap(S).flex_wrap();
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
    let mut list = col().key("members").w_full().gap(2.0);
    if members.is_empty() {
        list = list.child(style::note(tr("No agents here yet."), k));
    }
    for agent in &members {
        list = list.child(member(app, agent.id, channel, k));
    }
    if manage {
        let add = style::list_row("add-member".into(), tr("Add an agent"), false, k)
            .py(6.0)
            .child(
                row()
                    .size(style::FACE_MEMBER, style::FACE_MEMBER)
                    .center()
                    .child(icon(&icons::PLUS, 16.0).color(k.c.icon_muted)),
            )
            .child(text(tr("Add an agent")).font(k.ty.ui).color(k.c.text_muted))
            .on_press(App::edit_channel);
        list = list.child(add);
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
        let mut list = col().w_full().gap(2.0);
        for workflow in workflows {
            let id = workflow.id;
            list = list.child(link_row(
                format!("details-workflow-{}", id.0),
                rune::icon(&icons::WORKFLOW, 16.0).color(k.c.icon_muted),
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
    let face = avatar::agent_with_status(app, agent, status, style::FACE_MEMBER, k.c.bg_base, k);
    let mut name = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(text(a.name().to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink());
    if channel.spec.lead == Some(agent) {
        name = name.child(
            style::tag(tr("Lead"), Tone::Info, k)
                .key(format!("lead-badge-{}", agent.0))
                .help(tr("Messages that mention nobody go to it.")),
        );
    }
    let busy = status.is_busy();
    let line = activity::doing_now(app, agent, channel).filter(|_| busy).unwrap_or_else(|| tr(status_label(status)));
    let line = text(line).font(k.ty.small).color(if busy { k.c.info.fg } else { k.c.text_faint }).truncate();
    style::list_row(format!("member-{}", agent.0), a.name().to_string(), false, k)
        .py(6.0)
        .child(face)
        .child(style::two_lines(name, Some(line)))
        .on_press(move |s: &mut App| s.open_agent(agent))
}

fn task_list(app: &App, tasks: &[&Task], k: &Kit) -> El {
    let mut list = col().w_full().gap(2.0);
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
                super::dot(color, style::DOT).mx(4.0),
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
    let fold = Fold {
        open,
        press: Box::new(move |s: &mut App| {
            if !s.details_closed.remove(title) {
                s.details_closed.insert(title);
            }
        }),
    };
    let head = style::section_header(format!("{key}-toggle"), tr(title), count, Some(fold), k);
    let mut part = col().key(key).w_full().gap(S).child(head);
    if open {
        part = part.child(body);
    }
    part
}

/// A card row: an icon, what it is, and its value under it.
fn fact_row(key: &str, glyph: El, label: String, value: El, k: &Kit) -> El {
    style::card_row().key(key.to_string()).items_start().child(row().size(16.0, 18.0).center().child(glyph)).child(
        col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(2.0)
            .child(text(label).font(k.ty.small).color(k.c.text_muted))
            .child(value),
    )
}

fn text_value(line: String, k: &Kit) -> El {
    text(line).font(k.ty.ui).color(k.c.text_base).wrap().w_full()
}

/// A thin bar `used` (0 to 1) full, with its words over it; amber past 80%.
fn meter(used: f32, words: String, k: &Kit) -> El {
    col().w_full().gap(6.0).child(text(words).font(k.ty.ui).color(k.c.text_base).wrap().w_full()).child(style::meter(
        used,
        style::meter_color(used, k),
        k,
    ))
}

/// A pressable row: a face, a name.
fn link_row(key: String, face: El, name: &str, press: impl Fn(&mut App) + 'static, k: &Kit) -> El {
    style::list_row(key, name.to_string(), false, k)
        .child(row().size(style::FACE_MEMBER, 20.0).center().child(face))
        .child(text(name.to_string()).font(k.ty.ui).color(k.c.text_base).truncate().grow(1.0).shrink())
        .on_press(press)
}

/// Save the open chat as Markdown.
fn export_button(k: &Kit) -> El {
    Button::new(tr("Export chat…"))
        .variant(ButtonVariant::GhostMuted)
        .on_press_tx(App::export_chat)
        .build(k)
        .key("export-chat")
}
