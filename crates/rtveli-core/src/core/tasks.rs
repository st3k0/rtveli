//! The task board. Starting a task posts it in its channel for its agent and moves it to Doing;
//! when that work's turn ends it moves to In review (or back to To do if the turn didn't finish).
//! People move it to Done.

use rtveli_model::{AgentId, ChannelKind, MessageId, Task, TaskError, TaskId, TaskSpec, TaskStatus, Timestamp};
use rtveli_store::StoreError;

use super::Core;
use crate::CoreError;

impl Core {
    /// Every task, oldest first.
    pub fn tasks(&self) -> &[Task] {
        &self.tasks
    }

    fn task_mut(&mut self, id: TaskId) -> Result<&mut Task, CoreError> {
        self.tasks.iter_mut().find(|t| t.id == id).ok_or(CoreError::NoSuchTask)
    }

    fn checked(&self, spec: &TaskSpec) -> Result<TaskSpec, CoreError> {
        let spec = spec.normalized();
        spec.validate()?;
        if let Some(agent) = spec.assignee {
            self.agent(agent).ok_or(StoreError::NoSuchAgent(agent))?;
        }
        if let Some(channel) = spec.channel {
            self.channel(channel).ok_or(StoreError::NoSuchChannel(channel))?;
        }
        Ok(spec)
    }

    pub(super) fn create_task(&mut self, spec: &TaskSpec) -> Result<TaskId, CoreError> {
        let spec = self.checked(spec)?;
        let task = self.store.create_task(&spec)?;
        let id = task.id;
        self.tasks.push(task);
        Ok(id)
    }

    /// Put a task up as an agent's turn answering `asked_in` would: for previews.
    pub fn plan_task(&mut self, spec: &TaskSpec, asked_in: MessageId) -> Result<TaskId, CoreError> {
        let id = self.create_task(spec)?;
        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
            task.asked_in = Some(asked_in);
            self.store.save_task(task)?;
        }
        Ok(id)
    }

    pub(super) fn update_task(&mut self, id: TaskId, spec: &TaskSpec) -> Result<(), CoreError> {
        let spec = self.checked(spec)?;
        let task = self.task_mut(id)?;
        task.spec = spec;
        task.updated_at = Timestamp::now();
        let task = task.clone();
        Ok(self.store.save_task(&task)?)
    }

    pub(super) fn move_task(&mut self, id: TaskId, status: TaskStatus) -> Result<(), CoreError> {
        let task = self.task_mut(id)?;
        task.status = status;
        task.updated_at = Timestamp::now();
        let task = task.clone();
        Ok(self.store.save_task(&task)?)
    }

    pub(super) fn delete_task(&mut self, id: TaskId) -> Result<(), CoreError> {
        self.store.delete_task(id)?;
        self.tasks.retain(|t| t.id != id);
        Ok(())
    }

    /// Post the task in its channel (the assignee's direct channel if it has none) for its
    /// agent, and move it to Doing.
    pub(super) fn start_task(&mut self, id: TaskId) -> Result<(), CoreError> {
        let task = self.tasks.iter().find(|t| t.id == id).cloned().ok_or(CoreError::NoSuchTask)?;
        let agent = task.spec.assignee.ok_or(TaskError::NoAssignee)?;
        let name = self.agent(agent).ok_or(StoreError::NoSuchAgent(agent))?.name().to_string();
        let channel = match task.spec.channel {
            Some(channel) => channel,
            None => self.direct_channel(agent).ok_or(StoreError::NoSuchAgent(agent))?,
        };
        let group = self.channel(channel).is_some_and(|c| c.kind == ChannelKind::Group);
        let mut text = if group { format!("@{name} ") } else { String::new() };
        text.push_str(&format!("**Task:** {}", task.spec.title));
        if !task.spec.notes.is_empty() {
            text.push_str(&format!("\n\n{}", task.spec.notes));
        }
        if let Some(source) = &task.spec.source {
            text.push_str(&format!("\n\nFrom: {source}"));
        }
        let (message, _) = self.post_from_actor(channel, &text, &[], None)?;
        let task = self.task_mut(id)?;
        task.status = TaskStatus::Doing;
        task.message = Some(message);
        task.updated_at = Timestamp::now();
        let task = task.clone();
        Ok(self.store.save_task(&task)?)
    }

    /// The turn answering `message` ended: the task it started, still Doing, moves on.
    pub(super) fn task_turn_ended(&mut self, message: MessageId, stop: &str) {
        let Some(task) = self.tasks.iter_mut().find(|t| t.message == Some(message) && t.status == TaskStatus::Doing)
        else {
            return;
        };
        let finished = stop == "end_turn";
        task.status = if finished { TaskStatus::Review } else { TaskStatus::Todo };
        task.updated_at = Timestamp::now();
        let task = task.clone();
        if let Err(e) = self.store.save_task(&task) {
            tracing::error!("could not keep a task: {e}");
        }
        let channel = task.spec.channel.or_else(|| task.spec.assignee.and_then(|a| self.direct_channel(a)));
        if let Some(channel) = channel {
            let text = if finished {
                format!("The task \u{201c}{}\u{201d} is ready for review.", task.spec.title)
            } else {
                format!("The task \u{201c}{}\u{201d} is back in To do: the turn didn't finish.", task.spec.title)
            };
            self.note(channel, text);
        }
    }

    /// The agent named `name`, for tools.
    fn agent_named(&self, name: &str) -> Option<AgentId> {
        let name = name.trim_start_matches('@').to_lowercase();
        self.agents().iter().find(|a| a.name().to_lowercase() == name).map(|a| a.id)
    }

    // The agents' tools

    pub(super) fn create_task_by_agent(
        &mut self,
        key: super::SessionKey,
        title: &str,
        notes: &str,
        assignee: Option<&str>,
    ) -> Result<String, String> {
        let assignee = match assignee {
            Some(name) => Some(self.agent_named(name).ok_or(format!("No agent is called {name}."))?),
            None => None,
        };
        let spec =
            TaskSpec { title: title.into(), notes: notes.into(), assignee, channel: Some(key.channel), source: None };
        let id = self.create_task(&spec).map_err(|e| e.to_string())?;
        // The message the agent's turn answers: the chat shows the task there, as that message's plan.
        if let Some(asked_in) = self.live.get(&key).and_then(|l| l.origin)
            && let Some(task) = self.tasks.iter_mut().find(|t| t.id == id)
        {
            task.asked_in = Some(asked_in);
            if let Err(e) = self.store.save_task(task) {
                tracing::warn!("could not note where a task was asked: {e}");
            }
        }
        let by = self.agent_name(key.agent);
        self.note(
            key.channel,
            format!("{by} put \u{201c}{}\u{201d} on the board (task #{}).", spec.title.trim(), id.0),
        );
        Ok(format!("Task #{} is on the board, in To do. People start it, or hand it to an agent.", id.0))
    }

    pub(super) fn list_tasks(&self, status: Option<&str>) -> String {
        let wanted = status.and_then(TaskStatus::parse);
        let lines: Vec<String> = self
            .tasks
            .iter()
            .filter(|t| wanted.is_none_or(|w| t.status == w))
            .map(|t| {
                let who =
                    t.spec.assignee.and_then(|a| self.agent(a)).map_or("nobody yet".into(), |a| a.name().to_string());
                format!("#{} [{}] {} ({who})", t.id.0, t.status.label(), t.spec.title)
            })
            .collect();
        if lines.is_empty() { "No tasks.".into() } else { lines.join("\n") }
    }

    /// One task in full, for an agent: its title, status, who does it, where, and its notes.
    pub(super) fn task_details(&self, id: TaskId) -> Result<String, String> {
        let task = self.tasks.iter().find(|t| t.id == id).ok_or("No task has that number. Use list_tasks.")?;
        let who = task.spec.assignee.and_then(|a| self.agent(a)).map_or("nobody yet".into(), |a| a.name().to_string());
        let place = task
            .spec
            .channel
            .and_then(|c| self.channel(c))
            .map_or("its agent's own chat".into(), |c| format!("#{}", c.name()));
        let mut out =
            format!("#{} {}\nStatus: {}. Done by {who}, in {place}.", id.0, task.spec.title, task.status.label());
        if let Some(source) = &task.spec.source {
            out.push_str(&format!("\nFrom: {source}"));
        }
        let notes = task.spec.notes.trim();
        out.push_str(&if notes.is_empty() { "\nNo notes.".to_string() } else { format!("\nNotes:\n{notes}") });
        Ok(out)
    }

    pub(super) fn update_task_by_agent(
        &mut self,
        key: super::SessionKey,
        id: TaskId,
        status: Option<&str>,
        note: Option<&str>,
    ) -> Result<String, String> {
        let by = self.agent_name(key.agent);
        let status = match status {
            Some("done") => return Err("People mark tasks done; move it to review.".into()),
            Some(s) => Some(TaskStatus::parse(s).ok_or(format!("There is no status called {s}."))?),
            None => None,
        };
        let task = self.task_mut(id).map_err(|e| e.to_string())?;
        if let Some(note) = note {
            let gap = if task.spec.notes.is_empty() { "" } else { "\n\n" };
            task.spec.notes = format!("{}{gap}{by}: {note}", task.spec.notes);
        }
        if let Some(status) = status {
            task.status = status;
        }
        task.updated_at = Timestamp::now();
        let task = task.clone();
        self.store.save_task(&task).map_err(|e| e.to_string())?;
        Ok(format!("Task #{} is in {}.", id.0, task.status.label()))
    }
}
