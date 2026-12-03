//! The HTTP and WebSocket API, and the web client's files.
//!
//! Every `/api` request carries a person's token: `Authorization: Bearer <token>`, or
//! `?token=<token>` where headers can't be set (the WebSocket). Commands are the core's own
//! [`Command`]s, run as that person.
//!
//! `GET /api/state` answers a [`Snapshot`] and `GET /api/channels/{id}` a channel's
//! [`ChannelMessages`]: its latest, or with `?epoch=…&since=…` only those that changed since; `/api/events` is a WebSocket that says when either may have changed.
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
use rtveli_core::model::{Author, ChannelId, MessageId, Person, PersonId, Role, UsageRange};
use rtveli_core::{ChannelMessages, Command, EarlierMessages, Seen, Snapshot, workflow_file};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::engine::Engine;

/// Messages sent with a channel, newest last.
const CHANNEL_MESSAGES: usize = 300;
/// Older messages sent in one page back, unless asked for fewer.
const EARLIER_PAGE: usize = 100;
/// Reaching back to a message, how many more come before it, and the most one page brings.
const REVEAL_CONTEXT: usize = 20;
const REACH_BACK: usize = 5_000;

/// How often the events socket pings, so proxies don't close it for being idle.
const PING_EVERY: std::time::Duration = std::time::Duration::from_secs(25);

pub fn router(engine: Engine) -> Router {
    router_with(engine, crate::limits::Rates::default())
}

/// The router with these rate limits (tests use tight ones).
pub fn router_with(engine: Engine, rates: crate::limits::Rates) -> Router {
    let limits = crate::limits::Limits::new(rates);
    let renderer = crate::render::Renderer::default();
    Router::new()
        .route("/", get(|| async { file("text/html; charset=utf-8", include_str!("web/index.html")) }))
        .route("/app.js", get(|| async { file("text/javascript; charset=utf-8", include_str!("web/app.js")) }))
        .route(
            "/workflow.js",
            get(|| async { file("text/javascript; charset=utf-8", include_str!("web/workflow.js")) }),
        )
        .route(
            "/workflow_panel.js",
            get(|| async { file("text/javascript; charset=utf-8", include_str!("web/workflow_panel.js")) }),
        )
        .route(
            "/workflow_runs.js",
            get(|| async { file("text/javascript; charset=utf-8", include_str!("web/workflow_runs.js")) }),
        )
        .route(
            "/workflow_pointer.js",
            get(|| async { file("text/javascript; charset=utf-8", include_str!("web/workflow_pointer.js")) }),
        )
        .route(
            "/workflow_undo.js",
            get(|| async { file("text/javascript; charset=utf-8", include_str!("web/workflow_undo.js")) }),
        )
        .route(
            "/workflow_select.js",
            get(|| async { file("text/javascript; charset=utf-8", include_str!("web/workflow_select.js")) }),
        )
        .route(
            "/workflow_kinds.js",
            get(|| async { file("text/javascript; charset=utf-8", include_str!("web/workflow_kinds.js")) }),
        )
        .route(
            "/workflow_split.js",
            get(|| async { file("text/javascript; charset=utf-8", include_str!("web/workflow_split.js")) }),
        )
        .route(
            "/workflow_start.js",
            get(|| async { file("text/javascript; charset=utf-8", include_str!("web/workflow_start.js")) }),
        )
        .route(
            "/workflow_tools.js",
            get(|| async { file("text/javascript; charset=utf-8", include_str!("web/workflow_tools.js")) }),
        )
        .route("/threads.js", get(|| async { file("text/javascript; charset=utf-8", include_str!("web/threads.js")) }))
        .route("/icons.js", get(|| async { file("text/javascript; charset=utf-8", include_str!("web/icons.js")) }))
        .route("/style.css", get(|| async { file("text/css; charset=utf-8", include_str!("web/style.css")) }))
        .route("/workflow.css", get(|| async { file("text/css; charset=utf-8", include_str!("web/workflow.css")) }))
        // The Marketplace's listings, as the desktop app reads them.
        .route("/catalog.json", get(|| async { file("application/json", rtveli_core::CATALOG_JSON) }))
        // What changed lately: the same page the desktop app's Help opens.
        .route(
            "/whats-new.md",
            get(|| async { file("text/markdown; charset=utf-8", include_str!("../../../assets/whats-new.md")) }),
        )
        // Rtveli's mark, for a light and a dark theme, and the same on a tile for the browser's
        // tab: the drawings in `assets/logo`. The page shows the mark small, so it gets the small one.
        .route(
            "/logo.svg",
            get(|| async { file("image/svg+xml", include_str!("../../../assets/logo/rtveli-logo-small.svg")) }),
        )
        .route(
            "/logo-dark.svg",
            get(|| async { file("image/svg+xml", include_str!("../../../assets/logo/rtveli-logo-small-on-dark.svg")) }),
        )
        .route(
            "/icon.svg",
            get(|| async { file("image/svg+xml", include_str!("../../../assets/logo/rtveli-app-icon.svg")) }),
        )
        .route("/locales.json", get(locales))
        .route("/locales/{file}", get(locale))
        .route("/api/state", get(state))
        .route("/api/channels/{id}", get(channel))
        .route("/api/channels/{id}/earlier", get(earlier))
        .route("/api/threads/{id}", get(thread))
        .route("/api/threads/{id}/earlier", get(thread_earlier))
        .route("/api/channels/{id}/export", get(export_chat))
        .route("/api/agents/{id}/changes", get(changes))
        .route("/api/search", get(search))
        .route("/api/usage", get(usage))
        .route("/api/workflows/{id}/runs", get(workflow_runs))
        .route("/api/workflows/{id}/file", get(workflow_file))
        .route("/api/workflow-templates", get(workflow_templates))
        .route(
            "/api/workflow-file",
            post(read_workflow_file)
                .layer(axum::extract::DefaultBodyLimit::max(rtveli_core::workflow_file::MAX_FILE_BYTES)),
        )
        .route("/api/workflow-file/match", post(match_workflow_file))
        .route("/api/activity", get(activity))
        .route("/api/hooks/{token}", post(hook))
        .route(
            "/api/workflows/{id}/hook/{token}",
            // Room to say a delivery over the limit was too big, rather than only refusing it.
            post(workflow_hook).layer(axum::extract::DefaultBodyLimit::max(2 * rtveli_core::model::MAX_DELIVERY_BYTES)),
        )
        .route("/api/channels/{id}/files", get(files))
        .route(
            "/api/attachments",
            // Room for the largest attachment the core takes; it says so when one is bigger.
            post(attach).layer(axum::extract::DefaultBodyLimit::max(
                usize::try_from(rtveli_core::model::Attachment::MAX_SIZE).unwrap_or(usize::MAX) + 1024,
            )),
        )
        .route("/api/attachments/{id}", get(attachment))
        .route("/api/command", post(command))
        .route("/api/people", get(people).post(invite))
        .route("/api/people/{id}", delete(remove_person))
        .route("/api/events", get(events))
        .route(
            "/api/render",
            post(move |me: Me, request: Json<crate::render::Request>| render(renderer.clone(), me, request))
                // Room for the longest source written out in JSON's escapes; it says so when longer.
                .layer(axum::extract::DefaultBodyLimit::max(8 * crate::render::MAX_SOURCE_BYTES)),
        )
        .with_state(engine)
        .layer(axum::middleware::from_fn(move |request, next| crate::limits::limit(limits.clone(), request, next)))
        // Outermost, so refusals from the limits carry the headers too.
        .layer(axum::middleware::map_response(guard))
}

/// What every answer tells the browser, so another site can't run the web client in a frame
/// (and trick someone into pressing its buttons) or slip a script into it, and the server's
/// address isn't sent along to the pages people open from it.
///
/// The page runs only its own two scripts and talks only to this server (`connect-src 'self'`
/// covers the events socket). Styles allow inline attributes because `el()` sets avatars'
/// sizes and colours that way. Pictures come from this server, the attachments the client
/// fetched (`blob:`) and the stylesheet's own drawings (`data:`).
/// HSTS is left to the HTTPS proxy in front: over plain HTTP browsers ignore it.
const SECURITY_HEADERS: [(header::HeaderName, &str); 4] = [
    (
        header::CONTENT_SECURITY_POLICY,
        "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; \
         connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'",
    ),
    (header::X_FRAME_OPTIONS, "DENY"),
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (header::REFERRER_POLICY, "no-referrer"),
];

async fn guard(mut response: Response) -> Response {
    let headers = response.headers_mut();
    for (name, value) in SECURITY_HEADERS {
        headers.entry(name).or_insert(header::HeaderValue::from_static(value));
    }
    response
}

/// The router for a workspace shared from someone's own computer: the same API, for devices on
/// the networks nearby only.
pub fn router_nearby(engine: Engine, rates: crate::limits::Rates) -> Router {
    router_with(engine, rates).layer(axum::middleware::from_fn(crate::limits::nearby_only))
}

/// The languages Rtveli speaks, for the web client's picker: `[{"id": "en", "name": "English"}]`.
async fn locales() -> Response {
    let list: Vec<Value> = rtveli_i18n::LANGUAGES.iter().map(|l| json!({ "id": l.id, "name": l.name })).collect();
    ([(header::CONTENT_TYPE, "application/json")], Json(list)).into_response()
}

/// A language's words, `/locales/ka.json`: the English to its words.
async fn locale(Path(file): Path<String>) -> Result<Response, ApiError> {
    let id = file.strip_suffix(".json").unwrap_or(&file);
    let words =
        rtveli_i18n::words_json(id).ok_or_else(|| ApiError(StatusCode::NOT_FOUND, format!("No language {id}.")))?;
    Ok(file_json(words))
}

fn file_json(body: &'static str) -> Response {
    ([(header::CONTENT_TYPE, "application/json; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")], body)
        .into_response()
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
            | Command::EditMessage { .. }
            | Command::AnswerPermission { .. }
            // A rule (always) stays the owners'.
            | Command::AllowSite { always: false, .. }
            | Command::AnswerApproval { .. }
            | Command::Cancel { .. }
            | Command::CancelQueued { .. }
            | Command::MoveQueued { .. }
            | Command::RunQueuedNow { .. }
            | Command::SteerQueued { .. }
            | Command::Steer { .. }
            | Command::AskSideQuestion { .. }
            | Command::StopSideQuestion { .. }
            | Command::DismissSideQuestion { .. }
            | Command::RestartAgent { .. }
            | Command::AnswerQuestion { .. }
            | Command::AnswerPlan { .. }
            | Command::SendAttempts { .. }
            | Command::ReviewBranch { .. }
            | Command::RunWorkflow { .. }
            | Command::MarkRead { .. }
            | Command::PinChat { .. }
            | Command::CreateTask { .. }
            | Command::UpdateTask { .. }
            | Command::MoveTask { .. }
            | Command::StartTask { .. }
            // Threads: members start, write in and look after them as in chats; deleting and
            // merging stay the owners'.
            | Command::StartThread { .. }
            | Command::StopThread { .. }
            | Command::RenameThread { .. }
            | Command::ArchiveThread { .. }
            | Command::RestoreThread { .. }
    )
}

/// A Mermaid diagram or maths drawn for the web and iOS clients, for anyone signed in: SVG or PNG,
/// with `X-Baseline` for maths and `X-Scale` for PNGs, or 422 when the source doesn't draw (clients show it as text).
/// It needs nothing from `Core`, so it runs beside the engine rather than through it.
async fn render(
    renderer: crate::render::Renderer,
    Me(_): Me,
    Json(request): Json<crate::render::Request>,
) -> Result<Response, ApiError> {
    use crate::render::RenderError;
    let image = match renderer.render(request).await {
        Ok(image) => image,
        // Worth asking again: clients keep a 422 as "doesn't draw", and this one may yet.
        Err(e @ (RenderError::Busy | RenderError::StillDrawing)) => {
            let mut response = ApiError(StatusCode::SERVICE_UNAVAILABLE, e.to_string()).into_response();
            response.headers_mut().insert(header::RETRY_AFTER, header::HeaderValue::from_static("2"));
            return Ok(response);
        }
        Err(e) => {
            let status = match e {
                RenderError::TooLong => StatusCode::PAYLOAD_TOO_LARGE,
                RenderError::BadScale => StatusCode::BAD_REQUEST,
                _ => StatusCode::UNPROCESSABLE_ENTITY,
            };
            return Err(ApiError(status, e.to_string()));
        }
    };
    let mut response = ([(header::CONTENT_TYPE, image.content_type())], image.bytes.clone()).into_response();
    if let Some(baseline) = image.baseline
        && let Ok(value) = header::HeaderValue::from_str(&format!("{baseline:.4}"))
    {
        response.headers_mut().insert("x-baseline", value);
    }
    // What a PNG was drawn at: less than asked when that would have been too big.
    if let Some(scale) = image.scale
        && let Ok(value) = header::HeaderValue::from_str(&format!("{scale:.4}"))
    {
        response.headers_mut().insert("x-scale", value);
    }
    Ok(response)
}

async fn state(State(engine): State<Engine>, Me(me): Me) -> Result<Json<Snapshot>, ApiError> {
    let reader = me.id;
    let hosted = engine.is_hosted();
    let mut snapshot = engine
        .read(move |core| {
            let mut snapshot = core.snapshot_for(Some(reader));
            if hosted {
                // Phones paired with this computer act as its owner: they share their pins.
                snapshot.pinned = core.pinned_for(None).to_vec();
            }
            snapshot
        })
        .await
        .map_err(|_| gone())?;
    if me.role != Role::Owner {
        // The vault is the owners': members see no secret, not even its name. An agent's ask
        // keeps its name and why, as its card in the chat shows them, but not what's in the vault.
        snapshot.secrets.clear();
        snapshot.app_secrets.clear();
        snapshot.secrets_gone.clear();
        // Accounts' names and states are everyone's to see; where their folders are on the
        // server, and which secret and variable they sign in with, are the owners'.
        for state in &mut snapshot.accounts {
            match &mut state.account.sign_in {
                rtveli_core::model::SignIn::Folder { path } => path.clear(),
                rtveli_core::model::SignIn::Secret { secret, variable } => {
                    *secret = rtveli_core::model::SecretId(0);
                    *variable = None;
                }
            }
            state.sign_in_command = None;
        }
        for need in &mut snapshot.needs {
            if let rtveli_core::Need::Secret { exists, scope, .. } = need {
                *exists = false;
                *scope = None;
            }
        }
    }
    snapshot.me = Some(me);
    snapshot.desktop = engine.is_hosted();
    Ok(Json(snapshot))
}

/// What a client already has of a channel: `?epoch=…&since=…` from its last answer.
#[derive(Deserialize)]
struct SeenQuery {
    epoch: Option<u64>,
    since: Option<u64>,
}

async fn channel(
    State(engine): State<Engine>,
    Me(_): Me,
    Path(id): Path<i64>,
    Query(seen): Query<SeenQuery>,
) -> Result<Json<ChannelMessages>, ApiError> {
    let seen = seen.epoch.zip(seen.since).map(|(epoch, rev)| Seen { epoch, rev });
    let messages = engine.read(move |core| core.channel_messages(ChannelId(id), seen, CHANNEL_MESSAGES)).await;
    messages.map_err(|_| gone())?.map(Json).ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "No such channel.".into()))
}

/// A thread's messages, as `GET /api/channels/{id}` sends a channel's: what changed since the
/// client's revision, or the latest.
async fn thread(
    State(engine): State<Engine>,
    Me(_): Me,
    Path(id): Path<i64>,
    Query(seen): Query<SeenQuery>,
) -> Result<Json<ChannelMessages>, ApiError> {
    let seen = seen.epoch.zip(seen.since).map(|(epoch, rev)| Seen { epoch, rev });
    let thread = rtveli_core::model::ThreadId(id);
    let messages = engine.read(move |core| core.thread_messages_since(thread, seen, CHANNEL_MESSAGES)).await;
    messages
        .map_err(|_| gone())?
        .map(Json)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "That thread is gone.".into()))
}

/// A page of a thread's messages from before `before`, oldest first, and whether there are more.
async fn thread_earlier(
    State(engine): State<Engine>,
    Me(_): Me,
    Path(id): Path<i64>,
    Query(query): Query<EarlierQuery>,
) -> Result<Json<EarlierMessages>, ApiError> {
    let limit = query.limit.unwrap_or(EARLIER_PAGE).clamp(1, CHANNEL_MESSAGES);
    let (thread, before) = (rtveli_core::model::ThreadId(id), MessageId(query.before));
    let page = engine.read(move |core| core.thread_messages_before(thread, before, limit)).await.map_err(|_| gone())?;
    page.map(|(messages, more)| Json(EarlierMessages { messages, more })).map_err(|e| match e {
        rtveli_core::CoreError::NoSuchThread => ApiError(StatusCode::NOT_FOUND, e.to_string()),
        e => ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    })
}

#[derive(Deserialize)]
struct EarlierQuery {
    before: i64,
    limit: Option<usize>,
    /// Reach back at least to this message, with a little before it: a search hit to show.
    to: Option<i64>,
}

/// A page of a channel's messages from before `before`, oldest first, and whether there are more.
async fn earlier(
    State(engine): State<Engine>,
    Me(_): Me,
    Path(id): Path<i64>,
    Query(query): Query<EarlierQuery>,
) -> Result<Json<EarlierMessages>, ApiError> {
    let limit = query.limit.unwrap_or(EARLIER_PAGE).clamp(1, CHANNEL_MESSAGES);
    let (channel, before) = (ChannelId(id), MessageId(query.before));
    let page = engine
        .read(move |core| {
            core.channel(channel)?;
            let limit = match query.to {
                Some(to) => match core.count_messages_between(channel, MessageId(to), before) {
                    Ok(n) => (n + REVEAL_CONTEXT).clamp(limit, REACH_BACK),
                    Err(e) => return Some(Err(e)),
                },
                None => limit,
            };
            Some(core.messages_before(channel, before, limit))
        })
        .await
        .map_err(|_| gone())?
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "No such channel.".into()))?;
    page.map(|(messages, more)| Json(EarlierMessages { messages, more }))
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

#[derive(Deserialize)]
struct UsageQuery {
    /// How many days back, today included: 7, 30 or 90. Read as text, so a wrong one is told
    /// which are right.
    days: Option<String>,
}

/// What agents spent over the last `days` days (30 unless said), for anyone signed in; prices
/// are the owner's to change.
async fn usage(
    State(engine): State<Engine>,
    Me(_): Me,
    Query(query): Query<UsageQuery>,
) -> Result<Json<rtveli_core::model::UsageReport>, ApiError> {
    let range = match query.days {
        None => UsageRange::default(),
        // Exactly "7", "30" or "90": not "07", and not a number that happens to parse.
        Some(days) => UsageRange::ALL
            .into_iter()
            .find(|range| range.days().to_string() == days)
            .ok_or_else(|| ApiError(StatusCode::BAD_REQUEST, "Usage covers the last 7, 30 or 90 days.".into()))?,
    };
    let report = engine.read(move |core| core.usage_report(range)).await.map_err(|_| gone())?;
    report.map(Json).map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

/// A chat as Markdown, for anyone signed in (who can read it anyway).
async fn export_chat(State(engine): State<Engine>, Me(_): Me, Path(id): Path<i64>) -> Result<Response, ApiError> {
    let text = engine.read(move |core| core.export_chat(ChannelId(id))).await.map_err(|_| gone())?;
    let text = text.map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    Ok(([(header::CONTENT_TYPE, "text/markdown; charset=utf-8")], text).into_response())
}

/// The activity log, newest first: owners only, as it says who did what.
async fn activity(
    State(engine): State<Engine>,
    Me(me): Me,
) -> Result<Json<Vec<rtveli_core::model::Activity>>, ApiError> {
    owner_only(&me)?;
    let log = engine.read(|core| core.activity()).await.map_err(|_| gone())?;
    log.map(Json).map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

/// A workflow's latest runs, newest first, for anyone signed in.
async fn workflow_runs(
    State(engine): State<Engine>,
    Me(_): Me,
    Path(id): Path<i64>,
) -> Result<Json<Vec<rtveli_core::model::Run>>, ApiError> {
    let id = rtveli_core::model::WorkflowId(id);
    let runs = engine
        .read(move |core| core.workflow(id).is_some().then(|| core.workflow_runs(id)))
        .await
        .map_err(|_| gone())?
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "There's no such workflow.".into()))?;
    runs.map(Json).map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

/// A workflow as a file to download, `{slug}.rtveli-workflow.json`: owners only, like
/// everything about making workflows.
async fn workflow_file(State(engine): State<Engine>, Me(me): Me, Path(id): Path<i64>) -> Result<Response, ApiError> {
    owner_only(&me)?;
    let id = rtveli_core::model::WorkflowId(id);
    let file = engine
        .read(move |core| {
            let workflow = core.workflow(id)?;
            let channel = core.channel(workflow.spec.channel).map(|c| c.name());
            let file = workflow_file::to_file(&workflow.spec, core.agents(), channel);
            Some(file.map(|file| (workflow_file::file_name(workflow.name()), file)))
        })
        .await
        .map_err(|_| gone())?
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "There's no such workflow.".into()))?;
    let (name, file) = file.map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8".to_string()),
            (header::CONTENT_DISPOSITION, attachment_named(&name)),
        ],
        file.to_json(),
    )
        .into_response())
}

/// `attachment` under `name`: as UTF-8 for browsers (RFC 6266), and with what isn't plain ASCII
/// as `_` for anything older.
fn attachment_named(name: &str) -> String {
    let plain: String = name
        .chars()
        .map(|c| if (c.is_ascii_graphic() || c == ' ') && c != '"' && c != '\\' { c } else { '_' })
        .collect();
    let mut encoded = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{encoded}")
}

/// The ready-made workflows a new one can start from, each with its slots, for anyone signed in.
async fn workflow_templates(Me(_): Me) -> Json<Value> {
    let templates: Vec<Value> = workflow_file::workflow_templates()
        .into_iter()
        .map(|t| {
            let slots = t.file.slots();
            json!({ "id": t.id, "title": t.title, "description": t.description, "file": t.file, "slots": slots })
        })
        .collect();
    Json(json!(templates))
}

#[derive(Deserialize)]
struct FileQuery {
    channel: Option<i64>,
}

/// An uploaded workflow file, read: the file, its slots, and a first pick for each from the
/// channel's agents. The channel is `?channel=…`, or else the group channel the file names. Owners
/// only; up to [`workflow_file::MAX_FILE_BYTES`].
async fn read_workflow_file(
    State(engine): State<Engine>,
    Me(me): Me,
    Query(query): Query<FileQuery>,
    body: Result<axum::body::Bytes, axum::extract::rejection::BytesRejection>,
) -> Result<Json<Value>, ApiError> {
    owner_only(&me)?;
    let too_big = || ApiError(StatusCode::PAYLOAD_TOO_LARGE, workflow_file::FileError::TooBig.to_string());
    let body = body.map_err(|_| too_big())?;
    let text = std::str::from_utf8(&body)
        .map_err(|_| ApiError(StatusCode::BAD_REQUEST, workflow_file::FileError::NotAWorkflow.to_string()))?;
    let file = workflow_file::from_file(text).map_err(|e| match e {
        workflow_file::FileError::TooBig => too_big(),
        e => ApiError(StatusCode::BAD_REQUEST, e.to_string()),
    })?;
    let (channel, read) = (query.channel.map(ChannelId), file.clone());
    let (channel, slots, suggestions) = engine
        .read(move |core| {
            let channel = channel.or_else(|| workflow_file::hinted_channel(&read, core.channels()));
            let (slots, suggestions) = matched(core, &read, channel);
            (channel, slots, suggestions)
        })
        .await
        .map_err(|_| gone())?;
    Ok(Json(json!({ "file": file, "slots": slots, "suggestions": suggestions, "channel": channel })))
}

/// A file's slots, and a first pick for each from `channel`'s agents (none without a channel).
fn matched(
    core: &rtveli_core::Core,
    file: &workflow_file::WorkflowFile,
    channel: Option<ChannelId>,
) -> (Vec<workflow_file::Slot>, Vec<Option<rtveli_core::model::AgentId>>) {
    let slots = file.slots();
    let members = channel.and_then(|c| core.channel(c)).map(|c| workflow_file::members_of(c, core.agents()));
    let suggestions = workflow_file::suggest(&slots, members.unwrap_or_default());
    (slots, suggestions)
}

#[derive(Deserialize)]
struct MatchRequest {
    file: Value,
    channel: Option<i64>,
}

/// A file's (or template's) slots and first picks again, for another channel: owners only.
async fn match_workflow_file(
    State(engine): State<Engine>,
    Me(me): Me,
    Json(request): Json<MatchRequest>,
) -> Result<Json<Value>, ApiError> {
    owner_only(&me)?;
    let file = sent_file(&request.file)?;
    let channel = request.channel.map(ChannelId);
    let (slots, suggestions) = engine.read(move |core| matched(core, &file, channel)).await.map_err(|_| gone())?;
    Ok(Json(json!({ "slots": slots, "suggestions": suggestions })))
}

/// A file a client sent back, checked as an upload is.
fn sent_file(file: &Value) -> Result<workflow_file::WorkflowFile, ApiError> {
    workflow_file::from_file(&file.to_string()).map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))
}

/// What an isolated agent's branch changed, file by file. Anyone may look; only owners merge.
async fn changes(
    State(engine): State<Engine>,
    Me(_): Me,
    Path(id): Path<i64>,
) -> Result<Json<Vec<rtveli_core::model::FileEdit>>, ApiError> {
    let changes = engine.read(move |core| core.changes(rtveli_core::model::AgentId(id))).await.map_err(|_| gone())?;
    changes.map(Json).map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))
}

/// The files people can mention with `@` in a channel, for anyone signed in.
async fn files(State(engine): State<Engine>, Me(_): Me, Path(id): Path<i64>) -> Result<Json<Vec<String>>, ApiError> {
    let files = engine.read(move |core| core.files(ChannelId(id))).await.map_err(|_| gone())?;
    files.map(Json).map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))
}

/// A webhook: whoever has its address may post. A task it asks for goes on the board.
async fn hook(
    State(engine): State<Engine>,
    Path(token): Path<String>,
    Json(payload): Json<Value>,
) -> Result<Response, ApiError> {
    // A wrong address changes nothing, so it mustn't make every client fetch again.
    let asked = token.clone();
    if !engine.read(move |core| core.knows_hook(&asked)).await.map_err(|_| gone())? {
        return Err(ApiError(StatusCode::NOT_FOUND, "No webhook has that address.".into()));
    }
    let made = engine.change(move |core| core.hook_task(&token, &payload)).await.map_err(|_| gone())?;
    match made {
        Ok(Some(task)) => Ok((StatusCode::CREATED, Json(json!({ "ok": true, "task": task }))).into_response()),
        // Nothing asked for (GitHub's ping, a closed issue): fine, nothing to do.
        Ok(None) => Ok((StatusCode::ACCEPTED, Json(json!({ "ok": true, "task": null }))).into_response()),
        Err(rtveli_core::CoreError::NoSuchHook) => {
            Err(ApiError(StatusCode::NOT_FOUND, "No webhook has that address.".into()))
        }
        Err(e) => Err(ApiError(StatusCode::BAD_REQUEST, e.to_string())),
    }
}

/// A workflow's webhook: whoever has its address may post. JSON starts a run with the fields
/// it brings; anything else, or a delivery while the workflow is paused or running, is answered
/// and kept as ignored, with why. A desktop app sharing its core with phones doesn't take them:
/// it has no address the internet reaches, and only devices nearby may connect to it.
async fn workflow_hook(
    State(engine): State<Engine>,
    Path((id, token)): Path<(i64, String)>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, ApiError> {
    if engine.is_hosted() {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "Workflow webhooks work on a server: this computer doesn't take them.".into(),
        ));
    }
    let github_event = headers.get("x-github-event").and_then(|v| v.to_str().ok()).map(String::from);
    let workflow = rtveli_core::model::WorkflowId(id);
    // A wrong address changes nothing, so it mustn't make every client fetch again.
    let asked = token.clone();
    if !engine.read(move |core| core.knows_workflow_hook(workflow, &asked)).await.map_err(|_| gone())? {
        return Err(ApiError(StatusCode::NOT_FOUND, "No workflow has that address.".into()));
    }
    let delivered = engine
        .change(move |core| {
            let post = rtveli_core::HookPost { github_event: github_event.as_deref(), body: &body };
            core.workflow_hook(workflow, &token, post)
        })
        .await
        .map_err(|_| gone())?;
    match delivered.map(|d| d.outcome) {
        Ok(rtveli_core::model::DeliveryOutcome::Started { run }) => {
            Ok((StatusCode::CREATED, Json(json!({ "ok": true, "run": run }))).into_response())
        }
        Ok(rtveli_core::model::DeliveryOutcome::Ignored { reason }) => {
            Ok((StatusCode::ACCEPTED, Json(json!({ "ok": true, "run": null, "ignored": reason.describe() })))
                .into_response())
        }
        Ok(rtveli_core::model::DeliveryOutcome::Unknown) => {
            Ok((StatusCode::ACCEPTED, Json(json!({ "ok": true, "run": null }))).into_response())
        }
        Err(rtveli_core::CoreError::NoSuchWorkflowHook) => {
            Err(ApiError(StatusCode::NOT_FOUND, "No workflow has that address.".into()))
        }
        Err(e) => Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

#[derive(Deserialize)]
struct AttachQuery {
    name: String,
}

/// Keep an uploaded file to attach to a message, for anyone signed in (who may send messages).
async fn attach(
    State(engine): State<Engine>,
    Me(_): Me,
    Query(query): Query<AttachQuery>,
    body: axum::body::Bytes,
) -> Result<Json<rtveli_core::model::Attachment>, ApiError> {
    let attached = engine.change(move |core| core.attach(&query.name, &body)).await.map_err(|_| gone())?;
    attached.map(Json).map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))
}

/// An attached file, to anyone signed in. Only files Rtveli kept are served.
async fn attachment(State(engine): State<Engine>, Me(_): Me, Path(id): Path<i64>) -> Result<Response, ApiError> {
    let id = rtveli_core::model::AttachmentId(id);
    let found = engine.read(move |core| core.attachment(id)).await.map_err(|_| gone())?;
    let missing = || ApiError(StatusCode::NOT_FOUND, "That attachment is gone.".into());
    let attachment =
        found.map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?.ok_or_else(missing)?;
    let bytes = tokio::fs::read(&attachment.path).await.map_err(|_| missing())?;
    let kind = match attachment.name.rsplit('.').next().map(str::to_lowercase).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("txt" | "md" | "log" | "csv") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    };
    // Pictures show in the page; anything else downloads, under its own name.
    let disposition = if kind.starts_with("image/") { "inline" } else { "attachment" };
    let name = attachment.name.replace(['"', '\\', '\r', '\n'], "_");
    Ok((
        [
            (header::CONTENT_TYPE, kind.to_string()),
            (header::CONTENT_DISPOSITION, format!("{disposition}; filename=\"{name}\"")),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        ],
        bytes,
    )
        .into_response())
}

#[derive(serde::Deserialize)]
struct SearchQuery {
    q: String,
}

/// What was said that matches `q`, for anyone signed in.
async fn search(
    State(engine): State<Engine>,
    Me(_): Me,
    axum::extract::Query(query): axum::extract::Query<SearchQuery>,
) -> Result<Json<Vec<rtveli_core::model::SearchHit>>, ApiError> {
    let hits = engine.read(move |core| core.search(&query.q)).await.map_err(|_| gone())?;
    hits.map(Json).map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))
}

async fn command(State(engine): State<Engine>, Me(me): Me, Json(json): Json<Value>) -> Result<Json<Value>, ApiError> {
    // Read once here to see who may run it, and again by the core, which fills in what an older
    // client left out from what's stored.
    let command: Command = serde_json::from_value(json.clone())
        .map_err(|e| ApiError(StatusCode::UNPROCESSABLE_ENTITY, format!("Rtveli couldn't read that command: {e}")))?;
    if !members_may(&command) {
        owner_only(&me)?;
    }
    // Phones paired with this computer act as its owner: they pin for the person at it.
    let author = if engine.is_hosted() && matches!(command, Command::PinChat { .. }) {
        Author::User
    } else {
        Author::Person(me.as_ref())
    };
    let result = engine
        .change(move |core| core.command_from_json(json).and_then(|command| core.execute_as(author, command)))
        .await
        .map_err(|_| gone())?;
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
    let by = Author::Person(me.as_ref());
    let result = engine
        .change(move |core| core.acting_as(by, |core| core.invite(&invite.name, Role::Member)))
        .await
        .map_err(|_| gone())?;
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
    let by = Author::Person(me.as_ref());
    let result = engine
        .change(move |core| core.acting_as(by, |core| core.remove_person(PersonId(id))))
        .await
        .map_err(|_| gone())?;
    result.map(|()| Json(json!({ "ok": true }))).map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))
}

/// A WebSocket that sends `{"version": n}` whenever anything changes. Clients then fetch what
/// they show.
async fn events(State(engine): State<Engine>, Me(_): Me, upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(move |socket| push_versions(socket, engine))
}

async fn push_versions(mut socket: WebSocket, engine: Engine) {
    let mut versions = engine.subscribe();
    let mut ping = tokio::time::interval(PING_EVERY);
    ping.tick().await;
    loop {
        tokio::select! {
            _ = ping.tick() => {
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    return;
                }
            }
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
