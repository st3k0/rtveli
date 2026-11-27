//! The workspace's activity log: what people (and rules and webhooks) decided, and who.

use serde::{Deserialize, Serialize};

use crate::Timestamp;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ActivityId(pub i64);

/// One thing done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    pub id: ActivityId,
    pub at: Timestamp,
    /// Who did it, as named then: a person, "You" at this computer, a rule or a webhook.
    pub who: String,
    pub kind: ActivityKind,
    /// What, in a line: "Allow once: Run `cargo test` (Ada, #launch)".
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    /// A permission question answered, by a person or a rule.
    Permission,
    /// A workflow's approval given or refused.
    Approval,
    /// A branch reviewed, merged, discarded, or opened as a pull request.
    Review,
    Merge,
    Discard,
    PullRequest,
    /// Someone invited or removed.
    Invite,
    Removal,
    /// A webhook put a task on the board.
    Webhook,
    /// A secret set, scoped, renamed or deleted (never its value).
    Secret,
}

impl ActivityKind {
    pub const ALL: [ActivityKind; 10] = [
        ActivityKind::Permission,
        ActivityKind::Approval,
        ActivityKind::Review,
        ActivityKind::Merge,
        ActivityKind::Discard,
        ActivityKind::PullRequest,
        ActivityKind::Invite,
        ActivityKind::Removal,
        ActivityKind::Webhook,
        ActivityKind::Secret,
    ];

    /// Its name in JSON, the database and CSV: `pull_request`.
    pub fn id(self) -> &'static str {
        match self {
            ActivityKind::Permission => "permission",
            ActivityKind::Approval => "approval",
            ActivityKind::Review => "review",
            ActivityKind::Merge => "merge",
            ActivityKind::Discard => "discard",
            ActivityKind::PullRequest => "pull_request",
            ActivityKind::Invite => "invite",
            ActivityKind::Removal => "removal",
            ActivityKind::Webhook => "webhook",
            ActivityKind::Secret => "secret",
        }
    }

    pub fn parse(id: &str) -> Option<ActivityKind> {
        ActivityKind::ALL.into_iter().find(|k| k.id() == id)
    }

    /// As a column reads it: "Pull request".
    pub fn label(self) -> &'static str {
        match self {
            ActivityKind::Permission => "Permission",
            ActivityKind::Approval => "Approval",
            ActivityKind::Review => "Review",
            ActivityKind::Merge => "Merge",
            ActivityKind::Discard => "Discard",
            ActivityKind::PullRequest => "Pull request",
            ActivityKind::Invite => "Invite",
            ActivityKind::Removal => "Removal",
            ActivityKind::Webhook => "Webhook",
            ActivityKind::Secret => "Secret",
        }
    }
}

/// The log as CSV, oldest first: `at` (UTC, RFC 3339), who, kind, what. Fields are quoted where
/// they need it, and a field that starts like a formula is kept from being read as one.
pub fn activity_csv(entries: &[Activity]) -> String {
    let mut out = String::from("at,who,kind,what\n");
    let mut sorted: Vec<&Activity> = entries.iter().collect();
    sorted.sort_by_key(|a| a.id);
    for entry in sorted {
        let at = rfc3339_utc(entry.at.0);
        let fields = [at.as_str(), entry.who.as_str(), entry.kind.id(), entry.text.as_str()];
        let line: Vec<String> = fields.iter().map(|f| csv_field(f)).collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    out
}

fn csv_field(text: &str) -> String {
    // Spreadsheets run a cell that starts with these as a formula.
    let text = if text.starts_with(['=', '+', '-', '@']) { format!("'{text}") } else { text.to_string() };
    if text.contains([',', '"', '\n', '\r']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text }
}

/// Milliseconds since 1970 as "2026-11-09T08:30:00Z", without a date library.
fn rfc3339_utc(millis: i64) -> String {
    let secs = millis.div_euclid(1000);
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (hour, minute, second) = (rest / 3600, (rest % 3600) / 60, rest % 60);
    // Days to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: i64, at: i64, who: &str, kind: ActivityKind, text: &str) -> Activity {
        Activity { id: ActivityId(id), at: Timestamp(at), who: who.into(), kind, text: text.into() }
    }

    #[test]
    fn csv_is_oldest_first_quoted_and_safe_for_spreadsheets() {
        let csv = activity_csv(&[
            entry(2, 1_794_200_000_000, "Nino", ActivityKind::Merge, "Merged rtveli/ada into main"),
            entry(1, 0, "A rule", ActivityKind::Permission, "Allow once: Run `cargo test, then lint`"),
            entry(3, 1_794_200_000_000, "=cmd", ActivityKind::Invite, "Invited \"Kim\""),
        ]);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], "at,who,kind,what");
        assert_eq!(lines[1], "1970-01-01T00:00:00Z,A rule,permission,\"Allow once: Run `cargo test, then lint`\"");
        assert_eq!(lines[2], "2026-11-09T04:53:20Z,Nino,merge,Merged rtveli/ada into main");
        assert_eq!(lines[3], "2026-11-09T04:53:20Z,'=cmd,invite,\"Invited \"\"Kim\"\"\"");
        for kind in ActivityKind::ALL {
            assert_eq!(ActivityKind::parse(kind.id()), Some(kind));
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.id());
        }
    }
}
