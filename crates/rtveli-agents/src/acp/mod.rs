//! A client for the Agent Client Protocol (ACP, protocol version 1): JSON-RPC 2.0 over the agent
//! program's stdin and stdout, one JSON message per line. Spec: <https://agentclientprotocol.com>.
//!
//! Three threads per session: a reader (stdout → events and replies), a stderr logger (kept to
//! explain crashes) and a driver (handshake, then commands → requests). Nothing here blocks the
//! caller: events queue on the [`Session`] and `wake` tells the caller to drain them.

mod conn;
mod parse;

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use self::conn::{Conn, wait};
pub use self::parse::{parse_permission, parse_update};
use crate::{Launch, SessionCommand, SessionEvent};

pub const PROTOCOL_VERSION: u64 = 1;

/// How many of the agent's last stderr lines to keep for explaining a crash.
const STDERR_TAIL: usize = 20;

/// Called after each event is queued, so the caller can wake up and drain it.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// A running agent session. Dropping it stops the agent program.
pub struct Session {
    events: Receiver<SessionEvent>,
    commands: Sender<SessionCommand>,
    child: Arc<Mutex<Child>>,
}

impl Session {
    /// Queue a command; false once the agent has stopped.
    pub fn send(&self, command: SessionCommand) -> bool {
        self.commands.send(command).is_ok()
    }

    /// The next event, if one is waiting.
    pub fn try_event(&self) -> Option<SessionEvent> {
        self.events.try_recv().ok()
    }

    /// The next event, waiting up to `timeout`.
    pub fn next_event(&self, timeout: Duration) -> Option<SessionEvent> {
        self.events.recv_timeout(timeout).ok()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = lock(&self.child).kill();
    }
}

/// Start the agent program and open a session in `launch.cwd`. Events arrive on the session;
/// `wake` runs after each one.
pub fn spawn(launch: &Launch, wake: Wake) -> io::Result<Session> {
    let cwd = launch
        .cwd
        .canonicalize()
        .map_err(|e| io::Error::new(e.kind(), format!("the folder {} is not usable: {e}", launch.cwd.display())))?;
    let mut child = Command::new(&launch.program)
        .args(&launch.args)
        .current_dir(&cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| io::Error::new(e.kind(), format!("could not start `{}`: {e}", launch.program)))?;
    let stdin = child.stdin.take().ok_or_else(|| io::Error::other("agent has no stdin"))?;
    let stdout = child.stdout.take().ok_or_else(|| io::Error::other("agent has no stdout"))?;
    let stderr = child.stderr.take().ok_or_else(|| io::Error::other("agent has no stderr"))?;
    tracing::info!(program = %launch.program, cwd = %cwd.display(), "agent started");
    let child = Arc::new(Mutex::new(child));

    let conn = Arc::new(Conn::new(stdin));
    let (event_tx, events) = mpsc::channel();
    let emit = Emit { tx: event_tx, wake };
    let (commands, command_rx) = mpsc::channel();
    let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_TAIL)));

    {
        let tail = stderr_tail.clone();
        thread::Builder::new().name("acp-stderr".into()).spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                tracing::debug!(target: "rtveli_agents::agent_stderr", "{line}");
                let mut tail = lock(&tail);
                if tail.len() == STDERR_TAIL {
                    tail.pop_front();
                }
                tail.push_back(line);
            }
        })?;
    }
    {
        let (conn, emit, child) = (conn.clone(), emit.clone(), child.clone());
        thread::Builder::new().name("acp-reader".into()).spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                // Adapters may print non-JSON noise; only JSON lines are protocol messages.
                if let Ok(msg) = serde_json::from_str::<Value>(line.trim()) {
                    dispatch(&conn, &emit, &msg);
                }
            }
            conn.fail_pending("the agent program stopped");
            let code = exit_code(&child);
            tracing::info!(?code, "agent exited");
            if code != Some(0) {
                let tail: Vec<String> = lock(&stderr_tail).iter().cloned().collect();
                if !tail.is_empty() {
                    emit.send(SessionEvent::Error(tail.join("\n")));
                }
            }
            emit.send(SessionEvent::Exited(code));
        })?;
    }
    {
        let (conn, emit) = (conn.clone(), emit.clone());
        thread::Builder::new().name("acp-driver".into()).spawn(move || drive(&conn, &emit, &cwd, &command_rx))?;
    }
    Ok(Session { events, commands, child })
}

#[derive(Clone)]
struct Emit {
    tx: Sender<SessionEvent>,
    wake: Wake,
}

impl Emit {
    fn send(&self, event: SessionEvent) {
        if self.tx.send(event).is_ok() {
            (self.wake)();
        }
    }
}

/// Handshake, open a session, then turn commands into requests until the session is dropped.
fn drive(conn: &Arc<Conn>, emit: &Emit, cwd: &Path, commands: &Receiver<SessionCommand>) {
    emit.send(SessionEvent::Starting);
    let init = json!({
        "protocolVersion": PROTOCOL_VERSION,
        // The agent uses its own file and terminal tools; Rtveli serves neither yet.
        "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
        "clientInfo": { "name": "rtveli", "version": env!("CARGO_PKG_VERSION") },
    });
    if let Err(e) = wait(conn.request("initialize", init)) {
        emit.send(SessionEvent::Error(format!("The agent did not start: {e}")));
        return;
    }
    let new_session = json!({ "cwd": cwd.to_string_lossy(), "mcpServers": [] });
    let session_id = match wait(conn.request("session/new", new_session)) {
        Ok(r) => match r.get("sessionId").and_then(Value::as_str) {
            Some(id) => id.to_string(),
            None => return emit.send(SessionEvent::Error("The agent opened no session.".into())),
        },
        Err(e) => return emit.send(SessionEvent::Error(format!("Could not open a session: {e}"))),
    };
    emit.send(SessionEvent::Ready { session_id: session_id.clone() });

    for command in commands {
        match command {
            SessionCommand::Prompt(text) => {
                let prompt = json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": text }] });
                let reply = conn.request("session/prompt", prompt);
                let emit = emit.clone();
                // The reply only comes when the whole turn ends: wait off this thread so permission
                // answers and cancels still get through meanwhile.
                thread::spawn(move || match wait(reply) {
                    Ok(r) => {
                        let stop = r.get("stopReason").and_then(Value::as_str).unwrap_or("end_turn");
                        emit.send(SessionEvent::TurnEnded { stop_reason: stop.into() });
                    }
                    Err(e) => {
                        emit.send(SessionEvent::Error(e));
                        emit.send(SessionEvent::TurnEnded { stop_reason: "error".into() });
                    }
                });
            }
            SessionCommand::Permission { request_id, option_id } => {
                let outcome = match option_id {
                    Some(id) => json!({ "outcome": "selected", "optionId": id }),
                    None => json!({ "outcome": "cancelled" }),
                };
                if let Err(e) = conn.respond(&request_id.0, json!({ "outcome": outcome })) {
                    emit.send(SessionEvent::Error(format!("Could not answer the agent: {e}")));
                }
            }
            SessionCommand::Cancel => {
                if let Err(e) = conn.notify("session/cancel", json!({ "sessionId": session_id })) {
                    emit.send(SessionEvent::Error(format!("Could not cancel: {e}")));
                }
            }
        }
    }
}

/// One message from the agent: a request to us, a notification, or a reply to our request.
fn dispatch(conn: &Conn, emit: &Emit, msg: &Value) {
    let method = msg.get("method").and_then(Value::as_str);
    match (method, msg.get("id")) {
        (Some("session/request_permission"), Some(id)) => {
            let params = msg.get("params").unwrap_or(&Value::Null);
            emit.send(SessionEvent::PermissionRequest(parse_permission(id.clone(), params)));
        }
        (Some(method), Some(id)) => {
            // We advertise no file system or terminal support, so nothing else should arrive.
            tracing::warn!(method, "agent sent an unsupported request");
            let _ = conn.respond_error(id, -32601, &format!("Rtveli does not support `{method}` yet"));
        }
        (Some("session/update"), None) => {
            if let Some(event) = msg.pointer("/params/update").and_then(parse_update) {
                emit.send(event);
            }
        }
        (None, Some(id)) => conn.resolve(id, msg),
        _ => {}
    }
}

/// The child's exit code once stdout closed; gives up after about two seconds.
fn exit_code(child: &Mutex<Child>) -> Option<i32> {
    for _ in 0..40 {
        match lock(child).try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(_) => return None,
        }
    }
    None
}

/// Lock a mutex even if a thread panicked while holding it: the data here stays consistent.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
