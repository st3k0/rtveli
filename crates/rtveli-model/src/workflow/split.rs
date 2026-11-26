//! Running steps at once: a Split starts two to four lines, each a chain of steps of its own,
//! that meet at one Join. How such a workflow is checked and numbered.

use super::{StepKind, WorkflowError, WorkflowSpec};

/// The most lines one Run at once has.
pub const MAX_LINES: usize = 4;

/// A line's letter, A to D, from its thread's id (1 to 4); `None` outside a Run at once.
pub fn line_letter(thread: u32) -> Option<char> {
    (1..=MAX_LINES as u32).contains(&thread).then(|| char::from(b'A' + (thread - 1) as u8))
}

/// What a line reaches from its first step by `next` and branches: its own steps, in the order
/// found, the Joins it arrives at, and the Splits it goes to (with the step that goes there).
struct Line {
    steps: Vec<usize>,
    joins: Vec<usize>,
    splits: Vec<(Option<usize>, usize)>,
}

impl WorkflowSpec {
    fn is_split(&self, index: usize) -> bool {
        matches!(self.steps.get(index).map(|s| &s.kind), Some(StepKind::Split { .. }))
    }

    fn is_join(&self, index: usize) -> bool {
        matches!(self.steps.get(index).map(|s| &s.kind), Some(StepKind::Join {}))
    }

    /// Where the lines of the Split at `index` start, in order: its `next`, then each of `also`.
    /// `None` for a line that leads nowhere (or to a step that was removed).
    pub fn lines_of(&self, index: usize) -> Vec<Option<usize>> {
        let Some(step) = self.steps.get(index) else { return Vec::new() };
        std::iter::once(self.next_of(index)).chain(step.also().iter().map(|&id| self.step_index(id))).collect()
    }

    /// The Join the lines of the Split at `index` meet at: the first one a line reaches.
    pub fn join_of(&self, index: usize) -> Option<usize> {
        self.lines_of(index).into_iter().flatten().find_map(|start| self.line_from(start).joins.first().copied())
    }

    /// The steps on line `line` (0 for the first) of the Split at `index`, its Join left out.
    pub fn line_steps(&self, index: usize, line: usize) -> Vec<usize> {
        self.lines_of(index).get(line).copied().flatten().map(|start| self.line_from(start).steps).unwrap_or_default()
    }

    fn line_from(&self, start: usize) -> Line {
        let mut line = Line { steps: Vec::new(), joins: Vec::new(), splits: Vec::new() };
        let mut seen = vec![false; self.steps.len()];
        let mut to_visit = vec![(None, start)];
        while let Some((from, i)) = to_visit.pop() {
            if self.is_join(i) {
                if !line.joins.contains(&i) {
                    line.joins.push(i);
                }
            } else if self.is_split(i) {
                line.splits.push((from, i));
            } else if !std::mem::replace(&mut seen[i], true) {
                line.steps.push(i);
                // Reversed, so the stack takes `next` first.
                let links: Vec<usize> = self.links(i).collect();
                to_visit.extend(links.into_iter().rev().map(|to| (Some(i), to)));
            }
        }
        line
    }

    /// Every Run at once has two to four lines that start at different steps, never share a
    /// step, and meet at one Join of their own; nothing outside a line leads into it, and a line
    /// leads only along itself, to its Join, or to the end of the run.
    pub(super) fn validate_splits(&self) -> Result<(), WorkflowError> {
        let count = self.steps.len();
        let mut owner: Vec<Option<usize>> = vec![None; count];
        let mut shared = None;
        let mut joins: Vec<Option<usize>> = vec![None; count];
        // Each line's steps, with its Split, and the steps that go back to their own Split.
        let mut lines = Vec::new();
        let mut back = Vec::new();
        for split in (0..count).filter(|&i| self.is_split(i)) {
            let number = split + 1;
            let starts = self.lines_of(split);
            if !(2..=MAX_LINES).contains(&starts.len()) || starts.contains(&None) {
                return Err(WorkflowError::SplitLines(number));
            }
            let starts: Vec<usize> = starts.into_iter().flatten().collect();
            if starts.iter().enumerate().any(|(k, start)| starts[..k].contains(start)) {
                return Err(WorkflowError::SplitSameStart(number));
            }
            let mut join = None;
            for &start in &starts {
                let line = self.line_from(start);
                for &(from, to) in &line.splits {
                    match from {
                        Some(from) if to == split => back.push(from),
                        _ => return Err(WorkflowError::SplitInSplit),
                    }
                }
                match (line.joins.as_slice(), join) {
                    ([], _) => return Err(WorkflowError::LineNoJoin(number)),
                    ([one], None) => join = Some(*one),
                    ([one], Some(join)) if *one == join => {}
                    _ => return Err(WorkflowError::SplitTwoJoins(number)),
                }
                for &step in &line.steps {
                    if owner[step].replace(split).is_some() {
                        shared = shared.or(Some(step));
                    }
                }
                lines.push((split, line.steps));
            }
            joins[split] = join;
        }
        // Each Join belongs to one Split.
        for join in (0..count).filter(|&i| self.is_join(i)) {
            match joins.iter().filter(|&&j| j == Some(join)).count() {
                0 => return Err(WorkflowError::JoinAlone(join + 1)),
                1 => {}
                _ => return Err(WorkflowError::JoinShared(join + 1)),
            }
        }
        // The run outside the lines: a Split goes straight on to its Join.
        let mut outside = vec![false; count];
        let mut to_visit = vec![0];
        while let Some(i) = to_visit.pop() {
            if i >= count || std::mem::replace(&mut outside[i], true) {
                continue;
            }
            if self.is_split(i) {
                to_visit.extend(joins[i]);
                continue;
            }
            for to in self.links(i) {
                if self.is_join(to) && owner[i].is_none() {
                    return Err(WorkflowError::JoinAlone(to + 1));
                }
                to_visit.push(to);
            }
        }
        // A step both a line and the run outside reach: a step on the way to the Join was
        // entered from outside; any other, the line left for.
        for (split, steps) in &lines {
            let Some(&step) = steps.iter().find(|&&s| outside[s]) else { continue };
            if joins[*split].is_some_and(|join| self.reaches(step, join)) {
                return Err(WorkflowError::EntersLine(step + 1));
            }
            let from = steps.iter().find(|&&s| !outside[s] && self.links(s).any(|to| to == step));
            return Err(match from {
                Some(&from) => WorkflowError::LeavesLine(from + 1),
                None => WorkflowError::EntersLine(step + 1),
            });
        }
        if let Some(step) = shared {
            return Err(WorkflowError::LinesShare(step + 1));
        }
        match back.first() {
            Some(&from) => Err(WorkflowError::LeavesLine(from + 1)),
            None => Ok(()),
        }
    }

    /// Where the step at `index` can go: its `next`, and its branch.
    fn links(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        let branch = self.steps[index].branch().and_then(|id| self.step_index(id));
        self.next_of(index).into_iter().chain(branch)
    }

    /// Whether `from` leads to the Join at `join` without passing a Split or another Join.
    fn reaches(&self, from: usize, join: usize) -> bool {
        let mut seen = vec![false; self.steps.len()];
        let mut to_visit = vec![from];
        while let Some(i) = to_visit.pop() {
            if i == join {
                return true;
            }
            if self.is_split(i) || self.is_join(i) || std::mem::replace(&mut seen[i], true) {
                continue;
            }
            to_visit.extend(self.links(i));
        }
        false
    }

    /// Put the steps from `from` in order: along its `next` links up to `until` (a Join, which
    /// isn't placed), a Split's lines and then its Join in place of the Split's `next`; then each
    /// step that only a branch from these reaches, followed the same way.
    pub(super) fn place_block(
        &self,
        from: Option<usize>,
        until: Option<usize>,
        placed: &mut [bool],
        order: &mut Vec<usize>,
    ) {
        let begin = order.len();
        self.follow(from, until, placed, order);
        let mut k = begin;
        while k < order.len() {
            let branch = self.steps[order[k]].branch().and_then(|id| self.step_index(id));
            self.follow(branch, until, placed, order);
            k += 1;
        }
    }

    fn follow(&self, from: Option<usize>, until: Option<usize>, placed: &mut [bool], order: &mut Vec<usize>) {
        let mut at = from;
        while let Some(i) = at.filter(|&i| Some(i) != until && !placed[i]) {
            placed[i] = true;
            order.push(i);
            at = if self.is_split(i) {
                let join = self.join_of(i);
                for start in self.lines_of(i) {
                    self.place_block(start, join, placed, order);
                }
                join
            } else {
                self.next_of(i)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Next, Run, RunId, RunStatus, RunStep, RunTrigger, Step, StepId, StepOutcome, Thread};
    use super::super::{ThreadStatus, WorkflowId};
    use super::*;
    use crate::{AgentId, ChannelId, Timestamp};

    fn ask(text: &str) -> StepKind {
        StepKind::Ask { agent: AgentId(1), text: text.into(), on_fail: None }
    }

    fn split(also: &[u32]) -> StepKind {
        StepKind::Split { also: also.iter().map(|&id| StepId(id)).collect() }
    }

    /// Steps with ids 1, 2, 3… in this order, each going on to the following one unless `next`
    /// says otherwise.
    fn flow(steps: Vec<(StepKind, Next)>) -> WorkflowSpec {
        let steps = steps
            .into_iter()
            .enumerate()
            .map(|(i, (kind, next))| Step { id: StepId(i as u32 + 1), at: None, kind, next })
            .collect();
        WorkflowSpec {
            name: "Release".into(),
            channel: ChannelId(1),
            trigger: None,
            steps,
            enabled: true,
            start_at: None,
        }
    }

    /// 1 writes; 2 splits into lines 3 and 4, which meet at 5; 6 publishes.
    fn two_lines() -> WorkflowSpec {
        flow(vec![
            (ask("Write."), Next::Following),
            (split(&[4]), Next::Following),
            (ask("Review."), Next::Step(StepId(5))),
            (ask("Notes."), Next::Following),
            (StepKind::Join {}, Next::Following),
            (ask("Publish."), Next::Following),
        ])
    }

    #[test]
    fn a_split_and_its_join_round_trip() {
        let spec = two_lines();
        assert_eq!(spec.validate(), Ok(()));
        let json = serde_json::to_string(&spec.steps[1..5]).unwrap();
        assert_eq!(
            json,
            r#"[{"id":2,"type":"split","also":[4]},{"id":3,"type":"ask","agent":1,"text":"Review.","next":5},{"id":4,"type":"ask","agent":1,"text":"Notes."},{"id":5,"type":"join"}]"#
        );
        assert_eq!(serde_json::from_str::<Vec<Step>>(&json).unwrap(), spec.steps[1..5]);
        let split = &spec.steps[1];
        assert_eq!((split.also(), split.branch(), split.text(), split.agent()), (&[StepId(4)][..], None, "", None));
        assert_eq!((spec.lines_of(1), spec.join_of(1)), (vec![Some(2), Some(3)], Some(4)));
        assert_eq!(
            (line_letter(0), line_letter(1), line_letter(4), line_letter(5)),
            (None, Some('A'), Some('D'), None)
        );
    }

    #[test]
    fn a_split_has_two_to_four_lines_that_start_apart() {
        let mut one = two_lines();
        one.steps[1].kind = split(&[]);
        assert_eq!(one.validate(), Err(WorkflowError::Unreachable(4)));
        one.steps[3].next = Next::End;
        one.steps.remove(3);
        assert_eq!(one.validate(), Err(WorkflowError::SplitLines(2)));
        assert_eq!(WorkflowError::SplitLines(2).to_string(), "Step 2 needs two to four lines to run at once.");

        let mut five = two_lines();
        five.steps[1].kind = split(&[4, 5, 5, 5]);
        assert_eq!(five.validate(), Err(WorkflowError::SplitLines(2)));

        let mut same = two_lines();
        same.steps[1].kind = split(&[3]);
        assert_eq!(same.validate(), Err(WorkflowError::Unreachable(4)));
        same.steps[1].kind = split(&[4, 4]);
        assert_eq!(same.validate(), Err(WorkflowError::SplitSameStart(2)));

        let mut gone = two_lines();
        gone.steps[1].kind = split(&[4, 9]);
        assert_eq!(gone.validate(), Err(WorkflowError::LineGone(2)));
        assert_eq!(WorkflowError::LineGone(2).to_string(), "A line from step 2 goes to a step that was removed.");

        let mut empty = two_lines();
        empty.steps[1].kind = split(&[4, 5]);
        assert_eq!(empty.validate(), Ok(()), "a line straight to Wait for all arrives at once");
    }

    #[test]
    fn every_line_meets_at_one_join() {
        let mut stops = two_lines();
        stops.steps[2].next = Next::End;
        stops.steps[3].next = Next::End;
        assert_eq!(stops.validate(), Err(WorkflowError::Unreachable(5)));
        stops.steps.truncate(4);
        assert_eq!(stops.validate(), Err(WorkflowError::LineNoJoin(2)));
        assert_eq!(WorkflowError::LineNoJoin(2).to_string(), "A line from step 2 never reaches Wait for all.");

        // A line may stop the run on the way: a rejection without a branch, or a stop.
        let mut may_stop = two_lines();
        may_stop.steps[2].kind = StepKind::Decide { agent: AgentId(1), question: "Fine?".into(), on_no: None };
        assert_eq!(may_stop.validate(), Ok(()));

        let mut two = flow(vec![
            (split(&[3]), Next::Following),
            (ask("A"), Next::Step(StepId(4))),
            (ask("B"), Next::Step(StepId(5))),
            (StepKind::Join {}, Next::End),
            (StepKind::Join {}, Next::End),
        ]);
        assert_eq!(two.validate(), Err(WorkflowError::SplitTwoJoins(1)));
        two.steps[2].next = Next::Step(StepId(4));
        assert_eq!(two.validate(), Err(WorkflowError::Unreachable(5)));
    }

    #[test]
    fn each_join_belongs_to_one_split() {
        let mut alone = two_lines();
        alone.steps[0].kind = StepKind::Approve { text: "Go?".into(), on_reject: Some(StepId(5)) };
        assert_eq!(alone.validate(), Err(WorkflowError::JoinAlone(5)));
        assert_eq!(
            WorkflowError::JoinAlone(5).to_string(),
            "Step 5 is a Wait for all, so only the lines of its Run at once can lead to it."
        );

        // Approved, one Run at once; rejected, another; both meet at step 5.
        let shared = flow(vec![
            (StepKind::Approve { text: "Go?".into(), on_reject: Some(StepId(6)) }, Next::Following),
            (split(&[4]), Next::Following),
            (ask("A"), Next::Step(StepId(5))),
            (ask("B"), Next::Following),
            (StepKind::Join {}, Next::End),
            (split(&[8]), Next::Following),
            (ask("C"), Next::Step(StepId(5))),
            (ask("D"), Next::Step(StepId(5))),
        ]);
        assert_eq!(shared.validate(), Err(WorkflowError::JoinShared(5)));
        assert_eq!(
            WorkflowError::JoinShared(5).to_string(),
            "Step 5 is a Wait for all that more than one Run at once leads to. Give each its own."
        );
    }

    #[test]
    fn lines_share_no_step_and_keep_their_loops_to_themselves() {
        let mut shared = two_lines();
        shared.steps[2].kind = StepKind::Ask { agent: AgentId(1), text: "Review.".into(), on_fail: Some(StepId(4)) };
        assert_eq!(shared.validate(), Err(WorkflowError::LinesShare(4)));
        assert_eq!(
            WorkflowError::LinesShare(4).to_string(),
            "Step 4 is on more than one line that runs at once. Give each line its own steps."
        );

        // A loop inside its line is fine.
        let mut looped = two_lines();
        looped.steps[3].kind = StepKind::Ask { agent: AgentId(1), text: "Notes.".into(), on_fail: Some(StepId(4)) };
        assert_eq!(looped.validate(), Ok(()));

        let mut back_to_split = two_lines();
        back_to_split.steps[3].kind = StepKind::Ask { agent: AgentId(1), text: "N".into(), on_fail: Some(StepId(2)) };
        assert_eq!(back_to_split.validate(), Err(WorkflowError::LeavesLine(4)));

        let mut back_before = two_lines();
        back_before.steps[3].kind = StepKind::Ask { agent: AgentId(1), text: "N".into(), on_fail: Some(StepId(1)) };
        assert_eq!(back_before.validate(), Err(WorkflowError::LeavesLine(4)));

        let mut past_join = two_lines();
        past_join.steps[3].kind = StepKind::Ask { agent: AgentId(1), text: "N".into(), on_fail: Some(StepId(6)) };
        assert_eq!(past_join.validate(), Err(WorkflowError::LeavesLine(4)));
        assert_eq!(
            WorkflowError::LeavesLine(4).to_string(),
            "Step 4 is on a line that runs at once, so it can only go on along its line, to its Wait for all, or stop."
        );

        let mut into_line = two_lines();
        into_line.steps[5].kind = StepKind::Ask { agent: AgentId(1), text: "P".into(), on_fail: Some(StepId(3)) };
        assert_eq!(into_line.validate(), Err(WorkflowError::EntersLine(3)));
        assert_eq!(
            WorkflowError::EntersLine(3).to_string(),
            "Step 3 is on a line that runs at once, so only steps on that line can lead to it."
        );
    }

    #[test]
    fn a_split_inside_a_line_is_refused_for_now() {
        let nested = flow(vec![
            (split(&[6]), Next::Following),
            (split(&[4]), Next::Following),
            (ask("A"), Next::Step(StepId(5))),
            (ask("B"), Next::Following),
            (StepKind::Join {}, Next::Step(StepId(7))),
            (ask("C"), Next::Following),
            (StepKind::Join {}, Next::Following),
        ]);
        assert_eq!(nested.validate(), Err(WorkflowError::SplitInSplit));
        assert_eq!(WorkflowError::SplitInSplit.to_string(), "A Run at once can't be inside another one yet.");
    }

    #[test]
    fn a_split_is_put_in_order_with_its_lines_then_its_join() {
        // As a canvas might list them: the join first, line B before line A, a branch in line A.
        let mut spec = flow(vec![
            (ask("Write."), Next::Step(StepId(4))),
            (StepKind::Join {}, Next::Step(StepId(7))),
            (ask("B"), Next::Step(StepId(2))),
            (split(&[3]), Next::Step(StepId(5))),
            (StepKind::Approve { text: "A".into(), on_reject: Some(StepId(6)) }, Next::Step(StepId(2))),
            (ask("Fix A."), Next::Step(StepId(5))),
            (ask("Publish."), Next::End),
        ]);
        assert_eq!(spec.validate(), Ok(()));
        assert_eq!(spec.numbered(), [0, 3, 4, 5, 2, 1, 6]);
        spec.put_in_order();
        let saved: Vec<_> = spec.steps.iter().map(|s| (s.id.0, s.next)).collect();
        assert_eq!(
            saved,
            [
                (1, Next::Following),
                (4, Next::Following),
                (5, Next::Step(StepId(2))),
                (6, Next::Step(StepId(5))),
                (3, Next::Following),
                (2, Next::Following),
                (7, Next::Following),
            ]
        );
        assert_eq!(spec.validate(), Ok(()));
        let again = spec.clone();
        spec.put_in_order();
        assert_eq!(spec, again, "already in order");
    }

    fn run(threads: Vec<Thread>) -> Run {
        Run {
            id: RunId(1),
            workflow: WorkflowId(1),
            trigger: RunTrigger::Manual,
            status: RunStatus::Running,
            step: 0,
            step_id: StepId(1),
            started_at: Timestamp(0),
            finished_at: None,
            resume_at: None,
            path: Vec::new(),
            threads,
            event: None,
            from_step: None,
        }
    }

    fn thread(id: u32, step: u32, status: ThreadStatus) -> Thread {
        Thread { id, step_id: StepId(step), step: step as usize - 1, status, resume_at: None }
    }

    #[test]
    fn a_run_sums_its_threads_up_for_older_clients() {
        let mut both = run(vec![thread(1, 3, ThreadStatus::AwaitingApproval), thread(2, 4, ThreadStatus::Running)]);
        both.sum_up();
        assert_eq!((both.status, both.step, both.step_id), (RunStatus::Running, 2, StepId(3)));
        assert!(both.awaits_approval(), "one line waits for you while the other works");
        both.threads[1].status = ThreadStatus::AwaitingApproval;
        both.sum_up();
        assert_eq!(both.status, RunStatus::AwaitingApproval, "every live thread waits for you");
        both.threads[0].status = ThreadStatus::Arrived;
        both.threads[1].resume_at = Some(Timestamp(9));
        both.threads[1].status = ThreadStatus::Running;
        both.sum_up();
        assert_eq!((both.status, both.step_id, both.resume_at), (RunStatus::Running, StepId(4), Some(Timestamp(9))));

        let json = serde_json::to_string(&both.threads).unwrap();
        assert_eq!(
            json,
            r#"[{"id":1,"step_id":3,"step":2,"status":"arrived"},{"id":2,"step_id":4,"step":3,"status":"running","resume_at":9}]"#
        );
        let step = RunStep {
            step: StepId(3),
            number: 3,
            started_at: Timestamp(1),
            finished_at: None,
            outcome: StepOutcome::Running,
            thread: 2,
        };
        let json = serde_json::to_string(&step).unwrap();
        assert!(json.ends_with(r#""thread":2}"#), "{json}");
        assert_eq!(serde_json::from_str::<RunStep>(&json).unwrap(), step);
    }

    #[test]
    fn runs_saved_before_threads_read_as_one() {
        let old: Run = serde_json::from_str(
            r#"{"id":1,"workflow":1,"trigger":"manual","status":"awaiting_approval","step":1,"step_id":2,"started_at":5,"finished_at":null,"path":[{"step":2,"number":2,"started_at":5,"finished_at":null,"outcome":{"type":"waiting"}}]}"#,
        )
        .unwrap();
        assert_eq!(old.path[0].thread, 0);
        assert!(old.threads.is_empty());
        assert_eq!(old.live_threads(), [thread(0, 2, ThreadStatus::AwaitingApproval)]);
        assert!(old.awaits_approval());
        let over = Run { status: RunStatus::Done, ..old };
        assert_eq!(over.live_threads(), []);
        assert!(!over.awaits_approval());
        let json = serde_json::to_string(&over).unwrap();
        assert!(!json.contains("threads") && !json.contains("thread"), "{json}");
    }
}
