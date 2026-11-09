//! A channel: header, the conversation, who's working, the agents' permission questions and the
//! composer. The conversation keeps to a readable width, centered.

use rtveli_core::model::{Agent, AgentId, Channel, ChannelKind, PermissionRequest, Timestamp};
use rtveli_core::{Status, Usage};
use rtveli_i18n::{tr, trf, trn};
use rune::{El, ScrollSpec, col, row, spacer, text, text_input};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit};

use super::{avatar, header_bar, message, separator, status_label};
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
        .child(conversation(app, channel, k))
        .child(jump_line(app, k));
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
    let subtitle = format!("{} \u{b7} {}", provider_line(app, agent.id), tr(status_label(status)));
    let mut bar = leading(app, header_bar("chat-header"), k)
        .child(avatar::agent_with_status(app, id, status, 30.0, k.c.bg_base, k))
        .child(titles(agent.name(), &subtitle, k));
    if let Some(branch) = app.core.branch_of(id) {
        let pill = branch_pill(&branch, k)
            .role("button")
            .label(trf("Review {name}'s changes", &[("name", agent.name())]))
            .focusable(true)
            .on_press(move |s: &mut App| s.open_changes(id));
        bar = bar.child(k.interactive(pill));
    }
    bar.child(super::panes::right_toggle(app, k))
}

fn group_header(app: &App, channel: &Channel, k: &Kit) -> El {
    let topic = if channel.spec.topic.is_empty() { tr("No topic") } else { channel.spec.topic.clone() };
    let members: Vec<&Agent> = channel.spec.members.iter().filter_map(|&a| app.core.agent(a)).collect();
    let faces = members
        .iter()
        .take(4)
        .map(|a| avatar::agent_with_status(app, a.id, app.core.status(a.id, channel.id), 24.0, k.c.bg_base, k))
        .collect();
    let names: Vec<&str> = members.iter().map(|a| a.name()).collect();
    let stack = avatar::stack(faces, members.len(), 24.0, k).key("member-faces").help(names.join(", "));
    leading(app, header_bar("chat-header"), k)
        .child(
            row()
                .size(30.0, 30.0)
                .radius(9.0)
                .fill(super::tone(k, 0.08))
                .center()
                .child(rune::icon(&super::icons::HASH, 16.0).color(k.c.text_muted)),
        )
        .child(titles(channel.name(), &topic, k))
        .child(stack)
        .child(super::panes::right_toggle(app, k))
}

/// With the list folded away, the button that brings it back starts the header.
fn leading(app: &App, bar: El, k: &Kit) -> El {
    if app.left.is_open() { bar } else { bar.child(super::panes::left_toggle(app, k)) }
}

/// An isolated agent's branch and what it changed: `rtveli/ada  +12 −3`.
pub fn branch_pill(branch: &rtveli_core::BranchState, k: &Kit) -> El {
    let changes = branch.changes;
    let mut pill = row()
        .key("branch")
        .help(trn(
            u64::from(changes.files),
            "{n} file changed since it forked from {base}",
            "{n} files changed since it forked from {base}",
            &[("base", &branch.base)],
        ))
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

fn conversation(app: &App, channel: &Channel, k: &Kit) -> El {
    let history = app.core.messages(channel.id);
    let mut list = col().key("messages").w_full().max_w(COLUMN).py(20.0).gap(16.0);
    if app.core.has_earlier(channel.id) {
        list = list.child(earlier(k));
    }
    if history.is_empty() {
        list = list.child(empty_state(app, channel, k));
    }
    let me = app.core.place().me().map(|p| p.id);
    let blocks = message::blocks(history, me, Timestamp::now());
    let said = message::said(app, channel, &blocks);
    for (block, said) in blocks.iter().zip(said) {
        list = list.child(message::view(app, channel, block, said, k));
        if let Some(plan) = super::plan::view(app, &message::ids(block), k) {
            list = list.child(plan);
        }
    }
    list = list.child(working(app, channel, k));
    // Past what the window holds the list scrolls, following new text as it streams in. The list
    // keeps its own height (not stretched to the window's), so the scroller knows how far it goes.
    row()
        .key("conversation")
        .w_full()
        .justify_center()
        .items_start()
        .px(20.0)
        .child(list)
        .scroll(ScrollSpec { stick_bottom: true })
        .on_at_bottom(|s: &mut App, at| s.scrolled(at))
        .grow(1.0)
        .min_h(0.0)
}

/// Older messages are there: they come as this row scrolls into view, or on a press.
fn earlier(k: &Kit) -> El {
    let row = row()
        .key("earlier")
        .role("button")
        .label(tr("Earlier messages"))
        .focusable(true)
        .w_full()
        .h(32.0)
        .gap(6.0)
        .radius(8.0)
        .justify_center()
        .center_y()
        .child(rune::icon(&super::icons::ARROW_UP, 14.0).color(k.c.text_muted))
        .child(text(tr("Earlier messages")).font(k.ty.small_medium).color(k.c.text_muted))
        .on_press_tx(App::load_earlier)
        .on_visible(|s: &mut App, shown, tx| {
            if shown {
                s.load_earlier(tx);
            }
        });
    k.interactive(row)
}

/// A line of no height under the conversation: the jump button floats just above it.
fn jump_line(app: &App, k: &Kit) -> El {
    let line = row().w_full().h(0.0);
    if app.at_bottom { line } else { line.child(jump(app, k).pin(None, Some(-44.0), Some(24.0), None)) }
}

/// Back to the newest message, with how many came since you scrolled up.
fn jump(app: &App, k: &Kit) -> El {
    let unseen = app.unseen();
    let mut button = row()
        .key("jump-latest")
        .role("button")
        .label(tr("Jump to the latest"))
        .help(tr("Jump to the latest"))
        .focusable(true)
        .h(32.0)
        .px(10.0)
        .gap(6.0)
        .radius(16.0)
        .center_y()
        .fill(k.c.surface_raised)
        .border(1.0, k.c.border_weak)
        .shadow(4.0, 12.0, rune::Color::BLACK.alpha(0.18))
        .child(rune::icon(&super::icons::ARROW_DOWN, 15.0).color(k.c.text_base))
        .on_press_tx(App::jump_to_latest);
    if unseen > 0 {
        button = button
            .child(text(trn(unseen as u64, "{n} new", "{n} new", &[])).font(k.ty.small_medium).color(k.c.text_base));
    }
    k.interactive(button)
}

/// A message's menu, while a right-click has it open: the same actions as its hover strip.
pub fn menu_overlays(app: &App, k: &Kit) -> Vec<El> {
    let Some(menu) = &app.menu else { return Vec::new() };
    let said = menu.said.clone();
    let anchor = said.anchor;
    let mut m = rune_kit::context_menu("message-menu", rune::el(), Some(menu.at)).on_close(App::close_menu);
    if !said.text.is_empty() {
        let text = said.text.clone();
        let key = format!("copy-{}", anchor.0);
        m = m.item(
            rune_kit::MenuItem::new(tr("Copy"))
                .icon(&super::icons::COPY)
                .on_select_tx(move |s: &mut App, tx| s.copy(key.clone(), &text, tx)),
        );
        let quoted = said.text.clone();
        m = m.item(
            rune_kit::MenuItem::new(tr("Quote"))
                .icon(&super::icons::QUOTE)
                .on_select(move |s: &mut App| s.quote(&quoted)),
        );
    }
    if let Some(message) = said.reply {
        m = m.item(
            rune_kit::MenuItem::new(tr("Reply"))
                .icon(&super::icons::REPLY)
                .on_select(move |s: &mut App| s.reply_to(message)),
        );
    }
    if let Some(again) = said.retry.clone() {
        m = m.item(
            rune_kit::MenuItem::new(tr("Ask again"))
                .icon(&super::icons::ROTATE_CCW)
                .on_select(move |s: &mut App| s.retry(again.clone())),
        );
    }
    if let Some(mine) = said.edit.clone() {
        m = m.item(
            rune_kit::MenuItem::new(tr("Edit"))
                .icon(&super::icons::PENCIL)
                .on_select(move |s: &mut App| s.begin_edit(anchor, &mine)),
        );
    }
    let mut layer = Vec::new();
    let _ = m.build(k, &mut layer);
    layer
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
        let mut doing = match status {
            Status::Starting => trf("Starting {provider}…", &[("provider", &provider_line(app, agent.id))]),
            _ => trf("{name} is working…", &[("name", agent.name())]),
        };
        if waiting > 0 {
            let more = trn(waiting as u64, "{n} more waiting", "{n} more waiting", &[]);
            doing = format!("{doing} \u{b7} {more}");
        }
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
    // Agents whose work waits on a budget.
    for &agent in &channel.spec.members {
        let waiting = app.core.queued(agent, channel.id);
        let Some(reason) = app.core.budget_hold(agent).filter(|_| waiting > 0) else { continue };
        let Some(agent) = app.core.agent(agent) else { continue };
        let id = agent.id;
        let what = trn(waiting as u64, "{n} thing waits.", "{n} things wait.", &[]);
        let mut bubble = row()
            .gap(10.0)
            .center_y()
            .pl(12.0)
            .pr(6.0)
            .py(6.0)
            .radius(16.0)
            .fill(k.c.warning.bg)
            .child(rune::icon(&super::icons::CHART_COLUMN, 14.0).color(k.c.warning.fg))
            .child(text(format!("{reason} {what}")).font(k.ty.small).color(k.c.text_base).wrap().shrink());
        if app.core.place().can_manage() {
            bubble = bubble.child(
                rune_kit::Button::new(tr("Continue once"))
                    .on_press(move |s: &mut App| s.continue_once(id))
                    .build(k)
                    .key(format!("continue-once-{}", id.0)),
            );
        }
        out = out.child(
            row().key(format!("held-{}", id.0)).gap(12.0).center_y().child(avatar::agent(app, id, 32.0)).child(bubble),
        );
    }
    // Agents that stopped mid-work twice and wait for someone to start them again.
    for &agent in &channel.spec.members {
        let waiting = app.core.queued(agent, channel.id);
        if waiting == 0 || app.core.status(agent, channel.id) != Status::Stopped {
            continue;
        }
        let Some(agent) = app.core.agent(agent) else { continue };
        let id = agent.id;
        let channel_id = channel.id;
        let said = if waiting == 1 {
            trf("{name} stopped. What it was doing waits.", &[("name", agent.name())])
        } else {
            trn(
                waiting as u64,
                "{name} stopped. {n} thing waits.",
                "{name} stopped. {n} things wait.",
                &[("name", agent.name())],
            )
        };
        out = out.child(
            row().key(format!("stopped-{}", id.0)).gap(12.0).center_y().child(avatar::agent(app, id, 32.0)).child(
                row()
                    .gap(10.0)
                    .center_y()
                    .pl(12.0)
                    .pr(6.0)
                    .py(6.0)
                    .radius(16.0)
                    .fill(k.c.danger.bg)
                    .child(rune::icon(&super::icons::CIRCLE_ALERT, 14.0).color(k.c.danger.fg))
                    .child(text(said).font(k.ty.small).color(k.c.text_base))
                    .child(
                        rune_kit::Button::new(tr("Restart"))
                            .icon(&super::icons::ROTATE_CCW)
                            .on_press(move |s: &mut App| s.restart_agent(id, channel_id))
                            .build(k)
                            .key(format!("restart-{}", id.0)),
                    ),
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
                trf(
                    "Ask {name} something. {name} works in the \u{201c}{folder}\u{201d} folder.",
                    &[("name", agent.name()), ("folder", &message::folder_name(&agent.spec.folder))],
                ),
            ),
            None => (String::new(), String::new()),
        },
        ChannelKind::Group if members.is_empty() => {
            (format!("# {}", channel.name()), tr("No agents here yet. Press Edit to add some."))
        }
        ChannelKind::Group => {
            let names: Vec<String> = members.iter().map(|a| format!("@{}", a.name())).collect();
            let lead = channel.spec.lead.and_then(|l| app.core.agent(l));
            let hint = match lead {
                Some(lead) => trf(
                    "Write here and {lead} takes it: it leads, and splits bigger work into tasks for the others. \
                     Or mention someone: {names}.",
                    &[("lead", lead.name()), ("names", &names.join(", "))],
                ),
                None => trf(
                    "Mention an agent to ask them: {names}. They can hand work to each other here.",
                    &[("names", &names.join(", "))],
                ),
            };
            (format!("# {}", channel.name()), hint)
        }
    };
    let mut cards = row().gap(10.0).flex_wrap().justify_center();
    for agent in &members {
        let id = agent.id;
        let role = agent.role();
        let card = col()
            .key(format!("start-{}", id.0))
            .role("button")
            .label(trf("Message {name}", &[("name", agent.name())]))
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
            Button::new(trf("Always allow for {name}", &[("name", agent.name())]))
                .variant(ButtonVariant::GhostMuted)
                .help(tr("Saves a rule: Rtveli says yes to this for it from now on, in every session."))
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
                .child(
                    text(trf("{name} asks to", &[("name", agent.name())]))
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted),
                )
                .child(text(request.title.clone()).font(k.ty.mono).color(k.c.text_base).wrap().w_full())
                .child(buttons),
        )
}

/// Who a message here goes to, in a word.
fn route_hint(app: &App, channel: &Channel) -> String {
    // A reply to an agent here goes to it, unless the message names someone.
    if channel.kind == ChannelKind::Group
        && let Some(reply) = &app.replying
        && let Some(agent) =
            app.core.messages(channel.id).iter().find(|m| m.id == reply.message).and_then(|m| m.author.agent())
        && channel.spec.members.contains(&agent)
    {
        return trf(
            "Goes to {name}, whose message it answers. Type @ to reach someone else.",
            &[("name", &reply.author)],
        );
    }
    match channel.kind {
        ChannelKind::Direct => match channel.spec.members.first().and_then(|&a| app.core.agent(a)) {
            Some(agent) => trf("Goes to {name}.", &[("name", agent.name())]),
            None => String::new(),
        },
        ChannelKind::Group => match channel.spec.members.as_slice() {
            [] => tr("Nobody's here to answer yet."),
            _ if channel.spec.lead.is_some() => match channel.spec.lead.and_then(|l| app.core.agent(l)) {
                Some(lead) => trf("Goes to {name}, who leads. Type @ to reach someone else.", &[("name", lead.name())]),
                None => String::new(),
            },
            [only] => match app.core.agent(*only) {
                Some(agent) => trf("Goes to {name}. Type @ to reach someone else.", &[("name", agent.name())]),
                None => String::new(),
            },
            _ => tr("Type @ to ask an agent (@all for everyone) or to name a file."),
        },
    }
}

/// What the message being written answers, with a way out of answering.
fn replying(app: &App, k: &Kit) -> Option<El> {
    let reply = app.replying.as_ref()?;
    Some(
        row()
            .key("replying")
            .w_full()
            .gap(8.0)
            .pl(10.0)
            .py(4.0)
            .center_y()
            .radius(k.radius.md)
            .fill(k.c.info.bg)
            .child(rune::icon(&super::icons::REPLY, 13.0).color(k.c.info.fg))
            .child(
                text(trf("Replying to {name}", &[("name", &reply.author)]))
                    .font(k.ty.small_medium)
                    .color(k.c.text_base),
            )
            .child(text(reply.text.clone()).font(k.ty.small).color(k.c.text_muted).truncate().grow(1.0).shrink())
            .child(
                IconButton::new(&super::icons::X)
                    .variant(IconButtonVariant::GhostMuted)
                    .label(tr("Don't reply"))
                    .help(tr("Don't reply (Esc)"))
                    .on_press(App::cancel_reply)
                    .build(k)
                    .key("replying-cancel"),
            ),
    )
}

fn composer(app: &App, channel: &Channel, k: &Kit) -> El {
    let placeholder = match channel.kind {
        ChannelKind::Direct => trf("Message {name}", &[("name", channel.name())]),
        ChannelKind::Group => trf("Message #{name}", &[("name", channel.name())]),
    };
    let field = text_input(&app.composer, k.ty.body)
        .key("composer")
        .w_full()
        .color(k.c.text_base)
        .placeholder(placeholder, k.c.text_faint)
        .on_edit(|s: &mut App| &mut s.composer)
        .on_input_key(|s: &mut App, key, _| s.composer_key(key))
        .on_input_paste(|s: &mut App, content, _| s.paste(content))
        .on_submit(|s: &mut App, _| s.submit());
    let empty = app.composer.text.trim().is_empty() && app.attaching.is_empty();
    let mut actions = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            IconButton::new(&super::icons::PAPERCLIP)
                .variant(IconButtonVariant::Ghost)
                .label(tr("Attach a file"))
                .help(tr("Attach a file (or drop it here)"))
                .on_press_tx(App::choose_attachment)
                .build(k)
                .key("attach"),
        )
        .child(text(route_hint(app, channel)).key("route").font(k.ty.small).color(k.c.text_faint).truncate().shrink())
        .child(spacer());
    // Messages sent while agents work wait their turn, so Send stays; Stop appears beside it.
    if !app.core.busy(channel.id).is_empty() {
        actions = actions
            .child(Button::new(tr("Stop")).variant(ButtonVariant::GhostMuted).on_press(App::stop).build(k).key("stop"));
    }
    actions = actions.child(
        IconButton::new(&super::icons::ARROW_UP)
            .variant(IconButtonVariant::Submit)
            .label(tr("Send"))
            .help(tr("Send (Return)"))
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
            .children(replying(app, k))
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
            Suggestion::Agent(agent, name) => (avatar::agent(app, *agent, 20.0), name.clone(), tr("Agent")),
            Suggestion::All => {
                (rune::icon(&super::icons::USERS, 16.0).color(k.c.text_muted), "all".into(), tr("Everyone here"))
            }
            Suggestion::File(path) => {
                (rune::icon(&rune_kit::glyphs::FILE, 14.0).color(k.c.text_muted), path.clone(), tr("File"))
            }
            Suggestion::Skill(name, about) => {
                let about = if about.is_empty() { tr("Skill") } else { about.clone() };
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
        let remove = IconButton::new(&super::icons::X)
            .variant(IconButtonVariant::Ghost)
            .label(trf("Remove {name}", &[("name", &attachment.name)]))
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
    if app.core.on_fallback(agent) { trf("{provider}, fallback", &[("provider", &provider)]) } else { provider }
}

pub fn usage_label(usage: Usage) -> String {
    let short =
        |n: u64| if n >= 1_000_000 { format!("{:.1}M", n as f64 / 1e6) } else { format!("{:.1}k", n as f64 / 1e3) };
    trf("{used} / {size} tokens", &[("used", &short(usage.used)), ("size", &short(usage.size))])
}
