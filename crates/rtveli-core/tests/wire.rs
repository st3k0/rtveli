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
use rtveli_core::model::{
    Agent, AgentId, AgentRef, AgentSpec, Answer, Attachment, AttachmentId, Author, Budget, BudgetState, Channel,
    ChannelId, ChannelKind, ChannelSpec, DaySpend, FileEdit, HookId, Limit, Look, Message, MessageBody, MessageId,
    ModelOption, ModelPrice, ModelShare, PermissionKind, PermissionOption, PermissionRequest, Person, PersonId,
    Provider, ProviderKind, Reply, RequestId, Role, Run, RunId, RunStatus, RunTrigger, Schedule, Shape, Share, Skill,
    SkillId, SkillSpec, Spend, Step, Swatch, TaskId, Timestamp, Tokens, ToolCall, ToolStatus, UsageReport, UsageWindow,
    Weekday, Workflow, WorkflowId, WorkflowSpec,
};
use rtveli_core::{
    AgentState, Asking, BranchState, ChannelMessages, ChannelState, Command, EarlierMessages, Need, Outcome, Preview,
    ProviderModels, ProviderUsage, SessionState, Snapshot, Status, Usage, WorkflowState,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// 11 November 2025, 10:00 UTC.
const T0: i64 = 1_762_855_200_000;
/// A run of the core, as random as a real one: above what a signed 64-bit number (or a
/// JavaScript number) holds.
const EPOCH: u64 = 17_293_822_569_102_704_642;

const ADA: AgentId = AgentId(1);
const LINUS: AgentId = AgentId(2);
const GRACE: AgentId = AgentId(3);
const LAUNCH: ChannelId = ChannelId(1);

fn at(minutes: i64) -> Timestamp {
    Timestamp(T0 + minutes * 60_000)
}

fn ada() -> Author {
    Author::Agent(AgentRef { id: ADA, name: "Ada".into() })
}

fn linus() -> Author {
    Author::Agent(AgentRef { id: LINUS, name: "Linus".into() })
}

fn mirian() -> Person {
    Person { id: PersonId(1), name: "Mirian".into(), role: Role::Owner }
}

fn nino() -> Person {
    Person { id: PersonId(2), name: "Nino".into(), role: Role::Member }
}

fn message(id: i64, author: Author, minutes: i64, body: MessageBody) -> Message {
    Message { id: MessageId(id), channel: LAUNCH, author, at: at(minutes), body, spent: None }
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
    AgentState {
        role: agent.role().to_string(),
        runs_on: agent.spec.provider.describe(),
        on_fallback: false,
        status,
        direct_channel: Some(ChannelId(direct)),
        face: agent.look(),
        branch: None,
        held: None,
        agent,
    }
}

fn session(agent: AgentId, status: Status, queued: usize, streaming: bool) -> SessionState {
    SessionState { agent, status, queued, usage: None, streaming }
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
    let mut ada_state = agent_state(
        agent(
            ADA,
            "Ada",
            "You fix failing tests.\nKeep changes small.",
            Provider::ClaudeCode { model: Some("claude-sonnet-4-5".into()) },
            None,
        ),
        Status::Working,
        2,
    );
    ada_state.branch = Some(BranchState {
        name: "rtveli/ada".into(),
        base: "main".into(),
        changes: DiffStat { files: 2, insertions: 12, deletions: 3 },
        needs_review: false,
        review: None,
        pull_request: None,
    });
    let linus_state = agent_state(
        agent(
            LINUS,
            "Linus",
            "You review changes.",
            Provider::Codex { model: None },
            Some(Look { shape: Shape::Gem, color: Swatch::Teal }),
        ),
        Status::Idle,
        3,
    );
    let mut grace_state = agent_state(
        agent(GRACE, "Grace", "You write the docs.", Provider::Ollama { model: "llama3.2".into() }, None),
        Status::Stopped,
        4,
    );
    grace_state.held = Some("Grace reached today's budget.".into());

    let launch = ChannelState {
        channel: Channel {
            id: LAUNCH,
            kind: ChannelKind::Group,
            spec: ChannelSpec {
                name: "launch".into(),
                topic: "Ship v2".into(),
                members: vec![ADA, LINUS],
                lead: Some(ADA),
            },
        },
        sessions: vec![
            SessionState {
                agent: ADA,
                status: Status::Working,
                queued: 1,
                usage: Some(Usage { used: 41_200, size: 200_000 }),
                streaming: false,
            },
            session(LINUS, Status::Ready, 0, true),
        ],
        permissions: vec![Asking {
            agent: ADA,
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
            },
        }],
        streaming: vec![MessageId(117)],
        asking: true,
        preview: Some(Preview { author: linus(), text: "Reading the diff".into(), at: at(17) }),
        unread: 2,
    };

    let release = Workflow {
        id: WorkflowId(1),
        spec: WorkflowSpec {
            name: "Release".into(),
            channel: LAUNCH,
            schedule: None,
            steps: vec![
                Step::Ask { agent: ADA, text: "Run the release checks.".into() },
                Step::Approve { text: "Ship it?".into() },
            ],
            enabled: true,
        },
    };
    let report = Workflow {
        id: WorkflowId(2),
        spec: WorkflowSpec {
            name: "Weekly report".into(),
            channel: LAUNCH,
            schedule: Some(Schedule { days: vec![Weekday::Monday], hour: 9, minute: 0 }),
            steps: vec![Step::Ask { agent: GRACE, text: "Write the weekly report.".into() }],
            enabled: true,
        },
    };

    // One of each kind of thing that waits for a person.
    let needs = vec![
        Need::Permission { channel: LAUNCH, agent: ADA, request: launch.permissions[0].request.clone() },
        Need::Question {
            channel: LAUNCH,
            agent: Some(LINUS),
            message: MessageId(112),
            text: "Squash the commits?".into(),
            options: vec!["Squash".into(), "Keep them".into()],
        },
        Need::Approval {
            channel: LAUNCH,
            workflow: WorkflowId(1),
            run: RunId(5),
            name: "Release".into(),
            text: "Ship it?".into(),
        },
        Need::Held { agent: GRACE, reason: "Grace reached today's budget.".into() },
        Need::Checks {
            agent: ADA,
            number: 12,
            url: "https://github.com/acme/app/pull/12".into(),
            failing: vec!["test".into()],
        },
        Need::Review { task: TaskId(3), title: "Fix the sign-in test".into(), agent: Some(ADA) },
    ];

    Snapshot {
        me: Some(mirian()),
        people: vec![mirian(), nino()],
        agents: vec![ada_state, linus_state, grace_state],
        channels: vec![
            launch,
            direct(2, ADA, "Ada", Status::Idle),
            direct(3, LINUS, "Linus", Status::Idle),
            direct(4, GRACE, "Grace", Status::Stopped),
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
                    started_at: at(9),
                    finished_at: None,
                }),
                last_run: None,
                next_run_at: None,
                schedule_text: None,
                next_run_text: None,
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
                    started_at: at(-60),
                    finished_at: Some(at(-55)),
                }),
                next_run_at: Some(at(7 * 24 * 60)),
                schedule_text: Some("Mondays at 09:00".into()),
                next_run_text: Some("Mon 17 Nov 09:00".into()),
            },
        ],
        models: vec![ProviderModels {
            kind: ProviderKind::Codex,
            models: vec![ModelOption { id: "gpt-6-luna".into(), name: "GPT-6-Luna".into() }],
        }],
        plan_usage: vec![ProviderUsage {
            kind: ProviderKind::ClaudeCode,
            windows: vec![UsageWindow { label: "5-hour".into(), used_percent: 42.5, resets_at: Some(at(120)) }],
        }],
        loading_models: vec![ProviderKind::Gemini],
        checks: Vec::new(),
        checking: Vec::new(),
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
        needs,
        agents_folder: PathBuf::from("/srv/rtveli/agents"),
        busy: true,
        desktop: false,
    }
}

/// Every kind of entry a channel holds.
fn messages() -> Vec<Message> {
    let mut spent = message(
        107,
        ada(),
        6,
        MessageBody::Agent {
            text: "Fixed. The expiry check was off by one:\n\n```rust\nif now >= expires_at {\n```\n\n- `src/session.rs`\n- **one** test".into(),
        },
    );
    spent.spent =
        Some(Spend { tokens: Tokens { input: 12_400, output: 380, cached: 9_000 }, cost_micros: Some(31_000) });
    vec![
        message(
            100,
            Author::Person(nino().as_ref()),
            0,
            MessageBody::User {
                text: "Here's the failing log.".into(),
                attachments: vec![Attachment {
                    id: AttachmentId(9),
                    name: "sign-in.png".into(),
                    size: 245_760,
                    path: PathBuf::from("/srv/rtveli/attachments/9-sign-in.png"),
                }],
                reply_to: Some(Reply {
                    message: MessageId(90),
                    author: "Ada".into(),
                    text: "Which test fails?".into(),
                }),
                edited: Some(at(1)),
            },
        ),
        message(101, Author::User, 1, MessageBody::user("Typed at the computer.")),
        message(
            102,
            Author::Person(mirian().as_ref()),
            2,
            MessageBody::user("@Ada fix the failing sign-in test, then get Linus to review"),
        ),
        message(103, ada(), 3, MessageBody::Thought { text: "The expiry check looks off by one.".into() }),
        message(
            104,
            ada(),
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
            ada(),
            4,
            MessageBody::Tool(ToolCall {
                call_id: "t2".into(),
                title: "Edit src/session.rs".into(),
                kind: "edit".into(),
                status: ToolStatus::Completed,
                edits: vec![
                    FileEdit::texts(
                        "/srv/rtveli/agents/Ada/src/session.rs",
                        Some("if now > expires_at {\n    expire();\n}\n"),
                        "if now >= expires_at {\n    expire();\n}\n",
                    ),
                    FileEdit::texts("/srv/rtveli/agents/Ada/notes.md", None, "Off by one.\n"),
                    FileEdit::patch(
                        "/srv/rtveli/agents/Ada/tests/sign_in.rs",
                        "--- a/tests/sign_in.rs\n+++ b/tests/sign_in.rs\n@@ -1,3 +1,3 @@\n fn expires() {\n-    wait(1);\n+    wait(2);\n }\n",
                    ),
                ],
                input: None,
                output: None,
            }),
        ),
        message(
            106,
            ada(),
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
            ada(),
            7,
            MessageBody::Handoff {
                to: AgentRef { id: LINUS, name: "Linus".into() },
                task: "Review the expiry fix.".into(),
                branch: Some("rtveli/ada".into()),
            },
        ),
        message(
            109,
            ada(),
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
                to: AgentRef { id: ADA, name: "Ada".into() },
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
                text: "Ship it?".into(),
                approved: None,
            },
        ),
        message(
            112,
            linus(),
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
                text: "Ship last week's?".into(),
                approved: Some(true),
            },
        ),
        message(
            114,
            linus(),
            12,
            MessageBody::Question {
                text: "Which branch?".into(),
                options: Vec::new(),
                answer: Some(Answer { text: "main".into(), by: "Mirian".into() }),
            },
        ),
        message(115, Author::System, 13, MessageBody::Notice { text: "Stopped.".into() }),
        message(116, ada(), 14, MessageBody::Error { text: "Claude Code stopped (exit code 1)".into() }),
        message(117, linus(), 17, MessageBody::Agent { text: "Reading the diff".into() }),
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
        MessageBody::Notice { .. } => "notice",
        MessageBody::Error { .. } => "error",
    }
}

const KINDS: [&str; 11] = [
    "user",
    "agent",
    "thought",
    "tool",
    "handoff",
    "checkpoint",
    "workflow_step",
    "approval",
    "question",
    "notice",
    "error",
];

fn complete() -> ChannelMessages {
    ChannelMessages { channel: LAUNCH, epoch: EPOCH, rev: 40, complete: true, messages: messages(), earlier: true }
}

/// What a client that saw revision 40 gets next: the streamed entry grown, and a new one.
fn changes() -> ChannelMessages {
    ChannelMessages {
        channel: LAUNCH,
        epoch: EPOCH,
        rev: 42,
        complete: false,
        messages: vec![
            message(117, linus(), 17, MessageBody::Agent { text: "Reading the diff. It looks right.".into() }),
            message(118, Author::System, 18, MessageBody::Notice { text: "Linus finished the review.".into() }),
        ],
        earlier: false,
    }
}

fn earlier() -> EarlierMessages {
    EarlierMessages {
        messages: vec![
            message(89, Author::Person(mirian().as_ref()), -30, MessageBody::user("Morning.")),
            message(90, ada(), -29, MessageBody::Agent { text: "Which test fails?".into() }),
        ],
        more: true,
    }
}

/// The commands a phone sends.
fn commands() -> Vec<Command> {
    vec![
        Command::send(LAUNCH, "@Ada deploy"),
        Command::Send {
            channel: LAUNCH,
            text: "Here it is.".into(),
            attachments: vec![AttachmentId(9), AttachmentId(10)],
            reply_to: Some(MessageId(107)),
        },
        Command::EditMessage { channel: LAUNCH, message: MessageId(102), text: "@Ada fix it".into() },
        Command::MarkRead { channel: LAUNCH, message: MessageId(117) },
        Command::AnswerPermission { channel: LAUNCH, agent: ADA, option_id: Some("allow".into()) },
        Command::AnswerPermission { channel: LAUNCH, agent: ADA, option_id: None },
        Command::AddPermissionRule { agent: Some(ADA), pattern: "Run `cargo test`".into(), allow: true },
        Command::AnswerApproval { run: RunId(5), approve: true },
        Command::AnswerQuestion { channel: LAUNCH, message: MessageId(112), answer: "Squash".into() },
        Command::Cancel { channel: LAUNCH },
        Command::RestartAgent { agent: GRACE, channel: ChannelId(4) },
        Command::ContinueOnce { agent: GRACE },
        Command::StopAll,
        Command::RunWorkflow { workflow: WorkflowId(2) },
    ]
}

/// What `/api/usage` answers: two days, a priced and an unpriced part, and both kinds of budget.
fn usage() -> UsageReport {
    let spend = |input, output, cost_micros| Spend { tokens: Tokens { input, output, cached: 0 }, cost_micros };
    let price = ModelPrice { model: "gpt-6-luna".into(), input: 1.25, output: 10.0, cached: None };
    UsageReport {
        days: vec![
            DaySpend { day: "Nov 10".into(), spend: spend(40_000, 2_000, Some(70_000)) },
            DaySpend { day: "Nov 11".into(), spend: spend(1_200_000, 60_000, Some(2_100_000)) },
        ],
        agents: vec![
            Share { id: Some(ADA.0), name: "Ada".into(), spend: spend(1_200_000, 60_000, Some(2_100_000)) },
            Share { id: None, name: "Margaret".into(), spend: spend(40_000, 2_000, None) },
        ],
        channels: vec![Share {
            id: Some(LAUNCH.0),
            name: "launch".into(),
            spend: spend(1_240_000, 62_000, Some(2_170_000)),
        }],
        models: vec![ModelShare {
            provider: "codex".into(),
            model: "gpt-6-luna".into(),
            spend: spend(1_240_000, 62_000, Some(2_170_000)),
            price: Some(price.clone()),
        }],
        total: spend(1_240_000, 62_000, Some(2_170_000)),
        prices: vec![price],
        budgets: vec![
            BudgetState {
                budget: Budget { agent: None, limit: Limit::Dollars(20_000_000) },
                name: None,
                spent: spend(1_240_000, 62_000, Some(2_170_000)),
            },
            BudgetState {
                budget: Budget { agent: Some(GRACE), limit: Limit::Tokens(500_000) },
                name: Some("Grace".into()),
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
        Outcome::RunStarted(RunId(6)),
        Outcome::TaskCreated(TaskId(11)),
        Outcome::HookCreated { hook: HookId(2), token: "4f1d".into() },
        Outcome::Imported { count: 3 },
        Outcome::Sent { to: vec![ADA, LINUS] },
        Outcome::Sent { to: Vec::new() },
    ];
    for outcome in &all {
        match outcome {
            Outcome::Done
            | Outcome::AgentCreated(_)
            | Outcome::ChannelCreated(_)
            | Outcome::WorkflowCreated(_)
            | Outcome::RunStarted(_)
            | Outcome::TaskCreated(_)
            | Outcome::HookCreated { .. }
            | Outcome::Imported { .. }
            | Outcome::Sent { .. } => {}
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
}

#[test]
fn changes_merge_into_what_a_client_holds() {
    let mut held = Vec::new();
    complete().merge_into(&mut held, 300);
    changes().merge_into(&mut held, 300);
    assert_eq!(held.len(), 19);
    assert_eq!(held[17].body.text(), Some("Reading the diff. It looks right."));
    assert_eq!(held[18].id, MessageId(118));
}
