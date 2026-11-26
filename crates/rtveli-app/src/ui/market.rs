//! The Marketplace: apps (MCP servers) to add to agents, ready-made agents to start from, and
//! skills to add, from the catalog shipped with Rtveli. Members browse it; owners add from it.

use rtveli_core::model::{CatalogAgent, CatalogApp, CatalogSkill};
use rtveli_i18n::{tr, trf};
use rune::{El, col, row, spacer, text};
use rune_kit::glyphs::SEARCH;
use rune_kit::{Button, ButtonVariant, Kit, SegmentedControl, TextInput};

use super::style::{self, M, S};
use super::{avatar, icons, logos};
use crate::app::{App, MarketTab};

/// The narrowest a card gets; as many fit across the page as this allows, sharing the width.
const CARD: f32 = 280.0;

pub fn view(app: &App, k: &Kit) -> El {
    let market = &app.market;
    let query = market.search.text.trim().to_lowercase();
    let matches = |texts: &[&str]| query.is_empty() || texts.iter().any(|t| t.to_lowercase().contains(&query));
    let catalog = rtveli_core::catalog();
    let manage = app.core.place().can_manage();
    let cards: Vec<El> = match market.tab {
        MarketTab::Apps => catalog
            .apps
            .iter()
            .filter(|a| matches(&[&a.name, &a.about, &a.publisher, &a.tags.join(" ")]))
            .map(|a| app_card(app, a, manage, k))
            .collect(),
        MarketTab::Agents => catalog
            .agents
            .iter()
            .enumerate()
            .filter(|(_, a)| matches(&[&a.name, &a.about]))
            .map(|(i, a)| agent_card(a, i, manage, k))
            .collect(),
        MarketTab::Skills => catalog
            .skills
            .iter()
            .filter(|s| matches(&[&s.skill.name, &s.skill.description]))
            .map(|s| skill_card(app, s, manage, k))
            .collect(),
    };
    let intro = match market.tab {
        MarketTab::Apps => tr("Tools agents call through MCP. Add one to the agents that need it."),
        MarketTab::Agents => tr("Ready-made agents. Start from one, then pick what it runs on."),
        MarketTab::Skills => tr("Instructions any agent follows when a message starts with /name."),
    };
    let body = if cards.is_empty() {
        style::empty_state("market-nothing", &icons::SEARCH, tr("Nothing matches"), tr("Try another word."), None, k)
    } else {
        grid(cards, columns(app.width))
    };
    let tabs: Vec<String> = [tr("Apps"), tr("Agents"), tr("Skills")].into();
    let chosen = MarketTab::ALL.iter().position(|&t| t == market.tab);
    let search = TextInput::new(&market.search)
        .placeholder(tr("Search the Marketplace"))
        .leading_icon(&SEARCH)
        .width(Some(240.0))
        .on_edit(|s: &mut App| &mut s.market.search)
        .build(k)
        .key("market-search");
    col()
        .key("market")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(
            style::header_bar("market-header")
                .child(rune::icon(&icons::STORE, 16.0).color(k.c.icon_muted))
                .child(style::header_title(tr("Marketplace"), k))
                .child(spacer())
                .child(search),
        )
        .child(style::separator(k))
        .child(super::scrolling(
            "market-scroll",
            col()
                .w_full()
                .padding(style::PAGE)
                .gap(style::L)
                .child(
                    row()
                        .w_full()
                        .gap(M)
                        .center_y()
                        .child(
                            SegmentedControl::new(&tabs, chosen)
                                .label(tr("Marketplace"))
                                .as_tabs()
                                .fit()
                                .on_pick(|s: &mut App, i, _| s.set_market_tab(MarketTab::ALL[i]))
                                .build(k)
                                .key("market-tab"),
                        )
                        .child(text(intro).font(k.ty.small).color(k.c.text_muted).wrap().grow(1.0).shrink()),
                )
                .child(body),
            k,
        ))
}

/// How many cards fit across the page in a window `width` wide: the rail, the card's edges and
/// the page's padding taken off.
fn columns(width: f32) -> usize {
    let room = width - 56.0 - 8.0 - 2.0 * style::PAGE;
    (((room + M) / (CARD + M)).floor() as usize).max(1)
}

/// Cards in rows of `n`, each as wide as the others; the last row keeps its places empty.
fn grid(cards: Vec<El>, n: usize) -> El {
    let mut out = col().key("market-cards").w_full().gap(M);
    let mut cards = cards.into_iter().peekable();
    while cards.peek().is_some() {
        let mut line = row().w_full().gap(M).items_start();
        for _ in 0..n {
            line = match cards.next() {
                Some(card) => line.child(card.w(0.0).grow(1.0).min_w(0.0)),
                None => line.child(rune::el().w(0.0).grow(1.0)),
            };
        }
        out = out.child(line);
    }
    out
}

/// A listing's card: its face, name and line under it, what it does, then `rest`.
fn card(key: String, face: El, name: String, line: String, about: String, k: &Kit) -> El {
    style::card(k)
        .key(key)
        .padding(M)
        .gap(S)
        .child(row().w_full().gap(10.0).center_y().child(face).child(style::two_lines(
            text(name).font(k.ty.ui_medium).color(k.c.text_base).truncate(),
            Some(text(line).font(k.ty.small).color(k.c.text_muted).truncate()),
        )))
        .child(text(about).font(k.ty.small).color(k.c.text_muted).wrap().w_full().max_lines(2))
}

/// An app's face: its logo on a tile, or its initial where it has none.
fn face(app: &App, id: &str, name: &str, k: &Kit) -> El {
    const LOGO: f32 = 18.0;
    // Playwright's masks are wide and short, so at the marks' size they read smaller; a third
    // larger, they stand as tall as the others.
    const PICTURE: f32 = LOGO * 4.0 / 3.0;
    let tile = row().size(style::FACE_LIST, style::FACE_LIST).radius(style::R_ROW).center();
    let logo = logos::app_logo(id, LOGO, k).or_else(|| {
        let (name, svg) = logos::app_picture(id)?;
        let pixels = app.colour_logo(name, svg, PICTURE)?;
        Some(rune::el().size(PICTURE, PICTURE).pixels(&pixels))
    });
    match logo {
        Some(logo) => tile.key(format!("market-logo-{id}")).fill(style::selected(k)).child(logo),
        None => {
            let letter = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            tile.key(format!("market-initial-{id}"))
                .fill(style::chosen(k))
                .child(text(letter).font(k.ty.ui_medium).color(k.c.text_accent))
        }
    }
}

fn app_card(app: &App, listing: &CatalogApp, manage: bool, k: &Kit) -> El {
    let id = listing.id.clone();
    let has = app.agents_with_app(&id);
    let names: Vec<&str> = has.iter().filter_map(|&a| app.core.agent(a)).map(|a| a.name()).collect();
    let line = if listing.tags.is_empty() {
        listing.publisher.clone()
    } else {
        format!("{} · {}", listing.publisher, listing.tags.join(", "))
    };
    let mut out = card(
        format!("market-app-{id}"),
        face(app, &id, &listing.name, k),
        listing.name.clone(),
        line,
        listing.about.clone(),
        k,
    );
    if !names.is_empty() {
        out = out.child(
            row().gap(6.0).center_y().child(rune::icon(&icons::CHECK, 13.0).color(k.c.success.fg)).child(
                text(trf("Added to {agents}", &[("agents", &names.join(", "))]))
                    .font(k.ty.small)
                    .color(k.c.text_base)
                    .truncate()
                    .shrink(),
            ),
        );
    }
    let open = app.market.open.as_deref() == Some(id.as_str());
    let mut actions = row().w_full().gap(S).center_y();
    if manage && !app.core.agents().is_empty() {
        let toggle = id.clone();
        actions = actions.child(
            Button::new(if open { tr("Close") } else { tr("Add to agents…") })
                .variant(if open { ButtonVariant::GhostMuted } else { ButtonVariant::Neutral })
                .on_press(move |s: &mut App| s.toggle_market_app(&toggle))
                .build(k)
                .key(format!("market-install-{id}")),
        );
    }
    let home = listing.homepage.clone();
    actions = actions.child(spacer()).child(
        Button::new(tr("Homepage"))
            .variant(ButtonVariant::GhostMuted)
            .icon(&icons::EXTERNAL_LINK)
            .on_press_tx(move |_s: &mut App, tx| {
                if let Err(error) = tx.open_url(&home) {
                    tracing::warn!(%error, "the homepage wasn't opened");
                }
            })
            .build(k)
            .key(format!("market-home-{id}")),
    );
    out = out.child(actions);
    if open {
        let mut chips = row().w_full().gap(6.0).flex_wrap();
        for agent in app.core.agents() {
            let a = agent.id;
            let already = has.contains(&a);
            let on = already || app.market.picked.contains(&a);
            let chip = style::toggle_chip(
                format!("market-agent-{}-{}", id, a.0),
                agent.name().to_string(),
                None,
                Some(avatar::agent(app, a, style::FACE_INLINE)),
                on,
                k,
            );
            chips =
                chips.child(if already { chip } else { chip.on_press(move |s: &mut App| s.toggle_market_agent(a)) });
        }
        let add = id.clone();
        let mut pick = col().w_full().gap(S).pt(4.0).child(style::separator(k)).child(chips);
        if !listing.needs.is_empty() {
            pick = pick.child(style::note(
                trf(
                    "Set {variables} where Rtveli runs: the server reads them there.",
                    &[("variables", &listing.needs.join(", "))],
                ),
                k,
            ));
        }
        pick = pick.child(
            row().child(
                Button::new(tr("Add"))
                    .variant(ButtonVariant::Submit)
                    .disabled(app.market.picked.is_empty())
                    .on_press(move |s: &mut App| s.add_app(&add))
                    .build(k)
                    .key(format!("market-add-{id}")),
            ),
        );
        out = out.child(pick);
    }
    out
}

fn agent_card(listing: &CatalogAgent, index: usize, manage: bool, k: &Kit) -> El {
    let mut out = card(
        format!("market-agent-{}", listing.id),
        avatar::look(listing.look, style::FACE_LIST),
        listing.name.clone(),
        tr("Agent"),
        listing.about.clone(),
        k,
    );
    if manage {
        out = out.child(
            row().child(
                Button::new(tr("Use"))
                    .on_press(move |s: &mut App| s.use_catalog_agent(index))
                    .build(k)
                    .key(format!("market-install-{}", listing.id)),
            ),
        );
    }
    out
}

fn skill_card(app: &App, listing: &CatalogSkill, manage: bool, k: &Kit) -> El {
    let id = listing.id.clone();
    let face = row()
        .size(style::FACE_LIST, style::FACE_LIST)
        .radius(style::R_ROW)
        .center()
        .fill(style::selected(k))
        .child(text("/").font(k.ty.ui_medium).color(k.c.text_muted));
    let mut out = card(
        format!("market-skill-{id}"),
        face,
        format!("/{}", listing.skill.name),
        tr("Skill"),
        listing.skill.description.clone(),
        k,
    );
    if manage {
        let added = app.has_skill(&id);
        let add = id.clone();
        out = out.child(
            row().child(
                Button::new(if added { tr("Added") } else { tr("Add") })
                    .icon(if added { &icons::CHECK } else { &icons::PLUS })
                    .variant(if added { ButtonVariant::GhostMuted } else { ButtonVariant::Neutral })
                    .disabled(added)
                    .on_press(move |s: &mut App| s.add_skill(&add))
                    .build(k)
                    .key(format!("market-install-{id}")),
            ),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rtveli_core::Core;
    use rune::{Cx, Env, Runtime};

    use super::*;
    use crate::app::{Accent, TextSize};

    fn unknown(app: &App, _: &mut Cx<App>) -> El {
        face(app, "not-in-the-catalog", "nimbus", crate::ui::kit(false, TextSize::Default, Accent::default()))
    }

    /// An app with no logo of its own keeps its initial on the tile.
    #[test]
    fn an_app_with_no_logo_shows_its_initial() {
        let app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
        let mut rt = Runtime::new(app, unknown, (200.0, 200.0), Env::new(false, 2.0));
        rt.frame(0.0);
        assert!(rt.find("market-initial-not-in-the-catalog").is_some());
        assert!(rt.find("market-logo-not-in-the-catalog").is_none());
    }
}
