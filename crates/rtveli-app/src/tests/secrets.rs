//! The secrets vault in the window: Settings → Secrets (add, replace, re-scope, rename, delete,
//! set again), agents' asks in the chat, the Marketplace's keys, and the agent page's API key.
//! Whatever is typed as a value is masked while typed and never on screen after it's saved.

use std::time::Duration;

use rtveli_core::model::{AgentId, ChannelId, MessageBody, MessageId, Provider, Secret, SecretScope};
use rtveli_core::{Command, Need};
use rune::{Runtime, TextEdit};

use super::{connect, fake, press, preview, pump, runtime, set, text_of, type_text, visible};
use crate::app::{App, Pane, SettingsTab};
use crate::scenes;

/// The secret named `name`, as the window sees it.
fn secret(rt: &Runtime<App>, name: &str) -> Option<Secret> {
    rt.state.core.secrets().into_iter().find(|s| s.name == name)
}

/// Nothing on screen holds `value`: no text, and no label read out.
fn never_shows(rt: &Runtime<App>, value: &str) {
    for e in rt.elements() {
        let shown = [e.text.as_deref(), e.label.as_deref()];
        assert!(!shown.iter().flatten().any(|t| t.contains(value)), "`{value}` shows in {:?}", e.key);
    }
}

/// Press the field keyed `key` and type `text` into it, as a person does.
fn type_into(rt: &mut Runtime<App>, key: &str, text: &str) {
    press(rt, key);
    type_text(rt, text);
}

/// Whether the field keyed `key` draws its text masked.
fn masked(rt: &Runtime<App>, key: &str) -> bool {
    let paths: Vec<String> =
        rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k == key)).map(|e| e.path).collect();
    rt.elements().iter().any(|e| paths.iter().any(|p| e.path.starts_with(p.as_str())) && rt.element_is_secure(&e.path))
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

#[test]
fn a_secret_added_shows_its_hint_and_scope_and_never_its_value() {
    let mut rt = preview(scenes::secrets_empty);
    assert!(visible(&rt, "secrets-intro") && visible(&rt, "secrets-nothing"));
    press(&mut rt, "secret-new");
    assert!(!rt.state.can_save_secret(), "Add waits for a name and a value");
    type_into(&mut rt, "secret-name", "github-token");
    assert_eq!(text_of(&rt, "secret-name-help").as_deref(), Some("Saved as GITHUB_TOKEN."));
    type_into(&mut rt, "secret-value", "  ghp_typed1234567890abcd ");
    assert!(masked(&rt, "secret-value"), "the value is masked while it's typed");
    never_shows(&rt, "ghp_typed");
    press(&mut rt, "secret-value-show");
    assert!(rt.state.secrets.form.as_ref().is_some_and(|f| f.revealed));
    press(&mut rt, "secret-save");

    let saved = secret(&rt, "GITHUB_TOKEN")
        .unwrap_or_else(|| panic!("saved: {:?}", rt.state.secrets.form.as_ref().map(|f| &f.error)));
    assert_eq!((saved.hint.as_str(), &saved.scope), ("••••abcd", &SecretScope::All), "trimmed, for every agent");
    assert!(rt.state.secrets.form.is_none(), "the editor closes, and what was typed goes with it");
    assert!(visible(&rt, "secret-GITHUB_TOKEN") && visible(&rt, "secret-done"));
    let meta = text_of(&rt, "secret-meta-GITHUB_TOKEN").unwrap_or_default();
    assert!(meta.starts_with("••••abcd · Every agent · Set "), "{meta}");
    never_shows(&rt, "ghp_typed");

    // Editing never puts the value back: the field is empty and says what's kept.
    press(&mut rt, "secret-edit-GITHUB_TOKEN");
    assert_eq!(rt.state.secrets.form.as_ref().map(|f| f.value.text.as_str()), Some(""));
    never_shows(&rt, "ghp_typed");
    press(&mut rt, "secret-cancel");
    assert!(rt.state.secrets.form.is_none());
}

#[test]
fn a_secret_is_replaced_and_given_to_other_agents() {
    let mut rt = preview(scenes::secrets);
    let (rusa, dato) = (AgentId(1), AgentId(2));
    press(&mut rt, "secret-edit-GITHUB_TOKEN");
    type_into(&mut rt, "secret-value", "ghp_replaced000000ffff");
    press(&mut rt, "secret-scope/segment0");
    press(&mut rt, "secret-save");
    let token = secret(&rt, "GITHUB_TOKEN").unwrap();
    assert_eq!((token.hint.as_str(), token.scope), ("••••ffff", SecretScope::All));
    never_shows(&rt, "ghp_replaced");

    // No value typed: only who gets it changes, and its value stays.
    press(&mut rt, "secret-edit-SENTRY_AUTH_TOKEN");
    press(&mut rt, &format!("secret-agent-{}", dato.0));
    press(&mut rt, "secret-save");
    let sentry = secret(&rt, "SENTRY_AUTH_TOKEN").unwrap();
    assert_eq!((sentry.hint.as_str(), sentry.scope), ("••••d04e", SecretScope::Agents(vec![rusa, dato])));

    // Chosen agents with none chosen can't be saved.
    press(&mut rt, "secret-edit-STRIPE_PIN");
    press(&mut rt, &format!("secret-agent-{}", dato.0));
    assert!(!rt.state.can_save_secret() && visible(&rt, "secret-scope-note"));
}

#[test]
fn renaming_warns_and_names_are_checked() {
    let mut rt = preview(scenes::secrets);
    press(&mut rt, "secret-edit-GITHUB_TOKEN");
    set(&mut rt, |app| {
        if let Some(form) = &mut app.secrets.form {
            form.name = TextEdit::new("gh token");
        }
    });
    assert!(visible(&rt, "secret-rename-note"));
    assert_eq!(text_of(&rt, "secret-name-help").as_deref(), Some("Saved as GH_TOKEN."));
    press(&mut rt, "secret-save");
    assert!(secret(&rt, "GH_TOKEN").is_some() && secret(&rt, "GITHUB_TOKEN").is_none());

    press(&mut rt, "secret-new");
    for (name, problem) in [
        ("path", "PATH is set by the system. Pick another name."),
        ("openai api key", "A secret named \u{201c}OPENAI_API_KEY\u{201d} already exists."),
        ("1st", "A name uses capital letters, digits and _, and doesn't start with a digit."),
    ] {
        set(&mut rt, |app| {
            if let Some(form) = &mut app.secrets.form {
                form.name = TextEdit::new(name);
            }
        });
        type_into(&mut rt, "secret-value", "value-1234567890");
        press(&mut rt, "secret-save");
        assert_eq!(text_of(&rt, "secret-name-error").as_deref(), Some(problem));
    }
    assert_eq!(rt.state.core.secrets().len(), 4, "nothing was saved");
    never_shows(&rt, "value-1234567890");
}

#[test]
fn deleting_a_secret_asks_first() {
    let mut rt = preview(scenes::secrets);
    press(&mut rt, "secret-delete-STRIPE_PIN");
    assert!(secret(&rt, "STRIPE_PIN").is_some(), "the first press asks");
    assert!(texts(&rt).iter().any(|t| t == "Sure? Press again"));
    press(&mut rt, "secret-delete-STRIPE_PIN");
    assert!(secret(&rt, "STRIPE_PIN").is_none() && !visible(&rt, "secret-STRIPE_PIN"));
}

#[test]
fn a_secret_that_cant_be_read_is_set_again() {
    let mut rt = preview(scenes::secrets_restored);
    assert!(visible(&rt, "secrets-unreadable") && visible(&rt, "secret-unreadable-GITHUB_TOKEN"));
    assert!(texts(&rt).iter().any(|t| t == "Set again"));
    press(&mut rt, "secret-edit-GITHUB_TOKEN");
    assert!(rt.state.secrets.form.as_ref().is_some_and(|f| f.value.focused), "the value is what's missing");
    type_text(&mut rt, "ghp_setagain00000000aaaa");
    press(&mut rt, "secret-save");
    assert!(secret(&rt, "GITHUB_TOKEN").is_some_and(|s| !s.unreadable && s.hint == "••••aaaa"));
    assert!(!visible(&rt, "secret-unreadable-GITHUB_TOKEN"));
    never_shows(&rt, "ghp_setagain");
}

/// The ask in `channel` for `name`.
fn ask(rt: &Runtime<App>, channel: ChannelId, name: &str) -> MessageId {
    let found = rt.state.core.messages(channel).iter().find_map(|m| match &m.body {
        MessageBody::SecretAsk { name: asked, .. } if asked == name => Some(m.id),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no ask for {name}"))
}

fn answered(rt: &Runtime<App>, channel: ChannelId, id: MessageId) -> Option<bool> {
    rt.state.core.messages(channel).iter().find(|m| m.id == id).and_then(|m| match &m.body {
        MessageBody::SecretAsk { answer, .. } => answer.as_ref().map(|a| a.set),
        _ => None,
    })
}

#[test]
fn an_ask_is_set_replaced_or_declined_from_its_card() {
    let mut rt = preview(scenes::secret_ask);
    let (rusa, dato) = (AgentId(1), AgentId(2));
    let harvest = rt.state.selected.unwrap();

    // Nobody had set it: for Dato alone.
    let linear = ask(&rt, harvest, "LINEAR_API_KEY");
    let key = format!("secret-ask-{}", linear.0);
    type_into(&mut rt, &format!("{key}-value"), "lin_api_typed0000beef");
    assert!(masked(&rt, &format!("{key}-value")));
    press(&mut rt, &format!("{key}-set"));
    assert_eq!(answered(&rt, harvest, linear), Some(true));
    let saved = secret(&rt, "LINEAR_API_KEY").unwrap();
    assert_eq!((saved.hint.as_str(), saved.scope), ("••••beef", SecretScope::Agents(vec![dato])));
    assert!(texts(&rt).iter().any(|t| t == "You set LINEAR_API_KEY for Dato."), "the card shrinks to a line");
    assert!(rt.state.secret_asks.values().all(|a| a.value.text.is_empty()), "what was typed goes");
    never_shows(&rt, "lin_api_typed");

    // One that can't be read: say no.
    let sentry = ask(&rt, harvest, "SENTRY_AUTH_TOKEN");
    let key = format!("secret-ask-{}", sentry.0);
    assert!(rt.find(&format!("{key}-unreadable")).is_some());
    press(&mut rt, &format!("{key}-no"));
    assert_eq!(answered(&rt, harvest, sentry), Some(false));
    assert!(texts(&rt).iter().any(|t| t == "You said no to SENTRY_AUTH_TOKEN."));

    // One that's set, kept for Dato: replacing it gives it to Rusa too.
    set(&mut rt, |app| app.open_agent(rusa));
    let own = rt.state.selected.unwrap();
    let github = ask(&rt, own, "GITHUB_TOKEN");
    let key = format!("secret-ask-{}", github.0);
    assert!(visible(&rt, &format!("{key}-current")) && visible(&rt, &format!("{key}-scope")));
    assert!(!visible(&rt, &format!("{key}-value")), "no field until Replace");
    press(&mut rt, &format!("{key}-replace"));
    press(&mut rt, &format!("{key}-cancel"));
    assert!(!visible(&rt, &format!("{key}-value")), "Cancel goes back");
    press(&mut rt, &format!("{key}-replace"));
    assert_eq!(
        text_of(&rt, &format!("{key}-note")).as_deref(),
        Some("Saved encrypted on this computer, for Rusa. Agents in its scope (Dato) get the new value too."),
        "the new value reaches Dato too, so it isn't \"for Rusa only\""
    );
    assert!(rt.find(&format!("{key}-every")).is_none(), "its scope stays: no every agent");
    type_into(&mut rt, &format!("{key}-value"), "ghp_fromtheask00001111");
    press(&mut rt, &format!("{key}-set"));
    assert_eq!(answered(&rt, own, github), Some(true));
    let token = secret(&rt, "GITHUB_TOKEN").unwrap();
    assert_eq!(token.hint, "••••1111");
    assert!(token.scope.allows(rusa) && token.scope.allows(dato));
    never_shows(&rt, "ghp_fromtheask");
}

#[test]
fn an_ask_waits_on_you_with_the_same_controls() {
    let mut rt = preview(scenes::needs);
    let need = rt.state.core.needs().into_iter().find_map(|n| match n {
        Need::Secret { message, channel, .. } => Some((message, channel)),
        _ => None,
    });
    let (message, channel) = need.unwrap_or_else(|| panic!("no ask waits"));
    let key = format!("need-secret-{}", message.0);
    assert!(visible(&rt, &key) && visible(&rt, &format!("{key}-chat")));
    type_into(&mut rt, &format!("{key}-value"), "ghp_fromwaiting000022ff");
    press(&mut rt, &format!("{key}-every"));
    press(&mut rt, &format!("{key}-set"));
    assert_eq!(answered(&rt, channel, message), Some(true));
    assert_eq!(secret(&rt, "GITHUB_TOKEN").map(|s| s.scope), Some(SecretScope::All), "every agent, as ticked");
    assert!(!visible(&rt, &key), "it no longer waits");
    never_shows(&rt, "ghp_fromwaiting");
}

/// On a server: members get no Secrets part, and an agent's ask shows them it waits for an
/// owner, with nothing to answer it; it isn't in their Waiting on you.
#[test]
fn members_see_no_secrets_and_a_card_they_cant_answer() {
    let server = rtveli_server::test_support::demo_server();
    let mut owner = runtime(App::new(connect(&server, &server.owner)));
    let mut member = runtime(App::new(connect(&server, &server.member)));
    press(&mut owner, "rail-settings");
    assert!(visible(&owner, "settings-tab-secrets"));
    press(&mut member, "rail-settings");
    assert!(member.find("settings-tab-secrets").is_none(), "members don't see it");
    set(&mut member, |app| app.open_settings_tab(SettingsTab::Secrets));
    assert!(member.find("secrets-intro").is_none(), "nor can they open it");

    // An agent that asks for a secret: the fake agent, as the owner sets it up.
    let giorgi = owner.state.core.agents().iter().find(|a| a.name() == "Giorgi").map(|a| a.id).unwrap();
    let spec =
        owner.state.core.agent(giorgi).map(|a| rtveli_core::model::AgentSpec { provider: fake(), ..a.spec.clone() });
    owner.state.core.execute(Command::UpdateAgent { agent: giorgi, spec: spec.unwrap() }).unwrap();
    let chat = owner.state.core.direct_channel(giorgi).unwrap();
    let words = r#"mcp ask_for_secret {"name": "SENTRY_TOKEN", "why": "To read the crash reports."}"#;
    owner.state.core.execute(Command::send(chat, words)).unwrap();
    let asked = |app: &App| {
        app.core
            .messages(chat)
            .iter()
            .any(|m| matches!(&m.body, MessageBody::SecretAsk { name, .. } if name == "SENTRY_TOKEN"))
    };
    set(&mut member, |app| app.open_channel(chat));
    pump(&mut member, Duration::from_secs(30), asked);
    let id = ask(&member, chat, "SENTRY_TOKEN");
    let key = format!("secret-ask-{}", id.0);
    assert!(visible(&member, &format!("{key}-waiting")));
    assert!(member.find(&format!("{key}-value")).is_none() && member.find(&format!("{key}-no")).is_none());
    set(&mut member, App::open_needs);
    assert_eq!(member.state.pane, Pane::Needs);
    assert!(member.find(&format!("need-secret-{}", id.0)).is_none(), "not in their Waiting on you");

    set(&mut owner, |app| app.open_channel(chat));
    pump(&mut owner, Duration::from_secs(30), asked);
    assert!(visible(&owner, &format!("{key}-value")), "the owner answers it");
}

#[test]
fn adding_an_app_saves_the_key_it_needs() {
    // GitHub's token set where the tests run would count as set; the field shows only without it.
    if std::env::var_os("GITHUB_TOKEN").is_some_and(|v| !v.is_empty()) {
        return;
    }
    let mut rt = preview(scenes::market);
    let rusa = AgentId(1);
    assert!(visible(&rt, "market-need-github-GITHUB_TOKEN"));
    assert!(visible(&rt, "market-keys-note-github"));
    type_into(&mut rt, "market-secret-github-GITHUB_TOKEN", "ghp_frommarket0000cafe");
    assert!(masked(&rt, "market-secret-github-GITHUB_TOKEN"));
    press(&mut rt, "market-add-github");
    assert_eq!(rt.state.market.error, None);
    let token = secret(&rt, "GITHUB_TOKEN").unwrap();
    assert_eq!((token.hint.as_str(), token.scope), ("••••cafe", SecretScope::Agents(vec![rusa])));
    assert_eq!(rt.state.agents_with_app("github"), vec![rusa], "and the app is added, in the same step");
    assert!(rt.state.market.secrets.is_empty() && rt.state.market.open.is_none());
    never_shows(&rt, "ghp_frommarket");
}

#[test]
fn adding_an_app_shares_a_key_kept_for_others() {
    let mut rt = preview(scenes::market_keys);
    let (rusa, dato) = (AgentId(1), AgentId(2));
    assert!(visible(&rt, "market-key-github-GITHUB_TOKEN") && visible(&rt, "market-scope-github-GITHUB_TOKEN"));
    press(&mut rt, "market-add-github");
    assert_eq!(
        secret(&rt, "GITHUB_TOKEN").map(|s| s.scope),
        Some(SecretScope::Agents(vec![rusa, dato])),
        "core keeps them sorted"
    );
    assert_eq!(rt.state.agents_with_app("github"), vec![rusa]);
}

#[test]
fn the_agent_page_saves_a_new_secret_first_and_picks_one() {
    let mut rt = preview(scenes::agent_editor_key_new);
    let rusa = AgentId(1);
    assert_eq!(rt.state.agent_editor.provider.key_name.text, "OPENROUTER_API_KEY", "named for the address");
    type_into(&mut rt, "agent-api-key-value", "sk-or-typed-00009999");
    assert!(masked(&rt, "agent-api-key-value"));
    press(&mut rt, "agent-save");
    let key = secret(&rt, "OPENROUTER_API_KEY").unwrap();
    assert_eq!((key.hint.as_str(), key.scope), ("••••9999", SecretScope::Agents(vec![rusa])));
    let provider = rt.state.core.agent(rusa).map(|a| a.spec.provider.clone());
    assert!(matches!(provider, Some(Provider::OpenAi { api_key_env: Some(ref k), .. }) if k == "OPENROUTER_API_KEY"));
    never_shows(&rt, "sk-or-typed");

    // Picked from the menu; the page opens on a secret it uses.
    set(&mut rt, |app| app.edit_agent(rusa));
    assert!(texts(&rt).iter().any(|t| t == "OPENROUTER_API_KEY"));
    press(&mut rt, "agent-api-key");
    press(&mut rt, "agent-api-key-OPENAI_API_KEY");
    press(&mut rt, "agent-save");
    let provider = rt.state.core.agent(rusa).map(|a| a.spec.provider.clone());
    assert!(matches!(provider, Some(Provider::OpenAi { api_key_env: Some(ref k), .. }) if k == "OPENAI_API_KEY"));

    // A new secret's name that's taken stops the save, saying why, before anything changes.
    set(&mut rt, |app| app.edit_agent(rusa));
    press(&mut rt, "agent-api-key");
    press(&mut rt, "agent-api-key-new");
    set(&mut rt, |app| app.agent_editor.provider.key_name = TextEdit::new("openai api key"));
    type_into(&mut rt, "agent-api-key-value", "sk-clash-000000000000");
    press(&mut rt, "agent-save");
    assert_eq!(rt.state.pane, Pane::AgentEditor);
    assert_eq!(
        text_of(&rt, "agent-api-key-name-error").as_deref(),
        Some("A secret named \u{201c}OPENAI_API_KEY\u{201d} already exists.")
    );
    assert_eq!(secret(&rt, "OPENAI_API_KEY").map(|s| s.hint), Some("••••3f9a".into()), "nothing was saved");
    never_shows(&rt, "sk-clash");
}

#[test]
fn backups_say_secrets_stay_out() {
    let mut rt = preview(scenes::secrets);
    set(&mut rt, |app| {
        app.choose_settings_tab(SettingsTab::Workspace);
        app.backup.unreadable = 2;
    });
    assert!(texts(&rt).iter().any(|t| t.contains("Secrets' values stay out of it")));
    assert_eq!(text_of(&rt, "backup-secrets").as_deref(), Some("2 secrets need setting again in Settings → Secrets."));
    press(&mut rt, "backup-open-secrets");
    assert!(visible(&rt, "secrets-intro"));
}

/// A scene, and what it lays out.
type Shown = (fn(&mut App), &'static [&'static str]);

/// The values the vault's scenes keep: none may ever be on screen.
const SCENE_VALUES: [&str; 5] = ["sk-proj-preview", "ghp_previewtoken", "sntrys_preview", "sk-restored-0000", "4242"];

#[test]
fn the_vault_scenes_lay_out_their_parts_and_show_no_value() {
    let scenes: [Shown; 7] = [
        (scenes::secrets, &["secrets-intro", "secrets", "secret-GITHUB_TOKEN", "secret-new"]),
        (scenes::secrets_empty, &["secrets-nothing", "secret-new"]),
        (scenes::secrets_restored, &["secrets-unreadable", "secret-unreadable-GITHUB_TOKEN"]),
        (scenes::secrets_edit, &["secret-form", "secret-name", "secret-value", "secret-scope", "secret-save"]),
        (scenes::secret_ask, &["messages"]),
        (scenes::market_keys, &["market-keys-github", "market-scope-github-GITHUB_TOKEN"]),
        (scenes::agent_editor_key_new, &["agent-api-key", "agent-api-key-name", "agent-api-key-value"]),
    ];
    for (scene, keys) in scenes {
        let rt = preview(scene);
        super::assert_on_screen(&rt, keys);
        for value in SCENE_VALUES {
            never_shows(&rt, value);
        }
    }
}

#[test]
fn keep_lets_the_agent_use_a_secret_as_it_is() {
    let mut rt = preview(scenes::secret_ask);
    let (rusa, dato) = (AgentId(1), AgentId(2));
    set(&mut rt, |app| app.open_agent(rusa));
    let own = rt.state.selected.unwrap();
    let github = ask(&rt, own, "GITHUB_TOKEN");
    let key = format!("secret-ask-{}", github.0);
    assert_eq!(
        text_of(&rt, &format!("{key}-scope")).as_deref(),
        Some("It's kept for Dato. Keep lets Rusa use it too.")
    );
    assert!(texts(&rt).iter().any(|t| t == "Keep, and let Rusa use it"), "Keep says it widens who may use it");
    press(&mut rt, &format!("{key}-keep"));
    assert_eq!(answered(&rt, own, github), Some(true));
    let token = secret(&rt, "GITHUB_TOKEN").unwrap();
    assert_eq!((token.hint.as_str(), token.scope), ("••••7c21", SecretScope::Agents(vec![rusa, dato])));
    assert!(texts(&rt).iter().any(|t| t == "You kept GITHUB_TOKEN for Rusa."));
}

#[test]
fn keep_is_plain_when_the_agent_may_use_it_already() {
    let mut rt = preview(scenes::secret_ask);
    let (rusa, dato) = (AgentId(1), AgentId(2));
    let token = secret(&rt, "GITHUB_TOKEN").unwrap();
    rt.state
        .core
        .execute(Command::ScopeSecret { secret: token.id, scope: SecretScope::Agents(vec![rusa, dato]) })
        .unwrap();
    set(&mut rt, |app| app.open_agent(rusa));
    let own = rt.state.selected.unwrap();
    let key = format!("secret-ask-{}", ask(&rt, own, "GITHUB_TOKEN").0);
    assert!(rt.find(&format!("{key}-scope")).is_none());
    assert!(texts(&rt).iter().any(|t| t == "Keep") && !texts(&rt).iter().any(|t| t.starts_with("Keep, and")));
    press(&mut rt, &format!("{key}-keep"));
    assert_eq!(secret(&rt, "GITHUB_TOKEN").map(|s| s.scope), Some(SecretScope::Agents(vec![rusa, dato])), "unchanged");
}
