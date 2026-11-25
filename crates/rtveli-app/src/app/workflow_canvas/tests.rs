use super::*;

fn editor(steps: usize) -> WorkflowEditor {
    let mut e = WorkflowEditor {
        steps: (0..steps).map(|_| StepFields::new(StepType::Approve, None)).collect(),
        ..WorkflowEditor::default()
    };
    for i in 0..steps.saturating_sub(1) {
        e.steps[i].next = Some(i + 1);
    }
    e.first = (steps > 0).then_some(0);
    e.lay_out(&vec![false; steps]);
    e
}

#[test]
fn steps_without_places_line_up_under_start() {
    let e = editor(3);
    assert_eq!(e.start_at, Point { x: 0, y: 0 });
    assert_eq!(e.steps.iter().map(|s| s.at.y).collect::<Vec<_>>(), [112, 256, 400]);
    assert_eq!(e.out_port(Node::Start)[0], e.in_port(0)[0], "Start's middle is above the steps'");
}

#[test]
fn unplaced_steps_go_below_the_one_before_them() {
    let mut e = editor(3);
    e.steps[0].at = Point { x: 400, y: 608 };
    e.lay_out(&[true, false, false]);
    assert_eq!(
        e.steps.iter().map(|s| s.at).collect::<Vec<_>>(),
        [Point { x: 400, y: 608 }, Point { x: 400, y: 608 + PITCH }, Point { x: 400, y: 608 + 2 * PITCH },]
    );
    assert_eq!(e.start_at, Point { x: 400, y: 608 - FIRST_Y }, "Start sits above the first");
}

#[test]
fn start_stays_where_it_is_put() {
    let mut e = editor(2);
    e.move_to(Node::Start, Point { x: 320, y: -64 });
    e.move_to(Node::Step(0), Point { x: 64, y: 320 });
    assert_eq!(e.start_at, Point { x: 320, y: -64 }, "it doesn't follow the first step");
    e.remove_step(0);
    assert_eq!(e.first, Some(0), "Start goes on to the step after the one taken away");
    assert_eq!(e.start_at, Point { x: 320, y: -64 });
}

#[test]
fn several_lines_may_come_into_a_step_but_never_a_loop() {
    let mut e = editor(3);
    e.reconnect(Node::Step(0), Some(2));
    assert_eq!(e.chain(), [0, 2]);
    assert_eq!(e.next_of(Node::Step(1)), Some(2), "1 still goes on to 2");
    e.reconnect(Node::Step(2), Some(1));
    assert_eq!(e.next_of(Node::Step(2)), None, "2 → 1 → 2 would go round for ever");
    assert!(e.can_connect(Node::Step(1), 0), "0 may have a second way in");
    e.first = None;
    assert!(!e.can_connect(Node::Step(2), 0), "0 → 2 → 0 loops");
    assert!(e.can_connect(Node::Start, 0));
    assert!(!e.can_connect(Node::Step(1), 1));
}

#[test]
fn steps_only_a_branch_reaches_are_numbered_after_the_chain() {
    let mut e = editor(4);
    // 0 → 1, with 1 branching to 3 and 0 to 2; 2 goes on to 3.
    e.steps[1].next = None;
    e.steps[2].next = Some(3);
    e.steps[1].branch = Some(3);
    e.steps[0].branch = Some(2);
    assert_eq!(e.chain(), [0, 1]);
    assert_eq!(e.order(), [0, 1, 2, 3], "2 by step 0's branch, then 3, which it goes on to");
    e.steps[2].next = None;
    e.steps[0].branch = None;
    assert_eq!(e.order(), [0, 1, 3]);
    assert_eq!(e.number(2), None, "nothing reaches 2");
}

#[test]
fn a_card_only_a_branch_reaches_goes_beside_the_one_it_branches_from() {
    let mut e = editor(3);
    e.steps[1].next = None;
    e.steps[1].branch = Some(2);
    e.lay_out(&[false; 3]);
    assert_eq!(e.steps[2].at, Point { x: e.steps[1].at.x + BRANCH_COLUMN, y: e.steps[1].at.y });
}

#[test]
fn a_branch_up_goes_round_the_cards_to_the_right() {
    let mut e = editor(3);
    e.steps[2].branch = Some(0);
    let (from, to, points) = e.branch_routes().remove(0);
    assert_eq!((from, to), (2, 0));
    let right = e.steps.iter().map(|s| s.at.x as f32 + STEP_W).fold(0.0, f32::max);
    let lane = points.iter().map(|p| p[0]).fold(0.0, f32::max);
    assert!(lane >= right + LANE_GAP, "the lane {lane} is clear of the cards {right}");
    let end = points.last().copied().unwrap_or_default();
    assert_eq!(end, [e.in_port(0)[0], e.in_port(0)[1] - ARROW_GAP], "it ends on the in-port's stem");
}

#[test]
fn removing_a_step_stops_the_branches_to_it() {
    let mut e = editor(3);
    e.steps[1].branch = Some(2);
    e.steps[2].branch = Some(0);
    e.remove_step(2);
    assert_eq!(e.steps[1].branch, None);
    assert_eq!(e.chain(), [0, 1]);
}

#[test]
fn a_new_step_never_takes_the_id_of_one_removed() {
    let mut e = editor(3);
    for (i, step) in e.steps.iter_mut().enumerate() {
        step.id = StepId(i as u32 + 1);
    }
    e.last_id = 3;
    e.remove_step(2);
    e.add(StepFields::new(StepType::Approve, None), (Node::Step(1), 0));
    assert_eq!(e.steps[2].id, StepId(4));
}

#[test]
fn zooming_keeps_the_point_under_the_pointer() {
    let mut camera = Camera { size: [800.0, 600.0], ..Camera::default() };
    let q = [123.0, 456.0];
    let before = camera.world(q);
    camera.zoom_about(q, 1.7);
    let after = camera.world(q);
    assert!((before[0] - after[0]).abs() < 0.01 && (before[1] - after[1]).abs() < 0.01);
}
