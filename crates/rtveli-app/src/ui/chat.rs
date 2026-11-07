//! An agent's conversation: header, messages, permission question and composer.

use rtveli_core::model::{Agent, PermissionRequest};
use rtveli_core::{Status, Usage};
use rune::{El, ScrollSpec, col, row, text, text_input};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{dot, header_bar, message, separator, status_color, status_label};
use crate::app::App;

pub fn view(app: &App, agent: &Agent, k: &Kit) -> El {
    let status = app.core.status(agent.id);
    let mut pane = col()
        .key("chat")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(header(app, agent, status, k))
        .child(separator(k))
        .child(messages(app, agent, status, k));
    if let Some(request) = app.core.permission(agent.id) {
        pane = pane.child(permission(request, agent.name(), k));
    }
    pane.child(composer(app, agent, status, k))
}

fn header(app: &App, agent: &Agent, status: Status, k: &Kit) -> El {
    let folder = agent.spec.folder.display().to_string();
    let titles = col()
        .gap(1.0)
        .grow(1.0)
        .shrink()
        .child(text(agent.name().to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
        .child(
            text(format!("{} · {folder}", agent.spec.provider.label()))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
        );
    let mut bar = header_bar("chat-header").child(titles);
    if let Some(usage) = app.core.usage(agent.id) {
        bar = bar.child(text(usage_label(usage)).key("usage").font(k.ty.small).color(k.c.text_muted));
    }
    bar.child(
        row()
            .key("status")
            .gap(6.0)
            .center_y()
            .child(dot(status_color(status, k), 8.0))
            .child(text(status_label(status)).font(k.ty.small).color(k.c.text_muted)),
    )
    .child(Button::new("Edit").variant(ButtonVariant::Ghost).on_press(App::edit_agent).build(k).key("edit-agent"))
}

fn messages(app: &App, agent: &Agent, status: Status, k: &Kit) -> El {
    let mut list = col().key("messages").w_full().padding(16.0).gap(12.0);
    let history = app.core.messages(agent.id);
    if history.is_empty() {
        let folder = agent
            .spec
            .folder
            .file_name()
            .map_or_else(|| agent.spec.folder.display().to_string(), |n| n.to_string_lossy().into_owned());
        let hint = format!("Ask {} something. {} works in the “{folder}” folder.", agent.name(), agent.name());
        list = list.child(text(hint).key("hint").font(k.ty.body).color(k.c.text_muted).wrap().w_full());
    }
    let streaming = app.core.streaming(agent.id);
    for entry in history {
        list = list.child(message::view(app, agent, entry, streaming == Some(entry.id), k));
    }
    // While text streams in, or a question waits for the user, the agent's state is plain to see.
    if status.is_busy() && streaming.is_none() && app.core.permission(agent.id).is_none() {
        let what = if status == Status::Starting {
            format!("Starting {}…", agent.spec.provider.label())
        } else {
            format!("{} is working…", agent.name())
        };
        list = list.child(text(what).key("busy").font(k.ty.small).color(k.c.text_muted).px(12.0));
    }
    // Past what the window holds the list scrolls, following new text as it streams in.
    list.scroll(ScrollSpec { stick_bottom: true }).grow(1.0).min_h(0.0)
}

fn permission(request: &PermissionRequest, agent_name: &str, k: &Kit) -> El {
    let mut buttons = row().key("permission-buttons").gap(8.0);
    let first_allow = request.options.iter().position(|o| o.kind.allows());
    for (i, option) in request.options.iter().enumerate() {
        let id = option.id.clone();
        let variant = if Some(i) == first_allow { ButtonVariant::Submit } else { ButtonVariant::Neutral };
        buttons = buttons.child(
            Button::new(option.name.clone())
                .variant(variant)
                .on_press(move |s: &mut App| s.answer(Some(id.clone())))
                .build(k)
                .key(format!("perm-{}", option.id)),
        );
    }
    let card = col()
        .key("permission")
        .w_full()
        .padding(14.0)
        .gap(10.0)
        .radius(k.radius.lg)
        .fill(k.c.surface_raised)
        .border(1.0, k.c.warning.fg)
        .child(
            text(format!("{agent_name} asks to: {}", request.title))
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .wrap()
                .w_full(),
        )
        .child(buttons);
    col().w_full().px(16.0).pb(4.0).child(card)
}

fn composer(app: &App, agent: &Agent, status: Status, k: &Kit) -> El {
    let name = agent.name();
    let placeholder = match status {
        Status::Starting => format!("Starting {name}…"),
        Status::Working => format!("{name} is working…"),
        _ => format!("Message {name}"),
    };
    let field = text_input(&app.composer, k.ty.body)
        .key("composer")
        .grow(1.0)
        .color(k.c.text_base)
        .placeholder(placeholder, k.c.text_faint)
        .on_edit(|s: &mut App| &mut s.composer)
        .on_submit(|s: &mut App, _| s.submit());
    let action = if status.is_busy() {
        Button::new("Stop").variant(ButtonVariant::Neutral).on_press(App::stop).build(k).key("stop")
    } else {
        let empty = app.composer.text.trim().is_empty();
        Button::new("Send").variant(ButtonVariant::Submit).disabled(empty).on_press(App::submit).build(k).key("send")
    };
    row()
        .key("composer-row")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .center_y()
        .child(
            row()
                .grow(1.0)
                .min_h(40.0)
                .px(12.0)
                .py(10.0)
                .radius(k.radius.lg)
                .fill(k.c.surface_raised)
                .border(1.0, k.c.border_weak)
                .child(field),
        )
        .child(action)
}

fn usage_label(usage: Usage) -> String {
    let short =
        |n: u64| if n >= 1_000_000 { format!("{:.1}M", n as f64 / 1e6) } else { format!("{:.1}k", n as f64 / 1e3) };
    format!("{} / {} tokens", short(usage.used), short(usage.size))
}
