//! A small menu that drops from a button: the rail's + and the top bar's workspace. Its rows
//! carry keys of their own (`new-agent`, `workspace-settings`), so they can be found and pressed.

use rune::{El, Icon, Tx, col, icon, row, text};
use rune_kit::{Kit, Placement, popover, scrim};

use crate::app::App;

/// The scrim that closes the menu on a press outside it, and the menu beside `anchor`. While
/// it's open the menu holds the keyboard: the arrows move among its rows, Escape closes it, and
/// focus goes back to the button it dropped from.
pub fn overlays(key: &str, anchor: &str, placement: Placement, close: fn(&mut App), rows: Vec<El>, k: &Kit) -> Vec<El> {
    let panel = col().key(key.to_string()).role("menu").focus_group().min_w(220.0).padding(4.0).gap(1.0).children(rows);
    let surface = popover::raised(k, panel, 12.0).focus_return(anchor.to_string()).modal(true, close);
    vec![scrim(format!("{key}-scrim"), close), popover::anchored(k, surface, anchor, placement, 6.0)]
}

/// A row that does something, then closes the menu.
pub fn item(key: &str, glyph: &'static Icon, label: String, press: impl Fn(&mut App) + 'static, k: &Kit) -> El {
    base(key, glyph, label, k).on_press(press)
}

/// A row whose action needs the clipboard or another effect.
pub fn item_tx(
    key: &str,
    glyph: &'static Icon,
    label: String,
    press: impl Fn(&mut App, &mut Tx) + 'static,
    k: &Kit,
) -> El {
    base(key, glyph, label, k).on_press_tx(press)
}

fn base(key: &str, glyph: &'static Icon, label: String, k: &Kit) -> El {
    let line = row()
        .key(key.to_string())
        .role("menuitem")
        .label(label.clone())
        .focusable(true)
        .w_full()
        .h(32.0)
        .px(10.0)
        .gap(10.0)
        .radius(8.0)
        .center_y()
        .child(icon(glyph, 15.0).color(k.c.text_muted))
        .child(text(label).font(k.ty.ui).color(k.c.text_base).truncate().grow(1.0).shrink());
    k.interactive(line)
}

/// A muted line at the top of a menu: what it's about.
pub fn caption(title: String, detail: Option<String>, k: &Kit) -> El {
    let mut out = col()
        .w_full()
        .px(10.0)
        .pt(6.0)
        .pb(6.0)
        .gap(2.0)
        .child(text(title).font(k.ty.small_medium).color(k.c.text_base).truncate());
    if let Some(detail) = detail {
        out = out.child(text(detail).font(k.ty.small).color(k.c.text_muted).wrap().w_full());
    }
    out
}

pub fn divider(k: &Kit) -> El {
    rune::el().w_full().h(1.0).my(3.0).fill(k.c.border_weak)
}
