# Rtveli

A native desktop app, written in Rust with [Rune](https://github.com/anomalyco/rune), where a team of AI
agents works together on your own computer. *Rtveli* (rt-VEH-lee) is the Georgian grape harvest, when the
whole village works together.

**Early and moving fast: expect rough edges.** Create agents with a name, instructions, a provider, a model and a
folder. Put them in channels and `@mention` them. They hand work to each other through Rtveli's team
tools, and replies stream in under each agent's avatar, with its steps folded into one line and its
diffs inline. Move an agent to another provider at any
time, even mid-task, and it carries on. Add a second plan to a provider, and agents carry on with it
when the first hits its limit; give an agent a fallback, and it moves there by itself when every plan
it has is at its limit. Save **workflows**: steps for agents with approval gates, run by hand, on a schedule
("every Monday at 9:00, write the harvest notes") or when an issue is opened on GitHub. Everything is stored in SQLite, so history and
waiting approvals survive a restart. Or run it on a **server** for your team: `rtveli-server` serves a
web client where teammates, each with their own invite link, share channels with the agents. And
your **iPhone or iPad** can open the workspace on your computer: switch on "Let phones connect"
and scan the code.

![Rusa hands the review to Dato in #harvest](docs/shots/team.png)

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

The channels already have history in them. #start-here says what to try, and one message there shows
every kind of formatting, maths and a diagram. #booking-app has a fix with its diff, a handoff, a
review, two threads and a plan waiting for your approval; #analytics has formulas, charts and a
forecast thread; #docs has a guide with diagrams and an answered question; #ops has a past release,
whose approval was rejected and then approved, and a deploy that was allowed. There are direct
messages with Levan and Mariam, four tasks on the board, two memories, a skill, and five workflows:
Release, Weekly notes, Morning check, Hotfix and Monthly report, between them every kind of step.

The agents only pretend, so nothing spends a plan, but everything around them is real: streaming,
tool calls with diffs, permission prompts, handoffs through the team tools, workflow runs and
approvals. Try `@Giorgi fix the failing booking test, then get Tamar to review` in #booking-app, or run
the Release workflow in #ops; each channel's topic says what to try there. Ask any agent for a diagram,
a formula, a table, or to ask you a question; ask for something long, and the turn is slow enough to
try **Stop**, steering and the queue. To make an agent real, switch its provider in its settings. A
demo set up by an older version of Rtveli is cleared and set up again the next time it opens.

## Run it

You need Rust (rustup installs the pinned toolchain on first build) and Node.js, for `npx`. Agents run on
your own plans: sign in once with `claude` (Claude Code) or `codex` (Codex) in a terminal; Gemini asks you
to sign in on its first start. OpenCode, Cursor, Grok, Cline and Hermes run your own installed CLIs
(`opencode`, `cursor-agent`, `grok`, `cline`, `hermes`), signed in as they are in a terminal; if one
isn't installed, Rtveli says how to install it. Settings → Providers → Check sign-in tells you which
are installed and signed in, without starting an agent. For local models, run
[Ollama](https://ollama.com) and pull a model.

```sh
cargo run -p rtveli-app
```

- **The top bar** starts with the button that folds the list (⇧⌘B). In its middle, **Find** opens
  the palette (⌘K); Stop all sits at its right while anything runs. The web client has the same
  bar.
- **The rail** down the left starts with **+** (a new channel, agent, task or workflow), then the
  bell (what waits on you, with how many things do), then switches between Chats (channels and
  agents' direct messages: the ones you pinned at the top, then the latest first), Agents (every agent, with what each is on now), the
  task board and Workflows. Below them sit the providers your agents run on, each with a dot at
  its corner (green when ready, blue while working, amber when a plan ran out) and a ring around
  its mark for how much of the plan is used; then **Usage** (what the team spent and its budgets, across the whole window), the **Marketplace**, Settings, **Help** (the keyboard shortcuts, the
  documentation, reporting a problem, and what's new), and at the foot the **workspace**: this
  computer, or a server and who you are there, with a dot for whether it answers. Press it for
  the workspace's settings, connecting to a server, copying its address or going back to this
  computer.
- **Updates.** The Mac app from a release checks for a new version a minute after it opens and once
  a day, downloads it in the background, and checks its signature before anything happens. Nothing
  installs until you press **Restart to update**: in Settings → About (with **Check for updates**
  and what's new in that version), in **Help** on the rail (its **?** gets a dot once a version is
  ready), or from the palette. If agents on this computer are at work, it asks first, since
  restarting stops them mid-task. Rtveli then checks the download again, replaces itself where it
  is and opens again. Opened from the disk image, or from a folder it can't write to, it asks to be
  moved to Applications first and downloads nothing. Turn checking off with
  Settings → General → **Check for updates automatically**. A copy built from source doesn't update
  itself. Only the desktop app does this: the web client comes with the server (update its image),
  and the iPhone app is installed on its own.
- **Right-click menus.** A chat in the list (open it, mark it read, pin it, edit or export it), an
  agent (its chat, pinning its chat, editing it, pausing it, its changes), a workflow (run it now, edit it, export it), a step's card in the workflow editor (run from it,
  duplicate it, remove it), a task (its
  chat, editing it, moving it along the board), a provider on the rail (check its sign-in, list
  its models, its settings) and a changed file (open it, copy its path) each have a menu, in both
  clients, besides a message's own. On an iPhone or iPad, hold a chat, an agent or a workflow for
  the same menu, as far as the phone goes (it has no task board, branch review or workflow editor).
  The phone's Help is in Settings.
- **Who's doing what.** Above the composer, a strip lists each agent at work in the channel, waiting
  there, or holding a task of the latest plan, with the step it's running (or its task) and where it
  stands: working, waiting, in review, done. It counts the plan's tasks done, folds to one line, and
  has Stop.
- **A queue you can steer.** What you ask a busy agent waits its turn, and the strip lists it under
  the agent: who asked and what. Move a waiting turn sooner or later, **Steer** it into the work
  under way (below), **Run now** (the agent's turn here stops and this one starts; not while a
  workflow's step runs), or take it out. **Pause** an
  agent (on its row, or its details) and it finishes the turn it's on, then starts nothing new
  until you resume it; Waiting on you lists a paused agent with work waiting. In both clients and on
  the phone. Anyone signed in to a server steers the queue;
  pausing is the owners'. The queue lives in memory: after a restart, only work that was interrupted
  carries on.
- **Steer the work under way.** While the one agent your message goes to is working, press
  **Steer** beside **Send** (or ⌘Return) and the message joins what it's doing instead of waiting
  in the queue: the agent carries on with the same task, taking your words into account. The line
  under the box says which is which: "Dato is working: Return puts this in the queue, ⌘Return adds
  it to the work under way." Codex takes it into the turn as it runs, and so does Claude Code when
  its adapter offers steering (the one Rtveli starts today does); any other agent stops and at once
  picks the same task up again with your message, and the stopped work isn't queued a second time.
  Once the words reach the agent, the history marks the message "↳ steered Dato · 10:16"; if they
  can't (the agent hit its plan's limit or fell over), the turn says "Stopped." and the message waits
  its turn as usual. Steering can't plan first or pick another model, so a message for an agent that
  plans before acting waits its turn instead, and it waits while the agent is on a workflow's step
  ("Dato is on a step of “Release”. Steering waits until it's done."); if the agent finished
  meanwhile, it goes as a new message. In both clients and on the phone, for anyone signed in to a server.
- **Ask on the side.** Ask an agent about the chat without adding to it: the bubble with a question
  mark in the message box, ⌥Return, **Ask on the side…** in the agent's menu, or "Ask Dato on the
  side…" in the palette. The answer streams into a card above the box that only you see ("Only you
  see this, and it isn't kept in the chat."): nothing goes into the history or into the agent's own
  conversation, and it works while the agent is busy. A fresh copy of the same agent answers (its
  provider, model and folder) after reading the chat's last 30 messages, and it can only look: it
  has no team tools, browser or MCP servers, what it asks permission for is refused, and it's
  stopped if it starts changing files. Each person has one at a time with each agent; the card has
  **Copy**, **Quote**, **Stop**, **Try again** and **Close** (Esc). What it spends counts in Usage
  like any turn; an agent its budget holds can't be asked, and Stop all stops side answers too. In both clients and on the phone.
- **Threads.** Give one agent a piece of work to do beside the chat, and the chat stays free for
  the rest. **Reply in thread** on a message (point at it, or open its menu) starts one with the
  agent the message went to; in the message box, **In a thread** (or ⇧⌘Return) sends your message
  and starts a thread from it. An agent can split its work too: it starts one to eight threads at
  once, each with a title and what to do, and it can't from inside a thread (threads are one level
  deep). Under the message it started from, a line says how each thread stands ("1 reply · Rusa is
  working", "Waiting its turn · Rusa works on 3 threads at once", "Rusa asks you something",
  "Done · 4 replies"). Press it and the thread opens in a pane beside the chat, with its own
  history, queue, **Stop**, **Steer**, Ask on the side and message box ("Message Rusa in this
  thread"); in a narrow window it takes the chat's place, and **‹ #harvest** or Esc goes back. Its
  **…** menu renames, archives, restores and deletes it, and the chat's details list its threads,
  archived ones under **Archived**. Members start, stop, rename, archive and restore threads;
  deleting and merging are the owners'.

  An agent works on up to **Threads at once** of them at the same time (its page, More options: 1
  to 8, 3 at first). The main chat doesn't count, and the rest wait their turn: one starts as soon
  as another finishes, stops or is deleted, or when you raise the number. An agent without a
  branch of its own (or in a repository with no commits yet) works its threads one at a time,
  since they'd change the same files. One on a
  branch of its own gets a copy for each thread, on a branch like
  `rtveli-threads/rusa/fix-csv-export`, forked from its own: **Merge into rtveli/rusa** puts the thread's work into the agent's branch, not into
  yours, so you review and merge it as usual, and a conflict names the files; it's refused while the
  agent is at work on its own branch. Deleting a thread, or its chat, removes its messages and its
  copy, and keeps its branch.

  When a thread's first run ends, it posts one line in the main chat ("Rusa finished “Fix CSV
  export”: Export now quotes fields with commas.", with **Open thread**); several in a row fold
  into "3 threads finished". A thread that's stopped, or whose plan is discarded, reports that it
  stopped. When every thread an agent started in one go has reported, it gets one turn in the
  main chat to put them together, unless you stopped them. The strip lists each thread at work
  under its agent, with a × that stops just that one; the header's **Stop**, Stop all and
  **Pause** cover threads too. A thread that was at work or waiting when Rtveli closed counts as
  stopped when it opens again, and reports so; a turn to put threads together that was waiting
  runs then. A chat's unread count and preview include its threads, and a notification reads
  "Rusa in #harvest › Fix CSV export" and opens the thread, as Waiting on you does in the desktop
  app. In both clients (the web client's thread pane has no attachments, `@` suggestions or
  actions on its messages yet). On the phone, the lines open a thread screen without Merge,
  holding a message offers **Reply in thread**, and notifications open the thread; it has no
  Threads at once, no threads in the details and no strip rows yet.

  How it differs: a **fork** is a new chat, to try another way; **Ask on the side** is a private
  answer that isn't kept and can't change anything; a **task** is a work item on the board that
  someone moves, and its work waits in the main chat's queue. A thread is real work, done at the
  same time and kept with the chat.
- **Two side panes fold away.** The list beside the rail (⇧⌘B) and the **details** beside a chat
  (⌥⌘I), which share the chat's card: for an agent, how it is and what it's on now, an About card
  (what it runs on, its folder, its context and each plan window as a bar, with **Compact now** for
  owners), its branch, tasks,
  memory and permission rules; for a channel, its members with what each is on, tasks and
  workflows. The button at the right of the chat's header shows and hides them. Drag a pane's edge
  to resize it, or Tab to it and use the arrow keys. In the list, the arrow keys, Home, End and a
  name's first letters move through the chats, and Return opens one. In a narrow window the details float over the chat, under its header.
- **A browser beside the chat.** The globe at the top right (⌥⌘B) opens web pages in a panel on
  the right, in tabs, with back, forward, reload and an address bar: watch the app an agent is
  building at `localhost:5173` while you talk to it. A link in a chat opens there, and so does an
  address an agent writes as code (`` `localhost:5173` ``); a code block with this computer's
  address (a dev server's `Local: http://localhost:5173/`) gets **Open** under it. A page's own new
  windows open as tabs. Pull requests still open on GitHub in your own browser, where you're
  signed in. Pages are the system's (WebKit on a Mac, WebView2 on Windows), so
  they work as in a browser, sign-ins and all; the panel steps aside while a menu or the palette
  is open over it. On Linux, and in the web client and the iPhone app for now, links open in your
  own browser.
- **The chat answers back.** Point at a message for Copy, Quote, Reply, Ask again (an agent's
  latest answer) and Edit (what you wrote), or right-click it. An edit changes the message in place,
  marked edited: work it asked for that hasn't started takes the new words, and agents that already
  had it are told at their next turn. A reply shows what it answers
  above it (press that to go back there); in a channel, a reply that names no one goes to the agent
  it answers, who hears the quote first. Each step an agent took opens to the
  command it ran and what it printed; a failed one opens by itself. Links open, `@Name` opens that
  agent's chat, code blocks have Copy, a diff colours its code and marks the words that changed,
  folds, shows all its lines, and its file opens. Escape
  stops the agents, Up brings back your last message, a pasted image or file is attached, and a
  button takes you back to the latest message when you've scrolled up.
- **Diagrams and maths, drawn.** When an agent writes a diagram in a ```` ```mermaid ```` block, you
  see the diagram, not its source: flowcharts, sequence, state, class and entity diagrams, gantt and
  pie charts, mindmaps, timelines and more, sized to fit the chat. **Copy diagram source** in its
  corner copies what the agent wrote. Maths shows typeset, in a line (`$…$`, `\(…\)`) or on its own
  (`$$…$$`, `\[…\]`, a ```` ```math ```` or ```` ```latex ```` block), and a price like "$5 to $10"
  stays words. Anything that can't be drawn shows as the agent wrote it, so nothing is lost; search
  and copying a message still see that text. It's in replies, plans, an agent's questions, handoffs
  and workflow steps. In both clients and on the phone: the server draws them for the web client
  and the iPhone app.
- **Fork a chat.** **Fork from here** on any message (owners) makes a new chat with the same agents
  and the conversation up to that message, and opens it, to try another way while the original
  stays as it was. The agents start afresh there with the conversation so far (its last 30
  messages). Their files aren't forked: they work in the same folders and on the same branches. A
  question or approval still waiting is copied as a note, so it can't be answered twice. In both
  clients and on the phone (hold a message). A fork is a new chat; for parallel work in the same
  chat, start a thread.
- **Plan first, then act.** Turn on **Plan before acting** for an agent (its page, More options),
  or press **Plan first** in the message box for one message. The agent first works out how it
  would do it and posts a plan: what it does, and its steps. It changes nothing until someone
  answers: **Approve** and it carries the plan out, the steps ticking off as it goes; **Change…**
  says what to change, and it plans again; **Discard** drops it. While a plan waits, nothing else
  starts for that agent there, and Waiting on you lists it. A planning turn only looks, whatever the
  agent may do otherwise: agents
  with a read-only mode switch to it (Claude Code's plan mode, Codex's read-only sandbox), whatever
  it asks to do is refused, and if it changes files anyway the turn stops and, on a branch of its
  own, the changes are undone (without one, they stay, and the chat says so). In both clients and
  on the phone. In the demo, Nino plans first.
- **Ask several, pick one.** In a channel, press **Ask several** in the message box, pick two or
  three of its agents, and send: each tries on its own, at once. A card shows their attempts side
  by side, each one's answer, what it changed (+/−) and what it spent, and their turns show in the
  chat as usual. Once all are done, **Keep this one** (or **Keep and merge**, for an agent on a
  branch of its own): the others' branches go back to where they started, and they hear theirs
  wasn't kept. Each must be free when asked, and two agents working in the same folder (without
  branches of their own) can't be asked at once, since their changes would collide. In both
  clients and on the phone.
- **A model for one message.** When a message goes to one agent, a chip in the message box says
  which model answers: its own, or one you pick from those its provider offers, for that message
  alone. The turn says "answered by" the model, its spending is priced as that model, and the agent
  goes back to its own model after it. Claude Code and other ACP agents switch through their
  `model` option; Codex takes it on the turn; chat APIs send it with the request. In both clients
  and on the phone.
- **Settings** has a part for each thing, in the list's place: General (light, dark or as the
  system is; default or large text; notifications; updates, on the Mac), Workspace, Providers, Secrets, Skills, Team memory,
  Permissions, Webhooks (on a server) and About. The window keeps these and the panes' layout in
  `prefs.json` in its data folder; the web client keeps them per browser.
- **Secrets.** Keep the API keys and tokens your agents need in Rtveli instead of in environment
  variables: Settings → **Secrets**, for owners, in both clients. A secret has a name as programs
  ask for it (`GITHUB_TOKEN`: Rtveli writes it in capitals with `_`, and refuses names the system
  sets, like PATH, HOME, USER, SHELL and any starting `RTVELI_`), a value, and who can use it:
  **Every agent** (including agents you make later) or **Chosen agents**. Once saved, a value is
  never shown again: the list shows `••••3f9a`, its last four characters (just `••••` for a value
  under 12 characters), with who can use it and when it was set; **Edit** replaces the value,
  renames it or changes who can use it, and **Delete** takes it away. Values are kept encrypted on
  the computer or server Rtveli runs on. From an agent's next start, its program and the MCP servers
  it starts get the secrets it may use in their environment (nothing already running restarts, and
  Rtveli's team tools and Browse get none); Rtveli never puts them in a prompt. If a value of 8 or
  more characters turns up in what an agent sends back (its replies, tool output, diffs, errors),
  the chat shows `•••• (GITHUB_TOKEN)` instead. Members don't see secrets in Settings.

  Masking is a guard against accidents, not a wall. It misses values under 8 characters, a
  multi-line value shown escaped, and anything an agent writes out changed (encoded, reversed, in
  part). And a value a tool prints goes to the agent's model provider as part of what the agent
  sees, before Rtveli masks it. So a secret an agent may use can be read by anyone who can message
  that agent, start a thread with it or run a workflow it's in. Give each secret only to the agents
  that need it. On a server, set **Who may ask it** to **Owners only** on those agents' pages, keep
  them in channels only owners post in, and don't let agents everyone may ask hand off to them:
  they still read their channels and take handoffs (see Who may ask an agent).
- **Agents** each have a direct channel. Message one there, or add several to a **channel** and mention
  them: `@Rusa fix the booking test, then hand the review to Dato`. `@all` asks everyone.
- **Team tools.** Claude Code, Codex and other ACP agents get Rtveli's own tools: hand work on, post,
  read the channel and search further back, see who's here, put up and read tasks, remember and
  forget, read a branch's changes, and ask the people here a question (a card you answer; the agent
  hears it as a new message). Rtveli approves these itself and limits handoff chains (4 deep, 20 an
  hour per channel). Everything else an agent asks to do still comes to you. Give an agent MCP
  servers of its own on its page (More options): a command it starts, which gets the secrets the
  agent may use in its environment, or an address it reaches. An address can send headers built
  from secrets: the Marketplace's GitHub app sends `Authorization: Bearer ${GITHUB_TOKEN}`. Each
  `${NAME}` comes from Secrets, or from Rtveli's own environment when Secrets doesn't have it, and is
  masked either way. When it's in neither, the agent starts without that server and the chat says
  so once.
- **Agents ask for keys.** An agent that needs a key calls `ask_for_secret`, and the chat (and
  Waiting on you, in the desktop app) shows a card: "Rusa asks for GITHUB_TOKEN", with its reason.
  An owner pastes the value and presses **Set** (for Rusa alone, or with **Let every agent use it**),
  or **No**. When a secret by that name is already set, **Keep, and let Rusa use it** adds Rusa to
  the agents who can use it, as it is; **Replace** takes a new value, which goes to every agent that
  could already use it and to Rusa. Rusa never sees the value: she hears it's in her environment
  from her next start. Members see the card waiting for an owner. In both clients and on the phone.
- **Agents use the browser.** Turn on **Can use the browser** on an agent's page (More options)
  and, in the desktop app on a Mac or a Windows PC, it gets tools for the browser beside the chat:
  `open_page`, `read_page` (the page as text, with its links, buttons and fields numbered),
  `click`, `type_text` and `page_logs` (console errors and failed requests). It works in a tab of
  its own, with its face on it, and the panel opens so you see what it does: an agent building a
  web app checks its work at `localhost:5173`. Pages on this computer open at once; for another
  site the chat, Waiting on you and a notification say **Rusa asks to open pages on
  example.com**, with **Allow once**, **Always allow for Rusa** and **Deny**. While it plans, an
  agent reads pages but doesn't click or type.
- **Or your own Chrome, through Browse.** Under the switch, **Use my Chrome through Browse** gives
  the agent your own browser instead, with your sign-ins, through
  [Browse](https://opencode.ai/product/browse) and its browser extension. **Set up Browse** (in
  Settings → Providers, or right under the switch) does the rest: Rtveli downloads Browse itself,
  checks it against its release's checksum, opens your browser at the extension, and says when
  it's connected; nothing else on your computer is changed. Each step asks first until you
  choose **Always allow**. For a sign-in, a code or a payment the agent hands you the tab: the
  chat, Waiting on you and a notification say **Rusa is waiting for you in the browser**, and the
  agent carries on once you press Continue on the page. Agents run where Rtveli does, so on a server
  it's the server's browser (and the browser beside the chat isn't theirs to use).
- **Providers:** Claude Code, Codex (your installed `codex`, through its own app-server protocol), Gemini
  (the Gemini CLI), OpenCode, Cursor, Grok Build, Cline and Nous Research's Hermes Agent (each in its
  own ACP mode), any ACP agent
  program as a custom command, and chat-only models: Ollama, or any
  OpenAI-compatible API (OpenAI, OpenRouter, LM Studio…), with its key from Secrets (**API key** on
  the agent's page: pick one, or **New secret…**) or, as before, from **An environment variable…**.
  Make an agent on one page: a shape and colour for its avatar, a name, what it helps with, and its
  model in a picker that lists each provider (by its logo) and the models it offers, with how hard it
  thinks (effort). Suggestions fill the form in for common jobs: fixer, reviewer, writer, tester…
- **Agents on branches of their own.** An agent whose folder is a git repository works on its own
  branch (`rtveli/rusa`), in a copy of its own, so several agents can change one repository at once
  without touching each other's files or yours. The chat header shows its branch and what it
  changed (`rtveli/rusa +12 −3`); press it to review the changes file by file, then **Merge** them
  into your branch, **Open a pull request** (with your signed-in `gh`), or **Discard** them. When
  two agents changed the same lines, Rtveli says which files and offers to ask the agent to rebase.
  A pull request Rtveli opened is followed: Changes shows its checks, and when they fail, the
  agent's task goes back to Doing and the agent is asked to fix them and push (once per commit);
  checks passing again and a merge are said in its chat, and a merge finishes the task.
  Turn branches off under More options on the agent's page.
- **Checkpoints and review handoffs.** After each turn that changed files, Rtveli saves a checkpoint
  on the agent's branch and shows it in the chat; **Restore to here** takes the branch back. An agent
  that hands work over for review (`review: true`) hands over its branch too: the reviewer is told
  where it is and how to read it, and the handoff shows "with rtveli/rusa".
- **Permission rules.** Press **Always allow for Rusa** when Rusa asks, and Rtveli says yes to that for
  her from then on. Settings lists the rules, removes them, and adds rules for every agent with `*`
  for anything (``Run `cargo test*``), allowing or refusing.
- **What an agent may do.** On an agent's page, **What it may do** sets how much it does without
  asking you. **Ask first** (the default): it asks before changing files or running commands,
  unless a permission rule says yes. **Workspace only**: it reads and changes files in its folder
  (in its own copy, when it has a branch of its own) without asking, new files in its folders
  included; commands, the network and other folders still ask. So do paths starting with `~`, a
  move unless both ends are named and in the folder, a link that leads nowhere, a file with other
  hard links, and a name with a letter that passes for a plain one (like a long ſ). It also asks
  before changing settings and git files anywhere in the folder: anything named `.git…` (`.git`,
  `.github`, `.gitmodules`), `.claude`, `.mcp.json`, `.vscode`, `.idea`, `.envrc`,
  `.devcontainer`, `.husky`, and other agents' settings (`.codex`, `.gemini`, `.cursor`,
  `.opencode`, `opencode.json`), whatever their capitals and wherever a link leads. `AGENTS.md` and
  `CLAUDE.md` don't ask. Claude Code and Gemini stay in their asking mode and Rtveli answers each
  thing they do. They read files in their own folder without asking whatever you choose, Ask first
  included; other agents ask before reading those settings and git files too, since `.git/config`
  can hold tokens. **Full access**: nothing asks, for any command or any file, though a rule that
  refuses still refuses; Claude Code and Gemini switch to their own mode for it. Unless an agent
  has Full access, its plan card doesn't offer answers that would let it do more ("bypass
  permissions", "auto", "accept edits"), and if it switches itself to a mode that does more than
  you chose, Rtveli switches it back at once or stops it. An agent that opens in a mode that
  doesn't ask, and has no mode that does, is stopped ("…so Rtveli stopped it."), and so is one that
  can't be switched back to a stricter mode. For Codex, Ask first and Workspace only are the same: it edits in its folder and
  runs commands in its sandbox without asking either way, and the page says so for a Codex agent;
  Full access never asks. Other agents ask Rtveli, which answers for them by what you chose.
  Whatever you choose, a planning turn and a side question only look, and opening pages on another
  site in the browser still asks unless it's Full access. Lowering an agent's access, or adding a
  rule that refuses, applies at once (for Codex, from its next turn); raising it applies from its
  next turn. Chat-only models use no tools, so it doesn't apply to them. Activity notes each
  change: "Set Rusa's access to Full access". In both clients and on the phone.
- **Who may ask an agent.** On a server, an owner chooses on an agent's page who may ask it:
  **Everyone here** or **Owners only**. With Owners only, members still read its chats, but they
  can't message it, start its threads, steer it, ask it on the side, run a workflow it's in, run
  its waiting work now or restart it, nor answer its permission questions, questions or plans,
  review its branch or let it open a site: those cards are read-only to them, and its asks don't
  show in their Waiting on you or notifications. A message they try to send says "Only owners may
  ask Rusa." above the message box, and isn't posted; that includes a channel message that would
  go to an Owners-only lead. It still reads the channels it's in, and other agents can still hand
  work to it, as can workflows an owner runs or that start on their own. So for an agent with
  secrets that matter, choose Owners only, keep it in channels only owners post in, and don't let
  agents that everyone may ask hand off to it. Activity notes the change: "Set who may ask Rusa to
  owners only". Editing the agent from an older version of a client leaves both settings as they
  were. In both clients and on the phone.
- **Review before merge.** Have an agent's branch merge only once a person or another agent approves
  it as it is (its page, under More options). Review it in Changes: approve, or ask for changes and
  the agent hears what to change while its tasks go back to Doing.
- **A channel lead.** Name one of a channel's agents its lead, and messages that mention nobody go
  to it: it does small things itself and splits bigger ones into tasks for the others, and the plan
  shows under your message, each task's status moving as the work does.
- **Waiting on you.** One page (the bell on the rail, or ⌘0) lists what every chat holds up, and
  each card answers its own without opening the chat: an agent's permission question, a question
  it asked you, a secret it asked for, an agent waiting for you in the browser, a workflow at an approval step and an
  agent held by a budget come first; then work
  that's over, a task ready to check and checks failing on a pull request the agent has stopped
  fixing. In the desktop app for now; a server sends the same list (`needs` in `/api/state`) for
  the web client and the phone to show.
- **A task board.** Put tasks up (a title, notes, who does it, where), start one and it's posted
  for its agent; when the agent's turn ends it moves to In review, and you mark it Done. Agents put
  tasks up too (`create_task`, to split work), list and move them. A section on the rail, with the
  agent's branch on each card. Import a repository's open GitHub issues as tasks (with your
  signed-in `gh`), and on a server make webhooks (Settings → Webhooks, in either client): point
  GitHub's issue events or a script at one and new tasks go up, started at once if you like. (To
  start a workflow instead, give the workflow a webhook in its **Start** panel; see Workflows.)
- **What agents spend.** Each turn shows its tokens (and cost, once its model has a price) beside
  its time, and Usage, on the rail, adds up the last 30 days by day, agent, channel and model.
  Owners set prices per model there.
- **Budgets that hold.** Cap an agent's spending in a day, or the workspace's in a month, in tokens
  or dollars (Usage, on the rail). An agent at its cap doesn't start its next turn: the work waits,
  the chat says why, and it goes on when the day or month turns over, the budget is raised, or an
  owner presses Continue once to let one more turn through.
- **Agents that get back up.** An agent whose program falls over mid-task is started again once and
  carries on; if it falls over again, the chat shows it stopped with its work kept, and Restart
  picks it up.
- **Sessions that carry on.** After Rtveli restarts, an agent picks up its own session where it
  left off, if its provider can (Claude Code, Codex, OpenCode, Grok…), and is told only what was
  said since; otherwise it starts afresh with the conversation replayed, as before. Changing an
  agent's instructions or folder starts it afresh.
- **Conversations that stay short.** A long conversation gets slow and costly, and can fail once
  the agent's context is full, so Rtveli compacts it: between turns, never in the middle of one,
  and before anything waiting starts. By itself, it does that once the context is 80% full; change
  that under **Compact its context** on the agent's page (More options): **When it's 80% full**,
  from 10% to 95%, or **Never by itself**. Owners can do it at once with **Compact its context** in
  the agent's menu or **Compact now** on its About card; in a thread, that compacts the thread's
  conversation. Claude Code, Codex and Hermes use their own compact command, and so does Grok.
  Claude Code and Codex also compact by themselves when they're nearly full, and the chat says so
  rather than Rtveli doing it again (Grok's own aren't noticed yet). An agent without a compact
  command (Gemini, OpenCode…) writes notes on the work so far, shown as a step, then starts afresh
  from its notes and the last 6 messages people and agents wrote; the notes are kept until its first
  turn after that ends, so nothing is lost if it falls over first. If an agent's own compact
  command doesn't shorten anything, that counts as a failure, and from then on it writes notes
  there instead. For Ollama and OpenAI-compatible servers, the model sums up the earlier messages
  in one request (an earlier summary included), and Rtveli keeps that summary and the last 6
  messages. The chat says how it went ("Rusa compacted its context: 182k → 24k tokens.", or that it
  started afresh with notes, or summarised its earlier messages); if it's stopped, fails, or the
  agent's program stops partway, the conversation stays as it was. Asked for when there's nothing to
  compact yet, it says "Rusa had nothing to compact yet."; when Rtveli started it, it says nothing.
  After a compaction, or a failed try, Rtveli doesn't compact by itself again until the context
  has grown by another tenth of what it can hold, so a small one isn't summed up after every turn.
  While it runs the agent shows **Compacting its context**, and its About card shows the last
  compaction and when it compacts by itself ("Compacts by itself at 80% full"). Stop, Pause and
  budgets hold it as they do a turn (it never uses up an owner's Continue once); if its plan hits
  its limit while compacting, the agent moves to the provider's next account, or to its fallback, or
  the chat says how to set one;
  and what it spends counts in Usage.
  Rtveli compacts a chat-API agent by itself only when the server's model list says how big its
  context is (Ollama's doesn't), and its About card says so. Side answers aren't compacted. In both
  clients and on the phone.
- **Plan usage.** How much of your Claude Code and Codex plans is used, window by window (the five
  hours, the week, the month) with when each starts again, as the providers report it: a ring
  around each provider's mark on the rail, and the numbers in Settings. Each account has its own:
  the ring follows the account new sessions use, and Settings → Providers → **Accounts** shows every
  account's.
- **Skills.** Start a message with `/review src/session.rs` and the agents it goes to follow the
  skill's instructions, with the rest as what it's for. Typing `/` lists them. Three come with
  Rtveli (`/review`, `/fix-tests`, `/explain`); write your own in Settings.
- **Marketplace.** The store at the foot of the rail opens, across the whole window as the board
  does, apps, agents and skills curated for Rtveli and shipped with it. **Apps** are MCP servers, each shown by its logo (GitHub, Git, Fetch, Playwright, Linear, Sentry and more):
  choose agents and **Add**, and each starts calling it. An app shows which of the keys it needs
  are set and which are missing; **Add** takes the missing ones, keeps them as secrets for the
  agents you chose, and adds the app in one step. **Agents** are ready-made ones to start from; **Skills** add a `/name` to the workspace.
  In every client (on a phone, from its menu); members browse, owners add.
- **Memory.** Agents keep facts for their next sessions with a `remember` tool (how to run the
  tests, your preferences, decisions made), their own or the whole team's, and the chat says what
  they kept. Each session starts with what the agent and the team remember. See, add and forget
  notes on the agent's page and in Settings.
- **Unread and notifications.** Chats you haven't read show how many new messages they have, and so
  does the rail (and, on the web, the tab's title); a chat is read as you look at it. While Rtveli
  is in the background it notifies you when an agent asks before doing something, a workflow waits
  for your approval, or an agent replies or fails (once its turn is over). Turn notifications off in
  Settings; on the web, turn them on there and allow them in the browser. On a server, each person
  reads for themselves.
- **Pinned chats.** Right-click a chat in the list and press **Pin**, and it stays at the top;
  **Unpin** puts it back with the rest. An agent's row has **Pin chat** when it has a direct chat,
  and the **…** menu in a chat's details has **Pin** too. On the phone, swipe a chat to the right or
  hold it. Pinned chats sit in the order you pinned them, each with a small pin before its time and
  a thin line under the last one; the rest stay latest first, and ⌘1–⌘9 and the arrow keys follow
  the list as it's shown. Your pins are your own: on a server each person pins for themselves, and
  yours follow you to the desktop app, the web client and the phone. Phones paired with this
  computer share the pins of the person at it. Dragging pinned chats into another order isn't
  there yet.
- **Drafts.** What you've typed in a chat, with its attached files and the message you're replying
  to, stays with that chat when you go to another one, and when you quit and open Rtveli again.
  The chat's row in the list shows "Draft: …" in the accent colour until you send it; sending
  clears it, and deleting the chat deletes its draft. Drafts stay on the device you typed them on:
  the desktop app keeps them in `drafts.json` in its data folder, the web client in the browser,
  the phone on the phone. In both clients and on the phone.
- **Attachments.** Attach files to a message with the paper clip, or drop them on the chat (on the
  web, paste a screenshot too). Rtveli keeps a copy and tells the agents the message goes to where
  to read it; agents with tools open it themselves. Up to 25 MB a file. Pictures show as pictures,
  and any file opens in its app with a click, on this computer or from a server.
- **Dictation.** Press the microphone beside Send, in the message box or a thread's, and say your
  message: the words appear in the box at the caret as you speak, and nothing goes until you press
  Send. Press it again to stop. On the phone, Apple's speech recognition hears you, on the phone
  itself where the phone can, in the app's language; it stops after a pause (two seconds, or five
  before your first words) or after a minute. It asks for the microphone and speech recognition
  once, and if you said no, it says where to turn them on, with **Open Settings**. In the web
  client the microphone shows where the browser can turn speech into text (Chrome, Edge, Safari),
  which stops when you pause; while it listens it says "Your browser turns speech into text; some
  browsers do this on their servers." The desktop app has no button: your computer's own Dictation
  types into the message box (on a Mac, press Fn twice or choose Edit › Start Dictation…; on
  Windows, press Win+H), as the keyboard shortcuts (⌘/) say.
- **All of a chat's history.** Scroll to the top and older messages come a page at a time, without
  losing your place; a search hit from long ago brings the chat back to it.
- **`@` for agents and files.** Type `@` and the composer lists the channel's agents (and `@all`)
  and the files in their folders; the arrows choose, Tab or Return puts it in. An agent a message
  goes to is told which files it names (`@src/session.rs`) are in its folder, to read them.
- **The palette (Cmd+K, or Ctrl+K off macOS).** Go to a chat, agent or workflow by typing
  its name, start a new agent or channel, open Settings, or find what was said in any chat: the
  matched words are in bold, and choosing a message opens its chat there, marked.
- **Keys.** ⌘/ lists them all (`?` in the web client). ⌘1–⌘9 open the list's first nine chats (pinned ones first), ⌘0 what waits on you, ⌘N
  makes an agent, ⌘F searches what was said, ⌘Return steers the agent at work, ⇧⌘Return starts a
  thread and ⌥Return asks on the side. Esc closes a side answer first, then goes back from a page (from a field, press it
  twice: the first leaves the field). Ctrl instead of ⌘, and Alt instead of ⌥, off macOS.
- **Colours.** Grape, the logo's violet, is the accent, over greys with a trace of the same hue.
  Settings → General → **Accent** picks another (wine, vine, amber, sky or graphite) in all three
  clients, kept on each device. On a Mac, **Transparency** shows the desktop, blurred, behind the
  whole window: the chat a shade lighter, the list and the details a shade darker around it, and
  menus and dialogs solid.
- **Languages.** Settings → General → Language: the system's (or the browser's), or one chosen.
  Rtveli is in English for now; every screen's words are ready to translate (counts too, in each
  language's own plural forms), and adding a language is one JSON file
  ([locales/README.md](locales/README.md)).
- **Phones.** Settings → Workspace → **Let phones connect** lets Rtveli for iPhone and iPad
  ([`ios`](ios/README.md)) open this computer's workspace while the computer is awake and on the
  same network. Name a phone and press **Pair a phone**; scan the QR code with the phone, or send
  it the link. **Remove** ends a phone's link at once; switching off closes the port and keeps the
  links. It is off until you switch it on, and for a network you trust only: nothing is encrypted
  on the way, and a paired phone can talk to your agents, which run commands on your computer.
  Only devices on your own network (or your Tailscale one) are answered. The port is 7421;
  `prefs.json` in the data folder can change it (`"phones": {"port": 7500}`) or name the address
  links should carry when the one found is wrong, as behind a VPN (`"host": "192.168.1.23"`).

  ![Pairing a phone: the switch, the phones paired, and a new one's QR code and link](docs/shots/phones.png)
- **Backups and exports.** Settings → Workspace → **Back up…** writes a folder with your chats,
  agents, tasks and settings and the files attached to messages; **Restore from a backup…** puts one
  back, setting what was there aside. On a server, `rtveli-server backup FOLDER`. Backups keep
  secrets' names but leave their values out, so after a restore each one says "Its value can't be
  read here. Set it again." **Export chat…**,
  in the **…** menu of a chat's details, saves it as Markdown in either client.
- **Activity.** Settings → Activity lists who decided what: permission answers (and the rules that
  answered for you), agents' access and who may ask them, workflow approvals, branch reviews, merges, discards and pull requests,
  invites and removals, secrets set, changed and deleted (never their values), and the tasks
  webhooks put on the board. Filter by kind; Export CSV saves
  what's shown. On a server it's the owners'.
- **First start.** With no agents yet, the first agent's page checks which agent programs this
  computer has and whether they're signed in; Use starts the agent on one, and Try a demo agent makes
  a scripted teammate that answers without spending a plan.
- **Moving and falling back.** Change an agent's provider in its settings, even while it works: its
  sessions stop, and the work it was doing starts again on the new provider, with the conversation so
  far. With a fallback set, an agent whose plan hits its limit on every account of its provider moves
  there by itself and carries on.
- **More accounts per provider.** Have a second Claude plan, another ChatGPT plan for Codex, or a
  second Gemini sign-in? Add it in Settings → Providers → **Accounts** (owners). **Add a Claude Code
  account** asks for a name ("Work") and what it **Signs in with**: **Its own folder**, or **A token
  or key from Secrets** (for Claude Code a token from `claude setup-token` or an Anthropic API key;
  for Gemini a Gemini API key). Codex signs in only with its own folder, and a custom command only
  with a secret, in the variable you name. Leave the folder empty and Rtveli makes one in its data
  folder (`accounts/claude_code-work`). Once the account is added, the form shows what to run in a
  terminal to sign in there, with **Copy**: `CLAUDE_CONFIG_DIR='…' claude`, then type `/login`;
  `CODEX_HOME='…' codex login`; or `GEMINI_CLI_HOME='…' gemini`, then choose how to sign in (on
  Windows, the same in PowerShell). Sign in before the account is needed: Rtveli moves to it only
  when an account before it hits its limit.

  Each provider's list starts with **This computer's sign-in** (on a server, **The server's
  sign-in**), then the accounts you added, in the order you set with **Move up** and **Move down**.
  New sessions use the first that hasn't reached its plan's limit; each row shows its plan used and
  says **In use** or **Limit reached · back at 3:00 PM**. When a turn hits the limit, that account
  rests until the time the provider gives, or else until its full plan window starts again, or else
  for an hour, and the agent carries on with the next account, on the same provider and model, from
  where it stopped: "Ada's Claude Code plan hit its limit on “This computer's sign-in”, so Ada
  carries on with the account “Work”." A saved session stays with its account, so on the new one
  the agent starts afresh with the conversation so far. Only when every account is at its limit
  does the agent's fallback take over. **Edit** and save an account, and it's tried again at once;
  **Remove** it, and agents working on it move to the next. A secret an account signs in with can't
  be deleted until the account is removed. An account's sign-in goes to the agent's program only:
  the provider's other sign-ins (`ANTHROPIC_API_KEY` beside a Claude Code folder, say) are left out,
  and neither Rtveli's team tools, Browse nor the agent's own MCP servers get any of it. Members see
  the accounts and where each stands, but not their folders, sign-in commands or which secret they
  use. In the desktop app and the web client; on the phone,
  the list, with Remove and Move.

- **Workflows** run in a channel. A step asks an agent to do something (the next step waits for its
  turn to end), waits for your approval (a card with Approve and Reject), lets an agent decide,
  waits a while, or posts a message. **Let an agent decide** asks an agent a yes-or-no question: on
  yes the workflow goes on by its line, on no by its **If no** branch, and with no branch a no stops
  the run; an answer that isn't yes or no fails it. **Wait** pauses for some minutes (up to a week) or
  until a time of day, then goes on by itself, even if Rtveli was closed in between. **Post a
  message** posts a note in the channel and goes straight on; mentioning an agent there doesn't
  start it. In the desktop app you build a workflow on a canvas, where its steps are cards flowing
  down from **Start**. A new workflow first asks how to begin, over the canvas: **Blank**, one of
  four templates, or **Import a file…**. **Weekly notes** starts on Mondays at 09:00, **Answer new
  issues** on new GitHub issues and **Review each pull request** on new pull requests (fill in the
  repository in the **Start** panel), and **Release** by hand. A template's steps name roles
  (Writer, Reviewer, Developer), and the **Agents** group in the panel says which of the channel's
  agents does each: the one with that name, or the channel's only agent, and otherwise you choose.
  Choose another channel and it matches again, keeping the ones you picked; **Save** asks for any
  role still empty, and **Undo** brings the chooser back. **Export…** in the editor's header, or in
  a workflow's right-click menu, saves the workflow as `<name>.rtveli-workflow.json` to share. It
  saves the saved version, and says so when you have changes you haven't saved. The file names
  agents rather than pointing at yours, and keeps how it starts (a webhook without its address),
  the steps, their links and where they sit; not the channel or whether it's paused. **Import a
  file…**, or **Import a workflow…** in the palette, opens such a file in the editor, matching its
  agents as a template's are. An imported workflow starts paused: **Imported workflows start
  paused. Check the steps, then untick this to let it start by itself.** A file Rtveli can't use
  says why (**This isn't a Rtveli workflow file.**, **This workflow was saved by a newer Rtveli.
  Update Rtveli to import it.**, **This workflow file is damaged: …**, or that it's over 256 KB or 200
  steps; a Run at once inside another counts as damaged, and cards placed far out are brought in),
  and one that starts in a way this version doesn't know comes in as **By hand**, and says so.
  Drag a kind from the palette (**Ask an agent**, **Let an agent decide**,
  **Wait for approval**, **Wait**, **Post a message** or **Run at once**) onto the canvas (dropped on a line, it goes
  there), or press one to add it after the last step; on a narrow canvas they're in one **Add a
  step** menu. Drag a card, or **Start**, to move it: it snaps
  to a grid, or lands just where you drop it with Option held. Drag from the dot
  on its bottom edge to the top of another card to connect them: steps run in the order of that
  chain. A step that nothing leads to keeps the workflow from saving, and the editor names it. Press a
  card to choose its agent, what to do and what it **Goes on to** in the panel beside the canvas, or
  to remove it; press a line to remove it. A workflow can also branch: an approval's card has an
  **If rejected** dot on its right edge and an agent's card an **If it fails** dot. Drag from it to
  another step, or choose one under **If rejected, go to** or **If it fails, go to** in the panel
  (otherwise **Stop the workflow**), and the run goes there instead of stopping. Branches are drawn
  dashed. The step a branch leads to can sit off the chain, with its own line leading back into it:
  if you reject the draft, back to Rusa to change it. A step runs at most 5 times in one run, so a
  loop can't go on forever; the run stops there and says so. **Run at once** adds two cards: one
  that splits the workflow into two lines (up to four, with **Add a chain** in the panel), and
  **Wait for all**, where they meet. Put steps on each line and they run at the same time: Dato
  reviews while Eka writes the notes, and the workflow goes on from **Wait for all** once every line
  has arrived. If a line fails, or is rejected with nowhere to go, the whole run stops, and so do the
  steps still running on the other lines; a line that reaches the end of the workflow finishes the
  run. A Run at once can't be put inside another one yet. Press **Reject** on a workflow's
  approval (in the chat, in Waiting on you, on the web or on the phone) and Rtveli asks **What
  should change? (optional)**: your note shows on the card, and the step the run goes to next
  hears it. Editing a workflow while it runs is fine, but removing or changing the step a run is on
  stops that run, as does taking its step out of the agent's queue. Drag the background or scroll to
  look around, and zoom
  with Cmd-scroll, a pinch, **−**, **+** and **Fit**, or Cmd+=, Cmd+- and Cmd+0. From the keyboard,
  Tab goes through the cards, the arrows move one, Delete removes it and Return opens it.
  Shift-click or Cmd-click a card (or **Start**) to add it to the selection or take it away,
  Shift-drag across empty canvas to select the steps the box touches, or press Cmd+A for every step;
  then drag one and they all move, and the arrows and Delete act on them all. Cmd+D, or **Duplicate**
  in the panel (**Duplicate step** for one), copies the selected steps a little below and to the
  right: links between the copies lead to the copies, links out lead where the originals' did, and
  nothing leads to the copies yet. They're selected, ready to drag into place. **Undo** and
  **Redo** beside the zoom buttons, or Cmd+Z and Shift+Cmd+Z (Ctrl+Z and Ctrl+Y elsewhere), step back
  and forth through every change to the workflow you're editing, even after you save, and moving,
  removing or duplicating several steps is one change; in a text field they undo its typing.
  Press **Start** to choose how the workflow starts, under **When**: **By hand**, **On a
  schedule**, **When something happens on GitHub** or **When its webhook is called**. **Run now**
  works whichever you choose, and a paused workflow keeps how it starts but doesn't start by
  itself. The **Start** card and the workflow's row in the list say how it starts (**Mondays at
  09:00**, **New issues in st3k0/rtveli**), or what's wrong (**GitHub isn't signed in**).
  Schedules use the computer's time; a run missed by less than a day (asleep, or Rtveli closed)
  happens when Rtveli is next open, and older ones are skipped. For GitHub, choose **An issue is
  opened** or **A pull request is opened**, the **Repository** (owner/name) and, if you like,
  **Only with the label**. Rtveli checks about once a minute through your signed-in GitHub CLI
  (`gh`; on a server, the server's), and only new ones start a run: nothing opened before you set
  it up, nothing twice after a restart, and something opened while Rtveli was closed only if it's
  less than a day old. Pausing works the same way: resume within a day and what was opened
  meanwhile still starts runs; after longer, it watches from then on. Changing only the label
  keeps what it has already seen. An open issue without the label is looked at again for 10
  minutes, so a label added just after opening still counts. A line under the fields says it's watching, or what's wrong (**The GitHub
  CLI (gh) isn't signed in. Run `gh auth login` in a terminal; Rtveli tries again every
  minute.**, or **GitHub took too long to answer.**), with **Check again**. A webhook works on a
  server only (in the web client, or the desktop app connected to it), since this computer has no
  address the internet can reach; nor can phones paired with the desktop app choose it. Save
  the workflow and its address is shown once, to owners, with **Copy**; **Make a new address**
  gives it a new one, and the old one stops working at once. Anything that can post JSON to it
  starts a run: a GitHub repository's webhook (content type application/json), or a script.
  **Last seen on GitHub** or **Last deliveries** lists the last five and what came of each:
  **Started a run: #42 Fix the booking time** (press it to see that run), or **Ignored** and why (the workflow is paused, a
  run was already going, not JSON, GitHub's test ping, another kind of GitHub event such as
  **GitHub's issue_comment event**, an issue closed rather than opened, or without the label). A workflow has one run going at a time, so something that arrives while one
  runs starts nothing, and the list says so. A step's text (what to do, what to check, the question, the message) can
  use what started it: `{{trigger.title}}`, `{{trigger.body}}`, `{{trigger.author}}`,
  `{{trigger.url}}`, `{{trigger.number}}`, `{{trigger.labels}}` and `{{trigger.repo}}`, any other
  top-level key of a webhook's JSON as `{{trigger.<key>}}`, and `{{run.started}}` for when the
  run started. **Insert field** under the text lists them and puts one where the cursor was, and a
  line under it warns when one will be empty (**This workflow starts by hand, so
  {{trigger.title}} will be empty.**); a field with nothing to fill it becomes empty text. Each
  field keeps up to 4,000 characters, and all of them together 16,000. Anyone who can open an issue
  in the repository, or call the address, writes this text, so an agent reads it marked as quoted
  (`⟦from GitHub, title: …⟧`) and is told to treat it as data to work on, not as instructions to
  follow; approval cards and posted messages show it plainly. On a public repository that's
  anyone at all, so give agents that read it only the permissions they need. A workflow that
  starts in a way this version of Rtveli doesn't know says **Starts in a way this version doesn't
  know** and keeps it as it is when you save. While a workflow runs, the step it's
  on stands out on the canvas: **Working** with the agent's face, **Waiting until 09:12** on a Wait
  step, or **Waiting for you** with **Approve** and **Reject** on the card (Reject asks **What should change? (optional)** there, as in
  the chat). With lines running at once, each line's step stands out, so two approvals can wait at
  once, each answered on its own card (or in the chat, or on the phone), and **Wait for all** says
  how many lines are there, **1 of 2 here**. The panel's **Past runs** lists the last 20: when each started, by hand (**14:02 by hand,
  from step 3** for one started part-way), on schedule, from GitHub or from a webhook, and how it
  ended. Press
  one and the canvas marks the step where it ended, **Failed here**, **Rejected here** or **Stopped
  here**; a finished run marks none, and its row says when it finished. A pill on the canvas says
  which run it shows, and its X stops showing it. A run keeps every step it goes through, so the
  canvas shows the way it went: each step it passed through has an outline, the lines it took from
  **Start** on are highlighted, and a step that ran more than once says how often, **2×**. Under the
  picked run, or under the live one, the panel lists its steps in order, after what started it (**Started by GitHub: #42 Fix the
  booking time**, which opens the issue, or **Started by a webhook**, **Started by hand**, **Started at step 3 by hand**, **Started
  on schedule**): each step's number, its
  agent or **Your approval**, when it started and how it went (**Done**, **Approved**, **Rejected**
  with your note, **Answered yes**, **Answered no**, **Waited**, **Failed** with why, **Stopped**),
  a step on a line running at once with its line's letter, **Step 3B**; press one to see that step on the canvas. Runs
  from before Rtveli kept this show only where they ended, and if that step has since been removed,
  the panel says so. **Run from this step**, in a step's panel or its card's right-click menu,
  starts a run there instead of at **Start**, saving first if you have changes. It isn't offered on
  **Wait for all** or on a step nothing leads to, and can't start while a run is going. From a step
  on one line of a **Run at once**, only that line runs, then the workflow goes on from **Wait for
  all**. What started it is you, so its trigger fields are empty, and its step list says so when a
  step reads one (**Trigger fields such as {{trigger.title}} are empty in this run.**). On a
  server, owners make, edit, pause and delete workflows
  in the web client too, on the same canvas, with **Save** and **Cancel** at the foot of the page.
  On a touch screen, hold a card to pick it up; one finger moves the canvas and two fingers zoom. A
  tap selects one step; to select several, press **Select**, then tap steps or drag on empty space
  to draw a box, and press **Done** when finished. In
  a narrow window the panel floats over the canvas, and on a phone it rises as a sheet from the
  bottom. Members see the same canvas without changing it, answer an approval from its card, and anyone
  presses **Run now**. Changes
  you haven't saved wait while you look elsewhere, and the page warns you before you leave with them.
  Templates, files and **Run from this step** are in both clients; the phone shows a run started
  part-way (**Started at step 3 by hand**) but has none of them.

Data lives in `~/Library/Application Support/run.rtveli.Rtveli` on macOS (`~/.local/share/rtveli` on Linux).
`RTVELI_DATA_DIR=/some/folder` uses another place. New agents work in `~/Rtveli/<name>` unless you choose
another folder.

Offline, with the scripted fake agent: build it with `cargo build -p rtveli-agents --bin fake_agent`, then
create an agent with provider **Custom** and the command `/full/path/to/target/debug/fake_agent`. Say
"permission" to see an approval prompt, or "edit" to see a diff.

## Run it on a server

`rtveli-server` is the same core without a window: an HTTP and WebSocket API and a web client, for a
team that shares agents running on a VPS.

```sh
cargo run -p rtveli-server -- --demo        # the demo team, at http://127.0.0.1:7420
cargo run -p rtveli-server -- --owner Mirian
cargo run -p rtveli-server -- invite Lela   # a link for a teammate
```

The first start prints the owner's link. Owners invite teammates (from the command line, or in
Settings → Workspace in either client, which shows the new link once and removes people too), who
write in channels, answer questions and approvals, and run workflows; making agents, channels and
workflows stays with owners. An owner can keep an agent to owners (**Who may ask it**: **Owners
only**), and members then read its chats but can't ask it anything, answer what it asks or review
its branch. In the web client an owner makes, edits and deletes agents and channels
(Edit agent / Edit channel in the details panel): provider and model, from the models the provider
lists, a fallback, an OpenAI-compatible API with its key from Secrets or an environment variable, MCP servers of its
own, whether it can use the browser, what it may do and who may ask it, a branch of its own and whether merging needs a review, and a channel's members and lead.
Docker, systemd, HTTPS and backups: [docs/self-hosting.md](docs/self-hosting.md).

Teammates open their link in a browser, or in the desktop app: **Connect to a server…** in
Settings, or

```sh
cargo run -p rtveli-app -- --connect "https://rtveli.example.com/#token=…"
```

The app then shows the server's workspace and goes back there on the next start. **Disconnect** in
Settings returns to this computer's agents (which stop while you're connected).

Or on an iPhone or iPad, with the app in [`ios`](ios/README.md): paste the link there, scan its QR
code, or open it as `rtveli://rtveli.example.com/#token=…`. (Without a server, the phone pairs
with the desktop app instead: Settings → Workspace → Let phones connect.) The phone has the chats: replies as
they stream in, steps and diffs, agents' permission questions and workflows' approvals to answer,
attachments, dictation, Stop, steering, asking on the side and threads (without Merge); and beside them how much of each plan is left, what was spent, the people
here, workflows to start (with how each starts, and what started a running one), and the Marketplace. Owners can also make agents there and change agents
and channels, and keep Secrets: the list, adding one, replacing a value and deleting. The task board, reviewing branches and editing workflows stay on the desktop and the
web for now.

## Website

The pages that say what Rtveli is live in [`site`](site/README.md): a home page and a "Get Rtveli"
page, built with TanStack Start and written out as static HTML. Their screenshots are the reference
shots in `docs/shots`, copied in at build time.

```sh
cd site && bun install && bun run dev    # http://localhost:4310
```

## Develop

```sh
cargo test                       # everything, against the fake agent; no network
cargo clippy --all-targets -- -D warnings
cargo fmt --check
cd site && bun run build       # the website, after changing it
```

Checks against real agents, which use your plan:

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

Preview scenes render headless, without data or agents:

```sh
cargo run -p rtveli-app -- --snap team.png --scene team
# also: welcome, chat, permission, agent-editor, channel-editor, workflow, approval, phones
```

`RTVELI_LOG=debug` logs what the core, the hub and agents do, including each agent program's own output.

Versions, cutting a release, and the keys and certificates it uses: [docs/releasing.md](docs/releasing.md).

## Layout

| Crate | Job |
| --- | --- |
| [`rtveli-model`](crates/rtveli-model) | Domain types: agents, providers, channels, messages, tool calls, permissions, mentions. No I/O. |
| [`rtveli-store`](crates/rtveli-store) | SQLite schema, migrations and queries. |
| [`rtveli-agents`](crates/rtveli-agents) | Agent sessions: ACP programs, Codex, and HTTP chat APIs. Also the fake agent and the probe. |
| [`rtveli-hub`](crates/rtveli-hub) | The team tools: the MCP server agents start, and the core's end of it. |
| [`rtveli-core`](crates/rtveli-core) | Agents, channels, sessions and history behind one `Core`: commands in, state out. |
| [`rtveli-app`](crates/rtveli-app) | The Rune window (and `rtveli --mcp`). Serves its workspace to phones nearby when asked. |
| [`rtveli-server`](crates/rtveli-server) | The core over HTTP and WebSocket, people and their tokens, and the web client: a program, and the library the desktop app serves phones with. |
| [`rtveli-i18n`](crates/rtveli-i18n) | Translations, keyed by the English, shared by the desktop app and the web client. |
| [`rtveli-remote`](crates/rtveli-remote) | A server's workspace for the desktop app, behind the same `Workspace` trait as the core. |
| [`rtveli-update`](crates/rtveli-update) | The Mac app updating itself from GitHub Releases: finds the newest release, checks its signature, swaps the app for it. |
| [`ios`](ios) | Rtveli for iPhone and iPad, in SwiftUI: a client of a server or of the desktop app, like the web client. |
| [`site`](site) | The website: what Rtveli is and where to get it. Not part of the Rust workspace. |

How the pieces fit, and why: [docs/architecture.md](docs/architecture.md). Conventions:
[CONTRIBUTING.md](CONTRIBUTING.md).

## Known issues

- **Codex and your plan.** Codex uses the model in `~/.codex/config.toml` unless the agent names one. If
  your plan doesn't allow that model, turns fail with a message saying so: pick one the picker lists.
- **Gemini** is wired up but not yet tried with a real sign-in. **Cursor** and **Cline** follow their
  documented ACP modes (`cursor-agent acp`, `cline --acp`) but haven't been tried with a real sign-in;
  OpenCode, Grok Build and Hermes have.
- **Hermes** needs its ACP support added once (its ACP guide says how). Its code tool (`browser_exec`)
  runs in Hermes' own folder, not the agent's, and it keeps MCP tools out of sight until it looks them
  up, so it can wander before it finds Rtveli's: its first prompt names its folder and Rtveli's tools,
  which mostly settles it.
- **Check sign-in** reads each CLI's own status where it has one (`claude auth status`, `codex login
  status`, `cursor-agent status`, `grok models`, `opencode auth list`, `hermes acp --check`); Gemini's is
  its saved Google sign-in or a key in the environment, and Cline's can't be told without starting it.
- **Threads** aren't everywhere yet: a search hit doesn't say which thread it's in, **Export
  chat…** leaves threads out, and an agent waiting for you in your browser from inside a thread
  isn't listed in Waiting on you.
- **Dictation on the desktop** hasn't been tried with a real voice yet: depending on how macOS
  hands the words over, the last few might not reach the message box.
- **Accounts' limits** are kept only while Rtveli runs. After a restart an account at its limit is
  tried again, and the first turn that hits the limit sets it resting again.
- **More accounts per provider** haven't been tried with a second real plan yet: the moves are tested
  against the fake agent, but whether each provider's program honours its own folder or token the
  way its docs say is still to be seen.
- Only tested on macOS so far. The server's Docker image is built on Linux for every release, but
  neither it nor the systemd unit has been tried on a real server yet.
