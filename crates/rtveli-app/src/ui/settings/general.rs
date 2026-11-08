//! General settings: how the window looks, how big its text is, and whether it notifies.

use rune::{El, col, row, text};
use rune_kit::{Kit, SegmentedControl, Switch};

use super::{card, section};
use crate::app::{App, TextSize, Theme};

pub fn view(app: &App, k: &Kit) -> Vec<El> {
    vec![appearance(app, k), notifications(app, k)]
}

fn appearance(app: &App, k: &Kit) -> El {
    let theme = Theme::ALL.iter().position(|&t| t == app.prefs.theme);
    let themes: Vec<&str> = Theme::ALL.iter().map(|t| t.label()).collect();
    let size = TextSize::ALL.iter().position(|&t| t == app.prefs.text_size);
    let sizes: Vec<&str> = TextSize::ALL.iter().map(|t| t.label()).collect();
    let body = card(k)
        .child(super::super::form::group(
            "Theme",
            "System follows your computer's light or dark setting.",
            SegmentedControl::new(&themes, theme)
                .label("Theme")
                .on_pick(|s: &mut App, i, _| s.set_theme(Theme::ALL[i]))
                .build(k)
                .key("theme"),
            k,
        ))
        .child(super::super::form::group(
            "Text size",
            "Large makes every word in the window a little bigger.",
            SegmentedControl::new(&sizes, size)
                .label("Text size")
                .on_pick(|s: &mut App, i, _| s.set_text_size(TextSize::ALL[i]))
                .build(k)
                .key("text-size"),
            k,
        ));
    section("Appearance", body, k)
}

/// Whether to be told, while the window is in the background, when an agent needs you or says
/// something.
fn notifications(app: &App, k: &Kit) -> El {
    let on = app.notifications_on();
    let switch = Switch::new(on)
        .on_toggle(move |s: &mut App| s.set_notifications(!on))
        .build(k)
        .key("notifications")
        .label("Notify me");
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(text("Notify me").font(k.ty.ui_medium).color(k.c.text_base))
        .child(
            text(
                "While Rtveli is in the background: when an agent asks before doing something, a workflow waits \
                 for your approval, or an agent replies or fails.",
            )
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
        );
    section("Notifications", card(k).child(row().w_full().gap(16.0).center_y().child(words).child(switch)), k)
}
