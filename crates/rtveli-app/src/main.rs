//! Rtveli M0: one Rune window, one agent. Type a message, watch the reply stream in, approve or
//! refuse what the agent asks to do.
//!
//! - `cargo run -p rtveli-app` talks to Claude Code in the current folder (`RTVELI_CWD` picks another).
//! - `RTVELI_AGENT_CMD=target/debug/fake_agent cargo run -p rtveli-app` uses the offline fake agent.
//! - `cargo run -p rtveli-app -- --snap chat.png --scene chat` renders a sample conversation headless.

mod chat;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::tok::{self, Theme, type_};
use rune::{AppSpec, Color, Cx, El, ScrollSpec, Tx, col, el, row, spacer, text, text_input};
use rtveli_core::{AgentCommand, AgentConfig, AgentHandle, PermissionRequest, spawn_agent};

use chat::{Kind, Phase, State};

/// False for headless runs (snapshots, trees), which must not start a real agent.
static WINDOWED: AtomicBool = AtomicBool::new(true);

fn workspace() -> PathBuf {
    std::env::var_os("RTVELI_CWD")
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn init() -> State {
    State::new(AgentConfig::from_env(workspace()).name)
}

fn setup(s: &mut State, wake: rune::Waker) {
    if !WINDOWED.load(Ordering::Relaxed) {
        return;
    }
    match spawn_agent(AgentConfig::from_env(workspace()), wake) {
        Ok(agent) => s.agent = Some(agent),
        Err(e) => {
            s.push(Kind::Notice, e.to_string());
            s.phase = Phase::Stopped;
        }
    }
}

/// Drain the agent's events at the start of each frame.
fn poll(s: &mut State, _t: f64, _tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Some(event) = s.agent.as_ref().and_then(AgentHandle::try_event) {
        s.apply(event);
        changed = true;
    }
    changed
}

fn submit(s: &mut State, _tx: &mut Tx) {
    let message = s.input.text.trim().to_string();
    if message.is_empty() || s.phase != Phase::Ready {
        return;
    }
    let Some(agent) = &s.agent else { return };
    if agent.send(AgentCommand::Prompt(message.clone())) {
        s.input.clear();
        s.sent(message);
    }
}

fn answer(s: &mut State, option_id: Option<String>) {
    if let Some(req) = s.permission.take()
        && let Some(agent) = &s.agent
    {
        agent.send(AgentCommand::Permission { request_id: req.request_id, option_id });
    }
}

fn stop(s: &mut State) {
    if let Some(agent) = &s.agent {
        agent.send(AgentCommand::Cancel);
    }
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let mut root = col().w_full().h_full().fill(t.bg)
        .child(header(s, t))
        .child(el().w_full().h(1.0).fill(t.separator))
        .child(messages(s, t));
    if let Some(req) = &s.permission {
        root = root.child(permission(req, &s.agent_name, t));
    }
    root.child(composer(s, t))
}

fn header(s: &State, t: Theme) -> El {
    let (label, color) = match s.phase {
        Phase::Starting => ("starting", AMBER),
        Phase::Ready => ("ready", GREEN),
        Phase::Working => ("working", tok::accent(0, true)),
        Phase::Stopped => ("stopped", RED),
    };
    let status = row().key("status").gap(6.0).center_y()
        .child(el().key("status-dot").size(8.0, 8.0).radius(4.0).fill(color))
        .child(text(label).font(type_::LABEL).color(t.text_secondary));
    // On macOS the content runs under a transparent titlebar: leave room for the window buttons.
    row().key("header").w_full().h(44.0).px(16.0).gap(8.0).center_y().window_drag()
        .child(el().w(if cfg!(target_os = "macos") { 60.0 } else { 0.0 }))
        .child(text("Rtveli").font(type_::TITLE).color(t.text))
        .child(text(format!("· {}", s.agent_name)).font(type_::BODY).color(t.text_secondary))
        .child(spacer())
        .child(status)
}

fn messages(s: &State, t: Theme) -> El {
    let mut list = col().key("messages").w_full().padding(16.0).gap(12.0);
    if s.items.is_empty() {
        let folder = workspace();
        let folder = folder.file_name().map_or(folder.display().to_string(), |n| n.to_string_lossy().into_owned());
        let hint = format!("Ask {} something. It works in the “{folder}” folder.", s.agent_name);
        list = list.child(text(hint).key("hint").font(type_::BODY).color(t.text_secondary).wrap().w_full());
    }
    for item in &s.items {
        list = list.child(item_view(item, &s.agent_name, t));
    }
    // Past what the window holds the list scrolls, following new text as it streams in.
    list.scroll(ScrollSpec { stick_bottom: true }).grow(1.0).min_h(0.0)
}

fn item_view(item: &chat::Item, agent_name: &str, t: Theme) -> El {
    let key = format!("item-{}", item.id);
    let body = |c: Color| text(item.text.clone()).font(type_::BODY.lh(20.0)).color(c).wrap().w_full().selectable(true);
    let label = |s: &str| text(s.to_string()).font(type_::LABEL).color(t.text_secondary);
    match &item.kind {
        Kind::User => col().key(key).w_full().gap(4.0).padding(12.0).radius(10.0).fill(t.card)
            .child(label("You")).child(body(t.text)),
        Kind::Agent => col().key(key).w_full().gap(4.0).px(12.0)
            .child(label(agent_name)).child(body(t.text)),
        Kind::Thought => col().key(key).w_full().gap(4.0).px(12.0)
            .child(label("Thinking")).child(body(t.text_secondary)),
        Kind::Tool { status } => {
            let color = match status.as_str() {
                "completed" => GREEN,
                "failed" => RED,
                "in_progress" => tok::accent(0, true),
                _ => t.text_secondary,
            };
            row().key(key).w_full().h(30.0).px(12.0).gap(8.0).center_y().radius(8.0).fill(t.card)
                .child(el().size(7.0, 7.0).radius(3.5).fill(color))
                .child(text(item.text.clone()).font(type_::LABEL.mono()).color(t.text).truncate().shrink())
                .child(spacer())
                .child(text(status.replace('_', " ")).font(type_::LABEL).color(t.text_secondary))
        }
        Kind::Notice => text(item.text.clone()).key(key).font(type_::LABEL.lh(18.0)).color(AMBER).wrap().w_full().px(12.0),
    }
}

fn permission(req: &PermissionRequest, agent_name: &str, t: Theme) -> El {
    let mut buttons = row().key("permission-buttons").gap(8.0);
    for option in &req.options {
        let id = option.id.clone();
        buttons = buttons.child(
            button(&option.name, format!("perm-{}", option.id), option.allows(), t)
                .on_press(move |s: &mut State| answer(s, Some(id.clone()))),
        );
    }
    let card = col().key("permission").w_full().padding(14.0).gap(10.0).radius(10.0).fill(t.card)
        .border(1.0, tok::accent(0, true).alpha(0.6))
        .child(text(format!("{agent_name} asks to: {}", req.title)).font(type_::TITLE).color(t.text).wrap().w_full())
        .child(buttons);
    col().w_full().px(16.0).pb(4.0).child(card)
}

fn composer(s: &State, t: Theme) -> El {
    let name = &s.agent_name;
    let placeholder = match s.phase {
        Phase::Starting => format!("Starting {name}…"),
        Phase::Ready => format!("Message {name}"),
        Phase::Working => format!("{name} is working…"),
        Phase::Stopped => format!("{name} has stopped"),
    };
    let field = text_input(&s.input, type_::BODY.lh(20.0)).key("composer").grow(1.0).color(t.text)
        .placeholder(placeholder, t.text_secondary)
        .on_edit(|s: &mut State| &mut s.input)
        .on_submit(submit);
    let action = if s.phase == Phase::Working {
        button("Stop", "stop".into(), false, t).on_press(|s: &mut State| stop(s))
    } else {
        button("Send", "send".into(), true, t).on_press_tx(submit).dim(if s.phase == Phase::Ready { 1.0 } else { 0.5 })
    };
    row().key("composer-row").w_full().px(16.0).py(12.0).gap(8.0).center_y()
        .child(row().grow(1.0).min_h(40.0).px(12.0).py(10.0).radius(10.0).fill(t.card).border(1.0, t.card_border).child(field))
        .child(action)
}

fn button(label: &str, key: String, primary: bool, t: Theme) -> El {
    let accent = tok::accent(0, true);
    row().key(key).role("button").label(label.to_string()).focusable(true)
        .h(32.0).px(14.0).radius(8.0).center()
        .fill(if primary { accent } else { t.control_off })
        .child(text(label.to_string()).font(type_::LABEL).color(if primary { Color::WHITE } else { t.text }))
}

const GREEN: Color = Color { r: 0.25, g: 0.78, b: 0.45, a: 1.0 };
const AMBER: Color = Color { r: 0.95, g: 0.7, b: 0.25, a: 1.0 };
const RED: Color = Color { r: 0.92, g: 0.35, b: 0.32, a: 1.0 };

fn main() {
    let headless = std::env::args().any(|a| {
        matches!(a.as_str(), "--snap" | "--tree" | "--frames" | "--trace" | "--strip" | "--list-scenes" | "--first-pixels")
    });
    WINDOWED.store(!headless, Ordering::Relaxed);
    rune::run(AppSpec::<State> {
        scenes: &[("chat", chat::scene_chat), ("permission", chat::scene_permission)],
        setup: Some(setup),
        poll: Some(poll),
        min_size: Some((420.0, 360.0)),
        ..AppSpec::new("Rtveli", (760.0, 620.0), init, view)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    #[test]
    fn the_sample_conversation_lays_out_with_composer_and_permission_card() {
        let mut state = init();
        chat::scene_permission(&mut state);
        let mut rt = Runtime::new(state, view, (760.0, 620.0), Env::new(true, 2.0));
        rt.frame(0.0);
        for key in ["header", "messages", "composer", "permission", "perm-allow", "perm-reject", "stop"] {
            assert!(rt.find(key).is_some(), "{key} is on screen");
        }
    }

    /// End to end through the real UI runtime and a real agent process: type, press Send, wait
    /// for the streamed reply. Uses the fake agent; `RTVELI_E2E_AGENT=claude` uses Claude Code.
    #[test]
    fn typing_a_message_streams_the_reply_from_an_agent_process() {
        use rune::TextEdit;
        use std::sync::Arc;
        use std::time::{Duration, Instant};

        let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/fake_agent");
        let claude = std::env::var("RTVELI_E2E_AGENT").as_deref() == Ok("claude");
        let config = if claude {
            AgentConfig::claude_code(std::env::temp_dir())
        } else if fake.exists() {
            AgentConfig { name: "Fake".into(), program: fake.to_string_lossy().into(), args: vec![], cwd: std::env::temp_dir() }
        } else {
            eprintln!("skipped: run `cargo build -p rtveli-core --bin fake_agent` first");
            return;
        };
        let (prompt, expected) = if claude {
            ("Reply with exactly: Rtveli M0 works.", "Rtveli M0 works")
        } else {
            ("hello from the UI", "You said: hello from the UI")
        };

        let mut state = State::new(config.name.clone());
        state.agent = Some(spawn_agent(config, Arc::new(|| {})).unwrap_or_else(|e| panic!("spawn: {e}")));
        let mut rt = Runtime::new(state, view, (760.0, 620.0), Env::new(true, 2.0));
        rt.poll = Some(poll);
        let pump = |rt: &mut Runtime<State>, done: &dyn Fn(&State) -> bool| {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(if claude { 180 } else { 10 }) {
                rt.frame(1.0 / 60.0);
                if done(&rt.state) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            false
        };

        assert!(pump(&mut rt, &|s| s.phase == Phase::Ready), "agent never became ready: {:?}", rt.state.items);
        rt.state.input = TextEdit::new(prompt);
        let Some((x, y)) = rt.find("send") else { panic!("no send button") };
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.phase, Phase::Working);
        assert!(rt.state.input.text.is_empty(), "the composer clears on send");
        assert!(rt.find("stop").is_some(), "Send turns into Stop while the agent works");

        assert!(pump(&mut rt, &|s| s.phase == Phase::Ready), "turn never ended: {:?}", rt.state.items);
        let reply: Vec<&str> = rt.state.items.iter().filter(|i| i.kind == Kind::Agent).map(|i| i.text.as_str()).collect();
        assert!(reply.iter().any(|t| t.contains(expected)), "reply was {reply:?}");
        assert_eq!(rt.state.items.first().map(|i| i.text.as_str()), Some(prompt));
    }

    #[test]
    fn pressing_a_permission_button_clears_the_card() {
        let mut state = init();
        chat::scene_permission(&mut state);
        let mut rt = Runtime::new(state, view, (760.0, 620.0), Env::new(true, 2.0));
        rt.frame(0.0);
        let Some((x, y)) = rt.find("perm-allow") else { panic!("no allow button") };
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.permission.is_none());
    }
}
