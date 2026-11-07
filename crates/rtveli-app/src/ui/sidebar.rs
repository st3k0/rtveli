//! The agent list.

use rtveli_core::model::Agent;
use rune::{El, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{dot, header_bar, status_color};
use crate::app::{App, Pane};

const WIDTH: f32 = 220.0;

pub fn view(app: &App, k: &Kit) -> El {
    // The header leaves room for the window buttons on the left.
    let header = header_bar("sidebar-header").child(spacer()).child(
        Button::new("New agent").variant(ButtonVariant::Ghost).on_press(App::new_agent).build(k).key("new-agent"),
    );

    let mut list = col().key("agents").w_full().px(8.0).gap(2.0);
    for agent in app.core.agents() {
        let selected = app.selected == Some(agent.id) && app.pane == Pane::Chat;
        list = list.child(agent_row(app, agent, selected, k));
    }
    if app.core.agents().is_empty() {
        list = list.child(text("No agents yet").font(k.ty.small).color(k.c.text_faint).px(8.0).py(6.0));
    }

    col().key("sidebar").w(WIDTH).h_full().fill(k.c.surface_base).child(header).child(list)
}

fn agent_row(app: &App, agent: &Agent, selected: bool, k: &Kit) -> El {
    let id = agent.id;
    let status = app.core.status(id);
    let names = col()
        .gap(1.0)
        .grow(1.0)
        .shrink()
        .child(text(agent.name().to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
        .child(text(agent.spec.provider.label()).font(k.ty.small).color(k.c.text_muted).truncate());
    let row = row()
        .key(format!("agent-{}", id.0))
        .role("button")
        .label(agent.name().to_string())
        .focusable(true)
        .w_full()
        .px(10.0)
        .py(6.0)
        .gap(10.0)
        .center_y()
        .radius(k.radius.md)
        .child(dot(status_color(status, k), 8.0))
        .child(names)
        .on_press(move |s: &mut App| s.select(id));
    if selected { row.fill(k.c.surface_raised) } else { k.interactive(row) }
}
