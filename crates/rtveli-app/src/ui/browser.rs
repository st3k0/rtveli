//! The browser panel: tabs across the top, back, forward, reload and the address, then the page.
//! The page area is only a place: the system's web view is put over it (`crate::pages`), and
//! what's drawn here shows where there's none (headless renders, Linux) or while it loads.

use rtveli_i18n::tr;
use rune::{El, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit, TextInput};

use super::style::{self, M, S};
use super::{avatar, icons, separator};
use crate::app::App;

pub fn view(app: &App, k: &Kit) -> El {
    col()
        .key("browser")
        .w_full()
        .h_full()
        .fill(super::style::side_fill(k))
        .child(tabs(app, k))
        .child(toolbar(app, k))
        .child(separator(k))
        .child(page(app, k))
}

fn tabs(app: &App, k: &Kit) -> El {
    let mut strip = style::header_bar("browser-tabs").px(S).gap(4.0);
    for (i, tab) in app.browser.tabs.iter().enumerate() {
        let shown = i == app.browser.active;
        // An agent's tab says whose it is: what it does there is its own.
        let owner = tab.agent.and_then(|a| app.core.agent(a));
        let label = match owner {
            Some(agent) => format!("{} \u{b7} {}", agent.name(), tab.label()),
            None => tab.label(),
        };
        let close = IconButton::new(&icons::X)
            .variant(IconButtonVariant::GhostMuted)
            .label(tr("Close tab"))
            .help(tr("Close tab"))
            .on_press(move |s: &mut App| s.close_tab(i))
            .build(k)
            .key(format!("browser-tab-{i}-close"));
        strip = strip.child(
            row()
                .key(format!("browser-tab-{i}"))
                .role("tab")
                .label(label.clone())
                .focusable(true)
                .h(28.0)
                .min_w(0.0)
                .max_w(180.0)
                .shrink()
                .pl(10.0)
                .pr(4.0)
                .gap(4.0)
                .center_y()
                .radius(k.radius.md)
                .fill(if shown { style::selected(k) } else { k.c.bg_base.alpha(0.0) })
                .on_press(move |s: &mut App| s.select_tab(i))
                .children(owner.map(|agent| avatar::agent(app, agent.id, 16.0)))
                .child(
                    text(label)
                        .font(k.ty.small)
                        .color(if shown { k.c.text_base } else { k.c.text_muted })
                        .truncate()
                        .shrink(),
                )
                .child(close),
        );
    }
    strip
        .child(
            IconButton::new(&icons::PLUS)
                .variant(IconButtonVariant::GhostMuted)
                .label(tr("New tab"))
                .help(tr("New tab"))
                .on_press(App::new_tab)
                .build(k)
                .key("browser-new-tab"),
        )
        .child(spacer())
        .child(
            IconButton::new(&icons::PANEL_RIGHT)
                .variant(IconButtonVariant::GhostMuted)
                .label(tr("Hide the browser"))
                .help(tr("Hide the browser"))
                .on_press(App::close_panel)
                .build(k)
                .key("browser-hide"),
        )
}

fn toolbar(app: &App, k: &Kit) -> El {
    let button = |key: &str, glyph, label: String, press: fn(&mut App)| {
        IconButton::new(glyph)
            .variant(IconButtonVariant::GhostMuted)
            .label(label.clone())
            .help(label)
            .on_press(press)
            .build(k)
            .key(key.to_string())
    };
    let address = TextInput::new(&app.browser.address)
        .placeholder(tr("Type an address, such as localhost:3000"))
        .width(None)
        .on_edit(|s: &mut App| &mut s.browser.address)
        .on_submit(|s: &mut App, _| s.go_to_address())
        .build(k)
        .key("browser-address");
    row()
        .key("browser-toolbar")
        .w_full()
        .px(S)
        .pb(S)
        .gap(4.0)
        .center_y()
        .child(button("browser-back", &icons::CHEVRON_LEFT, tr("Back"), App::page_back))
        .child(button("browser-forward", &icons::CHEVRON_RIGHT, tr("Forward"), App::page_forward))
        .child(button("browser-reload", &icons::ROTATE_CCW, tr("Reload"), App::page_reload))
        .child(row().grow(1.0).min_w(0.0).child(address))
        .child(
            IconButton::new(&icons::EXTERNAL_LINK)
                .variant(IconButtonVariant::GhostMuted)
                .label(tr("Open in your browser"))
                .help(tr("Open in your browser"))
                .on_press_tx(|s: &mut App, tx| s.open_page_outside(tx))
                .build(k)
                .key("browser-outside"),
        )
}

/// Where the page goes. What's drawn here shows only where no page covers it.
fn page(app: &App, k: &Kit) -> El {
    let area =
        col().key("browser-page").w_full().grow(1.0).min_h(0.0).center().padding(M).gap(S).on_layout(App::place_page);
    let tab = app.browser.tab();
    let url = tab.map(|t| t.url.as_str()).unwrap_or_default();
    if url.is_empty() {
        return area.child(
            text(tr("Type an address above, or open a link from a chat.")).font(k.ty.ui).color(k.c.text_muted).wrap(),
        );
    }
    if app.browser.available {
        // Under the page while it loads.
        return area.child(text(url.to_string()).font(k.ty.small).color(k.c.text_faint).truncate());
    }
    area.child(text(url.to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
        .child(
            text(tr("Pages show here in Rtveli on a Mac or a Windows PC. Here, open it in your browser."))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap(),
        )
        .child(
            Button::new(tr("Open in your browser"))
                .variant(ButtonVariant::Neutral)
                .on_press_tx(|s: &mut App, tx| s.open_page_outside(tx))
                .build(k)
                .key("browser-page-outside"),
        )
}
