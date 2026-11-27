//! The Changes pane: what an isolated agent's branch changed since it forked, file by file, with
//! Merge, Open a PR and Discard for those who manage the workspace.

use rtveli_core::model::{AgentId, MessageId};
use rtveli_i18n::{tr, trf};
use rune::{El, ScrollSpec, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit, ScrollBar};

use super::{avatar, chat, diff, header_bar, separator};
use crate::app::{App, BranchAction};

pub fn view(app: &App, k: &Kit) -> El {
    let Some(view) = &app.changes else { return col() };
    let agent = view.agent;
    let name = app.core.agent(agent).map_or_else(|| tr("The agent"), |a| a.name().to_string());
    let branch = app.core.branch_of(agent);
    let mut header = header_bar("changes-header").child(avatar::agent(app, agent, 26.0)).child(
        col()
            .gap(1.0)
            .grow(1.0)
            .shrink()
            .child(text(trf("{name}'s changes", &[("name", &name)])).font(k.ty.ui_medium).color(k.c.text_base))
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
        Button::new(tr("Back"))
            .variant(ButtonVariant::GhostMuted)
            .on_press(move |s: &mut App| s.open_agent(agent))
            .build(k)
            .key("changes-back"),
    );

    let mut body = col().key("changes").w_full().max_w(920.0).gap(10.0).padding(20.0);
    if let Some(pull) = branch.as_ref().and_then(|b| b.pull_request.as_ref()) {
        body = body.child(pull_request(pull, k));
    }
    if app.core.place().can_manage() {
        body = body.child(actions(app, &name, branch.as_ref().map_or("main", |b| b.base.as_str()), k));
    }
    if matches!(&view.files, Ok(files) if !files.is_empty()) {
        body = body.child(review(app, (agent, &name), branch.as_ref(), k));
    }
    if let Some(error) = &view.error {
        let mut line = row().w_full().gap(10.0).center_y().child(
            text(error.clone()).key("changes-error").font(k.ty.ui).color(k.c.danger.fg).wrap().grow(1.0).shrink(),
        );
        if view.conflict {
            line = line.child(
                Button::new(trf("Ask {name} to rebase", &[("name", &name)]))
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
                text(trf("No changes yet. What {name} changes on its branch shows here.", &[("name", &name)]))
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
            .min_h(0.0)
            .scroll_bar(k),
    )
}

/// The branch's pull request, as GitHub last said: open, merged or closed, and its checks.
pub fn pull_request(pull: &rtveli_core::model::PullRequest, k: &Kit) -> El {
    use rtveli_core::model::{Checks, PullState};
    let (line, color) = match (pull.state, pull.checks) {
        (PullState::Merged, _) => (tr("merged"), k.c.success.fg),
        (PullState::Closed, _) => (tr("closed without merging"), k.c.text_muted),
        (PullState::Open, Checks::Failing) => {
            (trf("checks failing: {checks}", &[("checks", &pull.failing.join(", "))]), k.c.danger.fg)
        }
        (PullState::Open, Checks::Pending) => (tr("checks running"), k.c.warning.fg),
        (PullState::Open, Checks::Passing) => (tr("checks pass"), k.c.success.fg),
        (PullState::Open, Checks::None) => (tr("open, no checks yet"), k.c.text_muted),
    };
    let url = pull.url.clone();
    row()
        .key("pull-request")
        .w_full()
        .gap(10.0)
        .padding(12.0)
        .center_y()
        .radius(k.radius.lg)
        .fill(super::style::subtle(k))
        .border(1.0, k.c.border_weak)
        .child(rune::el().size(8.0, 8.0).radius(4.0).fill(color))
        .child(
            text(trf("Pull request #{number}", &[("number", &pull.number.to_string())]))
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(text(line).key("pull-request-state").font(k.ty.small).color(color).wrap().grow(1.0).shrink())
        .child(
            Button::new(tr("Open on GitHub"))
                .variant(ButtonVariant::GhostMuted)
                // In the person's own browser, where they're signed in to GitHub.
                .on_press_tx(move |s: &mut App, tx| s.open_outside(&url, tx))
                .build(k)
                .key("pull-request-open"),
        )
}

/// Where the review stands, and the verdict to give: approve, or ask for changes with a note.
fn review(app: &App, (agent, name): (AgentId, &str), branch: Option<&rtveli_core::BranchState>, k: &Kit) -> El {
    let needs = branch.is_some_and(|b| b.needs_review);
    let (status, color) = match branch.and_then(|b| b.review.as_ref()) {
        Some(r) if r.approved => {
            let said = if r.note.is_empty() {
                trf("{name} approved it as it is", &[("name", &r.by)])
            } else {
                trf("{name} approved it as it is: {note}", &[("name", &r.by), ("note", &r.note)])
            };
            (said, k.c.success.fg)
        }
        Some(r) => (trf("{name} asked for changes: {note}", &[("name", &r.by), ("note", &r.note)]), k.c.warning.fg),
        None if needs => (
            trf("Not reviewed as it is. {name}'s branch merges only once a review approves it.", &[("name", name)]),
            k.c.warning.fg,
        ),
        None => (tr("Not reviewed as it is."), k.c.text_muted),
    };
    let head = row()
        .gap(6.0)
        .center_y()
        .child(text(tr("Review")).font(k.ty.small_medium).color(k.c.text_muted))
        .child(text(status).key("review-status").font(k.ty.small).color(color).wrap().grow(1.0).shrink());
    let card = col()
        .key("review")
        .w_full()
        .gap(8.0)
        .padding(12.0)
        .radius(k.radius.lg)
        .fill(super::style::subtle(k))
        .border(1.0, k.c.border_weak)
        .child(head);
    // A member may not review the branch of an agent only owners may ask.
    if !app.may_ask(agent) {
        return card.child(super::style::owners_only("review-owners-only".into(), name, k));
    }
    let note = rune_kit::TextInput::new(&app.review_note)
        .placeholder(tr("What you found, or what to change"))
        .width(None)
        .on_edit(|s: &mut App| &mut s.review_note)
        .build(k)
        .key("review-note");
    card.child(
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(row().grow(1.0).shrink().child(note))
            .child(
                Button::new(tr("Approve"))
                    .variant(ButtonVariant::Submit)
                    .on_press(|s: &mut App| s.review_branch(true))
                    .build(k)
                    .key("review-approve"),
            )
            .child(
                Button::new(tr("Ask for changes"))
                    .variant(ButtonVariant::Neutral)
                    .on_press(|s: &mut App| s.review_branch(false))
                    .build(k)
                    .key("review-changes"),
            ),
    )
}

/// Merge into the base, open a pull request, discard; the last two ask first.
fn actions(app: &App, name: &str, base: &str, k: &Kit) -> El {
    let confirm = app.changes.as_ref().and_then(|c| c.confirm);
    let question = match confirm {
        Some(BranchAction::Discard) => {
            Some(trf("Throw away all of {name}'s changes? This can't be undone.", &[("name", name)]))
        }
        Some(BranchAction::PullRequest) => {
            Some(trf("Push {name}'s branch to your remote and open a pull request on GitHub?", &[("name", name)]))
        }
        _ => None,
    };
    if let (Some(question), Some(action)) = (question, confirm) {
        let (label, variant) = match action {
            BranchAction::Discard => (tr("Discard"), ButtonVariant::Danger),
            _ => (tr("Push and open"), ButtonVariant::Submit),
        };
        return row()
            .key("changes-confirm")
            .w_full()
            .gap(10.0)
            .center_y()
            .child(text(question).font(k.ty.ui).color(k.c.text_base).wrap().grow(1.0).shrink())
            .child(
                Button::new(tr("Cancel"))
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
        .child({
            // Waiting on a review, it can't merge yet.
            let branch = app.changes.as_ref().and_then(|c| app.core.branch_of(c.agent));
            let waiting =
                branch.as_ref().is_some_and(|b| b.needs_review && !b.review.as_ref().is_some_and(|r| r.approved));
            Button::new(trf("Merge into {branch}", &[("branch", base)]))
                .variant(ButtonVariant::Submit)
                .disabled(waiting)
                .help(if waiting { tr("Needs an approved review first") } else { String::new() })
                .on_press(|s: &mut App| s.branch_action(BranchAction::Merge))
                .build(k)
                .key("changes-merge")
        })
        .child(
            Button::new(tr("Open a pull request"))
                .on_press(|s: &mut App| s.branch_action(BranchAction::PullRequest))
                .build(k)
                .key("changes-pr"),
        )
        .child(spacer())
        .child(
            Button::new(tr("Discard"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(|s: &mut App| s.branch_action(BranchAction::Discard))
                .build(k)
                .key("changes-discard"),
        )
}
