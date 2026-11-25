//! Shared pieces of the agent and channel forms.

use rtveli_i18n::tr;
use rune::{El, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Field, Kit};

use super::{header_bar, separator, style};
use crate::app::App;

const FORM_WIDTH: f32 = style::FORM;

/// A form page: a header with the title, then the fields, scrolling when tall.
pub fn page(key: &str, title: &str, fields: Vec<El>, k: &Kit) -> El {
    let mut form = col().key(format!("{key}-form")).w_full().max_w(FORM_WIDTH).gap(style::PAGE);
    for field in fields {
        form = form.child(field);
    }
    col()
        .key(key.to_string())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(header_bar(&format!("{key}-header")).child(style::header_title(tr(title), k)))
        .child(separator(k))
        .child(super::scrolling(format!("{key}-scroll"), col().w_full().padding(style::PAGE).child(form), k))
}

/// One choice among a few, as a pill: chosen, it's lit. Agents to assign, places to work.
pub fn chip(key: String, label: String, chosen: bool, face: Option<El>, press: Box<dyn Fn(&mut App)>, k: &Kit) -> El {
    style::toggle_chip(key, label, None, face, chosen, k).on_press(move |s: &mut App| press(s))
}

/// A checkbox with what it means under it, wrapping to the width it's given. rune_kit's own
/// description doesn't wrap, so a long one ran off the page.
pub fn described(checkbox: El, description: &str, k: &Kit) -> El {
    col()
        .w_full()
        .gap(2.0)
        .child(checkbox)
        .child(text(description.to_string()).font(k.ty.small).color(k.c.text_muted).wrap().w_full().pl(28.0))
}

/// A labelled control with a line of help under it.
pub fn field(label: &str, help: &str, control: El, k: &Kit) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(Field::new().label(tr(label)).control(control).build(k))
        .child(text(tr(help)).font(k.ty.small).color(k.c.text_muted).wrap().w_full())
}

/// A labelled group of controls (checkboxes). Unlike [`field`], no `Field` wraps it: a field
/// takes presses to focus its one control, which would swallow presses on the group's controls.
pub fn group(label: &str, help: &str, controls: El, k: &Kit) -> El {
    let group =
        col().w_full().gap(8.0).child(text(tr(label)).font(k.ty.ui_medium).color(k.c.text_base)).child(controls);
    if help.is_empty() {
        return group;
    }
    group.child(text(tr(help)).font(k.ty.small).color(k.c.text_muted).wrap().w_full())
}

pub fn error(key: &str, message: &str, k: &Kit) -> El {
    text(message.to_string()).key(key.to_string()).font(k.ty.ui).color(k.c.danger.fg).wrap().w_full()
}

/// A list row's remove button: `label`, then a red "Sure? Press again" until the second press.
/// `label` and `help` are translated here: pass `mark("…")` literals (`help` may be empty).
pub fn remove_button(
    label: &'static str,
    key: String,
    asking: bool,
    help: &str,
    press: impl Fn(&mut App) + 'static,
    k: &Kit,
) -> El {
    let mut button = Button::new(if asking { tr("Sure? Press again") } else { tr(label) })
        .variant(if asking { ButtonVariant::Danger } else { ButtonVariant::GhostMuted })
        .on_press(press);
    if !help.is_empty() {
        button = button.help(tr(help));
    }
    button.build(k).key(key)
}

/// Deleting from a form takes two presses: the first asks.
pub struct Delete {
    /// What goes ("Delete Ada and all of its history?"), translated.
    pub question: String,
    /// The first press's button, translated here: pass a `mark("…")` literal.
    pub label: &'static str,
    pub confirming: bool,
    pub press: fn(&mut App),
}

/// Delete at the left (two presses: the first asks), then Cancel (when there is somewhere to go
/// back to) and Save at the right, as every form's footer has them. `save` is translated here:
/// pass a `mark("…")` literal.
pub fn actions(key: &str, save: &str, on_save: fn(&mut App), can_cancel: bool, delete: Option<Delete>, k: &Kit) -> El {
    let mut bar = row().key(format!("{key}-actions")).w_full().gap(style::S).center_y();
    if let Some(delete) = delete {
        bar = if delete.confirming {
            bar.child(text(delete.question).font(k.ty.ui).color(k.c.danger.fg).wrap().shrink()).child(
                Button::new(tr("Delete"))
                    .variant(ButtonVariant::Danger)
                    .on_press(delete.press)
                    .build(k)
                    .key(format!("{key}-confirm-delete")),
            )
        } else {
            bar.child(
                Button::new(tr(delete.label))
                    .variant(ButtonVariant::GhostMuted)
                    .icon(&super::icons::TRASH_2)
                    .on_press(delete.press)
                    .build(k)
                    .key(format!("{key}-delete")),
            )
        };
    }
    bar = bar.child(spacer());
    if can_cancel {
        bar = bar.child(
            Button::new(tr("Cancel"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(App::close_editor)
                .build(k)
                .key(format!("{key}-cancel")),
        );
    }
    bar.child(
        Button::new(tr(save)).variant(ButtonVariant::Submit).on_press(on_save).build(k).key(format!("{key}-save")),
    )
}
