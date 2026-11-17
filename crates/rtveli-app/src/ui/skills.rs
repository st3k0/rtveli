//! Skills in Settings: each `/name` with what it's for, and a form to write one.

use rtveli_i18n::{mark, tr};
use rune::{El, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit, TextArea, TextInput};

use super::form;
use crate::app::{App, Confirm};

pub fn view(app: &App, k: &Kit) -> El {
    let manage = app.core.place().can_manage();
    let mut body = col().key("skills").w_full().gap(0.0).child(
        text(tr("Start a message with /name and the agents it goes to follow the skill's instructions, with the rest of the message as what it's for."))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .w_full()
            .pb(6.0),
    );
    for skill in app.core.skills() {
        let id = skill.id;
        let mut line = row()
            .key(format!("skill-{}", id.0))
            .w_full()
            .py(super::style::S)
            .gap(10.0)
            .center_y()
            .child(text(format!("/{}", skill.spec.name)).font(k.ty.mono).color(k.c.text_base))
            .child(
                text(skill.spec.description.clone())
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .truncate()
                    .grow(1.0)
                    .shrink(),
            );
        if manage {
            line = line
                .child(
                    Button::new(tr("Edit"))
                        .variant(ButtonVariant::GhostMuted)
                        .on_press(move |s: &mut App| s.edit_skill(id))
                        .build(k)
                        .key(format!("skill-edit-{}", id.0)),
                )
                .child(form::remove_button(
                    mark("Delete"),
                    format!("skill-delete-{}", id.0),
                    app.confirming == Some(Confirm::Skill(id)),
                    "",
                    move |s: &mut App| s.delete_skill(id),
                    k,
                ));
        }
        body = body.child(super::separator(k)).child(line);
    }
    if !manage {
        return body;
    }
    let editor = &app.skill_form;
    if !editor.open {
        return body.child(
            row()
                .pt(super::style::S)
                .child(Button::new(tr("New skill")).on_press(App::new_skill).build(k).key("skill-new")),
        );
    }
    let name = TextInput::new(&editor.name)
        .placeholder("fix-tests")
        .width(None)
        .on_edit(|s: &mut App| &mut s.skill_form.name)
        .build(k)
        .key("skill-name");
    let description = TextInput::new(&editor.description)
        .placeholder(tr("Make the failing tests pass"))
        .width(None)
        .on_edit(|s: &mut App| &mut s.skill_form.description)
        .build(k)
        .key("skill-description");
    let instructions = TextArea::new(&editor.text)
        .placeholder(tr("Run the tests, find out why the failing ones fail, and fix the code…"))
        .rows(5)
        .width(None)
        .on_edit(|s: &mut App| &mut s.skill_form.text)
        .build(k)
        .key("skill-text");
    let mut form_el = col()
        .key("skill-form")
        .w_full()
        .pt(10.0)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(row().w(180.0).child(name))
                .child(row().grow(1.0).shrink().child(description)),
        )
        .child(instructions);
    if let Some(error) = &editor.error {
        form_el = form_el.child(form::error("skill-error", error, k));
    }
    form_el = form_el.child(
        row()
            .w_full()
            .gap(8.0)
            .child(spacer())
            .child(
                Button::new(tr("Cancel"))
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(App::cancel_skill)
                    .build(k)
                    .key("skill-cancel"),
            )
            .child(
                Button::new(tr("Save skill"))
                    .variant(ButtonVariant::Submit)
                    .on_press(App::save_skill)
                    .build(k)
                    .key("skill-save"),
            ),
    );
    body.child(form_el)
}
