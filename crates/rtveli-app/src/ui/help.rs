//! The rail's help menu, and the What's new sheet it opens.

use rtveli_i18n::{tr, trf};
use rune::{El, ScrollSpec, col};
use rune_kit::{Dialog, Kit, Markdown, Menu, MenuItem, Placement, ScrollBar};

use super::{icons, style};
use crate::app::App;

/// The help menu, while open, beside the rail's ?.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    let mut out = Vec::new();
    if app.help_menu {
        let mut menu = Menu::new("help").label(tr("Help")).open(true).min_width(style::MENU);
        // A version that's ready comes first, for as long as it waits.
        if let Some(version) = app.update_ready() {
            menu = menu
                .item(
                    MenuItem::new(tr("Restart to update"))
                        .key("help-update")
                        .icon(&icons::DOWNLOAD)
                        .description(trf("Rtveli {version} is ready", &[("version", version)]))
                        .on_select(App::restart_to_update),
                )
                .separator();
        }
        let menu = menu
            .item(
                MenuItem::new(tr("Keyboard shortcuts"))
                    .key("help-shortcuts")
                    .icon(&icons::TYPE)
                    .on_select(App::show_shortcuts),
            )
            .item(
                MenuItem::new(tr("Documentation"))
                    .key("help-docs")
                    .icon(&icons::BOOK_OPEN)
                    .on_select_tx(App::open_docs),
            )
            .item(
                MenuItem::new(tr("Report a problem"))
                    .key("help-report")
                    .icon(&icons::BUG)
                    .on_select_tx(App::report_problem),
            )
            .separator()
            .item(
                MenuItem::new(tr("What's new")).key("help-whats-new").icon(&icons::GIFT).on_select(App::open_whats_new),
            )
            .on_close(App::close_help_menu);
        out.extend(style::menu_layer(menu, Placement::Right, k));
    }
    if app.whats_new {
        out.extend(whats_new(k));
    }
    out
}

/// What changed lately, as a sheet over everything, like the shortcuts.
fn whats_new(k: &Kit) -> Vec<El> {
    // A sheet over the window: solid, whatever its Transparency.
    let k = &style::solid(k);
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
