# Contributing

## Before you push

```sh
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
```

CI runs the same three. Real-agent checks are opt-in; see
[docs/developing.md](docs/developing.md#checks-against-real-agents).

After changing the iOS app (`ios/`), also `cd ios/RtveliKit && swift test`, and build the app
([ios/README.md](ios/README.md)). After changing a type that clients see (`Snapshot`, `Message`,
`Command`…), `RTVELI_UPDATE_FIXTURES=1 cargo test -p rtveli-core --test wire` writes the iOS app's
fixtures again; then make its tests pass.

After changing the website (`site/`), `cd site && bun run build`
([site/README.md](site/README.md)).

A change people will notice adds a line to the `# Next` section at the top of
[assets/whats-new.md](assets/whats-new.md): it becomes the next release's notes. Cutting a
release: [docs/releasing.md](docs/releasing.md).

## Conventions

- **Crate boundaries.** Dependencies point app → core → {store, agents, hub} → model. The app never
  imports `rtveli-store` or `rtveli-agents`; it goes through `rtveli-core`, which re-exports the model as
  `rtveli_core::model`. (It uses `rtveli-hub` only to serve `rtveli --mcp`, and `rtveli-agents` only to
  serve `rtveli --demo-agent`.) `rtveli-server` follows the same rule. `rtveli-remote` depends on
  `rtveli-core` only (and on the server in its tests). The app depends on the server's library for
  one thing, serving its own core to phones (`app/phones.rs`): nothing else in the app imports it,
  and the server never depends on the app. `rtveli-i18n` is a leaf (no Rtveli dependencies), so any
  crate may use it: the model does, to `mark` words it gives clients to show. `rtveli-update` is a
  leaf too, used only by the app, to update itself.
- **The app reads a `Workspace`, not a `Core`.** Add a read to the `Workspace` trait (and to
  `Snapshot`, so a server sends it) rather than reaching for `Core`; `Workspace::local()` is for
  previews, tests, and what only this computer's workspace can do: being shared with phones.
- **Agent-facing text.** Prompts and team tool answers are read by models. Keep them short, specific and
  self-contained, and test their exact wording where it matters.
- **State changes go through `Command`.** Add a variant rather than a new public method that mutates
  `Core`, so remote clients get the feature too.
- **Errors.** Library crates return typed errors (`thiserror`), with messages written for the person
  using the app ("An agent named “Ada” already exists."). No `unwrap`/`expect` outside tests (clippy
  warns); a panic is reserved for a broken invariant, with a message saying which.
- **Logging.** Use `tracing`. Nothing prints to stdout or stderr from library code.
- **Storage.** Never edit a shipped migration; add a new one. Store structured fields as JSON only when
  nothing queries them.
- **Tests.** Name a test for the behaviour it checks (`names_are_unique_ignoring_case`). Prefer the fake
  agent or `Core::apply_event` over mocks. UI tests press real buttons in the headless runtime.
- **Server.** Handlers send work to the engine thread with `Engine::read` or `Engine::change`; they
  never hold `Core`. Use `read` for anything that doesn't change the core: clients refetch whenever
  a `change` runs.
  A new command is allowed for members only if it is in `members_may`; the default is owner-only.
  The web client builds the page with DOM calls (`el(...)`), never `innerHTML`.
- **UI.** Views read `&App` and wire handlers to `App` actions; they never change state themselves. Give
  every control a stable `key`, because tests find controls by it. Don't wrap groups of controls in a
  kit `Field`: it takes presses to focus its one control. The history is grouped by
  `ui::message::blocks` (days, your messages, each author's turn with its steps, events), and the
  web client mirrors it in `blocks()` and the iOS app in `Present/Blocks.swift`: change them
  together. Agents' avatars are drawn from their `Look` in `ui::avatar` (with the shading in its
  `shaded!` macro), in `app.js` (`SHAPES`, `SHADING`, `SWATCHES`, `lookForId`) and in the iOS app's
  `Present/Avatar.swift` (`Avatar.shading` for the shading): change them together, so an agent
  looks the same in every client. The website draws them too, from a copy in
  `site/src/looks.ts` that its build checks against `app.js`. The rail's
  icons (`ui::icons`, `RAIL_ICONS` in `app.js`) are shared the same way. Fills that must show
  on the background in light and dark use `ui::tone`, not `surface_raised`.
- **Chat actions post, forms execute.** Something a person does in a conversation goes through
  `App::post` and `Workspace::post`, so a server never makes the window wait; use `execute` only when
  the next screen needs the result.
- **Commits.** One logical change per commit, in the imperative: "Store tool call diffs", not
  "fixes".
