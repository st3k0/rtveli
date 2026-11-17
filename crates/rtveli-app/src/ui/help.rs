//! The rail's help menu, and the What's new sheet it opens.

use rtveli_i18n::tr;
use rune::{El, ScrollSpec, col, el, row, text};
use rune_kit::{Kit, Markdown, Placement, popover};

use super::{icons, popmenu, style};
use crate::app::App;

/// The help menu, while open, beside the rail's ?.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    let mut out = Vec::new();
    if app.help_menu {
        let rows = vec![
            popmenu::item("help-shortcuts", &icons::TYPE, tr("Keyboard shortcuts"), App::show_shortcuts, k),
            popmenu::item_tx("help-docs", &icons::BOOK_OPEN, tr("Documentation"), App::open_docs, k),
            popmenu::item_tx("help-report", &icons::BUG, tr("Report a problem"), App::report_problem, k),
            popmenu::divider(k),
            popmenu::item("help-whats-new", &icons::GIFT, tr("What's new"), App::open_whats_new, k),
        ];
        out.extend(popmenu::overlays("help", "rail-help", Placement::Right, App::close_help_menu, rows, k));
    }
    if app.whats_new {
        out.extend(whats_new(k));
    }
    out
}

/// What changed lately, as a sheet over everything, like the shortcuts.
fn whats_new(k: &Kit) -> Vec<El> {
    let body = Markdown::new(crate::app::help::WHATS_NEW.to_string()).style(super::markdown_style(k)).build(k);
    let panel = col()
        .key("whats-new")
        .role("dialog")
        .label(tr("What's new"))
        .w_full()
        .max_w(style::DIALOG)
        .child(
            row()
                .w_full()
                .px(style::L)
                .py(style::M)
                .gap(style::S)
                .center_y()
                .child(rune::icon(&icons::GIFT, 16.0).color(k.c.icon_accent))
                .child(text(tr("What's new")).font(k.ty.ui_medium).color(k.c.text_base)),
        )
        .child(style::separator(k))
        .child(
            col()
                .w_full()
                .child(col().w_full().px(style::L).py(style::M).child(body))
                .scroll(ScrollSpec { stick_bottom: false })
                .max_h(520.0),
        )
        .modal(true, App::close_whats_new)
        .modal_click_outside(true);
    vec![
        el().key("whats-new-scrim").absolute(0.0, 0.0).w_full().h_full().fill(k.alpha(k.c.black, 0.4)).a11y_hidden(),
        col()
            .key("whats-new-layer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(style::L)
            .pt(72.0)
            .items_center()
            .child(popover::raised(k, panel, style::R_CARD)),
    ]
}
