//! A small client for the Agent Client Protocol (ACP, protocol version 1): JSON-RPC 2.0 over the
//! agent program's stdin and stdout, one JSON message per line. Spec: <https://agentclientprotocol.com>.
//!
//! Three threads per agent: a reader (stdout → events and replies), a stderr logger (kept to
//! explain crashes) and a driver (handshake, then commands → requests). Nothing here blocks the UI.

use std::collections::{HashMap, VecDeque};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use crate::event::{AgentCommand, AgentEvent, PermissionOption, PermissionRequest};

pub const PROTOCOL_VERSION: u64 = 1;
/// Claude Code's ACP adapter, pinned so an adapter release never changes behaviour silently.
pub const CLAUDE_ACP_PACKAGE: &str = "@agentclientprotocol/claude-agent-acp@0.101.0";

/// Called after each event is queued, so the UI can wake up and drain it.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// How to start an agent program.
#[derive(Clone, Debug)]
pub struct AgentConfig {
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
    /// The folder the agent works in.
    pub cwd: PathBuf,
}

impl AgentConfig {
    /// Claude Code through its ACP adapter, using the user's own Claude Code login.
    pub fn claude_code(cwd: impl Into<PathBuf>) -> Self {
        AgentConfig {
            name: "Claude Code".into(),
            program: "npx".into(),
            args: vec!["-y".into(), CLAUDE_ACP_PACKAGE.into()],
            cwd: cwd.into(),
        }
    }

    /// `RTVELI_AGENT_CMD="program arg ..."` picks any ACP agent (named by `RTVELI_AGENT_NAME`);
    /// otherwise Claude Code.
    pub fn from_env(cwd: impl Into<PathBuf>) -> Self {
        let cmd = std::env::var("RTVELI_AGENT_CMD").unwrap_or_default();
        let mut parts = cmd.split_whitespace().map(String::from);
        let Some(program) = parts.next() else { return Self::claude_code(cwd) };
        let name = std::env::var("RTVELI_AGENT_NAME").unwrap_or_else(|_| {
            Path::new(&program).file_name().map_or(program.clone(), |n| n.to_string_lossy().into_owned())
        });
        AgentConfig { name, program, args: parts.collect(), cwd: cwd.into() }
    }
}

/// A running agent. Dropping it stops the agent program.
pub struct AgentHandle {
    pub name: String,
    events: Receiver<AgentEvent>,
    commands: Sender<AgentCommand>,
    child: Arc<Mutex<Child>>,
}

impl AgentHandle {
    /// Queue a command; false once the agent has stopped.
    pub fn send(&self, command: AgentCommand) -> bool {
        self.commands.send(command).is_ok()
    }

    /// The next event, if one is waiting.
    pub fn try_event(&self) -> Option<AgentEvent> {
        self.events.try_recv().ok()
    }

    /// The next event, waiting up to `timeout`.
    pub fn next_event(&self, timeout: Duration) -> Option<AgentEvent> {
        self.events.recv_timeout(timeout).ok()
    }
}

impl Drop for AgentHandle {
    fn drop(&mut self) {
        let _ = lock(&self.child).kill();
    }
}

/// Start the agent program and open a session in `config.cwd`. Events arrive on the handle;
/// `wake` runs after each one.
pub fn spawn_agent(config: AgentConfig, wake: Wake) -> io::Result<AgentHandle> {
    let cwd = config.cwd.canonicalize()?;
    let mut child = Command::new(&config.program)
        .args(&config.args)
        .current_dir(&cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| io::Error::new(e.kind(), format!("could not start `{}`: {e}", config.program)))?;
    let stdin = child.stdin.take().ok_or_else(|| io::Error::other("agent has no stdin"))?;
    let stdout = child.stdout.take().ok_or_else(|| io::Error::other("agent has no stdout"))?;
    let stderr = child.stderr.take().ok_or_else(|| io::Error::other("agent has no stderr"))?;
    let child = Arc::new(Mutex::new(child));

    let conn = Arc::new(Conn { stdin: Mutex::new(stdin), next_id: Mutex::new(0), pending: Mutex::new(HashMap::new()) });
    let (event_tx, events) = mpsc::channel();
    let emit = Emit { tx: event_tx, wake };
    let (commands, command_rx) = mpsc::channel();
    let stderr_tail = Arc::new(Mutex::new(VecDeque::new()));

    {
        let tail = stderr_tail.clone();
        thread::Builder::new().name("acp-stderr".into()).spawn(move || {
            let debug = std::env::var_os("RTVELI_DEBUG").is_some();
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if debug {
                    eprintln!("[agent] {line}");
                }
                let mut tail = lock(&tail);
                if tail.len() == 20 {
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
                    dispatch(&conn, &emit, msg);
                }
            }
            conn.fail_pending("the agent program stopped");
            let code = exit_code(&child);
            if code != Some(0) {
                let tail: Vec<String> = lock(&stderr_tail).iter().cloned().collect();
                if !tail.is_empty() {
                    emit.send(AgentEvent::Error(tail.join("\n")));
                }
            }
            emit.send(AgentEvent::Exited(code));
        })?;
    }
    {
        let (conn, emit) = (conn.clone(), emit.clone());
        thread::Builder::new().name("acp-driver".into()).spawn(move || drive(&conn, &emit, &cwd, command_rx))?;
    }
    Ok(AgentHandle { name: config.name, events, commands, child })
}

/// Turn one `session/update` payload into an event; `None` for updates the UI doesn't show yet.
pub fn parse_update(update: &Value) -> Option<AgentEvent> {
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(String::from);
    match update.get("sessionUpdate")?.as_str()? {
        "agent_message_chunk" => text_of(update.get("content")?).map(AgentEvent::MessageChunk),
        "agent_thought_chunk" => text_of(update.get("content")?).map(AgentEvent::ThoughtChunk),
        "tool_call" => Some(AgentEvent::ToolCall {
            id: s(update, "toolCallId")?,
            title: s(update, "title").unwrap_or_default(),
            kind: s(update, "kind").unwrap_or_else(|| "other".into()),
            status: s(update, "status").unwrap_or_else(|| "pending".into()),
        }),
        "tool_call_update" => Some(AgentEvent::ToolCallUpdate {
            id: s(update, "toolCallId")?,
            title: s(update, "title"),
            status: s(update, "status"),
        }),
        "plan" => Some(AgentEvent::Plan(
            update.get("entries")?.as_array()?.iter().filter_map(|e| s(e, "content")).collect(),
        )),
        "usage_update" => Some(AgentEvent::Usage {
            used: update.get("used")?.as_u64()?,
            size: update.get("size")?.as_u64()?,
        }),
        _ => None,
    }
}

fn text_of(content: &Value) -> Option<String> {
    if content.get("type")?.as_str()? != "text" {
        return None;
    }
    content.get("text")?.as_str().map(String::from)
}

type Reply = Result<Value, String>;

struct Conn {
    stdin: Mutex<ChildStdin>,
    next_id: Mutex<u64>,
    pending: Mutex<HashMap<u64, Sender<Reply>>>,
}

impl Conn {
    fn send(&self, msg: &Value) -> io::Result<()> {
        let mut stdin = lock(&self.stdin);
        writeln!(stdin, "{msg}")?;
        stdin.flush()
    }

    /// Send a request; the receiver gets its result or error message.
    fn request(&self, method: &str, params: Value) -> Receiver<Reply> {
        let (tx, rx) = mpsc::channel();
        let id = {
            let mut next = lock(&self.next_id);
            *next += 1;
            *next
        };
        lock(&self.pending).insert(id, tx);
        let msg = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        if let Err(e) = self.send(&msg)
            && let Some(tx) = lock(&self.pending).remove(&id)
        {
            let _ = tx.send(Err(format!("could not write to the agent: {e}")));
        }
        rx
    }

    fn notify(&self, method: &str, params: Value) -> io::Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }))
    }

    fn respond(&self, id: &Value, result: Value) -> io::Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }

    fn respond_error(&self, id: &Value, code: i64, message: &str) -> io::Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }))
    }

    fn fail_pending(&self, why: &str) {
        for (_, tx) in lock(&self.pending).drain() {
            let _ = tx.send(Err(why.into()));
        }
    }
}

#[derive(Clone)]
struct Emit {
    tx: Sender<AgentEvent>,
    wake: Wake,
}

impl Emit {
    fn send(&self, event: AgentEvent) {
        if self.tx.send(event).is_ok() {
            (self.wake)();
        }
    }
}

/// Handshake, open a session, then turn commands into requests until the handle is dropped.
fn drive(conn: &Arc<Conn>, emit: &Emit, cwd: &Path, commands: Receiver<AgentCommand>) {
    emit.send(AgentEvent::Starting);
    let init = json!({
        "protocolVersion": PROTOCOL_VERSION,
        // M0 lets the agent use its own file and terminal tools; Rtveli serves neither yet.
        "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
        "clientInfo": { "name": "rtveli", "version": env!("CARGO_PKG_VERSION") },
    });
    if let Err(e) = wait(conn.request("initialize", init)) {
        emit.send(AgentEvent::Error(format!("The agent did not start: {e}")));
        return;
    }
    let new_session = json!({ "cwd": cwd.to_string_lossy(), "mcpServers": [] });
    let session_id = match wait(conn.request("session/new", new_session)) {
        Ok(r) => match r.get("sessionId").and_then(Value::as_str) {
            Some(id) => id.to_string(),
            None => return emit.send(AgentEvent::Error("The agent opened no session.".into())),
        },
        Err(e) => return emit.send(AgentEvent::Error(format!("Could not open a session: {e}"))),
    };
    emit.send(AgentEvent::Ready { session_id: session_id.clone() });

    for command in commands {
        match command {
            AgentCommand::Prompt(text) => {
                let prompt = json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": text }] });
                let reply = conn.request("session/prompt", prompt);
                let emit = emit.clone();
                // The reply only comes when the whole turn ends: wait off this thread so permission
                // answers and cancels still get through meanwhile.
                thread::spawn(move || match wait(reply) {
                    Ok(r) => {
                        let stop = r.get("stopReason").and_then(Value::as_str).unwrap_or("end_turn");
                        emit.send(AgentEvent::TurnEnded { stop_reason: stop.into() });
                    }
                    Err(e) => {
                        emit.send(AgentEvent::Error(e));
                        emit.send(AgentEvent::TurnEnded { stop_reason: "error".into() });
                    }
                });
            }
            AgentCommand::Permission { request_id, option_id } => {
                let outcome = match option_id {
                    Some(id) => json!({ "outcome": "selected", "optionId": id }),
                    None => json!({ "outcome": "cancelled" }),
                };
                if let Err(e) = conn.respond(&request_id, json!({ "outcome": outcome })) {
                    emit.send(AgentEvent::Error(format!("Could not answer the agent: {e}")));
                }
            }
            AgentCommand::Cancel => {
                if let Err(e) = conn.notify("session/cancel", json!({ "sessionId": session_id })) {
                    emit.send(AgentEvent::Error(format!("Could not cancel: {e}")));
                }
            }
        }
    }
}

fn dispatch(conn: &Conn, emit: &Emit, msg: Value) {
    let method = msg.get("method").and_then(Value::as_str);
    match (method, msg.get("id")) {
        (Some(method), Some(id)) => {
            let params = msg.get("params").cloned().unwrap_or(Value::Null);
            handle_request(conn, emit, id.clone(), method, &params);
        }
        (Some("session/update"), None) => {
            if let Some(event) = msg.get("params").and_then(|p| p.get("update")).and_then(parse_update) {
                emit.send(event);
            }
        }
        (None, Some(id)) => {
            let Some(id) = id.as_u64() else { return };
            let Some(tx) = lock(&conn.pending).remove(&id) else { return };
            let reply = match msg.get("error") {
                Some(err) => Err(err.get("message").and_then(Value::as_str).unwrap_or("unknown error").to_string()),
                None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
            };
            let _ = tx.send(reply);
        }
        _ => {}
    }
}

/// Requests from the agent to us.
fn handle_request(conn: &Conn, emit: &Emit, id: Value, method: &str, params: &Value) {
    if method == "session/request_permission" {
        let title = params
            .get("toolCall")
            .and_then(|t| t.get("title"))
            .and_then(Value::as_str)
            .unwrap_or("The agent wants to continue")
            .to_string();
        let options = params
            .get("options")
            .and_then(Value::as_array)
            .map(|opts| {
                opts.iter()
                    .filter_map(|o| {
                        Some(PermissionOption {
                            id: o.get("optionId")?.as_str()?.into(),
                            name: o.get("name")?.as_str()?.into(),
                            kind: o.get("kind").and_then(Value::as_str).unwrap_or("allow_once").into(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        emit.send(AgentEvent::PermissionRequest(PermissionRequest { request_id: id, title, options }));
        return;
    }
    // We advertise no file system or terminal support, so nothing else should arrive.
    let _ = conn.respond_error(&id, -32601, &format!("Rtveli does not support `{method}` yet"));
}

fn wait(reply: Receiver<Reply>) -> Reply {
    reply.recv().unwrap_or_else(|_| Err("the agent program stopped".into()))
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

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_and_thought_chunks_carry_their_text() {
        let chunk = json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "Hi" } });
        assert_eq!(parse_update(&chunk), Some(AgentEvent::MessageChunk("Hi".into())));
        let thought = json!({ "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": "hm" } });
        assert_eq!(parse_update(&thought), Some(AgentEvent::ThoughtChunk("hm".into())));
        let image = json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "image", "data": "" } });
        assert_eq!(parse_update(&image), None);
    }

    #[test]
    fn tool_calls_default_their_kind_and_status() {
        let call = json!({ "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Read main.rs" });
        assert_eq!(
            parse_update(&call),
            Some(AgentEvent::ToolCall { id: "t1".into(), title: "Read main.rs".into(), kind: "other".into(), status: "pending".into() })
        );
        let update = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed" });
        assert_eq!(
            parse_update(&update),
            Some(AgentEvent::ToolCallUpdate { id: "t1".into(), title: None, status: Some("completed".into()) })
        );
    }

    #[test]
    fn plans_usage_and_unknown_updates() {
        let plan = json!({ "sessionUpdate": "plan", "entries": [{ "content": "Read", "status": "pending", "priority": "high" }] });
        assert_eq!(parse_update(&plan), Some(AgentEvent::Plan(vec!["Read".into()])));
        let usage = json!({ "sessionUpdate": "usage_update", "used": 1200, "size": 200000 });
        assert_eq!(parse_update(&usage), Some(AgentEvent::Usage { used: 1200, size: 200000 }));
        assert_eq!(parse_update(&json!({ "sessionUpdate": "available_commands_update" })), None);
    }
}
