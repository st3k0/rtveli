// Rtveli's web client. It reads state from the server's API, sends the core's commands, and
// refreshes when the server's WebSocket says something changed. Everything from the server is
// shown as text (never as HTML), so nothing an agent writes can run in the page.
"use strict";

const TOKEN_KEY = "rtveli.token";
const state = { token: null, data: null, channel: null, view: null, socket: null, timer: null, refreshing: false, again: false };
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
    throw new Offline("Can't reach Rtveli. Trying again…");
  }
  const body = await response.json().catch(() => ({}));
  if (response.status === 401) {
    // Only if it's still our token: a request sent before signing in with a new link must not
    // sign that new link out.
    if (token === state.token) signOut(body.error || "Please sign in again.");
    throw new Error(body.error || "unauthorized");
  }
  if (!response.ok) throw new Error(body.error || `HTTP ${response.status}`);
  return body;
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

function start() {
  const hash = new URLSearchParams(location.hash.slice(1));
  if (hash.get("token")) {
    localStorage.setItem(TOKEN_KEY, hash.get("token"));
    history.replaceState(null, "", location.pathname);
  }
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
  if (new URLSearchParams(location.hash.slice(1)).get("token")) start();
});

function signOut(message) {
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
  try {
    state.data = await api("/api/state");
    if (!state.channel || !state.data.channels.some((c) => c.id === state.channel)) {
      state.channel = state.data.channels[0]?.id ?? null;
    }
    state.view = state.channel ? await fetchMessages(state.channel, state.view) : null;
    // Back after losing the server: clear its banner (a command's error stays until the next command).
    if (state.offline) showError(null);
    state.offline = false;
    render();
  } catch (e) {
    if (!state.token) return;
    if (!(e instanceof Offline)) console.error(e);
    state.offline = true;
    showError(e.message);
  } finally {
    state.refreshing = false;
    if (state.again) {
      state.again = false;
      refresh();
    }
  }
}

// A channel's messages: only what changed since `held` (what we have of it), merged by id.
const KEPT_MESSAGES = 300;

async function fetchMessages(channel, held) {
  const ours = held && held.channel === channel;
  const since = ours ? `?epoch=${held.epoch}&since=${held.rev}` : "";
  const answer = await api(`/api/channels/${channel}${since}`);
  if (answer.complete || !ours || answer.epoch !== held.epoch) {
    // A full set, or changes against a run of the server we don't have: start over if needed.
    return answer.complete ? answer : fetchMessages(channel, null);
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
  return { ...answer, rev: Math.max(answer.rev, held.rev), messages: messages.slice(-KEPT_MESSAGES) };
}

// Rendering

const HUES = [265, 150, 45, 320, 200, 95, 15, 285];
const hue = (seed) => HUES[((seed % HUES.length) + HUES.length) % HUES.length];
const agentOf = (id) => state.data.agents.find((a) => a.id === id);
const agentName = (id) => agentOf(id)?.name ?? "An agent";
const isOwner = () => state.data?.me?.role === "owner";
const channelOf = (id) => state.data?.channels.find((c) => c.id === id);
const busy = (status) => status === "Working" || status === "Starting";
// The channel's agents that are working or starting.
const busyIn = (channel) => channel.sessions.filter((s) => busy(s.status));
// Whether a workflow run still waits for its approval.
const waitingRun = (run) => state.data.workflows.some((w) => w.run && w.run.id === run);
const isMine = (m) => m.author.kind === "person" && m.author.id === state.data.me.id;
// Step groups the reader opened or closed, against the default (open while running).
const toggled = new Set();

function avatar(kind, id, name, size, status) {
  const node = el("span", {
    class: `avatar${kind === "person" ? " person" : ""}`,
    style: `width:${size}px;height:${size}px;font-size:${Math.round(size * 0.46)}px;background:oklch(64% 0.13 ${hue(kind === "person" ? id * 7 + 3 : id)})`,
    "aria-hidden": "true",
  }, ((name || "?").match(/[\p{L}\p{N}]/u)?.[0] || "?").toUpperCase());
  if (status) node.append(el("span", { class: `badge ${status}` }));
  return node;
}
const agentFace = (id, size, status) => avatar("agent", id, agentName(id), size, status);

// Times in this browser's time zone.
const clock = (at) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
const sameDay = (a, b) => new Date(a).toDateString() === new Date(b).toDateString();
function dayLabel(at) {
  const now = Date.now();
  if (sameDay(at, now)) return "Today";
  if (sameDay(at, now - 86400000)) return "Yesterday";
  return new Date(at).toLocaleDateString([], { weekday: "short", day: "numeric", month: "short" });
}
const short = (at) => (sameDay(at, Date.now()) ? clock(at) : dayLabel(at));

function render() {
  const data = state.data;
  $("me").textContent = data.me.name;
  $("me-role").textContent = data.me.role === "owner" ? "Owner" : "Member";
  $("me-avatar").replaceChildren(avatar("person", data.me.id, data.me.name, 26));
  $("place").textContent = location.host;
  for (const node of document.querySelectorAll(".owner-only")) node.hidden = !isOwner();
  $("stop-all").hidden = !isOwner() || !data.busy;
  renderSidebar(data);
  renderChannel(data, state.view);
}

function previewLine(preview) {
  if (!preview) return "";
  const a = preview.author;
  const who = a.kind === "agent" ? a.name : a.kind === "person" ? (a.id === state.data.me.id ? "You" : a.name) : a.kind === "user" ? "Someone" : null;
  return who ? `${who}: ${preview.text}` : preview.text;
}

function rowButton(current, onclick, face, name, tag, when, line, marker) {
  return el("li", {}, el("button", { class: "row", onclick, "aria-current": String(current) },
    face,
    el("div", { class: "lines" },
      el("div", { class: "top" }, el("span", { class: "name" }, name), tag ? el("span", { class: "tag" }, tag) : null,
        when ? el("span", { class: "when" }, when) : null),
      el("div", { class: "line" }, el("span", {}, line), marker ? el("span", { class: `dot ${marker}` }) : null))));
}

function renderSidebar(data) {
  const query = $("search").value.trim().toLowerCase();
  const matches = (...texts) => !query || texts.some((t) => (t || "").toLowerCase().includes(query));
  const note = (text) => (query ? [] : [el("li", { class: "empty-note" }, text)]);

  const groups = data.channels.filter((c) => c.kind === "group" && matches(c.name, c.topic));
  $("channels").replaceChildren(...(groups.length ? groups.map((c) => {
    const members = c.members.slice(0, 2);
    const face = members.length === 0 ? el("span", { class: "tile" }, "#")
      : members.length === 1 ? agentFace(members[0], 32)
      : el("span", { class: "cluster" }, agentFace(members[0], 22), agentFace(members[1], 22));
    const marker = c.asking ? "warn" : busyIn(c).length ? "info" : null;
    return rowButton(state.channel === c.id, () => openChannel(c.id), face, `# ${c.name}`, null,
      c.preview ? short(c.preview.at) : null, previewLine(c.preview) || c.topic || "", marker);
  }) : note("No channels yet.")));

  const workflows = data.workflows.filter((w) => matches(w.name));
  $("workflows").replaceChildren(...(workflows.length ? workflows.flatMap((w) => {
    const status = w.run ? (w.run.status === "awaiting_approval" ? "Waiting for approval" : "Running") : !w.enabled ? "Paused" : (w.schedule_text || "By hand");
    const marker = w.run ? (w.run.status === "awaiting_approval" ? "warn" : "info") : null;
    const item = rowButton(false, () => openChannel(w.channel), el("span", { class: "tile" }, "✦"), w.name, null, null, status, marker);
    return w.run ? [item] : [item, el("li", {}, el("button", { class: "run-now", onclick: () => run({ command: "run_workflow", workflow: w.id }) }, "Run now"))];
  }) : note("Workflows run steps on a schedule.")));

  const agents = data.agents.filter((a) => matches(a.name));
  $("agents").replaceChildren(...(agents.length ? agents.map((a) => {
    const direct = channelOf(a.direct_channel);
    const kind = { claude_code: "Claude Code", codex: "Codex", gemini: "Gemini", ollama: "Ollama", open_ai: "OpenAI API", custom: "Custom" }[a.provider?.kind] || null;
    return rowButton(state.channel === a.direct_channel, () => openChannel(a.direct_channel), agentFace(a.id, 32, a.status), a.name, kind,
      direct?.preview ? short(direct.preview.at) : null, previewLine(direct?.preview) || a.role || "No messages yet", busy(a.status) ? "info" : null);
  }) : note("No agents yet.")));
}
$("search").addEventListener("input", () => state.data && renderSidebar(state.data));

function openChannel(id) {
  if (!id) return;
  state.channel = id;
  $("hint").hidden = true;
  refresh();
}

function renderChannel(data, view) {
  if (!view) {
    $("title").textContent = "No channel yet";
    $("subtitle").textContent = isOwner() ? "Create an agent or a channel to begin." : "The owner hasn't set anything up yet.";
    for (const id of ["messages", "asks", "members", "head-face"]) $(id).replaceChildren();
    return;
  }
  const channel = channelOf(view.channel);
  if (!channel) return;
  const direct = channel.kind === "direct";
  const agent = direct ? agentOf(channel.members[0]) : null;
  $("head-face").replaceChildren(direct && agent ? agentFace(agent.id, 30, agent.status) : el("span", { class: "tile" }, "#"));
  $("title").textContent = channel.name;
  $("subtitle").textContent = direct ? [agent?.runs_on, agent?.folder].filter(Boolean).join(" · ") : (channel.topic || "No topic");
  const shown = channel.members.slice(0, 4);
  $("members").replaceChildren(direct ? [] : el("span", { class: "stack", title: channel.members.map(agentName).join(", ") },
    shown.map((id) => agentFace(id, 24, channel.sessions.find((s) => s.agent === id)?.status)),
    channel.members.length > shown.length ? el("span", { class: "more" }, `+${channel.members.length - shown.length}`) : null));
  $("text").placeholder = direct ? `Message ${channel.name}` : `Message #${channel.name}`;
  $("route").textContent = direct ? `Goes to ${channel.name}.`
    : channel.members.length === 0 ? "Nobody's here to answer yet."
    : channel.members.length === 1 ? `Goes to ${agentName(channel.members[0])}. Type @ to reach someone else.`
    : "Type @ and a name to ask an agent, or @all for everyone.";

  const scroller = $("scroller");
  const atBottom = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 40;
  const nodes = blocks(view.messages).map((b) => block(b, channel));
  if (!view.messages.length) nodes.push(welcome(channel, agent));
  nodes.push(...working(channel));
  $("messages").replaceChildren(...nodes);
  if (atBottom) scroller.scrollTop = scroller.scrollHeight;

  $("asks").replaceChildren(...channel.permissions.map((p) => el("div", { class: "ask" },
    agentFace(p.agent, 28),
    el("div", { style: "flex:1;min-width:0" },
      el("div", { class: "card-label note" }, `${agentName(p.agent)} asks to`),
      el("div", { class: "what" }, p.request.title),
      el("div", { class: "actions" }, p.request.options.map((option, i) => el("button", {
        class: i === 0 && option.kind.startsWith("allow") ? "primary" : null,
        onclick: () => run({ command: "answer_permission", channel: channel.id, agent: p.agent, option_id: option.id }),
      }, option.name)))))));
  $("stop").hidden = busyIn(channel).length === 0;
}

// The history, grouped: day lines, your bubbles, each author's turn (tool calls folded into
// steps), and events.
const EVENTS = ["handoff", "workflow_step", "approval"];
const TURN_GAP = 10 * 60 * 1000;

function blocks(messages) {
  const out = [];
  let day = null, lastAt = 0;
  const key = (a) => `${a.kind}:${a.id ?? ""}`;
  for (const m of messages) {
    if (!day || !sameDay(day, m.at)) { day = m.at; out.push({ type: "day", label: dayLabel(m.at) }); }
    if (EVENTS.includes(m.body.type) || m.author.kind === "system") out.push({ type: "event", m });
    else if (isMine(m)) out.push({ type: "mine", m });
    else {
      const last = out[out.length - 1];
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

function block(b, channel) {
  switch (b.type) {
    case "day": return el("div", { class: "day" }, b.label);
    case "mine": return el("div", { class: "mine" }, el("div", { class: "bubble" }, b.m.body.text), el("span", { class: "time" }, clock(b.m.at)));
    case "event": return event(b.m);
    default: {
      const a = b.author;
      const face = a.kind === "agent" ? agentFace(a.id, 32) : a.kind === "person" ? avatar("person", a.id, a.name, 32) : avatar("person", 0, "?", 32);
      const name = a.kind === "agent" || a.kind === "person" ? a.name : "Someone at the server";
      return el("div", { class: "turn" }, face, el("div", { class: "turn-body" },
        el("div", { class: "turn-head" }, el("span", { class: "who" }, name), el("span", { class: "time" }, clock(b.at))),
        b.items.map((item) => (item.steps ? steps(item.steps) : entry(item.m, channel)))));
    }
  }
}

function entry(m, channel) {
  const body = m.body;
  switch (body.type) {
    case "agent": return markdown(body.text, channel.streaming.includes(m.id));
    case "user": return el("div", { class: "bubble", style: "align-self:flex-start" }, body.text);
    case "thought": return el("div", { class: "thought" }, body.text);
    case "error": return el("div", { class: "oops" }, body.text);
    default: return el("div", { class: "note" }, body.text || "");
  }
}

const STATUS = { pending: "pending", in_progress: "running", completed: "done", failed: "failed" };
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
    const [state_, cls] = calls.some(runningCall) ? ["running", "running"] : failed ? [`${failed} failed`, "failed"] : ["done", ""];
    out.append(el("button", { class: "steps-toggle", "aria-expanded": String(open), onclick: () => {
      if (!toggled.delete(first)) toggled.add(first);
      render();
    } }, el("span", { class: `caret${open ? " open" : ""}` }, "›"), el("span", { class: "count" }, `${calls.length} steps`),
    el("span", { class: "last" }, toolTitle(calls[calls.length - 1])), el("span", { class: `status ${cls}` }, state_)));
  }
  for (const call of calls) {
    if (open) out.append(el("div", { class: `step${calls.length > 1 ? " inner" : ""}` },
      el("span", { class: `dot ${call.status}` }), el("span", { class: "name" }, toolTitle(call)),
      el("span", { class: `status ${call.status === "failed" ? "failed" : ""}` }, STATUS[call.status] || call.status)));
    // File edits always show: they are the work.
    for (const edit of call.edits || []) out.append(diff(edit));
  }
  return out;
}

function event(m) {
  const body = m.body;
  const by = m.author.kind === "agent" || m.author.kind === "person" ? m.author.name : m.author.kind === "user" ? "Someone" : "Rtveli";
  switch (body.type) {
    case "handoff":
      return el("div", { class: "event" },
        el("div", { class: "event-line" }, m.author.kind === "agent" ? agentFace(m.author.id, 16) : null,
          `${by} handed a task to ${body.to.name}`, agentFace(body.to.id, 16), el("span", { class: "time" }, clock(m.at))),
        el("div", { class: "quote" }, markdown(body.task)));
    case "workflow_step":
      return el("div", { class: "event" },
        el("div", { class: "event-line" }, el("span", {}, "✦"), `${body.workflow} asked ${body.to.name}`, agentFace(body.to.id, 16)),
        el("div", { class: "quote" }, markdown(body.text)));
    case "approval":
      return el("div", { class: "event" }, approval(body, body.approved == null && waitingRun(body.run)));
    case "error":
      return el("div", { class: "event" }, el("div", { class: "oops" }, body.text));
    default:
      return el("div", { class: "event" }, el("div", { class: "note" }, body.text || ""));
  }
}

function approval(body, waiting) {
  const card = el("div", { class: `card ${waiting ? "waiting" : ""}` }, el("div", { class: "label" }, `✦ ${body.workflow} asks you`), markdown(body.text));
  if (body.approved === true) card.append(el("div", { class: "answer yes" }, "Approved"));
  else if (body.approved === false) card.append(el("div", { class: "answer no" }, "Rejected"));
  else if (waiting) card.append(el("div", { class: "actions" },
    el("button", { class: "primary", onclick: () => run({ command: "answer_approval", run: body.run, approve: true }) }, "Approve"),
    el("button", { onclick: () => run({ command: "answer_approval", run: body.run, approve: false }) }, "Reject")));
  else card.append(el("div", { class: "answer" }, "No longer waiting"));
  return card;
}

// Agents that are busy but quiet: their avatar and a "working" bubble.
function working(channel) {
  return busyIn(channel)
    .filter((s) => !s.streaming && !channel.permissions.some((p) => p.agent === s.agent))
    .map((s) => el("div", { class: "working" }, agentFace(s.agent, 32), el("div", { class: "bubble" },
      el("span", { class: "typing" }, el("i"), el("i"), el("i")),
      s.status === "Starting" ? `Starting ${agentName(s.agent)}…` : `${agentName(s.agent)} is working…`,
      s.queued ? ` · ${s.queued} more waiting` : "")));
}

// A channel with nothing in it yet: who's here, and a card per agent that starts a message.
function welcome(channel, agent) {
  const members = channel.members.map(agentOf).filter(Boolean);
  const hint = channel.kind === "direct" ? `Ask ${channel.name} something.`
    : members.length ? `Mention an agent to ask them: ${members.map((a) => `@${a.name}`).join(", ")}. They can hand work to each other here.`
    : "No agents here yet.";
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

function diff(edit) {
  const lines = edit.diff ? patchLines(edit.diff)
    : edit.old_text == null ? (edit.new_text || "").replace(/\n$/, "").split("\n").map((l) => ["+", l])
    : textLines(edit.old_text, edit.new_text || "");
  const added = lines.filter((l) => l[0] === "+").length;
  const removed = lines.filter((l) => l[0] === "-").length;
  const shown = lines.slice(0, 40);
  return el("div", { class: "diff" },
    el("div", { class: "path" }, el("span", {}, edit.path.split("/").slice(-3).join("/")), el("span", {}, `+${added} −${removed}`)),
    shown.map(([kind, text]) => el("div", { class: `line ${kind === "+" ? "add" : kind === "-" ? "del" : ""}` }, `${kind === " " ? " " : kind} ${text}`)),
    lines.length > shown.length ? el("div", { class: "more" }, `… ${lines.length - shown.length} more lines`) : null);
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

// Markdown, the safe subset: paragraphs, lists, code, bold, italics. Built from text nodes.

function markdown(text, streaming) {
  const root = el("div", { class: `text${streaming ? " streaming" : ""}` });
  const blocks = text.split(/```/);
  blocks.forEach((block, index) => {
    if (index % 2 === 1) {
      root.append(el("pre", {}, el("code", {}, block.replace(/^[a-z0-9]*\n/i, ""))));
      return;
    }
    for (const paragraph of block.split(/\n{2,}/)) {
      const lines = paragraph.split("\n").filter((l) => l.trim());
      if (!lines.length) continue;
      if (lines.every((l) => /^\s*([-*]|\d+\.)\s/.test(l))) {
        root.append(el("ul", {}, lines.map((l) => el("li", {}, inline(l.replace(/^\s*([-*]|\d+\.)\s/, ""))))));
      } else {
        const p = el("p");
        lines.forEach((l, k) => { if (k) p.append(el("br")); p.append(...inline(l)); });
        root.append(p);
      }
    }
  });
  return root;
}

function inline(text) {
  const parts = [];
  const pattern = /(`[^`]+`|\*\*[^*]+\*\*|_[^_]+_)/g;
  let last = 0;
  for (const match of text.matchAll(pattern)) {
    if (match.index > last) parts.push(text.slice(last, match.index));
    const token = match[0];
    if (token.startsWith("`")) parts.push(el("code", {}, token.slice(1, -1)));
    else if (token.startsWith("**")) parts.push(el("strong", {}, token.slice(2, -2)));
    else parts.push(el("em", {}, token.slice(1, -1)));
    last = match.index + token.length;
  }
  if (last < text.length) parts.push(text.slice(last));
  return parts;
}

// Composer: the message clears at once; if the server refuses it, it comes back.

$("composer").addEventListener("submit", async (event) => {
  event.preventDefault();
  const text = $("text").value.trim();
  const channel = state.channel;
  if (!text || !channel) return;
  $("text").value = "";
  $("hint").hidden = true;
  resize();
  const outcome = await run({ command: "send", channel, text });
  if (!outcome) {
    if (!$("text").value.trim() && state.channel === channel) { $("text").value = text; resize(); }
    return;
  }
  const group = channelOf(channel)?.kind === "group";
  if (group && outcome.Sent && outcome.Sent.to.length === 0) {
    $("hint").textContent = "No agent was mentioned, so nobody will answer. Type @ and a name, or @all.";
    $("hint").hidden = false;
  }
});
$("text").addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    $("composer").requestSubmit();
  }
});
const resize = () => { $("text").style.height = "auto"; $("text").style.height = `${$("text").scrollHeight}px`; };
$("text").addEventListener("input", resize);
$("stop").addEventListener("click", () => run({ command: "cancel", channel: state.channel }));
$("stop-all").addEventListener("click", () => run({ command: "stop_all" }));

// Dialogs (owner): invite, new agent, new channel

function dialog(title, body, okLabel, onOk) {
  $("dialog-title").textContent = title;
  $("dialog-body").replaceChildren(...body);
  $("dialog-error").textContent = "";
  $("dialog-ok").textContent = okLabel;
  $("dialog-ok").hidden = !onOk;
  $("dialog-ok").onclick = async (event) => {
    event.preventDefault();
    try {
      if (await onOk()) $("dialog").close();
    } catch (e) {
      $("dialog-error").textContent = e.message;
    }
  };
  $("dialog").showModal();
}

const field = (label, input, help) => [el("label", { for: input.id }, label), input, help ? el("p", { class: "help" }, help) : null];

$("invite").addEventListener("click", () => {
  const name = el("input", { id: "invite-name", placeholder: "Nino", autocomplete: "off" });
  dialog("Invite a teammate", field("Name", name, "They'll appear under this name in channels."), "Make a link", async () => {
    const answer = await api("/api/people", { method: "POST", body: JSON.stringify({ name: name.value }) });
    const link = `${location.origin}/#token=${answer.token}`;
    dialog(`${answer.person.name}'s link`, [
      el("p", {}, "Send it privately. It's shown only now, and it works until you remove them."),
      el("div", { class: "link" }, link),
      el("div", { class: "actions" }, el("button", { type: "button", onclick: () => navigator.clipboard?.writeText(link) }, "Copy")),
    ], "OK", null);
    refresh();
    return false;
  });
});

$("new-agent").addEventListener("click", () => {
  const name = el("input", { id: "agent-name", placeholder: "Ada", autocomplete: "off" });
  const instructions = el("textarea", { id: "agent-instructions", rows: 3, placeholder: "You fix failing tests." });
  const kind = el("select", { id: "agent-kind" },
    ["claude_code:Claude Code", "codex:Codex", "gemini:Gemini", "ollama:Ollama", "custom:Custom command"].map((o) => {
      const [value, label] = o.split(":");
      return el("option", { value }, label);
    }));
  const model = el("input", { id: "agent-model", placeholder: "The provider's default" });
  const command = el("input", { id: "agent-command", placeholder: "my-agent --acp" });
  const folder = el("input", { id: "agent-folder", placeholder: `${state.data.agents_folder}/ada` });
  // Until someone types a folder, it follows the name, like the desktop app's form.
  let folderTyped = false;
  folder.addEventListener("input", () => { folderTyped = true; });
  name.addEventListener("input", () => {
    if (!folderTyped) folder.value = name.value.trim() ? `${state.data.agents_folder}/${name.value.trim()}` : "";
  });
  dialog("New agent", [
    ...field("Name", name, "A short handle; mention it with @."),
    ...field("Instructions", instructions),
    ...field("Provider", kind, "It runs on this server, on the plans signed in here."),
    ...field("Model", model, "Needed for Ollama; optional otherwise."),
    ...field("Command", command, "For a custom ACP program only."),
    ...field("Folder", folder, "A full path on the server, where it works."),
  ], "Create", async () => {
    const k = kind.value;
    const provider = k === "custom" ? { kind: k, command: command.value }
      : k === "ollama" ? { kind: k, model: model.value }
      : model.value.trim() ? { kind: k, model: model.value.trim() } : { kind: k };
    const spec = { name: name.value, instructions: instructions.value, provider, folder: folder.value, fallback: null };
    const answer = await api("/api/command", { method: "POST", body: JSON.stringify({ command: "create_agent", spec }) });
    refresh();
    return Boolean(answer.ok);
  });
});

$("new-channel").addEventListener("click", () => {
  const name = el("input", { id: "channel-name", placeholder: "launch", autocomplete: "off" });
  const topic = el("input", { id: "channel-topic", placeholder: "Ship v2 by Friday" });
  const checks = el("div", { class: "checks" }, state.data.agents.map((a) =>
    el("label", {}, el("input", { type: "checkbox", value: a.id }), a.name)));
  dialog("New channel", [...field("Name", name), ...field("Topic", topic), el("label", {}, "Agents"), checks], "Create", async () => {
    const members = [...checks.querySelectorAll("input:checked")].map((c) => Number(c.value));
    const spec = { name: name.value, topic: topic.value, members };
    const answer = await api("/api/command", { method: "POST", body: JSON.stringify({ command: "create_channel", spec }) });
    if (answer.outcome?.ChannelCreated) state.channel = answer.outcome.ChannelCreated;
    refresh();
    return true;
  });
});

start();
