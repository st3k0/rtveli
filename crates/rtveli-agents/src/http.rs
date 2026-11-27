//! Chat models behind an HTTP API, as a session. The conversation is kept here and sent whole
//! with each prompt; the reply streams back. Two wire formats:
//!
//! - Ollama's `/api/chat`, one JSON object per line
//!   (<https://github.com/ollama/ollama/blob/main/docs/api.md#generate-a-chat-completion>);
//! - OpenAI's `/chat/completions`, server-sent events, which most other servers also speak
//!   (OpenRouter, LM Studio, vLLM, llama.cpp…).
//!
//! These models have no tools: they chat, nothing more. Their context is the conversation kept
//! here, so compacting it is summarising it ([`SessionCommand::Compact`]).

use std::io::{self, BufRead, BufReader, Read};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use rtveli_model::ModelOption;
use serde_json::{Value, json};

use crate::session::Emit;
use crate::{HttpApi, HttpLaunch, Session, SessionCommand, SessionEvent, Summary, Wake};

pub(crate) fn spawn(launch: &HttpLaunch, wake: Wake) -> io::Result<Session> {
    let (event_tx, events) = mpsc::channel();
    let (commands, command_rx) = mpsc::channel();
    let emit = Emit::new(event_tx, wake);
    let launch = launch.clone();
    thread::Builder::new().name("http-chat".into()).spawn(move || run(&launch, &emit, &command_rx))?;
    // Dropping the session drops the command sender, which ends the thread (mid-reply too).
    Ok(Session::new(events, commands, || {}))
}

/// One provider's endpoint, with its key.
struct Api<'a> {
    launch: &'a HttpLaunch,
    http: ureq::Agent,
    key: Option<String>,
}

impl Api<'_> {
    fn get(&self, path: &str) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        let mut request = self.http.get(format!("{}{path}", self.launch.base_url));
        if let Some(key) = &self.key {
            request = request.header("Authorization", format!("Bearer {key}"));
        }
        request.call()
    }

    fn post(&self, path: &str, body: &Value) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        let mut request = self.http.post(format!("{}{path}", self.launch.base_url));
        if let Some(key) = &self.key {
            request = request.header("Authorization", format!("Bearer {key}"));
        }
        request.send_json(body)
    }
}

fn run(launch: &HttpLaunch, emit: &Emit, commands: &Receiver<SessionCommand>) {
    emit.send(SessionEvent::Starting);
    // The vault's secret first, then Rtveli's own environment.
    let key = match &launch.api_key_env {
        Some(var) => match launch.env.get(var).map(String::from).or_else(|| std::env::var(var).ok()) {
            Some(key) if !key.trim().is_empty() => Some(key.trim().to_string()),
            _ => {
                emit.send(SessionEvent::Error(format!(
                    "Add your API key as the secret {var}, or set the environment variable {var} where Rtveli \
                     runs, then send your message again."
                )));
                return emit.send(SessionEvent::Exited(None));
            }
        },
        None => None,
    };
    let http = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(5)))
        .build()
        .into();
    let api = Api { launch, http, key };

    // Listing the models doubles as the "is it there?" check.
    let models_path = match launch.api {
        HttpApi::Ollama => "/api/tags",
        HttpApi::OpenAi => "/models",
    };
    // How many tokens the model takes, where the server's list says.
    let mut window = None;
    match api.get(models_path) {
        Ok(mut response) if response.status().is_success() => {
            let list: Value = response.body_mut().read_json().unwrap_or(Value::Null);
            window = model_window(launch.api, &list, &launch.model);
            let models = model_options(launch.api, &list);
            if !models.is_empty() {
                emit.send(SessionEvent::Models(models));
            }
        }
        Ok(response) if response.status() == 401 || response.status() == 403 => {
            emit.send(SessionEvent::Error(format!("{} refused the API key ({}).", launch.base_url, response.status())));
            return emit.send(SessionEvent::Exited(None));
        }
        // Some servers have no model list; they can still chat.
        Ok(_) => {}
        Err(e) => {
            emit.send(SessionEvent::Error(format!(
                "Nothing answers at {}: {e}. Is the server running?",
                launch.base_url
            )));
            return emit.send(SessionEvent::Exited(None));
        }
    }
    emit.send(SessionEvent::Ready { session_id: format!("{}:{}", launch.base_url, launch.model), resumed: false });

    let mut history: Vec<Value> = Vec::new();
    // A model picked for the prompts that follow; `None`: the agent's own.
    let mut model: Option<String> = None;
    // The tokens the last request and its reply took: the context in use.
    let mut used: Option<u64> = None;
    while let Ok(command) = commands.recv() {
        let text = match command {
            SessionCommand::Prompt(text) => text,
            SessionCommand::UseModel(wanted) => {
                model = wanted;
                continue;
            }
            SessionCommand::Compact(summary) => {
                let model = model.as_deref().unwrap_or(&launch.model);
                if !summarise(&api, model, &mut history, &summary, used, emit, commands) {
                    return;
                }
                continue;
            }
            // A chat API takes nothing mid-reply: the caller sends it as the next prompt.
            SessionCommand::Steer { id, .. } => {
                emit.send(SessionEvent::Steered { id, injected: false });
                continue;
            }
            // Permission answers and cancels only mean something during a turn.
            _ => continue,
        };
        history.push(json!({ "role": "user", "content": text }));
        match turn(&api, model.as_deref().unwrap_or(&launch.model), &history, emit, commands, true) {
            Turn::Done { reply, cancelled, tokens } => {
                if !reply.is_empty() {
                    history.push(json!({ "role": "assistant", "content": reply }));
                }
                if let Some(tokens) = tokens {
                    used = Some(tokens.input + tokens.output);
                    if let Some(size) = window {
                        emit.send(SessionEvent::Usage { used: tokens.input + tokens.output, size });
                    }
                }
                let stop_reason = if cancelled { "cancelled" } else { "end_turn" };
                emit.send(SessionEvent::TurnEnded { stop_reason: stop_reason.into() });
            }
            Turn::Failed(event) => {
                // Forget the prompt, so the history keeps alternating user and assistant.
                history.pop();
                emit.send(event);
                emit.send(SessionEvent::TurnEnded { stop_reason: "error".into() });
            }
            Turn::Abandoned => return,
        }
    }
}

/// Summarise the conversation through the model, in one request, and keep the summary and the
/// last messages in its place. The reply isn't shown; what it spent is. `false` when the session
/// was dropped meanwhile.
fn summarise(
    api: &Api<'_>,
    model: &str,
    history: &mut Vec<Value>,
    summary: &Summary,
    used: Option<u64>,
    emit: &Emit,
    commands: &Receiver<SessionCommand>,
) -> bool {
    let Some(start) = recent_start(history, summary.keep) else {
        emit.send(SessionEvent::NothingToCompact);
        emit.send(SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
        return true;
    };
    emit.send(SessionEvent::Compacting);
    let mut asking = history.clone();
    asking.push(json!({ "role": "user", "content": summary.ask }));
    match turn(api, model, &asking, emit, commands, false) {
        Turn::Done { cancelled: true, .. } => {
            emit.send(SessionEvent::TurnEnded { stop_reason: "cancelled".into() });
        }
        Turn::Done { reply, .. } if reply.trim().is_empty() => {
            emit.send(SessionEvent::CompactFailed("The model wrote no summary.".into()));
            emit.send(SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
        }
        Turn::Done { reply, .. } => {
            // The first message held the instructions, the history restored with them, and any
            // earlier summary: all of it but the instructions is in this summary now.
            let opening = match summary.opening.trim() {
                "" => format!("{}\n{}", summary.preface, reply.trim()),
                standing => format!("{standing}\n\n{}\n{}", summary.preface, reply.trim()),
            };
            let mut shorter = vec![json!({ "role": "user", "content": opening })];
            shorter.extend(history.drain(start..));
            *history = shorter;
            emit.send(SessionEvent::Compacted { before: used, after: None });
            emit.send(SessionEvent::TurnEnded { stop_reason: "end_turn".into() });
        }
        Turn::Failed(event) => {
            let why = match event {
                SessionEvent::Error(why) | SessionEvent::LimitReached(why) => why,
                _ => "the request failed".into(),
            };
            emit.send(SessionEvent::CompactFailed(why));
            emit.send(SessionEvent::TurnEnded { stop_reason: "error".into() });
        }
        Turn::Abandoned => return false,
    }
    true
}

/// Where the messages a summary keeps begin: about the last `keep`, starting at a reply so they
/// follow the opening message (the first, with the summary) as user and assistant take turns.
/// `None` when that would leave nothing between the first message and them to summarise.
fn recent_start(history: &[Value], keep: usize) -> Option<usize> {
    let mut start = history.len().saturating_sub(keep);
    while start < history.len() && history[start].get("role").and_then(Value::as_str) != Some("assistant") {
        start += 1;
    }
    (start > 2).then_some(start)
}

/// The model's context window, where the server's model list gives it: OpenRouter's
/// `context_length`, LM Studio's `max_context_length`, vLLM's `max_model_len`. Ollama's list
/// doesn't.
fn model_window(api: HttpApi, list: &Value, model: &str) -> Option<u64> {
    if api == HttpApi::Ollama {
        return None;
    }
    let entry = list.get("data")?.as_array()?.iter().find(|m| m.get("id").and_then(Value::as_str) == Some(model))?;
    ["context_length", "max_context_length", "max_model_len", "context_window"]
        .iter()
        .find_map(|key| entry.get(*key).and_then(Value::as_u64))
        .filter(|&size| size > 0)
}

fn model_options(api: HttpApi, list: &Value) -> Vec<ModelOption> {
    let (array, key) = match api {
        HttpApi::Ollama => ("models", "name"),
        HttpApi::OpenAi => ("data", "id"),
    };
    list.get(array)
        .and_then(Value::as_array)
        .map(|models| {
            models
                .iter()
                .filter_map(|m| m.get(key)?.as_str())
                .map(|id| ModelOption { id: id.to_string(), name: id.to_string() })
                .collect()
        })
        .unwrap_or_default()
}

enum Turn {
    Done {
        reply: String,
        cancelled: bool,
        /// What the request and its reply took, where the server said.
        tokens: Option<rtveli_model::Tokens>,
    },
    /// The turn failed: an error, or a limit.
    Failed(SessionEvent),
    /// The session was dropped mid-reply.
    Abandoned,
}

/// What one line of a streamed reply holds.
#[derive(Debug, Default, PartialEq)]
struct Piece {
    text: Option<String>,
    thought: Option<String>,
    done: bool,
    error: Option<String>,
    /// What the reply spent, on its last line.
    tokens: Option<rtveli_model::Tokens>,
}

/// One request and its streamed reply. `show: false` keeps the reply's text to itself (a summary);
/// what it spent is reported either way.
fn turn(
    api: &Api<'_>,
    model: &str,
    history: &[Value],
    emit: &Emit,
    commands: &Receiver<SessionCommand>,
    show: bool,
) -> Turn {
    let launch = api.launch;
    let (path, body) = match launch.api {
        HttpApi::Ollama => ("/api/chat", json!({ "model": model, "messages": history, "stream": true })),
        HttpApi::OpenAi => (
            "/chat/completions",
            // The last chunk then says what the reply spent.
            json!({ "model": model, "messages": history, "stream": true, "stream_options": { "include_usage": true } }),
        ),
    };
    let response = match api.post(path, &body) {
        Ok(response) => response,
        Err(e) => return Turn::Failed(SessionEvent::Error(format!("Could not reach {}: {e}", launch.base_url))),
    };
    let status = response.status();
    let mut reader = response.into_body().into_reader();
    if !status.is_success() {
        let mut text = String::new();
        let _ = reader.read_to_string(&mut text);
        let message = error_of(&text).unwrap_or(text);
        let message = format!("The server refused the request ({status}): {message}");
        return Turn::Failed(if status == 429 {
            SessionEvent::LimitReached(message)
        } else {
            SessionEvent::Error(message)
        });
    }

    let mut reply = String::new();
    let mut spent = None;
    for line in BufReader::new(reader).lines() {
        match commands.try_recv() {
            Ok(SessionCommand::Cancel) => return Turn::Done { reply, cancelled: true, tokens: spent },
            Ok(SessionCommand::Steer { id, .. }) => emit.send(SessionEvent::Steered { id, injected: false }),
            Err(TryRecvError::Disconnected) => return Turn::Abandoned,
            Ok(_) | Err(TryRecvError::Empty) => {}
        }
        let line = match line {
            Ok(line) => line,
            Err(e) => return Turn::Failed(SessionEvent::Error(format!("The reply broke off: {e}"))),
        };
        let piece = match launch.api {
            HttpApi::Ollama => ollama_piece(&line),
            HttpApi::OpenAi => openai_piece(&line),
        };
        if let Some(error) = piece.error {
            return Turn::Failed(if crate::limits::is_limit_error(&error) {
                SessionEvent::LimitReached(error)
            } else {
                SessionEvent::Error(error)
            });
        }
        if let Some(thought) = piece.thought.filter(|_| show) {
            emit.send(SessionEvent::ThoughtChunk(thought));
        }
        if let Some(text) = piece.text {
            reply.push_str(&text);
            if show {
                emit.send(SessionEvent::MessageChunk(text));
            }
        }
        if let Some(tokens) = piece.tokens {
            spent = Some(tokens);
            emit.send(SessionEvent::Tokens(tokens));
        }
        if piece.done {
            break;
        }
    }
    Turn::Done { reply, cancelled: false, tokens: spent }
}

/// An Ollama line: `{"message": {"content", "thinking"}, "done"}` or `{"error"}`.
fn ollama_piece(line: &str) -> Piece {
    let Ok(chunk) = serde_json::from_str::<Value>(line) else { return Piece::default() };
    let text = |key: &str| chunk.pointer(&format!("/message/{key}")).and_then(Value::as_str).filter(|t| !t.is_empty());
    Piece {
        text: text("content").map(String::from),
        thought: text("thinking").map(String::from),
        done: chunk.get("done").and_then(Value::as_bool) == Some(true),
        error: chunk.get("error").and_then(Value::as_str).map(|e| format!("Ollama: {e}")),
        tokens: ollama_tokens(&chunk),
    }
}

/// A server-sent-events line: `data: {"choices": [{"delta": {"content"}}]}`, `data: [DONE]`.
fn openai_piece(line: &str) -> Piece {
    let Some(data) = line.strip_prefix("data:").map(str::trim) else { return Piece::default() };
    if data == "[DONE]" {
        return Piece { done: true, ..Piece::default() };
    }
    let Ok(chunk) = serde_json::from_str::<Value>(data) else { return Piece::default() };
    if let Some(error) = error_of(data) {
        return Piece { error: Some(error), ..Piece::default() };
    }
    let delta = chunk.pointer("/choices/0/delta").unwrap_or(&Value::Null);
    let text = |key: &str| delta.get(key).and_then(Value::as_str).filter(|t| !t.is_empty()).map(String::from);
    Piece {
        text: text("content"),
        thought: text("reasoning_content").or_else(|| text("reasoning")),
        done: false,
        error: None,
        tokens: openai_tokens(&chunk),
    }
}

/// Ollama's last line counts the prompt (`prompt_eval_count`) and the reply (`eval_count`).
fn ollama_tokens(chunk: &Value) -> Option<rtveli_model::Tokens> {
    let n = |key: &str| chunk.get(key).and_then(Value::as_u64).unwrap_or(0);
    let tokens = rtveli_model::Tokens { input: n("prompt_eval_count"), output: n("eval_count"), cached: 0 };
    (!tokens.is_empty()).then_some(tokens)
}

/// An OpenAI-compatible stream's `usage` chunk: `prompt_tokens`, `completion_tokens`, and the
/// cached part of the prompt.
fn openai_tokens(chunk: &Value) -> Option<rtveli_model::Tokens> {
    let usage = chunk.get("usage").filter(|u| u.is_object())?;
    let n = |pointer: &str| usage.pointer(pointer).and_then(Value::as_u64).unwrap_or(0);
    let tokens = rtveli_model::Tokens {
        input: n("/prompt_tokens"),
        output: n("/completion_tokens"),
        cached: n("/prompt_tokens_details/cached_tokens"),
    };
    (!tokens.is_empty()).then_some(tokens)
}

/// The message in an error body: `{"error": "…"}` or `{"error": {"message": "…"}}`.
fn error_of(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let error = value.get("error")?;
    error.as_str().or_else(|| error.get("message")?.as_str()).map(String::from)
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::Arc;

    use super::*;

    /// A stand-in server, one request per connection: any GET gets `list`; a POST gets `status`
    /// and `chat`, one line each. Returns its URL and the request bodies it was sent.
    fn fake_server(list: &'static str, status: u16, chat: &'static [&'static str]) -> (String, Receiver<Value>) {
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
                let (code, reply) = if request_line.starts_with("POST") {
                    seen_tx.send(serde_json::from_slice(&body).unwrap()).unwrap();
                    (status, chat.iter().map(|l| format!("{l}\n")).collect::<String>())
                } else {
                    (200, list.to_string())
                };
                let head = format!("HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", reply.len());
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(reply.as_bytes()).unwrap();
            }
        });
        (url, seen)
    }

    fn launch(api: HttpApi, base_url: String) -> HttpLaunch {
        HttpLaunch { api, base_url, model: "tiny".into(), api_key_env: None, env: crate::Env::default() }
    }

    fn until_turn_end(session: &Session) -> Vec<SessionEvent> {
        let mut seen = Vec::new();
        while let Some(event) = session.next_event(Duration::from_secs(5)) {
            let end = matches!(event, SessionEvent::TurnEnded { .. } | SessionEvent::Exited(_));
            seen.push(event);
            if end {
                return seen;
            }
        }
        panic!("no turn end: {seen:?}");
    }

    #[test]
    fn ollama_replies_stream_and_the_conversation_carries_over() {
        let (url, seen) = fake_server(
            r#"{"models":[{"name":"tiny"},{"name":"gemma4:e4b"}]}"#,
            200,
            &[
                r#"{"message":{"role":"assistant","content":"","thinking":"Hm."},"done":false}"#,
                r#"{"message":{"role":"assistant","content":"Hel"},"done":false}"#,
                r#"{"message":{"role":"assistant","content":"lo"},"done":false}"#,
                r#"{"message":{"role":"assistant","content":""},"done":true,"done_reason":"stop","prompt_eval_count":42,"eval_count":7}"#,
            ],
        );
        let session = spawn(&launch(HttpApi::Ollama, url), Arc::new(|| {})).unwrap();
        session.send(SessionCommand::Prompt("hi".into()));
        let events = until_turn_end(&session);
        let models = ModelOption { id: "gemma4:e4b".into(), name: "gemma4:e4b".into() };
        assert!(matches!(&events[1], SessionEvent::Models(m) if m.contains(&models)), "{events:?}");
        assert_eq!(
            events[3..],
            [
                SessionEvent::ThoughtChunk("Hm.".into()),
                SessionEvent::MessageChunk("Hel".into()),
                SessionEvent::MessageChunk("lo".into()),
                SessionEvent::Tokens(rtveli_model::Tokens { input: 42, output: 7, cached: 0 }),
                SessionEvent::TurnEnded { stop_reason: "end_turn".into() },
            ]
        );
        assert_eq!(seen.recv().unwrap()["model"], "tiny");

        session.send(SessionCommand::Prompt("again".into()));
        until_turn_end(&session);
        let second = seen.recv().unwrap();
        let roles: Vec<&str> =
            second["messages"].as_array().unwrap().iter().map(|m| m["role"].as_str().unwrap()).collect();
        assert_eq!(roles, ["user", "assistant", "user"]);
        assert_eq!(second["messages"][1]["content"], "Hello");
    }

    #[test]
    fn openai_compatible_servers_stream_server_sent_events() {
        let (url, seen) = fake_server(
            r#"{"data":[{"id":"tiny"}]}"#,
            200,
            &[
                r#"data: {"choices":[{"delta":{"role":"assistant","content":"Hi"}}]}"#,
                "",
                r#"data: {"choices":[{"delta":{"content":" there"}}]}"#,
                r#"data: {"choices":[],"usage":{"prompt_tokens":30,"completion_tokens":4,"prompt_tokens_details":{"cached_tokens":10}}}"#,
                "data: [DONE]",
            ],
        );
        let session = spawn(&launch(HttpApi::OpenAi, url), Arc::new(|| {})).unwrap();
        session.send(SessionCommand::Prompt("hi".into()));
        let events = until_turn_end(&session);
        let reply: String = events
            .iter()
            .filter_map(|e| if let SessionEvent::MessageChunk(t) = e { Some(t.as_str()) } else { None })
            .collect();
        assert_eq!(reply, "Hi there");
        let spent = events.iter().find_map(|e| if let SessionEvent::Tokens(t) = e { Some(*t) } else { None });
        assert_eq!(spent, Some(rtveli_model::Tokens { input: 30, output: 4, cached: 10 }));
        let asked = seen.recv().unwrap();
        assert_eq!(
            (asked["stream"].as_bool(), asked["stream_options"]["include_usage"].as_bool()),
            (Some(true), Some(true))
        );
    }

    #[test]
    fn compacting_summarises_the_earlier_messages_and_keeps_the_last() {
        let (url, seen) = fake_server(
            r#"{"data":[{"id":"tiny","context_length":8000}]}"#,
            200,
            &[
                r#"data: {"choices":[{"delta":{"content":"Noted"}}]}"#,
                r#"data: {"choices":[],"usage":{"prompt_tokens":30,"completion_tokens":4}}"#,
                "data: [DONE]",
            ],
        );
        let session = spawn(&launch(HttpApi::OpenAi, url), Arc::new(|| {})).unwrap();
        let summary =
            Summary { ask: "Sum it up.".into(), preface: "Earlier:".into(), keep: 2, opening: "You are Ada.".into() };
        session.send(SessionCommand::Compact(summary.clone()));
        let events = until_turn_end(&session);
        assert_eq!(
            events[3..],
            [SessionEvent::NothingToCompact, SessionEvent::TurnEnded { stop_reason: "end_turn".into() }],
            "too early is no failure"
        );
        for text in ["one", "two", "three"] {
            session.send(SessionCommand::Prompt(text.into()));
            let events = until_turn_end(&session);
            assert!(
                events.contains(&SessionEvent::Usage { used: 34, size: 8000 }),
                "the list gave the window: {events:?}"
            );
            seen.recv().unwrap();
        }

        session.send(SessionCommand::Compact(summary.clone()));
        let events = until_turn_end(&session);
        assert_eq!(
            events,
            [
                SessionEvent::Compacting,
                SessionEvent::Tokens(rtveli_model::Tokens { input: 30, output: 4, cached: 0 }),
                SessionEvent::Compacted { before: Some(34), after: None },
                SessionEvent::TurnEnded { stop_reason: "end_turn".into() },
            ],
            "the summary isn't shown; what it spent is"
        );
        let asked = seen.recv().unwrap();
        let last = asked["messages"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(last, json!({ "role": "user", "content": "Sum it up." }));

        session.send(SessionCommand::Prompt("four".into()));
        until_turn_end(&session);
        let after = seen.recv().unwrap();
        let opening = json!({ "role": "user", "content": "You are Ada.\n\nEarlier:\nNoted" });
        assert_eq!(
            after["messages"],
            json!([opening, { "role": "assistant", "content": "Noted" }, { "role": "user", "content": "four" }]),
            "the first prompt's restored history went into the summary; only what it stands on stays"
        );

        // Compacting again replaces the summary rather than adding another.
        session.send(SessionCommand::Prompt("five".into()));
        until_turn_end(&session);
        seen.recv().unwrap();
        session.send(SessionCommand::Compact(summary));
        until_turn_end(&session);
        seen.recv().unwrap();
        session.send(SessionCommand::Prompt("six".into()));
        until_turn_end(&session);
        let again = seen.recv().unwrap();
        assert_eq!(again["messages"][0], opening);
        assert_eq!(again["messages"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn errors_and_limits_end_the_turn() {
        let (url, _seen) = fake_server("{}", 200, &[r#"{"error":"model 'nope' not found"}"#]);
        let session = spawn(&launch(HttpApi::Ollama, url), Arc::new(|| {})).unwrap();
        session.send(SessionCommand::Prompt("hi".into()));
        let events = until_turn_end(&session);
        assert!(events.contains(&SessionEvent::Error("Ollama: model 'nope' not found".into())), "{events:?}");

        let (url, _seen) = fake_server("{}", 429, &[r#"{"error":{"message":"Rate limit reached for requests"}}"#]);
        let session = spawn(&launch(HttpApi::OpenAi, url), Arc::new(|| {})).unwrap();
        session.send(SessionCommand::Prompt("hi".into()));
        let events = until_turn_end(&session);
        assert!(
            events.iter().any(|e| matches!(e, SessionEvent::LimitReached(m) if m.contains("Rate limit"))),
            "{events:?}"
        );
    }

    #[test]
    fn a_missing_key_or_server_stops_the_session() {
        let missing = HttpLaunch {
            api_key_env: Some("RTVELI_TEST_NO_SUCH_KEY".into()),
            ..launch(HttpApi::OpenAi, "http://127.0.0.1:9".into())
        };
        let events = until_turn_end(&spawn(&missing, Arc::new(|| {})).unwrap());
        assert!(matches!(&events[1], SessionEvent::Error(e) if e.contains("RTVELI_TEST_NO_SUCH_KEY")), "{events:?}");

        // Nothing listens on port 9 (discard) on a test machine; the connection is refused.
        let events =
            until_turn_end(&spawn(&launch(HttpApi::Ollama, "http://127.0.0.1:9".into()), Arc::new(|| {})).unwrap());
        assert!(matches!(&events[1], SessionEvent::Error(e) if e.contains("Is the server running?")), "{events:?}");
    }

    #[test]
    fn the_key_comes_from_the_vault_before_the_environment() {
        let (url, _seen) = fake_server(r#"{"data":[{"id":"tiny"}]}"#, 200, &["data: [DONE]"]);
        let from_vault = HttpLaunch {
            api_key_env: Some("RTVELI_TEST_VAULT_ONLY_KEY".into()),
            env: crate::Env::new([("RTVELI_TEST_VAULT_ONLY_KEY".to_string(), "sk-from-the-vault".to_string())]),
            ..launch(HttpApi::OpenAi, url)
        };
        let session = spawn(&from_vault, Arc::new(|| {})).unwrap();
        session.send(SessionCommand::Prompt("hi".into()));
        let events = until_turn_end(&session);
        assert!(!events.iter().any(|e| matches!(e, SessionEvent::Error(_))), "{events:?}");
        assert!(events.contains(&SessionEvent::TurnEnded { stop_reason: "end_turn".into() }), "{events:?}");
    }

    #[test]
    fn server_sent_event_lines_are_read_leniently() {
        assert_eq!(openai_piece(": keep-alive"), Piece::default());
        assert!(openai_piece("data: [DONE]").done);
        let reasoning = openai_piece(r#"data: {"choices":[{"delta":{"reasoning_content":"Think"}}]}"#);
        assert_eq!(reasoning.thought.as_deref(), Some("Think"));
        assert_eq!(
            openai_piece(r#"data: {"error":{"message":"quota exceeded"}}"#).error.as_deref(),
            Some("quota exceeded")
        );
    }
}
