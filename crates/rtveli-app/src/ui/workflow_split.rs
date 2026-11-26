//! A Run at once and its Wait for all on the canvas and in the panel: what their cards say, the
//! letter on each of the lines leaving a Run at once, and their fields in the panel.

use rtveli_core::model::{MAX_LINES, line_letter};
use rtveli_i18n::{tr, trf, trn};
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit};

use super::{icons, style};
use crate::app::workflow_canvas::CHIP_GAP;
use crate::app::{App, Node, StepType, WorkflowEditor};

const CHIP_H: f32 = 20.0;

/// "2 lines run at the same time".
fn count_words(count: usize) -> String {
    trn(
        count as u64,
        "{count} line runs at the same time",
        "{count} lines run at the same time",
        &[("count", &count.to_string())],
    )
}

/// What a Run at once's or a Wait for all's card says under its head, in place of who does the
/// step and what: how many lines run at once, or that the run goes on once they're all here.
/// `None` for another kind.
pub(super) fn rows(editor: &WorkflowEditor, i: usize, k: &Kit) -> Option<El> {
    match editor.steps.get(i)?.kind {
        StepType::Split => Some(about(count_words(editor.line_count(Node::Step(i))), k)),
        StepType::Join => Some(note(tr("Goes on once every line has arrived."), k)),
        _ => None,
    }
}

/// [`rows`] for a new step's card under the pointer.
pub(super) fn ghost_rows(kind: StepType, k: &Kit) -> Option<El> {
    match kind {
        StepType::Split => Some(about(count_words(2), k)),
        StepType::Join => Some(note(tr("Goes on once every line has arrived."), k)),
        _ => None,
    }
}

fn about(words: String, k: &Kit) -> El {
    text(words).font(k.ty.ui_medium).color(k.c.text_base).wrap().w_full().mt(style::S)
}

fn note(words: String, k: &Kit) -> El {
    text(words).font(k.ty.small).color(k.c.text_muted).wrap().w_full().mt(style::S)
}

/// The letter of each line leaving a Run at once, on the line just under its port, as the run's
/// steps are marked in the panel.
pub(super) fn line_chips(editor: &WorkflowEditor, i: usize, k: &Kit) -> Vec<El> {
    let Some(step) = editor.steps.get(i).filter(|s| s.kind == StepType::Split) else { return Vec::new() };
    let node = Node::Step(i);
    (0..editor.line_count(node))
        .filter_map(|line| {
            let letter = line_letter(line as u32 + 1)?;
            let [x, y] = editor.out_port_at(node, line);
            let chip = row()
                .key(format!("workflow-step-{}-line-{line}-label", step.serial))
                .absolute(x - CHIP_H / 2.0, y + CHIP_GAP)
                .size(CHIP_H, CHIP_H)
                .radius(CHIP_H / 2.0)
                .fill(k.c.surface_raised)
                .border(1.0, k.c.border_weak)
                .center()
                .child(text(letter.to_string()).font(k.ty.small_medium).color(k.c.text_muted));
            Some(chip)
        })
        .collect()
}

/// What a Run at once's port for `line` says to a screen reader; `None` for another card's.
pub(super) fn port_label(editor: &WorkflowEditor, node: Node, line: usize) -> Option<String> {
    let Node::Step(i) = node else { return None };
    editor.steps.get(i).filter(|s| s.kind == StepType::Split)?;
    let letter = line_letter(line as u32 + 1)?;
    Some(trf("Connect line {line} to its first step", &[("line", &letter.to_string())]))
}

/// A Run at once's or a Wait for all's own fields in the panel; `None` for another kind. A Run
/// at once lists its lines, each with where it starts and a remove button while there are more
/// than two, then "Add a chain" while there are fewer than four.
pub(super) fn field(app: &App, i: usize, k: &Kit) -> Option<El> {
    let editor = &app.workflow_editor;
    match editor.steps.get(i)?.kind {
        StepType::Split => {}
        StepType::Join => {
            return Some(
                text(tr("Goes on once every line has arrived."))
                    .key("join-note")
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .wrap()
                    .w_full(),
            );
        }
        _ => return None,
    }
    let lines = editor.lines_of(i);
    let join = editor.join_of(i);
    let mut list = col().key("split-lines").w_full().gap(2.0);
    for (line, start) in lines.iter().enumerate() {
        let letter = line_letter(line as u32 + 1).map(String::from).unwrap_or_default();
        let starts = match *start {
            Some(j) if Some(j) == join => tr("Wait for all"),
            Some(j) => super::workflow_editor::next_label(app, j),
            None => tr("Not connected"),
        };
        let badge = row()
            .size(CHIP_H, CHIP_H)
            .radius(CHIP_H / 2.0)
            .fill(style::bubble(k))
            .center()
            .child(text(letter.clone()).font(k.ty.small_medium).color(k.c.text_muted));
        let mut item = row()
            .key(format!("split-line-{line}"))
            .w_full()
            .min_h(32.0)
            .px(style::S)
            .gap(10.0)
            .center_y()
            .child(badge)
            .child(text(starts).font(k.ty.ui).color(k.c.text_base).truncate().grow(1.0).shrink());
        if lines.len() > 2 {
            item = item.child(
                IconButton::new(&icons::X)
                    .variant(IconButtonVariant::GhostMuted)
                    .label(tr("Remove this chain"))
                    .help(tr("Remove this chain"))
                    .on_press(move |s: &mut App| s.remove_chain(i, line))
                    .build(k)
                    .key(format!("split-remove-{line}")),
            );
        }
        list = list.child(item);
    }
    let mut group = col()
        .w_full()
        .gap(8.0)
        .child(text(count_words(lines.len())).key("split-count").font(k.ty.ui_medium).color(k.c.text_base))
        .child(list);
    if lines.len() < MAX_LINES {
        group = group.child(
            row().child(
                Button::new(tr("Add a chain"))
                    .variant(ButtonVariant::Neutral)
                    .icon(&icons::PLUS)
                    .on_press(move |s: &mut App| s.add_chain(i))
                    .build(k)
                    .key("split-add"),
            ),
        );
    }
    let hint = tr("Steps on each line run at the same time. They meet at Wait for all.");
    Some(group.child(text(hint).font(k.ty.small).color(k.c.text_muted).wrap().w_full()))
}
