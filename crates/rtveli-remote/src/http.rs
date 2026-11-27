//! The server's HTTP API, with a person's token.

use std::time::Duration;

use rtveli_core::{Command, Outcome};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{Link, RemoteError};

/// The longest a request may take. Commands answer as soon as the core took them, not when
/// agents finish.
const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub(crate) struct Http {
    link: Link,
    agent: ureq::Agent,
}

/// `POST /api/command`'s answer.
#[derive(Deserialize)]
struct Answer {
    outcome: Outcome,
}

impl Http {
    pub fn new(link: Link) -> Http {
        let agent =
            ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(TIMEOUT)).build().into();
        Http { link, agent }
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, RemoteError> {
        let request = self.agent.get(format!("{}{path}", self.link.server)).header("Authorization", self.bearer());
        self.read(request.call())
    }

    /// `GET path`, or `None` when the server says it isn't there (a deleted thread).
    pub fn get_found<T: DeserializeOwned>(&self, path: &str) -> Result<Option<T>, RemoteError> {
        let request = self.agent.get(format!("{}{path}", self.link.server)).header("Authorization", self.bearer());
        let response = request.call();
        if let Ok(found) = &response
            && found.status() == ureq::http::StatusCode::NOT_FOUND
        {
            return Ok(None);
        }
        self.read(response).map(Some)
    }

    /// `GET path?key=value`, the value encoded.
    pub fn get_with<T: DeserializeOwned>(&self, path: &str, key: &str, value: &str) -> Result<T, RemoteError> {
        let request = self
            .agent
            .get(format!("{}{path}", self.link.server))
            .query(key, value)
            .header("Authorization", self.bearer());
        self.read(request.call())
    }

    /// `POST path?key=value` with `bytes` as the body.
    pub fn post_bytes<T: DeserializeOwned>(
        &self,
        path: &str,
        key: &str,
        value: &str,
        bytes: &[u8],
    ) -> Result<T, RemoteError> {
        let request = self
            .agent
            .post(format!("{}{path}", self.link.server))
            .query(key, value)
            .header("Authorization", self.bearer())
            .header("Content-Type", "application/octet-stream");
        self.read(request.send(bytes))
    }

    /// `POST path` with `body` as JSON.
    pub fn post_json<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> Result<T, RemoteError> {
        let request = self.agent.post(format!("{}{path}", self.link.server)).header("Authorization", self.bearer());
        self.read(request.send_json(body))
    }

    pub fn delete<T: DeserializeOwned>(&self, path: &str) -> Result<T, RemoteError> {
        let request = self.agent.delete(format!("{}{path}", self.link.server)).header("Authorization", self.bearer());
        self.read(request.call())
    }

    pub fn command(&self, command: &Command) -> Result<Outcome, RemoteError> {
        let request =
            self.agent.post(format!("{}/api/command", self.link.server)).header("Authorization", self.bearer());
        self.read::<Answer>(request.send_json(command)).map(|a| a.outcome)
    }

    /// `GET path` as bytes, up to `limit` of them: a file.
    pub fn get_bytes(&self, path: &str, limit: u64) -> Result<Vec<u8>, RemoteError> {
        let unreachable = |reason: String| RemoteError::Unreachable { server: self.link.host().to_string(), reason };
        let request = self.agent.get(format!("{}{path}", self.link.server)).header("Authorization", self.bearer());
        let mut response = request.call().map_err(|e| unreachable(e.to_string()))?;
        let status = response.status();
        if status.is_success() {
            return response
                .body_mut()
                .with_config()
                .limit(limit)
                .read_to_vec()
                .map_err(|e| unreachable(e.to_string()));
        }
        let body: serde_json::Value = response.body_mut().read_json().unwrap_or_default();
        match body["error"].as_str() {
            Some(error) => Err(RemoteError::Refused(error.to_string())),
            None => Err(unreachable(format!("it answered {status}"))),
        }
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.link.token)
    }

    /// A successful answer's body, or the server's own reason for refusing.
    fn read<T: DeserializeOwned>(
        &self,
        response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<T, RemoteError> {
        let unreachable = |reason: String| RemoteError::Unreachable { server: self.link.host().to_string(), reason };
        let mut response = response.map_err(|e| unreachable(e.to_string()))?;
        let status = response.status();
        if status.is_success() {
            return response.body_mut().read_json().map_err(|e| unreachable(format!("unexpected answer ({e})")));
        }
        let body: serde_json::Value = response.body_mut().read_json().unwrap_or_default();
        match body["error"].as_str() {
            Some(error) => Err(RemoteError::Refused(error.to_string())),
            None => Err(unreachable(format!("it answered {status}"))),
        }
    }
}
