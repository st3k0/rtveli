//! Threads: side conversations with one agent, started from a message in a chat. The window
//! holds which thread is open in the side slot (or in the chat's place, in a narrow window) and
//! what's typed there; the threads themselves are the workspace's (`Workspace::threads`).

use std::collections::{HashMap, HashSet};

use rtveli_core::model::{AgentId, Channel, ChannelId, ChannelKind, Message, MessageBody, MessageId, ThreadId};
use rtveli_core::{Command, Outcome, ThreadInfo};
use rune::{Key, KeyEvent, TextEdit};
use rune_kit::shell::PaneState;

use super::{App, Followup, Pane, focused};

/// What the thread pane shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    Thread(ThreadId),
    /// A thread about to start from `parent` with `agent`: the first message written here
    /// starts it.
    New {
        parent: MessageId,
        agent: AgentId,
    },
}

/// The thread pane, as the window keeps it.
pub struct ThreadPane {
    pub open: Option<Opened>,
    /// Its width in the side slot.
    pub pane: PaneState,
    /// What's typed in its message box.
    pub composer: TextEdit,
    /// The title being changed in place.
    pub renaming: Option<TextEdit>,
    /// Its … menu is open.
    pub menu: bool,
    /// Delete was chosen once: the pane asks before it goes.
    pub confirm_delete: bool,
    /// Why the last merge didn't happen, and whether that was a conflict.
    pub merge_error: Option<String>,
    pub conflict: bool,
    /// The details' archived threads are shown.
    pub archived_open: bool,
    /// Messages whose thread lines all show, past the first three.
    pub all_lines: HashSet<MessageId>,
    /// The last message marked read in each thread, so it's said once.
    marked: HashMap<ThreadId, MessageId>,
}

impl Default for ThreadPane {
    fn default() -> ThreadPane {
        ThreadPane {
            open: None,
            pane: PaneState::new(440.0).range(360.0, 640.0),
            composer: TextEdit::default(),
            renaming: None,
            menu: false,
            confirm_delete: false,
            merge_error: None,
            conflict: false,
            archived_open: false,
            all_lines: HashSet::new(),
            marked: HashMap::new(),
        }
    }
}

/// A message's thread, as its actions offer it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThreadItem {
    /// Start one from `parent` with `agent`.
    Start { parent: MessageId, agent: AgentId },
    /// One starts from it already, for that agent.
    Open(ThreadId),
    /// It went to no agent: nobody to have a thread with.
    Nobody,
}

impl App {
    /// The open thread's id, once it has started.
    pub fn open_thread(&self) -> Option<ThreadId> {
        match self.thread.open {
            Some(Opened::Thread(id)) if self.pane == Pane::Chat => Some(id),
            _ => None,
        }
    }

    /// Whether the thread pane shows: in the open chat, while it's the main pane.
    pub fn thread_shown(&self) -> bool {
        self.pane == Pane::Chat && self.selected.is_some() && self.thread.open.is_some()
    }

    /// The open thread, as the workspace has it.
    pub fn thread_info(&self) -> Option<ThreadInfo> {
        self.open_thread().and_then(|id| self.core.thread(id))
    }

    /// Open a thread of the open chat (or of another chat, which opens) in the side slot.
    pub fn show_thread(&mut self, thread: ThreadId) {
        self.menu = None;
        let Some(channel) = self.core.thread(thread).map(|t| t.thread.channel) else { return };
        if self.selected != Some(channel) || self.pane != Pane::Chat {
            self.section = super::Section::Chats;
            self.open_channel(channel);
        }
        if self.selected != Some(channel) {
            return;
        }
        if self.thread.open != Some(Opened::Thread(thread)) {
            self.reset_thread_pane();
        }
        self.thread.open = Some(Opened::Thread(thread));
        self.thread.composer.focused = true;
        self.composer.focused = false;
        self.right_floating = false;
        self.core.show_thread(Some(thread));
        self.mark_thread_read();
    }

    /// Reply in thread, from a message's actions: its thread with `agent` if there is one, else
    /// a new one, started by what's written in the pane.
    pub fn reply_in_thread(&mut self, item: ThreadItem) {
        self.menu = None;
        match item {
            ThreadItem::Open(thread) => self.show_thread(thread),
            ThreadItem::Start { parent, agent } => {
                if self.selected.is_none() {
                    return;
                }
                self.reset_thread_pane();
                self.thread.open = Some(Opened::New { parent, agent });
                self.thread.composer = focused("");
                self.composer.focused = false;
                self.right_floating = false;
                self.core.show_thread(None);
            }
            ThreadItem::Nobody => {}
        }
    }

    pub fn close_thread(&mut self) {
        if self.thread.open.take().is_some() {
            self.reset_thread_pane();
            self.core.show_thread(None);
            self.composer.focused = true;
        }
    }

    fn reset_thread_pane(&mut self) {
        self.thread.composer = TextEdit::default();
        self.thread.renaming = None;
        self.thread.menu = false;
        self.thread.confirm_delete = false;
        self.thread.merge_error = None;
        self.thread.conflict = false;
    }

    /// The agent a thread from `message` would be with: its author, when that's an agent here;
    /// for a person's message, the one agent it went to.
    pub fn thread_agent(&self, channel: &Channel, message: &Message) -> Option<AgentId> {
        if let Some(agent) = message.author.agent() {
            return channel.spec.members.contains(&agent).then_some(agent);
        }
        let words = match &message.body {
            MessageBody::User { text, .. } => text.as_str(),
            _ => return None,
        };
        let named: Vec<AgentId> = rtveli_core::model::mentions(words)
            .iter()
            .filter_map(|n| {
                channel
                    .spec
                    .members
                    .iter()
                    .copied()
                    .find(|&a| self.core.agent(a).is_some_and(|agent| agent.name().eq_ignore_ascii_case(n)))
            })
            .collect();
        match named.as_slice() {
            [one] => return Some(*one),
            [] => {}
            _ => return None,
        }
        if channel.kind == ChannelKind::Direct || channel.spec.members.len() == 1 {
            return channel.spec.members.first().copied();
        }
        if let Some(lead) = channel.spec.lead {
            return Some(lead);
        }
        // Whoever answered it: the first agent to speak after it.
        let history = self.core.messages(channel.id);
        let at = history.iter().position(|m| m.id == message.id)?;
        history[at + 1..].iter().find_map(|m| m.author.agent()).filter(|a| channel.spec.members.contains(a))
    }

    /// What a block's thread item does: open the thread that starts from one of `messages` for
    /// its agent, or start one from `parent`.
    pub fn thread_item(
        &self,
        channel: &Channel,
        threads: &[ThreadInfo],
        messages: &[MessageId],
        parent: &Message,
    ) -> ThreadItem {
        let Some(agent) = self.thread_agent(channel, parent) else { return ThreadItem::Nobody };
        match threads.iter().find(|t| t.thread.agent == agent && messages.contains(&t.thread.parent)) {
            Some(t) => ThreadItem::Open(t.thread.id),
            None => ThreadItem::Start { parent: parent.id, agent },
        }
    }

    /// Send what's written in the pane: into the thread, or as the first message of a new one.
    pub fn thread_send(&mut self) {
        let Some(channel) = self.selected else { return };
        let text = self.thread.composer.text.trim().to_string();
        if text.is_empty() {
            return;
        }
        match self.thread.open {
            Some(Opened::New { parent, agent }) => {
                let command = Command::StartThread {
                    channel,
                    parent: Some(parent),
                    agent: Some(agent),
                    text,
                    attachments: Vec::new(),
                };
                // The pane shows the thread next, so this waits for its id.
                match self.core.execute(command) {
                    Ok(Outcome::ThreadStarted(thread)) => self.show_thread(thread),
                    Ok(_) => {}
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
            Some(Opened::Thread(thread)) => {
                self.thread.composer = focused("");
                let command = Command::Send {
                    channel,
                    text: text.clone(),
                    attachments: Vec::new(),
                    reply_to: None,
                    model: None,
                    plan: false,
                    thread: Some(thread),
                };
                self.post(command, Followup::Thread { thread, text });
            }
            None => {}
        }
    }

    /// ⌘Return in the pane, or its Steer: add what's written to the work under way in it.
    pub fn thread_steer(&mut self) {
        let (Some(channel), Some(thread)) = (self.selected, self.open_thread()) else { return };
        let text = self.thread.composer.text.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.thread.composer = focused("");
        let command = Command::Steer {
            channel,
            text: text.clone(),
            attachments: Vec::new(),
            reply_to: None,
            thread: Some(thread),
        };
        self.post(command, Followup::Thread { thread, text });
    }

    /// Whether the thread's agent is at work in it, so Return queues and ⌘Return steers.
    pub fn thread_working(&self) -> Option<AgentId> {
        let info = self.thread_info()?;
        info.sessions.iter().find(|s| s.agent == info.thread.agent && s.status.is_busy()).map(|s| s.agent)
    }

    /// The pane's Ask on the side: what's written goes to the thread's agent as a side question
    /// about the thread, answered on its card.
    pub fn thread_aside(&mut self) {
        let (Some(channel), Some(info)) = (self.selected, self.thread_info()) else { return };
        let agent = info.thread.agent;
        let text = self.thread.composer.text.trim().to_string();
        self.open_aside(agent);
        if text.is_empty() || self.side_asking(agent) {
            return;
        }
        self.thread.composer = TextEdit::new("");
        self.asides.field.focused = false;
        self.ask_aside_about(channel, agent, text, Some(info.thread.id));
    }

    /// The pane's message box heard a key: ⌘Return steers, Escape on an empty box closes it.
    pub fn thread_key(&mut self, key: &KeyEvent) -> bool {
        if key.key == Key::Enter && key.mods.cmd && !key.mods.shift && !key.mods.alt {
            self.thread_steer();
            return true;
        }
        if key.key == Key::Escape && self.thread.composer.text.trim().is_empty() {
            self.close_thread();
            return true;
        }
        false
    }

    /// Show every thread line under a message, or only the first three again.
    pub fn toggle_all_lines(&mut self, message: MessageId) {
        if !self.thread.all_lines.remove(&message) {
            self.thread.all_lines.insert(message);
        }
    }

    /// The details' archived threads: shown, or folded away.
    pub fn toggle_archived_threads(&mut self) {
        self.thread.archived_open = !self.thread.archived_open;
    }

    /// Answer a permission question asked in the open thread.
    pub fn answer_in_thread(&mut self, agent: AgentId, option_id: Option<String>) {
        let (Some(channel), Some(thread)) = (self.selected, self.open_thread()) else { return };
        self.answer_at(channel, agent, option_id, Some(thread));
    }

    /// Take something waiting in the open thread out of its queue.
    pub fn cancel_queued_in_thread(&mut self, item: rtveli_core::WorkId) {
        let (Some(channel), Some(thread)) = (self.selected, self.open_thread()) else { return };
        self.post(Command::CancelQueued { channel, item, thread: Some(thread) }, Followup::Chat);
    }

    pub fn stop_thread(&mut self, thread: ThreadId) {
        self.post(Command::StopThread { thread }, Followup::Chat);
    }

    pub fn toggle_thread_menu(&mut self) {
        self.thread.menu = !self.thread.menu;
    }

    /// Whether the pane's … menu shows.
    pub fn thread_menu_open(&self) -> bool {
        self.thread.menu && self.thread_shown()
    }

    pub fn close_thread_menu(&mut self) {
        self.thread.menu = false;
    }

    /// Press the title, or Rename in the menu: the title turns into a field.
    pub fn begin_thread_rename(&mut self) {
        self.thread.menu = false;
        if let Some(info) = self.thread_info() {
            self.thread.renaming = Some(focused(&info.thread.title));
        }
    }

    pub fn cancel_thread_rename(&mut self) {
        self.thread.renaming = None;
    }

    pub fn save_thread_rename(&mut self) {
        let Some(thread) = self.open_thread() else { return };
        let Some(field) = self.thread.renaming.take() else { return };
        let title = field.text.trim().to_string();
        if title.is_empty() || self.core.thread(thread).is_some_and(|t| t.thread.title == title) {
            return;
        }
        self.post(Command::RenameThread { thread, title }, Followup::Chat);
    }

    /// Escape or Return in the title's field.
    pub fn thread_title_key(&mut self, key: &KeyEvent) -> bool {
        if key.key == Key::Escape {
            self.cancel_thread_rename();
            return true;
        }
        false
    }

    pub fn archive_thread(&mut self, thread: ThreadId, archived: bool) {
        self.thread.menu = false;
        let command = if archived { Command::ArchiveThread { thread } } else { Command::RestoreThread { thread } };
        self.post(command, Followup::Chat);
    }

    /// The first press asks, in the pane; the second deletes the thread and closes the pane.
    pub fn delete_thread(&mut self) {
        self.thread.menu = false;
        let Some(thread) = self.open_thread() else { return };
        if !self.thread.confirm_delete {
            self.thread.confirm_delete = true;
            return;
        }
        self.thread.confirm_delete = false;
        self.close_thread();
        self.post(Command::DeleteThread { thread }, Followup::Chat);
    }

    pub fn cancel_thread_delete(&mut self) {
        self.thread.confirm_delete = false;
    }

    /// Merge the open thread's branch into its agent's. It waits: what comes back (a conflict)
    /// shows in the pane.
    pub fn merge_thread(&mut self) {
        let Some(thread) = self.open_thread() else { return };
        let result = self.core.execute(Command::MergeThread { thread });
        self.thread.conflict = result.as_ref().is_err_and(super::changes::is_conflict);
        self.thread.merge_error = result.err().map(|e| e.to_string());
    }

    /// After a conflict: ask the thread's agent, in the thread, to sort it out.
    pub fn ask_to_sort_out_merge(&mut self) {
        let (Some(channel), Some(info)) = (self.selected, self.thread_info()) else { return };
        let into = self.core.branch_of(info.thread.agent).map(|b| b.name).unwrap_or_default();
        // For the agent, in its words: as Changes' "ask to rebase" is.
        let text = format!(
            "Your branch changes the same lines as {into}. Bring {into} into it, keep both changes' intent, run the \
             tests, and tell me when it merges cleanly."
        );
        self.thread.merge_error = None;
        self.thread.conflict = false;
        let thread = info.thread.id;
        let command = Command::Send {
            channel,
            text: text.clone(),
            attachments: Vec::new(),
            reply_to: None,
            model: None,
            plan: false,
            thread: Some(thread),
        };
        self.post(command, Followup::Thread { thread, text });
    }

    /// Older messages of the open thread, a page at a time.
    pub fn load_earlier_in_thread(&mut self) {
        let Some(thread) = self.open_thread() else { return };
        if let Err(e) = self.core.load_earlier_in_thread(thread) {
            self.error = Some(e.to_string());
        }
    }

    /// The open thread is read up to its last message, while the window has focus.
    pub(super) fn mark_thread_read(&mut self) {
        if !self.focused {
            return;
        }
        let (Some(channel), Some(thread)) = (self.selected, self.open_thread()) else { return };
        if self.core.thread(thread).is_none_or(|t| t.unread == 0) {
            return;
        }
        let Some(last) = self.core.thread_messages(thread).last().map(|m| m.id) else { return };
        if self.thread.marked.get(&thread).is_some_and(|&m| m >= last) {
            return;
        }
        self.thread.marked.insert(thread, last);
        self.post(Command::MarkRead { channel, message: last, thread: Some(thread) }, Followup::Chat);
    }

    /// In a thread, from the message box: the chip, or ⇧⌘Return.
    pub fn toggle_composer_thread(&mut self) {
        self.composer_thread = !self.composer_thread;
        if self.composer_thread {
            self.asking_several = None;
        }
    }

    /// Why the message box can't start a thread now, if it can't: no agent, or several.
    pub fn composer_thread_blocked(&self) -> Option<&'static str> {
        let channel = self.selected_channel()?;
        let named = rtveli_core::model::mentions(&self.composer.text);
        let members = named
            .iter()
            .filter(|n| {
                channel
                    .spec
                    .members
                    .iter()
                    .any(|&a| self.core.agent(a).is_some_and(|x| x.name().eq_ignore_ascii_case(n)))
            })
            .count();
        if members > 1 || named.iter().any(|n| n.eq_ignore_ascii_case(rtveli_core::model::MENTION_ALL)) {
            return Some(rtveli_i18n::mark("A thread is with one agent. Mention just one."));
        }
        if self.chip_agent().is_none() {
            return Some(rtveli_i18n::mark("Mention an agent to start a thread."));
        }
        None
    }

    /// Send what's written as the start of a new thread: it's posted in the chat, and only the
    /// thread works on it. The pane opens on it.
    pub fn send_in_thread(&mut self) {
        let Some(channel) = self.selected else { return };
        let text = self.composer.text.trim().to_string();
        if text.is_empty() && self.attaching.is_empty() {
            return;
        }
        if let Some(why) = self.composer_thread_blocked() {
            self.hint = Some(rtveli_i18n::tr(why));
            return;
        }
        let agent = self.chip_agent();
        let attachments: Vec<_> = self.attaching.iter().map(|a| a.id).collect();
        let command = Command::StartThread { channel, parent: None, agent, text, attachments };
        // The pane shows the thread next, so this waits for its id.
        match self.core.execute(command) {
            Ok(outcome) => {
                self.composer = TextEdit::default();
                self.attaching.clear();
                self.replying = None;
                self.composer_thread = false;
                self.hint = None;
                self.keep_drafts();
                if let Outcome::ThreadStarted(thread) = outcome {
                    self.show_thread(thread);
                }
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    /// A Waiting on you entry, or a notification: its chat, with its thread open when it's in
    /// one.
    pub fn open_need(&mut self, channel: Option<ChannelId>, agent: Option<AgentId>, thread: Option<ThreadId>) {
        match thread {
            Some(thread) if self.core.thread(thread).is_some() => {
                self.section = super::Section::Chats;
                self.show_thread(thread);
            }
            _ => self.open_need_chat(channel, agent),
        }
    }
}
