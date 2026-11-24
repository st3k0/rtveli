//! The workflow's canvas: Start and the step cards, the lines that chain them, the palette that
//! adds steps and the zoom controls, over a field of dots.

use rtveli_core::model::Schedule;
use rtveli_i18n::tr;
use rune::{Color, Cx, El, LineCap, Shape, canvas, col, el, icon, row, spacer, text};
use rune_kit::Kit;

use super::{avatar, icons, style};
use crate::app::workflow_canvas::{Camera, GRID, STEP_H, STEP_W, curve};
use crate::app::{App, CanvasDrag, Node, Selected, StepType, WorkflowEditor, parse_time};

/// Dots this far apart at 100%, every second one below 60%.
const DOTS: f32 = 2.0 * GRID;
const PORT: f32 = 10.0;
const PORT_HIT: f32 = 24.0;
/// The arrow at a line's end: its length and width.
const ARROW: [f32; 2] = [8.0, 7.0];

/// What the camera shows this frame.
struct Shown {
    offset: [f32; 2],
    zoom: f32,
    size: [f32; 2],
    /// Not yet the camera's own (see `shown`): drawn at fixed values, not its live ones.
    fixed: bool,
}

/// The camera, or on the frame a workflow opens, before the canvas has reported its size, the
/// cards framed in the size layout gives it, as `App::canvas_drawn` frames them next: the
/// first frame shows them framed.
fn shown(editor: &WorkflowEditor, cx: &Cx<App>) -> Shown {
    let camera = &editor.camera;
    let first = camera.size == [0.0, 0.0];
    match cx.layout_size("workflow-canvas").filter(|_| first).and_then(|size| Some((size, editor.framed(size)?))) {
        Some((size, (offset, zoom))) => Shown { offset, zoom, size, fixed: true },
        None => Shown { offset: camera.offset, zoom: camera.zoom, size: camera.size, fixed: false },
    }
}

pub fn view(app: &App, k: &Kit, cx: &Cx<App>) -> El {
    let editor = &app.workflow_editor;
    let camera = &editor.camera;
    let shown = shown(editor, cx);
    let chain = editor.chain();
    let world = el().key("workflow-world").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let mut world = if shown.fixed {
        let [x, y] = Camera::pan(shown.size, shown.offset, shown.zoom);
        world.offset(x, y).scale(shown.zoom)
    } else {
        world.live_offset(&camera.live_pan).live_scale(&camera.live_zoom)
    }
    .child(lines(editor, k));
    if editor.steps.is_empty() {
        world = world.child(slot(editor, k));
    }
    // Tab goes through the cards in the order they run, loose ones last.
    let mut nodes = vec![Node::Start];
    nodes.extend(chain.iter().map(|&i| Node::Step(i)));
    nodes.extend((0..editor.steps.len()).filter(|i| !chain.contains(i)).map(Node::Step));
    let moving = match editor.drag {
        Some(CanvasDrag::Card { node, .. }) => Some(node),
        _ => None,
    };
    for &node in &nodes {
        let card = match node {
            Node::Start => start_card(app, k),
            Node::Step(i) => step_card(app, i, chain.iter().position(|&c| c == i).map(|n| n + 1), k),
        };
        // The card being moved draws over the others.
        world = world.child(if Some(node) == moving { style::float(card).raise() } else { card });
    }
    for node in nodes {
        world = world.child(out_port(editor, node, k));
        if let Node::Step(i) = node {
            world = world.child(in_port(editor, i, k));
        }
    }
    if let Some(Selected::Line(from)) = editor.selected
        && let Some([x, y]) = editor.line_middle(from)
    {
        world = world.child(line_remove(k).absolute(x - 10.0, y - 10.0));
    }
    if let Some(CanvasDrag::New { kind, at, .. }) = editor.drag {
        let [x, y] = camera.world(at);
        world = world.child(ghost(kind, k).absolute(x - STEP_W / 2.0, y - STEP_H / 2.0).opacity(0.6));
    }
    el().key("workflow-canvas")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .fill(k.c.bg_base)
        .clip_rounded(0.0)
        // It owns its keys: a click anywhere on it focuses it, and a text field's keys never
        // reach it, so Delete in a field edits the field.
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        .child(dots(&shown, k))
        // The palette comes first for Tab and draws over the cards.
        .child(palette(k).absolute(style::M, style::M).raise())
        .child(world)
        .child(zoom(shown.zoom, k).pin(Some(style::M), None, None, Some(style::M)).raise())
        .on_drawn_layout_tx(App::canvas_drawn)
        .on_drag(App::drag_canvas)
        .on_wheel(App::scroll_canvas)
        .on_magnify(App::pinch_canvas)
        .on_key(|s: &mut App, key, _| s.canvas_key(key))
        .on_pointer_move_local(|s: &mut App, p, tx| s.hover_canvas(Some([p.x, p.y]), tx))
        .on_hover_change(|s: &mut App, inside, tx| {
            if !inside {
                s.hover_canvas(None, tx);
            }
        })
}

/// Dots on the grid, drawn where the camera shows them.
fn dots(camera: &Shown, k: &Kit) -> El {
    let every = if camera.zoom < 0.6 { 2.0 * DOTS } else { DOTS };
    let step = every * camera.zoom;
    let [w, h] = camera.size;
    let size = (1.5 * camera.zoom).max(1.0);
    let color = style::tone(k, 0.14);
    let mut shape = Shape::new();
    let first = [camera.offset[0].rem_euclid(step), camera.offset[1].rem_euclid(step)];
    let mut y = first[1];
    while y < h {
        let mut x = first[0];
        while x < w {
            shape = shape.line([x, y], [x, y], size, LineCap::Round, color);
            x += step;
        }
        y += step;
    }
    canvas(shape).key("workflow-dots").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

/// Every line, with its arrow, and the one being drawn.
fn lines(editor: &WorkflowEditor, k: &Kit) -> El {
    let lit = match editor.drag {
        Some(CanvasDrag::New { into, .. }) => into,
        _ => None,
    };
    // Points, colour, and a stroke width or none for a filled arrow.
    let mut strokes: Vec<(Vec<[f32; 2]>, Color, Option<f32>)> = Vec::new();
    for (from, to) in editor.lines() {
        let a = editor.out_port(from);
        let b = editor.in_port(to);
        // The line stops at the arrow's base; the arrow's tip touches the port from above.
        let tip = [b[0], b[1] - PORT / 2.0];
        let base = [tip[0], tip[1] - ARROW[0]];
        let (color, width) = if editor.selected == Some(Selected::Line(from)) {
            (k.c.border_focus, 2.5)
        } else if lit == Some(from) {
            (k.c.border_focus, 1.5)
        } else if editor.hover_line == Some(from) {
            (k.c.text_muted, 1.5)
        } else {
            // `border_strong` is lost among the dots in dark; this reads in both themes.
            (k.c.text_faint, 1.5)
        };
        strokes.push((curve(a, base), color, Some(width)));
        let arrow = vec![tip, [base[0] - ARROW[1] / 2.0, base[1]], [base[0] + ARROW[1] / 2.0, base[1]]];
        strokes.push((arrow, color, None));
    }
    if let Some(CanvasDrag::Line { from, to, .. }) = editor.drag {
        strokes.push((vec![editor.out_port(from), to], k.c.border_focus, Some(1.5)));
    }
    let points = || strokes.iter().flat_map(|(p, _, _)| p.iter());
    let (Some(x0), Some(y0)) = (points().map(|p| p[0]).reduce(f32::min), points().map(|p| p[1]).reduce(f32::min))
    else {
        return el().key("workflow-lines");
    };
    let x1 = points().map(|p| p[0]).fold(x0, f32::max);
    let y1 = points().map(|p| p[1]).fold(y0, f32::max);
    let pad = 4.0;
    let shift = |p: &[f32; 2]| [p[0] - x0 + pad, p[1] - y0 + pad];
    let shape = strokes.iter().fold(Shape::new(), |shape, (points, color, width)| {
        let points: Vec<_> = points.iter().map(shift).collect();
        match width {
            Some(w) => shape.stroke(points, *w, *color),
            None => shape.fill(points, *color),
        }
    });
    canvas(shape).key("workflow-lines").absolute(x0 - pad, y0 - pad).size(x1 - x0 + 2.0 * pad, y1 - y0 + 2.0 * pad)
}

/// The selected line's remove button, at its middle.
fn line_remove(k: &Kit) -> El {
    style::lift(
        row()
            .key("workflow-line-remove")
            .role("button")
            .label(tr("Remove this line"))
            .focusable(true)
            .size(20.0, 20.0)
            .radius(10.0)
            .fill(k.c.bg_base)
            .border(1.0, k.c.border_weak)
            .center()
            .hover(k.c.text_base.alpha(0.06))
            .child(icon(&icons::X, 12.0).color(k.c.icon_muted))
            .on_press(App::remove_selected_line),
    )
}

/// A card's box: the fill, edge and corners every card shares.
fn card(key: String, [x, y]: [f32; 2], [w, h]: [f32; 2], edge: Color, k: &Kit) -> El {
    col()
        .key(key)
        .absolute(x, y)
        .size(w, h)
        .padding(style::M)
        .radius(style::R_CARD)
        .fill(style::subtle(k))
        .border(1.0, edge)
        .hover(k.c.text_base.alpha(0.025))
}

/// A card on the canvas: pressed (or Return on it) it's selected and shows in the panel.
fn node_card(editor: &WorkflowEditor, node: Node, key: String, edge: Color, k: &Kit) -> El {
    let selected = editor.selected == Some(Selected::Card(node));
    let edge = if selected { k.c.border_focus } else { edge };
    card(key, editor.place(node), WorkflowEditor::size(node), edge, k)
        .border(if selected { 2.0 } else { 1.0 }, edge)
        .focusable(true)
        .focus_ring(2.0, -2.0, k.c.border_focus)
        .on_press(move |s: &mut App| s.select_card(node))
        .on_hover_change(move |s: &mut App, inside, _| s.hover_workflow_card(node, inside))
}

/// Start: what sets the workflow off. It can't be removed; it moves as a step's card does.
fn start_card(app: &App, k: &Kit) -> El {
    let editor = &app.workflow_editor;
    let when = parse_time(&editor.time.text).filter(|_| editor.scheduled && !editor.days.is_empty()).map_or_else(
        || tr("When you press Run now"),
        |(hour, minute)| Schedule { days: editor.days.clone(), hour, minute }.describe(),
    );
    node_card(editor, Node::Start, "workflow-start".into(), k.c.border_weak, k)
        .label(tr("Start"))
        .justify_center()
        .child(
            row().gap(10.0).center_y().w_full().child(style::icon_tile(&icons::WORKFLOW, style::FACE_MEMBER, k)).child(
                col()
                    .gap(2.0)
                    .shrink()
                    .child(text(tr("Start")).font(k.ty.ui_medium).color(k.c.text_base))
                    .child(text(when).font(k.ty.small).color(k.c.text_muted).truncate()),
            ),
        )
        .on_drag(|s: &mut App, d, tx| s.drag_card(Node::Start, d, tx))
}

fn kind_words(kind: StepType) -> (&'static rune::Icon, String) {
    match kind {
        StepType::Ask => (&icons::BOT, tr("Ask an agent")),
        StepType::Approve => (&icons::SHIELD_CHECK, tr("Wait for approval")),
    }
}

/// A step card's three rows: its kind and number, who does it, and the first line of what.
fn step_rows(kind: StepType, corner: El, face: El, name: String, line: &str, k: &Kit) -> Vec<El> {
    let (glyph, word) = kind_words(kind);
    let head = row()
        .w_full()
        .h(16.0)
        .gap(6.0)
        .center_y()
        .child(icon(glyph, 12.0).color(k.c.icon_muted))
        .child(text(word).font(k.ty.small_medium).color(k.c.text_muted))
        .child(spacer())
        .child(corner);
    let who = row()
        .w_full()
        .mt(style::S)
        .gap(style::S)
        .center_y()
        .child(face)
        .child(text(name).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink());
    let first = line.lines().map(str::trim).find(|l| !l.is_empty());
    let what = match first {
        Some(l) => text(l.to_string()).color(k.c.text_muted),
        None => text(tr("No instructions yet")).color(k.c.text_faint),
    };
    vec![head, who, what.font(k.ty.small).truncate().w_full().mt(6.0)]
}

fn step_card(app: &App, i: usize, number: Option<usize>, k: &Kit) -> El {
    let editor = &app.workflow_editor;
    let Some(step) = editor.steps.get(i) else { return el() };
    let corner = match number {
        Some(n) => text(n.to_string()).font(k.ty.small).color(k.c.text_faint),
        None => icon(&icons::CIRCLE_ALERT, 12.0).color(k.c.warning.fg),
    };
    let (face, name) = match (step.kind, step.agent) {
        (StepType::Ask, Some(agent)) => (
            avatar::agent(app, agent, style::FACE_CHIP),
            app.core.agent(agent).map(|a| a.name().to_string()).unwrap_or_default(),
        ),
        (StepType::Ask, None) => (style::icon_tile(&icons::BOT, style::FACE_CHIP, k), tr("No agent yet")),
        (StepType::Approve, _) => (avatar::you(style::FACE_CHIP, k), tr("You")),
    };
    let edge = if number.is_some() { k.c.border_weak } else { k.c.warning.border };
    let label = kind_words(step.kind).1;
    let key = format!("workflow-step-{}", step.serial);
    let mut card = node_card(editor, Node::Step(i), key, edge, k).label(label);
    for part in step_rows(step.kind, corner, face, name, &step.text.text, k) {
        card = card.child(part);
    }
    card.on_drag(move |s: &mut App, d, tx| s.drag_card(Node::Step(i), d, tx))
}

/// A step from the palette under the pointer, before it's dropped.
fn ghost(kind: StepType, k: &Kit) -> El {
    let face = match kind {
        StepType::Ask => style::icon_tile(&icons::BOT, style::FACE_CHIP, k),
        StepType::Approve => avatar::you(style::FACE_CHIP, k),
    };
    let name = match kind {
        StepType::Ask => tr("Ask an agent"),
        StepType::Approve => tr("You"),
    };
    let mut card = card("workflow-ghost".into(), [0.0, 0.0], [STEP_W, STEP_H], k.c.border_focus, k);
    for part in step_rows(kind, el(), face, name, "", k) {
        card = card.child(part);
    }
    card
}

/// Where the first step goes, before there is one.
fn slot(editor: &WorkflowEditor, k: &Kit) -> El {
    let at = editor.after(Node::Start);
    row()
        .key("workflow-slot")
        .absolute(at.x as f32, at.y as f32)
        .size(STEP_W, STEP_H)
        .padding(style::M)
        .radius(style::R_CARD)
        .border(1.0, k.c.border_weak)
        .center()
        .child(
            text(tr("Drag a step here, or press one above."))
                .font(k.ty.small)
                .color(k.c.text_faint)
                .wrap()
                .align(rune::Align::Center),
        )
}

/// A port's dot centred on `at`, in a larger area that takes the pointer.
fn port(key: String, at: [f32; 2], size: f32, fill: Color, edge: Color) -> El {
    row()
        .key(key)
        .absolute(at[0] - PORT_HIT / 2.0, at[1] - PORT_HIT / 2.0)
        .size(PORT_HIT, PORT_HIT)
        .center()
        .child(el().size(size, size).radius(size / 2.0).fill(fill).border(1.5, edge))
}

/// Where a card's line leaves: drag from it to connect the card to the next.
fn out_port(editor: &WorkflowEditor, node: Node, k: &Kit) -> El {
    let key = match node {
        Node::Start => "workflow-start-out".to_string(),
        Node::Step(i) => format!("workflow-step-{}-out", serial(editor, i)),
    };
    let connected = editor.next_of(node).is_some();
    let edge = if matches!(editor.drag, Some(CanvasDrag::Line { .. })) {
        k.c.text_faint
    } else if editor.hover_card == Some(node) {
        k.c.border_strong
    } else {
        k.c.border_base
    };
    let fill = if connected { k.c.text_faint } else { k.c.bg_base };
    port(key, editor.out_port(node), PORT, fill, edge)
        .role("button")
        .label(tr("Connect to the next step"))
        .on_drag(move |s: &mut App, d, tx| s.drag_line(node, d, tx))
}

fn in_port(editor: &WorkflowEditor, step: usize, k: &Kit) -> El {
    let connected = editor.lines().iter().any(|&(_, to)| to == step);
    let fill = if connected { k.c.text_faint } else { k.c.bg_base };
    let key = format!("workflow-step-{}-in", serial(editor, step));
    match editor.drag {
        Some(CanvasDrag::Line { from, .. }) if editor.can_connect(from, step) => {
            port(key, editor.in_port(step), 14.0, k.c.bg_base, k.c.border_focus)
        }
        Some(CanvasDrag::Line { .. }) => port(key, editor.in_port(step), PORT, fill, k.c.text_faint),
        _ if editor.hover_card == Some(Node::Step(step)) => {
            port(key, editor.in_port(step), PORT, fill, k.c.border_strong)
        }
        _ => port(key, editor.in_port(step), PORT, fill, k.c.border_base),
    }
}

/// The step's serial, which its keys use: an index would pass to another card when one goes.
fn serial(editor: &WorkflowEditor, step: usize) -> u32 {
    editor.steps.get(step).map_or(0, |s| s.serial)
}

/// The palette's look: a small pill floating over the canvas.
fn pill(k: &Kit) -> El {
    style::lift(row().h(32.0).radius(style::R_ROW).fill(k.c.bg_base).border(1.0, k.c.border_weak).center_y())
}

/// The steps to add: press one to add it after the last, or drag it where it goes.
fn palette(k: &Kit) -> El {
    let chip = |n: usize, kind: StepType, key: &str| {
        let (glyph, word) = kind_words(kind);
        pill(k)
            .key(key.to_string())
            .role("button")
            .label(word.clone())
            .focusable(true)
            .px(style::M)
            .gap(6.0)
            .hover(k.c.text_base.alpha(0.04))
            .child(icon(glyph, 14.0).color(k.c.icon_muted))
            .child(text(word).font(k.ty.small_medium).color(k.c.text_base))
            .on_press(move |s: &mut App| s.add_canvas_step(kind))
            .on_drag(move |s: &mut App, d, tx| s.drag_new_step(kind, n, d, tx))
            .on_drawn_layout(move |s: &mut App, r| s.palette_chip_drawn(n, r))
    };
    row().key("workflow-palette").gap(style::S).child(chip(0, StepType::Ask, "palette-ask")).child(chip(
        1,
        StepType::Approve,
        "palette-approval",
    ))
}

/// Zoom out, how far, zoom in, and Fit.
fn zoom(amount: f32, k: &Kit) -> El {
    let button = |key: &str, label: String, shown: String, press: fn(&mut App)| {
        row()
            .key(key.to_string())
            .role("button")
            .label(label)
            .focusable(true)
            .h_full()
            .px(10.0)
            .center()
            .hover(k.c.text_base.alpha(0.05))
            .child(text(shown).font(k.ty.small_medium).color(k.c.text_base))
            .on_press(press)
    };
    let amount = format!("{}%", (amount * 100.0).round());
    pill(k)
        .key("workflow-zoom")
        .on_drawn_layout(App::zoom_drawn)
        .child(button("workflow-zoom-out", tr("Zoom out"), "\u{2212}".into(), |s| s.zoom_canvas(false)))
        .child(text(amount).key("workflow-zoom-amount").font(k.ty.small).color(k.c.text_muted).px(4.0))
        .child(button("workflow-zoom-in", tr("Zoom in"), "+".into(), |s| s.zoom_canvas(true)))
        .child(button("workflow-fit", tr("Fit"), tr("Fit"), App::fit_canvas))
}
