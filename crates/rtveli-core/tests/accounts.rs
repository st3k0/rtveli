//! More accounts per provider, used in turn, against the fake agent run as a custom command with
//! `--limited-unless POOL_KEY`: its own sign-in is always at its limit, and an account whose token
//! Rtveli puts in `POOL_KEY` isn't.

// Test helpers may panic: a failed setup is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_agents::test_support::fake_agent;
use rtveli_core::model::{
    AccountError, AccountId, AgentId, AgentSpec, ChannelId, McpServerSpec, MessageBody, Provider, ProviderKind,
    SecretId, SecretScope, SecretValue, SignIn,
};
use rtveli_core::{Command, Core, CoreError, Outcome};

const POOL: &[&str] = &["--limited-unless", "POOL_KEY"];

fn fake(args: &[&str]) -> Provider {
    let mut command = format!("\"{}\"", fake_agent().display());
    for arg in args {
        command.push(' ');
        command.push_str(arg);
    }
    Provider::Custom { command }
}

fn spec(name: &str, folder: &Path, provider: Provider) -> AgentSpec {
    AgentSpec {
        name: name.into(),
        instructions: "You fix failing tests.".into(),
        provider,
        folder: folder.join(name),
        ..AgentSpec::default()
    }
}

fn create(core: &mut Core, spec: AgentSpec) -> AgentId {
    match core.execute(Command::CreateAgent { spec }) {
        Ok(Outcome::AgentCreated(id)) => id,
        other => panic!("create: {other:?}"),
    }
}

fn dm(core: &Core, agent: AgentId) -> ChannelId {
    core.direct_channel(agent).unwrap()
}

fn send(core: &mut Core, channel: ChannelId, text: &str) {
    core.execute(Command::send(channel, text)).unwrap();
}

fn wait_until(core: &mut Core, done: impl Fn(&Core) -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        core.poll();
        if done(core) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out");
}

fn settle(core: &mut Core) {
    wait_until(core, |c| !c.any_busy());
}

fn replies(core: &Core, channel: ChannelId, agent: AgentId) -> Vec<String> {
    core.messages(channel)
        .iter()
        .filter(|m| m.author.agent() == Some(agent))
        .filter_map(|m| if let MessageBody::Agent { text } = &m.body { Some(text.clone()) } else { None })
        .collect()
}

fn notices(core: &Core, channel: ChannelId) -> Vec<String> {
    core.messages(channel)
        .iter()
        .filter_map(|m| if let MessageBody::Notice { text } = &m.body { Some(text.clone()) } else { None })
        .collect()
}

/// A secret in the vault, for no agent in particular: an account uses it whatever its scope.
fn secret(core: &mut Core, name: &str, value: &str) -> SecretId {
    let scope = SecretScope::Agents(vec![core.agents()[0].id]);
    core.execute(Command::SetSecret { name: name.into(), value: SecretValue::new(value), scope }).unwrap();
    core.secrets().iter().find(|s| s.name == name).unwrap().id
}

/// An account for the fake agent, signing in by putting `secret` in `POOL_KEY`.
fn pool_account(core: &mut Core, name: &str, secret: SecretId) -> AccountId {
    let sign_in = SignIn::Secret { secret, variable: Some("POOL_KEY".into()) };
    match core.execute(Command::SaveAccount { id: None, kind: ProviderKind::Custom, name: name.into(), sign_in }) {
        Ok(Outcome::AccountSaved(id)) => id,
        other => panic!("account: {other:?}"),
    }
}

const ON_TO_WORK: &str = "Ada's Custom command plan hit its limit on \u{201c}This computer's sign-in\u{201d}, so Ada carries \
                          on with the account \u{201c}Work\u{201d}.";

#[test]
fn the_own_sign_in_at_its_limit_hands_the_work_to_the_next_account() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, AgentSpec { fallback: Some(fake(&[])), ..spec("Ada", dir.path(), fake(POOL)) });
    let token = secret(&mut core, "POOL_TOKEN", "pool-token-0001");
    let work = pool_account(&mut core, "Work", token);
    let channel = dm(&core, ada);
    send(&mut core, channel, "fix the build");
    settle(&mut core);

    assert!(!core.on_fallback(ada), "another account isn't the fallback");
    assert_eq!(core.active_provider(ada), Some(&fake(POOL)), "same provider and model");
    assert!(notices(&core, channel).contains(&ON_TO_WORK.to_string()), "{:?}", notices(&core, channel));
    let resumed = replies(&core, channel, ada).pop().unwrap_or_default();
    assert!(resumed.contains("plan hit its limit on one account, so Rtveli moved you to another"), "{resumed}");
    assert!(resumed.contains("User: fix the build"), "{resumed}");
    assert_eq!(core.account_in_use(ProviderKind::Custom), Some(work));
    assert!(core.account_limit(ProviderKind::Custom, None).is_some());
    assert_eq!(core.account_limit(ProviderKind::Custom, Some(work)), None);

    let snapshot = core.snapshot();
    let own = snapshot.own_sign_ins.iter().find(|o| o.kind == ProviderKind::Custom).unwrap();
    assert!(!own.in_use && own.limited_until.is_some(), "{own:?}");
    assert!(snapshot.accounts[0].in_use && snapshot.accounts[0].limited_until.is_none());
}

#[test]
fn the_next_session_starts_on_the_account_while_the_own_sign_in_rests() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), fake(POOL)));
    let bea = create(&mut core, spec("Bea", dir.path(), fake(POOL)));
    let token = secret(&mut core, "POOL_TOKEN", "pool-token-0001");
    pool_account(&mut core, "Work", token);
    let channel = dm(&core, ada);
    send(&mut core, channel, "fix the build");
    settle(&mut core);

    // Bea's first session starts on the account: no limit hit, no note.
    let other = dm(&core, bea);
    send(&mut core, other, "hello");
    settle(&mut core);
    assert!(notices(&core, other).is_empty(), "{:?}", notices(&core, other));
    let reply = replies(&core, other, bea).pop().unwrap_or_default();
    assert!(reply.ends_with("hello"), "{reply}");
}

#[test]
fn with_every_account_at_its_limit_the_fallback_takes_over() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let limited = AgentSpec { fallback: Some(fake(&[])), ..spec("Ada", dir.path(), fake(&["--limited"])) };
    let ada = create(&mut core, limited);
    let token = secret(&mut core, "POOL_TOKEN", "pool-token-0001");
    let work = pool_account(&mut core, "Work", token);
    let channel = dm(&core, ada);
    send(&mut core, channel, "fix the build");
    settle(&mut core);

    let notes = notices(&core, channel);
    assert!(notes.contains(&ON_TO_WORK.to_string()), "{notes:?}");
    let fell_back = "Ada's Custom command plan hit its limit, so Ada carries on with Custom command.";
    assert!(notes.contains(&fell_back.to_string()), "{notes:?}");
    assert!(core.on_fallback(ada));
    assert!(core.account_limit(ProviderKind::Custom, Some(work)).is_some());
    let resumed = replies(&core, channel, ada).pop().unwrap_or_default();
    assert!(resumed.contains("User: fix the build"), "{resumed}");
}

#[test]
fn with_every_account_at_its_limit_and_no_fallback_the_agent_stops() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), fake(&["--limited"])));
    let token = secret(&mut core, "POOL_TOKEN", "pool-token-0001");
    let work = pool_account(&mut core, "Work", token);
    let channel = dm(&core, ada);
    send(&mut core, channel, "fix the build");
    settle(&mut core);

    let last = notices(&core, channel).pop().unwrap_or_default();
    assert!(last.contains("so Ada stopped. Give Ada a fallback provider"), "{last}");

    // Saving the account tries it again.
    let sign_in = SignIn::Secret { secret: token, variable: Some("POOL_KEY".into()) };
    let save = Command::SaveAccount { id: Some(work), kind: ProviderKind::Custom, name: "Work".into(), sign_in };
    core.execute(save).unwrap();
    assert_eq!(core.account_limit(ProviderKind::Custom, Some(work)), None);
    assert_eq!(core.account_in_use(ProviderKind::Custom), Some(work));
}

#[test]
fn a_saved_session_is_picked_up_only_on_its_account() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let open = || Core::open(&db, Arc::new(|| {})).unwrap();
    let (ada, channel) = {
        let mut core = open();
        let ada = create(&mut core, spec("Ada", dir.path(), fake(&["--resumable"])));
        let token = secret(&mut core, "POOL_TOKEN", "pool-token-0001");
        pool_account(&mut core, "Work", token);
        let channel = dm(&core, ada);
        send(&mut core, channel, "first");
        settle(&mut core);
        (ada, channel)
    };

    // The own sign-in now hits its limit: its session is picked up, but the account's can't find it.
    let mut core = open();
    let limited = AgentSpec {
        provider: fake(&["--resumable", "--limited-unless", "POOL_KEY"]),
        ..core.agent(ada).unwrap().spec.clone()
    };
    core.execute(Command::UpdateAgent { agent: ada, spec: limited }).unwrap();
    send(&mut core, channel, "second");
    settle(&mut core);
    let last = replies(&core, channel, ada).pop().unwrap_or_default();
    assert!(last.contains("Your instructions:"), "a fresh session on the account: {last}");
    drop(core);

    // Back on the own sign-in, the session saved on the account isn't picked up either.
    let mut core = open();
    let unlimited = AgentSpec { provider: fake(&["--resumable"]), ..core.agent(ada).unwrap().spec.clone() };
    core.execute(Command::UpdateAgent { agent: ada, spec: unlimited }).unwrap();
    send(&mut core, channel, "third");
    settle(&mut core);
    let last = replies(&core, channel, ada).pop().unwrap_or_default();
    assert!(last.contains("Your instructions:"), "a fresh session on the own sign-in: {last}");

    // And the own sign-in's own session, saved just now, is.
    send(&mut core, channel, "fourth");
    settle(&mut core);
    drop(core);
    let mut core = open();
    send(&mut core, channel, "fifth");
    settle(&mut core);
    let last = replies(&core, channel, ada).pop().unwrap_or_default();
    assert!(!last.contains("Your instructions:"), "picked up again: {last}");
}

#[test]
fn removing_the_account_in_use_moves_the_work_to_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), fake(POOL)));
    let one = secret(&mut core, "POOL_ONE", "pool-token-0001");
    let two = secret(&mut core, "POOL_TWO", "pool-token-0002");
    let work = pool_account(&mut core, "Work", one);
    let spare = pool_account(&mut core, "Spare", two);
    let channel = dm(&core, ada);
    send(&mut core, channel, "fix the build [hold]");
    let holding =
        |n: usize| move |c: &Core| replies(c, channel, ada).iter().filter(|r| r.contains("[hold]")).count() == n;
    wait_until(&mut core, holding(1));
    assert_eq!(core.account_in_use(ProviderKind::Custom), Some(work));

    core.execute(Command::RemoveAccount { id: work }).unwrap();
    wait_until(&mut core, holding(2));
    let note = "The account \u{201c}Work\u{201d} was removed, so Ada carries on with \u{201c}Spare\u{201d}.";
    assert!(notices(&core, channel).contains(&note.to_string()), "{:?}", notices(&core, channel));
    assert_eq!(core.account_in_use(ProviderKind::Custom), Some(spare));
    assert_eq!(core.accounts().iter().map(|a| a.id).collect::<Vec<_>>(), [spare]);
    core.execute(Command::StopAll).unwrap();
    settle(&mut core);
}

#[test]
fn accounts_move_within_their_provider() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    create(&mut core, spec("Ada", dir.path(), fake(&[])));
    let token = secret(&mut core, "POOL_TOKEN", "pool-token-0001");
    let work = pool_account(&mut core, "Work", token);
    let spare = pool_account(&mut core, "Spare", token);
    core.execute(Command::MoveAccount { id: spare, to: 0 }).unwrap();
    assert_eq!(core.accounts().iter().map(|a| a.id).collect::<Vec<_>>(), [spare, work]);
    core.execute(Command::MoveAccount { id: spare, to: 9 }).unwrap();
    assert_eq!(core.accounts().iter().map(|a| a.id).collect::<Vec<_>>(), [work, spare]);
}

#[test]
fn an_account_is_checked_before_it_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    create(&mut core, spec("Ada", dir.path(), fake(&[])));
    let token = secret(&mut core, "POOL_TOKEN", "pool-token-0001");
    pool_account(&mut core, "Work", token);
    let mut save = |kind, name: &str, sign_in| {
        core.execute(Command::SaveAccount { id: None, kind, name: name.into(), sign_in }).unwrap_err().to_string()
    };
    let pool = SignIn::Secret { secret: token, variable: Some("POOL_KEY".into()) };
    assert_eq!(
        save(ProviderKind::Custom, " work ", pool.clone()),
        "A Custom command account named \u{201c}work\u{201d} already exists."
    );
    assert_eq!(
        save(ProviderKind::Cursor, "Work", SignIn::Folder { path: "/tmp/x".into() }),
        "Cursor keeps one sign-in, so it can't have more accounts."
    );
    let missing = SignIn::Secret { secret: SecretId(999), variable: Some("POOL_KEY".into()) };
    assert_eq!(save(ProviderKind::Custom, "Other", missing), AccountError::NoSuchSecret.to_string());
    assert_eq!(
        save(ProviderKind::ClaudeCode, "Work", SignIn::Folder { path: "claude-work".into() }),
        AccountError::RelativeFolder.to_string()
    );
    let unnamed = SignIn::Secret { secret: token, variable: None };
    assert_eq!(save(ProviderKind::Custom, "Other", unnamed), AccountError::NoVariable.to_string());
}

#[test]
fn a_secret_an_account_signs_in_with_stays_until_the_account_goes() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    create(&mut core, spec("Ada", dir.path(), fake(&[])));
    let token = secret(&mut core, "POOL_TOKEN", "pool-token-0001");
    let work = pool_account(&mut core, "Work", token);
    let refused = core.execute(Command::DeleteSecret { secret: token });
    assert!(matches!(&refused, Err(CoreError::Account(AccountError::SecretInUse(name))) if name == "Work"));
    assert_eq!(
        refused.unwrap_err().to_string(),
        "The account \u{201c}Work\u{201d} signs in with this secret. Remove the account first."
    );
    core.execute(Command::RemoveAccount { id: work }).unwrap();
    core.execute(Command::DeleteSecret { secret: token }).unwrap();
}

#[test]
fn an_account_without_a_folder_gets_one_in_rtvelis_and_says_how_to_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::open(&dir.path().join("rtveli.db"), Arc::new(|| {})).unwrap();
    let save = Command::SaveAccount {
        id: None,
        kind: ProviderKind::ClaudeCode,
        name: "My Work".into(),
        sign_in: SignIn::Folder { path: String::new() },
    };
    core.execute(save).unwrap();
    let folder = dir.path().join("accounts").join("claude_code-my-work");
    assert!(folder.is_dir(), "the folder is made");
    let snapshot = core.snapshot();
    let state = &snapshot.accounts[0];
    assert_eq!(state.account.sign_in, SignIn::Folder { path: folder.to_string_lossy().into_owned() });
    let command = state.sign_in_command.clone().unwrap();
    assert_eq!(command.command, format!("CLAUDE_CONFIG_DIR='{}' claude", folder.display()));
    // A session started now would still use this computer's own sign-in.
    assert!(snapshot.own_sign_ins.iter().any(|o| o.kind == ProviderKind::ClaudeCode && o.in_use));
    assert!(!state.in_use);
}

#[test]
fn the_accounts_sign_in_reaches_its_program_and_not_the_agents_own_servers() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let own = McpServerSpec::new("own", "/bin/cat");
    let ada = create(&mut core, AgentSpec { mcp_servers: vec![own], ..spec("Ada", dir.path(), fake(POOL)) });
    let token = secret(&mut core, "POOL_TOKEN", "pool-token-0001");
    pool_account(&mut core, "Work", token);
    let channel = dm(&core, ada);
    send(&mut core, channel, "[env POOL_KEY]");
    settle(&mut core);
    let said = replies(&core, channel, ada).pop().unwrap_or_default();
    assert!(said.contains("Env POOL_KEY=•••• (POOL_TOKEN); servers: own=."), "{said}");
}

#[test]
fn default_folders_that_would_be_the_same_get_numbers() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::open(&dir.path().join("rtveli.db"), Arc::new(|| {})).unwrap();
    for name in ["Work 2", "work-2"] {
        let sign_in = SignIn::Folder { path: String::new() };
        core.execute(Command::SaveAccount { id: None, kind: ProviderKind::Codex, name: name.into(), sign_in }).unwrap();
    }
    let paths: Vec<String> = core
        .accounts()
        .iter()
        .map(|a| match &a.sign_in {
            SignIn::Folder { path } => path.clone(),
            SignIn::Secret { .. } => String::new(),
        })
        .collect();
    let base = dir.path().join("accounts").join("codex-work-2").to_string_lossy().into_owned();
    assert_eq!(paths, [base.clone(), format!("{base}-2")]);
}

#[test]
fn a_taken_name_makes_no_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::open(&dir.path().join("rtveli.db"), Arc::new(|| {})).unwrap();
    let folder = |path: &Path| SignIn::Folder { path: path.to_string_lossy().into_owned() };
    let first = folder(&dir.path().join("first"));
    core.execute(Command::SaveAccount { id: None, kind: ProviderKind::Codex, name: "Work".into(), sign_in: first })
        .unwrap();
    let second = dir.path().join("second");
    let again =
        Command::SaveAccount { id: None, kind: ProviderKind::Codex, name: "WORK".into(), sign_in: folder(&second) };
    assert!(matches!(core.execute(again), Err(CoreError::Account(AccountError::Taken { .. }))));
    assert!(!second.exists());
}

#[cfg(unix)]
#[test]
fn a_folder_from_another_system_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    create(&mut core, spec("Ada", dir.path(), fake(&[])));
    for path in [r"C:\Users\ada\codex", r"\\srv\codex"] {
        let sign_in = SignIn::Folder { path: path.into() };
        let save = Command::SaveAccount { id: None, kind: ProviderKind::Codex, name: "Work".into(), sign_in };
        assert!(matches!(core.execute(save), Err(CoreError::Account(AccountError::RelativeFolder))), "{path}");
    }
}

#[test]
fn a_gemini_key_signs_in_from_a_home_that_chooses_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::open(&dir.path().join("rtveli.db"), Arc::new(|| {})).unwrap();
    create(&mut core, spec("Ada", dir.path(), Provider::Gemini { model: None }));
    let key = secret(&mut core, "GEMINI_WORK", "gemini-key-0001");
    let sign_in = SignIn::Secret { secret: key, variable: None };
    let Ok(Outcome::AccountSaved(work)) =
        core.execute(Command::SaveAccount { id: None, kind: ProviderKind::Gemini, name: "Work".into(), sign_in })
    else {
        panic!("account")
    };
    // Gemini CLI takes an auth type saved in its home over GEMINI_API_KEY: this home saves the key's.
    let settings = dir.path().join("accounts").join(format!("gemini-key-{}", work.0)).join(".gemini/settings.json");
    let saved = std::fs::read_to_string(&settings).unwrap();
    assert_eq!(saved, rtveli_core::model::Account::GEMINI_KEY_SETTINGS);
    assert!(saved.contains("\"selectedType\":\"gemini-api-key\""));
}
