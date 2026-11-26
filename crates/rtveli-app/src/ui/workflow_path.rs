//! A run's path, every step it went through in order: how often the canvas's cards ran, the
//! lines it took between them, and the panel's step-by-step list.

use rtveli_core::model::{
    AgentId, Run, RunStep, RunTrigger, StepId, StepKind, StepOutcome, ThreadStatus, Timestamp, Trigger, field_names,
    line_letter,
};
use rtveli_i18n::{tr, trf};
use rune::{El, col, row, spacer, text};
use rune_kit::Kit;

use super::style;
use crate::app::{App, Node, StepType};

/// The run the canvas shows, read against the draft's cards. Empty for a run from before paths
/// were kept, so the canvas marks only where it ended, as it always did.
#[derive(Default)]
pub(crate) struct Path {
    /// How many times each card ran, by card.
    visits: Vec<usize>,
    /// Each line the run took, from card to card, and whether it was the branch.
    taken: Vec<(usize, usize, bool)>,
    /// The card it began at: every run starts there from Start.
    first: Option<usize>,
}

impl Path {
    pub(crate) fn of(app: &App) -> Path {
        let Some((run, _)) = app.shown_run() else { return Path::default() };
        let cards: Vec<Option<usize>> = run.path.iter().map(|s| card(app, s)).collect();
        let mut visits = vec![0; app.workflow_editor.steps.len()];
        for &i in cards.iter().flatten() {
            visits[i] += 1;
        }
        let mut taken = Vec::new();
        for (to, from) in came_from(&run.path) {
            // A step that was rejected, failed or answered no went on by its branch.
            let branch = matches!(
                run.path[from].outcome,
                StepOutcome::Rejected { .. } | StepOutcome::Failed { .. } | StepOutcome::Decided { yes: false }
            );
            if let (Some(a), Some(b)) = (cards[from], cards[to]) {
                taken.push((a, b, branch));
            }
        }
        // A line at its Wait for all, waiting for the others, went there though arriving adds no
        // entry: light the line from its last step.
        if run.status.is_active() {
            for thread in run.threads.iter().filter(|t| t.status == ThreadStatus::Arrived) {
                let join = app.workflow_editor.steps.iter().position(|s| s.id == thread.step_id);
                if let (Some(a), Some(b)) = (last_on(&run.path, thread.id).and_then(|p| cards[p]), join) {
                    taken.push((a, b, false));
                }
            }
        }
        Path { visits, taken, first: cards.first().copied().flatten() }
    }

    /// How many times the run was at card `i`.
    pub(crate) fn visits(&self, i: usize) -> usize {
        self.visits.get(i).copied().unwrap_or(0)
    }

    /// Whether the run went along the line from `from` to card `to`, Start's included.
    pub(crate) fn took_line(&self, from: Node, to: usize) -> bool {
        match from {
            Node::Start => self.first == Some(to),
            Node::Step(a) => self.took(a, to, false),
        }
    }

    /// Whether the run went from card `from` to card `to`, by the branch or by the line.
    pub(crate) fn took(&self, from: usize, to: usize, branch: bool) -> bool {
        self.taken.contains(&(from, to, branch))
    }
}

/// Where each entry of a path came from, as (entry, the entry before it), by place in the path.
/// Entries are in time order, so lines running at once interleave: an entry on a line comes from
/// the line's last one, or the Run at once that started the line; the Wait for all they meet at
/// comes from every line's last; any other comes from the one before it outside the lines.
fn came_from(path: &[RunStep]) -> Vec<(usize, usize)> {
    // The last entry of each thread so far.
    let mut last: Vec<(u32, usize)> = Vec::new();
    let mut out = Vec::new();
    for (p, step) in path.iter().enumerate() {
        let of = |thread: u32| last.iter().find(|(t, _)| *t == thread).map(|&(_, q)| q);
        let from: Vec<usize> = if step.thread == 0 {
            let lines: Vec<usize> = last.iter().filter(|(t, _)| *t > 0).map(|&(_, q)| q).collect();
            if lines.is_empty() { of(0).into_iter().collect() } else { lines }
        } else {
            of(step.thread).or_else(|| of(0)).into_iter().collect()
        };
        out.extend(from.into_iter().map(|q| (p, q)));
        if step.thread == 0 {
            last.clear();
        }
        last.retain(|(t, _)| *t != step.thread);
        last.push((step.thread, p));
    }
    out
}

/// The place in the path of the last entry on `thread` since its Run at once began, or of the Run
/// at once itself for a line that has no steps yet.
fn last_on(path: &[RunStep], thread: u32) -> Option<usize> {
    let split = path.iter().rposition(|s| s.thread == 0);
    path.iter().rposition(|s| s.thread == thread).filter(|&p| split.is_none_or(|q| p > q)).or(split)
}

/// The draft's card for a step the run went through; `None` once it's been removed.
fn card(app: &App, step: &RunStep) -> Option<usize> {
    app.workflow_editor.steps.iter().position(|s| s.id == step.step)
}

/// A card's head lead with "2×" at its left when the card ran more than once: after the run's
/// status chip when `after` (the chip says where the run is, so it leads), before the card's kind
/// otherwise.
pub(super) fn counted(lead: El, visits: usize, key: String, after: bool, k: &Kit) -> El {
    if visits < 2 {
        return lead;
    }
    let count = count_chip(visits, key, k);
    let (first, second) = if after { (lead, count) } else { (count, lead) };
    row().gap(6.0).center_y().child(first).child(second)
}

/// "2×", at the head of a card that ran more than once.
fn count_chip(count: usize, key: String, k: &Kit) -> El {
    let word = trf("{count}×", &[("count", &count.to_string())]);
    row()
        .h(18.0)
        .px(6.0)
        .radius(9.0)
        .fill(style::bubble(k))
        .center_y()
        .child(text(word).key(key).font(k.ty.small_medium).color(k.c.text_muted))
}

/// The kind of step the run went through, and its agent: from the draft's card, or for a step
/// taken out of the draft, from the saved workflow. `None` when it's in neither.
fn kind_of(app: &App, at: Option<usize>, step: &RunStep) -> Option<(StepType, Option<AgentId>)> {
    if let Some(s) = at.and_then(|i| app.workflow_editor.steps.get(i)) {
        return Some((s.kind, s.agent));
    }
    let saved = app.workflow_editor.workflow.and_then(|id| app.core.workflow(id))?;
    let step = saved.spec.steps.iter().find(|s| s.id == step.step)?;
    let kind = match step.kind {
        StepKind::Ask { .. } => StepType::Ask,
        StepKind::Decide { .. } => StepType::Decide,
        StepKind::Approve { .. } => StepType::Approve,
        StepKind::Wait { .. } => StepType::Wait,
        StepKind::Post { .. } => StepType::Post,
        StepKind::Split { .. } => StepType::Split,
        StepKind::Join {} => StepType::Join,
    };
    Some((kind, step.agent()))
}

/// Who did a step of the run: its agent, you for an approval, or what a Wait or a Post is. One
/// in neither the draft nor the saved workflow has nothing to name it by.
fn who(app: &App, kind: Option<(StepType, Option<AgentId>)>) -> String {
    match kind {
        Some((StepType::Approve, _)) => tr("Your approval"),
        Some((StepType::Ask | StepType::Decide, agent)) => {
            agent.and_then(|a| app.core.agent(a)).map_or_else(|| tr("No agent"), |a| a.name().to_string())
        }
        Some((kind @ (StepType::Wait | StepType::Post | StepType::Split | StepType::Join), _)) => {
            super::workflow_kinds::kind_words(kind).1
        }
        None => tr("No longer in this workflow"),
    }
}

/// The colour of what became of the run at a step: the ones that are going on or went wrong
/// stand out, the rest stay quiet. A Wait waiting is going on, as a step at work is.
fn outcome_ink(outcome: &StepOutcome, wait: bool, k: &Kit) -> rune::Color {
    match outcome {
        StepOutcome::Running => k.c.info.fg,
        StepOutcome::Waiting if wait => k.c.info.fg,
        StepOutcome::Waiting => k.c.warning.fg,
        StepOutcome::Failed { .. } => k.c.danger.fg,
        _ => k.c.text_muted,
    }
}

/// What became of the run at a step. A Wait says until when while it waits (`until`, the time
/// the run goes on), and that it waited once done.
fn outcome_word(outcome: &StepOutcome, wait: bool, until: Option<String>) -> String {
    match outcome {
        StepOutcome::Waiting if wait => match until {
            Some(time) => trf("Waiting until {time}", &[("time", &time)]),
            None => tr("Waiting"),
        },
        StepOutcome::Done if wait => tr("Waited"),
        StepOutcome::Running => tr("Working"),
        StepOutcome::Waiting => tr("Waiting for you"),
        StepOutcome::Done => tr("Done"),
        StepOutcome::Approved => tr("Approved"),
        StepOutcome::Decided { yes: true } => tr("Answered yes"),
        StepOutcome::Decided { yes: false } => tr("Answered no"),
        StepOutcome::Rejected { note: Some(note) } if !note.trim().is_empty() => {
            trf("Rejected: “{note}”", &[("note", note.trim())])
        }
        StepOutcome::Rejected { .. } => tr("Rejected"),
        StepOutcome::Failed { why } => trf("Failed: {why}", &[("why", why)]),
        StepOutcome::Stopped => tr("Stopped"),
        StepOutcome::Unknown => "—".to_string(),
    }
}

/// The number of the step a run was started at by hand, when it wasn't the first: as it was
/// numbered then, else as the draft numbers it now.
pub(super) fn start_number(app: &App, run: &Run) -> Option<usize> {
    let step = run.from_step?;
    run.path.first().map(|s| s.number).or_else(|| {
        app.workflow_editor.steps.iter().position(|s| s.id == step).and_then(|i| app.workflow_editor.number(i))
    })
}

/// The first `{{trigger.…}}` field a step from `from` on reads, going every way the steps lead.
fn reached_field(app: &App, from: StepId) -> Option<String> {
    let editor = &app.workflow_editor;
    let mut todo: Vec<usize> = editor.steps.iter().position(|s| s.id == from).into_iter().collect();
    let mut seen = Vec::new();
    while let Some(i) = todo.pop() {
        if seen.contains(&i) {
            continue;
        }
        seen.push(i);
        let step = &editor.steps[i];
        if let Some(name) = field_names(&step.text.text).into_iter().find(|n| n.starts_with("trigger.")) {
            return Some(name);
        }
        todo.extend(step.next.into_iter().chain(step.branch).chain(step.also.iter().flatten().copied()));
    }
    None
}

/// The row before a run's steps: what started it, and when. Pressing one started by GitHub opens
/// the issue or pull request.
fn start_row(app: &App, run: &Run, k: &Kit) -> El {
    let summary = run.event.as_ref().map(|e| e.summary.trim()).unwrap_or_default();
    let from = start_number(app, run).filter(|_| run.trigger == RunTrigger::Manual);
    let title = match run.trigger {
        RunTrigger::Manual if from.is_some() => {
            trf("Started at step {number} by hand", &[("number", &from.map(|n| n.to_string()).unwrap_or_default())])
        }
        RunTrigger::GitHub if summary.is_empty() => tr("Started by GitHub"),
        RunTrigger::GitHub => trf("Started by GitHub: {summary}", &[("summary", summary)]),
        RunTrigger::Webhook if summary.is_empty() => tr("Started by a webhook"),
        RunTrigger::Webhook => trf("Started by a webhook: {summary}", &[("summary", summary)]),
        RunTrigger::Manual => tr("Started by hand"),
        RunTrigger::Schedule => tr("Started on schedule"),
        RunTrigger::Unknown => tr("Started some other way"),
    };
    let time = super::time::clock(run.started_at);
    let key = format!("workflow-path-{}-start", run.id.0);
    let url = run
        .event
        .as_ref()
        .filter(|_| run.trigger == RunTrigger::GitHub)
        .and_then(|e| e.fields.get("url"))
        .filter(|u| u.starts_with("https://"))
        .cloned();
    let words =
        text(title.clone()).font(k.ty.small_medium).color(if url.is_some() { k.c.text_accent } else { k.c.text_base });
    let words = if url.is_some() { words.key(format!("{key}-link")) } else { words };
    let line = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(words.truncate().shrink())
        .child(spacer())
        .child(text(time.clone()).font(k.ty.small).color(k.c.text_faint));
    let mut item = col().key(key.clone()).w_full().gap(2.0).px(8.0).py(6.0).radius(style::R_ROW).child(line);
    // A run by hand of steps that read a trigger's fields had none to read.
    let reads_fields = || {
        app.workflow_editor.steps.iter().any(|s| field_names(&s.text.text).iter().any(|n| n.starts_with("trigger.")))
    };
    // Started part-way into a workflow GitHub or a webhook starts: what its steps read from them
    // is empty.
    let started_by = app.core.workflow(run.workflow).and_then(|w| w.spec.trigger.as_ref());
    let empty_field = run
        .from_step
        .filter(|_| from.is_some() && matches!(started_by, Some(Trigger::GitHub { .. } | Trigger::Webhook {})))
        .and_then(|step| reached_field(app, step));
    if let Some(field) = empty_field {
        let field = format!("{{{{{field}}}}}");
        item = item.child(
            text(trf("Trigger fields such as {field} are empty in this run.", &[("field", &field)]))
                .key(format!("{key}-note"))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .w_full(),
        );
    } else if run.trigger == RunTrigger::Manual && reads_fields() {
        item = item.child(
            text(tr("Run by hand: its trigger fields were empty."))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .w_full(),
        );
    }
    match url {
        Some(url) => item
            .role("link")
            .label(trf("{title}, {time}", &[("title", &title), ("time", &time)]))
            .focusable(true)
            .hover(style::hovered(k))
            .on_press_tx(move |s: &mut App, tx| s.open_link(&url, tx)),
        None => item,
    }
}

/// The run's steps, one row each: "Step 2 · Dato" and when it started, then what became of it.
/// A step on a line running at once has the line's letter after its number: "Step 3B · Eka".
/// Pressing one selects its card. Nothing for a run from before paths were kept.
pub(super) fn list(app: &App, run: &Run, k: &Kit) -> Option<El> {
    if run.path.is_empty() {
        return None;
    }
    let mut list = col().key(format!("workflow-path-{}", run.id.0)).w_full().gap(0.0).child(start_row(app, run, k));
    let last = run.path.len() - 1;
    let threads = run.live_threads();
    for (n, step) in run.path.iter().enumerate() {
        let at = card(app, step);
        let kind = kind_of(app, at, step);
        let who = who(app, kind);
        let wait = matches!(kind, Some((StepType::Wait, _)));
        // Only a step a line is on now can be waiting for its time.
        let until = match threads.iter().find(|t| t.id == step.thread && t.step_id == step.step) {
            Some(thread) => thread.resume_at.filter(|_| step.outcome.is_open()),
            None => run.resume_at.filter(|_| n == last && run.threads.is_empty()),
        };
        let until = until.map(|at| super::time::until(at, Timestamp::now()));
        let outcome = outcome_word(&step.outcome, wait, until);
        let time = super::time::clock(step.started_at);
        let letter = line_letter(step.thread).map(String::from).unwrap_or_default();
        let number = format!("{}{letter}", step.number);
        let key = format!("workflow-path-{}-{n}", run.id.0);
        let title = trf("Step {number} · {who}", &[("number", &number), ("who", &who)]);
        let line = row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                text(title).key(format!("{key}-who")).font(k.ty.small_medium).color(k.c.text_base).truncate().shrink(),
            )
            .child(spacer())
            .child(text(time.clone()).font(k.ty.small).color(k.c.text_faint));
        let mut item =
            col().key(key).w_full().gap(2.0).px(8.0).py(6.0).radius(style::R_ROW).child(line).child(
                text(outcome.clone()).font(k.ty.small).color(outcome_ink(&step.outcome, wait, k)).wrap().w_full(),
            );
        if let Some(i) = at {
            let label = trf(
                "Step {number}, {who}: {outcome}, {time}",
                &[("number", &number), ("who", &who), ("outcome", &outcome), ("time", &time)],
            );
            item = item
                .role("button")
                .label(label)
                .focusable(true)
                .hover(style::hovered(k))
                .on_press(move |s: &mut App| s.show_path_step(i));
        }
        list = list.child(item);
    }
    Some(list)
}

#[cfg(test)]
mod tests {
    use rtveli_core::model::StepOutcome;

    use super::outcome_word;

    #[test]
    fn a_wait_says_until_when_and_then_that_it_waited() {
        let until = Some("09:12".to_string());
        assert_eq!(outcome_word(&StepOutcome::Waiting, true, until.clone()), "Waiting until 09:12");
        assert_eq!(outcome_word(&StepOutcome::Done, true, None), "Waited");
        assert_eq!(outcome_word(&StepOutcome::Waiting, false, until), "Waiting for you", "an approval");
        assert_eq!(outcome_word(&StepOutcome::Done, false, None), "Done", "a post, or an agent's step");
        assert_eq!(outcome_word(&StepOutcome::Decided { yes: true }, false, None), "Answered yes");
        assert_eq!(outcome_word(&StepOutcome::Decided { yes: false }, false, None), "Answered no");
    }
}
