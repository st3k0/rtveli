//! Isolated agents: each works on a branch of its own (`rtveli/ada`), in a worktree of its own
//! outside the repository, so agents in one repository never touch each other's files or yours.
//! The worktree is made the first time the agent needs it and kept until the agent is deleted.

use std::path::{Path, PathBuf};

use rtveli_model::{Agent, AgentId, Author, Branch, ChannelId, FileEdit, MessageBody, Review, TaskStatus, Timestamp};
use sha2::{Digest, Sha256};

use super::Core;
use crate::command::CoreError;
use crate::git::{self, DiffStat, GitError, Repo, changes_since};

impl Core {
    /// The agent's branch, while it has one.
    pub fn branch(&self, agent: AgentId) -> Option<&Branch> {
        self.branches.get(&agent).map(|(branch, _)| branch)
    }

    /// What the agent's branch has changed since it forked, as of its last turn.
    pub fn branch_changes(&self, agent: AgentId) -> Option<DiffStat> {
        self.branches.get(&agent).map(|(_, stat)| *stat)
    }

    /// Where the agent works now: its worktree when it's isolated in a repository, else its
    /// folder. A worktree that can't be made is said in `channel`, and the agent works in its
    /// folder.
    pub(super) fn workplace(&mut self, agent: &Agent, channel: ChannelId) -> PathBuf {
        let folder = agent.spec.folder.clone();
        if !agent.spec.isolated {
            return folder;
        }
        let Some(repo) = Repo::of(&folder) else { return folder };
        match self.worktree_for(agent, &repo) {
            Ok(tree) => inside(&tree, &repo, &folder),
            Err(e) => {
                tracing::warn!(agent = %agent.id, "no branch of its own: {e}");
                let text = format!("{} works in its folder, not on a branch of its own: {e}", agent.name());
                if let Some(conversation) = self.conversations.get_mut(&(channel, None)) {
                    let _ = conversation.push(&self.store, Author::System, MessageBody::Notice { text });
                }
                folder
            }
        }
    }

    /// Where the agent works now, making nothing: its worktree (at its folder's place in it) once
    /// it has one, else its folder.
    pub(super) fn place_of(&self, agent: &Agent) -> PathBuf {
        let folder = agent.spec.folder.clone();
        match self.branches.get(&agent.id) {
            Some((branch, _)) if agent.spec.isolated && branch.worktree.exists() => {
                inside(&branch.worktree, &Repo { root: branch.repo.clone() }, &folder)
            }
            _ => folder,
        }
    }

    /// The agent's worktree: the one it has, or a new one on a new branch from the repository's
    /// current branch.
    pub(super) fn worktree_for(&mut self, agent: &Agent, repo: &Repo) -> Result<PathBuf, GitError> {
        if let Some((branch, _)) = self.branches.get(&agent.id)
            && same_folder(&branch.repo, &repo.root)
        {
            if !branch.worktree.exists() {
                repo.add_worktree(&branch.worktree, &branch.name, &branch.base_commit)?;
            }
            return Ok(branch.worktree.clone());
        }
        let name = format!("rtveli/{}", agent.name().to_lowercase());
        // A repository with no commits has nothing to branch from: say that, before anything else.
        let base_commit = repo.head()?;
        let branch = Branch {
            agent: agent.id,
            repo: repo.root.clone(),
            base_branch: repo.current_branch()?,
            base_commit,
            worktree: self.worktrees.join(repo_folder(&repo.root)).join(agent.name().to_lowercase()),
            name,
        };
        repo.add_worktree(&branch.worktree, &branch.name, &branch.base_commit)?;
        if let Err(e) = self.store.save_branch(&branch) {
            tracing::error!(agent = %agent.id, "could not store the branch: {e}");
        }
        tracing::info!(agent = %agent.id, branch = branch.name, "worktree made");
        let stat = DiffStat::default();
        let tree = branch.worktree.clone();
        if let Ok(head) = git::head_of(&tree) {
            self.heads.insert(agent.id, head);
        }
        self.branches.insert(agent.id, (branch, stat));
        Ok(tree)
    }

    /// What the agent's branch changed since it forked, file by file.
    pub fn changes(&self, agent: AgentId) -> Result<Vec<FileEdit>, CoreError> {
        let branch = self.branch_or_err(agent)?;
        let files = git::patch_since(&branch.worktree, &branch.base_commit)?;
        // A value an agent wrote into a file shows hidden, as in its tool calls.
        let redactor = &self.secrets.redactor;
        Ok(files.into_iter().map(|(path, diff)| FileEdit::patch(path, redactor.redact(&diff).into_owned())).collect())
    }

    /// The agent's review, while it holds: given on the commit its branch is at now.
    pub fn review_of(&self, agent: AgentId) -> Option<&Review> {
        let review = self.reviews.get(&agent)?;
        (self.heads.get(&agent) == Some(&review.commit)).then_some(review)
    }

    /// Review the agent's branch as it is now (what's uncommitted is committed first, so the
    /// review covers it). Approving moves its tasks in review to Done; asking for changes moves
    /// them back to Doing and gives the agent the note, in `channel` if it's there (else its
    /// direct one).
    pub(super) fn review_branch(
        &mut self,
        agent: AgentId,
        approve: bool,
        note: &str,
        by: &str,
        channel: Option<ChannelId>,
    ) -> Result<(), CoreError> {
        let note = note.trim();
        if !approve && note.is_empty() {
            return Err(CoreError::ChangesWithoutNote);
        }
        let branch = self.idle_branch(agent)?;
        git::commit_all(&branch.worktree, "checkpoint: before review")?;
        self.refresh_branch(agent);
        let commit = git::head_of(&branch.worktree)?;
        let review =
            Review { approved: approve, note: note.to_string(), by: by.to_string(), commit, at: Timestamp::now() };
        self.store.add_review(agent, &review)?;
        self.reviews.insert(agent, review);
        let whose = self.agent_name(agent);
        let said = if approve {
            format!("Approved {whose}'s branch {}", branch.name)
        } else {
            format!("Asked {whose} for changes on {}: {note}", branch.name)
        };
        self.log_as(by, rtveli_model::ActivityKind::Review, said);

        let name = self.agent_name(agent);
        let (status, text) = if approve {
            let said = if note.is_empty() { String::new() } else { format!(": {note}") };
            (TaskStatus::Done, format!("{by} approved {name}'s branch {}{said}", branch.name))
        } else {
            (TaskStatus::Doing, format!("{by} asked {name} for changes on {}: {note}", branch.name))
        };
        let reviewed: Vec<_> = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Review && t.spec.assignee == Some(agent))
            .map(|t| t.id)
            .collect();
        for task in reviewed {
            self.move_task(task, status)?;
        }
        // Where it was reviewed, if the agent is there; else its direct channel.
        let here = channel
            .filter(|&c| self.channel(c).is_some_and(|c| c.is_member(agent)))
            .or_else(|| self.direct_channel(agent));
        let Some(here) = here else { return Ok(()) };
        let posted = self
            .conversations
            .get_mut(&(here, None))
            .map(|c| c.push(&self.store, Author::System, MessageBody::Notice { text: text.clone() }))
            .transpose()?
            .map(|m| m.id);
        if !approve && let Some(id) = posted {
            let key = super::turns::SessionKey::main(agent, here);
            let work = format!(
                "{by} reviewed your branch and asked for changes:\n{note}\n\nMake them on your branch, then say what you changed."
            );
            self.queue
                .push_back(key, super::turns::Work::Message { id, text: work, from: None, model: None, plan: false });
            self.start_next(key);
        }
        Ok(())
    }

    /// Merge the agent's work into the branch it forked from, in your checkout, and start its
    /// branch again from there. An agent that needs a review merges only once one approves its
    /// branch as it is.
    pub(super) fn merge_branch(&mut self, agent: AgentId) -> Result<(), CoreError> {
        let mut branch = self.idle_branch(agent)?;
        let needs_review = self.agent(agent).is_some_and(|a| a.spec.needs_review);
        let repo = Repo { root: branch.repo.clone() };
        let current = repo.current_branch()?;
        if current != branch.base_branch {
            return Err(GitError::WrongBranch { current, base: branch.base_branch.clone() }.into());
        }
        if !repo.is_clean()? {
            return Err(GitError::Dirty.into());
        }
        let name = self.agent_name(agent);
        git::commit_all(&branch.worktree, &format!("{name}'s work"))?;
        if needs_review {
            // Anything since the review (even uncommitted, just committed) needs another.
            let head = git::head_of(&branch.worktree)?;
            if !self.reviews.get(&agent).is_some_and(|r| r.approved && r.commit == head) {
                self.refresh_branch(agent);
                return Err(CoreError::NeedsReview { name });
            }
        }
        if repo.ahead(&branch.base_branch, &branch.name)? == 0 {
            self.say(agent, format!("Nothing to merge: {name}'s branch has no changes."));
            return Ok(());
        }
        repo.merge(&branch.name, &format!("Merge {name}'s work ({})", branch.name))?;
        branch.base_commit = repo.head()?;
        git::reset_to(&branch.worktree, &branch.base_commit)?;
        self.keep_branch(branch.clone());
        self.log(
            rtveli_model::ActivityKind::Merge,
            format!("Merged {name}'s branch {} into {}", branch.name, branch.base_branch),
        );
        self.say(agent, format!("Merged {name}'s work into {}.", branch.base_branch));
        Ok(())
    }

    /// Throw the agent's changes away: back to where its branch forked.
    pub(super) fn discard_branch(&mut self, agent: AgentId) -> Result<(), CoreError> {
        let branch = self.idle_branch(agent)?;
        git::reset_to(&branch.worktree, &branch.base_commit)?;
        let name = self.agent_name(agent);
        self.log(rtveli_model::ActivityKind::Discard, format!("Discarded {name}'s changes on {}", branch.name));
        self.keep_branch(branch);
        self.say(agent, format!("Discarded {name}'s changes."));
        Ok(())
    }

    /// Commit the agent's work, push its branch and open a pull request for it.
    pub(super) fn open_pull_request(&mut self, agent: AgentId) -> Result<(), CoreError> {
        let branch = self.idle_branch(agent)?;
        if !(Repo { root: branch.repo.clone() }).has_remote() {
            return Err(GitError::NoRemote.into());
        }
        let name = self.agent_name(agent);
        git::commit_all(&branch.worktree, &format!("{name}'s work"))?;
        let url = git::open_pull_request(&branch.worktree, &branch.name, &branch.base_branch)?;
        self.refresh_branch(agent);
        if let Err(e) = self.follow_pull_request(agent, &url) {
            tracing::warn!("won't follow {url}: {e}");
        }
        self.log(
            rtveli_model::ActivityKind::PullRequest,
            format!("Opened a pull request for {name}'s branch {}: {url}", branch.name),
        );
        self.say(agent, format!("Opened a pull request for {name}'s work: {url}"));
        Ok(())
    }

    /// After a turn: save what it changed as a commit on the agent's branch, and say so in the
    /// channel with a way back to it.
    pub(super) fn checkpoint(&mut self, key: super::turns::SessionKey) {
        let Some(tree) = self.tree_of(key) else { return };
        let task = self.live.get(&key).and_then(|l| l.task.clone()).unwrap_or_else(|| "a turn".into());
        let before = match git::head_of(&tree) {
            Ok(head) => head,
            Err(e) => return tracing::warn!(agent = %key.agent, "no checkpoint: {e}"),
        };
        match git::commit_all(&tree, &format!("checkpoint: {task}")) {
            Ok(true) => {}
            Ok(false) => return,
            Err(e) => return tracing::warn!(agent = %key.agent, "no checkpoint: {e}"),
        }
        let (Ok(commit), Ok(stat)) = (git::head_of(&tree), changes_since(&tree, &before)) else { return };
        let body = MessageBody::Checkpoint {
            commit,
            files: stat.files,
            insertions: stat.insertions,
            deletions: stat.deletions,
        };
        let author = Author::Agent(self.agent_ref(key.agent));
        if let Some(conversation) = self.conversations.get_mut(&key.at())
            && let Err(e) = conversation.push(&self.store, author, body)
        {
            tracing::error!("could not store a checkpoint: {e}");
        }
    }

    /// Take the agent's branch back to a checkpoint on it.
    pub(super) fn restore_checkpoint(&mut self, agent: AgentId, commit: &str) -> Result<(), CoreError> {
        let branch = self.idle_branch(agent)?;
        if !(Repo { root: branch.repo.clone() }).contains(&branch.name, commit) {
            return Err(GitError::Failed {
                command: "reset".into(),
                message: format!("that checkpoint isn't on {} any more", branch.name),
            }
            .into());
        }
        git::reset_to(&branch.worktree, commit)?;
        let name = self.agent_name(agent);
        self.keep_branch(branch);
        let short: String = commit.chars().take(7).collect();
        self.say(agent, format!("Took {name}'s branch back to checkpoint {short}."));
        Ok(())
    }

    /// Hand the agent's changes over for review: commit what's uncommitted, so the branch has it
    /// all, and say where to find it.
    pub(super) fn review_note(&mut self, agent: AgentId) -> Option<(String, String)> {
        let (branch, _) = self.branches.get(&agent)?;
        let (name, base, tree) = (branch.name.clone(), branch.base_branch.clone(), branch.worktree.clone());
        if let Err(e) = git::commit_all(&tree, "checkpoint: before review") {
            tracing::warn!(agent = %agent, "could not commit before review: {e}");
        }
        self.refresh_branch(agent);
        let note = format!(
            "\n\nThe changes to review are on the branch `{name}`, forked from `{base}`. See them with \
             `git diff {base}...{name}` (or `git log -p {base}..{name}`). Read them there; don't commit to that branch."
        );
        Some((name, note))
    }

    fn branch_or_err(&self, agent: AgentId) -> Result<&Branch, CoreError> {
        self.branch(agent).ok_or_else(|| CoreError::NoBranch { name: self.agent_name(agent) })
    }

    /// The agent's branch, when the agent isn't working: its worktree may not change under it.
    fn idle_branch(&self, agent: AgentId) -> Result<Branch, CoreError> {
        let branch = self.branch_or_err(agent)?.clone();
        if self.agent_status(agent).is_busy() {
            return Err(CoreError::Busy { name: self.agent_name(agent) });
        }
        Ok(branch)
    }

    pub(super) fn agent_name(&self, agent: AgentId) -> String {
        self.agent(agent).map_or_else(|| "The agent".to_string(), |a| a.name().to_string())
    }

    /// Store a branch that moved, and recount what it changed.
    fn keep_branch(&mut self, branch: Branch) {
        if let Err(e) = self.store.save_branch(&branch) {
            tracing::error!(agent = %branch.agent, "could not store the branch: {e}");
        }
        let agent = branch.agent;
        self.branches.insert(agent, (branch, DiffStat::default()));
        self.refresh_branch(agent);
    }

    /// A note from Rtveli in the agent's direct channel.
    pub(super) fn say(&mut self, agent: AgentId, text: String) {
        let Some(channel) = self.direct_channel(agent) else { return };
        if let Some(conversation) = self.conversations.get_mut(&(channel, None)) {
            let _ = conversation.push(&self.store, Author::System, MessageBody::Notice { text });
        }
    }

    /// Recount what the agent's branch has changed (after a turn).
    pub(super) fn refresh_branch(&mut self, agent: AgentId) {
        let Some((branch, stat)) = self.branches.get_mut(&agent) else { return };
        match git::head_of(&branch.worktree) {
            Ok(head) => {
                self.heads.insert(agent, head);
            }
            Err(e) => tracing::warn!(agent = %agent, "could not read the branch's commit: {e}"),
        }
        match changes_since(&branch.worktree, &branch.base_commit) {
            Ok(now) => *stat = now,
            Err(e) => tracing::warn!(agent = %agent, "could not count the branch's changes: {e}"),
        }
    }

    /// Read the isolated agents' branches from the store, as of the last run.
    pub(super) fn load_branches(&mut self) {
        let ids: Vec<AgentId> = self.agents.iter().map(|a| a.id).collect();
        for id in ids {
            if let Ok(Some(branch)) = self.store.branch(id) {
                let stat = changes_since(&branch.worktree, &branch.base_commit).unwrap_or_default();
                if let Ok(head) = git::head_of(&branch.worktree) {
                    self.heads.insert(id, head);
                }
                self.branches.insert(id, (branch, stat));
            }
            match self.store.latest_review(id) {
                Ok(Some(review)) => {
                    self.reviews.insert(id, review);
                }
                Ok(None) => {}
                Err(e) => tracing::warn!(agent = %id, "could not read its review: {e}"),
            }
        }
    }

    /// The agent is going: remove its worktree. Its branch stays in the repository, so no
    /// work is lost.
    /// The agent is going, but its worktrees stay on disk with whatever is uncommitted in them:
    /// the log says where.
    pub(super) fn leave_worktrees(&mut self, agent: AgentId) {
        for saved in self.threads.iter().filter(|t| t.thread.agent == agent) {
            if let Some(tree) = &saved.worktree {
                tracing::warn!(%agent, worktree = %tree.display(), "left a thread's worktree in place");
            }
        }
        if let Some((branch, _)) = self.branches.remove(&agent) {
            tracing::warn!(%agent, worktree = %branch.worktree.display(), "left the agent's worktree in place");
        }
    }

    pub(super) fn drop_worktree(&mut self, agent: AgentId) {
        self.drop_thread_worktrees(agent);
        let Some((branch, _)) = self.branches.remove(&agent) else { return };
        if let Err(e) = (Repo { root: branch.repo.clone() }).remove_worktree(&branch.worktree) {
            tracing::warn!(agent = %agent, "could not remove the worktree: {e}");
        }
    }
}

/// The worktree's counterpart of `folder`, which is `repo` or a folder inside it.
pub(super) fn inside(tree: &Path, repo: &Repo, folder: &Path) -> PathBuf {
    let canonical = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    match canonical(folder).strip_prefix(canonical(&repo.root)) {
        Ok(rel) if !rel.as_os_str().is_empty() => tree.join(rel),
        _ => tree.to_path_buf(),
    }
}

fn same_folder(a: &Path, b: &Path) -> bool {
    a.canonicalize().ok() == b.canonicalize().ok()
}

/// A folder name for a repository's worktrees: its name and a short hash of where it is, so two
/// repositories with one name don't share.
pub(super) fn repo_folder(root: &Path) -> String {
    let name = root.file_name().map_or_else(|| "repo".into(), |n| n.to_string_lossy().into_owned());
    let hash = Sha256::digest(root.to_string_lossy().as_bytes());
    let short: String = hash.iter().take(4).map(|b| format!("{b:02x}")).collect();
    format!("{name}-{short}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repositories_with_one_name_get_their_own_folders() {
        let a = repo_folder(Path::new("/work/app"));
        let b = repo_folder(Path::new("/other/app"));
        assert!(a.starts_with("app-") && b.starts_with("app-") && a != b);
    }
}
