//! The demo workspace (`rtveli --demo`, `rtveli-server --demo`): its own data folder, seeded with
//! scripted agents, channels and workflows, so everything can be tried without spending a plan.
//! The agents are the program itself, run with [`AGENT_FLAG`].

use std::path::Path;

use rtveli_model::{
    AgentId, AgentSpec, ChannelKind, ChannelSpec, Look, Provider, Schedule, Shape, Step, StepId, StepKind, Swatch,
    Weekday, WorkflowSpec,
};

use crate::{Command, Core, CoreError, Outcome};

/// The argument that runs this binary as a scripted demo agent.
pub const AGENT_FLAG: &str = "--demo-agent";

/// The team an earlier version of the demo seeded. A demo folder holding only them is cleared,
/// so the demo shows the current crew rather than whatever an old run left.
const OLD_TEAM: [&str; 3] = ["Ada", "Linus", "Grace"];

/// Fill an empty workspace with the demo crew. A workspace that has agents is left alone, unless
/// they're the scripted team of an earlier demo, which is replaced.
pub fn seed(core: &mut Core, program: &Path, folder: &Path) -> Result<(), CoreError> {
    retire_old_team(core)?;
    if !core.agents().is_empty() {
        return Ok(());
    }
    let provider = Provider::Custom { command: format!("\"{}\" {AGENT_FLAG}", program.display()) };
    let mut agent = |name: &str, instructions: &str, look: Look| -> Result<AgentId, CoreError> {
        let spec = AgentSpec {
            name: name.into(),
            instructions: instructions.into(),
            provider: provider.clone(),
            folder: folder.join(name),
            fallback: None,
            effort: None,
            look: Some(look),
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
        };
        match core.execute(Command::CreateAgent { spec })? {
            Outcome::AgentCreated(id) => Ok(id),
            _ => unreachable!("creating an agent creates an agent"),
        }
    };
    let look = |shape, color| Look { shape, color };
    let rusa = agent(
        "Rusa",
        "You fix bugs and keep the tests green.\nExplain the cause before changing code.",
        look(Shape::Triangle, Swatch::Sky),
    )?;
    let dato = agent(
        "Dato",
        "You review changes before they ship.\nBe specific: say what to change and why.",
        look(Shape::Square, Swatch::Orange),
    )?;
    let eka = agent(
        "Eka",
        "You write the guides and the weekly harvest notes.\nKeep them short.",
        look(Shape::Flower, Swatch::Magenta),
    )?;
    let sandro = agent(
        "Sandro",
        "You design the bigger changes: lay out the steps before anyone writes code.",
        look(Shape::Hexagon, Swatch::Lime),
    )?;
    // Sandro proposes a plan and waits for it to be approved before acting.
    if let Some(spec) = core.agent(sandro).map(|a| AgentSpec { plan_first: true, ..a.spec.clone() }) {
        core.execute(Command::UpdateAgent { agent: sandro, spec })?;
    }

    let mut channel = |name: &str, topic: &str, members: Vec<AgentId>| -> Result<_, CoreError> {
        let spec = ChannelSpec { name: name.into(), topic: topic.into(), members, lead: None };
        match core.execute(Command::CreateChannel { spec })? {
            Outcome::ChannelCreated(id) => Ok(id),
            _ => unreachable!("creating a channel creates a channel"),
        }
    };
    let harvest = channel(
        "harvest",
        "The tasting-booking app. Try: @Rusa fix the failing booking test, then get Dato to review",
        vec![rusa, dato, sandro],
    )?;
    let cellar =
        channel("cellar", "Guides and the weekly notes. Try: @Eka write this week's harvest notes", vec![eka, rusa])?;

    core.execute(Command::CreateWorkflow {
        spec: WorkflowSpec {
            name: "Harvest notes".into(),
            channel: cellar,
            trigger: Some(rtveli_model::Trigger::Schedule(Schedule {
                days: vec![Weekday::Monday],
                hour: 9,
                minute: 0,
            })),
            steps: vec![
                Step::ask(eka, "Write this week's harvest notes in `notes.md`, from the git log."),
                Step::approve("Read `notes.md`. Publish the notes?"),
                Step::ask(eka, "Publish the harvest notes."),
            ],
            enabled: true,
            start_at: None,
        },
    })?;
    core.execute(Command::CreateWorkflow {
        spec: WorkflowSpec {
            name: "Release".into(),
            channel: harvest,
            trigger: None,
            steps: vec![
                Step { id: StepId(1), ..Step::ask(rusa, "Fix anything failing before the release.") },
                Step { id: StepId(2), ..Step::ask(dato, "Review today's changes.") },
                // Rejected, it goes back to Rusa's fix, with the note saying what to change.
                Step {
                    id: StepId(3),
                    kind: StepKind::Approve { text: "Ship v3.1.0 to production?".into(), on_reject: Some(StepId(1)) },
                    ..Step::approve("")
                },
                Step { id: StepId(4), ..Step::ask(rusa, "Deploy v3.1.0.") },
            ],
            enabled: true,
            start_at: None,
        },
    })?;
    Ok(())
}

/// Clear a workspace that holds nothing but an earlier demo's scripted team.
fn retire_old_team(core: &mut Core) -> Result<(), CoreError> {
    let agents = core.agents();
    let scripted = |p: &Provider| matches!(p, Provider::Custom { command } if command.ends_with(AGENT_FLAG));
    let old = !agents.is_empty()
        && agents.len() == OLD_TEAM.len()
        && agents.iter().all(|a| OLD_TEAM.contains(&a.name()) && scripted(&a.spec.provider));
    if !old {
        return Ok(());
    }
    let workflows: Vec<_> = core.workflows().iter().map(|w| w.id).collect();
    for workflow in workflows {
        core.execute(Command::DeleteWorkflow { workflow })?;
    }
    let channels: Vec<_> = core.channels().iter().filter(|c| c.kind == ChannelKind::Group).map(|c| c.id).collect();
    for channel in channels {
        core.execute(Command::DeleteChannel { channel })?;
    }
    let agents: Vec<_> = core.agents().iter().map(|a| a.id).collect();
    for agent in agents {
        core.execute(Command::DeleteAgent { agent })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn the_demo_team_is_seeded_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
        seed(&mut core, Path::new("/Applications/Rtveli"), dir.path()).unwrap();
        let names: Vec<&str> = core.agents().iter().map(|a| a.name()).collect();
        assert_eq!(names, ["Rusa", "Dato", "Eka", "Sandro"]);
        assert_eq!(core.workflows().len(), 2);
        assert_eq!(
            core.agents()[0].spec.provider,
            Provider::Custom { command: "\"/Applications/Rtveli\" --demo-agent".into() }
        );
        seed(&mut core, Path::new("/Applications/Rtveli"), dir.path()).unwrap();
        assert_eq!(core.agents().len(), 4, "a second start adds nothing");
    }

    fn spec(name: &str, provider: Provider) -> AgentSpec {
        AgentSpec {
            name: name.into(),
            instructions: String::new(),
            provider,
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
    fn an_earlier_demo_team_is_replaced_by_the_crew() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
        let scripted = Provider::Custom { command: format!("\"/old/rtveli\" {AGENT_FLAG}") };
        for name in OLD_TEAM {
            core.execute(Command::CreateAgent { spec: spec(name, scripted.clone()) }).unwrap();
        }
        seed(&mut core, Path::new("/Applications/Rtveli"), dir.path()).unwrap();
        let names: Vec<&str> = core.agents().iter().map(|a| a.name()).collect();
        assert_eq!(names, ["Rusa", "Dato", "Eka", "Sandro"]);
        assert_eq!(core.channels().iter().filter(|c| c.kind == ChannelKind::Group).count(), 2);
    }

    #[test]
    fn agents_of_your_own_named_like_the_old_team_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
        let mine = Provider::Custom { command: "my-agent".into() };
        for name in OLD_TEAM {
            core.execute(Command::CreateAgent { spec: spec(name, mine.clone()) }).unwrap();
        }
        seed(&mut core, Path::new("/Applications/Rtveli"), dir.path()).unwrap();
        let names: Vec<&str> = core.agents().iter().map(|a| a.name()).collect();
        assert_eq!(names, OLD_TEAM);
    }

    /// The demo crew for real: scripted agent processes, the team tools, a handoff, and the
    /// Release workflow through its approval and a deploy that asks first.
    #[test]
    fn the_demo_team_hands_off_and_releases() {
        use std::time::{Duration, Instant};

        use rtveli_agents::test_support::{demo_agent, rtveli_mcp};
        use rtveli_model::{MessageBody, Run, RunStatus};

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
        seed(&mut core, &demo_agent(), dir.path()).unwrap();
        let (rusa, dato) = (core.agents()[0].id, core.agents()[1].id);
        let harvest = core.channels().iter().find(|c| c.name() == "harvest").map(|c| c.id).unwrap();

        let text = "@Rusa fix the failing booking test, then get Dato to review";
        core.execute(Command::send(harvest, text)).unwrap();
        settle(&mut core, |c| !c.any_busy() && c.messages(harvest).iter().any(|m| m.author.agent() == Some(dato)));
        let said = |c: &Core, agent| -> String {
            c.messages(harvest)
                .iter()
                .filter(|m| m.author.agent() == Some(agent))
                .filter_map(|m| if let MessageBody::Agent { text } = &m.body { Some(text.clone()) } else { None })
                .collect()
        };
        assert!(said(&core, rusa).contains("I've handed the review to Dato."), "{}", said(&core, rusa));
        assert!(said(&core, dato).contains("Approved."));

        let release = core.workflows().iter().find(|w| w.name() == "Release").map(|w| w.id).unwrap();
        core.execute(Command::RunWorkflow { workflow: release, from_step: None }).unwrap();
        settle(&mut core, |c| c.active_run(release).is_some_and(Run::awaits_approval));
        let run = core.active_run(release).map(|r| r.id).unwrap();
        core.execute(Command::AnswerApproval { run, step: None, approve: true, note: None }).unwrap();
        // The deploy asks first; allow it, as the user would.
        settle(&mut core, |c| !c.permissions(harvest).is_empty());
        let (agent, request) = core.permissions(harvest)[0];
        let allow = request.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
        core.execute(Command::AnswerPermission { channel: harvest, agent, option_id: allow, thread: None }).unwrap();
        settle(&mut core, |c| c.active_run(release).is_none());
        assert_eq!(core.last_run(release).map(|r| r.status), Some(RunStatus::Done));
        assert!(said(&core, rusa).contains("Deployed **v3.1.0**"));
    }
}
