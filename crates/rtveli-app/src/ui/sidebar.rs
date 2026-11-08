//! The list beside the rail: the section the rail chose (chats, agents or workflows), with a
//! search and what each item last did.

use rtveli_core::model::{Agent, Channel, ChannelId, ChannelKind, RunStatus, Timestamp, Workflow};
use rune::{Color, El, ScrollSpec, col, el, icon, oklch, row, spacer, text};
use rune_kit::glyphs::{SEARCH, SPARKLE};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use super::{avatar, header_bar, icons, logos, time};
use crate::app::{App, Pane, Section, short_label};

const WIDTH: f32 = 272.0;

pub fn view(app: &App, k: &Kit) -> El {
    let manage = app.core.place().can_manage();
    let query = app.search.text.trim().to_lowercase();
    let matches = |texts: &[&str]| query.is_empty() || texts.iter().any(|t| t.to_lowercase().contains(&query));
    let now = Timestamp::now();

    let (title, actions, rows, nothing): (&str, Vec<El>, Vec<El>, &str) = match app.section {
        Section::Chats => {
            let mut actions = Vec::new();
            if manage {
                actions.push(add("new-channel", "New channel", &icons::HASH, App::new_channel, k));
                actions.push(add("new-agent", "New agent", &icons::PLUS, App::new_agent, k));
            }
            let rows = chats(app)
                .into_iter()
                .filter(|chat| match chat {
                    Chat::Channel(c) => matches(&[c.name(), &c.spec.topic]),
                    Chat::Agent(a) => matches(&[a.name()]),
                })
                .map(|chat| match chat {
                    Chat::Channel(c) => channel_row(app, c, now, k),
                    Chat::Agent(a) => agent_row(app, a, now, k),
                })
                .collect();
            ("Chats", actions, rows, "No agents yet. Press + to make one.")
        }
        Section::Agents => {
            let actions =
                if manage { vec![add("new-agent", "New agent", &icons::PLUS, App::new_agent, k)] } else { Vec::new() };
            let rows = app
                .core
                .agents()
                .iter()
                .filter(|a| matches(&[a.name(), a.role()]))
                .map(|a| roster_row(app, a, manage, k))
                .collect();
            ("Agents", actions, rows, "No agents yet.")
        }
        Section::Workflows => {
            let actions = if manage {
                vec![add("new-workflow", "New workflow", &icons::PLUS, App::new_workflow, k)]
            } else {
                Vec::new()
            };
            let rows =
                app.core.workflows().iter().filter(|w| matches(&[w.name()])).map(|w| workflow_row(app, w, k)).collect();
            ("Workflows", actions, rows, "Workflows run steps for agents, by hand or on a schedule.")
        }
        Section::Tasks => {
            let actions = vec![add("new-task", "New task", &icons::PLUS, App::new_task, k)];
            let rows = app
                .core
                .tasks()
                .iter()
                .filter(|t| t.status != rtveli_core::model::TaskStatus::Done)
                .filter(|t| matches(&[&t.spec.title]))
                .map(|t| task_row(app, t, k))
                .collect();
            ("Tasks", actions, rows, "Nothing on the board. Press + to put a task up.")
        }
    };
    let mut list = col().key("sidebar-list").w_full().px(8.0).pb(12.0).gap(1.0);
    if rows.is_empty() {
        list = list.child(empty(if query.is_empty() { nothing } else { "Nothing matches." }, k));
    }
    list = list.children(rows);

    let mut bar =
        header_bar("sidebar-header").child(text(title).font(k.ty.ui_medium).color(k.c.text_base)).child(spacer());
    if app.core.any_busy() {
        bar = bar.child(
            Button::new("Stop all").variant(ButtonVariant::GhostMuted).on_press(App::stop_all).build(k).key("stop-all"),
        );
    }
    col()
        .key("sidebar")
        .w(WIDTH)
        .h_full()
        .fill(k.c.surface_base)
        .child(bar.children(actions))
        .child(search(app, k))
        .child(list.scroll(ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0))
}

/// A conversation in the Chats list.
enum Chat<'a> {
    Channel(&'a Channel),
    Agent(&'a Agent),
}

/// Group channels and agents' direct messages, the most recently active first; those with nothing
/// yet last, channels before agents.
fn chats(app: &App) -> Vec<Chat<'_>> {
    let mut chats: Vec<(Option<Timestamp>, u8, Chat<'_>)> = Vec::new();
    for channel in app.core.channels().iter().filter(|c| c.kind == ChannelKind::Group) {
        chats.push((app.core.preview(channel.id).map(|p| p.at), 0, Chat::Channel(channel)));
    }
    for agent in app.core.agents() {
        let last = app.core.direct_channel(agent.id).and_then(|c| app.core.preview(c)).map(|p| p.at);
        chats.push((last, 1, Chat::Agent(agent)));
    }
    // Newest first; `None` (nothing yet) sorts last, then by kind; the sort is stable for the rest.
    chats.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    chats.into_iter().map(|(_, _, chat)| chat).collect()
}

/// A small icon button in the list's header.
fn add(key: &str, label: &str, glyph: &'static rune::Icon, press: fn(&mut App), k: &Kit) -> El {
    let tile = row()
        .key(key.to_string())
        .role("button")
        .label(label.to_string())
        .help(label.to_string())
        .focusable(true)
        .size(28.0, 28.0)
        .radius(8.0)
        .center()
        .child(icon(glyph, 16.0).color(k.c.text_muted))
        .on_press(press);
    k.interactive(tile)
}

/// Rtveli's mark: a grape-coloured tile.
pub fn logo(size: f32, k: &Kit) -> El {
    let mut style = k.ty.ui_medium;
    style.size = (size * 0.55).round();
    style.weight = 700.0;
    row()
        .size(size, size)
        .radius(size * 0.3)
        .linear_gradient(135.0, [(0.0, oklch(0.6, 0.16, 320.0)), (1.0, oklch(0.5, 0.17, 290.0))])
        .center()
        .child(text("R").font(style).color(Color::WHITE))
}

fn search(app: &App, k: &Kit) -> El {
    let mut field = TextInput::new(&app.search).placeholder("Search").leading_icon(&SEARCH);
    if !app.search.text.is_empty() {
        field = field.clear_button();
    }
    let field = field.width(None).on_edit(|s: &mut App| &mut s.search).build(k).key("search");
    row().w_full().px(12.0).pb(8.0).child(field)
}

fn empty(note: &str, k: &Kit) -> El {
    text(note.to_string()).font(k.ty.small).color(k.c.text_faint).px(10.0).py(8.0).wrap().w_full()
}

/// An agent in the Agents list: what it runs on and how hard it thinks. Pressing it opens its
/// settings for those who manage, else its direct messages.
fn roster_row(app: &App, agent: &Agent, manage: bool, k: &Kit) -> El {
    let id = agent.id;
    let status = app.core.agent_status(id);
    let provider = app.core.active_provider(id);
    let kind = provider.map(|p| p.kind());
    let model = provider.and_then(|p| p.model()).map(str::to_string);
    let model = match (model, kind) {
        (Some(model), Some(kind)) => {
            app.core.models(kind).iter().find(|m| m.id == model).map_or(model, |m| m.name.clone())
        }
        (None, _) => "Default model".to_string(),
        (Some(model), None) => model,
    };
    let effort =
        agent.spec.effort.filter(|_| kind.is_some_and(|k| k.has_effort())).map(|e| format!(" · {}", e.label()));
    let line = row().gap(5.0).center_y().children(kind.map(|kind| logos::logo(kind, 12.0, k))).child(
        text(format!("{model}{}", effort.unwrap_or_default()))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .truncate()
            .shrink(),
    );
    let selected = app.pane == Pane::AgentEditor && app.agent_editor.agent == Some(id);
    let names = col()
        .gap(2.0)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(text(agent.name().to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink())
                .children(kind.map(|kind| {
                    text(short_label(kind))
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_muted)
                        .px(5.0)
                        .py(1.0)
                        .radius(k.radius.sm)
                        .fill(k.c.surface_raised)
                })),
        )
        .child(line);
    let row = base_row(format!("roster-{}", id.0), agent.name(), k)
        .child(avatar::agent_with_status(app, id, status, 36.0, k.c.surface_base, k))
        .child(names)
        .on_press(move |s: &mut App| if manage { s.edit_agent(id) } else { s.open_agent(id) });
    if selected { row.fill(k.c.surface_raised) } else { k.interactive(row) }
}

/// A channel's two lines: its name and when it last moved, then what was said last.
fn channel_row(app: &App, channel: &Channel, now: Timestamp, k: &Kit) -> El {
    let id = channel.id;
    let members: Vec<&Agent> = channel.spec.members.iter().filter_map(|&a| app.core.agent(a)).collect();
    let marker = if !app.core.permissions(id).is_empty() || waits_for_approval(app, id) {
        Some(k.c.warning.fg)
    } else if !app.core.busy(id).is_empty() {
        Some(k.c.info.fg)
    } else {
        None
    };
    let preview = preview_line(app, id);
    let when = app.core.preview(id).map(|p| time::short(p.at, now));
    item(format!("channel-{}", id.0), channel.name(), app, Some(id), k)
        .child(cluster(app, &members, k))
        .child(lines(&format!("# {}", channel.name()), None, when, preview, marker, unread(app, Some(id), k), k))
        .on_press(move |s: &mut App| s.open_channel(id))
}

/// Up to two members' tiles, overlapping, or a # when there are none.
fn cluster(app: &App, members: &[&Agent], k: &Kit) -> El {
    let ring = k.c.surface_base;
    match members {
        [] => row()
            .size(32.0, 32.0)
            .radius(10.0)
            .fill(k.c.surface_raised)
            .center()
            .child(text("#").font(k.ty.ui_medium).color(k.c.text_muted)),
        [only] => avatar::agent(app, only.id, 32.0),
        [first, second, ..] => el()
            .size(32.0, 32.0)
            .child(avatar::agent(app, first.id, 22.0).absolute(0.0, 0.0))
            .child(row().radius(8.0).border(2.0, ring).child(avatar::agent(app, second.id, 22.0)).absolute(8.0, 8.0)),
    }
}

/// A task still to finish: its title, then where it is and who does it.
fn task_row(app: &App, task: &rtveli_core::model::Task, k: &Kit) -> El {
    use rtveli_core::model::TaskStatus;
    let id = task.id;
    let who = task.spec.assignee.and_then(|a| app.core.agent(a)).map_or("Nobody yet", |a| a.name());
    let marker = match task.status {
        TaskStatus::Review => Some(k.c.warning.fg),
        TaskStatus::Doing => Some(k.c.info.fg),
        _ => None,
    };
    let face = match task.spec.assignee {
        Some(agent) => avatar::agent(app, agent, 32.0),
        None => row()
            .size(32.0, 32.0)
            .radius(10.0)
            .fill(k.c.surface_raised)
            .center()
            .child(icon(&icons::TASKS, 16.0).color(k.c.text_muted)),
    };
    let line = format!("{} \u{b7} {who}", task.status.label());
    let row = base_row(format!("task-row-{}", id.0), &task.spec.title, k)
        .child(face)
        .child(lines(&task.spec.title, None, None, line, marker, None, k))
        .on_press(move |s: &mut App| s.edit_task(id));
    k.interactive(row)
}

fn workflow_row(app: &App, workflow: &Workflow, k: &Kit) -> El {
    let id = workflow.id;
    let (marker, line) = match app.core.active_run(id).map(|r| r.status) {
        Some(RunStatus::AwaitingApproval) => (Some(k.c.warning.fg), "Waiting for approval".to_string()),
        Some(_) => (Some(k.c.info.fg), "Running".to_string()),
        None => {
            let when = match &workflow.spec.schedule {
                Some(_) if !workflow.spec.enabled => "Paused".to_string(),
                Some(schedule) => schedule.describe(),
                None => "By hand".to_string(),
            };
            (None, when)
        }
    };
    let tile = row()
        .size(32.0, 32.0)
        .radius(10.0)
        .fill(k.c.surface_raised)
        .center()
        .child(rune::icon(&SPARKLE, 16.0).color(k.c.text_muted));
    let selected = app.pane == Pane::WorkflowEditor && app.workflow_editor.workflow == Some(id);
    let row = base_row(format!("workflow-{}", id.0), workflow.name(), k)
        .child(tile)
        .child(lines(workflow.name(), None, None, line, marker, None, k))
        .on_press(move |s: &mut App| s.edit_workflow(id));
    if selected { row.fill(k.c.surface_raised) } else { k.interactive(row) }
}

fn agent_row(app: &App, agent: &Agent, now: Timestamp, k: &Kit) -> El {
    let id = agent.id;
    let status = app.core.agent_status(id);
    let channel = app.core.direct_channel(id);
    let kind = app.core.active_provider(id).map(|p| short_label(p.kind()));
    let preview = channel.map(|c| preview_line(app, c)).filter(|p| !p.is_empty());
    let role = agent.role();
    let line = preview.unwrap_or_else(|| if role.is_empty() { "No messages yet".into() } else { role.to_string() });
    let when = channel.and_then(|c| app.core.preview(c)).map(|p| time::short(p.at, now));
    let marker = if status.is_busy() { Some(k.c.info.fg) } else { None };
    item(format!("agent-{}", id.0), agent.name(), app, channel, k)
        .child(avatar::agent_with_status(app, id, status, 32.0, k.c.surface_base, k))
        .child(lines(agent.name(), kind, when, line, marker, unread(app, channel, k), k))
        .on_press(move |s: &mut App| s.open_agent(id))
}

/// "Ada: Fixed, and handed the review to Linus." for a channel's latest entry.
fn preview_line(app: &App, channel: ChannelId) -> String {
    let Some(preview) = app.core.preview(channel) else { return String::new() };
    let me = app.core.place().me().map(|p| p.id);
    let who = match &preview.author {
        rtveli_core::model::Author::User => Some("You".to_string()),
        rtveli_core::model::Author::Person(p) if Some(p.id) == me => Some("You".to_string()),
        rtveli_core::model::Author::Person(p) => Some(p.name.clone()),
        rtveli_core::model::Author::Agent(a) => Some(a.name.clone()),
        rtveli_core::model::Author::System => None,
    };
    match who {
        Some(who) => format!("{who}: {}", preview.text),
        None => preview.text,
    }
}

fn waits_for_approval(app: &App, channel: ChannelId) -> bool {
    app.core.workflows().iter().any(|w| {
        w.spec.channel == channel && app.core.active_run(w.id).is_some_and(|r| r.status == RunStatus::AwaitingApproval)
    })
}

/// How many news messages the channel has that you haven't read, as a pill; `None` when none.
fn unread(app: &App, channel: Option<ChannelId>, k: &Kit) -> Option<El> {
    let channel = channel?;
    let count = app.core.unread(channel);
    (count > 0).then(|| count_pill(&format!("unread-{}", channel.0), count, k))
}

/// A count in a small filled pill: "3", or "99+".
pub fn count_pill(key: &str, count: usize, k: &Kit) -> El {
    let label = if count > 99 { "99+".to_string() } else { count.to_string() };
    text(label)
        .key(key.to_string())
        .font(k.ty.text_xsmall)
        .color(k.c.white)
        .px(6.0)
        .min_w(18.0)
        .h(18.0)
        .radius(9.0)
        .fill(k.c.info.fg)
        .center()
}

/// A row's text: the name (with a tag) and a time, then a muted line with a dot when something
/// is going on and how much you haven't read (the line reads stronger then).
fn lines(
    name: &str,
    tag: Option<&str>,
    when: Option<String>,
    line: String,
    marker: Option<Color>,
    unread: Option<El>,
    k: &Kit,
) -> El {
    let mut top = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(text(name.to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink());
    if let Some(tag) = tag {
        top = top.child(
            text(tag.to_string())
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .px(5.0)
                .py(1.0)
                .radius(k.radius.sm)
                .fill(k.c.surface_raised)
                .truncate(),
        );
    }
    top = top.child(spacer());
    if let Some(when) = when {
        top = top.child(text(when).font(k.ty.text_xsmall).color(k.c.text_faint));
    }
    let mut bottom = row().w_full().gap(6.0).center_y().child(
        text(line)
            .font(k.ty.small)
            .color(if unread.is_some() { k.c.text_base } else { k.c.text_muted })
            .truncate()
            .shrink()
            .grow(1.0),
    );
    if let Some(color) = marker {
        bottom = bottom.child(super::dot(color, 7.0));
    }
    if let Some(pill) = unread {
        bottom = bottom.child(pill);
    }
    col().gap(2.0).grow(1.0).shrink().min_w(0.0).child(top).child(bottom)
}

fn base_row(key: String, label: &str, k: &Kit) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .w_full()
        .min_h(48.0)
        .px(8.0)
        .py(6.0)
        .gap(10.0)
        .center_y()
        .radius(k.radius.lg)
}

/// A selectable sidebar row; `channel` is what it opens.
fn item(key: String, label: &str, app: &App, channel: Option<ChannelId>, k: &Kit) -> El {
    let selected = channel.is_some() && app.selected == channel && app.pane == Pane::Chat;
    let row = base_row(key, label, k);
    if selected { row.fill(k.c.surface_raised) } else { k.interactive(row) }
}
