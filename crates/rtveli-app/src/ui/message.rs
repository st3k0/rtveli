//! One conversation entry.

use rtveli_core::model::{Agent, Message, MessageBody, ToolCall, ToolStatus};
use rune::{El, col, row, spacer, text};
use rune_kit::{Kit, Markdown};

use super::{diff, dot};
use crate::app::App;

pub fn view(app: &App, agent: &Agent, message: &Message, streaming: bool, k: &Kit) -> El {
    let key = format!("message-{}", message.id.0);
    let label = |s: &str| text(s.to_string()).font(k.ty.small_medium).color(k.c.text_muted);
    let plain = |s: &str| text(s.to_string()).font(k.ty.body).color(k.c.text_base).wrap().w_full().selectable(true);
    match &message.body {
        MessageBody::User { text } => col()
            .key(key)
            .w_full()
            .gap(4.0)
            .padding(12.0)
            .radius(k.radius.lg)
            .fill(k.c.surface_base)
            .child(label("You"))
            .child(plain(text)),
        MessageBody::Agent { text } => col()
            .key(key)
            .w_full()
            .gap(4.0)
            .px(12.0)
            .child(label(agent.name()))
            .child(Markdown::new(text.clone()).streaming(streaming).selectable(true).build(k)),
        MessageBody::Thought { text: thought } => col()
            .key(key)
            .w_full()
            .gap(4.0)
            .px(12.0)
            .child(label("Thinking"))
            .child(text(thought.clone()).font(k.ty.ui).color(k.c.text_muted).wrap().w_full().selectable(true)),
        MessageBody::Tool(call) => tool(app, agent, message, call, k).key(key),
        MessageBody::Notice { text: note } => {
            text(note.clone()).key(key).font(k.ty.small).color(k.c.text_muted).wrap().w_full().px(12.0)
        }
        MessageBody::Error { text: error } => {
            text(error.clone()).key(key).font(k.ty.small).color(k.c.danger.fg).wrap().w_full().px(12.0).selectable(true)
        }
    }
}

fn tool(app: &App, agent: &Agent, message: &Message, call: &ToolCall, k: &Kit) -> El {
    let color = match call.status {
        ToolStatus::Pending => k.c.text_faint,
        ToolStatus::InProgress => k.c.info.fg,
        ToolStatus::Completed => k.c.success.fg,
        ToolStatus::Failed => k.c.danger.fg,
    };
    let title = if call.title.is_empty() { call.kind.clone() } else { call.title.clone() };
    let line = row()
        .w_full()
        .h(30.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .radius(k.radius.md)
        .fill(k.c.surface_base)
        .child(dot(color, 7.0))
        .child(text(title).font(k.ty.mono).color(k.c.text_base).truncate().shrink())
        .child(spacer())
        .child(text(call.status.label()).font(k.ty.small).color(k.c.text_muted));
    let mut entry = col().w_full().gap(6.0).child(line);
    for (i, edit) in call.edits.iter().enumerate() {
        entry = entry.child(diff::view(app, message.id, i, edit, &agent.spec.folder, k));
    }
    entry
}
