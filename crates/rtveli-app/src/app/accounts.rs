//! Settings → Providers → Accounts, as the window works with it: the form that adds or changes an
//! account, the step that says how to sign in to a new account's folder, the remove waiting for
//! its second press, and the menu a narrow window puts a row's buttons in. What accounts there
//! are, and which is in use, is the workspace's latest state.

use rtveli_core::model::{Account, AccountError, AccountId, ProviderKind, Secret, SecretId, SignIn};
use rtveli_core::{Command, Outcome, Place};
use rune::{TextEdit, Tx};

use super::{App, focused};

/// What `copied` holds once the sign-in command is copied.
pub const ACCOUNT_COPIED: &str = "account-command";

/// The accounts part: its one open form, and what its list's buttons are in the middle of.
#[derive(Default)]
pub struct AccountsView {
    pub form: Option<AccountForm>,
    /// The account whose Remove was pressed once, waiting for the second press.
    pub confirm_remove: Option<AccountId>,
    /// The account whose menu is open, in a narrow window.
    pub menu: Option<AccountId>,
    /// A remove or move that failed, in the core's words, under that provider's list.
    pub error: Option<(ProviderKind, String)>,
    /// Where typing lands if the form closed as a key arrived: nowhere that's kept.
    scratch: TextEdit,
}

impl AccountsView {
    /// A field of the open form, for the kit to type into.
    pub fn field(&mut self, which: impl Fn(&mut AccountForm) -> &mut TextEdit) -> &mut TextEdit {
        match &mut self.form {
            Some(form) => which(form),
            None => &mut self.scratch,
        }
    }
}

/// The form for a new account, or one being changed.
pub struct AccountForm {
    pub kind: ProviderKind,
    /// The account being changed; `None` for a new one. Set once a new folder account is added,
    /// while the form shows how to sign in there.
    pub editing: Option<AccountId>,
    pub name: TextEdit,
    pub folder: TextEdit,
    /// The folder was typed in: it no longer follows the name.
    pub folder_touched: bool,
    /// Where new accounts' folders go, when this computer knows (not on a server).
    base: Option<String>,
    /// Signs in from a folder of its own; else with a secret.
    pub by_folder: bool,
    pub secret: Option<SecretId>,
    /// The list of secrets is open.
    pub secret_menu: bool,
    /// The variable a custom command reads the secret from.
    pub variable: TextEdit,
    /// What's wrong with the name, as the core said.
    pub name_error: Option<String>,
    /// A save that failed, in the core's words.
    pub error: Option<String>,
    /// A new folder account was added: the form shows how to sign in there, and Done.
    pub signing_in: bool,
}

impl AccountForm {
    fn new(kind: ProviderKind, base: Option<String>) -> AccountForm {
        let mut form = AccountForm {
            kind,
            editing: None,
            name: focused(""),
            folder: TextEdit::default(),
            folder_touched: false,
            base,
            by_folder: kind.account_folder_variable().is_some(),
            secret: None,
            secret_menu: false,
            variable: TextEdit::default(),
            name_error: None,
            error: None,
            signing_in: false,
        };
        form.follow_name();
        form
    }

    fn of(account: &Account) -> AccountForm {
        let (by_folder, folder, secret, variable) = match &account.sign_in {
            // As saved: it goes back as it is on Save, and a server's path isn't this computer's
            // to shorten.
            SignIn::Folder { path } => (true, path.clone(), None, String::new()),
            SignIn::Secret { secret, variable } => {
                (false, String::new(), Some(*secret), variable.clone().unwrap_or_default())
            }
        };
        AccountForm {
            kind: account.kind,
            editing: Some(account.id),
            name: focused(&account.name),
            folder: TextEdit::new(&folder),
            folder_touched: true,
            base: None,
            by_folder,
            secret,
            secret_menu: false,
            variable: TextEdit::new(&variable),
            name_error: None,
            error: None,
            signing_in: false,
        }
    }

    /// Until the folder is typed in, it's the one Rtveli would make for the name.
    fn follow_name(&mut self) {
        if self.folder_touched {
            return;
        }
        if let Some(base) = &self.base {
            let folder = Account::default_folder(base, self.kind, &self.name.text);
            self.folder = TextEdit::new(crate::ui::tidy_path(std::path::Path::new(&folder)));
        }
    }

    /// Whether the kind offers both ways to sign in.
    pub fn offers_both(&self) -> bool {
        self.kind.account_folder_variable().is_some() && self.kind.takes_account_secrets()
    }

    /// The variable as it will be kept: in capitals, spaces and dashes as `_`.
    pub fn normalized_variable(&self) -> String {
        Secret::normalize_name(&self.variable.text)
    }

    fn sign_in(&self) -> Option<SignIn> {
        if self.by_folder {
            // A folder left as Rtveli would make it goes empty: the core makes that one.
            let path = if self.folder_touched { self.folder.text.trim().to_string() } else { String::new() };
            return Some(SignIn::Folder { path });
        }
        let variable = (self.kind == ProviderKind::Custom).then(|| self.normalized_variable());
        Some(SignIn::Secret { secret: self.secret?, variable })
    }
}

impl App {
    /// Open the form for a new account on `kind` (only one form is open at a time).
    pub fn new_account(&mut self, kind: ProviderKind) {
        let base = match (self.core.place(), &self.places) {
            (Place::Here, Some(places)) => Some(places.data().join("accounts").to_string_lossy().into_owned()),
            _ => None,
        };
        self.accounts = AccountsView { form: Some(AccountForm::new(kind, base)), ..AccountsView::default() };
    }

    /// Open the form in place of an account's row.
    pub fn edit_account(&mut self, id: AccountId) {
        let form = self.core.accounts().iter().find(|a| a.id == id).map(AccountForm::of);
        self.accounts = AccountsView { form, ..AccountsView::default() };
    }

    /// Close the form; what was typed goes.
    pub fn cancel_account(&mut self) {
        self.accounts.form = None;
    }

    /// The form's name changed: its error goes, and an untouched folder follows it.
    pub fn account_name_changed(&mut self) {
        if let Some(form) = &mut self.accounts.form {
            form.name_error = None;
            form.follow_name();
        }
    }

    pub fn account_folder_changed(&mut self) {
        if let Some(form) = &mut self.accounts.form {
            form.folder_touched = true;
        }
    }

    /// Its own folder, or a token or key from Secrets.
    pub fn set_account_by_folder(&mut self, by_folder: bool) {
        if let Some(form) = &mut self.accounts.form {
            form.by_folder = by_folder;
            form.error = None;
        }
    }

    pub fn toggle_account_secret_menu(&mut self) {
        if let Some(form) = &mut self.accounts.form {
            form.secret_menu = !form.secret_menu;
        }
    }

    pub fn close_account_secret_menu(&mut self) {
        if let Some(form) = &mut self.accounts.form {
            form.secret_menu = false;
        }
    }

    /// The secret named `name`, chosen from the list.
    pub fn choose_account_secret(&mut self, name: &str) {
        let secret = self.core.secrets().into_iter().find(|s| s.name == name).map(|s| s.id);
        if let Some(form) = &mut self.accounts.form {
            form.secret = secret;
            form.secret_menu = false;
            form.error = None;
        }
    }

    /// Whether Add (or Save) can be pressed: a name, and a secret (with its variable, for a
    /// custom command) when it signs in with one. A folder left empty is made by Rtveli.
    pub fn can_save_account(&self) -> bool {
        let Some(form) = &self.accounts.form else { return false };
        if form.signing_in || Account::normalize_name(&form.name.text).is_empty() {
            return false;
        }
        form.by_folder
            || (form.secret.is_some() && (form.kind != ProviderKind::Custom || !form.normalized_variable().is_empty()))
    }

    /// Save the form. A new folder account then shows how to sign in there, so this waits for the
    /// saved account.
    pub fn save_account(&mut self) {
        if !self.can_save_account() {
            return;
        }
        let Some(form) = &self.accounts.form else { return };
        let (kind, id, adding) = (form.kind, form.editing, form.editing.is_none());
        let name = Account::normalize_name(&form.name.text);
        let Some(sign_in) = form.sign_in() else { return };
        let by_folder = matches!(sign_in, SignIn::Folder { .. });
        match self.core.execute(Command::SaveAccount { id, kind, name: name.clone(), sign_in }) {
            Ok(Outcome::AccountSaved(saved)) if adding && by_folder => {
                tracing::info!(provider = kind.label(), "added an account from Settings");
                if let Some(form) = &mut self.accounts.form {
                    form.editing = Some(saved);
                    form.signing_in = true;
                    form.error = None;
                    form.name_error = None;
                }
            }
            Ok(_) => {
                tracing::info!(provider = kind.label(), "saved an account from Settings");
                self.accounts.form = None;
            }
            Err(e) => {
                let said = e.to_string();
                let about_name = said == AccountError::BadName.to_string()
                    || said == AccountError::Taken { provider: kind.label().to_string(), name }.to_string();
                if let Some(form) = &mut self.accounts.form {
                    if about_name {
                        form.name_error = Some(said);
                        form.error = None;
                    } else {
                        form.error = Some(said);
                        form.name_error = None;
                    }
                }
            }
        }
    }

    /// The sign-in step's Done: the form closes.
    pub fn account_done(&mut self) {
        self.accounts.form = None;
    }

    /// What to run to sign in to the folder of the account the form is on, as saved.
    pub fn account_command(&self) -> Option<rtveli_core::model::SignInCommand> {
        let id = self.accounts.form.as_ref()?.editing?;
        let account = self.core.accounts().into_iter().find(|a| a.id == id)?;
        match &account.sign_in {
            SignIn::Folder { path } if !path.is_empty() => SignIn::command(account.kind, path),
            _ => None,
        }
    }

    /// Copy the sign-in command; its button says so.
    pub fn copy_account_command(&mut self, tx: &mut Tx) {
        if let Some(command) = self.account_command() {
            self.copy(ACCOUNT_COPIED.into(), &command.command, tx);
        }
    }

    /// The first press asks; the second removes it, and agents on it move to the next account.
    pub fn remove_account(&mut self, id: AccountId) {
        self.accounts.menu = None;
        if self.accounts.confirm_remove != Some(id) {
            self.accounts.confirm_remove = Some(id);
            return;
        }
        self.accounts.confirm_remove = None;
        if self.accounts.form.as_ref().is_some_and(|f| f.editing == Some(id)) {
            self.accounts.form = None;
        }
        let Some(kind) = self.core.accounts().iter().find(|a| a.id == id).map(|a| a.kind) else { return };
        self.accounts.error = self.core.execute(Command::RemoveAccount { id }).err().map(|e| (kind, e.to_string()));
    }

    /// Move an account one place sooner (`up`) or later in its provider's list.
    pub fn move_account(&mut self, id: AccountId, up: bool) {
        self.accounts.menu = None;
        self.accounts.confirm_remove = None;
        let accounts = self.core.accounts();
        let Some(kind) = accounts.iter().find(|a| a.id == id).map(|a| a.kind) else { return };
        let ids: Vec<AccountId> = accounts.iter().filter(|a| a.kind == kind).map(|a| a.id).collect();
        let Some(at) = ids.iter().position(|&a| a == id) else { return };
        let to = if up { at.checked_sub(1) } else { (at + 1 < ids.len()).then_some(at + 1) };
        let Some(to) = to else { return };
        self.accounts.error = self.core.execute(Command::MoveAccount { id, to }).err().map(|e| (kind, e.to_string()));
    }

    /// Open or close a row's menu, in a narrow window.
    pub fn toggle_account_menu(&mut self, id: AccountId) {
        self.accounts.menu = if self.accounts.menu == Some(id) { None } else { Some(id) };
    }

    pub fn close_account_menu(&mut self) {
        self.accounts.menu = None;
    }
}
