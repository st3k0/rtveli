//! What waits for a person, across every channel, in one list: an agent's permission question,
//! a question it asked the people here, a workflow at an approval step, an agent held by a
//! budget, checks failing on a pull request nobody is fixing, and a task whose work is ready to
//! be checked. Each [`Need`] carries what a client shows and what it sends back to answer it, so
//! one page can answer them all without opening each chat.

use rtveli_model::{
    AgentId, ChannelId, Checks, MessageBody, MessageId, PermissionRequest, PullState, RunId, Step, StepId, StepKind,
    TaskId, TaskStatus, ThreadId, ThreadStatus, WorkflowId,
};
use serde::{Deserialize, Serialize};

use crate::core::Core;

/// One thing that waits for a person.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Need {
    /// An agent asks before doing something, and its turn waits for the answer
    /// ([`Command::AnswerPermission`](crate::Command::AnswerPermission)).
    Permission {
        channel: ChannelId,
        agent: AgentId,
        request: PermissionRequest,
        /// The thread it was asked in; answer it there.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadId>,
    },
    /// An agent asked the people in a channel something
    /// ([`Command::AnswerQuestion`](crate::Command::AnswerQuestion)).
    Question {
        channel: ChannelId,
        /// Who asked, while it is still an agent here.
        agent: Option<AgentId>,
        message: MessageId,
        text: String,
        /// Answers to pick from, if the agent offered some.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        options: Vec<String>,
        /// The thread it was asked in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadId>,
    },
    /// An agent asks an owner for a secret it needs
    /// ([`Command::AnswerSecretAsk`](crate::Command::AnswerSecretAsk), owners only). `exists`: one
    /// by that name is in the vault, so setting it means choosing Replace, and `scope` is whom it
    /// reaches now: a new value goes to them too (with the asking agent, or every agent). A server
    /// sends members neither.
    Secret {
        channel: ChannelId,
        agent: AgentId,
        message: MessageId,
        name: String,
        why: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        exists: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scope: Option<rtveli_model::SecretScope>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadId>,
    },
    /// An agent proposed a plan and waits for it to be approved, changed or discarded
    /// ([`Command::AnswerPlan`](crate::Command::AnswerPlan)).
    Plan {
        channel: ChannelId,
        agent: AgentId,
        message: MessageId,
        /// What the plan does, in a line.
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        steps: Vec<String>,
        /// The thread it was proposed in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadId>,
    },
    /// An agent handed the person a tab in their browser (a sign-in, a code, a payment) and waits
    /// for them to press Continue there. Nothing to answer here.
    Browser {
        channel: ChannelId,
        agent: AgentId,
        /// What the agent asked them to do there; empty when it didn't say.
        text: String,
    },
    /// An agent asks to open pages on a site that isn't this computer's, in the browser panel
    /// ([`Command::AllowSite`](crate::Command::AllowSite)).
    PageSite { channel: ChannelId, agent: AgentId, site: String },
    /// A workflow's run waits at an approval step
    /// ([`Command::AnswerApproval`](crate::Command::AnswerApproval)).
    Approval {
        channel: ChannelId,
        workflow: WorkflowId,
        run: RunId,
        /// The workflow's name.
        name: String,
        /// What the step asks.
        text: String,
        /// The approval step, which the answer names: lines running at once can wait at more
        /// than one. `None` for a step saved before steps had ids.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<StepId>,
    },
    /// An agent's work waits on a budget ([`Command::ContinueOnce`](crate::Command::ContinueOnce)).
    Held { agent: AgentId, reason: String },
    /// A paused agent has work waiting ([`Command::PauseAgent`](crate::Command::PauseAgent)).
    Paused { agent: AgentId, waiting: usize },
    /// Checks fail on an agent's open pull request, and the agent isn't working on them.
    Checks { agent: AgentId, number: u64, url: String, failing: Vec<String> },
    /// A task's turn ended: its work waits to be checked
    /// ([`Command::MoveTask`](crate::Command::MoveTask)).
    Review { task: TaskId, title: String, agent: Option<AgentId> },
}

impl Need {
    /// The channel it is answered in, for those that have one.
    pub fn channel(&self) -> Option<ChannelId> {
        match self {
            Need::Permission { channel, .. }
            | Need::Question { channel, .. }
            | Need::Secret { channel, .. }
            | Need::Plan { channel, .. }
            | Need::Browser { channel, .. }
            | Need::PageSite { channel, .. }
            | Need::Approval { channel, .. } => Some(*channel),
            Need::Held { .. } | Need::Paused { .. } | Need::Checks { .. } | Need::Review { .. } => None,
        }
    }

    /// The thread it is answered in, for one asked in a thread.
    pub fn thread(&self) -> Option<ThreadId> {
        match self {
            Need::Permission { thread, .. }
            | Need::Question { thread, .. }
            | Need::Secret { thread, .. }
            | Need::Plan { thread, .. } => *thread,
            _ => None,
        }
    }

    /// The agent it is about.
    pub fn agent(&self) -> Option<AgentId> {
        match self {
            Need::Permission { agent, .. }
            | Need::Held { agent, .. }
            | Need::Paused { agent, .. }
            | Need::Plan { agent, .. }
            | Need::Secret { agent, .. }
            | Need::Browser { agent, .. }
            | Need::PageSite { agent, .. }
            | Need::Checks { agent, .. } => Some(*agent),
            Need::Question { agent, .. } | Need::Review { agent, .. } => *agent,
            Need::Approval { .. } => None,
        }
    }

    /// Whether an agent's turn or a run stands still until this is answered. The rest is work
    /// that is over and waits to be looked at.
    pub fn blocks(&self) -> bool {
        !matches!(self, Need::Checks { .. } | Need::Review { .. })
    }
}

impl Core {
    /// What waits for a person now. What holds work up comes first (permission questions,
    /// agents' questions, approvals, budgets), then what is over and waits to be looked at
    /// (failing checks, tasks in review); within each, in channel, agent and board order.
    ///
    /// Questions are found among the messages held (each channel's latest), so one asked very
    /// long ago and never answered is not listed.
    /// The agents in the channel waiting for the person in their browser, and what each asked
    /// them to do there: Browse's hand-back running in the agent's turn, the latest per agent. A
    /// call left running by a turn that ended (a stop, a crash) waits for nobody.
    pub fn browser_waits(&self, channel: ChannelId) -> Vec<(AgentId, String)> {
        let mut waits: Vec<(AgentId, String)> = Vec::new();
        for message in Core::messages(self, channel).iter().rev() {
            if let (MessageBody::Tool(call), Some(agent)) = (&message.body, message.author.agent())
                && !call.status.is_finished()
                && !waits.iter().any(|(a, _)| *a == agent)
                && Core::status(self, agent, channel).is_busy()
                && let Some(text) = call.browse_handoff()
            {
                waits.push((agent, text));
            }
        }
        waits
    }

    pub fn needs(&self) -> Vec<Need> {
        let mut needs = Vec::new();
        for channel in Core::channels(self) {
            for (agent, request) in Core::permissions(self, channel.id) {
                needs.push(Need::Permission { channel: channel.id, agent, request: request.clone(), thread: None });
            }
            for thread in self.threads_in(channel.id) {
                for (agent, request) in self.thread_permissions(thread.id) {
                    let request = request.clone();
                    needs.push(Need::Permission { channel: channel.id, agent, request, thread: Some(thread.id) });
                }
            }
        }
        for channel in Core::channels(self) {
            let threads = self.threads_in(channel.id);
            let places = std::iter::once((None, Core::messages(self, channel.id)))
                .chain(threads.iter().map(|t| (Some(t.id), self.thread_messages(t.id))));
            for (thread, messages) in places {
                for message in messages {
                    if let MessageBody::Question { text, options, answer: None } = &message.body {
                        needs.push(Need::Question {
                            channel: channel.id,
                            agent: message.author.agent().filter(|&a| Core::agent(self, a).is_some()),
                            message: message.id,
                            text: text.clone(),
                            options: options.clone(),
                            thread,
                        });
                    }
                    if let (MessageBody::SecretAsk { name, why, answer: None, .. }, Some(agent)) =
                        (&message.body, message.author.agent())
                    {
                        // It sets the secret for an agent: one that's gone has nothing to ask.
                        if Core::agent(self, agent).is_some() {
                            needs.push(Need::Secret {
                                channel: channel.id,
                                agent,
                                message: message.id,
                                name: name.clone(),
                                why: why.clone(),
                                // As it stands now: it may have been set or deleted since.
                                exists: self.has_secret(name),
                                scope: self.secret_scope(name),
                                thread,
                            });
                        }
                    }
                    if let (
                        MessageBody::Plan { text, steps, state: rtveli_model::PlanState::Proposed, .. },
                        Some(agent),
                    ) = (&message.body, message.author.agent())
                    {
                        needs.push(Need::Plan {
                            channel: channel.id,
                            agent,
                            message: message.id,
                            text: text.clone(),
                            steps: steps.iter().map(|s| s.text.clone()).collect(),
                            thread,
                        });
                    }
                }
            }
            for (agent, text) in self.browser_waits(channel.id) {
                needs.push(Need::Browser { channel: channel.id, agent, text });
            }
            for (agent, site) in self.page_sites(channel.id) {
                needs.push(Need::PageSite { channel: channel.id, agent, site });
            }
        }
        for workflow in Core::workflows(self) {
            let Some(run) = Core::active_run(self, workflow.id) else { continue };
            // Each thread waiting for approval, as lines running at once can be.
            for thread in run.live_threads().iter().filter(|t| t.status == ThreadStatus::AwaitingApproval) {
                let step = workflow.spec.thread_step(thread).and_then(|i| workflow.spec.steps.get(i));
                let text = match step {
                    Some(Step { kind: StepKind::Approve { text, .. }, .. }) => text.clone(),
                    _ => String::new(),
                };
                needs.push(Need::Approval {
                    channel: workflow.spec.channel,
                    workflow: workflow.id,
                    run: run.id,
                    name: workflow.name().to_string(),
                    text,
                    step: step.map(|s| s.id).filter(|&id| id != StepId::default()),
                });
            }
        }
        for agent in Core::agents(self) {
            if let Some(reason) = Core::budget_hold(self, agent.id) {
                needs.push(Need::Held { agent: agent.id, reason: reason.to_string() });
            }
            let waiting: usize = Core::channels(self).iter().map(|c| Core::queued(self, agent.id, c.id)).sum::<usize>()
                + self.all_threads().map(|t| self.thread_waiting(agent.id, t.id).len()).sum::<usize>();
            if Core::is_paused(self, agent.id) && waiting > 0 {
                needs.push(Need::Paused { agent: agent.id, waiting });
            }
        }
        for agent in Core::agents(self) {
            // Failing checks send the agent back to fix them; while it works on that, nobody
            // else needs to.
            let failing = Core::pull_request(self, agent.id)
                .filter(|pull| pull.state == PullState::Open && pull.checks == Checks::Failing)
                .filter(|_| !Core::agent_status(self, agent.id).is_busy());
            if let Some(pull) = failing {
                needs.push(Need::Checks {
                    agent: agent.id,
                    number: pull.number,
                    url: pull.url.clone(),
                    failing: pull.failing.clone(),
                });
            }
        }
        for task in Core::tasks(self).iter().filter(|t| t.status == TaskStatus::Review) {
            needs.push(Need::Review { task: task.id, title: task.spec.title.clone(), agent: task.spec.assignee });
        }
        needs
    }
}
