//! Waiting on you: everything in the workspace that stands still until a person answers, and the
//! work that is over and ready to be looked at, as one list of cards. Each card says who waits,
//! where, and for what, and carries the buttons that answer it, so nothing has to be hunted for
//! chat by chat.

use rtveli_core::Need;
use rtveli_core::model::{
    AgentId, ChannelId, ChannelKind, MessageId, PermissionRequest, RunId, StepId, TaskId, TaskStatus, ThreadId,
};
use rtveli_i18n::{tr, trf, trn};
use rune::{El, col, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit, Markdown, TextInput};

use super::{avatar, chat, header_bar, icons, separator};
use crate::app::App;

pub fn view(app: &App, k: &Kit) -> El {
    let needs = shown(app);
    let header = header_bar("needs-header")
        .child(text(tr("Waiting on you")).font(k.ty.ui_medium).color(k.c.text_base))
        .children(
            (!needs.is_empty())
                .then(|| text(needs.len().to_string()).key("needs-count").font(k.ty.small).color(k.c.text_faint)),
        )
        .child(spacer());
    let mut body = col().key("needs").w_full().max_w(760.0).padding(20.0).gap(10.0);
    if needs.is_empty() {
        body = body.child(nothing(app, k));
    }
    let (holding, over): (Vec<&Need>, Vec<&Need>) = needs.iter().partition(|need| need.blocks());
    for (key, title, group) in
        [("needs-holding", tr("Holding work up"), holding), ("needs-over", tr("Ready for you to look at"), over)]
    {
        if group.is_empty() {
            continue;
        }
        body = body.child(text(title).key(key).font(k.ty.small_medium).color(k.c.text_muted).pt(6.0));
        for need in group {
            body = body.child(card(app, need, k));
        }
    }
    col().key("needs-pane").w_full().grow(1.0).min_h(0.0).child(header).child(separator(k)).child(super::scrolling(
        "needs-scroll",
        body,
        k,
    ))
}

/// What waits on this person. Some only an owner can answer, so members don't see them here
/// (their cards in the chat say so): an ask for a secret, and what an agent only owners may ask
/// asks (a permission, a question, a plan).
pub fn shown(app: &App) -> Vec<Need> {
    let manage = app.core.place().can_manage();
    let for_members = |need: &Need| match need {
        Need::Secret { .. } => false,
        Need::Permission { agent, .. } | Need::Plan { agent, .. } => app.may_ask(*agent),
        Need::Question { agent, .. } => agent.is_none_or(|a| app.may_ask(a)),
        _ => true,
    };
    app.core.needs().into_iter().filter(|need| manage || for_members(need)).collect()
}

/// Nothing waits: say so, and what will show here.
fn nothing(app: &App, k: &Kit) -> El {
    let note = if app.core.any_busy() {
        tr("Agents are at work. What they ask you shows here, from every chat.")
    } else {
        tr("Questions, approvals and finished work show here, from every chat.")
    };
    super::style::empty_state("needs-nothing", &icons::CHECK, tr("Nothing is waiting on you"), note, None, k)
}

fn card(app: &App, need: &Need, k: &Kit) -> El {
    match need {
        Need::Permission { channel, agent, request, thread } => permission(app, *channel, *agent, request, *thread, k),
        Need::Question { channel, agent, message, text, options, thread } => {
            question(app, (*channel, *thread), *agent, *message, text, options, k)
        }
        Need::Approval { channel, run, name, text, step, .. } => approval(app, *channel, (*run, *step), name, text, k),
        Need::Plan { channel, agent, message, text, steps, thread } => {
            plan(app, (*channel, *thread), *agent, *message, text, steps, k)
        }
        Need::Browser { channel, agent, text } => in_browser(app, *channel, *agent, text, k),
        Need::Secret { channel, agent, message, name, why, thread, .. } => {
            secret(app, (*channel, *thread), *agent, *message, (name, why), k)
        }
        Need::PageSite { channel, agent, site } => page_site(app, *channel, *agent, site, k),
        Need::Held { agent, reason } => held(app, *agent, reason, k),
        Need::Paused { agent, waiting } => paused(app, *agent, *waiting, k),
        Need::Checks { agent, number, failing, .. } => checks(app, *agent, *number, failing, k),
        Need::Review { task, title, agent } => review(app, *task, title, *agent, k),
    }
}

/// A card: who it is about, a line saying what waits and where, what it says, and its buttons.
fn frame(app: &App, key: &str, who: Option<AgentId>, heading: String, place: Option<String>, k: &Kit) -> (El, El) {
    let heading = text(heading).font(k.ty.ui_medium).color(k.c.text_base).shrink().truncate();
    frame_with(app, key, who, heading, place, k)
}

/// [`frame`], with a heading of its own making.
fn frame_with(app: &App, key: &str, who: Option<AgentId>, heading: El, place: Option<String>, k: &Kit) -> (El, El) {
    let face = match who {
        Some(agent) => avatar::agent(app, agent, 28.0),
        None => row()
            .size(28.0, 28.0)
            .radius(14.0)
            .center()
            .fill(super::style::selected(k))
            .child(icon(&icons::WORKFLOW, 15.0).color(k.c.text_muted)),
    };
    let mut line = row().gap(6.0).center_y().w_full().child(heading);
    if let Some(place) = place {
        line = line.child(text(place).font(k.ty.small).color(k.c.text_faint));
    }
    let outer = row()
        .key(key.to_string())
        .w_full()
        .gap(12.0)
        .items_start()
        .padding(14.0)
        .radius(k.radius.lg)
        .fill(super::style::subtle(k))
        .border(1.0, k.c.border_weak)
        .child(face);
    (outer, col().grow(1.0).min_w(0.0).gap(8.0).child(line))
}

/// `#launch` for a group channel; nothing for an agent's own chat, which its name already says.
/// Where a need from a thread waits: "#harvest › Fix CSV export" (or the thread alone in an
/// agent's own chat).
fn place_in(app: &App, channel: ChannelId, thread: Option<ThreadId>) -> Option<String> {
    let place = place_of(app, channel);
    let Some(title) = thread.and_then(|t| app.core.thread(t)).map(|t| t.thread.title) else { return place };
    Some(match place {
        Some(place) => format!("{place} \u{203a} {title}"),
        None => title,
    })
}

fn place_of(app: &App, channel: ChannelId) -> Option<String> {
    let channel = app.core.channel(channel)?;
    (channel.kind == ChannelKind::Group).then(|| format!("#{}", channel.name()))
}

fn name_of(app: &App, agent: Option<AgentId>) -> String {
    agent.and_then(|a| app.core.agent(a)).map_or_else(|| tr("An agent"), |a| a.name().to_string())
}

fn open_chat(key: &str, channel: Option<ChannelId>, agent: Option<AgentId>, k: &Kit) -> El {
    open_in(key, channel, agent, None, k)
}

/// Open chat, or Open thread for what was asked in a thread.
fn open_in(key: &str, channel: Option<ChannelId>, agent: Option<AgentId>, thread: Option<ThreadId>, k: &Kit) -> El {
    let words = if thread.is_some() { tr("Open thread") } else { tr("Open chat") };
    Button::new(words)
        .variant(ButtonVariant::GhostMuted)
        .on_press(move |s: &mut App| s.open_need(channel, agent, thread))
        .build(k)
        .key(format!("{key}-chat"))
}

/// The agent's changes, where it works on a branch of its own.
fn see_changes(app: &App, key: &str, agent: Option<AgentId>, k: &Kit) -> Option<El> {
    let agent = agent.filter(|&a| app.core.branch_of(a).is_some())?;
    Some(
        Button::new(tr("Review changes"))
            .variant(ButtonVariant::Neutral)
            .icon(&icons::GIT_BRANCH)
            .on_press(move |s: &mut App| s.open_changes(agent))
            .build(k)
            .key(format!("{key}-changes")),
    )
}

fn permission(
    app: &App,
    channel: ChannelId,
    agent: AgentId,
    request: &PermissionRequest,
    thread: Option<ThreadId>,
    k: &Kit,
) -> El {
    let key = match thread {
        Some(thread) => format!("need-permission-{}-{}-{}", channel.0, agent.0, thread.0),
        None => format!("need-permission-{}-{}", channel.0, agent.0),
    };
    let name = name_of(app, Some(agent));
    let (outer, mut body) =
        frame(app, &key, Some(agent), trf("{name} asks to", &[("name", &name)]), place_in(app, channel, thread), k);
    body = body.child(text(request.title.clone()).font(k.ty.mono).color(k.c.text_base).wrap().w_full());
    let mut buttons = row().gap(8.0).flex_wrap();
    let first_allow = request.options.iter().position(|o| o.kind.allows());
    for (i, option) in request.options.iter().enumerate() {
        let option_id = option.id.clone();
        let variant = if Some(i) == first_allow { ButtonVariant::Submit } else { ButtonVariant::Neutral };
        buttons = buttons.child(
            Button::new(option.name.clone())
                .variant(variant)
                .on_press(move |s: &mut App| s.answer_at(channel, agent, Some(option_id.clone()), thread))
                .build(k)
                .key(format!("{key}-{}", option.id)),
        );
    }
    if app.core.place().can_manage() {
        let title = request.title.clone();
        buttons = buttons.child(
            Button::new(trf("Always allow for {name}", &[("name", &name)]))
                .variant(ButtonVariant::GhostMuted)
                .help(tr("Saves a rule: Rtveli says yes to this for it from now on, in every session."))
                .on_press(move |s: &mut App| s.always_allow(agent, title.clone()))
                .build(k)
                .key(format!("{key}-rule")),
        );
    }
    outer.child(body.child(buttons.child(open_in(&key, Some(channel), Some(agent), thread, k))))
}

/// An agent handed the person a tab in their browser. Continue is pressed there, not here.
fn in_browser(app: &App, channel: ChannelId, agent: AgentId, said: &str, k: &Kit) -> El {
    let key = format!("need-browser-{}-{}", channel.0, agent.0);
    let name = name_of(app, Some(agent));
    let heading = trf("{name} is waiting for you in the browser", &[("name", &name)]);
    let (outer, mut body) = frame(app, &key, Some(agent), heading, place_of(app, channel), k);
    // What the agent asked says what to do; when it said nothing, say where Continue is.
    body = body.child(if said.is_empty() {
        text(tr("Finish there, then press Continue on the page.")).font(k.ty.ui).color(k.c.text_muted).wrap().w_full()
    } else {
        text(said.to_string()).font(k.ty.ui).color(k.c.text_base).wrap().w_full()
    });
    outer.child(body.child(row().gap(8.0).child(open_chat(&key, Some(channel), Some(agent), k))))
}

/// An agent asks for a secret: why, then the controls its card in the chat has (owners only:
/// members aren't shown it here).
fn secret(
    app: &App,
    (channel, thread): (ChannelId, Option<ThreadId>),
    agent: AgentId,
    message: MessageId,
    (name, why): (&str, &str),
    k: &Kit,
) -> El {
    let key = format!("need-secret-{}", message.0);
    let who = name_of(app, Some(agent));
    let heading = super::secret_ask::heading(&who, name, k.ty.ui_medium, k);
    let (outer, mut body) = frame_with(app, &key, Some(agent), heading, place_in(app, channel, thread), k);
    if !why.trim().is_empty() {
        body = body.child(Markdown::new(why.to_string()).style(super::markdown_style(k)).selectable(true).build(k));
    }
    let open = open_in(&key, Some(channel), Some(agent), thread, k);
    outer.child(body.child(super::secret_ask::controls(app, &key, (channel, message), agent, name, Some(open), k)))
}

/// An agent asks to open pages on a site in the browser panel.
fn page_site(app: &App, channel: ChannelId, agent: AgentId, site: &str, k: &Kit) -> El {
    let key = format!("need-site-{}-{}", channel.0, agent.0);
    let name = name_of(app, Some(agent));
    let heading = trf("{name} asks to open pages on {site}", &[("name", &name), ("site", site)]);
    let (outer, body) = frame(app, &key, Some(agent), heading, place_of(app, channel), k);
    let buttons =
        site_buttons(app, &key, channel, agent, site, k).child(open_chat(&key, Some(channel), Some(agent), k));
    outer.child(body.child(buttons))
}

/// Allow once, always (owners) or deny an agent's ask to open pages on `site`.
pub fn site_buttons(app: &App, key: &str, channel: ChannelId, agent: AgentId, site: &str, k: &Kit) -> El {
    let name = name_of(app, Some(agent));
    let answer = |label: String, variant, suffix: &str, allow: bool, always: bool| {
        let site = site.to_string();
        Button::new(label)
            .variant(variant)
            .on_press(move |s: &mut App| s.allow_site(channel, agent, site.clone(), allow, always))
            .build(k)
            .key(format!("{key}-{suffix}"))
    };
    let mut buttons =
        row().gap(8.0).flex_wrap().child(answer(tr("Allow this once"), ButtonVariant::Submit, "once", true, false));
    if app.core.place().can_manage() {
        buttons = buttons.child(answer(
            trf("Always allow for {name}", &[("name", &name)]),
            ButtonVariant::Neutral,
            "always",
            true,
            true,
        ));
    }
    buttons.child(answer(tr("Don't allow"), ButtonVariant::GhostMuted, "deny", false, false))
}

/// A plan waiting for approval: what it does, its steps, and the answers. Changing it is done
/// in its chat, where the field for what to change is.
fn plan(
    app: &App,
    (channel, thread): (ChannelId, Option<ThreadId>),
    agent: AgentId,
    message: MessageId,
    summary: &str,
    steps: &[String],
    k: &Kit,
) -> El {
    let key = format!("need-plan-{}", message.0);
    let name = name_of(app, Some(agent));
    let (outer, mut body) =
        frame(app, &key, Some(agent), trf("{name} plans", &[("name", &name)]), place_in(app, channel, thread), k);
    body = body.child(Markdown::new(summary.to_string()).style(super::markdown_style(k)).selectable(true).build(k));
    if !steps.is_empty() {
        let lines: Vec<String> = steps.iter().enumerate().map(|(i, s)| format!("{}. {s}", i + 1)).collect();
        body = body.child(text(lines.join("\n")).font(k.ty.ui).color(k.c.text_muted).wrap().w_full());
    }
    let buttons = row()
        .gap(8.0)
        .flex_wrap()
        .child(
            Button::new(tr("Approve"))
                .variant(ButtonVariant::Submit)
                .on_press(move |s: &mut App| s.answer_plan(channel, message, true))
                .build(k)
                .key(format!("{key}-approve")),
        )
        .child(
            Button::new(tr("Discard"))
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut App| s.answer_plan(channel, message, false))
                .build(k)
                .key(format!("{key}-discard")),
        )
        .child(open_in(&key, Some(channel), Some(agent), thread, k));
    outer.child(body.child(buttons))
}

fn question(
    app: &App,
    (channel, thread): (ChannelId, Option<ThreadId>),
    agent: Option<AgentId>,
    message: MessageId,
    asks: &str,
    options: &[String],
    k: &Kit,
) -> El {
    let key = format!("need-question-{}", message.0);
    let name = name_of(app, agent);
    let (outer, mut body) =
        frame(app, &key, agent, trf("{name} asks you", &[("name", &name)]), place_in(app, channel, thread), k);
    body = body.child(Markdown::new(asks.to_string()).style(super::markdown_style(k)).selectable(true).build(k));
    if !options.is_empty() {
        let mut picks = row().gap(8.0).flex_wrap();
        for (i, option) in options.iter().enumerate() {
            let picked = option.clone();
            picks = picks.child(
                Button::new(option.clone())
                    .variant(ButtonVariant::Neutral)
                    .on_press(move |s: &mut App| s.answer_question(channel, message, Some(picked.clone())))
                    .build(k)
                    .key(format!("{key}-option-{i}")),
            );
        }
        body = body.child(picks);
    }
    // The same words as its card in the chat holds: start an answer here, finish it there.
    let draft = app.answers.get(&message).cloned().unwrap_or_default();
    let field = TextInput::new(&draft)
        .placeholder(if options.is_empty() { tr("Your answer") } else { tr("Or write your own") })
        .width(None)
        .on_edit(move |s: &mut App| s.answers.entry(message).or_default())
        .on_submit(move |s: &mut App, _| s.answer_question(channel, message, None))
        .build(k)
        .key(format!("{key}-text"));
    let answer = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(row().grow(1.0).shrink().child(field))
        .child(
            Button::new(tr("Answer"))
                .variant(ButtonVariant::Submit)
                .on_press(move |s: &mut App| s.answer_question(channel, message, None))
                .build(k)
                .key(format!("{key}-answer")),
        )
        .child(open_in(&key, Some(channel), agent, thread, k));
    outer.child(body.child(answer))
}

/// A workflow's approval waiting for you, at `step` of `run`. Lines running at once can each wait
/// at one, so one run can have several: each keyed and answered by its own step.
fn approval(
    app: &App,
    channel: ChannelId,
    (run, step): (RunId, Option<StepId>),
    workflow: &str,
    asks: &str,
    k: &Kit,
) -> El {
    let key = match step {
        Some(step) => format!("need-approval-{}-{}", run.0, step.0),
        None => format!("need-approval-{}", run.0),
    };
    let (outer, mut body) =
        frame(app, &key, None, trf("{workflow} asks you", &[("workflow", workflow)]), place_of(app, channel), k);
    if !asks.is_empty() {
        body = body.child(Markdown::new(asks.to_string()).style(super::markdown_style(k)).selectable(true).build(k));
    }
    // The step the run waits at: a need is always an approval waiting now.
    let at = app.approval_at(run, step);
    if app.is_rejecting(at) {
        let keys = [
            format!("{key}-reject-note"),
            format!("{key}-reject-send"),
            format!("{key}-reject-cancel"),
            format!("{key}-reject"),
        ];
        return outer.child(body.child(super::message::reject_row(app, at, keys, k)));
    }
    let buttons = super::message::approve_buttons(app, at, [format!("{key}-approve"), format!("{key}-reject")], k)
        .flex_wrap()
        .child(open_chat(&key, Some(channel), None, k));
    outer.child(body.child(buttons))
}

fn held(app: &App, agent: AgentId, reason: &str, k: &Kit) -> El {
    let key = format!("need-held-{}", agent.0);
    let name = name_of(app, Some(agent));
    let (outer, mut body) = frame(app, &key, Some(agent), trf("{name} waits on a budget", &[("name", &name)]), None, k);
    body = body.child(text(reason.to_string()).font(k.ty.ui).color(k.c.text_base).wrap().w_full());
    let mut buttons = row().gap(8.0).flex_wrap();
    if app.core.place().can_manage() {
        buttons = buttons
            .child(
                Button::new(tr("Continue once"))
                    .variant(ButtonVariant::Submit)
                    .on_press(move |s: &mut App| s.continue_once(agent))
                    .build(k)
                    .key(format!("{key}-continue")),
            )
            .child(
                Button::new(tr("Budgets"))
                    .variant(ButtonVariant::Neutral)
                    .on_press(App::open_usage)
                    .build(k)
                    .key(format!("{key}-budgets")),
            );
    }
    outer.child(body.child(buttons.child(open_chat(&key, None, Some(agent), k))))
}

fn paused(app: &App, agent: AgentId, waiting: usize, k: &Kit) -> El {
    let key = format!("need-paused-{}", agent.0);
    let name = name_of(app, Some(agent));
    let (outer, mut body) = frame(app, &key, Some(agent), trf("{name} is paused", &[("name", &name)]), None, k);
    let note = trn(waiting as u64, "{n} thing waits for it.", "{n} things wait for it.", &[]);
    body = body.child(text(note).font(k.ty.ui).color(k.c.text_base).wrap().w_full());
    let mut buttons = row().gap(8.0).flex_wrap();
    if app.core.place().can_manage() {
        buttons = buttons.child(
            Button::new(tr("Resume"))
                .variant(ButtonVariant::Submit)
                .on_press(move |s: &mut App| s.pause_agent(agent, false))
                .build(k)
                .key(format!("{key}-resume")),
        );
    }
    outer.child(body.child(buttons.child(open_chat(&key, None, Some(agent), k))))
}

fn checks(app: &App, agent: AgentId, number: u64, failing: &[String], k: &Kit) -> El {
    let key = format!("need-checks-{}", agent.0);
    let name = name_of(app, Some(agent));
    let heading =
        trf("Checks fail on {name}'s pull request #{number}", &[("name", &name), ("number", &number.to_string())]);
    let (outer, mut body) = frame(app, &key, Some(agent), heading, None, k);
    if !failing.is_empty() {
        body = body.child(text(failing.join(", ")).font(k.ty.ui).color(k.c.danger.fg).wrap().w_full());
    }
    let buttons = row().gap(8.0).flex_wrap().children(see_changes(app, &key, Some(agent), k)).child(open_chat(
        &key,
        None,
        Some(agent),
        k,
    ));
    outer.child(body.child(buttons))
}

fn review(app: &App, task: TaskId, title: &str, agent: Option<AgentId>, k: &Kit) -> El {
    let key = format!("need-review-{}", task.0);
    let heading = match agent.and_then(|a| app.core.agent(a)) {
        Some(agent) => trf("{name} finished a task", &[("name", agent.name())]),
        None => tr("A task is ready to check"),
    };
    let (outer, mut body) = frame(app, &key, agent.filter(|&a| app.core.agent(a).is_some()), heading, None, k);
    body = body.child(text(title.to_string()).font(k.ty.ui).color(k.c.text_base).wrap().w_full());
    if let Some(branch) = agent.and_then(|a| app.core.branch_of(a)) {
        body = body.child(row().child(chat::branch_pill(&branch, k)));
    }
    let buttons = row()
        .gap(8.0)
        .flex_wrap()
        .child(
            Button::new(tr("Done"))
                .variant(ButtonVariant::Submit)
                .on_press(move |s: &mut App| s.move_task(task, TaskStatus::Done))
                .build(k)
                .key(format!("{key}-done")),
        )
        .children(see_changes(app, &key, agent, k))
        .child(
            Button::new(tr("Open chat"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut App| s.open_task_chat(task))
                .build(k)
                .key(format!("{key}-chat")),
        )
        .child(
            Button::new(tr("Back to To do"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut App| s.move_task(task, TaskStatus::Todo))
                .build(k)
                .key(format!("{key}-todo")),
        );
    outer.child(body.child(buttons))
}
