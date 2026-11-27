//! Threads: a line under the message each started from, saying where it stands; the reports
//! they post back to the chat, folded into one card when they come one after another; and the
//! pane a thread opens in, beside the chat (or in its place, in a narrow window), with its own
//! history, strip and message box.

use rtveli_core::model::{AgentId, Channel, ChannelKind, Message, MessageBody, MessageId, ThreadOutcome, ThreadState};
use rtveli_core::{SessionState, ThreadInfo};
use rtveli_i18n::{tr, trf, trn};
use rune::{Color, El, col, icon, row, spacer, text, text_input};
use rune_kit::{
    Button, ButtonVariant, IconButton, IconButtonVariant, Kit, Menu, MenuItem, Placement, ScrollBar, Spinner,
};

use super::{avatar, header_bar, icons, message, separator, style};
use crate::app::{App, Opened};

/// Thread lines shown under a message before "2 more threads".
const MOST_LINES: usize = 3;

/// Where a thread stands, in words: what its line, its row in the details and its strip say.
pub fn state_words(app: &App, info: &ThreadInfo) -> String {
    let name = agent_name(app, info.thread.agent);
    let replies = info.replies as u64;
    match info.state {
        ThreadState::Working => trn(
            replies,
            "{n} reply \u{b7} {name} is working",
            "{n} replies \u{b7} {name} is working",
            &[("name", &name)],
        ),
        ThreadState::Waiting => {
            let (limit, _) = app.core.thread_limit(info.thread.agent);
            trn(
                u64::from(limit),
                "Waiting its turn \u{b7} {name} works on {n} thread at once",
                "Waiting its turn \u{b7} {name} works on {n} threads at once",
                &[("name", &name)],
            )
        }
        ThreadState::Asking => trf("{name} asks you something", &[("name", &name)]),
        ThreadState::Done => {
            let done = trn(replies, "Done \u{b7} {n} reply", "Done \u{b7} {n} replies", &[]);
            if info.unread > 0 {
                format!("{done} \u{b7} {}", trn(info.unread as u64, "{n} new", "{n} new", &[]))
            } else {
                done
            }
        }
        ThreadState::Stopped => trn(replies, "Stopped \u{b7} {n} reply", "Stopped \u{b7} {n} replies", &[]),
        ThreadState::Failed => trf("{name} ran into a problem", &[("name", &name)]),
    }
}

/// A thread's state in one word, for its row in the details.
pub fn state_word(state: ThreadState) -> String {
    match state {
        ThreadState::Waiting => tr("Waiting"),
        ThreadState::Working => tr("Working"),
        ThreadState::Asking => tr("Asking"),
        ThreadState::Done => tr("Done"),
        ThreadState::Stopped => tr("Stopped"),
        ThreadState::Failed => tr("Failed"),
    }
}

pub fn state_color(state: ThreadState, k: &Kit) -> Color {
    match state {
        ThreadState::Working => k.c.info.fg,
        ThreadState::Asking => k.c.warning.fg,
        ThreadState::Failed => k.c.danger.fg,
        ThreadState::Done => k.c.success.fg,
        ThreadState::Waiting | ThreadState::Stopped => k.c.text_muted,
    }
}

fn agent_name(app: &App, agent: AgentId) -> String {
    app.core.agent(agent).map_or_else(|| tr("An agent"), |a| a.name().to_string())
}

/// The threads under a block of the chat: those that started from one of `messages`, but not
/// archived ones. `mine` sets them under your bubble, on the right.
pub fn lines(app: &App, threads: &[ThreadInfo], messages: &[MessageId], mine: bool, k: &Kit) -> Option<El> {
    let here: Vec<&ThreadInfo> =
        threads.iter().filter(|t| !t.thread.archived && messages.contains(&t.thread.parent)).collect();
    let first = here.first()?.thread.parent;
    let all = here.len() <= MOST_LINES || app.thread.all_lines.contains(&first);
    let mut list =
        col().key(format!("thread-lines-{}", first.0)).gap(2.0).max_w(message::BUBBLE_WIDTH).min_w(0.0).shrink();
    for info in here.iter().take(if all { here.len() } else { MOST_LINES }) {
        list = list.child(line(app, info, k));
    }
    if here.len() > MOST_LINES {
        let words = if all {
            tr("Fewer threads")
        } else {
            let more = (here.len() - MOST_LINES) as u64;
            trn(more, "{n} more thread", "{n} more threads", &[])
        };
        let more = row()
            .key(format!("thread-lines-more-{}", first.0))
            .role("button")
            .label(words.clone())
            .focusable(true)
            .h(28.0)
            .px(style::S)
            .gap(6.0)
            .radius(style::R_ROW)
            .center_y()
            .child(text(words).font(k.ty.small_medium).color(k.c.text_muted))
            .on_press(move |s: &mut App| s.toggle_all_lines(first));
        list = list.child(k.interactive(more));
    }
    // Under the turn's words (past its avatar), or under your bubble.
    Some(if mine { row().w_full().justify_end().child(list) } else { row().w_full().pl(44.0).child(list) })
}

/// One thread under its message: the thread icon, its title, where it stands, and its agent
/// while it works.
fn line(app: &App, info: &ThreadInfo, k: &Kit) -> El {
    let id = info.thread.id;
    let state = info.state;
    let words = state_words(app, info);
    let tone = match state {
        ThreadState::Asking => k.c.warning.fg,
        ThreadState::Failed => k.c.danger.fg,
        _ => k.c.text_muted,
    };
    let mut line = row()
        .key(format!("thread-line-{}", id.0))
        .role("button")
        .label(format!("{} \u{b7} {words}", info.thread.title))
        .focusable(true)
        .h(32.0)
        .max_w(message::BUBBLE_WIDTH)
        .min_w(0.0)
        .px(style::S)
        .gap(style::S)
        .radius(style::R_ROW)
        .center_y()
        .fill(style::tone(k, 0.03))
        .child(icon(&icons::MESSAGES_SQUARE, 14.0).color(k.c.icon_muted))
        .child(text(info.thread.title.clone()).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink())
        .child(text(words).key(format!("thread-line-{}-state", id.0)).font(k.ty.small).color(tone).truncate().shrink());
    match state {
        ThreadState::Working => {
            line = line.child(Spinner::new().size(11.0).color(k.c.info.fg).build(k)).child(avatar::agent(
                app,
                info.thread.agent,
                style::FACE_INLINE,
            ));
        }
        ThreadState::Asking => line = line.child(super::dot(k.c.warning.fg, 6.0)),
        _ if info.unread > 0 => line = line.child(super::dot(k.c.text_accent, 6.0)),
        _ => {}
    }
    k.interactive(line.on_press(move |s: &mut App| s.show_thread(id)))
}

/// A report's line in the chat: "Rusa finished “Fix CSV export”: Export now quotes fields with
/// commas."
pub fn report_line(agent: &str, title: &str, summary: &str, outcome: ThreadOutcome) -> String {
    match outcome {
        ThreadOutcome::Done if summary.is_empty() => {
            trf("{name} finished \u{201c}{title}\u{201d}.", &[("name", agent), ("title", title)])
        }
        ThreadOutcome::Done => trf(
            "{name} finished \u{201c}{title}\u{201d}: {summary}",
            &[("name", agent), ("title", title), ("summary", summary)],
        ),
        ThreadOutcome::Stopped => trf("{name} stopped \u{201c}{title}\u{201d}.", &[("name", agent), ("title", title)]),
        ThreadOutcome::Failed => {
            trf("{name} ran into a problem in \u{201c}{title}\u{201d}.", &[("name", agent), ("title", title)])
        }
    }
}

/// Threads' reports, one after another: one card, a line each, with "3 threads finished" over
/// them when there are several.
pub fn reports(app: &App, reports: &[&Message], k: &Kit) -> El {
    let first = reports.first().map_or(0, |m| m.id.0);
    let mut card = col()
        .key(format!("thread-reports-{first}"))
        .w_full()
        .gap(2.0)
        .px(style::M)
        .py(6.0)
        .radius(style::R_CARD)
        .fill(style::subtle(k))
        .border(1.0, k.c.border_weak);
    if reports.len() > 1 {
        card = card.child(
            row()
                .w_full()
                .h(24.0)
                .gap(6.0)
                .center_y()
                .child(icon(&icons::MESSAGES_SQUARE, 13.0).color(k.c.text_muted))
                .child(
                    text(trn(reports.len() as u64, "{n} thread finished", "{n} threads finished", &[]))
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted),
                ),
        );
    }
    for report in reports {
        card = card.child(report_row(app, report, reports.len() == 1, k));
    }
    card
}

fn report_row(app: &App, message: &Message, alone: bool, k: &Kit) -> El {
    let MessageBody::ThreadReport { thread, title, summary, outcome } = &message.body else { return col() };
    let thread = *thread;
    let line = report_line(message.author.name(), title, summary, *outcome);
    let color = match outcome {
        ThreadOutcome::Failed => k.c.danger.fg,
        _ => k.c.text_muted,
    };
    let mut out = row()
        .key(format!("message-{}", message.id.0))
        .w_full()
        .min_h(28.0)
        .gap(6.0)
        .center_y()
        .children(alone.then(|| icon(&icons::MESSAGES_SQUARE, 13.0).color(k.c.text_muted)))
        .children(message.author.agent().map(|a| avatar::agent(app, a, style::FACE_INLINE)))
        .child(text(line).font(k.ty.small).color(color).truncate().grow(1.0).shrink());
    // A deleted thread's report stays, as a line with nothing to open.
    if app.core.thread(thread).is_some() {
        out = out.child(
            Button::new(tr("Open thread"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut App| s.show_thread(thread))
                .build(k)
                .key(format!("thread-report-{}", message.id.0)),
        );
    }
    out.child(text(super::time::clock(message.at)).font(k.ty.small).color(k.c.text_faint))
}

/// The thread pane: its header, the message it started from, its history, its strip and its
/// message box. In a narrow window it takes the chat's place, with a way back to the chat.
pub fn pane(app: &App, channel: &Channel, narrow: bool, k: &Kit) -> El {
    let info = app.thread_info();
    let (agent, title) = match (&info, app.thread.open) {
        (Some(info), _) => (info.thread.agent, info.thread.title.clone()),
        (None, Some(Opened::New { agent, .. })) => (agent, tr("Reply in thread")),
        _ => return col().key("thread-pane-body"),
    };
    let parent = match (&info, app.thread.open) {
        (Some(info), _) => Some(info.thread.parent),
        (None, Some(Opened::New { parent, .. })) => Some(parent),
        _ => None,
    };
    let mut body = col().w_full().px(style::L).py(style::L).gap(14.0);
    if let Some(parent) = parent.and_then(|p| app.core.messages(channel.id).iter().find(|m| m.id == p)) {
        body = body.child(parent_view(app, parent, k));
    }
    if let Some(info) = &info {
        let thread = info.thread.id;
        if app.core.thread_has_earlier(thread) {
            body = body.child(earlier(k));
        }
        let me = app.core.place().me().map(|p| p.id);
        let history = app.core.thread_messages(thread);
        let blocks = message::blocks(history, me, rtveli_core::model::Timestamp::now());
        let said = message::said_in_thread(app, channel, &blocks);
        for (block, said) in blocks.iter().zip(said) {
            body = body.child(message::view(app, channel, block, said, k));
        }
    }
    let mut pane = col()
        .key("thread-pane-body")
        .w_full()
        .h_full()
        .child(header(app, channel, info.as_ref(), agent, &title, narrow, k))
        .child(separator(k))
        .child(
            row()
                .key("thread-scroll")
                .w_full()
                .justify_center()
                .items_start()
                .child(body.max_w(super::chat::COLUMN))
                .scroll(rune::ScrollSpec { stick_bottom: true })
                .grow(1.0)
                .min_h(0.0)
                .scroll_bar(k),
        );
    let mut foot = col().w_full().px(style::L).gap(style::S);
    if let Some(info) = &info {
        for asking in &info.permissions {
            foot = foot.child(permission(app, asking, k));
        }
        if let Some(strip) = strip(app, info, k) {
            foot = foot.child(strip);
        }
        if let Some(merge) = merge_row(app, info, k) {
            foot = foot.child(merge);
        }
        if app.thread.confirm_delete {
            foot = foot.child(delete_confirm(app, info, k));
        }
    }
    foot = foot.child(composer(app, info.as_ref(), agent, k));
    pane = pane.child(row().w_full().justify_center().child(col().w_full().max_w(super::chat::COLUMN).child(foot)));
    pane
}

fn header(
    app: &App,
    channel: &Channel,
    info: Option<&ThreadInfo>,
    agent: AgentId,
    title: &str,
    narrow: bool,
    k: &Kit,
) -> El {
    let mut bar = header_bar("thread-header").h(if narrow { 60.0 } else { style::HEADER + 8.0 });
    if narrow {
        let back = match channel.kind {
            ChannelKind::Group => format!("#{}", channel.name()),
            ChannelKind::Direct => channel.name().to_string(),
        };
        bar = bar.child(
            Button::new(format!("\u{2039} {back}"))
                .variant(ButtonVariant::GhostMuted)
                .help(tr("Back to the chat (Esc)"))
                .on_press(App::close_thread)
                .build(k)
                .key("thread-back"),
        );
    }
    let name = agent_name(app, agent);
    let place = match channel.kind {
        ChannelKind::Group => trf("{name} \u{b7} in #{channel}", &[("name", &name), ("channel", channel.name())]),
        ChannelKind::Direct => trf("with {name}", &[("name", &name)]),
    };
    let mut subtitle = row()
        .gap(6.0)
        .center_y()
        .min_w(0.0)
        .child(avatar::agent(app, agent, style::FACE_INLINE))
        .child(text(place).font(k.ty.small).color(k.c.text_muted).truncate().shrink());
    if let Some(branch) = info.and_then(|i| i.thread.branch.clone()) {
        subtitle =
            subtitle.child(text(format!("\u{b7} {branch}")).font(k.ty.mono).color(k.c.text_faint).truncate().shrink());
    }
    let heading: El = match (&app.thread.renaming, info) {
        (Some(field), Some(_)) => text_input(field, super::title(k))
            .key("thread-title-field")
            .w_full()
            .color(k.c.text_base)
            .on_edit(|s: &mut App| s.thread.renaming.get_or_insert_with(rune::TextEdit::default))
            .on_input_key(|s: &mut App, key, _| s.thread_title_key(key))
            .on_submit(|s: &mut App, _| s.save_thread_rename()),
        (_, Some(_)) => k.interactive(
            row()
                .key("thread-title")
                .role("button")
                .label(trf("Rename \u{201c}{title}\u{201d}", &[("title", title)]))
                .help(tr("Rename"))
                .focusable(true)
                .radius(style::R_CHIP)
                .min_w(0.0)
                .child(text(title.to_string()).font(super::title(k)).color(k.c.text_base).truncate())
                .on_press(App::begin_thread_rename),
        ),
        _ => text(title.to_string()).key("thread-title").font(super::title(k)).color(k.c.text_base).truncate(),
    };
    bar = bar.child(col().gap(2.0).grow(1.0).shrink().min_w(0.0).child(heading).child(subtitle));
    if info.is_some() {
        let more = IconButton::new(&icons::ELLIPSIS)
            .variant(IconButtonVariant::GhostMuted)
            .label(tr("More"))
            .help(tr("Rename, archive or delete the thread"))
            .on_press(App::toggle_thread_menu)
            .build(k)
            .key("thread-menu");
        bar = bar.child(style::menu_trigger("thread-actions", app.thread_menu_open(), more, k));
    }
    if !narrow {
        bar = bar.child(
            IconButton::new(&icons::X)
                .variant(IconButtonVariant::GhostMuted)
                .label(tr("Close the thread"))
                .help(tr("Close the thread (Esc)"))
                .on_press(App::close_thread)
                .build(k)
                .key("thread-close"),
        );
    }
    bar
}

/// The message the thread started from, small and muted; pressing it goes there in the chat.
fn parent_view(app: &App, parent: &Message, k: &Kit) -> El {
    let id = parent.id;
    let who = match &parent.author {
        rtveli_core::model::Author::User => tr("You"),
        other => other.name().to_string(),
    };
    let said = parent.body.summary(240);
    let face = match parent.author.agent() {
        Some(agent) => avatar::agent(app, agent, style::FACE_INLINE),
        None => icon(&icons::REPLY, 12.0).color(k.c.text_faint),
    };
    let row = col()
        .key("thread-parent")
        .role("button")
        .label(trf("Go to {name}'s message", &[("name", &who)]))
        .focusable(true)
        .w_full()
        .gap(4.0)
        .px(style::M)
        .py(style::S)
        .radius(style::R_CARD)
        .fill(style::subtle(k))
        .border(1.0, k.c.border_weak)
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(face)
                .child(text(who).font(k.ty.small_medium).color(k.c.text_muted))
                .child(text(super::time::clock(parent.at)).font(k.ty.small).color(k.c.text_faint)),
        )
        .child(text(said).font(k.ty.small).color(k.c.text_muted).wrap().max_lines(3).w_full())
        .on_press_tx(move |s: &mut App, tx| s.go_to_original(id, tx));
    k.interactive(row)
}

fn earlier(k: &Kit) -> El {
    let row = row()
        .key("thread-earlier")
        .role("button")
        .label(tr("Earlier messages"))
        .focusable(true)
        .w_full()
        .h(32.0)
        .gap(6.0)
        .radius(8.0)
        .justify_center()
        .center_y()
        .child(icon(&icons::ARROW_UP, 14.0).color(k.c.text_muted))
        .child(text(tr("Earlier messages")).font(k.ty.small_medium).color(k.c.text_muted))
        .on_press(App::load_earlier_in_thread);
    k.interactive(row)
}

/// A permission question asked in the thread, answered here.
fn permission(app: &App, asking: &rtveli_core::Asking, k: &Kit) -> El {
    let agent = asking.agent;
    let name = agent_name(app, agent);
    let mut buttons = row().gap(style::S).flex_wrap().center_y();
    let first_allow = asking.request.options.iter().position(|o| o.kind.allows());
    let options = if app.may_ask(agent) { asking.request.options.as_slice() } else { &[] };
    for (i, option) in options.iter().enumerate() {
        let option_id = option.id.clone();
        let variant = if Some(i) == first_allow { ButtonVariant::Submit } else { ButtonVariant::Neutral };
        buttons = buttons.child(
            Button::new(option.name.clone())
                .variant(variant)
                .on_press(move |s: &mut App| s.answer_in_thread(agent, Some(option_id.clone())))
                .build(k)
                .key(format!("thread-perm-{}-{}", agent.0, option.id)),
        );
    }
    col()
        .key(format!("thread-permission-{}", agent.0))
        .w_full()
        .gap(style::S)
        .padding(style::M)
        .radius(style::R_CARD)
        .fill(style::subtle(k))
        .border(1.0, k.c.warning.border)
        .child(
            row()
                .gap(style::S)
                .center_y()
                .child(icon(&icons::CIRCLE_ALERT, 14.0).color(k.c.warning.fg))
                .child(avatar::agent(app, agent, style::FACE_INLINE))
                .child(text(trf("{name} asks to", &[("name", &name)])).font(k.ty.small_medium).color(k.c.text_base)),
        )
        .child(text(asking.request.title.clone()).font(k.ty.mono).color(k.c.text_base).wrap().w_full())
        .child(if app.may_ask(agent) {
            buttons
        } else {
            style::owners_only(format!("thread-perm-{}-owners-only", agent.0), &name, k)
        })
}

/// What the agent is on in the thread: compacting its context, else the step it's running.
pub fn doing_in_thread(app: &App, info: &ThreadInfo, agent: AgentId) -> Option<String> {
    if info.sessions.iter().any(|s| s.agent == agent && s.compacting) {
        return Some(tr("Compacting its context"));
    }
    app.core.thread_messages(info.thread.id).iter().rev().take(80).find_map(|m| match &m.body {
        MessageBody::Tool(call)
            if m.author.agent() == Some(agent)
                && matches!(
                    call.status,
                    rtveli_core::model::ToolStatus::InProgress | rtveli_core::model::ToolStatus::Pending
                ) =>
        {
            Some(message::tool_title(call))
        }
        _ => None,
    })
}

/// The thread's own strip: each agent at work or waited for in it, its step, and Stop; what
/// waits for it under it.
fn strip(app: &App, info: &ThreadInfo, k: &Kit) -> Option<El> {
    let busy = matches!(info.state, ThreadState::Working | ThreadState::Waiting | ThreadState::Asking);
    let sessions: Vec<&SessionState> =
        info.sessions.iter().filter(|s| s.status.is_busy() || !s.waiting.is_empty()).collect();
    if !busy || sessions.is_empty() && info.state != ThreadState::Waiting {
        return None;
    }
    let mut card = col()
        .key("thread-strip")
        .w_full()
        .padding(4.0)
        .gap(1.0)
        .radius(12.0)
        .fill(style::subtle(k))
        .border(1.0, k.c.border_weak);
    let thread = info.thread.id;
    let mut stop_shown = false;
    let mut rows: Vec<(AgentId, String, bool)> = sessions
        .iter()
        .map(|s| {
            let word = if s.status == rtveli_core::Status::Starting {
                tr("Starting")
            } else if s.status.is_busy() {
                doing_in_thread(app, info, s.agent).unwrap_or_else(|| tr("Working"))
            } else {
                tr("Waiting its turn")
            };
            (s.agent, word, s.status.is_busy())
        })
        .collect();
    if rows.is_empty() {
        rows.push((info.thread.agent, tr("Waiting its turn"), false));
    }
    for (agent, word, working) in rows {
        let mark: El = if working {
            Spinner::new().size(11.0).color(k.c.info.fg).build(k)
        } else {
            super::dot(k.c.text_muted, 6.0)
        };
        let mut line = row()
            .key(format!("thread-session-{}", agent.0))
            .w_full()
            .h(32.0)
            .px(8.0)
            .gap(8.0)
            .center_y()
            .child(avatar::agent(app, agent, style::FACE_CHIP))
            .child(text(agent_name(app, agent)).font(k.ty.small_medium).color(k.c.text_base))
            .child(text(word).font(k.ty.small).color(k.c.text_muted).truncate().grow(1.0).shrink())
            .child(row().size(14.0, 14.0).center().child(mark));
        if !stop_shown {
            stop_shown = true;
            line = line.child(
                Button::new(tr("Stop"))
                    .variant(ButtonVariant::GhostMuted)
                    .help(tr("Stop the work in this thread; the chat goes on"))
                    .on_press(move |s: &mut App| s.stop_thread(thread))
                    .build(k)
                    .key("thread-stop"),
            );
        }
        card = card.child(line);
        let waiting = info.sessions.iter().find(|s| s.agent == agent).map(|s| s.waiting.clone()).unwrap_or_default();
        for (place, item) in waiting.iter().enumerate() {
            let id = item.id;
            card = card.child(
                row()
                    .key(format!("thread-queued-{}", id.0))
                    .w_full()
                    .h(28.0)
                    .pl(34.0)
                    .pr(4.0)
                    .gap(6.0)
                    .center_y()
                    .child(text(format!("{}.", place + 1)).font(k.ty.small).color(k.c.text_faint))
                    .child(
                        text(item.preview.clone()).font(k.ty.small).color(k.c.text_base).truncate().grow(1.0).shrink(),
                    )
                    .child(
                        IconButton::new(&icons::X)
                            .variant(IconButtonVariant::GhostMuted)
                            .label(tr("Take out of the queue"))
                            .help(tr("Take out of the queue"))
                            .on_press(move |s: &mut App| s.cancel_queued_in_thread(id))
                            .build(k)
                            .key(format!("thread-queued-{}-cancel", id.0)),
                    ),
            );
        }
    }
    Some(card)
}

/// A finished thread on a branch of its own: what it changed, and Merge into its agent's branch;
/// after a conflict, a way to ask the agent to sort it out.
fn merge_row(app: &App, info: &ThreadInfo, k: &Kit) -> Option<El> {
    let branch = info.thread.branch.clone()?;
    let into = app.core.branch_of(info.thread.agent).map(|b| b.name)?;
    let name = agent_name(app, info.thread.agent);
    let mut out = col()
        .key("thread-merge-row")
        .w_full()
        .gap(style::S)
        .padding(style::M)
        .radius(style::R_CARD)
        .border(1.0, k.c.border_weak);
    if app.thread.conflict {
        out = out
            .child(
                text(trf("It changes the same lines as {branch}.", &[("branch", &into)]))
                    .font(k.ty.ui)
                    .color(k.c.warning.fg)
                    .wrap()
                    .w_full(),
            )
            .child(
                row().child(
                    Button::new(trf("Ask {name} to sort it out", &[("name", &name)]))
                        .variant(ButtonVariant::Neutral)
                        .on_press(App::ask_to_sort_out_merge)
                        .build(k)
                        .key("thread-merge-ask"),
                ),
            );
        return Some(out);
    }
    let changes = info.changes.filter(|c| c.files > 0)?;
    if !matches!(info.state, ThreadState::Done | ThreadState::Stopped | ThreadState::Failed) {
        return None;
    }
    let mut line = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(text(branch).font(k.ty.mono).color(k.c.text_muted).truncate().shrink())
        .child(text(format!("+{}", changes.insertions)).font(k.ty.small).color(k.c.success.fg))
        .child(text(format!("\u{2212}{}", changes.deletions)).font(k.ty.small).color(k.c.danger.fg))
        .child(spacer());
    if app.core.place().can_manage() {
        line = line.child(
            Button::new(trf("Merge into {branch}", &[("branch", &into)]))
                .variant(ButtonVariant::Neutral)
                .icon(&icons::GIT_BRANCH)
                .on_press(App::merge_thread)
                .build(k)
                .key("thread-merge"),
        );
    }
    out = out.child(line);
    if let Some(error) = &app.thread.merge_error {
        out = out.child(text(error.clone()).font(k.ty.small).color(k.c.danger.fg).wrap().w_full());
    }
    Some(out)
}

fn delete_confirm(app: &App, info: &ThreadInfo, k: &Kit) -> El {
    let count = app.core.thread_messages(info.thread.id).len().max(info.replies) as u64;
    let title = info.thread.title.as_str();
    let ask = if info.thread.branch.is_some() {
        trn(
            count,
            "Delete \u{201c}{title}\u{201d}? Its {n} message goes too. Its branch stays.",
            "Delete \u{201c}{title}\u{201d}? Its {n} messages go too. Its branch stays.",
            &[("title", title)],
        )
    } else {
        trn(
            count,
            "Delete \u{201c}{title}\u{201d}? Its {n} message goes too.",
            "Delete \u{201c}{title}\u{201d}? Its {n} messages go too.",
            &[("title", title)],
        )
    };
    col()
        .key("thread-delete")
        .w_full()
        .gap(style::S)
        .padding(style::M)
        .radius(style::R_CARD)
        .fill(k.c.danger.bg)
        .child(text(ask).font(k.ty.ui).color(k.c.text_base).wrap().w_full())
        .child(
            row()
                .gap(style::S)
                .child(
                    Button::new(tr("Delete"))
                        .variant(ButtonVariant::Danger)
                        .on_press(App::delete_thread)
                        .build(k)
                        .key("thread-delete-confirm"),
                )
                .child(
                    Button::new(tr("Cancel"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(App::cancel_thread_delete)
                        .build(k)
                        .key("thread-delete-cancel"),
                ),
        )
}

/// The thread's message box: Send, Steer while its agent works, and Ask on the side.
fn composer(app: &App, info: Option<&ThreadInfo>, agent: AgentId, k: &Kit) -> El {
    let name = agent_name(app, agent);
    let archived = info.is_some_and(|i| i.thread.archived);
    let field = text_input(&app.thread.composer, k.ty.ui)
        .key("thread-composer")
        .w_full()
        .color(k.c.text_base)
        .placeholder(trf("Message {name} in this thread", &[("name", &name)]), k.c.text_faint)
        .on_edit(|s: &mut App| &mut s.thread.composer)
        .on_input_key(|s: &mut App, key, _| s.thread_key(key))
        .on_submit(|s: &mut App, _| s.thread_send());
    let empty = app.thread.composer.text.trim().is_empty();
    let working = app.thread_working();
    // A member can't ask an agent only owners may ask, here or on the side.
    let refused = !app.may_ask(agent);
    let mut actions = row().w_full().gap(8.0).center_y().child(spacer());
    if info.is_some() && !refused {
        actions = actions.child(
            IconButton::new(&icons::MESSAGE_CIRCLE_QUESTION)
                .variant(IconButtonVariant::Ghost)
                .label(tr("Ask on the side"))
                .help(trf("Ask {name} on the side about this thread: only you see the answer", &[("name", &name)]))
                .on_press(App::thread_aside)
                .build(k)
                .key("thread-aside"),
        );
    }
    if working.is_some() {
        actions = actions.child(
            Button::new(tr("Steer"))
                .icon(&icons::CORNER_DOWN_RIGHT)
                .variant(ButtonVariant::Ghost)
                .help(trf(
                    "Add this to what {name} is doing now, without stopping it ({keys})",
                    &[("name", &name), ("keys", &super::shortcuts::keys("⌘Return"))],
                ))
                .disabled(empty || refused)
                .on_press(App::thread_steer)
                .build(k)
                .key("thread-steer"),
        );
    }
    actions = actions.child(
        IconButton::new(&icons::ARROW_UP)
            .variant(IconButtonVariant::Submit)
            .label(tr("Send"))
            .help(tr("Send (Return)"))
            .disabled(empty || archived || refused)
            .on_press(App::thread_send)
            .build(k)
            .key("thread-send"),
    );
    let hint = if archived {
        tr("It's archived. Restore it to write in it.")
    } else if refused {
        trf("Only owners may ask {name}.", &[("name", &name)])
    } else if working.is_some() {
        trf(
            "{name} is working here: Return puts this in the queue, {keys} adds it to the work under way.",
            &[("name", &name), ("keys", &super::shortcuts::keys("⌘Return"))],
        )
    } else {
        trf("Goes to {name} in this thread.", &[("name", &name)])
    };
    col()
        .w_full()
        .pb(style::M)
        .gap(6.0)
        .child(
            col()
                .key("thread-composer-box")
                .w_full()
                .px(style::M)
                .pt(style::M)
                .pb(style::S)
                .gap(style::S)
                .radius(style::R_CARD)
                .fill(style::subtle(k))
                .border(1.0, k.c.border_weak)
                .child(field)
                .child(actions),
        )
        .child(text(hint).key("thread-hint").font(k.ty.small).color(k.c.text_faint).wrap().w_full().px(style::XS))
}

/// The pane's … menu: rename, archive or restore, delete.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    if !app.thread_menu_open() {
        return Vec::new();
    }
    let Some(info) = app.thread_info() else { return Vec::new() };
    let thread = info.thread.id;
    let busy = matches!(info.state, ThreadState::Working | ThreadState::Waiting | ThreadState::Asking);
    let stop_first = tr("Stop it first.");
    let mut menu = Menu::new("thread-actions")
        .label(tr("More"))
        .open(true)
        .min_width(style::MENU)
        .item(
            MenuItem::new(tr("Rename"))
                .key("thread-menu-rename")
                .icon(&icons::PENCIL)
                .on_select(App::begin_thread_rename),
        )
        .on_close(App::close_thread_menu);
    let archive = if info.thread.archived {
        MenuItem::new(tr("Restore thread"))
            .key("thread-menu-restore")
            .icon(&icons::ROTATE_CCW)
            .on_select(move |s: &mut App| s.archive_thread(thread, false))
    } else if busy {
        MenuItem::new(tr("Archive thread")).key("thread-menu-archive").disabled(true).description(stop_first.clone())
    } else {
        MenuItem::new(tr("Archive thread"))
            .key("thread-menu-archive")
            .icon(&icons::DOWNLOAD)
            .on_select(move |s: &mut App| s.archive_thread(thread, true))
    };
    menu = menu.item(archive);
    if app.core.place().can_manage() {
        let delete = MenuItem::new(tr("Delete thread…")).key("thread-menu-delete").danger(true);
        menu = menu.item(if busy {
            delete.disabled(true).description(stop_first)
        } else {
            delete.on_select(App::delete_thread)
        });
    }
    style::menu_layer(menu, Placement::BottomEnd, k)
}
