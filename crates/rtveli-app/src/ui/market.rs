//! The Marketplace: apps (MCP servers) to add to agents, ready-made agents to start from, and
//! skills to add, from the catalog shipped with Rtveli. Members browse it; owners add from it.

use rtveli_core::Place;
use rtveli_core::model::{AgentId, CatalogAgent, CatalogApp, CatalogSkill, Secret};
use rtveli_i18n::{tr, trf, trn};
use rune::{El, TextStyle, col, row, spacer, text};
use rune_kit::glyphs::SEARCH;
use rune_kit::{Button, ButtonVariant, Checkbox, Kit, SegmentedControl, TextInput};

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
    let keys = if manage && !listing.needs.is_empty() { Some(key_states(app, listing)) } else { None };
    if let Some(keys) = &keys {
        out = out.child(key_badges(&id, keys, k));
    }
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
        if let Some(keys) = &keys {
            pick = pick.child(keys_needed(app, listing, keys, k));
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
        if let Some(error) = &app.market.error {
            pick = pick.child(super::form::error(&format!("market-error-{id}"), error, k));
        }
        out = out.child(pick);
    }
    out
}

/// Where one of the keys an app needs stands.
enum Key {
    /// In the vault and readable (with its hint and scope), or set where Rtveli runs.
    Set(Option<Secret>),
    Missing,
    /// In the vault, but its value can't be read here.
    Unreadable,
}

/// Each key `listing` needs, by name, and where it stands.
fn key_states(app: &App, listing: &CatalogApp) -> Vec<(String, Key)> {
    let vault = app.core.secrets();
    let known = app.core.app_secrets().into_iter().find(|a| a.app == listing.id);
    listing
        .needs
        .iter()
        .map(|name| {
            let secret = vault.iter().find(|s| &s.name == name);
            let state = match secret {
                Some(s) if s.unreadable => Key::Unreadable,
                Some(s) => Key::Set(Some(s.clone())),
                None if known.as_ref().is_some_and(|a| a.environment.contains(name)) => Key::Set(None),
                None => Key::Missing,
            };
            (name.clone(), state)
        })
        .collect()
}

fn small_mono(k: &Kit) -> TextStyle {
    TextStyle { size: k.ty.small.size, line_height: k.ty.small.line_height, ..k.ty.mono }
}

/// The keys an app needs, on its card: set, or not yet.
fn key_badges(id: &str, keys: &[(String, Key)], k: &Kit) -> El {
    let mut line = row().w_full().gap(10.0).flex_wrap();
    for (name, state) in keys {
        let (glyph, tint, ink, help) = match state {
            Key::Set(_) => (&icons::CHECK, k.c.success.fg, k.c.text_muted, tr("Set")),
            Key::Missing => (&icons::CIRCLE_ALERT, k.c.warning.fg, k.c.text_base, tr("Not set yet")),
            Key::Unreadable => (&icons::CIRCLE_ALERT, k.c.warning.fg, k.c.text_base, tr("Set it again")),
        };
        line = line.child(
            row()
                .key(format!("market-need-{id}-{name}"))
                .gap(4.0)
                .center_y()
                .help(help)
                .child(rune::icon(glyph, 12.0).color(tint))
                .child(text(name.clone()).font(small_mono(k)).color(ink)),
        );
    }
    line
}

/// "Keys it needs", in the open Add panel: those set, and a field for each that isn't.
fn keys_needed(app: &App, listing: &CatalogApp, keys: &[(String, Key)], k: &Kit) -> El {
    let id = &listing.id;
    let picked: Vec<AgentId> = app.market.picked.clone();
    let mut group = col()
        .key(format!("market-keys-{id}"))
        .w_full()
        .gap(8.0)
        .child(text(tr("Keys it needs")).font(k.ty.small_medium).color(k.c.text_muted));
    let mut empty = Vec::new();
    for (name, state) in keys {
        match state {
            Key::Set(secret) => {
                let mut line = row()
                    .key(format!("market-key-{id}-{name}"))
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(text(name.clone()).font(small_mono(k)).color(k.c.text_base))
                    .children(secret.as_ref().map(|s| text(s.hint.clone()).font(k.ty.small).color(k.c.text_muted)))
                    .child(text(tr("Set")).font(k.ty.small).color(k.c.success.fg));
                line = line.child(spacer());
                group = group.child(line);
                let left_out: Vec<AgentId> =
                    secret.iter().flat_map(|s| picked.iter().copied().filter(|&a| !s.scope.allows(a))).collect();
                if let (Some(secret), false) = (secret, left_out.is_empty()) {
                    let kept = super::settings::secrets::scope_words(app, &secret.scope).0;
                    let them = super::settings::secrets::names(app, &left_out).unwrap_or_default();
                    let toggled = name.clone();
                    group = group.child(
                        col()
                            .w_full()
                            .gap(4.0)
                            .child(
                                text(trf("It's kept for {names}.", &[("names", &kept)]))
                                    .font(k.ty.small)
                                    .color(k.c.text_muted)
                                    .wrap()
                                    .w_full(),
                            )
                            .child(
                                Checkbox::new(!app.market.unshared.contains(name))
                                    .label(trf("Let {picked} use it too", &[("picked", &them)]))
                                    .on_toggle(move |s: &mut App| s.toggle_market_share(&toggled))
                                    .build(k)
                                    .key(format!("market-scope-{id}-{name}")),
                            ),
                    );
                }
            }
            Key::Missing | Key::Unreadable => {
                let draft = app.market.secrets.get(name).cloned().unwrap_or_else(crate::app::value_field);
                if draft.text.trim().is_empty() {
                    empty.push(name.clone());
                }
                let (edit, shown, add) = (name.clone(), name.clone(), id.clone());
                group = group.child(
                    col().w_full().gap(4.0).child(text(name.clone()).font(small_mono(k)).color(k.c.text_base)).child(
                        super::form::secret_value(
                            super::form::SecretInput {
                                key: &format!("market-secret-{id}-{name}"),
                                draft: &draft,
                                revealed: app.market.revealed.as_deref() == Some(name.as_str()),
                                placeholder: trf("Paste {name}", &[("name", name)]),
                            },
                            move |s: &mut App| s.market_secret(&edit),
                            move |s: &mut App| s.toggle_market_secret_shown(&shown),
                            move |s: &mut App| {
                                if !s.market.picked.is_empty() {
                                    s.add_app(&add);
                                }
                            },
                            k,
                        ),
                    ),
                );
            }
        }
    }
    // Nothing to type, nothing to say about where it goes.
    if !keys.iter().any(|(_, state)| matches!(state, Key::Missing | Key::Unreadable)) {
        return group;
    }
    let note = if empty.is_empty() {
        match app.core.place() {
            Place::Here => tr("Saved encrypted on this computer, for the agents you picked."),
            Place::Server { .. } => tr("Saved encrypted on the server, for the agents you picked."),
        }
    } else {
        trn(
            empty.len() as u64,
            "{app} needs {names} to start. Add it now, or later in Settings \u{2192} Secrets.",
            "{app} needs {names} to start. Add them now, or later in Settings \u{2192} Secrets.",
            &[("app", &listing.name), ("names", &empty.join(", "))],
        )
    };
    group.child(text(note).key(format!("market-keys-note-{id}")).font(k.ty.small).color(k.c.text_muted).wrap().w_full())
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
