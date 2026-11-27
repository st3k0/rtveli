//! Settings → Providers → Accounts in the window: adding a folder account and its sign-in step,
//! one that signs in with a secret, editing, reordering, removing (two presses), the core's
//! refusals shown in the form, and a member on a server who sees the accounts but can't change
//! them.

use std::time::Duration;

use rtveli_core::model::{Account, AccountId, AgentSpec, Provider, ProviderKind, SecretScope, SecretValue, SignIn};
use rtveli_core::{Command, Outcome};
use rune::Runtime;

use super::{connect, press, preview, pump, runtime, set, text_of, type_text, visible};
use crate::app::{App, SettingsTab};
use crate::scenes;

fn account(rt: &Runtime<App>, name: &str) -> Option<Account> {
    rt.state.core.accounts().into_iter().find(|a| a.name == name)
}

fn id(rt: &Runtime<App>, name: &str) -> AccountId {
    account(rt, name).map(|a| a.id).unwrap_or_else(|| panic!("no account named {name}"))
}

/// Claude Code's accounts' names, in the order agents use them.
fn order(rt: &Runtime<App>) -> Vec<String> {
    rt.state.core.accounts().into_iter().filter(|a| a.kind == ProviderKind::ClaudeCode).map(|a| a.name).collect()
}

fn type_into(rt: &mut Runtime<App>, key: &str, text: &str) {
    press(rt, key);
    type_text(rt, text);
}

#[test]
fn the_accounts_list_says_which_is_in_use_and_which_rests() {
    let rt = preview(scenes::accounts);
    assert!(visible(&rt, "accounts-intro") && visible(&rt, "accounts-claude_code") && visible(&rt, "accounts-codex"));
    assert!(rt.find("accounts-gemini").is_none(), "no agent uses Gemini, and it has no accounts");
    let work = id(&rt, "Work").0;
    assert!(visible(&rt, "account-state-own-claude_code"), "this computer's sign-in is at its limit");
    assert!(visible(&rt, &format!("account-state-{work}")), "Work is in use");
    assert!(visible(&rt, "accounts-none-codex"), "Codex has only its own sign-in");
    assert!(rt.find("accounts-none-claude_code").is_none());
    let spare = id(&rt, "Spare").0;
    assert_eq!(
        text_of(&rt, &format!("account-sign-in-{spare}")).as_deref(),
        Some("Token from Secrets: CLAUDE_SPARE_TOKEN")
    );
    // The own sign-in can't be passed, and the last can't go further down.
    assert!(rt.find(&format!("account-up-{work}")).is_none() && rt.find(&format!("account-down-{spare}")).is_none());
}

#[test]
fn a_folder_account_is_added_then_shows_how_to_sign_in_there() {
    let mut rt = preview(scenes::accounts);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    press(&mut rt, "account-new-claude_code");
    assert!(rt.find("account-new-claude_code").is_none(), "Add hides while its form is open");
    assert!(!rt.state.can_save_account(), "Add waits for a name");
    type_into(&mut rt, "account-name", "Home");
    press(&mut rt, "account-save");

    let home = account(&rt, "Home")
        .unwrap_or_else(|| panic!("saved: {:?}", rt.state.accounts.form.as_ref().map(|f| &f.error)));
    let SignIn::Folder { path } = &home.sign_in else { panic!("a folder account: {home:?}") };
    assert!(path.ends_with("claude_code-home"), "Rtveli made its folder: {path}");
    assert!(std::path::Path::new(path).is_dir());
    assert!(rt.state.accounts.form.as_ref().is_some_and(|f| f.signing_in), "the form turns into the sign-in step");
    assert!(visible(&rt, "account-command") && visible(&rt, "account-sign-in-note"));
    press(&mut rt, "account-command-copy");
    let copied = clipboard.text().map(|t| t.to_string()).unwrap_or_default();
    assert_eq!(copied, format!("CLAUDE_CONFIG_DIR='{path}' claude"));
    assert_eq!(rt.state.copied.as_deref(), Some(crate::app::ACCOUNT_COPIED));
    press(&mut rt, "account-done");
    assert!(rt.state.accounts.form.is_none());
    assert_eq!(order(&rt), ["Work", "Spare", "Home"], "a new account goes last");
    let _ = std::fs::remove_dir_all(path);
}

#[test]
fn an_account_is_edited_in_place() {
    let mut rt = preview(scenes::accounts);
    let work = id(&rt, "Work");
    let saved = account(&rt, "Work").map(|a| a.sign_in);
    let Some(SignIn::Folder { path }) = saved.clone() else { panic!("a folder account: {saved:?}") };
    press(&mut rt, &format!("account-edit-{}", work.0));
    assert_eq!(
        rt.state.accounts.form.as_ref().map(|f| f.folder.text.clone()),
        Some(path.clone()),
        "the folder field holds the path as saved, not shortened"
    );
    assert!(rt.find("account-form").is_some() && rt.find("account-command").is_some(), "it shows how to sign in");
    assert!(rt.find(&format!("account-{}", work.0)).is_none(), "the form takes the row's place");
    set(&mut rt, |app| {
        if let Some(form) = &mut app.accounts.form {
            form.name = rune::TextEdit::new("Office");
        }
    });
    press(&mut rt, "account-save");
    assert!(rt.state.accounts.form.is_none());
    let office = account(&rt, "Office");
    assert_eq!(office.as_ref().map(|a| a.id), Some(work));
    assert_eq!(office.map(|a| a.sign_in), Some(SignIn::Folder { path }), "a rename keeps the folder");
}

#[test]
fn accounts_move_up_and_down_and_removing_asks_first() {
    let mut rt = preview(scenes::accounts);
    let (work, spare) = (id(&rt, "Work").0, id(&rt, "Spare").0);
    press(&mut rt, &format!("account-down-{work}"));
    assert_eq!(order(&rt), ["Spare", "Work"]);
    press(&mut rt, &format!("account-up-{work}"));
    assert_eq!(order(&rt), ["Work", "Spare"]);

    press(&mut rt, &format!("account-remove-{spare}"));
    assert!(rt.elements().into_iter().filter_map(|e| e.text).any(|t| t == "Sure? Press again"));
    assert!(account(&rt, "Spare").is_some(), "the first press only asks");
    press(&mut rt, &format!("account-remove-{spare}"));
    assert!(account(&rt, "Spare").is_none());
    assert!(rt.find(&format!("account-{spare}")).is_none());
}

#[test]
fn a_custom_command_signs_in_with_a_secret_in_its_variable() {
    let mut rt = preview(scenes::accounts);
    set(&mut rt, |app| {
        let spec = AgentSpec {
            name: "Lela".into(),
            provider: Provider::Custom { command: "my-agent".into() },
            folder: std::env::temp_dir().join("rtveli-preview").join("Lela"),
            ..AgentSpec::default()
        };
        assert!(matches!(app.core.execute(Command::CreateAgent { spec }), Ok(Outcome::AgentCreated(_))));
    });
    assert!(visible(&rt, "accounts-custom"), "an agent runs a custom command now");
    press(&mut rt, "account-new-custom");
    assert!(rt.find("account-folder").is_none(), "a custom command takes a secret, not a folder");
    type_into(&mut rt, "account-name", "Pool");
    press(&mut rt, "account-secret-trigger");
    press(&mut rt, "option0");
    assert!(!rt.state.can_save_account(), "it waits for the variable");
    type_into(&mut rt, "account-variable", "pool key");
    assert_eq!(text_of(&rt, "account-variable-help").as_deref(), Some("Saved as POOL_KEY."));
    press(&mut rt, "account-save");

    let pool = account(&rt, "Pool")
        .unwrap_or_else(|| panic!("saved: {:?}", rt.state.accounts.form.as_ref().map(|f| &f.error)));
    let spare = rt.state.core.secrets().into_iter().find(|s| s.name == "CLAUDE_SPARE_TOKEN").map(|s| s.id);
    assert_eq!(
        (pool.kind, pool.sign_in.clone()),
        (ProviderKind::Custom, SignIn::Secret { secret: spare.unwrap(), variable: Some("POOL_KEY".into()) })
    );
    assert!(rt.state.accounts.form.is_none(), "an account on a secret has no sign-in step");
    assert_eq!(
        text_of(&rt, &format!("account-sign-in-{}", pool.id.0)).as_deref(),
        Some("Token from Secrets: CLAUDE_SPARE_TOKEN, as POOL_KEY")
    );
}

#[test]
fn the_form_shows_what_the_core_refuses() {
    let mut rt = preview(scenes::accounts);
    press(&mut rt, "account-new-claude_code");
    type_into(&mut rt, "account-name", "work");
    press(&mut rt, "account-save");
    assert_eq!(
        text_of(&rt, "account-name-error").as_deref(),
        Some("A Claude Code account named \u{201c}work\u{201d} already exists.")
    );
    assert!(rt.find("account-name-help").is_none());
    // Typing in the name takes the error away.
    type_into(&mut rt, "account-name", "s");
    assert!(rt.find("account-name-error").is_none());
    type_into(&mut rt, "account-folder", "claude-works");
    press(&mut rt, "account-save");
    assert_eq!(
        text_of(&rt, "account-error").as_deref(),
        Some("Give the account's folder as a full path, like /Users/you/claude-work or ~/claude-work.")
    );
    assert!(account(&rt, "works").is_none());
    press(&mut rt, "account-cancel");
    assert!(rt.state.accounts.form.is_none());
}

#[test]
fn signing_in_with_a_secret_needs_one_in_secrets_first() {
    let mut rt = preview(scenes::accounts);
    set(&mut rt, |app| {
        let ids: Vec<AccountId> = app.core.accounts().iter().map(|a| a.id).collect();
        for id in ids {
            let _ = app.core.execute(Command::RemoveAccount { id });
        }
        let secrets: Vec<_> = app.core.secrets().into_iter().map(|s| s.id).collect();
        for secret in secrets {
            let _ = app.core.execute(Command::DeleteSecret { secret });
        }
    });
    press(&mut rt, "account-new-claude_code");
    set(&mut rt, |app| app.set_account_by_folder(false));
    assert!(visible(&rt, "account-no-secrets"));
    press(&mut rt, "account-open-secrets");
    assert_eq!(rt.state.settings_tab, SettingsTab::Secrets);
    assert!(rt.state.accounts.form.is_none(), "leaving the part closes the form");
}

/// On a server: a member sees the server's accounts and where they stand, without the vault's
/// names or any way to change them.
#[test]
fn members_see_accounts_but_cant_change_them() {
    let server = rtveli_server::test_support::demo_server();
    let mut owner = runtime(App::new(connect(&server, &server.owner)));
    let command = Command::SetSecret {
        name: "POOL_KEY".into(),
        value: SecretValue::new("pool-secret-1234"),
        scope: SecretScope::All,
    };
    owner.state.core.execute(command).unwrap();
    let secret = owner.state.core.secrets().into_iter().find(|s| s.name == "POOL_KEY").map(|s| s.id).unwrap();
    let save = Command::SaveAccount {
        id: None,
        kind: ProviderKind::Custom,
        name: "Pool".into(),
        sign_in: SignIn::Secret { secret, variable: Some("POOL_KEY".into()) },
    };
    let Ok(Outcome::AccountSaved(pool)) = owner.state.core.execute(save) else { panic!("saved") };
    pump(&mut owner, Duration::from_secs(10), |app| !app.core.accounts().is_empty());
    set(&mut owner, |app| app.open_settings_tab(SettingsTab::Providers));
    assert!(owner.find(&format!("account-edit-{}", pool.0)).is_some() && owner.find("account-new-custom").is_some());

    let mut member = runtime(App::new(connect(&server, &server.member)));
    pump(&mut member, Duration::from_secs(10), |app| !app.core.accounts().is_empty());
    set(&mut member, |app| app.open_settings_tab(SettingsTab::Providers));
    assert!(visible(&member, "accounts-custom") && visible(&member, &format!("account-{}", pool.0)));
    assert_eq!(text_of(&member, &format!("account-sign-in-{}", pool.0)).as_deref(), Some("A token from Secrets"));
    let texts: Vec<String> = member.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(texts.iter().any(|t| t == "The server's sign-in"), "the own sign-in is the server's");
    for key in [
        format!("account-edit-{}", pool.0),
        format!("account-remove-{}", pool.0),
        "account-new-custom".to_string(),
        "accounts-none-custom".to_string(),
    ] {
        assert!(member.find(&key).is_none(), "a member gets no `{key}`");
    }
}

/// In a narrow window a row's buttons go in a menu; choosing Remove there asks in the row.
#[test]
fn a_narrow_window_puts_an_accounts_buttons_in_a_menu() {
    let mut app = App::new(rtveli_core::Core::in_memory(std::sync::Arc::new(|| {})).unwrap());
    scenes::accounts(&mut app);
    let mut rt = Runtime::new(app, crate::ui::view, (760.0, 560.0), rune::Env::new(true, 2.0));
    rt.poll = Some(crate::poll);
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    let (work, spare) = (id(&rt, "Work").0, id(&rt, "Spare").0);
    assert!(rt.find(&format!("account-edit-{work}")).is_none(), "no room for the buttons");
    press(&mut rt, &format!("account-more-{work}"));
    assert!(rt.find(&format!("account-{work}-up")).is_none(), "the own sign-in can't be passed");
    press(&mut rt, &format!("account-{work}-down"));
    assert_eq!(order(&rt), ["Spare", "Work"]);
    press(&mut rt, &format!("account-more-{spare}"));
    press(&mut rt, &format!("account-{spare}-remove"));
    assert!(account(&rt, "Spare").is_some(), "choosing Remove only asks");
    press(&mut rt, &format!("account-remove-{spare}"));
    assert!(account(&rt, "Spare").is_none());
}
