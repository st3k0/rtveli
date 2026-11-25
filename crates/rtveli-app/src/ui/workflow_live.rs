//! How the run the canvas shows stands at its cards: an agent at work, an approval waiting for
//! you with Approve and Reject on its card, a Wait waiting, lines arrived at their Wait for all,
//! or where a past run ended. While lines run at once, each line's card is marked.

use rtveli_core::model::{RunStatus, ThreadStatus, Timestamp, line_letter};
use rtveli_i18n::{tr, trf};
use rune::{Color, El, icon, row, text};
use rune_kit::Kit;

use super::workflow_kinds as kinds;
use super::{avatar, icons, style};
use crate::app::{App, ApprovalAt, StepFields, StepType};

const CHIP_H: f32 = 20.0;

/// How the run the canvas shows stands at a card.
#[derive(Clone, Copy)]
pub(super) enum RunMark {
    /// The step's agent is at work on it.
    Working,
    /// The approval waits for you, on the run's line `thread` (0 outside a Run at once).
    Waiting(ApprovalAt, u32),
    /// A Wait waits, until this time.
    Until(Timestamp),
    /// Lines wait at their Wait for all: how many are here, of how many.
    Arrived(usize, usize),
    /// A past run ended here: failed, rejected or stopped.
    Ended(RunStatus),
}

impl RunMark {
    /// What its chip says.
    pub(super) fn word(self) -> String {
        match self {
            RunMark::Working => tr("Working"),
            RunMark::Waiting(..) => tr("Waiting for you"),
            RunMark::Until(at) => trf("Waiting until {time}", &[("time", &super::time::until(at, Timestamp::now()))]),
            RunMark::Arrived(arrived, count) => {
                trf("{arrived} of {count} here", &[("arrived", &arrived.to_string()), ("count", &count.to_string())])
            }
            RunMark::Ended(RunStatus::Failed) => tr("Failed here"),
            RunMark::Ended(RunStatus::Rejected) => tr("Rejected here"),
            RunMark::Ended(_) => tr("Stopped here"),
        }
    }

    /// The ring's colour, and the chip's fill and ink.
    pub(super) fn colors(self, k: &Kit) -> (Color, Color, Color) {
        match self {
            RunMark::Working | RunMark::Until(_) | RunMark::Arrived(..) => (k.c.info.fg, k.c.info.bg, k.c.info.fg),
            RunMark::Waiting(..) => (k.c.warning.fg, k.c.warning.bg, k.c.warning.fg),
            RunMark::Ended(RunStatus::Failed) => (k.c.danger.fg, k.c.danger.bg, k.c.danger.fg),
            RunMark::Ended(_) => (k.c.text_muted, style::bubble(k), k.c.text_muted),
        }
    }
}

/// The cards the shown run is at, and how it stands at each: every line's card while the run
/// goes on (working, waiting, or arrived at its Wait for all), where a past one picked in the
/// panel ended. A run that finished marks nothing.
pub(super) fn marked(app: &App) -> Vec<(usize, RunMark)> {
    let Some((run, past)) = app.shown_run() else { return Vec::new() };
    if past {
        let ended = matches!(run.status, RunStatus::Failed | RunStatus::Rejected | RunStatus::Cancelled);
        return app
            .run_card(run)
            .filter(|_| ended)
            .map(|card| (card, RunMark::Ended(run.status)))
            .into_iter()
            .collect();
    }
    let threads = run.live_threads();
    let lines = threads.iter().filter(|t| t.id > 0).count();
    let arrived = threads.iter().filter(|t| t.status == ThreadStatus::Arrived).count();
    let mut out: Vec<(usize, RunMark)> = Vec::new();
    for thread in &threads {
        let Some(card) = app.thread_card(thread) else { continue };
        let waits = app.workflow_editor.steps.get(card).is_some_and(|s| s.kind == StepType::Wait);
        let mark = match thread.status {
            ThreadStatus::Running => match thread.resume_at.filter(|_| waits) {
                Some(at) => RunMark::Until(at),
                None => RunMark::Working,
            },
            ThreadStatus::AwaitingApproval => {
                RunMark::Waiting(app.approval_at(run.id, Some(thread.step_id)), thread.id)
            }
            ThreadStatus::Arrived => RunMark::Arrived(arrived, lines),
        };
        // The lines arrived at one Wait for all share its mark.
        if !out.iter().any(|&(c, _)| c == card) {
            out.push((card, mark));
        }
    }
    out
}

/// The run's state at the head of its card, in place of the step's kind.
pub(super) fn run_chip(app: &App, mark: RunMark, step: &StepFields, key: String, k: &Kit) -> El {
    let (_, fill, ink) = mark.colors(k);
    let face = match (mark, step.agent) {
        (RunMark::Working, Some(agent)) => Some(avatar::agent(app, agent, style::FACE_INLINE)),
        (RunMark::Working, None) => Some(style::icon_tile(&icons::BOT, style::FACE_INLINE, k)),
        (RunMark::Waiting(..), _) => Some(avatar::you(style::FACE_INLINE, k)),
        (RunMark::Until(_) | RunMark::Arrived(..) | RunMark::Ended(_), _) => None,
    };
    let mut chip = row()
        .key(key)
        .h(CHIP_H)
        .pl(if face.is_some() { 2.0 } else { 6.0 })
        .pr(6.0)
        .gap(4.0)
        .radius(CHIP_H / 2.0)
        .fill(fill)
        .center_y();
    if let Some(face) = face {
        chip = chip.child(face);
    }
    match mark {
        RunMark::Until(_) => chip = chip.child(icon(&icons::CLOCK, 12.0).color(ink)),
        RunMark::Arrived(..) => chip = chip.child(icon(&icons::MERGE, 12.0).color(ink)),
        _ => {}
    }
    chip = chip.child(text(mark.word()).font(k.ty.small_medium).color(ink));
    if matches!(mark, RunMark::Working) {
        chip = chip.child(rune_kit::Spinner::new().size(11.0).color(k.c.info.fg).build(k));
    }
    chip
}

/// What a waiting approval's keys end in: the run, and for a line of a Run at once its letter,
/// so two lines' approvals each have their own.
fn approval_suffix((run, _): ApprovalAt, thread: u32) -> String {
    match line_letter(thread) {
        Some(letter) => format!("{}-{}", run.0, letter.to_ascii_lowercase()),
        None => run.0.to_string(),
    }
}

/// A waiting approval's card below its head: the question, then Approve and Reject; or what
/// should change, while a rejection is written.
pub(super) fn waiting_rows(app: &App, at: ApprovalAt, thread: u32, line: &str, k: &Kit) -> Vec<El> {
    let id = approval_suffix(at, thread);
    if app.is_rejecting(at) {
        let [note, send, cancel] = ["note", "send", "cancel"].map(|part| format!("canvas-reject-{part}-{id}"));
        let row = super::message::reject_row(app, at, [note, send, cancel, format!("canvas-reject-{id}")], k);
        return vec![row.mt(style::S)];
    }
    let question = kinds::first_line(line, tr("No instructions yet"), k)
        .font(k.ty.small)
        .color(k.c.text_base)
        .truncate()
        .w_full()
        .mt(style::S);
    let keys = [format!("canvas-approve-{id}"), format!("canvas-reject-{id}")];
    let buttons = super::message::approve_buttons(app, at, keys, k).mt(style::S);
    vec![question, buttons]
}
