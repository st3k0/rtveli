// Several steps at once on the workflow canvas (workflow.js draws the canvas itself), as the
// desktop's: Shift- or ⌘-click adds a card or takes it away, a Shift-drag on the background draws a
// box that adds every step card it touches, ⌘A takes every step, and ⌘D or the panel's buttons
// duplicate them. Start can be selected with the steps, to move it along, but is never duplicated
// or removed. Only owners do any of it; touch has none of it. workflow.js makes this once, with
// the canvas's own helpers as C, the first time it needs it.
"use strict";

function flowSelect(C) {
  // Copies go this far right and down from their originals, before snapping.
  const OFFSET = 32;

  // A card added to the selection, or taken out of it.
  function toggle(f, n) {
    const now = C.cardsOf(f.selected);
    C.select(f, C.pick(now.includes(n) ? now.filter((m) => m !== n) : [...now, n]));
  }
  // ⌘A: every step (Start stays where it is unless picked too).
  function all(f) {
    C.select(f, C.pick(f.draft.steps.map((_, i) => i)));
  }

  // The selection box, from where the drag began to the pointer, in canvas pixels: its cards join
  // the ones selected before it began (`g.base`).
  function drawBox(f, g, q) {
    const x0 = Math.min(g.q0[0], q[0]), y0 = Math.min(g.q0[1], q[1]), x1 = Math.max(g.q0[0], q[0]), y1 = Math.max(g.q0[1], q[1]);
    f.box.hidden = false;
    f.box.style.cssText = `left:${x0}px;top:${y0}px;width:${x1 - x0}px;height:${y1 - y0}px`;
    const [a, b] = [C.world(f, [x0, y0]), C.world(f, [x1, y1])];
    const touched = f.draft.steps.map((s, i) => (s.at.x <= b[0] && s.at.x + C.STEP_W >= a[0] && s.at.y <= b[1] && s.at.y + C.STEP_H >= a[1] ? i : null)).filter((i) => i != null);
    f.selected = C.pick([...g.base, ...touched]);
    C.drawSoon(f);
  }
  // Let go, the box selects its cards with the ones before it. One that never moved touches
  // nothing: the cards stay, and a line selected goes.
  function endBox(f, g) {
    f.box.hidden = true;
    const now = f.selected;
    f.selected = g.was;
    C.select(f, g.moved ? now : C.pick(g.base));
  }

  // Copies of the selected steps (never Start), each with an id above any seen, the same kind,
  // agent and text, just below and right of its original. Links among the copied steps lead to the
  // copies; links out of the set lead where the original's did. Nothing leads to the copies, and
  // they become the selection, to be dragged into place: one undo step.
  function duplicate(f) {
    const d = f.draft, from = C.cardsOf(f.selected).filter((n) => n >= 0 && d.steps[n]);
    if (!from.length || !isOwner()) return false;
    const copy = new Map(from.map((n, k) => [n, d.steps.length + k]));
    const to = (n) => (n != null && copy.has(n) ? copy.get(n) : n);
    for (const n of from) {
      const s = d.steps[n];
      f.lastId = Math.max(f.lastId, ...d.steps.map((x) => x.id)) + 1;
      d.steps.push({ id: f.lastId, serial: f.nextSerial++, at: { x: C.snap(s.at.x + OFFSET), y: C.snap(s.at.y + OFFSET) },
        type: s.type, agent: s.agent, text: s.text, next: to(s.next), branch: to(s.branch) });
    }
    C.select(f, C.pick([...copy.values()]));
    C.changed(f);
    return true;
  }

  // ⌘A while the canvas has the focus, and ⌘D anywhere in the editor, outside a text field. ⌘D
  // never reaches the browser there, which would bookmark the page. True when the key was taken.
  function key(f, e, at, command) {
    const k = e.key.toLowerCase();
    if (!command || e.altKey || e.shiftKey || !isOwner() || typing(at) || (k !== "a" && k !== "d")) return false;
    if (k === "a" && !f.canvas.contains(at)) return false;
    e.preventDefault();
    if (k === "a") all(f);
    else duplicate(f);
    return true;
  }

  return { toggle, all, drawBox, endBox, duplicate, key };
}
