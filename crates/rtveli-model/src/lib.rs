//! Rtveli's domain types, shared by every crate and, later, every client (web, phone).
//!
//! Plain data with serde derives and validation, and no I/O, so they can cross a process or
//! network boundary unchanged.

mod account;
mod activity;
mod agent;
mod catalog;
mod channel;
mod look;
mod memory;
mod mention;
mod message;
mod permission;
mod person;
mod pull;
mod secret;
mod skill;
mod spend;
mod task;
mod thread;
mod time;
mod workflow;

pub use account::{Account, AccountEnv, AccountError, AccountId, SignIn, SignInCommand};
pub use activity::{Activity, ActivityId, ActivityKind, activity_csv};
pub use agent::{
    Access, Agent, AgentId, AgentSpec, AskedBy, Branch, BrowseState, BrowseStep, CheckState, McpHeader, McpServerSpec,
    ModelOption, Provider, ProviderCheck, ProviderKind, Review, SpecError, UsageWindow, fill_secrets, secret_refs,
};
pub use catalog::{AppSecrets, Catalog, CatalogAgent, CatalogApp, CatalogSkill};
pub use channel::{Channel, ChannelError, ChannelId, ChannelKind, ChannelSpec, MAX_CHANNEL_NAME_LEN};
pub use look::{Effort, Look, Shape, Swatch};
pub use memory::{Memory, MemoryError, MemoryId, memory_text};
pub use mention::{MENTION_ALL, file_mentions, mentions};
pub use message::{
    AgentRef, Answer, Attachment, AttachmentId, Attempt, AttemptStatus, Author, Changes, FileEdit, Message,
    MessageBody, MessageId, PlanState, PlanStep, Reply, SearchHit, SecretAnswer, StepStatus, ToolCall, ToolStatus,
};
pub use permission::{PermissionKind, PermissionOption, PermissionRequest, PermissionRule, RequestId, RuleId};
pub use person::{MAX_PERSON_NAME_LEN, Person, PersonError, PersonId, PersonRef, Role, validate_person_name};
pub use pull::{Checks, PullReport, PullRequest, PullState, pull_number};
pub use secret::{GoneSecret, Redactor, Secret, SecretError, SecretId, SecretScope, SecretValue};
pub use skill::{Skill, SkillError, SkillId, SkillSpec, skill_call};
pub use spend::{
    Budget, BudgetState, DaySpend, Limit, ModelPrice, ModelShare, Share, Spend, Tokens, UsageRange, UsageReport,
    count_label, dollars,
};
pub use task::{Hook, HookId, HookSpec, Task, TaskError, TaskId, TaskSpec, TaskStatus, task_from_payload};
pub use thread::{ChatThread, ThreadId, ThreadOutcome, ThreadState};
pub use time::Timestamp;
pub use workflow::{
    DELIVERIES_KEPT, Delivery, DeliveryOutcome, GITHUB_FIELDS, GitHubEvent, GitHubItemFields, GitHubWatch,
    IgnoreReason, MAX_DELIVERY_BYTES, MAX_FIELD_CHARS, MAX_FIELDS, MAX_FIELDS_CHARS, MAX_LABEL_LEN, MAX_LINES,
    MAX_WAIT_MINUTES, MAX_WORKFLOW_NAME_LEN, Next, Point, RUN_FIELDS, Run, RunId, RunStatus, RunStep, RunTrigger,
    Schedule, Step, StepId, StepKind, StepOutcome, Thread, ThreadStatus, Trigger, TriggerEvent, WaitFor, WatchProblem,
    Weekday, Workflow, WorkflowError, WorkflowId, WorkflowSpec, event_from_payload, field_names, fill_fields,
    fill_fields_quoted, github_fields, is_repo_name, line_letter,
};
