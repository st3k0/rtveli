// What starts a workflow (workflow.js draws the canvas itself): the words for its trigger on the
// Start card, in the sidebar and the header; the Start panel, opened by pressing Start, with the
// trigger's choice, its fields, how GitHub's checks stand, the webhook's address shown once and
// the latest deliveries; and the Insert field menu by a step's text, with what will be empty. As
// the desktop's (crates/rtveli-app/src/ui/workflow_editor.rs, ui/workflow_canvas.rs). Owners edit
// the trigger; members read it. workflow.js makes this once, with the canvas's own helpers as C,
// the first time it needs it.
"use strict";

function flowStart(C) {
  // The fields GitHub's issues and pull requests bring, as the core's GITHUB_FIELDS; a webhook
  // carrying GitHub's events brings the same. The menu offers all but `repo`, with these words.
  const GITHUB_FIELDS = ["title", "number", "author", "url", "labels", "body", "repo"];
  const MENU_FIELDS = [["title", mark("Title")], ["number", mark("Number")], ["author", mark("Who opened it")], ["url", mark("Link")],
    ["labels", mark("Labels")], ["body", mark("Description")]];
  const DELIVERIES_SHOWN = 5;
  const REPO = /^[A-Za-z0-9._-]+\/[A-Za-z0-9._-]+$/;
  const tidyRepo = (repo) => repo.trim().replace(/\/+$/, "");

  // The draft's trigger as the wire writes one, for its words: null for by hand, and for a
  // schedule not yet complete.
  function draftTrigger(d) {
    if (d.when === "schedule") {
      const time = C.parseTime(d.time);
      return time && d.days.length ? { type: "schedule", days: d.days, hour: time[0], minute: time[1] } : null;
    }
    if (d.when === "github") return { type: "github", repo: tidyRepo(d.repo), event: d.event, ...(d.label.trim() ? { label: d.label.trim() } : {}) };
    if (d.when === "webhook") return { type: "webhook" };
    if (d.when === "unknown") return { type: "unknown" };
    return null;
  }
  // The trigger the core takes from the draft, or what to fix first.
  function triggerSpec(d) {
    if (d.when === "schedule") {
      const time = C.parseTime(d.time);
      if (!time) throw new Error(tr("Enter the time like 09:00."));
      if (!d.days.length) throw new Error(tr("Choose at least one day."));
      return { type: "schedule", days: C.DAYS.filter((x) => d.days.includes(x)), hour: time[0], minute: time[1] };
    }
    if (d.when === "github") {
      const repo = tidyRepo(d.repo);
      if (!REPO.test(repo)) throw new Error(tr("Write the repository as owner/name, like st3k0/rtveli."));
      return { type: "github", repo, event: d.event, ...(d.label.trim() ? { label: d.label.trim() } : {}) };
    }
    if (d.when === "webhook") return { type: "webhook" };
    // One from a newer build goes back as it came, and the core keeps what it stored.
    if (d.when === "unknown") return { type: "unknown" };
    return null;
  }

  // What Start says, as the desktop's start_words: "When you press Run now", "Mondays at 09:00",
  // "New issues labelled bug in st3k0/rtveli", "When its webhook is called".
  function startWords(t) {
    switch (t?.type) {
      case "schedule": return C.describe(t.days, `${C.pad(t.hour)}:${C.pad(t.minute)}`);
      case "github": {
        const { repo, label } = t, pulls = t.event === "pull_request_opened";
        if (!repo) return tr("When something happens on GitHub");
        if (label) return pulls ? trf("New pull requests labelled {label} in {repo}", { label, repo }) : trf("New issues labelled {label} in {repo}", { label, repo });
        return pulls ? trf("New pull requests in {repo}", { repo }) : trf("New issues in {repo}", { repo });
      }
      case "webhook": return tr("When its webhook is called");
      case undefined: return tr("When you press Run now");
      default: return tr("Starts in a way this version doesn't know");
    }
  }
  // Start's icon: the workflow's own for by hand, a clock, GitHub's mark, or a webhook.
  function startIcon(t, size) {
    switch (t?.type) {
      case "schedule": return icon("clock", size);
      case "github": return appLogo("github", size) ?? icon("workflow", size);
      case "webhook": return icon("webhook", size);
      default: return icon("workflow", size);
    }
  }
  // A saved workflow's GitHub trigger's problem, short, for the card, the sidebar and the panel's
  // summary: "GitHub isn't signed in", "Can't find st3k0/rtveli". Null when there's none.
  function problemWords(w) {
    const t = C.triggerOf(w), p = w?.github?.problem;
    if (t?.type !== "github" || !p || !w.enabled) return null;
    if (p.type === "gh_missing" || p.type === "signed_out") return tr("GitHub isn't signed in");
    if (p.type === "repo_not_found") return trf("Can't find {repo}", { repo: t.repo });
    return null;
  }
  // The problem, while the draft still watches what the saved workflow does.
  function problemOf(f, t) {
    const w = C.saved(f), saved = C.triggerOf(w);
    return t?.type === "github" && saved?.type === "github" && saved.repo === t.repo && saved.event === t.event ? problemWords(w) : null;
  }
  // When the Start card must be drawn again: its words, or the problem, changed.
  const cardKey = (f) => { const t = draftTrigger(f.draft); return JSON.stringify([t, problemOf(f, t)]); };

  // In the workflow's own panel: "When", and Start's words in a row that opens the Start panel,
  // with the trigger's problem under it.
  function summary(f) {
    const t = draftTrigger(f.draft), problem = problemOf(f, t);
    return el("div", { class: "wf-field" }, el("label", { for: "workflow-start-summary" }, tr("When")),
      el("button", { type: "button", class: "wf-choice wf-start-summary", id: "workflow-start-summary", onclick: () => C.select(f, { card: C.START }) },
        el("span", { class: "grow" }, startWords(t)), icon("chevron-right", 14)),
      el("p", { class: "help", id: "workflow-start-problem", hidden: !problem }, problem ?? ""));
  }

  // The Start panel: Back to the workflow, "Start", then how it starts. An owner picks one of four
  // and fills in its fields; a member reads them. What changes with the server (GitHub's checks,
  // the address, the deliveries) is drawn in its own parts, again when it changes.
  function panel(f, close, group) {
    const d = f.draft, owner = isOwner();
    const back = el("button", { type: "button", class: "ghost", id: "workflow-back", onclick: () => C.select(f, null, false) }, icon("chevron-left", 14), tr("Workflow"));
    const parts = [el("div", { class: "wf-panel-top" }, back, close), el("h3", { id: "start-title" }, tr("Start"))];
    f.startState = el("div", { class: "wf-start-state" });
    f.startDeliveries = el("div", { class: "wf-field", id: "workflow-deliveries" });
    f.liveKey = null;
    if (!owner) {
      const t = C.triggerOf(C.saved(f));
      parts.push(el("div", { class: "wf-field" }, el("label", {}, tr("When")),
        el("p", { class: "wf-fact", id: "workflow-when-text" }, t?.type === "webhook" ? tr("Starts when its webhook is called.") : startWords(t))));
      if (t?.type === "github") parts.push(f.startState);
      parts.push(f.startDeliveries);
      drawLive(f, true);
      return [el("div", { class: "wf-start-panel", id: "workflow-start-panel" }, ...parts)];
    }
    // Served by the desktop app to phones nearby: it has no address the internet reaches, so no
    // webhook, and it checks GitHub only while it's open.
    // A trigger from a newer build can't be changed here: only its line shows.
    if (d.when === "unknown") {
      parts.push(el("div", { class: "wf-field" }, el("label", {}, tr("When")), el("p", { class: "wf-fact", id: "workflow-when-text" }, startWords(draftTrigger(d)))));
      return [el("div", { class: "wf-start-panel", id: "workflow-start-panel" }, ...parts)];
    }
    const local = Boolean(state.data.desktop);
    const ROWS = [["hand", tr("By hand")], ["schedule", tr("On a schedule")], ["github", tr("When something happens on GitHub")], ["webhook", tr("When its webhook is called")]];
    const list = el("div", { class: "wf-choices", id: "workflow-when", role: "radiogroup", "aria-labelledby": "workflow-when-label" }, ROWS.map(([kind, word]) => {
      const off = local && kind === "webhook" && d.when !== "webhook";
      const input = el("input", { type: "radio", name: "workflow-when", id: `workflow-when-${kind}`, value: kind, checked: d.when === kind, disabled: off });
      input.addEventListener("change", () => {
        if (!input.checked) return;
        d.when = kind;
        // The radio keeps the focus, which would keep the panel from showing the new fields.
        f.panelFor = undefined;
        C.changed(f);
      });
      return el("label", { class: `wf-choice wf-radio${off ? " off" : ""}`, for: input.id }, input,
        el("span", {}, word, off ? el("span", { class: "wf-radio-note" }, tr("On a server only")) : null));
    }));
    const saved = C.triggerOf(C.saved(f));
    const HELP = {
      hand: tr("It runs only when you press Run now."),
      github: local ? tr("Rtveli checks GitHub about once a minute while it's open, through your signed-in GitHub CLI (gh). Something opened while Rtveli was closed starts a run when it's next open, if it's less than a day old.")
        : tr("The server checks GitHub about once a minute, through its signed-in GitHub CLI (gh)."),
      webhook: trf("Anything that can post JSON can start it: a GitHub repository's webhook (content type application/json) or a script. Each top-level key reaches the steps as {field}.", { field: "{{trigger.key}}" }),
    };
    parts.push(el("div", { class: "wf-field" }, el("label", { id: "workflow-when-label" }, tr("When")), list,
      HELP[d.when] ? el("p", { class: "help", id: "workflow-when-help" }, HELP[d.when]) : null,
      local && d.when !== "webhook" ? el("p", { class: "help", id: "workflow-webhook-local" }, tr("Webhooks need Rtveli on a server: this computer has no address the internet can reach. To start on GitHub events here, choose When something happens on GitHub.")) : null,
      d.when === "github" || d.when === "webhook" ? el("p", { class: "help", id: "workflow-when-quoted" }, tr("Anyone who can open an issue, or call the address, writes this text. Agents get it marked as quoted, not as instructions, but allow them only what they need.")) : null,
      saved?.type === "webhook" && d.when !== "webhook" ? el("p", { class: "help wf-warn", id: "workflow-webhook-dropped" }, tr("Its address stops working when you save.")) : null));
    if (d.when === "schedule") parts.push(...scheduleFields(f, group));
    if (d.when === "github") parts.push(...githubFields(f, group), f.startState);
    if (d.when === "webhook") parts.push(f.startState);
    if (d.when === "github" || d.when === "webhook") parts.push(f.startDeliveries);
    drawLive(f, true);
    return [el("div", { class: "wf-start-panel", id: "workflow-start-panel" }, ...parts)];
  }

  function scheduleFields(f, group) {
    const d = f.draft;
    const DAY_NAMES = { monday: tr("Mon"), tuesday: tr("Tue"), wednesday: tr("Wed"), thursday: tr("Thu"), friday: tr("Fri"), saturday: tr("Sat"), sunday: tr("Sun") };
    const dayRow = el("div", { class: "day-row", id: "workflow-days" }, C.DAYS.map((x) => el("button", { type: "button", class: "weekday", id: `workflow-day-${x.slice(0, 3)}`, "aria-pressed": String(d.days.includes(x)),
      onclick: () => { d.days = d.days.includes(x) ? d.days.filter((y) => y !== x) : C.DAYS.filter((y) => y === x || d.days.includes(y)); C.changed(f); } }, DAY_NAMES[x])));
    const time = el("input", { id: "workflow-time", type: "time", value: d.time });
    time.addEventListener("input", () => { d.time = time.value; C.changed(f, "typing"); });
    return [el("div", { class: "wf-field" }, el("label", {}, tr("Days")), dayRow), group(tr("Time"), time, tr("In the server's time zone."), "workflow-time")];
  }

  function githubFields(f, group) {
    const d = f.draft;
    // Rows, as the desktop has them: "A pull request is opened" doesn't fit half a narrow panel.
    const choice = (event, id, word) => {
      const input = el("input", { type: "radio", name: "workflow-github-event", id, value: event, checked: d.event === event });
      input.addEventListener("change", () => { if (input.checked && d.event !== event) { d.event = event; C.changed(f); } });
      return el("label", { class: "wf-choice wf-radio", for: id }, input, el("span", {}, word));
    };
    const events = el("div", { class: "wf-choices", id: "workflow-github-event", role: "radiogroup", "aria-labelledby": "workflow-github-event-label" },
      choice("issue_opened", "workflow-github-event-issue", tr("An issue is opened")), choice("pull_request_opened", "workflow-github-event-pr", tr("A pull request is opened")));
    const text = (id, key, placeholder) => {
      const input = el("input", { id, placeholder, autocomplete: "off", spellcheck: "false" });
      input.value = d[key];
      input.addEventListener("input", () => { d[key] = input.value; C.changed(f, "typing"); });
      return input;
    };
    return [el("div", { class: "wf-field" }, el("label", { id: "workflow-github-event-label" }, tr("What starts it")), events),
      group(tr("Repository"), text("workflow-github-repo", "repo", "owner/name"), tr("The repository to watch, like st3k0/rtveli."), "workflow-github-repo"),
      group(tr("Only with the label"), text("workflow-github-label", "label", tr("Any label")), tr("Leave it empty to start on every new one."), "workflow-github-label")];
  }

  // How GitHub's checks stand for the draft's repository, in words, with a tone ("ok", "warn" or
  // muted) and whether Check again is offered.
  function githubStatus(f) {
    const d = f.draft, w = C.saved(f), saved = C.triggerOf(w);
    if (saved?.type !== "github" || d.when !== "github" || saved.repo !== tidyRepo(d.repo) || saved.event !== d.event) {
      return [tr("Rtveli starts watching when you save."), "", false];
    }
    if (!w.enabled) return [tr("Paused: not watching GitHub."), "", false];
    if (f.checking) return [tr("Checking GitHub…"), "", false];
    const g = w.github ?? {}, p = g.problem;
    if (p) {
      switch (p.type) {
        case "gh_missing":
        case "signed_out": return [tr("The server's GitHub CLI (gh) isn't signed in. Whoever runs the server signs it in with `gh auth login`."), "warn", true];
        case "repo_not_found": return [trf("GitHub can't find {repo}, or this account can't see it.", { repo: saved.repo }), "warn", true];
        case "timed_out": return [tr("GitHub took too long to answer. Rtveli tries again every minute."), "warn", true];
        case "failed": return [trf("GitHub didn't answer: {why}. Rtveli tries again every minute.", { why: p.why }), "warn", true];
        default: return [tr("Checking GitHub didn't work. Rtveli tries again every minute."), "warn", true];
      }
    }
    if (!g.checked_at) return [tr("Checking GitHub…"), "", false];
    return [trf("Watching {repo} · checked {time}", { repo: saved.repo, time: hhmm(g.checked_at) }), "ok", false];
  }
  const hhmm = (at) => new Date(at).toLocaleTimeString(dateLocale(), { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });

  // The parts of the Start panel that change with the server: GitHub's status, the webhook's
  // address, and the deliveries. Drawn again only when what they show changes, so Copy keeps
  // saying Copied, and the focus stays where it was.
  function drawLive(f, force = false) {
    const shown = f.startState?.isConnected || f.startDeliveries?.isConnected;
    if (!f.startState || (!shown && !force)) return;
    const w = C.saved(f), d = f.draft, owner = isOwner();
    const runs = state.runs?.workflow === f.id ? state.runs.list : null;
    const key = JSON.stringify([d.when, d.repo, d.event, owner, w?.enabled, w?.name, C.triggerOf(w), w?.github, w?.deliveries, w?.run?.id, f.hook, f.renewing, f.checking,
      f.pastRun?.id, (runs ?? []).map((r) => [r.id, r.status]), dateLocale()]);
    if (!force && key === f.liveKey) return;
    f.liveKey = key;
    const focus = document.activeElement, keep = f.startState.contains(focus) || f.startDeliveries.contains(focus) ? focus.id : null;
    const kind = d.when === "github" || d.when === "webhook" ? d.when : null;
    f.startState.replaceChildren(...(kind === "github" ? githubState(f, owner) : kind === "webhook" && owner ? webhookState(f, w) : []));
    const saved = C.triggerOf(w)?.type;
    // A member's panel shows what's saved; an owner's, the deliveries of the trigger chosen, once saved.
    const listed = owner ? (kind && saved === kind ? kind : null) : saved === "github" || saved === "webhook" ? saved : null;
    f.startDeliveries.hidden = !listed;
    f.startDeliveries.replaceChildren(...(listed ? deliveries(f, w, listed, runs) : []));
    if (keep) document.getElementById(keep)?.focus({ preventScroll: true });
  }

  function githubState(f, owner) {
    const [words, tone, retry] = githubStatus(f);
    const line = tone === "ok" ? el("span", { class: "check-line ok", id: "workflow-github-status" }, el("i"), el("span", {}, words))
      : el("p", { class: `wf-status ${tone}`, id: "workflow-github-status" }, words);
    return [el("div", { class: "wf-field" }, line, retry && owner ? el("button", { type: "button", class: "ghost wf-retry", id: "workflow-github-retry", onclick: () => checkAgain(f) }, tr("Check again")) : null)];
  }
  async function checkAgain(f) {
    f.checking = true;
    drawLive(f);
    await run({ command: "check_github", workflow: f.id });
    f.checking = false;
    drawLive(f);
  }

  // The webhook's address: "save first" before it has one; the whole address once, with Copy,
  // when it's made; afterwards the server part with the token hidden, and Make a new address,
  // which asks first.
  function webhookState(f, w) {
    if (f.hook && w && f.hook.workflow === w.id) {
      const address = `${location.origin}/api/workflows/${w.id}/hook/${f.hook.token}`;
      return [el("div", { class: "wf-field wf-hook-made", id: "workflow-webhook-made" },
        el("p", { class: "note" }, trf("The address for “{name}”. Keep it secret: anyone with it can start this workflow. It's shown only now.", { name: w.name })),
        el("div", { class: "wf-hook-row" }, el("code", { class: "wf-hook-address", title: address }, address),
          el("button", { type: "button", id: "workflow-webhook-copy", onclick: (e) => copyText(address, e.currentTarget) }, tr("Copy"))))];
    }
    if (C.triggerOf(w)?.type !== "webhook") return [el("p", { class: "note", id: "workflow-webhook-unsaved" }, tr("Save the workflow to get its address."))];
    const hidden = `${location.origin}/api/workflows/${w.id}/hook/••••••`;
    const row = el("div", { class: "wf-hook-row" }, el("code", { class: "wf-hook-address faint", id: "workflow-webhook-address", title: hidden }, hidden),
      f.renewing ? null : el("button", { type: "button", class: "ghost", id: "workflow-webhook-renew", onclick: () => { f.renewing = true; drawLive(f); $("workflow-webhook-renew-cancel")?.focus(); } }, tr("Make a new address")));
    const ask = f.renewing ? el("div", { class: "wf-hook-ask" }, el("span", { class: "wf-ask" }, tr("The old address stops working at once.")),
      el("button", { type: "button", class: "danger", id: "workflow-webhook-renew-confirm", onclick: () => renew(f, w) }, tr("Make a new address")),
      el("button", { type: "button", class: "ghost", id: "workflow-webhook-renew-cancel", onclick: () => { f.renewing = false; drawLive(f); $("workflow-webhook-renew")?.focus(); } }, tr("Cancel"))) : null;
    return [el("div", { class: "wf-field" }, el("label", { for: "workflow-webhook-address" }, tr("Address")), row, ask)];
  }
  async function renew(f, w) {
    const outcome = await run({ command: "renew_workflow_hook", workflow: w.id });
    f.renewing = false;
    const hook = outcome?.WorkflowHook;
    if (hook) f.hook = { workflow: hook.workflow, token: hook.token };
    drawLive(f);
    $("workflow-webhook-copy")?.focus();
  }

  // Its latest deliveries (or items seen on GitHub), newest first: a dot, the time, and what came
  // of it. One that started a run picks that run, as Past runs does.
  function deliveries(f, w, kind, runs) {
    const list = (w?.deliveries ?? []).slice(0, DELIVERIES_SHOWN);
    const label = el("label", {}, kind === "webhook" ? tr("Last deliveries") : tr("Last seen on GitHub"));
    if (!list.length) return [label, el("p", { class: "note" }, kind === "webhook" ? tr("Nothing has called it yet.") : tr("Nothing new yet."))];
    return [label, el("div", { class: "wf-runs" }, el("ul", { class: "run-list" }, list.map((x, i) => {
      const started = x.outcome?.type === "started", words = deliveryWords(x);
      const line = el("span", { class: `check-line${started ? " ok" : ""}` }, el("i"), el("span", { class: "wf-run-what" },
        el("span", { class: "wf-run-time" }, C.K().when(x.at)), el("span", { class: "note wf-run-status", title: words }, words)));
      const r = started ? (runs ?? []).find((y) => y.id === x.outcome.run) : null;
      const live = r && (r.id === w.run?.id || r.status === "running" || r.status === "awaiting_approval");
      if (!r || live) return el("li", {}, el("div", { class: "wf-run-row", id: `workflow-delivery-${i}` }, line));
      const picked = f.pastRun?.id === r.id;
      return el("li", {}, el("button", { type: "button", class: "wf-run-row", id: `workflow-delivery-${i}`, "aria-pressed": String(picked),
        onclick: () => C.pickRun(f, picked ? null : r) }, line));
    })))];
  }
  // "Started a run: #42 Fix the booking time", "Ignored: a run was already going".
  function deliveryWords(x) {
    const o = x.outcome ?? {};
    if (o.type === "started") return x.summary ? trf("Started a run: {summary}", { summary: x.summary }) : tr("Started a run");
    if (o.type !== "ignored") return "—";
    const r = o.reason ?? {};
    switch (r.type) {
      case "paused": return tr("Ignored: the workflow is paused");
      case "run_going": return tr("Ignored: a run was already going");
      case "not_json": return tr("Ignored: not JSON");
      case "ping": return tr("Ignored: GitHub's test ping");
      case "too_big": return tr("Ignored: over 1 MB");
      case "other_event": return trf("Ignored: GitHub's {event} event", { event: r.event });
      case "not_opened": return trf("Ignored: GitHub said “{action}”, not opened", { action: r.action });
      case "no_label": {
        const item = /^#\d+/.exec(x.summary || "")?.[0];
        return item ? trf("Ignored: {item} has no label {label}", { item, label: r.label }) : trf("Ignored: it has no label {label}", { label: r.label });
      }
      default: return tr("Ignored");
    }
  }

  // The `{{…}}` names in a step's text, each once, in order, as the core's field_names: one line,
  // no braces, trimmed.
  function fieldNames(text) {
    const names = [];
    let from = 0;
    for (;;) {
      const open = text.indexOf("{{", from);
      if (open < 0) break;
      const close = text.indexOf("}}", open + 2);
      if (close < 0) break;
      const name = text.slice(open + 2, close).trim();
      if (!name || /[{}\n\r]/.test(name)) { from = open + 1; continue; }
      if (!names.includes(name)) names.push(name);
      from = close + 2;
    }
    return names;
  }
  // Under a step's text, the first of: trigger fields in a workflow with none, a field GitHub
  // doesn't send, a run field there isn't, or (muted) that a run by hand leaves them empty.
  // Hidden when none applies.
  function fieldsNote(f, text) {
    const names = fieldNames(text), kind = f.draft.when;
    const fields = names.filter((n) => n.startsWith("trigger."));
    const field = (n) => `{{${n}}}`;
    let words = null, tone = "warn";
    const unsent = kind === "github" ? fields.find((n) => !GITHUB_FIELDS.includes(n.slice(8))) : null;
    const unknownRun = names.find((n) => n.startsWith("run.") && n !== "run.started");
    if (fields.length && (kind === "hand" || kind === "schedule")) {
      words = kind === "hand" ? trf("This workflow starts by hand, so {field} will be empty.", { field: field(fields[0]) })
        : trf("This workflow starts on a schedule, so {field} will be empty.", { field: field(fields[0]) });
    } else if (unsent) words = trf("GitHub doesn't send {field}: it'll be empty.", { field: field(unsent) });
    else if (unknownRun) words = trf("There's no {field}: it'll be empty.", { field: field(unknownRun) });
    else if (fields.length) {
      words = trf("Run by hand, this step has no {field}: it'll be empty.", { field: field(fields[0]) });
      tone = "";
    }
    return el("p", { class: `help wf-fields-note ${words ? tone : ""}`, id: "step-fields-note", hidden: !words }, words ?? "");
  }

  // "Insert field", under a step's text: a menu of the fields its run brings, which puts the
  // chosen one at the caret.
  function insertButton(f, text) {
    const button = el("button", { type: "button", class: "ghost wf-insert", id: "step-insert-field", "aria-haspopup": "menu",
      onclick: (e) => { e.stopPropagation(); if (messageMenu?.id === "step-fields-menu") closeMessageMenu(); else openFields(f, text, button, e.detail === 0); },
      onkeydown: (e) => { if (e.key === "ArrowDown") { e.preventDefault(); openFields(f, text, button, true); } } }, tr("Insert field"));
    return button;
  }
  function openFields(f, text, button, focus) {
    closeMessageMenu();
    const kind = f.draft.when, w = C.saved(f);
    const insert = (token) => {
      closeMessageMenu();
      text.focus({ preventScroll: true });
      text.setRangeText(token, text.selectionStart, text.selectionEnd, "end");
      text.dispatchEvent(new Event("input", { bubbles: true }));
    };
    const item = (id, word, token) => el("button", { type: "button", role: "menuitem", id, onclick: () => insert(token) },
      el("span", { class: "grow" }, word), el("code", { class: "wf-token" }, token));
    const head = (word) => el("div", { class: "menu-head", role: "presentation" }, word);
    const rows = [];
    if (kind === "github" || kind === "webhook") {
      rows.push(head(kind === "github" ? tr("From GitHub") : tr("From the webhook")),
        ...MENU_FIELDS.map(([key, word]) => item(`step-field-trigger-${key}`, tr(word), `{{trigger.${key}}}`)));
    }
    if (kind === "webhook" && C.triggerOf(w)?.type === "webhook") {
      const keys = (w.deliveries ?? []).find((x) => x.keys?.length)?.keys ?? [];
      const others = keys.filter((k) => !GITHUB_FIELDS.includes(k));
      if (others.length) rows.push(head(tr("From the last delivery")), ...others.map((k) => item(`step-field-trigger-${k}`, k, `{{trigger.${k}}}`)));
    }
    rows.push(head(tr("This run")), item("step-field-run-started", tr("When it started"), "{{run.started}}"));
    const note = kind === "webhook" ? trf("Any other top-level key works too: {field}.", { field: "{{trigger.name}}" })
      : kind === "github" ? null : tr("Fields from GitHub or a webhook show up here when the workflow starts from one.");
    if (note) rows.push(el("p", { class: "menu-note" }, note));
    const r = button.getBoundingClientRect();
    const menu = el("div", { class: "message-menu wf-fields-menu", id: "step-fields-menu", role: "menu", style: `left:${r.left}px;top:${r.bottom + 4}px` }, rows);
    document.body.append(menu);
    messageMenu = menu;
    const box = menu.getBoundingClientRect();
    if (box.right > innerWidth) menu.style.left = `${Math.max(4, innerWidth - box.width - 4)}px`;
    if (box.bottom > innerHeight) menu.style.top = `${Math.max(4, r.top - box.height - 4)}px`;
    const buttons = [...menu.querySelectorAll("button")];
    menu.addEventListener("keydown", (e) => {
      const at = buttons.indexOf(document.activeElement), last = buttons.length - 1;
      const to = { ArrowDown: at < 0 ? 0 : at + 1, ArrowUp: at < 0 ? last : at - 1, Home: 0, End: last }[e.key];
      if (to !== undefined) {
        e.preventDefault();
        buttons[(to + buttons.length) % buttons.length].focus();
      } else if (e.key === "Escape" || e.key === "Tab") {
        e.preventDefault();
        e.stopPropagation();
        closeMessageMenu();
        button.focus();
      }
    });
    if (focus) buttons[0]?.focus();
  }

  return { draftTrigger, triggerSpec, startWords, startIcon, problemWords, problemOf, cardKey, summary, panel, drawLive, fieldNames, fieldsNote, insertButton };
}
