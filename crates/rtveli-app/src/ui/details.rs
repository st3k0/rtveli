//! The details beside a chat, inside its card. For an agent: who it is and how it's doing, what
//! it's on now, an About card (what it runs on, its folder, what it may do and who may ask it,
//! its context and plan use), its branch, tasks, memory and standing permissions. For a group channel: its topic, members (with
//! what each is on), tasks and workflows. Each part folds.

use rtveli_core::CompactHow;
use rtveli_core::model::{Access, Agent, AgentId, AskedBy, Channel, ChannelKind, Task, TaskStatus};
use rtveli_i18n::{mark, tr, trf, trn};
use rune::{El, col, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Menu, MenuItem, Placement};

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
    col().key("details").w_full().h_full().child(super::scrolling(
        "details-body",
        col().w_full().px(L).pt(L).pb(L).gap(XL).children(parts),
        k,
    ))
}

fn agent_parts(app: &App, agent: &Agent, channel: &Channel, k: &Kit) -> Vec<El> {
    let id = agent.id;
    let manage = app.core.place().can_manage();
    let status = app.core.status(id, channel.id);
    let waiting = app.core.queued(id, channel.id);
    let mut state = row().gap(S).center_y().flex_wrap().child(style::status_tag(
        status_color(status, k),
        tr(status_label(status)),
        k,
    ));
    if waiting > 0 {
        state = state
            .child(text(trn(waiting as u64, "{n} waiting", "{n} waiting", &[])).font(k.ty.small).color(k.c.text_muted));
    }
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
                    .child(state),
            ),
    );
    // What it's on now, as a line under who it is: a spinner and the step, while it works. Without
    // a step to name, the status above says it.
    if let Some(doing) = activity::doing_now(app, id, channel).filter(|_| status.is_busy()) {
        hero = hero.child(
            row()
                .key("details-now")
                .w_full()
                .gap(S)
                .items_start()
                .child(row().h(20.0).center_y().child(rune_kit::Spinner::new().size(12.0).color(k.c.info.fg).build(k)))
                .child(text(doing).font(k.ty.ui).color(k.c.text_base).wrap().grow(1.0).shrink()),
        );
    }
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
        hero = hero
            .child(text(agent.role().to_string()).font(k.ty.small).color(k.c.text_muted).wrap().w_full().max_lines(3));
    }
    let mut buttons = row().w_full().gap(S).center_y();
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
    hero = hero.child(buttons.child(spacer()).child(more_button(app, k)));
    let mut parts = vec![hero];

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
    // How much it does without asking, when that's more than the default, and who may ask it.
    let access = match agent.spec.access {
        Access::AskFirst => None,
        Access::WorkspaceOnly => Some((tr("Workspace only"), k.c.text_base)),
        Access::FullAccess => Some((tr("Full access"), k.c.warning.fg)),
    };
    if let Some((words, color)) = access {
        about.push(fact_row(
            "about-access",
            icon(&icons::SHIELD_CHECK, 16.0).color(k.c.icon_muted),
            tr("Access"),
            text(words).font(k.ty.ui).color(color).wrap().w_full(),
            k,
        ));
    }
    if agent.spec.asked_by == AskedBy::Owners {
        about.push(
            style::card_row()
                .key("about-asked-by")
                .center_y()
                .child(row().size(16.0, 18.0).center().child(icon(&icons::USERS, 16.0).color(k.c.icon_muted)))
                .child(text_value(tr("Only owners may ask it"), k).grow(1.0).shrink()),
        );
    }
    about.extend(context_fact(app, agent, channel, k));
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
    parts.extend(threads_part(app, channel, k));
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
        .child(text(topic).font(k.ty.small).color(k.c.text_muted).wrap().w_full().max_lines(3));
    let mut buttons = row().w_full().gap(S).center_y();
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
    hero = hero.child(buttons.child(spacer()).child(more_button(app, k)));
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
    parts.extend(threads_part(app, channel, k));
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
        .on_secondary_press(move |s: &mut App, at, _| s.open_context(crate::app::MenuTarget::Agent(agent), at))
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
            .help(format!("{} · {who}", super::plan::status_word(task.status)))
            .on_secondary_press(move |s: &mut App, at, _| s.open_context(crate::app::MenuTarget::Task(id), at)),
        );
    }
    list
}

/// The chat's threads: each with where it stands and a dot while it has news, then the
/// archived ones folded under "Archived 2", each with Restore. Nothing without threads.
fn threads_part(app: &App, channel: &Channel, k: &Kit) -> Option<El> {
    let threads = app.core.threads(channel.id);
    if threads.is_empty() {
        return None;
    }
    let (archived, open): (Vec<_>, Vec<_>) = threads.iter().partition(|t| t.thread.archived);
    let mut list = col().w_full().gap(2.0);
    for info in &open {
        let id = info.thread.id;
        let color = super::thread::state_color(info.state, k);
        let mut row = link_row(
            format!("details-thread-{}", id.0),
            icon(&icons::MESSAGES_SQUARE, 15.0).color(k.c.icon_muted),
            &info.thread.title,
            move |s: &mut App| s.show_thread(id),
            k,
        )
        .help(super::thread::state_words(app, info));
        if info.unread > 0 {
            row = row.child(super::dot(k.c.text_accent, 6.0));
        }
        list = list.child(row.child(text(super::thread::state_word(info.state)).font(k.ty.small).color(color)));
    }
    if !archived.is_empty() {
        let shown = app.thread.archived_open;
        let toggle = style::list_row("details-threads-archived".into(), tr("Archived"), false, k)
            .expanded(shown)
            .child(style::chevron(shown, k))
            .child(
                text(trn(archived.len() as u64, "Archived {n}", "Archived {n}", &[]))
                    .font(k.ty.small_medium)
                    .color(k.c.text_muted),
            )
            .on_press(App::toggle_archived_threads);
        list = list.child(toggle);
        if shown {
            for info in &archived {
                let id = info.thread.id;
                list = list.child(
                    link_row(
                        format!("details-thread-{}", id.0),
                        icon(&icons::MESSAGES_SQUARE, 15.0).color(k.c.icon_faint),
                        &info.thread.title,
                        move |s: &mut App| s.show_thread(id),
                        k,
                    )
                    .child(
                        Button::new(tr("Restore"))
                            .variant(ButtonVariant::GhostMuted)
                            .on_press(move |s: &mut App| s.archive_thread(id, false))
                            .build(k)
                            .key(format!("details-thread-restore-{}", id.0)),
                    ),
                );
            }
        }
    }
    Some(section(app, mark("Threads"), Some(open.len()), list, k))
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

/// The About card's Context: how full it is, its last compaction, when it compacts by itself, and
/// (for owners) Compact now. Nothing until it has a session, a context or a reason not to compact
/// it to speak of.
fn context_fact(app: &App, agent: &Agent, channel: &Channel, k: &Kit) -> Option<El> {
    let id = agent.id;
    let session = app.chat_session(id, channel.id);
    // Why it won't compact by itself: its provider gives no window to measure against.
    let off = app.core.compact_off(id);
    // A session there is something to compact in, even when its provider reports no usage.
    let live = !matches!(session.status, rtveli_core::Status::Idle | rtveli_core::Status::Stopped);
    if !live && session.usage.is_none() && session.compacted.is_none() && off.is_none() {
        return None;
    }
    // Compact now sits on the Context line, so how full it is and the lines under the bar keep
    // their width.
    let button = app.core.place().can_manage().then(|| {
        let blocked = app.compact_blocked(id, &session);
        let channel = channel.id;
        Button::new(tr("Compact now"))
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Small)
            .help(blocked.clone().unwrap_or_else(|| tr("Shorten its context now, before its next turn")))
            .disabled(blocked.is_some())
            .on_press(move |s: &mut App| s.compact_now(id, channel, None))
            .build(k)
            .key("about-compact")
    });
    let mut value = col().w_full().gap(6.0);
    if let Some(usage) = session.usage {
        let used = if usage.size == 0 { 0.0 } else { usage.used as f32 / usage.size as f32 };
        value = value.child(meter(used, chat::usage_label(usage), k));
    }
    if let Some(done) = &session.compacted {
        value = value.child(
            text(compacted_line(app, id, done))
                .key("about-compacted")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .w_full(),
        );
    }
    // Without a window to measure against, the threshold doesn't hold: the line says why instead.
    let rule = match (&off, agent.spec.compact_at) {
        (Some(off), _) => off.clone(),
        (None, Some(at)) => trf("Compacts by itself at {n}% full", &[("n", &at.to_string())]),
        (None, None) => tr("Never compacts by itself"),
    };
    let key = if off.is_some() { "about-compact-off" } else { "about-compact-at" };
    value = value.child(text(rule).key(key).font(k.ty.small).color(k.c.text_faint).wrap().w_full());
    let label = row()
        .w_full()
        .gap(S)
        .center_y()
        .child(text(tr("Context")).font(k.ty.small).color(k.c.text_muted).grow(1.0).shrink())
        .children(button);
    Some(
        style::card_row()
            .key("usage")
            .items_start()
            .child(row().size(16.0, 18.0).center().child(icon(&icons::BRAIN, 16.0).color(k.c.icon_muted)))
            .child(col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(label).child(value)),
    )
}

/// The last compaction, in a line: "Compacted 3 min ago: 182k → 24k".
fn compacted_line(app: &App, agent: AgentId, done: &rtveli_core::Compaction) -> String {
    let when = super::time::ago(done.at, rtveli_core::model::Timestamp::now());
    let change = match (done.before, done.after) {
        (Some(before), Some(after)) => Some((tokens(before), tokens(after))),
        _ => None,
    };
    let provider = app.core.active_provider(agent).map(|p| tr(crate::app::short_label(p.kind()))).unwrap_or_default();
    match (done.how, change) {
        (CompactHow::Notes, Some((before, after))) => trf(
            "Started afresh with notes {when}: {before} \u{2192} {after}",
            &[("when", &when), ("before", &before), ("after", &after)],
        ),
        (CompactHow::Notes, None) => trf("Started afresh with notes {when}", &[("when", &when)]),
        (CompactHow::Provider, Some((before, after))) => trf(
            "Compacted by {provider} by itself {when}: {before} \u{2192} {after}",
            &[("provider", &provider), ("when", &when), ("before", &before), ("after", &after)],
        ),
        (CompactHow::Provider, None) => {
            trf("Compacted by {provider} by itself {when}", &[("provider", &provider), ("when", &when)])
        }
        (_, Some((before, after))) => trf(
            "Compacted {when}: {before} \u{2192} {after}",
            &[("when", &when), ("before", &before), ("after", &after)],
        ),
        (_, None) => trf("Compacted {when}", &[("when", &when)]),
    }
}

/// A count of tokens as people read it: 950, 24k, 1.2M (as the chat's compaction lines say it).
fn tokens(n: u64) -> String {
    if n >= 1_000_000 {
        let tenths = (n + 50_000) / 100_000;
        if tenths.is_multiple_of(10) {
            format!("{}M", tenths / 10)
        } else {
            format!("{}.{}M", tenths / 10, tenths % 10)
        }
    } else if n >= 1_000 {
        format!("{}k", (n + 500) / 1_000)
    } else {
        n.to_string()
    }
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

/// The rest of what can be done with the chat, in a menu: pinning it to the top of the list,
/// and saving it as Markdown.
fn more_button(app: &App, k: &Kit) -> El {
    let button = IconButton::new(&icons::ELLIPSIS)
        .variant(IconButtonVariant::GhostMuted)
        .label(tr("More"))
        .help(tr("More"))
        .on_press(App::toggle_details_menu)
        .build(k)
        .key("details-more");
    style::menu_trigger("details", app.details_menu, button, k)
}

/// The details' more menu, while open.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    if !app.details_menu {
        return Vec::new();
    }
    let mut menu = Menu::new("details").label(tr("More")).open(true).min_width(style::MENU);
    if let Some(channel) = app.selected_channel().map(|c| c.id) {
        let pinned = app.is_pinned(channel);
        let (words, icon) = if pinned { (tr("Unpin"), &icons::PIN_OFF) } else { (tr("Pin"), &icons::PIN) };
        menu = menu.item(
            MenuItem::new(words)
                .key("details-pin")
                .icon(icon)
                .on_select(move |s: &mut App| s.pin_chat(channel, !pinned)),
        );
    }
    let menu = menu
        .item(MenuItem::new(tr("Export chat…")).key("export-chat").icon(&icons::FILE).on_select_tx(
            |s: &mut App, tx| {
                s.details_menu = false;
                s.export_chat(tx);
            },
        ))
        .on_close(App::close_details_menu);
    style::menu_layer(menu, Placement::BottomEnd, k)
}
