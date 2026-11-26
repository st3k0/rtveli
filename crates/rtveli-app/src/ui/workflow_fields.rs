//! The fields a step's text can use (`{{trigger.title}}`, `{{run.started}}`): the Insert field
//! button under the text and its menu, and the line warning about fields that will be empty.

use rtveli_core::model::{GITHUB_FIELDS, RUN_FIELDS, field_names};
use rtveli_i18n::{tr, trf};
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Placement, ScrollBar, popover, scrim};

use super::style;
use crate::app::{App, When};

/// The words for each of GitHub's fields the menu offers, in its order.
fn github_field_words(name: &str) -> Option<String> {
    Some(match name {
        "title" => tr("Title"),
        "number" => tr("Number"),
        "author" => tr("Who opened it"),
        "url" => tr("Link"),
        "labels" => tr("Labels"),
        "body" => tr("Description"),
        _ => return None,
    })
}

/// Under step `i`'s text: Insert field, and what will be empty when it runs.
pub(super) fn under_text(app: &App, i: usize, k: &Kit) -> El {
    let open = app.workflow_editor.fields_menu == Some(i);
    let insert = Button::new(tr("Insert field"))
        .variant(ButtonVariant::GhostMuted)
        .expanded(open)
        .on_press(move |s: &mut App| s.toggle_fields_menu(i))
        .build(k)
        .key("step-insert-field");
    let mut under = col().w_full().gap(4.0).child(row().child(insert));
    if let Some((words, warning)) = note(app, i) {
        under = under.child(
            text(words)
                .key("step-fields-note")
                .font(k.ty.small)
                .color(if warning { k.c.warning.fg } else { k.c.text_muted })
                .wrap()
                .w_full(),
        );
    }
    under
}

/// The first thing to say about the fields step `i` uses, and whether it's a warning: a trigger's
/// field in a workflow that has none, a field GitHub doesn't send, a run field there isn't, or
/// that run by hand its trigger's fields are empty.
fn note(app: &App, i: usize) -> Option<(String, bool)> {
    let editor = &app.workflow_editor;
    let names = field_names(&editor.steps.get(i)?.text.text);
    let token = |name: &str| format!("{{{{{name}}}}}");
    let first_trigger = names.iter().find(|n| n.starts_with("trigger."));
    if let Some(name) = first_trigger {
        let token = token(name);
        let field = [("field", token.as_str())];
        match editor.when {
            When::Hand => return Some((trf("This workflow starts by hand, so {field} will be empty.", &field), true)),
            When::Schedule => {
                return Some((trf("This workflow starts on a schedule, so {field} will be empty.", &field), true));
            }
            When::GitHub | When::Webhook | When::Unknown => {}
        }
    }
    if editor.when == When::GitHub {
        let unsent = names.iter().find(|n| n.strip_prefix("trigger.").is_some_and(|f| !GITHUB_FIELDS.contains(&f)));
        if let Some(name) = unsent {
            return Some((trf("GitHub doesn't send {field}: it'll be empty.", &[("field", &token(name))]), true));
        }
    }
    let unknown_run = names.iter().find(|n| n.strip_prefix("run.").is_some_and(|f| !RUN_FIELDS.contains(&f)));
    if let Some(name) = unknown_run {
        return Some((trf("There's no {field}: it'll be empty.", &[("field", &token(name))]), true));
    }
    first_trigger
        .map(|name| (trf("Run by hand, this step has no {field}: it'll be empty.", &[("field", &token(name))]), false))
}

/// The Insert field menu, while open: under its button, the fields the workflow's trigger
/// brings, then those every run has.
pub fn overlays(app: &App, k: &Kit) -> Vec<El> {
    if !app.fields_menu_open() {
        return Vec::new();
    }
    let editor = &app.workflow_editor;
    let inside = style::on_float(k);
    let k = &inside;
    let mut groups = col().w_full().gap(4.0);
    let trigger_group = match editor.when {
        When::GitHub => Some(tr("From GitHub")),
        When::Webhook => Some(tr("From the webhook")),
        When::Hand | When::Schedule | When::Unknown => None,
    };
    if let Some(title) = trigger_group.clone() {
        let mut items: Vec<El> = Vec::new();
        for name in GITHUB_FIELDS {
            if let Some(words) = github_field_words(name) {
                items.push(item(&format!("trigger.{name}"), words, k));
            }
        }
        groups = groups.child(group(title, items, k));
    }
    if editor.when == When::Webhook {
        // The latest delivery's other keys, which only a webhook brings.
        let latest = editor.workflow.and_then(|w| app.core.deliveries(w).first());
        let others: Vec<El> = latest
            .map(|d| d.keys.iter().filter(|key| !GITHUB_FIELDS.contains(&key.as_str())).collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .map(|key| item(&format!("trigger.{key}"), key.clone(), k))
            .collect();
        if !others.is_empty() {
            groups = groups.child(group(tr("From the last delivery"), others, k));
        }
        groups = groups
            .child(menu_note(trf("Any other top-level key works too: {field}.", &[("field", "{{trigger.name}}")]), k));
    }
    groups = groups.child(group(tr("This run"), vec![item("run.started", tr("When it started"), k)], k));
    if trigger_group.is_none() {
        groups = groups
            .child(menu_note(tr("Fields from GitHub or a webhook show up here when the workflow starts from one."), k));
    }
    // In a narrow window the menu is as wide as the floating panel it opens from.
    let width = if editor.narrow() { (editor.body_width - 48.0 - 2.0 * style::L).clamp(200.0, 288.0) } else { 288.0 };
    let panel = col().key("step-fields-menu").role("menu").focus_group().w(width).padding(4.0).child(
        col()
            .key("step-fields-menu-scroll")
            .w_full()
            .child(groups)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .max_h(if editor.narrow() { 260.0 } else { 360.0 })
            .scroll_bar(k),
    );
    let surface = style::floating(panel, k).focus_return("step-insert-field").modal(true, App::close_fields_menu);
    vec![
        scrim("step-fields-menu-scrim", App::close_fields_menu),
        style::grow_in(
            popover::anchored(k, surface, "step-insert-field", Placement::BottomStart, 4.0),
            Placement::BottomStart,
        ),
    ]
}

/// A group of the menu: its title, then its fields.
fn group(title: String, items: Vec<El>, k: &Kit) -> El {
    col()
        .w_full()
        .gap(1.0)
        .child(text(title).font(k.ty.small_medium).color(k.c.text_muted).px(10.0).pt(6.0).pb(2.0))
        .children(items)
}

/// A field: its words at the left, its token at the right; pressed, it goes in at the caret.
fn item(name: &str, words: String, k: &Kit) -> El {
    let token = format!("{{{{{name}}}}}");
    let key = format!("step-field-{}", name.replace('.', "-"));
    let name = name.to_string();
    row()
        .key(key)
        .role("menuitem")
        .label(format!("{words}, {token}"))
        .focusable(true)
        .w_full()
        .h(30.0)
        .px(10.0)
        .gap(8.0)
        .radius(style::R_ROW)
        .center_y()
        .hover(style::hovered(k))
        .child(text(words).font(k.ty.ui).color(k.c.text_base).truncate().grow(1.0).shrink())
        .child(text(token).font(k.ty.mono).color(k.c.text_muted).truncate().shrink())
        .on_press(move |s: &mut App| s.insert_field(&name))
}

fn menu_note(words: String, k: &Kit) -> El {
    text(words).font(k.ty.small).color(k.c.text_muted).wrap().w_full().px(10.0).py(6.0)
}
