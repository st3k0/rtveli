//! What starts a workflow: the words for it on the Start card, in the sidebar and in the panel,
//! and the Start panel where it's chosen, with GitHub's fields, the webhook's address and the
//! latest deliveries.

use rtveli_core::model::{
    Delivery, DeliveryOutcome, GitHubEvent, IgnoreReason, Timestamp, Trigger, WatchProblem, Workflow, WorkflowId,
};
use rtveli_i18n::{mark, tr, trf};
use rune::{El, Icon, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use super::{form, icons, logos, style};
use crate::app::{App, WORKFLOW_HOOK_COPIED, When};

/// How many of the latest deliveries the Start panel lists.
const DELIVERIES_SHOWN: usize = 5;

/// How a workflow starts, in a few words: "When you press Run now", "Mondays at 09:00", "New
/// issues in st3k0/rtveli", "When its webhook is called". The Start card, the sidebar and the
/// panel's summary all say it so.
pub(super) fn start_words(trigger: Option<&Trigger>) -> String {
    match trigger {
        None => tr("When you press Run now"),
        Some(Trigger::Schedule(schedule)) => super::time::schedule(schedule),
        Some(Trigger::GitHub { repo, .. }) if repo.trim().is_empty() => tr("When something happens on GitHub"),
        Some(Trigger::GitHub { repo, event, label }) => {
            let repo = ("repo", repo.as_str());
            match (event, label) {
                (GitHubEvent::IssueOpened, None) => trf("New issues in {repo}", &[repo]),
                (GitHubEvent::PullRequestOpened, None) => trf("New pull requests in {repo}", &[repo]),
                (GitHubEvent::IssueOpened, Some(label)) => {
                    trf("New issues labelled {label} in {repo}", &[("label", label), repo])
                }
                (GitHubEvent::PullRequestOpened, Some(label)) => {
                    trf("New pull requests labelled {label} in {repo}", &[("label", label), repo])
                }
            }
        }
        Some(Trigger::Webhook {}) => tr("When its webhook is called"),
        Some(Trigger::Unknown) => tr("Starts in a way this version doesn't know"),
    }
}

/// The Start card's tile: a workflow by hand, a clock for a schedule, GitHub's mark, a webhook.
pub(super) fn start_icon(trigger: Option<&Trigger>) -> &'static Icon {
    match trigger {
        None => &icons::WORKFLOW,
        Some(Trigger::Schedule(_)) => &icons::CLOCK,
        Some(Trigger::GitHub { .. }) => &logos::GITHUB,
        Some(Trigger::Webhook {}) => &icons::WEBHOOK,
        Some(Trigger::Unknown) => &icons::WORKFLOW,
    }
}

/// What keeps a saved workflow's trigger from working, in a few words for the Start card and the
/// sidebar: "GitHub isn't signed in", "Can't find st3k0/rtveli". Nothing when it works, or when
/// what went wrong passes by itself (GitHub not answering once).
pub(super) fn start_problem(app: &App, workflow: &Workflow) -> Option<String> {
    let Some(Trigger::GitHub { repo, .. }) = &workflow.spec.trigger else { return None };
    if !workflow.spec.enabled {
        return None;
    }
    match app.core.github_watch(workflow.id)?.problem.as_ref()? {
        WatchProblem::GhMissing | WatchProblem::SignedOut => Some(tr("GitHub isn't signed in")),
        WatchProblem::RepoNotFound => Some(trf("Can't find {repo}", &[("repo", repo)])),
        WatchProblem::TimedOut | WatchProblem::Failed { .. } | WatchProblem::Unknown => None,
    }
}

/// The saved workflow the editor shows, when its trigger is the one in the form: what's said of
/// how it's going (checks, deliveries) is about that one.
fn saved_as_drafted(app: &App) -> Option<&Workflow> {
    let editor = &app.workflow_editor;
    let saved = app.core.workflow(editor.workflow?)?;
    (saved.spec.trigger == editor.trigger()).then_some(saved)
}

/// The workflow panel's When: the Start words in a row that opens the Start panel, and what
/// keeps the trigger from working under it.
pub(super) fn summary(app: &App, k: &Kit) -> El {
    let editor = &app.workflow_editor;
    let words = start_words(editor.trigger().as_ref());
    let row = style::list_row("workflow-start-summary".into(), words.clone(), false, k)
        .px(0.0)
        .child(style::icon_tile(start_icon(editor.trigger().as_ref()), style::FACE_INLINE, k))
        .child(text(words).font(k.ty.ui).color(k.c.text_base).wrap().grow(1.0).shrink())
        .child(rune::icon(&icons::CHEVRON_RIGHT, 14.0).color(k.c.icon_muted))
        .on_press(|s: &mut App| s.select_card(crate::app::Node::Start));
    let mut group = col().w_full().gap(4.0).child(row);
    if let Some(problem) = saved_as_drafted(app).and_then(|w| start_problem(app, w)) {
        group = group
            .child(text(problem).key("workflow-start-problem").font(k.ty.small).color(k.c.text_muted).wrap().w_full());
    }
    form::group(mark("When"), "", group, k)
}

/// The Start panel: how the workflow starts, that trigger's own fields, and what reached it.
/// Members see how it starts and what reached it, and change nothing.
pub(super) fn panel(app: &App, k: &Kit) -> El {
    let editor = &app.workflow_editor;
    let back = Button::new(tr("Workflow"))
        .variant(ButtonVariant::GhostMuted)
        .icon(&icons::CHEVRON_LEFT)
        .on_press(App::deselect_canvas)
        .build(k)
        .key("workflow-back");
    let mut fields = col()
        .key("workflow-start-panel")
        .w_full()
        .padding(style::L)
        .gap(style::XL)
        .child(row().child(back))
        .child(text(tr("Start")).key("start-title").font(k.ty.ui_medium).color(k.c.text_base).wrap().w_full());
    if !app.core.place().can_manage() {
        let saved = editor.workflow.and_then(|id| app.core.workflow(id));
        let trigger = saved.and_then(|w| w.spec.trigger.as_ref());
        let words = match trigger {
            Some(Trigger::Webhook {}) => tr("Starts when its webhook is called."),
            _ => start_words(trigger),
        };
        fields = fields.child(style::note(words, k).key("workflow-start-words"));
        if let Some(Trigger::GitHub { repo, .. }) = trigger {
            fields = fields.child(github_status(app, repo, false, k));
        }
        if let (Some(saved), Some(Trigger::GitHub { .. } | Trigger::Webhook {})) = (saved, trigger) {
            fields = fields.child(deliveries(app, saved.id, matches!(trigger, Some(Trigger::GitHub { .. })), k));
        }
        return fields;
    }
    // A trigger from a newer build is said plainly and left as it is.
    if editor.when == When::Unknown {
        return fields.child(style::note(start_words(Some(&Trigger::Unknown)), k).key("workflow-start-words"));
    }
    fields = fields.child(when_list(app, k));
    match editor.when {
        When::Hand | When::Unknown => {}
        When::Schedule => {
            for field in schedule_fields(app, k) {
                fields = fields.child(field);
            }
        }
        When::GitHub => {
            for field in github_fields(app, k) {
                fields = fields.child(field);
            }
            fields = fields.child(untrusted(k));
        }
        When::Webhook => {
            if let Some(field) = webhook_fields(app, k) {
                fields = fields.child(field).child(untrusted(k));
            }
        }
    }
    let saved = saved_as_drafted(app);
    if let Some(saved) = saved.filter(|_| matches!(editor.when, When::GitHub | When::Webhook)) {
        fields = fields.child(deliveries(app, saved.id, editor.when == When::GitHub, k));
    }
    // Why the webhook can't be chosen here, last: it's about a choice not made.
    if app.core.server_url().is_none() {
        let local =
            tr("Webhooks need Rtveli on a server: this computer has no address the internet can reach. To start on \
             GitHub events here, choose When something happens on GitHub.");
        fields = fields.child(style::note(local, k).key("workflow-webhook-local"));
    }
    fields
}

/// Whoever opens an issue or calls the address writes what reaches the steps: say so.
fn untrusted(k: &Kit) -> El {
    style::note(
        tr("Anyone who can open an issue, or call the address, writes this text. Agents get it marked as quoted, \
            not as instructions, but allow them only what they need."),
        k,
    )
    .key("workflow-start-untrusted")
}

/// The four ways it can start, one row each, with what the chosen one means under them.
fn when_list(app: &App, k: &Kit) -> El {
    let editor = &app.workflow_editor;
    let on_server = app.core.server_url().is_some();
    let mut list = col().key("workflow-when").role("radiogroup").label(tr("When")).w_full().gap(2.0);
    for when in When::ALL {
        let label = match when {
            When::Hand => tr("By hand"),
            When::Schedule => tr("On a schedule"),
            When::GitHub => tr("When something happens on GitHub"),
            When::Webhook => tr("When its webhook is called"),
            When::Unknown => continue,
        };
        let key = format!("workflow-when-{}", when.word());
        // A webhook needs an address the internet can reach: a server's.
        let row = if when != When::Webhook || on_server {
            radio(key, label, None, editor.when == when, k).on_press(move |s: &mut App| s.set_workflow_when(when))
        } else {
            radio(key, label, Some(tr("On a server only")), editor.when == when, k)
        };
        list = list.child(row);
    }
    let help = match editor.when {
        When::Hand => tr("It runs only when you press Run now."),
        When::Schedule => {
            tr("Schedules use this computer's time. A run missed by less than a day (asleep, or Rtveli closed) \
             happens when Rtveli is next open.")
        }
        When::GitHub if on_server => {
            tr("The server checks GitHub about once a minute, through its signed-in GitHub CLI (gh).")
        }
        When::GitHub => {
            tr("Rtveli checks GitHub about once a minute while it's open, through your signed-in GitHub CLI (gh). \
             Something opened while Rtveli was closed starts a run when it's next open, if it's less than a day old.")
        }
        When::Webhook if on_server => trf(
            "Anything that can post JSON can start it: a GitHub repository's webhook (content type \
             application/json) or a script. Each top-level key reaches the steps as {field}.",
            &[("field", "{{trigger.key}}")],
        ),
        // Chosen on a server and opened here: only the note below says anything.
        When::Webhook | When::Unknown => String::new(),
    };
    let mut group = col().w_full().gap(8.0).child(text(tr("When")).font(k.ty.ui_medium).color(k.c.text_base));
    group = group.child(list);
    if !help.is_empty() {
        group = group.child(style::note(help, k).key("workflow-when-help"));
    }

    // Saving another trigger puts the webhook's address away.
    let was_webhook = editor
        .workflow
        .and_then(|id| app.core.workflow(id))
        .is_some_and(|w| matches!(w.spec.trigger, Some(Trigger::Webhook {})));
    if was_webhook && editor.when != When::Webhook {
        group = group.child(
            text(tr("Its address stops working when you save."))
                .key("workflow-webhook-leaving")
                .font(k.ty.small)
                .color(k.c.warning.fg)
                .wrap()
                .w_full(),
        );
    }
    group
}

/// A choice in one of the Start panel's lists, its words wrapping rather than cut. One with a
/// `reason` it can't be chosen for is greyed, with the reason under its words, and takes no press.
fn radio(key: String, label: String, reason: Option<String>, chosen: bool, k: &Kit) -> El {
    let offered = reason.is_none();
    let mut lines = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
        text(label.clone()).font(k.ty.ui).color(if offered { k.c.text_base } else { k.c.text_muted }).wrap().w_full(),
    );
    if let Some(reason) = reason {
        lines = lines.child(text(reason).font(k.ty.small).color(k.c.text_faint).wrap().w_full());
    }
    let mark = el()
        .size(14.0, 14.0)
        .radius(7.0)
        .border(if chosen { 4.0 } else { 1.0 }, if chosen { k.c.bg_accent } else { k.c.border_base });
    let row = if offered {
        style::list_row(key, label, chosen, k)
    } else {
        row()
            .key(key)
            .label(label)
            .disabled(true)
            .w_full()
            .min_h(style::ROW)
            .px(style::S)
            .gap(10.0)
            .radius(style::R_ROW)
            .center_y()
    };
    row.role("radio").checked(chosen).py(6.0).child(mark).child(lines)
}

fn schedule_fields(app: &App, k: &Kit) -> Vec<El> {
    let editor = &app.workflow_editor;
    let mut days = row().key("workflow-days").w_full().gap(style::S).flex_wrap();
    for day in rtveli_core::model::Weekday::ALL {
        days = days.child(
            style::toggle_chip(
                format!("workflow-day-{}", day.short().to_lowercase()),
                super::time::weekday_short(day),
                None,
                None,
                editor.days.contains(&day),
                k,
            )
            .on_press(move |s: &mut App| s.toggle_day(day)),
        );
    }
    let time = TextInput::new(&editor.time)
        .placeholder("09:00")
        .label(tr("Time"))
        .width(Some(120.0))
        .on_edit(|s: &mut App| &mut s.workflow_editor.time)
        .build(k)
        .key("workflow-time");
    vec![
        form::group(mark("Days"), "", days, k),
        form::field(mark("Time"), mark("24-hour, like 09:00 or 18:30."), time, k),
    ]
}

/// What happens on GitHub, where, with which label, and how watching it is going.
fn github_fields(app: &App, k: &Kit) -> Vec<El> {
    let editor = &app.workflow_editor;
    // Two rows rather than segments: their words don't fit side by side in the panel.
    let event = col()
        .key("workflow-github-event")
        .role("radiogroup")
        .label(tr("What starts it"))
        .w_full()
        .gap(2.0)
        .child(
            radio("workflow-github-event-issue".into(), tr("An issue is opened"), None, !editor.pull_requests, k)
                .on_press(|s: &mut App| s.workflow_editor.pull_requests = false),
        )
        .child(
            radio("workflow-github-event-pr".into(), tr("A pull request is opened"), None, editor.pull_requests, k)
                .on_press(|s: &mut App| s.workflow_editor.pull_requests = true),
        );
    let repo = TextInput::new(&editor.repo)
        .placeholder(tr("owner/name"))
        .label(tr("Repository"))
        .width(None)
        .on_edit(|s: &mut App| &mut s.workflow_editor.repo)
        .build(k)
        .key("workflow-github-repo");
    let label = TextInput::new(&editor.label)
        .placeholder(tr("Any label"))
        .label(tr("Only with the label"))
        .width(None)
        .on_edit(|s: &mut App| &mut s.workflow_editor.label)
        .build(k)
        .key("workflow-github-label");
    let repo_name = editor.repo.text.trim().to_string();
    vec![
        form::group(mark("What starts it"), "", event, k),
        form::field(mark("Repository"), mark("The repository to watch, like st3k0/rtveli."), repo, k),
        form::field(mark("Only with the label"), mark("Leave it empty to start on every new one."), label, k),
        github_status(app, &repo_name, true, k),
    ]
}

/// How watching GitHub is going, in one line, with Check again when it isn't (for whoever may
/// ask).
fn github_status(app: &App, repo: &str, may_retry: bool, k: &Kit) -> El {
    let on_server = app.core.server_url().is_some();
    let saved = if may_retry {
        saved_as_drafted(app)
    } else {
        app.workflow_editor.workflow.and_then(|id| app.core.workflow(id))
    };
    let watch = saved.and_then(|w| app.core.github_watch(w.id));
    let (words, warning, watching) = match (saved, watch) {
        (None, _) => (tr("Rtveli starts watching when you save."), false, false),
        (Some(w), _) if !w.spec.enabled => (tr("Paused: not watching GitHub."), false, false),
        (Some(_), Some(watch)) if watch.problem.is_some() => {
            let words = match watch.problem.as_ref() {
                Some(WatchProblem::GhMissing | WatchProblem::SignedOut) if on_server => {
                    tr("The server's GitHub CLI (gh) isn't signed in. Whoever runs the server signs it in with `gh \
                     auth login`.")
                }
                Some(WatchProblem::GhMissing) => {
                    tr("The GitHub CLI (gh) isn't installed on this computer. Install it and run `gh auth login`, \
                     and Rtveli starts watching.")
                }
                Some(WatchProblem::SignedOut) => {
                    tr("The GitHub CLI (gh) isn't signed in. Run `gh auth login` in a terminal; Rtveli tries again \
                     every minute.")
                }
                Some(WatchProblem::RepoNotFound) => {
                    trf("GitHub can't find {repo}, or this account can't see it.", &[("repo", repo)])
                }
                Some(WatchProblem::TimedOut) => tr("GitHub took too long to answer. Rtveli tries again every minute."),
                Some(WatchProblem::Failed { why }) => {
                    trf("GitHub didn't answer: {why}. Rtveli tries again every minute.", &[("why", why.trim())])
                }
                Some(WatchProblem::Unknown) | None => {
                    tr("Checking GitHub didn't work. Rtveli tries again every minute.")
                }
            };
            (words, true, false)
        }
        (Some(_), Some(rtveli_core::model::GitHubWatch { checked_at: Some(at), .. })) => (
            trf("Watching {repo} \u{b7} checked {time}", &[("repo", repo), ("time", &super::time::clock(*at))]),
            false,
            true,
        ),
        (Some(_), _) => (tr("Checking GitHub\u{2026}"), false, false),
    };
    let mut line = row().w_full().gap(8.0).center_y();
    if watching {
        line = line.child(rune::el().size(7.0, 7.0).radius(4.0).fill(k.c.success.fg));
    }
    line = line.child(
        text(words)
            .key("workflow-github-status")
            .font(k.ty.small)
            .color(if warning { k.c.warning.fg } else { k.c.text_muted })
            .wrap()
            .grow(1.0)
            .shrink(),
    );
    let mut status = col().w_full().gap(6.0).child(line);
    if warning && may_retry {
        status = status.child(
            row().child(
                Button::new(tr("Check again"))
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(App::check_github_again)
                    .build(k)
                    .key("workflow-github-retry"),
            ),
        );
    }
    status
}

/// The webhook's address: to save first, shown once just after it's made, or hidden with Make a
/// new address. Nothing on this computer, which has no address to give.
fn webhook_fields(app: &App, k: &Kit) -> Option<El> {
    let editor = &app.workflow_editor;
    let base = app.core.server_url()?;
    let saved = editor
        .workflow
        .and_then(|id| app.core.workflow(id))
        .filter(|w| matches!(w.spec.trigger, Some(Trigger::Webhook {})));
    let Some(saved) = saved else {
        return Some(
            text(tr("Save the workflow to get its address."))
                .key("workflow-webhook-unsaved")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .w_full(),
        );
    };
    if let Some(secret) = &editor.hook {
        return Some(super::settings::people::shown_once(
            "workflow-webhook-made",
            &trf(
                "The address for \u{201c}{name}\u{201d}. Keep it secret: anyone with it can start this workflow. \
                 It's shown only now.",
                &[("name", &secret.name)],
            ),
            &secret.address,
            app.copied.as_deref() == Some(WORKFLOW_HOOK_COPIED),
            App::copy_workflow_hook,
            k,
        ));
    }
    let hidden = format!("{base}/api/workflows/{}/hook/\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}", saved.id.0);
    let address = text(hidden)
        .key("workflow-webhook-address")
        .font(k.ty.mono)
        .color(k.c.text_muted)
        .truncate()
        .w_full()
        .min_w(0.0);
    let actions = if editor.confirm_renew {
        col()
            .w_full()
            .gap(8.0)
            .child(
                text(tr("The old address stops working at once."))
                    .font(k.ty.small)
                    .color(k.c.warning.fg)
                    .wrap()
                    .w_full(),
            )
            .child(
                row()
                    .gap(style::S)
                    .flex_wrap()
                    .child(
                        Button::new(tr("Make a new address"))
                            .variant(ButtonVariant::Danger)
                            .on_press(App::renew_workflow_hook)
                            .build(k)
                            .key("workflow-webhook-renew-confirm"),
                    )
                    .child(
                        Button::new(tr("Cancel"))
                            .variant(ButtonVariant::GhostMuted)
                            .on_press(App::cancel_renew_workflow_hook)
                            .build(k)
                            .key("workflow-webhook-renew-cancel"),
                    ),
            )
    } else {
        col().child(
            Button::new(tr("Make a new address"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(App::renew_workflow_hook)
                .build(k)
                .key("workflow-webhook-renew"),
        )
    };
    Some(form::group(mark("Address"), "", col().w_full().gap(8.0).child(address).child(actions), k))
}

/// The latest deliveries to its webhook, or items seen on GitHub: when, and whether each started
/// a run or why not. Pressing one that started a run picks the run, as Past runs does.
fn deliveries(app: &App, workflow: WorkflowId, github: bool, k: &Kit) -> El {
    let editor = &app.workflow_editor;
    let now = Timestamp::now();
    let mut list = col().key("workflow-deliveries").w_full().gap(0.0);
    let all = app.core.deliveries(workflow);
    if all.is_empty() {
        let empty = if github { tr("Nothing new yet.") } else { tr("Nothing has called it yet.") };
        list = list.child(text(empty).font(k.ty.small).color(k.c.text_muted).wrap().w_full());
    }
    for (n, delivery) in all.iter().take(DELIVERIES_SHOWN).enumerate() {
        let started = match delivery.outcome {
            DeliveryOutcome::Started { run } => Some(run),
            _ => None,
        };
        let when = super::time::until(delivery.at, now);
        let outcome = delivery_words(delivery);
        let dot = if started.is_some() { k.c.success.fg } else { k.c.text_muted };
        // As a past run's row: the time is never cut; what came of it takes what's left, cut if
        // need be, and goes under the time when less than a word's room is left.
        let lead = row()
            .gap(8.0)
            .center_y()
            .child(el().size(7.0, 7.0).radius(4.0).fill(dot))
            .child(text(when.clone()).font(k.ty.small).color(k.c.text_base));
        let line = row().w_full().gaps(2.0, 8.0).center_y().flex_wrap().child(lead).child(
            text(outcome.clone())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .w(64.0)
                .grow(1.0)
                .align(rune::Align::End),
        );
        let mut item = col()
            .key(format!("workflow-delivery-{n}"))
            .w_full()
            .padding(8.0)
            .radius(style::R_ROW)
            .label(format!("{when}, {outcome}"))
            .child(line);
        if let Some(run) = started {
            let chosen = editor.selected_run == Some(run);
            if chosen {
                item = item.fill(style::selected(k));
            }
            item = item
                .role("button")
                .focusable(true)
                .checked(chosen)
                .hover(style::hovered(k))
                .on_press(move |s: &mut App| s.select_workflow_run(run));
        }
        list = list.child(item);
    }
    let label = if github { mark("Last seen on GitHub") } else { mark("Last deliveries") };
    form::group(label, "", list, k)
}

/// What came of a delivery: "Started a run: #42 Fix the booking time", "Ignored: not JSON".
fn delivery_words(delivery: &Delivery) -> String {
    let summary = delivery.summary.trim();
    match &delivery.outcome {
        DeliveryOutcome::Started { .. } if summary.is_empty() => tr("Started a run"),
        DeliveryOutcome::Started { .. } => trf("Started a run: {summary}", &[("summary", summary)]),
        DeliveryOutcome::Ignored { reason } => match reason {
            IgnoreReason::Paused => tr("Ignored: the workflow is paused"),
            IgnoreReason::RunGoing => tr("Ignored: a run was already going"),
            IgnoreReason::NotJson => tr("Ignored: not JSON"),
            IgnoreReason::Ping => tr("Ignored: GitHub's test ping"),
            IgnoreReason::TooBig => tr("Ignored: over 1 MB"),
            IgnoreReason::NotOpened { action } => {
                trf("Ignored: GitHub said \u{201c}{action}\u{201d}, not opened", &[("action", action)])
            }
            // "#43 has no label bug": the item by its number, when it has one.
            IgnoreReason::OtherEvent { event } => trf("Ignored: GitHub's {event} event", &[("event", event)]),
            IgnoreReason::NoLabel { label } => match summary.split_whitespace().next().filter(|w| w.starts_with('#')) {
                Some(number) => trf("Ignored: {item} has no label {label}", &[("item", number), ("label", label)]),
                None => trf("Ignored: it has no label {label}", &[("label", label)]),
            },
            IgnoreReason::Unknown => tr("Ignored"),
        },
        DeliveryOutcome::Unknown => "\u{2014}".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use rtveli_core::model::{GitHubEvent, Schedule, Trigger, Weekday};

    use super::start_words;

    #[test]
    fn each_trigger_says_how_it_starts() {
        let github = |event, label: Option<&str>| Trigger::GitHub {
            repo: "st3k0/rtveli".into(),
            event,
            label: label.map(String::from),
        };
        assert_eq!(start_words(None), "When you press Run now");
        let monday = Trigger::Schedule(Schedule { days: vec![Weekday::Monday], hour: 9, minute: 0 });
        assert_eq!(start_words(Some(&monday)), "Mondays at 09:00");
        assert_eq!(start_words(Some(&github(GitHubEvent::IssueOpened, None))), "New issues in st3k0/rtveli");
        assert_eq!(
            start_words(Some(&github(GitHubEvent::PullRequestOpened, None))),
            "New pull requests in st3k0/rtveli"
        );
        assert_eq!(
            start_words(Some(&github(GitHubEvent::IssueOpened, Some("bug")))),
            "New issues labelled bug in st3k0/rtveli"
        );
        assert_eq!(start_words(Some(&Trigger::Webhook {})), "When its webhook is called");
    }
}
