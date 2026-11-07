//! The HTTP and WebSocket API, and the web client's files.
//!
//! Every `/api` request carries a person's token: `Authorization: Bearer <token>`, or
//! `?token=<token>` where headers can't be set (the WebSocket). Commands are the core's own
//! [`Command`]s, run as that person.
//!
//! Who may do what: anything that decides what runs on the server (agents and their commands,
//! channels, workflows, stopping everything, people) is the owner's. Members talk, answer
//! permission questions and approvals, stop work in a channel, and run workflows.

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::request::Parts;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use rtveli_core::model::{Author, Channel, ChannelId, ChannelKind, MessageBody, Person, PersonId, Role, RunStatus};
use rtveli_core::{Command, Core};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::engine::Engine;

/// Messages sent with a channel, newest last.
const CHANNEL_MESSAGES: usize = 300;

pub fn router(engine: Engine) -> Router {
    Router::new()
        .route("/", get(|| async { file("text/html; charset=utf-8", include_str!("web/index.html")) }))
        .route("/app.js", get(|| async { file("text/javascript; charset=utf-8", include_str!("web/app.js")) }))
        .route("/style.css", get(|| async { file("text/css; charset=utf-8", include_str!("web/style.css")) }))
        .route("/api/state", get(state))
        .route("/api/channels/{id}", get(channel))
        .route("/api/command", post(command))
        .route("/api/people", get(people).post(invite))
        .route("/api/people/{id}", delete(remove_person))
        .route("/api/events", get(events))
        .with_state(engine)
}

fn file(content_type: &'static str, body: &'static str) -> Response {
    ([(header::CONTENT_TYPE, content_type), (header::CACHE_CONTROL, "no-cache")], body).into_response()
}

/// An error as JSON: `{"error": "…"}`.
struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

fn gone() -> ApiError {
    ApiError(StatusCode::SERVICE_UNAVAILABLE, "Rtveli's core has stopped.".into())
}

/// The person a request is from, by their token.
struct Me(Person);

#[derive(Deserialize)]
struct TokenQuery {
    token: Option<String>,
}

impl FromRequestParts<Engine> for Me {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, engine: &Engine) -> Result<Me, ApiError> {
        let header = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(String::from);
        let query = Query::<TokenQuery>::try_from_uri(&parts.uri).ok().and_then(|q| q.0.token);
        let Some(token) = header.or(query).filter(|t| !t.trim().is_empty()) else {
            return Err(ApiError(StatusCode::UNAUTHORIZED, "Sign in with your invite link.".into()));
        };
        let person = engine.read(move |core| core.person_for_token(&token)).await.map_err(|_| gone())?;
        match person {
            Ok(Some(person)) => Ok(Me(person)),
            Ok(None) => Err(ApiError(StatusCode::UNAUTHORIZED, "This link no longer works. Ask for a new one.".into())),
            Err(e) => Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
        }
    }
}

fn owner_only(me: &Person) -> Result<(), ApiError> {
    if me.role == Role::Owner {
        Ok(())
    } else {
        Err(ApiError(StatusCode::FORBIDDEN, "Only the workspace's owner can do that.".into()))
    }
}

/// Whether a member (not just the owner) may run the command.
fn members_may(command: &Command) -> bool {
    matches!(
        command,
        Command::Send { .. }
            | Command::AnswerPermission { .. }
            | Command::AnswerApproval { .. }
            | Command::Cancel { .. }
            | Command::RunWorkflow { .. }
    )
}

async fn state(State(engine): State<Engine>, Me(me): Me) -> Result<Json<Value>, ApiError> {
    engine.read(move |core| Json(snapshot(core, &me))).await.map_err(|_| gone())
}

async fn channel(State(engine): State<Engine>, Me(_): Me, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let view = engine.read(move |core| channel_view(core, ChannelId(id))).await.map_err(|_| gone())?;
    view.map(Json).ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "No such channel.".into()))
}

async fn command(
    State(engine): State<Engine>,
    Me(me): Me,
    Json(command): Json<Command>,
) -> Result<Json<Value>, ApiError> {
    if !members_may(&command) {
        owner_only(&me)?;
    }
    let result =
        engine.change(move |core| core.execute_as(Author::Person(me.as_ref()), command)).await.map_err(|_| gone())?;
    match result {
        Ok(outcome) => Ok(Json(json!({ "ok": true, "outcome": outcome }))),
        Err(e) => Err(ApiError(StatusCode::BAD_REQUEST, e.to_string())),
    }
}

async fn people(State(engine): State<Engine>, Me(_): Me) -> Result<Json<Value>, ApiError> {
    let people = engine.read(|core| core.people()).await.map_err(|_| gone())?;
    people.map(|p| Json(json!(p))).map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

#[derive(Deserialize)]
struct Invite {
    name: String,
}

/// Invite someone: they get a token, shown only in this answer.
async fn invite(State(engine): State<Engine>, Me(me): Me, Json(invite): Json<Invite>) -> Result<Json<Value>, ApiError> {
    owner_only(&me)?;
    let result = engine.change(move |core| core.invite(&invite.name, Role::Member)).await.map_err(|_| gone())?;
    match result {
        Ok((person, token)) => Ok(Json(json!({ "person": person, "token": token }))),
        Err(e) => Err(ApiError(StatusCode::BAD_REQUEST, e.to_string())),
    }
}

async fn remove_person(State(engine): State<Engine>, Me(me): Me, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    owner_only(&me)?;
    if me.id == PersonId(id) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "You can't remove yourself.".into()));
    }
    let result = engine.change(move |core| core.remove_person(PersonId(id))).await.map_err(|_| gone())?;
    result.map(|()| Json(json!({ "ok": true }))).map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))
}

/// A WebSocket that sends `{"version": n}` whenever anything changes. Clients then fetch what
/// they show.
async fn events(State(engine): State<Engine>, Me(_): Me, upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(move |socket| push_versions(socket, engine))
}

async fn push_versions(mut socket: WebSocket, engine: Engine) {
    let mut versions = engine.subscribe();
    loop {
        tokio::select! {
            version = versions.recv() => {
                let version = match version {
                    Ok(v) => v,
                    // A slow client missed some; the latest is all it needs.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => return,
                };
                if socket.send(Message::Text(json!({ "version": version }).to_string().into())).await.is_err() {
                    return;
                }
            }
            incoming = socket.recv() => {
                // The client only listens; it closing (or vanishing) ends this.
                if !matches!(incoming, Some(Ok(_))) {
                    return;
                }
            }
        }
    }
}

// What clients see

/// Everything the sidebar and headers need, for one person.
pub fn snapshot(core: &Core, me: &Person) -> Value {
    let agents: Vec<Value> = core
        .agents()
        .iter()
        .map(|a| {
            json!({
                "id": a.id,
                "name": a.name(),
                "role": a.role(),
                "provider": core.active_provider(a.id).map(|p| p.describe()),
                "on_fallback": core.on_fallback(a.id),
                "status": core.agent_status(a.id),
                "direct_channel": core.direct_channel(a.id),
            })
        })
        .collect();
    let channels: Vec<Value> = core.channels().iter().map(|c| channel_summary(core, c)).collect();
    let workflows: Vec<Value> = core
        .workflows()
        .iter()
        .map(|w| {
            let run = core.active_run(w.id).map(|r| json!({ "id": r.id, "status": r.status, "step": r.step }));
            json!({
                "id": w.id,
                "name": w.name(),
                "channel": w.spec.channel,
                "schedule": w.spec.schedule.as_ref().map(|s| s.describe()),
                "enabled": w.spec.enabled,
                "steps": w.spec.steps.len(),
                "run": run,
                "last_status": core.last_run(w.id).map(|r| r.status),
                "next_run": core.next_run_at(w.id).map(|t| core.local_time(t)),
            })
        })
        .collect();
    json!({
        "me": me,
        "people": core.people().unwrap_or_default(),
        "agents": agents,
        "channels": channels,
        "workflows": workflows,
        "busy": core.any_busy(),
    })
}

fn channel_summary(core: &Core, channel: &Channel) -> Value {
    json!({
        "id": channel.id,
        "kind": channel.kind,
        "name": channel.name(),
        "topic": channel.spec.topic,
        "members": channel.spec.members,
        "busy": core.busy(channel.id).iter().map(|(a, s)| json!({ "agent": a, "status": s })).collect::<Vec<_>>(),
        "asking": !core.permissions(channel.id).is_empty()
            || core.workflows().iter().any(|w| w.spec.channel == channel.id
                && core.active_run(w.id).is_some_and(|r| r.status == RunStatus::AwaitingApproval)),
    })
}

/// A channel's latest messages, with what streams and what waits for an answer.
fn channel_view(core: &Core, id: ChannelId) -> Option<Value> {
    let channel = core.channel(id)?;
    let all = core.messages(id);
    let messages: Vec<Value> = all[all.len().saturating_sub(CHANNEL_MESSAGES)..]
        .iter()
        .map(|m| {
            let mut value = json!(m);
            value["streaming"] = json!(core.is_streaming(id, m.id));
            if let MessageBody::Approval { run, approved: None, .. } = &m.body {
                let waiting = core.workflows().iter().any(|w| core.active_run(w.id).is_some_and(|r| r.id == *run));
                value["waiting"] = json!(waiting);
            }
            value
        })
        .collect();
    let permissions: Vec<Value> =
        core.permissions(id).iter().map(|(agent, request)| json!({ "agent": agent, "request": request })).collect();
    let queued: Vec<Value> = channel
        .spec
        .members
        .iter()
        .map(|&a| json!({ "agent": a, "queued": core.queued(a, id) }))
        .filter(|q| q["queued"].as_u64().is_some_and(|n| n > 0))
        .collect();
    let usage = (channel.kind == ChannelKind::Direct)
        .then(|| channel.spec.members.first().and_then(|&a| core.usage(a, id)))
        .flatten();
    Some(json!({
        "channel": channel_summary(core, channel),
        "messages": messages,
        "permissions": permissions,
        "queued": queued,
        "usage": usage,
    }))
}
