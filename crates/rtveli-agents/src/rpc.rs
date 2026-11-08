//! JSON-RPC 2.0 over an agent program's stdin, one message per line: requests with replies,
//! notifications and responses. Shared by the ACP and Codex clients.

use std::collections::HashMap;
use std::io::{self, Write};
use std::process::ChildStdin;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};

use serde_json::{Value, json};

use crate::process::lock;

/// A request's result, or the error message to show.
pub(crate) type Reply = Result<Value, String>;

pub(crate) struct Conn {
    stdin: Mutex<ChildStdin>,
    next_id: Mutex<u64>,
    pending: Mutex<HashMap<u64, Sender<Reply>>>,
}

impl Conn {
    pub(crate) fn new(stdin: ChildStdin) -> Conn {
        Conn { stdin: Mutex::new(stdin), next_id: Mutex::new(0), pending: Mutex::new(HashMap::new()) }
    }

    fn send(&self, msg: &Value) -> io::Result<()> {
        let mut stdin = lock(&self.stdin);
        writeln!(stdin, "{msg}")?;
        stdin.flush()
    }

    /// Send a request; the receiver gets its result or error message.
    pub(crate) fn request(&self, method: &str, params: Value) -> Receiver<Reply> {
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

    /// Send a notification; `Value::Null` params are left out.
    pub(crate) fn notify(&self, method: &str, params: Value) -> io::Result<()> {
        let mut msg = json!({ "jsonrpc": "2.0", "method": method });
        if !params.is_null() {
            msg["params"] = params;
        }
        self.send(&msg)
    }

    pub(crate) fn respond(&self, id: &Value, result: Value) -> io::Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }

    pub(crate) fn respond_error(&self, id: &Value, code: i64, message: &str) -> io::Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }))
    }

    /// Route a reply to the request waiting for it.
    pub(crate) fn resolve(&self, id: &Value, msg: &Value) {
        let Some(tx) = id.as_u64().and_then(|id| lock(&self.pending).remove(&id)) else { return };
        let reply = match msg.get("error") {
            Some(err) => Err(error_text(err)),
            None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
        };
        let _ = tx.send(reply);
    }

    /// Fail every request still waiting, once the agent has gone.
    pub(crate) fn fail_pending(&self, why: &str) {
        for (_, tx) in lock(&self.pending).drain() {
            let _ = tx.send(Err(why.into()));
        }
    }
}

/// Why a request failed when the program went away. Its [`SessionEvent::Exited`] says so
/// already, so a turn waiting on it isn't reported as ending: the core decides what follows.
///
/// [`SessionEvent::Exited`]: crate::SessionEvent::Exited
pub(crate) const PROGRAM_STOPPED: &str = "the agent program stopped";

/// Block until a reply arrives; a dropped sender means the agent stopped.
pub(crate) fn wait(reply: Receiver<Reply>) -> Reply {
    reply.recv().unwrap_or_else(|_| Err(PROGRAM_STOPPED.into()))
}

/// The most specific message in a JSON-RPC error. Adapters often say "Internal error" and put the
/// real reason in `data.message`, sometimes as JSON with its own `error.message`.
pub(crate) fn error_text(error: &Value) -> String {
    let outer = error.get("message").and_then(Value::as_str).unwrap_or("unknown error");
    let Some(detail) = error.pointer("/data/message").and_then(Value::as_str) else { return outer.to_string() };
    let inner = serde_json::from_str::<Value>(detail).ok();
    let inner =
        inner.as_ref().and_then(|v| v.pointer("/error/message").or_else(|| v.get("message"))).and_then(Value::as_str);
    inner.unwrap_or(detail).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_say_what_actually_went_wrong() {
        assert_eq!(error_text(&json!({ "code": -32000, "message": "No session" })), "No session");
        let wrapped = json!({ "code": -32603, "message": "Internal error", "data": { "message":
            r#"{"type":"error","status":400,"error":{"message":"The 'gpt-5.5' model is not supported."}}"# } });
        assert_eq!(error_text(&wrapped), "The 'gpt-5.5' model is not supported.");
        let plain = json!({ "message": "Internal error", "data": { "message": "socket closed" } });
        assert_eq!(error_text(&plain), "socket closed");
    }
}
