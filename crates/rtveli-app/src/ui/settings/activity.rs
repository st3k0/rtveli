//! Settings → Activity: who answered, approved, merged, invited, and what webhooks posted.

use rtveli_core::model::ActivityKind;
use rtveli_i18n::{mark, tr, trf};
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{divided, list_card, section};
use crate::app::App;
use crate::ui::style;
use crate::ui::{form, tidy_path};

pub fn view(app: &App, k: &Kit) -> Vec<El> {
    let view = &app.activity;
    let mut filters = row().key("activity-filters").gap(6.0).flex_wrap().child(form::chip(
        "activity-kind-all".into(),
        tr("All"),
        view.kind.is_none(),
        None,
        Box::new(|s| s.filter_activity(None)),
        k,
    ));
    for kind in ActivityKind::ALL {
        filters = filters.child(form::chip(
            format!("activity-kind-{}", kind.id()),
            tr(label(kind)),
            view.kind == Some(kind),
            None,
            Box::new(move |s| s.filter_activity(Some(kind))),
            k,
        ));
    }
    let shown = app.shown_activity();
    let export = Button::new(tr("Export CSV…"))
        .variant(ButtonVariant::Neutral)
        .disabled(shown.is_empty())
        .on_press_tx(|s: &mut App, tx| s.export_activity(tx))
        .build(k)
        .key("activity-export");
    let mut top = col().w_full().gap(10.0).child(filters).child(
        row()
            .w_full()
            .gap(10.0)
            .center_y()
            .child(
                text(tr("The latest 500, newest first. Export saves what's shown."))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .grow(1.0)
                    .shrink(),
            )
            .child(export),
    );
    if let Some(path) = &view.saved {
        top = top.child(
            text(trf("Saved to {file}", &[("file", &tidy_path(path))]))
                .key("activity-saved")
                .font(k.ty.small)
                .color(k.c.success.fg)
                .wrap()
                .w_full(),
        );
    }
    if let Some(error) = &view.error {
        top = top.child(form::error("activity-error", error, k));
    }

    let mut list = list_card(k).key("activity-list");
    if view.entries.is_none() && view.error.is_none() {
        list = list.child(style::card_note(tr("Reading…"), k));
    } else if shown.is_empty() {
        let note = if view.kind.is_some() {
            tr("Nothing of this kind yet.")
        } else {
            tr(
                "Nothing yet. Permission answers, approvals, reviews, merges, invites and webhook tasks show here, with who did each.",
            )
        };
        list = list.child(
            row()
                .px(style::M)
                .py(style::ROW_PY)
                .child(text(note).font(k.ty.small).color(k.c.text_muted).wrap().w_full()),
        );
    }
    for (i, entry) in shown.iter().enumerate() {
        let line = row()
            .key(format!("activity-{}", entry.id.0))
            .w_full()
            .px(style::M)
            .py(style::ROW_PY)
            .gap(style::M)
            .child(
                col()
                    .w(130.0)
                    .gap(2.0)
                    .child(text(app.core.local_time(entry.at)).font(k.ty.small).color(k.c.text_muted))
                    .child(text(tr(label(entry.kind))).font(k.ty.small).color(k.c.text_faint)),
            )
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(entry.who.clone()).font(k.ty.small_medium).color(k.c.text_base))
                    .child(text(entry.text.clone()).font(k.ty.small).color(k.c.text_muted).wrap().w_full()),
            );
        list = list.child(divided(i, line, k));
    }
    vec![section(mark("Activity"), col().w_full().gap(style::M).child(top).child(list), k)]
}

/// A kind's name, as the filters and the list show it. The CSV export keeps the model's English.
fn label(kind: ActivityKind) -> &'static str {
    match kind {
        ActivityKind::Permission => mark("Permission"),
        ActivityKind::Approval => mark("Approval"),
        ActivityKind::Review => mark("Review"),
        ActivityKind::Merge => mark("Merge"),
        ActivityKind::Discard => mark("Discard"),
        ActivityKind::PullRequest => mark("Pull request"),
        ActivityKind::Invite => mark("Invite"),
        ActivityKind::Removal => mark("Removal"),
        ActivityKind::Webhook => mark("Webhook"),
        ActivityKind::Secret => mark("Secret"),
    }
}
