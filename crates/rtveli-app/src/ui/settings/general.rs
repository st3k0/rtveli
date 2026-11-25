//! General settings: how the window looks, how big its text is, and whether it notifies.

use rtveli_i18n::{mark, tr};
use rune::{El, el, row};
use rune_kit::{Kit, SegmentedControl, Switch};

use super::section;
use crate::app::{Accent, App, TextSize, Theme};
use crate::ui::style;

pub fn view(app: &App, k: &Kit) -> Vec<El> {
    vec![appearance(app, k), language(app, k), notifications(app, k)]
}

/// The language the window speaks: the system's, or one chosen.
fn language(app: &App, k: &Kit) -> El {
    let mut names = vec![tr("Match the system")];
    names.extend(rtveli_i18n::LANGUAGES.iter().map(|l| l.name.to_string()));
    let chosen = match &app.prefs.language {
        None => Some(0),
        Some(id) => rtveli_i18n::LANGUAGES.iter().position(|l| l.id == id).map(|i| i + 1),
    };
    // Each segment as wide as its longest name, so none is cut ("Match the sy…").
    let picker = SegmentedControl::new(&names, chosen)
        .label(tr("Language"))
        .fit()
        .on_pick(|s: &mut App, i, _| {
            let language = i.checked_sub(1).and_then(|i| rtveli_i18n::LANGUAGES.get(i)).map(|l| l.id.to_string());
            s.set_language(language);
        })
        .build(k)
        .key("language");
    let row = style::setting_row(
        "setting-language".into(),
        tr("Language"),
        tr("The words of the window. More languages come as they're translated; what isn't yet stays English."),
        picker,
        k,
    );
    section(mark("Language"), style::card_list(vec![row], k), k)
}

fn appearance(app: &App, k: &Kit) -> El {
    let theme = Theme::ALL.iter().position(|&t| t == app.prefs.theme);
    let themes: Vec<String> = Theme::ALL.iter().map(|t| tr(t.label())).collect();
    let size = TextSize::ALL.iter().position(|&t| t == app.prefs.text_size);
    let sizes: Vec<String> = TextSize::ALL.iter().map(|t| tr(t.label())).collect();
    let mut rows = vec![
        style::setting_row(
            "setting-theme".into(),
            tr("Theme"),
            tr("System follows your computer's light or dark setting."),
            SegmentedControl::new(&themes, theme)
                .label(tr("Theme"))
                .fit()
                .on_pick(|s: &mut App, i, _| s.set_theme(Theme::ALL[i]))
                .build(k)
                .key("theme"),
            k,
        ),
        style::setting_row(
            "setting-text-size".into(),
            tr("Text size"),
            tr("Large makes every word in the window a little bigger."),
            SegmentedControl::new(&sizes, size)
                .label(tr("Text size"))
                .fit()
                .on_pick(|s: &mut App, i, _| s.set_text_size(TextSize::ALL[i]))
                .build(k)
                .key("text-size"),
            k,
        ),
        style::setting_row(
            "setting-accent".into(),
            tr("Accent"),
            tr("The colour of buttons, links and what's chosen."),
            accents(app, k),
            k,
        ),
    ];
    // Only a Mac window shows what's behind it; elsewhere the switch would do nothing.
    if cfg!(target_os = "macos") {
        let on = app.prefs.transparent;
        rows.push(style::setting_row(
            "setting-transparency".into(),
            tr("Transparency"),
            tr("Show your desktop, blurred, behind the rail and the list."),
            Switch::new(on)
                .on_toggle(move |s: &mut App| s.set_transparent(!on))
                .build(k)
                .key("transparency")
                .label(tr("Transparency")),
            k,
        ));
    }
    section(mark("Appearance"), style::card_list(rows, k), k)
}

/// One swatch per accent, in its own fill, a ring around the chosen one.
fn accents(app: &App, k: &Kit) -> El {
    let dark = k.dark;
    let mut out = row().key("accents").role("radiogroup").label(tr("Accent")).gap(4.0).center_y();
    for (i, accent) in Accent::ALL.into_iter().enumerate() {
        let chosen = accent == app.prefs.accent;
        let (fill, _) = crate::ui::accent_tones(accent, dark);
        let swatch = row()
            .key(format!("accent-{}", accent.id()))
            .role("radio")
            .label(tr(accent.label()))
            .help(tr(accent.label()))
            .focusable(true)
            .checked(chosen)
            .position_in_set(i + 1, Accent::ALL.len())
            .size(28.0, 28.0)
            .radius(14.0)
            .center()
            .border(2.0, if chosen { fill } else { rune::Color::TRANSPARENT })
            .child(el().size(20.0, 20.0).radius(10.0).fill(fill))
            .on_press(move |s: &mut App| s.set_accent(accent));
        out = out.child(swatch);
    }
    out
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
    let row = style::setting_row(
        "setting-notifications".into(),
        tr("Notify me"),
        tr("While Rtveli is in the background: when an agent asks before doing something, a workflow waits \
            for your approval, or an agent replies or fails."),
        switch,
        k,
    );
    section(mark("Notifications"), style::card_list(vec![row], k), k)
}
