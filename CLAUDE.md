# Rtveli

A native desktop app in Rust (UI in [Rune](https://github.com/anomalyco/rune)) where a team of AI
agents works together, plus a server with a web client and an iOS app. What it does:
[README.md](README.md). How the pieces fit, and why: [docs/architecture.md](docs/architecture.md).

The project's conventions live in CONTRIBUTING.md and apply to everything you write here:

@CONTRIBUTING.md

## Commands

```sh
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test                                  # everything, against the fake agent; no network
cargo test -p rtveli-core --test core       # one crate, one test file
cargo run -p rtveli-app -- --demo           # the desktop app with scripted agents
cargo run -p rtveli-server -- --demo --data <dir>    # the server and web client, same demo team
cargo run -p rtveli-app -- --snap out.png --scene chat    # render one screen headless
cd ios/RtveliKit && swift test              # the iOS package's tests, on the Mac
cd site && bun run dev                      # the website, at http://localhost:4310
cd site && bun run build                    # the website, built and type-checked
```

## Rules

- **Finish with all three checks.** A change isn't done until `cargo fmt`, clippy with
  `-D warnings` and `cargo test` pass; CI runs the same and fails on any warning. While working,
  and in every agent, test only the crates touched (`cargo test -p <crate>`). Run the full suite
  once, just before opening the pull request, and not again unless something changed after it; a
  change with no Rust in it needs none of the cargo checks. A warm full `cargo test` takes under a
  minute here (a first build after `cargo clean` or a Rune bump, a few minutes; on CI, about
  fifteen). If a warm
  run starts recompiling crates nothing changed in, that's a bug: `cargo test -v --no-run` names
  what's dirty and why. (It happened when the test helper that builds the fake agent passed the
  test's own `CARGO_MANIFEST_DIR` to its inner `cargo build`.) After touching
  `ios/`, also run `swift test` and build the app (command in [ios/README.md](ios/README.md)).
  After touching `site/`, also run `bun run build` there.
- **Keep `target/` from filling the disk.** It grows with every Rune bump and toolchain change,
  and once reached 99 GB with the disk 98% full. At the start of a task that will build Rust, check
  with `du -sh target` and `df -h .`: if `target/` is over 50 GB, or the disk has less than 30 GB
  free, run `cargo clean` before the first build and say so. Only the main session cleans, and
  never while an agent is building, because that deletes the files it's working with. The rebuild
  after it takes a few minutes.
- **Never run the real-agent checks unasked.** Anything behind `--ignored`, `RTVELI_E2E_*` or
  `agent_probe` spends the owner's paid plan. The fake agent and `--demo` cover everything else.
- **Look at UI changes.** Render the screen with `--snap … --scene <name>` and read the PNG rather
  than assuming it looks right. Write it outside `docs/`: stray `*.png` files are ignored by git, and
  the reference shots in `docs/shots/` change only when the screen they show does.
- **Three clients, one behaviour.** The desktop app, the web client (`crates/rtveli-server/src/web/`)
  and the iOS app show the same workspace. When a change touches what they share (history grouping,
  avatars, icons, wire types, words), change all of them in the same commit, or say in the commit
  message which client doesn't have it yet.
- **Changed a wire type?** Rewrite the iOS fixtures with
  `RTVELI_UPDATE_FIXTURES=1 cargo test -p rtveli-core --test wire`, then make `swift test` pass.
- **Changed a string a person reads?** It goes through `tr`/`trf`/`trn`/`mark`, keyed by its English.
  Rewrite the template with `RTVELI_UPDATE_LOCALES=1 cargo test -p rtveli-i18n`
  ([locales/README.md](locales/README.md)).
- **Generated and pinned files.** `ios/Rtveli.xcodeproj` is generated from `ios/project.yml` with
  XcodeGen: edit the YAML and regenerate. Rune is pinned to one commit in `Cargo.toml`, and the
  toolchain in `rust-toolchain.toml` matches it; don't move either unless asked.
  `crates/rtveli-app/src/ui/icons.rs` and `crates/rtveli-server/src/web/icons.js` are written by
  `tools/icons.py` from the Lucide files in `assets/lucide/`: to add an icon, add its name to
  `NAMES` there and run the script, rather than editing either output.
- **No `unsafe`, no `unwrap`/`expect`/`dbg!`/`todo!` outside tests.** The workspace lints forbid the
  first and warn on the rest, which CI turns into errors. Don't silence a lint with `#[allow]` to get
  past it; fix the code, or say why it can't be fixed.
- **Fix a flaky test at its cause.** Tests run against real threads and timers; when one fails
  sometimes, find the race rather than adding a sleep or a retry.
- **Keep the docs true.** A change in what the app does updates `docs/features.md` or
  `docs/workflows.md` (the README only for a headline feature, the install or the commands; and
  `docs/architecture.md`, `docs/self-hosting.md` or `ios/README.md` where they describe it) in the
  same piece of work. The website in `site/` says what the app does too: when a feature it
  describes changes, change its words (`site/src/content.ts` and the components).

## Agents

Project agents live in `.claude/agents/`. Do a small change in a known place yourself; delegate
bigger work, giving each agent one focused task:

- `ux-designer`: renders screens and writes a ranked change list; edits nothing.
- `rune-scout`: answers "can Rune do X, and how?" from the pinned source; edits nothing.
- `rune-ui-engineer`: the desktop UI (`crates/rtveli-app`), built with Rune.
- `rust-engineer`: core, store, agents, hub, model and the server's Rust.
- `clients-parity`: ports a change to the web client and the iOS app.
- `docs-writer`: README, `docs/`, `ios/README.md` and `site/` words.
- `reviewer`: read-only review of the branch before its PR.

UI work usually runs ux-designer (plus rune-scout when it needs something new from Rune) →
rune-ui-engineer → clients-parity → docs-writer → reviewer; core work rust-engineer →
(clients-parity if a wire type changed) → docs-writer → reviewer. Agents don't commit or open PRs;
the main session does, grouped as below. Agents test only what they touched: never ask one to run
the full suite, and don't re-run it after an agent's scoped checks pass.

## Writing

- Words in the app, in errors and in docs are for the person using it: plain, specific, no jargon
  ("An agent named “Ada” already exists."). Comments say why, not what.
- Commit subjects are one imperative sentence saying what the change does for the person or the
  code ("Let phones connect to the desktop app"), with no prefix like `feat:`. The body says what
  was wrong or missing and what happens now, in prose.
- Every change reaches `main` the same way: a topic branch, a pull request opened for it, then the
  pull request merged. Never commit on `main`, and never merge a branch into it locally.
  Group work into PRs by task: one PR for a coherent task, small related fixes together, and a
  separate PR per platform only when a part is big or independent (iOS needing its own build).
  Not one PR per change.
