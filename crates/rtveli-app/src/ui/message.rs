//! A channel's history, read like a conversation: a day line when the day changes, your messages
//! as bubbles on the right, each agent's turn under its avatar with its steps folded into one
//! line, and handoffs, workflow steps and approvals as events between them.

use std::path::Path;

use rtveli_core::model::{
    AgentId, Attachment, Author, Channel, Message, MessageBody, MessageId, PersonId, RunId, Timestamp, ToolCall,
    ToolStatus,
};
use rune::{El, col, row, spacer, text};
use rune_kit::glyphs::{CARET_RIGHT, CHEVRON_DOWN, SPARKLE};
use rune_kit::{Button, ButtonVariant, Kit, Markdown};

use super::{avatar, diff, dot, time};
use crate::app::App;

/// Entries by the same author this close together read as one turn.
const TURN_GAP_MS: i64 = 10 * 60 * 1000;
/// The widest a bubble of yours gets.
const BUBBLE_WIDTH: f32 = 560.0;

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

pub fn view(app: &App, channel: &Channel, block: &Block<'_>, k: &Kit) -> El {
    match block {
        Block::Day(day) => day_line(day, k),
        Block::Mine(message) => marked(app, message, mine(message, k), k),
        Block::Turn { author, at, items } => turn(app, channel, author, *at, items, k),
        Block::Event(message) => marked(app, message, event(app, message, k), k),
    }
}

/// The message a search went to stands out until another channel opens.
fn marked(app: &App, message: &Message, view: El, k: &Kit) -> El {
    if app.highlight == Some(message.id) {
        view.fill(k.c.warning.bg).radius(k.radius.md).outline(1.0, 3.0, k.c.warning.fg)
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
        .fill(super::tone(k, 0.06))
        .border(1.0, k.c.border_weak)
        .label(format!("{} ({})", attachment.name, attachment.size_label()))
        .help(attachment.path.display().to_string())
        .child(rune::icon(glyph, 14.0).color(k.c.text_muted))
        .child(text(attachment.name.clone()).font(k.ty.small_medium).color(k.c.text_base).truncate().max_w(220.0))
        .child(text(attachment.size_label()).font(k.ty.small).color(k.c.text_faint).pr(4.0))
}

/// A message's attachments, as chips.
fn attachments(message: &Message, k: &Kit) -> Option<El> {
    let files = message.body.attachments();
    if files.is_empty() {
        return None;
    }
    let mut chips = row().gap(6.0).flex_wrap();
    for (i, file) in files.iter().enumerate() {
        chips = chips.child(attachment_chip(file, k).key(format!("attachment-{}-{i}", message.id.0)));
    }
    Some(chips)
}

/// Your message: a bubble on the right, its time under it.
fn mine(message: &Message, k: &Kit) -> El {
    let said = message.body.text().unwrap_or_default().to_string();
    let mut out = col().key(format!("message-{}", message.id.0)).w_full().gap(3.0).items_end();
    // Files alone, with nothing said, need no bubble.
    if !said.is_empty() {
        out = out.child(
            col()
                .max_w(BUBBLE_WIDTH)
                .px(14.0)
                .py(9.0)
                .radius(18.0)
                .fill(super::tone(k, 0.1))
                .child(text(said).font(k.ty.body).color(k.c.text_base).wrap().selectable(true)),
        );
    }
    if let Some(files) = attachments(message, k) {
        out = out.child(row().max_w(BUBBLE_WIDTH).justify_end().child(files));
    }
    out.child(text(time::clock(message.at)).font(k.ty.text_xsmall).color(k.c.text_faint).pr(6.0))
}

/// An agent's (or someone else's) entries under their avatar and name.
fn turn(app: &App, channel: &Channel, author: &Author, at: Timestamp, items: &[Item<'_>], k: &Kit) -> El {
    let (face, name) = match author {
        Author::Agent(agent) => (avatar::agent(app, agent.id, 32.0), agent.name.clone()),
        Author::Person(person) => (avatar::person(person.id, &person.name, 32.0, k), person.name.clone()),
        // On a server, the server's own computer: nobody you know.
        Author::User => (avatar::you(32.0, k), "Someone at the server".to_string()),
        Author::System => (avatar::you(32.0, k), "Rtveli".to_string()),
    };
    let mut body = col().gap(8.0).grow(1.0).shrink().min_w(0.0).child(
        row()
            .gap(8.0)
            .center_y()
            .child(text(name).font(k.ty.ui_medium).color(k.c.text_base))
            .child(text(time::clock(at)).font(k.ty.text_xsmall).color(k.c.text_faint)),
    );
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
        MessageBody::Agent { text: said } => col().key(key).w_full().child(
            Markdown::new(said.clone())
                .streaming(app.core.is_streaming(channel.id, message.id))
                .selectable(true)
                .build(k),
        ),
        MessageBody::User { text: said, .. } => {
            let mut out = col().key(key).w_full().gap(6.0);
            if !said.is_empty() {
                out =
                    out.child(text(said.clone()).font(k.ty.body).color(k.c.text_base).wrap().w_full().selectable(true));
            }
            match attachments(message, k) {
                Some(files) => out.child(files),
                None => out,
            }
        }
        MessageBody::Thought { text: thought } => col()
            .key(key)
            .w_full()
            .gap(2.0)
            .pl(10.0)
            .child(text("Thinking").font(k.ty.text_xsmall_medium).color(k.c.text_faint))
            .child(
                text(thought.clone()).font(k.ty.small.italic()).color(k.c.text_muted).wrap().w_full().selectable(true),
            ),
        MessageBody::Notice { text: note } => {
            text(note.clone()).key(key).font(k.ty.small).color(k.c.text_muted).wrap().w_full()
        }
        MessageBody::Error { text: error } => text(error.clone())
            .key(key)
            .font(k.ty.small)
            .color(k.c.danger.fg)
            .wrap()
            .w_full()
            .px(10.0)
            .py(6.0)
            .radius(k.radius.md)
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
    }
}

/// A turn's changes saved on the agent's branch, with a way back to them. Restoring asks first:
/// what came after goes.
fn checkpoint(app: &App, message: &Message, commit: &str, (files, plus, minus): (u32, u32, u32), k: &Kit) -> El {
    let short: String = commit.chars().take(7).collect();
    let noun = if files == 1 { "file" } else { "files" };
    let mut line = row()
        .w_full()
        .min_h(28.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(k.radius.md)
        .fill(k.c.surface_weak)
        .child(rune::icon(&rune_kit::glyphs::CHECK_SMALL, 14.0).color(k.c.success.fg))
        .child(text(format!("Checkpoint {short}")).font(k.ty.small_medium).color(k.c.text_muted))
        .child(text(format!("{files} {noun}")).font(k.ty.small).color(k.c.text_faint))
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
            .child(text("Later changes on this branch go.").font(k.ty.small).color(k.c.warning.fg))
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(|s: &mut App| s.confirm_restore = None)
                    .build(k)
                    .key(format!("restore-cancel-{}", id.0)),
            )
            .child(
                Button::new("Restore")
                    .variant(ButtonVariant::Danger)
                    .on_press(move |s: &mut App| s.restore_checkpoint(id, agent, commit.clone()))
                    .build(k)
                    .key(format!("restore-yes-{}", id.0)),
            );
    } else {
        line = line.child(
            Button::new("Restore to here")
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
            out = out.child(step(message, call, calls.len() > 1, k));
        }
        for (i, edit) in call.edits.iter().enumerate() {
            out = out.child(diff::view(app, message.id, i, edit, folder, k));
        }
    }
    out
}

/// "▸ 4 steps · Run `cargo test`" with how it went; pressing it opens or closes the group.
fn summary(first: MessageId, calls: &[(&Message, &ToolCall)], open: bool, k: &Kit) -> El {
    let failed = calls.iter().filter(|(_, c)| c.status == ToolStatus::Failed).count();
    let running = calls.iter().any(|(_, c)| matches!(c.status, ToolStatus::Pending | ToolStatus::InProgress));
    let last = calls.last().map(|(_, c)| tool_title(c)).unwrap_or_default();
    let (state, color) = if running {
        ("running".to_string(), k.c.info.fg)
    } else if failed > 0 {
        (format!("{failed} failed"), k.c.danger.fg)
    } else {
        ("done".to_string(), k.c.text_faint)
    };
    let line = row()
        .key(format!("steps-toggle-{}", first.0))
        .role("button")
        .label(format!("{} steps", calls.len()))
        .focusable(true)
        .w_full()
        .h(30.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(k.radius.md)
        .child(rune::icon(if open { &CHEVRON_DOWN } else { &CARET_RIGHT }, 12.0).color(k.c.text_muted))
        .child(text(format!("{} steps", calls.len())).font(k.ty.small_medium).color(k.c.text_muted))
        .child(text(last).font(k.ty.mono).color(k.c.text_faint).truncate().shrink())
        .child(spacer())
        .child(text(state).font(k.ty.small).color(color))
        .on_press(move |s: &mut App| s.toggle_steps(first));
    k.interactive(line.fill(k.c.surface_weak))
}

fn step(message: &Message, call: &ToolCall, indented: bool, k: &Kit) -> El {
    let color = match call.status {
        ToolStatus::Pending => k.c.text_faint,
        ToolStatus::InProgress => k.c.info.fg,
        ToolStatus::Completed => k.c.success.fg,
        ToolStatus::Failed => k.c.danger.fg,
    };
    row()
        .key(format!("message-{}", message.id.0))
        .w_full()
        .h(28.0)
        .pl(if indented { 30.0 } else { 10.0 })
        .pr(10.0)
        .gap(8.0)
        .center_y()
        .radius(k.radius.md)
        .fill(if indented { k.c.surface_base } else { k.c.surface_weak })
        .child(dot(color, 7.0))
        .child(text(tool_title(call)).font(k.ty.mono).color(k.c.text_base).truncate().shrink())
        .child(spacer())
        .child(text(call.status.label()).font(k.ty.small).color(k.c.text_muted))
}

/// Handoffs, workflow steps, approvals and Rtveli's notes: centered, between turns.
fn event(app: &App, message: &Message, k: &Kit) -> El {
    let key = format!("message-{}", message.id.0);
    let by = match &message.author {
        Author::Agent(agent) => agent.name.clone(),
        Author::Person(person) => person.name.clone(),
        Author::User => "You".into(),
        Author::System => "Rtveli".into(),
    };
    match &message.body {
        MessageBody::Handoff { to, task, branch } => col()
            .key(key)
            .w_full()
            .gap(8.0)
            .child(centered_line(
                row()
                    .gap(6.0)
                    .center_y()
                    .children(message.author.agent().map(|a| avatar::agent(app, a, 16.0)))
                    .child(
                        text(format!("{by} handed a task to {}", to.name))
                            .font(k.ty.small_medium)
                            .color(k.c.text_muted),
                    )
                    .child(avatar::agent(app, to.id, 16.0))
                    .children(
                        branch
                            .as_ref()
                            .map(|branch| text(format!("with {branch}")).font(k.ty.mono).color(k.c.text_faint)),
                    )
                    .child(text(time::clock(message.at)).font(k.ty.text_xsmall).color(k.c.text_faint)),
            ))
            .child(quote(Markdown::new(task.clone()).selectable(true).build(k), k)),
        MessageBody::WorkflowStep { workflow, to, text: step, .. } => col()
            .key(key)
            .w_full()
            .gap(8.0)
            .child(centered_line(
                row()
                    .gap(6.0)
                    .center_y()
                    .child(rune::icon(&SPARKLE, 12.0).color(k.c.text_muted))
                    .child(text(format!("{workflow} asked {}", to.name)).font(k.ty.small_medium).color(k.c.text_muted))
                    .child(avatar::agent(app, to.id, 16.0)),
            ))
            .child(quote(Markdown::new(step.clone()).selectable(true).build(k), k)),
        MessageBody::Approval { workflow, run, text: question, approved } => {
            approval(app, &key, workflow, *run, question, *approved, k)
        }
        MessageBody::Error { text: error } => {
            centered_line(text(error.clone()).key(key).font(k.ty.small).color(k.c.danger.fg).wrap().selectable(true))
        }
        other => centered_line(
            text(other.text().unwrap_or_default().to_string()).key(key).font(k.ty.small).color(k.c.text_muted).wrap(),
        ),
    }
}

fn centered_line(content: El) -> El {
    row().w_full().justify_center().child(content)
}

/// A handed-over task or a workflow's step, set apart under its line.
fn quote(content: El, k: &Kit) -> El {
    row().w_full().justify_center().child(
        col()
            .w_full()
            .max_w(620.0)
            .padding(12.0)
            .radius(k.radius.lg)
            .fill(k.c.surface_weak)
            .border(1.0, k.c.border_weak)
            .child(content),
    )
}

/// A workflow's approval step: buttons while it waits, the answer once given.
fn approval(app: &App, key: &str, workflow: &str, run: RunId, question: &str, approved: Option<bool>, k: &Kit) -> El {
    let waiting = approved.is_none()
        && app.core.workflows().iter().any(|w| app.core.active_run(w.id).is_some_and(|r| r.id == run));
    let mut card = col()
        .key(key.to_string())
        .w_full()
        .max_w(620.0)
        .gap(10.0)
        .padding(14.0)
        .radius(k.radius.lg)
        .fill(super::tone(k, 0.05))
        .border(1.0, if waiting { k.c.warning.fg } else { k.c.border_weak })
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(rune::icon(&SPARKLE, 12.0).color(if waiting { k.c.warning.fg } else { k.c.text_muted }))
                .child(text(format!("{workflow} asks you")).font(k.ty.small_medium).color(k.c.text_muted)),
        )
        .child(Markdown::new(question.to_string()).selectable(true).build(k));
    card = match approved {
        Some(true) => card.child(text("Approved").font(k.ty.small_medium).color(k.c.success.fg)),
        Some(false) => card.child(text("Rejected").font(k.ty.small_medium).color(k.c.danger.fg)),
        None if waiting => card.child(
            row()
                .gap(8.0)
                .child(
                    Button::new("Approve")
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut App| s.answer_approval(run, true))
                        .build(k)
                        .key(format!("approve-{}", run.0)),
                )
                .child(
                    Button::new("Reject")
                        .variant(ButtonVariant::Neutral)
                        .on_press(move |s: &mut App| s.answer_approval(run, false))
                        .build(k)
                        .key(format!("reject-{}", run.0)),
                ),
        ),
        None => card.child(text("No longer waiting").font(k.ty.small).color(k.c.text_muted)),
    };
    row().w_full().justify_center().child(card)
}

/// The call's title; MCP tools (`mcp__rtveli__handoff`) read as `handoff · rtveli`.
fn tool_title(call: &ToolCall) -> String {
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
        Message { id: MessageId(id), channel: ChannelId(1), author, at: Timestamp(at), body }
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
            })
            .collect();
        assert_eq!(shape, ["day Today", "mine 1", "turn steps[2, 3] 4", "event 5", "turn 6", "turn 7"]);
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
