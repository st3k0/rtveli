//! The window's views. Each function draws one area from `&App` and wires its controls to
//! `App` actions; none of them change state directly.

mod activity;
mod agent_editor;
mod aside;
pub mod avatar;
mod board;
mod browse;
mod browser;
mod changes;
mod channel_editor;
pub mod chat;
mod connect;
mod context;
mod details;
pub mod diff;
mod form;
mod help;
#[rustfmt::skip]
pub mod icons;
mod first_run;
pub mod logos;
mod market;
mod memory;
pub mod message;
mod model_picker;
mod needs;
mod palette;
mod panes;
mod plan;
mod rail;
mod rules;
mod secret_ask;
mod settings;
mod shortcuts;
mod sidebar;
mod skills;
pub mod spend;
pub mod style;
mod thread;
pub mod time;
mod topbar;
mod usage;
mod workflow_canvas;
mod workflow_editor;
mod workflow_fields;
mod workflow_kinds;
mod workflow_live;
mod workflow_palette;
pub(crate) mod workflow_path;
mod workflow_run;
mod workflow_split;
mod workflow_start;
mod workflow_starter;

use std::sync::OnceLock;

use rtveli_core::{Place, Status};
use rtveli_i18n::{mark, tr, trf};
use rune::{Color, Cx, El, ScrollSpec, col, el, oklch, row, text};
use rune_kit::{Button, ButtonVariant, Kit, ScrollBar};

use crate::app::{Accent, App, Pane, TextSize};
pub use style::{dot, header_bar, separator};

/// The kit for an appearance, text size and accent, built once for each.
pub fn kit(dark: bool, size: TextSize, accent: Accent) -> &'static Kit {
    look(dark, size, accent, false)
}

/// The kit the window is drawn with: [`kit`] for the person's choices, see-through when
/// Transparency is on ([`style::see_through`]).
pub fn window_kit(app: &App, dark: bool) -> &'static Kit {
    look(dark, app.prefs.text_size, app.prefs.accent, style::see_through(app))
}

fn look(dark: bool, size: TextSize, accent: Accent, clear: bool) -> &'static Kit {
    const KINDS: usize = 2 * 2 * 2 * Accent::ALL.len();
    static KITS: [OnceLock<Kit>; KINDS] = [const { OnceLock::new() }; KINDS];
    let large = size == TextSize::Large;
    let index =
        ((usize::from(clear) * 2 + usize::from(dark)) * 2 + usize::from(large)) * Accent::ALL.len() + accent.index();
    KITS[index].get_or_init(|| {
        let mut kit = Kit::neutral(dark);
        retone(&mut kit, dark, accent);
        if clear {
            see_through(&mut kit);
        }
        kit.ty = tidy(kit.ty);
        if large {
            kit.ty = larger(kit.ty);
        }
        kit
    })
}

/// Transparency's tints. The window's colour (`page`) turns to a tint over the blurred desktop,
/// which is also how [`style::clear`] knows the window is see-through. The card (`bg_base`, and
/// the kit's fields and controls drawn on it) only lightens that tint, rather than covering it,
/// and neutral buttons and the fills measured from the card ([`style::tone`]) are washes too, as
/// is the kit's sunken layer (`layer_01`: the board's cards, code blocks, a segmented control's
/// track). What must hide what's under it (anything floating over the window, the workflow
/// canvas's ports and chips) is drawn on `surface_raised`, which stays the solid card, or with
/// [`style::solid`].
fn see_through(kit: &mut Kit) {
    let dark = kit.dark;
    let shade = style::shade(kit);
    let c = &mut kit.c;
    c.page = c.bg_deep.alpha(if dark { 0.64 } else { 0.56 });
    c.bg_base = Color::WHITE.alpha(if dark { 0.05 } else { 0.26 });
    c.layer_01 = shade.alpha(if dark { 0.45 } else { 0.4 });
    c.bg_button_neutral = Color::WHITE.alpha(if dark { 0.07 } else { 0.55 });
    // The light greys of the edges are solid, and vanish on a grey tint over the desktop; a
    // little of black shows on any of it. The dark's edges are washes already.
    if !dark {
        c.border_weak = Color::BLACK.alpha(0.08);
        c.border_muted = Color::BLACK.alpha(0.08);
        c.border_strong = Color::BLACK.alpha(0.13);
    }
}

/// Two levels and no more: the window (rail, list, top bar) on `bg_deep`, and the chat card
/// raised on `bg_base`. Both greys carry a trace of the grape's hue (300), so the surfaces and
/// the accent read as one family. The web client (`style.css`) and the iOS app (`Theme.swift`)
/// have the same values: change them together.
fn retone(kit: &mut Kit, dark: bool, accent: Accent) {
    let (window, card) = if dark {
        (oklch(0.165, 0.008, 300.0), oklch(0.225, 0.008, 300.0))
    } else {
        (oklch(0.965, 0.005, 300.0), oklch(1.0, 0.0, 0.0))
    };
    let c = &mut kit.c;
    c.page = window;
    c.bg_deep = window;
    c.layer_01 = window;
    c.bg_base = card;
    c.surface_raised = card;
    c.surface_raised_base = card;
    // A neutral button on a card (or on a card's subtle fill) needs a face of its own in the dark:
    // the card's colour with only a hairline made "Edit agent" and "Remember" look like labels.
    c.bg_button_neutral = if dark { oklch(0.29, 0.008, 300.0) } else { card };
    // A switch that's off is drawn on `layer_04`, which the neutral light kit makes white: its
    // white knob on that showed no track at all. A grey as the system's own.
    if !dark {
        c.layer_04 = oklch(0.88, 0.005, 300.0);
    }
    if dark {
        c.border_weak = Color::WHITE.alpha(0.08);
        c.border_muted = Color::WHITE.alpha(0.08);
        c.border_strong = Color::WHITE.alpha(0.12);
    } else {
        c.border_weak = oklch(0.9, 0.005, 300.0);
        c.border_muted = oklch(0.9, 0.005, 300.0);
        c.border_strong = oklch(0.85, 0.005, 300.0);
    }
    // The accent in two tones: a fill white text reads on (buttons, Send, badges), and an ink that
    // reads on the card (links, focus, accent words and icons).
    let (fill, ink) = accent_tones(accent, dark);
    c.bg_accent = fill;
    c.text_accent = ink;
    c.icon_accent = ink;
    c.border_focus = ink;
    c.border_active = ink;
    c.bg_icon_button_contrast = fill;
    c.submit_icon = Color::WHITE;
    c.submit_fg = Color::WHITE;
    // Status colours as bright as the screen shows them at their lightness; the neutral kit's
    // were greyer than the web client's.
    let state = |h: f32| rune_kit::StateColors {
        bg: vivid(if dark { 0.28 } else { 0.95 }, 0.06, h),
        fg: vivid(if dark { 0.76 } else { 0.52 }, 0.22, h),
        border: vivid(if dark { 0.42 } else { 0.85 }, 0.12, h),
        icon: vivid(if dark { 0.76 } else { 0.52 }, 0.22, h),
    };
    c.success = state(150.0);
    c.warning = state(75.0);
    c.danger = state(25.0);
    c.info = state(256.0);
}

/// An accent's fill and ink for an appearance. The fill is dark enough for white text on it
/// (4.5:1); the ink is as light as reads on the card. Graphite has no hue: its fill is a deep
/// grey and its ink the text's own colour.
pub fn accent_tones(accent: Accent, dark: bool) -> (Color, Color) {
    let hue = match accent {
        Accent::Grape => 300.0,
        Accent::Wine => 355.0,
        Accent::Vine => 150.0,
        Accent::Amber => 55.0,
        Accent::Sky => 240.0,
        Accent::Graphite => {
            return if dark {
                (oklch(0.46, 0.0, 0.0), oklch(0.92, 0.0, 0.0))
            } else {
                (oklch(0.32, 0.0, 0.0), oklch(0.32, 0.0, 0.0))
            };
        }
    };
    if dark { (vivid(0.52, 0.2, hue), vivid(0.76, 0.16, hue)) } else { (vivid(0.5, 0.22, hue), vivid(0.5, 0.22, hue)) }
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
/// Diagrams label in the body's face, and equations are typeset at twice their size in points:
/// sharp on a Retina screen, and scaled down cleanly on any other.
pub fn markdown_style(k: &Kit) -> rune_kit::MarkdownStyle {
    let heading = rune::TextStyle { weight: 600.0, ..k.ty.ui };
    rune_kit::MarkdownStyle::from_kit(k)
        .body_font(k.ty.ui)
        .heading_font(1, title(k))
        .heading_font(2, heading)
        .heading_font(3, heading)
        .code_block_font(k.ty.mono)
        .math_scale(2.0)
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
    let dark = app.prefs.theme.is_dark(cx.system_dark());
    let k = window_kit(app, dark);
    avatar::begin_view(cx.is_reduced_motion());
    // Tooltips (every `.help`) in the kit's look and theme, rather than the system's: they match
    // the menus beside them, follow the app's light or dark, and show on keyboard focus too. Solid,
    // as the menus are, whatever the window's Transparency.
    let solid = kit(dark, app.prefs.text_size, app.prefs.accent);
    cx.help_look(rune_kit::TooltipStyle::from_kit(solid, rune_kit::TooltipAppearance::Compact).help_look());
    // The window: the top bar across it, then the rail and the list on the window's colour, and
    // the chat (with its details) raised on a card.
    // The card keeps a gap to the window's right and bottom edges: padding here, so its own
    // height (all that's left) never runs past the window.
    // The window's width as layout gives it, on the first frame too (before `window_resized`
    // hears of it), so a narrow window never lays out a frame as a wide one.
    let narrow = cx.layout_with("root", |r| r[2]).map_or_else(|| app.is_narrow(), |w| w < crate::app::NARROW);
    let thread = app.thread_shown();
    let right_shown = if narrow { app.right_floating } else { app.right.is_open() };
    // In a narrow window the list folds away while the details or a thread are open, so the
    // chat (or the thread in its place) keeps the room to be read.
    let fold_list = narrow && app.pane == Pane::Chat && (thread || app.right_floating);
    let mut panes =
        row().key("panes").w_full().grow(1.0).min_h(0.0).pr(CARD_GAP).pb(CARD_GAP).child(rail::view(app, k));
    // The board, the Marketplace and Usage take the list's place: they have room for every column
    // then.
    if app.left.is_open() && !matches!(app.pane, Pane::Board | Pane::Market | Pane::Usage) && !fold_list {
        let list = if app.pane == Pane::Settings { settings::nav(app, k) } else { sidebar::view(app, k) };
        // With Transparency on the list has a tint of its own, so it's a card as the chat is:
        // rounded, edged, and kept the chat's gap from it (the row keeps the bottom one).
        let list = if style::clear(k) {
            let card = list
                .grow(1.0)
                .min_h(0.0)
                .radius(CARD_RADIUS)
                .clip_rounded(CARD_RADIUS)
                .fill(style::list_fill(k))
                .border(1.0, k.c.border_weak);
            col().w_full().h_full().pr(CARD_GAP).child(card)
        } else {
            list
        };
        panes = panes.child(panes::docked(
            "left",
            tr("Width of the list"),
            &app.left,
            |s: &mut App| &mut s.left,
            true,
            list,
            k,
        ));
    }
    let details = match (app.pane, app.selected_channel()) {
        (Pane::Chat, Some(channel)) if right_shown && !thread => {
            Some(details::view(app, channel, k).fill(style::side_fill(k)))
        }
        _ => None,
    };
    let main = main_pane(app, k, cx, narrow && thread);
    // The browser takes the details' place beside whatever's open, and stays as chats change.
    let inside = if app.browser_fits() {
        let panel = browser::view(app, k);
        row().w_full().grow(1.0).min_h(0.0).child(main).child(panes::docked(
            "browser-pane",
            tr("Width of the browser"),
            &app.browser.pane,
            |s: &mut App| &mut s.browser.pane,
            false,
            panel,
            k,
        ))
    } else if let (true, false, Some(channel)) = (thread, narrow, app.selected_channel()) {
        // The thread takes the details' place while it's open.
        let pane = thread::pane(app, channel, false, k).fill(style::side_fill(k));
        row().w_full().grow(1.0).min_h(0.0).child(main).child(panes::docked(
            "thread-pane",
            tr("Width of the thread"),
            &app.thread.pane,
            |s: &mut App| &mut s.thread.pane,
            false,
            pane,
            k,
        ))
    } else {
        match details {
            Some(details) if narrow => {
                // Floating over the chat from the right edge, under its header, so the header's
                // button that hides it stays in reach.
                let float = style::float(el())
                    .key("right")
                    .pin(None, Some(style::HEADER), Some(0.0), Some(0.0))
                    .w(app.right.width())
                    .fill(k.c.surface_raised)
                    .border(1.0, k.c.border_weak)
                    .child(details);
                row().w_full().grow(1.0).min_h(0.0).child(col().grow(1.0).min_w(0.0).h_full().child(main).child(float))
            }
            Some(details) => row().w_full().grow(1.0).min_h(0.0).child(main).child(panes::docked(
                "right",
                tr("Width of the details"),
                &app.right,
                |s: &mut App| &mut s.right,
                false,
                details,
                k,
            )),
            None => row().w_full().grow(1.0).min_h(0.0).child(main),
        }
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
    let base = col().key("root").w_full().h_full();
    // With Transparency on, the window's colour turns to the desktop blurred behind it, tinted so
    // words stay readable, and the card and its panes tint it too, rather than covering it. Where
    // the system can't blur (headless renders), Rune draws the tints as they are.
    let base = if style::clear(k) { base.system_material(rune::SystemMaterial::Popover) } else { base };
    let base = base.fill(k.c.page);
    let base = base
        .on_layout(|s: &mut App, [_, _, width, _]| s.window_resized(width))
        .child(topbar::view(app, k))
        .child(panes.child(card));
    // Popovers draw over everything: the model picker, while the agent page has it open.
    let mut overlays = if app.pane == Pane::AgentEditor { agent_editor::overlays(app, k) } else { Vec::new() };
    overlays.extend(topbar::overlays(app, k));
    overlays.extend(details::overlays(app, k));
    overlays.extend(rail::overlays(app, k));
    overlays.extend(help::overlays(app, k));
    overlays.extend(settings::overlays(app, k));
    overlays.extend(palette::overlays(app, k));
    overlays.extend(shortcuts::overlays(app, k));
    overlays.extend(context::overlays(app, k));
    overlays.extend(chat::model_overlays(app, k));
    overlays.extend(activity::overlays(app, k));
    overlays.extend(thread::overlays(app, k));
    overlays.extend(workflow_palette::overlays(app, k));
    overlays.extend(workflow_fields::overlays(app, k));
    rune_kit::root(base, overlays)
}

/// The chat card's distance from the window's right and bottom edges, and its corners.
const CARD_GAP: f32 = 8.0;
const CARD_RADIUS: f32 = 12.0;

/// The card's main pane. `thread_here`: a narrow window's open thread, in the chat's place.
fn main_pane(app: &App, k: &Kit, cx: &Cx<App>, thread_here: bool) -> El {
    let body = match (app.pane, app.selected_channel()) {
        (Pane::Chat, Some(channel)) if thread_here => thread::pane(app, channel, true, k),
        (Pane::Chat, Some(channel)) => chat::view(app, channel, k),
        (Pane::ChannelEditor, _) => channel_editor::view(app, k),
        (Pane::WorkflowEditor, _) => workflow_editor::view(app, k, cx),
        (Pane::Connect, _) => connect::view(app, k),
        (Pane::Settings, _) => settings::view(app, k),
        (Pane::Changes, _) => changes::view(app, k),
        (Pane::Board, _) => board::view(app, k),
        (Pane::Needs, _) => needs::view(app, k),
        (Pane::Market, _) => market::view(app, k),
        // Usage lays its parts side by side where the window has room, so it reads the window's
        // width as layout has it: `app.width` is a frame behind on the first one.
        (Pane::Usage, _) => usage::view(app, cx.layout_with("root", |r| r[2]).unwrap_or(app.width), k),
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
    plan_usage_line(app, app.core.plan_usage(kind))
}

/// How much of a plan is used, window by window, in a line ("5-hour 62% (until 3:00 PM) ·
/// Weekly 18%"); `None` while nothing's known.
pub fn plan_usage_line(app: &App, windows: &[rtveli_core::model::UsageWindow]) -> Option<String> {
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

/// `content`, scrolling in the space left to it, keyed `key`, with the kit's scroll bar (shown as
/// the computer's "Show scroll bars" setting says). Padding goes on `content`, never on the
/// scroller: a scroller doesn't count its own bottom padding, so the end of a page would sit flush
/// against the window, cut off, with nothing left to scroll.
pub fn scrolling(key: impl Into<String>, content: El, k: &Kit) -> El {
    col()
        .key(key.into())
        .w_full()
        .child(content)
        .scroll(ScrollSpec { stick_bottom: false })
        .grow(1.0)
        .min_h(0.0)
        .scroll_bar(k)
}

/// A path as people read it: the home folder as `~`.
pub fn tidy_path(path: &std::path::Path) -> String {
    tidy_path_in(path, std::env::var("HOME").ok().as_deref())
}

/// [`tidy_path`] with `home` as the home folder. Only whole folders match: with home `/Users/ada`,
/// `/Users/adam/w` stays as it is.
fn tidy_path_in(path: &std::path::Path, home: Option<&str>) -> String {
    let rest = home.filter(|h| !h.is_empty()).and_then(|home| path.strip_prefix(home).ok());
    match rest {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_in_the_home_folder_are_shortened_only_at_a_whole_folder() {
        use std::path::Path;
        let home = Some("/Users/ada");
        assert_eq!(tidy_path_in(Path::new("/Users/ada/work"), home), "~/work");
        assert_eq!(tidy_path_in(Path::new("/Users/ada"), home), "~");
        assert_eq!(tidy_path_in(Path::new("/Users/adam/w"), home), "/Users/adam/w");
        assert_eq!(tidy_path_in(Path::new("/srv/rtveli/a"), home), "/srv/rtveli/a");
        assert_eq!(tidy_path_in(Path::new("/Users/ada/work"), None), "/Users/ada/work");
    }

    /// WCAG contrast between two opaque colours (linear sRGB, so luminance is a weighted sum).
    fn contrast(a: Color, b: Color) -> f32 {
        let lum = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// Every accent works in both appearances: white reads on its fill (buttons, Send, badges),
    /// its ink reads on the card (links, accent words), and so do muted words.
    #[test]
    fn every_accent_reads_on_its_fill() {
        let mut short = Vec::new();
        for dark in [false, true] {
            for accent in Accent::ALL {
                let k = kit(dark, TextSize::Default, accent);
                let fill = contrast(Color::WHITE, k.c.bg_accent);
                let ink = contrast(k.c.text_accent, k.c.bg_base);
                if fill < 4.5 || ink < 4.5 {
                    short.push(format!("{accent:?} dark={dark}: white on fill {fill:.2}, ink on card {ink:.2}"));
                }
            }
            let k = kit(dark, TextSize::Default, Accent::default());
            let muted = contrast(k.c.text_muted, k.c.bg_base);
            if muted < 4.5 {
                short.push(format!("muted on card dark={dark}: {muted:.2}"));
            }
        }
        assert!(short.is_empty(), "too little contrast:\n{}", short.join("\n"));
    }

    /// The colours the web client and the iOS app copy, as hex: run with `--nocapture`.
    #[test]
    fn palette_as_hex() {
        for dark in [false, true] {
            let k = kit(dark, TextSize::Default, Accent::default());
            println!(
                "dark={dark} window={} card={} button={} border={}",
                k.c.bg_deep.hex(),
                k.c.bg_base.hex(),
                k.c.bg_button_neutral.hex(),
                k.c.border_weak.hex()
            );
            println!("  text={} muted={} faint={}", k.c.text_base.hex(), k.c.text_muted.hex(), k.c.text_faint.hex());
            for (name, s) in [("ok", k.c.success), ("warn", k.c.warning), ("bad", k.c.danger), ("info", k.c.info)] {
                println!("  {name} fg={} bg={}", s.fg.hex(), s.bg.hex());
            }
            for accent in Accent::ALL {
                let (fill, ink) = accent_tones(accent, dark);
                println!("  {accent:?} fill={} ink={}", fill.hex(), ink.hex());
            }
            println!(
                "  subtle={} hover={} selected={} track={} chosen={}",
                style::subtle(k).hex(),
                style::hovered(k).hex(),
                style::selected(k).hex(),
                style::track(k).hex(),
                style::chosen(k).hex()
            );
        }
    }
}
