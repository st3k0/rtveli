//! Reviewing an isolated agent's branch: what it changed, and merging it, discarding it or
//! opening a pull request for it. Discarding and opening a pull request ask first.

use rtveli_core::Command;
use rtveli_core::model::{AgentId, FileEdit};

use super::{App, Followup, Pane};

/// What the Changes pane shows.
pub struct ChangesView {
    pub agent: AgentId,
    /// The branch's files, or why they couldn't be read.
    pub files: Result<Vec<FileEdit>, String>,
    /// The action waiting for a second press.
    pub confirm: Option<BranchAction>,
    /// The last action's error ("These files changed on both sides: …").
    pub error: Option<String>,
    /// Whether that error was a conflict, which the agent can resolve by rebasing.
    pub conflict: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BranchAction {
    Merge,
    Discard,
    PullRequest,
}

impl App {
    pub fn open_changes(&mut self, agent: AgentId) {
        let files = self.core.changes(agent).map_err(|e| e.to_string());
        self.changes = Some(ChangesView { agent, files, confirm: None, error: None, conflict: false });
        self.review_note = rune::TextEdit::default();
        self.pane = Pane::Changes;
        self.error = None;
    }

    /// Read the branch again (after an action, or when the agent worked on).
    pub fn refresh_changes(&mut self) {
        if let Some(agent) = self.changes.as_ref().map(|c| c.agent) {
            let files = self.core.changes(agent).map_err(|e| e.to_string());
            if let Some(view) = &mut self.changes {
                view.files = files;
            }
        }
    }

    /// Merge at once; discarding and opening a pull request take a second press.
    pub fn branch_action(&mut self, action: BranchAction) {
        let Some(view) = &mut self.changes else { return };
        if action != BranchAction::Merge && view.confirm != Some(action) {
            view.confirm = Some(action);
            return;
        }
        let agent = view.agent;
        view.confirm = None;
        let command = match action {
            BranchAction::Merge => Command::MergeBranch { agent },
            BranchAction::Discard => Command::DiscardBranch { agent },
            BranchAction::PullRequest => Command::OpenPullRequest { agent },
        };
        let result = self.core.execute(command);
        if let Some(view) = &mut self.changes {
            view.conflict = result.as_ref().is_err_and(is_conflict);
            view.error = result.err().map(|e| e.to_string());
        }
        self.refresh_changes();
    }

    /// Approve the branch as it is, or ask for changes with the note.
    pub fn review_branch(&mut self, approve: bool) {
        let Some(agent) = self.changes.as_ref().map(|c| c.agent) else { return };
        let note = self.review_note.text.trim().to_string();
        match self.core.execute(Command::ReviewBranch { agent, approve, note }) {
            Ok(_) => {
                self.review_note = rune::TextEdit::default();
                if let Some(view) = &mut self.changes {
                    view.error = None;
                }
            }
            Err(e) => {
                if let Some(view) = &mut self.changes {
                    view.error = Some(e.to_string());
                }
            }
        }
        self.refresh_changes();
    }

    /// The first press asks; the second takes the agent's branch back to the checkpoint.
    pub fn restore_checkpoint(&mut self, message: rtveli_core::model::MessageId, agent: AgentId, commit: String) {
        if self.confirm_restore != Some(message) {
            self.confirm_restore = Some(message);
            return;
        }
        self.confirm_restore = None;
        if let Err(e) = self.core.execute(Command::RestoreCheckpoint { agent, commit }) {
            self.error = Some(e.to_string());
        }
    }

    pub fn cancel_branch_action(&mut self) {
        if let Some(view) = &mut self.changes {
            view.confirm = None;
        }
    }

    /// After a conflict: ask the agent to rebase onto its base and resolve it, in its chat.
    pub fn ask_to_rebase(&mut self) {
        let Some(view) = &self.changes else { return };
        let agent = view.agent;
        let Some(channel) = self.core.direct_channel(agent) else { return };
        let base = self.core.branch_of(agent).map_or_else(|| "main".to_string(), |b| b.base);
        let conflict = view.error.clone().unwrap_or_default();
        let text = format!(
            "Your branch conflicts with {base}. {conflict} Rebase onto {base} (`git rebase {base}`), resolve the \
             conflicts keeping both changes' intent, run the tests, and tell me when it's done."
        );
        self.open_channel(channel);
        self.post(Command::send(channel, text.clone()), Followup::Send { channel, text, attachments: Vec::new() });
    }
}

/// Whether a merge failed on a conflict: a git error here, or a server's words for one.
pub(super) fn is_conflict(error: &rtveli_core::CoreError) -> bool {
    use rtveli_core::git::GitError;
    matches!(error, rtveli_core::CoreError::Git(GitError::Conflict(_)))
        || error.to_string().starts_with("These files changed on both sides")
}
