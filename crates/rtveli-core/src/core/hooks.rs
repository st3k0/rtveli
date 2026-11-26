//! Tasks from outside: webhooks (anything that posts JSON, GitHub's issue events among them) and
//! the open issues of an agent's GitHub repository.

use std::process::Command as Process;

use rtveli_model::{AgentId, Author, Hook, HookId, HookSpec, TaskId, TaskSpec, task_from_payload};
use serde_json::Value;

use super::Core;
use super::people::{hash, new_token};
use crate::CoreError;

/// The most issues one import takes.
const IMPORT_LIMIT: usize = 100;

impl Core {
    pub fn hooks(&self) -> &[Hook] {
        &self.hooks
    }

    /// Make a webhook. Returns it and the token in its address, which is never shown again.
    pub(super) fn create_hook(&mut self, spec: &HookSpec) -> Result<(HookId, String), CoreError> {
        let spec = HookSpec { name: spec.name.trim().to_string(), ..spec.clone() };
        if spec.name.is_empty() || spec.name.chars().count() > 60 {
            return Err(CoreError::BadHook);
        }
        if let Some(agent) = spec.assignee {
            self.agent(agent).ok_or(rtveli_store::StoreError::NoSuchAgent(agent))?;
        }
        if let Some(channel) = spec.channel {
            self.channel(channel).ok_or(rtveli_store::StoreError::NoSuchChannel(channel))?;
        }
        let token = new_token()?;
        let hook = self.store.create_hook(&spec, &hash(&token))?;
        let id = hook.id;
        self.hooks.push(hook);
        Ok((id, token))
    }

    pub(super) fn delete_hook(&mut self, hook: HookId) -> Result<(), CoreError> {
        self.store.delete_hook(hook)?;
        self.hooks.retain(|h| h.id != hook);
        Ok(())
    }

    /// Whether `token` is a webhook's address: to turn away a wrong one without changing anything.
    pub fn knows_hook(&self, token: &str) -> bool {
        matches!(self.store.hook_by_token(&hash(token)), Ok(Some(_)))
    }

    /// A webhook was posted `payload`: put the task it asks for on the board (and start it, if
    /// the hook says so). `None` when the payload asks for nothing (GitHub's ping, a closed issue).
    /// The same source twice (a delivery GitHub sends again) is the task already there.
    pub fn hook_task(&mut self, token: &str, payload: &Value) -> Result<Option<TaskId>, CoreError> {
        let hook = self.store.hook_by_token(&hash(token))?.ok_or(CoreError::NoSuchHook)?;
        let Some((title, notes, source)) = task_from_payload(payload) else { return Ok(None) };
        if let Some(task) =
            source.as_ref().and_then(|s| self.tasks().iter().find(|t| t.spec.source.as_ref() == Some(s)))
        {
            return Ok(Some(task.id));
        }
        let spec = TaskSpec {
            title: clip(title.lines().next().unwrap_or_default(), TaskSpec::MAX_TITLE),
            notes: clip(&notes, TaskSpec::MAX_NOTES),
            assignee: hook.spec.assignee,
            channel: hook.spec.channel,
            source,
        };
        let title = spec.title.clone();
        let task = self.create_task(&spec)?;
        self.log_as(
            &format!("Webhook \u{201c}{}\u{201d}", hook.spec.name),
            rtveli_model::ActivityKind::Webhook,
            format!("Put task #{} on the board: {title}", task.0),
        );
        if hook.spec.start && hook.spec.assignee.is_some() {
            // Posted by Rtveli itself: no person asked.
            let previous = std::mem::replace(&mut self.actor, Author::System);
            let started = self.start_task(task);
            self.actor = previous;
            started?;
            self.flush();
        }
        Ok(Some(task))
    }

    /// Put the open issues of the GitHub repository the agent works in on the board, for that
    /// agent, through the signed-in GitHub CLI. Issues already there are left alone. Returns how
    /// many were added.
    pub(super) fn import_issues(&mut self, agent: AgentId) -> Result<usize, CoreError> {
        let agent = self.agent(agent).cloned().ok_or(rtveli_store::StoreError::NoSuchAgent(agent))?;
        let output = Process::new("gh")
            .args([
                "issue",
                "list",
                "--state",
                "open",
                "--limit",
                &IMPORT_LIMIT.to_string(),
                "--json",
                "number,title,body,url",
            ])
            .current_dir(self.place_of(&agent))
            .output()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => CoreError::Io(
                    "The GitHub CLI (gh) isn't installed. Install it and run `gh auth login`, then import again."
                        .into(),
                ),
                _ => CoreError::Io(format!("Could not run the GitHub CLI: {e}")),
            })?;
        if !output.status.success() {
            let why = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(CoreError::Io(format!("The GitHub CLI couldn't list the issues: {why}")));
        }
        let issues: Vec<Value> = serde_json::from_slice(&output.stdout).map_err(|e| CoreError::Io(e.to_string()))?;
        let mut added = 0;
        for issue in issues {
            let payload = serde_json::json!({ "action": "opened", "issue": {
                "number": issue["number"], "title": issue["title"], "body": issue["body"], "html_url": issue["url"] } });
            let Some((title, notes, source)) = task_from_payload(&payload) else { continue };
            if self.tasks().iter().any(|t| t.spec.source.is_some() && t.spec.source == source) {
                continue;
            }
            let spec = TaskSpec {
                title: clip(&title, TaskSpec::MAX_TITLE),
                notes: clip(&notes, TaskSpec::MAX_NOTES),
                assignee: Some(agent.id),
                channel: None,
                source,
            };
            self.create_task(&spec)?;
            added += 1;
        }
        Ok(added)
    }
}

/// At most `max` characters, ending in an ellipsis when cut.
fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(max - 1).collect();
    cut.push('…');
    cut
}
