//! The shortcut sheet (⌘/): every key the window answers, over everything else.

use rtveli_i18n::tr;
use rune::{El, ScrollSpec, col, el, row, text};
use rune_kit::{Kit, popover};

use crate::app::{App, SHORTCUTS};

pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    if !app.shortcuts {
        return Vec::new();
    }
    let mac = cfg!(target_os = "macos");
    let mut list = col().key("shortcut-list").w_full().gap(2.0).padding(6.0);
    for (i, (keys, what)) in SHORTCUTS.iter().enumerate() {
        let keys = tr(keys);
        let keys =
            if mac { keys } else { keys.replace('⌘', "Ctrl+").replace('⇧', "Shift+").replace('⌥', "Alt+") };
        list = list.child(
            row()
                .key(format!("shortcut-{i}"))
                .w_full()
                .gap(16.0)
                .px(10.0)
                .py(7.0)
                .center_y()
                .child(
                    row().w(110.0).child(
                        text(keys)
                            .font(k.ty.small_medium)
                            .color(k.c.text_base)
                            .px(7.0)
                            .py(2.0)
                            .radius(6.0)
                            .fill(super::tone(k, 0.08)),
                    ),
                )
                .child(text(tr(what)).font(k.ty.small).color(k.c.text_muted).wrap().grow(1.0).shrink()),
        );
    }
    let panel = col()
        .key("shortcuts")
        .role("dialog")
        .label(tr("Keyboard shortcuts"))
        .w_full()
        .max_w(560.0)
        .child(
            row()
                .w_full()
                .px(16.0)
                .py(12.0)
                .child(text(tr("Keyboard shortcuts")).font(k.ty.ui_medium).color(k.c.text_base)),
        )
        .child(el().w_full().h(1.0).fill(k.c.border_weak))
        .child(col().w_full().child(list).scroll(ScrollSpec { stick_bottom: false }).max_h(460.0))
        .modal(true, App::close_shortcuts)
        .modal_click_outside(true);
    vec![
        el().key("shortcuts-scrim").absolute(0.0, 0.0).w_full().h_full().fill(k.alpha(k.c.black, 0.4)).a11y_hidden(),
        col()
            .key("shortcuts-layer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(16.0)
            .pt(72.0)
            .items_center()
            .child(popover::raised(k, panel, 12.0)),
    ]
}
