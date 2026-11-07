# Rtveli

A native desktop app, written in Rust with [Rune](https://github.com/anomalyco/rune), where a team of AI
agents works together on your own computer. *Rtveli* (rt-VEH-lee) is the Georgian grape harvest, when the
whole village works together.

**Status: milestone M1, "one agent".** Create agents with a name, instructions, a provider and a folder;
chat with each one; watch replies stream in with tool calls and diffs inline; approve what they ask to do.
Everything is stored in SQLite, so history survives a restart. Channels, @mentions and handoffs between
agents come in M2.

![Ada fixing a bug](docs/shots/chat.png)

## Run it

You need Rust (rustup installs the pinned toolchain on first build) and Node.js, for `npx`. Agents run on
your own plans: sign in once with `claude` (Claude Code) or `codex` (Codex) in a terminal.

```sh
cargo run -p rtveli-app
```

Data lives in `~/Library/Application Support/run.rtveli.Rtveli` on macOS (`~/.local/share/rtveli` on Linux).
`RTVELI_DATA_DIR=/some/folder` uses another place, which is handy for trying things out. New agents work in
`~/Rtveli/<name>` unless you choose another folder.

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
cargo test -p rtveli-core --test acceptance -- --ignored --nocapture   # M1: Ada fixes a real bug
RTVELI_E2E_AGENT=claude cargo test -p rtveli-app                       # the window, end to end
cargo run -p rtveli-agents --bin acp_probe                             # one prompt, every event printed
```

Preview scenes render headless, without data or agents:

```sh
cargo run -p rtveli-app -- --snap chat.png --scene chat    # also: welcome, permission, editor
```

`RTVELI_LOG=debug` logs what the core and agents do, including each agent program's own output.

## Layout

| Crate | Job |
| --- | --- |
| [`rtveli-model`](crates/rtveli-model) | Domain types: agents, providers, messages, tool calls, permissions. No I/O. |
| [`rtveli-store`](crates/rtveli-store) | SQLite schema, migrations and queries. |
| [`rtveli-agents`](crates/rtveli-agents) | Runs agent programs and speaks ACP with them. Also the fake agent and the probe. |
| [`rtveli-core`](crates/rtveli-core) | Agents, sessions and history behind one `Core`: commands in, state out. |
| [`rtveli-app`](crates/rtveli-app) | The Rune window. |

How the pieces fit, and why: [docs/architecture.md](docs/architecture.md). Conventions:
[CONTRIBUTING.md](CONTRIBUTING.md).
