//! The pill in the canvas's top-right corner about a run: the past run picked in the panel, or
//! where the run going on now is when its card is out of view.

use rtveli_core::model::Run;
use rtveli_i18n::tr;
use rune::{Color, El, el, icon, text};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit};

use super::workflow_canvas::pill;
use super::workflow_editor::{run_color, run_when};
use super::{icons, style};
use crate::app::App;

/// A past run picked in the panel, over the canvas's corner, so it's clear what the canvas marks
/// even with the panel closed: its dot, when it started, and X to stop showing it.
pub(super) fn past(app: &App, run: &Run, k: &Kit) -> El {
    pill(k)
        .key("workflow-run-pill")
        .pl(style::M)
        .pr(2.0)
        .gap(8.0)
        .child(el().size(7.0, 7.0).radius(3.5).fill(run_color(run.status, k)))
        .child(text(run_when(app, run)).font(k.ty.small).color(k.c.text_base))
        .child(
            IconButton::new(&icons::X)
                .variant(IconButtonVariant::GhostMuted)
                .label(tr("Stop showing this run"))
                .help(tr("Stop showing this run"))
                .on_press(App::clear_workflow_run)
                .build(k)
                .key("workflow-run-clear"),
        )
}

/// The run going on now is at a card out of view: its dot (or a clock while a Wait waits), how
/// it stands, in `ink`, and Show to bring the card into the middle.
pub(super) fn show(word: String, ink: Color, clock: bool, k: &Kit) -> El {
    let mark = if clock { icon(&icons::CLOCK, 12.0).color(ink) } else { el().size(7.0, 7.0).radius(3.5).fill(ink) };
    pill(k)
        .key("workflow-run-where")
        .pl(style::M)
        .pr(2.0)
        .gap(8.0)
        .child(mark)
        .child(text(word).font(k.ty.small).color(k.c.text_base))
        .child(
            Button::new(tr("Show"))
                .variant(ButtonVariant::Ghost)
                .on_press(App::show_run_card)
                .build(k)
                .key("workflow-run-show"),
        )
}
