//! Ollama's HTTP chat API as a session: the conversation is kept here and sent whole with each
//! prompt, and the reply streams back as newline-delimited JSON. The model has no tools.
//! API: <https://github.com/ollama/ollama/blob/main/docs/api.md#generate-a-chat-completion>.

use std::io::{self, BufRead, BufReader, Read};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use crate::session::Emit;
use crate::{OllamaLaunch, Session, SessionCommand, SessionEvent, Wake};

pub(crate) fn spawn(launch: &OllamaLaunch, wake: Wake) -> io::Result<Session> {
    let (event_tx, events) = mpsc::channel();
    let (commands, command_rx) = mpsc::channel();
    let emit = Emit::new(event_tx, wake);
    let launch = launch.clone();
    thread::Builder::new().name("ollama".into()).spawn(move || run(&launch, &emit, &command_rx))?;
    // Dropping the session drops the command sender, which ends the thread (mid-reply too).
    Ok(Session::new(events, commands, || {}))
}

fn run(launch: &OllamaLaunch, emit: &Emit, commands: &Receiver<SessionCommand>) {
    emit.send(SessionEvent::Starting);
    let http: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(5)))
        .build()
        .into();
    if let Err(e) = http.get(format!("{}/api/version", launch.base_url)).call() {
        emit.send(SessionEvent::Error(format!("Ollama isn't answering at {}: {e}. Is it running?", launch.base_url)));
        emit.send(SessionEvent::Exited(None));
        return;
    }
    emit.send(SessionEvent::Ready { session_id: format!("ollama:{}", launch.model) });

    let mut history: Vec<Value> = Vec::new();
    while let Ok(command) = commands.recv() {
        // Permission answers and cancels only mean something during a turn.
        let SessionCommand::Prompt(text) = command else { continue };
        history.push(json!({ "role": "user", "content": text }));
        match turn(&http, launch, &history, emit, commands) {
            Turn::Done { reply, cancelled } => {
                if !reply.is_empty() {
                    history.push(json!({ "role": "assistant", "content": reply }));
                }
                let stop_reason = if cancelled { "cancelled" } else { "end_turn" };
                emit.send(SessionEvent::TurnEnded { stop_reason: stop_reason.into() });
            }
            Turn::Failed(message) => {
                // Forget the prompt, so the history keeps alternating user and assistant.
                history.pop();
                emit.send(SessionEvent::Error(message));
                emit.send(SessionEvent::TurnEnded { stop_reason: "error".into() });
            }
            Turn::Abandoned => return,
        }
    }
}

enum Turn {
    Done {
        reply: String,
        cancelled: bool,
    },
    Failed(String),
    /// The session was dropped mid-reply.
    Abandoned,
}

fn turn(
    http: &ureq::Agent,
    launch: &OllamaLaunch,
    history: &[Value],
    emit: &Emit,
    commands: &Receiver<SessionCommand>,
) -> Turn {
    let body = json!({ "model": launch.model, "messages": history, "stream": true });
    let response = match http.post(format!("{}/api/chat", launch.base_url)).send_json(&body) {
        Ok(response) => response,
        Err(e) => return Turn::Failed(format!("Could not reach Ollama: {e}")),
    };
    let status = response.status();
    let mut reader = response.into_body().into_reader();
    if !status.is_success() {
        let mut text = String::new();
        let _ = reader.read_to_string(&mut text);
        let message = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.get("error")?.as_str().map(String::from))
            .unwrap_or(text);
        return Turn::Failed(format!("Ollama refused the request ({status}): {message}"));
    }

    let mut reply = String::new();
    for line in BufReader::new(reader).lines() {
        match commands.try_recv() {
            Ok(SessionCommand::Cancel) => return Turn::Done { reply, cancelled: true },
            Err(TryRecvError::Disconnected) => return Turn::Abandoned,
            Ok(_) | Err(TryRecvError::Empty) => {}
        }
        let line = match line {
            Ok(line) => line,
            Err(e) => return Turn::Failed(format!("The reply from Ollama broke off: {e}")),
        };
        let Ok(chunk) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(error) = chunk.get("error").and_then(Value::as_str) {
            return Turn::Failed(format!("Ollama: {error}"));
        }
        let text =
            |key: &str| chunk.pointer(&format!("/message/{key}")).and_then(Value::as_str).filter(|t| !t.is_empty());
        if let Some(thought) = text("thinking") {
            emit.send(SessionEvent::ThoughtChunk(thought.into()));
        }
        if let Some(content) = text("content") {
            reply.push_str(content);
            emit.send(SessionEvent::MessageChunk(content.into()));
        }
        if chunk.get("done").and_then(Value::as_bool) == Some(true) {
            break;
        }
    }
    Turn::Done { reply, cancelled: false }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::Arc;

    use super::*;

    /// A one-request-per-connection stand-in for Ollama: `/api/version`, then `/api/chat`
    /// answered with `chat` (one JSON object per line). Returns its URL and the chat bodies seen.
    fn fake_ollama(chat: &'static [&'static str]) -> (String, Receiver<Value>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (seen_tx, seen) = mpsc::channel();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let (mut request_line, mut length) = (String::new(), 0);
                reader.read_line(&mut request_line).unwrap();
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    if header.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let reply = if request_line.contains("/api/chat") {
                    seen_tx.send(serde_json::from_slice(&body).unwrap()).unwrap();
                    chat.iter().map(|l| format!("{l}\n")).collect::<String>()
                } else {
                    r#"{"version":"0.0.0"}"#.to_string()
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    reply.len()
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(reply.as_bytes()).unwrap();
            }
        });
        (url, seen)
    }

    fn events_until_turn_end(session: &Session) -> Vec<SessionEvent> {
        let mut seen = Vec::new();
        while let Some(event) = session.next_event(Duration::from_secs(5)) {
            let end = matches!(event, SessionEvent::TurnEnded { .. });
            seen.push(event);
            if end {
                return seen;
            }
        }
        panic!("no turn end: {seen:?}");
    }

    #[test]
    fn replies_stream_and_the_conversation_carries_over() {
        let (base_url, seen) = fake_ollama(&[
            r#"{"message":{"role":"assistant","content":"","thinking":"Hm."},"done":false}"#,
            r#"{"message":{"role":"assistant","content":"Hel"},"done":false}"#,
            r#"{"message":{"role":"assistant","content":"lo"},"done":false}"#,
            r#"{"message":{"role":"assistant","content":""},"done":true,"done_reason":"stop"}"#,
        ]);
        let session = spawn(&OllamaLaunch { base_url, model: "tiny".into() }, Arc::new(|| {})).unwrap();
        session.send(SessionCommand::Prompt("hi".into()));
        let events = events_until_turn_end(&session);
        assert!(matches!(events[1], SessionEvent::Ready { .. }), "{events:?}");
        assert_eq!(
            events[2..],
            [
                SessionEvent::ThoughtChunk("Hm.".into()),
                SessionEvent::MessageChunk("Hel".into()),
                SessionEvent::MessageChunk("lo".into()),
                SessionEvent::TurnEnded { stop_reason: "end_turn".into() },
            ]
        );
        assert_eq!(seen.recv().unwrap()["model"], "tiny");

        session.send(SessionCommand::Prompt("again".into()));
        events_until_turn_end(&session);
        let second = seen.recv().unwrap();
        let roles: Vec<&str> =
            second["messages"].as_array().unwrap().iter().map(|m| m["role"].as_str().unwrap()).collect();
        assert_eq!(roles, ["user", "assistant", "user"]);
        assert_eq!(second["messages"][1]["content"], "Hello");
    }

    #[test]
    fn errors_from_ollama_are_shown_and_end_the_turn() {
        let (base_url, _seen) = fake_ollama(&[r#"{"error":"model 'nope' not found"}"#]);
        let session = spawn(&OllamaLaunch { base_url, model: "nope".into() }, Arc::new(|| {})).unwrap();
        session.send(SessionCommand::Prompt("hi".into()));
        let events = events_until_turn_end(&session);
        assert!(events.contains(&SessionEvent::Error("Ollama: model 'nope' not found".into())), "{events:?}");
        assert_eq!(events.last(), Some(&SessionEvent::TurnEnded { stop_reason: "error".into() }));
    }

    #[test]
    fn an_unreachable_server_stops_the_session() {
        // Nothing listens on port 9 (discard) on a test machine; the connection is refused.
        let session =
            spawn(&OllamaLaunch { base_url: "http://127.0.0.1:9".into(), model: "x".into() }, Arc::new(|| {})).unwrap();
        let mut seen = Vec::new();
        while let Some(event) = session.next_event(Duration::from_secs(10)) {
            let end = matches!(event, SessionEvent::Exited(_));
            seen.push(event);
            if end {
                break;
            }
        }
        assert!(matches!(&seen[1], SessionEvent::Error(e) if e.contains("Is it running?")), "{seen:?}");
    }
}
