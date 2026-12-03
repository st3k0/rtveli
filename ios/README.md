# Rtveli for iPhone and iPad

A client of a running Rtveli: it signs in with an invite link and speaks the same HTTP and WebSocket
API as the web client. Agents are programs on a computer, so nothing runs on the phone itself. The
Rtveli it connects to is a server (`rtveli-server`), or the desktop app on your own computer: in
its Settings → Workspace, switch on **Let phones connect**, pair the phone by name, and scan the QR
code it shows.

What it does today: sign in (paste a link, scan its QR code, or open a `rtveli://` link), the list of
chats (swipe one to the right or hold it to **Pin** it at the top, with the same pins as your other
clients), drafts that stay with each chat on the phone between launches, a chat with replies streaming in, steps, diffs, handoffs and checkpoints, permission
questions, workflow approvals (with a note when you reject one), agents' questions and plans,
an agent's ask for a secret ("Rusa asks for GITHUB_TOKEN": owners answer **Set**, **Keep**,
**Replace** or **No**, and members see "Waiting for an owner."), attachments, `@` mentions, Stop, and notifications while the app is open or just left. Under the
message box, **Plan first**, **Ask
several** (in a channel, then **Keep this one** or **Keep and merge** on the attempts card) and,
for a message to one agent, the model that answers it. While the one agent a message goes to is
working, **Steer** beside Send adds it to the work under way instead of queueing it, and **Ask on
the side** (the bubble with a question mark, or the agent's menu) asks an agent about the chat
with the answer in a card only you see. What waits for a busy agent can go sooner or later, be
steered in, run now or be taken out, and owners can pause the agent; holding a message offers
**Fork from here** to owners, and **Reply in thread** (or **Open thread**) to anyone. Under a
message, a line says how each of its threads stands ("1 reply · Rusa is working", "Done · 4
replies"), and tapping it opens the thread's screen: its history, a message box with **Steer**,
**Stop** and **Ask on the side**, and a **…** menu to rename, archive or restore it (and, for
owners, delete it). A member who asks an agent only owners may ask is told so above the message
box ("Only owners may ask Rusa."); its permission questions, questions, plans and site asks
are read-only to them, and stay out of their alerts. The reports threads post show in the chat, and a notification from a thread
opens it. The chat's title opens its details: an agent's face, status and the
step it's on while it works, with Pause and **Export chat…** in its … menu; a channel's members
and how each is. Its context shows how full it is, with **Compact now** for owners (also
**Compact its context** in the agent's and a thread's menus), **Compacting its context** while it
runs, and the last compaction. A drawer over the chats opens the workflows (how each starts, such as **Mondays at 09:00** or
**New issues in st3k0/rtveli**, or what's wrong, such as **GitHub isn't signed in**; how a run
stands, such as **Waiting until 09:12** on a Wait step, and what started it, **Started by GitHub:
#42 Fix the booking time**, with **Open on GitHub** in its menu, or **Started at step 3 by hand**
for a run started part-way on the desktop or the web; and a button to start it, always at the first step), usage (the last 7, 30 or 90 days: today, the period against the one before it and who spent most; each provider's plan windows and the budgets, with **Continue once** for owners on an agent a budget holds; a bar a day in tokens or cost, where a tap on a day says what it spent; who and where it went, a row opening that chat; and each model with its price) and the people
here; the rings at the top of the list show how much of each provider's plan is left, and open
every window of it. The drawer also opens the **Marketplace** (apps to add to agents, with which
of the keys each needs are set or missing; ready-made agents to start from; skills), and Settings
has **Help**: the documentation, reporting a problem, and what's new. For owners, Settings also
has **Secrets**: the list (each name with `••••` and its last four characters, who can use it, and
"Set it again" for one whose value can't be read), adding one (a name, a value hidden unless you
tap the eye, and **Every agent** or chosen agents), tapping one to replace its value, and swiping
to delete it. Settings lists each provider's **Accounts** too: its own sign-in first, then the
accounts added to it, each with its plan used and **In use** or **Limit reached · back at 3:00 PM**;
owners swipe to remove one and use Edit to change their order. Holding a chat, an agent or a workflow opens its menu, as a right-click does on the
desktop; owners can edit an agent (its look, name, instructions, provider, model, folder, branch,
planning, **Compact its context**, **What it may do** and, on a server, who may ask it; the rest stays as it was) or a channel from that menu or the details' … menu. Not yet: the task board, branch
review (and merging a thread), editing workflows (and their templates, import, export and **Run
from this step**), budgets, models' prices and people; adding and editing accounts; renaming a secret, changing who can use it, and typing a Marketplace app's
missing keys as you add it (the phone points to Settings → Secrets); for threads, the **Threads at once** setting, the threads
in a chat's details and the strip's rows for them.

Diagrams (```` ```mermaid ````) and maths (`$…$`, `$$…$$` and the rest, with the same rules as the
desktop, so "$5 to $10" stays words) show drawn in agents' words, in light or dark with the app.
The phone can't draw them itself, so it asks the Rtveli it's connected to (`POST /api/render`,
the server's or the desktop app's) for a picture at the screen's scale, and keeps it for the next
time. Until it arrives, and when it can't be drawn, you see the source. Hold a diagram to copy
its source.

## Layout

| Folder | What's in it |
| --- | --- |
| `RtveliKit/` | A Swift package with everything that isn't a view: the wire types (`Model`), the API client and events socket (`Net`), the store views read (`Store`), what shapes the history (`Present`: grouping, diffs, Markdown, mentions, avatars) and translations (`I18n`). No dependencies. |
| `Rtveli/` | The app: SwiftUI views that read the store and call its actions, and nothing else. |
| `RtveliUITests/` | The app end to end, against a running demo server. |
| `project.yml` | The Xcode project's source ([XcodeGen](https://github.com/yonaskolb/XcodeGen)). `Rtveli.xcodeproj` is generated from it and committed. |

## Build and test

Xcode 16 or later; the app runs on iOS and iPadOS 18 and later.

```sh
cd ios/RtveliKit && swift test          # the package's tests, on the Mac: no simulator needed
```

```sh
xcodebuild -project ios/Rtveli.xcodeproj -scheme Rtveli -destination 'platform=iOS Simulator,name=iPhone 17' build
```

Or open `ios/Rtveli.xcodeproj` and press Run. For a real device, put your team in
`ios/Local.xcconfig` (not committed): `DEVELOPMENT_TEAM = ABCDE12345`.

To try it, start the demo team and open its link in the simulator:

```sh
cargo run -p rtveli-server -- --demo --data /tmp/rtveli-demo     # prints the owner's link
```

```sh
xcrun simctl openurl booted "rtveli-http://127.0.0.1:7420/#token=…"
```

`rtveli://host/#token=…` is an `https://` link under the app's own scheme, and `rtveli-http://` a
plain `http://` one. Plain http reaches only a computer nearby (an IP address, a bare name or a
`.local` name): iOS allows an app that much without encryption and no more, so anything else needs
https in front.

The desktop app's demo works the same way, on port 7421: `cargo run -p rtveli-app -- --demo`, then
Settings → Workspace → Let phones connect → Pair a phone, and open the link it shows (from a
simulator on the same Mac, with `127.0.0.1` in place of the address). What's typed at the computer
shows on the phone as "The computer".

The walkthrough signs in, asks Giorgi in #booking-app, answers Sopo's permission question and
approves the Release workflow in #ops, pressing the real buttons. It is skipped unless it's given a link:

```sh
TEST_RUNNER_RTVELI_LINK="http://127.0.0.1:7420/#token=…" xcodebuild test -project ios/Rtveli.xcodeproj \
    -scheme Rtveli -destination 'platform=iOS Simulator,name=iPhone 17'
```

`TEST_RUNNER_RTVELI_SHOTS=/some/folder` keeps a screenshot of each stage there. Give it a fresh
demo each time, a server's or the desktop app's: it expects the demo's history as it was set up.

## Conventions

- **Views read the store.** `WorkspaceStore` holds what's shown and does what's asked, as `App` does
  in the desktop app. A view never changes state itself, and logic that can be tested without a
  screen goes in `RtveliKit`.
- **Wire types are checked against the server's.** `crates/rtveli-core/tests/wire.rs` writes what a
  server really sends into `RtveliKit/Tests/RtveliKitTests/Fixtures`, and fails when they're out of
  date. After changing a type clients see, run
  `RTVELI_UPDATE_FIXTURES=1 cargo test -p rtveli-core --test wire`, then make `swift test` pass.
  Types a newer server may add to (a status, a kind of entry) keep what they don't know rather than
  fail: an older app must still open.
- **Words go through `tr`.** `tr("Send")`, `trf("Goes to {name}.", ["name": name])`,
  `trn(count, "{n} step", "{n} steps")` and `mark("…")`, keyed by the English, as in the other
  clients. `locales/template.json` is built by reading these calls out of the source, so the string
  comes first and is a plain literal: no `\(…)` in it, no argument label, no constant in its place.
  After adding or changing one: `RTVELI_UPDATE_LOCALES=1 cargo test -p rtveli-i18n`.
- **One design system with the other clients.** Colours, fills, corners and text sizes come from
  `Theme`, which mirrors `ui/style.rs` (and the palette in `retone`) and the `:root` of `style.css`.
  A view uses a token there rather than a value of its own; change all three together.
- **Shared with the other clients:** the history's grouping (`Present/Blocks.swift`, `ui::message::blocks`,
  `blocks()` in `app.js`), agents' avatars (`Present/Avatar.swift` with
  `Avatar.shading`, `ui::avatar` with its `shaded!` macro, `SHAPES`, `SHADING` and `SWATCHES` in
  `app.js`), providers' marks (`Assets.xcassets/Providers`, `ui::logos`, `LOGOS` in
  `app.js`), the Marketplace's app marks (`Assets.xcassets/Apps`, `ui::logos`, `APP_LOGOS` in
  `app.js`) and the Usage page's sums and words (`Present/Spending.swift`, `ui/spend.rs` with
  `ui/usage.rs`, `niceCeiling` to `usageParts` in `app.js`). Change all three together.
- **After adding a target or a build setting,** change `project.yml` and run `xcodegen` in `ios/`
  (`brew install xcodegen`). Files added to `Rtveli/` need nothing: the folder is the target.

The microphone beside Send, in a chat's message box and a thread's, dictates a message with
Apple's speech recognition, in the app's language and on the phone itself where the phone can.
The words go in at the caret as you speak, and nothing is sent until you press Send. Press the
microphone again to stop; it also stops after a two-second pause (five before your first words)
or after a minute. The first time, iOS asks twice: for the microphone, to hear you, and for speech
recognition, to turn what you say into text (iOS asks for that on its own because, where a phone
can't do it itself, Apple's servers do). Refuse either and the box says how to turn them on, with
**Open Settings**. Where the phone has no recognizer for the language, there's no microphone.

## Known limits

- **No push notifications.** The server can't wake a phone, so you're told of things only while the
  app is open, or for the half-minute or so iOS lets it run after you leave it.
- Plain http on a local network sends the link's token unencrypted, as the web client does there.
  That is always so with the desktop app, which has no https: pair on a network you trust.
- The desktop app answers only while it runs and the computer is awake.
