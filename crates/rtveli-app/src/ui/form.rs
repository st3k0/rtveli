//! Shared pieces of the agent and channel forms.

use rtveli_i18n::tr;
use rune::{El, TextEdit, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Field, IconButton, IconButtonVariant, Kit, TextInput};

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

/// One segment of [`segments`]: its key, its words, and what pressing it does.
pub type Segment = (&'static str, String, Box<dyn Fn(&mut App)>);

/// A choice of a few, side by side, as the kit's segmented control draws it (equal segments, each
/// as wide as the widest needs, a raised one for the choice), but with a key of its own for each
/// segment: the kit's are `segment0`, `segment1`, which other clients and tests can't share.
/// `off` dims it and takes the presses away.
pub fn segments(key: &str, label: String, items: Vec<Segment>, chosen: usize, off: bool, k: &Kit) -> El {
    let c = &k.c;
    let n = items.len().max(1);
    let font = rune::TextStyle { line_height: 13.0, ..k.ty.ui };
    let mut root = row()
        .key(key.to_string())
        .role("radiogroup")
        .label(label)
        .focus_group()
        .h(28.0)
        .center_y()
        .radius(6.0)
        .fill(c.layer_01)
        .box_shadow(rune::Shadow { spread: 0.5, color: c.border_base, ..Default::default() })
        .equal_columns(n);
    // The raised one shares the chosen segment's cell and slides between cells.
    root = root.child(
        rune::el()
            .key("indicator")
            .h(28.0)
            .radius(6.0)
            .fill(c.bg_base)
            .box_shadow(rune::Shadow { spread: 0.5, color: c.border_strong, ..Default::default() })
            .token_motion(k.motion.control)
            .grid_cell(chosen)
            .a11y_hidden(),
    );
    for (i, (seg_key, words, press)) in items.into_iter().enumerate() {
        let on = i == chosen;
        let mut words_el = text(words.clone()).font(font).color(c.text_muted).truncate().a11y_hidden();
        words_el = if on { words_el.color(c.text_base) } else { words_el.group_color(c.text_base) };
        let mut seg = row()
            .key(seg_key.to_string())
            .role("radio")
            .label(words)
            .checked(on)
            .focusable(!off)
            .focus_selected(on)
            .focus_ring(2.0, 1.0, c.border_focus)
            .disabled(off)
            .position_in_set(i + 1, n)
            .grid_cell(i)
            .h(28.0)
            .px(12.0)
            .center()
            .radius(6.0)
            .child(words_el);
        if !off {
            if !on {
                seg = k.interactive(seg);
            }
            seg = seg.on_press(move |s: &mut App| press(s));
        }
        root = root.child(seg);
    }
    if off { root.dim(0.45) } else { root }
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

/// What a secret's value field shows: its key, the draft, whether the value shows as typed, and
/// what it says while empty.
pub struct SecretInput<'a> {
    pub key: &'a str,
    pub draft: &'a TextEdit,
    pub revealed: bool,
    pub placeholder: String,
}

/// The one field a secret's value is typed in, wherever one is: masked until Show is pressed
/// (`{key}-show`, right after it in Tab order), in mono, never copied or undone. `draft` is a
/// secure [`TextEdit`](rune::TextEdit) the app clears once it's saved or put away; a value saved
/// is never put back in one. Return presses `on_submit`, which saves only when it may.
pub fn secret_value(
    SecretInput { key, draft, revealed, placeholder }: SecretInput<'_>,
    on_edit: impl for<'a> Fn(&'a mut App) -> &'a mut TextEdit + 'static,
    on_toggle: impl Fn(&mut App) + 'static,
    on_submit: impl Fn(&mut App) + 'static,
    k: &Kit,
) -> El {
    let (glyph, words) = if revealed { (&super::icons::EYE_OFF, tr("Hide")) } else { (&super::icons::EYE, tr("Show")) };
    let show = IconButton::new(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Large)
        .label(words.clone())
        .help(words)
        .on_press(on_toggle)
        .build(k)
        .key(format!("{key}-show"));
    TextInput::new(draft)
        .secure()
        .revealed(revealed)
        .text_style(k.ty.mono)
        .placeholder(placeholder)
        .width(None)
        .trailing(show)
        .on_edit(on_edit)
        .on_submit(move |s: &mut App, _| on_submit(s))
        .build(k)
        .key(key.to_string())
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
