//! History put in as it was, for the demo workspace: messages at their own times and a workflow
//! run that already went. Nothing here starts an agent or makes a session, so a real turn later
//! starts fresh.

use rtveli_model::{AgentId, Author, ChannelId, MessageBody, MessageId, Run, RunId, ThreadId, Timestamp};
use rtveli_store::StoreError;

use super::{Core, Worktrees};
use crate::CoreError;

impl Core {
    /// Add a message to a main chat (`thread: None`) or a thread, said at `at`. Times should only
    /// grow within a conversation: it reads in the order messages were added.
    pub(crate) fn seed_message(
        &mut self,
        channel: ChannelId,
        thread: Option<ThreadId>,
        author: Author,
        body: MessageBody,
        at: Timestamp,
    ) -> Result<MessageId, CoreError> {
        let conversation = self.conversations.get_mut(&(channel, thread)).ok_or(StoreError::NoSuchChannel(channel))?;
        Ok(conversation.push_at(&self.store, author, body, at)?)
    }

    /// Delete an agent as [`Command::DeleteAgent`](crate::Command::DeleteAgent) does, but leave
    /// its worktrees on disk: a demo's reset mustn't discard work someone did on a real
    /// repository after switching a demo agent to a real provider.
    pub(crate) fn delete_agent_keeping_worktrees(&mut self, agent: AgentId) -> Result<(), CoreError> {
        self.delete_agent(agent, Worktrees::Keep)
    }

    /// [`Core::delete_agent_keeping_worktrees`], for a channel and its threads' worktrees.
    pub(crate) fn delete_channel_keeping_worktrees(&mut self, channel: ChannelId) -> Result<(), CoreError> {
        self.delete_channel(channel, Worktrees::Keep)
    }

    /// The computer's time zone, which schedules and the demo's clock times go by.
    pub(crate) fn time_zone(&self) -> &jiff::tz::TimeZone {
        &self.tz
    }

    /// Keep a run that is over as its workflow's latest. Returns its id.
    pub(crate) fn seed_run(&mut self, run: Run) -> Result<RunId, CoreError> {
        let id = self.store.insert_run(&run)?;
        self.last_runs.insert(run.workflow, Run { id, ..run });
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command as Process;
    use std::sync::Arc;

    use rtveli_model::{AgentSpec, Provider};

    use crate::{Command, Core, Outcome};

    fn git(dir: &Path, args: &[&str]) {
        let out = Process::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    /// Someone switched a demo agent to a real repository, and it has a worktree there with work
    /// in it: resetting the demo deletes the agent but leaves the worktree.
    #[test]
    fn resetting_the_demo_leaves_worktrees_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("app");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(
            &repo,
            &["-c", "user.email=t@example.com", "-c", "user.name=T", "commit", "-q", "--allow-empty", "-m", "first"],
        );
        let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
        let spec = AgentSpec {
            name: "Giorgi".into(),
            provider: Provider::Custom { command: "my-agent".into() },
            folder: repo.clone(),
            isolated: true,
            ..AgentSpec::default()
        };
        let Outcome::AgentCreated(id) = core.execute(Command::CreateAgent { spec }).unwrap() else { panic!() };
        let agent = core.agent(id).cloned().unwrap();
        let channel = core.direct_channel(id).unwrap();
        let tree = core.workplace(&agent, channel);
        assert_ne!(tree, repo, "it works in a worktree of its own");
        std::fs::write(tree.join("draft.txt"), "not committed\n").unwrap();

        crate::demo::seed(&mut core, Path::new("/demo/rtveli"), &dir.path().join("agents"), None).unwrap();
        assert!(core.agents().iter().all(|a| a.spec.folder != repo), "the agent went");
        assert_eq!(std::fs::read_to_string(tree.join("draft.txt")).unwrap(), "not committed\n");
    }
}
