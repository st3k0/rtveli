//! The list beside the rail: the section the rail chose (chats, agents or workflows; tasks have
//! the board), with a search and what each item last did. It sits on the window's colour, beside
//! the chat's card; it folds away (⇧⌘B) and resizes from its edge. Making things is the rail's +.

use rtveli_core::model::{Agent, Channel, ChannelId, Timestamp, Workflow};
use rtveli_i18n::{tr, trf};
use rune::{Color, El, Icon, col, el, icon, row, spacer, text};
use rune_kit::glyphs::SEARCH;
use rune_kit::{Kit, TextInput};

use super::style::{self, FACE_LIST, M, S};
use super::{avatar, icons, time};
use crate::app::{App, Pane, Section, short_label};

pub fn view(app: &App, k: &Kit) -> El {
    let manage = app.core.place().can_manage();
    let query = app.search.text.trim().to_lowercase();
    let matches = |texts: &[&str]| query.is_empty() || texts.iter().any(|t| t.to_lowercase().contains(&query));
    let now = Timestamp::now();

    let (title, rows, nothing): (String, Vec<El>, String) = match app.section {
        Section::Chats | Section::Tasks => {
            let shown: Vec<(Chat<'_>, bool)> = chats(app)
                .into_iter()
                .filter(|(chat, _)| match chat {
                    Chat::Channel(c) => matches(&[c.name(), &c.spec.topic]),
                    Chat::Agent(a) => matches(&[a.name()]),
                })
                .collect();
            // Pins come first; a line ends them when other chats follow.
            let pins = shown.iter().filter(|(_, pinned)| *pinned).count();
            let mut rows: Vec<El> = shown
                .into_iter()
                .map(|(chat, pinned)| match chat {
                    Chat::Channel(c) => channel_row(app, c, pinned, now, k),
                    Chat::Agent(a) => agent_row(app, a, pinned, now, k),
                })
                .collect();
            if pins > 0 && pins < rows.len() {
                rows.insert(pins, pinned_end(k));
            }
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
            (
                tr("Workflows"),
                rows,
                tr(
                    "Workflows run steps for agents: by hand, on a schedule, or when something happens on GitHub or calls their webhook.",
                ),
            )
        }
    };
    // One Tab stop: the arrows, Home and End and typing a name move along it, and Return or Space
    // opens the row. Focus moving doesn't open it, so arrowing past a chat leaves it unread.
    let mut list =
        col().key("sidebar-list").role("list").label(title.clone()).focus_group().w_full().px(S).pb(M).gap(2.0);
    if rows.is_empty() {
        list = list.child(empty(if query.is_empty() { nothing } else { tr("Nothing matches.") }, k));
        // With no agents at all, the way to make the first one, where the list would be.
        if query.is_empty() && manage && app.core.agents().is_empty() && app.section != Section::Workflows {
            list = list.child(
                row().px(S).child(
                    rune_kit::Button::new(tr("New agent"))
                        .icon(&icons::PLUS)
                        .on_press(App::new_agent)
                        .build(k)
                        .key("sidebar-new-agent"),
                ),
            );
        }
    }
    list = list.children(rows);

    // As tall as the chat's header beside it, so the two read as one line across the window.
    let bar = style::header_bar("sidebar-header").pr(S).child(style::header_title(title, k).grow(1.0));
    col().key("sidebar").w_full().h_full().child(bar).child(search(app, k)).child(super::scrolling(
        "sidebar-scroll",
        list,
        k,
    ))
}

/// A conversation in the Chats list.
enum Chat<'a> {
    Channel(&'a Channel),
    Agent(&'a Agent),
}

/// The chats in the list's order (see [`App::chat_order`]), and whether each is pinned.
fn chats(app: &App) -> Vec<(Chat<'_>, bool)> {
    use crate::app::ChatRef;
    app.chat_order()
        .into_iter()
        .filter_map(|chat| {
            let pinned = app.chat_channel(chat).is_some_and(|c| app.is_pinned(c));
            let chat = match chat {
                ChatRef::Channel(id) => app.core.channel(id).map(Chat::Channel),
                ChatRef::Agent(id) => app.core.agent(id).map(Chat::Agent),
            };
            chat.map(|chat| (chat, pinned))
        })
        .collect()
}

/// The line between the pinned chats and the rest: decoration, which focus passes over.
fn pinned_end(k: &Kit) -> El {
    row().key("sidebar-pinned-end").role("separator").w_full().px(S).py(2.0).child(style::separator(k))
}

/// Rtveli's mark, a qvevri (the clay jar Georgian wine is made in) as a bot with mint eyes: the
/// drawing in `assets/logo/rtveli-logo-small.svg` (and `-small-on-dark.svg` on a dark theme), the
/// version made for the sizes the apps show it at. The web client and the iOS app show it too. An
/// icon has one colour, so each colour is a layer of its own, with its light and dark colours.
/// Change them together.
pub fn logo(size: f32, k: &Kit) -> El {
    macro_rules! layer {
        ($name:literal, $light:literal, $dark:literal, $body:literal) => {
            (Icon { name: $name, view: 940.0, body: $body }, $light, $dark)
        };
    }
    // In the small drawing's crop (it starts at 42, 26 of the full one's 1024 box).
    static LAYERS: [(Icon, u32, u32); 5] = [
        layer!(
            "logo-antenna",
            0x4E7F45,
            0x6FBF5E,
            r#"<path d="M470 150 L470 102" stroke="currentColor" stroke-width="40" stroke-linecap="round"/>"#
        ),
        layer!(
            "logo-jar",
            0x5B2A9E,
            0x8A4DDB,
            r#"<path d="M388 204 C258 236 220 304 220 384 C220 534 338 734 428 854 C448 879 492 879 512 854 C602 734 720 534 720 384 C720 304 682 236 552 204 Z" fill="currentColor"/>"#
        ),
        layer!(
            "logo-rim",
            0x7C4DDB,
            0xA97BF5,
            r#"<rect x="350" y="142" width="240" height="68" rx="34" fill="currentColor"/>"#
        ),
        layer!(
            "logo-visor",
            0x1C1B1F,
            0x1C1B1F,
            r#"<rect x="280" y="346" width="380" height="164" rx="82" fill="currentColor"/>"#
        ),
        layer!(
            "logo-lights",
            0x5EEAD4,
            0x5EEAD4,
            r#"<circle cx="470" cy="66" r="54" fill="currentColor"/><rect x="344" y="378" width="80" height="100" rx="40" fill="currentColor"/><rect x="516" y="378" width="80" height="100" rx="40" fill="currentColor"/>"#
        ),
    ];
    // The colours are sRGB, as written in the SVG; a `Color` holds linear light, so each channel
    // is decoded. Without it every colour came out washed toward white.
    let channel = |rgb: u32, shift: u32| rune::color::srgb_decode(((rgb >> shift) & 0xFF) as f32 / 255.0);
    LAYERS.iter().fold(el().size(size, size), |mark, (layer, light, dark)| {
        let rgb = if k.dark { *dark } else { *light };
        let color = Color { r: channel(rgb, 16), g: channel(rgb, 8), b: channel(rgb, 0), a: 1.0 };
        mark.child(icon(layer, size).color(color).absolute(0.0, 0.0))
    })
}

fn search(app: &App, k: &Kit) -> El {
    let mut field = TextInput::new(&app.search).placeholder(tr("Search")).leading_icon(&SEARCH);
    if !app.search.text.is_empty() {
        field = field.clear_button();
    }
    let field = field.width(None).on_edit(|s: &mut App| &mut s.search).build(k).key("search");
    row().w_full().px(M).pb(S).child(field)
}

fn empty(note: String, k: &Kit) -> El {
    style::note(note, k).px(S).py(S)
}

/// A channel's two lines: its name and when it last moved, then what was said last (or what's
/// being written there).
fn channel_row(app: &App, channel: &Channel, pinned: bool, now: Timestamp, k: &Kit) -> El {
    let id = channel.id;
    let members: Vec<&Agent> = channel.spec.members.iter().filter_map(|&a| app.core.agent(a)).collect();
    let marker = if super::rail::asks(app, channel) || waits_for_approval(app, id) {
        Some(k.c.warning.fg)
    } else if !app.core.busy(id).is_empty() {
        Some(k.c.info.fg)
    } else {
        None
    };
    let draft = draft_line(app, id);
    let line = draft.clone().unwrap_or_else(|| preview_line(app, id));
    let row = Lines {
        name: &format!("# {}", channel.name()),
        tag: None,
        when: app.core.preview(id).map(|p| time::short(p.at, now)),
        pinned: pinned.then_some(id),
        draft: draft.map(|_| id),
        line,
        marker,
        unread: unread(app, Some(id), k),
    };
    item(format!("channel-{}", id.0), &pinned_label(channel.name(), pinned), app, Some(id), k)
        .child(cluster(app, &members, k))
        .child(row.build(k))
        .on_press(move |s: &mut App| s.open_channel(id))
        .on_secondary_press(move |s: &mut App, at, _| s.open_context(crate::app::MenuTarget::Chat(id), at))
}

/// Up to two members' tiles, overlapping, or a # when there are none.
fn cluster(app: &App, members: &[&Agent], k: &Kit) -> El {
    let ring = k.c.bg_deep;
    match members {
        [] => style::icon_tile(&icons::HASH, FACE_LIST, k),
        [only] => avatar::agent(app, only.id, FACE_LIST),
        [first, second, ..] => el()
            .size(FACE_LIST, FACE_LIST)
            .child(avatar::agent(app, first.id, 22.0).absolute(0.0, 0.0))
            .child(row().radius(8.0).border(2.0, ring).child(avatar::agent(app, second.id, 22.0)).absolute(8.0, 8.0)),
    }
}

fn workflow_row(app: &App, workflow: &Workflow, k: &Kit) -> El {
    let id = workflow.id;
    let (marker, line) = match app.core.active_run(id).map(|r| (r.awaits_approval(), r.resume_at)) {
        Some((true, _)) => (Some(k.c.warning.fg), tr("Waiting for approval")),
        Some((_, Some(at))) => {
            (Some(k.c.info.fg), trf("Waiting until {time}", &[("time", &time::until(at, Timestamp::now()))]))
        }
        Some(_) => (Some(k.c.info.fg), tr("Running")),
        None if workflow.spec.trigger.is_some() && !workflow.spec.enabled => (None, tr("Paused")),
        None => match super::workflow_start::start_problem(app, workflow) {
            Some(problem) => (Some(k.c.warning.fg), problem),
            None => (None, super::workflow_start::start_words(workflow.spec.trigger.as_ref())),
        },
    };
    let selected = app.pane == Pane::WorkflowEditor && app.workflow_editor.workflow == Some(id);
    base_row(format!("workflow-{}", id.0), workflow.name(), selected, k)
        .child(style::icon_tile(&icons::WORKFLOW, FACE_LIST, k))
        .child(Lines::plain(workflow.name(), line, marker).build(k))
        .on_press(move |s: &mut App| s.edit_workflow(id))
        .on_secondary_press(move |s: &mut App, at, _| s.open_context(crate::app::MenuTarget::Workflow(id), at))
}

fn agent_row(app: &App, agent: &Agent, pinned: bool, now: Timestamp, k: &Kit) -> El {
    let id = agent.id;
    let status = app.core.agent_status(id);
    let channel = app.core.direct_channel(id);
    let draft = channel.and_then(|c| draft_line(app, c).map(|words| (c, words)));
    let preview = channel.map(|c| preview_line(app, c)).filter(|p| !p.is_empty());
    let role = agent.role();
    let line = match &draft {
        Some((_, words)) => words.clone(),
        None => preview.unwrap_or_else(|| if role.is_empty() { tr("No messages yet") } else { role.to_string() }),
    };
    let row = Lines {
        name: agent.name(),
        tag: None,
        when: channel.and_then(|c| app.core.preview(c)).map(|p| time::short(p.at, now)),
        pinned: channel.filter(|_| pinned),
        draft: draft.map(|(c, _)| c),
        line,
        marker: if status.is_busy() { Some(k.c.info.fg) } else { None },
        unread: unread(app, channel, k),
    };
    item(format!("agent-{}", id.0), &pinned_label(agent.name(), pinned), app, channel, k)
        .child(avatar::agent_with_status(app, id, status, FACE_LIST, k.c.bg_deep, k))
        .child(row.build(k))
        .on_press(move |s: &mut App| s.open_agent(id))
        .on_secondary_press(move |s: &mut App, at, _| s.open_context(crate::app::MenuTarget::Agent(id), at))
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
        .child(avatar::agent_with_status(app, id, status, FACE_LIST, k.c.bg_deep, k))
        .child(
            Lines { tag: kind.as_deref(), unread: unread(app, channel, k), ..Lines::plain(agent.name(), line, marker) }
                .build(k),
        )
        .on_press(move |s: &mut App| s.open_agent(id))
        .on_secondary_press(move |s: &mut App, at, _| s.open_context(crate::app::MenuTarget::Agent(id), at))
}

/// What follows "Draft:" for a chat with a message still being written there: its words, its
/// files, or who it replies to. The open chat's is in its box, so it never has one.
fn draft_line(app: &App, channel: ChannelId) -> Option<String> {
    let draft = app.drafts.get(&channel)?;
    let line = draft.line();
    if !line.is_empty() {
        return Some(line);
    }
    draft.replying.as_ref().map(|reply| trf("Replying to {name}", &[("name", &reply.author)]))
}

/// What a screen reader says for a row: its name, and that it's pinned.
fn pinned_label(name: &str, pinned: bool) -> String {
    if pinned { trf("{name}, pinned", &[("name", name)]) } else { name.to_string() }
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
    app.core
        .workflows()
        .iter()
        .any(|w| w.spec.channel == channel && app.core.active_run(w.id).is_some_and(|r| r.awaits_approval()))
}

/// How many news messages the channel has that you haven't read, as a pill; `None` when none.
fn unread(app: &App, channel: Option<ChannelId>, k: &Kit) -> Option<El> {
    let channel = channel?;
    let count = app.core.unread(channel);
    (count > 0).then(|| count_pill(&format!("unread-{}", channel.0), count, k))
}

/// A count in a small filled pill: "3", or "99+".
pub fn count_pill(key: &str, count: usize, k: &Kit) -> El {
    style::badge(count, k).key(key.to_string())
}

/// A row's text: the name (with a tag), a pin and a time, then a muted line with a dot when
/// something is going on and how much you haven't read (the line reads stronger then).
struct Lines<'a> {
    name: &'a str,
    tag: Option<&'a str>,
    when: Option<String>,
    /// The chat, when it's pinned: its row shows a pin.
    pinned: Option<ChannelId>,
    /// The chat, when `line` is what's being written there: "Draft:" comes first.
    draft: Option<ChannelId>,
    line: String,
    marker: Option<Color>,
    unread: Option<El>,
}

impl<'a> Lines<'a> {
    /// A name and a line, with nothing pinned, written or unread.
    fn plain(name: &'a str, line: String, marker: Option<Color>) -> Lines<'a> {
        Lines { name, tag: None, when: None, pinned: None, draft: None, line, marker, unread: None }
    }

    fn build(self, k: &Kit) -> El {
        let mut top = row()
            .w_full()
            .gap(6.0)
            .center_y()
            .child(text(self.name.to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink());
        if let Some(tag) = self.tag {
            top = top.child(style::tag(tag.to_string(), style::Tone::Neutral, k).shrink());
        }
        top = top.child(spacer());
        // The name gives way first in a narrow list: the pin and the time keep their size.
        if let Some(channel) = self.pinned {
            top = top.child(icon(&icons::PIN, 12.0).color(k.c.icon_faint).key(format!("pinned-{}", channel.0)));
        }
        if let Some(when) = self.when {
            top = top.child(text(when).font(k.ty.small).color(k.c.text_faint));
        }
        let words = text(self.line)
            .font(k.ty.small)
            .color(if self.unread.is_some() { k.c.text_base } else { k.c.text_muted })
            .truncate()
            .shrink()
            .grow(1.0);
        let said = match self.draft {
            // Its own word, in the accent, so a draft stands out from what was said.
            Some(channel) => row()
                .gap(3.0)
                .center_y()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(tr("Draft:"))
                        .font(k.ty.small_medium)
                        .color(k.c.text_accent)
                        .key(format!("draft-{}", channel.0)),
                )
                .child(words),
            None => words,
        };
        let mut bottom = row().w_full().gap(6.0).center_y().child(said);
        if let Some(color) = self.marker {
            bottom = bottom.child(super::dot(color, style::DOT));
        }
        if let Some(pill) = self.unread {
            bottom = bottom.child(pill);
        }
        col().gap(2.0).grow(1.0).shrink().min_w(0.0).child(top).child(bottom)
    }
}

/// A two-line row in the list, 48 tall.
fn base_row(key: String, label: &str, selected: bool, k: &Kit) -> El {
    style::list_row(key, label.to_string(), selected, k).min_h(48.0).py(6.0)
}

/// A selectable sidebar row; `channel` is what it opens.
fn item(key: String, label: &str, app: &App, channel: Option<ChannelId>, k: &Kit) -> El {
    let selected = channel.is_some() && app.selected == channel && app.pane == Pane::Chat;
    base_row(key, label, selected, k)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rtveli_core::Core;

    use super::*;

    #[test]
    fn a_channel_waits_when_one_line_waits_for_approval() {
        let Ok(core) = Core::in_memory(Arc::new(|| {})) else { panic!("an in-memory core") };
        let mut app = App::new(core);
        crate::scenes::workflow_split_live(&mut app);
        let workflows = app.core.workflows();
        let Some(channel) = workflows.iter().find(|w| w.name() == "Release day").map(|w| w.spec.channel) else {
            panic!("Release day is saved")
        };
        assert!(waits_for_approval(&app, channel), "line A waits while Rusa writes on line B");
    }
}
