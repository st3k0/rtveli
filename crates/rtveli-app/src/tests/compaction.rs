//! Compacting an agent's context in the window: the agent form's Compact its context, Compact now
//! in the agent's menu and its About card, and what the strip and the card say meanwhile and
//! after.

use std::time::Duration;

use rtveli_agents::test_support::fake_agent;
use rtveli_core::model::{AgentId, AgentSpec, ChannelId, MessageBody, Provider};
use rtveli_core::{Command, Outcome};
use rune::Runtime;

use super::{add_agent, connect, open, press, preview, pump, right_click, runtime, set, text_of, visible, words};
use crate::app::App;
use crate::scenes;

/// The fake agent with `flags`: `--compacts` runs `/compact` as Claude Code does,
/// `--compact-holds` until it's stopped.
fn fake_with(flags: &str) -> Provider {
    Provider::Custom { command: format!("\"{}\" {flags}", fake_agent().display()) }
}

/// Rusa's direct chat, open in a wide window, after one turn that left 150k of 200k tokens of
/// context in use.
fn rusa_with_context(flags: &str) -> (tempfile::TempDir, Runtime<App>, AgentId, ChannelId) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&dir.path().join("rtveli.db"));
    let rusa = add_agent(&mut app, "Rusa", fake_with(flags), dir.path());
    app.open_agent(rusa);
    let channel = app.selected.unwrap_or_else(|| panic!("no chat"));
    let mut rt = runtime(app);
    rt.state.core.execute(Command::send(channel, "hi [context 150000/200000]")).unwrap();
    pump(&mut rt, Duration::from_secs(10), |app| {
        app.core.usage(rusa, channel).is_some_and(|u| u.used == 150_000) && !app.core.any_busy()
    });
    rt.frame(1.0 / 60.0);
    (dir, rt, rusa, channel)
}

fn help_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.help)
}

fn noticed(app: &App, channel: ChannelId, words: &str) -> bool {
    app.core.messages(channel).iter().any(|m| matches!(&m.body, MessageBody::Notice { text } if text.contains(words)))
}

/// Compact its context: When it's 80% full by default, stepping by 5 between 10 and 95, and
/// Never by itself; both save, and the form shows what was saved.
#[test]
fn the_agent_form_saves_when_it_compacts_and_never() {
    let mut rt = preview(scenes::agent_editor);
    press(&mut rt, "agent-more");
    assert_eq!(words(&rt, "agent-compact-at").as_deref(), Some("When it's 80% full"));
    press(&mut rt, "agent-compact-at-more");
    press(&mut rt, "agent-compact-at-more");
    assert_eq!(words(&rt, "agent-compact-at").as_deref(), Some("When it's 90% full"));
    for _ in 0..3 {
        press(&mut rt, "agent-compact-at-more");
    }
    assert_eq!(rt.state.agent_editor.compact_at, 95, "it stops at 95");
    press(&mut rt, "agent-save");
    let rusa = AgentId(1);
    let saved = |rt: &Runtime<App>| rt.state.core.agent(rusa).and_then(|a| a.spec.compact_at);
    assert_eq!(saved(&rt), Some(95));

    set(&mut rt, |app| app.edit_agent(rusa));
    if !visible(&rt, "agent-compact-never") {
        press(&mut rt, "agent-more");
    }
    for _ in 0..20 {
        press(&mut rt, "agent-compact-at-less");
    }
    assert_eq!(rt.state.agent_editor.compact_at, 10, "it stops at 10");
    press(&mut rt, "agent-compact-never");
    assert!(rt.state.agent_editor.compact_never);
    press(&mut rt, "agent-save");
    assert_eq!(saved(&rt), None, "never by itself");

    set(&mut rt, |app| app.edit_agent(rusa));
    assert!(rt.state.agent_editor.compact_never, "the form shows Never");
    assert_eq!(rt.state.agent_editor.compact_at, AgentSpec::COMPACT_AT, "and the default to go back to");
}

/// Compact now in the agent's menu: it compacts the open chat's session, the strip and the
/// details say Compacting its context meanwhile, and Compact now waits until it's done.
#[test]
fn compact_now_in_the_menu_shows_compacting() {
    let (_dir, mut rt, rusa, channel) = rusa_with_context("--compact-holds");
    let row = format!("agent-{}", rusa.0);
    right_click(&mut rt, &row);
    press(&mut rt, "menu-compact");
    assert!(rt.state.menu.is_none(), "the menu closes");
    pump(&mut rt, Duration::from_secs(10), |app| app.core.compacting(rusa, channel));
    rt.frame(1.0 / 60.0);
    let strip = words(&rt, &format!("team-{}", rusa.0)).unwrap_or_default();
    assert!(strip.ends_with("Compacting its context"), "{strip}");
    assert!(visible(&rt, "details-now"));
    assert_eq!(help_of(&rt, "about-compact").as_deref(), Some("Rusa is already compacting its context."));
    right_click(&mut rt, &row);
    press(&mut rt, "menu-compact");
    assert!(rt.state.error.is_none(), "off while it compacts: nothing was asked");
    set(&mut rt, App::close_menu);

    rt.state.core.execute(Command::StopAll).unwrap();
    pump(&mut rt, Duration::from_secs(10), |app| !app.core.compacting(rusa, channel) && !app.core.any_busy());
    assert!(noticed(&rt.state, channel, "stopped compacting its context"));
}

/// Compact now in the About card: once it's done, the card says when and how much, and the chat
/// has the line saying so.
#[test]
fn compact_now_in_about_shows_the_result() {
    let (_dir, mut rt, rusa, channel) = rusa_with_context("--compacts");
    assert_eq!(text_of(&rt, "about-compact-at").as_deref(), Some("Compacts by itself at 80% full"));
    assert!(rt.find("about-compacted").is_none(), "not compacted yet");
    press(&mut rt, "about-compact");
    pump(&mut rt, Duration::from_secs(10), |app| app.core.compacted(rusa, channel).is_some() && !app.core.any_busy());
    rt.frame(1.0 / 60.0);
    assert_eq!(text_of(&rt, "about-compacted").as_deref(), Some("Compacted just now: 150k \u{2192} 19k"));
    assert!(noticed(&rt.state, channel, "Rusa compacted its context: 150k \u{2192} 19k tokens."));
    assert_eq!(rt.state.core.usage(rusa, channel).map(|u| u.used), Some(18_750));
}

/// While the agent works, Compact now is off in the card and the menu, saying why.
#[test]
fn compact_now_waits_while_the_agent_works() {
    let (_dir, mut rt, rusa, channel) = rusa_with_context("--compacts");
    // Sent through `set`, as a press would be: the turn starting is a change the window has to
    // draw, and no poll reports it when it starts before the agent says anything.
    set(&mut rt, |app| {
        app.core.execute(Command::send(channel, "[hold] keep going")).unwrap();
    });
    // Working, not just Starting: the turn is held, so this stays true while the card is read.
    pump(&mut rt, Duration::from_secs(10), |app| app.core.status(rusa, channel) == rtveli_core::Status::Working);
    let session = rt.state.compact_session(rusa);
    assert_eq!(
        help_of(&rt, "about-compact").as_deref(),
        Some("Rusa is working. It can compact once its turn is over."),
        "{session:?}"
    );
    press(&mut rt, "about-compact");
    right_click(&mut rt, &format!("agent-{}", rusa.0));
    press(&mut rt, "menu-compact");
    set(&mut rt, App::close_menu);
    rt.state.core.execute(Command::StopAll).unwrap();
    pump(&mut rt, Duration::from_secs(10), |app| !app.core.any_busy());
    rt.frame(1.0 / 60.0);
    // Both presses were on disabled controls, so nothing was posted: no compaction can be on its way.
    assert!(rt.state.core.compacted(rusa, channel).is_none(), "neither press asked for it");
    assert!(!rt.state.core.compacting(rusa, channel));
}

/// With a thread open beside the chat, Compact now in the agent's menu compacts the thread's
/// session, not the chat's.
#[test]
fn compact_now_with_a_thread_open_compacts_the_thread() {
    let (_dir, mut rt, rusa, channel) = rusa_with_context("--compacts");
    let start = Command::StartThread {
        channel,
        parent: None,
        agent: Some(rusa),
        text: "look into the export [context 120000/200000]".into(),
        attachments: Vec::new(),
    };
    let Ok(Outcome::ThreadStarted(thread)) = rt.state.core.execute(start) else { panic!("a thread") };
    let session = |app: &App| app.core.thread(thread).and_then(|t| t.sessions.into_iter().find(|s| s.agent == rusa));
    pump(&mut rt, Duration::from_secs(10), |app| {
        session(app).is_some_and(|s| s.usage.is_some_and(|u| u.used == 120_000)) && !app.core.any_busy()
    });
    set(&mut rt, |app| app.show_thread(thread));
    right_click(&mut rt, &format!("agent-{}", rusa.0));
    press(&mut rt, "menu-compact");
    pump(&mut rt, Duration::from_secs(10), |app| {
        session(app).is_some_and(|s| s.compacted.is_some()) && !app.core.any_busy()
    });
    assert_eq!(session(&rt.state).and_then(|s| s.compacted).and_then(|c| c.before), Some(120_000));
    assert!(rt.state.core.compacted(rusa, channel).is_none(), "the chat's session is as it was");
}

/// On a server, members don't get Compact now: neither in the About card nor in the menu.
#[test]
fn members_get_no_compact_now() {
    let server = rtveli_server::test_support::demo_server();
    let mut owner = runtime(App::new(connect(&server, &server.owner)));
    let mut member = runtime(App::new(connect(&server, &server.member)));
    let giorgi = owner.state.core.agents().iter().find(|a| a.name() == "Giorgi").map(|a| a.id).unwrap();
    let spec = owner.state.core.agent(giorgi).map(|a| AgentSpec { provider: fake_with(""), ..a.spec.clone() });
    owner.state.core.execute(Command::UpdateAgent { agent: giorgi, spec: spec.unwrap() }).unwrap();
    let chat = owner.state.core.direct_channel(giorgi).unwrap();
    owner.state.core.execute(Command::send(chat, "hi [context 150000/200000]")).unwrap();
    let used = |app: &App| app.core.usage(giorgi, chat).is_some_and(|u| u.used == 150_000) && !app.core.any_busy();
    owner.state.open_channel(chat);
    pump(&mut owner, Duration::from_secs(30), used);
    member.state.open_channel(chat);
    pump(&mut member, Duration::from_secs(30), used);
    owner.frame(1.0 / 60.0);
    member.frame(1.0 / 60.0);

    assert!(visible(&owner, "about-compact"), "the owner has it");
    assert!(visible(&member, "usage"), "the member sees the context");
    assert!(member.find("about-compact").is_none(), "but not Compact now");
    right_click(&mut member, &format!("agent-{}", giorgi.0));
    assert!(member.state.menu.is_some());
    assert!(member.find("menu-compact").is_none());
}

/// A provider that never says how big its context window is: the About card says Rtveli won't
/// compact it by itself, and Compact now is still there.
#[test]
fn the_about_card_says_why_it_wont_compact_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&dir.path().join("rtveli.db"));
    let rusa = add_agent(&mut app, "Rusa", fake_with(""), dir.path());
    app.open_agent(rusa);
    let channel = app.selected.unwrap_or_else(|| panic!("no chat"));
    let mut rt = runtime(app);
    assert!(rt.find("about-compact-off").is_none());
    rt.state.core.execute(Command::send(channel, "hi")).unwrap();
    pump(&mut rt, Duration::from_secs(10), |app| app.core.compact_off(rusa).is_some() && !app.core.any_busy());
    rt.frame(1.0 / 60.0);
    let off = text_of(&rt, "about-compact-off").unwrap_or_default();
    assert!(off.starts_with("Rusa's provider doesn't say how big its context window is"), "{off}");
    assert!(rt.find("about-compact-at").is_none(), "in place of a threshold that doesn't hold");
    assert!(visible(&rt, "about-compact"), "it can still be compacted by hand");
}

/// Never compacting by itself, on a provider that reports no usage: the card still offers
/// Compact now once there's a session, and says it never compacts by itself.
#[test]
fn compact_now_shows_without_usage_reported() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&dir.path().join("rtveli.db"));
    let rusa = add_agent(&mut app, "Rusa", fake_with(""), dir.path());
    let spec = app.core.agent(rusa).map(|a| AgentSpec { compact_at: None, ..a.spec.clone() }).unwrap();
    app.core.execute(Command::UpdateAgent { agent: rusa, spec }).unwrap();
    app.open_agent(rusa);
    let channel = app.selected.unwrap_or_else(|| panic!("no chat"));
    let mut rt = runtime(app);
    assert!(rt.find("about-compact").is_none(), "no session yet");
    rt.state.core.execute(Command::send(channel, "hi")).unwrap();
    pump(&mut rt, Duration::from_secs(10), |app| {
        app.core.status(rusa, channel) == rtveli_core::Status::Ready && !app.core.any_busy()
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.core.usage(rusa, channel).is_none(), "no usage reported");
    assert!(visible(&rt, "about-compact"));
    assert_eq!(text_of(&rt, "about-compact-at").as_deref(), Some("Never compacts by itself"));
    assert!(rt.find("about-compact-off").is_none(), "nothing to explain: it isn't asked to");
}
