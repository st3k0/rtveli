//! The core's end: a TCP listener on 127.0.0.1 that turns each connection into a [`Call`].
//!
//! Wire format, one connection per call: the shim writes one JSON line
//! `{"token", "tool", "arguments"}` and reads one JSON line back, `{"ok": bool, "text"}`.
//! Only holders of a session token get an answer; the port alone is worth nothing.

use std::io::{self, BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

/// How long a tool call may wait for the core to answer.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
/// How long the shim may take to send its request line.
const READ_TIMEOUT: Duration = Duration::from_secs(10);

/// A tool call from an agent, waiting for the core's answer.
#[derive(Debug)]
pub struct Call {
    pub token: String,
    pub tool: String,
    pub arguments: Value,
    reply: Sender<Result<String, String>>,
}

impl Call {
    /// Answer the call: the text the agent sees, or an error it sees as a failed tool call.
    pub fn answer(self, result: Result<String, String>) {
        let _ = self.reply.send(result);
    }
}

/// The listener. Dropping it stops accepting calls.
pub struct Hub {
    addr: SocketAddr,
    calls: Receiver<Call>,
    stopped: Arc<AtomicBool>,
}

impl Hub {
    /// Listen on a free port on 127.0.0.1. `wake` runs when a call arrives.
    pub fn start(wake: Arc<dyn Fn() + Send + Sync>) -> io::Result<Hub> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let addr = listener.local_addr()?;
        let (tx, calls) = mpsc::channel();
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        thread::Builder::new().name("hub".into()).spawn(move || {
            for stream in listener.incoming() {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(stream) = stream else { continue };
                let (tx, wake) = (tx.clone(), wake.clone());
                let _ = thread::Builder::new().name("hub-call".into()).spawn(move || {
                    if let Err(e) = serve(stream, &tx, wake.as_ref()) {
                        tracing::warn!("team tool call failed: {e}");
                    }
                });
            }
        })?;
        tracing::info!(%addr, "hub listening");
        Ok(Hub { addr, calls, stopped })
    }

    /// Where the shim should connect (`RTVELI_HUB_ADDR`).
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The next call waiting for an answer, if any.
    pub fn try_call(&self) -> Option<Call> {
        self.calls.try_recv().ok()
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        // Wake the accept loop so it sees the flag.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(200));
    }
}

fn serve(stream: TcpStream, calls: &Sender<Call>, wake: &(dyn Fn() + Send + Sync)) -> io::Result<()> {
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    let request: Value = serde_json::from_str(&line).map_err(io::Error::other)?;
    let field = |key: &str| request.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let (reply, answer) = mpsc::channel();
    let call = Call {
        token: field("token"),
        tool: field("tool"),
        arguments: request.get("arguments").cloned().unwrap_or_else(|| json!({})),
        reply,
    };
    if calls.send(call).is_err() {
        return Err(io::Error::other("the hub has stopped"));
    }
    wake();
    let result = answer.recv_timeout(ANSWER_TIMEOUT).unwrap_or_else(|_| Err("Rtveli did not answer in time.".into()));
    let (ok, text) = match result {
        Ok(text) => (true, text),
        Err(text) => (false, text),
    };
    let mut stream = stream;
    writeln!(stream, "{}", json!({ "ok": ok, "text": text }))?;
    stream.flush()
}

/// A fresh session token: 128 random bits, hex.
pub fn new_token() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
