// Several steps at once on the workflow canvas (workflow.js draws the canvas itself), as the
// desktop's: Shift- or ⌘-click adds a card or takes it away, a Shift-drag on the background draws a
// box that adds every step card it touches, ⌘A takes every step, and ⌘D or the panel's buttons
// duplicate them. Start can be selected with the steps, to move it along, but is never duplicated
// or removed. A touch screen has no Shift or ⌘, so it has select mode instead: the palette's Select
// chip turns it on, then a tap adds a card or takes it away, a one-finger drag on the background
// draws the box, and a long press on a selected card lifts them all (workflow_pointer.js). It isn't
// part of the draft or its undo history. Only owners do any of it. workflow.js makes this once,
// with the canvas's own helpers as C, the first time it needs it.
"use strict";

function flowSelect(C) {
  // Copies go this far right and down from their originals, before snapping.
  const OFFSET = 32;
  // The smallest zoom select mode goes to on its own, to show the cards under the sheet.
  const TAP_ZOOM = 0.6;

  // A card added to the selection, or taken out of it. In select mode the sheet opens only for two
  // or more, so it doesn't cover the cards still to be tapped.
  function toggle(f, n) {
    const now = C.cardsOf(f.selected), next = C.pick(now.includes(n) ? now.filter((m) => m !== n) : [...now, n]);
    C.select(f, next, !f.picking || Boolean(next?.cards));
    if (f.picking) requestAnimationFrame(() => clearCovers(f));
  }

  // The palette's Select chip, shown on touch screens (workflow.css), and the bar that says what
  // select mode does, under the palette.
  function chip(f) {
    f.pickChip = el("button", { type: "button", class: "wf-pill wf-add wf-select-mode", id: "workflow-select-mode", "aria-pressed": "false",
      onclick: () => mode(f, !f.picking) }, icon("square", 14), el("span", {}, tr("Select")));
    f.pickHint = el("div", { class: "wf-select-hint", id: "workflow-select-hint", hidden: true }, tr("Tap steps to select them, or drag on empty space to draw a box."));
    return [f.pickChip, f.pickHint];
  }
  // Select mode on or off. Ending it keeps the selection.
  function mode(f, on) {
    f.picking = on && isOwner();
    f.root.classList.toggle("picking", f.picking);
    f.pickChip.setAttribute("aria-pressed", String(f.picking));
    f.pickChip.lastChild.textContent = f.picking ? tr("Done") : tr("Select");
    f.pickHint.hidden = !f.picking;
    if (f.picking) requestAnimationFrame(() => clearCovers(f));
  }
  // Select mode's bar sits over the top of the canvas, and on a phone the sheet over its bottom
  // once two steps are picked; neither may hide the cards still to be tapped, and a one-finger drag
  // draws a box there rather than moving the canvas. So the canvas moves just enough: down from
  // under the bar, or up from under the sheet; when the cards are taller than the room between
  // them, it also zooms out, though not below 60%, where cards get too small to tap.
  function clearCovers(f) {
    if (!f.picking) return;
    const cards = [...f.root.querySelectorAll(".wf-card")].map((c) => c.getBoundingClientRect());
    if (!cards.length) return;
    const bar = f.pickHint.hidden ? null : f.pickHint.getBoundingClientRect();
    const canvas = f.canvas.getBoundingClientRect();
    const top = bar ? bar.bottom + 8 : canvas.top;
    const underBar = bar ? cards.filter((r) => r.top < top && r.bottom > bar.top && r.left < bar.right && r.right > bar.left) : [];
    if (underBar.length) {
      C.setCam(f, f.cam.x, f.cam.y + top - Math.min(...underBar.map((r) => r.top)), f.cam.z);
      return;
    }
    if (!f.sheet || f.panel.hidden) return;
    const bottom = f.panel.getBoundingClientRect().top - 8;
    const highest = Math.min(...cards.map((r) => r.top)), lowest = Math.max(...cards.map((r) => r.bottom));
    if (lowest <= bottom) return;
    const room = bottom - top, tall = lowest - highest;
    if (tall <= room) {
      C.setCam(f, f.cam.x, f.cam.y - (lowest - bottom), f.cam.z);
      return;
    }
    // About the middle across and the highest card's top, which goes just under the bar.
    const z0 = f.cam.z, z = Math.min(z0, Math.max(TAP_ZOOM, z0 * room / tall));
    const cx = canvas.width / 2, wx = (cx - f.cam.x) / z0, wy = (highest - canvas.top - f.cam.y) / z0;
    C.setCam(f, cx - wx * z, top - canvas.top - wy * z, z);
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
    requestAnimationFrame(() => clearCovers(f));
  }

  // Copies of the selected steps (never Start), each with an id above any seen, the same kind,
  // agent, text and wait, just below and right of its original. Links among the copied steps lead to the
  // copies; links out of the set lead where the original's did. Nothing leads to the copies, and
  // they become the selection, to be dragged into place: one undo step.
  // A Run at once or a Wait for all selected without its partner: a copy of one alone could never
  // be saved, so the selection isn't duplicated, as on the desktop. A selected pair copies as both.
  function lone(f) {
    const d = f.draft, from = C.cardsOf(f.selected).filter((n) => n >= 0 && d.steps[n]);
    return from.some((n) => (d.steps[n].type === "split" || d.steps[n].type === "join") && !from.includes(C.X().partner(d, n)));
  }
  function duplicate(f) {
    const d = f.draft, from = C.cardsOf(f.selected).filter((n) => n >= 0 && d.steps[n]);
    if (!from.length || !isOwner() || lone(f)) return false;
    const copy = new Map(from.map((n, k) => [n, d.steps.length + k]));
    const to = (n) => (n != null && copy.has(n) ? copy.get(n) : n);
    for (const n of from) {
      const s = d.steps[n];
      f.lastId = Math.max(f.lastId, ...d.steps.map((x) => x.id)) + 1;
      d.steps.push({ id: f.lastId, serial: f.nextSerial++, at: { x: C.snap(s.at.x + OFFSET), y: C.snap(s.at.y + OFFSET) },
        type: s.type, agent: s.agent, text: s.text, wait: s.wait && { ...s.wait }, next: to(s.next), branch: to(s.branch), ...(s.also ? { also: s.also.map(to) } : {}) });
    }
    C.select(f, C.pick([...copy.values()]));
    C.changed(f);
    return true;
  }

  // ⌘A while the canvas has the focus, and ⌘D anywhere in the editor, outside a text field. ⌘D
  // never reaches the browser there, which would bookmark the page. Escape ends select mode first.
  // True when the key was taken.
  function key(f, e, at, command) {
    if (e.key === "Escape" && f.picking && !typing(at)) {
      e.preventDefault();
      mode(f, false);
      return true;
    }
    const k = e.key.toLowerCase();
    if (!command || e.altKey || e.shiftKey || !isOwner() || typing(at) || (k !== "a" && k !== "d")) return false;
    if (k === "a" && !f.canvas.contains(at)) return false;
    e.preventDefault();
    if (k === "a") all(f);
    else duplicate(f);
    return true;
  }

  return { toggle, all, drawBox, endBox, duplicate, lone, key, chip, mode };
}
