//! `rtveli-mcp`: a minimal MCP server over stdio (newline-delimited JSON-RPC 2.0) that lists the
//! team tools and relays each call to the hub. Spec: <https://modelcontextprotocol.io>.

use std::io::{self, BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::Duration;

use serde_json::{Value, json};

use crate::{SERVER_NAME, tools};

/// The MCP version we speak when the client names none we know.
const PROTOCOL_VERSION: &str = "2025-06-18";
const KNOWN_VERSIONS: &[&str] = &["2024-11-05", "2025-03-26", "2025-06-18"];

/// Serve MCP on `input`/`output` until `input` closes, relaying tool calls to the hub at `addr`
/// with `token`. With `pages`, the browser panel's tools are listed too. A session inside a
/// thread ([`crate::thread_from_env`]) isn't offered starting threads.
pub fn run(input: impl BufRead, output: impl Write, addr: &str, token: &str, pages: bool) -> io::Result<()> {
    serve(input, output, addr, token, Listing { pages, in_thread: crate::thread_from_env() })
}

/// Which tools a session is offered.
#[derive(Clone, Copy, Debug, Default)]
struct Listing {
    /// The browser panel's.
    pages: bool,
    /// It's inside a thread: no starting threads.
    in_thread: bool,
}

fn serve(input: impl BufRead, mut output: impl Write, addr: &str, token: &str, listing: Listing) -> io::Result<()> {
    for line in input.lines() {
        let line = line?;
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        let Some(id) = msg.get("id").cloned() else { continue }; // notifications need no answer
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let reply = match msg.get("method").and_then(Value::as_str).unwrap_or_default() {
            "initialize" => Ok(initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": listed(listing) })),
            "tools/call" => Ok(call(addr, token, &params)),
            other => Err(json!({ "code": -32601, "message": format!("unknown method `{other}`") })),
        };
        let msg = match reply {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
        };
        writeln!(output, "{msg}")?;
        output.flush()?;
    }
    Ok(())
}

/// The team's tools (but starting threads inside a thread), and the browser panel's for a
/// session that may use it.
fn listed(listing: Listing) -> Value {
    let mut all = tools::definitions();
    if listing.in_thread
        && let Some(all) = all.as_array_mut()
    {
        all.retain(|tool| !tools::NOT_IN_THREADS.iter().any(|name| tool["name"] == *name));
    }
    if listing.pages
        && let (Some(all), Value::Array(more)) = (all.as_array_mut(), tools::page_definitions())
    {
        all.extend(more);
    }
    all
}

fn initialize(params: &Value) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL_VERSION);
    let version = if KNOWN_VERSIONS.contains(&asked) { asked } else { PROTOCOL_VERSION };
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
        "instructions": "Tools for working with the other agents and the user in your Rtveli channel.",
    })
}

/// Relay one `tools/call` and shape the answer as an MCP tool result.
fn call(addr: &str, token: &str, params: &Value) -> Value {
    let tool = params.get("name").and_then(Value::as_str).unwrap_or_default();
    let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let (ok, text) = match relay(addr, &json!({ "token": token, "tool": tool, "arguments": arguments })) {
        Ok(reply) => (
            reply.get("ok").and_then(Value::as_bool).unwrap_or(false),
            reply.get("text").and_then(Value::as_str).unwrap_or_default().to_string(),
        ),
        Err(e) => (false, format!("Could not reach Rtveli: {e}")),
    };
    json!({ "content": [{ "type": "text", "text": text }], "isError": !ok })
}

fn relay(addr: &str, request: &Value) -> io::Result<Value> {
    let addr =
        addr.parse().map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("bad hub address: {e}")))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))?;
    stream.set_read_timeout(Some(Duration::from_secs(90)))?;
    writeln!(stream, "{request}")?;
    stream.flush()?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    serde_json::from_str(&line).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::Hub;

    fn exchange(requests: &[Value], addr: &str) -> Vec<Value> {
        let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
        let mut output = Vec::new();
        serve(input.as_bytes(), &mut output, addr, "secret", Listing::default()).unwrap();
        String::from_utf8(output).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    #[test]
    fn it_introduces_itself_and_lists_the_team_tools() {
        let replies = exchange(
            &[
                json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }),
                json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
                json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
                json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" }),
            ],
            "127.0.0.1:9",
        );
        assert_eq!(replies.len(), 3, "the notification gets no answer");
        assert_eq!(replies[0]["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(replies[0]["result"]["serverInfo"]["name"], SERVER_NAME);
        let names: Vec<&str> =
            replies[1]["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            [
                tools::HANDOFF,
                tools::POST_MESSAGE,
                tools::READ_CHANNEL,
                tools::REMEMBER,
                tools::CREATE_TASK,
                tools::LIST_TASKS,
                tools::UPDATE_TASK,
                tools::LIST_MEMBERS,
                tools::GET_TASK,
                tools::ASK_PERSON,
                tools::ASK_FOR_SECRET,
                tools::PROPOSE_PLAN,
                tools::SEARCH_MESSAGES,
                tools::LIST_MEMORIES,
                tools::FORGET,
                tools::READ_BRANCH,
                tools::REVIEW_BRANCH,
                tools::START_THREADS,
                tools::LIST_THREADS
            ]
        );
        assert_eq!(replies[2]["error"]["code"], -32601);
    }

    #[test]
    fn the_browser_panels_tools_are_listed_only_for_sessions_that_may_use_it() {
        let list = |pages: bool| {
            let mut output = Vec::new();
            let request = format!("{}\n", json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }));
            serve(request.as_bytes(), &mut output, "127.0.0.1:9", "secret", Listing { pages, in_thread: false })
                .unwrap();
            let reply: Value = serde_json::from_slice(&output).unwrap();
            reply["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["name"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        let (without, with) = (list(false), list(true));
        assert!(tools::PAGE_TOOLS.iter().all(|t| !without.iter().any(|n| n == t)));
        assert_eq!(with[without.len()..], tools::PAGE_TOOLS.map(String::from));
    }

    #[test]
    fn a_session_in_a_thread_is_not_offered_starting_threads() {
        let mut output = Vec::new();
        let request = format!("{}\n", json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }));
        serve(request.as_bytes(), &mut output, "127.0.0.1:9", "secret", Listing { pages: false, in_thread: true })
            .unwrap();
        let reply: Value = serde_json::from_slice(&output).unwrap();
        let names: Vec<&str> =
            reply["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(!names.contains(&tools::START_THREADS));
        assert!(names.contains(&tools::LIST_THREADS) && names.contains(&tools::HANDOFF));
    }

    #[test]
    fn tool_calls_are_relayed_to_the_hub_with_the_token() {
        let hub = Hub::start(Arc::new(|| {})).unwrap();
        let addr = hub.addr().to_string();
        let answerer = std::thread::spawn(move || {
            for answer in [Ok("Handed to Linus.".to_string()), Err("No agent named Bob here.".to_string())] {
                let call = loop {
                    if let Some(call) = hub.try_call() {
                        break call;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                };
                assert_eq!((call.token.as_str(), call.tool.as_str()), ("secret", "handoff"));
                assert!(call.arguments["task"].is_string());
                call.answer(answer);
            }
        });
        let call = |id: i64, to: &str| {
            json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": { "name": "handoff", "arguments": { "to": to, "task": "Review it" } } })
        };
        let replies = exchange(&[call(1, "Linus"), call(2, "Bob")], &addr);
        answerer.join().unwrap();
        assert_eq!(
            replies[0]["result"],
            json!({ "content": [{ "type": "text", "text": "Handed to Linus." }], "isError": false })
        );
        assert_eq!(replies[1]["result"]["isError"], true);
        assert_eq!(replies[1]["result"]["content"][0]["text"], "No agent named Bob here.");
    }

    #[test]
    fn an_unreachable_hub_is_a_tool_error_not_a_crash() {
        let replies = exchange(
            &[json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "list_members" } })],
            "127.0.0.1:9",
        );
        assert_eq!(replies[0]["result"]["isError"], true);
        assert!(replies[0]["result"]["content"][0]["text"].as_str().unwrap().starts_with("Could not reach Rtveli"));
    }
}
