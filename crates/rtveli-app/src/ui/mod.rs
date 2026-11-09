//! The window's views. Each function draws one area from `&App` and wires its controls to
//! `App` actions; none of them change state directly.

mod agent_editor;
pub mod avatar;
mod board;
mod changes;
mod channel_editor;
pub mod chat;
mod connect;
mod details;
pub mod diff;
mod form;
#[rustfmt::skip]
pub mod icons;
mod first_run;
pub mod logos;
mod memory;
pub mod message;
mod model_picker;
mod palette;
mod panes;
mod plan;
mod rail;
mod rules;
mod settings;
mod shortcuts;
mod sidebar;
mod skills;
pub mod time;
mod workflow_editor;

use std::sync::OnceLock;

use rtveli_core::{Place, Status};
use rtveli_i18n::{mark, tr, trf};
use rune::{Color, Cx, El, ScrollSpec, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::app::{App, Pane, TextSize};

/// The kit for an appearance and text size, built once for each.
pub fn kit(dark: bool, size: TextSize) -> &'static Kit {
    static KITS: [OnceLock<Kit>; 4] = [OnceLock::new(), OnceLock::new(), OnceLock::new(), OnceLock::new()];
    let large = size == TextSize::Large;
    KITS[usize::from(dark) * 2 + usize::from(large)].get_or_init(|| {
        let mut kit = Kit::neutral(dark);
        if large {
            kit.ty = larger(kit.ty);
        }
        kit
    })
}

/// Every text style a little bigger: 13 points become 15.
fn larger(mut ty: rune_kit::Type) -> rune_kit::Type {
    for style in [
        &mut ty.ui,
        &mut ty.ui_medium,
        &mut ty.ui_compact,
        &mut ty.small,
        &mut ty.small_medium,
        &mut ty.body,
        &mut ty.body_medium,
        &mut ty.text_small,
        &mut ty.text_small_medium,
        &mut ty.text_xsmall,
        &mut ty.text_xsmall_medium,
        &mut ty.mono,
    ] {
        let scale = (style.size + 2.0) / style.size;
        style.size += 2.0;
        style.line_height = (style.line_height * scale).round();
    }
    ty
}

pub fn view(app: &App, cx: &mut Cx<App>) -> El {
    let k = kit(app.prefs.theme.is_dark(cx.system_dark()), app.prefs.text_size);
    let mut base = row()
        .key("root")
        .w_full()
        .h_full()
        .fill(k.c.bg_base)
        .on_layout(|s: &mut App, [_, _, width, _]| s.window_resized(width))
        .child(rail::view(app, k));
    // The board takes the list's place; it has room for every column then.
    if app.left.is_open() && app.pane != Pane::Board {
        let list = if app.pane == Pane::Settings { settings::nav(app, k) } else { sidebar::view(app, k) };
        base = base.child(panes::docked("left", &app.left, |s: &mut App| &mut s.left, true, list, k));
    }
    let details = match (app.pane, app.selected_channel()) {
        (Pane::Chat, Some(channel)) if app.right_shown() => Some(details::view(app, channel, k)),
        _ => None,
    };
    let main = main_pane(app, k);
    base = match details {
        Some(details) if app.is_narrow() => {
            // Floating over the chat, from the right edge.
            let float = el()
                .key("right")
                .pin(None, Some(0.0), Some(0.0), Some(0.0))
                .w(app.right.width())
                .border(1.0, k.c.border_weak)
                .shadow(8.0, 24.0, Color::BLACK.alpha(0.25))
                .child(details);
            base.child(col().grow(1.0).min_w(0.0).h_full().child(main).child(float))
        }
        Some(details) => {
            base.child(main).child(panes::docked("right", &app.right, |s: &mut App| &mut s.right, false, details, k))
        }
        None => base.child(main),
    };
    // Popovers draw over everything: the model picker, while the agent page has it open.
    let mut overlays = if app.pane == Pane::AgentEditor { agent_editor::overlays(app, k) } else { Vec::new() };
    overlays.extend(palette::overlays(app, k));
    overlays.extend(shortcuts::overlays(app, k));
    overlays.extend(chat::menu_overlays(app, k));
    rune_kit::root(base, overlays)
}

fn main_pane(app: &App, k: &Kit) -> El {
    let body = match (app.pane, app.selected_channel()) {
        (Pane::Chat, Some(channel)) => chat::view(app, channel, k),
        (Pane::ChannelEditor, _) => channel_editor::view(app, k),
        (Pane::WorkflowEditor, _) => workflow_editor::view(app, k),
        (Pane::Connect, _) => connect::view(app, k),
        (Pane::Settings, _) => settings::view(app, k),
        (Pane::Changes, _) => changes::view(app, k),
        (Pane::Board, _) => board::view(app, k),
        (Pane::AgentEditor | Pane::Chat, _) => agent_editor::view(app, k),
    };
    let mut pane = col().key("main").grow(1.0).min_w(0.0).h_full();
    if let Place::Server { problem: Some(problem), .. } = app.core.place() {
        pane = pane.child(
            row()
                .key("server-problem")
                .w_full()
                .px(16.0)
                .py(8.0)
                .fill(k.c.warning.bg)
                .child(text(problem).font(k.ty.ui).color(k.c.warning.fg).wrap().grow(1.0).shrink()),
        );
    }
    if let Some(error) = &app.error {
        pane = pane.child(error_banner(error, k));
    }
    pane.child(body)
}

fn error_banner(message: &str, k: &Kit) -> El {
    row()
        .key("error")
        .w_full()
        .px(16.0)
        .py(8.0)
        .gap(8.0)
        .center_y()
        .fill(k.c.danger.bg)
        .child(text(message.to_string()).font(k.ty.ui).color(k.c.danger.fg).wrap().grow(1.0).shrink())
        .child(
            Button::new(tr("Dismiss"))
                .variant(ButtonVariant::Ghost)
                .on_press(App::dismiss_error)
                .build(k)
                .key("dismiss-error"),
        )
}

/// A status as a coloured dot and a word.
pub fn status_color(status: Status, k: &Kit) -> Color {
    match status {
        Status::Idle => k.c.text_faint,
        Status::Starting => k.c.warning.fg,
        Status::Ready => k.c.success.fg,
        Status::Working => k.c.info.fg,
        Status::Stopped => k.c.danger.fg,
    }
}

/// Translated where shown: `tr(status_label(status))`.
pub fn status_label(status: Status) -> &'static str {
    match status {
        Status::Idle => mark("idle"),
        Status::Starting => mark("starting"),
        Status::Ready => mark("ready"),
        Status::Working => mark("working"),
        Status::Stopped => mark("stopped"),
    }
}

/// How much of a provider's plan is used, in a line: "5-hour 42% (until Mon 14:00) · Weekly 7%".
/// `None` until the provider has said.
pub fn plan_usage_text(app: &App, kind: rtveli_core::model::ProviderKind) -> Option<String> {
    let windows = app.core.plan_usage(kind);
    if windows.is_empty() {
        return None;
    }
    let parts: Vec<String> = windows
        .iter()
        .map(|w| {
            let percent = format!("{:.0}", w.used_percent);
            match w.resets_at {
                Some(at) => trf(
                    "{window} {percent}% (until {time})",
                    &[("window", &w.label), ("percent", &percent), ("time", &app.core.local_time(at))],
                ),
                None => trf("{window} {percent}%", &[("window", &w.label), ("percent", &percent)]),
            }
        })
        .collect();
    Some(parts.join(" · "))
}

/// The most of a provider's plan any window has used, 0 to 1.
pub fn plan_used(app: &App, kind: rtveli_core::model::ProviderKind) -> Option<f32> {
    app.core.plan_usage(kind).iter().map(|w| w.used_percent / 100.0).reduce(f32::max)
}

pub fn dot(color: Color, size: f32) -> El {
    el().size(size, size).radius(size / 2.0).fill(color)
}

/// A pane header that drags the window. On macOS the window buttons sit over the left end of
/// the sidebar's header, under a transparent titlebar, so the sidebar keeps that end clear.
pub fn header_bar(key: &str) -> El {
    row().key(key.to_string()).w_full().h(52.0).px(16.0).gap(10.0).center_y().window_drag()
}

/// The background with a little of the text colour in it: a fill that shows on the background in
/// light and dark alike (`amount` 0.04 for a box, 0.09 for a bubble).
pub fn tone(k: &Kit, amount: f32) -> Color {
    k.c.bg_base.mix(k.c.text_base, amount)
}

/// `content`, scrolling in the space left to it, keyed `key`. Padding goes on `content`, never on
/// the scroller: a scroller doesn't count its own bottom padding, so the end of a page would sit
/// flush against the window, cut off, with nothing left to scroll.
pub fn scrolling(key: impl Into<String>, content: El) -> El {
    col().key(key.into()).w_full().child(content).scroll(ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0)
}

/// A path as people read it: the home folder as `~`.
pub fn tidy_path(path: &std::path::Path) -> String {
    let shown = path.display().to_string();
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && shown.starts_with(&home) => format!("~{}", &shown[home.len()..]),
        _ => shown,
    }
}

pub fn separator(k: &Kit) -> El {
    el().w_full().h(1.0).fill(k.c.border_weak)
}
