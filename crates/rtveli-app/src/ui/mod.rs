//! The window's views. Each function draws one area from `&App` and wires its controls to
//! `App` actions; none of them change state directly.

mod activity;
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
mod needs;
mod palette;
mod panes;
mod plan;
mod popmenu;
mod rail;
mod rules;
mod settings;
mod shortcuts;
mod sidebar;
mod skills;
pub mod time;
mod topbar;
mod workflow_editor;

use std::sync::OnceLock;

use rtveli_core::{Place, Status};
use rtveli_i18n::{mark, tr, trf};
use rune::{Color, Cx, El, ScrollSpec, col, el, oklch, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::app::{App, Pane, TextSize};

/// The kit for an appearance and text size, built once for each.
pub fn kit(dark: bool, size: TextSize) -> &'static Kit {
    static KITS: [OnceLock<Kit>; 4] = [OnceLock::new(), OnceLock::new(), OnceLock::new(), OnceLock::new()];
    let large = size == TextSize::Large;
    KITS[usize::from(dark) * 2 + usize::from(large)].get_or_init(|| {
        let mut kit = Kit::neutral(dark);
        retone(&mut kit, dark);
        kit.ty = tidy(kit.ty);
        if large {
            kit.ty = larger(kit.ty);
        }
        kit
    })
}

/// Two levels and no more: the window (rail, list, top bar) on `bg_deep`, and the chat card
/// raised on `bg_base`. The neutral kit's side panes were a translucent white over the chat's
/// colour, lighter than the chat itself, with the rail darker again.
fn retone(kit: &mut Kit, dark: bool) {
    let (window, card) = if dark {
        (oklch(0.18, 0.006, 265.0), oklch(0.27, 0.006, 265.0))
    } else {
        (oklch(0.952, 0.004, 265.0), oklch(1.0, 0.0, 0.0))
    };
    let c = &mut kit.c;
    c.page = window;
    c.bg_deep = window;
    c.layer_01 = window;
    c.bg_base = card;
    c.surface_raised = card;
    c.surface_raised_base = card;
    c.bg_button_neutral = card;
    if dark {
        c.border_weak = Color::WHITE.alpha(0.07);
        c.border_muted = Color::WHITE.alpha(0.07);
        c.border_strong = Color::WHITE.alpha(0.1);
    }
    // Grape violet, the logo's colour, as the web client and the phone have it (#8140f5, #9f7efb).
    let accent = if dark { oklch(0.68, 0.18, 293.0) } else { oklch(0.56, 0.25, 293.0) };
    c.bg_accent = accent;
    c.text_accent = accent;
    c.icon_accent = accent;
    c.border_focus = accent;
    c.border_active = accent;
    // Send is violet, as on the phone and the web.
    c.bg_icon_button_contrast = accent;
    c.submit_icon = Color::WHITE;
    c.submit_fg = Color::WHITE;
    // Status colours as bright as the screen shows them at their lightness; the neutral kit's
    // were greyer than the web client's.
    let state = |h: f32| rune_kit::StateColors {
        bg: vivid(if dark { 0.3 } else { 0.95 }, 0.06, h),
        fg: vivid(if dark { 0.76 } else { 0.52 }, 0.22, h),
        border: vivid(if dark { 0.42 } else { 0.85 }, 0.12, h),
        icon: vivid(if dark { 0.76 } else { 0.52 }, 0.22, h),
    };
    c.success = state(150.0);
    c.warning = state(75.0);
    c.danger = state(25.0);
    c.info = state(256.0);
}

/// `oklch(l, c, h)` with the chroma lowered until the colour fits in sRGB, so a bright colour
/// keeps its hue instead of being clipped towards another.
fn vivid(l: f32, c: f32, h: f32) -> Color {
    let fits = |c: f32| {
        let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
        let lms = [
            (l + 0.396_337_8 * a + 0.215_803_76 * b).powi(3),
            (l - 0.105_561_35 * a - 0.063_854_17 * b).powi(3),
            (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3),
        ];
        let rgb = [
            4.076_741_7 * lms[0] - 3.307_711_6 * lms[1] + 0.230_969_93 * lms[2],
            -1.268_438 * lms[0] + 2.609_757_4 * lms[1] - 0.341_319_4 * lms[2],
            -0.004_196_086_3 * lms[0] - 0.703_418_6 * lms[1] + 1.707_614_7 * lms[2],
        ];
        rgb.iter().all(|v| (-0.0001..=1.0001).contains(v))
    };
    let (mut low, mut high) = (0.0, c);
    if fits(c) {
        low = c;
    } else {
        for _ in 0..24 {
            let mid = (low + high) / 2.0;
            if fits(mid) { low = mid } else { high = mid }
        }
    }
    oklch(l, low, h)
}

/// Three sizes and code, the same in every client: small (11/16) for captions, timestamps,
/// counts and section headers; text (13/20) for everything read or pressed; mono (12/18) for
/// code; and `title` (15) for headings. The kit's other slots (the older 12, 13 and 14 point
/// styles) fold into these, so kit widgets that read them match the rest of the window.
fn tidy(mut ty: rune_kit::Type) -> rune_kit::Type {
    ty.ui = ty.ui.lh(20.0);
    ty.ui_medium = ty.ui_medium.lh(20.0);
    ty.small = ty.small.lh(16.0);
    ty.small_medium = ty.small_medium.lh(16.0);
    ty.body = ty.ui;
    ty.body_medium = ty.ui_medium;
    ty.text_small = ty.ui;
    ty.text_small_medium = ty.ui_medium;
    ty.text_xsmall = ty.small;
    ty.text_xsmall_medium = ty.small_medium;
    ty
}

/// Headings: an empty page's title, an agent's or chat's name over its details, a Markdown h1.
pub fn title(k: &Kit) -> rune::TextStyle {
    let ui = k.ty.ui_medium;
    rune::TextStyle { size: ui.size + 2.0, weight: 600.0, ..ui }
}

/// Markdown on the type scale: body as text, h1 as `title`, the rest as text at weight 600,
/// and code blocks as mono. Built from the kit, so the Large text size reaches it too.
pub fn markdown_style(k: &Kit) -> rune_kit::MarkdownStyle {
    let heading = rune::TextStyle { weight: 600.0, ..k.ty.ui };
    rune_kit::MarkdownStyle::from_kit(k)
        .body_font(k.ty.ui)
        .heading_font(1, title(k))
        .heading_font(2, heading)
        .heading_font(3, heading)
        .code_block_font(k.ty.mono)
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
    // The window: the top bar across it, then the rail and the list on the window's colour, and
    // the chat (with its details) raised on a card.
    // The card keeps a gap to the window's right and bottom edges: padding here, so its own
    // height (all that's left) never runs past the window.
    let mut panes =
        row().key("panes").w_full().grow(1.0).min_h(0.0).pr(CARD_GAP).pb(CARD_GAP).child(rail::view(app, k));
    // The board takes the list's place; it has room for every column then.
    if app.left.is_open() && app.pane != Pane::Board {
        let list = if app.pane == Pane::Settings { settings::nav(app, k) } else { sidebar::view(app, k) };
        panes = panes.child(panes::docked("left", &app.left, |s: &mut App| &mut s.left, true, list, k));
    }
    let details = match (app.pane, app.selected_channel()) {
        (Pane::Chat, Some(channel)) if app.right_shown() => Some(details::view(app, channel, k)),
        _ => None,
    };
    let main = main_pane(app, k);
    let inside = match details {
        Some(details) if app.is_narrow() => {
            // Floating over the chat, from the right edge.
            let float = el()
                .key("right")
                .pin(None, Some(0.0), Some(0.0), Some(0.0))
                .w(app.right.width())
                .fill(k.c.bg_base)
                .border(1.0, k.c.border_weak)
                .shadow(8.0, 24.0, Color::BLACK.alpha(0.25))
                .child(details);
            row().w_full().grow(1.0).min_h(0.0).child(col().grow(1.0).min_w(0.0).h_full().child(main).child(float))
        }
        Some(details) => row().w_full().grow(1.0).min_h(0.0).child(main).child(panes::docked(
            "right",
            &app.right,
            |s: &mut App| &mut s.right,
            false,
            details,
            k,
        )),
        None => row().w_full().grow(1.0).min_h(0.0).child(main),
    };
    let card = col()
        .key("card")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .radius(CARD_RADIUS)
        .clip_rounded(CARD_RADIUS)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_weak)
        .child(inside);
    let base = col()
        .key("root")
        .w_full()
        .h_full()
        .fill(k.c.bg_deep)
        .on_layout(|s: &mut App, [_, _, width, _]| s.window_resized(width))
        .child(topbar::view(app, k))
        .child(panes.child(card));
    // Popovers draw over everything: the model picker, while the agent page has it open.
    let mut overlays = if app.pane == Pane::AgentEditor { agent_editor::overlays(app, k) } else { Vec::new() };
    overlays.extend(topbar::overlays(app, k));
    overlays.extend(rail::overlays(app, k));
    overlays.extend(palette::overlays(app, k));
    overlays.extend(shortcuts::overlays(app, k));
    overlays.extend(chat::menu_overlays(app, k));
    overlays.extend(chat::model_overlays(app, k));
    rune_kit::root(base, overlays)
}

/// The chat card's distance from the window's right and bottom edges, and its corners.
const CARD_GAP: f32 = 8.0;
const CARD_RADIUS: f32 = 12.0;

fn main_pane(app: &App, k: &Kit) -> El {
    let body = match (app.pane, app.selected_channel()) {
        (Pane::Chat, Some(channel)) => chat::view(app, channel, k),
        (Pane::ChannelEditor, _) => channel_editor::view(app, k),
        (Pane::WorkflowEditor, _) => workflow_editor::view(app, k),
        (Pane::Connect, _) => connect::view(app, k),
        (Pane::Settings, _) => settings::view(app, k),
        (Pane::Changes, _) => changes::view(app, k),
        (Pane::Board, _) => board::view(app, k),
        (Pane::Needs, _) => needs::view(app, k),
        // Only someone who can make agents gets the form for the first one.
        (Pane::Chat, _) if !app.core.place().can_manage() => nothing_yet(k),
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
    if app.leave_pending() {
        pane = pane.child(unsaved_banner(k));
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

/// A workspace with no chats, for someone who can't make any.
fn nothing_yet(k: &Kit) -> El {
    col()
        .key("nothing-yet")
        .grow(1.0)
        .w_full()
        .center()
        .gap(6.0)
        .padding(24.0)
        .child(text(tr("No chats yet")).font(k.ty.ui_medium).color(k.c.text_base))
        .child(
            text(tr("An owner of this workspace adds agents and channels. They show here once there are some."))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap()
                .max_w(360.0),
        )
}

/// Leaving a form that changed was tried once: what a second try does, and both ways out.
fn unsaved_banner(k: &Kit) -> El {
    row()
        .key("unsaved")
        .w_full()
        .px(16.0)
        .py(8.0)
        .gap(8.0)
        .center_y()
        .fill(k.c.warning.bg)
        .child(
            text(tr("You have unsaved changes. Do that again to discard them."))
                .font(k.ty.ui)
                .color(k.c.warning.fg)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
        .child(
            Button::new(tr("Keep editing"))
                .variant(ButtonVariant::Ghost)
                .on_press(App::keep_editing)
                .build(k)
                .key("unsaved-keep"),
        )
        .child(
            Button::new(tr("Discard"))
                .variant(ButtonVariant::Danger)
                .on_press(App::discard_form)
                .build(k)
                .key("unsaved-discard"),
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

/// A pane header that drags the window. The window buttons sit over the top bar's left end on
/// macOS, so headers under it have nothing to keep clear.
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
