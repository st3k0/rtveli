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

const agentName = (id) => state.data.agents.find((a) => a.id === id)?.name ?? "An agent";
const isOwner = () => state.data?.me?.role === "owner";
const channelOf = (id) => state.data?.channels.find((c) => c.id === id);
// The channel's agents that are working or starting.
const busyIn = (channel) => channel.sessions.filter((s) => s.status === "Working" || s.status === "Starting");
// Whether a workflow run still waits for its approval.
const waitingRun = (run) => state.data.workflows.some((w) => w.run && w.run.id === run);

function render() {
  const data = state.data;
  $("me").textContent = data.me.name;
  for (const node of document.querySelectorAll(".owner-only")) node.hidden = !isOwner();
  $("stop-all").hidden = !isOwner() || !data.busy;
  renderSidebar(data);
  renderChannel(data, state.view);
}

function renderSidebar(data) {
  const groups = data.channels.filter((c) => c.kind === "group");
  $("channels").replaceChildren(...(groups.length ? groups.map((c) => item(c.id, busyIn(c).length ? "running" : c.asking ? "asking" : null, `# ${c.name}`)) : [el("li", { class: "sub" }, "No channels yet.")]));
  $("workflows").replaceChildren(...data.workflows.map((w) => {
    const status = w.run ? (w.run.status === "awaiting_approval" ? "Waiting for approval" : "Running") : !w.enabled ? "Paused" : (w.schedule_text || "By hand");
    return el("li", {}, el("button", { onclick: () => openChannel(w.channel), title: "Open its channel" },
      el("span", { class: `dot ${w.run ? w.run.status : ""}` }),
      el("span", {}, w.name, el("span", { class: "sub" }, status)),
    ), w.run ? null : el("div", { class: "actions", style: "margin: 0 8px 6px" },
      el("button", { onclick: () => run({ command: "run_workflow", workflow: w.id }) }, "Run now")));
  }));
  $("agents").replaceChildren(...data.agents.map((a) => el("li", {}, el("button", {
    onclick: () => openChannel(a.direct_channel), "aria-current": String(state.channel === a.direct_channel),
  }, el("span", { class: `dot ${a.status}` }), el("span", {}, a.name, el("span", { class: "sub" }, a.runs_on || ""))))));
}

function item(id, marker, label) {
  return el("li", {}, el("button", { onclick: () => openChannel(id), "aria-current": String(state.channel === id) },
    marker ? el("span", { class: `dot ${marker}` }) : el("span", { class: "hash" }, ""), label));
}

function openChannel(id) {
  if (!id) return;
  state.channel = id;
  refresh();
}

function renderChannel(data, view) {
  if (!view) {
    $("title").textContent = "No channel yet";
    $("subtitle").textContent = isOwner() ? "Create an agent or a channel to begin." : "The owner hasn't set anything up yet.";
    $("messages").replaceChildren();
    $("asks").replaceChildren();
    $("members").replaceChildren();
    return;
  }
  const channel = channelOf(view.channel);
  if (!channel) return;
  const direct = channel.kind === "direct";
  const agent = direct ? data.agents.find((a) => a.id === channel.members[0]) : null;
  $("title").textContent = direct ? channel.name : `# ${channel.name}`;
  $("subtitle").textContent = direct ? (agent?.runs_on || "") : (channel.topic || "No topic");
  $("members").replaceChildren(...channel.members.map((id) => {
    const a = data.agents.find((x) => x.id === id);
    return el("span", {}, el("span", { class: `dot ${a?.status || ""}` }), a?.name || "?");
  }));
  $("text").placeholder = direct ? `Message ${channel.name}` : `Message #${channel.name}, @mention agents`;

  const list = $("messages");
  const atBottom = list.scrollHeight - list.scrollTop - list.clientHeight < 40;
  const nodes = view.messages.map((m) => message(m, channel));
  if (!nodes.length) {
    const names = channel.members.map((id) => `@${agentName(id)}`).join(", ");
    nodes.push(el("p", { class: "hint" }, direct ? `Ask ${channel.name} something.` : `Mention an agent to ask them: ${names}.`));
  }
  const busy = busyIn(channel).filter((b) => !channel.permissions.some((p) => p.agent === b.agent));
  if (busy.length) {
    nodes.push(el("div", { class: "busy" }, busy.map((b) => `${agentName(b.agent)} is ${b.status === "Starting" ? "starting" : "working"}…`).join("   ")));
  }
  list.replaceChildren(...nodes);
  if (atBottom) list.scrollTop = list.scrollHeight;

  $("asks").replaceChildren(...channel.permissions.map((p) => el("div", { class: "card" },
    el("div", {}, el("strong", {}, `${agentName(p.agent)} asks to: `), p.request.title),
    el("div", { class: "actions" }, p.request.options.map((option, i) => el("button", {
      class: i === 0 && option.kind.startsWith("allow") ? "primary" : null,
      onclick: () => run({ command: "answer_permission", channel: channel.id, agent: p.agent, option_id: option.id }),
    }, option.name))),
  )));
  $("stop").hidden = busyIn(channel).length === 0;
}

function who(author) {
  if (author.kind === "agent" || author.kind === "person") return author.name;
  if (author.kind === "user") return "Someone at the server's computer";
  return "Rtveli";
}

function message(m, channel) {
  const body = m.body;
  switch (body.type) {
    case "user":
      return el("div", { class: "msg-user" }, el("div", { class: "label" }, m.author.id === state.data.me.id && m.author.kind === "person" ? "You" : who(m.author)), markdown(body.text));
    case "agent":
      return el("div", { class: "msg-agent" }, el("div", { class: "label" }, who(m.author)), markdown(body.text, channel.streaming.includes(m.id)));
    case "thought":
      return el("div", { class: "msg-thought" }, el("div", { class: "label" }, `${who(m.author)} is thinking`), el("div", { class: "text" }, body.text));
    case "tool":
      return tool(m, body);
    case "handoff":
      return el("div", { class: "card handoff" }, el("div", { class: "label" }, `${who(m.author)} handed a task to ${body.to.name}`), markdown(body.task));
    case "workflow_step":
      return el("div", { class: "card" }, el("div", { class: "label" }, `${body.workflow} → ${body.to.name}`), markdown(body.text));
    case "approval":
      return approval(body, body.approved == null && waitingRun(body.run));
    case "notice":
      return el("div", { class: "msg-notice" }, m.author.kind === "agent" ? `${m.author.name}: ${body.text}` : body.text);
    case "error":
      return el("div", { class: "msg-error" }, body.text);
    default:
      return el("div", { class: "msg-notice" }, `(${body.type})`);
  }
}

function tool(m, call) {
  const title = /^mcp__([^_]+(?:_[^_]+)*)__(.+)$/.exec(call.title);
  const row = el("div", { class: "tool" },
    el("span", { class: `dot ${call.status}` }),
    el("span", { class: "who" }, who(m.author)),
    el("span", { class: "name" }, title ? `${title[2]} · ${title[1]}` : (call.title || call.kind)),
    el("span", { class: "status" }, { pending: "pending", in_progress: "running", completed: "done", failed: "failed" }[call.status] || call.status));
  return el("div", {}, row, (call.edits || []).map(diff));
}

function approval(body, waiting) {
  const card = el("div", { class: `card ${waiting ? "waiting" : ""}` }, el("div", { class: "label" }, `${body.workflow} asks you`), markdown(body.text));
  if (body.approved === true) card.append(el("div", { class: "answer yes" }, "Approved"));
  else if (body.approved === false) card.append(el("div", { class: "answer no" }, "Rejected"));
  else if (waiting) card.append(el("div", { class: "actions" },
    el("button", { class: "primary", onclick: () => run({ command: "answer_approval", run: body.run, approve: true }) }, "Approve"),
    el("button", { onclick: () => run({ command: "answer_approval", run: body.run, approve: false }) }, "Reject")));
  else card.append(el("div", { class: "answer" }, "No longer waiting"));
  return card;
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

// Composer

$("composer").addEventListener("submit", async (event) => {
  event.preventDefault();
  const text = $("text").value.trim();
  if (!text || !state.channel) return;
  $("send").disabled = true;
  const outcome = await run({ command: "send", channel: state.channel, text });
  $("send").disabled = false;
  if (outcome) {
    $("text").value = "";
    resize();
    const group = channelOf(state.channel)?.kind === "group";
    if (group && outcome.Sent && outcome.Sent.to.length === 0) showError("No agent was mentioned, so nobody will answer. Type @ and a name, or @all.");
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
