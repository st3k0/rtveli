//! JSON-RPC 2.0 over the agent's stdin: requests with replies, notifications and responses.

use std::collections::HashMap;
use std::io::{self, Write};
use std::process::ChildStdin;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};

use serde_json::{Value, json};

use super::lock;

/// A request's result, or the error message to show.
pub(super) type Reply = Result<Value, String>;

pub(super) struct Conn {
    stdin: Mutex<ChildStdin>,
    next_id: Mutex<u64>,
    pending: Mutex<HashMap<u64, Sender<Reply>>>,
}

impl Conn {
    pub(super) fn new(stdin: ChildStdin) -> Conn {
        Conn { stdin: Mutex::new(stdin), next_id: Mutex::new(0), pending: Mutex::new(HashMap::new()) }
    }

    fn send(&self, msg: &Value) -> io::Result<()> {
        let mut stdin = lock(&self.stdin);
        writeln!(stdin, "{msg}")?;
        stdin.flush()
    }

    /// Send a request; the receiver gets its result or error message.
    pub(super) fn request(&self, method: &str, params: Value) -> Receiver<Reply> {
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

    pub(super) fn notify(&self, method: &str, params: Value) -> io::Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }))
    }

    pub(super) fn respond(&self, id: &Value, result: Value) -> io::Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }

    pub(super) fn respond_error(&self, id: &Value, code: i64, message: &str) -> io::Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }))
    }

    /// Route a reply to the request waiting for it.
    pub(super) fn resolve(&self, id: &Value, msg: &Value) {
        let Some(tx) = id.as_u64().and_then(|id| lock(&self.pending).remove(&id)) else { return };
        let reply = match msg.get("error") {
            Some(err) => Err(err.get("message").and_then(Value::as_str).unwrap_or("unknown error").to_string()),
            None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
        };
        let _ = tx.send(reply);
    }

    /// Fail every request still waiting, once the agent has gone.
    pub(super) fn fail_pending(&self, why: &str) {
        for (_, tx) in lock(&self.pending).drain() {
            let _ = tx.send(Err(why.into()));
        }
    }
}

/// Block until a reply arrives; a dropped sender means the agent stopped.
pub(super) fn wait(reply: Receiver<Reply>) -> Reply {
    reply.recv().unwrap_or_else(|_| Err("the agent program stopped".into()))
}
