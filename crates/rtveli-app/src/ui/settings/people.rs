//! What a server's owners hand out: its people (everyone sees them; owners invite and remove)
//! and its webhooks (owners only). New links and addresses show once, to copy.

use rtveli_core::model::{AgentId, Role};
use rtveli_i18n::{mark, tr, trf};
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Kit, TextInput};

use super::{card, section};
use crate::app::{App, HOOK_COPIED, INVITE_COPIED, Secret};
use crate::ui::{avatar, form, icons};

pub fn people(app: &App, k: &Kit) -> El {
    let place = app.core.place();
    let me = place.me().map(|p| p.id);
    let manage = place.can_manage();
    let form_state = &app.people;
    let mut list = card(k).key("people").gap(0.0).padding(0.0);
    for (i, person) in app.core.team().iter().enumerate() {
        let id = person.id;
        let you = Some(id) == me;
        let name = if you { trf("{name} (you)", &[("name", &person.name)]) } else { person.name.clone() };
        let role = match person.role {
            Role::Owner => tr("Owner"),
            Role::Member => tr("Member"),
        };
        let mut line = row()
            .key(format!("person-{}", id.0))
            .w_full()
            .px(14.0)
            .py(10.0)
            .gap(12.0)
            .center_y()
            .child(avatar::person(id, &person.name, 28.0, k))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .child(text(name).font(k.ty.ui_medium).color(k.c.text_base).truncate())
                    .child(text(role).font(k.ty.small).color(k.c.text_muted)),
            );
        if manage && !you {
            line = line.child(remove_button(
                mark("Remove"),
                format!("person-remove-{}", id.0),
                form_state.confirm_remove == Some(id),
                mark("Their link stops working."),
                move |s: &mut App| s.remove_person(id),
                k,
            ));
        }
        list = list.child(divided(i, line, k));
    }

    let mut part = col().w_full().gap(10.0).child(list);
    if manage {
        let field = TextInput::new(&form_state.name)
            .placeholder(tr("Their name, like Tamar"))
            .width(None)
            .on_edit(|s: &mut App| &mut s.people.name)
            .on_submit(|s: &mut App, _| s.invite())
            .build(k)
            .key("invite-name");
        let mut body =
            card(k).child(
                row().w_full().gap(8.0).center_y().child(row().grow(1.0).shrink().child(field)).child(
                    Button::new(tr("Invite")).icon(&icons::USER_PLUS).on_press(App::invite).build(k).key("invite"),
                ),
            );
        if let Some(secret) = &form_state.invited {
            body = body.child(shown_once(
                "invited",
                &trf(
                    "{name}'s link. Send it privately: it's shown only now, and works until you remove them.",
                    &[("name", &secret.name)],
                ),
                secret,
                app.copied.as_deref() == Some(INVITE_COPIED),
                App::copy_invite,
                k,
            ));
        }
        part = part.child(body);
    }
    if let Some(error) = &form_state.error {
        part = part.child(form::error("people-error", error, k));
    }
    section(mark("People"), part, k)
}

/// The server's webhooks, which put tasks on its board, and a form for a new one.
pub fn webhooks(app: &App, k: &Kit) -> El {
    let hooks = &app.hooks;
    let mut list = card(k).key("hooks").gap(0.0).padding(0.0);
    for (i, hook) in app.core.hooks().iter().enumerate() {
        let id = hook.id;
        let who = hook
            .spec
            .assignee
            .and_then(|a| app.core.agent(a))
            .map_or_else(|| tr("Nobody yet"), |a| a.name().to_string());
        let under = if hook.spec.start {
            trf("For {name}, started at once", &[("name", &who)])
        } else {
            trf("For {name}", &[("name", &who)])
        };
        let line = row()
            .key(format!("hook-{}", id.0))
            .w_full()
            .px(14.0)
            .py(10.0)
            .gap(12.0)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .child(text(hook.spec.name.clone()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
                    .child(text(under).font(k.ty.small).color(k.c.text_muted)),
            )
            .child(remove_button(
                mark("Delete"),
                format!("hook-delete-{}", id.0),
                hooks.confirm_delete == Some(id),
                mark("Its address stops working."),
                move |s: &mut App| s.delete_hook(id),
                k,
            ));
        list = list.child(divided(i, line, k));
    }
    if app.core.hooks().is_empty() {
        list = list.child(row().px(14.0).py(12.0).child(text(tr("None yet.")).font(k.ty.small).color(k.c.text_muted)));
    }

    let name = TextInput::new(&hooks.name)
        .placeholder(tr("GitHub issues"))
        .width(None)
        .on_edit(|s: &mut App| &mut s.hooks.name)
        .on_submit(|s: &mut App, _| s.create_hook())
        .build(k)
        .key("hook-name");
    let mut who = row().gap(6.0).flex_wrap().child(form::chip(
        "hook-nobody".into(),
        tr("Nobody yet"),
        hooks.assignee.is_none(),
        None,
        Box::new(|s| s.choose_hook_assignee(None)),
        k,
    ));
    for agent in app.core.agents() {
        let id: AgentId = agent.id;
        who = who.child(form::chip(
            format!("hook-assignee-{}", id.0),
            agent.name().to_string(),
            hooks.assignee == Some(id),
            Some(avatar::agent(app, id, 16.0)),
            Box::new(move |s| s.choose_hook_assignee(Some(id))),
            k,
        ));
    }
    let start = form::described(
        Checkbox::new(hooks.start)
            .label(tr("Start them at once"))
            .disabled(hooks.assignee.is_none())
            .on_toggle(|s: &mut App| s.hooks.start = !s.hooks.start)
            .build(k)
            .key("hook-start"),
        &tr("Its agent picks each task up as it comes, instead of waiting on the board."),
        k,
    );
    let mut body = card(k)
        .child(form::field(mark("Name"), mark("What posts to it, in a few words."), name, k))
        .child(text(tr("Its tasks go to")).font(k.ty.small_medium).color(k.c.text_muted))
        .child(who)
        .child(start)
        .child(row().child(Button::new(tr("Make a webhook")).on_press(App::create_hook).build(k).key("hook-create")));
    if let Some(secret) = &hooks.made {
        body = body.child(shown_once(
            "hook-made",
            &trf(
                "The address for \u{201c}{name}\u{201d}. Keep it secret: anyone with it can put tasks on the board. It's shown only now.",
                &[("name", &secret.name)],
            ),
            secret,
            app.copied.as_deref() == Some(HOOK_COPIED),
            App::copy_hook,
            k,
        ));
    }
    if let Some(error) = &hooks.error {
        body = body.child(form::error("hook-error", error, k));
    }

    let intro = text(tr(
        "Post JSON with a title (and notes, url) to a webhook's address, or point a GitHub repository's issue events at it, and the task goes on the board.",
    ))
    .font(k.ty.small)
    .color(k.c.text_muted)
    .wrap()
    .w_full();
    section(mark("Webhooks"), col().w_full().gap(10.0).child(intro).child(list).child(body), k)
}

/// A row in a card, under a line unless it's the first.
fn divided(i: usize, line: El, k: &Kit) -> El {
    if i == 0 { line } else { col().w_full().child(rune::el().w_full().h(1.0).fill(k.c.border_weak)).child(line) }
}

/// `label`, then a red "Sure? Press again" until the second press.
fn remove_button(
    label: &'static str,
    key: String,
    asking: bool,
    help: &str,
    press: impl Fn(&mut App) + 'static,
    k: &Kit,
) -> El {
    Button::new(if asking { tr("Sure? Press again") } else { tr(label) })
        .variant(if asking { ButtonVariant::Danger } else { ButtonVariant::GhostMuted })
        .help(tr(help))
        .on_press(press)
        .build(k)
        .key(key)
}

/// A secret just made: what it is, then the address in one line with Copy.
fn shown_once(key: &str, note: &str, secret: &Secret, copied: bool, copy: fn(&mut App, &mut Tx), k: &Kit) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .gap(8.0)
        .child(text(note.to_string()).font(k.ty.small).color(k.c.text_muted).wrap().w_full())
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    row()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .px(10.0)
                        .py(7.0)
                        .radius(8.0)
                        .fill(k.c.surface_base)
                        .border(1.0, k.c.border_weak)
                        .child(text(secret.address.clone()).font(k.ty.mono).color(k.c.text_base).truncate().shrink()),
                )
                .child(
                    Button::new(if copied { tr("Copied") } else { tr("Copy") })
                        .icon(if copied { &icons::CHECK } else { &icons::COPY })
                        .variant(ButtonVariant::Neutral)
                        .on_press_tx(copy)
                        .build(k)
                        .key(format!("{key}-copy")),
                ),
        )
}
