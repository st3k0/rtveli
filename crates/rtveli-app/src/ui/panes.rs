//! The two side panes: the list beside the rail and the details beside the chat. Each folds
//! away from a button or a key (⇧⌘B, ⌥⌘I) and resizes by dragging its inner edge; a double
//! click on the edge puts the width back. In a narrow window the details float over the chat.

use rtveli_i18n::tr;
use rune::{Cursor, Drag, El, Phase, el};
use rune_kit::shell::PaneState;
use rune_kit::{IconButton, IconButtonVariant, Kit};

use super::icons;
use crate::app::App;

/// How wide the edge that resizes a pane is.
const GRIP: f32 = 6.0;
/// How far one arrow key, or a screen reader's increment, moves a pane's edge.
const GRIP_STEP: f32 = 8.0;

/// The button that folds the list away, or brings it back.
pub fn left_toggle(app: &App, k: &Kit) -> El {
    let label = if app.left.is_open() { tr("Hide the list (⇧⌘B)") } else { tr("Show the list (⇧⌘B)") };
    IconButton::new(&icons::PANEL_LEFT)
        .variant(IconButtonVariant::GhostMuted)
        .label(label.clone())
        .help(label)
        .on_press(App::toggle_left)
        .build(k)
        .key("toggle-left")
}

/// The button that shows or hides the details.
pub fn right_toggle(app: &App, k: &Kit) -> El {
    let label = if app.right_shown() { tr("Hide details (⌥⌘I)") } else { tr("Show details (⌥⌘I)") };
    IconButton::new(&icons::PANEL_RIGHT)
        .variant(IconButtonVariant::GhostMuted)
        .label(label.clone())
        .help(label)
        .on_press(App::toggle_right)
        .build(k)
        .key("toggle-right")
        .expanded(app.right_shown())
}

/// A pane `state.width()` wide holding `content`, with the edge that resizes it: on its right
/// for the list (`leading`), on its left for the details. `name` is what a screen reader calls
/// the edge.
pub fn docked(
    key: &str,
    name: String,
    state: &PaneState,
    access: fn(&mut App) -> &mut PaneState,
    leading: bool,
    content: El,
    k: &Kit,
) -> El {
    let grip = grip(key, name, state, access, leading, k);
    // The list sits on the window's colour beside the chat's card, whose own edge is the line;
    // the details divide from the chat inside the card.
    let line = if leading { k.c.border_weak.alpha(0.0) } else { k.c.border_weak };
    let border = el().w(1.0).h_full().fill(line);
    let body = el().w(state.width()).h_full().child(content);
    let pane = if leading {
        rune::row().h_full().child(body).child(border)
    } else {
        rune::row().h_full().child(border).child(body)
    };
    // The grip sits over the border, half on each side.
    let x = if leading { state.width() + 1.0 - GRIP / 2.0 } else { -GRIP / 2.0 + 0.5 };
    el().key(key.to_string()).h_full().child(pane).child(grip.absolute(x, 0.0))
}

/// The edge that resizes a pane: dragged, or as a splitter whose value is the pane's width, which
/// the arrow keys and a screen reader's increment and decrement step (as the kit's split view's
/// grip does).
fn grip(
    key: &str,
    name: String,
    state: &PaneState,
    access: fn(&mut App) -> &mut PaneState,
    leading: bool,
    k: &Kit,
) -> El {
    let sign = if leading { 1.0 } else { -1.0 };
    // A pane on the right widens as its edge moves left, so its edge runs from the right, as a
    // right-to-left slider does: Left widens it, and a screen reader's increment still does.
    let flow = if leading { rune::Direction::Ltr } else { rune::Direction::Rtl };
    el().key(format!("{key}-grip"))
        .dir(flow)
        .role("separator")
        .label(name)
        .range_value(f64::from(state.width()), f64::from(state.min_width()), f64::from(state.max_width()))
        .range_step(f64::from(GRIP_STEP))
        .focus_ring(2.0, 0.0, k.c.border_focus)
        .w(GRIP)
        .h_full()
        .cursor(Cursor::ResizeColumn)
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut rune::Tx| {
            let p = access(s);
            match d.phase {
                Phase::Down => d.data = p.width(),
                Phase::Move => {
                    tx.instant();
                    p.drag_to(d.data + sign * d.dx);
                }
                Phase::Up => {
                    if d.cancelled() {
                        p.set_width(d.data);
                        p.set_open(true);
                    }
                    s.keep_panes();
                }
            }
        })
        .on_double_press(move |s: &mut App| {
            access(s).reset_width();
            s.keep_panes();
        })
        .on_step(move |s: &mut App, steps, _| {
            let p = access(s);
            p.set_width(p.width() + steps as f32 * GRIP_STEP);
            s.keep_panes();
        })
        .on_set_value(move |s: &mut App, value, _| {
            access(s).set_width(value as f32);
            s.keep_panes();
        })
}
