use std::collections::BTreeMap;

use rtveli_model::{
    Agent, AgentId, AgentSpec, Channel, ChannelId, ChannelKind, ChannelSpec, GitHubEvent, Next, Point, Schedule, Step,
    StepId, StepKind, Trigger, WaitFor, Weekday, WorkflowError, WorkflowSpec,
};

use super::*;

fn agent(id: i64, name: &str) -> Agent {
    Agent { id: AgentId(id), spec: AgentSpec { name: name.into(), ..AgentSpec::default() } }
}

fn channel(id: i64, kind: ChannelKind, name: &str) -> Channel {
    Channel {
        id: ChannelId(id),
        kind,
        spec: ChannelSpec { name: name.into(), topic: String::new(), members: Vec::new(), lead: None },
    }
}

fn step(id: u32, at: Option<(i32, i32)>, kind: StepKind, next: Next) -> Step {
    Step { id: StepId(id), at: at.map(|(x, y)| Point { x, y }), kind, next }
}

/// Rusa writes and may fail to step 7; two lines at once (Beka checks, the other waits) meet at
/// a Wait for all; Beka decides, a no goes back to Rusa; an approval, rejected back to step 1,
/// then a post. Ids as a long-edited workflow has them, not 1 to n.
fn harvest(rusa: AgentId, beka: AgentId) -> WorkflowSpec {
    let steps = vec![
        step(
            4,
            Some((0, 160)),
            StepKind::Ask { agent: rusa, text: "Write the notes.".into(), on_fail: Some(StepId(20)) },
            Next::Following,
        ),
        step(9, Some((0, 320)), StepKind::Split { also: vec![StepId(12)] }, Next::Step(StepId(11))),
        step(
            11,
            Some((-120, 480)),
            StepKind::Ask { agent: beka, text: "Check them.".into(), on_fail: None },
            Next::Step(StepId(13)),
        ),
        step(12, Some((120, 480)), StepKind::Wait { wait: WaitFor::Minutes { minutes: 30 } }, Next::Following),
        step(13, Some((0, 640)), StepKind::Join {}, Next::Following),
        step(
            15,
            None,
            StepKind::Decide { agent: beka, question: "Ready?".into(), on_no: Some(StepId(4)) },
            Next::Following,
        ),
        step(16, None, StepKind::Approve { text: "Publish?".into(), on_reject: Some(StepId(4)) }, Next::Following),
        step(17, None, StepKind::Post { text: "Published.".into() }, Next::End),
        step(20, None, StepKind::Post { text: "Rusa couldn't write them.".into() }, Next::End),
    ];
    WorkflowSpec {
        name: "Harvest notes".into(),
        channel: ChannelId(3),
        trigger: Some(Trigger::Webhook {}),
        steps,
        enabled: true,
        start_at: Some(Point { x: 0, y: 0 }),
    }
}

#[test]
fn a_workflow_goes_to_a_file_and_back_with_its_steps_links_branches_and_places() {
    let (rusa, beka) = (agent(1, "Rusa"), agent(2, "Beka"));
    let spec = harvest(rusa.id, beka.id);
    let file = to_file(&spec, [&rusa, &beka, &agent(3, "Eka")], Some("harvest")).unwrap();
    let ids: Vec<u32> = file.steps.iter().map(|s| s.id.0).collect();
    assert_eq!(ids, [1, 2, 3, 4, 5, 6, 7, 8, 9], "the file numbers its steps itself");
    assert_eq!(
        file.steps[0].kind,
        FileStepKind::Ask { agent: "Rusa".into(), text: "Write the notes.".into(), on_fail: Some(StepId(9)) }
    );
    assert_eq!(file.steps[1].kind, FileStepKind::Split { also: vec![StepId(4)] });
    assert_eq!(file.steps[1].next, Next::Step(StepId(3)));
    let json = file.to_json();
    assert!(!json.contains("enabled") && !json.contains("\"channel\": 3"), "{json}");

    let read = from_file(&json).unwrap();
    assert_eq!(read, file);
    let picks = BTreeMap::from([("Rusa".to_string(), AgentId(7)), ("Beka".to_string(), AgentId(8))]);
    let back = into_spec(&read, &picks, ChannelId(5), Origin::Import).unwrap();
    assert_eq!((back.channel, back.enabled), (ChannelId(5), false), "an import starts paused");
    assert_eq!(back.start_at, spec.start_at);
    assert_eq!(back.trigger, Some(Trigger::Webhook {}));
    // Step for step what was exported, by the file's numbers and with the agents picked here.
    let mut expected = harvest(AgentId(7), AgentId(8));
    let numbers: std::collections::HashMap<StepId, StepId> =
        expected.steps.iter().zip(1..).map(|(s, n)| (s.id, StepId(n))).collect();
    for step in &mut expected.steps {
        step.id = numbers[&step.id];
        if let Next::Step(id) = &mut step.next {
            *id = numbers[id];
        }
        match &mut step.kind {
            StepKind::Ask { on_fail: Some(id), .. }
            | StepKind::Approve { on_reject: Some(id), .. }
            | StepKind::Decide { on_no: Some(id), .. } => *id = numbers[id],
            StepKind::Split { also } => also.iter_mut().for_each(|id| *id = numbers[id]),
            _ => {}
        }
    }
    assert_eq!(back.steps, expected.steps);
    assert_eq!(back.validate(), Ok(()), "still a workflow that saves");
}

#[test]
fn a_file_says_only_what_means_something_elsewhere() {
    let rusa = agent(1, "Rusa");
    let spec = WorkflowSpec {
        name: "Frost watch".into(),
        channel: ChannelId(3),
        trigger: Some(Trigger::Webhook {}),
        steps: vec![
            step(
                1,
                None,
                StepKind::Ask { agent: rusa.id, text: "Cover the rows.".into(), on_fail: None },
                Next::Following,
            ),
            step(2, None, StepKind::Approve { text: "Done?".into(), on_reject: Some(StepId(1)) }, Next::End),
        ],
        enabled: false,
        start_at: None,
    };
    let file = to_file(&spec, [&rusa], Some("harvest")).unwrap();
    assert_eq!(
        serde_json::to_string(&file).unwrap(),
        r#"{"rtveli_workflow":1,"name":"Frost watch","channel":"harvest","trigger":{"type":"webhook"},"steps":[{"id":1,"type":"ask","agent":"Rusa","text":"Cover the rows."},{"id":2,"type":"approve","text":"Done?","on_reject":1,"next":"end"}]}"#
    );
    let by_hand = WorkflowSpec { trigger: None, ..spec };
    let json = serde_json::to_string(&to_file(&by_hand, [&rusa], None).unwrap()).unwrap();
    assert!(!json.contains("trigger") && !json.contains("channel"), "{json}");
}

#[test]
fn a_step_without_its_agent_isnt_exported() {
    let spec = harvest(AgentId(1), AgentId(2));
    let error = to_file(&spec, [&agent(1, "Rusa")], None).unwrap_err();
    assert_eq!(error, FileError::NoAgent(3));
    assert_eq!(error.to_string(), "Step 3 has no agent. Choose one, then export.");
}

#[test]
fn a_file_from_a_newer_rtveli_is_refused() {
    let newer = r#"{"rtveli_workflow": 2, "name": "Later", "steps": [{"id": 1, "type": "teleport"}]}"#;
    assert_eq!(from_file(newer), Err(FileError::Newer));
    assert_eq!(FileError::Newer.to_string(), "This workflow was saved by a newer Rtveli. Update Rtveli to import it.");
}

#[test]
fn whatever_isnt_a_workflow_file_says_so() {
    for garbage in
        ["", "hello", "[1, 2]", "{\"name\": \"Notes\", \"steps\": []}", "\u{0}\u{1}PNG", "{\"rtveli_workflow\""]
    {
        assert_eq!(from_file(garbage), Err(FileError::NotAWorkflow), "{garbage:?}");
    }
    assert_eq!(FileError::NotAWorkflow.to_string(), "This isn't a Rtveli workflow file.");
    let huge = format!(r#"{{"rtveli_workflow": 1, "name": "{}", "steps": []}}"#, "a".repeat(MAX_FILE_BYTES));
    assert_eq!(from_file(&huge), Err(FileError::TooBig));
    assert_eq!(
        FileError::TooBig.to_string(),
        "This file is too big to be a workflow: workflow files are up to 256 KB."
    );
}

#[test]
fn a_damaged_file_says_where() {
    let file = |steps: &str| format!(r#"{{"rtveli_workflow": 1, "name": "Notes", "steps": {steps}}}"#);
    let damaged = |text: &str| from_file(text).unwrap_err().to_string();
    assert_eq!(
        damaged(&file(
            r#"[{"id": 1, "type": "approve", "text": "Ship?"}, {"id": 2, "type": "post", "text": "Hi", "next": 4}]"#
        )),
        "This workflow file is damaged: step 2 goes to a step that isn't in the file."
    );
    assert_eq!(
        damaged(&file(r#"[{"id": 1, "type": "approve", "text": "Ship?", "on_reject": 3}]"#)),
        "This workflow file is damaged: step 1 goes to a step that isn't in the file."
    );
    assert_eq!(
        damaged(&file(r#"[{"id": 1, "type": "teleport"}]"#)),
        "This workflow file is damaged: step 1 is a kind of step this Rtveli doesn't know."
    );
    assert_eq!(
        damaged(&file(r#"[{"id": 1, "type": "ask", "agent": "Rusa"}]"#)),
        "This workflow file is damaged: step 1 has no text."
    );
    assert_eq!(
        damaged(&file(r#"[{"type": "post", "text": "Hi"}]"#)),
        "This workflow file is damaged: step 1 has no id."
    );
    assert_eq!(damaged(&file(r#"[{"id": 1, "text": "Hi"}]"#)), "This workflow file is damaged: step 1 has no type.");
    assert_eq!(
        damaged(&file(r#"[{"id": 1, "type": "ask", "agent": " ", "text": "Go."}]"#)),
        "This workflow file is damaged: step 1 has no agent."
    );
    assert_eq!(
        damaged(&file(r#"[{"id": 1, "type": "post", "text": "a"}, {"id": 1, "type": "post", "text": "b"}]"#)),
        "This workflow file is damaged: two steps have the id 1."
    );
    assert_eq!(damaged(&file("[]")), "This workflow file is damaged: it has no steps.");
    assert_eq!(
        damaged(r#"{"rtveli_workflow": 1, "steps": [{"id": 1, "type": "post", "text": "a"}]}"#),
        "This workflow file is damaged: it has no name."
    );
    assert_eq!(
        damaged(r#"{"rtveli_workflow": "one", "name": "Notes", "steps": []}"#),
        "This workflow file is damaged: its version isn't one Rtveli writes."
    );
    assert_eq!(
        damaged(
            r#"{"rtveli_workflow": 1, "name": "Notes", "trigger": {"type": "schedule", "days": "soon"}, "steps": [{"id": 1, "type": "post", "text": "a"}]}"#
        ),
        "This workflow file is damaged: how it starts can't be read."
    );
}

#[test]
fn damage_is_told_by_kind_for_clients_to_word() {
    let file = |steps: &str| format!(r#"{{"rtveli_workflow": 1, "name": "Notes", "steps": {steps}}}"#);
    let damage = |text: &str| match from_file(text) {
        Err(FileError::Damaged(damage)) => damage,
        other => panic!("not damaged: {other:?}"),
    };
    assert_eq!(
        damage(&file(r#"[{"id": 1, "type": "split"}]"#)),
        Damage::Missing { step: 1, what: Part::Lines },
        "the part in a person's words, not the field's"
    );
    assert_eq!(Damage::Missing { step: 1, what: Part::Lines }.to_string(), "step 1 has no lines");
    assert_eq!(damage(&file(r#"[{"id": 1, "type": "wait"}]"#)), Damage::Missing { step: 1, what: Part::Wait });
    assert_eq!(
        damage(&file(r#"[{"id": 1, "type": "decide", "agent": "Ada"}]"#)),
        Damage::Missing { step: 1, what: Part::Question }
    );
    assert_eq!(
        damage(&file(r#"[{"id": 1, "type": "post", "text": "a"}, {"id": 2, "type": "post", "text": "b", "next": 7}]"#)),
        Damage::DanglingLink { step: 2, to: 7 }
    );
    assert_eq!(damage(&file(r#"[{"id": 1, "type": "post", "text": 5}]"#)), Damage::Unreadable { step: 1 });
}

#[test]
fn a_file_with_too_many_steps_isnt_opened() {
    let steps: Vec<String> =
        (1..=MAX_FILE_STEPS + 1).map(|n| format!(r#"{{"id": {n}, "type": "post", "text": "a"}}"#)).collect();
    let text = format!(r#"{{"rtveli_workflow": 1, "name": "Long", "steps": [{}]}}"#, steps.join(","));
    assert_eq!(from_file(&text), Err(FileError::TooManySteps(201)));
    assert_eq!(
        FileError::TooManySteps(201).to_string(),
        "This workflow file has more steps than Rtveli can open (201; up to 200)."
    );
    let text = format!(r#"{{"rtveli_workflow": 1, "name": "Long", "steps": [{}]}}"#, steps[..200].join(","));
    assert_eq!(from_file(&text).map(|f| f.steps.len()), Ok(200));
}

#[test]
fn cards_placed_far_out_are_brought_in() {
    let text = r#"{"rtveli_workflow": 1, "name": "Far", "start_at": {"x": -2147483648, "y": 5},
        "steps": [{"id": 1, "type": "post", "text": "a", "at": {"x": 2147483647, "y": -99999}}]}"#;
    let file = from_file(text).unwrap();
    assert_eq!(file.start_at, Some(Point { x: -MAX_FILE_PLACE, y: 5 }));
    assert_eq!(file.steps[0].at, Some(Point { x: MAX_FILE_PLACE, y: -99999 }));
}

#[test]
fn a_run_at_once_inside_another_is_damage() {
    // 1 splits into 2 and 3; line 2 splits again into 4 and 5, which meet at 6; all meet at 7.
    let text = r#"{"rtveli_workflow": 1, "name": "Nested", "steps": [
        {"id": 1, "type": "split", "also": [3]},
        {"id": 2, "type": "split", "also": [5], "next": 4},
        {"id": 3, "type": "post", "text": "c", "next": 7},
        {"id": 4, "type": "post", "text": "d", "next": 6},
        {"id": 5, "type": "post", "text": "e", "next": 6},
        {"id": 6, "type": "join", "next": 7},
        {"id": 7, "type": "join"}]}"#;
    assert_eq!(from_file(text), Err(FileError::Damaged(Damage::SplitInSplit { step: 2 })));
    assert_eq!(
        FileError::Damaged(Damage::SplitInSplit { step: 2 }).to_string(),
        "This workflow file is damaged: step 2 is a Run at once inside another one."
    );
}

#[test]
fn a_start_this_rtveli_doesnt_know_reads_as_by_hand() {
    let text = r#"{"rtveli_workflow": 1, "name": "Notes", "trigger": {"type": "slack", "room": "harvest"},
        "steps": [{"id": 1, "type": "post", "text": "Hi", "colour": "green"}]}"#;
    let file = from_file(text).unwrap();
    assert_eq!((file.trigger, file.trigger_unknown), (None, true));
    let webhook = r#"{"rtveli_workflow": 1, "name": "Notes", "trigger": {"type": "webhook", "token": "s3cret"},
        "steps": [{"id": 1, "type": "post", "text": "Hi"}]}"#;
    let file = from_file(webhook).unwrap();
    assert_eq!((&file.trigger, file.trigger_unknown), (&Some(Trigger::Webhook {}), false));
    assert!(!file.to_json().contains("s3cret"), "an address never comes along");
}

fn three_steps() -> WorkflowFile {
    let text = r#"{"rtveli_workflow": 1, "name": "Notes", "steps": [
        {"id": 1, "type": "ask", "agent": "Writer", "text": "Write."},
        {"id": 2, "type": "decide", "agent": "Reviewer", "question": "Good?"},
        {"id": 3, "type": "ask", "agent": "Writer", "text": "Post."}]}"#;
    from_file(text).unwrap()
}

#[test]
fn each_agent_a_file_names_is_one_slot() {
    let slots = three_steps().slots();
    assert_eq!(
        slots,
        [Slot { name: "Writer".into(), steps: 2 }, Slot { name: "Reviewer".into(), steps: 1 }],
        "in the order the steps first use them"
    );
}

#[test]
fn slots_are_filled_by_name_then_by_the_only_agent() {
    let slots = three_steps().slots();
    let (writer, ada, beka) = (agent(1, "writer"), agent(2, "Ada"), agent(3, "Beka"));
    assert_eq!(suggest(&slots, [&ada, &writer, &beka]), [Some(writer.id), None], "same name, ignoring case");
    assert_eq!(suggest(&slots, [&ada]), [Some(ada.id), Some(ada.id)], "the channel's only agent");
    assert_eq!(suggest(&slots, [&ada, &beka]), [None, None], "the person picks");
    assert_eq!(suggest(&slots, std::iter::empty()), [None, None]);

    let mut harvest = channel(4, ChannelKind::Group, "harvest");
    harvest.spec.members = vec![beka.id, ada.id];
    let agents = [ada.clone(), beka.clone(), writer];
    let members: Vec<AgentId> = members_of(&harvest, &agents).iter().map(|a| a.id).collect();
    assert_eq!(members, [beka.id, ada.id]);
}

#[test]
fn a_files_channel_name_picks_a_group_channel() {
    let mut file = three_steps();
    let channels = [channel(1, ChannelKind::Direct, "harvest"), channel(2, ChannelKind::Group, "Harvest")];
    file.channel = Some("harvest".into());
    assert_eq!(hinted_channel(&file, &channels), Some(ChannelId(2)));
    file.channel = Some("cellar".into());
    assert_eq!(hinted_channel(&file, &channels), None);
    file.channel = None;
    assert_eq!(hinted_channel(&file, &channels), None);
}

#[test]
fn every_slot_needs_an_agent_before_its_spec_is_made() {
    let file = three_steps();
    let writer_only = BTreeMap::from([("Writer".to_string(), AgentId(1))]);
    let error = into_spec(&file, &writer_only, ChannelId(1), Origin::Template).unwrap_err();
    assert_eq!(error.to_string(), "Choose an agent for \u{201c}Reviewer\u{201d}.");
    let both = BTreeMap::from([("Writer".to_string(), AgentId(1)), ("Reviewer".to_string(), AgentId(2))]);
    let spec = into_spec(&file, &both, ChannelId(1), Origin::Template).unwrap();
    assert!(spec.enabled, "a template isn't paused");
    let agents: Vec<Option<AgentId>> = spec.steps.iter().map(Step::agent).collect();
    assert_eq!(agents, [Some(AgentId(1)), Some(AgentId(2)), Some(AgentId(1))]);
}

#[test]
fn file_names_come_from_the_workflows_name() {
    assert_eq!(file_name("Harvest notes"), "harvest-notes.rtveli-workflow.json");
    assert_eq!(file_name("  Fix: the / booking?  time "), "fix-the-booking-time.rtveli-workflow.json");
    assert_eq!(file_name("მოსავალი"), "მოსავალი.rtveli-workflow.json");
    assert_eq!(file_name(" ?/ "), "workflow.rtveli-workflow.json");
    assert_eq!(file_name(""), "workflow.rtveli-workflow.json");
}

#[test]
fn the_templates_are_the_four_with_role_slots() {
    let templates = workflow_templates();
    let summary: Vec<(&str, &str, Vec<String>)> = templates
        .iter()
        .map(|t| (t.id.as_str(), t.title.as_str(), t.file.slots().into_iter().map(|s| s.name).collect()))
        .collect();
    assert_eq!(
        summary,
        [
            ("weekly-notes", "Weekly notes", vec!["Writer".to_string()]),
            ("answer-issues", "Answer new issues", vec!["Writer".to_string()]),
            ("review-prs", "Review each pull request", vec!["Reviewer".to_string()]),
            ("release", "Release", vec!["Developer".to_string(), "Reviewer".to_string()]),
        ]
    );
    assert!(templates.iter().all(|t| !t.description.is_empty() && t.file.name == t.title));
    let triggers: Vec<Option<Trigger>> = templates.iter().map(|t| t.file.trigger.clone()).collect();
    let github = |event| Some(Trigger::GitHub { repo: String::new(), event, label: None });
    assert_eq!(
        triggers,
        [
            Some(Trigger::Schedule(Schedule { days: vec![Weekday::Monday], hour: 9, minute: 0 })),
            github(GitHubEvent::IssueOpened),
            github(GitHubEvent::PullRequestOpened),
            None,
        ]
    );
    assert_eq!(
        templates[1].file.steps[0].kind,
        FileStepKind::Ask {
            agent: "Writer".into(),
            text: "Read the issue {{trigger.title}} ({{trigger.url}}) and draft a reply here. Don't post it yet."
                .into(),
            on_fail: None,
        }
    );
}

#[test]
fn templates_are_valid_once_their_slots_are_filled_and_a_repository_set() {
    for template in workflow_templates() {
        let picks: BTreeMap<String, AgentId> =
            template.file.slots().into_iter().zip(1..).map(|(slot, id)| (slot.name, AgentId(id))).collect();
        let mut spec = into_spec(&template.file, &picks, ChannelId(1), Origin::Template).unwrap();
        if matches!(spec.trigger, Some(Trigger::GitHub { .. })) {
            assert_eq!(
                spec.validate(),
                Err(WorkflowError::RepoInvalid),
                "{}: saving asks for the repository",
                template.id
            );
        }
        if let Some(Trigger::GitHub { repo, .. }) = &mut spec.trigger {
            *repo = "st3k0/harvest".into();
        }
        assert_eq!(spec.validate(), Ok(()), "{}", template.id);
        assert_eq!(from_file(&template.file.to_json()).as_ref(), Ok(&template.file), "{} reads back", template.id);
    }
}
