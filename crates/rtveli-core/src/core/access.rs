//! How much an agent may do without asking ([`Access`]), and who may ask it ([`AskedBy`]).
//!
//! An agent's access goes to its provider as a session mode or policy where the provider has one
//! (`SessionCommand::Access`), and Rtveli answers the permission questions that still come by it:
//! anything under Full access; under Workspace only, reading or changing files that are all in the
//! agent's folder (its worktree, on a branch of its own). Team tools, permission rules, a turn that
//! plans and side questions come first, as they always did. A rule that refuses something only
//! Rtveli can apply, so an agent such a rule covers is told to ask first, and Rtveli answers for
//! its access instead.
//!
//! On a server, a member can't ask an agent only owners may ask: not by a message, a thread, Ask
//! several, a workflow run, steering, a side question, Run now or Restart; nor answer what it asks
//! (permission, plan, question, a site) or review its branch. Handoffs and workflows owners set up
//! reach it as before.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use rtveli_model::{Access, Agent, AgentId, AskedBy, Author, PermissionKind, PermissionRequest, Role};

use super::Core;
use super::turns::SessionKey;
use crate::command::{Command, CoreError};

/// The tool kinds (ACP's) Workspace only lets through when every file they name is in the folder.
/// A move is let through only when it names both ends ([`MOVE`]).
const FILE_KINDS: [&str; 4] = ["read", "search", "edit", "delete"];
const MOVE: &str = "move";

/// What runs code or changes what agents may do, at any depth in the folder: Workspace only asks
/// before touching these. Git's own (`.git`, and every name starting with it, like `.github` and
/// `.gitmodules`), editors' and dev containers' settings, and the agents' own: Claude Code's
/// `.claude` and `.mcp.json`, Codex's `.codex`, the Gemini CLI's `.gemini`, Cursor's `.cursor`,
/// OpenCode's `.opencode` and `opencode.json`. Instructions like `AGENTS.md` aren't among them.
const GUARDED: [&str; 13] = [
    ".claude",
    ".mcp.json",
    ".vscode",
    ".idea",
    ".envrc",
    ".devcontainer",
    ".husky",
    ".codex",
    ".gemini",
    ".cursor",
    ".opencode",
    "opencode.json",
    "opencode.jsonc",
];

/// How many symbolic links one path may go through before Rtveli gives up on it, as the system
/// does.
const MAX_LINKS: usize = 40;

impl Core {
    /// What the agent's session is told it may do without asking, through its provider's modes:
    /// its access, unless a rule refuses something for it, which only Rtveli can apply. Then it
    /// asks first, and Rtveli answers by its access.
    pub(super) fn native_access(&self, agent: &Agent) -> Access {
        let refused = self.rules.iter().any(|r| !r.allow && r.agent.is_none_or(|a| a == agent.id));
        if refused { Access::AskFirst } else { agent.spec.access }
    }

    /// Take freedom away from the running sessions of `agent` (every agent: `None`) at once, as
    /// its access was lowered or a refusing rule came to cover it: Rtveli answers by the lower
    /// access from now on, and the session is told now, not at its next turn. Giving more waits
    /// for the next turn (`try_start_next`).
    pub(super) fn lower_running(&mut self, agent: Option<AgentId>) {
        let keys: Vec<SessionKey> = self.live.keys().filter(|k| agent.is_none_or(|a| a == k.agent)).copied().collect();
        for key in keys {
            let Some(found) = self.agent(key.agent) else { continue };
            let (access, native) = (found.spec.access, self.native_access(found));
            let Some(live) = self.live.get_mut(&key) else { continue };
            if freedom(access) < freedom(live.access) {
                live.access = access;
            }
            if freedom(native) < freedom(live.native) {
                tracing::info!(agent = %key.agent, access = access.id(), "lowering a running session's access");
                live.send(rtveli_agents::SessionCommand::Access(native));
                live.native = native;
            }
        }
    }

    /// Refuse what a member asks of an agent only owners may ask. On this computer, and for
    /// agents and Rtveli itself, nothing is refused.
    pub(super) fn may_ask(&self, agents: &[AgentId]) -> Result<(), CoreError> {
        let Some(agent) = agents.iter().filter_map(|&a| self.agent(a)).find(|a| a.spec.asked_by == AskedBy::Owners)
        else {
            return Ok(());
        };
        if self.actor_is_member()? {
            return Err(CoreError::OwnersOnly { name: agent.name().to_string() });
        }
        Ok(())
    }

    /// Refuse a member's say in what an agent only owners may ask does: answering its permission
    /// question, plan or question, letting it open a site, or reviewing its branch. They still
    /// see the cards.
    pub(super) fn may_answer(&self, command: &Command) -> Result<(), CoreError> {
        let agent = match command {
            Command::AnswerPermission { agent, .. }
            | Command::ReviewBranch { agent, .. }
            | Command::AllowSite { agent, .. } => Some(*agent),
            Command::AnswerPlan { channel, message, .. } | Command::AnswerQuestion { channel, message, .. } => {
                self.author_agent(*channel, *message)
            }
            _ => None,
        };
        agent.map_or(Ok(()), |agent| self.may_ask(&[agent]))
    }

    /// A command as a client sent it in JSON. An `update_agent` from a client older than access
    /// and askers says nothing of them: the agent keeps what it has, rather than going back to
    /// the defaults (a member asking an agent only owners were to ask, say).
    pub fn command_from_json(&self, mut json: serde_json::Value) -> Result<Command, CoreError> {
        if json.get("command").and_then(serde_json::Value::as_str) == Some("update_agent")
            && let Some(agent) =
                json.get("agent").and_then(serde_json::Value::as_i64).and_then(|id| self.agent(AgentId(id)))
            && let Some(spec) = json.get_mut("spec").and_then(serde_json::Value::as_object_mut)
        {
            spec.entry("access").or_insert_with(|| agent.spec.access.id().into());
            spec.entry("asked_by").or_insert_with(|| agent.spec.asked_by.id().into());
        }
        serde_json::from_value(json).map_err(|e| CoreError::BadCommand(e.to_string()))
    }

    /// Whether the one acting now is a member of a server rather than an owner. Someone no longer
    /// there counts as a member.
    fn actor_is_member(&self) -> Result<bool, CoreError> {
        let Author::Person(person) = &self.actor else { return Ok(false) };
        let role = self.store.people()?.into_iter().find(|p| p.id == person.id).map(|p| p.role);
        Ok(role != Some(Role::Owner))
    }

    /// The activity entries an agent's changed access and askers make: "Set Rusa's access to Full
    /// access".
    pub(super) fn log_access(&self, name: &str, before: (Access, AskedBy), after: (Access, AskedBy)) {
        if before.0 != after.0 {
            self.log(rtveli_model::ActivityKind::Permission, format!("Set {name}'s access to {}", after.0.label()));
        }
        if before.1 != after.1 {
            self.log(rtveli_model::ActivityKind::Permission, format!("Set who may ask {name} to {}", after.1.label()));
        }
    }
}

/// The answers on Claude Code's plan card that switch the session to a mode that does more
/// unasked (claude-agent-acp 0.101.0, `permissions/options/shared.js`): bypass, its own `auto`
/// classifier, accepting edits; with and without clearing the context. Only Full access gets them.
const RAISING_OPTIONS: [&str; 6] = [
    "exit-plan-bypass",
    "exit-plan-auto",
    "exit-plan-accept-edits",
    "exit-plan-clear-bypass",
    "exit-plan-clear-auto",
    "exit-plan-clear-accept-edits",
];

/// Take out of `request` the answers that would raise the session's mode beyond `access`, so a
/// person can't hand it more than its access by answering a card.
pub(super) fn offer_within(access: Access, request: &mut PermissionRequest) {
    if access != Access::FullAccess {
        request.options.retain(|o| !RAISING_OPTIONS.contains(&o.id.as_str()));
    }
}

/// How much an access lets an agent do unasked, to tell lowering it from raising it.
fn freedom(access: Access) -> u8 {
    match access {
        Access::AskFirst => 0,
        Access::WorkspaceOnly => 1,
        Access::FullAccess => 2,
    }
}

/// The option that answers `request` yes by the agent's access, if its access lets it through:
/// anything under Full access; under Workspace only, a tool that reads or changes files, naming
/// them, all inside `place` and none of them [guarded](GUARDED).
pub(super) fn allowed_by_access(access: Access, place: &Path, request: &PermissionRequest) -> Option<String> {
    let lets_through = match access {
        Access::AskFirst => false,
        Access::FullAccess => true,
        Access::WorkspaceOnly => {
            let kind = request.tool_kind.as_deref().unwrap_or_default();
            let named = if kind == MOVE { request.paths.len() >= 2 } else { !request.paths.is_empty() };
            (FILE_KINDS.contains(&kind) || kind == MOVE)
                && named
                && request.paths.iter().all(|p| in_workspace(p, place))
        }
    };
    if !lets_through {
        return None;
    }
    let options = &request.options;
    options
        .iter()
        .find(|o| o.kind == PermissionKind::AllowOnce)
        .or_else(|| options.iter().find(|o| o.kind.allows()))
        .map(|o| o.id.clone())
}

/// Whether `path` (relative to `place`, or absolute) is in `place` as the system resolves it, and
/// isn't [guarded](GUARDED) as written or as resolved. A path starting with `~` is never taken as
/// being in it: the agent's shell would read it as a home folder.
fn in_workspace(path: &Path, place: &Path) -> bool {
    if place.as_os_str().is_empty() || path.to_string_lossy().starts_with('~') || !place.is_dir() {
        return false;
    }
    let Some(home) = resolve(place) else { return false };
    let full = if path.is_absolute() { path.to_path_buf() } else { place.join(path) };
    let Some(real) = resolve(&full) else { return false };
    let Ok(within) = real.strip_prefix(&home) else { return false };
    if hard_linked(&real) {
        return false;
    }
    let written = full.strip_prefix(place).unwrap_or(within);
    !guarded(within) && !guarded(written)
}

/// Whether `path` is a file with other names too: changing it changes them, wherever they are.
#[cfg(unix)]
fn hard_linked(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && meta.nlink() > 1)
}

#[cfg(not(unix))]
fn hard_linked(_path: &Path) -> bool {
    false
}

/// Whether any part of `path` is one of the [`GUARDED`] names, or starts with `.git`, without
/// regard to case, as macOS and Windows file systems name files. A part with a letter that only
/// changing its case makes plain ASCII (`ſ`, the Kelvin sign) counts too: APFS takes `.vſcode` for
/// `.vscode`.
fn guarded(path: &Path) -> bool {
    path.components().any(|part| match part {
        Component::Normal(name) => {
            let name = name.to_string_lossy();
            let lower = name.to_lowercase();
            lower.starts_with(".git") || GUARDED.contains(&lower.as_str()) || name.chars().any(folds_to_ascii)
        }
        _ => false,
    })
}

/// A letter outside ASCII whose other case is ASCII, which a file system that folds case may take
/// for that ASCII letter.
fn folds_to_ascii(c: char) -> bool {
    !c.is_ascii() && (c.to_lowercase().any(|l| l.is_ascii()) || c.to_uppercase().any(|u| u.is_ascii()))
}

/// The name `name`, which is there, has in the folder `dir` as the folder lists it: a file system
/// that ignores case finds a file by other spellings, and the checks go by the real one. `None`
/// when the folder can't be read.
fn listed_name(dir: &Path, name: &std::ffi::OsStr, found: &std::fs::Metadata) -> Option<OsString> {
    let mut same = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let listed = entry.file_name();
        if listed == name {
            return Some(listed);
        }
        if same.is_none() && entry.metadata().is_ok_and(|m| same_file(&m, found)) {
            same = Some(listed);
        }
    }
    same
}

#[cfg(unix)]
fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

#[cfg(not(unix))]
fn same_file(_a: &std::fs::Metadata, _b: &std::fs::Metadata) -> bool {
    false
}

/// A step of a path as [`resolve`] takes it.
enum Part {
    /// Start again from this root.
    Root(PathBuf),
    Up,
    /// A name; `linked`: it came from a symbolic link's target.
    Name {
        name: OsString,
        linked: bool,
    },
}

fn parts(path: &Path, linked: bool) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut root: Option<PathBuf> = None;
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => root = Some(PathBuf::from(prefix.as_os_str())),
            Component::RootDir => root.get_or_insert_with(PathBuf::new).push(component.as_os_str()),
            other => {
                if let Some(root) = root.take() {
                    parts.push(Part::Root(root));
                }
                match other {
                    Component::CurDir => {}
                    Component::ParentDir => parts.push(Part::Up),
                    _ => parts.push(Part::Name { name: other.as_os_str().to_os_string(), linked }),
                }
            }
        }
    }
    if let Some(root) = root {
        parts.push(Part::Root(root));
    }
    parts
}

/// The absolute `path` as the system resolves it, each part that's there spelled as its folder
/// lists it: one part at a time, following each symbolic link where it is, and taking `..` from the resolved folder, so `link/..` is the parent of where
/// the link leads. Names that don't exist yet may end it (a file about to be made), as long as
/// nothing follows them but names and they don't come from a link (a link to nowhere). `None` for
/// what doesn't resolve that way: a relative path, a link that can't be read, too many links.
fn resolve(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let mut todo = parts(path, false);
    todo.reverse();
    let mut at = PathBuf::new();
    let mut missing = false;
    let mut links = 0;
    while let Some(part) = todo.pop() {
        match part {
            Part::Root(_) | Part::Up if missing => return None,
            Part::Root(root) => at = root,
            Part::Up => {
                at.pop();
            }
            Part::Name { linked: true, .. } if missing => return None,
            Part::Name { name, .. } if missing => at.push(name),
            Part::Name { name, linked } => {
                let next = at.join(&name);
                match std::fs::symlink_metadata(&next) {
                    // An ASCII name is spelled on disk as written, but for case, which the checks
                    // ignore. Any other is taken as its folder lists it, where it's there.
                    Ok(meta) if !meta.file_type().is_symlink() => match name.to_str() {
                        Some(ascii) if ascii.is_ascii() => at = next,
                        _ => at.push(listed_name(&at, &name, &meta)?),
                    },
                    Ok(_) => {
                        links += 1;
                        if links > MAX_LINKS {
                            return None;
                        }
                        let target = std::fs::read_link(&next).ok()?;
                        todo.extend(parts(&target, true).into_iter().rev());
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound && !linked => {
                        missing = true;
                        at = next;
                    }
                    Err(_) => return None,
                }
            }
        }
    }
    Some(at)
}

#[cfg(test)]
mod tests {
    use rtveli_model::{PermissionOption, RequestId};
    use serde_json::json;

    use super::*;

    fn request(kind: Option<&str>, paths: &[&Path]) -> PermissionRequest {
        let option = |id: &str, kind| PermissionOption { id: id.into(), name: id.into(), kind };
        PermissionRequest {
            request_id: RequestId(json!(1)),
            title: "Edit".into(),
            options: vec![option("no", PermissionKind::RejectOnce), option("yes", PermissionKind::AllowOnce)],
            mcp_server: None,
            tool_kind: kind.map(String::from),
            paths: paths.iter().map(|p| p.to_path_buf()).collect(),
        }
    }

    /// A folder `ada` in a temporary one, with `src/lib.rs` in it.
    fn workspace() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let place = dir.path().join("ada");
        std::fs::create_dir_all(place.join("src")).unwrap();
        std::fs::write(place.join("src/lib.rs"), "").unwrap();
        (dir, place)
    }

    fn lets(place: &Path, kind: &str, paths: &[&Path]) -> bool {
        allowed_by_access(Access::WorkspaceOnly, place, &request(Some(kind), paths)).is_some()
    }

    #[test]
    fn workspace_only_lets_files_in_the_folder_through_and_nothing_else() {
        let (dir, place) = workspace();
        let mine = place.join("src/lib.rs");
        assert_eq!(
            allowed_by_access(Access::WorkspaceOnly, &place, &request(Some("edit"), &[&mine])).as_deref(),
            Some("yes")
        );
        assert!(lets(&place, "read", &[Path::new("src/new.rs")]), "relative to it, and a file about to be made");
        assert!(lets(&place, "delete", &[&mine]));
        assert!(!lets(&place, "edit", &[&dir.path().join("elsewhere.rs")]));
        assert!(!lets(&place, "edit", &[&place.join("../ada-not/x.rs")]));
        assert!(!lets(&place, "edit", &[&place.join("src/../../x.rs")]), "climbing out");
        assert!(!lets(&place, "edit", &[&place.join("new/../../x.rs")]), "climbing out past a new folder");
        assert!(!lets(&place, "edit", &[&mine, &dir.path().join("x.rs")]), "every file in it");
        assert!(!lets(&place, "execute", &[&mine]), "commands ask");
        assert!(!lets(&place, "edit", &[]), "naming no file");
        assert!(allowed_by_access(Access::WorkspaceOnly, &place, &request(None, &[&mine])).is_none());
    }

    #[test]
    fn a_path_from_a_home_folder_asks() {
        let (_dir, place) = workspace();
        assert!(!lets(&place, "edit", &[Path::new("~/.zshrc")]));
        assert!(!lets(&place, "edit", &[Path::new("~ada/src/lib.rs")]));
    }

    #[test]
    fn a_move_goes_through_only_naming_both_ends_in_the_folder() {
        let (dir, place) = workspace();
        let (from, to) = (place.join("src/lib.rs"), place.join("src/main.rs"));
        assert!(lets(&place, "move", &[&from, &to]));
        assert!(!lets(&place, "move", &[&from]), "one end only");
        assert!(!lets(&place, "move", &[&from, &dir.path().join("out.rs")]));
    }

    #[test]
    fn what_runs_code_or_sets_permissions_asks_at_any_depth() {
        let (_dir, place) = workspace();
        std::fs::create_dir_all(place.join(".git/hooks")).unwrap();
        for guarded in [
            ".git/hooks/pre-commit",
            ".git",
            "sub/.git",
            ".gitmodules",
            ".gitignore",
            ".github/workflows/ci.yml",
            ".GIT/config",
            ".claude/settings.json",
            "sub/.claude/hooks.json",
            ".mcp.json",
            ".vscode/tasks.json",
            ".idea/workspace.xml",
            ".envrc",
            "sub/.envrc",
            ".devcontainer/devcontainer.json",
            ".husky/pre-commit",
            ".codex/config.toml",
            ".gemini/settings.json",
            ".cursor/mcp.json",
            ".opencode/plugin.ts",
            "opencode.json",
        ] {
            assert!(!lets(&place, "edit", &[&place.join(guarded)]), "{guarded}");
            assert!(!lets(&place, "read", &[Path::new(guarded)]), "{guarded}, written relative");
        }
        assert!(lets(&place, "edit", &[&place.join("AGENTS.md")]), "instructions are fine");
        assert!(lets(&place, "edit", &[&place.join("CLAUDE.md")]));
    }

    #[test]
    fn letters_that_fold_to_ascii_ask() {
        let (_dir, place) = workspace();
        std::fs::create_dir_all(place.join(".vscode")).unwrap();
        for folded in [".v\u{17f}code/tasks.json", ".mcp.j\u{17f}on", "\u{212a}eys/notes.md", "src/\u{17f}ub.rs"] {
            assert!(!lets(&place, "edit", &[&place.join(folded)]), "{folded}");
        }
        assert!(lets(&place, "edit", &[&place.join("src/caf\u{e9}.rs")]), "other letters are fine");
    }

    #[test]
    fn a_guarded_folder_spelled_another_way_asks() {
        let (_dir, place) = workspace();
        std::fs::create_dir_all(place.join(".vscode")).unwrap();
        // Where the file system ignores case, `.VsCode` is `.vscode`; elsewhere it's another
        // folder, and asks all the same.
        assert!(!lets(&place, "edit", &[&place.join(".VsCode/tasks.json")]));
    }

    #[test]
    #[cfg(unix)]
    fn a_name_is_taken_as_its_folder_lists_it() {
        let (_dir, place) = workspace();
        let lib = place.join("src/lib.rs");
        let meta = std::fs::symlink_metadata(&lib).unwrap();
        let listed = |name: &str| listed_name(&place.join("src"), std::ffi::OsStr::new(name), &meta);
        assert_eq!(listed("lib.rs").as_deref(), Some(std::ffi::OsStr::new("lib.rs")));
        // Found by another spelling, it's the listed one that counts.
        assert_eq!(listed("l\u{131}b.rs").as_deref(), Some(std::ffi::OsStr::new("lib.rs")));
    }

    #[test]
    #[cfg(unix)]
    fn a_file_with_another_name_asks() {
        let (dir, place) = workspace();
        std::fs::write(dir.path().join("outside.txt"), "").unwrap();
        std::fs::hard_link(dir.path().join("outside.txt"), place.join("inside.txt")).unwrap();
        assert!(!lets(&place, "edit", &[&place.join("inside.txt")]));
        assert!(lets(&place, "edit", &[&place.join("src/lib.rs")]), "one name only");
    }

    #[test]
    #[cfg(unix)]
    fn links_are_followed_where_they_lead() {
        use std::os::unix::fs::symlink;
        let (dir, place) = workspace();
        std::fs::create_dir_all(dir.path().join("outside")).unwrap();
        symlink(dir.path().join("outside"), place.join("out")).unwrap();
        symlink(dir.path().join("nowhere.txt"), place.join("dangling")).unwrap();
        symlink("src", place.join("code")).unwrap();
        symlink(".git", place.join("docs")).unwrap();
        std::fs::create_dir_all(place.join(".git")).unwrap();
        assert!(!lets(&place, "edit", &[&place.join("out/secret.txt")]), "through a link out");
        assert!(!lets(&place, "edit", &[&place.join("dangling")]), "a link to nowhere outside");
        assert!(!lets(&place, "edit", &[&place.join("out/../x.txt")]), "`..` from where the link leads");
        assert!(lets(&place, "edit", &[Path::new("out/../ada/src/lib.rs")]), "back in, as the system resolves it");
        assert!(lets(&place, "edit", &[&place.join("code/lib.rs")]), "a link that stays in");
        assert!(!lets(&place, "edit", &[&place.join("docs/config")]), "a link into .git");
    }

    #[test]
    #[cfg(unix)]
    fn a_link_to_nowhere_inside_still_asks() {
        let (_dir, place) = workspace();
        std::os::unix::fs::symlink(place.join("not-yet.txt"), place.join("later")).unwrap();
        assert!(!lets(&place, "edit", &[&place.join("later")]), "only what resolves fully");
    }

    #[test]
    fn a_plan_card_offers_only_the_modes_the_access_allows() {
        let option = |id: &str| PermissionOption { id: id.into(), name: id.into(), kind: PermissionKind::AllowOnce };
        let card = PermissionRequest {
            options: ["exit-plan-bypass", "exit-plan-auto", "exit-plan-accept-edits", "exit-plan-default", "reject"]
                .map(option)
                .to_vec(),
            ..request(Some("switch_mode"), &[])
        };
        let offered = |access| {
            let mut card = card.clone();
            offer_within(access, &mut card);
            card.options.into_iter().map(|o| o.id).collect::<Vec<_>>()
        };
        assert_eq!(offered(Access::AskFirst), ["exit-plan-default", "reject"]);
        assert_eq!(offered(Access::WorkspaceOnly), ["exit-plan-default", "reject"]);
        assert_eq!(offered(Access::FullAccess).len(), 5);
    }

    #[test]
    fn full_access_lets_anything_through_and_ask_first_nothing() {
        let anything = request(Some("execute"), &[]);
        assert_eq!(allowed_by_access(Access::FullAccess, Path::new(""), &anything).as_deref(), Some("yes"));
        let (_dir, place) = workspace();
        let read = request(Some("read"), &[&place.join("src/lib.rs")]);
        assert_eq!(allowed_by_access(Access::AskFirst, &place, &read), None);
    }
}
