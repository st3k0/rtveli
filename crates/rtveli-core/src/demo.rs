//! The demo workspace (`rtveli --demo`, `rtveli-server --demo`): its own data folder, seeded with
//! scripted agents, channels and workflows, so everything can be tried without spending a plan.
//! The agents are the program itself, run with [`AGENT_FLAG`].

use std::path::Path;

use rtveli_model::{
    AgentId, AgentSpec, ChannelSpec, Look, Provider, Schedule, Shape, Step, Swatch, Weekday, WorkflowSpec,
};

use crate::{Command, Core, CoreError, Outcome};

/// The argument that runs this binary as a scripted demo agent.
pub const AGENT_FLAG: &str = "--demo-agent";

/// Fill an empty workspace with the demo team. A workspace that has agents is left alone.
pub fn seed(core: &mut Core, program: &Path, folder: &Path) -> Result<(), CoreError> {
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
        };
        match core.execute(Command::CreateAgent { spec })? {
            Outcome::AgentCreated(id) => Ok(id),
            _ => unreachable!("creating an agent creates an agent"),
        }
    };
    let look = |shape, color| Look { shape, color };
    let ada = agent(
        "Ada",
        "You fix bugs and keep the tests green.\nExplain the cause before changing code.",
        look(Shape::Triangle, Swatch::Sky),
    )?;
    let linus = agent(
        "Linus",
        "You review changes before they ship.\nBe specific: say what to change and why.",
        look(Shape::Square, Swatch::Orange),
    )?;
    let grace = agent(
        "Grace",
        "You write the docs and the weekly report.\nKeep them short.",
        look(Shape::Flower, Swatch::Magenta),
    )?;

    let mut channel = |name: &str, topic: &str, members: Vec<AgentId>| -> Result<_, CoreError> {
        let spec = ChannelSpec { name: name.into(), topic: topic.into(), members, lead: None };
        match core.execute(Command::CreateChannel { spec })? {
            Outcome::ChannelCreated(id) => Ok(id),
            _ => unreachable!("creating a channel creates a channel"),
        }
    };
    let launch =
        channel("launch", "Try: @Ada fix the failing sign-in test, then get Linus to review", vec![ada, linus])?;
    let docs = channel("docs", "Guides and the weekly report. Try: @Grace write this week's report", vec![grace, ada])?;

    core.execute(Command::CreateWorkflow {
        spec: WorkflowSpec {
            name: "Weekly report".into(),
            channel: docs,
            schedule: Some(Schedule { days: vec![Weekday::Monday], hour: 9, minute: 0 }),
            steps: vec![
                Step::Ask { agent: grace, text: "Write this week's report in `report.md`, from the git log.".into() },
                Step::Approve { text: "Read `report.md`. Publish it?".into() },
                Step::Ask { agent: grace, text: "Publish the report.".into() },
            ],
            enabled: true,
        },
    })?;
    core.execute(Command::CreateWorkflow {
        spec: WorkflowSpec {
            name: "Release".into(),
            channel: launch,
            schedule: None,
            steps: vec![
                Step::Ask { agent: ada, text: "Fix anything failing before the release.".into() },
                Step::Ask { agent: linus, text: "Review today's changes.".into() },
                Step::Approve { text: "Ship v2.0.1 to production?".into() },
                Step::Ask { agent: ada, text: "Deploy v2.0.1.".into() },
            ],
            enabled: true,
        },
    })?;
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
        assert_eq!(names, ["Ada", "Linus", "Grace"]);
        assert_eq!(core.workflows().len(), 2);
        assert_eq!(
            core.agents()[0].spec.provider,
            Provider::Custom { command: "\"/Applications/Rtveli\" --demo-agent".into() }
        );
        seed(&mut core, Path::new("/Applications/Rtveli"), dir.path()).unwrap();
        assert_eq!(core.agents().len(), 3, "a second start adds nothing");
    }

    /// The demo team for real: scripted agent processes, the team tools, a handoff, and the
    /// Release workflow through its approval and a deploy that asks first.
    #[test]
    fn the_demo_team_hands_off_and_releases() {
        use std::time::{Duration, Instant};

        use rtveli_agents::test_support::{demo_agent, rtveli_mcp};
        use rtveli_model::{MessageBody, RunStatus};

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
        let (ada, linus) = (core.agents()[0].id, core.agents()[1].id);
        let launch = core.channels().iter().find(|c| c.name() == "launch").map(|c| c.id).unwrap();

        let text = "@Ada fix the failing sign-in test, then get Linus to review";
        core.execute(Command::send(launch, text)).unwrap();
        settle(&mut core, |c| !c.any_busy() && c.messages(launch).iter().any(|m| m.author.agent() == Some(linus)));
        let said = |c: &Core, agent| -> String {
            c.messages(launch)
                .iter()
                .filter(|m| m.author.agent() == Some(agent))
                .filter_map(|m| if let MessageBody::Agent { text } = &m.body { Some(text.clone()) } else { None })
                .collect()
        };
        assert!(said(&core, ada).contains("I've handed the review to Linus."), "{}", said(&core, ada));
        assert!(said(&core, linus).contains("Approved."));

        let release = core.workflows().iter().find(|w| w.name() == "Release").map(|w| w.id).unwrap();
        core.execute(Command::RunWorkflow { workflow: release }).unwrap();
        settle(&mut core, |c| c.active_run(release).is_some_and(|r| r.status == RunStatus::AwaitingApproval));
        let run = core.active_run(release).map(|r| r.id).unwrap();
        core.execute(Command::AnswerApproval { run, approve: true }).unwrap();
        // The deploy asks first; allow it, as the user would.
        settle(&mut core, |c| !c.permissions(launch).is_empty());
        let (agent, request) = core.permissions(launch)[0];
        let allow = request.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
        core.execute(Command::AnswerPermission { channel: launch, agent, option_id: allow }).unwrap();
        settle(&mut core, |c| c.active_run(release).is_none());
        assert_eq!(core.last_run(release).map(|r| r.status), Some(RunStatus::Done));
        assert!(said(&core, ada).contains("Deployed **v2.0.1**"));
    }
}
