//! Shared pieces of the agent and channel forms.

use rune::{El, ScrollSpec, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Field, Kit};

use super::{header_bar, separator};
use crate::app::App;

const FORM_WIDTH: f32 = 560.0;

/// A form page: a header with the title, then the fields, scrolling when tall.
pub fn page(key: &str, title: &str, fields: Vec<El>, k: &Kit) -> El {
    let mut form = col().key(format!("{key}-form")).w_full().max_w(FORM_WIDTH).gap(18.0);
    for field in fields {
        form = form.child(field);
    }
    col()
        .key(key.to_string())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(
            header_bar(&format!("{key}-header"))
                .child(text(title.to_string()).font(k.ty.ui_medium).color(k.c.text_base)),
        )
        .child(separator(k))
        .child(col().w_full().padding(24.0).child(form).scroll(ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0))
}

/// A labelled control with a line of help under it.
pub fn field(label: &str, help: &str, control: El, k: &Kit) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(Field::new().label(label).control(control).build(k))
        .child(text(help.to_string()).font(k.ty.small).color(k.c.text_muted).wrap().w_full())
}

/// A labelled group of controls (checkboxes). Unlike [`field`], no `Field` wraps it: a field
/// takes presses to focus its one control, which would swallow presses on the group's controls.
pub fn group(label: &str, help: &str, controls: El, k: &Kit) -> El {
    let group = col()
        .w_full()
        .gap(8.0)
        .child(text(label.to_string()).font(k.ty.ui_medium).color(k.c.text_base))
        .child(controls);
    if help.is_empty() {
        return group;
    }
    group.child(text(help.to_string()).font(k.ty.small).color(k.c.text_muted).wrap().w_full())
}

pub fn error(key: &str, message: &str, k: &Kit) -> El {
    text(message.to_string()).key(key.to_string()).font(k.ty.ui).color(k.c.danger.fg).wrap().w_full()
}

/// Deleting from a form takes two presses: the first asks.
pub struct Delete {
    /// What goes ("Delete Ada and all of its history?").
    pub question: String,
    pub label: &'static str,
    pub confirming: bool,
    pub press: fn(&mut App),
}

/// Save, Cancel (when there is somewhere to go back to) and Delete.
pub fn actions(key: &str, save: &str, on_save: fn(&mut App), can_cancel: bool, delete: Option<Delete>, k: &Kit) -> El {
    let mut bar = row().key(format!("{key}-actions")).w_full().gap(8.0).center_y().child(
        Button::new(save.to_string())
            .variant(ButtonVariant::Submit)
            .on_press(on_save)
            .build(k)
            .key(format!("{key}-save")),
    );
    if can_cancel {
        bar = bar.child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .on_press(App::close_editor)
                .build(k)
                .key(format!("{key}-cancel")),
        );
    }
    bar = bar.child(spacer());
    if let Some(delete) = delete {
        bar = if delete.confirming {
            bar.child(text(delete.question).font(k.ty.ui).color(k.c.danger.fg)).child(
                Button::new("Delete")
                    .variant(ButtonVariant::Danger)
                    .on_press(delete.press)
                    .build(k)
                    .key(format!("{key}-confirm-delete")),
            )
        } else {
            bar.child(
                Button::new(delete.label)
                    .variant(ButtonVariant::Ghost)
                    .on_press(delete.press)
                    .build(k)
                    .key(format!("{key}-delete")),
            )
        };
    }
    bar
}
