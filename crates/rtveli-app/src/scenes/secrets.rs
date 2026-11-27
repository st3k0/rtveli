//! The secrets vault's scenes: Settings → Secrets (full, empty, restored, editing), agents'
//! asks for a secret in the chat, the Marketplace asking for an app's key, and the agent page
//! making a new secret for its API key.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use rtveli_core::model::{AgentId, AgentSpec, MessageBody, Provider, SecretAnswer, SecretScope, SecretValue};
use rtveli_core::{Command, Core, SessionEvent};

use super::{core, direct, event, team};
use crate::app::{App, KeySource, SettingsTab, Which};

/// Keep a secret; previews panic if one can't be.
fn set(app: &mut App, name: &str, value: &str, scope: SecretScope) {
    let command = Command::SetSecret { name: name.into(), value: SecretValue::new(value), scope };
    if let Err(e) = app.core.execute(command) {
        panic!("preview secret: {e}");
    }
}

fn agents(app: &App) -> (AgentId, AgentId) {
    let ids: Vec<AgentId> = app.core.agents().iter().map(|a| a.id).collect();
    match (ids.first(), ids.get(1)) {
        (Some(&a), Some(&b)) => (a, b),
        _ => panic!("previews have a team of two"),
    }
}

/// The window on a workspace kept on disk, whose vault holds `names` with values it can't read:
/// as after restoring a backup, which leaves values out. Secrets kept from here on read.
fn restored(app: &mut App, names: &[&str]) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "rtveli-preview-vault-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let db = dir.join("rtveli.db");
    let open = || Core::open(&db, Arc::new(|| {})).unwrap_or_else(|e| panic!("preview workspace: {e}"));
    let mut first = open();
    for name in names {
        let command = Command::SetSecret {
            name: (*name).into(),
            value: SecretValue::new("sk-restored-0000"),
            scope: SecretScope::All,
        };
        if let Err(e) = rtveli_core::Workspace::execute(&mut first, command) {
            panic!("preview secret: {e}");
        }
    }
    drop(first);
    let _ = std::fs::remove_file(dir.join(rtveli_core::paths::VAULT_KEY_FILE));
    app.core = Box::new(open());
}

/// The team's keys: one for every agent, one for both by name, one for Rusa alone.
fn keys(app: &mut App) {
    let (rusa, dato) = agents(app);
    set(app, "OPENAI_API_KEY", "sk-proj-preview-3f9a", SecretScope::All);
    set(app, "GITHUB_TOKEN", "ghp_previewtoken7c21", SecretScope::Agents(vec![rusa, dato]));
    set(app, "SENTRY_AUTH_TOKEN", "sntrys_preview_d04e", SecretScope::Agents(vec![rusa]));
    set(app, "STRIPE_PIN", "4242", SecretScope::Agents(vec![dato]));
}

/// Settings → Secrets with the team's keys.
pub fn secrets(app: &mut App) {
    team(app);
    keys(app);
    app.open_settings_tab(SettingsTab::Secrets);
}

/// Settings → Secrets before any are kept.
pub fn secrets_empty(app: &mut App) {
    team(app);
    app.open_settings_tab(SettingsTab::Secrets);
}

/// After a restore: two secrets came back without their values, and say so.
pub fn secrets_restored(app: &mut App) {
    restored(app, &["GITHUB_TOKEN", "OPENROUTER_API_KEY"]);
    team(app);
    let (rusa, _) = agents(app);
    set(app, "SENTRY_AUTH_TOKEN", "sntrys_preview_d04e", SecretScope::Agents(vec![rusa]));
    app.open_settings_tab(SettingsTab::Secrets);
}

/// GitHub's token opened to change: renamed, for the agents chosen.
pub fn secrets_edit(app: &mut App) {
    secrets(app);
    if let Some(id) = app.core.secrets().iter().find(|s| s.name == "GITHUB_TOKEN").map(|s| s.id) {
        app.edit_secret(id);
    }
    if let Some(form) = &mut app.secrets.form {
        form.name = rune::TextEdit::new("gh token");
    }
}

/// Agents ask for keys, one in each state: Dato for one nobody has set yet and Rusa for one that
/// can't be read, in #harvest; Rusa for one that's set, in her own chat; an earlier one answered.
pub fn secret_ask(app: &mut App) {
    restored(app, &["SENTRY_AUTH_TOKEN"]);
    team(app);
    let (rusa, dato) = agents(app);
    set(app, "GITHUB_TOKEN", "ghp_previewtoken7c21", SecretScope::Agents(vec![dato]));
    let Some(harvest) = app.selected else { return };
    let ask = |name: &str, why: &str, answer: Option<SecretAnswer>| MessageBody::SecretAsk {
        name: name.into(),
        why: why.into(),
        exists: false,
        answer,
    };
    let own = direct(app, rusa);
    event(app, rusa, own, SessionEvent::Ready { session_id: "preview".into(), resumed: false });
    for (channel, agent, body) in [
        (
            own,
            rusa,
            ask(
                "OPENAI_API_KEY",
                "To summarise the reviews.",
                Some(SecretAnswer { set: false, kept: false, by: "The user".into() }),
            ),
        ),
        (own, rusa, ask("GITHUB_TOKEN", "To open the pull request for the booking fix.", None)),
        (harvest, dato, ask("LINEAR_API_KEY", "To move the **booking** issues to Done as they ship.", None)),
        (harvest, rusa, ask("SENTRY_AUTH_TOKEN", "To read the crash reports from last night.", None)),
    ] {
        if let Err(e) = core(app).post_as(channel, agent, body) {
            panic!("preview ask: {e}");
        }
    }
}

/// The Marketplace with GitHub open for Rusa, and its token already kept for Dato.
pub fn market_keys(app: &mut App) {
    super::market(app);
    let (_, dato) = agents(app);
    set(app, "GITHUB_TOKEN", "ghp_previewtoken7c21", SecretScope::Agents(vec![dato]));
}

/// A new OpenAI-compatible agent whose key is made as a secret when it's saved.
pub fn agent_editor_key_new(app: &mut App) {
    team(app);
    set(app, "OPENAI_API_KEY", "sk-proj-preview-3f9a", SecretScope::All);
    let (rusa, _) = agents(app);
    if let Some(spec) = app.core.agent(rusa).map(|a| AgentSpec {
        provider: Provider::OpenAi {
            base_url: "https://openrouter.ai/api/v1".into(),
            model: "openai/gpt-5".into(),
            api_key_env: Some("OPENAI_API_KEY".into()),
        },
        ..a.spec.clone()
    }) && let Err(e) = app.core.execute(Command::UpdateAgent { agent: rusa, spec })
    {
        panic!("preview agent: {e}");
    }
    app.edit_agent(rusa);
    app.choose_key(Which::Main, KeySource::New);
    app.agent_editor.provider.key_value = crate::app::value_field();
}
