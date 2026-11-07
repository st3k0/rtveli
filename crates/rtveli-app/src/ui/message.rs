//! One channel entry, labelled by who it's from.

use std::path::Path;

use rtveli_core::model::{Author, Channel, Message, MessageBody, ToolCall, ToolStatus};
use rune::{El, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit, Markdown};

use super::{diff, dot};
use crate::app::App;

pub fn view(app: &App, channel: &Channel, message: &Message, k: &Kit) -> El {
    let key = format!("message-{}", message.id.0);
    let label = |s: &str| text(s.to_string()).font(k.ty.small_medium).color(k.c.text_muted);
    let place = app.core.place();
    let me = place.me().map(|p| p.id);
    let author = match &message.author {
        // On a server, the server's own computer is nobody here.
        Author::User if me.is_some() => "Someone at the server",
        Author::User => "You",
        Author::Person(person) if Some(person.id) == me => "You",
        Author::Person(person) => person.name.as_str(),
        Author::Agent(agent) => agent.name.as_str(),
        Author::System => "Rtveli",
    };
    match &message.body {
        MessageBody::User { text: said } => col()
            .key(key)
            .w_full()
            .gap(4.0)
            .padding(12.0)
            .radius(k.radius.lg)
            .fill(k.c.surface_base)
            .child(label(author))
            .child(text(said.clone()).font(k.ty.body).color(k.c.text_base).wrap().w_full().selectable(true)),
        MessageBody::Agent { text: said } => col().key(key).w_full().gap(4.0).px(12.0).child(label(author)).child(
            Markdown::new(said.clone())
                .streaming(app.core.is_streaming(channel.id, message.id))
                .selectable(true)
                .build(k),
        ),
        MessageBody::Thought { text: thought } => col()
            .key(key)
            .w_full()
            .gap(4.0)
            .px(12.0)
            .child(label(&format!("{author} is thinking")))
            .child(text(thought.clone()).font(k.ty.ui).color(k.c.text_muted).wrap().w_full().selectable(true)),
        MessageBody::Tool(call) => {
            // Diff paths read best relative to the agent's folder, while the agent exists.
            let folder = message.author.agent().and_then(|a| app.core.agent(a)).map(|a| a.spec.folder.as_path());
            tool(app, message, call, folder, author, k).key(key)
        }
        MessageBody::Handoff { to, task } => col()
            .key(key)
            .w_full()
            .gap(6.0)
            .padding(12.0)
            .radius(k.radius.lg)
            .border(1.0, k.c.info.fg)
            .child(row().gap(6.0).center_y().child(
                text(format!("{author} handed a task to {}", to.name)).font(k.ty.small_medium).color(k.c.info.fg),
            ))
            .child(Markdown::new(task.clone()).selectable(true).build(k)),
        MessageBody::WorkflowStep { workflow, to, text: step, .. } => col()
            .key(key)
            .w_full()
            .gap(6.0)
            .padding(12.0)
            .radius(k.radius.lg)
            .border(1.0, k.c.border_strong)
            .child(text(format!("{workflow} \u{2192} {}", to.name)).font(k.ty.small_medium).color(k.c.text_muted))
            .child(Markdown::new(step.clone()).selectable(true).build(k)),
        MessageBody::Approval { workflow, run, text: question, approved } => {
            approval(app, &key, workflow, *run, question, *approved, k)
        }
        MessageBody::Notice { text: note } => {
            let shown = match &message.author {
                Author::Agent(agent) => format!("{}: {note}", agent.name),
                Author::User | Author::Person(_) | Author::System => note.clone(),
            };
            text(shown).key(key).font(k.ty.small).color(k.c.text_muted).wrap().w_full().px(12.0)
        }
        MessageBody::Error { text: error } => {
            text(error.clone()).key(key).font(k.ty.small).color(k.c.danger.fg).wrap().w_full().px(12.0).selectable(true)
        }
    }
}

/// A workflow's approval step: buttons while it waits, the answer once given.
fn approval(
    app: &App,
    key: &str,
    workflow: &str,
    run: rtveli_core::model::RunId,
    question: &str,
    approved: Option<bool>,
    k: &Kit,
) -> El {
    let waiting = approved.is_none()
        && app.core.workflows().iter().any(|w| app.core.active_run(w.id).is_some_and(|r| r.id == run));
    let mut card = col()
        .key(key.to_string())
        .w_full()
        .gap(10.0)
        .padding(14.0)
        .radius(k.radius.lg)
        .fill(k.c.surface_raised)
        .border(1.0, if waiting { k.c.warning.fg } else { k.c.border_weak })
        .child(text(format!("{workflow} asks you")).font(k.ty.small_medium).color(k.c.text_muted))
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
    card
}

fn tool(app: &App, message: &Message, call: &ToolCall, folder: Option<&Path>, author: &str, k: &Kit) -> El {
    let color = match call.status {
        ToolStatus::Pending => k.c.text_faint,
        ToolStatus::InProgress => k.c.info.fg,
        ToolStatus::Completed => k.c.success.fg,
        ToolStatus::Failed => k.c.danger.fg,
    };
    let line = row()
        .w_full()
        .h(30.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .radius(k.radius.md)
        .fill(k.c.surface_base)
        .child(dot(color, 7.0))
        .child(text(author.to_string()).font(k.ty.small_medium).color(k.c.text_muted))
        .child(text(tool_title(call)).font(k.ty.mono).color(k.c.text_base).truncate().shrink())
        .child(spacer())
        .child(text(call.status.label()).font(k.ty.small).color(k.c.text_muted));
    let mut entry = col().w_full().gap(6.0).child(line);
    for (i, edit) in call.edits.iter().enumerate() {
        entry = entry.child(diff::view(app, message.id, i, edit, folder, k));
    }
    entry
}

/// The call's title; MCP tools (`mcp__rtveli__handoff`) read as `handoff · rtveli`.
fn tool_title(call: &ToolCall) -> String {
    let title = if call.title.is_empty() { call.kind.as_str() } else { call.title.as_str() };
    match title.strip_prefix("mcp__").and_then(|rest| rest.split_once("__")) {
        Some((server, tool)) => format!("{tool} · {server}"),
        None => title.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_tool_names_read_as_tool_and_server() {
        let call = |title: &str| ToolCall { title: title.into(), kind: "other".into(), ..ToolCall::default() };
        assert_eq!(tool_title(&call("mcp__rtveli__handoff")), "handoff · rtveli");
        assert_eq!(tool_title(&call("Read calc.py")), "Read calc.py");
        assert_eq!(tool_title(&call("")), "other");
    }
}
