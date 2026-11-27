//! What needs the person: news they haven't read (each channel is marked read while they look at
//! it), and notifications while the window is in the background: an agent's question, a
//! workflow waiting for approval, and news once the agent's turn is over.

use std::collections::{HashMap, HashSet};

use rtveli_core::model::{AgentId, ChannelId, ChannelKind, MessageId, RunId};
use rtveli_core::{Command, Need};
use rtveli_i18n::{tr, trf, trn};

use super::{App, Followup, Pane};

/// One notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    pub title: String,
    pub body: String,
}

/// Where notifications go.
pub enum Notifier {
    /// Nowhere: the person turned them off.
    Off,
    /// The system's notifications.
    System,
    /// Kept, for tests and previews.
    Record(Vec<Alert>),
}

impl Notifier {
    fn send(&mut self, alert: Alert) {
        match self {
            Notifier::Off => {}
            Notifier::Record(sent) => sent.push(alert),
            Notifier::System => {
                // Showing one can block for a moment (macOS); never on the window's thread.
                let spawned = std::thread::Builder::new().name("notify".into()).spawn(move || {
                    let shown = notify_rust::Notification::new()
                        .appname("Rtveli")
                        .summary(&alert.title)
                        .body(&alert.body)
                        .show();
                    if let Err(e) = shown {
                        tracing::warn!("could not show a notification: {e}");
                    }
                });
                if let Err(e) = spawned {
                    tracing::warn!("could not show a notification: {e}");
                }
            }
        }
    }

    /// What was kept, for tests.
    #[cfg(test)]
    pub fn sent(&self) -> &[Alert] {
        match self {
            Notifier::Record(sent) => sent,
            _ => &[],
        }
    }
}

/// What the person has been told about, so each thing is told once.
#[derive(Default)]
pub struct Watch {
    /// Whether the first look is done: what's there when a workspace opens isn't news.
    primed: bool,
    asked: HashSet<(ChannelId, AgentId, String)>,
    approvals: HashSet<RunId>,
    unread: HashMap<ChannelId, usize>,
    /// Channels with new news, told once their agents' turns there are over.
    pending: HashSet<ChannelId>,
    /// The last place each channel was marked read, so it's asked once.
    marked: HashMap<ChannelId, MessageId>,
}

impl App {
    /// The window gained or lost focus.
    pub fn focus_changed(&mut self, focused: bool) {
        self.focused = focused;
        if !focused {
            self.hide_secret_values(false);
        }
        self.mark_read();
    }

    /// A chat read up to its last message, from its menu in the list.
    pub fn mark_chat_read(&mut self, channel: ChannelId) {
        self.menu = None;
        let Some(last) = self.core.messages(channel).last().map(|m| m.id) else { return };
        self.watch.marked.insert(channel, last);
        self.post(Command::MarkRead { channel, message: last, thread: None }, Followup::Chat);
    }

    /// Pin a chat to the top of the list, or unpin it, from its menu or the details'. The row
    /// moves when the answer comes back; on a server that takes a moment.
    pub fn pin_chat(&mut self, channel: ChannelId, pinned: bool) {
        self.menu = None;
        self.details_menu = false;
        self.post(Command::PinChat { channel, pinned }, Followup::Chat);
    }

    /// Whether the chat is pinned to the top of the list.
    pub fn is_pinned(&self, channel: ChannelId) -> bool {
        self.core.pinned().contains(&channel)
    }

    /// The open channel is read up to its last message, while the window has focus.
    pub(super) fn mark_read(&mut self) {
        if !self.focused || self.pane != Pane::Chat {
            return;
        }
        self.mark_thread_read();
        let Some(channel) = self.selected else { return };
        if self.core.unread(channel) == 0 {
            return;
        }
        let Some(last) = self.core.messages(channel).last().map(|m| m.id) else { return };
        if self.watch.marked.get(&channel).is_some_and(|&marked| marked >= last) {
            return;
        }
        self.watch.marked.insert(channel, last);
        self.post(Command::MarkRead { channel, message: last, thread: None }, Followup::Chat);
    }

    /// Find what's new since the last look, and tell the person while the window is in the
    /// background.
    pub(super) fn watch(&mut self) {
        let mut alerts = Vec::new();
        let mut asked = HashSet::new();
        let mut approvals = HashSet::new();
        // The same list the Waiting on you page shows, so the two never disagree.
        let needs = self.core.needs();
        for channel in self.core.channels() {
            let id = channel.id;
            let group = (channel.kind == ChannelKind::Group).then(|| channel.name().to_string());
            for need in &needs {
                // An agent asks, or hands the person a tab in their browser: told once each.
                let (here, agent, key, alert) = match need {
                    // Only owners may answer an agent only owners may ask, so only they hear of it.
                    Need::Permission { channel, agent, request, .. } if self.may_ask(*agent) => (
                        *channel,
                        *agent,
                        request.title.clone(),
                        Alert {
                            title: trf("{name} asks to", &[("name", &self.agent_name(*agent))]),
                            body: request.title.clone(),
                        },
                    ),
                    Need::Browser { channel, agent, text } => (
                        *channel,
                        *agent,
                        format!("browser: {text}"),
                        Alert {
                            title: trf(
                                "{name} is waiting for you in the browser",
                                &[("name", &self.agent_name(*agent))],
                            ),
                            body: if text.is_empty() {
                                tr("Finish there, then press Continue on the page.")
                            } else {
                                text.clone()
                            },
                        },
                    ),
                    // Only an owner can answer one, so only owners hear of it.
                    Need::Secret { channel, agent, name, why, .. } if self.core.place().can_manage() => (
                        *channel,
                        *agent,
                        format!("secret: {name}"),
                        Alert {
                            title: trf(
                                "{agent} asks for {secret}",
                                &[("agent", &self.agent_name(*agent)), ("secret", name)],
                            ),
                            body: why.clone(),
                        },
                    ),
                    Need::PageSite { channel, agent, site } => (
                        *channel,
                        *agent,
                        format!("site: {site}"),
                        Alert {
                            title: trf(
                                "{name} asks to open pages on {site}",
                                &[("name", &self.agent_name(*agent)), ("site", site)],
                            ),
                            body: tr("In the browser panel, beside the chat. You can see what it does there."),
                        },
                    ),
                    _ => continue,
                };
                if here != id {
                    continue;
                }
                let key = (id, agent, key);
                if !self.watch.asked.contains(&key) {
                    alerts.push(alert);
                }
                asked.insert(key);
            }

            let unread = self.core.unread(id);
            let before = self.watch.unread.insert(id, unread).unwrap_or(0);
            if unread > before {
                self.watch.pending.insert(id);
            } else if unread == 0 {
                self.watch.pending.remove(&id);
            }
            // Told once the turn is over, not each time an agent pauses (to ask, or to use a tool).
            let working = !self.core.busy(id).is_empty();
            if self.watch.pending.contains(&id) && !working {
                self.watch.pending.remove(&id);
                if let Some(preview) = self.core.preview(id) {
                    let who = match &preview.author {
                        rtveli_core::model::Author::Agent(a) => a.name.clone(),
                        rtveli_core::model::Author::Person(p) => p.name.clone(),
                        _ => "Rtveli".into(),
                    };
                    // News from a thread names it: "Rusa in #harvest › Fix CSV export".
                    let thread = self.core.threads(id).into_iter().find(|t| {
                        !t.thread.archived
                            && self.core.thread_messages(t.thread.id).last().is_some_and(|m| m.at == preview.at)
                    });
                    let mut title = match (&group, thread) {
                        (Some(channel), Some(t)) => trf(
                            "{name} in #{channel} \u{203a} {thread}",
                            &[("name", &who), ("channel", channel), ("thread", &t.thread.title)],
                        ),
                        (None, Some(t)) => format!("{who} \u{203a} {}", t.thread.title),
                        (Some(channel), None) => trf("{name} in #{channel}", &[("name", &who), ("channel", channel)]),
                        (None, None) => who,
                    };
                    if unread > 1 {
                        title = format!("{title} \u{b7} {}", trn(unread as u64, "{n} new", "{n} new", &[]));
                    }
                    alerts.push(Alert { title, body: preview.text });
                }
            }
        }
        for need in &needs {
            let Need::Approval { channel, run, name, .. } = need else { continue };
            if !self.watch.approvals.contains(run) {
                let body = match self.core.channel(*channel) {
                    Some(c) => trf("Approve or reject it in #{channel}.", &[("channel", c.name())]),
                    None => tr("Approve or reject it."),
                };
                alerts.push(Alert { title: trf("{name} needs your approval", &[("name", name)]), body });
            }
            approvals.insert(*run);
        }
        self.watch.asked = asked;
        self.watch.approvals = approvals;
        // The first look, as a workspace opens (a server's state is loaded by then), only notes
        // what's there.
        if !self.watch.primed {
            self.watch.primed = true;
            self.watch.pending.clear();
            return;
        }
        if !self.focused {
            for alert in alerts {
                self.notifier.send(alert);
            }
        }
    }

    fn agent_name(&self, agent: AgentId) -> String {
        self.core.agent(agent).map_or_else(|| tr("An agent"), |a| a.name().to_string())
    }

    /// Turn notifications on or off; on this computer, the choice is kept.
    pub fn set_notifications(&mut self, on: bool) {
        self.notifier = if on { Notifier::System } else { Notifier::Off };
        self.prefs.notifications = on;
        self.save_prefs();
    }

    pub fn notifications_on(&self) -> bool {
        !matches!(self.notifier, Notifier::Off)
    }
}
