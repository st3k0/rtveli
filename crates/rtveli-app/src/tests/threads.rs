//! Threads in the window: starting one from a message or from the message box, the pane beside
//! the chat (or in its place, in a narrow window), the strip's rows for them, their reports,
//! and managing them.

use std::sync::Arc;
use std::time::Duration;

use rtveli_core::model::{AgentId, ChannelId, MessageBody, ThreadId, ThreadState};
use rtveli_core::{Command, Core, Need, Outcome};
use rune::{Env, Runtime, TextEdit};

use super::{FakePages, add_agent, assert_on_screen, fake, key, open, press, pump, runtime, set, text_of, visible};
use crate::app::App;
use crate::{poll, scenes, ui};

/// A direct chat with Rusa, the fake agent, open in a wide window.
fn with_rusa() -> (tempfile::TempDir, Runtime<App>, AgentId, ChannelId) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&dir.path().join("rtveli.db"));
    let rusa = add_agent(&mut app, "Rusa", fake(), dir.path());
    app.open_agent(rusa);
    let channel = app.selected.unwrap_or_else(|| panic!("no chat"));
    (dir, runtime(app), rusa, channel)
}

fn state(rt: &Runtime<App>, thread: ThreadId) -> Option<ThreadState> {
    rt.state.core.thread(thread).map(|t| t.state)
}

fn said(app: &App, channel: ChannelId, words: &str) -> bool {
    app.core.messages(channel).iter().any(|m| matches!(&m.body, MessageBody::Agent { text } if text.contains(words)))
}

fn stop_everything(rt: &mut Runtime<App>) {
    rt.state.core.execute(Command::StopAll).unwrap();
    pump(rt, Duration::from_secs(10), |app| !app.core.any_busy());
}

/// Reply in thread on a message opens the pane; what's written there starts the thread, which
/// works while the main chat takes a message and answers it. Stop in the pane stops only it.
#[test]
fn reply_in_thread_starts_a_thread_and_the_chat_stays_free() {
    let (_dir, mut rt, rusa, channel) = with_rusa();
    rt.state.core.execute(Command::send(channel, "hi")).unwrap();
    pump(&mut rt, Duration::from_secs(10), |app| said(app, channel, "You said: hi") && !app.core.any_busy());
    let hi = rt.state.core.messages(channel)[0].id;

    set(&mut rt, |app| app.hovered = Some(hi));
    press(&mut rt, &format!("thread-{}", hi.0));
    assert_on_screen(&rt, &["thread-pane", "thread-composer", "thread-parent", "thread-close"]);
    assert!(rt.state.core.threads(channel).is_empty(), "nothing starts until something is written");

    set(&mut rt, |app| app.thread.composer = TextEdit::new("[hold] look into the export"));
    press(&mut rt, "thread-send");
    let thread = rt.state.open_thread().unwrap_or_else(|| panic!("the pane shows the new thread"));
    let info = rt.state.core.thread(thread).unwrap();
    assert_eq!((info.thread.parent, info.thread.agent), (hi, rusa));
    pump(&mut rt, Duration::from_secs(10), |app| {
        app.core.thread(thread).is_some_and(|t| t.state == ThreadState::Working)
    });
    rt.frame(1.0 / 60.0);
    assert_on_screen(&rt, &["thread-stop", "thread-steer", &format!("thread-line-{}", thread.0)]);

    // The main chat takes a message and answers while the thread works.
    set(&mut rt, |app| app.composer = TextEdit::new("status?"));
    press(&mut rt, "send");
    pump(&mut rt, Duration::from_secs(10), |app| said(app, channel, "You said: status?"));
    assert_eq!(state(&rt, thread), Some(ThreadState::Working), "the thread works on");

    press(&mut rt, "thread-stop");
    pump(&mut rt, Duration::from_secs(10), |app| !app.core.any_busy());
    assert_eq!(state(&rt, thread), Some(ThreadState::Stopped));
}

/// In a thread on the message box, and ⇧⌘Return: the message goes in the chat as the start of a
/// thread with its one agent, and the pane opens on it.
#[test]
fn the_message_box_starts_a_thread() {
    let (_dir, mut rt, rusa, channel) = with_rusa();
    set(&mut rt, |app| app.composer = TextEdit::new("[hold] fix the export"));
    press(&mut rt, "composer-thread");
    assert!(
        text_of(&rt, "route").is_some_and(|t| t.contains("Starts a thread with Rusa")),
        "{:?}",
        text_of(&rt, "route")
    );
    press(&mut rt, "send");
    let first = rt.state.open_thread().unwrap_or_else(|| panic!("the pane opens on the thread"));
    let parent =
        rt.state.core.messages(channel).iter().find(|m| m.body.text() == Some("[hold] fix the export")).map(|m| m.id);
    assert_eq!(rt.state.core.thread(first).map(|t| (t.thread.parent, t.thread.agent)), Some((parent.unwrap(), rusa)));
    assert!(!rt.state.composer_thread && rt.state.composer.text.is_empty(), "the chip turns off and the box clears");

    press(&mut rt, "thread-close");
    set(&mut rt, |app| app.composer = TextEdit::new("[hold] and the docs"));
    press(&mut rt, "composer");
    rt.key(rune::KeyEvent {
        key: rune::Key::Enter,
        mods: rune::Mods { cmd: true, shift: true, ..rune::Mods::default() },
    });
    rt.frame(1.0 / 60.0);
    let second = rt.state.open_thread().unwrap_or_else(|| panic!("⇧⌘Return opens its thread"));
    assert_ne!(first, second);
    // Rusa has no branch of its own: one thread at a time, the other waits its turn.
    pump(&mut rt, Duration::from_secs(10), |app| {
        app.core.thread(second).is_some_and(|t| t.state == ThreadState::Waiting)
    });
    stop_everything(&mut rt);
}

/// The strip gives an agent's threads rows under its own, each with × that stops only it.
#[test]
fn the_strip_lists_threads_under_their_agent_and_stops_one() {
    let (_dir, mut rt, rusa, channel) = with_rusa();
    rt.state.core.execute(Command::send(channel, "[hold] the main work")).unwrap();
    let side = Command::StartThread {
        channel,
        parent: None,
        agent: Some(rusa),
        text: "[hold] on the side".into(),
        attachments: Vec::new(),
    };
    let Ok(Outcome::ThreadStarted(thread)) = rt.state.core.execute(side) else { panic!("a thread") };
    pump(&mut rt, Duration::from_secs(10), |app| {
        app.core.status(rusa, channel).is_busy()
            && app.core.thread(thread).is_some_and(|t| t.state == ThreadState::Working)
    });
    rt.frame(1.0 / 60.0);
    let row = format!("team-{}-thread-{}", rusa.0, thread.0);
    assert_on_screen(&rt, &[&format!("team-{}", rusa.0), &row, "team-stop"]);
    assert!(text_of(&rt, &format!("{row}-title")).is_some_and(|t| t.contains("on the side")));

    press(&mut rt, &format!("{row}-stop"));
    pump(&mut rt, Duration::from_secs(10), |app| {
        app.core.thread(thread).is_some_and(|t| t.state == ThreadState::Stopped)
    });
    assert!(rt.state.core.status(rusa, channel).is_busy(), "the main chat's work goes on");
    rt.frame(1.0 / 60.0);
    assert!(rt.find(&row).is_none(), "a stopped thread leaves the strip");
    stop_everything(&mut rt);
}

/// Reports one after another fold into one card, each with Open thread.
#[test]
fn reports_in_a_row_fold_into_one_card() {
    let mut rt = super::preview(scenes::threads);
    let channel = rt.state.selected.unwrap();
    let reports: Vec<_> = rt
        .state
        .core
        .messages(channel)
        .iter()
        .filter_map(|m| match &m.body {
            MessageBody::ThreadReport { thread, .. } => Some((m.id, *thread)),
            _ => None,
        })
        .collect();
    assert_eq!(reports.len(), 2);
    let card = format!("thread-reports-{}", reports[0].0.0);
    assert_on_screen(&rt, &[&card, &format!("thread-report-{}", reports[1].0.0)]);
    assert!(rt.find(&format!("thread-reports-{}", reports[1].0.0)).is_none(), "one card, not two");
    press(&mut rt, &format!("thread-report-{}", reports[0].0.0));
    assert_eq!(rt.state.open_thread(), Some(reports[0].1));
}

/// A finished thread is renamed in place, archived (it leaves the chat for the details'
/// Archived), restored, and deleted after a second press.
#[test]
fn a_thread_is_renamed_archived_restored_and_deleted() {
    let mut rt = super::preview(scenes::threads);
    let channel = rt.state.selected.unwrap();
    let thread = rt.state.core.threads(channel)[0].thread.id;
    press(&mut rt, &format!("details-thread-{}", thread.0));
    assert_eq!(rt.state.open_thread(), Some(thread));

    press(&mut rt, "thread-title");
    assert_on_screen(&rt, &["thread-title-field"]);
    set(&mut rt, |app| app.thread.renaming = Some(TextEdit::new("Quote CSV fields")));
    press(&mut rt, "thread-title-field");
    key(&mut rt, rune::Key::Enter, false);
    assert_eq!(rt.state.core.thread(thread).map(|t| t.thread.title), Some("Quote CSV fields".to_string()));

    press(&mut rt, "thread-menu");
    press(&mut rt, "thread-menu-archive");
    assert!(rt.state.core.thread(thread).is_some_and(|t| t.thread.archived));
    assert!(rt.find(&format!("thread-line-{}", thread.0)).is_none(), "archived threads leave the chat");
    // The details come back as the thread closes, its archived threads folded away.
    press(&mut rt, "thread-close");
    assert!(rt.find(&format!("details-thread-{}", thread.0)).is_none());
    press(&mut rt, "details-threads-archived");
    press(&mut rt, &format!("details-thread-restore-{}", thread.0));
    assert!(rt.state.core.thread(thread).is_some_and(|t| !t.thread.archived));
    press(&mut rt, &format!("details-thread-{}", thread.0));

    press(&mut rt, "thread-menu");
    press(&mut rt, "thread-menu-delete");
    assert_on_screen(&rt, &["thread-delete", "thread-delete-cancel"]);
    assert!(rt.state.core.thread(thread).is_some(), "the first press only asks");
    press(&mut rt, "thread-delete-confirm");
    assert!(rt.state.core.thread(thread).is_none());
    assert!(rt.find("thread-pane").is_none(), "the pane closes with it");
}

/// A thread deleted somewhere else (another person, on a server) closes its pane here, rather
/// than leaving an empty one open.
#[test]
fn a_thread_deleted_elsewhere_closes_its_pane() {
    let mut rt = super::preview(scenes::threads);
    let channel = rt.state.selected.unwrap();
    let thread = rt.state.core.threads(channel)[0].thread.id;
    press(&mut rt, &format!("details-thread-{}", thread.0));
    assert_on_screen(&rt, &["thread-pane"]);
    set(&mut rt, |app| {
        app.core.execute(Command::DeleteThread { thread }).unwrap();
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.open_thread(), None);
    assert!(rt.find("thread-pane").is_none());
}

/// Threads at once steps from 1 to 8; without a branch of its own an agent runs one at a time,
/// and the stepper says why.
#[test]
fn the_threads_at_once_stepper_steps_and_says_why_it_is_off() {
    let mut rt = super::preview(scenes::welcome);
    press(&mut rt, "agent-more");
    assert_eq!(text_of(&rt, "agent-threads-at-once-count").as_deref(), Some("3"));
    press(&mut rt, "agent-threads-at-once-more");
    press(&mut rt, "agent-threads-at-once-more");
    assert_eq!(rt.state.agent_editor.threads_at_once, 5);
    for _ in 0..6 {
        press(&mut rt, "agent-threads-at-once-less");
    }
    assert_eq!(rt.state.agent_editor.threads_at_once, 1, "it stops at 1");

    press(&mut rt, "agent-isolated");
    assert!(!rt.state.agent_editor.isolated);
    assert_eq!(text_of(&rt, "agent-threads-at-once-count").as_deref(), Some("1"));
    let before = rt.state.agent_editor.threads_at_once;
    press(&mut rt, "agent-threads-at-once-more");
    assert_eq!(rt.state.agent_editor.threads_at_once, before, "off without a branch of its own");
}

/// A permission question asked in a thread waits on you as "Rusa › its title"; Open thread
/// opens the thread, where it's answered.
#[test]
fn a_need_from_a_thread_opens_the_thread() {
    let (_dir, mut rt, rusa, channel) = with_rusa();
    let ask = Command::StartThread {
        channel,
        parent: None,
        agent: Some(rusa),
        text: "permission please".into(),
        attachments: Vec::new(),
    };
    let Ok(Outcome::ThreadStarted(thread)) = rt.state.core.execute(ask) else { panic!("a thread") };
    pump(&mut rt, Duration::from_secs(10), |app| {
        app.core.needs().iter().any(|n| matches!(n, Need::Permission { .. }) && n.thread() == Some(thread))
    });
    set(&mut rt, App::open_needs);
    let card = format!("need-permission-{}-{}-{}", channel.0, rusa.0, thread.0);
    assert_on_screen(&rt, &[&card]);
    press(&mut rt, &format!("{card}-chat"));
    assert_eq!(rt.state.open_thread(), Some(thread));
    assert_on_screen(&rt, &[&format!("thread-permission-{}", rusa.0)]);
    assert!(rt.state.core.permissions(channel).is_empty(), "it isn't asked in the main chat");

    let allow = rt.state.core.thread(thread).unwrap().permissions[0]
        .request
        .options
        .iter()
        .find(|o| o.kind.allows())
        .map(|o| o.id.clone())
        .unwrap();
    press(&mut rt, &format!("thread-perm-{}-{allow}", rusa.0));
    pump(&mut rt, Duration::from_secs(10), |app| !app.core.any_busy());
    assert!(rt.state.core.thread_messages(thread).iter().any(|m| m.body.text().is_some_and(|t| t.contains("Ran it."))));
}

/// In a narrow window the thread takes the chat's place, with the list folded away; ‹ #harvest
/// and Escape go back to the chat.
#[test]
fn a_narrow_window_puts_the_thread_in_the_chats_place() {
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    scenes::thread_narrow(&mut app);
    let mut rt = Runtime::new(app, ui::view, (760.0, 560.0), Env::new(true, 2.0));
    rt.poll = Some(poll);
    rt.on_key = Some(crate::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    assert_on_screen(&rt, &["thread-back", "thread-composer"]);
    assert!(rt.find("chat").is_none() && rt.find("sidebar").is_none(), "the chat and the list make room");
    assert!(rt.find("thread-close").is_none(), "back, not close");

    press(&mut rt, "thread-back");
    assert!(!rt.state.thread_shown());
    assert_on_screen(&rt, &["chat", "sidebar"]);

    let thread = rt.state.core.threads(rt.state.selected.unwrap())[2].thread.id;
    set(&mut rt, |app| app.show_thread(thread));
    assert_on_screen(&rt, &["thread-back"]);
    set(&mut rt, |app| app.thread.composer = TextEdit::default());
    key(&mut rt, rune::Key::Escape, false);
    assert!(!rt.state.thread_shown(), "Escape goes back");
    assert_on_screen(&rt, &["chat"]);
}

/// The thread takes the browser's place: the pages stay alive, stepped aside, and an agent
/// opening a page doesn't take the place back. Closing the thread brings the browser back, and
/// the globe brings it back and closes the thread.
#[test]
fn the_browser_stays_alive_under_an_open_thread() {
    let mut rt = super::preview(scenes::threads);
    let pages = FakePages::default();
    let log = pages.log.clone();
    set(&mut rt, |app| {
        app.pages = Some(Box::new(pages));
        app.browser.available = true;
    });
    press(&mut rt, "topbar-browser");
    rt.frame(1.0 / 60.0);
    assert_on_screen(&rt, &["browser-page"]);
    let thread = rt.state.core.threads(rt.state.selected.unwrap())[0].thread.id;

    set(&mut rt, |app| app.show_thread(thread));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.browser.open && !rt.state.browser_fits(), "open, but the thread has the place");
    assert!(!visible(&rt, "browser-page") && visible(&rt, "thread-pane"));
    assert!(log.borrow().last().is_some_and(|(_, covered, _)| *covered), "the pages step aside");

    // An agent opens a page: the thread stays.
    set(&mut rt, |app| app.open_in_panel("http://localhost:5173"));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.thread_shown());
    assert!(log.borrow().last().is_some_and(|(urls, covered, _)| *covered && urls.len() == 2));

    press(&mut rt, "thread-close");
    rt.frame(1.0 / 60.0);
    assert_on_screen(&rt, &["browser-page"]);
    assert!(log.borrow().last().is_some_and(|(_, covered, _)| !*covered));

    set(&mut rt, |app| app.show_thread(thread));
    press(&mut rt, "topbar-browser");
    assert!(!rt.state.thread_shown() && rt.state.browser_fits(), "the globe brings the browser back");
}
