//! A channel's history, read like a conversation: a day line when the day changes, your messages
//! as bubbles on the right, each agent's turn under its avatar with its steps folded into one
//! line, and handoffs, workflow steps and approvals as events between them.

use std::path::Path;

use rtveli_core::model::{
    AgentId, Attachment, Author, Channel, Message, MessageBody, MessageId, PersonId, Timestamp, ToolCall, ToolStatus,
};
use rtveli_i18n::{tr, trf, trn};
use rune::{El, ScrollSpec, col, el, row, spacer, text, text_input};
use rune_kit::glyphs::SPARKLE;
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit, Markdown, ScrollBar};

use super::{avatar, diff, icons, time};
use crate::app::{AGENT_LINK, App, ApprovalAt, Said, ThreadItem};

/// Entries by the same author this close together read as one turn.
const TURN_GAP_MS: i64 = 10 * 60 * 1000;
/// The widest a bubble of yours gets.
pub(super) const BUBBLE_WIDTH: f32 = 560.0;

/// Something drawn in the history.
#[derive(Debug, PartialEq)]
pub enum Block<'a> {
    /// "Today", when the day changes.
    Day(String),
    /// A message of yours.
    Mine(&'a Message),
    /// An agent's (or another person's) entries in a row.
    Turn { author: &'a Author, at: Timestamp, items: Vec<Item<'a>> },
    /// A handoff, a workflow step or approval, or a note from Rtveli.
    Event(&'a Message),
    /// Threads' reports back to the chat, one after another: a batch reads as one event.
    Reports(Vec<&'a Message>),
}

#[derive(Debug, PartialEq)]
pub enum Item<'a> {
    Entry(&'a Message),
    /// Tool calls one after another.
    Steps(Vec<&'a Message>),
}

/// Who an author is, for grouping: an agent, or a person (`None` for the local one).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Who {
    Agent(AgentId),
    Person(Option<PersonId>),
}

fn who(author: &Author) -> Option<Who> {
    match author {
        Author::Agent(a) => Some(Who::Agent(a.id)),
        Author::Person(p) => Some(Who::Person(Some(p.id))),
        Author::User => Some(Who::Person(None)),
        Author::System => None,
    }
}

/// Whether `message` is one you wrote here: at this computer, or as `me` on a server.
pub fn is_mine(message: &Message, me: Option<PersonId>) -> bool {
    match &message.author {
        Author::User => me.is_none(),
        Author::Person(p) => Some(p.id) == me,
        Author::Agent(_) | Author::System => false,
    }
}

/// Group a history into what the window draws.
pub fn blocks(history: &[Message], me: Option<PersonId>, now: Timestamp) -> Vec<Block<'_>> {
    let mut out: Vec<Block<'_>> = Vec::new();
    let mut day = None;
    let mut last_at = Timestamp(i64::MIN);
    for message in history {
        let date = time::date(message.at);
        if date != day {
            day = date;
            out.push(Block::Day(time::day(message.at, now)));
        }
        // Reports one after another fold together; anything between them (a day line too)
        // starts a new card.
        if matches!(message.body, MessageBody::ThreadReport { .. }) {
            match out.last_mut() {
                Some(Block::Reports(reports)) => reports.push(message),
                _ => out.push(Block::Reports(vec![message])),
            }
            last_at = message.at;
            continue;
        }
        let event = matches!(
            message.body,
            MessageBody::Handoff { .. } | MessageBody::WorkflowStep { .. } | MessageBody::Approval { .. }
        ) || message.author == Author::System;
        if event {
            out.push(Block::Event(message));
        } else if is_mine(message, me) {
            out.push(Block::Mine(message));
        } else {
            let close = message.at.0.saturating_sub(last_at.0) < TURN_GAP_MS;
            let continues = match out.last() {
                Some(Block::Turn { author, .. }) => close && who(author) == who(&message.author),
                _ => false,
            };
            if !continues {
                out.push(Block::Turn { author: &message.author, at: message.at, items: Vec::new() });
            }
            if let Some(Block::Turn { items, .. }) = out.last_mut() {
                match (items.last_mut(), &message.body) {
                    (Some(Item::Steps(steps)), MessageBody::Tool(_)) => steps.push(message),
                    (_, MessageBody::Tool(_)) => items.push(Item::Steps(vec![message])),
                    _ => items.push(Item::Entry(message)),
                }
            }
        }
        last_at = message.at;
    }
    out
}

/// The messages a block shows.
pub fn ids(block: &Block<'_>) -> Vec<MessageId> {
    match block {
        Block::Day(_) => Vec::new(),
        Block::Mine(message) | Block::Event(message) => vec![message.id],
        Block::Reports(reports) => reports.iter().map(|m| m.id).collect(),
        Block::Turn { items, .. } => items
            .iter()
            .flat_map(|item| match item {
                Item::Entry(message) => vec![message.id],
                Item::Steps(steps) => steps.iter().map(|m| m.id).collect(),
            })
            .collect(),
    }
}

/// The key of the first thing the conversation draws that stays put when older messages come
/// in front of it: a message's own element, not a day line (which moves up with the older
/// messages) and not a steps group (which they can join).
pub fn anchor_key(blocks: &[Block<'_>]) -> Option<String> {
    blocks.iter().find_map(|block| match block {
        Block::Day(_) => None,
        Block::Mine(message) | Block::Event(message) => Some(format!("message-{}", message.id.0)),
        Block::Reports(reports) => reports.first().map(|m| format!("thread-reports-{}", m.id.0)),
        Block::Turn { items, .. } => items.iter().find_map(|item| match item {
            Item::Entry(message) => Some(format!("message-{}", message.id.0)),
            Item::Steps(_) => None,
        }),
    })
}

pub fn view(app: &App, channel: &Channel, block: &Block<'_>, said: Option<Said>, k: &Kit) -> El {
    let drawn = match block {
        Block::Day(day) => day_line(day, k),
        Block::Mine(message) => marked(app, message, mine(app, message, k), k),
        Block::Turn { author, at, items } => turn(app, channel, author, *at, items, k),
        Block::Event(message) => marked(app, message, event(app, message, k), k),
        Block::Reports(reports) => super::thread::reports(app, reports, k),
    };
    match said {
        Some(said) => actionable(app, said, drawn, k),
        None => drawn,
    }
}

/// What each block offers: copy and quote its words; ask again on an agent's latest turn
/// while it rests; edit your latest message.
pub fn said(app: &App, channel: &Channel, blocks: &[Block<'_>]) -> Vec<Option<Said>> {
    let threads = app.core.threads(channel.id);
    let last_turn = blocks.iter().rposition(|b| matches!(b, Block::Turn { author: Author::Agent(_), .. }));
    let words = |m: &Message| match &m.body {
        MessageBody::Agent { text } | MessageBody::User { text, .. } => Some(text.clone()),
        _ => None,
    };
    blocks
        .iter()
        .enumerate()
        .map(|(i, block)| match block {
            Block::Mine(message) => {
                let text = words(message).filter(|t| !t.trim().is_empty())?;
                let edit = Some(text.clone());
                let thread = Some(app.thread_item(channel, &threads, &[message.id], message));
                Some(Said {
                    anchor: message.id,
                    text,
                    retry: None,
                    edit,
                    reply: Some(message.id),
                    last: message.id,
                    thread,
                })
            }
            Block::Turn { author, items, .. } => {
                let first = match items.first()? {
                    Item::Entry(m) => m.id,
                    Item::Steps(steps) => steps.first()?.id,
                };
                let last = match items.last()? {
                    Item::Entry(m) => m.id,
                    Item::Steps(steps) => steps.last()?.id,
                };
                let text: Vec<String> = items
                    .iter()
                    .filter_map(|item| match item {
                        Item::Entry(m) => words(m),
                        Item::Steps(_) => None,
                    })
                    .filter(|t| !t.trim().is_empty())
                    .collect();
                // A reply answers the turn's last words.
                let reply = items.iter().rev().find_map(|item| match item {
                    Item::Entry(m) if words(m).is_some_and(|t| !t.trim().is_empty()) => Some(m.id),
                    _ => None,
                });
                let resting = author.agent().is_some_and(|a| !app.core.status(a, channel.id).is_busy());
                let retry = (Some(i) == last_turn && resting)
                    .then(|| {
                        blocks[..i].iter().rev().find_map(|b| if let Block::Mine(m) = b { words(m) } else { None })
                    })
                    .flatten()
                    .filter(|t| !t.trim().is_empty());
                if text.is_empty() && retry.is_none() {
                    return None;
                }
                // A thread starts from the turn's words, else its first entry.
                let entries = || {
                    items.iter().filter_map(|item| match item {
                        Item::Entry(m) => Some(*m),
                        Item::Steps(_) => None,
                    })
                };
                let parent = entries().find(|m| Some(m.id) == reply).or_else(|| entries().next());
                let thread = parent.map(|parent| app.thread_item(channel, &threads, &ids(block), parent));
                Some(Said { anchor: first, text: text.join("\n\n"), retry, edit: None, reply, last, thread })
            }
            Block::Day(_) | Block::Event(_) | Block::Reports(_) => None,
        })
        .collect()
}

/// What each block in a thread offers: copying and quoting its words. Threads are one level
/// deep, and asking again, editing, replying and forking are the main chat's.
pub fn said_in_thread(app: &App, channel: &Channel, blocks: &[Block<'_>]) -> Vec<Option<Said>> {
    said(app, channel, blocks)
        .into_iter()
        .map(|said| {
            let said = said?;
            (!said.text.is_empty()).then_some(Said { retry: None, edit: None, reply: None, thread: None, ..said })
        })
        .collect()
}

/// A message with its actions: shown while the pointer is over it, and on a right-click.
fn actionable(app: &App, said: Said, drawn: El, k: &Kit) -> El {
    let anchor = said.anchor;
    let shown = app.hovered == Some(anchor)
        || app.menu.as_ref().and_then(|m| m.said()).is_some_and(|said| said.anchor == anchor);
    let menu_said = said.clone();
    let mut out = col()
        .key(format!("said-{}", anchor.0))
        .w_full()
        .child(drawn)
        .on_hover_change(move |s: &mut App, inside, _| s.hover(anchor, inside))
        .on_secondary_press(move |s: &mut App, at, _| s.open_menu(menu_said.clone(), at));
    if shown {
        out = out.child(actions(app, &said, k).pin(None, Some(-14.0), Some(0.0), None));
    }
    out
}

/// Copy, ask again, quote, edit: small buttons in a raised strip.
fn actions(app: &App, said: &Said, k: &Kit) -> El {
    let anchor = said.anchor;
    let copy_key = format!("copy-{}", anchor.0);
    let copied = app.copied.as_deref() == Some(copy_key.as_str());
    let button = |glyph: &'static rune::Icon, label: String| {
        IconButton::new(glyph).variant(IconButtonVariant::GhostMuted).label(label.clone()).help(label)
    };
    let text = said.text.clone();
    let mut bar = super::style::lift(row())
        .key(format!("actions-{}", anchor.0))
        .gap(2.0)
        .padding(2.0)
        .radius(8.0)
        .fill(k.c.surface_raised)
        .border(1.0, k.c.border_weak);
    if !text.is_empty() {
        let key = copy_key.clone();
        bar = bar.child(
            button(if copied { &icons::CHECK } else { &icons::COPY }, if copied { tr("Copied") } else { tr("Copy") })
                .on_press_tx(move |s: &mut App, tx| s.copy(key.clone(), &text, tx))
                .build(k)
                .key(copy_key),
        );
        let quoted = said.text.clone();
        bar = bar.child(
            button(&icons::QUOTE, tr("Quote"))
                .on_press(move |s: &mut App| s.quote(&quoted))
                .build(k)
                .key(format!("quote-{}", anchor.0)),
        );
    }
    if let Some(message) = said.reply {
        bar = bar.child(
            button(&icons::REPLY, tr("Reply"))
                .on_press(move |s: &mut App| s.reply_to(message))
                .build(k)
                .key(format!("reply-{}", anchor.0)),
        );
    }
    if let Some(item) = said.thread.clone() {
        let (label, help) = thread_words(&item);
        let mut thread = IconButton::new(&icons::MESSAGES_SQUARE)
            .variant(IconButtonVariant::GhostMuted)
            .label(label)
            .help(help)
            .disabled(item == ThreadItem::Nobody);
        if item != ThreadItem::Nobody {
            thread = thread.on_press(move |s: &mut App| s.reply_in_thread(item.clone()));
        }
        bar = bar.child(thread.build(k).key(format!("thread-{}", anchor.0)));
    }
    if let Some(again) = said.retry.clone() {
        bar = bar.child(
            button(&icons::ROTATE_CCW, tr("Ask again"))
                .on_press(move |s: &mut App| s.retry(again.clone()))
                .build(k)
                .key(format!("retry-{}", anchor.0)),
        );
    }
    if let Some(mine) = said.edit.clone() {
        bar = bar.child(
            button(&icons::PENCIL, tr("Edit"))
                .on_press(move |s: &mut App| s.begin_edit(anchor, &mine))
                .build(k)
                .key(format!("edit-{}", anchor.0)),
        );
    }
    if app.core.place().can_manage() && said.thread.is_some() {
        let last = said.last;
        bar = bar.child(
            button(&icons::GIT_BRANCH, tr("Fork from here"))
                .on_press(move |s: &mut App| s.fork_from(last))
                .build(k)
                .key(format!("fork-{}", anchor.0)),
        );
    }
    bar
}

/// A message's thread item, in words: its label, and what its tooltip says.
pub fn thread_words(item: &ThreadItem) -> (String, String) {
    match item {
        ThreadItem::Open(_) => (tr("Open thread"), tr("Open thread")),
        ThreadItem::Start { .. } => (tr("Reply in thread"), tr("Reply in thread")),
        ThreadItem::Nobody => (tr("Reply in thread"), tr("Mention an agent to start a thread.")),
    }
}

/// How wide a reply's quote may get: a glance, not the message again.
const QUOTE_WIDTH: f32 = 420.0;

/// What a reply answers, small, above it: who and the start of what they said. Pressing it goes
/// there.
pub fn reply_quote(reply_id: MessageId, reply: &rtveli_core::model::Reply, k: &Kit) -> El {
    let original = reply.message;
    row()
        .key(format!("quote-of-{}", reply_id.0))
        .role("button")
        .label(trf("Go to {name}'s message", &[("name", &reply.author)]))
        .focusable(true)
        .max_w(QUOTE_WIDTH)
        .gap(6.0)
        .px(8.0)
        .py(4.0)
        .center_y()
        .radius(super::style::R_ROW)
        .fill(super::style::subtle(k))
        .border(1.0, k.c.border_weak)
        .child(rune::icon(&icons::REPLY, 12.0).color(k.c.text_faint))
        .child(text(reply.author.clone()).font(k.ty.small_medium).color(k.c.text_muted))
        .child(text(reply.text.clone()).font(k.ty.small).color(k.c.text_faint).truncate().shrink())
        .on_press_tx(move |s: &mut App, tx| s.go_to_original(original, tx))
}

/// The message a search went to stands out until another channel opens.
fn marked(app: &App, message: &Message, view: El, k: &Kit) -> El {
    if app.highlight == Some(message.id) {
        view.fill(k.c.warning.bg).radius(super::style::R_ROW).outline(1.0, 3.0, k.c.warning.fg)
    } else {
        view
    }
}

fn day_line(day: &str, k: &Kit) -> El {
    let rule = || rune::el().h(1.0).grow(1.0).fill(k.c.border_weak);
    row()
        .w_full()
        .gap(12.0)
        .py(4.0)
        .center_y()
        .child(rule())
        .child(text(day.to_string()).font(k.ty.small_medium).color(k.c.text_faint))
        .child(rule())
}

/// A file attached to a message: its kind, name and size.
pub fn attachment_chip(attachment: &Attachment, k: &Kit) -> El {
    let glyph = if attachment.is_image() { &rune_kit::glyphs::FILE_IMAGE } else { &rune_kit::glyphs::FILE };
    row()
        .gap(6.0)
        .pl(8.0)
        .pr(4.0)
        .py(4.0)
        .center_y()
        .radius(8.0)
        .fill(super::style::hovered(k))
        .border(1.0, k.c.border_weak)
        .label(format!("{} ({})", attachment.name, attachment.size_label()))
        .child(rune::icon(glyph, 14.0).color(k.c.text_muted))
        .child(text(attachment.name.clone()).font(k.ty.small_medium).color(k.c.text_base).truncate().max_w(220.0))
        .child(text(attachment.size_label()).font(k.ty.small).color(k.c.text_faint).pr(4.0))
}

/// A message's attachments, as chips.
/// A message's attachments: pictures as pictures, other files as chips. Each opens in its app.
fn attachments(app: &App, message: &Message, k: &Kit) -> Option<El> {
    let files = message.body.attachments();
    if files.is_empty() {
        return None;
    }
    // Chips keep their own height beside a picture.
    let mut out = row().gap(6.0).flex_wrap().items_start();
    for (i, file) in files.iter().enumerate() {
        let opened = file.clone();
        let shown = match app.thumbnail(file) {
            Some(pixels) => el()
                .w(crate::app::THUMBNAIL_WIDTH)
                .h(crate::app::THUMBNAIL_WIDTH * 0.62)
                .radius(10.0)
                .border(1.0, k.c.border_weak)
                .pixels_fit(&pixels, rune::SurfaceFit::Fill)
                .label(format!("{} ({})", file.name, file.size_label()))
                .help(trf("Open {name}", &[("name", &file.name)])),
            None => attachment_chip(file, k).help(trf("Open {name}", &[("name", &file.name)])),
        };
        let button = shown
            .key(format!("attachment-{}-{i}", message.id.0))
            .role("button")
            .focusable(true)
            .cursor(rune::Cursor::Pointer)
            .on_press(move |s: &mut App| s.open_attachment(&opened));
        out = out.child(k.interactive(button));
    }
    Some(out)
}

/// Your message: a bubble on the right, its time under it.
fn mine(app: &App, message: &Message, k: &Kit) -> El {
    let said = message.body.text().unwrap_or_default().to_string();
    let mut out = col().key(format!("message-{}", message.id.0)).w_full().gap(3.0).items_end();
    if let MessageBody::User { reply_to: Some(reply), .. } = &message.body {
        out = out.child(reply_quote(message.id, reply, k));
    }
    let editing = app.editing.as_ref().filter(|(id, _)| *id == message.id);
    if let Some((_, field)) = editing {
        out = out.child(edit_field(field, k));
    }
    // Files alone, with nothing said, need no bubble.
    if !said.is_empty() && editing.is_none() {
        out = out.child(
            col()
                .max_w(BUBBLE_WIDTH)
                .px(14.0)
                .py(9.0)
                .radius(16.0)
                .fill(super::style::bubble(k))
                .child(text(said).font(k.ty.ui).color(k.c.text_base).wrap().selectable(true)),
        );
    }
    if let Some(files) = attachments(app, message, k) {
        out = out.child(row().max_w(BUBBLE_WIDTH).justify_end().child(files));
    }
    let clock = match edited_at(message) {
        Some(at) => text(trf("edited · {time}", &[("time", &time::clock(message.at))]))
            .help(trf("Changed {time}", &[("time", &app.core.local_time(at))])),
        None => text(time::clock(message.at)).help(app.core.local_time(message.at)),
    };
    let clock = clock.key(format!("time-{}", message.id.0)).font(k.ty.small).color(k.c.text_faint);
    match steered_label(app, message, k) {
        Some(label) => out.child(row().gap(4.0).center_y().pr(6.0).child(label).child(clock)),
        None => out.child(clock.pr(6.0)),
    }
}

/// "↳ steered Ada ·" before your message's time, when it went into the work Ada was doing.
fn steered_label(app: &App, message: &Message, k: &Kit) -> Option<El> {
    let MessageBody::User { steered, .. } = &message.body else { return None };
    if steered.is_empty() {
        return None;
    }
    let names: Vec<String> =
        steered.iter().map(|&a| app.core.agent(a).map_or_else(|| tr("an agent"), |a| a.name().to_string())).collect();
    let name = match names.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => trf("{names} and {last}", &[("names", &rest.join(", ")), ("last", last)]),
        None => String::new(),
    };
    let help = trn(
        names.len() as u64,
        "Added to what {name} was doing, without stopping it",
        "Added to what {name} were doing, without stopping it",
        &[("name", &name)],
    );
    let label = trf("steered {name}", &[("name", &name)]);
    Some(
        row()
            .key(format!("steered-{}", message.id.0))
            .gap(3.0)
            .center_y()
            .help(help)
            .child(rune::icon(&icons::CORNER_DOWN_RIGHT, 12.0).color(k.c.info.fg))
            .child(text(format!("{label} \u{b7}")).font(k.ty.small).color(k.c.text_muted)),
    )
}

/// When its writer last changed it, if they did.
fn edited_at(message: &Message) -> Option<Timestamp> {
    match &message.body {
        MessageBody::User { edited, .. } => *edited,
        _ => None,
    }
}

/// Your message's words being changed: a field in the bubble's place, with Save and Cancel.
/// Return saves, Shift+Return starts a new line, Escape lets go.
fn edit_field(field: &rune::TextEdit, k: &Kit) -> El {
    let input = text_input(field, k.ty.ui)
        .key("edit-text")
        .w_full()
        .color(k.c.text_base)
        // Only drawn while a message is being changed; the fallback is never reached.
        .on_edit(|s: &mut App| &mut s.editing.get_or_insert_with(|| (MessageId(0), rune::TextEdit::default())).1)
        .on_input_key(|s: &mut App, key, _| s.edit_key(key))
        .on_submit(|s: &mut App, _| s.save_edit());
    col()
        .key("edit-box")
        .w_full()
        .max_w(BUBBLE_WIDTH)
        .gap(8.0)
        .px(14.0)
        .py(10.0)
        .radius(16.0)
        .fill(super::style::hovered(k))
        .border(1.0, k.c.info.fg)
        .child(input)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .justify_end()
                .child(
                    Button::new(tr("Cancel"))
                        .variant(ButtonVariant::GhostMuted)
                        .on_press(App::cancel_edit)
                        .build(k)
                        .key("edit-cancel"),
                )
                .child(
                    Button::new(tr("Save"))
                        .variant(ButtonVariant::Submit)
                        .on_press(App::save_edit)
                        .build(k)
                        .key("edit-save"),
                ),
        )
        .child(
            text(tr("Agents that already had it hear of the change at their next turn."))
                .font(k.ty.small)
                .color(k.c.text_faint)
                .wrap()
                .w_full(),
        )
}

/// An agent's (or someone else's) entries under their avatar and name.
fn turn(app: &App, channel: &Channel, author: &Author, at: Timestamp, items: &[Item<'_>], k: &Kit) -> El {
    let (face, name) = match author {
        Author::Agent(agent) => (avatar::agent(app, agent.id, 32.0), agent.name.clone()),
        Author::Person(person) => (avatar::person(person.id, &person.name, 32.0, k), person.name.clone()),
        // On a server, the server's own computer: nobody you know.
        Author::User => (avatar::you(32.0, k), tr("Someone at the server")),
        Author::System => (avatar::you(32.0, k), "Rtveli".to_string()),
    };
    let mut head = row()
        .gap(8.0)
        .center_y()
        .child(text(name).font(k.ty.ui_medium).color(k.c.text_base))
        .child(text(time::clock(at)).font(k.ty.small).color(k.c.text_faint).help(app.core.local_time(at)));
    // What the turn spent, once it ended.
    let messages = items.iter().flat_map(|item| match item {
        Item::Entry(message) => std::slice::from_ref(message).to_vec(),
        Item::Steps(steps) => steps.clone(),
    });
    let mut spent: Option<rtveli_core::model::Spend> = None;
    let mut first = None;
    let mut model: Option<String> = None;
    for message in messages {
        first = first.or(Some(message.id));
        if let Some(more) = message.spent {
            spent.get_or_insert_with(Default::default).add(more);
        }
        if message.model.is_some() {
            model.clone_from(&message.model);
        }
    }
    // A turn given a model of its own says which.
    if let (Some(model), Some(first)) = (model, first) {
        head = head.child(
            text(trf("answered by {model}", &[("model", &model)]))
                .key(format!("answered-by-{}", first.0))
                .font(k.ty.small)
                .color(k.c.text_accent)
                .help(tr("A model picked for this message, instead of the agent's own")),
        );
    }
    if let (Some(spent), Some(first)) = (spent, first) {
        head = head.child(
            text(super::spend::turn_label(spent))
                .key(format!("spent-{}", first.0))
                .font(k.ty.small)
                .color(k.c.text_faint)
                .help(tr("What this turn spent")),
        );
    }
    let mut body = col().gap(8.0).grow(1.0).shrink().min_w(0.0).child(head);
    for item in items {
        body = body.child(match item {
            Item::Entry(message) => entry(app, channel, message, k),
            Item::Steps(steps) => steps_view(app, steps, k),
        });
    }
    row().w_full().gap(12.0).child(col().pt(2.0).child(face)).child(body)
}

fn entry(app: &App, channel: &Channel, message: &Message, k: &Kit) -> El {
    let view = entry_body(app, channel, message, k);
    marked(app, message, view, k)
}

fn entry_body(app: &App, channel: &Channel, message: &Message, k: &Kit) -> El {
    let key = format!("message-{}", message.id.0);
    match &message.body {
        MessageBody::Agent { text: said } => {
            col().key(key).w_full().child(agent_text(app, channel, message.id, said, k))
        }
        MessageBody::User { text: said, reply_to, .. } => {
            let mut out = col().key(key).w_full().gap(6.0);
            if let Some(reply) = reply_to {
                out = out.child(reply_quote(message.id, reply, k));
            }
            if !said.is_empty() {
                out = out.child(text(said.clone()).font(k.ty.ui).color(k.c.text_base).wrap().w_full().selectable(true));
            }
            if let Some(at) = edited_at(message) {
                out = out.child(
                    text(tr("edited"))
                        .key(format!("edited-{}", message.id.0))
                        .font(k.ty.small)
                        .color(k.c.text_faint)
                        .help(trf("Changed {time}", &[("time", &app.core.local_time(at))])),
                );
            }
            match attachments(app, message, k) {
                Some(files) => out.child(files),
                None => out,
            }
        }
        MessageBody::Thought { text: thought } => thought_view(app, channel, message.id, thought, k).key(key),
        MessageBody::Notice { text: note } => {
            text(note.clone()).key(key).font(k.ty.small).color(k.c.text_muted).wrap().w_full()
        }
        // Reports draw as their own block (`Block::Reports`); this is the same line, in case.
        MessageBody::ThreadReport { title, summary, outcome, .. } => {
            let line = super::thread::report_line(message.author.name(), title, summary, *outcome);
            text(line).key(key).font(k.ty.small).color(k.c.text_muted).wrap().w_full()
        }
        MessageBody::Error { text: error } => text(error.clone())
            .key(key)
            .font(k.ty.small)
            .color(k.c.danger.fg)
            .wrap()
            .w_full()
            .px(10.0)
            .py(6.0)
            .radius(super::style::R_ROW)
            .fill(k.c.danger.bg)
            .selectable(true),
        MessageBody::Checkpoint { commit, files, insertions, deletions } => {
            checkpoint(app, message, commit, (*files, *insertions, *deletions), k).key(key)
        }
        // Grouped elsewhere; drawn alone if they turn up here.
        MessageBody::Tool(_) => steps_view(app, &[message], k),
        MessageBody::Handoff { .. } | MessageBody::WorkflowStep { .. } | MessageBody::Approval { .. } => {
            event(app, message, k)
        }
        MessageBody::Question { text: question, options, answer } => {
            question_card(app, (channel.id, message.author.agent()), message.id, question, options, answer.as_ref(), k)
                .key(key)
        }
        MessageBody::SecretAsk { name, why, answer, .. } => super::secret_ask::card(
            app,
            channel.id,
            message.id,
            message.author.agent(),
            (name, why),
            answer.as_ref(),
            k,
        )
        .key(key),
        MessageBody::Plan { .. } => plan_card(app, channel.id, message, k).key(key),
        MessageBody::Attempts { .. } => attempts_card(app, channel.id, message, k).key(key),
    }
}

/// How long an attempt's answer shows on its card; all of it is in the chat above.
const ATTEMPT_ANSWER: usize = 600;

/// One request, several agents' goes at it, side by side: each one's answer, what it changed and
/// spent. Once they're all done, keep one (and merge it, for an agent on a branch of its own).
fn attempts_card(app: &App, channel: rtveli_core::model::ChannelId, message: &Message, k: &Kit) -> El {
    use rtveli_core::model::AttemptStatus;
    let MessageBody::Attempts { text: asked, attempts, kept, by } = &message.body else { return col() };
    let id = message.id;
    let running = attempts.iter().any(|a| a.status == AttemptStatus::Running);
    let choosing = kept.is_none() && !running && app.core.place().can_manage();
    let head = match (kept, by) {
        (Some(k), Some(by)) => {
            let name = attempts.iter().find(|a| a.agent.id == *k).map(|a| a.agent.name.clone()).unwrap_or_default();
            trf("{by} kept {name}'s", &[("by", by), ("name", &name)])
        }
        _ if running => tr("Each is trying on its own"),
        _ => tr("Keep the one you like best"),
    };
    let mut columns = row().w_full().gap(10.0).items_start();
    for attempt in attempts {
        let agent = attempt.agent.id;
        let is_kept = *kept == Some(agent);
        let (word, color) = match attempt.status {
            AttemptStatus::Running => (tr("working"), k.c.info.fg),
            AttemptStatus::Done if is_kept => (tr("kept"), k.c.success.fg),
            AttemptStatus::Done => (tr("done"), k.c.text_muted),
            AttemptStatus::Failed => (tr("stopped"), k.c.danger.fg),
        };
        let mut column = col()
            .key(format!("attempt-{}-{}", id.0, agent.0))
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(8.0)
            .padding(12.0)
            .radius(super::style::R_ROW)
            .fill(k.c.bg_base)
            .border(1.0, if is_kept { k.c.success.fg } else { k.c.border_weak })
            .child(
                row()
                    .gap(6.0)
                    .center_y()
                    .child(avatar::agent(app, agent, 20.0))
                    .child(text(attempt.agent.name.clone()).font(k.ty.small_medium).color(k.c.text_base))
                    .child(spacer())
                    .child(text(word).font(k.ty.small).color(color)),
            );
        let answer = match &attempt.answer {
            Some(answer) => {
                let mut short: String = answer.chars().take(ATTEMPT_ANSWER).collect();
                if answer.chars().count() > ATTEMPT_ANSWER {
                    short.push('…');
                }
                Markdown::new(short).style(super::markdown_style(k)).selectable(true).build(k)
            }
            None if attempt.status == AttemptStatus::Running => {
                rune_kit::Spinner::new().size(12.0).color(k.c.info.fg).build(k)
            }
            None => text(tr("No answer")).font(k.ty.small).color(k.c.text_faint),
        };
        column = column.child(answer);
        let mut facts = row().gap(8.0).flex_wrap();
        if let Some(c) = attempt.changes {
            facts = facts
                .child(
                    text(trn(u64::from(c.files), "{n} file", "{n} files", &[])).font(k.ty.small).color(k.c.text_faint),
                )
                .child(text(format!("+{}", c.insertions)).font(k.ty.small).color(k.c.success.fg))
                .child(text(format!("\u{2212}{}", c.deletions)).font(k.ty.small).color(k.c.danger.fg));
        }
        if let Some(spent) = attempt.spent {
            facts = facts.child(text(super::spend::turn_label(spent)).font(k.ty.small).color(k.c.text_faint));
        }
        column = column.child(facts);
        if choosing && attempt.status == AttemptStatus::Done {
            let mut keep = row().gap(6.0).flex_wrap().child(
                Button::new(tr("Keep this one"))
                    .variant(ButtonVariant::Submit)
                    .on_press(move |s: &mut App| s.keep_attempt(channel, id, agent, false))
                    .build(k)
                    .key(format!("attempt-{}-{}-keep", id.0, agent.0)),
            );
            if app.core.branch_of(agent).is_some() {
                keep = keep.child(
                    Button::new(tr("Keep and merge"))
                        .variant(ButtonVariant::Neutral)
                        .on_press(move |s: &mut App| s.keep_attempt(channel, id, agent, true))
                        .build(k)
                        .key(format!("attempt-{}-{}-merge", id.0, agent.0)),
                );
            }
            column = column.child(keep);
        }
        columns = columns.child(column);
    }
    let card = col()
        .w_full()
        .gap(10.0)
        .padding(super::style::M)
        .radius(super::style::R_CARD)
        .fill(super::style::subtle(k))
        .border(1.0, if choosing { k.c.warning.border } else { k.c.border_weak })
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(rune::icon(&super::icons::USERS, 14.0).color(k.c.text_muted))
                .child(text(tr("Asked of several")).font(k.ty.small_medium).color(k.c.text_base))
                .child(text(head).key(format!("attempts-{}-state", id.0)).font(k.ty.small).color(k.c.text_muted)),
        )
        .child(text(asked.clone()).font(k.ty.small).color(k.c.text_muted).wrap().w_full())
        .child(columns);
    row().w_full().child(card)
}

/// An agent's plan: what it does and its steps, each with how far it got. While it waits, it can
/// be approved, changed (a field says what to change) or discarded.
fn plan_card(app: &App, channel: rtveli_core::model::ChannelId, message: &Message, k: &Kit) -> El {
    use rtveli_core::model::{PlanState, StepStatus};
    let MessageBody::Plan { text: summary, steps, state, by } = &message.body else { return col() };
    let (id, state) = (message.id, *state);
    let waiting = state == PlanState::Proposed;
    let by = by.as_deref().unwrap_or_default();
    let (word, color) = match state {
        PlanState::Proposed => (tr("Waiting for your approval"), k.c.warning.fg),
        PlanState::Approved => (trf("Approved by {name}", &[("name", by)]), k.c.info.fg),
        PlanState::Revised => (trf("{name} asked for changes", &[("name", by)]), k.c.text_muted),
        PlanState::Discarded => (trf("Discarded by {name}", &[("name", by)]), k.c.text_muted),
        PlanState::Done => (tr("Carried out"), k.c.success.fg),
        PlanState::Stopped => (tr("Stopped before it was done"), k.c.danger.fg),
    };
    let done = steps.iter().filter(|s| s.status == StepStatus::Done).count();
    let mut head = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(rune::icon(&super::icons::LIST_TODO, 14.0).color(color))
        .child(text(tr("Plan")).font(k.ty.small_medium).color(k.c.text_base))
        .child(text(word).key(format!("plan-{}-state", id.0)).font(k.ty.small).color(color))
        .child(spacer());
    if !steps.is_empty() && !waiting {
        head = head.child(
            text(trf("{done} of {total} done", &[("done", &done.to_string()), ("total", &steps.len().to_string())]))
                .font(k.ty.small)
                .color(k.c.text_faint),
        );
    }
    let mut card = col()
        .w_full()
        .gap(10.0)
        .padding(super::style::M)
        .radius(super::style::R_CARD)
        .fill(super::style::subtle(k))
        .border(1.0, if waiting { k.c.warning.border } else { k.c.border_weak })
        .child(head)
        .child(agent_words(app, &format!("plan-{}-code", id.0), summary, false, k));
    if !steps.is_empty() {
        let mut list = col().w_full().gap(6.0);
        for (i, step) in steps.iter().enumerate() {
            let mark: El = match step.status {
                StepStatus::Done => rune::icon(&super::icons::CHECK, 13.0).color(k.c.success.fg),
                StepStatus::Running => rune_kit::Spinner::new().size(11.0).color(k.c.info.fg).build(k),
                StepStatus::Pending => text(format!("{}.", i + 1)).font(k.ty.small).color(k.c.text_faint),
            };
            list = list.child(
                row()
                    .key(format!("plan-{}-step-{i}", id.0))
                    .w_full()
                    .gap(8.0)
                    .child(row().size(18.0, 18.0).center().child(mark))
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .child(Markdown::new(step.text.clone()).style(super::markdown_style(k)).build(k)),
                    ),
            );
        }
        card = card.child(list);
    }
    if !waiting {
        return row().w_full().child(card);
    }
    if let Some(agent) = message.author.agent().filter(|&a| !app.may_ask(a)) {
        let name = app.core.agent(agent).map(|a| a.name().to_string()).unwrap_or_default();
        return row().w_full().child(card.child(super::style::owners_only(
            format!("plan-{}-owners-only", id.0),
            &name,
            k,
        )));
    }
    let changing = app.changing_plan == Some(id);
    let mut buttons = row()
        .gap(8.0)
        .flex_wrap()
        .child(
            Button::new(tr("Approve"))
                .variant(ButtonVariant::Submit)
                .on_press(move |s: &mut App| s.answer_plan(channel, id, true))
                .build(k)
                .key(format!("plan-{}-approve", id.0)),
        )
        .child(
            Button::new(tr("Change…"))
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut App| s.toggle_plan_changes(id))
                .build(k)
                .key(format!("plan-{}-change", id.0)),
        )
        .child(
            Button::new(tr("Discard"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut App| s.answer_plan(channel, id, false))
                .build(k)
                .key(format!("plan-{}-discard", id.0)),
        );
    if changing {
        let note = app.answers.get(&id).cloned().unwrap_or_default();
        let field = rune_kit::TextInput::new(&note)
            .placeholder(tr("What to change"))
            .width(None)
            .on_edit(move |s: &mut App| s.answers.entry(id).or_default())
            .on_submit(move |s: &mut App, _| s.send_plan_changes(channel, id))
            .build(k)
            .key(format!("plan-{}-note", id.0));
        buttons = row().w_full().gap(8.0).center_y().child(row().grow(1.0).shrink().child(field)).child(
            Button::new(tr("Send changes"))
                .variant(ButtonVariant::Submit)
                .on_press(move |s: &mut App| s.send_plan_changes(channel, id))
                .build(k)
                .key(format!("plan-{}-send", id.0)),
        );
    }
    row().w_full().child(card.child(buttons))
}

/// An agent's question for the people here: the answers it offered, a field for any other, and
/// once answered, who said what.
fn question_card(
    app: &App,
    (channel, asker): (rtveli_core::model::ChannelId, Option<AgentId>),
    id: MessageId,
    question: &str,
    options: &[String],
    answer: Option<&rtveli_core::model::Answer>,
    k: &Kit,
) -> El {
    let waiting = answer.is_none();
    let mut card = col()
        .w_full()
        .gap(10.0)
        .padding(super::style::M)
        .radius(super::style::R_CARD)
        .fill(super::style::subtle(k))
        .border(1.0, if waiting { k.c.warning.border } else { k.c.border_weak })
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(rune::icon(&super::icons::CIRCLE_ALERT, 13.0).color(if waiting {
                    k.c.warning.fg
                } else {
                    k.c.text_muted
                }))
                .child(
                    text(if waiting { tr("Asks you") } else { tr("Asked") })
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted),
                ),
        )
        .child(agent_words(app, &format!("question-{}-code", id.0), question, false, k));
    let Some(answer) = answer else {
        if let Some(agent) = asker.filter(|&a| !app.may_ask(a)) {
            let name = app.core.agent(agent).map(|a| a.name().to_string()).unwrap_or_default();
            return card.child(super::style::owners_only(format!("question-{}-owners-only", id.0), &name, k));
        }
        if !options.is_empty() {
            let mut picks = row().gap(8.0).flex_wrap();
            for (i, option) in options.iter().enumerate() {
                let picked = option.clone();
                picks = picks.child(
                    Button::new(option.clone())
                        .variant(ButtonVariant::Neutral)
                        .on_press(move |s: &mut App| s.answer_question(channel, id, Some(picked.clone())))
                        .build(k)
                        .key(format!("question-{}-option-{i}", id.0)),
                );
            }
            card = card.child(picks);
        }
        let draft = app.answers.get(&id).cloned().unwrap_or_default();
        let field = rune_kit::TextInput::new(&draft)
            .placeholder(if options.is_empty() { tr("Your answer") } else { tr("Or write your own") })
            .width(None)
            .on_edit(move |s: &mut App| s.answers.entry(id).or_default())
            .on_submit(move |s: &mut App, _| s.answer_question(channel, id, None))
            .build(k)
            .key(format!("question-{}-text", id.0));
        return card.child(
            row().w_full().gap(8.0).center_y().child(row().grow(1.0).shrink().child(field)).child(
                Button::new(tr("Answer"))
                    .variant(ButtonVariant::Submit)
                    .on_press(move |s: &mut App| s.answer_question(channel, id, None))
                    .build(k)
                    .key(format!("question-{}-answer", id.0)),
            ),
        );
    };
    card.child(
        row()
            .key(format!("question-{}-answered", id.0))
            .gap(6.0)
            .child(text(trf("{name} answered:", &[("name", &answer.by)])).font(k.ty.small_medium).color(k.c.success.fg))
            .child(text(answer.text.clone()).font(k.ty.small).color(k.c.text_base).wrap().grow(1.0).shrink()),
    )
}

/// A turn's changes saved on the agent's branch, with a way back to them. Restoring asks first:
/// what came after goes.
fn checkpoint(app: &App, message: &Message, commit: &str, (files, plus, minus): (u32, u32, u32), k: &Kit) -> El {
    let short: String = commit.chars().take(7).collect();
    let mut line = row()
        .w_full()
        .min_h(28.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(super::style::R_ROW)
        .fill(super::style::subtle(k))
        .border(1.0, k.c.border_weak)
        .child(rune::icon(&rune_kit::glyphs::CHECK_SMALL, 14.0).color(k.c.success.fg))
        .child(text(trf("Checkpoint {commit}", &[("commit", &short)])).font(k.ty.small_medium).color(k.c.text_muted))
        .child(text(trn(u64::from(files), "{n} file", "{n} files", &[])).font(k.ty.small).color(k.c.text_faint))
        .child(text(format!("+{plus}")).font(k.ty.small).color(k.c.success.fg))
        .child(text(format!("\u{2212}{minus}")).font(k.ty.small).color(k.c.danger.fg))
        .child(spacer());
    let Some(agent) = message.author.agent() else { return line };
    if !app.core.place().can_manage() || app.core.branch_of(agent).is_none() {
        return line;
    }
    let id = message.id;
    let commit = commit.to_string();
    if app.confirm_restore == Some(id) {
        line = line
            .child(text(tr("Later changes on this branch go.")).font(k.ty.small).color(k.c.warning.fg))
            .child(
                Button::new(tr("Cancel"))
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(|s: &mut App| s.confirm_restore = None)
                    .build(k)
                    .key(format!("restore-cancel-{}", id.0)),
            )
            .child(
                Button::new(tr("Restore"))
                    .variant(ButtonVariant::Danger)
                    .on_press(move |s: &mut App| s.restore_checkpoint(id, agent, commit.clone()))
                    .build(k)
                    .key(format!("restore-yes-{}", id.0)),
            );
    } else {
        line = line.child(
            Button::new(tr("Restore to here"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut App| s.restore_checkpoint(id, agent, commit.clone()))
                .build(k)
                .key(format!("restore-{}", id.0)),
        );
    }
    line
}

/// Whether a group of steps shows each step: while any runs, unless the person said otherwise.
pub fn steps_open(app: &App, steps: &[&Message]) -> bool {
    let running = steps.iter().any(|m| {
        matches!(&m.body, MessageBody::Tool(call) if matches!(call.status, ToolStatus::Pending | ToolStatus::InProgress))
    });
    let toggled = steps.first().is_some_and(|m| app.toggled.contains(&m.id));
    running != toggled
}

/// An agent's tool calls: one line each when there's one or the group is open, else a summary
/// line. File edits always show their diffs: they are the work.
fn steps_view(app: &App, steps: &[&Message], k: &Kit) -> El {
    let calls: Vec<(&Message, &ToolCall)> = steps
        .iter()
        .filter_map(|m| match &m.body {
            MessageBody::Tool(call) => Some((*m, call)),
            _ => None,
        })
        .collect();
    let Some(&(first, _)) = calls.first() else { return col() };
    let folder = first.author.agent().and_then(|a| app.core.agent(a)).map(|a| a.spec.folder.as_path());
    let mut out = col().key(format!("steps-{}", first.id.0)).w_full().gap(4.0);
    let open = calls.len() == 1 || steps_open(app, steps);
    if calls.len() > 1 {
        out = out.child(summary(first.id, &calls, open, k));
    }
    for (message, call) in &calls {
        if open {
            out = out.child(step(app, message, call, calls.len() > 1, k));
        }
        for (i, edit) in call.edits.iter().enumerate() {
            out = out.child(diff::view(app, message.id, i, edit, folder, k));
        }
    }
    out
}

/// Whether a step shows its input and output: a failed one does, unless the person said
/// otherwise; others don't, unless they did.
pub fn step_open(app: &App, message: &Message, call: &ToolCall) -> bool {
    let has = call.input.is_some() || call.output.is_some();
    has && ((call.status == ToolStatus::Failed) != app.steps_toggled.contains(&message.id))
}

/// "▸ 4 steps · Run `cargo test`" with how it went; pressing it opens or closes the group.
fn summary(first: MessageId, calls: &[(&Message, &ToolCall)], open: bool, k: &Kit) -> El {
    let failed = calls.iter().filter(|(_, c)| c.status == ToolStatus::Failed).count();
    let running = calls.iter().any(|(_, c)| matches!(c.status, ToolStatus::Pending | ToolStatus::InProgress));
    let last = calls.last().map(|(_, c)| tool_title(c)).unwrap_or_default();
    let (state, color) = if running {
        (tr("running"), k.c.info.fg)
    } else if failed > 0 {
        (trn(failed as u64, "{n} failed", "{n} failed", &[]), k.c.danger.fg)
    } else {
        (tr("done"), k.c.text_faint)
    };
    let count = trn(calls.len() as u64, "{n} step", "{n} steps", &[]);
    let mark = if running {
        status_mark(ToolStatus::InProgress, k)
    } else if failed > 0 {
        status_mark(ToolStatus::Failed, k)
    } else {
        status_mark(ToolStatus::Completed, k)
    };
    let line = block_row(k)
        .key(format!("steps-toggle-{}", first.0))
        .role("button")
        .label(count.clone())
        .focusable(true)
        .expanded(open)
        .child(super::style::chevron(open, k))
        .child(text(count).font(k.ty.small_medium).color(k.c.text_base))
        .child(text(last).font(k.ty.mono).color(k.c.text_faint).truncate().shrink())
        .child(spacer())
        .child(text(state).font(k.ty.small).color(color))
        .child(mark)
        .on_press(move |s: &mut App| s.toggle_steps(first));
    k.interactive(line)
}

/// A one-line block in an agent's turn (a group of steps, a step): its corners, fill and edge are
/// the same as a diff's and a card's in the turn, so they read as one set.
fn block_row(k: &Kit) -> El {
    row()
        .w_full()
        .h(super::style::ROW)
        .px(10.0)
        .gap(super::style::S)
        .center_y()
        .radius(super::style::R_ROW)
        .fill(super::style::subtle(k))
        .border(1.0, k.c.border_weak)
}

/// How a step went, as a mark that doesn't need its colour to be read: a check, a cross, a
/// spinner while it runs, a ring while it waits.
fn status_mark(status: ToolStatus, k: &Kit) -> El {
    match status {
        ToolStatus::Completed => rune::icon(&icons::CHECK, 14.0).color(k.c.success.fg),
        ToolStatus::Failed => rune::icon(&icons::X, 14.0).color(k.c.danger.fg),
        ToolStatus::InProgress => rune_kit::Spinner::new().size(12.0).color(k.c.info.fg).build(k),
        ToolStatus::Pending => {
            row().size(14.0, 14.0).center().child(el().size(8.0, 8.0).radius(4.0).border(1.5, k.c.text_faint))
        }
    }
}

fn step(app: &App, message: &Message, call: &ToolCall, indented: bool, k: &Kit) -> El {
    let id = message.id;
    let opens = call.input.is_some() || call.output.is_some();
    let open = step_open(app, message, call);
    // A step in an open group sits under the group's line, without a box of its own.
    let line = if indented {
        row()
            .w_full()
            .h(super::style::ROW)
            .pl(30.0)
            .pr(10.0)
            .gap(super::style::S)
            .center_y()
            .radius(super::style::R_ROW)
    } else {
        block_row(k)
    };
    let mut line = line
        .key(format!("step-{}", id.0))
        .child(status_mark(call.status, k))
        .child(text(tool_title(call)).font(k.ty.mono).color(k.c.text_base).truncate().shrink())
        .child(spacer())
        .child(text(status_word(call.status)).font(k.ty.small).color(k.c.text_muted));
    if opens {
        line = k.interactive(
            line.role("button")
                .label(trf("{name} details", &[("name", &tool_title(call))]))
                .focusable(true)
                .expanded(open)
                .child(super::style::chevron(open, k))
                .on_press(move |s: &mut App| s.toggle_step(id)),
        );
    }
    let mut out = col().key(format!("message-{}", id.0)).w_full().gap(2.0).child(line);
    if open {
        out = out.child(step_details(id, call, indented, k));
    }
    out
}

/// What a step was given and what it printed, in a terminal-like box that scrolls when long.
fn step_details(id: MessageId, call: &ToolCall, indented: bool, k: &Kit) -> El {
    let mut body = col().w_full().gap(6.0);
    if let Some(input) = &call.input {
        body = body.child(
            text(format!("$ {input}"))
                .key(format!("step-input-{}", id.0))
                .font(k.ty.mono)
                .color(k.c.text_base)
                .wrap()
                .w_full()
                .selectable(true),
        );
    }
    if let Some(output) = &call.output {
        let ink = if call.status == ToolStatus::Failed { k.c.danger.fg } else { k.c.text_muted };
        body = body.child(
            text(output.clone())
                .key(format!("step-output-{}", id.0))
                .font(k.ty.mono)
                .color(ink)
                .wrap()
                .w_full()
                .selectable(true),
        );
    }
    col().w_full().pl(if indented { 20.0 } else { 0.0 }).child(
        col()
            .w_full()
            .max_h(240.0)
            .radius(super::style::R_ROW)
            .fill(super::style::subtle(k))
            .border(1.0, k.c.border_weak)
            // The padding goes inside what scrolls, or its bottom is cut off.
            .child(col().w_full().px(12.0).py(10.0).child(body))
            .scroll(ScrollSpec { stick_bottom: true })
            .scroll_bar(k),
    )
}

/// An agent's words: markdown whose links open (agents' names open their chats) and whose code
/// blocks have Copy.
fn agent_text(app: &App, channel: &Channel, id: MessageId, said: &str, k: &Kit) -> El {
    agent_words(app, &format!("code-{}", id.0), said, app.core.is_streaming(channel.id, id), k)
}

/// The room a diagram leaves at each side for its Copy button in the corner: the button and its
/// inset.
const DIAGRAM_BUTTON_ROOM: f32 = 36.0;

/// An agent's words as markdown, wherever they show: its code blocks' and diagrams' buttons are
/// keyed `{code_key}-{n}-copy`, and a diagram itself `{code_key}-{n}-diagram`. A diagram that
/// can't be drawn shows as its code, and maths shows typeset once it is ready.
pub fn agent_words(app: &App, code_key: &str, said: &str, streaming: bool, k: &Kit) -> El {
    let agents: Vec<(String, AgentId)> = app.core.agents().iter().map(|a| (a.name().to_string(), a.id)).collect();
    let copied = app.copied.clone();
    // The same kit, for building the code blocks' buttons later.
    let kit = super::window_kit(app, k.dark);
    let code_key = code_key.to_string();
    let diagram_copied = copied.clone();
    let diagram_key = code_key.clone();
    let layout_key = code_key.clone();
    // A diagram is laid out for a width it's given, not the one it gets: give it the room these
    // words had last time, so it fits the column (a pane, a side answer) instead of losing its sides,
    // less a margin each side for its Copy button, which sits in a corner and would cover it.
    let has_diagram = said.contains("mermaid");
    let mut style = super::markdown_style(k);
    if let Some(&width) = app.diagram_widths.get(&code_key).filter(|_| has_diagram) {
        style = style.diagram_max_width(width - 2.0 * DIAGRAM_BUTTON_ROOM);
    }
    let words = Markdown::new(link_addresses(&link_mentions(said, &agents)))
        .style(style)
        .streaming(streaming)
        .selectable(true)
        .on_link_tx(|s: &mut App, url, tx| s.open_link(url, tx))
        .diagram_frame(move |card, diagram| {
            let key = format!("{diagram_key}-{}", diagram.index);
            let done = diagram_copied.as_deref() == Some(key.as_str());
            let source = diagram.source.to_string();
            let copy_key = key.clone();
            let copy = IconButton::new(if done { &icons::CHECK } else { &icons::COPY })
                .variant(IconButtonVariant::GhostMuted)
                .label(if done { tr("Copied") } else { tr("Copy diagram source") })
                .help(if done { tr("Copied") } else { tr("Copy diagram source") })
                .on_press_tx(move |s: &mut App, tx| s.copy(copy_key.clone(), &source, tx));
            el().key(format!("{key}-diagram"))
                .w_full()
                .child(card)
                .child(copy.build(kit).key(format!("{key}-copy")).pin(None, Some(4.0), Some(4.0), None))
        })
        .code_frame(move |frame, code| {
            let key = format!("{code_key}-{}", code.index);
            let done = copied.as_deref() == Some(key.as_str());
            let source = code.source.to_string();
            // A dev server's address in what it printed opens beside the chat.
            let open = local_address_in(&source).map(|url| {
                let shown =
                    url.split_once("://").map_or(url.as_str(), |(_, rest)| rest).trim_end_matches('/').to_string();
                Button::new(trf("Open {address}", &[("address", &shown)]))
                    .variant(ButtonVariant::GhostMuted)
                    .icon(&icons::GLOBE)
                    .on_press_tx(move |s: &mut App, tx| s.open_link(&url, tx))
                    .build(kit)
                    .key(format!("{key}-open"))
            });
            let copy_key = key.clone();
            let copy = IconButton::new(if done { &icons::CHECK } else { &icons::COPY })
                .variant(IconButtonVariant::GhostMuted)
                .label(if done { tr("Copied") } else { tr("Copy code") })
                .help(if done { tr("Copied") } else { tr("Copy code") })
                .on_press_tx(move |s: &mut App, tx| s.copy(copy_key.clone(), &source, tx));
            let block = el().w_full().child(frame).child(copy.build(kit).key(format!("{key}-copy")).pin(
                None,
                Some(4.0),
                Some(4.0),
                None,
            ));
            // Under the block, where it covers nothing it printed.
            col().w_full().gap(2.0).child(block).children(open.map(|open| row().w_full().child(open)))
        })
        .build(k);
    if !has_diagram {
        return words;
    }
    col().w_full().child(words).on_layout_tx(move |s: &mut App, [_, _, width, _], tx| {
        if !s.diagram_resized(&layout_key, width) {
            tx.live_only();
        }
    })
}

/// In-line code that is only a web address (`` `http://localhost:5173` ``, `` `localhost:3000` ``)
/// as a link to it, still drawn as code. Code blocks stay as written.
pub fn link_addresses(text: &str) -> String {
    if !text.contains('`') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut fenced = false;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            out.push_str(line);
            continue;
        }
        if fenced {
            out.push_str(line);
            continue;
        }
        let parts: Vec<&str> = line.split('`').collect();
        for (i, part) in parts.iter().enumerate() {
            if i % 2 == 0 {
                out.push_str(part);
            } else if i + 1 == parts.len() {
                // A backtick with no partner is just a backtick.
                out.push('`');
                out.push_str(part);
            } else if let Some(url) = code_address(part) {
                out.push_str(&format!("[`{part}`]({url})"));
            } else {
                out.push('`');
                out.push_str(part);
                out.push('`');
            }
        }
    }
    out
}

/// What a piece of code means as a web address: one with its scheme, or this computer's with a
/// port or a path (`localhost:5173`, `127.0.0.1:8000/api`, `0.0.0.0:3000`). A file name
/// (`Cargo.toml`) or a bare `localhost` isn't.
pub fn code_address(code: &str) -> Option<String> {
    let code = code.trim();
    if code.is_empty() || code.contains(char::is_whitespace) || code.contains(['<', '>', '"', '\'', '(', ')']) {
        return None;
    }
    if let Some(rest) = code.strip_prefix("http://").or_else(|| code.strip_prefix("https://")) {
        return (!rest.is_empty()).then(|| code.replace("://0.0.0.0", "://localhost"));
    }
    let host = code.split(['/', '?', '#']).next().unwrap_or(code);
    let name = host.rsplit_once(':').map_or(host, |(name, port)| {
        if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) { name } else { host }
    });
    let here = match name {
        "localhost" | "127.0.0.1" | "[::1]" => name,
        "0.0.0.0" => "localhost",
        _ => return None,
    };
    // Without a scheme, a port or a path says it's an address: a bare `localhost` is a word.
    let rest = &code[name.len()..];
    (!rest.is_empty()).then(|| format!("http://{here}{rest}"))
}

/// The first address of this computer in a block of code, such as a dev server's
/// `Local: http://localhost:5173/`.
pub fn local_address_in(code: &str) -> Option<String> {
    code.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '(' | ')' | '<' | '>' | '`' | ','))
        .map(|word| word.trim_end_matches(['.', ';']))
        .filter_map(code_address)
        .find(|url| {
            let host = url.split_once("://").map_or("", |(_, rest)| rest);
            ["localhost", "127.0.0.1", "[::1]"]
                .iter()
                .any(|h| host.strip_prefix(h).is_some_and(|after| after.is_empty() || after.starts_with([':', '/'])))
        })
}

/// `@Name` outside code as a link to that agent's chat.
pub fn link_mentions(text: &str, agents: &[(String, AgentId)]) -> String {
    if agents.is_empty() || !text.contains('@') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut fenced = false;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            out.push_str(line);
            continue;
        }
        if fenced {
            out.push_str(line);
            continue;
        }
        // Outside inline code only: between backticks stays as written.
        for (i, part) in line.split('`').enumerate() {
            if i > 0 {
                out.push('`');
            }
            if i % 2 == 1 {
                out.push_str(part);
            } else {
                out.push_str(&link_names(part, agents));
            }
        }
    }
    out
}

fn link_names(part: &str, agents: &[(String, AgentId)]) -> String {
    let mut out = String::with_capacity(part.len());
    let mut rest = part;
    while let Some(at) = rest.find('@') {
        let before = rest[..at].chars().next_back();
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let found =
            agents.iter().filter(|(name, _)| after.starts_with(name.as_str())).max_by_key(|(name, _)| name.len());
        let starts_word = before.is_none_or(|c| !c.is_alphanumeric() && c != '[');
        match found {
            Some((name, id))
                if starts_word
                    && after[name.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric() && c != '_') =>
            {
                out.push_str(&format!("[@{name}]({AGENT_LINK}{})", id.0));
                rest = &after[name.len()..];
            }
            _ => {
                out.push('@');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// An agent's thinking: open while it arrives, then folded to one line that opens it again.
fn thought_view(app: &App, channel: &Channel, id: MessageId, thought: &str, k: &Kit) -> El {
    let arriving = app.core.is_streaming(channel.id, id);
    let open = arriving != app.thoughts_toggled.contains(&id);
    let head = row()
        .key(format!("thought-{}", id.0))
        .role("button")
        .label(tr("Thinking"))
        .focusable(true)
        .expanded(open)
        .gap(4.0)
        .py(2.0)
        .center_y()
        .child(
            text(if arriving { tr("Thinking") } else { tr("Thought") }).font(k.ty.small_medium).color(k.c.text_faint),
        )
        .child(rune::icon(if open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT }, 12.0).color(k.c.text_faint))
        .on_press(move |s: &mut App| s.toggle_thought(id));
    let mut out = col().w_full().gap(2.0).pl(10.0).child(head);
    if open {
        out = out.child(
            text(thought.to_string()).font(k.ty.small.italic()).color(k.c.text_muted).wrap().w_full().selectable(true),
        );
    }
    out
}

/// Handoffs, workflow steps, approvals and Rtveli's notes: centered, between turns.
fn event(app: &App, message: &Message, k: &Kit) -> El {
    let key = format!("message-{}", message.id.0);
    let by = match &message.author {
        Author::Agent(agent) => agent.name.clone(),
        Author::Person(person) => person.name.clone(),
        Author::User => tr("You"),
        Author::System => "Rtveli".into(),
    };
    match &message.body {
        MessageBody::Handoff { to, task, branch } => handed(
            key,
            row()
                .gap(6.0)
                .center_y()
                .children(message.author.agent().map(|a| avatar::agent(app, a, super::style::FACE_INLINE)))
                .child(
                    text(trf("{name} handed a task to {to}", &[("name", &by), ("to", &to.name)]))
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted),
                )
                .child(avatar::agent(app, to.id, super::style::FACE_INLINE))
                .children(branch.as_ref().map(|branch| {
                    text(trf("with {branch}", &[("branch", branch)])).font(k.ty.mono).color(k.c.text_faint)
                }))
                .child(spacer())
                .child(text(time::clock(message.at)).font(k.ty.small).color(k.c.text_faint)),
            agent_words(app, &format!("task-{}-code", message.id.0), task, false, k),
            k,
        ),
        MessageBody::WorkflowStep { workflow, to, text: step, .. } => handed(
            key,
            row()
                .gap(6.0)
                .center_y()
                .child(rune::icon(&SPARKLE, 12.0).color(k.c.text_muted))
                .child(
                    text(trf("{workflow} asked {name}", &[("workflow", workflow), ("name", &to.name)]))
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted),
                )
                .child(avatar::agent(app, to.id, super::style::FACE_INLINE)),
            agent_words(app, &format!("step-{}-code", message.id.0), step, false, k),
            k,
        ),
        MessageBody::Approval { workflow, run, step, text: question, approved, note } => {
            approval(app, &key, workflow, app.approval_at(*run, *step), question, (*approved, note.as_deref()), k)
        }
        MessageBody::Error { text: error } => {
            centered_line(text(error.clone()).key(key).font(k.ty.small).color(k.c.danger.fg).wrap().selectable(true))
        }
        MessageBody::Attempts { .. } => match app.core.channel(message.channel) {
            Some(channel) => attempts_card(app, channel.id, message, k).key(key),
            None => col(),
        },
        other => centered_line(
            text(other.text().unwrap_or_default().to_string()).key(key).font(k.ty.small).color(k.c.text_muted).wrap(),
        ),
    }
}

/// Work handed to an agent (by another agent, or by a workflow's step): one card, who handed what
/// to whom across its top and the task under it.
fn handed(key: String, head: El, task: El, k: &Kit) -> El {
    col()
        .key(key)
        .w_full()
        .radius(super::style::R_CARD)
        .clip_rounded(super::style::R_CARD)
        .fill(super::style::subtle(k))
        .border(1.0, k.c.border_weak)
        .child(row().w_full().px(super::style::M).py(super::style::S).child(head.w_full()))
        .child(super::separator(k))
        .child(col().w_full().px(super::style::M).py(10.0).child(task))
}

fn centered_line(content: El) -> El {
    row().w_full().justify_center().child(content)
}

/// A workflow's approval step: buttons while it waits, the answer once given.
/// What a rejection asks to change: a field that grows to four lines, Reject and Cancel, in place
/// of Approve and Reject. Return rejects, Shift+Return starts a new line, Escape goes back.
/// `keys` are the field's, Reject's, Cancel's, and the first Reject button's, which takes focus
/// back when the row goes.
pub(super) fn reject_row(app: &App, at: ApprovalAt, keys: [String; 4], k: &Kit) -> El {
    let [note_key, send_key, cancel_key, back_to] = keys;
    let note = app.rejecting.as_ref().filter(|(open, _)| *open == at).map(|(_, note)| note.clone()).unwrap_or_default();
    let field = rune_kit::TextArea::new(&note)
        .placeholder(tr("What should change? (optional)"))
        .label(tr("What should change? (optional)"))
        .width(None)
        .auto_grow(1, 4)
        .on_edit(move |s: &mut App| s.rejecting_note(at))
        .on_submit(move |s: &mut App, _| s.send_rejection(at))
        .on_key(|s: &mut App, key, _| {
            if key.key != rune::Key::Escape {
                return false;
            }
            s.cancel_rejecting();
            true
        })
        .build(k)
        .key(note_key.clone());
    let buttons = row()
        .gap(8.0)
        .child(
            Button::new(tr("Reject"))
                .variant(ButtonVariant::Submit)
                .disabled(app.answering.contains(&at))
                .on_press(move |s: &mut App| s.send_rejection(at))
                .build(k)
                .key(send_key),
        )
        .child(
            Button::new(tr("Cancel"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(App::cancel_rejecting)
                .build(k)
                .key(cancel_key),
        );
    // Keyed apart from the buttons it replaces, so it's seen to go and focus goes back.
    let key = format!("{note_key}-row");
    row()
        .key(key)
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .focus_return(back_to)
        .child(row().grow(1.0).shrink().min_w(200.0).child(field))
        .child(buttons)
}

/// Approve and Reject for a waiting approval, keyed `keys`. Once one is pressed they stay off
/// until the run moves on, so a second press sends nothing.
pub(super) fn approve_buttons(app: &App, at: ApprovalAt, keys: [String; 2], k: &Kit) -> El {
    let [approve, reject] = keys;
    let answered = app.answering.contains(&at);
    row()
        .gap(8.0)
        .child(
            Button::new(tr("Approve"))
                .variant(ButtonVariant::Submit)
                .disabled(answered)
                .on_press(move |s: &mut App| s.answer_approval(at, true, None))
                .build(k)
                .key(approve),
        )
        .child(
            Button::new(tr("Reject"))
                .variant(ButtonVariant::Neutral)
                .disabled(answered)
                .on_press(move |s: &mut App| s.start_rejecting(at))
                .build(k)
                .key(reject),
        )
}

fn approval(
    app: &App,
    key: &str,
    workflow: &str,
    at: ApprovalAt,
    question: &str,
    (approved, note): (Option<bool>, Option<&str>),
    k: &Kit,
) -> El {
    let (run, _) = at;
    let waiting = approved.is_none()
        && app.core.workflows().iter().any(|w| app.core.active_run(w.id).is_some_and(|r| r.id == run));
    let mut card = col()
        .key(key.to_string())
        .w_full()
        .gap(10.0)
        .padding(super::style::M)
        .radius(super::style::R_CARD)
        .fill(super::style::subtle(k))
        .border(1.0, if waiting { k.c.warning.border } else { k.c.border_weak })
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(rune::icon(&SPARKLE, 12.0).color(if waiting { k.c.warning.fg } else { k.c.text_muted }))
                .child(
                    text(trf("{workflow} asks you", &[("workflow", workflow)]))
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted),
                ),
        )
        .child(Markdown::new(question.to_string()).style(super::markdown_style(k)).selectable(true).build(k));
    card = match approved {
        Some(true) => card.child(text(tr("Approved")).font(k.ty.small_medium).color(k.c.success.fg)),
        Some(false) => {
            let mut rejected = col()
                .w_full()
                .gap(super::style::S)
                .child(text(tr("Rejected")).font(k.ty.small_medium).color(k.c.danger.fg));
            if let Some(note) = note.filter(|n| !n.trim().is_empty()) {
                rejected = rejected.child(
                    row()
                        .key(format!("{key}-note"))
                        .w_full()
                        .child(el().w(2.0).self_stretch().fill(k.c.border_weak))
                        .child(
                            text(note.to_string())
                                .font(k.ty.ui)
                                .color(k.c.text_base)
                                .wrap()
                                .selectable(true)
                                .pl(10.0)
                                .grow(1.0)
                                .shrink(),
                        ),
                );
            }
            card.child(rejected)
        }
        None if waiting && app.is_rejecting(at) => card.child(reject_row(
            app,
            at,
            [
                format!("reject-note-{}", run.0),
                format!("reject-send-{}", run.0),
                format!("reject-cancel-{}", run.0),
                format!("reject-{}", run.0),
            ],
            k,
        )),
        None if waiting => {
            card.child(approve_buttons(app, at, [format!("approve-{}", run.0), format!("reject-{}", run.0)], k))
        }
        None => card.child(text(tr("No longer waiting")).font(k.ty.small).color(k.c.text_muted)),
    };
    row().w_full().justify_center().child(card)
}

/// A step's state, in a word.
fn status_word(status: ToolStatus) -> String {
    match status {
        ToolStatus::Pending => tr("pending"),
        ToolStatus::InProgress => tr("running"),
        ToolStatus::Completed => tr("done"),
        ToolStatus::Failed => tr("failed"),
    }
}

/// The call's title; MCP tools (`mcp__rtveli__handoff`) read as `handoff · rtveli`.
pub(super) fn tool_title(call: &ToolCall) -> String {
    let title = if call.title.is_empty() { call.kind.as_str() } else { call.title.as_str() };
    match title.strip_prefix("mcp__").and_then(|rest| rest.split_once("__")) {
        Some((server, tool)) => format!("{tool} · {server}"),
        None => title.to_string(),
    }
}

/// A folder's last part, as people name it.
pub fn folder_name(folder: &Path) -> String {
    folder.file_name().map_or_else(|| folder.display().to_string(), |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use rtveli_core::model::{AgentRef, ChannelId, PersonRef};

    use super::*;

    #[test]
    fn mcp_tool_names_read_as_tool_and_server() {
        let call = |title: &str| ToolCall { title: title.into(), kind: "other".into(), ..ToolCall::default() };
        assert_eq!(tool_title(&call("mcp__rtveli__handoff")), "handoff · rtveli");
        assert_eq!(tool_title(&call("Read calc.py")), "Read calc.py");
        assert_eq!(tool_title(&call("")), "other");
    }

    fn message(id: i64, author: Author, body: MessageBody, at: i64) -> Message {
        Message {
            id: MessageId(id),
            channel: ChannelId(1),
            author,
            at: Timestamp(at),
            body,
            spent: None,
            model: None,
            thread: None,
        }
    }

    #[test]
    fn history_groups_into_days_bubbles_turns_and_events() {
        // Noon UTC on a fixed day: the ten minutes the history spans stay on one local day in
        // every time zone, whatever the clock says now.
        let now = 1_781_524_800_000; // 2026-06-15T12:00:00Z
        let ada = Author::Agent(AgentRef { id: AgentId(1), name: "Ada".into() });
        let linus = AgentRef { id: AgentId(2), name: "Linus".into() };
        let tool = || MessageBody::Tool(ToolCall { title: "Run tests".into(), ..ToolCall::default() });
        let say = |t: &str| MessageBody::Agent { text: t.into() };
        let history = [
            message(1, Author::User, MessageBody::user("Fix it"), now),
            message(2, ada.clone(), tool(), now + 1),
            message(3, ada.clone(), tool(), now + 2),
            message(4, ada.clone(), say("Fixed."), now + 3),
            message(
                5,
                ada.clone(),
                MessageBody::Handoff { to: linus.clone(), task: "Review".into(), branch: None },
                now + 4,
            ),
            message(6, Author::Agent(linus), say("On it."), now + 5),
            message(7, ada.clone(), say("Later."), now + 5 + TURN_GAP_MS),
        ];
        let blocks = blocks(&history, None, Timestamp(now));
        let shape: Vec<String> = blocks
            .iter()
            .map(|b| match b {
                Block::Day(day) => format!("day {day}"),
                Block::Mine(m) => format!("mine {}", m.id.0),
                Block::Turn { items, .. } => {
                    let items: Vec<String> = items
                        .iter()
                        .map(|i| match i {
                            Item::Entry(m) => m.id.0.to_string(),
                            Item::Steps(s) => format!("steps{:?}", s.iter().map(|m| m.id.0).collect::<Vec<_>>()),
                        })
                        .collect();
                    format!("turn {}", items.join(" "))
                }
                Block::Event(m) => format!("event {}", m.id.0),
                Block::Reports(r) => format!("reports {:?}", r.iter().map(|m| m.id.0).collect::<Vec<_>>()),
            })
            .collect();
        assert_eq!(shape, ["day Today", "mine 1", "turn steps[2, 3] 4", "event 5", "turn 6", "turn 7"]);
    }

    /// Threads' reports one after another fold into one block, whoever wrote them; a message
    /// between them splits them.
    #[test]
    fn two_reports_in_a_row_fold_and_a_message_between_splits_them() {
        use rtveli_core::model::{ThreadId, ThreadOutcome};
        let now = 1_781_524_800_000;
        let ada = Author::Agent(AgentRef { id: AgentId(1), name: "Ada".into() });
        let linus = Author::Agent(AgentRef { id: AgentId(2), name: "Linus".into() });
        let report = |thread: i64| MessageBody::ThreadReport {
            thread: ThreadId(thread),
            title: "Fix it".into(),
            summary: "Done.".into(),
            outcome: ThreadOutcome::Done,
        };
        let history = [
            message(1, ada.clone(), report(1), now),
            message(2, linus, report(2), now + 1),
            message(3, ada.clone(), MessageBody::Agent { text: "Both in.".into() }, now + 2),
            message(4, ada, report(3), now + 3),
        ];
        let shape: Vec<Vec<i64>> = blocks(&history, None, Timestamp(now))
            .iter()
            .filter_map(|b| match b {
                Block::Reports(r) => Some(r.iter().map(|m| m.id.0).collect()),
                Block::Turn { .. } => Some(Vec::new()),
                _ => None,
            })
            .collect();
        assert_eq!(shape, [vec![1, 2], vec![], vec![4]]);
    }

    #[test]
    fn on_a_server_only_your_person_is_you() {
        let nino = Author::Person(PersonRef { id: PersonId(2), name: "Nino".into() });
        let mine = message(1, nino.clone(), MessageBody::user("hi"), 0);
        assert!(is_mine(&mine, Some(PersonId(2))));
        assert!(!is_mine(&mine, Some(PersonId(3))));
        assert!(!is_mine(&message(2, Author::User, MessageBody::user("hi"), 0), Some(PersonId(2))));
    }
}
