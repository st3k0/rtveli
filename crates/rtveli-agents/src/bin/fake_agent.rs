//! A scripted ACP agent for tests and offline UI work. It echoes the prompt back in chunks, and:
//! - a prompt mentioning "permission" runs a pretend command that needs approval first;
//! - a prompt mentioning "edit" reports an edit to `notes.txt`, with its diff.
//!
//! Use it as an agent with the custom command `target/debug/fake_agent`.
//! `FAKE_AGENT_DELAY_MS=40` slows the chunks down so streaming is visible.

use std::io::{self, BufRead, Write};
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
    eprintln!("fake agent ready");

    while let Some(line) = lines.next() {
        let Ok(msg) = serde_json::from_str::<Value>(&line?) else { continue };
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        match msg.get("method").and_then(Value::as_str) {
            Some("initialize") => {
                agent.reply(&id, json!({ "protocolVersion": 1, "agentCapabilities": {}, "authMethods": [] }))?;
            }
            Some("session/new") => agent.reply(&id, json!({ "sessionId": SESSION }))?,
            Some("session/prompt") => {
                let text = msg.pointer("/params/prompt/0/text").and_then(Value::as_str).unwrap_or("").to_string();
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
    agent.send(&json!({ "jsonrpc": "2.0", "id": "perm-1", "method": "session/request_permission", "params": {
        "sessionId": SESSION,
        "toolCall": { "toolCallId": "t1", "title": "Run `ls`" },
        "options": [
            { "optionId": "allow", "name": "Allow once", "kind": "allow_once" },
            { "optionId": "reject", "name": "Reject", "kind": "reject_once" } ] } }))?;
    // Wait for our answer; a cancel ends the turn.
    let mut answer = None;
    for line in lines.by_ref() {
        let Ok(reply) = serde_json::from_str::<Value>(&line?) else { continue };
        if reply.get("id") == Some(&json!("perm-1")) {
            answer = reply.pointer("/result/outcome/optionId").and_then(Value::as_str).map(String::from);
            break;
        }
        if reply.get("method").and_then(Value::as_str) == Some("session/cancel") {
            break;
        }
    }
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
