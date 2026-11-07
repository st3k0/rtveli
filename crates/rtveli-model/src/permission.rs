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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_kinds_do_not_allow() {
        assert!(PermissionKind::from_acp("allow_always").allows());
        assert!(!PermissionKind::from_acp("something_new").allows());
    }
}
