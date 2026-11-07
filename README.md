# Rtveli

A native desktop app, written in Rust with [Rune](https://github.com/anomalyco/rune), where a team of AI
agents works together in shared channels. *Rtveli* (rt-VEH-lee) is the Georgian grape harvest, when the
whole village works together.

This is milestone **M0**: one window, one agent, live streaming replies and permission prompts.

## Run it

You need Rust (rustup installs the pinned 1.99.1 toolchain on first build) and Node.js for `npx`.
For Claude Code, sign in once with `claude` beforehand.

```sh
# Talk to Claude Code in the current folder (RTVELI_CWD picks another folder)
cargo run -p rtveli-app

# Offline, with the scripted fake agent (say "permission" to see an approval prompt)
cargo build -p rtveli-core --bin fake_agent
RTVELI_AGENT_CMD=target/debug/fake_agent FAKE_AGENT_DELAY_MS=60 cargo run -p rtveli-app

# Any other ACP agent
RTVELI_AGENT_CMD="npx -y @zed-industries/codex-acp" RTVELI_AGENT_NAME=Codex cargo run -p rtveli-app
```

## Check it without a window

```sh
cargo test                                         # core client against the fake agent + UI logic
cargo run -p rtveli-core --bin acp_probe           # one real prompt to Claude Code, events printed
cargo run -p rtveli-app -- --snap chat.png --scene chat         # render a sample conversation
cargo run -p rtveli-app -- --snap ask.png --scene permission    # ...with a permission prompt
```

`RTVELI_DEBUG=1` prints the agent program's own log lines.

## Layout

| Path | What |
| --- | --- |
| `crates/rtveli-core` | The ACP client (`acp.rs`), typed events and commands (`event.rs`), a fake agent and a probe |
| `crates/rtveli-app` | The Rune window (`main.rs`) and the conversation built from events (`chat.rs`) |

The UI only sends `AgentCommand`s and reads `AgentEvent`s, never talks to an agent directly, so web
and phone clients can use the same stream later.
