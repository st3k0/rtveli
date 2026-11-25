//! The rail's help menu, and the What's new sheet it opens.

use rtveli_i18n::tr;
use rune::{El, ScrollSpec, col};
use rune_kit::{Dialog, Kit, Markdown, Placement, ScrollBar};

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
    let mut layer = Vec::new();
    Dialog::new("whats-new", tr("What's new"))
        .open(true)
        .fit()
        .width(style::DIALOG)
        .close_label(tr("Close"))
        .on_close(App::close_whats_new)
        .child(
            col()
                .key("whats-new-scroll")
                .w_full()
                // Padded inside what scrolls, so the end keeps its margin.
                .child(col().w_full().px(style::L).pb(style::L).child(body))
                .scroll(ScrollSpec { stick_bottom: false })
                .shrink()
                .min_h(0.0)
                .max_h(520.0)
                .scroll_bar(k),
        )
        .build(k, &mut layer);
    layer
}
