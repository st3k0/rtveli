//! A scripted ACP agent for tests and offline UI work. It echoes the prompt back in chunks, and:
//! - a prompt mentioning "permission" runs a pretend command that needs approval first;
//! - a prompt mentioning "edit" reports an edit to `notes.txt`, with its diff;
//! - a line starting `mcp <tool> <json arguments>` (not indented) calls that tool on the session's first MCP server,
//!   after asking permission the way Claude Code does, and says what the tool answered;
//! - a prompt containing `[slow]` takes 300 ms longer to finish;
//! - it offers the models `fake-1` (default) and `fake-2`; once one is chosen, replies end with
//!   `[model]`;
//! - started with `--limited`, every turn fails the way a plan out of credit does.
//!
//! Use it as an agent with the custom command `target/debug/fake_agent`.
//! `FAKE_AGENT_DELAY_MS=40` slows the chunks down so streaming is visible.

use std::io::{self, BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

const SESSION: &str = "fake-1";

struct Agent<W: Write> {
    out: W,
    delay: Duration,
}

impl<W: Write> Agent<W> {
    fn send(&mut self, msg: &Value) -> io::Result<()> {
        writeln!(self.out, "{msg}")?;
        self.out.flush()
    }

    fn reply(&mut self, id: &Value, result: Value) -> io::Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }

    fn update(&mut self, update: Value) -> io::Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": SESSION, "update": update } }))
    }

    fn say(&mut self, text: &str) -> io::Result<()> {
        self.update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": text } }))?;
        std::thread::sleep(self.delay);
        Ok(())
    }
}

fn main() -> io::Result<()> {
    let delay_ms = std::env::var("FAKE_AGENT_DELAY_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut agent = Agent { out: io::stdout().lock(), delay: Duration::from_millis(delay_ms) };
    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();
    let cwd = std::env::current_dir()?;
    let mut mcp_servers = Vec::new();
    let mut calls = 0;
    let mut model: Option<String> = None;
    let limited = std::env::args().any(|a| a == "--limited");
    eprintln!("fake agent ready");

    while let Some(line) = lines.next() {
        let Ok(msg) = serde_json::from_str::<Value>(&line?) else { continue };
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        match msg.get("method").and_then(Value::as_str) {
            Some("initialize") => {
                agent.reply(&id, json!({ "protocolVersion": 1, "agentCapabilities": {}, "authMethods": [] }))?;
            }
            Some("session/new") => {
                mcp_servers = msg.pointer("/params/mcpServers").and_then(Value::as_array).cloned().unwrap_or_default();
                agent.reply(&id, json!({ "sessionId": SESSION, "configOptions": [{
                    "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "fake-1",
                    "options": [{ "value": "fake-1", "name": "Fake One" }, { "value": "fake-2", "name": "Fake Two" }] }] }))?;
            }
            Some("session/set_config_option") => {
                model = msg.pointer("/params/value").and_then(Value::as_str).map(String::from);
                agent.reply(&id, json!({ "configOptions": [] }))?;
            }
            Some("session/prompt") => {
                let text = msg.pointer("/params/prompt/0/text").and_then(Value::as_str).unwrap_or("").to_string();
                if limited {
                    agent.say("Working on it.")?;
                    agent.send(&json!({ "jsonrpc": "2.0", "id": id, "error": {
                        "code": -32000, "message": "Claude AI usage limit reached|1794063600" } }))?;
                    continue;
                }
                agent.say("You said: ")?;
                agent.say(&text)?;
                if text.contains("edit") {
                    let path = cwd.join("notes.txt").to_string_lossy().into_owned();
                    agent.update(json!({ "sessionUpdate": "tool_call", "toolCallId": "e1", "title": "Edit notes.txt",
                        "kind": "edit", "status": "completed",
                        "content": [{ "type": "diff", "path": path, "oldText": "one\ntwo\n", "newText": "one\n2\nthree\n" }] }))?;
                }
                let mut stop = "end_turn";
                if text.contains("permission") {
                    stop = ask_permission(&mut agent, &mut lines)?;
                }
                for line in text.lines().filter_map(|l| l.strip_prefix("mcp ")) {
                    let (tool, arguments) = line.split_once(' ').unwrap_or((line, "{}"));
                    let arguments = serde_json::from_str(arguments).unwrap_or_else(|_| json!({}));
                    calls += 1;
                    let answer = match mcp_servers.first() {
                        Some(server) => call_tool(&mut agent, &mut lines, server, tool, arguments, calls)?,
                        None => "no MCP server".into(),
                    };
                    agent.say(&format!(" Tool said: {answer}"))?;
                }
                if let Some(model) = &model {
                    agent.say(&format!(" [{model}]"))?;
                }
                if text.contains("[slow]") {
                    std::thread::sleep(Duration::from_millis(300));
                }
                agent.reply(&id, json!({ "stopReason": stop }))?;
            }
            Some(_) if !id.is_null() => agent.send(
                &json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "unknown method" } }),
            )?,
            _ => {}
        }
    }
    Ok(())
}

/// Ask to run a pretend command and act on the answer. Returns the turn's stop reason.
fn ask_permission<W: Write>(
    agent: &mut Agent<W>,
    lines: &mut impl Iterator<Item = io::Result<String>>,
) -> io::Result<&'static str> {
    agent.update(json!({ "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Run `ls`", "kind": "execute", "status": "pending" }))?;
    let answer = ask(agent, lines, "perm-1", json!({ "toolCallId": "t1", "title": "Run `ls`" }))?;
    let (status, words, stop) = match answer.as_deref() {
        Some("allow") => ("completed", " Ran it.", "end_turn"),
        Some(_) => ("failed", " Skipped it.", "end_turn"),
        None => ("failed", "", "cancelled"),
    };
    agent.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": status }))?;
    if !words.is_empty() {
        agent.say(words)?;
    }
    Ok(stop)
}

/// Ask permission for `tool_call` and wait: `Some(option id)`, or `None` once cancelled.
fn ask<W: Write>(
    agent: &mut Agent<W>,
    lines: &mut impl Iterator<Item = io::Result<String>>,
    request_id: &str,
    tool_call: Value,
) -> io::Result<Option<String>> {
    agent.send(&json!({ "jsonrpc": "2.0", "id": request_id, "method": "session/request_permission", "params": {
        "sessionId": SESSION,
        "toolCall": tool_call,
        "options": [
            { "optionId": "allow", "name": "Allow once", "kind": "allow_once" },
            { "optionId": "reject", "name": "Reject", "kind": "reject_once" } ] } }))?;
    for line in lines.by_ref() {
        let Ok(reply) = serde_json::from_str::<Value>(&line?) else { continue };
        if reply.get("id") == Some(&json!(request_id)) {
            return Ok(reply.pointer("/result/outcome/optionId").and_then(Value::as_str).map(String::from));
        }
        if reply.get("method").and_then(Value::as_str) == Some("session/cancel") {
            return Ok(None);
        }
    }
    Ok(None)
}

/// Call `tool` on an MCP server the client gave us (stdio), the way a real agent would: report
/// the call, ask permission (naming the server in `_meta`, as Claude Code does), start the server,
/// handshake, call, and return the tool's text.
fn call_tool<W: Write>(
    agent: &mut Agent<W>,
    lines: &mut impl Iterator<Item = io::Result<String>>,
    server: &Value,
    tool: &str,
    arguments: Value,
    n: usize,
) -> io::Result<String> {
    let server_name = server["name"].as_str().unwrap_or("server");
    let call_id = format!("mcp-{n}");
    let title = format!("mcp__{server_name}__{tool}");
    agent.update(json!({ "sessionUpdate": "tool_call", "toolCallId": call_id, "title": title, "kind": "other", "status": "pending" }))?;
    let meta = json!({ "claudeCode": { "toolName": title, "mcpServer": { "name": server_name, "source": "client" } } });
    let answer =
        ask(agent, lines, &format!("perm-{call_id}"), json!({ "toolCallId": call_id, "title": title, "_meta": meta }))?;
    if answer.as_deref() != Some("allow") {
        agent.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": call_id, "status": "failed" }))?;
        return Ok("not allowed".into());
    }

    let mut command = Command::new(server["command"].as_str().unwrap_or_default());
    command.args(server["args"].as_array().into_iter().flatten().filter_map(Value::as_str));
    for var in server["env"].as_array().into_iter().flatten() {
        command.env(var["name"].as_str().unwrap_or_default(), var["value"].as_str().unwrap_or_default());
    }
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Ok("could not talk to the server".into());
    };
    for msg in [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "fake_agent", "version": "0" } } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": tool, "arguments": arguments } }),
    ] {
        writeln!(stdin, "{msg}")?;
    }
    stdin.flush()?;
    let mut result = Value::Null;
    for line in BufReader::new(stdout).lines() {
        let Ok(reply) = serde_json::from_str::<Value>(&line?) else { continue };
        if reply["id"] == json!(2) {
            result = reply["result"].clone();
            break;
        }
    }
    drop(stdin);
    let _ = child.wait();
    let failed = result["isError"].as_bool().unwrap_or(true);
    let status = if failed { "failed" } else { "completed" };
    agent.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": call_id, "status": status }))?;
    Ok(result.pointer("/content/0/text").and_then(Value::as_str).unwrap_or("(no answer)").to_string())
}
