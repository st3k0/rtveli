//! The channel form: name, topic and which agents are in it.

use rune::{El, col, text};
use rune_kit::{Checkbox, Kit, TextInput};

use super::form::{self, Delete};
use crate::app::App;

pub fn view(app: &App, k: &Kit) -> El {
    let editor = &app.channel_editor;
    let editing = editor.channel.and_then(|id| app.core.channel(id));
    let title = editing.map_or_else(|| "New channel".to_string(), |c| format!("Edit #{}", c.name()));

    let name = TextInput::new(&editor.name)
        .placeholder("launch")
        .label("Name")
        .width(None)
        .on_edit(|s: &mut App| &mut s.channel_editor.name)
        .build(k)
        .key("channel-name");
    let topic = TextInput::new(&editor.topic)
        .placeholder("Ship v2 by Friday")
        .label("Topic")
        .width(None)
        .on_edit(|s: &mut App| &mut s.channel_editor.topic)
        .build(k)
        .key("channel-topic");

    let mut members = col().key("channel-members").w_full().gap(8.0);
    for agent in app.core.agents() {
        let id = agent.id;
        let role = agent.role();
        let check = Checkbox::new(editor.members.contains(&id))
            .label(agent.name())
            .on_toggle(move |s: &mut App| s.toggle_member(id))
            .build(k)
            .key(format!("member-{}", id.0));
        members = members.child(if role.is_empty() { check } else { form::described(check, role, k) });
    }
    if app.core.agents().is_empty() {
        members = members.child(text("Create an agent first.").font(k.ty.small).color(k.c.text_faint));
    }

    let mut fields = vec![
        form::field("Name", "Letters, digits, - or _, like launch-week.", name, k),
        form::field("Topic", "What the channel is for. Its agents are told.", topic, k),
        form::group("Agents", "Mention them with @ to ask them. They can hand work to each other here.", members, k),
    ];
    if let Some(error) = &editor.error {
        fields.push(form::error("channel-error", error, k));
    }
    let delete = editing.map(|channel| Delete {
        question: format!("Delete #{} and its history?", channel.name()),
        label: "Delete channel",
        confirming: editor.confirm_delete,
        press: App::delete_channel,
    });
    let save = if editing.is_some() { "Save" } else { "Create channel" };
    fields.push(form::actions("channel", save, App::save_channel, app.selected.is_some(), delete, k));
    form::page("channel-editor", &title, fields, k)
}
