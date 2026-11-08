//! An in-process server for tests: the demo team, an owner called Mirian and a member called
//! Nino, on a free local port.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::mpsc;

use rtveli_agents::test_support::{demo_agent, rtveli_mcp};
use rtveli_core::model::Role;
use rtveli_core::{Core, demo};

use crate::Engine;

pub struct TestServer {
    /// `http://127.0.0.1:<port>`
    pub url: String,
    pub owner: String,
    pub member: String,
    _dir: tempfile::TempDir,
}

impl TestServer {
    /// A person's invite link.
    pub fn link(&self, token: &str) -> String {
        format!("{}/#token={token}", self.url)
    }
}

/// Start a server with the demo team on a thread of its own. It runs until the test ends.
pub fn demo_server() -> TestServer {
    demo_server_with(crate::limits::Rates::default())
}

/// The demo server with these rate limits.
pub fn demo_server_with(rates: crate::limits::Rates) -> TestServer {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().to_path_buf();
    let (tokens_tx, tokens) = mpsc::channel();
    let engine = Engine::start(move |wake| {
        let mut core = Core::in_memory(wake).map_err(|e| e.to_string())?;
        core.enable_team_tools(rtveli_mcp(), vec![]).map_err(|e| e.to_string())?;
        demo::seed(&mut core, &demo_agent(), &folder).map_err(|e| e.to_string())?;
        let (_, owner) = core.invite("Mirian", Role::Owner).map_err(|e| e.to_string())?;
        let (_, member) = core.invite("Nino", Role::Member).map_err(|e| e.to_string())?;
        let _ = tokens_tx.send((owner, member));
        Ok(core)
    })
    .unwrap();
    let (owner, member) = tokens.recv().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        runtime.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            let app = crate::api::router_with(engine, rates);
            axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).await.unwrap();
        });
    });
    TestServer { url, owner, member, _dir: dir }
}
