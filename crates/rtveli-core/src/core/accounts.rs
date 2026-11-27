//! More accounts per provider, used in turn. Each kind of provider has a pool: this computer's
//! own sign-in (`None`) first, then the accounts added to it in their order. A session starts on
//! the first that hasn't hit its limit; when a turn hits one, the agent carries on with the next,
//! on the same provider and model, before its fallback is tried.
//!
//! Limits are kept in memory, as plan usage is: after a restart the next limit finds them again.

use std::path::{Path, PathBuf};

use rtveli_agents::Env;
use rtveli_model::{
    Account, AccountEnv, AccountError, AccountId, AgentId, ProviderKind, SignIn, SignInCommand, Timestamp, UsageWindow,
};

use super::Core;
use super::turns::SessionKey;
use super::workflow_runs::RunAt;
use crate::command::{CoreError, Outcome};

/// How long an account rests after a limit that doesn't say when it ends.
const REST_MS: i64 = 60 * 60 * 1000;

impl Core {
    /// The accounts added to providers, each provider's in the order they're used.
    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    pub fn account(&self, id: AccountId) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }

    /// When an account's limit ends (`None`: the computer's own sign-in), if it's at its limit now.
    pub fn account_limit(&self, kind: ProviderKind, account: Option<AccountId>) -> Option<Timestamp> {
        self.limited.get(&(kind, account)).copied().filter(|&until| until > Timestamp::now())
    }

    /// The account new sessions on `kind` use now (`None`: the computer's own sign-in): the first
    /// in the pool that isn't at its limit; if all are, the one whose limit ends first.
    pub fn account_in_use(&self, kind: ProviderKind) -> Option<AccountId> {
        let mut soonest: Option<(Timestamp, Option<AccountId>)> = None;
        for account in self.pool(kind) {
            match self.account_limit(kind, account) {
                None => return account,
                Some(until) => {
                    if soonest.is_none_or(|(at, _)| until < at) {
                        soonest = Some((until, account));
                    }
                }
            }
        }
        soonest.and_then(|(_, account)| account)
    }

    /// How much of an account's plan is used (`None`: the computer's own sign-in), as its
    /// sessions last said.
    pub fn plan_usage_of(&self, kind: ProviderKind, account: Option<AccountId>) -> &[UsageWindow] {
        self.plan_usage.get(&(kind, account)).map_or(&[], Vec::as_slice)
    }

    /// Every account's plan usage that a session reported, by kind and account.
    pub(crate) fn all_plan_usage(&self) -> impl Iterator<Item = (ProviderKind, Option<AccountId>, &[UsageWindow])> {
        self.plan_usage.iter().map(|(&(kind, account), windows)| (kind, account, windows.as_slice()))
    }

    /// What to run to sign in to an account kept in a folder.
    pub fn sign_in_command(&self, account: &Account) -> Option<SignInCommand> {
        match &account.sign_in {
            SignIn::Folder { path } => SignIn::command(account.kind, path),
            SignIn::Secret { .. } => None,
        }
    }

    /// The pool for `kind`, in order: the own sign-in, then each account that can sign in now (one
    /// whose secret's value doesn't open can't).
    fn pool(&self, kind: ProviderKind) -> impl Iterator<Item = Option<AccountId>> + '_ {
        let added = self
            .accounts
            .iter()
            .filter(move |a| a.kind == kind && kind.takes_accounts())
            .filter(|a| self.account_vars(a).is_some())
            .map(|a| Some(a.id));
        std::iter::once(None).chain(added)
    }

    /// The variables that sign the provider's program in to `account`; `None` when its secret
    /// can't be read.
    fn account_vars(&self, account: &Account) -> Option<AccountEnv> {
        let value = match &account.sign_in {
            SignIn::Secret { secret, .. } => self.secret_value(*secret),
            SignIn::Folder { .. } => None,
        };
        account.environment(value)
    }

    /// The environment for a session of `agent` on `kind`: its secrets, with the account the pool
    /// gives now signed in over any secret of the same name. Model probes don't come here: they
    /// keep to the own sign-in.
    pub(super) fn session_env(&self, agent: AgentId, kind: ProviderKind) -> (Env, Option<AccountId>) {
        let mut env = self.env_for(agent);
        let account = self.account_in_use(kind);
        // An added account leaves out the provider's other sign-ins; the own sign-in keeps
        // whatever the computer and Secrets give it.
        if let Some(signed) = account.and_then(|id| self.account(id)).and_then(|a| self.account_vars(a)) {
            for name in signed.unset {
                env.unset(name);
            }
            for (name, value) in signed.set {
                env.set(name, value);
            }
            if let Some(home) = account.and_then(|id| self.gemini_key_home(id)) {
                env.set("GEMINI_CLI_HOME", home.to_string_lossy());
            }
        }
        (env, account)
    }

    /// For a Gemini account signing in with a key: a home of Rtveli's own whose settings choose
    /// the key. Gemini CLI takes the auth type saved in `~/.gemini/settings.json` over
    /// `GEMINI_API_KEY`, so with the person's own home a saved Google sign-in would win.
    fn gemini_key_home(&self, account: AccountId) -> Option<PathBuf> {
        let account = self.account(account)?;
        if account.kind != ProviderKind::Gemini || !matches!(account.sign_in, SignIn::Secret { .. }) {
            return None;
        }
        let home = self.accounts_folder.join(format!("gemini-key-{}", account.id.0));
        let settings = home.join(".gemini").join("settings.json");
        if !settings.exists() {
            let written = settings
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&settings, Account::GEMINI_KEY_SETTINGS));
            if let Err(e) = written {
                tracing::warn!(path = %settings.display(), "could not make a Gemini home for a key: {e}");
                return None;
            }
        }
        Some(home)
    }

    /// An account's name as the chat says it.
    fn account_label(&self, account: Option<AccountId>) -> String {
        match account.and_then(|id| self.account(id)) {
            Some(a) => a.name.clone(),
            None => Account::OWN_SIGN_IN.to_string(),
        }
    }

    /// A turn in `key` hit the plan's limit: mark the session's account as resting until the
    /// limit ends. When another account of the provider can carry on, move the agent there (same
    /// provider and model) and say so: `true`. `ended` is the turn that hit it, to run again.
    pub(super) fn next_account(&mut self, key: SessionKey, limit: &str, ended: Option<Option<RunAt>>) -> bool {
        let Some(agent) = self.agent(key.agent).cloned() else { return false };
        let kind = self.provider_of(&agent).kind();
        let Some(from) = self.live.get(&key).map(|l| l.account) else { return false };
        let until = self.limit_ends(kind, from, limit);
        self.limited.insert((kind, from), until);
        let to = self.account_in_use(kind);
        if to == from || self.account_limit(kind, to).is_some() {
            return false;
        }
        let provider = kind.label();
        let name = agent.name().to_string();
        tracing::info!(agent = %agent.id, provider, ?from, ?to, "plan limit reached; moving to another account");
        let reason = format!(
            "Your {provider} plan hit its limit on one account, so Rtveli moved you to another {provider} account to \
             carry on."
        );
        let note = format!(
            "{name}'s {provider} plan hit its limit on \u{201c}{}\u{201d}, so {name} carries on with the account \
             \u{201c}{}\u{201d}.",
            self.account_label(from),
            self.account_label(to)
        );
        match ended {
            Some(run) => self.restart(agent.id, &reason, &note, Some((key, run))),
            None => {
                self.note_at(key.at(), note.clone());
                self.restart(agent.id, &reason, &note, None);
                self.start_next(key);
            }
        }
        true
    }

    /// When a limit ends: when the provider's message says, if that's still ahead; else when the
    /// account's fullest plan window starts again; else in an hour.
    fn limit_ends(&self, kind: ProviderKind, account: Option<AccountId>, limit: &str) -> Timestamp {
        let now = Timestamp::now();
        if let Some(at) = rtveli_agents::limit_resets_at(limit).and_then(|s| s.checked_mul(1000)).map(Timestamp)
            && at > now
        {
            return at;
        }
        let full = self
            .plan_usage_of(kind, account)
            .iter()
            .filter(|w| w.used_percent >= 99.0)
            .filter_map(|w| w.resets_at)
            .filter(|&at| at > now)
            .max();
        full.unwrap_or(Timestamp(now.0.saturating_add(REST_MS)))
    }

    /// Add an account (`id: None`) or change one. Saving clears its limit: it's tried again.
    pub(super) fn save_account(
        &mut self,
        id: Option<AccountId>,
        kind: ProviderKind,
        name: &str,
        sign_in: SignIn,
    ) -> Result<Outcome, CoreError> {
        let name = Account::normalize_name(name);
        Account::validate(kind, &name, &sign_in)?;
        if let Some(id) = id {
            let old = self.account(id).ok_or(AccountError::NoSuchAccount)?;
            if old.kind != kind {
                return Err(AccountError::KindChanged.into());
            }
        }
        // Checked here as well as by the store, so a taken name makes no folder.
        let lower = name.to_lowercase();
        if self.accounts.iter().any(|a| a.kind == kind && Some(a.id) != id && a.name.to_lowercase() == lower) {
            return Err(AccountError::Taken { provider: kind.label().to_string(), name }.into());
        }
        let sign_in = match sign_in {
            SignIn::Folder { path } => {
                let path = match path.trim() {
                    "" => self.free_default_folder(kind, &name, id),
                    given => expand_home(given),
                };
                // `~/` with no home folder, or another system's path (`C:\…` on a Mac).
                if !path.is_absolute() {
                    return Err(AccountError::RelativeFolder.into());
                }
                super::ensure_folder(&path)?;
                SignIn::Folder { path: path.to_string_lossy().into_owned() }
            }
            SignIn::Secret { secret, variable } => {
                if !self.secrets.saved.iter().any(|s| s.id == secret) {
                    return Err(AccountError::NoSuchSecret.into());
                }
                SignIn::Secret { secret, variable }
            }
        };
        let id = match id {
            Some(id) => {
                self.store.update_account(&Account { id, kind, name: name.clone(), sign_in })?;
                id
            }
            None => self.store.add_account(kind, &name, &sign_in)?,
        };
        self.accounts = self.store.accounts()?;
        self.limited.remove(&(kind, Some(id)));
        // Made now, so a problem shows in the log before the account is needed; and again at a
        // session's start if it has gone.
        let _ = self.gemini_key_home(id);
        tracing::info!(provider = kind.label(), account = %id, "account saved");
        Ok(Outcome::AccountSaved(id))
    }

    /// The default folder for a new account, `-2`, `-3`… after it while another account has it
    /// ("Work 2" and "work-2" would share one).
    fn free_default_folder(&self, kind: ProviderKind, name: &str, id: Option<AccountId>) -> PathBuf {
        let base = Account::default_folder(&self.accounts_folder.to_string_lossy(), kind, name);
        let taken = |path: &str| {
            self.accounts
                .iter()
                .any(|a| Some(a.id) != id && matches!(&a.sign_in, SignIn::Folder { path: p } if p == path))
        };
        let mut path = base.clone();
        let mut n = 2;
        while taken(&path) {
            path = format!("{base}-{n}");
            n += 1;
        }
        PathBuf::from(path)
    }

    /// Remove an account. Agents working on it carry on with the next one.
    pub(super) fn remove_account(&mut self, id: AccountId) -> Result<Outcome, CoreError> {
        let account = self.account(id).cloned().ok_or(AccountError::NoSuchAccount)?;
        self.store.delete_account(id)?;
        self.accounts = self.store.accounts()?;
        self.limited.remove(&(account.kind, Some(id)));
        self.plan_usage.remove(&(account.kind, Some(id)));
        let mut on_it: Vec<AgentId> =
            self.live.iter().filter(|(_, l)| l.account == Some(id)).map(|(k, _)| k.agent).collect();
        on_it.sort();
        on_it.dedup();
        let provider = account.kind.label();
        for agent in on_it {
            let name = self.agent_name(agent);
            let reason = format!(
                "The {provider} account you were on was removed, so Rtveli moved you to another {provider} account to \
                 carry on."
            );
            let note = format!(
                "The account \u{201c}{}\u{201d} was removed, so {name} carries on with \u{201c}{}\u{201d}.",
                account.name,
                self.account_label(self.account_in_use(account.kind))
            );
            self.restart(agent, &reason, &note, None);
        }
        tracing::info!(provider, account = %id, "account removed");
        Ok(Outcome::Done)
    }

    /// Move an account to place `to` in its provider's list (0: first after the own sign-in).
    pub(super) fn move_account(&mut self, id: AccountId, to: usize) -> Result<Outcome, CoreError> {
        let kind = self.account(id).ok_or(AccountError::NoSuchAccount)?.kind;
        let mut order: Vec<AccountId> = self.accounts.iter().filter(|a| a.kind == kind).map(|a| a.id).collect();
        order.retain(|&a| a != id);
        order.insert(to.min(order.len()), id);
        self.store.order_accounts(&order)?;
        self.accounts = self.store.accounts()?;
        Ok(Outcome::Done)
    }

    /// The account that signs in with `secret`, if one does.
    pub(super) fn account_using(&self, secret: rtveli_model::SecretId) -> Option<&Account> {
        self.accounts.iter().find(|a| matches!(a.sign_in, SignIn::Secret { secret: s, .. } if s == secret))
    }
}

/// `~/…` in the home folder; anything else as given.
fn expand_home(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => {
            directories::UserDirs::new().map_or_else(|| PathBuf::from(path), |dirs| dirs.home_dir().join(rest))
        }
        None => Path::new(path).to_path_buf(),
    }
}
