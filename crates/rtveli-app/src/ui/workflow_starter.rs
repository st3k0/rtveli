//! A new workflow's start: the chooser on the empty canvas (Blank, the templates, Import a
//! file…), and the panel's Agents group, which matches the agents a template or a file names to
//! the channel's.

use rtveli_core::workflow_file::Origin;
use rtveli_i18n::{mark, tr, trf};
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{form, icons, style};
use crate::app::App;

/// The chooser's widest, and the canvas width below which its cards go in one column.
const WIDTH: f32 = 640.0;
const ONE_COLUMN: f32 = 560.0;
/// Room left above it for the palette floating over the canvas's top.
const TOP: f32 = style::M + 32.0 + style::S;

/// The chooser over the canvas `width` wide, in place of the empty slot. The header already says
/// "New workflow", so it has no title of its own.
pub fn starter(app: &App, width: f32, k: &Kit) -> El {
    let columns = if width > 0.0 && width < ONE_COLUMN { 1 } else { 2 };
    // Before the canvas's width is known (its first frame), as wide as it may be.
    let inner = (if width > 0.0 { WIDTH.min(width) } else { WIDTH }) - 2.0 * style::L;
    let card_w = ((inner - style::M * (columns - 1) as f32) / columns as f32).floor();
    let mut cards = vec![card(
        "workflow-template-blank".into(),
        &icons::PLUS,
        tr("Blank"),
        tr("Just the Start card. Add steps yourself."),
        super::workflow_start::start_words(None),
        Box::new(App::start_blank),
        k,
    )];
    for offered in crate::app::offered_templates() {
        let id = offered.template.id.clone();
        let trigger = offered.template.file.trigger.as_ref();
        cards.push(card(
            format!("workflow-template-{id}"),
            super::workflow_start::start_icon(trigger),
            offered.title,
            offered.description,
            super::workflow_start::start_words(trigger),
            Box::new(move |s: &mut App| s.start_from_template(&id)),
            k,
        ));
    }
    let mut grid = col().key("workflow-templates").w_full().gap(style::M);
    let mut cards = cards.into_iter().peekable();
    while cards.peek().is_some() {
        let mut line = row().w_full().gap(style::M);
        for card in cards.by_ref().take(columns) {
            line = line.child(card.w(card_w));
        }
        grid = grid.child(line);
    }
    let import = Button::new(tr("Import a file…"))
        .variant(ButtonVariant::GhostMuted)
        .icon(&icons::UPLOAD)
        .on_press_tx(App::import_workflow)
        .build(k)
        .key("workflow-import");
    let mut below = col().w_full().gap(style::XS).child(row().child(import));
    if let Some(error) = &app.workflow_editor.import_error {
        below = below.child(
            text(error.clone()).key("workflow-import-error").font(k.ty.small).color(k.c.danger.fg).wrap().w_full(),
        );
    }
    let chooser = col()
        .key("workflow-starter")
        .w(inner + 2.0 * style::L)
        .padding(style::L)
        .gap(style::M)
        .child(
            text(tr("Start from a blank canvas, a template, or a file."))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .w_full(),
        )
        .child(grid)
        .child(below);
    // Centred across, below the palette; it scrolls when the canvas is too short for it.
    let centred = row().w_full().pt(TOP).pb(style::L).justify_center().child(chooser);
    super::scrolling("workflow-starter-scroll", centred, k)
}

/// One of the chooser's cards: a tile with how it starts, its name, what it does, and when it
/// starts. Pressing it (or Return on it) fills the editor.
fn card(
    key: String,
    glyph: &'static rune::Icon,
    title: String,
    line: String,
    start: String,
    press: Box<dyn Fn(&mut App)>,
    k: &Kit,
) -> El {
    let words = col()
        .gap(2.0)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(text(title.clone()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
        .child(text(line).font(k.ty.small).color(k.c.text_muted).wrap().max_lines(2).w_full())
        .child(text(start).font(k.ty.small).color(k.c.text_faint).truncate().mt(2.0));
    let card = row()
        .key(key)
        .role("button")
        .label(title)
        .focusable(true)
        .focus_ring(2.0, -2.0, k.c.border_focus)
        .padding(style::M)
        .gap(style::M)
        .radius(style::R_CARD)
        .border(1.0, k.c.border_weak)
        .fill(style::subtle(k))
        .child(style::icon_tile(glyph, style::FACE_MEMBER, k))
        .child(words)
        .on_press(move |s: &mut App| press(s));
    k.interactive(card)
}

/// The panel's Agents group, while a new workflow has agents a template or a file named: a row
/// for each, with the channel's agents to choose from.
pub fn agents(app: &App, k: &Kit) -> Option<El> {
    let editor = &app.workflow_editor;
    let slots = editor.slots();
    if slots.is_empty() {
        return None;
    }
    let channel = editor.channel.and_then(|c| app.core.channel(c));
    let name = channel.map(|c| c.name().to_string()).unwrap_or_default();
    let members: Vec<_> =
        channel.map(|c| c.spec.members.iter().filter_map(|&a| app.core.agent(a)).collect()).unwrap_or_default();
    // Without a channel (none made yet) there's nobody to choose from, and no channel to name.
    let help = match channel {
        Some(_) => trf("Choose who does each part in #{channel}.", &[("channel", &name)]),
        None => tr("Choose who does each part."),
    };
    let mut body = col()
        .key("workflow-match")
        .w_full()
        .gap(style::M)
        .child(text(help).font(k.ty.small).color(k.c.text_muted).wrap().w_full());
    if channel.is_some() && members.is_empty() {
        let add = Button::new(trf("Add an agent to #{channel}", &[("channel", &name)]))
            .variant(ButtonVariant::GhostMuted)
            .icon(&icons::PLUS)
            .on_press(App::new_agent)
            .build(k)
            .key("workflow-match-add");
        body = body
            .child(text(tr("This channel has no agents yet.")).font(k.ty.small).color(k.c.warning.fg).wrap().w_full())
            .child(row().child(add));
        return Some(form::group(mark("Agents"), "", body, k));
    }
    let from_file = editor.origin == Some(Origin::Import);
    for (n, slot) in (1..).zip(&slots) {
        let key = format!("workflow-match-{n}");
        let picked = editor.slot_pick(slot);
        let mut chips = row().w_full().gap(style::S).flex_wrap();
        for agent in &members {
            let (id, slot) = (agent.id, slot.clone());
            chips = chips.child(form::chip(
                format!("{key}-{}", id.0),
                agent.name().to_string(),
                picked == Some(id),
                Some(super::avatar::agent(app, id, style::FACE_INLINE)),
                Box::new(move |s: &mut App| s.pick_slot_agent(&slot, id)),
                k,
            ));
        }
        let mut item = col()
            .key(key.clone())
            .w_full()
            .gap(6.0)
            .child(text(slot.clone()).font(k.ty.ui_medium).color(k.c.text_base).wrap().w_full())
            .child(chips);
        if picked.is_none() {
            let note = if from_file && channel.is_none() {
                trf("No agent named \u{201c}{name}\u{201d}. Choose one.", &[("name", slot)])
            } else if from_file {
                trf(
                    "No agent named \u{201c}{name}\u{201d} in #{channel}. Choose one.",
                    &[("name", slot), ("channel", &name)],
                )
            } else {
                tr("Choose an agent for this.")
            };
            item = item
                .child(text(note).key(format!("{key}-note")).font(k.ty.small).color(k.c.warning.fg).wrap().w_full());
        }
        body = body.child(item);
    }
    Some(form::group(mark("Agents"), "", body, k))
}
