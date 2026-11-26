//! The workflow canvas: where its cards sit, how they chain from Start, the camera over them,
//! and the drag in progress. Positions are canvas points at 100% zoom.

use rtveli_core::model::{ChannelId, Next, Point, Step, StepId, StepKind, WorkflowSpec};
use rtveli_i18n::tr;
use rune::Live;

use super::workflow::{StepFields, StepType, WorkflowEditor};

mod history;
mod input;
mod select;
mod split;

pub use history::{History, Undoable};
pub use split::split_error;

pub const STEP_W: f32 = 240.0;
pub const STEP_H: f32 = 96.0;
/// As wide as a step, so the column lines up.
pub const START_W: f32 = 240.0;
pub const START_H: f32 = 64.0;
/// Cards snap to this when dropped; both card sizes are multiples of it.
pub const GRID: f32 = 16.0;
/// The first step's distance below Start's top, and each next step's below the one before: a
/// card and a 48pt gap.
pub const FIRST_Y: i32 = 112;
pub const PITCH: i32 = 144;
pub const MIN_ZOOM: f32 = 0.25;
/// Fit never shrinks the cards below this: a long workflow scrolls down instead.
const FIT_MIN: f32 = 0.75;
pub const MAX_ZOOM: f32 = 2.0;
pub const ZOOM_STEP: f32 = 1.25;
const FIT_MARGIN: f32 = 48.0;
/// Fit's top margin: the palette floats over the canvas's top, so the chain starts below it.
const FIT_TOP: f32 = 80.0;
/// How near a port or a line a drop counts as on it.
const NEAR: f32 = 16.0;
/// How near a line, in window points, the pointer hovers or presses it.
const LINE_HIT: f32 = 8.0;
/// Where a line stops above the in-port it reaches: the port's radius and the arrow's length.
pub const ARROW_GAP: f32 = 13.0;
/// Where a branch leaves a step's right edge, down from its top.
const BRANCH_Y: f32 = 48.0;
/// The branch's label chip: its gap from the port, and the lane's from the chip or the cards.
pub const CHIP_GAP: f32 = 14.0;
const LANE_GAP: f32 = 40.0;
/// Branches sharing a lane sit this far apart; a corner's curve starts this far before it.
const LANE_STEP: f32 = 12.0;
const CORNER: f32 = 16.0;
/// A card reached only by a branch goes this far right of the card it branches from: a card
/// and a lane.
const BRANCH_COLUMN: i32 = 352;

/// A card: Start, or the step at this index of `WorkflowEditor::steps`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Node {
    Start,
    Step(usize),
}

/// What shows of the canvas: a canvas point `p` shows at `p * zoom + offset` in the viewport.
pub struct Camera {
    pub offset: [f32; 2],
    pub zoom: f32,
    /// The viewport's size, as last drawn.
    pub size: [f32; 2],
    /// Panned or zoomed since the cards were last framed: until then, a resize frames them again.
    pub moved: bool,
    /// The same camera as the world element's live values, which scale about its centre.
    pub live_pan: Live<[f32; 2]>,
    pub live_zoom: Live<f32>,
}

impl Default for Camera {
    fn default() -> Camera {
        Camera {
            offset: [0.0, 0.0],
            zoom: 1.0,
            size: [0.0, 0.0],
            moved: false,
            live_pan: Live::new([0.0, 0.0]),
            live_zoom: Live::new(1.0),
        }
    }
}

impl Camera {
    pub fn world(&self, q: [f32; 2]) -> [f32; 2] {
        [(q[0] - self.offset[0]) / self.zoom, (q[1] - self.offset[1]) / self.zoom]
    }

    fn set(&mut self, offset: [f32; 2], zoom: f32) {
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.offset = offset;
        self.live_pan.set(Self::pan(self.size, offset, self.zoom));
        self.live_zoom.set(self.zoom);
    }

    /// The world element's pan that shows canvas point `p` at `p * zoom + offset` in a viewport
    /// of `size`. The element is the viewport's size and scales about its centre `c`, so it
    /// draws `p` at `c + (p - c) * zoom + pan`.
    pub fn pan(size: [f32; 2], offset: [f32; 2], zoom: f32) -> [f32; 2] {
        let c = [size[0] / 2.0, size[1] / 2.0];
        [offset[0] - c[0] * (1.0 - zoom), offset[1] - c[1] * (1.0 - zoom)]
    }

    /// Zoom by `factor`, keeping the canvas point under viewport point `q` where it is.
    fn zoom_about(&mut self, q: [f32; 2], factor: f32) {
        let p = self.world(q);
        let zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        self.set([q[0] - p[0] * zoom, q[1] - p[1] * zoom], zoom);
    }
}

/// What's selected on the canvas: a card, the line leaving a card, the branch leaving a step,
/// or a Run at once's line after its first (`Also(split, line)`, line 1 to 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selected {
    Card(Node),
    Line(Node),
    Branch(usize),
    Also(usize, usize),
}

/// A drag on the canvas, while it lasts.
#[derive(Clone, Copy, Debug)]
pub enum CanvasDrag {
    /// A card being moved, from where it was, with the other cards selected. `alone`: the card
    /// was one of several selected, pressed without Shift, so a press that doesn't move selects
    /// just it.
    Card { node: Node, from: Point, alone: bool },
    /// A line being drawn from `from`'s out-port to the pointer, at `to`; `was` is the step the
    /// line went to before it was picked up. `line` is which of a Run at once's lines, 0 for
    /// any other card's one line.
    Line { from: Node, line: usize, to: [f32; 2], was: Option<usize> },
    /// A branch being drawn from step `from`'s branch port, as `Line`.
    Branch { from: usize, to: [f32; 2], was: Option<usize> },
    /// A step from the palette, its ghost under the pointer at viewport point `at`; `into` is
    /// the line it would go into, by the card it leaves and which of its lines. `from_menu`:
    /// dragged out of the "Add a step" menu, which hides once the pointer moves.
    New { kind: StepType, at: [f32; 2], into: Option<(Node, usize)>, from_menu: bool },
    /// The background, from the camera's offset at the press.
    Pan { from: [f32; 2] },
    /// A box drawn with Shift from viewport point `from` to `to`, selecting the steps it touches.
    Select { from: [f32; 2], to: [f32; 2] },
}

fn snap(v: f32) -> i32 {
    ((v / GRID).round() * GRID) as i32
}

fn near_point(a: [f32; 2], b: [f32; 2], within: f32) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= within
}

/// Points along the line from out-port `a` down to in-port `b`, as it's drawn: a curve that
/// leaves and arrives upright, looping out when the in-port is above.
pub fn curve(a: [f32; 2], b: [f32; 2]) -> Vec<[f32; 2]> {
    let d = if b[1] < a[1] + 40.0 { 80.0 } else { ((b[1] - a[1]).abs() / 2.0).max(40.0) };
    let (c1, c2) = ([a[0], a[1] + d], [b[0], b[1] - d]);
    (0..=32)
        .map(|i| {
            let t = i as f32 / 32.0;
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            [
                w[0] * a[0] + w[1] * c1[0] + w[2] * c2[0] + w[3] * b[0],
                w[0] * a[1] + w[1] * c1[1] + w[2] * c2[1] + w[3] * b[1],
            ]
        })
        .collect()
}

/// A step's branch label: "If rejected" for an approval, "If it fails" for an agent's step,
/// "If no" for a decision. Waits and posts have no branch.
pub fn branch_word(kind: StepType) -> String {
    match kind {
        StepType::Approve => tr("If rejected"),
        StepType::Decide => tr("If no"),
        StepType::Ask | StepType::Wait | StepType::Post | StepType::Split | StepType::Join => tr("If it fails"),
    }
}

/// About how wide the branch's label chip is drawn: 11pt type and 6pt each side.
pub fn chip_width(kind: StepType) -> f32 {
    branch_word(kind).chars().count() as f32 * 6.0 + 12.0
}

/// The polyline through `corners`, each corner but the ends rounded by a quadratic curve whose
/// control point is the corner itself.
fn rounded(corners: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut out = corners.first().copied().into_iter().collect::<Vec<_>>();
    for w in corners.windows(3) {
        let (a, c, b) = (w[0], w[1], w[2]);
        let (da, db) = ((a[0] - c[0]).hypot(a[1] - c[1]), (b[0] - c[0]).hypot(b[1] - c[1]));
        let r = CORNER.min(da / 2.0).min(db / 2.0);
        if r <= 0.5 {
            out.push(c);
            continue;
        }
        let p0 = [c[0] + (a[0] - c[0]) * r / da, c[1] + (a[1] - c[1]) * r / da];
        let p2 = [c[0] + (b[0] - c[0]) * r / db, c[1] + (b[1] - c[1]) * r / db];
        for i in 0..=8 {
            let t = i as f32 / 8.0;
            let u = 1.0 - t;
            out.push([
                u * u * p0[0] + 2.0 * u * t * c[0] + t * t * p2[0],
                u * u * p0[1] + 2.0 * u * t * c[1] + t * t * p2[1],
            ]);
        }
    }
    out.extend(corners.last().copied().filter(|_| corners.len() > 1));
    out.dedup();
    out
}

/// The point half way along a polyline.
fn halfway(points: &[[f32; 2]]) -> Option<[f32; 2]> {
    let len = |w: &[[f32; 2]]| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
    let mut left = points.windows(2).map(len).sum::<f32>() / 2.0;
    for w in points.windows(2) {
        let l = len(w);
        if l >= left && l > 0.0 {
            let t = left / l;
            return Some([w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t]);
        }
        left -= l;
    }
    points.first().copied()
}

fn near_curve(points: &[[f32; 2]], p: [f32; 2], within: f32) -> bool {
    points.windows(2).any(|w| {
        let (a, b) = (w[0], w[1]);
        let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
        let len = vx * vx + vy * vy;
        let t = if len > 0.0 { (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / len).clamp(0.0, 1.0) } else { 0.0 };
        near_point(p, [a[0] + t * vx, a[1] + t * vy], within)
    })
}

impl WorkflowEditor {
    /// The pane is too narrow for the panel beside the canvas: it floats over it instead.
    pub fn narrow(&self) -> bool {
        Self::narrow_at(self.body_width)
    }

    /// [`Self::narrow`] for a pane `width` points wide; 0 is not yet laid out.
    pub fn narrow_at(width: f32) -> bool {
        width > 0.0 && width < 720.0
    }

    pub fn place(&self, node: Node) -> [f32; 2] {
        let at = match node {
            Node::Start => self.start_at,
            Node::Step(i) => self.steps.get(i).map_or(self.start_at, |s| s.at),
        };
        [at.x as f32, at.y as f32]
    }

    pub fn size(node: Node) -> [f32; 2] {
        match node {
            Node::Start => [START_W, START_H],
            Node::Step(_) => [STEP_W, STEP_H],
        }
    }

    /// Move a card. Start stays where it's put, as steps do: it's saved with the workflow.
    fn move_to(&mut self, node: Node, at: Point) {
        match node {
            Node::Start => self.start_at = at,
            Node::Step(i) => {
                if let Some(step) = self.steps.get_mut(i) {
                    step.at = at;
                }
            }
        }
    }

    /// The middle of a card's bottom edge, where its line leaves; a Run at once's first line's.
    pub fn out_port(&self, node: Node) -> [f32; 2] {
        self.out_port_at(node, 0)
    }

    /// Where a card's `line` leaves: the middle of its bottom edge, or a Run at once's lines
    /// spread evenly along it, the first at the left.
    pub fn out_port_at(&self, node: Node, line: usize) -> [f32; 2] {
        let ([x, y], [w, h]) = (self.place(node), Self::size(node));
        let count = self.line_count(node) as f32;
        [x + w * (line as f32 + 1.0) / (count + 1.0), y + h]
    }

    /// The middle of a step's top edge, where a line arrives.
    pub fn in_port(&self, step: usize) -> [f32; 2] {
        let [x, y] = self.place(Node::Step(step));
        [x + STEP_W / 2.0, y]
    }

    /// The step after `node`.
    pub fn next_of(&self, node: Node) -> Option<usize> {
        match node {
            Node::Start => self.first,
            Node::Step(i) => self.steps.get(i).and_then(|s| s.next),
        }
    }

    fn set_next(&mut self, node: Node, next: Option<usize>) {
        match node {
            Node::Start => self.first = next,
            Node::Step(i) => {
                if let Some(step) = self.steps.get_mut(i) {
                    step.next = next;
                }
            }
        }
    }

    /// Where step `i` branches to, if it does.
    pub fn branch_of(&self, i: usize) -> Option<usize> {
        self.steps.get(i).and_then(|s| s.branch).filter(|&b| b < self.steps.len())
    }

    /// Step `from` branches to `to`, or stops the workflow; never to itself, and only a kind
    /// that has a branch.
    pub fn set_branch(&mut self, from: usize, to: Option<usize>) {
        let to = to.filter(|&t| t != from && t < self.steps.len());
        if let Some(step) = self.steps.get_mut(from).filter(|s| s.kind.has_branch()) {
            step.branch = to;
        }
    }

    /// The steps reached from Start, in the order they run.
    pub fn chain(&self) -> Vec<usize> {
        let mut out = Vec::new();
        let mut at = self.first;
        while let Some(i) = at {
            if i >= self.steps.len() || out.contains(&i) {
                break;
            }
            out.push(i);
            at = self.steps[i].next;
        }
        out
    }

    /// Every step something reaches from Start, in the order they're numbered and saved, which
    /// the model decides (`WorkflowSpec::numbered`) so every client numbers steps alike.
    pub fn order(&self) -> Vec<usize> {
        let (graph, cards) = self.graph(|i| StepId(i as u32 + 1));
        graph.numbered().into_iter().map(|k| cards[k]).collect()
    }

    /// The cards as a workflow's steps, linked as they are here: Start's first step first, then
    /// the rest, every `next` written out and each card named by `id`. With the card each step
    /// came from. Only the links matter, so every card is an approval branching where it does.
    pub(super) fn graph(&self, id: impl Fn(usize) -> StepId) -> (WorkflowSpec, Vec<usize>) {
        let len = self.steps.len();
        let cards: Vec<usize> = match self.first.filter(|&f| f < len) {
            Some(first) => std::iter::once(first).chain((0..len).filter(|&i| i != first)).collect(),
            None => Vec::new(),
        };
        let steps = cards
            .iter()
            .map(|&i| {
                let step = &self.steps[i];
                let kind = match step.kind {
                    StepType::Split => StepKind::Split {
                        also: step.also.iter().flatten().filter(|&&n| n < len).map(|&n| id(n)).collect(),
                    },
                    StepType::Join => StepKind::Join {},
                    _ => StepKind::Approve { text: String::new(), on_reject: self.branch_of(i).map(&id) },
                };
                let next = step.next.filter(|&n| n < len).map_or(Next::End, |n| Next::Step(id(n)));
                Step { id: id(i), at: None, kind, next }
            })
            .collect();
        let spec = WorkflowSpec {
            name: String::new(),
            channel: ChannelId(0),
            trigger: None,
            steps,
            enabled: true,
            start_at: None,
        };
        (spec, cards)
    }

    /// A step's number, as the canvas shows it; `None` for one nothing reaches.
    pub fn number(&self, step: usize) -> Option<usize> {
        self.order().iter().position(|&i| i == step).map(|n| n + 1)
    }

    /// Every line, from the card it leaves (and which of its lines, for a Run at once) to the
    /// step it reaches.
    pub fn lines(&self) -> Vec<(Node, usize, usize)> {
        let mut out: Vec<_> = self.first.map(|i| (Node::Start, 0, i)).into_iter().collect();
        for (i, step) in self.steps.iter().enumerate() {
            out.extend(step.next.map(|n| (Node::Step(i), 0, n)));
            out.extend(step.also.iter().enumerate().filter_map(|(k, to)| to.map(|to| (Node::Step(i), k + 1, to))));
        }
        out.retain(|&(_, _, to)| to < self.steps.len());
        out
    }

    /// Every branch, from the step it leaves to the step it reaches.
    pub fn branches(&self) -> Vec<(usize, usize)> {
        (0..self.steps.len()).filter_map(|i| self.branch_of(i).map(|to| (i, to))).collect()
    }

    /// Whether a line or a branch reaches `step`.
    pub fn reached(&self, step: usize) -> bool {
        self.lines().iter().any(|&(_, _, to)| to == step) || self.branches().iter().any(|&(_, to)| to == step)
    }

    /// Whether `from` follows from `to`, so a line from `from` to `to` would make a loop of
    /// `next` links, which would never end.
    pub fn would_loop(&self, from: Node, to: usize) -> bool {
        // `seen` stops a walk round an old loop.
        let mut seen = Vec::new();
        let mut at = Some(to);
        while let Some(i) = at.filter(|i| !seen.contains(i)) {
            if Node::Step(i) == from {
                return true;
            }
            seen.push(i);
            at = self.steps.get(i).and_then(|s| s.next);
        }
        false
    }

    /// Whether a line from `from` may go to `to`: not to itself, and no loop. A step may have
    /// any number of lines coming in.
    pub fn can_connect(&self, from: Node, to: usize) -> bool {
        from != Node::Step(to) && to < self.steps.len() && !self.would_loop(from, to)
    }

    /// `from` goes on to `to`, or ends.
    pub fn reconnect(&mut self, from: Node, to: Option<usize>) {
        if to.is_some_and(|to| !self.can_connect(from, to)) {
            return;
        }
        self.set_next(from, to);
    }

    /// Take a step away: the cards before it go on to the one after, and branches to it stop the
    /// workflow instead. A Run at once and its Wait for all go together.
    pub fn remove_step(&mut self, index: usize) {
        let mut gone: Vec<usize> = std::iter::once(index).chain(self.partner(index)).collect();
        gone.sort_unstable();
        for &i in gone.iter().rev() {
            self.remove_one(i);
        }
    }

    /// Take one card away, as [`Self::remove_step`] says, leaving its partner.
    pub(super) fn remove_one(&mut self, index: usize) {
        if index >= self.steps.len() {
            return;
        }
        let next = self.steps[index].next.filter(|&n| n != index);
        if self.first == Some(index) {
            self.first = next;
        }
        for step in &mut self.steps {
            if step.next == Some(index) {
                step.next = next;
            }
            if step.branch == Some(index) {
                step.branch = None;
            }
            for to in step.also.iter_mut().filter(|to| **to == Some(index)) {
                *to = next;
            }
        }
        self.steps.remove(index);
        let shift = |n: usize| if n > index { n - 1 } else { n };
        self.first = self.first.filter(|&n| n != index).map(shift);
        for step in &mut self.steps {
            step.next = step.next.filter(|&n| n != index).map(shift);
            step.branch = step.branch.filter(|&n| n != index).map(shift);
            for to in &mut step.also {
                *to = to.filter(|&n| n != index).map(shift);
            }
        }
        self.select(None);
        self.hover_card = None;
        self.hover_line = None;
    }

    /// The chain's last card: where a new step goes after.
    fn last(&self) -> Node {
        self.chain().last().map_or(Node::Start, |&i| Node::Step(i))
    }

    /// Where a step goes after `node`: a gap below it, centred under it.
    pub fn after(&self, node: Node) -> Point {
        match node {
            Node::Start => {
                Point { x: self.start_at.x + ((START_W - STEP_W) / 2.0) as i32, y: self.start_at.y + FIRST_Y }
            }
            Node::Step(i) => self.steps.get(i).map_or(self.start_at, |s| Point { x: s.at.x, y: s.at.y + PITCH }),
        }
    }

    /// Add a step on the line `into` (the card it leaves, and which of its lines), so that line
    /// goes to it and it goes on where the line went. It gets its id now, above any id seen since
    /// the editor opened, so a branch can lead to it before it's saved, and it never takes the id
    /// of a removed step a run may still be on; the core keeps the ids it's given. A Run at once
    /// comes with its Wait for all.
    fn add(&mut self, step: StepFields, (node, line): (Node, usize)) {
        if step.kind == StepType::Split {
            return self.add_split(step, (node, line));
        }
        let i = self.push(step, self.line_to(node, line));
        self.set_line(node, line, Some(i));
        self.select(Some(Selected::Card(Node::Step(i))));
    }

    /// Put a new card at the end, going on to `next`, with a fresh id and serial. Its index.
    fn push(&mut self, step: StepFields, next: Option<usize>) -> usize {
        let i = self.steps.len();
        self.last_id = self.steps.iter().map(|s| s.id.0).fold(self.last_id, u32::max).saturating_add(1);
        let id = StepId(self.last_id);
        self.steps.push(StepFields { id, next, serial: self.next_serial, ..step });
        self.next_serial += 1;
        i
    }

    /// Cards with no position (saved before the canvas, or added by a client without one) go
    /// below the card before them in the chain; the first, in one column under Start. A card only
    /// a branch reaches goes in a second column, level with the step that branches to it, lower
    /// down if that spot is taken. Start goes above the first step, centred: a workflow saved
    /// with a place for it moves it there after.
    pub(super) fn lay_out(&mut self, placed: &[bool]) {
        let column = |k: usize| Point { x: 0, y: FIRST_Y + PITCH * k as i32 };
        let numbered = self.order();
        let loose = (0..self.steps.len()).filter(|i| !numbered.contains(i));
        let order: Vec<usize> = numbered.iter().copied().chain(loose).collect();
        let chain = self.chain();
        let mut done: Vec<bool> = (0..self.steps.len()).map(|i| placed.get(i).copied().unwrap_or(false)).collect();
        for (k, &i) in order.iter().enumerate() {
            if done[i] {
                continue;
            }
            let earlier = &order[..k];
            let by_branch = earlier.iter().copied().find(|&p| done[p] && self.steps[p].branch == Some(i));
            let by_next = earlier.iter().copied().find(|&p| done[p] && self.steps[p].next == Some(i));
            let before = k.checked_sub(1).map(|p| order[p]).filter(|&p| done[p]);
            // A Run at once's lines go side by side under it, and its Wait for all below them.
            let lined = self.split_place(i, &done);
            let mut at = match (lined, chain.contains(&i), by_next, by_branch) {
                (Some(at), ..) => at,
                (None, false, Some(p), _) => self.after(Node::Step(p)),
                (None, false, None, Some(p)) => {
                    let from = self.steps[p].at;
                    Point { x: from.x + BRANCH_COLUMN, y: from.y }
                }
                _ => match before {
                    Some(p) => self.after(Node::Step(p)),
                    None => column(k),
                },
            };
            if !chain.contains(&i) {
                let taken = |at: Point, steps: &[super::workflow::StepFields]| {
                    steps.iter().enumerate().any(|(j, s)| {
                        done[j] && (s.at.x - at.x).abs() < STEP_W as i32 && (s.at.y - at.y).abs() < STEP_H as i32
                    })
                };
                while taken(at, &self.steps) {
                    at.y += PITCH;
                }
            }
            self.steps[i].at = at;
            done[i] = true;
        }
        let centred = ((STEP_W - START_W) / 2.0) as i32;
        self.start_at = match self.first.and_then(|i| self.steps.get(i)) {
            Some(first) => Point { x: first.at.x + centred, y: first.at.y - FIRST_Y },
            None => Point { x: centred, y: 0 },
        };
        self.camera.moved = false;
    }

    /// Select a card or a line, or nothing, and no other card. The panel opens on a card, docked
    /// or floating.
    pub fn select(&mut self, selected: Option<Selected>) {
        self.group.clear();
        self.fields_menu = None;
        if matches!(selected, Some(Selected::Card(_))) {
            self.panel_floating = true;
            self.panel_hidden = false;
        }
        self.selected = selected;
    }

    /// The step selected, for the inspector.
    pub fn selected_step(&self) -> Option<usize> {
        match self.selected {
            Some(Selected::Card(Node::Step(i))) if i < self.steps.len() => Some(i),
            _ => None,
        }
    }

    /// Whether Start alone is selected, for the Start panel.
    pub fn selected_start(&self) -> bool {
        self.selected == Some(Selected::Card(Node::Start))
    }

    /// The box around every card, and the empty slot of a workflow with no steps.
    fn bounds(&self) -> [f32; 4] {
        let mut nodes = vec![Node::Start];
        nodes.extend((0..self.steps.len()).map(Node::Step));
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let mut grow = |[x, y]: [f32; 2], [w, h]: [f32; 2]| {
            b = [b[0].min(x), b[1].min(y), b[2].max(x + w), b[3].max(y + h)];
        };
        for node in nodes {
            grow(self.place(node), Self::size(node));
        }
        if self.steps.is_empty() {
            let slot = self.after(Node::Start);
            grow([slot.x as f32, slot.y as f32], [STEP_W, STEP_H]);
        }
        b
    }

    /// The camera's offset and zoom that frame the cards in a viewport of `size`: centred
    /// across, their top below the palette, at 75% to 100%. A workflow too long for that scrolls
    /// down rather than shrinking out of reading.
    pub fn framed(&self, [w, h]: [f32; 2]) -> Option<([f32; 2], f32)> {
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let [x0, y0, x1, y1] = self.bounds();
        let zoom = ((w - 2.0 * FIT_MARGIN) / (x1 - x0)).min((h - FIT_TOP - FIT_MARGIN) / (y1 - y0)).clamp(FIT_MIN, 1.0);
        Some(([w / 2.0 - (x0 + x1) / 2.0 * zoom, FIT_TOP - y0 * zoom], zoom))
    }

    /// Whether the whole of `node`'s card shows through a camera at `offset` and `zoom` on a
    /// viewport of `[w, h]` (the one the view draws with, which on the first frame isn't the
    /// camera yet). Before the viewport's size is known it counts as shown.
    pub fn in_view_at(&self, node: Node, offset: [f32; 2], zoom: f32, [w, h]: [f32; 2]) -> bool {
        let ([x, y], [cw, ch]) = (self.place(node), Self::size(node));
        let [left, top] = [x * zoom + offset[0], y * zoom + offset[1]];
        let [right, bottom] = [left + cw * zoom, top + ch * zoom];
        w <= 0.0 || h <= 0.0 || (left >= 0.0 && top >= 0.0 && right <= w && bottom <= h)
    }

    /// Pan, at the same zoom, so `node`'s card is in the middle of the viewport.
    pub fn centre_on(&mut self, node: Node) {
        let ([x, y], [cw, ch]) = (self.place(node), Self::size(node));
        let camera = &mut self.camera;
        let middle = [(x + cw / 2.0) * camera.zoom, (y + ch / 2.0) * camera.zoom];
        let offset = [camera.size[0] / 2.0 - middle[0], camera.size[1] / 2.0 - middle[1]];
        camera.moved = true;
        camera.set(offset, camera.zoom);
    }

    pub(super) fn fit(&mut self) {
        if let Some((offset, zoom)) = self.framed(self.camera.size) {
            self.camera.set(offset, zoom);
            self.camera.moved = false;
        }
    }

    /// The line within `within` of canvas point `p`, by the card it leaves and which of its lines.
    fn line_near(&self, p: [f32; 2], within: f32) -> Option<(Node, usize)> {
        self.lines()
            .into_iter()
            .find(|&(from, line, to)| near_curve(&curve(self.out_port_at(from, line), self.in_port(to)), p, within))
            .map(|(from, line, _)| (from, line))
    }

    /// The line or branch within `within` of canvas point `p`.
    fn link_near(&self, p: [f32; 2], within: f32) -> Option<Selected> {
        let line = self.line_near(p, within).map(|(from, line)| match (from, line) {
            (Node::Step(i), k) if k > 0 => Selected::Also(i, k),
            _ => Selected::Line(from),
        });
        line.or_else(|| {
            self.branch_routes()
                .into_iter()
                .find(|(_, _, points)| near_curve(points, p, within))
                .map(|(from, _, _)| Selected::Branch(from))
        })
    }

    /// Where a line is drawn from: its middle, where its remove button sits.
    pub fn line_middle(&self, from: Node, line: usize) -> Option<[f32; 2]> {
        let to = self.line_to(from, line)?;
        curve(self.out_port_at(from, line), self.in_port(to)).get(16).copied()
    }

    /// The middle of the branch leaving `from`, where its remove button sits.
    pub fn branch_middle(&self, from: usize) -> Option<[f32; 2]> {
        let (_, _, points) = self.branch_routes().into_iter().find(|&(f, _, _)| f == from)?;
        halfway(&points)
    }

    /// The middle of a step's right edge, where its branch leaves.
    pub fn branch_port(&self, step: usize) -> [f32; 2] {
        let [x, y] = self.place(Node::Step(step));
        [x + STEP_W, y + BRANCH_Y]
    }

    /// Each branch's path, from the step it leaves to just above the in-port it reaches. Every
    /// branch, down or up, goes right to a lane clear of the cards beside it, along it, then in
    /// over the step it reaches, so a loop never cuts through a card. Branches that would share
    /// a lane sit side by side, later ones (by their source's number) further right.
    pub fn branch_routes(&self) -> Vec<(usize, usize, Vec<[f32; 2]>)> {
        let order = self.order();
        let rank = |i: usize| order.iter().position(|&o| o == i).unwrap_or(order.len() + i);
        let mut branches = self.branches();
        branches.sort_by_key(|&(from, _)| rank(from));
        let mut nodes = vec![Node::Start];
        nodes.extend((0..self.steps.len()).map(Node::Step));
        let mut lanes: Vec<(f32, f32, f32)> = Vec::new();
        let mut out = Vec::new();
        for (from, to) in branches {
            let [x1, y1] = self.branch_port(from);
            let [x2, y2] = self.in_port(to);
            let (top, bottom) = (y1.min(y2 - LANE_GAP), y1.max(y2));
            let right = nodes
                .iter()
                .filter(|&&n| {
                    let ([_, y], [_, h]) = (self.place(n), Self::size(n));
                    y <= bottom && y + h >= top
                })
                .map(|&n| self.place(n)[0] + Self::size(n)[0])
                .fold(x1, f32::max);
            let kind = self.steps[from].kind;
            let mut lane = (x1 + chip_width(kind) + LANE_GAP).max(right + LANE_GAP);
            while let Some(&(l, _, _)) =
                lanes.iter().find(|&&(l, t, b)| (l - lane).abs() < LANE_STEP && t <= bottom && b >= top)
            {
                lane = l + LANE_STEP;
            }
            lanes.push((lane, top, bottom));
            let corners = [[x1, y1], [lane, y1], [lane, y2 - LANE_GAP], [x2, y2 - LANE_GAP], [x2, y2 - ARROW_GAP]];
            out.push((from, to, rounded(&corners)));
        }
        out
    }

    /// Take away what's selected: a line, a branch (the step then stops the workflow there), or
    /// the steps (Start stays).
    fn remove_selected(&mut self) -> bool {
        match self.selected {
            Some(Selected::Line(from)) => {
                self.set_next(from, None);
                self.selected = None;
                true
            }
            Some(Selected::Branch(from)) => {
                self.set_branch(from, None);
                self.selected = None;
                true
            }
            Some(Selected::Also(from, line)) => {
                self.set_line(Node::Step(from), line, None);
                self.selected = None;
                true
            }
            _ => self.remove_picked(),
        }
    }

    /// Whether window point `p` is over the palette or the zoom controls.
    fn over_controls(&self, p: [f32; 2]) -> bool {
        let inside = |r: &[f32; 4]| p[0] >= r[0] && p[1] >= r[1] && p[0] < r[0] + r[2] && p[1] < r[1] + r[3];
        inside(&self.palette) || inside(&self.zoom_rect)
    }

    /// The step whose in-port (or card) is under canvas point `p`, looking from the card drawn
    /// on top down (the view draws numbered steps in order, loose ones last), since a copy lies
    /// over its original.
    fn step_at(&self, p: [f32; 2]) -> Option<usize> {
        let order = self.order();
        let loose = (0..self.steps.len()).filter(|i| !order.contains(i));
        let drawn: Vec<usize> = order.iter().copied().chain(loose).collect();
        drawn.into_iter().rev().find(|&i| {
            let [x, y] = self.place(Node::Step(i));
            near_point(self.in_port(i), p, NEAR) || (p[0] >= x && p[0] <= x + STEP_W && p[1] >= y && p[1] <= y + STEP_H)
        })
    }
}

#[cfg(test)]
mod tests;
