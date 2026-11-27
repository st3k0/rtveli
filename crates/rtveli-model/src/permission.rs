use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The agent's id for a pending question. Opaque to clients: hand it back unchanged.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RequestId(pub Value);

/// The agent asks before doing something, such as running a command or editing a file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PermissionRequest {
    pub request_id: RequestId,
    /// What the agent wants to do ("Run `cargo test`").
    pub title: String,
    /// The answers the agent offers, in its order.
    pub options: Vec<PermissionOption>,
    /// The MCP server behind the tool, when the tool is an MCP tool and the agent says which.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_server: Option<String>,
    /// What sort of tool asks, in ACP's words (`read`, `edit`, `execute`…), when the agent says.
    /// For answering by the agent's access; clients aren't sent it.
    #[serde(skip)]
    pub tool_kind: Option<String>,
    /// The files the tool would read or change, when the agent says. Not sent to clients either.
    #[serde(skip)]
    pub paths: Vec<std::path::PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionOption {
    pub id: String,
    pub name: String,
    pub kind: PermissionKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
}

impl PermissionKind {
    /// From an ACP option kind; unknown kinds are treated as one-off rejections, the safe side.
    pub fn from_acp(kind: &str) -> PermissionKind {
        match kind {
            "allow_once" => PermissionKind::AllowOnce,
            "allow_always" => PermissionKind::AllowAlways,
            "reject_always" => PermissionKind::RejectAlways,
            _ => PermissionKind::RejectOnce,
        }
    }

    pub fn allows(self) -> bool {
        matches!(self, PermissionKind::AllowOnce | PermissionKind::AllowAlways)
    }
}

/// A standing answer to an agent's permission question: allow or refuse requests whose title
/// matches `pattern`, for one agent or (`agent: None`) every agent. `*` in the pattern matches
/// anything: "Run `cargo test*".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionRule {
    pub id: RuleId,
    pub agent: Option<crate::AgentId>,
    pub pattern: String,
    pub allow: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RuleId(pub i64);

impl PermissionRule {
    /// The longest pattern a rule may have.
    pub const MAX_PATTERN: usize = 300;

    /// Whether the rule answers a request titled `title`.
    pub fn matches(&self, title: &str) -> bool {
        glob(&self.pattern, title)
    }
}

/// `*` matches any run of characters; everything else matches itself.
fn glob(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !text.starts_with(first) || !text[first.len()..].ends_with(last) {
        return false;
    }
    let mut rest = &text[first.len()..text.len() - last.len()];
    for part in &parts[1..parts.len() - 1] {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_match_titles_with_stars() {
        let rule = |pattern: &str| PermissionRule { id: RuleId(1), agent: None, pattern: pattern.into(), allow: true };
        assert!(rule("Run `cargo test`").matches("Run `cargo test`"));
        assert!(!rule("Run `cargo test`").matches("Run `cargo test sign_in`"));
        assert!(rule("Run `cargo test*").matches("Run `cargo test sign_in`"));
        assert!(rule("Run `*`").matches("Run `ls -la`"));
        assert!(rule("Edit *.md").matches("Edit docs/guide.md"));
        assert!(!rule("Edit *.md").matches("Edit main.rs"));
        assert!(rule("*").matches("anything"));
        assert!(!rule("Run `rm*").matches("Run `cargo test`"));
    }

    #[test]
    fn unknown_kinds_do_not_allow() {
        assert!(PermissionKind::from_acp("allow_always").allows());
        assert!(!PermissionKind::from_acp("something_new").allows());
    }
}
