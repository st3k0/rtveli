//! What an agent may do and who may ask it, in the window: the agent form's What it may do and
//! Who may ask it, the About card's lines, and a member's message box for an agent only owners
//! may ask.

use rtveli_core::Command;
use rtveli_core::model::{Access, AgentId, AgentSpec, AskedBy, Provider};
use rune::{Runtime, TextEdit};

use super::{add_agent, connect, open, press, preview, runtime, set, text_of, visible};
use crate::app::App;
use crate::scenes;

/// Whether the element keyed `key` is on screen and can't be pressed or typed in now.
fn off(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting && !e.focusable)
}

fn named(app: &App, name: &str) -> AgentId {
    app.core.agents().iter().find(|a| a.name() == name).map(|a| a.id).unwrap_or_else(|| panic!("no {name}"))
}

/// Each preset, pressed and saved, is what the agent has; Full access says so in the warning
/// colour, and the line changes with the choice.
#[test]
fn the_agent_form_saves_each_access_preset() {
    let mut rt = preview(scenes::chat);
    let rusa = named(&rt.state, "Rusa");
    let mut colors = Vec::new();
    for (key, access) in [
        ("agent-access-workspace", Access::WorkspaceOnly),
        ("agent-access-full", Access::FullAccess),
        ("agent-access-ask", Access::AskFirst),
    ] {
        set(&mut rt, |app| app.edit_agent(rusa));
        press(&mut rt, key);
        // Colours ease to the new choice's.
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        let line = text_of(&rt, "agent-access-line").unwrap_or_default();
        let color =
            rt.elements().iter().find(|e| e.key.as_deref() == Some("agent-access-line")).and_then(|e| e.text_color);
        colors.push((access, color));
        match access {
            Access::AskFirst => assert!(line.starts_with("It asks you before changing files"), "{line}"),
            Access::WorkspaceOnly => assert!(line.starts_with("It reads and changes files in its folder"), "{line}"),
            Access::FullAccess => assert_eq!(
                line,
                "It does what it decides without asking: any command, any file. Deny rules still refuse."
            ),
        }
        assert!(visible(&rt, "agent-access-note"));
        press(&mut rt, "agent-save");
        assert_eq!(rt.state.core.agent(rusa).map(|a| a.spec.access), Some(access));
    }
    // Full access warns: its line is in another colour than the other two's.
    let [(_, workspace), (_, full), (_, ask)] = colors.as_slice() else { panic!("three presets") };
    assert!(workspace.is_some() && workspace == ask && full != ask, "{colors:?}");
}

/// A chat-only model has no tools to ask about: the control is off, saying why.
#[test]
fn chat_only_agents_have_no_access_choice() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&dir.path().join("rtveli.db"));
    let bot = add_agent(&mut app, "Nino", Provider::Ollama { model: "llama3".into() }, dir.path());
    app.edit_agent(bot);
    let rt = runtime(app);
    assert_eq!(text_of(&rt, "agent-access-line").as_deref(), Some("Chat-only models don't use tools."));
    assert!(off(&rt, "agent-access-full") && off(&rt, "agent-access-workspace"));
    assert!(rt.find("agent-access-note").is_none());
    assert!(rt.find("agent-asked-by").is_none(), "nor Who may ask it, on this computer");
}

/// Who may ask it: not on this computer, where everyone is the owner; on a server an owner
/// picks it, and saving keeps each choice.
#[test]
fn who_may_ask_shows_only_on_a_server_you_own() {
    let mut rt = preview(scenes::chat);
    set(&mut rt, |app| app.edit_agent(AgentId(1)));
    assert!(visible(&rt, "agent-access"));
    assert!(rt.find("agent-asked-by").is_none(), "hidden on this computer");

    let server = rtveli_server::test_support::demo_server();
    let mut owner = runtime(App::new(connect(&server, &server.owner)));
    let giorgi = named(&owner.state, "Giorgi");
    for (key, asked_by) in [("agent-asked-by-owners", AskedBy::Owners), ("agent-asked-by-everyone", AskedBy::Everyone)]
    {
        set(&mut owner, |app| app.edit_agent(giorgi));
        assert!(owner.find("agent-asked-by").is_some());
        press(&mut owner, key);
        press(&mut owner, "agent-save");
        assert_eq!(owner.state.core.agent(giorgi).map(|a| a.spec.asked_by), Some(asked_by));
    }
}

/// The About card names an access beyond Ask first, and says when only owners may ask it.
#[test]
fn the_about_card_says_what_it_may_do_and_who_may_ask() {
    let mut rt = preview(scenes::chat);
    let rusa = named(&rt.state, "Rusa");
    assert!(rt.find("about-access").is_none() && rt.find("about-asked-by").is_none(), "nothing for the defaults");
    let change = |rt: &mut Runtime<App>, access, asked_by| {
        let spec = rt.state.core.agent(rusa).map(|a| AgentSpec { access, asked_by, ..a.spec.clone() }).unwrap();
        set(rt, |app| {
            app.core.execute(Command::UpdateAgent { agent: rusa, spec }).unwrap();
        });
    };
    change(&mut rt, Access::WorkspaceOnly, AskedBy::Everyone);
    let words = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .filter(|e| e.path.contains("about-access") || e.key.as_deref() == Some("about-access"))
            .filter_map(|e| e.text.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(words(&rt), ["Access", "Workspace only"]);
    assert!(rt.find("about-asked-by").is_none());
    change(&mut rt, Access::FullAccess, AskedBy::Owners);
    assert_eq!(words(&rt), ["Access", "Full access"]);
    let said = rt.elements().iter().filter(|e| e.path.contains("about-asked-by")).find_map(|e| e.text.clone());
    assert_eq!(said.as_deref(), Some("Only owners may ask it"));
}

/// A member can't ask an agent only owners may ask: its own chat's box is off, saying so; in a
/// channel, Send is off while the message would go to it, and on for the others.
#[test]
fn members_cant_ask_an_owners_only_agent() {
    let server = rtveli_server::test_support::demo_server();
    let mut owner = runtime(App::new(connect(&server, &server.owner)));
    let giorgi = named(&owner.state, "Giorgi");
    let spec = owner.state.core.agent(giorgi).map(|a| AgentSpec { asked_by: AskedBy::Owners, ..a.spec.clone() });
    owner.state.core.execute(Command::UpdateAgent { agent: giorgi, spec: spec.unwrap() }).unwrap();
    let mut member = runtime(App::new(connect(&server, &server.member)));

    let chat = member.state.core.direct_channel(giorgi).unwrap();
    set(&mut member, |app| app.open_channel(chat));
    assert_eq!(text_of(&member, "route").as_deref(), Some("Only owners may ask Giorgi."));
    assert!(off(&member, "composer") && off(&member, "send"), "the box is off");
    assert!(member.find("attach").is_none());

    // The owner may still ask him.
    set(&mut owner, |app| app.open_channel(chat));
    assert_eq!(text_of(&owner, "route").as_deref(), Some("Goes to Giorgi."));

    let booking = member.state.core.channels().iter().find(|c| c.name() == "booking-app").map(|c| c.id).unwrap();
    set(&mut member, |app| {
        app.open_channel(booking);
        app.composer = TextEdit::new("@Giorgi why does the booking test fail?");
    });
    assert_eq!(text_of(&member, "route").as_deref(), Some("Only owners may ask Giorgi."));
    assert!(off(&member, "send"));
    set(&mut member, |app| app.composer = TextEdit::new("@Tamar please review the booking fix"));
    assert_ne!(text_of(&member, "route").as_deref(), Some("Only owners may ask Giorgi."));
    assert!(!off(&member, "send"), "other agents can still be asked");
    set(&mut member, |app| app.composer = TextEdit::new("@all what's left before the release?"));
    assert_eq!(text_of(&member, "route").as_deref(), Some("Only owners may ask Giorgi."), "@all includes him");
    set(&mut member, |app| {
        app.composer = TextEdit::new("@Giorgi look into the booking test");
        app.composer_thread = true;
    });
    assert_eq!(text_of(&member, "route").as_deref(), Some("Only owners may ask Giorgi."), "nor start his threads");
    assert!(off(&member, "send"));
    set(&mut member, |app| app.composer_thread = false);

    // Sent anyway (Return), the server refuses and says why where refusals show.
    set(&mut member, |app| {
        app.composer = TextEdit::new("@Giorgi fix it");
        app.submit();
    });
    super::pump(&mut member, std::time::Duration::from_secs(10), |app| app.hint.is_some());
    member.frame(1.0 / 60.0);
    assert_eq!(text_of(&member, "send-hint").as_deref(), Some("Only owners may ask Giorgi."));
}

/// Codex already edits and runs sandboxed commands in its folder by itself: Ask first says so, and
/// Workspace only says it's the same.
#[test]
fn the_access_lines_are_true_for_codex() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&dir.path().join("rtveli.db"));
    let codex = add_agent(&mut app, "Tamar", Provider::Codex { model: None }, dir.path());
    app.edit_agent(codex);
    let mut rt = runtime(app);
    let said = |rt: &Runtime<App>| text_of(rt, "agent-access-line").unwrap_or_default();
    assert_eq!(
        said(&rt),
        "Codex edits in its folder and runs sandboxed commands without asking; it asks before anything outside it."
    );
    press(&mut rt, "agent-access-workspace");
    assert_eq!(
        said(&rt),
        "Codex edits in its folder and runs sandboxed commands without asking; it asks before anything outside it \
         (the same as Ask first for Codex)."
    );
}

/// What an agent only owners may ask asks (a question, a plan, a permission) shows to members
/// without its answers, saying only owners may answer, and isn't in their Waiting on you; its
/// thread's box won't send; its queued turns can't be run now.
#[test]
fn members_see_an_owners_only_agents_asks_read_only() {
    use std::time::Duration;

    use rtveli_core::Need;
    use rtveli_core::Outcome;
    use rtveli_core::model::MessageBody;

    let server = rtveli_server::test_support::demo_server();
    let mut owner = runtime(App::new(connect(&server, &server.owner)));
    let giorgi = named(&owner.state, "Giorgi");
    let spec = owner.state.core.agent(giorgi).map(|a| AgentSpec {
        provider: super::fake(),
        asked_by: AskedBy::Owners,
        ..a.spec.clone()
    });
    let core = &mut owner.state.core;
    core.execute(Command::UpdateAgent { agent: giorgi, spec: spec.unwrap() }).unwrap();
    let chat = core.direct_channel(giorgi).unwrap();
    let channel = |name: &str| core.channels().iter().find(|c| c.name() == name).map(|c| c.id).unwrap();
    let (booking, docs_chat) = (channel("booking-app"), channel("docs"));
    core.execute(Command::send(chat, r#"mcp ask_person {"question": "Ship on Friday?", "options": ["Yes", "No"]}"#))
        .unwrap();
    let plan = r#"@Giorgi
mcp propose_plan {"summary": "Fix the booking check", "steps": ["Read booking.rs"]}"#;
    let planning = Command::Send {
        channel: booking,
        text: plan.into(),
        attachments: Vec::new(),
        reply_to: None,
        model: None,
        plan: true,
        thread: None,
    };
    core.execute(planning).unwrap();
    core.execute(Command::send(docs_chat, "@Giorgi run the permission check")).unwrap();
    let start = Command::StartThread {
        channel: chat,
        parent: None,
        agent: Some(giorgi),
        text: "[hold] on the side".into(),
        attachments: Vec::new(),
    };
    let Ok(Outcome::ThreadStarted(thread)) = core.execute(start) else { panic!("a thread") };

    let mut member = runtime(App::new(connect(&server, &server.member)));
    let find = |app: &App, channel, question: bool| {
        app.core.messages(channel).iter().find_map(|m| match &m.body {
            MessageBody::Question { .. } if question => Some(m.id),
            // Giorgi's: #booking-app already holds a plan of Nino's.
            MessageBody::Plan { .. } if !question && m.author.agent() == Some(giorgi) => Some(m.id),
            _ => None,
        })
    };
    set(&mut member, |app| app.open_channel(chat));
    super::pump(&mut member, Duration::from_secs(20), |app| find(app, chat, true).is_some());
    member.frame(1.0 / 60.0);
    let asked = find(&member.state, chat, true).unwrap();
    assert_eq!(
        text_of(&member, &format!("question-{}-owners-only", asked.0)).as_deref(),
        Some("Only owners may answer Giorgi.")
    );
    assert!(member.find(&format!("question-{}-answer", asked.0)).is_none());

    set(&mut member, |app| app.open_channel(booking));
    super::pump(&mut member, Duration::from_secs(20), |app| find(app, booking, false).is_some());
    member.frame(1.0 / 60.0);
    let planned = find(&member.state, booking, false).unwrap();
    assert!(visible(&member, &format!("plan-{}-owners-only", planned.0)));
    assert!(member.find(&format!("plan-{}-approve", planned.0)).is_none());

    set(&mut member, |app| app.open_channel(docs_chat));
    let asking =
        |app: &App| app.core.needs().iter().any(|n| matches!(n, Need::Permission { agent, .. } if *agent == giorgi));
    super::pump(&mut member, Duration::from_secs(20), asking);
    member.frame(1.0 / 60.0);
    assert!(visible(&member, &format!("perm-{}-owners-only", giorgi.0)));
    assert!(member.find(&format!("permission-buttons-{}", giorgi.0)).is_none());

    // None of it waits on the member; all of it on the owner.
    let cards = [
        format!("need-question-{}", asked.0),
        format!("need-plan-{}", planned.0),
        format!("need-permission-{}-{}", docs_chat.0, giorgi.0),
    ];
    set(&mut member, App::open_needs);
    for card in &cards {
        assert!(member.find(card).is_none(), "{card} isn't the member's");
    }
    set(&mut owner, App::open_needs);
    // The demo's own plan and question wait on the owner too, so wait for these three.
    let mine = |n: &Need| match n {
        Need::Permission { agent, .. } => *agent == giorgi,
        Need::Question { message, .. } => *message == asked,
        Need::Plan { message, .. } => *message == planned,
        _ => false,
    };
    super::pump(&mut owner, Duration::from_secs(20), |app| app.core.needs().iter().filter(|n| mine(n)).count() == 3);
    owner.frame(1.0 / 60.0);
    for card in &cards {
        assert!(owner.find(card).is_some(), "{card} is the owner's");
    }

    // Her thread: the member can't write to it, nor ask on the side.
    set(&mut member, |app| {
        app.open_channel(chat);
        app.show_thread(thread);
        app.thread.composer = TextEdit::new("anything new?");
    });
    super::pump(&mut member, Duration::from_secs(10), |app| app.thread_info().is_some());
    member.frame(1.0 / 60.0);
    assert_eq!(text_of(&member, "thread-hint").as_deref(), Some("Only owners may ask Giorgi."));
    assert!(off(&member, "thread-send"));
    assert!(member.find("thread-aside").is_none());
}
