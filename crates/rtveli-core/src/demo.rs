//! The demo workspace (`rtveli --demo`, `rtveli-server --demo`): its own data folder, seeded with
//! a crew of scripted agents, channels with history already in them, threads, a workflow of each
//! kind of step, tasks, memories and a skill, so everything can be looked at and tried without
//! spending a plan. The agents are the program itself, run with [`AGENT_FLAG`].
//!
//! The demo's agents folder notes which [`VERSION`] of the demo seeded it. An older one, or none
//! (any demo from before versions were noted), is cleared and seeded again, so the demo always
//! shows the current crew; the same version is left as it is, with whatever was done in it since.

mod history;

use std::path::Path;

use rtveli_model::{
    AgentId, AgentSpec, Author, ChannelId, ChannelKind, ChannelSpec, Look, Next, PersonId, Provider, Schedule, Shape,
    SkillSpec, Step, StepId, StepKind, Swatch, TaskSpec, TaskStatus, Trigger, WaitFor, Weekday, WorkflowId,
    WorkflowSpec,
};

use crate::{Command, Core, CoreError, Outcome};

/// The argument that runs this binary as a scripted demo agent.
pub const AGENT_FLAG: &str = "--demo-agent";

/// Which demo this is. Raise it whenever what [`seed`] puts in changes, so demo folders seeded by
/// an earlier one are cleared and seeded again.
pub const VERSION: u32 = 2;

/// The file in the demo's agents folder holding the [`VERSION`] that seeded it.
const VERSION_FILE: &str = ".demo-version";

/// Seed the demo workspace in `folder` (where its agents work) with this version of the demo,
/// when an older one seeded it, or none did. What's there is cleared first: the demo has a data
/// folder of its own. A workspace this version seeded keeps what was done in it, unless no agent
/// is left; one a newer version seeded is left alone, so two builds sharing the folder don't wipe
/// each other.
///
/// `owner` is the person whose messages the history holds: a server's owner. Without one they're
/// the person at this computer's.
pub fn seed(core: &mut Core, program: &Path, folder: &Path, owner: Option<PersonId>) -> Result<(), CoreError> {
    let marker = folder.join(VERSION_FILE);
    let seeded = std::fs::read_to_string(&marker).ok().and_then(|v| v.trim().parse::<u32>().ok());
    match seeded {
        Some(newer) if newer > VERSION => {
            tracing::info!(newer, version = VERSION, "a newer demo seeded this workspace: leaving it as it is");
            return Ok(());
        }
        Some(VERSION) if !core.agents().is_empty() => return Ok(()),
        _ => {}
    }
    tracing::info!(?seeded, version = VERSION, "seeding the demo workspace");
    let you = match owner {
        Some(id) => core.people()?.into_iter().find(|p| p.id == id).map(|p| Author::Person(p.as_ref())),
        None => None,
    };
    clear(core)?;
    fill(core, program, folder, you.unwrap_or(Author::User))?;
    // The demo works without it; only its next start seeds it again.
    if let Err(e) = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&marker, VERSION.to_string())) {
        tracing::warn!(marker = %marker.display(), "could not note the demo's version: {e}");
    }
    Ok(())
}

/// The skills every workspace starts with: a cleared demo keeps them, as a new workspace has them.
const STARTER_SKILLS: [&str; 3] = ["explain", "fix-tests", "review"];

/// Delete everything commands can delete: tasks, webhooks, workflows, group channels, agents
/// (their direct messages and threads go with them), memories, skills but the starters, and
/// permission rules. People stay, so a server's owner keeps their link, and so do worktrees on
/// disk: a demo agent switched to a real provider may have left work in one.
fn clear(core: &mut Core) -> Result<(), CoreError> {
    let tasks: Vec<_> = core.tasks().iter().map(|t| t.id).collect();
    for task in tasks {
        core.execute(Command::DeleteTask { task })?;
    }
    let hooks: Vec<_> = core.hooks().iter().map(|h| h.id).collect();
    for hook in hooks {
        core.execute(Command::DeleteHook { hook })?;
    }
    let workflows: Vec<_> = core.workflows().iter().map(|w| w.id).collect();
    for workflow in workflows {
        core.execute(Command::DeleteWorkflow { workflow })?;
    }
    let channels: Vec<_> = core.channels().iter().filter(|c| c.kind == ChannelKind::Group).map(|c| c.id).collect();
    for channel in channels {
        core.delete_channel_keeping_worktrees(channel)?;
    }
    let agents: Vec<_> = core.agents().iter().map(|a| a.id).collect();
    for agent in agents {
        core.delete_agent_keeping_worktrees(agent)?;
    }
    let memories: Vec<_> = core.memories().iter().map(|m| m.id).collect();
    for memory in memories {
        core.execute(Command::Forget { memory })?;
    }
    let skills: Vec<_> =
        core.skills().iter().filter(|s| !STARTER_SKILLS.contains(&s.spec.name.as_str())).map(|s| s.id).collect();
    for skill in skills {
        core.execute(Command::DeleteSkill { skill })?;
    }
    let rules: Vec<_> = core.rules().iter().map(|r| r.id).collect();
    for rule in rules {
        core.execute(Command::RemovePermissionRule { rule })?;
    }
    Ok(())
}

/// The crew, by name.
#[derive(Clone, Copy)]
pub(crate) struct Crew {
    pub nino: AgentId,
    pub giorgi: AgentId,
    pub tamar: AgentId,
    pub levan: AgentId,
    pub mariam: AgentId,
    pub sopo: AgentId,
}

/// The group channels, by name.
#[derive(Clone, Copy)]
pub(crate) struct Rooms {
    pub start: ChannelId,
    pub booking: ChannelId,
    pub analytics: ChannelId,
    pub docs: ChannelId,
    pub ops: ChannelId,
}

fn fill(core: &mut Core, program: &Path, folder: &Path, you: Author) -> Result<(), CoreError> {
    let provider = Provider::Custom { command: format!("\"{}\" {AGENT_FLAG}", program.display()) };
    let crew = hire(core, &provider, folder)?;
    let rooms = open_rooms(core, &crew)?;
    let release = workflows(core, &crew, &rooms)?;
    history::write(core, &crew, &rooms, release, folder, you)?;
    board(core, &crew, &rooms)?;
    read_up(core, &rooms)
}

fn hire(core: &mut Core, provider: &Provider, folder: &Path) -> Result<Crew, CoreError> {
    let mut agent = |name: &str, instructions: &str, shape, color, plan_first| -> Result<AgentId, CoreError> {
        let spec = AgentSpec {
            name: name.into(),
            instructions: instructions.into(),
            provider: provider.clone(),
            folder: folder.join(name),
            fallback: None,
            effort: None,
            look: Some(Look { shape, color }),
            isolated: false,
            mcp_servers: Vec::new(),
            needs_review: false,
            plan_first,
            browser: false,
            browse: false,
            threads_at_once: AgentSpec::THREADS_AT_ONCE,
            compact_at: Some(AgentSpec::COMPACT_AT),
            access: rtveli_model::Access::AskFirst,
            asked_by: rtveli_model::AskedBy::Everyone,
        };
        match core.execute(Command::CreateAgent { spec })? {
            Outcome::AgentCreated(id) => Ok(id),
            _ => unreachable!("creating an agent creates an agent"),
        }
    };
    Ok(Crew {
        nino: agent(
            "Nino",
            "You lead the tech work: lay out the steps before anyone writes code.",
            Shape::Hexagon,
            Swatch::Indigo,
            true,
        )?,
        giorgi: agent(
            "Giorgi",
            "You fix bugs and keep the tests green.\nExplain the cause before changing code.",
            Shape::Triangle,
            Swatch::Sky,
            false,
        )?,
        tamar: agent(
            "Tamar",
            "You review changes before they ship.\nBe specific: say what to change and why.",
            Shape::Square,
            Swatch::Orange,
            false,
        )?,
        levan: agent(
            "Levan",
            "You work with the numbers: bookings, forecasts, formulas and charts.",
            Shape::Diamond,
            Swatch::Teal,
            false,
        )?,
        mariam: agent(
            "Mariam",
            "You write the guides and the release notes.\nKeep them short.",
            Shape::Flower,
            Swatch::Magenta,
            false,
        )?,
        sopo: agent(
            "Sopo",
            "You deploy and watch production.\nAsk before anything risky.",
            Shape::Shield,
            Swatch::Wine,
            false,
        )?,
    })
}

fn open_rooms(core: &mut Core, crew: &Crew) -> Result<Rooms, CoreError> {
    let Crew { nino, giorgi, tamar, levan, mariam, sopo } = *crew;
    let mut channel = |name: &str, topic: &str, members: Vec<AgentId>| -> Result<ChannelId, CoreError> {
        let spec = ChannelSpec { name: name.into(), topic: topic.into(), members, lead: None };
        match core.execute(Command::CreateChannel { spec })? {
            Outcome::ChannelCreated(id) => Ok(id),
            _ => unreachable!("creating a channel creates a channel"),
        }
    };
    Ok(Rooms {
        start: channel(
            "start-here",
            "What's in the demo, and what to try. Try: @Giorgi what can you do?",
            vec![nino, giorgi, tamar, levan, mariam, sopo],
        )?,
        booking: channel(
            "booking-app",
            "The tasting-booking app. Try: @Giorgi fix the failing booking test, then get Tamar to review",
            vec![nino, giorgi, tamar, sopo],
        )?,
        analytics: channel(
            "analytics",
            "Bookings, forecasts and charts. Try: @Levan forecast next week's bookings",
            vec![levan, nino],
        )?,
        docs: channel("docs", "Guides and the weekly notes. Try: @Mariam ask me a question", vec![mariam, giorgi])?,
        // Levan and Mariam are here for the Morning check's lines.
        ops: channel(
            "ops",
            "Releases and production. Try: run the Release workflow, then approve it",
            vec![sopo, giorgi, tamar, levan, mariam],
        )?,
    })
}

/// Steps with ids 1, 2, 3… in this order, each going on to the next unless it says otherwise.
fn steps(kinds: Vec<(StepKind, Next)>) -> Vec<Step> {
    kinds.into_iter().zip(1..).map(|((kind, next), id)| Step { id: StepId(id), at: None, kind, next }).collect()
}

fn ask(agent: AgentId, text: &str) -> StepKind {
    StepKind::Ask { agent, text: text.into(), on_fail: None }
}

fn approve(text: &str, on_reject: Option<u32>) -> StepKind {
    StepKind::Approve { text: text.into(), on_reject: on_reject.map(StepId) }
}

fn post(text: &str) -> StepKind {
    StepKind::Post { text: text.into() }
}

/// One workflow for each kind of step. Returns the Release workflow, whose past run the history
/// shows.
fn workflows(core: &mut Core, crew: &Crew, rooms: &Rooms) -> Result<WorkflowId, CoreError> {
    let then = Next::Following;
    let mut create = |name: &str, channel, trigger, kinds| -> Result<WorkflowId, CoreError> {
        let spec =
            WorkflowSpec { name: name.into(), channel, trigger, steps: steps(kinds), enabled: true, start_at: None };
        match core.execute(Command::CreateWorkflow { spec })? {
            Outcome::WorkflowCreated(id) => Ok(id),
            _ => unreachable!("creating a workflow creates a workflow"),
        }
    };
    // Rejected, it goes back to the fix, with the note saying what to change.
    let release = create(
        "Release",
        rooms.ops,
        None,
        vec![
            (ask(crew.giorgi, "Fix anything failing before the release."), then),
            (ask(crew.tamar, "Review today's changes."), then),
            (approve("Ship v3.2.0 to production?", Some(1)), then),
            (ask(crew.sopo, "Deploy v3.2.0."), then),
        ],
    )?;
    let monday = Schedule { days: vec![Weekday::Monday], hour: 9, minute: 0 };
    create(
        "Weekly notes",
        rooms.docs,
        Some(Trigger::Schedule(monday)),
        vec![
            (ask(crew.mariam, "Write this week's notes in `notes.md`, from the git log."), then),
            (approve("Read `notes.md`. Publish the notes?", None), then),
            (ask(crew.mariam, "Publish the notes."), then),
        ],
    )?;
    let weekdays = vec![Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday, Weekday::Thursday, Weekday::Friday];
    create(
        "Morning check",
        rooms.ops,
        Some(Trigger::Schedule(Schedule { days: weekdays, hour: 8, minute: 30 })),
        vec![
            (StepKind::Split { also: vec![StepId(3), StepId(4)] }, then),
            (ask(crew.giorgi, "Run the tests and say whether anything fails."), Next::Step(StepId(5))),
            (ask(crew.levan, "Put yesterday's bookings per cellar in a table."), Next::Step(StepId(5))),
            (ask(crew.mariam, "Make sure every link in the guides still opens."), then),
            (StepKind::Join {}, then),
            (post("Morning check done."), then),
        ],
    )?;
    create(
        "Hotfix",
        rooms.booking,
        None,
        vec![
            (ask(crew.giorgi, "Fix the booking bug from this morning's report."), then),
            (
                StepKind::Decide {
                    agent: crew.tamar,
                    question: "Is this safe to ship today?".into(),
                    on_no: Some(StepId(4)),
                },
                then,
            ),
            (ask(crew.sopo, "Deploy the hotfix as v3.2.1."), Next::End),
            (post("Holding the hotfix until Monday."), then),
        ],
    )?;
    create(
        "Monthly report",
        rooms.analytics,
        None,
        vec![
            (ask(crew.levan, "Write the month's numbers with formulas and a chart."), then),
            (StepKind::Wait { wait: WaitFor::Minutes { minutes: 1 } }, then),
            (approve("Publish the monthly report?", None), then),
            (post("Monthly report published."), then),
        ],
    )?;
    Ok(release)
}

/// Tasks in every column of the board, two memories and a skill.
fn board(core: &mut Core, crew: &Crew, rooms: &Rooms) -> Result<(), CoreError> {
    let tasks = [
        (
            "Take deposits for group tastings",
            "Groups of eight or more pay a deposit, refunded if the cellar cancels.",
            crew.nino,
            rooms.booking,
            TaskStatus::Todo,
        ),
        (
            "Translate the booking guide into Georgian",
            "Start with the states and the cancelling rules.",
            crew.mariam,
            rooms.docs,
            TaskStatus::Doing,
        ),
        (
            "Pin the clock in the booking tests",
            "So `last_slot` stops failing now and then.",
            crew.giorgi,
            rooms.booking,
            TaskStatus::Review,
        ),
        ("Ship v3.2.0", "", crew.sopo, rooms.ops, TaskStatus::Done),
    ];
    for (title, notes, assignee, channel, status) in tasks {
        let spec = TaskSpec {
            title: title.into(),
            notes: notes.into(),
            assignee: Some(assignee),
            channel: Some(channel),
            source: None,
        };
        let Outcome::TaskCreated(task) = core.execute(Command::CreateTask { spec })? else {
            unreachable!("creating a task creates a task")
        };
        if status != TaskStatus::Todo {
            core.execute(Command::MoveTask { task, status })?;
        }
    }
    core.execute(Command::Remember {
        agent: None,
        text: "The cellars are Tsinandali, Kvareli and Sighnaghi. Tastings run from 12:00 to 22:00.".into(),
    })?;
    core.execute(Command::Remember {
        agent: Some(crew.mariam),
        text: "Release notes: at most five lines, newest change first.".into(),
    })?;
    core.execute(Command::CreateSkill {
        spec: SkillSpec {
            name: "release-notes".into(),
            description: "Write release notes from the git log".into(),
            text: "Read the git log since the last tag. Write at most five lines, newest change first, each saying \
                   what changed for guests or staff. Link the guide when something works differently."
                .into(),
        },
    })?;
    Ok(())
}

/// Everything is read but #start-here, which is pinned: for the person at this computer, and for
/// anyone already on a server. (Someone invited later starts with everything read.)
fn read_up(core: &mut Core, rooms: &Rooms) -> Result<(), CoreError> {
    let mut commands = vec![Command::PinChat { channel: rooms.start, pinned: true }];
    for channel in core.channels().iter().filter(|c| c.id != rooms.start) {
        if let Some(last) = core.messages(channel.id).last() {
            commands.push(Command::MarkRead { channel: channel.id, message: last.id, thread: None });
        }
    }
    for thread in core.all_threads().filter(|t| t.channel != rooms.start) {
        if let Some(last) = core.thread_messages(thread.id).last() {
            commands.push(Command::MarkRead { channel: thread.channel, message: last.id, thread: Some(thread.id) });
        }
    }
    let people: Vec<Author> = core.people()?.iter().map(|p| Author::Person(p.as_ref())).collect();
    for command in &commands {
        core.execute(command.clone())?;
        for person in &people {
            core.execute_as(person.clone(), command.clone())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rtveli_model::{MessageBody, RunStatus, StepKind, ThreadState};

    use super::*;

    const PROGRAM: &str = "/Applications/Rtveli";

    fn seeded(dir: &Path) -> Core {
        let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
        seed(&mut core, Path::new(PROGRAM), dir, None).unwrap();
        core
    }

    fn names(core: &Core) -> Vec<String> {
        core.agents().iter().map(|a| a.name().to_string()).collect()
    }

    fn channel(core: &Core, name: &str) -> ChannelId {
        core.channels().iter().find(|c| c.name() == name).map(|c| c.id).unwrap()
    }

    /// Every message in every main chat and thread, as stored.
    fn all_messages(core: &Core) -> Vec<rtveli_model::Message> {
        let mut all: Vec<_> = core.channels().iter().flat_map(|c| core.messages(c.id).to_vec()).collect();
        all.extend(core.all_threads().flat_map(|t| core.thread_messages(t.id).to_vec()));
        all
    }

    #[test]
    fn the_demo_crew_and_their_channels_are_seeded_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = seeded(dir.path());
        assert_eq!(names(&core), ["Nino", "Giorgi", "Tamar", "Levan", "Mariam", "Sopo"]);
        let looks: std::collections::HashSet<_> = core.agents().iter().map(|a| a.spec.look).collect();
        assert_eq!(looks.len(), 6, "each looks different");
        assert!(core.agents()[0].spec.plan_first, "Nino plans first");
        assert_eq!(
            core.agents()[0].spec.provider,
            Provider::Custom { command: "\"/Applications/Rtveli\" --demo-agent".into() }
        );
        let groups: Vec<&str> =
            core.channels().iter().filter(|c| c.kind == ChannelKind::Group).map(|c| c.name()).collect();
        assert_eq!(groups, ["analytics", "booking-app", "docs", "ops", "start-here"]);
        for name in groups {
            assert!(!core.messages(channel(&core, name)).is_empty(), "#{name} has history");
            let topic = &core.channel(channel(&core, name)).unwrap().spec.topic;
            assert!(topic.contains("Try: "), "#{name}: {topic}");
        }
        let flows: Vec<&str> = core.workflows().iter().map(|w| w.name()).collect();
        assert_eq!(flows, ["Release", "Weekly notes", "Morning check", "Hotfix", "Monthly report"]);
        let statuses: Vec<TaskStatus> = core.tasks().iter().map(|t| t.status).collect();
        assert_eq!(statuses, TaskStatus::ALL);
        let skills: Vec<&str> = core.skills().iter().map(|s| s.spec.name.as_str()).collect();
        assert_eq!(skills, ["explain", "fix-tests", "release-notes", "review"]);
        assert_eq!(core.memories().len(), 2);

        let count = all_messages(&core).len();
        seed(&mut core, Path::new(PROGRAM), dir.path(), None).unwrap();
        assert_eq!((core.agents().len(), all_messages(&core).len()), (6, count), "a second start adds nothing");
    }

    #[test]
    fn every_kind_of_step_has_a_workflow() {
        let dir = tempfile::tempdir().unwrap();
        let core = seeded(dir.path());
        let kinds: std::collections::BTreeSet<&str> = core
            .workflows()
            .iter()
            .flat_map(|w| &w.spec.steps)
            .map(|s| match s.kind {
                StepKind::Ask { .. } => "ask",
                StepKind::Approve { .. } => "approve",
                StepKind::Decide { .. } => "decide",
                StepKind::Wait { .. } => "wait",
                StepKind::Post { .. } => "post",
                StepKind::Split { .. } => "split",
                StepKind::Join {} => "join",
            })
            .collect();
        assert_eq!(kinds.len(), 7, "{kinds:?}");
    }

    #[test]
    fn the_history_shows_threads_a_past_run_and_one_unread_channel() {
        let dir = tempfile::tempdir().unwrap();
        let core = seeded(dir.path());
        let states: Vec<(String, ThreadState)> =
            core.all_threads().map(|t| (t.title.clone(), core.thread_state(t.id))).collect();
        assert_eq!(
            states,
            [
                ("The last-slot test fails now and then".to_string(), ThreadState::Done),
                ("A buffer before closing time?".to_string(), ThreadState::Asking),
                ("Forecast for next week".to_string(), ThreadState::Done),
            ]
        );
        let reports = all_messages(&core).iter().filter(|m| matches!(m.body, MessageBody::ThreadReport { .. })).count();
        assert_eq!(reports, 2, "the settled threads reported");
        let release = core.workflows()[0].id;
        assert_eq!(core.last_run(release).map(|r| r.status), Some(RunStatus::Done));
        // History goes back two days, in order, and none of it is in the future.
        let now = rtveli_model::Timestamp::now();
        for c in core.channels() {
            let times: Vec<_> = core.messages(c.id).iter().map(|m| m.at).collect();
            assert!(times.windows(2).all(|w| w[0] <= w[1]) && times.iter().all(|&t| t <= now), "#{}", c.name());
        }
        let oldest = all_messages(&core).iter().map(|m| m.at).min().unwrap();
        // Two days ago at 10:00: at least 38 hours back, whenever today it is.
        assert!(now.0 - oldest.0 >= 38 * 60 * 60_000, "two days back");
        let unread: Vec<&str> =
            core.channels().iter().filter(|c| core.unread_for(None, c.id) > 0).map(|c| c.name()).collect();
        assert_eq!(unread, ["start-here"]);
        assert_eq!(core.pinned_for(None), [channel(&core, "start-here")]);
    }

    #[test]
    fn past_days_are_in_working_hours_and_today_is_minutes_ago() {
        let dir = tempfile::tempdir().unwrap();
        let core = seeded(dir.path());
        let now = rtveli_model::Timestamp::now();
        let tz = core.time_zone().clone();
        let local = |at: rtveli_model::Timestamp| {
            jiff::Timestamp::from_millisecond(at.0).unwrap().to_zoned_datetime(tz.clone())
        };
        for m in all_messages(&core) {
            let when = local(m.at);
            assert!(m.at <= now, "never in the future: {when}");
            // Today's are within the hour (just after midnight, that's yesterday's date).
            if now.0 - m.at.0 > 60 * 60_000 {
                assert!((10..12).contains(&when.hour()), "{when}");
            }
        }
    }

    #[test]
    fn people_s_messages_are_the_owner_s_the_caller_names() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
        let (mirian, _) = core.invite("Mirian", rtveli_model::Role::Owner).unwrap();
        core.invite("Lela", rtveli_model::Role::Member).unwrap();
        seed(&mut core, Path::new(PROGRAM), dir.path(), Some(mirian.id)).unwrap();
        let people: std::collections::BTreeSet<String> =
            all_messages(&core).iter().filter_map(|m| m.author.person_name().map(String::from)).collect();
        assert_eq!(people.into_iter().collect::<Vec<_>>(), ["Mirian"]);
        let answered = all_messages(&core).into_iter().find_map(|m| match m.body {
            MessageBody::Question { answer: Some(answer), .. } => Some(answer.by),
            _ => None,
        });
        assert_eq!(answered.as_deref(), Some("Mirian"));
        // At this computer they're the person's own, even with an owner about (a paired phone is
        // one): nothing is guessed.
        let dir = tempfile::tempdir().unwrap();
        let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
        core.invite("Mirian's iPhone", rtveli_model::Role::Owner).unwrap();
        seed(&mut core, Path::new(PROGRAM), dir.path(), None).unwrap();
        assert!(all_messages(&core).iter().all(|m| m.author.person_name().is_none_or(|n| n == "You")));
        assert!(all_messages(&core).iter().any(|m| m.author == Author::User));
    }

    #[test]
    fn a_newer_demo_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
        core.execute(Command::CreateAgent { spec: old_spec("Ketevan") }).unwrap();
        std::fs::write(dir.path().join(VERSION_FILE), (VERSION + 1).to_string()).unwrap();
        seed(&mut core, Path::new(PROGRAM), dir.path(), None).unwrap();
        assert_eq!(names(&core), ["Ketevan"]);
        let noted = std::fs::read_to_string(dir.path().join(VERSION_FILE)).unwrap();
        assert_eq!(noted, (VERSION + 1).to_string(), "the newer version's note stays");
        // Anything that isn't a version reads as no version: seeded again.
        std::fs::write(dir.path().join(VERSION_FILE), "two").unwrap();
        seed(&mut core, Path::new(PROGRAM), dir.path(), None).unwrap();
        assert_eq!(names(&core).len(), 6);
    }

    #[test]
    fn the_demo_seeds_where_its_version_cant_be_noted() {
        let dir = tempfile::tempdir().unwrap();
        // A folder where the note should be: it can't be read or written.
        std::fs::create_dir_all(dir.path().join(VERSION_FILE)).unwrap();
        let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
        seed(&mut core, Path::new(PROGRAM), dir.path(), None).unwrap();
        assert_eq!(names(&core).len(), 6);
    }

    fn old_spec(name: &str) -> AgentSpec {
        AgentSpec {
            name: name.into(),
            instructions: String::new(),
            provider: Provider::Custom { command: format!("\"/old/rtveli\" {AGENT_FLAG}") },
            folder: std::env::temp_dir().join(name),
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
            access: rtveli_model::Access::AskFirst,
            asked_by: rtveli_model::AskedBy::Everyone,
        }
    }

    #[test]
    fn an_earlier_demo_is_cleared_and_the_new_one_seeded() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
        let mut old = Vec::new();
        for name in ["Rusa", "Dato", "Eka", "Sandro"] {
            let Outcome::AgentCreated(id) = core.execute(Command::CreateAgent { spec: old_spec(name) }).unwrap() else {
                panic!()
            };
            old.push(id);
        }
        let spec = ChannelSpec { name: "harvest".into(), topic: String::new(), members: old.clone(), lead: None };
        core.execute(Command::CreateChannel { spec }).unwrap();
        let task = TaskSpec { title: "Old".into(), notes: String::new(), assignee: None, channel: None, source: None };
        core.execute(Command::CreateTask { spec: task }).unwrap();
        core.execute(Command::Remember { agent: None, text: "From the old demo.".into() }).unwrap();

        seed(&mut core, Path::new(PROGRAM), dir.path(), None).unwrap();
        assert_eq!(names(&core), ["Nino", "Giorgi", "Tamar", "Levan", "Mariam", "Sopo"]);
        assert!(core.channels().iter().all(|c| c.name() != "harvest"));
        assert!(core.tasks().iter().all(|t| t.spec.title != "Old"));
        assert!(core.memories().iter().all(|m| m.text != "From the old demo."));
        let noted = std::fs::read_to_string(dir.path().join(VERSION_FILE)).unwrap();
        assert_eq!(noted, VERSION.to_string());

        // An older version's crew is replaced too, even when it has the same names.
        std::fs::write(dir.path().join(VERSION_FILE), "1").unwrap();
        let memory = core.memories()[0].id;
        core.execute(Command::Forget { memory }).unwrap();
        seed(&mut core, Path::new(PROGRAM), dir.path(), None).unwrap();
        assert_eq!(names(&core).len(), 6);
        assert_eq!(core.memories().len(), 2, "seeded again");
        assert_eq!(core.channels().iter().filter(|c| c.kind == ChannelKind::Group).count(), 5);
    }

    #[test]
    fn a_demo_of_this_version_keeps_what_was_done_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = seeded(dir.path());
        core.execute(Command::CreateAgent { spec: old_spec("Ketevan") }).unwrap();
        seed(&mut core, Path::new(PROGRAM), dir.path(), None).unwrap();
        assert_eq!(names(&core).last().map(String::as_str), Some("Ketevan"));
    }

    #[test]
    fn the_demo_opens_again_as_it_was_left() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("rtveli.db");
        let agents = dir.path().join("agents");
        let before = {
            let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
            seed(&mut core, Path::new(PROGRAM), &agents, None).unwrap();
            all_messages(&core)
        };
        let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
        seed(&mut core, Path::new(PROGRAM), &agents, None).unwrap();
        core.poll();
        assert!(!core.any_busy(), "nothing starts");
        assert_eq!(all_messages(&core), before, "no thread was cut short, nothing was added");
        let open = core.all_threads().find(|t| t.title.ends_with('?')).map(|t| t.id).unwrap();
        assert_eq!(core.thread_state(open), ThreadState::Asking);
        let release = core.workflows()[0].id;
        assert_eq!(core.last_run(release).map(|r| (r.status, r.path.len())), Some((RunStatus::Done, 7)));
    }

    /// The demo crew for real: scripted agent processes, the team tools, a handoff, and the
    /// Release workflow through its approval and a deploy that asks first.
    #[test]
    fn the_demo_crew_hands_off_and_releases() {
        use std::time::{Duration, Instant};

        use rtveli_agents::test_support::{demo_agent, rtveli_mcp};
        use rtveli_model::Run;

        fn settle(core: &mut Core, until: impl Fn(&Core) -> bool) {
            let start = Instant::now();
            while !until(core) {
                if start.elapsed() > Duration::from_secs(20) {
                    let all: Vec<String> = core
                        .channels()
                        .iter()
                        .flat_map(|ch| {
                            core.messages(ch.id)
                                .iter()
                                .map(move |m| format!("#{} {:?} {:?}", ch.name(), m.author, m.body))
                        })
                        .collect();
                    panic!("timed out:\n{}", all.join("\n"));
                }
                core.poll();
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
        core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
        seed(&mut core, &demo_agent(), dir.path(), None).unwrap();
        let find = |core: &Core, name: &str| core.agents().iter().find(|a| a.name() == name).map(|a| a.id).unwrap();
        let (giorgi, tamar, sopo) = (find(&core, "Giorgi"), find(&core, "Tamar"), find(&core, "Sopo"));
        let (booking, ops) = (channel(&core, "booking-app"), channel(&core, "ops"));
        let seen = |core: &Core, channel| core.messages(channel).len();
        let (booking_before, ops_before) = (seen(&core, booking), seen(&core, ops));
        // What an agent said in a channel since the demo was seeded.
        let said = |c: &Core, channel, from: usize, agent| -> String {
            c.messages(channel)[from..]
                .iter()
                .filter(|m| m.author.agent() == Some(agent))
                .filter_map(|m| if let MessageBody::Agent { text } = &m.body { Some(text.clone()) } else { None })
                .collect()
        };

        let text = "@Giorgi fix the failing booking test, then get Tamar to review";
        core.execute(Command::send(booking, text)).unwrap();
        settle(&mut core, |c| !c.any_busy() && !said(c, booking, booking_before, tamar).is_empty());
        assert!(said(&core, booking, booking_before, giorgi).contains("I've handed the review to Tamar."));
        assert!(said(&core, booking, booking_before, tamar).contains("Approved."));

        let release = core.workflows().iter().find(|w| w.name() == "Release").map(|w| w.id).unwrap();
        core.execute(Command::RunWorkflow { workflow: release, from_step: None }).unwrap();
        settle(&mut core, |c| c.active_run(release).is_some_and(Run::awaits_approval));
        let run = core.active_run(release).map(|r| r.id).unwrap();
        core.execute(Command::AnswerApproval { run, step: None, approve: true, note: None }).unwrap();
        // The deploy asks first; allow it, as the user would.
        settle(&mut core, |c| !c.permissions(ops).is_empty());
        let (agent, request) = core.permissions(ops)[0];
        let allow = request.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
        core.execute(Command::AnswerPermission { channel: ops, agent, option_id: allow, thread: None }).unwrap();
        settle(&mut core, |c| c.active_run(release).is_none());
        assert_eq!(core.last_run(release).map(|r| (r.id, r.status)), Some((run, RunStatus::Done)));
        assert!(said(&core, ops, ops_before, sopo).contains("Deployed **v3.2.0**"));
    }
}
