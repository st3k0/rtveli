//! The rail down the window's left edge, under the top bar: + to make something, the sections
//! the list beside it shows (chats, agents, tasks, workflows), the providers the agents run on
//! with how much of each plan is used, what the team spent, and settings.

use rtveli_core::Status;
use rtveli_core::model::ProviderKind;
use rtveli_i18n::{mark, tr, trf};
use rune::{Color, El, Icon, Side, col, el, icon, row, spacer};
use rune_kit::{Kit, Menu, MenuItem, Placement};

use super::{icons, logos};
use crate::app::{App, Pane, Section, short_label};

pub const WIDTH: f32 = 56.0;
/// A rail button's side.
const TILE: f32 = 40.0;

pub fn view(app: &App, k: &Kit) -> El {
    let mut rail = col().key("rail").w(WIDTH).h_full().pt(4.0).pb(12.0).gap(4.0).items_center();
    if app.core.place().can_manage() {
        rail = rail.child(create_button(app, k)).child(el().w(24.0).h(1.0).my(4.0).fill(k.c.border_weak));
    }
    rail = rail.child(needs_button(app, k));
    for (section, glyph, label) in [
        (Section::Chats, &icons::MESSAGE_SQUARE, mark("Chats")),
        (Section::Agents, &icons::BOT, mark("Agents")),
        (Section::Tasks, &icons::SQUARE_KANBAN, mark("Tasks")),
        (Section::Workflows, &icons::WORKFLOW, mark("Workflows")),
    ] {
        rail = rail.child(section_button(app, section, glyph, &tr(label), k));
    }
    rail = rail.child(spacer());
    for kind in providers_in_use(app) {
        rail = rail.child(provider(app, kind, k));
    }
    // The foot of the rail: what the team spent, what's added to the workspace, how it's set up,
    // help, and whose it is.
    let settings = app.pane == Pane::Settings;
    let market = app.pane == Pane::Market;
    let usage = app.pane == Pane::Usage;
    rail.child(el().w(24.0).h(1.0).my(4.0).fill(k.c.border_weak))
        .child(button(
            "rail-usage",
            &tr("Usage"),
            icon(&icons::CHART_COLUMN, 20.0).color(if usage { k.c.text_base } else { k.c.text_muted }),
            usage,
            App::open_usage,
            k,
        ))
        .child(button(
            "rail-market",
            &tr("Marketplace"),
            icon(&icons::STORE, 20.0).color(if market { k.c.text_base } else { k.c.text_muted }),
            market,
            App::open_market,
            k,
        ))
        .child(button(
            "rail-settings",
            &tr("Settings"),
            icon(&icons::SETTINGS, 20.0).color(if settings { k.c.text_base } else { k.c.text_muted }),
            settings,
            App::open_settings,
            k,
        ))
        .child(slot(super::style::menu_trigger("help", app.help_menu, help_tile(app, k), k), app.help_menu, k))
        .child(row().w(WIDTH).justify_center().child(super::topbar::workspace_tile(app, k)))
}

/// ? : the help menu, with a dot when a new version is ready and the person hasn't been told.
fn help_tile(app: &App, k: &Kit) -> El {
    let color = if app.help_menu { k.c.text_base } else { k.c.text_muted };
    let mut face = el().size(20.0, 20.0).child(icon(&icons::CIRCLE_HELP, 20.0).color(color).absolute(0.0, 0.0));
    let mut label = tr("Help");
    if let Some(version) = app.update_ready().filter(|_| app.update_unseen()) {
        let dot = super::dot(k.c.info.fg, super::style::DOT).border(2.0, k.c.bg_deep).absolute(13.0, -1.0);
        face = face.child(dot.key("rail-help-update"));
        label = trf("Help — Rtveli {version} is ready", &[("version", version)]);
    }
    tile("rail-help", &label, face, app.help_menu, App::toggle_help_menu, k)
}

/// + : a menu of what can be made.
fn create_button(app: &App, k: &Kit) -> El {
    let label = tr("New…");
    let tile = row()
        .key("rail-new")
        .role("button")
        .label(label.clone())
        .help(label)
        .help_side(Side::Right)
        .focusable(true)
        .expanded(app.create_menu)
        .size(TILE, TILE)
        .radius(10.0)
        .center()
        .border(1.0, k.c.border_weak)
        .child(icon(&icons::PLUS, 20.0).color(k.c.text_base))
        .on_press(App::toggle_create_menu);
    let tile = if app.create_menu { tile.fill(super::style::selected(k)) } else { k.interactive(tile) };
    row().w(WIDTH).justify_center().child(super::style::menu_trigger("create", app.create_menu, tile, k))
}

/// The + menu, while open.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    if !app.create_menu {
        return Vec::new();
    }
    let entry = |key: &str, glyph: &'static Icon, label: &str, make: fn(&mut App)| {
        MenuItem::new(tr(label)).key(key).icon(glyph).on_select(move |s: &mut App| {
            s.create_menu = false;
            make(s);
        })
    };
    let menu = Menu::new("create")
        .label(tr("New…"))
        .open(true)
        .min_width(super::style::MENU)
        .item(entry("new-channel", &icons::HASH, mark("New channel"), App::new_channel))
        .item(entry("new-agent", &icons::BOT, mark("New agent"), App::new_agent))
        .item(entry("new-task", &icons::LIST_TODO, mark("New task"), App::new_task))
        .item(entry("new-workflow", &icons::WORKFLOW, mark("New workflow"), App::new_workflow))
        .on_close(App::close_create_menu);
    super::style::menu_layer(menu, Placement::RightStart, k)
}

/// What waits for you, from every chat, with how many things do.
fn needs_button(app: &App, k: &Kit) -> El {
    let chosen = app.pane == Pane::Needs;
    let color = if chosen { k.c.text_base } else { k.c.text_muted };
    let mut face = el().size(20.0, 20.0).child(icon(&icons::BELL, 20.0).color(color).absolute(0.0, 0.0));
    let count = super::needs::shown(app).len();
    if count > 0 {
        let pill = super::sidebar::count_pill("rail-needs-count", count, k).border(2.0, k.c.bg_deep);
        face = face.child(pill.absolute(10.0, -6.0));
    }
    button("rail-needs", &tr("Waiting on you (⌘0)"), face, chosen, App::open_needs, k)
}

/// A section of the list, with a dot when something there needs you or is under way.
fn section_button(app: &App, section: Section, glyph: &'static Icon, label: &str, k: &Kit) -> El {
    let chosen =
        app.section == section && !matches!(app.pane, Pane::Settings | Pane::Needs | Pane::Market | Pane::Usage);
    let color = if chosen { k.c.text_base } else { k.c.text_muted };
    let mut face = el().size(20.0, 20.0).child(icon(glyph, 20.0).color(color).absolute(0.0, 0.0));
    let unread: usize = match section {
        Section::Chats => app.core.channels().iter().map(|c| app.core.unread(c.id)).sum(),
        _ => 0,
    };
    match attention(app, section, k) {
        // Something to answer comes first; then what you haven't read; then work under way.
        Some(dot) if dot == k.c.warning.fg || unread == 0 => {
            face = face.child(super::dot(dot, super::style::DOT).border(2.0, k.c.bg_deep).absolute(13.0, -1.0));
        }
        _ if unread > 0 => {
            let pill = super::sidebar::count_pill("rail-unread", unread, k).border(2.0, k.c.bg_deep);
            face = face.child(pill.absolute(10.0, -6.0));
        }
        _ => {}
    }
    let key = match section {
        Section::Chats => "rail-chats",
        Section::Agents => "rail-agents",
        Section::Workflows => "rail-workflows",
        Section::Tasks => "rail-tasks",
    };
    button(
        key,
        label,
        face,
        chosen,
        move |s: &mut App| {
            s.show_section(section);
            s.left.set_open(true);
            if s.pane == Pane::Settings {
                s.close_editor();
            }
        },
        k,
    )
}

/// What wants a look in a section: a question or approval (warning), or work under way (info).
fn attention(app: &App, section: Section, k: &Kit) -> Option<Color> {
    let core = &app.core;
    match section {
        Section::Chats => {
            let asking = core.channels().iter().any(|c| asks(app, c));
            let approving = core.workflows().iter().any(|w| core.active_run(w.id).is_some_and(|r| r.awaits_approval()));
            if asking || approving { Some(k.c.warning.fg) } else { core.any_busy().then_some(k.c.info.fg) }
        }
        // An agent asking something, else one at work.
        Section::Agents => {
            let asking = core.channels().iter().any(|c| asks(app, c));
            if asking {
                Some(k.c.warning.fg)
            } else {
                core.agents().iter().any(|a| core.agent_status(a.id).is_busy()).then_some(k.c.info.fg)
            }
        }
        // Work waiting for a person to check it, else work under way.
        Section::Tasks => {
            let tasks = core.tasks();
            if tasks.iter().any(|t| t.status == rtveli_core::model::TaskStatus::Review) {
                Some(k.c.warning.fg)
            } else {
                tasks.iter().any(|t| t.status == rtveli_core::model::TaskStatus::Doing).then_some(k.c.info.fg)
            }
        }
        Section::Workflows => {
            let runs: Vec<_> = core.workflows().iter().filter_map(|w| core.active_run(w.id)).collect();
            if runs.iter().any(|r| r.awaits_approval()) {
                Some(k.c.warning.fg)
            } else {
                (!runs.is_empty()).then_some(k.c.info.fg)
            }
        }
    }
}

/// A rail button: 40 points square, filled and marked on the left when chosen.
fn button(key: &str, label: &str, face: El, chosen: bool, press: impl Fn(&mut App) + 'static, k: &Kit) -> El {
    slot(tile(key, label, face, chosen, press, k), chosen, k)
}

/// A rail button's square.
fn tile(key: &str, label: &str, face: El, chosen: bool, press: impl Fn(&mut App) + 'static, k: &Kit) -> El {
    let tile = row()
        .key(key.to_string())
        .role("button")
        .label(label.to_string())
        .help(label.to_string())
        .help_side(Side::Right)
        .focusable(true)
        .size(TILE, TILE)
        .radius(10.0)
        .center()
        .child(face)
        .on_press(press);
    if chosen { tile.fill(super::style::selected(k)) } else { k.interactive(tile) }
}

/// A rail button's place in the rail, with the mark beside it when it's chosen.
fn slot(tile: El, chosen: bool, k: &Kit) -> El {
    let mark = el().w(3.0).h(if chosen { 20.0 } else { 0.0 }).radius(1.5).fill(k.c.text_base);
    row().w(WIDTH).center_y().child(mark).child(row().grow(1.0).justify_center().child(tile)).child(el().w(3.0))
}

/// The providers the agents run on now, in the usual order.
fn providers_in_use(app: &App) -> Vec<ProviderKind> {
    let kinds: Vec<ProviderKind> =
        app.core.agents().iter().filter_map(|a| app.core.active_provider(a.id).map(|p| p.kind())).collect();
    ProviderKind::ALL.into_iter().filter(|k| kinds.contains(k)).collect()
}

/// A provider's mark in a ring that says how it's doing: working, out of plan (its agents moved
/// to their fallback), or ready.
fn provider(app: &App, kind: ProviderKind, k: &Kit) -> El {
    let core = &app.core;
    let on_it: Vec<_> =
        core.agents().iter().filter(|a| core.active_provider(a.id).is_some_and(|p| p.kind() == kind)).collect();
    let out_of_plan = core.agents().iter().any(|a| a.spec.provider.kind() == kind && core.on_fallback(a.id));
    let working = on_it.iter().any(|a| core.agent_status(a.id) == Status::Working)
        || on_it.iter().any(|a| core.agent_status(a.id) == Status::Starting);
    let (ring, state) = if out_of_plan {
        (k.c.warning.fg, tr("its plan ran out; agents moved to their fallback"))
    } else if working {
        (k.c.info.fg, tr("working"))
    } else {
        (k.c.success.fg, tr("ready"))
    };
    let names: Vec<&str> = on_it.iter().map(|a| a.name()).collect();
    let mut help = format!("{} · {} · {state}", tr(short_label(kind)), names.join(", "));
    if let Some(usage) = super::plan_usage_text(app, kind) {
        help.push('\n');
        help.push_str(&trf("Plan used: {usage}", &[("usage", &usage)]));
    }
    // The plan used, as a ring around the mark where the provider says; how it's doing, as a dot
    // at its corner like an agent's.
    let mut face = el().size(32.0, 32.0);
    if let Some(used) = super::plan_used(app, kind) {
        face = face.child(
            rune_kit::ProgressCircle::new(used)
                .size(32.0)
                .build(k)
                .absolute(0.0, 0.0)
                .key(format!("rail-usage-{}", kind.id())),
        );
    }
    face = face
        .child(row().size(32.0, 32.0).absolute(0.0, 0.0).center().child(logos::logo(kind, 16.0, k)))
        .child(super::dot(ring, super::style::DOT).border(2.0, k.c.bg_deep).absolute(23.0, 23.0));
    let tile = row()
        .key(format!("rail-provider-{}", kind.id()))
        .role("button")
        .label(help.clone())
        .help(help)
        .help_side(Side::Right)
        .focusable(true)
        .size(TILE, TILE)
        .radius(10.0)
        .center()
        .child(face)
        .on_press(|s: &mut App| s.open_settings_tab(crate::app::SettingsTab::Providers))
        .on_secondary_press(move |s: &mut App, at, _| s.open_context(crate::app::MenuTarget::Provider(kind), at));
    k.interactive(tile)
}

/// Whether an agent in the channel waits for the person: a permission question, or a tab handed
/// to them in their browser.
pub(super) fn asks(app: &App, channel: &rtveli_core::model::Channel) -> bool {
    !app.core.permissions(channel.id).is_empty() || !super::activity::in_browser(app, channel).is_empty()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rtveli_core::Core;

    use super::*;

    #[test]
    fn one_line_waiting_for_approval_flags_chats_and_workflows() {
        let Ok(core) = Core::in_memory(Arc::new(|| {})) else { panic!("an in-memory core") };
        let mut app = App::new(core);
        crate::scenes::workflow_split_live(&mut app);
        let k = Kit::neutral(false);
        for section in [Section::Chats, Section::Workflows] {
            assert_eq!(attention(&app, section, &k), Some(k.c.warning.fg), "{section:?}: line A waits for you");
        }
    }
}
