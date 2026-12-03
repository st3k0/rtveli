//! Headless preview scenes (`rtveli --snap shot.png --scene team`) and test fixtures. They run on
//! an in-memory core, with agent events applied directly: no agent program starts.

use rtveli_core::model::{
    AgentId, AgentRef, AgentSpec, ChannelId, ChannelSpec, FileEdit, Look, MessageBody, ModelPrice, PermissionKind,
    PermissionOption, PermissionRequest, Provider, RequestId, RunId, Schedule, Shape, Step, StepId, StepKind, Swatch,
    Tokens, ToolCall, ToolStatus, Weekday, WorkflowSpec,
};
use rtveli_core::{Command, Outcome, SessionEvent};

use rtveli_core::model::Timestamp;

use crate::app::{App, SettingsTab, UpdateState};

pub(crate) mod accounts;
pub(crate) mod kinds;
pub(crate) mod secrets;
pub(crate) mod threads;
pub(crate) mod triggers;
pub use accounts::{accounts, accounts_form, accounts_sign_in};
pub use kinds::{workflow_kinds, workflow_kinds_narrow, workflow_split, workflow_split_live, workflow_waiting_wait};
pub use secrets::{
    agent_editor_key_new, market_keys, secret_ask, secrets, secrets_edit, secrets_empty, secrets_restored,
};
pub use threads::{thread_narrow, thread_pane, threads};
pub use triggers::{
    workflow_fields, workflow_github, workflow_github_problem, workflow_github_run, workflow_run_from, workflow_start,
};

/// A named scene: it puts a fresh app in some state.
pub type Scene = (&'static str, fn(&mut App));

/// Dato at work with two more turns waiting for him: the strip lists them, to move, run now or
/// take out.
pub fn queue(app: &mut App) {
    at_work(app);
    let Some(harvest) = app.selected else { return };
    say(app, harvest, "@Dato then add a test for the last slot of the day.");
    say(app, harvest, "@Dato and check the group bookings page on a phone.");
}

/// Dato at work: a message steered into his turn is marked, and the message box offers Steer for
/// the next one.
pub fn steer(app: &mut App) {
    at_work(app);
    let (Some(harvest), Some(dato)) = (app.selected, app.core.agents().get(1).map(|a| a.id)) else { return };
    let steering = Command::Steer {
        channel: harvest,
        text: "@Dato skip the calendar test, it's flaky on CI.".into(),
        attachments: Vec::new(),
        reply_to: None,
        thread: None,
    };
    if let Err(e) = app.core.execute(steering) {
        panic!("preview steering: {e}");
    }
    // A preview session has no program to answer the steer: it's taken into the turn here.
    event(app, dato, harvest, SessionEvent::Steered { id: 0, injected: true });
    app.composer = rune::TextEdit::new("@Dato and keep the old test names");
}

/// Rusa's answer to a side question, on a card over the chat while Dato works.
pub fn aside(app: &mut App) {
    steer(app);
    let (Some(harvest), Some(rusa)) = (app.selected, app.core.agents().first().map(|a| a.id)) else { return };
    app.composer = rune::TextEdit::default();
    app.open_aside(rusa);
    // A side question needs an agent program to answer it, which previews don't start.
    let answered = rtveli_core::SideQuestion {
        agent: rusa,
        channel: harvest,
        question: "Why did the 18:00 tasting fail?".into(),
        answer: "The check compared the tasting's end with `<`, so one ending exactly at closing time \
                 didn't fit. It's `<=` now, in `src/booking.rs`."
            .into(),
        state: rtveli_core::SideState::Answered,
        error: None,
        thread: None,
    };
    app.asides.preview.push(answered);
    app.asides.field = rune::TextEdit::default();
}

/// Rusa asked to plan first: her plan for group deposits waits for approval, and nothing
/// changes until it's answered.
pub fn plan_first(app: &mut App) {
    use rtveli_core::model::{PlanState, PlanStep};
    team(app);
    let (Some(harvest), Some(rusa)) = (app.selected, app.core.agents().first().map(|a| a.id)) else { return };
    say(app, harvest, "@Rusa take deposits for group tastings. Plan it first.");
    event(app, rusa, harvest, tool("p1", "Read src/booking.rs", "read", ToolStatus::Completed, vec![]));
    let plan = MessageBody::Plan {
        text: "Take deposits for group tastings of eight or more".into(),
        steps: [
            "Add a deposit field to group bookings in `src/booking.rs`",
            "Charge it when a group of eight or more books",
            "Refund it when the cellar cancels",
            "Test all three, then hand the review to Dato",
        ]
        .into_iter()
        .map(PlanStep::new)
        .collect(),
        state: PlanState::Proposed,
        by: None,
    };
    if let Err(e) = core(app).post_as(harvest, rusa, plan) {
        panic!("preview plan: {e}");
    }
    event(
        app,
        rusa,
        harvest,
        SessionEvent::MessageChunk("Here's how I'd do it. I'll wait for a yes before changing anything.".into()),
    );
    event(app, rusa, harvest, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
}

/// The same request to Rusa and Dato at once: both answered, side by side, waiting for one to be
/// kept.
pub fn several(app: &mut App) {
    team(app);
    let Some(harvest) = app.selected else { return };
    let ids: Vec<AgentId> = app.core.agents().iter().map(|a| a.id).take(2).collect();
    let command = Command::SendAttempts {
        channel: harvest,
        text: "Why does the last tasting of the day get refused? Fix it.".into(),
        attachments: Vec::new(),
        agents: ids.clone(),
    };
    if let Err(e) = app.core.execute(command) {
        panic!("preview attempts: {e}");
    }
    let answers = [
        "The check compares `ends_at < closes_at`, so a tasting ending right at closing is refused. I changed it to `<=` and added a test for the last slot.",
        "Closing time is stored in UTC but tastings in local time, so late slots look an hour long. I compare both in the cellar's time zone; the tests pass.",
    ];
    for (&agent, answer) in ids.iter().zip(answers) {
        event(app, agent, harvest, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
        event(app, agent, harvest, SessionEvent::MessageChunk(answer.into()));
        event(app, agent, harvest, SessionEvent::Tokens(Tokens { input: 18_000, output: 2_400, cached: 9_000 }));
        event(app, agent, harvest, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
    }
}

pub const SCENES: &[Scene] = &[
    ("welcome", welcome),
    ("chat", chat),
    ("reply", reply),
    ("diagrams", diagrams),
    ("edit", edit),
    ("permission", permission),
    ("team", team),
    ("agent-editor", agent_editor),
    ("agent-access", agent_access),
    ("agent-access-about", agent_access_about),
    ("owners-only", owners_only),
    ("model-picker", model_picker),
    ("focus", focus),
    ("steps", steps),
    ("files", files),
    ("plan", plan),
    ("threads", threads),
    ("thread-pane", thread_pane),
    ("thread-narrow", thread_narrow),
    ("at-work", at_work),
    ("compaction", compaction),
    ("settings", settings),
    ("language-menu", language_menu),
    ("usage", usage),
    ("usage-quarter", usage_quarter),
    ("usage-empty", usage_empty),
    ("activity", activity),
    ("providers", providers),
    ("accounts", accounts),
    ("accounts-sign-in", accounts_sign_in),
    ("accounts-form", accounts_form),
    ("people", people),
    ("phones", phones),
    ("light", light),
    ("see-through", see_through),
    ("see-through-light", see_through_light),
    ("channel-editor", channel_editor),
    ("workflow", workflow),
    ("workflow-new", workflow_new),
    ("workflow-selected", workflow_selected),
    ("workflow-undo", workflow_undo),
    ("workflow-many", workflow_many),
    ("workflow-branch", workflow_branch),
    ("workflow-multi", workflow_multi),
    ("workflow-box", workflow_box),
    ("workflow-running", workflow_running),
    ("workflow-waiting", workflow_waiting),
    ("workflow-past-run", workflow_past_run),
    ("workflow-path", workflow_path),
    ("workflow-path-live", workflow_path_live),
    ("workflow-kinds", workflow_kinds),
    ("workflow-kinds-narrow", workflow_kinds_narrow),
    ("workflow-waiting-wait", workflow_waiting_wait),
    ("workflow-split", workflow_split),
    ("workflow-split-live", workflow_split_live),
    ("workflow-start", workflow_start),
    ("workflow-github", workflow_github),
    ("workflow-github-run", workflow_github_run),
    ("workflow-github-problem", workflow_github_problem),
    ("workflow-fields", workflow_fields),
    ("workflow-starter", workflow_starter),
    ("workflow-match", workflow_match),
    ("workflow-run-from", workflow_run_from),
    ("approval", approval),
    ("approval-rejected", approval_rejected),
    ("palette", palette),
    ("shortcuts", shortcuts),
    ("help-menu", help_menu),
    ("create-menu", create_menu),
    ("workspace-menu", workspace_menu),
    ("details-menu", details_menu),
    ("model-menu", model_menu),
    ("mention", mention),
    ("board", board),
    ("needs", needs),
    ("browser-panel", browser_panel),
    ("browser", browser),
    ("queue", queue),
    ("steer", steer),
    ("aside", aside),
    ("plan-first", plan_first),
    ("several", several),
    ("market", market),
    ("market-keys", market_keys),
    ("secrets", secrets),
    ("secrets-empty", secrets_empty),
    ("secrets-restored", secrets_restored),
    ("secrets-edit", secrets_edit),
    ("secret-ask", secret_ask),
    ("agent-editor-key-new", agent_editor_key_new),
    ("drafts", drafts),
    ("pinned", pinned),
    ("about-up-to-date", about_up_to_date),
    ("about-update-ready", about_update_ready),
    ("about-update-busy", about_update_busy),
    ("about-update-failed", about_update_failed),
    ("about-update-source", about_update_source),
    ("about-update-installing", about_update_installing),
    ("about-update-install-failed", about_update_install_failed),
    ("about-update-move", about_update_move),
    ("update-notice", update_notice),
];

/// Messages being written in chats that aren't open: words on several lines in #harvest, and two
/// files for Dato. Rusa's chat is open, so #harvest shows its news beside its draft.
pub fn drafts(app: &mut App) {
    use crate::app::Draft;
    team(app);
    let (Some(harvest), Some(rusa), Some(dato)) =
        (app.selected, app.core.agents().first().map(|a| a.id), app.core.agents().get(1).map(|a| a.id))
    else {
        return;
    };
    let files: Vec<_> = [("deposit-rules.md", b"# Deposits\n".to_vec()), ("booking-form.png", vec![0u8; 16])]
        .into_iter()
        .filter_map(|(name, bytes)| app.core.attach(name, &bytes).ok())
        .collect();
    app.open_agent(rusa);
    app.drafts.insert(
        harvest,
        Draft { text: "Ship it on Friday,\n\nbut  tell the tasting room first.".into(), ..Draft::default() },
    );
    if let Some(chat) = app.core.direct_channel(dato) {
        app.drafts.insert(chat, Draft { attaching: files, ..Draft::default() });
    }
}

/// Two chats pinned to the top, #harvest with news, then a line and the rest by latest activity.
pub fn pinned(app: &mut App) {
    team(app);
    let (Some(harvest), Some(rusa), Some(dato)) =
        (app.selected, app.core.agents().first().map(|a| a.id), app.core.agents().get(1).map(|a| a.id))
    else {
        return;
    };
    let Some(dato_chat) = app.core.direct_channel(dato) else { return };
    for channel in [dato_chat, harvest] {
        if let Err(e) = app.core.execute(Command::PinChat { channel, pinned: true }) {
            panic!("preview pin: {e}");
        }
    }
    app.open_agent(rusa);
}

/// The Marketplace on its apps, with GitHub's card open to add it to the team.
pub fn market(app: &mut App) {
    team(app);
    app.open_market();
    app.toggle_market_app("github");
    if let Some(rusa) = app.core.agents().first().map(|a| a.id) {
        app.toggle_market_agent(rusa);
    }
}

/// Everything that waits on the user at once, on its own page: Dato asks before running a
/// command in his chat, and asks the team something in #harvest; the harvest notes wait to be
/// approved; a task of Rusa's is ready to check.
pub fn needs(app: &mut App) {
    use rtveli_core::model::{TaskSpec, TaskStatus};
    approval(app);
    let agents: Vec<AgentId> = app.core.agents().iter().map(|a| a.id).collect();
    let (Some(&rusa), Some(&dato)) = (agents.first(), agents.get(1)) else { return };
    let Some(harvest) = app.selected else { return };
    let question = MessageBody::Question {
        text: "Squash the commits before merging, or keep them?".into(),
        options: vec!["Squash".into(), "Keep them".into()],
        answer: None,
    };
    event(app, dato, harvest, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    if let Err(e) = core(app).post_as(harvest, dato, question) {
        panic!("preview question: {e}");
    }
    let own = direct(app, dato);
    event(app, dato, own, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    say(app, own, "Review the opening-hours change.");
    event(app, dato, own, tool("n1", "Run `cargo test`", "execute", ToolStatus::Pending, vec![]));
    event(
        app,
        dato,
        own,
        SessionEvent::PermissionRequest(PermissionRequest {
            request_id: RequestId(9.into()),
            title: "Run `cargo test`".into(),
            options: vec![
                option("allow", "Allow once", PermissionKind::AllowOnce),
                option("reject", "Deny", PermissionKind::RejectOnce),
            ],
            mcp_server: None,
            tool_kind: None,
            paths: Vec::new(),
        }),
    );
    let ask = MessageBody::SecretAsk {
        name: "GITHUB_TOKEN".into(),
        why: "To open the pull request for the booking fix.".into(),
        exists: false,
        answer: None,
    };
    if let Err(e) = core(app).post_as(harvest, rusa, ask) {
        panic!("preview ask: {e}");
    }
    let spec = TaskSpec { title: "Fix the failing booking test".into(), assignee: Some(rusa), ..TaskSpec::default() };
    if let Ok(Outcome::TaskCreated(task)) = app.core.execute(Command::CreateTask { spec }) {
        let _ = app.core.execute(Command::MoveTask { task, status: TaskStatus::Review });
    }
    app.open_needs();
}

/// Rusa uses the browser and hands a tab over for a sign-in: the card in her chat, above the
/// box, saying what to do there. (It's on the Waiting on you page too.)
pub fn browser(app: &mut App) {
    team(app);
    let Some(rusa) = app.core.agents().first().map(|a| a.id) else { return };
    if let Some(spec) = app.core.agent(rusa).map(|a| AgentSpec { browser: true, ..a.spec.clone() }) {
        let _ = app.core.execute(Command::UpdateAgent { agent: rusa, spec });
    }
    let own = direct(app, rusa);
    event(app, rusa, own, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    say(app, own, "Check why the deploy on the dashboard failed.");
    let opened = SessionEvent::ToolCall(ToolCall {
        call_id: "b1".into(),
        title: "mcp__browse__execute".into(),
        kind: "other".into(),
        status: ToolStatus::Completed,
        input: Some(r#"{"code":"await page.goto('https://dash.example.com/deploys')"}"#.into()),
        ..ToolCall::default()
    });
    event(app, rusa, own, opened);
    let handed = SessionEvent::ToolCall(ToolCall {
        call_id: "b2".into(),
        title: "mcp__browse__execute".into(),
        kind: "other".into(),
        status: ToolStatus::InProgress,
        input: Some(r#"{"code":"await handoff('Sign in to the dashboard, then press Continue.')"}"#.into()),
        ..ToolCall::default()
    });
    event(app, rusa, own, handed);
    app.open_agent(rusa);
}

/// The browser panel beside #harvest: the app the team is building, and a page in another
/// tab. Headless renders have no page; the panel's own controls are what's shown.
pub fn browser_panel(app: &mut App) {
    use crate::app::PageEvent;
    team(app);
    // Rusa started the app: its address, in a line and as the dev server printed it.
    if let (Some(rusa), Some(harvest)) = (app.core.agents().first().map(|a| a.id), app.selected) {
        let said = "The app runs at `localhost:5173` now:\n\n```\n  VITE v6.2  ready in 412 ms\n\n  \u{279c}  Local:   http://localhost:5173/\n```";
        event(app, rusa, harvest, SessionEvent::MessageChunk(said.into()));
        event(app, rusa, harvest, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
    }
    app.open_in_panel("http://localhost:5173");
    let Some(tab) = app.browser.tab().map(|t| t.id) else { return };
    // As the page would say it: where it went, what it's called, and the window it opened.
    app.browser.apply(vec![
        PageEvent::Went { tab, url: "http://localhost:5173/tastings".into() },
        PageEvent::Title { tab, title: "Harvest tastings".into() },
        PageEvent::Loading { tab, loading: false },
        PageEvent::NewTab { url: "https://example.com".into() },
    ]);
    if let Some(tab) = app.browser.tab().map(|t| t.id) {
        app.browser.apply(vec![PageEvent::Title { tab, title: "Example Domain".into() }]);
    }
    app.browser.available = true;
}

/// The team's board: a task in each column, one being written.
pub fn board(app: &mut App) {
    use rtveli_core::model::{TaskSpec, TaskStatus};
    team(app);
    let agents: Vec<AgentId> = app.core.agents().iter().map(|a| a.id).collect();
    let tasks = [
        ("Write the release notes", agents.get(1), TaskStatus::Todo, "Everything since v1.4."),
        ("Fix the failing booking test", agents.first(), TaskStatus::Doing, "The closing-time check is off by one."),
        ("Review the opening-hours change", agents.get(1), TaskStatus::Review, ""),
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

/// Writing in #harvest: an `@` lists who and what it could be.
pub fn mention(app: &mut App) {
    team(app);
    if let Some(folder) = app.core.agents().first().map(|a| a.spec.folder.clone()) {
        let _ = std::fs::create_dir_all(folder.join("src"));
        for file in ["src/booking.rs", "src/booking_slots.rs", "SEASON.md"] {
            let _ = std::fs::write(folder.join(file), "");
        }
    }
    app.suggest_key(&rune::KeyEvent { key: rune::Key::Text("@".into()), mods: rune::Mods::default() });
    app.composer = rune::TextEdit::new("Dato, check @se");
    app.composer.focused = true;
}

/// The team at work, and the palette searching what was said.
pub fn palette(app: &mut App) {
    team(app);
    app.toggle_palette();
    if let Some(palette) = &mut app.palette {
        palette.query = rune::TextEdit::new("book");
    }
    app.palette_edited();
}

/// No agents yet: the form for the first one.
/// The shortcut sheet (⌘/), over the team's chats.
pub fn shortcuts(app: &mut App) {
    team(app);
    app.toggle_shortcuts();
}

/// The rail's Help menu, open beside its ?.
pub fn help_menu(app: &mut App) {
    team(app);
    app.toggle_help_menu();
}

/// The rail's + menu, open: what can be made.
pub fn create_menu(app: &mut App) {
    team(app);
    app.toggle_create_menu();
}

/// The workspace's menu, open beside its tile at the foot of the rail.
pub fn workspace_menu(app: &mut App) {
    team(app);
    app.toggle_workspace_menu();
}

/// The details' ⋯ menu, open under it.
pub fn details_menu(app: &mut App) {
    team(app);
    app.toggle_details_menu();
}

/// Rusa's chat, with the model menu open over the message box on Claude Code's models and one
/// picked for this message.
pub fn model_menu(app: &mut App) {
    chat(app);
    let rusa = AgentId(1);
    let channel = direct(app, rusa);
    let models = [("opus", "Claude Opus 5.5"), ("sonnet", "Claude Sonnet 5.5"), ("haiku", "Claude Haiku 5.5")]
        .map(|(id, name)| rtveli_core::model::ModelOption { id: id.into(), name: name.into() });
    event(app, rusa, channel, SessionEvent::Models(models.to_vec()));
    app.open_channel(channel);
    app.pick_model(Some("opus".into()));
    app.toggle_model_menu();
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

/// Rusa's chat with a reply to her fix sent, and another being written.
pub fn reply(app: &mut App) {
    chat(app);
    let Some(channel) = app.selected else { return };
    let Some(fix) =
        app.core.messages(channel).iter().rfind(|m| matches!(m.body, MessageBody::Agent { .. })).map(|m| m.id)
    else {
        return;
    };
    let text = "Why `<=` and not `<`? A tasting may end right at closing.".to_string();
    if let Err(e) = app.core.execute(Command::Send {
        channel,
        text,
        attachments: Vec::new(),
        reply_to: Some(fix),
        model: None,
        plan: false,
        thread: None,
    }) {
        panic!("preview reply: {e}");
    }
    app.reply_to(fix);
    app.composer = rune::TextEdit::new("And the other tests?");
}

/// Rusa's chat with your first message being changed in place.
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
        app.editing = Some((id, rune::TextEdit::new("The booking and cancelling tests fail. Can you fix both?")));
    }
}

/// Rusa has fixed a bug in her direct channel: a tool call with its diff, and a Markdown reply.
pub fn chat(app: &mut App) {
    let (rusa, _) = team_of_two(app);
    let channel = direct(app, rusa);
    app.open_channel(channel);
    let folder = app.core.agent(rusa).map(|a| a.spec.folder.clone()).unwrap_or_default();

    event(app, rusa, channel, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    say(app, channel, "The booking test fails. Can you fix it?");
    event(
        app,
        rusa,
        channel,
        run(
            "t1",
            "cargo test booking",
            ToolStatus::Failed,
            "running 1 test\ntest booking::last_slot ... FAILED\n\nassertion failed: day.fits(&last_tasting)\n\ntest result: FAILED. 0 passed; 1 failed",
        ),
    );
    event(
        app,
        rusa,
        channel,
        tool("t2", "Edit src/booking.rs", "edit", ToolStatus::Completed, vec![booking_fix(&folder)]),
    );
    event(
        app,
        rusa,
        channel,
        run(
            "t3",
            "cargo test booking",
            ToolStatus::Completed,
            "running 1 test\ntest booking::last_slot ... ok\n\ntest result: ok. 1 passed",
        ),
    );
    for chunk in [
        "Fixed. The booking check used `<` where it needed `<=`, so a tasting ",
        "ending exactly at closing time was refused.\n\n",
        "- Changed `fits` in `src/booking.rs`\n- `cargo test booking` passes now",
    ] {
        event(app, rusa, channel, SessionEvent::MessageChunk(chunk.into()));
    }
    event(app, rusa, channel, SessionEvent::Usage { used: 43_700, size: 1_000_000 });
    event(app, rusa, channel, SessionEvent::Tokens(Tokens { input: 18_400, output: 2_150, cached: 12_000 }));
    event(app, rusa, channel, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
}

/// What Rusa drew in a reply: three diagrams, maths in a line and on its own, prices that stay text,
/// and a diagram she got wrong, which shows as its code.
pub const DIAGRAMS_REPLY: &str = r#"Here is how a booking moves through the system.

```mermaid
flowchart LR
  A[Guest picks a slot] --> B{Slot free?}
  B -- yes --> C[Hold it 10 min]
  B -- no --> D[Offer the next one]
  C --> E[Pay deposit]
  E --> F[Confirmed]
```

The deposit step, between the page and the payment service:

```mermaid
sequenceDiagram
  participant Page
  participant Server
  participant Payments
  Page->>Server: hold(slot)
  Server-->>Page: held until 18:10
  Page->>Payments: charge(deposit)
  Payments-->>Server: paid
  Server-->>Page: confirmed
```

And the states a booking goes through:

```mermaid
stateDiagram-v2
  [*] --> Held
  Held --> Confirmed: deposit paid
  Held --> Released: 10 min pass
  Confirmed --> Cancelled: guest cancels
  Released --> [*]
  Cancelled --> [*]
```

With $n$ tastings a day of $m$ guests each, the cellar seats $n \cdot m$ people, and a slot is free when $t_{end} \le t_{close}$. Over a week the takings are

$$
R = \sum_{d=1}^{7} n_d \, m \, p
$$

The deposit is still $5 to $10 depending on the day.

```mermaid
flowchat LR
  A --> B
```
"#;

/// Rusa answers with diagrams and maths ([`DIAGRAMS_REPLY`]).
pub fn diagrams(app: &mut App) {
    let (rusa, _) = team_of_two(app);
    let channel = direct(app, rusa);
    app.open_channel(channel);
    event(app, rusa, channel, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    say(app, channel, "How does a booking go from picking a slot to confirmed? Draw it.");
    event(app, rusa, channel, SessionEvent::MessageChunk(DIAGRAMS_REPLY.into()));
    event(app, rusa, channel, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
}

/// Rusa's context compacted once, with its own compaction (the chat says so, and the About card
/// says when and how much), and compacting again now: the strip says so, and Compact now waits.
pub fn compaction(app: &mut App) {
    chat(app);
    let Some(channel) = app.selected else { return };
    let Some(rusa) = app.core.agents().first().map(|a| a.id) else { return };
    event(app, rusa, channel, SessionEvent::CanCompact);
    event(app, rusa, channel, SessionEvent::Usage { used: 182_000, size: 200_000 });
    compact(app, rusa, channel);
    event(app, rusa, channel, SessionEvent::Compacting);
    event(app, rusa, channel, SessionEvent::Compacted { before: Some(182_000), after: Some(24_000) });
    event(app, rusa, channel, SessionEvent::Usage { used: 24_000, size: 200_000 });
    event(app, rusa, channel, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
    compact(app, rusa, channel);
    event(app, rusa, channel, SessionEvent::Compacting);
}

fn compact(app: &mut App, agent: AgentId, channel: ChannelId) {
    if let Err(e) = app.core.execute(Command::CompactAgent { channel, agent, thread: None }) {
        panic!("preview compaction: {e}");
    }
}

/// You send Rusa a screenshot and a log: the picture shows as itself, the log as a chip.
pub fn files(app: &mut App) {
    chat(app);
    let Some(channel) = app.selected else { return };
    let attached = [
        ("booking-error.png", screenshot()),
        ("server.log", b"ERROR tasting refused: ends 18:00, cellar closes 18:00\n".to_vec()),
    ]
    .into_iter()
    .filter_map(|(name, bytes)| app.core.attach(name, &bytes).ok())
    .map(|a| a.id)
    .collect();
    let text = "Still failing after the update. Here's the page and the server log.".to_string();
    if let Err(e) = app.core.execute(Command::Send {
        channel,
        text,
        attachments: attached,
        reply_to: None,
        model: None,
        plan: false,
        thread: None,
    }) {
        panic!("preview message: {e}");
    }
}

/// A made-up screenshot: a booking card with an error banner, as PNG bytes.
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

/// Rusa is mid-turn and asks before running a command.
pub fn permission(app: &mut App) {
    chat(app);
    let Some(channel) = app.selected else { return };
    let rusa = AgentId(1);
    say(app, channel, "Run the whole test suite.");
    event(app, rusa, channel, SessionEvent::MessageChunk("I'll run all the tests.".into()));
    event(app, rusa, channel, tool("t4", "Run `cargo test`", "execute", ToolStatus::Pending, vec![]));
    event(
        app,
        rusa,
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
            tool_kind: None,
            paths: Vec::new(),
        }),
    );
}

/// In #harvest, Rusa fixes the bug and hands the review to Dato, who is on it.
pub fn team(app: &mut App) {
    let (rusa, dato) = team_of_two(app);
    let spec = ChannelSpec {
        name: "harvest".into(),
        topic: "Open the autumn bookings by Friday".into(),
        members: vec![rusa, dato],
        lead: None,
    };
    let Ok(Outcome::ChannelCreated(harvest)) = app.core.execute(Command::CreateChannel { spec }) else {
        panic!("preview channel")
    };
    app.open_channel(harvest);
    let folder = app.core.agent(rusa).map(|a| a.spec.folder.clone()).unwrap_or_default();

    event(app, rusa, harvest, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    event(app, dato, harvest, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    // How much of each plan is used, as Claude Code and Codex report it.
    let window = |label: &str, used_percent: f32| rtveli_core::model::UsageWindow {
        label: label.into(),
        used_percent,
        resets_at: None,
    };
    event(app, rusa, harvest, SessionEvent::PlanUsage(vec![window("5-hour", 62.0)]));
    event(app, dato, harvest, SessionEvent::PlanUsage(vec![window("5-hour", 18.0), window("Weekly", 41.0)]));
    say(app, harvest, "@Rusa the booking test fails. Fix it, then get Dato to review.");
    event(
        app,
        rusa,
        harvest,
        tool("t1", "Edit src/booking.rs", "edit", ToolStatus::Completed, vec![booking_fix(&folder)]),
    );
    event(app, rusa, harvest, tool("t2", "Run `cargo test booking`", "execute", ToolStatus::Completed, vec![]));
    event(app, rusa, harvest, tool("h1", "mcp__rtveli__handoff", "other", ToolStatus::Completed, vec![]));
    let handoff = MessageBody::Handoff {
        branch: None,
        to: AgentRef { id: dato, name: "Dato".into() },
        task:
            "Review the booking fix in `src/booking.rs` (`<` became `<=`). Run `cargo test` and reply with your verdict."
                .into(),
    };
    if let Err(e) = core(app).post_as(harvest, rusa, handoff) {
        panic!("preview handoff: {e}");
    }
    event(app, rusa, harvest, SessionEvent::MessageChunk("Fixed, and handed the review to Dato.".into()));
    event(app, rusa, harvest, SessionEvent::Tokens(Tokens { input: 24_800, output: 3_100, cached: 16_000 }));
    event(app, rusa, harvest, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
    event(app, dato, harvest, tool("r1", "Run `cargo test`", "execute", ToolStatus::InProgress, vec![]));
    if let Err(e) = core(app).post_as(harvest, dato, MessageBody::Agent { text: "On it.".into() }) {
        panic!("preview post: {e}");
    }
}

/// Editing an existing agent.
pub fn agent_editor(app: &mut App) {
    chat(app);
    app.edit_agent(AgentId(1));
}

/// Rusa with Full access, only owners may ask her (a server's choice): her About card says both.
pub fn agent_access_about(app: &mut App) {
    chat(app);
    let rusa = AgentId(1);
    let spec = app.core.agent(rusa).map(|a| AgentSpec {
        access: rtveli_core::model::Access::FullAccess,
        asked_by: rtveli_core::model::AskedBy::Owners,
        ..a.spec.clone()
    });
    if let Some(spec) = spec
        && let Err(e) = app.core.execute(Command::UpdateAgent { agent: rusa, spec })
    {
        panic!("preview access: {e}");
    }
}

/// Rusa's own chat, only owners may ask her. With `--connect` as a member of a server where she's
/// set so, the message box is off, saying why; here (and for owners) it's as always.
pub fn owners_only(app: &mut App) {
    if app.core.local().is_some() {
        agent_access_about(app);
    }
    let rusa = app.core.agents().iter().find(|a| a.name() == "Rusa").map(|a| a.id);
    if let Some(rusa) = rusa {
        app.open_agent(rusa);
    }
}

/// Editing Rusa with Full access chosen: What it may do, its line in the warning colour.
pub fn agent_access(app: &mut App) {
    agent_access_about(app);
    app.edit_agent(AgentId(1));
}

/// Editing Rusa, with the model picker open on Claude Code's models.
pub fn model_picker(app: &mut App) {
    chat(app);
    let rusa = AgentId(1);
    let channel = direct(app, rusa);
    let models = [("opus", "Claude Opus 5.5"), ("sonnet", "Claude Sonnet 5.5"), ("haiku", "Claude Haiku 5.5")]
        .map(|(id, name)| rtveli_core::model::ModelOption { id: id.into(), name: name.into() });
    event(app, rusa, channel, SessionEvent::Models(models.to_vec()));
    app.edit_agent(rusa);
    app.agent_editor.provider.model = rune::TextEdit::new("sonnet");
    app.set_effort(Some(rtveli_core::model::Effort::High));
    app.open_picker(crate::app::Which::Main);
}

/// Rusa's steps opened, with what each ran and printed, and a reply's actions under the pointer.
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

/// The chat with Transparency on: the window, the list and the details tinted over the desktop,
/// the chat lighter between them. Headless, nothing is behind the window, so the tints show as
/// they are.
pub fn see_through(app: &mut App) {
    chat(app);
    app.prefs.transparent = true;
}

/// The same in the light.
pub fn see_through_light(app: &mut App) {
    see_through(app);
    app.prefs.theme = crate::app::Theme::Light;
}

/// #harvest is led by Rusa: a message that mentions nobody goes to her, and her plan shows under
/// it, one task done and one under way.
pub fn plan(app: &mut App) {
    use rtveli_core::model::{TaskSpec, TaskStatus};
    let (rusa, dato) = team_of_two(app);
    let spec = ChannelSpec {
        name: "harvest".into(),
        topic: "Open the autumn bookings by Friday".into(),
        members: vec![rusa, dato],
        lead: Some(rusa),
    };
    let Ok(Outcome::ChannelCreated(harvest)) = app.core.execute(Command::CreateChannel { spec }) else {
        panic!("preview channel")
    };
    app.open_channel(harvest);
    // A preview session first, so the message doesn't start a real one.
    event(app, rusa, harvest, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    say(app, harvest, "Ship the booking fix today, reviewed.");
    let Some(asked) = app.core.messages(harvest).iter().rev().find(|m| m.body.text().is_some()).map(|m| m.id) else {
        return;
    };
    let reply = "Two parts: I'll fix the closing-time check, and Dato reviews it before it ships.";
    event(app, rusa, harvest, SessionEvent::MessageChunk(reply.into()));
    event(app, rusa, harvest, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
    let tasks = [
        ("Fix the closing-time check", "The last tasting is refused: `<` should be `<=`.", rusa, TaskStatus::Done),
        ("Review the booking fix", "Check the boundary and run cargo test booking.", dato, TaskStatus::Doing),
    ];
    for (title, notes, who, status) in tasks {
        let spec = TaskSpec {
            title: title.into(),
            notes: notes.into(),
            assignee: Some(who),
            channel: Some(harvest),
            source: None,
        };
        let Some(core) = app.core.local() else { return };
        let id = core.plan_task(&spec, asked).unwrap_or_else(|e| panic!("preview task: {e}"));
        if let Err(e) = app.core.execute(Command::MoveTask { task: id, status }) {
            panic!("preview task: {e}");
        }
    }
}

/// The plan under way: Rusa's part done, Dato at work on his, mid-step, and the strip above the
/// composer saying so.
pub fn at_work(app: &mut App) {
    plan(app);
    let (Some(harvest), Some(dato)) = (app.selected, app.core.agents().get(1).map(|a| a.id)) else { return };
    event(app, dato, harvest, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    say(app, harvest, "@Dato run the whole booking suite while you're at it.");
    event(app, dato, harvest, SessionEvent::MessageChunk("Reviewing the boundary first, then the suite.".into()));
    event(app, dato, harvest, tool("a1", "Run `cargo test booking`", "execute", ToolStatus::InProgress, vec![]));
}

/// Settings, with the team's providers, in a copy that updates itself.
pub fn settings(app: &mut App) {
    team(app);
    app.force_update_state(UpdateState::Idle);
    app.open_settings();
}

/// What a release's notes look like: long enough to scroll.
const NOTES: &str = "## Replies in threads\n\nReplies to a message can go in a **thread** of their own, beside the chat. \
Open one from a message's menu, or press `T` while it's highlighted.\n\n\
- Agents answer in the thread they were asked in.\n\
- A thread's unread replies show on its line in the chat.\n\
- Close a thread with `Esc`.\n\n\
## Workflow steps\n\n\
- A step can wait for a time of day, not just for a while.\n\
- Runs started from GitHub say which pull request started them.\n\n\
## Fixes\n\n\
- Long code blocks scroll sideways instead of wrapping.\n\
- The phone link works again after the computer sleeps.\n";

/// Settings → About with updating in `state`.
fn about(app: &mut App, state: UpdateState) {
    team(app);
    app.force_update_state(state);
    app.open_settings_tab(SettingsTab::About);
}

/// Settings → About after a look found nothing newer, three minutes ago.
pub fn about_up_to_date(app: &mut App) {
    let at = Timestamp(Timestamp::now().0 - 3 * 60_000);
    about(app, UpdateState::UpToDate { at });
}

/// Settings → About with 0.2.0 downloaded and ready, its notes below.
pub fn about_update_ready(app: &mut App) {
    about(app, UpdateState::Ready { version: "0.2.0".into(), notes: NOTES.into() });
}

/// Restart to update pressed while Dato works: About asks first.
pub fn about_update_busy(app: &mut App) {
    at_work(app);
    app.force_update_state(UpdateState::Ready { version: "0.2.0".into(), notes: NOTES.into() });
    app.restart_to_update();
}

/// Settings → About after a download that didn't match its checksum.
pub fn about_update_failed(app: &mut App) {
    let why = "The download didn't match the release's checksum, so it wasn't installed.";
    about(app, UpdateState::Failed(why.into()));
}

/// Restart to update pressed: 0.2.0 is checked again and put in place.
pub fn about_update_installing(app: &mut App) {
    about(app, UpdateState::Installing { version: "0.2.0".into() });
}

/// Restart to update found the download changed since it came: it says so, and offers to try
/// again.
pub fn about_update_install_failed(app: &mut App) {
    about(app, UpdateState::Ready { version: "0.2.0".into(), notes: NOTES.into() });
    app.force_install_error("The download didn't match the release's checksum, so it wasn't installed.");
}

/// Opened from the disk image: it asks to be moved to Applications first.
pub fn about_update_move(app: &mut App) {
    about(app, UpdateState::Stuck);
}

/// Settings → About in a build from source.
pub fn about_update_source(app: &mut App) {
    about(app, UpdateState::NotHere);
}

/// 0.2.0 is ready and nobody has said so yet: a dot on the rail's ?, and the help menu (shown
/// open here as well, with the dot it would clear) offers to restart.
pub fn update_notice(app: &mut App) {
    team(app);
    app.force_update_state(UpdateState::Ready { version: "0.2.0".into(), notes: NOTES.into() });
    app.help_menu = true;
}

/// Settings → General with the list of languages open under its field.
pub fn language_menu(app: &mut App) {
    settings(app);
    app.toggle_language_menu();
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
        let (lela, _) = core.invite("Lela", Role::Member).unwrap_or_else(|e| panic!("preview invite: {e}"));
        let spec = HookSpec { name: "GitHub issues".into(), assignee: None, channel: None, start: false };
        if let Ok(rtveli_core::Outcome::HookCreated { token, .. }) = core.execute(Command::CreateHook { spec }) {
            let issue = serde_json::json!({ "action": "opened", "issue": { "number": 41, "title": "Group bookings ignore the cellar's holidays", "body": "", "html_url": "https://github.com/acme/app/issues/41" } });
            let _ = core.hook_task(&token, &issue);
        }
        let _ = core.acting_as(Author::Person(lela.as_ref()), |core| core.invite("Keti", Role::Member));
    }
    app.open_settings_tab(crate::app::SettingsTab::Activity);
}

/// Usage after eleven weeks of the team's work: Dato's model priced and Rusa's not, a plan window
/// that says when it starts again, a monthly budget with room left, and Rusa waiting on her daily
/// one.
pub fn usage(app: &mut App) {
    team(app);
    let price = ModelPrice { model: "gpt-6-luna".into(), input: 1.25, output: 10.0, cached: Some(0.125) };
    if let Err(e) = app.core.execute(Command::SetPrice { price }) {
        panic!("preview price: {e}");
    }
    let (Some(rusa), Some(dato)) = (agent_named(app, "Rusa"), agent_named(app, "Dato")) else { return };
    let Some(harvest) = app.core.channels().iter().find(|c| c.name() == "harvest").map(|c| c.id) else { return };
    let day = 24 * 60 * 60 * 1000;
    let now = rtveli_core::model::Timestamp::now().0;
    for back in 0..76u64 {
        // A working rhythm, counted back from today: busier some days, quiet one in seven, and
        // lighter further back, so each period has more in it than the one before.
        let busy = [5, 9, 8, 6, 3, 1, 0][(back % 7) as usize] * if back < 30 { 4 } else { 3 };
        if busy == 0 {
            continue;
        }
        // A second before the same time of day, so a day that ends a period is always inside it.
        let at = rtveli_core::model::Timestamp(now - back as i64 * day - 1_000);
        let rusa_tokens = Tokens { input: busy * 8_400, output: busy * 1_100, cached: busy * 5_300 };
        let dato_tokens = Tokens { input: busy * 3_500, output: busy * 500, cached: busy * 1_900 };
        for (agent, tokens) in [(rusa, rusa_tokens), (dato, dato_tokens)] {
            if let Some(core) = app.core.local()
                && let Err(e) = core.record_spend_at(agent, harvest, tokens, at)
            {
                panic!("preview spend: {e}");
            }
        }
    }
    // Claude Code's five hours are most of the way gone, and say when they start again.
    let soon = rtveli_core::model::Timestamp(now + 2 * 60 * 60 * 1000 + 10 * 60 * 1000);
    let window = rtveli_core::model::UsageWindow { label: "5-hour".into(), used_percent: 84.0, resets_at: Some(soon) };
    event(app, rusa, harvest, SessionEvent::PlanUsage(vec![window]));
    // A monthly cap with room left, and Rusa's daily one reached: what she's asked next waits.
    let budgets = [
        rtveli_core::model::Budget { agent: None, limit: rtveli_core::model::Limit::Tokens(25_000_000) },
        rtveli_core::model::Budget { agent: Some(rusa), limit: rtveli_core::model::Limit::Tokens(200_000) },
    ];
    for budget in budgets {
        if let Err(e) = app.core.execute(Command::SetBudget { budget }) {
            panic!("preview budget: {e}");
        }
    }
    let chat = direct(app, rusa);
    say(app, chat, "Draft the note to the growers about the new booking dates.");
    app.open_usage();
}

/// Usage looking back a quarter, the chart counting money, and the budget form open on Rusa's.
pub fn usage_quarter(app: &mut App) {
    usage(app);
    app.set_usage_range(rtveli_core::model::UsageRange::Quarter);
    app.set_usage_measure(crate::app::Measure::Cost);
    app.edit_budget(agent_named(app, "Rusa"));
}

/// Usage before anything was spent: no plan has reported, no budgets, no models.
pub fn usage_empty(app: &mut App) {
    team_of_two(app);
    app.open_usage();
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
        app.people.name = rune::TextEdit::new("Gio");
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

/// Editing #harvest.
pub fn channel_editor(app: &mut App) {
    team(app);
    app.edit_channel();
}

/// The harvest notes workflow in #harvest, open in its form.
pub fn workflow(app: &mut App) {
    harvest_with_notes(app);
    if let Some(id) = app.core.workflows().first().map(|w| w.id) {
        app.edit_workflow(id);
    }
}

/// The harvest notes workflow with its first step selected, open in the panel.
pub fn workflow_selected(app: &mut App) {
    workflow(app);
    app.select_card(crate::app::Node::Step(0));
}

/// The harvest notes with an approval just added, which Undo would take back.
pub fn workflow_undo(app: &mut App) {
    workflow(app);
    app.workflow_editor.record();
    app.add_canvas_step(crate::app::StepType::Approve);
    app.workflow_editor.record();
}

/// A new workflow in #harvest, Blank chosen: Start and an empty slot for the first step.
pub fn workflow_new(app: &mut App) {
    team(app);
    app.new_workflow();
    app.start_blank();
}

/// A new workflow in #harvest, before anything is chosen: the start chooser on the canvas.
pub fn workflow_starter(app: &mut App) {
    team(app);
    app.new_workflow();
}

/// The Release template in #harvest: nobody there is called Developer or Reviewer, so the
/// Agents group asks for both; Rusa is picked for Developer by hand.
pub fn workflow_match(app: &mut App) {
    team(app);
    app.new_workflow();
    app.start_from_template("release");
    if let Some(rusa) = agent_named(app, "Rusa") {
        app.pick_slot_agent("Developer", rusa);
    }
}

/// A workflow of 40 steps in a chain, to see the canvas keep up.
pub fn workflow_many(app: &mut App) {
    let (harvest, rusa) = harvest_with_notes(app);
    let steps = (0..40)
        .map(|i| match i % 4 {
            3 => Step::approve(format!("Check part {} and say if it can go on.", i / 4 + 1)),
            _ => Step::ask(rusa, format!("Write part {} of the harvest notes in `notes.md`.", i + 1)),
        })
        .collect();
    let spec = WorkflowSpec {
        name: "Long harvest".into(),
        channel: harvest,
        trigger: None,
        steps,
        enabled: true,
        start_at: None,
    };
    let Ok(Outcome::WorkflowCreated(id)) = app.core.execute(Command::CreateWorkflow { spec }) else {
        panic!("preview workflow")
    };
    app.edit_workflow(id);
}

/// The demo's Release on its canvas: rejected, its approval goes back to Rusa's fix.
pub fn workflow_branch(app: &mut App) {
    let (workflow, ..) = release(app);
    app.edit_workflow(workflow);
}

/// Release with its second and third steps selected together, the panel offering what can be
/// done to both.
pub fn workflow_multi(app: &mut App) {
    workflow_branch(app);
    app.workflow_editor.set_cards(vec![crate::app::Node::Step(1), crate::app::Node::Step(2)]);
}

/// Release with a box being drawn with Shift over its second and third steps.
pub fn workflow_box(app: &mut App) {
    workflow_branch(app);
    app.workflow_editor.drag = Some(crate::app::CanvasDrag::Select { from: [200.0, 230.0], to: [560.0, 470.0] });
}

/// Release running: Rusa is at work on its first step.
pub fn workflow_running(app: &mut App) {
    let (workflow, harvest, rusa, dato) = release(app);
    event(app, rusa, harvest, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    event(app, dato, harvest, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    if let Err(e) = app.core.execute(Command::RunWorkflow { workflow, from_step: None }) {
        panic!("preview run: {e}");
    }
    app.edit_workflow(workflow);
}

/// Release waiting on its approval: Rusa fixed what failed, Dato reviewed, and it asks you.
pub fn workflow_waiting(app: &mut App) {
    workflow_running(app);
    let Some(harvest) = app.workflow_editor.channel else { return };
    for (name, reply) in [("Rusa", "Nothing was failing; the suite is green."), ("Dato", "The changes look right.")] {
        let Some(agent) = agent_named(app, name) else { return };
        turn(app, agent, harvest, reply);
    }
    app.poll();
    app.load_workflow_runs();
}

/// The harvest notes with two past runs, one that went through and one rejected at its
/// approval; the rejected one is picked, so the canvas marks where it ended.
pub fn workflow_past_run(app: &mut App) {
    let (harvest, rusa) = harvest_with_notes(app);
    let Some(workflow) = app.core.workflows().first().map(|w| w.id) else { return };
    event(app, rusa, harvest, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    for approve in [true, false] {
        if let Err(e) = app.core.execute(Command::RunWorkflow { workflow, from_step: None }) {
            panic!("preview run: {e}");
        }
        turn(app, rusa, harvest, "The notes are in `notes.md`.");
        let Some(run) = app.core.active_run(workflow).map(|r| r.id) else { panic!("preview run waits") };
        let note = (!approve).then(|| "Add the two open reviews.".to_string());
        if let Err(e) = app.core.execute(Command::AnswerApproval { run, step: None, approve, note }) {
            panic!("preview answer: {e}");
        }
        if approve {
            turn(app, rusa, harvest, "Committed, and posted the summary.");
        }
    }
    app.poll();
    app.edit_workflow(workflow);
    if let Some(run) = app.workflow_editor.runs.first().map(|r| r.id) {
        app.select_workflow_run(run);
    }
}

/// Release round its loop once: Rusa fixed, Dato reviewed, you rejected it with a note, and
/// back at Rusa's fix it goes again. Stops at the step after `turns` of its agents' turns.
fn release_loop(app: &mut App, turns: usize) -> rtveli_core::model::WorkflowId {
    workflow_running(app);
    let (Some(workflow), Some(harvest)) = (app.workflow_editor.workflow, app.workflow_editor.channel) else {
        panic!("preview Release")
    };
    let replies = [
        ("Rusa", "Nothing was failing; the suite is green."),
        ("Dato", "The changes look right."),
        ("Rusa", "Bumped the version in `Cargo.toml` too."),
        ("Dato", "Looks right now."),
        ("Rusa", "v3.1.0 is live."),
    ];
    for (n, (name, reply)) in replies.into_iter().take(turns).enumerate() {
        let Some(agent) = agent_named(app, name) else { panic!("preview team has {name}") };
        turn(app, agent, harvest, reply);
        // After each review, the approval: rejected the first time, approved the second.
        if n == 1 || n == 3 {
            let Some(run) = app.core.active_run(workflow).map(|r| r.id) else { panic!("preview run waits") };
            let approve = n == 3;
            let note = (!approve).then(|| "Bump the version first.".to_string());
            if let Err(e) = app.core.execute(Command::AnswerApproval { run, step: None, approve, note }) {
                panic!("preview answer: {e}");
            }
        }
    }
    app.poll();
    workflow
}

/// A past Release run that went round its loop once, picked: the canvas shows the way it went.
pub fn workflow_path(app: &mut App) {
    let workflow = release_loop(app, 5);
    app.edit_workflow(workflow);
    if let Some(run) = app.workflow_editor.runs.first().map(|r| r.id) {
        app.select_workflow_run(run);
    }
}

/// Release on its second time round: rejected once, Dato is reviewing again.
pub fn workflow_path_live(app: &mut App) {
    let workflow = release_loop(app, 3);
    app.edit_workflow(workflow);
}

/// Release, the demo's workflow in #harvest: Rusa fixes, Dato reviews, you approve (or it goes
/// back to Rusa), Rusa deploys. With its channel and its two agents.
fn release(app: &mut App) -> (rtveli_core::model::WorkflowId, ChannelId, AgentId, AgentId) {
    let (harvest, rusa) = harvest_with_notes(app);
    let Some(dato) = agent_named(app, "Dato") else { panic!("preview team has Dato") };
    let spec = WorkflowSpec {
        name: "Release".into(),
        channel: harvest,
        trigger: None,
        steps: vec![
            Step { id: StepId(1), ..Step::ask(rusa, "Fix anything failing before the release.") },
            Step { id: StepId(2), ..Step::ask(dato, "Review today's changes.") },
            Step {
                id: StepId(3),
                kind: StepKind::Approve { text: "Ship v3.1.0 to production?".into(), on_reject: Some(StepId(1)) },
                ..Step::approve("")
            },
            Step { id: StepId(4), ..Step::ask(rusa, "Deploy v3.1.0.") },
        ],
        enabled: true,
        start_at: None,
    };
    let Ok(Outcome::WorkflowCreated(id)) = app.core.execute(Command::CreateWorkflow { spec }) else {
        panic!("preview workflow")
    };
    (id, harvest, rusa, dato)
}

/// An agent says `reply` and ends its turn.
fn turn(app: &mut App, agent: AgentId, channel: ChannelId, reply: &str) {
    event(app, agent, channel, SessionEvent::MessageChunk(reply.into()));
    event(app, agent, channel, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
}

/// The harvest notes waited for approval, and were rejected with a note saying what to change.
pub fn approval_rejected(app: &mut App) {
    approval(app);
    let note = "Add the two open reviews, and say which one blocks the release.".to_string();
    if let Err(e) =
        app.core.execute(Command::AnswerApproval { run: RunId(1), step: None, approve: false, note: Some(note) })
    {
        panic!("preview rejection: {e}");
    }
    app.poll();
}

/// The harvest notes ran on schedule: Rusa wrote them, and it waits for the user's approval.
pub fn approval(app: &mut App) {
    let (harvest, rusa) = harvest_with_notes(app);
    let Some(workflow) = app.core.workflows().first().map(|w| w.id) else { return };
    event(app, rusa, harvest, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    if let Err(e) = app.core.execute(Command::RunWorkflow { workflow, from_step: None }) {
        panic!("preview run: {e}");
    }
    event(app, rusa, harvest, tool("w1", "Run `git log --since=1.week`", "execute", ToolStatus::Completed, vec![]));
    event(app, rusa, harvest, tool("w2", "Edit notes.md", "edit", ToolStatus::Completed, vec![]));
    let reply = "The notes are in `notes.md`: **12 commits**, the booking fix shipped, and two reviews are open.";
    event(app, rusa, harvest, SessionEvent::MessageChunk(reply.into()));
    event(app, rusa, harvest, SessionEvent::Tokens(Tokens { input: 24_800, output: 3_100, cached: 16_000 }));
    event(app, rusa, harvest, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
    app.open_channel(harvest);
}

fn harvest_with_notes(app: &mut App) -> (ChannelId, AgentId) {
    let (rusa, dato) = team_of_two(app);
    let spec = ChannelSpec {
        name: "harvest".into(),
        topic: "Open the autumn bookings by Friday".into(),
        members: vec![rusa, dato],
        lead: None,
    };
    let Ok(Outcome::ChannelCreated(harvest)) = app.core.execute(Command::CreateChannel { spec }) else {
        panic!("preview channel")
    };
    let spec = WorkflowSpec {
        name: "Harvest notes".into(),
        channel: harvest,
        trigger: Some(rtveli_core::model::Trigger::Schedule(Schedule {
            days: vec![Weekday::Monday],
            hour: 9,
            minute: 0,
        })),
        steps: vec![
            Step::ask(rusa, "Write this week's harvest notes in `notes.md`, from the git log and the channel."),
            Step::approve("Read `notes.md`. Publish the notes?"),
            Step::ask(rusa, "Commit `notes.md` and post a one-line summary."),
        ],
        enabled: true,
        start_at: None,
    };
    if let Err(e) = app.core.execute(Command::CreateWorkflow { spec }) {
        panic!("preview workflow: {e}");
    }
    (harvest, rusa)
}

fn team_of_two(app: &mut App) -> (AgentId, AgentId) {
    let rusa = add_agent(app, "Rusa", Provider::default(), "You fix failing tests. Explain the cause first.");
    // Rusa carries on with Codex when her Claude plan runs out.
    if let Some(agent) = app.core.agent(rusa) {
        let spec =
            AgentSpec { fallback: Some(Provider::Codex { model: Some("gpt-6-luna".into()) }), ..agent.spec.clone() };
        if let Err(e) = app.core.execute(Command::UpdateAgent { agent: rusa, spec }) {
            panic!("preview fallback: {e}");
        }
    }
    let dato = add_agent(
        app,
        "Dato",
        Provider::Codex { model: Some("gpt-6-luna".into()) },
        "You review changes before they ship.",
    );
    (rusa, dato)
}

fn add_agent(app: &mut App, name: &str, provider: Provider, instructions: &str) -> AgentId {
    // The demo team's looks, so previews match what people see.
    let look = match name {
        "Rusa" => Some(Look { shape: Shape::Triangle, color: Swatch::Sky }),
        "Dato" => Some(Look { shape: Shape::Square, color: Swatch::Orange }),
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
        plan_first: false,
        browser: false,
        browse: false,
        threads_at_once: AgentSpec::THREADS_AT_ONCE,
        compact_at: Some(AgentSpec::COMPACT_AT),
        ..AgentSpec::default()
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

fn booking_fix(folder: &std::path::Path) -> FileEdit {
    FileEdit::texts(
        folder.join("src/booking.rs").to_string_lossy(),
        Some("fn fits(&self, tasting: &Tasting) -> bool {\n    tasting.ends_at < self.closes_at\n}\n"),
        "fn fits(&self, tasting: &Tasting) -> bool {\n    tasting.ends_at <= self.closes_at\n}\n",
    )
}

fn option(id: &str, name: &str, kind: PermissionKind) -> PermissionOption {
    PermissionOption { id: id.into(), name: name.into(), kind }
}
