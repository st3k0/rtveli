//! A channel: header, messages, the agents' permission questions and the composer.

use rtveli_core::model::{AgentId, Channel, ChannelKind, PermissionRequest};
use rtveli_core::{Status, Usage};
use rune::{El, ScrollSpec, col, row, text, text_input};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{dot, header_bar, message, separator, status_color, status_label};
use crate::app::App;

pub fn view(app: &App, channel: &Channel, k: &Kit) -> El {
    let mut pane = col()
        .key("chat")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(header(app, channel, k))
        .child(separator(k))
        .child(messages(app, channel, k));
    for (agent, request) in app.core.permissions(channel.id) {
        let name = app.core.agent(agent).map_or("An agent", |a| a.name());
        pane = pane.child(permission(agent, name, request, k));
    }
    pane.child(composer(app, channel, k))
}

fn header(app: &App, channel: &Channel, k: &Kit) -> El {
    match channel.kind {
        ChannelKind::Direct => direct_header(app, channel, k),
        ChannelKind::Group => group_header(app, channel, k),
    }
}

fn direct_header(app: &App, channel: &Channel, k: &Kit) -> El {
    let Some(agent) = channel.spec.members.first().and_then(|&a| app.core.agent(a)) else {
        return header_bar("chat-header");
    };
    let status = app.core.status(agent.id, channel.id);
    let id = agent.id;
    let mut bar = header_bar("chat-header").child(titles(
        agent.name(),
        &format!("{} · {}", provider_line(app, agent.id), agent.spec.folder.display()),
        k,
    ));
    if let Some(usage) = app.core.usage(agent.id, channel.id) {
        bar = bar.child(text(usage_label(usage)).key("usage").font(k.ty.small).color(k.c.text_muted));
    }
    bar = bar.child(status_badge(status, k));
    if !app.core.place().can_manage() {
        return bar;
    }
    bar.child(
        Button::new("Edit")
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut App| s.edit_agent(id))
            .build(k)
            .key("edit-agent"),
    )
}

fn group_header(app: &App, channel: &Channel, k: &Kit) -> El {
    let topic = if channel.spec.topic.is_empty() { "No topic".to_string() } else { channel.spec.topic.clone() };
    let mut members = row().key("members").gap(12.0).center_y();
    for agent in channel.spec.members.iter().filter_map(|&a| app.core.agent(a)) {
        let status = app.core.status(agent.id, channel.id);
        let color = if status == Status::Idle { k.c.text_faint } else { status_color(status, k) };
        members = members.child(
            row()
                .gap(5.0)
                .center_y()
                .child(dot(color, 7.0))
                .child(text(agent.name().to_string()).font(k.ty.small).color(k.c.text_muted)),
        );
    }
    let bar = header_bar("chat-header").child(titles(&format!("# {}", channel.name()), &topic, k)).child(members);
    if !app.core.place().can_manage() {
        return bar;
    }
    bar.child(
        Button::new("Edit").variant(ButtonVariant::Ghost).on_press(App::edit_channel).build(k).key("edit-channel"),
    )
}

fn titles(title: &str, subtitle: &str, k: &Kit) -> El {
    col()
        .gap(1.0)
        .grow(1.0)
        .shrink()
        .child(text(title.to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
        .child(text(subtitle.to_string()).font(k.ty.small).color(k.c.text_muted).truncate())
}

fn status_badge(status: Status, k: &Kit) -> El {
    row()
        .key("status")
        .gap(6.0)
        .center_y()
        .child(dot(status_color(status, k), 8.0))
        .child(text(status_label(status)).font(k.ty.small).color(k.c.text_muted))
}

fn messages(app: &App, channel: &Channel, k: &Kit) -> El {
    let mut list = col().key("messages").w_full().padding(16.0).gap(12.0);
    let history = app.core.messages(channel.id);
    if history.is_empty() {
        list = list
            .child(text(empty_hint(app, channel)).key("hint").font(k.ty.body).color(k.c.text_muted).wrap().w_full());
    }
    for entry in history {
        list = list.child(message::view(app, channel, entry, k));
    }
    // Agents that are busy but quiet: no text streaming in, no question waiting.
    let asking: Vec<AgentId> = app.core.permissions(channel.id).iter().map(|(a, _)| *a).collect();
    let quiet: Vec<String> = app
        .core
        .busy(channel.id)
        .into_iter()
        .filter(|(agent, _)| !asking.contains(agent) && !app.core.is_streaming_from(channel.id, *agent))
        .filter_map(|(agent, status)| {
            let agent = app.core.agent(agent)?;
            let waiting = app.core.queued(agent.id, channel.id);
            let more = if waiting > 0 { format!(" ({waiting} more waiting)") } else { String::new() };
            Some(match status {
                Status::Starting => format!("Starting {} for {}…{more}", provider_line(app, agent.id), agent.name()),
                _ => format!("{} is working…{more}", agent.name()),
            })
        })
        .collect();
    if !quiet.is_empty() {
        list = list
            .child(text(quiet.join("   ")).key("busy").font(k.ty.small).color(k.c.text_muted).px(12.0).wrap().w_full());
    }
    // Past what the window holds the list scrolls, following new text as it streams in.
    list.scroll(ScrollSpec { stick_bottom: true }).grow(1.0).min_h(0.0)
}

fn empty_hint(app: &App, channel: &Channel) -> String {
    match channel.kind {
        ChannelKind::Direct => {
            let Some(agent) = channel.spec.members.first().and_then(|&a| app.core.agent(a)) else {
                return String::new();
            };
            let folder = agent
                .spec
                .folder
                .file_name()
                .map_or_else(|| agent.spec.folder.display().to_string(), |n| n.to_string_lossy().into_owned());
            format!("Ask {0} something. {0} works in the “{folder}” folder.", agent.name())
        }
        ChannelKind::Group if channel.spec.members.is_empty() => {
            "No agents here yet. Press Edit to add some.".to_string()
        }
        ChannelKind::Group => {
            let names: Vec<String> = channel
                .spec
                .members
                .iter()
                .filter_map(|&a| app.core.agent(a))
                .map(|a| format!("@{}", a.name()))
                .collect();
            format!("Mention an agent to ask them: {}. They can hand work to each other here.", names.join(", "))
        }
    }
}

fn permission(agent: AgentId, agent_name: &str, request: &PermissionRequest, k: &Kit) -> El {
    let mut buttons = row().key(format!("permission-buttons-{}", agent.0)).gap(8.0);
    let first_allow = request.options.iter().position(|o| o.kind.allows());
    for (i, option) in request.options.iter().enumerate() {
        let id = option.id.clone();
        let variant = if Some(i) == first_allow { ButtonVariant::Submit } else { ButtonVariant::Neutral };
        buttons = buttons.child(
            Button::new(option.name.clone())
                .variant(variant)
                .on_press(move |s: &mut App| s.answer(agent, Some(id.clone())))
                .build(k)
                .key(format!("perm-{}-{}", agent.0, option.id)),
        );
    }
    let card = col()
        .key(format!("permission-{}", agent.0))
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

fn composer(app: &App, channel: &Channel, k: &Kit) -> El {
    let placeholder = match channel.kind {
        ChannelKind::Direct => format!("Message {}", channel.name()),
        ChannelKind::Group => format!("Message #{}, @mention agents", channel.name()),
    };
    let field = text_input(&app.composer, k.ty.body)
        .key("composer")
        .grow(1.0)
        .color(k.c.text_base)
        .placeholder(placeholder, k.c.text_faint)
        .on_edit(|s: &mut App| &mut s.composer)
        .on_submit(|s: &mut App, _| s.submit());
    let empty = app.composer.text.trim().is_empty();
    // Messages sent while agents work wait their turn, so Send stays; Stop appears beside it.
    let mut bar = row().key("composer-row").w_full().px(16.0).py(12.0).gap(8.0).center_y().child(
        row()
            .grow(1.0)
            .min_h(40.0)
            .px(12.0)
            .py(10.0)
            .radius(k.radius.lg)
            .fill(k.c.surface_raised)
            .border(1.0, k.c.border_weak)
            .child(field),
    );
    if !app.core.busy(channel.id).is_empty() {
        bar = bar.child(Button::new("Stop").variant(ButtonVariant::Neutral).on_press(App::stop).build(k).key("stop"));
    }
    bar = bar.child(
        Button::new("Send").variant(ButtonVariant::Submit).disabled(empty).on_press(App::submit).build(k).key("send"),
    );
    let mut composer = col().w_full();
    if let Some(hint) = &app.hint {
        composer =
            composer.child(text(hint.clone()).key("send-hint").font(k.ty.small).color(k.c.warning.fg).px(20.0).pt(6.0));
    }
    composer.child(bar)
}

/// The provider the agent runs on now, marked when it is the fallback.
pub fn provider_line(app: &App, agent: rtveli_core::model::AgentId) -> String {
    let provider = app.core.active_provider(agent).map(|p| p.describe()).unwrap_or_default();
    if app.core.on_fallback(agent) { format!("{provider}, fallback") } else { provider }
}

fn usage_label(usage: Usage) -> String {
    let short =
        |n: u64| if n >= 1_000_000 { format!("{:.1}M", n as f64 / 1e6) } else { format!("{:.1}k", n as f64 / 1e3) };
    format!("{} / {} tokens", short(usage.used), short(usage.size))
}
