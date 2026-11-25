//! The canvas's palette of steps to add: a chip for each kind when the canvas is wide enough
//! for them all, else one "Add a step" chip with a menu of them. Press one to add its step after
//! the last, or drag it where the step goes.

use rtveli_i18n::tr;
use rune::{El, Key, col, icon, row, text};
use rune_kit::{Kit, Placement, popover, scrim};

use super::workflow_canvas::pill;
use super::workflow_kinds::kind_words;
use super::{icons, style};
use crate::app::{App, CanvasDrag, StepType};

/// The narrowest canvas the chips show on, however short their words.
const MIN_WIDE: f32 = 640.0;

/// Whether every kind's chip fits across a canvas `width` points wide, by their measured words.
/// Before the canvas is laid out they're taken to fit.
pub(super) fn fits(width: f32, k: &Kit) -> bool {
    // Each chip: its padding, a 14pt icon, the gap after it, its words and its edge.
    let chips: f32 = StepType::PALETTE
        .iter()
        .map(|&kind| rune::text::measure(&kind_words(kind).1, &[], k.ty.small_medium, None).0)
        .map(|words| 2.0 * style::M + 14.0 + 6.0 + words + 2.0)
        .sum();
    let needed = chips + 4.0 * style::S + 2.0 * style::M;
    width <= 0.0 || width >= needed.max(MIN_WIDE)
}

/// The palette, in the canvas's top-left corner: every kind's chip when `wide`, else "Add a step".
pub(super) fn palette(app: &App, wide: bool, k: &Kit) -> El {
    let palette =
        row().key("workflow-palette").gap(style::S).on_drawn_layout(move |s: &mut App, r| s.palette_drawn(r, wide));
    if !wide {
        return palette.child(add_chip(app, k));
    }
    StepType::PALETTE.into_iter().fold(palette, |palette, kind| palette.child(chip(kind, k)))
}

/// A kind's chip.
fn chip(kind: StepType, k: &Kit) -> El {
    let (glyph, word) = kind_words(kind);
    pill(k)
        .key(format!("palette-{}", kind.word()))
        .role("button")
        .label(word.clone())
        .focusable(true)
        .px(style::M)
        .gap(6.0)
        .hover(k.c.text_base.alpha(0.04))
        .child(icon(glyph, 14.0).color(k.c.icon_muted))
        .child(text(word).font(k.ty.small_medium).color(k.c.text_base))
        .on_press(move |s: &mut App| s.add_canvas_step(kind))
        .on_drag(move |s: &mut App, d, tx| s.drag_new_step(kind, false, d, tx))
        .on_drawn_layout(move |s: &mut App, r| s.palette_chip_drawn(kind, r))
}

/// "Add a step", which opens the menu of kinds; ↓ opens it too.
fn add_chip(app: &App, k: &Kit) -> El {
    let word = tr("Add a step");
    let open = app.workflow_editor.add_menu;
    let chip = pill(k)
        .key("palette-add")
        .role("button")
        .label(word.clone())
        .focusable(true)
        .expanded(open)
        .px(style::M)
        .gap(6.0)
        .child(icon(&icons::PLUS, 14.0).color(k.c.icon_muted))
        .child(text(word).font(k.ty.small_medium).color(k.c.text_base))
        .child(icon(&icons::CHEVRON_DOWN, 12.0).color(k.c.icon_muted))
        .on_press(App::toggle_add_menu)
        .on_key(|s: &mut App, key, _| key.key == Key::Down && s.open_add_menu());
    if open { chip.fill(style::selected(k)) } else { chip.hover(k.c.text_base.alpha(0.04)) }
}

/// The "Add a step" menu, while open: under its chip, the kinds in the palette's order. A row
/// dragged out of it hides it while the step's ghost follows the pointer.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    if !app.add_step_menu_open() {
        return Vec::new();
    }
    let rows: Vec<El> = StepType::PALETTE.into_iter().map(|kind| menu_row(kind, k)).collect();
    let panel = col()
        .key("palette-add-menu")
        .role("menu")
        .focus_group()
        .min_w(200.0)
        .padding(4.0)
        .gap(1.0)
        .radius(style::R_CARD)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_weak)
        .children(rows);
    let dragging = matches!(app.workflow_editor.drag, Some(CanvasDrag::New { from_menu: true, .. }));
    let surface = style::float(panel).focus_return("palette-add").modal(true, App::close_add_menu);
    let surface = if dragging { surface.opacity(0.0) } else { surface };
    vec![
        scrim("palette-add-menu-scrim", App::close_add_menu),
        popover::anchored(k, surface, "palette-add", Placement::BottomStart, 4.0),
    ]
}

/// A kind in the menu: pressed, its step goes after the last; dragged, where it's dropped.
fn menu_row(kind: StepType, k: &Kit) -> El {
    let (glyph, word) = kind_words(kind);
    row()
        .key(format!("palette-add-{}", kind.word()))
        .role("menuitem")
        .label(word.clone())
        .focusable(true)
        .w_full()
        .h(32.0)
        .px(10.0)
        .gap(8.0)
        .radius(style::R_ROW)
        .center_y()
        .hover(style::hovered(k))
        .child(icon(glyph, 14.0).color(k.c.icon_muted))
        .child(text(word).font(k.ty.ui).color(k.c.text_base).truncate().grow(1.0).shrink())
        .on_press(move |s: &mut App| s.add_step_from_menu(kind))
        .on_drag(move |s: &mut App, d, tx| s.drag_new_step(kind, true, d, tx))
        .on_drawn_layout(move |s: &mut App, r| s.palette_chip_drawn(kind, r))
}
