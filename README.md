# Rtveli

A native desktop app, written in Rust with [Rune](https://github.com/anomalyco/rune), where a team of AI
agents works together on your own computer. *Rtveli* (rt-VEH-lee) is the Georgian grape harvest, when the
whole village works together.

**Status: milestone M2, "team" (the MVP).** Create agents with a name, instructions, a provider and a
folder. Put them in channels and `@mention` them. They hand work to each other through Rtveli's team
tools, and replies stream in with tool calls and diffs inline. Everything is stored in SQLite, so history
survives a restart.

![Ada hands the review to Linus in #launch](docs/shots/team.png)

## Run it

You need Rust (rustup installs the pinned toolchain on first build) and Node.js, for `npx`. Agents run on
your own plans: sign in once with `claude` (Claude Code) or `codex` (Codex) in a terminal. For local
models, run [Ollama](https://ollama.com) and pull a model.

```sh
cargo run -p rtveli-app
```

- **Agents** each have a direct channel. Message one there, or add several to a **channel** and mention
  them: `@Ada fix the sign-in test, then hand the review to Linus`. `@all` asks everyone.
- **Team tools.** Claude Code, Codex and other ACP agents get four tools: `handoff`, `post_message`,
  `read_channel` and `list_members`. Rtveli approves these itself and limits handoff chains (4 deep, 20
  an hour per channel). Everything else an agent asks to do still comes to you.
- **Providers:** Claude Code, Codex, Ollama (chat only: no files, commands or handoffs), or any ACP agent
  program as a custom command.

Data lives in `~/Library/Application Support/run.rtveli.Rtveli` on macOS (`~/.local/share/rtveli` on Linux).
`RTVELI_DATA_DIR=/some/folder` uses another place. New agents work in `~/Rtveli/<name>` unless you choose
another folder.

Offline, with the scripted fake agent: build it with `cargo build -p rtveli-agents --bin fake_agent`, then
create an agent with provider **Custom** and the command `/full/path/to/target/debug/fake_agent`. Say
"permission" to see an approval prompt, or "edit" to see a diff.

## Develop

```sh
cargo test                       # everything, against the fake agent; no network
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

Checks against real agents, which use your plan:

```sh
# M1 and M2 acceptance: Ada fixes a real bug; Ada hands the review to Linus, who finishes it alone
cargo test -p rtveli-core --test acceptance -- --ignored --nocapture --test-threads 1
RTVELI_E2E_AGENT=claude cargo test -p rtveli-app      # the window, end to end
cargo run -p rtveli-agents --bin acp_probe            # one prompt, every event printed
cargo run -p rtveli-agents --bin acp_probe -- --codex "Say hi."
cargo run -p rtveli-agents --bin acp_probe -- --ollama llama3.2 "Say hi."
```

Preview scenes render headless, without data or agents:

```sh
cargo run -p rtveli-app -- --snap team.png --scene team
# also: welcome, chat, permission, agent-editor, channel-editor
```

`RTVELI_LOG=debug` logs what the core, the hub and agents do, including each agent program's own output.

## Layout

| Crate | Job |
| --- | --- |
| [`rtveli-model`](crates/rtveli-model) | Domain types: agents, providers, channels, messages, tool calls, permissions, mentions. No I/O. |
| [`rtveli-store`](crates/rtveli-store) | SQLite schema, migrations and queries. |
| [`rtveli-agents`](crates/rtveli-agents) | Agent sessions: ACP programs and Ollama. Also the fake agent and the probe. |
| [`rtveli-hub`](crates/rtveli-hub) | The team tools: the MCP server agents start, and the core's end of it. |
| [`rtveli-core`](crates/rtveli-core) | Agents, channels, sessions and history behind one `Core`: commands in, state out. |
| [`rtveli-app`](crates/rtveli-app) | The Rune window (and `rtveli --mcp`). |

How the pieces fit, and why: [docs/architecture.md](docs/architecture.md). Conventions:
[CONTRIBUTING.md](CONTRIBUTING.md).

## Known issues

- **Codex with a newer model in `~/.codex/config.toml`.** The newest Codex ACP adapter (0.16.0) bundles
  an older Codex than the current CLI. If your config names a model the adapter doesn't know, every turn
  fails with "Internal error". Pick a model the adapter knows, or wait for an adapter update.
- Only tested on macOS so far.
