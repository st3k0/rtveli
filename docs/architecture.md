# Architecture

Rtveli is a Rust workspace of small crates around one core. Dependencies point one way:

```
rtveli-app ──► rtveli-core ──┬──► rtveli-store ──┐
     │                       ├──► rtveli-agents ─┼──► rtveli-model
     └───────────────────────┴──► rtveli-hub     │
                                                 ┘
```

- **model** holds plain data (serde, validation, no I/O): agents, providers, channels, messages, tool
  calls, permissions, and `@mention` parsing. The same types can later cross a network to the web and
  phone clients.
- **store** owns the SQLite file. It is the source of truth for agents, channels and history.
- **agents** runs agent sessions behind one `Session` type: ACP agent programs (Claude Code and Codex
  through their pinned adapters, or any ACP program as a custom command), and Ollama's HTTP chat API.
- **hub** gives agents Rtveli's team tools: an MCP server they start themselves, which relays each call
  to the core.
- **core** ties them together behind `Core`.
- **app** draws `Core`'s state with Rune and turns presses into commands. The same binary is the team
  tools' MCP server when started as `rtveli --mcp`, so the app is one program to ship.

## The core's contract

Clients never talk to an agent directly:

1. A client changes things with `Core::execute(Command)`. `Command` is a serializable enum (agents,
   channels, sending, answering permission questions, stopping), so a remote client can later send
   exactly what the window sends.
2. A client reads state through accessors: `agents()`, `channels()`, `messages(channel)`,
   `status(agent, channel)`, `busy(channel)`, `permissions(channel)`, `queued(agent, channel)` and so on.
3. Agents report on their own threads and call the client's `wake`. The client then calls `Core::poll()`
   on its own thread, which applies and stores what they reported, answers team tool calls, and starts
   waiting turns. The window's Rune `poll` hook is exactly that call, so only the UI thread touches
   `Core`.

## Channels and sessions

Everything is a channel. Every agent has a **direct channel** with the user, created and deleted with
it (an M1 database's conversations moved into these). **Group channels** have members.

Each agent has **one session per channel** it works in, so each channel is its own context. A message in a
direct channel goes to its agent. In a group channel it goes to the agents it mentions (`@Ada`, `@all`),
or to the only member if there is one. Mentioning an agent who isn't a member posts a notice instead.

Each (agent, channel) has a **queue**. A message or handoff for a busy agent waits, and the next one
starts when the turn ends. Stop clears the channel's turns and queues. Stop all does that everywhere.

## A turn's prompt

Provider sessions are disposable: a restart, a crash or an edited agent all start a new one. The prompt
builder (`rtveli_core::prompt`) makes up for it:

- The **first prompt of a session** carries the agent's instructions and, in a group channel, the channel's
  name, topic, other members and their roles, plus how the team tools work. Then come the last 30 stored
  messages, then what this turn is for.
- **Later prompts** carry what others said in the channel since the agent's last turn, then what the turn
  is for: the user's message, or "Ada handed you a task: …".

A direct channel's first message with no instructions and no history goes as typed, and later ones too.

## Team tools and handoffs

Every ACP session gets an MCP server named `rtveli` (the app itself, run as `rtveli --mcp`), with four tools:

| Tool | Does |
| --- | --- |
| `handoff(to, task)` | Posts a handoff in the channel and queues the task for that agent |
| `post_message(text)` | Posts an update as the agent |
| `read_channel(limit)` | The channel's latest messages, as text |
| `list_members()` | Who is here, their roles, busy or free |

```
agent ──stdio MCP──► rtveli --mcp ──TCP 127.0.0.1, one JSON line each way──► Hub ──► Core::poll
```

Each session gets a random 128-bit token, so the hub knows which agent in which channel is calling, and
other local programs can't call the tools. The core runs each call on the UI thread, during `poll`.

Rtveli approves its own tools' permission prompts itself. They can only post in the channel and queue
work, within limits:

- **Depth.** Work may be handed on at most `MAX_HANDOFF_DEPTH` (4) times in one chain.
- **Rate.** A channel may have at most `MAX_HANDOFFS_PER_HOUR` (20) handoffs an hour.

Other tools' permission prompts still go to the user. Ollama sessions have no tools at all.

## Storage

One SQLite file, WAL mode, foreign keys on. Migrations are SQL strings applied in order and tracked in
`PRAGMA user_version`. A newer file than the build understands is refused, never modified.

| Table | Holds |
| --- | --- |
| `agents` | name (unique, case-insensitive), instructions, provider (JSON), folder |
| `channels` | kind (group or direct), name, topic; a direct channel's agent (deleted with it) |
| `channel_members` | channel, agent, position |
| `messages` | channel, author (JSON, with the agent's name at the time), kind, body (JSON), time |

Messages keep their author's name, so what a deleted agent said in a group channel still reads well.

New entries are written at once. Entries that keep changing (streamed text, a tool call's status) are
marked dirty and written in one transaction per poll.

## Testing

- `rtveli-agents` has a scripted fake ACP agent (`src/bin/fake_agent.rs`). It streams, asks permission,
  reports edits, and calls MCP tools (an `mcp <tool> <json>` line in its prompt), so handoffs run for real
  through `rtveli-mcp` and the hub without a network. Other crates get workspace binaries from
  `rtveli_agents::test_support`.
- `Core::apply_event` and `Core::post_as` put the core in any state without a process; preview scenes
  use them.
- The app's tests run the real view in Rune's headless runtime, hover and press its controls.
- Real agents are covered by opt-in tests (see the README), because they need a login and use a plan.

## Decisions

- **ACP by hand, not the `agent-client-protocol` crate.** The protocol surface we use is small. A plain
  thread-and-channel client keeps the core free of an async runtime, and the lenient parser copes with
  adapters that differ.
- **Team tools over stdio MCP, relayed over TCP.** Every ACP agent must support stdio MCP servers;
  HTTP MCP is optional. The relay keeps the tools' logic in the core, where the state is.
- **One session per agent per channel.** Context stays clean per channel, at the cost of one agent
  process per channel an agent is active in.
- **Rune is pinned to one commit.** It is pre-release. `rune` and `rune-kit` move together, on purpose.
