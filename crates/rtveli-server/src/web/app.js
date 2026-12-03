// Rtveli's web client. It reads state from the server's API, sends the core's commands, and
// refreshes when the server's WebSocket says something changed. Everything from the server is
// shown as text (never as HTML), so nothing an agent writes can run in the page.
"use strict";

const TOKEN_KEY = "rtveli.token";
const state = { token: null, data: null, channel: null, view: null, socket: null, timer: null, refreshing: false, again: false, section: "chats", page: null, changes: null, highlight: null, reveal: null, attaching: [],
  // The last place each channel was marked read; what the reader has been told about.
  marked: {}, watch: { primed: false, asked: new Set(), approvals: new Set(), unread: new Map(), pending: new Set() },
  // The reject note being written, for one approval ({ run, step, text }), and the approvals
  // answered here that the run hasn't moved on from yet (by approvalKey).
  rejecting: null, answering: new Set(),
  // The thread open in the pane (threads.js), or the one about to start from a message
  // ({ channel, parent, agent }); its messages, as a channel's; the messages whose threads all show.
  thread: null, threadDraft: null, threadView: null, threadsMore: new Set(), archivedOpen: false, renamingThread: false,
  // Usage: the report on the page, the days it was asked for (7, 30 or 90), what its chart
  // measures, and why the last load failed.
  usage: null, usageDays: 30, usageMeasure: "tokens", usageError: null };
const $ = (id) => document.getElementById(id);

// Small DOM helper: el("div", { class: "x", onclick }, child, "text", …)
function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value === undefined || value === null || value === false) continue;
    if (key.startsWith("on")) node.addEventListener(key.slice(2), value);
    else if (key === "class") node.className = value;
    else node.setAttribute(key, value === true ? "" : value);
  }
  for (const child of children.flat()) {
    if (child !== null && child !== undefined && child !== false) node.append(child instanceof Node ? child : String(child));
  }
  return node;
}

// API

// The server couldn't be reached at all (as opposed to answering with an error).
class Offline extends Error {}

async function api(path, options = {}) {
  const token = state.token;
  let response;
  try {
    response = await fetch(path, {
      ...options,
      headers: { "Authorization": `Bearer ${token}`, "Content-Type": "application/json", ...(options.headers || {}) },
    });
  } catch {
    throw new Offline(tr("Can't reach Rtveli. Trying again…"));
  }
  const body = await response.json().catch(() => ({}));
  if (response.status === 401) {
    // Only if it's still our token: a request sent before signing in with a new link must not
    // sign that new link out.
    if (token === state.token) signOut(body.error || tr("Please sign in again."));
    throw new Error(body.error || tr("unauthorized"));
  }
  if (!response.ok) throw new Error(body.error ? serverWords(body.error) : `HTTP ${response.status}`);
  return body;
}
// The server says why it refused in English. Where the same words are translated (the desktop
// says them too, keyed by their English with a step's number as {number}), say them in the
// person's language.
function serverWords(text) {
  if (said(text)) return tr(text);
  const number = text.match(/\d+/)?.[0];
  const key = number && text.replace(number, "{number}");
  return key && said(key) ? trf(key, { number }) : text;
}

async function run(command) {
  try {
    const answer = await api("/api/command", { method: "POST", body: JSON.stringify(command) });
    showError(null);
    refresh();
    return answer.outcome;
  } catch (e) {
    showError(e.message);
    return null;
  }
}

function showError(message) {
  $("error").hidden = !message;
  $("error").textContent = message || "";
}

// Signing in

// Translations, keyed by the English, as the desktop app's: tr("Settings"), trf("Goes to
// {name}.", { name }), and mark("…") for a string translated where it's shown. A language's words
// come from /locales/<id>.json; what it lacks stays English. The choice is kept per browser.
const LANGUAGE_KEY = "rtveli.language";
const i18n = { words: {}, id: "en", languages: [{ id: "en", name: "English" }] };
const said = (text) => (typeof i18n.words[text] === "string" && i18n.words[text].trim() ? i18n.words[text] : null);
const tr = (text) => said(text) || text;
const fillIn = (text, vars) => text.replace(/\{(\w+)\}/g, (all, name) => (name in vars ? String(vars[name]) : all));
const trf = (text, vars) => fillIn(tr(text), vars);
// A count's words, as trn(3, "{n} task", "{n} tasks"): the language's form for n, by its
// plural rules; {n} is the count unless vars gives its own n ("1,204").
function trn(n, one, other, vars = {}) {
  const forms = i18n.words[other];
  let text = n === 1 ? one : other;
  if (typeof forms === "string" && forms.trim()) text = forms;
  else if (forms && typeof forms === "object") {
    const form = forms[new Intl.PluralRules(i18n.id).select(n)] || forms.other;
    if (form && form.trim()) text = form;
  }
  return fillIn(text, { n, ...vars });
}
const mark = (text) => text;
// Dates in the language chosen here, or (none chosen) in the browser's own way.
const dateLocale = () => (localStorage.getItem(LANGUAGE_KEY) ? i18n.id : undefined);
async function loadLanguage() {
  try {
    i18n.languages = await (await fetch("/locales.json")).json();
  } catch { /* English, then */ }
  const chosen = localStorage.getItem(LANGUAGE_KEY);
  const wanted = chosen ? [chosen] : [...(navigator.languages || []), navigator.language];
  const found = wanted.map((l) => (l || "").toLowerCase().split(/[-_]/)[0]).find((id) => i18n.languages.some((l) => l.id === id));
  i18n.id = found || "en";
  i18n.words = {};
  if (i18n.id !== "en") {
    try { i18n.words = await (await fetch(`/locales/${i18n.id}.json`)).json(); } catch { /* English, then */ }
  }
  document.documentElement.lang = i18n.id;
  translatePage();
}
// The page's own words (index.html has them in English): set again whenever the language loads.
function translatePage() {
  const set = (node, text, ...attrs) => {
    if (!node) return;
    if (!attrs.length) node.textContent = text;
    for (const attr of attrs) node.setAttribute(attr, text);
  };
  const q = (selector) => document.querySelector(selector);
  set(q("#signin > p:not(.error)"), tr("Open the invite link you were given, or paste it here."));
  set($("signin-link"), tr("Invite link"), "aria-label");
  set(q("#signin-form button"), tr("Sign in"));
  set(q(".rail"), tr("Sections"), "aria-label");
  set($("rail-chats"), tr("Chats"), "title", "aria-label");
  set($("rail-tasks"), tr("Tasks"), "title", "aria-label");
  set($("rail-workflows"), tr("Workflows"), "title", "aria-label");
  set($("rail-usage"), tr("Usage"), "title", "aria-label");
  set($("rail-market"), tr("Marketplace"), "title", "aria-label");
  set($("rail-settings"), tr("Settings"), "title", "aria-label");
  set($("sidebar"), tr("Chats and workflows"), "aria-label");
  set($("settings-back"), tr("Back to the chats"), "title", "aria-label");
  set($("stop-all"), tr("Stop all"));
  set($("new-channel"), tr("New channel"), "title", "aria-label");
  set($("new-agent"), tr("New agent"), "title", "aria-label");
  set($("new-workflow"), tr("New workflow"), "title", "aria-label");
  set($("rail-help"), tr("Help"), "title", "aria-label");
  set($("search"), tr("Search"), "placeholder", "aria-label");
  set($("toggle-right"), tr("Details (⌥⌘I)"), "title");
  set($("toggle-right"), tr("Show or hide details"), "aria-label");
  set($("text"), tr("Message"), "placeholder", "aria-label");
  set($("attach"), tr("Attach a file (or drop or paste it here)"), "title");
  set($("attach"), tr("Attach a file"), "aria-label");
  set($("stop"), tr("Stop"));
  $("stop").title = tr("Stop everything in this chat, threads too (Esc)");
  set($("aside-send"), tr("Ask on the side"), "aria-label");
  set($("dictate"), tr("Dictate"), "title", "aria-label");
  set($("send"), tr("Send (Return)"), "title");
  set($("send"), tr("Send"), "aria-label");
  set($("details"), tr("Details"), "aria-label");
  set($("find-label"), tr("Find a chat, an agent or an action"));
  set($("topbar-find"), tr("Find a chat, an agent or an action"), "title", "aria-label");
  set(q("#dialog-form button[value=cancel]"), tr("Close"));
}
async function setLanguage(id) {
  if (id) localStorage.setItem(LANGUAGE_KEY, id); else localStorage.removeItem(LANGUAGE_KEY);
  await loadLanguage();
  render();
}

function start() {
  const hash = new URLSearchParams(location.hash.slice(1));
  if (hash.get("thread")) {
    state.linkedThread = Number(hash.get("thread"));
    history.replaceState(null, "", location.pathname);
  }
  if (hash.get("token")) {
    localStorage.setItem(TOKEN_KEY, hash.get("token"));
    history.replaceState(null, "", location.pathname);
  }
  // Another link in this tab may sign in someone else.
  if (state.data) leaveDrafts();
  state.token = localStorage.getItem(TOKEN_KEY);
  if (!state.token) return signOut("");
  $("signin").hidden = true;
  $("app").hidden = false;
  state.channel = null;
  connect();
  refresh();
  // A slow safety net, in case the WebSocket is blocked somewhere.
  if (!state.timer) state.timer = setInterval(refresh, 15000);
}

// Opening another invite link in this tab only changes the URL's #part: sign in with it.
window.addEventListener("hashchange", () => {
  if (new URLSearchParams(location.hash.slice(1)).get("token")) loadLanguage().finally(start);
});

function signOut(message) {
  if (state.data) leaveDrafts();
  localStorage.removeItem(TOKEN_KEY);
  state.token = null;
  $("app").hidden = true;
  $("signin").hidden = false;
  $("signin-error").textContent = message;
}

$("signin-form").addEventListener("submit", (event) => {
  event.preventDefault();
  const text = $("signin-link").value.trim();
  const token = text.includes("#token=") ? text.split("#token=")[1] : text;
  if (!token) return;
  localStorage.setItem(TOKEN_KEY, token);
  start();
});

// Live updates

function connect() {
  if (state.socket) {
    state.socket.onclose = null;
    state.socket.close();
  }
  const scheme = location.protocol === "https:" ? "wss" : "ws";
  const socket = new WebSocket(`${scheme}://${location.host}/api/events?token=${encodeURIComponent(state.token)}`);
  state.socket = socket;
  socket.onmessage = () => refresh();
  socket.onclose = () => {
    if (state.token && state.socket === socket) setTimeout(connect, 2000);
  };
}

async function refresh() {
  if (!state.token) return;
  if (state.refreshing) {
    state.again = true;
    return;
  }
  state.refreshing = true;
  const started = Date.now();
  try {
    state.data = await api("/api/state");
    // A just-made agent's chat opens once the state has it.
    const made = state.opening != null && state.data.agents.find((a) => a.id === state.opening);
    if (made) {
      state.channel = made.direct_channel;
      state.opening = null;
    }
    // A thread's link opens its chat with the thread.
    const linked = state.linkedThread != null && threadOf(state.linkedThread);
    if (linked) {
      state.channel = linked.channel;
      state.thread = linked.id;
      state.linkedThread = null;
    }
    if (!state.channel || !state.data.channels.some((c) => c.id === state.channel)) {
      state.channel = state.data.channels[0]?.id ?? null;
    }
    // A thread that's gone (deleted, or its chat's) closes its pane.
    if (state.thread != null && threadOf(state.thread)?.channel !== state.channel) {
      state.thread = null;
      state.threadView = null;
    }
    if (state.threadDraft && state.threadDraft.channel !== state.channel) state.threadDraft = null;
    // However the chat changed (a new agent's, one deleted), the message box follows it, with
    // the drafts this browser kept for the workspace. A deleted chat takes its draft with it.
    loadDrafts();
    const gone = [...drafts.keys()].filter((id) => !channelOf(id));
    for (const id of gone) drafts.delete(id);
    swapDraft(state.channel);
    if (gone.length) keepDrafts();
    const fresh = state.channel ? await fetchMessages(state.channel, state.view) : null;
    state.view = keepEarlier(fresh, state.view);
    // The thread open in the pane, fetched the same way.
    const thread = state.thread != null && !state.page ? await fetchThread(state.thread, state.threadView).catch(() => null) : null;
    state.threadView = keepEarlier(thread, state.threadView);
    // Back after losing the server: clear its banner (a command's error stays until the next command).
    if (state.offline) showError(null);
    state.offline = false;
    render();
    watch(state.data);
    markRead();
  } catch (e) {
    if (!state.token) return;
    if (!(e instanceof Offline)) console.error(e);
    state.offline = true;
    showError(e.message);
  } finally {
    state.refreshing = false;
    if (state.again) {
      // While agents stream, changes come faster than a round trip: refetch at most ten times a
      // second, which still reads as live and stays well inside the server's rate limit.
      state.again = false;
      setTimeout(refresh, Math.max(0, REFRESH_GAP - (Date.now() - started)));
    }
  }
}

// The shortest time between one refresh's start and the next, in milliseconds.
const REFRESH_GAP = 100;

// A channel's messages: only what changed since `held` (what we have of it), merged by id.
const KEPT_MESSAGES = 300;

async function fetchMessages(channel, held) {
  return fetchFrom(`/api/channels/${channel}`, held && held.channel === channel && held.thread == null ? held : null);
}
// A thread's, from its own address, the same way.
async function fetchThread(thread, held) {
  return fetchFrom(`/api/threads/${thread}`, held && held.thread === thread ? held : null);
}
async function fetchFrom(path, held) {
  const since = held ? `?epoch=${held.epoch}&since=${held.rev}` : "";
  const answer = await api(`${path}${since}`);
  if (answer.complete || !held || answer.epoch !== held.epoch) {
    // A full set, or changes against a run of the server we don't have: start over if needed.
    return answer.complete ? answer : fetchFrom(path, null);
  }
  const messages = held.messages.slice();
  for (const message of answer.messages) {
    const i = messages.findIndex((m) => m.id === message.id);
    if (i >= 0) messages[i] = message;
    else {
      const at = messages.findIndex((m) => m.id > message.id);
      messages.splice(at < 0 ? messages.length : at, 0, message);
    }
  }
  // Once older pages are loaded, nothing drops off the front: the reader went back to read them.
  const kept = held.loadedEarlier ? messages : messages.slice(-KEPT_MESSAGES);
  return { ...answer, rev: Math.max(answer.rev, held.rev), earlier: held.earlier, loadedEarlier: held.loadedEarlier, messages: kept };
}

// A fetch that started before older pages came in still keeps them: what's in `held` from
// before the fetched messages goes in front, unless the server started over.
function keepEarlier(fresh, held) {
  if (!fresh || !held?.loadedEarlier || held.channel !== fresh.channel || held.thread !== fresh.thread || held.epoch !== fresh.epoch) return fresh;
  if ((fresh.loadedEarlier || 0) >= held.loadedEarlier) return fresh;
  const first = fresh.messages[0]?.id;
  const older = first === undefined ? [] : held.messages.filter((m) => m.id < first);
  return { ...fresh, messages: [...older, ...fresh.messages], earlier: held.earlier, loadedEarlier: held.loadedEarlier };
}

// Older messages, a page at a time in front of those held (or back to message `to`), keeping
// the reader's place.
let loadingEarlier = false;
async function loadEarlier(to = null) {
  const view = state.view;
  if (loadingEarlier || !view?.earlier || !view.messages.length) return;
  loadingEarlier = true;
  try {
    const before = view.messages[0].id;
    const page = await api(`/api/channels/${view.channel}/earlier?before=${before}${to ? `&to=${to}` : ""}`);
    // The view may have moved on meanwhile; only a page that still fits goes in.
    const now = state.view;
    if (!now || now.channel !== view.channel || now.messages[0]?.id !== before) return;
    const scroller = $("scroller");
    const fromBottom = scroller.scrollHeight - scroller.scrollTop;
    state.view = { ...now, earlier: page.more, loadedEarlier: (now.loadedEarlier || 0) + page.messages.length, messages: [...page.messages, ...now.messages] };
    seenCount += page.messages.length; // Old news: they don't count toward "new".
    // Going to a search hit, the render shows it; otherwise the reader stays where they were.
    const revealing = Boolean(state.reveal);
    render();
    if (!revealing) scroller.scrollTop = scroller.scrollHeight - fromBottom;
  } catch (e) {
    showError(e.message);
  } finally {
    loadingEarlier = false;
  }
}

// The "Earlier messages" row loads the next page as it scrolls into view.
const earlierWatch = new IntersectionObserver((entries) => {
  // Only once the reader is up there: not while a channel opens and settles at its end.
  const scroller = $("scroller");
  if (entries.some((e) => e.isIntersecting) && scroller.scrollTop < scroller.clientHeight) loadEarlier();
}, { root: $("scroller") });

// Rendering

const HUES = [255, 150, 45, 320, 285, 130, 15, 350];
const hue = (seed) => HUES[((seed % HUES.length) + HUES.length) % HUES.length];
const agentOf = (id) => state.data.agents.find((a) => a.id === id);
const agentName = (id) => agentOf(id)?.name ?? tr("An agent");
const isOwner = () => state.data?.me?.role === "owner";
const channelOf = (id) => state.data?.channels.find((c) => c.id === id);
const busy = (status) => status === "Working" || status === "Starting";
// A session's status as shown: the core's Idle, Stopped, Ready, Starting and Working.
const STATUS_WORDS = { Idle: mark("idle"), Stopped: mark("stopped"), Ready: mark("ready"), Starting: mark("starting"), Working: mark("working") };
const statusWord = (status) => (status ? tr(STATUS_WORDS[status] || status.toLowerCase()) : "");
// The channel's agents that are working or starting.
const busyIn = (channel) => channel.sessions.filter((s) => busy(s.status));
// Whether a workflow run still waits for its approval.
const waitingRun = (run) => state.data.workflows.some((w) => w.run && w.run.id === run);
// The approval steps (their ids) a run waits at now: one per line waiting while steps run at once
// (its threads), none while it waits at none.
const waitingSteps = (run) => stepsWaiting(state.data.workflows.find((w) => w.run?.id === run)?.run);
function stepsWaiting(r) {
  if (r?.threads?.length) return r.threads.filter((t) => t.status === "awaiting_approval").map((t) => t.step_id);
  return r?.status === "awaiting_approval" ? [r.step_id] : [];
}
const waitsAt = (run, step) => waitingSteps(run).includes(step);
// One approval, the same in the chat and on the workflow canvas: a run waiting at a step.
const approvalKey = (run, step) => `${run}:${step}`;
const notingOn = (run, step) => state.rejecting?.run === run && state.rejecting.step === step;
const answering = (run, step) => state.answering.has(approvalKey(run, step));
// A note or a sent answer lasts only while its run still waits at that step, so the run's next
// approval (or this one again, after a loop) starts clean.
function settleApprovals() {
  if (state.rejecting && !waitsAt(state.rejecting.run, state.rejecting.step)) state.rejecting = null;
  for (const key of state.answering) {
    const [run, step] = key.split(":").map(Number);
    if (!waitsAt(run, step)) state.answering.delete(key);
  }
}
// Answering names the step, so an answer to an approval the run has left (pressed twice, or
// answered elsewhere first) is refused and shown as an error, never taken for the next one. Its
// buttons stay disabled from the press until the run moves on, or the answer fails.
async function answerApproval(runId, step, approve, note) {
  const key = approvalKey(runId, step);
  if (state.answering.has(key)) return;
  state.answering.add(key);
  if (notingOn(runId, step)) state.rejecting = null;
  render();
  const done = await run({ command: "answer_approval", run: runId, ...(step ? { step } : {}), approve, ...(note ? { note } : {}) });
  if (done === null) {
    state.answering.delete(key);
    refresh();
  }
}
const isMine = (m) => m.author.kind === "person" && m.author.id === state.data.me.id;
// Step groups the reader opened or closed, against the default (open while running).
const toggled = new Set();

function avatar(kind, id, name, size, status) {
  const node = el("span", {
    class: `avatar${kind === "person" ? " person" : ""}`,
    style: `width:${size}px;height:${size}px;font-size:${Math.round(size * 0.46)}px;background:oklch(64% 0.17 ${hue(kind === "person" ? id * 7 + 3 : id)})`,
    "aria-hidden": "true",
  }, ((name || "?").match(/[\p{L}\p{N}]/u)?.[0] || "?").toUpperCase());
  if (status) node.append(el("span", { class: `badge ${status}` }));
  return node;
}

// Agents' looks: the same shapes and colours as the desktop app (ui/avatar.rs), drawn as SVG.
const SVG_NS = "http://www.w3.org/2000/svg";
// `view` is a square side from the origin, or a whole viewBox ("x y w h") for a drawing framed
// off it.
function svg(view, parts, size, color) {
  const root = document.createElementNS(SVG_NS, "svg");
  for (const [k, v] of Object.entries({ viewBox: typeof view === "string" ? view : `0 0 ${view} ${view}`, width: size, height: size, "aria-hidden": "true" })) root.setAttribute(k, v);
  root.style.color = color;
  for (const [tag, attrs] of parts) {
    const node = document.createElementNS(SVG_NS, tag);
    for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
    root.append(node);
  }
  return root;
}
const fill = (tag, attrs) => [tag, { fill: "currentColor", ...attrs }];
const rounded = (d, width) => ["path", { d, fill: "currentColor", stroke: "currentColor", "stroke-width": width, "stroke-linejoin": "round" }];
const SHAPES = {
  round: [fill("circle", { cx: 12, cy: 12, r: 11 })],
  square: [fill("rect", { x: 1.5, y: 1.5, width: 21, height: 21, rx: 6.5 })],
  triangle: [rounded("M12 5.5L19.75 19H4.25Z", 6)],
  flower: [[7.5, 7.5], [16.5, 7.5], [7.5, 16.5], [16.5, 16.5]].map(([cx, cy]) => fill("circle", { cx, cy, r: 5.8 })).concat([fill("circle", { cx: 12, cy: 12, r: 6 })]),
  hexagon: [rounded("M12 4.2L19 8.15V15.85L12 19.8L5 15.85V8.15Z", 6)],
  pebble: [fill("ellipse", { cx: 12, cy: 13, rx: 11, ry: 9.5 })],
  gem: [rounded("M12 4.35L19.75 9.95L16.8 19H7.2L4.25 9.95Z", 6)],
  pill: [fill("rect", { x: 0.5, y: 5.5, width: 23, height: 13, rx: 6.5 })],
  diamond: [rounded("M12 4.6L19.4 12L12 19.4L4.6 12Z", 6)],
  cloud: [fill("circle", { cx: 7, cy: 14, r: 6.5 }), fill("circle", { cx: 17, cy: 14, r: 6.5 }), fill("circle", { cx: 12, cy: 9, r: 7 }), fill("rect", { x: 7, y: 13, width: 10, height: 7.5 })],
  shield: [rounded("M12 4.1L19 6.55V12C19 15.9 16 18.8 12 19.95C8 18.8 5 15.9 5 12V6.55Z", 5)],
  drop: [rounded("M12 2.9C12 2.9 19.5 10.2 19.5 15A7.5 7.5 0 0 1 4.5 15C4.5 10.2 12 2.9 12 2.9Z", 2)],
};
// The shading over every agent's body, as in the desktop app (ui/avatar.rs), clipped to the
// shape: a shade from the top down and a glow up and to the left, each stop [offset, colour,
// opacity], in the 24-unit box.
const SHADING = {
  shade: { x1: 0, y1: 0, x2: 0, y2: 1, stops: [[0, "#000", 0], [1, "#000", 0.18]] },
  glow: { cx: 0.35, cy: 0.22, r: 0.45, stops: [[0, "#fff", 0.38], [1, "#fff", 0]] },
};
const SHAPE_ORDER = Object.keys(SHAPES);
const EYE_LINE = { triangle: 0.62, drop: 0.62, cloud: 0.56, pebble: 0.56, gem: 0.55, shield: 0.45 };
const SWATCHES = {
  violet: [62, 0.22, 290], red: [63, 0.24, 28], orange: [72, 0.17, 55], amber: [81, 0.16, 85], lime: [79, 0.2, 128],
  green: [73, 0.18, 155], teal: [69, 0.12, 182], sky: [77, 0.14, 230], blue: [64, 0.19, 255], navy: [45, 0.15, 265],
  indigo: [58, 0.23, 275], purple: [60, 0.25, 300], magenta: [65, 0.26, 340], pink: [77, 0.15, 355], wine: [48, 0.17, 12],
  brown: [52, 0.1, 55], sand: [85, 0.08, 80], gray: [70, 0, 0],
};
const SWATCH_ORDER = Object.keys(SWATCHES);
// The looks' names, as the agent form's tooltips show them.
const LOOK_NAMES = {
  round: mark("round"), square: mark("square"), triangle: mark("triangle"), flower: mark("flower"), hexagon: mark("hexagon"), pebble: mark("pebble"),
  gem: mark("gem"), pill: mark("pill"), diamond: mark("diamond"), cloud: mark("cloud"), shield: mark("shield"), drop: mark("drop"),
  violet: mark("violet"), red: mark("red"), orange: mark("orange"), amber: mark("amber"), lime: mark("lime"), green: mark("green"),
  teal: mark("teal"), sky: mark("sky"), blue: mark("blue"), navy: mark("navy"), indigo: mark("indigo"), purple: mark("purple"),
  magenta: mark("magenta"), pink: mark("pink"), wine: mark("wine"), brown: mark("brown"), sand: mark("sand"), gray: mark("gray"),
};
const swatchColor = (name) => { const [l, c, h] = SWATCHES[name] || SWATCHES.violet; return `oklch(${l}% ${c} ${h})`; };
// Rtveli's Look::for_id, for agents no longer in the workspace.
const lookForId = (id) => { const n = ((id % 65536) + 65536) % 65536; return { shape: SHAPE_ORDER[n % 12], color: SWATCH_ORDER[(n * 5) % 18] }; };

// A shape in its swatch with SHADING over it. The shape's parts, drawn white, make a mask, so
// where parts overlap (the flower, the cloud) nothing is shaded twice. Ids are per avatar: ids
// repeated across a page's inline SVGs break once the first one leaves it.
let shapeIds = 0;
function shadedShape(look, size) {
  const id = `look-${++shapeIds}`;
  const node = (tag, attrs, ...children) => {
    const n = document.createElementNS(SVG_NS, tag);
    for (const [k, v] of Object.entries(attrs)) n.setAttribute(k, v);
    n.append(...children);
    return n;
  };
  const white = ([tag, attrs]) => node(tag, { ...attrs, fill: "#fff", ...(attrs.stroke ? { stroke: "#fff" } : {}) });
  const gradient = (tag, name) => {
    const { stops, ...at } = SHADING[name];
    return node(tag, { id: `${id}-${name}`, ...at }, ...stops.map(([offset, color, opacity]) => node("stop", { offset, "stop-color": color, "stop-opacity": opacity })));
  };
  const box = (paint) => node("rect", { width: 24, height: 24, fill: paint });
  const root = svg(24, [], size, swatchColor(look.color));
  root.append(
    node("defs", {}, node("mask", { id: `${id}-m` }, ...(SHAPES[look.shape] || SHAPES.round).map(white)), gradient("linearGradient", "shade"), gradient("radialGradient", "glow")),
    node("g", { mask: `url(#${id}-m)` }, box("currentColor"), box(`url(#${id}-shade)`), box(`url(#${id}-glow)`)),
  );
  return root;
}

// An agent blinks once each time a pointer arrives on it (style.css). Not on :hover, and not on
// every pointerenter: the page is rebuilt whenever the server changes, and a new avatar under a
// pointer resting on the old one matches :hover and, in Chrome, gets a pointerenter too. The old
// one, taken away, never gets its pointerleave, so this stays set until the pointer really leaves.
let pointerOnAvatar = false;
document.addEventListener("pointermove", (e) => { if (!e.target.closest?.(".avatar.look")) pointerOnAvatar = false; }, { passive: true });

function lookAvatar(look, size, status) {
  const node = el("span", {
    class: "avatar look", style: `width:${size}px;height:${size}px`, "aria-hidden": "true",
    onpointerenter: (e) => {
      // Under Reduce Motion no animation runs to end it, so the class would stay and blink later.
      if (!pointerOnAvatar && matchMedia("(prefers-reduced-motion: no-preference)").matches) e.currentTarget.classList.add("blinking");
      pointerOnAvatar = true;
    },
    onpointerleave: () => { pointerOnAvatar = false; },
    onanimationend: (e) => e.currentTarget.classList.remove("blinking"),
  });
  node.append(shadedShape(look, size));
  const w = Math.max(size * 0.085, 1.5), h = Math.max(size * 0.2, 3), gap = size * 0.14;
  const top = size * (EYE_LINE[look.shape] || 0.5) - h / 2, left = size / 2 - gap / 2 - w;
  const eyes = ["amber", "lime", "sand"].includes(look.color) ? "oklch(30% 0.02 80)" : "#fff";
  // --w and --h let a blink (style.css) close each eye to a dot as tall as it is wide.
  for (const x of [left, left + w + gap]) {
    node.append(el("span", { class: "eye", style: `left:${x}px;top:${top}px;width:${w}px;height:${h}px;--w:${w}px;--h:${h}px;background:${eyes}` }));
  }
  if (status) node.append(el("span", { class: `badge ${status}` }));
  return node;
}
const agentFace = (id, size, status) => lookAvatar(agentOf(id)?.face || lookForId(id), size, status);

// Providers' marks: Simple Icons 16.36.0 paths (CC0) for the brands; Grok's plain G (Simple Icons
// has no xAI mark), the API plug and the command prompt are Rtveli's own. The marks are their
// owners' trademarks and only name their products.
const LOGOS = {
  claude_code: { color: "oklch(68% 0.13 40)", parts: [fill("path", { d: "m4.7144 15.9555 4.7174-2.6471.079-.2307-.079-.1275h-.2307l-.7893-.0486-2.6956-.0729-2.3375-.0971-2.2646-.1214-.5707-.1215-.5343-.7042.0546-.3522.4797-.3218.686.0608 1.5179.1032 2.2767.1578 1.6514.0972 2.4468.255h.3886l.0546-.1579-.1336-.0971-.1032-.0972L6.973 9.8356l-2.55-1.6879-1.3356-.9714-.7225-.4918-.3643-.4614-.1578-1.0078.6557-.7225.8803.0607.2246.0607.8925.686 1.9064 1.4754 2.4893 1.8336.3643.3035.1457-.1032.0182-.0728-.164-.2733-1.3539-2.4467-1.445-2.4893-.6435-1.032-.17-.6194c-.0607-.255-.1032-.4674-.1032-.7285L6.287.1335 6.6997 0l.9957.1336.419.3642.6192 1.4147 1.0018 2.2282 1.5543 3.0296.4553.8985.2429.8318.091.255h.1579v-.1457l.1275-1.706.2368-2.0947.2307-2.6957.0789-.7589.3764-.9107.7468-.4918.5828.2793.4797.686-.0668.4433-.2853 1.8517-.5586 2.9021-.3643 1.9429h.2125l.2429-.2429.9835-1.3053 1.6514-2.0643.7286-.8196.85-.9046.5464-.4311h1.0321l.759 1.1293-.34 1.1657-1.0625 1.3478-.8804 1.1414-1.2628 1.7-.7893 1.36.0729.1093.1882-.0183 2.8535-.607 1.5421-.2794 1.8396-.3157.8318.3886.091.3946-.3278.8075-1.967.4857-2.3072.4614-3.4364.8136-.0425.0304.0486.0607 1.5482.1457.6618.0364h1.621l3.0175.2247.7892.522.4736.6376-.079.4857-1.2142.6193-1.6393-.3886-3.825-.9107-1.3113-.3279h-.1822v.1093l1.0929 1.0686 2.0035 1.8092 2.5075 2.3314.1275.5768-.3218.4554-.34-.0486-2.2039-1.6575-.85-.7468-1.9246-1.621h-.1275v.17l.4432.6496 2.3436 3.5214.1214 1.0807-.17.3521-.6071.2125-.6679-.1214-1.3721-1.9246L14.38 17.959l-1.1414-1.9428-.1397.079-.674 7.2552-.3156.3703-.7286.2793-.6071-.4614-.3218-.7468.3218-1.4753.3886-1.9246.3157-1.53.2853-1.9004.17-.6314-.0121-.0425-.1397.0182-1.4328 1.9672-2.1796 2.9446-1.7243 1.8456-.4128.164-.7164-.3704.0667-.6618.4008-.5889 2.386-3.0357 1.4389-1.882.929-1.0868-.0062-.1579h-.0546l-6.3385 4.1164-1.1293.1457-.4857-.4554.0608-.7467.2307-.2429 1.9064-1.3114Z" })] },
  codex: { color: "currentColor", parts: [fill("path", { d: "M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108 6.0462 6.0462 0 0 0-6.5098-2.9A6.0651 6.0651 0 0 0 4.9807 4.1818a5.9847 5.9847 0 0 0-3.9977 2.9 6.0462 6.0462 0 0 0 .7427 7.0966 5.98 5.98 0 0 0 .511 4.9107 6.051 6.051 0 0 0 6.5146 2.9001A5.9847 5.9847 0 0 0 13.2599 24a6.0557 6.0557 0 0 0 5.7718-4.2058 5.9894 5.9894 0 0 0 3.9977-2.9001 6.0557 6.0557 0 0 0-.7475-7.0729zm-9.022 12.6081a4.4755 4.4755 0 0 1-2.8764-1.0408l.1419-.0804 4.7783-2.7582a.7948.7948 0 0 0 .3927-.6813v-6.7369l2.02 1.1686a.071.071 0 0 1 .038.052v5.5826a4.504 4.504 0 0 1-4.4945 4.4944zm-9.6607-4.1254a4.4708 4.4708 0 0 1-.5346-3.0137l.142.0852 4.783 2.7582a.7712.7712 0 0 0 .7806 0l5.8428-3.3685v2.3324a.0804.0804 0 0 1-.0332.0615L9.74 19.9502a4.4992 4.4992 0 0 1-6.1408-1.6464zM2.3408 7.8956a4.485 4.485 0 0 1 2.3655-1.9728V11.6a.7664.7664 0 0 0 .3879.6765l5.8144 3.3543-2.0201 1.1685a.0757.0757 0 0 1-.071 0l-4.8303-2.7865A4.504 4.504 0 0 1 2.3408 7.872zm16.5963 3.8558L13.1038 8.364 15.1192 7.2a.0757.0757 0 0 1 .071 0l4.8303 2.7913a4.4944 4.4944 0 0 1-.6765 8.1042v-5.6772a.79.79 0 0 0-.407-.667zm2.0107-3.0231l-.142-.0852-4.7735-2.7818a.7759.7759 0 0 0-.7854 0L9.409 9.2297V6.8974a.0662.0662 0 0 1 .0284-.0615l4.8303-2.7866a4.4992 4.4992 0 0 1 6.6802 4.66zM8.3065 12.863l-2.02-1.1638a.0804.0804 0 0 1-.038-.0567V6.0742a4.4992 4.4992 0 0 1 7.3757-3.4537l-.142.0805L8.704 5.459a.7948.7948 0 0 0-.3927.6813zm1.0976-2.3654l2.602-1.4998 2.6069 1.4998v2.9994l-2.5974 1.4997-2.6067-1.4997Z" })] },
  gemini: { color: "oklch(66% 0.13 290)", parts: [fill("path", { d: "M11.04 19.32Q12 21.51 12 24q0-2.49.93-4.68.96-2.19 2.58-3.81t3.81-2.55Q21.51 12 24 12q-2.49 0-4.68-.93a12.3 12.3 0 0 1-3.81-2.58 12.3 12.3 0 0 1-2.58-3.81Q12 2.49 12 0q0 2.49-.96 4.68-.93 2.19-2.55 3.81a12.3 12.3 0 0 1-3.81 2.58Q2.49 12 0 12q2.49 0 4.68.96 2.19.93 3.81 2.55t2.55 3.81" })] },
  ollama: { color: "currentColor", parts: [fill("path", { d: "M16.361 10.26a.894.894 0 0 0-.558.47l-.072.148.001.207c0 .193.004.217.059.353.076.193.152.312.291.448.24.238.51.3.872.205a.86.86 0 0 0 .517-.436.752.752 0 0 0 .08-.498c-.064-.453-.33-.782-.724-.897a1.06 1.06 0 0 0-.466 0zm-9.203.005c-.305.096-.533.32-.65.639a1.187 1.187 0 0 0-.06.52c.057.309.31.59.598.667.362.095.632.033.872-.205.14-.136.215-.255.291-.448.055-.136.059-.16.059-.353l.001-.207-.072-.148a.894.894 0 0 0-.565-.472 1.02 1.02 0 0 0-.474.007Zm4.184 2c-.131.071-.223.25-.195.383.031.143.157.288.353.407.105.063.112.072.117.136.004.038-.01.146-.029.243-.02.094-.036.194-.036.222.002.074.07.195.143.253.064.052.076.054.255.059.164.005.198.001.264-.03.169-.082.212-.234.15-.525-.052-.243-.042-.28.087-.355.137-.08.281-.219.324-.314a.365.365 0 0 0-.175-.48.394.394 0 0 0-.181-.033c-.126 0-.207.03-.355.124l-.085.053-.053-.032c-.219-.13-.259-.145-.391-.143a.396.396 0 0 0-.193.032zm.39-2.195c-.373.036-.475.05-.654.086-.291.06-.68.195-.951.328-.94.46-1.589 1.226-1.787 2.114-.04.176-.045.234-.045.53 0 .294.005.357.043.524.264 1.16 1.332 2.017 2.714 2.173.3.033 1.596.033 1.896 0 1.11-.125 2.064-.727 2.493-1.571.114-.226.169-.372.22-.602.039-.167.044-.23.044-.523 0-.297-.005-.355-.045-.531-.288-1.29-1.539-2.304-3.072-2.497a6.873 6.873 0 0 0-.855-.031zm.645.937a3.283 3.283 0 0 1 1.44.514c.223.148.537.458.671.662.166.251.26.508.303.82.02.143.01.251-.043.482-.08.345-.332.705-.672.957a3.115 3.115 0 0 1-.689.348c-.382.122-.632.144-1.525.138-.582-.006-.686-.01-.853-.042-.57-.107-1.022-.334-1.35-.68-.264-.28-.385-.535-.45-.946-.03-.192.025-.509.137-.776.136-.326.488-.73.836-.963.403-.269.934-.46 1.422-.512.187-.02.586-.02.773-.002zm-5.503-11a1.653 1.653 0 0 0-.683.298C5.617.74 5.173 1.666 4.985 2.819c-.07.436-.119 1.04-.119 1.503 0 .544.064 1.24.155 1.721.02.107.031.202.023.208a8.12 8.12 0 0 1-.187.152 5.324 5.324 0 0 0-.949 1.02 5.49 5.49 0 0 0-.94 2.339 6.625 6.625 0 0 0-.023 1.357c.091.78.325 1.438.727 2.04l.13.195-.037.064c-.269.452-.498 1.105-.605 1.732-.084.496-.095.629-.095 1.294 0 .67.009.803.088 1.266.095.555.288 1.143.503 1.534.071.128.243.393.264.407.007.003-.014.067-.046.141a7.405 7.405 0 0 0-.548 1.873c-.062.417-.071.552-.071.991 0 .56.031.832.148 1.279L3.42 24h1.478l-.05-.091c-.297-.552-.325-1.575-.068-2.597.117-.472.25-.819.498-1.296l.148-.29v-.177c0-.165-.003-.184-.057-.293a.915.915 0 0 0-.194-.25 1.74 1.74 0 0 1-.385-.543c-.424-.92-.506-2.286-.208-3.451.124-.486.329-.918.544-1.154a.787.787 0 0 0 .223-.531c0-.195-.07-.355-.224-.522a3.136 3.136 0 0 1-.817-1.729c-.14-.96.114-2.005.69-2.834.563-.814 1.353-1.336 2.237-1.475.199-.033.57-.028.776.01.226.04.367.028.512-.041.179-.085.268-.19.374-.431.093-.215.165-.333.36-.576.234-.29.46-.489.822-.729.413-.27.884-.467 1.352-.561.17-.035.25-.04.569-.04.319 0 .398.005.569.04a4.07 4.07 0 0 1 1.914.997c.117.109.398.457.488.602.034.057.095.177.132.267.105.241.195.346.374.43.14.068.286.082.503.045.343-.058.607-.053.943.016 1.144.23 2.14 1.173 2.581 2.437.385 1.108.276 2.267-.296 3.153-.097.15-.193.27-.333.419-.301.322-.301.722-.001 1.053.493.539.801 1.866.708 3.036-.062.772-.26 1.463-.533 1.854a2.096 2.096 0 0 1-.224.258.916.916 0 0 0-.194.25c-.054.109-.057.128-.057.293v.178l.148.29c.248.476.38.823.498 1.295.253 1.008.231 2.01-.059 2.581a.845.845 0 0 0-.044.098c0 .006.329.009.732.009h.73l.02-.074.036-.134c.019-.076.057-.3.088-.516.029-.217.029-1.016 0-1.258-.11-.875-.295-1.57-.597-2.226-.032-.074-.053-.138-.046-.141.008-.005.057-.074.108-.152.376-.569.607-1.284.724-2.228.031-.26.031-1.378 0-1.628-.083-.645-.182-1.082-.348-1.525a6.083 6.083 0 0 0-.329-.7l-.038-.064.131-.194c.402-.604.636-1.262.727-2.04a6.625 6.625 0 0 0-.024-1.358 5.512 5.512 0 0 0-.939-2.339 5.325 5.325 0 0 0-.95-1.02 8.097 8.097 0 0 1-.186-.152.692.692 0 0 1 .023-.208c.208-1.087.201-2.443-.017-3.503-.19-.924-.535-1.658-.98-2.082-.354-.338-.716-.482-1.15-.455-.996.059-1.8 1.205-2.116 3.01a6.805 6.805 0 0 0-.097.726c0 .036-.007.066-.015.066a.96.96 0 0 1-.149-.078A4.857 4.857 0 0 0 12 3.03c-.832 0-1.687.243-2.456.698a.958.958 0 0 1-.148.078c-.008 0-.015-.03-.015-.066a6.71 6.71 0 0 0-.097-.725C8.997 1.392 8.337.319 7.46.048a2.096 2.096 0 0 0-.585-.041Zm.293 1.402c.248.197.523.759.682 1.388.03.113.06.244.069.292.007.047.026.152.041.233.067.365.098.76.102 1.24l.002.475-.12.175-.118.178h-.278c-.324 0-.646.041-.954.124l-.238.06c-.033.007-.038-.003-.057-.144a8.438 8.438 0 0 1 .016-2.323c.124-.788.413-1.501.696-1.711.067-.05.079-.049.157.013zm9.825-.012c.17.126.358.46.498.888.28.854.36 2.028.212 3.145-.019.14-.024.151-.057.144l-.238-.06a3.693 3.693 0 0 0-.954-.124h-.278l-.119-.178-.119-.175.002-.474c.004-.669.066-1.19.214-1.772.157-.623.434-1.185.68-1.382.078-.062.09-.063.159-.012z" })] },
  open_ai: { color: "currentColor", parts: [["path", { d: "M9 2.5V7M15 2.5V7M6.5 7H17.5V11A5.5 5.5 0 0 1 6.5 11Z M12 16.5V21.5", fill: "none", stroke: "currentColor", "stroke-width": 1.8, "stroke-linecap": "round", "stroke-linejoin": "round" }]] },
  opencode: { color: "currentColor", parts: [fill("path", { d: "M22 24H2V0h20zM17 4.8H7v14.4h10z" })] },
  cursor: { color: "currentColor", parts: [fill("path", { d: "M11.503.131 1.891 5.678a.84.84 0 0 0-.42.726v11.188c0 .3.162.575.42.724l9.609 5.55a1 1 0 0 0 .998 0l9.61-5.55a.84.84 0 0 0 .42-.724V6.404a.84.84 0 0 0-.42-.726L12.497.131a1.01 1.01 0 0 0-.996 0M2.657 6.338h18.55c.263 0 .43.287.297.515L12.23 22.918c-.062.107-.229.064-.229-.06V12.335a.59.59 0 0 0-.295-.51l-9.11-5.257c-.109-.063-.064-.23.061-.23" })] },
  grok: { color: "currentColor", parts: [["path", { d: "M18.5 7.2A7.5 7.5 0 1 0 19.5 12.5H12.5", fill: "none", stroke: "currentColor", "stroke-width": 2.4, "stroke-linecap": "round", "stroke-linejoin": "round" }]] },
  cline: { color: "currentColor", parts: [fill("path", { d: "m23.365 13.556-1.442-2.895V8.994c0-2.764-2.218-5.002-4.954-5.002h-2.464c.178-.367.276-.779.276-1.213A2.77 2.77 0 0 0 12.018 0a2.77 2.77 0 0 0-2.763 2.779c0 .434.098.846.276 1.213H7.067c-2.736 0-4.954 2.238-4.954 5.002v1.667L.64 13.549c-.149.29-.149.636 0 .927l1.472 2.855v1.667C2.113 21.762 4.33 24 7.067 24h9.902c2.736 0 4.954-2.238 4.954-5.002V17.33l1.44-2.865c.143-.286.143-.622.002-.91m-12.854 2.36a2.27 2.27 0 0 1-2.261 2.273 2.27 2.27 0 0 1-2.261-2.273v-4.042A2.27 2.27 0 0 1 8.249 9.6a2.267 2.267 0 0 1 2.262 2.274zm7.285 0a2.27 2.27 0 0 1-2.26 2.273 2.27 2.27 0 0 1-2.262-2.273v-4.042A2.267 2.267 0 0 1 15.535 9.6a2.267 2.267 0 0 1 2.261 2.274z" })] },
  hermes: { color: "currentColor", parts: [["path", { d: "M6.5 4.5V19.5M17.5 4.5V19.5M6.5 12H17.5", fill: "none", stroke: "currentColor", "stroke-width": 2.4, "stroke-linecap": "round", "stroke-linejoin": "round" }]] },
  custom: { color: "currentColor", parts: [["path", { d: "M4 6.5L9.5 12L4 17.5M12.5 18H20", fill: "none", stroke: "currentColor", "stroke-width": 2, "stroke-linecap": "round", "stroke-linejoin": "round" }]] },
};
const PROVIDER_LABELS = {
  claude_code: "Claude Code", codex: "Codex", gemini: "Gemini", opencode: "OpenCode", cursor: "Cursor", grok: "Grok", cline: "Cline", hermes: "Hermes",
  ollama: "Ollama", open_ai: "OpenAI API", custom: mark("Custom"),
};
// A provider's name as shown: the brands as they are, "Custom" in the reader's language.
const providerLabel = (kind) => tr(PROVIDER_LABELS[kind]);
// Agent programs: they have a default model and list their models. Some let you set the effort.
const PROGRAMS = ["claude_code", "codex", "gemini", "opencode", "cursor", "grok", "cline", "hermes"];
const HAS_EFFORT = ["claude_code", "codex", "gemini", "grok"];
const logo = (kind, size) => (LOGOS[kind] ? svg(24, LOGOS[kind].parts, size, LOGOS[kind].color) : null);

// Apps' marks in the Marketplace, by the app's id in assets/catalog.json: Simple Icons 16.36.0
// paths (CC0), and Playwright's own logo from playwright.dev (CC BY 4.0) in its colours. Context7
// is Upstash's, and the reference servers carry the MCP mark. Git and Linear keep their brand
// colour, which reads on light and dark; the rest take the text colour, as provider marks do.
// An app with no mark keeps its letter. They are their owners' trademarks.
const APP_LOGOS = {
  github: { view: 24, color: "currentColor", parts: [fill("path", { d: "M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12" })] },
  git: { view: 24, color: "#F03C2E", parts: [fill("path", { d: "M13.09 23.549a1.54 1.54 0 0 1-2.18 0L.451 13.089a1.54 1.54 0 0 1 0-2.179l7.191-7.19 2.733 2.733a1.85 1.85 0 0 0 .964 2.326v6.66a1.849 1.849 0 1 0 1.54 0V8.957l2.508 2.508a1.85 1.85 0 1 0 1.09-1.09l-2.634-2.634a1.85 1.85 0 0 0-2.378-2.377L8.73 2.63 10.91.451a1.54 1.54 0 0 1 2.179 0l10.459 10.46a1.54 1.54 0 0 1 0 2.179z" })] },
  linear: { view: 24, color: "#5E6AD2", parts: [fill("path", { d: "M2.886 4.18A11.982 11.982 0 0 1 11.99 0C18.624 0 24 5.376 24 12.009c0 3.64-1.62 6.903-4.18 9.105L2.887 4.18ZM1.817 5.626l16.556 16.556c-.524.33-1.075.62-1.65.866L.951 7.277c.247-.575.537-1.126.866-1.65ZM.322 9.163l14.515 14.515c-.71.172-1.443.282-2.195.322L0 11.358a12 12 0 0 1 .322-2.195Zm-.17 4.862 9.823 9.824a12.02 12.02 0 0 1-9.824-9.824Z" })] },
  sentry: { view: 24, color: "currentColor", parts: [fill("path", { d: "M13.91 2.505c-.873-1.448-2.972-1.448-3.844 0L6.904 7.92a15.478 15.478 0 0 1 8.53 12.811h-2.221A13.301 13.301 0 0 0 5.784 9.814l-2.926 5.06a7.65 7.65 0 0 1 4.435 5.848H2.194a.365.365 0 0 1-.298-.534l1.413-2.402a5.16 5.16 0 0 0-1.614-.913L.296 19.275a2.182 2.182 0 0 0 .812 2.999 2.24 2.24 0 0 0 1.086.288h6.983a9.322 9.322 0 0 0-3.845-8.318l1.11-1.922a11.47 11.47 0 0 1 4.95 10.24h5.915a17.242 17.242 0 0 0-7.885-15.28l2.244-3.845a.37.37 0 0 1 .504-.13c.255.14 9.75 16.708 9.928 16.9a.365.365 0 0 1-.327.543h-2.287c.029.612.029 1.223 0 1.831h2.297a2.206 2.206 0 0 0 1.922-3.31z" })] },
  sqlite: { view: 24, color: "currentColor", parts: [fill("path", { d: "M21.678.521c-1.032-.92-2.28-.55-3.513.544a8.71 8.71 0 0 0-.547.535c-2.109 2.237-4.066 6.38-4.674 9.544.237.48.422 1.093.544 1.561a13.044 13.044 0 0 1 .164.703s-.019-.071-.096-.296l-.05-.146a1.689 1.689 0 0 0-.033-.08c-.138-.32-.518-.995-.686-1.289-.143.423-.27.818-.376 1.176.484.884.778 2.4.778 2.4s-.025-.099-.147-.442c-.107-.303-.644-1.244-.772-1.464-.217.804-.304 1.346-.226 1.478.152.256.296.698.422 1.186.286 1.1.485 2.44.485 2.44l.017.224a22.41 22.41 0 0 0 .056 2.748c.095 1.146.273 2.13.5 2.657l.155-.084c-.334-1.038-.47-2.399-.41-3.967.09-2.398.642-5.29 1.661-8.304 1.723-4.55 4.113-8.201 6.3-9.945-1.993 1.8-4.692 7.63-5.5 9.788-.904 2.416-1.545 4.684-1.931 6.857.666-2.037 2.821-2.912 2.821-2.912s1.057-1.304 2.292-3.166c-.74.169-1.955.458-2.362.629-.6.251-.762.337-.762.337s1.945-1.184 3.613-1.72C21.695 7.9 24.195 2.767 21.678.521m-18.573.543A1.842 1.842 0 0 0 1.27 2.9v16.608a1.84 1.84 0 0 0 1.835 1.834h9.418a22.953 22.953 0 0 1-.052-2.707c-.006-.062-.011-.141-.016-.2a27.01 27.01 0 0 0-.473-2.378c-.121-.47-.275-.898-.369-1.057-.116-.197-.098-.31-.097-.432 0-.12.015-.245.037-.386a9.98 9.98 0 0 1 .234-1.045l.217-.028c-.017-.035-.014-.065-.031-.097l-.041-.381a32.8 32.8 0 0 1 .382-1.194l.2-.019c-.008-.016-.01-.038-.018-.053l-.043-.316c.63-3.28 2.587-7.443 4.8-9.791.066-.069.133-.128.198-.194Z" })] },
  upstash: { view: 24, color: "currentColor", parts: [fill("path", { d: "M13.8027 0C11.193 0 8.583.9952 6.5918 2.9863c-3.9823 3.9823-3.9823 10.4396 0 14.4219 1.9911 1.9911 5.2198 1.9911 7.211 0 1.991-1.9911 1.991-5.2198 0-7.211L12 12c.9956.9956.9956 2.6098 0 3.6055-.9956.9955-2.6099.9955-3.6055 0-2.9866-2.9868-2.9866-7.8297 0-10.8164 2.9868-2.9868 7.8297-2.9868 10.8164 0l1.8028-1.8028C19.0225.9952 16.4125 0 13.8027 0zM12 12c-.9956-.9956-.9956-2.6098 0-3.6055.9956-.9955 2.6098-.9955 3.6055 0 2.9867 2.9868 2.9867 7.8297 0 10.8164-2.9867 2.9868-7.8297 2.9868-10.8164 0l-1.8028 1.8028c3.9823 3.9822 10.4396 3.9822 14.4219 0 3.9823-3.9824 3.9823-10.4396 0-14.4219-.9956-.9956-2.3006-1.4922-3.6055-1.4922-1.3048 0-2.6099.4966-3.6054 1.4922-1.9912 1.9912-1.9912 5.2198 0 7.211z" })] },
  mcp: { view: 24, color: "currentColor", parts: [fill("path", { d: "M13.85 0a4.16 4.16 0 0 0-2.95 1.217L1.456 10.66a.835.835 0 0 0 0 1.18.835.835 0 0 0 1.18 0l9.442-9.442a2.49 2.49 0 0 1 3.541 0 2.49 2.49 0 0 1 0 3.541L8.59 12.97l-.1.1a.835.835 0 0 0 0 1.18.835.835 0 0 0 1.18 0l.1-.098 7.03-7.034a2.49 2.49 0 0 1 3.542 0l.049.05a2.49 2.49 0 0 1 0 3.54l-8.54 8.54a1.96 1.96 0 0 0 0 2.755l1.753 1.753a.835.835 0 0 0 1.18 0 .835.835 0 0 0 0-1.18l-1.753-1.753a.266.266 0 0 1 0-.394l8.54-8.54a4.185 4.185 0 0 0 0-5.9l-.05-.05a4.16 4.16 0 0 0-2.95-1.218c-.2 0-.401.02-.6.048a4.17 4.17 0 0 0-1.17-3.552A4.16 4.16 0 0 0 13.85 0m0 3.333a.84.84 0 0 0-.59.245L6.275 10.56a4.186 4.186 0 0 0 0 5.902 4.186 4.186 0 0 0 5.902 0L19.16 9.48a.835.835 0 0 0 0-1.18.835.835 0 0 0-1.18 0l-6.985 6.984a2.49 2.49 0 0 1-3.54 0 2.49 2.49 0 0 1 0-3.54l6.983-6.985a.835.835 0 0 0 0-1.18.84.84 0 0 0-.59-.245" })] },
  playwright: { view: "20 32 352 352", color: "currentColor", parts: [["path", { d: "M136.444 221.556C123.558 225.213 115.104 231.625 109.535 238.032C114.869 233.364 122.014 229.08 131.652 226.348C141.51 223.554 149.92 223.574 156.869 224.915V219.481C150.941 218.939 144.145 219.371 136.444 221.556ZM108.946 175.876L61.0895 188.484C61.0895 188.484 61.9617 189.716 63.5767 191.36L104.153 180.668C104.153 180.668 103.578 188.077 98.5847 194.705C108.03 187.559 108.946 175.876 108.946 175.876ZM149.005 288.347C81.6582 306.486 46.0272 228.438 35.2396 187.928C30.2556 169.229 28.0799 155.067 27.5 145.928C27.4377 144.979 27.4665 144.179 27.5336 143.446C24.04 143.657 22.3674 145.473 22.7077 150.721C23.2876 159.855 25.4633 174.016 30.4473 192.721C41.2301 233.225 76.8659 311.273 144.213 293.134C158.872 289.185 169.885 281.992 178.152 272.81C170.532 279.692 160.995 285.112 149.005 288.347ZM161.661 128.11V132.903H188.077C187.535 131.206 186.989 129.677 186.447 128.11H161.661Z", fill: "#2D4552" }], ["path", { d: "M193.981 167.584C205.861 170.958 212.144 179.287 215.465 186.658L228.711 190.42C228.711 190.42 226.904 164.623 203.57 157.995C181.741 151.793 168.308 170.124 166.674 172.496C173.024 167.972 182.297 164.268 193.981 167.584ZM299.422 186.777C277.573 180.547 264.145 198.916 262.535 201.255C268.89 196.736 278.158 193.031 289.837 196.362C301.698 199.741 307.976 208.06 311.307 215.436L324.572 219.212C324.572 219.212 322.736 193.41 299.422 186.777ZM286.262 254.795L176.072 223.99C176.072 223.99 177.265 230.038 181.842 237.869L274.617 263.805C282.255 259.386 286.262 254.795 286.262 254.795ZM209.867 321.102C122.618 297.71 133.166 186.543 147.284 133.865C153.097 112.156 159.073 96.0203 164.029 85.204C161.072 84.5953 158.623 86.1529 156.203 91.0746C150.941 101.747 144.212 119.124 137.7 143.45C123.586 196.127 113.038 307.29 200.283 330.682C241.406 341.699 273.442 324.955 297.323 298.659C274.655 319.19 245.714 330.701 209.867 321.102Z", fill: "#2D4552" }], ["path", { d: "M161.661 262.296V239.863L99.3324 257.537C99.3324 257.537 103.938 230.777 136.444 221.556C146.302 218.762 154.713 218.781 161.661 220.123V128.11H192.869C189.471 117.61 186.184 109.526 183.423 103.909C178.856 94.612 174.174 100.775 163.545 109.665C156.059 115.919 137.139 129.261 108.668 136.933C80.1966 144.61 57.179 142.574 47.5752 140.911C33.9601 138.562 26.8387 135.572 27.5049 145.928C28.0847 155.062 30.2605 169.224 35.2445 187.928C46.0272 228.433 81.663 306.481 149.01 288.342C166.602 283.602 179.019 274.233 187.626 262.291H161.661V262.296ZM61.0848 188.484L108.946 175.876C108.946 175.876 107.551 194.288 89.6087 199.018C71.6614 203.743 61.0848 188.484 61.0848 188.484Z", fill: "#E2574C" }], ["path", { d: "M341.786 129.174C329.345 131.355 299.498 134.072 262.612 124.185C225.716 114.304 201.236 97.0224 191.537 88.8994C177.788 77.3834 171.74 69.3802 165.788 81.4857C160.526 92.163 153.797 109.54 147.284 133.866C133.171 186.543 122.623 297.706 209.867 321.098C297.093 344.47 343.53 242.92 357.644 190.238C364.157 165.917 367.013 147.5 367.799 135.625C368.695 122.173 359.455 126.078 341.786 129.174ZM166.497 172.756C166.497 172.756 180.246 151.372 203.565 158C226.899 164.628 228.706 190.425 228.706 190.425L166.497 172.756ZM223.42 268.713C182.403 256.698 176.077 223.99 176.077 223.99L286.262 254.796C286.262 254.791 264.021 280.578 223.42 268.713ZM262.377 201.495C262.377 201.495 276.107 180.126 299.422 186.773C322.736 193.411 324.572 219.208 324.572 219.208L262.377 201.495Z", fill: "#2EAD33" }], ["path", { d: "M139.88 246.04L99.3324 257.532C99.3324 257.532 103.737 232.44 133.607 222.496L110.647 136.33L108.663 136.933C80.1918 144.611 57.1742 142.574 47.5704 140.911C33.9554 138.563 26.834 135.572 27.5001 145.929C28.08 155.063 30.2557 169.224 35.2397 187.929C46.0225 228.433 81.6583 306.481 149.005 288.342L150.989 287.719L139.88 246.04ZM61.0848 188.485L108.946 175.876C108.946 175.876 107.551 194.288 89.6087 199.018C71.6615 203.743 61.0848 188.485 61.0848 188.485Z", fill: "#D65348" }], ["path", { d: "M225.27 269.163L223.415 268.712C182.398 256.698 176.072 223.99 176.072 223.99L232.89 239.872L262.971 124.281L262.607 124.185C225.711 114.304 201.232 97.0224 191.532 88.8994C177.783 77.3834 171.735 69.3802 165.783 81.4857C160.526 92.163 153.797 109.54 147.284 133.866C133.171 186.543 122.623 297.706 209.867 321.097L211.655 321.5L225.27 269.163ZM166.497 172.756C166.497 172.756 180.246 151.372 203.565 158C226.899 164.628 228.706 190.425 228.706 190.425L166.497 172.756Z", fill: "#1D8D22" }], ["path", { d: "M141.946 245.451L131.072 248.537C133.641 263.019 138.169 276.917 145.276 289.195C146.513 288.922 147.74 288.687 149 288.342C152.302 287.451 155.364 286.348 158.312 285.145C150.371 273.361 145.118 259.789 141.946 245.451ZM137.7 143.451C132.112 164.307 127.113 194.326 128.489 224.436C130.952 223.367 133.554 222.371 136.444 221.551L138.457 221.101C136.003 188.939 141.308 156.165 147.284 133.866C148.799 128.225 150.318 122.978 151.832 118.085C149.393 119.637 146.767 121.228 143.776 122.867C141.759 129.093 139.722 135.898 137.7 143.451Z", fill: "#C04B41" }]] },
};
const APP_MARKS = {
  github: "github", git: "git", linear: "linear", sentry: "sentry", sqlite: "sqlite", context7: "upstash", playwright: "playwright",
  filesystem: "mcp", fetch: "mcp", memory: "mcp", "sequential-thinking": "mcp", time: "mcp",
};
const appLogo = (id, size) => { const m = APP_LOGOS[APP_MARKS[id]]; return m ? svg(m.view, m.parts, size, m.color) : null; };

// Times in this browser's time zone.
// Keys as this computer names them: "⌘" reads "Ctrl+" off macOS.
const MAC = /Mac|iPhone|iPad/.test(navigator.platform);
const keyLabel = (k) => (MAC ? k : k.replace(/⌘/g, "Ctrl+").replace(/⇧/g, "Shift+").replace(/⌥/g, "Alt+"));
const clock = (at) => new Date(at).toLocaleTimeString(dateLocale(), { hour: "2-digit", minute: "2-digit" });
const sameDay = (a, b) => new Date(a).toDateString() === new Date(b).toDateString();
function dayLabel(at) {
  const now = Date.now();
  if (sameDay(at, now)) return tr("Today");
  if (sameDay(at, now - 86400000)) return tr("Yesterday");
  return new Date(at).toLocaleDateString(dateLocale(), { weekday: "short", day: "numeric", month: "short" });
}
const short = (at) => (sameDay(at, Date.now()) ? clock(at) : dayLabel(at));

function render() {
  const data = state.data;
  // A field that outlives the redraw (a secret's value, the vault's editor) keeps the focus and
  // the caret it had, unless the redraw put the focus somewhere on purpose.
  const held = document.activeElement !== document.body ? document.activeElement : null;
  const caret = held && typeof held.selectionStart === "number" ? [held.selectionStart, held.selectionEnd] : null;
  drawPage(data);
  if (held && held.isConnected && (document.activeElement === document.body || document.activeElement == null)) {
    held.focus({ preventScroll: true });
    if (caret) held.setSelectionRange(...caret);
  }
  sweepSecrets();
  if (accountForm && !accountForm.node.isConnected) accountForm = null;
}
function drawPage(data) {
  settleApprovals();
  const unread = data.channels.reduce((sum, c) => sum + (c.unread || 0), 0);
  document.title = unread ? `(${unread}) Rtveli` : "Rtveli";
  for (const node of document.querySelectorAll(".owner-only")) node.hidden = !isOwner();
  $("stop-all").hidden = !isOwner() || !data.busy;
  $("workspace-menu").title = trf("{name} on {host}", { name: data.me.name, host: location.host });
  $("workspace-menu").setAttribute("aria-label", location.host);
  renderRail(data);
  renderSidebar(data);
  renderPanes(data);
  // A page (Settings, an agent's Changes) takes the conversation's place.
  for (const id of ["chat-head", "scroller", "chat-foot"]) $(id).hidden = Boolean(state.page);
  $("page").hidden = !state.page;
  $("page").classList.toggle("canvas-page", state.page === "workflow");
  if (state.page !== "workflow") flowCanvas.leave();
  if (state.page === "settings") renderSettings(data);
  else if (state.page === "changes") renderChanges(data);
  else if (state.page === "workflow") renderWorkflow(data);
  else if (state.page === "board") renderBoard(data);
  else if (state.page === "market") renderMarket(data);
  else if (state.page === "usage") renderUsage();
  else renderChannel(data, state.view);
}

// Lucide icons (icons.js), drawn in the current colour with the shared stroke.
function icon(name, size = 18) {
  const parts = (ICONS[name] || []).map(([tag, attrs]) => [tag, { fill: "none", stroke: "currentColor", "stroke-width": ICON_STROKE, "stroke-linecap": "round", "stroke-linejoin": "round", ...attrs }]);
  return svg(24, parts, size, "currentColor");
}
// Buttons that name their icon in the page get it drawn once.
for (const node of document.querySelectorAll("[data-icon]")) node.replaceChildren(icon(node.dataset.icon, node.classList.contains("send") ? 16 : 18));

// The rail: sections, the providers agents run on (ringed by how they're doing, with how much of
// each plan is used), and settings.
const RAIL_ICONS = { chats: "message-square", tasks: "square-kanban", workflows: "workflow", settings: "settings" };
const SECTION_TITLES = { chats: mark("Chats"), tasks: mark("Tasks"), workflows: mark("Workflows") };

function attention(data, section) {
  if (section === "tasks") {
    const tasks = data.tasks || [];
    return tasks.some((t) => t.status === "review") ? "warn" : tasks.some((t) => t.status === "doing") ? "info" : null;
  }
  if (section === "chats") return data.channels.some((c) => c.asking) ? "warn" : data.busy ? "info" : null;
  const running = data.workflows.filter((w) => w.run);
  return running.some((w) => awaitsApproval(w.run)) ? "warn" : running.length ? "info" : null;
}

function renderRail(data) {
  for (const section of Object.keys(SECTION_TITLES)) {
    const button = $(`rail-${section}`);
    const dot = attention(data, section);
    const unread = section === "chats" ? data.channels.reduce((sum, c) => sum + (c.unread || 0), 0) : 0;
    // Something to answer comes first; then what you haven't read; then work under way.
    const badge = dot === "warn" || (dot && !unread) ? el("span", { class: `rail-dot dot ${dot}` })
      : unread ? count(unread, "rail-count") : null;
    button.replaceChildren(...[icon(RAIL_ICONS[section], 21), badge].filter(Boolean));
    button.title = tr(SECTION_TITLES[section]);
    button.setAttribute("aria-label", tr(SECTION_TITLES[section]));
    button.setAttribute("aria-current", String(!["settings", "market", "usage"].includes(state.page) && state.section === section));
  }
  $("rail-settings").replaceChildren(icon(RAIL_ICONS.settings, 21));
  $("rail-settings").setAttribute("aria-current", String(state.page === "settings"));
  $("rail-usage").replaceChildren(icon("chart-column", 21));
  $("rail-usage").setAttribute("aria-current", String(state.page === "usage"));
  $("rail-market").replaceChildren(icon("store", 21));
  $("rail-market").setAttribute("aria-current", String(state.page === "market"));
  $("rail-help").replaceChildren(icon("circle-help", 21));
  const kinds = Object.keys(PROVIDER_LABELS).filter((kind) => data.agents.some((a) => a.provider?.kind === kind));
  $("rail-providers").replaceChildren(...kinds.map((kind) => {
    const on = data.agents.filter((a) => a.provider?.kind === kind);
    const fallback = on.some((a) => a.on_fallback);
    const working = on.some((a) => busy(a.status));
    const [ring, how] = fallback ? ["warn", tr("its plan ran out; agents moved to their fallback")] : working ? ["info", tr("working")] : ["ok", tr("ready")];
    const usage = planText(kind);
    const title = `${providerLabel(kind)} · ${on.map((a) => a.name).join(", ")} · ${how}${usage ? `\n${trf("Plan used: {usage}", { usage })}` : ""}`;
    const used = planUsed(kind);
    // Inside the ring: how much of the plan is used, where the provider says.
    const arc = used == null ? null : el("span", { class: "usage", style: `--used:${Math.round(used)}%` });
    return withMenu(el("button", { class: "rail-provider", title, onclick: () => openSettings("providers") },
      ...[arc, logo(kind, 16), el("span", { class: `dot corner ${ring}` })].filter(Boolean)), () => providerMenu(kind));
  }));
}

// How much of a provider's plan is used, as its sessions last said: on the account new sessions
// use now. An older server sends one per provider, without accounts.
const planWindowsOf = (kind, account) => (state.data.plan_usage || []).find((u) => u.kind === kind && (u.account ?? null) === (account ?? null))?.windows || [];
// The account new sessions on a provider use: an added one's id, or null for its own sign-in.
const accountInUse = (kind) => (state.data.accounts || []).find((s) => s.account.kind === kind && s.in_use)?.account.id ?? null;
const planWindows = (kind) => (state.data.own_sign_ins ? planWindowsOf(kind, accountInUse(kind))
  : (state.data.plan_usage || []).find((u) => u.kind === kind)?.windows || []);
const planUsed = (kind) => { const w = planWindows(kind); return w.length ? Math.max(...w.map((x) => x.used_percent)) : null; };
const planText = (kind) => planWords(planWindows(kind));
function planWords(windows) {
  return windows.length ? windows.map((w) => {
    const vars = { label: w.label, percent: Math.round(w.used_percent) };
    if (!w.resets_at) return `${vars.label} ${vars.percent}%`;
    const time = new Date(w.resets_at).toLocaleString(dateLocale(), { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
    return trf("{label} {percent}% (until {time})", { ...vars, time });
  }).join(" · ") : null;
}

function showSection(section) {
  state.section = section;
  setPane("left", true);
  state.page = section === "tasks" ? "board" : null;
  $("search").value = "";
  render();
}
function openSettings(tab) {
  state.page = "settings";
  if (typeof tab === "string") state.settingsTab = tab;
  loadTab(settingsTab());
  // Its parts are in the list's place.
  setPane("left", true);
  render();
}
$("settings-back").addEventListener("click", () => { state.page = null; render(); });
for (const section of Object.keys(SECTION_TITLES)) $(`rail-${section}`).addEventListener("click", () => showSection(section));
$("rail-settings").addEventListener("click", () => openSettings());

function previewLine(preview) {
  if (!preview) return "";
  const a = preview.author;
  const who = a.kind === "agent" ? a.name : a.kind === "person" ? (a.id === state.data.me.id ? tr("You") : a.name) : a.kind === "user" ? tr("Someone") : null;
  return who ? `${who}: ${preview.text}` : preview.text;
}

// How many news messages you haven't read, as a pill: "3", or "99+".
const count = (n, cls = "count") => el("span", { class: cls }, n > 99 ? "99+" : String(n));

// What a draft says in its chat's row: its words on one line, else its files, else whom it answers.
const draftWords = (d) => d.text.trim().replace(/\s+/g, " ") || d.attaching.map((a) => a.name).join(", ")
  || (d.replying ? trf("Replying to {name}", { name: d.replying.author }) : "");

// A row of the list. A chat with something written but not sent says so in its preview's place;
// a pinned one has a pin before its time.
function rowButton(current, onclick, face, name, tag, when, line, marker, unread = 0, chat = null, pinned = false) {
  const draft = chat == null ? null : drafts.get(chat);
  const words = draft && [el("strong", { class: "draft" }, tr("Draft:")), " ", draftWords(draft)];
  return el("li", {}, el("button", { class: `row${unread ? " unread" : ""}`, onclick, "aria-current": String(current) },
    face,
    el("div", { class: "lines" },
      el("div", { class: "top" },
        // A screen reader hears that it's pinned with its name; the mark itself says nothing.
        pinned ? [el("span", { class: "name", "aria-hidden": "true" }, name), el("span", { class: "sr-only" }, trf("{name}, pinned", { name }))]
          : el("span", { class: "name" }, name),
        tag ? el("span", { class: "tag" }, tag) : null,
        pinned ? el("span", { class: "pin-mark", "aria-hidden": "true" }, icon("pin", 12)) : null,
        when ? el("span", { class: "when" }, when) : null),
      el("div", { class: "line" }, el("span", {}, words || line), marker ? el("span", { class: `dot ${marker}` }) : null,
        unread ? count(unread) : null))));
}

// Settings' parts, in the list's place while Settings is open.
const SETTINGS_TABS = [
  ["general", mark("General"), "palette"], ["workspace", mark("Workspace"), "server"], ["providers", mark("Providers"), "plug"],
  ["secrets", mark("Secrets"), "key-round"], ["skills", mark("Skills"), "sparkles"], ["memory", mark("Team memory"), "brain"], ["permissions", mark("Permissions"), "shield-check"],
  ["webhooks", mark("Webhooks"), "webhook"], ["activity", mark("Activity"), "history"], ["about", mark("About"), "info"],
];
const settingsTabs = () => SETTINGS_TABS.filter(([id]) => !["secrets", "webhooks", "activity"].includes(id) || isOwner());
// Parts that read from the server when they open; Secrets reads the Marketplace's apps, to say
// which need a secret.
const loadTab = (id) => (id === "activity" ? loadActivity() : id === "secrets" ? loadCatalog() : null);
const settingsTab = () => (settingsTabs().some(([id]) => id === state.settingsTab) ? state.settingsTab : "general");

function renderSidebar(data) {
  const inSettings = state.page === "settings";
  $("settings-back").hidden = !inSettings;
  $("search-box").hidden = inSettings;
  if (inSettings) {
    $("list-title").textContent = tr("Settings");
    $("new-channel").hidden = $("new-agent").hidden = $("new-workflow").hidden = true;
    $("list").replaceChildren(...settingsTabs().map(([id, title, name]) => el("li", {}, el("button", {
      class: "settings-tab", id: `settings-tab-${id}`, "aria-current": String(settingsTab() === id),
      onclick: () => { state.settingsTab = id; loadTab(id); render(); },
    }, icon(name, 16), tr(title)))));
    return;
  }
  const section = state.section || "chats";
  $("list-title").textContent = tr(SECTION_TITLES[section]);
  $("new-channel").hidden = !isOwner() || section !== "chats";
  $("new-agent").hidden = !isOwner() || section !== "chats";
  $("new-workflow").hidden = !isOwner() || section !== "workflows";
  const query = $("search").value.trim().toLowerCase();
  const matches = (...texts) => !query || texts.some((t) => (t || "").toLowerCase().includes(query));
  const empty = (text) => [el("li", { class: "empty-note" }, query ? tr("Nothing matches.") : text)];
  let items = [];
  if (section === "chats") {
    // Pinned chats first, in the order they were pinned, then a line; then channels and agents'
    // direct messages, the latest first, and those with nothing yet last.
    const pins = data.pinned || [];
    const chats = data.channels.filter((c) => c.kind === "group" && matches(c.name, c.topic)).map((c) => ({ id: c.id, at: c.preview?.at ?? -1, order: 0, row: channelRow(c) }))
      .concat(data.agents.filter((a) => matches(a.name)).map((a) => ({ id: a.direct_channel, at: channelOf(a.direct_channel)?.preview?.at ?? -1, order: 1, row: agentRow(a) })));
    const pinned = chats.filter((c) => pins.includes(c.id)).sort((x, y) => pins.indexOf(x.id) - pins.indexOf(y.id));
    const rest = chats.filter((c) => !pins.includes(c.id)).sort((x, y) => (y.at - x.at) || (x.order - y.order));
    items = [...pinned.map((c) => c.row), pinned.length && rest.length ? el("li", { class: "pinned-end", role: "separator", id: "sidebar-pinned-end" }) : null, ...rest.map((c) => c.row)].filter(Boolean);
    if (!items.length) items = empty(tr("No agents yet."));
  } else {
    items = data.workflows.filter((w) => matches(w.name)).flatMap(workflowRow);
    if (!items.length) items = empty(tr("Workflows run steps for agents: by hand, on a schedule, or when something happens on GitHub or calls their webhook."));
  }
  $("list").replaceChildren(...items);
}

function channelRow(c) {
  const members = c.members.slice(0, 2);
  const face = members.length === 0 ? el("span", { class: "tile" }, icon("hash", 16))
    : members.length === 1 ? agentFace(members[0], 32)
    : el("span", { class: "cluster" }, agentFace(members[0], 22), agentFace(members[1], 22));
  const marker = c.asking ? "warn" : busyIn(c).length ? "info" : null;
  return withMenu(rowButton(!state.page && state.channel === c.id, () => openChannel(c.id), face, `# ${c.name}`, null,
    c.preview ? short(c.preview.at) : null, previewLine(c.preview) || c.topic || "", marker, c.unread, c.id, isPinned(c.id)), () => chatMenu(c));
}

// Pins are each person's own: the chats they keep at the top of the list.
const isPinned = (channel) => (state.data?.pinned || []).includes(channel);
const pinChat = (channel, pinned) => run({ command: "pin_chat", channel, pinned });

// The menus a right-click opens, the same as the desktop app's (`ui/context.rs`).
function chatMenu(c) {
  const items = [["message-square", tr("Open"), () => openChannel(c.id)]];
  if (c.unread) items.push(["check", tr("Mark as read"), () => markChatRead(c.id)]);
  items.push(isPinned(c.id) ? ["pin-off", tr("Unpin"), () => pinChat(c.id, false)] : ["pin", tr("Pin"), () => pinChat(c.id, true)]);
  if (isOwner() && c.kind === "group") items.push(["pencil", tr("Edit channel…"), () => channelDialog(c)]);
  items.push(["file", tr("Export chat…"), () => exportChat(c)]);
  return items;
}
async function markChatRead(id) {
  try {
    const view = await api(`/api/channels/${id}`);
    const last = view?.messages?.at(-1)?.id;
    if (last == null) return;
    state.marked[id] = last;
    await run({ command: "mark_read", channel: id, message: last });
  } catch (e) { showError(e.message); }
}
// The session "Compact its context" acts on for an agent, as the desktop's `compact_session`: the
// open thread's when it works there, else the open chat's when it's a member, else its direct
// chat's. Null when there's none.
function compactSession(a) {
  const t = threadOpen() ? threadOf(state.thread) : null;
  const inThread = t?.sessions?.find((s) => s.agent === a.id);
  if (inThread) return { channel: t.channel, thread: t.id, session: inThread };
  const open = !state.page ? channelOf(state.channel) : null;
  const chat = open?.members.includes(a.id) ? open : channelOf(a.direct_channel);
  return chat ? { channel: chat.id, thread: null, session: chat.sessions.find((s) => s.agent === a.id) } : null;
}

function agentMenu(a) {
  const items = [["message-square", tr("Open chat"), () => openChannel(a.direct_channel)],
    ["message-circle-question", tr("Ask on the side…"), () => askAside(a.id)]];
  // Its direct chat is what's pinned, so the words say so.
  if (a.direct_channel != null) {
    items.push(isPinned(a.direct_channel) ? ["pin-off", tr("Unpin chat"), () => pinChat(a.direct_channel, false)] : ["pin", tr("Pin chat"), () => pinChat(a.direct_channel, true)]);
  }
  if (isOwner()) {
    items.push(["pencil", tr("Edit agent…"), () => agentDialog(a)]);
    items.push([null, a.paused ? tr("Resume") : tr("Pause"), () => run({ command: "pause_agent", agent: a.id, paused: !a.paused })]);
    const place = compactSession(a);
    if (place) {
      items.push(["brain", tr("Compact its context"), () => compactAgent(a.id, place.channel, place.thread), "menu-compact", compactHeld(a, place.session, true)]);
    }
  }
  if (a.branch) items.push(["git-branch", tr("Review changes"), () => openChanges(a.id)]);
  return items;
}
function workflowMenu(w) {
  const items = isOwner() ? [["workflow", tr("Run now"), () => run({ command: "run_workflow", workflow: w.id })]] : [];
  items.push(["pencil", isOwner() ? tr("Edit workflow…") : tr("Open"), () => openWorkflow(w.id)]);
  // The server lets owners download it, as everything about making workflows.
  if (isOwner()) items.push(["download", tr("Export…"), () => flowCanvas.exportFile(w), "workflow-menu-export"]);
  return items;
}
const TASK_STATUSES = [["todo", mark("To do")], ["doing", mark("Doing")], ["review", mark("Review")], ["done", mark("Done")]];
function taskMenu(t) {
  const items = [];
  if (t.channel != null) items.push(["message-square", tr("Open chat"), () => openChannel(t.channel)]);
  items.push(["pencil", tr("Edit task…"), () => taskDialog(t)]);
  for (const [status, word] of TASK_STATUSES.filter(([s]) => s !== t.status)) {
    items.push([null, trf("Move to {status}", { status: tr(word) }), () => run({ command: "move_task", task: t.id, status })]);
  }
  return items;
}
function providerMenu(kind) {
  const items = [];
  if (isOwner()) {
    items.push(["shield-check", tr("Check sign-in"), () => run({ command: "check_provider", provider: kind })]);
    items.push(["sparkles", tr("List models"), () => run({ command: "load_models", provider: kind })]);
  }
  items.push(["settings", tr("Provider settings"), () => openSettings("providers")]);
  return items;
}

function agentRow(a) {
  const direct = channelOf(a.direct_channel);
  const compacting = direct?.sessions.some((s) => s.agent === a.id && s.compacting);
  // No program tag here: the chat's header says what it runs on, and the list stays calm.
  return withMenu(rowButton(!state.page && state.channel === a.direct_channel, () => openChannel(a.direct_channel), agentFace(a.id, 32, a.status), a.name, null,
    direct?.preview ? short(direct.preview.at) : null, compacting ? compactingLine() : previewLine(direct?.preview) || a.role || tr("No messages yet"), busy(a.status) ? "info" : null,
    direct?.unread, a.direct_channel, isPinned(a.direct_channel)), () => agentMenu(a));
}

// An isolated agent's branch and what it changed: "rtveli/ada  +12 −3".
function branchPill(branch) {
  const c = branch.changes;
  return el("span", { class: "branch", title: trn(c.files, "{n} file changed since it forked from {base}", "{n} files changed since it forked from {base}", { base: branch.base }) },
    el("code", {}, branch.name),
    c.files ? [el("span", { class: "plus" }, `+${c.insertions}`), el("span", { class: "minus" }, `−${c.deletions}`)] : null);
}

// A run waits on someone when any of its lines does, not only when all of them do.
const awaitsApproval = (r) => r.status === "awaiting_approval" || (r.threads || []).some((t) => t.status === "awaiting_approval");

function workflowRow(w) {
  const asking = w.run && awaitsApproval(w.run);
  // The same words as its Start card; Paused wins, and a GitHub trigger's problem is a warning.
  const problem = w.enabled ? flowCanvas.problemWords(w) : null;
  const status = w.run ? (asking ? tr("Waiting for approval") : w.run.resume_at ? flowCanvas.waitingWords(w.run) : tr("Running")) : !w.enabled ? tr("Paused")
    : problem ?? flowCanvas.startWords(flowCanvas.triggerOf(w));
  const marker = w.run ? (asking ? "warn" : "info") : problem ? "warn" : null;
  const item = withMenu(rowButton(state.page === "workflow" && state.workflow === w.id, () => openWorkflow(w.id), el("span", { class: "tile" }, icon("workflow", 16)), w.name, null, null, status, marker), () => workflowMenu(w));
  const locked = flowOwnersOnly(w);
  return w.run ? [item] : [item, el("li", {}, el("button", { class: "run-now", disabled: Boolean(locked), title: locked ? trf("Only owners may ask {name}.", { name: locked.name }) : null,
    onclick: () => run({ command: "run_workflow", workflow: w.id }) }, tr("Run now")))];
}

// A workflow's page: its canvas, what it does and when, Run now, and its past runs.
function openWorkflow(id) {
  state.workflow = id;
  state.page = "workflow";
  state.runs = { workflow: id, list: null, seen: null, error: null };
  render();
}

// The latest run, as a key: when it changes (a run starts, moves on, ends), the list is read again.
const runKey = (w) => { const r = w.run || w.last_run; return r ? `${r.id}:${r.status}:${r.step}` : ""; };

async function loadRuns(w) {
  const runs = state.runs;
  runs.seen = runKey(w);
  try {
    runs.list = await api(`/api/workflows/${w.id}/runs`);
    runs.error = null;
  } catch (e) {
    runs.error = e.message;
  }
  if (state.page === "workflow" && state.workflow === w.id) render();
}

const RUN_WORDS = { running: [mark("Running"), "info"], awaiting_approval: [mark("Waiting for approval"), "warn"], done: [mark("Done"), "ok"], rejected: [mark("Rejected"), ""], failed: [mark("Failed"), "bad"], cancelled: [mark("Stopped"), ""] };
const startedAt = (at) => new Date(at).toLocaleString(dateLocale(), { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
function took(ms) {
  const s = Math.max(0, Math.round(ms / 1000));
  return s < 60 ? trf("{n} s", { n: s }) : s < 3600 ? trf("{n} min", { n: Math.floor(s / 60) })
    : trf("{h} h {m} min", { h: Math.floor(s / 3600), m: Math.floor((s % 3600) / 60) });
}

// The workflow's page is the canvas: workflow.js and workflow_panel.js (renderWorkflow).

// An isolated agent's Changes: its branch's files, and Merge / Open a PR / Discard for owners.
async function openChanges(agent) {
  state.changes = { agent, files: null, error: null, conflict: false, confirm: null };
  state.page = "changes";
  render();
  await loadChanges();
}

async function loadChanges() {
  const view = state.changes;
  if (!view) return;
  try {
    view.files = await api(`/api/agents/${view.agent}/changes`);
  } catch (e) {
    view.files = [];
    view.error = e.message;
  }
  render();
}

async function branchAction(command, confirmText) {
  const view = state.changes;
  if (confirmText && view.confirm !== command) {
    view.confirm = command;
    return render();
  }
  view.confirm = null;
  try {
    await api("/api/command", { method: "POST", body: JSON.stringify({ command, agent: view.agent }) });
    view.error = null;
    view.conflict = false;
  } catch (e) {
    view.error = e.message;
    view.conflict = e.message.startsWith("These files changed on both sides");
  }
  await loadChanges();
}

function askToRebase() {
  const view = state.changes;
  const agent = agentOf(view.agent);
  const base = agent?.branch?.base || "main";
  const text = `Your branch conflicts with ${base}. ${view.error} Rebase onto ${base} (\`git rebase ${base}\`), resolve the conflicts keeping both changes' intent, run the tests, and tell me when it's done.`;
  openChannel(agent.direct_channel);
  run({ command: "send", channel: agent.direct_channel, text });
}

function renderChanges(data) {
  const view = state.changes;
  const agent = agentOf(view.agent);
  if (!agent) return;
  const base = agent.branch?.base || "main";
  const review = agent.branch?.review;
  const waitingReview = Boolean(agent.branch?.needs_review && !review?.approved);
  const confirmations = {
    discard_branch: [trf("Throw away all of {name}'s changes? This can't be undone.", { name: agent.name }), tr("Discard"), "danger"],
    open_pull_request: [trf("Push {name}'s branch to your remote and open a pull request on GitHub?", { name: agent.name }), tr("Push and open"), "primary"],
  };
  const actions = !isOwner() ? null : view.confirm
    ? el("div", { class: "changes-actions confirm" }, el("span", { class: "grow" }, confirmations[view.confirm][0]),
      el("button", { class: "ghost", onclick: () => { view.confirm = null; render(); } }, tr("Cancel")),
      el("button", { class: confirmations[view.confirm][2], onclick: () => branchAction(view.confirm, true) }, confirmations[view.confirm][1]))
    : el("div", { class: "changes-actions" },
      el("button", { class: "primary", id: "changes-merge", disabled: waitingReview, title: waitingReview ? tr("Needs an approved review first") : null, onclick: () => branchAction("merge_branch") }, trf("Merge into {base}", { base })),
      el("button", { onclick: () => branchAction("open_pull_request", true) }, tr("Open a pull request")),
      el("span", { class: "grow" }),
      el("button", { class: "ghost", onclick: () => branchAction("discard_branch", true) }, tr("Discard")));
  const files = view.files === null ? el("p", { class: "note" }, tr("Reading the branch…"))
    : view.files.length ? view.files.map(diff)
    : el("p", { class: "note" }, trf("No changes yet. What {name} changes on its branch shows here.", { name: agent.name }));
  $("page").replaceChildren(...[
    el("div", { class: "changes-head" }, agentFace(agent.id, 28),
      el("div", { class: "grow" }, el("h2", {}, trf("{name}'s changes", { name: agent.name })), el("div", { class: "note" }, agent.branch ? `${agent.branch.name} → ${base}` : "")),
      agent.branch ? branchPill(agent.branch) : null,
      el("button", { class: "ghost", onclick: () => openChannel(agent.direct_channel) }, tr("Back"))),
    agent.branch?.pull_request ? pullBox(agent.branch.pull_request) : null,
    actions,
    view.files?.length ? reviewBox(agent, review, waitingReview) : null,
    view.error ? el("div", { class: "changes-error" }, el("span", { class: "grow" }, view.error),
      view.conflict && isOwner() ? el("button", { onclick: askToRebase }, trf("Ask {name} to rebase", { name: agent.name })) : null) : null,
    el("div", { class: "changes-files" }, files),
  ].filter(Boolean));
}

// A branch's pull request, as GitHub last said: open, merged or closed, and its checks.
function pullState(pull) {
  return pull.state === "merged" ? [tr("merged"), "ok"]
    : pull.state === "closed" ? [tr("closed without merging"), ""]
    : pull.checks === "failing" ? [trf("checks failing: {checks}", { checks: pull.failing.join(", ") }), "bad"]
    : pull.checks === "pending" ? [tr("checks running"), "warn"]
    : pull.checks === "passing" ? [tr("checks pass"), "ok"]
    : [tr("open, no checks yet"), ""];
}
function pullBox(pull) {
  const [line, tone] = pullState(pull);
  return el("div", { class: "pull-box", id: "pull-request" },
    el("span", { class: `check-line ${tone}` }, el("i")), el("strong", {}, trf("Pull request #{number}", { number: pull.number })),
    el("span", { class: `grow pull-state ${tone}`, id: "pull-request-state" }, line),
    el("a", { href: pull.url, target: "_blank", rel: "noopener", id: "pull-request-open" }, tr("Open on GitHub")));
}

// Where a branch's review stands, and the verdict to give. Asking for changes takes a note, in a
// dialog so a re-render doesn't lose it.
function reviewBox(agent, review, waiting) {
  const status = review?.approved ? [review.note ? trf("{name} approved it as it is: {note}", { name: review.by, note: review.note }) : trf("{name} approved it as it is", { name: review.by }), "yes"]
    : review ? [trf("{name} asked for changes: {note}", { name: review.by, note: review.note }), "warn"]
    : waiting ? [trf("Not reviewed as it is. {name}'s branch merges only once a review approves it.", { name: agent.name }), "warn"]
    : [tr("Not reviewed as it is."), ""];
  const verdict = (approve, note) => api("/api/command", { method: "POST", body: JSON.stringify({ command: "review_branch", agent: agent.id, approve, note }) });
  const changes = () => {
    const note = el("textarea", { id: "review-note", rows: 3, placeholder: tr("What to change") });
    dialog(trf("Ask {name} for changes", { name: agent.name }), [...field(tr("What to change"), note, trf("{name} hears it and works on it; its tasks in review go back to Doing.", { name: agent.name }))], tr("Ask"), async () => {
      if (!note.value.trim()) throw new Error(tr("Say what to change."));
      await verdict(false, note.value);
      openChanges(agent.id);
      return true;
    });
    note.focus();
  };
  const approve = async () => {
    try {
      await verdict(true, "");
      openChanges(agent.id);
    } catch (e) {
      state.changes.error = e.message;
      render();
    }
  };
  return el("div", { class: "review-box", id: "review" },
    el("div", { class: "grow" }, el("strong", {}, tr("Review"), " "), el("span", { class: `review-status ${status[1]}`, id: "review-status" }, status[0])),
    ...(ownersOnlyFor(agent.id) ? [ownersAnswer(agent.id, "review-owners")] : [
      el("button", { class: "primary", id: "review-approve", onclick: approve }, tr("Approve")),
      el("button", { id: "review-changes", onclick: changes }, tr("Ask for changes"))]));
}

// Settings: the workspace and who you are, its people (owners invite), the providers, and Rtveli.
// The task board: To do, Doing, In review and Done. Starting a task posts it for its agent; the
// agent's turn ending moves it to review; people mark it done.
const TASK_LABELS = { todo: mark("To do"), doing: mark("Doing"), review: mark("In review"), done: mark("Done") };

function renderBoard(data) {
  const tasks = data.tasks || [];
  const command = (body) => run(body);
  const columns = Object.keys(TASK_LABELS).map((status) => {
    const mine = tasks.filter((t) => t.status === status);
    return el("div", { class: "board-column", id: `board-${status}` },
      el("div", { class: "board-head" }, tr(TASK_LABELS[status]), el("span", { class: "note" }, String(mine.length))),
      ...(mine.length ? mine.map((t) => taskCard(t, command)) : [el("div", { class: "note" }, tr("Nothing here."))]));
  });
  $("page").replaceChildren(
    el("div", { class: "board-title" }, el("h2", {}, tr("Board")), el("div", { class: "actions" },
      isOwner() ? el("button", { onclick: importDialog }, tr("Import GitHub issues")) : null,
      el("button", { class: "primary", onclick: () => taskDialog(null) }, tr("New task")))),
    el("div", { class: "board" }, ...columns),
  );
}

function taskCard(t, command) {
  const agent = t.assignee == null ? null : agentOf(t.assignee);
  const act = (label, cls, body) => el("button", { class: cls, onclick: (event) => { event.stopPropagation(); command(body); } }, label);
  const actions = [];
  if (t.status === "todo" && agent) actions.push(act(tr("Start"), "primary", { command: "start_task", task: t.id }));
  if (t.status === "review") actions.push(act(tr("Done"), "primary", { command: "move_task", task: t.id, status: "done" }));
  if (t.status === "doing" || t.status === "review") {
    const channel = t.channel ?? agent?.direct_channel;
    actions.push(el("button", { onclick: (event) => { event.stopPropagation(); state.section = "chats"; openChannel(channel); } }, tr("Open chat")));
  }
  if (t.status === "review") actions.push(act(tr("Back to To do"), "ghost", { command: "move_task", task: t.id, status: "todo" }));
  if (t.status === "done") actions.push(act(tr("Reopen"), "ghost", { command: "move_task", task: t.id, status: "todo" }));
  return withMenu(el("div", { class: "task-card", id: `task-${t.id}`, title: tr("Edit"), onclick: () => taskDialog(t) },
    el("strong", {}, t.title),
    t.notes ? el("div", { class: "note clip" }, t.notes.split("\n")[0]) : null,
    el("div", { class: "who" }, agent ? [agentFace(agent.id, 18), agent.name, agent.branch ? branchPill(agent.branch) : null] : el("span", { class: "note" }, tr("Nobody yet"))),
    t.source ? el("div", { class: "note clip" }, t.source) : null,
    actions.length ? el("div", { class: "actions" }, ...actions) : null), () => taskMenu(t));
}

// The open issues of an agent's GitHub repository, as its tasks (through the server's `gh`).
function importDialog() {
  const who = el("select", { id: "import-agent" }, state.data.agents.map((a) => el("option", { value: a.id }, `${a.name} (${a.folder})`)));
  dialog(tr("Import GitHub issues"), [
    ...field(tr("From the repository of"), who, tr("Its open issues become its tasks; ones already on the board are left alone.")),
  ], tr("Import"), async () => {
    const answer = await api("/api/command", { method: "POST", body: JSON.stringify({ command: "import_issues", agent: Number(who.value) }) });
    refresh();
    const count = answer.outcome?.Imported?.count ?? 0;
    dialog(tr("Import GitHub issues"), [el("p", {}, count ? trn(count, "Put {n} issue on the board.", "Put {n} issues on the board.") : tr("Nothing new: every open issue is on the board already."))], tr("OK"), null);
    return false;
  });
}

// Webhooks: addresses that put tasks on the board when posted to (GitHub issue events, scripts).
// What turns spend: "12.4k tokens · $0.031", like the desktop app.
const shortCount = (n, unit, size) => `${(n / size).toFixed(1).replace(/\.0$/, "")}${unit}`;
const countLabel = (n) => (n < 1000 ? String(n) : n < 1e6 ? shortCount(n, "k", 1e3) : shortCount(n, "M", 1e6));
const dollars = (micros) => (micros === 0 ? "$0" : micros < 1000 ? "<$0.001" : micros < 1e6 ? `$${(micros / 1e6).toFixed(3)}` : `$${(micros / 1e6).toFixed(2)}`);
const tokensOf = (s) => s.tokens.input + s.tokens.output;
// "12.4k tokens": the count's words go by the number itself, shown short.
const tokensLabel = (n) => trn(n, "{n} token", "{n} tokens", { n: countLabel(n) });
const spendLabel = (s) => `${tokensLabel(tokensOf(s))}${s.cost_micros == null ? "" : ` · ${dollars(s.cost_micros)}`}`;
function addSpend(a, b) {
  const cost = a.cost_micros == null && b.cost_micros == null ? null : (a.cost_micros || 0) + (b.cost_micros || 0);
  const t = (k) => (a.tokens[k] || 0) + (b.tokens[k] || 0);
  return { tokens: { input: t("input"), output: t("output"), cached: t("cached") }, cost_micros: cost };
}
const PROVIDER_IDS = { claude_code: "Claude Code", codex: "Codex", gemini: "Gemini", opencode: "OpenCode", cursor: "Cursor", grok: "Grok", cline: "Cline", hermes: "Hermes", ollama: "Ollama", open_ai: "OpenAI API", custom: mark("Custom") };

// Settings → Activity: who decided what, newest first, fetched when the part opens (owners).
async function loadActivity() {
  try {
    state.activity = { ...(state.activity || {}), list: await api("/api/activity"), error: null };
  } catch (e) {
    state.activity = { ...(state.activity || {}), error: e.message };
  }
  if (state.page === "settings") render();
}

const ACTIVITY_KINDS = [["permission", mark("Permission")], ["approval", mark("Approval")], ["review", mark("Review")], ["merge", mark("Merge")], ["discard", mark("Discard")], ["pull_request", mark("Pull request")], ["invite", mark("Invite")], ["removal", mark("Removal")], ["webhook", mark("Webhook")]];

// The log as CSV, oldest first, as the desktop app writes it: `at` in UTC, quoted where needed,
// and a cell that starts like a formula kept from being read as one.
function activityCsv(list) {
  const field = (text) => {
    let t = String(text);
    if (/^[=+\-@]/.test(t)) t = `'${t}`;
    return /[",\r\n]/.test(t) ? `"${t.replace(/"/g, '""')}"` : t;
  };
  const rows = [...list].sort((a, b) => a.id - b.id)
    .map((a) => [new Date(a.at).toISOString().replace(/\.\d{3}Z$/, "Z"), a.who, a.kind, a.text].map(field).join(","));
  return ["at,who,kind,what", ...rows].join("\n") + "\n";
}

function activityParts() {
  const card = (...children) => el("div", { class: "settings-card" }, ...children);
  const view = state.activity || {};
  const shown = (view.list || []).filter((a) => !view.kind || a.kind === view.kind);
  const pick = (kind) => { state.activity = { ...view, kind }; render(); };
  const chips = el("div", { class: "chips", id: "activity-filters" },
    el("button", { class: "chip", id: "activity-kind-all", "aria-pressed": String(!view.kind), onclick: () => pick(null) }, tr("All")),
    ACTIVITY_KINDS.map(([id, label]) => el("button", { class: "chip", id: `activity-kind-${id}`, "aria-pressed": String(view.kind === id), onclick: () => pick(id) }, tr(label))));
  const save = () => {
    const url = URL.createObjectURL(new Blob([activityCsv(shown)], { type: "text/csv" }));
    const link = el("a", { href: url, download: "rtveli-activity.csv" });
    document.body.append(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  };
  const rows = view.error ? [el("div", { class: "settings-row note" }, view.error)]
    : !view.list ? [el("div", { class: "settings-row note" }, tr("Reading…"))]
    : !shown.length ? [el("div", { class: "settings-row note" }, view.kind ? tr("Nothing of this kind yet.") : tr("Nothing yet. Permission answers, approvals, reviews, merges, invites and webhook tasks show here, with who did each."))]
    : shown.map((a) => el("div", { class: "settings-row activity-row", id: `activity-${a.id}` },
      el("div", { class: "activity-when" }, el("div", {}, startedAt(a.at)), el("div", { class: "note" }, tr(ACTIVITY_KINDS.find(([id]) => id === a.kind)?.[1] || a.kind))),
      el("div", { class: "grow" }, el("strong", {}, a.who), el("div", { class: "note" }, a.text))));
  return [el("section", {}, el("h3", {}, tr("Activity")),
    card(el("div", { class: "settings-row" }, chips),
      el("div", { class: "settings-row" }, el("span", { class: "grow note" }, tr("The latest 500, newest first. Export saves what's shown.")),
        el("button", { id: "activity-export", disabled: !shown.length, onclick: save }, tr("Export CSV")))),
    card(...rows))];
}

// Usage's sums, apart from the page so they can be checked on their own (tests/web_script.rs).
// The top of the chart's scale: the first of 1, 1.5, 2, 2.5, 3, 4, 5, 6 and 8 times a power of
// ten that holds the largest day, so the tallest bar fills most of the plot.
function niceCeiling(most) {
  if (!(most > 0)) return 1;
  let power = 1;
  while (power * 10 <= most) power *= 10;
  while (power > most) power /= 10;
  return [1, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10].map((step) => step * power).find((top) => top >= most);
}
// Whether a spend leads with money: only when it cost something. A turn on Ollama is recorded
// with a cost of zero, and a team otherwise on plans shouldn't read "$0".
const hasCost = (spend) => (spend?.cost_micros || 0) > 0;
// The period the switch shows: the one the report on the page covers (an older server sends 30
// days whatever was asked, and a load that failed leaves the report from before), or the one
// asked for while there's no report.
const USAGE_RANGES = [7, 30, 90];
function usageRange(report, asked) {
  const days = report?.days.length;
  return USAGE_RANGES.includes(days) ? days : asked;
}
// Each model row's key in its ids ("usage-model-…"): the model with "/" as "-", and its
// provider in front where the same model is listed under more than one.
function modelKeys(models) {
  return models.map((m) => {
    const slug = m.model.replace(/\//g, "-");
    return models.filter((other) => other.model === m.model).length > 1 ? `${m.provider}-${slug}` : slug;
  });
}
// A gridline's value, short but exact for a half step: "3M", "1.25M", "500", "$5", "$2.50".
function axisLabel(value, cost) {
  const trim = (n) => n.toFixed(2).replace(/\.?0+$/, "");
  if (cost) {
    const d = value / 1e6;
    const places = (d.toFixed(6).replace(/0+$/, "").split(".")[1] || "").length;
    return Number.isInteger(d) ? `$${d}` : `$${d.toFixed(Math.max(2, places))}`;
  }
  return value < 1000 ? trim(value) : value < 1e6 ? `${trim(value / 1e3)}k` : `${trim(value / 1e6)}M`;
}
// A part of a whole as a whole percent: "37", "<1" under one, "0" for nothing.
function percentOf(part, whole) {
  if (!(part > 0) || !(whole > 0)) return "0";
  const percent = (part / whole) * 100;
  return percent < 1 ? "<1" : String(Math.round(percent));
}
// How a period's tokens compare with the stretch before it: nothing before, about the same
// (within 1%), or more or fewer by a whole percent. Null when the server didn't say what came
// before.
function usageChange(now, before) {
  if (before == null) return null;
  if (before === 0) return { kind: "none" };
  if (Math.abs(now - before) * 100 <= before) return { kind: "same" };
  return { kind: now > before ? "more" : "fewer", percent: Math.round((Math.abs(now - before) / before) * 100) };
}
// The days with a tick under the chart, oldest first: each day of a week, every 7th back from
// today in a month, every 14th beyond. Today is always the last.
function usageTicks(days) {
  const step = days <= 7 ? 1 : days <= 30 ? 7 : 14;
  const out = [];
  for (let i = days - 1; i >= 0; i -= step) out.unshift(i);
  return out;
}
// "2026-11-08" as the day it names: that day's midnight in UTC, to be worded in UTC too
// (civilWords), so no time zone moves it to the day before. Null for anything else: an older
// server sends no date.
function civilDate(text) {
  const parts = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text || "");
  return parts ? new Date(Date.UTC(Number(parts[1]), Number(parts[2]) - 1, Number(parts[3]))) : null;
}
const civilWords = (date, options) => date.toLocaleDateString(dateLocale(), { ...options, timeZone: "UTC" });
// How long until a plan's window starts again: minutes under an hour, hours under a day, the
// time itself beyond. Null once it has passed.
function resetsIn(ms) {
  if (!(ms > 0)) return null;
  if (ms < 3600000) return { unit: "min", n: Math.min(59, Math.max(1, Math.round(ms / 60000))) };
  if (ms < 86400000) return { unit: "h", n: Math.min(23, Math.round(ms / 3600000)) };
  return { unit: "time" };
}

// Usage, from the rail: the last 7, 30 or 90 days, fetched each time the page opens or its
// period changes.
const RANGE_WORDS = { 7: mark("7 days"), 30: mark("30 days"), 90: mark("90 days") };
// What only this page remembers: the day pointed at in the chart, and the lists shown whole.
const usageView = { hover: null, all: { agents: false, channels: false } };
// A spend as this page says it, money first where it cost something: "$4.78 · 2.6M tokens";
// one that cost nothing reads as its tokens. (A turn's label in the chat, spendLabel, keeps its
// tokens first.)
const usageLabel = (s) => `${hasCost(s) ? `${dollars(s.cost_micros)} · ` : ""}${tokensLabel(tokensOf(s))}`;
function usageInOut(t) {
  const vars = { in: countLabel(t.input), out: countLabel(t.output), cached: countLabel(t.cached || 0) };
  return t.cached ? trf("{in} in · {out} out · {cached} cached", vars) : trf("{in} in · {out} out", vars);
}

function openUsage() {
  state.page = "usage";
  loadUsage();
  render();
}
$("rail-usage").addEventListener("click", () => openUsage());

// The report stays on the page while another loads, and when one fails: only the first load
// shows "Loading…". An answer to an earlier ask (the period changed since) is dropped.
let usageAsked = 0;
async function loadUsage() {
  const days = state.usageDays;
  const asked = ++usageAsked;
  try {
    const report = await api(`/api/usage?days=${days}`);
    if (asked !== usageAsked) return;
    state.usage = report;
    state.usageError = null;
  } catch (e) {
    if (asked !== usageAsked) return;
    state.usageError = e.message;
  }
  // The switch says what the report on the page covers, not what was asked for and didn't come.
  state.usageDays = usageRange(state.usage, days);
  if (state.page === "usage") render();
}
function pickUsageRange(days) {
  if (days === state.usageDays) return;
  state.usageDays = days;
  usageView.hover = null;
  loadUsage();
  render();
}
function retryUsage() {
  state.usageError = null;
  loadUsage();
  render();
}

// The ticks under the chart that would run into a later one (or into "Today") are hidden, at
// whatever width the chart has now.
const usageTickWatch = new ResizeObserver((entries) => {
  let edge = Infinity;
  for (const tick of [...entries[entries.length - 1].target.children].reverse()) {
    tick.style.visibility = "";
    const box = tick.getBoundingClientRect();
    if (box.right + 6 > edge) tick.style.visibility = "hidden";
    else edge = box.left;
  }
});

function renderUsage() {
  const page = $("page");
  // A control pressed from the keyboard keeps the focus when the page is drawn again.
  const focused = page.contains(document.activeElement) ? document.activeElement.id : "";
  page.replaceChildren(...usageParts());
  if (focused) $(focused)?.focus({ preventScroll: true });
  usageTickWatch.disconnect();
  if ($("usage-ticks")) usageTickWatch.observe($("usage-ticks"));
}

// A choice of a few, as `segmented` draws it, with an id on each button ("usage-range-7"): the
// keys the desktop app gives the same switches.
function usageSwitch(id, label, options, value, pick) {
  return el("div", { class: "segmented", id, role: "group", "aria-label": label }, options.map(([v, text]) => el("button", {
    type: "button", id: `${id}-${v}`, "aria-pressed": String(v === value), onclick: () => pick(v),
  }, text)));
}
const usageSection = (title, ...children) => el("section", {}, el("h3", {}, tr(title)), ...children);
const usageEmpty = (id, title, body, action) => el("div", { class: "welcome usage-empty", id },
  el("div", { class: "heading" }, title), el("div", { class: "hint" }, body), action);
// A small neutral tile with an icon: a channel's "#", the workspace, an agent that's gone.
const usageFace = (name, size) => el("span", { class: "usage-face", style: `width:${size}px;height:${size}px`, "aria-hidden": "true" }, icon(name, Math.round(size * 0.65)));

function usageParts() {
  const report = state.usage;
  const head = el("div", { class: "usage-head" }, el("h2", {}, tr("Usage")),
    usageSwitch("usage-range", tr("Period"), USAGE_RANGES.map((n) => [n, tr(RANGE_WORDS[n])]), state.usageDays, pickUsageRange));
  const retry = () => el("button", { type: "button", id: "usage-retry", onclick: retryUsage }, tr("Try again"));
  if (!report) {
    return [head, state.usageError ? usageEmpty("usage-failed", tr("Couldn't load usage"), state.usageError, retry())
      : el("div", { class: "note usage-loading", id: "usage-loading" }, tr("Loading…"))];
  }
  // The words say the period the report covers, which is the switch's once its answer is in.
  const n = report.days.length;
  const total = tokensOf(report.total);
  const unpriced = report.unpriced ? tokensOf({ tokens: report.unpriced }) : 0;
  const spent = total > 0 && n > 0;
  return [head, el("div", { class: "usage-body" },
    state.usageError ? el("div", { class: "changes-error", id: "usage-error", role: "alert" }, el("span", { class: "grow" }, state.usageError), retry()) : null,
    spent ? usageTiles(report, n, total, unpriced)
      : usageEmpty("usage-empty", trf("Nothing spent in the last {n} days.", { n }), tr("What agents spend shows here, by day, agent, channel and model."),
        n < 90 ? el("button", { type: "button", id: "usage-show-90", onclick: () => pickUsageRange(90) }, tr("Show 90 days")) : null),
    // Limits don't follow the period: each row says its own.
    usageSection(mark("Limits"), el("div", { class: "usage-pair cards" }, plansCard(),
      el("div", {}, budgetsCard(report.budgets || []),
        isOwner() ? el("div", { class: "usage-under" }, el("button", { type: "button", id: "budget-new", onclick: () => budgetDialog() }, tr("Set a budget…"))) : null))),
    spent ? usageSection(mark("Over time"), usageChart(report, n, unpriced)) : null,
    // The lists side by side where there's room for two, as the desktop lays them out.
    spent && report.agents.length ? el("div", { class: "usage-pair" },
      usageSection(mark("By agent"), usageShares("agents", report.agents, total)),
      usageSection(mark("By channel"), usageShares("channels", report.channels, total))) : null,
    spent || report.prices.length ? usageModels(report, unpriced) : null)];
}

// Today, the whole period against the one before, and who spent most.
function usageTiles(report, n, total, unpriced) {
  const line = (text, faint) => (text ? el("div", { class: faint ? "note faint" : "note" }, text) : null);
  // Money leads where something cost some, with the tokens beside it.
  const lead = (s, id) => el("div", { class: "big", id }, hasCost(s) ? dollars(s.cost_micros) : tokensLabel(tokensOf(s)));
  const tile = (id, caption, ...lines) => el("div", { class: "usage-tile", id }, el("div", { class: "caption" }, caption), ...lines);
  const nothing = () => el("div", { class: "big muted" }, tr("Nothing yet"));
  const today = report.days[n - 1].spend;
  const all = report.total;
  const allTokens = !hasCost(all) ? null : unpriced ? trf("{tokens} · {unpriced} with no price", { tokens: tokensLabel(total), unpriced: countLabel(unpriced) }) : tokensLabel(total);
  const change = usageChange(total, report.previous ? tokensOf(report.previous) : null);
  const changeWords = !change ? null : change.kind === "none" ? trf("Nothing spent in the {n} days before.", { n })
    : change.kind === "same" ? trf("About the same as the {n} days before", { n })
    : change.kind === "more" ? trf("{percent}% more tokens than the {n} days before", { percent: change.percent, n })
    : trf("{percent}% fewer tokens than the {n} days before", { percent: change.percent, n });
  const top = report.agents[0];
  const chat = top?.id == null ? null : agentOf(top.id)?.direct_channel;
  const most = !top ? [nothing()] : [
    el("div", { class: top.id == null ? "big muted" : "big" }, top.id == null ? usageFace("bot", 20) : agentFace(top.id, 20), el("span", {}, top.id == null ? tr("A deleted agent") : top.name)),
    line(trf("{percent}% of spending", { percent: percentOf(tokensOf(top.spend), total) })),
    line(usageLabel(top.spend), true)];
  return el("div", { class: "usage-tiles" },
    tile("usage-today", tr("Today"), ...(tokensOf(today) ? [lead(today), hasCost(today) ? line(tokensLabel(tokensOf(today))) : null, line(usageInOut(today.tokens), true)] : [nothing()])),
    tile("usage-total", trf("Last {n} days", { n }), lead(all, "usage-total-label"), line(allTokens), line(changeWords), line(usageInOut(all.tokens), true)),
    chat == null ? tile("usage-most", tr("Spent most"), ...most)
      : el("button", { type: "button", class: "usage-tile", id: "usage-most", onclick: () => openChannel(chat) }, el("div", { class: "caption" }, tr("Spent most")), ...most));
}

// One limit, a plan's window or a budget: what it's on and how far along, over a meter the
// whole row wide, so every meter starts and ends where the others do. Blue below 80%, amber from
// there, red when reached; the words beside the title take the colour too.
function limitRow(id, face, title, sub, used, reached, trailing, under) {
  const level = reached ? " reached" : used >= 80 ? " near" : "";
  return el("div", { class: "settings-row limit-row", id },
    el("div", { class: "limit-top" }, face, el("div", { class: "limit-words" }, el("span", { class: "limit-title" }, title), el("span", { class: `note limit-sub${level}` }, sub)), trailing),
    el("div", { class: `budget-meter${level}`, "aria-hidden": "true" }, el("div", { style: `width:${Math.min(100, Math.max(0, used))}%` })),
    under);
}

// What each provider last said of its plan: a row per window, on each account that reported some.
function plansCard() {
  const card = (...children) => el("div", { class: "settings-card", id: "usage-plans" }, ...children);
  const usage = (state.data.plan_usage || []).filter((u) => u.windows?.length);
  if (!usage.length) return card(el("div", { class: "settings-row note" }, tr("No provider has reported its plan's limits yet.")));
  const taken = new Set();
  return card(...usage.flatMap((u) => {
    const added = (state.data.accounts || []).filter((s) => s.account.kind === u.kind);
    // An account is named only where there's more than one to tell apart: the provider's own
    // sign-in and any added to it.
    const several = added.length > 0 || usage.filter((x) => x.kind === u.kind).length > 1;
    const account = !several ? null : u.account == null ? ownSignInName() : added.find((s) => s.account.id === u.account)?.account.name;
    const base = u.account == null ? `usage-plan-${u.kind}` : `usage-plan-${u.kind}-${u.account}`;
    return u.windows.map((w, i) => {
      // A second window on the same account takes its place in the list, to tell them apart.
      const id = taken.has(base) ? `${base}-${i}` : base;
      taken.add(id);
      const percent = Math.round(w.used_percent);
      const reached = percent >= 100;
      const reset = w.resets_at ? resetsIn(new Date(w.resets_at).getTime() - Date.now()) : null;
      const resets = !reset ? null : reset.unit === "min" ? trf("Resets in {n} min", { n: reset.n }) : reset.unit === "h" ? trf("Resets in {n} h", { n: reset.n })
        : trf("Resets {time}", { time: new Date(w.resets_at).toLocaleString(dateLocale(), { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" }) });
      return limitRow(id, logo(u.kind, 16) || usageFace("plug", 16), PROVIDER_LABELS[u.kind] ? providerLabel(u.kind) : u.kind,
        [account, w.label, reached ? tr("Limit reached") : trf("{percent}% used", { percent })].filter(Boolean).join(" · "),
        w.used_percent, reached, resets ? el("span", { class: "limit-trail" }, resets) : null);
    });
  }));
}

// Each cap with this period's spending against it (an agent's today, the workspace's this
// month), and under it the agents whose work waits on it.
function budgetsCard(budgets) {
  const card = (...children) => el("div", { class: "settings-card", id: "budgets" }, ...children);
  if (!budgets.length) return card(el("div", { class: "settings-row note" }, tr("No budgets: agents spend as they need.")));
  const spentOf = (b) => (b.limit.kind === "dollars" ? (b.spent.cost_micros || 0) : tokensOf(b.spent));
  const reachedOf = (b) => spentOf(b) >= b.limit.amount;
  // The budget an agent waits on: its own if that's reached, else the workspace's.
  const holding = (a) => {
    const own = budgets.find((b) => b.agent === a.id);
    return own && reachedOf(own) ? own : budgets.find((b) => b.agent == null) || own;
  };
  const held = state.data.agents.filter((a) => a.held).map((a) => [a, holding(a)]);
  return card(...budgets.map((b) => {
    const label = (n) => (b.limit.kind === "dollars" ? dollars(n) : tokensLabel(n));
    const vars = { spent: label(spentOf(b)), limit: label(b.limit.amount) };
    const reached = reachedOf(b);
    const key = b.agent == null ? "workspace" : b.agent;
    const words = b.agent == null ? trf("{spent} of {limit} this month", vars) : trf("{spent} of {limit} today", vars);
    const waiting = held.filter(([, on]) => on === b).map(([a]) => el("div", { class: "usage-held", id: `usage-held-${a.id}` },
      agentFace(a.id, 16), el("span", { class: "grow" }, trf("{name} is waiting on this budget.", { name: a.name })),
      isOwner() ? el("button", { type: "button", id: `usage-continue-${a.id}`, onclick: () => run({ command: "continue_once", agent: a.id }) }, tr("Continue once")) : null));
    return limitRow(`budget-${key}`, b.agent == null ? usageFace("users", 16) : agentFace(b.agent, 16),
      b.agent == null ? tr("The workspace") : b.name || agentName(b.agent),
      reached ? `${words} · ${tr("Limit reached")}` : words, (spentOf(b) / Math.max(1, b.limit.amount)) * 100, reached,
      isOwner() ? el("div", { class: "limit-actions" }, el("button", { type: "button", class: "ghost", id: `budget-change-${key}`, onclick: () => budgetDialog(b) }, tr("Change")),
        removeButton(`budget-${key}`, tr("Remove"), tr("Sure? Press again"), async () => { if (await run({ command: "remove_budget", agent: b.agent ?? null })) loadUsage(); }, { id: `budget-remove-${key}` })) : null,
      waiting);
  }));
}

// A bar a day, in tokens or (where turns are priced) in money, under a line that says the day
// pointed at, or today.
function usageChart(report, n, unpriced) {
  const cost = hasCost(report.total) && state.usageMeasure === "cost";
  const value = (d) => (cost ? d.spend.cost_micros || 0 : tokensOf(d.spend));
  const top = niceCeiling(Math.max(0, ...report.days.map(value)));
  const dates = report.days.map((d) => civilDate(d.date));
  const dayName = (i) => (dates[i] ? civilWords(dates[i], { weekday: "short", day: "numeric", month: "short" }) : report.days[i].day);
  if (usageView.hover != null && usageView.hover >= n) usageView.hover = null;
  const readout = el("div", { class: "usage-readout", id: "usage-day-readout" });
  const columns = report.days.map((d, i) => {
    const label = `${dayName(i)}: ${usageLabel(d.spend)}`;
    // A day nothing was spent on has no bar, not a stub.
    return el("div", { class: "usage-col", id: `usage-day-${i}`, title: label, "aria-label": label, onpointerenter: () => point(i) },
      value(d) > 0 ? el("div", { class: "bar", style: `height:${Math.min(100, (value(d) / top) * 100)}%` }) : null);
  });
  // The readout follows the pointer, and goes back to today when it leaves the bars. Drawn in
  // place: drawing the page again would lose the pointer's place.
  function point(i) {
    usageView.hover = i;
    const d = report.days[i ?? n - 1];
    readout.replaceChildren(el("div", { class: "date" }, dayName(i ?? n - 1)),
      el("div", { class: "note" }, el("span", {}, usageLabel(d.spend)), tokensOf(d.spend) ? el("span", {}, usageInOut(d.spend.tokens)) : null));
    for (const [j, column] of columns.entries()) column.classList.toggle("on", j === i);
  }
  point(usageView.hover);
  // A finger lifts as soon as it has pointed: the day it touched stays.
  const bars = el("div", { class: n > 30 ? "usage-days dense" : "usage-days", id: "usage-days", onpointerleave: (e) => { if (e.pointerType !== "touch") point(null); } }, columns);
  const tick = (i, text, place) => el("span", { class: place ? `tick ${place}` : "tick", style: place ? null : `left:${((i + 0.5) / n) * 100}%` }, text);
  const ticks = el("div", { class: "usage-ticks", id: "usage-ticks" }, dates.every(Boolean)
    ? usageTicks(n).map((i) => (i === n - 1 ? tick(i, tr("Today"), "last") : tick(i, civilWords(dates[i], n <= 7 ? { weekday: "short" } : { day: "numeric", month: "short" }))))
    // An older server names its days but doesn't date them: the first, and today.
    : [n > 1 ? tick(0, report.days[0].day, "first") : null, tick(n - 1, tr("Today"), "last")]);
  return el("div", { class: "settings-card usage-chart-card" },
    el("div", { class: "usage-chart-top" }, readout,
      hasCost(report.total) ? usageSwitch("usage-measure", tr("Over time"), [["tokens", tr("Tokens")], ["cost", tr("Cost")]], cost ? "cost" : "tokens", (v) => { state.usageMeasure = v; render(); }) : null),
    el("div", { class: "usage-chart", role: "img", "aria-label": trf("Spending by day, last {n} days", { n }) },
      el("div", { class: "usage-scale" }, [top, top / 2, 0].map((v) => el("span", {}, axisLabel(v, cost)))),
      el("div", { class: "usage-plot" }, el("i"), el("i"), el("i"), bars),
      ticks),
    cost && unpriced ? el("div", { class: "note faint" }, tr("Cost counts priced models only.")) : null);
}

// Who spent what part of the period's tokens, most first: agents, or channels. Past six, the
// top five and a row that shows the rest.
function usageShares(kind, list, total) {
  const agents = kind === "agents";
  const all = usageView.all[kind];
  if (!list.length) return el("div", { class: "settings-card" }, el("div", { class: "settings-row note" }, tr("Nothing yet")));
  const rows = (list.length > 6 && !all ? list.slice(0, 5) : list).map((s) => {
    const percent = percentOf(tokensOf(s.spend), total);
    const label = usageLabel(s.spend);
    const name = s.id != null ? s.name : agents ? tr("A deleted agent") : tr("A deleted channel");
    const opens = s.id == null ? null : agents ? agentOf(s.id)?.direct_channel : channelOf(s.id)?.id;
    const parts = [
      !agents ? usageFace("hash", 20) : s.id == null ? usageFace("bot", 20) : agentFace(s.id, 20),
      el("span", { class: "name" }, name),
      el("span", { class: "share-bar" }, el("i", { style: `width:${Math.min(100, (tokensOf(s.spend) / total) * 100)}%` })),
      el("span", { class: "percent" }, `${percent}%`),
      el("span", { class: "note spend" }, label)];
    const id = s.id == null ? null : `usage-${agents ? "agent" : "channel"}-${s.id}`;
    return opens == null ? el("div", { class: s.id == null ? "usage-share gone" : "usage-share", id }, parts)
      : el("button", { type: "button", class: "usage-share", id, "aria-label": `${name}, ${trf("{percent}% of spending", { percent })}, ${label}`, onclick: () => openChannel(opens) }, parts);
  });
  const more = list.length > 6 ? el("button", { type: "button", class: "usage-share more", id: `usage-${kind}-all`, onclick: () => { usageView.all[kind] = !all; render(); } },
    all ? tr("Show fewer") : trf("Show all {n}", { n: list.length })) : null;
  return el("div", { class: "settings-card usage-shares" }, el("div", { class: "usage-share-grid" }, rows, more));
}

// Each model with what it costs and what it spent, money first; the owner sets the prices.
function usageModels(report, unpriced) {
  const card = (...children) => el("div", { class: "settings-card" }, ...children);
  const priceText = (p) => (p.cached == null ? trf("${input} in · ${output} out, per M tokens", p) : trf("${input} in · ${output} out · ${cached} cached, per M tokens", p));
  // A model with a price that nobody used in the period still lists.
  const unused = report.prices.filter((p) => !report.models.some((m) => m.model === p.model));
  const models = [...report.models, ...unused.map((p) => ({ model: p.model, provider: "", spend: null, price: p }))];
  const keys = modelKeys(models);
  const rows = models.map((m, i) => {
    const key = keys[i];
    const provider = (PROVIDER_IDS[m.provider] && tr(PROVIDER_IDS[m.provider])) || m.provider;
    const money = hasCost(m.spend);
    return el("div", { class: "settings-row usage-model", id: `usage-model-${key}` },
      el("div", { class: "grow" }, el("code", {}, m.model), el("div", { class: "note" }, m.price ? [provider, priceText(m.price)].filter(Boolean).join(" · ")
        : trf("{provider} · no price", { provider: provider || tr("No provider") }))),
      m.spend ? el("div", { class: "usage-model-spend" }, el("div", { class: "lead" }, money ? dollars(m.spend.cost_micros) : tokensLabel(tokensOf(m.spend))),
        money ? el("div", { class: "note" }, tokensLabel(tokensOf(m.spend))) : null) : null,
      isOwner() ? el("div", { class: "limit-actions" },
        el("button", { type: "button", class: "ghost", id: `usage-price-${key}`, onclick: () => priceDialog(m.model, m.price) }, m.price ? tr("Change") : tr("Price…")),
        m.price ? removeButton(`price-${key}`, tr("Remove"), tr("Sure? Press again"), async () => { if (await run({ command: "remove_price", model: m.model })) loadUsage(); }, { id: `usage-unprice-${key}` }) : null) : null);
  });
  // Having no price is the usual thing for agents on a plan: a quiet line, not a warning.
  const hint = unpriced ? el("div", { class: "note usage-hint", id: "usage-unpriced-hint" }, icon("info", 13),
    el("span", {}, [trf("{tokens} in this period are on models with no price.", { tokens: tokensLabel(unpriced) }), isOwner() ? null : tr("An owner can set prices.")].filter(Boolean).join(" "))) : null;
  return usageSection(mark("By model"), hint,
    card(...(rows.length ? rows : [el("div", { class: "settings-row note" }, tr("No models used yet."))])),
    isOwner() ? el("div", { class: "usage-under" }, el("button", { type: "button", id: "price-new", onclick: () => priceDialog("", null) }, tr("Price another model…"))) : null);
}

// Whose cap (the workspace's monthly, or an agent's daily), in tokens or dollars, and how much.
function budgetDialog(budget) {
  const whose = el("select", { id: "budget-scope" },
    el("option", { value: "" }, tr("The workspace, monthly")),
    state.data.agents.map((a) => el("option", { value: a.id }, trf("{name}, daily", { name: a.name }))));
  whose.value = budget?.agent == null ? "" : String(budget.agent);
  const unit = el("select", { id: "budget-unit" }, el("option", { value: "tokens" }, tr("Tokens")), el("option", { value: "dollars" }, tr("Dollars")));
  unit.value = budget?.limit.kind || "tokens";
  const shown = !budget ? "" : budget.limit.kind === "dollars" ? String(budget.limit.amount / 1e6) : String(budget.limit.amount);
  const amount = el("input", { id: "budget-amount", value: shown, placeholder: tr("2M, 500k, or 20 dollars"), autocomplete: "off" });
  dialog(budget ? tr("Change the budget") : tr("Set a budget"), [
    ...field(tr("Whose"), whose),
    ...field(tr("In"), unit),
    ...field(tr("How much"), amount, tr("When a budget is reached, the agent's next turns wait until the day or month ends, you raise it, or you let one through. Dollars count priced turns only.")),
  ], tr("Save budget"), async () => {
    const text = amount.value.trim().replace(/[,_$]/g, "").toLowerCase();
    const scale = unit.value === "dollars" ? 1e6 : text.endsWith("m") ? 1e6 : text.endsWith("k") ? 1e3 : 1;
    const n = Number(unit.value === "dollars" ? text : text.replace(/[km]$/, ""));
    if (!text || !Number.isFinite(n) || n <= 0) throw new Error(unit.value === "dollars" ? tr("Type dollars, like 20 or 12.50.") : tr("Type tokens, like 500k or 2M."));
    const limit = { kind: unit.value, amount: Math.round(n * scale) };
    await api("/api/command", { method: "POST", body: JSON.stringify({ command: "set_budget", budget: { agent: whose.value ? Number(whose.value) : null, limit } }) });
    loadUsage();
    return true;
  });
  amount.focus();
}

// A model's prices, in dollars per million tokens. A dialog, so a re-render doesn't lose them.
function priceDialog(model, price) {
  const input = (id, value, placeholder) => el("input", { id, value: value ?? "", placeholder, inputmode: "decimal", autocomplete: "off" });
  const name = el("input", { id: "price-model", value: model, placeholder: "gpt-5", autocomplete: "off" });
  const fresh = input("price-input", price?.input, "3");
  const written = input("price-output", price?.output, "15");
  const cached = input("price-cached", price?.cached, "0.3");
  dialog(model ? trf("Price {model}", { model }) : tr("Price a model"), [
    ...field(tr("Model"), name, tr("As agents name it, or a provider's default, like claude_code/default.")),
    ...field(tr("Input, per million tokens"), fresh), ...field(tr("Output, per million tokens"), written),
    ...field(tr("Cached input (optional)"), cached, tr("Left empty, cached input costs what other input does.")),
    el("p", { class: "help", id: "price-note" }, tr("Earlier turns on this model that had no cost get one too.")),
  ], tr("Save price"), async () => {
    const number = (field) => Number(field.value.trim().replace(/^\$/, ""));
    const price = { model: name.value.trim(), input: number(fresh), output: number(written), cached: cached.value.trim() ? number(cached) : null };
    if (!fresh.value.trim() || !written.value.trim() || [price.input, price.output, price.cached ?? 0].some((n) => !Number.isFinite(n))) {
      throw new Error(tr("Type prices as numbers of dollars, like 3 or 0.25."));
    }
    await api("/api/command", { method: "POST", body: JSON.stringify({ command: "set_price", price }) });
    loadUsage();
    return true;
  });
  (model ? fresh : name).focus();
}

function hooks(data) {
  const out = [el("div", { class: "settings-row note" }, tr("Post JSON with a title (and notes, url) to a webhook's address, or point a GitHub repository's issue events at it, and the task goes on the board."))];
  for (const h of data.hooks || []) {
    const who = h.assignee == null ? tr("Nobody yet") : agentName(h.assignee);
    out.push(el("div", { class: "settings-row" }, el("strong", {}, h.name), el("span", { class: "grow note" }, h.start ? trf("For {name}, started at once", { name: who }) : trf("For {name}", { name: who })),
      removeButton(`hook-${h.id}`, tr("Delete"), tr("Sure? Press again"), () => run({ command: "delete_hook", hook: h.id }))));
  }
  out.push(el("div", { class: "settings-row" }, el("button", { onclick: hookDialog }, tr("New webhook"))));
  return out;
}

function hookDialog() {
  const name = el("input", { id: "hook-name", placeholder: tr("GitHub issues") });
  const who = el("select", { id: "hook-assignee" }, el("option", { value: "" }, tr("Nobody yet")), state.data.agents.map((a) => el("option", { value: a.id }, a.name)));
  const start = el("input", { id: "hook-start", type: "checkbox" });
  dialog(tr("New webhook"), [
    ...field(tr("Name"), name), ...field(tr("Its tasks go to"), who),
    el("label", { class: "check" }, start, " ", tr("Start them at once")),
  ], tr("Make it"), async () => {
    const spec = { name: name.value, assignee: who.value ? Number(who.value) : null, channel: null, start: start.checked };
    const answer = await api("/api/command", { method: "POST", body: JSON.stringify({ command: "create_hook", spec }) });
    refresh();
    const address = `${location.origin}/api/hooks/${answer.outcome.HookCreated.token}`;
    dialog(tr("Your webhook's address"), [
      el("p", {}, tr("Keep it secret: anyone with it can put tasks on the board. It isn't shown again.")),
      el("input", { readonly: true, value: address, onclick: (e) => e.target.select() }),
      el("div", { class: "actions" }, el("button", { type: "button", onclick: (event) => copyText(address, event.currentTarget) }, tr("Copy"))),
    ], tr("OK"), null);
    return false;
  });
}

function taskDialog(task) {
  const title = el("input", { id: "task-title", placeholder: tr("Fix the failing sign-in test"), value: task?.title || "" });
  const notes = el("textarea", { id: "task-notes", rows: 4, placeholder: tr("Where, how, and what done looks like.") });
  notes.value = task?.notes || "";
  const who = el("select", { id: "task-assignee" }, el("option", { value: "" }, tr("Nobody yet")),
    state.data.agents.map((a) => el("option", { value: a.id, selected: task?.assignee === a.id }, a.name)));
  const where = el("select", { id: "task-channel" }, el("option", { value: "" }, tr("Its agent's own chat")),
    state.data.channels.filter((c) => c.kind === "group").map((c) => el("option", { value: c.id, selected: task?.channel === c.id }, `#${c.name}`)));
  const body = [
    ...field(tr("Title"), title), ...field(tr("Notes"), notes), ...field(tr("Who does it"), who), ...field(tr("Where it's worked on"), where),
  ];
  // A refusal shows in the form, which then stays open.
  if (task && isOwner()) body.push(deleteButton("task-delete", tr("Delete task"), tr("Sure? Press again"), async () => {
    await api("/api/command", { method: "POST", body: JSON.stringify({ command: "delete_task", task: task.id }) });
    refresh();
  }));
  dialog(task ? tr("Edit task") : tr("New task"), body, task ? tr("Save") : tr("Put it on the board"), async () => {
    const spec = { title: title.value, notes: notes.value, assignee: who.value ? Number(who.value) : null, channel: where.value ? Number(where.value) : null, source: task?.source || null };
    const command = task ? { command: "update_task", task: task.id, spec } : { command: "create_task", spec };
    await api("/api/command", { method: "POST", body: JSON.stringify(command) });
    state.section = "tasks";
    state.page = "board";
    refresh();
    return true;
  });
}

// What checking a provider's program found: how it stands, its version, and what it said or
// what to do.
function checkLine(check) {
  const [word, tone] = { ready: [tr("Ready"), "ok"], signed_out: [tr("Needs setting up"), "warn"], missing: [tr("Not installed"), "bad"], unclear: [tr("Installed"), ""] }[check.state] || [tr("Checked"), ""];
  return el("div", { class: `check-line ${tone}`, id: `provider-checked-${check.provider}` }, el("i"),
    el("span", {}, `${word}${check.version ? ` ${check.version}` : ""}. ${check.detail}`));
}

// Where to get Browse, which agents use the person's browser through.
const BROWSE_PAGE = "https://opencode.ai/product/browse";

// Browse: which agents may use it, and whether it's installed on the server.
// Where Browse stands where agents run, in a line, as the desktop app says it; null until someone looked.
function browseLine(browse, id) {
  if (!browse) return null;
  const steps = {
    downloading: tr("Downloading Browse and checking it…"),
    opening: tr("Opening your browser at the Browse extension…"),
    waiting: tr("Waiting for the extension to connect. Add it in your browser, then come back here."),
  };
  const [tone, said] = browse.state === "missing" ? ["bad", tr("Not installed.")]
    : browse.state === "busy" ? ["", steps[browse.step] || ""]
    : browse.state === "failed" ? ["bad", browse.why]
    : browse.connected ? ["ok", browse.version ? trf("Connected to your browser (Browse {version}).", { version: browse.version }) : tr("Connected to your browser.")]
    : ["warn", `${browse.version ? trf("Browse {version} is installed.", { version: browse.version }) : tr("Browse is installed.")} ${browse.step || tr("Connect your browser to finish.")}`];
  return el("div", { class: `check-line ${tone}`, id }, el("i"), el("span", {}, said));
}

// The button for Browse's next step. Setting it up opens a browser where agents run, so only the
// desktop app's own workspace offers it; elsewhere it's looked at again.
function browseButton(data, id) {
  if (!isOwner() || data.browse?.state === "busy") return null;
  const here = data.desktop;
  const state = data.browse?.state;
  const setUp = here && (state === "missing" || state === "failed" || (state === "ready" && !data.browse.connected));
  const label = !setUp ? (data.browse ? tr("Check again") : tr("Check"))
    : state === "missing" ? tr("Set up Browse") : state === "failed" ? tr("Try again") : tr("Connect my browser");
  return el("button", { class: setUp ? "primary" : "ghost", id, onclick: () => run({ command: setUp ? "set_up_browse" : "check_browser" }) }, label);
}

// Browse: which agents use it, where it stands, and its next step.
function browserRow(data) {
  const browsing = data.agents.filter((a) => a.browser && a.browse).map((a) => a.name);
  return el("div", { class: "settings-row", id: "browser-row" }, el("span", { class: "tile" }, icon("external-link", 16)),
    el("div", { class: "grow" }, el("strong", {}, "Browse"), el("div", { class: "note" }, browsing.length ? browsing.join(", ") : tr("No agents")),
      el("div", { class: "note" }, tr("Lets agents use your own Chrome, Edge, Brave or Arc, with your sign-ins: choose it for an agent under Can use the browser."), " ",
        el("a", { href: BROWSE_PAGE, target: "_blank", rel: "noopener" }, tr("What's Browse?"))),
      browseLine(data.browse, "browser-state"),
      data.desktop ? null : el("div", { class: "note" }, tr("Agents run on the server, so Browse is set up on the server's computer."))),
    browseButton(data, "browser-setup"));
}

// Secrets: API keys and tokens kept in the vault by name, given to the agents each may use.
// A value lives only in its field: a node kept across redraws by key (never in `state`, drafts or
// storage), as the thread's box is, until it's sent or let go; then it's emptied and dropped.
// Once saved, a value is never put back in a field.
// It's a text field drawn masked, not a password field: browsers offer to save what's typed in a
// password field whatever `autocomplete` says, and a key isn't a sign-in. Where a browser can't
// mask text, it falls back to a password field marked for password managers to leave alone.
const secretFields = new Map();
const MASKED_TEXT = typeof CSS !== "undefined" && CSS.supports("-webkit-text-security", "disc");
function secretField(key, { placeholder = "", onEnter = null, onInput = null } = {}) {
  let f = secretFields.get(key);
  if (!f) {
    const input = el("input", {
      id: key, type: MASKED_TEXT ? "text" : "password", autocomplete: MASKED_TEXT ? "off" : "new-password", spellcheck: "false", autocapitalize: "off",
      "data-secret": "", "data-1p-ignore": "", "data-lpignore": "true", "data-bwignore": "", "data-form-type": "other",
    });
    const eye = el("button", { type: "button", class: "ghost icon secret-eye", id: `${key}-show` });
    f = { input, eye, onEnter, onInput, masked: true, wrap: el("div", { class: "secret-field" }, input, eye) };
    eye.addEventListener("click", () => maskSecret(f, !f.masked));
    input.addEventListener("input", () => f.onInput?.());
    // Enter presses the area's primary button, when it may be pressed.
    input.addEventListener("keydown", (event) => {
      if (event.key !== "Enter" || event.isComposing) return;
      event.preventDefault();
      f.onEnter?.();
    });
    secretFields.set(key, f);
    maskSecret(f, true);
  }
  f.onEnter = onEnter;
  f.onInput = onInput;
  f.input.placeholder = placeholder;
  return f.wrap;
}
function maskSecret(f, masked) {
  f.masked = masked;
  if (MASKED_TEXT) f.input.classList.toggle("masked", masked);
  else f.input.type = masked ? "password" : "text";
  const label = masked ? tr("Show") : tr("Hide");
  f.eye.title = label;
  f.eye.setAttribute("aria-label", label);
  f.eye.replaceChildren(icon(masked ? "eye" : "eye-off", 15));
}
// What's typed, trimmed at both ends (a pasted key often ends in a line break); "" for nothing.
const secretValue = (key) => (secretFields.get(key)?.input.value || "").trim();
function dropSecret(key) {
  const f = secretFields.get(key);
  if (!f) return;
  f.input.value = "";
  secretFields.delete(key);
}
// Fields no longer on the page let go of what was typed in them; the vault's editor goes with its page.
function sweepSecrets() {
  for (const [key, f] of secretFields) if (!f.wrap.isConnected) dropSecret(key);
  if (secretEditor && !secretEditor.node.isConnected) secretEditor = null;
}
// A value shown while typing is hidden again when the window loses the focus.
window.addEventListener("blur", () => { for (const f of secretFields.values()) maskSecret(f, true); });

// A name as the vault keeps it, and what's wrong with it, as the core says (`Secret::validate_name`).
const RESERVED_SECRETS = ["PATH", "HOME", "USER", "SHELL"];
const secretName = (text) => text.trim().replace(/[ -]/g, "_").replace(/[a-z]/g, (c) => c.toUpperCase());
function secretNameProblem(name, except) {
  if (!name) return null;
  if (!/^[A-Z_][A-Z0-9_]*$/.test(name) || name.length > 64) return tr("A name uses capital letters, digits and _, and doesn't start with a digit.");
  if (RESERVED_SECRETS.includes(name) || name.startsWith("RTVELI_")) return trf("{name} is set by the system. Pick another name.", { name });
  if ((state.data.secrets || []).some((s) => s.name === name && s.id !== except)) return trf("A secret named “{name}” already exists.", { name });
  return null;
}
const secretNamed = (name) => (state.data?.secrets || []).find((s) => s.name === name);
const scopeAllows = (scope, agent) => scope.kind === "all" || (scope.agents || []).includes(agent);
// Two names joined, and how many more.
function someNames(names) {
  if (names.length <= 2) return names.join(", ");
  return trn(names.length - 2, "{names} and {count} more", "{names} and {count} more", { names: names.slice(0, 2).join(", "), count: names.length - 2 });
}
// Who may use a secret, in words, and whether that says nobody can.
function scopeWords(scope) {
  if (scope.kind === "all") return [tr("Every agent"), false];
  const names = (scope.agents || []).map((id) => agentOf(id)?.name).filter(Boolean);
  return names.length ? [someNames(names), false] : [tr("No agent can use it"), true];
}
// Sends a command and waits for the core's answer, which a refusal throws.
const command = (body) => api("/api/command", { method: "POST", body: JSON.stringify(body) });

// Settings → Secrets (owners): the vault's list, and one editor open at a time, below the list
// for a new secret or in an edited one's place. Its parts outlive a redraw: what's typed stays.
let secretEditor = null;
let secretSaved = null;
function secretsParts(data) {
  const list = [...(data.secrets || [])].sort((a, b) => (b.unreadable - a.unreadable) || a.name.localeCompare(b.name));
  const unreadable = list.filter((s) => s.unreadable).length;
  const intro = el("div", { class: "settings-row note secrets-intro", id: "secrets-intro" }, el("div", {},
    el("div", {}, tr("Keys and tokens your agents use. Rtveli keeps them encrypted on the server and never shows a value again after you save it.")),
    el("div", {}, tr("An agent gets the ones it may use, and so do its MCP servers, the next time it starts. Backups leave them out."))));
  const editing = secretEditor?.editing;
  const done = secretSaved ? el("p", { class: "secret-done", id: "secret-done" }, trf("{name} is saved. Agents get it the next time they start.", { name: secretSaved })) : null;
  if (!list.length && !secretEditor) {
    return [el("div", { class: "settings-card" }, intro), done, el("div", { class: "welcome", id: "secrets-nothing" },
      el("span", { class: "tile big" }, icon("key-round", 22)),
      el("div", { class: "heading" }, tr("No secrets yet")),
      el("div", { class: "hint" }, tr("Add the API keys and tokens your agents and apps need, instead of setting environment variables.")),
      el("button", { class: "primary", id: "secret-new", onclick: () => openSecretEditor(null) }, icon("plus", 14), tr("Add a secret")))];
  }
  const rows = list.map((s) => (editing === s.id ? secretEditor.node : secretRow(s)));
  const foot = editing === "new" ? secretEditor.node
    : el("div", { class: "settings-row" }, el("button", { id: "secret-new", class: "with-icon", onclick: () => openSecretEditor(null) }, icon("plus", 14), tr("Add a secret")));
  return [
    el("div", { class: "settings-card" }, intro),
    unreadable ? el("p", { class: "secrets-unreadable", id: "secrets-unreadable" }, icon("circle-alert", 14),
      el("span", {}, trn(unreadable, "{count} secret needs setting again. Agents that use it start without it.", "{count} secrets need setting again. Agents that use them start without them.", { count: unreadable }))) : null,
    el("section", {}, el("h3", {}, tr("Secrets")), el("div", { class: "settings-card", id: "secrets" }, ...rows, foot)),
    done,
  ];
}

// What uses a secret, for its Delete button's help: agents whose API key it is, and apps that read it.
function secretUsers(name) {
  const lines = state.data.agents.filter((a) => a.provider?.kind === "open_ai" && a.provider.api_key_env === name)
    .map((a) => trf("{name}'s API key comes from it.", { name: a.name }));
  const apps = (market.catalog?.apps || []).filter((app) => app.needs.includes(name) && agentsWithApp(app).length);
  return [...lines, ...apps.map((app) => trf("{app} needs it.", { app: app.name }))];
}

function secretRow(s) {
  const [scope, nobody] = scopeWords(s.scope);
  const meta = s.unreadable
    ? el("div", { class: "secret-meta warn-text", title: tr("Backups leave values out, and a value saved on another computer can't be read on this one.") },
      icon("circle-alert", 13), el("span", {}, tr("Its value can't be read here. Set it again.")))
    : el("div", { class: "note secret-meta" }, `${s.hint} · `, el("span", { class: nobody ? "warn-text" : null }, scope),
      ` · ${trf("Set by {name}, {when}", { name: s.set_by, when: short(s.updated_at) })}`);
  const help = [tr("Agents lose it from their next start."), ...secretUsers(s.name)].join(" ");
  return el("div", { class: "settings-row secret-row", id: `secret-${s.name}` },
    el("div", { class: "grow" }, el("div", { class: "secret-name", title: s.name }, s.name), meta),
    el("button", { class: s.unreadable ? null : "ghost", id: `secret-edit-${s.name}`, onclick: () => openSecretEditor(s) }, s.unreadable ? tr("Set again") : tr("Edit")),
    removeButton(`secret-delete-${s.name}`, tr("Delete"), tr("Sure? Press again"), async () => {
      secretSaved = null;
      if (secretEditor?.editing === s.id) {
        dropSecret("secret-value");
        secretEditor = null;
      }
      await run({ command: "delete_secret", secret: s.id });
    }, { id: `secret-delete-${s.name}`, title: help }));
}

// The editor: name, value and who may use it. Its nodes are made once per opening, and updated
// in place as things change, so what's typed and the focus survive the page drawing again.
function openSecretEditor(s) {
  dropSecret("secret-value");
  secretSaved = null;
  const agents = state.data.agents;
  const e = {
    editing: s ? s.id : "new", old: s, saving: false, error: null,
    every: s ? s.scope.kind === "all" : true,
    picked: new Set(s?.scope.kind === "agents" ? s.scope.agents : []),
  };
  const name = el("input", { id: "secret-name", class: "mono", placeholder: "OPENAI_API_KEY", autocomplete: "off", spellcheck: "false", autocapitalize: "characters", value: s?.name || "" });
  const nameHelp = el("p", { class: "help", id: "secret-name-help" });
  const renameNote = el("p", { class: "help", id: "secret-rename-note" });
  const value = secretField("secret-value", {
    placeholder: !s ? tr("Paste the key or token") : s.unreadable ? tr("Paste it again") : trf("Leave empty to keep {hint}", { hint: s.hint }),
    onEnter: () => save(), onInput: () => update(),
  });
  const valueHelp = el("p", { class: "help" }, !s ? tr("Shown only while you type. After you save, Rtveli shows its last four characters.") : tr("Type a new value to replace it."));
  const everyButton = el("button", { type: "button", onclick: () => { e.every = true; update(); } }, tr("Every agent"));
  const chosenButton = el("button", { type: "button", disabled: !agents.length, title: agents.length ? null : tr("Make an agent first."), onclick: () => { e.every = false; update(); } }, tr("Chosen agents"));
  const scopeNote = el("p", { class: "help" }, tr("Including agents you make later."));
  const chips = el("div", { class: "chips" }, agents.map((a) => el("button", {
    type: "button", class: "chip", id: `secret-agent-${a.id}`,
    onclick: () => { if (e.picked.has(a.id)) e.picked.delete(a.id); else e.picked.add(a.id); update(); },
  }, agentFace(a.id, 16), el("span", {}, a.name))));
  const pickNote = el("p", { class: "help warn-text" }, tr("Pick at least one agent."));
  const saveButton = el("button", { class: "primary", id: "secret-save", onclick: () => save() });
  const error = el("p", { class: "error", id: "secret-error" });
  const cancel = () => {
    dropSecret("secret-value");
    secretEditor = null;
    render();
  };
  const node = el("div", { class: "secret-editor", id: "secret-editor" },
    el("strong", {}, s ? trf("Edit {name}", { name: s.name }) : tr("Add a secret")),
    el("div", {}, el("label", { for: "secret-name" }, tr("Name")), name, nameHelp, renameNote),
    el("div", {}, el("label", { for: "secret-value" }, tr("Value")), value, valueHelp),
    el("div", {}, el("label", {}, tr("Who can use it")), el("div", { class: "segmented", id: "secret-scope", role: "group" }, everyButton, chosenButton), scopeNote, chips, pickNote),
    el("div", { class: "secret-foot" }, el("button", { class: "ghost", id: "secret-cancel", onclick: cancel }, tr("Cancel")), saveButton),
    error);
  node.addEventListener("keydown", (event) => { if (event.key === "Escape") { event.preventDefault(); cancel(); } });
  name.addEventListener("input", () => update());
  name.addEventListener("keydown", (event) => { if (event.key === "Enter" && !event.isComposing) { event.preventDefault(); save(); } });
  const ready = () => {
    const kept = secretName(name.value);
    return kept && !secretNameProblem(kept, s?.id) && (s || secretValue("secret-value")) && (e.every || e.picked.size) && !e.saving;
  };
  function update() {
    const kept = secretName(name.value);
    const problem = secretNameProblem(kept, s?.id);
    nameHelp.id = problem ? "secret-name-error" : "secret-name-help";
    nameHelp.className = problem ? "help error" : "help";
    nameHelp.textContent = problem || (kept && kept !== name.value ? trf("Saved as {name}.", { name: kept }) : tr("What programs ask for, in capitals: OPENAI_API_KEY."));
    renameNote.hidden = !s || !kept || kept === s.name;
    renameNote.textContent = s ? trf("Agents and apps that ask for {old} won't find it under the new name.", { old: s.name }) : "";
    everyButton.setAttribute("aria-pressed", String(e.every));
    chosenButton.setAttribute("aria-pressed", String(!e.every));
    scopeNote.hidden = !e.every;
    chips.hidden = e.every;
    for (const chip of chips.children) chip.setAttribute("aria-pressed", String(e.picked.has(Number(chip.id.slice("secret-agent-".length)))));
    pickNote.hidden = e.every || e.picked.size > 0;
    saveButton.disabled = !ready();
    saveButton.textContent = e.saving ? tr("Saving…") : s ? tr("Save") : tr("Add");
    error.textContent = e.error || "";
    error.hidden = !e.error;
  }
  async function save() {
    if (!ready()) return;
    const kept = secretName(name.value);
    const typed = secretValue("secret-value");
    const scope = e.every ? { kind: "all" } : { kind: "agents", agents: [...e.picked] };
    const widened = s && JSON.stringify(scope) !== JSON.stringify(s.scope);
    e.saving = true;
    e.error = null;
    update();
    try {
      if (s && kept !== s.name) await command({ command: "rename_secret", secret: s.id, name: kept });
      if (typed) await command({ command: "set_secret", name: kept, value: typed, scope });
      else if (widened) await command({ command: "scope_secret", secret: s.id, scope });
    } catch (err) {
      e.saving = false;
      e.error = err.message;
      update();
      refresh();
      return;
    }
    dropSecret("secret-value");
    secretEditor = null;
    secretSaved = kept;
    // Pressing anything else lets the line go.
    document.addEventListener("pointerdown", () => { secretSaved = null; $("secret-done")?.remove(); }, { once: true, capture: true });
    refresh();
  }
  e.node = node;
  e.update = update;
  secretEditor = e;
  update();
  render();
  (s ? (s.unreadable ? secretFields.get("secret-value").input : name) : name).focus();
}

// Settings → Providers → Accounts: more than one account on a provider (a second Claude plan,
// another ChatGPT plan for Codex). Agents use the provider's own sign-in first, then its accounts
// in order, moving to the next when one hits its plan's limit. Owners add, edit, order and remove
// them; members see the same list without controls, and without folders' paths or secrets' names.
// One form is open at a time, below a provider's list for a new account or in an edited one's
// place; like the vault's editor, its nodes outlive a redraw.
const ACCOUNT_KINDS = ["claude_code", "codex", "gemini", "custom"];
const FOLDER_ACCOUNTS = ["claude_code", "codex", "gemini"];
const SECRET_ACCOUNTS = ["claude_code", "gemini", "custom"];
let accountForm = null;
// A move or a removal the core refused, under that provider's list: { kind, message }.
let accountListError = null;

// The providers whose accounts show: those that take accounts and that an agent uses (or falls
// back to), or that have some already.
function accountKinds(data) {
  const own = data.own_sign_ins || [];
  return ACCOUNT_KINDS.filter((kind) => own.some((o) => o.kind === kind)
    && ((data.accounts || []).some((s) => s.account.kind === kind)
      || data.agents.some((a) => a.provider?.kind === kind || a.fallback?.kind === kind)));
}
const ownSignInName = () => (state.data.desktop ? tr("This computer's sign-in") : tr("The server's sign-in"));
// When a limit ends: a time today, else its day and time.
const backAt = (at) => (sameDay(at, Date.now()) ? clock(at)
  : new Date(at).toLocaleString(dateLocale(), { weekday: "short", hour: "2-digit", minute: "2-digit" }));

// Where an account stands, as a dot and words: at its limit (which wins), in use, or nothing.
function accountState(limitedUntil, inUse, id) {
  if (limitedUntil) {
    return el("span", { class: "account-state warn-text", id }, el("span", { class: "dot warn" }),
      trf("Limit reached · back at {time}", { time: backAt(limitedUntil) }));
  }
  return inUse ? el("span", { class: "account-state note", id }, el("span", { class: "dot ok" }), tr("In use")) : null;
}

// How an account signs in, in words; `warn` when its token can't be read where agents run.
function accountSignIn(account) {
  const how = account.sign_in;
  if (how.kind === "folder") return { text: how.path ? trf("Own folder · {path}", { path: how.path }) : tr("Own folder") };
  if (!isOwner()) return { text: tr("A token from Secrets") };
  const secret = (state.data.secrets || []).find((s) => s.id === how.secret);
  if (!secret || secret.unreadable) return { text: tr("Its token can't be read here. Set it again in Secrets."), warn: true };
  return {
    text: how.variable ? trf("Token from Secrets: {name}, as {variable}", { name: secret.name, variable: how.variable })
      : trf("Token from Secrets: {name}", { name: secret.name }),
  };
}

function accountUsage(kind, account, id) {
  const usage = planWords(planWindowsOf(kind, account));
  return usage ? el("div", { class: "plan-used", id }, trf("Plan used: {usage}", { usage })) : null;
}

// The provider's own sign-in: always first, and neither editable nor movable.
function ownAccountRow(kind, data) {
  const own = (data.own_sign_ins || []).find((o) => o.kind === kind) || {};
  return el("div", { class: "settings-row account-row", id: `account-own-${kind}` },
    el("div", { class: "grow" },
      el("div", { class: "account-top" }, el("strong", { class: "account-name" }, ownSignInName()),
        accountState(own.limited_until, own.in_use, `account-own-state-${kind}`)),
      el("div", { class: "note account-how" }, kind === "custom" ? tr("The environment its agents already get.")
        : tr("Whatever you signed in with in a terminal.")),
      accountUsage(kind, null, `account-own-usage-${kind}`)));
}

function accountRow(s, i, list) {
  const a = s.account;
  const how = accountSignIn(a);
  const moveButton = (to, name, label, id) => el("button", {
    type: "button", class: "ghost icon", id, title: label, "aria-label": label,
    onclick: () => accountCommand(a.kind, { command: "move_account", id: a.id, to }),
  }, icon(name, 15));
  return el("div", { class: "settings-row account-row", id: `account-${a.id}` },
    el("div", { class: "grow" },
      el("div", { class: "account-top" }, el("strong", { class: "account-name", title: a.name }, a.name),
        accountState(s.limited_until, s.in_use, `account-state-${a.id}`)),
      el("div", { class: how.warn ? "account-how warn-text" : "note account-how", id: `account-sign-in-${a.id}`, title: how.text },
        how.warn ? icon("circle-alert", 13) : null, el("span", {}, how.text)),
      accountUsage(a.kind, a.id, `account-usage-${a.id}`)),
    isOwner() ? el("div", { class: "account-controls" },
      i > 0 ? moveButton(i - 1, "arrow-up", tr("Move up"), `account-up-${a.id}`) : null,
      i < list.length - 1 ? moveButton(i + 1, "arrow-down", tr("Move down"), `account-down-${a.id}`) : null,
      el("button", { type: "button", class: "ghost", id: `account-edit-${a.id}`, onclick: () => openAccountForm(a.kind, s) }, tr("Edit")),
      removeButton(`account-remove-${a.id}`, tr("Remove"), tr("Sure? Press again"), () => {
        if (accountForm?.editing === a.id) accountForm = null;
        return accountCommand(a.kind, { command: "remove_account", id: a.id });
      }, {
        id: `account-remove-${a.id}`,
        title: s.in_use ? tr("Agents working on it move to the next account now.") : tr("Agents on it move to the next account."),
      })) : null);
}

// A move or a removal; what the core refuses shows under that provider's list.
async function accountCommand(kind, body) {
  accountListError = null;
  try {
    await command(body);
  } catch (e) {
    accountListError = { kind, message: e.message };
  }
  render();
  refresh();
}

function accountsSection(data) {
  const kinds = accountKinds(data);
  if (!kinds.length) return null;
  const owner = isOwner();
  const f = accountForm;
  if (f?.signingIn != null) f.step(data);
  const groups = kinds.map((kind) => {
    const list = (data.accounts || []).filter((s) => s.account.kind === kind);
    const mine = f?.kind === kind ? f : null;
    const adding = Boolean(mine?.adding);
    const rows = list.map((s, i) => (mine && !adding && mine.editing === s.account.id ? mine.node : accountRow(s, i, list)));
    const provider = providerLabel(kind);
    return el("div", { class: "account-kind" },
      el("div", { class: "account-kind-head", id: `accounts-kind-${kind}` }, logo(kind, 14), el("span", {}, provider)),
      el("div", { class: "settings-card", id: `accounts-${kind}` }, ownAccountRow(kind, data), ...rows),
      accountListError?.kind === kind ? el("p", { class: "error account-list-error", id: "account-list-error" }, accountListError.message) : null,
      adding ? el("div", { class: "settings-card" }, mine.node) : null,
      owner && !list.length && !adding ? el("p", { class: "note", id: `accounts-none-${kind}` },
        trf("Have a second {provider} plan? Add it, and agents carry on with it when this one reaches its limit.", { provider })) : null,
      owner && !adding ? el("div", {}, el("button", { class: "with-icon", id: `account-new-${kind}`, onclick: () => openAccountForm(kind, null) },
        icon("plus", 14), trf("Add a {provider} account", { provider }))) : null);
  });
  return el("section", { id: "accounts" }, el("h3", {}, tr("Accounts")),
    el("p", { class: "note accounts-intro", id: "accounts-intro" }, owner
      ? tr("Agents use the first account in the list that hasn't reached its plan's limit. When one does, they carry on with the next one, on the same provider.")
      : tr("Agents use the first of the server's accounts that hasn't reached its plan's limit. Owners add accounts and choose their order.")),
    ...groups);
}

// What to run to sign in to a folder account, with Copy. On a server, the desktop's words for
// running it there.
const SERVER_LEAD_INS = {
  claude_code: mark("In a terminal on the server (over ssh), run this, then type /login:"),
  gemini: mark("In a terminal on the server (over ssh), run this, then choose how to sign in:"),
};
function signInCommand(cmd, kind) {
  const leadIn = state.data.desktop ? tr(cmd.lead_in) : tr(SERVER_LEAD_INS[kind] || "In a terminal on the server (over ssh), run this:");
  const copy = el("button", { type: "button", class: "with-icon", id: "account-command-copy", onclick: () => copyText(cmd.command, copy) },
    icon("copy", 14), tr("Copy"));
  return el("div", { class: "account-command-part" },
    el("p", { class: "help" }, leadIn),
    el("div", { class: "account-command" }, el("code", { id: "account-command", title: cmd.command }, cmd.command), copy));
}

// The form: a name, and how it signs in (its own folder, or a token or key from Secrets, as the
// provider allows). After adding a folder account it shows how to sign in there.
function openAccountForm(kind, s) {
  const a = s?.account;
  confirmRemove(null);
  accountListError = null;
  const byFolder = FOLDER_ACCOUNTS.includes(kind);
  const bySecret = SECRET_ACCOUNTS.includes(kind);
  const f = {
    kind, adding: !a, editing: a ? a.id : null, folder: a ? a.sign_in.kind === "folder" : byFolder,
    saving: false, error: null, signingIn: null, shown: null,
  };
  const provider = providerLabel(kind);
  const name = el("input", { id: "account-name", placeholder: tr("Work"), autocomplete: "off", maxlength: "40", value: a?.name || "" });
  const nameHelp = el("p", { class: "help", id: "account-name-help" });
  const folderButton = el("button", { type: "button", onclick: () => { f.folder = true; update(); } }, tr("Its own folder"));
  const secretButton = el("button", { type: "button", onclick: () => { f.folder = false; update(); } }, tr("A token or key from Secrets"));
  const how = byFolder && bySecret
    ? el("div", {}, el("label", { id: "account-sign-in-label" }, tr("Signs in with")),
      el("div", { class: "segmented", id: "account-sign-in", role: "group", "aria-labelledby": "account-sign-in-label" }, folderButton, secretButton))
    // One way only: said, as the desktop does.
    : el("p", { class: "help", id: "account-sign-in" }, byFolder ? trf("{provider} signs in with its own folder.", { provider }) : tr("A token or key from Secrets."));
  const folder = el("input", {
    id: "account-folder", class: "mono", autocomplete: "off", spellcheck: "false", autocapitalize: "off",
    placeholder: tr("Leave empty, and Rtveli makes one"), value: a?.sign_in.kind === "folder" ? a.sign_in.path : "",
  });
  const folderPart = el("div", {}, el("label", { for: "account-folder" }, tr("Folder")), folder,
    el("p", { class: "help" }, state.data.desktop
      ? tr("Rtveli makes this folder when you add the account. Already signed in somewhere else? Put that folder here.")
      : tr("A folder on the server. Rtveli makes it when you add the account.")),
    s?.sign_in_command ? signInCommand(s.sign_in_command, kind) : null);
  const secrets = [...(state.data.secrets || [])].sort((x, y) => x.name.localeCompare(y.name));
  const secret = el("select", { id: "account-secret" }, el("option", { value: "" }, tr("Choose a secret")),
    secrets.map((x) => el("option", { value: String(x.id) }, x.name)));
  if (a?.sign_in.kind === "secret") secret.value = String(a.sign_in.secret);
  const secretHelp = { claude_code: tr("A token from `claude setup-token`, or an Anthropic API key."), gemini: tr("A Gemini API key."), custom: tr("The token its program needs.") }[kind];
  const variable = el("input", {
    id: "account-variable", class: "mono", placeholder: "API_KEY", autocomplete: "off", spellcheck: "false", autocapitalize: "characters",
    value: a?.sign_in.kind === "secret" ? a.sign_in.variable || "" : "",
  });
  const variableHelp = el("p", { class: "help", id: "account-variable-help" });
  const secretPart = el("div", { class: "account-secret-part" }, secrets.length
    ? [el("div", {}, el("label", { for: "account-secret" }, tr("Token or key")), secret, el("p", { class: "help" }, secretHelp))]
    : el("div", { class: "account-no-secrets" }, el("span", { class: "note" }, tr("Add the token in Secrets first.")),
      el("button", { type: "button", class: "ghost", id: "account-open-secrets", onclick: () => openSettings("secrets") }, tr("Open Secrets"))),
  kind === "custom" ? el("div", {}, el("label", { for: "account-variable" }, tr("Variable")), variable, variableHelp) : null);
  const saveButton = el("button", { class: "primary", id: "account-save", onclick: () => save() });
  const error = el("p", { class: "error", id: "account-error" });
  const close = () => {
    accountForm = null;
    render();
  };
  const form = [
    el("strong", {}, a ? trf("Edit “{name}”", { name: a.name }) : trf("Add a {provider} account", { provider })),
    el("div", {}, el("label", { for: "account-name" }, tr("Name")), name, nameHelp),
    how, folderPart, secretPart,
    el("div", { class: "secret-foot" }, el("button", { type: "button", class: "ghost", id: "account-cancel", onclick: close }, tr("Cancel")), saveButton),
    error,
  ];
  const node = el("div", { class: "secret-editor account-form", id: "account-form" }, form);
  node.addEventListener("keydown", (event) => { if (event.key === "Escape") { event.preventDefault(); close(); } });
  for (const input of [name, folder, variable]) {
    input.addEventListener("input", () => update());
    input.addEventListener("keydown", (event) => { if (event.key === "Enter" && !event.isComposing) { event.preventDefault(); save(); } });
  }
  secret.addEventListener("change", () => update());
  const kept = () => name.value.trim();
  const nameProblem = () => {
    const n = kept().toLowerCase();
    const taken = (state.data.accounts || []).some((x) => x.account.kind === kind && x.account.id !== f.editing && x.account.name.toLowerCase() === n);
    return n && taken ? trf("A {provider} account named “{name}” already exists.", { provider, name: kept() }) : null;
  };
  const variableKept = () => secretName(variable.value);
  const variableProblem = () => {
    const v = variableKept();
    if (!v) return null;
    if (!/^[A-Z_][A-Z0-9_]*$/.test(v) || v.length > 64) return tr("A variable's name uses capital letters, digits and _, and doesn't start with a digit.");
    if (RESERVED_SECRETS.includes(v) || v.startsWith("RTVELI_")) return trf("{name} is set by the system. Pick another variable.", { name: v });
    return null;
  };
  const ready = () => !f.saving && kept() && !nameProblem()
    && (f.folder || (secret.value && (kind !== "custom" || (variableKept() && !variableProblem()))));
  function update() {
    const problem = nameProblem();
    nameHelp.id = problem ? "account-name-error" : "account-name-help";
    nameHelp.className = problem ? "help error" : "help";
    nameHelp.textContent = problem || tr("Shown in chats when agents move to it.");
    folderButton.setAttribute("aria-pressed", String(f.folder));
    secretButton.setAttribute("aria-pressed", String(!f.folder));
    folderPart.hidden = !f.folder;
    secretPart.hidden = f.folder;
    const vProblem = variableProblem();
    variableHelp.className = vProblem ? "help error" : "help";
    variableHelp.textContent = vProblem || (variableKept() && variableKept() !== variable.value ? trf("Saved as {name}.", { name: variableKept() })
      : tr("The environment variable its program reads the token from."));
    saveButton.disabled = !ready();
    saveButton.textContent = f.saving ? tr("Saving…") : a ? tr("Save") : tr("Add");
    error.textContent = f.error || "";
    error.hidden = !f.error;
  }
  async function save() {
    if (!ready()) return;
    const signIn = f.folder ? { kind: "folder", path: folder.value.trim() }
      : { kind: "secret", secret: Number(secret.value), ...(kind === "custom" ? { variable: variableKept() } : {}) };
    const body = { command: "save_account", kind, name: kept(), sign_in: signIn };
    if (f.editing != null) body.id = f.editing;
    f.saving = true;
    f.error = null;
    update();
    let answer;
    try {
      answer = await command(body);
    } catch (err) {
      f.saving = false;
      f.error = err.message;
      update();
      refresh();
      return;
    }
    const id = answer.outcome?.AccountSaved;
    if (f.adding && f.folder && id != null) {
      // Not closed: it shows how to sign in to the new folder, once the state has it.
      f.signingIn = id;
      f.savedName = kept();
      f.step(state.data);
    } else {
      accountForm = null;
    }
    render();
    refresh();
  }
  // The sign-in step, drawn again only when what it says changes, so Copy's "Copied" stays.
  f.step = (data) => {
    const saved = (data.accounts || []).find((x) => x.account.id === f.signingIn);
    const cmd = saved?.sign_in_command;
    const shown = cmd ? cmd.command : "";
    if (f.shown === shown) return;
    f.shown = shown;
    node.replaceChildren(
      el("strong", {}, trf("Sign in to “{name}”", { name: saved?.account.name ?? f.savedName })),
      cmd ? signInCommand(cmd, kind) : null,
      el("p", { class: "help", id: "account-sign-in-note" }, tr("Sign in there before this account is needed: Rtveli moves to it only when an account before it hits its limit.")),
      el("div", { class: "secret-foot" }, el("button", { type: "button", class: "primary", id: "account-done", onclick: close }, tr("Done"))));
  };
  f.node = node;
  accountForm = f;
  update();
  render();
  name.focus();
}

// A provider's "Plan used" line: the account new sessions use, named when it's an added one.
function providerUsage(kind) {
  const usage = planText(kind);
  if (!usage) return null;
  const inUse = accountInUse(kind);
  const account = inUse == null ? null : (state.data.accounts || []).find((s) => s.account.id === inUse)?.account.name;
  return el("div", { class: "plan-used", id: `provider-usage-${kind}` }, account
    ? trf("Plan used on “{account}”: {usage}", { account, usage }) : trf("Plan used: {usage}", { usage }));
}

function renderSettings(data) {
  const card = (...children) => el("div", { class: "settings-card" }, ...children);
  const section = (title, ...children) => el("section", {}, el("h3", {}, tr(title)), ...children);
  const people = data.people.map((p) => el("div", { class: "settings-row" }, avatar("person", p.id, p.name, 28),
    el("div", { class: "grow" }, el("strong", {}, p.id === data.me.id ? trf("{name} (you)", { name: p.name }) : p.name), el("div", { class: "note" }, p.role === "owner" ? tr("Owner") : tr("Member"))),
    isOwner() && p.id !== data.me.id ? removePersonButton(p) : null));
  const providers = Object.keys(PROVIDER_LABELS).map((kind) => {
    const on = data.agents.filter((a) => a.provider?.kind === kind).map((a) => a.name);
    const models = (data.models.find((m) => m.kind === kind)?.models || []).filter((m) => m.id !== "default").length;
    const listable = PROGRAMS.includes(kind);
    const loading = (data.loading_models || []).includes(kind);
    const right = loading ? el("span", { class: "note" }, tr("Asking…"))
      : models ? el("span", { class: "note" }, trn(models, "{n} model", "{n} models"))
      : listable && isOwner() ? el("button", { class: "ghost", onclick: () => run({ command: "load_models", provider: kind }) }, tr("List models")) : null;
    const checking = (data.checking || []).includes(kind);
    const check = (data.checks || []).find((c) => c.provider === kind);
    const checkButton = listable && isOwner()
      ? el("button", { class: "ghost", id: `provider-check-${kind}`, disabled: checking, onclick: () => run({ command: "check_provider", provider: kind }) }, check ? tr("Check again") : tr("Check sign-in")) : null;
    return el("div", { class: "settings-row", id: `provider-row-${kind}` }, el("span", { class: "tile" }, logo(kind, 18)),
      el("div", { class: "grow" }, el("strong", {}, providerLabel(kind)), el("div", { class: "note" }, on.length ? on.join(", ") : tr("No agents")),
        providerUsage(kind),
        checking ? el("div", { class: "note", id: `provider-checking-${kind}` }, tr("Checking…")) : check ? checkLine(check) : null), checkButton, right);
  });
  const parts = {
    general: () => [
      section(mark("Appearance"), card(
        el("div", { class: "settings-row" }, el("div", { class: "grow" }, el("strong", {}, tr("Theme")), el("div", { class: "note" }, tr("System follows your computer's light or dark setting."))),
          segmented("theme", [["system", tr("System")], ["light", tr("Light")], ["dark", tr("Dark")]], look.theme, (v) => setLook({ theme: v }))),
        el("div", { class: "settings-row" }, el("div", { class: "grow" }, el("strong", {}, tr("Text size")), el("div", { class: "note" }, tr("Large makes every word a little bigger."))),
          segmented("text-size", [["default", tr("Default")], ["large", tr("Large")]], look.text, (v) => setLook({ text: v }))),
        accentRow())),
      section(mark("Language"), card(
        el("div", { class: "settings-row" }, el("div", { class: "grow" }, el("strong", {}, tr("Language")), el("div", { class: "note" }, tr("The words of the page. More languages come as they're translated; what isn't yet stays English."))),
          segmented("language", [["", tr("Match the browser")], ...i18n.languages.map((l) => [l.id, l.name])], localStorage.getItem(LANGUAGE_KEY) || "", (v) => setLanguage(v))))),
      section(mark("Notifications"), card(notificationsRow())),
    ],
    workspace: () => [
      section(mark("Workspace"), card(el("div", { class: "settings-row" }, el("img", { class: "logo", src: logoSrc(), alt: "" }),
        el("div", { class: "grow" }, el("strong", {}, location.host), el("div", { class: "note" }, data.me.role === "owner"
          ? trf("You're {name}, an owner. Agents run on this server's plans.", { name: data.me.name })
          : trf("You're {name}, a member. Agents run on this server's plans.", { name: data.me.name })))),
        el("div", { class: "settings-row" }, el("div", { class: "grow note" }, tr("This browser forgets your invite link. Keep the link: you need it to sign in again.")),
          removeButton("sign-out", tr("Sign out"), tr("Sure? Press again"), () => { localStorage.removeItem(TOKEN_KEY); location.reload(); }, { id: "sign-out" })))),
      section(mark("People"), card(...people, isOwner() ? el("div", { class: "settings-row" }, el("button", { onclick: invite }, tr("Invite a teammate"))) : null)),
    ],
    providers: () => [accountsSection(data), section(mark("Providers"), card(...providers)), section(mark("Browser"), card(browserRow(data)))],
    secrets: () => secretsParts(data),
    skills: () => [section(mark("Skills"), card(...skills(data)))],
    memory: () => [section(mark("What every agent knows"), card(...memories(data)))],
    permissions: () => [section(mark("Permission rules"), card(...rules(data)))],
    webhooks: () => [section(mark("Webhooks"), card(...hooks(data)))],
    activity: () => activityParts(),
    about: () => [section("Rtveli", card(el("div", { class: "settings-row note" }, [tr("Rtveli, served by rtveli-server."), tr("Icons from Lucide (ISC)."), tr("Provider and app marks from Simple Icons (CC0), and Playwright's logo (© Microsoft, from playwright.dev, CC BY 4.0, cropped); they are their owners' trademarks.")].join(" "))))],
  };
  const tab = settingsTab();
  $("page").replaceChildren(el("h2", {}, tr(SETTINGS_TABS.find(([id]) => id === tab)[1])), ...parts[tab]().filter(Boolean));
}

// A choice of a few, as one row of buttons.
function segmented(id, options, value, pick) {
  return el("div", { class: "segmented", id, role: "group" }, options.map(([v, label]) => el("button", {
    type: "button", "aria-pressed": String(v === value), onclick: () => pick(v),
  }, label)));
}

// How this browser shows Rtveli: theme and text size, its own to remember.
const LOOK_KEY = "rtveli.look";
const look = (() => {
  try { return { theme: "system", text: "default", accent: "grape", ...JSON.parse(localStorage.getItem(LOOK_KEY) || "{}") }; } catch { return { theme: "system", text: "default", accent: "grape" }; }
})();
function applyLook() {
  const root = document.documentElement;
  if (look.theme === "system") delete root.dataset.theme; else root.dataset.theme = look.theme;
  if (look.text === "large") root.dataset.text = "large"; else delete root.dataset.text;
  if (look.accent && look.accent !== "grape") root.dataset.accent = look.accent; else delete root.dataset.accent;
  for (const img of document.querySelectorAll("img.logo")) img.src = logoSrc();
}
// Rtveli's mark in the theme's colours: a picture can't follow the page's chosen theme by itself.
function logoSrc() { return darkTheme() ? "/logo-dark.svg" : "/logo.svg"; }

// The accents Settings offers, as the desktop app's (`Accent` in prefs.rs), each with the fill its
// swatch shows: the light one, which reads in both appearances.
const ACCENTS = [["grape", mark("Grape"), "#7a31ca"], ["wine", mark("Wine"), "#b30069"], ["vine", mark("Vine"), "#007835"],
  ["amber", mark("Amber"), "#974c00"], ["sky", mark("Sky"), "#006a9d"], ["graphite", mark("Graphite"), "#585858"]];
function accentRow() {
  return el("div", { class: "settings-row" }, el("div", { class: "grow" }, el("strong", {}, tr("Accent")), el("div", { class: "note" }, tr("The colour of buttons, links and what's chosen."))),
    el("div", { class: "accents", role: "radiogroup", "aria-label": tr("Accent") }, ACCENTS.map(([id, name, fill]) => el("button", {
      type: "button", class: "accent-swatch", id: `accent-${id}`, role: "radio", title: tr(name), "aria-label": tr(name),
      "aria-checked": String(look.accent === id), style: `--swatch:${fill}`, onclick: () => setLook({ accent: id }),
    }))));
}
function setLook(change) {
  Object.assign(look, change);
  try { localStorage.setItem(LOOK_KEY, JSON.stringify(look)); } catch { /* kept for this visit */ }
  applyLook();
  render();
}
applyLook();

// Reading and being told. The open channel is read while this tab is in front; while it isn't,
// the browser notifies (when allowed) of agents' questions, approvals, and news once a turn is over.
function looking() {
  return document.visibilityState === "visible" && document.hasFocus();
}

function markRead() {
  markThreadRead();
  const channel = channelOf(state.channel);
  const last = state.view?.channel === state.channel ? state.view.messages.at(-1)?.id : null;
  if (!looking() || state.page || !channel?.unread || last == null || (state.marked[channel.id] ?? -1) >= last) return;
  state.marked[channel.id] = last;
  api("/api/command", { method: "POST", body: JSON.stringify({ command: "mark_read", channel: channel.id, message: last }) })
    .catch((e) => console.warn("could not mark read", e));
}
// The thread open in the pane, read as far as it's shown.
function markThreadRead() {
  const t = threadOf(state.thread);
  const last = t && state.threadView?.thread === t.id ? state.threadView.messages.at(-1)?.id : null;
  const key = `thread-${t?.id}`;
  if (!looking() || state.page || !t?.unread || !threadOpen() || last == null || (state.marked[key] ?? -1) >= last) return;
  state.marked[key] = last;
  api("/api/command", { method: "POST", body: JSON.stringify({ command: "mark_read", channel: t.channel, message: last, thread: t.id }) })
    .catch((e) => console.warn("could not mark read", e));
}
window.addEventListener("focus", markRead);
document.addEventListener("visibilitychange", markRead);

const NOTIFY_KEY = "rtveli-notify";
const canNotify = () => "Notification" in window;
const notifying = () => canNotify() && Notification.permission === "granted" && localStorage.getItem(NOTIFY_KEY) === "on";

function watch(data) {
  const w = state.watch;
  const alerts = [];
  const asked = new Set();
  for (const c of data.channels) {
    // Only owners may answer an agent only owners may ask, so only they hear of its questions,
    // as on the desktop.
    for (const p of c.permissions.filter((p) => !ownersOnlyFor(p.agent))) {
      const key = `${c.id}:${p.agent}:${p.request.title}`;
      if (!w.asked.has(key)) alerts.push({ channel: c.id, title: trf("{name} asks to", { name: agentName(p.agent) }), body: p.request.title });
      asked.add(key);
    }
    for (const n of (data.needs || []).filter((n) => n.kind === "page_site" && n.channel === c.id)) {
      const key = `${c.id}:${n.agent}:site: ${n.site}`;
      if (!w.asked.has(key)) {
        alerts.push({ channel: c.id, title: trf("{name} asks to open pages on {site}", { name: agentName(n.agent), site: n.site }),
          body: tr("In the browser panel, beside the chat. You can see what it does there.") });
      }
      asked.add(key);
    }
    // An agent asking for a secret: only owners can answer it.
    for (const n of (data.needs || []).filter((n) => n.kind === "secret" && n.channel === c.id && isOwner())) {
      const key = `${c.id}:secret:${n.message}`;
      if (!w.asked.has(key)) alerts.push({ channel: c.id, thread: n.thread ?? undefined, title: trf("{agent} asks for {secret}", { agent: agentName(n.agent), secret: n.name }), body: n.why });
      asked.add(key);
    }
    for (const n of (data.needs || []).filter((n) => n.kind === "browser" && n.channel === c.id)) {
      const key = `${c.id}:${n.agent}:browser: ${n.text}`;
      if (!w.asked.has(key)) {
        alerts.push({ channel: c.id, title: trf("{name} is waiting for you in the browser", { name: agentName(n.agent) }),
          body: n.text || tr("Finish there, then press Continue on the page.") });
      }
      asked.add(key);
    }
    // A thread's questions, and news in a thread once its turn is over: "Rusa in #harvest › Fix
    // CSV export". Opening one goes to the thread.
    for (const t of threadsIn(c.id)) {
      const where = trf("{name} in #{channel} › {thread}", { name: agentName(t.agent), channel: c.name, thread: t.title });
      for (const p of (t.permissions || []).filter((p) => !ownersOnlyFor(p.agent))) {
        const key = `${c.id}:${t.id}:${p.agent}:${p.request.title}`;
        if (!w.asked.has(key)) alerts.push({ channel: c.id, thread: t.id, title: where, body: trf("{name} asks to {what}", { name: agentName(p.agent), what: p.request.title }) });
        asked.add(key);
      }
      for (const n of (data.needs || []).filter((n) => n.thread === t.id && n.kind === "question" && !ownersOnlyFor(n.agent))) {
        const key = `${c.id}:${t.id}:question:${n.message}`;
        if (!w.asked.has(key)) alerts.push({ channel: c.id, thread: t.id, title: where, body: n.text || "" });
        asked.add(key);
      }
      const key = `thread-${t.id}`;
      const news = t.unread || 0;
      if (news > (w.unread.get(key) ?? 0)) w.pending.add(key);
      else if (!news) w.pending.delete(key);
      w.unread.set(key, news);
      if (w.pending.has(key) && !threadBusy(t)) {
        w.pending.delete(key);
        alerts.push({ channel: c.id, thread: t.id, title: where, body: t.summary || trn(news, "{n} new", "{n} new") });
      }
    }
    // The chat's own news: its count has its threads' in it, told of above.
    const unread = Math.max(0, (c.unread || 0) - threadsIn(c.id).filter((t) => !t.archived).reduce((sum, t) => sum + (t.unread || 0), 0));
    if (unread > (w.unread.get(c.id) ?? 0)) w.pending.add(c.id);
    else if (!unread) w.pending.delete(c.id);
    w.unread.set(c.id, unread);
    // Told once the turn is over, not each time an agent pauses.
    if (w.pending.has(c.id) && !busyIn(c).length) {
      w.pending.delete(c.id);
      const a = c.preview?.author;
      const who = a?.kind === "agent" || a?.kind === "person" ? a.name : "Rtveli";
      const from = c.kind === "group" ? trf("{name} in #{channel}", { name: who, channel: c.name }) : who;
      alerts.push({ channel: c.id, title: unread > 1 ? `${from} · ${trn(unread, "{n} new", "{n} new")}` : from, body: c.preview?.text || "" });
    }
  }
  // One alert per approval: lines running at once can wait at more than one in a run.
  const approvals = new Set();
  for (const wf of data.workflows) {
    for (const step of stepsWaiting(wf.run)) {
      const key = approvalKey(wf.run.id, step);
      if (!w.approvals.has(key)) {
        const channel = channelOf(wf.channel);
        alerts.push({ channel: wf.channel, title: trf("{name} needs your approval", { name: wf.name }),
          body: channel ? trf("Approve or reject it in #{channel}.", { channel: channel.name }) : tr("Approve or reject it.") });
      }
      approvals.add(key);
    }
  }
  w.asked = asked;
  w.approvals = approvals;
  // The first state only notes what's there.
  if (!w.primed) {
    w.primed = true;
    w.pending.clear();
    return;
  }
  if (looking() || !notifying()) return;
  for (const alert of alerts) {
    const shown = new Notification(alert.title, { body: alert.body, tag: alert.thread != null ? `rtveli-thread-${alert.thread}` : `rtveli-${alert.channel}` });
    shown.onclick = () => { window.focus(); if (alert.thread != null) openThread(alert.thread); else openChannel(alert.channel); shown.close(); };
  }
}

function notificationsRow() {
  const note = !canNotify() ? tr("This browser can't show notifications.")
    : Notification.permission === "denied" ? tr("Notifications are blocked for this site; allow them in the browser's site settings.")
    : notifying() ? tr("On: you're told when an agent asks, a workflow waits for approval, or an agent replies or fails, while this tab is in the background.")
    : tr("Off. Turn them on to be told when an agent needs you while this tab is in the background.");
  const toggle = async () => {
    if (notifying()) localStorage.setItem(NOTIFY_KEY, "off");
    else if ((await Notification.requestPermission()) === "granted") localStorage.setItem(NOTIFY_KEY, "on");
    render();
  };
  const button = canNotify() && Notification.permission !== "denied"
    ? el("button", { id: "notify-toggle", onclick: toggle }, notifying() ? tr("Turn off") : tr("Turn on")) : null;
  return el("div", { class: "settings-row" }, el("div", { class: "grow note" }, note), button);
}

// Skills: instructions used by starting a message with /name. Owners write them in a dialog.
function skills(data) {
  const out = [el("div", { class: "settings-row note" }, tr("Start a message with /name and the agents it goes to follow the skill's instructions, with the rest of the message as what it's for."))];
  for (const s of data.skills || []) {
    out.push(el("div", { class: "settings-row" }, el("code", {}, `/${s.name}`), el("span", { class: "grow note" }, s.description),
      isOwner() ? el("button", { class: "ghost", onclick: () => skillDialog(s) }, tr("Edit")) : null,
      isOwner() ? removeButton(`skill-${s.id}`, tr("Delete"), tr("Sure? Press again"), () => run({ command: "delete_skill", skill: s.id })) : null));
  }
  if (isOwner()) out.push(el("div", { class: "settings-row" }, el("button", { onclick: () => skillDialog(null) }, tr("New skill"))));
  return out;
}

function skillDialog(skill) {
  const name = el("input", { id: "skill-name", placeholder: "fix-tests", value: skill?.name || "" });
  const description = el("input", { id: "skill-description", placeholder: tr("Make the failing tests pass"), value: skill?.description || "" });
  const text = el("textarea", { id: "skill-text", rows: 6, placeholder: tr("Run the tests, find out why the failing ones fail, and fix the code…") });
  text.value = skill?.text || "";
  dialog(skill ? trf("Edit /{name}", { name: skill.name }) : tr("New skill"), [
    ...field(tr("Name"), name, tr("What follows the slash: lowercase letters, digits and dashes.")),
    ...field(tr("What it's for"), description),
    ...field(tr("Instructions"), text, tr("What the agents are asked to do.")),
  ], tr("Save"), async () => {
    const spec = { name: name.value, description: description.value, text: text.value };
    const command = skill ? { command: "update_skill", skill: skill.id, spec } : { command: "create_skill", spec };
    await api("/api/command", { method: "POST", body: JSON.stringify(command) });
    refresh();
    return true;
  });
}

// What agents remember: the team's notes, then each agent's. Agents add their own with their
// remember tool; owners add and forget them here.
function memories(data, only) {
  const notes = (data.memories || []).filter((m) => only === undefined || m.agent === only);
  const rows = notes.map((m) => {
    const agent = m.agent == null ? null : agentOf(m.agent);
    return el("div", { class: "settings-row" },
      agent ? agentFace(agent.id, 22) : el("span", { class: "tile everyone" }),
      el("div", { class: "grow" }, el("strong", {}, agent ? agent.name : tr("Team")), el("div", {}, m.text)),
      isOwner() ? removeButton(`memory-${m.id}`, tr("Forget"), tr("Sure? Press again"), () => run({ command: "forget", memory: m.id })) : null);
  });
  const out = only === undefined ? [el("div", { class: "settings-row note" }, tr("Each session starts with what the agent and the team remember. Agents keep facts here with their remember tool."))] : [];
  out.push(...(rows.length ? rows : [el("div", { class: "settings-row note" }, tr("Nothing yet."))]));
  if (isOwner()) {
    const whose = only === undefined ? el("select", { id: "memory-agent" }, el("option", { value: "" }, tr("Team")), data.agents.map((a) => el("option", { value: a.id }, a.name))) : null;
    const text = el("input", { id: only === undefined ? "memory-text" : "details-memory-text", placeholder: tr("We ship on Fridays"), class: "grow" });
    const add = async () => {
      const agent = only !== undefined ? only : whose.value ? Number(whose.value) : null;
      if (await run({ command: "remember", agent, text: text.value })) text.value = "";
    };
    text.addEventListener("keydown", (event) => { if (event.key === "Enter") { event.preventDefault(); add(); } });
    out.push(el("div", { class: "settings-row" }, whose, text, el("button", { class: "primary", onclick: add }, tr("Remember"))));
  }
  return out;
}

// Standing answers to agents' questions; owners add rules for every agent and remove any.
function rules(data, only) {
  const rows = (data.rules || []).filter((r) => only === undefined || r.agent == null || r.agent === only).map((r) => {
    const agent = r.agent == null ? null : agentOf(r.agent);
    return el("div", { class: "settings-row" },
      agent ? agentFace(agent.id, 22) : el("span", { class: "tile everyone" }),
      el("strong", {}, agent ? agent.name : tr("Every agent")),
      el("span", { class: r.allow ? "verdict yes" : "verdict no" }, r.allow ? tr("Allow") : tr("Refuse")),
      el("code", { class: "grow pattern" }, r.pattern),
      isOwner() ? removeButton(`rule-${r.id}`, tr("Remove"), tr("Sure? Press again"), () => run({ command: "remove_permission_rule", rule: r.id })) : null);
  });
  const out = only === undefined ? [el("div", { class: "settings-row note" }, tr("Rtveli answers questions these match without asking. A * matches anything: Run `cargo test*."))] : [];
  out.push(...(rows.length ? rows : [el("div", { class: "settings-row note" }, tr("No rules yet. Press “Always allow” when an agent asks, or add one here."))]));
  if (isOwner() && only === undefined) {
    const input = el("input", { id: "rule-pattern", placeholder: "Run `cargo test*", class: "grow" });
    const add = async (allow) => {
      if (await run({ command: "add_permission_rule", agent: null, pattern: input.value, allow })) input.value = "";
    };
    out.push(el("div", { class: "settings-row" }, input,
      el("button", { class: "primary", onclick: () => add(true) }, tr("Allow")),
      el("button", { class: "ghost", onclick: () => add(false) }, tr("Refuse"))));
  }
  return out;
}

$("search").addEventListener("input", () => state.data && renderSidebar(state.data));

// The side panes: the list beside the rail and the details beside the chat. Whether each shows
// is this browser's to remember. A narrow window floats the details over the chat.
const PANES_KEY = "rtveli.panes";
const panes = (() => {
  try { return { left: true, right: true, ...JSON.parse(localStorage.getItem(PANES_KEY) || "{}") }; } catch { return { left: true, right: true }; }
})();
let floating = false;
const narrow = () => window.innerWidth < 1100;
function setPane(side, open) {
  if (side === "right" && narrow()) floating = open;
  else panes[side] = open;
  try { localStorage.setItem(PANES_KEY, JSON.stringify(panes)); } catch { /* private windows keep it for the visit */ }
  if (state.data) render();
}
const rightShown = () => (narrow() ? floating : panes.right);
const togglePane = (side) => setPane(side, side === "left" ? !panes.left : !rightShown());
for (const node of document.querySelectorAll(".toggle-left")) node.addEventListener("click", () => togglePane("left"));
// With a thread open, the details come back in its place.
$("toggle-right").addEventListener("click", () => {
  if (!threadOpen()) return togglePane("right");
  state.thread = null;
  state.threadDraft = null;
  state.threadView = null;
  setPane("right", true);
});
$("topbar-find").addEventListener("click", () => togglePalette());
$("rail-market").addEventListener("click", () => openMarket());
// Help, beside the rail's ?: the shortcuts, the documentation, reporting a problem, What's new.
// The links are the desktop app's (`app/help.rs`).
const DOCS = "https://github.com/st3k0/rtveli#readme";
const ISSUES = "https://github.com/st3k0/rtveli/issues/new";
$("rail-help").addEventListener("click", (event) => {
  event.stopPropagation();
  railMenu($("rail-help"), [
    ["type", tr("Keyboard shortcuts"), () => shortcutsDialog()],
    ["book-open", tr("Documentation"), () => window.open(DOCS, "_blank", "noopener")],
    ["bug", tr("Report a problem"), () => window.open(`${ISSUES}?body=${encodeURIComponent(`Rtveli web client on ${navigator.userAgent}`)}`, "_blank", "noopener")],
    null,
    ["gift", tr("What's new"), () => whatsNew()],
  ]);
});
async function whatsNew() {
  try {
    const response = await fetch("/whats-new.md");
    dialog(tr("What's new"), [el("div", { id: "whats-new", class: "text whats-new" }, markdown(await response.text()))], "", null);
  } catch (e) { showError(e.message); }
}
// Whose workspace this is, at the foot of the rail: the server, who you are there, Settings.
$("workspace-menu").addEventListener("click", (event) => {
  event.stopPropagation();
  const me = state.data?.me;
  railMenu($("workspace-menu"), [
    ["server", me ? trf("{name} on {host}", { name: me.name, host: location.host }) : location.host, () => openSettings("workspace")],
    null,
    ["settings", tr("Workspace settings"), () => openSettings("workspace")],
    ["copy", tr("Copy the server's address"), () => copyText(location.origin, null)],
  ]);
});
$("find-key").textContent = /Mac|iPhone|iPad/.test(navigator.platform) ? "⌘K" : "Ctrl+K";
window.addEventListener("resize", () => { if (!narrow()) floating = false; if (state.data) renderPanes(state.data); });

let chatScroll = null;
function renderPanes(data) {
  // The board takes the list's place; it has room for every column then.
  // The board, the Marketplace and Usage take the list's place, and the whole width of the page.
  const wide = ["board", "market", "usage"].includes(state.page);
  // On a phone the workflow canvas takes the whole screen; its Back shows the list again.
  const phoneCanvas = state.page === "workflow" && window.innerWidth <= 720;
  $("sidebar").hidden = !panes.left || wide || phoneCanvas;
  $("page").classList.toggle("wide", wide);
  const open = panes.left && state.page !== "board";
  $("toggle-left").title = open ? tr("Hide the list (⇧⌘B)") : tr("Show the list (⇧⌘B)");
  $("toggle-left").setAttribute("aria-label", open ? tr("Hide the list") : tr("Show the list"));
  const view = state.view;
  const channel = !state.page && view ? channelOf(view.channel) : null;
  // A thread takes the details' place while it's open; in a narrow window it takes the chat's,
  // and the list folds to leave it the room.
  const thread = Boolean(channel) && threadOpen();
  const shown = Boolean(channel) && rightShown() && !thread;
  $("details").hidden = !shown;
  $("details").classList.toggle("floating", shown && narrow());
  $("toggle-right").setAttribute("aria-expanded", String(shown));
  if (shown) $("details-body").replaceChildren(...details(data, channel));
  // Back from the thread, the chat is where it was left.
  const replaced = thread && narrow();
  if (replaced) $("sidebar").hidden = true;
  if (replaced && !$("main").hidden) chatScroll = $("scroller").scrollTop;
  const back = !replaced && $("main").hidden;
  $("main").hidden = replaced;
  if (back && chatScroll != null) $("scroller").scrollTop = chatScroll;
  $("thread-pane").classList.toggle("full", thread && narrow());
  renderThreadPane(data);
}

// A part of the details, by its English title (mark it), which also keeps whether it's closed.
const detailsClosed = new Set();
function part(title, ...body) {
  const open = !detailsClosed.has(title);
  const head = el("button", { class: "part-head", "aria-expanded": String(open), onclick: () => {
    if (!detailsClosed.delete(title)) detailsClosed.add(title);
    renderPanes(state.data);
  } }, tr(title), icon(open ? "chevron-down" : "chevron-right", 13));
  return el("section", { class: "part" }, head, open ? body : null);
}
const fact = (name, text) => el("div", { class: "fact" }, icon(name, 15), el("span", {}, text));
const linkRow = (face, name, onclick, ...extra) => el("button", { class: "link-row", onclick }, face, el("span", { class: "grow" }, name), ...extra);

function details(data, channel) {
  const tasks = (match) => (data.tasks || []).filter((t) => t.status !== "done" && match(t));
  const taskList = (list) => list.map((t) => withMenu(linkRow(el("span", { class: `dot ${t.status === "review" ? "warn" : t.status === "doing" ? "info" : ""}` }), t.title, () => taskDialog(t)), () => taskMenu(t)));
  if (channel.kind === "direct") {
    const agent = agentOf(channel.members[0]);
    if (!agent) return [];
    const session = channel.sessions.find((s) => s.agent === agent.id);
    // Who it is and how it is, what it's for, and what can be done; then what it runs on, as the
    // desktop's details have them.
    const out = [el("div", { class: "details-card" },
      el("div", { class: "who" }, agentFace(agent.id, 48, agent.status),
        el("div", { class: "who-lines" }, el("div", { class: "who-name" }, agent.name), statusTag(agent.status))),
      agent.role ? el("p", { class: "note clamp" }, agent.role) : null,
      el("div", { class: "detail-buttons" },
        isOwner() ? el("button", { id: "edit-agent", onclick: () => agentDialog(agent) }, icon("pencil", 14), tr("Edit agent")) : null,
        el("span", { class: "grow" }), moreButton(channel))),
    el("section", { class: "part" }, el("div", { class: "part-title" }, tr("About")), el("div", { class: "fact-list" },
      fact("bot", agent.runs_on || ""),
      agent.folder ? el("div", { title: agent.folder }, fact("folder-open", agent.folder.split("/").filter(Boolean).slice(-2).join("/"))) : null,
      ...contextFacts(agent, session, channel.id),
      ...accessFacts(agent),
      agent.provider && planText(agent.provider.kind) ? fact("info", trf("Plan used: {usage}", { usage: planText(agent.provider.kind) })) : null))];
    if (agent.branch) {
      const base = agent.branch.base;
      out.push(part(mark("Branch"), branchPill(agent.branch),
        el("p", { class: "note" }, agent.branch.changes.files
          ? trn(agent.branch.changes.files, "{n} file changed since it forked from {base}.", "{n} files changed since it forked from {base}.", { base })
          : trf("Nothing changed since it forked from {base}.", { base })),
        agent.branch.pull_request ? el("p", { class: `note pull-state ${pullState(agent.branch.pull_request)[1]}`, id: "details-pull-request" },
          trf("Pull request #{number}: {state}", { number: agent.branch.pull_request.number, state: pullState(agent.branch.pull_request)[0] })) : null,
        el("button", { onclick: () => openChanges(agent.id) }, tr("Review changes"))));
    }
    const mine = tasks((t) => t.assignee === agent.id || t.channel === channel.id);
    if (mine.length) out.push(part(mark("Tasks"), ...taskList(mine)));
    out.push(...detailsThreads(channel));
    out.push(part(mark("Memory"), ...memories(data, agent.id)));
    out.push(part(mark("Permissions"), ...rules(data, agent.id)));
    return out;
  }
  const out = [el("div", { class: "details-card" },
    el("div", { class: "who" }, el("span", { class: "tile hero" }, icon("hash", 24)),
      el("div", { class: "who-lines" }, el("div", { class: "who-name" }, channel.name),
        el("div", { class: "note" }, trn(channel.members.length, "{n} agent", "{n} agents")))),
    el("p", { class: "note clamp" }, channel.topic || tr("No topic")),
    el("div", { class: "detail-buttons" },
      isOwner() ? el("button", { id: "edit-channel", onclick: () => channelDialog(channel) }, icon("pencil", 14), tr("Edit channel")) : null,
      el("span", { class: "grow" }), moreButton(channel)))];
  out.push(part(mark("Members"), ...(channel.members.length ? channel.members.map((id) => {
    const status = channel.sessions.find((s) => s.agent === id)?.status;
    const lead = channel.lead === id ? el("span", { class: "lead-badge", id: `lead-badge-${id}`, title: tr("Messages that mention nobody go to it.") }, tr("Lead")) : null;
    const compacting = channel.sessions.some((s) => s.agent === id && s.compacting);
    const member = linkRow(agentFace(id, 24, status), agentName(id), () => openChannel(agentOf(id)?.direct_channel), lead,
      el("span", { class: "note" }, compacting ? compactingLine() : statusWord(status)));
    return agentOf(id) ? withMenu(member, () => agentMenu(agentOf(id))) : member;
  }) : [el("p", { class: "note" }, tr("No agents here yet."))])));
  const here = tasks((t) => t.channel === channel.id);
  if (here.length) out.push(part(mark("Tasks"), ...taskList(here)));
  out.push(...detailsThreads(channel));
  const flows = data.workflows.filter((w) => w.channel === channel.id);
  if (flows.length) out.push(part(mark("Workflows"), ...flows.map((w) => linkRow(el("span", { class: "tile small" }, icon("workflow", 14)), w.name, () => openChannel(w.channel)))));
  return out;
}
// How an agent is, as a dot and a word in a tag.
const statusTag = (status) => el("span", { class: "status-tag" }, el("span", { class: `dot ${status === "ready" ? "ok" : busy(status) ? "info" : status === "stopped" ? "bad" : ""}` }), statusWord(status));

// The rest of what can be done with the chat, in a menu: pinning it, and saving it as Markdown.
function moreButton(channel) {
  return el("button", { class: "ghost icon", id: "details-more", title: tr("More"), "aria-label": tr("More"), "aria-haspopup": "menu", onclick: (event) => {
    event.stopPropagation();
    const box = event.currentTarget.getBoundingClientRect();
    closeMessageMenu();
    const pinned = isPinned(channel.id);
    messageMenu = el("div", { class: "message-menu", role: "menu", style: `right:${window.innerWidth - box.right}px;top:${box.bottom + 6}px;transform-origin:top right` },
      el("button", { type: "button", role: "menuitem", id: "details-pin", onclick: () => { closeMessageMenu(); pinChat(channel.id, !pinned); } }, icon(pinned ? "pin-off" : "pin", 15), pinned ? tr("Unpin") : tr("Pin")),
      el("button", { type: "button", role: "menuitem", id: "export-chat", onclick: () => { closeMessageMenu(); exportChat(channel); } }, icon("file", 15), tr("Export chat…")));
    document.body.append(messageMenu);
  } }, icon("ellipsis", 16));
}

// Save the chat as Markdown, as the server writes it.
async function exportChat(channel) {
    try {
      const response = await fetch(`/api/channels/${channel.id}/export`, { headers: { "Authorization": `Bearer ${state.token}` } });
      if (!response.ok) throw new Error((await response.json().catch(() => ({}))).error || trf("It answered {status}.", { status: response.status }));
      const url = URL.createObjectURL(new Blob([await response.text()], { type: "text/markdown" }));
      const link = el("a", { href: url, download: `${channel.name.replace(/[^\p{L}\p{N}-]+/gu, "_")}.md` });
      document.body.append(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch (e) {
      showError(e.message);
    }
}
const tokens = (n) => (n >= 1e6 ? `${(n / 1e6).toFixed(1)}M` : `${(n / 1e3).toFixed(1)}k`);

// Compacting an agent's context, as the desktop app does it: by hand, between turns.
const compactAgent = (agent, channel, thread) => run({ command: "compact_agent", channel, agent, ...(thread != null ? { thread } : {}) });
// Why its context can't be compacted in this session now, or null when it can, as the desktop's
// `compact_blocked`: in full for a button's help, or `briefly` for a menu.
function compactHeld(agent, session, briefly = false) {
  const name = agent.name;
  if (session?.compacting) return briefly ? tr("Already compacting") : trf("{name} is already compacting its context.", { name });
  if (busy(session?.status)) return briefly ? tr("Once its turn is over") : trf("{name} is working. It can compact once its turn is over.", { name });
  if (!session || session.status === "Idle" || session.status === "Stopped") return briefly ? tr("Nothing to compact yet") : trf("{name} has no conversation to compact here yet.", { name });
  return null;
}
const compactingLine = () => [el("span", { class: "mark spinner" }), " ", tr("Compacting its context")];
// How long ago, as the desktop's `ago()` says it: "just now", "3 min ago", "2 h ago", then the day.
function ago(at) {
  const minutes = Math.max(0, Math.floor((Date.now() - at) / 60000));
  if (minutes < 1) return tr("just now");
  if (minutes < 60) return trf("{n} min ago", { n: minutes });
  return minutes < 1440 ? trf("{n} h ago", { n: Math.floor(minutes / 60) }) : dayLabel(at);
}
// A count of tokens as the core and the desktop write it: 950, 24k, 1.2M.
function tokenCount(n) {
  if (n >= 1e6) {
    const tenths = Math.floor((n + 50000) / 100000);
    return tenths % 10 === 0 ? `${tenths / 10}M` : `${Math.floor(tenths / 10)}.${tenths % 10}M`;
  }
  return n >= 1000 ? `${Math.floor((n + 500) / 1000)}k` : String(n);
}
// A session's last compaction, in the desktop's words: "Compacted 3 min ago: 182k → 24k".
function compactedWords(agent, c) {
  const vars = { when: ago(c.at), provider: agent.provider ? providerLabel(agent.provider.kind) : agent.runs_on };
  const counted = c.before != null && c.after != null;
  if (counted) Object.assign(vars, { before: tokenCount(c.before), after: tokenCount(c.after) });
  if (c.how === "notes") return trf(counted ? "Started afresh with notes {when}: {before} → {after}" : "Started afresh with notes {when}", vars);
  if (c.how === "provider") return trf(counted ? "Compacted by {provider} by itself {when}: {before} → {after}" : "Compacted by {provider} by itself {when}", vars);
  return trf(counted ? "Compacted {when}: {before} → {after}" : "Compacted {when}", vars);
}
// The context's lines in an agent's details: how full it is with Compact now (owners), whether
// it's compacting, the last compaction, and when it compacts by itself.
function contextFacts(agent, session, channel) {
  const held = compactHeld(agent, session);
  const compact = isOwner() ? el("button", { type: "button", class: "ghost small", id: "about-compact", disabled: Boolean(held), title: held || tr("Shorten its context now, before its next turn"),
    onclick: () => compactAgent(agent.id, channel) }, tr("Compact now")) : null;
  const usage = session?.usage ? trf("Context: {used} / {size} tokens", { used: tokens(session.usage.used), size: tokens(session.usage.size) }) : null;
  return [
    usage || compact ? el("div", { class: "fact compact-row" }, icon("brain", 15), el("span", { class: "grow" }, usage || tr("Context")), compact) : null,
    session?.compacting ? el("div", { class: "fact", id: "about-compacting" }, compactingLine()) : null,
    session?.compacted ? fact("history", compactedWords(agent, session.compacted)) : null,
    // Why it won't compact by itself takes the place of when it would, as on the desktop.
    agent.compact_off ? el("div", { class: "fact muted", id: "about-compact-off" }, icon("info", 15), el("span", {}, agent.compact_off))
      : fact("clock", agent.compact_at == null ? tr("Never compacts by itself") : trf("Compacts by itself at {n}% full", { n: agent.compact_at })),
  ];
}

// What an agent may do without asking, and who may ask it, in its details when not the default,
// as the desktop says them; Full access in the warning colour.
function accessFacts(agent) {
  const full = agent.access === "full_access";
  return [
    full || agent.access === "workspace_only" ? el("div", { class: `fact${full ? " warn-text" : ""}`, id: "about-access" }, icon("shield-check", 15),
      el("span", {}, full ? tr("Access: Full access") : tr("Access: Workspace only"))) : null,
    agent.asked_by === "owners" ? el("div", { class: "fact", id: "about-asked-by" }, icon("users", 15), el("span", {}, tr("Only owners may ask it"))) : null,
  ];
}

function openChannel(id) {
  if (!id) return;
  if (id !== state.channel) {
    state.highlight = null;
    state.model = null;
    state.plan = false;
    state.several = null;
  }
  state.channel = id;
  swapDraft(id);
  state.page = null;
  $("hint").hidden = true;
  refresh();
}

// The channel the conversation last drew.
let renderedChannel = null;

function renderChannel(data, view) {
  if (!view) {
    $("title").textContent = tr("No channel yet");
    $("subtitle").textContent = isOwner() ? tr("Create an agent or a channel to begin.") : tr("The owner hasn't set anything up yet.");
    for (const id of ["messages", "asks", "members", "head-face"]) $(id).replaceChildren();
    asideCard.hidden = true;
    return;
  }
  const channel = channelOf(view.channel);
  if (!channel) return;
  const direct = channel.kind === "direct";
  const agent = direct ? agentOf(channel.members[0]) : null;
  $("head-face").replaceChildren(direct && agent ? agentFace(agent.id, 30, agent.status) : el("span", { class: "tile" }, icon("hash", 16)));
  $("title").textContent = channel.name;
  $("subtitle").textContent = direct ? [agent?.runs_on, statusWord(agent?.status)].filter(Boolean).join(" · ") : (channel.topic || tr("No topic"));
  $("head-branch").replaceChildren(...(direct && agent?.branch ? [el("button", { class: "pill-button", title: trf("Review {name}'s changes", { name: agent.name }), onclick: () => openChanges(agent.id) }, branchPill(agent.branch))] : []));
  const shown = channel.members.slice(0, 4);
  $("members").replaceChildren(...(direct ? [] : [el("span", { class: "stack", title: channel.members.map(agentName).join(", ") },
    shown.map((id) => agentFace(id, 24, channel.sessions.find((s) => s.agent === id)?.status)),
    channel.members.length > shown.length ? el("span", { class: "more" }, `+${channel.members.length - shown.length}`) : null)]));
  $("text").placeholder = $("text").dataset.listening ? tr("Listening…")
    : direct ? trf("Message {name}", { name: channel.name }) : trf("Message #{name}", { name: channel.name });
  $("route").textContent = routeText(channel);
  drawChip();

  const scroller = $("scroller");
  // Another channel opens at its latest message.
  const switched = renderedChannel !== view.channel;
  renderedChannel = view.channel;
  // While a thread has the chat's place, the chat keeps where it was.
  const atBottom = !$("main").hidden && (switched || scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 40);
  if (atBottom) seenCount = view.messages.length;
  drawJump(view.messages.length, atBottom);
  const list = blocks(view.messages);
  const said = saidOf(list, channel);
  // Each block, then the plan an agent made answering it, if any.
  // …and the threads started from it, a line each.
  const nodes = list.flatMap((b, i) => [actionable(block(b, channel), said[i]), plan(blockIds(b)), threadLines(blockIds(b))].filter(Boolean));
  if (view.earlier) {
    nodes.unshift(el("button", { type: "button", id: "earlier", class: "earlier", onclick: () => loadEarlier() }, icon("arrow-up", 14), tr("Earlier messages")));
  }
  if (!view.messages.length) nodes.push(welcome(channel, agent));
  nodes.push(...working(channel));
  $("messages").replaceChildren(...nodes);
  earlierWatch.disconnect();
  if ($("earlier")) earlierWatch.observe($("earlier"));
  if (atBottom) scroller.scrollTop = scroller.scrollHeight;
  // A search went to a message: show it once it's here.
  if (state.reveal) {
    const found = document.getElementById(`message-${state.reveal}`);
    if (found) {
      found.scrollIntoView({ block: "center" });
      state.reveal = null;
    } else if (view.earlier && view.messages.length && state.reveal < view.messages[0].id) {
      // Further back than what's held: bring everything back to it, then show it.
      loadEarlier(state.reveal);
    }
  }

  // An agent's question: a strip saying who asks across the top, the request and answers under it.
  $("asks").replaceChildren(...channel.permissions.map((p) => el("div", { class: "ask" },
    el("div", { class: "ask-head" }, icon("circle-alert", 14), agentFace(p.agent, 16), el("span", {}, trf("{name} asks to", { name: agentName(p.agent) }))),
    el("div", { class: "ask-body" },
      el("div", { class: "what" }, p.request.title),
      ownersOnlyFor(p.agent) ? ownersAnswer(p.agent, `ask-${p.agent}-owners`) : el("div", { class: "actions" }, p.request.options.map((option, i) => el("button", {
        class: i === 0 && option.kind.startsWith("allow") ? "primary" : null,
        onclick: () => run({ command: "answer_permission", channel: channel.id, agent: p.agent, option_id: option.id }),
      }, option.name)), isOwner() ? el("button", {
        class: "ghost",
        title: tr("Saves a rule: Rtveli says yes to this for it from now on, in every session."),
        onclick: () => run({ command: "add_permission_rule", agent: p.agent, pattern: p.request.title, allow: true }),
      }, trf("Always allow for {name}", { name: agentName(p.agent) })) : null)))),
  // An agent waiting in the person's browser: Continue is pressed on the page, not here.
  ...inBrowser(channel).map((n) => el("div", { class: "ask", id: `in-browser-${n.agent}` },
    el("div", { class: "ask-head" }, icon("circle-alert", 14), agentFace(n.agent, 16), el("span", {}, trf("{name} is waiting for you in the browser", { name: agentName(n.agent) }))),
    el("div", { class: "ask-body" },
      n.text ? el("div", { class: "said" }, n.text) : el("p", { class: "help" }, tr("Finish there, then press Continue on the page."))))),
  // An agent asking to open pages on a site in the desktop app's browser panel.
  ...pageSites(channel).map((n) => el("div", { class: "ask", id: `site-${n.agent}` },
    el("div", { class: "ask-head" }, icon("globe", 14), agentFace(n.agent, 16), el("span", {}, trf("{name} asks to open pages on {site}", { name: agentName(n.agent), site: n.site }))),
    el("div", { class: "ask-body" },
      el("p", { class: "help" }, tr("In the browser panel, beside the chat. You can see what it does there.")),
      ownersOnlyFor(n.agent) ? ownersAnswer(n.agent, `site-${n.agent}-owners`) : el("div", { class: "actions" },
        el("button", { class: "primary", id: `site-${n.agent}-once`, onclick: () => run({ command: "allow_site", channel: channel.id, agent: n.agent, site: n.site, allow: true, always: false }) }, tr("Allow this once")),
        isOwner() ? el("button", { id: `site-${n.agent}-always`, onclick: () => run({ command: "allow_site", channel: channel.id, agent: n.agent, site: n.site, allow: true, always: true }) }, trf("Always allow for {name}", { name: agentName(n.agent) })) : null,
        el("button", { class: "ghost", id: `site-${n.agent}-deny`, onclick: () => run({ command: "allow_site", channel: channel.id, agent: n.agent, site: n.site, allow: false, always: false }) }, tr("Don't allow")))))));
  $("stop").hidden = busyIn(channel).length === 0;
  drawAside();
}

// The history, grouped: day lines, your bubbles, each author's turn (tool calls folded into
// steps), and events.
const EVENTS = ["handoff", "workflow_step", "approval"];
const TURN_GAP = 10 * 60 * 1000;

// The messages a block shows.
function blockIds(b) {
  if (b.type === "day") return [];
  if (b.m) return [b.m.id];
  return (b.items || []).flatMap((item) => (item.steps ? item.steps.map((m) => m.id) : [item.m.id]));
}

// A message's plan: the tasks an agent's turn put up answering it, with where each stands now.
const PLAN_MARKS = { done: ["check", "yes", mark("Done")], review: ["circle-alert", "warn", mark("In review")], doing: ["rotate-ccw", "info", mark("Doing")], todo: ["square", "", mark("To do")] };
function plan(ids) {
  const tasks = (state.data.tasks || []).filter((t) => t.asked_in != null && ids.includes(t.asked_in));
  if (!tasks.length) return null;
  const done = tasks.filter((t) => t.status === "done").length;
  return el("div", { class: "card plan", id: `plan-${tasks[0].asked_in}` },
    el("div", { class: "plan-head" }, icon("list-todo", 14), el("span", { class: "label" }, tr("Plan")), el("span", { class: "note" }, trn(tasks.length, "{done} of {n} done", "{done} of {n} done", { done }))),
    tasks.map((t) => {
      const [glyph, tone, label] = PLAN_MARKS[t.status] || PLAN_MARKS.todo;
      return el("button", { type: "button", class: `plan-task ${t.status}`, id: `plan-task-${t.id}`, onclick: () => taskDialog(t) },
        el("span", { class: `mark ${tone}` }, icon(glyph, 14)), el("span", { class: "grow" }, `#${t.id} ${t.title}`),
        t.assignee != null ? agentFace(t.assignee, 16) : null, t.assignee != null ? el("span", { class: "note" }, agentName(t.assignee)) : null,
        el("span", { class: `status ${tone}` }, tr(label)));
    }));
}

function blocks(messages) {
  const out = [];
  let day = null, lastAt = 0;
  const key = (a) => `${a.kind}:${a.id ?? ""}`;
  for (const m of messages) {
    if (!day || !sameDay(day, m.at)) { day = m.at; out.push({ type: "day", label: dayLabel(m.at) }); }
    const last = out[out.length - 1];
    // Threads' reports in a row, whoever wrote them, are one block: a batch reads as one event.
    if (m.body.type === "thread_report") {
      if (last?.type === "reports") last.items.push({ m }); else out.push({ type: "reports", items: [{ m }] });
    } else if (EVENTS.includes(m.body.type) || m.author.kind === "system") out.push({ type: "event", m });
    else if (isMine(m)) out.push({ type: "mine", m });
    else {
      if (!(last?.type === "turn" && key(last.author) === key(m.author) && m.at - lastAt < TURN_GAP)) {
        out.push({ type: "turn", author: m.author, at: m.at, items: [] });
      }
      const items = out[out.length - 1].items;
      const tail = items[items.length - 1];
      if (m.body.type === "tool") {
        if (tail?.steps) tail.steps.push(m); else items.push({ steps: [m] });
      } else items.push({ m });
    }
    lastAt = m.at;
  }
  return out;
}

// What each block offers, as in the desktop app: copy and quote its words; ask again on an
// agent's latest turn while it rests; edit your latest message.
function saidOf(list, channel) {
  let lastTurn = -1;
  list.forEach((b, i) => { if (b.type === "turn" && b.author.kind === "agent") lastTurn = i; });
  const words = (m) => (m.body.type === "agent" || m.body.type === "user" ? m.body.text || "" : "");
  return list.map((b, i) => {
    if (b.type === "mine") {
      const text = words(b.m);
      return text.trim() ? { anchor: b.m.id, text, edit: text, reply: b.m.id, last: b.m.id, ids: [b.m.id] } : null;
    }
    if (b.type !== "turn") return null;
    const text = b.items.filter((item) => item.m).map((item) => words(item.m)).filter((t) => t.trim()).join("\n\n");
    const resting = b.author.kind === "agent" && !busy(channel.sessions.find((x) => x.agent === b.author.id)?.status);
    let retry = null;
    if (i === lastTurn && resting) {
      for (let j = i - 1; j >= 0; j--) if (list[j].type === "mine") { retry = words(list[j].m) || null; break; }
    }
    const first = b.items[0]?.m?.id ?? b.items[0]?.steps?.[0]?.id;
    // A reply answers the turn's last words.
    const reply = [...b.items].reverse().find((item) => item.m && words(item.m).trim())?.m.id ?? null;
    const lastItem = b.items[b.items.length - 1];
    const last = lastItem?.m?.id ?? lastItem?.steps?.[lastItem.steps.length - 1]?.id;
    return text || retry ? { anchor: first, text, retry, reply, last, ids: blockIds(b) } : null;
  });
}

// A message with its actions: a strip that shows on hover, and the same on a right-click.
function actionable(node, said) {
  if (!said) return node;
  const bar = el("div", { class: "actions-bar", id: `actions-${said.anchor}` }, ...messageActions(said).map(([name, label, act, off, id]) =>
    el("button", { type: "button", class: "ghost icon", id, title: off || label, "aria-label": label, disabled: Boolean(off), onclick: (event) => act(event.currentTarget) }, icon(name, 15))));
  const wrap = el("div", { class: "said" }, node, bar);
  wrap.addEventListener("contextmenu", (event) => { event.preventDefault(); openMessageMenu(said, event.clientX, event.clientY); });
  return wrap;
}

function messageActions(said) {
  const out = [];
  if (said.text) {
    out.push(["copy", tr("Copy"), (button) => copyText(said.text, button)]);
    out.push(["quote", tr("Quote"), () => quote(said.text)]);
  }
  if (said.reply != null) out.push(["reply", tr("Reply"), () => startReply(said.reply)]);
  const thread = threadAction(said);
  if (thread) out.push(thread);
  if (said.retry) out.push(["rotate-ccw", tr("Ask again"), () => send(said.retry)]);
  if (said.edit) out.push(["pencil", tr("Edit"), () => editDialog(said.anchor, said.edit)]);
  if (isOwner() && said.last != null) out.push(["git-branch", tr("Fork from here"), () => forkFrom(said.last)]);
  return out;
}

// Reply in thread: the thread with the agent the message went to (or its author), or Open thread
// once there is one. Off for a message that went to no agent.
function threadAction(said) {
  const channel = channelOf(state.channel);
  const m = channel && state.view?.messages.find((x) => x.id === (said.reply ?? said.anchor));
  if (!m || m.thread != null) return null;
  const id = `thread-${said.anchor}`;
  const agent = threadAgentFor(m, channel);
  if (agent == null) return ["messages-square", tr("Reply in thread"), () => {}, tr("Mention an agent to start a thread."), id];
  const open = (state.data.threads || []).find((t) => !t.archived && t.agent === agent && (said.ids || [m.id]).includes(t.parent));
  return open ? ["messages-square", tr("Open thread"), () => openThread(open.id), null, id]
    : ["messages-square", tr("Reply in thread"), () => replyInThread(m), null, id];
}

// A new chat with this one's agents and its history up to `message`, opened.
async function forkFrom(message) {
  const outcome = await run({ command: "fork_channel", channel: state.channel, message });
  if (outcome?.ChannelCreated) openChannel(outcome.ChannelCreated);
}

// The one agent the message being written goes to, for a model picked for it alone, as the
// desktop app works it out: the one it mentions, the direct chat's, the only one, the one a
// reply answers, or the lead.
function chipAgent(channel) {
  if (!channel) return null;
  const named = [...$("text").value.matchAll(/(?:^|[^\w-])@([A-Za-z][\w.-]*)/g)].map((m) => m[1].toLowerCase());
  if (named.includes("all")) return null;
  const mentioned = channel.members.filter((id) => named.includes((agentName(id) || "").toLowerCase()));
  if (mentioned.length > 1) return null;
  if (mentioned.length === 1) return mentioned[0];
  if (channel.members.length === 1) return channel.members[0];
  const r = state.replying?.channel === channel.id ? state.replying : null;
  if (r?.agent != null && channel.members.includes(r.agent)) return r.agent;
  return channel.lead ?? null;
}

// The models an agent's provider offers, as the server last heard.
function modelsOf(agent) {
  const kind = agent?.provider?.kind;
  return (state.data?.models || []).find((p) => p.kind === kind)?.models || [];
}

// The chip in the message box: which model answers this message; and whether it asks for a plan
// first.
function drawChip() {
  const channel = channelOf(state.channel);
  const group = channel?.kind === "group" && channel.members.length >= 2;
  const severalChip = $("several-chip");
  severalChip.hidden = !group;
  if (!group) state.several = null;
  severalChip.classList.toggle("picked", Boolean(state.several));
  severalChip.setAttribute("aria-pressed", String(Boolean(state.several)));
  severalChip.replaceChildren(icon("users", 13), el("span", {}, tr("Ask several")));
  const pick = $("several-pick");
  pick.hidden = !state.several;
  if (state.several && channel) {
    pick.replaceChildren(el("span", { class: "faint" }, tr("Ask at once:")), ...channel.members.map((id) => {
      const on = state.several.includes(id);
      return el("button", { type: "button", class: `chip ${on ? "picked" : ""}`, id: `several-${id}`, "aria-pressed": String(on), onclick: () => {
        const i = state.several.indexOf(id);
        if (i >= 0) state.several.splice(i, 1); else if (state.several.length < 3) state.several.push(id);
        drawChip();
      } }, agentFace(id, 16), el("span", {}, agentName(id)));
    }), el("span", { class: "faint" }, state.several.length < 2 ? tr("Pick two or three.") : trn(state.several.length, "Each of the {n} tries on its own.", "Each of the {n} tries on its own.")));
  }
  drawSteer();
  // In a thread: what's sent starts a thread with the one agent it goes to; never with Ask several.
  const threadChip = $("thread-chip");
  threadChip.hidden = !channel || !channel.members.length;
  const many = mentionsSeveral(channel);
  if (many) state.inThread = false;
  threadChip.disabled = many;
  threadChip.title = many ? tr("A thread is with one agent. Mention just one.") : trf("Start a thread with the agent this goes to; the chat stays free ({keys})", { keys: keyLabel("⇧⌘Return") });
  threadChip.classList.toggle("picked", Boolean(state.inThread));
  threadChip.setAttribute("aria-pressed", String(Boolean(state.inThread)));
  threadChip.replaceChildren(icon("messages-square", 13), el("span", {}, tr("In a thread")));
  const planChip = $("plan-chip");
  planChip.classList.toggle("picked", Boolean(state.plan));
  planChip.setAttribute("aria-pressed", String(Boolean(state.plan)));
  planChip.replaceChildren(icon("list-todo", 13), el("span", {}, tr("Plan first")));
  const chip = $("model-chip");
  const agent = agentOf(chipAgent(channelOf(state.channel)));
  chip.hidden = !agent;
  if (!agent) return;
  const label = state.model || tr("Its own model");
  chip.classList.toggle("picked", Boolean(state.model));
  chip.title = trf("Model: {model}", { model: label });
  chip.replaceChildren(icon("sparkles", 13), el("span", {}, label));
}

// The agents the message being written goes to, as the core routes it: those picked for Ask
// several, everyone for @all, those it mentions, or the one `chipAgent` finds.
function askedAgents(channel) {
  if (!channel) return [];
  if (state.several) return state.several;
  const named = [...$("text").value.matchAll(/(?:^|[^\w-])@([A-Za-z][\w.-]*)/g)].map((m) => m[1].toLowerCase());
  if (named.includes("all")) return channel.members;
  const mentioned = channel.members.filter((id) => named.includes((agentName(id) || "").toLowerCase()));
  if (mentioned.length) return mentioned;
  const one = chipAgent(channel);
  return one != null ? [one] : [];
}
// For a member: the agent only owners may ask that the message would reach (the direct chat's
// own, whatever's typed), or null. The core refuses it, so the box says so before Send.
function ownersOnlyIn(channel) {
  if (!channel || isOwner()) return null;
  const asked = channel.kind === "direct" ? channel.members.slice(0, 1) : askedAgents(channel);
  return asked.map(agentOf).find((a) => a?.asked_by === "owners") || null;
}
// For a member: whether `agent` is one only owners may ask. Its plans, questions, permissions
// and branch are the owners' to answer too, and its waiting work theirs to run.
const ownersOnlyFor = (agent) => agent != null && !isOwner() && agentOf(agent)?.asked_by === "owners";
// Where a card's answers would be, for a member and such an agent.
const ownersAnswer = (agent, id) => el("p", { class: "help owners-only", id }, trf("Only owners may answer {name}.", { name: agentName(agent) }));
// For a member: the agent only owners may ask among a workflow's steps, which running it would ask.
const flowOwnersOnly = (w) => agentOf((w.steps || []).map((s) => s.agent).find(ownersOnlyFor));

// The message box for a member and such an agent: in its direct chat, nothing can be written;
// elsewhere, Send waits until the message goes to someone else.
function drawOwnersOnly(channel) {
  const locked = ownersOnlyIn(channel);
  const shut = Boolean(locked) && channel.kind === "direct";
  $("text").disabled = shut;
  $("attach").disabled = shut;
  $("dictate").disabled = shut;
  if (shut) $("text").placeholder = trf("Only owners may ask {name}.", { name: locked.name });
  $("send").disabled = Boolean(locked);
  if (locked) {
    $("steer-send").disabled = true;
    $("aside-send").hidden = true;
  }
  return locked;
}

// Whether the message being written mentions more than one agent (or @all).
function mentionsSeveral(channel) {
  if (!channel) return false;
  const named = [...$("text").value.matchAll(/(?:^|[^\w-])@([A-Za-z][\w.-]*)/g)].map((m) => m[1].toLowerCase());
  return named.includes("all") || channel.members.filter((id) => named.includes((agentName(id) || "").toLowerCase())).length > 1;
}
$("thread-chip").addEventListener("click", () => {
  state.inThread = !state.inThread;
  if (state.inThread) state.several = null;
  drawChip();
  $("text").focus();
});
$("several-chip").addEventListener("click", () => {
  const channel = channelOf(state.channel);
  state.several = state.several ? null : (channel?.members || []).slice(0, 2);
  if (state.several) state.inThread = false;
  drawChip();
  $("text").focus();
});
$("plan-chip").addEventListener("click", () => {
  state.plan = !state.plan;
  drawChip();
  $("text").focus();
});
$("model-chip").addEventListener("click", (event) => {
  event.stopPropagation();
  const agent = agentOf(chipAgent(channelOf(state.channel)));
  if (!agent) return;
  closeMessageMenu();
  const pick = (model) => { state.model = model; closeMessageMenu(); drawChip(); $("text").focus(); };
  const own = agent.provider?.model ? trf("Its own ({model})", { model: agent.provider.model }) : tr("Its own");
  const models = modelsOf(agent);
  const box = $("model-chip").getBoundingClientRect();
  messageMenu = el("div", { class: "message-menu", role: "menu", id: "model-menu", style: `left:${box.left}px;bottom:${window.innerHeight - box.top + 6}px;transform-origin:bottom left` },
    el("div", { class: "menu-caption" }, tr("Model for this message"), el("small", {}, trf("{name} goes back to its own after it.", { name: agent.name }))),
    el("button", { type: "button", role: "menuitem", id: "model-own", onclick: () => pick(null) }, icon(state.model ? "sparkles" : "check", 15), own),
    models.length ? null : el("div", { class: "menu-caption" }, tr("Its models show once it has started here.")),
    models.map((m, i) => el("button", { type: "button", role: "menuitem", id: `model-${i}`, onclick: () => pick(m.id) },
      icon(state.model === m.id ? "check" : "sparkles", 15), m.name === m.id ? m.id : `${m.name} (${m.id})`)));
  document.body.append(messageMenu);
});
$("text").addEventListener("input", drawChip);

// Copies, and says so on the button for a moment. A page not served over https (or from this
// computer) has no clipboard: that, or the browser refusing, is said in the open form or the banner.
async function copyText(text, button) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const message = tr("The browser didn't allow copying.");
    if ($("dialog").open) $("dialog-error").textContent = message; else showError(message);
    return;
  }
  if (!button || button.dataset.copied) return;
  const was = [...button.childNodes];
  button.dataset.copied = "yes";
  // A button that is only an icon stays one; one with words says "Copied" too.
  const check = icon("check", 15);
  if (!button.classList.contains("icon")) check.style.verticalAlign = "-2px";
  button.replaceChildren(check, ...(button.classList.contains("icon") ? [] : [" ", tr("Copied")]));
  setTimeout(() => { button.replaceChildren(...was); delete button.dataset.copied; }, 1500);
}
function putInComposer(text) {
  $("text").value = text;
  $("text").focus();
  resize();
}
function quote(text) {
  const quoted = text.trim().split("\n").map((l) => `> ${l}`).join("\n");
  const rest = $("text").value.trim();
  putInComposer(rest ? `${quoted}\n\n${rest}` : `${quoted}\n\n`);
}
// Replies: what the message being written answers, shown over the box until it's sent or let go.
const QUOTE_CHARS = 200;
function authorName(author) {
  return author.kind === "agent" || author.kind === "person" ? author.name : author.kind === "system" ? "Rtveli" : tr("You");
}
function startReply(id) {
  const m = state.view?.messages.find((x) => x.id === id);
  if (!m) return;
  const words = (m.body.text || "").split(/\s+/).filter(Boolean).join(" ");
  const text = [...words].length > QUOTE_CHARS ? `${[...words].slice(0, QUOTE_CHARS).join("")}…` : words;
  state.replying = { message: id, author: authorName(m.author), text, channel: state.channel, agent: m.author.kind === "agent" ? m.author.id : null };
  drawReplying();
  keepDraftsSoon();
  $("text").focus();
}
function stopReplying() {
  state.replying = null;
  drawReplying();
  keepDraftsSoon();
}
function drawReplying() {
  const r = state.replying && state.replying.channel === state.channel ? state.replying : null;
  $("route").textContent = routeText(channelOf(state.channel));
  $("replying").hidden = !r;
  if (!r) return $("replying").replaceChildren();
  $("replying").replaceChildren(icon("reply", 14), el("strong", {}, trf("Replying to {name}", { name: r.author })), el("span", { class: "grow" }, r.text),
    el("button", { type: "button", class: "ghost icon", id: "replying-cancel", title: tr("Don't reply (Esc)"), "aria-label": tr("Don't reply"), onclick: stopReplying }, icon("x", 14)));
}
// Where what's being written goes: as the core routes it.
function routeText(channel) {
  if (!channel) return "";
  const locked = ownersOnlyIn(channel);
  if (locked) return trf("Only owners may ask {name}.", { name: locked.name });
  if (state.inThread) {
    if (mentionsSeveral(channel)) return tr("A thread is with one agent. Mention just one.");
    const agent = chipAgent(channel);
    return agent != null ? trf("Starts a thread with {name}. The chat stays free.", { name: agentName(agent) }) : tr("Mention an agent to start a thread.");
  }
  const target = steerTarget(channel);
  // As the desktop: the steering line only while it can steer, or on a workflow's step.
  const workflow = target != null ? stepWorkflow(channel, target) : null;
  if (target != null && (workflow || !steerBlock(channel, target))) {
    return workflow ? trf("{name} is on a step of “{workflow}”, so this waits its turn.", { name: agentName(target), workflow })
      : trf("{name} is working: Return puts this in the queue, {keys} adds it to the work under way, {thread} starts a thread.", { name: agentName(target), keys: keyLabel("⌘Return"), thread: keyLabel("⇧⌘Return") });
  }
  const r = state.replying?.channel === channel.id ? state.replying : null;
  if (channel.kind === "group" && r?.agent != null && channel.members.includes(r.agent)) {
    return trf("Goes to {name}, whose message it answers. Type @ to reach someone else.", { name: r.author });
  }
  return channel.kind === "direct" ? trf("Goes to {name}.", { name: channel.name })
    : channel.members.length === 0 ? tr("Nobody's here to answer yet.")
    : channel.lead != null ? trf("Goes to {name}, who leads. Type @ to reach someone else.", { name: agentName(channel.lead) })
    : channel.members.length === 1 ? trf("Goes to {name}. Type @ to reach someone else.", { name: agentName(channel.members[0]) })
    : tr("Type @ to ask an agent (@all for everyone) or to name a file.");
}

// Change your message in place. A dialog, so a re-render doesn't lose what's typed. Agents that
// already had it hear of the change at their next turn.
function editDialog(message, text) {
  const channel = state.channel;
  const words = el("textarea", { id: "edit-text", rows: 4 });
  words.value = text;
  dialog(tr("Edit your message"), [words, el("p", { class: "help" }, tr("Agents that already had it hear of the change at their next turn."))], tr("Save"), async () => {
    await api("/api/command", { method: "POST", body: JSON.stringify({ command: "edit_message", channel, message, text: words.value }) });
    refresh();
    return true;
  });
  words.focus();
}
const editedMark = (m) => (m.body.edited ? el("span", { class: "time edited", id: `edited-${m.id}`, title: trf("Changed {time}", { time: new Date(m.body.edited).toLocaleString(dateLocale()) }) }, tr("edited")) : null);
// A message that went into the turn an agent was on, as guidance, rather than waiting its turn.
// The agents who took it, as the core says.
function steeredMark(m) {
  const who = m.body.steered || [];
  if (!who.length) return null;
  // As the desktop says it: "Ada", "Ada and Bo", "Ada, Bo and Eka".
  const names = who.map((id) => agentOf(id)?.name ?? tr("an agent"));
  const last = names.pop();
  const name = names.length ? trf("{names} and {last}", { names: names.join(", "), last }) : last;
  const help = trn(who.length, "Added to what {name} was doing, without stopping it", "Added to what {name} were doing, without stopping it", { name });
  return el("span", { class: "time steered", id: `steered-${m.id}`, title: help },
    icon("corner-down-right", 12), trf("steered {name}", { name }));
}

// What a reply answers, above it; pressing it goes there, as a search does.
function replyQuote(m) {
  const r = m.body.reply_to;
  if (!r) return null;
  return el("button", { type: "button", class: "reply-quote", id: `quote-of-${m.id}`, title: trf("Go to {name}'s message", { name: r.author }),
    onclick: () => { state.highlight = r.message; state.reveal = r.message; refresh(); } },
  icon("reply", 12), el("strong", {}, r.author), el("span", {}, r.text));
}

async function send(text) {
  if (await run({ command: "send", channel: state.channel, text, attachments: [] })) refresh();
}

let messageMenu = null;
// A menu at a point: items are [icon, label, action, id?] (icon may be null), or null for a line.
// The desktop app has the same menus (`ui/context.rs`), whose keys are the ids.
function openMenu(items, x, y) {
  closeMessageMenu();
  messageMenu = el("div", { class: "message-menu", role: "menu", style: `left:${x}px;top:${y}px` },
    items.map((item) => item == null ? el("div", { class: "menu-line", role: "separator" })
      : el("button", { type: "button", role: "menuitem", id: item[3], disabled: Boolean(item[4]), title: item[4] || null, onclick: () => { closeMessageMenu(); item[2](); } }, item[0] ? icon(item[0], 15) : el("span", { class: "menu-gap" }), item[1])));
  document.body.append(messageMenu);
  // Kept inside the window.
  const box = messageMenu.getBoundingClientRect();
  if (box.right > innerWidth) messageMenu.style.left = `${Math.max(4, innerWidth - box.width - 4)}px`;
  if (box.bottom > innerHeight) messageMenu.style.top = `${Math.max(4, innerHeight - box.height - 4)}px`;
}
function openMessageMenu(said, x, y) {
  openMenu(messageActions(said).map(([name, label, act, off, id]) => [name, label, () => act(null), id && `menu-${id}`, off]), x, y);
}
// A right-click on `node` opens `items()` there.
function withMenu(node, items) {
  node.addEventListener("contextmenu", (event) => {
    event.preventDefault();
    event.stopPropagation();
    openMenu(items(), event.clientX, event.clientY);
  });
  return node;
}
// A menu beside a rail button.
function railMenu(button, items) {
  const box = button.getBoundingClientRect();
  openMenu(items, box.right + 6, box.top);
}
function closeMessageMenu() {
  messageMenu?.remove();
  messageMenu = null;
}
document.addEventListener("click", (event) => { if (messageMenu && !messageMenu.contains(event.target)) closeMessageMenu(); });
// Escape lets go of what's open or asking, wherever the focus is: a message's menu, the palette,
// a Remove button waiting for its second press.
document.addEventListener("keydown", (event) => {
  if (event.key !== "Escape") return;
  const open = Boolean(messageMenu) || palette.open || state.confirmRemove != null;
  closeMessageMenu();
  if (palette.open) closePalette();
  if (state.confirmRemove != null) confirmRemove(null);
  // Then an open thread closes (in a narrow window: back to the chat), unless the Escape was
  // someone's typing.
  if (!open && !$("dialog").open && !typing(event.target) && threadOpen()) closeThread();
});

function block(b, channel) {
  switch (b.type) {
    case "day": return el("div", { class: "day" }, b.label);
    case "mine": return tag(el("div", { class: "mine" }, replyQuote(b.m), b.m.body.text ? el("div", { class: "bubble" }, b.m.body.text) : null,
      files(b.m.body.attachments), el("span", { class: "time-row" }, steeredMark(b.m), editedMark(b.m), el("span", { class: "time", title: new Date(b.m.at).toLocaleString(dateLocale()) }, clock(b.m.at)))), b.m);
    case "event": return tag(event(b.m), b.m);
    case "reports": return reportsBlock(b.items.map((item) => item.m));
    default: {
      const a = b.author;
      const face = a.kind === "agent" ? agentFace(a.id, 32) : a.kind === "person" ? avatar("person", a.id, a.name, 32) : avatar("person", 0, "?", 32);
      const name = a.kind === "agent" || a.kind === "person" ? a.name : tr("Someone at the server");
      // What the turn spent, once it ended.
      const entries = b.items.flatMap((item) => (item.steps ? item.steps : [item.m]));
      const spent = entries.map((m) => m.spent).filter(Boolean).reduce((sum, s) => (sum ? addSpend(sum, s) : s), null);
      // A turn given a model of its own says which.
      const model = entries.map((m) => m.model).filter(Boolean).pop();
      return el("div", { class: "turn" }, face, el("div", { class: "turn-body" },
        el("div", { class: "turn-head" }, el("span", { class: "who" }, name), el("span", { class: "time", title: new Date(b.at).toLocaleString(dateLocale()) }, clock(b.at)),
          spent ? el("span", { class: "time spent", title: tr("What this turn spent") }, spendLabel(spent)) : null,
          model ? el("span", { class: "time answered-by", title: tr("A model picked for this message, instead of the agent's own") }, trf("answered by {model}", { model })) : null),
        b.items.map((item) => (item.steps ? steps(item.steps) : tag(entry(item.m, channel), item.m)))));
    }
  }
}

// A message's element, findable by its id, and marked when a search went to it.
function tag(node, m) {
  node.id = `message-${m.id}`;
  if (state.highlight === m.id) node.classList.add("marked");
  return node;
}

function entry(m, channel) {
  const body = m.body;
  switch (body.type) {
    case "agent": return markdown(body.text, channel.streaming.includes(m.id));
    case "user": return el("div", { class: "theirs" }, replyQuote(m), body.text ? el("div", { class: "bubble", style: "align-self:flex-start" }, body.text) : null, files(body.attachments), body.steered?.length || body.edited ? el("span", { class: "time-row" }, steeredMark(m), editedMark(m)) : null);
    case "thought": return thought(m, channel);
    case "error": return el("div", { class: "oops" }, body.text);
    case "checkpoint": return checkpoint(m);
    case "question": return question(m, channel);
    case "secret_ask": return secretAsk(m, channel);
    case "plan": return planCard(m, channel);
    default: return el("div", { class: "note" }, body.text || "");
  }
}

// An agent's thinking: open while it arrives, then folded to a line that opens it again.
const thoughtsToggled = new Set();
function thought(m, channel) {
  const arriving = channel.streaming.includes(m.id);
  const open = arriving !== thoughtsToggled.has(m.id);
  return el("div", { class: "thought-box" },
    el("button", { class: "fold", type: "button", "aria-expanded": String(open), onclick: () => {
      if (!thoughtsToggled.delete(m.id)) thoughtsToggled.add(m.id);
      render();
    } }, arriving ? tr("Thinking") : tr("Thought"), icon(open ? "chevron-down" : "chevron-right", 12)),
    open ? el("div", { class: "thought" }, m.body.text) : null);
}

// A commit Rtveli made of an isolated agent's work after a turn; owners can take the branch back.
function checkpoint(m) {
  const c = m.body;
  const short = c.commit.slice(0, 7);
  const restore = () => dialog(tr("Restore to here?"), [el("p", {}, trf("{name}'s branch goes back to checkpoint {commit}. What it did after that is lost.", { name: m.author.name, commit: short }))], tr("Restore"), async () => {
    await api("/api/command", { method: "POST", body: JSON.stringify({ command: "restore_checkpoint", agent: m.author.id, commit: c.commit }) });
    refresh();
    return true;
  });
  return el("div", { class: "checkpoint" }, el("span", { class: "dot" }), el("span", {}, tr("Checkpoint"), " ", el("code", {}, short)),
    el("span", { class: "note" }, trn(c.files, "{n} file", "{n} files")),
    el("span", { class: "plus" }, `+${c.insertions}`), el("span", { class: "minus" }, `−${c.deletions}`),
    isOwner() && m.author.kind === "agent" ? el("button", { class: "ghost", onclick: restore }, tr("Restore to here")) : null);
}

const STATUS = { pending: mark("pending"), in_progress: mark("running"), completed: mark("done"), failed: mark("failed") };
const toolTitle = (call) => {
  const mcp = /^mcp__(.+?)__(.+)$/.exec(call.title || "");
  return mcp ? `${mcp[2]} · ${mcp[1]}` : (call.title || call.kind);
};
const runningCall = (c) => c.status === "pending" || c.status === "in_progress";

function steps(messages) {
  const calls = messages.map((m) => m.body);
  const first = messages[0].id;
  const open = calls.length === 1 || (calls.some(runningCall) !== toggled.has(first));
  const out = el("div", { class: "steps" });
  if (calls.length > 1) {
    const failed = calls.filter((c) => c.status === "failed").length;
    const [state_, cls] = calls.some(runningCall) ? [tr("running"), "running"] : failed ? [trn(failed, "{n} failed", "{n} failed"), "failed"] : [tr("done"), ""];
    out.append(el("button", { class: "steps-toggle", "aria-expanded": String(open), onclick: () => {
      if (!toggled.delete(first)) toggled.add(first);
      render();
    } }, icon(open ? "chevron-down" : "chevron-right", 14), el("span", { class: "steps-count" }, trn(calls.length, "{n} step", "{n} steps")),
    el("span", { class: "last" }, toolTitle(calls[calls.length - 1])), el("span", { class: `status ${cls}` }, state_),
    stepMark(calls.some(runningCall) ? "in_progress" : failed ? "failed" : "completed")));
  }
  messages.forEach((m, i) => {
    const call = calls[i];
    if (open) out.append(step(m, call, calls.length > 1));
    // File edits always show: they are the work.
    (call.edits || []).forEach((edit, e) => out.append(diff(edit, m.id, e)));
  });
  return out;
}

// One step; with what it was given and printed, it opens to show them (a failed one starts open).
const stepsToggled = new Set();
function step(m, call, inner) {
  const has = Boolean(call.input || call.output);
  const open = has && ((call.status === "failed") !== stepsToggled.has(m.id));
  const line = el(has ? "button" : "div", { class: `step${inner ? " inner" : ""}`, type: has ? "button" : null, "aria-expanded": has ? String(open) : null,
    onclick: has ? () => { if (!stepsToggled.delete(m.id)) stepsToggled.add(m.id); render(); } : null },
    stepMark(call.status), el("span", { class: "name" }, toolTitle(call)),
    el("span", { class: `status ${call.status === "failed" ? "failed" : ""}` }, tr(STATUS[call.status] || call.status)),
    has ? icon(open ? "chevron-down" : "chevron-right", 13) : null);
  if (!open) return line;
  return el("div", { class: "step-wrap" }, line, el("pre", { class: `step-details${inner ? " inner" : ""}` },
    call.input ? el("span", { class: "input" }, `$ ${call.input}\n`) : null,
    call.output ? el("span", { class: call.status === "failed" ? "output failed" : "output" }, call.output) : null));
}

// How a step went, as a mark that doesn't need its colour to be read: a check, a cross, a spinner
// while it runs, a ring while it waits. The desktop draws the same.
function stepMark(status) {
  if (status === "completed") return el("span", { class: "mark ok" }, icon("check", 14));
  if (status === "failed") return el("span", { class: "mark bad" }, icon("x", 14));
  if (status === "in_progress") return el("span", { class: "mark spinner" });
  return el("span", { class: "mark waiting" });
}

// Work handed to an agent (by another agent, or by a workflow's step): one card, who handed what
// to whom across its top and the task under it.
const handed = (head, task) => el("div", { class: "handed" }, el("div", { class: "handed-head" }, ...head), el("div", { class: "handed-body" }, task));

function event(m) {
  const body = m.body;
  const by = m.author.kind === "agent" || m.author.kind === "person" ? m.author.name : m.author.kind === "user" ? tr("Someone") : "Rtveli";
  switch (body.type) {
    case "handoff":
      return handed([m.author.kind === "agent" ? agentFace(m.author.id, 16) : null,
        el("span", {}, trf("{name} handed a task to {to}", { name: by, to: body.to.name })), agentFace(body.to.id, 16),
        body.branch ? el("span", {}, tr("with"), " ", el("code", {}, body.branch)) : null, el("span", { class: "time" }, clock(m.at))], markdown(body.task));
    case "workflow_step":
      return handed([el("span", {}, "✦"), el("span", {}, trf("{workflow} asked {name}", { workflow: body.workflow, name: body.to.name })), agentFace(body.to.id, 16)],
        markdown(body.text));
    case "approval":
      return el("div", { class: "event" }, approval(m, body.approved == null && (body.step != null ? waitsAt(body.run, body.step) : waitingRun(body.run))));
    case "error":
      return el("div", { class: "event" }, el("div", { class: "oops" }, body.text));
    case "attempts":
      return attemptsCard(m);
    default:
      return el("div", { class: "event" }, el("div", { class: "note" }, body.text || ""));
  }
}

// One request, several agents' goes at it, side by side; once all are done, keep one.
function attemptsCard(m) {
  const body = m.body;
  const running = body.attempts.some((a) => a.status === "running");
  const choosing = body.kept == null && !running && isOwner();
  const keptName = body.attempts.find((a) => a.agent.id === body.kept)?.agent.name;
  const head = keptName && body.by ? trf("{by} kept {name}'s", { by: body.by, name: keptName })
    : running ? tr("Each is trying on its own") : tr("Keep the one you like best");
  const keep = (agent, merge) => run({ command: "keep_attempt", channel: m.channel, message: m.id, agent, merge });
  const words = { running: tr("working"), done: tr("done"), failed: tr("stopped") };
  return el("div", { class: `card attempts ${choosing ? "waiting" : ""}`, id: `attempts-${m.id}` },
    el("div", { class: "label" }, icon("users", 14), el("strong", {}, tr("Asked of several")), el("span", { class: "state" }, head)),
    el("div", { class: "asked" }, body.text),
    el("div", { class: "attempt-columns" }, body.attempts.map((a) => {
      const kept = body.kept === a.agent.id;
      const answer = a.answer ? (a.answer.length > 600 ? `${a.answer.slice(0, 600)}…` : a.answer) : null;
      const facts = [
        a.changes ? el("span", {}, trn(a.changes.files, "{n} file", "{n} files")) : null,
        a.changes ? el("span", { class: "add" }, `+${a.changes.insertions}`) : null,
        a.changes ? el("span", { class: "remove" }, `−${a.changes.deletions}`) : null,
        a.spent ? el("span", {}, spendLabel(a.spent)) : null,
      ].filter(Boolean);
      return el("div", { class: `attempt ${kept ? "kept" : ""}`, id: `attempt-${m.id}-${a.agent.id}` },
        el("div", { class: "attempt-head" }, agentFace(a.agent.id, 20), el("strong", {}, a.agent.name),
          el("span", { class: `state ${a.status}` }, kept ? tr("kept") : words[a.status] || a.status)),
        answer ? markdown(answer) : el("div", { class: "faint" }, a.status === "running" ? tr("Working…") : tr("No answer")),
        facts.length ? el("div", { class: "facts" }, facts) : null,
        choosing && a.status === "done" ? el("div", { class: "actions" },
          el("button", { class: "primary", id: `attempt-${m.id}-${a.agent.id}-keep`, onclick: () => keep(a.agent.id, false) }, tr("Keep this one")),
          agentOf(a.agent.id)?.branch ? el("button", { id: `attempt-${m.id}-${a.agent.id}-merge`, onclick: () => keep(a.agent.id, true) }, tr("Keep and merge")) : null) : null);
    })));
}

// A looping run posts one approval card per pass, so the card's elements are keyed by its message;
// the run and the step go in the command. (Approvals posted before steps had ids name none: theirs
// is the step the run waits at.)
function approval(m, waiting) {
  const body = m.body;
  const step = body.step ?? waitingSteps(body.run)[0] ?? null;
  const card = el("div", { class: `card ${waiting ? "waiting" : ""}` }, el("div", { class: "label" }, `✦ ${trf("{workflow} asks you", { workflow: body.workflow })}`), markdown(body.text));
  if (body.approved === true) card.append(el("div", { class: "answer yes" }, tr("Approved")));
  else if (body.approved === false) {
    card.append(el("div", { class: "answer no" }, tr("Rejected")));
    if (body.note) card.append(el("div", { class: "approval-note", id: `approval-note-${m.id}` }, body.note));
  }
  else if (waiting && notingOn(body.run, step)) card.append(rejectRow(m.id, body.run, step));
  else if (waiting) card.append(approveButtons(m.id, body.run, step));
  else card.append(el("div", { class: "answer" }, tr("No longer waiting")));
  return card;
}

// Approve and Reject for a waiting approval, in the chat or (ids starting with `prefix`) on the
// workflow canvas. Reject opens the note, keeping one already written for this approval.
function approveButtons(key, runId, step, prefix = "", cls = "actions") {
  const sent = answering(runId, step);
  const reject = () => {
    if (!notingOn(runId, step)) state.rejecting = { run: runId, step, text: "" };
    render();
    $(`${prefix}reject-note-${key}`)?.focus({ preventScroll: true });
  };
  return el("div", { class: cls },
    el("button", { type: "button", class: "primary", id: `${prefix}approve-${key}`, disabled: sent, onclick: () => answerApproval(runId, step, true) }, tr("Approve")),
    el("button", { type: "button", id: `${prefix}reject-${key}`, disabled: sent, onclick: reject }, tr("Reject")));
}

// Rejecting with a note: the field takes the buttons' place. Its draft lives in `state.rejecting`,
// keyed by the approval's run and step, so the chat and the workflow canvas (whose ids start with
// `prefix`) show the same note; the focus is put back, so a refresh while typing loses neither.
function rejectRow(key, runId, step, prefix = "") {
  const id = `${prefix}reject-note-${key}`;
  const old = $(id);
  const typing = old && document.activeElement === old ? [old.selectionStart, old.selectionEnd] : null;
  const note = el("textarea", { id, class: "grow", rows: 1, placeholder: tr("What should change? (optional)"), "aria-label": tr("What should change? (optional)") });
  note.value = state.rejecting.text;
  // From one line to four as it fills.
  const grow = () => { note.rows = Math.min(4, Math.max(1, note.value.split("\n").length)); };
  grow();
  const cancel = () => {
    state.rejecting = null;
    render();
    $(`${prefix}reject-${key}`)?.focus({ preventScroll: true });
  };
  const send = () => answerApproval(runId, step, false, note.value.trim());
  note.addEventListener("input", () => { state.rejecting.text = note.value; grow(); });
  note.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      send();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      cancel();
    }
  });
  if (typing) {
    queueMicrotask(() => {
      if (!note.isConnected) return;
      note.focus();
      note.setSelectionRange(...typing);
    });
  }
  return el("div", { class: "actions reject-row" }, note,
    el("button", { class: "primary", id: `${prefix}reject-send-${key}`, onclick: send }, tr("Reject")),
    el("button", { class: "ghost", id: `${prefix}reject-cancel-${key}`, onclick: cancel }, tr("Cancel")));
}

// An agent's question for the people here: its answers to pick, or one to write (in a dialog, so
// a re-render doesn't lose it), and once answered, who said what.
function question(m, channel) {
  const q = m.body;
  const send = (answer) => run({ command: "answer_question", channel: channel.id, message: m.id, answer });
  const card = el("div", { class: `card question ${q.answer ? "" : "waiting"}`, id: `question-${m.id}` },
    el("div", { class: "label" }, q.answer ? tr("Asked") : tr("Asks you")), markdown(q.text));
  if (q.answer) {
    card.append(el("div", { class: "answer yes", id: `question-${m.id}-answered` }, trf("{name} answered:", { name: q.answer.by }), " ", el("span", { class: "said" }, q.answer.text)));
    return card;
  }
  const write = () => {
    const text = el("textarea", { id: "answer-text", rows: 3, placeholder: tr("Your answer") });
    dialog(tr("Answer"), [el("p", { class: "help" }, q.text), ...field(tr("Your answer"), text)], tr("Answer"), async () => {
      if (!text.value.trim()) throw new Error(tr("Type an answer first."));
      await api("/api/command", { method: "POST", body: JSON.stringify({ command: "answer_question", channel: channel.id, message: m.id, answer: text.value }) });
      refresh();
      return true;
    });
    text.focus();
  };
  const asker = m.author.kind === "agent" ? m.author.id : null;
  if (ownersOnlyFor(asker)) {
    card.append(ownersAnswer(asker, `question-${m.id}-owners`));
    return card;
  }
  card.append(el("div", { class: "actions" },
    (q.options || []).map((option, i) => el("button", { id: `question-${m.id}-option-${i}`, onclick: () => send(option) }, option)),
    el("button", { class: (q.options || []).length ? "ghost" : "primary", id: `question-${m.id}-write`, onclick: write }, (q.options || []).length ? tr("Write another answer…") : tr("Answer…"))));
  return card;
}

// An agent asks for a secret it needs. An owner sets it (for that agent, or every agent), keeps
// the readable one by that name for it, replaces that one, or says no; members see who asks and wait. Answered, it's one line, never the
// value. What's typed is a secret field, so it outlives the chat drawing again.
const secretAsks = { replacing: new Set(), every: new Set(), sending: new Set(), errors: new Map() };
function secretAsk(m, place) {
  const a = m.body;
  const agent = m.author.kind === "agent" ? m.author.name : tr("An agent");
  const key = `need-secret-${m.id}`;
  const head = el("div", { class: "secret-ask-head" }, trf("{agent} asks for {secret}", { agent, secret: "\u0000" }).split("\u0000")
    .flatMap((part, i) => (i ? [el("code", {}, a.name), part] : [part])));
  if (a.answer) {
    const me = a.answer.by === state.data.me.name;
    const line = a.answer.kept
      ? (me ? trf("You kept {secret} for {agent}.", { secret: a.name, agent }) : trf("{name} kept {secret} for {agent}.", { name: a.answer.by, secret: a.name, agent }))
      : a.answer.set
      ? (me ? trf("You set {secret} for {agent}.", { secret: a.name, agent }) : trf("{name} set {secret} for {agent}.", { name: a.answer.by, secret: a.name, agent }))
      : (me ? trf("You said no to {secret}.", { secret: a.name }) : trf("{name} said no to {secret}.", { name: a.answer.by, secret: a.name }));
    return el("div", { class: "note secret-asked", id: `${key}-answered` }, icon("key-round", 13), el("span", {}, line));
  }
  const card = el("div", { class: "card secret-ask waiting", id: key }, el("div", { class: "label" }, icon("key-round", 14), head), markdown(a.why));
  if (!isOwner()) {
    card.append(el("p", { class: "note" }, tr("Waiting for an owner.")));
    return card;
  }
  const kept = secretNamed(a.name);
  const replacing = secretAsks.replacing.has(m.id);
  const sending = secretAsks.sending.has(m.id);
  const error = secretAsks.errors.get(m.id);
  // "set" (with what's typed; replacing the one by that name, if any), "keep" or "no".
  const answer = async (kind) => {
    const value = kind === "set" ? secretValue(`${key}-value`) : null;
    if (kind === "set" && !value) return;
    const reply = kind !== "set" ? { kind }
      : { kind, value, ...(secretAsks.every.has(m.id) && !kept ? { every: true } : {}), ...(kept ? { replace: true } : {}) };
    secretAsks.sending.add(m.id);
    secretAsks.errors.delete(m.id);
    render();
    try {
      await command({ command: "answer_secret_ask", channel: place.id, message: m.id, answer: reply });
      dropSecret(`${key}-value`);
      secretAsks.replacing.delete(m.id);
      secretAsks.every.delete(m.id);
    } catch (e) {
      secretAsks.errors.set(m.id, e.message);
    }
    secretAsks.sending.delete(m.id);
    refresh();
  };
  const no = el("button", { class: "ghost", id: `${key}-no`, disabled: sending, onclick: () => answer("no") }, tr("No"));
  // Already kept, and readable: Keep lets the agent use it as it is; no field until Replace.
  if (kept && !kept.unreadable && !replacing) {
    const left = m.author.kind === "agent" && !scopeAllows(kept.scope, m.author.id);
    // Keeping it for an agent outside its scope widens who has it: the button says so, and isn't
    // the one Return or a quick press picks.
    card.append(el("p", { class: "note" }, trf("{secret} is already set ({hint}).", { secret: a.name, hint: kept.hint })),
      left ? el("p", { class: "note" }, trf("It's kept for {names}. Keep lets {agent} use it too.", { names: scopeWords(kept.scope)[0], agent })) : "",
      el("div", { class: "actions" },
        el("button", { class: left ? null : "primary", id: `${key}-keep`, disabled: sending, onclick: () => answer("keep") },
          left ? trf("Keep, and let {agent} use it", { agent }) : tr("Keep")),
        el("button", { id: `${key}-replace`, disabled: sending, onclick: () => { secretAsks.replacing.add(m.id); render(); secretFields.get(`${key}-value`)?.input.focus(); } }, tr("Replace")),
        no), error ? el("p", { class: "error", id: `${key}-error` }, error) : "");
    return card;
  }
  const setButton = el("button", { class: "primary", id: `${key}-set`, disabled: sending || !secretValue(`${key}-value`), onclick: () => answer("set") }, tr("Set"));
  const field = secretField(`${key}-value`, {
    placeholder: trf("Paste {secret}", { secret: a.name }),
    onEnter: () => answer("set"),
    onInput: () => { setButton.disabled = sending || !secretValue(`${key}-value`); },
  });
  const every = el("input", { type: "checkbox", id: `${key}-every`, onchange: (event) => { if (event.target.checked) secretAsks.every.add(m.id); else secretAsks.every.delete(m.id); } });
  every.checked = secretAsks.every.has(m.id);
  card.append(
    kept?.unreadable ? el("p", { class: "note warn-text" }, tr("Its saved value can't be read here. Paste it again.")) : "",
    field,
    // A new value for one by that name reaches everyone in its scope, and the agent that asked.
    el("p", { class: "note" }, !kept ? trf("Saved encrypted on the server, for {agent} only. {agent} gets it the next time it starts.", { agent })
      : kept.scope.kind === "all" ? tr("Every agent gets the new value.")
      : trf("Agents in its scope ({names}) get the new value too.", { names: scopeWords(kept.scope)[0] })),
    kept ? "" : el("label", { class: "secret-check" }, every, tr("Let every agent use it")),
    el("div", { class: "actions" }, setButton,
      replacing ? el("button", { class: "ghost", id: `${key}-cancel`, disabled: sending, onclick: () => { dropSecret(`${key}-value`); secretAsks.replacing.delete(m.id); render(); } }, tr("Cancel")) : no),
    error ? el("p", { class: "error", id: `${key}-error` }, error) : "");
  return card;
}

// An agent's plan: what it does and its steps, each with how far it got. While it waits, approve
// it, say what to change (it plans again), or discard it.
function planCard(m, channel) {
  const p = m.body;
  const waiting = p.state === "proposed";
  const by = p.by || "";
  const words = {
    proposed: [tr("Waiting for your approval"), "warn"], approved: [trf("Approved by {name}", { name: by }), "info"],
    revised: [trf("{name} asked for changes", { name: by }), ""], discarded: [trf("Discarded by {name}", { name: by }), ""],
    done: [tr("Carried out"), "ok"], stopped: [tr("Stopped before it was done"), "bad"],
  };
  const [word, tone] = words[p.state] || ["", ""];
  const steps = p.steps || [];
  const done = steps.filter((s) => s.status === "done").length;
  const answer = (value) => run({ command: "answer_plan", channel: channel.id, message: m.id, answer: value });
  const change = () => {
    const note = el("textarea", { id: "plan-note", rows: 3, placeholder: tr("What to change") });
    dialog(tr("Change the plan"), [el("p", { class: "help" }, p.text), ...field(tr("What to change"), note)], tr("Send changes"), async () => {
      if (!note.value.trim()) throw new Error(tr("Say what to change."));
      await api("/api/command", { method: "POST", body: JSON.stringify({ command: "answer_plan", channel: channel.id, message: m.id, answer: { kind: "edit", note: note.value } }) });
      refresh();
      return true;
    });
    note.focus();
  };
  return el("div", { class: `card plan ${waiting ? "waiting" : ""}`, id: `plan-${m.id}` },
    el("div", { class: "label" }, icon("list-todo", 14), el("strong", {}, tr("Plan")), el("span", { class: `state ${tone}`, id: `plan-${m.id}-state` }, word),
      steps.length && !waiting ? el("span", { class: "count" }, trf("{done} of {total} done", { done, total: steps.length })) : null),
    markdown(p.text),
    steps.length ? el("ol", { class: "plan-steps" }, steps.map((s, i) => el("li", { class: s.status, id: `plan-${m.id}-step-${i}` },
      el("span", { class: "mark" }, s.status === "done" ? icon("check", 13) : s.status === "running" ? el("span", { class: "dot info" }) : `${i + 1}.`),
      el("span", { class: "step" }, markdown(s.text))))) : null,
    waiting && ownersOnlyFor(m.author.kind === "agent" ? m.author.id : null) ? ownersAnswer(m.author.id, `plan-${m.id}-owners`)
    : waiting ? el("div", { class: "actions" },
      el("button", { class: "primary", id: `plan-${m.id}-approve`, onclick: () => answer({ kind: "approve" }) }, tr("Approve")),
      el("button", { id: `plan-${m.id}-change`, onclick: change }, tr("Change…")),
      el("button", { class: "ghost", id: `plan-${m.id}-discard`, onclick: () => answer({ kind: "discard" }) }, tr("Discard"))) : null);
}

// The agents here asking to open pages on a site in the desktop app's browser panel.
function pageSites(channel) {
  return (state.data?.needs || []).filter((n) => n.kind === "page_site" && n.channel === channel.id);
}

// The agents here waiting for the person in their browser, and what each asked: the core's needs.
function inBrowser(channel) {
  return (state.data?.needs || []).filter((n) => n.kind === "browser" && n.channel === channel.id);
}

// Agents that are busy but quiet: their avatar and a "working" bubble.
function working(channel) {
  const waiting = inBrowser(channel);
  const busyRows = busyIn(channel)
    .filter((s) => !s.streaming && !channel.permissions.some((p) => p.agent === s.agent) && !waiting.some((n) => n.agent === s.agent))
    .map((s) => el("div", { class: "working", id: s.compacting ? `compacting-${s.agent}` : null }, agentFace(s.agent, 32), el("div", { class: "bubble" },
      s.compacting ? el("span", { class: "mark spinner" }) : el("span", { class: "typing" }, el("i"), el("i"), el("i")),
      s.status === "Starting" ? trf("Starting {name}…", { name: agentName(s.agent) })
        : s.compacting ? [el("strong", {}, agentName(s.agent)), " · ", tr("Compacting its context")] : trf("{name} is working…", { name: agentName(s.agent) }),
      s.queued ? ` · ${trn(s.queued, "{n} more waiting", "{n} more waiting")}` : "")));
  // Agents that stopped mid-work twice and wait for someone to start them again.
  const stoppedRows = channel.sessions.filter((s) => s.status === "Stopped" && s.queued > 0)
    .map((s) => el("div", { class: "working", id: `stopped-${s.agent}` }, agentFace(s.agent, 32), el("div", { class: "bubble stopped" },
      icon("circle-alert", 14),
      s.queued === 1 ? trf("{name} stopped. What it was doing waits.", { name: agentName(s.agent) })
        : trn(s.queued, "{name} stopped. {n} thing waits.", "{name} stopped. {n} things wait.", { name: agentName(s.agent) }),
      ownersOnlyFor(s.agent) ? null : el("button", { type: "button", id: `restart-${s.agent}`, onclick: () => run({ command: "restart_agent", agent: s.agent, channel: channel.id }) },
        icon("rotate-ccw", 14), tr("Restart")))));
  // Agents whose work waits on a budget.
  const heldRows = channel.sessions.filter((s) => s.queued > 0 && agentOf(s.agent)?.held)
    .map((s) => el("div", { class: "working", id: `held-${s.agent}` }, agentFace(s.agent, 32), el("div", { class: "bubble held" },
      icon("chart-column", 14),
      `${agentOf(s.agent).held} ${trn(s.queued, "{n} thing waits.", "{n} things wait.")}`,
      isOwner() ? el("button", { type: "button", id: `continue-once-${s.agent}`, onclick: () => run({ command: "continue_once", agent: s.agent }) }, tr("Continue once")) : null)));
  // Agents paused with work waiting: it starts again when someone resumes them.
  const pausedRows = channel.sessions.filter((s) => agentOf(s.agent)?.paused && !busyIn(channel).includes(s))
    .map((s) => el("div", { class: "working", id: `paused-${s.agent}` }, agentFace(s.agent, 32), el("div", { class: "bubble held" },
      s.queued ? trn(s.queued, "{name} is paused. {n} thing waits.", "{name} is paused. {n} things wait.", { name: agentName(s.agent) })
        : trf("{name} is paused.", { name: agentName(s.agent) }),
      isOwner() ? el("button", { type: "button", id: `resume-${s.agent}`, onclick: () => run({ command: "pause_agent", agent: s.agent, paused: false }) }, tr("Resume")) : null)));
  return [...busyRows, ...threadRows(channel), ...heldRows, ...stoppedRows, ...pausedRows, ...channel.sessions.map((s) => queueList(channel, s)).filter(Boolean)];
}

// What waits for an agent here, first in line first: move it, run it now, or take it out.
function queueList(channel, session) {
  const items = session.waiting || [];
  if (!items.length) return null;
  const agent = agentOf(session.agent);
  // In a thread's pane, `channel` is the thread's place (threads.js), and the commands say which.
  const steer = (command, item, extra = {}) => run({ command, channel: channel.id, item, thread: channel.thread ?? undefined, ...extra });
  const from = (w) => w.kind === "handoff" && w.from ? trf("From {name}", { name: w.from })
    : w.kind === "resume" ? tr("Carrying on") : (w.from || tr("You"));
  const busy = session.status === "Working" || session.status === "Starting";
  // A member can't start an agent only owners may ask on anything: no Steer, no Run now.
  const locked = ownersOnlyFor(session.agent);
  // A person's message waiting can go into the turn under way, except a workflow's step.
  const onStep = busy ? stepWorkflow(channel, session.agent) : null;
  const steerHelp = onStep ? trf("{name} is on a step of “{workflow}”. Steering waits until it's done.", { name: agentName(session.agent), workflow: onStep })
    : trf("Add this to what {name} is doing now, without stopping it", { name: agentName(session.agent) });
  const pause = isOwner() && busy
    ? el("button", { type: "button", class: "ghost", id: `pause-${session.agent}`, title: agent?.paused ? null : tr("Let it finish this turn, then start nothing new until resumed"),
      onclick: () => run({ command: "pause_agent", agent: session.agent, paused: !agent?.paused }) }, agent?.paused ? tr("Resume") : tr("Pause"))
    : null;
  return el("div", { class: "queue", id: channel.thread != null ? `queue-${session.agent}-thread-${channel.thread}` : `queue-${session.agent}` },
    el("div", { class: "queue-head" }, agentFace(session.agent, 18),
      el("span", {}, trn(items.length, "{n} waits for {name}", "{n} wait for {name}", { name: agentName(session.agent) })), pause),
    items.map((w, i) => el("div", { class: "queue-item", id: `queued-${w.id}` },
      el("span", { class: "place" }, `${i + 1}.`),
      el("span", { class: "from" }, from(w)),
      el("span", { class: "preview", id: `queued-${w.id}-preview` }, w.preview),
      i > 0 ? el("button", { type: "button", class: "ghost icon", id: `queued-${w.id}-up`, title: tr("Sooner"), "aria-label": tr("Sooner"), onclick: () => steer("move_queued", w.id, { up: true }) }, icon("arrow-up", 14)) : null,
      i + 1 < items.length ? el("button", { type: "button", class: "ghost icon", id: `queued-${w.id}-down`, title: tr("Later"), "aria-label": tr("Later"), onclick: () => steer("move_queued", w.id, { up: false }) }, icon("arrow-down", 14)) : null,
      busy && w.kind === "message" && !locked ? el("button", { type: "button", class: "ghost", id: `queued-${w.id}-steer`,
        title: w.plan || w.model ? tr("Steering joins the work under way, so it can't plan first or use another model.") : steerHelp,
        disabled: Boolean(onStep || w.plan || w.model), onclick: () => steer("steer_queued", w.id) }, tr("Steer")) : null,
      locked ? null : el("button", { type: "button", class: "ghost", id: `queued-${w.id}-now`, title: tr("Stop what it's doing here and start this next"), onclick: () => steer("run_queued_now", w.id) }, tr("Run now")),
      el("button", { type: "button", class: "ghost icon", id: `queued-${w.id}-cancel`, title: tr("Take out of the queue"), "aria-label": tr("Take out of the queue"), onclick: () => steer("cancel_queued", w.id) }, icon("x", 14)))));
}

// A channel with nothing in it yet: who's here, and a card per agent that starts a message.
function welcome(channel, agent) {
  const members = channel.members.map(agentOf).filter(Boolean);
  const mentions = members.map((a) => `@${a.name}`).join(", ");
  // A member can't ask an agent only owners may ask: its chat says so, and that the owners' show here.
  const hint = channel.kind === "direct" && ownersOnlyIn(channel) ? trf("Only owners may ask {name}. What they ask shows here.", { name: channel.name })
    : channel.kind === "direct" ? trf("Ask {name} something.", { name: channel.name })
    : channel.lead != null ? trf("Write here and {name} takes it: it leads, and splits bigger work into tasks for the others. Or mention someone: {mentions}.", { name: agentName(channel.lead), mentions })
    : members.length ? trf("Mention an agent to ask them: {mentions}. They can hand work to each other here.", { mentions })
    : tr("No agents here yet.");
  return el("div", { class: "welcome" },
    el("div", { class: "heading" }, channel.kind === "direct" ? channel.name : `# ${channel.name}`),
    el("div", { class: "hint" }, hint),
    el("div", { class: "cards" }, members.map((a) => el("button", { class: "agent-card", type: "button", onclick: () => {
      const text = $("text");
      text.value = `${text.value.trimEnd()}${text.value.trim() ? " " : ""}@${a.name} `;
      text.focus();
      resize();
    } }, agentFace(a.id, 32), el("strong", {}, a.name), el("span", { class: "role" }, a.role || a.runs_on || "")))));
}

// Diffs: whole texts (compared line by line) or a patch's hunks.

const fullDiffs = new Set(), foldedDiffs = new Set();
function diff(edit, message, index) {
  const key = `${message}-${index}`;
  const lines = edit.diff ? patchLines(edit.diff)
    : edit.old_text == null ? (edit.new_text || "").replace(/\n$/, "").split("\n").map((l) => ["+", l])
    : textLines(edit.old_text, edit.new_text || "");
  const added = lines.filter((l) => l[0] === "+").length;
  const removed = lines.filter((l) => l[0] === "-").length;
  const full = fullDiffs.has(key), folded = foldedDiffs.has(key);
  const shown = full ? lines : lines.slice(0, 40);
  const flip = (set) => () => { if (!set.delete(key)) set.add(key); render(); };
  const head = el("div", { class: "path" },
    el("button", { type: "button", class: "ghost icon", "aria-expanded": String(!folded), title: folded ? tr("Show the changes") : tr("Fold the changes"), onclick: flip(foldedDiffs) }, icon(folded ? "chevron-right" : "chevron-down", 13)),
    // Files are on the server: their path is copied.
    withMenu(el("button", { type: "button", class: "path-name", title: trf("Copy {path}", { path: edit.path }), onclick: (event) => copyText(edit.path, null).then(() => { event.target.textContent = tr("Path copied"); }) }, edit.path.split("/").slice(-3).join("/")),
      () => [["copy", tr("Copy path"), () => copyText(edit.path, null)]]),
    el("span", {}, `+${added} −${removed}`));
  if (folded) return el("div", { class: "diff" }, head);
  return el("div", { class: "diff" }, head,
    shown.map(([kind, text]) => el("div", { class: `line ${kind === "+" ? "add" : kind === "-" ? "del" : ""}` }, `${kind === " " ? " " : kind} ${text}`)),
    lines.length > 40 ? el("button", { type: "button", class: "more", onclick: flip(fullDiffs) }, full ? tr("Show less") : trn(lines.length - shown.length, "… {n} more line", "… {n} more lines")) : null);
}

function patchLines(patch) {
  return patch.split("\n")
    .filter((l) => l && !l.startsWith("+++") && !l.startsWith("---") && !l.startsWith("\\"))
    .map((l) => (l.startsWith("@@") ? [" ", "⋯"] : [l[0] === "+" || l[0] === "-" ? l[0] : " ", l.slice(1)]));
}

// A longest-common-subsequence diff, enough for the edits agents make.
function textLines(before, after) {
  const a = before.split("\n"), b = after.split("\n");
  if (a.length * b.length > 250000) return b.map((l) => ["+", l]);
  const table = Array.from({ length: a.length + 1 }, () => new Array(b.length + 1).fill(0));
  for (let i = a.length - 1; i >= 0; i--) for (let j = b.length - 1; j >= 0; j--) {
    table[i][j] = a[i] === b[j] ? table[i + 1][j + 1] + 1 : Math.max(table[i + 1][j], table[i][j + 1]);
  }
  const out = [];
  let i = 0, j = 0;
  while (i < a.length || j < b.length) {
    if (i < a.length && j < b.length && a[i] === b[j]) { out.push([" ", a[i]]); i++; j++; }
    // Removed lines before added ones, as diffs read.
    else if (i < a.length && (j >= b.length || table[i + 1][j] >= table[i][j + 1])) out.push(["-", a[i++]]);
    else out.push(["+", b[j++]]);
  }
  return out.filter((l, k) => !(l[1] === "" && k === out.length - 1));
}

// Markdown, the safe subset: paragraphs, headings, lists and task lists, quotes, tables, code,
// bold, italics, and diagrams and maths drawn by the server. Built from text nodes and images.

function markdown(text, streaming) {
  const root = el("div", { class: `text${streaming ? " streaming" : ""}` });
  const blocks = text.split(/```/);
  // While a reply streams, its last line may be cut mid-word: maths ending where the text does
  // (`$x$` could still become `$x$y`, which isn't maths) waits for what comes next.
  const open = Boolean(streaming) && !/\s$/.test(text);
  blocks.forEach((block, index) => {
    if (index % 2 === 1) {
      const lang = (block.match(/^([a-z0-9]*)\n/i)?.[1] || "").toLowerCase();
      const code = block.replace(/^[a-z0-9]*\n/i, "");
      // Drawn once the fence is closed: one still arriving shows as code.
      const closed = index < blocks.length - 1;
      if (closed && lang === "mermaid") return root.append(diagramNode(code.replace(/\n$/, "")));
      if (closed && (lang === "math" || lang === "latex")) return root.append(mathNode(code, code.trim(), true, true));
      const copy = el("button", { type: "button", class: "ghost icon code-copy", title: tr("Copy code"), "aria-label": tr("Copy code") }, icon("copy", 14));
      copy.addEventListener("click", () => copyText(code, copy));
      root.append(el("div", { class: "code-wrap" }, el("pre", {}, el("code", {}, code)), copy));
      return;
    }
    const last = index === blocks.length - 1;
    mdText(root, block, open && last, Boolean(streaming) && last);
  });
  return root;
}

// Text between fences into `root`, paragraph by paragraph. `tail` when its end is where the streamed
// text ends so far, `growing` while the reply it ends is still arriving.
function mdText(root, text, tail, growing) {
  const paragraphs = text.split(/\n[ \t]*\n/);
  paragraphs.forEach((paragraph, at) => {
    const end = at === paragraphs.length - 1;
    let lines = paragraph.split("\n").filter((l) => l.trim());
    // A heading starts a paragraph of its own, as the desktop's Markdown draws it.
    while (lines.length && /^#{1,3}\s/.test(lines[0])) {
      const level = lines[0].match(/^#+/)[0].length;
      root.append(el(level === 1 ? "h2" : "h3", {}, ...inline(lines[0].replace(/^#+\s+/, ""), true, tail && end && lines.length === 1)));
      lines = lines.slice(1);
    }
    if (!lines.length) return;
    const tex = tail && end ? null : displayMath(lines);
    if (tex != null) {
      root.append(mathNode(lines.join("\n"), tex, true, true));
      return;
    }
    mdBlocks(root, lines, tail && end, growing && end);
  });
}

// The blocks of a paragraph's lines, read as rune-kit's Markdown (CommonMark and GitHub's tables
// and task lists) reads them: headings, quotes, tables, lists and text, each line in the first
// that takes it. Lists nest by indent; a quote holds Markdown of its own.
const LIST_ITEM = /^(\s*)([-*+]|(\d{1,9})[.)])\s+/;
const TABLE_RULE = /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/;
const QUOTE_LINE = /^ {0,3}>/;
const HEADING_LINE = /^ {0,3}#{1,3}\s/;

function mdBlocks(root, lines, tail, growing) {
  const ends = (k) => tail && k === lines.length - 1;
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (HEADING_LINE.test(line)) {
      const level = line.trim().match(/^#+/)[0].length;
      root.append(el(level === 1 ? "h2" : "h3", {}, ...inline(line.trim().replace(/^#+\s+/, ""), true, ends(i))));
      i++;
      continue;
    }
    if (QUOTE_LINE.test(line)) {
      // Consecutive `>` lines, and the plain lines carrying their text on.
      const quoted = [];
      while (i < lines.length && (QUOTE_LINE.test(lines[i]) || (quoted.length && !mdOpens(lines, i, true)))) {
        quoted.push(lines[i].replace(/^ {0,3}> ?/, ""));
        i++;
      }
      const quote = el("blockquote");
      mdText(quote, quoted.join("\n"), tail && i === lines.length, growing && i === lines.length);
      root.append(quote);
      continue;
    }
    // A table's header and rule, or while a reply arrives, a header that may be one: its last
    // paragraph, a row of two cells or more and what there is of the rule under it.
    let table = mdTableAt(lines, i);
    if (!table && growing && lines.length - i <= 2 && line.trim().startsWith("|") && mdCells(line).length >= 2
      && (i + 1 === lines.length || /^\s*\|[|:\- ]*$/.test(lines[i + 1]))) {
      const head = mdCells(line);
      const rule = i + 1 < lines.length ? mdCells(lines[i + 1]) : [];
      table = { head, align: head.map((_, k) => mdAlign(rule[k] || "")) };
    }
    if (table) {
      const headTail = ends(i);
      i += 2;
      // Rows run until a line starts another block: one without bars is a row of one cell.
      const rows = [];
      while (i < lines.length && !HEADING_LINE.test(lines[i]) && !QUOTE_LINE.test(lines[i]) && !LIST_ITEM.test(lines[i])) {
        rows.push({ cells: mdCells(lines[i]), tail: ends(i) });
        i++;
      }
      root.append(mdTable(table, headTail, rows));
      continue;
    }
    if (LIST_ITEM.test(line)) {
      const items = [];
      while (i < lines.length) {
        const item = LIST_ITEM.exec(lines[i]);
        if (item) items.push({ indent: item[1].replace(/\t/g, "    ").length, ordered: item[3] !== undefined, number: Number(item[3] ?? 1), text: lines[i].slice(item[0].length) });
        // A list item wrapped onto the next lines is one item.
        else if (!mdOpens(lines, i, false)) items[items.length - 1].text += ` ${lines[i].trim()}`;
        else break;
        i++;
      }
      root.append(...mdList(items, tail && i === lines.length));
      continue;
    }
    const p = el("p");
    const from = i;
    while (i < lines.length && (i === from || !mdOpens(lines, i, true))) {
      if (i > from) p.append(el("br"));
      p.append(...inline(lines[i], i === from, ends(i)));
      i++;
    }
    root.append(p);
  }
}

// Whether line `i` starts a block of its own rather than carrying on the text above: a heading, a
// quote, a table's header or a list item (one that interrupts a paragraph numbered from 1).
function mdOpens(lines, i, paragraph) {
  const line = lines[i];
  if (HEADING_LINE.test(line) || QUOTE_LINE.test(line) || mdTableAt(lines, i)) return true;
  const item = LIST_ITEM.exec(line);
  return Boolean(item) && (!paragraph || item[3] === undefined || item[3] === "1");
}

// A table's header at line `i`, with its rule below it: { head, align }, or null.
function mdTableAt(lines, i) {
  if (i + 1 >= lines.length || !lines[i].includes("|") || !TABLE_RULE.test(lines[i + 1])) return null;
  const head = mdCells(lines[i]), rule = mdCells(lines[i + 1]);
  return head.length === rule.length ? { head, align: rule.map(mdAlign) } : null;
}

// The cells of a `| a | b |` row, trimmed: the outer bars are optional, and `\|` is a bar in a cell.
function mdCells(line) {
  let s = line.trim();
  if (s.startsWith("|")) s = s.slice(1);
  if (s.endsWith("|") && !s.endsWith("\\|")) s = s.slice(0, -1);
  const cells = [""];
  for (let k = 0; k < s.length; k++) {
    if (s[k] === "\\" && s[k + 1] === "|") { cells[cells.length - 1] += "|"; k++; }
    else if (s[k] === "|") cells.push("");
    else cells[cells.length - 1] += s[k];
  }
  return cells.map((c) => c.trim());
}

// A column's alignment from its rule: `:--` (or none) the start, `--:` the end, `:-:` the middle.
function mdAlign(rule) {
  const right = rule.length > 1 && rule.endsWith(":");
  return rule.startsWith(":") && right ? "center" : right ? "right" : null;
}

// A table, scrolling sideways when it's wider than the message. Every row has the header's cells.
function mdTable({ head, align }, headTail, rows) {
  const last = head.length - 1;
  const cell = (tag, text, k, tail) => el(tag, { class: align[k] ? `align-${align[k]}` : null }, inline(text, true, tail && k === last));
  return el("div", { class: "table-wrap" }, el("table", {},
    el("thead", {}, el("tr", {}, head.map((text, k) => cell("th", text, k, headTail)))),
    rows.length ? el("tbody", {}, rows.map((row) => el("tr", {}, head.map((_, k) => cell("td", row.cells[k] ?? "", k, row.tail))))) : null));
}

// List items as lists: one indented under an item goes in a list inside it, and a change between
// bullets and numbers starts a new list. Numbers count on from the first, as the desktop's do.
function mdList(items, tail) {
  const out = [], levels = [];
  items.forEach((item, k) => {
    while (levels.length && item.indent < levels[levels.length - 1].indent) levels.pop();
    let top = levels[levels.length - 1];
    const nested = top && item.indent >= top.indent + 2;
    if (top && !nested && top.ordered !== item.ordered) {
      levels.pop();
      top = null;
    }
    if (!top || nested) {
      const list = item.ordered ? el("ol", { start: item.number === 1 ? null : item.number }) : el("ul");
      // A nested list goes in the item above it; every level has one by now.
      const parent = levels[levels.length - 1];
      if (parent) parent.li.append(list); else out.push(list);
      top = { indent: item.indent, ordered: item.ordered, list, li: null };
      levels.push(top);
    }
    top.li = mdItem(item.text, tail && k === items.length - 1);
    top.list.append(top.li);
  });
  return out;
}

// A list item; `[ ]` or `[x]` before its words makes it a task, its box shown and not pressed.
function mdItem(text, tail) {
  const task = /^\[([ xX])\]\s+/.exec(text);
  if (!task) return el("li", {}, inline(text, true, tail));
  const done = task[1] !== " ";
  return el("li", { class: "task" },
    el("span", { class: `task-box${done ? " done" : ""}`, role: "img", "aria-label": done ? tr("Checked") : tr("Not checked") }, done ? icon("check", 12) : null),
    inline(text.slice(task[0].length), true, tail));
}

// `*italic*` opens before a non-space and closes after one, so `2 * 3 * 4` stays text; `**bold**`
// is tried first.
const INLINE_PATTERN = /(`[^`]+`|\*\*[^*]+\*\*|\*[^\s*](?:[^*]*[^\s*])?\*|_[^_]+_|\[[^\]]+\]\(https?:\/\/[^)\s]+\)|https?:\/\/[^\s<>()\uE000]+[^\s<>().,;:!?'"\uE000]|@[\p{L}\p{N}_-]+)/gu;

// One line of a block's text; `first` when it starts the block (see `mathSpans`), `tail` when it
// ends a reply still streaming. Maths is drawn, not read as Markdown: the pattern looks past it,
// though bold, italics or a link may hold it, and a web address stops where maths starts.
function inline(text, first = true, tail = false) {
  const maths = mathSpans(text, first).filter((m) => !(tail && m[1] === text.length));
  const seen = maths.reduce((s, [a, b]) => s.slice(0, a) + "".repeat(b - a) + s.slice(b), text);
  return inlineRange(text, seen, maths, 0, text.length);
}

function inlineRange(text, seen, maths, from, to) {
  const parts = [];
  // Plain text, less the maths in it.
  const plain = (a, b) => {
    for (const [m, e] of maths) {
      if (e <= a || m >= b) continue;
      if (m > a) parts.push(text.slice(a, m));
      parts.push(mathNode(text.slice(m, e), mathTex(text.slice(m, e)), text.startsWith("$$", m), false));
      a = e;
    }
    if (a < b) parts.push(text.slice(a, b));
  };
  const inner = (a, b) => inlineRange(text, seen, maths, a, b);
  let last = from;
  for (const match of seen.slice(from, to).matchAll(INLINE_PATTERN)) {
    const at = from + match.index;
    if (at > last) plain(last, at);
    const token = text.slice(at, at + match[0].length);
    const end = at + token.length;
    const link = /^\[([^\]]+)\]\((.+)\)$/.exec(token);
    const agent = token.startsWith("@") ? state.data?.agents.find((a) => a.name === token.slice(1)) : null;
    if (token.startsWith("`")) parts.push(el("code", {}, token.slice(1, -1)));
    else if (token.startsWith("**")) parts.push(el("strong", {}, inner(at + 2, end - 2)));
    else if (link) parts.push(el("a", { href: link[2], target: "_blank", rel: "noopener noreferrer" }, inner(at + 1, at + 1 + link[1].length)));
    else if (token.startsWith("http")) parts.push(el("a", { href: token, target: "_blank", rel: "noopener noreferrer" }, token));
    else if (token.startsWith("@")) parts.push(agent ? el("button", { type: "button", class: "mention", onclick: () => openChannel(agent.direct_channel) }, token) : token);
    else parts.push(el("em", {}, inner(at + 1, end - 1)));
    last = end;
  }
  if (last < to) plain(last, to);
  return parts;
}

// Maths in Markdown, found by rune-kit's rules (its `markdown/parser/math.rs`, after OpenCode's
// `marked-parser.tsx`), so `$0.60 to $12.50`, `$5.00/$6.00` and `$HOME/$USER` stay text. The
// desktop draws with rune-kit, and the iOS app finds the same maths (`Present/Maths.swift`):
// change them together. Offsets are UTF-16 here and bytes there; the rules only look at ASCII.

const isAsciiAlnum = (c) => (c >= 48 && c <= 57) || (c >= 65 && c <= 90) || (c >= 97 && c <= 122);
const isAsciiSpace = (c) => c === 32 || c === 9 || c === 10 || c === 12 || c === 13;
const isAsciiPunct = (c) => (c >= 33 && c <= 47) || (c >= 58 && c <= 64) || (c >= 91 && c <= 96) || (c >= 123 && c <= 126);

// The inline maths in `text`, one line of a block (or several: maths never crosses a line), as
// [start, end] ranges of its source, delimiters included. `first` when the text starts the block,
// where CommonMark starts its text after an escape's backslash.
function mathSpans(text, first = true) {
  if (!text.includes("$") && !text.includes("\\(")) return [];
  // Code spans and links written out (`<https://…>`): never maths, and maths never reaches into
  // one. A bare web address is text here, as on the desktop.
  const opaque = [...text.matchAll(/`[^`]+`|<[A-Za-z][A-Za-z0-9+.-]{1,31}:[^\s<>]*>/g)].map((m) => [m.index, m.index + m[0].length]);
  let start = 0;
  if (first) {
    while (start < text.length && isAsciiSpace(text.charCodeAt(start))) start++;
    if (text.charCodeAt(start) === 92 && isAsciiPunct(text.charCodeAt(start + 1))) start++;
  }
  const found = [];
  mathScan(text, start, text.length, opaque, found);
  if (!found.length) return found;
  // Never across an emphasis or link's edge: only around one, or inside one.
  const marks = markupSpans(text, opaque);
  const apart = (a, b) => a[1] <= b[0] || b[1] <= a[0];
  const holds = (a, b) => a[0] <= b[0] && b[1] <= a[1];
  return found.filter((m) => marks.every((e) => apart(e, m) || holds(m, e) || holds(e, m)));
}

// rune-kit's `scan`: maths in s[start, end), skipping `opaque` (in order, never overlapping).
function mathScan(s, start, end, opaque, out) {
  let i = start, next = 0;
  // Every `\(` at `i` with `i + 2 <= noClose` has no `\)` before its line ends.
  let noClose = 0;
  while (i < end) {
    while (next < opaque.length && opaque[next][1] <= i) next++;
    if (next < opaque.length && opaque[next][0] <= i) { i = opaque[next][1]; continue; }
    if (i === start && mathEscaped(s, i)) { i++; continue; }
    const c = s.charCodeAt(i), n = s.charCodeAt(i + 1);
    let found = null;
    if (c === 92 && n === 40) {
      if (i + 2 > noClose) {
        const r = mathParenAt(s, i, end);
        if (r.stop !== undefined) noClose = r.stop;
        else found = r.end;
      }
    } else if (c === 92) {
      // An escape: the next character is text.
      i += isAsciiPunct(n) ? 2 : 1;
      continue;
    } else if (c === 36 && n === 36) found = mathDisplayAt(s, i, end);
    else if (c === 36) found = mathInlineAt(s, i, end);
    if (found !== null && !(next < opaque.length && opaque[next][0] < found)) {
      out.push([i, found]);
      i = found;
    } else if (c === 36) {
      // A run of `$` that opens nothing is text, all of it.
      while (i < end && s.charCodeAt(i) === 36) i++;
    } else i++;
  }
}

function mathEscaped(s, i) {
  let n = 0;
  while (i - n - 1 >= 0 && s.charCodeAt(i - n - 1) === 92) n++;
  return n % 2 === 1;
}

// `\(…\)` at `i`, on one line and not empty: { end }, with end null when empty; { stop } when no
// `\)` follows before the line or `end` does.
function mathParenAt(s, i, end) {
  let j = i + 2;
  while (j < end) {
    const c = s.charCodeAt(j);
    if (c === 10) return { stop: j };
    if (c === 92 && s.charCodeAt(j + 1) === 41) {
      for (let k = i + 2; k < j; k++) if (!isAsciiSpace(s.charCodeAt(k))) return { end: j + 2 };
      return { end: null };
    }
    j += c === 92 ? 2 : 1;
  }
  return { stop: j };
}

// `$$…$$` at `i`, on one line, its TeX not empty: its end.
function mathDisplayAt(s, i, end) {
  if (s.charCodeAt(i + 2) === 36) return null;
  let j = i + 2;
  while (j + 1 < end) {
    const c = s.charCodeAt(j);
    if (c === 10) return null;
    if (c === 92) {
      if (s.charCodeAt(j + 1) === 10) return null;
      j += 2;
    } else if (c === 36 && s.charCodeAt(j + 1) === 36) return j > i + 2 ? j + 2 : null;
    else j++;
  }
  return null;
}

// `$…$` at `i`: opened before a non-space and not after a letter or digit, closed on the same
// line after a non-space and not before a word character, with no `$` between. Its end.
function mathInlineAt(s, i, end) {
  if (i > 0 && isAsciiAlnum(s.charCodeAt(i - 1))) return null;
  if (i + 1 >= s.length) return null;
  const first = s.charCodeAt(i + 1);
  if (isAsciiSpace(first) || first === 36) return null;
  let j = i + 1;
  // Whether the TeX so far ends in a non-space (or an escaped character).
  let solid = false;
  while (j < end) {
    const c = s.charCodeAt(j);
    if (c === 10) return null;
    if (c === 92) {
      if (j + 1 >= end) return null;
      const n = s.charCodeAt(j + 1);
      if (n === 10) return null;
      solid = !isAsciiSpace(n);
      j += 2;
    } else if (c === 36) {
      const w = s.charCodeAt(j + 1);
      const word = isAsciiAlnum(w) || w === 95 || w >= 0x80;
      return solid && !word ? j + 1 : null;
    } else {
      solid = !isAsciiSpace(c);
      j++;
    }
  }
  return null;
}

// Where emphasis and links are, by CommonMark's rules for `*`, `_` and `~` runs, as the desktop's
// parser reads them: maths may not cross one's edge.
function markupSpans(text, opaque) {
  const out = [...text.matchAll(/\[[^\]]*\]\([^)\s]*\)/g)].map((m) => [m.index, m.index + m[0].length]);
  const space = (c) => /\s/u.test(c);
  const punct = (c) => /[\p{P}\p{S}]/u.test(c);
  const stack = [];
  let i = 0, next = 0;
  while (i < text.length) {
    while (next < opaque.length && opaque[next][1] <= i) next++;
    if (next < opaque.length && opaque[next][0] <= i) { i = opaque[next][1]; continue; }
    const ch = text[i];
    if (ch === "\\") { i += 2; continue; }
    if (ch !== "*" && ch !== "_" && ch !== "~") { i++; continue; }
    let j = i;
    while (j < text.length && text[j] === ch) j++;
    const before = i ? text[i - 1] : " ", after = j < text.length ? text[j] : " ";
    const left = !space(after) && (!punct(after) || space(before) || punct(before));
    const right = !space(before) && (!punct(before) || space(after) || punct(after));
    const opens = ch === "_" ? left && (!right || punct(before)) : left;
    const closes = ch === "_" ? right && (!left || punct(after)) : right;
    const k = closes ? stack.findLastIndex((d) => d.ch === ch) : -1;
    if (k >= 0) {
      out.push([stack[k].at, j]);
      stack.length = k;
    } else if (opens) stack.push({ ch, at: i });
    i = j;
  }
  return out;
}

// The TeX of inline maths as written: `$$…$$` keeps display style, the others text style.
function mathTex(raw) {
  if (raw.startsWith("$$")) return raw.slice(2, -2).trim();
  if (raw.startsWith("\\(")) return raw.slice(2, -2).trim();
  return raw.slice(1, -1).trim();
}

// The TeX of a paragraph that is one display equation, or null: `$$` (or `$`, `\[`) alone on its
// first line and its closer alone on its last, or one line that is a whole `$$…$$`.
function displayMath(lines) {
  if (lines.length === 1) {
    const t = lines[0].trim();
    return t.startsWith("$$") && mathDisplayAt(t, 0, t.length) === t.length ? t.slice(2, -2) : null;
  }
  const closer = { "$$": "$$", "$": "$", "\\[": "\\]" }[lines[0].trim()];
  if (!closer || lines.length < 3 || lines[lines.length - 1].trim() !== closer) return null;
  const body = lines.slice(1, -1).map((l) => l.trimStart());
  return body.some((l) => l.trim()) ? body.join("\n") : null;
}
// End of the maths rules.

// Diagrams and maths, drawn by the server (`POST /api/render`) as SVG and shown in an <img>, which
// keeps anything in the SVG inert. Until one is drawn, and when it can't be, its source shows.
// Each is fetched once per theme: `drawings` holds, by kind, source, style and theme, its object
// URL and size, null when it doesn't draw, or the promise of either while it's fetched. It keeps
// the last few hundred used; one let go gives back its URL, and is fetched again if shown again.
const drawings = new Map();
const DRAWINGS_KEPT = 300;
const drawQueue = [];
let drawingNow = 0;
// The server draws two at a time and says it's busy when made to wait too long.
const DRAW_AT_ONCE = 2;
// When the server said to wait (busy, or too many requests): nothing is asked before then.
let drawPausedUntil = 0;
let drawPauseTimer = null;
// Maths is drawn at 16 px to its em; it's set at KaTeX's 1.21 × the text around it.
const MATH_EM = 1.21 / 16;

function darkTheme() {
  return look.theme === "dark" || (look.theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
}
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => { if (look.theme !== "system") return; applyLook(); if (state.data) render(); });

// The drawing of `source`, or a promise of it.
function drawn(kind, source, display) {
  const dark = darkTheme();
  const key = JSON.stringify([kind, source, display, dark]);
  if (drawings.has(key)) {
    // Used again: the last to be let go.
    const kept = drawings.get(key);
    drawings.delete(key);
    drawings.set(key, kept);
    return kept;
  }
  const fetching = new Promise((resolve) => {
    drawQueue.push({ body: { kind, source, display, dark, format: "svg", scale: 1 }, tries: 0, resolve });
    pumpDrawings();
  }).then((got) => {
    // Not reached, or still busy after a few tries: not kept, so shown again it's asked again.
    if (drawings.get(key) === fetching) {
      if (got === undefined) drawings.delete(key);
      else keepDrawing(key, got);
    } else if (got) URL.revokeObjectURL(got.url);
    return got ?? null;
  });
  drawings.set(key, fetching);
  return fetching;
}

function keepDrawing(key, got) {
  drawings.delete(key);
  drawings.set(key, got);
  for (const [old, kept] of drawings) {
    if (drawings.size <= DRAWINGS_KEPT) break;
    // One still being fetched lets itself go when it comes.
    if (kept instanceof Promise) continue;
    drawings.delete(old);
    if (kept) URL.revokeObjectURL(kept.url);
  }
}

function pumpDrawings() {
  const wait = drawPausedUntil - Date.now();
  if (wait > 0) {
    if (!drawPauseTimer) drawPauseTimer = setTimeout(() => { drawPauseTimer = null; pumpDrawings(); }, wait);
    return;
  }
  while (drawingNow < DRAW_AT_ONCE && drawQueue.length) {
    const job = drawQueue.shift();
    drawingNow++;
    fetchDrawing(job.body).catch(() => undefined).then((got) => {
      drawingNow--;
      if (got && "retry" in got) {
        // Asked again after the wait the server gave (or one that doubles), first in line, and
        // nothing else is asked meanwhile.
        if (job.tries++ < 3) {
          drawPausedUntil = Math.max(drawPausedUntil, Date.now() + (got.retry ?? 2 ** job.tries) * 1000);
          drawQueue.unshift(job);
        } else job.resolve(undefined);
      } else job.resolve(got);
      pumpDrawings();
    });
  }
}

// One drawing: { url, width, height, baseline }; null when it doesn't draw; { retry: seconds }
// when the server said to wait; undefined when it should be asked for again another time.
async function fetchDrawing(body) {
  if (!state.token) return undefined;
  const response = await fetch("/api/render", { method: "POST", headers: { "Authorization": `Bearer ${state.token}`, "Content-Type": "application/json" }, body: JSON.stringify(body) });
  if (response.status === 429 || response.status === 503) {
    const after = parseFloat(response.headers.get("Retry-After"));
    return { retry: Number.isFinite(after) && after > 0 ? Math.min(after, 60) : null };
  }
  if (!response.ok) return response.status === 401 ? undefined : null;
  const url = URL.createObjectURL(await response.blob());
  const size = await new Promise((resolve) => {
    const image = new Image();
    image.onload = () => resolve([image.naturalWidth, image.naturalHeight]);
    image.onerror = () => resolve(null);
    image.src = url;
  });
  if (!size || !size[0] || !size[1]) {
    URL.revokeObjectURL(url);
    return null;
  }
  const baseline = parseFloat(response.headers.get("X-Baseline"));
  return { url, width: size[0], height: size[1], baseline: Number.isFinite(baseline) ? baseline : null };
}

// Shows `drawing` through `show` now, or once it's fetched; leaves the source when it can't be drawn.
function whenDrawn(drawing, show) {
  if (drawing instanceof Promise) drawing.then((d) => { if (d) show(d); });
  else if (drawing) show(drawing);
}

// Maths as written (`source`), drawn from `tex`: a block of its own, or in a line on its baseline.
function mathNode(source, tex, display, block) {
  const node = block ? el("div", { class: "math-block" }, el("pre", {}, el("code", {}, source))) : el("span", { class: "math" }, source);
  whenDrawn(drawn("math", tex, display), (d) => {
    const image = el("img", { src: d.url, alt: source, title: source, draggable: "false" });
    image.style.width = `${d.width * MATH_EM}em`;
    image.style.height = `${d.height * MATH_EM}em`;
    if (!block && d.baseline != null) image.style.verticalAlign = `${-(1 - d.baseline) * d.height * MATH_EM}em`;
    node.replaceChildren(image);
  });
  return node;
}

// A Mermaid diagram, with a button that copies its source.
function diagramNode(source) {
  const copy = el("button", { type: "button", class: "ghost icon code-copy", title: tr("Copy diagram source"), "aria-label": tr("Copy diagram source") }, icon("copy", 14));
  copy.addEventListener("click", () => copyText(source, copy));
  const code = el("pre", {}, el("code", {}, source));
  const node = el("div", { class: "code-wrap diagram" }, code, copy);
  whenDrawn(drawn("mermaid", source, false), (d) => {
    const image = el("img", { src: d.url, alt: source, width: d.width, height: d.height, draggable: "false" });
    code.replaceWith(image);
    node.classList.add("drawn");
  });
  return node;
}

// Drafts: what's being written stays with its chat. While another chat is open its words, what
// they answer and the files on them wait here; `composing` is the chat the message box holds now.
// They're kept in this browser too, by workspace (this server and you) and then chat, so a
// reload finds them; the server never sees them. Plan first, a model and Ask several are for one
// send and aren't kept.
const drafts = new Map();
let composing = null;
// Whitespace alone is no draft.
const hasDraft = (d) => Boolean(d && (d.text.trim() || d.replying || d.attaching.length));
const composerDraft = () => ({ text: $("text").value, replying: state.replying?.channel === composing ? state.replying : null, attaching: state.attaching });
// Where this workspace's drafts are kept, once they've been read.
let draftsKey = null;
let keepTimer = null;
function keepDrafts() {
  clearTimeout(keepTimer);
  keepTimer = null;
  if (!draftsKey || !state.data) return;
  // The open chat's words count too: they're in the box, not in `drafts`.
  const all = new Map(drafts);
  if (composing != null) all.set(composing, composerDraft());
  const kept = {};
  for (const [id, d] of all) {
    if (hasDraft(d) && channelOf(id)) kept[id] = { text: d.text, replying: d.replying, attaching: d.attaching };
  }
  try {
    if (Object.keys(kept).length) localStorage.setItem(draftsKey, JSON.stringify(kept));
    else localStorage.removeItem(draftsKey);
  } catch { /* storage is off here: drafts last for this visit */ }
}
// Not on every keystroke: once the typing pauses.
function keepDraftsSoon() {
  clearTimeout(keepTimer);
  keepTimer = setTimeout(keepDrafts, 2000);
}
addEventListener("beforeunload", keepDrafts);
addEventListener("pagehide", keepDrafts);
$("text").addEventListener("input", keepDraftsSoon);

// Signing out, or in as someone else in this tab: what one person was writing is kept for them,
// then nothing of it stays in the page for the next.
function leaveDrafts() {
  keepDrafts();
  forgetDrafts();
}
function forgetDrafts() {
  clearTimeout(keepTimer);
  keepTimer = null;
  draftsKey = null;
  drafts.clear();
  composing = null;
  $("text").value = "";
  state.replying = null;
  state.attaching = [];
  resize();
  drawAttaching();
  drawReplying();
}

// This workspace's kept drafts, read once its person is known and before a chat opens.
function loadDrafts() {
  const key = `rtveli.drafts.${location.origin}.${state.data.me.id}`;
  if (draftsKey === key) return;
  // Someone else's state arrived while another's drafts were held: they're not this person's.
  if (draftsKey != null) forgetDrafts();
  draftsKey = key;
  let stored = {};
  try { stored = JSON.parse(localStorage.getItem(key) || "{}") || {}; } catch { stored = {}; }
  for (const [id, d] of Object.entries(stored)) {
    const channel = Number(id);
    if (!channelOf(channel) || drafts.has(channel) || !d || typeof d !== "object") continue;
    const draft = {
      text: typeof d.text === "string" ? d.text : "",
      replying: d.replying?.message != null ? { ...d.replying, channel } : null,
      attaching: Array.isArray(d.attaching) ? d.attaching.filter((a) => a?.id != null) : [],
    };
    if (hasDraft(draft)) drafts.set(channel, draft);
  }
  checkDrafts();
}
// What a kept draft refers to may have gone since: a reply to a deleted message, a file this
// server no longer has. Both are dropped quietly; anything that can't be checked stays.
async function checkDrafts() {
  const replies = [...drafts].filter(([, d]) => d.replying).map(([channel, d]) => [channel, d.replying.message]);
  const files = [...new Set([...drafts.values()].flatMap((d) => d.attaching.map((a) => a.id)))];
  const goneReplies = new Set();
  const goneFiles = new Set();
  await Promise.all([
    ...replies.map(async ([channel, message]) => {
      try {
        const view = await api(`/api/channels/${channel}`);
        const first = view.messages[0]?.id;
        // Only what's loaded can be missed: an older message may be further back.
        if (!view.messages.some((m) => m.id === message) && (!view.earlier || first == null || message >= first)) goneReplies.add(`${channel}:${message}`);
      } catch { /* kept */ }
    }),
    ...files.map(async (id) => {
      try {
        const answer = await fetch(`/api/attachments/${id}`, { method: "HEAD", headers: { "Authorization": `Bearer ${state.token}` } });
        if (answer.status === 404) goneFiles.add(id);
      } catch { /* kept */ }
    }),
  ]);
  if (!goneReplies.size && !goneFiles.size) return;
  const staleReply = (channel, r) => r && goneReplies.has(`${channel}:${r.message}`);
  for (const [channel, d] of drafts) {
    if (staleReply(channel, d.replying)) d.replying = null;
    d.attaching = d.attaching.filter((a) => !goneFiles.has(a.id));
    if (!hasDraft(d)) drafts.delete(channel);
  }
  // The first chat may have opened with its draft meanwhile.
  if (composing != null) {
    if (staleReply(composing, state.replying)) stopReplying();
    if (state.attaching.some((a) => goneFiles.has(a.id))) {
      state.attaching = state.attaching.filter((a) => !goneFiles.has(a.id));
      drawAttaching();
    }
  }
  renderSidebar(state.data);
  keepDrafts();
}

function swapDraft(to) {
  if (to === composing) return;
  // Words still being heard belong to the chat they were said in.
  $("text").abortDictating?.();
  // The first chat to open takes the box as it is if someone typed while the page loaded.
  const adopt = composing == null && (!drafts.has(to) || $("text").value.trim());
  if (composing != null) {
    const draft = composerDraft();
    if (hasDraft(draft) && channelOf(composing)) drafts.set(composing, draft);
    else drafts.delete(composing);
  }
  composing = to;
  if (adopt) {
    // The words typed take the place of a kept draft: storage says so too.
    drafts.delete(to);
    keepDrafts();
    return;
  }
  const draft = drafts.get(to) || { text: "", replying: null, attaching: [] };
  drafts.delete(to);
  $("text").value = draft.text;
  state.replying = draft.replying;
  state.attaching = draft.attaching;
  resize();
  drawAttaching();
  drawReplying();
  $("suggestions").hidden = true;
  keepDrafts();
}

// Composer: the message clears at once; if the server refuses it, it comes back.

$("composer").addEventListener("submit", async (event) => {
  event.preventDefault();
  const text = $("text").value.trim();
  const channel = state.channel;
  const attached = state.attaching;
  if ((!text && !attached.length) || !channel) return;
  const locked = ownersOnlyIn(channelOf(channel));
  if (locked) return sayHint(trf("Only owners may ask {name}.", { name: locked.name }));
  $("text").value = "";
  state.attaching = [];
  drawAttaching();
  $("hint").hidden = true;
  resize();
  const replying = state.replying?.channel === channel ? state.replying : null;
  stopReplying();
  // Sent: the draft goes. A refusal brings it back.
  keepDrafts();
  // A model picked for this message, while it goes to one agent.
  // Asked of several at once: each on its own, compared on a card.
  // In a thread: the message goes in the chat as where the thread starts, and its pane opens.
  if (state.inThread) {
    state.inThread = false;
    drawChip();
    const outcome = await sendRun(channel, { command: "start_thread", channel, text, attachments: attached.map((a) => a.id), agent: chipAgent(channelOf(channel)) ?? undefined });
    if (!outcome) return restoreDraft(channel, text, replying, attached);
    if (outcome.ThreadStarted) {
      state.thread = outcome.ThreadStarted;
      state.threadDraft = null;
      state.threadView = null;
      refresh();
    }
    return;
  }
  const several = state.several?.length >= 2 ? state.several : null;
  if (several) {
    state.several = null;
    state.plan = false;
    state.model = null;
    drawChip();
    if (!await sendRun(channel, { command: "send_attempts", channel, text, attachments: attached.map((a) => a.id), agents: several })) restoreDraft(channel, text, replying, attached);
    return;
  }
  const model = chipAgent(channelOf(channel)) != null ? state.model : null;
  const plan = Boolean(state.plan);
  state.model = null;
  state.plan = false;
  drawChip();
  const outcome = await sendRun(channel, { command: "send", channel, text, attachments: attached.map((a) => a.id), reply_to: replying?.message ?? null, model, plan });
  if (!outcome) return restoreDraft(channel, text, replying, attached);
  const group = channelOf(channel)?.kind === "group";
  if (group && outcome.Sent && outcome.Sent.to.length === 0) {
    $("hint").textContent = tr("No agent was mentioned, so nobody will answer. Type @ and a name, or @all.");
    $("hint").hidden = false;
  }
});
// A message the server refused comes back to its box, or to its chat's draft if another is open.
function restoreDraft(channel, text, replying, attached) {
  if (composing !== channel) {
    // They've gone to another chat since: it waits in the one it was for, as its draft.
    if (!drafts.has(channel) && channelOf(channel)) {
      drafts.set(channel, { text, replying, attaching: attached });
      renderSidebar(state.data);
      keepDrafts();
    }
    return;
  }
  if (replying && !state.replying) { state.replying = replying; drawReplying(); }
  if (!$("text").value.trim()) { $("text").value = text; resize(); }
  if (!state.attaching.length) { state.attaching = attached; drawAttaching(); }
  keepDrafts();
}
// Sends what the message box holds. The core's refusal for an agent only owners may ask ("Only
// owners may ask Rusa.") shows under the box, where the words come back, while that chat is open.
const OWNERS_ONLY = /^Only owners may ask /;
async function sendRun(channel, command) {
  try {
    const answer = await api("/api/command", { method: "POST", body: JSON.stringify(command) });
    showError(null);
    refresh();
    return answer.outcome;
  } catch (e) {
    // The core's "Only owners may ask …" belongs under the box; anything else, over the page.
    if (composing === channel && OWNERS_ONLY.test(e.message)) sayHint(e.message); else showError(e.message);
    return null;
  }
}
function sayHint(text) {
  $("hint").textContent = text;
  $("hint").hidden = !text;
}

// Steering: words for the one agent at work here go into the turn it's on, and it carries on
// with them in mind, rather than waiting for its own turn (⌘Return, or Steer by Send).

// The workflow whose step `agent` is on in `channel`, if any: such a turn can't be steered.
function stepWorkflow(channel, agent) {
  for (const w of state.data?.workflows || []) {
    if (w.channel !== channel.id || !w.run) continue;
    const threads = w.run.threads?.length ? w.run.threads : [{ step_id: w.run.step_id, step: w.run.step, status: w.run.status }];
    for (const t of threads) {
      if (t.status !== "running") continue;
      const step = (t.step_id && w.steps.find((s) => s.id === t.step_id)) || w.steps[t.step];
      if ((step?.type === "ask" || step?.type === "decide") && step.agent === agent) return w.name;
    }
  }
  return null;
}
// The one agent the message being written goes to, while it works here: who steering reaches.
function steerTarget(channel) {
  if (!channel || state.several) return null;
  const id = chipAgent(channel);
  return id != null && busy(channel.sessions.find((s) => s.agent === id)?.status) ? id : null;
}
// Why the message can't steer `agent` now, or null.
function steerBlock(channel, agent) {
  const workflow = stepWorkflow(channel, agent);
  if (workflow) return trf("{name} is on a step of “{workflow}”. Steering waits until it's done.", { name: agentName(agent), workflow });
  // An agent that always plans first takes the message as a turn of its own, as Plan first does.
  if (state.plan || state.model || agentOf(agent)?.plan_first) return tr("Steering joins the work under way, so it can't plan first or use another model.");
  return null;
}
// Steer, and Ask on the side, by Send: each for the one agent the message goes to.
function drawSteer() {
  const channel = channelOf(state.channel);
  const target = steerTarget(channel);
  const steer = $("steer-send");
  steer.hidden = target == null;
  if (target != null) {
    const blocked = steerBlock(channel, target);
    steer.disabled = Boolean(blocked) || (!$("text").value.trim() && !state.attaching.length);
    steer.title = blocked || trf("Add this to what {name} is doing now, without stopping it ({keys})", { name: agentName(target), keys: keyLabel("⌘Return") });
    steer.replaceChildren(icon("corner-down-right", 15), el("span", { class: "label" }, tr("Steer")));
    steer.setAttribute("aria-label", tr("Steer"));
  }
  const asked = state.several ? null : chipAgent(channel);
  const aside = $("aside-send");
  aside.hidden = asked == null;
  if (asked != null) aside.title = trf("Ask {name} on the side: only you see the answer ({keys})", { name: agentName(asked), keys: keyLabel("⌥Return") });
  if (channel) {
    drawOwnersOnly(channel);
    $("route").textContent = routeText(channel);
  }
}
$("steer-send").addEventListener("click", () => steerMessage());
$("aside-send").addEventListener("click", () => askFromComposer());

// Sends what's written as steering. Refused, it comes back to the box, as a message does.
async function steerMessage() {
  const channel = state.channel;
  const view = channelOf(channel);
  const target = steerTarget(view);
  // Nobody at work to steer: it's an ordinary message.
  if (target == null) return $("composer").requestSubmit();
  const locked = ownersOnlyIn(view);
  if (locked) return sayHint(trf("Only owners may ask {name}.", { name: locked.name }));
  const text = $("text").value.trim();
  const attached = state.attaching;
  if (!text && !attached.length) return;
  if (stepWorkflow(view, target)) return sayHint(keyLabel(tr("You can't steer a workflow step. Return puts this in the queue.")));
  const blocked = steerBlock(view, target);
  if (blocked) return sayHint(blocked);
  const name = agentName(target);
  $("text").value = "";
  state.attaching = [];
  drawAttaching();
  sayHint(null);
  resize();
  const replying = state.replying?.channel === channel ? state.replying : null;
  stopReplying();
  drawChip();
  keepDrafts();
  try {
    await api("/api/command", { method: "POST", body: JSON.stringify({ command: "steer", channel, text, attachments: attached.map((a) => a.id), reply_to: replying?.message ?? null }) });
    showError(null);
  } catch (e) {
    if (composing === channel) sayHint(trf("Couldn't steer {name}: {reason}", { name, reason: e.message }));
    return restoreDraft(channel, text, replying, attached);
  }
  refresh();
}

// Side questions: ask an agent about the chat without adding to it. A fresh session of it answers
// from the conversation so far; only the one who asked sees the answer, on a card floating over
// the bottom of the chat, and it isn't kept. One per agent; the server holds them until closed.
// The cards opened here but not asked yet, and the one in front, by chat (in memory).
// `recent`: the agents asked, the latest last, as seen here (the server doesn't say when).
const asides = { open: new Map(), front: new Map(), refused: new Map(), recent: [] };
// Those asked about a thread show in its pane instead (threads.js).
const sideQuestions = (channel) => (state.data?.side_questions || []).filter((q) => q.channel === channel && q.thread == null);
// The agents with a card in `channel`: asked (the server's), then opened here.
function asideAgents(channel) {
  const out = sideQuestions(channel).map((q) => q.agent);
  for (const id of asides.open.get(channel) || []) if (!out.includes(id)) out.push(id);
  // Only agents still in the chat.
  const members = channelOf(channel)?.members || [];
  return out.filter((id) => members.includes(id));
}
// The agent whose card shows in the open chat, or null.
function asideShown() {
  if (state.page || state.channel == null) return null;
  const agents = asideAgents(state.channel);
  const front = asides.front.get(state.channel);
  if (agents.includes(front)) return front;
  // Otherwise the one asked most lately.
  const recent = (id) => asides.recent.indexOf(id);
  return agents.reduce((best, id) => (best == null || recent(id) >= recent(best) ? id : best), null);
}
// Opens `agent`'s card, in this chat if it's here, otherwise in its direct chat, with the focus
// in its field; a card it has already comes to the front.
function askAside(agent) {
  const here = channelOf(state.channel);
  const channel = here?.members.includes(agent) ? here.id : agentOf(agent)?.direct_channel;
  if (channel == null) return;
  if (channel !== state.channel || state.page) openChannel(channel);
  const open = asides.open.get(channel) || [];
  if (!open.includes(agent)) asides.open.set(channel, [...open, agent]);
  asides.front.set(channel, agent);
  drawAside();
  asideField.focus();
}
// Ask on the side from the message box: what's written goes to the card and is asked; with
// nothing written the card opens to type in. One that's answering just comes to the front.
function askFromComposer() {
  const agent = state.several ? null : chipAgent(channelOf(state.channel));
  if (agent == null) return sayHint(tr("Ask on the side needs one agent: type @ and a name."));
  if (ownersOnlyIn(channelOf(state.channel))) return sayHint(trf("Only owners may ask {name}.", { name: agentName(agent) }));
  const text = $("text").value.trim();
  const asking = sideQuestions(state.channel).some((q) => q.agent === agent && q.state === "asking");
  askAside(agent);
  if (!text || asking) return;
  $("text").value = "";
  resize();
  drawChip();
  keepDraftsSoon();
  sendAside(agent, text);
}
async function sendAside(agent, text) {
  const channel = state.channel;
  asides.refused.delete(agent);
  asides.recent = [...asides.recent.filter((id) => id !== agent), agent];
  try {
    await api("/api/command", { method: "POST", body: JSON.stringify({ command: "ask_side_question", channel, agent, text }) });
  } catch (e) {
    asides.refused.set(agent, e.message);
    if (!asideField.value.trim()) asideField.value = text;
  }
  refresh();
}
// Stopping keeps the card and the answer so far, marked stopped.
function stopAside(agent) {
  run({ command: "stop_side_question", agent });
}
// Closing stops an answer still coming, and puts the card away: the answer isn't kept.
function closeAside(agent) {
  const channel = state.channel;
  asides.open.set(channel, (asides.open.get(channel) || []).filter((id) => id !== agent));
  if (asides.front.get(channel) === agent) asides.front.delete(channel);
  asides.refused.delete(agent);
  asideField.value = "";
  if (sideQuestions(channel).some((q) => q.agent === agent)) {
    state.data.side_questions = state.data.side_questions.filter((q) => q.agent !== agent);
    run({ command: "dismiss_side_question", agent });
  }
  drawAside();
  $("text").focus();
}
// The card's parts stay put between refreshes, so what's typed, the focus and where the answer
// is scrolled to survive an answer streaming in.
const asideField = el("textarea", { rows: 1 });
const asideAsk = el("button", { type: "submit", class: "primary" });
const asideForm = el("form", { class: "aside-form" }, asideField, asideAsk);
const asideHead = el("div", { class: "aside-head" });
const asideSub = el("p", { class: "aside-sub" });
const asideBody = el("div", { class: "aside-body" });
const asideCard = el("section", { class: "aside", hidden: true }, asideHead, asideSub, asideBody, asideForm);
$("chat-foot").prepend(asideCard);
asideForm.addEventListener("submit", (event) => {
  event.preventDefault();
  const agent = asideShown();
  const text = asideField.value.trim();
  if (agent == null || !text) return;
  asideField.value = "";
  drawAside();
  sendAside(agent, text);
});
asideField.addEventListener("input", () => {
  asideAsk.disabled = !asideField.value.trim();
  asideField.style.height = "auto";
  asideField.style.height = `${asideField.scrollHeight}px`;
});
asideField.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    asideForm.requestSubmit();
  } else if (event.key === "Escape") {
    event.preventDefault();
    const agent = asideShown();
    if (agent != null) closeAside(agent);
  }
});
function drawAside() {
  const agent = asideShown();
  asideCard.hidden = agent == null;
  if (agent == null) return;
  const channel = state.channel;
  const name = agentName(agent);
  const q = sideQuestions(channel).find((x) => x.agent === agent);
  const refused = asides.refused.get(agent);
  const asking = q?.state === "asking";
  const key = `aside-${agent}`;
  asideCard.id = key;
  asideCard.setAttribute("aria-label", trf("Asking {name} on the side", { name }));
  const others = asideAgents(channel).filter((id) => id !== agent);
  asideHead.id = `${key}-head`;
  asideHead.replaceChildren(...[agentFace(agent, 20), el("span", { class: "aside-title" }, trf("Asking {name} on the side", { name })),
    others.length >= 2 ? el("button", { type: "button", class: "aside-tab more", id: "aside-tabs-more", title: tr("Other side answers"),
      onclick: (event) => { const box = event.currentTarget.getBoundingClientRect(); event.stopPropagation();
        openMenu(others.map((id) => [null, trf("Asking {name} on the side", { name: agentName(id) }), () => { asides.front.set(channel, id); drawAside(); }]), box.left, box.bottom + 4); } },
    `+${others.length}`) : others.map((id) => el("button", { type: "button", class: "aside-tab", id: `aside-tab-${id}`, title: trf("Asking {name} on the side", { name: agentName(id) }), "aria-label": agentName(id),
      onclick: () => { asides.front.set(channel, id); drawAside(); } }, agentFace(id, 18),
    sideQuestions(channel).some((x) => x.agent === id && x.state === "asking") ? el("span", { class: "mark spinner" }) : null)),
    el("span", { class: "grow" }),
    asking ? el("button", { type: "button", class: "ghost", id: `${key}-stop`, onclick: () => stopAside(agent) }, tr("Stop")) : null,
    el("button", { type: "button", class: "ghost icon", id: `${key}-close`, title: tr("Close (Esc). The answer isn't kept."), "aria-label": tr("Close"), onclick: () => closeAside(agent) }, icon("x", 14))].flat().filter(Boolean));
  const session = channelOf(channel)?.sessions.find((s) => s.agent === agent);
  asideSub.textContent = [tr("Only you see this, and it isn't kept in the chat."), busy(session?.status) ? trf("{name} keeps working meanwhile.", { name }) : null].filter(Boolean).join(" ");
  // The answer, as far as it's come, and where it stands.
  const stick = asideBody.scrollHeight - asideBody.scrollTop - asideBody.clientHeight < 24;
  const parts = [];
  if (q) {
    parts.push(el("div", { class: "aside-asked" }, trf("You asked: {question}", { question: q.question })));
    if (asking && !q.answer) parts.push(el("div", { class: "aside-state", id: `${key}-state` }, el("span", { class: "mark spinner" }), tr("Reading the chat…")));
    if (q.answer) parts.push(el("div", { id: `${key}-answer` }, markdown(q.answer, asking)));
    if (q.state === "answered") {
      const copy = el("button", { type: "button", class: "ghost icon", id: `${key}-copy`, title: tr("Copy"), "aria-label": tr("Copy") }, icon("copy", 15));
      copy.addEventListener("click", () => copyText(q.answer, copy));
      parts.push(el("div", { class: "aside-actions" }, copy,
        el("button", { type: "button", class: "ghost icon", id: `${key}-quote`, title: tr("Quote"), "aria-label": tr("Quote"), onclick: () => quote(q.answer) }, icon("quote", 15))));
    }
    if (q.state === "stopped") parts.push(el("div", { class: "aside-state faint", id: `${key}-state` }, [tr("Stopped."), q.error ? serverWords(q.error) : null].filter(Boolean).join(" ")));
    if (q.state === "failed") {
      parts.push(el("div", { class: "aside-state bad", id: `${key}-state` }, trf("The answer stopped: {reason}", { reason: q.error ? serverWords(q.error) : tr("it couldn't answer.") }),
        el("button", { type: "button", id: `${key}-retry`, onclick: () => sendAside(agent, q.question) }, tr("Try again"))));
    }
  }
  if (refused) parts.push(el("div", { class: "aside-state bad", id: `${key}-state` }, trf("{name} can't answer on the side right now: {reason}", { name, reason: refused })));
  asideBody.replaceChildren(...parts);
  asideBody.hidden = !parts.length;
  if (stick) asideBody.scrollTop = asideBody.scrollHeight;
  // The field, whenever no answer is coming.
  asideForm.hidden = asking;
  asideField.id = `${key}-text`;
  asideField.placeholder = q ? tr("Ask something else") : tr("Ask about this chat");
  asideField.setAttribute("aria-label", asideField.placeholder);
  asideAsk.id = `${key}-ask`;
  asideAsk.textContent = tr("Ask");
  asideAsk.title = tr("Ask (Return)");
  asideAsk.disabled = !asideField.value.trim();
}

// Attachments: chosen with the paper clip, dropped on the chat or pasted; uploaded at once and
// sent with the message. Pictures show as pictures; other files download when pressed.
async function attachFiles(list) {
  // The chat they're for: an upload that ends after another chat opened goes on this one's draft.
  const channel = composing;
  for (const file of list) {
    try {
      const response = await fetch(`/api/attachments?name=${encodeURIComponent(file.name || "pasted.png")}`, {
        method: "POST", headers: { "Authorization": `Bearer ${state.token}`, "Content-Type": "application/octet-stream" }, body: file,
      });
      const body = await response.json().catch(() => ({}));
      if (!response.ok) throw new Error(body.error ? serverWords(body.error) : `HTTP ${response.status}`);
      if (composing === channel) state.attaching.push(body);
      else if (channelOf(channel)) {
        const draft = drafts.get(channel) || { text: "", replying: null, attaching: [] };
        draft.attaching.push(body);
        drafts.set(channel, draft);
        renderSidebar(state.data);
        keepDrafts();
      }
      showError(null);
    } catch (e) {
      showError(e.message);
    }
  }
  drawAttaching();
}

function drawAttaching() {
  $("attaching").replaceChildren(...state.attaching.map((a) => chip(a, () => {
    state.attaching = state.attaching.filter((x) => x.id !== a.id);
    drawAttaching();
  })));
  drawSteer();
  keepDraftsSoon();
}

const isImage = (a) => /\.(png|jpe?g|gif|webp)$/i.test(a.name);
const sizeLabel = (n) => (n < 1024 ? trf("{n} B", { n }) : n < 1024 * 1024 ? trf("{n} KB", { n: Math.ceil(n / 1024) }) : trf("{n} MB", { n: (n / 1048576).toFixed(1) }));
// Attachments are fetched with the sign-in header, once each.
const blobs = new Map();
function blobUrl(a) {
  if (!blobs.has(a.id)) {
    blobs.set(a.id, fetch(`/api/attachments/${a.id}`, { headers: { "Authorization": `Bearer ${state.token}` } })
      .then((r) => (r.ok ? r.blob() : Promise.reject(new Error(`HTTP ${r.status}`)))).then((b) => URL.createObjectURL(b)));
  }
  return blobs.get(a.id);
}

function chip(a, remove) {
  return el("span", { class: "chip file", title: a.name },
    el("span", { class: "chip-name" }, a.name), el("span", { class: "chip-size" }, sizeLabel(a.size)),
    remove ? el("button", { type: "button", class: "chip-remove", "aria-label": trf("Remove {name}", { name: a.name }), onclick: remove }, icon("x", 14)) : null);
}

// A message's files: pictures as pictures, the rest as chips that download.
function files(attachments) {
  if (!attachments?.length) return null;
  return el("div", { class: "files" }, attachments.map((a) => {
    if (isImage(a)) {
      const img = el("img", { class: "picture", alt: a.name, title: a.name });
      blobUrl(a).then((url) => { img.src = url; }).catch(() => img.replaceWith(chip(a)));
      return img;
    }
    const node = chip(a);
    node.classList.add("download");
    node.onclick = () => blobUrl(a).then((url) => el("a", { href: url, download: a.name }).click()).catch((e) => showError(e.message));
    return node;
  }));
}

$("attach").addEventListener("click", () => $("attach-input").click());
$("attach-input").addEventListener("change", (event) => { attachFiles([...event.target.files]); event.target.value = ""; });
$("text").addEventListener("paste", (event) => {
  const pasted = [...(event.clipboardData?.files || [])];
  if (pasted.length) { event.preventDefault(); attachFiles(pasted); }
});
for (const id of ["scroller", "chat-foot"]) {
  $(id).addEventListener("dragover", (event) => { if (event.dataTransfer?.types.includes("Files")) event.preventDefault(); });
  $(id).addEventListener("drop", (event) => {
    if (!event.dataTransfer?.files.length) return;
    event.preventDefault();
    attachFiles([...event.dataTransfer.files]);
  });
}

// The palette (Cmd/Ctrl+K): go to a chat, agent or workflow by name, start something, or find
// what was said. The arrows choose, Return goes, Escape closes.
const palette = { open: false, query: "", chosen: 0, hits: [], error: null, timer: null, node: null };

function togglePalette() {
  if (palette.open) return closePalette();
  palette.open = true;
  palette.query = "";
  palette.chosen = 0;
  palette.hits = [];
  palette.error = null;
  const input = el("input", { id: "palette-input", placeholder: tr("Go to a chat, agent or workflow, or search what was said"), autocomplete: "off" });
  input.addEventListener("input", () => {
    palette.query = input.value;
    palette.chosen = 0;
    clearTimeout(palette.timer);
    palette.timer = setTimeout(searchPalette, 150);
    drawPalette();
  });
  input.addEventListener("keydown", (event) => {
    const count = paletteItems().length;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (count) palette.chosen = (palette.chosen + (event.key === "ArrowDown" ? 1 : -1) + count) % count;
      drawPalette();
      $(`palette-item-${palette.chosen}`)?.scrollIntoView({ block: "nearest" });
    } else if (event.key === "Enter") {
      event.preventDefault();
      paletteGo(palette.chosen);
    } else if (event.key === "Escape") {
      event.preventDefault();
      closePalette();
    }
  });
  palette.node = el("div", { id: "palette-layer", onclick: (event) => { if (event.target.id === "palette-layer") closePalette(); } },
    el("div", { id: "palette", role: "dialog", "aria-label": tr("Go to or search") }, el("div", { class: "palette-field" }, input), el("ul", { id: "palette-items", role: "listbox" })));
  document.body.append(palette.node);
  drawPalette();
  input.focus();
}

function closePalette() {
  palette.open = false;
  clearTimeout(palette.timer);
  palette.node?.remove();
  palette.node = null;
}

async function searchPalette() {
  const query = palette.query.trim();
  if (query.length < 2) {
    palette.hits = [];
    return drawPalette();
  }
  try {
    const hits = await api(`/api/search?q=${encodeURIComponent(query)}`);
    if (palette.query.trim() !== query) return; // a newer search is coming
    palette.hits = hits;
    palette.error = null;
  } catch (e) {
    palette.error = e.message;
  }
  drawPalette();
}

function paletteItems() {
  const data = state.data;
  const query = palette.query.trim().toLowerCase();
  const named = (name) => !query || name.toLowerCase().includes(query);
  const chats = data.channels.filter((c) => c.kind === "group" && named(c.name))
    .map((c) => ({ at: c.preview?.at ?? -1, title: `# ${c.name}`, detail: c.topic || tr("Channel"), go: () => openChannel(c.id), face: el("span", { class: "tile" }, icon("hash", 15)) }))
    .concat(data.agents.filter((a) => named(a.name)).map((a) => ({
      at: channelOf(a.direct_channel)?.preview?.at ?? -1, title: a.name, detail: `${tr("Agent")} · ${a.runs_on}`, go: () => openChannel(a.direct_channel), face: agentFace(a.id, 24),
    })));
  chats.sort((x, y) => y.at - x.at);
  let items = chats;
  items = items.concat(data.workflows.filter((w) => named(w.name)).map((w) => ({ title: w.name, detail: tr("Workflow"), go: () => openChannel(w.channel), face: el("span", { class: "tile" }, icon("workflow", 15)) })));
  items = items.slice(0, query ? 8 : 6);
  const owner = isOwner();
  const actions = [
    [tr("New agent"), owner, () => $("new-agent").click(), "bot"],
    [tr("New channel"), owner, () => $("new-channel").click(), "hash"],
    [tr("Import a workflow…"), owner, () => flowCanvas.importNew(), "upload"],
    [tr("Settings"), true, openSettings, "settings"],
    [tr("Usage"), true, openUsage, "chart-column"],
    [panes.left ? tr("Hide the list") : tr("Show the list"), true, () => togglePane("left"), "panel-left"],
    [rightShown() ? tr("Hide details") : tr("Show details"), true, () => togglePane("right"), "panel-right"],
  ];
  for (const id of channelOf(state.channel)?.members || []) {
    actions.push([trf("Ask {name} on the side…", { name: agentName(id) }), true, () => askAside(id), "message-circle-question"]);
  }
  items = items.concat(actions.filter(([title, allowed]) => allowed && named(title))
    .map(([title, , go, name]) => ({ title, detail: tr("Action"), go, face: el("span", { class: "tile" }, icon(name, 15)) })));
  return items.concat(palette.hits.map((hit) => {
    const channel = channelOf(hit.channel);
    const a = hit.author;
    const who = a.kind === "agent" || a.kind === "person" ? (a.kind === "person" && a.id === data.me.id ? tr("You") : a.name) : a.kind === "user" ? tr("Someone") : "Rtveli";
    const where = channel?.kind === "group" ? trf("{name} in #{channel}", { name: who, channel: channel.name }) : who;
    return {
      snippet: hit.snippet,
      title: hit.snippet.replace(/[\u0002\u0003]/g, ""),
      detail: `${where} · ${short(hit.at)}`,
      face: a.kind === "agent" ? agentFace(a.id, 24) : el("span", { class: "tile" }, icon("quote", 15)),
      go: () => { openChannel(hit.channel); state.highlight = hit.message; state.reveal = hit.message; },
    };
  }));
}

// A snippet's text, the matched words in bold.
function snippetNodes(snippet) {
  return snippet.split("\u0002").flatMap((part, i) => {
    const [matched, rest] = i > 0 && part.includes("\u0003") ? part.split("\u0003") : [null, part];
    return [matched ? el("strong", {}, matched) : null, rest].filter((x) => x);
  });
}

function drawPalette() {
  const list = $("palette-items");
  if (!list) return;
  const items = paletteItems();
  if (palette.chosen >= items.length) palette.chosen = 0;
  $("palette-input").setAttribute("aria-activedescendant", `palette-item-${palette.chosen}`);
  list.replaceChildren(...(items.length ? items.map((item, i) => el("li", {
    id: `palette-item-${i}`, role: "option", "aria-selected": String(i === palette.chosen), onclick: () => paletteGo(i),
  }, item.face, el("div", { class: "lines" },
    el("div", { class: "title" }, ...(item.snippet ? snippetNodes(item.snippet) : [item.title])),
    el("div", { class: "detail" }, item.detail))))
    : [el("li", { class: "empty-note" }, palette.error || tr("Nothing matches."))]));
}

function paletteGo(i) {
  const item = paletteItems()[i];
  if (!item) return;
  closePalette();
  item.go();
}

// The keys the page answers, for the sheet (? or ⌘/). "⌘" reads "Ctrl+" off macOS.
const SHORTCUTS = [
  [mark("⌘K"), mark("Go to a chat, agent or workflow, or find what was said")],
  [mark("Return"), mark("Send; ⇧Return starts a new line")],
  [mark("⌘Return"), mark("While the one agent a message goes to is working, add the message to what it's doing")],
  [mark("⌥Return"), mark("Ask the agent on the side; only you see the answer")],
  [mark("⇧⌘Return"), mark("Start a thread with the agent the message goes to; the chat stays free")],
  [mark("↑"), mark("In an empty message box, bring back your last message")],
  [mark("Esc"), mark("Close a menu or a side answer. In an empty message box, stop the agents working here")],
  [mark("⇧⌘B"), mark("Show or hide the list")],
  [mark("⌥⌘I"), mark("Show or hide the details")],
  [mark("? or ⌘/"), mark("These shortcuts")],
];

function shortcutsDialog() {
  dialog(tr("Keyboard shortcuts"), [el("div", { class: "shortcut-list", id: "shortcuts" },
    SHORTCUTS.map(([k, what], i) => el("div", { class: "shortcut", id: `shortcut-${i}` }, el("kbd", {}, keyLabel(tr(k))), el("span", {}, tr(what)))))], "", null);
}

// Typing somewhere: ? is a character there, not a shortcut.
const typing = (target) => target instanceof HTMLElement && (target.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName));

document.addEventListener("keydown", (event) => {
  const command = event.metaKey || event.ctrlKey;
  // Neither the sheet nor the palette takes an open form's place: that would lose what's in it.
  const free = !$("dialog").open;
  if (free && ((command && event.key === "/") || (event.key === "?" && !command && !typing(event.target)))) {
    event.preventDefault();
    shortcutsDialog();
  } else if (free && command && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "k" && state.data) {
    event.preventDefault();
    togglePalette();
  } else if (command && event.shiftKey && event.code === "KeyB") {
    event.preventDefault();
    togglePane("left");
  } else if (command && event.altKey && event.code === "KeyI") {
    event.preventDefault();
    togglePane("right");
  }
});

// Back to the newest message, with how many came since you scrolled up.
let seenCount = 0;
const jumpButton = el("button", { type: "button", id: "jump-latest", class: "jump", hidden: true, onclick: () => $("scroller").scrollTo({ top: $("scroller").scrollHeight, behavior: "smooth" }) });
$("chat-foot").prepend(jumpButton);
function drawJump(count, atBottom) {
  // A side answer floats where it would be.
  jumpButton.hidden = atBottom || asideShown() != null;
  const unseen = Math.max(0, count - seenCount);
  jumpButton.replaceChildren(icon("arrow-down", 15), unseen ? trn(unseen, "{n} new", "{n} new") : tr("Latest"));
}
$("scroller").addEventListener("scroll", () => {
  const scroller = $("scroller");
  const atBottom = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 40;
  const count = state.view?.messages.length || 0;
  if (atBottom) seenCount = count;
  drawJump(count, atBottom);
});

$("text").addEventListener("keydown", (event) => {
  if (suggestKey(event)) return;
  const empty = !$("text").value.trim() && !state.attaching.length;
  const channel = channelOf(state.channel);
  // Escape lets go of a reply first, then stops the agents when there's nothing written; Up
  // brings back your last message.
  if (event.key === "Escape" && state.replying) {
    event.preventDefault();
    stopReplying();
    return;
  }
  // Then a side answer; while one is open, Escape never stops the agents.
  if (event.key === "Escape" && asideShown() != null) {
    event.preventDefault();
    closeAside(asideShown());
    return;
  }
  if (event.key === "Escape" && empty && channel && busyIn(channel).length) {
    event.preventDefault();
    $("stop").click();
    return;
  }
  if (event.key === "ArrowUp" && empty && state.view) {
    const last = [...state.view.messages].reverse().find((m) => isMine(m) && m.body.type === "user" && m.body.text?.trim());
    if (last) { event.preventDefault(); putInComposer(last.body.text); }
    return;
  }
  if (event.key === "Enter" && event.shiftKey && !event.isComposing && (event.metaKey || event.ctrlKey)) {
    event.preventDefault();
    if (mentionsSeveral(channel)) return sayHint(tr("A thread is with one agent. Mention just one."));
    state.inThread = true;
    state.several = null;
    $("composer").requestSubmit();
    return;
  }
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing && (event.metaKey || event.ctrlKey)) {
    event.preventDefault();
    steerMessage();
    return;
  }
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing && event.altKey) {
    event.preventDefault();
    askFromComposer();
    return;
  }
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    $("composer").requestSubmit();
  }
});

// After an `@`: the channel's agents and the files in their folders. The arrows choose, Tab or
// Return puts it in, Escape closes the list. Files are fetched again each time an @ is typed.
const suggest = { chosen: 0, closed: null, files: null };

// The sign the caret is after: a `/` starting the message (a skill), or an `@`.
function mentionAt() {
  const text = $("text").value;
  const before = text.slice(0, $("text").selectionStart);
  if (before.startsWith("/") && !/\s/.test(before)) return { at: 0, typed: before.slice(1), skill: true };
  const at = before.lastIndexOf("@");
  if (at < 0) return null;
  const typed = before.slice(at + 1);
  const prev = before[at - 1];
  return (!prev || /[\s([{]/.test(prev)) && !/\s/.test(typed) ? { at, typed } : null;
}

function fileRank(path, query) {
  const lower = path.toLowerCase();
  const name = lower.split("/").pop();
  if (name.startsWith(query)) return 0;
  if (name.includes(query)) return 1;
  if (lower.includes(query)) return 2;
  let i = 0;
  for (const c of lower) if (c === query[i]) i++;
  return i === query.length ? 3 : null;
}

function suggestions() {
  const m = mentionAt();
  const channel = channelOf(state.channel);
  if (!m || !channel || suggest.closed === m.at) return [];
  const query = m.typed.toLowerCase();
  if (m.skill) {
    return (state.data.skills || []).filter((s) => s.name.startsWith(query)).slice(0, 8)
      .map((s) => ({ text: s.name, sign: "/", detail: s.description || tr("Skill") }));
  }
  const out = [];
  if (channel.kind === "group") {
    for (const id of channel.members) {
      const name = agentName(id);
      if (name.toLowerCase().startsWith(query)) out.push({ text: name, detail: tr("Agent"), face: agentFace(id, 20) });
    }
    if (channel.members.length > 1 && "all".startsWith(query)) out.push({ text: "all", detail: tr("Everyone here") });
  }
  if (query && suggest.files?.channel === channel.id) {
    out.push(...suggest.files.list.map((path) => ({ path, rank: fileRank(path, query) })).filter((f) => f.rank !== null)
      .sort((a, b) => a.rank - b.rank || a.path.length - b.path.length).slice(0, 8)
      .map((f) => ({ text: f.path, detail: tr("File"), file: true })));
  }
  return out.slice(0, 8);
}

function drawSuggestions() {
  const items = suggestions();
  const list = $("suggestions");
  list.hidden = !items.length;
  if (suggest.chosen >= items.length) suggest.chosen = 0;
  list.replaceChildren(...items.map((item, i) => el("li", {
    role: "option", "aria-selected": String(i === suggest.chosen),
    onmousedown: (event) => { event.preventDefault(); acceptSuggestion(i); },
  }, item.face || el("span", { class: "glyph" }, item.sign === "/" ? "/" : item.file ? "▤" : "@"), el("span", { class: "grow" }, item.sign === "/" ? `/${item.text}` : item.text), el("span", { class: "note" }, item.detail))));
}

function acceptSuggestion(i) {
  const item = suggestions()[i];
  const m = mentionAt();
  if (!item || !m) return;
  const text = $("text").value;
  const rest = text.slice(m.at + 1 + m.typed.length).trimStart();
  const head = `${text.slice(0, m.at)}${item.sign || "@"}${item.text} `;
  $("text").value = head + rest;
  $("text").setSelectionRange(head.length, head.length);
  suggest.chosen = 0;
  drawSuggestions();
  resize();
}

function suggestKey(event) {
  const count = suggestions().length;
  if (!count || event.isComposing) return false;
  if (event.key === "ArrowDown" || event.key === "ArrowUp") suggest.chosen = (suggest.chosen + (event.key === "ArrowDown" ? 1 : count - 1)) % count;
  else if (event.key === "Tab" || (event.key === "Enter" && !event.shiftKey)) acceptSuggestion(suggest.chosen);
  else if (event.key === "Escape") suggest.closed = mentionAt()?.at ?? null;
  else return false;
  event.preventDefault();
  drawSuggestions();
  return true;
}

async function loadFiles() {
  const channel = state.channel;
  try {
    suggest.files = { channel, list: await api(`/api/channels/${channel}/files`) };
  } catch (e) {
    console.warn("could not list the files", e);
  }
  drawSuggestions();
}

$("text").addEventListener("input", (event) => {
  suggest.chosen = 0;
  // A new sign opens the list again, even where it was closed before.
  if (event.data?.includes("@") || event.data?.includes("/")) suggest.closed = null;
  if (event.data?.includes("@")) loadFiles();
  drawSuggestions();
});
$("text").addEventListener("click", drawSuggestions);
$("text").addEventListener("blur", () => { $("suggestions").hidden = true; });
const resize = () => { $("text").style.height = "auto"; $("text").style.height = `${$("text").scrollHeight}px`; };
$("text").addEventListener("input", resize);
$("stop").addEventListener("click", () => run({ command: "cancel", channel: state.channel }));
$("stop-all").addEventListener("click", () => run({ command: "stop_all" }));

// Dictation: the browser's own speech recognition turns what's said into words in the box, at
// the caret, while they're said. Only where the browser has one, and on a secure page (browsers
// give the microphone to no other); nothing goes until Send.
const Recognition = window.isSecureContext ? window.SpeechRecognition || window.webkitSpeechRecognition : null;

// The language to listen for: the browser's own where it is the page's language (it has the
// region, as the iOS app takes the system's), else the page's.
function dictationLang(page, browser) {
  if (!page) return browser || "";
  const own = (browser || "").toLowerCase();
  return own === page.toLowerCase() || own.startsWith(`${page.toLowerCase()}-`) ? browser : page;
}

// What to say when the browser couldn't listen, by its error; null for one that needs no word
// (no speech heard, or stopped on purpose).
function dictationTrouble(error) {
  switch (error) {
    case "not-allowed":
    case "service-not-allowed": return tr("Allow the microphone for this page to dictate.");
    case "network": return tr("Your browser couldn't reach its speech service.");
    case "audio-capture": return tr("No microphone was found.");
    case "language-not-supported": return tr("Your browser can't take dictation in this language.");
    default: return null;
  }
}

// The box's words with `heard` put between `before` and `after`, with a space either side where
// it needs one, and the caret after the words heard. The iOS app's `Dictation` does the same.
function dictated(before, heard, after) {
  const words = heard.trim();
  if (!words) return { text: before + after, caret: before.length };
  const lead = before && !/\s$/.test(before) ? " " : "";
  const tail = after && !/^[\s.,;:!?)]/.test(after) ? " " : "";
  return { text: before + lead + words + tail + after, caret: (before + lead + words).length };
}

// Makes `button` dictate into `text`: pressing it listens, pressing again stops, and so does the
// browser when the person pauses. `hint` says where the speech goes while listening, or why it
// can't. Interim words show as they're heard and the final ones replace them; the box changes as
// if typed in, so whatever follows typing (drafts, Send, the box's height) follows these too.
// `redraw` puts the box's own placeholder back once it stops listening. The button stops (the
// last words still come); a change of chat or thread aborts, so none land in the next one.
function dictation(text, button, hint, redraw) {
  button.hidden = !Recognition;
  if (!Recognition) return;
  let heard = null; // the recognition, while it listens; what any other says is ignored
  let around = null; // the words either side of the caret when it started, and what the box last said
  let trouble = false;
  const say = (words, warn) => {
    hint.textContent = words;
    hint.hidden = !words;
    hint.classList.toggle("warn", warn);
  };
  const shown = (on) => {
    button.classList.toggle("listening", on);
    button.setAttribute("aria-pressed", String(on));
    button.replaceChildren(icon("mic", 18));
    if (on) {
      text.dataset.listening = "1";
      text.placeholder = tr("Listening…");
      say(tr("Your browser turns speech into text; some browsers do this on their servers."), false);
    } else {
      delete text.dataset.listening;
      if (!trouble) say("", false);
      redraw();
    }
  };
  const put = (words) => {
    // Typed over, or another chat's words swapped in: what's heard no longer has a place.
    if (text.value !== around.wrote) return abort();
    const now = dictated(around.before, words, around.after);
    text.value = now.text;
    around.wrote = now.text;
    text.setSelectionRange(now.caret, now.caret);
    text.dispatchEvent(new Event("input", { bubbles: true }));
  };
  function stop() {
    heard?.stop();
  }
  function abort() {
    const r = heard;
    if (!r) return;
    heard = null;
    r.abort();
    shown(false);
  }
  function start() {
    trouble = false;
    const r = new Recognition();
    r.lang = dictationLang(document.documentElement.lang, navigator.language);
    r.interimResults = true;
    r.continuous = false;
    around = { before: text.value.slice(0, text.selectionStart), after: text.value.slice(text.selectionEnd), wrote: text.value };
    r.onresult = (event) => {
      if (heard === r) put([...event.results].map((result) => result[0].transcript).join(""));
    };
    r.onerror = (event) => {
      const words = heard === r && dictationTrouble(event.error);
      if (!words) return;
      trouble = true;
      say(words, true);
    };
    r.onend = () => {
      if (heard !== r) return;
      heard = null;
      shown(false);
    };
    heard = r;
    try {
      r.start();
    } catch {
      heard = null;
      return;
    }
    shown(true);
  }
  text.abortDictating = abort;
  button.addEventListener("click", () => (heard ? stop() : start()));
}
dictation($("text"), $("dictate"), $("dictate-hint"), () => state.data && render());

// Dialogs (owner): invite, new agent, new channel

function dialog(title, body, okLabel, onOk) {
  disarmClose();
  $("dialog-title").textContent = title;
  $("dialog-body").replaceChildren(...body.filter(Boolean));
  $("dialog-error").textContent = "";
  $("dialog-ok").textContent = okLabel;
  $("dialog-ok").hidden = !onOk;
  // Return in a one-line field presses this, shown or not: with nothing to save, it closes.
  $("dialog-ok").onclick = async (event) => {
    event.preventDefault();
    if (!onOk) return $("dialog").close();
    disarmClose();
    try {
      if (await onOk()) $("dialog").close();
    } catch (e) {
      $("dialog-error").textContent = e.message;
    }
  };
  $("dialog").showModal();
  // A form remembers what it opened with, to ask before closing loses what was changed.
  closing.was = onOk ? formValues() : null;
}

// Closing a changed form (Close, Escape) takes two goes: the first warns, the second discards.
// Closing after a save or a delete doesn't ask.
const closing = { was: null, armed: false };
const formValues = () => [...$("dialog-body").querySelectorAll("input, textarea, select, [aria-pressed]")]
  .map((f) => (f.type === "checkbox" ? String(f.checked) : f.hasAttribute("aria-pressed") ? f.getAttribute("aria-pressed") : f.value)).join("\u0000");
function mayClose() {
  if (closing.was == null || closing.armed || formValues() === closing.was) return true;
  closing.armed = true;
  $("dialog-close").className = "danger";
  $("dialog-close").textContent = tr("Discard");
  $("dialog-error").textContent = tr("You have unsaved changes. Do that again to discard them.");
  return false;
}
function disarmClose() {
  if (!closing.armed) return;
  closing.armed = false;
  $("dialog-close").className = "";
  $("dialog-close").textContent = tr("Close");
  $("dialog-error").textContent = "";
}
$("dialog").addEventListener("cancel", (event) => { if (!mayClose()) event.preventDefault(); });
$("dialog-close").addEventListener("click", () => { if (mayClose()) $("dialog").close(); });
$("dialog-body").addEventListener("input", disarmClose);
$("dialog").addEventListener("close", disarmClose);
// A secret typed in a form goes with it, saved or not.
$("dialog").addEventListener("close", () => { for (const [key, f] of secretFields) if ($("dialog-body").contains(f.wrap)) dropSecret(key); });

const field = (label, input, help) => [el("label", { for: input.id }, label), input, help ? el("p", { class: "help" }, help) : null];

// Removing takes two presses: the first asks (for five seconds, or until Escape), the second
// does it. One button asks at a time; which one is in state.confirmRemove, so it's still asking
// after the page draws again.
let confirmTimer = null;
function removeButton(key, label, asking, act, props = {}) {
  const armed = state.confirmRemove === key;
  return el("button", {
    ...props, type: "button", class: armed ? "danger" : "ghost", "data-remove": key, "data-label": label, "data-asking": asking,
    onclick: async () => {
      if (state.confirmRemove !== key) return confirmRemove(key);
      confirmRemove(null);
      await act();
    },
  }, armed ? asking : label);
}
// Which button asks now (or none), shown on the buttons in place: drawing the page again would
// take the focus, and what's typed beside them.
function confirmRemove(key) {
  clearTimeout(confirmTimer);
  state.confirmRemove = key;
  if (key != null) confirmTimer = setTimeout(() => confirmRemove(null), 5000);
  for (const button of document.querySelectorAll("button[data-remove]")) {
    const armed = button.dataset.remove === key;
    button.className = armed ? "danger" : "ghost";
    button.textContent = armed ? button.dataset.asking : button.dataset.label;
  }
}

// Removing someone: their link stops working.
function removePersonButton(person) {
  return removeButton(`person-${person.id}`, tr("Remove"), tr("Remove them?"), async () => {
    try {
      await api(`/api/people/${person.id}`, { method: "DELETE" });
      showError(null);
    } catch (e) {
      showError(e.message);
    }
    refresh();
  }, { id: `person-remove-${person.id}`, title: tr("Their link stops working.") });
}

function invite() {
  const name = el("input", { id: "invite-name", placeholder: "Nino", autocomplete: "off" });
  dialog(tr("Invite a teammate"), field(tr("Name"), name, tr("They'll appear under this name in channels.")), tr("Make a link"), async () => {
    const answer = await api("/api/people", { method: "POST", body: JSON.stringify({ name: name.value }) });
    const link = `${location.origin}/#token=${answer.token}`;
    dialog(trf("{name}'s link", { name: answer.person.name }), [
      el("p", {}, tr("Send it privately. It's shown only now, and it works until you remove them.")),
      el("div", { class: "link" }, link),
      el("div", { class: "actions" }, el("button", { type: "button", onclick: (event) => copyText(link, event.currentTarget) }, tr("Copy"))),
    ], tr("OK"), null);
    refresh();
    return false;
  });
}

// A provider, as the agent form chooses it: its kind, then what that kind needs. The model list
// comes from what the provider said (owners can ask it with List models); any model can be typed.
// `agent` is the agent being changed (none for a new one); `who()`, its name as typed.
function providerPicker(prefix, provider, optional, agent = null, who = () => tr("this agent")) {
  const kinds = [...PROGRAMS, "ollama", "open_ai", "custom"];
  const kind = el("select", { id: `${prefix}-kind` },
    optional ? el("option", { value: "" }, tr("No fallback")) : null,
    kinds.map((v) => el("option", { value: v }, v === "custom" ? tr("Custom command") : providerLabel(v))));
  kind.value = provider?.kind || (optional ? "" : "claude_code");
  const models = el("datalist", { id: `${prefix}-models` });
  const model = el("input", { id: `${prefix}-model`, list: `${prefix}-models`, value: provider?.model || "", autocomplete: "off" });
  const modelHelp = el("p", { class: "help" });
  const listModels = el("button", { type: "button", class: "ghost", id: `${prefix}-list-models`,
    onclick: () => run({ command: "load_models", provider: kind.value }) }, tr("List models"));
  const baseUrl = el("input", { id: `${prefix}-base-url`, value: provider?.base_url || "", placeholder: "https://api.openai.com/v1", autocomplete: "off" });
  const keyEnv = el("input", { id: `${prefix}-key-env`, value: provider?.api_key_env || "", placeholder: "OPENAI_API_KEY", autocomplete: "off" });
  const command = el("input", { id: `${prefix}-command`, value: provider?.command || "", placeholder: "my-agent --acp", autocomplete: "off" });
  const modelPart = el("div", {}, el("label", { for: model.id }, tr("Model")), el("div", { class: "inline" }, model, listModels), models, modelHelp);
  const key = apiKeyPicker(prefix, provider, agent, who, baseUrl);
  const apiPart = el("div", {}, ...field(tr("Address"), baseUrl, tr("The API's base address, ending in /v1 for most.")), ...key.elements(keyEnv));
  const commandPart = el("div", {}, ...field(tr("Command"), command, tr("Any program that speaks ACP, with its arguments.")));
  const fill = () => {
    const k = kind.value;
    const offered = (state.data.models.find((m) => m.kind === k)?.models || []).filter((m) => m.id !== "default");
    models.replaceChildren(...offered.map((m) => el("option", { value: m.id }, m.name)));
    const loading = (state.data.loading_models || []).includes(k);
    listModels.hidden = !PROGRAMS.includes(k) || offered.length > 0 || !isOwner();
    listModels.disabled = loading;
    listModels.textContent = loading ? tr("Asking…") : tr("List models");
    model.placeholder = k === "ollama" ? "llama3.2" : k === "open_ai" ? "gpt-5" : tr("The provider's default");
    modelHelp.textContent = k === "ollama" ? tr("A model pulled on the server.") : k === "open_ai" ? tr("As the API names it.")
      : offered.length ? trn(offered.length, "{n} model offered; empty uses the provider's default.", "{n} models offered; empty uses the provider's default.")
      : tr("Empty uses the provider's default.");
  };
  const show = () => {
    const k = kind.value;
    modelPart.hidden = !k || k === "custom";
    apiPart.hidden = k !== "open_ai";
    commandPart.hidden = k !== "custom";
    fill();
  };
  kind.addEventListener("change", () => { model.value = ""; show(); });
  show();
  // The list arrives after asking; keep it current while the form is open.
  const timer = setInterval(() => (document.contains(models) ? fill() : clearInterval(timer)), 1000);
  return {
    kind,
    elements: [kind, modelPart, apiPart, commandPart],
    read() {
      const k = kind.value;
      if (!k) return null;
      const m = model.value.trim();
      if (k === "custom") return { kind: k, command: command.value.trim() };
      if (k === "ollama") return { kind: k, model: m };
      if (k === "open_ai") return { kind: k, base_url: baseUrl.value.trim(), model: m, api_key_env: key.name(keyEnv) };
      return m ? { kind: k, model: m } : { kind: k };
    },
    // Before saving: what's wrong with a new secret's name or value, thrown.
    check() { if (kind.value === "open_ai") key.check(); },
    // Keep the key's secret for the agent (once it has an id): a new one, one set again, or one
    // widened to it.
    async keep(id) { if (kind.value === "open_ai") await key.keep(id); },
  };
}

// An OpenAI-compatible agent's API key: a secret from the vault, a new secret saved with the
// agent, or (as before, so agents saved that way keep working) an environment variable's name.
function apiKeyPicker(prefix, provider, agent, who, baseUrl) {
  const secrets = [...(state.data.secrets || [])].sort((a, b) => a.name.localeCompare(b.name));
  const saved = provider?.kind === "open_ai" ? provider.api_key_env : null;
  const pick = el("select", { id: `${prefix}-api-key` },
    secrets.map((s) => el("option", { value: `secret:${s.name}`, id: `${prefix}-api-key-${s.name}` }, `${s.name}  ${s.unreadable ? tr("Set it again") : s.hint}`)),
    secrets.length ? el("option", { disabled: true }, "──────────") : null,
    el("option", { value: "new", id: `${prefix}-api-key-new` }, tr("New secret…")),
    el("option", { value: "env", id: `${prefix}-api-key-env` }, tr("An environment variable…")));
  pick.value = saved ? (secretNamed(saved) ? `secret:${saved}` : "env")
    : provider?.kind === "open_ai" ? "env"
    : secretNamed("OPENAI_API_KEY") ? "secret:OPENAI_API_KEY" : "new";
  // A new secret's name follows the address until it's typed in: OPENROUTER_API_KEY for
  // OpenRouter, else OPENAI_API_KEY, with _2 (and so on) when that's taken.
  const suggested = () => {
    const base = /openrouter\.ai/i.test(baseUrl.value) ? "OPENROUTER_API_KEY" : "OPENAI_API_KEY";
    let name = base;
    for (let n = 2; secretNamed(name); n += 1) name = `${base}_${n}`;
    return name;
  };
  const name = el("input", { id: `${prefix}-api-key-name`, class: "mono", autocomplete: "off", spellcheck: "false", value: suggested() });
  let nameTyped = false;
  name.addEventListener("input", () => { nameTyped = true; show(); });
  baseUrl.addEventListener("input", () => { if (!nameTyped) name.value = suggested(); });
  const nameHelp = el("p", { class: "help" });
  const value = secretField(`${prefix}-api-key-value`, { placeholder: tr("Paste the key or token") });
  const newNote = el("p", { class: "help" });
  const newPart = el("div", {}, el("label", { for: name.id }, tr("Secret's name")), name, nameHelp,
    el("label", { for: `${prefix}-api-key-value` }, tr("Value")));
  const valuePart = el("div", {}, value);
  const warning = el("p", { class: "help warn-text", id: `${prefix}-api-key-warning` });
  let fixing = false;
  const fix = el("button", { type: "button", class: "ghost", id: `${prefix}-api-key-fix`, onclick: () => { fixing = true; show(); secretFields.get(`${prefix}-api-key-value`)?.input.focus(); } }, tr("Set it now"));
  const fixPart = el("div", { class: "inline" }, warning, fix);
  const envPart = el("div");
  const chosen = () => (pick.value.startsWith("secret:") ? secretNamed(pick.value.slice("secret:".length)) : null);
  function show() {
    const s = chosen();
    const agentName = who();
    newPart.hidden = pick.value !== "new";
    newNote.hidden = pick.value !== "new";
    envPart.hidden = pick.value !== "env";
    // The value field shows for a new secret, or to set an unreadable one again.
    valuePart.hidden = pick.value !== "new" && !(s?.unreadable && fixing);
    const problem = secretNameProblem(secretName(name.value), null);
    nameHelp.className = problem ? "help error" : "help";
    nameHelp.textContent = problem || (secretName(name.value) !== name.value ? trf("Saved as {name}.", { name: secretName(name.value) }) : "");
    newNote.textContent = trf("Saved as a secret for {agent} only, when you save. Change who can use it in Settings → Secrets.", { agent: agentName });
    // Kept for others: saving widens it to this agent (a new agent is never among them yet).
    const left = s?.scope.kind === "agents" && !(agent && s.scope.agents.includes(agent.id));
    fixPart.hidden = !s || !(s.unreadable || left);
    fix.hidden = !s?.unreadable || fixing;
    warning.textContent = !s ? ""
      : s.unreadable ? trf("{secret} can't be read here. Set it again in Settings → Secrets.", { secret: s.name })
      : trf("{secret} is kept for {names}. Saving lets {agent} use it too.", { secret: s.name, names: scopeWords(s.scope)[0], agent: agentName });
  }
  pick.addEventListener("change", () => { fixing = false; show(); });
  const keyHelp = el("p", { class: "help" }, tr("Rtveli keeps it encrypted and gives it to this agent when it starts."));
  const widened = (scope, id) => (scope.kind === "all" ? scope : { kind: "agents", agents: [...new Set([...scope.agents, id])] });
  return {
    elements(keyEnv) {
      envPart.replaceChildren(...field(tr("Key's environment variable"), keyEnv, tr("Read on the server when the agent starts; the key itself is never stored. Empty for servers without one.")));
      show();
      return [el("label", { for: pick.id }, tr("API key")), pick, keyHelp, fixPart, newPart, valuePart, newNote, envPart];
    },
    name(keyEnv) {
      if (pick.value === "env") return keyEnv.value.trim() || null;
      if (pick.value === "new") return secretName(name.value) || null;
      return chosen()?.name || null;
    },
    check() {
      if (pick.value !== "new") return;
      const problem = secretNameProblem(secretName(name.value), null);
      if (problem) throw new Error(problem);
      if (!secretName(name.value)) throw new Error(tr("Name the secret, like OPENAI_API_KEY."));
      if (!secretValue(`${prefix}-api-key-value`)) throw new Error(tr("Paste the secret's value."));
    },
    async keep(id) {
      const s = chosen();
      const typed = secretValue(`${prefix}-api-key-value`);
      if (pick.value === "new") await command({ command: "set_secret", name: secretName(name.value), value: typed, scope: { kind: "agents", agents: [id] } });
      else if (s && s.unreadable && fixing && typed) await command({ command: "set_secret", name: s.name, value: typed, scope: widened(s.scope, id) });
      else if (s && !scopeAllows(s.scope, id)) await command({ command: "scope_secret", secret: s.id, scope: widened(s.scope, id) });
      dropSecret(`${prefix}-api-key-value`);
    },
  };
}

// An agent's own MCP servers: a name and a command line or address each.
function mcpEditor(servers) {
  const list = el("div", { class: "mcp-list", id: "agent-mcp" });
  const row = (server) => {
    // Headers (`Authorization: Bearer ${GITHUB_TOKEN}`) aren't edited here, but stay as they were.
    const headers = server.headers || [];
    const line = el("div", { class: "mcp-row", title: headers.length ? trf("Sends {headers}", { headers: headers.map((h) => h.name).join(", ") }) : null },
      el("input", { class: "mcp-name", value: server.name, placeholder: "github", autocomplete: "off", "aria-label": tr("Name") }),
      el("input", { class: "mcp-source", value: server.source, placeholder: tr("npx -y some-mcp-server, or https://…"), autocomplete: "off", "aria-label": tr("Command or address") }),
      el("button", { type: "button", class: "ghost", onclick: () => line.remove() }, tr("Remove")));
    line.headers = headers;
    return line;
  };
  list.append(...servers.map(row));
  return {
    elements: [el("label", {}, tr("MCP servers")), list,
      el("button", { type: "button", id: "agent-mcp-add", onclick: () => list.append(row({ name: "", source: "" })) }, tr("Add a server")),
      el("p", { class: "help" }, tr("Tools of its own, next to Rtveli's: a command it starts, or an address it reaches (https://…). A command gets the secrets this agent may use (Settings → Secrets), so keep keys there, not here. Chat-only providers take none."))],
    read: () => [...list.querySelectorAll(".mcp-row")]
      .map((r) => ({ name: r.querySelector(".mcp-name").value.trim(), source: r.querySelector(".mcp-source").value.trim(), ...(r.headers?.length ? { headers: r.headers } : {}) }))
      .filter((s) => s.name || s.source),
  };
}

// Deleting takes two presses, like removing a person.
function deleteButton(id, label, asking, onDelete) {
  const button = el("button", { type: "button", class: "ghost", id }, label);
  let armed = false;
  button.onclick = async () => {
    if (!armed) {
      armed = true;
      button.className = "danger";
      button.textContent = asking;
      return;
    }
    try {
      await onDelete();
      $("dialog").close();
    } catch (e) {
      $("dialog-error").textContent = e.message;
    }
  };
  return el("div", { class: "danger-zone" }, button);
}

// A new agent, or one to change (owners): the same form either way.
// An agent's form: one to change, or a new one (filled in from `preset`, a Marketplace agent).
// An agent's spec as the server keeps it: its state without what the state adds for clients.
// The form starts from it, so fields it doesn't show (or doesn't know yet) survive a save.
const AGENT_STATE_ONLY = ["id", "role", "runs_on", "on_fallback", "status", "direct_channel", "face", "branch", "held", "paused", "thread_limit", "threads_share_folder", "compact_off", "edits_without_asking_in_folder"];
function agentSpecOf(agent) {
  const spec = { ...(agent || {}) };
  for (const key of AGENT_STATE_ONLY) delete spec[key];
  return spec;
}

function agentDialog(agent, preset) {
  const name = el("input", { id: "agent-name", placeholder: "Ada", autocomplete: "off", value: agent?.name || preset?.name || "" });
  const instructions = el("textarea", { id: "agent-instructions", rows: 3, placeholder: tr("You fix failing tests.") });
  instructions.value = agent?.instructions || preset?.instructions || "";
  const named = () => name.value.trim() || tr("this agent");
  const provider = providerPicker("agent", agent?.provider, false, agent, named);
  const effort = el("select", { id: "agent-effort" },
    [["default", tr("The provider's default")], ["low", tr("Low")], ["medium", tr("Medium")], ["high", tr("High")], ["max", tr("Max")]]
      .map(([value, label]) => el("option", { value }, label)));
  effort.value = agent?.effort || "default";
  const effortPart = el("div", {}, ...field(tr("Effort"), effort, tr("How hard it thinks.")));
  const showEffort = () => { effortPart.hidden = !HAS_EFFORT.includes(provider.kind.value); };
  provider.kind.addEventListener("change", showEffort);
  showEffort();
  const fallback = providerPicker("fallback", agent?.fallback, true, agent, named);
  // The look: a shape in a colour, like the desktop app's agent page.
  const look = { ...(agent?.look || preset?.look || lookForId(agent?.id ?? (state.data.agents.reduce((m, a) => Math.max(m, a.id), 0)) + 1)) };
  const preview = el("div", { class: "look-preview" });
  const colors = el("div", { class: "picker-colors" });
  const shapes = el("div", { class: "picker-shapes" });
  const redraw = () => {
    preview.replaceChildren(lookAvatar(look, 64));
    colors.replaceChildren(...SWATCH_ORDER.map((color) => el("button", {
      type: "button", class: "swatch", title: tr(LOOK_NAMES[color] || color), "aria-pressed": String(look.color === color),
      style: `background:${swatchColor(color)}`, onclick: () => { look.color = color; redraw(); },
    })));
    shapes.replaceChildren(...SHAPE_ORDER.map((shape) => el("button", {
      type: "button", class: "shape-choice", title: tr(LOOK_NAMES[shape] || shape), "aria-pressed": String(look.shape === shape),
      onclick: () => { look.shape = shape; redraw(); },
    }, lookAvatar({ shape, color: look.color }, 26))));
  };
  redraw();
  const folder = el("input", { id: "agent-folder", placeholder: `${state.data.agents_folder}/ada`, value: agent?.folder || "" });
  const isolated = el("input", { id: "agent-isolated", type: "checkbox" });
  isolated.checked = agent ? Boolean(agent.isolated) : true;
  const review = el("input", { id: "agent-needs-review", type: "checkbox" });
  review.checked = Boolean(agent?.needs_review);
  const reviewPart = el("div", {}, el("label", { class: "check" }, review, " ", tr("Merging needs an approved review")),
    el("p", { class: "help" }, tr("Its branch merges only once a person or another agent approves it as it is.")));
  const planFirst = el("input", { id: "agent-plan-first", type: "checkbox" });
  planFirst.checked = Boolean(agent?.plan_first);
  const browser = el("input", { id: "agent-browser", type: "checkbox" });
  browser.checked = Boolean(agent?.browser);
  const browse = el("input", { id: "agent-browse", type: "checkbox" });
  browse.checked = Boolean(agent?.browse);
  const browseHelp = el("p", { class: "help" }, tr("Instead of the browser beside the chat: your own Chrome, Edge, Brave or Arc, with your sign-ins, through Browse and its browser extension. Each step asks first until you allow it."));
  // Until Browse is connected: where it stands, and the button that gets it there.
  const browseSetup = el("div", { class: "browse-setup", id: "agent-browse-setup" });
  const browsePart = el("div", {}, el("label", { class: "check" }, browse, " ", tr("Use my Chrome through Browse")), browseHelp, browseSetup);
  const showBrowser = () => {
    browsePart.hidden = !browser.checked;
    const connected = state.data.browse?.state === "ready" && state.data.browse.connected;
    browseSetup.replaceChildren(...(browse.checked && !connected
      ? [browseLine(state.data.browse, "agent-browse-state"), browseButton(state.data, "agent-browse-button")].filter(Boolean) : []));
  };
  browser.addEventListener("change", showBrowser);
  // Turned on, Rtveli looks at where Browse stands, so the form can say what's left to do.
  browse.addEventListener("change", async () => {
    if (browse.checked && isOwner()) {
      await api("/api/command", { method: "POST", body: JSON.stringify({ command: "check_browser" }) });
      state.data.browse = (await api("/api/state")).browse;
    }
    showBrowser();
  });
  showBrowser();
  // How many threads it works on at once: on a branch of its own only, since threads in one
  // folder would change the same files.
  const atOnce = el("input", { id: "agent-threads-at-once", type: "number", min: 1, max: 8, step: 1, value: agent?.threads_at_once ?? 3 });
  const atOnceHelp = el("p", { class: "help", id: "agent-threads-at-once-help" });
  const showAtOnce = () => {
    const who = name.value.trim() || tr("It");
    atOnce.disabled = !isolated.checked;
    if (!isolated.checked) atOnce.value = 1;
    else if (Number(atOnce.value) < 1 || atOnce.value === "") atOnce.value = agent?.threads_at_once > 1 ? agent.threads_at_once : 3;
    atOnceHelp.textContent = isolated.checked ? trf("How many threads {name} works on at the same time. More wait their turn.", { name: who })
      : trf("{name} works without a branch of its own, so its threads run one at a time: they'd change the same files.", { name: who });
  };
  isolated.addEventListener("change", showAtOnce);
  name.addEventListener("input", showAtOnce);
  showAtOnce();
  const showReview = () => { reviewPart.hidden = !isolated.checked; };
  isolated.addEventListener("change", showReview);
  showReview();
  // When Rtveli compacts its context by itself, as the desktop's editor: a choice of two radios,
  // at a percent stepped by 5 (stepping picks it), or never.
  const clampAt = (n) => Math.min(95, Math.max(10, n));
  let compactValue = clampAt(agent?.compact_at ?? 80);
  const compactAt = el("input", { id: "agent-compact-at", type: "radio", name: "agent-compact" });
  const compactNever = el("input", { id: "agent-compact-never", type: "radio", name: "agent-compact" });
  compactNever.checked = agent ? agent.compact_at == null : false;
  compactAt.checked = !compactNever.checked;
  const compactWords = el("span", {});
  const less = el("button", { type: "button", class: "stepper", id: "agent-compact-at-less", title: tr("Less full"), "aria-label": tr("Less full") }, "−");
  const more = el("button", { type: "button", class: "stepper", id: "agent-compact-at-more", title: tr("Fuller"), "aria-label": tr("Fuller") }, "+");
  const showCompact = () => {
    compactWords.textContent = trf("When it's {n}% full", { n: compactValue });
    less.disabled = compactValue <= 10;
    more.disabled = compactValue >= 95;
  };
  const step = (by) => { compactValue = clampAt(compactValue + by); compactAt.checked = true; showCompact(); };
  less.addEventListener("click", () => step(-5));
  more.addEventListener("click", () => step(5));
  showCompact();
  const compactPart = el("div", {},
    el("label", { id: "agent-compact-label" }, tr("Compact its context")),
    el("div", { id: "agent-compact", class: "compact-choice", role: "radiogroup", "aria-labelledby": "agent-compact-label" },
      el("div", { class: "compact-at" }, el("label", { class: "check" }, compactAt, " ", compactWords), less, more),
      el("label", { class: "check" }, compactNever, " ", tr("Never by itself"))),
    el("p", { class: "help" }, tr("Long conversations get slow and costly. Rtveli shortens the agent's context between turns, with the provider's own compact where it has one, or by having the agent write notes and start afresh.")));
  // What it may do without asking, and who may ask it, as the desktop's editor: chat-only
  // providers take no tools, so nothing to allow; who asks is a server's question, not a desktop's.
  let access = agent?.access || "ask_first";
  let askedBy = agent?.asked_by || "everyone";
  const ACCESS = [
    ["ask_first", "agent-access-ask", tr("Ask first"), tr("It asks you before changing files or running commands, unless a permission rule says yes.")],
    ["workspace_only", "agent-access-workspace", tr("Workspace only"), tr("It reads and changes files in its folder without asking, except its settings and git files. Commands, the network and other folders still ask.")],
    ["full_access", "agent-access-full", tr("Full access"), tr("It does what it decides without asking: any command, any file. Deny rules still refuse.")],
  ];
  const ASKED_BY = [["everyone", "agent-asked-by-everyone", tr("Everyone here")], ["owners", "agent-asked-by-owners", tr("Owners only")]];
  const accessButtons = ACCESS.map(([value, id, label]) => el("button", { type: "button", id, onclick: () => { access = value; showAccess(); } }, label));
  const askedButtons = ASKED_BY.map(([value, id, label]) => el("button", { type: "button", id, onclick: () => { askedBy = value; showAccess(); } }, label));
  const accessHelp = el("p", { class: "help", id: "agent-access-help" });
  const lookOnly = el("p", { class: "help" }, tr("Planning and questions on the side stay read-only."));
  const chatOnly = el("p", { class: "help", id: "agent-access-chat-only" }, tr("Chat-only models don't use tools."));
  const accessPart = el("div", { class: "access-part" },
    el("label", { id: "agent-access-label" }, tr("What it may do")),
    el("div", { class: "segmented", id: "agent-access", role: "group", "aria-labelledby": "agent-access-label" }, accessButtons),
    accessHelp, lookOnly, chatOnly,
    state.data.desktop ? null : el("div", {},
      el("label", { id: "agent-asked-by-label" }, tr("Who may ask it")),
      el("div", { class: "segmented", id: "agent-asked-by", role: "group", "aria-labelledby": "agent-asked-by-label" }, askedButtons),
      el("p", { class: "help" }, tr("Owners only: members can read its chats but not ask it anything, start its threads or run workflows with it. Do this for agents that hold secrets."))));
  const showAccess = () => {
    const chat = ["ollama", "open_ai"].includes(provider.kind.value);
    accessButtons.forEach((button, i) => { button.setAttribute("aria-pressed", String(ACCESS[i][0] === access)); button.disabled = chat; });
    askedButtons.forEach((button, i) => button.setAttribute("aria-pressed", String(ASKED_BY[i][0] === askedBy)));
    // A provider that already edits and runs sandboxed commands in its folder by itself (Codex,
    // as the core's `edits_without_asking_in_folder`) gets nothing more from Workspace only.
    const sandboxed = provider.kind.value === "codex";
    const named = { provider: providerLabel(provider.kind.value) };
    accessHelp.textContent = sandboxed && access === "ask_first" ? trf("{provider} edits in its folder and runs sandboxed commands without asking; it asks before anything outside it.", named)
      : sandboxed && access === "workspace_only" ? trf("{provider} edits in its folder and runs sandboxed commands without asking; it asks before anything outside it (the same as Ask first for {provider}).", named)
      : ACCESS.find(([value]) => value === access)?.[3] || "";
    accessHelp.classList.toggle("warn-text", access === "full_access");
    accessHelp.hidden = chat;
    lookOnly.hidden = chat;
    chatOnly.hidden = !chat;
  };
  provider.kind.addEventListener("change", showAccess);
  showAccess();
  const servers = mcpEditor(agent?.mcp_servers || []);
  let created = null;
  // Until someone types a folder, a new agent's follows its name, like the desktop app's form.
  let folderTyped = Boolean(agent);
  folder.addEventListener("input", () => { folderTyped = true; });
  name.addEventListener("input", () => {
    if (!folderTyped) folder.value = name.value.trim() ? `${state.data.agents_folder}/${name.value.trim()}` : "";
  });
  dialog(agent ? trf("Edit {name}", { name: agent.name }) : tr("New agent"), [
    preview, colors, shapes,
    ...field(tr("Name"), name, tr("A short handle; mention it with @.")),
    ...field(tr("Instructions"), instructions),
    el("label", { for: provider.kind.id }, tr("Provider")), provider.kind,
    el("p", { class: "help" }, tr("It runs on this server, on the plans signed in here.")), ...provider.elements.slice(1),
    effortPart,
    el("label", { for: fallback.kind.id }, tr("Fallback")), fallback.kind,
    el("p", { class: "help" }, tr("Where it carries on when its provider's plan hits a limit.")), ...fallback.elements.slice(1),
    ...field(tr("Folder"), folder, tr("A full path on the server, where it works.")),
    el("label", { class: "check" }, isolated, " ", tr("Work on a branch of its own")),
    el("p", { class: "help" }, tr("When the folder is in a git repository, the agent works on its own branch, in a copy of its own, so agents never touch each other's files. You merge its work when it's ready.")),
    reviewPart,
    el("label", { for: atOnce.id }, tr("Threads at once")), atOnce, atOnceHelp,
    el("label", { class: "check" }, planFirst, " ", tr("Plan before acting")),
    el("p", { class: "help" }, tr("What people ask, it first answers with a plan, and changes nothing until someone approves it.")),
    el("label", { class: "check" }, browser, " ", tr("Can use the browser")),
    el("p", { class: "help" }, tr("It opens pages in the browser beside the chat, reads them, clicks and types, to check what it builds: you see it there. Pages on this computer open at once; another site asks you first.")),
    browsePart,
    accessPart,
    compactPart,
    ...servers.elements,
    agent ? deleteButton("agent-delete", tr("Delete agent"), trf("Delete {name} and its chat? Press again", { name: agent.name }), async () => {
      await api("/api/command", { method: "POST", body: JSON.stringify({ command: "delete_agent", agent: agent.id }) });
      if (state.channel === agent.direct_channel) state.channel = null;
      refresh();
    }) : null,
  ], agent ? tr("Save") : tr("Create"), async () => {
    const k = provider.kind.value;
    const chosen = HAS_EFFORT.includes(k) && effort.value !== "default" ? effort.value : null;
    // What the form doesn't show is kept as it is, so saving here never undoes what another
    // client set.
    const spec = {
      ...agentSpecOf(agent),
      name: name.value, instructions: instructions.value, provider: provider.read(), folder: folder.value,
      fallback: fallback.read(), effort: chosen, look: { ...look }, isolated: isolated.checked,
      mcp_servers: servers.read(), needs_review: isolated.checked && review.checked, plan_first: planFirst.checked,
      // Chat-only providers take no tools, so no browser.
      browser: browser.checked && !["ollama", "open_ai"].includes(k),
      browse: browser.checked && browse.checked,
      // Kept as it was while it has no branch of its own: it runs one at a time then anyway.
      threads_at_once: isolated.checked ? Math.min(8, Math.max(1, Math.round(Number(atOnce.value) || 3))) : (agent?.threads_at_once ?? 3),
      compact_at: compactNever.checked ? null : compactValue,
      access, asked_by: askedBy,
    };
    provider.check();
    fallback.check();
    // An API key's secret is kept for the agent first; a new agent gets its id first. Made once,
    // it's changed from then on, if keeping the secret was refused.
    const id = agent?.id ?? created;
    if (id != null) {
      await provider.keep(id);
      await fallback.keep(id);
    }
    const change = id != null ? { command: "update_agent", agent: id, spec } : { command: "create_agent", spec };
    const answer = await api("/api/command", { method: "POST", body: JSON.stringify(change) });
    if (answer.outcome?.AgentCreated != null) {
      created = answer.outcome.AgentCreated;
      state.opening = created;
      refresh();
      await provider.keep(created);
      await fallback.keep(created);
    }
    refresh();
    return true;
  });
}

// A new group channel, or one to change (owners).
function channelDialog(channel) {
  const name = el("input", { id: "channel-name", placeholder: "launch", autocomplete: "off", value: channel?.name || "" });
  const topic = el("input", { id: "channel-topic", placeholder: tr("Ship v2 by Friday"), value: channel?.topic || "" });
  const checks = el("div", { class: "checks", id: "channel-members" }, state.data.agents.map((a) => {
    const box = el("input", { type: "checkbox", value: a.id });
    box.checked = Boolean(channel?.members.includes(a.id));
    return el("label", {}, box, a.name);
  }));
  const lead = el("select", { id: "channel-lead" }, el("option", { value: "" }, tr("Nobody")), state.data.agents.map((a) => el("option", { value: a.id }, a.name)));
  lead.value = channel?.lead == null ? "" : String(channel.lead);
  dialog(channel ? trf("Edit #{name}", { name: channel.name }) : tr("New channel"), [
    ...field(tr("Name"), name), ...field(tr("Topic"), topic), el("label", {}, tr("Agents")), checks,
    ...field(tr("Lead"), lead, tr("Messages that mention nobody go to the lead, who splits bigger work into tasks for the others. It must be one of the agents above.")),
    channel ? el("p", { class: "help" }, tr("Agents taken out stop working here; what they said stays.")) : null,
    channel ? deleteButton("channel-delete", tr("Delete channel"), trf("Delete #{name} and its history? Press again", { name: channel.name }), async () => {
      await api("/api/command", { method: "POST", body: JSON.stringify({ command: "delete_channel", channel: channel.id }) });
      if (state.channel === channel.id) state.channel = null;
      refresh();
    }) : null,
  ], channel ? tr("Save") : tr("Create"), async () => {
    const members = [...checks.querySelectorAll("input:checked")].map((c) => Number(c.value));
    const spec = { name: name.value, topic: topic.value, members, lead: lead.value ? Number(lead.value) : null };
    const command = channel ? { command: "update_channel", channel: channel.id, spec } : { command: "create_channel", spec };
    const answer = await api("/api/command", { method: "POST", body: JSON.stringify(command) });
    if (answer.outcome?.ChannelCreated) state.channel = answer.outcome.ChannelCreated;
    refresh();
    return true;
  });
}

$("new-agent").addEventListener("click", () => agentDialog(null));
$("new-channel").addEventListener("click", () => channelDialog(null));
$("new-workflow").addEventListener("click", () => newWorkflow());

// The language first, so the page's first words are in it.
loadLanguage().finally(start);


// The Marketplace: apps (MCP servers) to add to agents, ready-made agents to start from, and
// skills to add, from the catalog Rtveli ships (`assets/catalog.json`), as the desktop app has it.
// `keep`: set secrets an app reads whose scope leaves out a picked agent, and whether Add lets those
// agents use them too (on unless unticked); `error`: why the last Add was refused.
const market = { tab: "apps", query: "", open: null, picked: new Set(), catalog: null, keep: new Map(), error: null };
async function openMarket() {
  state.page = "market";
  render();
  await loadCatalog();
}
// The catalog, read once, then the page that wants it drawn again.
async function loadCatalog() {
  if (market.catalog) return;
  try { market.catalog = await (await fetch("/catalog.json")).json(); } catch (e) { showError(e.message); }
  if (state.page === "market" || state.page === "settings") render();
}
// The agents that already call an app's server, by its name.
const agentsWithApp = (app) => state.data.agents.filter((a) => (a.mcp_servers || []).some((m) => m.name.toLowerCase() === app.mcp.name.toLowerCase()));
// Where each variable an app reads stands: "set" (in the vault, readable, or where Rtveli runs),
// "again" (in the vault, but its value can't be read here) or "missing".
function appNeeds(app) {
  const known = (state.data.app_secrets || []).find((x) => x.app === app.id) || {};
  return app.needs.map((name) => {
    const secret = secretNamed(name);
    const set = (known.vault || []).includes(name) || (known.environment || []).includes(name);
    return { name, secret, state: set ? "set" : secret?.unreadable ? "again" : "missing" };
  });
}
// Add an app to the picked agents in one step, with the keys typed for it, kept for those agents.
// Keys it reads that are set but kept for others are widened first, when that's left ticked.
async function addApp(app) {
  const has = agentsWithApp(app).map((a) => a.id);
  const agents = [...market.picked].filter((id) => !has.includes(id) && agentOf(id));
  if (!agents.length) return;
  const secrets = {};
  const again = [];
  const widen = [];
  for (const need of appNeeds(app)) {
    const value = secretValue(`market-secret-${app.id}-${need.name}`);
    if (need.state === "missing" && value) secrets[need.name] = value;
    if (need.state === "again" && value) again.push([need, value]);
    if (need.state === "set" && need.secret?.scope.kind === "agents" && market.keep.get(need.name) !== false && agents.some((id) => !need.secret.scope.agents.includes(id))) widen.push(need.secret);
  }
  const union = (scope) => (scope.kind === "all" ? scope : { kind: "agents", agents: [...new Set([...scope.agents, ...agents])] });
  market.error = null;
  try {
    // One by that name can't be read here: it's set again, as the vault's editor would.
    for (const [need, value] of again) await command({ command: "set_secret", name: need.name, value, scope: union(need.secret.scope) });
    for (const secret of widen) await command({ command: "scope_secret", secret: secret.id, scope: union(secret.scope) });
    await command({ command: "add_app", app: app.id, agents, ...(Object.keys(secrets).length ? { secrets } : {}) });
  } catch (e) {
    market.error = e.message;
    refresh();
    return;
  }
  for (const need of app.needs) dropSecret(`market-secret-${app.id}-${need}`);
  market.open = null;
  market.picked.clear();
  market.keep.clear();
  refresh();
}
// The keys an app reads, on its card: a tick for each that's set, a warning for each that isn't.
function needsRow(app) {
  if (!app.needs.length || !isOwner()) return null;
  const words = { set: tr("Set"), again: tr("Set it again"), missing: tr("Not set yet") };
  return el("div", { class: "secret-needs" }, appNeeds(app).map((need) => el("span", {
    class: `secret-need ${need.state === "set" ? "set" : "missing"}`, id: `market-need-${app.id}-${need.name}`, title: words[need.state],
  }, el("span", { class: "need-mark" }, icon(need.state === "set" ? "check" : "circle-alert", 12)), el("span", { class: "mono" }, need.name))));
}
// In the open Add panel: each key it reads, set (and for whom) or a field to paste it in.
function needsPanel(app, picked) {
  if (!app.needs.length) return [];
  const needs = appNeeds(app);
  const names = (ids) => ids.map((id) => agentOf(id)?.name).filter(Boolean);
  const note = el("p", { class: "note", id: `market-needs-note-${app.id}` });
  const say = () => {
    const left = needs.filter((n) => n.state !== "set" && !secretValue(`market-secret-${app.id}-${n.name}`)).map((n) => n.name);
    note.hidden = needs.every((n) => n.state === "set");
    note.textContent = left.length ? trf("{app} needs {names} to start. Add them now, or later in Settings → Secrets.", { app: app.name, names: left.join(", ") })
      : tr("Saved encrypted on the server, for the agents you picked.");
  };
  const lines = needs.map((need) => {
    if (need.state === "set") {
      const scope = need.secret?.scope;
      const left = scope?.kind === "agents" ? picked.filter((id) => !scope.agents.includes(id)) : [];
      const keep = el("input", { type: "checkbox", id: `market-scope-${app.id}-${need.name}`, onchange: (event) => market.keep.set(need.name, event.target.checked) });
      keep.checked = market.keep.get(need.name) !== false;
      return el("div", { class: "secret-need-line" },
        el("div", { class: "secret-need-set" }, el("span", { class: "mono" }, need.name), need.secret ? el("span", { class: "note" }, need.secret.hint) : null, el("span", { class: "ok-text" }, tr("Set"))),
        left.length ? el("p", { class: "note" }, trf("It's kept for {names}.", { names: scopeWords(scope)[0] })) : null,
        left.length ? el("label", { class: "secret-check" }, keep, trf("Let {picked} use it too", { picked: someNames(names(left)) })) : null);
    }
    return el("div", { class: "secret-need-line" }, el("label", { class: "mono", for: `market-secret-${app.id}-${need.name}` }, need.name),
      secretField(`market-secret-${app.id}-${need.name}`, { placeholder: trf("Paste {name}", { name: need.name }), onInput: say, onEnter: () => $(`market-add-${app.id}`)?.click() }));
  });
  say();
  return [el("div", { class: "secret-need-group" }, el("div", { class: "note strong" }, tr("Keys it needs")), ...lines, note)];
}
function renderMarket(data) {
  const catalog = market.catalog;
  const q = market.query.trim().toLowerCase();
  const hit = (...texts) => !q || texts.some((t) => (t || "").toLowerCase().includes(q));
  const owner = isOwner();
  const card = (id, face, name, line, about, ...rest) => el("div", { class: "market-card", id },
    el("div", { class: "market-head" }, face, el("div", { class: "lines" }, el("strong", {}, name), el("div", { class: "note" }, line))),
    el("p", { class: "note market-about" }, about), ...rest);
  const face = (app) => {
    // Playwright's masks are wide and short: a third larger, they stand as tall as the other marks.
    const mark = appLogo(app.id, app.id === "playwright" ? 24 : 18);
    return mark ? el("span", { class: "tile market-logo" }, mark) : el("span", { class: "tile market-initial" }, app.name.slice(0, 1).toUpperCase());
  };
  let cards = [];
  if (catalog && market.tab === "apps") {
    cards = catalog.apps.filter((a) => hit(a.name, a.about, a.publisher, a.tags.join(" "))).map((app) => {
      const has = agentsWithApp(app);
      const open = market.open === app.id;
      const actions = el("div", { class: "market-actions" },
        owner && data.agents.length ? el("button", { id: `market-install-${app.id}`, class: open ? "ghost" : null, onclick: () => { market.open = open ? null : app.id; market.picked.clear(); market.keep.clear(); market.error = null; render(); } }, open ? tr("Close") : tr("Add to agents…")) : null,
        el("span", { class: "grow" }),
        el("a", { class: "ghost-link", href: app.homepage, target: "_blank", rel: "noopener noreferrer" }, icon("external-link", 14), tr("Homepage")));
      const pick = open ? el("div", { class: "market-pick" },
        el("div", { class: "chips" }, data.agents.map((a) => {
          const already = has.some((h) => h.id === a.id);
          const on = already || market.picked.has(a.id);
          return el("button", { type: "button", class: "chip", id: `market-agent-${app.id}-${a.id}`, "aria-pressed": String(on), disabled: already,
            onclick: () => { if (market.picked.has(a.id)) market.picked.delete(a.id); else market.picked.add(a.id); render(); } }, agentFace(a.id, 16), el("span", {}, a.name));
        })),
        ...needsPanel(app, [...market.picked].filter((id) => !has.some((h) => h.id === id))),
        el("div", {}, el("button", { class: "primary", id: `market-add-${app.id}`, disabled: market.picked.size === 0, onclick: () => addApp(app) }, tr("Add"))),
        market.error ? el("p", { class: "error", id: `market-error-${app.id}` }, market.error) : null) : null;
      return card(`market-app-${app.id}`, face(app), app.name, app.tags.length ? `${app.publisher} · ${app.tags.join(", ")}` : app.publisher, app.about,
        needsRow(app),
        has.length ? el("div", { class: "market-added" }, icon("check", 13), trf("Added to {agents}", { agents: has.map((a) => a.name).join(", ") })) : null,
        actions, pick);
    });
  } else if (catalog && market.tab === "agents") {
    cards = catalog.agents.filter((a) => hit(a.name, a.about)).map((a) => card(`market-agent-${a.id}`, lookAvatar(a.look, 32), a.name, tr("Agent"), a.about,
      owner ? el("div", { class: "market-actions" }, el("button", { id: `market-install-${a.id}`, onclick: () => agentDialog(null, a) }, tr("Use"))) : null));
  } else if (catalog) {
    const have = new Set((data.skills || []).map((s) => s.name));
    cards = catalog.skills.filter((s) => hit(s.name, s.description)).map((s) => {
      const added = have.has(s.name);
      return card(`market-skill-${s.id}`, el("span", { class: "tile" }, "/"), `/${s.name}`, tr("Skill"), s.description,
        owner ? el("div", { class: "market-actions" }, el("button", { id: `market-install-${s.id}`, disabled: added,
          onclick: () => run({ command: "create_skill", spec: { name: s.name, description: s.description, text: s.text } }).then(refresh) }, icon(added ? "check" : "plus", 14), added ? tr("Added") : tr("Add"))) : null);
    });
  }
  const intro = { apps: tr("Tools agents call through MCP. Add one to the agents that need it."), agents: tr("Ready-made agents. Start from one, then pick what it runs on."), skills: tr("Instructions any agent follows when a message starts with /name.") }[market.tab];
  const search = el("input", { id: "market-search", type: "search", placeholder: tr("Search the Marketplace"), value: market.query, autocomplete: "off" });
  search.addEventListener("input", () => { market.query = search.value; render(); $("market-search")?.focus(); const box = $("market-search"); if (box) box.setSelectionRange(box.value.length, box.value.length); });
  $("page").replaceChildren(
    el("div", { class: "market-title" }, el("h2", {}, tr("Marketplace")), search),
    el("div", { class: "market-tabs" }, segmented("market-tab", [["apps", tr("Apps")], ["agents", tr("Agents")], ["skills", tr("Skills")]], market.tab, (v) => { market.tab = v; market.open = null; render(); }), el("span", { class: "note" }, intro)),
    !catalog ? el("p", { class: "note" }, tr("Loading…"))
      : cards.length ? el("div", { class: "market-grid" }, cards)
      : el("div", { class: "welcome" }, el("div", { class: "heading" }, tr("Nothing matches")), el("div", { class: "hint" }, tr("Try another word."))));
}
