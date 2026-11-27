// The page around the workflow canvas (workflow.js draws the canvas itself): its header, the
// footer with Save and Run now, and the panel beside the canvas, which shows the workflow's fields,
// the selected step's, or what to do with several selected, as the desktop's editor does (crates/rtveli-app/src/ui/workflow_editor.rs).
// Owners edit them; members read the same fields as text. workflow.js makes this once, with the
// canvas's own helpers as C, the first time it needs it.
"use strict";

function flowPanel(C) {
  const groupChannels = () => state.data.channels.filter((c) => c.kind === "group");
  const editing = () => isOwner();
  const group = (label, control, help, id) => el("div", { class: "wf-field" },
    el("label", id ? { for: id } : {}, label), control, help ? el("p", { class: "help" }, help) : null);
  const fact = (label, value, id) => el("div", { class: "wf-field" }, el("label", {}, label), el("p", { class: "wf-fact", id }, value));

  // Docked beside the canvas while the page is 720px wide, floating over its right edge below
  // that, and a sheet along its bottom under 520px. Measured on the page, not the window.
  function layout(f) {
    const width = f.root.clientWidth;
    if (!width) return;
    const narrow = width < 720, sheet = width < 520;
    if (narrow === f.narrow && sheet === f.sheet) return;
    f.narrow = narrow;
    f.sheet = sheet;
    f.root.classList.toggle("narrow", narrow);
    f.root.classList.toggle("sheet", sheet);
    f.panelFor = undefined;
    drawPanel(f);
    showPanel(f);
    drawFoot(f);
  }
  function showPanel(f) {
    f.panel.hidden = f.narrow ? !f.panelOpen : f.panelHidden;
  }
  function togglePanel(f) {
    if (f.narrow) f.panelOpen = !f.panelOpen;
    else f.panelHidden = !f.panelHidden;
    showPanel(f);
  }
  function closePanel(f) {
    const inside = f.panel.contains(document.activeElement);
    f.panelOpen = false;
    showPanel(f);
    if (inside) f.canvas.focus({ preventScroll: true });
  }

  function drawHead(f) {
    const w = C.saved(f), d = f.draft;
    const channel = channelOf(d.channel);
    const t = w ? C.triggerOf(w) : C.T().draftTrigger(d), words = C.T().startWords(t);
    const timing = w && !w.enabled ? tr("Paused")
      : t?.type === "schedule" && w?.next_run_text ? trf("{schedule} · next {when}", { schedule: words, when: w.next_run_text }) : words;
    const name = d.name.trim() || (editing() ? "" : w?.name);
    f.head.replaceChildren(...[
      el("button", { type: "button", class: "ghost icon wf-back", id: "workflow-list", title: tr("Back to the list"), "aria-label": tr("Back to the list"), onclick: () => { state.page = null; render(); } }, icon("chevron-left", 18)),
      el("span", { class: "tile" }, icon("workflow", 16)),
      el("div", { class: "wf-titles" },
        el("h2", { class: name ? null : "faint" }, name || w?.name || tr("New workflow")),
        el("span", { class: "note", id: "workflow-timing" }, channel ? `#${channel.name} · ${timing}` : timing)),
      // On a phone it's the icon alone, so the name keeps its room.
      w ? el("button", { type: "button", class: "ghost wf-open", id: "workflow-open-channel", title: tr("Open channel"), "aria-label": tr("Open channel"), onclick: () => openChannel(w.channel) },
        icon("message-square", 16), el("span", {}, tr("Open channel"))) : null,
      // The saved workflow as a file (workflow_tools.js); the server lets owners have it.
      w && editing() ? el("button", { type: "button", class: "ghost icon", id: "workflow-export", title: tr("Export…"), "aria-label": tr("Export…"), onclick: () => C.U().exportFile(w) },
        icon("download", 18)) : null,
      el("button", { type: "button", class: "ghost icon", id: "workflow-panel-toggle", title: tr("Show or hide the panel"), "aria-label": tr("Show or hide the panel"), onclick: () => togglePanel(f) }, icon("panel-right", 18))].filter(Boolean));
  }

  // Delete at the left; the save error, Run now, Cancel and Save at the right. Members get Run now.
  function drawFoot(f) {
    const w = C.saved(f), changed = C.dirty(f), owner = editing();
    const parts = [];
    if (w && owner) {
      if (f.confirmDelete) {
        parts.push(el("span", { class: "wf-ask" }, trf("Delete “{name}” and its runs?", { name: w.name })),
          el("button", { type: "button", class: "danger", id: "workflow-confirm-delete", onclick: () => removeWorkflow(f, w) }, tr("Delete")),
          el("button", { type: "button", class: "ghost", onclick: () => { f.confirmDelete = false; drawFoot(f); } }, tr("Cancel")));
      } else {
        parts.push(el("button", { type: "button", class: "ghost wf-delete", id: "workflow-delete", title: tr("Delete workflow"), "aria-label": tr("Delete workflow"), onclick: () => { f.confirmDelete = true; drawFoot(f); } },
          icon("trash-2", 14), el("span", {}, tr("Delete workflow"))));
      }
    }
    parts.push(el("span", { class: "grow" }));
    if (f.stale) {
      parts.push(el("span", { class: "note wf-stale", id: "workflow-stale" }, tr("Changed elsewhere")),
        el("button", { type: "button", class: "ghost", id: "workflow-reload", onclick: () => C.load(f, C.saved(f), true) }, tr("Reload")));
    }
    if (f.error) parts.push(el("span", { class: "wf-error", id: "workflow-error", role: "alert" }, f.error));
    else if (f.status) parts.push(el("span", { class: "note wf-status", id: "workflow-status", role: "status" }, f.status));
    if (w) {
      // A member can't run one that asks an agent only owners may ask.
      const locked = flowOwnersOnly(w);
      parts.push(el("button", { type: "button", class: owner ? null : "primary", id: "workflow-run", disabled: Boolean(w.run) || changed || Boolean(locked),
        title: w.run ? tr("It's running") : changed ? tr("Save your changes first") : locked ? trf("Only owners may ask {name}.", { name: locked.name }) : null,
        onclick: () => run({ command: "run_workflow", workflow: w.id }) }, !w.run ? tr("Run now") : awaitsApproval(w.run) ? tr("Waiting for approval") : tr("Running…")));
    }
    if (owner && (changed || !w)) parts.push(el("button", { type: "button", class: "ghost", id: "workflow-cancel", onclick: () => cancel(f) }, tr("Cancel")));
    if (owner) {
      parts.push(el("button", { type: "button", class: "primary", id: "workflow-save", disabled: f.saving || (w && !changed) || (!w && !groupChannels().length),
        onclick: () => save(f) }, w ? tr("Save") : tr("Create workflow")));
    }
    f.foot.replaceChildren(...parts);
  }

  // The workflow the draft describes, as the core takes it, or what to fix first. Start's step
  // goes first and every `next` is written out; the core puts the steps in order.
  function specOf(d) {
    if (d.channel == null) throw new Error(tr("Choose the channel it runs in."));
    C.U().slotProblem(d);
    const trigger = C.T().triggerSpec(d);
    const ord = C.order(d);
    const loose = d.steps.find((_, i) => !ord.includes(i));
    if (loose) throw new Error(trf("“{name}” isn't connected to the other steps. Connect it or remove it.", { name: C.stepName(loose) }));
    const cards = d.first == null ? [] : [d.first, ...d.steps.map((_, i) => i).filter((i) => i !== d.first)];
    const steps = cards.map((i) => {
      const s = d.steps[i];
      const step = { id: s.id, at: { x: Math.round(s.at.x), y: Math.round(s.at.y) }, next: s.next == null ? "end" : d.steps[s.next].id };
      if (s.type === "split") step.also = s.also.map((j) => (j == null ? null : d.steps[j].id));
      const to = C.branchOf(d, i) != null ? d.steps[C.branchOf(d, i)].id : null;
      return C.K().toWire(s, step, to, ord.indexOf(i) + 1);
    });
    return { name: d.name, channel: d.channel, trigger, steps, enabled: !d.paused, start_at: { x: Math.round(d.startAt.x), y: Math.round(d.startAt.y) } };
  }

  // Cancel drops the changes and keeps the page; on a new workflow it goes back where you were.
  function cancel(f) {
    const w = C.saved(f);
    if (w) {
      // Cancel is one more step: Undo brings the changes back.
      C.load(f, w, true, "record");
      return;
    }
    C.forget(f);
    const back = f.back ?? { page: null, workflow: null };
    state.page = back.page;
    state.workflow = back.workflow;
    render();
  }
  // Whether it saved.
  async function save(f) {
    let spec, done = false;
    try {
      C.renumber(f);
      spec = specOf(f.draft);
    } catch (e) {
      f.error = e.message;
      drawFoot(f);
      return false;
    }
    // What's sent counts as saved, not what's typed while it goes.
    const sent = C.print(f.draft);
    f.saving = true;
    f.error = null;
    drawFoot(f);
    try {
      const command = f.id != null ? { command: "update_workflow", workflow: f.id, spec } : { command: "create_workflow", spec };
      const answer = await api("/api/command", { method: "POST", body: JSON.stringify(command) });
      // A workflow that starts from its webhook comes back with its address, shown once.
      const hook = answer.outcome?.WorkflowHook;
      const created = answer.outcome?.WorkflowCreated ?? (f.id == null ? hook?.workflow : null);
      f.hook = hook ? { workflow: hook.workflow, token: hook.token, copied: false } : null;
      f.renewing = false;
      if (created != null) {
        C.forget(f);
        f.id = created;
        state.flows[created] = f;
        if (state.page === "workflow" && state.workflow == null) state.workflow = created;
        state.runs = null;
      }
      f.base = sent;
      f.mine = true;
      f.stale = false;
      done = true;
    } catch (e) {
      f.error = e.message;
    }
    f.saving = false;
    f.pending = false;
    drawFoot(f);
    C.guard();
    refresh();
    return done;
  }
  async function removeWorkflow(f, w) {
    try {
      await api("/api/command", { method: "POST", body: JSON.stringify({ command: "delete_workflow", workflow: w.id }) });
      C.forget(f);
      state.page = null;
      refresh();
    } catch (e) {
      f.error = e.message;
      f.confirmDelete = false;
      drawFoot(f);
    }
  }

  // The panel: the selected step's inspector, the several selected cards', Start's, or the
  // workflow's fields. Drawn again after every change, except while one of its own text fields is
  // being typed in, which would lose the caret.
  function drawPanel(f) {
    const many = C.cardsOf(f.selected).length > 1 ? "many" : null;
    const step = many ?? (f.selected?.card === C.START ? "start" : f.selected?.card >= 0 && f.draft.steps[f.selected.card] ? f.selected.card : null);
    const focus = document.activeElement, inside = f.panel.contains(focus);
    if (inside && typing(focus) && f.panelFor === step) return;
    const keep = inside ? focus.id : null, same = f.panelFor === step, top = f.panel.scrollTop;
    f.panelFor = step;
    const close = f.narrow ? el("button", { type: "button", class: "ghost icon wf-panel-close", id: "workflow-panel-close", title: tr("Close"), "aria-label": tr("Close"),
      onclick: () => { C.select(f, null, false); closePanel(f); } }, icon("x", 16)) : null;
    f.panel.replaceChildren(...(many ? several(f, close) : step === "start" ? C.T().panel(f, close, group) : step != null ? inspector(f, step, close) : fields(f, close)));
    if (same) f.panel.scrollTop = top;
    if (keep) document.getElementById(keep)?.focus({ preventScroll: true });
    drawRuns(f);
  }

  // "Step 3 · Dato", or "Not connected · Dato" for a card nothing reaches.
  function stepLabel(d, j) {
    const number = C.order(d).indexOf(j) + 1, name = C.stepName(d.steps[j]);
    return number ? trf("Step {number} · {name}", { number, name }) : trf("Not connected · {name}", { name });
  }
  const choices = (id, options) => el("div", { class: "wf-choices", id },
    options.map(([key, label, on, pick]) => el("button", { type: "button", class: "wf-choice", id: key, "aria-pressed": String(on), onclick: pick }, el("span", {}, label))));

  // The selected step: who does it, what (or how long it waits), where it goes on to, and where a
  // rejection, a failure or a no goes; a Run at once's lines (workflow_split.js), and what a Wait
  // for all does.
  function inspector(f, i, close) {
    const d = f.draft, s = d.steps[i], owner = editing(), K = C.K();
    const number = C.order(d).indexOf(i) + 1, words = K.panelWords(s.type, number);
    const title = !number ? trf("Not connected · {name}", { name: C.stepName(s) }) : words.title;
    const back = el("button", { type: "button", class: "ghost", id: "workflow-back", onclick: () => C.select(f, null, false) }, icon("chevron-left", 14), tr("Workflow"));
    const parts = [el("div", { class: "wf-panel-top" }, back, close), el("h3", { id: "inspector-title" }, title)];
    const pick = (fn) => () => { fn(); C.changed(f); };
    const next = C.nextOf(d, i), branch = C.branchOf(d, i);
    if (s.type === "split") parts.push(C.X().fields(f, i, owner, stepLabel));
    if (s.type === "join") parts.push(el("p", { class: "help wf-join-help", id: "join-note" }, tr("Goes on once every line has arrived.")));
    if (!owner) {
      if (K.hasAgent(s.type)) parts.push(group(tr("Agent"), el("div", { class: "wf-who" }, s.agent != null ? agentFace(s.agent, 20) : null, el("span", {}, s.agent != null ? agentName(s.agent) : "")), null));
      if (s.type === "wait") parts.push(fact(tr("Wait"), K.waitWords(s.wait), "step-wait"));
      if (words.text) parts.push(fact(words.text[0], s.text || words.text[4], "step-text"));
      if (words.next) parts.push(fact(words.next[0], next == null ? tr("Nothing, the workflow ends here") : stepLabel(d, next), "step-next"));
      if (words.branch) parts.push(fact(words.branch[0], branch == null ? tr("Stop the workflow") : stepLabel(d, branch), "step-branch"));
      return parts;
    }
    if (K.hasAgent(s.type)) {
      const members = channelOf(d.channel)?.members ?? [];
      parts.push(group(tr("Agent"), !members.length ? el("p", { class: "wf-warn" }, tr("This channel has no agents yet."))
        : el("div", { class: "chips", id: "step-agents" }, members.map((id) => el("button", { type: "button", class: "chip", id: `step-agent-${id}`, "aria-pressed": String(s.agent === id),
          onclick: pick(() => { s.agent = id; s.slot = null; }) }, agentFace(id, 16), el("span", {}, agentName(id)))))));
    }
    if (s.type === "wait") {
      const [control, help] = K.waitControl(f, s);
      parts.push(group(tr("Wait"), control, help));
    }
    if (words.text) {
      const [label, rows, placeholder, help] = words.text;
      const text = el("textarea", { id: "step-text", rows, placeholder });
      text.value = s.text;
      let note = C.T().fieldsNote(f, s.text);
      text.addEventListener("input", () => {
        s.text = text.value;
        C.changed(f, "typing");
        const next = C.T().fieldsNote(f, s.text);
        note.replaceWith(next);
        note = next;
      });
      parts.push(el("div", { class: "wf-field" }, el("label", { for: "step-text" }, label), text, C.T().insertButton(f, text), note, help ? el("p", { class: "help" }, help) : null));
    }
    const others = d.steps.map((_, j) => j).filter((j) => j !== i);
    if (words.next) {
      parts.push(group(words.next[0], choices("step-next", [["step-next-none", tr("Nothing, the workflow ends here"), next == null, pick(() => C.setNext(d, i, null))],
        ...others.filter((j) => C.canConnect(d, i, j)).map((j) => [`step-next-${d.steps[j].serial}`, stepLabel(d, j), next === j, pick(() => C.setNext(d, i, j))])]),
      words.next[1]));
    }
    if (words.branch) {
      parts.push(group(words.branch[0], choices("step-branch", [["step-branch-none", tr("Stop the workflow"), branch == null, pick(() => C.setBranch(d, i, null))],
        ...others.map((j) => [`step-branch-${d.steps[j].serial}`, stepLabel(d, j), branch === j, pick(() => C.setBranch(d, i, j))])]), words.branch[1]));
    }
    // A copy of a Run at once or a Wait for all alone could never be saved, so there's none.
    const pair = s.type === "split" || s.type === "join";
    // Run from this step goes first, and says under the row why it can't run now.
    const [runFrom, why] = C.U().runFromButton(f, i);
    parts.push(el("div", { class: "wf-field" }, el("div", { class: "wf-actions" }, runFrom,
      pair ? null : action("step-duplicate", "copy", tr("Duplicate step"), () => C.S().duplicate(f)),
      action("step-remove", "trash-2", tr("Remove step"), () => { C.removeStep(d, i); C.select(f, null, false); C.changed(f); })), why));
    return parts;
  }
  const action = (id, glyph, word, onclick) => el("button", { type: "button", class: "ghost", id, onclick }, icon(glyph, 14), word);

  // Several cards selected (only an owner can): how many steps (Start moves with them, but isn't
  // counted, duplicated or removed), Duplicate and Remove steps, and how to move them.
  function several(f, close) {
    const back = el("button", { type: "button", class: "ghost", id: "workflow-back", onclick: () => C.select(f, null, false) }, icon("chevron-left", 14), tr("Workflow"));
    const count = C.cardsOf(f.selected).filter((n) => n >= 0).length;
    return [el("div", { class: "wf-panel-top" }, back, close), el("h3", { id: "selection-title" }, trn(count, "{count} step selected", "{count} steps selected", { count })),
      el("div", { class: "wf-field" }, el("div", { class: "wf-actions" },
        C.S().lone(f) ? null : action("workflow-duplicate", "copy", tr("Duplicate"), () => C.S().duplicate(f)),
        action("workflow-remove-selected", "trash-2", tr("Remove steps"), () => C.removeSelected(f))),
      el("p", { class: "help", id: "selection-help" }, tr("Drag one to move them all. Shift-click a step to add it or take it away.")))].filter(Boolean);
  }

  // The workflow's own fields: the run going on now, step by step, then its name, channel, when it
  // runs, Paused, and its past runs.
  function fields(f, close) {
    const d = f.draft, w = C.saved(f), owner = editing();
    const top = close ? el("div", { class: "wf-panel-top" }, el("span", { class: "grow" }), close) : null;
    f.live = el("div", { class: "wf-field wf-live", id: "workflow-live", hidden: true });
    f.runs = el("div", { class: "wf-runs" });
    const runs = f.id != null ? group(tr("Past runs"), f.runs) : null;
    const paused = el("input", { id: "workflow-paused", type: "checkbox", disabled: !owner });
    paused.checked = d.paused;
    paused.addEventListener("change", () => { d.paused = paused.checked; C.changed(f); });
    const pausedField = el("div", { class: "wf-field" }, el("label", { class: "check" }, paused, " ", tr("Paused")),
      el("p", { class: "help", id: "workflow-paused-help" }, C.U().pausedHelp(f) ?? tr("A paused workflow keeps how it starts but doesn't start by itself. Run now still works.")));
    if (!owner) {
      const channel = channelOf(d.channel);
      return [top, f.live, fact(tr("Channel"), channel ? `#${channel.name}` : "", "workflow-channel"),
        C.T().summary(f), pausedField, runs].filter(Boolean);
    }
    const name = el("input", { id: "workflow-name", placeholder: tr("Weekly report"), autocomplete: "off" });
    name.value = d.name;
    name.addEventListener("input", () => { d.name = name.value; C.changed(f, "typing"); });
    const groups = groupChannels();
    const pickChannel = (id) => {
      // Roles from a template or a file are matched in the new channel (workflow_tools.js).
      if (C.U().matching(f)) return C.U().changeChannel(f, id);
      d.channel = id;
      // Agents from another channel can't do steps here.
      const members = channelOf(id)?.members ?? [];
      for (const s of d.steps) if (s.agent != null && !members.includes(s.agent)) s.agent = members[0] ?? null;
      C.changed(f);
    };
    const channels = !groups.length ? el("p", { class: "wf-warn", id: "workflow-channel" }, tr("Create a channel first: workflows run in one, with its agents."))
      : el("div", { class: "chips", id: "workflow-channel" }, groups.map((c) => el("button", { type: "button", class: "chip", id: `workflow-channel-${c.id}`,
        "aria-pressed": String(d.channel === c.id), onclick: () => pickChannel(c.id) }, el("span", {}, `#${c.name}`))));
    return [top, f.live,
      group(tr("Name"), name, tr("What it does, in a few words."), "workflow-name"),
      group(tr("Channel"), channels, tr("Its steps are posted, and its agents work, here.")),
      C.U().agentsGroup(f, group), C.T().summary(f), pausedField, runs].filter(Boolean);
  }

  // The run going on now, at the top of the panel as the desktop's is under its status line: how
  // it stands and the steps it went through so far. It comes with the workflow, so it doesn't wait
  // for the past runs to be read.
  function drawLive(f) {
    if (!f.live?.isConnected) return;
    const r = C.saved(f)?.run, list = r ? C.pathList(f, r) : null;
    const focus = document.activeElement, keep = f.live.contains(focus) ? focus.id : null;
    const [word, tone] = RUN_WORDS[r?.status] || [r?.status, ""];
    f.live.hidden = !list;
    f.live.replaceChildren(...(list ? [el("span", { class: `check-line ${tone}` }, el("i"), el("span", {}, r.resume_at ? C.K().waitingWords(r) : tr(word))), list] : []));
    if (keep) document.getElementById(keep)?.focus({ preventScroll: true });
  }

  // Its latest 20 runs: when each started, how, how it ended, and how long it took. Pressing one
  // shows on the canvas where it ended, and pressing it again lets it go; the run under way isn't
  // picked, as the canvas shows it already. Under the picked run, the steps it went through.
  function drawRuns(f) {
    drawLive(f);
    C.T().drawLive(f);
    if (!f.runs || f.id == null || !f.runs.isConnected) return;
    const runs = state.runs?.workflow === f.id ? state.runs : { list: null, error: null };
    const live = C.saved(f)?.run?.id;
    const focus = document.activeElement, keep = f.runs.contains(focus) ? focus.id : null;
    f.runs.replaceChildren(runs.error ? el("p", { class: "note" }, runs.error)
      : runs.list === null ? el("p", { class: "note" }, tr("Reading its runs…"))
      : !runs.list.length ? el("p", { class: "note" }, tr("No runs yet."))
      : el("ul", { class: "run-list", id: "workflow-runs" }, runs.list.slice(0, 20).map((r) => {
        const [word, tone] = RUN_WORDS[r.status] || [r.status, ""];
        // A run on a Wait step is "running" on the wire; it says until when, as the canvas's chip does.
        const how = r.status === "running" && r.resume_at ? C.K().waitingWords(r)
          : r.status === "done" || r.status === "running" ? tr(word) : trf("{status} at step {step}", { status: tr(word), step: r.step + 1 });
        const time = startedAt(r.started_at);
        // The start time is never cut: the status beside it is, or goes under it when both don't fit.
        const line = el("span", { class: `check-line ${tone}` }, el("i"), el("span", { class: "wf-run-what" },
          el("span", { class: "wf-run-time" }, C.R().runWhen(r, time)),
          el("span", { class: "note wf-run-status" }, `${how}${r.finished_at ? ` · ${took(r.finished_at - r.started_at)}` : ""}`)));
        if (r.id === live || r.status === "running" || r.status === "awaiting_approval") {
          return el("li", {}, el("div", { class: "wf-run-row", id: `workflow-run-${r.id}` }, line));
        }
        const picked = f.pastRun?.id === r.id;
        const ended = startedAt(r.finished_at ?? r.started_at);
        // A done run says when it finished even when its last step has been removed since.
        const second = !picked ? null : r.status === "done" ? trf("Finished {time}", { time: ended })
          : C.stepOf(f, r) == null ? tr("Its step is no longer in this workflow.") : trf("Ended {time}", { time: ended });
        return el("li", {}, el("button", { type: "button", class: "wf-run-row", id: `workflow-run-${r.id}`, "aria-pressed": String(picked),
          onclick: () => C.pickRun(f, picked ? null : r) }, line, second ? el("span", { class: "wf-run-ended", id: "workflow-run-ended" }, second) : null),
          picked ? C.pathList(f, r) : null);
      })));
    if (keep) document.getElementById(keep)?.focus({ preventScroll: true });
  }

  return { layout, showPanel, togglePanel, closePanel, drawHead, drawFoot, drawPanel, drawRuns, save, specOf };
}

function renderWorkflow(data) {
  flowCanvas.show(data);
}

// "New workflow": an empty canvas, Start and the slot for the first step. A draft already begun
// is kept; one nobody touched starts again, in the channel open now. Cancel comes back here.
function newWorkflow() {
  const drafts = state.flows ?? {};
  if (drafts.new && !flowCanvas.dirty(drafts.new)) delete drafts.new;
  const back = { page: state.page, workflow: state.workflow };
  state.workflow = null;
  state.page = "workflow";
  render();
  const f = state.flows?.new;
  if (f && !(back.page === "workflow" && back.workflow == null)) f.back = back;
}
