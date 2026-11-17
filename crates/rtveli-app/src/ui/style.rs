//! The window's design system: one scale of space, corners, fills and sizes, and the few pieces
//! every view builds from them (cards, rows, section headers, tags, chips, empty states). The web
//! client mirrors these as custom properties and classes in `style.css`; change both together.
//!
//! A view that needs a number reaches for one here rather than writing its own, so the same role
//! looks the same on every screen.

use rune::{Color, El, Icon, col, el, icon, row, spacer, text};
use rune_kit::Kit;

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

/// The background with a little of the text colour in it: a fill that shows on the background in
/// light and dark alike. Views use the named fills below rather than an amount of their own.
pub fn tone(k: &Kit, amount: f32) -> Color {
    mix(k.c.bg_base, k.c.text_base, amount)
}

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

/// A pane floating over another (the details over a narrow chat).
pub fn float(e: El) -> El {
    e.shadow(8.0, 24.0, Color::BLACK.alpha(0.25))
}

/// A small control floating over content (jump to the latest, a message's actions).
pub fn lift(e: El) -> El {
    e.shadow(2.0, 8.0, Color::BLACK.alpha(0.15))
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
    mix(k.c.bg_base, k.c.bg_accent, 0.16)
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

/// The colour of a meter `used` full: info, then amber past 80%.
pub fn meter_color(used: f32, k: &Kit) -> Color {
    if used >= 0.8 { k.c.warning.fg } else { k.c.info.fg }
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

/// One choice among a few, side by side: the chosen one raised on a sunken track. Each segment is
/// as wide as its label, or with `fill` they share the width given. Segments are keyed
/// `{key}-{i}`.
pub fn segmented(
    key: &str,
    label: String,
    labels: &[String],
    chosen: Option<usize>,
    fill: bool,
    pick: impl Fn(&mut App, usize) + 'static,
    k: &Kit,
) -> El {
    let pick = std::rc::Rc::new(pick);
    let n = labels.len();
    let mut track = row()
        .key(key.to_string())
        .role("radiogroup")
        .label(label)
        .h(30.0)
        .padding(2.0)
        .gap(2.0)
        .radius(R_ROW)
        .fill(track(k));
    if fill {
        track = track.w_full();
    }
    for (i, word) in labels.iter().enumerate() {
        let on = chosen == Some(i);
        let pick = pick.clone();
        let mut seg = row()
            .key(format!("{key}-{i}"))
            .role("radio")
            .label(word.clone())
            .focusable(true)
            .checked(on)
            .position_in_set(i + 1, n)
            .h_full()
            .px(M)
            .radius(R_CHIP)
            .center()
            .child(
                text(word.clone())
                    .font(if on { k.ty.ui_medium } else { k.ty.ui })
                    .color(if on { k.c.text_base } else { k.c.text_muted })
                    .a11y_hidden(),
            )
            .on_press(move |s: &mut App| pick(s, i));
        if fill {
            seg = seg.grow(1.0).shrink().min_w(0.0);
        }
        seg = if on {
            k.elevate(seg.fill(k.c.bg_button_neutral), &k.elevation.button_neutral)
        } else {
            seg.hover(k.c.hover)
        };
        track = track.child(seg);
    }
    track
}
