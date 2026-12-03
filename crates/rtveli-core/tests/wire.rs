//! What a server sends and takes, as JSON files the iOS app's tests read
//! (`ios/RtveliKit/Tests/RtveliKitTests/Fixtures`): a snapshot, a channel's messages (complete,
//! and only what changed), an earlier page, the usage report, the commands a phone sends and every
//! outcome. The
//! Swift types are written by hand, so these files are what keeps them honest. This test fails
//! when the files are out of date; `RTVELI_UPDATE_FIXTURES=1 cargo test -p rtveli-core --test wire`
//! writes them again.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use rtveli_core::git::DiffStat;
use rtveli_core::model::{Account, AccountId, ChatThread, SignIn, ThreadId, ThreadOutcome, ThreadState};
use rtveli_core::model::{
    Agent, AgentId, AgentRef, AgentSpec, Answer, Attachment, AttachmentId, Author, Budget, BudgetState, Channel,
    ChannelId, ChannelKind, ChannelSpec, DaySpend, Effort, FileEdit, HookId, Limit, Look, McpServerSpec, Message,
    MessageBody, MessageId, ModelOption, ModelPrice, ModelShare, Next, PermissionKind, PermissionOption,
    PermissionRequest, Person, PersonId, Point, Provider, ProviderKind, Reply, RequestId, Role, Run, RunId, RunStatus,
    RunStep, RunTrigger, Schedule, Shape, Share, Skill, SkillId, SkillSpec, Spend, Step, StepId, StepKind, StepOutcome,
    Swatch, TaskId, Thread, ThreadStatus, Timestamp, Tokens, ToolCall, ToolStatus, UsageReport, UsageWindow, WaitFor,
    Weekday, Workflow, WorkflowId, WorkflowSpec,
};
use rtveli_core::model::{
    Delivery, DeliveryOutcome, GitHubEvent, GitHubWatch, IgnoreReason, Trigger, TriggerEvent, WatchProblem,
};
use rtveli_core::{
    AccountState, AgentState, Asking, BranchState, ChannelMessages, ChannelState, Command, EarlierMessages, Need,
    Outcome, OwnSignIn, Preview, ProviderModels, ProviderUsage, SessionState, Snapshot, Status, ThreadInfo, Usage,
    WorkflowState,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// 11 November 2025, 10:00 UTC.
const T0: i64 = 1_762_855_200_000;
/// A run of the core, as random as a real one: above what a signed 64-bit number (or a
/// JavaScript number) holds.
const EPOCH: u64 = 17_293_822_569_102_704_642;

const RUSA: AgentId = AgentId(1);
const DATO: AgentId = AgentId(2);
const EKA: AgentId = AgentId(3);
const LAUNCH: ChannelId = ChannelId(1);

fn at(minutes: i64) -> Timestamp {
    Timestamp(T0 + minutes * 60_000)
}

fn run_step(id: u32, number: usize, start: i64, end: Option<i64>, outcome: StepOutcome) -> RunStep {
    RunStep { step: StepId(id), number, started_at: at(start), finished_at: end.map(at), outcome, thread: 0 }
}

fn thread(id: u32, step: u32, status: ThreadStatus, resume_at: Option<Timestamp>) -> Thread {
    Thread { id, step_id: StepId(step), step: step as usize - 1, status, resume_at }
}

fn rusa() -> Author {
    Author::Agent(AgentRef { id: RUSA, name: "Rusa".into() })
}

fn dato() -> Author {
    Author::Agent(AgentRef { id: DATO, name: "Dato".into() })
}

fn mirian() -> Person {
    Person { id: PersonId(1), name: "Mirian".into(), role: Role::Owner }
}

fn lela() -> Person {
    Person { id: PersonId(2), name: "Lela".into(), role: Role::Member }
}

fn message(id: i64, author: Author, minutes: i64, body: MessageBody) -> Message {
    Message {
        id: MessageId(id),
        channel: LAUNCH,
        author,
        at: at(minutes),
        body,
        spent: None,
        model: None,
        thread: None,
    }
}

fn agent(id: AgentId, name: &str, instructions: &str, provider: Provider, look: Option<Look>) -> Agent {
    Agent {
        id,
        spec: AgentSpec {
            name: name.into(),
            instructions: instructions.into(),
            provider,
            folder: PathBuf::from(format!("/srv/rtveli/agents/{name}")),
            look,
            ..AgentSpec::default()
        },
    }
}

fn agent_state(agent: Agent, status: Status, direct: i64) -> AgentState {
    let (thread_limit, threads_share_folder) =
        if agent.spec.isolated { (agent.spec.threads_at_once, false) } else { (1, true) };
    AgentState {
        thread_limit,
        threads_share_folder,
        role: agent.role().to_string(),
        runs_on: agent.spec.provider.describe(),
        on_fallback: false,
        status,
        direct_channel: Some(ChannelId(direct)),
        face: agent.look(),
        branch: None,
        held: None,
        paused: false,
        edits_without_asking_in_folder: matches!(agent.spec.provider, Provider::Codex { .. }),
        compact_off: None,
        agent,
    }
}

fn session(agent: AgentId, status: Status, queued: usize, streaming: bool) -> SessionState {
    SessionState {
        agent,
        status,
        queued,
        waiting: Vec::new(),
        usage: None,
        streaming,
        compacting: false,
        compacted: None,
    }
}

fn direct(id: i64, agent: AgentId, name: &str, status: Status) -> ChannelState {
    ChannelState {
        channel: Channel {
            id: ChannelId(id),
            kind: ChannelKind::Direct,
            spec: ChannelSpec { name: name.into(), topic: String::new(), members: vec![agent], lead: None },
        },
        sessions: vec![session(agent, status, 0, false)],
        permissions: Vec::new(),
        streaming: Vec::new(),
        asking: false,
        preview: None,
        unread: 0,
    }
}

fn snapshot() -> Snapshot {
    let mut rusa_state = agent_state(
        agent(
            RUSA,
            "Rusa",
            "You fix failing tests.\nKeep changes small.",
            Provider::ClaudeCode { model: Some("claude-sonnet-4-5".into()) },
            None,
        ),
        Status::Working,
        2,
    );
    rusa_state.agent.spec.browser = true;
    rusa_state.branch = Some(BranchState {
        name: "rtveli/rusa".into(),
        base: "main".into(),
        changes: DiffStat { files: 2, insertions: 12, deletions: 3 },
        needs_review: false,
        review: None,
        pull_request: None,
    });
    let dato_state = agent_state(
        agent(
            DATO,
            "Dato",
            "You review changes.",
            Provider::Codex { model: None },
            Some(Look { shape: Shape::Gem, color: Swatch::Teal }),
        ),
        Status::Idle,
        3,
    );
    let mut eka_state = agent_state(
        agent(EKA, "Eka", "You write the docs.", Provider::Ollama { model: "llama3.2".into() }, None),
        Status::Stopped,
        4,
    );
    eka_state.held = Some("Eka reached today's budget.".into());
    eka_state.paused = true;
    eka_state.compact_off = Some(
        "Eka's provider doesn't say how big its context window is, so Rtveli won't compact it by itself. Compact \
         it by hand when it gets long."
            .into(),
    );
    eka_state.agent.spec.compact_at = None;

    let harvest = ChannelState {
        channel: Channel {
            id: LAUNCH,
            kind: ChannelKind::Group,
            spec: ChannelSpec {
                name: "harvest".into(),
                topic: "Ship v2".into(),
                members: vec![RUSA, DATO],
                lead: Some(RUSA),
            },
        },
        sessions: vec![
            SessionState {
                agent: RUSA,
                status: Status::Working,
                queued: 2,
                waiting: vec![
                    rtveli_core::Waiting {
                        id: rtveli_core::WorkId(7),
                        kind: rtveli_core::WaitingKind::Handoff,
                        from: Some("Dato".into()),
                        preview: "Add a test for the last slot of the day.".into(),
                        message: Some(MessageId(118)),
                        plan: false,
                        model: None,
                    },
                    rtveli_core::Waiting {
                        id: rtveli_core::WorkId(8),
                        kind: rtveli_core::WaitingKind::Message,
                        from: Some("Lela".into()),
                        preview: "Plan the deposit refunds".into(),
                        message: Some(MessageId(102)),
                        plan: true,
                        model: Some("claude-opus-5-5".into()),
                    },
                ],
                usage: Some(Usage { used: 41_200, size: 200_000 }),
                streaming: false,
                compacting: true,
                compacted: Some(rtveli_core::Compaction {
                    at: at(16),
                    how: rtveli_core::CompactHow::Native,
                    before: Some(182_000),
                    after: Some(24_000),
                    automatic: true,
                }),
            },
            session(DATO, Status::Ready, 0, true),
        ],
        permissions: vec![Asking {
            agent: RUSA,
            request: PermissionRequest {
                request_id: RequestId(serde_json::json!("req-7")),
                title: "Run `cargo test`".into(),
                options: vec![
                    PermissionOption { id: "allow".into(), name: "Allow".into(), kind: PermissionKind::AllowOnce },
                    PermissionOption {
                        id: "always".into(),
                        name: "Always allow".into(),
                        kind: PermissionKind::AllowAlways,
                    },
                    PermissionOption { id: "reject".into(), name: "Reject".into(), kind: PermissionKind::RejectOnce },
                ],
                mcp_server: None,
                tool_kind: None,
                paths: Vec::new(),
            },
        }],
        streaming: vec![MessageId(117)],
        asking: true,
        preview: Some(Preview { author: dato(), text: "Reading the diff".into(), at: at(17) }),
        unread: 2,
    };

    let release = Workflow {
        id: WorkflowId(1),
        spec: WorkflowSpec {
            name: "Release".into(),
            channel: LAUNCH,
            trigger: None,
            steps: vec![
                Step {
                    id: StepId(1),
                    at: Some(Point { x: 0, y: 0 }),
                    kind: StepKind::Ask {
                        agent: RUSA,
                        text: "Run the release checks.".into(),
                        on_fail: Some(StepId(3)),
                    },
                    next: Next::Following,
                },
                Step {
                    id: StepId(2),
                    at: Some(Point { x: 280, y: 0 }),
                    kind: StepKind::Approve { text: "Ship it?".into(), on_reject: Some(StepId(1)) },
                    next: Next::End,
                },
                Step {
                    id: StepId(3),
                    at: Some(Point { x: 280, y: 160 }),
                    next: Next::Step(StepId(2)),
                    ..Step::ask(DATO, "Fix what failed.")
                },
            ],
            enabled: true,
            start_at: Some(Point { x: -280, y: 0 }),
        },
    };
    let report = Workflow {
        id: WorkflowId(2),
        spec: WorkflowSpec {
            name: "Harvest notes".into(),
            channel: LAUNCH,
            trigger: Some(Trigger::Schedule(Schedule { days: vec![Weekday::Monday], hour: 9, minute: 0 })),
            steps: vec![Step { id: StepId(1), ..Step::ask(EKA, "Write the harvest notes.") }],
            enabled: true,
            start_at: None,
        },
    };
    // One of each step kind that only asks yes or no, waits or posts.
    let check = Workflow {
        id: WorkflowId(3),
        spec: WorkflowSpec {
            name: "Morning check".into(),
            channel: LAUNCH,
            trigger: Some(Trigger::Webhook {}),
            steps: vec![
                Step {
                    id: StepId(1),
                    at: None,
                    kind: StepKind::Decide {
                        agent: EKA,
                        question: "Is the field ready to harvest?".into(),
                        on_no: Some(StepId(4)),
                    },
                    next: Next::Following,
                },
                Step {
                    id: StepId(2),
                    at: None,
                    kind: StepKind::Wait { wait: WaitFor::Minutes { minutes: 30 } },
                    next: Next::Following,
                },
                Step {
                    id: StepId(3),
                    at: None,
                    kind: StepKind::Wait { wait: WaitFor::Until { hour: 9, minute: 0 } },
                    next: Next::End,
                },
                Step {
                    id: StepId(4),
                    at: None,
                    kind: StepKind::Post { text: "Not yet: @Eka looks again tomorrow.".into() },
                    next: Next::End,
                },
            ],
            enabled: true,
            start_at: None,
        },
    };
    // Two lines run at once: Rusa picks while you approve the crates; both meet before the post.
    let harvest_day = Workflow {
        id: WorkflowId(4),
        spec: WorkflowSpec {
            name: "Harvest day".into(),
            channel: LAUNCH,
            trigger: Some(Trigger::GitHub {
                repo: "st3k0/harvest".into(),
                event: GitHubEvent::IssueOpened,
                label: Some("harvest".into()),
            }),
            steps: vec![
                Step {
                    id: StepId(1),
                    at: None,
                    kind: StepKind::Split { also: vec![StepId(3)] },
                    next: Next::Following,
                },
                Step { id: StepId(2), next: Next::Step(StepId(4)), ..Step::ask(RUSA, "Pick the grapes.") },
                Step { id: StepId(3), ..Step::approve("Order the crates?") },
                Step { id: StepId(4), at: None, kind: StepKind::Join {}, next: Next::Following },
                Step {
                    id: StepId(5),
                    at: None,
                    kind: StepKind::Post { text: "The harvest is in.".into() },
                    next: Next::Following,
                },
            ],
            enabled: true,
            start_at: None,
        },
    };

    // One of each kind of thing that waits for a person.
    let needs = vec![
        Need::Permission {
            channel: LAUNCH,
            agent: RUSA,
            request: harvest.permissions[0].request.clone(),
            thread: None,
        },
        Need::Question {
            channel: LAUNCH,
            agent: Some(DATO),
            message: MessageId(112),
            text: "Squash the commits?".into(),
            options: vec!["Squash".into(), "Keep them".into()],
            thread: None,
        },
        Need::Question {
            channel: LAUNCH,
            agent: Some(RUSA),
            message: MessageId(133),
            text: "Quote every field, or only those with commas?".into(),
            options: Vec::new(),
            thread: Some(ThreadId(5)),
        },
        Need::Secret {
            channel: LAUNCH,
            agent: RUSA,
            message: MessageId(121),
            name: "SENTRY_AUTH_TOKEN".into(),
            why: "To read the crash reports for the export bug.".into(),
            // Set since it asked, for Dato: a new value would reach him too.
            exists: true,
            scope: Some(rtveli_core::model::SecretScope::Agents(vec![DATO])),
            thread: None,
        },
        Need::Browser { channel: LAUNCH, agent: RUSA, text: "Sign in to GitHub, then press Continue.".into() },
        Need::PageSite { channel: LAUNCH, agent: DATO, site: "example.com".into() },
        Need::Approval {
            channel: LAUNCH,
            workflow: WorkflowId(1),
            run: RunId(5),
            name: "Release".into(),
            text: "Ship it?".into(),
            step: Some(StepId(2)),
        },
        Need::Approval {
            channel: LAUNCH,
            workflow: WorkflowId(4),
            run: RunId(7),
            name: "Harvest day".into(),
            text: "Order the crates?".into(),
            step: Some(StepId(3)),
        },
        Need::Held { agent: EKA, reason: "Eka reached today's budget.".into() },
        Need::Checks {
            agent: RUSA,
            number: 12,
            url: "https://github.com/acme/app/pull/12".into(),
            failing: vec!["test".into()],
        },
        Need::Review { task: TaskId(3), title: "Fix the booking test".into(), agent: Some(RUSA) },
    ];

    Snapshot {
        me: Some(mirian()),
        people: vec![mirian(), lela()],
        agents: vec![rusa_state, dato_state, eka_state],
        channels: vec![
            harvest,
            direct(2, RUSA, "Rusa", Status::Idle),
            direct(3, DATO, "Dato", Status::Idle),
            direct(4, EKA, "Eka", Status::Stopped),
        ],
        workflows: vec![
            WorkflowState {
                workflow: release,
                run: Some(Run {
                    id: RunId(5),
                    workflow: WorkflowId(1),
                    trigger: RunTrigger::Manual,
                    status: RunStatus::AwaitingApproval,
                    step: 1,
                    step_id: StepId(2),
                    started_at: at(9),
                    finished_at: None,
                    resume_at: None,
                    // Rejected once, then the checks failed and Dato fixed them.
                    path: vec![
                        run_step(1, 1, 9, Some(10), StepOutcome::Done),
                        run_step(2, 2, 10, Some(11), StepOutcome::Rejected { note: Some("Bump the version.".into()) }),
                        run_step(1, 1, 11, Some(12), StepOutcome::Failed { why: "the tests failed".into() }),
                        run_step(3, 3, 12, Some(13), StepOutcome::Done),
                        run_step(2, 2, 13, None, StepOutcome::Waiting),
                    ],
                    threads: vec![thread(0, 2, ThreadStatus::AwaitingApproval, None)],
                    event: None,
                    from_step: None,
                }),
                // Started by hand at step 3, after the tests were fixed by hand.
                last_run: Some(Run {
                    id: RunId(3),
                    workflow: WorkflowId(1),
                    trigger: RunTrigger::Manual,
                    status: RunStatus::Done,
                    step: 2,
                    step_id: StepId(3),
                    started_at: at(2),
                    finished_at: Some(at(3)),
                    resume_at: None,
                    path: vec![run_step(3, 3, 2, Some(3), StepOutcome::Done)],
                    threads: Vec::new(),
                    event: None,
                    from_step: Some(StepId(3)),
                }),
                next_run_at: None,
                schedule_text: None,
                next_run_text: None,
                deliveries: Vec::new(),
                github: None,
            },
            WorkflowState {
                workflow: report,
                run: None,
                last_run: Some(Run {
                    id: RunId(4),
                    workflow: WorkflowId(2),
                    trigger: RunTrigger::Schedule,
                    status: RunStatus::Done,
                    step: 0,
                    step_id: StepId(1),
                    started_at: at(-60),
                    finished_at: Some(at(-55)),
                    resume_at: None,
                    // A run from before paths were kept.
                    path: Vec::new(),
                    threads: Vec::new(),
                    event: None,
                    from_step: None,
                }),
                next_run_at: Some(at(7 * 24 * 60)),
                schedule_text: Some("Mondays at 09:00".into()),
                next_run_text: Some("Mon 17 Nov 09:00".into()),
                deliveries: Vec::new(),
                github: None,
            },
            WorkflowState {
                workflow: check,
                // Eka said yes; the run waits half an hour on step 2.
                run: Some(Run {
                    id: RunId(6),
                    workflow: WorkflowId(3),
                    trigger: RunTrigger::Webhook,
                    status: RunStatus::Running,
                    step: 1,
                    step_id: StepId(2),
                    started_at: at(14),
                    finished_at: None,
                    resume_at: Some(at(46)),
                    path: vec![
                        run_step(1, 1, 14, Some(16), StepOutcome::Decided { yes: true }),
                        run_step(2, 2, 16, None, StepOutcome::Waiting),
                    ],
                    threads: vec![thread(0, 2, ThreadStatus::Running, Some(at(46)))],
                    event: Some(TriggerEvent {
                        kind: RunTrigger::Webhook,
                        summary: "Frost tonight".into(),
                        fields: [("title", "Frost tonight"), ("low", "-2")]
                            .into_iter()
                            .map(|(k, v)| (k.to_string(), v.to_string()))
                            .collect(),
                    }),
                    from_step: None,
                }),
                last_run: None,
                next_run_at: None,
                schedule_text: None,
                next_run_text: None,
                deliveries: vec![
                    Delivery {
                        at: at(14),
                        outcome: DeliveryOutcome::Started { run: RunId(6) },
                        summary: "Frost tonight".into(),
                        keys: vec!["low".into(), "title".into()],
                    },
                    Delivery {
                        at: at(2),
                        outcome: DeliveryOutcome::Ignored { reason: IgnoreReason::NotJson },
                        summary: String::new(),
                        keys: Vec::new(),
                    },
                ],
                github: None,
            },
            WorkflowState {
                workflow: harvest_day,
                run: Some(Run {
                    id: RunId(7),
                    workflow: WorkflowId(4),
                    trigger: RunTrigger::GitHub,
                    status: RunStatus::Running,
                    step: 1,
                    step_id: StepId(2),
                    started_at: at(20),
                    finished_at: None,
                    resume_at: None,
                    path: vec![
                        run_step(1, 1, 20, Some(20), StepOutcome::Done),
                        RunStep { thread: 1, ..run_step(2, 2, 20, None, StepOutcome::Running) },
                        RunStep { thread: 2, ..run_step(3, 3, 20, None, StepOutcome::Waiting) },
                    ],
                    threads: vec![
                        thread(1, 2, ThreadStatus::Running, None),
                        thread(2, 3, ThreadStatus::AwaitingApproval, None),
                    ],
                    event: Some(TriggerEvent {
                        kind: RunTrigger::GitHub,
                        summary: "#42 Pick the north rows".into(),
                        fields: [
                            ("author", "nino"),
                            ("body", "They're ready."),
                            ("labels", "harvest"),
                            ("number", "42"),
                            ("repo", "st3k0/harvest"),
                            ("title", "Pick the north rows"),
                            ("url", "https://github.com/st3k0/harvest/issues/42"),
                        ]
                        .into_iter()
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect(),
                    }),
                    from_step: None,
                }),
                last_run: None,
                next_run_at: None,
                schedule_text: None,
                next_run_text: None,
                deliveries: vec![
                    Delivery {
                        at: at(20),
                        outcome: DeliveryOutcome::Started { run: RunId(7) },
                        summary: "#42 Pick the north rows".into(),
                        keys: Vec::new(),
                    },
                    Delivery {
                        at: at(19),
                        outcome: DeliveryOutcome::Ignored { reason: IgnoreReason::NoLabel { label: "harvest".into() } },
                        summary: "#41 Typo on the label".into(),
                        keys: Vec::new(),
                    },
                ],
                github: Some(GitHubWatch { checked_at: Some(at(20)), problem: Some(WatchProblem::SignedOut) }),
            },
        ],
        models: vec![ProviderModels {
            kind: ProviderKind::Codex,
            models: vec![ModelOption { id: "gpt-6-luna".into(), name: "GPT-6-Luna".into() }],
        }],
        plan_usage: vec![
            ProviderUsage {
                kind: ProviderKind::ClaudeCode,
                account: Some(AccountId(2)),
                windows: vec![UsageWindow { label: "5-hour".into(), used_percent: 42.5, resets_at: Some(at(120)) }],
            },
            ProviderUsage {
                kind: ProviderKind::ClaudeCode,
                account: None,
                windows: vec![UsageWindow { label: "5-hour".into(), used_percent: 100.0, resets_at: Some(at(90)) }],
            },
        ],
        accounts: vec![
            AccountState {
                account: Account {
                    id: AccountId(2),
                    kind: ProviderKind::ClaudeCode,
                    name: "Work".into(),
                    sign_in: SignIn::Folder { path: "/srv/rtveli/accounts/claude_code-work".into() },
                },
                limited_until: None,
                in_use: true,
                sign_in_command: SignIn::command(ProviderKind::ClaudeCode, "/srv/rtveli/accounts/claude_code-work"),
            },
            AccountState {
                account: Account {
                    id: AccountId(3),
                    kind: ProviderKind::ClaudeCode,
                    name: "Spare".into(),
                    sign_in: SignIn::Secret { secret: rtveli_core::model::SecretId(4), variable: None },
                },
                limited_until: None,
                in_use: false,
                sign_in_command: None,
            },
        ],
        own_sign_ins: vec![
            OwnSignIn { kind: ProviderKind::ClaudeCode, limited_until: Some(at(90)), in_use: false },
            OwnSignIn { kind: ProviderKind::Codex, limited_until: None, in_use: true },
        ],
        loading_models: vec![ProviderKind::Gemini],
        checks: Vec::new(),
        checking: Vec::new(),
        browse: Some(rtveli_core::model::BrowseState::Ready {
            version: Some("0.1.5".into()),
            connected: true,
            step: None,
        }),
        rules: Vec::new(),
        memories: Vec::new(),
        skills: vec![Skill {
            id: SkillId(1),
            spec: SkillSpec {
                name: "review".into(),
                description: "Review a change.".into(),
                text: "Read the change and say what's wrong.".into(),
            },
        }],
        tasks: Vec::new(),
        hooks: Vec::new(),
        secrets: vec![
            rtveli_core::model::Secret {
                id: rtveli_core::model::SecretId(1),
                name: "GITHUB_TOKEN".into(),
                scope: rtveli_core::model::SecretScope::All,
                hint: "••••9f2c".into(),
                set_by: "Mirian".into(),
                updated_at: at(-60),
                unreadable: false,
                next_start: vec![RUSA],
            },
            rtveli_core::model::Secret {
                id: rtveli_core::model::SecretId(2),
                name: "OPENAI_API_KEY".into(),
                scope: rtveli_core::model::SecretScope::Agents(vec![DATO]),
                hint: "••••".into(),
                set_by: "Mirian".into(),
                updated_at: at(-600),
                unreadable: true,
                next_start: Vec::new(),
            },
        ],
        secrets_gone: vec![rtveli_core::model::GoneSecret { name: "STRIPE_KEY".into(), held_by: vec![RUSA] }],
        app_secrets: vec![rtveli_core::model::AppSecrets {
            app: "context7".into(),
            vault: Vec::new(),
            environment: vec!["CONTEXT7_URL".into()],
            missing: vec!["CONTEXT7_API_KEY".into()],
        }],
        needs,
        side_questions: vec![
            rtveli_core::SideQuestion {
                agent: RUSA,
                channel: LAUNCH,
                question: "Which test failed first?".into(),
                answer: "`sign_in::expires`, at 9:02".into(),
                state: rtveli_core::SideState::Asking,
                error: None,
                thread: None,
            },
            rtveli_core::SideQuestion {
                agent: DATO,
                channel: LAUNCH,
                question: "Did anyone change the deploy script?".into(),
                answer: String::new(),
                state: rtveli_core::SideState::Failed,
                error: Some("Dato stopped before answering.".into()),
                thread: None,
            },
        ],
        pinned: vec![LAUNCH, ChannelId(3)],
        threads: vec![
            ThreadInfo {
                thread: ChatThread {
                    id: ThreadId(4),
                    channel: LAUNCH,
                    parent: MessageId(117),
                    agent: RUSA,
                    title: "Fix CSV export".into(),
                    started_by: rusa(),
                    batch: Some(2),
                    branch: Some("rtveli-threads/rusa/fix-csv-export".into()),
                    archived: false,
                    created_at: at(20),
                },
                state: ThreadState::Done,
                replies: 2,
                unread: 1,
                changes: Some(DiffStat { files: 2, insertions: 12, deletions: 3 }),
                summary: Some("Export now quotes fields with commas.".into()),
                sessions: vec![session(RUSA, Status::Ready, 0, false)],
                permissions: Vec::new(),
                streaming: Vec::new(),
            },
            ThreadInfo {
                thread: ChatThread {
                    id: ThreadId(5),
                    channel: LAUNCH,
                    parent: MessageId(117),
                    agent: RUSA,
                    title: "Add a test".into(),
                    started_by: Author::Person(mirian().as_ref()),
                    batch: None,
                    branch: None,
                    archived: true,
                    created_at: at(21),
                },
                state: ThreadState::Asking,
                replies: 1,
                unread: 0,
                changes: None,
                summary: None,
                sessions: vec![session(RUSA, Status::Working, 1, true)],
                permissions: Vec::new(),
                streaming: vec![MessageId(134)],
            },
        ],
        agents_folder: PathBuf::from("/srv/rtveli/agents"),
        busy: true,
        desktop: false,
    }
}

/// Every kind of entry a channel holds.
fn messages() -> Vec<Message> {
    let mut spent = message(
        107,
        rusa(),
        6,
        MessageBody::Agent {
            text: "Fixed. The closing-time check was off by one:\n\n```rust\nif ends_at <= closes_at {\n```\n\n- `src/booking.rs`\n- **one** test".into(),
        },
    );
    spent.spent =
        Some(Spend { tokens: Tokens { input: 12_400, output: 380, cached: 9_000 }, cost_micros: Some(31_000) });
    spent.model = Some("claude-opus-5-5".into());
    vec![
        message(
            100,
            Author::Person(lela().as_ref()),
            0,
            MessageBody::User {
                text: "Here's the failing log.".into(),
                attachments: vec![Attachment {
                    id: AttachmentId(9),
                    name: "booking.png".into(),
                    size: 245_760,
                    path: PathBuf::from("/srv/rtveli/attachments/9-booking.png"),
                }],
                reply_to: Some(Reply {
                    message: MessageId(90),
                    author: "Rusa".into(),
                    text: "Which test fails?".into(),
                }),
                edited: Some(at(1)),
                steered: Vec::new(),
            },
        ),
        message(
            101,
            Author::User,
            1,
            MessageBody::User {
                text: "Typed at the computer.".into(),
                attachments: Vec::new(),
                reply_to: None,
                edited: None,
                steered: vec![RUSA],
            },
        ),
        message(
            102,
            Author::Person(mirian().as_ref()),
            2,
            MessageBody::user("@Rusa fix the failing booking test, then get Dato to review"),
        ),
        message(103, rusa(), 3, MessageBody::Thought { text: "The expiry check looks off by one.".into() }),
        message(
            104,
            rusa(),
            3,
            MessageBody::Tool(ToolCall {
                call_id: "t1".into(),
                title: "Run `cargo test sign_in`".into(),
                kind: "execute".into(),
                status: ToolStatus::Completed,
                edits: Vec::new(),
                input: Some("cargo test sign_in".into()),
                output: Some("test sign_in ... FAILED".into()),
            }),
        ),
        message(
            105,
            rusa(),
            4,
            MessageBody::Tool(ToolCall {
                call_id: "t2".into(),
                title: "Edit src/booking.rs".into(),
                kind: "edit".into(),
                status: ToolStatus::Completed,
                edits: vec![
                    FileEdit::texts(
                        "/srv/rtveli/agents/Rusa/src/booking.rs",
                        Some("if now > expires_at {\n    expire();\n}\n"),
                        "if now >= expires_at {\n    expire();\n}\n",
                    ),
                    FileEdit::texts("/srv/rtveli/agents/Rusa/notes.md", None, "Off by one.\n"),
                    FileEdit::patch(
                        "/srv/rtveli/agents/Rusa/tests/sign_in.rs",
                        "--- a/tests/sign_in.rs\n+++ b/tests/sign_in.rs\n@@ -1,3 +1,3 @@\n fn expires() {\n-    wait(1);\n+    wait(2);\n }\n",
                    ),
                ],
                input: None,
                output: None,
            }),
        ),
        message(
            106,
            rusa(),
            5,
            MessageBody::Tool(ToolCall {
                call_id: "t3".into(),
                title: "mcp__github__create_issue".into(),
                kind: "other".into(),
                status: ToolStatus::Failed,
                edits: Vec::new(),
                input: None,
                output: Some("not signed in".into()),
            }),
        ),
        spent,
        message(
            108,
            rusa(),
            7,
            MessageBody::Handoff {
                to: AgentRef { id: DATO, name: "Dato".into() },
                task: "Review the expiry fix.".into(),
                branch: Some("rtveli/rusa".into()),
            },
        ),
        message(
            109,
            rusa(),
            7,
            MessageBody::Checkpoint { commit: "3f9c2ab71d0e".into(), files: 2, insertions: 12, deletions: 3 },
        ),
        message(
            110,
            Author::System,
            8,
            MessageBody::WorkflowStep {
                workflow: "Release".into(),
                run: RunId(5),
                to: AgentRef { id: RUSA, name: "Rusa".into() },
                text: "Run the release checks.".into(),
            },
        ),
        message(
            111,
            Author::System,
            9,
            MessageBody::Approval {
                workflow: "Release".into(),
                run: RunId(5),
                step: Some(StepId(2)),
                text: "Ship it?".into(),
                approved: None,
                note: None,
            },
        ),
        message(
            112,
            dato(),
            10,
            MessageBody::Question {
                text: "Squash the commits?".into(),
                options: vec!["Squash".into(), "Keep them".into()],
                answer: None,
            },
        ),
        message(
            113,
            Author::System,
            11,
            MessageBody::Approval {
                workflow: "Release".into(),
                run: RunId(4),
                step: None,
                text: "Ship last week's?".into(),
                approved: Some(false),
                note: Some("Add the changelog first.".into()),
            },
        ),
        message(
            114,
            dato(),
            12,
            MessageBody::Question {
                text: "Which branch?".into(),
                options: Vec::new(),
                answer: Some(Answer { text: "main".into(), by: "Mirian".into() }),
            },
        ),
        message(115, Author::System, 13, MessageBody::Notice { text: "Stopped.".into() }),
        message(116, rusa(), 14, MessageBody::Error { text: "Claude Code stopped (exit code 1)".into() }),
        message(117, dato(), 17, MessageBody::Agent { text: "Reading the diff".into() }),
        message(
            118,
            dato(),
            18,
            MessageBody::Plan {
                text: "Open group bookings for the autumn".into(),
                steps: vec![
                    rtveli_model::PlanStep {
                        text: "Add a group size to the booking form".into(),
                        status: rtveli_model::StepStatus::Done,
                    },
                    rtveli_model::PlanStep {
                        text: "Check the cellar's capacity".into(),
                        status: rtveli_model::StepStatus::Running,
                    },
                    rtveli_model::PlanStep::new("Write the tests"),
                ],
                state: rtveli_model::PlanState::Approved,
                by: Some("Lela".into()),
            },
        ),
        message(
            119,
            Author::System,
            19,
            MessageBody::Attempts {
                text: "Why is the last tasting refused?".into(),
                attempts: vec![
                    rtveli_model::Attempt {
                        agent: AgentRef { id: RUSA, name: "Rusa".into() },
                        status: rtveli_model::AttemptStatus::Done,
                        answer: Some("Changed `<` to `<=`.".into()),
                        changes: Some(rtveli_model::Changes { files: 1, insertions: 1, deletions: 1 }),
                        spent: Some(Spend {
                            tokens: Tokens { input: 1_000, output: 200, cached: 0 },
                            cost_micros: None,
                        }),
                        start: Some("a1b2c3d".into()),
                    },
                    rtveli_model::Attempt {
                        agent: AgentRef { id: DATO, name: "Dato".into() },
                        status: rtveli_model::AttemptStatus::Running,
                        answer: None,
                        changes: None,
                        spent: None,
                        start: None,
                    },
                ],
                kept: None,
                by: None,
            },
        ),
        message(
            120,
            rusa(),
            25,
            MessageBody::ThreadReport {
                thread: ThreadId(4),
                title: "Fix CSV export".into(),
                summary: "Export now quotes fields with commas.".into(),
                outcome: ThreadOutcome::Done,
            },
        ),
        message(
            121,
            rusa(),
            26,
            MessageBody::SecretAsk {
                name: "SENTRY_AUTH_TOKEN".into(),
                why: "To read the crash reports for the export bug.".into(),
                exists: false,
                answer: None,
            },
        ),
        message(
            122,
            dato(),
            27,
            MessageBody::SecretAsk {
                name: "OPENAI_API_KEY".into(),
                why: "To summarise the tickets.".into(),
                exists: true,
                answer: Some(rtveli_core::model::SecretAnswer { set: true, kept: true, by: "Mirian".into() }),
            },
        ),
    ]
}

/// The name of each kind of entry. A new kind doesn't compile until it's named here; then add
/// one to [`messages`] and a case to the Swift `MessageBody`.
fn kind(body: &MessageBody) -> &'static str {
    match body {
        MessageBody::User { .. } => "user",
        MessageBody::Agent { .. } => "agent",
        MessageBody::Thought { .. } => "thought",
        MessageBody::Tool(_) => "tool",
        MessageBody::Handoff { .. } => "handoff",
        MessageBody::Checkpoint { .. } => "checkpoint",
        MessageBody::WorkflowStep { .. } => "workflow_step",
        MessageBody::Approval { .. } => "approval",
        MessageBody::Question { .. } => "question",
        MessageBody::SecretAsk { .. } => "secret_ask",
        MessageBody::Plan { .. } => "plan",
        MessageBody::Attempts { .. } => "attempts",
        MessageBody::ThreadReport { .. } => "thread_report",
        MessageBody::Notice { .. } => "notice",
        MessageBody::Error { .. } => "error",
    }
}

const KINDS: [&str; 15] = [
    "user",
    "agent",
    "thought",
    "tool",
    "handoff",
    "checkpoint",
    "workflow_step",
    "approval",
    "question",
    "secret_ask",
    "plan",
    "attempts",
    "thread_report",
    "notice",
    "error",
];

fn complete() -> ChannelMessages {
    ChannelMessages {
        channel: LAUNCH,
        epoch: EPOCH,
        rev: 40,
        complete: true,
        messages: messages(),
        earlier: true,
        thread: None,
    }
}

/// What a client that saw revision 40 gets next: the streamed entry grown, and a new one.
fn changes() -> ChannelMessages {
    ChannelMessages {
        channel: LAUNCH,
        epoch: EPOCH,
        rev: 42,
        complete: false,
        messages: vec![
            message(117, dato(), 17, MessageBody::Agent { text: "Reading the diff. It looks right.".into() }),
            message(130, Author::System, 30, MessageBody::Notice { text: "Dato finished the review.".into() }),
        ],
        earlier: false,
        thread: None,
    }
}

/// The thread Rusa started for the CSV export: its messages, as `GET /api/threads/{id}` sends them.
fn thread_complete() -> ChannelMessages {
    let in_thread = |mut m: Message| {
        m.thread = Some(ThreadId(4));
        m
    };
    ChannelMessages {
        channel: LAUNCH,
        thread: Some(ThreadId(4)),
        epoch: EPOCH,
        rev: 6,
        complete: true,
        messages: vec![
            in_thread(message(
                131,
                rusa(),
                20,
                MessageBody::Agent { text: "Fix the CSV export: quote fields with commas.".into() },
            )),
            in_thread(message(
                132,
                rusa(),
                24,
                MessageBody::Agent { text: "Export now quotes fields with commas.".into() },
            )),
        ],
        earlier: false,
    }
}

fn earlier() -> EarlierMessages {
    EarlierMessages {
        messages: vec![
            message(89, Author::Person(mirian().as_ref()), -30, MessageBody::user("Morning.")),
            message(90, rusa(), -29, MessageBody::Agent { text: "Which test fails?".into() }),
        ],
        more: true,
    }
}

/// The commands a phone sends.
fn commands() -> Vec<Command> {
    vec![
        Command::send(LAUNCH, "@Rusa deploy"),
        Command::Send {
            channel: LAUNCH,
            text: "Here it is.".into(),
            attachments: vec![AttachmentId(9), AttachmentId(10)],
            reply_to: Some(MessageId(107)),
            model: None,
            plan: false,
            thread: None,
        },
        Command::Send {
            channel: LAUNCH,
            text: "@Rusa plan the expiry fix".into(),
            attachments: Vec::new(),
            reply_to: None,
            model: Some("claude-opus-5-5".into()),
            plan: true,
            thread: None,
        },
        Command::SendAttempts {
            channel: LAUNCH,
            text: "Make sign-in faster".into(),
            attachments: vec![AttachmentId(9)],
            agents: vec![RUSA, DATO],
        },
        Command::KeepAttempt { channel: LAUNCH, message: MessageId(119), agent: DATO, merge: true },
        Command::KeepAttempt { channel: LAUNCH, message: MessageId(119), agent: RUSA, merge: false },
        Command::ForkChannel { channel: LAUNCH, message: MessageId(117), name: None },
        Command::EditMessage { channel: LAUNCH, message: MessageId(102), text: "@Rusa fix it".into() },
        Command::MarkRead { channel: LAUNCH, message: MessageId(117), thread: None },
        Command::PinChat { channel: LAUNCH, pinned: true },
        Command::PinChat { channel: ChannelId(3), pinned: false },
        Command::AnswerPermission { channel: LAUNCH, agent: RUSA, option_id: Some("allow".into()), thread: None },
        Command::AnswerPermission { channel: LAUNCH, agent: RUSA, option_id: None, thread: None },
        Command::AddPermissionRule { agent: Some(RUSA), pattern: "Run `cargo test`".into(), allow: true },
        Command::AllowSite { channel: LAUNCH, agent: RUSA, site: "example.com".into(), allow: true, always: false },
        Command::AnswerApproval {
            run: RunId(5),
            step: Some(StepId(2)),
            approve: false,
            note: Some("Add the changelog first.".into()),
        },
        Command::AnswerQuestion { channel: LAUNCH, message: MessageId(112), answer: "Squash".into() },
        Command::Cancel { channel: LAUNCH },
        Command::CancelQueued { channel: LAUNCH, item: rtveli_core::WorkId(7), thread: None },
        Command::MoveQueued { channel: LAUNCH, item: rtveli_core::WorkId(7), up: true, thread: None },
        Command::RunQueuedNow { channel: LAUNCH, item: rtveli_core::WorkId(7), thread: None },
        Command::SteerQueued { channel: LAUNCH, item: rtveli_core::WorkId(7), thread: None },
        Command::Steer {
            channel: LAUNCH,
            text: "Use the staging database".into(),
            attachments: Vec::new(),
            reply_to: None,
            thread: None,
        },
        Command::AskSideQuestion {
            channel: LAUNCH,
            agent: RUSA,
            text: "Which test failed first?".into(),
            thread: None,
        },
        Command::StopSideQuestion { agent: RUSA },
        Command::DismissSideQuestion { agent: RUSA },
        Command::PauseAgent { agent: EKA, paused: true },
        Command::CompactAgent { channel: LAUNCH, agent: RUSA, thread: None },
        Command::CompactAgent { channel: LAUNCH, agent: RUSA, thread: Some(ThreadId(4)) },
        Command::AnswerPlan { channel: LAUNCH, message: MessageId(118), answer: rtveli_core::PlanAnswer::Approve },
        Command::AnswerPlan {
            channel: LAUNCH,
            message: MessageId(118),
            answer: rtveli_core::PlanAnswer::Edit { note: "Ask about deposits first".into() },
        },
        Command::AnswerPlan { channel: LAUNCH, message: MessageId(118), answer: rtveli_core::PlanAnswer::Discard },
        Command::RestartAgent { agent: EKA, channel: ChannelId(4), thread: None },
        Command::ContinueOnce { agent: EKA },
        Command::StopAll,
        // Threads: started from a message, or from the composer; written in, and looked after.
        Command::StartThread {
            channel: LAUNCH,
            parent: Some(MessageId(117)),
            agent: Some(DATO),
            text: "Check the other bookings too".into(),
            attachments: Vec::new(),
        },
        Command::StartThread {
            channel: LAUNCH,
            parent: None,
            agent: None,
            text: "@Rusa fix the CSV export".into(),
            attachments: vec![AttachmentId(9)],
        },
        Command::Send {
            channel: LAUNCH,
            text: "Quote the commas too".into(),
            attachments: Vec::new(),
            reply_to: None,
            model: None,
            plan: false,
            thread: Some(ThreadId(4)),
        },
        Command::Steer {
            channel: LAUNCH,
            text: "Skip the empty rows".into(),
            attachments: Vec::new(),
            reply_to: None,
            thread: Some(ThreadId(4)),
        },
        Command::AskSideQuestion {
            channel: LAUNCH,
            agent: RUSA,
            text: "Which rows broke it?".into(),
            thread: Some(ThreadId(4)),
        },
        Command::AnswerPermission {
            channel: LAUNCH,
            agent: RUSA,
            option_id: Some("allow".into()),
            thread: Some(ThreadId(4)),
        },
        Command::MarkRead { channel: LAUNCH, message: MessageId(132), thread: Some(ThreadId(4)) },
        Command::StopThread { thread: ThreadId(4) },
        Command::RenameThread { thread: ThreadId(4), title: "Fix the CSV export".into() },
        Command::ArchiveThread { thread: ThreadId(4) },
        Command::RestoreThread { thread: ThreadId(4) },
        Command::DeleteThread { thread: ThreadId(4) },
        Command::MergeThread { thread: ThreadId(4) },
        Command::RunWorkflow { workflow: WorkflowId(2), from_step: None },
        Command::RunWorkflow { workflow: WorkflowId(1), from_step: Some(StepId(3)) },
        // The Marketplace's: an agent made from a ready-made one, an app added to an agent, a skill.
        Command::CreateAgent {
            spec: AgentSpec {
                name: "Fixer".into(),
                instructions: "You fix bugs and keep the tests green.".into(),
                provider: Provider::ClaudeCode { model: None },
                folder: PathBuf::from("/srv/rtveli/agents/Fixer"),
                look: Some(Look { shape: Shape::Triangle, color: Swatch::Sky }),
                isolated: true,
                ..AgentSpec::default()
            },
        },
        Command::UpdateAgent {
            agent: RUSA,
            spec: AgentSpec {
                name: "Rusa".into(),
                instructions: "You fix failing tests.".into(),
                provider: Provider::OpenAi {
                    base_url: "https://api.example.com/v1".into(),
                    model: "gpt-5".into(),
                    api_key_env: Some("EXAMPLE_KEY".into()),
                },
                folder: PathBuf::from("/srv/rtveli/agents/Rusa"),
                fallback: Some(Provider::Codex { model: Some("gpt-5-codex".into()) }),
                effort: Some(Effort::High),
                mcp_servers: vec![
                    McpServerSpec::new("git", "uvx mcp-server-git"),
                    McpServerSpec::new("fetch", "uvx mcp-server-fetch"),
                    McpServerSpec {
                        name: "github".into(),
                        source: "https://api.githubcopilot.com/mcp/".into(),
                        headers: vec![rtveli_core::model::McpHeader {
                            name: "Authorization".into(),
                            value: "Bearer ${GITHUB_TOKEN}".into(),
                        }],
                    },
                ],
                needs_review: true,
                plan_first: true,
                browser: true,
                browse: true,
                isolated: true,
                access: rtveli_core::model::Access::WorkspaceOnly,
                asked_by: rtveli_core::model::AskedBy::Owners,
                ..AgentSpec::default()
            },
        },
        Command::UpdateChannel {
            channel: LAUNCH,
            spec: ChannelSpec {
                name: "launch".into(),
                topic: "Ship v2 by Friday".into(),
                members: vec![RUSA, DATO],
                lead: Some(DATO),
            },
        },
        Command::CreateSkill {
            spec: SkillSpec {
                name: "review".into(),
                description: "Review changes for bugs and risks".into(),
                text: "Review the changes named below.".into(),
            },
        },
        Command::SetSecret {
            name: "GITHUB_TOKEN".into(),
            value: rtveli_core::model::SecretValue::new("ghp_example_not_a_real_token"),
            scope: rtveli_core::model::SecretScope::Agents(vec![RUSA, DATO]),
        },
        Command::ScopeSecret { secret: rtveli_core::model::SecretId(1), scope: rtveli_core::model::SecretScope::All },
        Command::RenameSecret { secret: rtveli_core::model::SecretId(1), name: "GH_TOKEN".into() },
        Command::DeleteSecret { secret: rtveli_core::model::SecretId(2) },
        Command::SaveAccount {
            id: None,
            kind: ProviderKind::ClaudeCode,
            name: "Work".into(),
            sign_in: SignIn::Folder { path: String::new() },
        },
        Command::SaveAccount {
            id: Some(AccountId(3)),
            kind: ProviderKind::Custom,
            name: "Spare".into(),
            sign_in: SignIn::Secret { secret: rtveli_core::model::SecretId(4), variable: Some("POOL_KEY".into()) },
        },
        Command::RemoveAccount { id: AccountId(3) },
        Command::MoveAccount { id: AccountId(2), to: 0 },
        Command::AnswerSecretAsk {
            channel: LAUNCH,
            message: MessageId(121),
            answer: rtveli_core::SecretReply::Set {
                value: rtveli_core::model::SecretValue::new("sntrys_example_not_real"),
                every: true,
                replace: false,
            },
        },
        Command::AnswerSecretAsk { channel: LAUNCH, message: MessageId(122), answer: rtveli_core::SecretReply::Keep },
        Command::AnswerSecretAsk { channel: LAUNCH, message: MessageId(122), answer: rtveli_core::SecretReply::No },
        Command::AddApp {
            app: "context7".into(),
            agents: vec![RUSA],
            secrets: [("CONTEXT7_API_KEY".to_string(), rtveli_core::model::SecretValue::new("ctx7_example_not_real"))]
                .into_iter()
                .collect(),
        },
    ]
}

/// What `/api/usage` answers: two days, a priced and an unpriced part, the stretch before, and
/// both kinds of budget.
fn usage() -> UsageReport {
    let spend = |input, output, cost_micros| Spend { tokens: Tokens { input, output, cached: 0 }, cost_micros };
    let price = ModelPrice { model: "gpt-6-luna".into(), input: 1.25, output: 10.0, cached: None };
    UsageReport {
        days: vec![
            DaySpend { day: "Nov 10".into(), date: "2026-11-10".into(), spend: spend(40_000, 2_000, Some(70_000)) },
            DaySpend {
                day: "Nov 11".into(),
                date: "2026-11-11".into(),
                spend: spend(1_200_000, 60_000, Some(2_100_000)),
            },
        ],
        agents: vec![
            Share { id: Some(RUSA.0), name: "Rusa".into(), spend: spend(1_200_000, 60_000, Some(2_100_000)) },
            Share { id: None, name: "Margaret".into(), spend: spend(40_000, 2_000, None) },
        ],
        channels: vec![Share {
            id: Some(LAUNCH.0),
            name: "harvest".into(),
            spend: spend(1_240_000, 62_000, Some(2_170_000)),
        }],
        models: vec![ModelShare {
            provider: "codex".into(),
            model: "gpt-6-luna".into(),
            spend: spend(1_240_000, 62_000, Some(2_170_000)),
            price: Some(price.clone()),
        }],
        total: spend(1_240_000, 62_000, Some(2_170_000)),
        previous: Some(spend(900_000, 45_000, Some(1_600_000))),
        unpriced: Tokens { input: 40_000, output: 2_000, cached: 0 },
        prices: vec![price],
        budgets: vec![
            BudgetState {
                budget: Budget { agent: None, limit: Limit::Dollars(20_000_000) },
                name: None,
                spent: spend(1_240_000, 62_000, Some(2_170_000)),
            },
            BudgetState {
                budget: Budget { agent: Some(EKA), limit: Limit::Tokens(500_000) },
                name: Some("Eka".into()),
                spent: spend(480_000, 20_000, None),
            },
        ],
    }
}

/// Every outcome. A new one doesn't compile until it's listed here; then add it to the Swift
/// `Outcome` (which keeps what it doesn't know as `other`).
fn outcomes() -> Vec<Outcome> {
    let all = vec![
        Outcome::Done,
        Outcome::AgentCreated(AgentId(7)),
        Outcome::ChannelCreated(ChannelId(8)),
        Outcome::WorkflowCreated(WorkflowId(3)),
        Outcome::WorkflowHook { workflow: WorkflowId(3), token: "9c2e".into() },
        Outcome::RunStarted(RunId(6)),
        Outcome::TaskCreated(TaskId(11)),
        Outcome::HookCreated { hook: HookId(2), token: "4f1d".into() },
        Outcome::Imported { count: 3 },
        Outcome::Sent { to: vec![RUSA, DATO] },
        Outcome::Sent { to: Vec::new() },
        Outcome::ThreadStarted(ThreadId(4)),
        Outcome::AccountSaved(AccountId(2)),
    ];
    for outcome in &all {
        match outcome {
            Outcome::Done
            | Outcome::AgentCreated(_)
            | Outcome::ChannelCreated(_)
            | Outcome::WorkflowCreated(_)
            | Outcome::WorkflowHook { .. }
            | Outcome::RunStarted(_)
            | Outcome::TaskCreated(_)
            | Outcome::HookCreated { .. }
            | Outcome::Imported { .. }
            | Outcome::Sent { .. }
            | Outcome::ThreadStarted(_)
            | Outcome::AccountSaved(_) => {}
        }
    }
    all
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ios/RtveliKit/Tests/RtveliKitTests/Fixtures")
}

/// Check (or, asked to, write) one file, and that what it holds reads back as what was written.
fn keep<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(name: &str, value: &T) {
    let path = fixtures().join(name);
    let text = serde_json::to_string_pretty(value).unwrap() + "\n";
    if std::env::var_os("RTVELI_UPDATE_FIXTURES").is_some() {
        std::fs::create_dir_all(fixtures()).unwrap();
        std::fs::write(&path, &text).unwrap();
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        kept == text,
        "{name} is out of date: run `RTVELI_UPDATE_FIXTURES=1 cargo test -p rtveli-core --test wire`, then bring \
         the Swift types in ios/RtveliKit up to date"
    );
    assert_eq!(&serde_json::from_str::<T>(&kept).unwrap(), value, "{name} reads back as it was written");
}

#[test]
fn the_ios_apps_fixtures_are_what_a_server_sends() {
    let complete = complete();
    let kinds: Vec<&str> =
        KINDS.into_iter().filter(|k| complete.messages.iter().any(|m| kind(&m.body) == *k)).collect();
    assert_eq!(kinds, KINDS, "every kind of entry is in the fixture");
    for message in &complete.messages {
        assert_eq!(kind(&message.body), message.body.kind());
    }

    keep("snapshot.json", &snapshot());
    keep("channel_complete.json", &complete);
    keep("channel_changes.json", &changes());
    keep("earlier.json", &earlier());
    keep("usage.json", &usage());
    keep("commands.json", &commands());
    keep("outcomes.json", &outcomes());
    keep("thread_complete.json", &thread_complete());
}

#[test]
fn changes_merge_into_what_a_client_holds() {
    let mut held = Vec::new();
    complete().merge_into(&mut held, 300);
    changes().merge_into(&mut held, 300);
    assert_eq!(held.len(), 24);
    assert_eq!(held[17].body.text(), Some("Reading the diff. It looks right."));
    assert_eq!(held[23].id, MessageId(130));
}
