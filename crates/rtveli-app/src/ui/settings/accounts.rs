//! Settings → Providers → Accounts: each provider that can have more than one account, with its
//! own sign-in first and the accounts added after it, in the order agents use them. Each row says
//! how it signs in, whether it's in use or resting after its plan's limit, and how much of its plan
//! is used. Owners add, change, reorder and remove accounts; members on a server only see them.

use rtveli_core::Place;
use rtveli_core::model::{Account, AccountId, ProviderKind, SignIn};
use rtveli_i18n::{mark, tr, trf};
use rune::{Color, El, col, el, icon, row, spacer, text};
use rune_kit::{
    Button, ButtonVariant, Field, IconButton, IconButtonVariant, Kit, Placement, SegmentedControl, Select,
    SelectAppearance, TextInput,
};

use super::{card, divided, list_card, section};
use crate::app::{ACCOUNT_COPIED, AccountForm, App, SettingsTab, short_label};
use crate::ui::style::{self, M, S};
use crate::ui::{form, icons, logos, tidy_path};

/// The section, or nothing when no provider agents use can have accounts.
pub fn view(app: &App, k: &Kit) -> Option<El> {
    let kinds = shown_kinds(app);
    if kinds.is_empty() {
        return None;
    }
    let manage = app.core.place().can_manage();
    let intro = if manage {
        tr("Agents use the first account in the list that hasn't reached its plan's limit. When one does, they carry \
            on with the next one, on the same provider.")
    } else {
        tr("Agents use the first of the server's accounts that hasn't reached its plan's limit. Owners add accounts \
            and choose their order.")
    };
    let mut body = col().w_full().gap(16.0).child(style::note(intro, k).key("accounts-intro"));
    for kind in kinds {
        body = body.child(provider(app, kind, manage, k));
    }
    Some(section(mark("Accounts"), body, k))
}

/// The providers with a list: those that take accounts, that an agent runs on (or falls back
/// to), or that have accounts already.
fn shown_kinds(app: &App) -> Vec<ProviderKind> {
    let accounts = app.core.accounts();
    ProviderKind::ALL
        .iter()
        .copied()
        .filter(|kind| kind.takes_accounts())
        .filter(|&kind| {
            accounts.iter().any(|a| a.kind == kind)
                || app.core.agents().iter().any(|a| {
                    a.spec.provider.kind() == kind || a.spec.fallback.as_ref().is_some_and(|f| f.kind() == kind)
                })
        })
        .collect()
}

/// One provider: its name, its list, the form when adding to it, and Add.
fn provider(app: &App, kind: ProviderKind, manage: bool, k: &Kit) -> El {
    let id = kind.id();
    let label = tr(short_label(kind));
    let accounts: Vec<Account> = app.core.accounts().into_iter().filter(|a| a.kind == kind).collect();
    let form_state = app.accounts.form.as_ref().filter(|f| f.kind == kind);
    let mut list = list_card(k).key(format!("accounts-{id}")).child(own_row(app, kind, k));
    for (i, account) in accounts.iter().enumerate() {
        // The sign-in step stays in the card under the list; the new account is a row like the others.
        let line = match form_state.filter(|f| f.editing == Some(account.id) && !f.signing_in) {
            Some(form_state) => col().w_full().padding(M).gap(10.0).child(editor(app, form_state, Some(account), k)),
            None => account_row(app, account, i, accounts.len(), manage, k),
        };
        list = list.child(divided(i + 1, line, k));
    }
    let mut out = col()
        .w_full()
        .gap(8.0)
        .child(
            row()
                .key(format!("accounts-kind-{id}"))
                .gap(6.0)
                .center_y()
                .child(logos::logo(kind, 14.0, k))
                .child(text(label.clone()).font(k.ty.small_medium).color(k.c.text_muted)),
        )
        .child(list);
    if let Some((failed, error)) = &app.accounts.error
        && *failed == kind
    {
        out = out.child(form::error("account-list-error", error, k));
    }
    if !manage {
        return out;
    }
    // A new account's form, and the sign-in step that follows it while that's still open.
    let adding = form_state.filter(|f| f.editing.is_none() || f.signing_in);
    if let Some(form_state) = adding {
        return out.child(card(k).gap(10.0).child(editor(app, form_state, None, k)));
    }
    if accounts.is_empty() {
        out = out.child(style::note(
            trf(
                "Have a second {provider} plan? Add it, and agents carry on with it when this one reaches its limit.",
                &[("provider", &label)],
            ),
            k,
        )
        .key(format!("accounts-none-{id}")));
    }
    out.child(
        row().child(
            Button::new(trf("Add a {provider} account", &[("provider", &label)]))
                .variant(ButtonVariant::Neutral)
                .icon(&icons::PLUS)
                .on_press(move |s: &mut App| s.new_account(kind))
                .build(k)
                .key(format!("account-new-{id}")),
        ),
    )
}

/// Where an account stands: in use, or resting until its limit ends (which wins).
fn state(app: &App, key: String, limited: Option<rtveli_core::model::Timestamp>, in_use: bool, k: &Kit) -> Option<El> {
    let (color, words, words_color): (Color, String, Color) = match limited {
        Some(until) => (
            k.c.warning.fg,
            trf("Limit reached \u{b7} back at {time}", &[("time", &app.core.local_time(until))]),
            k.c.warning.fg,
        ),
        None if in_use => (k.c.success.fg, tr("In use"), k.c.text_muted),
        None => return None,
    };
    Some(
        row()
            .key(key)
            .gap(6.0)
            .center_y()
            .shrink()
            .min_w(0.0)
            .child(style::dot(color, 7.0))
            .child(text(words).font(k.ty.small).color(words_color).truncate().shrink()),
    )
}

/// The first line: the name, and where it stands (under it, where both don't fit).
fn title(name: String, state: Option<El>, k: &Kit) -> El {
    row()
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .center_y()
        .child(text(name.clone()).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink().help(name))
        .children(state)
}

/// How much of the plan is used, when the provider has said.
fn usage(app: &App, kind: ProviderKind, account: Option<AccountId>, key: String, k: &Kit) -> Option<El> {
    crate::ui::plan_usage_line(app, app.core.plan_usage_of(kind, account)).map(|usage| {
        text(trf("Plan used: {usage}", &[("usage", &usage)]))
            .key(key)
            .font(k.ty.small_medium)
            .color(k.c.text_base)
            .wrap()
            .w_full()
    })
}

/// The provider's own sign-in: always first, with nothing to change.
fn own_row(app: &App, kind: ProviderKind, k: &Kit) -> El {
    let id = kind.id();
    let name = match app.core.place() {
        Place::Here => tr(Account::OWN_SIGN_IN),
        Place::Server { .. } => tr(Account::SERVER_SIGN_IN),
    };
    let how = if kind == ProviderKind::Custom {
        tr("The environment its agents already get.")
    } else {
        tr("Whatever you signed in with in a terminal.")
    };
    let limited = app.core.account_limit(kind, None);
    let in_use = app.core.account_in_use(kind).is_none();
    row().key(format!("account-own-{id}")).w_full().px(M).py(style::ROW_PY).gap(M).center_y().child(
        col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(2.0)
            .child(title(name, state(app, format!("account-state-own-{id}"), limited, in_use, k), k))
            .child(
                text(how.clone())
                    .key(format!("account-sign-in-own-{id}"))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .truncate()
                    .help(how),
            )
            .children(usage(app, kind, None, format!("account-usage-own-{id}"), k)),
    )
}

/// How an account signs in, in a line, and whether that's a problem.
fn sign_in_line(app: &App, account: &Account, k: &Kit) -> El {
    let key = format!("account-sign-in-{}", account.id.0);
    let muted = |words: String| {
        text(words.clone()).key(key.clone()).font(k.ty.small).color(k.c.text_muted).truncate().help(words)
    };
    match &account.sign_in {
        SignIn::Folder { path } if path.is_empty() => muted(tr("Own folder")),
        SignIn::Folder { path } => {
            // `~` only for this computer's own folders: a server's home isn't this one's.
            let shown = match app.core.place() {
                Place::Here => tidy_path(std::path::Path::new(path)),
                Place::Server { .. } => path.clone(),
            };
            muted(trf("Own folder \u{b7} {path}", &[("path", &shown)]))
        }
        SignIn::Secret { secret, variable } => {
            // Members can't see the vault, so its names aren't theirs to read.
            if !app.core.place().can_manage() {
                return muted(tr("A token from Secrets"));
            }
            let found = app.core.secrets().into_iter().find(|s| s.id == *secret);
            match found.filter(|s| !s.unreadable) {
                Some(found) => muted(match variable {
                    Some(variable) => trf(
                        "Token from Secrets: {name}, as {variable}",
                        &[("name", &found.name), ("variable", variable)],
                    ),
                    None => trf("Token from Secrets: {name}", &[("name", &found.name)]),
                }),
                None => row()
                    .key(key.clone())
                    .w_full()
                    .gap(4.0)
                    .center_y()
                    .child(icon(&icons::CIRCLE_ALERT, 13.0).color(k.c.warning.fg))
                    .child(
                        text(tr("Its token can't be read here. Set it again in Secrets."))
                            .font(k.ty.small)
                            .color(k.c.warning.fg)
                            .truncate()
                            .shrink(),
                    ),
            }
        }
    }
}

/// An added account: its name and state, how it signs in, its plan, and (for owners) Move up,
/// Move down, Edit and Remove, or one menu of them in a narrow window.
fn account_row(app: &App, account: &Account, at: usize, count: usize, manage: bool, k: &Kit) -> El {
    let id = account.id;
    let n = id.0;
    let limited = app.core.account_limit(account.kind, Some(id));
    let in_use = app.core.account_in_use(account.kind) == Some(id);
    let mut line = row().key(format!("account-{n}")).w_full().px(M).py(style::ROW_PY).gap(M).center_y().child(
        col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(2.0)
            .child(title(account.name.clone(), state(app, format!("account-state-{n}"), limited, in_use, k), k))
            .child(sign_in_line(app, account, k))
            .children(usage(app, account.kind, Some(id), format!("account-usage-{n}"), k)),
    );
    if !manage {
        return line;
    }
    let confirming = app.accounts.confirm_remove == Some(id);
    let remove_help = if in_use {
        tr("Agents working on it move to the next account now.")
    } else {
        tr("Agents on it move to the next account.")
    };
    let remove = |label: String, variant: ButtonVariant| {
        Button::new(label)
            .variant(variant)
            .help(remove_help.clone())
            .on_press(move |s: &mut App| s.remove_account(id))
            .build(k)
            .key(format!("account-remove-{n}"))
    };
    if confirming {
        return line.child(remove(tr("Sure? Press again"), ButtonVariant::Danger));
    }
    if app.is_narrow() {
        let more = IconButton::new(&icons::ELLIPSIS)
            .variant(IconButtonVariant::GhostMuted)
            .label(tr("More"))
            .help(tr("More"))
            .on_press(move |s: &mut App| s.toggle_account_menu(id))
            .build(k)
            .key(format!("account-more-{n}"));
        let open = app.accounts.menu == Some(id);
        return line.child(style::menu_trigger(&format!("account-{n}-menu"), open, more, k));
    }
    let arrow = |glyph: &'static rune::Icon, label: String, up: bool, key: String| {
        IconButton::new(glyph)
            .variant(IconButtonVariant::GhostMuted)
            .label(label.clone())
            .help(label)
            .on_press(move |s: &mut App| s.move_account(id, up))
            .build(k)
            .key(key)
    };
    // With more than one, each arrow keeps its place when it's absent, so they line up down the list.
    if count > 1 {
        let slot = || el().size(ARROW, ARROW);
        line = line
            .child(if at > 0 {
                arrow(&icons::ARROW_UP, tr("Move up"), true, format!("account-up-{n}"))
            } else {
                slot()
            })
            .child(if at + 1 < count {
                arrow(&icons::ARROW_DOWN, tr("Move down"), false, format!("account-down-{n}"))
            } else {
                slot()
            });
    }
    line.child(
        Button::new(tr("Edit"))
            .variant(ButtonVariant::GhostMuted)
            .on_press(move |s: &mut App| s.edit_account(id))
            .build(k)
            .key(format!("account-edit-{n}")),
    )
    .child(remove(tr("Remove"), ButtonVariant::GhostMuted))
}

/// What Settings → Providers draws over the page: a row's menu in a narrow window, or the list of
/// secrets an account can sign in with.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    let mut layer = Vec::new();
    if let Some(form_state) = app.accounts.form.as_ref().filter(|f| f.secret_menu) {
        let _ = secret_select(app, form_state).build(&style::floating_kit(k), &mut layer);
        style::finish_floating(&mut layer, Placement::BottomEnd);
        return layer;
    }
    let Some(id) = app.accounts.menu else { return layer };
    let accounts = app.core.accounts();
    let Some(kind) = accounts.iter().find(|a| a.id == id).map(|a| a.kind) else { return layer };
    let ids: Vec<AccountId> = accounts.iter().filter(|a| a.kind == kind).map(|a| a.id).collect();
    let Some(at) = ids.iter().position(|&a| a == id) else { return layer };
    let n = id.0;
    let mut menu = rune_kit::Menu::new(format!("account-{n}-menu")).label(tr("More")).open(true).min_width(style::MENU);
    if at > 0 {
        menu = menu.item(
            rune_kit::MenuItem::new(tr("Move up"))
                .key(format!("account-{n}-up"))
                .icon(&icons::ARROW_UP)
                .on_select(move |s: &mut App| s.move_account(id, true)),
        );
    }
    if at + 1 < ids.len() {
        menu = menu.item(
            rune_kit::MenuItem::new(tr("Move down"))
                .key(format!("account-{n}-down"))
                .icon(&icons::ARROW_DOWN)
                .on_select(move |s: &mut App| s.move_account(id, false)),
        );
    }
    menu = menu
        .item(
            rune_kit::MenuItem::new(tr("Edit"))
                .key(format!("account-{n}-edit"))
                .on_select(move |s: &mut App| s.edit_account(id)),
        )
        .separator()
        .item(
            rune_kit::MenuItem::new(tr("Remove"))
                .key(format!("account-{n}-remove"))
                .on_select(move |s: &mut App| s.remove_account(id)),
        )
        .on_close(App::close_account_menu);
    style::menu_layer(menu, Placement::BottomEnd, k)
}

/// The form for a new account, or for `account`: its name, how it signs in, and Cancel and Add
/// (or Save). A new folder account turns it into the step that says how to sign in there.
fn editor(app: &App, form_state: &AccountForm, account: Option<&Account>, k: &Kit) -> El {
    let label = tr(short_label(form_state.kind));
    if form_state.signing_in {
        return sign_in_step(app, form_state, k);
    }
    let title = match account {
        Some(account) => trf("Edit \u{201c}{name}\u{201d}", &[("name", &account.name)]),
        None => trf("Add a {provider} account", &[("provider", &label)]),
    };
    let mut out = col()
        .key("account-form")
        .w_full()
        .gap(10.0)
        .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
        .child(name_field(form_state, k))
        .child(sign_in_choice(form_state, k));
    if form_state.by_folder {
        out = out.child(folder_field(app, form_state, k));
        if let Some(command) = account.and_then(|_| app.account_command()) {
            out = out.child(command_box(app, &command, k)).child(sign_in_note(k));
        }
    } else {
        out = out.child(secret_field(app, form_state, k));
        if form_state.kind == ProviderKind::Custom {
            out = out.child(variable_field(form_state, k));
        }
    }
    let saving = if account.is_some() { tr("Save") } else { tr("Add") };
    out = out.child(
        row()
            .w_full()
            .gap(S)
            .center_y()
            .child(spacer())
            .child(
                Button::new(tr("Cancel"))
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(App::cancel_account)
                    .build(k)
                    .key("account-cancel"),
            )
            .child(
                Button::new(saving)
                    .variant(ButtonVariant::Submit)
                    .disabled(!app.can_save_account())
                    .on_press(App::save_account)
                    .build(k)
                    .key("account-save"),
            ),
    );
    if let Some(error) = &form_state.error {
        out = out.child(form::error("account-error", error, k));
    }
    out
}

fn name_field(form_state: &AccountForm, k: &Kit) -> El {
    let input = TextInput::new(&form_state.name)
        .placeholder(tr("Work"))
        .width(None)
        .on_edit(|s: &mut App| s.accounts.field(|f| &mut f.name))
        .on_change(|s: &mut App, _| s.account_name_changed())
        .on_submit(|s: &mut App, _| s.save_account())
        .build(k)
        .key("account-name");
    let under = match &form_state.name_error {
        Some(problem) => form::error("account-name-error", problem, k).font(k.ty.small),
        None => text(tr("Shown in chats when agents move to it."))
            .key("account-name-help")
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
    };
    col().w_full().gap(6.0).child(Field::new().label(tr("Name")).control(input).build(k)).child(under)
}

/// Its own folder, or a token or key from Secrets; a line where the provider takes only one.
fn sign_in_choice(form_state: &AccountForm, k: &Kit) -> El {
    let heading = text(tr("Signs in with")).font(k.ty.ui_medium).color(k.c.text_base);
    let out = col().w_full().gap(8.0).child(heading);
    if form_state.offers_both() {
        let choices = [tr("Its own folder"), tr("A token or key from Secrets")];
        let control = SegmentedControl::new(&choices, Some(usize::from(!form_state.by_folder)))
            .label(tr("Signs in with"))
            .fit()
            .on_pick(|s: &mut App, i, _| s.set_account_by_folder(i == 0));
        return out.child(row().child(control.build(k).key("account-sign-in")));
    }
    let only = if form_state.by_folder {
        trf("{provider} signs in with its own folder.", &[("provider", &tr(short_label(form_state.kind)))])
    } else {
        tr("A token or key from Secrets.")
    };
    out.child(style::note(only, k).key("account-sign-in"))
}

fn folder_field(app: &App, form_state: &AccountForm, k: &Kit) -> El {
    let input = TextInput::new(&form_state.folder)
        .placeholder(tr("Leave empty, and Rtveli makes one"))
        .text_style(k.ty.mono)
        .width(None)
        .on_edit(|s: &mut App| s.accounts.field(|f| &mut f.folder))
        .on_change(|s: &mut App, _| s.account_folder_changed())
        .on_submit(|s: &mut App, _| s.save_account())
        .build(k)
        .key("account-folder");
    let help = match app.core.place() {
        Place::Here => tr("Rtveli makes this folder when you add the account. Already signed in somewhere else? Put \
                           that folder here."),
        Place::Server { .. } => tr("A folder on the server. Rtveli makes it when you add the account."),
    };
    col()
        .w_full()
        .gap(6.0)
        .child(Field::new().label(tr("Folder")).control(input).build(k))
        .child(text(help).key("account-folder-help").font(k.ty.small).color(k.c.text_muted).wrap().w_full())
}

/// The secrets, by name, to pick the account's token or key from.
fn secret_select(app: &App, form_state: &AccountForm) -> Select {
    let mut names: Vec<String> = app.core.secrets().into_iter().map(|s| s.name).collect();
    names.sort();
    let current = form_state.secret.and_then(|id| app.core.secrets().into_iter().find(|s| s.id == id)).map(|s| s.name);
    Select::new("account-secret", &names)
        .label(tr("Token or key"))
        .placeholder(tr("Choose a secret"))
        .appearance(SelectAppearance::Field)
        .width(SECRET_W)
        .menu_width(SECRET_W)
        .current(current.as_deref())
        .open(form_state.secret_menu)
        .step_closed(true)
        .on_toggle(App::toggle_account_secret_menu)
        .on_close(App::close_account_secret_menu)
        .on_choose(|s: &mut App, name: &str, _| s.choose_account_secret(name))
}

const SECRET_W: f32 = 280.0;
/// The side of the kit's icon button, which an absent arrow leaves empty.
const ARROW: f32 = 24.0;

fn secret_field(app: &App, form_state: &AccountForm, k: &Kit) -> El {
    let out = col().w_full().gap(6.0).child(text(tr("Token or key")).font(k.ty.ui_medium).color(k.c.text_base));
    if app.core.secrets().is_empty() {
        return out.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text(tr("Add the token in Secrets first."))
                        .key("account-no-secrets")
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                )
                .child(
                    Button::new(tr("Open Secrets"))
                        .variant(ButtonVariant::GhostMuted)
                        .on_press(|s: &mut App| s.choose_settings_tab(SettingsTab::Secrets))
                        .build(k)
                        .key("account-open-secrets"),
                ),
        );
    }
    // The list is built among the overlays; here only the field it drops from.
    let picker = secret_select(app, form_state).build(k, &mut Vec::new());
    let help = match form_state.kind {
        ProviderKind::ClaudeCode => tr("A token from `claude setup-token`, or an Anthropic API key."),
        ProviderKind::Gemini => tr("A Gemini API key."),
        _ => tr("The token its program needs."),
    };
    out.child(row().child(picker))
        .child(text(help).key("account-secret-help").font(k.ty.small).color(k.c.text_muted).wrap().w_full())
}

fn variable_field(form_state: &AccountForm, k: &Kit) -> El {
    let input = TextInput::new(&form_state.variable)
        .placeholder("API_KEY")
        .text_style(k.ty.mono)
        .width(None)
        .on_edit(|s: &mut App| s.accounts.field(|f| &mut f.variable))
        .on_submit(|s: &mut App, _| s.save_account())
        .build(k)
        .key("account-variable");
    let typed = form_state.variable.text.trim();
    let normalized = form_state.normalized_variable();
    let help = if !typed.is_empty() && normalized != form_state.variable.text {
        trf("Saved as {name}.", &[("name", &normalized)])
    } else {
        tr("The environment variable its program reads the token from.")
    };
    col()
        .w_full()
        .gap(6.0)
        .child(Field::new().label(tr("Variable")).control(input).build(k))
        .child(text(help).key("account-variable-help").font(k.ty.small).color(k.c.text_muted).wrap().w_full())
}

/// What to run, in a box with Copy, under a line saying where.
fn command_box(app: &App, command: &rtveli_core::model::SignInCommand, k: &Kit) -> El {
    let lead_in = match app.core.place() {
        Place::Here => tr(&command.lead_in),
        Place::Server { .. } => match app.accounts.form.as_ref().map(|f| f.kind) {
            Some(ProviderKind::ClaudeCode) => tr("In a terminal on the server (over ssh), run this, then type /login:"),
            Some(ProviderKind::Gemini) => {
                tr("In a terminal on the server (over ssh), run this, then choose how to sign in:")
            }
            _ => tr("In a terminal on the server (over ssh), run this:"),
        },
    };
    super::people::shown_once(
        "account-command",
        &lead_in,
        &command.command,
        app.copied.as_deref() == Some(ACCOUNT_COPIED),
        App::copy_account_command,
        k,
    )
}

fn sign_in_note(k: &Kit) -> El {
    text(tr("Sign in there before this account is needed: Rtveli moves to it only when an account before it hits \
             its limit."))
    .key("account-sign-in-note")
    .font(k.ty.small)
    .color(k.c.text_muted)
    .wrap()
    .w_full()
}

/// After a folder account is added: sign in to it there, then Done.
fn sign_in_step(app: &App, form_state: &AccountForm, k: &Kit) -> El {
    let name = Account::normalize_name(&form_state.name.text);
    let mut out = col().key("account-form").w_full().gap(10.0).child(
        text(trf("Sign in to \u{201c}{name}\u{201d}", &[("name", &name)])).font(k.ty.ui_medium).color(k.c.text_base),
    );
    if let Some(command) = app.account_command() {
        out = out.child(command_box(app, &command, k)).child(sign_in_note(k));
    }
    out.child(row().w_full().child(spacer()).child(
        Button::new(tr("Done")).variant(ButtonVariant::Submit).on_press(App::account_done).build(k).key("account-done"),
    ))
}
