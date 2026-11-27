//! What you can do with what's in a chat: copy, retry, quote and edit a message (on hover or a
//! right-click), open links, mentions and files, fold and unfold steps, thoughts and diffs, and
//! the composer's keys (Escape stops, Up brings your last message back) and pastes.

use std::path::{Path, PathBuf};

use rtveli_core::model::{
    AgentId, AskedBy, Attachment, Channel, ChannelId, ChannelKind, MessageBody, MessageId, ProviderKind, TaskId,
    WorkflowId,
};
use rtveli_core::{Command, Place};
use rtveli_i18n::{tr, trf};
use rune::FileDialogOptions;
use rune::{ClipboardContent, Key, KeyEvent, PointerPress, Tx};

use super::{App, Followup, focused};

/// How wide a picture attachment shows in a message.
pub const THUMBNAIL_WIDTH: f32 = 260.0;

/// Links in agents' text that open an agent's chat: `rtveli://agent/3`.
pub const AGENT_LINK: &str = "rtveli://agent/";

/// What a message (or an agent's turn) offers: its words to copy or quote, a message to send
/// again, and your own words to edit and send again.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    /// The message the actions hang on: a bubble, or a turn's first entry.
    pub anchor: MessageId,
    /// Its words, as written (markdown for agents).
    pub text: String,
    /// Your message that this turn answered, to ask again: only on an agent's latest turn,
    /// while it isn't working.
    pub retry: Option<String>,
    /// Your message's words, to change in place.
    pub edit: Option<String>,
    /// The message a reply answers: the one with these words.
    pub reply: Option<MessageId>,
    /// Its last entry: a fork from here takes the history up to and including it.
    pub last: MessageId,
    /// Its thread: one to open, one to start, or none to have. `None` inside a thread, where
    /// there are no threads (and no forks).
    pub thread: Option<super::ThreadItem>,
}

/// What a right-click opened a menu on.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuTarget {
    Message(Said),
    /// A channel or an agent's direct messages, in the list.
    Chat(ChannelId),
    Agent(AgentId),
    Workflow(WorkflowId),
    /// A step's card in the open workflow, by its serial.
    WorkflowStep(u32),
    Task(TaskId),
    Provider(ProviderKind),
    /// A file a message names or carries.
    File(PathBuf),
}

/// The menu a right-click opened, and where it was opened.
#[derive(Clone, Debug, PartialEq)]
pub struct ContextMenu {
    pub target: MenuTarget,
    pub at: PointerPress,
}

impl ContextMenu {
    /// The message it was opened on, if it was.
    pub fn said(&self) -> Option<&Said> {
        match &self.target {
            MenuTarget::Message(said) => Some(said),
            _ => None,
        }
    }
}

/// Where opened files go: the system's default app, or kept, for tests.
#[derive(Debug)]
pub enum Opener {
    System,
    Record(Vec<PathBuf>),
}

impl Opener {
    fn open(&mut self, path: &Path) -> Result<(), String> {
        match self {
            Opener::Record(opened) => {
                opened.push(path.to_path_buf());
                Ok(())
            }
            Opener::System => {
                let program = if cfg!(target_os = "macos") {
                    "open"
                } else if cfg!(target_os = "windows") {
                    "explorer"
                } else {
                    "xdg-open"
                };
                std::process::Command::new(program).arg(path).spawn().map(|_| ()).map_err(|e| {
                    trf(
                        "Could not open {name}: {error}",
                        &[("name", &path.display().to_string()), ("error", &e.to_string())],
                    )
                })
            }
        }
    }
}

impl App {
    /// The pointer came onto (or left) a message's area.
    pub fn hover(&mut self, anchor: MessageId, inside: bool) {
        if inside {
            self.hovered = Some(anchor);
        } else if self.hovered == Some(anchor) {
            self.hovered = None;
            // Its "Copied" tick has said its piece.
            self.copied = None;
        }
    }

    /// Copy `text`; `key` says what was copied, so its button can say so.
    pub fn copy(&mut self, key: String, text: &str, tx: &mut Tx) {
        tx.copy(text.to_string());
        self.copied = Some(key);
        self.menu = None;
    }

    /// Answer an agent's question: an option pressed, or what was typed for it.
    pub fn answer_question(&mut self, channel: ChannelId, message: MessageId, answer: Option<String>) {
        let answer =
            answer.unwrap_or_else(|| self.answers.get(&message).map(|t| t.text.trim().to_string()).unwrap_or_default());
        if answer.is_empty() {
            return;
        }
        self.answers.remove(&message);
        self.post(Command::AnswerQuestion { channel, message, answer }, Followup::Chat);
    }

    /// Approve an agent's plan, or drop it.
    pub fn answer_plan(&mut self, channel: ChannelId, message: MessageId, approve: bool) {
        self.changing_plan = None;
        let answer = if approve { rtveli_core::PlanAnswer::Approve } else { rtveli_core::PlanAnswer::Discard };
        self.post(Command::AnswerPlan { channel, message, answer }, Followup::Chat);
    }

    /// Open (or close) the field that says what to change in a plan.
    pub fn toggle_plan_changes(&mut self, message: MessageId) {
        if self.changing_plan == Some(message) {
            self.changing_plan = None;
        } else {
            self.changing_plan = Some(message);
            self.answers.insert(message, focused(""));
        }
    }

    /// Send what to change in a plan: the agent plans again with it.
    pub fn send_plan_changes(&mut self, channel: ChannelId, message: MessageId) {
        let note = self.answers.get(&message).map(|t| t.text.trim().to_string()).unwrap_or_default();
        if note.is_empty() {
            return;
        }
        self.answers.remove(&message);
        self.changing_plan = None;
        let answer = rtveli_core::PlanAnswer::Edit { note };
        self.post(Command::AnswerPlan { channel, message, answer }, Followup::Chat);
    }

    /// Send the message being written to several agents at once, or not: the channel's first two
    /// are picked to start with.
    pub fn toggle_ask_several(&mut self) {
        self.composer_thread = false;
        self.asking_several = match self.asking_several.take() {
            Some(_) => None,
            None => Some(
                self.selected_channel().map(|c| c.spec.members.iter().take(2).copied().collect()).unwrap_or_default(),
            ),
        };
    }

    /// Add or take out one of the agents the message goes to at once (up to three).
    pub fn toggle_asked(&mut self, agent: AgentId) {
        let Some(asked) = &mut self.asking_several else { return };
        if let Some(i) = asked.iter().position(|&a| a == agent) {
            asked.remove(i);
        } else if asked.len() < 3 {
            asked.push(agent);
        }
    }

    /// Keep one agent's attempt; the others' branches go back.
    pub fn keep_attempt(&mut self, channel: ChannelId, message: MessageId, agent: AgentId, merge: bool) {
        self.post(Command::KeepAttempt { channel, message, agent, merge }, Followup::Chat);
    }

    /// Ask for a plan first with the message being written, or not.
    pub fn toggle_composer_plan(&mut self) {
        self.composer_plan = !self.composer_plan;
    }

    /// Start an agent that stopped mid-work again, with what it was doing.
    pub fn restart_agent(&mut self, agent: AgentId, channel: ChannelId) {
        self.post(Command::RestartAgent { agent, channel, thread: None }, Followup::Chat);
    }

    /// Ask the open chat again what you asked before.
    pub fn retry(&mut self, text: String) {
        self.menu = None;
        let Some(channel) = self.selected else { return };
        self.hint = None;
        self.error = None;
        let command = Command::Send {
            channel,
            text: text.clone(),
            attachments: Vec::new(),
            reply_to: None,
            model: None,
            plan: false,
            thread: None,
        };
        self.post(command, Followup::Send { channel, text, attachments: Vec::new() });
    }

    /// The one agent the message being written goes to, for a model picked for it alone: the
    /// direct chat's agent, the one agent it mentions, the agent a reply answers, the lead, or
    /// the channel's only agent. `None` when it goes to several or none.
    pub fn chip_agent(&self) -> Option<AgentId> {
        let channel = self.selected_channel()?;
        let named = rtveli_core::model::mentions(&self.composer.text);
        if named.iter().any(|n| n.eq_ignore_ascii_case(rtveli_core::model::MENTION_ALL)) {
            return None;
        }
        let members: Vec<AgentId> = named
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
        match members.as_slice() {
            [one] => return Some(*one),
            [] => {}
            _ => return None,
        }
        if let [only] = channel.spec.members.as_slice() {
            return Some(*only);
        }
        let answered = self.replying.as_ref().and_then(|r| {
            self.core.messages(channel.id).iter().find(|m| m.id == r.message).and_then(|m| m.author.agent())
        });
        answered.filter(|a| channel.spec.members.contains(a)).or(channel.spec.lead)
    }

    /// Whether this person may ask `agent` something, or answer it: always on this computer and
    /// for owners; a member, unless only owners may ask it.
    pub fn may_ask(&self, agent: AgentId) -> bool {
        self.core.place().can_manage() || self.core.agent(agent).is_none_or(|a| a.spec.asked_by != AskedBy::Owners)
    }

    /// For a member on a server, the agent only owners may ask that the message being written
    /// would reach: Send is off, and the route line says why. `None` for owners, on this computer,
    /// and when it reaches no such agent. A thread starts with whom the message routes to.
    pub fn owners_only_route(&self) -> Option<AgentId> {
        if self.core.place().can_manage() {
            return None;
        }
        let channel = self.selected_channel()?;
        let targets = match &self.asking_several {
            Some(several) => several.clone(),
            None => self.draft_targets(channel),
        };
        targets.into_iter().find(|&a| !self.may_ask(a))
    }

    /// For a member on a server, the agent of a direct chat only owners may ask: the whole
    /// message box is off, since everything typed there would go to it.
    pub fn owners_only_chat(&self, channel: &Channel) -> Option<AgentId> {
        if channel.kind != ChannelKind::Direct {
            return None;
        }
        channel.spec.members.first().copied().filter(|&a| !self.may_ask(a))
    }

    /// The agents the message being written goes to, as the core routes it: a direct chat's
    /// agent; the channel's agents it mentions (all of them for @all); else the lead, the only
    /// agent, or the agent a reply answers.
    fn draft_targets(&self, channel: &Channel) -> Vec<AgentId> {
        let members = &channel.spec.members;
        if channel.kind == ChannelKind::Direct {
            return members.clone();
        }
        let named = rtveli_core::model::mentions(&self.composer.text);
        if named.is_empty() {
            let answered = self.replying.as_ref().and_then(|r| {
                self.core.messages(channel.id).iter().find(|m| m.id == r.message).and_then(|m| m.author.agent())
            });
            let only = if let [only] = members.as_slice() { Some(*only) } else { None };
            let lead = channel.spec.lead.filter(|l| members.contains(l));
            return lead.or(only).or(answered.filter(|a| members.contains(a))).into_iter().collect();
        }
        if named.iter().any(|n| n.eq_ignore_ascii_case(rtveli_core::model::MENTION_ALL)) {
            return members.clone();
        }
        members
            .iter()
            .copied()
            .filter(|&a| self.core.agent(a).is_some_and(|x| named.iter().any(|n| x.name().eq_ignore_ascii_case(n))))
            .collect()
    }

    pub fn toggle_model_menu(&mut self) {
        self.model_menu = !self.model_menu;
    }

    pub fn close_model_menu(&mut self) {
        self.model_menu = false;
    }

    /// Answer the message being written with `model`, or with its agent's own for `None`.
    pub fn pick_model(&mut self, model: Option<String>) {
        self.composer_model = model;
        self.model_menu = false;
    }

    /// A new chat with this one's agents and its history up to `message`, opened. It waits for
    /// the answer, since the next screen is the new chat.
    pub fn fork_from(&mut self, message: MessageId) {
        self.menu = None;
        let Some(channel) = self.selected else { return };
        match self.core.execute(Command::ForkChannel { channel, message, name: None }) {
            Ok(rtveli_core::Outcome::ChannelCreated(id)) => self.open_channel(id),
            Ok(_) => {}
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    /// Ask where to save the open chat as Markdown.
    pub fn export_chat(&mut self, tx: &mut Tx) {
        let Some(channel) = self.selected_channel() else { return };
        let name: String =
            channel.name().chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
        let options = FileDialogOptions {
            title: tr("Save the chat"),
            file_name: Some(format!("{name}.md")),
            ..FileDialogOptions::default()
        }
        .filter("Markdown", &["md"]);
        tx.save_file(options, |s: &mut App, answer, _| match answer {
            Ok(Some(path)) => s.save_chat(&path),
            Ok(None) => {}
            Err(e) => s.error = Some(e.to_string()),
        });
    }

    pub fn save_chat(&mut self, path: &std::path::Path) {
        let Some(channel) = self.selected else { return };
        let saved = self.core.export_chat(channel).map_err(|e| e.to_string()).and_then(|text| {
            std::fs::write(path, text).map_err(|e| {
                trf(
                    "Could not save {name}: {error}",
                    &[("name", &path.display().to_string()), ("error", &e.to_string())],
                )
            })
        });
        if let Err(e) = saved {
            self.error = Some(e);
        }
    }

    /// Answer a message in the open chat: the message box says what it answers.
    pub fn reply_to(&mut self, message: MessageId) {
        self.menu = None;
        let Some(channel) = self.selected else { return };
        if let Some(original) = self.core.messages(channel).iter().find(|m| m.id == message) {
            self.replying = Some(rtveli_core::model::Reply::to(original));
            self.composer.focused = true;
        }
    }

    pub fn cancel_reply(&mut self) {
        self.replying = None;
    }

    /// Go to the message a reply answers, bringing it back if it's further up than what's held.
    pub fn go_to_original(&mut self, message: MessageId, tx: &mut Tx) {
        let Some(channel) = self.selected else { return };
        if let Err(e) = self.core.load_earlier_to(channel, message) {
            self.error = Some(e.to_string());
            return;
        }
        self.highlight = Some(message);
        tx.scroll_center_in("conversation", format!("message-{}", message.0));
    }

    /// Start a reply that quotes `text`.
    pub fn quote(&mut self, text: &str) {
        self.menu = None;
        let quoted: Vec<String> = text.trim().lines().map(|l| format!("> {l}")).collect();
        let rest = self.composer.text.trim();
        let draft = if rest.is_empty() {
            format!("{}\n\n", quoted.join("\n"))
        } else {
            format!("{}\n\n{rest}", quoted.join("\n"))
        };
        self.composer = focused(&draft);
    }

    /// Change your message `message` in place: its bubble becomes a field with its words.
    pub fn begin_edit(&mut self, message: MessageId, text: &str) {
        self.menu = None;
        self.editing = Some((message, focused(text)));
        self.composer.focused = false;
    }

    pub fn cancel_edit(&mut self) {
        self.editing = None;
        self.composer.focused = true;
    }

    /// Save the change. Agents that already had the message hear of it at their next turn.
    pub fn save_edit(&mut self) {
        let (Some(channel), Some((message, field))) = (self.selected, &self.editing) else { return };
        let command = Command::EditMessage { channel, message: *message, text: field.text.clone() };
        match self.core.execute(command) {
            Ok(_) => self.cancel_edit(),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    /// The field's own keys: Escape lets go of the change.
    pub fn edit_key(&mut self, key: &KeyEvent) -> bool {
        if key.key == Key::Escape {
            self.cancel_edit();
            return true;
        }
        false
    }

    pub fn open_menu(&mut self, said: Said, at: PointerPress) {
        self.open_context(MenuTarget::Message(said), at);
    }

    /// A right-click's menu on anything that has one.
    pub fn open_context(&mut self, target: MenuTarget, at: PointerPress) {
        self.create_menu = false;
        self.workspace_menu = false;
        self.details_menu = false;
        self.help_menu = false;
        self.menu = Some(ContextMenu { target, at });
    }

    /// Open a chat, then do something there: edit it, export it.
    pub fn in_chat(&mut self, channel: ChannelId, then: impl FnOnce(&mut App)) {
        self.menu = None;
        self.open_channel(channel);
        if self.selected == Some(channel) {
            then(self);
        }
    }

    /// Start a workflow from its menu in the list, and show its channel.
    pub fn run_workflow_now(&mut self, workflow: WorkflowId) {
        self.menu = None;
        match self.core.execute(Command::RunWorkflow { workflow, from_step: None }) {
            Ok(_) => {
                if let Some(channel) = self.core.workflow(workflow).map(|w| w.spec.channel) {
                    self.open_channel(channel);
                }
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub fn close_menu(&mut self) {
        self.menu = None;
    }

    /// A link in a message: an agent's chat, or a web page, in the browser panel where it can
    /// show pages (else in the person's own browser).
    pub fn open_link(&mut self, url: &str, tx: &mut Tx) {
        if let Some(id) = url.strip_prefix(AGENT_LINK).and_then(|id| id.parse().ok()) {
            self.open_agent(AgentId(id));
        } else if self.browser.available && (url.starts_with("http://") || url.starts_with("https://")) {
            self.open_in_panel(url);
        } else if (url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:"))
            && let Err(e) = tx.open_url(url)
        {
            self.error = Some(trf("Could not open {name}: {error}", &[("name", url), ("error", &e.to_string())]));
        }
    }

    /// An attached file, opened in its app here: from a server, it comes here first.
    pub fn open_attachment(&mut self, attachment: &Attachment) {
        match self.core.attachment_file(attachment) {
            Ok(path) => {
                if let Err(e) = self.opener.open(&path) {
                    self.error = Some(e);
                }
            }
            Err(e) => {
                self.error = Some(trf(
                    "Could not open {name}: {error}",
                    &[("name", &attachment.name), ("error", &e.to_string())],
                ))
            }
        }
    }

    /// A picture attachment to show, once it's here and decoding: from a server it's fetched in
    /// the background first, and the window wakes when it arrives.
    pub fn thumbnail(&self, attachment: &Attachment) -> Option<rune::Pixels> {
        if !attachment.is_image() {
            return None;
        }
        if let Some(image) = self.thumbnails.borrow().get(&attachment.id) {
            return image.error().is_none().then(|| image.pixels().clone());
        }
        let Some(path) = self.core.attachment_local(attachment) else {
            self.core.fetch_attachment(attachment);
            return None;
        };
        let mut images = self.images.borrow_mut();
        let cache = images.get_or_insert_with(|| rune::ImageCache::new(self.wake.clone()));
        let image = cache.file(path, THUMBNAIL_WIDTH, 2.0);
        let pixels = image.pixels().clone();
        self.thumbnails.borrow_mut().insert(attachment.id, image);
        Some(pixels)
    }

    /// A file an agent changed: opened on this computer; on a server, its path is copied.
    pub fn open_path(&mut self, path: &Path, tx: &mut Tx) {
        if matches!(self.core.place(), Place::Here) {
            if let Err(e) = self.opener.open(path) {
                self.error = Some(e);
            }
        } else {
            tx.copy(path.display().to_string());
            self.hint = Some(trf("Copied {path}: it's on the server.", &[("path", &path.display().to_string())]));
        }
    }

    /// Open or close one step's input and output.
    pub fn toggle_step(&mut self, id: MessageId) {
        if !self.steps_toggled.remove(&id) {
            self.steps_toggled.insert(id);
        }
    }

    pub fn toggle_thought(&mut self, id: MessageId) {
        if !self.thoughts_toggled.remove(&id) {
            self.thoughts_toggled.insert(id);
        }
    }

    /// Show all of a long diff, or its first lines again.
    pub fn toggle_full_diff(&mut self, message: MessageId, edit: usize) {
        if !self.full_diffs.remove(&(message, edit)) {
            self.full_diffs.insert((message, edit));
        }
    }

    /// Fold a diff to its header, or open it again.
    pub fn toggle_diff(&mut self, message: MessageId, edit: usize) {
        if !self.folded_diffs.remove(&(message, edit)) {
            self.folded_diffs.insert((message, edit));
        }
    }

    /// The conversation shows its end, or doesn't: from there, newer messages are counted.
    pub fn scrolled(&mut self, at_bottom: bool) {
        self.at_bottom = at_bottom;
        if at_bottom {
            self.seen = self.message_count();
        }
    }

    /// Messages that came since the conversation last showed its end.
    pub fn unseen(&self) -> usize {
        if self.at_bottom { 0 } else { self.message_count().saturating_sub(self.seen) }
    }

    fn message_count(&self) -> usize {
        self.selected.map_or(0, |c| self.core.messages(c).len())
    }

    /// Bring the open chat's older messages in front, keeping what you were reading where it is.
    pub fn load_earlier(&mut self, tx: &mut Tx) {
        let Some(channel) = self.selected else { return };
        if !self.core.has_earlier(channel) {
            return;
        }
        let me = self.core.place().me().map(|p| p.id);
        let blocks = crate::ui::message::blocks(self.core.messages(channel), me, rtveli_core::model::Timestamp::now());
        let anchor = crate::ui::message::anchor_key(&blocks);
        match self.core.load_earlier(channel) {
            Ok(_) => {
                if let Some(anchor) = anchor {
                    tx.keep_on_screen(anchor);
                }
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub fn jump_to_latest(&mut self, tx: &mut Tx) {
        tx.scroll_to_bottom("messages");
    }

    /// The composer's own keys: ⌘Return steers and ⌥Return asks on the side, ahead of the `@`
    /// list, which takes Return whatever is held; then the list's; then Escape stops the agents
    /// when there's nothing written, and Up brings back your last message.
    pub fn composer_key(&mut self, key: &KeyEvent) -> bool {
        // ⇧⌘Return: the message starts a thread of its own.
        if key.key == Key::Enter && key.mods.shift && key.mods.cmd && !key.mods.alt {
            self.send_in_thread();
            return true;
        }
        if key.key == Key::Enter && !key.mods.shift {
            if key.mods.cmd && !key.mods.alt {
                self.steer();
                return true;
            }
            // Always taken: falling through, Return would post the private question to the chat.
            if key.mods.alt && !key.mods.cmd {
                if self.chip_agent().is_some() {
                    self.aside_from_composer();
                } else {
                    self.hint = Some(tr("Ask on the side needs one agent: type @ and a name."));
                }
                return true;
            }
        }
        if self.suggest_key(key) {
            return true;
        }
        let empty = self.composer.text.trim().is_empty() && self.attaching.is_empty();
        let Some(channel) = self.selected else { return false };
        // Escape leaves a reply before it stops anything.
        if key.key == Key::Escape && self.replying.is_some() {
            self.replying = None;
            return true;
        }
        // Then closes a side card: while one is open, Escape stops nothing.
        if key.key == Key::Escape && self.close_shown_aside() {
            return true;
        }
        // And puts away details lying over the chat before it stops the agents under them.
        if key.key == Key::Escape && self.close_floating_details() {
            return true;
        }
        match key.key {
            Key::Escape if empty && !self.core.busy(channel).is_empty() => {
                self.stop();
                true
            }
            Key::Up if empty => match self.last_said(channel) {
                Some(text) => {
                    self.composer = focused(&text);
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    /// Your latest message's words in `channel`.
    pub fn last_said(&self, channel: ChannelId) -> Option<String> {
        let me = self.core.place().me().map(|p| p.id);
        self.core
            .messages(channel)
            .iter()
            .rev()
            .find(|m| crate::ui::message::is_mine(m, me) && matches!(m.body, MessageBody::User { .. }))
            .and_then(|m| m.body.text())
            .filter(|t| !t.trim().is_empty())
            .map(str::to_string)
    }

    /// A paste into the composer: an image or files are attached; text types as usual.
    pub fn paste(&mut self, content: &ClipboardContent) -> bool {
        if !content.files().is_empty() {
            let files = content.files().to_vec();
            self.attach_files(&files);
            return true;
        }
        let Some(image) = content.image() else { return false };
        let name = format!("pasted-{}.png", rtveli_core::model::Timestamp::now().0);
        let path = std::env::temp_dir().join(name);
        match std::fs::write(&path, image.png()) {
            Ok(()) => self.attach_files(&[path]),
            Err(e) => self.error = Some(trf("Could not keep the pasted image: {error}", &[("error", &e.to_string())])),
        }
        true
    }
}
