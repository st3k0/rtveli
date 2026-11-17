//! The channel form: name, topic and which agents are in it.

use rtveli_i18n::{mark, tr, trf};
use rune::{El, col, row, text};
use rune_kit::{Checkbox, Kit, TextInput};

use super::form::{self, Delete};
use crate::app::App;

pub fn view(app: &App, k: &Kit) -> El {
    let editor = &app.channel_editor;
    let editing = editor.channel.and_then(|id| app.core.channel(id));
    let title = editing.map_or_else(|| mark("New channel").to_string(), |c| trf("Edit #{name}", &[("name", c.name())]));

    let name = TextInput::new(&editor.name)
        .placeholder("launch")
        .label(tr("Name"))
        .width(None)
        .on_edit(|s: &mut App| &mut s.channel_editor.name)
        .build(k)
        .key("channel-name");
    let topic = TextInput::new(&editor.topic)
        .placeholder(tr("Ship v2 by Friday"))
        .label(tr("Topic"))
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
        members = members.child(text(tr("Create an agent first.")).font(k.ty.small).color(k.c.text_faint));
    }

    let mut fields = vec![
        form::field(mark("Name"), mark("Letters, digits, - or _, like launch-week."), name, k),
        form::field(mark("Topic"), mark("What the channel is for. Its agents are told."), topic, k),
        form::group(
            mark("Agents"),
            mark("Mention them with @ to ask them. They can hand work to each other here."),
            members,
            k,
        ),
    ];
    if editor.members.len() > 1 {
        fields.push(lead_picker(app, k));
    }
    if let Some(error) = &editor.error {
        fields.push(form::error("channel-error", error, k));
    }
    let delete = editing.map(|channel| Delete {
        question: trf("Delete #{name} and its history?", &[("name", channel.name())]),
        label: mark("Delete channel"),
        confirming: editor.confirm_delete,
        press: App::delete_channel,
    });
    let save = if editing.is_some() { mark("Save") } else { mark("Create channel") };
    fields.push(form::actions("channel", save, App::save_channel, app.selected.is_some(), delete, k));
    form::page("channel-editor", &title, fields, k)
}

/// Who leads: nobody, or one of the channel's agents.
fn lead_picker(app: &App, k: &Kit) -> El {
    let editor = &app.channel_editor;
    let mut chips = row().key("channel-lead").gap(6.0).flex_wrap().child(form::chip(
        "lead-none".into(),
        tr("Nobody"),
        editor.lead.is_none(),
        None,
        Box::new(|s| s.choose_lead(None)),
        k,
    ));
    for &id in &editor.members {
        let Some(agent) = app.core.agent(id) else { continue };
        chips = chips.child(form::chip(
            format!("lead-{}", id.0),
            agent.name().to_string(),
            editor.lead == Some(id),
            Some(super::avatar::agent(app, id, super::style::FACE_INLINE)),
            Box::new(move |s| s.choose_lead(Some(id))),
            k,
        ));
    }
    form::group(
        mark("Lead"),
        mark(
            "Messages that mention nobody go to the lead, who does small things and splits bigger ones into \
             tasks for the others. With nobody leading, they go to nobody.",
        ),
        chips,
        k,
    )
}
