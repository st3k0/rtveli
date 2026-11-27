use rtveli_model::{FileEdit, ModelOption, PermissionRequest, RequestId, ToolCall, ToolStatus};

/// Something that happened in an agent session, in the order the agent reported it.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionEvent {
    /// The agent program is starting (the first `npx` run may download the adapter).
    Starting,
    /// The session is open and ready for a prompt: one it picked up again (`resumed`, so it
    /// remembers the conversation) or a new one.
    Ready { session_id: String, resumed: bool },
    /// Part of the agent's visible reply.
    MessageChunk(String),
    /// Part of the agent's reasoning, when the agent shares it.
    ThoughtChunk(String),
    /// The agent started a tool call.
    ToolCall(ToolCall),
    /// A tool call changed.
    ToolCallUpdate(ToolCallUpdate),
    /// The agent's current plan: each step, and how far it got.
    Plan(Vec<rtveli_model::PlanStep>),
    /// The agent asks before doing something; answer with [`SessionCommand::Permission`].
    PermissionRequest(PermissionRequest),
    /// Context window use, in tokens.
    Usage { used: u64, size: u64 },
    /// Tokens the running turn spent since the last report: they add up to the turn's.
    Tokens(rtveli_model::Tokens),
    /// How much of the provider's plan is used, window by window (only those reported now).
    PlanUsage(Vec<rtveli_model::UsageWindow>),
    /// The prompt turn finished (`end_turn`, `cancelled`, `max_tokens`, `refusal`, `error`...).
    TurnEnded { stop_reason: String },
    /// The models this session's provider offers.
    Models(Vec<ModelOption>),
    /// Something the user should know that isn't an error ("Sign in to Gemini in your browser").
    Notice(String),
    /// The provider's plan or key hit a limit; the text is the provider's own message. The turn
    /// ends too.
    LimitReached(String),
    /// Something went wrong; the text is meant for the user.
    Error(String),
    /// The agent program exited.
    Exited(Option<i32>),
    /// The answer to [`SessionCommand::Steer`] `id`: the words went into the turn under way
    /// (`injected`), or they didn't, because the provider can't take input mid-turn or no turn
    /// was running. Every steer gets one answer, unless the program stops first.
    Steered { id: u64, injected: bool },
    /// The agent can shorten its own context: [`SessionCommand::Compact`] runs its compaction
    /// (an ACP agent that lists a `compact` or `compress` command, Codex).
    CanCompact,
    /// The agent started shortening its context, asked to or by itself.
    Compacting,
    /// It shortened its context, from `before` to `after` tokens where it says.
    Compacted { before: Option<u64>, after: Option<u64> },
    /// It couldn't shorten its context; the text says why. Its context is as it was.
    CompactFailed(String),
    /// There's nothing to shorten yet: too little has been said. Not a failure.
    NothingToCompact,
}

/// The fields of a tool call that an update may change. `None` and empty mean unchanged.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolCallUpdate {
    pub call_id: String,
    pub title: Option<String>,
    pub status: Option<ToolStatus>,
    pub edits: Vec<FileEdit>,
    pub input: Option<String>,
    pub output: Option<String>,
}

impl ToolCallUpdate {
    /// Apply this update to the call it names.
    pub fn apply_to(&self, call: &mut ToolCall) {
        if let Some(title) = self.title.as_ref().filter(|t| !t.is_empty()) {
            call.title.clone_from(title);
        }
        if let Some(status) = self.status {
            call.status = status;
        }
        if !self.edits.is_empty() {
            call.edits.clone_from(&self.edits);
        }
        if let Some(input) = self.input.as_ref().filter(|i| !i.is_empty()) {
            call.input = Some(input.clone());
        }
        if let Some(output) = self.output.as_ref().filter(|o| !o.is_empty()) {
            call.output = Some(ToolCall::keep_output(output));
        }
    }
}

/// What a client asks the agent session to do.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionCommand {
    /// Send a prompt. Commands sent before the session is ready wait for it.
    Prompt(String),
    /// Answer a permission request: `Some(option id)`, or `None` to cancel it.
    Permission { request_id: RequestId, option_id: Option<String> },
    /// Stop the current turn.
    Cancel,
    /// The model for the prompts that follow: `Some` for one picked for them, `None` for the
    /// agent's own again. It takes effect at the next prompt.
    UseModel(Option<String>),
    /// Whether the prompts that follow may only look, not change anything: a turn that plans.
    /// Agents with a read-only mode (an ACP `plan` mode, Codex's read-only sandbox) switch to it;
    /// the rest are kept to it by Rtveli refusing what they ask to do.
    ReadOnly(bool),
    /// How much the agent may do without asking, from the next prompt on, where its provider has
    /// a mode or policy for it (an ACP session mode, Codex's approval policy and sandbox). A
    /// read-only turn stays read-only whatever this says.
    Access(rtveli_model::Access),
    /// Add `text` to the turn under way, where the provider can take input mid-turn (Codex's
    /// `turn/steer`, ACP's `_session/steering`). Answered with [`SessionEvent::Steered`]; when it
    /// wasn't injected, the caller decides what follows (stop the turn, send it as a prompt).
    Steer { id: u64, text: String },
    /// Shorten the context, between turns. It runs as a turn and ends with
    /// [`SessionEvent::TurnEnded`]: the agent's own compaction where it has one (it said
    /// [`SessionEvent::CanCompact`]); a chat API asks its model for a summary instead, as
    /// [`Summary`] says.
    Compact(Summary),
}

/// How a chat API shortens its conversation: it asks its model `ask` after the conversation so
/// far, then sends `opening` (what the session stands on: its instructions, without the history
/// its first prompt restored), `preface` and the summary in place of everything but the last
/// `keep` messages. An earlier summary is summarised with the rest, not kept beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub ask: String,
    pub preface: String,
    pub keep: usize,
    pub opening: String,
}
