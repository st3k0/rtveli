//! The server over real HTTP: two people, three scripted agents, one channel.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use rtveli_core::model::Role;
use rtveli_core::{Command, Core};
use rtveli_server::test_support::{TestServer, demo_server};
use serde_json::{Value, json};

use rtveli_server::Engine;

struct Server {
    url: String,
    owner: String,
    lela: String,
    _server: TestServer,
}

/// A server with the demo team, an owner and a member called Lela.
fn server() -> Server {
    let server = demo_server();
    Server { url: server.url.clone(), owner: server.owner.clone(), lela: server.member.clone(), _server: server }
}

fn http() -> ureq::Agent {
    ureq::Agent::config_builder().http_status_as_error(false).build().into()
}

impl Server {
    fn get(&self, token: &str, path: &str) -> (u16, Value) {
        let mut response = http()
            .get(format!("{}{path}", self.url))
            .header("Authorization", format!("Bearer {token}"))
            .call()
            .unwrap();
        (response.status().as_u16(), response.body_mut().read_json().unwrap_or(Value::Null))
    }

    fn command(&self, token: &str, command: Value) -> (u16, Value) {
        let mut response = http()
            .post(format!("{}/api/command", self.url))
            .header("Authorization", format!("Bearer {token}"))
            .send_json(command)
            .unwrap();
        (response.status().as_u16(), response.body_mut().read_json().unwrap_or(Value::Null))
    }

    /// Fetch the state and the channel's messages until `done` holds; the messages then.
    fn wait(&self, channel: i64, done: impl Fn(&Value, &Value) -> bool) -> Value {
        let start = Instant::now();
        loop {
            let (_, state) = self.get(&self.owner, "/api/state");
            let (_, view) = self.get(&self.owner, &format!("/api/channels/{channel}"));
            if done(&state, &view) {
                return view;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "timed out: {view:#}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn ids(state: &Value, list: &str, name: &str) -> i64 {
    state[list].as_array().unwrap().iter().find(|x| x["name"] == name).unwrap()["id"].as_i64().unwrap()
}

#[test]
fn two_people_and_three_agents_share_a_channel() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    assert_eq!(state["me"]["name"], "Mirian");
    let booking = ids(&state, "channels", "booking-app");
    let (giorgi, tamar, mariam) =
        (ids(&state, "agents", "Giorgi"), ids(&state, "agents", "Tamar"), ids(&state, "agents", "Mariam"));

    // The owner brings Mariam into #booking-app; a member may not.
    let spec =
        json!({ "name": "booking-app", "topic": "Open the autumn bookings", "members": [giorgi, tamar, mariam] });
    let (status, _) =
        server.command(&server.lela, json!({ "command": "update_channel", "channel": booking, "spec": spec }));
    assert_eq!(status, 403);
    let (status, _) =
        server.command(&server.owner, json!({ "command": "update_channel", "channel": booking, "spec": spec }));
    assert_eq!(status, 200);

    // Two people write; three agents work, one handing off to another. The demo's history
    // comes before what they do.
    let (_, view) = server.get(&server.owner, &format!("/api/channels/{booking}"));
    let before = view["messages"].as_array().unwrap().len();
    let text = "@Giorgi fix the failing booking test, then get Tamar to review";
    assert_eq!(server.command(&server.lela, json!({ "command": "send", "channel": booking, "text": text })).0, 200);
    let text = "@Mariam write this week's report";
    assert_eq!(server.command(&server.owner, json!({ "command": "send", "channel": booking, "text": text })).0, 200);
    let view = server.wait(booking, |state, v| {
        let said = |id: i64| {
            v["messages"].as_array().unwrap()[before..]
                .iter()
                .any(|m| m["author"]["id"] == id && m["body"]["type"] == "agent")
        };
        let channel = state["channels"].as_array().unwrap().iter().find(|c| c["id"] == booking).unwrap();
        let idle = channel["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["status"] != "Working" && s["status"] != "Starting" && s["queued"] == 0);
        idle && said(tamar) && said(mariam)
    });

    let messages = &view["messages"].as_array().unwrap()[before..];
    let people: Vec<&str> = messages
        .iter()
        .filter(|m| m["author"]["kind"] == "person")
        .filter_map(|m| m["author"]["name"].as_str())
        .collect();
    assert_eq!(people, ["Lela", "Mirian"]);
    assert!(messages.iter().any(|m| m["body"]["type"] == "handoff" && m["body"]["to"]["name"] == "Tamar"));
    let agents: std::collections::BTreeSet<&str> = messages
        .iter()
        .filter(|m| m["author"]["kind"] == "agent")
        .filter_map(|m| m["author"]["name"].as_str())
        .collect();
    assert_eq!(agents.into_iter().collect::<Vec<_>>(), ["Giorgi", "Mariam", "Tamar"]);
}

#[test]
fn tokens_guard_everything_and_invites_make_new_ones() {
    let server = server();
    let mut response = http().get(format!("{}/api/state", server.url)).call().unwrap();
    assert_eq!(response.status().as_u16(), 401);
    assert!(response.body_mut().read_json::<Value>().unwrap()["error"].as_str().unwrap().contains("invite link"));
    assert_eq!(server.get("not-a-token", "/api/state").0, 401);
    // The WebSocket takes the token in the query (browsers can't set its headers).
    assert_eq!(
        http().get(format!("{}/api/state?token={}", server.url, server.lela)).call().unwrap().status().as_u16(),
        200
    );

    // Only the owner invites; the new token works at once.
    let invite = |token: &str| {
        http()
            .post(format!("{}/api/people", server.url))
            .header("Authorization", format!("Bearer {token}"))
            .send_json(json!({ "name": "Levan" }))
            .unwrap()
    };
    assert_eq!(invite(&server.lela).status().as_u16(), 403);
    let mut answer = invite(&server.owner);
    let answer: Value = answer.body_mut().read_json().unwrap();
    let levan = answer["token"].as_str().unwrap();
    assert_eq!(server.get(levan, "/api/state").1["me"]["name"], "Levan");
    // Members can't make agents: an agent's command runs on the server.
    let spec = json!({ "name": "Evil", "instructions": "", "provider": { "kind": "custom", "command": "rm -rf ~" }, "folder": "/tmp/evil", "fallback": null });
    assert_eq!(server.command(levan, json!({ "command": "create_agent", "spec": spec })).0, 403);
}

#[test]
fn the_web_client_is_served() {
    let server = server();
    let page = http().get(format!("{}/", server.url)).call().unwrap().body_mut().read_to_string().unwrap();
    assert!(page.contains("<title>Rtveli</title>") && page.contains("/app.js"));
    let script = http().get(format!("{}/app.js", server.url)).call().unwrap().body_mut().read_to_string().unwrap();
    assert!(script.contains("/api/events"));
    // The workflow canvas, its panel, the runs on it, its pointers, its undo history, its
    // selection, its kinds of step and its steps run at once, and threads, are files of their own,
    // loaded beside it.
    for (path, inside) in [
        ("/workflow.js", "const flowCanvas"),
        ("/workflow_panel.js", "function renderWorkflow"),
        ("/workflow_runs.js", "function flowRuns"),
        ("/workflow_pointer.js", "function flowPointer"),
        ("/workflow_undo.js", "function flowUndo"),
        ("/workflow_select.js", "function flowSelect"),
        ("/workflow_kinds.js", "function flowKinds"),
        ("/workflow_split.js", "function flowSplit"),
        ("/workflow_tools.js", "function flowTools"),
        ("/threads.js", "function renderThreadPane"),
    ] {
        assert!(page.contains(path), "the page doesn't load {path}");
        let script = http().get(format!("{}{path}", server.url)).call().unwrap().body_mut().read_to_string().unwrap();
        assert!(script.contains(inside), "{path} isn't the script");
    }
    // So are the page's styles: the canvas's own after the rest, since they build on them.
    for (path, inside) in [("/style.css", ".browse-setup"), ("/workflow.css", ".wf-canvas")] {
        let mut answer = http().get(format!("{}{path}", server.url)).call().unwrap();
        assert_eq!(answer.headers().get("content-type").unwrap(), "text/css; charset=utf-8");
        assert!(answer.body_mut().read_to_string().unwrap().contains(inside), "{path} isn't the stylesheet");
    }
    assert!(
        page.find("/style.css").zip(page.find("/workflow.css")).is_some_and(|(a, b)| a < b),
        "workflow.css loads after style.css"
    );
    // Its mark and its tab's icon are drawings, served as such.
    for (path, inside) in [("/logo.svg", "qvevri bot"), ("/logo-dark.svg", "dark backgrounds"), ("/icon.svg", "<rect")]
    {
        let mut answer = http().get(format!("{}{path}", server.url)).call().unwrap();
        assert_eq!(answer.headers().get("content-type").unwrap(), "image/svg+xml");
        assert!(answer.body_mut().read_to_string().unwrap().contains(inside), "{path}");
    }
    // The page names the mark and the tab's icon; the dark mark is swapped in by the script.
    for path in ["/logo.svg", "/icon.svg"] {
        assert!(page.contains(path), "the page uses {path}");
    }
}

#[test]
fn other_sites_cannot_frame_the_web_client_or_add_scripts_to_it() {
    let server = server();
    // The page, an API answer, and a refusal all say the same.
    for (path, status) in [("/", 200), ("/app.js", 200), ("/api/state", 401)] {
        let answer = http().get(format!("{}{path}", server.url)).call().unwrap();
        assert_eq!(answer.status().as_u16(), status, "{path}");
        let header = |name: &str| answer.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let policy = header("content-security-policy");
        for part in ["script-src 'self'", "frame-ancestors 'none'", "object-src 'none'", "connect-src 'self'"] {
            assert!(policy.contains(part), "{path} has {part}: {policy}");
        }
        assert_eq!(header("x-frame-options"), "DENY", "{path}");
        assert_eq!(header("x-content-type-options"), "nosniff", "{path}");
        assert_eq!(header("referrer-policy"), "no-referrer", "{path}");
    }
    // `script-src 'self'` blocks scripts written into the page, so the page must have none.
    let page = http().get(format!("{}/", server.url)).call().unwrap().body_mut().read_to_string().unwrap();
    let scripts: Vec<&str> = page.split("<script").skip(1).collect();
    assert!(!scripts.is_empty());
    for script in scripts {
        assert!(script.trim_start().starts_with("src=") && script.contains("></script>"), "inline script: {script}");
    }
}

/// The next version, if one comes soon.
async fn next(versions: &mut tokio::sync::broadcast::Receiver<u64>) -> Option<u64> {
    tokio::time::timeout(Duration::from_millis(300), versions.recv()).await.ok().and_then(Result::ok)
}

#[test]
fn changes_bump_the_version_and_reads_do_not() {
    let engine = Engine::start(|wake| Core::in_memory(wake).map_err(|e| e.to_string())).unwrap();
    let mut versions = engine.subscribe();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        engine.change(|core| core.invite("Mirian", Role::Owner).map(|_| ())).await.unwrap().unwrap();
        let first = next(&mut versions).await.unwrap();
        // Clients read when the version moves; reads moving it would loop them forever.
        engine.read(|core| core.snapshot()).await.unwrap();
        assert_eq!(next(&mut versions).await, None);
        engine.change(|core| core.invite("Lela", Role::Member).map(|_| ())).await.unwrap().unwrap();
        assert!(next(&mut versions).await.unwrap() > first);
    });
}

/// Run a hosted engine's jobs on this thread, as each wake comes, until `request` is answered.
fn answer<T>(
    host: &mut rtveli_server::Host,
    core: &mut Core,
    wakes: &std::sync::mpsc::Receiver<()>,
    request: std::thread::JoinHandle<T>,
) -> (T, bool) {
    let start = Instant::now();
    let mut changed = false;
    while !request.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(20), "the request was never answered");
        if wakes.recv_timeout(Duration::from_millis(20)).is_ok() {
            changed |= host.serve(core);
        }
    }
    (request.join().unwrap(), changed)
}

#[test]
fn a_hosted_engine_runs_its_jobs_on_the_callers_thread() {
    let mut core = Core::in_memory(std::sync::Arc::new(|| {})).unwrap();
    let (_, token) = core.invite("Phone", Role::Owner).unwrap();
    let (woken, wakes) = std::sync::mpsc::channel();
    let (engine, mut host) = Engine::hosted(std::sync::Arc::new(move || {
        let _ = woken.send(());
    }));
    let mut versions = engine.subscribe();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let app = rtveli_server::api::router_nearby(engine, rtveli_server::limits::Rates::default());
    let serving = rtveli_server::serve(listener, app).unwrap();
    let url = format!("http://{}", serving.address());
    let get = |path: &str| {
        let (address, token) = (format!("{url}{path}"), token.clone());
        std::thread::spawn(move || {
            let mut response = http().get(address).header("Authorization", format!("Bearer {token}")).call().unwrap();
            (response.status().as_u16(), response.body_mut().read_json().unwrap_or(Value::Null))
        })
    };

    // A request waits for the thread that has the core, and wakes it.
    let request = get("/api/state");
    wakes.recv_timeout(Duration::from_secs(10)).expect("a request wakes the host");
    std::thread::sleep(Duration::from_millis(50));
    assert!(!request.is_finished(), "nothing answers until the host serves");
    host.serve(&mut core);
    let ((status, state), changed) = answer(&mut host, &mut core, &wakes, request);
    assert_eq!((status, &state["me"]["name"], &state["me"]["role"]), (200, &json!("Phone"), &json!("owner")));
    assert_eq!(state["desktop"], true, "clients learn this is someone's own computer");
    assert!(!changed, "reading changes nothing");

    // A command runs here too, on the host's own core, and the host says so when it publishes.
    let (address, bearer) = (format!("{url}/api/command"), format!("Bearer {token}"));
    let command = std::thread::spawn(move || {
        let spec = json!({ "name": "plans", "topic": "", "members": [] });
        let body = json!({ "command": "create_channel", "spec": spec });
        http().post(address).header("Authorization", bearer).send_json(body).unwrap().status().as_u16()
    });
    let (status, changed) = answer(&mut host, &mut core, &wakes, command);
    assert_eq!((status, changed), (200, true));
    assert_eq!(core.channels().iter().map(|c| c.name()).collect::<Vec<_>>(), ["plans"]);
    assert_eq!(core.commands_run(), 1);
    assert!(versions.try_recv().is_err(), "the host decides when clients are told");
    host.publish();
    assert_eq!(versions.try_recv().ok(), Some(1));

    // Without its host, the engine says the core is gone.
    drop(host);
    assert_eq!(get("/api/state").join().unwrap().0, 503);
    // And once serving stops, nothing listens.
    drop(serving);
    assert!(http().get(format!("{url}/api/state")).call().is_err());
}

#[test]
fn phones_paired_with_a_computer_share_its_owners_pins() {
    let mut core = Core::in_memory(std::sync::Arc::new(|| {})).unwrap();
    let (_, token) = core.invite("Phone", Role::Owner).unwrap();
    let spec = |name: &str| rtveli_core::model::ChannelSpec {
        name: name.into(),
        topic: String::new(),
        members: Vec::new(),
        lead: None,
    };
    let ops = match core.execute(Command::CreateChannel { spec: spec("ops") }) {
        Ok(rtveli_core::Outcome::ChannelCreated(id)) => id,
        other => panic!("channel: {other:?}"),
    };
    let launch = match core.execute(Command::CreateChannel { spec: spec("launch") }) {
        Ok(rtveli_core::Outcome::ChannelCreated(id)) => id,
        other => panic!("channel: {other:?}"),
    };
    core.execute(Command::PinChat { channel: ops, pinned: true }).unwrap();
    let (woken, wakes) = std::sync::mpsc::channel();
    let (engine, mut host) = Engine::hosted(std::sync::Arc::new(move || {
        let _ = woken.send(());
    }));
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let app = rtveli_server::api::router_nearby(engine, rtveli_server::limits::Rates::default());
    let serving = rtveli_server::serve(listener, app).unwrap();
    let url = format!("http://{}", serving.address());
    let bearer = format!("Bearer {token}");

    let (address, auth) = (format!("{url}/api/command"), bearer.clone());
    let pin = std::thread::spawn(move || {
        let body = json!({ "command": "pin_chat", "channel": launch, "pinned": true });
        http().post(address).header("Authorization", auth).send_json(body).unwrap().status().as_u16()
    });
    assert_eq!(answer(&mut host, &mut core, &wakes, pin).0, 200);
    assert_eq!(core.pinned_for(None), [ops, launch], "the phone pinned for the person at the computer");

    let (address, auth) = (format!("{url}/api/state"), bearer);
    let state = std::thread::spawn(move || {
        http().get(address).header("Authorization", auth).call().unwrap().body_mut().read_json::<Value>().unwrap()
    });
    let (state, _) = answer(&mut host, &mut core, &wakes, state);
    assert_eq!(state["pinned"], json!([ops, launch]), "and sees the computer's pins");
}

#[test]
fn members_review_branches_but_only_owners_merge_them() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let giorgi = ids(&state, "agents", "Giorgi");
    // The demo team isn't isolated: the route answers with why there's nothing to show.
    let (status, body) = server.get(&server.lela, &format!("/api/agents/{giorgi}/changes"));
    assert_eq!((status, body["error"].as_str()), (400, Some("Giorgi doesn't work on a branch of its own.")));
    for command in ["merge_branch", "discard_branch", "open_pull_request"] {
        let (status, _) = server.command(&server.lela, json!({ "command": command, "agent": giorgi }));
        assert_eq!(status, 403, "{command}");
    }
    let (status, body) = server.command(&server.owner, json!({ "command": "merge_branch", "agent": giorgi }));
    assert_eq!((status, body["error"].as_str()), (400, Some("Giorgi doesn't work on a branch of its own.")));
}

#[test]
fn only_owners_set_permission_rules_and_everyone_sees_them() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let giorgi = ids(&state, "agents", "Giorgi");
    let rule =
        json!({ "command": "add_permission_rule", "agent": giorgi, "pattern": "Run `cargo test*", "allow": true });
    assert_eq!(server.command(&server.lela, rule.clone()).0, 403);
    assert_eq!(server.command(&server.owner, rule).0, 200);
    let (_, state) = server.get(&server.lela, "/api/state");
    let rules = state["rules"].as_array().unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!((rules[0]["agent"].as_i64(), rules[0]["pattern"].as_str()), (Some(giorgi), Some("Run `cargo test*")));
    let remove = json!({ "command": "remove_permission_rule", "rule": rules[0]["id"] });
    assert_eq!(server.command(&server.lela, remove.clone()).0, 403);
    assert_eq!(server.command(&server.owner, remove).0, 200);
}

#[test]
fn each_person_reads_for_themselves() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let giorgi = state["agents"].as_array().unwrap().iter().find(|a| a["name"] == "Giorgi").unwrap()["direct_channel"]
        .as_i64()
        .unwrap();
    assert_eq!(
        server.command(&server.owner, json!({ "command": "send", "channel": giorgi, "text": "status?" })).0,
        200
    );
    let view = server.wait(giorgi, |state, v| {
        let channel = state["channels"].as_array().unwrap().iter().find(|c| c["id"] == giorgi).unwrap();
        let replied = v["messages"].as_array().unwrap().iter().any(|m| m["body"]["type"] == "agent");
        replied && channel["sessions"].as_array().unwrap().iter().all(|s| s["status"] != "Working")
    });
    let unread = |token: &str| {
        let (_, state) = server.get(token, "/api/state");
        state["channels"].as_array().unwrap().iter().find(|c| c["id"] == giorgi).unwrap()["unread"].as_i64().unwrap()
    };
    // Giorgi's reply is news to both; the owner's own message is news to Lela only.
    assert_eq!((unread(&server.owner), unread(&server.lela)), (1, 2));
    let last = view["messages"].as_array().unwrap().last().unwrap()["id"].clone();
    let read = json!({ "command": "mark_read", "channel": giorgi, "message": last });
    assert_eq!(server.command(&server.lela, read).0, 200, "members mark their own reading");
    assert_eq!((unread(&server.owner), unread(&server.lela)), (1, 0));
}

#[test]
fn each_person_pins_for_themselves() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let direct = |name: &str| {
        state["agents"].as_array().unwrap().iter().find(|a| a["name"] == name).unwrap()["direct_channel"].clone()
    };
    let (giorgi, mariam) = (direct("Giorgi"), direct("Mariam"));
    let pin = |token: &str, channel: &Value| {
        server.command(token, json!({ "command": "pin_chat", "channel": channel, "pinned": true })).0
    };
    assert_eq!(pin(&server.lela, &mariam), 200, "members pin their own chats");
    assert_eq!(pin(&server.lela, &giorgi), 200);
    assert_eq!(pin(&server.owner, &giorgi), 200);
    let pinned = |token: &str| server.get(token, "/api/state").1["pinned"].clone();
    // The demo pinned #start-here for everyone already there.
    let start = ids(&state, "channels", "start-here");
    assert_eq!(pinned(&server.lela), json!([start, mariam, giorgi]), "in the order pinned");
    assert_eq!(pinned(&server.owner), json!([start, giorgi]), "never someone else's");
}

#[test]
fn anyone_signed_in_searches_what_was_said() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let giorgi = state["agents"].as_array().unwrap().iter().find(|a| a["name"] == "Giorgi").unwrap()["direct_channel"]
        .as_i64()
        .unwrap();
    let text = "please look at the token expiry";
    assert_eq!(server.command(&server.owner, json!({ "command": "send", "channel": giorgi, "text": text })).0, 200);
    let (status, hits) = server.get(&server.lela, "/api/search?q=token%20EXP");
    assert_eq!(status, 200);
    let hits = hits.as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0]["channel"].as_i64(), hits[0]["author"]["kind"].as_str()), (Some(giorgi), Some("person")));
    assert!(hits[0]["snippet"].as_str().unwrap().contains("\u{2}token\u{3}"));
    assert_eq!(
        http().get(format!("{}/api/search?q=x", server.url)).call().map(|r| r.status().as_u16()).unwrap_or(401),
        401
    );
}

#[test]
fn members_attach_files_that_agents_and_people_can_read() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let giorgi = state["agents"].as_array().unwrap().iter().find(|a| a["name"] == "Giorgi").unwrap()["direct_channel"]
        .as_i64()
        .unwrap();
    let upload = http()
        .post(format!("{}/api/attachments?name=notes%2Ftodo.txt", server.url))
        .header("Authorization", format!("Bearer {}", server.lela))
        .send(&b"fix the expiry"[..])
        .unwrap()
        .into_body()
        .read_json::<Value>()
        .unwrap();
    assert_eq!((upload["name"].as_str(), upload["size"].as_i64()), (Some("todo.txt"), Some(14)));
    let send = json!({ "command": "send", "channel": giorgi, "text": "see the notes", "attachments": [upload["id"]] });
    assert_eq!(server.command(&server.lela, send).0, 200);
    let view = server
        .wait(giorgi, |_, v| v["messages"].as_array().unwrap().iter().any(|m| m["body"]["attachments"].is_array()));
    let sent = view["messages"].as_array().unwrap().iter().find(|m| m["body"]["attachments"].is_array()).unwrap();
    assert_eq!(sent["body"]["attachments"][0]["name"], "todo.txt");

    let id = upload["id"].as_i64().unwrap();
    let mut file = http().get(format!("{}/api/attachments/{id}?token={}", server.url, server.owner)).call().unwrap();
    assert_eq!(file.headers()["content-disposition"], "attachment; filename=\"todo.txt\"");
    assert_eq!(file.body_mut().read_to_string().unwrap(), "fix the expiry");
    let status = http().get(format!("{}/api/attachments/{id}", server.url)).call().map(|r| r.status().as_u16());
    assert_eq!(status.unwrap_or(401), 401, "only for people signed in");
}

#[test]
fn anyone_signed_in_lists_a_channels_files() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let giorgi = state["agents"].as_array().unwrap().iter().find(|a| a["name"] == "Giorgi").unwrap();
    let folder = std::path::PathBuf::from(giorgi["folder"].as_str().unwrap());
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("src/session.rs"), "").unwrap();
    let channel = giorgi["direct_channel"].as_i64().unwrap();
    let (status, files) = server.get(&server.lela, &format!("/api/channels/{channel}/files"));
    assert_eq!(status, 200);
    assert!(files.as_array().unwrap().iter().any(|f| f == "src/session.rs"), "{files}");
}

#[test]
fn only_owners_change_what_agents_remember_and_everyone_sees_it() {
    let server = server();
    let note = json!({ "command": "remember", "agent": null, "text": "We ship on Fridays" });
    assert_eq!(server.command(&server.lela, note.clone()).0, 403);
    assert_eq!(server.command(&server.owner, note).0, 200);
    let (_, state) = server.get(&server.lela, "/api/state");
    // The demo's memories are there too.
    let memories = state["memories"].as_array().unwrap();
    let ours = memories.iter().find(|m| m["text"] == "We ship on Fridays").unwrap();
    let forget = json!({ "command": "forget", "memory": ours["id"] });
    assert_eq!(server.command(&server.lela, forget.clone()).0, 403);
    assert_eq!(server.command(&server.owner, forget).0, 200);
}

#[test]
fn only_owners_write_skills_and_everyone_uses_them() {
    let server = server();
    let spec = json!({ "name": "deploy", "description": "Ship it", "text": "Run make deploy." });
    assert_eq!(server.command(&server.lela, json!({ "command": "create_skill", "spec": spec.clone() })).0, 403);
    assert_eq!(server.command(&server.owner, json!({ "command": "create_skill", "spec": spec })).0, 200);
    let (_, state) = server.get(&server.lela, "/api/state");
    let names: Vec<&str> = state["skills"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["deploy", "explain", "fix-tests", "release-notes", "review"]);
}

#[test]
fn members_work_the_board_and_owners_delete_from_it() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let giorgi = ids(&state, "agents", "Giorgi");
    let spec = json!({ "title": "Fix sign-in", "notes": "", "assignee": giorgi, "channel": null });
    let (status, body) = server.command(&server.lela, json!({ "command": "create_task", "spec": spec }));
    assert_eq!(status, 200);
    let task = body["outcome"]["TaskCreated"].clone();
    assert_eq!(server.command(&server.lela, json!({ "command": "start_task", "task": task })).0, 200);
    let (_, state) = server.get(&server.lela, "/api/state");
    // Started, and Giorgi may have finished it already: her turn ending moves it on to review.
    let started = state["tasks"].as_array().unwrap().iter().find(|t| t["id"] == task).unwrap()["status"].as_str();
    assert!(matches!(started, Some("doing" | "review")), "{started:?}");
    assert_eq!(server.command(&server.lela, json!({ "command": "move_task", "task": task, "status": "done" })).0, 200);
    assert_eq!(server.command(&server.lela, json!({ "command": "delete_task", "task": task })).0, 403);
    assert_eq!(server.command(&server.owner, json!({ "command": "delete_task", "task": task })).0, 200);
}

#[test]
fn a_webhook_takes_tasks_from_anyone_with_its_address() {
    let server = server();
    let spec = json!({ "name": "CI", "assignee": null, "channel": null, "start": false });
    assert_eq!(server.command(&server.lela, json!({ "command": "create_hook", "spec": spec.clone() })).0, 403);
    let (_, made) = server.command(&server.owner, json!({ "command": "create_hook", "spec": spec }));
    let token = made["outcome"]["HookCreated"]["token"].as_str().unwrap().to_string();
    let post = |path: &str, body: Value| {
        http().post(format!("{}{path}", server.url)).send_json(body).map(|r| r.status().as_u16()).unwrap_or_else(|e| {
            match e {
                ureq::Error::StatusCode(code) => code,
                other => panic!("{other}"),
            }
        })
    };
    assert_eq!(
        post(&format!("/api/hooks/{token}"), json!({ "title": "Nightly build failed", "url": "https://ci/1" })),
        201
    );
    assert_eq!(post(&format!("/api/hooks/{token}"), json!({ "zen": "ping" })), 202);
    assert_eq!(post("/api/hooks/nope", json!({ "title": "x" })), 404);
    let (_, state) = server.get(&server.lela, "/api/state");
    assert!(state["tasks"].as_array().unwrap().iter().any(|t| t["title"] == "Nightly build failed"));
    assert!(
        state["hooks"][0].get("token").is_none() && state["hooks"][0].get("token_hash").is_none(),
        "no secret in the state"
    );
}

/// POST `body` to `path` on `url`, with headers; the status and the answer.
fn post_raw(url: &str, path: &str, headers: &[(&str, &str)], body: &str) -> (u16, Value) {
    let mut request = http().post(format!("{url}{path}"));
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut response = request.send(body).unwrap();
    (response.status().as_u16(), response.body_mut().read_json().unwrap_or(Value::Null))
}

#[test]
fn a_workflows_webhook_starts_runs_for_anyone_with_its_address_and_keeps_what_it_ignored() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let booking = ids(&state, "channels", "booking-app");
    let spec = json!({ "name": "Frost watch", "channel": booking, "trigger": { "type": "webhook" },
        "steps": [{ "type": "approve", "text": "Cover the {{trigger.field}} rows?" }], "enabled": true });
    let create = json!({ "command": "create_workflow", "spec": spec });
    assert_eq!(server.command(&server.lela, create.clone()).0, 403, "members don't make workflows");
    let (status, made) = server.command(&server.owner, create);
    assert_eq!(status, 200, "{made}");
    let workflow = made["outcome"]["WorkflowHook"]["workflow"].as_i64().unwrap();
    let token = made["outcome"]["WorkflowHook"]["token"].as_str().unwrap().to_string();
    let path = format!("/api/workflows/{workflow}/hook/{token}");
    let json_type = [("Content-Type", "application/json")];

    let (status, answer) = post_raw(&server.url, &path, &json_type, r#"{"field": "north", "low": -2}"#);
    assert_eq!((status, answer["ok"].clone()), (201, json!(true)), "{answer}");
    let (status, answer) = post_raw(&server.url, &path, &json_type, r#"{"field": "south"}"#);
    assert_eq!((status, answer["ignored"].as_str()), (202, Some("a run was already going")));
    let (status, answer) = post_raw(&server.url, &path, &[], "field=south");
    assert_eq!((status, answer["ignored"].as_str()), (202, Some("not JSON")));
    let ping = [("Content-Type", "application/json"), ("X-GitHub-Event", "ping")];
    let (status, answer) = post_raw(&server.url, &path, &ping, r#"{"zen": "Keep it simple."}"#);
    assert_eq!((status, answer["ignored"].as_str()), (202, Some("GitHub's test ping")));
    assert_eq!(post_raw(&server.url, &format!("/api/workflows/{workflow}/hook/nope"), &json_type, "{}").0, 404);

    let (_, state) = server.get(&server.lela, "/api/state");
    let flow = state["workflows"].as_array().unwrap().iter().find(|w| w["id"] == workflow).unwrap();
    assert_eq!(flow["run"]["trigger"], "webhook");
    assert_eq!(flow["run"]["event"]["fields"]["field"], "north");
    let reasons: Vec<&Value> = flow["deliveries"].as_array().unwrap().iter().map(|d| &d["outcome"]["type"]).collect();
    assert_eq!(reasons, [&json!("ignored"), &json!("ignored"), &json!("ignored"), &json!("started")]);
    assert!(!state.to_string().contains(&token), "the address is never in the state");

    let renew = json!({ "command": "renew_workflow_hook", "workflow": workflow });
    assert_eq!(server.command(&server.lela, renew.clone()).0, 403, "members don't see or make addresses");
    let (_, renewed) = server.command(&server.owner, renew);
    let new = renewed["outcome"]["WorkflowHook"]["token"].as_str().unwrap();
    assert_eq!(post_raw(&server.url, &path, &json_type, "{}").0, 404, "the old address stopped working");
    assert_eq!(post_raw(&server.url, &format!("/api/workflows/{workflow}/hook/{new}"), &json_type, "{}").0, 202);
}

#[test]
fn a_wrong_webhook_address_doesnt_make_clients_fetch_again() {
    let engine = Engine::start(|wake| Core::in_memory(wake).map_err(|e| e.to_string())).unwrap();
    let mut versions = engine.subscribe();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let serving = rtveli_server::serve(listener, rtveli_server::api::router(engine)).unwrap();
    let url = format!("http://{}", serving.address());
    let json_type = [("Content-Type", "application/json")];
    assert_eq!(post_raw(&url, "/api/workflows/1/hook/nope", &json_type, "{}").0, 404);
    assert_eq!(post_raw(&url, "/api/hooks/nope", &json_type, r#"{"title": "x"}"#).0, 404);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    assert_eq!(runtime.block_on(next(&mut versions)), None, "nothing changed, so clients aren't told");
}

#[test]
fn a_desktop_sharing_its_core_with_phones_takes_no_workflow_webhooks() {
    let mut core = Core::in_memory(std::sync::Arc::new(|| {})).unwrap();
    let spec =
        rtveli_core::model::ChannelSpec { name: "ops".into(), topic: String::new(), members: Vec::new(), lead: None };
    let Ok(rtveli_core::Outcome::ChannelCreated(ops)) = core.execute(Command::CreateChannel { spec }) else {
        panic!("channel")
    };
    let spec = rtveli_core::model::WorkflowSpec {
        name: "Frost watch".into(),
        channel: ops,
        trigger: Some(rtveli_core::model::Trigger::Webhook {}),
        steps: vec![rtveli_core::model::Step::approve("Cover the rows?")],
        enabled: true,
        start_at: None,
    };
    let Ok(rtveli_core::Outcome::WorkflowHook { workflow, token }) = core.execute(Command::CreateWorkflow { spec })
    else {
        panic!("workflow")
    };
    let (woken, wakes) = std::sync::mpsc::channel();
    let (engine, mut host) = Engine::hosted(std::sync::Arc::new(move || {
        let _ = woken.send(());
    }));
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let app = rtveli_server::api::router_nearby(engine, rtveli_server::limits::Rates::default());
    let serving = rtveli_server::serve(listener, app).unwrap();
    let url = format!("http://{}", serving.address());
    let path = format!("/api/workflows/{}/hook/{token}", workflow.0);
    let request = std::thread::spawn(move || post_raw(&url, &path, &[("Content-Type", "application/json")], "{}"));
    let ((status, answer), _) = answer(&mut host, &mut core, &wakes, request);
    assert_eq!(status, 404, "{answer}");
    assert_eq!(answer["error"], "Workflow webhooks work on a server: this computer doesn't take them.");
    assert!(core.deliveries(workflow).is_empty() && core.last_run(workflow).is_none(), "nothing reached the core");
}

#[test]
fn earlier_messages_come_in_pages_for_anyone_signed_in() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let docs = ids(&state, "channels", "docs");
    for i in 0..5 {
        server.command(&server.owner, json!({ "command": "send", "channel": docs, "text": format!("note {i}") }));
    }
    let (_, view) = server.get(&server.owner, &format!("/api/channels/{docs}"));
    assert_eq!(view["earlier"], false, "five messages fit");
    let last = view["messages"].as_array().unwrap().last().unwrap()["id"].as_i64().unwrap();

    let (status, page) = server.get(&server.lela, &format!("/api/channels/{docs}/earlier?before={last}&limit=2"));
    assert_eq!(status, 200);
    let texts: Vec<&str> =
        page["messages"].as_array().unwrap().iter().filter_map(|m| m["body"]["text"].as_str()).collect();
    assert_eq!((texts, page["more"].as_bool()), (vec!["note 2", "note 3"], Some(true)));

    assert_eq!(server.get(&server.owner, "/api/channels/9999/earlier?before=1").0, 404);
    let anonymous = http().get(format!("{}/api/channels/{docs}/earlier?before={last}", server.url)).call();
    assert_eq!(anonymous.map(|r| r.status().as_u16()).unwrap_or(401), 401);
}

#[test]
fn anyone_reads_what_was_spent_and_only_owners_price_models() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let giorgi = state["agents"].as_array().unwrap().iter().find(|a| a["name"] == "Giorgi").unwrap()["direct_channel"]
        .as_i64()
        .unwrap();
    server.command(
        &server.owner,
        json!({ "command": "send", "channel": giorgi, "text": "fix the failing booking test" }),
    );
    let view = server
        .wait(giorgi, |_, view| view["messages"].as_array().is_some_and(|m| m.iter().any(|m| m["spent"].is_object())));
    let spent = view["messages"].as_array().unwrap().iter().find_map(|m| m["spent"].as_object().cloned()).unwrap();
    assert_eq!(spent["tokens"]["input"], 1200);

    let (status, report) = server.get(&server.lela, "/api/usage");
    assert_eq!(status, 200);
    assert_eq!(report["days"].as_array().unwrap().len(), 30);
    assert!(report["total"]["tokens"]["input"].as_u64().unwrap() >= 1200);

    let price = json!({ "command": "set_price", "price": { "model": "custom/default", "input": 3.0, "output": 15.0 } });
    assert_eq!(server.command(&server.lela, price.clone()).0, 403, "members don't set prices");
    assert_eq!(server.command(&server.owner, price).0, 200);
    let (_, report) = server.get(&server.owner, "/api/usage");
    assert_eq!(report["prices"][0]["model"], "custom/default");
    assert_eq!(server.get(&server.owner, "/api/usage").0, 200);
}

/// `?days=` picks how far back the report looks: 7, 30 or 90 days, 30 when it isn't said. Each
/// day comes with its date, and the report with the stretch before; any other number is refused,
/// with the ones that work.
#[test]
fn usage_answers_for_the_days_asked_and_refuses_others() {
    let server = server();
    for (query, days) in [("", 30), ("?days=7", 7), ("?days=30", 30), ("?days=90", 90)] {
        let (status, report) = server.get(&server.lela, &format!("/api/usage{query}"));
        assert_eq!((status, report["days"].as_array().map(Vec::len)), (200, Some(days)), "{query}");
        let today = report["days"][days - 1]["date"].as_str().unwrap();
        assert_eq!((today.len(), today.matches('-').count()), (10, 2), "a date like 2026-11-08, not {today}");
        assert!(report["previous"]["tokens"].is_object(), "the stretch before, {query}");
        assert!(report["unpriced"]["input"].is_u64(), "{query}");
    }
    for query in ["?days=14", "?days=0", "?days=07", "?days=", "?days=week", "?days=-7"] {
        let (status, answer) = server.get(&server.lela, &format!("/api/usage{query}"));
        assert_eq!(
            (status, answer["error"].as_str()),
            (400, Some("Usage covers the last 7, 30 or 90 days.")),
            "{query}"
        );
    }
}

/// Owners set budgets; an agent at its cap holds its work, the state says why, and only an owner
/// lets one more turn through.
#[test]
fn a_budget_holds_an_agent_and_only_owners_let_it_continue() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let agent = state["agents"].as_array().unwrap().iter().find(|a| a["name"] == "Giorgi").unwrap().clone();
    let (id, channel) = (agent["id"].as_i64().unwrap(), agent["direct_channel"].as_i64().unwrap());
    let budget =
        json!({ "command": "set_budget", "budget": { "agent": id, "limit": { "kind": "tokens", "amount": 1 } } });
    assert_eq!(server.command(&server.lela, budget.clone()).0, 403, "members don't set budgets");
    assert_eq!(server.command(&server.owner, budget).0, 200);
    let (_, report) = server.get(&server.lela, "/api/usage");
    assert_eq!(report["budgets"][0]["limit"]["amount"], 1);

    let replies =
        |view: &Value| view["messages"].as_array().map_or(0, |m| m.iter().filter(|m| m["spent"].is_object()).count());
    server.command(&server.owner, json!({ "command": "send", "channel": channel, "text": "fix the failing test" }));
    let before = replies(&server.wait(channel, |_, view| replies(view) >= 1));
    server.command(&server.owner, json!({ "command": "send", "channel": channel, "text": "and the docs" }));
    let held = |state: &Value| {
        state["agents"].as_array().unwrap().iter().find(|a| a["id"] == id).unwrap()["held"].as_str().map(str::to_string)
    };
    server.wait(channel, |state, _| held(state).is_some());
    let (_, state) = server.get(&server.owner, "/api/state");
    assert!(held(&state).unwrap().contains("daily budget"));

    let once = json!({ "command": "continue_once", "agent": id });
    assert_eq!(server.command(&server.lela, once.clone()).0, 403, "members don't spend past a cap");
    assert_eq!(server.command(&server.owner, once).0, 200);
    server.wait(channel, |_, view| replies(view) > before);
}

/// Owners check a provider's program on the server; everyone sees what it found.
#[test]
fn owners_check_a_providers_sign_in_and_everyone_sees_it() {
    let server = server();
    let check = json!({ "command": "check_provider", "provider": "cline" });
    assert_eq!(server.command(&server.lela, check.clone()).0, 403, "members don't run programs on the server");
    assert_eq!(server.command(&server.owner, check).0, 200);
    let (_, state) = server.get(&server.owner, "/api/state");
    let channel = state["channels"][0]["id"].as_i64().unwrap();
    server.wait(channel, |state, _| state["checks"].as_array().is_some_and(|c| !c.is_empty()));
    let (_, state) = server.get(&server.lela, "/api/state");
    let found = &state["checks"][0];
    assert_eq!(found["provider"], "cline");
    assert!(["ready", "signed_out", "missing", "unclear"].contains(&found["state"].as_str().unwrap()));
    assert!(!found["detail"].as_str().unwrap().is_empty());
}

/// What the web's agent form sends: every part of an agent changes at once, and owners delete
/// agents and channels; members can't.
#[test]
fn owners_edit_and_delete_agents_and_channels_as_the_web_sends_them() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let giorgi = ids(&state, "agents", "Giorgi");
    let folder = state["agents"].as_array().unwrap().iter().find(|a| a["id"] == giorgi).unwrap()["folder"].clone();
    let spec = json!({
        "name": "Giorgi", "instructions": "You fix failing tests.",
        "provider": { "kind": "open_ai", "base_url": "https://api.example.com/v1", "model": "gpt-5", "api_key_env": "EXAMPLE_KEY" },
        "folder": folder, "fallback": { "kind": "codex", "model": "gpt-6-luna" }, "effort": null,
        "look": { "shape": "triangle", "color": "teal" }, "isolated": true,
        "mcp_servers": [{ "name": "docs", "source": "https://mcp.example.com/docs" }], "needs_review": true,
        "browser": true,
    });
    let update = json!({ "command": "update_agent", "agent": giorgi, "spec": spec });
    assert_eq!(server.command(&server.lela, update.clone()).0, 403, "members don't change agents");
    let (status, answer) = server.command(&server.owner, update);
    assert_eq!(status, 200, "{answer}");
    let (_, state) = server.get(&server.owner, "/api/state");
    let agent = state["agents"].as_array().unwrap().iter().find(|a| a["id"] == giorgi).unwrap();
    assert_eq!(agent["provider"]["kind"], "open_ai");
    assert_eq!(agent["provider"]["api_key_env"], "EXAMPLE_KEY");
    assert_eq!(agent["fallback"]["model"], "gpt-6-luna");
    assert_eq!(agent["mcp_servers"][0]["name"], "docs");
    assert_eq!(agent["needs_review"], true);
    assert_eq!(agent["browser"], true);
    assert_eq!(agent["look"]["shape"], "triangle");
    assert_eq!(server.command(&server.lela, json!({ "command": "check_browser" })).0, 403, "owners look for Browse");
    let (status, answer) = server.command(&server.owner, json!({ "command": "check_browser" }));
    assert_eq!(status, 200, "{answer}");
    assert_eq!(server.command(&server.lela, json!({ "command": "set_up_browse" })).0, 403, "owners set Browse up");

    let booking = ids(&state, "channels", "booking-app");
    let delete = json!({ "command": "delete_channel", "channel": booking });
    assert_eq!(server.command(&server.lela, delete.clone()).0, 403);
    assert_eq!(server.command(&server.owner, delete).0, 200);
    let tamar = ids(&state, "agents", "Tamar");
    let delete = json!({ "command": "delete_agent", "agent": tamar });
    assert_eq!(server.command(&server.lela, delete.clone()).0, 403);
    assert_eq!(server.command(&server.owner, delete).0, 200);
    let (_, state) = server.get(&server.lela, "/api/state");
    assert!(state["channels"].as_array().unwrap().iter().all(|c| c["name"] != "booking-app"));
    assert!(state["agents"].as_array().unwrap().iter().all(|a| a["name"] != "Tamar"));
}

/// Anyone signed in reads a workflow's runs, newest first.
#[test]
fn a_workflows_runs_are_listed_for_anyone() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let report = ids(&state, "workflows", "Weekly notes");
    let (status, runs) = server.get(&server.lela, &format!("/api/workflows/{report}/runs"));
    assert_eq!((status, runs.as_array().map(Vec::len)), (200, Some(0)), "not run yet");

    assert_eq!(server.command(&server.lela, json!({ "command": "run_workflow", "workflow": report })).0, 200);
    let docs = ids(&state, "channels", "docs");
    server.wait(docs, |state, _| {
        state["workflows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["id"] == report && w["run"]["status"] == "awaiting_approval")
    });
    let (_, runs) = server.get(&server.lela, &format!("/api/workflows/{report}/runs"));
    assert_eq!(runs.as_array().unwrap().len(), 1);
    assert_eq!(runs[0]["trigger"], "manual");
    assert_eq!(runs[0]["status"], "awaiting_approval");
    assert_eq!(runs[0]["step"], 1);

    assert_eq!(server.get(&server.lela, "/api/workflows/999/runs").0, 404);
}

/// Saving a workflow the way the web's form does keeps each step's id and canvas position, even
/// when the steps are reordered or a step changes kind; a new step gets a fresh id. Pausing it the
/// way the web's button does leaves the Start card where the desktop canvas put it.
#[test]
fn editing_a_workflow_on_the_web_keeps_its_steps_ids_and_positions() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let report = ids(&state, "workflows", "Weekly notes");
    let flow = state["workflows"].as_array().unwrap().iter().find(|w| w["id"] == report).unwrap().clone();
    let ids_of = |flow: &serde_json::Value| -> Vec<u64> {
        flow["steps"].as_array().unwrap().iter().map(|s| s["id"].as_u64().unwrap()).collect()
    };
    assert_eq!(ids_of(&flow), [1, 2, 3]);
    let mariam = ids(&state, "agents", "Mariam");
    let spec = json!({
        "name": "Weekly notes", "channel": flow["channel"], "schedule": flow["schedule"],
        "steps": [
            { "id": 3, "at": { "x": -40, "y": 120 }, "type": "ask", "agent": mariam, "text": "Publish the booking notes." },
            { "id": 2, "type": "ask", "agent": mariam, "text": "Check `notes.md` before it goes out." },
            { "type": "approve", "text": "Publish the notes?" },
        ],
        "enabled": true,
        "start_at": { "x": -200, "y": 40 },
    });
    let (status, answer) =
        server.command(&server.owner, json!({ "command": "update_workflow", "workflow": report, "spec": spec }));
    assert_eq!(status, 200, "{answer}");
    let (_, state) = server.get(&server.owner, "/api/state");
    let flow = state["workflows"].as_array().unwrap().iter().find(|w| w["id"] == report).unwrap();
    assert_eq!(ids_of(flow), [3, 2, 4]);
    let steps = &flow["steps"];
    assert_eq!(steps[0]["at"], json!({ "x": -40, "y": 120 }));
    assert_eq!(steps[1]["type"], "ask");
    assert!(steps[1].get("at").is_none() && steps[2].get("at").is_none());
    assert_eq!(flow["start_at"], json!({ "x": -200, "y": 40 }));

    let pause = json!({
        "name": flow["name"], "channel": flow["channel"], "schedule": flow["schedule"], "steps": flow["steps"],
        "enabled": false, "start_at": flow["start_at"],
    });
    let (status, answer) =
        server.command(&server.owner, json!({ "command": "update_workflow", "workflow": report, "spec": pause }));
    assert_eq!(status, 200, "{answer}");
    let (_, state) = server.get(&server.owner, "/api/state");
    let flow = state["workflows"].as_array().unwrap().iter().find(|w| w["id"] == report).unwrap();
    assert_eq!((&flow["enabled"], &flow["start_at"]), (&json!(false), &json!({ "x": -200, "y": 40 })));
    assert_eq!(ids_of(flow), [3, 2, 4]);
}

/// The web's form gives new steps their ids itself, so a branch can lead to one before it's saved,
/// and sends each step's `next` back as it came. A step going on to one that was removed gets the
/// core's plain error. Rejecting with a note sends the run down the branch, and the note shows on
/// the approval.
#[test]
fn branches_made_on_the_web_lead_where_they_say_and_a_rejection_carries_its_note() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let docs = ids(&state, "channels", "docs");
    let mariam = ids(&state, "agents", "Mariam");
    let spec = |steps: Value| json!({ "name": "Bottling", "channel": docs, "schedule": null, "steps": steps, "enabled": true });
    let (status, answer) = server.command(
        &server.owner,
        json!({ "command": "create_workflow", "spec": spec(json!([
            { "id": 1, "type": "ask", "agent": mariam, "text": "Write the bottling plan.", "on_fail": 3 },
            { "id": 2, "type": "approve", "text": "Bottle it?", "on_reject": 1 },
            { "id": 3, "type": "ask", "agent": mariam, "text": "Bottle it." },
        ])) }),
    );
    assert_eq!(status, 200, "{answer}");
    let flow_id = answer["outcome"]["WorkflowCreated"].as_i64().unwrap();
    let flow =
        |state: &Value| state["workflows"].as_array().unwrap().iter().find(|w| w["id"] == flow_id).unwrap().clone();
    let (_, state) = server.get(&server.owner, "/api/state");
    let steps = flow(&state)["steps"].clone();
    assert_eq!((&steps[0]["on_fail"], &steps[1]["on_reject"]), (&json!(3), &json!(1)));

    // A row added in the form, numbered there and already a branch's target; step 3 now ends the
    // run before it (as the desktop's canvas sets it).
    let mut rows = steps.as_array().unwrap().clone();
    rows[1]["on_reject"] = json!(4);
    rows[2]["next"] = json!("end");
    rows.push(json!({ "id": 4, "type": "ask", "agent": mariam, "text": "Fix what was rejected." }));
    let update =
        |rows: &[Value]| json!({ "command": "update_workflow", "workflow": flow_id, "spec": spec(json!(rows)) });
    let (status, answer) = server.command(&server.owner, update(&rows));
    assert_eq!(status, 200, "{answer}");
    let (_, state) = server.get(&server.owner, "/api/state");
    let steps = flow(&state)["steps"].clone();
    let ids_of: Vec<_> = steps.as_array().unwrap().iter().map(|s| s["id"].as_u64().unwrap()).collect();
    assert_eq!(ids_of, [1, 2, 3, 4]);
    assert_eq!((&steps[1]["on_reject"], &steps[2]["next"]), (&json!(4), &json!("end")));
    assert!(steps[3].get("next").is_none() && steps[3].get("on_fail").is_none());

    // Saved again as received, as the form does when nothing in it changed.
    let rows = steps.as_array().unwrap().clone();
    let (status, answer) = server.command(&server.owner, update(&rows));
    assert_eq!(status, 200, "{answer}");
    assert_eq!(flow(&server.get(&server.owner, "/api/state").1)["steps"], json!(rows));

    let mut gone = rows.clone();
    gone[2]["next"] = json!(9);
    let (status, answer) = server.command(&server.owner, update(&gone));
    assert_eq!((status, answer["error"].as_str()), (400, Some("Step 3 goes on to a step that was removed.")));

    assert_eq!(server.command(&server.owner, json!({ "command": "run_workflow", "workflow": flow_id })).0, 200);
    server.wait(docs, |state, _| flow(state)["run"]["status"] == "awaiting_approval");
    let run = flow(&server.get(&server.owner, "/api/state").1)["run"]["id"].clone();
    let reject =
        json!({ "command": "answer_approval", "run": run, "approve": false, "note": "Use the green bottles." });
    let (status, answer) = server.command(&server.lela, reject);
    assert_eq!(status, 200, "{answer}");
    let view = server.wait(docs, |_, v| {
        v["messages"].as_array().unwrap().iter().any(|m| {
            m["body"]["type"] == "workflow_step"
                && m["body"]["text"].as_str().is_some_and(|t| t.contains("Fix what was rejected."))
        })
    });
    let approval = view["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["body"]["type"] == "approval" && m["body"]["run"] == run)
        .unwrap();
    assert_eq!(
        (&approval["body"]["approved"], &approval["body"]["note"]),
        (&json!(false), &json!("Use the green bottles."))
    );
}

/// The web's form sets where each step goes on to, here past the step after it. Removing a row
/// there sends every link to it back to its default, so the workflow still saves: a `next` is left
/// out (on to the following step), a branch stops the workflow.
#[test]
fn a_workflow_whose_links_the_web_reset_after_a_removal_saves() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let docs = ids(&state, "channels", "docs");
    let mariam = ids(&state, "agents", "Mariam");
    let spec =
        |steps: Value| json!({ "name": "Labels", "channel": docs, "schedule": null, "steps": steps, "enabled": true });
    let (status, answer) = server.command(
        &server.owner,
        json!({ "command": "create_workflow", "spec": spec(json!([
            { "id": 1, "type": "ask", "agent": mariam, "text": "Draft the labels.", "next": 3 },
            { "id": 2, "type": "ask", "agent": mariam, "text": "Fix the labels." },
            { "id": 3, "type": "approve", "text": "Print them?", "on_reject": 2 },
            { "id": 4, "type": "ask", "agent": mariam, "text": "Print the labels.", "on_fail": 3 },
        ])) }),
    );
    assert_eq!(status, 200, "{answer}");
    let flow_id = answer["outcome"]["WorkflowCreated"].as_i64().unwrap();
    let step = |state: &Value, id: u64| -> Value {
        let flow = state["workflows"].as_array().unwrap().iter().find(|w| w["id"] == flow_id).unwrap();
        flow["steps"].as_array().unwrap().iter().find(|s| s["id"] == id).unwrap().clone()
    };
    let (_, state) = server.get(&server.owner, "/api/state");
    // The core stores the chain first (1, 3, 4), then the step only a rejection reaches (2), so
    // step 1 needs no `next` any more and step 2 says where it goes on to.
    let flow = state["workflows"].as_array().unwrap().iter().find(|w| w["id"] == flow_id).unwrap();
    let order: Vec<&Value> = flow["steps"].as_array().unwrap().iter().map(|s| &s["id"]).collect();
    assert_eq!(order, [&json!(1), &json!(3), &json!(4), &json!(2)]);
    assert_eq!(step(&state, 1)["next"], Value::Null);
    assert_eq!(step(&state, 2)["next"], json!(3));

    // Step 3 removed: step 1's `next` and step 4's branch to it reset, and a new approval is added
    // with the next id the form hands out.
    let (status, answer) = server.command(
        &server.owner,
        json!({ "command": "update_workflow", "workflow": flow_id, "spec": spec(json!([
            { "id": 1, "type": "ask", "agent": mariam, "text": "Draft the labels." },
            { "id": 2, "type": "ask", "agent": mariam, "text": "Fix the labels." },
            { "id": 4, "type": "ask", "agent": mariam, "text": "Print the labels." },
            { "id": 5, "type": "approve", "text": "Did they print well?" },
        ])) }),
    );
    assert_eq!(status, 200, "{answer}");
    let (_, state) = server.get(&server.owner, "/api/state");
    assert!(step(&state, 1).get("next").is_none());
    assert!(step(&state, 4).get("on_fail").is_none());
    assert_eq!(step(&state, 5)["type"], "approve");
}

/// A flood of webhook posts from one address gets 429s once its burst is spent; the tasks it did
/// make are in the activity log, which only owners read.
#[test]
fn a_webhook_flood_is_turned_away_and_the_log_has_what_got_through() {
    let server = server();
    let spec = json!({ "name": "CI", "assignee": null, "channel": null, "start": false });
    let (_, made) = server.command(&server.owner, json!({ "command": "create_hook", "spec": spec }));
    let token = made["outcome"]["HookCreated"]["token"].as_str().unwrap().to_string();
    let mut answers = Vec::new();
    let mut waits = Vec::new();
    for i in 0..15 {
        let response = http()
            .post(format!("{}/api/hooks/{token}", server.url))
            .send_json(json!({ "title": format!("Build {i} failed") }));
        match response {
            Ok(r) => {
                if let Some(wait) = r.headers().get("retry-after") {
                    waits.push(wait.to_str().unwrap().to_string());
                }
                answers.push(r.status().as_u16());
            }
            Err(ureq::Error::StatusCode(code)) => answers.push(code),
            Err(other) => panic!("{other}"),
        }
    }
    assert_eq!(answers.iter().filter(|&&c| c == 201).count(), 10, "{answers:?}");
    assert_eq!(answers.iter().filter(|&&c| c == 429).count(), 5, "{answers:?}");
    assert!(waits.iter().all(|w| w.parse::<u64>().is_ok_and(|s| s >= 1)), "{waits:?}");

    assert_eq!(server.get(&server.lela, "/api/activity").0, 403, "members don't read the log");
    let (status, log) = server.get(&server.owner, "/api/activity");
    assert_eq!(status, 200);
    let hooks: Vec<&Value> = log.as_array().unwrap().iter().filter(|a| a["kind"] == "webhook").collect();
    assert_eq!(hooks.len(), 10);
    assert_eq!(hooks[0]["who"], "Webhook \u{201c}CI\u{201d}");
    // The demo's own tasks come first, so the numbers start after them.
    let oldest = hooks[9]["text"].as_str().unwrap();
    assert!(
        oldest.starts_with("Put task #") && oldest.ends_with(" on the board: Build 0 failed"),
        "newest first: {oldest}"
    );
}

/// Each token has its own budget of requests: one client running wild doesn't stop the others.
#[test]
fn a_token_over_its_limit_gets_429_and_others_carry_on() {
    use rtveli_server::limits::{Rate, Rates};
    let test = rtveli_server::test_support::demo_server_with(Rates {
        api: Rate { per_minute: 60, burst: 5 },
        hooks: Rate { per_minute: 30, burst: 10 },
        renders: Rate { per_minute: 60, burst: 3 },
    });
    let server = Server { url: test.url.clone(), owner: test.owner.clone(), lela: test.member.clone(), _server: test };
    let codes: Vec<u16> = (0..8).map(|_| server.get(&server.lela, "/api/state").0).collect();
    assert_eq!(codes, [200, 200, 200, 200, 200, 429, 429, 429]);
    assert_eq!(server.get(&server.owner, "/api/state").0, 200, "the owner's token has its own");

    // Drawings have a bucket of their own: using it up leaves reading the workspace alone.
    let codes: Vec<u16> = (0..5)
        .map(|_| draw(&server.url, Some(&server.owner), json!({ "kind": "math", "source": "x" })).status)
        .collect();
    assert_eq!(codes, [200, 200, 200, 429, 429]);
    let mut refused = http()
        .post(format!("{}/api/render", server.url))
        .header("Authorization", format!("Bearer {}", server.owner))
        .send_json(json!({ "kind": "math", "source": "x" }))
        .unwrap();
    assert!(refused.headers().get("retry-after").is_some());
    assert!(refused.body_mut().read_json::<Value>().unwrap()["error"].as_str().unwrap().starts_with("Too many"));
    assert_eq!(server.get(&server.owner, "/api/state").0, 200);
}

/// Members change what they wrote, not what others did.
#[test]
fn people_edit_their_own_messages_only() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let docs = ids(&state, "channels", "docs");
    let sent = |token: &str, text: &str| {
        server.command(token, json!({ "command": "send", "channel": docs, "text": text }));
        let (_, view) = server.get(token, &format!("/api/channels/{docs}"));
        view["messages"].as_array().unwrap().iter().rev().find(|m| m["body"]["text"] == text).unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let owners = sent(&server.owner, "the owner's note");
    let ninos = sent(&server.lela, "Lela's note");
    let change = |message: i64, text: &str| json!({ "command": "edit_message", "channel": docs, "message": message, "text": text });
    let (status, answer) = server.command(&server.lela, change(owners, "not mine"));
    assert_eq!((status, answer["error"].as_str()), (400, Some("You can only change what you wrote.")));
    assert_eq!(server.command(&server.lela, change(ninos, "Lela's note, fixed")).0, 200);
    let (_, view) = server.get(&server.owner, &format!("/api/channels/{docs}"));
    let message = view["messages"].as_array().unwrap().iter().find(|m| m["id"] == ninos).unwrap();
    assert_eq!(message["body"]["text"], "Lela's note, fixed");
    assert!(message["body"]["edited"].is_i64());
}

/// Anyone signed in exports a chat as Markdown.
#[test]
fn a_chat_exports_as_markdown_for_anyone() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let docs = ids(&state, "channels", "docs");
    server.command(
        &server.lela,
        json!({ "command": "send", "channel": docs, "text": "@Mariam the weekly report, please" }),
    );
    server.wait(docs, |_, view| {
        view["messages"].as_array().is_some_and(|m| m.iter().any(|m| m["author"]["kind"] == "agent"))
    });
    let mut response = http()
        .get(format!("{}/api/channels/{docs}/export", server.url))
        .header("Authorization", format!("Bearer {}", server.lela))
        .call()
        .unwrap();
    assert_eq!(response.status().as_u16(), 200);
    assert!(response.headers().get("content-type").unwrap().to_str().unwrap().starts_with("text/markdown"));
    let text = response.body_mut().read_to_string().unwrap();
    assert!(text.starts_with("# #docs\n"), "{text}");
    assert!(text.contains("**Lela** · ") && text.contains("@Mariam the weekly report, please"), "{text}");
    assert_eq!(server.get(&server.lela, "/api/channels/999/export").0, 404);
}

#[test]
fn members_steer_the_queue_and_owners_pause() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let booking = ids(&state, "channels", "booking-app");
    let giorgi = ids(&state, "agents", "Giorgi");

    let pause = json!({ "command": "pause_agent", "agent": giorgi, "paused": true });
    assert_eq!(server.command(&server.lela, pause.clone()).0, 403, "pausing is the owner's");
    assert_eq!(server.command(&server.owner, pause).0, 200);
    for text in ["@Giorgi write the booking notes", "@Giorgi then review them"] {
        assert_eq!(server.command(&server.lela, json!({ "command": "send", "channel": booking, "text": text })).0, 200);
    }

    let (_, state) = server.get(&server.lela, "/api/state");
    let agent = state["agents"].as_array().unwrap().iter().find(|a| a["id"] == giorgi).unwrap();
    assert_eq!(agent["paused"], true);
    let channel = state["channels"].as_array().unwrap().iter().find(|c| c["id"] == booking).unwrap();
    let session = channel["sessions"].as_array().unwrap().iter().find(|s| s["agent"] == giorgi).unwrap();
    let waiting = session["waiting"].as_array().unwrap();
    assert_eq!(waiting.len(), 2);
    assert_eq!((waiting[0]["kind"].as_str(), waiting[0]["from"].as_str()), (Some("message"), Some("Lela")));
    let (first, second) = (waiting[0]["id"].clone(), waiting[1]["id"].clone());

    let moved = json!({ "command": "move_queued", "channel": booking, "item": second, "up": true });
    assert_eq!(server.command(&server.lela, moved).0, 200);
    let cancel = json!({ "command": "cancel_queued", "channel": booking, "item": first });
    assert_eq!(server.command(&server.lela, cancel.clone()).0, 200);
    let (status, body) = server.command(&server.lela, cancel);
    assert_eq!(status, 400);
    assert!(body.to_string().contains("no longer waiting"), "{body}");
}

#[test]
fn owners_fork_a_chat_and_anyone_picks_a_model_for_a_message() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let docs = ids(&state, "channels", "docs");
    let text = json!({ "command": "send", "channel": docs, "text": "@Mariam write the booking notes" });
    assert_eq!(server.command(&server.lela, text).0, 200);
    let view = server.wait(docs, |_, v| v["messages"].as_array().is_some_and(|m| m.len() >= 2));
    let first = view["messages"][0]["id"].clone();

    let fork = json!({ "command": "fork_channel", "channel": docs, "message": first });
    assert_eq!(server.command(&server.lela, fork.clone()).0, 403, "forking makes a channel: the owner's");
    let (status, body) = server.command(&server.owner, fork);
    assert_eq!(status, 200, "{body}");
    let forked = body["outcome"]["ChannelCreated"].clone();
    let (_, state) = server.get(&server.owner, "/api/state");
    assert!(state["channels"].as_array().unwrap().iter().any(|c| c["id"] == forked && c["name"] == "docs-fork"));

    // A model picked for one message goes with it; one for several agents is refused.
    let unknown = json!({ "command": "send", "channel": docs, "text": "@all hi", "model": "fake-2" });
    let (status, body) = server.command(&server.lela, unknown);
    assert_eq!(status, 400);
    assert!(body.to_string().contains("mention just one"), "{body}");
}

#[test]
fn owners_choose_an_agents_access_and_who_may_ask_it() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let giorgi = ids(&state, "agents", "Giorgi");
    let booking = ids(&state, "channels", "booking-app");
    let agent = state["agents"].as_array().unwrap().iter().find(|a| a["id"] == giorgi).unwrap().clone();
    assert_eq!((agent["access"].as_str(), agent["asked_by"].as_str()), (Some("ask_first"), Some("everyone")));
    let mut spec = agent.clone();
    spec["access"] = json!("full_access");
    spec["asked_by"] = json!("owners");
    let update = json!({ "command": "update_agent", "agent": giorgi, "spec": spec });
    assert_eq!(server.command(&server.lela, update.clone()).0, 403, "members don't change agents");
    assert_eq!(server.command(&server.owner, update).0, 200);
    // A client from before them saves the agent without them: they stay.
    let mut older = agent.clone();
    let fields = older.as_object_mut().unwrap();
    fields.remove("access");
    fields.remove("asked_by");
    older["instructions"] = json!("You fix failing tests, carefully.");
    let update = json!({ "command": "update_agent", "agent": giorgi, "spec": older });
    assert_eq!(server.command(&server.owner, update).0, 200);

    // Everyone sees it, so a member's composer can say why it's off.
    let (_, state) = server.get(&server.lela, "/api/state");
    let agent = state["agents"].as_array().unwrap().iter().find(|a| a["id"] == giorgi).unwrap();
    assert_eq!((agent["access"].as_str(), agent["asked_by"].as_str()), (Some("full_access"), Some("owners")));
    assert_eq!(agent["instructions"], "You fix failing tests, carefully.");
    let direct = agent["direct_channel"].as_i64().unwrap();

    for text in ["hello", "@Giorgi hello"] {
        let channel = if text.starts_with('@') { booking } else { direct };
        let (status, body) =
            server.command(&server.lela, json!({ "command": "send", "channel": channel, "text": text }));
        assert_eq!((status, body["error"].as_str()), (400, Some("Only owners may ask Giorgi.")), "{body}");
    }
    let side = json!({ "command": "ask_side_question", "channel": booking, "agent": giorgi, "text": "why?" });
    assert_eq!(server.command(&server.lela, side).1["error"], "Only owners may ask Giorgi.");
    // Owners still ask, and members still read the chat, but can't fork it.
    let text = json!({ "command": "send", "channel": direct, "text": "hello" });
    assert_eq!(server.command(&server.owner, text).0, 200);
    let said = |v: &Value| v["messages"].as_array().is_some_and(|m| m.iter().any(|m| m["body"]["type"] == "agent"));
    server.wait(direct, |_, v| said(v));
    let (status, view) = server.get(&server.lela, &format!("/api/channels/{direct}"));
    assert!(status == 200 && said(&view));
    let fork = json!({ "command": "fork_channel", "channel": direct, "message": view["messages"][0]["id"] });
    assert_eq!(server.command(&server.lela, fork).0, 403, "forking is the owners'");
}

#[test]
fn members_answer_an_agents_plan() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let docs = ids(&state, "channels", "docs");
    let text = json!({ "command": "send", "channel": docs, "text": "@Mariam write the booking notes", "plan": true });
    assert_eq!(server.command(&server.lela, text).0, 200);
    let view = server
        .wait(docs, |_, v| v["messages"].as_array().is_some_and(|m| m.iter().any(|m| m["body"]["type"] == "plan")));
    let card = view["messages"].as_array().unwrap().iter().find(|m| m["body"]["type"] == "plan").unwrap();
    assert_eq!(card["body"]["state"], "proposed");
    let (_, state) = server.get(&server.lela, "/api/state");
    assert!(state["needs"].as_array().unwrap().iter().any(|n| n["kind"] == "plan"), "{}", state["needs"]);

    let approve =
        json!({ "command": "answer_plan", "channel": docs, "message": card["id"], "answer": { "kind": "approve" } });
    assert_eq!(server.command(&server.lela, approve.clone()).0, 200);
    let view = server.wait(docs, |_, v| {
        v["messages"]
            .as_array()
            .is_some_and(|m| m.iter().any(|m| m["body"]["type"] == "plan" && m["body"]["state"] == "done"))
    });
    assert!(
        view["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["body"]["text"].as_str().is_some_and(|t| t.starts_with("Done: all")))
    );
    assert_eq!(server.command(&server.lela, approve).0, 400, "answered once");
}

#[test]
fn members_ask_several_and_owners_keep_one() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let booking = ids(&state, "channels", "booking-app");
    let (giorgi, tamar) = (ids(&state, "agents", "Giorgi"), ids(&state, "agents", "Tamar"));
    let ask = json!({ "command": "send_attempts", "channel": booking, "text": "Fix the booking test", "agents": [giorgi, tamar] });
    assert_eq!(server.command(&server.lela, ask).0, 200);
    let view = server.wait(booking, |_, v| {
        v["messages"].as_array().is_some_and(|m| {
            m.iter().any(|m| {
                m["body"]["type"] == "attempts"
                    && m["body"]["attempts"].as_array().is_some_and(|a| a.iter().all(|a| a["status"] == "done"))
            })
        })
    });
    let card = view["messages"].as_array().unwrap().iter().find(|m| m["body"]["type"] == "attempts").unwrap();
    let keep = json!({ "command": "keep_attempt", "channel": booking, "message": card["id"], "agent": tamar });
    assert_eq!(server.command(&server.lela, keep.clone()).0, 403, "keeping one is the owner's");
    assert_eq!(server.command(&server.owner, keep).0, 200);
    let view = server.wait(booking, |_, v| {
        v["messages"]
            .as_array()
            .is_some_and(|m| m.iter().any(|m| m["body"]["type"] == "attempts" && m["body"]["kept"] == tamar))
    });
    assert!(view["messages"].as_array().unwrap().iter().any(|m| m["body"]["text"] == "Owner kept Tamar's attempt."
        || m["body"]["text"].as_str().is_some_and(|t| t.ends_with("kept Tamar's attempt."))));
}

impl Server {
    /// POST JSON to `path` as the person with `token`; the status and the answer.
    fn post_json(&self, token: &str, path: &str, body: Value) -> (u16, Value) {
        let mut response = http()
            .post(format!("{}{path}", self.url))
            .header("Authorization", format!("Bearer {token}"))
            .send_json(body)
            .unwrap();
        (response.status().as_u16(), response.body_mut().read_json().unwrap_or(Value::Null))
    }

    /// POST a file's text to `path` as the person with `token`; the status and the answer.
    fn post_text(&self, token: &str, path: &str, body: &str) -> (u16, Value) {
        let bearer = format!("Bearer {token}");
        post_raw(&self.url, path, &[("Authorization", &bearer), ("Content-Type", "application/json")], body)
    }
}

/// Download a workflow's file as the person with `token`: the status, its Content-Disposition and
/// its text.
fn download(server: &Server, token: &str, workflow: i64) -> (u16, String, String) {
    let mut response = http()
        .get(format!("{}/api/workflows/{workflow}/file", server.url))
        .header("Authorization", format!("Bearer {token}"))
        .call()
        .unwrap();
    let disposition =
        response.headers().get("content-disposition").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    (response.status().as_u16(), disposition, response.body_mut().read_to_string().unwrap())
}

#[test]
fn owners_download_a_workflow_as_a_file() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let notes = ids(&state, "workflows", "Weekly notes");
    let (status, disposition, text) = download(&server, &server.owner, notes);
    assert_eq!(status, 200, "{text}");
    assert_eq!(
        disposition,
        "attachment; filename=\"weekly-notes.rtveli-workflow.json\"; filename*=UTF-8''weekly-notes.rtveli-workflow.json"
    );
    let file: Value = serde_json::from_str(&text).unwrap();
    assert_eq!((file["rtveli_workflow"].clone(), file["name"].clone()), (json!(1), json!("Weekly notes")));
    assert_eq!((file["channel"].clone(), file["trigger"]["type"].clone()), (json!("docs"), json!("schedule")));
    let agents: Vec<&Value> = file["steps"].as_array().unwrap().iter().map(|s| &s["agent"]).collect();
    assert_eq!(agents, [&json!("Mariam"), &Value::Null, &json!("Mariam")], "agents by name");
    assert!(file.get("enabled").is_none());

    assert_eq!(download(&server, &server.lela, notes).0, 403, "making workflows is the owner's");
    assert_eq!(download(&server, &server.owner, 999).0, 404);
}

#[test]
fn owners_import_a_file_and_create_it_paused_through_create_workflow() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let notes = ids(&state, "workflows", "Weekly notes");
    let (docs, booking) = (ids(&state, "channels", "docs"), ids(&state, "channels", "booking-app"));
    let mariam = ids(&state, "agents", "Mariam");
    let (_, _, text) = download(&server, &server.owner, notes);

    assert_eq!(server.post_text(&server.lela, "/api/workflow-file", &text).0, 403, "members don't make workflows");
    let (status, read) = server.post_text(&server.owner, "/api/workflow-file", &text);
    assert_eq!(status, 200, "{read}");
    assert_eq!(read["channel"], docs, "the channel the file names");
    assert_eq!(read["slots"], json!([{ "name": "Mariam", "steps": 2 }]));
    assert_eq!(read["suggestions"], json!([mariam]));
    let (_, elsewhere) = server.post_text(&server.owner, &format!("/api/workflow-file?channel={booking}"), &text);
    assert_eq!((elsewhere["channel"].clone(), elsewhere["suggestions"].clone()), (json!(booking), json!([null])));

    let matching = json!({ "file": read["file"], "channel": booking });
    assert_eq!(server.post_json(&server.lela, "/api/workflow-file/match", matching.clone()).0, 403);
    let (status, matched) = server.post_json(&server.owner, "/api/workflow-file/match", matching);
    assert_eq!((status, matched["suggestions"].clone()), (200, json!([null])), "no Mariam in #booking-app");

    // The web fills its editor from the file as it does a template: agents by the picks, paused.
    let mut spec = json!({ "name": read["file"]["name"], "channel": docs, "trigger": read["file"]["trigger"],
        "steps": read["file"]["steps"], "enabled": false });
    for step in spec["steps"].as_array_mut().unwrap() {
        if step.get("agent").is_some() {
            step["agent"] = json!(mariam);
        }
    }
    let (status, created) = server.command(&server.owner, json!({ "command": "create_workflow", "spec": spec }));
    assert_eq!(status, 200, "{created}");
    let copy = created["outcome"]["WorkflowCreated"].as_i64().unwrap();

    let (_, state) = server.get(&server.owner, "/api/state");
    let workflow = |id: i64| state["workflows"].as_array().unwrap().iter().find(|w| w["id"] == id).unwrap().clone();
    let (original, copied) = (workflow(notes), workflow(copy));
    assert_eq!((copied["enabled"].clone(), copied["channel"].clone()), (json!(false), json!(docs)));
    assert_eq!(copied["steps"], original["steps"]);
    assert_eq!(copied["trigger"], original["trigger"]);
}

#[test]
fn a_file_that_isnt_a_workflow_too_new_or_too_big_is_refused_with_why() {
    let server = server();
    let refused = |text: &str| {
        let (status, answer) = server.post_text(&server.owner, "/api/workflow-file", text);
        (status, answer["error"].as_str().unwrap_or_default().to_string())
    };
    assert_eq!(refused("not json"), (400, "This isn't a Rtveli workflow file.".to_string()));
    assert_eq!(
        refused(r#"{"rtveli_workflow": 9, "name": "Later", "steps": []}"#),
        (400, "This workflow was saved by a newer Rtveli. Update Rtveli to import it.".to_string())
    );
    assert_eq!(
        refused(
            r#"{"rtveli_workflow": 1, "name": "Notes", "steps": [{"id": 1, "type": "post", "text": "a", "next": 2}]}"#
        ),
        (400, "This workflow file is damaged: step 1 goes to a step that isn't in the file.".to_string())
    );
    let huge = format!(r#"{{"rtveli_workflow": 1, "name": "{}", "steps": []}}"#, "a".repeat(300 * 1024));
    assert_eq!(
        refused(&huge),
        (413, "This file is too big to be a workflow: workflow files are up to 256 KB.".to_string())
    );
}

#[test]
fn anyone_signed_in_reads_the_workflow_templates() {
    let server = server();
    let (status, templates) = server.get(&server.lela, "/api/workflow-templates");
    assert_eq!(status, 200);
    let ids: Vec<&Value> = templates.as_array().unwrap().iter().map(|t| &t["id"]).collect();
    assert_eq!(ids, [&json!("weekly-notes"), &json!("answer-issues"), &json!("review-prs"), &json!("release")]);
    let release = &templates[3];
    assert_eq!(release["title"], "Release");
    assert_eq!(release["slots"], json!([{ "name": "Developer", "steps": 2 }, { "name": "Reviewer", "steps": 1 }]));
    assert_eq!(templates[1]["file"]["trigger"], json!({ "type": "github", "repo": "", "event": "issue_opened" }));
}

#[test]
fn members_run_a_workflow_from_a_step() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let release = ids(&state, "workflows", "Release");
    let missing = json!({ "command": "run_workflow", "workflow": release, "from_step": 9 });
    let (status, refused) = server.command(&server.lela, missing);
    assert_eq!((status, refused["error"].as_str()), (400, Some("That step isn't in the workflow any more.")));
    let from_three = json!({ "command": "run_workflow", "workflow": release, "from_step": 3 });
    assert_eq!(server.command(&server.lela, from_three).0, 200);
    let (_, runs) = server.get(&server.lela, &format!("/api/workflows/{release}/runs"));
    assert_eq!((runs[0]["from_step"].clone(), runs[0]["status"].clone()), (json!(3), json!("awaiting_approval")));
    assert_eq!(runs[0]["path"][0]["number"], 3);
}

#[test]
fn members_start_and_read_threads_and_owners_delete_them() {
    let server = server();
    let (_, state) = server.get(&server.owner, "/api/state");
    let giorgi = ids(&state, "agents", "Giorgi");
    let direct = state["agents"].as_array().unwrap().iter().find(|a| a["id"] == giorgi).unwrap()["direct_channel"]
        .as_i64()
        .unwrap();
    let start = json!({ "command": "start_thread", "channel": direct, "text": "Look at the bookings" });
    let (status, answer) = server.command(&server.lela, start);
    assert_eq!(status, 200, "{answer}");
    let thread = answer["outcome"]["ThreadStarted"].as_i64().unwrap();

    // Its messages come from the thread's own address, like a channel's; the state lists it.
    let start = Instant::now();
    let view = loop {
        let (status, view) = server.get(&server.lela, &format!("/api/threads/{thread}"));
        assert_eq!(status, 200);
        let (_, state) = server.get(&server.lela, "/api/state");
        let done = state["threads"].as_array().unwrap().iter().any(|t| t["id"] == thread && t["state"] == "done");
        if done && view["messages"].as_array().unwrap().iter().any(|m| m["body"]["type"] == "agent") {
            break view;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "timed out: {view:#}");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!((view["thread"].as_i64(), view["complete"].as_bool()), (Some(thread), Some(true)));
    assert!(view["messages"].as_array().unwrap().iter().all(|m| m["thread"] == thread));
    let first = view["messages"][0]["id"].as_i64().unwrap();
    let (status, page) = server.get(&server.lela, &format!("/api/threads/{thread}/earlier?before={first}"));
    assert_eq!((status, page["messages"].as_array().map(Vec::len)), (200, Some(0)));
    assert_eq!(server.get(&server.lela, "/api/threads/999").0, 404);

    let rename = json!({ "command": "rename_thread", "thread": thread, "title": "Bookings" });
    assert_eq!(server.command(&server.lela, rename).0, 200);
    let delete = json!({ "command": "delete_thread", "thread": thread });
    assert_eq!(server.command(&server.lela, delete.clone()).0, 403);
    assert_eq!(server.command(&server.lela, json!({ "command": "merge_thread", "thread": thread })).0, 403);
    assert_eq!(server.command(&server.owner, delete).0, 200);
    assert_eq!(server.get(&server.owner, &format!("/api/threads/{thread}")).0, 404);
}

/// The vault is the owners': members can neither set a secret nor see one, not even its name, and
/// no answer ever holds a value.
#[test]
fn only_owners_keep_secrets_and_nobody_reads_a_value() {
    let server = server();
    let value = "sk-server-side-value-31f8";
    let set = json!({ "command": "set_secret", "name": "OPENAI_API_KEY", "value": value, "scope": { "kind": "all" } });
    assert_eq!(server.command(&server.lela, set.clone()).0, 403);
    assert_eq!(server.command(&server.owner, set).0, 200);
    let (_, state) = server.get(&server.owner, "/api/state");
    let secret = &state["secrets"][0];
    assert_eq!((secret["name"].as_str(), secret["hint"].as_str()), (Some("OPENAI_API_KEY"), Some("••••31f8")));
    let id = secret["id"].clone();
    for command in [
        json!({ "command": "rename_secret", "secret": id, "name": "OTHER" }),
        json!({ "command": "scope_secret", "secret": id, "scope": { "kind": "all" } }),
        json!({ "command": "delete_secret", "secret": id }),
        json!({ "command": "add_app", "app": "github", "agents": [] }),
    ] {
        assert_eq!(server.command(&server.lela, command.clone()).0, 403, "{command}");
    }

    let (_, members) = server.get(&server.lela, "/api/state");
    assert_eq!(members["secrets"], json!([]), "members see no secret");
    assert_eq!(members["app_secrets"], json!([]));
    for token in [&server.owner, &server.lela] {
        for path in ["/api/state", "/api/activity"] {
            let (_, answer) = server.get(token, path);
            assert!(!answer.to_string().contains(value), "{path} holds the value");
        }
    }
}

/// Members see an agent's ask for a secret by name and why, as its card shows, but not whether
/// the vault has one or whom it reaches.
#[test]
fn members_see_an_ask_without_what_the_vault_holds() {
    use rtveli_core::model::{AgentSpec, MessageBody, Provider, SecretScope, SecretValue};
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Ada");
    let (tokens_tx, tokens) = std::sync::mpsc::channel();
    let engine = Engine::start(move |wake| {
        let mut core = Core::in_memory(wake).map_err(|e| e.to_string())?;
        let spec = AgentSpec {
            name: "Ada".into(),
            provider: Provider::Custom { command: "true".into() },
            folder,
            ..AgentSpec::default()
        };
        let Ok(rtveli_core::Outcome::AgentCreated(ada)) = core.execute(Command::CreateAgent { spec }) else {
            return Err("no agent".into());
        };
        let set = Command::SetSecret {
            name: "SENTRY_TOKEN".into(),
            value: SecretValue::new("sntrys-held-by-ada-0001"),
            scope: SecretScope::Agents(vec![ada]),
        };
        core.execute(set).map_err(|e| e.to_string())?;
        let channel = core.direct_channel(ada).ok_or("no chat")?;
        let ask = MessageBody::SecretAsk {
            name: "SENTRY_TOKEN".into(),
            why: "Crash reports.".into(),
            exists: true,
            answer: None,
        };
        core.post_as(channel, ada, ask).map_err(|e| e.to_string())?;
        let (_, owner) = core.invite("Mirian", Role::Owner).map_err(|e| e.to_string())?;
        let (_, member) = core.invite("Lela", Role::Member).map_err(|e| e.to_string())?;
        let _ = tokens_tx.send((owner, member));
        Ok(core)
    })
    .unwrap();
    let (owner, member) = tokens.recv().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let serving = rtveli_server::serve(listener, rtveli_server::api::router(engine)).unwrap();
    let url = format!("http://{}/api/state", serving.address());
    let need = |token: &str| {
        let mut response = http().get(&url).header("Authorization", format!("Bearer {token}")).call().unwrap();
        let state: Value = response.body_mut().read_json().unwrap();
        state["needs"].as_array().unwrap().iter().find(|n| n["kind"] == "secret").unwrap().clone()
    };
    let owners = need(&owner);
    assert_eq!((owners["exists"].clone(), owners["scope"]["kind"].clone()), (json!(true), json!("agents")));
    let members = need(&member);
    assert_eq!((members["name"].as_str(), members["why"].as_str()), (Some("SENTRY_TOKEN"), Some("Crash reports.")));
    assert!(members.get("exists").is_none() && members.get("scope").is_none(), "{members}");
    drop(serving);
}

/// What `POST /api/render` answered: the status, the content type, `X-Baseline` and the body.
struct Drawn {
    status: u16,
    kind: String,
    baseline: Option<f32>,
    scale: Option<f32>,
    body: Vec<u8>,
}

impl Drawn {
    fn error(&self) -> String {
        serde_json::from_slice::<Value>(&self.body).unwrap()["error"].as_str().unwrap().to_string()
    }
}

fn draw(url: &str, token: Option<&str>, request: Value) -> Drawn {
    let mut post = http().post(format!("{url}/api/render"));
    if let Some(token) = token {
        post = post.header("Authorization", format!("Bearer {token}"));
    }
    let mut response = post.send_json(request).unwrap();
    let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(String::from);
    let kind = header("content-type").unwrap_or_default();
    let baseline = header("x-baseline").map(|b| b.parse().unwrap());
    let scale = header("x-scale").map(|s| s.parse().unwrap());
    let status = response.status().as_u16();
    Drawn {
        status,
        kind,
        baseline,
        scale,
        body: response.body_mut().with_config().limit(64 << 20).read_to_vec().unwrap(),
    }
}

const FLOWCHART: &str = "flowchart LR\n  A[Ask] --> B{Clear?}\n  B -->|Yes| C[Do it]\n  B -->|No| A";
const QUADRATIC: &str = r"x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}";

#[test]
fn members_get_diagrams_and_maths_drawn_as_svg_and_png() {
    let server = server();
    for (kind, source) in [("mermaid", FLOWCHART), ("math", QUADRATIC)] {
        let svg = draw(&server.url, Some(&server.lela), json!({ "kind": kind, "source": source }));
        assert_eq!((svg.status, svg.kind.as_str()), (200, "image/svg+xml"), "{kind}");
        assert!(String::from_utf8(svg.body).unwrap().starts_with("<svg"), "{kind}");

        let png = json!({ "kind": kind, "source": source, "format": "png", "scale": 2 });
        let png = draw(&server.url, Some(&server.lela), png);
        assert_eq!((png.status, png.kind.as_str()), (200, "image/png"), "{kind}");
        assert!(png.body.starts_with(b"\x89PNG\r\n\x1a\n"), "{kind}");
    }
}

#[test]
fn inline_maths_says_where_its_baseline_is() {
    let server = server();
    let inline = draw(&server.url, Some(&server.owner), json!({ "kind": "math", "source": "x_i^2", "display": false }));
    let baseline = inline.baseline.unwrap();
    // The subscript hangs below the baseline, so it sits above the bottom.
    assert!(baseline > 0.5 && baseline < 0.95, "{baseline}");
    let display = draw(&server.url, Some(&server.owner), json!({ "kind": "math", "source": "x_i^2", "display": true }));
    assert_ne!(inline.body, display.body, "display maths is set larger");
    let diagram = draw(&server.url, Some(&server.owner), json!({ "kind": "mermaid", "source": FLOWCHART }));
    assert_eq!(diagram.baseline, None);
}

#[test]
fn drawings_follow_the_web_clients_light_and_dark_ink() {
    let server = server();
    for (kind, source) in [("mermaid", FLOWCHART), ("math", QUADRATIC)] {
        let light = draw(&server.url, Some(&server.owner), json!({ "kind": kind, "source": source, "dark": false }));
        let dark = draw(&server.url, Some(&server.owner), json!({ "kind": kind, "source": source, "dark": true }));
        assert_ne!(light.body, dark.body, "{kind}");
        let (light, dark) = (String::from_utf8(light.body).unwrap(), String::from_utf8(dark.body).unwrap());
        // `--ink` from style.css.
        assert!(light.contains("#1a1c1f") && dark.contains("#eff0f2"), "{kind}");
    }
    let png = |dark: bool| {
        let request = json!({ "kind": "mermaid", "source": FLOWCHART, "dark": dark, "format": "png" });
        draw(&server.url, Some(&server.owner), request).body
    };
    assert_ne!(png(false), png(true));
}

#[test]
fn a_source_that_does_not_draw_says_why() {
    let server = server();
    for (kind, source) in [("mermaid", "this is not a diagram"), ("math", r"\frac{1}{"), ("math", r"\nosuchcommand")] {
        let drawn = draw(&server.url, Some(&server.owner), json!({ "kind": kind, "source": source }));
        assert_eq!(drawn.status, 422, "{kind}: {source}");
        assert!(!drawn.error().is_empty());
    }
}

#[test]
fn too_much_source_or_a_wild_scale_is_refused() {
    let server = server();
    let long = format!("flowchart LR\n{}", "A-->B\n".repeat(3000));
    let drawn = draw(&server.url, Some(&server.owner), json!({ "kind": "mermaid", "source": long }));
    assert_eq!((drawn.status, drawn.error().as_str()), (413, "This is too long to draw: at most 16 KB."));
    let drawn = draw(&server.url, Some(&server.owner), json!({ "kind": "math", "source": "x", "scale": 5 }));
    assert_eq!((drawn.status, drawn.error().as_str()), (400, "The scale must be between 1 and 4."));
}

#[test]
fn signed_out_people_cannot_draw() {
    let server = server();
    let drawn = draw(&server.url, None, json!({ "kind": "math", "source": "x" }));
    assert_eq!(drawn.status, 401);
    let drawn = draw(&server.url, Some("not-a-token"), json!({ "kind": "math", "source": "x" }));
    assert_eq!(drawn.status, 401);
}

#[test]
fn hostile_sources_are_refused_quickly() {
    let server = server();
    // Twenty nodes each pointing at every other: the renderer took 18 s over this one.
    let mut tangle = String::from("flowchart LR\n");
    for a in 0..20 {
        for b in (0..20).filter(|b| *b != a) {
            tangle.push_str(&format!("n{a}-->n{b}\n"));
        }
    }
    let nested = format!("{}x{}", r"\sqrt{".repeat(2000), "}".repeat(2000));
    let bomb = r"\def\a{xx}\def\b{\a\a\a\a\a\a\a\a\a\a}\def\c{\b\b\b\b\b\b\b\b\b\b}\def\d{\c\c\c\c\c\c\c\c\c\c}\def\e{\d\d\d\d\d\d\d\d\d\d}\e\e\e\e";
    for (kind, source) in [("mermaid", tangle.as_str()), ("math", nested.as_str()), ("math", bomb)] {
        let start = Instant::now();
        let drawn = draw(&server.url, Some(&server.owner), json!({ "kind": kind, "source": source, "format": "png" }));
        assert_eq!(drawn.status, 422, "{kind}");
        assert!(start.elapsed() < Duration::from_secs(2), "{kind} took {:?}", start.elapsed());
    }
}

/// Accounts are the owners' to add, change, move and remove. Members see their names and where
/// they stand, but not where their folders are on the server.
#[test]
fn members_see_accounts_but_not_their_folders() {
    let server = server();
    // No folder given: the server makes one in its own.
    let save = json!({ "command": "save_account", "kind": "claude_code", "name": "Work",
        "sign_in": { "kind": "folder", "path": "" } });
    assert_eq!(server.command(&server.lela, save.clone()).0, 403);
    let (status, answer) = server.command(&server.owner, save);
    assert_eq!(status, 200, "{answer}");
    let id = answer["outcome"]["AccountSaved"].clone();
    for command in
        [json!({ "command": "move_account", "id": id, "to": 0 }), json!({ "command": "remove_account", "id": id })]
    {
        assert_eq!(server.command(&server.lela, command.clone()).0, 403, "{command}");
    }

    let (_, owners) = server.get(&server.owner, "/api/state");
    let path = owners["accounts"][0]["account"]["sign_in"]["path"].as_str().unwrap().to_string();
    assert!(path.ends_with("claude_code-work"), "{path}");
    assert!(owners["accounts"][0]["sign_in_command"]["command"].as_str().unwrap().contains(&path));
    let (_, members) = server.get(&server.lela, "/api/state");
    let account = &members["accounts"][0];
    assert_eq!((account["account"]["name"].as_str(), account["in_use"].as_bool()), (Some("Work"), Some(false)));
    assert_eq!(account["account"]["sign_in"], json!({ "kind": "folder", "path": "" }));
    assert!(!members.to_string().contains(&path), "members never see the folder");
    let own = members["own_sign_ins"].as_array().unwrap();
    assert!(own.iter().any(|o| o["kind"] == "claude_code" && o["in_use"] == true), "{own:?}");

    // Which secret and variable an account signs in with are the owners' too.
    let set = json!({ "command": "set_secret", "name": "POOL_TOKEN", "value": "pool-token-0001",
        "scope": { "kind": "all" } });
    assert_eq!(server.command(&server.owner, set).0, 200);
    let (_, state) = server.get(&server.owner, "/api/state");
    let secret = state["secrets"][0]["id"].clone();
    let save = json!({ "command": "save_account", "kind": "custom", "name": "Spare",
        "sign_in": { "kind": "secret", "secret": secret, "variable": "POOL_KEY" } });
    assert_eq!(server.command(&server.owner, save).0, 200);
    let (_, owners) = server.get(&server.owner, "/api/state");
    let spare = owners["accounts"].as_array().unwrap().iter().find(|a| a["account"]["name"] == "Spare").unwrap();
    assert_eq!(spare["account"]["sign_in"], json!({ "kind": "secret", "secret": secret, "variable": "POOL_KEY" }));
    let (_, members) = server.get(&server.lela, "/api/state");
    let spare = members["accounts"].as_array().unwrap().iter().find(|a| a["account"]["name"] == "Spare").unwrap();
    assert_eq!(spare["account"]["sign_in"], json!({ "kind": "secret", "secret": 0 }));
}

/// The PNG's width and height, from its header.
fn png_size(png: &[u8]) -> (u32, u32) {
    let word = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    (word(16), word(20))
}

#[test]
fn a_png_says_the_scale_it_was_drawn_at() {
    let server = server();
    let small =
        draw(&server.url, Some(&server.owner), json!({ "kind": "math", "source": "x", "format": "png", "scale": 3 }));
    assert_eq!(small.scale, Some(3.0));
    // Sixty steps in a row: far wider than a phone, so drawn smaller than asked.
    let steps: String = (1..60).map(|n| format!("  s{} --> s{n}\n", n - 1)).collect();
    let wide = json!({ "kind": "mermaid", "source": format!("flowchart LR\n{steps}"), "format": "png", "scale": 4 });
    let wide = draw(&server.url, Some(&server.owner), wide);
    assert_eq!(wide.status, 200, "{}", String::from_utf8_lossy(&wide.body));
    let scale = wide.scale.unwrap();
    let (width, height) = png_size(&wide.body);
    assert!(scale < 4.0 && width <= 4096 && width * height <= 4_000_000, "{scale}: {width}×{height}");
    let svg = draw(&server.url, Some(&server.owner), json!({ "kind": "math", "source": "x" }));
    assert_eq!(svg.scale, None, "an SVG has no scale");
}

#[test]
fn diagrams_cannot_carry_markup_scripts_or_links() {
    let server = server();
    // Styles are copied into attributes as they are, so one with a quote could close its own.
    let injected = "flowchart LR\n  A[Hi] --> B\n  style A fill:red\"/><script>alert(1)</script><image href=\"file:///etc/passwd\"/><rect fill=\"x\n";
    for format in ["svg", "png"] {
        let drawn =
            draw(&server.url, Some(&server.owner), json!({ "kind": "mermaid", "source": injected, "format": format }));
        assert_eq!(drawn.status, 422, "{format}");
        assert!(drawn.error().contains("quotes or angle brackets"), "{}", drawn.error());
    }
    for styling in ["classDef hot fill:#f00,stroke:<b>", "linkStyle 0 stroke:red&amp;"] {
        let source = format!("flowchart LR\n  A --> B\n  {styling}\n");
        let drawn = draw(&server.url, Some(&server.owner), json!({ "kind": "mermaid", "source": source }));
        assert_eq!(drawn.status, 422, "{styling}");
    }

    // Clicks are left out; plain styles still draw.
    let source = "flowchart LR\n  A --> B\n  style A fill:#f9f,stroke:#333\n  click B href \"javascript:alert(2)\"\n  click A call alert()\n";
    let drawn = draw(&server.url, Some(&server.owner), json!({ "kind": "mermaid", "source": source }));
    assert_eq!(drawn.status, 200, "{}", String::from_utf8_lossy(&drawn.body));
    let svg = String::from_utf8(drawn.body).unwrap();
    for needle in ["<script", "javascript:", "href", "file:", "alert"] {
        assert!(!svg.contains(needle), "{needle} in {svg}");
    }
    assert!(svg.contains("<text"), "labels stay text");
}
