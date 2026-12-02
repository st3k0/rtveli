# Developing Rtveli

Building Rtveli from source, testing it, and how the code is laid out. The project's conventions
are in [CONTRIBUTING.md](../CONTRIBUTING.md); how the pieces fit, and why, in
[architecture.md](architecture.md).

## Checks

```sh
cargo test                       # everything, against the fake agent; no network
cargo clippy --all-targets -- -D warnings
cargo fmt --check
cd site && bun run build       # the website, after changing it
```

## Checks against real agents

These use your plan, so they run only when you ask for them:

```sh
# Milestone acceptance: M1 Ada fixes a real bug; M2 Ada hands the review to Linus, who finishes it
# alone; M3 Ada moves from Claude Code to Codex mid-task and Codex finishes; M4 the weekly report runs
# on schedule and waits for approval
RTVELI_E2E_CODEX_MODEL=gpt-6-luna cargo test -p rtveli-core --test acceptance -- --ignored --nocapture --test-threads 1
RTVELI_E2E_AGENT=claude cargo test -p rtveli-app      # the window, end to end
cargo run -p rtveli-agents --bin agent_probe          # one prompt, every event printed
cargo run -p rtveli-agents --bin agent_probe -- --codex --model gpt-6-luna "Say hi."
cargo run -p rtveli-agents --bin agent_probe -- --gemini "Say hi."
cargo run -p rtveli-agents --bin agent_probe -- --ollama llama3.2 "Say hi."
```

## A fake agent

To try agents offline, build the scripted fake agent with `cargo build -p rtveli-agents --bin
fake_agent`, then create an agent with provider **Custom** and the command
`/full/path/to/target/debug/fake_agent`. Say "permission" to see an approval prompt, or "edit" to
see a diff.

## Preview scenes

Preview scenes render headless, without data or agents:

```sh
cargo run -p rtveli-app -- --snap team.png --scene team
# also: welcome, chat, permission, agent-editor, channel-editor, workflow, approval, phones,
# usage, usage-quarter, usage-empty
```

## Logs

`RTVELI_LOG=debug` logs what the core, the hub and agents do, including each agent program's own
output.

## The website

The pages that say what Rtveli is live in [`site`](../site/README.md): a home page and a "Get Rtveli"
page, built with TanStack Start and written out as static HTML. Their screenshots are the reference
shots in `docs/shots`, copied in at build time.

```sh
cd site && bun install && bun run dev    # http://localhost:4310
```

## Releases

Versions, cutting a release, and the keys and certificates it uses: [releasing.md](releasing.md).

## Layout

| Crate | Job |
| --- | --- |
| [`rtveli-model`](../crates/rtveli-model) | Domain types: agents, providers, channels, messages, tool calls, permissions, mentions. No I/O. |
| [`rtveli-store`](../crates/rtveli-store) | SQLite schema, migrations and queries. |
| [`rtveli-agents`](../crates/rtveli-agents) | Agent sessions: ACP programs, Codex, and HTTP chat APIs. Also the fake agent and the probe. |
| [`rtveli-hub`](../crates/rtveli-hub) | The team tools: the MCP server agents start, and the core's end of it. |
| [`rtveli-core`](../crates/rtveli-core) | Agents, channels, sessions and history behind one `Core`: commands in, state out. |
| [`rtveli-app`](../crates/rtveli-app) | The Rune window (and `rtveli --mcp`). Serves its workspace to phones nearby when asked. |
| [`rtveli-server`](../crates/rtveli-server) | The core over HTTP and WebSocket, people and their tokens, and the web client: a program, and the library the desktop app serves phones with. |
| [`rtveli-i18n`](../crates/rtveli-i18n) | Translations, keyed by the English, shared by the desktop app and the web client. |
| [`rtveli-remote`](../crates/rtveli-remote) | A server's workspace for the desktop app, behind the same `Workspace` trait as the core. |
| [`rtveli-update`](../crates/rtveli-update) | The Mac app updating itself from GitHub Releases: finds the newest release, checks its signature, swaps the app for it. |
| [`ios`](../ios) | Rtveli for iPhone and iPad, in SwiftUI: a client of a server or of the desktop app, like the web client. |
| [`site`](../site) | The website: what Rtveli is and where to get it. Not part of the Rust workspace. |
