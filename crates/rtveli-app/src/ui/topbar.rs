//! The bar across the top of the window: whose workspace this is (this computer, or a server and
//! who you are there) with a menu, the way to find anything (the palette, ⌘K) in its middle, and
//! Stop all while anything runs. It drags the window, and on macOS leaves room at its left end
//! for the window buttons.

use rtveli_core::Place;
use rtveli_core::model::Role;
use rtveli_i18n::{tr, trf};
use rune::{El, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Placement};

use super::style::{self, M, S};
use super::{icons, popmenu, sidebar};
use crate::app::{App, Pane, SettingsTab};

pub const HEIGHT: f32 = 44.0;

/// Room for the window buttons, which sit over the bar's left end on macOS.
const BUTTONS: f32 = if cfg!(target_os = "macos") { 78.0 } else { 0.0 };

pub fn view(app: &App, k: &Kit) -> El {
    let mut end = row().w(END).gap(S).center_y().justify_end();
    if stops_more(app) {
        end = end.child(
            Button::new(tr("Stop all"))
                .variant(ButtonVariant::GhostMuted)
                .icon(&icons::SQUARE)
                .help(tr("Stop every agent and workflow, everywhere"))
                .on_press(App::stop_all)
                .build(k)
                .key("stop-all"),
        );
    }
    row()
        .key("topbar")
        .w_full()
        .h(HEIGHT)
        .pl(BUTTONS + 10.0)
        .pr(M)
        .gap(S)
        .center_y()
        .window_drag()
        .child(row().w(START).child(workspace_button(app, k)))
        .child(row().grow(1.0).shrink().min_w(0.0).justify_center().child(find_button(k)))
        .child(end)
}

/// The ends of the bar are as wide as each other, so the find button sits in the window's middle.
const START: f32 = 260.0;
const END: f32 = START + BUTTONS + 10.0 - M;

/// Find a chat, an agent or an action: the palette, from where everyone looks first.
fn find_button(k: &Kit) -> El {
    let label = tr("Find a chat, an agent or an action");
    // Written as the shortcuts sheet writes it, so it's translated the same way.
    let shortcut = tr("⌘K");
    let shortcut = if cfg!(target_os = "macos") { shortcut } else { shortcut.replace('⌘', "Ctrl+") };
    let button = row()
        .key("topbar-find")
        .role("button")
        .label(label.clone())
        .help(label.clone())
        .focusable(true)
        .w_full()
        .max_w(420.0)
        .h(28.0)
        .pl(10.0)
        .pr(4.0)
        .gap(S)
        .radius(style::R_ROW)
        .center_y()
        .fill(style::subtle(k))
        .border(1.0, k.c.border_weak)
        .child(icon(&icons::SEARCH, 14.0).color(k.c.icon_faint))
        .child(text(label).font(k.ty.ui).color(k.c.text_faint).truncate().grow(1.0).shrink())
        .child(style::keycap(shortcut, k))
        .on_press(App::toggle_palette);
    k.interactive(button)
}

/// Whether Stop all would stop more than the open chat's own Stop: something is at work outside
/// the chat on screen, or no chat is.
fn stops_more(app: &App) -> bool {
    if !app.core.any_busy() {
        return false;
    }
    let open = app.selected.filter(|_| app.pane == Pane::Chat);
    let here = open.is_some_and(|c| !app.core.busy(c).is_empty());
    let elsewhere = app.core.channels().iter().any(|c| Some(c.id) != open && !app.core.busy(c.id).is_empty());
    elsewhere || !here
}

/// The workspace's name, with a dot saying whether a server answers; it opens the menu.
fn workspace_button(app: &App, k: &Kit) -> El {
    let (name, dot, help) = match app.core.place() {
        Place::Here => (tr("This computer"), k.c.success.fg, tr("The agents run on this computer.")),
        Place::Server { address, problem: None, .. } => (address.clone(), k.c.success.fg, tr("Connected")),
        Place::Server { address, problem: Some(problem), .. } => (address.clone(), k.c.warning.fg, problem.clone()),
    };
    let button = row()
        .key("workspace-menu")
        .role("button")
        .label(name.clone())
        .help(help)
        .focusable(true)
        .expanded(app.workspace_menu)
        .h(30.0)
        .max_w(START)
        .pl(4.0)
        .pr(S)
        .gap(S)
        .radius(style::R_ROW)
        .center_y()
        .child(sidebar::logo(24.0))
        .child(text(name).key("sidebar-server").font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink())
        .child(super::dot(dot, style::DOT).key("workspace-state"))
        .child(icon(&icons::CHEVRON_DOWN, 14.0).color(k.c.text_faint))
        .on_press(App::toggle_workspace_menu);
    if app.workspace_menu { button.fill(super::style::selected(k)) } else { k.interactive(button) }
}

/// The workspace menu, while open.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    if !app.workspace_menu {
        return Vec::new();
    }
    let mut rows = Vec::new();
    match app.core.place() {
        Place::Here => {
            rows.push(popmenu::caption(tr("This computer"), Some(tr("The agents run here, on your own plans.")), k));
            rows.push(popmenu::divider(k));
            rows.push(settings_item(k));
            if app.places.is_some() {
                rows.push(popmenu::item(
                    "workspace-connect",
                    &icons::SERVER,
                    tr("Connect to a server…"),
                    |s: &mut App| {
                        s.workspace_menu = false;
                        s.open_connect();
                    },
                    k,
                ));
            }
        }
        Place::Server { address, me, problem } => {
            let role = match me.role {
                Role::Owner => tr("Owner"),
                Role::Member => tr("Member"),
            };
            let who = trf("Signed in as {name} · {role}", &[("name", &me.name), ("role", &role)]);
            let detail = match problem {
                Some(problem) => format!("{who}\n{problem}"),
                None => who,
            };
            rows.push(popmenu::caption(address.clone(), Some(detail), k));
            rows.push(popmenu::divider(k));
            rows.push(settings_item(k));
            let shown = address.clone();
            rows.push(popmenu::item_tx(
                "workspace-copy",
                &icons::COPY,
                tr("Copy the server's address"),
                move |s: &mut App, tx| {
                    s.workspace_menu = false;
                    s.copy("workspace-copy".into(), &shown, tx);
                },
                k,
            ));
            rows.push(popmenu::item(
                "workspace-disconnect",
                &icons::ARROW_LEFT,
                tr("Back to this computer"),
                |s: &mut App| {
                    s.workspace_menu = false;
                    s.disconnect();
                },
                k,
            ));
        }
    }
    popmenu::overlays("workspace", "workspace-menu", Placement::BottomStart, App::close_workspace_menu, rows, k)
}

fn settings_item(k: &Kit) -> El {
    popmenu::item(
        "workspace-settings",
        &icons::SETTINGS,
        tr("Workspace settings"),
        |s: &mut App| {
            s.workspace_menu = false;
            s.open_settings_tab(SettingsTab::Workspace);
        },
        k,
    )
}
