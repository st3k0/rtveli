//! The secrets vault, as the window works with it: Settings → Secrets' list and its editor, and
//! the answers to agents' asks for a secret. A value typed here lives in a secure field until
//! it's saved or put away, then goes; it's never put back in a field, kept in drafts or logged.
//! What the vault holds is the workspace's latest state, so the list stays current.

use std::collections::HashMap;

use rtveli_core::model::{AgentId, ChannelId, MessageId, Secret, SecretId, SecretScope, SecretValue};
use rtveli_core::{Command, SecretReply};
use rtveli_i18n::trf;
use rune::TextEdit;

use super::{App, Followup, focused};

/// An empty field for a value: secure, so the window never shows, copies or keeps it.
pub fn value_field() -> TextEdit {
    TextEdit::default().secure()
}

/// Settings → Secrets: the editor, the delete waiting for its second press, and what the last
/// save said.
#[derive(Default)]
pub struct Secrets {
    pub form: Option<SecretForm>,
    pub confirm_delete: Option<SecretId>,
    /// "GITHUB_TOKEN is saved…", until something else is pressed.
    pub done: Option<String>,
    /// A delete that failed, in the core's words.
    pub error: Option<String>,
}

/// The editor for a new secret, or one being changed.
pub struct SecretForm {
    /// The secret being changed; `None` for a new one.
    pub editing: Option<SecretId>,
    pub name: TextEdit,
    pub value: TextEdit,
    pub revealed: bool,
    /// Every agent gets it, those made later too; else only `picked`.
    pub every: bool,
    pub picked: Vec<AgentId>,
    /// What's wrong with the name, found on Save.
    pub name_error: Option<String>,
    /// A save that failed, in the core's words.
    pub error: Option<String>,
}

impl SecretForm {
    pub fn new() -> SecretForm {
        SecretForm {
            editing: None,
            name: focused(""),
            value: value_field(),
            revealed: false,
            every: true,
            picked: Vec::new(),
            name_error: None,
            error: None,
        }
    }

    fn of(secret: &Secret) -> SecretForm {
        let (every, picked) = match &secret.scope {
            SecretScope::All => (true, Vec::new()),
            SecretScope::Agents(agents) => (false, agents.clone()),
        };
        let mut value = value_field();
        // One that can't be read is opened to be set again: the value is what's missing.
        value.focused = secret.unreadable;
        let mut name = TextEdit::new(&secret.name);
        name.focused = !secret.unreadable;
        SecretForm {
            editing: Some(secret.id),
            name,
            value,
            revealed: false,
            every,
            picked,
            name_error: None,
            error: None,
        }
    }

    /// The name as it will be kept: trimmed, spaces and dashes as `_`, in capitals.
    pub fn normalized(&self) -> String {
        Secret::normalize_name(&self.name.text)
    }

    /// The value typed, trimmed at both ends; empty when nothing was.
    pub fn typed_value(&self) -> &str {
        self.value.text.trim()
    }

    pub fn scope(&self) -> SecretScope {
        if self.every { SecretScope::All } else { SecretScope::Agents(self.picked.clone()) }
    }
}

/// An answer being written to an agent's ask for a secret, shared by its card in the chat and
/// in Waiting on you.
pub struct SecretAsk {
    pub value: TextEdit,
    pub revealed: bool,
    /// Let every agent use it, not just the one that asked.
    pub every: bool,
    /// Replace was pressed on a secret that's already set.
    pub replacing: bool,
}

impl Default for SecretAsk {
    fn default() -> SecretAsk {
        SecretAsk { value: value_field(), revealed: false, every: false, replacing: false }
    }
}

/// `scope` with `agent` in it too.
pub fn scope_with(scope: &SecretScope, agents: &[AgentId]) -> SecretScope {
    match scope {
        SecretScope::All => SecretScope::All,
        SecretScope::Agents(have) => {
            let mut all = have.clone();
            for &agent in agents {
                if !all.contains(&agent) {
                    all.push(agent);
                }
            }
            SecretScope::Agents(all)
        }
    }
}

/// What's wrong with a name typed for a secret, before the core is asked: its form, a name the
/// system sets, or one taken (`except` is the secret being renamed).
pub fn name_problem(app: &App, name: &str, except: Option<SecretId>) -> Option<String> {
    if let Err(e) = Secret::validate_name(name) {
        return Some(e.to_string());
    }
    app.core
        .secrets()
        .iter()
        .any(|s| s.name == name && Some(s.id) != except)
        .then(|| rtveli_core::model::SecretError::Taken(name.to_string()).to_string())
}

impl App {
    /// Put the secrets' forms away, with anything typed in them and every value shown: the part
    /// closed, or the window lost focus (`all` false: only hide what shows).
    pub(super) fn hide_secret_values(&mut self, all: bool) {
        if all {
            self.secrets = Secrets::default();
            self.secret_asks.clear();
        }
        if let Some(form) = &mut self.secrets.form {
            form.revealed = false;
        }
        for ask in self.secret_asks.values_mut() {
            ask.revealed = false;
        }
        self.market.revealed = None;
        self.agent_editor.provider.key_revealed = false;
        self.agent_editor.fallback.key_revealed = false;
    }

    /// Open the editor for a new secret (only one is open at a time).
    pub fn new_secret(&mut self) {
        self.secrets.done = None;
        self.secrets.confirm_delete = None;
        self.secrets.form = Some(SecretForm::new());
    }

    /// Open the editor in place of a secret's row: its name and scope, never its value.
    pub fn edit_secret(&mut self, secret: SecretId) {
        self.secrets.done = None;
        self.secrets.confirm_delete = None;
        if let Some(secret) = self.core.secrets().iter().find(|s| s.id == secret) {
            self.secrets.form = Some(SecretForm::of(secret));
        }
    }

    /// Close the editor; what was typed goes.
    pub fn cancel_secret(&mut self) {
        self.secrets.form = None;
    }

    pub fn toggle_secret_shown(&mut self) {
        if let Some(form) = &mut self.secrets.form {
            form.revealed = !form.revealed;
        }
    }

    /// Every agent, or the ones chosen.
    pub fn set_secret_every(&mut self, every: bool) {
        if let Some(form) = &mut self.secrets.form {
            form.every = every;
        }
    }

    pub fn toggle_secret_agent(&mut self, agent: AgentId) {
        let Some(form) = &mut self.secrets.form else { return };
        if let Some(i) = form.picked.iter().position(|&a| a == agent) {
            form.picked.remove(i);
        } else {
            form.picked.push(agent);
        }
    }

    /// Whether the editor's Add (or Save) can be pressed: a name, a value for a new secret, and
    /// at least one agent when they're chosen.
    pub fn can_save_secret(&self) -> bool {
        let Some(form) = &self.secrets.form else { return false };
        !form.normalized().is_empty()
            && (form.editing.is_some() || !form.typed_value().is_empty())
            && (form.every || !form.picked.is_empty())
    }

    /// Save the editor: a new secret, or a changed one (renamed first, then its value and who
    /// gets it). The list needs the result, so this waits for it.
    pub fn save_secret(&mut self) {
        if !self.can_save_secret() {
            return;
        }
        let Some(form) = &self.secrets.form else { return };
        let name = form.normalized();
        let editing = form.editing;
        if let Some(problem) = name_problem(self, &name, editing) {
            if let Some(form) = &mut self.secrets.form {
                form.name_error = Some(problem);
                form.error = None;
            }
            return;
        }
        let value = form.typed_value().to_string();
        let scope = form.scope();
        let mut commands = Vec::new();
        match editing.and_then(|id| self.core.secrets().into_iter().find(|s| s.id == id)) {
            Some(secret) => {
                if secret.name != name {
                    commands.push(Command::RenameSecret { secret: secret.id, name: name.clone() });
                }
                if !value.is_empty() {
                    commands.push(Command::SetSecret { name: name.clone(), value: SecretValue::new(value), scope });
                } else if secret.scope != scope {
                    commands.push(Command::ScopeSecret { secret: secret.id, scope });
                }
            }
            None if editing.is_some() => {
                if let Some(form) = &mut self.secrets.form {
                    form.error = Some(rtveli_core::model::SecretError::NoSuchSecret.to_string());
                }
                return;
            }
            None => commands.push(Command::SetSecret { name: name.clone(), value: SecretValue::new(value), scope }),
        }
        for command in commands {
            if let Err(e) = self.core.execute(command) {
                if let Some(form) = &mut self.secrets.form {
                    form.error = Some(e.to_string());
                    form.name_error = None;
                    form.revealed = false;
                }
                return;
            }
        }
        tracing::info!(secret = name, "saved a secret from Settings");
        self.secrets.form = None;
        self.secrets.done = Some(trf("{name} is saved. Agents get it the next time they start.", &[("name", &name)]));
    }

    /// The first press asks; the second deletes it, and agents lose it from their next start.
    pub fn delete_secret(&mut self, secret: SecretId) {
        self.secrets.done = None;
        if self.secrets.confirm_delete != Some(secret) {
            self.secrets.confirm_delete = Some(secret);
            return;
        }
        self.secrets.confirm_delete = None;
        if self.secrets.form.as_ref().is_some_and(|f| f.editing == Some(secret)) {
            self.secrets.form = None;
        }
        self.secrets.error = self.core.execute(Command::DeleteSecret { secret }).err().map(|e| e.to_string());
    }

    // Agents' asks

    pub fn secret_ask(&mut self, message: MessageId) -> &mut SecretAsk {
        self.secret_asks.entry(message).or_default()
    }

    pub fn toggle_secret_ask_shown(&mut self, message: MessageId) {
        let ask = self.secret_ask(message);
        ask.revealed = !ask.revealed;
    }

    pub fn toggle_secret_ask_every(&mut self, message: MessageId) {
        let ask = self.secret_ask(message);
        ask.every = !ask.every;
    }

    /// Replace a secret that's set, or go back from it (what was typed goes).
    pub fn replace_secret_ask(&mut self, message: MessageId, replacing: bool) {
        self.secret_asks.insert(message, SecretAsk { replacing, ..SecretAsk::default() });
    }

    /// Set the secret an agent asked for with what was typed: for that agent (or every agent),
    /// replacing one by that name if there is one. Chat answers post, so a server never makes the
    /// window wait.
    pub fn set_secret_ask(&mut self, channel: ChannelId, message: MessageId, name: &str) {
        let Some(ask) = self.secret_asks.get(&message) else { return };
        let value = ask.value.text.trim().to_string();
        if value.is_empty() {
            return;
        }
        let ask_every = ask.every;
        self.secret_asks.remove(&message);
        let replace = self.core.secrets().iter().any(|s| s.name == name);
        // One by that name keeps its scope; "every agent" is offered only for a new one.
        let every = ask_every && !replace;
        let answer = Command::AnswerSecretAsk {
            channel,
            message,
            answer: SecretReply::Set { value: SecretValue::new(value), every, replace },
        };
        tracing::info!(secret = name, "answered an ask for a secret");
        self.post(answer, Followup::Chat);
    }

    /// Let the agent that asked use the secret by that name as it is (joining who may use it).
    pub fn keep_secret_ask(&mut self, channel: ChannelId, message: MessageId) {
        self.secret_asks.remove(&message);
        self.post(Command::AnswerSecretAsk { channel, message, answer: SecretReply::Keep }, Followup::Chat);
    }

    /// Say no to an agent's ask for a secret.
    pub fn decline_secret_ask(&mut self, channel: ChannelId, message: MessageId) {
        self.secret_asks.remove(&message);
        self.post(Command::AnswerSecretAsk { channel, message, answer: SecretReply::No }, Followup::Chat);
    }
}

/// Answers being written to asks, by message.
pub type SecretAsks = HashMap<MessageId, SecretAsk>;
