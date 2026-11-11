//! Settings → Workspace → Phones, on this computer's workspace: a switch that lets Rtveli for
//! iPhone and iPad connect, where they reach this computer, the phones paired, and a form that
//! pairs another. A new phone's link shows once, as a QR code to scan and as text to copy.

use rtveli_i18n::{mark, tr, trf};
use rune::{El, col, el, row, text};
use rune_kit::{Button, Kit, Switch, TextInput};

use super::people::{divided, shown_once};
use super::{card, section};
use crate::app::{App, PHONE_COPIED, Paired, Secret};
use crate::ui::{avatar, form, icons};

/// The QR code's side on screen, in points.
const CODE_SIZE: f32 = 176.0;

pub fn view(app: &App, k: &Kit) -> El {
    let phones = &app.phones;
    let on = app.prefs.phones.on;
    let switch = Switch::new(on)
        .on_toggle(move |s: &mut App| s.set_phones(!on))
        .build(k)
        .key("phones-switch")
        .label(tr("Let phones connect"));
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(text(tr("Let phones connect")).font(k.ty.ui_medium).color(k.c.text_base))
        .child(
            text(tr("Rtveli for iPhone and iPad opens this workspace while this computer is awake and on the same \
                 network. Nothing is encrypted on the way, and a paired phone can talk to your agents, which run \
                 commands on this computer. Switch it on only on a network you trust."))
            .key("phones-warning")
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
        );
    let mut body = card(k).key("phones").child(row().w_full().gap(16.0).center_y().child(words).child(switch));
    if let Some(error) = &phones.error {
        body = body.child(form::error("phones-error", error, k));
    }
    let Some(address) = &phones.address else { return section(mark("Phones"), body, k) };

    let reach = if phones.alone {
        tr("This computer is on no network now, so only it can open a phone's link.")
    } else {
        trf("Phones on this network reach this computer at {address}.", &[("address", address)])
    };
    body = body.child(text(reach).key("phones-address").font(k.ty.small).color(k.c.text_muted).wrap().w_full());

    let mut list = col().key("phones-list").w_full().radius(10.0).border(1.0, k.c.border_weak);
    for (i, person) in phones.people.iter().enumerate() {
        let id = person.id;
        let line = row()
            .key(format!("phone-{}", id.0))
            .w_full()
            .px(12.0)
            .py(8.0)
            .gap(12.0)
            .center_y()
            .child(avatar::person(id, &person.name, 28.0, k))
            .child(text(person.name.clone()).font(k.ty.ui_medium).color(k.c.text_base).truncate().grow(1.0).shrink())
            .child(form::remove_button(
                mark("Remove"),
                format!("phone-remove-{}", id.0),
                phones.confirm_remove == Some(id),
                mark("Its link stops working."),
                move |s: &mut App| s.unpair_phone(id),
                k,
            ));
        list = list.child(divided(i, line, k));
    }
    if phones.people.is_empty() {
        list = list.child(
            row().px(12.0).py(10.0).child(text(tr("No phone is paired yet.")).font(k.ty.small).color(k.c.text_muted)),
        );
    }
    body = body.child(list);

    let field = TextInput::new(&phones.name)
        .placeholder(tr("The phone's name, like Mirian's iPhone"))
        .width(None)
        .on_edit(|s: &mut App| &mut s.phones.name)
        .on_submit(|s: &mut App, _| s.pair_phone())
        .build(k)
        .key("phone-name");
    body = body.child(row().w_full().gap(8.0).center_y().child(row().grow(1.0).shrink().child(field)).child(
        Button::new(tr("Pair a phone")).icon(&icons::SMARTPHONE).on_press(App::pair_phone).build(k).key("phone-pair"),
    ));
    if let Some(paired) = &phones.paired {
        body = body.child(just_paired(app, paired, k));
    }
    section(mark("Phones"), body, k)
}

/// The phone paired just now: its QR code, and beside it its link in one line with Copy.
fn just_paired(app: &App, paired: &Paired, k: &Kit) -> El {
    let note = trf(
        "Scan this code with {name}, or send it the link privately. Both are shown only now; the link works until \
         you remove the phone.",
        &[("name", &paired.name)],
    );
    let secret = Secret { name: paired.name.clone(), address: paired.link.clone() };
    let link =
        shown_once("phone-link", &note, &secret, app.copied.as_deref() == Some(PHONE_COPIED), App::copy_phone_link, k);
    let Some(code) = &paired.code else { return link };
    // Black on white whatever the theme, with the white border a camera looks for.
    let picture = el()
        .key("phone-code")
        .role("image")
        .label(tr("The link as a QR code"))
        .size(CODE_SIZE, CODE_SIZE)
        .radius(8.0)
        .fill(rune::Color::WHITE)
        .border(1.0, k.c.border_weak)
        .pixels(code);
    row().w_full().gap(16.0).center_y().child(picture).child(col().grow(1.0).shrink().min_w(0.0).child(link))
}
