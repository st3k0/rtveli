//! Isolated agents: each works on a branch of its own (`rtveli/ada`), in a worktree of its own
//! outside the repository, so agents in one repository never touch each other's files or yours.
//! The worktree is made the first time the agent needs it and kept until the agent is deleted.

use std::path::{Path, PathBuf};

use rtveli_model::{Agent, AgentId, Author, Branch, ChannelId, MessageBody};
use sha2::{Digest, Sha256};

use super::Core;
use crate::git::{DiffStat, GitError, Repo, changes_since};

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
                if let Some(conversation) = self.conversations.get_mut(&channel) {
                    let _ = conversation.push(&self.store, Author::System, MessageBody::Notice { text });
                }
                folder
            }
        }
    }

    /// The agent's worktree: the one it has, or a new one on a new branch from the repository's
    /// current branch.
    fn worktree_for(&mut self, agent: &Agent, repo: &Repo) -> Result<PathBuf, GitError> {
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
        self.branches.insert(agent.id, (branch, stat));
        Ok(tree)
    }

    /// Recount what the agent's branch has changed (after a turn).
    pub(super) fn refresh_branch(&mut self, agent: AgentId) {
        let Some((branch, stat)) = self.branches.get_mut(&agent) else { return };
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
                self.branches.insert(id, (branch, stat));
            }
        }
    }

    /// The agent is going: remove its worktree. Its branch stays in the repository, so no
    /// work is lost.
    pub(super) fn drop_worktree(&mut self, agent: AgentId) {
        let Some((branch, _)) = self.branches.remove(&agent) else { return };
        if let Err(e) = (Repo { root: branch.repo.clone() }).remove_worktree(&branch.worktree) {
            tracing::warn!(agent = %agent, "could not remove the worktree: {e}");
        }
    }
}

/// The worktree's counterpart of `folder`, which is `repo` or a folder inside it.
fn inside(tree: &Path, repo: &Repo, folder: &Path) -> PathBuf {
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
fn repo_folder(root: &Path) -> String {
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
