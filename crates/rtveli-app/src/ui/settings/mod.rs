//! Settings, a part at a time: a nav takes the list's place beside the rail, and the main pane
//! shows the chosen part. General (appearance, text size, notifications), where the workspace
//! lives (on this computer, the phones that may connect; on a server, its people), the providers agents run on, skills, the team's memory,
//! permission rules, a server's webhooks, and Rtveli itself.

mod accounts;
mod activity;
mod general;
pub(in crate::ui) mod people;
mod phones;
pub(in crate::ui) mod secrets;

use rtveli_core::Place;
use rtveli_core::model::ProviderKind;
use rtveli_i18n::{mark, tr, trf, trn};
use rune::{El, ScrollSpec, col, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit, Markdown, ScrollBar, Spinner, TextInput};

use super::style::{self, L, M, S};
use super::{avatar, form, header_bar, icons, logos, rules, sidebar, tidy_path, time};
use crate::app::{App, Pane, SettingsTab, UpdateState, hint, short_label};
use rtveli_core::model::Timestamp;

pub fn view(app: &App, k: &Kit) -> El {
    let tab = shown(app);
    let fields = match tab {
        SettingsTab::General => general::view(app, k),
        SettingsTab::Workspace => match app.core.place() {
            Place::Here => vec![workspace(app, k), phones::view(app, k)],
            Place::Server { .. } => vec![workspace(app, k), people::people(app, k)],
        },
        SettingsTab::Providers => {
            accounts::view(app, k).into_iter().chain([providers(app, k), browser(app, k)]).collect()
        }
        SettingsTab::Secrets => secrets::view(app, k),
        SettingsTab::Skills => vec![section(mark("Skills"), card(k).child(super::skills::view(app, k)), k)],
        SettingsTab::Memory => {
            vec![section(mark("What every agent knows"), card(k).child(super::memory::view(app, None, k)), k)]
        }
        SettingsTab::Permissions => vec![permission_rules(app, k)],
        SettingsTab::Webhooks => vec![people::webhooks(app, k)],
        SettingsTab::Activity => activity::view(app, k),
        SettingsTab::About => vec![about(app, k)],
    };
    form::page(&format!("settings-page-{}", tab.id()), tab.label(), fields, k)
}

/// What a part of Settings draws over the page: General's open language list, or a menu or
/// list of Providers' accounts.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    if app.pane != Pane::Settings {
        return Vec::new();
    }
    match shown(app) {
        SettingsTab::General => general::overlays(app, k),
        SettingsTab::Providers => accounts::overlays(app, k),
        _ => Vec::new(),
    }
}

/// The tab to show: the chosen one, unless it isn't offered here (webhooks off a server).
fn shown(app: &App) -> SettingsTab {
    if offered(app, app.settings_tab) { app.settings_tab } else { SettingsTab::General }
}

fn offered(app: &App, tab: SettingsTab) -> bool {
    match tab {
        SettingsTab::Webhooks => matches!(app.core.place(), Place::Server { .. }) && app.core.place().can_manage(),
        SettingsTab::Activity | SettingsTab::Secrets => app.core.place().can_manage(),
        _ => true,
    }
}

/// The parts of Settings, in the list's place beside the rail.
pub fn nav(app: &App, k: &Kit) -> El {
    let current = shown(app);
    let mut list = col().key("settings-nav").w_full().px(S).pb(M).gap(2.0);
    for tab in SettingsTab::ALL.into_iter().filter(|&t| offered(app, t)) {
        let chosen = tab == current;
        let glyph = match tab {
            SettingsTab::General => &icons::PALETTE,
            SettingsTab::Workspace => &icons::SERVER,
            SettingsTab::Providers => &icons::PLUG,
            SettingsTab::Secrets => &icons::KEY_ROUND,
            SettingsTab::Skills => &icons::SPARKLES,
            SettingsTab::Memory => &icons::BRAIN,
            SettingsTab::Permissions => &icons::SHIELD_CHECK,
            SettingsTab::Webhooks => &icons::WEBHOOK,
            SettingsTab::Activity => &icons::HISTORY,
            SettingsTab::About => &icons::INFO,
        };
        let line = style::list_row(format!("settings-tab-{}", tab.id()), tr(tab.label()), chosen, k)
            .role("tab")
            .checked(chosen)
            .child(icon(glyph, 16.0).color(if chosen { k.c.icon_base } else { k.c.icon_muted }))
            .child(text(tr(tab.label())).font(k.ty.ui).color(k.c.text_base))
            .on_press(move |s: &mut App| s.choose_settings_tab(tab));
        list = list.child(line);
    }
    let back = row()
        .key("settings-back")
        .role("button")
        .label(tr("Back to the chats"))
        .help(tr("Back to the chats"))
        .focusable(true)
        .size(28.0, 28.0)
        .radius(style::R_ROW)
        .center()
        .child(icon(&icons::ARROW_LEFT, 16.0).color(k.c.icon_muted))
        .on_press(App::close_editor);
    col()
        .key("sidebar")
        .w_full()
        .h_full()
        .child(
            header_bar("settings-nav-header")
                .px(12.0)
                .gap(6.0)
                .child(k.interactive(back))
                .child(text(tr("Settings")).font(k.ty.ui_medium).color(k.c.text_base).grow(1.0)),
        )
        .child(super::scrolling("settings-nav-scroll", list, k))
}

/// A titled part of a settings page. `title` is translated here: pass a `mark("…")` literal.
pub(super) fn section(title: &str, body: El, k: &Kit) -> El {
    let key = format!("section-{}", title.to_lowercase().replace(' ', "-"));
    style::section(key, tr(title), None, body, k)
}

/// A card holding rows, with a line between each (see [`divided`]).
pub(super) fn list_card(k: &Kit) -> El {
    style::card(k).clip_rounded(style::R_CARD)
}

/// The `i`th row of a [`list_card`], with a line above all but the first.
pub(super) fn divided(i: usize, line: El, k: &Kit) -> El {
    if i == 0 { line } else { col().w_full().child(style::separator(k)).child(line) }
}

/// A card for prose and controls; lists use `style::card_list`.
pub(super) fn card(k: &Kit) -> El {
    style::card(k).padding(L).gap(M)
}

/// This computer, or a server with who you are there; connect or disconnect.
fn workspace(app: &App, k: &Kit) -> El {
    let place = app.core.place();
    let line = |face: El, title: String, under: String| {
        row().w_full().gap(M).center_y().child(face).child(
            col()
                .grow(1.0)
                .shrink()
                .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
                .child(text(under).key("server").font(k.ty.small).color(k.c.text_muted).wrap().w_full()),
        )
    };
    let body = match &place {
        Place::Here => {
            let mut body = card(k).child(line(
                sidebar::logo(32.0, k),
                tr("This computer"),
                tr("Agents run here, on the plans signed in on this computer."),
            ));
            if app.places.is_some() {
                body = body.child(row().child(
                    Button::new(tr("Connect to a server…")).on_press(App::open_connect).build(k).key("open-connect"),
                ));
            }
            body
        }
        Place::Server { address, me, problem } => {
            let under = match problem {
                Some(problem) => problem.clone(),
                None => trf(
                    "{name} on {address}. Agents run on the server's plans.",
                    &[("name", &me.name), ("address", address)],
                ),
            };
            card(k).child(line(avatar::person(me.id, &me.name, 32.0, k), address.clone(), under)).child(
                row().child(
                    Button::new(tr("Disconnect"))
                        .help(tr("Back to this computer's agents"))
                        .on_press(App::disconnect)
                        .build(k)
                        .key("disconnect"),
                ),
            )
        }
    };
    let mut out = col().w_full().gap(24.0).child(section(mark("Workspace"), body, k));
    if matches!(place, Place::Here) {
        out = out.child(section(mark("Backups"), backups(app, k), k));
    }
    out
}

/// Back up this computer's workspace, or restore one (which asks first).
fn backups(app: &App, k: &Kit) -> El {
    let view = &app.backup;
    let mut body = card(k)
        .key("backups")
        .child(
            text(tr("A backup is a folder with your chats, agents, tasks and settings, and the files attached to \
                 messages. Agents' folders and branches stay in your repositories. Secrets' values stay out of it: \
                 set them again after you restore."))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
        )
        .child(
            row()
                .gap(S)
                .child(Button::new(tr("Back up…")).on_press_tx(App::choose_backup_place).build(k).key("backup-make"))
                .children(app.places.is_some().then(|| {
                    Button::new(tr("Restore from a backup…"))
                        .variant(ButtonVariant::Neutral)
                        .on_press_tx(App::choose_backup_to_restore)
                        .build(k)
                        .key("backup-restore")
                })),
        );
    if let Some(folder) = &view.restoring {
        body = body.child(
            row()
                .key("backup-confirm")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text(trf(
                        "Restore {folder}? Your agents stop, and what's here now is set aside in the data folder.",
                        &[("folder", &tidy_path(folder))],
                    ))
                    .font(k.ty.small)
                    .color(k.c.warning.fg)
                    .wrap()
                    .grow(1.0)
                    .shrink(),
                )
                .child(
                    Button::new(tr("Cancel"))
                        .variant(ButtonVariant::GhostMuted)
                        .on_press(App::cancel_restore)
                        .build(k)
                        .key("backup-cancel"),
                )
                .child(
                    Button::new(tr("Restore"))
                        .variant(ButtonVariant::Danger)
                        .on_press(App::restore_backup)
                        .build(k)
                        .key("backup-confirm-yes"),
                ),
        );
    }
    if let Some(done) = &view.done {
        body = body.child(text(done.clone()).key("backup-done").font(k.ty.small).color(k.c.success.fg).wrap().w_full());
    }
    if view.unreadable > 0 {
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text(trn(
                        view.unreadable as u64,
                        "{n} secret needs setting again in Settings \u{2192} Secrets.",
                        "{n} secrets need setting again in Settings \u{2192} Secrets.",
                        &[],
                    ))
                    .key("backup-secrets")
                    .font(k.ty.small)
                    .color(k.c.warning.fg)
                    .wrap()
                    .grow(1.0)
                    .shrink(),
                )
                .child(
                    Button::new(tr("Open Secrets"))
                        .variant(ButtonVariant::GhostMuted)
                        .on_press(|s: &mut App| s.choose_settings_tab(SettingsTab::Secrets))
                        .build(k)
                        .key("backup-open-secrets"),
                ),
        );
    }
    if let Some(error) = &view.error {
        body = body.child(form::error("backup-error", error, k));
    }
    body
}

/// Each provider: what it is, which agents run on it, and the models it offers.
fn providers(app: &App, k: &Kit) -> El {
    let manage = app.core.place().can_manage();
    let mut rows = Vec::new();
    for &kind in ProviderKind::ALL.iter() {
        let agents: Vec<&str> = app
            .core
            .agents()
            .iter()
            .filter(|a| app.core.active_provider(a.id).is_some_and(|p| p.kind() == kind))
            .map(|a| a.name())
            .collect();
        let used = if agents.is_empty() { tr("No agents") } else { agents.join(", ") };
        let models = app.core.models(kind).iter().filter(|m| m.id != "default").count();
        let listable = kind.is_program();
        let models_el = if app.core.loading_models(kind) {
            row()
                .gap(6.0)
                .center_y()
                .child(Spinner::new().size(12.0).color(k.c.text_muted).build(k))
                .child(text(tr("Asking…")).font(k.ty.small).color(k.c.text_muted))
        } else if models > 0 {
            row().child(text(trn(models as u64, "{n} model", "{n} models", &[])).font(k.ty.small).color(k.c.text_muted))
        } else if listable && manage {
            row().child(
                Button::new(tr("List models"))
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(move |s: &mut App| s.load_models(kind))
                    .build(k)
                    .key(format!("provider-load-{}", kind.id())),
            )
        } else {
            row()
        };
        let check_button = (listable && manage).then(|| {
            Button::new(if app.core.provider_check(kind).is_some() { tr("Check again") } else { tr("Check sign-in") })
                .variant(ButtonVariant::GhostMuted)
                .disabled(app.core.checking_provider(kind))
                .on_press(move |s: &mut App| s.check_provider(kind))
                .build(k)
                .key(format!("provider-check-{}", kind.id()))
        });
        let line = style::card_row()
            .key(format!("provider-row-{}", kind.id()))
            .child(
                row()
                    .size(style::FACE_LIST, style::FACE_LIST)
                    .radius(style::R_ROW)
                    .fill(style::selected(k))
                    .center()
                    .child(logos::logo(kind, 18.0, k)),
            )
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .gap(2.0)
                    .child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .child(text(tr(short_label(kind))).font(k.ty.ui_medium).color(k.c.text_base))
                            .child(text(used).font(k.ty.small).color(k.c.text_faint).truncate().shrink()),
                    )
                    .child(text(tr(hint(kind))).font(k.ty.small).color(k.c.text_muted).wrap().w_full())
                    .children(super::plan_usage_text(app, kind).map(|usage| {
                        // The account new sessions use, named when it isn't the own sign-in.
                        let on = app
                            .core
                            .account_in_use(kind)
                            .and_then(|id| app.core.accounts().into_iter().find(|a| a.id == id));
                        let line = match on {
                            Some(account) => trf(
                                "Plan used on \u{201c}{account}\u{201d}: {usage}",
                                &[("account", &account.name), ("usage", &usage)],
                            ),
                            None => trf("Plan used: {usage}", &[("usage", &usage)]),
                        };
                        text(line)
                            .key(format!("provider-usage-{}", kind.id()))
                            .font(k.ty.small_medium)
                            .color(k.c.text_base)
                            .wrap()
                            .w_full()
                    }))
                    .children(checked(app, kind, k)),
            )
            .child(row().gap(4.0).center_y().children(check_button).child(models_el));
        rows.push(line);
    }
    section(mark("Providers"), style::card_list(rows, k), k)
}

/// Browse, which agents use the person's browser through: whether it's installed where they run.
fn browser(app: &App, k: &Kit) -> El {
    let browsing: Vec<&str> = app.core.agents().iter().filter(|a| a.spec.uses_browse()).map(|a| a.name()).collect();
    let used = if browsing.is_empty() { tr("No agents") } else { browsing.join(", ") };
    let line = style::card_row()
        .key("browser-row")
        .child(
            row()
                .size(style::FACE_LIST, style::FACE_LIST)
                .radius(style::R_ROW)
                .fill(style::selected(k))
                .center()
                .child(icon(&icons::EXTERNAL_LINK, 16.0).color(k.c.text_muted)),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .gap(2.0)
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(text("Browse").font(k.ty.ui_medium).color(k.c.text_base))
                        .child(text(used).font(k.ty.small).color(k.c.text_faint).truncate().shrink()),
                )
                .child(
                    text(tr("Lets agents use your own Chrome, Edge, Brave or Arc, with your sign-ins: choose it \
                             for an agent under Can use the browser."))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap()
                    .w_full(),
                )
                .children(super::browse::state_line(app, "browser", k))
                .children(server_note(app, k)),
        )
        .child(
            row()
                .gap(4.0)
                .center_y()
                .child(
                    Button::new(tr("What's Browse?"))
                        .variant(ButtonVariant::GhostMuted)
                        .on_press_tx(|s: &mut App, tx| s.open_outside(rtveli_core::BROWSE_INSTALL_PAGE, tx))
                        .build(k)
                        .key("browser-about"),
                )
                .children(super::browse::next_button(app, "browser", k)),
        );
    section(mark("Browser"), style::card_list(vec![line], k), k)
}

/// On a server, Browse is set up on the server's computer, not from here.
fn server_note(app: &App, k: &Kit) -> Option<El> {
    matches!(app.core.place(), Place::Server { .. }).then(|| {
        text(tr("Agents run on the server, so Browse is set up on the server's computer."))
            .font(k.ty.small)
            .color(k.c.text_faint)
            .wrap()
            .w_full()
    })
}

/// What checking the provider's program found: a dot for how it stands, its version, and what it
/// said or what to do.
fn checked(app: &App, kind: ProviderKind, k: &Kit) -> Option<El> {
    use rtveli_core::model::CheckState;
    if app.core.checking_provider(kind) {
        return Some(
            row()
                .key(format!("provider-checking-{}", kind.id()))
                .gap(6.0)
                .center_y()
                .child(Spinner::new().size(12.0).color(k.c.text_muted).build(k))
                .child(text(tr("Checking…")).font(k.ty.small).color(k.c.text_muted)),
        );
    }
    let check = app.core.provider_check(kind)?;
    let (word, color) = match check.state {
        CheckState::Ready => (tr("Ready"), k.c.success.fg),
        CheckState::SignedOut => (tr("Needs setting up"), k.c.warning.fg),
        CheckState::Missing => (tr("Not installed"), k.c.danger.fg),
        CheckState::Unclear => (tr("Installed"), k.c.text_muted),
    };
    let version = check.version.as_deref().map(|v| format!(" {v}")).unwrap_or_default();
    Some(
        row()
            .key(format!("provider-checked-{}", kind.id()))
            .w_full()
            .gap(6.0)
            .child(style::dot(color, 7.0).mt(6.0))
            .child(
                text(format!("{word}{version}. {}", check.detail))
                    .font(k.ty.small)
                    .color(k.c.text_base)
                    .wrap()
                    .grow(1.0)
                    .shrink(),
            ),
    )
}

/// Standing answers to agents' questions, and a form for one that answers every agent.
fn permission_rules(app: &App, k: &Kit) -> El {
    let mut body = card(k).child(
        text(tr("Rtveli answers questions these match without asking you. A * matches anything: Run `cargo test*."))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
    );
    body = body.child(rules::list(app, None, k));
    if app.core.place().can_manage() {
        let field = TextInput::new(&app.rule_form.pattern)
            .placeholder(tr("Run `cargo test*"))
            .width(None)
            .on_edit(|s: &mut App| &mut s.rule_form.pattern)
            .build(k)
            .key("rule-pattern");
        body = body.child(
            row()
                .w_full()
                .gap(S)
                .center_y()
                .child(row().grow(1.0).shrink().child(field))
                .child(Button::new(tr("Allow")).on_press(|s: &mut App| s.add_rule(true)).build(k).key("rule-allow"))
                .child(
                    Button::new(tr("Refuse"))
                        .variant(ButtonVariant::GhostMuted)
                        .on_press(|s: &mut App| s.add_rule(false))
                        .build(k)
                        .key("rule-refuse"),
                ),
        );
        if let Some(error) = &app.rule_form.error {
            body = body.child(form::error("rule-error", error, k));
        }
    }
    section(mark("Permission rules"), body, k)
}

/// Rtveli's version, whether a newer one is out, and where it keeps this computer's workspace.
fn about(app: &App, k: &Kit) -> El {
    let mut head = row()
        .key("about-version")
        .w_full()
        .gap(10.0)
        .center_y()
        .child(sidebar::logo(24.0, k))
        .child(text(format!("Rtveli {}", env!("CARGO_PKG_VERSION"))).font(k.ty.ui_medium).color(k.c.text_base))
        .child(spacer());
    if let Some(button) = update_button(app, k) {
        head = head.child(button);
    }
    let mut body = card(k).child(col().w_full().gap(6.0).child(head).child(update_status(app, k)));
    if app.updates.confirm && app.agents_at_work() {
        body = body.child(update_confirm(k));
    }
    if let UpdateState::Ready { version, notes } = &app.updates.state {
        body = body.child(update_notes(version, notes, k));
    }
    if let Some(places) = &app.places {
        body = body.child(
            text(trf("This computer's workspace is in {folder}.", &[("folder", &tidy_path(places.data()))]))
                .key("data-folder")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .w_full(),
        );
    }
    body = body.child(
        text(format!(
            "{} {}",
            tr("Icons from Lucide (ISC)."),
            tr("Provider and app marks from Simple Icons (CC0), and Playwright's logo (© Microsoft, from playwright.dev, CC BY 4.0, cropped); they are their owners' trademarks.")
        ))
            .key("credits")
            .font(k.ty.small)
            .color(k.c.text_faint)
            .wrap()
            .w_full(),
    );
    section(mark("Rtveli"), body, k)
}

/// The one button beside the version: look for a new one, or restart into the one that's ready.
fn update_button(app: &App, k: &Kit) -> Option<El> {
    let check = |label: String, busy: bool| {
        Button::new(label)
            .variant(ButtonVariant::Neutral)
            .disabled(busy)
            .on_press(App::check_for_updates)
            .build(k)
            .key("update-check")
    };
    let restart = |busy: bool| {
        Button::new(tr("Restart to update"))
            .variant(ButtonVariant::Submit)
            .disabled(busy)
            .on_press(App::restart_to_update)
            .build(k)
            .key("update-restart")
    };
    Some(match &app.updates.state {
        UpdateState::NotHere | UpdateState::Stuck => return None,
        UpdateState::Ready { .. } if app.updates.confirm && app.agents_at_work() => return None,
        // Pressed again after a failed install, it tries the same download again.
        UpdateState::Ready { .. } => restart(false),
        UpdateState::Installing { .. } => restart(true),
        UpdateState::Failed(_) => check(tr("Try again"), false),
        UpdateState::Checking | UpdateState::Downloading { .. } => check(tr("Check for updates"), true),
        UpdateState::Idle | UpdateState::UpToDate { .. } => check(tr("Check for updates"), false),
    })
}

/// Where updating stands, in a line under the version.
fn update_status(app: &App, k: &Kit) -> El {
    let (line, color) = match &app.updates.state {
        UpdateState::Idle if app.prefs.check_updates => {
            (tr("Rtveli looks for a new version once a day."), k.c.text_muted)
        }
        UpdateState::Idle => (tr("Automatic checks are off."), k.c.text_muted),
        UpdateState::Checking => (tr("Checking for updates…"), k.c.text_muted),
        UpdateState::UpToDate { at } => {
            (trf("Up to date. Checked {when}.", &[("when", &time::ago(*at, Timestamp::now()))]), k.c.text_muted)
        }
        UpdateState::Downloading { version } => {
            (trf("Downloading Rtveli {version}…", &[("version", version)]), k.c.text_muted)
        }
        UpdateState::Ready { .. } if app.updates.install_error.is_some() => {
            (app.updates.install_error.clone().unwrap_or_default(), k.c.warning.fg)
        }
        UpdateState::Ready { version, .. } => (
            trf("Rtveli {version} is ready. Restarting installs it and reopens the window.", &[("version", version)]),
            k.c.text_muted,
        ),
        UpdateState::Installing { version } => {
            (trf("Installing Rtveli {version}…", &[("version", version)]), k.c.text_muted)
        }
        UpdateState::Failed(why) => (why.clone(), k.c.warning.fg),
        UpdateState::NotHere => (tr("This copy was built from source; it doesn't update itself."), k.c.text_muted),
        UpdateState::Stuck => (
            tr("Move Rtveli to your Applications folder, then open it from there, to keep it up to date."),
            k.c.text_muted,
        ),
    };
    text(line).key("update-status").font(k.ty.small).color(color).wrap().w_full()
}

/// Restarting would stop agents at work: asked first.
fn update_confirm(k: &Kit) -> El {
    row()
        .key("update-confirm")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text(tr("Agents are at work. Restarting stops them mid-task."))
                .font(k.ty.small)
                .color(k.c.warning.fg)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
        .child(
            Button::new(tr("Cancel"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(App::cancel_restart_to_update)
                .build(k)
                .key("update-cancel"),
        )
        .child(
            Button::new(tr("Stop and restart"))
                .variant(ButtonVariant::Danger)
                .on_press(App::stop_and_restart_to_update)
                .build(k)
                .key("update-confirm-yes"),
        )
}

/// What's new in the version that's ready, from its release notes.
fn update_notes(version: &str, notes: &str, k: &Kit) -> El {
    let body = Markdown::new(notes.to_string()).style(super::markdown_style(k)).build(k);
    col()
        .w_full()
        .gap(S)
        .child(style::separator(k))
        .child(
            text(trf("New in Rtveli {version}", &[("version", version)])).font(k.ty.small_medium).color(k.c.text_base),
        )
        .child(
            col()
                .key("update-notes")
                .w_full()
                // Padded inside what scrolls, so the end keeps its margin.
                .child(col().w_full().pr(S).pb(S).child(body))
                .scroll(ScrollSpec { stick_bottom: false })
                .shrink()
                .min_h(0.0)
                .max_h(240.0)
                .scroll_bar(k),
        )
}
