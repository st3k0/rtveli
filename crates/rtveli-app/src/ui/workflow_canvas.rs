//! The workflow's canvas: Start and the step cards, the lines that chain them, the palette that
//! adds steps and the zoom controls, over a field of dots.

use rtveli_core::model::{RunStatus, Schedule};
use rtveli_i18n::{tr, trf};
use rune::{Color, Cx, El, LineCap, Shape, canvas, col, el, icon, row, spacer, text};
use rune_kit::Kit;

use super::workflow_path::{Path, counted};
use super::{avatar, icons, style};
use crate::app::workflow_canvas::{ARROW_GAP, CHIP_GAP, Camera, GRID, STEP_H, STEP_W, Undoable, branch_word, curve};
use crate::app::{App, ApprovalAt, CanvasDrag, Node, Selected, StepFields, StepType, WorkflowEditor, parse_time};

/// Dots this far apart at 100%, every second one below 60%.
const DOTS: f32 = 2.0 * GRID;
const PORT: f32 = 10.0;
const PORT_HIT: f32 = 24.0;
/// The arrow at a line's end: its length and width.
const ARROW: [f32; 2] = [8.0, 7.0];
/// A branch's dashes: drawn, then left out.
const DASH: [f32; 2] = [6.0, 4.0];
const CHIP_H: f32 = 20.0;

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
    let order = editor.order();
    let path = Path::of(app);
    let world = el().key("workflow-world").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let mut world = if shown.fixed {
        let [x, y] = Camera::pan(shown.size, shown.offset, shown.zoom);
        world.offset(x, y).scale(shown.zoom)
    } else {
        world.live_offset(&camera.live_pan).live_scale(&camera.live_zoom)
    }
    .child(lines(editor, &path, k));
    if editor.steps.is_empty() {
        world = world.child(slot(editor, k));
    }
    // Tab goes through the cards in the order they're numbered, loose ones last.
    let mut nodes = vec![Node::Start];
    nodes.extend(order.iter().map(|&i| Node::Step(i)));
    nodes.extend((0..editor.steps.len()).filter(|i| !order.contains(i)).map(Node::Step));
    let moving = match editor.drag {
        Some(CanvasDrag::Card { node, .. }) => Some(node),
        _ => None,
    };
    let marked = marked(app);
    // A card with a rejection being written on it grows over what's below, without its ports.
    let open = marked.and_then(|(i, status)| match status {
        RunMark::Waiting(at) if app.is_rejecting(at) => Some(i),
        _ => None,
    });
    for &node in &nodes {
        let card = match node {
            Node::Start => start_card(app, k),
            Node::Step(i) => {
                let mark = marked.filter(|(at, _)| *at == i).map(|(_, status)| status);
                step_card(app, i, order.iter().position(|&c| c == i).map(|n| n + 1), mark, path.visits(i), k)
            }
        };
        // The card being moved draws over the others.
        let lifted = Some(node) == moving || matches!(node, Node::Step(i) if Some(i) == open);
        world = world.child(if lifted { style::float(card).raise() } else { card });
    }
    for node in nodes {
        match node {
            Node::Step(i) if Some(i) == open => world = world.child(in_port(editor, i, k)),
            Node::Start => world = world.child(out_port(editor, node, k)),
            Node::Step(i) => {
                world = world
                    .child(out_port(editor, node, k))
                    .child(in_port(editor, i, k))
                    .child(branch_port(editor, i, k));
                if let Some(chip) = branch_chip(editor, i, k) {
                    world = world.child(chip);
                }
            }
        }
    }
    let middle = match editor.selected {
        Some(Selected::Line(from)) => editor.line_middle(from),
        Some(Selected::Branch(from)) => editor.branch_middle(from),
        _ => None,
    };
    if let Some([x, y]) = middle {
        world = world.child(line_remove(k).absolute(x - 10.0, y - 10.0));
    }
    if let Some(CanvasDrag::New { kind, at, .. }) = editor.drag {
        let [x, y] = camera.world(at);
        world = world.child(ghost(kind, k).absolute(x - STEP_W / 2.0, y - STEP_H / 2.0).opacity(0.6));
    }
    let mut canvas = el()
        .key("workflow-canvas")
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
        .child(world);
    if let Some([x, y, w, h]) = editor.select_box() {
        canvas = canvas.child(
            el().key("workflow-select-box")
                .absolute(x, y)
                .size(w, h)
                .fill(k.c.bg_accent.alpha(0.08))
                .border(1.0, k.c.border_focus)
                .border_dash(4.0, 3.0),
        );
    }
    canvas = canvas.child(controls(app, shown.zoom, k).pin(Some(style::M), None, None, Some(style::M)).raise());
    // The run's pill in the corner: the past run picked, or where the live one is when its card is
    // out of view.
    let corner = match (app.shown_run(), marked) {
        (Some((run, true)), _) => Some(super::workflow_run::past(app, run, k)),
        (Some((_, false)), Some((i, mark)))
            if !editor.in_view_at(Node::Step(i), shown.offset, shown.zoom, shown.size) =>
        {
            Some(super::workflow_run::show(matches!(mark, RunMark::Waiting(_)), k))
        }
        _ => None,
    };
    if let Some(pill) = corner {
        // Under the palette when the canvas hasn't room for both on one line.
        let top = if shown.size[0] < 480.0 { style::M + 32.0 + style::S } else { style::M };
        canvas = canvas.child(pill.pin(None, Some(top), Some(style::M), None).raise());
    }
    canvas
        .on_drawn_layout_tx(App::canvas_drawn)
        .on_drag(App::drag_canvas)
        .on_wheel(App::scroll_canvas)
        .on_magnify(App::pinch_canvas)
        .on_key(|s: &mut App, key, tx| s.canvas_key(key, tx.focused()))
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

/// What the lines' canvas draws.
enum Mark {
    Line(Vec<[f32; 2]>, Color, f32),
    Dashed(Vec<[f32; 2]>, Color, f32),
    Fill(Vec<[f32; 2]>, Color),
}

impl Mark {
    fn points(&self) -> &[[f32; 2]] {
        match self {
            Mark::Line(p, ..) | Mark::Dashed(p, ..) | Mark::Fill(p, _) => p,
        }
    }
}

/// The polyline through `points` as dashes, each its own stroke: Rune strokes are solid.
fn dashes(points: &[[f32; 2]]) -> Vec<Vec<[f32; 2]>> {
    let mut out = Vec::new();
    let mut dash: Vec<[f32; 2]> = Vec::new();
    // How far into the current dash or gap, and whether it's a dash.
    let (mut into, mut on) = (0.0, true);
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let mut t = 0.0;
        while t < len {
            let span = if on { DASH[0] } else { DASH[1] };
            let step = (span - into).min(len - t);
            let at = |d: f32| [a[0] + (b[0] - a[0]) * d / len, a[1] + (b[1] - a[1]) * d / len];
            if on {
                if dash.is_empty() {
                    dash.push(at(t));
                }
                dash.push(at(t + step));
            }
            t += step;
            into += step;
            if into >= span - 0.01 {
                if on {
                    out.push(std::mem::take(&mut dash));
                }
                on = !on;
                into = 0.0;
            }
        }
    }
    if dash.len() > 1 {
        out.push(dash);
    }
    out
}

/// Every line and branch, the arrows where they arrive, and the one being drawn. Those the shown
/// run took stand out.
fn lines(editor: &WorkflowEditor, path: &Path, k: &Kit) -> El {
    let lit = match editor.drag {
        Some(CanvasDrag::New { into, .. }) => into,
        _ => None,
    };
    let mut marks = Vec::new();
    // Each in-port's arrow, by step: its colour, and how much it stands out.
    let mut arrows: Vec<(usize, Color, u8)> = Vec::new();
    let mut arrive = |to: usize, color: Color, rank: u8| match arrows.iter_mut().find(|a| a.0 == to) {
        Some(a) if rank > a.2 => *a = (to, color, rank),
        Some(_) => {}
        None => arrows.push((to, color, rank)),
    };
    for (from, to) in editor.lines() {
        let a = editor.out_port(from);
        let b = editor.in_port(to);
        let base = [b[0], b[1] - ARROW_GAP];
        let (color, width, rank) = if editor.selected == Some(Selected::Line(from)) {
            (k.c.border_focus, 2.5, 4)
        } else if lit == Some(from) {
            (k.c.border_focus, 1.5, 3)
        } else if path.took_line(from, to) {
            (k.c.border_focus, 2.0, 3)
        } else if editor.hover_line == Some(Selected::Line(from)) {
            (k.c.text_muted, 1.5, 2)
        } else {
            // `border_strong` is lost among the dots in dark; this reads in both themes.
            (k.c.text_faint, 1.5, 1)
        };
        marks.push(Mark::Line(curve(a, base), color, width));
        arrive(to, color, rank);
    }
    for (from, to, points) in editor.branch_routes() {
        let (color, width, rank) = if editor.selected == Some(Selected::Branch(from)) {
            (k.c.border_focus, 2.5, 4)
        } else if path.took(from, to, true) {
            (k.c.border_focus, 2.0, 3)
        } else if editor.hover_line == Some(Selected::Branch(from)) {
            (k.c.warning.fg, 2.25, 0)
        } else {
            (k.c.warning.fg, 1.5, 0)
        };
        marks.push(Mark::Dashed(points, color, width));
        arrive(to, color, rank);
    }
    for (to, color, _) in arrows {
        let b = editor.in_port(to);
        let tip = [b[0], b[1] - PORT / 2.0];
        let base = [tip[0], tip[1] - ARROW[0]];
        marks.push(Mark::Fill(
            vec![tip, [base[0] - ARROW[1] / 2.0, base[1]], [base[0] + ARROW[1] / 2.0, base[1]]],
            color,
        ));
    }
    match editor.drag {
        Some(CanvasDrag::Line { from, to, .. }) => {
            marks.push(Mark::Line(vec![editor.out_port(from), to], k.c.border_focus, 1.5));
        }
        Some(CanvasDrag::Branch { from, to, .. }) => {
            marks.push(Mark::Dashed(vec![editor.branch_port(from), to], k.c.warning.fg, 1.5));
        }
        _ => {}
    }
    let points = || marks.iter().flat_map(|m| m.points().iter());
    let (Some(x0), Some(y0)) = (points().map(|p| p[0]).reduce(f32::min), points().map(|p| p[1]).reduce(f32::min))
    else {
        return el().key("workflow-lines");
    };
    let x1 = points().map(|p| p[0]).fold(x0, f32::max);
    let y1 = points().map(|p| p[1]).fold(y0, f32::max);
    let pad = 4.0;
    let shift = |p: &[f32; 2]| [p[0] - x0 + pad, p[1] - y0 + pad];
    let shape = marks.iter().fold(Shape::new(), |shape, mark| match mark {
        Mark::Line(points, color, w) => shape.stroke(points.iter().map(shift).collect::<Vec<_>>(), *w, *color),
        Mark::Dashed(points, color, w) => dashes(points).into_iter().fold(shape, |shape, dash| {
            shape.stroke_with(dash.iter().map(shift).collect::<Vec<_>>(), false, *w, LineCap::Butt, *color)
        }),
        Mark::Fill(points, color) => shape.fill(points.iter().map(shift).collect::<Vec<_>>(), *color),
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

/// A card's box: the fill, edge and corners every card shares. One that `grows` is at least its
/// height rather than exactly.
fn card(key: String, [x, y]: [f32; 2], [w, h]: [f32; 2], grows: bool, edge: Color, k: &Kit) -> El {
    let card = col().key(key).absolute(x, y).w(w);
    if grows { card.min_h(h) } else { card.h(h) }
        .padding(style::M)
        .radius(style::R_CARD)
        .fill(style::subtle(k))
        .border(1.0, edge)
        .hover(k.c.text_base.alpha(0.025))
}

/// A card on the canvas: pressed (or Return on it) it's selected and shows in the panel.
fn node_card(editor: &WorkflowEditor, node: Node, key: String, grows: bool, edge: Color, k: &Kit) -> El {
    let selected = editor.is_picked(node);
    let edge = if selected { k.c.border_focus } else { edge };
    card(key, editor.place(node), WorkflowEditor::size(node), grows, edge, k)
        .border(if selected { 2.0 } else { 1.0 }, edge)
        .focusable(true)
        .focus_ring(2.0, -2.0, k.c.border_focus)
        .on_press(move |s: &mut App| s.press_card(node))
        .on_hover_change(move |s: &mut App, inside, _| s.hover_workflow_card(node, inside))
}

/// Start: what sets the workflow off. It can't be removed; it moves as a step's card does.
fn start_card(app: &App, k: &Kit) -> El {
    let editor = &app.workflow_editor;
    let when = parse_time(&editor.time.text).filter(|_| editor.scheduled && !editor.days.is_empty()).map_or_else(
        || tr("When you press Run now"),
        |(hour, minute)| super::time::schedule(&Schedule { days: editor.days.clone(), hour, minute }),
    );
    node_card(editor, Node::Start, "workflow-start".into(), false, k.c.border_weak, k)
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

/// A step card's top row: what kind of step it is, or how a run stands at it, then its number.
fn head(lead: El, corner: El) -> El {
    row().w_full().h(16.0).gap(6.0).center_y().child(lead).child(spacer()).child(corner)
}

fn kind_lead(kind: StepType, k: &Kit) -> El {
    let (glyph, word) = kind_words(kind);
    row()
        .gap(6.0)
        .center_y()
        .child(icon(glyph, 12.0).color(k.c.icon_muted))
        .child(text(word).font(k.ty.small_medium).color(k.c.text_muted))
}

/// A step card's three rows: its kind and number, who does it, and the first line of what.
fn step_rows(lead: El, corner: El, face: El, name: String, line: &str, k: &Kit) -> Vec<El> {
    let who = row()
        .w_full()
        .mt(style::S)
        .gap(style::S)
        .center_y()
        .child(face)
        .child(text(name).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink());
    vec![head(lead, corner), who, first_line(line, k).font(k.ty.small).truncate().w_full().mt(6.0)]
}

/// The first line of a step's text, or that there's none yet.
fn first_line(line: &str, k: &Kit) -> El {
    match line.lines().map(str::trim).find(|l| !l.is_empty()) {
        Some(l) => text(l.to_string()).color(k.c.text_muted),
        None => text(tr("No instructions yet")).color(k.c.text_faint),
    }
}

/// How the run the canvas shows stands at a card.
#[derive(Clone, Copy)]
enum RunMark {
    /// The step's agent is at work on it.
    Working,
    /// The approval waits for you.
    Waiting(ApprovalAt),
    /// A past run ended here: failed, rejected or stopped.
    Ended(RunStatus),
}

impl RunMark {
    /// What its chip says.
    fn word(self) -> String {
        match self {
            RunMark::Working => tr("Working"),
            RunMark::Waiting(_) => tr("Waiting for you"),
            RunMark::Ended(RunStatus::Failed) => tr("Failed here"),
            RunMark::Ended(RunStatus::Rejected) => tr("Rejected here"),
            RunMark::Ended(_) => tr("Stopped here"),
        }
    }

    /// The ring's colour, and the chip's fill and ink.
    fn colors(self, k: &Kit) -> (Color, Color, Color) {
        match self {
            RunMark::Working => (k.c.info.fg, k.c.info.bg, k.c.info.fg),
            RunMark::Waiting(_) => (k.c.warning.fg, k.c.warning.bg, k.c.warning.fg),
            RunMark::Ended(RunStatus::Failed) => (k.c.danger.fg, k.c.danger.bg, k.c.danger.fg),
            RunMark::Ended(_) => (k.c.text_muted, style::bubble(k), k.c.text_muted),
        }
    }
}

/// The card the shown run is at, and how it stands there: working or waiting for the live run,
/// how it ended for a past one picked in the panel. A run that finished marks nothing.
fn marked(app: &App) -> Option<(usize, RunMark)> {
    let (run, past) = app.shown_run()?;
    let mark = match (run.status, past) {
        (RunStatus::Running, false) => RunMark::Working,
        (RunStatus::AwaitingApproval, false) => RunMark::Waiting(app.approval_at(run.id, Some(run.step_id))),
        (RunStatus::Failed | RunStatus::Rejected | RunStatus::Cancelled, true) => RunMark::Ended(run.status),
        _ => return None,
    };
    Some((app.run_card(run)?, mark))
}

/// The run's state at the head of its card, in place of the step's kind.
fn run_chip(app: &App, mark: RunMark, step: &StepFields, key: String, k: &Kit) -> El {
    let (_, fill, ink) = mark.colors(k);
    let face = match (mark, step.agent) {
        (RunMark::Working, Some(agent)) => Some(avatar::agent(app, agent, style::FACE_INLINE)),
        (RunMark::Working, None) => Some(style::icon_tile(&icons::BOT, style::FACE_INLINE, k)),
        (RunMark::Waiting(_), _) => Some(avatar::you(style::FACE_INLINE, k)),
        (RunMark::Ended(_), _) => None,
    };
    let mut chip = row()
        .key(key)
        .h(CHIP_H)
        .pl(if face.is_some() { 2.0 } else { 6.0 })
        .pr(6.0)
        .gap(4.0)
        .radius(CHIP_H / 2.0)
        .fill(fill)
        .center_y();
    if let Some(face) = face {
        chip = chip.child(face);
    }
    chip = chip.child(text(mark.word()).font(k.ty.small_medium).color(ink));
    if matches!(mark, RunMark::Working) {
        chip = chip.child(rune_kit::Spinner::new().size(11.0).color(k.c.info.fg).build(k));
    }
    chip
}

/// A waiting approval's card below its head: the question, then Approve and Reject; or what
/// should change, while a rejection is written.
fn waiting_rows(app: &App, at: ApprovalAt, line: &str, k: &Kit) -> Vec<El> {
    let (run, _) = at;
    if app.is_rejecting(at) {
        let keys = ["note", "send", "cancel"].map(|part| format!("canvas-reject-{part}-{}", run.0));
        let [note, send, cancel] = keys;
        let row = super::message::reject_row(app, at, [note, send, cancel, format!("canvas-reject-{}", run.0)], k);
        return vec![row.mt(style::S)];
    }
    let question = first_line(line, k).font(k.ty.small).color(k.c.text_base).truncate().w_full().mt(style::S);
    let keys = [format!("canvas-approve-{}", run.0), format!("canvas-reject-{}", run.0)];
    let buttons = super::message::approve_buttons(app, at, keys, k).mt(style::S);
    vec![question, buttons]
}

/// A step's card. `visits` is how many times the shown run was at it: a card it ran more than
/// once says how often, and one it passed through without stopping there is ringed faintly.
fn step_card(app: &App, i: usize, number: Option<usize>, mark: Option<RunMark>, visits: usize, k: &Kit) -> El {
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
    let label = match (mark, number) {
        (Some(mark), Some(n)) => {
            trf("Step {number}, {status}", &[("number", &n.to_string()), ("status", &mark.word().to_lowercase())])
        }
        _ => kind_words(step.kind).1,
    };
    let key = format!("workflow-step-{}", step.serial);
    let count = format!("{key}-count");
    let rows = match mark {
        None => {
            step_rows(counted(kind_lead(step.kind, k), visits, count, false, k), corner, face, name, &step.text.text, k)
        }
        Some(mark) => {
            let chip = counted(run_chip(app, mark, step, format!("{key}-run"), k), visits, count, true, k);
            match mark {
                RunMark::Waiting(at) => {
                    let mut rows = vec![head(chip, corner)];
                    rows.extend(waiting_rows(app, at, &step.text.text, k));
                    rows
                }
                _ => step_rows(chip, corner, face, name, &step.text.text, k),
            }
        }
    };
    let grows = matches!(mark, Some(RunMark::Waiting(at)) if app.is_rejecting(at));
    let mut card = node_card(editor, Node::Step(i), key, grows, edge, k).label(label);
    if let Some(mark) = mark {
        card = card.outline(2.0, 3.0, mark.colors(k).0);
    } else if visits > 0 {
        // `text_faint` is lost against the card's edge in dark.
        card = card.outline(1.0, 3.0, k.c.text_muted);
    }
    for part in rows {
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
    let mut card = card("workflow-ghost".into(), [0.0, 0.0], [STEP_W, STEP_H], false, k.c.border_focus, k);
    for part in step_rows(kind_lead(kind, k), el(), face, name, "", k) {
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
    let edge = if matches!(editor.drag, Some(CanvasDrag::Line { .. } | CanvasDrag::Branch { .. })) {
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
    let fill = if editor.reached(step) { k.c.text_faint } else { k.c.bg_base };
    let key = format!("workflow-step-{}-in", serial(editor, step));
    let target = match editor.drag {
        Some(CanvasDrag::Line { from, .. }) => Some(editor.can_connect(from, step)),
        Some(CanvasDrag::Branch { from, .. }) => Some(from != step),
        _ => None,
    };
    match target {
        Some(true) => port(key, editor.in_port(step), 14.0, k.c.bg_base, k.c.border_focus),
        Some(false) => port(key, editor.in_port(step), PORT, fill, k.c.text_faint),
        None if editor.hover_card == Some(Node::Step(step)) => {
            port(key, editor.in_port(step), PORT, fill, k.c.border_strong)
        }
        None => port(key, editor.in_port(step), PORT, fill, k.c.border_base),
    }
}

/// Where a step's branch leaves, on its right edge: drag from it to the step the run goes to
/// if this one is rejected or fails.
fn branch_port(editor: &WorkflowEditor, step: usize, k: &Kit) -> El {
    let Some(fields) = editor.steps.get(step) else { return el() };
    let connected = editor.branch_of(step).is_some();
    let edge = if editor.hover_card == Some(Node::Step(step)) { k.c.warning.fg } else { k.c.warning.border };
    let fill = if connected { k.c.warning.fg } else { k.c.bg_base };
    let label = match fields.kind {
        StepType::Approve => tr("If rejected, go to another step"),
        StepType::Ask => tr("If it fails, go to another step"),
    };
    port(format!("workflow-step-{}-branch", fields.serial), editor.branch_port(step), PORT, fill, edge)
        .role("button")
        .label(label)
        .on_drag(move |s: &mut App, d, tx| s.drag_branch(step, d, tx))
}

/// The branch's label, beside its port: always once the branch goes somewhere, since it sits on
/// the line; before that, only while the card is pointed at or selected, or a line is drawn.
fn branch_chip(editor: &WorkflowEditor, step: usize, k: &Kit) -> Option<El> {
    let fields = editor.steps.get(step)?;
    let connected = editor.branch_of(step).is_some();
    let node = Node::Step(step);
    let shown = connected
        || editor.hover_card == Some(node)
        || editor.selected == Some(Selected::Card(node))
        || matches!(editor.drag, Some(CanvasDrag::Line { .. } | CanvasDrag::Branch { .. }));
    if !shown {
        return None;
    }
    let edge = if editor.selected == Some(Selected::Branch(step)) { k.c.border_focus } else { k.c.warning.border };
    let [x, y] = editor.branch_port(step);
    let chip = row()
        .key(format!("workflow-step-{}-branch-label", fields.serial))
        .absolute(x + CHIP_GAP, y - CHIP_H / 2.0)
        .h(CHIP_H)
        .px(6.0)
        .radius(CHIP_H / 2.0)
        .fill(k.c.bg_base)
        .border(1.0, edge)
        .center_y()
        .child(text(branch_word(fields.kind)).font(k.ty.small).color(k.c.warning.fg));
    Some(if connected { chip.on_press(move |s: &mut App| s.select_branch(step)) } else { chip })
}

/// The step's serial, which its keys use: an index would pass to another card when one goes.
fn serial(editor: &WorkflowEditor, step: usize) -> u32 {
    editor.steps.get(step).map_or(0, |s| s.serial)
}

/// The palette's look: a small pill floating over the canvas.
pub(super) fn pill(k: &Kit) -> El {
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

/// A button in the zoom and undo pills.
fn pill_button(key: &str, label: String, k: &Kit) -> El {
    row()
        .key(key.to_string())
        .role("button")
        .label(label)
        .focusable(true)
        .h_full()
        .px(10.0)
        .center()
        .hover(k.c.text_base.alpha(0.05))
}

/// The zoom pill, and the undo pill beside it; drops on either add no step.
fn controls(app: &App, amount: f32, k: &Kit) -> El {
    let mut controls = row().gap(style::S).on_drawn_layout(App::zoom_drawn).child(zoom(amount, k));
    if let Some(can) = app.workflow_history() {
        controls = controls.child(history(can, k));
    }
    controls
}

/// Undo and Redo. Rune can't mirror an icon, so Redo is its word rather than Undo's arrow turned.
fn history(can: Undoable, k: &Kit) -> El {
    let button = |key: &str, label: String, on: bool, glyph: El, press: fn(&mut App)| {
        let color = if on { k.c.text_base } else { k.c.text_muted.alpha(0.5) };
        let button = pill_button(key, label.clone(), k).help(label).disabled(!on).child(glyph.color(color));
        if on { button.on_press(press) } else { button.hover(Color::TRANSPARENT) }
    };
    let undo = tr("Undo");
    let redo = tr("Redo");
    pill(k)
        .key("workflow-history")
        .child(button("workflow-undo", undo, can.undo, icon(&icons::UNDO_2, 14.0), App::undo_workflow))
        .child(button("workflow-redo", redo.clone(), can.redo, text(redo).font(k.ty.small_medium), App::redo_workflow))
}

/// Zoom out, how far, zoom in, and Fit.
fn zoom(amount: f32, k: &Kit) -> El {
    let button = |key: &str, label: String, shown: String, press: fn(&mut App)| {
        pill_button(key, label, k).child(text(shown).font(k.ty.small_medium).color(k.c.text_base)).on_press(press)
    };
    let amount = format!("{}%", (amount * 100.0).round());
    pill(k)
        .key("workflow-zoom")
        .child(button("workflow-zoom-out", tr("Zoom out"), "\u{2212}".into(), |s| s.zoom_canvas(false)))
        .child(text(amount).key("workflow-zoom-amount").font(k.ty.small).color(k.c.text_muted).px(4.0))
        .child(button("workflow-zoom-in", tr("Zoom in"), "+".into(), |s| s.zoom_canvas(true)))
        .child(button("workflow-fit", tr("Fit"), tr("Fit"), App::fit_canvas))
}
