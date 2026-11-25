//! A Run at once on the canvas: its lines, the Wait for all they meet at, adding and removing
//! lines, and the words for what's wrong with them.

use rtveli_core::model::{MAX_LINES, Point, WorkflowError};
use rtveli_i18n::{tr, trf};

use super::{Node, PITCH, Selected};
use crate::app::App;
use crate::app::workflow::{StepFields, StepType, WorkflowEditor};

/// How far apart a Run at once's lines are laid out: a card and a gap, on the grid.
const LINE_COLUMN: i32 = 288;
/// How many rows below its Run at once a new Wait for all goes: room for a step on each line.
const JOIN_ROWS: i32 = 3;

impl WorkflowEditor {
    /// How many lines leave a card: a Run at once's two to four, else one.
    pub fn line_count(&self, node: Node) -> usize {
        match node {
            Node::Step(i) => self.steps.get(i).map_or(1, |s| 1 + s.also.len()),
            Node::Start => 1,
        }
    }

    /// Where a card's `line` goes: its `next` for line 0, else a Run at once's other lines.
    pub fn line_to(&self, node: Node, line: usize) -> Option<usize> {
        match (node, line) {
            (_, 0) => self.next_of(node),
            (Node::Step(i), k) => self.steps.get(i)?.also.get(k - 1).copied().flatten(),
            (Node::Start, _) => None,
        }
    }

    /// A card's `line` goes to `to`, or nowhere.
    pub(super) fn set_line(&mut self, node: Node, line: usize, to: Option<usize>) {
        match (node, line) {
            (_, 0) => self.set_next(node, to),
            (Node::Step(i), k) => {
                if let Some(slot) = self.steps.get_mut(i).and_then(|s| s.also.get_mut(k - 1)) {
                    *slot = to;
                }
            }
            (Node::Start, _) => {}
        }
    }

    /// Where the lines of the Run at once at `split` start, in order; empty for another kind.
    pub fn lines_of(&self, split: usize) -> Vec<Option<usize>> {
        let Some(step) = self.steps.get(split).filter(|s| s.kind == StepType::Split) else { return Vec::new() };
        std::iter::once(step.next).chain(step.also.iter().copied()).collect()
    }

    /// The Wait for all the lines of the Run at once at `split` meet at: the first one a line
    /// reaches, along `next` before branches, as the model finds it.
    pub fn join_of(&self, split: usize) -> Option<usize> {
        self.lines_of(split).into_iter().flatten().find_map(|start| {
            let mut seen = vec![false; self.steps.len()];
            let mut to_visit = vec![start];
            while let Some(i) = to_visit.pop() {
                let Some(step) = self.steps.get(i) else { continue };
                if step.kind == StepType::Join {
                    return Some(i);
                }
                if step.kind == StepType::Split || std::mem::replace(&mut seen[i], true) {
                    continue;
                }
                // The stack takes `next` first.
                to_visit.extend(step.branch);
                to_visit.extend(step.next);
            }
            None
        })
    }

    /// The Run at once whose lines meet at the Wait for all at `join`.
    pub fn split_of(&self, join: usize) -> Option<usize> {
        (0..self.steps.len()).find(|&i| self.steps[i].kind == StepType::Split && self.join_of(i) == Some(join))
    }

    /// The card that goes with step `i`: a Run at once's Wait for all, or the other way round.
    pub(super) fn partner(&self, i: usize) -> Option<usize> {
        match self.steps.get(i)?.kind {
            StepType::Split => self.join_of(i),
            StepType::Join => self.split_of(i),
            _ => None,
        }
    }

    /// A Run at once on the line `into`, with its Wait for all three rows below it: both its
    /// lines go straight there, for steps to be dropped on, and the Wait for all goes on where
    /// the line went.
    pub(super) fn add_split(&mut self, split: StepFields, (node, line): (Node, usize)) {
        let went = self.line_to(node, line);
        let below = Point { x: split.at.x, y: split.at.y + JOIN_ROWS * PITCH };
        let i = self.push(split, None);
        let join = self.push(StepFields { at: below, ..StepFields::new(StepType::Join, None) }, went);
        self.steps[i].next = Some(join);
        self.steps[i].also = vec![Some(join)];
        self.set_line(node, line, Some(i));
        self.select(Some(Selected::Card(Node::Step(i))));
    }

    /// Where a card with no place goes when it starts a Run at once's line or is its Wait for
    /// all, by the cards `done` so far: a line's first step a row below the Run at once, the
    /// lines side by side and centred under it; the Wait for all under it, a row below the lowest
    /// card going to it. `None` for any other card.
    pub(super) fn split_place(&self, i: usize, done: &[bool]) -> Option<Point> {
        let splits = (0..self.steps.len()).filter(|&p| done[p] && self.steps[p].kind == StepType::Split);
        for p in splits {
            let (lines, at) = (self.lines_of(p), self.steps[p].at);
            if self.join_of(p) == Some(i) {
                let into = |s: &StepFields| s.next == Some(i) || s.also.contains(&Some(i));
                let ys = self.steps.iter().enumerate().filter(|&(j, s)| done[j] && into(s)).map(|(_, s)| s.at.y);
                return Some(Point { x: at.x, y: ys.max().unwrap_or(at.y) + PITCH });
            }
            if let Some(k) = lines.iter().position(|&s| s == Some(i)) {
                let shift = (2 * k as i32 - (lines.len() as i32 - 1)) * LINE_COLUMN / 2;
                return Some(Point { x: at.x + shift, y: at.y + PITCH });
            }
        }
        None
    }

    /// Another line for the Run at once at `split`, straight to its Wait for all; four at most.
    pub(super) fn add_chain(&mut self, split: usize) {
        if self.lines_of(split).len() >= MAX_LINES {
            return;
        }
        let join = self.join_of(split);
        if let Some(step) = self.steps.get_mut(split) {
            step.also.push(join);
        }
    }

    /// Take the Run at once's `line` away with the steps only it reaches; two lines stay at
    /// least. The lines after it move up a place.
    pub(super) fn remove_chain(&mut self, split: usize, line: usize) {
        let lines = self.lines_of(split);
        if lines.len() <= 2 || line >= lines.len() {
            return;
        }
        let join = self.join_of(split);
        let others: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|&(k, _)| k != line)
            .filter_map(|(_, &s)| s)
            .chain(join.and_then(|j| self.steps[j].next))
            .collect();
        let kept = self.reach(&others, join);
        let own = self.reach(&lines[line].into_iter().collect::<Vec<_>>(), join);
        let gone: Vec<u32> =
            (0..self.steps.len()).filter(|&i| own[i] && !kept[i]).map(|i| self.steps[i].serial).collect();
        let serial = self.steps[split].serial;
        let step = &mut self.steps[split];
        if line == 0 {
            step.next = step.also.remove(0);
        } else {
            step.also.remove(line - 1);
        }
        for gone in gone {
            if let Some(i) = self.steps.iter().position(|s| s.serial == gone) {
                self.remove_one(i);
            }
        }
        let split = self.steps.iter().position(|s| s.serial == serial);
        self.select(split.map(|i| Selected::Card(Node::Step(i))));
    }

    /// The steps `from` reaches by `next` and branches, short of `stop` and of any Run at once
    /// or Wait for all, by index.
    fn reach(&self, from: &[usize], stop: Option<usize>) -> Vec<bool> {
        let mut seen = vec![false; self.steps.len()];
        let mut to_visit = from.to_vec();
        while let Some(i) = to_visit.pop() {
            let Some(step) = self.steps.get(i) else { continue };
            if Some(i) == stop || matches!(step.kind, StepType::Split | StepType::Join) {
                continue;
            }
            if !std::mem::replace(&mut seen[i], true) {
                to_visit.extend(step.next.into_iter().chain(step.branch));
            }
        }
        seen
    }
}

impl App {
    /// The panel's "Add a chain".
    pub fn add_chain(&mut self, split: usize) {
        self.workflow_editor.add_chain(split);
    }

    /// A line's "Remove this chain".
    pub fn remove_chain(&mut self, split: usize, line: usize) {
        self.workflow_editor.remove_chain(split, line);
    }
}

/// What's wrong with a workflow's lines that run at once, in the person's words: the core's
/// English, translated. `None` for any other error, which the core says.
pub fn split_error(error: &WorkflowError) -> Option<String> {
    use WorkflowError as E;
    let n = match error {
        E::LineGone(n)
        | E::SplitLines(n)
        | E::SplitSameStart(n)
        | E::LineNoJoin(n)
        | E::SplitTwoJoins(n)
        | E::JoinAlone(n)
        | E::JoinShared(n)
        | E::LinesShare(n)
        | E::LeavesLine(n)
        | E::EntersLine(n) => n.to_string(),
        E::SplitInSplit => return Some(tr("A Run at once can't be inside another one yet.")),
        _ => return None,
    };
    let number = [("number", n.as_str())];
    Some(match error {
        E::LineGone(_) => trf("A line from step {number} goes to a step that was removed.", &number),
        E::SplitLines(_) => trf("Step {number} needs two to four lines to run at once.", &number),
        E::SplitSameStart(_) => {
            trf("Two lines from step {number} start at the same step. Give each line its own steps.", &number)
        }
        E::LineNoJoin(_) => trf("A line from step {number} never reaches Wait for all.", &number),
        E::SplitTwoJoins(_) => trf("The lines from step {number} must all meet at the same Wait for all.", &number),
        E::JoinAlone(_) => {
            trf("Step {number} is a Wait for all, so only the lines of its Run at once can lead to it.", &number)
        }
        E::JoinShared(_) => {
            trf("Step {number} is a Wait for all that more than one Run at once leads to. Give each its own.", &number)
        }
        E::LinesShare(_) => {
            trf("Step {number} is on more than one line that runs at once. Give each line its own steps.", &number)
        }
        E::LeavesLine(_) => trf(
            "Step {number} is on a line that runs at once, so it can only go on along its line, to its Wait for \
             all, or stop.",
            &number,
        ),
        _ => trf("Step {number} is on a line that runs at once, so only steps on that line can lead to it.", &number),
    })
}
