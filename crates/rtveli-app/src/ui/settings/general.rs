//! General settings: how the window looks, how big its text is, whether it notifies, and whether
//! it looks for new versions.

use rtveli_i18n::{mark, tr};
use rune::{El, el, row};
use rune_kit::{Kit, Placement, SegmentedControl, Select, SelectAppearance, Switch};

use super::section;
use crate::app::{Accent, App, TextSize, Theme};
use crate::ui::style;

/// The language field's width, and its list's: room for "Match the system" in any language.
const LANGUAGE_W: f32 = 220.0;

pub fn view(app: &App, k: &Kit) -> Vec<El> {
    let mut parts = vec![appearance(app, k), language(app, k), notifications(app, k)];
    // A build from source has nothing to look for, nor a copy that can't replace itself.
    if app.updates_offered() {
        parts.push(updates(app, k));
    }
    parts
}

/// The language list, open over the page.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    let mut layer = Vec::new();
    if app.language_list_open() {
        let _ = language_select(app).build(&style::floating_kit(k), &mut layer);
        // A select's list drops below its field, lined up with its end.
        style::finish_floating(&mut layer, Placement::BottomEnd);
    }
    layer
}

/// The language the window speaks: the system's, or one chosen.
fn language(app: &App, k: &Kit) -> El {
    // The list is built among the overlays; here only the field it drops from.
    let picker = language_select(app).build(k, &mut Vec::new());
    let row = style::setting_row(
        "setting-language".into(),
        tr("Language"),
        tr("The words of the window. More languages come as they're translated; what isn't yet stays English."),
        picker,
        k,
    );
    section(mark("Language"), style::card_list(vec![row], k), k)
}

/// The system's language, then every one Rtveli speaks, as a list that scrolls once there are
/// more than fit.
fn language_select(app: &App) -> Select {
    let mut names = vec![tr("Match the system")];
    names.extend(rtveli_i18n::LANGUAGES.iter().map(|l| l.name.to_string()));
    let current = match &app.prefs.language {
        None => Some(0),
        Some(id) => rtveli_i18n::LANGUAGES.iter().position(|l| l.id == id).map(|i| i + 1),
    };
    let current = current.and_then(|i| names.get(i)).cloned();
    let choices = names.clone();
    Select::new("language", &names)
        .label(tr("Language"))
        .appearance(SelectAppearance::Field)
        .width(LANGUAGE_W)
        .menu_width(LANGUAGE_W)
        .current(current.as_deref())
        .open(app.language_menu)
        .step_closed(true)
        .on_toggle(App::toggle_language_menu)
        .on_close(App::close_language_menu)
        .on_choose(move |s: &mut App, name: &str, _| {
            let picked = choices.iter().position(|n| n == name);
            let language = picked
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| rtveli_i18n::LANGUAGES.get(i))
                .map(|l| l.id.to_string());
            s.choose_language(language);
        })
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
            tr("Show your desktop, blurred, behind the window."),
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

/// Whether to look for a new version once a day.
fn updates(app: &App, k: &Kit) -> El {
    let on = app.prefs.check_updates;
    let switch = Switch::new(on)
        .on_toggle(move |s: &mut App| s.set_check_updates(!on))
        .build(k)
        .key("auto-update")
        .label(tr("Check for updates automatically"));
    let row = style::setting_row(
        "setting-auto-update".into(),
        tr("Check for updates automatically"),
        tr("Once a day. A new version downloads in the background and installs only when you press Restart to \
            update."),
        switch,
        k,
    );
    section(mark("Updates"), style::card_list(vec![row], k), k)
}
