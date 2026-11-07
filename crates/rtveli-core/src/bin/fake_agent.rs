//! A scripted ACP agent for tests and offline UI work: it echoes the prompt back in chunks, and
//! when the prompt mentions "permission" it runs a pretend command that needs approval first.
//!
//! `RTVELI_AGENT_CMD=target/debug/fake_agent cargo run -p rtveli-app`
//! `FAKE_AGENT_DELAY_MS=40` slows the chunks down so streaming is visible.

use std::io::{self, BufRead, Write};
use std::time::Duration;

use serde_json::{Value, json};

fn main() -> io::Result<()> {
    let delay = Duration::from_millis(std::env::var("FAKE_AGENT_DELAY_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(0));
    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();
    let mut out = io::stdout().lock();
    let mut send = |msg: Value| -> io::Result<()> {
        writeln!(out, "{msg}")?;
        out.flush()
    };
    eprintln!("fake agent ready");
    while let Some(line) = lines.next() {
        let Ok(msg) = serde_json::from_str::<Value>(&line?) else { continue };
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        match msg.get("method").and_then(Value::as_str) {
            Some("initialize") => send(json!({ "jsonrpc": "2.0", "id": id, "result": {
                "protocolVersion": 1, "agentCapabilities": {}, "authMethods": [] } }))?,
            Some("session/new") => send(json!({ "jsonrpc": "2.0", "id": id, "result": { "sessionId": "fake-1" } }))?,
            Some("session/prompt") => {
                let text = msg.pointer("/params/prompt/0/text").and_then(Value::as_str).unwrap_or("").to_string();
                let chunk = |t: &str| json!({ "jsonrpc": "2.0", "method": "session/update", "params": {
                    "sessionId": "fake-1", "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": t } } } });
                let update = |u: Value| json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "fake-1", "update": u } });
                for part in ["You said: ", text.as_str()] {
                    send(chunk(part))?;
                    std::thread::sleep(delay);
                }
                let mut stop = "end_turn";
                if text.contains("permission") {
                    send(update(json!({ "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Run `ls`", "kind": "execute", "status": "pending" })))?;
                    send(json!({ "jsonrpc": "2.0", "id": "perm-1", "method": "session/request_permission", "params": {
                        "sessionId": "fake-1",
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
                    let (status, words) = match answer.as_deref() {
                        Some("allow") => ("completed", " Ran it."),
                        Some(_) => ("failed", " Skipped it."),
                        None => {
                            stop = "cancelled";
                            ("failed", "")
                        }
                    };
                    send(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": status })))?;
                    if !words.is_empty() {
                        send(chunk(words))?;
                    }
                }
                send(json!({ "jsonrpc": "2.0", "id": id, "result": { "stopReason": stop } }))?;
            }
            Some(_) if !id.is_null() => send(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "unknown method" } }))?,
            _ => {}
        }
    }
    Ok(())
}
