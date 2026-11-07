//! Channels and agents.

use rtveli_core::model::{Agent, Channel, ChannelKind};
use rtveli_core::{Place, Status};
use rune::{El, ScrollSpec, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{dot, header_bar, status_color};
use crate::app::{App, Pane};

const WIDTH: f32 = 230.0;

pub fn view(app: &App, k: &Kit) -> El {
    let place = app.core.place();
    let manage = place.can_manage();
    let mut header = header_bar("sidebar-header").child(spacer());
    if app.core.any_busy() {
        header = header.child(
            Button::new("Stop all").variant(ButtonVariant::Ghost).on_press(App::stop_all).build(k).key("stop-all"),
        );
    }

    let groups: Vec<&Channel> = app.core.channels().iter().filter(|c| c.kind == ChannelKind::Group).collect();
    let mut list = col().key("sidebar-list").w_full().px(8.0).pb(12.0).gap(2.0);
    list = list.child(section("Channels", "new-channel", manage.then_some(App::new_channel), k));
    for channel in &groups {
        list = list.child(channel_row(app, channel, k));
    }
    if groups.is_empty() {
        list = list.child(empty("Channels let agents work together.", k));
    }
    list = list.child(section("Workflows", "new-workflow", manage.then_some(App::new_workflow), k));
    for workflow in app.core.workflows() {
        list = list.child(workflow_row(app, workflow, k));
    }
    if app.core.workflows().is_empty() {
        list = list.child(empty("Workflows run steps on a schedule.", k));
    }
    list = list.child(section("Agents", "new-agent", manage.then_some(App::new_agent), k));
    for agent in app.core.agents() {
        list = list.child(agent_row(app, agent, k));
    }
    if app.core.agents().is_empty() {
        list = list.child(empty("No agents yet.", k));
    }

    col()
        .key("sidebar")
        .w(WIDTH)
        .h_full()
        .fill(k.c.surface_base)
        .child(header)
        .child(list.scroll(ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0))
        .child(footer(app, &place, k))
}

/// Where the workspace lives, and the way to the other place.
fn footer(app: &App, place: &Place, k: &Kit) -> El {
    let foot = col().key("sidebar-footer").w_full().px(16.0).py(12.0).gap(6.0);
    match place {
        Place::Here if app.places.is_none() => foot,
        Place::Here => foot.child(
            Button::new("Connect to a server…")
                .variant(ButtonVariant::Ghost)
                .on_press(App::open_connect)
                .build(k)
                .key("open-connect"),
        ),
        Place::Server { address, me, .. } => foot
            .child(
                text(format!("{} on {address}", me.name))
                    .key("server")
                    .font(k.ty.small_medium)
                    .color(k.c.text_muted)
                    .truncate(),
            )
            .child(
                Button::new("Disconnect")
                    .variant(ButtonVariant::Ghost)
                    .help("Back to this computer's agents")
                    .on_press(App::disconnect)
                    .build(k)
                    .key("disconnect"),
            ),
    }
}

/// A section title, with a + for those who may add to it.
fn section(title: &str, key: &str, add: Option<fn(&mut App)>, k: &Kit) -> El {
    let row = row()
        .w_full()
        .pt(14.0)
        .pb(4.0)
        .pl(10.0)
        .min_h(28.0)
        .center_y()
        .child(text(title.to_string()).font(k.ty.small_medium).color(k.c.text_muted))
        .child(spacer());
    let Some(add) = add else { return row };
    row.child(
        Button::new("+")
            .variant(ButtonVariant::GhostMuted)
            .help(format!("New {}", title.to_lowercase().trim_end_matches('s')))
            .on_press(add)
            .build(k)
            .key(key.to_string()),
    )
}

fn empty(note: &str, k: &Kit) -> El {
    text(note.to_string()).font(k.ty.small).color(k.c.text_faint).px(10.0).py(4.0).wrap().w_full()
}

fn channel_row(app: &App, channel: &Channel, k: &Kit) -> El {
    let id = channel.id;
    let busy = !app.core.busy(id).is_empty();
    let asking = !app.core.permissions(id).is_empty();
    let marker = if asking {
        dot(k.c.warning.fg, 7.0)
    } else if busy {
        dot(k.c.info.fg, 7.0)
    } else {
        text("#").font(k.ty.ui_medium).color(k.c.text_muted).w(8.0)
    };
    item(format!("channel-{}", id.0), channel.name(), app, Some(id), k)
        .child(marker)
        .child(text(channel.name().to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink())
        .on_press(move |s: &mut App| s.open_channel(id))
}

fn workflow_row(app: &App, workflow: &rtveli_core::model::Workflow, k: &Kit) -> El {
    use rtveli_core::model::RunStatus;
    let id = workflow.id;
    let (marker, line) = match app.core.active_run(id).map(|r| r.status) {
        Some(RunStatus::AwaitingApproval) => (k.c.warning.fg, "Waiting for your approval".to_string()),
        Some(_) => (k.c.info.fg, "Running".to_string()),
        None => {
            let when = match &workflow.spec.schedule {
                Some(_) if !workflow.spec.enabled => "Paused".to_string(),
                Some(schedule) => schedule.describe(),
                None => "By hand".to_string(),
            };
            (k.c.text_faint, when)
        }
    };
    let names = col()
        .gap(1.0)
        .grow(1.0)
        .shrink()
        .child(text(workflow.name().to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
        .child(text(line).font(k.ty.small).color(k.c.text_muted).truncate());
    let selected = app.pane == Pane::WorkflowEditor && app.workflow_editor.workflow == Some(id);
    let row = row()
        .key(format!("workflow-{}", id.0))
        .role("button")
        .label(workflow.name().to_string())
        .focusable(true)
        .w_full()
        .min_h(32.0)
        .px(10.0)
        .py(5.0)
        .gap(10.0)
        .center_y()
        .radius(k.radius.md)
        .child(dot(marker, 8.0))
        .child(names)
        .on_press(move |s: &mut App| s.edit_workflow(id));
    if selected { row.fill(k.c.surface_raised) } else { k.interactive(row) }
}

fn agent_row(app: &App, agent: &Agent, k: &Kit) -> El {
    let id = agent.id;
    let status = app.core.agent_status(id);
    let channel = app.core.direct_channel(id);
    let names = col()
        .gap(1.0)
        .grow(1.0)
        .shrink()
        .child(text(agent.name().to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
        .child(text(super::chat::provider_line(app, id)).font(k.ty.small).color(k.c.text_muted).truncate());
    let color = if status == Status::Idle { k.c.text_faint } else { status_color(status, k) };
    item(format!("agent-{}", id.0), agent.name(), app, channel, k)
        .child(dot(color, 8.0))
        .child(names)
        .on_press(move |s: &mut App| s.open_agent(id))
}

/// A selectable sidebar row; `channel` is what it opens.
fn item(key: String, label: &str, app: &App, channel: Option<rtveli_core::model::ChannelId>, k: &Kit) -> El {
    let selected = channel.is_some() && app.selected == channel && app.pane == Pane::Chat;
    let row = row()
        .key(key)
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .w_full()
        .min_h(32.0)
        .px(10.0)
        .py(5.0)
        .gap(10.0)
        .center_y()
        .radius(k.radius.md);
    if selected { row.fill(k.c.surface_raised) } else { k.interactive(row) }
}
