//! The secrets vault end to end: values sealed and never shown, given to the agents their scope
//! allows (their program and their own MCP servers, not Rtveli's team tools), a chat API's key,
//! agents asking for one, values hidden in what agents send back, backups without them, and the
//! Marketplace's apps.

// Test helpers may panic: a failed setup is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use rtveli_agents::test_support::{fake_agent, rtveli_mcp};
use rtveli_core::model::{
    ActivityKind, AgentId, AgentSpec, Catalog, CatalogApp, ChannelId, McpServerSpec, MessageBody, Provider, Secret,
    SecretAnswer, SecretScope, SecretValue,
};
use rtveli_core::{Command, Core, CoreError, Need, Outcome, SecretReply};

/// Everything logged in this test binary, at every level.
fn logs() -> &'static Arc<Mutex<Vec<u8>>> {
    static LOGS: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();
    LOGS.get_or_init(|| {
        let logs = Arc::new(Mutex::new(Vec::new()));
        let sink = logs.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer(move || Sink(sink.clone()))
            .finish();
        tracing::subscriber::set_global_default(subscriber).unwrap();
        logs
    })
}

struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn logged() -> String {
    String::from_utf8_lossy(&logs().lock().unwrap()).into_owned()
}

fn fake() -> Provider {
    Provider::Custom { command: format!("\"{}\"", fake_agent().display()) }
}

fn spec(name: &str, folder: &Path) -> AgentSpec {
    AgentSpec { name: name.into(), provider: fake(), folder: folder.join(name), ..AgentSpec::default() }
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

fn say(core: &mut Core, channel: ChannelId, text: &str) {
    core.execute(Command::send(channel, text)).unwrap();
    wait_until(core, |c| !c.any_busy());
}

/// Everything agents said in the channel, joined.
fn said(core: &Core, channel: ChannelId) -> String {
    let texts: Vec<String> = core
        .messages(channel)
        .iter()
        .filter(|m| m.author.agent().is_some())
        .filter_map(|m| match &m.body {
            MessageBody::Agent { text } | MessageBody::Error { text } | MessageBody::Notice { text } => {
                Some(text.clone())
            }
            _ => None,
        })
        .collect();
    texts.join("\n")
}

fn set(core: &mut Core, name: &str, value: &str, scope: SecretScope) -> Result<Outcome, CoreError> {
    core.execute(Command::SetSecret { name: name.into(), value: SecretValue::new(value), scope })
}

fn with_team_tools() -> Core {
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    core
}

fn named<'a>(secrets: &'a [Secret], name: &str) -> &'a Secret {
    secrets.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("no secret {name}"))
}

#[test]
fn secrets_are_kept_by_name_and_their_values_never_show() {
    logs();
    let value = "sk-never-shown-4f2a9c71";
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path()));

    set(&mut core, " openai-api key ", &format!("  {value}\n"), SecretScope::All).unwrap();
    let command = Command::SetSecret {
        name: "GH_TOKEN".into(),
        value: SecretValue::new("ghp-short"),
        scope: SecretScope::Agents(vec![ada, ada]),
    };
    assert!(!format!("{command:?}").contains("ghp-short"), "a command never prints its value");
    core.execute(command).unwrap();

    let secrets = core.secrets();
    let key = named(&secrets, "OPENAI_API_KEY");
    assert_eq!((key.hint.as_str(), key.set_by.as_str(), key.unreadable), ("••••9c71", "You", false));
    assert_eq!(key.scope, SecretScope::All);
    let token = named(&secrets, "GH_TOKEN");
    assert_eq!((token.hint.as_str(), &token.scope), ("••••", &SecretScope::Agents(vec![ada])));

    // People's mistakes, in their words.
    let error = |r: Result<Outcome, CoreError>| r.unwrap_err().to_string();
    assert_eq!(
        error(set(&mut core, "9LIVES", "x", SecretScope::All)),
        "A name uses capital letters, digits and _, and doesn't start with a digit."
    );
    assert_eq!(error(set(&mut core, "path", "x", SecretScope::All)), "PATH is set by the system. Pick another name.");
    assert_eq!(
        error(set(&mut core, "RTVELI_X", "x", SecretScope::All)),
        "RTVELI_X is set by the system. Pick another name."
    );
    assert_eq!(error(set(&mut core, "EMPTY", "  ", SecretScope::All)), "Paste the secret's value.");
    assert_eq!(
        error(set(&mut core, "NOBODY", "x", SecretScope::Agents(vec![]))),
        "Choose at least one agent for the secret, or give it to every agent."
    );
    let id = token.id;
    assert_eq!(
        error(core.execute(Command::RenameSecret { secret: id, name: "OPENAI_API_KEY".into() })),
        "A secret named \u{201c}OPENAI_API_KEY\u{201d} already exists."
    );

    core.execute(Command::RenameSecret { secret: id, name: "github token".into() }).unwrap();
    core.execute(Command::ScopeSecret { secret: id, scope: SecretScope::All }).unwrap();
    let renamed = core.secrets();
    assert_eq!(named(&renamed, "GITHUB_TOKEN").scope, SecretScope::All);
    core.execute(Command::DeleteSecret { secret: id }).unwrap();
    assert_eq!(core.secrets().len(), 1);
    assert_eq!(error(core.execute(Command::DeleteSecret { secret: id })), "That secret is gone.");

    // The activity log says what was done, never with the value.
    let activity: Vec<String> = core
        .activity()
        .unwrap()
        .iter()
        .filter(|a| a.kind == ActivityKind::Secret)
        .map(|a| a.text.clone())
        .rev()
        .collect();
    assert_eq!(
        activity,
        [
            "Set secret OPENAI_API_KEY for every agent",
            "Set secret GH_TOKEN for Ada",
            "Renamed secret GH_TOKEN to GITHUB_TOKEN",
            "Gave secret GITHUB_TOKEN to every agent",
            "Deleted secret GITHUB_TOKEN",
        ]
    );
    let snapshot = serde_json::to_string(&core.snapshot()).unwrap();
    assert!(snapshot.contains("OPENAI_API_KEY") && snapshot.contains("••••9c71"));
    for shown in [snapshot, serde_json::to_string(&core.activity().unwrap()).unwrap(), logged()] {
        assert!(!shown.contains(value) && !shown.contains("ghp-short"), "a value showed: {shown}");
    }
    assert!(logged().contains("secret saved"), "the logs were captured");
}

#[test]
fn agents_get_the_secrets_their_scope_allows_but_rtveli_s_tools_do_not() {
    logs();
    let value = "tok-for-ada-only-8d1e";
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let own = McpServerSpec::new("own", "/bin/cat");
    let ada = create(&mut core, AgentSpec { mcp_servers: vec![own], ..spec("Ada", dir.path()) });
    let linus = create(&mut core, spec("Linus", dir.path()));
    set(&mut core, "SERVICE_TOKEN", value, SecretScope::Agents(vec![ada])).unwrap();

    // It reaches Ada's program and her own server, set empty for the team tools; and what she
    // says back hides it.
    let channel = dm(&core, ada);
    say(&mut core, channel, "[env SERVICE_TOKEN]");
    assert!(
        said(&core, channel)
            .contains("Env SERVICE_TOKEN=•••• (SERVICE_TOKEN); servers: rtveli=, own=•••• (SERVICE_TOKEN)."),
        "{}",
        said(&core, channel)
    );
    let other = dm(&core, linus);
    say(&mut core, other, "[env SERVICE_TOKEN]");
    assert!(said(&core, other).contains("Env SERVICE_TOKEN=unset; servers: rtveli=unset."), "{}", said(&core, other));

    // A command's output hides it too.
    say(&mut core, channel, &format!("run echo {value}"));
    let call = core
        .messages(channel)
        .iter()
        .rev()
        .find_map(|m| if let MessageBody::Tool(call) = &m.body { Some(call.clone()) } else { None })
        .unwrap();
    assert_eq!(call.output.as_deref(), Some("ran echo •••• (SERVICE_TOKEN)"));
    assert_eq!(call.title, "Run `echo •••• (SERVICE_TOKEN)`");

    // A change restarts nothing: Ada gets it at her next start, and the vault says so.
    set(&mut core, "SERVICE_TOKEN", "tok-changed-value-77", SecretScope::Agents(vec![ada])).unwrap();
    assert_eq!(named(&core.secrets(), "SERVICE_TOKEN").next_start, [ada]);
    say(&mut core, channel, "[env SERVICE_TOKEN] again");
    assert!(!said(&core, channel).contains("tok-for-ada-only"), "the old value is hidden still");

    // Nothing an agent said holds a value, in memory or as clients get it.
    let from_agents: Vec<_> = core.messages(channel).iter().filter(|m| m.author.agent().is_some()).collect();
    let shown = serde_json::to_string(&from_agents).unwrap();
    let prompt_log = logged();
    for text in [shown, prompt_log] {
        assert!(!text.contains("tok-for-ada-only-8d1e"), "{text}");
    }
}

#[test]
fn a_chat_api_reads_its_key_from_the_vault_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let provider = Provider::OpenAi {
        // Nothing listens on port 9: past the key, a session fails to connect.
        base_url: "http://127.0.0.1:9/v1".into(),
        model: "tiny".into(),
        api_key_env: Some("TEST_VAULT_API_KEY".into()),
    };
    let ada = create(&mut core, AgentSpec { provider: provider.clone(), ..spec("Ada", dir.path()) });
    let linus = create(&mut core, AgentSpec { provider, ..spec("Linus", dir.path()) });
    // Only Linus gets it, and the variable isn't set where the tests run.
    set(&mut core, "TEST_VAULT_API_KEY", "sk-from-the-vault", SecretScope::Agents(vec![linus])).unwrap();
    // Each one's errors, once one says what it got to.
    let errors_until = |core: &mut Core, agent: AgentId, says: &str| -> Vec<String> {
        let channel = dm(core, agent);
        core.execute(Command::send(channel, "hello")).unwrap();
        let errors = |core: &Core| -> Vec<String> {
            core.messages(channel)
                .iter()
                .filter_map(|m| if let MessageBody::Error { text } = &m.body { Some(text.clone()) } else { None })
                .collect()
        };
        wait_until(core, |c| errors(c).iter().any(|e| e.contains(says)));
        errors(core)
    };
    let without = errors_until(&mut core, ada, "Add your API key as the secret TEST_VAULT_API_KEY");
    assert!(!without.iter().any(|e| e.contains("Is the server running?")), "{without:?}");
    let with = errors_until(&mut core, linus, "Is the server running?");
    assert!(!with.iter().any(|e| e.contains("Add your API key")), "{with:?}");
}

#[test]
fn an_agent_asks_for_a_secret_and_hears_whether_it_was_set() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = create(&mut core, spec("Ada", dir.path()));
    let channel = dm(&core, ada);

    say(&mut core, channel, r#"mcp ask_for_secret {"name": "sentry token", "why": "To read the crash reports."}"#);
    assert!(
        said(&core, channel).contains(
            "Tool said: Asked. If an owner sets it, it's in your environment as SENTRY_TOKEN from your next start. \
             You'll hear either way; carry on with what doesn't need it, or end your turn."
        ),
        "{}",
        said(&core, channel)
    );
    let ask = |core: &Core, nth: usize| {
        core.messages(channel)
            .iter()
            .filter(|m| matches!(m.body, MessageBody::SecretAsk { .. }))
            .nth(nth)
            .unwrap()
            .clone()
    };
    let first = ask(&core, 0);
    assert_eq!(
        first.body,
        MessageBody::SecretAsk {
            name: "SENTRY_TOKEN".into(),
            why: "To read the crash reports.".into(),
            exists: false,
            answer: None
        }
    );
    assert!(
        core.needs().iter().any(|n| matches!(n, Need::Secret { name, exists: false, .. } if name == "SENTRY_TOKEN"))
    );

    // Set: for Ada alone, and she hears it without the value.
    let answer = |value: Option<&str>, replace: bool, message| Command::AnswerSecretAsk {
        channel,
        message,
        answer: match value {
            Some(value) => SecretReply::Set { value: SecretValue::new(value), every: false, replace },
            None => SecretReply::No,
        },
    };
    core.execute(answer(Some("sntrys-crash-reports-91"), false, first.id)).unwrap();
    wait_until(&mut core, |c| !c.any_busy());
    assert_eq!(named(&core.secrets(), "SENTRY_TOKEN").scope, SecretScope::Agents(vec![ada]));
    let MessageBody::SecretAsk { answer: Some(given), .. } = ask(&core, 0).body else { panic!("not answered") };
    assert_eq!(given, SecretAnswer { set: true, kept: false, by: "The user".into() });
    assert!(said(&core, channel).contains("Set. It's in your environment as SENTRY_TOKEN from your next start."));
    assert!(!core.needs().iter().any(|n| matches!(n, Need::Secret { .. })));
    let again = core.execute(answer(None, false, first.id)).unwrap_err();
    assert_eq!(again.to_string(), "That ask is gone, or someone answered it already.");

    // Asked again for one that's there: replacing it takes choosing Replace.
    say(&mut core, channel, r#"mcp ask_for_secret {"name": "SENTRY_TOKEN", "why": "The old one expired."}"#);
    let second = ask(&core, 1);
    assert!(matches!(second.body, MessageBody::SecretAsk { exists: true, .. }));
    let refused = core.execute(answer(Some("sntrys-new-value-0042"), false, second.id)).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "A secret named \u{201c}SENTRY_TOKEN\u{201d} already exists. Choose Replace to change it."
    );
    assert_eq!(named(&core.secrets(), "SENTRY_TOKEN").hint, "••••s-91");
    core.execute(answer(Some("sntrys-new-value-0042"), true, second.id)).unwrap();
    wait_until(&mut core, |c| !c.any_busy());
    assert_eq!(named(&core.secrets(), "SENTRY_TOKEN").hint, "••••0042");

    // Declined: it hears no, and nothing is set.
    say(&mut core, channel, r#"mcp ask_for_secret {"name": "STRIPE_KEY", "why": "To refund the order."}"#);
    core.execute(answer(None, false, ask(&core, 2).id)).unwrap();
    wait_until(&mut core, |c| !c.any_busy());
    assert!(said(&core, channel).contains("They said no."));
    assert!(!core.secrets().iter().any(|s| s.name == "STRIPE_KEY"));
    let MessageBody::SecretAsk { answer: Some(given), .. } = ask(&core, 2).body else { panic!("not answered") };
    assert!(!given.set);

    // Kept: Ada already has it, so nothing changes but the card; she hears she has it.
    say(&mut core, channel, r#"mcp ask_for_secret {"name": "SENTRY_TOKEN", "why": "Is it still there?"}"#);
    let keep = |message| Command::AnswerSecretAsk { channel, message, answer: SecretReply::Keep };
    core.execute(keep(ask(&core, 3).id)).unwrap();
    wait_until(&mut core, |c| !c.any_busy());
    let MessageBody::SecretAsk { answer: Some(given), .. } = ask(&core, 3).body else { panic!("not answered") };
    assert_eq!(given, SecretAnswer { set: true, kept: true, by: "The user".into() });
    let kept = named(&core.secrets(), "SENTRY_TOKEN").clone();
    assert_eq!((kept.scope, kept.hint.as_str()), (SecretScope::Agents(vec![ada]), "••••0042"));
    let told = "Set. It's in your environment as SENTRY_TOKEN from your next start.";
    assert_eq!(said(&core, channel).matches(told).count(), 3, "set, replaced, kept");

    // Kept for an agent the scope leaves out: it joins the scope, and the value stays.
    let linus = create(&mut core, spec("Linus", dir.path()));
    let other = dm(&core, linus);
    say(&mut core, other, r#"mcp ask_for_secret {"name": "SENTRY_TOKEN", "why": "Me too."}"#);
    let linus_ask = core.messages(other).iter().find(|m| matches!(m.body, MessageBody::SecretAsk { .. })).unwrap().id;
    core.execute(Command::AnswerSecretAsk { channel: other, message: linus_ask, answer: SecretReply::Keep }).unwrap();
    wait_until(&mut core, |c| !c.any_busy());
    let kept = named(&core.secrets(), "SENTRY_TOKEN").clone();
    assert_eq!((kept.scope, kept.hint.as_str()), (SecretScope::Agents(vec![ada, linus]), "••••0042"));
    assert!(said(&core, other).contains(told));
    assert!(
        core.activity().unwrap().iter().any(|a| a.text == "Let Linus use secret SENTRY_TOKEN, as asked"),
        "the log says who was let use it"
    );

    // Nothing to keep: one that isn't there.
    say(&mut core, channel, r#"mcp ask_for_secret {"name": "NOT_THERE", "why": "x"}"#);
    let missing = ask(&core, 4).id;
    assert_eq!(
        core.execute(keep(missing)).unwrap_err().to_string(),
        "There's no secret named \u{201c}NOT_THERE\u{201d} that can be read, so there's nothing to keep. Set it instead."
    );

    // Set for every agent in the same answer.
    let every = SecretReply::Set { value: SecretValue::new("for-everyone-123"), every: true, replace: false };
    core.execute(Command::AnswerSecretAsk { channel, message: missing, answer: every }).unwrap();
    wait_until(&mut core, |c| !c.any_busy());
    assert_eq!(named(&core.secrets(), "NOT_THERE").scope, SecretScope::All);

    // A bad name is the agent's to fix.
    say(&mut core, channel, r#"mcp ask_for_secret {"name": "PATH", "why": "x"}"#);
    assert!(said(&core, channel).contains("PATH is set by the system. Pick another name."));
}

#[test]
fn a_backup_carries_no_secrets_and_the_key_stays_behind() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let mut core = Core::open(&data.join("rtveli.db"), Arc::new(|| {})).unwrap();
    set(&mut core, "API_KEY", "sk-stays-on-this-computer", SecretScope::All).unwrap();
    assert!(data.join("vault.key").exists());
    drop(core);

    // Opened again here, it reads.
    let core = Core::open(&data.join("rtveli.db"), Arc::new(|| {})).unwrap();
    assert!(!core.secrets()[0].unreadable);
    let backup = dir.path().join("backup");
    core.backup(&backup).unwrap();
    drop(core);
    assert!(!backup.join("vault.key").exists(), "the key isn't in the backup");
    let database = std::fs::read(backup.join("rtveli.db")).unwrap();
    assert!(!database.windows(9).any(|w| w == b"sk-stays-"));

    // Restored, here or on another computer: the names are back, the values aren't.
    for target in [data.clone(), dir.path().join("elsewhere")] {
        std::fs::create_dir_all(&target).unwrap();
        rtveli_core::backup::restore(&backup, &target, "test").unwrap();
        let core = Core::open(&target.join("rtveli.db"), Arc::new(|| {})).unwrap();
        let secret = &core.secrets()[0];
        assert_eq!((secret.name.as_str(), secret.unreadable), ("API_KEY", true), "{}", target.display());
    }
    assert_eq!(Secret::UNREADABLE, "Set it again: backups don't carry secrets.");
}

#[test]
fn a_missing_key_leaves_secrets_unreadable_without_stopping_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rtveli.db");
    let mut core = Core::open(&path, Arc::new(|| {})).unwrap();
    set(&mut core, "API_KEY", "sk-sealed-with-the-old-key", SecretScope::All).unwrap();
    drop(core);
    std::fs::remove_file(dir.path().join("vault.key")).unwrap();

    let mut core = Core::open(&path, Arc::new(|| {})).unwrap();
    assert!(core.secrets()[0].unreadable);
    // Set again, it reads, with a new key.
    set(&mut core, "API_KEY", "sk-sealed-with-a-new-key", SecretScope::All).unwrap();
    assert!(!core.secrets()[0].unreadable);
}

#[test]
fn the_marketplace_says_what_an_app_needs_and_adds_it_with_its_secrets() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let catalog: &'static Catalog = Box::leak(Box::new(Catalog {
        apps: vec![CatalogApp {
            id: "notes".into(),
            name: "Notes".into(),
            about: "Read and write notes.".into(),
            publisher: "Example".into(),
            homepage: "https://example.com".into(),
            mcp: McpServerSpec::new("notes", "npx -y notes-mcp"),
            // HOME is set wherever tests run.
            needs: vec!["NOTES_API_KEY".into(), "HOME".into()],
            tags: Vec::new(),
        }],
        ..Catalog::default()
    }));
    core.set_catalog(catalog);
    let ada = create(&mut core, spec("Ada", dir.path()));
    let linus = create(&mut core, spec("Linus", dir.path()));

    let needs = core.app_secrets();
    assert_eq!((needs[0].vault.len(), needs[0].environment.clone()), (0, vec!["HOME".to_string()]));
    assert_eq!(needs[0].missing, ["NOTES_API_KEY"]);

    let add = |secrets: &[(&str, &str)], agents: Vec<AgentId>| Command::AddApp {
        app: "notes".into(),
        agents,
        secrets: secrets.iter().map(|(n, v)| (n.to_string(), SecretValue::new(*v))).collect(),
    };
    let error = |r: Result<Outcome, CoreError>| r.unwrap_err().to_string();
    assert_eq!(
        error(core.execute(add(&[("OTHER_KEY", "x")], vec![ada]))),
        "Notes doesn't read OTHER_KEY, so it can't be set here."
    );
    assert_eq!(error(core.execute(add(&[], vec![]))), "Choose the agents to add it to.");
    assert!(core.agent(ada).unwrap().spec.mcp_servers.is_empty(), "a refused add changes nothing");

    core.execute(add(&[("notes api key", "notes-key-for-ada")], vec![ada])).unwrap();
    assert_eq!(core.agent(ada).unwrap().spec.mcp_servers[0].name, "notes");
    assert!(core.agent(linus).unwrap().spec.mcp_servers.is_empty());
    assert_eq!(named(&core.secrets(), "NOTES_API_KEY").scope, SecretScope::Agents(vec![ada]));
    assert_eq!(core.app_secrets()[0].vault, ["NOTES_API_KEY"]);
    assert!(core.app_secrets()[0].missing.is_empty());
    assert_eq!(
        error(core.execute(add(&[("NOTES_API_KEY", "again")], vec![linus]))),
        "A secret named \u{201c}NOTES_API_KEY\u{201d} already exists."
    );
    // Added again, where it's there already: nothing doubles.
    core.execute(add(&[], vec![ada, linus])).unwrap();
    assert_eq!(core.agent(ada).unwrap().spec.mcp_servers.len(), 1);
    assert_eq!(core.agent(linus).unwrap().spec.mcp_servers.len(), 1);
}

#[test]
fn an_address_gets_its_headers_filled_from_the_vault_or_is_left_out() {
    logs();
    let value = "ghp-header-value-5e0b";
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let mut github = McpServerSpec::new("github", "https://api.githubcopilot.com/mcp/");
    github.headers =
        vec![rtveli_core::model::McpHeader { name: "Authorization".into(), value: "Bearer ${GH_TEST_TOKEN}".into() }];
    let provider = Provider::Custom { command: format!("\"{}\" --mcp-http", fake_agent().display()) };
    let agent = |name: &str| AgentSpec {
        provider: provider.clone(),
        mcp_servers: vec![github.clone()],
        ..spec(name, dir.path())
    };
    let ada = create(&mut core, agent("Ada"));
    let linus = create(&mut core, agent("Linus"));
    set(&mut core, "GH_TEST_TOKEN", value, SecretScope::Agents(vec![ada])).unwrap();

    // Filled in as Ada's session starts; what she says back hides it.
    let channel = dm(&core, ada);
    say(&mut core, channel, "[headers]");
    assert!(
        said(&core, channel).contains("Headers: github [Authorization: Bearer •••• (GH_TEST_TOKEN)]."),
        "{}",
        said(&core, channel)
    );

    // Linus may not have it: he starts without the server, and the chat hears so once.
    let other = dm(&core, linus);
    say(&mut core, other, "[headers]");
    say(&mut core, other, "[headers] again");
    assert!(said(&core, other).contains("Headers: ."), "{}", said(&core, other));
    let notes: Vec<String> = core
        .messages(other)
        .iter()
        .filter_map(|m| if let MessageBody::Notice { text } = &m.body { Some(text.clone()) } else { None })
        .collect();
    assert_eq!(notes, ["github's server needs GH_TEST_TOKEN, which isn't set: Linus starts without it."]);

    // The agent's settings keep the reference, never the value.
    let snapshot = serde_json::to_string(&core.snapshot()).unwrap();
    assert!(snapshot.contains("Bearer ${GH_TEST_TOKEN}"));
    let messages = serde_json::to_string(core.messages(channel)).unwrap();
    for shown in [snapshot, messages, logged()] {
        assert!(!shown.contains(value), "the filled value showed: {shown}");
    }
}

#[test]
fn the_catalog_s_github_app_needs_a_token() {
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let github = |core: &Core| core.app_secrets().into_iter().find(|a| a.app == "github").unwrap();
    // Missing, unless the computer running the tests has one set.
    let before = github(&core);
    if std::env::var_os("GITHUB_TOKEN").is_some_and(|v| !v.is_empty()) {
        assert_eq!(before.environment, ["GITHUB_TOKEN"]);
    } else {
        assert_eq!(before.missing, ["GITHUB_TOKEN"]);
    }
    set(&mut core, "GITHUB_TOKEN", "ghp-in-the-vault-0001", SecretScope::All).unwrap();
    let after = github(&core);
    assert_eq!((after.vault, after.missing, after.environment), (vec!["GITHUB_TOKEN".to_string()], vec![], vec![]));
}

#[test]
fn a_value_split_by_other_news_stays_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path()));
    let channel = dm(&core, ada);
    set(&mut core, "API_KEY", "sk-0123456789", SecretScope::All).unwrap();
    let text = |core: &Core| serde_json::to_string(core.messages(channel)).unwrap();
    use rtveli_core::SessionEvent;
    core.apply_event(ada, channel, SessionEvent::MessageChunk("token is sk-01".into())).unwrap();
    // Spending and context use come between pieces of a reply: they don't let the start out.
    core.apply_event(ada, channel, SessionEvent::Usage { used: 10, size: 100 }).unwrap();
    core.apply_event(ada, channel, SessionEvent::Tokens(rtveli_core::model::Tokens::default())).unwrap();
    assert!(!text(&core).contains("sk-01"), "{}", text(&core));
    core.apply_event(ada, channel, SessionEvent::MessageChunk("23456789, done".into())).unwrap();
    core.apply_event(ada, channel, SessionEvent::TurnEnded { stop_reason: "end_turn".into() }).unwrap();
    let reply = core.messages(channel).iter().find_map(|m| match &m.body {
        MessageBody::Agent { text } => Some(text.clone()),
        _ => None,
    });
    assert_eq!(reply.as_deref(), Some("token is •••• (API_KEY), done"));
}

#[test]
fn a_header_falls_back_to_rtveli_s_environment_and_hides_it() {
    // HOME is set wherever tests run; setting a variable in a test needs `unsafe`, which the
    // workspace forbids.
    let home = std::env::var("HOME").unwrap();
    assert!(home.chars().count() >= 8, "HOME is long enough to hide");
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let mut server = McpServerSpec::new("files", "https://files.example.com/mcp");
    server.headers = vec![rtveli_core::model::McpHeader { name: "X-Home".into(), value: "${HOME}".into() }];
    let provider = Provider::Custom { command: format!("\"{}\" --mcp-http", fake_agent().display()) };
    let ada = create(&mut core, AgentSpec { provider, mcp_servers: vec![server], ..spec("Ada", dir.path()) });
    let channel = dm(&core, ada);
    say(&mut core, channel, "[headers]");
    assert!(said(&core, channel).contains("Headers: files [X-Home: •••• (HOME)]."), "{}", said(&core, channel));
    let shown = serde_json::to_string(core.messages(channel)).unwrap();
    assert!(!shown.contains(&home), "{shown}");
}

#[test]
fn next_start_names_the_agents_that_keep_what_a_secret_was() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path()));
    let linus = create(&mut core, spec("Linus", dir.path()));
    set(&mut core, "TOKEN", "first-value-1234", SecretScope::All).unwrap();
    assert!(named(&core.secrets(), "TOKEN").next_start.is_empty(), "nobody was running");
    let (ada_chat, linus_chat) = (dm(&core, ada), dm(&core, linus));
    say(&mut core, ada_chat, "hello");
    say(&mut core, linus_chat, "hello");

    // Narrowed: Linus keeps it until he starts again; Ada still gets it.
    let id = named(&core.secrets(), "TOKEN").id;
    core.execute(Command::ScopeSecret { secret: id, scope: SecretScope::Agents(vec![ada]) }).unwrap();
    assert_eq!(named(&core.secrets(), "TOKEN").next_start, [linus]);
    // A new value: Ada keeps the old one too.
    set(&mut core, "TOKEN", "second-value-5678", SecretScope::Agents(vec![ada])).unwrap();
    assert_eq!(named(&core.secrets(), "TOKEN").next_start, [ada, linus]);
    // Deleted: both still have a value of it.
    core.execute(Command::DeleteSecret { secret: id }).unwrap();
    let gone = core.secrets_gone();
    assert_eq!((gone[0].name.as_str(), gone[0].held_by.clone()), ("TOKEN", vec![ada, linus]));
    assert_eq!(core.snapshot().secrets_gone, gone);
}

#[test]
fn replacing_from_an_ask_keeps_the_scope_and_adds_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = create(&mut core, spec("Ada", dir.path()));
    let linus = create(&mut core, spec("Linus", dir.path()));
    let grace = create(&mut core, spec("Grace", dir.path()));
    set(&mut core, "SHARED_KEY", "old-shared-value-1", SecretScope::Agents(vec![ada, grace])).unwrap();
    let channel = dm(&core, linus);
    let ask = |core: &mut Core, why: &str| {
        say(core, channel, &format!(r#"mcp ask_for_secret {{"name": "SHARED_KEY", "why": "{why}"}}"#));
        core.messages(channel).iter().rev().find(|m| matches!(m.body, MessageBody::SecretAsk { .. })).unwrap().id
    };
    let first = ask(&mut core, "Mine expired.");
    // The ask says whom it reaches now, so the owner knows who else gets a new value.
    let scope = core.needs().into_iter().find_map(|n| match n {
        Need::Secret { exists: true, scope, .. } => scope,
        _ => None,
    });
    assert_eq!(scope, Some(SecretScope::Agents(vec![ada, grace])));
    let replace = |value: &str, every| SecretReply::Set { value: SecretValue::new(value), every, replace: true };
    core.execute(Command::AnswerSecretAsk { channel, message: first, answer: replace("new-shared-value-2", false) })
        .unwrap();
    wait_until(&mut core, |c| !c.any_busy());
    assert_eq!(named(&core.secrets(), "SHARED_KEY").scope, SecretScope::Agents(vec![ada, linus, grace]));

    let second = ask(&mut core, "For everyone, please.");
    core.execute(Command::AnswerSecretAsk { channel, message: second, answer: replace("new-shared-value-3", true) })
        .unwrap();
    wait_until(&mut core, |c| !c.any_busy());
    assert_eq!(named(&core.secrets(), "SHARED_KEY").scope, SecretScope::All);
}
