//! The agent page: the agent as it will look (shape and colour), its name, what it helps with,
//! its model and effort (in a picker), what it may do without asking (and on a server, who may
//! ask it), and, under More options, its folder and fallback. A new agent's page offers
//! suggestions to start from.

use std::path::{Path, PathBuf};

use rtveli_core::Place;
use rtveli_core::model::{Access, AgentSpec, AskedBy, ProviderKind, SecretScope, Shape, Swatch};
use rtveli_i18n::{mark, tr, trf, trn};
use rune::{El, FileDialogOptions, col, icon, row, spacer, text};
use rune_kit::glyphs::CHEVRON_DOWN;
use rune_kit::{Button, ButtonVariant, Checkbox, Kit, Menu, MenuItem, Placement, RadioItem, TextArea, TextInput};

use super::{avatar, form, header_bar, icons, logos, model_picker, separator, style};
use crate::app::{App, KeySource, Which};

/// The form's width.
const WIDTH: f32 = style::FORM;

pub fn view(app: &App, k: &Kit) -> El {
    let editor = &app.agent_editor;
    let editing = editor.agent.and_then(|id| app.core.agent(id));
    let title = match editing {
        Some(agent) => trf("Edit {name}", &[("name", agent.name())]),
        None if app.core.agents().is_empty() => tr("Create your first agent"),
        None => tr("New agent"),
    };
    let header = header_bar("agent-editor-header")
        .child(avatar::look(editor.look, style::FACE_CHIP))
        .child(style::header_title(title, k));

    // How it looks, in one card: the face as it will be, beside its colours and shapes.
    let look = style::card(k).padding(style::L).child(
        row()
            .w_full()
            .gap(style::XL)
            .center_y()
            .child(avatar::look(editor.look, 72.0).key("agent-avatar"))
            .child(col().grow(1.0).shrink().min_w(0.0).gap(style::M).child(colors(app, k)).child(shapes(app, k))),
    );
    let mut form = col().key("agent-form").w_full().max_w(WIDTH).gap(style::PAGE).child(look).child(fields(app, k));
    if let Some(error) = &editor.error {
        form = form.child(form::error("agent-error", error, k));
    }

    let mut body = col().w_full().padding(style::PAGE).gap(style::XXL).items_center();
    if editing.is_none() && app.first_run() {
        body = body.child(super::first_run::checklist(app, k, WIDTH));
    }
    body = body.child(form);
    if let Some(agent) = editing {
        body = body.child(
            col()
                .key("agent-rules")
                .w_full()
                .max_w(WIDTH)
                .gap(style::PAGE)
                .child(style::section(
                    "agent-memory-part".into(),
                    tr("What it remembers"),
                    None,
                    style::card(k).padding(style::L).child(super::memory::view(app, Some(agent.id), k)),
                    k,
                ))
                .child(style::section(
                    "agent-rules-part".into(),
                    tr("Permission rules"),
                    None,
                    style::card(k).padding(style::L).child(super::rules::list(app, Some(agent.id), k)),
                    k,
                )),
        );
    }
    if editing.is_none() {
        body = body.child(suggestions(k));
    }
    // The footer stays in view under the page, so Save is never scrolled away or cut off.
    col()
        .key("agent-editor")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(header)
        .child(separator(k))
        .child(super::scrolling("agent-editor-scroll", body, k))
        .child(separator(k))
        .child(actions(app, editing.map(|a| a.name()), k))
}

/// The agent's colour: a bright row and a deep one.
fn colors(app: &App, k: &Kit) -> El {
    let chosen = app.agent_editor.look.color;
    let mut rows = col().key("agent-colors").gap(6.0);
    for line in Swatch::ALL.chunks(9) {
        let mut out = row().gap(6.0);
        for &swatch in line {
            let i = Swatch::ALL.iter().position(|&s| s == swatch).unwrap_or(0);
            let dot = rune::el().size(20.0, 20.0).radius(10.0).fill(avatar::swatch_color(swatch));
            let ring = row()
                .key(format!("color-{i}"))
                .role("button")
                .label(swatch_name(swatch))
                .focusable(true)
                .size(28.0, 28.0)
                .radius(14.0)
                .center()
                .border(2.0, if swatch == chosen { k.c.border_focus } else { rune::Color::TRANSPARENT })
                .child(dot)
                .on_press(move |s: &mut App| s.set_color(swatch));
            out = out.child(ring);
        }
        rows = rows.child(out);
    }
    rows
}

/// The agent's shape, each drawn in the chosen colour.
fn shapes(app: &App, k: &Kit) -> El {
    let look = app.agent_editor.look;
    let mut out = row().key("agent-shapes").gap(4.0).flex_wrap();
    for (i, &shape) in Shape::ALL.iter().enumerate() {
        let chosen = shape == look.shape;
        let tile = row()
            .key(format!("shape-{i}"))
            .role("button")
            .label(shape_name(shape))
            .focusable(true)
            .size(34.0, 34.0)
            .radius(style::R_ROW)
            .center()
            .border(2.0, if chosen { k.c.border_focus } else { rune::Color::TRANSPARENT })
            .child(avatar::look(rtveli_core::model::Look { shape, color: look.color }, 22.0))
            .on_press(move |s: &mut App| s.set_shape(shape));
        out = out.child(if chosen { tile.fill(style::selected(k)) } else { k.interactive(tile) });
    }
    out
}

fn fields(app: &App, k: &Kit) -> El {
    let editor = &app.agent_editor;
    let name = TextInput::new(&editor.name)
        .placeholder("Ada")
        .width(None)
        .on_edit(|s: &mut App| &mut s.agent_editor.name)
        .on_change(|s: &mut App, _| s.agent_editor.name_changed())
        .build(k)
        .key("agent-name");
    let instructions = TextArea::new(&editor.instructions)
        .placeholder(tr("Fix failing tests, review changes, keep the docs current… The first line is its role."))
        .width(None)
        .rows(3)
        .on_edit(|s: &mut App| &mut s.agent_editor.instructions)
        .build(k)
        .key("agent-instructions");
    let mut out = col()
        .w_full()
        .gap(style::XL)
        .child(labelled(mark("Name"), mark("A short handle; mention it with @ in channels."), name, k))
        .child(labelled(mark("What should this agent help with?"), "", instructions, k))
        .child(model_button(app, Which::Main, k));
    out = out.children(provider_extras(app, Which::Main, k));
    out.child(access(app, k)).child(more(app, k))
}

/// A control with its label over it and a line of help under it; both are translated here, so
/// they're passed as `mark("…")`.
fn labelled(label: &str, help: &str, control: El, k: &Kit) -> El {
    let mut out =
        col().w_full().gap(6.0).child(text(tr(label)).font(k.ty.ui_medium).color(k.c.text_base)).child(control);
    if !help.is_empty() {
        out = out.child(text(tr(help)).font(k.ty.small).color(k.c.text_muted).wrap().w_full());
    }
    out
}

/// What it may do: how much it does without asking (Ask first, Workspace only, Full access), and,
/// on a server you own, who may ask it. A chat-only model has no tools to ask about.
fn access(app: &App, k: &Kit) -> El {
    let editor = &app.agent_editor;
    let chat_only = !editor.provider.provider().has_tools();
    let chosen = Access::ALL.iter().position(|&a| a == editor.access).unwrap_or(0);
    let items: Vec<form::Segment> = [
        ("agent-access-ask", tr("Ask first"), Access::AskFirst),
        ("agent-access-workspace", tr("Workspace only"), Access::WorkspaceOnly),
        ("agent-access-full", tr("Full access"), Access::FullAccess),
    ]
    .into_iter()
    .map(|(key, words, access)| -> form::Segment {
        (key, words, Box::new(move |s: &mut App| s.set_agent_access(access)))
    })
    .collect();
    let control = form::segments("agent-access", tr("What it may do"), items, chosen, chat_only, k);
    let kind = editor.provider.kind;
    let provider = tr(crate::app::short_label(kind));
    let (line, color) = if chat_only {
        (tr("Chat-only models don't use tools."), k.c.text_muted)
    } else {
        // What each choice does, as true for this provider: one that already edits and runs
        // sandboxed commands in its folder by itself gets nothing more from Workspace only.
        match editor.access {
            Access::AskFirst if sandboxed(kind) => (
                trf(
                    "{provider} edits in its folder and runs sandboxed commands without asking; it asks before \
                     anything outside it.",
                    &[("provider", &provider)],
                ),
                k.c.text_muted,
            ),
            Access::AskFirst => (
                tr("It asks you before changing files or running commands, unless a permission rule says yes."),
                k.c.text_muted,
            ),
            Access::WorkspaceOnly if sandboxed(kind) => (
                trf(
                    "{provider} edits in its folder and runs sandboxed commands without asking; it asks before \
                     anything outside it (the same as Ask first for {provider}).",
                    &[("provider", &provider)],
                ),
                k.c.text_muted,
            ),
            Access::WorkspaceOnly => (
                tr("It reads and changes files in its folder without asking, except its settings and git files. \
                    Commands, the network and other folders still ask."),
                k.c.text_muted,
            ),
            Access::FullAccess => (
                tr("It does what it decides without asking: any command, any file. Deny rules still refuse."),
                k.c.warning.fg,
            ),
        }
    };
    let mut out = col()
        .key("agent-access-section")
        .w_full()
        .gap(6.0)
        .child(text(tr("What it may do")).font(k.ty.ui_medium).color(k.c.text_base))
        .child(row().w_full().child(control))
        .child(text(line).key("agent-access-line").font(k.ty.small).color(color).wrap().w_full());
    if !chat_only {
        out = out.child(
            text(tr("Planning and questions on the side stay read-only."))
                .key("agent-access-note")
                .font(k.ty.small)
                .color(k.c.text_faint)
                .wrap()
                .w_full(),
        );
    }
    // On this computer everyone is its owner, so there's no one to keep out.
    let owned_server = matches!(app.core.place(), Place::Server { .. }) && app.core.place().can_manage();
    if !owned_server {
        return out;
    }
    let chosen = usize::from(editor.asked_by == AskedBy::Owners);
    let items: Vec<form::Segment> = vec![
        (
            "agent-asked-by-everyone",
            tr("Everyone here"),
            Box::new(|s: &mut App| s.set_agent_asked_by(AskedBy::Everyone)),
        ),
        ("agent-asked-by-owners", tr("Owners only"), Box::new(|s: &mut App| s.set_agent_asked_by(AskedBy::Owners))),
    ];
    let asked_by = col()
        .key("agent-asked-by-section")
        .w_full()
        .gap(6.0)
        .child(text(tr("Who may ask it")).font(k.ty.ui_medium).color(k.c.text_base))
        .child(row().w_full().child(form::segments("agent-asked-by", tr("Who may ask it"), items, chosen, false, k)))
        .child(
            text(tr("Owners only: members can read its chats but not ask it anything, start its threads or run \
                     workflows with it. Do this for agents that hold secrets."))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
        );
    col().w_full().gap(style::XL).child(out).child(asked_by)
}

/// Whether the provider changes files and runs sandboxed commands in its folder without asking,
/// whatever its access says (Codex). The form asks of the provider being chosen, not yet saved, so
/// it can't read the agent's `edits_without_asking_in_folder`; this is the core's same rule.
fn sandboxed(kind: ProviderKind) -> bool {
    kind == ProviderKind::Codex
}

/// The row that shows the provider, model and effort, and opens the picker.
fn model_button(app: &App, which: Which, k: &Kit) -> El {
    let editor = &app.agent_editor;
    let fields = editor.fields(which);
    let (label, choose, key) = match which {
        Which::Main => (tr("Model"), tr("Model: choose"), "agent-model-button"),
        Which::Fallback => (tr("Fallback"), tr("Fallback: choose"), "agent-fallback-button"),
    };
    let mut value = row().gap(8.0).center_y().shrink();
    if which == Which::Fallback && !editor.has_fallback {
        value = value.child(text(tr("None")).font(k.ty.ui).color(k.c.text_muted));
    } else {
        let models = app.core.models(fields.kind);
        value = value
            .child(logos::logo(fields.kind, 16.0, k))
            .child(text(fields.model_label(models)).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink());
        if which == Which::Main
            && fields.kind.has_effort()
            && let Some(effort) = editor.effort
        {
            value = value
                .child(text(format!("· {}", model_picker::effort_name(effort))).font(k.ty.ui).color(k.c.text_muted));
        }
    }
    let open = editor.picker.as_ref().is_some_and(|p| p.which == which);
    let button = row()
        .key(key)
        .role("button")
        .label(choose)
        .focusable(true)
        .w_full()
        .h(40.0)
        .px(style::M)
        .gap(style::S)
        .center_y()
        .radius(style::R_ROW)
        .fill(style::subtle(k))
        .border(1.0, if open { k.c.border_focus } else { k.c.border_weak })
        .child(text(label).font(k.ty.ui_medium).color(k.c.text_base))
        .child(spacer())
        .child(value)
        .child(icon(&CHEVRON_DOWN, 12.0).color(k.c.text_muted))
        .on_press(move |s: &mut App| s.open_picker(which));
    k.interactive(button)
}

/// What a provider needs beyond a model: a command, or an API's address and key.
fn provider_extras(app: &App, which: Which, k: &Kit) -> Vec<El> {
    let editor = &app.agent_editor;
    if which == Which::Fallback && !editor.has_fallback {
        return Vec::new();
    }
    let fields = editor.fields(which);
    let prefix = match which {
        Which::Main => "agent",
        Which::Fallback => "fallback",
    };
    let input =
        |key: &str, placeholder: &str, edit: fn(&mut crate::app::ProviderFields) -> &mut rune::TextEdit, value| {
            TextInput::new(value)
                .placeholder(placeholder.to_string())
                .width(None)
                .on_edit(move |s: &mut App| edit(s.provider_fields(which)))
                .build(k)
                .key(format!("{prefix}-{key}"))
        };
    match fields.kind {
        ProviderKind::Custom => vec![labelled(
            mark("Command"),
            mark("The program and its arguments, as you'd type them in a terminal. It speaks ACP."),
            input("command", "my-agent --acp", |f| &mut f.command, &fields.command),
            k,
        )],
        ProviderKind::OpenAi => vec![
            labelled(
                mark("API address"),
                mark("Where the API lives, up to /v1."),
                TextInput::new(&fields.base_url)
                    .placeholder("https://api.openai.com/v1")
                    .width(None)
                    .on_edit(move |s: &mut App| &mut s.provider_fields(which).base_url)
                    .on_change(move |s: &mut App, _| s.follow_key_name(which))
                    .build(k)
                    .key(format!("{prefix}-base-url")),
                k,
            ),
            api_key(app, which, prefix, k),
        ],
        _ => Vec::new(),
    }
}

/// Where the OpenAI-compatible API's key comes from: a secret (picked in a menu), a new one saved
/// with the agent, or an environment variable as before the vault.
fn api_key(app: &App, which: Which, prefix: &'static str, k: &Kit) -> El {
    let editor = &app.agent_editor;
    let fields = editor.fields(which);
    let secret = match &fields.key {
        KeySource::Secret(name) => app.core.secrets().into_iter().find(|s| &s.name == name),
        _ => None,
    };
    let mut value = row().gap(8.0).center_y().shrink().min_w(0.0);
    value = match &fields.key {
        KeySource::Secret(name) => {
            let (hint, ink) = match &secret {
                Some(s) if s.unreadable => (tr("Set it again"), k.c.warning.fg),
                Some(s) => (s.hint.clone(), k.c.text_muted),
                None => (String::new(), k.c.text_muted),
            };
            value
                .child(text(name.clone()).font(k.ty.mono).color(k.c.text_base).truncate().shrink())
                .child(text(hint).font(k.ty.mono).color(ink))
        }
        KeySource::New => value.child(text(tr("New secret")).font(k.ty.ui_medium).color(k.c.text_base)),
        KeySource::Env => value.child(text(tr("An environment variable")).font(k.ty.ui_medium).color(k.c.text_base)),
    };
    let open = editor.key_menu == Some(which);
    let button = k.interactive(
        row()
            .key(format!("{prefix}-api-key"))
            .role("button")
            .label(tr("API key: choose"))
            .focusable(true)
            .w_full()
            .h(36.0)
            .px(style::M)
            .gap(style::S)
            .center_y()
            .radius(style::R_ROW)
            .fill(style::subtle(k))
            .border(1.0, if open { k.c.border_focus } else { k.c.border_weak })
            .child(value)
            .child(spacer())
            .child(icon(&CHEVRON_DOWN, 12.0).color(k.c.text_muted))
            .on_press(move |s: &mut App| s.toggle_key_menu(which)),
    );
    let mut control =
        col().w_full().gap(8.0).child(style::menu_trigger(&format!("{prefix}-api-key-menu"), open, button, k)).child(
            text(tr("Rtveli keeps it encrypted and gives it to this agent when it starts."))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .w_full(),
        );
    let agent = match editor.name.text.trim() {
        "" => tr("this agent"),
        name => name.to_string(),
    };
    let warn = |words: String, key: &str| {
        row().w_full().gap(6.0).child(icon(&icons::CIRCLE_ALERT, 13.0).color(k.c.warning.fg)).child(
            text(words)
                .key(format!("{prefix}-api-key-{key}"))
                .font(k.ty.small)
                .color(k.c.warning.fg)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
    };
    let value_field = |placeholder: String| {
        form::secret_value(
            form::SecretInput {
                key: &format!("{prefix}-api-key-value"),
                draft: &fields.key_value,
                revealed: fields.key_revealed,
                placeholder,
            },
            move |s: &mut App| &mut s.provider_fields(which).key_value,
            move |s: &mut App| {
                let fields = s.provider_fields(which);
                fields.key_revealed = !fields.key_revealed;
            },
            App::save_agent,
            k,
        )
    };
    match &fields.key {
        KeySource::Secret(name) => match &secret {
            Some(secret) if secret.unreadable => {
                control = control.child(warn(
                    trf("{secret} can't be read here. Set it again in Settings \u{2192} Secrets.", &[("secret", name)]),
                    "unreadable",
                ));
                control = if fields.key_fixing {
                    control.child(value_field(tr("Paste it again")))
                } else {
                    control.child(
                        row().child(
                            Button::new(tr("Set it now"))
                                .variant(ButtonVariant::GhostMuted)
                                .on_press(move |s: &mut App| s.fix_key(which))
                                .build(k)
                                .key(format!("{prefix}-api-key-fix")),
                        ),
                    )
                };
            }
            Some(secret) => {
                let left_out = match (&secret.scope, editor.agent) {
                    (SecretScope::All, _) => false,
                    (scope, Some(id)) => !scope.allows(id),
                    (_, None) => true,
                };
                if left_out {
                    let kept = super::settings::secrets::scope_words(app, &secret.scope).0;
                    control = control.child(warn(
                        trf(
                            "{secret} is kept for {names}. Saving lets {agent} use it too.",
                            &[("secret", name), ("names", &kept), ("agent", &agent)],
                        ),
                        "scope",
                    ));
                }
            }
            None => {
                control = control.child(warn(
                    trf(
                        "There's no secret named {secret} any more. Pick another, or make a new one.",
                        &[("secret", name)],
                    ),
                    "gone",
                ));
            }
        },
        KeySource::New => {
            let name = TextInput::new(&fields.key_name)
                .placeholder("OPENAI_API_KEY")
                .text_style(k.ty.mono)
                .width(None)
                .on_edit(move |s: &mut App| &mut s.provider_fields(which).key_name)
                .on_change(move |s: &mut App, _| {
                    let fields = s.provider_fields(which);
                    fields.key_name_edited = true;
                    fields.key_error = None;
                })
                .build(k)
                .key(format!("{prefix}-api-key-name"));
            control = control.child(name);
            if let Some(problem) = &fields.key_error {
                control = control.child(
                    text(problem.clone())
                        .key(format!("{prefix}-api-key-name-error"))
                        .font(k.ty.small)
                        .color(k.c.danger.fg)
                        .wrap()
                        .w_full(),
                );
            }
            control = control.child(value_field(tr("Paste the key"))).child(
                text(trf(
                    "Saved as a secret for {agent} only, when you save. Change who can use it in Settings \u{2192} Secrets.",
                    &[("agent", &agent)],
                ))
                .key(format!("{prefix}-api-key-note"))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .w_full(),
            );
        }
        KeySource::Env => {
            control = control
                .child(
                    TextInput::new(&fields.api_key_env)
                        .placeholder("OPENAI_API_KEY")
                        .width(None)
                        .on_edit(move |s: &mut App| &mut s.provider_fields(which).api_key_env)
                        .build(k)
                        .key(format!("{prefix}-api-key-env")),
                )
                .child(
                    text(tr(
                        "The environment variable that holds your key. Rtveli reads it there and never stores it.",
                    ))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap()
                    .w_full(),
                );
        }
    }
    labelled(mark("API key"), "", control, k)
}

/// The API key menu, while open: the vault's secrets, then a new one or a variable.
fn key_menu(app: &App, k: &Kit) -> Vec<El> {
    let Some(which) = app.agent_editor.key_menu else { return Vec::new() };
    let prefix = match which {
        Which::Main => "agent",
        Which::Fallback => "fallback",
    };
    let current = app.agent_editor.fields(which).key.clone();
    let mut menu = Menu::new(format!("{prefix}-api-key-menu")).label(tr("API key")).open(true).min_width(280.0);
    let mut secrets = app.core.secrets();
    secrets.sort_by(|a, b| a.name.cmp(&b.name));
    for secret in &secrets {
        let name = secret.name.clone();
        let chosen = current == KeySource::Secret(name.clone());
        let under = if secret.unreadable { tr("Set it again") } else { secret.hint.clone() };
        menu = menu.item(
            MenuItem::new(name.clone())
                .key(format!("{prefix}-api-key-{name}"))
                .description(under)
                .checked(chosen)
                .on_select(move |s: &mut App| s.choose_key(which, KeySource::Secret(name.clone()))),
        );
    }
    if !secrets.is_empty() {
        menu = menu.separator();
    }
    let menu = menu
        .item(
            MenuItem::new(tr("New secret…"))
                .key(format!("{prefix}-api-key-new"))
                .icon(&icons::PLUS)
                .on_select(move |s: &mut App| s.choose_key(which, KeySource::New)),
        )
        .item(
            MenuItem::new(tr("An environment variable…"))
                .key(format!("{prefix}-api-key-use-env"))
                .on_select(move |s: &mut App| s.choose_key(which, KeySource::Env)),
        )
        .on_close(App::close_key_menu);
    style::menu_layer(menu, Placement::BottomStart, k)
}

/// The folder and the fallback, folded under one line that says what they are.
fn more(app: &App, k: &Kit) -> El {
    let editor = &app.agent_editor;
    let folder = super::tidy_path(Path::new(editor.folder.text.trim()));
    let mut parts = vec![if editor.isolated {
        trf("Works in {folder} on its own branch", &[("folder", &folder)])
    } else {
        trf("Works in {folder}", &[("folder", &folder)])
    }];
    parts.push(if editor.has_fallback {
        trf("falls back to {provider}", &[("provider", &tr(crate::app::short_label(editor.fallback.kind)))])
    } else {
        tr("no fallback")
    });
    if !editor.mcp.is_empty() {
        parts.push(trn(editor.mcp.len() as u64, "{n} MCP server", "{n} MCP servers", &[]));
    }
    let summary = parts.join(" · ");
    let toggle = row()
        .key("agent-more")
        .role("button")
        .label(tr("More options"))
        .focusable(true)
        .w_full()
        .gap(style::S)
        .py(4.0)
        .center_y()
        .child(style::chevron(editor.more, k))
        .child(text(tr("More options")).font(k.ty.ui_medium).color(k.c.text_base))
        .child(text(summary).font(k.ty.small).color(k.c.text_faint).truncate().shrink())
        .on_press(App::toggle_more);
    let mut out = col().w_full().gap(14.0).child(toggle);
    if editor.more {
        out = out
            .child(labelled(
                mark("Folder"),
                mark("The agent reads and changes files here. Created if missing."),
                folder_picker(app, k),
                k,
            ))
            .child(form::described(
                Checkbox::new(editor.isolated)
                    .label(tr("Work on a branch of its own"))
                    .on_toggle(App::toggle_isolated)
                    .build(k)
                    .key("agent-isolated"),
                &tr("When the folder is in a git repository, the agent works on its own branch (rtveli/name), in a \
                     copy of its own. Agents in one repository never touch each other's files or yours, and you \
                     merge each one's work when it's ready."),
                k,
            ))
            .children(editor.isolated.then(|| {
                form::described(
                    Checkbox::new(editor.needs_review)
                        .label(tr("Merging needs an approved review"))
                        .on_toggle(App::toggle_needs_review)
                        .build(k)
                        .key("agent-needs-review"),
                    &tr("Its branch merges only once a person or another agent approves it as it is. Asking \
                         for changes sends its tasks back with the note."),
                    k,
                )
            }))
            .child(form::described(
                Checkbox::new(editor.plan_first)
                    .label(tr("Plan before acting"))
                    .on_toggle(App::toggle_plan_first)
                    .build(k)
                    .key("agent-plan-first"),
                &if editor.isolated {
                    tr("What people ask, it first answers with a plan, and changes nothing until someone approves \
                        it. If it starts changing files anyway, the turn stops and its branch goes back.")
                } else {
                    tr("What people ask, it first answers with a plan, and changes nothing until someone approves \
                        it. If it starts changing files anyway, the turn stops, but without a branch of its own \
                        what it changed stays.")
                },
                k,
            ))
            .child(threads_at_once(app, k))
            .child(compact_at(app, k))
            .children(editor.provider.provider().has_tools().then(|| browser(app, k)))
            .child(model_button(app, Which::Fallback, k))
            .child(
                text(tr("If the main provider's plan runs out, the agent carries on here, where it stopped."))
                    .font(k.ty.small)
                    .color(k.c.text_faint)
                    .wrap()
                    .w_full(),
            )
            .children(provider_extras(app, Which::Fallback, k))
            .child(mcp_servers(app, k));
    }
    out
}

/// Threads at once: how many threads it works on at the same time. Off at 1, saying why, for
/// an agent without a branch of its own, whose threads would change the same files.
fn threads_at_once(app: &App, k: &Kit) -> El {
    let editor = &app.agent_editor;
    let name = if editor.name.text.trim().is_empty() { tr("It") } else { editor.name.text.trim().to_string() };
    let shared = !editor.isolated || editor.agent.is_some_and(|a| app.core.thread_limit(a).1);
    let count = if shared { 1 } else { editor.threads_at_once.clamp(1, AgentSpec::MAX_THREADS_AT_ONCE) };
    let step = |glyph: &str, label: String, more: bool, off: bool, key: &str| {
        Button::new(glyph.to_string())
            .variant(ButtonVariant::Neutral)
            .help(label.clone())
            .disabled(off)
            .on_press(move |s: &mut App| s.step_threads_at_once(more))
            .build(k)
            .label(label)
            .key(key.to_string())
    };
    let stepper = row()
        .key("agent-threads-at-once")
        .gap(4.0)
        .center_y()
        .child(text(tr("Threads at once")).font(k.ty.ui).color(k.c.text_base))
        .child(spacer())
        .child(step("\u{2212}", tr("Fewer"), false, shared || count <= 1, "agent-threads-at-once-less"))
        .child(
            text(count.to_string())
                .key("agent-threads-at-once-count")
                .font(k.ty.ui_medium)
                .color(if shared { k.c.text_muted } else { k.c.text_base })
                .px(8.0),
        )
        .child(step(
            "+",
            tr("More"),
            true,
            shared || count >= AgentSpec::MAX_THREADS_AT_ONCE,
            "agent-threads-at-once-more",
        ));
    let hint = if shared {
        trf(
            "{name} works without a branch of its own, so its threads run one at a time: they'd change the same \
             files.",
            &[("name", &name)],
        )
    } else {
        trf("How many threads {name} works on at the same time. More wait their turn.", &[("name", &name)])
    };
    form::described(stepper, &hint, k)
}

/// Compact its context: by itself once it's so full (a stepper in steps of 5%), or never by
/// itself. A choice of two, as radios; stepping picks the first.
fn compact_at(app: &App, k: &Kit) -> El {
    let editor = &app.agent_editor;
    let at = crate::app::clamp_compact_at(editor.compact_at);
    let (lowest, highest) = (*AgentSpec::COMPACT_AT_RANGE.start(), *AgentSpec::COMPACT_AT_RANGE.end());
    let step = |glyph: &str, label: String, more: bool, off: bool, key: &str| {
        Button::new(glyph.to_string())
            .variant(ButtonVariant::Neutral)
            .help(label.clone())
            .disabled(off)
            .on_press(move |s: &mut App| s.step_compact_at(more))
            .build(k)
            .label(label)
            .key(key.to_string())
    };
    let when = trf("When it's {n}% full", &[("n", &at.to_string())]);
    let full = row()
        .w_full()
        .gap(4.0)
        .center_y()
        .child(
            RadioItem::new(when, !editor.compact_never)
                .on_select(|s: &mut App| s.set_compact_never(false))
                .build(k)
                .key("agent-compact-at")
                .position_in_set(1, 2),
        )
        .child(spacer())
        .child(step("\u{2212}", tr("Less full"), false, at <= lowest, "agent-compact-at-less"))
        .child(step("+", tr("Fuller"), true, at >= highest, "agent-compact-at-more"));
    let never = RadioItem::new(tr("Never by itself"), editor.compact_never)
        .on_select(|s: &mut App| s.set_compact_never(true))
        .build(k)
        .key("agent-compact-never")
        .position_in_set(2, 2);
    let choice = col()
        .key("agent-compact")
        .role("radiogroup")
        .label(tr("Compact its context"))
        .focus_group()
        .w_full()
        .gap(6.0)
        .child(full)
        .child(never);
    form::group(
        mark("Compact its context"),
        mark(
            "Long conversations get slow and costly. Rtveli shortens the agent's context between turns, with the \
             provider's own compact where it has one, or by having the agent write notes and start afresh.",
        ),
        choice,
        k,
    )
}

/// Whether it may use the person's browser, and what that takes: Browse and its extension.
fn browser(app: &App, k: &Kit) -> El {
    let editor = &app.agent_editor;
    let panel = form::described(
        Checkbox::new(editor.browser)
            .label(tr("Can use the browser"))
            .on_toggle(App::toggle_browser)
            .build(k)
            .key("agent-browser"),
        &tr("It opens pages in the browser beside the chat, reads them, clicks and types, to check what it \
             builds: you see it there. Pages on this computer open at once; another site asks you first."),
        k,
    );
    if !editor.browser {
        return panel;
    }
    let browse = form::described(
        Checkbox::new(editor.browse)
            .label(tr("Use my Chrome through Browse"))
            .on_toggle(App::toggle_browse)
            .build(k)
            .key("agent-browse"),
        &tr("Instead of the browser beside the chat: your own Chrome, Edge, Brave or Arc, with your sign-ins, \
             through Browse and its browser extension. Each step asks first until you allow it."),
        k,
    );
    let mut out = col().w_full().gap(style::S).child(panel).child(browse);
    // Until Browse is connected, where it stands and the button that gets it there.
    if editor.browse && !app.core.browse_state().is_some_and(|s| s.is_connected()) {
        out = out.child(
            row()
                .w_full()
                .gap(style::S)
                .center_y()
                .child(row().grow(1.0).shrink().children(super::browse::state_line(app, "agent-browse", k)))
                .children(super::browse::next_button(app, "agent-browse", k)),
        );
    }
    out
}

/// The agent's own MCP servers, and a line to add one: a name, and a command or an address.
fn mcp_servers(app: &App, k: &Kit) -> El {
    let editor = &app.agent_editor;
    let mut list = col().key("agent-mcp").w_full().gap(6.0);
    for (i, server) in editor.mcp.iter().enumerate() {
        let kind = if server.is_address() { tr("address") } else { tr("command") };
        list = list.child(
            row()
                .key(format!("agent-mcp-{i}"))
                .w_full()
                .gap(10.0)
                .px(10.0)
                .py(7.0)
                .radius(8.0)
                .fill(super::style::subtle(k))
                .border(1.0, k.c.border_weak)
                .center_y()
                .child(text(server.name.clone()).font(k.ty.ui_medium).color(k.c.text_base))
                .child(text(server.source.clone()).font(k.ty.mono).color(k.c.text_muted).truncate().grow(1.0).shrink())
                .child(text(kind).font(k.ty.small).color(k.c.text_faint))
                .child(
                    Button::new(tr("Remove"))
                        .variant(ButtonVariant::GhostMuted)
                        .on_press(move |s: &mut App| s.agent_editor.remove_mcp(i))
                        .build(k)
                        .key(format!("agent-mcp-remove-{i}")),
                ),
        );
    }
    let name = TextInput::new(&editor.mcp_name)
        .placeholder("github")
        .width(None)
        .on_edit(|s: &mut App| &mut s.agent_editor.mcp_name)
        .build(k)
        .key("agent-mcp-name");
    let source = TextInput::new(&editor.mcp_source)
        .placeholder("npx -y @modelcontextprotocol/server-github")
        .width(None)
        .on_edit(|s: &mut App| &mut s.agent_editor.mcp_source)
        .on_submit(|s: &mut App, _| s.agent_editor.add_mcp())
        .build(k)
        .key("agent-mcp-source");
    list = list.child(
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(row().w(140.0).child(name))
            .child(row().grow(1.0).shrink().child(source))
            .child(
                Button::new(tr("Add"))
                    .variant(ButtonVariant::Neutral)
                    .on_press(|s: &mut App| s.agent_editor.add_mcp())
                    .build(k)
                    .key("agent-mcp-add"),
            ),
    );
    labelled(
        mark("MCP servers"),
        mark(
            "Tools of its own, next to Rtveli's: a command it starts, or an address it reaches (https://…). A \
             command gets the secrets this agent may use (Settings \u{2192} Secrets), so keep keys there, not here. \
             Chat-only providers take none.",
        ),
        list,
        k,
    )
}

fn folder_picker(app: &App, k: &Kit) -> El {
    let folder = TextInput::new(&app.agent_editor.folder)
        .width(None)
        .on_edit(|s: &mut App| &mut s.agent_editor.folder)
        .on_change(|s: &mut App, _| s.agent_editor.folder_edited = true)
        .build(k)
        .key("agent-folder");
    let choose = Button::new(tr("Choose…"))
        .on_press_tx(|s: &mut App, tx| {
            let start = PathBuf::from(s.agent_editor.folder.text.trim());
            let options = FileDialogOptions {
                title: tr("Choose the agent's folder"),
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

/// The page's footer: Delete (for an agent that exists) at the left, then Cancel and Create (or
/// Save) at the right, as every form has them.
fn actions(app: &App, editing: Option<&str>, k: &Kit) -> El {
    let editor = &app.agent_editor;
    let mut bar = row().key("agent-actions").w_full().px(style::PAGE).py(style::M).gap(style::S).center_y();
    if let Some(name) = editing {
        bar = if editor.confirm_delete {
            bar.child(
                text(trf("Delete {name} and its direct messages?", &[("name", name)]))
                    .font(k.ty.ui)
                    .color(k.c.danger.fg)
                    .wrap()
                    .shrink(),
            )
            .child(
                Button::new(tr("Delete"))
                    .variant(ButtonVariant::Danger)
                    .on_press(App::delete_agent)
                    .build(k)
                    .key("agent-confirm-delete"),
            )
        } else {
            bar.child(
                Button::new(tr("Delete agent"))
                    .variant(ButtonVariant::GhostMuted)
                    .icon(&icons::TRASH_2)
                    .on_press(App::delete_agent)
                    .build(k)
                    .key("agent-delete"),
            )
        };
    }
    bar = bar.child(spacer());
    if !app.core.agents().is_empty() {
        bar = bar.child(
            Button::new(tr("Cancel"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(App::close_editor)
                .build(k)
                .key("agent-cancel"),
        );
    }
    bar.child(
        Button::new(if editing.is_some() { tr("Save") } else { tr("Create agent") })
            .variant(ButtonVariant::Submit)
            .on_press(App::save_agent)
            .build(k)
            .key("agent-save"),
    )
}

/// Ready-made agents to start from: pressing one fills in the form.
fn suggestions(k: &Kit) -> El {
    let mut cards = row().w_full().gap(style::S).flex_wrap();
    for (i, template) in rtveli_core::catalog().agents.iter().enumerate() {
        let card = row()
            .key(format!("template-{i}"))
            .role("button")
            .label(trf("Start from {name}", &[("name", &template.name)]))
            .focusable(true)
            .w(300.0)
            .padding(style::M)
            .gap(style::M)
            .center_y()
            .radius(style::R_CARD)
            .fill(style::subtle(k))
            .border(1.0, k.c.border_weak)
            .child(avatar::look(template.look, 40.0))
            .child(
                col()
                    .gap(2.0)
                    .grow(1.0)
                    .shrink()
                    .child(text(template.name.clone()).font(k.ty.ui_medium).color(k.c.text_base))
                    .child(text(template.about.clone()).font(k.ty.small).color(k.c.text_muted).wrap().w_full()),
            )
            .on_press(move |s: &mut App| s.take_template(i));
        cards = cards.child(k.interactive(card));
    }
    col()
        .key("agent-suggestions")
        .w_full()
        .max_w(WIDTH)
        .gap(style::S)
        .child(text(tr("Suggestions")).font(k.ty.small_medium).color(k.c.text_muted))
        .child(cards)
}

/// A colour's name, for those who can't see it.
fn swatch_name(swatch: Swatch) -> String {
    match swatch {
        Swatch::Violet => tr("Violet"),
        Swatch::Red => tr("Red"),
        Swatch::Orange => tr("Orange"),
        Swatch::Amber => tr("Amber"),
        Swatch::Lime => tr("Lime"),
        Swatch::Green => tr("Green"),
        Swatch::Teal => tr("Teal"),
        Swatch::Sky => tr("Sky"),
        Swatch::Blue => tr("Blue"),
        Swatch::Navy => tr("Navy"),
        Swatch::Indigo => tr("Indigo"),
        Swatch::Purple => tr("Purple"),
        Swatch::Magenta => tr("Magenta"),
        Swatch::Pink => tr("Pink"),
        Swatch::Wine => tr("Wine"),
        Swatch::Brown => tr("Brown"),
        Swatch::Sand => tr("Sand"),
        Swatch::Gray => tr("Gray"),
    }
}

/// A shape's name, for those who can't see it.
fn shape_name(shape: Shape) -> String {
    match shape {
        Shape::Round => tr("Round"),
        Shape::Square => tr("Square"),
        Shape::Triangle => tr("Triangle"),
        Shape::Flower => tr("Flower"),
        Shape::Hexagon => tr("Hexagon"),
        Shape::Pebble => tr("Pebble"),
        Shape::Gem => tr("Gem"),
        Shape::Pill => tr("Pill"),
        Shape::Diamond => tr("Diamond"),
        Shape::Cloud => tr("Cloud"),
        Shape::Shield => tr("Shield"),
        Shape::Drop => tr("Drop"),
    }
}

/// The picker over the page while it's open.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    let mut out = model_picker::overlays(app, k);
    out.extend(key_menu(app, k));
    out
}
