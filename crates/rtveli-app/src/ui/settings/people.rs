//! A server's people, under its workspace: everyone sees who's on it; owners invite someone
//! (their link shows once, to copy) and remove someone.

use rtveli_core::model::Role;
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use super::{card, section};
use crate::app::{App, INVITE_COPIED};
use crate::ui::{avatar, form, icons};

pub fn view(app: &App, k: &Kit) -> El {
    let place = app.core.place();
    let me = place.me().map(|p| p.id);
    let manage = place.can_manage();
    let people = &app.people;
    let mut list = card(k).key("people").gap(0.0).padding(0.0);
    for (i, person) in people.people.iter().enumerate() {
        if i > 0 {
            list = list.child(rune::el().w_full().h(1.0).fill(k.c.border_weak));
        }
        let id = person.id;
        let you = Some(id) == me;
        let name = if you { format!("{} (you)", person.name) } else { person.name.clone() };
        let role = match person.role {
            Role::Owner => "Owner",
            Role::Member => "Member",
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
            let asking = people.confirm_remove == Some(id);
            line = line.child(
                Button::new(if asking { "Remove them?" } else { "Remove" })
                    .variant(if asking { ButtonVariant::Danger } else { ButtonVariant::GhostMuted })
                    .help("Their link stops working.")
                    .on_press(move |s: &mut App| s.remove_person(id))
                    .build(k)
                    .key(format!("person-remove-{}", id.0)),
            );
        }
        list = list.child(line);
    }
    if people.people.is_empty() && people.error.is_none() {
        list = list.child(row().px(14.0).py(12.0).child(text("Nobody yet.").font(k.ty.small).color(k.c.text_muted)));
    }

    let mut part = col().w_full().gap(10.0).child(list);
    if manage {
        part = part.child(invite(app, k));
    }
    if let Some(error) = &people.error {
        part = part.child(form::error("people-error", error, k));
    }
    section("People", part, k)
}

/// A name to invite, and the last invite's link.
fn invite(app: &App, k: &Kit) -> El {
    let field = TextInput::new(&app.people.name)
        .placeholder("Their name, like Tamar")
        .width(None)
        .on_edit(|s: &mut App| &mut s.people.name)
        .on_submit(|s: &mut App, _| s.invite())
        .build(k)
        .key("invite-name");
    let mut body = card(k).child(
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(row().grow(1.0).shrink().child(field))
            .child(Button::new("Invite").icon(&icons::USER_PLUS).on_press(App::invite).build(k).key("invite")),
    );
    if let Some((name, link)) = &app.people.invited {
        let copied = app.copied.as_deref() == Some(INVITE_COPIED);
        body = body.child(
            col()
                .key("invited")
                .w_full()
                .gap(8.0)
                .child(
                    text(format!(
                        "{name}'s link. Send it privately: it's shown only now, and works until you remove them."
                    ))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap()
                    .w_full(),
                )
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
                                .child(text(link.clone()).font(k.ty.mono).color(k.c.text_base).truncate().shrink()),
                        )
                        .child(
                            Button::new(if copied { "Copied" } else { "Copy link" })
                                .icon(if copied { &icons::CHECK } else { &icons::COPY })
                                .variant(ButtonVariant::Neutral)
                                .on_press_tx(App::copy_invite)
                                .build(k)
                                .key("invite-copy"),
                        ),
                ),
        );
    }
    body
}
