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
    #[error("These files changed on both sides: {}.", .0.join(", "))]
    Conflict(Vec<String>),
    #[error("Your checkout has changes that aren't committed. Commit or stash them, then merge.")]
    Dirty,
    #[error("Your checkout is on {current}, not {base}. Switch it to {base}, then merge.")]
    WrongBranch { current: String, base: String },
    #[error("The repository has no remote to push to.")]
    NoRemote,
    #[error("Opening a pull request needs the GitHub CLI, signed in (`gh auth login`): {0}")]
    Gh(String),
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

impl Repo {
    /// Whether the checkout has uncommitted changes to tracked files (new files don't count).
    pub fn is_clean(&self) -> Result<bool, GitError> {
        Ok(self.run(&["status", "--porcelain", "--untracked-files=no"])?.is_empty())
    }

    /// Merge `branch` into the checked-out branch with a merge commit. A conflict is undone and
    /// reported with the files on both sides.
    pub fn merge(&self, branch: &str, message: &str) -> Result<(), GitError> {
        match self.run(&["merge", "--no-ff", "--no-edit", "-m", message, branch]) {
            Ok(_) => Ok(()),
            Err(e) => {
                let files = self.run(&["diff", "--name-only", "--diff-filter=U"]).unwrap_or_default();
                if files.is_empty() {
                    return Err(e);
                }
                let _ = self.run(&["merge", "--abort"]);
                Err(GitError::Conflict(files.lines().map(String::from).collect()))
            }
        }
    }

    /// Whether `commit` is on `branch` (it or an ancestor of its tip).
    pub fn contains(&self, branch: &str, commit: &str) -> bool {
        self.run(&["merge-base", "--is-ancestor", commit, branch]).is_ok()
    }

    pub fn has_remote(&self) -> bool {
        self.run(&["remote"]).is_ok_and(|r| !r.is_empty())
    }
}

/// Commit everything in the worktree at `dir`, new files too. `false` when there was nothing.
pub fn commit_all(dir: &Path, message: &str) -> Result<bool, GitError> {
    git(dir, &["add", "-A"])?;
    if git(dir, &["diff", "--cached", "--name-only"])?.is_empty() {
        return Ok(false);
    }
    git(dir, &["commit", "-q", "--no-verify", "-m", message])?;
    Ok(true)
}

/// Make the worktree at `dir` exactly `commit`: edits and new files go.
pub fn reset_to(dir: &Path, commit: &str) -> Result<(), GitError> {
    git(dir, &["reset", "-q", "--hard", commit])?;
    git(dir, &["clean", "-q", "-fd"])?;
    Ok(())
}

/// The commit the worktree at `dir` is on.
pub fn head_of(dir: &Path) -> Result<String, GitError> {
    git(dir, &["rev-parse", "HEAD"])
}

/// What the worktree at `dir` changed since `base`, file by file, as unified diffs. New files are
/// included (marked as intended to add, which commits nothing).
pub fn patch_since(dir: &Path, base: &str) -> Result<Vec<(String, String)>, GitError> {
    git(dir, &["add", "--intent-to-add", "--all"])?;
    let patch = git(dir, &["diff", "--no-color", "--no-ext-diff", base])?;
    Ok(split_patch(&patch))
}

/// A whole diff, split per file: (path, that file's hunks). Git's per-file header lines (`index`,
/// `new file mode`, `---`/`+++`) are left out: the path says which file, and the hunks what changed.
fn split_patch(patch: &str) -> Vec<(String, String)> {
    let mut files: Vec<(String, String, bool)> = Vec::new();
    for line in patch.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let path = rest.rsplit_once(" b/").map_or(rest, |(_, b)| b).to_string();
            files.push((path, String::new(), false));
            continue;
        }
        let Some((_, body, in_hunks)) = files.last_mut() else { continue };
        if line.starts_with("@@") {
            *in_hunks = true;
        }
        if *in_hunks {
            body.push_str(line);
            body.push('\n');
        } else if line.starts_with("Binary files") {
            body.push_str("Binary file changed\n");
        }
    }
    files.into_iter().map(|(path, body, _)| (path, body)).collect()
}

/// Push `branch` from the worktree at `dir` to `origin`, and open a pull request into `base` with
/// the GitHub CLI. The pull request's address.
pub fn open_pull_request(dir: &Path, branch: &str, base: &str) -> Result<String, GitError> {
    git(dir, &["push", "-q", "-u", "origin", branch])?;
    let output = Command::new("gh")
        .current_dir(dir)
        .args(["pr", "create", "--fill", "--head", branch, "--base", base])
        .output()
        .map_err(|e| GitError::Gh(e.to_string()))?;
    let out = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(GitError::Gh(
            err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it failed").trim().into(),
        ));
    }
    Ok(out.lines().rev().find(|l| l.starts_with("http")).unwrap_or(out.trim()).to_string())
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
    fn a_branch_merges_and_a_conflict_is_undone() {
        let dir = tempfile::tempdir().unwrap();
        let repo = repo(dir.path());
        let base = repo.head().unwrap();
        let (ada, linus) = (dir.path().join("ada"), dir.path().join("linus"));
        repo.add_worktree(&ada, "rtveli/ada", &base).unwrap();
        repo.add_worktree(&linus, "rtveli/linus", &base).unwrap();
        std::fs::write(ada.join("app.txt"), "one\nfrom Ada\n").unwrap();
        std::fs::write(ada.join("new.txt"), "new\n").unwrap();
        std::fs::write(linus.join("app.txt"), "one\nfrom Linus\n").unwrap();

        let patch = patch_since(&ada, &base).unwrap();
        let files: Vec<&str> = patch.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(files, ["app.txt", "new.txt"], "new files are in the diff");
        assert!(patch[0].1.starts_with("@@"), "only hunks, no git headers: {}", patch[0].1);
        assert!(patch[1].1.contains("+new"));
        assert!(commit_all(&ada, "Ada's work").unwrap());
        assert!(!commit_all(&ada, "nothing").unwrap(), "nothing left to commit");
        assert!(commit_all(&linus, "Linus's work").unwrap());

        repo.merge("rtveli/ada", "Merge Ada's work").unwrap();
        assert_eq!(std::fs::read_to_string(repo.root.join("app.txt")).unwrap(), "one\nfrom Ada\n");
        match repo.merge("rtveli/linus", "Merge Linus's work") {
            Err(GitError::Conflict(files)) => assert_eq!(files, ["app.txt"]),
            other => panic!("expected a conflict, got {other:?}"),
        }
        assert!(repo.is_clean().unwrap(), "the conflicted merge is undone");

        reset_to(&linus, &base).unwrap();
        assert_eq!(std::fs::read_to_string(linus.join("app.txt")).unwrap(), "one\n");
        assert!(!repo.has_remote());
    }

    #[test]
    fn a_repo_without_commits_says_so() {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q"]).unwrap();
        let repo = Repo::of(dir.path()).unwrap();
        assert!(matches!(repo.head(), Err(GitError::NoCommits(_))));
    }
}
