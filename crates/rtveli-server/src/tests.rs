//! The server over real HTTP: two people, three scripted agents, one channel.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use rtveli_agents::test_support::{demo_agent, rtveli_mcp};
use rtveli_core::model::Role;
use rtveli_core::{Core, demo};
use serde_json::{Value, json};

use crate::api;
use crate::engine::Engine;

struct Server {
    url: String,
    owner: String,
    nino: String,
    _dir: tempfile::TempDir,
}

/// A server on a free port, with the demo team, an owner and a member called Nino.
fn server() -> Server {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().to_path_buf();
    let (tokens_tx, tokens) = mpsc::channel();
    let engine = Engine::start(move |wake| {
        let mut core = Core::in_memory(wake).map_err(|e| e.to_string())?;
        core.enable_team_tools(rtveli_mcp(), vec![]).map_err(|e| e.to_string())?;
        demo::seed(&mut core, &demo_agent(), &folder).map_err(|e| e.to_string())?;
        let (_, owner) = core.invite("Mirian", Role::Owner).map_err(|e| e.to_string())?;
        let (_, nino) = core.invite("Nino", Role::Member).map_err(|e| e.to_string())?;
        let _ = tokens_tx.send((owner, nino));
        Ok(core)
    })
    .unwrap();
    let (owner, nino) = tokens.recv().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        runtime.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            axum::serve(listener, api::router(engine)).await.unwrap();
        });
    });
    Server { url, owner, nino, _dir: dir }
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

    /// Fetch the channel until `done` holds.
    fn wait(&self, channel: i64, done: impl Fn(&Value) -> bool) -> Value {
        let start = Instant::now();
        loop {
            let (_, view) = self.get(&self.owner, &format!("/api/channels/{channel}"));
            if done(&view) {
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
    let launch = ids(&state, "channels", "launch");
    let (ada, linus, grace) =
        (ids(&state, "agents", "Ada"), ids(&state, "agents", "Linus"), ids(&state, "agents", "Grace"));

    // The owner brings Grace into #launch; a member may not.
    let spec = json!({ "name": "launch", "topic": "Ship v2", "members": [ada, linus, grace] });
    let (status, _) =
        server.command(&server.nino, json!({ "command": "update_channel", "channel": launch, "spec": spec }));
    assert_eq!(status, 403);
    let (status, _) =
        server.command(&server.owner, json!({ "command": "update_channel", "channel": launch, "spec": spec }));
    assert_eq!(status, 200);

    // Two people write; three agents work, one handing off to another.
    let text = "@Ada fix the failing sign-in test, then get Linus to review";
    assert_eq!(server.command(&server.nino, json!({ "command": "send", "channel": launch, "text": text })).0, 200);
    let text = "@Grace write this week's report";
    assert_eq!(server.command(&server.owner, json!({ "command": "send", "channel": launch, "text": text })).0, 200);
    let view = server.wait(launch, |v| {
        let said = |id: i64| {
            v["messages"].as_array().unwrap().iter().any(|m| m["author"]["id"] == id && m["body"]["type"] == "agent")
        };
        v["channel"]["busy"].as_array().is_some_and(Vec::is_empty) && said(linus) && said(grace)
    });

    let messages = view["messages"].as_array().unwrap();
    let people: Vec<&str> = messages
        .iter()
        .filter(|m| m["author"]["kind"] == "person")
        .filter_map(|m| m["author"]["name"].as_str())
        .collect();
    assert_eq!(people, ["Nino", "Mirian"]);
    assert!(messages.iter().any(|m| m["body"]["type"] == "handoff" && m["body"]["to"]["name"] == "Linus"));
    let agents: std::collections::BTreeSet<&str> = messages
        .iter()
        .filter(|m| m["author"]["kind"] == "agent")
        .filter_map(|m| m["author"]["name"].as_str())
        .collect();
    assert_eq!(agents.into_iter().collect::<Vec<_>>(), ["Ada", "Grace", "Linus"]);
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
        http().get(format!("{}/api/state?token={}", server.url, server.nino)).call().unwrap().status().as_u16(),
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
    assert_eq!(invite(&server.nino).status().as_u16(), 403);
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
        engine.read(|core| core.people().map(|p| p.len())).await.unwrap().unwrap();
        assert_eq!(next(&mut versions).await, None);
        engine.change(|core| core.invite("Nino", Role::Member).map(|_| ())).await.unwrap().unwrap();
        assert!(next(&mut versions).await.unwrap() > first);
    });
}

#[test]
fn arguments_choose_what_a_start_does() {
    let args = |line: &str| crate::parse(&line.split_whitespace().map(String::from).collect::<Vec<_>>());
    assert_eq!(args("").unwrap().task, crate::Task::Serve);
    assert_eq!(args("--data /srv invite Nino").unwrap().task, crate::Task::Invite("Nino".into()));
    assert_eq!(args("link Mirian --data /srv").unwrap().task, crate::Task::Link("Mirian".into()));
    assert!(args("invite").unwrap_err().contains("needs a name"));
    let demo = args("--data /srv --demo --listen 0.0.0.0:80").unwrap();
    assert_eq!((demo.data, demo.listen.port()), (std::path::PathBuf::from("/srv/demo"), 80));
}
