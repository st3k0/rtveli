//! The Changes pane: what an isolated agent's branch changed since it forked, file by file, with
//! Merge, Open a PR and Discard for those who manage the workspace.

use rtveli_core::model::MessageId;
use rune::{El, ScrollSpec, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{avatar, chat, diff, header_bar, separator};
use crate::app::{App, BranchAction};

pub fn view(app: &App, k: &Kit) -> El {
    let Some(view) = &app.changes else { return col() };
    let agent = view.agent;
    let name = app.core.agent(agent).map_or("The agent", |a| a.name()).to_string();
    let branch = app.core.branch_of(agent);
    let mut header = header_bar("changes-header").child(avatar::agent(app, agent, 26.0)).child(
        col()
            .gap(1.0)
            .grow(1.0)
            .shrink()
            .child(text(format!("{name}'s changes")).font(k.ty.ui_medium).color(k.c.text_base))
            .child(
                text(branch.as_ref().map_or_else(String::new, |b| format!("{} \u{2192} {}", b.name, b.base)))
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            ),
    );
    if let Some(branch) = &branch {
        header = header.child(chat::branch_pill(branch, k));
    }
    header = header.child(
        Button::new("Back")
            .variant(ButtonVariant::GhostMuted)
            .on_press(move |s: &mut App| s.open_agent(agent))
            .build(k)
            .key("changes-back"),
    );

    let mut body = col().key("changes").w_full().max_w(920.0).gap(10.0).padding(20.0);
    if app.core.place().can_manage() {
        body = body.child(actions(app, &name, branch.as_ref().map_or("main", |b| b.base.as_str()), k));
    }
    if let Some(error) = &view.error {
        let mut line = row().w_full().gap(10.0).center_y().child(
            text(error.clone()).key("changes-error").font(k.ty.ui).color(k.c.danger.fg).wrap().grow(1.0).shrink(),
        );
        if view.conflict {
            line = line.child(
                Button::new(format!("Ask {name} to rebase"))
                    .on_press(App::ask_to_rebase)
                    .build(k)
                    .key("changes-rebase"),
            );
        }
        body = body.child(line);
    }
    match &view.files {
        Err(error) => body = body.child(text(error.clone()).font(k.ty.ui).color(k.c.text_muted).wrap().w_full()),
        Ok(files) if files.is_empty() => {
            body = body.child(
                text(format!("No changes yet. What {name} changes on its branch shows here."))
                    .key("changes-empty")
                    .font(k.ty.ui)
                    .color(k.c.text_muted),
            );
        }
        Ok(files) => {
            // A key of its own for this pane's diffs, apart from any message's.
            let key = MessageId(i64::MIN + agent.0);
            for (i, edit) in files.iter().enumerate() {
                body = body.child(diff::view(app, key, i, edit, None, k));
            }
        }
    }
    col().key("changes-pane").w_full().grow(1.0).min_h(0.0).child(header).child(separator(k)).child(
        row()
            .w_full()
            .justify_center()
            .items_start()
            .child(body)
            .scroll(ScrollSpec { stick_bottom: false })
            .grow(1.0)
            .min_h(0.0),
    )
}

/// Merge into the base, open a pull request, discard; the last two ask first.
fn actions(app: &App, name: &str, base: &str, k: &Kit) -> El {
    let confirm = app.changes.as_ref().and_then(|c| c.confirm);
    let question = match confirm {
        Some(BranchAction::Discard) => Some(format!("Throw away all of {name}'s changes? This can't be undone.")),
        Some(BranchAction::PullRequest) => {
            Some(format!("Push {name}'s branch to your remote and open a pull request on GitHub?"))
        }
        _ => None,
    };
    if let (Some(question), Some(action)) = (question, confirm) {
        let (label, variant) = match action {
            BranchAction::Discard => ("Discard", ButtonVariant::Danger),
            _ => ("Push and open", ButtonVariant::Submit),
        };
        return row()
            .key("changes-confirm")
            .w_full()
            .gap(10.0)
            .center_y()
            .child(text(question).font(k.ty.ui).color(k.c.text_base).wrap().grow(1.0).shrink())
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(App::cancel_branch_action)
                    .build(k)
                    .key("changes-cancel"),
            )
            .child(
                Button::new(label)
                    .variant(variant)
                    .on_press(move |s: &mut App| s.branch_action(action))
                    .build(k)
                    .key("changes-confirm-yes"),
            );
    }
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            Button::new(format!("Merge into {base}"))
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut App| s.branch_action(BranchAction::Merge))
                .build(k)
                .key("changes-merge"),
        )
        .child(
            Button::new("Open a pull request")
                .on_press(|s: &mut App| s.branch_action(BranchAction::PullRequest))
                .build(k)
                .key("changes-pr"),
        )
        .child(spacer())
        .child(
            Button::new("Discard")
                .variant(ButtonVariant::GhostMuted)
                .on_press(|s: &mut App| s.branch_action(BranchAction::Discard))
                .build(k)
                .key("changes-discard"),
        )
}
