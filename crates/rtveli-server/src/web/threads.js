// Threads, as the desktop's (`ui/thread.rs`, the thread lines in `ui/message.rs`): a side
// conversation with one agent, started from a message in a chat. It runs beside the main chat,
// is kept with it, and reports back to it when its first run is done. Here: the lines under the
// message a thread started from, the reports in the main chat, the pane that shows one thread in
// the side slot (in a narrow window, in the chat's place), its rows in the details and under the
// agents at work. It loads after app.js, whose helpers it uses; app.js calls into it only once
// the first state is in.
"use strict";

// The snapshot's threads, the one shown, and the channel's.
const threadOf = (id) => (state.data?.threads || []).find((t) => t.id === id) || null;
const threadsIn = (channel) => (state.data?.threads || []).filter((t) => t.channel === channel);
const threadBusy = (t) => ["working", "waiting", "asking"].includes(t.state);
// The thread pane is open: a thread, or one about to start from a message (`state.threadDraft`).
const threadOpen = () => !state.page && (threadOf(state.thread)?.channel === state.channel || state.threadDraft?.channel === state.channel);

// A thread's place, as the history's helpers read a channel: its sessions, its streaming
// messages and its questions, with `thread` for the commands that take one.
const threadPlace = (t, channel) => ({ ...channel, sessions: t.sessions || [], streaming: t.streaming || [], permissions: t.permissions || [], thread: t.id });

// Compact now for the agent's session in the thread (owners), held with the reason while it works.
function compactButton(t, s) {
  const agent = agentOf(s.agent);
  if (!isOwner() || !agent) return null;
  const held = compactHeld(agent, s);
  return el("button", { type: "button", class: "ghost small", id: `thread-compact-${s.agent}`, disabled: Boolean(held), title: held || tr("Shorten its context now, before its next turn"),
    onclick: () => compactAgent(s.agent, t.channel, t.id) }, tr("Compact now"));
}

// The agent a thread from `m` would be with: the agent who wrote it; for a person's message, the
// one it went to (the one it mentions, the direct chat's, the only one, or the lead). Null when it
// went to nobody.
function threadAgentFor(m, channel) {
  if (m.author.kind === "agent") return channel.members.includes(m.author.id) ? m.author.id : null;
  const text = m.body.text || "";
  const named = [...text.matchAll(/(?:^|[^\w-])@([A-Za-z][\w.-]*)/g)].map((x) => x[1].toLowerCase());
  if (named.includes("all")) return null;
  const mentioned = channel.members.filter((id) => named.includes((agentName(id) || "").toLowerCase()));
  if (mentioned.length) return mentioned.length === 1 ? mentioned[0] : null;
  if (channel.members.length === 1) return channel.members[0];
  return channel.lead ?? null;
}

// The thread already started from message `id` with `agent`, if any.
const threadFrom = (id, agent) => (state.data?.threads || []).find((t) => t.parent === id && t.agent === agent && !t.archived) || null;

// Open a thread in the pane (and its chat, if another is open).
function openThread(id) {
  const t = threadOf(id);
  if (!t) return;
  if (state.thread !== id) state.threadView = null;
  if (state.thread !== id) threadParts().text.abortDictating?.();
  state.thread = id;
  state.threadDraft = null;
  state.renamingThread = false;
  threadParts().conflict = null;
  if (t.channel !== state.channel || state.page) openChannel(t.channel);
  else refresh();
  setTimeout(() => threadParts().text.focus(), 0);
}

// "Reply in thread" on a message: the thread with it, or the pane ready to start one.
function replyInThread(m) {
  const channel = channelOf(state.channel);
  if (!channel) return;
  const agent = threadAgentFor(m, channel);
  if (agent == null) return showError(tr("Mention an agent to start a thread."));
  const open = threadFrom(m.id, agent);
  if (open) return openThread(open.id);
  threadParts().text.abortDictating?.();
  state.thread = null;
  state.threadView = null;
  state.threadDraft = { channel: channel.id, parent: m.id, agent };
  render();
  threadParts().text.focus();
}

function closeThread() {
  if (!state.thread && !state.threadDraft) return;
  threadParts().text.abortDictating?.();
  state.thread = null;
  state.threadDraft = null;
  state.threadView = null;
  state.renamingThread = false;
  render();
  $("text").focus();
}

// The words for where a thread stands, on its line under the message: [words, tone].
function threadWords(t) {
  const name = agentName(t.agent);
  switch (t.state) {
    case "working": return [trn(t.replies, "{n} reply · {name} is working", "{n} replies · {name} is working", { name }), "info"];
    case "waiting": {
      const limit = agentOf(t.agent)?.thread_limit ?? 1;
      return [trn(limit, "Waiting its turn · {name} works on {n} thread at once", "Waiting its turn · {name} works on {n} threads at once", { name }), ""];
    }
    case "asking": return [trf("{name} asks you something", { name }), "warn"];
    case "stopped": return [trn(t.replies, "Stopped · {n} reply", "Stopped · {n} replies"), ""];
    case "failed": return [trf("{name} ran into a problem", { name }), "bad"];
    default: {
      const done = trn(t.replies, "Done · {n} reply", "Done · {n} replies");
      return [t.unread ? `${done} · ${trn(t.unread, "{n} new", "{n} new")}` : done, ""];
    }
  }
}
// One word for it, in the details.
const THREAD_STATES = { waiting: mark("Waiting"), working: mark("Working"), asking: mark("Asking"), done: mark("Done"), stopped: mark("Stopped"), failed: mark("Failed") };
const threadStateWord = (t) => tr(THREAD_STATES[t.state] || THREAD_STATES.done);

// The threads started from the messages a block shows, one line each, under it as the plan is.
// Archived ones show only in the details. More than three: three, and a line for the rest.
const THREAD_LINES = 3;
function threadLines(ids) {
  const list = (state.data?.threads || []).filter((t) => !t.archived && ids.includes(t.parent));
  if (!list.length) return null;
  const key = list[0].parent;
  const more = state.threadsMore.has(key) ? 0 : Math.max(0, list.length - THREAD_LINES);
  return el("div", { class: "thread-lines", id: `thread-lines-${key}` }, (more ? list.slice(0, THREAD_LINES) : list).map(threadLine),
    more ? el("button", { type: "button", class: "thread-line more", id: `thread-lines-more-${key}`, onclick: () => { state.threadsMore.add(key); render(); } },
      icon("messages-square", 14), el("span", { class: "title" }, trn(more, "{n} more thread", "{n} more threads"))) : null);
}
function threadLine(t) {
  const [words, tone] = threadWords(t);
  const working = t.state === "working";
  return el("button", { type: "button", class: `thread-line ${tone}`, id: `thread-line-${t.id}`, "aria-current": String(state.thread === t.id), onclick: () => openThread(t.id) },
    icon("messages-square", 14), el("span", { class: "title" }, t.title),
    t.state === "asking" ? el("span", { class: "dot warn" }) : null,
    working ? el("span", { class: "mark spinner" }) : null,
    el("span", { class: `state ${tone}` }, words),
    working ? agentFace(t.agent, 16) : null);
}

// A thread's report in the main chat: "Rusa finished “Fix CSV export”: …", muted, one line, with
// Open thread while the thread is there. Reports in a row fold into one card.
function reportWords(m) {
  const r = m.body;
  const name = m.author.kind === "agent" || m.author.kind === "person" ? m.author.name : "Rtveli";
  const title = r.title;
  if (r.outcome === "stopped") return trf("{name} stopped “{title}”.", { name, title });
  if (r.outcome === "failed") return trf("{name} ran into a problem in “{title}”.", { name, title });
  return r.summary ? trf("{name} finished “{title}”: {summary}", { name, title, summary: r.summary }) : trf("{name} finished “{title}”.", { name, title });
}
function reportLine(m) {
  const there = threadOf(m.body.thread);
  return tag(el("div", { class: `report ${m.body.outcome || "done"}` },
    m.author.kind === "agent" ? agentFace(m.author.id, 16) : icon("messages-square", 14),
    el("span", { class: "words" }, reportWords(m)),
    there ? el("button", { type: "button", class: "ghost report-open", id: `thread-report-${m.id}`, onclick: () => openThread(there.id) }, tr("Open thread")) : null), m);
}
function reportsBlock(list) {
  if (list.length === 1) return el("div", { class: "event" }, reportLine(list[0]));
  return el("div", { class: "card reports", id: `thread-reports-${list[0].id}` },
    el("div", { class: "label" }, icon("messages-square", 14), trn(list.length, "{n} thread finished", "{n} threads finished")),
    list.map(reportLine));
}

// Under an agent's row in the chat's work: one row per thread it has under way here, which opens
// it, with its own Stop.
function threadRows(channel) {
  const active = threadsIn(channel.id).filter((t) => !t.archived && threadBusy(t));
  if (!active.length) return [];
  const agents = [...new Set(active.map((t) => t.agent))];
  return agents.map((agent) => {
    const mine = active.filter((t) => t.agent === agent);
    const idle = !busy(channel.sessions.find((s) => s.agent === agent)?.status);
    return el("div", { class: "thread-rows", id: `team-${agent}-threads` },
      idle ? el("div", { class: "thread-rows-head" }, agentFace(agent, 18), el("strong", {}, agentName(agent)),
        el("span", { class: "note" }, trn(mine.length, "{n} thread", "{n} threads"))) : null,
      mine.map((t) => {
        const step = t.state === "waiting" ? tr("waits its turn") : t.state === "asking" ? tr("asks you something") : threadStep(t);
        return el("div", { class: "thread-row", id: `team-${agent}-thread-${t.id}` },
          el("button", { type: "button", class: "thread-row-open", onclick: () => openThread(t.id) },
            icon("messages-square", 14), el("span", { class: "title" }, trf("in “{title}”", { title: t.title })),
            t.state === "working" ? el("span", { class: "mark spinner" }) : t.state === "asking" ? el("span", { class: "dot warn" }) : null,
            el("span", { class: "note" }, step)),
          el("button", { type: "button", class: "ghost icon", id: `team-${agent}-thread-${t.id}-stop`, title: tr("Stop this thread; the rest goes on"), "aria-label": tr("Stop this thread"),
            onclick: () => run({ command: "stop_thread", thread: t.id }) }, icon("x", 14)));
      }));
  });
}
// What a thread's agent is doing: its running step, when the pane has the thread's messages.
function threadStep(t) {
  const view = state.threadView?.thread === t.id ? state.threadView : null;
  const call = view ? [...view.messages].reverse().find((m) => m.body.type === "tool" && runningCall(m.body)) : null;
  return call ? toolTitle(call.body) : tr("Working");
}

// The details' Threads part: those in use, then the archived ones folded, each with Restore.
function detailsThreads(channel) {
  const all = threadsIn(channel.id);
  if (!all.length) return [];
  const live = all.filter((t) => !t.archived), archived = all.filter((t) => t.archived);
  const row = (t) => linkRow(icon("messages-square", 15), t.title, () => openThread(t.id),
    t.unread ? el("span", { class: "dot info", title: trn(t.unread, "{n} new", "{n} new") }) : null,
    el("span", { class: "note" }, threadStateWord(t)));
  const rows = live.map((t) => { const r = row(t); r.id = `details-thread-${t.id}`; return r; });
  const out = el("section", { class: "part", id: "details-threads" },
    el("button", { class: "part-head", "aria-expanded": String(!detailsClosed.has("Threads")), onclick: () => {
      if (!detailsClosed.delete("Threads")) detailsClosed.add("Threads");
      renderPanes(state.data);
    } }, el("span", {}, tr("Threads"), " ", el("span", { class: "faint" }, String(live.length))), icon(detailsClosed.has("Threads") ? "chevron-right" : "chevron-down", 13)));
  if (detailsClosed.has("Threads")) return [out];
  out.append(...rows);
  if (archived.length) {
    const open = state.archivedOpen;
    out.append(el("button", { type: "button", class: "link-row archived-head", id: "details-threads-archived", "aria-expanded": String(open),
      onclick: () => { state.archivedOpen = !open; renderPanes(state.data); } },
    icon(open ? "chevron-down" : "chevron-right", 13), el("span", { class: "grow" }, trn(archived.length, "Archived {n}", "Archived {n}"))));
    if (open) {
      out.append(...archived.map((t) => el("div", { class: "link-row archived", id: `details-thread-${t.id}` },
        icon("messages-square", 15), el("span", { class: "grow", title: t.title }, t.title),
        el("button", { type: "button", class: "ghost", id: `details-thread-restore-${t.id}`, onclick: () => run({ command: "restore_thread", thread: t.id }) }, tr("Restore")))));
    }
  }
  return [out];
}

// The pane's parts that outlive a render: the box being typed in, and the history's scroller,
// so what's typed, the focus and the place read survive answers streaming in.
let threadBits = null;
function threadParts() {
  if (threadBits) return threadBits;
  const text = el("textarea", { id: "thread-text", rows: 1 });
  const send = el("button", { type: "submit", class: "send", id: "thread-send", title: tr("Send (Return)"), "aria-label": tr("Send") }, icon("arrow-up", 16));
  const steer = el("button", { type: "button", class: "ghost steer", id: "thread-steer", onclick: () => threadSteer() });
  const aside = el("button", { type: "button", class: "ghost icon", id: "thread-aside", onclick: () => threadAsk() }, icon("message-circle-question", 18));
  const dictate = el("button", { type: "button", class: "ghost icon dictate", id: "thread-dictate", "aria-pressed": "false" }, icon("mic", 18));
  const bar = el("div", { class: "composer-bar" }, el("span", { class: "grow" }), aside, steer, dictate, send);
  const form = el("form", { class: "composer", id: "thread-composer" }, text, bar);
  const dictateHint = el("p", { class: "route dictate-hint", id: "thread-dictate-hint", hidden: true });
  const hint = el("p", { class: "route", id: "thread-hint" });
  const scroller = el("div", { class: "thread-scroll", id: "thread-scroll" });
  threadBits = { text, send, steer, aside, dictate, form, dictateHint, hint, scroller, renderedFor: null, conflict: null };
  dictation(text, dictate, dictateHint, drawThreadComposer);
  form.addEventListener("submit", (event) => { event.preventDefault(); threadSend(); });
  text.addEventListener("input", () => { text.style.height = "auto"; text.style.height = `${text.scrollHeight}px`; drawThreadComposer(); });
  text.addEventListener("keydown", (event) => {
    if (event.isComposing) return;
    if (event.key === "Escape" && !text.value.trim()) { event.preventDefault(); closeThread(); return; }
    if (event.key !== "Enter" || event.shiftKey) return;
    event.preventDefault();
    if (event.metaKey || event.ctrlKey) threadSteer();
    else if (event.altKey) threadAsk();
    else threadSend();
  });
  return threadBits;
}

// The thread on show, and its agent's session there.
function shownThread() {
  if (!threadOpen()) return null;
  const t = threadOf(state.thread);
  if (t) return { t, agent: t.agent, session: (t.sessions || []).find((s) => s.agent === t.agent) };
  const d = state.threadDraft;
  // A thread deleted elsewhere (by someone else, or with its chat or agent) is no longer in the
  // state: forget it, so the pane closes rather than showing nothing.
  if (!d) {
    state.thread = null;
    state.threadView = null;
    state.renamingThread = false;
    return null;
  }
  return { t: null, agent: d.agent, session: null, draft: d };
}

function drawThreadComposer() {
  const shown = shownThread();
  if (!shown) return;
  const p = threadParts();
  const name = agentName(shown.agent);
  const working = busy(shown.session?.status);
  const empty = !p.text.value.trim();
  p.text.placeholder = trf("Message {name} in this thread", { name });
  p.text.setAttribute("aria-label", p.text.placeholder);
  if (p.text.dataset.listening) p.text.placeholder = tr("Listening…");
  p.dictate.title = tr("Dictate");
  p.dictate.setAttribute("aria-label", tr("Dictate"));
  p.steer.hidden = !working;
  p.steer.disabled = empty;
  p.steer.title = trf("Add this to what {name} is doing now, without stopping it ({keys})", { name, keys: keyLabel("⌘Return") });
  p.steer.replaceChildren(icon("corner-down-right", 15), el("span", { class: "label" }, tr("Steer")));
  p.aside.hidden = !shown.t;
  p.aside.title = trf("Ask {name} on the side about this thread: only you see the answer", { name });
  p.aside.setAttribute("aria-label", tr("Ask on the side"));
  // A member and an agent only owners may ask: the thread is to read, not to write in.
  const locked = ownersOnlyFor(shown.agent);
  p.text.disabled = locked;
  p.send.disabled = locked;
  p.dictate.disabled = locked;
  if (locked) {
    p.steer.disabled = true;
    p.aside.hidden = true;
    p.text.placeholder = trf("Only owners may ask {name}.", { name });
  }
  p.hint.textContent = locked ? trf("Only owners may ask {name}.", { name }) : working
    ? trf("{name} is working here: Return puts this in the queue, {keys} adds it to the work under way.", { name, keys: keyLabel("⌘Return") })
    : trf("Goes to {name} in this thread.", { name });
}

// Sends what's written into the thread, or starts the thread with it. Refused, it comes back.
async function threadSend() {
  const shown = shownThread();
  const p = threadParts();
  const text = p.text.value.trim();
  if (!shown || !text || ownersOnlyFor(shown.agent)) return;
  p.text.value = "";
  p.text.style.height = "auto";
  const channel = state.channel;
  if (shown.draft) {
    const outcome = await run({ command: "start_thread", channel, parent: shown.draft.parent, agent: shown.draft.agent, text });
    if (outcome?.ThreadStarted) {
      state.thread = outcome.ThreadStarted;
      state.threadDraft = null;
      refresh();
    } else if (!p.text.value) p.text.value = text;
    return;
  }
  const outcome = await run({ command: "send", channel, text, attachments: [], thread: shown.t.id });
  if (!outcome && !p.text.value) p.text.value = text;
  drawThreadComposer();
}
// Steers the thread's agent at work there with what's written; nobody at work, it's a message.
async function threadSteer() {
  const shown = shownThread();
  const p = threadParts();
  if (!shown?.t || !busy(shown.session?.status) || ownersOnlyFor(shown.agent)) return threadSend();
  const text = p.text.value.trim();
  if (!text) return;
  p.text.value = "";
  const outcome = await run({ command: "steer", channel: state.channel, text, attachments: [], thread: shown.t.id });
  if (!outcome && !p.text.value) p.text.value = text;
  drawThreadComposer();
}
// Asks the thread's agent on the side about the thread: what's written is the question.
async function threadAsk() {
  const shown = shownThread();
  const p = threadParts();
  if (!shown?.t || ownersOnlyFor(shown.agent)) return;
  const text = p.text.value.trim();
  if (!text) return sayHint(tr("Write the question first, then ask it on the side."));
  p.text.value = "";
  try {
    await api("/api/command", { method: "POST", body: JSON.stringify({ command: "ask_side_question", channel: state.channel, agent: shown.agent, text, thread: shown.t.id }) });
    showError(null);
  } catch (e) {
    showError(trf("{name} can't answer on the side right now: {reason}", { name: agentName(shown.agent), reason: e.message }));
    if (!p.text.value) p.text.value = text;
  }
  refresh();
}

// The pane: its head (title to rename, who and where, a menu, close), the message it started
// from, its history, its own row of work with Stop, and its box.
function renderThreadPane(data) {
  const pane = $("thread-pane");
  const shown = shownThread();
  pane.hidden = !shown;
  if (!shown) return;
  const channel = channelOf(state.channel);
  const { t, agent } = shown;
  const name = agentName(agent);
  const p = threadParts();
  const parent = state.view?.messages.find((m) => m.id === (t ? t.parent : shown.draft.parent));
  const agentBranch = agentOf(agent)?.branch?.name;

  // The head.
  const title = state.renamingThread && t ? renameField(t)
    : el("button", { type: "button", class: "thread-title", id: "thread-title", title: t ? trf("Rename “{title}”", { title: t.title }) : null, disabled: !t, onclick: () => { state.renamingThread = true; render(); } },
      t ? t.title : tr("Reply in thread"));
  const where = channel?.kind === "direct" ? trf("with {name}", { name }) : trf("{name} · in #{channel}", { name, channel: channel?.name || "" });
  const sub = [where, t?.branch].filter(Boolean).join(" · ");
  const head = el("header", { class: "thread-head", id: "thread-header" },
    narrow() ? el("button", { type: "button", class: "ghost thread-back", id: "thread-back", title: tr("Back to the chat (Esc)"), onclick: closeThread },
      icon("chevron-left", 16), channel?.kind === "group" ? `#${channel.name}` : channel?.name || "") : null,
    el("div", { class: "titles" }, title, el("div", { class: "subtitle", id: "thread-sub" }, sub)),
    t ? el("button", { type: "button", class: "ghost icon", id: "thread-menu", title: tr("Rename, archive or delete the thread"), "aria-label": tr("More"), "aria-haspopup": "menu",
      onclick: (event) => { event.stopPropagation(); const box = event.currentTarget.getBoundingClientRect(); openMenu(threadMenu(t), box.left - 160, box.bottom + 4); } }, icon("ellipsis", 16)) : null,
    narrow() ? null : el("button", { type: "button", class: "ghost icon", id: "thread-close", title: tr("Close the thread (Esc)"), "aria-label": tr("Close the thread"), onclick: closeThread }, icon("x", 16)));

  // The history: the message it started from, then its own, through the same grouping.
  const view = t && state.threadView?.thread === t.id ? state.threadView : null;
  const place = t ? threadPlace(t, channel) : { ...channel, sessions: [], streaming: [], permissions: [] };
  const nodes = [];
  nodes.push(el("button", { type: "button", class: "thread-parent", id: "thread-parent", title: tr("Show it in the chat"), onclick: () => {
    const id = t ? t.parent : shown.draft.parent;
    state.highlight = id;
    state.reveal = id;
    if (narrow()) { state.thread = null; state.threadDraft = null; }
    refresh();
  } }, parent ? [el("span", { class: "who" }, authorName(parent.author)), el("span", { class: "words" }, (parent.body.text || "").split("\n").filter(Boolean).slice(0, 3).join(" "))]
    : el("span", { class: "words" }, tr("The message it started from"))));
  if (view?.earlier) nodes.push(el("button", { type: "button", class: "earlier", id: "thread-earlier", onclick: () => loadThreadEarlier() }, icon("arrow-up", 14), tr("Earlier messages")));
  if (view) nodes.push(...blocks(view.messages).map((b) => block(b, place)));
  else if (t) nodes.push(el("p", { class: "note" }, tr("Loading…")));

  // Its permission questions, answered here.
  const asks = (t?.permissions || []).map((q) => el("div", { class: "ask", id: `thread-ask-${q.agent}` },
    el("div", { class: "ask-head" }, icon("circle-alert", 14), agentFace(q.agent, 16), el("span", {}, trf("{name} asks to", { name: agentName(q.agent) }))),
    el("div", { class: "ask-body" }, el("div", { class: "what" }, q.request.title),
      ownersOnlyFor(q.agent) ? ownersAnswer(q.agent, `thread-ask-${q.agent}-owners`) : el("div", { class: "actions" }, q.request.options.map((option, i) => el("button", {
        class: i === 0 && option.kind.startsWith("allow") ? "primary" : null,
        onclick: () => run({ command: "answer_permission", channel: t.channel, agent: q.agent, option_id: option.id, thread: t.id }),
      }, option.name))))));

  // Its own row of work: who, the step, Stop; what waits, under it.
  const strip = [];
  if (t) {
    for (const s of t.sessions || []) {
      const who = agentName(s.agent);
      const step = s.status === "Starting" ? tr("Starting") : s.compacting ? tr("Compacting its context") : busy(s.status) ? threadStep(t)
        : t.state === "waiting" && s.agent === t.agent ? tr("Waiting its turn")
          : t.state === "asking" ? trf("{name} asks you something", { name: who }) : statusWord(s.status);
      strip.push(el("div", { class: "thread-strip-row", id: `thread-strip-${s.agent}` }, agentFace(s.agent, 20, s.status), el("strong", {}, who),
        busy(s.status) ? el("span", { class: "mark spinner" }) : null, el("span", { class: "note grow" }, step),
        // While work runs here, Stop takes the row's end; compacting waits for it anyway.
        threadBusy(t) ? null : compactButton(t, s)));
      const queue = queueList(place, s);
      if (queue) strip.push(queue);
    }
    if (threadBusy(t)) {
      strip.push(el("div", { class: "thread-strip-stop" }, el("button", { type: "button", class: "ghost", id: "thread-stop", title: tr("Stop the work in this thread; the chat goes on"),
        onclick: () => run({ command: "stop_thread", thread: t.id }) }, icon("square", 13), tr("Stop"))));
    }
    if (!view?.messages.length && !threadBusy(t) && !(t.sessions || []).length) strip.push(el("div", { class: "thread-strip-row" }, agentFace(agent, 20), el("strong", {}, name), el("span", { class: "note grow" }, tr("Starting"))));
  } else {
    strip.push(el("p", { class: "note", id: "thread-new-note" }, trf("Starts a thread with {name}. The chat stays free.", { name })));
  }

  // When it's done on a branch of its own: what it changed, and Merge for owners.
  let merge = null;
  if (t?.branch && !threadBusy(t)) {
    const changes = t.changes;
    merge = el("div", { class: "thread-merge", id: "thread-merge-row" },
      el("span", { class: "branch" }, el("code", {}, t.branch),
        changes ? el("span", { class: "plus" }, `+${changes.insertions}`) : null, changes ? el("span", { class: "minus" }, `−${changes.deletions}`) : null),
      el("span", { class: "grow" }),
      isOwner() && agentBranch ? el("button", { type: "button", id: "thread-merge", onclick: () => mergeThread(t, agentBranch) }, trf("Merge into {branch}", { branch: agentBranch })) : null);
    if (p.conflict === t.id && agentBranch) {
      merge = el("div", { class: "thread-merge-wrap" }, merge, el("div", { class: "thread-merge conflict", id: "thread-merge-conflict" },
        el("span", { class: "grow" }, trf("It changes the same lines as {branch}.", { branch: agentBranch })),
        el("button", { type: "button", id: "thread-merge-ask", onclick: () => {
          p.conflict = null;
          run({ command: "send", channel: t.channel, thread: t.id, attachments: [], text: trf("Merging this thread into {branch} conflicts: it changes the same lines. Bring it up to date with {branch} and sort that out.", { branch: agentBranch }) });
        } }, trf("Ask {name} to sort it out", { name }))));
    }
  }

  // A side answer asked in this thread.
  const q = t ? (data.side_questions || []).find((x) => x.thread === t.id && x.agent === agent) : null;
  const aside = q ? el("div", { class: "card thread-side", id: `thread-aside-${agent}` },
    el("div", { class: "label" }, icon("message-circle-question", 14), trf("Asking {name} on the side", { name }), el("span", { class: "grow" }),
      q.state === "asking" ? el("button", { type: "button", class: "ghost", id: "thread-aside-stop", onclick: () => run({ command: "stop_side_question", agent }) }, tr("Stop")) : null,
      el("button", { type: "button", class: "ghost icon", id: "thread-aside-close", title: tr("Close. The answer isn't kept."), "aria-label": tr("Close"),
        onclick: () => run({ command: "dismiss_side_question", agent }) }, icon("x", 14))),
    el("div", { class: "aside-asked" }, trf("You asked: {question}", { question: q.question })),
    q.answer ? markdown(q.answer, q.state === "asking") : el("div", { class: "aside-state" }, el("span", { class: "mark spinner" }), tr("Reading the thread…")),
    q.state === "failed" ? el("div", { class: "aside-state bad" }, trf("The answer stopped: {reason}", { reason: q.error ? serverWords(q.error) : tr("it couldn't answer.") })) : null) : null;

  const scroller = p.scroller;
  const key = t ? `t${t.id}` : `d${shown.draft.parent}`;
  const switched = p.renderedFor !== key;
  p.renderedFor = key;
  const atBottom = switched || scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 40;
  scroller.replaceChildren(el("div", { class: "thread-history" }, ...nodes));
  drawThreadComposer();
  const foot = el("div", { class: "thread-foot" }, ...asks, ...strip, merge, aside, p.form, p.dictateHint, p.hint);
  pane.replaceChildren(head, scroller, foot);
  if (atBottom) scroller.scrollTop = scroller.scrollHeight;
  if (state.renamingThread) $("thread-title-field")?.focus();
}

// The title, as a field: Return saves, Escape lets go.
function renameField(t) {
  const input = el("input", { id: "thread-title-field", value: t.title, "aria-label": tr("Title"), maxlength: 80 });
  const done = () => { state.renamingThread = false; render(); };
  input.addEventListener("keydown", async (event) => {
    if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); done(); }
    if (event.key === "Enter") {
      event.preventDefault();
      const title = input.value.trim();
      if (title && title !== t.title) await run({ command: "rename_thread", thread: t.id, title });
      done();
    }
  });
  input.addEventListener("blur", () => { if (state.renamingThread) done(); });
  return input;
}

// The pane's menu: Rename, Archive or Restore, Delete (owners), Copy link. Archiving and deleting
// wait until the thread stops.
function threadMenu(t) {
  const working = threadBusy(t);
  const stopFirst = working ? tr("Stop it first.") : null;
  return [
    ["pencil", tr("Rename"), () => { state.renamingThread = true; render(); }, "thread-rename"],
    t.archived ? ["undo-2", tr("Restore thread"), () => run({ command: "restore_thread", thread: t.id }), "thread-restore"]
      : ["folder-open", tr("Archive thread"), () => run({ command: "archive_thread", thread: t.id }).then((o) => { if (o) closeThread(); }), "thread-archive", stopFirst],
    isOwner() ? ["trash-2", tr("Delete thread…"), () => deleteThread(t), "thread-delete", stopFirst] : null,
    null,
    ["copy", tr("Copy link"), () => copyText(`${location.origin}${location.pathname}#thread=${t.id}`, null), "thread-copy-link"],
  ].filter((item, i, all) => item !== null || (i > 0 && all[i - 1] !== null));
}

function deleteThread(t) {
  const words = (t.branch ? trn(t.replies, "Delete “{title}”? Its {n} message goes too. Its branch stays.", "Delete “{title}”? Its {n} messages go too. Its branch stays.", { title: t.title })
    : trn(t.replies, "Delete “{title}”? Its {n} message goes too.", "Delete “{title}”? Its {n} messages go too.", { title: t.title }));
  dialog(words, [], tr("Delete"), async () => {
    await api("/api/command", { method: "POST", body: JSON.stringify({ command: "delete_thread", thread: t.id }) });
    closeThread();
    refresh();
    return true;
  });
  $("dialog-ok").classList.add("danger");
  $("dialog").addEventListener("close", () => $("dialog-ok").classList.remove("danger"), { once: true });
}

async function mergeThread(t, branch) {
  const p = threadParts();
  try {
    await api("/api/command", { method: "POST", body: JSON.stringify({ command: "merge_thread", thread: t.id }) });
    p.conflict = null;
    showError(null);
  } catch (e) {
    if (/conflict|same lines/i.test(e.message)) p.conflict = t.id; else showError(e.message);
  }
  refresh();
  return branch;
}

// Older messages in the thread, a page in front of those held, keeping the reader's place.
let loadingThreadEarlier = false;
async function loadThreadEarlier() {
  const view = state.threadView;
  if (loadingThreadEarlier || !view?.earlier || !view.messages.length) return;
  loadingThreadEarlier = true;
  try {
    const before = view.messages[0].id;
    const page = await api(`/api/threads/${view.thread}/earlier?before=${before}`);
    const now = state.threadView;
    if (!now || now.thread !== view.thread || now.messages[0]?.id !== before) return;
    const scroller = threadParts().scroller;
    const fromBottom = scroller.scrollHeight - scroller.scrollTop;
    state.threadView = { ...now, earlier: page.more, loadedEarlier: (now.loadedEarlier || 0) + page.messages.length, messages: [...page.messages, ...now.messages] };
    render();
    scroller.scrollTop = scroller.scrollHeight - fromBottom;
  } catch (e) {
    showError(e.message);
  } finally {
    loadingThreadEarlier = false;
  }
}
