//! Following the pull requests Rtveli opened. Every so often, off the core's thread, `gh` says
//! how each open one stands. Failing checks on a commit the agent wasn't told of yet send its
//! task back to Doing, and the agent is asked to fix them and push; checks passing again, a merge
//! or a close are said in its chat. A merge also finishes the task.

use std::path::PathBuf;
use std::process::Command as Process;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rtveli_model::{AgentId, Author, Checks, PullReport, PullRequest, PullState, TaskStatus, Timestamp, pull_number};

use super::Core;
use crate::command::CoreError;

/// How often open pull requests are asked about.
const FOLLOW_EVERY: Duration = Duration::from_secs(60);

type Answer = (AgentId, Result<PullReport, String>);

/// The pull requests followed, and the asking under way.
pub(super) struct Pulls {
    pub(super) open: std::collections::HashMap<AgentId, PullRequest>,
    /// The GitHub CLI: `gh`, or a stand-in in tests.
    gh: PathBuf,
    last: Option<Instant>,
    asking: bool,
    tx: mpsc::Sender<Answer>,
    rx: mpsc::Receiver<Answer>,
}

impl Default for Pulls {
    fn default() -> Pulls {
        let (tx, rx) = mpsc::channel();
        Pulls { open: Default::default(), gh: PathBuf::from("gh"), last: None, asking: false, tx, rx }
    }
}

impl Core {
    pub(super) fn load_pulls(&mut self) {
        match self.store.pull_requests() {
            Ok(pulls) => self.pulls.open = pulls.into_iter().map(|p| (p.agent, p)).collect(),
            Err(e) => tracing::warn!("could not read the pull requests followed: {e}"),
        }
    }

    /// Ask this program instead of `gh` (tests).
    pub fn set_gh(&mut self, program: PathBuf) {
        self.pulls.gh = program;
    }

    /// The agent's latest pull request, as last heard.
    pub fn pull_request(&self, agent: AgentId) -> Option<&PullRequest> {
        self.pulls.open.get(&agent)
    }

    /// Follow the pull request at `url` for the agent, with the task it has in review (or doing).
    pub fn follow_pull_request(&mut self, agent: AgentId, url: &str) -> Result<(), CoreError> {
        let number = pull_number(url).ok_or_else(|| CoreError::Io(format!("{url} isn't a pull request's address.")))?;
        let task = self
            .tasks()
            .iter()
            .filter(|t| t.spec.assignee == Some(agent) && matches!(t.status, TaskStatus::Review | TaskStatus::Doing))
            .max_by_key(|t| t.updated_at)
            .map(|t| t.id);
        let pull = PullRequest {
            agent,
            url: url.to_string(),
            number,
            task,
            state: PullState::Open,
            checks: Checks::None,
            failing: Vec::new(),
            head: String::new(),
            told: None,
        };
        self.store.save_pull_request(&pull)?;
        self.pulls.open.insert(agent, pull);
        // Ask about it at the next poll.
        self.pulls.last = None;
        Ok(())
    }

    /// Ask about the open pull requests at the next poll, not in a minute.
    pub fn check_pull_requests(&mut self) {
        self.pulls.last = None;
    }

    /// Take in what `gh` said, and ask again when it's time. `true` when something changed.
    pub(super) fn follow_pulls(&mut self) -> bool {
        let mut changed = false;
        while let Ok((agent, answer)) = self.pulls.rx.try_recv() {
            self.pulls.asking = false;
            match answer {
                Ok(report) => changed |= self.heard(agent, report),
                Err(e) => tracing::warn!(agent = %agent, "could not ask about a pull request: {e}"),
            }
        }
        let open: Vec<(AgentId, String)> =
            self.pulls.open.values().filter(|p| p.state == PullState::Open).map(|p| (p.agent, p.url.clone())).collect();
        if open.is_empty() || self.pulls.asking || self.pulls.last.is_some_and(|t| t.elapsed() < FOLLOW_EVERY) {
            return changed;
        }
        self.pulls.last = Some(Instant::now());
        self.pulls.asking = true;
        let (gh, tx, wake) = (self.pulls.gh.clone(), self.pulls.tx.clone(), self.waker());
        let count = open.len();
        let started = std::thread::Builder::new().name("pull-requests".into()).spawn(move || {
            for (agent, url) in open {
                let _ = tx.send((agent, ask(&gh, &url)));
            }
            wake();
        });
        if let Err(e) = started {
            tracing::warn!("could not ask about {count} pull requests: {e}");
            self.pulls.asking = false;
        }
        changed
    }

    /// What `gh` said about the agent's pull request.
    fn heard(&mut self, agent: AgentId, report: PullReport) -> bool {
        let Some(pull) = self.pulls.open.get_mut(&agent) else { return false };
        let before = (pull.state, pull.checks);
        pull.state = report.state;
        pull.head.clone_from(&report.head);
        pull.checks = report.checks;
        pull.failing.clone_from(&report.failing);
        let failed_anew = pull.state == PullState::Open
            && pull.checks == Checks::Failing
            && pull.told.as_deref() != Some(pull.head.as_str());
        if failed_anew {
            pull.told = Some(pull.head.clone());
        }
        let pull = pull.clone();
        if let Err(e) = self.store.save_pull_request(&pull) {
            tracing::warn!("could not keep a pull request's state: {e}");
        }
        let n = pull.number;
        match (before.0, pull.state) {
            (PullState::Open, PullState::Merged) => {
                self.say(agent, format!("Pull request #{n} was merged."));
                if let Some(task) = pull.task {
                    let _ = self.move_task(task, TaskStatus::Done);
                }
            }
            (PullState::Open, PullState::Closed) => {
                self.say(agent, format!("Pull request #{n} was closed without merging."))
            }
            _ => {}
        }
        if failed_anew {
            self.checks_failed(&pull);
        } else if before.1 == Checks::Failing && pull.checks == Checks::Passing {
            self.say(agent, format!("Checks pass again on pull request #{n}."));
        }
        before != (pull.state, pull.checks) || failed_anew
    }

    /// Checks failed on a commit the agent wasn't told of: it's asked to fix them, in its chat,
    /// and the task goes back to Doing until that turn ends.
    fn checks_failed(&mut self, pull: &PullRequest) {
        let Some(channel) = self.direct_channel(pull.agent) else { return };
        let names = pull.failing.join(", ");
        let text = format!(
            "Checks failed on your pull request #{n} ({url}): {names}. See why with `gh pr checks {n}`, fix it on \
             your branch, then commit and push (`git push`): the pull request picks it up.",
            n = pull.number,
            url = pull.url
        );
        let posted = self.acting_as(Author::System, |core| core.post_from_actor(channel, &text, &[], None));
        let message = match posted {
            Ok((message, _)) => message,
            Err(e) => return tracing::warn!("could not ask for a fix: {e}"),
        };
        if let Some(task) = pull.task.and_then(|id| self.tasks.iter_mut().find(|t| t.id == id)) {
            task.status = TaskStatus::Doing;
            task.message = Some(message);
            task.updated_at = Timestamp::now();
            let task = task.clone();
            if let Err(e) = self.store.save_task(&task) {
                tracing::warn!("could not reopen a task: {e}");
            }
        }
    }
}

/// `gh pr view <url> --json state,headRefOid,statusCheckRollup`, read.
fn ask(gh: &PathBuf, url: &str) -> Result<PullReport, String> {
    let output = Process::new(gh)
        .args(["pr", "view", url, "--json", "state,headRefOid,statusCheckRollup"])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("gh failed").trim().to_string());
    }
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    PullReport::parse(&json).ok_or_else(|| "gh said something else".to_string())
}
