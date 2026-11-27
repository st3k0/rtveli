//! Settings → Providers → Accounts: Claude Code with this computer's sign-in at its limit and two
//! accounts added (one in use), Codex with only its own; then a new folder account's sign-in
//! step, and the form adding an account that signs in with a secret.

use rtveli_core::model::{
    AccountId, Provider, ProviderKind, SecretId, SecretScope, SecretValue, SignIn, Timestamp, UsageWindow,
};
use rtveli_core::{Command, Outcome, SessionEvent};
use rune::TextEdit;

use super::{add_agent, direct, event, team};
use crate::app::{App, SettingsTab};

fn secret(app: &mut App, name: &str, value: &str) -> SecretId {
    let command = Command::SetSecret { name: name.into(), value: SecretValue::new(value), scope: SecretScope::All };
    if let Err(e) = app.core.execute(command) {
        panic!("preview secret: {e}");
    }
    match app.core.secrets().into_iter().find(|s| s.name == name) {
        Some(s) => s.id,
        None => panic!("preview secret {name} wasn't kept"),
    }
}

fn account(app: &mut App, kind: ProviderKind, name: &str, sign_in: SignIn) -> AccountId {
    match app.core.execute(Command::SaveAccount { id: None, kind, name: name.into(), sign_in }) {
        Ok(Outcome::AccountSaved(id)) => id,
        other => panic!("preview account: {other:?}"),
    }
}

/// The team, plus Nino on Claude Code with no fallback, whose turn used up this computer's
/// Claude plan until two hours from now; then the accounts "Work" (its own folder, in use now)
/// and "Spare" (a token from Secrets). Codex has only its own sign-in.
pub fn accounts(app: &mut App) {
    team(app);
    // Before any account is added, so the limit stops Nino rather than moving her on.
    let nino = add_agent(app, "Nino", Provider::default(), "You write the release notes.");
    let chat = direct(app, nino);
    let back = Timestamp(Timestamp::now().0 + 2 * 60 * 60 * 1000);
    event(app, nino, chat, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    let full = |label: &str, used_percent: f32, resets_at: Option<Timestamp>| UsageWindow {
        label: label.into(),
        used_percent,
        resets_at,
    };
    event(
        app,
        nino,
        chat,
        SessionEvent::PlanUsage(vec![full("5-hour", 100.0, Some(back)), full("Weekly", 41.0, None)]),
    );
    event(app, nino, chat, SessionEvent::LimitReached("Claude usage limit reached.".into()));
    event(app, nino, chat, SessionEvent::TurnEnded { stop_reason: "end_turn".into() });

    let spare = secret(app, "CLAUDE_SPARE_TOKEN", "sk-ant-oat01-preview-spare-7d1c");
    account(app, ProviderKind::ClaudeCode, "Work", SignIn::Folder { path: String::new() });
    account(app, ProviderKind::ClaudeCode, "Spare", SignIn::Secret { secret: spare, variable: None });
    app.open_settings_tab(SettingsTab::Providers);
}

/// A folder account just added to Claude Code: the form says how to sign in there.
pub fn accounts_sign_in(app: &mut App) {
    accounts(app);
    app.new_account(ProviderKind::ClaudeCode);
    if let Some(form) = &mut app.accounts.form {
        form.name = TextEdit::new("Home");
    }
    app.save_account();
    if !app.accounts.form.as_ref().is_some_and(|f| f.signing_in) {
        panic!("preview sign-in step: {:?}", app.accounts.form.as_ref().and_then(|f| f.error.clone()));
    }
}

/// Adding a Claude Code account that signs in with a token from Secrets, one picked.
pub fn accounts_form(app: &mut App) {
    accounts(app);
    secret(app, "CLAUDE_TEAM_TOKEN", "sk-ant-oat01-preview-team-90ab");
    app.new_account(ProviderKind::ClaudeCode);
    if let Some(form) = &mut app.accounts.form {
        form.name = TextEdit::new("Team");
        form.name.focused = false;
    }
    app.set_account_by_folder(false);
    app.choose_account_secret("CLAUDE_TEAM_TOKEN");
}
