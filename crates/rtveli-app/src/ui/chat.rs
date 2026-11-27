//! A channel: header, the conversation, who's working, the agents' permission questions, the
//! strip of who's doing what, and the composer. The conversation keeps to a readable width, centered.

use rtveli_core::Usage;
use rtveli_core::model::{Agent, AgentId, Channel, ChannelKind, PermissionRequest, Timestamp};
use rtveli_i18n::{tr, trf, trn};
use rune::{El, ScrollSpec, col, row, spacer, text, text_input};
use rune_kit::{
    Button, ButtonVariant, IconButton, IconButtonVariant, Kit, Menu, MenuItem, Placement, PopupItem, PopupList,
    ScrollBar,
};

use super::{avatar, header_bar, message, separator, status_label, style};
use crate::app::{App, Steering, Suggestion};

/// The widest the conversation gets.
pub(super) const COLUMN: f32 = super::style::READING;

pub fn view(app: &App, channel: &Channel, k: &Kit) -> El {
    let mut pane = col()
        .key("chat")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(header(app, channel, k))
        .child(separator(k))
        .child(conversation(app, channel, k))
        .child(jump_line(app, k))
        .child(super::aside::line(app, channel, k));
    for (agent, request) in app.core.permissions(channel.id) {
        if let Some(agent) = app.core.agent(agent) {
            pane = pane.child(column(permission(app, agent, request, k)));
        }
    }
    for (agent, site) in app.core.page_sites(channel.id) {
        if let Some(agent) = app.core.agent(agent) {
            pane = pane.child(column(page_site(app, agent, channel.id, &site, k)));
        }
    }
    for (agent, said) in super::activity::in_browser(app, channel) {
        if let Some(agent) = app.core.agent(agent) {
            pane = pane.child(column(in_browser(app, agent, &said, k)));
        }
    }
    if let Some(strip) = super::activity::strip(app, channel, k) {
        pane = pane.child(column(strip));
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
    // What it runs on may be cut; how it is never is: it's the part people look for.
    let subtitle = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(text(provider_line(app, agent.id)).font(k.ty.small).color(k.c.text_muted).truncate().shrink())
        .child(super::dot(super::status_color(status, k), 6.0))
        .child(text(tr(status_label(status))).key("chat-status").font(k.ty.small).color(k.c.text_muted));
    let mut bar = header_bar("chat-header")
        .child(avatar::agent_with_status(app, id, status, style::FACE_LIST, k.c.bg_base, k))
        .child(titles(agent.name(), subtitle, k));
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
    header_bar("chat-header")
        .child(style::icon_tile(&super::icons::HASH, style::FACE_LIST, k))
        .child(titles(channel.name(), text(topic).font(k.ty.small).color(k.c.text_muted).truncate(), k))
        .child(stack)
        .child(super::panes::right_toggle(app, k))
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
        .px(style::S)
        .h(22.0)
        .radius(style::R_CHIP)
        .fill(style::bubble(k))
        .child(text(branch.name.clone()).font(k.ty.mono).color(k.c.text_muted));
    if changes.files > 0 {
        pill = pill
            .child(text(format!("+{}", changes.insertions)).font(k.ty.small).color(k.c.success.fg))
            .child(text(format!("\u{2212}{}", changes.deletions)).font(k.ty.small).color(k.c.danger.fg));
    }
    pill
}

fn titles(title: &str, subtitle: El, k: &Kit) -> El {
    col()
        .gap(1.0)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(text(title.to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
        .child(subtitle)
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
    let threads = app.core.threads(channel.id);
    for (block, said) in blocks.iter().zip(said) {
        list = list.child(message::view(app, channel, block, said, k));
        let ids = message::ids(block);
        if let Some(plan) = super::plan::view(app, &ids, k) {
            list = list.child(plan);
        }
        // Threads that started from it, as the plan is drawn from its tasks.
        let mine = matches!(block, message::Block::Mine(_));
        if let Some(lines) = super::thread::lines(app, &threads, &ids, mine, k) {
            list = list.child(lines.mt(-8.0));
        }
    }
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
        .on_layout(|s: &mut App, [_, _, _, height]| s.conversation_resized(height))
        .grow(1.0)
        .min_h(0.0)
        .scroll_bar(k)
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
    let mut button = style::lift(row())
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
        .child(rune::icon(&super::icons::ARROW_DOWN, 15.0).color(k.c.text_base))
        .on_press_tx(App::jump_to_latest);
    if unseen > 0 {
        button = button
            .child(text(trn(unseen as u64, "{n} new", "{n} new", &[])).font(k.ty.small_medium).color(k.c.text_base));
    }
    k.interactive(button)
}

/// A channel with nothing in it yet: who's here, and a card for each agent that starts a message
/// to them.
fn empty_state(app: &App, channel: &Channel, k: &Kit) -> El {
    let members: Vec<&Agent> = channel.spec.members.iter().filter_map(|&a| app.core.agent(a)).collect();
    let (title, hint) = match channel.kind {
        ChannelKind::Direct => match members.first() {
            // A member can't ask it: it says so, rather than inviting a question.
            Some(agent) if app.owners_only_chat(channel).is_some() => (
                agent.name().to_string(),
                trf("Only owners may ask {name}. What they ask shows here.", &[("name", agent.name())]),
            ),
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
        .child(text(title).font(super::title(k)).color(k.c.text_base))
        .child(text(hint).key("hint").font(k.ty.ui).color(k.c.text_muted).wrap().max_w(520.0))
        .child(cards.pt(14.0))
}

fn permission(app: &App, agent: &Agent, request: &PermissionRequest, k: &Kit) -> El {
    let id = agent.id;
    let mut buttons = row().key(format!("permission-buttons-{}", id.0)).gap(style::S).flex_wrap().center_y();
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
    // A strip across the top says who asks; the request and the answers sit under it.
    let head = row()
        .w_full()
        .px(style::M)
        .py(style::S)
        .gap(style::S)
        .center_y()
        .fill(k.c.warning.bg)
        .child(rune::icon(&super::icons::CIRCLE_ALERT, 14.0).color(k.c.warning.fg))
        .child(avatar::agent(app, id, style::FACE_INLINE))
        .child(
            text(trf("{name} asks to", &[("name", agent.name())]))
                .font(k.ty.small_medium)
                .color(k.c.text_base)
                .truncate()
                .shrink(),
        );
    col()
        .key(format!("permission-{}", id.0))
        .w_full()
        .mb(style::S)
        .radius(style::R_CARD)
        .clip_rounded(style::R_CARD)
        .fill(style::subtle(k))
        .border(1.0, k.c.warning.border)
        .child(head)
        .child(
            col()
                .w_full()
                .padding(style::M)
                .gap(style::M)
                .child(text(request.title.clone()).font(k.ty.mono).color(k.c.text_base).wrap().w_full())
                .child(if app.may_ask(id) {
                    buttons
                } else {
                    style::owners_only(format!("perm-{}-owners-only", id.0), agent.name(), k)
                }),
        )
}

/// An agent waiting for the person in their browser: what it asked them to do there. Nothing to
/// press here, since Continue is on the page; Stop in the strip ends the wait.
fn in_browser(app: &App, agent: &Agent, said: &str, k: &Kit) -> El {
    let id = agent.id;
    let head = row()
        .w_full()
        .px(style::M)
        .py(style::S)
        .gap(style::S)
        .center_y()
        .fill(k.c.warning.bg)
        .child(rune::icon(&super::icons::CIRCLE_ALERT, 14.0).color(k.c.warning.fg))
        .child(avatar::agent(app, id, style::FACE_INLINE))
        .child(
            text(trf("{name} is waiting for you in the browser", &[("name", agent.name())]))
                .font(k.ty.small_medium)
                .color(k.c.text_base)
                .truncate()
                .shrink(),
        );
    let mut body = col().w_full().padding(style::M).gap(style::S);
    // What the agent asked says what to do; when it said nothing, say where Continue is.
    body = body.child(if said.is_empty() {
        text(tr("Finish there, then press Continue on the page.")).font(k.ty.ui).color(k.c.text_muted).wrap().w_full()
    } else {
        text(said.to_string()).font(k.ty.ui).color(k.c.text_base).wrap().w_full()
    });
    col()
        .key(format!("in-browser-{}", id.0))
        .w_full()
        .mb(style::S)
        .radius(style::R_CARD)
        .clip_rounded(style::R_CARD)
        .fill(style::subtle(k))
        .border(1.0, k.c.warning.border)
        .child(head)
        .child(body)
}

/// An agent asks to open pages on a site in the browser panel: a yes once, always, or no.
fn page_site(app: &App, agent: &Agent, channel: rtveli_core::model::ChannelId, site: &str, k: &Kit) -> El {
    let id = agent.id;
    let head = row()
        .w_full()
        .px(style::M)
        .py(style::S)
        .gap(style::S)
        .center_y()
        .fill(k.c.warning.bg)
        .child(rune::icon(&super::icons::GLOBE, 14.0).color(k.c.warning.fg))
        .child(avatar::agent(app, id, style::FACE_INLINE))
        .child(
            text(trf("{name} asks to open pages on {site}", &[("name", agent.name()), ("site", site)]))
                .font(k.ty.small_medium)
                .color(k.c.text_base)
                .truncate()
                .shrink(),
        );
    let key = format!("site-{}", id.0);
    col()
        .key(key.clone())
        .w_full()
        .mb(style::S)
        .radius(style::R_CARD)
        .clip_rounded(style::R_CARD)
        .fill(style::subtle(k))
        .border(1.0, k.c.warning.border)
        .child(head)
        .child(
            col()
                .w_full()
                .padding(style::M)
                .gap(style::S)
                .child(
                    text(tr("In the browser panel, beside the chat. You can see what it does there."))
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .wrap()
                        .w_full(),
                )
                .child(super::needs::site_buttons(app, &key, channel, id, site, k)),
        )
}

/// Who a message here goes to, in a word; while it goes to an agent at work, what Return and
/// ⌘Return do with it.
fn route_hint(app: &App, channel: &Channel) -> String {
    let name = |agent: AgentId| app.core.agent(agent).map(|a| a.name().to_string()).unwrap_or_default();
    if let Some(agent) = app.owners_only_chat(channel).or_else(|| app.owners_only_route()) {
        return trf("Only owners may ask {name}.", &[("name", &name(agent))]);
    }
    if app.composer_thread {
        return match (app.composer_thread_blocked(), app.chip_agent()) {
            (Some(why), _) => tr(why),
            (None, Some(agent)) => trf("Starts a thread with {name}. The chat stays free.", &[("name", &name(agent))]),
            (None, None) => String::new(),
        };
    }
    match app.steering() {
        Some(Steering::Ready(agent)) => {
            return trf(
                "{name} is working: Return puts this in the queue, {keys} adds it to the work under way, {thread} \
                 starts a thread.",
                &[
                    ("name", &name(agent)),
                    ("keys", &super::shortcuts::keys("⌘Return")),
                    ("thread", &super::shortcuts::keys("⇧⌘Return")),
                ],
            );
        }
        Some(Steering::Step(agent, workflow)) => {
            return trf(
                "{name} is on a step of “{workflow}”, so this waits its turn.",
                &[("name", &name(agent)), ("workflow", &workflow)],
            );
        }
        Some(Steering::Off(_)) | None => {}
    }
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
    let field = text_input(&app.composer, k.ty.ui)
        .key("composer")
        .w_full()
        .color(k.c.text_base)
        .placeholder(placeholder, k.c.text_faint)
        .on_edit(|s: &mut App| &mut s.composer)
        .on_input_key(|s: &mut App, key, _| s.composer_key(key))
        .on_input_paste(|s: &mut App, content, _| s.paste(content))
        .on_submit(|s: &mut App, _| s.submit());
    // A member's message to an agent only owners may ask: in its own chat, nothing typed could
    // go anywhere, so the box is off; elsewhere only Send is, while the route names it.
    if app.owners_only_chat(channel).is_some() {
        return closed_composer(app, channel, field, k);
    }
    let empty = app.composer.text.trim().is_empty() && app.attaching.is_empty();
    let refused = app.owners_only_route().is_some();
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
        .child(plan_chip(app, k))
        .children(several_chip(app, channel, k))
        .children(thread_chip(app, channel, k))
        .children(model_chip(app, k).filter(|_| app.asking_several.is_none()))
        .child(spacer());
    // Messages sent while agents work wait their turn, so Send stays. The chat has one Stop: the
    // strip's while it lists who's at work, else this one (an agent that only asks isn't listed).
    if !app.core.busy(channel.id).is_empty() && !super::activity::has_stop(app, channel) {
        actions = actions
            .child(Button::new(tr("Stop")).variant(ButtonVariant::GhostMuted).on_press(App::stop).build(k).key("stop"));
    }
    if let Some(agent) = app.chip_agent().filter(|_| app.asking_several.is_none()).and_then(|a| app.core.agent(a)) {
        let help = trf(
            "Ask {name} on the side: only you see the answer ({keys})",
            &[("name", agent.name()), ("keys", &super::shortcuts::keys("⌥Return"))],
        );
        actions = actions.child(
            IconButton::new(&super::icons::MESSAGE_CIRCLE_QUESTION)
                .variant(IconButtonVariant::Ghost)
                .label(tr("Ask on the side"))
                .help(help)
                .on_press(App::aside_from_composer)
                .build(k)
                .key("aside-send"),
        );
    }
    if let Some(steering) = app.steering() {
        actions = actions.child(steer_button(app, &steering, empty, k));
    }
    actions = actions.child(
        IconButton::new(&super::icons::ARROW_UP)
            .variant(IconButtonVariant::Submit)
            .label(tr("Send"))
            .help(tr("Send (Return)"))
            .disabled(empty || refused)
            .on_press(App::submit)
            .build(k)
            .key("send"),
    );
    let mut out = col().w_full().pb(style::M).gap(6.0);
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
            .px(style::M)
            .pt(style::M)
            .pb(style::S)
            .gap(style::S)
            .radius(style::R_CARD)
            .fill(style::subtle(k))
            .border(1.0, k.c.border_weak)
            .child(attaching(app, k))
            .children(replying(app, k))
            .children(asking_several(app, channel, k))
            .child(field)
            .child(actions),
    )
    // Who the message goes to, under the box where it has the whole width: in the row of chips
    // it was cut off ("Type @ to ask an agent (@all for everyone) or to…").
    .child(
        text(route_hint(app, channel))
            .key("route")
            .font(k.ty.small)
            .color(k.c.text_faint)
            .wrap()
            .w_full()
            .px(style::XS),
    )
}

/// The message box of a direct chat a member may not ask in: the field and Send, both off, with
/// the line saying why under it.
fn closed_composer(app: &App, channel: &Channel, field: El, k: &Kit) -> El {
    let send = IconButton::new(&super::icons::ARROW_UP)
        .variant(IconButtonVariant::Submit)
        .label(tr("Send"))
        .disabled(true)
        .build(k)
        .key("send");
    col()
        .w_full()
        .pb(style::M)
        .gap(6.0)
        .child(
            col()
                .key("composer-box")
                .w_full()
                .px(style::M)
                .pt(style::M)
                .pb(style::S)
                .gap(style::S)
                .radius(style::R_CARD)
                .fill(style::subtle(k))
                .border(1.0, k.c.border_weak)
                .child(field.disabled(true).dim(0.6))
                .child(row().w_full().child(spacer()).child(send)),
        )
        .child(
            text(route_hint(app, channel))
                .key("route")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .w_full()
                .px(style::XS),
        )
}

/// Steer, beside Send while the message goes to one agent at work: it adds the message to that
/// work. Off, saying why, for a workflow's step or a message that plans first or picks a model.
/// In a narrow window it keeps only its icon.
fn steer_button(app: &App, steering: &Steering, empty: bool, k: &Kit) -> El {
    let name = app.core.agent(steering.agent()).map(|a| a.name().to_string()).unwrap_or_default();
    let help = match steering {
        Steering::Ready(_) => trf(
            "Add this to what {name} is doing now, without stopping it ({keys})",
            &[("name", &name), ("keys", &super::shortcuts::keys("⌘Return"))],
        ),
        Steering::Off(_) => tr("Steering joins the work under way, so it can't plan first or use another model."),
        Steering::Step(_, workflow) => trf(
            "{name} is on a step of “{workflow}”. Steering waits until it's done.",
            &[("name", &name), ("workflow", workflow)],
        ),
    };
    let disabled = empty || !matches!(steering, Steering::Ready(_));
    if app.is_narrow() {
        return IconButton::new(&super::icons::CORNER_DOWN_RIGHT)
            .variant(IconButtonVariant::Ghost)
            .label(tr("Steer"))
            .help(help)
            .disabled(disabled)
            .on_press(App::steer)
            .build(k)
            .key("steer-send");
    }
    Button::new(tr("Steer"))
        .icon(&super::icons::CORNER_DOWN_RIGHT)
        .variant(ButtonVariant::Ghost)
        .help(help)
        .disabled(disabled)
        .on_press(App::steer)
        .build(k)
        .key("steer-send")
}

/// Whether the message being written asks for a plan first: the agents it goes to propose their
/// steps and wait for approval before they change anything.
fn plan_chip(app: &App, k: &Kit) -> El {
    style::toggle_chip("plan-chip".into(), tr("Plan first"), Some(&super::icons::LIST_TODO), None, app.composer_plan, k)
        .role("switch")
        .help(tr("The agents propose a plan and wait for your approval before they change anything"))
        .on_press(App::toggle_composer_plan)
}

/// Ask several: in a channel with two agents or more, send the message to two or three of them
/// at once, each on its own, and compare.
fn several_chip(app: &App, channel: &Channel, k: &Kit) -> Option<El> {
    if channel.kind != ChannelKind::Group || channel.spec.members.len() < 2 {
        return None;
    }
    let on = app.asking_several.is_some();
    let chip = style::toggle_chip("several-chip".into(), tr("Ask several"), Some(&super::icons::USERS), None, on, k)
        .role("switch")
        .help(tr("Ask two or three agents at once, each on its own, and keep the best"))
        .on_press(App::toggle_ask_several);
    Some(chip)
}

/// In a thread: the message starts a thread with the one agent it goes to, and the chat stays
/// free. It can't be combined with Ask several.
fn thread_chip(app: &App, channel: &Channel, k: &Kit) -> Option<El> {
    if channel.spec.members.is_empty() {
        return None;
    }
    // Where the chat is narrow (a small window, or a thread open beside it) only its icon shows.
    // So does it beside the details while Steer takes its place in the row.
    let compact = app.is_narrow() || app.thread_shown() || (app.right_shown() && app.steering().is_some());
    let words = if compact { String::new() } else { tr("In a thread") };
    let chip = style::toggle_chip(
        "composer-thread".into(),
        words,
        Some(&super::icons::MESSAGES_SQUARE),
        None,
        app.composer_thread,
        k,
    )
    .label(tr("In a thread"))
    .shrink()
    .min_w(26.0)
    .role("switch")
    .help(trf(
        "Start a thread with the agent this goes to; the chat stays free ({keys})",
        &[("keys", &super::shortcuts::keys("⇧⌘Return"))],
    ))
    .on_press(App::toggle_composer_thread);
    Some(chip)
}

/// Who the message goes to at once, while asking several: each of the channel's agents, picked
/// or not.
fn asking_several(app: &App, channel: &Channel, k: &Kit) -> Option<El> {
    let asked = app.asking_several.as_ref()?;
    let mut line = row()
        .key("several-pick")
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .center_y()
        .child(text(tr("Ask at once:")).font(k.ty.small).color(k.c.text_muted));
    for &agent in &channel.spec.members {
        let Some(a) = app.core.agent(agent) else { continue };
        let on = asked.contains(&agent);
        let face = avatar::agent(app, agent, style::FACE_INLINE);
        let pick = style::toggle_chip(format!("several-{}", agent.0), a.name().to_string(), None, Some(face), on, k)
            .role("switch")
            .on_press(move |s: &mut App| s.toggle_asked(agent));
        line = line.child(pick);
    }
    let note = match asked.len() {
        0 | 1 => tr("Pick two or three."),
        n => trn(n as u64, "Each of the {n} tries on its own.", "Each of the {n} tries on its own.", &[]),
    };
    Some(line.child(text(note).font(k.ty.small).color(k.c.text_faint)))
}

/// Which model answers the message being written, while it goes to one agent: its own, or
/// one picked for this message alone. Pressing it lists the models.
fn model_chip(app: &App, k: &Kit) -> Option<El> {
    app.chip_agent()?;
    let picked = app.composer_model.is_some();
    let label = app.composer_model.clone().unwrap_or_else(|| tr("Its own model"));
    let chip = style::toggle_chip("model-chip".into(), label.clone(), Some(&super::icons::SPARKLES), None, picked, k)
        .label(trf("Model: {model}", &[("model", &label)]))
        .max_w(220.0)
        .on_press(App::toggle_model_menu);
    Some(style::menu_trigger("model", app.model_menu, chip, k))
}

/// The model menu over the message box: the agent's own model, then each one its provider
/// offers.
pub fn model_overlays(app: &App, k: &Kit) -> Vec<El> {
    if !app.model_menu {
        return Vec::new();
    }
    let Some(agent) = app.chip_agent().and_then(|a| app.core.agent(a)) else { return Vec::new() };
    let kind = app.core.active_provider(agent.id).map_or_else(|| agent.spec.provider.kind(), |p| p.kind());
    let own = agent.spec.provider.model().filter(|m| !m.is_empty()).map(String::from);
    let own_label = match &own {
        Some(model) => trf("Its own ({model})", &[("model", model)]),
        None => tr("Its own"),
    };
    let current = app.composer_model.clone();
    let mut menu = Menu::new("model")
        .label(tr("Model for this message"))
        .open(true)
        .min_width(260.0)
        .group_label(tr("Model for this message"))
        .item(
            MenuItem::new(own_label)
                .key("model-own")
                .checked(current.is_none())
                .on_select(|s: &mut App| s.pick_model(None)),
        )
        .on_close(App::close_model_menu);
    let models = app.core.models(kind);
    if models.is_empty() {
        menu = menu.group_label(tr("Its models show once it has started here."));
    }
    for (i, model) in models.iter().enumerate() {
        let id = model.id.clone();
        let chosen = current.as_deref() == Some(id.as_str());
        let label = if model.name == model.id { model.id.clone() } else { format!("{} ({})", model.name, model.id) };
        menu = menu.item(
            MenuItem::new(label)
                .key(format!("model-{i}"))
                .checked(chosen)
                .on_select(move |s: &mut App| s.pick_model(Some(id.clone()))),
        );
    }
    style::menu_layer(menu, Placement::TopStart, k)
}

/// After an `@` or a `/`: the agents, files and skills it could be, the chosen one marked. The
/// list takes no focus: typing, the arrows and Return stay with the message box.
fn suggestions(app: &App, k: &Kit) -> Option<El> {
    let items = app.suggestions();
    if items.is_empty() {
        return None;
    }
    let chosen = app.suggest.chosen.min(items.len() - 1);
    let rows: Vec<PopupItem> = items
        .iter()
        .enumerate()
        .map(|(i, item)| {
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
            PopupItem::new(i.to_string(), label)
                .description(detail)
                .leading(row().size(20.0, 20.0).center().child(face).a11y_hidden())
        })
        .collect();
    let list = PopupList::<App>::new("suggest", "")
        .label(tr("Suggestions"))
        .items(rows)
        .active(Some(chosen))
        .on_active(|s: &mut App, i| s.suggest.chosen = i)
        .on_choose(|s: &mut App, id: &str, _| {
            if let Ok(i) = id.parse() {
                s.accept_suggestion(i);
            }
        })
        .build_list(k);
    // It sits on the composer and opens as you type, growing up out of it.
    let surface = style::floating(col().key("suggestions").w_full().padding(4.0).child(list), k);
    Some(style::grow_in(surface, Placement::Top))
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
