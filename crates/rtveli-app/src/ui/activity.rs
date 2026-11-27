//! Who's doing what, right now: a strip above the composer with a row for each agent busy in the
//! channel, waiting there, or holding a task of its latest plan, and what each is on (the step it
//! runs, else its task). It's the one place the chat says so: an agent that stopped is started
//! again from its row, one held by a budget let through from it, and the chat's Stop is here. An
//! agent that asks, or waits for the person in their browser, isn't listed: its card, just
//! above, speaks for it. It folds to its header.
//! Also what an agent is on, for the list and the details.

use rtveli_core::model::ThreadState;
use rtveli_core::model::{AgentId, Channel, MessageBody, Task, TaskId, TaskStatus, ToolStatus};
use rtveli_core::{Status, ThreadInfo, Waiting, WaitingKind};
use rtveli_i18n::{tr, trf, trn};
use rune::{Color, El, col, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit, Spinner};

use super::{avatar, icons, message};
use crate::app::App;

/// How far back a channel's messages are read for an agent's running step.
const LOOK_BACK: usize = 80;
/// Rows shown before the strip scrolls.
const MOST_ROWS: usize = 5;

/// What the agent is on in the channel: compacting its context, the step it's running, else the
/// task it's doing there.
pub fn doing_now(app: &App, agent: AgentId, channel: &Channel) -> Option<String> {
    if app.core.compacting(agent, channel.id) {
        return Some(tr("Compacting its context"));
    }
    if app.core.status(agent, channel.id).is_busy() {
        let running = app.core.messages(channel.id).iter().rev().take(LOOK_BACK).find_map(|m| match &m.body {
            MessageBody::Tool(call)
                if m.author.agent() == Some(agent)
                    && matches!(call.status, ToolStatus::InProgress | ToolStatus::Pending) =>
            {
                Some(match call.browse_handoff() {
                    Some(_) => tr("Waiting for you in the browser"),
                    None => message::tool_title(call),
                })
            }
            _ => None,
        });
        if running.is_some() {
            return running;
        }
    }
    app.core
        .tasks()
        .iter()
        .find(|t| t.status == TaskStatus::Doing && t.spec.assignee == Some(agent) && t.spec.channel == Some(channel.id))
        .map(|t| t.spec.title.clone())
}

/// The agents in the channel waiting for the person in their browser (a sign-in, a code, a
/// payment), and what each asked them to do there: the core's `Need::Browser`, for one channel.
pub fn in_browser(app: &App, channel: &Channel) -> Vec<(AgentId, String)> {
    let mut out: Vec<(AgentId, String)> = Vec::new();
    for message in app.core.messages(channel.id).iter().rev().take(LOOK_BACK) {
        if let (MessageBody::Tool(call), Some(agent)) = (&message.body, message.author.agent())
            && !call.status.is_finished()
            && !out.iter().any(|(a, _)| *a == agent)
            && app.core.status(agent, channel.id).is_busy()
            && let Some(said) = call.browse_handoff()
        {
            out.push((agent, said));
        }
    }
    out
}

/// What the agent is on anywhere: where it's busy first, else a task it's doing.
pub fn doing_anywhere(app: &App, agent: AgentId) -> Option<String> {
    let channels = app.core.channels();
    channels.iter().filter(|c| app.core.status(agent, c.id).is_busy()).find_map(|c| doing_now(app, agent, c)).or_else(
        || {
            app.core
                .tasks()
                .iter()
                .find(|t| t.status == TaskStatus::Doing && t.spec.assignee == Some(agent))
                .map(|t| t.spec.title.clone())
        },
    )
}

/// Where an agent stands in the strip, the most pressing first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Starting,
    Working,
    /// Shortening its context, between turns or as its provider does by itself.
    Compacting,
    Stopped,
    Held,
    Paused,
    Waiting(usize),
    Task(TaskStatus),
    /// Idle in the main chat, at work in this many threads.
    Threads(usize),
}

impl State {
    fn active(self) -> bool {
        !matches!(self, State::Task(TaskStatus::Done))
    }

    fn word(self) -> String {
        match self {
            State::Starting => tr("Starting"),
            State::Working => tr("Working"),
            State::Compacting => tr("Compacting its context"),
            State::Stopped => tr("Stopped"),
            State::Held => tr("Over budget"),
            State::Paused => tr("Paused"),
            State::Waiting(n) => trn(n as u64, "{n} waiting", "{n} waiting", &[]),
            State::Task(status) => super::plan::status_word(status),
            State::Threads(n) => trn(n as u64, "{n} thread", "{n} threads", &[]),
        }
    }

    fn color(self, k: &Kit) -> Color {
        match self {
            State::Held | State::Paused | State::Task(TaskStatus::Review) => k.c.warning.fg,
            State::Starting | State::Working | State::Compacting | State::Task(TaskStatus::Doing) => k.c.info.fg,
            State::Stopped => k.c.danger.fg,
            State::Task(TaskStatus::Done) => k.c.success.fg,
            State::Waiting(_) | State::Task(TaskStatus::Todo) => k.c.text_muted,
            State::Threads(_) => k.c.info.fg,
        }
    }
}

struct Line {
    agent: AgentId,
    state: State,
    doing: Option<String>,
    task: Option<TaskId>,
    /// Messages waiting for it here.
    waiting: usize,
}

/// The tasks of the channel's latest plan: those the newest message with a plan asked for.
fn latest_plan<'a>(app: &'a App, channel: &Channel) -> Vec<&'a Task> {
    let tasks = app.core.tasks();
    let Some(latest) = tasks.iter().filter(|t| t.spec.channel == Some(channel.id)).filter_map(|t| t.asked_in).max()
    else {
        return Vec::new();
    };
    tasks.iter().filter(|t| t.asked_in == Some(latest)).collect()
}

/// The channel's threads under way or waiting their turn.
fn active_threads(app: &App, channel: &Channel) -> Vec<ThreadInfo> {
    app.core
        .threads(channel.id)
        .into_iter()
        .filter(|t| matches!(t.state, ThreadState::Working | ThreadState::Waiting | ThreadState::Asking))
        .collect()
}

fn lines(app: &App, channel: &Channel, plan: &[&Task]) -> Vec<Line> {
    let core = &app.core;
    let threads = active_threads(app, channel);
    let asking: Vec<AgentId> = core
        .permissions(channel.id)
        .iter()
        .map(|(a, _)| *a)
        .chain(in_browser(app, channel).into_iter().map(|(a, _)| a))
        .collect();
    let mut out = Vec::new();
    for &agent in &channel.spec.members {
        // Its card says what it asks, and takes the answer.
        if asking.contains(&agent) {
            continue;
        }
        let status = core.status(agent, channel.id);
        let waiting = core.queued(agent, channel.id);
        // Its plan task, the one still open first.
        let mine: Vec<&&Task> = plan.iter().filter(|t| t.spec.assignee == Some(agent)).collect();
        let task = mine.iter().find(|t| t.status != TaskStatus::Done).or(mine.first()).copied();
        let state = if status == Status::Starting {
            State::Starting
        } else if core.compacting(agent, channel.id) {
            State::Compacting
        } else if status == Status::Working {
            State::Working
        } else if waiting > 0 && status == Status::Stopped {
            State::Stopped
        } else if waiting > 0 && core.budget_hold(agent).is_some() {
            State::Held
        } else if core.is_paused(agent) {
            State::Paused
        } else if waiting > 0 {
            State::Waiting(waiting)
        } else if let Some(task) = task {
            State::Task(task.status)
        } else if threads.iter().any(|t| t.thread.agent == agent) {
            State::Threads(threads.iter().filter(|t| t.thread.agent == agent).count())
        } else {
            continue;
        };
        let waits = || trn(waiting as u64, "{n} thing waits.", "{n} things wait.", &[]);
        let doing = match state {
            // Why it waits, in place of what it would be on.
            State::Held => core.budget_hold(agent).map(|reason| format!("{reason} {}", waits())),
            State::Stopped if waiting == 1 => Some(tr("What it was doing waits.")),
            State::Stopped => Some(waits()),
            State::Paused if waiting > 0 => Some(waits()),
            State::Paused => Some(tr("Starts nothing new until resumed.")),
            // The word says it all.
            State::Compacting => None,
            _ => doing_now(app, agent, channel).or_else(|| task.map(|t| t.spec.title.clone())),
        };
        out.push(Line { agent, state, doing, task: task.map(|t| t.id), waiting });
    }
    out
}

/// Whether the strip carries the chat's Stop: it does while an agent it lists is at work. The
/// message box shows its own only when this one isn't there.
pub fn has_stop(app: &App, channel: &Channel) -> bool {
    lines(app, channel, &latest_plan(app, channel))
        .iter()
        .any(|l| matches!(l.state, State::Working | State::Starting | State::Compacting | State::Threads(_)))
}

/// The strip, while something in the channel is under way or waits.
pub fn strip(app: &App, channel: &Channel, k: &Kit) -> Option<El> {
    let plan = latest_plan(app, channel);
    let lines = lines(app, channel, &plan);
    if !lines.iter().any(|l| l.state.active()) {
        return None;
    }
    let threads = active_threads(app, channel);
    let busy = lines
        .iter()
        .filter(|l| matches!(l.state, State::Working | State::Starting | State::Compacting | State::Threads(_)))
        .count();
    let open = !app.activity_folded;
    let in_threads = threads.len() as u64;
    let mut title = if busy > 0 {
        trn(busy as u64, "{n} agent at work", "{n} agents at work", &[])
    } else {
        tr("Waiting on the team")
    };
    // Folded, one agent busy only in threads reads as that: "Rusa in 3 threads".
    let only = match lines.as_slice() {
        [line] if matches!(line.state, State::Threads(_)) => app.core.agent(line.agent).map(|a| a.name().to_string()),
        _ => None,
    };
    match only {
        Some(name) if !open => {
            title = trn(in_threads, "{name} in {n} thread", "{name} in {n} threads", &[("name", &name)]);
        }
        _ if in_threads > 0 => {
            title = format!("{title} \u{b7} {}", trn(in_threads, "{n} thread", "{n} threads", &[]));
        }
        _ => {}
    }
    let lead: El = if busy > 0 {
        Spinner::new().size(13.0).color(k.c.info.fg).build(k)
    } else {
        icon(&icons::LIST_TODO, 14.0).color(k.c.text_muted)
    };
    let mut head = row()
        .key("team-toggle")
        .role("button")
        .label(title.clone())
        .focusable(true)
        .expanded(open)
        .w_full()
        .h(34.0)
        .pl(12.0)
        .pr(6.0)
        .gap(8.0)
        .center_y()
        .child(row().size(16.0, 16.0).center().child(lead))
        .child(text(title).font(k.ty.small_medium).color(k.c.text_base).truncate().shrink())
        .child(spacer());
    if !plan.is_empty() {
        let done = plan.iter().filter(|t| t.status == TaskStatus::Done).count();
        head = head.child(
            text(trf("{done}/{total} done", &[("done", &done.to_string()), ("total", &plan.len().to_string())]))
                .key("team-progress")
                .font(k.ty.small)
                .color(k.c.text_faint),
        );
    }
    head = head
        .child(icon(if open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT }, 14.0).color(k.c.text_faint))
        .on_press(App::toggle_activity);
    let mut top = row().w_full().center_y().child(k.interactive(head.grow(1.0).shrink().radius(10.0)));
    if busy > 0 {
        top = top.child(
            Button::new(tr("Stop"))
                .variant(ButtonVariant::GhostMuted)
                .help(tr("Stop everything in this chat, threads too (Esc)"))
                .on_press(App::stop)
                .build(k)
                .key("team-stop")
                .mr(4.0),
        );
    }
    let mut card = col()
        .key("team-strip")
        .w_full()
        .mb(8.0)
        .padding(2.0)
        .radius(12.0)
        .fill(super::style::subtle(k))
        .border(1.0, k.c.border_weak)
        .child(top);
    if open {
        let mut list = col().w_full().px(4.0).pb(4.0).gap(1.0);
        let mut rows = 0;
        for line in &lines {
            list = list.child(line_view(app, line, channel, k));
            rows += 1;
            for (place, item) in app.core.waiting(line.agent, channel.id).iter().enumerate() {
                list = list.child(waiting_view(app, line, channel, item, place, k));
                rows += 1;
            }
            for info in threads.iter().filter(|t| t.thread.agent == line.agent) {
                list = list.child(thread_view(app, info, k));
                rows += 1;
            }
        }
        let list = if rows > MOST_ROWS {
            // About five rows' worth, then it scrolls.
            col().w_full().h(MOST_ROWS as f32 * 32.0 + 6.0).child(super::scrolling("team-scroll", list, k))
        } else {
            list
        };
        card = card.child(list);
    }
    Some(card)
}

fn line_view(app: &App, line: &Line, channel: &Channel, k: &Kit) -> El {
    let Some(agent) = app.core.agent(line.agent) else { return col() };
    let id = agent.id;
    let state = line.state;
    let color = state.color(k);
    let mark: El = match state {
        State::Working | State::Starting | State::Compacting => Spinner::new().size(11.0).color(color).build(k),
        State::Task(TaskStatus::Done) => icon(&icons::CHECK, 13.0).color(color),
        State::Stopped | State::Held => icon(&icons::CIRCLE_ALERT, 13.0).color(color),
        _ => super::dot(color, 6.0),
    };
    let doing = line.doing.clone().unwrap_or_default();
    let mut word = state.word();
    if matches!(state, State::Working | State::Starting | State::Compacting) && line.waiting > 0 {
        let more = trn(line.waiting as u64, "{n} more waiting", "{n} more waiting", &[]);
        word = format!("{word} \u{b7} {more}");
    }
    if matches!(state, State::Working | State::Starting | State::Compacting) && app.core.is_paused(id) {
        word = format!("{word} \u{b7} {}", tr("pauses after this turn"));
    }
    // What gets it going again, where there is something: a restart, or one turn past its budget.
    let channel_id = channel.id;
    let action = match state {
        // A member may not restart an agent only owners may ask.
        State::Stopped if app.may_ask(id) => Some(
            Button::new(tr("Restart"))
                .icon(&icons::ROTATE_CCW)
                .on_press(move |s: &mut App| s.restart_agent(id, channel_id))
                .build(k)
                .key(format!("restart-{}", id.0)),
        ),
        State::Held if app.core.place().can_manage() => Some(
            Button::new(tr("Continue once"))
                .on_press(move |s: &mut App| s.continue_once(id))
                .build(k)
                .key(format!("continue-once-{}", id.0)),
        ),
        State::Paused | State::Working | State::Starting | State::Compacting | State::Waiting(_)
            if app.core.place().can_manage() && app.core.is_paused(id) =>
        {
            Some(
                Button::new(tr("Resume"))
                    .on_press(move |s: &mut App| s.pause_agent(id, false))
                    .build(k)
                    .key(format!("resume-{}", id.0)),
            )
        }
        State::Working | State::Starting | State::Compacting | State::Waiting(_) if app.core.place().can_manage() => {
            Some(
                Button::new(tr("Pause"))
                    .variant(ButtonVariant::GhostMuted)
                    .help(tr("Let it finish this turn, then start nothing new until resumed"))
                    .on_press(move |s: &mut App| s.pause_agent(id, true))
                    .build(k)
                    .key(format!("pause-{}", id.0)),
            )
        }
        _ => None,
    };
    let mut row = row()
        .key(format!("team-{}", id.0))
        .role("button")
        .label(format!("{} · {}", agent.name(), state.word()))
        .focusable(true)
        .w_full()
        .h(32.0)
        .px(8.0)
        .gap(8.0)
        .radius(8.0)
        .center_y()
        .child(avatar::agent(app, id, super::style::FACE_CHIP))
        .child(text(agent.name().to_string()).font(k.ty.small_medium).color(k.c.text_base))
        .child(
            text(doing)
                .key(format!("team-doing-{}", id.0))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .children(action)
        .child(text(word).font(k.ty.small).color(color))
        .child(row().size(14.0, 14.0).center().child(mark));
    row = row.on_secondary_press(move |s: &mut App, at, _| s.open_context(crate::app::MenuTarget::Agent(id), at));
    row = match line.task {
        Some(task) => row.on_press(move |s: &mut App| s.edit_task(task)),
        None => row.on_press(move |s: &mut App| s.open_agent(id)),
    };
    k.interactive(row)
}

/// One of the agent's threads, under its row: where, what it's on, and × to stop only it.
/// Pressing it opens the thread.
fn thread_view(app: &App, info: &ThreadInfo, k: &Kit) -> El {
    let (agent, id) = (info.thread.agent, info.thread.id);
    let key = format!("team-{}-thread-{}", agent.0, id.0);
    let place = trf("in \u{201c}{title}\u{201d}", &[("title", &info.thread.title)]);
    let (doing, word, color) = match info.state {
        ThreadState::Waiting => (String::new(), tr("waits its turn"), k.c.text_muted),
        ThreadState::Asking => (String::new(), tr("asks you something"), k.c.warning.fg),
        _ => (super::thread::doing_in_thread(app, info, agent).unwrap_or_default(), tr("Working"), k.c.info.fg),
    };
    let row = row()
        .key(key.clone())
        .role("button")
        .label(format!("{place} \u{b7} {word}"))
        .focusable(true)
        .w_full()
        .h(28.0)
        .pl(34.0)
        .pr(4.0)
        .gap(6.0)
        .radius(8.0)
        .center_y()
        .child(icon(&icons::MESSAGES_SQUARE, 13.0).color(k.c.icon_muted))
        .child(
            text(place).key(format!("{key}-title")).font(k.ty.small_medium).color(k.c.text_muted).truncate().shrink(),
        )
        .child(text(doing).font(k.ty.small).color(k.c.text_base).truncate().grow(1.0).shrink())
        .child(text(word).font(k.ty.small).color(color))
        .child(
            IconButton::new(&icons::X)
                .variant(IconButtonVariant::GhostMuted)
                .label(tr("Stop this thread"))
                .help(tr("Stop this thread; the rest goes on"))
                .on_press(move |s: &mut App| s.stop_thread(id))
                .build(k)
                .key(format!("{key}-stop")),
        )
        .on_press(move |s: &mut App| s.show_thread(id));
    k.interactive(row)
}

/// A turn waiting for the agent, under its row: what it asks, and buttons to move it, run it now
/// or take it out.
fn waiting_view(app: &App, line: &Line, channel: &Channel, item: &Waiting, place: usize, k: &Kit) -> El {
    let channel_id = channel.id;
    let id = item.id;
    let key = format!("queued-{}", id.0);
    let count = app.core.waiting(line.agent, channel_id).len();
    let from = match (item.kind, item.from.as_deref()) {
        (WaitingKind::Handoff, Some(who)) => trf("From {name}", &[("name", who)]),
        (WaitingKind::Workflow, Some(flow)) => flow.to_string(),
        (WaitingKind::Resume, _) => tr("Carrying on"),
        (_, Some(who)) => who.to_string(),
        (_, None) => tr("You"),
    };
    let mut row = row()
        .key(key.clone())
        .w_full()
        .h(28.0)
        .pl(34.0)
        .pr(4.0)
        .gap(6.0)
        .center_y()
        .child(text(format!("{}.", place + 1)).font(k.ty.small).color(k.c.text_faint))
        .child(text(from).font(k.ty.small_medium).color(k.c.text_muted))
        .child(
            text(item.preview.clone())
                .key(format!("{key}-preview"))
                .font(k.ty.small)
                .color(k.c.text_base)
                .truncate()
                .grow(1.0)
                .shrink(),
        );
    let icon_button = |glyph: &'static rune::Icon, label: String| {
        IconButton::new(glyph).variant(IconButtonVariant::GhostMuted).label(label.clone()).help(label)
    };
    // Steering and running it now ask the agent: not for a member, of one only owners may ask.
    let asks = app.may_ask(line.agent);
    let steer = steer_help(app, line, channel, item).filter(|_| asks);
    // In a narrow window all but ✕ go in a menu, so what waits keeps room to say what it is.
    if app.is_narrow() {
        let more = IconButton::new(&icons::ELLIPSIS)
            .variant(IconButtonVariant::GhostMuted)
            .label(tr("More"))
            .help(tr("Move it, steer it in or run it now"))
            .on_press(move |s: &mut App| s.toggle_queue_menu(channel_id, id))
            .build(k)
            .key(format!("{key}-more"));
        let open = app.queue_menu == Some((channel_id, id));
        row = row.child(super::style::menu_trigger(&format!("{key}-menu"), open, more, k));
    } else {
        if place > 0 {
            row = row.child(
                icon_button(&icons::ARROW_UP, tr("Sooner"))
                    .on_press(move |s: &mut App| s.move_queued(channel_id, id, true))
                    .build(k)
                    .key(format!("{key}-up")),
            );
        }
        if place + 1 < count {
            row = row.child(
                icon_button(&icons::ARROW_DOWN, tr("Later"))
                    .on_press(move |s: &mut App| s.move_queued(channel_id, id, false))
                    .build(k)
                    .key(format!("{key}-down")),
            );
        }
        if let Some((help, can)) = steer {
            row = row.child(
                Button::new(tr("Steer"))
                    .variant(ButtonVariant::GhostMuted)
                    .help(help)
                    .disabled(!can)
                    .on_press(move |s: &mut App| s.steer_queued(channel_id, id))
                    .build(k)
                    .key(format!("{key}-steer")),
            );
        }
        if asks {
            row = row.child(
                Button::new(tr("Run now"))
                    .variant(ButtonVariant::GhostMuted)
                    .help(tr("Stop what it's doing here and start this next"))
                    .on_press(move |s: &mut App| s.run_queued_now(channel_id, id))
                    .build(k)
                    .key(format!("{key}-now")),
            );
        }
    }
    row.child(
        icon_button(&icons::X, tr("Take out of the queue"))
            .on_press(move |s: &mut App| s.cancel_queued(channel_id, id))
            .build(k)
            .key(format!("{key}-cancel")),
    )
}

/// Whether a waiting message can be steered into what its agent is doing now, and what Steer
/// says: only a person's message, while the agent is at work here; off while it's on a workflow's
/// step.
fn steer_help(app: &App, line: &Line, channel: &Channel, item: &Waiting) -> Option<(String, bool)> {
    if item.kind != WaitingKind::Message || !matches!(line.state, State::Working | State::Starting) {
        return None;
    }
    if item.plan || item.model.is_some() {
        return Some((tr("Steering joins the work under way, so it can't plan first or use another model."), false));
    }
    let name = app.core.agent(line.agent).map(|a| a.name().to_string()).unwrap_or_default();
    Some(match app.step_of(line.agent, channel.id) {
        Some(workflow) => (
            trf(
                "{name} is on a step of “{workflow}”. Steering waits until it's done.",
                &[("name", &name), ("workflow", &workflow)],
            ),
            false,
        ),
        None => (trf("Add this to what {name} is doing now, without stopping it", &[("name", &name)]), true),
    })
}

/// The menu of a waiting turn's row in a narrow window: what its buttons do in a wide one.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    let Some((channel_id, id)) = app.queue_menu else { return Vec::new() };
    let Some(channel) = app.core.channel(channel_id) else { return Vec::new() };
    let plan = latest_plan(app, channel);
    let found = lines(app, channel, &plan).into_iter().find_map(|line| {
        let waiting = app.core.waiting(line.agent, channel_id);
        let place = waiting.iter().position(|w| w.id == id)?;
        Some((waiting[place].clone(), place, waiting.len(), line))
    });
    let Some((item, place, count, line)) = found else { return Vec::new() };
    let key = format!("queued-{}", id.0);
    let mut menu =
        rune_kit::Menu::new(format!("{key}-menu")).label(tr("More")).open(true).min_width(super::style::MENU);
    if place > 0 {
        menu =
            menu.item(rune_kit::MenuItem::new(tr("Sooner")).key(format!("{key}-up")).icon(&icons::ARROW_UP).on_select(
                move |s: &mut App| {
                    s.close_queue_menu();
                    s.move_queued(channel_id, id, true);
                },
            ));
    }
    if place + 1 < count {
        menu = menu.item(
            rune_kit::MenuItem::new(tr("Later")).key(format!("{key}-down")).icon(&icons::ARROW_DOWN).on_select(
                move |s: &mut App| {
                    s.close_queue_menu();
                    s.move_queued(channel_id, id, false);
                },
            ),
        );
    }
    let asks = app.may_ask(line.agent);
    if let Some((_, true)) = steer_help(app, &line, channel, &item).filter(|_| asks) {
        menu = menu.item(
            rune_kit::MenuItem::new(tr("Steer")).key(format!("{key}-steer")).icon(&icons::CORNER_DOWN_RIGHT).on_select(
                move |s: &mut App| {
                    s.close_queue_menu();
                    s.steer_queued(channel_id, id);
                },
            ),
        );
    }
    if asks {
        menu = menu.item(rune_kit::MenuItem::new(tr("Run now")).key(format!("{key}-now")).on_select(
            move |s: &mut App| {
                s.close_queue_menu();
                s.run_queued_now(channel_id, id);
            },
        ));
    }
    menu = menu.on_close(App::close_queue_menu);
    super::style::menu_layer(menu, rune_kit::Placement::BottomEnd, k)
}
