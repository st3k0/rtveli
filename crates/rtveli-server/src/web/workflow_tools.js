// Ways into a workflow and out of it (workflow.js draws the canvas itself): the chooser a new,
// empty workflow shows (Blank, the templates, Import a file…), the Agents group that fills the
// roles a template or a file names with the channel's agents, Export, and Run from this step, as
// the desktop's (crates/rtveli-app/src/ui/workflow_starter.rs, ui/workflow_editor.rs). The server
// reads files and matches agents (/api/workflow-file…, rtveli_core::workflow_file); the steps go
// into the draft here, so a role left empty shows on its cards and Save names it. workflow.js makes
// this once, with the canvas's own helpers as C, the first time it needs it.
"use strict";

function flowTools(C) {
  // The templates' titles and descriptions are the core's English (workflow_file::workflow_templates),
  // translated here keyed by it, as the desktop's are. Their step texts are instructions for agents
  // and their role names are what a file calls its agents, so both stay as written.
  const TEMPLATE_WORDS = [
    mark("Weekly notes"), mark("An agent writes the week's notes, you approve them, it posts them."),
    mark("Answer new issues"), mark("An agent drafts a reply to each new issue for you to approve."),
    mark("Review each pull request"), mark("A reviewer looks at each new pull request and says what it finds."),
    mark("Release"), mark("Fix, review, approve, deploy. You start it when you're ready."),
  ];
  void TEMPLATE_WORDS;
  // Read once, the first time the chooser shows: [{id, title, description, file, slots}].
  let templates = null, reading = false;
  const post = (path, body) => api(path, { method: "POST", body: JSON.stringify(body) });
  // As the server's workflow_file::MAX_FILE_BYTES.
  const MAX_FILE_BYTES = 256 * 1024;

  // A template or a file waits on the server before it fills the draft. It fills only if it's
  // still the last thing picked and the draft hasn't changed meanwhile (Blank, another card, an
  // edit): `begin` before the request, `still` after it.
  function begin(f) {
    f.ticket = (f.ticket ?? 0) + 1;
    return { ticket: f.ticket, draft: JSON.stringify(f.draft) };
  }
  const still = (f, was) => f.ticket === was.ticket && JSON.stringify(f.draft) === was.draft;

  // The chooser shows on a new workflow nobody has started yet: no steps, no card picked.
  const starting = (f) => f.id == null && isOwner() && !f.draft.steps.length && !f.draft.started;

  // Over the canvas, in place of the empty slot: a line saying what's here, the cards, and Import
  // a file… with what went wrong under it. Drawn again only when what it shows changes, so a
  // focused card keeps the focus.
  function drawStarter(f) {
    const on = starting(f);
    f.starter.hidden = !on;
    f.palette.classList.toggle("covered", on);
    if (!on) { f.starterKey = null; return; }
    if (!templates && !reading) readTemplates(f);
    const key = JSON.stringify([templates?.length ?? -1, f.importError, f.narrow]);
    if (f.starterKey === key) return;
    const fresh = f.starterKey == null;
    f.starterKey = key;
    const card = (id, glyph, title, line, start, pick) => el("button", { type: "button", class: "wf-template", id: `workflow-template-${id}`, onclick: pick },
      el("span", { class: "tile" }, glyph), el("span", { class: "wf-template-words" },
        el("span", { class: "wf-template-title" }, title), el("span", { class: "wf-template-line" }, line), el("span", { class: "wf-template-start" }, start)));
    const cards = [card("blank", icon("plus", 16), tr("Blank"), tr("Just the Start card. Add steps yourself."), C.T().startWords(null), () => blank(f)),
      ...(templates ?? []).map((t) => card(t.id, C.T().startIcon(t.file.trigger, 16), tr(t.title), tr(t.description), C.T().startWords(t.file.trigger), () => useTemplate(f, t)))];
    const focus = document.activeElement, keep = f.starter.contains(focus) ? focus.id : null;
    f.starter.replaceChildren(el("div", { class: "wf-starter-column" },
      el("p", { class: "wf-starter-lead" }, tr("Start from a blank canvas, a template, or a file.")),
      el("div", { class: "wf-templates" }, cards),
      el("div", { class: "wf-import" },
        el("button", { type: "button", class: "ghost", id: "workflow-import", onclick: () => pickFile(f) }, icon("upload", 14), tr("Import a file…")),
        f.importError ? el("p", { class: "wf-import-error", id: "workflow-import-error", role: "alert" }, f.importError) : null)));
    if (keep) document.getElementById(keep)?.focus({ preventScroll: true });
    else if (fresh && live(f) && !f.panel.contains(focus)) f.starter.querySelector(".wf-template")?.focus({ preventScroll: true });
  }
  const live = (f) => state.flow === f && f.root.isConnected;
  async function readTemplates(f) {
    reading = true;
    try {
      templates = await api("/api/workflow-templates");
    } catch {
      // Blank and Import still work; the templates come with the next try.
      templates = null;
    }
    reading = false;
    if (templates && live(f)) drawStarter(f);
  }

  // Blank: today's empty canvas, as one step Undo takes back.
  function blank(f) {
    begin(f);
    f.draft.started = true;
    C.changed(f);
    C.select(f, null, false);
  }
  // A template, named in the person's language, with its roles matched in the channel. Its step
  // texts are instructions for agents, as the desktop keeps them.
  async function useTemplate(f, t) {
    const file = { ...t.file, name: tr(t.file.name) };
    const channel = f.draft.channel, was = begin(f);
    const found = channel != null ? await post("/api/workflow-file/match", { file, channel }).catch(() => null) : null;
    if (still(f, was)) fill(f, file, "template", t.slots, found?.suggestions ?? [], channel);
  }

  // Import a file…: the browser's file picker, then the server reads what was chosen. One input
  // for the page, so the palette's Import a workflow… can open it too.
  let input = null, target = null;
  function pickFile(f) {
    target = f;
    if (!input) {
      input = el("input", { type: "file", accept: ".json,application/json", hidden: true, id: "workflow-import-file" });
      input.addEventListener("change", () => {
        const file = input.files?.[0];
        input.value = "";
        if (file && target) readFile(target, file);
      });
      document.body.append(input);
    }
    input.click();
  }
  async function readFile(f, file) {
    if (file.size > MAX_FILE_BYTES) return importFailed(f, tooBig());
    const was = begin(f);
    let text;
    try {
      text = await file.text();
    } catch (e) {
      return importFailed(f, trf("Couldn't read {file}: {why}", { file: file.name, why: e.message }));
    }
    const channel = f.draft.channel;
    let read;
    try {
      // Without ?channel=, the server picks the group channel the file names, if there is one.
      read = await api("/api/workflow-file", { method: "POST", body: text, headers: { "Content-Type": "text/plain; charset=utf-8" } });
    } catch (e) {
      return still(f, was) ? importFailed(f, fileWords(e.message)) : null;
    }
    let { slots, suggestions } = read;
    if (read.channel == null && channel != null) {
      const found = await post("/api/workflow-file/match", { file: read.file, channel }).catch(() => null);
      if (found) ({ slots, suggestions } = found);
    }
    if (!still(f, was)) return;
    f.importError = null;
    fill(f, read.file, "import", slots, suggestions, read.channel ?? channel);
    // A trigger this build doesn't know came in as By hand.
    if (read.file.trigger_unknown) {
      f.status = tr("This file starts in a way this Rtveli doesn't know, so it starts by hand.");
      C.P().drawFoot(f);
    }
  }
  function importFailed(f, message) {
    f.importError = message;
    if (live(f)) drawStarter(f);
  }
  const tooBig = () => trf("This file is too big to be a workflow: workflow files are up to {size} KB.", { size: MAX_FILE_BYTES / 1024 });
  // The server's reasons a file can't be read, in the person's words, as the desktop's
  // file_error_words; the rest go through serverWords already.
  function fileWords(text) {
    const damaged = /^This workflow file is damaged: (.*)\.$/.exec(text);
    if (damaged) return trf("This workflow file is damaged: {why}.", { why: damaged[1] });
    return /^This file is too big to be a workflow/.test(text) ? tooBig() : text;
  }
  // From the palette: a new workflow, then the file picker. A new workflow already begun with
  // unsaved changes asks first, as leaving a form does: doing it again replaces them.
  function importNew() {
    newWorkflow();
    const f = state.flows?.new;
    if (!f) return;
    if (!starting(f) && C.dirty(f) && f.importAsked !== C.print(f.draft)) {
      f.importAsked = C.print(f.draft);
      f.error = tr("You have unsaved changes. Do that again to discard them.");
      C.P().drawFoot(f);
      return;
    }
    f.importAsked = null;
    pickFile(f);
  }

  // The draft from a file (or a template): its name, trigger, steps and their places, each step
  // naming an agent tied to its role (`slot`), picked from `suggestions` (by slot, in order). As
  // one step Undo takes back, so the chooser comes back with it. An import starts paused.
  function fill(f, file, origin, slots, suggestions, channel) {
    const picks = new Map(slots.map((s, k) => [s.name, suggestions[k] ?? null]));
    const w = { name: file.name, channel, trigger: file.trigger ?? null, enabled: origin !== "import", start_at: file.start_at ?? null,
      steps: file.steps.map((s) => (s.agent != null ? { ...s, agent: picks.get(s.agent) ?? null } : s)) };
    const d = C.draftOf(w);
    d.steps.forEach((s, i) => { s.slot = file.steps[i].agent ?? null; });
    Object.assign(d, { started: true, origin, file, slots: slots.map((s) => ({ name: s.name, agent: picks.get(s.name), hand: false })) });
    f.draft = d;
    f.lastId = Math.max(f.lastId, ...d.steps.map((s) => s.id));
    C.raiseSerial(f);
    f.selected = null;
    f.cam.moved = false;
    C.changed(f);
    C.fit(f);
    // On a narrow page the panel floats: open it, so a role left empty isn't hidden behind it.
    if (f.narrow && d.slots.some((s) => s.agent == null)) { f.panelOpen = true; C.P().showPanel(f); }
  }

  // The Agents group, while a new workflow has roles to fill: each role, the channel's agents to
  // choose from, and a warning while none is chosen. In a channel with no agents, a way to add one.
  const matching = (f) => f.id == null && Boolean(f.draft.slots?.length);
  const slotName = (_d, s) => s.name;
  function agentsGroup(f, group) {
    if (!matching(f)) return null;
    const d = f.draft, channel = channelOf(d.channel), members = channel?.members ?? [];
    const help = channel ? trf("Choose who does each part in #{channel}.", { channel: channel.name }) : null;
    if (!members.length) {
      return group(tr("Agents"), el("div", { class: "wf-match", id: "workflow-match" }, el("p", { class: "wf-warn" }, tr("This channel has no agents yet.")),
        channel ? el("button", { type: "button", class: "ghost", id: "workflow-match-add", onclick: () => agentDialog(null) }, icon("plus", 14),
          trf("Add an agent to #{channel}", { channel: channel.name })) : null), help);
    }
    const rows = d.slots.map((slot, k) => {
      const n = k + 1, name = slotName(d, slot);
      const note = slot.agent != null ? null : d.origin === "import" ? trf("No agent named “{name}” in #{channel}. Choose one.", { name: slot.name, channel: channel.name })
        : tr("Choose an agent for this.");
      return el("div", { class: "wf-match-row", id: `workflow-match-${n}` }, el("span", { class: "wf-match-name" }, name),
        el("div", { class: "chips" }, members.map((id) => el("button", { type: "button", class: "chip", id: `workflow-match-${n}-${id}`, "aria-pressed": String(slot.agent === id),
          onclick: () => pickSlot(f, slot, id) }, agentFace(id, 16), el("span", {}, agentName(id))))),
        note ? el("p", { class: "help warn", id: `workflow-match-${n}-note` }, note) : null);
    });
    return group(tr("Agents"), el("div", { class: "wf-match", id: "workflow-match" }, rows), help);
  }
  function pickSlot(f, slot, agent) {
    Object.assign(slot, { agent, hand: true });
    for (const s of f.draft.steps) if (s.slot === slot.name) s.agent = agent;
    C.changed(f);
  }
  // Another channel: each role gets its first pick there again, but a pick made by hand stays
  // while that agent is in the new channel. Steps not tied to a role keep their agent if it's
  // there too, or take the channel's first, as the panel's own channel change does.
  async function changeChannel(f, channel) {
    const d = f.draft;
    const found = await post("/api/workflow-file/match", { file: d.file, channel }).catch(() => null);
    if (f.draft !== d) return;
    const members = channelOf(channel)?.members ?? [];
    const suggested = new Map((found?.slots ?? []).map((s, k) => [s.name, found.suggestions[k] ?? null]));
    d.channel = channel;
    for (const slot of d.slots) {
      if (slot.hand && members.includes(slot.agent)) continue;
      Object.assign(slot, { agent: suggested.get(slot.name) ?? null, hand: false });
    }
    for (const s of d.steps) {
      const slot = s.slot != null ? d.slots.find((x) => x.name === s.slot) : null;
      if (slot) s.agent = slot.agent;
      else if (s.agent != null && !members.includes(s.agent)) s.agent = members[0] ?? null;
    }
    C.changed(f);
  }
  // Before a save: a role still empty, with steps tied to it.
  function slotProblem(d) {
    if (!d.slots?.length) return;
    const empty = d.slots.find((slot) => slot.agent == null && d.steps.some((s) => s.slot === slot.name && s.agent == null));
    if (empty) throw new Error(trf("Choose an agent for “{slot}”.", { slot: slotName(d, empty) }));
  }
  // What a step tied to an empty role says in place of its agent.
  const unfilled = (d, s) => (s.agent == null && s.slot != null && d.slots?.some((x) => x.name === s.slot) ? slotName(d, { name: s.slot }) : null);
  // Imported workflows start paused; the help under Paused says so while it would start by itself.
  const pausedHelp = (f) => (f.id == null && f.draft.origin === "import" && f.draft.when !== "hand"
    ? tr("Imported workflows start paused. Check the steps, then untick this to let it start by itself.") : null);

  // Export…: the saved workflow as a file, downloaded from the server. In its editor, the status
  // says where it went, and that unsaved changes aren't in it.
  async function exportFile(w) {
    const f = state.flows?.[w.id], open = f && live(f) ? f : null;
    try {
      let response;
      try {
        response = await fetch(`/api/workflows/${w.id}/file`, { headers: { Authorization: `Bearer ${state.token}` } });
      } catch {
        throw new Error(tr("Can't reach Rtveli. Trying again…"));
      }
      if (!response.ok) {
        const body = await response.json().catch(() => ({}));
        throw new Error(body.error ? serverWords(body.error) : `HTTP ${response.status}`);
      }
      const name = fileName(response.headers.get("Content-Disposition"));
      const url = URL.createObjectURL(await response.blob());
      const link = el("a", { href: url, download: name, hidden: true });
      document.body.append(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(url), 10000);
      if (open) {
        open.status = C.dirty(open) ? tr("Exported the saved version. Save to include your changes.") : trf("Saved to {file}.", { file: name });
        open.error = null;
        C.P().drawFoot(open);
      }
    } catch (e) {
      if (!open) return showError(e.message);
      open.error = e.message;
      C.P().drawFoot(open);
    }
  }
  // The name the server gave the file: RFC 6266's UTF-8 one, else the plain one.
  function fileName(header) {
    const utf8 = /filename\*=UTF-8''([^;]+)/i.exec(header ?? "")?.[1];
    if (utf8) { try { return decodeURIComponent(utf8); } catch { /* the plain one */ } }
    return /filename="([^"]+)"/i.exec(header ?? "")?.[1] ?? "workflow.rtveli-workflow.json";
  }

  // Run from this step, for an owner, on a numbered step that isn't a Wait for all. Null when it
  // isn't offered; otherwise why it can't run now (null when it can).
  function runFromState(f, i) {
    const d = f.draft, s = d.steps[i];
    if (!isOwner() || !s || s.type === "join" || !C.order(d).includes(i)) return null;
    if (C.saved(f)?.run) return { why: tr("It's already running. Wait for it to finish, or stop it.") };
    if (f.id == null) {
      try { C.P().specOf(d); } catch (e) { return { why: e.message }; }
    }
    return { why: null };
  }
  // As Run now: saved first when it has changes, then started at this step.
  async function runFrom(f, i) {
    const serial = f.draft.steps[i]?.serial;
    if ((f.id == null || C.dirty(f)) && !(await C.P().save(f))) return;
    const step = f.draft.steps.find((s) => s.serial === serial);
    if (!step || f.id == null) return;
    try {
      await post("/api/command", { command: "run_workflow", workflow: f.id, from_step: step.id });
      f.error = null;
    } catch (e) {
      f.error = e.message;
    }
    C.P().drawFoot(f);
    refresh();
  }
  // The step panel's button, first in its actions, and why it can't run under the row.
  function runFromButton(f, i) {
    const can = runFromState(f, i);
    if (!can) return [null, null];
    return [el("button", { type: "button", id: "step-run-from", disabled: Boolean(can.why), onclick: () => runFrom(f, i) }, icon("play", 14), tr("Run from this step")),
      can.why ? el("p", { class: "help", id: "step-run-from-why" }, can.why) : null];
  }
  // A step card's right-click: it's selected, then Run from this step (only when it can), and
  // Duplicate and Remove for an owner.
  function stepMenu(f, n, e) {
    e.preventDefault();
    e.stopPropagation();
    if (!isOwner() || !f.draft.steps[n]) return;
    C.select(f, { card: n }, false);
    const s = f.draft.steps[n], can = runFromState(f, n), pair = s.type === "split" || s.type === "join";
    const items = [];
    if (can && !can.why) items.push(["play", tr("Run from this step"), () => runFrom(f, n), "workflow-step-menu-run"]);
    if (!pair) items.push(["copy", tr("Duplicate step"), () => C.S().duplicate(f), "workflow-step-menu-duplicate"]);
    items.push(["trash-2", tr("Remove step"), () => { C.removeStep(f.draft, n); C.select(f, null, false); C.changed(f); }, "workflow-step-menu-remove"]);
    openMenu(items, e.clientX, e.clientY);
  }

  return { drawStarter, starting, importNew, agentsGroup, matching, changeChannel, slotProblem, unfilled, pausedHelp, exportFile, runFromButton, stepMenu };
}
