//! More than one account on a provider: a second Claude plan, another ChatGPT plan for Codex, a
//! second Gemini sign-in. Agents on that provider use the first account that hasn't hit its limit,
//! and move to the next when it does. This computer's own sign-in (no [`Account`]) always comes
//! first.

use std::fmt;

use rtveli_i18n::mark;
use serde::{Deserialize, Serialize};

use crate::{ProviderKind, Secret, SecretError, SecretId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AccountId(pub i64);

impl fmt::Display for AccountId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "account#{}", self.0)
    }
}

/// An account added to a provider, besides this computer's own sign-in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: AccountId,
    /// The provider it signs in to.
    pub kind: ProviderKind,
    /// "Work": unique per provider, ignoring case.
    pub name: String,
    pub sign_in: SignIn,
}

/// How an account signs in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SignIn {
    /// Its own settings folder, where the provider's program keeps a separate sign-in. A server
    /// sends members an empty `path`.
    Folder { path: String },
    /// A token or key from Secrets, in the variable the provider reads (`variable: None`: the
    /// provider's own; a custom command names one).
    Secret {
        secret: SecretId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        variable: Option<String>,
    },
}

/// What to run to sign in to an account's folder: a line saying so, to translate, then the
/// command itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignInCommand {
    pub lead_in: String,
    pub command: String,
}

const RUN_THEN_LOGIN: &str = mark("In a terminal, run this, then type /login:");
const RUN: &str = mark("In a terminal, run this:");
const RUN_THEN_CHOOSE: &str = mark("In a terminal, run this, then choose how to sign in:");

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AccountError {
    #[error("Give the account a name of up to {max} characters.", max = Account::MAX_NAME)]
    BadName,
    #[error("A {provider} account named \u{201c}{name}\u{201d} already exists.")]
    Taken { provider: String, name: String },
    #[error("{0} keeps one sign-in, so it can't have more accounts.")]
    NoAccounts(String),
    #[error("{0} signs in to another account only from a folder of its own.")]
    FolderOnly(String),
    #[error("{0} takes another account's token or key from Secrets, not a folder.")]
    SecretOnly(String),
    #[error("Give the account's folder as a full path, like /Users/you/claude-work or ~/claude-work.")]
    RelativeFolder,
    #[error("Name the variable the command reads the token or key from, like MY_API_KEY.")]
    NoVariable,
    #[error("A variable's name uses capital letters, digits and _, and doesn't start with a digit.")]
    BadVariable,
    #[error("{0} is set by the system. Pick another variable.")]
    ReservedVariable(String),
    #[error("That secret isn't in Secrets any more. Pick another, or add it first.")]
    NoSuchSecret,
    #[error("That account is gone.")]
    NoSuchAccount,
    #[error("An account stays with its provider. Remove it, and add one to the other provider.")]
    KindChanged,
    #[error("The account \u{201c}{0}\u{201d} signs in with this secret. Remove the account first.")]
    SecretInUse(String),
}

impl ProviderKind {
    /// Whether it can have accounts besides this computer's own sign-in.
    pub fn takes_accounts(self) -> bool {
        self.account_folder_variable().is_some() || self == ProviderKind::Custom
    }

    /// The variable that points the provider's program at another settings folder.
    pub fn account_folder_variable(self) -> Option<&'static str> {
        match self {
            ProviderKind::ClaudeCode => Some("CLAUDE_CONFIG_DIR"),
            ProviderKind::Codex => Some("CODEX_HOME"),
            ProviderKind::Gemini => Some("GEMINI_CLI_HOME"),
            _ => None,
        }
    }

    /// Whether an account can sign in with a token or key from Secrets.
    pub fn takes_account_secrets(self) -> bool {
        matches!(self, ProviderKind::ClaudeCode | ProviderKind::Gemini | ProviderKind::Custom)
    }

    /// The variable an account's token or key goes in, given the value: Claude Code reads a
    /// `claude setup-token` token from one and an API key from another. `None` for a custom
    /// command, which names its own.
    pub fn account_secret_variable(self, value: &str) -> Option<&'static str> {
        match self {
            ProviderKind::ClaudeCode if value.starts_with("sk-ant-api") => Some("ANTHROPIC_API_KEY"),
            ProviderKind::ClaudeCode => Some("CLAUDE_CODE_OAUTH_TOKEN"),
            ProviderKind::Gemini => Some("GEMINI_API_KEY"),
            _ => None,
        }
    }
}

/// How a session signs in to an added account: variables to set, and the provider's other
/// sign-in variables to leave out, so neither Secrets nor Rtveli's own environment overrides it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountEnv {
    pub set: Vec<(String, String)>,
    pub unset: Vec<&'static str>,
}

impl ProviderKind {
    /// Every variable the provider's program signs in by, besides a custom command's.
    fn sign_in_variables(self, sign_in: &SignIn) -> &'static [&'static str] {
        match (self, sign_in) {
            (ProviderKind::ClaudeCode, SignIn::Folder { .. }) => {
                &["CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"]
            }
            (ProviderKind::ClaudeCode, SignIn::Secret { .. }) => {
                &["CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CONFIG_DIR"]
            }
            // GOOGLE_API_KEY is Vertex AI's: a folder whose settings choose Vertex uses its own.
            (ProviderKind::Gemini, SignIn::Folder { .. }) => &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
            // The core points GEMINI_CLI_HOME at a home of its own that chooses the key.
            (ProviderKind::Gemini, SignIn::Secret { .. }) => &["GEMINI_API_KEY", "GEMINI_CLI_HOME"],
            (ProviderKind::Codex, SignIn::Folder { .. }) => &["OPENAI_API_KEY", "CODEX_API_KEY"],
            _ => &[],
        }
    }
}

impl Account {
    /// The environment that signs a session in to this account; `secret_value` is its secret's,
    /// for one that signs in with a secret (`None` when it can't be read: then it can't sign in).
    pub fn environment(&self, secret_value: Option<&str>) -> Option<AccountEnv> {
        let set = match &self.sign_in {
            SignIn::Folder { path } => (self.kind.account_folder_variable()?, path.clone()),
            SignIn::Secret { variable, .. } => {
                let value = secret_value?;
                let name = match variable.as_deref() {
                    Some(name) => name,
                    None => self.kind.account_secret_variable(value)?,
                };
                (name, value.to_string())
            }
        };
        let unset = self.kind.sign_in_variables(&self.sign_in).iter().copied().filter(|&n| n != set.0).collect();
        Some(AccountEnv { set: vec![(set.0.to_string(), set.1)], unset })
    }

    /// The settings of the home Rtveli makes for a Gemini account that signs in with a key:
    /// Gemini CLI uses a saved auth type before `GEMINI_API_KEY`.
    pub const GEMINI_KEY_SETTINGS: &'static str = "{\"security\":{\"auth\":{\"selectedType\":\"gemini-api-key\"}}}\n";

    /// The longest name, in characters.
    pub const MAX_NAME: usize = 40;
    /// The name of this computer's own sign-in, as the first in each provider's list.
    pub const OWN_SIGN_IN: &'static str = mark("This computer's sign-in");
    /// The name of a server's own sign-in, as clients of a server show it.
    pub const SERVER_SIGN_IN: &'static str = mark("The server's sign-in");

    /// A name as kept: trimmed.
    pub fn normalize_name(name: &str) -> String {
        name.trim().to_string()
    }

    /// Check an account as given, before the core checks what it refers to (the secret, other
    /// accounts' names). `name` is as kept ([`normalize_name`](Self::normalize_name)).
    pub fn validate(kind: ProviderKind, name: &str, sign_in: &SignIn) -> Result<(), AccountError> {
        if !kind.takes_accounts() {
            return Err(AccountError::NoAccounts(kind.label().to_string()));
        }
        let count = name.chars().count();
        if count == 0 || count > Self::MAX_NAME || name.chars().any(char::is_control) {
            return Err(AccountError::BadName);
        }
        match sign_in {
            SignIn::Folder { path } => {
                if kind.account_folder_variable().is_none() {
                    return Err(AccountError::SecretOnly(kind.label().to_string()));
                }
                // Empty: the core makes one in its own folder.
                if !path.trim().is_empty() && !is_full_path(path.trim()) {
                    return Err(AccountError::RelativeFolder);
                }
            }
            SignIn::Secret { variable, .. } => {
                if !kind.takes_account_secrets() {
                    return Err(AccountError::FolderOnly(kind.label().to_string()));
                }
                match variable {
                    Some(variable) => {
                        Secret::validate_name(variable).map_err(|e| match e {
                            SecretError::Reserved(name) => AccountError::ReservedVariable(name),
                            _ => AccountError::BadVariable,
                        })?;
                    }
                    None if kind == ProviderKind::Custom => return Err(AccountError::NoVariable),
                    None => {}
                }
            }
        }
        Ok(())
    }

    /// The folder a new account gets by default, under `base` (Rtveli's `accounts` folder):
    /// `<base>/<provider>-<name>`, the name in lower case with anything but letters and digits
    /// as `-` (`claude_code-work`).
    pub fn default_folder(base: &str, kind: ProviderKind, name: &str) -> String {
        let mut slug = String::new();
        for c in name.trim().chars().flat_map(char::to_lowercase) {
            if c.is_alphanumeric() {
                slug.push(c);
            } else if !slug.is_empty() && !slug.ends_with('-') {
                slug.push('-');
            }
        }
        let slug = slug.trim_end_matches('-');
        let slug = if slug.is_empty() { "account" } else { slug };
        let sep = if base.contains('\\') && !base.contains('/') { '\\' } else { '/' };
        format!("{}{sep}{}-{slug}", base.trim_end_matches(['/', '\\']), kind.id())
    }
}

impl SignIn {
    /// What to run to sign in to an account kept in `path`, for a provider that keeps accounts
    /// in folders. PowerShell for a Windows path (a drive letter or backslashes), else a POSIX
    /// shell.
    pub fn command(kind: ProviderKind, path: &str) -> Option<SignInCommand> {
        let variable = kind.account_folder_variable()?;
        let (lead_in, program) = match kind {
            ProviderKind::ClaudeCode => (RUN_THEN_LOGIN, "claude"),
            ProviderKind::Codex => (RUN, "codex login"),
            _ => (RUN_THEN_CHOOSE, "gemini"),
        };
        let command = if is_windows_path(path) {
            // PowerShell takes the curly single quotes as quotes too: each is doubled the same way.
            let quoted: String = path
                .chars()
                .flat_map(|c| {
                    let twice = matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}');
                    std::iter::repeat_n(c, if twice { 2 } else { 1 })
                })
                .collect();
            format!("$env:{variable}='{quoted}'; {program}")
        } else {
            format!("{variable}='{}' {program}", path.replace('\'', r"'\''"))
        };
        Some(SignInCommand { lead_in: lead_in.to_string(), command })
    }
}

/// `C:\…`, `C:/…` or `\\server\…`. A backslash elsewhere is just a character in a Unix path.
fn is_windows_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    let drive =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/');
    drive || path.starts_with(r"\\")
}

/// An absolute path on Unix or Windows, or one in the home folder (`~/…`).
fn is_full_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    let drive =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/');
    path.starts_with('/') || path.starts_with("~/") || path.starts_with(r"\\") || drive
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(path: &str) -> SignIn {
        SignIn::Folder { path: path.into() }
    }

    #[test]
    fn only_providers_with_separate_sign_ins_take_accounts() {
        let err = Account::validate(ProviderKind::Cursor, "Work", &folder("/a")).unwrap_err();
        assert_eq!(err.to_string(), "Cursor keeps one sign-in, so it can't have more accounts.");
        let codex_key = SignIn::Secret { secret: SecretId(1), variable: None };
        assert_eq!(
            Account::validate(ProviderKind::Codex, "Work", &codex_key),
            Err(AccountError::FolderOnly("Codex".into()))
        );
        assert_eq!(
            Account::validate(ProviderKind::Custom, "Work", &folder("/a")),
            Err(AccountError::SecretOnly("Custom command".into()))
        );
    }

    #[test]
    fn a_folder_is_a_full_path() {
        for path in ["/Users/ada/claude-work", "~/claude-work", r"C:\Users\ada\work", "D:/work", ""] {
            assert_eq!(Account::validate(ProviderKind::ClaudeCode, "Work", &folder(path)), Ok(()), "{path}");
        }
        for path in ["claude-work", "./work", "~ada/work"] {
            assert_eq!(
                Account::validate(ProviderKind::ClaudeCode, "Work", &folder(path)),
                Err(AccountError::RelativeFolder),
                "{path}"
            );
        }
    }

    #[test]
    fn a_custom_command_names_its_variable() {
        let unnamed = SignIn::Secret { secret: SecretId(1), variable: None };
        assert_eq!(Account::validate(ProviderKind::Custom, "Work", &unnamed), Err(AccountError::NoVariable));
        let bad = SignIn::Secret { secret: SecretId(1), variable: Some("my key".into()) };
        assert_eq!(Account::validate(ProviderKind::Custom, "Work", &bad), Err(AccountError::BadVariable));
        let named = SignIn::Secret { secret: SecretId(1), variable: Some("POOL_KEY".into()) };
        assert_eq!(Account::validate(ProviderKind::Custom, "Work", &named), Ok(()));
    }

    #[test]
    fn names_are_short_and_not_empty() {
        assert_eq!(Account::validate(ProviderKind::Codex, "", &folder("/a")), Err(AccountError::BadName));
        assert_eq!(Account::validate(ProviderKind::Codex, &"x".repeat(41), &folder("/a")), Err(AccountError::BadName));
        assert_eq!(Account::validate(ProviderKind::Codex, &"x".repeat(40), &folder("/a")), Ok(()));
    }

    #[test]
    fn claude_code_reads_a_token_or_a_key_from_different_variables() {
        assert_eq!(ProviderKind::ClaudeCode.account_secret_variable("sk-ant-oat01-x"), Some("CLAUDE_CODE_OAUTH_TOKEN"));
        assert_eq!(ProviderKind::ClaudeCode.account_secret_variable("sk-ant-api03-x"), Some("ANTHROPIC_API_KEY"));
    }

    #[test]
    fn an_account_leaves_out_the_sign_ins_that_would_override_it() {
        let account = |kind, sign_in| Account { id: AccountId(1), kind, name: "Work".into(), sign_in };
        let secret = SignIn::Secret { secret: SecretId(1), variable: None };
        let env = |kind, sign_in, value| account(kind, sign_in).environment(value).unwrap();

        let claude_folder = env(ProviderKind::ClaudeCode, folder("/w"), None);
        assert_eq!(claude_folder.set, [("CLAUDE_CONFIG_DIR".to_string(), "/w".to_string())]);
        assert_eq!(claude_folder.unset, ["CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"]);
        let claude_token = env(ProviderKind::ClaudeCode, secret.clone(), Some("sk-ant-oat01-x"));
        assert_eq!(claude_token.set[0].0, "CLAUDE_CODE_OAUTH_TOKEN");
        assert_eq!(claude_token.unset, ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CONFIG_DIR"]);
        let claude_key = env(ProviderKind::ClaudeCode, secret.clone(), Some("sk-ant-api03-x"));
        assert_eq!(claude_key.unset, ["CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CONFIG_DIR"]);

        assert_eq!(env(ProviderKind::Gemini, folder("/g"), None).unset, ["GEMINI_API_KEY", "GOOGLE_API_KEY"]);
        assert_eq!(env(ProviderKind::Gemini, secret.clone(), Some("k")).unset, ["GEMINI_CLI_HOME"]);
        assert_eq!(env(ProviderKind::Codex, folder("/c"), None).unset, ["OPENAI_API_KEY", "CODEX_API_KEY"]);
        let custom = SignIn::Secret { secret: SecretId(1), variable: Some("POOL_KEY".into()) };
        let custom = env(ProviderKind::Custom, custom, Some("t"));
        assert_eq!((custom.set[0].0.as_str(), custom.unset.len()), ("POOL_KEY", 0));
        assert_eq!(account(ProviderKind::Gemini, secret).environment(None), None, "no value, no sign-in");
    }

    #[test]
    fn the_default_folder_is_named_for_the_provider_and_the_account() {
        assert_eq!(
            Account::default_folder("/data/accounts/", ProviderKind::ClaudeCode, " My Work plan! "),
            "/data/accounts/claude_code-my-work-plan"
        );
        assert_eq!(
            Account::default_folder(r"C:\data\accounts", ProviderKind::Codex, "?"),
            r"C:\data\accounts\codex-account"
        );
    }

    #[test]
    fn the_sign_in_command_quotes_the_path_for_its_shell() {
        let claude = SignIn::command(ProviderKind::ClaudeCode, "/Users/ada/it's here").unwrap();
        assert_eq!(claude.lead_in, "In a terminal, run this, then type /login:");
        assert_eq!(claude.command, r"CLAUDE_CONFIG_DIR='/Users/ada/it'\''s here' claude");
        let codex = SignIn::command(ProviderKind::Codex, r"C:\Users\o'brien\codex").unwrap();
        assert_eq!(codex.command, r"$env:CODEX_HOME='C:\Users\o''brien\codex'; codex login");
        let curly = SignIn::command(ProviderKind::Codex, "C:\\a\u{2019}; rm x;\u{2018}b").unwrap();
        assert_eq!(curly.command, "$env:CODEX_HOME='C:\\a\u{2019}\u{2019}; rm x;\u{2018}\u{2018}b'; codex login");
        let unc = SignIn::command(ProviderKind::Codex, r"\\srv\codex").unwrap();
        assert!(unc.command.starts_with("$env:CODEX_HOME="), "{}", unc.command);
        let unix = SignIn::command(ProviderKind::Codex, r"/home/a\b").unwrap();
        assert_eq!(unix.command, r"CODEX_HOME='/home/a\b' codex login");
        let gemini = SignIn::command(ProviderKind::Gemini, "/g").unwrap();
        assert_eq!(gemini.command, "GEMINI_CLI_HOME='/g' gemini");
        assert_eq!(gemini.lead_in, "In a terminal, run this, then choose how to sign in:");
        assert_eq!(SignIn::command(ProviderKind::Custom, "/g"), None);
    }
}
