//! The task board: tasks people (or agents) put up, started for an agent, moved along as the
//! agent's turn ends and a person checks the work.

use rtveli_core::Command;
use rtveli_core::model::{AgentId, ChannelId, TaskId, TaskSpec, TaskStatus};
use rtveli_i18n::{tr, trn};
use rune::TextEdit;

use super::{App, Confirm, Followup, Pane, Section, focused};

/// The task being written: a new one, or (`editing`) one on the board.
#[derive(Default)]
pub struct TaskForm {
    pub open: bool,
    pub editing: Option<TaskId>,
    pub title: TextEdit,
    pub notes: TextEdit,
    pub assignee: Option<AgentId>,
    pub channel: Option<ChannelId>,
    pub error: Option<String>,
}

/// The board's import of GitHub issues: choosing whose repository, then what it did.
#[derive(Default)]
pub struct Import {
    pub choosing: bool,
    /// What the last import did, or why it couldn't.
    pub note: Option<String>,
}

impl App {
    pub fn open_board(&mut self) {
        if !self.may_leave() {
            return;
        }
        self.section = Section::Tasks;
        self.pane = Pane::Board;
        self.error = None;
    }

    pub fn new_task(&mut self) {
        self.open_board();
        if self.pane != Pane::Board {
            return;
        }
        self.task_form = TaskForm { open: true, title: focused(""), ..TaskForm::default() };
    }

    pub fn edit_task(&mut self, id: TaskId) {
        let Some(task) = self.core.tasks().iter().find(|t| t.id == id) else { return };
        let spec = task.spec.clone();
        self.open_board();
        if self.pane != Pane::Board {
            return;
        }
        self.task_form = TaskForm {
            open: true,
            editing: Some(id),
            title: focused(&spec.title),
            notes: TextEdit::new(&spec.notes),
            assignee: spec.assignee,
            channel: spec.channel,
            error: None,
        };
    }

    pub fn choose_task_assignee(&mut self, agent: Option<AgentId>) {
        self.task_form.assignee = agent;
    }

    pub fn choose_task_channel(&mut self, channel: Option<ChannelId>) {
        self.task_form.channel = channel;
    }

    pub fn save_task(&mut self) {
        let form = &self.task_form;
        let source = form.editing.and_then(|id| self.core.tasks().iter().find(|t| t.id == id)?.spec.source.clone());
        let spec = TaskSpec {
            title: form.title.text.clone(),
            notes: form.notes.text.clone(),
            assignee: form.assignee,
            channel: form.channel,
            source,
        };
        let command = match form.editing {
            Some(task) => Command::UpdateTask { task, spec },
            None => Command::CreateTask { spec },
        };
        match self.core.execute(command) {
            Ok(_) => self.task_form = TaskForm::default(),
            Err(e) => self.task_form.error = Some(e.to_string()),
        }
    }

    pub fn toggle_import(&mut self) {
        self.import.choosing = !self.import.choosing;
        self.import.note = None;
    }

    /// Put the open issues of the agent's GitHub repository on the board, for it.
    pub fn import_issues(&mut self, agent: AgentId) {
        self.import.choosing = false;
        self.import.note = Some(match self.core.execute(Command::ImportIssues { agent }) {
            Ok(rtveli_core::Outcome::Imported { count: 0 }) => {
                tr("Nothing new: every open issue is on the board already.")
            }
            Ok(rtveli_core::Outcome::Imported { count }) => {
                trn(count as u64, "Put {n} issue on the board.", "Put {n} issues on the board.", &[])
            }
            Ok(_) => String::new(),
            Err(e) => e.to_string(),
        });
    }

    pub fn cancel_task(&mut self) {
        self.task_form = TaskForm::default();
        self.confirming = None;
    }

    pub fn start_task(&mut self, task: TaskId) {
        self.post(Command::StartTask { task }, Followup::Chat);
    }

    pub fn move_task(&mut self, task: TaskId, status: TaskStatus) {
        self.post(Command::MoveTask { task, status }, Followup::Chat);
    }

    /// The first press asks; the second deletes the task and closes its form.
    pub fn delete_task(&mut self, task: TaskId) {
        if !self.confirmed(Confirm::Task(task)) {
            return;
        }
        self.post(Command::DeleteTask { task }, Followup::Chat);
        self.cancel_task();
    }

    /// Where the task is worked on: its channel, or its agent's direct one.
    pub fn open_task_chat(&mut self, task: TaskId) {
        let Some(task) = self.core.tasks().iter().find(|t| t.id == task) else { return };
        let channel = task.spec.channel.or_else(|| task.spec.assignee.and_then(|a| self.core.direct_channel(a)));
        if let Some(channel) = channel {
            self.section = Section::Chats;
            self.open_channel(channel);
        }
    }
}
