//! Agents' access presets (how much they may do without asking) and who may ask them, against the
//! scripted fake agent: the session mode each preset sets, what Rtveli answers by it, what still
//! asks, and members refused by an agent only owners may ask.

// Test helpers may panic: a failed setup is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_agents::test_support::{fake_agent, rtveli_mcp};
use rtveli_core::model::{
    Access, AgentId, AgentSpec, AskedBy, Author, ChannelId, ChannelSpec, MessageBody, Person, Provider, Role, Step,
    WorkflowSpec,
};
use rtveli_core::{Command, Core, CoreError, Outcome, SideState, Workspace};
use serde_json::json;

fn spec(name: &str, folder: &Path) -> AgentSpec {
    let provider = Provider::Custom { command: format!("\"{}\"", fake_agent().display()) };
    AgentSpec { name: name.into(), provider, folder: folder.join(name), ..AgentSpec::default() }
}

fn create(core: &mut Core, spec: AgentSpec) -> AgentId {
    match core.execute(Command::CreateAgent { spec }) {
        Ok(Outcome::AgentCreated(id)) => id,
        other => panic!("create: {other:?}"),
    }
}

fn dm(core: &Core, agent: AgentId) -> ChannelId {
    core.direct_channel(agent).unwrap_or_else(|| panic!("no direct channel"))
}

fn group(core: &mut Core, name: &str, members: &[AgentId], lead: Option<AgentId>) -> ChannelId {
    let spec = ChannelSpec { name: name.into(), topic: String::new(), members: members.to_vec(), lead };
    match core.execute(Command::CreateChannel { spec }) {
        Ok(Outcome::ChannelCreated(id)) => id,
        other => panic!("channel: {other:?}"),
    }
}

fn send(core: &mut Core, channel: ChannelId, text: &str) {
    core.execute(Command::send(channel, text)).unwrap_or_else(|e| panic!("send: {e}"));
}

fn wait_until(core: &mut Core, done: impl Fn(&Core) -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        core.poll();
        if done(core) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out");
}

fn settle(core: &mut Core) {
    wait_until(core, |c| !c.any_busy());
}

/// What the agent said since the last person's message, its pieces around tool calls joined.
fn last_reply(core: &Core, channel: ChannelId, agent: AgentId) -> String {
    let messages = core.messages(channel);
    let since = messages.iter().rposition(|m| matches!(m.author, Author::User | Author::Person(_))).unwrap_or(0);
    messages[since..]
        .iter()
        .filter(|m| m.author.agent() == Some(agent))
        .filter_map(|m| if let MessageBody::Agent { text } = &m.body { Some(text.as_str()) } else { None })
        .collect()
}

fn notices(core: &Core, channel: ChannelId) -> Vec<String> {
    core.messages(channel)
        .iter()
        .filter_map(|m| if let MessageBody::Notice { text } = &m.body { Some(text.clone()) } else { None })
        .collect()
}

fn core() -> Core {
    Core::in_memory(Arc::new(|| {})).unwrap()
}

// What the presets set and answer

#[test]
fn full_access_sets_the_mode_that_bypasses_permissions_and_nobody_is_asked() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let rusa = create(&mut core, AgentSpec { access: Access::FullAccess, ..spec("Rusa", dir.path()) });
    let chat = dm(&core, rusa);
    // The fake asks the same in every mode, so what Rtveli answers shows too.
    send(&mut core, chat, "permission please");
    wait_until(&mut core, |c| !c.any_busy() || !c.permissions(chat).is_empty());
    assert!(core.permissions(chat).is_empty(), "nobody was asked");
    settle(&mut core);
    assert_eq!(last_reply(&core, chat, rusa), "You said: permission please Ran it. (mode bypassPermissions)");
}

#[test]
fn a_refusing_rule_still_refuses_under_full_access() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let rusa = create(&mut core, AgentSpec { access: Access::FullAccess, ..spec("Rusa", dir.path()) });
    core.execute(Command::AddPermissionRule { agent: Some(rusa), pattern: "Run `*".into(), allow: false }).unwrap();
    let chat = dm(&core, rusa);
    let elsewhere = dir.path().join("elsewhere.txt");
    send(&mut core, chat, &format!("permission please\nask-change {}", elsewhere.display()));
    wait_until(&mut core, |c| !c.any_busy() || !c.permissions(chat).is_empty());
    assert!(core.permissions(chat).is_empty(), "nobody was asked");
    settle(&mut core);
    // Only Rtveli can apply the rule, so the agent asks first and Rtveli answers for Full access.
    assert_eq!(
        last_reply(&core, chat, rusa),
        format!("You said: permission please\nask-change {0} Skipped it. Changed {0}.", elsewhere.display())
    );
    assert!(notices(&core, chat).contains(&"Refused by your rule: Run `ls`".to_string()));
}

#[test]
fn workspace_only_lets_its_own_files_through_and_asks_for_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let rusa = create(&mut core, AgentSpec { access: Access::WorkspaceOnly, ..spec("Rusa", dir.path()) });
    let chat = dm(&core, rusa);
    let mine = dir.path().join("Rusa/notes.txt");
    send(&mut core, chat, &format!("ask-change {}", mine.display()));
    settle(&mut core);
    // Its session stays in the mode that asks, so Rtveli looks at each edit.
    assert_eq!(
        last_reply(&core, chat, rusa),
        format!("You said: ask-change {} Changed {}.", mine.display(), mine.display())
    );

    // Its `.git` asks.
    let hook = dir.path().join("Rusa/.git/hooks/post-commit");
    send(&mut core, chat, &format!("ask-change {}", hook.display()));
    wait_until(&mut core, |c| !c.permissions(chat).is_empty());
    assert_eq!(core.permissions(chat)[0].1.title, format!("Edit {}", hook.display()));
    core.execute(Command::AnswerPermission { channel: chat, agent: rusa, option_id: None, thread: None }).unwrap();
    settle(&mut core);

    // A file outside its folder asks.
    let elsewhere = dir.path().join("elsewhere.txt");
    send(&mut core, chat, &format!("ask-change {}", elsewhere.display()));
    wait_until(&mut core, |c| !c.permissions(chat).is_empty());
    assert_eq!(core.permissions(chat)[0].1.title, format!("Edit {}", elsewhere.display()));
    core.execute(Command::AnswerPermission { channel: chat, agent: rusa, option_id: None, thread: None }).unwrap();
    settle(&mut core);

    // So does a command.
    send(&mut core, chat, "permission please");
    wait_until(&mut core, |c| !c.permissions(chat).is_empty());
    assert_eq!(core.permissions(chat)[0].1.title, "Run `ls`");
    core.execute(Command::Cancel { channel: chat }).unwrap();
    settle(&mut core);
}

#[test]
fn ask_first_asks_even_for_its_own_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let rusa = create(&mut core, spec("Rusa", dir.path()));
    assert_eq!(core.agent(rusa).unwrap().spec.access, Access::AskFirst, "the default");
    let chat = dm(&core, rusa);
    send(&mut core, chat, &format!("ask-change {}", dir.path().join("Rusa/notes.txt").display()));
    wait_until(&mut core, |c| !c.permissions(chat).is_empty());
    core.execute(Command::Cancel { channel: chat }).unwrap();
    settle(&mut core);
}

#[test]
fn a_turn_that_plans_only_looks_under_full_access() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let rusa = create(&mut core, AgentSpec { access: Access::FullAccess, ..spec("Rusa", dir.path()) });
    let chat = dm(&core, rusa);
    let plan = Command::Send {
        channel: chat,
        text: "permission please".into(),
        attachments: Vec::new(),
        reply_to: None,
        model: None,
        plan: true,
        thread: None,
    };
    core.execute(plan).unwrap();
    settle(&mut core);
    let said = core
        .messages(chat)
        .iter()
        .filter(|m| m.author.agent() == Some(rusa))
        .filter_map(|m| m.body.text().map(String::from))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(said.contains("Skipped it.") && said.contains("(plan mode)"), "{said}");
    assert!(!said.contains("bypassPermissions"), "{said}");
    assert!(
        notices(&core, chat).iter().any(|n| n.starts_with("Rusa asked to Run `ls` while planning. Rtveli said no")),
        "{:?}",
        notices(&core, chat)
    );
}

#[test]
fn a_side_question_only_looks_under_full_access() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let rusa = create(&mut core, AgentSpec { access: Access::FullAccess, ..spec("Rusa", dir.path()) });
    let chat = dm(&core, rusa);
    let ask = Command::AskSideQuestion { channel: chat, agent: rusa, text: "permission please".into(), thread: None };
    core.execute(ask).unwrap();
    wait_until(&mut core, |c| c.side_questions_for(None).iter().any(|q| q.state != SideState::Asking));
    let answer = core.side_questions_for(None)[0].answer.clone();
    // Its command stopped it, as any change does: nothing ran, and it stayed in plan mode.
    assert!(!answer.contains("Ran it.") && answer.ends_with("(plan mode)"), "{answer}");
}

#[test]
fn a_new_access_reaches_a_running_session_at_its_next_turn() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let rusa = create(&mut core, spec("Rusa", dir.path()));
    let chat = dm(&core, rusa);
    send(&mut core, chat, "first [slow]");
    assert!(core.status(rusa, chat).is_busy());
    // Busy: the session goes on, and is told at its next turn.
    let spec = AgentSpec { access: Access::FullAccess, ..core.agent(rusa).unwrap().spec.clone() };
    core.execute(Command::UpdateAgent { agent: rusa, spec }).unwrap();
    send(&mut core, chat, "second");
    settle(&mut core);
    let said: Vec<String> = core
        .messages(chat)
        .iter()
        .filter(|m| m.author.agent() == Some(rusa))
        .filter_map(|m| m.body.text().map(String::from))
        .collect();
    assert_eq!(said, ["You said: first [slow]", "You said: second (mode bypassPermissions)"]);
}

#[test]
fn changing_access_and_who_may_ask_is_in_the_activity_log() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let rusa = create(&mut core, spec("Rusa", dir.path()));
    let spec =
        AgentSpec { access: Access::FullAccess, asked_by: AskedBy::Owners, ..core.agent(rusa).unwrap().spec.clone() };
    core.execute(Command::UpdateAgent { agent: rusa, spec }).unwrap();
    let logged: Vec<String> = core.activity().unwrap().into_iter().map(|a| a.text).collect();
    assert!(logged.contains(&"Set Rusa's access to Full access".to_string()), "{logged:?}");
    assert!(logged.contains(&"Set who may ask Rusa to owners only".to_string()), "{logged:?}");
    let spec = core.agent(rusa).unwrap().spec.clone();
    assert_eq!((spec.access, spec.asked_by), (Access::FullAccess, AskedBy::Owners));
}

// Who may ask

/// A team: Rusa, whom only owners may ask, and Ada, whom anyone may, in #launch led by Rusa; Lela,
/// a member, and Mirian, an owner.
struct Team {
    core: Core,
    rusa: AgentId,
    ada: AgentId,
    launch: ChannelId,
    lela: Author,
    mirian: Author,
    _dir: tempfile::TempDir,
}

fn team(core: Core) -> Team {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core;
    let rusa = create(&mut core, AgentSpec { asked_by: AskedBy::Owners, ..spec("Rusa", dir.path()) });
    let ada = create(&mut core, spec("Ada", dir.path()));
    let launch = group(&mut core, "launch", &[rusa, ada], Some(rusa));
    let person = |core: &mut Core, name: &str, role| -> Author {
        let (person, _): (Person, String) = core.invite(name, role).unwrap();
        Author::Person(person.as_ref())
    };
    let lela = person(&mut core, "Lela", Role::Member);
    let mirian = person(&mut core, "Mirian", Role::Owner);
    Team { core, rusa, ada, launch, lela, mirian, _dir: dir }
}

fn refused(result: Result<Outcome, CoreError>) {
    match result {
        Err(e @ CoreError::OwnersOnly { .. }) => assert_eq!(e.to_string(), "Only owners may ask Rusa."),
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn members_are_refused_on_an_agent_only_owners_may_ask() {
    let Team { mut core, rusa, ada, launch, lela, mirian, .. } = team(core());
    let chat = dm(&core, rusa);
    let before = core.messages(launch).len();
    let as_lela = |core: &mut Core, command| core.execute_as(lela.clone(), command);

    refused(as_lela(&mut core, Command::send(chat, "hello")));
    refused(as_lela(&mut core, Command::send(launch, "@Rusa look")));
    refused(as_lela(&mut core, Command::send(launch, "@all look")));
    // Mentioning nobody, it would go to the lead: it goes nowhere.
    refused(as_lela(&mut core, Command::send(launch, "anyone?")));
    assert_eq!(core.messages(launch).len(), before, "nothing was posted");
    let steer =
        Command::Steer { channel: chat, text: "faster".into(), attachments: vec![], reply_to: None, thread: None };
    refused(as_lela(&mut core, steer));
    let thread = |agent| Command::StartThread {
        channel: launch,
        parent: None,
        agent: Some(agent),
        text: "on the side".into(),
        attachments: vec![],
    };
    refused(as_lela(&mut core, thread(rusa)));
    assert!(core.threads(launch).is_empty(), "no thread was started");
    let side = Command::AskSideQuestion { channel: launch, agent: rusa, text: "why?".into(), thread: None };
    refused(as_lela(&mut core, side));
    let several =
        Command::SendAttempts { channel: launch, text: "try".into(), attachments: vec![], agents: vec![rusa, ada] };
    refused(as_lela(&mut core, several));
    refused(as_lela(&mut core, Command::RestartAgent { agent: rusa, channel: chat, thread: None }));
    let spec = WorkflowSpec {
        name: "Check".into(),
        channel: launch,
        trigger: None,
        steps: vec![Step::ask(ada, "Look."), Step::ask(rusa, "Look again.")],
        enabled: true,
        start_at: None,
    };
    let Outcome::WorkflowCreated(workflow) = core.execute(Command::CreateWorkflow { spec }).unwrap() else {
        panic!("workflow")
    };
    refused(as_lela(&mut core, Command::RunWorkflow { workflow, from_step: None }));

    // What an owner put in Rusa's queue, a member can't move ahead or steer in.
    core.execute_as(mirian.clone(), Command::send(chat, "one [slow]")).unwrap();
    core.execute_as(mirian.clone(), Command::send(chat, "two")).unwrap();
    let two = core.waiting(rusa, chat).into_iter().find(|w| w.preview == "two").map(|w| w.id).unwrap();
    refused(as_lela(&mut core, Command::RunQueuedNow { channel: chat, item: two, thread: None }));
    refused(as_lela(&mut core, Command::SteerQueued { channel: chat, item: two, thread: None }));
    settle(&mut core);

    // Owners may, and anyone may ask Ada.
    core.execute_as(mirian.clone(), Command::RunWorkflow { workflow, from_step: None }).unwrap();
    settle(&mut core);
    as_lela(&mut core, Command::send(launch, "@Ada look")).unwrap();
    as_lela(&mut core, thread(ada)).unwrap();
    settle(&mut core);
    assert!(last_reply(&core, launch, ada).contains("look"));
    assert!(last_reply(&core, chat, rusa).contains("two"), "the owner's messages ran");
}

#[test]
fn on_this_computer_everyone_is_an_owner() {
    let Team { mut core, rusa, .. } = team(core());
    let chat = dm(&core, rusa);
    send(&mut core, chat, "hello");
    settle(&mut core);
    assert_eq!(last_reply(&core, chat, rusa), "You said: hello");
}

#[test]
fn a_handoff_still_reaches_an_agent_only_owners_may_ask() {
    let mut core = core();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    let Team { mut core, rusa, ada, launch, lela, .. } = team(core);
    let call = json!({ "to": "Rusa", "task": "Review the notes" });
    core.execute_as(lela, Command::send(launch, format!("@Ada fix it, then hand over\nmcp handoff {call}"))).unwrap();
    settle(&mut core);
    assert!(last_reply(&core, launch, ada).contains("Tool said: Handed to Rusa."));
    assert!(last_reply(&core, launch, rusa).contains("Ada handed you a task:\nReview the notes"));
}

#[test]
fn members_cant_answer_for_an_agent_only_owners_may_ask_but_see_its_cards() {
    let mut core = core();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    let Team { mut core, rusa, lela, mirian, .. } = team(core);
    let chat = dm(&core, rusa);

    // Its permission question.
    core.execute_as(mirian.clone(), Command::send(chat, "permission please")).unwrap();
    wait_until(&mut core, |c| !c.permissions(chat).is_empty());
    let allow = core.permissions(chat)[0].1.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
    let answer = Command::AnswerPermission { channel: chat, agent: rusa, option_id: allow, thread: None };
    refused(core.execute_as(lela.clone(), answer));
    assert_eq!(core.permissions(chat).len(), 1, "the card stays for an owner");
    let site =
        Command::AllowSite { channel: chat, agent: rusa, site: "example.com".into(), allow: true, always: false };
    refused(core.execute_as(lela.clone(), site));
    core.execute(Command::Cancel { channel: chat }).unwrap();
    settle(&mut core);

    // Its question to a person.
    let ask = r#"mcp ask_person {"question": "Ship on Friday?", "options": ["Yes", "No"]}"#;
    core.execute_as(mirian.clone(), Command::send(chat, ask)).unwrap();
    settle(&mut core);
    let question = core.messages(chat).iter().find(|m| matches!(m.body, MessageBody::Question { .. })).unwrap().id;
    let answer = Command::AnswerQuestion { channel: chat, message: question, answer: "Yes".into() };
    refused(core.execute_as(lela.clone(), answer));

    // Its plan.
    let plan = Command::Send {
        channel: chat,
        text: "fix it".into(),
        attachments: Vec::new(),
        reply_to: None,
        model: None,
        plan: true,
        thread: None,
    };
    core.execute_as(mirian.clone(), plan).unwrap();
    settle(&mut core);
    let card = core.messages(chat).iter().rev().find(|m| matches!(m.body, MessageBody::Plan { .. })).unwrap().id;
    let approve = Command::AnswerPlan { channel: chat, message: card, answer: rtveli_core::PlanAnswer::Approve };
    refused(core.execute_as(lela.clone(), approve.clone()));

    // Its branch.
    let review = Command::ReviewBranch { agent: rusa, approve: true, note: "Looks good.".into() };
    refused(core.execute_as(lela, review));

    // An owner answers.
    core.execute_as(mirian, approve).unwrap();
    settle(&mut core);
}

#[test]
fn an_older_clients_update_keeps_the_access_and_askers_it_doesnt_know() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let set = AgentSpec { access: Access::FullAccess, asked_by: AskedBy::Owners, ..spec("Rusa", dir.path()) };
    let rusa = create(&mut core, set);
    let spec = AgentSpec { instructions: "You fix failing tests.".into(), ..core.agent(rusa).unwrap().spec.clone() };
    let mut json = serde_json::to_value(Command::UpdateAgent { agent: rusa, spec }).unwrap();
    let fields = json["spec"].as_object_mut().unwrap();
    fields.remove("access");
    fields.remove("asked_by");
    let command = core.command_from_json(json).unwrap();
    core.execute(command).unwrap();
    let kept = core.agent(rusa).unwrap().spec.clone();
    assert_eq!(kept.instructions, "You fix failing tests.");
    assert_eq!((kept.access, kept.asked_by), (Access::FullAccess, AskedBy::Owners));

    // Said, they change.
    let said = json!({ "command": "update_agent", "agent": rusa, "spec": AgentSpec { access: Access::AskFirst, asked_by: AskedBy::Everyone, ..kept } });
    let command = core.command_from_json(said).unwrap();
    core.execute(command).unwrap();
    let changed = core.agent(rusa).unwrap().spec.clone();
    assert_eq!((changed.access, changed.asked_by), (Access::AskFirst, AskedBy::Everyone));
    let error = core.command_from_json(json!({ "command": "no_such_thing" })).unwrap_err();
    assert!(error.to_string().starts_with("Rtveli couldn't read that command:"), "{error}");
}

#[test]
fn lowering_access_reaches_a_running_turn_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let rusa = create(&mut core, AgentSpec { access: Access::WorkspaceOnly, ..spec("Rusa", dir.path()) });
    let chat = dm(&core, rusa);
    let (outside, mine) = (dir.path().join("elsewhere.txt"), dir.path().join("Rusa/notes.txt"));
    send(&mut core, chat, &format!("ask-change {}\nask-change {}", outside.display(), mine.display()));
    wait_until(&mut core, |c| !c.permissions(chat).is_empty());

    // Mid-turn, it goes back to asking first: its own file asks now, and its mode is the one
    // that asks before the turn ends.
    let spec = AgentSpec { access: Access::AskFirst, ..core.agent(rusa).unwrap().spec.clone() };
    core.execute(Command::UpdateAgent { agent: rusa, spec }).unwrap();
    let allow = |core: &mut Core| {
        let option = core.permissions(chat)[0].1.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
        core.execute(Command::AnswerPermission { channel: chat, agent: rusa, option_id: option, thread: None })
            .unwrap();
    };
    allow(&mut core);
    wait_until(&mut core, |c| c.permissions(chat).first().is_some_and(|(_, r)| r.title.ends_with("Rusa/notes.txt")));
    allow(&mut core);
    settle(&mut core);
    let said = last_reply(&core, chat, rusa);
    assert!(said.ends_with(&format!("Changed {}.", mine.display())), "no mode that doesn't ask: {said}");
}

#[test]
fn a_new_refusing_rule_takes_a_running_sessions_freedom() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let rusa = create(&mut core, AgentSpec { access: Access::FullAccess, ..spec("Rusa", dir.path()) });
    let chat = dm(&core, rusa);
    send(&mut core, chat, "first [slow]");
    assert!(core.status(rusa, chat).is_busy());
    core.execute(Command::AddPermissionRule { agent: None, pattern: "Run `*".into(), allow: false }).unwrap();
    send(&mut core, chat, "permission please");
    settle(&mut core);
    // Out of bypass, so the agent asks and the rule says no.
    let said = last_reply(&core, chat, rusa);
    assert!(said.ends_with("You said: permission please Skipped it."), "{said}");
}

#[test]
fn a_plan_card_offers_a_member_or_owner_no_more_than_the_agents_access() {
    use rtveli_core::model::{PermissionKind, PermissionOption, PermissionRequest, RequestId};
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let rusa = create(&mut core, spec("Rusa", dir.path()));
    let chat = dm(&core, rusa);
    let option = |id: &str| PermissionOption { id: id.into(), name: id.into(), kind: PermissionKind::AllowOnce };
    let card = PermissionRequest {
        request_id: RequestId(json!("exit")),
        title: "Ready to code?".into(),
        options: vec![option("exit-plan-bypass"), option("exit-plan-auto"), option("exit-plan-default")],
        mcp_server: None,
        tool_kind: Some("switch_mode".into()),
        paths: Vec::new(),
    };
    core.apply_event(rusa, chat, rtveli_agents::SessionEvent::PermissionRequest(card)).unwrap();
    let offered: Vec<String> = core.permissions(chat)[0].1.options.iter().map(|o| o.id.clone()).collect();
    assert_eq!(offered, ["exit-plan-default"]);
}

#[test]
fn clients_learn_which_providers_edit_in_the_folder_unasked_anyway() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let codex = AgentSpec { provider: Provider::Codex { model: None }, ..spec("Kodo", dir.path()) };
    let kodo = create(&mut core, codex);
    let rusa = create(&mut core, spec("Rusa", dir.path()));
    let snapshot = core.snapshot();
    let flag = |id| snapshot.agents.iter().find(|a| a.agent.id == id).unwrap().edits_without_asking_in_folder;
    assert!(flag(kodo), "Codex runs sandboxed in its folder without asking");
    assert!(!flag(rusa));
}
