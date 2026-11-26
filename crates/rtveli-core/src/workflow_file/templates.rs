//! The ready-made workflows a new one can start from. Each is a [`WorkflowFile`] whose agents are
//! roles (Writer, Reviewer, Developer): slots someone fills with the channel's agents, as for an
//! imported file. Their steps run in a straight line, so they're easy to read and to change.

use rtveli_model::{GitHubEvent, Next, Schedule, StepId, Trigger, Weekday};
use serde::{Deserialize, Serialize};

use super::{FILE_VERSION, FileStep, FileStepKind, WorkflowFile};

/// A ready-made workflow: an id clients key it by, what it's called and does, and its file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Template {
    /// Stable, for keys: `weekly-notes`.
    pub id: String,
    pub title: String,
    /// One line saying what it does.
    pub description: String,
    pub file: WorkflowFile,
}

/// The templates, in the order a chooser shows them. A GitHub template's repository is empty:
/// saving it asks for one.
pub fn workflow_templates() -> Vec<Template> {
    let github = |event| Some(Trigger::GitHub { repo: String::new(), event, label: None });
    vec![
        template(
            "weekly-notes",
            "Weekly notes",
            "An agent writes the week's notes, you approve them, it posts them.",
            Some(Trigger::Schedule(Schedule { days: vec![Weekday::Monday], hour: 9, minute: 0 })),
            vec![
                ask("Writer", "Write this week's notes in `notes.md`: what got done, what's next, and anything stuck."),
                approve("Read `notes.md`. Post the notes?"),
                ask("Writer", "Commit `notes.md` and post a one-line summary here."),
            ],
        ),
        template(
            "answer-issues",
            "Answer new issues",
            "An agent drafts a reply to each new issue for you to approve.",
            github(GitHubEvent::IssueOpened),
            vec![
                ask(
                    "Writer",
                    "Read the issue {{trigger.title}} ({{trigger.url}}) and draft a reply here. Don't post it yet.",
                ),
                approve("Post this reply on the issue?"),
                ask("Writer", "Post your reply on {{trigger.url}}."),
            ],
        ),
        template(
            "review-prs",
            "Review each pull request",
            "A reviewer looks at each new pull request and says what it finds.",
            github(GitHubEvent::PullRequestOpened),
            vec![ask(
                "Reviewer",
                "Review the pull request {{trigger.title}} ({{trigger.url}}). Say here what must change, what could, \
                 and what's good.",
            )],
        ),
        template(
            "release",
            "Release",
            "Fix, review, approve, deploy. You start it when you're ready.",
            None,
            vec![
                ask("Developer", "Finish what's left for this release and say what changed."),
                ask("Reviewer", "Review the release's changes. Say what must change before it ships."),
                approve("Ship the release?"),
                ask("Developer", "Deploy the release and post the version here."),
            ],
        ),
    ]
}

fn template(id: &str, title: &str, description: &str, trigger: Option<Trigger>, kinds: Vec<FileStepKind>) -> Template {
    let steps =
        (1..).zip(kinds).map(|(n, kind)| FileStep { id: StepId(n), at: None, kind, next: Next::Following }).collect();
    let file = WorkflowFile {
        rtveli_workflow: FILE_VERSION,
        name: title.to_string(),
        channel: None,
        trigger,
        start_at: None,
        steps,
        trigger_unknown: false,
    };
    Template { id: id.to_string(), title: title.to_string(), description: description.to_string(), file }
}

fn ask(agent: &str, text: &str) -> FileStepKind {
    FileStepKind::Ask { agent: agent.to_string(), text: text.to_string(), on_fail: None }
}

fn approve(text: &str) -> FileStepKind {
    FileStepKind::Approve { text: text.to_string(), on_reject: None }
}
