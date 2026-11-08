//! A pull request Rtveli opened for an agent's branch, followed until it's merged or closed:
//! its state and its checks, as GitHub reports them.

use serde::{Deserialize, Serialize};

use crate::{AgentId, TaskId};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    pub agent: AgentId,
    pub url: String,
    pub number: u64,
    /// The task the agent had in review when it was opened: failing checks send it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<TaskId>,
    pub state: PullState,
    pub checks: Checks,
    /// The checks that failed, by name, while `checks` is failing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failing: Vec<String>,
    /// The commit the checks are for.
    #[serde(default)]
    pub head: String,
    /// The commit whose failure the agent was already told of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub told: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullState {
    Open,
    Merged,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Checks {
    /// None reported (yet).
    None,
    Pending,
    Passing,
    Failing,
}

/// How a pull request stands, as `gh pr view --json state,headRefOid,statusCheckRollup` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullReport {
    pub state: PullState,
    pub head: String,
    pub checks: Checks,
    pub failing: Vec<String>,
}

impl PullReport {
    /// Read `gh`'s JSON. Check runs (Actions) have a status and a conclusion; commit statuses
    /// (other CI) a state. A cancelled or timed-out run counts as failing; skipped and neutral
    /// ones don't count.
    pub fn parse(json: &serde_json::Value) -> Option<PullReport> {
        let state = match json["state"].as_str()? {
            "OPEN" => PullState::Open,
            "MERGED" => PullState::Merged,
            _ => PullState::Closed,
        };
        let head = json["headRefOid"].as_str().unwrap_or_default().to_string();
        let (mut failing, mut pending, mut counted) = (Vec::new(), false, 0);
        for check in json["statusCheckRollup"].as_array().into_iter().flatten() {
            let name = check["name"].as_str().or_else(|| check["context"].as_str()).unwrap_or("a check").to_string();
            let outcome = match check["__typename"].as_str() {
                Some("StatusContext") => check["state"].as_str().unwrap_or_default(),
                _ if check["status"].as_str().is_some_and(|s| s != "COMPLETED") => "PENDING",
                _ => check["conclusion"].as_str().unwrap_or_default(),
            };
            match outcome {
                "SKIPPED" | "NEUTRAL" => continue,
                "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => {
                    failing.push(name)
                }
                "SUCCESS" => {}
                _ => pending = true,
            }
            counted += 1;
        }
        let checks = if !failing.is_empty() {
            Checks::Failing
        } else if pending {
            Checks::Pending
        } else if counted > 0 {
            Checks::Passing
        } else {
            Checks::None
        };
        Some(PullReport { state, head, checks, failing })
    }
}

/// The pull request's number, from its address: `…/pull/12` → 12.
pub fn pull_number(url: &str) -> Option<u64> {
    url.trim_end_matches('/').rsplit('/').next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn checks_read_as_failing_pending_or_passing() {
        let report = |rollup: serde_json::Value| {
            PullReport::parse(&json!({ "state": "OPEN", "headRefOid": "abc", "statusCheckRollup": rollup })).unwrap()
        };
        let run = |name: &str, status: &str, conclusion: &str| json!({ "__typename": "CheckRun", "name": name, "status": status, "conclusion": conclusion });
        let failing = report(json!([
            run("test", "COMPLETED", "FAILURE"),
            run("lint", "COMPLETED", "SUCCESS"),
            { "__typename": "StatusContext", "context": "ci/circle", "state": "ERROR" },
        ]));
        assert_eq!(
            (failing.checks, failing.failing),
            (Checks::Failing, vec!["test".to_string(), "ci/circle".to_string()])
        );
        assert_eq!(
            report(json!([run("test", "IN_PROGRESS", ""), run("lint", "COMPLETED", "SUCCESS")])).checks,
            Checks::Pending
        );
        assert_eq!(
            report(json!([run("test", "COMPLETED", "SUCCESS"), run("docs", "COMPLETED", "SKIPPED")])).checks,
            Checks::Passing
        );
        assert_eq!(report(json!([])).checks, Checks::None);
        let merged = PullReport::parse(&json!({ "state": "MERGED", "headRefOid": "def" })).unwrap();
        assert_eq!((merged.state, merged.checks), (PullState::Merged, Checks::None));
        assert_eq!(pull_number("https://github.com/acme/app/pull/12"), Some(12));
        assert_eq!(pull_number("not a pull request"), None);
    }
}
