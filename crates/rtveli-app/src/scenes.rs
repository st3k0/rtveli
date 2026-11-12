//! Headless preview scenes (`rtveli --snap shot.png --scene team`) and test fixtures. They run on
//! an in-memory core, with agent events applied directly: no agent program starts.

use rtveli_core::model::{
    AgentId, AgentRef, AgentSpec, ChannelId, ChannelSpec, FileEdit, Look, MessageBody, ModelPrice, PermissionKind,
    PermissionOption, PermissionRequest, Provider, RequestId, Schedule, Shape, Step, Swatch, Tokens, ToolCall,
    ToolStatus, Weekday, WorkflowSpec,
};
use rtveli_core::{Command, Outcome, SessionEvent};

use crate::app::App;

/// A named scene: it puts a fresh app in some state.
pub type Scene = (&'static str, fn(&mut App));

pub const SCENES: &[Scene] = &[
    ("welcome", welcome),
    ("chat", chat),
    ("reply", reply),
    ("edit", edit),
    ("permission", permission),
    ("team", team),
    ("agent-editor", agent_editor),
    ("model-picker", model_picker),
    ("focus", focus),
    ("steps", steps),
    ("files", files),
    ("plan", plan),
    ("at-work", at_work),
    ("settings", settings),
    ("usage", usage),
    ("activity", activity),
    ("providers", providers),
    ("people", people),
    ("phones", phones),
    ("light", light),
    ("channel-editor", channel_editor),
    ("workflow", workflow),
    ("approval", approval),
    ("palette", palette),
    ("shortcuts", shortcuts),
    ("mention", mention),
    ("board", board),
    ("needs", needs),
];

/// Everything that waits on the user at once, on its own page: Linus asks before running a
/// command in his chat, and asks the team something in #launch; the weekly report waits to be
/// approved; a task of Ada's is ready to check.
pub fn needs(app: &mut App) {
    use rtveli_core::model::{TaskSpec, TaskStatus};
    approval(app);
    let agents: Vec<AgentId> = app.core.agents().iter().map(|a| a.id).collect();
    let (Some(&ada), Some(&linus)) = (agents.first(), agents.get(1)) else { return };
    let Some(launch) = app.selected else { return };
    let question = MessageBody::Question {
        text: "Squash the commits before merging, or keep them?".into(),
        options: vec!["Squash".into(), "Keep them".into()],
        answer: None,
    };
    event(app, linus, launch, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    if let Err(e) = core(app).post_as(launch, linus, question) {
        panic!("preview question: {e}");
    }
    let own = direct(app, linus);
    event(app, linus, own, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    say(app, own, "Review the session refactor.");
    event(app, linus, own, tool("n1", "Run `cargo test`", "execute", ToolStatus::Pending, vec![]));
    event(
        app,
        linus,
        own,
        SessionEvent::PermissionRequest(PermissionRequest {
            request_id: RequestId(9.into()),
            title: "Run `cargo test`".into(),
            options: vec![
                option("allow", "Allow once", PermissionKind::AllowOnce),
                option("reject", "Deny", PermissionKind::RejectOnce),
            ],
            mcp_server: None,
        }),
    );
    let spec = TaskSpec { title: "Fix the failing sign-in test".into(), assignee: Some(ada), ..TaskSpec::default() };
    if let Ok(Outcome::TaskCreated(task)) = app.core.execute(Command::CreateTask { spec }) {
        let _ = app.core.execute(Command::MoveTask { task, status: TaskStatus::Review });
    }
    app.open_needs();
}

/// The team's board: a task in each column, one being written.
pub fn board(app: &mut App) {
    use rtveli_core::model::{TaskSpec, TaskStatus};
    team(app);
    let agents: Vec<AgentId> = app.core.agents().iter().map(|a| a.id).collect();
    let tasks = [
        ("Write the release notes", agents.get(1), TaskStatus::Todo, "Everything since v1.4."),
        ("Fix the failing sign-in test", agents.first(), TaskStatus::Doing, "The expiry check is off by one."),
        ("Review the session refactor", agents.get(1), TaskStatus::Review, ""),
        ("Bump the MSRV to 1.99", agents.first(), TaskStatus::Done, ""),
    ];
    for (title, assignee, status, notes) in tasks {
        let spec =
            TaskSpec { title: title.into(), notes: notes.into(), assignee: assignee.copied(), ..TaskSpec::default() };
        if let Ok(Outcome::TaskCreated(task)) = app.core.execute(Command::CreateTask { spec }) {
            let _ = app.core.execute(Command::MoveTask { task, status });
        }
    }
    app.open_board();
}

/// Writing in #launch: an `@` lists who and what it could be.
pub fn mention(app: &mut App) {
    team(app);
    if let Some(folder) = app.core.agents().first().map(|a| a.spec.folder.clone()) {
        let _ = std::fs::create_dir_all(folder.join("src"));
        for file in ["src/session.rs", "src/session_store.rs", "SECURITY.md"] {
            let _ = std::fs::write(folder.join(file), "");
        }
    }
    app.suggest_key(&rune::KeyEvent { key: rune::Key::Text("@".into()), mods: rune::Mods::default() });
    app.composer = rune::TextEdit::new("Linus, check @se");
    app.composer.focused = true;
}

/// The team at work, and the palette searching what was said.
pub fn palette(app: &mut App) {
    team(app);
    app.toggle_palette();
    if let Some(palette) = &mut app.palette {
        palette.query = rune::TextEdit::new("sign");
    }
    app.palette_edited();
}

/// No agents yet: the form for the first one.
/// The shortcut sheet (⌘/), over the team's chats.
pub fn shortcuts(app: &mut App) {
    team(app);
    app.toggle_shortcuts();
}

pub fn welcome(app: &mut App) {
    use rtveli_core::model::{CheckState, ProviderCheck, ProviderKind, Timestamp};
    // What a first start finds: two plans signed in, one that needs signing in, the rest missing.
    let found = |kind: ProviderKind| {
        let (state, detail, version) = match kind {
            ProviderKind::ClaudeCode => {
                (CheckState::Ready, "Signed in with claude.ai, on a max plan.".to_string(), Some("2.1.319"))
            }
            ProviderKind::Codex => (CheckState::Ready, "Logged in using ChatGPT.".to_string(), Some("0.167.0")),
            ProviderKind::Grok => {
                (CheckState::SignedOut, "Not signed in. Run `grok login`.".to_string(), Some("1.0.77"))
            }
            other => (CheckState::Missing, other.install_hint().unwrap_or_default().to_string(), None),
        };
        Some(ProviderCheck { provider: kind, state, detail, version: version.map(String::from), at: Timestamp::now() })
    };
    if let Some(core) = app.core.local() {
        core.set_checker(std::sync::Arc::new(found));
    }
    app.check_programs();
    let start = std::time::Instant::now();
    while rtveli_core::model::ProviderKind::ALL.into_iter().any(|k| app.core.checking_provider(k))
        && start.elapsed().as_secs() < 5
    {
        app.poll();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.new_agent();
}

/// Ada's chat with a reply to her fix sent, and another being written.
pub fn reply(app: &mut App) {
    chat(app);
    let Some(channel) = app.selected else { return };
    let Some(fix) =
        app.core.messages(channel).iter().rfind(|m| matches!(m.body, MessageBody::Agent { .. })).map(|m| m.id)
    else {
        return;
    };
    let text = "Why `>=` and not `>`? Tokens are checked to the second.".to_string();
    if let Err(e) = app.core.execute(Command::Send { channel, text, attachments: Vec::new(), reply_to: Some(fix) }) {
        panic!("preview reply: {e}");
    }
    app.reply_to(fix);
    app.composer = rune::TextEdit::new("And the other tests?");
}

/// Ada's chat with your first message being changed in place.
pub fn edit(app: &mut App) {
    chat(app);
    let Some(channel) = app.selected else { return };
    let mine = app
        .core
        .messages(channel)
        .iter()
        .find(|m| m.author.is_person())
        .map(|m| (m.id, m.body.text().unwrap_or_default().to_string()));
    if let Some((id, text)) = mine {
        app.begin_edit(id, &text);
        app.editing = Some((id, rune::TextEdit::new("The sign-in and sign-out tests fail. Can you fix both?")));
    }
}

/// Ada has fixed a bug in her direct channel: a tool call with its diff, and a Markdown reply.
pub fn chat(app: &mut App) {
    let (ada, _) = team_of_two(app);
    let channel = direct(app, ada);
    app.open_channel(channel);
    let folder = app.core.agent(ada).map(|a| a.spec.folder.clone()).unwrap_or_default();

    event(app, ada, channel, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    say(app, channel, "The sign-in test fails. Can you fix it?");
    event(
        app,
        ada,
        channel,
        run(
            "t1",
            "cargo test sign_in",
            ToolStatus::Failed,
            "running 1 test\ntest session::sign_in ... FAILED\n\nassertion failed: !session.expired(now)\n\ntest result: FAILED. 0 passed; 1 failed",
        ),
    );
    event(
        app,
        ada,
        channel,
        tool("t2", "Edit src/session.rs", "edit", ToolStatus::Completed, vec![expiry_fix(&folder)]),
    );
    event(
        app,
        ada,
        channel,
        run(
            "t3",
            "cargo test sign_in",
            ToolStatus::Completed,
            "running 1 test\ntest session::sign_in ... ok\n\ntest result: ok. 1 passed",
        ),
    );
    for chunk in [
        "Fixed. The session check used `>` where it needed `>=`, so a token ",
        "expiring at the exact second still counted as valid.\n\n",
        "- Changed `expired` in `src/session.rs`\n- `cargo test sign_in` passes now",
    ] {
        event(app, ada, channel, SessionEvent::MessageChunk(chunk.into()));
    }
    event(app, ada, channel, SessionEvent::Usage { used: 43_700, size: 1_000_000 });
    event(app, ada, channel, SessionEvent::Tokens(Tokens { input: 18_400, output: 2_150, cached: 12_000 }));
    event(app, ada, channel, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
}

/// You send Ada a screenshot and a log: the picture shows as itself, the log as a chip.
pub fn files(app: &mut App) {
    chat(app);
    let Some(channel) = app.selected else { return };
    let attached = [("login-error.png", screenshot()), ("server.log", b"ERROR session expired at 09:00:00\n".to_vec())]
        .into_iter()
        .filter_map(|(name, bytes)| app.core.attach(name, &bytes).ok())
        .map(|a| a.id)
        .collect();
    let text = "Still failing after the update. Here's the page and the server log.".to_string();
    if let Err(e) = app.core.execute(Command::Send { channel, text, attachments: attached, reply_to: None }) {
        panic!("preview message: {e}");
    }
}

/// A made-up screenshot: a sign-in card with an error banner, as PNG bytes.
fn screenshot() -> Vec<u8> {
    let (w, h) = (520u32, 322u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let inside = |x0: u32, y0: u32, x1: u32, y1: u32| x >= x0 && x < x1 && y >= y0 && y < y1;
            let pixel: [u8; 3] = if inside(140, 60, 380, 262) {
                if inside(160, 80, 360, 104) {
                    [235, 87, 87] // the error banner
                } else if inside(160, 124, 360, 148) || inside(160, 160, 360, 184) {
                    [236, 238, 242] // fields
                } else if inside(160, 206, 360, 236) {
                    [79, 110, 247] // the button
                } else {
                    [255, 255, 255]
                }
            } else {
                let t = y as f32 / h as f32;
                [(30.0 + 20.0 * t) as u8, (34.0 + 20.0 * t) as u8, (48.0 + 30.0 * t) as u8]
            };
            rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
        }
    }
    let path = std::env::temp_dir().join(format!("rtveli-preview-{}.png", std::process::id()));
    let bytes = rune::render::write_png(&path, w, h, &rgba).and_then(|()| std::fs::read(&path));
    let _ = std::fs::remove_file(&path);
    bytes.unwrap_or_default()
}

/// Ada is mid-turn and asks before running a command.
pub fn permission(app: &mut App) {
    chat(app);
    let Some(channel) = app.selected else { return };
    let ada = AgentId(1);
    say(app, channel, "Run the whole test suite.");
    event(app, ada, channel, SessionEvent::MessageChunk("I'll run all the tests.".into()));
    event(app, ada, channel, tool("t4", "Run `cargo test`", "execute", ToolStatus::Pending, vec![]));
    event(
        app,
        ada,
        channel,
        SessionEvent::PermissionRequest(PermissionRequest {
            request_id: RequestId(7.into()),
            title: "Run `cargo test`".into(),
            options: vec![
                option("allow", "Allow once", PermissionKind::AllowOnce),
                option("always", "Always allow", PermissionKind::AllowAlways),
                option("reject", "Reject", PermissionKind::RejectOnce),
            ],
            mcp_server: None,
        }),
    );
}

/// In #launch, Ada fixes the bug and hands the review to Linus, who is on it.
pub fn team(app: &mut App) {
    let (ada, linus) = team_of_two(app);
    let spec =
        ChannelSpec { name: "launch".into(), topic: "Ship v2 by Friday".into(), members: vec![ada, linus], lead: None };
    let Ok(Outcome::ChannelCreated(launch)) = app.core.execute(Command::CreateChannel { spec }) else {
        panic!("preview channel")
    };
    app.open_channel(launch);
    let folder = app.core.agent(ada).map(|a| a.spec.folder.clone()).unwrap_or_default();

    event(app, ada, launch, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    event(app, linus, launch, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    // How much of each plan is used, as Claude Code and Codex report it.
    let window = |label: &str, used_percent: f32| rtveli_core::model::UsageWindow {
        label: label.into(),
        used_percent,
        resets_at: None,
    };
    event(app, ada, launch, SessionEvent::PlanUsage(vec![window("5-hour", 62.0)]));
    event(app, linus, launch, SessionEvent::PlanUsage(vec![window("5-hour", 18.0), window("Weekly", 41.0)]));
    say(app, launch, "@Ada the sign-in test fails. Fix it, then get Linus to review.");
    event(
        app,
        ada,
        launch,
        tool("t1", "Edit src/session.rs", "edit", ToolStatus::Completed, vec![expiry_fix(&folder)]),
    );
    event(app, ada, launch, tool("t2", "Run `cargo test sign_in`", "execute", ToolStatus::Completed, vec![]));
    event(app, ada, launch, tool("h1", "mcp__rtveli__handoff", "other", ToolStatus::Completed, vec![]));
    let handoff = MessageBody::Handoff {
        branch: None,
        to: AgentRef { id: linus, name: "Linus".into() },
        task:
            "Review the expiry fix in `src/session.rs` (`>` became `>=`). Run `cargo test` and reply with your verdict."
                .into(),
    };
    if let Err(e) = core(app).post_as(launch, ada, handoff) {
        panic!("preview handoff: {e}");
    }
    event(app, ada, launch, SessionEvent::MessageChunk("Fixed, and handed the review to Linus.".into()));
    event(app, ada, launch, SessionEvent::Tokens(Tokens { input: 24_800, output: 3_100, cached: 16_000 }));
    event(app, ada, launch, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
    event(app, linus, launch, tool("r1", "Run `cargo test`", "execute", ToolStatus::InProgress, vec![]));
    if let Err(e) = core(app).post_as(launch, linus, MessageBody::Agent { text: "On it.".into() }) {
        panic!("preview post: {e}");
    }
}

/// Editing an existing agent.
pub fn agent_editor(app: &mut App) {
    chat(app);
    app.edit_agent(AgentId(1));
}

/// Editing Ada, with the model picker open on Claude Code's models.
pub fn model_picker(app: &mut App) {
    chat(app);
    let ada = AgentId(1);
    let channel = direct(app, ada);
    let models = [("opus", "Claude Opus 5.5"), ("sonnet", "Claude Sonnet 5.5"), ("haiku", "Claude Haiku 5.5")]
        .map(|(id, name)| rtveli_core::model::ModelOption { id: id.into(), name: name.into() });
    event(app, ada, channel, SessionEvent::Models(models.to_vec()));
    app.edit_agent(ada);
    app.agent_editor.provider.model = rune::TextEdit::new("sonnet");
    app.set_effort(Some(rtveli_core::model::Effort::High));
    app.open_picker(crate::app::Which::Main);
}

/// Ada's steps opened, with what each ran and printed, and a reply's actions under the pointer.
pub fn steps(app: &mut App) {
    chat(app);
    let Some(channel) = app.selected else { return };
    let first = app.core.messages(channel).iter().find(|m| matches!(m.body, MessageBody::Tool(_))).map(|m| m.id);
    if let Some(first) = first {
        app.toggle_steps(first);
    }
    let reply = app.core.messages(channel).iter().find(|m| matches!(m.body, MessageBody::Tool(_))).map(|m| m.id);
    app.hovered = reply;
}

/// A chat with both side panes folded away.
pub fn focus(app: &mut App) {
    chat(app);
    app.toggle_left();
    app.toggle_right();
}

/// The team in the light theme, with large text.
pub fn light(app: &mut App) {
    team(app);
    app.prefs.theme = crate::app::Theme::Light;
    app.prefs.text_size = crate::app::TextSize::Large;
}

/// #launch is led by Ada: a message that mentions nobody goes to her, and her plan shows under
/// it, one task done and one under way.
pub fn plan(app: &mut App) {
    use rtveli_core::model::{TaskSpec, TaskStatus};
    let (ada, linus) = team_of_two(app);
    let spec = ChannelSpec {
        name: "launch".into(),
        topic: "Ship v2 by Friday".into(),
        members: vec![ada, linus],
        lead: Some(ada),
    };
    let Ok(Outcome::ChannelCreated(launch)) = app.core.execute(Command::CreateChannel { spec }) else {
        panic!("preview channel")
    };
    app.open_channel(launch);
    // A preview session first, so the message doesn't start a real one.
    event(app, ada, launch, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    say(app, launch, "Ship the sign-in fix today, reviewed.");
    let Some(asked) = app.core.messages(launch).iter().rev().find(|m| m.body.text().is_some()).map(|m| m.id) else {
        return;
    };
    let reply = "Two parts: I'll fix the expiry check, and Linus reviews it before it ships.";
    event(app, ada, launch, SessionEvent::MessageChunk(reply.into()));
    event(app, ada, launch, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
    let tasks = [
        ("Fix the session expiry check", "Tokens expire a second early: `>` should be `>=`.", ada, TaskStatus::Done),
        ("Review the expiry fix", "Check the boundary and run cargo test sign_in.", linus, TaskStatus::Doing),
    ];
    for (title, notes, who, status) in tasks {
        let spec = TaskSpec {
            title: title.into(),
            notes: notes.into(),
            assignee: Some(who),
            channel: Some(launch),
            source: None,
        };
        let Some(core) = app.core.local() else { return };
        let id = core.plan_task(&spec, asked).unwrap_or_else(|e| panic!("preview task: {e}"));
        if let Err(e) = app.core.execute(Command::MoveTask { task: id, status }) {
            panic!("preview task: {e}");
        }
    }
}

/// The plan under way: Ada's part done, Linus at work on his, mid-step, and the strip above the
/// composer saying so.
pub fn at_work(app: &mut App) {
    plan(app);
    let (Some(launch), Some(linus)) = (app.selected, app.core.agents().get(1).map(|a| a.id)) else { return };
    event(app, linus, launch, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    say(app, launch, "@Linus run the whole sign-in suite while you're at it.");
    event(app, linus, launch, SessionEvent::MessageChunk("Reviewing the boundary first, then the suite.".into()));
    event(app, linus, launch, tool("a1", "Run `cargo test sign_in`", "execute", ToolStatus::InProgress, vec![]));
}

/// Settings, with the team's providers.
pub fn settings(app: &mut App) {
    team(app);
    app.open_settings();
}

/// Settings → Providers after checking each program: some signed in, some not, Hermes missing.
pub fn providers(app: &mut App) {
    use rtveli_core::model::{CheckState, ProviderCheck, ProviderKind, Timestamp};
    team(app);
    let found = |kind: ProviderKind| {
        let (state, detail, version) = match kind {
            ProviderKind::ClaudeCode => {
                (CheckState::Ready, "Signed in with claude.ai, on a max plan.", Some("2.1.319"))
            }
            ProviderKind::Codex => (CheckState::Ready, "Logged in using ChatGPT.", Some("0.167.0")),
            ProviderKind::Gemini => (
                CheckState::SignedOut,
                "Not signed in. Run `npx @google/gemini-cli` once to sign in, or set GEMINI_API_KEY.",
                Some("0.67.0"),
            ),
            ProviderKind::Cline => (
                CheckState::Unclear,
                "Its sign-in shows when an agent starts; set it up with `cline auth`.",
                Some("2.4.1"),
            ),
            other => (CheckState::Missing, other.install_hint().unwrap_or_default(), None),
        };
        Some(ProviderCheck {
            provider: kind,
            state,
            detail: detail.into(),
            version: version.map(String::from),
            at: Timestamp::now(),
        })
    };
    let kinds = [
        ProviderKind::ClaudeCode,
        ProviderKind::Codex,
        ProviderKind::Gemini,
        ProviderKind::Cline,
        ProviderKind::Hermes,
    ];
    if let Some(core) = app.core.local() {
        core.set_checker(std::sync::Arc::new(found));
        for provider in kinds {
            if let Err(e) = core.execute(rtveli_core::Command::CheckProvider { provider }) {
                panic!("preview check: {e}");
            }
        }
        let start = std::time::Instant::now();
        while kinds.iter().any(|&k| core.provider_check(k).is_none()) && start.elapsed().as_secs() < 5 {
            core.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    app.open_settings_tab(crate::app::SettingsTab::Providers);
}

/// Settings → Activity after some decisions: answers, a rule, a merge, a webhook task.
pub fn activity(app: &mut App) {
    use rtveli_core::model::{Author, HookSpec, Role};
    team(app);
    if let Some(core) = app.core.local() {
        let (nino, _) = core.invite("Nino", Role::Member).unwrap_or_else(|e| panic!("preview invite: {e}"));
        let spec = HookSpec { name: "GitHub issues".into(), assignee: None, channel: None, start: false };
        if let Ok(rtveli_core::Outcome::HookCreated { token, .. }) = core.execute(Command::CreateHook { spec }) {
            let issue = serde_json::json!({ "action": "opened", "issue": { "number": 41, "title": "Sign-in times out on slow networks", "body": "", "html_url": "https://github.com/acme/app/issues/41" } });
            let _ = core.hook_task(&token, &issue);
        }
        let _ = core.acting_as(Author::Person(nino.as_ref()), |core| core.invite("Kim", Role::Member));
    }
    app.open_settings_tab(crate::app::SettingsTab::Activity);
}

/// Settings → Usage after a month of the team's work, Linus's model priced.
pub fn usage(app: &mut App) {
    team(app);
    let price = ModelPrice { model: "gpt-6-luna".into(), input: 1.25, output: 10.0, cached: Some(0.125) };
    if let Err(e) = app.core.execute(Command::SetPrice { price }) {
        panic!("preview price: {e}");
    }
    let (Some(ada), Some(linus)) = (agent_named(app, "Ada"), agent_named(app, "Linus")) else { return };
    let Some(launch) = app.core.channels().iter().find(|c| c.name() == "launch").map(|c| c.id) else { return };
    let day = 24 * 60 * 60 * 1000;
    let now = rtveli_core::model::Timestamp::now().0;
    for i in 0..30u64 {
        // A working rhythm: busier midweek, quiet some days.
        let busy = [3, 5, 8, 9, 6, 1, 0][(i % 7) as usize];
        if busy == 0 {
            continue;
        }
        let at = rtveli_core::model::Timestamp(now - (29 - i as i64) * day);
        let ada_tokens = Tokens { input: busy * 41_000, output: busy * 5_200, cached: busy * 26_000 };
        let linus_tokens = Tokens { input: busy * 17_000, output: busy * 2_400, cached: busy * 9_000 };
        for (agent, tokens) in [(ada, ada_tokens), (linus, linus_tokens)] {
            if let Some(core) = app.core.local()
                && let Err(e) = core.record_spend_at(agent, launch, tokens, at)
            {
                panic!("preview spend: {e}");
            }
        }
    }
    // A monthly cap with room left, and Ada's daily one nearly reached.
    let budgets = [
        rtveli_core::model::Budget { agent: None, limit: rtveli_core::model::Limit::Tokens(25_000_000) },
        rtveli_core::model::Budget { agent: Some(ada), limit: rtveli_core::model::Limit::Tokens(800_000) },
    ];
    for budget in budgets {
        if let Err(e) = app.core.execute(Command::SetBudget { budget }) {
            panic!("preview budget: {e}");
        }
    }
    app.open_settings_tab(crate::app::SettingsTab::Usage);
}

fn agent_named(app: &App, name: &str) -> Option<AgentId> {
    app.core.agents().iter().find(|a| a.name() == name).map(|a| a.id)
}

/// Settings → Workspace. With `--connect` to a server you own, its people and a fresh invite.
pub fn people(app: &mut App) {
    if matches!(app.core.place(), rtveli_core::Place::Here) {
        team(app);
    }
    app.open_settings_tab(crate::app::SettingsTab::Workspace);
    if app.core.place().can_manage() && !matches!(app.core.place(), rtveli_core::Place::Here) {
        app.people.name = rune::TextEdit::new("Tamar");
        app.invite();
    }
}

/// Settings → Workspace on this computer, with phones let in: one paired before, and one just
/// now, with its QR code and link. Nothing listens; the address and the link are made up.
pub fn phones(app: &mut App) {
    team(app);
    if let Some(core) = app.core.local() {
        let _ = core.invite("Mirian's iPad", rtveli_core::model::Role::Owner);
    }
    app.open_settings_tab(crate::app::SettingsTab::Workspace);
    let token = "3f9a52c81d07e64b".repeat(4);
    app.preview_phones("http://192.168.1.23:7421", "Mirian's iPhone", &token);
}

/// Editing #launch.
pub fn channel_editor(app: &mut App) {
    team(app);
    app.edit_channel();
}

/// The weekly report workflow in #launch, open in its form.
pub fn workflow(app: &mut App) {
    launch_with_report(app);
    if let Some(id) = app.core.workflows().first().map(|w| w.id) {
        app.edit_workflow(id);
    }
}

/// The weekly report ran on schedule: Ada wrote it, and it waits for the user's approval.
pub fn approval(app: &mut App) {
    let (launch, ada) = launch_with_report(app);
    let Some(workflow) = app.core.workflows().first().map(|w| w.id) else { return };
    event(app, ada, launch, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    if let Err(e) = app.core.execute(Command::RunWorkflow { workflow }) {
        panic!("preview run: {e}");
    }
    event(app, ada, launch, tool("w1", "Run `git log --since=1.week`", "execute", ToolStatus::Completed, vec![]));
    event(app, ada, launch, tool("w2", "Edit report.md", "edit", ToolStatus::Completed, vec![]));
    let reply = "The report is in `report.md`: **12 commits**, the sign-in fix shipped, and two reviews are open.";
    event(app, ada, launch, SessionEvent::MessageChunk(reply.into()));
    event(app, ada, launch, SessionEvent::Tokens(Tokens { input: 24_800, output: 3_100, cached: 16_000 }));
    event(app, ada, launch, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
    app.open_channel(launch);
}

fn launch_with_report(app: &mut App) -> (ChannelId, AgentId) {
    let (ada, linus) = team_of_two(app);
    let spec =
        ChannelSpec { name: "launch".into(), topic: "Ship v2 by Friday".into(), members: vec![ada, linus], lead: None };
    let Ok(Outcome::ChannelCreated(launch)) = app.core.execute(Command::CreateChannel { spec }) else {
        panic!("preview channel")
    };
    let spec = WorkflowSpec {
        name: "Weekly report".into(),
        channel: launch,
        schedule: Some(Schedule { days: vec![Weekday::Monday], hour: 9, minute: 0 }),
        steps: vec![
            Step::Ask {
                agent: ada,
                text: "Write this week's report in `report.md`, from the git log and the channel.".into(),
            },
            Step::Approve { text: "Read `report.md`. Publish it?".into() },
            Step::Ask { agent: ada, text: "Commit `report.md` and post a one-line summary.".into() },
        ],
        enabled: true,
    };
    if let Err(e) = app.core.execute(Command::CreateWorkflow { spec }) {
        panic!("preview workflow: {e}");
    }
    (launch, ada)
}

fn team_of_two(app: &mut App) -> (AgentId, AgentId) {
    let ada = add_agent(app, "Ada", Provider::default(), "You fix failing tests. Explain the cause first.");
    // Ada carries on with Codex when her Claude plan runs out.
    if let Some(agent) = app.core.agent(ada) {
        let spec =
            AgentSpec { fallback: Some(Provider::Codex { model: Some("gpt-6-luna".into()) }), ..agent.spec.clone() };
        if let Err(e) = app.core.execute(Command::UpdateAgent { agent: ada, spec }) {
            panic!("preview fallback: {e}");
        }
    }
    let linus = add_agent(
        app,
        "Linus",
        Provider::Codex { model: Some("gpt-6-luna".into()) },
        "You review changes before they ship.",
    );
    (ada, linus)
}

fn add_agent(app: &mut App, name: &str, provider: Provider, instructions: &str) -> AgentId {
    // The demo team's looks, so previews match what people see.
    let look = match name {
        "Ada" => Some(Look { shape: Shape::Triangle, color: Swatch::Sky }),
        "Linus" => Some(Look { shape: Shape::Square, color: Swatch::Orange }),
        _ => None,
    };
    let spec = AgentSpec {
        look,
        effort: None,
        isolated: false,
        name: name.into(),
        instructions: instructions.into(),
        provider,
        folder: std::env::temp_dir().join("rtveli-preview").join(name),
        fallback: None,
        mcp_servers: Vec::new(),
        needs_review: false,
    };
    match app.core.execute(Command::CreateAgent { spec }) {
        Ok(Outcome::AgentCreated(id)) => id,
        other => panic!("preview agent: {other:?}"),
    }
}

/// Previews run on an in-memory core of this computer's.
fn core(app: &mut App) -> &mut rtveli_core::Core {
    match app.core.local() {
        Some(core) => core,
        None => panic!("previews run on a local core"),
    }
}

fn direct(app: &App, agent: AgentId) -> ChannelId {
    app.core.direct_channel(agent).unwrap_or_else(|| panic!("no direct channel"))
}

fn event(app: &mut App, agent: AgentId, channel: ChannelId, event: SessionEvent) {
    if let Err(e) = core(app).apply_event(agent, channel, event) {
        panic!("preview event: {e}");
    }
}

/// The user posts a message (preview sessions take it and do nothing).
fn say(app: &mut App, channel: ChannelId, text: &str) {
    if let Err(e) = app.core.execute(Command::send(channel, text)) {
        panic!("preview message: {e}");
    }
}

fn tool(id: &str, title: &str, kind: &str, status: ToolStatus, edits: Vec<FileEdit>) -> SessionEvent {
    SessionEvent::ToolCall(ToolCall {
        call_id: id.into(),
        title: title.into(),
        kind: kind.into(),
        status,
        edits,
        ..ToolCall::default()
    })
}

/// A command an agent ran, with what it printed.
fn run(id: &str, command: &str, status: ToolStatus, output: &str) -> SessionEvent {
    SessionEvent::ToolCall(ToolCall {
        call_id: id.into(),
        title: format!("Run `{command}`"),
        kind: "execute".into(),
        status,
        input: Some(command.into()),
        output: Some(output.into()),
        ..ToolCall::default()
    })
}

fn expiry_fix(folder: &std::path::Path) -> FileEdit {
    FileEdit::texts(
        folder.join("src/session.rs").to_string_lossy(),
        Some("fn expired(&self, now: u64) -> bool {\n    now > self.expires_at\n}\n"),
        "fn expired(&self, now: u64) -> bool {\n    now >= self.expires_at\n}\n",
    )
}

fn option(id: &str, name: &str, kind: PermissionKind) -> PermissionOption {
    PermissionOption { id: id.into(), name: name.into(), kind }
}
