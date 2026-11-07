//! The sidebar: the workspace, a search, channels, workflows and agents (each with what happened
//! last), and who you are.

use rtveli_core::Place;
use rtveli_core::model::{Agent, Channel, ChannelId, ChannelKind, RunStatus, Timestamp, Workflow};
use rune::{Color, El, ScrollSpec, col, el, oklch, row, spacer, text};
use rune_kit::glyphs::{SEARCH, SPARKLE};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use super::{avatar, header_bar, time};
use crate::app::{App, Pane, short_label};

const WIDTH: f32 = 264.0;
/// Room for the macOS window buttons, which sit over the header's left end.
const WINDOW_BUTTONS: f32 = 64.0;

pub fn view(app: &App, k: &Kit) -> El {
    let place = app.core.place();
    let manage = place.can_manage();
    let query = app.search.text.trim().to_lowercase();
    let matches = |name: &str| query.is_empty() || name.to_lowercase().contains(&query);
    let now = Timestamp::now();

    let mut list = col().key("sidebar-list").w_full().px(8.0).pb(12.0).gap(1.0);
    let groups: Vec<&Channel> = app
        .core
        .channels()
        .iter()
        .filter(|c| c.kind == ChannelKind::Group && (matches(c.name()) || matches(&c.spec.topic)))
        .collect();
    list = list.child(section("Channels", "new-channel", manage.then_some(App::new_channel), k));
    for channel in &groups {
        list = list.child(channel_row(app, channel, now, k));
    }
    if groups.is_empty() && query.is_empty() {
        list = list.child(empty("Channels let agents work together.", k));
    }
    let workflows: Vec<&Workflow> = app.core.workflows().iter().filter(|w| matches(w.name())).collect();
    if !workflows.is_empty() || query.is_empty() {
        list = list.child(section("Workflows", "new-workflow", manage.then_some(App::new_workflow), k));
    }
    for workflow in &workflows {
        list = list.child(workflow_row(app, workflow, k));
    }
    if workflows.is_empty() && query.is_empty() {
        list = list.child(empty("Workflows run steps on a schedule.", k));
    }
    let agents: Vec<&Agent> = app.core.agents().iter().filter(|a| matches(a.name())).collect();
    list = list.child(section("Agents", "new-agent", manage.then_some(App::new_agent), k));
    for agent in &agents {
        list = list.child(agent_row(app, agent, now, k));
    }
    if agents.is_empty() && query.is_empty() {
        list = list.child(empty("No agents yet.", k));
    }
    if !query.is_empty() && groups.is_empty() && workflows.is_empty() && agents.is_empty() {
        list = list.child(empty("Nothing matches.", k));
    }

    col()
        .key("sidebar")
        .w(WIDTH)
        .h_full()
        .fill(k.c.surface_base)
        .child(header(app, &place, k))
        .child(search(app, k))
        .child(list.scroll(ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0))
        .child(footer(app, &place, k))
}

/// The workspace's name, clear of the window buttons, and Stop all while anything works.
fn header(app: &App, place: &Place, k: &Kit) -> El {
    let (name, under) = match place {
        Place::Here => ("Rtveli", "This computer".to_string()),
        Place::Server { address, .. } => ("Rtveli", address.clone()),
    };
    let mut bar = header_bar("sidebar-header").pl(WINDOW_BUTTONS + 12.0).child(
        row().gap(8.0).center_y().grow(1.0).shrink().child(logo(22.0, k)).child(
            col()
                .shrink()
                .child(text(name).font(k.ty.ui_medium).color(k.c.text_base))
                .child(text(under).font(k.ty.text_xsmall).color(k.c.text_muted).truncate()),
        ),
    );
    if app.core.any_busy() {
        bar = bar.child(
            Button::new("Stop all").variant(ButtonVariant::GhostMuted).on_press(App::stop_all).build(k).key("stop-all"),
        );
    }
    bar
}

/// Rtveli's mark: a grape-coloured tile.
pub fn logo(size: f32, k: &Kit) -> El {
    let mut style = k.ty.ui_medium;
    style.size = (size * 0.55).round();
    style.weight = 700.0;
    row()
        .size(size, size)
        .radius(size * 0.3)
        .linear_gradient(135.0, [(0.0, oklch(0.6, 0.16, 320.0)), (1.0, oklch(0.5, 0.17, 290.0))])
        .center()
        .child(text("R").font(style).color(Color::WHITE))
}

fn search(app: &App, k: &Kit) -> El {
    let mut field = TextInput::new(&app.search).placeholder("Search").leading_icon(&SEARCH);
    if !app.search.text.is_empty() {
        field = field.clear_button();
    }
    let field = field.width(None).on_edit(|s: &mut App| &mut s.search).build(k).key("search");
    row().w_full().px(12.0).pb(8.0).child(field)
}

/// Where you are, and the way to the other place.
fn footer(app: &App, place: &Place, k: &Kit) -> El {
    let foot = row().key("sidebar-footer").w_full().px(12.0).py(10.0).gap(10.0).center_y();
    match place {
        Place::Here if app.places.is_none() => foot,
        Place::Here => {
            foot.child(avatar::you(26.0, k))
                .child(
                    col().grow(1.0).shrink().child(text("You").font(k.ty.ui_medium).color(k.c.text_base)).child(
                        text("Agents run on this computer").font(k.ty.text_xsmall).color(k.c.text_muted).truncate(),
                    ),
                )
                .child(
                    Button::new("Connect…")
                        .variant(ButtonVariant::GhostMuted)
                        .help("Connect to a team's server")
                        .on_press(App::open_connect)
                        .build(k)
                        .key("open-connect"),
                )
        }
        Place::Server { address, me, .. } => foot
            .child(avatar::person(me.id, &me.name, 26.0, k))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .child(text(me.name.clone()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
                    .child(
                        text(format!("on {address}"))
                            .key("server")
                            .font(k.ty.text_xsmall)
                            .color(k.c.text_muted)
                            .truncate(),
                    ),
            )
            .child(
                Button::new("Disconnect")
                    .variant(ButtonVariant::GhostMuted)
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

/// A channel's two lines: its name and when it last moved, then what was said last.
fn channel_row(app: &App, channel: &Channel, now: Timestamp, k: &Kit) -> El {
    let id = channel.id;
    let members: Vec<&Agent> = channel.spec.members.iter().filter_map(|&a| app.core.agent(a)).collect();
    let marker = if !app.core.permissions(id).is_empty() || waits_for_approval(app, id) {
        Some(k.c.warning.fg)
    } else if !app.core.busy(id).is_empty() {
        Some(k.c.info.fg)
    } else {
        None
    };
    let preview = preview_line(app, id);
    let when = app.core.preview(id).map(|p| time::short(p.at, now));
    item(format!("channel-{}", id.0), channel.name(), app, Some(id), k)
        .child(cluster(&members, k))
        .child(lines(&format!("# {}", channel.name()), None, when, preview, marker, k))
        .on_press(move |s: &mut App| s.open_channel(id))
}

/// Up to two members' tiles, overlapping, or a # when there are none.
fn cluster(members: &[&Agent], k: &Kit) -> El {
    let ring = k.c.surface_base;
    match members {
        [] => row()
            .size(32.0, 32.0)
            .radius(10.0)
            .fill(k.c.surface_raised)
            .center()
            .child(text("#").font(k.ty.ui_medium).color(k.c.text_muted)),
        [only] => avatar::agent(only.id, only.name(), 32.0, k),
        [first, second, ..] => {
            el().size(32.0, 32.0).child(avatar::agent(first.id, first.name(), 22.0, k).absolute(0.0, 0.0)).child(
                row()
                    .radius(8.0)
                    .border(2.0, ring)
                    .child(avatar::agent(second.id, second.name(), 22.0, k))
                    .absolute(8.0, 8.0),
            )
        }
    }
}

fn workflow_row(app: &App, workflow: &Workflow, k: &Kit) -> El {
    let id = workflow.id;
    let (marker, line) = match app.core.active_run(id).map(|r| r.status) {
        Some(RunStatus::AwaitingApproval) => (Some(k.c.warning.fg), "Waiting for approval".to_string()),
        Some(_) => (Some(k.c.info.fg), "Running".to_string()),
        None => {
            let when = match &workflow.spec.schedule {
                Some(_) if !workflow.spec.enabled => "Paused".to_string(),
                Some(schedule) => schedule.describe(),
                None => "By hand".to_string(),
            };
            (None, when)
        }
    };
    let tile = row()
        .size(32.0, 32.0)
        .radius(10.0)
        .fill(k.c.surface_raised)
        .center()
        .child(rune::icon(&SPARKLE, 16.0).color(k.c.text_muted));
    let selected = app.pane == Pane::WorkflowEditor && app.workflow_editor.workflow == Some(id);
    let row = base_row(format!("workflow-{}", id.0), workflow.name(), k)
        .child(tile)
        .child(lines(workflow.name(), None, None, line, marker, k))
        .on_press(move |s: &mut App| s.edit_workflow(id));
    if selected { row.fill(k.c.surface_raised) } else { k.interactive(row) }
}

fn agent_row(app: &App, agent: &Agent, now: Timestamp, k: &Kit) -> El {
    let id = agent.id;
    let status = app.core.agent_status(id);
    let channel = app.core.direct_channel(id);
    let kind = app.core.active_provider(id).map(|p| short_label(p.kind()));
    let preview = channel.map(|c| preview_line(app, c)).filter(|p| !p.is_empty());
    let role = agent.role();
    let line = preview.unwrap_or_else(|| if role.is_empty() { "No messages yet".into() } else { role.to_string() });
    let when = channel.and_then(|c| app.core.preview(c)).map(|p| time::short(p.at, now));
    let marker = if status.is_busy() { Some(k.c.info.fg) } else { None };
    item(format!("agent-{}", id.0), agent.name(), app, channel, k)
        .child(avatar::agent_with_status(id, agent.name(), status, 32.0, k.c.surface_base, k))
        .child(lines(agent.name(), kind, when, line, marker, k))
        .on_press(move |s: &mut App| s.open_agent(id))
}

/// "Ada: Fixed, and handed the review to Linus." for a channel's latest entry.
fn preview_line(app: &App, channel: ChannelId) -> String {
    let Some(preview) = app.core.preview(channel) else { return String::new() };
    let me = app.core.place().me().map(|p| p.id);
    let who = match &preview.author {
        rtveli_core::model::Author::User => Some("You".to_string()),
        rtveli_core::model::Author::Person(p) if Some(p.id) == me => Some("You".to_string()),
        rtveli_core::model::Author::Person(p) => Some(p.name.clone()),
        rtveli_core::model::Author::Agent(a) => Some(a.name.clone()),
        rtveli_core::model::Author::System => None,
    };
    match who {
        Some(who) => format!("{who}: {}", preview.text),
        None => preview.text,
    }
}

fn waits_for_approval(app: &App, channel: ChannelId) -> bool {
    app.core.workflows().iter().any(|w| {
        w.spec.channel == channel && app.core.active_run(w.id).is_some_and(|r| r.status == RunStatus::AwaitingApproval)
    })
}

/// A row's text: the name (with a tag) and a time, then a muted line with a dot when something
/// is going on.
fn lines(name: &str, tag: Option<&str>, when: Option<String>, line: String, marker: Option<Color>, k: &Kit) -> El {
    let mut top = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(text(name.to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink());
    if let Some(tag) = tag {
        top = top.child(
            text(tag.to_string())
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .px(5.0)
                .py(1.0)
                .radius(k.radius.sm)
                .fill(k.c.surface_raised)
                .truncate(),
        );
    }
    top = top.child(spacer());
    if let Some(when) = when {
        top = top.child(text(when).font(k.ty.text_xsmall).color(k.c.text_faint));
    }
    let mut bottom = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(text(line).font(k.ty.small).color(k.c.text_muted).truncate().shrink().grow(1.0));
    if let Some(color) = marker {
        bottom = bottom.child(super::dot(color, 7.0));
    }
    col().gap(2.0).grow(1.0).shrink().min_w(0.0).child(top).child(bottom)
}

fn base_row(key: String, label: &str, k: &Kit) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .w_full()
        .min_h(48.0)
        .px(8.0)
        .py(6.0)
        .gap(10.0)
        .center_y()
        .radius(k.radius.lg)
}

/// A selectable sidebar row; `channel` is what it opens.
fn item(key: String, label: &str, app: &App, channel: Option<ChannelId>, k: &Kit) -> El {
    let selected = channel.is_some() && app.selected == channel && app.pane == Pane::Chat;
    let row = base_row(key, label, k);
    if selected { row.fill(k.c.surface_raised) } else { k.interactive(row) }
}
