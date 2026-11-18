//! Where Browse stands, and the one button for its next step: Settings and the agent form show
//! the same line. Setting it up runs where agents run, so only this computer's workspace offers
//! the button; on a server it's set up there.

use rtveli_core::Place;
use rtveli_core::model::{BrowseState, BrowseStep};
use rtveli_i18n::{tr, trf};
use rune::{El, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Spinner};

use super::style;
use crate::app::App;

/// The line saying where Browse stands, keyed `{key}-state`; nothing until someone looked.
pub fn state_line(app: &App, key: &str, k: &Kit) -> Option<El> {
    let state = app.core.browse_state()?;
    let (mark, said) = match state {
        BrowseState::Missing => (Some(k.c.danger.fg), tr("Not installed.")),
        BrowseState::Busy { step } => (
            None,
            match step {
                BrowseStep::Downloading => tr("Downloading Browse and checking it\u{2026}"),
                BrowseStep::Opening => tr("Opening your browser at the Browse extension\u{2026}"),
                BrowseStep::Waiting => {
                    tr("Waiting for the extension to connect. Add it in your browser, then come back here.")
                }
            },
        ),
        BrowseState::Ready { connected: true, version, .. } => (
            Some(k.c.success.fg),
            match version {
                Some(version) => trf("Connected to your browser (Browse {version}).", &[("version", version)]),
                None => tr("Connected to your browser."),
            },
        ),
        BrowseState::Ready { connected: false, version, step } => (
            Some(k.c.warning.fg),
            format!(
                "{} {}",
                match version {
                    Some(version) => trf("Browse {version} is installed.", &[("version", version)]),
                    None => tr("Browse is installed."),
                },
                step.clone().unwrap_or_else(|| tr("Connect your browser to finish."))
            ),
        ),
        BrowseState::Failed { why } => (Some(k.c.danger.fg), why.clone()),
    };
    let lead = match mark {
        Some(color) => style::dot(color, 7.0).mt(6.0),
        None => Spinner::new().size(12.0).color(k.c.text_muted).build(k).mt(2.0),
    };
    Some(
        row().w_full().gap(6.0).child(lead).child(
            text(said).key(format!("{key}-state")).font(k.ty.small).color(k.c.text_base).wrap().grow(1.0).shrink(),
        ),
    )
}

/// The button for Browse's next step, keyed `{key}-setup`: set it up, connect the browser, or
/// look again. None while setup runs, or for someone who can't change it.
pub fn next_button(app: &App, key: &str, k: &Kit) -> Option<El> {
    if !app.core.place().can_manage() {
        return None;
    }
    let here = matches!(app.core.place(), Place::Here);
    let (label, variant, set_up) = match app.core.browse_state() {
        Some(BrowseState::Busy { .. }) => return None,
        Some(BrowseState::Missing) if here => (tr("Set up Browse"), ButtonVariant::Submit, true),
        Some(BrowseState::Failed { .. }) if here => (tr("Try again"), ButtonVariant::Submit, true),
        Some(BrowseState::Ready { connected: false, .. }) if here => {
            (tr("Connect my browser"), ButtonVariant::Submit, true)
        }
        Some(_) => (tr("Check again"), ButtonVariant::GhostMuted, false),
        None => (tr("Check"), ButtonVariant::GhostMuted, false),
    };
    let button = Button::new(label).variant(variant);
    let button = if set_up {
        button.on_press(|s: &mut App| s.set_up_browse())
    } else {
        button.on_press(|s: &mut App| s.check_browser())
    };
    Some(button.build(k).key(format!("{key}-setup")))
}
