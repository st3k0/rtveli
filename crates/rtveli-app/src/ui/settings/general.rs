//! General settings: how the window looks, how big its text is, and whether it notifies.

use rtveli_i18n::{mark, tr};
use rune::{El, col, row, text};
use rune_kit::{Kit, SegmentedControl, Switch};

use super::{card, section};
use crate::app::{App, TextSize, Theme};

pub fn view(app: &App, k: &Kit) -> Vec<El> {
    vec![appearance(app, k), language(app, k), notifications(app, k)]
}

/// The language the window speaks: the system's, or one chosen.
fn language(app: &App, k: &Kit) -> El {
    let mut names = vec![tr("Match the system")];
    names.extend(rtveli_i18n::LANGUAGES.iter().map(|l| l.name.to_string()));
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let chosen = match &app.prefs.language {
        None => Some(0),
        Some(id) => rtveli_i18n::LANGUAGES.iter().position(|l| l.id == id).map(|i| i + 1),
    };
    let picker = SegmentedControl::new(&names, chosen)
        .label(tr("Language"))
        .on_pick(|s: &mut App, i, _| {
            let language = i.checked_sub(1).and_then(|i| rtveli_i18n::LANGUAGES.get(i)).map(|l| l.id.to_string());
            s.set_language(language);
        })
        .build(k)
        .key("language");
    let body = card(k).child(super::super::form::group(
        mark("Language"),
        mark("The words of the window. More languages come as they're translated; what isn't yet stays English."),
        picker,
        k,
    ));
    section(mark("Language"), body, k)
}

fn appearance(app: &App, k: &Kit) -> El {
    let theme = Theme::ALL.iter().position(|&t| t == app.prefs.theme);
    let themes: Vec<String> = Theme::ALL.iter().map(|t| tr(t.label())).collect();
    let themes: Vec<&str> = themes.iter().map(String::as_str).collect();
    let size = TextSize::ALL.iter().position(|&t| t == app.prefs.text_size);
    let sizes: Vec<String> = TextSize::ALL.iter().map(|t| tr(t.label())).collect();
    let sizes: Vec<&str> = sizes.iter().map(String::as_str).collect();
    let body = card(k)
        .child(super::super::form::group(
            mark("Theme"),
            mark("System follows your computer's light or dark setting."),
            SegmentedControl::new(&themes, theme)
                .label(tr("Theme"))
                .on_pick(|s: &mut App, i, _| s.set_theme(Theme::ALL[i]))
                .build(k)
                .key("theme"),
            k,
        ))
        .child(super::super::form::group(
            mark("Text size"),
            mark("Large makes every word in the window a little bigger."),
            SegmentedControl::new(&sizes, size)
                .label(tr("Text size"))
                .on_pick(|s: &mut App, i, _| s.set_text_size(TextSize::ALL[i]))
                .build(k)
                .key("text-size"),
            k,
        ));
    section(mark("Appearance"), body, k)
}

/// Whether to be told, while the window is in the background, when an agent needs you or says
/// something.
fn notifications(app: &App, k: &Kit) -> El {
    let on = app.notifications_on();
    let switch = Switch::new(on)
        .on_toggle(move |s: &mut App| s.set_notifications(!on))
        .build(k)
        .key("notifications")
        .label(tr("Notify me"));
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(text(tr("Notify me")).font(k.ty.ui_medium).color(k.c.text_base))
        .child(
            text(tr("While Rtveli is in the background: when an agent asks before doing something, a workflow waits \
                 for your approval, or an agent replies or fails."))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
        );
    section(mark("Notifications"), card(k).child(row().w_full().gap(16.0).center_y().child(words).child(switch)), k)
}
