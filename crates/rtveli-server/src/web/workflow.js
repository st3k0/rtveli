// The workflow canvas: a workflow's page, its steps as cards chained down from Start, as the
// desktop app draws them (crates/rtveli-app/src/app/workflow_canvas.rs, ui/workflow_canvas.rs).
// Each workflow's editor keeps its draft and one DOM root in state.flows (by id, or "new") across
// refreshes and pages, so a refresh never interrupts a drag and leaving never loses an edit.
// workflow_panel.js draws the page around the canvas, workflow_runs.js the runs shown on it,
// workflow_pointer.js takes its presses, drags and wheel, workflow_undo.js keeps each draft's
// undo history, workflow_select.js acts on several steps at once, workflow_kinds.js knows what
// differs between the kinds of step, workflow_split.js runs steps at once, and workflow_tools.js
// holds the chooser a new workflow starts with, Export, and Run from this step.
// All use app.js's helpers (el, icon, tr…) only inside functions, so the files load in any order.
"use strict";

const flowCanvas = (() => {
  // Canvas points at 100% zoom: the desktop's numbers.
  const STEP_W = 240, STEP_H = 96, START_W = 240, START_H = 64, GRID = 16;
  // The first step's distance below Start's top, and each next step's below the one before.
  const FIRST_Y = 112, PITCH = 144;
  const MIN_ZOOM = 0.25, MAX_ZOOM = 2, ZOOM_STEP = 1.25, FIT_MIN = 0.75, FIT_MARGIN = 48, FIT_TOP = 80;
  // How near a port or a line a drop counts as on it.
  const NEAR = 16;
  // Where a line stops above the in-port: the port's radius and the arrow's length.
  const ARROW_GAP = 13, PORT = 10, ARROW = [8, 7];
  // Branches leave a step's right edge this far down, beside a chip, and run in a lane to its right.
  const BRANCH_Y = 48, CHIP_GAP = 14, CHIP_H = 20, LANE_GAP = 40, LANE_STEP = 12, CORNER = 16, BRANCH_COLUMN = 352;
  // A decision's Yes sits on its main line, its top this far below the dot.
  const YES_Y = 14;
  const DOTS = 32;
  // Arrow keys move a card a grid step, or four with Shift.
  const NUDGE = 16, SHOVE = 64;
  const START = -1;
  const DAYS = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];

  // The draft's geometry. A node is START or a step's index in draft.steps.
  const place = (d, n) => (n === START ? d.startAt : d.steps[n]?.at ?? d.startAt);
  const size = (n) => (n === START ? [START_W, START_H] : [STEP_W, STEP_H]);
  function setPlace(d, n, at) { if (n === START) d.startAt = at; else if (d.steps[n]) d.steps[n].at = at; }
  // A node's lines out: its `next`; a Run at once's 2–4 lines (`next`, then `also`) leave from
  // dots spread along its bottom edge.
  const outs = (d, n) => (n === START ? [d.first] : [d.steps[n]?.next ?? null, ...(d.steps[n]?.also ?? [])]);
  const outOf = (d, n, k = 0) => outs(d, n)[k] ?? null;
  function setOut(d, n, k, to) { if (k) d.steps[n].also[k - 1] = to; else setNext(d, n, to); }
  const outPort = (d, n, k = 0) => { const p = place(d, n), [w, h] = size(n); return [p.x + w * (k + 1) / (outs(d, n).length + 1), p.y + h]; };
  const inPort = (d, i) => { const p = place(d, i); return [p.x + STEP_W / 2, p.y]; };
  const branchPort = (d, i) => { const p = place(d, i); return [p.x + STEP_W, p.y + BRANCH_Y]; };
  const nextOf = (d, n) => (n === START ? d.first : d.steps[n]?.next ?? null);
  function setNext(d, n, to) { if (n === START) d.first = to; else if (d.steps[n]) d.steps[n].next = to; }
  const branchOf = (d, i) => { const b = d.steps[i]?.branch; return b != null && b < d.steps.length ? b : null; };
  function setBranch(d, from, to) { if (d.steps[from]) d.steps[from].branch = to != null && to !== from && to < d.steps.length ? to : null; }
  const snap = (v) => Math.round(v / GRID) * GRID;
  // The selection is one card ({card}), several ({cards}, two or more, in order), a line or a branch.
  const cardsOf = (sel) => (sel?.cards ? sel.cards : sel?.card != null ? [sel.card] : []);
  const pick = (nodes) => { const u = [...new Set(nodes)].sort((a, b) => a - b); return !u.length ? null : u.length === 1 ? { card: u[0] } : { cards: u }; };
  const near = (a, b, within) => Math.hypot(a[0] - b[0], a[1] - b[1]) <= within;

  // The steps reached from Start along `next`, in the order they run.
  function chain(d) {
    const out = [];
    for (let at = d.first; at != null && at < d.steps.length && !out.includes(at); at = d.steps[at].next) out.push(at);
    return out;
  }
  // Every step something reaches, in the order the core numbers and saves them
  // (WorkflowSpec::numbered): the chain, a Run at once's lines (each with its branches) before its
  // Wait for all, then each step only a branch reaches, followed the same way.
  function order(d) {
    const out = [];
    const follow = (at, until) => {
      while (at != null && at < d.steps.length && at !== until && !out.includes(at)) {
        out.push(at);
        if (d.steps[at].type !== "split") { at = d.steps[at].next; continue; }
        const join = X().joinOf(d, at);
        for (const start of outs(d, at)) block(start, join);
        at = join;
      }
    };
    const block = (from, until) => { const begin = out.length; follow(from, until); for (let k = begin; k < out.length; k++) follow(branchOf(d, out[k]), until); };
    block(d.first, null);
    return out;
  }
  // Each line as [from, to, which of `from`'s lines out].
  function lines(d) {
    const out = [];
    for (const n of [START, ...d.steps.keys()]) outs(d, n).forEach((to, k) => { if (to != null && to < d.steps.length) out.push([n, to, k]); });
    return out;
  }
  const branches = (d) => d.steps.map((_, i) => [i, branchOf(d, i)]).filter(([, to]) => to != null);
  const reached = (d, i) => lines(d).some(([, to]) => to === i) || branches(d).some(([, to]) => to === i);
  // Whether a line from `from` to `to` would close a loop of `next` links, which would never end.
  function wouldLoop(d, from, to) {
    for (let at = to, seen = new Set(); at != null && !seen.has(at); at = d.steps[at]?.next ?? null) if (at === from) return true; else seen.add(at);
    return false;
  }
  const canConnect = (d, from, to) => from !== to && to < d.steps.length && !wouldLoop(d, from, to);

  // Take steps away: the cards before each go on to the one after; branches to it stop instead.
  // A Run at once goes with its Wait for all, and the other way round.
  function removeSteps(d, nodes) {
    const ids = new Set(nodes.flatMap((n) => [n, X().partner(d, n)]).filter((n) => n != null && n >= 0 && d.steps[n]).map((n) => d.steps[n].id));
    for (const id of ids) removeOne(d, d.steps.findIndex((s) => s.id === id));
  }
  const removeStep = (d, n) => removeSteps(d, [n]);
  function removeOne(d, index) {
    const next = d.steps[index].next === index ? null : d.steps[index].next;
    if (d.first === index) d.first = next;
    for (const s of d.steps) {
      if (s.next === index) s.next = next;
      if (s.branch === index) s.branch = null;
      if (s.also) s.also = s.also.map((a) => (a === index ? next : a));
    }
    d.steps.splice(index, 1);
    const shift = (n) => (n == null || n === index ? null : n > index ? n - 1 : n);
    d.first = shift(d.first);
    for (const s of d.steps) { s.next = shift(s.next); s.branch = shift(s.branch); if (s.also) s.also = s.also.map(shift); }
  }
  const last = (d) => { const c = chain(d); return c.length ? c[c.length - 1] : START; };
  // Where a step goes after `n`: a gap below it, centred under it.
  const after = (d, n) => (n === START ? { x: d.startAt.x + (START_W - STEP_W) / 2, y: d.startAt.y + FIRST_Y }
    : { x: d.steps[n].at.x, y: d.steps[n].at.y + PITCH });

  // Cards with no position go below the card before them; one only a branch reaches goes in a
  // second column level with the step that branches to it. Start goes above the first step.
  function layOut(d, placed) {
    const numbered = order(d);
    const all = [...numbered, ...d.steps.map((_, i) => i).filter((i) => !numbered.includes(i))];
    const onChain = new Set(chain(d));
    const done = d.steps.map((_, i) => Boolean(placed[i]));
    all.forEach((i, k) => {
      if (done[i]) return;
      const earlier = all.slice(0, k);
      const byBranch = earlier.find((p) => done[p] && d.steps[p].branch === i);
      const byNext = earlier.find((p) => done[p] && (d.steps[p].next === i || d.steps[p].also?.includes(i)));
      const before = k > 0 && done[all[k - 1]] ? all[k - 1] : undefined;
      let at;
      if (!onChain.has(i) && byNext !== undefined) at = { ...after(d, byNext), x: d.steps[byNext].at.x + BRANCH_COLUMN * (d.steps[byNext].also?.indexOf(i) + 1 || 0) };
      else if (!onChain.has(i) && byBranch !== undefined) at = { x: d.steps[byBranch].at.x + BRANCH_COLUMN, y: d.steps[byBranch].at.y };
      else at = before !== undefined ? after(d, before) : { x: 0, y: FIRST_Y + PITCH * k };
      if (!onChain.has(i)) {
        const taken = (a) => d.steps.some((s, j) => done[j] && Math.abs(s.at.x - a.x) < STEP_W && Math.abs(s.at.y - a.y) < STEP_H);
        while (taken(at)) at = { x: at.x, y: at.y + PITCH };
      }
      d.steps[i].at = at;
      done[i] = true;
    });
    const centred = (STEP_W - START_W) / 2;
    const first = d.first != null ? d.steps[d.first] : null;
    d.startAt = first ? { x: first.at.x + centred, y: first.at.y - FIRST_Y } : { x: centred, y: 0 };
  }

  // Lines: a curve from an out-port down to an in-port, looping out when the in-port is above.
  function curveControls(a, b) {
    const dd = b[1] < a[1] + 40 ? 80 : Math.max(Math.abs(b[1] - a[1]) / 2, 40);
    return [[a[0], a[1] + dd], [b[0], b[1] - dd]];
  }
  function curve(a, b) {
    const [c1, c2] = curveControls(a, b);
    return Array.from({ length: 33 }, (_, i) => {
      const t = i / 32, u = 1 - t, w = [u * u * u, 3 * u * u * t, 3 * u * t * t, t * t * t];
      return [0, 1].map((k) => w[0] * a[k] + w[1] * c1[k] + w[2] * c2[k] + w[3] * b[k]);
    });
  }
  // About how wide the branch's chip is, as the desktop reckons it, so lanes fall in the same place.
  const chipWidth = (type) => (K().branchWord(type) ?? "").length * 6 + 12;
  // The polyline through `corners`, each inner corner rounded by a quadratic curve.
  function rounded(corners) {
    const out = [corners[0]];
    for (let k = 1; k + 1 < corners.length; k++) {
      const [a, c, b] = [corners[k - 1], corners[k], corners[k + 1]];
      const da = Math.hypot(a[0] - c[0], a[1] - c[1]), db = Math.hypot(b[0] - c[0], b[1] - c[1]);
      const r = Math.min(CORNER, da / 2, db / 2);
      if (r <= 0.5) { out.push(c); continue; }
      const p0 = [c[0] + (a[0] - c[0]) * r / da, c[1] + (a[1] - c[1]) * r / da];
      const p2 = [c[0] + (b[0] - c[0]) * r / db, c[1] + (b[1] - c[1]) * r / db];
      for (let i = 0; i <= 8; i++) {
        const t = i / 8, u = 1 - t;
        out.push([0, 1].map((j) => u * u * p0[j] + 2 * u * t * c[j] + t * t * p2[j]));
      }
    }
    out.push(corners[corners.length - 1]);
    return out;
  }
  function halfway(points) {
    const len = (a, b) => Math.hypot(b[0] - a[0], b[1] - a[1]);
    let left = points.slice(1).reduce((sum, p, i) => sum + len(points[i], p), 0) / 2;
    for (let i = 1; i < points.length; i++) {
      const l = len(points[i - 1], points[i]);
      if (l >= left && l > 0) return [0, 1].map((k) => points[i - 1][k] + (points[i][k] - points[i - 1][k]) * left / l);
      left -= l;
    }
    return points[0];
  }
  function nearCurve(points, p, within) {
    for (let i = 1; i < points.length; i++) {
      const a = points[i - 1], vx = points[i][0] - a[0], vy = points[i][1] - a[1], len = vx * vx + vy * vy;
      const t = len > 0 ? Math.min(1, Math.max(0, ((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / len)) : 0;
      if (near(p, [a[0] + t * vx, a[1] + t * vy], within)) return true;
    }
    return false;
  }
  // Each branch's path: right to a lane clear of the cards beside it, along it, then in over the
  // step it reaches, so a loop never cuts through a card. Later branches sharing a lane sit right.
  function branchRoutes(d) {
    const ord = order(d);
    const rank = (i) => { const r = ord.indexOf(i); return r < 0 ? ord.length + i : r; };
    const nodes = [START, ...d.steps.map((_, i) => i)];
    const lanes = [];
    return branches(d).sort((a, b) => rank(a[0]) - rank(b[0])).map(([from, to]) => {
      const [x1, y1] = branchPort(d, from), [x2, y2] = inPort(d, to);
      const top = Math.min(y1, y2 - LANE_GAP), bottom = Math.max(y1, y2);
      const right = nodes.filter((n) => place(d, n).y <= bottom && place(d, n).y + size(n)[1] >= top)
        .reduce((r, n) => Math.max(r, place(d, n).x + size(n)[0]), x1);
      let lane = Math.max(x1 + chipWidth(d.steps[from].type) + LANE_GAP, right + LANE_GAP);
      for (let l; (l = lanes.find(([x, t, b]) => Math.abs(x - lane) < LANE_STEP && t <= bottom && b >= top));) lane = l[0] + LANE_STEP;
      lanes.push([lane, top, bottom]);
      return [from, to, rounded([[x1, y1], [lane, y1], [lane, y2 - LANE_GAP], [x2, y2 - LANE_GAP], [x2, y2 - ARROW_GAP]])];
    });
  }
  // The line near p, as its node and which of its lines out (`port`).
  const lineNear = (d, p, within) => { const l = lines(d).find(([from, to, k]) => nearCurve(curve(outPort(d, from, k), inPort(d, to)), p, within)); return l && { from: l[0], port: l[2] }; };
  function linkNear(d, p, within) {
    const line = lineNear(d, p, within);
    if (line) return line.port ? { line: line.from, port: line.port } : { line: line.from };
    const b = branchRoutes(d).find(([, , pts]) => nearCurve(pts, p, within));
    return b ? { branch: b[0] } : null;
  }
  // The step at p, looking from the card drawn on top down (draw's order, reversed), since a copy
  // lies over its original.
  const stepAt = (d, p) => {
    const ord = order(d), top = [...ord, ...d.steps.map((_, i) => i).filter((i) => !ord.includes(i))].reverse();
    const hit = (k) => { const s = d.steps[k]; return near(inPort(d, k), p, NEAR) || (p[0] >= s.at.x && p[0] <= s.at.x + STEP_W && p[1] >= s.at.y && p[1] <= s.at.y + STEP_H); };
    return top.find(hit) ?? null;
  };
  function bounds(d) {
    const b = [Infinity, Infinity, -Infinity, -Infinity];
    const grow = (p, [w, h]) => { b[0] = Math.min(b[0], p.x); b[1] = Math.min(b[1], p.y); b[2] = Math.max(b[2], p.x + w); b[3] = Math.max(b[3], p.y + h); };
    grow(d.startAt, size(START));
    d.steps.forEach((s) => grow(s.at, size(0)));
    if (!d.steps.length) grow(after(d, START), size(0));
    // The branches' lane to the right, and their chips.
    for (const [, , pts] of branchRoutes(d)) for (const p of pts) grow({ x: p[0], y: p[1] }, [0, 0]);
    return b;
  }

  // The schedule as the desktop describes it (Schedule::describe), each day a whole word to
  // translate. (The words are made here, not above: tr comes from app.js, which loads after.)
  function describe(days, time) {
    const sorted = DAYS.filter((x) => days.includes(x));
    if (!sorted.length || sorted.length === 7) return trf("Every day at {time}", { time });
    if (sorted.length === 1) {
      const every = { monday: mark("Mondays at {time}"), tuesday: mark("Tuesdays at {time}"), wednesday: mark("Wednesdays at {time}"),
        thursday: mark("Thursdays at {time}"), friday: mark("Fridays at {time}"), saturday: mark("Saturdays at {time}"), sunday: mark("Sundays at {time}") };
      return trf(every[sorted[0]], { time });
    }
    if (sorted.join() === DAYS.slice(0, 5).join()) return trf("Weekdays at {time}", { time });
    const short = { monday: tr("Mon"), tuesday: tr("Tue"), wednesday: tr("Wed"), thursday: tr("Thu"), friday: tr("Fri"), saturday: tr("Sat"), sunday: tr("Sun") };
    return trf("{days} at {time}", { days: sorted.map((x) => short[x]).join(", "), time });
  }
  const parseTime = (text) => {
    const m = /^\s*(\d{1,2}):(\d{2})\s*$/.exec(text);
    return m && +m[1] < 24 && +m[2] < 60 ? [+m[1], +m[2]] : null;
  };
  const pad = (n) => String(n).padStart(2, "0");
  // A saved workflow's schedule in the reader's words, built here rather than taken from the
  // server's English `schedule_text`; null when it runs only by hand.
  const scheduleWords = (sch) => (sch ? describe(sch.days, `${pad(sch.hour)}:${pad(sch.minute)}`) : null);
  // What starts a saved workflow besides Run now: its `trigger`, or the `schedule` an older server
  // sends; null for by hand.
  const triggerOf = (w) => w?.trigger ?? (w?.schedule ? { type: "schedule", ...w.schedule } : null);

  // The draft, from a saved workflow or for a new one.
  function draftOf(w) {
    const index = (id) => { const i = w.steps.findIndex((s) => s.id === id); return i < 0 ? null : i; };
    const steps = w.steps.map((s, i) => ({
      id: s.id, serial: i, at: s.at ? { x: s.at.x, y: s.at.y } : { x: 0, y: 0 }, ...K().fromWire(s),
      next: s.next == null ? (i + 1 < w.steps.length ? i + 1 : null) : s.next === "end" ? null : index(s.next),
      branch: index(K().branchOfWire(s)), ...(s.type === "split" ? { also: (s.also ?? []).map(index) } : {}),
    }));
    const t = triggerOf(w), sch = t?.type === "schedule" ? t : null, gh = t?.type === "github" ? t : null;
    const d = { name: w.name, channel: w.channel, when: !t ? "hand" : ["schedule", "github", "webhook"].includes(t.type) ? t.type : "unknown", days: sch ? [...sch.days] : ["monday"],
      time: sch ? `${pad(sch.hour)}:${pad(sch.minute)}` : "09:00", repo: gh?.repo ?? "", event: gh?.event ?? "issue_opened", label: gh?.label ?? "",
      paused: !w.enabled, steps, first: steps.length ? 0 : null, startAt: { x: 0, y: 0 } };
    layOut(d, w.steps.map((s) => Boolean(s.at)));
    if (w.start_at) d.startAt = { x: w.start_at.x, y: w.start_at.y };
    return d;
  }
  function draftNew() {
    const open = channelOf(state.channel);
    const d = { name: "", channel: open?.kind === "group" ? open.id : null, when: "hand", days: ["monday"], time: "09:00", repo: "", event: "issue_opened", label: "",
      paused: false, steps: [], first: null, startAt: { x: 0, y: 0 } };
    layOut(d, []);
    return d;
  }
  // Every field in one line, to tell whether the draft changed since it was loaded or saved.
  const print = (d) => JSON.stringify([d.name, d.channel, d.when, d.days, d.time, d.repo, d.event, d.label, d.paused,
    d.steps.map((s) => [s.type, s.agent, s.text, s.wait, s.at, s.next, s.branch, s.also]), d.first, d.startAt]);
  const sourceKey = (w) => JSON.stringify([w.name, w.channel, triggerOf(w), w.steps, w.enabled, w.start_at]);
  const dirty = (f = state.flow) => Boolean(f?.draft) && print(f.draft) !== f.base;
  const stepName = (s) => K().name(s);

  // The camera: canvas point p shows at p * z + (x, y) in the canvas.
  const world = (f, q) => [(q[0] - f.cam.x) / f.cam.z, (q[1] - f.cam.y) / f.cam.z];
  function setCam(f, x, y, z) {
    Object.assign(f.cam, { x, y, z: Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, z)) });
    applyCamera(f);
  }
  function zoomAbout(f, q, factor) {
    const p = world(f, q), z = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, f.cam.z * factor));
    setCam(f, q[0] - p[0] * z, q[1] - p[1] * z, z);
    f.cam.moved = true;
  }
  const zoomBy = (f, factor) => zoomAbout(f, [f.size[0] / 2, f.size[1] / 2], factor);
  // Frame the cards and the branches' lane: centred across, their top below the palette, never
  // above 100%. The whole width always fits; a tall workflow stops shrinking at 75%.
  function fit(f) {
    const [w, h] = f.size;
    if (w <= 0 || h <= 0) return;
    const [x0, y0, x1, y1] = bounds(f.draft);
    const across = (w - 2 * FIT_MARGIN) / (x1 - x0), down = (h - FIT_TOP - FIT_MARGIN) / (y1 - y0);
    const z = Math.max(MIN_ZOOM, Math.min(1, across, Math.max(FIT_MIN, down)));
    setCam(f, w / 2 - (x0 + x1) / 2 * z, FIT_TOP - y0 * z, z);
    f.cam.moved = false;
  }
  function applyCamera(f) {
    const { x, y, z } = f.cam;
    f.world.style.transform = `translate(${x}px, ${y}px) scale(${z})`;
    const step = (z < 0.6 ? 2 * DOTS : DOTS) * z;
    f.canvas.style.setProperty("--dot-step", `${step}px`);
    f.canvas.style.setProperty("--dot-r", `${0.75 * z}px`);
    f.canvas.style.backgroundPosition = `${x - step / 2}px ${y - step / 2}px`;
    f.zoomAmount.textContent = `${Math.round(z * 100)}%`;
    R().drawPill(f);
  }

  // Loading, and keeping each workflow's editor while other pages show.
  function create(id) {
    const f = { id, draft: null, base: "", source: null, stale: false, saving: false, pending: false, error: null, confirmDelete: false,
      cam: { x: 0, y: 0, z: 1, moved: false }, size: [0, 0], selected: null, hover: null, drag: null, pointers: new Map(), pinch: null,
      lastId: 0, loaded: new Set(), mine: false, nextSerial: 0, narrow: false, sheet: false, panelHidden: false, panelOpen: false, frame: 0, panelFor: undefined, quiet: false, back: null,
      pastRun: null, overlay: "", pillKey: null, folded: false, status: null, importError: null, starterKey: null };
    build(f);
    return f;
  }
  // `history`: what happens to the draft's undo history (workflow_undo.js's `loaded`).
  function load(f, w, keep, history = "clear") {
    const picked = cardsOf(f.selected).filter((n) => n >= 0).map((n) => f.draft?.steps[n]?.id);
    // Start stays selected, so its panel stays open over a save.
    const start = cardsOf(f.selected).includes(START) ? [START] : [];
    f.draft = w ? draftOf(w) : draftNew();
    f.base = print(f.draft);
    Object.assign(f, { source: w ? sourceKey(w) : null, stale: false, mine: false, error: null, status: null, drag: null, hover: null });
    f.loaded = new Set(w ? w.steps.map((s) => s.id) : []);
    f.lastId = Math.max(f.lastId, ...f.draft.steps.map((s) => s.id));
    raiseSerial(f);
    const again = picked.map((id) => f.draft.steps.findIndex((s) => s.id === id)).filter((i) => i >= 0);
    f.selected = keep ? pick([...start, ...again]) : null;
    if (!keep) { f.cam.moved = false; f.panelOpen = !w; }
    if (!f.cam.moved) fit(f);
    f.panelFor = undefined;
    H().loaded(f, history);
    draw(f);
    H().drawPill(f);
    const p = P();
    p.drawPanel(f);
    p.showPanel(f);
    p.drawFoot(f);
    p.drawHead(f);
    guard();
  }
  const live = (f) => state.flow === f && f.root.isConnected;
  // Leaving a workflow (for another, or another page) ends select mode and lets a past run picked on
  // it go, as the desktop does: coming back shows the run going on now.
  function leave() {
    const f = state.flow;
    if (f?.picking) S().mode(f, false);
    // A webhook address is shown only while its workflow stays open.
    if (f) f.hook = null;
    if (!f?.pastRun) return;
    f.pastRun = null;
    R().drawPill(f);
  }
  // Let go of an editor: its workflow was saved under a new id, deleted, or its draft dropped.
  function forget(f) {
    for (const [key, g] of Object.entries(state.flows ?? {})) if (g === f) delete state.flows[key];
    if (state.flow === f) state.flow = null;
    guard();
  }

  function show(data) {
    const id = state.workflow ?? null;
    const w = id != null ? data.workflows.find((x) => x.id === id) : null;
    state.flows ??= {};
    if (id != null && !w) {
      if (state.flows[id]) forget(state.flows[id]);
      state.page = null;
      render();
      return;
    }
    let f = state.flows[id ?? "new"];
    if (state.flow !== f) leave();
    if (!f) {
      f = state.flows[id ?? "new"] = state.flow = create(id);
      load(f, w, false);
    } else {
      state.flow = f;
      // New steps take ids above any the server has used, even while a draft holds its own.
      if (w) f.lastId = Math.max(f.lastId, ...w.steps.map((s) => s.id));
      if (w && sourceKey(w) !== f.source) {
        // Someone changed it: take it in, unless that would drop a drag or an edit. Our own save
        // coming back keeps what was typed while it went.
        if (f.drag || f.saving) f.pending = true;
        else if (f.mine && dirty(f)) Object.assign(f, { source: sourceKey(w), loaded: new Set(w.steps.map((s) => s.id)), mine: false });
        else if (dirty(f)) f.stale = true;
        else load(f, w, true, f.mine ? "keep" : "clear");
      }
    }
    if (w) {
      if (state.runs?.workflow !== w.id) state.runs = { workflow: w.id, list: null, seen: null, error: null };
      if (state.runs.seen !== runKey(w)) loadRuns(w);
    }
    if (f.overlay !== R().overlayKey(f) || f.startKey !== T().cardKey(f)) draw(f);
    f.palette.hidden = !isOwner();
    H().drawPill(f);
    const fresh = f.root.parentNode !== $("page");
    if (fresh) $("page").replaceChildren(f.root);
    const p = P();
    p.drawHead(f);
    p.drawFoot(f);
    p.drawRuns(f);
    // A new workflow starts at the chooser's first card, or at its name once begun.
    if (fresh && U().starting(f)) f.starter.querySelector(".wf-template")?.focus({ preventScroll: true });
    else if (fresh && f.id == null && !f.draft.name) $("workflow-name")?.focus({ preventScroll: true });
  }
  // A server change that waited for a drag or a save to end.
  function catchUp(f) {
    if (!f.pending) return;
    f.pending = false;
    if (state.data && live(f)) show(state.data);
  }
  const saved = (f) => (f.id != null ? state.data.workflows.find((x) => x.id === f.id) : null);

  function build(f) {
    f.head = el("header", { class: "wf-head" });
    f.world = el("div", { class: "wf-world" });
    f.zoomAmount = el("span", { class: "wf-zoom-amount", id: "workflow-zoom-amount" });
    f.palette = el("div", { class: "wf-palette", id: "workflow-palette" }, ...K().palette(f), ...S().chip(f));
    const zoomButton = (id, label, shown, onclick) => el("button", { type: "button", id, title: label, "aria-label": label, onclick }, shown);
    f.zoom = el("div", { class: "wf-pill wf-zoom", id: "workflow-zoom" },
      zoomButton("workflow-zoom-out", tr("Zoom out"), "−", () => zoomBy(f, 1 / ZOOM_STEP)), f.zoomAmount,
      zoomButton("workflow-zoom-in", tr("Zoom in"), "+", () => zoomBy(f, ZOOM_STEP)),
      zoomButton("workflow-fit", tr("Fit"), tr("Fit"), () => fit(f)));
    f.runPill = el("div", { class: "wf-pill wf-run-pill", id: "workflow-run-shown", hidden: true });
    f.panel = el("aside", { class: "wf-panel", id: "workflow-panel" });
    // Tab goes through the palette, then the cards in order, then the zoom, Undo and Redo.
    f.box = el("div", { class: "wf-box", id: "workflow-box", hidden: true });
    // A new workflow's chooser, over the canvas until a card is picked (workflow_tools.js).
    f.starter = el("div", { class: "wf-starter", id: "workflow-starter", hidden: true });
    // Its presses, wheel and touches are its own, not the canvas's pans and drags.
    for (const kind of ["pointerdown", "pointermove", "pointerup", "wheel"]) f.starter.addEventListener(kind, (e) => e.stopPropagation());
    f.canvas = el("div", { class: "wf-canvas", id: "workflow-canvas", tabindex: "-1" }, f.palette, f.world, f.box,
      el("div", { class: "wf-corner" }, f.zoom, H().build(f)), f.runPill, f.starter);
    f.foot = el("footer", { class: "wf-foot" });
    f.root = el("div", { class: "wf" }, f.head, el("div", { class: "wf-body" }, f.canvas, f.panel), f.foot);
    f.canvas.addEventListener("pointerdown", (e) => G().down(f, e));
    f.canvas.addEventListener("pointermove", (e) => G().move(f, e));
    f.canvas.addEventListener("pointerup", (e) => G().up(f, e));
    f.canvas.addEventListener("pointercancel", (e) => G().lost(f, e));
    // The capture goes after every pointerup too, by which time its drag has ended.
    f.canvas.addEventListener("lostpointercapture", (e) => G().lost(f, e));
    f.canvas.addEventListener("pointerleave", () => { if (!f.drag && f.hover) { f.hover = null; draw(f); } });
    f.canvas.addEventListener("wheel", (e) => G().wheel(f, e), { passive: false });
    // Tabbing onto a card selects it, as a click does; the panel opens for it on Enter. Its run's
    // buttons and note don't.
    f.world.addEventListener("focusin", (e) => {
      const card = e.target.closest("[data-card]");
      if (f.quiet || !card || card !== e.target) return;
      const n = Number(card.dataset.card);
      if (f.selected?.card !== n) select(f, { card: n }, false);
    });
    const watch = new ResizeObserver(() => resized(f));
    watch.observe(f.root);
    watch.observe(f.canvas);
    // The row's chips change width when a font arrives late, the language changes, or Select shows
    // with the first touch: whether the row fits is measured again then. On the next frame, since
    // folding resizes the chips this observer is reporting.
    const chips = new ResizeObserver(() => requestAnimationFrame(() => K().fold(f, f.size[0])));
    for (const chip of f.palette.querySelectorAll(":scope > .wf-pill:not(.wf-add-menu)")) chips.observe(chip);
    // Folded, the chips are hidden and report nothing; a font that arrives then is caught here.
    document.fonts?.addEventListener("loadingdone", () => { if (f.root.isConnected) K().fold(f, f.size[0]); });
  }
  function resized(f) {
    if (!f.root.isConnected) return;
    P().layout(f);
    const r = f.canvas.getBoundingClientRect();
    if (!r.width || !r.height) return;
    f.size = [r.width, r.height];
    K().fold(f, r.width);
    if (!f.cam.moved) fit(f);
    else applyCamera(f);
  }

  // After an edit: its undo step (`key` names edits that go on as one), then the cards, the panel,
  // the footer's Cancel and Save, and the header's name.
  function changed(f, key = null) {
    f.error = null;
    f.status = null;
    H().note(f, key);
    H().drawPill(f);
    draw(f);
    const p = P();
    p.drawPanel(f);
    p.drawFoot(f);
    p.drawHead(f);
    guard();
  }
  // Selecting a step, or several cards, shows them in the panel, which a narrow page opens for
  // them unless `open` is false.
  function select(f, selected, open = true) {
    if (JSON.stringify(selected) !== JSON.stringify(f.selected)) H().split(f);
    f.selected = selected;
    if (open && (selected?.card != null || selected?.cards) && f.narrow) { f.panelOpen = true; P().showPanel(f); }
    P().drawPanel(f);
    draw(f);
  }
  const newStep = (f, type, at) => ({ at, ...K().blank(f, type) });
  // Before a save: the steps new in this draft take ids above any the server or this editor has
  // seen, so they never clash with steps someone else added meanwhile. Links are by place in the
  // draft, so `next`, `on_reject` and `on_fail` follow them into the spec.
  function renumber(f) {
    const w = saved(f), fresh = f.draft.steps.filter((s) => !f.loaded.has(s.id));
    if (!w || !fresh.length) return;
    let top = Math.max(f.lastId, ...w.steps.map((s) => s.id));
    const ids = new Map(fresh.map((s) => [s.id, ++top]));
    for (const s of fresh) s.id = ids.get(s.id);
    f.lastId = top;
    H().renamed(f, ids);
  }
  // Cards are told apart on the page by their serial, which never goes down, so a step added after
  // a load or an undo never takes one a card in the draft already has.
  function raiseSerial(f) {
    f.nextSerial = Math.max(f.nextSerial, ...f.draft.steps.map((s) => s.serial + 1));
  }
  // Add a step on `into`'s line out `port`, with an id above any seen, so a branch can lead to it
  // before it's saved and it never takes the id of a removed step a run may still be on.
  function add(f, step, into, port = 0) {
    if (step.type === "split") return X().addSplit(f, step, into, port);
    const d = f.draft, i = d.steps.length;
    f.lastId = Math.max(f.lastId, ...d.steps.map((s) => s.id)) + 1;
    d.steps.push({ ...step, id: f.lastId, serial: f.nextSerial++, next: outOf(d, into, port), branch: null });
    setOut(d, into, port, i);
    select(f, { card: i });
    changed(f);
  }
  function addStep(f, type) {
    const into = last(f.draft);
    add(f, newStep(f, type, after(f.draft, into)), into);
  }
  function removeSelected(f) {
    const s = f.selected, d = f.draft;
    if (s?.line != null) setOut(d, s.line, s.port ?? 0, null);
    else if (s?.branch != null) setBranch(d, s.branch, null);
    else if (cardsOf(s).some((n) => n >= 0)) removeSteps(d, cardsOf(s).filter((n) => n >= 0));
    else return false;
    select(f, null);
    changed(f);
    return true;
  }

  // Drawing: the world holds the lines, the cards with their ports, and what's being dragged.
  const drawSoon = (f) => { f.frame ||= requestAnimationFrame(() => draw(f)); };
  function draw(f) {
    if (f.frame) cancelAnimationFrame(f.frame);
    f.frame = 0;
    const d = f.draft, g = f.drag, ord = order(d), owner = isOwner();
    f.root.classList.toggle("readonly", !owner);
    f.overlay = R().overlayKey(f);
    f.startKey = T().cardKey(f);
    const shown = R().shownOn(f);
    f.path = R().pathMarks(f, R().runShown(f));
    const parts = [linesLayer(f, ord)];
    if (!d.steps.length) {
      const at = after(d, START);
      parts.push(el("div", { class: "wf-slot", id: "workflow-slot", style: `left:${at.x}px;top:${at.y}px;width:${STEP_W}px;height:${STEP_H}px` }, tr("Drag a step here, or press one above.")));
    }
    const nodes = [START, ...ord, ...d.steps.map((_, i) => i).filter((i) => !ord.includes(i))];
    for (const n of nodes) parts.push(cardEl(f, n, ord, owner, shown.get(n) ?? null));
    const s = f.selected, to = s?.line != null ? outOf(d, s.line, s.port) : null;
    const middle = !owner ? null : to != null ? curve(outPort(d, s.line, s.port), inPort(d, to))[16]
      : s?.branch != null ? branchRoutes(d).filter(([from]) => from === s.branch).map(([, , pts]) => halfway(pts))[0] : null;
    if (middle) {
      parts.push(el("button", { type: "button", class: "wf-line-x", id: "workflow-line-remove", title: tr("Remove this line"), "aria-label": tr("Remove this line"),
        style: `left:${middle[0] - 10}px;top:${middle[1] - 10}px`, onclick: () => removeSelected(f) }, el("span", {}, icon("x", 12))));
    }
    if (g?.kind === "new" && g.moved) {
      const [x, y] = world(f, g.at);
      const ghost = stepCard(f, { ...K().blank(f, g.type), agent: null }, null, true);
      ghost.classList.add("ghost");
      ghost.style.cssText = `left:${x - STEP_W / 2}px;top:${y - STEP_H / 2}px;width:${STEP_W}px;height:${STEP_H}px`;
      parts.push(ghost);
    }
    // Drawing again replaces the focused card, or a run's button on it: focus its new self, without
    // selecting it again, or the card when the button went or was disabled by its press. (A reject
    // note puts its own caret back.)
    const focus = document.activeElement;
    const had = f.world.contains(focus) ? focus.closest("[data-card]")?.dataset.card ?? "" : null;
    const control = had != null && focus.id && !focus.matches("[data-card]") ? focus.id : null;
    f.world.replaceChildren(...parts);
    if (had != null) {
      f.quiet = true;
      const again = control ? $(control) : null;
      ((again && !again.disabled && again) || (had && f.world.querySelector(`[data-card="${had}"]`)) || f.canvas).focus({ preventScroll: true });
      f.quiet = false;
    }
    f.canvas.classList.toggle("linking", Boolean(g && (g.kind === "line" || g.kind === "branch")));
    R().drawPill(f);
    U().drawStarter(f);
  }

  const SVG = (tag, attrs) => { const node = document.createElementNS(SVG_NS, tag); for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v); return node; };
  const xy = (p) => `${p[0].toFixed(1)} ${p[1].toFixed(1)}`;
  const polyPath = (pts) => `M${pts.map(xy).join("L")}`;
  function linesLayer(f, ord) {
    const d = f.draft, g = f.drag, sel = f.selected, hov = f.hover;
    const layer = SVG("svg", { class: "wf-lines", width: 1, height: 1, "aria-hidden": "true" });
    // Each in-port's one arrow takes the colour of the line that stands out most.
    const arrows = new Map();
    const arrive = (to, cls, rank) => { const a = arrows.get(to); if (!a || rank > a[1]) arrows.set(to, [cls, rank]); };
    const on = (x, from, k) => x?.line === from && (x.port ?? 0) === k;
    for (const [from, to, k] of lines(d)) {
      const a = outPort(d, from, k), b = inPort(d, to), base = [b[0], b[1] - ARROW_GAP];
      const [cls, rank] = on(sel, from, k) ? ["picked", 4] : g?.kind === "new" && on({ line: g.into?.from, port: g.into?.port }, from, k) ? ["lit", 3] : f.path.trod.has(`m${from}>${to}`) ? ["trod", 2.5] : on(hov, from, k) ? ["hover", 2] : ["", 1];
      const [c1, c2] = curveControls(a, base);
      layer.append(SVG("path", { class: `main ${cls}`, d: `M${xy(a)}C${xy(c1)} ${xy(c2)} ${xy(base)}` }));
      arrive(to, `main ${cls}`, rank);
    }
    for (const [from, to, pts] of branchRoutes(d)) {
      const trod = f.path.trod.has(`b${from}>${to}`) ? " trod" : "";
      const cls = sel?.branch === from ? "picked" : hov?.branch === from ? "hover" : "";
      layer.append(SVG("path", { class: `branch ${cls}${trod}`, d: polyPath(pts) }));
      arrive(to, `branch ${cls === "picked" ? cls : ""}${trod}`, cls === "picked" ? 4 : trod ? 2.5 : 0);
    }
    for (const [to, [cls]] of arrows) {
      const b = inPort(d, to), tip = [b[0], b[1] - PORT / 2], y = tip[1] - ARROW[0], half = ARROW[1] / 2;
      layer.append(SVG("polygon", { class: `arrow ${cls}`, points: `${xy(tip)} ${xy([tip[0] - half, y])} ${xy([tip[0] + half, y])}` }));
    }
    if (g?.kind === "line" && g.moved) layer.append(SVG("path", { class: "main drawing", d: polyPath([outPort(d, g.from, g.port), g.to]) }));
    if (g?.kind === "branch" && g.moved) layer.append(SVG("path", { class: "branch", d: polyPath([branchPort(d, g.from), g.to]) }));
    return layer;
  }

  // A step's card body: its kind and number, who does it, and the first line of what. With a run
  // shown on it, a chip takes the kind's place: the agent working, you being waited for (with
  // Approve and Reject in place of who and what), or where a past run ended.
  function stepCard(f, s, number, ghost, shown) {
    const [glyph, word] = K().words(s.type);
    const corner = ghost ? null : number ? el("span", { class: "wf-num" }, String(number)) : el("span", { class: "wf-num warn" }, icon("circle-alert", 12));
    const first = s.text.split("\n").map((l) => l.trim()).find(Boolean);
    const status = shown ? R().chipWord(shown.kind, shown.run) : null;
    const label = !status || !number ? word : shown.kind === "until" ? trf("Step {number}, waiting until {time}", { number, time: K().when(shown.run.resume_at) })
      : trf("Step {number}, {status}", { number, status: status.toLocaleLowerCase() });
    const head = el("div", { class: "wf-card-head" }, ...(shown ? [R().runChip(s, shown.kind, status)] : [icon(glyph, 12), el("span", {}, word)]), corner);
    const card = el("div", { class: "wf-card", role: "button", "aria-label": label }, head);
    if (R().waiting(shown)) {
      card.append(...R().waitingBody(shown, first));
      return card;
    }
    card.append(...K().cardBody(f, s, ghost));
    return card;
  }
  const port = (kind, x, y, cls) => el("div", { class: `wf-port ${kind}${cls}`, "data-port": kind, style: `left:${x - 12}px;top:${y - 12}px` }, el("i"));
  // A card, with its ports and branch chip for owners; members see only a connected branch's chip.
  // A run's chip and ring go on the card it's on (`shown`); with a reject note open, the card grows
  // over what's below it and its out and branch ports go, as nothing can be drawn from them then.
  function cardEl(f, n, ord, owner, shown) {
    const d = f.draft, g = f.drag, p = place(d, n), [w, h] = size(n);
    const linking = g && (g.kind === "line" || g.kind === "branch") ? g : null;
    const open = R().noting(shown);
    let card;
    if (n === START) {
      const t = T().draftTrigger(d), problem = T().problemOf(f, t);
      card = el("div", { class: "wf-card start", id: "workflow-start", role: "button", "aria-label": tr("Start") },
        el("div", { class: "wf-start-row" }, el("span", { class: "tile" }, T().startIcon(t, 16)),
          el("div", { class: "wf-start-words" }, el("div", { class: "wf-card-name" }, tr("Start")),
            el("div", { class: `wf-card-what${problem ? " warn" : ""}`, id: "workflow-start-words" }, problem ?? T().startWords(t)))));
    } else {
      const s = d.steps[n], number = ord.indexOf(n) + 1, linked = branchOf(d, n) != null, word = K().branchWord(s.type);
      card = stepCard(f, s, number, false, shown);
      card.id = `workflow-step-${s.serial}`;
      if (!number) card.classList.add("loose");
      if (U().unfilled(d, s)) card.classList.add("unfilled");
      if (owner) card.addEventListener("contextmenu", (e) => U().stepMenu(f, n, e));
      if (shown) card.classList.add(`run-${shown.kind}`);
      R().markVisit(f, n, card, shown);
      if (open) card.classList.add("noting");
      const target = linking ? (linking.kind === "line" ? canConnect(d, linking.from, n) : linking.from !== n) : false;
      if (owner) card.append(port("in", w / 2, 0, `${reached(d, n) ? " on" : ""}${target ? " target" : ""}`));
      if (owner && !open && word) {
        card.append(port("branch", w, BRANCH_Y, linked ? " on" : ""));
        Object.assign(card.lastChild, { id: `workflow-step-${s.serial}-branch`, title: K().branchPortLabel(s.type) });
        card.lastChild.setAttribute("aria-label", K().branchPortLabel(s.type));
      }
      if (word && (owner || linked)) {
        card.append(el("span", { class: `wf-label${linked ? " on" : ""}${f.selected?.branch === n ? " picked" : ""}`, id: `workflow-step-${s.serial}-branch-label`,
          style: `left:${w + CHIP_GAP}px;top:${BRANCH_Y - CHIP_H / 2}px` }, word));
      }
      // A decision's main line is its Yes, said on the line under its dot.
      const yes = nextOf(d, n) != null;
      if (s.type === "decide" && !open && (owner || yes)) {
        card.append(el("span", { class: `wf-label yes${yes ? " on" : ""}${f.selected?.line === n ? " picked" : ""}`, id: `workflow-step-${s.serial}-next-label`,
          "data-link": "line", style: `left:${w / 2}px;top:${h + YES_Y}px` }, tr("Yes")));
      }
    }
    if (d.steps[n]?.type === "split") X().ports(f, n, card, owner, port);
    else if (owner && !open) card.append(port("out", w / 2, h, nextOf(d, n) != null ? " on" : ""));
    card.dataset.card = String(n);
    card.tabIndex = 0;
    card.style.cssText = `left:${p.x}px;top:${p.y}px;width:${w}px;${open ? "min-" : ""}height:${h}px`;
    if (cardsOf(f.selected).includes(n)) card.classList.add("selected");
    if (g?.kind === "card" && (g.group ? g.group.some(([m]) => m === n) : g.node === n) && (g.moved || g.lifted)) card.classList.add("moving");
    return card;
  }

  // Keys on the canvas: Escape drops a drag, then the selection, then a floating panel. ⌘= ⌘- ⌘0
  // (Ctrl off a Mac) zoom while the focus is in the canvas itself, not the panel, header or footer;
  // elsewhere they're the browser's; so does ⌘A, and ⌘D in the editor (workflow_select.js). Enter
  // opens the focused card in the panel; arrows move the selected cards; Delete takes the selection
  // away. None of them act while a field has the focus.
  const mac = /Mac|iPhone|iPad/.test(navigator.platform);
  document.addEventListener("keydown", (e) => {
    const f = state.flow;
    if (!f || state.page !== "workflow" || !live(f)) return;
    if (e.key === "Escape" && f.drag) {
      e.preventDefault();
      f.pointers.clear();
      G().cancelDrag(f);
      return;
    }
    const at = document.activeElement;
    // Undo and redo work anywhere in the editor (or with nothing focused), but in a text field
    // they're its own. A member's do nothing.
    const travel = H().keyFor(e, mac, at);
    if (travel && (at === document.body || f.root.contains(at))) {
      if (!isOwner()) return;
      e.preventDefault();
      H()[travel](f);
      return;
    }
    if (!f.root.contains(at)) return;
    // A card's Approve and Reject, and its reject note, take their own keys: none act on the canvas.
    if (at.closest(".wf-run-act")) return;
    const command = mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
    if (command && !e.altKey && ["=", "+", "-", "0"].includes(e.key) && f.canvas.contains(at) && !typing(at)) {
      e.preventDefault();
      if (e.key === "0") fit(f);
      else zoomBy(f, e.key === "-" ? 1 / ZOOM_STEP : ZOOM_STEP);
      return;
    }
    if (S().key(f, e, at, command)) return;
    // Escape closes a reject note, then the selection with a floating panel, then a past run.
    if (e.key === "Escape") {
      if (R().escape(f, at)) e.preventDefault();
      return;
    }
    if (typing(at) || !f.canvas.contains(at) || e.metaKey || e.ctrlKey || e.altKey) return;
    // The pill's button, and anything else on a card, take their own keys.
    if ((f.world.contains(at) && !at.matches("[data-card]")) || f.runPill.contains(at) || f.starter.contains(at)) return;
    const focused = f.world.contains(at) ? at.closest("[data-card]") : null;
    const owner = isOwner();
    if (e.key === "Enter" && focused) {
      e.preventDefault();
      select(f, { card: Number(focused.dataset.card) }, true);
      if (f.narrow && !f.panelOpen) { f.panelOpen = true; P().showPanel(f); }
    } else if (owner && e.key.startsWith("Arrow")) {
      // The focused card, with the rest of the selection when it's in it.
      const n = focused ? Number(focused.dataset.card) : null, sel = cardsOf(f.selected);
      const nodes = (n == null || sel.includes(n) ? sel : [n]).filter((m) => m === START || f.draft.steps[m]);
      const by = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
      if (!nodes.length || !by) return;
      e.preventDefault();
      const step = e.shiftKey ? SHOVE : NUDGE;
      for (const m of nodes) { const p = place(f.draft, m); setPlace(f.draft, m, { x: p.x + by[0] * step, y: p.y + by[1] * step }); }
      changed(f, `nudge:${nodes}`);
    } else if (owner && (e.key === "Delete" || e.key === "Backspace") && removeSelected(f)) e.preventDefault();
  }, true);
  // Leaving the window drops a drag: its pointer's up may never come.
  window.addEventListener("blur", () => {
    const f = state.flow;
    if (!f) return;
    Object.assign(f, { pinch: null }).pointers.clear();
    G().cancelDrag(f);
  });
  // A draft with unsaved changes, in any workflow, asks before the tab closes. The listener is
  // there only while one is, since having one at all keeps the browser from caching the page.
  const ask = (e) => { e.preventDefault(); e.returnValue = ""; };
  let asking = false;
  function guard() {
    const now = Object.values(state.flows ?? {}).some((f) => dirty(f));
    if (now === asking) return;
    asking = now;
    if (now) window.addEventListener("beforeunload", ask);
    else window.removeEventListener("beforeunload", ask);
  }

  // What the page around the canvas (workflow_panel.js), the runs on it (workflow_runs.js), its
  // pointers (workflow_pointer.js), the undo history (workflow_undo.js) and the selection
  // (workflow_select.js) use, each made the first time it's needed.
  const C = { START, DAYS, STEP_W, STEP_H, PITCH, NEAR, MIN_ZOOM, MAX_ZOOM, mac, order, nextOf, branchOf, setNext, setBranch, outs, outOf, setOut, canConnect, removeStep, removeSteps, stepName, describe, scheduleWords, triggerOf, parseTime, pad, print,
    dirty, saved, load, select, changed, forget, renumber, guard, draw, drawSoon, raiseSerial, place, setPlace, outPort, branchPort, snap, stepAt, linkNear, lineNear,
    world, setCam, zoomAbout, catchUp, add, addStep, newStep, last, cardsOf, pick, removeSelected, draftOf, fit, fromMenu: (f, e, type, row) => G().fromMenu(f, e, type, row),
    stepOf: (f, r) => R().stepOf(f, r), pickRun: (f, r) => R().pickRun(f, r), pathList: (f, r) => R().pathList(f, r), drawRuns: (f) => P().drawRuns(f), closePanel: (f) => P().closePanel(f),
    S: () => S(), K: () => K(), X: () => X(), T: () => T(), R: () => R(), P: () => P(), U: () => U() };
  let panel = null, runs = null, pointer = null, history = null, choice = null, kinds = null, split = null, start = null, tools = null;
  const P = () => (panel ??= flowPanel(C));
  const R = () => (runs ??= flowRuns(C));
  const G = () => (pointer ??= flowPointer(C));
  const H = () => (history ??= flowUndo(C));
  const S = () => (choice ??= flowSelect(C));
  const K = () => (kinds ??= flowKinds(C));
  const X = () => (split ??= flowSplit(C));
  const T = () => (start ??= flowStart(C));
  const U = () => (tools ??= flowTools(C));

  return { show, dirty, leave, exportFile: (w) => U().exportFile(w), importNew: () => U().importNew(), scheduleWords, triggerOf, startWords: (t) => T().startWords(t), problemWords: (w) => T().problemWords(w), waitingWords: (r) => K().waitingWords(r) };
})();
