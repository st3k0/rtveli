//! Git, as Rtveli uses it: a branch and a worktree of its own for each isolated agent, and what
//! that branch has changed. It runs the `git` program, so it behaves exactly as your git does,
//! with your config and hooks.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Why a git command failed, in words for the person using the app.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GitError {
    #[error("Git isn't installed, or isn't on the PATH, so agents can't work on branches of their own.")]
    Missing,
    #[error("The repository at {0} has no commits yet. Make one first, so agents can branch off it.")]
    NoCommits(PathBuf),
    #[error("git {command} failed: {message}")]
    Failed { command: String, message: String },
}

/// A git repository, by its top folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repo {
    pub root: PathBuf,
}

/// How much a branch has changed: files touched, lines added and removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DiffStat {
    pub files: u32,
    pub insertions: u32,
    pub deletions: u32,
}

/// Run git in `dir` and return what it printed, trimmed.
fn git(dir: &Path, args: &[&str]) -> Result<String, GitError> {
    let output = Command::new("git").arg("-C").arg(dir).args(args).output().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => GitError::Missing,
        _ => GitError::Failed { command: args.join(" "), message: e.to_string() },
    })?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).trim().to_string());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let message = stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it exited with an error").trim();
    Err(GitError::Failed { command: args.join(" "), message: message.trim_start_matches("fatal: ").to_string() })
}

impl Repo {
    /// The repository `folder` is in, if it is in one.
    pub fn of(folder: &Path) -> Option<Repo> {
        if !folder.is_dir() {
            return None;
        }
        git(folder, &["rev-parse", "--show-toplevel"]).ok().map(|root| Repo { root: PathBuf::from(root) })
    }

    fn run(&self, args: &[&str]) -> Result<String, GitError> {
        git(&self.root, args)
    }

    /// The checked-out branch's name; the commit when HEAD is detached.
    pub fn current_branch(&self) -> Result<String, GitError> {
        match self.run(&["rev-parse", "--abbrev-ref", "HEAD"])?.as_str() {
            "HEAD" => self.head(),
            name => Ok(name.to_string()),
        }
    }

    /// The commit HEAD points at.
    pub fn head(&self) -> Result<String, GitError> {
        self.run(&["rev-parse", "HEAD"]).map_err(|_| GitError::NoCommits(self.root.clone()))
    }

    pub fn branch_exists(&self, branch: &str) -> bool {
        self.run(&["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok()
    }

    /// A worktree at `path` on `branch`: a new branch from `base` when it doesn't exist yet, else
    /// the branch as it is.
    pub fn add_worktree(&self, path: &Path, branch: &str, base: &str) -> Result<(), GitError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| GitError::Failed { command: "worktree add".into(), message: e.to_string() })?;
        }
        let path = path.to_string_lossy();
        if self.branch_exists(branch) {
            self.run(&["worktree", "add", &path, branch]).map(|_| ())
        } else {
            self.run(&["worktree", "add", "-b", branch, &path, base]).map(|_| ())
        }
    }

    /// Remove the worktree at `path`, uncommitted changes and all. The branch stays.
    pub fn remove_worktree(&self, path: &Path) -> Result<(), GitError> {
        self.run(&["worktree", "remove", "--force", &path.to_string_lossy()]).map(|_| ())
    }

    /// Commits on `branch` that `base` doesn't have.
    pub fn ahead(&self, base: &str, branch: &str) -> Result<u32, GitError> {
        let count = self.run(&["rev-list", "--count", &format!("{base}..{branch}")])?;
        Ok(count.parse().unwrap_or(0))
    }
}

/// What the worktree at `dir` changed since `base`: commits, uncommitted edits and new files.
pub fn changes_since(dir: &Path, base: &str) -> Result<DiffStat, GitError> {
    let mut stat = DiffStat::default();
    for line in git(dir, &["diff", "--numstat", base])?.lines() {
        let mut parts = line.split('\t');
        let (added, removed) = (parts.next().unwrap_or("0"), parts.next().unwrap_or("0"));
        stat.files += 1;
        // Binary files show "-": they count as a file, not as lines.
        stat.insertions += added.parse::<u32>().unwrap_or(0);
        stat.deletions += removed.parse::<u32>().unwrap_or(0);
    }
    for file in git(dir, &["ls-files", "--others", "--exclude-standard"])?.lines().filter(|l| !l.is_empty()) {
        stat.files += 1;
        let lines = std::fs::read_to_string(dir.join(file)).map(|t| t.lines().count()).unwrap_or(0);
        stat.insertions += u32::try_from(lines).unwrap_or(u32::MAX);
    }
    Ok(stat)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// A repo with one commit: `app.txt` saying "one".
    pub(crate) fn repo(dir: &Path) -> Repo {
        let path = dir.join("repo");
        std::fs::create_dir_all(&path).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.email", "test@example.com"],
            &["config", "user.name", "Test"],
            &["config", "commit.gpgsign", "false"],
        ] {
            git(&path, args).unwrap();
        }
        std::fs::write(path.join("app.txt"), "one\n").unwrap();
        git(&path, &["add", "."]).unwrap();
        git(&path, &["commit", "-q", "-m", "first"]).unwrap();
        Repo::of(&path).unwrap()
    }

    #[test]
    fn a_folder_inside_a_repo_belongs_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let repo = repo(dir.path());
        std::fs::create_dir_all(repo.root.join("src")).unwrap();
        assert_eq!(
            Repo::of(&repo.root.join("src")).map(|r| r.root.canonicalize().unwrap()),
            Some(repo.root.canonicalize().unwrap())
        );
        assert_eq!(Repo::of(dir.path()), None);
        assert_eq!(repo.current_branch().unwrap(), "main");
    }

    #[test]
    fn a_worktree_gets_its_own_branch_and_changes() {
        let dir = tempfile::tempdir().unwrap();
        let repo = repo(dir.path());
        let base = repo.head().unwrap();
        let tree = dir.path().join("trees").join("ada");
        repo.add_worktree(&tree, "rtveli/ada", &base).unwrap();
        assert!(repo.branch_exists("rtveli/ada"));

        // Edits there don't touch the repo's own checkout.
        std::fs::write(tree.join("app.txt"), "one\ntwo\n").unwrap();
        std::fs::write(tree.join("new.txt"), "a\nb\nc\n").unwrap();
        assert_eq!(std::fs::read_to_string(repo.root.join("app.txt")).unwrap(), "one\n");
        let stat = changes_since(&tree, &base).unwrap();
        assert_eq!(stat, DiffStat { files: 2, insertions: 4, deletions: 0 });

        git(&tree, &["add", "."]).unwrap();
        git(&tree, &["commit", "-q", "-m", "work"]).unwrap();
        assert_eq!(repo.ahead(&base, "rtveli/ada").unwrap(), 1);

        // Removing the worktree keeps the branch; adding it again picks the branch up.
        repo.remove_worktree(&tree).unwrap();
        assert!(!tree.exists() && repo.branch_exists("rtveli/ada"));
        repo.add_worktree(&tree, "rtveli/ada", &base).unwrap();
        assert_eq!(std::fs::read_to_string(tree.join("new.txt")).unwrap(), "a\nb\nc\n");
    }

    #[test]
    fn a_repo_without_commits_says_so() {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q"]).unwrap();
        let repo = Repo::of(dir.path()).unwrap();
        assert!(matches!(repo.head(), Err(GitError::NoCommits(_))));
    }
}
