use std::path::PathBuf;

use rtveli_model::{
    Access, AgentId, AgentRef, AgentSpec, AskedBy, Author, ChannelKind, ChannelSpec, MessageBody, Provider, ToolCall,
    ToolStatus,
};
use rusqlite::Connection;

use crate::{SCHEMA_VERSION, Store, StoreError, migrations};

fn spec(name: &str) -> AgentSpec {
    AgentSpec {
        name: name.into(),
        instructions: "Fix bugs.".into(),
        provider: Provider::Codex { model: None },
        folder: PathBuf::from("/work/ada"),
        fallback: None,
        effort: None,
        look: None,
        isolated: false,
        mcp_servers: Vec::new(),
        needs_review: false,
        plan_first: false,
        browser: false,
        browse: false,
        threads_at_once: AgentSpec::THREADS_AT_ONCE,
        compact_at: Some(AgentSpec::COMPACT_AT),
        access: Access::AskFirst,
        asked_by: AskedBy::Everyone,
    }
}

fn group(name: &str, members: &[AgentId]) -> ChannelSpec {
    ChannelSpec { name: name.into(), topic: "Ship it".into(), members: members.to_vec(), lead: None }
}

fn ada_ref(id: AgentId) -> Author {
    Author::Agent(AgentRef { id, name: "Ada".into() })
}

#[test]
fn agents_are_created_listed_updated_and_deleted() {
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap();
    let linus = store.create_agent(&spec("Linus")).unwrap();
    assert_eq!(store.agents().unwrap(), [ada.clone(), linus.clone()]);

    let renamed = AgentSpec {
        name: "Grace".into(),
        provider: Provider::default(),
        fallback: Some(Provider::Codex { model: Some("gpt-6-luna".into()) }),
        ..ada.spec.clone()
    };
    store.update_agent(ada.id, &renamed).unwrap();
    assert_eq!(store.agent(ada.id).unwrap().spec, renamed);

    store.delete_agent(linus.id).unwrap();
    assert!(matches!(store.agent(linus.id), Err(StoreError::NoSuchAgent(_))));
    assert!(matches!(store.delete_agent(linus.id), Err(StoreError::NoSuchAgent(_))));
}

#[test]
fn an_agents_look_and_effort_are_kept() {
    use rtveli_model::{Effort, Look, Shape, Swatch};
    let mut store = Store::open_in_memory().unwrap();
    let plain = store.create_agent(&spec("Ada")).unwrap();
    assert_eq!((plain.spec.look, plain.spec.effort), (None, None));
    let mut styled = spec("Linus");
    styled.look = Some(Look { shape: Shape::Gem, color: Swatch::Teal });
    styled.effort = Some(Effort::Max);
    let linus = store.create_agent(&styled).unwrap();
    assert_eq!(store.agent(linus.id).unwrap().spec, styled);
    styled.effort = Some(Effort::Low);
    store.update_agent(linus.id, &styled).unwrap();
    assert_eq!(store.agent(linus.id).unwrap().spec.effort, Some(Effort::Low));
    assert_eq!(store.agent(plain.id).unwrap().spec.look, None);
}

#[test]
fn an_agents_own_servers_and_browser_are_kept() {
    use rtveli_model::McpServerSpec;
    let mut store = Store::open_in_memory().unwrap();
    let mut spec = spec("Ada");
    spec.browser = true;
    spec.mcp_servers = vec![McpServerSpec::new("docs", "https://docs.example.com/mcp")];
    let ada = store.create_agent(&spec).unwrap();
    assert_eq!(store.agent(ada.id).unwrap().spec, spec);
    spec.browser = false;
    spec.mcp_servers.clear();
    store.update_agent(ada.id, &spec).unwrap();
    assert_eq!(store.agent(ada.id).unwrap().spec, spec);
}

#[test]
fn an_isolated_agents_branch_is_kept_and_goes_with_it() {
    use rtveli_model::Branch;
    let mut store = Store::open_in_memory().unwrap();
    let mut spec = spec("Ada");
    spec.isolated = true;
    let ada = store.create_agent(&spec).unwrap();
    assert!(store.agent(ada.id).unwrap().spec.isolated);
    assert_eq!(store.branch(ada.id).unwrap(), None);
    let branch = Branch {
        agent: ada.id,
        repo: PathBuf::from("/work/app"),
        name: "rtveli/ada".into(),
        base_branch: "main".into(),
        base_commit: "abc123".into(),
        worktree: PathBuf::from("/data/worktrees/app/ada"),
    };
    store.save_branch(&branch).unwrap();
    assert_eq!(store.branch(ada.id).unwrap(), Some(branch));
    store.delete_agent(ada.id).unwrap();
    assert_eq!(store.branch(ada.id).unwrap(), None, "a deleted agent's branch record goes with it");
}

#[test]
fn tasks_are_kept_and_lose_their_agent_when_it_goes() {
    use rtveli_model::{TaskSpec, TaskStatus};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap();
    let spec = TaskSpec { title: "Fix sign-in".into(), assignee: Some(ada.id), ..TaskSpec::default() };
    let mut task = store.create_task(&spec).unwrap();
    task.status = TaskStatus::Review;
    store.save_task(&task).unwrap();
    assert_eq!(store.tasks().unwrap(), [task.clone()]);
    store.delete_agent(ada.id).unwrap();
    let kept = &store.tasks().unwrap()[0];
    assert_eq!((kept.spec.assignee, kept.status), (None, TaskStatus::Review), "the task stays, unassigned");
    store.delete_task(task.id).unwrap();
    assert!(store.tasks().unwrap().is_empty());
}

#[test]
fn skills_start_with_three_and_names_are_unique() {
    use rtveli_model::SkillSpec;
    let store = Store::open_in_memory().unwrap();
    let names: Vec<String> = store.skills().unwrap().into_iter().map(|s| s.spec.name).collect();
    assert_eq!(names, ["explain", "fix-tests", "review"]);
    let spec = SkillSpec { name: "deploy".into(), description: "Ship it".into(), text: "Run make deploy.".into() };
    let deploy = store.create_skill(&spec).unwrap();
    let taken = SkillSpec { name: "review".into(), ..spec.clone() };
    assert_eq!(
        store.update_skill(deploy.id, &taken).unwrap_err().to_string(),
        "There is already a skill called /review."
    );
    store.delete_skill(deploy.id).unwrap();
    assert_eq!(store.skills().unwrap().len(), 3);
}

#[test]
fn memories_are_kept_forgotten_and_go_with_their_agent() {
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap();
    let mine = store.add_memory(Some(ada.id), "Tests run with cargo test").unwrap();
    let team = store.add_memory(None, "We ship on Fridays").unwrap();
    assert_eq!(store.memories().unwrap(), [mine.clone(), team.clone()]);
    store.forget(team.id).unwrap();
    store.delete_agent(ada.id).unwrap();
    assert!(store.memories().unwrap().is_empty());
}

#[test]
fn search_finds_what_was_said_as_it_changes() {
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap();
    let direct = store.direct_channel(ada.id).unwrap();
    store.append_message(direct, None, Author::User, MessageBody::user("Fix the sign-in test")).unwrap();
    let mut reply =
        store.append_message(direct, None, ada_ref(ada.id), MessageBody::Agent { text: "On it".into() }).unwrap();
    store.append_message(direct, None, Author::System, MessageBody::Notice { text: "sign-in notice".into() }).unwrap();

    let hits = store.search("sign", 10).unwrap();
    assert_eq!(hits.len(), 1, "notes aren't searched; words match by their start");
    assert_eq!(hits[0].runs(), [("Fix the ", false), ("sign", true), ("-in test", false)]);
    assert!(store.search("expiry", 10).unwrap().is_empty());

    // A streamed reply is found by what it says now.
    reply.body = MessageBody::Agent { text: "On it: the expiry check was off by one".into() };
    store.update_messages([&reply]).unwrap();
    let hits = store.search("EXPIRY check", 10).unwrap();
    assert_eq!((hits.len(), hits[0].message, &hits[0].author), (1, reply.id, &ada_ref(ada.id)));

    store.delete_agent(ada.id).unwrap();
    assert!(store.search("expiry", 10).unwrap().is_empty(), "gone with its channel");
}

#[test]
fn reads_only_move_forward_and_a_newcomer_has_read_everything() {
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap();
    let direct = store.direct_channel(ada.id).unwrap();
    let first = store.append_message(direct, None, Author::User, MessageBody::user("one")).unwrap();
    let second = store.append_message(direct, None, Author::User, MessageBody::user("two")).unwrap();
    store.mark_read(None, direct, second.id).unwrap();
    store.mark_read(None, direct, first.id).unwrap();
    assert_eq!(store.reads().unwrap(), [(None, direct, second.id)], "never back");
    let nino = rtveli_model::PersonId(4);
    store.mark_all_read(Some(nino)).unwrap();
    assert!(store.reads().unwrap().contains(&(Some(nino), direct, second.id)));
    store.delete_agent(ada.id).unwrap();
    assert!(store.reads().unwrap().is_empty(), "reads go with their channel");
}

#[test]
fn pins_keep_their_order_per_reader_and_survive_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rtveli.db");
    let (nino, ops, launch, docs) = {
        let mut store = Store::open(&path).unwrap();
        let ops = store.create_channel(&group("ops", &[])).unwrap().id;
        let launch = store.create_channel(&group("launch", &[])).unwrap().id;
        let docs = store.create_channel(&group("docs", &[])).unwrap().id;
        let nino = store.create_person("Nino", rtveli_model::Role::Member, "hash").unwrap().id;
        store.pin(None, launch).unwrap();
        store.pin(None, ops).unwrap();
        store.pin(None, launch).unwrap();
        store.pin(Some(nino), docs).unwrap();
        (nino, ops, launch, docs)
    };
    let store = Store::open(&path).unwrap();
    assert_eq!(store.pins().unwrap(), [(None, launch), (None, ops), (Some(nino), docs)], "in pin order, once");

    store.unpin(None, launch).unwrap();
    store.unpin(None, docs).unwrap();
    store.pin(None, launch).unwrap();
    assert_eq!(store.pins().unwrap(), [(None, ops), (None, launch), (Some(nino), docs)], "a new pin goes last");
}

#[test]
fn pins_go_with_their_channel_and_their_person() {
    let mut store = Store::open_in_memory().unwrap();
    let ops = store.create_channel(&group("ops", &[])).unwrap().id;
    let launch = store.create_channel(&group("launch", &[])).unwrap().id;
    let nino = store.create_person("Nino", rtveli_model::Role::Member, "hash").unwrap().id;
    store.pin(None, ops).unwrap();
    store.pin(None, launch).unwrap();
    store.pin(Some(nino), launch).unwrap();
    store.delete_channel(ops).unwrap();
    assert_eq!(store.pins().unwrap(), [(None, launch), (Some(nino), launch)]);
    store.delete_person(nino).unwrap();
    assert_eq!(store.pins().unwrap(), [(None, launch)], "the person at this computer keeps theirs");
}

#[test]
fn permission_rules_are_kept_replaced_and_go_with_their_agent() {
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap();
    store.add_rule(Some(ada.id), "Run `cargo test*", true).unwrap();
    let everyone = store.add_rule(None, "Run `rm*", false).unwrap();
    store.add_rule(Some(ada.id), "Run `cargo test*", false).unwrap();
    let rules = store.rules().unwrap();
    assert_eq!(rules.len(), 2, "the same agent and pattern replace the old rule");
    assert!(rules.iter().any(|r| r.agent == Some(ada.id) && !r.allow));
    store.remove_rule(everyone.id).unwrap();
    store.delete_agent(ada.id).unwrap();
    assert!(store.rules().unwrap().is_empty(), "an agent's rules go with it");
}

#[test]
fn agent_names_are_unique_ignoring_case() {
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap();
    assert!(matches!(store.create_agent(&spec("ADA")), Err(StoreError::NameTaken(n)) if n == "ADA"));
    let linus = store.create_agent(&spec("Linus")).unwrap();
    assert!(matches!(store.update_agent(linus.id, &spec("ada")), Err(StoreError::NameTaken(_))));
    store.update_agent(ada.id, &spec("ada")).unwrap();
}

#[test]
fn every_agent_has_a_direct_channel_that_follows_it() {
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap();
    let direct = store.direct_channel(ada.id).unwrap();
    let channel = store.channel(direct).unwrap();
    assert_eq!(
        (channel.kind, channel.name(), channel.spec.members.as_slice()),
        (ChannelKind::Direct, "Ada", [ada.id].as_slice())
    );

    store.update_agent(ada.id, &spec("Grace")).unwrap();
    assert_eq!(store.channel(direct).unwrap().name(), "Grace");
    assert!(matches!(store.update_channel(direct, &group("x", &[])), Err(StoreError::DirectChannel)));
    assert!(matches!(store.delete_channel(direct), Err(StoreError::DirectChannel)));

    store.append_message(direct, None, Author::User, MessageBody::user("hi")).unwrap();
    store.delete_agent(ada.id).unwrap();
    assert!(matches!(store.channel(direct), Err(StoreError::NoSuchChannel(_))));
    assert!(store.recent_messages(direct, None, 10).unwrap().is_empty());
}

#[test]
fn group_channels_keep_members_in_order_and_unique_names() {
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let linus = store.create_agent(&spec("Linus")).unwrap().id;
    let launch = store.create_channel(&group("launch", &[linus, ada])).unwrap();
    assert_eq!(store.channel(launch.id).unwrap().spec, group("launch", &[linus, ada]));
    assert!(matches!(store.create_channel(&group("LAUNCH", &[])), Err(StoreError::ChannelNameTaken(_))));
    // A group channel may share a name with an agent's direct channel.
    store.create_channel(&group("Ada", &[])).unwrap();

    store.update_channel(launch.id, &group("launch-week", &[ada])).unwrap();
    let names: Vec<String> = store.channels().unwrap().iter().map(|c| c.name().to_string()).collect();
    assert_eq!(names, ["Ada", "launch-week", "Ada", "Linus"], "groups by name, then direct channels");

    store.delete_agent(ada).unwrap();
    assert!(store.channel(launch.id).unwrap().spec.members.is_empty(), "a deleted agent leaves its channels");
    let missing = store.update_channel(launch.id, &group("launch-week", &[AgentId(99)]));
    assert!(matches!(missing, Err(StoreError::NoSuchAgent(AgentId(99)))));
}

#[test]
fn messages_keep_their_order_author_and_updates() {
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap();
    let channel = store.create_channel(&group("launch", &[ada.id])).unwrap().id;
    for i in 0..5 {
        store.append_message(channel, None, Author::User, MessageBody::user(format!("m{i}"))).unwrap();
    }
    let call = ToolCall { call_id: "t".into(), ..ToolCall::default() };
    let mut tool = store.append_message(channel, None, ada_ref(ada.id), MessageBody::Tool(call)).unwrap();
    if let MessageBody::Tool(call) = &mut tool.body {
        call.status = ToolStatus::Completed;
    }
    store.update_messages([&tool]).unwrap();

    let recent = store.recent_messages(channel, None, 3).unwrap();
    assert_eq!(recent.iter().map(|m| m.body.kind()).collect::<Vec<_>>(), ["user", "user", "tool"]);
    assert_eq!(recent[0].body.text(), Some("m3"));
    assert_eq!(recent[2], tool);

    // History outlives the agent that wrote it.
    store.delete_agent(ada.id).unwrap();
    assert_eq!(store.recent_messages(channel, None, 1).unwrap()[0].author, ada_ref(ada.id));
}

#[test]
fn an_m1_database_moves_each_conversation_into_a_direct_channel() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rtveli.db");
    {
        let mut conn = Connection::open(&path).unwrap();
        migrations::migrate_to(&mut conn, 1).unwrap();
        conn.execute_batch(
            r#"INSERT INTO agents (id, name, instructions, provider, folder, created_at, updated_at)
                   VALUES (7, 'Ada', '', '{"kind":"claude_code"}', '/w/ada', 1, 1);
               INSERT INTO messages (agent_id, kind, body, created_at) VALUES
                   (7, 'user', '{"type":"user","text":"Fix it"}', 2),
                   (7, 'agent', '{"type":"agent","text":"Fixed."}', 3);"#,
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    let direct = store.direct_channel(AgentId(7)).unwrap();
    let messages = store.recent_messages(direct, None, 10).unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!((&messages[0].author, messages[0].body.text()), (&Author::User, Some("Fix it")));
    assert_eq!((&messages[1].author, messages[1].body.text()), (&ada_ref(AgentId(7)), Some("Fixed.")));
    assert_eq!(store.reads().unwrap(), [(None, direct, messages[1].id)], "what was there counts as read");
}

#[test]
fn data_survives_reopening_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rtveli.db");
    let (ada, launch) = {
        let mut store = Store::open(&path).unwrap();
        let ada = store.create_agent(&spec("Ada")).unwrap();
        let launch = store.create_channel(&group("launch", &[ada.id])).unwrap();
        store
            .append_message(launch.id, None, ada_ref(ada.id), MessageBody::Agent { text: "Fixed it.".into() })
            .unwrap();
        (ada, launch)
    };
    let store = Store::open(&path).unwrap();
    assert_eq!(store.agents().unwrap(), std::slice::from_ref(&ada));
    assert_eq!(store.channel(launch.id).unwrap(), launch);
    assert_eq!(store.recent_messages(launch.id, None, 10).unwrap()[0].body.text(), Some("Fixed it."));
}

#[test]
fn a_newer_schema_is_refused_not_damaged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rtveli.db");
    Connection::open(&path).unwrap().pragma_update(None, "user_version", SCHEMA_VERSION + 1).unwrap();
    assert!(matches!(Store::open(&path), Err(StoreError::NewerSchema { .. })));
}

fn weekly_report(channel: rtveli_model::ChannelId, agent: AgentId) -> rtveli_model::WorkflowSpec {
    use rtveli_model::{Schedule, Step, Weekday, WorkflowSpec};
    WorkflowSpec {
        name: "Weekly report".into(),
        channel,
        trigger: Some(rtveli_model::Trigger::Schedule(Schedule { days: vec![Weekday::Monday], hour: 9, minute: 0 })),
        steps: vec![Step::ask(agent, "Write this week's report."), Step::approve("Publish it?")],
        enabled: true,
        start_at: None,
    }
}

#[test]
fn workflows_keep_their_schedule_steps_and_last_firing() {
    use rtveli_model::Timestamp;
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let launch = store.create_channel(&group("launch", &[ada])).unwrap().id;
    let workflow = store.create_workflow(&weekly_report(launch, ada)).unwrap();
    assert_eq!(store.workflows().unwrap(), std::slice::from_ref(&workflow));
    assert_eq!(store.last_fired(workflow.id).unwrap(), None);
    store.set_last_fired(workflow.id, Timestamp(42)).unwrap();
    assert_eq!(store.last_fired(workflow.id).unwrap(), Some(Timestamp(42)));

    let paused = rtveli_model::WorkflowSpec { enabled: false, ..workflow.spec.clone() };
    store.update_workflow(workflow.id, &paused).unwrap();
    assert!(!store.workflows().unwrap()[0].spec.enabled);
}

#[test]
fn a_schedule_saved_before_triggers_reads_as_the_trigger() {
    use rtveli_model::{GitHubEvent, Schedule, Trigger};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let launch = store.create_channel(&group("launch", &[ada])).unwrap().id;
    let github = Trigger::GitHub { repo: "st3k0/rtveli".into(), event: GitHubEvent::IssueOpened, label: None };
    let spec = rtveli_model::WorkflowSpec { trigger: Some(github.clone()), ..weekly_report(launch, ada) };
    let workflow = store.create_workflow(&spec).unwrap();
    assert_eq!(store.workflows().unwrap()[0].spec.trigger, Some(github));

    let old =
        r#"{"schedule":{"days":[],"hour":7,"minute":30},"steps":[{"type":"approve","text":"Ship?"}],"enabled":true}"#;
    store
        .conn
        .execute("UPDATE workflows SET definition = ?1 WHERE id = ?2", rusqlite::params![old, workflow.id.0])
        .unwrap();
    let schedule = Schedule { days: vec![], hour: 7, minute: 30 };
    assert_eq!(store.workflows().unwrap()[0].spec.trigger, Some(Trigger::Schedule(schedule)));
}

#[test]
fn a_workflows_hook_watch_deliveries_and_run_events_are_kept() {
    use rtveli_model::{Delivery, DeliveryOutcome, IgnoreReason, RunId, RunTrigger, Timestamp, TriggerEvent};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let launch = store.create_channel(&group("launch", &[ada])).unwrap().id;
    let workflow = store.create_workflow(&weekly_report(launch, ada)).unwrap().id;

    store.set_workflow_hook(workflow, "old").unwrap();
    store.set_workflow_hook(workflow, "new").unwrap();
    assert_eq!(
        (store.workflow_by_hook("old").unwrap(), store.workflow_by_hook("new").unwrap()),
        (None, Some(workflow)),
        "a new address revokes the old"
    );
    store.delete_workflow_hook(workflow).unwrap();
    assert!(!store.has_workflow_hook(workflow).unwrap());

    let mark = crate::WatchMark { since: Timestamp(5), seen_up_to: None, paused_at: None };
    store.set_watch(workflow, &mark).unwrap();
    let later = crate::WatchMark { seen_up_to: Some(42), paused_at: Some(Timestamp(9)), ..mark };
    store.set_watch(workflow, &later).unwrap();
    assert_eq!(store.watch(workflow).unwrap(), Some(later));

    for i in 0..12 {
        let outcome = if i % 2 == 0 {
            DeliveryOutcome::Started { run: RunId(i) }
        } else {
            DeliveryOutcome::Ignored { reason: IgnoreReason::NotJson }
        };
        let delivery = Delivery { at: Timestamp(i), outcome, summary: String::new(), keys: Vec::new() };
        store.add_delivery(workflow, &delivery).unwrap();
    }
    let kept = store.deliveries(workflow).unwrap();
    assert_eq!(kept.len(), rtveli_model::DELIVERIES_KEPT);
    assert_eq!((kept[0].at, kept[9].at), (Timestamp(11), Timestamp(2)), "newest first");

    let event = TriggerEvent {
        kind: RunTrigger::GitHub,
        summary: "#42 Fix it".into(),
        fields: [("title".to_string(), "Fix it".to_string())].into(),
    };
    let run = store.create_run(workflow, RunTrigger::GitHub, Some(&event), None).unwrap();
    let read = store.latest_run(workflow).unwrap().unwrap();
    assert_eq!((read.id, read.trigger, read.event), (run.id, RunTrigger::GitHub, Some(event)));

    store.delete_workflow(workflow).unwrap();
    assert!(store.deliveries(workflow).unwrap().is_empty() && store.watch(workflow).unwrap().is_none());
}

#[test]
fn workflow_steps_keep_their_ids_and_positions_and_old_ones_load_without() {
    use rtveli_model::{Point, Step, StepId};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let launch = store.create_channel(&group("launch", &[ada])).unwrap().id;
    let mut placed = weekly_report(launch, ada);
    placed.steps[0].id = StepId(1);
    placed.steps[1] = Step { id: StepId(2), at: Some(Point { x: 240, y: -16 }), ..placed.steps[1].clone() };
    let workflow = store.create_workflow(&placed).unwrap();
    assert_eq!(store.workflows().unwrap()[0].spec.steps, placed.steps);

    // A definition saved before steps had ids or positions reads as steps with neither.
    let old = r#"{"schedule":null,"steps":[{"type":"ask","agent":ADA,"text":"Write it."},{"type":"approve","text":"Ship?"}],"enabled":true}"#
        .replace("ADA", &ada.0.to_string());
    store
        .conn
        .execute("UPDATE workflows SET definition = ?1 WHERE id = ?2", rusqlite::params![old, workflow.id.0])
        .unwrap();
    assert_eq!(store.workflows().unwrap()[0].spec.steps, vec![Step::ask(ada, "Write it."), Step::approve("Ship?")]);
}

#[test]
fn workflow_start_position_is_kept_and_old_ones_load_without() {
    use rtveli_model::Point;
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let launch = store.create_channel(&group("launch", &[ada])).unwrap().id;
    let placed = rtveli_model::WorkflowSpec { start_at: Some(Point { x: -280, y: 40 }), ..weekly_report(launch, ada) };
    let workflow = store.create_workflow(&placed).unwrap();
    assert_eq!(store.workflows().unwrap()[0].spec.start_at, Some(Point { x: -280, y: 40 }));

    let moved = rtveli_model::WorkflowSpec { start_at: Some(Point { x: 0, y: -8 }), ..placed };
    store.update_workflow(workflow.id, &moved).unwrap();
    assert_eq!(store.workflows().unwrap()[0].spec.start_at, Some(Point { x: 0, y: -8 }));

    // A definition saved before the Start card could be placed reads as unplaced.
    let old = r#"{"schedule":null,"steps":[{"type":"approve","text":"Ship?"}],"enabled":true}"#;
    store
        .conn
        .execute("UPDATE workflows SET definition = ?1 WHERE id = ?2", rusqlite::params![old, workflow.id.0])
        .unwrap();
    assert_eq!(store.workflows().unwrap()[0].spec.start_at, None);
}

#[test]
fn the_highest_step_id_covers_removed_steps_and_where_runs_ended() {
    use rtveli_model::{RunStatus, RunTrigger, StepId};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let launch = store.create_channel(&group("launch", &[ada])).unwrap().id;
    let mut report = weekly_report(launch, ada);
    for (i, step) in report.steps.iter_mut().enumerate() {
        step.id = StepId(i as u32 + 1);
    }
    let workflow = store.create_workflow(&report).unwrap().id;
    let last = report.steps.len() as u32;
    report.steps.pop();
    store.update_workflow(workflow, &report).unwrap();
    assert_eq!(store.last_step_id(workflow).unwrap(), last, "a removed step's id stays used");

    // A definition saved before the mark was kept, and a run that ended on step 5.
    let old = r#"{"schedule":null,"steps":[{"id":1,"type":"approve","text":"Ship?"}],"enabled":true}"#;
    store
        .conn
        .execute("UPDATE workflows SET definition = ?1 WHERE id = ?2", rusqlite::params![old, workflow.0])
        .unwrap();
    let mut run = store.create_run(workflow, RunTrigger::Manual, None, None).unwrap();
    run.status = RunStatus::Done;
    run.step_id = StepId(5);
    store.update_run(&run).unwrap();
    assert_eq!(store.last_step_id(workflow).unwrap(), 5);
    let stored: String =
        store.conn.query_row("SELECT definition FROM workflows WHERE id = ?1", [workflow.0], |r| r.get(0)).unwrap();
    assert!(stored.contains(r#""last_step_id":5"#), "{stored}");
}

#[test]
fn the_highest_step_id_covers_steps_a_run_passed_through() {
    use rtveli_model::{RunStatus, RunStep, RunTrigger, StepId, StepOutcome, Timestamp};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let launch = store.create_channel(&group("launch", &[ada])).unwrap().id;
    let mut report = weekly_report(launch, ada);
    for (i, step) in report.steps.iter_mut().enumerate() {
        step.id = StepId(i as u32 + 1);
    }
    let workflow = store.create_workflow(&report).unwrap().id;
    // A definition saved before the mark was kept, so only the runs know of step 8.
    let old = r#"{"schedule":null,"steps":[{"id":1,"type":"approve","text":"Ship?"}],"enabled":true}"#;
    store
        .conn
        .execute("UPDATE workflows SET definition = ?1 WHERE id = ?2", rusqlite::params![old, workflow.0])
        .unwrap();
    let passed = |id| RunStep {
        step: StepId(id),
        number: 1,
        started_at: Timestamp(1),
        finished_at: Some(Timestamp(2)),
        outcome: StepOutcome::Done,
        thread: 0,
    };
    let mut run = store.create_run(workflow, RunTrigger::Manual, None, None).unwrap();
    run.status = RunStatus::Done;
    run.step_id = StepId(1);
    run.path = vec![passed(8), passed(1)];
    store.update_run(&run).unwrap();
    assert_eq!(store.last_step_id(workflow).unwrap(), 8, "step 8 is on the run's path, not where it ended");
}

#[test]
fn runs_are_saved_and_active_ones_found_again() {
    use rtveli_model::{RunStatus, RunTrigger, Timestamp};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let launch = store.create_channel(&group("launch", &[ada])).unwrap().id;
    let workflow = store.create_workflow(&weekly_report(launch, ada)).unwrap().id;

    let mut first = store.create_run(workflow, RunTrigger::Schedule, None, None).unwrap();
    first.status = RunStatus::Done;
    first.finished_at = Some(Timestamp(7));
    store.update_run(&first).unwrap();
    let mut second = store.create_run(workflow, RunTrigger::Manual, None, None).unwrap();
    second.status = RunStatus::AwaitingApproval;
    second.step = 1;
    second.step_id = rtveli_model::StepId(2);
    store.update_run(&second).unwrap();

    assert_eq!(store.active_runs().unwrap(), std::slice::from_ref(&second));
    assert_eq!(store.latest_run(workflow).unwrap(), Some(second.clone()));
    assert_eq!(store.runs(workflow, 10).unwrap(), vec![second.clone(), first], "newest first");
    assert_eq!(store.runs(workflow, 1).unwrap(), vec![second], "no more than asked");

    // Deleting the channel takes its workflows and their runs with it.
    store.delete_channel(launch).unwrap();
    assert!(store.workflows().unwrap().is_empty() && store.active_runs().unwrap().is_empty());
}

#[test]
fn a_past_run_and_its_messages_keep_their_own_times() {
    use rtveli_model::{RunStatus, RunStep, RunTrigger, StepId, StepOutcome, Timestamp};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let launch = store.create_channel(&group("launch", &[ada])).unwrap().id;
    let workflow = store.create_workflow(&weekly_report(launch, ada)).unwrap().id;
    let step = RunStep {
        step: StepId(1),
        number: 1,
        started_at: Timestamp(1_000),
        finished_at: Some(Timestamp(2_000)),
        outcome: StepOutcome::Done,
        thread: 0,
    };
    let mut past = store.create_run(workflow, RunTrigger::Manual, None, None).unwrap();
    past.status = RunStatus::Done;
    past.started_at = Timestamp(1_000);
    past.finished_at = Some(Timestamp(2_000));
    past.step_id = StepId(1);
    past.path = vec![step];
    let id = store.insert_run(&past).unwrap();
    assert_eq!(store.latest_run(workflow).unwrap(), Some(rtveli_model::Run { id, ..past }));

    let said =
        store.append_message_at(launch, None, Author::User, MessageBody::user("Then"), Timestamp(1_500)).unwrap();
    assert_eq!(store.recent_messages(launch, None, 10).unwrap(), std::slice::from_ref(&said));
    assert_eq!(said.at, Timestamp(1_500));
}

#[test]
fn a_run_keeps_the_step_it_was_started_at() {
    use rtveli_model::{RunTrigger, StepId};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let launch = store.create_channel(&group("launch", &[ada])).unwrap().id;
    let workflow = store.create_workflow(&weekly_report(launch, ada)).unwrap().id;
    let from_first = store.create_run(workflow, RunTrigger::Manual, None, None).unwrap();
    let mut from_second = store.create_run(workflow, RunTrigger::Manual, None, Some(StepId(2))).unwrap();
    assert_eq!((from_first.from_step, from_second.from_step), (None, Some(StepId(2))));
    from_second.step = 1;
    store.update_run(&from_second).unwrap();
    assert_eq!(store.runs(workflow, 10).unwrap(), vec![from_second, from_first]);
}

#[test]
fn runs_saved_before_step_ids_keep_their_step() {
    use rtveli_model::{RunStatus, StepId};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rtveli.db");
    {
        let mut conn = Connection::open(&path).unwrap();
        migrations::migrate_to(&mut conn, 26).unwrap();
        conn.execute_batch(
            r#"INSERT INTO channels (id, kind, name, created_at, updated_at) VALUES (3, 'group', 'launch', 1, 1);
               INSERT INTO workflows (id, name, channel_id, definition, created_at, updated_at)
                   VALUES (5, 'Release', 3, '{"schedule":null,"steps":[{"type":"approve","text":"Ship?"}],"enabled":true}', 1, 1);
               INSERT INTO workflow_runs (workflow_id, trigger, status, step, started_at)
                   VALUES (5, 'manual', 'awaiting_approval', 1, 2);"#,
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    let runs = store.active_runs().unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!((runs[0].status, runs[0].step, runs[0].step_id), (RunStatus::AwaitingApproval, 1, StepId(0)));
}

#[test]
fn a_runs_path_is_saved_with_it_and_kept_up_to_date() {
    use rtveli_model::{RunStatus, RunStep, RunTrigger, StepId, StepOutcome, Timestamp};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let launch = store.create_channel(&group("launch", &[ada])).unwrap().id;
    let workflow = store.create_workflow(&weekly_report(launch, ada)).unwrap().id;
    let step = |id, number, outcome| RunStep {
        step: StepId(id),
        number,
        started_at: Timestamp(10),
        finished_at: None,
        outcome,
        thread: 0,
    };

    let mut run = store.create_run(workflow, RunTrigger::Manual, None, None).unwrap();
    run.path.push(step(1, 1, StepOutcome::Running));
    store.update_run(&run).unwrap();
    assert_eq!(store.latest_run(workflow).unwrap().unwrap().path, run.path);

    run.path[0].outcome = StepOutcome::Failed { why: "the agent stopped".into() };
    run.path[0].finished_at = Some(Timestamp(20));
    run.path.push(step(2, 2, StepOutcome::Waiting));
    run.status = RunStatus::AwaitingApproval;
    store.update_run(&run).unwrap();
    assert_eq!(store.active_runs().unwrap(), std::slice::from_ref(&run), "the last step changed, one was added");

    run.path[1].outcome = StepOutcome::Rejected { note: Some("Shorter, please.".into()) };
    run.path.push(step(1, 1, StepOutcome::Stopped));
    run.status = RunStatus::Cancelled;
    store.update_run(&run).unwrap();
    assert_eq!(store.runs(workflow, 10).unwrap(), [run]);
}

#[test]
fn a_step_outcome_that_does_not_decode_loads_as_unknown() {
    use rtveli_model::{RunStatus, RunStep, RunTrigger, StepId, StepOutcome, Timestamp};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let launch = store.create_channel(&group("launch", &[ada])).unwrap().id;
    let workflow = store.create_workflow(&weekly_report(launch, ada)).unwrap().id;
    let mut run = store.create_run(workflow, RunTrigger::Manual, None, None).unwrap();
    let step = |id, outcome| RunStep {
        step: StepId(id),
        number: id as usize,
        started_at: Timestamp(10),
        finished_at: Some(Timestamp(20)),
        outcome,
        thread: 0,
    };
    run.path = vec![step(1, StepOutcome::Done), step(2, StepOutcome::Done), step(3, StepOutcome::Running)];
    run.path[2].finished_at = None;
    store.update_run(&run).unwrap();
    let damage = |seq: i64, outcome: &str| {
        store
            .conn
            .execute(
                "UPDATE workflow_run_steps SET outcome = ?1 WHERE run_id = ?2 AND seq = ?3",
                rusqlite::params![outcome, run.id.0, seq],
            )
            .unwrap()
    };
    assert_eq!(damage(0, "not json {"), 1);
    assert_eq!(damage(1, r#"{"type":"skipped"}"#), 1);

    let active = store.active_runs().unwrap();
    assert_eq!(active.len(), 1, "the run still loads");
    let outcomes: Vec<_> = active[0].path.iter().map(|s| s.outcome.clone()).collect();
    assert_eq!(outcomes, [StepOutcome::Unknown, StepOutcome::Unknown, StepOutcome::Running]);
    assert_eq!(store.latest_run(workflow).unwrap().unwrap().status, RunStatus::Running);
}

#[test]
fn runs_from_before_paths_load_with_an_empty_path() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rtveli.db");
    {
        let mut conn = Connection::open(&path).unwrap();
        migrations::migrate_to(&mut conn, 27).unwrap();
        conn.execute_batch(
            r#"INSERT INTO channels (id, kind, name, created_at, updated_at) VALUES (3, 'group', 'launch', 1, 1);
               INSERT INTO workflows (id, name, channel_id, definition, created_at, updated_at)
                   VALUES (5, 'Release', 3, '{"schedule":null,"steps":[{"id":1,"type":"approve","text":"Ship?"}],"enabled":true}', 1, 1);
               INSERT INTO workflow_runs (workflow_id, trigger, status, step, started_at, finished_at, step_id)
                   VALUES (5, 'manual', 'done', 0, 2, 3, 1);"#,
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    let runs = store.runs(rtveli_model::WorkflowId(5), 10).unwrap();
    assert_eq!(runs.len(), 1);
    assert!(runs[0].path.is_empty(), "{:?}", runs[0].path);
}

#[test]
fn a_waiting_runs_resume_time_is_kept_and_older_runs_are_not_waiting() {
    use rtveli_model::{RunTrigger, Timestamp};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rtveli.db");
    {
        let mut conn = Connection::open(&path).unwrap();
        migrations::migrate_to(&mut conn, 28).unwrap();
        conn.execute_batch(
            r#"INSERT INTO channels (id, kind, name, created_at, updated_at) VALUES (3, 'group', 'launch', 1, 1);
               INSERT INTO workflows (id, name, channel_id, definition, created_at, updated_at)
                   VALUES (5, 'Release', 3, '{"schedule":null,"steps":[{"id":1,"type":"approve","text":"Ship?"}],"enabled":true}', 1, 1);
               INSERT INTO workflow_runs (workflow_id, trigger, status, step, started_at, step_id)
                   VALUES (5, 'manual', 'awaiting_approval', 0, 2, 1);"#,
        )
        .unwrap();
    }
    let mut store = Store::open(&path).unwrap();
    let old = store.active_runs().unwrap();
    assert_eq!(old.len(), 1);
    assert_eq!(old[0].resume_at, None, "a run from before waits isn't waiting on one");

    let mut run = store.create_run(rtveli_model::WorkflowId(5), RunTrigger::Manual, None, None).unwrap();
    run.resume_at = Some(Timestamp(1_800_000));
    store.update_run(&run).unwrap();
    assert_eq!(store.latest_run(rtveli_model::WorkflowId(5)).unwrap(), Some(run.clone()));
    run.resume_at = None;
    store.update_run(&run).unwrap();
    assert_eq!(store.latest_run(rtveli_model::WorkflowId(5)).unwrap().unwrap().resume_at, None);
}

#[test]
fn a_runs_threads_and_each_path_steps_thread_are_saved_with_it() {
    use rtveli_model::{RunStep, RunTrigger, StepId, StepOutcome, Thread, ThreadStatus, Timestamp};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let launch = store.create_channel(&group("launch", &[ada])).unwrap().id;
    let workflow = store.create_workflow(&weekly_report(launch, ada)).unwrap().id;
    let mut run = store.create_run(workflow, RunTrigger::Manual, None, None).unwrap();
    let thread =
        |id, step: u32, status| Thread { id, step_id: StepId(step), step: step as usize - 1, status, resume_at: None };
    run.threads = vec![thread(1, 3, ThreadStatus::Arrived), thread(2, 4, ThreadStatus::AwaitingApproval)];
    run.threads[1].resume_at = None;
    let step = |id: u32, thread, outcome| RunStep {
        step: StepId(id),
        number: id as usize,
        started_at: Timestamp(10),
        finished_at: None,
        outcome,
        thread,
    };
    run.path = vec![step(3, 1, StepOutcome::Running), step(4, 2, StepOutcome::Waiting)];
    store.update_run(&run).unwrap();
    assert_eq!(store.active_runs().unwrap(), std::slice::from_ref(&run));

    run.threads.clear();
    store.update_run(&run).unwrap();
    assert_eq!(store.latest_run(workflow).unwrap().unwrap().threads, []);
}

#[test]
fn a_thread_keeps_its_messages_sessions_and_places_apart_from_the_main_chat() {
    use rtveli_model::{MessageId, PersonId, ThreadOutcome};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap();
    let launch = store.create_channel(&group("launch", &[ada.id])).unwrap();
    let parent = store.append_message(launch.id, None, Author::User, MessageBody::user("Fix the export")).unwrap();
    let new = crate::NewThread {
        channel: launch.id,
        parent: parent.id,
        agent: ada.id,
        title: "Fix the export",
        started_by: &Author::User,
        batch: Some(4),
    };
    let mut saved = store.create_thread(&new).unwrap();
    let thread = saved.thread.id;
    let reply = store
        .append_message(launch.id, Some(thread), ada_ref(ada.id), MessageBody::Agent { text: "Done.".into() })
        .unwrap();
    assert_eq!(reply.thread, Some(thread));

    // Each conversation reads only its own.
    let main = store.recent_messages(launch.id, None, 10).unwrap();
    assert_eq!(main.iter().map(|m| m.id).collect::<Vec<_>>(), [parent.id]);
    let in_thread = store.recent_messages(launch.id, Some(thread), 10).unwrap();
    assert_eq!((in_thread.len(), in_thread[0].thread), (1, Some(thread)));
    assert_eq!(store.count_messages_between(launch.id, None, MessageId(0), MessageId(i64::MAX)).unwrap(), 1);

    saved.thread.title = "Fix the CSV export".into();
    saved.thread.branch = Some("rtveli-threads/ada/fix-the-export".into());
    saved.worktree = Some(PathBuf::from("/data/worktrees/app/.threads/ada/fix-the-export"));
    saved.base_commit = Some("abc123".into());
    saved.reported = true;
    saved.outcome = Some(ThreadOutcome::Done);
    store.save_thread(&saved).unwrap();
    assert_eq!(store.threads().unwrap(), [saved.clone()]);

    let session = crate::SavedSession {
        provider: "codex".into(),
        session_id: "s1".into(),
        seen: Some(reply.id),
        notes: None,
        account: None,
    };
    store.save_thread_session(ada.id, thread, &session).unwrap();
    assert_eq!(store.saved_thread_session(ada.id, thread).unwrap(), Some(session));
    assert_eq!(store.saved_session(ada.id, launch.id).unwrap(), None, "the main chat's session is its own");
    store.mark_thread_read(Some(PersonId(7)), thread, reply.id).unwrap();
    assert_eq!(store.thread_reads().unwrap(), [(Some(PersonId(7)), thread, reply.id)]);

    // Deleting it takes its messages, session and places along; the main chat stays.
    store.delete_thread(thread).unwrap();
    assert!(store.threads().unwrap().is_empty());
    assert!(store.recent_messages(launch.id, Some(thread), 10).unwrap().is_empty());
    assert_eq!(store.recent_messages(launch.id, None, 10).unwrap().len(), 1);
    assert_eq!(store.saved_thread_session(ada.id, thread).unwrap(), None);
    assert!(store.thread_reads().unwrap().is_empty());
}

#[test]
fn compacting_is_on_at_80_percent_for_agents_from_before_it_and_can_be_off() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rtveli.db");
    {
        let mut conn = Connection::open(&path).unwrap();
        migrations::migrate_to(&mut conn, 35).unwrap();
        conn.execute_batch(
            r#"INSERT INTO agents (id, name, instructions, provider, folder, created_at, updated_at)
                   VALUES (1, 'Ada', '', '{"kind":"codex"}', '/work/ada', 1, 1);"#,
        )
        .unwrap();
    }
    let mut store = Store::open(&path).unwrap();
    assert_eq!(store.agents().unwrap()[0].spec.compact_at, Some(AgentSpec::COMPACT_AT));
    let never = AgentSpec { compact_at: None, ..spec("Grace") };
    let grace = store.create_agent(&never).unwrap();
    assert_eq!(store.agent(grace.id).unwrap().spec.compact_at, None);
    store.update_agent(grace.id, &AgentSpec { compact_at: Some(60), ..never }).unwrap();
    assert_eq!(store.agent(grace.id).unwrap().spec.compact_at, Some(60));
}

#[test]
fn agents_from_before_access_ask_first_and_anyone_may_ask_them() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rtveli.db");
    {
        let mut conn = Connection::open(&path).unwrap();
        migrations::migrate_to(&mut conn, 36).unwrap();
        conn.execute_batch(
            r#"INSERT INTO agents (id, name, instructions, provider, folder, created_at, updated_at)
                   VALUES (1, 'Ada', '', '{"kind":"codex"}', '/work/ada', 1, 1);"#,
        )
        .unwrap();
    }
    let mut store = Store::open(&path).unwrap();
    let ada = &store.agents().unwrap()[0];
    assert_eq!((ada.spec.access, ada.spec.asked_by), (Access::AskFirst, AskedBy::Everyone));
    let free = AgentSpec { access: Access::FullAccess, asked_by: AskedBy::Owners, ..spec("Grace") };
    let grace = store.create_agent(&free).unwrap();
    let read = store.agent(grace.id).unwrap().spec;
    assert_eq!((read.access, read.asked_by), (Access::FullAccess, AskedBy::Owners));
    store
        .update_agent(grace.id, &AgentSpec { access: Access::WorkspaceOnly, asked_by: AskedBy::Everyone, ..free })
        .unwrap();
    let read = store.agent(grace.id).unwrap().spec;
    assert_eq!((read.access, read.asked_by), (Access::WorkspaceOnly, AskedBy::Everyone));
}

#[test]
fn notes_wait_with_a_session_until_its_next_one_has_them() {
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap();
    let channel = store.direct_channel(ada.id).unwrap();
    let afresh = crate::SavedSession {
        provider: "codex".into(),
        session_id: String::new(),
        seen: None,
        notes: Some("Fixing the CSV export; quotes are left.".into()),
        account: None,
    };
    store.save_session(ada.id, channel, &afresh).unwrap();
    assert_eq!(store.saved_session(ada.id, channel).unwrap(), Some(afresh.clone()));
    store.clear_session_notes(ada.id, channel).unwrap();
    assert_eq!(store.saved_session(ada.id, channel).unwrap().and_then(|s| s.notes), None);
}

#[test]
fn data_from_before_threads_reads_as_the_main_chat() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rtveli.db");
    {
        let mut conn = Connection::open(&path).unwrap();
        migrations::migrate_to(&mut conn, 33).unwrap();
        conn.execute_batch(
            r#"INSERT INTO agents (id, name, instructions, provider, folder, created_at, updated_at)
                   VALUES (1, 'Ada', '', '{"kind":"codex"}', '/work/ada', 1, 1);
               INSERT INTO channels (id, kind, name, created_at, updated_at) VALUES (3, 'group', 'launch', 1, 1);
               INSERT INTO messages (id, channel_id, author, kind, body, created_at)
                   VALUES (9, 3, '{"kind":"user"}', 'user', '{"type":"user","text":"Hello"}', 2);
               INSERT INTO sessions (agent_id, channel_id, provider, session_id, seen) VALUES (1, 3, 'codex', 's1', 9);"#,
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    let channel = rtveli_model::ChannelId(3);
    let old = store.recent_messages(channel, None, 10).unwrap();
    assert_eq!((old.len(), old[0].thread, old[0].body.text()), (1, None, Some("Hello")));
    assert!(store.threads().unwrap().is_empty());
    assert_eq!(store.agents().unwrap()[0].spec.threads_at_once, AgentSpec::THREADS_AT_ONCE);
    assert_eq!(store.saved_session(AgentId(1), channel).unwrap().map(|s| s.session_id), Some("s1".into()));
}

#[test]
fn runs_from_before_threads_load_without_them_and_each_step_on_thread_zero() {
    use rtveli_model::{RunStatus, StepId, Thread, ThreadStatus};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rtveli.db");
    {
        let mut conn = Connection::open(&path).unwrap();
        migrations::migrate_to(&mut conn, 29).unwrap();
        conn.execute_batch(
            r#"INSERT INTO channels (id, kind, name, created_at, updated_at) VALUES (3, 'group', 'launch', 1, 1);
               INSERT INTO workflows (id, name, channel_id, definition, created_at, updated_at)
                   VALUES (5, 'Release', 3, '{"schedule":null,"steps":[{"id":1,"type":"approve","text":"Ship?"}],"enabled":true}', 1, 1);
               INSERT INTO workflow_runs (id, workflow_id, trigger, status, step, started_at, step_id)
                   VALUES (8, 5, 'manual', 'awaiting_approval', 0, 2, 1);
               INSERT INTO workflow_run_steps (run_id, seq, step_id, number, started_at, outcome)
                   VALUES (8, 0, 1, 1, 2, '{"type":"waiting"}');"#,
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    let old = store.active_runs().unwrap();
    assert_eq!(old.len(), 1);
    assert!(old[0].threads.is_empty());
    assert_eq!(old[0].path[0].thread, 0);
    let one = Thread { id: 0, step_id: StepId(1), step: 0, status: ThreadStatus::AwaitingApproval, resume_at: None };
    assert_eq!((old[0].status, old[0].live_threads()), (RunStatus::AwaitingApproval, vec![one]));
}

#[test]
fn unreadable_threads_fall_back_to_the_runs_summary_instead_of_stopping_the_workspace_opening() {
    use rtveli_model::{RunStatus, RunTrigger, StepId, Thread, ThreadStatus};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let launch = store.create_channel(&group("launch", &[ada])).unwrap().id;
    let workflow = store.create_workflow(&weekly_report(launch, ada)).unwrap().id;
    let run = store.create_run(workflow, RunTrigger::Manual, None, None).unwrap();
    let newer = r#"[{"id":1,"step_id":2,"step":1,"status":"thinking_it_over"}]"#;
    for threads in ["not json at all {", newer] {
        store
            .conn
            .execute(
                "UPDATE workflow_runs SET status = 'running', step = 1, step_id = 2, threads = ?2 WHERE id = ?1",
                (run.id.0, threads),
            )
            .unwrap();
        let active = store.active_runs().unwrap();
        assert_eq!(active.len(), 1, "{threads}");
        assert!(active[0].threads.is_empty(), "{threads}");
        let one = Thread { id: 0, step_id: StepId(2), step: 1, status: ThreadStatus::Running, resume_at: None };
        assert_eq!((active[0].status, active[0].live_threads()), (RunStatus::Running, vec![one]));
        assert!(store.latest_run(workflow).unwrap().is_some());
    }
}

#[test]
fn people_are_found_by_token_and_tokens_can_change() {
    use rtveli_model::Role;
    let store = Store::open_in_memory().unwrap();
    let owner = store.create_person("Mirian", Role::Owner, "hash-1").unwrap();
    let nino = store.create_person("Nino", Role::Member, "hash-2").unwrap();
    assert!(matches!(store.create_person("nino", Role::Member, "hash-3"), Err(StoreError::PersonNameTaken(_))));
    assert_eq!(store.people().unwrap(), [owner.clone(), nino.clone()]);
    assert_eq!(store.person_by_token("hash-2").unwrap(), Some(nino.clone()));
    assert_eq!(store.person_by_token("nope").unwrap(), None);

    store.set_token(nino.id, "hash-4").unwrap();
    assert_eq!(store.person_by_token("hash-2").unwrap(), None, "the old token stops working");
    store.delete_person(nino.id).unwrap();
    assert_eq!(store.person_by_token("hash-4").unwrap(), None);
}

#[test]
fn a_turns_model_is_kept_with_its_spend_and_copied_into_a_fork() {
    use rtveli_model::{Spend, Tokens};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap();
    let direct = store.direct_channel(ada.id).unwrap();
    let asked = store.append_message(direct, None, Author::User, MessageBody::user("Try the bigger model")).unwrap();
    let mut reply =
        store.append_message(direct, None, ada_ref(ada.id), MessageBody::Agent { text: "Done".into() }).unwrap();
    reply.spent = Some(Spend { tokens: Tokens { input: 10, output: 2, cached: 0 }, cost_micros: None });
    reply.model = Some("fake-2".into());
    store.update_messages([&reply]).unwrap();
    // A row from before models were kept reads as before.
    store
        .conn
        .execute(
            "UPDATE messages SET spent = ?1 WHERE id = ?2",
            rusqlite::params![r#"{"tokens":{"input":1,"output":1,"cached":0}}"#, asked.id.0],
        )
        .unwrap();

    let kept = store.messages_through(direct, reply.id).unwrap();
    assert_eq!(kept.iter().map(|m| m.model.as_deref()).collect::<Vec<_>>(), [None, Some("fake-2")]);
    assert_eq!(kept[0].spent.map(|s| s.tokens.input), Some(1));

    let fork = store.create_channel(&group("ada-fork", &[ada.id])).unwrap();
    store.copy_messages(fork.id, &kept).unwrap();
    let copied = store.recent_messages(fork.id, None, 10).unwrap();
    assert_eq!(copied.len(), 2);
    assert_eq!(
        (copied[1].model.as_deref(), copied[1].spent, &copied[1].author),
        (Some("fake-2"), reply.spent, &ada_ref(ada.id))
    );
    assert!(copied[0].id > reply.id, "copies get ids of their own");
}

/// A secret write with a value sealed as `sealed` followed by its id.
fn write<'a>(
    id: Option<rtveli_model::SecretId>,
    name: &'a str,
    scope: &'a rtveli_model::SecretScope,
    seal: Option<&'a dyn Fn(rtveli_model::SecretId) -> Result<Vec<u8>, String>>,
) -> crate::SecretWrite<'a> {
    crate::SecretWrite {
        id,
        name,
        scope,
        value: seal.map(|seal| crate::NewValue { hint: "••••", set_by: "You", seal }),
    }
}

#[test]
fn secrets_keep_their_scope_and_names_are_unique() {
    use rtveli_model::{SecretError, SecretScope};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap().id;
    let linus = store.create_agent(&spec("Linus")).unwrap().id;
    let seal = |id: rtveli_model::SecretId| Ok(format!("sealed-{}", id.0).into_bytes());
    let (all, both) = (SecretScope::All, SecretScope::Agents(vec![ada, linus]));
    let ids = store
        .save_secrets(&[write(None, "OPENAI_API_KEY", &all, Some(&seal)), write(None, "GH_TOKEN", &both, Some(&seal))])
        .unwrap();
    let (key, token) = (ids[0], ids[1]);
    let taken = store.save_secrets(&[write(None, "OPENAI_API_KEY", &all, Some(&seal))]).unwrap_err();
    assert!(matches!(taken, StoreError::Secret(SecretError::Taken(ref name)) if name == "OPENAI_API_KEY"));

    let saved = store.secrets().unwrap();
    assert_eq!(saved.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["GH_TOKEN", "OPENAI_API_KEY"]);
    assert_eq!(saved[0].scope, both);
    assert_eq!(saved[1].sealed, Some(format!("sealed-{}", key.0).into_bytes()), "sealed for its own id");

    // All or none: a second write that fails takes the first back with it.
    let only_linus = SecretScope::Agents(vec![linus]);
    let failing = |_: rtveli_model::SecretId| Err("no key".to_string());
    let error = store
        .save_secrets(&[write(Some(key), "OPENAI_KEY", &only_linus, None), write(None, "NEW", &all, Some(&failing))])
        .unwrap_err();
    assert_eq!(error.to_string(), "Could not keep the secret: no key");
    assert!(store.secrets().unwrap().iter().any(|s| s.name == "OPENAI_API_KEY" && s.scope == SecretScope::All));

    // Renamed and scoped in one write, its value untouched.
    store.save_secrets(&[write(Some(key), "OPENAI_KEY", &only_linus, None)]).unwrap();
    let renamed = store.save_secrets(&[write(Some(key), "GH_TOKEN", &only_linus, None)]);
    assert!(matches!(renamed, Err(StoreError::Secret(SecretError::Taken(_)))));
    store.delete_agent(linus).unwrap();
    let saved = store.secrets().unwrap();
    let key_now = saved.iter().find(|s| s.id == key).unwrap();
    assert_eq!((key_now.name.as_str(), key_now.scope.clone()), ("OPENAI_KEY", SecretScope::Agents(vec![])));
    assert_eq!(key_now.sealed, Some(format!("sealed-{}", key.0).into_bytes()));
    assert_eq!(saved.iter().find(|s| s.id == token).unwrap().scope, SecretScope::Agents(vec![ada]));

    store.delete_secret(token).unwrap();
    assert_eq!(store.secrets().unwrap().len(), 1);
    let gone = store.save_secrets(&[write(Some(token), "GH_TOKEN", &all, None)]);
    assert!(matches!(gone, Err(StoreError::Secret(SecretError::NoSuchSecret))));
}

#[test]
fn a_backup_carries_no_sealed_values() {
    use rtveli_model::SecretScope;
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("rtveli.db")).unwrap();
    let sealed = b"SEALED-VALUE-THAT-MUST-NOT-TRAVEL";
    let seal = |_: rtveli_model::SecretId| Ok(sealed.to_vec());
    store.save_secrets(&[write(None, "API_KEY", &SecretScope::All, Some(&seal))]).unwrap();
    let copy = dir.path().join("backup.db");
    store.backup_to(&copy).unwrap();

    let bytes = std::fs::read(&copy).unwrap();
    assert!(!bytes.windows(sealed.len()).any(|w| w == sealed), "the sealed value is in the backup");
    let restored = Store::open(&copy).unwrap().secrets().unwrap();
    assert_eq!((restored[0].name.as_str(), restored[0].sealed.clone()), ("API_KEY", None));
    assert_eq!(store.secrets().unwrap()[0].sealed.as_deref(), Some(&sealed[..]));
}

#[test]
fn accounts_keep_their_order_and_names_are_unique_per_provider_ignoring_case() {
    use rtveli_model::{AccountError, ProviderKind, SecretId, SignIn};
    let mut store = Store::open_in_memory().unwrap();
    let folder = |path: &str| SignIn::Folder { path: path.into() };
    let work = store.add_account(ProviderKind::ClaudeCode, "Work", &folder("/a")).unwrap();
    let home = store.add_account(ProviderKind::ClaudeCode, "Home", &folder("/b")).unwrap();
    // Another provider may use the same name.
    let codex = store.add_account(ProviderKind::Codex, "work", &folder("/c")).unwrap();
    let again = store.add_account(ProviderKind::ClaudeCode, "WORK", &folder("/d"));
    assert!(matches!(again, Err(StoreError::Account(AccountError::Taken { .. }))), "{again:?}");
    let names = |store: &Store| store.accounts().unwrap().into_iter().map(|a| a.name).collect::<Vec<_>>();
    assert_eq!(names(&store), ["Work", "Home", "work"]);

    store.order_accounts(&[home, work]).unwrap();
    assert_eq!(names(&store), ["Home", "Work", "work"]);
    let mut changed = store.accounts().unwrap().remove(1);
    changed.sign_in = SignIn::Secret { secret: SecretId(4), variable: None };
    store.update_account(&changed).unwrap();
    assert_eq!(store.accounts().unwrap()[1], changed);
    store.delete_account(codex).unwrap();
    assert_eq!(names(&store), ["Home", "Work"]);
}

#[test]
fn a_session_remembers_its_account_until_the_account_goes() {
    use rtveli_model::{ProviderKind, SignIn};
    let mut store = Store::open_in_memory().unwrap();
    let ada = store.create_agent(&spec("Ada")).unwrap();
    let channel = store.direct_channel(ada.id).unwrap();
    let work = store.add_account(ProviderKind::Codex, "Work", &SignIn::Folder { path: "/a".into() }).unwrap();
    let session = crate::SavedSession {
        provider: "codex".into(),
        session_id: "s1".into(),
        seen: None,
        notes: Some("notes".into()),
        account: Some(work),
    };
    store.save_session(ada.id, channel, &session).unwrap();
    assert_eq!(store.saved_session(ada.id, channel).unwrap(), Some(session));
    store.delete_account(work).unwrap();
    let left = store.saved_session(ada.id, channel).unwrap().unwrap();
    assert_eq!((left.session_id.as_str(), left.account, left.notes.as_deref()), ("", None, Some("notes")));
}

#[test]
fn sessions_from_before_accounts_ran_on_the_own_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rtveli.db");
    {
        let mut conn = Connection::open(&path).unwrap();
        migrations::migrate_to(&mut conn, 37).unwrap();
        conn.execute_batch(
            r#"INSERT INTO agents (id, name, instructions, provider, folder, created_at, updated_at)
                   VALUES (1, 'Ada', '', '{"kind":"codex"}', '/w', 1, 1);
               INSERT INTO channels (id, kind, name, created_at, updated_at) VALUES (3, 'group', 'launch', 1, 1);
               INSERT INTO sessions (agent_id, channel_id, provider, session_id) VALUES (1, 3, 'codex', 's1');"#,
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    let saved = store.saved_session(AgentId(1), rtveli_model::ChannelId(3)).unwrap().unwrap();
    assert_eq!((saved.session_id.as_str(), saved.account), ("s1", None));
}

/// A ledger row for `model` at `at`, costing `cost_micros`.
fn spent(model: &str, input: u64, cost_micros: Option<u64>, at: i64) -> crate::UsageRecord {
    use rtveli_model::{Spend, Tokens};
    crate::UsageRecord {
        agent: AgentId(1),
        agent_name: "Ada".into(),
        channel: rtveli_model::ChannelId(1),
        message: None,
        provider: "codex".into(),
        model: model.into(),
        spend: Spend { tokens: Tokens { input, output: 100, cached: 0 }, cost_micros },
        at: rtveli_model::Timestamp(at),
    }
}

#[test]
fn spending_between_two_moments_leaves_out_the_later_one() {
    use rtveli_model::{Spend, Timestamp, Tokens};
    let store = Store::open_in_memory().unwrap();
    for (input, cost, at) in [(1, None, 99), (10, None, 100), (100, Some(7), 150), (1_000, Some(9), 200)] {
        store.record_usage(&spent("gpt-6-luna", input, cost, at)).unwrap();
    }
    let between = store.spent_between(Timestamp(100), Timestamp(200)).unwrap();
    assert_eq!(between, Spend { tokens: Tokens { input: 110, output: 200, cached: 0 }, cost_micros: Some(7) });
    let unpriced = store.spent_between(Timestamp(0), Timestamp(101)).unwrap();
    assert_eq!((unpriced.tokens.input, unpriced.cost_micros), (11, None), "no cost when no turn had one");
    assert_eq!(store.spent_between(Timestamp(300), Timestamp(400)).unwrap(), Spend::default());
}

#[test]
fn pricing_unpriced_turns_leaves_priced_ones_and_other_models_alone() {
    use rtveli_model::{ModelPrice, Timestamp};
    let mut store = Store::open_in_memory().unwrap();
    store.record_usage(&spent("gpt-6-luna", 1_000, None, 1)).unwrap();
    store.record_usage(&spent("gpt-6-luna", 2_000, Some(5), 2)).unwrap();
    store.record_usage(&spent("gpt-6-luna", 3_000, Some(0), 3)).unwrap();
    store.record_usage(&spent("gpt-6-luna-mini", 4_000, None, 4)).unwrap();

    let price = ModelPrice { model: "gpt-6-luna".into(), input: 2.0, output: 10.0, cached: None };
    assert_eq!(store.price_unpriced(&price).unwrap(), 1);
    let costs: Vec<Option<u64>> =
        store.usage_since(Timestamp(0)).unwrap().iter().map(|record| record.spend.cost_micros).collect();
    assert_eq!(costs, [Some(2_000 + 1_000), Some(5), Some(0), None]);
    assert_eq!(store.price_unpriced(&price).unwrap(), 0, "nothing is left to price");
}
