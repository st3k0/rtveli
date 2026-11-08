//! The team tools as MCP describes them. The core implements them; the shim only lists them.

use serde_json::{Value, json};

pub const HANDOFF: &str = "handoff";
pub const POST_MESSAGE: &str = "post_message";
pub const READ_CHANNEL: &str = "read_channel";
pub const LIST_MEMBERS: &str = "list_members";
pub const REMEMBER: &str = "remember";

/// The tools, as an MCP `tools/list` result's `tools`.
pub fn definitions() -> Value {
    json!([
        {
            "name": HANDOFF,
            "description": "Hand a task to another agent in this channel. They start on it as soon as they are \
                free and reply in the channel. Use it when the task fits their role better than yours. The task \
                must make sense on its own: say what to do, where, and what done looks like.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "to": { "type": "string", "description": "The agent's name, as list_members shows it." },
                    "task": { "type": "string", "description": "What they should do." },
                    "review": { "type": "boolean", "description": "Set it when you hand over your changes for \
                        review: they are told the branch your work is on." }
                },
                "required": ["to", "task"]
            }
        },
        {
            "name": POST_MESSAGE,
            "description": "Post a message in the channel as yourself. Your reply at the end of a turn is posted \
                anyway; use this for an update while you work.",
            "inputSchema": {
                "type": "object",
                "properties": { "text": { "type": "string", "description": "The message, in Markdown." } },
                "required": ["text"]
            }
        },
        {
            "name": READ_CHANNEL,
            "description": "Read the channel's latest messages, from the user and every agent.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "How many (default 20)." }
                }
            }
        },
        {
            "name": REMEMBER,
            "description": "Keep a short fact for your next sessions, which start with what you remember: how \
                to build and test this project, the user's preferences, decisions made and why. One fact per \
                note, up to 500 characters. Don't keep what the code or the conversation already says.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "note": { "type": "string", "description": "The fact, as you'd want to read it next time." },
                    "team": { "type": "boolean", "description": "Set it when every agent should know it, not just you." }
                },
                "required": ["note"]
            }
        },
        {
            "name": LIST_MEMBERS,
            "description": "List the agents in this channel, with their roles and whether they are busy.",
            "inputSchema": { "type": "object", "properties": {} }
        }
    ])
}
