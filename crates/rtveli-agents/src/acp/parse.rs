//! ACP JSON → typed events. Lenient by design: a field we can't read is skipped, never fatal,
//! because adapters differ in what they send.

use rtveli_model::{
    FileEdit, PermissionKind, PermissionOption, PermissionRequest, PlanStep, RequestId, StepStatus, ToolCall,
    ToolStatus,
};
use serde_json::Value;

use crate::{SessionEvent, ToolCallUpdate};

/// One `session/update` payload as an event; `None` for updates Rtveli doesn't use yet.
pub fn parse_update(update: &Value) -> Option<SessionEvent> {
    match update.get("sessionUpdate")?.as_str()? {
        "agent_message_chunk" => text_of(update.get("content")?).map(SessionEvent::MessageChunk),
        "agent_thought_chunk" => text_of(update.get("content")?).map(SessionEvent::ThoughtChunk),
        "tool_call" => Some(SessionEvent::ToolCall(ToolCall {
            call_id: str_of(update, "toolCallId")?,
            title: str_of(update, "title").unwrap_or_default(),
            kind: str_of(update, "kind").unwrap_or_else(|| "other".into()),
            status: str_of(update, "status").map_or(ToolStatus::Pending, |s| ToolStatus::from_acp(&s)),
            edits: edits_of(update),
            input: input_of(update),
            output: output_of(update).map(|o| ToolCall::keep_output(&o)),
        })),
        "tool_call_update" => Some(SessionEvent::ToolCallUpdate(ToolCallUpdate {
            call_id: str_of(update, "toolCallId")?,
            title: str_of(update, "title"),
            status: str_of(update, "status").map(|s| ToolStatus::from_acp(&s)),
            edits: edits_of(update),
            input: input_of(update),
            output: output_of(update),
        })),
        "plan" => Some(SessionEvent::Plan(
            update
                .get("entries")?
                .as_array()?
                .iter()
                .filter_map(|e| {
                    let status = str_of(e, "status").map_or_else(Default::default, |s| StepStatus::from_agent(&s));
                    Some(PlanStep { text: str_of(e, "content")?, status })
                })
                .collect(),
        )),
        "usage_update" => {
            Some(SessionEvent::Usage { used: update.get("used")?.as_u64()?, size: update.get("size")?.as_u64()? })
        }
        // ACP's own compaction report, for clients that say they take it (Rtveli doesn't yet).
        "compaction_update" => match update.get("status")?.as_str()? {
            "in_progress" => Some(SessionEvent::Compacting),
            "completed" => Some(SessionEvent::Compacted { before: None, after: None }),
            "failed" => Some(SessionEvent::CompactFailed(
                str_of(update, "error").unwrap_or_else(|| "the agent didn't say why".into()),
            )),
            _ => None,
        },
        _ => None,
    }
}

/// The command an `available_commands_update` lists for shortening the context: `compact`
/// (Claude Code, Grok Build), else `compress` (Hermes).
pub fn compact_command(update: &Value) -> Option<String> {
    if update.get("sessionUpdate")?.as_str()? != "available_commands_update" {
        return None;
    }
    let names: Vec<&str> = update
        .get("availableCommands")?
        .as_array()?
        .iter()
        .filter_map(|c| c.get("name")?.as_str())
        .map(|n| n.trim_start_matches('/'))
        .collect();
    ["compact", "compress"].into_iter().find(|wanted| names.contains(wanted)).map(String::from)
}

/// Claude Code's adapter reports a compaction, its own or one it was asked for, as a tool call
/// named `compact` ("Compact conversation") with the token counts in `rawOutput`. `Some` for an
/// update about that call, with what it means (`None` inside: nothing new), so it isn't shown as
/// a tool call too.
pub fn compaction_of(update: &Value) -> Option<Option<SessionEvent>> {
    let kind = update.get("sessionUpdate")?.as_str()?;
    if !matches!(kind, "tool_call" | "tool_call_update")
        || update.pointer("/_meta/claudeCode/toolName").and_then(Value::as_str) != Some("compact")
    {
        return None;
    }
    let facts = update.get("rawOutput");
    let tokens = |key: &str| facts.and_then(|f| f.get(key)).and_then(Value::as_u64);
    let event = match update.get("status").and_then(Value::as_str) {
        Some("completed") => Some(SessionEvent::Compacted { before: tokens("preTokens"), after: tokens("postTokens") }),
        Some("failed") => {
            let why = output_of(update)
                .map(|o| o.trim_start_matches("Compaction failed: ").to_string())
                .or_else(|| facts.and_then(|f| str_of(f, "error")))
                .unwrap_or_else(|| "the agent didn't say why".into());
            Some(SessionEvent::CompactFailed(why))
        }
        _ if kind == "tool_call" => Some(SessionEvent::Compacting),
        _ => None,
    };
    Some(event)
}

/// What a call was given (`rawInput`): the command it runs, or its arguments as JSON.
fn input_of(update: &Value) -> Option<String> {
    let raw = update.get("rawInput")?;
    let text = match raw {
        Value::String(s) => s.clone(),
        Value::Object(o) if o.is_empty() => return None,
        Value::Object(o) => match o.get("command") {
            Some(Value::String(command)) => command.clone(),
            Some(Value::Array(parts)) => parts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "),
            _ => serde_json::to_string_pretty(raw).ok()?,
        },
        Value::Null => return None,
        other => serde_json::to_string_pretty(other).ok()?,
    };
    (!text.trim().is_empty()).then_some(text)
}

/// What a call printed or returned: its text content, else `rawOutput`.
fn output_of(update: &Value) -> Option<String> {
    let texts: Vec<&str> = update
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|c| c.get("type").and_then(Value::as_str) == Some("content"))
        .filter_map(|c| c.get("content")?.get("text")?.as_str())
        .collect();
    let text = if texts.is_empty() {
        match update.get("rawOutput")? {
            Value::String(s) => s.clone(),
            Value::Object(o) => match o.get("output").or_else(|| o.get("stdout")) {
                Some(Value::String(s)) => s.clone(),
                _ => serde_json::to_string_pretty(&o).ok()?,
            },
            Value::Null => return None,
            other => serde_json::to_string_pretty(other).ok()?,
        }
    } else {
        texts.join("\n")
    };
    (!text.trim().is_empty()).then_some(text)
}

/// A `session/request_permission` request's params as a question for the user.
pub fn parse_permission(request_id: Value, params: &Value) -> PermissionRequest {
    let title =
        params.get("toolCall").and_then(|t| str_of(t, "title")).unwrap_or_else(|| "The agent wants to continue".into());
    let options = params
        .get("options")
        .and_then(Value::as_array)
        .map(|opts| {
            opts.iter()
                .filter_map(|o| {
                    Some(PermissionOption {
                        id: str_of(o, "optionId")?,
                        name: str_of(o, "name")?,
                        kind: PermissionKind::from_acp(o.get("kind").and_then(Value::as_str).unwrap_or("")),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let call = params.get("toolCall").unwrap_or(&Value::Null);
    PermissionRequest {
        request_id: RequestId(request_id),
        title,
        options,
        mcp_server: mcp_server_of(params),
        tool_kind: str_of(call, "kind"),
        paths: paths_of(call),
    }
}

/// The files a tool call names: its `locations`, and the paths of the diffs in its `content`.
fn paths_of(call: &Value) -> Vec<std::path::PathBuf> {
    let located =
        call.get("locations").and_then(Value::as_array).into_iter().flatten().filter_map(|l| str_of(l, "path"));
    let diffs = edits_of(call).into_iter().map(|e| e.path);
    let mut paths: Vec<std::path::PathBuf> = Vec::new();
    for path in located.chain(diffs).map(std::path::PathBuf::from) {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

/// The mode a session update says the session is in now: a `current_mode_update`, or a
/// `config_option_update` whose `mode` option changed, as Claude Code's adapter sends both.
pub fn reported_mode(update: &Value) -> Option<String> {
    match update.get("sessionUpdate").and_then(Value::as_str)? {
        "current_mode_update" => str_of(update, "currentModeId"),
        "config_option_update" => update.get("configOptions")?.as_array()?.iter().find_map(|o| {
            let mode = o.get("category").and_then(Value::as_str) == Some("mode")
                || o.get("id").and_then(Value::as_str) == Some("mode");
            if mode { str_of(o, "currentValue") } else { None }
        }),
        _ => None,
    }
}

/// The MCP server behind the tool asking for permission. Claude Code's adapter says it in
/// `_meta.claudeCode.mcpServer`; otherwise an `mcp__<server>__<tool>` name gives it away.
fn mcp_server_of(params: &Value) -> Option<String> {
    let call = params.get("toolCall")?;
    if let Some(name) = call.pointer("/_meta/claudeCode/mcpServer/name").and_then(Value::as_str) {
        return Some(name.to_string());
    }
    let tool =
        call.pointer("/_meta/claudeCode/toolName").and_then(Value::as_str).or_else(|| call.get("title")?.as_str())?;
    let rest = tool.strip_prefix("mcp__")?;
    rest.split_once("__").map(|(server, _)| server.to_string())
}

/// The file edits in a tool call's `content` (`{"type": "diff", "path", "oldText", "newText"}`).
fn edits_of(call: &Value) -> Vec<FileEdit> {
    let Some(content) = call.get("content").and_then(Value::as_array) else { return Vec::new() };
    content
        .iter()
        .filter(|c| c.get("type").and_then(Value::as_str) == Some("diff"))
        .filter_map(|c| {
            Some(FileEdit::texts(str_of(c, "path")?, c.get("oldText").and_then(Value::as_str), str_of(c, "newText")?))
        })
        .collect()
}

fn text_of(content: &Value) -> Option<String> {
    if content.get("type")?.as_str()? != "text" {
        return None;
    }
    str_of(content, "text")
}

fn str_of(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(String::from)
}

/// What a turn spent, from a prompt reply's `usage` (`inputTokens`, `outputTokens`,
/// `cachedReadTokens`), where the agent reports it.
pub(crate) fn tokens_of(reply: &Value) -> Option<rtveli_model::Tokens> {
    let usage = reply.get("usage")?;
    let n = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0);
    let tokens = rtveli_model::Tokens {
        input: n("inputTokens"),
        output: n("outputTokens") + n("thoughtTokens"),
        cached: n("cachedReadTokens"),
    };
    (!tokens.is_empty()).then_some(tokens)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn message_and_thought_chunks_carry_their_text() {
        let chunk = json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "Hi" } });
        assert_eq!(parse_update(&chunk), Some(SessionEvent::MessageChunk("Hi".into())));
        let thought = json!({ "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": "hm" } });
        assert_eq!(parse_update(&thought), Some(SessionEvent::ThoughtChunk("hm".into())));
        let image = json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "image", "data": "" } });
        assert_eq!(parse_update(&image), None);
    }

    #[test]
    fn tool_calls_carry_their_input_and_output() {
        let call = json!({ "sessionUpdate": "tool_call", "toolCallId": "t", "title": "Run tests",
            "rawInput": { "command": "cargo test", "description": "Run the tests" } });
        let Some(SessionEvent::ToolCall(call)) = parse_update(&call) else { panic!() };
        assert_eq!((call.input.as_deref(), call.output), (Some("cargo test"), None));
        let done = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t", "status": "failed",
            "content": [{ "type": "content", "content": { "type": "text", "text": "1 failed" } }] });
        let Some(SessionEvent::ToolCallUpdate(update)) = parse_update(&done) else { panic!() };
        assert_eq!(update.output.as_deref(), Some("1 failed"));
        let raw = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t", "rawOutput": { "stdout": "ok" },
            "rawInput": { "path": "a.rs" } });
        let Some(SessionEvent::ToolCallUpdate(update)) = parse_update(&raw) else { panic!() };
        assert_eq!(update.output.as_deref(), Some("ok"));
        assert!(update.input.is_some_and(|i| i.contains("\"path\": \"a.rs\"")));
    }

    #[test]
    fn tool_calls_default_their_kind_and_status() {
        let call = json!({ "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Read main.rs" });
        let Some(SessionEvent::ToolCall(call)) = parse_update(&call) else { panic!("not a tool call") };
        assert_eq!((call.kind.as_str(), call.status), ("other", ToolStatus::Pending));
        let update = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed" });
        assert_eq!(
            parse_update(&update),
            Some(SessionEvent::ToolCallUpdate(ToolCallUpdate {
                call_id: "t1".into(),
                status: Some(ToolStatus::Completed),
                ..ToolCallUpdate::default()
            }))
        );
    }

    #[test]
    fn diffs_in_tool_content_become_file_edits() {
        let call = json!({ "sessionUpdate": "tool_call", "toolCallId": "t2", "title": "Edit lib.rs", "kind": "edit",
            "content": [
                { "type": "content", "content": { "type": "text", "text": "ignored" } },
                { "type": "diff", "path": "/w/lib.rs", "oldText": "a\n", "newText": "b\n" },
                { "type": "diff", "path": "/w/new.rs", "newText": "fn f() {}\n" },
            ] });
        let Some(SessionEvent::ToolCall(call)) = parse_update(&call) else { panic!("not a tool call") };
        assert_eq!(
            call.edits,
            [FileEdit::texts("/w/lib.rs", Some("a\n"), "b\n"), FileEdit::texts("/w/new.rs", None, "fn f() {}\n"),]
        );
    }

    #[test]
    fn plans_usage_and_unknown_updates() {
        let plan = json!({ "sessionUpdate": "plan", "entries": [{ "content": "Read", "status": "pending", "priority": "high" }] });
        assert_eq!(parse_update(&plan), Some(SessionEvent::Plan(vec![PlanStep::new("Read")])));
        let usage = json!({ "sessionUpdate": "usage_update", "used": 1200, "size": 200000 });
        assert_eq!(parse_update(&usage), Some(SessionEvent::Usage { used: 1200, size: 200000 }));
        assert_eq!(parse_update(&json!({ "sessionUpdate": "available_commands_update" })), None);
    }

    #[test]
    fn permission_requests_keep_the_agents_options_in_order() {
        let params = json!({ "toolCall": { "title": "Run `ls`" }, "options": [
            { "optionId": "a", "name": "Allow", "kind": "allow_once" },
            { "optionId": "r", "name": "Reject", "kind": "reject_once" },
            { "name": "No id" },
        ] });
        let req = parse_permission(json!(7), &params);
        assert_eq!(req.title, "Run `ls`");
        assert_eq!(req.options.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["a", "r"]);
        assert!(req.options[0].kind.allows() && !req.options[1].kind.allows());
        assert_eq!(req.mcp_server, None);
    }

    #[test]
    fn permission_requests_name_the_mcp_server_behind_the_tool() {
        let meta = json!({ "toolCall": { "title": "Hand off", "_meta": { "claudeCode": {
            "toolName": "mcp__rtveli__handoff", "mcpServer": { "name": "rtveli", "source": "client" } } } } });
        assert_eq!(parse_permission(json!(1), &meta).mcp_server.as_deref(), Some("rtveli"));
        let named = json!({ "toolCall": { "title": "mcp__rtveli__post_message" } });
        assert_eq!(parse_permission(json!(2), &named).mcp_server.as_deref(), Some("rtveli"));
    }

    #[test]
    fn the_mode_a_session_is_switched_to_is_read_from_its_updates() {
        let switched = json!({ "sessionUpdate": "current_mode_update", "currentModeId": "bypassPermissions" });
        assert_eq!(reported_mode(&switched).as_deref(), Some("bypassPermissions"));
        let option = json!({ "sessionUpdate": "config_option_update", "configOptions": [
            { "id": "model", "category": "model", "currentValue": "opus" },
            { "id": "mode", "category": "mode", "currentValue": "auto" }] });
        assert_eq!(reported_mode(&option).as_deref(), Some("auto"));
        let model_only = json!({ "sessionUpdate": "config_option_update", "configOptions": [
            { "id": "model", "category": "model", "currentValue": "opus" }] });
        assert_eq!(reported_mode(&model_only), None);
        assert_eq!(reported_mode(&json!({ "sessionUpdate": "plan", "entries": [] })), None);
    }

    #[test]
    fn permission_requests_say_what_kind_of_tool_asks_and_the_files_it_names() {
        // As Claude Code's adapter sends an edit: its kind, where, and the diff.
        let params = json!({ "toolCall": { "title": "Edit lib.rs", "kind": "edit",
            "locations": [{ "path": "/w/lib.rs" }],
            "content": [{ "type": "diff", "path": "/w/lib.rs", "oldText": "a", "newText": "b" },
                        { "type": "diff", "path": "/w/new.rs", "newText": "c" }] }, "options": [] });
        let req = parse_permission(json!(1), &params);
        assert_eq!(req.tool_kind.as_deref(), Some("edit"));
        assert_eq!(req.paths, [std::path::PathBuf::from("/w/lib.rs"), std::path::PathBuf::from("/w/new.rs")]);
        let bare = parse_permission(json!(2), &json!({ "toolCall": { "title": "Run `ls`" }, "options": [] }));
        assert_eq!((bare.tool_kind, bare.paths), (None, Vec::new()));
    }

    #[test]
    fn a_prompt_reply_says_what_the_turn_spent() {
        let reply = json!({ "stopReason": "end_turn", "usage": {
            "inputTokens": 1200, "outputTokens": 250, "thoughtTokens": 50, "cachedReadTokens": 200, "totalTokens": 1500 } });
        assert_eq!(tokens_of(&reply), Some(rtveli_model::Tokens { input: 1200, output: 300, cached: 200 }));
        assert_eq!(tokens_of(&json!({ "stopReason": "end_turn" })), None);
        assert_eq!(tokens_of(&json!({ "usage": { "inputTokens": 0 } })), None);
    }

    #[test]
    fn the_command_that_compacts_is_read_from_the_commands_offered() {
        let offered = |names: &[&str]| {
            let commands: Vec<Value> = names.iter().map(|n| json!({ "name": n, "description": "" })).collect();
            compact_command(&json!({ "sessionUpdate": "available_commands_update", "availableCommands": commands }))
        };
        assert_eq!(offered(&["review", "compact", "init"]).as_deref(), Some("compact"));
        assert_eq!(offered(&["help", "compress"]).as_deref(), Some("compress"), "as Hermes names it");
        assert_eq!(offered(&["memory", "about"]), None, "as the Gemini CLI offers them");
    }

    #[test]
    fn claude_codes_compaction_call_becomes_a_compaction() {
        let meta = json!({ "claudeCode": { "toolName": "compact" } });
        let started = json!({ "sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Compact conversation",
            "kind": "think", "status": "in_progress", "_meta": meta });
        assert_eq!(compaction_of(&started), Some(Some(SessionEvent::Compacting)));
        let done = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed",
            "rawOutput": { "trigger": "automatic", "preTokens": 182_000, "postTokens": 24_000 }, "_meta": meta });
        assert_eq!(
            compaction_of(&done),
            Some(Some(SessionEvent::Compacted { before: Some(182_000), after: Some(24_000) }))
        );
        let failed = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "failed",
            "content": [{ "type": "content", "content": { "type": "text", "text": "Compaction failed: too short" } }],
            "_meta": meta });
        assert_eq!(compaction_of(&failed), Some(Some(SessionEvent::CompactFailed("too short".into()))));
        let other = json!({ "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Read", "status": "completed" });
        assert_eq!(compaction_of(&other), None, "other calls are tool calls");
    }
}
