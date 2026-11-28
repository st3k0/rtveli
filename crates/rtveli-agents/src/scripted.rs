//! A scripted ACP agent, for tests, previews and the demo workspace. It speaks real ACP, streams,
//! reports tool calls with diffs, asks permission, and calls MCP tools (so it hands off through
//! Rtveli's team tools for real), but thinks nothing: what it says is scripted.
//!
//! Two personas:
//! - [`Persona::Echo`] for tests: it echoes the prompt, and keywords trigger behaviours
//!   ("permission", "edit", `write <file> <text>`, `ask-change <path>`, `mcp <tool> <json>` and
//!   `answer <text>` lines,
//!   `[slow]`, `[hold]` to run until stopped, `[crash]` or `[crash:N]` to fall over mid-turn,
//!   `[context N/S]` to report N of S tokens of context in use, and `[autocompact]` to compact its
//!   context by itself mid-turn, as Claude Code does near the limit).
//! - [`Persona::Demo`] for trying Rtveli without spending a plan: it answers like a teammate
//!   (fixes a bug, reviews, writes the weekly notes, asks before deploying, hands work on).

use std::io::{self, BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const SESSION: &str = "scripted-1";

/// How Rtveli's prompt for a workflow's Decide step asks for its answer; the demo persona answers
/// yes when it sees it. Rtveli's prompt tests check they still agree.
pub const DECIDE_ASK: &str = "Start your reply with the English word Yes or No";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Persona {
    Echo,
    Demo,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub persona: Persona,
    /// A pause after each streamed chunk, so streaming is visible.
    pub delay: Duration,
    /// Every turn fails the way a plan out of credit does.
    pub limited: bool,
    /// It says it can pick sessions up again (`session/resume`), and does, for any id.
    pub resumable: bool,
    /// It says it can reach MCP servers at an address (`mcpCapabilities.http`).
    pub mcp_http: bool,
    /// It takes words into a running turn (ACP's `_session/steering`), as Claude Code's adapter
    /// does. Only while it waits for a permission answer does it read them mid-turn; the echo
    /// persona then ends its reply with ` Steered: <words>`.
    pub steerable: bool,
    /// Whether it lists a `compact` command, and what its `/compact` does.
    pub compacts: Compacts,
}

/// What the scripted agent's `/compact` does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Compacts {
    /// It lists no `compact` command.
    #[default]
    No,
    /// As Claude Code's adapter does: a "Compact conversation" call with the token counts, then
    /// its context's new size.
    Yes,
    /// It runs until it's stopped.
    Holds,
    /// The program falls over in the middle.
    Crashes,
    /// It fails the way a plan out of credit does.
    HitsLimit,
    /// It ends without compacting anything or saying so.
    DoesNothing,
}

/// Serve ACP on `input`/`output` until `input` closes. Input is read on a thread of its own, so a
/// long turn can notice a cancel while it works.
pub fn run(input: impl BufRead + Send, output: impl Write, options: &Options) -> io::Result<()> {
    let (tx, rx) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            for line in input.lines() {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        serve(Lines { rx }, output, options)
    })
}

fn serve(mut lines: Lines, output: impl Write, options: &Options) -> io::Result<()> {
    let mut agent = Agent {
        out: output,
        delay: options.delay,
        steerable: options.steerable,
        steered: Vec::new(),
        mode: "default".into(),
    };
    let cwd = std::env::current_dir()?;
    let mut state = State {
        mcp_servers: Vec::new(),
        calls: 0,
        model: None,
        name: None,
        others: Vec::new(),
        turns: 0,
        context: None,
    };

    while let Some(line) = lines.next() {
        let Ok(msg) = serde_json::from_str::<Value>(&line?) else { continue };
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        match msg.get("method").and_then(Value::as_str) {
            Some("initialize") => {
                let mut capabilities =
                    if options.resumable { json!({ "sessionCapabilities": { "resume": {} } }) } else { json!({}) };
                if options.mcp_http {
                    capabilities["mcpCapabilities"] = json!({ "http": true });
                }
                let mut reply = json!({ "protocolVersion": 1, "agentCapabilities": capabilities, "authMethods": [] });
                if options.steerable {
                    reply["_meta"] = json!({ "steering": { "supported": true } });
                }
                agent.reply(&id, reply)?;
            }
            Some("session/new" | "session/resume") => {
                state.mcp_servers =
                    msg.pointer("/params/mcpServers").and_then(Value::as_array).cloned().unwrap_or_default();
                agent.reply(&id, json!({ "sessionId": SESSION, "configOptions": [{
                    "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "fake-1",
                    "options": [{ "value": "fake-1", "name": "Fake One" }, { "value": "fake-2", "name": "Fake Two" }] }],
                    // As Claude Code's adapter offers them, without `auto`.
                    "modes": { "currentModeId": "default", "availableModes": [
                        { "id": "default", "name": "Default" }, { "id": "acceptEdits", "name": "Accept edits" },
                        { "id": "plan", "name": "Plan" }, { "id": "bypassPermissions", "name": "Bypass permissions" }] } }))?;
                if options.compacts != Compacts::No {
                    agent.update(json!({ "sessionUpdate": "available_commands_update", "availableCommands": [
                        { "name": "compact", "description": "Clear conversation history but keep a summary in context" },
                        { "name": "review", "description": "Review a pull request" }] }))?;
                }
            }
            Some("session/set_mode") => {
                agent.set_mode(&id, &msg)?;
            }
            Some("session/set_config_option") => {
                state.model = msg.pointer("/params/value").and_then(Value::as_str).map(String::from);
                agent.reply(&id, json!({ "configOptions": [] }))?;
            }
            Some("session/prompt") => {
                let text = msg.pointer("/params/prompt/0/text").and_then(Value::as_str).unwrap_or("").to_string();
                if options.limited {
                    agent.say("Working on it.")?;
                    agent.send(&json!({ "jsonrpc": "2.0", "id": id, "error": {
                        "code": -32000, "message": "Claude AI usage limit reached|1794063600" } }))?;
                    continue;
                }
                if options.persona == Persona::Echo && crashes(&cwd, &text) {
                    // Mid-turn, as a program that falls over does: some text, a complaint, gone.
                    agent.say("Starting on it.")?;
                    agent.out.flush()?;
                    eprintln!("panicked: the scripted agent was told to crash");
                    std::process::exit(3);
                }
                let stop = match options.persona {
                    _ if options.compacts != Compacts::No && text.trim() == "/compact" => match options.compacts {
                        Compacts::HitsLimit => {
                            agent.send(&json!({ "jsonrpc": "2.0", "id": id, "error": {
                                    "code": -32000, "message": "Claude AI usage limit reached|1794063600" } }))?;
                            continue;
                        }
                        Compacts::Crashes => {
                            agent.out.flush()?;
                            eprintln!("panicked: the scripted agent was told to crash while compacting");
                            std::process::exit(3);
                        }
                        Compacts::DoesNothing => "end_turn",
                        holds => compact_turn(&mut agent, &mut lines, &mut state, holds == Compacts::Holds)?,
                    },
                    Persona::Echo => echo_turn(&mut agent, &mut lines, &mut state, &cwd, &text)?,
                    Persona::Demo => demo_turn(&mut agent, &mut lines, &mut state, &cwd, &text)?,
                };
                if let Some((used, size)) = context_of(&text) {
                    state.context = Some((used, size));
                    agent.update(json!({ "sessionUpdate": "usage_update", "used": used, "size": size }))?;
                }
                // What a turn spent, as ACP agents report it: fixed, so tests can add it up.
                let usage = json!({ "inputTokens": 1200, "outputTokens": 300, "cachedReadTokens": 200 });
                agent.reply(&id, json!({ "stopReason": stop, "usage": usage }))?;
            }
            // Between turns there's nothing to steer: the words are the client's to send.
            Some("_session/steering") if options.steerable => {
                agent.reply(&id, json!({ "outcome": "promptRequired", "reason": "noRunningTurn" }))?;
            }
            Some(_) if !id.is_null() => agent.send(
                &json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "unknown method" } }),
            )?,
            _ => {}
        }
    }
    Ok(())
}

/// Whether this turn falls over: `[crash]` always does; `[crash:N]` does its first N times in
/// this folder (counted in a file there), so a program started again can get through.
fn crashes(cwd: &std::path::Path, text: &str) -> bool {
    if text.contains("[crash]") {
        return true;
    }
    let Some(times) =
        text.split("[crash:").nth(1).and_then(|r| r.split(']').next()).and_then(|n| n.parse::<u32>().ok())
    else {
        return false;
    };
    let counter = cwd.join(".scripted-crashes");
    let done: u32 = std::fs::read_to_string(&counter).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    if done >= times {
        return false;
    }
    std::fs::write(&counter, (done + 1).to_string()).is_ok()
}

struct Agent<W: Write> {
    out: W,
    delay: Duration,
    steerable: bool,
    /// Words steered into the running turn, not yet acted on.
    steered: Vec<String>,
    /// The session's mode (`default`, `plan` to only look, …). It may change mid-turn, as a
    /// client switches it while a permission question waits.
    mode: String,
}

impl<W: Write> Agent<W> {
    fn send(&mut self, msg: &Value) -> io::Result<()> {
        writeln!(self.out, "{msg}")?;
        self.out.flush()
    }

    fn reply(&mut self, id: &Value, result: Value) -> io::Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }

    fn update(&mut self, update: Value) -> io::Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": SESSION, "update": update } }))
    }

    fn say(&mut self, text: &str) -> io::Result<()> {
        self.update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": text } }))?;
        std::thread::sleep(self.delay);
        Ok(())
    }

    /// Stream `text` word by word, as a model would.
    fn type_out(&mut self, text: &str) -> io::Result<()> {
        let mut rest = text;
        while !rest.is_empty() {
            let end = rest.char_indices().skip(1).find(|&(_, c)| c == ' ' || c == '\n').map_or(rest.len(), |(i, _)| i);
            self.say(&rest[..end])?;
            rest = &rest[end..];
        }
        Ok(())
    }

    fn tool(&mut self, id: &str, title: &str, kind: &str, status: &str, content: Value) -> io::Result<()> {
        self.update(json!({ "sessionUpdate": "tool_call", "toolCallId": id, "title": title, "kind": kind,
            "status": status, "content": content }))?;
        std::thread::sleep(self.delay * 4);
        Ok(())
    }

    /// A command it runs: its input, then what it printed, as a real agent reports them.
    fn run(&mut self, id: &str, command: &str, status: &str, output: &str) -> io::Result<()> {
        self.update(json!({ "sessionUpdate": "tool_call", "toolCallId": id, "title": format!("Run `{command}`"),
            "kind": "execute", "status": "in_progress", "rawInput": { "command": command } }))?;
        std::thread::sleep(self.delay * 4);
        self.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "status": status,
            "content": [{ "type": "content", "content": { "type": "text", "text": output } }] }))
    }

    /// Take a `session/set_mode` request.
    fn set_mode(&mut self, id: &Value, msg: &Value) -> io::Result<()> {
        self.mode = msg.pointer("/params/modeId").and_then(Value::as_str).unwrap_or("default").to_string();
        self.reply(id, json!({}))
    }

    fn tool_done(&mut self, id: &str, status: &str) -> io::Result<()> {
        self.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "status": status }))
    }
}

struct State {
    /// The context in use and the window, as last reported.
    context: Option<(u64, u64)>,
    mcp_servers: Vec<Value>,
    calls: usize,
    model: Option<String>,
    /// Its own name and its channel mates, learned from the first prompt of the session.
    name: Option<String>,
    others: Vec<String>,
    /// Demo turns and answers so far, to keep tool call ids unique within the session (as ACP
    /// requires).
    turns: usize,
}

/// What the client sends, line by line, as the reading thread passes it on.
struct Lines {
    rx: mpsc::Receiver<io::Result<String>>,
}

impl Iterator for Lines {
    type Item = io::Result<String>;

    fn next(&mut self) -> Option<io::Result<String>> {
        self.rx.recv().ok()
    }
}

/// `[context N/S]` in a prompt: N of S tokens of context in use, to report. The last one counts:
/// replayed history may hold earlier ones.
fn context_of(text: &str) -> Option<(u64, u64)> {
    let rest = text.rsplit("[context ").next().filter(|_| text.contains("[context "))?;
    let (used, size) = rest.split(']').next()?.split_once('/')?;
    Some((used.trim().parse().ok()?, size.trim().parse().ok()?))
}

/// Compact the context as Claude Code's adapter reports it: a `compact` tool call, its token
/// counts when it completes, then the context's new size. `trigger` is `manual` for `/compact`,
/// `automatic` when it did it by itself.
fn compact<W: Write>(agent: &mut Agent<W>, state: &mut State, id: &str, trigger: &str) -> io::Result<()> {
    let (used, size) = state.context.unwrap_or((0, 200_000));
    let after = used / 8;
    agent.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed",
        "rawOutput": { "trigger": trigger, "preTokens": used, "postTokens": after },
        "_meta": { "claudeCode": { "toolName": "compact" } } }))?;
    state.context = Some((after, size));
    agent.update(json!({ "sessionUpdate": "usage_update", "used": after, "size": size }))
}

/// The "Compact conversation" call starting.
fn compaction_started<W: Write>(agent: &mut Agent<W>, id: &str) -> io::Result<()> {
    agent.update(json!({ "sessionUpdate": "tool_call", "toolCallId": id, "title": "Compact conversation",
        "kind": "think", "status": "in_progress", "_meta": { "claudeCode": { "toolName": "compact" } } }))
}

/// `/compact`: shorten the context, or with `holds` run until stopped, leaving it as it was.
fn compact_turn<W: Write>(
    agent: &mut Agent<W>,
    lines: &mut Lines,
    state: &mut State,
    holds: bool,
) -> io::Result<&'static str> {
    state.turns += 1;
    let id = format!("compact-{}", state.turns);
    compaction_started(agent, &id)?;
    if holds {
        for line in &mut *lines {
            let Ok(msg) = serde_json::from_str::<Value>(&line?) else { continue };
            if msg.get("method").and_then(Value::as_str) == Some("session/cancel") {
                break;
            }
        }
        return Ok("cancelled");
    }
    compact(agent, state, &id, "manual")?;
    Ok("end_turn")
}

// Echo: the test persona

fn echo_turn<W: Write>(
    agent: &mut Agent<W>,
    lines: &mut Lines,
    state: &mut State,
    cwd: &std::path::Path,
    text: &str,
) -> io::Result<&'static str> {
    // `answer <text>`: reply with just that text, as an agent answering a question does. The last
    // such line is the newest ask's; one indented in the replayed history counts, so work that
    // starts again answers as it would have.
    if let Some(answer) = text.lines().rev().find_map(|l| l.trim_start().strip_prefix("answer ")) {
        // `[tool]` in it: a tool call between the parts, as a reply comes in pieces around them.
        state.turns += 1;
        for (i, part) in answer.split("[tool]").enumerate() {
            if i > 0 {
                agent.tool(&format!("a{}-{i}", state.turns), "Read notes.txt", "read", "completed", json!([]))?;
            }
            agent.say(part)?;
        }
        return Ok("end_turn");
    }
    agent.say("You said: ")?;
    agent.say(text)?;
    // `[switch-mode <id>]`: it switches its session's mode by itself, and says so, as Claude
    // Code's adapter does when a person picks a mode on its plan card.
    if let Some(mode) = text.split("[switch-mode ").nth(1).and_then(|r| r.split(']').next()) {
        agent.mode = mode.to_string();
        agent.update(json!({ "sessionUpdate": "current_mode_update", "currentModeId": mode }))?;
    }
    // `[autocompact]`: it compacts by itself mid-turn, as Claude Code does near its limit.
    if text.contains("[autocompact]") {
        state.turns += 1;
        let id = format!("auto-compact-{}", state.turns);
        compaction_started(agent, &id)?;
        compact(agent, state, &id, "automatic")?;
    }
    // `[hold]`: a turn that says what it was told, then runs until it's stopped.
    if text.contains("[hold]") {
        for line in &mut *lines {
            let Ok(msg) = serde_json::from_str::<Value>(&line?) else { continue };
            if msg.get("method").and_then(Value::as_str) == Some("session/cancel") {
                return Ok("cancelled");
            }
        }
        return Ok("cancelled");
    }
    if text.contains("edit") {
        let path = cwd.join("notes.txt").to_string_lossy().into_owned();
        agent.update(json!({ "sessionUpdate": "tool_call", "toolCallId": "e1", "title": "Edit notes.txt",
            "kind": "edit", "status": "completed",
            "content": [{ "type": "diff", "path": path, "oldText": "one\ntwo\n", "newText": "one\n2\nthree\n" }] }))?;
    }
    // `write <file> <text>`: really write the file, where the agent works, and report it.
    for (i, line) in text.lines().filter_map(|l| l.strip_prefix("write ")).enumerate() {
        let (file, content) = line.split_once(' ').unwrap_or((line, ""));
        let path = cwd.join(file);
        std::fs::write(&path, format!("{content}\n"))?;
        let path = path.to_string_lossy().into_owned();
        agent.update(
            json!({ "sessionUpdate": "tool_call", "toolCallId": format!("w{i}"), "title": format!("Edit {file}"),
            "kind": "edit", "status": "completed",
            "content": [{ "type": "diff", "path": path, "oldText": null, "newText": format!("{content}\n") }] }),
        )?;
    }
    // `run <command>` and `fail <command>`: a command with its input and output.
    for (i, line) in text.lines().enumerate() {
        if let Some(command) = line.strip_prefix("run ") {
            agent.run(&format!("x{i}"), command, "completed", &format!("ran {command}"))?;
        } else if let Some(command) = line.strip_prefix("fail ") {
            agent.run(&format!("x{i}"), command, "failed", &format!("error: {command} failed"))?;
        }
    }
    // `[servers]`: the MCP servers this session was given, by name, an address marked.
    if text.contains("[servers]") {
        let names: Vec<String> = state
            .mcp_servers
            .iter()
            .map(|s| {
                let name = s.get("name").and_then(Value::as_str).unwrap_or("?");
                if s.get("type").and_then(Value::as_str) == Some("http") {
                    format!("{name} (address)")
                } else {
                    name.to_string()
                }
            })
            .collect();
        agent.say(&format!(" Servers: {}.", names.join(", ")))?;
    }
    // `[headers]`: the headers each MCP server at an address was given.
    if text.contains("[headers]") {
        let servers: Vec<String> = state
            .mcp_servers
            .iter()
            .filter(|s| s.get("type").and_then(Value::as_str) == Some("http"))
            .map(|s| {
                let headers: Vec<String> = s["headers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|h| format!("{}: {}", h["name"].as_str().unwrap_or("?"), h["value"].as_str().unwrap_or("")))
                    .collect();
                format!("{} [{}]", s["name"].as_str().unwrap_or("?"), headers.join("; "))
            })
            .collect();
        agent.say(&format!(" Headers: {}.", servers.join(", ")))?;
    }
    // `[env NAME]`: NAME as this program's environment has it, and as each MCP server started by
    // command was given it.
    for rest in text.split("[env ").skip(1) {
        let Some((name, _)) = rest.split_once(']') else { continue };
        let mine = std::env::var(name).unwrap_or_else(|_| "unset".into());
        let servers: Vec<String> = state
            .mcp_servers
            .iter()
            .filter(|s| s.get("type").and_then(Value::as_str) != Some("http"))
            .map(|s| {
                let given = s["env"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|var| var["name"].as_str() == Some(name))
                    .and_then(|var| var["value"].as_str())
                    .unwrap_or("unset");
                format!("{}={given}", s["name"].as_str().unwrap_or("?"))
            })
            .collect();
        agent.say(&format!(" Env {name}={mine}; servers: {}.", servers.join(", ")))?;
    }
    let mut stop = "end_turn";
    if text.contains("permission") {
        stop = run_with_permission(agent, lines, "t1", "Run `ls`", " Ran it.", " Skipped it.")?;
    }
    // `ask-change <path>`: ask before changing that file, naming it as Claude Code's adapter does.
    for (i, path) in text.lines().filter_map(|l| l.strip_prefix("ask-change ")).enumerate() {
        let (call, title) = (format!("c{i}"), format!("Edit {path}"));
        let locations = json!([{ "path": path }]);
        agent.update(json!({ "sessionUpdate": "tool_call", "toolCallId": call, "title": title, "kind": "edit",
            "status": "pending", "locations": locations }))?;
        let tool = json!({ "toolCallId": call, "title": title, "kind": "edit", "locations": locations });
        match ask(agent, lines, &format!("perm-{call}"), tool)?.as_deref() {
            Some("allow") => {
                agent.tool_done(&call, "completed")?;
                agent.say(&format!(" Changed {path}."))?;
            }
            Some(_) => {
                agent.tool_done(&call, "failed")?;
                agent.say(&format!(" Skipped {path}."))?;
            }
            None => return Ok("cancelled"),
        }
    }
    for words in std::mem::take(&mut agent.steered) {
        agent.say(&format!(" Steered: {words}"))?;
    }
    for line in text.lines().filter_map(|l| l.strip_prefix("mcp ")) {
        let (tool, arguments) = line.split_once(' ').unwrap_or((line, "{}"));
        let arguments = serde_json::from_str(arguments).unwrap_or_else(|_| json!({}));
        let answer = call_tool(agent, lines, state, tool, arguments)?;
        agent.say(&format!(" Tool said: {answer}"))?;
    }
    if let Some(model) = &state.model {
        agent.say(&format!(" [{model}]"))?;
    }
    // The mode it was put in. It asks the same in every one, so what Rtveli answers shows.
    match agent.mode.as_str() {
        "default" => {}
        "plan" => agent.say(" (plan mode)")?,
        mode => agent.say(&format!(" (mode {mode})"))?,
    }
    if text.contains("[slow]") {
        std::thread::sleep(Duration::from_millis(300));
    }
    Ok(stop)
}

// Demo: the teammate persona

/// What a prompt asks for, without the preamble Rtveli puts around it.
fn request_of(prompt: &str) -> &str {
    const MARKERS: [&str; 4] =
        [" wrote, mentioning you:\n", "The user's new message:\n", "handed you a task:\n", "asks you to do this:\n"];
    let start = MARKERS.iter().filter_map(|m| prompt.rfind(m).map(|i| i + m.len())).max();
    let request = start.map_or(prompt, |i| &prompt[i..]);
    request.split("\n\nWhen you are done").next().unwrap_or(request).trim()
}

/// Learn the agent's name and channel mates from a session's first prompt.
fn learn(state: &mut State, prompt: &str) {
    if let Some(rest) = prompt.strip_prefix("You are ") {
        state.name = rest.split(',').next().map(String::from);
    }
    if let Some(start) = prompt.find("Other agents here:\n") {
        state.others = prompt[start..]
            .lines()
            .skip(1)
            .map_while(|l| l.strip_prefix("- "))
            .filter_map(|l| l.split([':', ' ']).next().map(String::from))
            .collect();
    }
}

fn demo_turn<W: Write>(
    agent: &mut Agent<W>,
    lines: &mut Lines,
    state: &mut State,
    cwd: &std::path::Path,
    prompt: &str,
) -> io::Result<&'static str> {
    learn(state, prompt);
    state.turns += 1;
    let turn = state.turns;
    let id = |base: &str| format!("{base}-{turn}");
    let request = request_of(prompt);
    let ask = request.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| ask.contains(w));
    let resumed = prompt.contains("Rtveli moved you") && !prompt.contains("handed you a task:");

    // A workflow's Decide step, asked first or again after a fallback: say yes, so the demo's
    // workflows go on.
    if prompt.contains(DECIDE_ASK) {
        agent.tool(&id("y1"), "Read the latest changes", "read", "completed", json!([]))?;
        agent.type_out("Yes. I checked the latest changes and the tests pass, so it's good to go on.")?;
        return Ok("end_turn");
    }

    // One of several trying the same thing: each demo agent goes about it its own way.
    if prompt.contains("trying this too, each on their own") {
        let me = state.name.clone().unwrap_or_default();
        let path = cwd.join("src/booking.rs").to_string_lossy().into_owned();
        let (title, old, new, said) = if me.starts_with(['R', 'E']) {
            (
                "Edit src/booking.rs",
                "    tasting.ends_at < self.closes_at\n",
                "    tasting.ends_at <= self.closes_at\n",
                "The check compares `ends_at < closes_at`, so a tasting ending right at closing is refused. I changed it to `<=` and added a test for the last slot. Small and safe.",
            )
        } else {
            (
                "Edit src/booking.rs",
                "    let closes_at = self.closes_at;\n",
                "    let closes_at = self.closes_at.in_zone(&self.cellar.time_zone);\n",
                "Closing time is stored in UTC but tastings in the cellar's local time, so in autumn the last slot looks an hour too long. I compare both in the cellar's time zone; that fixes it for every day, not only the last slot.",
            )
        };
        agent.tool(&id("a1"), "Read src/booking.rs", "read", "completed", json!([]))?;
        let diff = json!([{ "type": "diff", "path": path, "oldText": old, "newText": new }]);
        agent.tool(&id("a2"), title, "edit", "completed", diff)?;
        agent.run(&id("a3"), "cargo test booking", "completed", "running 6 tests\n...\ntest result: ok. 6 passed")?;
        agent.type_out(said)?;
        return Ok("end_turn");
    }
    // Asked to plan first: propose the steps, and wait.
    if prompt.contains("Plan first.") && prompt.contains("propose_plan") {
        let request = request.split("\n\nPlan first.").next().unwrap_or(request).trim();
        let (summary, steps) = demo_plan(request);
        agent.tool(&id("p1"), "Read the booking code", "read", "completed", json!([]))?;
        let answer = call_tool(agent, lines, state, "propose_plan", json!({ "summary": summary, "steps": steps }))?;
        agent.type_out(if answer.starts_with("Your plan") {
            "Here's how I'd do it. I've put the plan up for approval, and I'll wait for a yes before changing anything."
        } else {
            "I couldn't post the plan, so here it is in words. Say the word and I'll start."
        })?;
        return Ok("end_turn");
    }
    // An approved plan: carry it out, step by step, with the steps moving as it goes.
    if let Some(list) = prompt.split("Carry it out now:\n").nth(1) {
        let steps: Vec<String> =
            list.lines().map_while(|l| l.split_once(". ").map(|(_, step)| step.trim().to_string())).collect();
        let entries = |done: usize| -> Value {
            json!(
                steps
                    .iter()
                    .enumerate()
                    .map(|(i, s)| json!({ "content": s, "priority": "medium",
                "status": if i < done { "completed" } else if i == done { "in_progress" } else { "pending" } }))
                    .collect::<Vec<_>>()
            )
        };
        for (i, step) in steps.iter().enumerate() {
            agent.update(json!({ "sessionUpdate": "plan", "entries": entries(i) }))?;
            agent.tool(&id(&format!("s{i}")), step, "other", "completed", json!([]))?;
        }
        agent.update(json!({ "sessionUpdate": "plan", "entries": entries(steps.len()) }))?;
        agent.type_out(&format!("Done: all {} steps of the plan, and the tests pass.", steps.len()))?;
        return Ok("end_turn");
    }
    if resumed {
        agent.tool(&id("r1"), "Read the conversation so far", "read", "completed", json!([]))?;
        agent.type_out("Picking up where the conversation stopped: the work above is done up to the last step, so I'll carry on from there.")?;
        return Ok("end_turn");
    }
    // Someone answered a question it asked.
    if let Some(rest) = prompt.split("answered your question (").nth(1) {
        let answer = rest.split_once("): ").map_or("", |(_, answer)| answer).lines().next().unwrap_or_default().trim();
        agent.type_out(&format!("Thanks: I'll go with \u{201c}{answer}\u{201d}, and carry on from there."))?;
        return Ok("end_turn");
    }
    // Whole words, so "workflow" isn't a flow, "stable" no table and "along" not long.
    let words: Vec<&str> = ask.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let said = |list: &[&str]| words.iter().any(|w| list.iter().any(|l| w == l || w.strip_suffix('s') == Some(l)));
    if said(&["long", "slow"]) {
        return long_turn(agent, lines, turn);
    }
    if said(&["question"]) || ask.contains("ask me") {
        agent.tool(&id("q1"), "Read the cellars' calendars", "read", "completed", json!([]))?;
        let question = json!({ "question": "Which cellar should host the autumn tasting?",
            "options": ["Tsinandali", "Kvareli", "Sighnaghi"] });
        let answer = call_tool(agent, lines, state, "ask_person", question)?;
        agent.type_out(&if answer.starts_with("Asked") {
            "I've asked on the card above: pick a cellar, or write your own answer, and I'll carry on from there."
                .to_string()
        } else {
            format!("I couldn't ask: {answer}")
        })?;
        return Ok("end_turn");
    }
    // The opening verb decides between reviewing and fixing ("Review the expiry fix" is a review).
    let verb = ask.split_whitespace().find(|w| !w.starts_with('@') && *w != "please").unwrap_or_default();
    if matches!(verb.trim_matches(|c: char| !c.is_alphanumeric()), "review" | "check" | "look") {
        agent.tool(&id("v1"), "Read src/booking.rs", "read", "completed", json!([]))?;
        agent.run(
            &id("v2"),
            "cargo test",
            "completed",
            "running 58 tests\n...\ntest result: ok. 58 passed; 0 failed",
        )?;
        agent.type_out("**Approved.** `fits` now uses `<=`, so a tasting that ends exactly at closing time is accepted, and the tests pass.\n\nOne suggestion: add a test for the last slot of the day, so this can't come back.")?;
        return Ok("end_turn");
    }
    if verb == "run" && has(&["test"]) {
        agent.run(
            &id("t1"),
            "cargo test",
            "completed",
            "running 58 tests\n...\ntest result: ok. 58 passed; 0 failed",
        )?;
        agent.type_out("All 58 tests pass: nothing fails this morning.")?;
        return Ok("end_turn");
    }
    // "Deploy the hotfix" is a deploy: an opening verb that ships wins over the words of a fix.
    let ships = matches!(
        verb.trim_matches(|c: char| !c.is_alphanumeric()),
        "deploy" | "ship" | "release" | "publish" | "commit"
    );
    if !ships && has(&["fix", "bug", "failing", "test", "broken"]) {
        agent.run(
            &id("f1"),
            "cargo test booking",
            "failed",
            "running 1 test\ntest booking::last_slot ... FAILED\n\nassertion failed: day.fits(&last_tasting)\n\ntest result: FAILED. 0 passed; 1 failed",
        )?;
        let path = cwd.join("src/booking.rs").to_string_lossy().into_owned();
        let diff = json!([{ "type": "diff", "path": path,
            "oldText": "fn fits(&self, tasting: &Tasting) -> bool {\n    tasting.ends_at < self.closes_at\n}\n",
            "newText": "fn fits(&self, tasting: &Tasting) -> bool {\n    tasting.ends_at <= self.closes_at\n}\n" }]);
        agent.tool(&id("f2"), "Edit src/booking.rs", "edit", "completed", diff)?;
        agent.run(
            &id("f3"),
            "cargo test booking",
            "completed",
            "running 1 test\ntest booking::last_slot ... ok\n\ntest result: ok. 1 passed",
        )?;
        agent.type_out("Fixed. The booking check used `<` where it needed `<=`, so a tasting ending exactly at closing time was refused. `cargo test booking` passes now.")?;
        // Hand the review on when asked to, or to the reviewer it names.
        let reviewer = state.others.iter().find(|o| ask.contains(&o.to_lowercase())).cloned();
        if let Some(reviewer) = reviewer.or_else(|| has(&["review"]).then(|| state.others.first().cloned()).flatten()) {
            agent.say("\n\n")?;
            let task = "Review the booking fix in `src/booking.rs` (`<` became `<=`). Run the tests and reply with your verdict.";
            let answer = call_tool(agent, lines, state, "handoff", json!({ "to": reviewer, "task": task }))?;
            if answer.starts_with("Handed") {
                agent.type_out(&format!("I've handed the review to {reviewer}."))?;
            } else {
                agent.type_out(&format!("I couldn't hand the review to {reviewer}: {answer}"))?;
            }
        }
        return Ok("end_turn");
    }
    if ships || has(&["deploy"]) {
        let deployed = format!("Deployed **{}** to production. Health checks are green.", version_in(request));
        let (intro, title, done, declined) = if has(&["report", "notes"]) {
            (
                "I'll publish it. That posts to the team wiki, so I'm asking first.\n\n",
                "Run `./scripts/publish-notes.sh notes.md`",
                "Published the weekly notes to the team wiki.",
                "Fine, I didn't publish it.",
            )
        } else {
            (
                "I'll ship it. That runs the deploy script, so I'm asking first.\n\n",
                "Run `./scripts/deploy.sh production`",
                deployed.as_str(),
                "Fine, I didn't deploy. Say the word when you're ready.",
            )
        };
        agent.type_out(intro)?;
        return run_with_permission(agent, lines, &id("d1"), title, done, declined);
    }
    let drawing = said(&["diagram", "flow", "flowchart", "chart", "sequence", "gantt", "pie", "state", "architecture"]);
    let maths =
        said(&["math", "maths", "formula", "formulae", "equation", "latex", "forecast", "average", "statistics"]);
    if drawing || maths || said(&["table"]) {
        agent.tool(&id("m1"), "Read bookings.csv", "read", "completed", json!([]))?;
        let mut parts = Vec::new();
        if maths {
            parts.push(MATHS);
        }
        if said(&["table"]) {
            parts.push(TABLE);
        }
        if drawing {
            parts.push(diagram(&said));
        }
        agent.type_out(&parts.join("\n\n"))?;
        return Ok("end_turn");
    }
    if said(&["link"]) {
        agent.tool(&id("k1"), "Open the links in docs/", "fetch", "completed", json!([]))?;
        agent.type_out("I opened all 14 links in the guides, and every one still works.")?;
        return Ok("end_turn");
    }
    if has(&["report", "summary", "weekly", "notes"]) {
        let report = "# Weekly notes\n\n- The last tasting of the day can be booked again\n- Group bookings show the cellar's opening hours\n\
                      - Guides: a new setup guide\n\nNext week: deposits for groups of eight or more.\n";
        agent.run(
            &id("g1"),
            "git log --since=1.week --oneline",
            "completed",
            "a1b2c3d Accept the last tasting slot of the day\n9f8e7d6 Show opening hours on group bookings\n4c5d6e7 Add the setup guide",
        )?;
        let path = cwd.join("notes.md").to_string_lossy().into_owned();
        agent.tool(
            "g2",
            "Edit notes.md",
            "edit",
            "completed",
            json!([{ "type": "diff", "path": path, "newText": report }]),
        )?;
        agent.type_out("This week's notes are in `notes.md`:\n\n- **3 changes** shipped: the last-slot booking fix, opening hours on group bookings, and the setup guide.\n- Next up: deposits for big groups.")?;
        return Ok("end_turn");
    }
    let me = state.name.clone().unwrap_or_else(|| "a demo agent".into());
    agent.type_out(&format!(
        "Sure. Here's how I'd go about it:\n\n1. Look at what's there now.\n2. Make the smallest change that does it.\n3. Check it, and tell you what changed.\n\n_I'm {me}, a scripted demo agent, so I only pretend. Try asking me to fix a bug, review a change, write the weekly notes or deploy; to draw a diagram (a flowchart, or a sequence, gantt, pie, state or architecture diagram), write a formula or a table, ask you a question, or take a long turn you can stop or steer. To do it for real, switch me to Claude Code, Codex or another provider in my settings._"
    ))?;
    Ok("end_turn")
}

/// A plan for what was asked, as the demo's designer would lay it out.
fn demo_plan(request: &str) -> (String, Vec<&'static str>) {
    let ask = request.to_lowercase();
    if ask.contains("group") || ask.contains("deposit") {
        return (
            "Take deposits for group tastings of eight or more".into(),
            vec![
                "Add a deposit field to group bookings in `src/booking.rs`",
                "Charge it when a group of eight or more books",
                "Refund it when the cellar cancels",
                "Test all three, then hand the review to Tamar",
            ],
        );
    }
    let first = request.lines().next().unwrap_or(request).trim_start_matches('@');
    let what = first.split_once(' ').map_or(first, |(_, rest)| rest).trim();
    (
        format!("A plan for: {what}"),
        vec!["Read the code it touches", "Make the smallest change that does it", "Run the tests", "Say what changed"],
    )
}

/// The version a request names (`v3.2.1`), or the release's.
fn version_in(request: &str) -> String {
    request
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !(c.is_alphanumeric() || c == '.')).trim_end_matches('.'))
        .find(|w| w.strip_prefix('v').is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())))
        .unwrap_or("v3.2.0")
        .to_string()
}

/// A longer turn, slow enough to stop, steer or queue behind: steps one after another, then a
/// reply in pieces, a few seconds in all at the demo's pace. A cancel stops it between pieces.
fn long_turn<W: Write>(agent: &mut Agent<W>, lines: &mut Lines, turn: usize) -> io::Result<&'static str> {
    agent.type_out("A longer one, then. I'll go step by step: stop me or steer me at any point.\n\n")?;
    let steps = [
        ("Read src/booking.rs", "read"),
        ("Read src/cellar.rs", "read"),
        ("Run `cargo test`", "execute"),
        ("Edit src/booking.rs", "edit"),
        ("Run `cargo test` again", "execute"),
    ];
    for (i, (title, kind)) in steps.into_iter().enumerate() {
        let call = format!("l{i}-{turn}");
        agent.update(json!({ "sessionUpdate": "tool_call", "toolCallId": call, "title": title, "kind": kind,
            "status": "in_progress" }))?;
        if pause(agent, lines, agent.delay * 12)? {
            agent.tool_done(&call, "failed")?;
            return Ok("cancelled");
        }
        agent.tool_done(&call, "completed")?;
    }
    for piece in [
        "Done. I read the booking and cellar code, ",
        "ran the tests, tightened the closing-time check, ",
        "and ran the tests again: all 58 pass.",
    ] {
        agent.type_out(piece)?;
        if pause(agent, lines, agent.delay * 3)? {
            return Ok("cancelled");
        }
    }
    for words in std::mem::take(&mut agent.steered) {
        agent.type_out(&format!("\n\nAnd as you asked along the way: {words}"))?;
    }
    Ok("end_turn")
}

/// Wait `wait`, seeing to what the client sends meanwhile: `true` once the turn is cancelled.
fn pause<W: Write>(agent: &mut Agent<W>, lines: &mut Lines, wait: Duration) -> io::Result<bool> {
    let until = Instant::now() + wait;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        let line = match lines.rx.recv_timeout(left) {
            Ok(line) => line?,
            Err(mpsc::RecvTimeoutError::Timeout) => return Ok(false),
            // The input closed: nothing more can come, so the turn goes on at its pace.
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                std::thread::sleep(left);
                return Ok(false);
            }
        };
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        match msg.get("method").and_then(Value::as_str) {
            Some("session/cancel") => return Ok(true),
            Some("session/set_mode") => agent.set_mode(&id, &msg)?,
            Some("_session/steering") if agent.steerable => {
                let words = msg.pointer("/params/prompt/0/text").and_then(Value::as_str).unwrap_or_default();
                agent.steered.push(words.to_string());
                agent.reply(&id, json!({ "outcome": "injected" }))?;
            }
            _ => {}
        }
    }
}

/// The diagram a request asks for, by its words; a flowchart unless it names another kind.
fn diagram(said: &impl Fn(&[&str]) -> bool) -> &'static str {
    if said(&["sequence"]) {
        SEQUENCE
    } else if said(&["gantt"]) {
        GANTT
    } else if said(&["pie", "chart"]) {
        PIE
    } else if said(&["state"]) {
        STATE
    } else if said(&["architecture"]) {
        ARCHITECTURE
    } else {
        FLOWCHART
    }
}

// What the demo persona draws and writes. Every diagram and formula here must draw on the desktop
// and on the server: the server's render tests draw each one.

const FLOWCHART: &str = "How a booking goes, from the guest's pick to a seat:

```mermaid
flowchart LR
    A[Guest picks a slot] --> B{Seats left?}
    B -->|Yes| C[Hold the seats]
    C --> D[Booking confirmed]
    B -->|No| E[Waiting list]
```";

const SEQUENCE: &str = "What happens when a guest books:

```mermaid
sequenceDiagram
    participant G as Guest
    participant A as Booking app
    participant C as Cellar
    G->>A: Pick a tasting slot
    A->>C: Seats left?
    C-->>A: Three seats
    A-->>G: Booking confirmed
```";

const GANTT: &str = "The harvest season:

```mermaid
gantt
    title Harvest season
    dateFormat YYYY-MM-DD
    section Vineyard
    Picking :done, pick, 2026-09-01, 21d
    Pressing :active, press, after pick, 10d
    section Cellar
    Fermentation :ferm, after press, 14d
    Open tastings :taste, 2026-09-15, 30d
```";

const PIE: &str = "Last week's bookings by cellar:

```mermaid
pie
    title Bookings by cellar
    \"Tsinandali\" : 148
    \"Kvareli\" : 97
    \"Sighnaghi\" : 67
```";

const STATE: &str = "The states a booking goes through:

```mermaid
stateDiagram-v2
    [*] --> Held
    Held --> Released : timed out
    Held --> Confirmed : paid
    Confirmed --> Tasted
    Confirmed --> Cancelled : cancelled
```";

const ARCHITECTURE: &str = "How the booking app fits together:

```mermaid
flowchart TD
    W[Website] --> API[Booking API]
    P[Phone app] --> API
    API --> DB[(Bookings database)]
    API --> M[Mail service]
    API --> C[Cellar calendars]
```";

const MATHS: &str = "The average of the last four weeks is $\\bar{x} = \\frac{1}{4} \\sum_{i=1}^{4} b_i = 298$ bookings. A straight line through the season forecasts the next week:

$$\\hat{y} = \\beta_0 + \\beta_1 x$$

With $\\beta_0 = 182$ and $\\beta_1 = 14.6$, week 38 comes out at about 328 bookings, give or take 28.";

const TABLE: &str = "| Cellar | Seats | Booked | Full |
|---|---:|---:|---:|
| Tsinandali | 24 | 21 | 88% |
| Kvareli | 16 | 9 | 56% |
| Sighnaghi | 12 | 12 | 100% |";

// Shared

/// Report a command, ask before running it, and say how it went. Returns the stop reason.
fn run_with_permission<W: Write>(
    agent: &mut Agent<W>,
    lines: &mut Lines,
    call: &str,
    title: &str,
    done: &str,
    declined: &str,
) -> io::Result<&'static str> {
    agent.update(json!({ "sessionUpdate": "tool_call", "toolCallId": call, "title": title, "kind": "execute", "status": "pending" }))?;
    let answer = ask(agent, lines, &format!("perm-{call}"), json!({ "toolCallId": call, "title": title }))?;
    let (status, words, stop) = match answer.as_deref() {
        Some("allow") => ("completed", done, "end_turn"),
        Some(_) => ("failed", declined, "end_turn"),
        None => ("failed", "", "cancelled"),
    };
    agent.tool_done(call, status)?;
    if !words.is_empty() {
        agent.type_out(words)?;
    }
    Ok(stop)
}

/// Ask permission for `tool_call` and wait: `Some(option id)`, or `None` once cancelled.
fn ask<W: Write>(
    agent: &mut Agent<W>,
    lines: &mut Lines,
    request_id: &str,
    tool_call: Value,
) -> io::Result<Option<String>> {
    agent.send(&json!({ "jsonrpc": "2.0", "id": request_id, "method": "session/request_permission", "params": {
        "sessionId": SESSION,
        "toolCall": tool_call,
        "options": [
            { "optionId": "allow", "name": "Allow once", "kind": "allow_once" },
            { "optionId": "reject", "name": "Reject", "kind": "reject_once" } ] } }))?;
    for line in &mut *lines {
        let Ok(reply) = serde_json::from_str::<Value>(&line?) else { continue };
        if reply.get("id") == Some(&json!(request_id)) {
            return Ok(reply.pointer("/result/outcome/optionId").and_then(Value::as_str).map(String::from));
        }
        if reply.get("method").and_then(Value::as_str) == Some("session/cancel") {
            return Ok(None);
        }
        if reply.get("method").and_then(Value::as_str) == Some("session/set_mode") {
            let id = reply.get("id").cloned().unwrap_or(Value::Null);
            agent.set_mode(&id, &reply)?;
        }
        if agent.steerable && reply.get("method").and_then(Value::as_str) == Some("_session/steering") {
            let words = reply.pointer("/params/prompt/0/text").and_then(Value::as_str).unwrap_or_default();
            agent.steered.push(words.to_string());
            let id = reply.get("id").cloned().unwrap_or(Value::Null);
            agent.reply(&id, json!({ "outcome": "injected" }))?;
        }
    }
    Ok(None)
}

/// Call `tool` on the session's first MCP server (stdio), the way a real agent would: report the
/// call, ask permission (naming the server in `_meta`, as Claude Code does), start the server,
/// handshake, call, and return the tool's text.
fn call_tool<W: Write>(
    agent: &mut Agent<W>,
    lines: &mut Lines,
    state: &mut State,
    tool: &str,
    arguments: Value,
) -> io::Result<String> {
    let Some(server) = state.mcp_servers.first().cloned() else { return Ok("no MCP server".into()) };
    state.calls += 1;
    let server_name = server["name"].as_str().unwrap_or("server");
    let call_id = format!("mcp-{}", state.calls);
    let title = format!("mcp__{server_name}__{tool}");
    agent.update(json!({ "sessionUpdate": "tool_call", "toolCallId": call_id, "title": title, "kind": "other", "status": "pending" }))?;
    let meta = json!({ "claudeCode": { "toolName": title, "mcpServer": { "name": server_name, "source": "client" } } });
    let answer =
        ask(agent, lines, &format!("perm-{call_id}"), json!({ "toolCallId": call_id, "title": title, "_meta": meta }))?;
    if answer.as_deref() != Some("allow") {
        agent.tool_done(&call_id, "failed")?;
        return Ok("not allowed".into());
    }

    let mut command = Command::new(server["command"].as_str().unwrap_or_default());
    command.args(server["args"].as_array().into_iter().flatten().filter_map(Value::as_str));
    for var in server["env"].as_array().into_iter().flatten() {
        command.env(var["name"].as_str().unwrap_or_default(), var["value"].as_str().unwrap_or_default());
    }
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Ok("could not talk to the server".into());
    };
    for msg in [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "scripted", "version": "0" } } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": tool, "arguments": arguments } }),
    ] {
        writeln!(stdin, "{msg}")?;
    }
    stdin.flush()?;
    let mut result = Value::Null;
    for line in BufReader::new(stdout).lines() {
        let Ok(reply) = serde_json::from_str::<Value>(&line?) else { continue };
        if reply["id"] == json!(2) {
            result = reply["result"].clone();
            break;
        }
    }
    drop(stdin);
    let _ = child.wait();
    let failed = result["isError"].as_bool().unwrap_or(true);
    agent.tool_done(&call_id, if failed { "failed" } else { "completed" })?;
    Ok(result.pointer("/content/0/text").and_then(Value::as_str).unwrap_or("(no answer)").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_found_inside_rtveli_prompts() {
        assert_eq!(request_of("Fix the build"), "Fix the build");
        let mention = "You are Giorgi, an AI agent…\n\nThe user wrote, mentioning you:\n@Giorgi fix the booking test";
        assert_eq!(request_of(mention), "@Giorgi fix the booking test");
        let handoff = "New in #booking-app…\n\nGiorgi handed you a task:\nReview it.\n\nWhen you are done, reply in the channel with what you did.";
        assert_eq!(request_of(handoff), "Review it.");
    }

    #[test]
    fn the_name_and_channel_mates_come_from_the_first_prompt() {
        let mut state =
            State { mcp_servers: vec![], calls: 0, model: None, name: None, others: vec![], turns: 0, context: None };
        learn(
            &mut state,
            "You are Giorgi, an AI agent working with the user and other agents in the Rtveli app.\n\nYou are in the channel #booking-app.\nOther agents here:\n- Tamar: You review changes. (Custom command)\n- Mariam (Codex)\nYou have Rtveli tools…",
        );
        assert_eq!(state.name.as_deref(), Some("Giorgi"));
        assert_eq!(state.others, ["Tamar", "Mariam"]);
    }

    fn demo(prompt: &str) -> String {
        let input = format!(
            "{}\n{}\n{}\n",
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "session/new", "params": { "cwd": "/w", "mcpServers": [] } }),
            json!({ "jsonrpc": "2.0", "id": 3, "method": "session/prompt", "params": { "sessionId": SESSION, "prompt": [{ "type": "text", "text": prompt }] } }),
        );
        let mut output = Vec::new();
        run(
            input.as_bytes(),
            &mut output,
            &Options {
                persona: Persona::Demo,
                delay: Duration::ZERO,
                limited: false,
                resumable: false,
                mcp_http: false,
                steerable: false,
                compacts: Compacts::No,
            },
        )
        .unwrap();
        // The tool calls' titles, then the reply as one text.
        let messages: Vec<Value> =
            String::from_utf8(output).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        let titles: Vec<&str> = messages.iter().filter_map(|m| m.pointer("/params/update/title")?.as_str()).collect();
        let reply: String =
            messages.iter().filter_map(|m| m.pointer("/params/update/content/text")?.as_str()).collect();
        format!("{}\n{reply}", titles.join("\n"))
    }

    #[test]
    fn the_demo_persona_acts_on_what_is_asked() {
        let fix = demo("Fix the failing booking test");
        assert!(fix.contains("Edit src/booking.rs") && fix.contains("Fixed."), "{fix}");
        let report = demo("Write this week's notes");
        assert!(report.contains("Edit notes.md") && report.contains("This week's notes are in"), "{report}");
        let review = demo("Review the booking fix in `src/booking.rs`.");
        assert!(review.contains("Approved.") && !review.contains("Edit src/booking.rs"), "{review}");
        let mentioned = demo("@Tamar please review the change");
        assert!(mentioned.contains("Approved."));
        let other = demo("What's the weather?");
        assert!(other.contains("scripted demo agent"));
    }

    #[test]
    fn the_demo_persona_draws_writes_maths_and_tables() {
        let mermaid = |reply: &str| reply.split("```mermaid\n").nth(1).and_then(|r| r.lines().next()).map(String::from);
        for (ask, first) in [
            ("Draw a diagram of the booking flow", "flowchart LR"),
            ("Show me a sequence diagram", "sequenceDiagram"),
            ("@Levan draw a gantt chart of the harvest", "gantt"),
            ("A pie of bookings by cellar", "pie"),
            ("What states does a booking have?", "stateDiagram-v2"),
            ("Sketch the architecture", "flowchart TD"),
        ] {
            assert_eq!(mermaid(&demo(ask)).as_deref(), Some(first), "{ask}");
        }
        let maths = demo("@Levan forecast next week's bookings");
        assert!(maths.contains("$$\\hat{y} = \\beta_0 + \\beta_1 x$$") && maths.contains("$\\bar{x}"), "{maths}");
        let table = demo("Put yesterday's bookings in a table");
        assert!(table.contains("| Cellar | Seats |"), "{table}");
        let both = demo("Write the month's numbers with formulas and a chart.");
        assert!(both.contains("$$") && both.contains("```mermaid\npie"), "{both}");
    }

    #[test]
    fn the_demo_persona_goes_by_whole_words() {
        let reply = demo("Is the workflow stable, along the way?");
        assert!(!reply.contains("```mermaid") && !reply.contains("| Cellar") && !reply.contains("longer"), "{reply}");
        assert!(reply.contains("scripted demo agent"), "the fallback: {reply}");
        assert!(
            reply.contains("draw a diagram") && reply.contains("ask you a question") && reply.contains("long turn")
        );
    }

    #[test]
    fn the_demo_persona_asks_and_hears_the_answer() {
        // Without the team tools it can only say so.
        assert!(demo("@Mariam ask me a question").contains("I couldn't ask"));
        let answered = "The user's new message:\nThe user answered your question (\"Which cellar?\"): Kvareli";
        assert!(demo(answered).contains("I'll go with \u{201c}Kvareli\u{201d}"));
    }

    #[test]
    fn the_demo_persona_deploys_the_version_asked_for() {
        assert_eq!(version_in("Deploy the hotfix as v3.2.1."), "v3.2.1");
        assert_eq!(version_in("Deploy it."), "v3.2.0");
    }

    /// Runs `prompt` on a demo agent with a pace, then cancels: the stop reason it gives.
    fn cancelled(prompt: &str) -> Value {
        let input = format!(
            "{}\n{}\n{}\n{}\n",
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "session/new", "params": { "cwd": "/w", "mcpServers": [] } }),
            json!({ "jsonrpc": "2.0", "id": 3, "method": "session/prompt", "params": { "sessionId": SESSION, "prompt": [{ "type": "text", "text": prompt }] } }),
            json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": SESSION } }),
        );
        let mut output = Vec::new();
        let options = Options {
            persona: Persona::Demo,
            delay: Duration::from_millis(50),
            limited: false,
            resumable: false,
            mcp_http: false,
            steerable: false,
            compacts: Compacts::No,
        };
        run(input.as_bytes(), &mut output, &options).unwrap();
        let messages: Vec<Value> =
            String::from_utf8(output).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        messages.iter().find(|m| m["id"] == 3).map(|m| m["result"]["stopReason"].clone()).unwrap_or_default()
    }

    #[test]
    fn a_long_demo_turn_stops_when_cancelled() {
        // The cancel waits in the input from the start; a long turn sees it between its steps,
        // which take seconds in all, long after the input was read.
        assert_eq!(cancelled("Take a long turn"), "cancelled");
        assert_eq!(demo("Take a long turn").lines().filter(|l| l.starts_with("Read src/")).count(), 2);
    }

    #[test]
    fn the_demo_persona_answers_a_decide_step_with_yes() {
        let prompt = "The workflow \u{201c}Release\u{201d} asks you to do this:\nFix the failing test?\n\n\
                      Start your reply with the English word Yes or No, then say why in a sentence or two.";
        let reply = demo(prompt);
        let text = reply.lines().last().unwrap_or_default();
        assert!(text.starts_with("Yes. "), "{reply}");
        assert!(!reply.contains("Edit src/booking.rs"), "it answers rather than fixing: {reply}");
    }

    #[test]
    fn deploying_a_hotfix_deploys_rather_than_fixing() {
        let reply = demo("The workflow \u{201c}Hotfix\u{201d} asks you to do this:\nDeploy the hotfix as v3.2.1.");
        assert!(reply.contains("./scripts/deploy.sh production"), "{reply}");
        assert!(!reply.contains("Edit src/booking.rs"), "{reply}");
    }
}
