//! The window's preferences on this computer: how it looks, how big its text is, whether it
//! notifies, and how its side panes are laid out. Kept in `prefs.json` in the data folder; a
//! missing or unreadable file means the defaults.

use rtveli_i18n::mark;
use rune_kit::shell::PaneState;
use serde::{Deserialize, Serialize};

/// Light, dark, or as the system is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Theme; 3] = [Theme::System, Theme::Light, Theme::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Theme::System => mark("System"),
            Theme::Light => mark("Light"),
            Theme::Dark => mark("Dark"),
        }
    }

    /// Whether to draw dark, given what the system is.
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Theme::System => system_dark,
            Theme::Light => false,
            Theme::Dark => true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextSize {
    #[default]
    Default,
    Large,
}

impl TextSize {
    pub const ALL: [TextSize; 2] = [TextSize::Default, TextSize::Large];

    pub fn label(self) -> &'static str {
        match self {
            TextSize::Default => mark("Default"),
            TextSize::Large => mark("Large"),
        }
    }
}

/// The colour of the window's buttons, focus, links and badges. Grape, the logo's, unless
/// chosen otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Accent {
    #[default]
    Grape,
    Wine,
    Vine,
    Amber,
    Sky,
    Graphite,
}

impl Accent {
    pub const ALL: [Accent; 6] =
        [Accent::Grape, Accent::Wine, Accent::Vine, Accent::Amber, Accent::Sky, Accent::Graphite];

    /// Its name for people, translated where shown: `tr(accent.label())`.
    pub fn label(self) -> &'static str {
        match self {
            Accent::Grape => mark("Grape"),
            Accent::Wine => mark("Wine"),
            Accent::Vine => mark("Vine"),
            Accent::Amber => mark("Amber"),
            Accent::Sky => mark("Sky"),
            Accent::Graphite => mark("Graphite"),
        }
    }

    /// Its name in keys and the web client's `data-accent`.
    pub fn id(self) -> &'static str {
        match self {
            Accent::Grape => "grape",
            Accent::Wine => "wine",
            Accent::Vine => "vine",
            Accent::Amber => "amber",
            Accent::Sky => "sky",
            Accent::Graphite => "graphite",
        }
    }

    /// Where it is in [`Accent::ALL`].
    pub fn index(self) -> usize {
        Accent::ALL.iter().position(|&a| a == self).unwrap_or(0)
    }
}

/// A side pane as it was left: open or folded, and how wide.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PaneLayout {
    pub open: bool,
    pub width: f32,
}

impl PaneLayout {
    fn of(state: &PaneState) -> PaneLayout {
        PaneLayout { open: state.is_open(), width: state.width() }
    }

    /// `state` (its default width and range) as this layout left it.
    pub fn apply(self, state: PaneState) -> PaneState {
        let state = state.with_width(self.width);
        if self.open { state } else { state.collapsed() }
    }
}

/// Whether phones may connect to this computer's workspace, and where they reach it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhonePrefs {
    pub on: bool,
    /// The port listened on.
    pub port: u16,
    /// The address links carry, for when the one found is wrong (behind a VPN, say): an IP
    /// address, a bare name or a `.local` name. `None`: this computer's address on its network.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
}

impl PhonePrefs {
    /// One above the server's, so both can run on a computer.
    pub const PORT: u16 = 7421;
}

impl Default for PhonePrefs {
    fn default() -> Self {
        PhonePrefs { on: false, port: PhonePrefs::PORT, host: None }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: Theme,
    pub text_size: TextSize,
    pub accent: Accent,
    /// The window shows the desktop, blurred, behind the top bar, the rail and the list (macOS).
    pub transparent: bool,
    pub notifications: bool,
    pub left: Option<PaneLayout>,
    pub right: Option<PaneLayout>,
    /// The language chosen ("en"); `None`: the system's, where Rtveli has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub phones: PhonePrefs,
    /// Look for a new version once a day, and download it in the background.
    pub check_updates: bool,
    /// The newest version the person has been told is ready, so its dot on the rail shows once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_seen: Option<String>,
    /// When Rtveli last looked for a new version, in seconds since 1970: the next look is a day
    /// later, across restarts and sleep.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_checked_at: Option<i64>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            theme: Theme::default(),
            text_size: TextSize::default(),
            accent: Accent::default(),
            transparent: false,
            notifications: true,
            left: None,
            right: None,
            language: None,
            phones: PhonePrefs::default(),
            check_updates: true,
            update_seen: None,
            update_checked_at: None,
        }
    }
}

impl Prefs {
    /// Take in the panes as they are now.
    pub fn keep_panes(&mut self, left: &PaneState, right: &PaneState) {
        self.left = Some(PaneLayout::of(left));
        self.right = Some(PaneLayout::of(right));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_take_their_defaults() {
        let prefs: Prefs = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!((prefs.theme, prefs.text_size, prefs.notifications), (Theme::Dark, TextSize::Default, true));
        assert_eq!(prefs.phones, PhonePrefs { on: false, port: 7421, host: None }, "phones stay out until asked in");
        assert_eq!((prefs.check_updates, prefs.update_seen), (true, None), "updates are looked for until turned off");
        assert_eq!(prefs.update_checked_at, None, "never looked");
        let prefs: Prefs = serde_json::from_str(r#"{"phones":{"on":true}}"#).unwrap();
        assert_eq!((prefs.phones.on, prefs.phones.port), (true, 7421));
    }

    #[test]
    fn a_pane_comes_back_as_it_was_left() {
        let layout = PaneLayout { open: false, width: 330.0 };
        let state = layout.apply(PaneState::new(272.0).range(220.0, 360.0));
        assert_eq!((state.is_open(), state.width(), state.default_width()), (false, 330.0, 272.0));
    }
}
