//! A workflow as a file people share: what Export writes, what Import reads, and the shape the
//! ready-made templates ([`workflow_templates`]) come in.
//!
//! A file is a workflow's spec with agents by name rather than id, its steps numbered 1 to n by
//! the file itself, and nothing that only means something in the workspace it came from: no
//! channel id (just the channel's name, as a hint), no paused state, no webhook address. Each
//! distinct agent name is a [`Slot`] that someone fills with an agent here ([`suggest`] makes a
//! first guess), and [`into_spec`] turns the file and those picks into a spec for
//! `Command::CreateWorkflow`. Nothing here reads or writes files: clients do, so the desktop app
//! and the server share one mapping.

use std::collections::{BTreeMap, HashMap};

use rtveli_model::{
    Agent, AgentId, Channel, ChannelId, ChannelKind, Next, Point, Step, StepId, StepKind, Trigger, WaitFor,
    WorkflowSpec,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod templates;

pub use templates::{Template, workflow_templates};

/// The version of the file's shape this build writes, and the newest it reads.
pub const FILE_VERSION: u32 = 1;

/// What a workflow file's name ends with.
pub const FILE_SUFFIX: &str = ".rtveli-workflow.json";

/// The largest file Import reads. A workflow with hundreds of long steps is far smaller.
pub const MAX_FILE_BYTES: usize = 256 * 1024;

/// The most steps a file may have: more than any workflow a person builds, few enough that
/// checking and drawing it stays quick.
pub const MAX_FILE_STEPS: usize = 200;

/// How far from the canvas's middle a file may place a card, either way; further is brought in.
pub const MAX_FILE_PLACE: i32 = 100_000;

/// A workflow as a file: what [`to_file`] makes and [`from_file`] reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowFile {
    /// The shape's version: [`FILE_VERSION`].
    pub rtveli_workflow: u32,
    pub name: String,
    /// The name of the channel it ran in: a hint for which channel to pick on import.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// What starts it; none for by hand. A webhook carries no address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<Trigger>,
    /// Where the Start card sits on a canvas, if someone placed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_at: Option<Point>,
    pub steps: Vec<FileStep>,
    /// Set by [`from_file`] when the file starts in a way this build doesn't know, which it
    /// reads as by hand, so a client can say so. Never written to a file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trigger_unknown: bool,
}

/// A step in a file: a workflow's [`Step`], with its agent by name and its id and links by the
/// file's own numbers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStep {
    pub id: StepId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Point>,
    #[serde(flatten)]
    pub kind: FileStepKind,
    #[serde(default, skip_serializing_if = "Next::is_following")]
    pub next: Next,
}

/// What a step in a file does: [`StepKind`], with agents by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FileStepKind {
    Ask {
        agent: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_fail: Option<StepId>,
    },
    Approve {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_reject: Option<StepId>,
    },
    Decide {
        agent: String,
        question: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_no: Option<StepId>,
    },
    Wait {
        wait: WaitFor,
    },
    Post {
        text: String,
    },
    Split {
        also: Vec<StepId>,
    },
    Join {},
}

/// The step types a file may have, as written.
const STEP_TYPES: [&str; 7] = ["ask", "approve", "decide", "wait", "post", "split", "join"];

impl FileStepKind {
    /// The agent the step names, if it asks one.
    pub fn agent(&self) -> Option<&str> {
        match self {
            FileStepKind::Ask { agent, .. } | FileStepKind::Decide { agent, .. } => Some(agent),
            FileStepKind::Approve { .. }
            | FileStepKind::Wait { .. }
            | FileStepKind::Post { .. }
            | FileStepKind::Split { .. }
            | FileStepKind::Join {} => None,
        }
    }

    /// Every step it links to besides by `next`: its branch, or a Split's other lines.
    fn links(&self) -> Vec<StepId> {
        match self {
            FileStepKind::Ask { on_fail: Some(id), .. }
            | FileStepKind::Approve { on_reject: Some(id), .. }
            | FileStepKind::Decide { on_no: Some(id), .. } => vec![*id],
            FileStepKind::Split { also } => also.clone(),
            _ => Vec::new(),
        }
    }
}

/// An agent a file names: every step naming it is done by the one agent picked for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    pub name: String,
    /// How many steps name it.
    pub steps: usize,
}

/// Why a workflow couldn't be made into a file, or a file into a workflow.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FileError {
    #[error("This isn't a Rtveli workflow file.")]
    NotAWorkflow,
    #[error("This workflow was saved by a newer Rtveli. Update Rtveli to import it.")]
    Newer,
    #[error("This workflow file is damaged: {0}.")]
    Damaged(Damage),
    #[error("This workflow file has more steps than Rtveli can open ({0}; up to {MAX_FILE_STEPS}).")]
    TooManySteps(usize),
    #[error("This file is too big to be a workflow: workflow files are up to {} KB.", MAX_FILE_BYTES / 1024)]
    TooBig,
    #[error("Step {0} has no agent. Choose one, then export.")]
    NoAgent(usize),
    #[error("Choose an agent for \u{201c}{0}\u{201d}.")]
    NoPick(String),
}

/// What is wrong with a damaged file, for a client to word. `Display` is the English the
/// server sends, which fills "This workflow file is damaged: {why}.". Steps are numbered from 1
/// in the file's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Damage {
    #[error("its version isn't one Rtveli writes")]
    BadVersion,
    #[error("it has no name")]
    NoName,
    #[error("its channel isn't a name")]
    BadChannel,
    #[error("how it starts can't be read")]
    BadTrigger,
    #[error("where its Start card sits can't be read")]
    BadStartAt,
    #[error("it has no steps")]
    NoSteps,
    #[error("step {step} isn't a step")]
    NotAStep { step: usize },
    #[error("step {step} has no type")]
    NoType { step: usize },
    #[error("step {step} is a kind of step this Rtveli doesn't know")]
    UnknownKind { step: usize },
    #[error("step {step} has no id")]
    NoId { step: usize },
    #[error("step {step} has no {what}")]
    Missing { step: usize, what: Part },
    #[error("step {step} can't be read")]
    Unreadable { step: usize },
    #[error("two steps have the id {id}")]
    DuplicateId { id: u32 },
    /// `to` is the file's id the step links to.
    #[error("step {step} goes to a step that isn't in the file")]
    DanglingLink { step: usize, to: u32 },
    /// A Run at once on a line of another one, at `step`.
    #[error("step {step} is a Run at once inside another one")]
    SplitInSplit { step: usize },
}

/// A part of a step a damaged file left out, in a person's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Part {
    #[error("text")]
    Text,
    #[error("question")]
    Question,
    #[error("agent")]
    Agent,
    #[error("time to wait")]
    Wait,
    #[error("lines")]
    Lines,
}

impl Part {
    /// The part a step's JSON field holds, by the field's name.
    fn of_field(field: &str) -> Option<Part> {
        match field {
            "text" => Some(Part::Text),
            "question" => Some(Part::Question),
            "agent" => Some(Part::Agent),
            "wait" => Some(Part::Wait),
            "also" => Some(Part::Lines),
            _ => None,
        }
    }
}

/// Where a workflow made from a file comes from: a template starts as it is, an imported file
/// paused, so someone checks its steps before it starts by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Template,
    Import,
}

/// A workflow as a file. `agents` are the workspace's (only the ones its steps ask are looked
/// up) and `channel` is the name of the channel it runs in. Steps are numbered 1 to n in their
/// order, which is the order every client numbers them.
pub fn to_file<'a>(
    spec: &WorkflowSpec,
    agents: impl IntoIterator<Item = &'a Agent>,
    channel: Option<&str>,
) -> Result<WorkflowFile, FileError> {
    let names: HashMap<AgentId, &str> = agents.into_iter().map(|a| (a.id, a.name())).collect();
    let numbers: HashMap<StepId, StepId> = spec.steps.iter().zip(1..).map(|(step, n)| (step.id, StepId(n))).collect();
    // A link to a step that isn't there (validation keeps them out) becomes 0, which reads as
    // damaged rather than quietly going somewhere else.
    let number = |id: StepId| numbers.get(&id).copied().unwrap_or_default();
    let mut steps = Vec::with_capacity(spec.steps.len());
    for (i, step) in spec.steps.iter().enumerate() {
        let agent = |id: AgentId| names.get(&id).map(|n| n.to_string()).ok_or(FileError::NoAgent(i + 1));
        let kind = match &step.kind {
            StepKind::Ask { agent: id, text, on_fail } => {
                FileStepKind::Ask { agent: agent(*id)?, text: text.clone(), on_fail: on_fail.map(number) }
            }
            StepKind::Approve { text, on_reject } => {
                FileStepKind::Approve { text: text.clone(), on_reject: on_reject.map(number) }
            }
            StepKind::Decide { agent: id, question, on_no } => {
                FileStepKind::Decide { agent: agent(*id)?, question: question.clone(), on_no: on_no.map(number) }
            }
            StepKind::Wait { wait } => FileStepKind::Wait { wait: *wait },
            StepKind::Post { text } => FileStepKind::Post { text: text.clone() },
            StepKind::Split { also } => FileStepKind::Split { also: also.iter().copied().map(number).collect() },
            StepKind::Join {} => FileStepKind::Join {},
        };
        let next = match step.next {
            Next::Step(id) => Next::Step(number(id)),
            other => other,
        };
        steps.push(FileStep { id: number(step.id), at: step.at, kind, next });
    }
    Ok(WorkflowFile {
        rtveli_workflow: FILE_VERSION,
        name: spec.name.clone(),
        channel: channel.map(String::from),
        trigger: spec.trigger.clone(),
        start_at: spec.start_at,
        steps,
        trigger_unknown: false,
    })
}

impl WorkflowFile {
    /// The file as people save it: pretty JSON, so it reads and diffs well.
    pub fn to_json(&self) -> String {
        // Plain data with string keys: it always serializes.
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Each distinct agent name its steps use, in the order the steps first use them.
    pub fn slots(&self) -> Vec<Slot> {
        let mut slots: Vec<Slot> = Vec::new();
        for name in self.steps.iter().filter_map(|s| s.kind.agent()) {
            match slots.iter_mut().find(|s| s.name == name) {
                Some(slot) => slot.steps += 1,
                None => slots.push(Slot { name: name.to_string(), steps: 1 }),
            }
        }
        slots
    }
}

/// Read a workflow file, up to [`MAX_FILE_BYTES`] and [`MAX_FILE_STEPS`]. Whatever isn't JSON
/// with a `rtveli_workflow` version isn't one; a file from a newer version is refused; a
/// version 1 file that is missing something, links to a step it doesn't have, has a kind of step
/// this build doesn't know or a Run at once inside another is damaged, and the [`Damage`] says
/// where. Cards placed further than [`MAX_FILE_PLACE`] out are brought in. A trigger this build doesn't know reads as by hand, with
/// [`WorkflowFile::trigger_unknown`] set.
pub fn from_file(text: &str) -> Result<WorkflowFile, FileError> {
    if text.len() > MAX_FILE_BYTES {
        return Err(FileError::TooBig);
    }
    let damaged = FileError::Damaged;
    let value: Value = serde_json::from_str(text).map_err(|_| FileError::NotAWorkflow)?;
    let object = value.as_object().ok_or(FileError::NotAWorkflow)?;
    let version = object.get("rtveli_workflow").ok_or(FileError::NotAWorkflow)?;
    match version.as_u64() {
        Some(v) if v > u64::from(FILE_VERSION) => return Err(FileError::Newer),
        Some(v) if v >= 1 => {}
        _ => return Err(damaged(Damage::BadVersion)),
    }
    let name = match object.get("name") {
        Some(Value::String(name)) => name.clone(),
        _ => return Err(damaged(Damage::NoName)),
    };
    let channel = match object.get("channel") {
        None | Some(Value::Null) => None,
        Some(Value::String(channel)) => Some(channel.clone()),
        Some(_) => return Err(damaged(Damage::BadChannel)),
    };
    let mut trigger = match object.get("trigger") {
        None | Some(Value::Null) => None,
        Some(trigger) => Some(Trigger::deserialize(trigger).map_err(|_| damaged(Damage::BadTrigger))?),
    };
    let trigger_unknown = trigger == Some(Trigger::Unknown);
    if trigger_unknown {
        trigger = None;
    }
    let start_at = match object.get("start_at") {
        None | Some(Value::Null) => None,
        Some(at) => Some(within_reach(Point::deserialize(at).map_err(|_| damaged(Damage::BadStartAt))?)),
    };
    let Some(Value::Array(raw_steps)) = object.get("steps") else { return Err(damaged(Damage::NoSteps)) };
    if raw_steps.is_empty() {
        return Err(damaged(Damage::NoSteps));
    }
    if raw_steps.len() > MAX_FILE_STEPS {
        return Err(FileError::TooManySteps(raw_steps.len()));
    }
    let steps = raw_steps.iter().enumerate().map(|(i, raw)| read_step(i + 1, raw)).collect::<Result<Vec<_>, _>>()?;
    check_links(&steps)?;
    check_no_split_in_split(&steps)?;
    Ok(WorkflowFile { rtveli_workflow: FILE_VERSION, name, channel, trigger, start_at, steps, trigger_unknown })
}

/// The step at `number` (from 1) in a file, or why it's damaged.
fn read_step(number: usize, raw: &Value) -> Result<FileStep, FileError> {
    let step = number;
    let damaged = FileError::Damaged;
    let Some(object) = raw.as_object() else { return Err(damaged(Damage::NotAStep { step })) };
    match object.get("type").and_then(Value::as_str) {
        None => return Err(damaged(Damage::NoType { step })),
        Some(kind) if !STEP_TYPES.contains(&kind) => return Err(damaged(Damage::UnknownKind { step })),
        Some(_) => {}
    }
    let mut read = FileStep::deserialize(raw).map_err(|e| {
        // serde says which field was missing only in its message.
        let message = e.to_string();
        match message.strip_prefix("missing field `").and_then(|rest| rest.split('`').next()) {
            Some("id") => damaged(Damage::NoId { step }),
            Some(field) => match Part::of_field(field) {
                Some(what) => damaged(Damage::Missing { step, what }),
                None => damaged(Damage::Unreadable { step }),
            },
            None => damaged(Damage::Unreadable { step }),
        }
    })?;
    if read.id == StepId::default() {
        return Err(damaged(Damage::NoId { step }));
    }
    if read.kind.agent().is_some_and(|a| a.trim().is_empty()) {
        return Err(damaged(Damage::Missing { step, what: Part::Agent }));
    }
    read.at = read.at.map(within_reach);
    Ok(read)
}

/// Every step has its own id, and every link goes to a step in the file.
fn check_links(steps: &[FileStep]) -> Result<(), FileError> {
    let mut ids = std::collections::HashSet::new();
    for step in steps {
        if !ids.insert(step.id) {
            return Err(FileError::Damaged(Damage::DuplicateId { id: step.id.0 }));
        }
    }
    for (i, step) in steps.iter().enumerate() {
        let next = match step.next {
            Next::Step(id) => Some(id),
            Next::Following | Next::End => None,
        };
        if let Some(to) = next.into_iter().chain(step.kind.links()).find(|id| !ids.contains(id)) {
            return Err(FileError::Damaged(Damage::DanglingLink { step: i + 1, to: to.0 }));
        }
    }
    Ok(())
}

/// No Run at once sits on a line of another. Saving refuses one too, but laying a file's steps
/// out goes into every Run at once it meets, so a file can't nest them deeply on the way there.
/// Each line is followed by `next` and branches up to a Wait for all, without recursing.
fn check_no_split_in_split(steps: &[FileStep]) -> Result<(), FileError> {
    let place: HashMap<StepId, usize> = steps.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
    let goes = |i: usize| -> Vec<usize> {
        let step = &steps[i];
        let next = match step.next {
            Next::Following => (i + 1 < steps.len()).then_some(i + 1),
            Next::End => None,
            Next::Step(id) => place.get(&id).copied(),
        };
        let branch = match &step.kind {
            FileStepKind::Split { .. } => None,
            kind => kind.links().first().and_then(|id| place.get(id).copied()),
        };
        next.into_iter().chain(branch).collect()
    };
    for (split, step) in steps.iter().enumerate() {
        let FileStepKind::Split { also } = &step.kind else { continue };
        let starts = goes(split).into_iter().chain(also.iter().filter_map(|id| place.get(id).copied()));
        let mut seen = vec![false; steps.len()];
        let mut to_visit: Vec<usize> = starts.collect();
        while let Some(i) = to_visit.pop() {
            // A line leading back to its own Run at once is for saving to refuse, in its words.
            if i == split || std::mem::replace(&mut seen[i], true) {
                continue;
            }
            match steps[i].kind {
                FileStepKind::Join {} => {}
                FileStepKind::Split { .. } => return Err(FileError::Damaged(Damage::SplitInSplit { step: i + 1 })),
                _ => to_visit.extend(goes(i)),
            }
        }
    }
    Ok(())
}

/// A place brought within [`MAX_FILE_PLACE`] of the canvas's middle.
fn within_reach(at: Point) -> Point {
    let near = |n: i32| n.clamp(-MAX_FILE_PLACE, MAX_FILE_PLACE);
    Point { x: near(at.x), y: near(at.y) }
}

/// A first pick for each slot from the channel's agents (`members`): the agent with the slot's
/// name, ignoring case; otherwise the channel's only agent; otherwise nobody, for the person to
/// choose.
pub fn suggest<'a>(slots: &[Slot], members: impl IntoIterator<Item = &'a Agent>) -> Vec<Option<AgentId>> {
    let members: Vec<&Agent> = members.into_iter().collect();
    let only = match members.as_slice() {
        [one] => Some(one.id),
        _ => None,
    };
    slots
        .iter()
        .map(|slot| {
            let wanted = slot.name.trim().to_lowercase();
            members.iter().find(|a| a.name().to_lowercase() == wanted).map(|a| a.id).or(only)
        })
        .collect()
}

/// The agents of `channel` among `agents`, in the channel's order: what [`suggest`] picks from.
pub fn members_of<'a>(channel: &Channel, agents: &'a [Agent]) -> Vec<&'a Agent> {
    channel.spec.members.iter().filter_map(|id| agents.iter().find(|a| a.id == *id)).collect()
}

/// The group channel the file's channel hint names, ignoring case, if there is one.
pub fn hinted_channel<'a>(file: &WorkflowFile, channels: impl IntoIterator<Item = &'a Channel>) -> Option<ChannelId> {
    let hint = file.channel.as_deref()?.trim().to_lowercase();
    channels.into_iter().find(|c| c.kind == ChannelKind::Group && c.name().to_lowercase() == hint).map(|c| c.id)
}

/// A spec for `Command::CreateWorkflow` from a file, with each slot's agent from `picks` (by
/// the slot's name) and to run in `channel`. The steps keep the file's ids, links and places.
/// An import starts paused, a template not. Whether the agents are in the channel, and the
/// rest of a workflow's checks, are the core's when it's saved.
pub fn into_spec(
    file: &WorkflowFile,
    picks: &BTreeMap<String, AgentId>,
    channel: ChannelId,
    origin: Origin,
) -> Result<WorkflowSpec, FileError> {
    if let Some(slot) = file.slots().into_iter().find(|s| !picks.contains_key(&s.name)) {
        return Err(FileError::NoPick(slot.name));
    }
    let agent = |name: &str| picks.get(name).copied().ok_or_else(|| FileError::NoPick(name.to_string()));
    let steps = file
        .steps
        .iter()
        .map(|step| {
            let kind = match &step.kind {
                FileStepKind::Ask { agent: name, text, on_fail } => {
                    StepKind::Ask { agent: agent(name)?, text: text.clone(), on_fail: *on_fail }
                }
                FileStepKind::Approve { text, on_reject } => {
                    StepKind::Approve { text: text.clone(), on_reject: *on_reject }
                }
                FileStepKind::Decide { agent: name, question, on_no } => {
                    StepKind::Decide { agent: agent(name)?, question: question.clone(), on_no: *on_no }
                }
                FileStepKind::Wait { wait } => StepKind::Wait { wait: *wait },
                FileStepKind::Post { text } => StepKind::Post { text: text.clone() },
                FileStepKind::Split { also } => StepKind::Split { also: also.clone() },
                FileStepKind::Join {} => StepKind::Join {},
            };
            Ok(Step { id: step.id, at: step.at, kind, next: step.next })
        })
        .collect::<Result<Vec<_>, FileError>>()?;
    Ok(WorkflowSpec {
        name: file.name.clone(),
        channel,
        trigger: file.trigger.clone(),
        steps,
        enabled: origin == Origin::Template,
        start_at: file.start_at,
    })
}

/// The name to save a workflow's file under: its name in lower case, spaces as `-`, without
/// what a file name can't hold, then [`FILE_SUFFIX`]. A name with nothing left is `workflow`.
pub fn file_name(name: &str) -> String {
    let mut slug = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        if c.is_whitespace() || c == '-' {
            if !slug.is_empty() && !slug.ends_with('-') {
                slug.push('-');
            }
        } else if !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '.') {
            slug.push(c);
        }
    }
    let slug = slug.trim_end_matches('-');
    let slug = if slug.is_empty() { "workflow" } else { slug };
    format!("{slug}{FILE_SUFFIX}")
}

#[cfg(test)]
mod tests;
