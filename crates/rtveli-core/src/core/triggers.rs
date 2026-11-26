//! What starts a workflow besides Run now and its schedule: its webhook being called (on a
//! server), or a new issue or pull request on GitHub, seen through the signed-in GitHub CLI.
//!
//! Each start brings fields (`{{trigger.title}}`) that the run keeps and its steps' texts are
//! filled with. One run at a time: what arrives while one is going, or while the workflow is
//! paused, starts nothing and is recorded as ignored, with why, among the workflow's latest
//! deliveries.
//!
//! GitHub is asked about once a minute per workflow, off the core's thread. A trigger watches
//! from when it was set (or its workflow resumed), so the first check starts nothing for what is
//! already there, and remembers the highest number it has seen, so a restart doesn't start runs
//! again. Something opened while Rtveli was closed still starts a run if it's under a day old.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command as Process, Stdio};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use rtveli_model::{
    Author, Delivery, DeliveryOutcome, GitHubEvent, GitHubItemFields, GitHubWatch, IgnoreReason, MAX_DELIVERY_BYTES,
    RunTrigger, Timestamp, Trigger, TriggerEvent, WatchProblem, WorkflowId, WorkflowSpec, event_from_payload,
    github_fields,
};
use rtveli_store::{StoreError, WatchMark};
use serde_json::Value;

use super::Core;
use super::people::{hash, new_token};
use crate::command::CoreError;

/// How often each GitHub trigger is checked.
const CHECK_EVERY: Duration = Duration::from_secs(60);

/// How many of the latest issues or pull requests one check reads.
const LIST_LIMIT: usize = 30;

/// Something opened longer ago than this, while Rtveli was closed, starts nothing.
const TOO_OLD_MS: i64 = 24 * 60 * 60 * 1000;

/// How long a new item without the label a trigger asks for is looked at again, in case the label
/// comes just after it was opened.
const LABEL_GRACE_MS: i64 = 10 * 60 * 1000;

/// The most such items one workflow keeps looking at.
const MAX_PENDING: usize = 30;

/// The longest one check may take; `gh` is stopped then.
const GH_TIMEOUT: Duration = Duration::from_secs(60);

/// What one check asks GitHub for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitHubQuery {
    /// `owner/name`.
    pub repo: String,
    pub event: GitHubEvent,
}

/// An issue or pull request, as a check lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitHubItem {
    pub number: u64,
    pub title: String,
    pub body: String,
    pub author: String,
    pub url: String,
    pub labels: Vec<String>,
    pub created_at: Timestamp,
    /// Not closed or merged yet.
    pub open: bool,
}

/// What lists a repository's latest issues or pull requests, newest or oldest first: the real one
/// runs the GitHub CLI; tests give their own.
pub type GitHubLister = Arc<dyn Fn(&GitHubQuery) -> Result<Vec<GitHubItem>, WatchProblem> + Send + Sync>;

/// A check's answer: for which workflow, with the trigger it was asked for.
type Heard = (WorkflowId, Trigger, Result<Vec<GitHubItem>, WatchProblem>);

/// GitHub triggers' checks: how each stands, when each was last asked, and those under way.
pub(super) struct Watches {
    state: HashMap<WorkflowId, GitHubWatch>,
    last: HashMap<WorkflowId, Instant>,
    asking: HashSet<WorkflowId>,
    /// New items without the label asked for, still open and new enough that it may yet come:
    /// looked at again on each check. In memory only.
    pending: HashMap<WorkflowId, BTreeSet<u64>>,
    lister: GitHubLister,
    tx: mpsc::Sender<Heard>,
    rx: mpsc::Receiver<Heard>,
}

impl Default for Watches {
    fn default() -> Watches {
        let (tx, rx) = mpsc::channel();
        let gh = PathBuf::from("gh");
        Watches {
            state: HashMap::new(),
            last: HashMap::new(),
            asking: HashSet::new(),
            pending: HashMap::new(),
            lister: Arc::new(move |query| list_with_gh(&gh, query, GH_TIMEOUT)),
            tx,
            rx,
        }
    }
}

impl Watches {
    /// Forget how the workflow's checks stood, and check it at the next poll.
    fn restart(&mut self, workflow: WorkflowId) {
        self.state.remove(&workflow);
        self.last.remove(&workflow);
    }
}

/// A delivery to a workflow's webhook, as the server got it.
#[derive(Clone, Copy, Debug)]
pub struct HookPost<'a> {
    /// Its `X-GitHub-Event` header, if it had one.
    pub github_event: Option<&'a str>,
    pub body: &'a [u8],
}

impl Core {
    // Reading

    /// The workflow's latest deliveries to its webhook, or items its GitHub trigger saw, newest
    /// first.
    pub fn deliveries(&self, workflow: WorkflowId) -> &[Delivery] {
        self.deliveries.get(&workflow).map_or(&[], Vec::as_slice)
    }

    /// How the workflow's GitHub trigger's checks stand; `None` without one.
    pub fn github_watch(&self, workflow: WorkflowId) -> Option<&GitHubWatch> {
        self.watches.state.get(&workflow)
    }

    /// List GitHub's issues and pull requests with this instead of the GitHub CLI (tests).
    pub fn set_github_lister(&mut self, lister: GitHubLister) {
        self.watches.lister = lister;
    }

    pub(super) fn load_deliveries(&mut self) -> Result<(), StoreError> {
        for workflow in &self.workflows {
            if matches!(workflow.spec.trigger, Some(Trigger::GitHub { .. })) {
                self.watches.state.insert(workflow.id, GitHubWatch::default());
            }
            let deliveries = self.store.deliveries(workflow.id)?;
            if !deliveries.is_empty() {
                self.deliveries.insert(workflow.id, deliveries);
            }
        }
        Ok(())
    }

    // Changing

    /// Set up what the workflow's new trigger needs, and put away what its old one had. `before`
    /// is the workflow as it was (`None`: new; deleting passes `after: None`). Returns the token
    /// of a webhook address made now, which is never shown again.
    pub(super) fn trigger_changed(
        &mut self,
        workflow: WorkflowId,
        before: Option<&WorkflowSpec>,
        after: Option<&WorkflowSpec>,
    ) -> Result<Option<String>, CoreError> {
        let old = before.and_then(|s| s.trigger.as_ref());
        let new = after.and_then(|s| s.trigger.as_ref());
        let kind = |t: Option<&Trigger>| t.map(std::mem::discriminant);
        let repo = |t: Option<&Trigger>| match t {
            Some(Trigger::GitHub { repo, .. }) => Some(repo.clone()),
            _ => None,
        };
        if kind(old) != kind(new) || repo(old) != repo(new) {
            // What was delivered was for the old trigger.
            self.store.clear_deliveries(workflow)?;
            self.deliveries.remove(&workflow);
        }
        let mut token = None;
        match new {
            Some(Trigger::Webhook {}) => {
                if !matches!(old, Some(Trigger::Webhook {})) || !self.store.has_workflow_hook(workflow)? {
                    token = Some(self.new_hook_token(workflow)?);
                }
            }
            _ if matches!(old, Some(Trigger::Webhook {})) => self.store.delete_workflow_hook(workflow)?,
            _ => {}
        }
        match new {
            Some(Trigger::GitHub { repo, event, .. }) => {
                let now = Timestamp::now();
                let enabled = after.is_some_and(|a| a.enabled);
                let resumed = enabled && before.is_some_and(|b| !b.enabled);
                let same_place =
                    matches!(old, Some(Trigger::GitHub { repo: r, event: e, .. }) if r == repo && e == event);
                let stored = self.store.watch(workflow)?;
                // The same repository and event (only the label changed, or nothing): it watches
                // on from where it was. Anything else watches from now, so what is already there
                // starts nothing.
                let mut mark = stored.filter(|_| same_place).unwrap_or(WatchMark {
                    since: now,
                    seen_up_to: None,
                    paused_at: None,
                });
                if !enabled {
                    mark.paused_at = mark.paused_at.or(Some(now));
                } else if let Some(paused) = mark.paused_at.take()
                    && now.0 - paused.0 >= TOO_OLD_MS
                {
                    // Paused for a day or more: what was opened meanwhile is too old to start
                    // anything anyway. Under a day, it starts runs as if Rtveli had been closed.
                    mark.since = now;
                }
                if stored != Some(mark) {
                    self.store.set_watch(workflow, &mark)?;
                }
                if old != new || resumed {
                    self.watches.restart(workflow);
                }
                self.watches.state.entry(workflow).or_default();
            }
            _ => {
                if matches!(old, Some(Trigger::GitHub { .. })) {
                    self.store.delete_watch(workflow)?;
                }
                self.watches.restart(workflow);
                self.watches.pending.remove(&workflow);
            }
        }
        if after.is_none() {
            self.deliveries.remove(&workflow);
        }
        Ok(token)
    }

    /// A new address for the workflow's webhook; the old one stops working at once. Returns its
    /// token, which is never shown again.
    pub(super) fn renew_workflow_hook(&mut self, workflow: WorkflowId) -> Result<String, CoreError> {
        let flow = self.workflow(workflow).ok_or(StoreError::NoSuchWorkflow(workflow))?;
        if !matches!(flow.spec.trigger, Some(Trigger::Webhook {})) {
            return Err(CoreError::NotAWebhook { name: flow.name().to_string() });
        }
        self.new_hook_token(workflow)
    }

    fn new_hook_token(&mut self, workflow: WorkflowId) -> Result<String, CoreError> {
        let token = new_token()?;
        self.store.set_workflow_hook(workflow, &hash(&token))?;
        tracing::info!(workflow = %workflow, "workflow webhook address made");
        Ok(token)
    }

    /// Check the workflow's GitHub trigger at the next poll, not in a minute.
    pub(super) fn check_github_now(&mut self, workflow: WorkflowId) -> Result<(), CoreError> {
        let flow = self.workflow(workflow).ok_or(StoreError::NoSuchWorkflow(workflow))?;
        if !matches!(flow.spec.trigger, Some(Trigger::GitHub { .. })) {
            return Err(CoreError::NotOnGitHub { name: flow.name().to_string() });
        }
        self.watches.last.remove(&workflow);
        Ok(())
    }

    /// Whether `token` is the workflow's webhook address: to turn away a wrong one without
    /// changing anything.
    pub fn knows_workflow_hook(&self, workflow: WorkflowId, token: &str) -> bool {
        self.workflow(workflow).is_some_and(|w| matches!(w.spec.trigger, Some(Trigger::Webhook {})))
            && matches!(self.store.workflow_by_hook(&hash(token)), Ok(Some(found)) if found == workflow)
    }

    /// Someone posted to the workflow's webhook address with `token`: start a run with the
    /// fields it brings, or record why not. Either way it is kept among the workflow's latest
    /// deliveries. An address that isn't the workflow's is refused, and nothing is kept.
    pub fn workflow_hook(
        &mut self,
        workflow: WorkflowId,
        token: &str,
        post: HookPost<'_>,
    ) -> Result<Delivery, CoreError> {
        let flow = self
            .workflow(workflow)
            .filter(|w| matches!(w.spec.trigger, Some(Trigger::Webhook {})))
            .cloned()
            .ok_or(CoreError::NoSuchWorkflowHook)?;
        if self.store.workflow_by_hook(&hash(token))? != Some(workflow) {
            return Err(CoreError::NoSuchWorkflowHook);
        }
        let event = if post.body.len() > MAX_DELIVERY_BYTES {
            Err(IgnoreReason::TooBig)
        } else {
            match serde_json::from_slice::<Value>(post.body) {
                Ok(payload) => event_from_payload(post.github_event, &payload),
                Err(_) => Err(IgnoreReason::NotJson),
            }
        };
        let delivery = match event {
            Ok(event) => {
                let keys = event.fields.keys().cloned().collect();
                let summary = event.summary.clone();
                let outcome = self.start_from(workflow, flow.spec.enabled, RunTrigger::Webhook, event)?;
                Delivery { at: Timestamp::now(), outcome, summary, keys }
            }
            Err(reason) => Delivery {
                at: Timestamp::now(),
                outcome: DeliveryOutcome::Ignored { reason },
                summary: String::new(),
                keys: Vec::new(),
            },
        };
        if let DeliveryOutcome::Ignored { reason } = &delivery.outcome {
            tracing::info!(workflow = %workflow, why = reason.describe(), "workflow webhook delivery ignored");
        }
        self.keep_delivery(workflow, &delivery);
        Ok(delivery)
    }

    /// Start a run of the workflow from its trigger, unless it's paused or already running.
    /// Errors other than those are the store's.
    fn start_from(
        &mut self,
        workflow: WorkflowId,
        enabled: bool,
        trigger: RunTrigger,
        event: TriggerEvent,
    ) -> Result<DeliveryOutcome, CoreError> {
        let reason = if !enabled {
            IgnoreReason::Paused
        } else if self.active_run(workflow).is_some() {
            IgnoreReason::RunGoing
        } else {
            // Started by Rtveli itself: no person asked.
            let run = self.acting_as(Author::System, |core| core.start_run(workflow, trigger, Some(event), None));
            self.flush();
            return match run {
                Ok(run) => Ok(DeliveryOutcome::Started { run }),
                Err(CoreError::WorkflowBusy { .. }) => Ok(DeliveryOutcome::Ignored { reason: IgnoreReason::RunGoing }),
                Err(e) => Err(e),
            };
        };
        Ok(DeliveryOutcome::Ignored { reason })
    }

    fn keep_delivery(&mut self, workflow: WorkflowId, delivery: &Delivery) {
        if let Err(e) = self.store.add_delivery(workflow, delivery) {
            tracing::warn!(workflow = %workflow, "could not keep a workflow's delivery: {e}");
        }
        let kept = self.deliveries.entry(workflow).or_default();
        kept.insert(0, delivery.clone());
        kept.truncate(rtveli_model::DELIVERIES_KEPT);
    }

    // GitHub

    /// Take in what GitHub said, and ask again about each trigger whose time has come. `true`
    /// when something changed.
    pub(super) fn watch_github(&mut self) -> bool {
        let mut changed = false;
        while let Ok((workflow, trigger, answer)) = self.watches.rx.try_recv() {
            self.watches.asking.remove(&workflow);
            changed |= self.heard_github(workflow, &trigger, answer);
        }
        let due: Vec<(WorkflowId, Trigger, GitHubQuery)> = self
            .workflows
            .iter()
            .filter(|w| w.spec.enabled)
            .filter_map(|w| match &w.spec.trigger {
                Some(trigger @ Trigger::GitHub { repo, event, .. }) => {
                    Some((w.id, trigger.clone(), GitHubQuery { repo: repo.clone(), event: *event }))
                }
                _ => None,
            })
            .filter(|(id, ..)| {
                !self.watches.asking.contains(id)
                    && self.watches.last.get(id).is_none_or(|t| t.elapsed() >= CHECK_EVERY)
            })
            .collect();
        for (workflow, trigger, query) in due {
            self.watches.last.insert(workflow, Instant::now());
            self.watches.asking.insert(workflow);
            let (lister, tx, wake) = (self.watches.lister.clone(), self.watches.tx.clone(), self.waker());
            let started = std::thread::Builder::new().name("github-watch".into()).spawn(move || {
                let _ = tx.send((workflow, trigger, lister(&query)));
                wake();
            });
            if let Err(e) = started {
                tracing::warn!(workflow = %workflow, "could not check GitHub: {e}");
                self.watches.asking.remove(&workflow);
            }
        }
        changed
    }

    /// What a check for the workflow's `trigger` found. Dropped if the workflow has another
    /// trigger now, or is paused: what it would start no longer applies.
    fn heard_github(
        &mut self,
        workflow: WorkflowId,
        trigger: &Trigger,
        answer: Result<Vec<GitHubItem>, WatchProblem>,
    ) -> bool {
        let Some(flow) = self.workflow(workflow).filter(|w| w.spec.enabled && w.spec.trigger.as_ref() == Some(trigger))
        else {
            return false;
        };
        let Trigger::GitHub { repo, label, .. } = trigger else { return false };
        let (name, repo) = (flow.name().to_string(), repo.clone());
        let mut items = match answer {
            Ok(items) => items,
            Err(problem) => {
                tracing::info!(workflow = %workflow, %repo, problem = problem.describe(&repo), "GitHub check failed");
                let watch = self.watches.state.entry(workflow).or_default();
                let changed = watch.problem.as_ref() != Some(&problem);
                watch.problem = Some(problem);
                return changed;
            }
        };
        let now = Timestamp::now();
        self.watches.state.insert(workflow, GitHubWatch { checked_at: Some(now), problem: None });
        let mark = match self.store.watch(workflow) {
            Ok(Some(mark)) => mark,
            Ok(None) => WatchMark { since: now, seen_up_to: None, paused_at: None },
            Err(e) => {
                tracing::warn!(workflow = %workflow, "could not read how far GitHub was seen: {e}");
                return true;
            }
        };
        let (since, mut seen) = (mark.since, mark.seen_up_to);
        let mut pending = self.watches.pending.remove(&workflow).unwrap_or_default();
        // One that dropped off the latest list is let go.
        pending.retain(|n| items.iter().any(|item| item.number == *n));
        items.sort_by_key(|item| item.number);
        for item in items {
            let again = pending.remove(&item.number);
            if !again && seen.is_some_and(|s| item.number <= s) {
                continue;
            }
            seen = Some(seen.map_or(item.number, |s| s.max(item.number)));
            if item.created_at.0 < since.0 || item.created_at.0 < now.0 - TOO_OLD_MS {
                continue;
            }
            let fields = GitHubItemFields {
                number: Some(item.number),
                title: item.title.clone(),
                body: item.body.clone(),
                author: item.author.clone(),
                url: item.url.clone(),
                labels: item.labels.clone(),
                repo: repo.clone(),
            };
            let event = github_fields(RunTrigger::GitHub, &fields);
            let summary = event.summary.clone();
            let wanted = label.as_ref().is_none_or(|l| item.labels.iter().any(|have| have.eq_ignore_ascii_case(l)));
            let young = item.open && now.0 - item.created_at.0 < LABEL_GRACE_MS;
            if !wanted && young && pending.len() < MAX_PENDING {
                // Labels often come a moment after an item is opened: look again next time.
                pending.insert(item.number);
                continue;
            }
            let outcome = match label {
                Some(label) if !wanted => {
                    Ok(DeliveryOutcome::Ignored { reason: IgnoreReason::NoLabel { label: label.clone() } })
                }
                _ => self.start_from(workflow, true, RunTrigger::GitHub, event),
            };
            match outcome {
                Ok(outcome) => {
                    let delivery = Delivery { at: now, outcome, summary, keys: Vec::new() };
                    self.keep_delivery(workflow, &delivery);
                }
                Err(e) => tracing::error!(workflow = %workflow, name, "a run from GitHub failed to start: {e}"),
            }
        }
        if !pending.is_empty() {
            self.watches.pending.insert(workflow, pending);
        }
        if seen != mark.seen_up_to
            && let Err(e) = self.store.set_watch(workflow, &WatchMark { seen_up_to: seen, ..mark })
        {
            tracing::warn!(workflow = %workflow, "could not keep how far GitHub was seen: {e}");
        }
        true
    }
}

/// The repository's latest issues or pull requests, through the GitHub CLI at `gh`, stopping it
/// after `timeout`.
fn list_with_gh(gh: &PathBuf, query: &GitHubQuery, timeout: Duration) -> Result<Vec<GitHubItem>, WatchProblem> {
    let what = match query.event {
        GitHubEvent::IssueOpened => "issue",
        GitHubEvent::PullRequestOpened => "pr",
    };
    let limit = LIST_LIMIT.to_string();
    let mut command = Process::new(gh);
    command
        .args([what, "list", "--repo", &query.repo, "--state", "all", "--limit", &limit])
        .args(["--json", "number,title,body,url,author,labels,createdAt,state"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => WatchProblem::GhMissing,
        _ => WatchProblem::Failed { why: format!("couldn't run the GitHub CLI: {e}") },
    })?;
    // Read both pipes as it writes, so a long list can't fill one and stall it.
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            bytes
        })
    };
    let stdout = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let stderr = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                // Its readers end when the pipes close; nothing waits for them.
                return Err(WatchProblem::TimedOut);
            }
            Err(e) => return Err(WatchProblem::Failed { why: e.to_string() }),
        }
    };
    let (stdout, stderr) = (stdout.join().unwrap_or_default(), stderr.join().unwrap_or_default());
    if !status.success() {
        return Err(gh_problem(status.code(), &String::from_utf8_lossy(&stderr)));
    }
    let listed: Value = serde_json::from_slice(&stdout).map_err(|e| WatchProblem::Failed { why: e.to_string() })?;
    Ok(read_items(&listed))
}

/// What a failed `gh` run means: exit code 4 is GitHub's CLI asking to sign in.
fn gh_problem(code: Option<i32>, stderr: &str) -> WatchProblem {
    let lower = stderr.to_lowercase();
    if code == Some(4) || lower.contains("gh auth login") || lower.contains("not logged in") {
        WatchProblem::SignedOut
    } else if lower.contains("could not resolve to a repository") {
        WatchProblem::RepoNotFound
    } else {
        let why = stderr.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("gh failed");
        WatchProblem::Failed { why: why.to_string() }
    }
}

/// `gh issue list --json …` or `gh pr list --json …`, read. Items it can't read are left out.
fn read_items(listed: &Value) -> Vec<GitHubItem> {
    let text =
        |item: &Value, pointer: &str| item.pointer(pointer).and_then(Value::as_str).unwrap_or_default().to_string();
    listed
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let number = item.get("number").and_then(Value::as_u64)?;
                    let created = item.get("createdAt").and_then(Value::as_str)?;
                    let created_at = created.parse::<jiff::Timestamp>().ok()?.as_millisecond();
                    let labels = item
                        .get("labels")
                        .and_then(Value::as_array)
                        .map(|l| {
                            l.iter().filter_map(|l| l.get("name").and_then(Value::as_str).map(String::from)).collect()
                        })
                        .unwrap_or_default();
                    Some(GitHubItem {
                        number,
                        title: text(item, "/title"),
                        body: text(item, "/body"),
                        author: text(item, "/author/login"),
                        url: text(item, "/url"),
                        labels,
                        created_at: Timestamp(created_at),
                        open: item.get("state").and_then(Value::as_str).is_none_or(|s| s == "OPEN"),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_failed_gh_says_what_went_wrong() {
        assert_eq!(
            gh_problem(Some(4), "To get started with GitHub CLI, please run:  gh auth login"),
            WatchProblem::SignedOut
        );
        assert_eq!(gh_problem(Some(1), "You are not logged into any GitHub hosts."), WatchProblem::SignedOut);
        assert_eq!(
            gh_problem(Some(1), "GraphQL: Could not resolve to a Repository with the name 'a/b'. (repository)"),
            WatchProblem::RepoNotFound
        );
        assert_eq!(
            gh_problem(Some(1), "\nHTTP 502: Bad gateway\n\n"),
            WatchProblem::Failed { why: "HTTP 502: Bad gateway".into() }
        );
    }

    #[test]
    fn a_missing_gh_is_said() {
        let query = GitHubQuery { repo: "a/b".into(), event: GitHubEvent::IssueOpened };
        let missing = list_with_gh(&PathBuf::from("/no/such/gh-program"), &query, GH_TIMEOUT);
        assert_eq!(missing, Err(WatchProblem::GhMissing));
    }

    #[cfg(unix)]
    #[test]
    fn a_gh_that_hangs_is_stopped_and_said() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let gh = dir.path().join("gh");
        std::fs::write(&gh, "#!/bin/sh\nexec sleep 30\n").unwrap_or_else(|e| panic!("{e}"));
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap_or_else(|e| panic!("{e}"));
        let query = GitHubQuery { repo: "a/b".into(), event: GitHubEvent::IssueOpened };
        let started = Instant::now();
        assert_eq!(list_with_gh(&gh, &query, Duration::from_millis(200)), Err(WatchProblem::TimedOut));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(WatchProblem::TimedOut.describe("a/b"), "Checking GitHub took too long.");
    }

    #[test]
    fn gh_lists_read_as_items() {
        let listed = json!([
            { "number": 42, "title": "Fix the booking time", "body": "UTC", "url": "https://github.com/a/b/issues/42",
              "author": { "login": "nino" }, "labels": [{ "name": "bug" }], "createdAt": "2026-11-26T10:00:00Z",
              "state": "CLOSED" },
            { "number": 41, "title": "No date" }
        ]);
        let items = read_items(&listed);
        assert_eq!(items.len(), 1, "one without a date is left out");
        assert_eq!(
            (items[0].number, items[0].author.as_str(), items[0].labels.clone(), items[0].created_at, items[0].open),
            (42, "nino", vec!["bug".to_string()], Timestamp(1_795_687_200_000), false)
        );
    }
}
