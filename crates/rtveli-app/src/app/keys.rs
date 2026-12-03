//! Keyboard shortcuts: the ones the window handles itself, the sheet that lists them (⌘/), and the
//! order ⌘1–⌘9 count chats in.

use rtveli_core::model::{AgentId, ChannelId, ChannelKind, Timestamp};
use rtveli_i18n::mark;

use super::{App, Pane, Section};

/// What the sheet lists: the keys, then what they do. "⌘" reads "Ctrl" off macOS.
pub const SHORTCUTS: &[(&str, &str)] = &[
    (mark("⌘K"), mark("Go to a chat, agent or workflow, or start something new")),
    (mark("⌘F"), mark("Search what was said")),
    (mark("⌘1 – ⌘9"), mark("Open the first nine chats in the list")),
    (mark("⌘0"), mark("See what waits on you, from every chat")),
    (mark("⌘N"), mark("New agent")),
    (mark("Return"), mark("Send; ⇧Return starts a new line")),
    (mark("⌘Return"), mark("While the one agent a message goes to is working, add the message to what it's doing")),
    (mark("⌥Return"), mark("Ask the agent on the side; only you see the answer")),
    (mark("⇧⌘Return"), mark("Start a thread with the agent the message goes to; the chat stays free")),
    (mark("↑"), mark("In an empty message box, bring back your last message")),
    (mark("Esc"), mark("Close a menu, a side answer or the open page. In an empty message box, stop the agents")),
    (mark("⇧⌘B"), mark("Show or hide the list")),
    (mark("⌥⌘I"), mark("Show or hide the details")),
    (mark("⌥⌘B"), mark("Show or hide the browser")),
    (mark("⌘/"), mark("These shortcuts")),
];

/// The system's own dictation, which types into the focused message box, as the sheet names it on
/// this system; Linux has none. The window doesn't start it itself: a Mac's Edit menu has the item.
#[cfg(target_os = "macos")]
pub const DICTATION: Option<(&str, &str)> = Some((
    mark("Edit › Start Dictation…"),
    mark("Dictate into the message box with macOS Dictation, or its shortcut in System Settings"),
));
#[cfg(target_os = "windows")]
pub const DICTATION: Option<(&str, &str)> =
    Some((mark("Win+H"), mark("Dictate into the message box with Windows voice typing")));
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub const DICTATION: Option<(&str, &str)> = None;

/// A chat in the list: a group channel, or an agent's direct messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatRef {
    Channel(ChannelId),
    Agent(AgentId),
}

impl App {
    /// Group channels and agents' direct messages: the pinned ones first, in the order they were
    /// pinned, then the rest, the most recently active first; those with nothing yet last,
    /// channels before agents. The list shows them in this order, so ⌘1 is always the first pin.
    pub fn chat_order(&self) -> Vec<ChatRef> {
        let mut chats: Vec<(Option<Timestamp>, u8, ChatRef)> = Vec::new();
        for channel in self.core.channels().iter().filter(|c| c.kind == ChannelKind::Group) {
            chats.push((self.core.preview(channel.id).map(|p| p.at), 0, ChatRef::Channel(channel.id)));
        }
        for agent in self.core.agents() {
            let last = self.core.direct_channel(agent.id).and_then(|c| self.core.preview(c)).map(|p| p.at);
            chats.push((last, 1, ChatRef::Agent(agent.id)));
        }
        // Newest first; `None` (nothing yet) sorts last, then by kind; the sort is stable for the rest.
        chats.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut rest: Vec<ChatRef> = chats.into_iter().map(|(_, _, chat)| chat).collect();
        let mut order = Vec::with_capacity(rest.len());
        for &pin in self.core.pinned() {
            if let Some(i) = rest.iter().position(|&chat| self.chat_channel(chat) == Some(pin)) {
                order.push(rest.remove(i));
            }
        }
        order.extend(rest);
        order
    }

    /// The channel a chat in the list is: its own, or the agent's direct one.
    pub fn chat_channel(&self, chat: ChatRef) -> Option<ChannelId> {
        match chat {
            ChatRef::Channel(id) => Some(id),
            ChatRef::Agent(agent) => self.core.direct_channel(agent),
        }
    }

    /// ⌘1 opens the list's first chat, ⌘9 its ninth.
    pub fn open_nth_chat(&mut self, n: usize) -> bool {
        let Some(chat) = n.checked_sub(1).and_then(|i| self.chat_order().get(i).copied()) else { return false };
        if !self.may_leave() {
            return true;
        }
        self.section = Section::Chats;
        match chat {
            ChatRef::Channel(id) => self.open_channel(id),
            ChatRef::Agent(id) => self.open_agent(id),
        }
        true
    }

    pub fn toggle_shortcuts(&mut self) {
        self.shortcuts = !self.shortcuts;
        if self.shortcuts {
            self.palette = None;
        }
    }

    pub fn close_shortcuts(&mut self) {
        self.shortcuts = false;
    }

    /// Whether a sheet, the palette or a menu is open over the page. Rune still hands the window
    /// the keys no control took while one is, so shortcuts that change the page check this.
    pub fn covered(&self) -> bool {
        self.shortcuts
            || self.whats_new
            || self.palette.is_some()
            || self.create_menu
            || self.workspace_menu
            || self.details_menu
            || self.help_menu
            || self.language_list_open()
            || self.model_menu
            || self.queue_menu.is_some()
            || self.menu.is_some()
            || self.thread_menu_open()
            || self.agent_editor.picker.is_some()
            || self.add_step_menu_open()
            || self.fields_menu_open()
    }

    /// Whether the workflow canvas's "Add a step" menu shows.
    pub fn add_step_menu_open(&self) -> bool {
        self.pane == Pane::WorkflowEditor && self.workflow_editor.add_menu
    }

    /// Whether a workflow step's Insert field menu shows.
    pub fn fields_menu_open(&self) -> bool {
        self.pane == Pane::WorkflowEditor && self.workflow_editor.fields_menu.is_some()
    }

    /// Put away the details floating over the chat in a narrow window. Whether they were there.
    pub fn close_floating_details(&mut self) -> bool {
        let floating = self.pane == Pane::Chat && self.is_narrow() && self.right_floating;
        if floating {
            self.right_floating = false;
        }
        floating
    }

    /// ⌘F: the palette, which searches what was said once two letters are typed.
    pub fn search(&mut self) {
        self.shortcuts = false;
        if self.palette.is_none() {
            self.toggle_palette();
        }
    }

    /// Esc, when nothing else took it: back from an editor, Settings, the board or Changes to the
    /// chat. The first agent's page has nowhere to go back to.
    pub fn escape(&mut self) -> bool {
        if self.shortcuts || self.whats_new {
            self.shortcuts = false;
            self.whats_new = false;
            return true;
        }
        if self.thread_menu_open() {
            self.thread.menu = false;
            return true;
        }
        if self.create_menu || self.workspace_menu || self.details_menu || self.help_menu || self.language_list_open() {
            self.language_menu = false;
            self.create_menu = false;
            self.workspace_menu = false;
            self.details_menu = false;
            self.help_menu = false;
            return true;
        }
        if self.pane == Pane::Chat && self.close_shown_aside() {
            return true;
        }
        if self.thread_shown() {
            self.close_thread();
            return true;
        }
        if self.close_floating_details() {
            return true;
        }
        if self.pane == Pane::Settings && self.secrets.form.is_some() {
            self.cancel_secret();
            return true;
        }
        if self.pane == Pane::WorkflowEditor && self.workflow_escape() {
            return true;
        }
        // Usage's open form closes before the page does.
        if self.pane == Pane::Usage && self.usage.editing.is_some() {
            self.cancel_usage_form();
            return true;
        }
        if self.pane == Pane::Chat || self.selected_channel().is_none() {
            return false;
        }
        if !self.may_leave() {
            return true;
        }
        self.close_editor();
        self.section = Section::Chats;
        self.pane == Pane::Chat
    }
}
