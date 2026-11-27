//! What a server's owners hand out, in Settings: invites (Workspace → People) and webhooks. Each
//! makes a secret address that shows once, to copy, until the part closes; each removal takes two
//! presses. The lists themselves are the server's latest state, so they stay current.

use rtveli_core::Command;
use rtveli_core::Outcome;
use rtveli_core::model::{AgentId, HookId, HookSpec, PersonId};
use rtveli_i18n::trf;
use rune::{TextEdit, Tx};

use super::App;

/// A secret address made just now: whose (or what) it is, and the address. It isn't shown again.
#[derive(Clone, Debug, PartialEq)]
pub struct Secret {
    pub name: String,
    pub address: String,
}

/// The invite form.
#[derive(Default)]
pub struct People {
    pub name: TextEdit,
    pub invited: Option<Secret>,
    /// The person whose Remove was pressed once, waiting for the second press.
    pub confirm_remove: Option<PersonId>,
    pub error: Option<String>,
}

/// The new-webhook form.
#[derive(Default)]
pub struct Hooks {
    pub name: TextEdit,
    pub assignee: Option<AgentId>,
    /// Start its tasks at once (they need an assignee).
    pub start: bool,
    pub made: Option<Secret>,
    pub confirm_delete: Option<HookId>,
    pub error: Option<String>,
}

/// What `copied` holds once a secret address is copied.
pub const INVITE_COPIED: &str = "invite-link";
pub const HOOK_COPIED: &str = "hook-address";

impl App {
    /// Forget the forms, and the addresses they showed: a part of Settings opened or closed.
    pub fn reset_secrets(&mut self) {
        self.people = People::default();
        self.hooks = Hooks::default();
        self.accounts = super::AccountsView::default();
        self.reset_phone_secret();
        self.hide_secret_values(true);
    }

    /// Invite the person named in the form; their link shows until the part closes.
    pub fn invite(&mut self) {
        let name = self.people.name.text.trim().to_string();
        match self.core.invite_member(&name) {
            Ok((person, link)) => {
                self.people =
                    People { invited: Some(Secret { name: person.name, address: link }), ..People::default() };
                self.copied = None;
            }
            Err(e) => self.people.error = Some(e.to_string()),
        }
    }

    pub fn copy_invite(&mut self, tx: &mut Tx) {
        if let Some(secret) = self.people.invited.clone() {
            self.copy(INVITE_COPIED.into(), &secret.address, tx);
        }
    }

    /// The first press asks; the second removes them, and their link stops working.
    pub fn remove_person(&mut self, person: PersonId) {
        if self.people.confirm_remove != Some(person) {
            self.people.confirm_remove = Some(person);
            return;
        }
        self.people.confirm_remove = None;
        self.people.error = self.core.remove_member(person).err().map(|e| e.to_string());
    }

    pub fn choose_hook_assignee(&mut self, agent: Option<AgentId>) {
        self.hooks.assignee = agent;
        if agent.is_none() {
            self.hooks.start = false;
        }
    }

    /// Make the form's webhook; its address shows until the part closes.
    pub fn create_hook(&mut self) {
        let spec = HookSpec {
            name: self.hooks.name.text.trim().to_string(),
            assignee: self.hooks.assignee,
            channel: None,
            start: self.hooks.start && self.hooks.assignee.is_some(),
        };
        let name = spec.name.clone();
        match self.core.execute(Command::CreateHook { spec }) {
            Ok(Outcome::HookCreated { token, .. }) => {
                let base = self.core.server_url().unwrap_or_default();
                let address = format!("{base}/api/hooks/{token}");
                self.hooks = Hooks { made: Some(Secret { name, address }), ..Hooks::default() };
                self.copied = None;
            }
            Ok(other) => {
                self.hooks.error = Some(trf("The server answered {answer}.", &[("answer", &format!("{other:?}"))]))
            }
            Err(e) => self.hooks.error = Some(e.to_string()),
        }
    }

    pub fn copy_hook(&mut self, tx: &mut Tx) {
        if let Some(secret) = self.hooks.made.clone() {
            self.copy(HOOK_COPIED.into(), &secret.address, tx);
        }
    }

    /// The first press asks; the second deletes it, and its address stops working.
    pub fn delete_hook(&mut self, hook: HookId) {
        if self.hooks.confirm_delete != Some(hook) {
            self.hooks.confirm_delete = Some(hook);
            return;
        }
        self.hooks.confirm_delete = None;
        self.hooks.error = self.core.execute(Command::DeleteHook { hook }).err().map(|e| e.to_string());
    }
}
