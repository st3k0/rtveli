//! The bar across the top of the window: the button that folds the list at its start, the way
//! to find anything (the palette, ⌘K) in its middle, and Stop all while anything runs. It drags
//! the window, and on macOS leaves room at its left end for the window buttons.
//!
//! Whose workspace this is (this computer, or a server and who you are there) is the tile at the
//! foot of the rail, [`workspace_tile`], with its menu here.

use rtveli_core::Place;
use rtveli_core::model::Role;
use rtveli_i18n::{tr, trf};
use rune::{El, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Menu, MenuItem, Placement};

use super::style::{self, M, S};
use super::{icons, sidebar};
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
        .child(row().w(START).center_y().child(super::panes::left_toggle(app, k)))
        .child(row().grow(1.0).shrink().min_w(0.0).justify_center().child(find_button(k)))
        .child(end.child(browser_button(app, k)))
}

/// Shows or hides the browser panel: web pages beside the chat.
fn browser_button(app: &App, k: &Kit) -> El {
    let label = if app.browser.open { tr("Hide the browser") } else { tr("Show the browser") };
    rune_kit::IconButton::new(&icons::GLOBE)
        .variant(if app.browser.open {
            rune_kit::IconButtonVariant::Ghost
        } else {
            rune_kit::IconButtonVariant::GhostMuted
        })
        .label(label.clone())
        .help(label)
        .shortcut(if cfg!(target_os = "macos") { "⌥⌘B" } else { "Ctrl+Alt+B" })
        .on_press(App::toggle_panel)
        .build(k)
        .key("topbar-browser")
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

/// The workspace as a tile at the foot of the rail: Rtveli's mark, with a dot saying whether a
/// server answers; pressing it opens the menu. Its name is in its label and on hover.
pub fn workspace_tile(app: &App, k: &Kit) -> El {
    let (name, dot, state) = match app.core.place() {
        Place::Here => (tr("This computer"), k.c.success.fg, tr("The agents run on this computer.")),
        Place::Server { address, problem: None, .. } => (address.clone(), k.c.success.fg, tr("Connected")),
        Place::Server { address, problem: Some(problem), .. } => (address.clone(), k.c.warning.fg, problem.clone()),
    };
    let face = el()
        .size(28.0, 28.0)
        .child(row().size(28.0, 28.0).absolute(0.0, 0.0).center().child(sidebar::logo(24.0)))
        .child(super::dot(dot, style::DOT).key("workspace-state").border(2.0, k.c.bg_deep).absolute(20.0, 20.0));
    let tile = row()
        .key("workspace-menu")
        .role("button")
        .label(name.clone())
        .help(format!("{name}\n{state}"))
        .help_side(rune::Side::Right)
        .focusable(true)
        .expanded(app.workspace_menu)
        .size(40.0, 40.0)
        .radius(10.0)
        .center()
        .child(face)
        .on_press(App::toggle_workspace_menu);
    let tile = if app.workspace_menu { tile.fill(style::selected(k)) } else { k.interactive(tile) };
    // The menu is keyed `place`: the kit names a menu's panel `{key}-menu`, which the tile is.
    style::menu_trigger("place", app.workspace_menu, tile, k)
}

/// The workspace menu, while open.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    if !app.workspace_menu {
        return Vec::new();
    }
    let mut menu = Menu::new("place")
        .open(true)
        .placement(Placement::Right)
        .min_width(style::MENU)
        .on_close(App::close_workspace_menu);
    match app.core.place() {
        Place::Here => {
            menu = menu.label(tr("This computer")).group_label(tr("This computer")).separator().item(settings_item());
            if app.places.is_some() {
                menu = menu.item(
                    MenuItem::new(tr("Connect to a server…")).key("workspace-connect").icon(&icons::SERVER).on_select(
                        |s: &mut App| {
                            s.workspace_menu = false;
                            s.open_connect();
                        },
                    ),
                );
            }
        }
        // A problem reaching the server shows over the chat, so the menu says only where and who.
        Place::Server { address, me, .. } => {
            let role = match me.role {
                Role::Owner => tr("Owner"),
                Role::Member => tr("Member"),
            };
            let who = trf("Signed in as {name} · {role}", &[("name", &me.name), ("role", &role)]);
            let shown = address.clone();
            menu = menu
                .label(address.clone())
                .group_label(address.clone())
                .group_label(who)
                .separator()
                .item(settings_item())
                .item(
                    MenuItem::new(tr("Copy the server's address"))
                        .key("workspace-copy")
                        .icon(&icons::COPY)
                        .on_select_tx(move |s: &mut App, tx| {
                            s.workspace_menu = false;
                            s.copy("workspace-copy".into(), &shown, tx);
                        }),
                )
                .item(
                    MenuItem::new(tr("Back to this computer"))
                        .key("workspace-disconnect")
                        .icon(&icons::ARROW_LEFT)
                        .on_select(|s: &mut App| {
                            s.workspace_menu = false;
                            s.disconnect();
                        }),
                );
        }
    }
    style::menu_layer(menu, k)
}

fn settings_item() -> MenuItem {
    MenuItem::new(tr("Workspace settings")).key("workspace-settings").icon(&icons::SETTINGS).on_select(|s: &mut App| {
        s.workspace_menu = false;
        s.open_settings_tab(SettingsTab::Workspace);
    })
}
