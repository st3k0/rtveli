//! Headless preview scenes (`rtveli --snap shot.png --scene chat`) and test fixtures. They run on
//! an in-memory core, with agent events applied directly: no agent program starts.

use rtveli_core::model::{
    AgentId, AgentSpec, FileEdit, PermissionKind, PermissionOption, PermissionRequest, Provider, RequestId, ToolCall,
    ToolStatus,
};
use rtveli_core::{Command, Outcome, SessionEvent};

use crate::app::App;

/// A named scene: it puts a fresh app in some state.
pub type Scene = (&'static str, fn(&mut App));

pub const SCENES: &[Scene] = &[("welcome", welcome), ("chat", chat), ("permission", permission), ("editor", editor)];

/// No agents yet: the form for the first one.
pub fn welcome(app: &mut App) {
    app.new_agent();
}

/// Ada has fixed a bug: a tool call with its diff, and a Markdown reply.
pub fn chat(app: &mut App) {
    let ada = add_agent(app, "Ada", Provider::ClaudeCode, "You fix failing tests. Explain the cause first.");
    add_agent(app, "Linus", Provider::Codex, "You review changes.");
    let folder = app.core.agent(ada).map(|a| a.spec.folder.clone()).unwrap_or_default();
    app.select(ada);

    event(app, ada, SessionEvent::Ready { session_id: "preview".into() });
    say(app, ada, "The sign-in test fails. Can you fix it?");
    event(app, ada, tool("t1", "Run `cargo test sign_in`", "execute", ToolStatus::Failed, vec![]));
    event(
        app,
        ada,
        tool(
            "t2",
            "Edit src/session.rs",
            "edit",
            ToolStatus::Completed,
            vec![FileEdit {
                path: folder.join("src/session.rs").to_string_lossy().into_owned(),
                old_text: Some("fn expired(&self, now: u64) -> bool {\n    now > self.expires_at\n}\n".into()),
                new_text: "fn expired(&self, now: u64) -> bool {\n    now >= self.expires_at\n}\n".into(),
            }],
        ),
    );
    event(app, ada, tool("t3", "Run `cargo test sign_in`", "execute", ToolStatus::Completed, vec![]));
    for chunk in [
        "Fixed. The session check used `>` where it needed `>=`, so a token ",
        "expiring at the exact second still counted as valid.\n\n",
        "- Changed `expired` in `src/session.rs`\n- `cargo test sign_in` passes now",
    ] {
        event(app, ada, SessionEvent::MessageChunk(chunk.into()));
    }
    event(app, ada, SessionEvent::Usage { used: 43_700, size: 1_000_000 });
    event(app, ada, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
}

/// Ada is mid-turn and asks before running a command.
pub fn permission(app: &mut App) {
    chat(app);
    let Some(ada) = app.selected else { return };
    say(app, ada, "Run the whole test suite.");
    event(app, ada, SessionEvent::MessageChunk("I'll run all the tests.".into()));
    event(app, ada, tool("t4", "Run `cargo test`", "execute", ToolStatus::Pending, vec![]));
    event(
        app,
        ada,
        SessionEvent::PermissionRequest(PermissionRequest {
            request_id: RequestId(7.into()),
            title: "Run `cargo test`".into(),
            options: vec![
                option("allow", "Allow once", PermissionKind::AllowOnce),
                option("always", "Always allow", PermissionKind::AllowAlways),
                option("reject", "Reject", PermissionKind::RejectOnce),
            ],
        }),
    );
}

/// Editing an existing agent.
pub fn editor(app: &mut App) {
    chat(app);
    app.edit_agent();
}

fn add_agent(app: &mut App, name: &str, provider: Provider, instructions: &str) -> AgentId {
    let spec = AgentSpec {
        name: name.into(),
        instructions: instructions.into(),
        provider,
        folder: std::env::temp_dir().join("rtveli-preview").join(name),
    };
    match app.core.execute(Command::CreateAgent { spec }) {
        Ok(Outcome::AgentCreated(id)) => id,
        other => panic!("preview agent: {other:?}"),
    }
}

fn event(app: &mut App, agent: AgentId, event: SessionEvent) {
    if let Err(e) = app.core.apply_event(agent, event) {
        panic!("preview event: {e}");
    }
}

/// The user sends a message (the preview session takes it and does nothing).
fn say(app: &mut App, agent: AgentId, text: &str) {
    if let Err(e) = app.core.execute(Command::Send { agent, text: text.into() }) {
        panic!("preview message: {e}");
    }
}

fn tool(id: &str, title: &str, kind: &str, status: ToolStatus, edits: Vec<FileEdit>) -> SessionEvent {
    SessionEvent::ToolCall(ToolCall { call_id: id.into(), title: title.into(), kind: kind.into(), status, edits })
}

fn option(id: &str, name: &str, kind: PermissionKind) -> PermissionOption {
    PermissionOption { id: id.into(), name: name.into(), kind }
}
