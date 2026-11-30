# Workflows

Saved steps for agents, with approval gates, run by hand, on a schedule ("every Monday at 9:00,
write the harvest notes"), when something happens on GitHub or when their webhook is called. The
rest of what Rtveli does: [features.md](features.md). Running workflows from GitHub or a webhook on
a server: [self-hosting.md](self-hosting.md#workflows-started-from-github-or-a-webhook).

- [Steps](#steps)
- [Building one](#building-one)
- [How a workflow starts](#how-a-workflow-starts)
- [Watching it run](#watching-it-run)
- [In the web client and on the phone](#in-the-web-client-and-on-the-phone)

## Steps

Workflows run in a channel. A step asks an agent to do something (the next step waits for its turn
to end), waits for your approval (a card with Approve and Reject), lets an agent decide, waits a
while, or posts a message. **Let an agent decide** asks an agent a yes-or-no question: on yes the
workflow goes on by its line, on no by its **If no** branch, and with no branch a no stops the run;
an answer that isn't yes or no fails it. **Wait** pauses for some minutes (up to a week) or until a
time of day, then goes on by itself, even if Rtveli was closed in between. **Post a message** posts
a note in the channel and goes straight on; mentioning an agent there doesn't start it.

## Building one

In the desktop app you build a workflow on a canvas, where its steps are cards flowing down from
**Start**.

### Templates and files

A new workflow first asks how to begin, over the canvas: **Blank**, one of four templates, or
**Import a file…**. **Weekly notes** starts on Mondays at 09:00, **Answer new issues** on new GitHub
issues and **Review each pull request** on new pull requests (fill in the repository in the
**Start** panel), and **Release** by hand. A template's steps name roles (Writer, Reviewer,
Developer), and the **Agents** group in the panel says which of the channel's agents does each: the
one with that name, or the channel's only agent, and otherwise you choose. Choose another channel
and it matches again, keeping the ones you picked; **Save** asks for any role still empty, and
**Undo** brings the chooser back. **Export…** in the editor's header, or in a workflow's right-click
menu, saves the workflow as `<name>.rtveli-workflow.json` to share. It saves the saved version, and
says so when you have changes you haven't saved. The file names agents rather than pointing at
yours, and keeps how it starts (a webhook without its address), the steps, their links and where
they sit; not the channel or whether it's paused. **Import a file…**, or **Import a workflow…** in
the palette, opens such a file in the editor, matching its agents as a template's are. An imported
workflow starts paused: **Imported workflows start paused. Check the steps, then untick this to let
it start by itself.** A file Rtveli can't use says why (**This isn't a Rtveli workflow file.**,
**This workflow was saved by a newer Rtveli. Update Rtveli to import it.**, **This workflow file is
damaged: …**, or that it's over 256 KB or 200 steps; a Run at once inside another counts as damaged,
and cards placed far out are brought in), and one that starts in a way this version doesn't know
comes in as **By hand**, and says so.

### Steps on the canvas

Drag a kind from the palette (**Ask an agent**, **Let an agent decide**, **Wait for approval**,
**Wait**, **Post a message** or **Run at once**) onto the canvas (dropped on a line, it goes there),
or press one to add it after the last step; on a narrow canvas they're in one **Add a step** menu.
Drag a card, or **Start**, to move it: it snaps to a grid, or lands just where you drop it with
Option held. Drag from the dot on its bottom edge to the top of another card to connect them: steps
run in the order of that chain. A step that nothing leads to keeps the workflow from saving, and the
editor names it. Press a card to choose its agent, what to do and what it **Goes on to** in the
panel beside the canvas, or to remove it; press a line to remove it.

### Branches and loops

A workflow can also branch: an approval's card has an **If rejected** dot on its right edge and an
agent's card an **If it fails** dot. Drag from it to another step, or choose one under **If
rejected, go to** or **If it fails, go to** in the panel (otherwise **Stop the workflow**), and the
run goes there instead of stopping. Branches are drawn dashed. The step a branch leads to can sit
off the chain, with its own line leading back into it: if you reject the draft, back to Rusa to
change it. A step runs at most 5 times in one run, so a loop can't go on forever; the run stops
there and says so.

### Steps that run at once

**Run at once** adds two cards: one that splits the workflow into two lines (up to four, with **Add
a chain** in the panel), and **Wait for all**, where they meet. Put steps on each line and they run
at the same time: Dato reviews while Eka writes the notes, and the workflow goes on from **Wait for
all** once every line has arrived. If a line fails, or is rejected with nowhere to go, the whole run
stops, and so do the steps still running on the other lines; a line that reaches the end of the
workflow finishes the run. A Run at once can't be put inside another one yet.

### Moving around, selecting and undoing

Drag the background or scroll to look around, and zoom with Cmd-scroll, a pinch, **−**, **+** and
**Fit**, or Cmd+=, Cmd+- and Cmd+0. From the keyboard, Tab goes through the cards, the arrows move
one, Delete removes it and Return opens it.

Shift-click or Cmd-click a card (or **Start**) to add it to the selection or take it away,
Shift-drag across empty canvas to select the steps the box touches, or press Cmd+A for every step;
then drag one and they all move, and the arrows and Delete act on them all. Cmd+D, or **Duplicate**
in the panel (**Duplicate step** for one), copies the selected steps a little below and to the
right: links between the copies lead to the copies, links out lead where the originals' did, and
nothing leads to the copies yet. They're selected, ready to drag into place.

**Undo** and **Redo** beside the zoom buttons, or Cmd+Z and Shift+Cmd+Z (Ctrl+Z and Ctrl+Y
elsewhere), step back and forth through every change to the workflow you're editing, even after you
save, and moving, removing or duplicating several steps is one change; in a text field they undo its
typing.

## How a workflow starts

Press **Start** to choose how the workflow starts, under **When**: **By hand**, **On a schedule**,
**When something happens on GitHub** or **When its webhook is called**. **Run now** works whichever
you choose, and a paused workflow keeps how it starts but doesn't start by itself. The **Start**
card and the workflow's row in the list say how it starts (**Mondays at 09:00**, **New issues in
st3k0/rtveli**), or what's wrong (**GitHub isn't signed in**). A workflow that starts in a way this
version of Rtveli doesn't know says **Starts in a way this version doesn't know** and keeps it as it
is when you save.

### On a schedule

Schedules use the computer's time; a run missed by less than a day (asleep, or Rtveli closed)
happens when Rtveli is next open, and older ones are skipped.

### When something happens on GitHub

For GitHub, choose **An issue is opened** or **A pull request is opened**, the **Repository**
(owner/name) and, if you like, **Only with the label**. Rtveli checks about once a minute through
your signed-in GitHub CLI (`gh`; on a server, the server's), and only new ones start a run: nothing
opened before you set it up, nothing twice after a restart, and something opened while Rtveli was
closed only if it's less than a day old. Pausing works the same way: resume within a day and what
was opened meanwhile still starts runs; after longer, it watches from then on. Changing only the
label keeps what it has already seen. An open issue without the label is looked at again for 10
minutes, so a label added just after opening still counts. A line under the fields says it's
watching, or what's wrong (**The GitHub CLI (gh) isn't signed in. Run `gh auth login` in a terminal;
Rtveli tries again every minute.**, or **GitHub took too long to answer.**), with **Check again**.

### When its webhook is called

A webhook works on a server only (in the web client, or the desktop app connected to it), since
this computer has no address the internet can reach; nor can phones paired with the desktop app
choose it. Save the workflow and its address is shown once, to owners, with **Copy**; **Make a new
address** gives it a new one, and the old one stops working at once. Anything that can post JSON
to it starts a run: a GitHub repository's webhook (content type application/json), or a script.
**Last seen on GitHub** or **Last deliveries** lists the last five and what came of each:
**Started a run: #42 Fix the booking time** (press it to see that run), or **Ignored** and why
(the workflow is paused, a run was already going, not JSON, GitHub's test ping, another kind of
GitHub event such as **GitHub's issue_comment event**, an issue closed rather than opened, or
without the label). A workflow has one run going at a time, so something that arrives while one
runs starts nothing, and the list says so.

### Using what started it

A step's text (what to do, what to check, the question, the message) can use what started it:
`{{trigger.title}}`, `{{trigger.body}}`, `{{trigger.author}}`, `{{trigger.url}}`,
`{{trigger.number}}`, `{{trigger.labels}}` and `{{trigger.repo}}`, any other top-level key of a
webhook's JSON as `{{trigger.<key>}}`, and `{{run.started}}` for when the run started. **Insert
field** under the text lists them and puts one where the cursor was, and a line under it warns when
one will be empty (**This workflow starts by hand, so {{trigger.title}} will be empty.**); a field
with nothing to fill it becomes empty text. Each field keeps up to 4,000 characters, and all of them
together 16,000. Anyone who can open an issue in the repository, or call the address, writes this
text, so an agent reads it marked as quoted (`⟦from GitHub, title: …⟧`) and is told to treat it as
data to work on, not as instructions to follow; approval cards and posted messages show it plainly.
On a public repository that's anyone at all, so give agents that read it only the permissions they
need.

## Watching it run

While a workflow runs, the step it's on stands out on the canvas: **Working** with the agent's face,
**Waiting until 09:12** on a Wait step, or **Waiting for you** with **Approve** and **Reject** on
the card (Reject asks **What should change? (optional)** there, as in the chat). With lines running
at once, each line's step stands out, so two approvals can wait at once, each answered on its own
card (or in the chat, or on the phone), and **Wait for all** says how many lines are there, **1 of 2
here**.

### Rejecting, and editing while it runs

Press **Reject** on a workflow's approval (in the chat, in Waiting on you, on the web or on the
phone) and Rtveli asks **What should change? (optional)**: your note shows on the card, and the step
the run goes to next hears it. Editing a workflow while it runs is fine, but removing or changing
the step a run is on stops that run, as does taking its step out of the agent's queue.

### Past runs

The panel's **Past runs** lists the last 20: when each started, by hand (**14:02 by hand, from step
3** for one started part-way), on schedule, from GitHub or from a webhook, and how it ended. Press
one and the canvas marks the step where it ended, **Failed here**, **Rejected here** or **Stopped
here**; a finished run marks none, and its row says when it finished. A pill on the canvas says
which run it shows, and its X stops showing it. A run keeps every step it goes through, so the
canvas shows the way it went: each step it passed through has an outline, the lines it took from
**Start** on are highlighted, and a step that ran more than once says how often, **2×**. Under the
picked run, or under the live one, the panel lists its steps in order, after what started it
(**Started by GitHub: #42 Fix the booking time**, which opens the issue, or **Started by a
webhook**, **Started by hand**, **Started at step 3 by hand**, **Started on schedule**): each step's
number, its agent or **Your approval**, when it started and how it went (**Done**, **Approved**,
**Rejected** with your note, **Answered yes**, **Answered no**, **Waited**, **Failed** with why,
**Stopped**), a step on a line running at once with its line's letter, **Step 3B**; press one to see
that step on the canvas. Runs from before Rtveli kept this show only where they ended, and if that
step has since been removed, the panel says so.

### Running from a step

**Run from this step**, in a step's panel or its card's right-click menu, starts a run there instead
of at **Start**, saving first if you have changes. It isn't offered on **Wait for all** or on a step
nothing leads to, and can't start while a run is going. From a step on one line of a **Run at
once**, only that line runs, then the workflow goes on from **Wait for all**. What started it is
you, so its trigger fields are empty, and its step list says so when a step reads one (**Trigger
fields such as {{trigger.title}} are empty in this run.**).

## In the web client and on the phone

On a server, owners make, edit, pause and delete workflows in the web client too, on the same
canvas, with **Save** and **Cancel** at the foot of the page.

On a touch screen, hold a card to pick it up; one finger moves the canvas and two fingers zoom. A
tap selects one step; to select several, press **Select**, then tap steps or drag on empty space to
draw a box, and press **Done** when finished. In a narrow window the panel floats over the canvas,
and on a phone it rises as a sheet from the bottom. Members see the same canvas without changing it,
answer an approval from its card, and anyone presses **Run now**. Changes you haven't saved wait
while you look elsewhere, and the page warns you before you leave with them.

Templates, files and **Run from this step** are in both clients; the phone shows a run started
part-way (**Started at step 3 by hand**) but has none of them.
