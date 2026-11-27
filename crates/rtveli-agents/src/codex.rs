//! Codex through its own app-server protocol (`codex app-server`: JSON-RPC 2.0 over stdio), so
//! Rtveli runs the user's installed Codex with its login, settings and models, rather than an
//! adapter that lags behind it. Schema: `codex app-server generate-json-schema`.
//!
//! A session is a Codex thread; each prompt is a turn. Items (commands, file changes, tool calls)
//! become tool calls, approvals become permission questions, and Codex's usage-limit errors become
//! [`SessionEvent::LimitReached`].

use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;

use rtveli_model::{
    Access, Effort, FileEdit, ModelOption, PermissionKind, PermissionOption, PermissionRequest, RequestId, ToolCall,
    ToolStatus,
};
use serde_json::{Map, Value, json};

use crate::limits::is_limit_error;
use crate::process::{Program, lock};
use crate::rpc::{Conn, wait};
use crate::session::Emit;
use crate::{CodexLaunch, McpServer, Session, SessionCommand, SessionEvent, ToolCallUpdate, Wake};

/// Codex's error kinds that mean a plan or rate limit.
const LIMIT_KINDS: &[&str] = &["usageLimitExceeded", "rateLimitExceeded"];

/// The running turn, shared by the driver and the reader.
#[derive(Default)]
struct Turn {
    thread: Option<String>,
    id: Option<String>,
    /// Agent messages that streamed as deltas (their completed item needn't be shown again).
    streamed: HashSet<String>,
    /// An error was already reported for this turn.
    failed: bool,
}

pub(crate) fn spawn(launch: &CodexLaunch, wake: Wake) -> io::Result<Session> {
    let (event_tx, events) = mpsc::channel();
    let emit = Emit::new(event_tx, wake);
    let (commands, command_rx) = mpsc::channel();
    let turn = Arc::new(Mutex::new(Turn::default()));
    let reader_turn = turn.clone();
    let program = Program::start(
        &launch.program,
        &["app-server".into()],
        &launch.cwd,
        &launch.env,
        &emit,
        move |conn, emit, msg| {
            dispatch(conn, emit, &reader_turn, msg);
        },
    )?;
    let thread_start =
        thread_start_params(&program.cwd, launch.model.as_deref(), launch.effort, &launch.mcp_servers, launch.access);
    let conn = program.conn.clone();
    let resume = launch.resume.clone();
    let access = launch.access;
    thread::Builder::new()
        .name("codex-driver".into())
        .spawn(move || drive(&conn, &emit, &turn, thread_start, resume, access, &command_rx))?;
    Ok(Session::new(events, commands, program.killer()))
}

/// Codex's thread settings: the folder, the model, the approval policy and sandbox the agent's
/// access calls for ([`policy`]), and the MCP servers.
fn thread_start_params(
    cwd: &Path,
    model: Option<&str>,
    effort: Option<Effort>,
    mcp_servers: &[McpServer],
    access: Access,
) -> Value {
    let servers: Map<String, Value> = mcp_servers
        .iter()
        .map(|s| match s {
            McpServer::Stdio { name, command, args, env } => {
                let env: Map<String, Value> = env.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
                let mut server = json!({ "command": command.to_string_lossy(), "args": args, "env": env });
                if name == crate::browse::NAME {
                    server["tool_timeout_sec"] = json!(crate::browse::TOOL_TIMEOUT_SECS);
                }
                (name.clone(), server)
            }
            McpServer::Http { name, url, headers } if headers.is_empty() => (name.clone(), json!({ "url": url })),
            // Codex's streamable HTTP servers take headers as `http_headers`.
            McpServer::Http { name, url, headers } => {
                let headers: Map<String, Value> = headers.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
                (name.clone(), json!({ "url": url, "http_headers": headers }))
            }
        })
        .collect();
    let policy = policy(access, false);
    let mut params = json!({
        "cwd": cwd.to_string_lossy(),
        "approvalPolicy": policy.approval,
        "sandbox": policy.sandbox,
        "config": { "mcp_servers": servers },
    });
    if let Some(model) = model {
        params["model"] = json!(model);
    }
    if let Some(effort) = effort {
        params["config"]["model_reasoning_effort"] = json!(reasoning_effort(effort));
    }
    params
}

/// What Codex may do without asking: an approval policy (`AskForApproval`) and a sandbox, as
/// `codex app-server generate-json-schema` (0.170.0) names them for `thread/start`
/// (`SandboxMode`) and `turn/start` (`SandboxPolicy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Policy {
    approval: &'static str,
    /// `thread/start`'s name for the sandbox.
    sandbox: &'static str,
    /// `turn/start`'s.
    sandbox_type: &'static str,
}

/// Codex's own default, which Rtveli always used, already keeps it to its folder: it changes files
/// there and runs commands in a sandbox without network, and asks before going further. Ask first
/// and Workspace only both run so (Rtveli asks a person what Codex asks); Full access gets no
/// sandbox and no questions; a turn that plans only reads.
fn policy(access: Access, read_only: bool) -> Policy {
    match (access, read_only) {
        (_, true) => Policy { approval: "on-request", sandbox: "read-only", sandbox_type: "readOnly" },
        (Access::FullAccess, false) => {
            Policy { approval: "never", sandbox: "danger-full-access", sandbox_type: "dangerFullAccess" }
        }
        (Access::AskFirst | Access::WorkspaceOnly, false) => {
            Policy { approval: "on-request", sandbox: "workspace-write", sandbox_type: "workspaceWrite" }
        }
    }
}

/// What a `turn/start` adds to change the policy for that turn and the ones after it.
fn turn_policy(policy: Policy) -> (Value, Value) {
    (json!(policy.approval), json!({ "type": policy.sandbox_type }))
}

/// Codex's names for how hard it reasons.
fn reasoning_effort(effort: Effort) -> &'static str {
    match effort {
        Effort::Low => "low",
        Effort::Medium => "medium",
        Effort::High => "high",
        Effort::Max => "xhigh",
    }
}

fn drive(
    conn: &Arc<Conn>,
    emit: &Emit,
    turn: &Mutex<Turn>,
    thread_start: Value,
    resume: Option<String>,
    access: Access,
    commands: &Receiver<SessionCommand>,
) {
    emit.send(SessionEvent::Starting);
    let init = json!({ "clientInfo": { "name": "rtveli", "title": "Rtveli", "version": env!("CARGO_PKG_VERSION") } });
    if let Err(e) = wait(conn.request("initialize", init)) {
        return emit.send(SessionEvent::Error(format!("Codex did not start: {e}")));
    }
    if let Err(e) = conn.notify("initialized", Value::Null) {
        return emit.send(SessionEvent::Error(format!("Codex did not start: {e}")));
    }
    // How much of the plan is used; later changes come as notifications.
    if let Ok(read) = wait(conn.request("account/rateLimits/read", Value::Null)) {
        let windows = crate::plan_usage::from_codex(read.get("rateLimits").unwrap_or(&Value::Null));
        if !windows.is_empty() {
            emit.send(SessionEvent::PlanUsage(windows));
        }
    }
    if let Ok(list) = wait(conn.request("model/list", json!({}))) {
        let models = model_options(&list);
        if !models.is_empty() {
            emit.send(SessionEvent::Models(models));
        }
    }
    // The thread it had, if Codex still has it; else a new one.
    // The thread's own model, as Codex says it opened it with: a model picked for one message
    // goes back to it afterwards.
    let mut own_model: Option<String> = thread_start.get("model").and_then(Value::as_str).map(String::from);
    let resumed = resume.and_then(|id| {
        let mut params = thread_start.clone();
        params["threadId"] = json!(id);
        params["excludeTurns"] = json!(true);
        match wait(conn.request("thread/resume", params)) {
            Ok(reply) => {
                if let Some(model) = reply.get("model").and_then(Value::as_str) {
                    own_model = Some(model.to_string());
                }
                Some(reply.pointer("/thread/id").and_then(Value::as_str).map_or(id, String::from))
            }
            Err(e) => {
                tracing::info!(thread = id, "could not resume the thread, starting a new one: {e}");
                None
            }
        }
    });
    let (thread_id, resumed) = match resumed {
        Some(id) => (id, true),
        None => match wait(conn.request("thread/start", thread_start)) {
            Ok(reply) => match reply.pointer("/thread/id").and_then(Value::as_str) {
                Some(id) => {
                    if let Some(model) = reply.get("model").and_then(Value::as_str) {
                        own_model = Some(model.to_string());
                    }
                    (id.to_string(), false)
                }
                None => return emit.send(SessionEvent::Error("Codex opened no thread.".into())),
            },
            Err(e) => return emit.send(SessionEvent::Error(format!("Codex could not open a thread: {e}"))),
        },
    };
    lock(turn).thread = Some(thread_id.clone());
    emit.send(SessionEvent::Ready { session_id: thread_id.clone(), resumed });
    // `thread/compact/start` compacts the thread, as Codex's own `/compact` does.
    emit.send(SessionEvent::CanCompact);

    // The model the next `turn/start` names. Codex keeps a turn's model for the turns after it,
    // so going back to the thread's own one is said too.
    let mut current_model = own_model.clone();
    let mut next_model: Option<String> = None;
    // The policy the thread runs under, and what the next one should be: read-only while
    // planning, else what the agent's access calls for. A `turn/start` names it when it changes.
    let (mut access, mut read_only) = (access, false);
    let mut current_policy = policy(access, false);
    for command in commands {
        match command {
            SessionCommand::Prompt(text) => {
                {
                    let mut turn = lock(turn);
                    turn.failed = false;
                    turn.streamed.clear();
                }
                let mut params =
                    json!({ "threadId": thread_id, "input": [{ "type": "text", "text": text, "text_elements": [] }] });
                if let Some(model) = next_model.take() {
                    params["model"] = json!(model);
                    current_model = Some(model);
                }
                let wanted = policy(access, read_only);
                if wanted != current_policy {
                    let (approval, sandbox) = turn_policy(wanted);
                    params["approvalPolicy"] = approval;
                    params["sandboxPolicy"] = sandbox;
                    current_policy = wanted;
                }
                // Codex answers at once with the turn's id; the turn ends with `turn/completed`.
                match wait(conn.request("turn/start", params)) {
                    Ok(reply) => lock(turn).id = reply.pointer("/turn/id").and_then(Value::as_str).map(String::from),
                    // The program stopped: its exit tells the rest.
                    Err(e) if e == crate::rpc::PROGRAM_STOPPED => {}
                    Err(e) => {
                        emit.send(error_event(&e, None));
                        emit.send(SessionEvent::TurnEnded { stop_reason: "error".into() });
                    }
                }
            }
            // It runs as a turn of its own: `turn/started`, the `contextCompaction` item, then
            // `turn/completed`. The answer itself is empty.
            SessionCommand::Compact(_) => {
                {
                    let mut turn = lock(turn);
                    turn.failed = false;
                    turn.streamed.clear();
                }
                match wait(conn.request("thread/compact/start", json!({ "threadId": thread_id }))) {
                    Ok(_) => {}
                    Err(e) if e == crate::rpc::PROGRAM_STOPPED => {}
                    Err(e) => {
                        emit.send(SessionEvent::CompactFailed(e));
                        emit.send(SessionEvent::TurnEnded { stop_reason: "error".into() });
                    }
                }
            }
            SessionCommand::Permission { request_id, option_id } => {
                let decision = option_id.unwrap_or_else(|| "cancel".into());
                if let Err(e) = conn.respond(&request_id.0, json!({ "decision": decision })) {
                    emit.send(SessionEvent::Error(format!("Could not answer Codex: {e}")));
                }
            }
            SessionCommand::Cancel => {
                let running = lock(turn).id.clone();
                if let Some(turn_id) = running {
                    // The answer doesn't matter: the turn ends with `turn/completed` (interrupted).
                    let _ = conn.request("turn/interrupt", json!({ "threadId": thread_id, "turnId": turn_id }));
                }
            }
            SessionCommand::ReadOnly(on) => read_only = on,
            SessionCommand::Access(wanted) => access = wanted,
            SessionCommand::UseModel(wanted) => {
                let target = wanted.or_else(|| own_model.clone());
                next_model = target.filter(|t| current_model.as_deref() != Some(t.as_str()));
            }
            SessionCommand::Steer { id, text } => {
                let running = lock(turn).id.clone();
                let Some(turn_id) = running else {
                    emit.send(SessionEvent::Steered { id, injected: false });
                    continue;
                };
                let reply = conn.request("turn/steer", steer_params(&thread_id, &turn_id, &text));
                let emit = emit.clone();
                // Codex refuses it once that turn is over (`expectedTurnId` no longer matches).
                thread::spawn(move || match wait(reply) {
                    Err(e) if e == crate::rpc::PROGRAM_STOPPED => {}
                    Ok(_) => emit.send(SessionEvent::Steered { id, injected: true }),
                    Err(e) => {
                        tracing::info!("Codex did not take the steering: {e}");
                        emit.send(SessionEvent::Steered { id, injected: false });
                    }
                });
            }
        }
    }
}

/// `turn/steer`: more input for the turn under way, which must still be `turn_id`.
fn steer_params(thread_id: &str, turn_id: &str, text: &str) -> Value {
    json!({
        "threadId": thread_id,
        "expectedTurnId": turn_id,
        "input": [{ "type": "text", "text": text, "text_elements": [] }],
    })
}

fn model_options(list: &Value) -> Vec<ModelOption> {
    list.get("data")
        .and_then(Value::as_array)
        .map(|models| {
            models
                .iter()
                .filter(|m| m.get("hidden").and_then(Value::as_bool) != Some(true))
                .filter_map(|m| {
                    let id = m.get("model").or_else(|| m.get("id")).and_then(Value::as_str)?.to_string();
                    let name = m.get("displayName").and_then(Value::as_str).unwrap_or(&id).to_string();
                    Some(ModelOption { id, name })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One message from Codex: a request to us, a notification, or a reply to our request.
fn dispatch(conn: &Conn, emit: &Emit, turn: &Mutex<Turn>, msg: &Value) {
    let method = msg.get("method").and_then(Value::as_str);
    let params = msg.get("params").unwrap_or(&Value::Null);
    match (method, msg.get("id")) {
        (Some(method), Some(id)) => match approval(method, params, id) {
            Some(request) => emit.send(SessionEvent::PermissionRequest(request)),
            None => {
                tracing::warn!(method, "Codex sent an unsupported request");
                let _ = conn.respond_error(id, -32601, &format!("Rtveli does not support `{method}`"));
            }
        },
        (Some(method), None) => {
            for event in notification(method, params, turn) {
                emit.send(event);
            }
        }
        (None, Some(id)) => conn.resolve(id, msg),
        _ => {}
    }
}

/// A Codex approval request as a permission question; `None` for requests Rtveli can't answer.
fn approval(method: &str, params: &Value, id: &Value) -> Option<PermissionRequest> {
    let text = |key: &str| params.get(key).and_then(Value::as_str).filter(|s| !s.is_empty());
    let title = match method {
        "item/commandExecution/requestApproval" => match text("command") {
            Some(command) => format!("Run `{command}`"),
            None => "Run a command".to_string(),
        },
        "item/fileChange/requestApproval" => match text("grantRoot") {
            Some(root) => format!("Change files in {root}"),
            None => "Change files".to_string(),
        },
        _ => return None,
    };
    let title = match text("reason") {
        Some(reason) => format!("{title} ({reason})"),
        None => title,
    };
    let option = |id: &str, name: &str, kind| PermissionOption { id: id.into(), name: name.into(), kind };
    Some(PermissionRequest {
        request_id: RequestId(id.clone()),
        title,
        options: vec![
            option("accept", "Allow once", PermissionKind::AllowOnce),
            option("acceptForSession", "Allow for this session", PermissionKind::AllowAlways),
            option("decline", "Reject", PermissionKind::RejectOnce),
        ],
        mcp_server: None,
        tool_kind: None,
        paths: Vec::new(),
    })
}

/// What a Codex notification means for the session.
fn notification(method: &str, params: &Value, turn: &Mutex<Turn>) -> Vec<SessionEvent> {
    let text = |pointer: &str| params.pointer(pointer).and_then(Value::as_str).unwrap_or_default().to_string();
    match method {
        "item/agentMessage/delta" => {
            lock(turn).streamed.insert(text("/itemId"));
            vec![SessionEvent::MessageChunk(text("/delta"))]
        }
        "item/reasoning/summaryTextDelta" => vec![SessionEvent::ThoughtChunk(text("/delta"))],
        // A turn Rtveli didn't start with `turn/start` (a compaction) is known from here, so it
        // can be stopped.
        "turn/started" => {
            let mut turn = lock(turn);
            if turn.id.is_none() {
                turn.id = params.pointer("/turn/id").and_then(Value::as_str).map(String::from);
            }
            Vec::new()
        }
        "item/started" => item(params.get("item").unwrap_or(&Value::Null), true, turn),
        "item/completed" => item(params.get("item").unwrap_or(&Value::Null), false, turn),
        "turn/plan/updated" => {
            let steps = params.get("plan").and_then(Value::as_array).cloned().unwrap_or_default();
            let steps: Vec<rtveli_model::PlanStep> = steps
                .iter()
                .filter_map(|s| {
                    let status = s.get("status").and_then(Value::as_str).map(rtveli_model::StepStatus::from_agent);
                    Some(rtveli_model::PlanStep {
                        text: s.get("step")?.as_str()?.to_string(),
                        status: status.unwrap_or_default(),
                    })
                })
                .collect();
            if steps.is_empty() { Vec::new() } else { vec![SessionEvent::Plan(steps)] }
        }
        "account/rateLimits/updated" => {
            let windows = crate::plan_usage::from_codex(params.get("rateLimits").unwrap_or(&Value::Null));
            if windows.is_empty() { Vec::new() } else { vec![SessionEvent::PlanUsage(windows)] }
        }
        "thread/tokenUsage/updated" => {
            let used = params.pointer("/tokenUsage/last/totalTokens").and_then(Value::as_u64);
            let size = params.pointer("/tokenUsage/modelContextWindow").and_then(Value::as_u64);
            let mut events = match (used, size) {
                (Some(used), Some(size)) => vec![SessionEvent::Usage { used, size }],
                _ => Vec::new(),
            };
            // `last` is the model call just made; a turn's calls add up to the turn.
            let last =
                |key: &str| params.pointer(&format!("/tokenUsage/last/{key}")).and_then(Value::as_u64).unwrap_or(0);
            let tokens = rtveli_model::Tokens {
                input: last("inputTokens"),
                output: last("outputTokens"),
                cached: last("cachedInputTokens"),
            };
            if !tokens.is_empty() {
                events.push(SessionEvent::Tokens(tokens));
            }
            events
        }
        "error" if params.get("willRetry").and_then(Value::as_bool) != Some(true) => {
            lock(turn).failed = true;
            let kind = params.pointer("/error/codexErrorInfo").and_then(Value::as_str);
            vec![error_event(&error_message(params.get("error").unwrap_or(&Value::Null)), kind)]
        }
        "turn/completed" => {
            let mut turn = lock(turn);
            turn.id = None;
            let status = params.pointer("/turn/status").and_then(Value::as_str).unwrap_or("completed");
            let mut events = Vec::new();
            if status == "failed" && !turn.failed {
                let error = params.pointer("/turn/error").unwrap_or(&Value::Null);
                let kind = error.get("codexErrorInfo").and_then(Value::as_str);
                events.push(error_event(&error_message(error), kind));
            }
            let stop_reason = match status {
                "interrupted" => "cancelled",
                "failed" => "error",
                _ => "end_turn",
            };
            events.push(SessionEvent::TurnEnded { stop_reason: stop_reason.into() });
            events
        }
        _ => Vec::new(),
    }
}

/// A thread item as a tool call (started) or its update (completed).
fn item(item: &Value, started: bool, turn: &Mutex<Turn>) -> Vec<SessionEvent> {
    let text = |key: &str| item.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let id = text("id");
    let status = match item.get("status").and_then(Value::as_str) {
        Some("completed") => ToolStatus::Completed,
        Some("failed" | "declined") => ToolStatus::Failed,
        _ if started => ToolStatus::InProgress,
        _ => ToolStatus::Completed,
    };
    let mut input = None;
    let mut output = None;
    let (title, kind, edits) = match item.get("type").and_then(Value::as_str) {
        Some("commandExecution") => {
            input = Some(text("command")).filter(|c| !c.is_empty());
            output = Some(text("aggregatedOutput")).filter(|o| !o.trim().is_empty());
            (format!("Run `{}`", text("command")), "execute", Vec::new())
        }
        Some("fileChange") => {
            let changes = item.get("changes").and_then(Value::as_array).cloned().unwrap_or_default();
            let edits: Vec<FileEdit> = changes
                .iter()
                .filter_map(|c| Some(FileEdit::patch(c.get("path")?.as_str()?, c.get("diff")?.as_str()?)))
                .collect();
            let names: Vec<String> = edits
                .iter()
                .map(|e| Path::new(&e.path).file_name().map_or(e.path.clone(), |n| n.to_string_lossy().into_owned()))
                .collect();
            (format!("Edit {}", names.join(", ")), "edit", edits)
        }
        Some("mcpToolCall") => (format!("mcp__{}__{}", text("server"), text("tool")), "other", Vec::new()),
        Some("webSearch") => (format!("Search the web: {}", text("query")), "fetch", Vec::new()),
        // Codex compacting the thread, asked to or because it reached its own limit. It says no
        // token counts: the next usage report does.
        Some("contextCompaction") if started => return vec![SessionEvent::Compacting],
        Some("contextCompaction") => return vec![SessionEvent::Compacted { before: None, after: None }],
        Some("agentMessage") if !started => {
            // Normally streamed as deltas; a message that wasn't arrives whole.
            let message = text("text");
            if lock(turn).streamed.contains(&id) || message.is_empty() {
                return Vec::new();
            }
            return vec![SessionEvent::MessageChunk(message)];
        }
        _ => return Vec::new(),
    };
    if started {
        let output = output.map(|o| ToolCall::keep_output(&o));
        vec![SessionEvent::ToolCall(ToolCall { call_id: id, title, kind: kind.into(), status, edits, input, output })]
    } else {
        vec![SessionEvent::ToolCallUpdate(ToolCallUpdate {
            call_id: id,
            title: Some(title),
            status: Some(status),
            edits,
            input,
            output,
        })]
    }
}

fn error_message(error: &Value) -> String {
    let message = error.get("message").and_then(Value::as_str).unwrap_or("Codex failed.");
    match error.get("additionalDetails").and_then(Value::as_str).filter(|d| !d.is_empty()) {
        Some(details) => format!("{message} {details}"),
        None => message.to_string(),
    }
}

/// An error, or a limit when Codex says so (or the message does).
fn error_event(message: &str, kind: Option<&str>) -> SessionEvent {
    if kind.is_some_and(|k| LIMIT_KINDS.contains(&k)) || is_limit_error(message) {
        SessionEvent::LimitReached(message.to_string())
    } else {
        SessionEvent::Error(message.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events(method: &str, params: Value) -> Vec<SessionEvent> {
        notification(method, &params, &Mutex::new(Turn::default()))
    }

    #[test]
    fn deltas_stream_and_turns_end_with_their_status() {
        assert_eq!(
            events("item/agentMessage/delta", json!({ "itemId": "m1", "delta": "Hi" })),
            [SessionEvent::MessageChunk("Hi".into())]
        );
        let done = |status: &str| events("turn/completed", json!({ "turn": { "id": "t", "status": status } }));
        assert_eq!(done("completed"), [SessionEvent::TurnEnded { stop_reason: "end_turn".into() }]);
        assert_eq!(done("interrupted"), [SessionEvent::TurnEnded { stop_reason: "cancelled".into() }]);
    }

    #[test]
    fn a_compaction_is_its_own_turn_and_can_be_stopped() {
        let turn = Mutex::new(Turn::default());
        notification("turn/started", &json!({ "threadId": "th", "turn": { "id": "t9" } }), &turn);
        assert_eq!(lock(&turn).id.as_deref(), Some("t9"), "a turn Rtveli didn't start is known, to stop it");
        let item =
            |method: &str| notification(method, &json!({ "item": { "type": "contextCompaction", "id": "c1" } }), &turn);
        assert_eq!(item("item/started"), [SessionEvent::Compacting]);
        assert_eq!(item("item/completed"), [SessionEvent::Compacted { before: None, after: None }]);
    }

    #[test]
    fn each_model_call_reports_what_it_spent() {
        let update = json!({ "tokenUsage": {
            "last": { "inputTokens": 900, "cachedInputTokens": 400, "outputTokens": 120, "totalTokens": 1020 },
            "total": { "inputTokens": 5000, "cachedInputTokens": 900, "outputTokens": 700, "totalTokens": 5700 },
            "modelContextWindow": 272000 } });
        assert_eq!(
            events("thread/tokenUsage/updated", update),
            [
                SessionEvent::Usage { used: 1020, size: 272000 },
                SessionEvent::Tokens(rtveli_model::Tokens { input: 900, output: 120, cached: 400 }),
            ]
        );
    }

    #[test]
    fn usage_limits_are_limits_and_other_failures_are_errors() {
        let limit = events(
            "error",
            json!({ "willRetry": false,
            "error": { "message": "You've hit your usage limit.", "codexErrorInfo": "usageLimitExceeded" } }),
        );
        assert_eq!(limit, [SessionEvent::LimitReached("You've hit your usage limit.".into())]);
        let model = events(
            "error",
            json!({ "willRetry": false,
            "error": { "message": "The 'x' model is not supported.", "codexErrorInfo": "modelNotFound" } }),
        );
        assert_eq!(model, [SessionEvent::Error("The 'x' model is not supported.".into())]);
        assert!(events("error", json!({ "willRetry": true, "error": { "message": "retrying" } })).is_empty());

        // A failed turn whose error already came reports it once.
        let turn = Mutex::new(Turn { failed: true, ..Turn::default() });
        let failed = json!({ "turn": { "status": "failed", "error": { "message": "boom" } } });
        assert_eq!(
            notification("turn/completed", &failed, &turn),
            [SessionEvent::TurnEnded { stop_reason: "error".into() }]
        );
    }

    #[test]
    fn items_become_tool_calls_with_patches() {
        let turn = Mutex::new(Turn::default());
        let command =
            json!({ "type": "commandExecution", "id": "c1", "command": "python3 -m unittest", "status": "inProgress" });
        let started = item(&command, true, &turn);
        let [SessionEvent::ToolCall(call)] = started.as_slice() else { panic!("{started:?}") };
        assert_eq!(
            (call.title.as_str(), call.kind.as_str(), call.status),
            ("Run `python3 -m unittest`", "execute", ToolStatus::InProgress)
        );

        let change = json!({ "type": "fileChange", "id": "f1", "status": "completed", "changes": [
            { "path": "/w/calc.py", "kind": { "type": "update" }, "diff": "@@ -1 +1 @@\n-a\n+b\n" } ] });
        let completed = item(&change, false, &turn);
        let [SessionEvent::ToolCallUpdate(update)] = completed.as_slice() else { panic!("{completed:?}") };
        assert_eq!(update.title.as_deref(), Some("Edit calc.py"));
        assert_eq!(update.edits, [FileEdit::patch("/w/calc.py", "@@ -1 +1 @@\n-a\n+b\n")]);
    }

    #[test]
    fn approvals_offer_codex_decisions() {
        let request = approval(
            "item/commandExecution/requestApproval",
            &json!({ "command": "rm -rf build", "reason": "outside the sandbox" }),
            &json!(9),
        )
        .unwrap_or_else(|| panic!("no request"));
        assert_eq!(request.title, "Run `rm -rf build` (outside the sandbox)");
        assert_eq!(
            request.options.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(),
            ["accept", "acceptForSession", "decline"]
        );
        assert!(approval("item/tool/requestUserInput", &json!({}), &json!(1)).is_none());
    }

    #[test]
    fn threads_get_the_folder_model_and_mcp_servers() {
        let server = McpServer::Stdio {
            name: "rtveli".into(),
            command: "/bin/rtveli".into(),
            args: vec!["--mcp".into()],
            env: vec![("RTVELI_HUB_TOKEN".into(), "t".into())].into(),
        };
        let remote = McpServer::Http {
            name: "docs".into(),
            url: "https://mcp.example.com/mcp".into(),
            headers: crate::Env::default(),
        };
        let signed = McpServer::Http {
            name: "github".into(),
            url: "https://api.githubcopilot.com/mcp/".into(),
            headers: crate::Env::new([("Authorization".to_string(), "Bearer ghp-1".to_string())]),
        };
        let params = thread_start_params(
            Path::new("/w"),
            Some("gpt-6-luna"),
            Some(Effort::Max),
            &[server, remote, signed],
            Access::AskFirst,
        );
        assert_eq!(params["config"]["mcp_servers"]["docs"]["url"], "https://mcp.example.com/mcp");
        assert!(params["config"]["mcp_servers"]["docs"].get("http_headers").is_none());
        assert_eq!(params["config"]["mcp_servers"]["github"]["http_headers"]["Authorization"], "Bearer ghp-1");
        assert_eq!(params["config"]["model_reasoning_effort"], "xhigh");
        assert_eq!(params["model"], "gpt-6-luna");
        assert_eq!(params["config"]["mcp_servers"]["rtveli"]["args"], json!(["--mcp"]));
        assert_eq!(params["config"]["mcp_servers"]["rtveli"]["env"]["RTVELI_HUB_TOKEN"], "t");
        assert!(params["config"]["mcp_servers"]["rtveli"].get("tool_timeout_sec").is_none());
        let plain = thread_start_params(Path::new("/w"), None, None, &[], Access::AskFirst);
        assert!(plain.get("model").is_none() && plain["config"].get("model_reasoning_effort").is_none());
    }

    #[test]
    fn each_access_has_its_approval_policy_and_sandbox() {
        let thread = |access| {
            let params = thread_start_params(Path::new("/w"), None, None, &[], access);
            (params["approvalPolicy"].clone(), params["sandbox"].clone())
        };
        // What Rtveli always asked for: Codex's own default.
        assert_eq!(thread(Access::AskFirst), (json!("on-request"), json!("workspace-write")));
        assert_eq!(thread(Access::WorkspaceOnly), (json!("on-request"), json!("workspace-write")));
        assert_eq!(thread(Access::FullAccess), (json!("never"), json!("danger-full-access")));
        // A turn that changes it says so; one that plans only reads, whatever the access.
        assert_eq!(
            turn_policy(policy(Access::FullAccess, false)),
            (json!("never"), json!({ "type": "dangerFullAccess" }))
        );
        assert_eq!(turn_policy(policy(Access::FullAccess, true)), (json!("on-request"), json!({ "type": "readOnly" })));
        assert_eq!(
            turn_policy(policy(Access::WorkspaceOnly, false)),
            (json!("on-request"), json!({ "type": "workspaceWrite" }))
        );
    }

    #[test]
    fn steering_names_the_turn_it_is_for() {
        let params = steer_params("th1", "tu7", "Use the blue one.");
        assert_eq!(
            params,
            json!({ "threadId": "th1", "expectedTurnId": "tu7",
                "input": [{ "type": "text", "text": "Use the blue one.", "text_elements": [] }] })
        );
    }

    #[test]
    fn browse_may_wait_for_the_person_longer_than_codexs_minute() {
        let browse = crate::browse::server("/bin/browse".into());
        let params = thread_start_params(Path::new("/w"), None, None, &[browse], Access::AskFirst);
        assert_eq!(params["config"]["mcp_servers"]["browse"]["tool_timeout_sec"], 660);
    }
}
