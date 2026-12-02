//! The window's design system: one scale of space, corners, fills and sizes, and the few pieces
//! every view builds from them (cards, rows, section headers, tags, chips, empty states). The web
//! client mirrors these as custom properties and classes in `style.css`; change both together.
//!
//! A view that needs a number reaches for one here rather than writing its own, so the same role
//! looks the same on every screen.

use rune::{Color, Curve, Easing, El, Icon, Shadow, Transition, Vec2, col, el, icon, row, spacer, text};
use rune_kit::{Kit, Menu, Placement};

use super::icons;
use crate::app::App;

// Space, in points. Page padding is `PAGE`; a card's rows are padded `M` by `ROW_PY`.
pub const XS: f32 = 4.0;
pub const S: f32 = 8.0;
pub const M: f32 = 12.0;
pub const L: f32 = 16.0;
pub const XL: f32 = 20.0;
pub const PAGE: f32 = 24.0;
pub const XXL: f32 = 32.0;
/// A card row's vertical padding: a line of text and a 24-point control fit in 44.
pub const ROW_PY: f32 = 10.0;

// Corners.
/// Chips, inline code, keycaps, tags.
pub const R_CHIP: f32 = 6.0;
/// Rows, inputs, buttons, blocks inside a message.
pub const R_ROW: f32 = 8.0;
/// Cards, popovers, the composer, the window's card.
pub const R_CARD: f32 = 12.0;

// Heights.
/// Every pane's header.
pub const HEADER: f32 = 52.0;
/// A one-line row: a menu item, a settings tab, a step.
pub const ROW: f32 = 32.0;

// Faces (avatars, icon tiles).
pub const FACE_INLINE: f32 = 16.0;
pub const FACE_CHIP: f32 = 20.0;
pub const FACE_MEMBER: f32 = 28.0;
pub const FACE_LIST: f32 = 32.0;
pub const FACE_HERO: f32 = 48.0;
/// A status dot.
pub const DOT: f32 = 8.0;

// Widths.
/// The chat's reading column.
pub const READING: f32 = 760.0;
/// Forms and settings pages.
pub const FORM: f32 = 640.0;
/// Dialogs: the palette, the shortcuts sheet.
pub const DIALOG: f32 = 560.0;
/// The narrowest a menu that drops from a button is: the kit's menus don't widen to their
/// labels, so this fits the longest of ours.
pub const MENU: f32 = 220.0;

/// Whether the window shows the desktop behind it: Transparency is on, and the window is a Mac's,
/// the only one that can.
pub fn see_through(app: &App) -> bool {
    app.prefs.transparent && cfg!(target_os = "macos")
}

/// Whether the window is drawn see-through: the kit was built for Transparency
/// ([`super::window_kit`]), which makes the window's own colour a tint.
pub fn clear(k: &Kit) -> bool {
    k.c.page.a < 1.0
}

/// The kit for a sheet over the window (a dialog), which must hide what's under it: `k` as it is
/// without Transparency.
pub fn solid(k: &Kit) -> Kit {
    let mut kit = k.clone();
    if clear(k) {
        let opaque = &super::kit(k.dark, crate::app::TextSize::Default, crate::app::Accent::default()).c;
        kit.c.page = opaque.page;
        kit.c.bg_base = opaque.bg_base;
        kit.c.layer_01 = opaque.layer_01;
        kit.c.bg_button_neutral = opaque.bg_button_neutral;
    }
    kit
}

/// A pane docked beside the chat inside its card (the details, the browser, a workflow's panel):
/// the card, or with Transparency on a shade darker than the chat, as the list is, so the two
/// frame it.
pub fn side_fill(k: &Kit) -> Color {
    if clear(k) { shade(k).alpha(if k.dark { 0.45 } else { 0.5 }) } else { k.c.bg_base }
}

/// The list beside the rail: on the window's colour, or with Transparency on a shade darker,
/// as the details are.
pub fn list_fill(k: &Kit) -> Color {
    if clear(k) { shade(k).alpha(if k.dark { 0.4 } else { 0.45 }) } else { Color::TRANSPARENT }
}

/// What darkens the sides with Transparency on: the window's own grey in the dark, and in the
/// light a neutral grey a step under it, since the window's near-white over the desktop only
/// paled it.
pub fn shade(k: &Kit) -> Color {
    if k.dark { k.c.bg_deep } else { rune::oklch(0.9, 0.006, 300.0) }
}

/// A page's own background inside the card (the workflow canvas): nothing with Transparency on,
/// so the card's tint is the one that shows, rather than the card's colour painted over it again.
pub fn page_fill(k: &Kit) -> Color {
    if clear(k) { Color::TRANSPARENT } else { k.c.bg_base }
}

/// The background with a little of the text colour in it: a fill that shows on the background in
/// light and dark alike. Views use the named fills below rather than an amount of their own.
/// With Transparency on it's the text colour as a wash, so what's under it still shows through.
pub fn tone(k: &Kit, amount: f32) -> Color {
    if clear(k) {
        k.c.text_base.alpha(amount * if k.dark { WASH } else { 1.0 })
    } else {
        mix(k.c.bg_base, k.c.text_base, amount)
    }
}

/// How much stronger a [`tone`]'s wash is than its amount, so a wash over the tinted desktop shows
/// about as much as the solid mix does over the card.
const WASH: f32 = 1.5;

/// `t` of the way from `a` to `b` in Oklab, as the web client's `color-mix(in oklab, …)` does.
/// `Color::mix` goes straight in linear light, where 4% of white over a dark card is a big step
/// and 4% of black over white hardly any.
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let (x, y) = (a.to_oklab(), b.to_oklab());
    Color::from_oklab([0, 1, 2, 3].map(|i| x[i] + (y[i] - x[i]) * t))
}

/// Cards and blocks: a box that sits on the background without shouting.
pub fn subtle(k: &Kit) -> Color {
    tone(k, 0.04)
}

/// Under the pointer, where the kit's own hover overlay doesn't apply.
pub fn hovered(k: &Kit) -> Color {
    tone(k, 0.06)
}

/// The chosen row, tab, segment or chip, everywhere.
pub fn selected(k: &Kit) -> Color {
    tone(k, 0.09)
}

/// Your own messages, and a small pill's fill (a tag, a keycap).
pub fn bubble(k: &Kit) -> Color {
    tone(k, 0.09)
}

/// The empty part of a meter.
pub fn track(k: &Kit) -> Color {
    tone(k, 0.1)
}

/// The filled part of a bar that only measures (a share of spending): plain on purpose, so the
/// colours stay with the meters that warn.
pub fn measure(k: &Kit) -> Color {
    tone(k, 0.45)
}

/// A line across a chart, behind its bars.
pub fn gridline(k: &Kit) -> Color {
    tone(k, 0.08)
}

/// A pane floating over another (the details over a narrow chat).
pub fn float(e: El) -> El {
    e.shadow(8.0, 24.0, Color::BLACK.alpha(0.25))
}

/// A small control floating over content (jump to the latest, a message's actions).
pub fn lift(e: El) -> El {
    e.shadow(2.0, 8.0, Color::BLACK.alpha(0.15))
}

/// A button that opens one of the kit's menus, wrapped as the kit wraps a trigger
/// (`{key}-trigger`, saying whether the menu is open). The menu itself is built among the
/// window's overlays ([`menu_layer`]), and anchors to this wrapper by its key.
pub fn menu_trigger(key: &str, open: bool, button: El, k: &Kit) -> El {
    Menu::new(key).trigger(button).open(open).build(k, &mut Vec::new())
}

/// What an open menu puts over the window: the press outside that closes it, and the menu on
/// the `from` side of its [`menu_trigger`] (a context menu opens below where the right-click
/// landed, so it passes `BottomStart`). It floats as every list over the window does
/// ([`floating`]).
pub fn menu_layer(menu: Menu, from: Placement, k: &Kit) -> Vec<El> {
    let mut layer = Vec::new();
    let _ = menu.placement(from).inner_border(0.0).padding(XS).build(&floating_kit(k), &mut layer);
    finish_floating(&mut layer, from);
    layer
}

/// What floats over the window — menus, dropdowns, pickers, suggestions — is one solid card:
/// 12-point corners, its own fill ([`floating_fill`]), a deep soft shadow and a hairline only
/// just lighter (or darker) than what's behind it. Not the kit's grey outline, which read as a
/// frame drawn round it.
pub fn floating(e: El, k: &Kit) -> El {
    k.elevate(e.radius(R_CARD).fill(floating_fill(k)), &floating_shadows(k))
}

/// The kit for what's drawn inside a [`floating`] surface: the same kit, its background the
/// surface's fill, so the fills measured from it ([`hovered`], [`selected`]) still show on the
/// surface. In the dark the surface is itself a step lighter than the card, and a row hovered by
/// the card's measure would match it exactly. Build the surface itself with the outer kit.
pub fn on_float(k: &Kit) -> Kit {
    let mut kit = k.clone();
    kit.c.bg_base = floating_fill(k);
    kit
}

/// A floating surface's fill. In light, the card's white, which its shadow sets off. In the
/// dark a shadow hardly shows, so it's a step lighter than the card, as the system's own dark
/// menus are: over the chat or a form it would otherwise have no edge but its hairline.
fn floating_fill(k: &Kit) -> Color {
    if k.dark { mix(k.c.surface_raised, k.c.text_base, 0.06) } else { k.c.surface_raised }
}

/// The kit to build the kit's own floating lists (menus, a `Select`'s options) with, so they take
/// [`floating`]'s fill and shadow. Their corners are set after, by [`finish_floating`].
pub fn floating_kit(k: &Kit) -> Kit {
    let mut kit = k.clone();
    kit.c.layer_01 = floating_fill(k);
    kit.elevation.floating = floating_shadows(k);
    kit
}

/// A kit-built list's last touches, once the kit has put it in `layer`: [`floating`]'s corners,
/// and [`grow_in`]. The kit mounts the list's surface last; only submenus would follow it, and
/// ours have none.
pub fn finish_floating(layer: &mut Vec<El>, from: Placement) {
    if let Some(surface) = layer.pop() {
        layer.push(grow_in(surface.radius(R_CARD), from));
    }
}

fn floating_shadows(k: &Kit) -> Vec<Shadow> {
    let edge = if k.dark { Color::WHITE.alpha(0.1) } else { Color::BLACK.alpha(0.08) };
    let shade = Color::BLACK.alpha(if k.dark { 0.45 } else { 0.12 });
    vec![
        Shadow { y: 12.0, blur: 32.0, color: shade, ..Shadow::default() },
        Shadow { y: 2.0, blur: 6.0, color: shade.alpha(shade.a * 0.6), ..Shadow::default() },
        Shadow { spread: 1.0, color: edge, ..Shadow::default() },
    ]
}

/// A floating surface's entrance: it fades in growing from the corner nearest what opened it,
/// so the eye follows where it came from, and fades out a little faster. The kit's lists appear
/// at once. It plays in a commit typing makes too, for lists that open as you type.
pub fn grow_in(e: El, from: Placement) -> El {
    e.transition(Transition::scale_anchor(0.96, grows_from(from)))
        .transition_motion(Curve::tween(0.14, Easing::EASE_OUT), Curve::tween(0.1, Easing::EASE_IN))
        .enter_in_instant()
}

/// The corner of a floating surface nearest what it opened from, as a fraction of its size: the
/// point it grows out of and shrinks back into.
fn grows_from(from: Placement) -> Vec2 {
    use Placement as P;
    let (x, y) = match from {
        P::Bottom => (0.5, 0.0),
        P::BottomStart => (0.0, 0.0),
        P::BottomEnd => (1.0, 0.0),
        P::Top => (0.5, 1.0),
        P::TopStart => (0.0, 1.0),
        P::TopEnd => (1.0, 1.0),
        P::Right => (0.0, 0.5),
        P::RightStart => (0.0, 0.0),
        P::RightEnd => (0.0, 1.0),
        P::Left => (1.0, 0.5),
        P::LeftStart => (1.0, 0.0),
        P::LeftEnd => (1.0, 1.0),
    };
    Vec2::new(x, y)
}

/// A line across, between rows or under a header.
pub fn separator(k: &Kit) -> El {
    el().w_full().h(1.0).fill(k.c.border_weak)
}

/// A coloured dot, for a status.
pub fn dot(color: Color, size: f32) -> El {
    el().size(size, size).radius(size / 2.0).fill(color)
}

/// A pane header that drags the window. The window buttons sit over the top bar's left end on
/// macOS, so headers under it have nothing to keep clear.
pub fn header_bar(key: &str) -> El {
    row().key(key.to_string()).w_full().h(HEADER).px(L).gap(S).center_y().window_drag()
}

/// A pane's title in its header.
pub fn header_title(title: String, k: &Kit) -> El {
    text(title).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink()
}

/// The chevron of something that folds: down while open, right while closed.
pub fn chevron(open: bool, k: &Kit) -> El {
    icon(if open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT }, 14.0).color(k.c.icon_faint)
}

/// A titled part of a page or pane, with how many things it holds. `fold` makes the whole line a
/// button that opens and closes it, its chevron at the end.
pub fn section_header(key: String, title: String, count: Option<usize>, fold: Option<Fold>, k: &Kit) -> El {
    let mut head = row()
        .key(key)
        .w_full()
        .min_h(24.0)
        .gap(6.0)
        .center_y()
        .child(text(title.clone()).font(k.ty.small_medium).color(k.c.text_muted));
    if let Some(count) = count {
        head = head.child(text(count.to_string()).font(k.ty.small).color(k.c.text_faint));
    }
    match fold {
        Some(Fold { open, press }) => head
            .role("button")
            .label(title)
            .focusable(true)
            .expanded(open)
            .child(spacer())
            .child(chevron(open, k))
            .on_press(move |s: &mut App| press(s)),
        None => head,
    }
}

/// How a section folds: whether it's open, and what pressing its header does.
pub struct Fold {
    pub open: bool,
    pub press: Box<dyn Fn(&mut App)>,
}

/// A titled part: its header, then what's in it.
pub fn section(key: String, title: String, count: Option<usize>, body: El, k: &Kit) -> El {
    col().w_full().gap(S).child(section_header(format!("{key}-title"), title, count, None, k)).child(body)
}

/// A box on the background: a card's corners, fill and edge. Callers add padding (`M` for rows,
/// `L` for prose) or use [`card_list`] for divided rows.
pub fn card(k: &Kit) -> El {
    col().w_full().radius(R_CARD).fill(subtle(k)).border(1.0, k.c.border_weak)
}

/// Rows in a card, a line between each. Rows bring their own padding: use [`card_row`].
pub fn card_list(rows: Vec<El>, k: &Kit) -> El {
    let mut out = card(k).clip_rounded(R_CARD);
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            out = out.child(separator(k));
        }
        out = out.child(r);
    }
    out
}

/// A row in a card: padded the same in every card, its pieces in a line.
pub fn card_row() -> El {
    row().w_full().px(M).py(ROW_PY).gap(M).center_y()
}

/// A setting in a card: what it is and what it does on the left, its control on the right.
pub fn setting_row(key: String, title: String, help: String, control: El, k: &Kit) -> El {
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
        .child(text(help).font(k.ty.small).color(k.c.text_muted).wrap().w_full());
    card_row().key(key).gap(L).child(words).child(control)
}

/// A line of muted text where a list has nothing to show, inside a card.
pub fn card_note(line: String, k: &Kit) -> El {
    card_row().child(note(line, k))
}

/// A line of muted text where there's nothing to show.
pub fn note(line: String, k: &Kit) -> El {
    text(line).font(k.ty.small).color(k.c.text_muted).wrap().w_full()
}

/// A pressable row in a list (the sidebar, the settings tabs, members, menus): a face, a title
/// and what goes after them, lit while chosen.
pub fn list_row(key: String, label: String, chosen: bool, k: &Kit) -> El {
    let row = row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .w_full()
        .min_h(ROW)
        .px(S)
        .gap(10.0)
        .radius(R_ROW)
        .center_y();
    if chosen { row.fill(selected(k)).focus_selected(true) } else { k.interactive(row) }
}

/// A title over a line under it, both cut at the width they're given.
pub fn two_lines(title: El, line: Option<El>) -> El {
    let mut lines = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(title);
    if let Some(line) = line {
        lines = lines.child(line);
    }
    lines
}

/// What a [`tag`] says with its colour.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Info,
}

/// A word in a small pill: the program an agent runs on, "Lead", "default".
pub fn tag(word: String, tone: Tone, k: &Kit) -> El {
    let (fill, ink) = match tone {
        Tone::Neutral => (bubble(k), k.c.text_muted),
        Tone::Info => (k.c.info.bg, k.c.info.fg),
    };
    row().px(6.0).h(18.0).radius(R_CHIP).center_y().fill(fill).child(text(word).font(k.ty.small).color(ink).truncate())
}

/// A status as a dot and a word, in a tag.
pub fn status_tag(color: Color, word: String, k: &Kit) -> El {
    row()
        .px(6.0)
        .h(18.0)
        .gap(5.0)
        .radius(R_CHIP)
        .center_y()
        .fill(bubble(k))
        .child(dot(color, 6.0))
        .child(text(word).key("status").font(k.ty.small).color(k.c.text_muted))
}

/// How many: unread messages, things waiting on you.
pub fn badge(count: usize, k: &Kit) -> El {
    let shown = if count > 99 { "99+".to_string() } else { count.to_string() };
    row()
        .h(16.0)
        .min_w(16.0)
        .px(5.0)
        .radius(8.0)
        .center()
        .fill(k.c.bg_accent)
        .child(text(shown).font(rune::TextStyle { weight: 600.0, ..k.ty.small }).color(Color::WHITE))
}

/// A pill that turns something on or off, or picks one of a few: tinted with the accent while
/// on. The caller adds what pressing it does.
pub fn toggle_chip(
    key: String,
    label: String,
    glyph: Option<&'static Icon>,
    face: Option<El>,
    on: bool,
    k: &Kit,
) -> El {
    let ink = if on { k.c.text_base } else { k.c.text_muted };
    let mut chip = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .checked(on)
        .h(26.0)
        .px(10.0)
        .gap(6.0)
        .radius(13.0)
        .center_y()
        .border(1.0, if on { k.c.bg_accent.alpha(0.45) } else { k.c.border_weak });
    if let Some(glyph) = glyph {
        chip = chip.child(icon(glyph, 14.0).color(if on { k.c.text_accent } else { k.c.icon_muted }));
    }
    if let Some(face) = face {
        chip = chip.child(face);
    }
    chip = chip.child(text(label).font(k.ty.small_medium).color(ink).truncate().shrink());
    if on { chip.fill(chosen(k)) } else { k.interactive(chip) }
}

/// What a chip or pick that's on is filled with: a little of the accent.
pub fn chosen(k: &Kit) -> Color {
    if clear(k) { k.c.bg_accent.alpha(0.16 * WASH) } else { mix(k.c.bg_base, k.c.bg_accent, 0.16) }
}

/// An icon on a rounded square, standing in for a face: a channel's `#`, a workflow, a program.
pub fn icon_tile(glyph: &'static Icon, size: f32, k: &Kit) -> El {
    let radius = if size >= FACE_HERO { R_CARD } else { R_ROW };
    row()
        .size(size, size)
        .radius(radius)
        .center()
        .fill(selected(k))
        .child(icon(glyph, (size * 0.5).round()).color(k.c.icon_muted))
}

/// A key as it's drawn on the keyboard.
pub fn keycap(key: String, k: &Kit) -> El {
    row()
        .px(6.0)
        .h(20.0)
        .min_w(20.0)
        .radius(R_CHIP)
        .center()
        .fill(bubble(k))
        .child(text(key).font(k.ty.small_medium).color(k.c.text_base))
}

/// A thin bar `used` (0 to 1) full, in `color`.
pub fn meter(used: f32, color: Color, k: &Kit) -> El {
    let used = used.clamp(0.0, 1.0);
    let mut bar = row().w_full().h(4.0).radius(2.0).fill(track(k));
    if used > 0.0 {
        bar = bar.child(el().h_full().grow(used).radius(2.0).fill(color));
    }
    if used < 1.0 {
        bar = bar.child(el().h_full().grow(1.0 - used));
    }
    bar
}

/// The colour of a meter `used` full: info, amber from 80%, red once it's reached.
pub fn meter_color(used: f32, k: &Kit) -> Color {
    if used >= 1.0 {
        k.c.danger.fg
    } else if used >= 0.8 {
        k.c.warning.fg
    } else {
        k.c.info.fg
    }
}

/// A page or pane with nothing in it yet: an icon, what it would hold, and the way to fill it.
pub fn empty_state(key: &str, glyph: &'static Icon, title: String, body: String, action: Option<El>, k: &Kit) -> El {
    let mut out = col()
        .key(key.to_string())
        .w_full()
        .py(48.0)
        .px(PAGE)
        .gap(S)
        .items_center()
        .child(icon_tile(glyph, 40.0, k))
        .child(text(title).font(k.ty.ui_medium).color(k.c.text_base).mt(XS))
        .child(text(body).font(k.ty.ui).color(k.c.text_muted).wrap().max_w(420.0).align(rune::Align::Center));
    if let Some(action) = action {
        out = out.child(row().mt(S).child(action));
    }
    out
}

/// In place of the answers on a card a member may not answer, for an agent only owners may ask:
/// "Only owners may answer Rusa."
pub fn owners_only(key: String, name: &str, k: &Kit) -> El {
    text(rtveli_i18n::trf("Only owners may answer {name}.", &[("name", name)]))
        .key(key)
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap()
        .w_full()
}
