// Runs on the workflow canvas (workflow.js draws the canvas itself): which card a run is on, the
// chip and buttons drawn over that card, the path it took, the past run picked in the panel, and
// the pill naming it, as the desktop app shows them (crates/rtveli-app/src/app/workflow.rs, ui/workflow_canvas.rs).
// All of it is drawn over the draft and never part of it. workflow.js makes this once, with the
// canvas's own helpers as C, the first time it needs it.
"use strict";

function flowRuns(C) {
  // Which card a run is on, as the desktop's App::run_card: the draft's step with its step's id.
  // A run saved before steps had ids goes by its place in the saved workflow, whose step there
  // names the card. A step gone from the draft marks nothing.
  function stepOf(f, r) {
    if (!r) return null;
    let id = r.step_id;
    if (!id) {
      const w = C.saved(f);
      if (!w || r.step >= w.steps.length) return null;
      id = w.steps[r.step].id;
      if (!id) return r.step < f.draft.steps.length ? r.step : null;
    }
    const i = f.draft.steps.findIndex((s) => s.id === id);
    return i < 0 ? null : i;
  }
  const ENDS = { failed: "failed", rejected: "rejected", cancelled: "stopped" };
  // What the canvas shows: where a past run picked in the panel ended, or else the live run's step,
  // working, waiting for you, or waiting until a time ("until").
  function runShown(f) {
    if (f.pastRun) return { run: f.pastRun, card: stepOf(f, f.pastRun), kind: ENDS[f.pastRun.status] ?? null, live: false };
    const r = C.saved(f)?.run;
    return r ? { run: r, card: stepOf(f, r), kind: r.status === "awaiting_approval" ? "waiting" : r.resume_at ? "until" : "working", live: true } : null;
  }
  function chipWord(kind, run) {
    switch (kind) {
      case "working": return tr("Working");
      case "until": return C.K().waitingWords(run);
      case "waiting": return tr("Waiting for you");
      case "failed": return tr("Failed here");
      case "rejected": return tr("Rejected here");
      default: return tr("Stopped here");
    }
  }
  // The run's path on the canvas, as the desktop draws it: how many times each card ran, and the
  // lines it went along, `m{from}>{to}` for a main line and `b{from}>{to}` for a branch. As the
  // desktop's Path::of, how a step ended says which: rejected, failed or answered no went on by its
  // branch, anything else by its main line. Only lines the draft still has are drawn, so one is lit only
  // when it's the line the run went by and still leads to the next step on the path; another line
  // that leads there now stays unlit. Runs from before paths were kept mark nothing beyond their
  // end step.
  const cardOfStep = (f, id) => { const i = f.draft.steps.findIndex((s) => s.id === id); return i < 0 ? null : i; };
  function pathMarks(f, shown) {
    const counts = new Map(), trod = new Set(), path = shown?.run.path ?? [];
    // Every run starts at Start, so its line to the first step on the path is lit too.
    let before = path.length ? [C.START, { type: "done" }] : null;
    for (const e of path) {
      const n = cardOfStep(f, e.step);
      if (n != null) counts.set(n, (counts.get(n) ?? 0) + 1);
      if (before && before[0] != null && n != null) {
        const o = before[1], byBranch = o.type === "rejected" || o.type === "failed" || (o.type === "decided" && !o.yes);
        trod.add(`${byBranch ? "b" : "m"}${before[0]}>${n}`);
      }
      before = [n, e.outcome];
    }
    return { counts, trod };
  }
  // A visited card: "2×" when it ran more than once, at the left of its head after any status
  // chip, and a faint ring unless it's the card the run is on or ended at.
  function markVisit(f, n, card, shown) {
    const count = f.path?.counts.get(n);
    if (!count) return;
    if (count > 1) {
      const chip = el("span", { class: "wf-count" }, trf("{count}×", { count }));
      const head = card.querySelector(".wf-card-head"), status = head.querySelector(".wf-chip");
      if (status) status.after(chip);
      else head.prepend(chip);
    }
    if (!shown) card.classList.add("run-visited");
  }
  // What a step's time on the path came to, in words: a Wait step waits until a time, then has
  // waited, in the run `r`.
  function outcomeWord(o, s, r) {
    if (s?.type === "wait" && o.type === "waiting") return C.K().waitingWords(r);
    if (s?.type === "wait" && o.type === "done") return tr("Waited");
    switch (o.type) {
      case "running": return tr("Working");
      case "waiting": return tr("Waiting for you");
      case "done": return tr("Done");
      case "decided": return o.yes ? tr("Answered yes") : tr("Answered no");
      case "approved": return tr("Approved");
      case "rejected": return o.note ? trf("Rejected: “{note}”", { note: o.note }) : tr("Rejected");
      case "failed": return trf("Failed: {why}", { why: o.why });
      case "stopped": return tr("Stopped");
      // An outcome this client doesn't know, from a newer server.
      default: return "—";
    }
  }
  const hhmm = (at) => new Date(at).toLocaleTimeString(dateLocale(), { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
  const OUTCOME_TONES = { running: "info", waiting: "warn", failed: "bad" };
  // The run's path, step by step, under its row in the panel, as the desktop's: each step's number,
  // who did it and when it started (HH:MM), with how it went under them. Pressing a row selects its
  // card. Null for an old run. Its ids name the run, as the desktop's keys do, so the live run's
  // list and a picked past run's never share one.
  function pathList(f, r) {
    if (!r?.path?.length) return null;
    const saved = C.saved(f);
    return el("ol", { class: "wf-path", id: `workflow-path-${r.id}` }, r.path.map((e, i) => {
      const n = cardOfStep(f, e.step), gone = n == null ? saved?.steps.find((x) => x.id === e.step) : null;
      const s = n != null ? f.draft.steps[n] : gone ? C.K().fromWire(gone) : null;
      const who = !s ? tr("No longer in this workflow") : C.K().hasAgent(s.type) && s.agent == null ? tr("No agent") : C.stepName(s);
      const time = hhmm(e.started_at), how = outcomeWord(e.outcome, s, r);
      const tone = s?.type === "wait" && e.outcome.type === "waiting" ? "info" : OUTCOME_TONES[e.outcome.type] ?? "";
      const label = trf("Step {number}, {who}: {outcome}, {time}", { number: e.number, who, outcome: how, time });
      const parts = [el("span", { class: "wf-path-step", "aria-hidden": "true" }, trf("Step {number} · {name}", { number: e.number, name: who })),
        el("span", { class: "wf-path-time", "aria-hidden": "true" }, time),
        el("span", { class: `wf-path-how ${tone}`, "aria-hidden": "true" }, how)];
      return el("li", {}, n == null ? el("div", { class: "wf-path-row", id: `workflow-path-${r.id}-${i}`, role: "group", "aria-label": label }, ...parts)
        : el("button", { type: "button", class: "wf-path-row", id: `workflow-path-${r.id}-${i}`, "aria-label": label, onclick: () => goTo(f, n) }, ...parts));
    }));
  }
  // Show, or a path row pressed: the camera centres the card at the same zoom when any of it is out
  // of view, and the card is selected and focused.
  function goTo(f, n) {
    if (outOfView(f, n)) {
      const p = f.draft.steps[n].at, z = f.cam.z;
      C.setCam(f, f.size[0] / 2 - (p.x + C.STEP_W / 2) * z, f.size[1] / 2 - (p.y + C.STEP_H / 2) * z, z);
      f.cam.moved = true;
    }
    C.select(f, { card: n }, false);
    f.world.querySelector(`[data-card="${n}"]`)?.focus({ preventScroll: true });
  }
  function outOfView(f, n) {
    if (!f.size[0]) return false;
    const p = f.draft.steps[n].at, { x, y, z } = f.cam, left = p.x * z + x, top = p.y * z + y;
    return left < 0 || top < 0 || left + C.STEP_W * z > f.size[0] || top + C.STEP_H * z > f.size[1];
  }
  const waiting = (shown) => Boolean(shown?.live && shown.kind === "waiting");
  // Whether a reject note is open on the live run's card: the same draft the chat's card shows.
  const noting = (shown) => waiting(shown) && notingOn(shown.run.id, shown.run.step_id);
  // When this changes (a run moves on, a past run is picked, a note opens or is written in the
  // chat, an answer goes), the cards are drawn again.
  function overlayKey(f) {
    const s = runShown(f);
    return s ? JSON.stringify([s.run.id, s.run.status, s.run.step_id, s.run.resume_at, s.card, s.kind, (s.run.path ?? []).map((e) => `${e.step}:${e.outcome.type}`).join(), noting(s) && state.rejecting.text, waiting(s) && answering(s.run.id, s.run.step_id)]) : "";
  }
  // Picking a past run in the panel, or letting it go (null).
  function pickRun(f, r) {
    f.pastRun = r ? { ...r } : null;
    C.draw(f);
    drawPill(f);
    C.drawRuns(f);
  }
  function closeNote(id) {
    state.rejecting = null;
    render();
    $(`canvas-reject-${id}`)?.focus({ preventScroll: true });
  }
  // The live run's card when any of it is outside the canvas, as the desktop's: null when it's in
  // view, or there's no live run on a card.
  function away(f) {
    const s = runShown(f);
    return s?.live && s.card != null && outOfView(f, s.card) ? s : null;
  }
  // The pill at the canvas's top right says which past run it shows, so a closed panel still does;
  // with none picked, that the live run's card is out of view, with Show to go to it. The camera
  // and every drawing ask again, so the live pill is built only when what it says changes.
  function drawPill(f) {
    const r = f.pastRun, out = r ? null : away(f);
    const key = out ? `${out.kind}:${out.card}:${out.run.resume_at}` : "";
    if (!r && key === f.pillKey) return;
    f.pillKey = r ? null : key;
    f.runPill.hidden = !r && !out;
    if (out) {
      const dot = out.kind === "until" ? el("span", { class: "wf-pill-clock" }, icon("clock", 12)) : el("i", { class: out.kind === "waiting" ? "warn" : "info" });
      f.runPill.replaceChildren(dot, el("span", {}, chipWord(out.kind, out.run)),
        el("button", { type: "button", class: "ghost wf-run-go", id: "workflow-run-show", onclick: () => goTo(f, out.card) }, tr("Show")));
      return;
    }
    if (!r) { f.runPill.replaceChildren(); return; }
    const time = startedAt(r.started_at), clear = tr("Stop showing this run");
    f.runPill.replaceChildren(el("i", { class: RUN_WORDS[r.status]?.[1] ?? "" }),
      el("span", {}, r.trigger === "schedule" ? trf("{time} on schedule", { time }) : trf("{time} by hand", { time })),
      el("button", { type: "button", class: "ghost icon", id: "workflow-run-clear", title: clear, "aria-label": clear, onclick: () => pickRun(f, null) }, icon("x", 14)));
  }
  // The chip: who (the agent working, or you), the word, and a spinner while it works; a clock
  // while a Wait step waits.
  function runChip(s, kind, word) {
    if (kind === "until") return el("span", { class: "wf-chip until" }, icon("clock", 12), el("span", {}, word));
    const me = state.data.me;
    const face = kind === "working" && s.agent != null ? agentFace(s.agent, 16) : kind === "waiting" ? avatar("person", me.id, me.name, 16) : null;
    return el("span", { class: `wf-chip ${kind}${face ? " face" : ""}` }, face, el("span", {}, word),
      kind === "working" ? el("span", { class: "mark spinner", "aria-hidden": "true" }) : null);
  }
  // A waiting card's body, in place of who and what: the question with Approve and Reject, or
  // the reject note. They answer for the step the run waits at, keyed by the run.
  function waitingBody(shown, first) {
    const id = shown.run.id, step = shown.run.step_id;
    if (noting(shown)) {
      const row = rejectRow(id, id, step, "canvas-");
      row.classList.add("wf-run-act");
      return [row];
    }
    return [el("div", { class: "wf-card-ask" }, first || tr("No instructions yet")), approveButtons(id, id, step, "canvas-", "wf-run-act")];
  }
  // Escape, after a drag, as the desktop's App::workflow_escape: a note the canvas shows goes first
  // (no past run picked, the run waiting at that step, its card in the draft); then the card
  // selection and the floating panel, together; last the past run. False when there was none.
  function escape(f, at) {
    const shown = runShown(f);
    const floating = f.narrow && f.panelOpen;
    if (noting(shown) && shown.card != null) closeNote(shown.run.id);
    else if (f.selected || floating) {
      const fromPanel = f.panel.contains(at);
      if (f.selected) C.select(f, null, false);
      if (floating) C.closePanel(f);
      if (fromPanel) f.canvas.focus({ preventScroll: true });
    } else if (f.pastRun) pickRun(f, null);
    else return false;
    return true;
  }

  return { stepOf, runShown, chipWord, waiting, noting, overlayKey, pickRun, drawPill, runChip, waitingBody, escape, pathMarks, markVisit, pathList };
}
