// Running steps at once on the workflow canvas (workflow.js draws the canvas itself), as the
// desktop's: a Run at once ("split") starts two to four lines, its `next` and then each of `also`,
// from the dots along its bottom edge, and they meet at a Wait for all ("join"). The palette adds
// the two together, connected; removing one removes the other (workflow.js's removeSteps).
// workflow.js makes this once, with the canvas's own helpers as C, the first time it needs it.
"use strict";

function flowSplit(C) {
  const MAX_LINES = 4;
  // A line's letter sits this far under its dot.
  const LETTER_Y = 14;
  // The letter each line goes by, on the card, in the panel and on the run's path, as the core's
  // line_letter: not translated.
  const letter = (k) => "ABCD"[k] ?? "";

  // The Wait for all a Run at once's lines meet at: the first one a line reaches, along `next`
  // before branches, as the core finds it (WorkflowSpec::join_of).
  function joinOf(d, i) {
    for (const start of C.outs(d, i)) {
      const seen = new Set(), stack = [start];
      while (stack.length) {
        const at = stack.pop();
        if (at == null || at >= d.steps.length || seen.has(at)) continue;
        seen.add(at);
        const s = d.steps[at];
        if (s.type === "join") return at;
        if (s.type !== "split") stack.push(C.branchOf(d, at), s.next);
      }
    }
    return null;
  }
  // The step that goes with `n`: a Run at once's Wait for all, or the Run at once whose lines meet
  // at a Wait for all.
  function partner(d, n) {
    const s = d.steps[n];
    if (s?.type === "split") return joinOf(d, n);
    if (s?.type !== "join") return null;
    const i = d.steps.findIndex((x, j) => x.type === "split" && joinOf(d, j) === n);
    return i < 0 ? null : i;
  }

  // "Run at once" added on `into`'s line out `port`: its Wait for all three rows below, with both
  // lines going straight to it, for steps to be dropped on them; the Wait for all goes on where
  // the line went. One undo step, with the Run at once selected.
  function addSplit(f, step, into, port) {
    const d = f.draft, i = d.steps.length, top = Math.max(f.lastId, ...d.steps.map((s) => s.id));
    const join = { at: { x: step.at.x, y: step.at.y + 3 * C.PITCH }, ...C.K().blank(f, "join") };
    f.lastId = top + 2;
    d.steps.push({ ...step, id: top + 1, serial: f.nextSerial++, next: i + 1, branch: null, also: [i + 1] },
      { ...join, id: top + 2, serial: f.nextSerial++, next: C.outOf(d, into, port), branch: null });
    C.setOut(d, into, port, i);
    C.select(f, { card: i });
    C.changed(f);
  }
  // Another line, up to four, going straight to the Wait for all.
  function addChain(f, i) {
    const d = f.draft;
    if (C.outs(d, i).length >= MAX_LINES) return;
    d.steps[i].also.push(joinOf(d, i));
    C.changed(f);
  }
  // A line taken away with the steps only it reaches, while there are more than two: the ones
  // after it move up a letter, and the Run at once stays selected. As the desktop's remove_chain.
  function removeChain(f, i, k) {
    const d = f.draft, lines = C.outs(d, i);
    if (lines.length <= 2 || k >= lines.length) return;
    const join = joinOf(d, i), s = d.steps[i];
    const kept = reach(d, [...lines.filter((_, j) => j !== k), join == null ? null : d.steps[join].next], join);
    const gone = [...reach(d, [lines[k]], join)].filter((n) => !kept.has(n));
    if (k === 0) s.next = s.also.shift();
    else s.also.splice(k - 1, 1);
    C.removeSteps(d, gone);
    C.select(f, { card: d.steps.indexOf(s) });
    C.changed(f);
  }
  // The steps `from` reaches by `next` and branches, short of `stop` and of any Run at once or
  // Wait for all.
  function reach(d, from, stop) {
    const seen = new Set(), stack = [...from];
    while (stack.length) {
      const i = stack.pop(), s = d.steps[i];
      if (i == null || !s || i === stop || s.type === "split" || s.type === "join" || seen.has(i)) continue;
      seen.add(i);
      stack.push(s.next, C.branchOf(d, i));
    }
    return seen;
  }

  // A Run at once's dots along its bottom edge, one per line (line A's `-out`, the others'
  // `-out-{k}`), for owners; under each, its letter, which picks its line (members see a connected
  // line's).
  function ports(f, n, card, owner, port) {
    const starts = C.outs(f.draft, n), sel = f.selected;
    starts.forEach((to, k) => {
      const x = C.STEP_W * (k + 1) / (starts.length + 1), on = to != null;
      if (owner) {
        const dot = card.appendChild(port("out", x, C.STEP_H, on ? " on" : ""));
        const word = trf("Connect line {line} to its first step", { line: letter(k) });
        Object.assign(dot, { id: k ? `${card.id}-out-${k}` : `${card.id}-out`, title: word }).dataset.k = k;
        dot.setAttribute("aria-label", word);
      }
      if (!owner && !on) return;
      const picked = sel?.line === n && (sel.port ?? 0) === k;
      card.append(el("span", { class: `wf-label yes${on ? " on" : ""}${picked ? " picked" : ""}`, id: `${card.id}-line-${k}-label`, "data-link": "line", "data-k": k,
        style: `left:${x}px;top:${C.STEP_H + LETTER_Y}px` }, letter(k)));
    });
  }

  // The Run at once's part of its inspector: how many lines, each line's letter and first step
  // (with Remove this chain while there are more than two), Add a chain while there are fewer
  // than four, and what it does. Members read the same, without the buttons.
  function fields(f, i, owner, label) {
    const d = f.draft, starts = C.outs(d, i), count = starts.length;
    // Where each line starts: a step, straight to the Wait for all, or nowhere yet.
    const to = (j) => (j == null ? tr("Not connected") : d.steps[j].type === "join" ? tr("Wait for all") : label(d, j));
    const rows = el("ol", { class: "wf-split-lines", id: "split-lines" }, starts.map((j, k) => el("li", { class: "wf-split-line", id: `split-line-${k}` },
      el("span", { class: "wf-split-letter" }, letter(k)),
      el("span", { class: `wf-split-to${j == null ? " faint" : ""}` }, to(j)),
      owner && count > 2 ? el("button", { type: "button", class: "ghost icon", id: `split-remove-${k}`, title: tr("Remove this chain"), "aria-label": tr("Remove this chain"),
        onclick: () => removeChain(f, i, k) }, icon("x", 14)) : null)));
    const add = owner && count < MAX_LINES ? el("div", { class: "wf-actions" }, el("button", { type: "button", class: "ghost", id: "split-add", onclick: () => addChain(f, i) },
      icon("plus", 14), tr("Add a chain"))) : null;
    return el("div", { class: "wf-field" }, el("label", { id: "split-count" }, linesWord(count)), rows, add,
      el("p", { class: "help" }, tr("Steps on each line run at the same time. They meet at Wait for all.")));
  }
  const linesWord = (count) => trn(count, "{count} line runs at the same time", "{count} lines run at the same time", { count });

  return { MAX_LINES, letter, joinOf, partner, addSplit, addChain, removeChain, ports, fields, linesWord };
}
