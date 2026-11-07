//! A channel: header, the conversation, who's working, the agents' permission questions and the
//! composer. The conversation keeps to a readable width, centered.

use rtveli_core::model::{Agent, AgentId, Channel, ChannelKind, PermissionRequest, Timestamp};
use rtveli_core::{Status, Usage};
use rune::{El, ScrollSpec, col, row, spacer, text, text_input};
use rune_kit::glyphs::ARROW_RIGHT;
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit};

use super::{avatar, header_bar, message, separator, status_color, status_label};
use crate::app::{App, Suggestion};

/// The widest the conversation gets.
const COLUMN: f32 = 820.0;

pub fn view(app: &App, channel: &Channel, k: &Kit) -> El {
    let mut pane = col()
        .key("chat")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(header(app, channel, k))
        .child(separator(k))
        .child(conversation(app, channel, k));
    for (agent, request) in app.core.permissions(channel.id) {
        if let Some(agent) = app.core.agent(agent) {
            pane = pane.child(column(permission(app, agent, request, k)));
        }
    }
    // Files dropped anywhere on the chat are attached to the message being written.
    pane.child(column(composer(app, channel, k))).on_drop_files(|s: &mut App, paths, _| s.attach_files(paths))
}

/// Content at the conversation's width, centered in the pane.
fn column(content: El) -> El {
    row().w_full().justify_center().px(20.0).child(col().w_full().max_w(COLUMN).child(content))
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
    let subtitle = format!("{} · {}", provider_line(app, agent.id), super::tidy_path(&agent.spec.folder));
    let mut bar = header_bar("chat-header")
        .child(avatar::agent_with_status(app, id, status, 30.0, k.c.bg_base, k))
        .child(titles(agent.name(), &subtitle, k));
    if let Some(branch) = app.core.branch_of(id) {
        let pill = branch_pill(&branch, k)
            .role("button")
            .label(format!("Review {}'s changes", agent.name()))
            .focusable(true)
            .on_press(move |s: &mut App| s.open_changes(id));
        bar = bar.child(k.interactive(pill));
    }
    if let Some(usage) = app.core.usage(agent.id, channel.id) {
        bar = bar.child(text(usage_label(usage)).key("usage").font(k.ty.small).color(k.c.text_muted));
    }
    bar = bar.child(status_badge(status, k));
    if !app.core.place().can_manage() {
        return bar;
    }
    bar.child(
        Button::new("Edit")
            .variant(ButtonVariant::GhostMuted)
            .on_press(move |s: &mut App| s.edit_agent(id))
            .build(k)
            .key("edit-agent"),
    )
}

fn group_header(app: &App, channel: &Channel, k: &Kit) -> El {
    let topic = if channel.spec.topic.is_empty() { "No topic".to_string() } else { channel.spec.topic.clone() };
    let members: Vec<&Agent> = channel.spec.members.iter().filter_map(|&a| app.core.agent(a)).collect();
    let faces = members
        .iter()
        .take(4)
        .map(|a| avatar::agent_with_status(app, a.id, app.core.status(a.id, channel.id), 24.0, k.c.bg_base, k))
        .collect();
    let names: Vec<&str> = members.iter().map(|a| a.name()).collect();
    let stack = avatar::stack(faces, members.len(), 24.0, k).key("members").help(names.join(", "));
    let bar = header_bar("chat-header")
        .child(
            row()
                .size(30.0, 30.0)
                .radius(9.0)
                .fill(super::tone(k, 0.08))
                .center()
                .child(text("#").font(k.ty.ui_medium).color(k.c.text_muted)),
        )
        .child(titles(channel.name(), &topic, k))
        .child(stack);
    if !app.core.place().can_manage() {
        return bar;
    }
    bar.child(
        Button::new("Edit").variant(ButtonVariant::GhostMuted).on_press(App::edit_channel).build(k).key("edit-channel"),
    )
}

/// An isolated agent's branch and what it changed: `rtveli/ada  +12 −3`.
pub fn branch_pill(branch: &rtveli_core::BranchState, k: &Kit) -> El {
    let changes = branch.changes;
    let mut pill = row()
        .key("branch")
        .help(format!("{} files changed since it forked from {}", changes.files, branch.base))
        .gap(6.0)
        .center_y()
        .px(8.0)
        .py(3.0)
        .radius(10.0)
        .fill(super::tone(k, 0.06))
        .child(text(branch.name.clone()).font(k.ty.mono).color(k.c.text_muted));
    if changes.files > 0 {
        pill = pill
            .child(text(format!("+{}", changes.insertions)).font(k.ty.small).color(k.c.success.fg))
            .child(text(format!("\u{2212}{}", changes.deletions)).font(k.ty.small).color(k.c.danger.fg));
    }
    pill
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
        .px(8.0)
        .py(3.0)
        .radius(10.0)
        .fill(super::tone(k, 0.06))
        .child(super::dot(status_color(status, k), 7.0))
        .child(text(status_label(status)).font(k.ty.small).color(k.c.text_muted))
}

fn conversation(app: &App, channel: &Channel, k: &Kit) -> El {
    let history = app.core.messages(channel.id);
    let mut list = col().key("messages").w_full().max_w(COLUMN).py(20.0).gap(16.0);
    if history.is_empty() {
        list = list.child(empty_state(app, channel, k));
    }
    let me = app.core.place().me().map(|p| p.id);
    for block in message::blocks(history, me, Timestamp::now()) {
        list = list.child(message::view(app, channel, &block, k));
    }
    list = list.child(working(app, channel, k));
    // Past what the window holds the list scrolls, following new text as it streams in.
    row().w_full().justify_center().px(20.0).child(list).scroll(ScrollSpec { stick_bottom: true }).grow(1.0).min_h(0.0)
}

/// Agents that are busy but quiet (no text streaming in, no question waiting): their avatar and
/// a "working" bubble.
fn working(app: &App, channel: &Channel, k: &Kit) -> El {
    let asking: Vec<AgentId> = app.core.permissions(channel.id).iter().map(|(a, _)| *a).collect();
    let mut out = col().key("busy").w_full().gap(10.0);
    for (agent, status) in app.core.busy(channel.id) {
        if asking.contains(&agent) || app.core.is_streaming_from(channel.id, agent) {
            continue;
        }
        let Some(agent) = app.core.agent(agent) else { continue };
        let waiting = app.core.queued(agent.id, channel.id);
        let more = if waiting > 0 { format!(" · {waiting} more waiting") } else { String::new() };
        let doing = match status {
            Status::Starting => format!("Starting {}…{more}", provider_line(app, agent.id)),
            _ => format!("{} is working…{more}", agent.name()),
        };
        out = out.child(
            row().gap(12.0).center_y().child(avatar::agent(app, agent.id, 32.0)).child(
                row()
                    .gap(8.0)
                    .center_y()
                    .px(12.0)
                    .py(8.0)
                    .radius(16.0)
                    .fill(k.c.surface_weak)
                    .child(rune_kit::Spinner::new().size(12.0).color(k.c.text_muted).build(k))
                    .child(text(doing).font(k.ty.small).color(k.c.text_muted)),
            ),
        );
    }
    out
}

/// A channel with nothing in it yet: who's here, and a card for each agent that starts a message
/// to them.
fn empty_state(app: &App, channel: &Channel, k: &Kit) -> El {
    let members: Vec<&Agent> = channel.spec.members.iter().filter_map(|&a| app.core.agent(a)).collect();
    let (title, hint) = match channel.kind {
        ChannelKind::Direct => match members.first() {
            Some(agent) => (
                agent.name().to_string(),
                format!(
                    "Ask {0} something. {0} works in the \u{201c}{1}\u{201d} folder.",
                    agent.name(),
                    message::folder_name(&agent.spec.folder)
                ),
            ),
            None => (String::new(), String::new()),
        },
        ChannelKind::Group if members.is_empty() => {
            (format!("# {}", channel.name()), "No agents here yet. Press Edit to add some.".to_string())
        }
        ChannelKind::Group => {
            let names: Vec<String> = members.iter().map(|a| format!("@{}", a.name())).collect();
            (
                format!("# {}", channel.name()),
                format!("Mention an agent to ask them: {}. They can hand work to each other here.", names.join(", ")),
            )
        }
    };
    let mut cards = row().gap(10.0).flex_wrap().justify_center();
    for agent in &members {
        let id = agent.id;
        let role = agent.role();
        let card = col()
            .key(format!("start-{}", id.0))
            .role("button")
            .label(format!("Message {}", agent.name()))
            .focusable(true)
            .w(180.0)
            .padding(12.0)
            .gap(8.0)
            .radius(k.radius.lg)
            .border(1.0, k.c.border_weak)
            .child(avatar::agent(app, id, 32.0))
            .child(text(agent.name().to_string()).font(k.ty.ui_medium).color(k.c.text_base))
            .child(
                text(if role.is_empty() { provider_line(app, id) } else { role.to_string() })
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap()
                    .max_lines(2)
                    .w_full(),
            )
            .on_press(move |s: &mut App| s.mention(id));
        cards = cards.child(k.interactive(card));
    }
    col()
        .w_full()
        .pt(48.0)
        .gap(10.0)
        .items_center()
        .child(text(title).font(k.ty.body_medium).color(k.c.text_base))
        .child(text(hint).key("hint").font(k.ty.ui).color(k.c.text_muted).wrap().max_w(520.0))
        .child(cards.pt(14.0))
}

fn permission(app: &App, agent: &Agent, request: &PermissionRequest, k: &Kit) -> El {
    let id = agent.id;
    let mut buttons = row().key(format!("permission-buttons-{}", id.0)).gap(8.0).flex_wrap();
    let first_allow = request.options.iter().position(|o| o.kind.allows());
    for (i, option) in request.options.iter().enumerate() {
        let option_id = option.id.clone();
        let variant = if Some(i) == first_allow { ButtonVariant::Submit } else { ButtonVariant::Neutral };
        buttons = buttons.child(
            Button::new(option.name.clone())
                .variant(variant)
                .on_press(move |s: &mut App| s.answer(id, Some(option_id.clone())))
                .build(k)
                .key(format!("perm-{}-{}", id.0, option.id)),
        );
    }
    if app.core.place().can_manage() {
        let title = request.title.clone();
        buttons = buttons.child(
            Button::new(format!("Always allow for {}", agent.name()))
                .variant(ButtonVariant::GhostMuted)
                .help("Saves a rule: Rtveli says yes to this for it from now on, in every session.")
                .on_press(move |s: &mut App| s.always_allow(id, title.clone()))
                .build(k)
                .key(format!("perm-{}-rule", id.0)),
        );
    }
    row()
        .key(format!("permission-{}", id.0))
        .w_full()
        .mb(8.0)
        .padding(14.0)
        .gap(12.0)
        .radius(k.radius.lg)
        .fill(super::tone(k, 0.05))
        .border(1.0, k.c.warning.fg)
        .child(avatar::agent(app, id, 28.0))
        .child(
            col()
                .gap(8.0)
                .grow(1.0)
                .shrink()
                .child(text(format!("{} asks to", agent.name())).font(k.ty.small_medium).color(k.c.text_muted))
                .child(text(request.title.clone()).font(k.ty.mono).color(k.c.text_base).wrap().w_full())
                .child(buttons),
        )
}

/// Who a message here goes to, in a word.
fn route_hint(app: &App, channel: &Channel) -> String {
    match channel.kind {
        ChannelKind::Direct => match channel.spec.members.first().and_then(|&a| app.core.agent(a)) {
            Some(agent) => format!("Goes to {}.", agent.name()),
            None => String::new(),
        },
        ChannelKind::Group => match channel.spec.members.as_slice() {
            [] => "Nobody's here to answer yet.".into(),
            [only] => match app.core.agent(*only) {
                Some(agent) => format!("Goes to {}. Type @ to reach someone else.", agent.name()),
                None => String::new(),
            },
            _ => "Type @ to ask an agent (@all for everyone) or to name a file.".into(),
        },
    }
}

fn composer(app: &App, channel: &Channel, k: &Kit) -> El {
    let placeholder = match channel.kind {
        ChannelKind::Direct => format!("Message {}", channel.name()),
        ChannelKind::Group => format!("Message #{}", channel.name()),
    };
    let field = text_input(&app.composer, k.ty.body)
        .key("composer")
        .w_full()
        .color(k.c.text_base)
        .placeholder(placeholder, k.c.text_faint)
        .on_edit(|s: &mut App| &mut s.composer)
        .on_input_key(|s: &mut App, key, _| s.suggest_key(key))
        .on_submit(|s: &mut App, _| s.submit());
    let empty = app.composer.text.trim().is_empty() && app.attaching.is_empty();
    let mut actions = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            IconButton::new(&super::icons::PAPERCLIP)
                .variant(IconButtonVariant::Ghost)
                .label("Attach a file")
                .help("Attach a file (or drop it here)")
                .on_press_tx(App::choose_attachment)
                .build(k)
                .key("attach"),
        )
        .child(text(route_hint(app, channel)).key("route").font(k.ty.small).color(k.c.text_faint).truncate().shrink())
        .child(spacer());
    // Messages sent while agents work wait their turn, so Send stays; Stop appears beside it.
    if !app.core.busy(channel.id).is_empty() {
        actions = actions
            .child(Button::new("Stop").variant(ButtonVariant::GhostMuted).on_press(App::stop).build(k).key("stop"));
    }
    actions = actions.child(
        IconButton::new(&ARROW_RIGHT)
            .variant(IconButtonVariant::Submit)
            .label("Send")
            .help("Send (Return)")
            .disabled(empty)
            .on_press(App::submit)
            .build(k)
            .key("send"),
    );
    let mut out = col().w_full().pb(16.0).gap(6.0);
    if let Some(list) = suggestions(app, k) {
        out = out.child(list);
    }
    if let Some(hint) = &app.hint {
        out = out.child(text(hint.clone()).key("send-hint").font(k.ty.small).color(k.c.warning.fg).px(4.0));
    }
    out.child(
        col()
            .key("composer-box")
            .w_full()
            .px(14.0)
            .pt(12.0)
            .pb(8.0)
            .gap(8.0)
            .radius(16.0)
            .fill(super::tone(k, 0.035))
            .border(1.0, k.c.border_weak)
            .child(attaching(app, k))
            .child(field)
            .child(actions),
    )
}

/// After an `@`: the agents and files it could be, the chosen one marked.
fn suggestions(app: &App, k: &Kit) -> Option<El> {
    let items = app.suggestions();
    if items.is_empty() {
        return None;
    }
    let chosen = app.suggest.chosen.min(items.len() - 1);
    let mut list = col()
        .key("suggestions")
        .role("listbox")
        .w_full()
        .padding(4.0)
        .gap(1.0)
        .radius(12.0)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_weak);
    for (i, item) in items.iter().enumerate() {
        let (face, label, detail) = match item {
            Suggestion::Agent(agent, name) => (avatar::agent(app, *agent, 20.0), name.clone(), "Agent"),
            Suggestion::All => {
                (rune::icon(&super::icons::AGENTS, 16.0).color(k.c.text_muted), "all".into(), "Everyone here")
            }
            Suggestion::File(path) => {
                (rune::icon(&rune_kit::glyphs::FILE, 14.0).color(k.c.text_muted), path.clone(), "File")
            }
            Suggestion::Skill(name, about) => {
                let about = if about.is_empty() { "Skill" } else { about.as_str() };
                (rune::icon(&rune_kit::glyphs::SPARKLE, 14.0).color(k.c.text_muted), format!("/{name}"), about)
            }
        };
        let line = row()
            .key(format!("suggest-{i}"))
            .role("option")
            .label(label.clone())
            .w_full()
            .px(8.0)
            .py(5.0)
            .gap(8.0)
            .radius(8.0)
            .center_y()
            .child(row().size(20.0, 20.0).center().child(face))
            .child(text(label).font(k.ty.ui).color(k.c.text_base).truncate().grow(1.0).shrink())
            .child(text(detail).font(k.ty.small).color(k.c.text_faint))
            .on_press(move |s: &mut App| s.accept_suggestion(i));
        list = list.child(if i == chosen { line.fill(super::tone(k, 0.08)) } else { k.interactive(line) });
    }
    Some(list)
}

/// The files attached to the message being written, each with a way to take it off.
fn attaching(app: &App, k: &Kit) -> El {
    let mut chips = row().key("attaching").w_full().gap(6.0).flex_wrap();
    for attachment in &app.attaching {
        let id = attachment.id;
        let remove = IconButton::new(&rune_kit::glyphs::CLOSE)
            .variant(IconButtonVariant::Ghost)
            .label(format!("Remove {}", attachment.name))
            .on_press(move |s: &mut App| s.remove_attachment(id))
            .build(k)
            .key(format!("attaching-remove-{}", id.0));
        chips = chips.child(message::attachment_chip(attachment, k).key(format!("attaching-{}", id.0)).child(remove));
    }
    chips
}

/// The provider the agent runs on now, marked when it is the fallback.
pub fn provider_line(app: &App, agent: AgentId) -> String {
    let provider = app.core.active_provider(agent).map(|p| p.describe()).unwrap_or_default();
    if app.core.on_fallback(agent) { format!("{provider}, fallback") } else { provider }
}

fn usage_label(usage: Usage) -> String {
    let short =
        |n: u64| if n >= 1_000_000 { format!("{:.1}M", n as f64 / 1e6) } else { format!("{:.1}k", n as f64 / 1e3) };
    format!("{} / {} tokens", short(usage.used), short(usage.size))
}
