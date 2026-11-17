//! The list beside the rail: the section the rail chose (chats, agents or workflows; tasks have
//! the board), with a search and what each item last did. It sits on the window's colour, beside
//! the chat's card; it folds away (⇧⌘B) and resizes from its edge. Making things is the rail's +.

use rtveli_core::model::{Agent, Channel, ChannelId, RunStatus, Timestamp, Workflow};
use rtveli_i18n::{tr, trf};
use rune::{Color, El, Icon, col, el, icon, row, spacer, text};
use rune_kit::glyphs::SEARCH;
use rune_kit::{Kit, TextInput};

use super::{avatar, icons, panes, time};
use crate::app::{App, Pane, Section, short_label};

pub fn view(app: &App, k: &Kit) -> El {
    let manage = app.core.place().can_manage();
    let query = app.search.text.trim().to_lowercase();
    let matches = |texts: &[&str]| query.is_empty() || texts.iter().any(|t| t.to_lowercase().contains(&query));
    let now = Timestamp::now();

    let (title, rows, nothing): (String, Vec<El>, String) = match app.section {
        Section::Chats | Section::Tasks => {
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
            let nothing = if manage { tr("No agents yet. Press + to make one.") } else { tr("No chats yet.") };
            (tr("Chats"), rows, nothing)
        }
        Section::Agents => {
            let rows = app
                .core
                .agents()
                .iter()
                .filter(|a| matches(&[a.name(), a.role()]))
                .map(|a| roster_row(app, a, k))
                .collect();
            let nothing = if manage { tr("No agents yet. Press + to make one.") } else { tr("No agents yet.") };
            (tr("Agents"), rows, nothing)
        }
        Section::Workflows => {
            let rows =
                app.core.workflows().iter().filter(|w| matches(&[w.name()])).map(|w| workflow_row(app, w, k)).collect();
            (tr("Workflows"), rows, tr("Workflows run steps for agents, by hand or on a schedule."))
        }
    };
    let mut list = col().key("sidebar-list").w_full().px(8.0).pb(12.0).gap(1.0);
    if rows.is_empty() {
        list = list.child(empty(if query.is_empty() { nothing } else { tr("Nothing matches.") }, k));
    }
    list = list.children(rows);

    let bar = row()
        .key("sidebar-header")
        .w_full()
        .h(40.0)
        .pl(16.0)
        .pr(8.0)
        .gap(4.0)
        .center_y()
        .child(text(title).font(k.ty.ui_medium).color(k.c.text_base).grow(1.0).shrink().truncate())
        .child(panes::left_toggle(app, k));
    col()
        .key("sidebar")
        .w_full()
        .h_full()
        .child(bar)
        .child(search(app, k))
        .child(super::scrolling("sidebar-scroll", list))
}

/// A conversation in the Chats list.
enum Chat<'a> {
    Channel(&'a Channel),
    Agent(&'a Agent),
}

/// The chats in the list's order (see [`App::chat_order`]).
fn chats(app: &App) -> Vec<Chat<'_>> {
    use crate::app::ChatRef;
    app.chat_order()
        .into_iter()
        .filter_map(|chat| match chat {
            ChatRef::Channel(id) => app.core.channel(id).map(Chat::Channel),
            ChatRef::Agent(id) => app.core.agent(id).map(Chat::Agent),
        })
        .collect()
}

/// Rtveli's mark, a bunch of grapes whose lowest one is speaking: the drawing in
/// `assets/logo/rtveli-chat-cluster.svg`, which the web client and the iOS app show too. An icon
/// has one colour, so each colour is a layer of its own. Change them together.
pub fn logo(size: f32) -> El {
    macro_rules! layer {
        ($name:literal, $color:literal, $body:literal) => {
            (Icon { name: $name, view: 1024.0, body: $body }, $color)
        };
    }
    static LAYERS: [(Icon, u32); 9] = [
        layer!(
            "logo-stem",
            0x4E7F45,
            r#"<path d="M512 252 C510 204 520 168 550 136" stroke="currentColor" stroke-width="28" stroke-linecap="round"/>"#
        ),
        layer!(
            "logo-leaf",
            0x6BAA5B,
            r#"<path d="M534 204 C566 112 676 84 778 112 C764 204 660 262 534 204 Z" fill="currentColor"/>"#
        ),
        layer!("logo-grape-1", 0x7C4DDB, r#"<circle cx="260" cy="366" r="120" fill="currentColor"/>"#),
        layer!("logo-grape-2", 0x5B2A9E, r#"<circle cx="512" cy="366" r="120" fill="currentColor"/>"#),
        layer!("logo-grape-3", 0x9B74F0, r#"<circle cx="764" cy="366" r="120" fill="currentColor"/>"#),
        layer!("logo-grape-4", 0xA78BFA, r#"<circle cx="386" cy="584" r="120" fill="currentColor"/>"#),
        layer!("logo-grape-5", 0x6D3FC4, r#"<circle cx="638" cy="584" r="120" fill="currentColor"/>"#),
        layer!(
            "logo-speaking",
            0xF5A623,
            r#"<path d="M492 896 L420 850 L408 930 Z" fill="currentColor" stroke="currentColor" stroke-width="14" stroke-linejoin="round"/><circle cx="512" cy="802" r="120" fill="currentColor"/>"#
        ),
        layer!(
            "logo-dots",
            0xFFFFFF,
            r#"<circle cx="466" cy="802" r="15" fill="currentColor"/><circle cx="512" cy="802" r="15" fill="currentColor"/><circle cx="558" cy="802" r="15" fill="currentColor"/>"#
        ),
    ];
    let channel = |rgb: u32, shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    LAYERS.iter().fold(el().size(size, size), |mark, (layer, rgb)| {
        let color = Color { r: channel(*rgb, 16), g: channel(*rgb, 8), b: channel(*rgb, 0), a: 1.0 };
        mark.child(icon(layer, size).color(color).absolute(0.0, 0.0))
    })
}

fn search(app: &App, k: &Kit) -> El {
    let mut field = TextInput::new(&app.search).placeholder(tr("Search")).leading_icon(&SEARCH);
    if !app.search.text.is_empty() {
        field = field.clear_button();
    }
    let field = field.width(None).on_edit(|s: &mut App| &mut s.search).build(k).key("search");
    row().w_full().px(12.0).pb(8.0).child(field)
}

fn empty(note: String, k: &Kit) -> El {
    text(note).font(k.ty.small).color(k.c.text_faint).px(10.0).py(8.0).wrap().w_full()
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
    let preview = draft_line(app, id).unwrap_or_else(|| preview_line(app, id));
    let when = app.core.preview(id).map(|p| time::short(p.at, now));
    item(format!("channel-{}", id.0), channel.name(), app, Some(id), k)
        .child(cluster(app, &members, k))
        .child(lines(&format!("# {}", channel.name()), None, when, preview, marker, unread(app, Some(id), k), k))
        .on_press(move |s: &mut App| s.open_channel(id))
}

/// Up to two members' tiles, overlapping, or a # when there are none.
fn cluster(app: &App, members: &[&Agent], k: &Kit) -> El {
    let ring = k.c.bg_deep;
    match members {
        [] => row()
            .size(32.0, 32.0)
            .radius(10.0)
            .fill(k.c.surface_raised)
            .center()
            .child(icon(&icons::HASH, 16.0).color(k.c.text_muted)),
        [only] => avatar::agent(app, only.id, 32.0),
        [first, second, ..] => el()
            .size(32.0, 32.0)
            .child(avatar::agent(app, first.id, 22.0).absolute(0.0, 0.0))
            .child(row().radius(8.0).border(2.0, ring).child(avatar::agent(app, second.id, 22.0)).absolute(8.0, 8.0)),
    }
}

fn workflow_row(app: &App, workflow: &Workflow, k: &Kit) -> El {
    let id = workflow.id;
    let (marker, line) = match app.core.active_run(id).map(|r| r.status) {
        Some(RunStatus::AwaitingApproval) => (Some(k.c.warning.fg), tr("Waiting for approval")),
        Some(_) => (Some(k.c.info.fg), tr("Running")),
        None => {
            let when = match &workflow.spec.schedule {
                Some(_) if !workflow.spec.enabled => tr("Paused"),
                Some(schedule) => schedule.describe(),
                None => tr("By hand"),
            };
            (None, when)
        }
    };
    let tile = row()
        .size(32.0, 32.0)
        .radius(10.0)
        .fill(k.c.surface_raised)
        .center()
        .child(rune::icon(&icons::WORKFLOW, 16.0).color(k.c.text_muted));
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
    let kind = app.core.active_provider(id).map(|p| tr(short_label(p.kind())));
    let preview =
        channel.and_then(|c| draft_line(app, c).or_else(|| Some(preview_line(app, c)))).filter(|p| !p.is_empty());
    let role = agent.role();
    let line = preview.unwrap_or_else(|| if role.is_empty() { tr("No messages yet") } else { role.to_string() });
    let when = channel.and_then(|c| app.core.preview(c)).map(|p| time::short(p.at, now));
    let marker = if status.is_busy() { Some(k.c.info.fg) } else { None };
    item(format!("agent-{}", id.0), agent.name(), app, channel, k)
        .child(avatar::agent_with_status(app, id, status, 32.0, k.c.bg_deep, k))
        .child(lines(agent.name(), kind.as_deref(), when, line, marker, unread(app, channel, k), k))
        .on_press(move |s: &mut App| s.open_agent(id))
}

/// An agent in the Agents list: how it's doing, what it runs on, and what it's on now (or what
/// it's for), anywhere in the workspace. Pressing it opens its direct messages.
fn roster_row(app: &App, agent: &Agent, k: &Kit) -> El {
    let id = agent.id;
    let status = app.core.agent_status(id);
    let channel = app.core.direct_channel(id);
    let kind = app.core.active_provider(id).map(|p| tr(short_label(p.kind())));
    let now = super::activity::doing_anywhere(app, id);
    let line = match (&now, status) {
        (Some(doing), _) => doing.clone(),
        (None, s) if s.is_busy() => tr(super::status_label(s)),
        _ if agent.role().is_empty() => tr(super::status_label(status)),
        _ => agent.role().to_string(),
    };
    let marker = if status.is_busy() { Some(k.c.info.fg) } else { None };
    item(format!("roster-{}", id.0), agent.name(), app, channel, k)
        .child(avatar::agent_with_status(app, id, status, 32.0, k.c.bg_deep, k))
        .child(lines(agent.name(), kind.as_deref(), None, line, marker, unread(app, channel, k), k))
        .on_press(move |s: &mut App| s.open_agent(id))
}

/// "Draft: the words so far" for a chat with a message still being written.
fn draft_line(app: &App, channel: ChannelId) -> Option<String> {
    let line = app.drafts.get(&channel)?.line();
    (!line.is_empty()).then(|| trf("{name}: {text}", &[("name", &tr("Draft")), ("text", &line)]))
}

/// "Ada: Fixed, and handed the review to Linus." for a channel's latest entry.
fn preview_line(app: &App, channel: ChannelId) -> String {
    let Some(preview) = app.core.preview(channel) else { return String::new() };
    let me = app.core.place().me().map(|p| p.id);
    let who = match &preview.author {
        rtveli_core::model::Author::User => Some(tr("You")),
        rtveli_core::model::Author::Person(p) if Some(p.id) == me => Some(tr("You")),
        rtveli_core::model::Author::Person(p) => Some(p.name.clone()),
        rtveli_core::model::Author::Agent(a) => Some(a.name.clone()),
        rtveli_core::model::Author::System => None,
    };
    match who {
        Some(who) => trf("{name}: {text}", &[("name", &who), ("text", &preview.text)]),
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
        .fill(k.c.bg_accent)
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
