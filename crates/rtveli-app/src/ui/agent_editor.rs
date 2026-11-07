//! The agent form: create, edit or delete an agent.

use std::path::{Path, PathBuf};

use rune::{El, FileDialogOptions, col, row};
use rune_kit::{Button, Kit, SegmentedControl, TextArea, TextInput};

use super::form::{self, Delete};
use crate::app::{App, ProviderChoice};

pub fn view(app: &App, k: &Kit) -> El {
    let editor = &app.agent_editor;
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
        .on_edit(|s: &mut App| &mut s.agent_editor.name)
        .on_change(|s: &mut App, _| s.agent_editor.name_changed())
        .build(k)
        .key("agent-name");
    let instructions = TextArea::new(&editor.instructions)
        .placeholder(
            "What this agent does and how. For example: You fix failing tests. Explain the cause before changing code.",
        )
        .label("Instructions")
        .width(None)
        .rows(5)
        .on_edit(|s: &mut App| &mut s.agent_editor.instructions)
        .build(k)
        .key("agent-instructions");
    let labels: Vec<&str> = ProviderChoice::ALL.iter().map(|p| p.label()).collect();
    let chosen = ProviderChoice::ALL.iter().position(|p| *p == editor.provider);
    let provider = SegmentedControl::new(&labels, chosen)
        .label("Provider")
        .fit()
        .on_pick(|s: &mut App, i: usize, _| {
            if let Some(&choice) = ProviderChoice::ALL.get(i) {
                s.agent_editor.provider = choice;
            }
        })
        .build(k)
        .key("agent-provider");

    let mut fields = vec![
        form::field("Name", "A short handle, like a username. Mention it with @ in channels.", name, k),
        form::field(
            "Instructions",
            "Sent at the start of every session. The first line is the agent's role.",
            instructions,
            k,
        ),
        form::field("Provider", editor.provider.hint(), provider, k),
    ];
    match editor.provider {
        ProviderChoice::Custom => {
            let command = TextInput::new(&editor.command)
                .placeholder("my-agent --acp")
                .label("Command")
                .width(None)
                .on_edit(|s: &mut App| &mut s.agent_editor.command)
                .build(k)
                .key("agent-command");
            fields.push(form::field(
                "Command",
                "The program and its arguments, as you would type them in a terminal.",
                command,
                k,
            ));
        }
        ProviderChoice::Ollama => {
            let model = TextInput::new(&editor.model)
                .placeholder("llama3.2")
                .label("Model")
                .width(None)
                .on_edit(|s: &mut App| &mut s.agent_editor.model)
                .build(k)
                .key("agent-model");
            fields.push(form::field("Model", "A model you have pulled, as `ollama list` shows it.", model, k));
        }
        ProviderChoice::ClaudeCode | ProviderChoice::Codex => {}
    }
    fields.push(form::field(
        "Folder",
        "The agent reads and changes files here. Created if missing.",
        folder_picker(app, k),
        k,
    ));
    if let Some(error) = &editor.error {
        fields.push(form::error("agent-error", error, k));
    }
    let delete = editing.map(|agent| Delete {
        question: format!("Delete {} and its direct messages?", agent.name()),
        label: "Delete agent",
        confirming: editor.confirm_delete,
        press: App::delete_agent,
    });
    let save = if editing.is_some() { "Save" } else { "Create agent" };
    fields.push(form::actions("agent", save, App::save_agent, !app.core.agents().is_empty(), delete, k));
    form::page("agent-editor", &title, fields, k)
}

fn folder_picker(app: &App, k: &Kit) -> El {
    let folder = TextInput::new(&app.agent_editor.folder)
        .label("Folder")
        .width(None)
        .on_edit(|s: &mut App| &mut s.agent_editor.folder)
        .on_change(|s: &mut App, _| s.agent_editor.folder_edited = true)
        .build(k)
        .key("agent-folder");
    let choose = Button::new("Choose…")
        .on_press_tx(|s: &mut App, tx| {
            let start = PathBuf::from(s.agent_editor.folder.text.trim());
            let options = FileDialogOptions {
                title: "Choose the agent's folder".into(),
                directory: start.parent().map(Path::to_path_buf),
                ..FileDialogOptions::default()
            };
            tx.open_folder(options, |s: &mut App, result, _| {
                if let Ok(Some(folder)) = result {
                    s.set_folder(folder);
                }
            });
        })
        .build(k)
        .key("agent-choose-folder");
    row().w_full().gap(8.0).center_y().child(col().grow(1.0).shrink().child(folder)).child(choose)
}
