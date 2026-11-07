# Architecture

Rtveli is a Rust workspace of small crates around one core. Dependencies point one way:

```
rtveli-app ──► rtveli-core ──► rtveli-store ──► rtveli-model
                    │                               ▲
                    └────────► rtveli-agents ───────┘
```

- **model** holds plain data (serde, validation, no I/O), so the same types can later cross a network to
  the web and phone clients.
- **store** owns the SQLite file. It is the source of truth for agents and history.
- **agents** starts agent programs and talks the Agent Client Protocol (ACP) with them. Claude Code and
  Codex run through their pinned ACP adapters (`npx`); any other ACP program works as a custom command.
- **core** ties them together behind `Core`.
- **app** draws `Core`'s state with Rune and turns presses into commands.

## The core's contract

Clients never talk to an agent directly:

1. A client changes things with `Core::execute(Command)`. `Command` is a serializable enum (create, update
   or delete an agent; send a message; answer a permission question; cancel), so a remote client can
   later send exactly what the window sends.
2. A client reads state through accessors: `agents()`, `messages(id)`, `status(id)`, `permission(id)`,
   `usage(id)`, `streaming(id)`.
3. Agent programs report on their own threads and call the client's `wake`. The client then calls
   `Core::poll()` on its own thread, which applies the events and stores them.

The window's Rune `poll` hook is exactly that call, so the UI thread is the only one that touches `Core`.

## A message's path

1. You send "fix the sign-in test" to Ada. `Core` starts her session if none runs: it creates the folder and
   spawns the provider's program there.
2. The first prompt of every session comes from the prompt builder (`rtveli_core::prompt`): Ada's
   instructions, then the last 30 stored messages, then your message. Provider sessions are disposable.
   A restart, a crash or an edited agent all start a new one, and the stored history carries the
   context over. Later prompts in the same session go as typed.
3. The ACP client turns the agent's `session/update` notifications into `SessionEvent`s: text chunks,
   thoughts, tool calls (with file diffs), plans, usage, permission requests and turn ends.
4. `Core::poll` applies them to Ada's conversation. New entries are inserted at once; entries that keep
   changing (streamed text, a tool call's status) are marked dirty and written in one transaction per poll.
5. A permission request waits in `Core` until you answer. Your answer goes back to the agent and is
   noted in the history ("Allow once: Run `cargo test`").

## Storage

One SQLite file, WAL mode, foreign keys on. Migrations are SQL strings applied in order and tracked in
`PRAGMA user_version`. A newer file than the build understands is refused, never modified.

| Table | Holds |
| --- | --- |
| `agents` | name (unique, case-insensitive), instructions, provider (JSON), folder |
| `messages` | agent, kind, body (JSON `MessageBody`), time; deleted with their agent |

M2 adds channels and channel membership; messages then belong to a channel.

## Testing

- `rtveli-agents` has a scripted fake ACP agent (`src/bin/fake_agent.rs`), so streaming, permissions,
  cancel and edits are tested without a network. Other crates get its path from
  `rtveli_agents::test_support::fake_agent()`.
- `Core::apply_event` applies an event as if an agent reported it. Preview scenes and tests use it to put
  the app in any state without a process.
- The app's tests run the real view in Rune's headless runtime and press its buttons.
- Real agents are covered by ignored or opt-in tests (see the README), because they need a login and use
  a plan.

## Decisions

- **ACP by hand, not the `agent-client-protocol` crate.** The protocol surface we use is small. A plain
  thread-and-channel client keeps the core free of an async runtime, and the lenient parser copes with
  adapters that differ.
- **The agent uses its own tools.** Rtveli advertises no file system or terminal capability yet, so
  Claude Code and Codex read, edit and run commands themselves, asking permission as they normally would.
- **Rune is pinned to one commit.** It is pre-release. `rune` and `rune-kit` move together, on purpose.
