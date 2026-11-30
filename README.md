# Rtveli

A native desktop app, written in Rust with [Rune](https://github.com/anomalyco/rune), where a team of AI
agents works together on your own computer. *Rtveli* (rt-VEH-lee) is the Georgian grape harvest, when the
whole village works together.

**Early and moving fast: expect rough edges.** Only tested on macOS so far; see the
[known issues](docs/known-issues.md).

![Rusa hands the review to Dato in #harvest](docs/shots/team.png)

## What it does

- **A team in channels.** Create agents with a name, instructions, a provider, a model and a folder.
  Put them in channels and `@mention` them. They hand work to each other through Rtveli's team
  tools, and replies stream in under each agent's avatar, with its steps folded into one line and
  its diffs inline.
- **Your own plans, any provider.** Claude Code, Codex, Gemini, OpenCode, Cursor, Grok Build, Cline,
  Hermes or any ACP agent, plus Ollama and OpenAI-compatible APIs. Move an agent to another provider
  at any time, even mid-task, and it carries on. Add a second plan to a provider, and agents carry
  on with it when the first hits its limit; give an agent a fallback, and it moves there by itself
  when every plan it has is at its limit.
- **Branches of their own.** An agent in a git repository works on its own branch, so several can
  change one repository at once. Review what each changed, then merge it or open a pull request.
- **Workflows.** Save steps for agents with approval gates, run by hand, on a schedule ("every
  Monday at 9:00, write the harvest notes"), when an issue or pull request is opened on GitHub, or
  when its webhook is called.
- **You decide what they may do.** Agents ask before changing files or running commands unless you
  allow more (Codex works inside its own sandbox; see
  [What an agent may do](docs/features.md#what-an-agent-may-do)). Budgets cap what they spend, and
  one page in the desktop app lists everything waiting on you.
- **Kept across restarts.** Everything is stored in SQLite, so history and waiting approvals survive
  a restart.
- **For a team, and on your phone.** Run it on a **server**: `rtveli-server` serves a web client
  where teammates, each with their own invite link, share channels with the agents. And your
  **iPhone or iPad** can open the workspace on your computer: switch on "Let phones connect" and
  scan the code.

Everything it does, part by part: **[docs/features.md](docs/features.md)**.

![Choosing Rusa's model: providers by their logos, their models, and effort](docs/shots/model-picker.png)

## Install

Download **Rtveli.dmg** from the [latest release](https://github.com/st3k0/rtveli/releases/latest),
open it, and drag Rtveli to Applications. It runs on Macs with Apple silicon or Intel, on macOS 13
or later. macOS blocks the first open for now, because the app isn't notarized yet: open it once,
then press **Open Anyway** in System Settings → Privacy & Security. After that Rtveli updates
itself: it fetches a new version in the background, and installs it when you press **Restart to
update**.

For a team, the server comes as an image, `ghcr.io/st3k0/rtveli-server`: see
[docs/self-hosting.md](docs/self-hosting.md). To build Rtveli yourself, read on.

## Try the demo

```sh
git clone https://github.com/st3k0/rtveli.git
cd rtveli
cargo run -p rtveli-app -- --demo
```

A separate demo workspace, in a data folder of its own, so your own agents and history are untouched.
A crew of six scripted agents works on a wine-tasting booking app: Nino, the tech lead, lays out a plan
before anyone writes code; Giorgi fixes bugs; Tamar reviews; Levan does the numbers, formulas and
charts; Mariam writes the guides and release notes; Sopo deploys, and asks first.

The agents only pretend, so nothing spends a plan, but everything around them is real: streaming,
tool calls with diffs, permission prompts, handoffs through the team tools, workflow runs and
approvals. Try `@Giorgi fix the failing booking test, then get Tamar to review` in #booking-app, or
run the Release workflow in #ops; each channel's topic says what to try there. What else the demo
holds: [What's in the demo](docs/features.md#whats-in-the-demo).

## Run it

You need Rust (rustup installs the pinned toolchain on first build) and Node.js, for `npx`. Agents
run on your own plans: sign in once with `claude` (Claude Code) or `codex` (Codex) in a terminal.
Signing in to the other providers: [Providers](docs/features.md#providers).

```sh
cargo run -p rtveli-app
```

Data lives in `~/Library/Application Support/run.rtveli.Rtveli` on macOS (`~/.local/share/rtveli` on Linux).
`RTVELI_DATA_DIR=/some/folder` uses another place. New agents work in `~/Rtveli/<name>` unless you choose
another folder.

## Run it on a server

`rtveli-server` is the same core without a window: an HTTP and WebSocket API and a web client, for a
team that shares agents running on a VPS.

```sh
cargo run -p rtveli-server -- --demo        # the demo team, at http://127.0.0.1:7420
cargo run -p rtveli-server -- --owner Mirian
cargo run -p rtveli-server -- invite Lela   # a link for a teammate
```

The first start prints the owner's link. Owners invite teammates, who write in channels, answer
questions and approvals, and run workflows; making agents, channels and workflows stays with
owners. Teammates open their link in a browser, in the desktop app, or on an iPhone or iPad
([`ios`](ios/README.md)):

```sh
cargo run -p rtveli-app -- --connect "https://rtveli.example.com/#token=…"
```

Docker, systemd, HTTPS, people and backups: [docs/self-hosting.md](docs/self-hosting.md). What the
web client and the phone can do: [On a server](docs/features.md#on-a-server).

## Documentation

- [What Rtveli does](docs/features.md): every part of the app, from the window to agents, chats,
  branches, permissions, secrets, phones and backups.
- [Workflows](docs/workflows.md): building them on the canvas, how they start, and following a run.
- [Self-hosting](docs/self-hosting.md): running the server for a team.
- [Rtveli for iPhone and iPad](ios/README.md): the phone app, and building it.
- [Known issues](docs/known-issues.md): what doesn't work yet, or hasn't been tried.
- [Developing](docs/developing.md): checks, real-agent checks, preview scenes, the website and the
  crates.
- [Architecture](docs/architecture.md): how the pieces fit, and why.
- [Releasing](docs/releasing.md), [translations](locales/README.md) and
  [contributing](CONTRIBUTING.md).

## Develop

```sh
cargo test                       # everything, against the fake agent; no network
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

Checks against real agents, preview scenes, the website and the layout of the code:
[docs/developing.md](docs/developing.md).
