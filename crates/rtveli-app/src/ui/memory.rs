//! What agents remember, as a list with Forget, and a field to add a note.

use rtveli_core::model::AgentId;
use rtveli_i18n::{mark, tr};
use rune::{El, col, row, text};
use rune_kit::{Button, Kit, TextInput};

use super::form;
use crate::app::{App, Confirm};

/// An agent's notes (`Some`), or the team's (`None`), with a field to add one.
pub fn view(app: &App, agent: Option<AgentId>, k: &Kit) -> El {
    let manage = app.core.place().can_manage();
    let notes: Vec<_> = app.core.memories().iter().filter(|m| m.agent == agent).collect();
    let mut body = col().key(if agent.is_some() { "agent-memory" } else { "team-memory" }).w_full().gap(0.0);
    if notes.is_empty() {
        let note = match agent {
            Some(_) => tr("Nothing yet. Agents keep facts here with their remember tool; you can add one too."),
            None => tr("Nothing yet. What every agent should know: how you work, decisions made."),
        };
        body = body.child(super::style::note(note, k).key("memory-empty"));
    }
    for (i, note) in notes.into_iter().enumerate() {
        let id = note.id;
        let mut line = row()
            .key(format!("memory-{}", id.0))
            .w_full()
            .py(super::style::S)
            .gap(10.0)
            .center_y()
            .child(text(note.text.clone()).font(k.ty.ui).color(k.c.text_base).wrap().grow(1.0).shrink());
        if manage {
            line = line.child(form::remove_button(
                mark("Forget"),
                format!("memory-forget-{}", id.0),
                app.confirming == Some(Confirm::Memory(id)),
                "",
                move |s: &mut App| s.forget(id),
                k,
            ));
        }
        if i > 0 {
            body = body.child(super::separator(k));
        }
        body = body.child(line);
    }
    if manage {
        let field = TextInput::new(&app.memory_form.text)
            .placeholder(if agent.is_some() { tr("Tests run with cargo test") } else { tr("We ship on Fridays") })
            .width(None)
            .on_edit(|s: &mut App| &mut s.memory_form.text)
            .on_submit(move |s: &mut App, _| s.add_memory(agent))
            .build(k)
            .key("memory-text");
        body = body.child(
            row()
                .w_full()
                .pt(super::style::S)
                .gap(super::style::S)
                .center_y()
                .child(row().grow(1.0).shrink().child(field))
                .child(
                    Button::new(tr("Remember"))
                        .on_press(move |s: &mut App| s.add_memory(agent))
                        .build(k)
                        .key("memory-add"),
                ),
        );
        if let Some(error) = &app.memory_form.error {
            body = body.child(form::error("memory-error", error, k));
        }
    }
    body
}
