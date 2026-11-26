//! The model picker, over the agent page: providers down the left by their marks, the chosen
//! provider's models (searchable, or typed) on the right, and how hard the agent thinks below.

use rtveli_core::model::{Effort, ProviderKind};
use rtveli_i18n::{tr, trf};
use rune::{El, ScrollSpec, col, el, icon, row, text};
use rune_kit::glyphs::{CHECK_SMALL, SEARCH};
use rune_kit::{Kit, Placement, ScrollBar, SegmentedControl, Spinner, TextInput, popover, scrim};

use super::{logos, style};
use crate::app::{App, Picker, Which, hint, short_label};

/// The providers a fallback can be: those that need nothing but a model.
fn fallbacks() -> Vec<ProviderKind> {
    ProviderKind::ALL.into_iter().filter(|k| k.is_program() || *k == ProviderKind::Ollama).collect()
}

/// A scrim that closes the picker when you press outside it, and the picker beside its button.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    let Some(picker) = &app.agent_editor.picker else { return Vec::new() };
    let anchor = match picker.which {
        Which::Main => "agent-model-button",
        Which::Fallback => "agent-fallback-button",
    };
    let surface = style::floating(panel(app, picker, &style::on_float(k)), k);
    vec![
        scrim("picker-scrim", App::close_picker),
        style::grow_in(popover::anchored(k, surface, anchor, Placement::TopEnd, 8.0), Placement::TopEnd),
    ]
}

fn panel(app: &App, picker: &Picker, k: &Kit) -> El {
    let kinds = match picker.which {
        Which::Main => ProviderKind::ALL.to_vec(),
        Which::Fallback => fallbacks(),
    };
    let mut rail = col().w(56.0).py(10.0).gap(4.0).items_center();
    for kind in kinds {
        let chosen = kind == picker.tab;
        let tab = row()
            .key(format!("provider-{}", kind.id()))
            .role("button")
            .label(tr(short_label(kind)))
            .help(tr(short_label(kind)))
            .focusable(true)
            .size(34.0, 34.0)
            .radius(10.0)
            .center()
            .child(logos::logo(kind, 18.0, k))
            .on_press(move |s: &mut App| s.picker_tab(kind));
        rail = rail.child(if chosen { tab.fill(super::style::selected(k)) } else { k.interactive(tab) });
    }
    let mut main = col().grow(1.0).min_w(0.0).min_h(0.0).padding(14.0).gap(10.0).child(
        col()
            .gap(2.0)
            .child(text(provider_name(picker.tab)).font(k.ty.ui_medium).color(k.c.text_base))
            .child(text(tr(hint(picker.tab))).font(k.ty.small).color(k.c.text_muted).wrap().w_full()),
    );
    if picker.tab == ProviderKind::Custom {
        main = main
            .child(
                text(tr("Any program that speaks ACP. Enter its command on the page once you've chosen this."))
                    .font(k.ty.small)
                    .color(k.c.text_faint)
                    .wrap()
                    .w_full(),
            )
            .child(choice("model-use", &tr("Use a custom command"), None, false, App::choose_provider, k));
    } else {
        main = main.child(search(picker, k)).child(list(app, picker, k).grow(1.0).min_h(0.0));
    }
    if picker.which == Which::Main && picker.tab.has_effort() {
        main = main.child(effort(app, k));
    }
    row()
        .key("model-picker")
        .w(460.0)
        .h(440.0)
        .clip_rounded(14.0)
        .child(col().w(56.0).child(rail).scroll(ScrollSpec { stick_bottom: false }).h_full().min_h(0.0).scroll_bar(k))
        .child(el().w(1.0).h_full().fill(k.c.border_weak))
        .child(main)
}

fn search(picker: &Picker, k: &Kit) -> El {
    let placeholder = match picker.tab {
        ProviderKind::Ollama => tr("Type a model you've pulled, like llama3.2"),
        ProviderKind::OpenAi => tr("Type the model's id, like gpt-4.1-mini"),
        _ => tr("Search models"),
    };
    TextInput::new(&picker.search)
        .placeholder(placeholder)
        .leading_icon(&SEARCH)
        .width(None)
        .on_edit(|s: &mut App| match &mut s.agent_editor.picker {
            Some(picker) => &mut picker.search,
            // The picker closed between the key and its edit: edit a scratch field.
            None => &mut s.agent_editor.name,
        })
        .on_submit(|s: &mut App, _| {
            let typed = s.agent_editor.picker.as_ref().map(|p| p.search.text.trim().to_string()).unwrap_or_default();
            if !typed.is_empty() {
                s.choose_model(Some(typed));
            }
        })
        .build(k)
        .key("model-search")
}

/// The choices: no fallback, the provider's default, its models, and what was typed.
fn list(app: &App, picker: &Picker, k: &Kit) -> El {
    let editor = &app.agent_editor;
    let fields = editor.fields(picker.which);
    let current = (picker.which == Which::Main || editor.has_fallback) && fields.kind == picker.tab;
    let model = fields.model.text.trim();
    let query = picker.search.text.trim().to_lowercase();
    let mut out = col().w_full().gap(2.0);
    if picker.which == Which::Fallback {
        let label = tr("No fallback");
        out = out.child(choice("model-none", &label, None, !editor.has_fallback, App::choose_no_fallback, k));
    }
    let has_default = picker.tab.is_program();
    if has_default && query.is_empty() {
        let chosen = current && model.is_empty();
        let (label, badge) = (tr("Default"), tr("default"));
        out = out.child(choice("model-default", &label, Some(&badge), chosen, |s| s.choose_model(None), k));
    }
    let models = app.core.models(picker.tab);
    for (i, option) in models.iter().enumerate() {
        // The Default row above stands for a provider's own "default" choice.
        if option.id == "default" {
            continue;
        }
        if !query.is_empty()
            && !option.name.to_lowercase().contains(&query)
            && !option.id.to_lowercase().contains(&query)
        {
            continue;
        }
        let id = option.id.clone();
        let chosen = current && model == option.id;
        out = out.child(choice(
            &format!("model-{i}"),
            &option.name,
            None,
            chosen,
            move |s| s.choose_model(Some(id.clone())),
            k,
        ));
    }
    if app.core.loading_models(picker.tab) {
        out = out.child(
            row()
                .key("model-loading")
                .gap(8.0)
                .px(10.0)
                .py(8.0)
                .center_y()
                .child(Spinner::new().size(12.0).color(k.c.text_muted).build(k))
                .child(
                    text(trf("Asking {provider} for its models…", &[("provider", &tr(short_label(picker.tab)))]))
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                ),
        );
    } else if models.is_empty() && has_default && query.is_empty() {
        out = out.child(
            text(trf(
                "{provider} lists its models once it has started. Type one to use it.",
                &[("provider", &tr(short_label(picker.tab)))],
            ))
            .font(k.ty.small)
            .color(k.c.text_faint)
            .wrap()
            .w_full()
            .px(10.0)
            .py(6.0),
        );
    }
    let typed = picker.search.text.trim().to_string();
    if !typed.is_empty() && !models.iter().any(|m| m.id == typed) {
        let label = trf("Use \u{201c}{model}\u{201d}", &[("model", &typed)]);
        out = out.child(choice("model-use", &label, None, false, move |s| s.choose_model(Some(typed.clone())), k));
    }
    rune_kit::popover::fit_scroll(out).scroll_bar(k)
}

/// A choice in the list: a radio mark, its name, and a badge.
fn choice(
    key: &str,
    label: &str,
    badge: Option<&str>,
    chosen: bool,
    press: impl Fn(&mut App) + 'static,
    k: &Kit,
) -> El {
    let mark = if chosen {
        row()
            .size(18.0, 18.0)
            .radius(9.0)
            .fill(k.c.text_base)
            .center()
            .child(icon(&CHECK_SMALL, 14.0).color(k.c.bg_base))
    } else {
        row().size(18.0, 18.0).radius(9.0).border(1.5, k.c.border_strong)
    };
    let mut line = row()
        .key(key.to_string())
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .w_full()
        .min_h(36.0)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(9.0)
        .child(mark)
        .child(text(label.to_string()).font(k.ty.ui).color(k.c.text_base).truncate().shrink());
    if let Some(badge) = badge {
        line = line.child(
            text(badge.to_string())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .px(6.0)
                .py(1.0)
                .radius(6.0)
                .fill(super::style::selected(k)),
        );
    }
    k.interactive(line.on_press(press))
}

/// How hard the agent thinks: the provider's default, or a level.
fn effort(app: &App, k: &Kit) -> El {
    let mut labels = vec![tr("Default")];
    labels.extend(Effort::ALL.into_iter().map(effort_name));
    let chosen = match app.agent_editor.effort {
        None => 0,
        Some(effort) => Effort::ALL.iter().position(|&e| e == effort).map_or(0, |i| i + 1),
    };
    let control = SegmentedControl::new(&labels, Some(chosen))
        .label(tr("Effort"))
        .width(None)
        .on_pick(|s: &mut App, i, _| s.set_effort(i.checked_sub(1).and_then(|i| Effort::ALL.get(i).copied())))
        .build(k)
        .key("agent-effort");
    col()
        .w_full()
        .gap(8.0)
        .pt(8.0)
        .child(crate::ui::separator(k))
        .child(text(tr("Effort")).font(k.ty.small_medium).color(k.c.text_muted))
        .child(control)
        .child(
            text(tr("How hard it thinks before answering, where the provider lets you choose."))
                .font(k.ty.small)
                .color(k.c.text_faint)
                .wrap()
                .w_full(),
        )
}

/// How hard an agent thinks, in words.
pub fn effort_name(effort: Effort) -> String {
    match effort {
        Effort::Low => tr("Low"),
        Effort::Medium => tr("Medium"),
        Effort::High => tr("High"),
        Effort::Max => tr("Max"),
    }
}

/// A provider's name as its tab shows it: the product's own, or what it is for those that are
/// not products.
fn provider_name(kind: ProviderKind) -> String {
    match kind {
        ProviderKind::OpenAi => tr("OpenAI-compatible"),
        ProviderKind::Custom => tr("Custom command"),
        other => other.label().to_string(),
    }
}
