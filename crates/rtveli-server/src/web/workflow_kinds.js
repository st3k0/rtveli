// The kinds of workflow step and what differs between them on the canvas (workflow.js), as the
// desktop's (crates/rtveli-app/src/ui/workflow_canvas.rs, ui/workflow_editor.rs): the palette and
// its "Add a step" menu, each kind's card and names, its fields in the panel (workflow_panel.js),
// and how a step goes between the draft and the spec the core takes. workflow.js makes this once,
// with the canvas's own helpers as C, the first time it needs it.
"use strict";

function flowKinds(C) {
  // The palette's order: each kind's type, the end of its keys, its icon and its name.
  const KINDS = [
    ["ask", "ask", "bot", mark("Ask an agent")],
    ["decide", "decide", "split", mark("Let an agent decide")],
    ["approve", "approval", "shield-check", mark("Wait for approval")],
    ["wait", "wait", "clock", mark("Wait")],
    ["post", "post", "message-square", mark("Post a message")],
    ["split", "split", "git-fork", mark("Run at once")],
  ];
  // Not in the palette: "Run at once" brings its own (workflow_split.js).
  const JOIN = ["join", "join", "merge", mark("Wait for all")];
  // The palette shows every kind while its row fits on one line, as the desktop's does; below, one
  // chip with a menu. ROW_MIN stands in for the row's width (with the canvas's margins) until its
  // chips have been laid out. The run's pill drops under the palette when the canvas is less than
  // PILL_ROOM wider than the row (below PILL_MENU with the menu).
  const ROW_MIN = 680, PILL_ROOM = 200, PILL_MENU = 480;
  const MAX_MINUTES = 10080;
  const kindOf = (type) => (type === "join" ? JOIN : KINDS.find(([t]) => t === type) ?? KINDS[0]);
  // The icon and name in a card's head.
  const words = (type) => { const k = kindOf(type); return [k[2], tr(k[3])]; };
  const hasAgent = (type) => type === "ask" || type === "decide";
  // What a step's branch is called, beside its dot on the right; Wait and Post have none.
  function branchWord(type) {
    switch (type) {
      case "ask": return tr("If it fails");
      case "approve": return tr("If rejected");
      case "decide": return tr("If no");
      default: return null;
    }
  }
  function branchPortLabel(type) {
    switch (type) {
      case "ask": return tr("If it fails, go to another step");
      case "approve": return tr("If rejected, go to another step");
      default: return tr("If no, go to another step");
    }
  }

  // The draft and the spec. A Wait step keeps For and Until as typed, both, so switching back
  // finds what was there; the spec gets the one chosen.
  const pad = (n) => String(n).padStart(2, "0");
  const waitDraft = (w) => ({ until: w?.type === "until", minutes: w?.type === "minutes" ? String(w.minutes) : "30",
    time: w?.type === "until" ? `${pad(w.hour)}:${pad(w.minute)}` : "09:00" });
  // A saved step's fields in the draft, but for its id, place and links.
  const fromWire = (s) => ({ type: s.type, agent: s.agent ?? null, text: (s.type === "decide" ? s.question : s.text) || "", wait: s.type === "wait" ? waitDraft(s.wait) : null });
  // The id a saved step's branch leads to.
  const branchOfWire = (s) => (s.type === "approve" ? s.on_reject : s.type === "decide" ? s.on_no : s.type === "ask" ? s.on_fail : null);
  // A new step of a kind: an agent's first gets the channel's first agent; a Run at once two lines.
  const blank = (f, type) => ({ type, agent: hasAgent(type) ? channelOf(f.draft.channel)?.members?.[0] ?? null : null, text: "", wait: type === "wait" ? waitDraft(null) : null,
    ...(type === "split" ? { also: [null] } : {}) });
  const minutesOf = (w) => { const m = /^\s*(\d+)\s*$/.exec(w.minutes); return m ? Number(m[1]) : null; };
  // The spec's step from the draft's: `step` has its id, place and next (and a Run at once's
  // `also`, null for a line that leads nowhere), `to` the id its branch leads to. Throws what to
  // fix first, for step `number`; the core says the rest.
  function toWire(s, step, to, number) {
    const branch = (key) => (to != null ? { [key]: to } : {});
    if (s.type === "join") return { ...step, type: "join" };
    if (s.type === "split") {
      if (step.next === "end" || step.also.includes(null)) throw new Error(trf("A line from step {number} never reaches Wait for all.", { number }));
      return { ...step, type: "split" };
    }
    if (s.type === "approve") return { ...step, type: "approve", text: s.text, ...branch("on_reject") };
    if (s.type === "post") return { ...step, type: "post", text: s.text };
    if (s.type === "wait") {
      if (s.wait.until) {
        const time = C.parseTime(s.wait.time);
        if (!time) throw new Error(trf("Step {number} needs a time between 00:00 and 23:59.", { number }));
        return { ...step, type: "wait", wait: { type: "until", hour: time[0], minute: time[1] } };
      }
      const minutes = minutesOf(s.wait);
      if (minutes == null || minutes < 1 || minutes > MAX_MINUTES) throw new Error(trf("Step {number} can wait from 1 minute to 7 days.", { number }));
      return { ...step, type: "wait", wait: { type: "minutes", minutes } };
    }
    if (s.agent == null) throw new Error(trf("Choose the agent for step {number}.", { number }));
    if (s.type === "decide") return { ...step, type: "decide", agent: s.agent, question: s.text, ...branch("on_no") };
    return { ...step, type: "ask", agent: s.agent, text: s.text, ...branch("on_fail") };
  }

  // "Wait 30 minutes", "Wait until 09:00".
  function waitWords(w) {
    if (w.until) {
      const time = C.parseTime(w.time);
      return time ? trf("Wait until {time}", { time: `${pad(time[0])}:${pad(time[1])}` }) : tr("Wait");
    }
    const count = minutesOf(w);
    return count != null ? trn(count, "Wait {count} minute", "Wait {count} minutes", { count }) : tr("Wait");
  }
  // A step in a list: who does it, or its kind.
  function name(s) {
    switch (s.type) {
      case "approve": return tr("Your approval");
      case "wait": return tr("Wait");
      case "post": return tr("Post a message");
      default: return s.agent != null ? agentName(s.agent) : words(s.type)[1];
    }
  }
  // When a waiting run goes on: "09:12" today, "Thu 09:12" another day, as the desktop says it.
  function when(at) {
    const d = new Date(at), time = `${pad(d.getHours())}:${pad(d.getMinutes())}`;
    if (d.toDateString() === new Date().toDateString()) return time;
    const weekday = [tr("Sun"), tr("Mon"), tr("Tue"), tr("Wed"), tr("Thu"), tr("Fri"), tr("Sat")][d.getDay()];
    return trf("{weekday} {time}", { weekday, time });
  }
  const waitingWords = (r) => (r.resume_at ? trf("Waiting until {time}", { time: when(r.resume_at) }) : tr("Waiting"));

  // A card's who and what, under its head.
  function cardBody(f, s, ghost) {
    const first = s.text.split("\n").map((l) => l.trim()).find(Boolean);
    const tile = (glyph) => el("span", { class: "tile wf-face" }, icon(glyph, 12));
    const who = (face, words) => el("div", { class: "wf-card-who" }, face, el("span", {}, words));
    const what = (text, empty) => el("div", { class: `wf-card-what${text ? "" : " empty"}` }, text || empty);
    if (s.type === "wait") return [who(tile("clock"), waitWords(s.wait)), what(null, tr("Goes on by itself"))];
    if (s.type === "split") return [who(tile("git-fork"), C.X().linesWord(1 + s.also.length))];
    if (s.type === "join") return [what(tr("Goes on once every line has arrived."))];
    if (s.type === "post") {
      const channel = channelOf(f.draft.channel);
      return [who(tile("message-square"), channel ? `#${channel.name}` : tr("No channel yet")), what(first, tr("No message yet"))];
    }
    if (s.type === "approve") {
      const me = state.data.me;
      return [who(avatar("person", me.id, me.name, 20), tr("You")), what(first, tr("No instructions yet"))];
    }
    const face = s.agent != null ? agentFace(s.agent, 20) : tile("bot");
    // A step whose role (from a template or a file) has no agent yet says the role.
    const role = C.U().unfilled(f.draft, s);
    return [who(face, s.agent != null ? agentName(s.agent) : role ?? (ghost ? words(s.type)[1] : tr("No agent yet"))),
      what(first, s.type === "decide" ? tr("No question yet") : tr("No instructions yet"))];
  }

  // The panel's words for a kind: its title, its text field's label, rows, placeholder, help and
  // empty words (none for Wait), and what its two ways on are called, with their help.
  function panelWords(type, number) {
    const nextHelp = tr("The step after this one. You can also drag from the dot on its bottom edge.");
    const goesOn = [tr("Goes on to"), nextHelp];
    switch (type) {
      case "approve": return { title: trf("Step {number} · Wait for approval", { number }),
        text: [tr("What to check"), 4, tr("What to check before going on. For example: Read report.md. Publish it?"), null, tr("No instructions yet")],
        next: goesOn, branch: [tr("If rejected, go to"), tr("Where the workflow goes when you reject this step. You can also drag from the dot on its right edge.")] };
      case "decide": return { title: trf("Step {number} · Let an agent decide", { number }),
        text: [tr("Question"), 3, tr("A yes-or-no question. For example: Did every test pass?"), tr("The agent answers Yes or No first, then says why."), tr("No question yet")],
        next: [tr("If yes, go to"), tr("Where the workflow goes when the answer is yes. You can also drag from the dot on its bottom edge.")],
        branch: [tr("If no, go to"), tr("Where the workflow goes when the answer is no. You can also drag from the dot on its right edge.")] };
      case "wait": return { title: trf("Step {number} · Wait", { number }), text: null, next: goesOn, branch: null };
      case "split": return { title: trf("Step {number} · Run at once", { number }), text: null, next: null, branch: null };
      case "join": return { title: trf("Step {number} · Wait for all", { number }), text: null, next: goesOn, branch: null };
      case "post": return { title: trf("Step {number} · Post a message", { number }),
        text: [tr("Message"), 4, tr("What to post. For example: This week's notes are in notes.md."),
          tr("Posted in the channel as a note from the workflow. Mentioning an agent here doesn't start it: use Ask an agent for that."), tr("No message yet")],
        next: goesOn, branch: null };
      default: return { title: trf("Step {number} · Ask an agent", { number }),
        text: [tr("What to do"), 4, tr("What to do. For example: Write this week's report in report.md, from the git log."), null, tr("No instructions yet")],
        next: goesOn, branch: [tr("If it fails, go to"), tr("Where the workflow goes when this step doesn't finish. You can also drag from the dot on its right edge.")] };
    }
  }
  // A Wait step's fields: For or Until, then the minutes or the time, and its help.
  function waitControl(f, s) {
    const w = s.wait;
    const choice = (until, id, word) => el("button", { type: "button", id, "aria-pressed": String(w.until === until),
      onclick: () => { if (w.until !== until) { w.until = until; C.changed(f); } } }, word);
    let field;
    if (w.until) {
      field = el("input", { id: "step-wait-time", type: "time", placeholder: "09:00", "aria-label": tr("Time") });
      field.value = w.time;
      field.addEventListener("input", () => { w.time = field.value; C.changed(f, "typing"); });
    } else {
      field = el("input", { id: "step-wait-minutes", type: "number", min: 1, max: MAX_MINUTES, step: 1, inputmode: "numeric", "aria-label": tr("minutes") });
      field.value = w.minutes;
      field.addEventListener("input", () => { w.minutes = field.value; C.changed(f, "typing"); });
    }
    const control = el("div", { class: "wf-wait" },
      el("div", { class: "segmented", id: "step-wait", role: "group", "aria-label": tr("Wait") }, choice(false, "step-wait-0", tr("For")), choice(true, "step-wait-1", tr("Until"))),
      el("div", { class: "wf-wait-row" }, field, w.until ? null : el("span", { class: "note" }, tr("minutes"))));
    const help = w.until ? tr("24-hour, like 09:00. It goes on the next time the clock shows it, on the server.") : tr("From 1 to 10080 minutes (a week).");
    return [control, help];
  }

  // The palette: a chip per kind, pressed to add one after the last step or dragged where it goes,
  // and "Add a step", shown in their place on a narrow canvas, with them in a menu.
  function palette(f) {
    const chip = ([type, key, glyph, word]) => el("button", { type: "button", class: "wf-pill wf-add wf-kind", id: `palette-${key}`, "data-add": type,
      onclick: (e) => { if (e.detail === 0) C.addStep(f, type); } }, icon(glyph, 14), el("span", {}, tr(word)));
    f.addChip = el("button", { type: "button", class: "wf-pill wf-add wf-add-menu", id: "palette-add", "aria-haspopup": "menu",
      onclick: (e) => { e.stopPropagation(); if (menuOpen()) closeMessageMenu(); else openKinds(f, e.detail === 0); },
      onkeydown: (e) => { if (e.key === "ArrowDown") { e.preventDefault(); openKinds(f, true); } } },
    icon("plus", 14), el("span", {}, tr("Add a step")), icon("chevron-down", 12));
    return [...KINDS.map(chip), f.addChip];
  }
  const menuOpen = () => messageMenu?.id === "palette-add-menu";
  // The menu under "Add a step", from the keyboard with its first row focused. A row pressed adds
  // its step, as a chip does; a row dragged closes the menu and brings the step's ghost
  // (workflow_pointer.js). Arrows, Home and End move along it; Escape gives the focus back.
  function openKinds(f, focus) {
    const r = f.addChip.getBoundingClientRect();
    openMenu(KINDS.map(([type, , glyph, word]) => [glyph, tr(word), () => {
      C.addStep(f, type);
      f.world.querySelector(`[data-card="${f.selected?.card}"]`)?.focus({ preventScroll: true });
    }]), r.left, r.bottom + 4);
    const menu = messageMenu;
    menu.id = "palette-add-menu";
    menu.classList.add("wf-kinds");
    const rows = [...menu.querySelectorAll("button")];
    rows.forEach((row, k) => {
      const [type, key] = KINDS[k];
      row.id = `palette-add-${key}`;
      row.dataset.add = type;
      row.addEventListener("pointerdown", (e) => C.fromMenu(f, e, type, row));
    });
    menu.addEventListener("keydown", (e) => {
      const at = rows.indexOf(document.activeElement), last = rows.length - 1;
      const to = { ArrowDown: at < 0 ? 0 : at + 1, ArrowUp: at < 0 ? last : at - 1, Home: 0, End: last }[e.key];
      if (to !== undefined) {
        e.preventDefault();
        rows[(to + rows.length) % rows.length].focus();
      } else if (e.key === "Escape" || e.key === "Tab") {
        e.preventDefault();
        closeMessageMenu();
        f.addChip.focus();
      }
    });
    if (focus) rows[0].focus();
  }
  // Whether the row of kinds shows or folds into "Add a step", and where the run's pill goes, for a
  // canvas `width` wide.
  function fold(f, width) {
    if (!width) return;
    const row = rowWidth(f);
    const folded = width < row;
    f.palette.classList.toggle("folded", folded);
    f.canvas.classList.toggle("pill-low", width < (folded ? PILL_MENU : row + PILL_ROOM));
    if (folded !== f.folded && !folded && menuOpen()) closeMessageMenu();
    f.folded = folded;
  }

  // How wide the canvas must be for the row of chips (Select's too, on a touch screen) to fit on one
  // line, measured with the row shown, since words differ in each language: ROW_MIN while the
  // palette isn't laid out (hidden, or not on the page yet).
  function rowWidth(f) {
    const was = f.palette.classList.contains("folded");
    if (was) f.palette.classList.remove("folded");
    const chips = [...f.palette.querySelectorAll(":scope > .wf-pill:not(.wf-add-menu)")].map((c) => c.getBoundingClientRect().width).filter((w) => w > 0);
    const style = getComputedStyle(f.palette);
    if (was) f.palette.classList.add("folded");
    if (!chips.length) return ROW_MIN;
    const gap = parseFloat(style.columnGap) || 0, margin = parseFloat(style.left) || 0;
    return Math.ceil(chips.reduce((a, w) => a + w, 0) + gap * (chips.length - 1) + 2 * margin);
  }

  return { KINDS, words, hasAgent, branchWord, branchPortLabel, waitDraft, fromWire, branchOfWire, blank, toWire, waitWords, name, when, waitingWords,
    cardBody, panelWords, waitControl, palette, fold };
}
