//! The rail down the window's left edge: the workspace, the sections the list beside it shows
//! (chats, agents, workflows), the providers the agents run on with how each is doing, and
//! settings. On macOS the window buttons sit over its top.

use rtveli_core::model::{ProviderKind, RunStatus};
use rtveli_core::{Place, Status};
use rune::{Color, El, Icon, col, el, icon, row, spacer, text};
use rune_kit::Kit;

use super::{header_bar, icons, logos, sidebar, tone};
use crate::app::{App, Pane, Section, short_label};

pub const WIDTH: f32 = 72.0;

pub fn view(app: &App, k: &Kit) -> El {
    let place = app.core.place();
    let mut rail = col()
        .key("rail")
        .w(WIDTH)
        .h_full()
        .pb(14.0)
        .gap(6.0)
        .items_center()
        .fill(k.c.bg_deep)
        // The window buttons' strip, which also drags the window.
        .child(header_bar("rail-header").w(WIDTH).px(0.0))
        .child(workspace(&place, k))
        .child(el().w(28.0).h(1.0).my(6.0).fill(k.c.border_weak));
    for (section, glyph, label) in [
        (Section::Chats, &icons::CHATS, "Chats"),
        (Section::Agents, &icons::AGENTS, "Agents"),
        (Section::Workflows, &icons::WORKFLOWS, "Workflows"),
        (Section::Tasks, &icons::TASKS, "Tasks"),
    ] {
        rail = rail.child(section_button(app, section, glyph, label, k));
    }
    rail = rail.child(spacer());
    for kind in providers_in_use(app) {
        rail = rail.child(provider(app, kind, k));
    }
    let settings = app.pane == Pane::Settings;
    rail.child(el().w(28.0).h(1.0).my(4.0).fill(k.c.border_weak)).child(button(
        "rail-settings",
        "Settings",
        icon(&icons::SETTINGS, 22.0).color(if settings { k.c.text_base } else { k.c.text_muted }),
        settings,
        App::open_settings,
        k,
    ))
}

/// The workspace: Rtveli's mark here, the server's initial on a server.
fn workspace(place: &Place, k: &Kit) -> El {
    let (tile, help) = match place {
        Place::Here => (sidebar::logo(36.0, k), "This computer's workspace".to_string()),
        Place::Server { address, me, .. } => {
            let mut style = k.ty.ui_medium;
            style.size = 16.0;
            style.weight = 700.0;
            let first = address.chars().next().map_or_else(|| "?".to_string(), |c| c.to_uppercase().collect());
            let tile = row()
                .size(36.0, 36.0)
                .radius(11.0)
                .fill(rune::oklch(0.5, 0.12, 250.0))
                .center()
                .child(text(first).font(style).color(Color::WHITE));
            (tile, format!("{} on {address}", me.name))
        }
    };
    row()
        .key("rail-workspace")
        .role("button")
        .label(help.clone())
        .help(help)
        .focusable(true)
        .child(tile)
        .on_press(App::open_settings)
}

/// A section of the list, with a dot when something there needs you or is under way.
fn section_button(app: &App, section: Section, glyph: &'static Icon, label: &str, k: &Kit) -> El {
    let chosen = app.section == section && app.pane != Pane::Settings;
    let color = if chosen { k.c.text_base } else { k.c.text_muted };
    let mut face = el().size(22.0, 22.0).child(icon(glyph, 22.0).color(color).absolute(0.0, 0.0));
    let unread: usize = match section {
        Section::Chats => app.core.channels().iter().map(|c| app.core.unread(c.id)).sum(),
        _ => 0,
    };
    match attention(app, section, k) {
        // Something to answer comes first; then what you haven't read; then work under way.
        Some(dot) if dot == k.c.warning.fg || unread == 0 => {
            face = face.child(el().size(9.0, 9.0).radius(4.5).fill(dot).border(1.5, k.c.bg_deep).absolute(15.0, -2.0));
        }
        _ if unread > 0 => {
            let pill = super::sidebar::count_pill("rail-unread", unread, k).border(1.5, k.c.bg_deep);
            face = face.child(pill.absolute(11.0, -7.0));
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
            let asking = core.channels().iter().any(|c| !core.permissions(c.id).is_empty());
            let approving = core
                .workflows()
                .iter()
                .any(|w| core.active_run(w.id).is_some_and(|r| r.status == RunStatus::AwaitingApproval));
            if asking || approving { Some(k.c.warning.fg) } else { core.any_busy().then_some(k.c.info.fg) }
        }
        Section::Agents => core.agents().iter().any(|a| core.agent_status(a.id).is_busy()).then_some(k.c.info.fg),
        // Work waiting for a person to check it, else work under way.
        Section::Tasks => {
            let tasks = core.tasks();
            if tasks.iter().any(|t| t.status == rtveli_core::model::TaskStatus::Review) {
                Some(k.c.warning.fg)
            } else {
                tasks.iter().any(|t| t.status == rtveli_core::model::TaskStatus::Doing).then_some(k.c.info.fg)
            }
        }
        Section::Workflows => core.workflows().iter().find_map(|w| match core.active_run(w.id)?.status {
            RunStatus::AwaitingApproval => Some(k.c.warning.fg),
            _ => Some(k.c.info.fg),
        }),
    }
}

/// A rail button: 44 points square, filled and marked on the left when chosen.
fn button(key: &str, label: &str, face: El, chosen: bool, press: impl Fn(&mut App) + 'static, k: &Kit) -> El {
    let tile = row()
        .key(key.to_string())
        .role("button")
        .label(label.to_string())
        .help(label.to_string())
        .focusable(true)
        .size(44.0, 44.0)
        .radius(12.0)
        .center()
        .child(face)
        .on_press(press);
    let tile = if chosen { tile.fill(tone(k, 0.1)) } else { k.interactive(tile) };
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
        (k.c.warning.fg, "its plan ran out; agents moved to their fallback")
    } else if working {
        (k.c.info.fg, "working")
    } else {
        (k.c.success.fg, "ready")
    };
    let names: Vec<&str> = on_it.iter().map(|a| a.name()).collect();
    let mut help = format!("{} · {} · {state}", short_label(kind), names.join(", "));
    if let Some(usage) = super::plan_usage_text(app, kind) {
        help.push_str(&format!("\nPlan used: {usage}"));
    }
    let mut face = el().size(34.0, 34.0);
    // Inside the ring: how much of the plan is used, where the provider says.
    if let Some(used) = super::plan_used(app, kind) {
        face = face.child(
            rune_kit::ProgressCircle::new(used)
                .size(34.0)
                .build(k)
                .absolute(0.0, 0.0)
                .key(format!("rail-usage-{}", kind.id())),
        );
    }
    face = face.child(row().size(34.0, 34.0).absolute(0.0, 0.0).center().child(logos::logo(kind, 18.0, k)));
    row()
        .key(format!("rail-provider-{}", kind.id()))
        .role("button")
        .label(help.clone())
        .help(help)
        .focusable(true)
        .size(40.0, 40.0)
        .radius(20.0)
        .center()
        .border(2.0, ring)
        .child(face)
        .on_press(App::open_settings)
}
