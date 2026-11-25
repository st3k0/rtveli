// Pointers on the workflow canvas (workflow.js draws the canvas itself): one central handler on
// the canvas, which holds the capture, since a card's own element is drawn again while it moves.
// A press picks, drags a card (with the rest of the selection), a line, a branch or a new step from
// the palette, or pans; Shift- or ⌘-click adds a card to the selection or takes it away, and a
// Shift-drag on the background draws a selection box (workflow_select.js), as a tap and a drag do in
// select mode; two fingers pinch; the wheel pans, or zooms with ⌘ or Ctrl. Members only pan, zoom
// and pick one card.
// workflow.js makes this once, with the canvas's own helpers as C, the first time it needs it.
"use strict";

function flowPointer(C) {
  const { STEP_W, STEP_H, NEAR, MIN_ZOOM, MAX_ZOOM, place, setPlace, outOf, branchOf, setOut, setBranch, outPort, branchPort, snap, stepAt, canConnect,
    linkNear, lineNear, world, setCam, zoomAbout, select, changed, draw, drawSoon, catchUp, add, addStep, newStep, last, cardsOf } = C;
  // How near (on screen) a line is hovered, or picked with a finger.
  const LINE_HIT = 8, TOUCH_HIT = 12;
  // How far a pointer moves before a press becomes a drag; a finger that moves this far before
  // it has held a card for LIFT ms pans instead.
  const SLOP = 4, TOUCH_SLOP = 8, LIFT = 250;

  const viewPoint = (f, e) => { const r = f.canvas.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };
  function down(f, e) {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    // A run's buttons and note, and the pill, are pressed, never selected or dragged with their card.
    if (e.target.closest(".wf-zoom, .wf-undo, .wf-line-x, .wf-run-act, .wf-run-pill, .wf-select-mode, .wf-add-menu")) return;
    const q = viewPoint(f, e);
    f.pointers.set(e.pointerId, q);
    // A drag still going (its pointer's up was lost, or a second finger came) goes back first.
    cancelDrag(f);
    if (f.pointers.size === 2) {
      const [a, b] = [...f.pointers.values()];
      f.pinch = { dist: Math.hypot(a[0] - b[0], a[1] - b[1]) || 1, mid: [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2], cam: { ...f.cam } };
      f.canvas.setPointerCapture(e.pointerId);
      return;
    }
    if (f.pointers.size > 2) return;
    const d = f.draft, owner = isOwner(), touch = e.pointerType === "touch";
    // A finger seen once shows the palette's Select chip, on any screen (workflow.css).
    if (touch) document.documentElement.classList.add("wf-touch");
    // In select mode a card's ports and branch chip are part of the card, to tap.
    const mine = (sel) => (owner ? e.target.closest(sel) : null), edges = (sel) => (f.picking ? null : mine(sel));
    const chip = mine("[data-add]"), label = edges(".wf-label.on"), port = edges("[data-port]"), card = e.target.closest("[data-card]");
    const n = card ? Number(card.dataset.card) : null;
    // Select mode, or Shift or ⌘ (Ctrl off a Mac) with a mouse: the press adds to the selection.
    const adding = owner && (f.picking || (!touch && (e.shiftKey || (C.mac ? e.metaKey : e.ctrlKey))));
    if (chip) f.drag = { kind: "new", type: chip.dataset.add, chip, at: q };
    else if (label) {
      // A Run at once's letters pick their own line.
      const k = Number(label.dataset.k ?? 0);
      select(f, label.dataset.link === "line" ? (k ? { line: n, port: k } : { line: n }) : { branch: n });
      return;
    }
    else if (port?.dataset.port === "out") {
      // A Run at once has a dot per line; the others one.
      const k = Number(port.dataset.k ?? 0);
      f.drag = { kind: "line", from: n, port: k, was: outOf(d, n, k), to: outPort(d, n, k) };
    }
    else if (port?.dataset.port === "branch") f.drag = { kind: "branch", from: n, was: branchOf(d, n), to: branchPort(d, n) };
    else if (card && (touch || !owner)) {
      // A finger holds a card to pick it up, and pans if it moves first; a member's press only picks.
      // A card waiting for you isn't picked up, so a finger near its buttons never moves it.
      const g = f.drag = { kind: "press", node: n, from: { ...place(d, n) }, cam: [f.cam.x, f.cam.y] };
      if (owner && !card.classList.contains("run-waiting")) g.timer = setTimeout(() => lift(f, g), LIFT);
    } else if (card) {
      // Pressing a selected card keeps the selection, to drag them all; a click without a move
      // then selects only it. A card taken out of the selection isn't dragged.
      const was = cardsOf(f.selected);
      if (adding) C.S().toggle(f, n);
      else if (!was.includes(n)) select(f, { card: n });
      const group = cardsOf(f.selected);
      if (!group.includes(n)) { f.canvas.focus({ preventScroll: true }); e.preventDefault(); return; }
      f.drag = { kind: "card", node: n, from: { ...place(d, n) }, group: group.map((m) => [m, { ...place(d, m) }]), only: !adding && group.length > 1 };
    } else if (adding && (e.shiftKey || f.picking)) f.drag = { kind: "box", was: f.selected, base: cardsOf(f.selected) };
    else f.drag = { kind: "pan", from: [f.cam.x, f.cam.y] };
    Object.assign(f.drag, { q0: q, moved: false, pointer: e.pointerId, touch });
    f.canvas.setPointerCapture(e.pointerId);
    f.canvas.focus({ preventScroll: true });
    e.preventDefault();
  }
  // A held card is picked up, and shows it, but only moving it moves it. In select mode it joins
  // the selection, and the selection is lifted with it.
  function lift(f, g) {
    if (f.drag !== g || g.kind !== "press") return;
    Object.assign(g, { kind: "card", lifted: true });
    if (!f.picking) { select(f, { card: g.node }); return; }
    if (!cardsOf(f.selected).includes(g.node)) C.S().toggle(f, g.node);
    g.group = cardsOf(f.selected).map((m) => [m, { ...place(f.draft, m) }]);
    drawSoon(f);
  }
  function move(f, e) {
    const q = viewPoint(f, e);
    if (f.pointers.has(e.pointerId)) f.pointers.set(e.pointerId, q);
    if (f.pinch) {
      // Two fingers zoom about their midpoint, and pan as it moves.
      const [a, b] = [...f.pointers.values()];
      if (!b) return;
      const p = f.pinch, mid = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
      const z = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, p.cam.z * Math.hypot(a[0] - b[0], a[1] - b[1]) / p.dist));
      const at = [(p.mid[0] - p.cam.x) / p.cam.z, (p.mid[1] - p.cam.y) / p.cam.z];
      setCam(f, mid[0] - at[0] * z, mid[1] - at[1] * z, z);
      f.cam.moved = true;
      return;
    }
    const g = f.drag, d = f.draft;
    if (!g) {
      const hover = isOwner() ? linkNear(d, world(f, q), LINE_HIT / f.cam.z) : null;
      if (JSON.stringify(hover) !== JSON.stringify(f.hover)) { f.hover = hover; draw(f); }
      return;
    }
    if (e.pointerId !== g.pointer) return;
    const dx = q[0] - g.q0[0], dy = q[1] - g.q0[1];
    if (g.kind === "press") {
      if (Math.hypot(dx, dy) <= (g.touch ? TOUCH_SLOP : SLOP)) return;
      clearTimeout(g.timer);
      Object.assign(g, { kind: "pan", from: g.cam });
    }
    if (!g.moved && Math.abs(dx) < SLOP && Math.abs(dy) < SLOP) return;
    // A row of the "Add a step" menu dragged: the menu goes, and the ghost comes.
    if (g.menu && !g.moved) closeMessageMenu();
    g.moved = true;
    const z = f.cam.z;
    if (g.kind === "pan") {
      setCam(f, g.from[0] + dx, g.from[1] + dy, z);
      f.cam.moved = true;
      return;
    }
    if (g.kind === "box") { C.S().drawBox(f, g, q); return; }
    if (g.kind === "card") for (const [m, from] of group(g)) setPlace(d, m, { x: from.x + dx / z, y: from.y + dy / z });
    else if (g.kind === "line") { setOut(d, g.from, g.port, null); g.to = world(f, q); }
    else if (g.kind === "branch") { setBranch(d, g.from, null); g.to = world(f, q); }
    else if (g.kind === "new") { g.at = q; g.into = lineNear(d, world(f, q), NEAR / z); }
    drawSoon(f);
  }
  // The cards a card drag moves, each with where it was: the selection, or the one card a finger lifted.
  const group = (g) => g.group ?? [[g.node, g.from]];
  const inside = (node, e) => { const r = node.getBoundingClientRect(); return e.clientX >= r.left && e.clientX < r.right && e.clientY >= r.top && e.clientY < r.bottom; };
  function up(f, e) {
    f.pointers.delete(e.pointerId);
    if (f.pinch) { if (f.pointers.size < 2) f.pinch = null; return; }
    const g = f.drag;
    if (!g) { catchUp(f); return; }
    if (e.pointerId !== g.pointer) return;
    f.drag = null;
    clearTimeout(g.timer);
    const d = f.draft, q = viewPoint(f, e), p = world(f, q);
    if (g.kind === "press") {
      if (f.picking) C.S().toggle(f, g.node);
      else select(f, { card: g.node });
    }
    else if (g.kind === "card" && g.moved) {
      // The dragged card snaps (or with ⌥ doesn't), and the others move as far as it did.
      const at = place(d, g.node), to = e.altKey ? { x: Math.round(at.x), y: Math.round(at.y) } : { x: snap(at.x), y: snap(at.y) };
      for (const [m, from] of group(g)) setPlace(d, m, { x: from.x + to.x - g.from.x, y: from.y + to.y - g.from.y });
    } else if (g.kind === "card" && g.only) select(f, { card: g.node });
    else if (g.kind === "box") C.S().endBox(f, g);
    else if (g.kind === "line") {
      const target = stepAt(d, p);
      setOut(d, g.from, g.port, g.moved && target != null && canConnect(d, g.from, target) ? target : g.was);
      if (!g.moved) select(f, { card: g.from });
    } else if (g.kind === "branch") {
      const target = stepAt(d, p);
      setBranch(d, g.from, g.moved && target != null && target !== g.from ? target : g.was);
      if (!g.moved) select(f, { card: g.from });
    } else if (g.kind === "new") {
      // Released on its chip (or menu row) it's a press; on the other controls or off the canvas,
      // nothing.
      const pressed = inside(g.chip, e);
      if (g.menu && (pressed || g.moved)) closeMessageMenu();
      if (pressed) addStep(f, g.type);
      else if (g.moved && inside(f.canvas, e) && !inside(f.palette, e) && !inside(f.zoom, e) && !inside(f.undoPill, e)) {
        add(f, newStep(f, g.type, { x: snap(p[0] - STEP_W / 2), y: snap(p[1] - STEP_H / 2) }), g.into?.from ?? last(d), g.into?.port ?? 0);
      }
    } else if (g.kind === "pan" && !g.moved) {
      select(f, isOwner() ? linkNear(d, p, (g.touch ? TOUCH_HIT : LINE_HIT) / f.cam.z) : null);
    }
    changed(f);
    catchUp(f);
  }
  // A press on a row of the palette's "Add a step" menu, which floats outside the canvas: the canvas
  // takes the pointer, so its release adds the step as a chip's does, or its drag brings the ghost.
  function fromMenu(f, e, type, row) {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    cancelDrag(f);
    const q = viewPoint(f, e);
    f.pointers.set(e.pointerId, q);
    f.drag = { kind: "new", type, chip: row, at: q, q0: q, moved: false, pointer: e.pointerId, touch: e.pointerType === "touch", menu: true };
    f.canvas.setPointerCapture(e.pointerId);
    e.preventDefault();
  }
  // A pointer the canvas lost (cancelled, or its capture taken): it's forgotten, so a stale finger
  // never starts a pinch, and its drag goes back.
  function lost(f, e) {
    f.pointers.delete(e.pointerId);
    if (f.pinch && f.pointers.size < 2) f.pinch = null;
    if (f.drag?.pointer === e.pointerId) cancelDrag(f);
  }
  // Escape, or a lost pointer: everything goes back to where it was before the drag.
  function cancelDrag(f) {
    const g = f.drag;
    if (!g) return false;
    f.drag = null;
    clearTimeout(g.timer);
    const d = f.draft;
    if (g.kind === "card") for (const [m, from] of group(g)) setPlace(d, m, from);
    else if (g.kind === "box") { f.box.hidden = true; f.selected = g.was; }
    else if (g.kind === "line") setOut(d, g.from, g.port, g.was);
    else if (g.kind === "branch") setBranch(d, g.from, g.was);
    else if (g.kind === "pan") setCam(f, g.from[0], g.from[1], f.cam.z);
    changed(f);
    catchUp(f);
    return true;
  }
  function wheel(f, e) {
    e.preventDefault();
    const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? f.size[1] : 1;
    if (e.ctrlKey || e.metaKey) zoomAbout(f, viewPoint(f, e), Math.exp(-e.deltaY * unit * 0.01));
    else {
      setCam(f, f.cam.x - e.deltaX * unit, f.cam.y - e.deltaY * unit, f.cam.z);
      f.cam.moved = true;
    }
  }

  return { down, move, up, lost, cancelDrag, wheel, fromMenu };
}
