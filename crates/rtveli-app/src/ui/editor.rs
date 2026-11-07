//! The agent form: create, edit or delete an agent.

use rune::{El, FileDialogOptions, ScrollSpec, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Field, Kit, SegmentedControl, TextArea, TextInput};

use super::{header_bar, separator};
use crate::app::{App, ProviderChoice};

const FORM_WIDTH: f32 = 560.0;

pub fn view(app: &App, k: &Kit) -> El {
    let editor = &app.editor;
    let editing = editor.agent.and_then(|id| app.core.agent(id));
    let title = match editing {
        Some(agent) => format!("Edit {}", agent.name()),
        None if app.core.agents().is_empty() => "Create your first agent".to_string(),
        None => "New agent".to_string(),
    };

    let name = TextInput::new(&editor.name)
        .placeholder("Ada")
        .label("Name")
        .width(None)
        .on_edit(|s: &mut App| &mut s.editor.name)
        .on_change(|s: &mut App, _| s.editor.name_changed())
        .build(k)
        .key("editor-name");
    let instructions = TextArea::new(&editor.instructions)
        .placeholder(
            "What this agent does and how. For example: You fix failing tests. Explain the cause before changing code.",
        )
        .label("Instructions")
        .width(None)
        .rows(5)
        .on_edit(|s: &mut App| &mut s.editor.instructions)
        .build(k)
        .key("editor-instructions");
    let labels: Vec<&str> = ProviderChoice::ALL.iter().map(|p| p.label()).collect();
    let chosen = ProviderChoice::ALL.iter().position(|p| *p == editor.provider);
    let provider = SegmentedControl::new(&labels, chosen)
        .label("Provider")
        .fit()
        .on_pick(|s: &mut App, i: usize, _| {
            if let Some(&choice) = ProviderChoice::ALL.get(i) {
                s.editor.provider = choice;
            }
        })
        .build(k)
        .key("editor-provider");
    let folder = TextInput::new(&editor.folder)
        .label("Folder")
        .width(None)
        .on_edit(|s: &mut App| &mut s.editor.folder)
        .on_change(|s: &mut App, _| s.editor.folder_edited = true)
        .build(k)
        .key("editor-folder");
    let choose = Button::new("Choose…")
        .on_press_tx(|s: &mut App, tx| {
            let options =
                FileDialogOptions { title: "Choose the agent's folder".into(), ..FileDialogOptions::default() };
            let start = std::path::PathBuf::from(s.editor.folder.text.trim());
            let options = FileDialogOptions { directory: start.parent().map(std::path::Path::to_path_buf), ..options };
            tx.open_folder(options, |s: &mut App, result, _| {
                if let Ok(Some(folder)) = result {
                    s.set_folder(folder);
                }
            });
        })
        .build(k)
        .key("editor-choose-folder");

    let mut form = col()
        .key("editor-form")
        .w_full()
        .max_w(FORM_WIDTH)
        .gap(18.0)
        .child(field("Name", "A short handle, like a username.", name, k))
        .child(field("Instructions", "Sent at the start of every session.", instructions, k))
        .child(field("Provider", editor.provider.hint(), provider, k));
    if editor.provider == ProviderChoice::Custom {
        let command = TextInput::new(&editor.command)
            .placeholder("my-agent --acp")
            .label("Command")
            .width(None)
            .on_edit(|s: &mut App| &mut s.editor.command)
            .build(k)
            .key("editor-command");
        form = form.child(field(
            "Command",
            "The program and its arguments, as you would type them in a terminal.",
            command,
            k,
        ));
    }
    let folder_row = row().w_full().gap(8.0).center_y().child(col().grow(1.0).shrink().child(folder)).child(choose);
    form = form.child(field("Folder", "The agent reads and changes files here. Created if missing.", folder_row, k));
    if let Some(error) = &editor.error {
        form = form.child(text(error.clone()).key("editor-error").font(k.ty.ui).color(k.c.danger.fg).wrap().w_full());
    }
    form = form.child(actions(app, k));

    col()
        .key("editor")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(header_bar("editor-header").child(text(title).font(k.ty.ui_medium).color(k.c.text_base)))
        .child(separator(k))
        .child(col().w_full().padding(24.0).child(form).scroll(ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0))
}

fn field(label: &str, help: &str, control: El, k: &Kit) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(Field::new().label(label).control(control).build(k))
        .child(text(help.to_string()).font(k.ty.small).color(k.c.text_muted).wrap().w_full())
}

fn actions(app: &App, k: &Kit) -> El {
    let editor = &app.editor;
    let save_label = if editor.agent.is_some() { "Save" } else { "Create agent" };
    let mut bar = row().key("editor-actions").w_full().gap(8.0).center_y().child(
        Button::new(save_label).variant(ButtonVariant::Submit).on_press(App::save_agent).build(k).key("editor-save"),
    );
    if app.selected.is_some() {
        bar = bar.child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .on_press(App::close_editor)
                .build(k)
                .key("editor-cancel"),
        );
    }
    bar = bar.child(spacer());
    if let Some(agent) = editor.agent.and_then(|id| app.core.agent(id)) {
        if editor.confirm_delete {
            bar = bar
                .child(
                    text(format!("Delete {} and all of its history?", agent.name())).font(k.ty.ui).color(k.c.danger.fg),
                )
                .child(
                    Button::new("Delete")
                        .variant(ButtonVariant::Danger)
                        .on_press(App::delete_agent)
                        .build(k)
                        .key("editor-confirm-delete"),
                );
        } else {
            bar = bar.child(
                Button::new("Delete agent")
                    .variant(ButtonVariant::Ghost)
                    .on_press(App::delete_agent)
                    .build(k)
                    .key("editor-delete"),
            );
        }
    }
    bar
}
