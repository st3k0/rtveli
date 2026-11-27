//! A client for the Agent Client Protocol (ACP, protocol version 1): JSON-RPC 2.0 over the agent
//! program's stdin and stdout, one JSON message per line. Spec: <https://agentclientprotocol.com>.
//!
//! The program runs under [`Program`] (reader and stderr threads); a driver thread does the
//! handshake (signing in if the agent asks), opens the session, selects the model, and then turns
//! commands into requests. Nothing here blocks the caller.

mod parse;

use std::io;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;

use rtveli_model::{Effort, ModelOption};
use serde_json::{Value, json};

pub use self::parse::{compact_command, compaction_of, parse_permission, parse_update};
use crate::limits::is_limit_error;
use crate::process::{Program, lock};
use crate::rpc::{Conn, wait};
use crate::session::Emit;
use crate::{AcpLaunch, McpServer, Session, SessionCommand, SessionEvent, Wake};

pub const PROTOCOL_VERSION: u64 = 1;

/// Start the agent program and open a session in `launch.cwd`.
pub(crate) fn spawn(launch: &AcpLaunch, wake: Wake) -> io::Result<Session> {
    let (event_tx, events) = mpsc::channel();
    let emit = Emit::new(event_tx, wake);
    let (commands, command_rx) = mpsc::channel();
    // The command the agent lists for compacting, once it says: read as updates arrive, used by
    // the driver when asked to compact.
    let compact = Arc::new(Mutex::new(None));
    let listed = compact.clone();
    let program =
        Program::start(&launch.program, &launch.args, &launch.cwd, &launch.env, &emit, move |conn, emit, msg| {
            dispatch(conn, emit, &listed, msg);
        })?;
    let setup = Setup {
        cwd: program.cwd.clone(),
        mcp_servers: launch.mcp_servers.iter().map(mcp_server_json).collect(),
        model: launch.model.clone(),
        effort: launch.effort,
        resume: launch.resume.clone(),
    };
    let conn = program.conn.clone();
    thread::Builder::new()
        .name("acp-driver".into())
        .spawn(move || drive(&conn, &emit, &setup, &compact, &command_rx))?;
    Ok(Session::new(events, commands, program.killer()))
}

#[derive(Clone)]
struct Setup {
    cwd: std::path::PathBuf,
    mcp_servers: Vec<Value>,
    model: Option<String>,
    effort: Option<Effort>,
    resume: Option<String>,
}

/// `setup` without the MCP servers reached at an address, saying which were left out.
fn without_addresses(setup: &Setup, emit: &Emit) -> Setup {
    let (kept, left): (Vec<Value>, Vec<Value>) =
        setup.mcp_servers.iter().cloned().partition(|s| s.get("type").and_then(Value::as_str) != Some("http"));
    if !left.is_empty() {
        let names: Vec<&str> = left.iter().filter_map(|s| s.get("name").and_then(Value::as_str)).collect();
        emit.send(SessionEvent::Notice(format!(
            "This agent can't reach MCP servers at an address, so it works without {}. Give it a command that starts the server instead.",
            names.join(", ")
        )));
    }
    Setup { mcp_servers: kept, ..setup.clone() }
}

/// An MCP server as ACP's `session/new` takes it.
fn mcp_server_json(server: &McpServer) -> Value {
    match server {
        McpServer::Stdio { name, command, args, env } => json!({
            "name": name,
            "command": command.to_string_lossy(),
            "args": args,
            "env": env.iter().map(|(name, value)| json!({ "name": name, "value": value })).collect::<Vec<_>>(),
        }),
        McpServer::Http { name, url, headers } => json!({
            "type": "http",
            "name": name,
            "url": url,
            "headers": headers.iter().map(|(name, value)| json!({ "name": name, "value": value })).collect::<Vec<_>>(),
        }),
    }
}

/// Handshake, open a session, then turn commands into requests until the session is dropped.
fn drive(
    conn: &Arc<Conn>,
    emit: &Emit,
    setup: &Setup,
    compact: &Mutex<Option<String>>,
    commands: &Receiver<SessionCommand>,
) {
    emit.send(SessionEvent::Starting);
    let init = json!({
        "protocolVersion": PROTOCOL_VERSION,
        // The agent uses its own file and terminal tools; Rtveli serves neither yet.
        "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
        "clientInfo": { "name": "rtveli", "version": env!("CARGO_PKG_VERSION") },
    });
    let (auth_methods, can_resume, reaches_addresses, steers) = match wait(conn.request("initialize", init)) {
        Ok(reply) => (
            reply.get("authMethods").and_then(Value::as_array).cloned().unwrap_or_default(),
            reply.pointer("/agentCapabilities/sessionCapabilities/resume").is_some(),
            reply.pointer("/agentCapabilities/mcpCapabilities/http").and_then(Value::as_bool) == Some(true),
            takes_steering(&reply),
        ),
        Err(e) => return emit.send(SessionEvent::Error(format!("The agent did not start: {e}"))),
    };
    // Servers reached at an address only go to agents that say they can reach them.
    let setup = &if reaches_addresses { setup.clone() } else { without_addresses(setup, emit) };
    // The session it had, if it can pick it up again; else a new one.
    let resumed = match (&setup.resume, can_resume) {
        (Some(id), true) => resume_session(conn, setup, id),
        _ => None,
    };
    let (reply, session_id, resumed) = match resumed {
        Some((reply, id)) => (reply, id, true),
        None => {
            let reply = match open_session(conn, emit, setup, &auth_methods) {
                Ok(reply) => reply,
                Err(e) => return emit.send(SessionEvent::Error(format!("Could not open a session: {e}"))),
            };
            let Some(id) = reply.get("sessionId").and_then(Value::as_str).map(String::from) else {
                return emit.send(SessionEvent::Error("The agent opened no session.".into()));
            };
            (reply, id, false)
        }
    };
    let mut model = choose_model(conn, emit, &session_id, &reply, setup.model.as_deref());
    let mut mode = Mode::of(&reply);
    if let Some(effort) = setup.effort {
        choose_effort(conn, emit, &session_id, &reply, effort);
    }
    emit.send(SessionEvent::Ready { session_id: session_id.clone(), resumed });

    for command in commands {
        match command {
            SessionCommand::Prompt(text) => prompt(conn, emit, &session_id, &text),
            // ACP runs an agent's commands as prompts that start with them.
            SessionCommand::Compact(_) => match lock(compact).clone() {
                Some(command) => prompt(conn, emit, &session_id, &format!("/{command}")),
                None => {
                    emit.send(SessionEvent::CompactFailed("This agent has no command to compact its context.".into()));
                    emit.send(SessionEvent::TurnEnded { stop_reason: "error".into() });
                }
            },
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
            SessionCommand::UseModel(wanted) => model.switch(conn, emit, &session_id, wanted),
            SessionCommand::ReadOnly(on) => mode.read_only(conn, emit, &session_id, on),
            SessionCommand::Steer { id, text } if steers => {
                // If the turn ended meanwhile, the agent leaves the words to us (`promptRequired`)
                // rather than starting a turn of its own we'd know nothing about.
                let params = json!({
                    "sessionId": session_id,
                    "prompt": [{ "type": "text", "text": text }],
                    "_meta": { "steering": { "idleBehavior": "promptRequired" } },
                });
                let reply = conn.request(STEER_METHOD, params);
                let emit = emit.clone();
                // Off this thread, like a prompt: permission answers and cancels still go through.
                thread::spawn(move || match wait(reply) {
                    Err(e) if e == crate::rpc::PROGRAM_STOPPED => {}
                    Ok(r) => emit.send(SessionEvent::Steered { id, injected: steer_injected(&r) }),
                    Err(e) => {
                        tracing::info!("the agent did not take the steering: {e}");
                        emit.send(SessionEvent::Steered { id, injected: false });
                    }
                });
            }
            SessionCommand::Steer { id, .. } => emit.send(SessionEvent::Steered { id, injected: false }),
        }
    }
}

/// Send a prompt; its turn's end (or failure) comes as events.
fn prompt(conn: &Arc<Conn>, emit: &Emit, session_id: &str, text: &str) {
    let prompt = json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": text }] });
    let reply = conn.request("session/prompt", prompt);
    let emit = emit.clone();
    // The reply only comes when the whole turn ends: wait off this thread so permission
    // answers and cancels still get through meanwhile.
    thread::spawn(move || match wait(reply) {
        Ok(r) => {
            if let Some(tokens) = parse::tokens_of(&r) {
                emit.send(SessionEvent::Tokens(tokens));
            }
            let stop = r.get("stopReason").and_then(Value::as_str).unwrap_or("end_turn");
            emit.send(SessionEvent::TurnEnded { stop_reason: stop.into() });
        }
        // The program stopped: its exit tells the rest.
        Err(e) if e == crate::rpc::PROGRAM_STOPPED => {}
        Err(e) => {
            emit.send(if is_limit_error(&e) { SessionEvent::LimitReached(e) } else { SessionEvent::Error(e) });
            emit.send(SessionEvent::TurnEnded { stop_reason: "error".into() });
        }
    });
}

/// The ACP steering extension's request: words for the turn under way, instead of a prompt that
/// waits behind it. Agents that have it say so in `initialize` (`_meta.steering.supported`).
const STEER_METHOD: &str = "_session/steering";

/// Whether the agent's `initialize` answer says it takes [`STEER_METHOD`].
fn takes_steering(reply: &Value) -> bool {
    reply.pointer("/_meta/steering/supported").and_then(Value::as_bool) == Some(true)
}

/// Whether a [`STEER_METHOD`] answer means the words went into the running turn.
fn steer_injected(reply: &Value) -> bool {
    reply.get("outcome").and_then(Value::as_str) == Some("injected")
}

/// The session's modes, where the agent has a `plan` one to look without changing anything.
struct Mode {
    /// The mode it opened in, to go back to.
    own: Option<String>,
    plan: Option<String>,
    current: Option<String>,
}

impl Mode {
    fn of(reply: &Value) -> Mode {
        let modes = reply.get("modes");
        let own = modes.and_then(|m| m.get("currentModeId")).and_then(Value::as_str).map(String::from);
        let plan = modes
            .and_then(|m| m.get("availableModes"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|m| m.get("id").and_then(Value::as_str))
            .find(|id| id.eq_ignore_ascii_case("plan"))
            .map(String::from);
        Mode { current: own.clone(), own, plan }
    }

    fn read_only(&mut self, conn: &Conn, emit: &Emit, session_id: &str, on: bool) {
        let wanted = if on { self.plan.clone() } else { self.own.clone() };
        let Some(wanted) = wanted.filter(|w| self.current.as_deref() != Some(w.as_str())) else { return };
        match wait(conn.request("session/set_mode", json!({ "sessionId": session_id, "modeId": wanted }))) {
            Ok(_) => self.current = Some(wanted),
            Err(e) => emit.send(SessionEvent::Error(format!("Could not switch the agent's mode to {wanted}: {e}"))),
        }
    }
}

/// The session's model: the agent's own, and the one selected now.
struct Model {
    config_id: String,
    /// The agent's own: the one it was given, else the session's first.
    own: Option<String>,
    current: Option<String>,
    offered: Vec<String>,
}

impl Model {
    /// Select `wanted` for the prompts that follow, or the agent's own for `None`.
    fn switch(&mut self, conn: &Conn, emit: &Emit, session_id: &str, wanted: Option<String>) {
        let Some(target) = wanted.or_else(|| self.own.clone()) else { return };
        if self.current.as_deref() == Some(target.as_str()) {
            return;
        }
        if !self.offered.is_empty() && !self.offered.contains(&target) {
            emit.send(SessionEvent::Error(format!(
                "This agent has no model called {target}. It offers: {}.",
                self.offered.join(", ")
            )));
            return;
        }
        let params = json!({ "sessionId": session_id, "configId": self.config_id, "value": target });
        match wait(conn.request("session/set_config_option", params)) {
            Ok(_) => self.current = Some(target),
            Err(e) => emit.send(SessionEvent::Error(format!("Could not switch to the model {target}: {e}"))),
        }
    }
}

/// `session/resume`: the session `id` again, with its conversation, if the agent still has it.
fn resume_session(conn: &Conn, setup: &Setup, id: &str) -> Option<(Value, String)> {
    let request = json!({ "sessionId": id, "cwd": setup.cwd.to_string_lossy(), "mcpServers": setup.mcp_servers });
    match wait(conn.request("session/resume", request)) {
        Ok(reply) => Some((reply, id.to_string())),
        Err(e) => {
            tracing::info!(session = id, "could not resume the session, opening a new one: {e}");
            None
        }
    }
}

/// `session/new`; if the agent wants a sign-in first, sign in with its first method (the user
/// finishes it, often in a browser) and try once more.
fn open_session(conn: &Conn, emit: &Emit, setup: &Setup, auth_methods: &[Value]) -> Result<Value, String> {
    let request = || json!({ "cwd": setup.cwd.to_string_lossy(), "mcpServers": setup.mcp_servers });
    match wait(conn.request("session/new", request())) {
        Err(e) if needs_sign_in(&e) && !auth_methods.is_empty() => {
            let method = &auth_methods[0];
            let id = method.get("id").and_then(Value::as_str).unwrap_or_default();
            let name = method.get("name").and_then(Value::as_str).unwrap_or(id);
            emit.send(SessionEvent::Notice(format!(
                "The agent needs you to sign in ({name}). Finish it in the window or browser tab that opens."
            )));
            wait(conn.request("authenticate", json!({ "methodId": id })))
                .map_err(|e| format!("Sign-in failed: {e}"))?;
            wait(conn.request("session/new", request()))
        }
        other => other,
    }
}

fn needs_sign_in(error: &str) -> bool {
    let error = error.to_lowercase();
    ["auth", "sign in", "log in", "login", "api key", "credentials"].iter().any(|w| error.contains(w))
}

/// Report the models the session offers, and select `wanted` through the `model` config option.
/// Returns where the session's model stands, for switching it later.
fn choose_model(conn: &Conn, emit: &Emit, session_id: &str, reply: &Value, wanted: Option<&str>) -> Model {
    let option = reply
        .get("configOptions")
        .and_then(Value::as_array)
        .and_then(|options| options.iter().find(|o| o.get("category").and_then(Value::as_str) == Some("model")));
    let (config_id, models) = match option {
        Some(option) => {
            (option.get("id").and_then(Value::as_str).unwrap_or("model").to_string(), model_options(option))
        }
        None => ("model".into(), Vec::new()),
    };
    if !models.is_empty() {
        emit.send(SessionEvent::Models(models.clone()));
    }
    let first = option.and_then(|o| o.get("currentValue")).and_then(Value::as_str).map(String::from);
    let mut model = Model {
        config_id: config_id.clone(),
        own: first.clone(),
        current: first,
        offered: models.iter().map(|m| m.id.clone()).collect(),
    };
    let Some(wanted) = wanted else { return model };
    if !models.is_empty() && !models.iter().any(|m| m.id == wanted) {
        let known: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        emit.send(SessionEvent::Error(format!(
            "This agent has no model called {wanted}, so it uses its default. It offers: {}.",
            known.join(", ")
        )));
        return model;
    }
    let params = json!({ "sessionId": session_id, "configId": config_id, "value": wanted });
    match wait(conn.request("session/set_config_option", params)) {
        Ok(_) => {
            model.own = Some(wanted.to_string());
            model.current = Some(wanted.to_string());
        }
        Err(e) => emit.send(SessionEvent::Error(format!("Could not switch to the model {wanted}: {e}"))),
    }
    model
}

/// Select how hard the agent thinks through its `thought_level` config option. Agents without one
/// think as they do: nothing to say about it.
fn choose_effort(conn: &Conn, emit: &Emit, session_id: &str, reply: &Value, effort: Effort) {
    let Some((config_id, value)) = effort_choice(reply, effort) else { return };
    let params = json!({ "sessionId": session_id, "configId": config_id, "value": value });
    if let Err(e) = wait(conn.request("session/set_config_option", params)) {
        emit.send(SessionEvent::Error(format!("Could not set the effort to {}: {e}", effort.label())));
    }
}

/// The session's `thought_level` option and the value that means `effort`: the one named exactly
/// for it, else one whose name has the word, or for Max the highest there is (in any order).
fn effort_choice(reply: &Value, effort: Effort) -> Option<(String, String)> {
    let option = reply.get("configOptions")?.as_array()?.iter().find(|o| {
        o.get("category").and_then(Value::as_str) == Some("thought_level")
            || o.get("id").and_then(Value::as_str).is_some_and(|id| id.contains("effort") || id.contains("thinking"))
    })?;
    let config_id = option.get("id").and_then(Value::as_str)?.to_string();
    let values: Vec<(String, String)> = option
        .get("options")?
        .as_array()?
        .iter()
        .filter_map(|o| {
            let value = o.get("value").and_then(Value::as_str)?.to_string();
            let name = o.get("name").and_then(Value::as_str).unwrap_or(&value).to_lowercase();
            Some((value, name))
        })
        .collect();
    let word = effort.label().to_lowercase();
    let exact = values.iter().find(|(value, name)| value.to_lowercase() == word || *name == word);
    // "xhigh" has "high" in it: a level only says High when it isn't a higher one.
    let named = exact.or_else(|| values.iter().find(|(_, name)| name.contains(&word) && level(name) == level(&word)));
    let chosen = match (named, effort) {
        (Some((value, _)), _) => value.clone(),
        (None, Effort::Max) => values.iter().max_by_key(|(_, name)| level(name))?.0.clone(),
        (None, _) => return None,
    };
    Some((config_id, chosen))
}

/// How high a thought level's name says it is, for ordering levels an agent lists in any order.
fn level(name: &str) -> u8 {
    let name = name.to_lowercase();
    if name.contains("max") {
        5
    } else if name.contains("xhigh") || name.contains("extra") {
        4
    } else if name.contains("high") {
        3
    } else if name.contains("medium") || name.contains("med") {
        2
    } else if name.contains("low") || name.contains("minimal") {
        1
    } else {
        0
    }
}

fn model_options(option: &Value) -> Vec<ModelOption> {
    let options = option.get("options").and_then(Value::as_array).cloned().unwrap_or_default();
    options
        .iter()
        .filter_map(|o| {
            let id = o.get("value").and_then(Value::as_str)?.to_string();
            let name = o.get("name").and_then(Value::as_str).unwrap_or(&id).to_string();
            Some(ModelOption { id, name })
        })
        .collect()
}

/// One message from the agent: a request to us, a notification, or a reply to our request.
fn dispatch(conn: &Conn, emit: &Emit, compact: &Mutex<Option<String>>, msg: &Value) {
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
            let update = msg.pointer("/params/update").unwrap_or(&Value::Null);
            if let Some(command) = compact_command(update) {
                let first = lock(compact).replace(command).is_none();
                if first {
                    emit.send(SessionEvent::CanCompact);
                }
            }
            match compaction_of(update) {
                Some(event) => event.into_iter().for_each(|e| emit.send(e)),
                None => {
                    if let Some(event) = parse_update(update) {
                        emit.send(event);
                    }
                }
            }
            // Claude Code passes its plan's rate-limit events on with its usage updates.
            if let Some(window) =
                msg.pointer("/params/update/_meta/_claude~1rateLimit").and_then(crate::plan_usage::from_claude)
            {
                emit.send(SessionEvent::PlanUsage(vec![window]));
            }
        }
        (None, Some(id)) => conn.resolve(id, msg),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effort_picks_the_thought_level_named_for_it() {
        let reply = json!({ "configOptions": [
            { "id": "model", "category": "model", "options": [{ "value": "opus" }] },
            { "id": "effort", "category": "thought_level", "options": [
                { "value": "low", "name": "Low" }, { "value": "med", "name": "Medium" }, { "value": "hi", "name": "High" },
            ] },
        ] });
        assert_eq!(effort_choice(&reply, Effort::Medium), Some(("effort".into(), "med".into())));
        assert_eq!(effort_choice(&reply, Effort::High), Some(("effort".into(), "hi".into())));
        assert_eq!(effort_choice(&reply, Effort::Max), Some(("effort".into(), "hi".into())), "the highest there is");
        assert_eq!(effort_choice(&json!({ "configOptions": [] }), Effort::Low), None);
    }

    #[test]
    fn effort_reads_levels_listed_highest_first() {
        // As Grok Build lists them.
        let reply = json!({ "configOptions": [
            { "id": "reasoning_effort", "category": "thought_level", "options": [
                { "value": "xhigh" }, { "value": "high" }, { "value": "medium" }, { "value": "low" },
            ] },
        ] });
        let pick = |effort| effort_choice(&reply, effort).map(|(_, value)| value);
        assert_eq!(pick(Effort::High).as_deref(), Some("high"), "not xhigh");
        assert_eq!(pick(Effort::Max).as_deref(), Some("xhigh"), "the highest, wherever it is");
        assert_eq!(pick(Effort::Low).as_deref(), Some("low"));
    }

    #[test]
    fn model_options_come_from_the_sessions_config() {
        let option = json!({ "id": "model", "category": "model", "currentValue": "opus", "options": [
            { "value": "opus", "name": "Opus 5.5" }, { "value": "haiku" } ] });
        assert_eq!(
            model_options(&option),
            [
                ModelOption { id: "opus".into(), name: "Opus 5.5".into() },
                ModelOption { id: "haiku".into(), name: "haiku".into() }
            ]
        );
    }

    #[test]
    fn steering_goes_in_only_where_the_agent_says_it_takes_it() {
        assert!(takes_steering(&json!({ "protocolVersion": 1, "_meta": { "steering": { "supported": true } } })));
        assert!(!takes_steering(&json!({ "protocolVersion": 1, "agentCapabilities": {} })));
        assert!(steer_injected(&json!({ "outcome": "injected" })));
        assert!(!steer_injected(&json!({ "outcome": "promptRequired", "reason": "noRunningTurn" })));
        assert!(!steer_injected(&json!({ "outcome": "startedNewTurn" })));
    }

    #[test]
    fn sign_in_errors_are_recognised() {
        assert!(needs_sign_in("Gemini API key is missing or not configured."));
        assert!(needs_sign_in("Authentication required"));
        assert!(!needs_sign_in("No such directory"));
    }
}
