//! The window's state and the actions its controls trigger. Everything that changes agents,
//! channels or history goes through [`Workspace::execute`], on this computer's core or a
//! server's; this module only holds what the window itself needs (selection, form fields, the
//! composer, a message to show).

use rtveli_i18n::{mark, tr, trf};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use rtveli_core::model::{
    AgentId, Channel, ChannelId, ChannelKind, ChannelSpec, MessageId, RunId, StepId, ThreadStatus,
};
use rtveli_core::{Command, Outcome, Place, Posted, Ticket, Wake, Workspace};
use rune::TextEdit;
use rune_kit::shell::PaneState;

use crate::ui::diff::DiffLines;

mod accounts;
mod activity;
mod agent;
mod agent_pages;
mod aside;
mod attention;
mod backup;
pub mod browser;
mod changes;
mod chat;
mod compaction;
mod drafts;
mod files;
mod first_run;
pub mod help;
mod keys;
mod market;
mod memory;
mod needs;
mod palette;
mod people;
mod phones;
mod places;
mod prefs;
mod queue;
mod rules;
mod secrets;
mod skills;
mod spend;
mod steer;
mod suggest;
mod tasks;
mod templates;
mod threads;
pub mod update;
mod workflow;
pub mod workflow_canvas;
mod workflow_tools;

pub use accounts::{ACCOUNT_COPIED, AccountForm, AccountsView};
pub use activity::ActivityView;
pub use agent::{AgentEditor, KeySource, Picker, ProviderFields, Which, clamp_compact_at, hint, short_label};
pub use aside::Asides;
pub use attention::Notifier;
use attention::Watch;
pub use backup::BackupView;
pub use browser::{Browser, PageEvent, Pages};
pub use changes::{BranchAction, ChangesView};
pub use chat::{AGENT_LINK, ContextMenu, MenuTarget, Opener, Said, THUMBNAIL_WIDTH};
pub use drafts::Draft;
pub use keys::{ChatRef, DICTATION, SHORTCUTS};
pub use market::{MarketTab, MarketView};
pub use memory::MemoryForm;
pub use palette::{Item, Palette, Target};
pub use people::{HOOK_COPIED, Hooks, INVITE_COPIED, People};
pub use phones::{PHONE_COPIED, Paired, Phones};
pub use places::{MCP_FLAG, Places};
pub use prefs::{Accent, Prefs, TextSize, Theme};
pub use rules::RuleForm;
pub use secrets::{SecretAsks, SecretForm, Secrets, name_problem, scope_with, value_field};
pub use skills::SkillForm;
pub use spend::{Measure, UsageForm, UsageView};
pub use steer::Steering;
use suggest::Suggest;
pub use suggest::Suggestion;
pub use tasks::{Import, TaskForm};
pub use templates::templates as offered_templates;
pub use threads::{Opened, ThreadItem, ThreadPane};
pub use update::{UpdateState, Updates};
pub use workflow::{StepFields, StepType, WORKFLOW_HOOK_COPIED, When, WorkflowEditor};
pub use workflow_canvas::{CanvasDrag, Node, Selected};

/// What the main pane shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Chat,
    AgentEditor,
    ChannelEditor,
    WorkflowEditor,
    /// Connecting to a server.
    Connect,
    /// The workspace, its providers, and Rtveli itself.
    Settings,
    /// What an isolated agent's branch changed: review, merge, discard, open a PR.
    Changes,
    /// The task board.
    Board,
    /// What waits for you, from every chat.
    Needs,
    /// Apps, agents and skills to add.
    Market,
    /// What agents spent, the budgets that cap it, and models' prices.
    Usage,
}

/// The part of Settings shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    /// Appearance and notifications.
    #[default]
    General,
    /// This computer or a server: connect and disconnect.
    Workspace,
    Providers,
    /// The vault's API keys and tokens, for those who manage the workspace.
    Secrets,
    Skills,
    Memory,
    Permissions,
    /// A server's webhooks, for those who manage it.
    Webhooks,
    /// Who decided what, for those who manage the workspace.
    Activity,
    About,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 10] = [
        SettingsTab::General,
        SettingsTab::Workspace,
        SettingsTab::Providers,
        SettingsTab::Secrets,
        SettingsTab::Skills,
        SettingsTab::Memory,
        SettingsTab::Permissions,
        SettingsTab::Webhooks,
        SettingsTab::Activity,
        SettingsTab::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::General => mark("General"),
            SettingsTab::Workspace => mark("Workspace"),
            SettingsTab::Providers => mark("Providers"),
            SettingsTab::Secrets => mark("Secrets"),
            SettingsTab::Skills => mark("Skills"),
            SettingsTab::Memory => mark("Team memory"),
            SettingsTab::Permissions => mark("Permissions"),
            SettingsTab::Webhooks => mark("Webhooks"),
            SettingsTab::Activity => mark("Activity"),
            SettingsTab::About => mark("About"),
        }
    }

    /// For keys: `settings-tab-general`.
    pub fn id(self) -> &'static str {
        match self {
            SettingsTab::General => "general",
            SettingsTab::Workspace => "workspace",
            SettingsTab::Providers => "providers",
            SettingsTab::Secrets => "secrets",
            SettingsTab::Skills => "skills",
            SettingsTab::Memory => "memory",
            SettingsTab::Permissions => "permissions",
            SettingsTab::Webhooks => "webhooks",
            SettingsTab::Activity => "activity",
            SettingsTab::About => "about",
        }
    }
}

/// What the list beside the rail shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    /// Channels and agents' direct messages, most recent first.
    #[default]
    Chats,
    /// Every agent, with what each is doing now.
    Agents,
    Workflows,
    /// The task board.
    Tasks,
}

pub struct App {
    /// The workspace shown: this computer's, or a server's.
    pub core: Box<dyn Workspace>,
    /// Where workspaces come from; `None` in previews and tests that don't connect.
    pub places: Option<Places>,
    /// What wakes the window; workspaces opened later get it too.
    wake: Wake,
    pub connect: ConnectForm,
    /// The open channel (a group channel, or an agent's direct channel).
    pub selected: Option<ChannelId>,
    pub pane: Pane,
    pub section: Section,
    /// The checkpoint whose Restore was pressed once, waiting for the second press.
    pub confirm_restore: Option<MessageId>,
    /// The Changes pane's agent and what it shows, and what a reviewer writes there.
    pub changes: Option<ChangesView>,
    pub review_note: TextEdit,
    pub agent_editor: AgentEditor,
    pub channel_editor: ChannelEditor,
    pub workflow_editor: WorkflowEditor,
    pub rule_form: RuleForm,
    /// A server's invite form, and its webhook form, in Settings.
    pub people: People,
    pub hooks: Hooks,
    /// This computer's workspace, shared with phones: the pairing form, and what serves them.
    pub phones: Phones,
    /// Usage: the report, fetched when it opens, and the price and budget forms.
    pub usage: UsageView,
    pub activity: ActivityView,
    pub backup: BackupView,
    /// Answers being written to agents' questions, by question.
    pub answers: HashMap<MessageId, TextEdit>,
    /// Settings → Secrets: its editor and what it last said.
    pub secrets: Secrets,
    /// Settings → Providers → Accounts: its form, and what its buttons are in the middle of.
    pub accounts: AccountsView,
    /// Values being written for agents' asks for a secret, by ask; never kept anywhere else.
    pub secret_asks: SecretAsks,
    /// The plan whose "what to change" field is open (what's typed is in `answers`).
    pub changing_plan: Option<MessageId>,
    /// The approval being rejected and the note being written for it, shared by its cards in the
    /// chat, in Waiting on you and on the canvas. It goes once its run no longer waits there.
    pub rejecting: Option<(ApprovalAt, TextEdit)>,
    /// Approvals answered and not yet moved on from: their buttons stay off, so a second press
    /// can't send a second answer.
    pub answering: HashSet<ApprovalAt>,
    /// The message being written asks for a plan first.
    pub composer_plan: bool,
    /// The message being written goes to these agents at once, each on its own (Ask several).
    pub asking_several: Option<Vec<AgentId>>,
    /// The message being written starts a thread (In a thread).
    pub composer_thread: bool,
    /// The thread open beside the chat, and what's typed there.
    pub thread: ThreadPane,
    /// Side questions' cards over the chat.
    pub asides: Asides,
    pub memory_form: MemoryForm,
    pub skill_form: SkillForm,
    pub task_form: TaskForm,
    pub import: Import,
    pub composer: TextEdit,
    /// The message the one being written answers.
    pub replying: Option<rtveli_core::model::Reply>,
    /// Your message being changed in place, and its words so far.
    pub editing: Option<(MessageId, TextEdit)>,
    /// The `@` list while writing.
    pub suggest: Suggest,
    /// Files attached to the message being written.
    pub attaching: Vec<rtveli_core::model::Attachment>,
    /// What was being written in the chats that aren't open: switching away loses nothing, and
    /// they're kept in the data folder for the next start.
    pub drafts: HashMap<ChannelId, Draft>,
    /// The open chat's message box as last seen, and when it last changed while not yet kept.
    draft_seen: u64,
    draft_typed: Option<f64>,
    /// The sidebar's search: it lists only what matches.
    pub search: TextEdit,
    /// Step groups (by their first message) the person opened or closed, against the default.
    pub toggled: HashSet<MessageId>,
    /// The last command error, shown until dismissed or replaced.
    pub error: Option<String>,
    /// What a first press asked about removing; pressing again removes it.
    pub confirming: Option<Confirm>,
    /// The open form as it was when it opened, to tell whether leaving it would lose anything.
    form_opened: Option<String>,
    /// The form as it was when leaving it was first tried: trying again discards it.
    leave_asked: Option<String>,
    /// A hint about the last message ("nobody was mentioned"), shown until the next one.
    pub hint: Option<String>,
    /// Diffs are computed once per edit, not every frame.
    pub diffs: RefCell<HashMap<DiffKey, Rc<DiffLines>>>,
    /// Posted commands waiting for their answer, and what to do with it.
    pending: HashMap<Ticket, Followup>,
    /// Whether the window has focus: notifications only come while it hasn't.
    pub focused: bool,
    pub notifier: Notifier,
    watch: Watch,
    /// The palette (Cmd+K), while open.
    pub palette: Option<Palette>,
    /// The shortcut sheet (⌘/) is open.
    pub shortcuts: bool,
    /// The rail's + menu (new channel, agent, workflow, task) is open.
    pub create_menu: bool,
    /// The top bar's workspace menu is open.
    pub workspace_menu: bool,
    /// The details' "more" menu (Export chat…) is open.
    pub details_menu: bool,
    /// The Marketplace as it's being looked at.
    pub market: MarketView,
    /// The rail's help menu is open.
    pub help_menu: bool,
    /// General settings' list of languages is open.
    pub language_menu: bool,
    /// The What's new sheet is open.
    pub whats_new: bool,
    /// A model picked for the message being written, instead of its agent's own.
    pub composer_model: Option<String>,
    /// The message box's model menu is open.
    pub model_menu: bool,
    /// The strip above the composer that shows who's working is folded to its header.
    pub activity_folded: bool,
    /// The menu of a waiting turn in the strip, in a narrow window: (chat, turn).
    pub queue_menu: Option<(ChannelId, rtveli_core::WorkId)>,
    /// The message a search went to, marked until another channel opens.
    pub highlight: Option<MessageId>,
    /// The list beside the rail: its width, and whether it shows.
    pub left: PaneState,
    /// The details beside the chat: its width, and whether it shows where the window is wide
    /// enough for it to sit beside the chat.
    pub right: PaneState,
    /// The window's width, as last laid out: narrow windows float the details over the chat.
    pub width: f32,
    /// The conversation's height, as last laid out: a side card covers at most half of it.
    pub conversation_height: f32,
    /// How wide each agent's words holding a diagram were last laid out, by their code key, so
    /// its diagrams are drawn to fit them rather than cut off at the sides.
    pub diagram_widths: HashMap<String, f32>,
    /// The details floating over the chat in a narrow window.
    pub right_floating: bool,
    /// Web pages beside the chat, in tabs.
    pub browser: Browser,
    /// What puts the panel's pages on screen; `None` where nothing can (headless, Linux).
    pub pages: Option<Box<dyn Pages>>,
    /// The parts of the details folded away, by title.
    pub details_closed: HashSet<&'static str>,
    /// The part of Settings shown.
    pub settings_tab: SettingsTab,
    /// The message (or turn) under the pointer, which shows its actions.
    pub hovered: Option<MessageId>,
    /// A message's menu, while a right-click has it open.
    pub menu: Option<ContextMenu>,
    /// What was copied last, so its button says so.
    pub copied: Option<String>,
    /// This window's part in typesetting maths, which runs off the UI thread: it wakes the window
    /// when an equation is ready, and `poll` then redraws the replies that show it.
    pub math: rune_kit::math::Client,
    /// Steps whose input and output show, against the default (open when failed).
    pub steps_toggled: HashSet<MessageId>,
    /// Thoughts opened or folded, against the default (open while they arrive).
    pub thoughts_toggled: HashSet<MessageId>,
    /// Diffs shown whole, and diffs folded to their header: (message, edit).
    pub full_diffs: HashSet<(MessageId, usize)>,
    pub folded_diffs: HashSet<(MessageId, usize)>,
    /// Whether the conversation shows its end, and how many messages it had when it last did.
    pub at_bottom: bool,
    pub seen: usize,
    /// Where files people open go.
    pub opener: Opener,
    /// Pictures decode here, off the window's thread; attachments' thumbnails, by attachment.
    images: RefCell<Option<rune::ImageCache>>,
    thumbnails: RefCell<HashMap<rtveli_core::model::AttachmentId, rune::Image>>,
    /// Logos drawn in their own colours, by name and size: rasterized once, not every frame.
    logos: RefCell<HashMap<(&'static str, u32), rune::Image>>,
    /// How the window looks and behaves on this computer.
    pub prefs: Prefs,
    /// Rtveli updating itself.
    pub updates: Updates,
}

/// Something removed for good from a list, which takes two presses: the first only asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confirm {
    Task(rtveli_core::model::TaskId),
    /// An agent's budget, or the workspace's.
    Budget(Option<AgentId>),
    /// A model's price.
    Price(String),
    Rule(rtveli_core::model::RuleId),
    Memory(rtveli_core::model::MemoryId),
    Skill(rtveli_core::model::SkillId),
}

/// Below this width the details float over the chat instead of sitting beside it.
pub const NARROW: f32 = 1100.0;

/// What a posted command's answer means for the window.
pub(super) enum Followup {
    /// A message: if it fails, its text and files come back to the composer.
    Send { channel: ChannelId, text: String, attachments: Vec<rtveli_core::model::Attachment> },
    /// Steering: if it fails, its text and files come back to the composer, and it says why.
    Steer { channel: ChannelId, text: String, attachments: Vec<rtveli_core::model::Attachment>, name: String },
    /// A side question: if it's refused, its card says why and the question comes back.
    Aside { agent: AgentId, text: String },
    /// A message in a thread: if it fails, its words come back to the thread's message box.
    Thread { thread: rtveli_core::model::ThreadId, text: String },
    /// Anything else: only a failure shows.
    Chat,
    /// An approval's answer: if it fails, its buttons come back.
    Answer(ApprovalAt),
}

/// An approval a run waits at: the run, and its approval step (0 when it can't be told).
pub type ApprovalAt = (rtveli_core::model::RunId, rtveli_core::model::StepId);

/// One file edit inside one tool call message. The text lengths catch an edit that changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DiffKey {
    pub message: MessageId,
    pub edit: usize,
    /// Every line, not just the first ones.
    pub full: bool,
    pub old_len: usize,
    pub new_len: usize,
}

impl App {
    pub fn new(core: impl Workspace + 'static) -> App {
        App::with(Box::new(core), None)
    }

    pub fn with(core: Box<dyn Workspace>, places: Option<Places>) -> App {
        let mut app = App {
            core,
            places,
            wake: Arc::new(|| {}),
            connect: ConnectForm::default(),
            selected: None,
            pane: Pane::Chat,
            section: Section::default(),
            changes: None,
            review_note: TextEdit::default(),
            confirm_restore: None,
            agent_editor: AgentEditor::default(),
            channel_editor: ChannelEditor::default(),
            workflow_editor: WorkflowEditor::default(),
            rule_form: RuleForm::default(),
            people: People::default(),
            hooks: Hooks::default(),
            phones: Phones::default(),
            usage: UsageView::default(),
            activity: ActivityView::default(),
            backup: BackupView::default(),
            answers: HashMap::new(),
            secrets: Secrets::default(),
            accounts: AccountsView::default(),
            secret_asks: SecretAsks::new(),
            changing_plan: None,
            rejecting: None,
            answering: HashSet::new(),
            composer_plan: false,
            asking_several: None,
            composer_thread: false,
            thread: ThreadPane::default(),
            asides: Asides::default(),
            memory_form: MemoryForm::default(),
            skill_form: SkillForm::default(),
            task_form: TaskForm::default(),
            import: Import::default(),
            composer: focused(""),
            replying: None,
            editing: None,
            attaching: Vec::new(),
            drafts: HashMap::new(),
            draft_seen: 0,
            draft_typed: None,
            suggest: Suggest::default(),
            search: TextEdit::default(),
            toggled: HashSet::new(),
            error: None,
            confirming: None,
            form_opened: None,
            leave_asked: None,
            hint: None,
            diffs: RefCell::default(),
            pending: HashMap::new(),
            focused: true,
            notifier: Notifier::Record(Vec::new()),
            watch: Watch::default(),
            palette: None,
            shortcuts: false,
            create_menu: false,
            workspace_menu: false,
            details_menu: false,
            market: MarketView::default(),
            help_menu: false,
            language_menu: false,
            whats_new: false,
            composer_model: None,
            model_menu: false,
            activity_folded: false,
            queue_menu: None,
            highlight: None,
            left: PaneState::new(272.0).range(220.0, 360.0),
            right: PaneState::new(300.0).range(260.0, 420.0),
            width: 1240.0,
            conversation_height: 560.0,
            diagram_widths: HashMap::new(),
            right_floating: false,
            browser: Browser::default(),
            pages: None,
            details_closed: HashSet::new(),
            settings_tab: SettingsTab::default(),
            prefs: Prefs::default(),
            updates: Updates::default(),
            hovered: None,
            menu: None,
            copied: None,
            math: rune_kit::math::Client::default(),
            steps_toggled: HashSet::new(),
            thoughts_toggled: HashSet::new(),
            full_diffs: HashSet::new(),
            folded_diffs: HashSet::new(),
            at_bottom: true,
            seen: 0,
            opener: Opener::Record(Vec::new()),
            images: RefCell::default(),
            thumbnails: RefCell::default(),
            logos: RefCell::default(),
        };
        if let Some(places) = &app.places {
            app.prefs = places.prefs();
        }
        if let Some(left) = app.prefs.left {
            app.left = left.apply(app.left);
        }
        if let Some(right) = app.prefs.right {
            app.right = right.apply(app.right);
        }
        app.start();
        app
    }

    /// Open the workspace's first channel, or the agent form when it has none.
    fn start(&mut self) {
        self.diffs.borrow_mut().clear();
        self.reset_secrets();
        self.watch = Watch::default();
        self.watch();
        // Another workspace's chats aren't these: its own drafts come back instead, before the
        // first chat opens with its words in the box.
        self.drafts = self.kept_drafts();
        self.selected = None;
        self.select(self.core.channels().first().map(|c| c.id));
        self.pane = Pane::Chat;
        if self.core.agents().is_empty() && self.core.place().can_manage() {
            self.new_agent();
        }
    }

    /// Show `channel`, and tell the workspace (a server's fetches its messages).
    fn select(&mut self, channel: Option<ChannelId>) {
        if self.selected != channel {
            self.highlight = None;
            self.hovered = None;
            self.menu = None;
            self.at_bottom = true;
            self.swap_draft(channel);
            // The widths were the last chat's replies'; the new chat's are measured as they show.
            self.diagram_widths.clear();
        }
        let switched = self.selected != channel;
        self.selected = channel;
        // Once `selected` is the new chat, so the box's words count as its own.
        if switched {
            self.keep_drafts();
        }
        self.core.show(channel);
        self.mark_read();
    }

    pub fn set_wake(&mut self, wake: Wake) {
        self.core.set_wake(wake.clone());
        self.wake = wake;
        self.set_phones_wake();
    }

    /// Take in the workspace's news and posted commands' answers, running first what phones
    /// asked for and telling them afterwards what changed. A channel someone else deleted closes.
    pub fn poll(&mut self) -> bool {
        // A card drag's release and the press it answers come in the same frame. Past it, no
        // press followed (the card was let go over a part of it clipped away), and the next
        // press, Return on the card, is its own.
        self.workflow_editor.pressed = None;
        // What phones show too: what one of them changed, and the workspace's news.
        let mut news = self.serve_phones();
        news |= self.core.poll();
        // The rest is this window's alone. Maths above all: rune-kit says it changed whenever any
        // window's is typeset, and a phone typesets its own.
        let mut changed = news;
        changed |= self.math.changed();
        // Agents' page tools wait for the browser panel, which is this window's.
        changed |= self.take_page_calls();
        changed |= self.expire_page_calls();
        changed |= self.take_update_news();
        for (ticket, answer) in self.core.answers() {
            if let Some(followup) = self.pending.remove(&ticket) {
                self.answered(followup, answer);
                changed = true;
            }
        }
        if changed && self.selected.is_some() && self.selected_channel().is_none() {
            self.select(self.core.channels().first().map(|c| c.id));
        }
        // A thread deleted elsewhere (on a server, by someone else) closes its pane here.
        // One lookup, so it runs on every poll: a change applied without news counts too.
        if self.open_thread().is_some_and(|id| self.core.thread(id).is_none()) {
            self.close_thread();
            changed = true;
        }
        if changed {
            // A deleted chat takes its draft with it.
            let drafts = self.drafts.len();
            self.drafts.retain(|channel, _| self.core.channel(*channel).is_some());
            if self.drafts.len() != drafts {
                self.keep_drafts();
            }
            self.watch();
            self.mark_read();
        }
        // Cheap when nothing moved: it compares the latest run with the list's first.
        changed |= self.follow_workflow_runs();
        changed |= self.forget_answered_approvals();
        changed |= self.sync_pages();
        // Last, so what the window itself just did (marking a chat read) is told too.
        self.tell_phones(news);
        // Once a frame, so every change to the workflow being edited is caught in one place.
        if self.pane == Pane::WorkflowEditor {
            changed |= self.workflow_editor.record();
        }
        changed
    }

    /// Keep what's being written in the open chat for when it opens again, and bring back what
    /// was being written in `next`. A chat that's gone keeps nothing.
    fn swap_draft(&mut self, next: Option<ChannelId>) {
        let leaving = Draft {
            text: std::mem::take(&mut self.composer.text),
            attaching: std::mem::take(&mut self.attaching),
            replying: self.replying.take(),
        };
        if let Some(open) = self.selected.filter(|&c| self.core.channel(c).is_some()) {
            if leaving.is_empty() {
                self.drafts.remove(&open);
            } else {
                self.drafts.insert(open, leaving);
            }
        }
        let draft = next.and_then(|c| self.drafts.remove(&c)).unwrap_or_default();
        self.composer = focused(&draft.text);
        self.attaching = draft.attaching;
        self.replying = draft.replying;
    }

    /// Send a chat command without waiting for it (on a server, it takes a moment).
    pub(super) fn post(&mut self, command: Command, followup: Followup) {
        match self.core.post(command) {
            Posted::Answered(answer) => self.answered(followup, answer),
            Posted::Pending(ticket) => {
                self.pending.insert(ticket, followup);
            }
        }
    }

    /// Whether `e` is the refusal of a member asking an agent only owners may ask: typed from this
    /// computer's core, in the core's own words from a server's.
    fn owners_only(&self, e: &rtveli_core::CoreError) -> bool {
        use rtveli_core::CoreError;
        match e {
            CoreError::OwnersOnly { .. } => true,
            CoreError::Remote(said) => self
                .core
                .agents()
                .iter()
                .any(|a| CoreError::OwnersOnly { name: a.name().to_string() }.to_string() == *said),
            _ => false,
        }
    }

    fn answered(&mut self, followup: Followup, answer: Result<Outcome, rtveli_core::CoreError>) {
        match (followup, answer) {
            // Refused because only owners may ask the agent, it says so over the box it was sent
            // from (as Steer's refusals do), with the message back in it. Anything else (the
            // server gone, an attachment too big) shows over the chat.
            (Followup::Send { channel, text, attachments }, Err(e)) => {
                self.give_back(channel, text, attachments);
                if self.selected == Some(channel) && self.owners_only(&e) {
                    self.hint = Some(e.to_string());
                } else {
                    self.error = Some(e.to_string());
                }
            }
            (Followup::Steer { channel, text, attachments, name }, Err(e)) => {
                self.give_back(channel, text, attachments);
                let why = trf("Couldn't steer {name}: {reason}", &[("name", &name), ("reason", &e.to_string())]);
                if self.selected == Some(channel) {
                    self.hint = Some(why);
                } else {
                    self.error = Some(why);
                }
            }
            (Followup::Aside { agent, text }, Err(e)) => self.aside_refused(agent, text, e.to_string()),
            (Followup::Thread { thread, text }, Err(e)) => {
                if self.open_thread() == Some(thread) && self.thread.composer.text.trim().is_empty() {
                    self.thread.composer = focused(&text);
                }
                self.error = Some(e.to_string());
            }
            (Followup::Chat, Err(e)) => self.error = Some(e.to_string()),
            (Followup::Answer(at), Err(e)) => {
                self.answering.remove(&at);
                self.error = Some(e.to_string());
            }
            (Followup::Send { channel, .. }, Ok(Outcome::Sent { to })) => {
                let group = self.core.channel(channel).is_some_and(|c| c.kind == ChannelKind::Group);
                if to.is_empty() && group && self.selected == Some(channel) {
                    self.hint = Some(tr("No agent was mentioned, so nobody will answer. Type @ and a name, or @all."));
                }
            }
            (_, Ok(_)) => {}
        }
    }

    /// A message that didn't go: its words and files come back to the composer, or wait in its
    /// chat's draft when that isn't the open one any more, unless something newer does.
    fn give_back(&mut self, channel: ChannelId, text: String, attachments: Vec<rtveli_core::model::Attachment>) {
        if self.selected == Some(channel) {
            if self.composer.text.trim().is_empty() {
                self.composer = focused(&text);
            }
            if self.attaching.is_empty() {
                self.attaching = attachments;
            }
        } else if self.core.channel(channel).is_some() {
            self.drafts.entry(channel).or_insert(Draft { text, attaching: attachments, replying: None });
        }
        self.keep_drafts();
    }

    pub fn selected_channel(&self) -> Option<&Channel> {
        self.selected.and_then(|id| self.core.channel(id))
    }

    pub fn open_channel(&mut self, id: ChannelId) {
        if !self.may_leave() {
            return;
        }
        if self.selected != Some(id) {
            self.editing = None;
            self.hint = None;
            self.composer_model = None;
            self.model_menu = false;
            self.composer_plan = false;
            self.changing_plan = None;
            self.asking_several = None;
            self.composer_thread = false;
            self.asides.field = TextEdit::default();
            self.close_thread();
        }
        self.select(Some(id));
        self.pane = Pane::Chat;
        self.error = None;
        self.confirming = None;
    }

    /// Open the agent's direct channel.
    pub fn open_agent(&mut self, agent: AgentId) {
        if let Some(channel) = self.core.direct_channel(agent) {
            self.open_channel(channel);
        }
    }

    /// Open or close a group of an agent's steps.
    pub fn toggle_steps(&mut self, first: MessageId) {
        if !self.toggled.remove(&first) {
            self.toggled.insert(first);
        }
    }

    /// Start a message to an agent: `@Name ` in the composer.
    pub fn mention(&mut self, agent: AgentId) {
        let Some(name) = self.core.agent(agent).map(|a| a.name().to_string()) else { return };
        let text = self.composer.text.trim_end();
        let text = if text.is_empty() { format!("@{name} ") } else { format!("{text} @{name} ") };
        self.composer = focused(&text);
    }

    pub fn show_section(&mut self, section: Section) {
        if section == Section::Tasks && !self.may_leave() {
            return;
        }
        self.section = section;
        if section == Section::Tasks {
            self.pane = Pane::Board;
        } else if matches!(self.pane, Pane::Board | Pane::Needs | Pane::Market | Pane::Usage) {
            self.close_editor();
        }
    }

    /// Show or hide the list beside the rail.
    pub fn toggle_left(&mut self) {
        self.left.toggle();
        self.keep_panes();
    }

    /// Show or hide the details beside the chat; in a narrow window they float over it.
    pub fn toggle_right(&mut self) {
        // The thread has the details' place: asking for them closes it.
        if self.thread_shown() {
            self.close_thread();
            if self.is_narrow() {
                self.right_floating = true;
            } else if !self.right.is_open() {
                self.right.toggle();
                self.keep_panes();
            }
            return;
        }
        // The browser has the details' place: asking for them puts them back.
        if self.browser_fits() {
            self.browser.open = false;
            if self.right_shown() {
                return;
            }
        }
        if self.is_narrow() {
            self.right_floating = !self.right_floating;
        } else {
            self.right.toggle();
            self.keep_panes();
        }
    }

    /// Remember how the side panes are laid out, for the next start.
    pub fn keep_panes(&mut self) {
        self.prefs.keep_panes(&self.left, &self.right);
        self.save_prefs();
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.prefs.theme = theme;
        self.save_prefs();
    }

    pub fn set_accent(&mut self, accent: Accent) {
        self.prefs.accent = accent;
        self.save_prefs();
    }

    pub fn set_transparent(&mut self, on: bool) {
        self.prefs.transparent = on;
        self.save_prefs();
    }

    pub fn set_text_size(&mut self, size: TextSize) {
        self.prefs.text_size = size;
        self.save_prefs();
    }

    /// Speak this language (`None`: the system's) from now on.
    pub fn set_language(&mut self, language: Option<String>) {
        self.prefs.language = language;
        self.save_prefs();
        self.apply_language();
    }

    pub fn toggle_language_menu(&mut self) {
        self.language_menu = !self.language_menu;
    }

    pub fn close_language_menu(&mut self) {
        self.language_menu = false;
    }

    /// The language list shows only on Settings' General part. A shortcut can leave the page with
    /// it open (keys reach the window under a list), so leaving takes it away with the page.
    pub fn language_list_open(&self) -> bool {
        self.language_menu && self.pane == Pane::Settings
    }

    /// A language picked from the list in Settings, which closes.
    pub fn choose_language(&mut self, language: Option<String>) {
        self.language_menu = false;
        self.set_language(language);
    }

    /// Use the chosen language's words, or the system's.
    pub fn apply_language(&self) {
        let system = rtveli_i18n::system_languages();
        rtveli_i18n::use_language(rtveli_i18n::pick(self.prefs.language.as_deref(), &system));
    }

    pub(super) fn save_prefs(&self) {
        if let Some(places) = &self.places {
            places.save_prefs(&self.prefs);
        }
    }

    /// Whether the details show now.
    pub fn right_shown(&self) -> bool {
        if self.is_narrow() { self.right_floating } else { self.right.is_open() }
    }

    pub fn is_narrow(&self) -> bool {
        self.width < NARROW
    }

    /// The window was laid out at `width` points.
    pub fn window_resized(&mut self, width: f32) {
        if (width - self.width).abs() >= 0.5 {
            self.width = width;
            if !self.is_narrow() {
                self.right_floating = false;
            }
        }
    }

    /// The conversation was laid out `height` points high.
    pub fn conversation_resized(&mut self, height: f32) {
        if (height - self.conversation_height).abs() >= 0.5 {
            self.conversation_height = height;
        }
    }

    /// Agent's words holding a diagram, under `key`, were laid out `width` points wide: whether
    /// that's new. Layout says so on every move too (each frame of a scroll), and only a new width
    /// should redraw the view.
    pub fn diagram_resized(&mut self, key: &str, width: f32) -> bool {
        let new = self.diagram_widths.get(key).is_none_or(|w| (w - width).abs() >= 0.5);
        if new {
            self.diagram_widths.insert(key.to_string(), width);
        }
        new
    }

    /// Settings' parts take the list's place, so the list shows.
    pub fn open_settings(&mut self) {
        if !self.may_leave() {
            return;
        }
        self.pane = Pane::Settings;
        self.error = None;
        self.choose_settings_tab(self.settings_tab);
        if !self.left.is_open() {
            self.left.set_open(true);
            self.keep_panes();
        }
    }

    pub fn open_settings_tab(&mut self, tab: SettingsTab) {
        self.settings_tab = tab;
        self.open_settings();
        self.look_at_browse(tab);
    }

    /// Providers shows where Browse stands: the first time it opens, Rtveli looks.
    fn look_at_browse(&mut self, tab: SettingsTab) {
        if tab == SettingsTab::Providers && self.core.browse_state().is_none() {
            self.check_browser();
        }
    }

    /// Show a part of Settings. Addresses shown once go with the part they were made in.
    pub fn choose_settings_tab(&mut self, tab: SettingsTab) {
        self.settings_tab = tab;
        self.language_menu = false;
        self.look_at_browse(tab);
        if tab == SettingsTab::About {
            self.see_update();
        }
        self.confirming = None;
        self.reset_secrets();
        if tab == SettingsTab::Workspace {
            self.find_phone_address();
        }
        if tab == SettingsTab::Activity && self.core.place().can_manage() {
            self.load_activity();
        }
    }

    pub fn dismiss_error(&mut self) {
        self.error = None;
    }

    // Chat

    pub fn submit(&mut self) {
        if self.composer_thread {
            return self.send_in_thread();
        }
        let Some(channel) = self.selected else { return };
        let text = self.composer.text.trim().to_string();
        if text.is_empty() && self.attaching.is_empty() {
            return;
        }
        self.composer = focused("");
        self.hint = None;
        self.error = None;
        let attachments = std::mem::take(&mut self.attaching);
        let ids = attachments.iter().map(|a| a.id).collect();
        let reply_to = self.replying.take().map(|r| r.message);
        // Sent, it's no draft any more, in the file too; a refused send gives it back.
        self.keep_drafts();
        // Asked of several at once: each on its own, compared on a card.
        if let Some(agents) = self.asking_several.take().filter(|a| a.len() >= 2) {
            self.composer_model = None;
            self.composer_plan = false;
            let command = Command::SendAttempts { channel, text: text.clone(), attachments: ids, agents };
            return self.post(command, Followup::Send { channel, text, attachments });
        }
        // A model picked for this message, while it goes to one agent.
        let model = self.composer_model.take().filter(|_| self.chip_agent().is_some());
        let plan = std::mem::take(&mut self.composer_plan);
        let command =
            Command::Send { channel, text: text.clone(), attachments: ids, reply_to, model, plan, thread: None };
        self.post(command, Followup::Send { channel, text, attachments });
    }

    pub fn answer(&mut self, agent: AgentId, option_id: Option<String>) {
        if let Some(channel) = self.selected {
            self.answer_in(channel, agent, option_id);
        }
    }

    pub fn stop(&mut self) {
        if let Some(channel) = self.selected {
            self.post(Command::Cancel { channel }, Followup::Chat);
        }
    }

    pub fn stop_all(&mut self) {
        self.post(Command::StopAll, Followup::Chat);
    }

    pub fn toggle_create_menu(&mut self) {
        self.create_menu = !self.create_menu;
        self.workspace_menu = false;
    }

    pub fn close_create_menu(&mut self) {
        self.create_menu = false;
    }

    pub fn toggle_workspace_menu(&mut self) {
        self.workspace_menu = !self.workspace_menu;
        self.create_menu = false;
    }

    pub fn close_workspace_menu(&mut self) {
        self.workspace_menu = false;
    }

    pub fn toggle_details_menu(&mut self) {
        self.details_menu = !self.details_menu;
        self.create_menu = false;
        self.workspace_menu = false;
    }

    pub fn close_details_menu(&mut self) {
        self.details_menu = false;
    }

    /// Fold the strip above the composer to its header, or open it again.
    pub fn toggle_activity(&mut self) {
        self.activity_folded = !self.activity_folded;
    }

    /// The approval steps `run` waits at, as the core tells it, one per line waiting: each
    /// thread's step id, or for a run saved before steps had ids, the id of the saved workflow's
    /// step at its place. Empty when it waits for no approval.
    pub fn waiting_steps(&self, run: RunId) -> Vec<StepId> {
        let found = self.core.workflows().iter().filter_map(|w| self.core.active_run(w.id)).find(|r| r.id == run);
        let Some(run) = found else { return Vec::new() };
        let spec = self.core.workflow(run.workflow).map(|w| &w.spec);
        run.live_threads()
            .iter()
            .filter(|t| t.status == ThreadStatus::AwaitingApproval)
            .filter_map(|t| match t.step_id {
                StepId(0) => spec.and_then(|spec| spec.thread_step(t).and_then(|i| spec.steps.get(i))).map(|s| s.id),
                id => Some(id),
            })
            .collect()
    }

    /// The approval step `run` waits at when only one line waits; `None` when it waits for no
    /// approval, or for more than one.
    pub fn waiting_step(&self, run: RunId) -> Option<StepId> {
        match self.waiting_steps(run)[..] {
            [one] => Some(one),
            _ => None,
        }
    }

    /// Whether `run` waits for an answer to its approval `step`.
    pub fn waits_at(&self, run: RunId, step: StepId) -> bool {
        self.waiting_steps(run).contains(&step)
    }

    /// The approval a card answers: its run and `step`, or the step the run waits at when the
    /// card doesn't name one (approvals posted before steps had ids).
    pub fn approval_at(&self, run: RunId, step: Option<StepId>) -> ApprovalAt {
        let step = step.filter(|s| *s != StepId::default()).or_else(|| self.waiting_step(run));
        (run, step.unwrap_or_default())
    }

    /// Whether a rejection is being written for `at`.
    pub fn is_rejecting(&self, at: ApprovalAt) -> bool {
        self.rejecting.as_ref().is_some_and(|(open, _)| *open == at)
    }

    /// Notes and answers for approvals their runs have moved on from go, so neither reaches an
    /// approval that comes later.
    /// True when one went.
    fn forget_answered_approvals(&mut self) -> bool {
        let mut forgot = false;
        if let Some(((run, step), _)) = &self.rejecting
            && !self.waits_at(*run, *step)
        {
            self.rejecting = None;
            forgot = true;
        }
        if !self.answering.is_empty() {
            let before = self.answering.len();
            let answering = std::mem::take(&mut self.answering);
            self.answering = answering.into_iter().filter(|(run, step)| self.waits_at(*run, *step)).collect();
            forgot |= self.answering.len() != before;
        }
        forgot
    }

    /// Approve or reject a workflow's step; a rejection may say what should change, which goes
    /// to the step that runs next. Once per approval: a second press while the first is on its
    /// way sends nothing.
    pub fn answer_approval(&mut self, at: ApprovalAt, approve: bool, note: Option<String>) {
        if self.is_rejecting(at) {
            self.rejecting = None;
        }
        if !self.answering.insert(at) {
            return;
        }
        let (run, step) = at;
        let step = (step != StepId::default()).then_some(step);
        let note = note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        self.post(Command::AnswerApproval { run, step, approve, note }, Followup::Answer(at));
    }

    /// Reject pressed: the field for what should change opens in place of the buttons.
    pub fn start_rejecting(&mut self, at: ApprovalAt) {
        self.rejecting = Some((at, focused("")));
    }

    /// Cancel or Escape: back to Approve and Reject.
    pub fn cancel_rejecting(&mut self) {
        self.rejecting = None;
    }

    /// Reject, with what's written, if anything.
    pub fn send_rejection(&mut self, at: ApprovalAt) {
        let note = self.rejecting.as_ref().filter(|(open, _)| *open == at).map(|(_, note)| note.text.clone());
        self.answer_approval(at, false, note);
    }

    /// The note being written for the approval `at`; a field drawn for it opens one.
    pub(crate) fn rejecting_note(&mut self, at: ApprovalAt) -> &mut TextEdit {
        if !self.is_rejecting(at) {
            self.rejecting = Some((at, TextEdit::new("")));
        }
        let (_, note) = self.rejecting.get_or_insert_with(|| (at, TextEdit::new("")));
        note
    }

    /// Whether `what` may go: the first press asks, the second (of the same thing) says yes.
    pub(super) fn confirmed(&mut self, what: Confirm) -> bool {
        if self.confirming.as_ref() == Some(&what) {
            self.confirming = None;
            return true;
        }
        self.confirming = Some(what);
        false
    }

    /// The open form's fields in one line, to compare with how it opened; `None` where no form is.
    fn form_print(&self) -> Option<String> {
        match self.pane {
            Pane::AgentEditor => Some(format!("{:?}", self.agent_editor.spec(self.core.place() == Place::Here))),
            Pane::ChannelEditor => Some(format!("{:?}", self.channel_editor.spec())),
            Pane::WorkflowEditor => Some(self.workflow_editor.print()),
            _ => None,
        }
    }

    /// A form just opened, or was just saved: this is what it has to change from to lose anything.
    pub(super) fn form_kept(&mut self) {
        self.form_opened = self.form_print();
        self.leave_asked = None;
    }

    /// The open form is done with (saved, or what it edited is gone): leaving it loses nothing.
    pub(super) fn form_done(&mut self) {
        self.form_opened = None;
        self.leave_asked = None;
    }

    /// Whether the open form may close. It may when nothing in it changed; when something did,
    /// the first try only asks, and trying again with the form as it was then discards it.
    pub(super) fn may_leave(&mut self) -> bool {
        let now = self.form_print();
        let changed = matches!((&now, &self.form_opened), (Some(now), Some(opened)) if now != opened);
        if !changed {
            self.leave_asked = None;
            return true;
        }
        if self.leave_asked == now {
            self.form_done();
            return true;
        }
        self.leave_asked = now;
        false
    }

    /// Leaving the open form was tried and would lose what changed in it: the window says so.
    pub fn leave_pending(&self) -> bool {
        self.leave_asked.is_some() && self.leave_asked == self.form_print()
    }

    pub fn keep_editing(&mut self) {
        self.leave_asked = None;
    }

    /// Drop what changed in the open form and go back to the chat.
    pub fn discard_form(&mut self) {
        self.form_done();
        self.close_editor();
    }

    /// Back to the open channel, or the first there is.
    pub fn close_editor(&mut self) {
        if !self.may_leave() {
            return;
        }
        if self.selected_channel().is_none() {
            self.select(self.core.channels().first().map(|c| c.id));
        }
        if self.selected.is_some() {
            self.pane = Pane::Chat;
        }
        self.agent_editor.error = None;
        self.channel_editor.error = None;
        self.workflow_editor.error = None;
        self.reset_secrets();
    }

    // Channels

    pub fn new_channel(&mut self) {
        if !self.may_leave() {
            return;
        }
        self.channel_editor = ChannelEditor::for_new();
        self.pane = Pane::ChannelEditor;
        self.error = None;
        self.form_kept();
    }

    pub fn edit_channel(&mut self) {
        if !self.may_leave() {
            return;
        }
        if let Some(channel) = self.selected_channel().filter(|c| c.kind == ChannelKind::Group) {
            self.channel_editor = ChannelEditor::for_channel(channel);
            self.pane = Pane::ChannelEditor;
            self.error = None;
            self.form_kept();
        }
    }

    pub fn toggle_member(&mut self, agent: AgentId) {
        let members = &mut self.channel_editor.members;
        match members.iter().position(|&m| m == agent) {
            Some(i) => {
                members.remove(i);
                // Someone who leaves doesn't lead.
                if self.channel_editor.lead == Some(agent) {
                    self.channel_editor.lead = None;
                }
            }
            None => members.push(agent),
        }
    }

    /// Who leads the channel being edited: a member, or nobody.
    pub fn choose_lead(&mut self, lead: Option<AgentId>) {
        self.channel_editor.lead = lead.filter(|l| self.channel_editor.members.contains(l));
    }

    pub fn save_channel(&mut self) {
        let spec = self.channel_editor.spec();
        let command = match self.channel_editor.channel {
            Some(channel) => Command::UpdateChannel { channel, spec },
            None => Command::CreateChannel { spec },
        };
        match self.core.execute(command) {
            Ok(Outcome::ChannelCreated(id)) => {
                self.form_done();
                self.open_channel(id);
            }
            Ok(_) => {
                self.form_done();
                self.close_editor();
            }
            Err(e) => self.channel_editor.error = Some(e.to_string()),
        }
    }

    pub fn delete_channel(&mut self) {
        let Some(channel) = self.channel_editor.channel else { return };
        if !self.channel_editor.confirm_delete {
            self.channel_editor.confirm_delete = true;
            return;
        }
        if let Err(e) = self.core.execute(Command::DeleteChannel { channel }) {
            self.channel_editor.error = Some(e.to_string());
            return;
        }
        self.after_delete();
    }

    pub(super) fn after_delete(&mut self) {
        self.form_done();
        self.select(self.core.channels().first().map(|c| c.id));
        match self.selected {
            Some(id) => self.open_channel(id),
            None => self.new_agent(),
        }
    }
}

/// The form that connects the window to a server.
#[derive(Default)]
pub struct ConnectForm {
    pub link: TextEdit,
    pub error: Option<String>,
}

impl App {
    pub fn open_connect(&mut self) {
        if !self.may_leave() {
            return;
        }
        let saved = self.places.as_ref().and_then(Places::saved_link).map(|l| l.to_string()).unwrap_or_default();
        self.connect = ConnectForm { link: focused(&saved), error: None };
        self.pane = Pane::Connect;
        self.error = None;
    }

    /// Connect to the server in the form's link. This computer's agents stop.
    pub fn connect(&mut self) {
        let Some(places) = self.places.clone() else {
            self.connect.error = Some(tr("Connecting isn't available here."));
            return;
        };
        let link = match rtveli_remote::Link::parse(&self.connect.link.text) {
            Ok(link) => link,
            Err(e) => {
                self.connect.error = Some(e.to_string());
                return;
            }
        };
        match places.open_server(link.clone(), self.wake.clone()) {
            Ok(remote) => {
                if let Err(e) = places.save_link(&link) {
                    tracing::warn!("could not remember the server: {e}");
                }
                // A server's workspace isn't this computer's to share.
                self.stop_phones();
                // What's written here waits for the next time.
                self.keep_drafts();
                self.core = remote;
                self.connect = ConnectForm::default();
                self.error = None;
                self.start();
            }
            Err(e) => self.connect.error = Some(e),
        }
    }

    /// Back to this computer's workspace, and forget the server.
    pub fn disconnect(&mut self) {
        let Some(places) = self.places.clone() else { return };
        places.forget_link();
        match places.open_here(self.wake.clone()) {
            Ok((core, problem)) => {
                self.keep_drafts();
                self.core = Box::new(core);
                self.start();
                self.error = problem;
                self.resume_phones();
            }
            Err(e) => self.error = Some(e),
        }
    }
}

/// The channel form's fields.
#[derive(Default)]
pub struct ChannelEditor {
    /// The channel being edited; `None` for a new one.
    pub channel: Option<ChannelId>,
    pub name: TextEdit,
    pub topic: TextEdit,
    pub members: Vec<AgentId>,
    /// The member a message mentioning nobody goes to.
    pub lead: Option<AgentId>,
    pub confirm_delete: bool,
    pub error: Option<String>,
}

impl ChannelEditor {
    fn for_new() -> ChannelEditor {
        ChannelEditor { name: focused(""), ..ChannelEditor::default() }
    }

    fn for_channel(channel: &Channel) -> ChannelEditor {
        ChannelEditor {
            channel: Some(channel.id),
            name: focused(channel.name()),
            topic: TextEdit::new(&channel.spec.topic),
            members: channel.spec.members.clone(),
            lead: channel.spec.lead,
            ..ChannelEditor::default()
        }
    }

    pub fn spec(&self) -> ChannelSpec {
        ChannelSpec {
            name: self.name.text.clone(),
            topic: self.topic.text.clone(),
            members: self.members.clone(),
            lead: self.lead.filter(|lead| self.members.contains(lead)),
        }
    }
}

fn focused(text: &str) -> TextEdit {
    let mut edit = TextEdit::new(text);
    edit.focused = true;
    edit
}
