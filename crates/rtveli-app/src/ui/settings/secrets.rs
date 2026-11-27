//! Settings → Secrets, for those who manage the workspace: the API keys and tokens agents and
//! their MCP servers get as environment variables. Each shows its name, the last characters of
//! its value, who may use it and when it was set; a value is never shown again once saved.

use rtveli_core::Place;
use rtveli_core::model::{AgentId, ProviderKind, Secret, SecretScope, Timestamp};
use rtveli_i18n::{mark, tr, trf, trn};
use rune::{El, col, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Field, Kit, SegmentedControl, State, TextInput};

use super::{card, divided, list_card, section};
use crate::app::{App, SecretForm};
use crate::ui::style::{self, M, S};
use crate::ui::{avatar, form, icons, time};

pub fn view(app: &App, k: &Kit) -> Vec<El> {
    let mut secrets = app.core.secrets();
    // The ones to set again first: until they are, the agents that use them start without them.
    secrets.sort_by(|a, b| b.unreadable.cmp(&a.unreadable).then_with(|| a.name.cmp(&b.name)));
    let mut out = vec![intro(app, k)];
    let unreadable = secrets.iter().filter(|s| s.unreadable).count();
    if unreadable > 0 {
        out.push(
            row()
                .key("secrets-unreadable")
                .w_full()
                .gap(6.0)
                .child(icon(&icons::CIRCLE_ALERT, 13.0).color(k.c.warning.fg))
                .child(
                    text(trn(
                        unreadable as u64,
                        "{n} secret needs setting again. Agents that use it start without it.",
                        "{n} secrets need setting again. Agents that use them start without them.",
                        &[],
                    ))
                    .font(k.ty.small)
                    .color(k.c.warning.fg)
                    .wrap()
                    .grow(1.0)
                    .shrink(),
                ),
        );
    }
    let view = &app.secrets;
    let form_state = view.form.as_ref();
    let adding = form_state.is_some_and(|f| f.editing.is_none());
    let mut part = col().w_full().gap(10.0);
    if secrets.is_empty() && !adding {
        let add = add_button(k);
        part = part.child(style::empty_state(
            "secrets-nothing",
            &icons::KEY_ROUND,
            tr("No secrets yet"),
            tr("Add the API keys and tokens your agents and apps need, instead of setting environment variables."),
            Some(add),
            k,
        ));
    } else if !secrets.is_empty() {
        let mut list = list_card(k).key("secrets");
        for (i, secret) in secrets.iter().enumerate() {
            let line = match form_state.filter(|f| f.editing == Some(secret.id)) {
                Some(form_state) => col().w_full().padding(M).gap(10.0).child(editor(app, form_state, Some(secret), k)),
                None => secret_row(app, secret, k),
            };
            list = list.child(divided(i, line, k));
        }
        part = part.child(list);
    }
    if let Some(form_state) = form_state.filter(|f| f.editing.is_none()) {
        part = part.child(card(k).gap(10.0).child(editor(app, form_state, None, k)));
    } else if !secrets.is_empty() {
        part = part.child(row().child(add_button(k)));
    }
    if let Some(done) = &view.done {
        part = part.child(text(done.clone()).key("secret-done").font(k.ty.small).color(k.c.success.fg).wrap().w_full());
    }
    if let Some(error) = &view.error {
        part = part.child(form::error("secret-delete-error", error, k));
    }
    out.push(section(mark("Secrets"), part, k));
    out
}

/// What the vault is for, where it keeps values, and when agents get them.
fn intro(app: &App, k: &Kit) -> El {
    let first = match app.core.place() {
        Place::Here => {
            tr("Keys and tokens your agents use. Rtveli keeps them encrypted on this computer and never shows a value \
             again after you save it.")
        }
        Place::Server { .. } => {
            tr("Keys and tokens your agents use. Rtveli keeps them encrypted on the server and never shows a value \
             again after you save it.")
        }
    };
    col().key("secrets-intro").w_full().gap(4.0).child(style::note(first, k)).child(style::note(
        tr("An agent gets the ones it may use, and so do its MCP servers, the next time it starts. Backups leave them out."),
        k,
    ))
}

fn add_button(k: &Kit) -> El {
    Button::new(tr("Add a secret"))
        .variant(ButtonVariant::Neutral)
        .icon(&icons::PLUS)
        .on_press(App::new_secret)
        .build(k)
        .key("secret-new")
}

/// Who may use a secret, in a few words, and whether that's nobody (every agent it named is gone).
pub fn scope_words(app: &App, scope: &SecretScope) -> (String, bool) {
    match scope {
        SecretScope::All => (tr("Every agent"), false),
        SecretScope::Agents(agents) => match names(app, agents) {
            None => (tr("No agent can use it"), true),
            Some(names) => (names, false),
        },
    }
}

/// The agents still there among `agents`, by name: two at most, then how many more.
pub fn names(app: &App, agents: &[AgentId]) -> Option<String> {
    let names: Vec<&str> = agents.iter().filter_map(|&a| app.core.agent(a)).map(|a| a.name()).collect();
    match names.len() {
        0 => None,
        1 | 2 => Some(names.join(", ")),
        n => Some(trn(
            (n - 2) as u64,
            "{names} and {n} more",
            "{names} and {n} more",
            &[("names", &names[..2].join(", "))],
        )),
    }
}

/// When it was set, and on a server by whom, in the chat's words for days.
fn when_set(app: &App, secret: &Secret) -> String {
    let now = Timestamp::now();
    let today = time::date(secret.updated_at).is_some() && time::date(secret.updated_at) == time::date(now);
    let yesterday = time::date(now).and_then(|d| d.yesterday().ok()) == time::date(secret.updated_at);
    let clock = time::clock(secret.updated_at);
    let day = time::day(secret.updated_at, now);
    match app.core.place() {
        Place::Here if today => trf("Set at {time}", &[("time", &clock)]),
        Place::Here if yesterday => tr("Set yesterday"),
        Place::Here => trf("Set {day}", &[("day", &day)]),
        Place::Server { .. } if today => trf("Set by {name} at {time}", &[("name", &secret.set_by), ("time", &clock)]),
        Place::Server { .. } if yesterday => trf("Set by {name} yesterday", &[("name", &secret.set_by)]),
        Place::Server { .. } => trf("Set by {name}, {day}", &[("name", &secret.set_by), ("day", &day)]),
    }
}

/// What deleting it would take away, beyond the secret: "Rusa's API key comes from it."
fn used_by(app: &App, name: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for agent in app.core.agents() {
        let providers = std::iter::once(&agent.spec.provider).chain(agent.spec.fallback.as_ref());
        let takes = providers.into_iter().any(|p| {
            p.kind() == ProviderKind::OpenAi
                && matches!(p, rtveli_core::model::Provider::OpenAi { api_key_env: Some(var), .. } if var == name)
        });
        if takes {
            lines.push(trf("{name}'s API key comes from it.", &[("name", agent.name())]));
        }
    }
    for listing in rtveli_core::catalog().apps.iter().filter(|a| a.needs.iter().any(|n| n == name)) {
        if !app.agents_with_app(&listing.id).is_empty() {
            lines.push(trf("{app} needs it.", &[("app", &listing.name)]));
        }
    }
    lines
}

fn secret_row(app: &App, secret: &Secret, k: &Kit) -> El {
    let id = secret.id;
    let name = secret.name.clone();
    let meta = if secret.unreadable {
        row()
            .key(format!("secret-unreadable-{name}"))
            .w_full()
            .gap(4.0)
            .center_y()
            .help(tr("Backups leave values out, and a value saved on another computer can't be read on this one."))
            .child(icon(&icons::CIRCLE_ALERT, 13.0).color(k.c.warning.fg))
            .child(
                text(tr("Its value can't be read here. Set it again."))
                    .font(k.ty.small)
                    .color(k.c.warning.fg)
                    .truncate()
                    .shrink(),
            )
    } else {
        let (scope, nobody) = scope_words(app, &secret.scope);
        let line = format!("{} \u{b7} {scope} \u{b7} {}", secret.hint, when_set(app, secret));
        row().w_full().child(
            text(line)
                .key(format!("secret-meta-{name}"))
                .font(k.ty.small)
                .color(if nobody { k.c.warning.fg } else { k.c.text_muted })
                .truncate()
                .shrink(),
        )
    };
    let edit = if secret.unreadable {
        Button::new(tr("Set again")).variant(ButtonVariant::Neutral)
    } else {
        Button::new(tr("Edit")).variant(ButtonVariant::GhostMuted)
    };
    let confirming = app.secrets.confirm_delete == Some(id);
    let mut help = vec![tr("Agents lose it from their next start.")];
    help.extend(used_by(app, &name));
    let delete = Button::new(if confirming { tr("Sure? Press again") } else { tr("Delete") })
        .variant(if confirming { ButtonVariant::Danger } else { ButtonVariant::GhostMuted })
        .help(help.join(" "))
        .on_press(move |s: &mut App| s.delete_secret(id))
        .build(k)
        .key(format!("secret-delete-{name}"));
    row()
        .key(format!("secret-{name}"))
        .w_full()
        .px(M)
        .py(style::ROW_PY)
        .gap(M)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(text(name.clone()).font(k.ty.mono).color(k.c.text_base).truncate().help(name.clone()))
                .child(meta),
        )
        .child(edit.on_press(move |s: &mut App| s.edit_secret(id)).build(k).key(format!("secret-edit-{name}")))
        .child(delete)
}

/// The editor for a new secret, or for `secret`: its name, a field for a value (never the one
/// saved), who may use it, and Cancel and Add (or Save).
fn editor(app: &App, form_state: &SecretForm, secret: Option<&Secret>, k: &Kit) -> El {
    let title = match secret {
        Some(secret) => trf("Edit {name}", &[("name", &secret.name)]),
        None => tr("Add a secret"),
    };
    let mut out = col()
        .key("secret-form")
        .w_full()
        .gap(10.0)
        .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
        .child(name_field(form_state, secret, k))
        .child(value_field(form_state, secret, k))
        .child(scope_field(app, form_state, k));
    let saving = if secret.is_some() { tr("Save") } else { tr("Add") };
    out = out.child(
        row()
            .w_full()
            .gap(S)
            .center_y()
            .child(spacer())
            .child(
                Button::new(tr("Cancel"))
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(App::cancel_secret)
                    .build(k)
                    .key("secret-cancel"),
            )
            .child(
                Button::new(saving)
                    .variant(ButtonVariant::Submit)
                    .disabled(!app.can_save_secret())
                    .on_press(App::save_secret)
                    .build(k)
                    .key("secret-save"),
            ),
    );
    if let Some(error) = &form_state.error {
        out = out.child(form::error("secret-error", error, k));
    }
    out
}

fn name_field(form_state: &SecretForm, secret: Option<&Secret>, k: &Kit) -> El {
    let input = TextInput::new(&form_state.name)
        .placeholder("OPENAI_API_KEY")
        .text_style(k.ty.mono)
        .width(None)
        .on_edit(|s: &mut App| &mut s.secrets.form.get_or_insert_with(SecretForm::new).name)
        .on_change(|s: &mut App, _| {
            if let Some(form) = &mut s.secrets.form {
                form.name_error = None;
            }
        })
        .on_submit(|s: &mut App, _| s.save_secret())
        .build(k)
        .key("secret-name");
    let typed = form_state.name.text.trim();
    let normalized = form_state.normalized();
    let under = match &form_state.name_error {
        Some(problem) => form::error("secret-name-error", problem, k).font(k.ty.small),
        None => {
            let help = if !typed.is_empty() && normalized != form_state.name.text {
                trf("Saved as {name}.", &[("name", &normalized)])
            } else {
                tr("What programs ask for, in capitals: OPENAI_API_KEY.")
            };
            text(help).key("secret-name-help").font(k.ty.small).color(k.c.text_muted).wrap().w_full()
        }
    };
    let mut out = col().w_full().gap(6.0).child(Field::new().label(tr("Name")).control(input).build(k)).child(under);
    if let Some(old) = secret.map(|s| &s.name).filter(|old| !normalized.is_empty() && **old != normalized) {
        out = out.child(
            text(trf("Agents and apps that ask for {old} won't find it under the new name.", &[("old", old)]))
                .key("secret-rename-note")
                .font(k.ty.small)
                .color(k.c.warning.fg)
                .wrap()
                .w_full(),
        );
    }
    out
}

fn value_field(form_state: &SecretForm, secret: Option<&Secret>, k: &Kit) -> El {
    let (placeholder, help) = match secret {
        None => (
            tr("Paste the key or token"),
            tr("Shown only while you type. After you save, Rtveli shows its last four characters."),
        ),
        Some(secret) if secret.unreadable => (tr("Paste it again"), tr("Type a new value to replace it.")),
        Some(secret) => {
            (trf("Leave empty to keep {hint}", &[("hint", &secret.hint)]), tr("Type a new value to replace it."))
        }
    };
    let field = form::secret_value(
        form::SecretInput { key: "secret-value", draft: &form_state.value, revealed: form_state.revealed, placeholder },
        |s: &mut App| &mut s.secrets.form.get_or_insert_with(SecretForm::new).value,
        App::toggle_secret_shown,
        App::save_secret,
        k,
    );
    col()
        .w_full()
        .gap(6.0)
        .child(text(tr("Value")).font(k.ty.ui_medium).color(k.c.text_base))
        .child(field)
        .child(text(help).font(k.ty.small).color(k.c.text_muted).wrap().w_full())
}

/// Every agent, or the ones chosen with chips.
fn scope_field(app: &App, form_state: &SecretForm, k: &Kit) -> El {
    let agents = app.core.agents();
    let choices = [tr("Every agent"), tr("Chosen agents")];
    let mut control = SegmentedControl::new(&choices, Some(usize::from(!form_state.every)))
        .label(tr("Who can use it"))
        .fit()
        .on_pick(|s: &mut App, i, _| s.set_secret_every(i == 0));
    if agents.is_empty() {
        control = control.segment_state(1, State::Disabled);
    }
    let mut out = col()
        .w_full()
        .gap(8.0)
        .child(text(tr("Who can use it")).font(k.ty.ui_medium).color(k.c.text_base))
        .child(row().child(control.build(k).key("secret-scope")));
    if form_state.every {
        let note = if agents.is_empty() { tr("Make an agent first.") } else { tr("Including agents you make later.") };
        return out.child(text(note).key("secret-scope-note").font(k.ty.small).color(k.c.text_muted).wrap().w_full());
    }
    let mut chips = row().w_full().gap(6.0).flex_wrap();
    for agent in agents {
        let id = agent.id;
        chips = chips.child(form::chip(
            format!("secret-agent-{}", id.0),
            agent.name().to_string(),
            form_state.picked.contains(&id),
            Some(avatar::agent(app, id, style::FACE_INLINE)),
            Box::new(move |s| s.toggle_secret_agent(id)),
            k,
        ));
    }
    out = out.child(chips);
    if form_state.picked.is_empty() {
        out = out.child(
            text(tr("Pick at least one agent."))
                .key("secret-scope-note")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .w_full(),
        );
    }
    out
}
