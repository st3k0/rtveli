// Undo and redo on the workflow canvas (workflow.js draws the canvas itself), as the desktop app
// keeps them: each editor holds a stack of whole-draft snapshots, so each workflow's draft keeps
// its own history while you look elsewhere. workflow.js notes every edit here from `changed`,
// after it's made; the snapshot before it is the one kept from the edit before. The camera, the
// selection and runs are never in it. workflow.js makes this once, with the canvas's own helpers
// as C, the first time it needs it.
"use strict";

function flowUndo(C) {
  const DEPTH = 100;
  const shot = (d) => JSON.stringify(d);
  // Typing carries on one step for as long as one field keeps the focus: each focus or blur in the
  // panel starts a new visit.
  let visit = 0;

  function reset(f) {
    f.history = { undo: [], redo: [], at: shot(f.draft), key: null };
  }
  // A workflow loaded into the editor: its history starts again ("clear"), stays as it was across
  // our own save coming back ("keep"), or takes the load as one more step, as Cancel does ("record").
  function loaded(f, how) {
    if (how === "clear" || !f.history) reset(f);
    else if (how === "keep") Object.assign(f.history, { at: shot(f.draft), key: null });
    else note(f, null);
  }
  // After an edit: the draft before it goes on the undo stack and redo empties, unless the edit goes
  // on with the one before (the same `key`: typing in the same field visit, arrows moving the same
  // card). An edit that changed nothing leaves the history as it is, and one that goes on back to
  // where its step began (typed, then the field's own undo) takes that step away, as the desktop's.
  function note(f, key) {
    const h = f.history, now = shot(f.draft);
    if (!h || now === h.at) return;
    const k = key === "typing" ? `typing:${visit}` : key;
    if (k == null || k !== h.key) {
      h.undo.push(h.at);
      if (h.undo.length > DEPTH) h.undo.shift();
      h.redo = [];
      h.key = k;
    } else if (now === h.undo.at(-1)) {
      h.undo.pop();
      h.key = null;
    }
    h.at = now;
  }
  // Something else happened (the selection changed): the next edit is a step of its own.
  function split(f) {
    if (f.history) f.history.key = null;
  }

  // Undo or redo: the snapshot comes back, the selection stays if what it picked is still there,
  // and whether the draft is unsaved is worked out again by comparing it with the saved one.
  function travel(f, from, to) {
    const h = f.history;
    if (!h || f.drag || !h[from].length) return false;
    const was = f.draft, sel = f.selected;
    h[to].push(h.at);
    h.at = h[from].pop();
    h.key = null;
    f.draft = JSON.parse(h.at);
    C.raiseSerial(f);
    f.selected = null;
    if (sel?.cards) {
      // Several cards: those still there stay selected.
      const back = (n) => {
        if (n === C.START) return [C.START];
        const id = was.steps[n]?.id, i = f.draft.steps.findIndex((s) => s.id === id);
        return id !== undefined && i >= 0 ? [i] : [];
      };
      f.selected = C.pick(sel.cards.flatMap(back));
    } else if (sel) {
      const [kind, n] = Object.entries(sel)[0];
      const id = n === C.START ? C.START : was.steps[n]?.id;
      const i = id === C.START ? C.START : f.draft.steps.findIndex((s) => s.id === id);
      const there = i === C.START ? kind !== "branch" : i >= 0;
      // A Run at once's other lines keep which line (`port`) they are.
      const linked = kind === "line" ? C.outOf(f.draft, i, sel.port) != null : kind === "branch" ? C.branchOf(f.draft, i) != null : true;
      if (id !== undefined && there && linked) f.selected = { ...sel, [kind]: i };
    }
    f.hover = null;
    // The panel draws again even while one of its fields has the focus, as its draft has gone.
    f.panelFor = undefined;
    C.changed(f);
    return true;
  }
  const undo = (f) => travel(f, "undo", "redo");
  const redo = (f) => travel(f, "redo", "undo");

  // Before a save, steps new in the draft take new ids: the snapshots take them too, so undoing
  // after the save gives back the same steps, not new ones.
  function renamed(f, ids) {
    const h = f.history;
    if (!h || !ids.size) return;
    const fix = (text) => {
      const d = JSON.parse(text);
      for (const s of d.steps) if (ids.has(s.id)) s.id = ids.get(s.id);
      return shot(d);
    };
    h.undo = h.undo.map(fix);
    h.redo = h.redo.map(fix);
    h.at = fix(h.at);
  }

  // ⌘Z undoes and ⇧⌘Z redoes; off a Mac Ctrl+Z, and Ctrl+Shift+Z or Ctrl+Y. In a text field with
  // the focus they're the field's own text undo; a checkbox or a button leaves them to the canvas.
  // While app.js has something open over the editor (its dialog, a menu, the palette) they never
  // reach the canvas under it.
  const NOT_TEXT = ["checkbox", "radio", "button", "submit", "reset", "range", "color", "file"];
  const textField = (n) => n instanceof HTMLElement && (n.isContentEditable || ["TEXTAREA", "SELECT"].includes(n.tagName) || (n.tagName === "INPUT" && !NOT_TEXT.includes(n.type)));
  const overlaid = () => document.querySelector("#dialog[open], .message-menu, #palette-layer") != null;
  function keyFor(e, mac, at) {
    if (textField(at) || overlaid()) return null;
    const command = mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
    if (!command || e.altKey) return null;
    const key = e.key.toLowerCase();
    if (key === "z") return e.shiftKey ? "redo" : "undo";
    return !mac && key === "y" && !e.shiftKey ? "redo" : null;
  }

  // Undo and Redo, in a pill beside the zoom's. Members never see it, nor a new workflow before
  // its first change.
  function build(f) {
    const button = (id, label, cls, run) => el("button", { type: "button", id, class: cls, title: label, "aria-label": label, disabled: true, onclick: () => run(f) }, icon("undo-2", 16));
    f.undoButton = button("workflow-undo", tr("Undo"), null, undo);
    f.redoButton = button("workflow-redo", tr("Redo"), "redo", redo);
    f.undoPill = el("div", { class: "wf-pill wf-undo", id: "workflow-history", hidden: true }, f.undoButton, f.redoButton);
    const next = () => { visit++; };
    f.panel.addEventListener("focusin", next);
    f.panel.addEventListener("focusout", next);
    return f.undoPill;
  }
  function drawPill(f) {
    const h = f.history;
    if (!h || !f.undoPill) return;
    f.undoPill.hidden = !isOwner() || (f.id == null && !h.undo.length && !h.redo.length);
    f.undoButton.disabled = !h.undo.length;
    f.redoButton.disabled = !h.redo.length;
    // A press that emptied its stack disabled its own button: the canvas takes the focus, so the
    // keys still work.
    const at = document.activeElement;
    if ((at === f.undoButton || at === f.redoButton) && at.disabled) f.canvas.focus({ preventScroll: true });
  }

  return { loaded, note, split, undo, redo, renamed, keyFor, build, drawPill };
}
