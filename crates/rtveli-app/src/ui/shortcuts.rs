//! The shortcut sheet (⌘/): every key the window answers, over everything else.

use rtveli_i18n::tr;
use rune::{El, ScrollSpec, col, row, text};
use rune_kit::{Dialog, Kit, ScrollBar};

use crate::app::{App, DICTATION, SHORTCUTS};

pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    if !app.shortcuts {
        return Vec::new();
    }
    // A sheet over the window: solid, whatever its Transparency.
    let k = &super::style::solid(k);
    let mut list = col().key("shortcut-list").w_full().gap(2.0).px(6.0).pb(10.0);
    for (i, (keys, what)) in SHORTCUTS.iter().chain(DICTATION.iter()).enumerate() {
        let keys = self::keys(&tr(keys));
        list = list.child(
            row()
                .key(format!("shortcut-{i}"))
                .w_full()
                .gap(16.0)
                .px(10.0)
                .py(7.0)
                .center_y()
                .child(row().w(110.0).child(super::style::keycap(keys, k)))
                .child(text(tr(what)).font(k.ty.small).color(k.c.text_muted).wrap().grow(1.0).shrink()),
        );
    }
    let mut layer = Vec::new();
    Dialog::new("shortcuts", tr("Keyboard shortcuts"))
        .open(true)
        .fit()
        .width(super::style::DIALOG)
        .close_label(tr("Close"))
        .on_close(App::close_shortcuts)
        .child(
            col()
                .key("shortcut-scroll")
                .w_full()
                .child(list)
                .scroll(ScrollSpec { stick_bottom: false })
                .shrink()
                .min_h(0.0)
                .max_h(460.0)
                .scroll_bar(k),
        )
        .build(k, &mut layer);
    layer
}

/// Keys as this computer names them: "⌘" reads "Ctrl+" off macOS, "⇧" "Shift+" and "⌥" "Alt+".
pub fn keys(keys: &str) -> String {
    if cfg!(target_os = "macos") {
        keys.to_string()
    } else {
        keys.replace('⌘', "Ctrl+").replace('⇧', "Shift+").replace('⌥', "Alt+")
    }
}
