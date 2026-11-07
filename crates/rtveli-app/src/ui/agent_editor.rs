//! The agent form: create, edit or delete an agent.

use std::path::{Path, PathBuf};

use rtveli_core::Place;
use rtveli_core::model::ProviderKind;
use rune::{El, FileDialogOptions, col, row};
use rune_kit::{Button, ButtonVariant, Kit, SegmentedControl, TextArea, TextInput};

use super::form::{self, Delete};
use crate::app::{App, ProviderFields, Which, hint, short_label};

/// The providers an agent can fall back to: the ones that need no more than a model.
const FALLBACKS: [ProviderKind; 4] =
    [ProviderKind::ClaudeCode, ProviderKind::Codex, ProviderKind::Gemini, ProviderKind::Ollama];
/// How many of a provider's models are offered as suggestions.
const SUGGESTED_MODELS: usize = 8;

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

    let mut fields = vec![
        form::field("Name", "A short handle, like a username. Mention it with @ in channels.", name, k),
        form::field(
            "Instructions",
            "Sent at the start of every session. The first line is the agent's role.",
            instructions,
            k,
        ),
    ];
    fields.extend(provider_fields(app, Which::Main, k));
    fields.extend(fallback_fields(app, k));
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

fn fields_of(app: &App, which: Which) -> &ProviderFields {
    match which {
        Which::Main => &app.agent_editor.provider,
        Which::Fallback => &app.agent_editor.fallback,
    }
}

/// The provider picker and the fields its kind needs.
fn provider_fields(app: &App, which: Which, k: &Kit) -> Vec<El> {
    let fields = fields_of(app, which);
    let mut out = Vec::new();
    if which == Which::Main {
        let labels: Vec<&str> = ProviderKind::ALL.iter().map(|&kind| short_label(kind)).collect();
        let chosen = ProviderKind::ALL.iter().position(|&kind| kind == fields.kind);
        let picker = SegmentedControl::new(&labels, chosen)
            .label("Provider")
            .fit()
            .on_pick(|s: &mut App, i: usize, _| {
                if let Some(&kind) = ProviderKind::ALL.get(i) {
                    s.agent_editor.provider.kind = kind;
                }
            })
            .build(k)
            .key("agent-provider");
        out.push(form::field("Provider", hint(fields.kind), picker, k));
    }
    let prefix = match which {
        Which::Main => "agent",
        Which::Fallback => "fallback",
    };
    let input = |key: &str,
                 label: &str,
                 placeholder: &str,
                 edit: fn(&mut ProviderFields) -> &mut rune::TextEdit,
                 value: &rune::TextEdit| {
        TextInput::new(value)
            .placeholder(placeholder.to_string())
            .label(label.to_string())
            .width(None)
            .on_edit(move |s: &mut App| edit(s.provider_fields(which)))
            .build(k)
            .key(format!("{prefix}-{key}"))
    };
    match fields.kind {
        ProviderKind::Custom => {
            let command = input("command", "Command", "my-agent --acp", |f| &mut f.command, &fields.command);
            out.push(form::field(
                "Command",
                "The program and its arguments, as you would type them in a terminal.",
                command,
                k,
            ));
        }
        kind => {
            let (placeholder, help) = match kind {
                ProviderKind::Ollama => ("llama3.2", "A model you have pulled, as `ollama list` shows it."),
                ProviderKind::OpenAi => ("gpt-4.1-mini", "The model's id, as the API names it."),
                _ => ("The provider's default", "Leave empty for the provider's default."),
            };
            let model = input("model", "Model", placeholder, |f| &mut f.model, &fields.model);
            let mut column = col().w_full().gap(8.0).child(model);
            if let Some(suggestions) = suggestions(app, which, kind, prefix, k) {
                column = column.child(suggestions);
            }
            out.push(form::field("Model", help, column, k));
        }
    }
    if fields.kind == ProviderKind::OpenAi {
        let url = input("base-url", "API address", "https://api.openai.com/v1", |f| &mut f.base_url, &fields.base_url);
        out.push(form::field("API address", "Where the API lives, up to /v1.", url, k));
        let key =
            input("api-key-env", "API key variable", "OPENAI_API_KEY", |f| &mut f.api_key_env, &fields.api_key_env);
        out.push(form::field(
            "API key variable",
            "The environment variable that holds your key. Rtveli reads it there and never stores the key.",
            key,
            k,
        ));
    }
    out
}

/// The models the provider offered in its last session, as buttons that fill in the field.
fn suggestions(app: &App, which: Which, kind: ProviderKind, prefix: &str, k: &Kit) -> Option<El> {
    let models = app.core.models(kind);
    if models.is_empty() {
        return None;
    }
    let mut buttons = row().key(format!("{prefix}-models")).w_full().gap(6.0).wrap();
    for (i, model) in models.iter().take(SUGGESTED_MODELS).enumerate() {
        let id = model.id.clone();
        buttons = buttons.child(
            Button::new(model.name.clone())
                .variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut App| s.provider_fields(which).model = rune::TextEdit::new(id.as_str()))
                .build(k)
                .key(format!("{prefix}-model-{i}")),
        );
    }
    Some(buttons)
}

/// Where the agent carries on when its provider's plan hits a limit.
fn fallback_fields(app: &App, k: &Kit) -> Vec<El> {
    let editor = &app.agent_editor;
    let mut labels = vec!["None"];
    labels.extend(FALLBACKS.iter().map(|&kind| short_label(kind)));
    let chosen = if editor.has_fallback {
        FALLBACKS.iter().position(|&k| k == editor.fallback.kind).map(|i| i + 1)
    } else {
        Some(0)
    };
    let picker = SegmentedControl::new(&labels, chosen)
        .label("Fallback")
        .fit()
        .on_pick(|s: &mut App, i: usize, _| match i.checked_sub(1).and_then(|i| FALLBACKS.get(i)) {
            Some(&kind) => {
                s.agent_editor.has_fallback = true;
                s.agent_editor.fallback.kind = kind;
            }
            None => s.agent_editor.has_fallback = false,
        })
        .build(k)
        .key("agent-fallback");
    let help = "If the provider's plan hits its limit, the agent carries on here, where it stopped.";
    let mut out = vec![form::field("Fallback", help, picker, k)];
    if editor.has_fallback {
        out.extend(provider_fields(app, Which::Fallback, k));
    }
    out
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
    let field = row().w_full().gap(8.0).center_y().child(col().grow(1.0).shrink().child(folder));
    // The folder is on the machine the agent runs on; this computer's can only be browsed here.
    if app.core.place() == Place::Here { field.child(choose) } else { field }
}
