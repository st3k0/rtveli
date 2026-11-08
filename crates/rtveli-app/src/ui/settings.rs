//! Settings: where the workspace lives (and the way to the other place), the providers agents can
//! run on (with their models), and Rtveli itself.

use rtveli_core::Place;
use rtveli_core::model::ProviderKind;
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Spinner, Switch, TextInput};

use super::{avatar, form, logos, rules, sidebar, tidy_path, tone};
use crate::app::{App, hint, short_label};

pub fn view(app: &App, k: &Kit) -> El {
    let fields = vec![
        workspace(app, k),
        providers(app, k),
        section("Skills", card(k).child(super::skills::view(app, k)), k),
        section("Team memory", card(k).child(super::memory::view(app, None, k)), k),
        webhooks(app, k),
        permission_rules(app, k),
        notifications(app, k),
        about(app, k),
    ];
    form::page("settings", "Settings", fields, k)
}

fn section(title: &str, body: El, k: &Kit) -> El {
    col().w_full().gap(10.0).child(text(title.to_string()).font(k.ty.small_medium).color(k.c.text_muted)).child(body)
}

fn card(k: &Kit) -> El {
    col().w_full().padding(14.0).gap(12.0).radius(12.0).fill(tone(k, 0.03)).border(1.0, k.c.border_weak)
}

/// This computer, or a server with who you are there; connect or disconnect.
fn workspace(app: &App, k: &Kit) -> El {
    let place = app.core.place();
    let line = |face: El, title: String, under: String| {
        row().w_full().gap(12.0).center_y().child(face).child(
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
                "This computer".into(),
                "Agents run here, on the plans signed in on this computer.".into(),
            ));
            if app.places.is_some() {
                body = body.child(row().child(
                    Button::new("Connect to a server…").on_press(App::open_connect).build(k).key("open-connect"),
                ));
            }
            body
        }
        Place::Server { address, me, problem } => {
            let under = match problem {
                Some(problem) => problem.clone(),
                None => format!("{} on {address}. Agents run on the server's plans.", me.name),
            };
            card(k).child(line(avatar::person(me.id, &me.name, 32.0, k), address.clone(), under)).child(
                row().child(
                    Button::new("Disconnect")
                        .help("Back to this computer's agents")
                        .on_press(App::disconnect)
                        .build(k)
                        .key("disconnect"),
                ),
            )
        }
    };
    section("Workspace", body, k)
}

/// Each provider: what it is, which agents run on it, and the models it offers.
fn providers(app: &App, k: &Kit) -> El {
    let manage = app.core.place().can_manage();
    let mut body = card(k).gap(0.0).padding(0.0);
    for (i, &kind) in ProviderKind::ALL.iter().enumerate() {
        let agents: Vec<&str> = app
            .core
            .agents()
            .iter()
            .filter(|a| app.core.active_provider(a.id).is_some_and(|p| p.kind() == kind))
            .map(|a| a.name())
            .collect();
        let used = if agents.is_empty() { "No agents".to_string() } else { agents.join(", ") };
        let models = app.core.models(kind).iter().filter(|m| m.id != "default").count();
        let listable = kind.is_program();
        let models_el = if app.core.loading_models(kind) {
            row()
                .gap(6.0)
                .center_y()
                .child(Spinner::new().size(12.0).color(k.c.text_muted).build(k))
                .child(text("Asking…").font(k.ty.small).color(k.c.text_muted))
        } else if models > 0 {
            row().child(text(format!("{models} models")).font(k.ty.small).color(k.c.text_muted))
        } else if listable && manage {
            row().child(
                Button::new("List models")
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(move |s: &mut App| s.load_models(kind))
                    .build(k)
                    .key(format!("provider-load-{}", kind.id())),
            )
        } else {
            row()
        };
        let line = row()
            .key(format!("provider-row-{}", kind.id()))
            .w_full()
            .px(14.0)
            .py(12.0)
            .gap(12.0)
            .center_y()
            .child(row().size(32.0, 32.0).radius(9.0).fill(tone(k, 0.06)).center().child(logos::logo(kind, 18.0, k)))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .gap(2.0)
                    .child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .child(text(short_label(kind)).font(k.ty.ui_medium).color(k.c.text_base))
                            .child(text(used).font(k.ty.small).color(k.c.text_faint).truncate().shrink()),
                    )
                    .child(text(hint(kind)).font(k.ty.small).color(k.c.text_muted).wrap().w_full())
                    .children(super::plan_usage_text(app, kind).map(|usage| {
                        text(format!("Plan used: {usage}"))
                            .key(format!("provider-usage-{}", kind.id()))
                            .font(k.ty.small_medium)
                            .color(k.c.text_base)
                            .wrap()
                            .w_full()
                    })),
            )
            .child(models_el);
        body = body.child(line);
        if i + 1 < ProviderKind::ALL.len() {
            body = body.child(rune::el().w_full().h(1.0).fill(k.c.border_weak));
        }
    }
    section("Providers", body, k)
}

/// Standing answers to agents' questions, and a form for one that answers every agent.
fn permission_rules(app: &App, k: &Kit) -> El {
    let mut body = card(k).child(
        text("Rtveli answers questions these match without asking you. A * matches anything: Run `cargo test*.")
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
    );
    body = body.child(rules::list(app, None, k));
    if app.core.place().can_manage() {
        let field = TextInput::new(&app.rule_form.pattern)
            .placeholder("Run `cargo test*")
            .width(None)
            .on_edit(|s: &mut App| &mut s.rule_form.pattern)
            .build(k)
            .key("rule-pattern");
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(row().grow(1.0).shrink().child(field))
                .child(Button::new("Allow").on_press(|s: &mut App| s.add_rule(true)).build(k).key("rule-allow"))
                .child(
                    Button::new("Refuse")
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
    section("Permission rules", body, k)
}

/// A server's webhooks, which put tasks on its board. They're made in the web client, which shows
/// a new one's secret address.
fn webhooks(app: &App, k: &Kit) -> El {
    if !matches!(app.core.place(), Place::Server { .. }) || !app.core.place().can_manage() {
        return col();
    }
    let mut body = card(k).child(
        text("Addresses that put tasks on the board when GitHub or a script posts to them. Make one in the web client, which shows its address once.")
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
    );
    for hook in app.core.hooks() {
        let who = hook.spec.assignee.and_then(|a| app.core.agent(a)).map_or("nobody yet", |a| a.name());
        body = body.child(
            row()
                .key(format!("hook-{}", hook.id.0))
                .w_full()
                .gap(10.0)
                .center_y()
                .child(text(hook.spec.name.clone()).font(k.ty.ui_medium).color(k.c.text_base))
                .child(text(format!("for {who}")).font(k.ty.small).color(k.c.text_muted).grow(1.0)),
        );
    }
    section("Webhooks", body, k)
}

/// Whether to be told, while the window is in the background, when an agent needs you or says
/// something.
fn notifications(app: &App, k: &Kit) -> El {
    let on = app.notifications_on();
    let switch = Switch::new(on)
        .label("Notify me")
        .description(
            "While Rtveli is in the background: when an agent asks before doing something, a workflow waits \
             for your approval, or an agent replies or fails.",
        )
        .on_toggle(move |s: &mut App| s.set_notifications(!on))
        .build(k)
        .key("notifications");
    section("Notifications", card(k).child(switch), k)
}

/// Rtveli's version, and where it keeps this computer's workspace.
fn about(app: &App, k: &Kit) -> El {
    let mut body = card(k).child(
        row()
            .gap(10.0)
            .center_y()
            .child(sidebar::logo(24.0, k))
            .child(text(format!("Rtveli {}", env!("CARGO_PKG_VERSION"))).font(k.ty.ui_medium).color(k.c.text_base)),
    );
    if let Some(places) = &app.places {
        body = body.child(
            text(format!("This computer's workspace is in {}.", tidy_path(places.data())))
                .key("data-folder")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .w_full(),
        );
    }
    section("About", body, k)
}
