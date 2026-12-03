//! The palette over everything (Cmd+K): a search field, then chats, actions and the messages that
//! match, with the words that matched in bold.

use rtveli_core::model::SearchHit;
use rtveli_i18n::tr;
use rune::{El, Key, ScrollSpec, Span, col, el, icon, row, text};
use rune_kit::glyphs::SEARCH;
use rune_kit::{Kit, Placement, ScrollBar, TextInput};

use super::{avatar, icons, style};
use crate::app::{App, Item, Palette, Target};

/// The most the list grows before it scrolls.
const LIST_HEIGHT: f32 = 380.0;

/// The palette's layer: a scrim that closes it, and the panel near the top.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    let Some(palette) = &app.palette else { return Vec::new() };
    // The panel floats on the window's kit; what's in it is drawn on the panel's own.
    let outer = k;
    let k = &style::on_float(outer);
    let items = app.palette_items();
    let mut list = col().key("palette-items").w_full().gap(2.0).padding(6.0);
    for (i, item) in items.iter().enumerate() {
        list = list.child(line(app, i, item, i == palette.chosen, k));
    }
    if items.is_empty() {
        let note = match &palette.hits {
            Err(e) => e.clone(),
            Ok(_) => tr("Nothing matches."),
        };
        list = list.child(text(note).key("palette-empty").font(k.ty.small).color(k.c.text_muted).padding(10.0));
    } else if let Err(e) = &palette.hits {
        list = list.child(text(e.clone()).key("palette-error").font(k.ty.small).color(k.c.danger.fg).padding(10.0));
    }
    let panel = col()
        .key("palette")
        .role("dialog")
        .label(tr("Go to or search"))
        .w_full()
        .max_w(super::style::DIALOG)
        .child(row().w_full().padding(10.0).child(field(palette, k)))
        .child(crate::ui::separator(k))
        // Padded inside what scrolls, so the last item keeps its margin.
        .child(col().w_full().child(list).scroll(ScrollSpec { stick_bottom: false }).max_h(LIST_HEIGHT).scroll_bar(k))
        .modal(true, App::close_palette)
        .modal_click_outside(true);
    vec![
        el().key("palette-scrim").absolute(0.0, 0.0).w_full().h_full().fill(k.alpha(k.c.black, 0.4)).a11y_hidden(),
        col()
            .key("palette-layer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(16.0)
            .pt(72.0)
            .items_center()
            // It drops from the top of the window, so it grows down from its top edge.
            .child(style::grow_in(style::floating(panel, outer), Placement::Bottom)),
    ]
}

fn field(palette: &Palette, k: &Kit) -> El {
    TextInput::new(&palette.query)
        .placeholder(tr("Go to a chat, agent or workflow, or search what was said"))
        .leading_icon(&SEARCH)
        .plain()
        .width(None)
        .active_descendant(Some(format!("palette-item-{}", palette.chosen)))
        .on_edit(|s: &mut App| match &mut s.palette {
            Some(palette) => &mut palette.query,
            // Closed between the key and its edit: edit a scratch field.
            None => &mut s.search,
        })
        .on_change(|s: &mut App, _| s.palette_edited())
        .on_key(|s: &mut App, key, tx| match key.key {
            Key::Down => {
                s.palette_move(1);
                tx.scroll_into_view_in("palette-items", chosen_key(s));
                true
            }
            Key::Up => {
                s.palette_move(-1);
                tx.scroll_into_view_in("palette-items", chosen_key(s));
                true
            }
            Key::Escape => {
                s.close_palette();
                true
            }
            _ => false,
        })
        .on_submit(|s: &mut App, tx| s.palette_go(None, tx))
        .build(k)
        .key("palette-input")
}

fn chosen_key(app: &App) -> String {
    format!("palette-item-{}", app.palette.as_ref().map_or(0, |p| p.chosen))
}

fn line(app: &App, i: usize, item: &Item, chosen: bool, k: &Kit) -> El {
    let face = match &item.target {
        Target::Agent(agent) | Target::Aside(agent) => avatar::agent(app, *agent, 24.0),
        Target::Message(hit) => match &hit.author {
            rtveli_core::model::Author::Agent(a) => avatar::agent(app, a.id, 24.0),
            _ => glyph(&icons::MESSAGE_SQUARE, k),
        },
        Target::Channel(_) => row()
            .size(24.0, 24.0)
            .radius(7.0)
            .fill(super::style::hovered(k))
            .center()
            .child(icon(&icons::HASH, 14.0).color(k.c.text_muted)),
        Target::Workflow(_) | Target::NewWorkflow => glyph(&icons::WORKFLOW, k),
        Target::ImportWorkflow => glyph(&icons::UPLOAD, k),
        Target::NewAgent => glyph(&icons::BOT, k),
        Target::NewChannel => glyph(&icons::HASH, k),
        Target::NewTask => glyph(&icons::LIST_TODO, k),
        Target::Settings => glyph(&icons::SETTINGS, k),
        Target::Usage => glyph(&icons::CHART_COLUMN, k),
        Target::ToggleLeft => glyph(&icons::PANEL_LEFT, k),
        Target::ToggleRight => glyph(&icons::PANEL_RIGHT, k),
        Target::CheckUpdates => glyph(&icons::INFO, k),
        Target::RestartToUpdate => glyph(&icons::DOWNLOAD, k),
    };
    let title = match &item.target {
        Target::Message(hit) => matched(hit, k),
        _ => text(item.title.clone()).font(k.ty.ui_medium).color(k.c.text_base).truncate(),
    };
    let row = row()
        .key(format!("palette-item-{i}"))
        .role("option")
        .label(item.title.clone())
        .w_full()
        .px(10.0)
        .py(7.0)
        .gap(10.0)
        .radius(8.0)
        .center_y()
        .child(face)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(1.0)
                .child(title)
                .child(text(item.detail.clone()).font(k.ty.small).color(k.c.text_muted).truncate()),
        )
        .on_press_tx(move |s: &mut App, tx| s.palette_go(Some(i), tx));
    if chosen { row.fill(super::style::selected(k)) } else { k.interactive(row) }
}

fn glyph(glyph: &'static rune::Icon, k: &Kit) -> El {
    row()
        .size(24.0, 24.0)
        .radius(7.0)
        .fill(super::style::hovered(k))
        .center()
        .child(icon(glyph, 15.0).color(k.c.text_muted))
}

/// A search hit's words, the matched ones in bold.
fn matched(hit: &SearchHit, k: &Kit) -> El {
    let mut said = String::new();
    let mut spans = Vec::new();
    for (run, hit) in hit.runs() {
        let start = said.len();
        // One line: the snippet's line breaks read as spaces.
        said.push_str(&run.replace(['\n', '\r'], " "));
        if hit {
            spans.push(Span::new(start, said.len()).bold().color(k.c.text_strong));
        }
    }
    text(said).spans(spans).font(k.ty.ui).color(k.c.text_base).truncate()
}
