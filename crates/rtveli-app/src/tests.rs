//! The window driven through Rune's headless runtime: real layout, real presses.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_agents::test_support::fake_agent;
use rtveli_core::model::{AgentSpec, MessageBody, Provider};
use rtveli_core::{Command, Core, Outcome, Status};
use rune::{Env, Runtime, TextEdit};

use crate::app::{App, Pane};
use crate::{poll, scenes, ui};

const SIZE: (f32, f32) = (1040.0, 700.0);

fn runtime(app: App) -> Runtime<App> {
    let mut rt = Runtime::new(app, ui::view, SIZE, Env::new(true, 2.0));
    rt.poll = Some(poll);
    rt.frame(0.0);
    rt
}

fn preview(scene: fn(&mut App)) -> Runtime<App> {
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    scene(&mut app);
    runtime(app)
}

fn press(rt: &mut Runtime<App>, key: &str) {
    let Some((x, y)) = rt.find(key) else { panic!("no `{key}` on screen") };
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn assert_on_screen(rt: &Runtime<App>, keys: &[&str]) {
    for key in keys {
        assert!(rt.find(key).is_some(), "`{key}` is on screen");
    }
}

#[test]
fn every_scene_lays_out_its_parts() {
    assert_on_screen(&preview(scenes::welcome), &["sidebar", "new-agent", "editor", "editor-name", "editor-save"]);
    assert_on_screen(
        &preview(scenes::chat),
        &["agent-1", "agent-2", "chat-header", "usage", "messages", "diff-3-0", "send"],
    );
    assert_on_screen(&preview(scenes::permission), &["permission", "perm-allow", "perm-always", "perm-reject", "stop"]);
    assert_on_screen(&preview(scenes::editor), &["editor-name", "editor-provider", "editor-folder", "editor-delete"]);
}

#[test]
fn answering_a_permission_clears_the_card_and_notes_the_answer() {
    let mut rt = preview(scenes::permission);
    press(&mut rt, "perm-allow");
    let Some(ada) = rt.state.selected else { panic!("no agent selected") };
    assert!(rt.state.core.permission(ada).is_none());
    assert!(rt.find("permission").is_none());
    let last = rt.state.core.messages(ada).last().map(|m| m.body.clone());
    assert_eq!(last, Some(MessageBody::Notice { text: "Allow once: Run `cargo test`".into() }));
}

#[test]
fn the_form_creates_an_agent_and_selects_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut rt = preview(scenes::welcome);
    rt.state.editor.name = TextEdit::new("Grace");
    rt.state.editor.name_changed();
    assert!(rt.state.editor.folder.text.ends_with("Grace"), "the suggested folder follows the name");
    rt.state.set_folder(dir.path().join("grace"));
    press(&mut rt, "editor-save");

    assert_eq!(rt.state.pane, Pane::Chat);
    let grace = rt.state.selected_agent().map(|a| (a.name().to_string(), a.spec.provider.clone()));
    assert_eq!(grace, Some(("Grace".into(), Provider::ClaudeCode)));
    assert_on_screen(&rt, &["agent-1", "hint", "composer"]);
}

#[test]
fn the_form_shows_why_it_cannot_save() {
    let mut rt = preview(scenes::welcome);
    rt.state.editor.name = TextEdit::new("two words");
    press(&mut rt, "editor-save");
    assert_eq!(rt.state.pane, Pane::Editor);
    assert!(rt.state.editor.error.as_deref().is_some_and(|e| e.starts_with("Start the name with a letter")));
    assert_on_screen(&rt, &["editor-error"]);
}

#[test]
fn deleting_an_agent_asks_first() {
    let mut rt = preview(scenes::editor);
    press(&mut rt, "editor-delete");
    assert_eq!(rt.state.core.agents().len(), 2, "the first press only asks");
    press(&mut rt, "editor-confirm-delete");
    assert_eq!(rt.state.core.agents().len(), 1);
    assert_eq!(rt.state.selected_agent().map(|a| a.name()), Some("Linus"));
}

/// Poll and draw frames until `done`, as the window does when an agent wakes it.
fn pump(rt: &mut Runtime<App>, limit: Duration, done: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while start.elapsed() < limit {
        rt.frame(1.0 / 60.0);
        if done(&rt.state) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out; messages: {:?}", rt.state.selected.map(|id| rt.state.core.messages(id).to_vec()));
}

fn open(db: &Path) -> App {
    App::new(Core::open(db, Arc::new(|| {})).unwrap_or_else(|e| panic!("open: {e}")))
}

/// End to end through the window and a real agent process: type, press Send, watch the reply
/// stream in, then reopen the app and find the conversation still there.
///
/// Uses the fake agent. `RTVELI_E2E_AGENT=claude` uses Claude Code (needs a signed-in `claude`).
#[test]
fn a_message_streams_a_reply_and_the_conversation_survives_a_restart() {
    let claude = std::env::var("RTVELI_E2E_AGENT").as_deref() == Ok("claude");
    let (provider, prompt, expected, limit) = if claude {
        (Provider::ClaudeCode, "Reply with exactly: Rtveli M1 works.", "Rtveli M1 works", Duration::from_secs(180))
    } else {
        let command = format!("\"{}\"", fake_agent().display());
        (
            Provider::Custom { command },
            "hello from the window",
            "You said: hello from the window",
            Duration::from_secs(10),
        )
    };
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");

    let mut app = open(&db);
    let spec = AgentSpec { name: "Ada".into(), instructions: String::new(), provider, folder: dir.path().join("Ada") };
    let Ok(Outcome::AgentCreated(ada)) = app.core.execute(Command::CreateAgent { spec }) else { panic!("create") };
    app.select(ada);
    let mut rt = runtime(app);

    rt.state.composer = TextEdit::new(prompt);
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    press(&mut rt, "send");
    assert!(rt.state.core.status(ada).is_busy(), "not sent: {:?}", rt.state.error);
    assert!(rt.state.composer.text.is_empty(), "the composer clears on send");
    assert_on_screen(&rt, &["stop"]);

    pump(&mut rt, limit, |app| app.core.status(ada) == Status::Ready);
    let reply = |app: &App| {
        app.core.messages(ada).iter().find_map(|m| match &m.body {
            MessageBody::Agent { text } => Some(text.clone()),
            _ => None,
        })
    };
    assert!(reply(&rt.state).is_some_and(|r| r.contains(expected)), "reply: {:?}", reply(&rt.state));
    drop(rt);

    let reopened = runtime(open(&db));
    assert_eq!(reopened.state.selected, Some(ada), "the first agent is selected on start");
    assert_eq!(
        reopened.state.core.messages(ada).first().map(|m| m.body.clone()),
        Some(MessageBody::User { text: prompt.into() })
    );
    assert!(reply(&reopened.state).is_some_and(|r| r.contains(expected)));
    assert_on_screen(&reopened, &["message-1", "message-2"]);
}
