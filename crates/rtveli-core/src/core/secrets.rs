//! The secrets vault: values kept sealed in the store (see [`crate::vault`]), opened once when the
//! core opens, given to agents' programs and their MCP servers as environment variables, and
//! hidden in whatever agents send back. Values never reach a client, a log, an activity entry, an
//! error or a prompt: only the commands that set them carry them.

use std::collections::{BTreeMap, HashMap};

use rtveli_agents::{Env, McpServer, SessionEvent, ToolCallUpdate};
use rtveli_model::{
    ActivityKind, AgentId, AppSecrets, Author, ChannelId, MessageBody, MessageId, Redactor, Secret, SecretAnswer,
    SecretError, SecretId, SecretScope, SecretValue, Timestamp, ToolCall,
};
use rtveli_store::{SavedSecret, StoreError};

use super::Core;
use super::turns::{SessionKey, Work};
use crate::command::{CoreError, Outcome};
use crate::conversation::Stream;

/// The vault as the core holds it: each secret as kept, and the values that opened.
#[derive(Default)]
pub(super) struct Secrets {
    pub(super) saved: Vec<SavedSecret>,
    values: HashMap<SecretId, SecretValue>,
    /// Values replaced or deleted since the core opened, by the name they had: agents started
    /// before may still have them, so they stay hidden too.
    retired: Vec<(String, SecretValue)>,
    /// Values filled into MCP servers' headers from Rtveli's own environment: hidden too.
    from_env: Vec<(String, SecretValue)>,
    /// Hides every value that opened, those retired and those from the environment.
    pub(super) redactor: Redactor,
    /// (agent, server, secret) said already: a server left out for want of a secret is said
    /// once, until the vault changes.
    told_missing: std::collections::HashSet<(AgentId, String, String)>,
    /// Per secret: when it last changed, and the agents running then that kept what it was
    /// (its value, its name, or a scope that reached them) until they start again.
    stale: HashMap<SecretId, (Timestamp, Vec<AgentId>)>,
    /// Secrets deleted while agents ran that keep them until they start again: name, when, who.
    gone: Vec<(String, Timestamp, Vec<AgentId>)>,
}

/// Seals a value for the secret it's given.
type Seal<'a> = dyn Fn(SecretId) -> Result<Vec<u8>, String> + 'a;

/// One secret to write: `id: None` for a new one; `value: None` keeps its value.
struct Write {
    id: Option<SecretId>,
    name: String,
    scope: SecretScope,
    value: Option<SecretValue>,
}

/// What an agent is told when an owner answers its ask.
fn told_set(name: &str) -> String {
    format!("Set. It's in your environment as {name} from your next start.")
}
const TOLD_NO: &str = "They said no.";

impl Core {
    /// Read the vault's secrets and open their values with its key.
    pub(super) fn load_secrets(&mut self) -> Result<(), CoreError> {
        let saved = self.store.secrets()?;
        let mut values = HashMap::new();
        for secret in &saved {
            match secret.sealed.as_deref().map(|sealed| self.vault.unseal(secret.id, sealed)) {
                Some(Some(value)) => {
                    values.insert(secret.id, value);
                }
                Some(None) => {
                    tracing::warn!(secret = %secret.name, "a secret's value doesn't open with this vault's key")
                }
                None => {}
            }
        }
        let old = std::mem::take(&mut self.secrets);
        self.secrets = Secrets {
            saved,
            values,
            retired: old.retired,
            from_env: old.from_env,
            redactor: Redactor::default(),
            told_missing: Default::default(),
            stale: old.stale,
            gone: old.gone,
        };
        self.rebuild_redactor();
        Ok(())
    }

    fn rebuild_redactor(&mut self) {
        let s = &self.secrets;
        let redactor = Redactor::new(
            s.saved
                .iter()
                .filter_map(|secret| s.values.get(&secret.id).map(|v| (secret.name.as_str(), v.expose())))
                .chain(s.retired.iter().chain(&s.from_env).map(|(name, value)| (name.as_str(), value.expose()))),
        );
        self.secrets.redactor = redactor;
    }

    /// Hide a value taken from Rtveli's own environment, as the vault's are.
    fn hide_too(&mut self, name: &str, value: &str) {
        if !self.secrets.from_env.iter().any(|(n, v)| n == name && v.expose() == value) {
            self.secrets.from_env.push((name.to_string(), SecretValue::new(value)));
            self.rebuild_redactor();
        }
    }

    /// Keep hiding a secret's value as it is now, after it changes or goes.
    fn retire(&mut self, secret: SecretId) {
        let name = self.secrets.saved.iter().find(|s| s.id == secret).map(|s| s.name.clone());
        if let (Some(name), Some(value)) = (name, self.secrets.values.get(&secret)) {
            self.secrets.retired.push((name, value.clone()));
        }
    }

    /// The vault's secrets, by name, without their values.
    pub fn secrets(&self) -> Vec<Secret> {
        self.secrets
            .saved
            .iter()
            .map(|s| Secret {
                id: s.id,
                name: s.name.clone(),
                scope: s.scope.clone(),
                hint: s.hint.clone(),
                set_by: s.set_by.clone(),
                updated_at: s.updated_at,
                unreadable: !self.secrets.values.contains_key(&s.id),
                next_start: self
                    .secrets
                    .stale
                    .get(&s.id)
                    .map(|(at, agents)| self.still_holding(*at, agents))
                    .unwrap_or_default(),
            })
            .collect()
    }

    /// Secrets deleted while agents ran that still hold them, until they start again.
    pub fn secrets_gone(&self) -> Vec<rtveli_model::GoneSecret> {
        self.secrets
            .gone
            .iter()
            .map(|(name, at, agents)| rtveli_model::GoneSecret {
                name: name.clone(),
                held_by: self.still_holding(*at, agents),
            })
            .filter(|gone| !gone.held_by.is_empty())
            .collect()
    }

    /// Those of `agents` with a session running that started before `at` (or in the same
    /// millisecond, to be safe): they still have what a secret was then.
    fn still_holding(&self, at: Timestamp, agents: &[AgentId]) -> Vec<AgentId> {
        let mut out: Vec<AgentId> = self
            .live
            .iter()
            .filter(|(key, live)| live.session.is_some() && live.started_at <= at && agents.contains(&key.agent))
            .map(|(key, _)| key.agent)
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// The agents with a session running that `scope` reaches.
    fn running(&self, scope: &SecretScope) -> Vec<AgentId> {
        let mut out: Vec<AgentId> = self
            .live
            .iter()
            .filter(|(key, live)| live.session.is_some() && scope.allows(key.agent))
            .map(|(key, _)| key.agent)
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Note who keeps what `secret` is now when it changes.
    fn mark_stale(&mut self, secret: SecretId, keeping: Vec<AgentId>) {
        let entry = self.secrets.stale.entry(secret).or_insert_with(|| (Timestamp::now(), Vec::new()));
        entry.0 = Timestamp::now();
        entry.1.extend(keeping);
        entry.1.sort();
        entry.1.dedup();
    }

    /// The scope of the secret by that name, if there's one.
    pub(crate) fn secret_scope(&self, name: &str) -> Option<SecretScope> {
        self.secret_named(name).map(|s| s.scope.clone())
    }

    /// For each Marketplace app, which variables it reads are in the vault, set where Rtveli
    /// runs, or missing.
    pub fn app_secrets(&self) -> Vec<AppSecrets> {
        self.catalog
            .apps
            .iter()
            .filter(|app| !app.needs.is_empty())
            .map(|app| {
                let mut out = AppSecrets { app: app.id.clone(), ..AppSecrets::default() };
                for name in &app.needs {
                    if self.secret_named(name).is_some_and(|s| self.secrets.values.contains_key(&s.id)) {
                        out.vault.push(name.clone());
                    } else if std::env::var_os(name).is_some_and(|v| !v.is_empty()) {
                        out.environment.push(name.clone());
                    } else {
                        out.missing.push(name.clone());
                    }
                }
                out
            })
            .collect()
    }

    /// Whether the vault has a secret by that name.
    pub(crate) fn has_secret(&self, name: &str) -> bool {
        self.secret_named(name).is_some()
    }

    fn secret_named(&self, name: &str) -> Option<&SavedSecret> {
        self.secrets.saved.iter().find(|s| s.name == name)
    }

    fn saved_secret(&self, secret: SecretId) -> Result<&SavedSecret, CoreError> {
        self.secrets.saved.iter().find(|s| s.id == secret).ok_or(CoreError::Secret(SecretError::NoSuchSecret))
    }

    /// A secret's value, if it opened.
    pub(super) fn secret_value(&self, secret: SecretId) -> Option<&str> {
        self.secrets.values.get(&secret).map(SecretValue::expose)
    }

    /// The secrets `agent` gets, by name: those whose value opened and whose scope reaches it.
    pub(super) fn env_for(&self, agent: AgentId) -> Env {
        Env::new(
            self.secrets.saved.iter().filter(|s| s.scope.allows(agent)).filter_map(|s| {
                self.secrets.values.get(&s.id).map(|value| (s.name.clone(), value.expose().to_string()))
            }),
        )
    }

    /// `server` with each of `env`'s names set empty, for a server that mustn't get them even
    /// if the agent program would pass its own environment on: Rtveli's team tools, Browse.
    pub(super) fn without_secrets(server: McpServer, env: &Env) -> McpServer {
        match server {
            McpServer::Stdio { name, command, args, env: mut own } => {
                for (secret, _) in env.iter() {
                    if own.get(secret).is_none() {
                        own.push(secret, "");
                    }
                }
                McpServer::Stdio { name, command, args, env: own }
            }
            other => other,
        }
    }

    /// An agent's own MCP server, ready to start with the secrets it may have: in its
    /// environment when started by command, in its headers' `${NAME}`s when at an address. `None`
    /// when a header names a secret it doesn't have: it starts without that server, and the chat
    /// hears so once.
    pub(super) fn ready_server(&mut self, key: SessionKey, server: McpServer, env: &Env) -> Option<McpServer> {
        let McpServer::Http { name, url, headers } = server else { return Some(Core::with_secrets(server, env)) };
        let mut filled = Env::default();
        for (header, template) in headers.iter() {
            // The vault's, else Rtveli's own environment's: what the Marketplace counts as set.
            let mut known: Vec<(String, String)> = Vec::new();
            for secret in rtveli_model::secret_refs(template) {
                match env.get(secret) {
                    Some(value) => known.push((secret.to_string(), value.to_string())),
                    None => {
                        if let Some(value) = std::env::var(secret).ok().filter(|v| !v.is_empty()) {
                            self.hide_too(secret, &value);
                            known.push((secret.to_string(), value));
                        }
                    }
                }
            }
            let lookup = |secret: &str| known.iter().find(|(n, _)| n == secret).map(|(_, v)| v.as_str());
            match rtveli_model::fill_secrets(template, lookup) {
                Ok(value) => filled.push(header, value),
                Err(secret) => {
                    let said = (key.agent, name.clone(), secret.clone());
                    if self.secrets.told_missing.insert(said) {
                        let text = format!(
                            "{name}'s server needs {secret}, which isn't set: {} starts without it.",
                            self.agent_name(key.agent)
                        );
                        if let Some(conversation) = self.conversations.get_mut(&key.at())
                            && let Err(e) = conversation.push(&self.store, Author::System, MessageBody::Notice { text })
                        {
                            tracing::warn!("could not say a server was left out: {e}");
                        }
                    }
                    tracing::info!(agent = %key.agent, server = name, secret, "left out an MCP server: a secret isn't set");
                    return None;
                }
            }
        }
        Some(McpServer::Http { name, url, headers: filled })
    }

    /// A server started by command, with the secrets the agent gets in its environment.
    fn with_secrets(server: McpServer, env: &Env) -> McpServer {
        match server {
            McpServer::Stdio { name, command, args, env: mut own } => {
                for (secret, value) in env.iter() {
                    if own.get(secret).is_none() {
                        own.push(secret, value);
                    }
                }
                McpServer::Stdio { name, command, args, env: own }
            }
            other => other,
        }
    }

    /// A name, value and scope as kept, checked.
    fn checked_scope(&self, scope: &SecretScope) -> Result<SecretScope, CoreError> {
        match scope {
            SecretScope::All => Ok(SecretScope::All),
            SecretScope::Agents(agents) => {
                let mut agents = agents.clone();
                agents.sort();
                agents.dedup();
                if agents.is_empty() {
                    return Err(SecretError::NoAgents.into());
                }
                if let Some(&gone) = agents.iter().find(|&&a| self.agent(a).is_none()) {
                    return Err(StoreError::NoSuchAgent(gone).into());
                }
                Ok(SecretScope::Agents(agents))
            }
        }
    }

    fn scope_label(&self, scope: &SecretScope) -> String {
        match scope {
            SecretScope::All => "every agent".into(),
            SecretScope::Agents(agents) => agents.iter().map(|&a| self.agent_name(a)).collect::<Vec<_>>().join(", "),
        }
    }

    /// Create a secret, or give one a new value and scope.
    pub(super) fn set_secret(&mut self, name: &str, value: &SecretValue, scope: &SecretScope) -> Result<(), CoreError> {
        let name = rtveli_model::Secret::normalize_name(name);
        Secret::validate_name(&name)?;
        let value = value.normalized()?;
        let scope = self.checked_scope(scope)?;
        let id = self.secret_named(&name).map(|s| s.id);
        self.write_secrets(vec![Write { id, name: name.clone(), scope: scope.clone(), value: Some(value) }])?;
        self.log(ActivityKind::Secret, format!("Set secret {name} for {}", self.scope_label(&scope)));
        Ok(())
    }

    /// Write checked secrets in one transaction, noting first who keeps what each one was.
    fn write_secrets(&mut self, writes: Vec<Write>) -> Result<(), CoreError> {
        for write in &writes {
            let Some(id) = write.id else { continue };
            let Some(old) = self.secrets.saved.iter().find(|s| s.id == id).cloned() else { continue };
            // A new value or name: everyone it reached keeps the old one. A new scope alone:
            // those it no longer reaches keep it.
            let keeping = if write.value.is_some() || write.name != old.name {
                self.running(&old.scope)
            } else {
                self.running(&old.scope).into_iter().filter(|&a| !write.scope.allows(a)).collect()
            };
            self.mark_stale(id, keeping);
            if write.value.is_some() {
                self.retire(id);
            }
        }
        if writes.iter().any(|w| w.value.is_some()) {
            self.vault.ready()?;
        }
        let by = self.actor_name();
        let hints: Vec<String> =
            writes.iter().map(|w| w.value.as_ref().map(|v| Secret::hint_for(v.expose())).unwrap_or_default()).collect();
        let vault = &self.vault;
        let seals: Vec<Option<Box<Seal<'_>>>> = writes
            .iter()
            .map(|w| w.value.as_ref().map(|value| Box::new(move |id: SecretId| vault.seal(id, value)) as Box<Seal<'_>>))
            .collect();
        let store_writes: Vec<rtveli_store::SecretWrite<'_>> = writes
            .iter()
            .zip(&seals)
            .zip(&hints)
            .map(|((w, seal), hint)| rtveli_store::SecretWrite {
                id: w.id,
                name: &w.name,
                scope: &w.scope,
                value: seal.as_ref().map(|seal| rtveli_store::NewValue { hint, set_by: &by, seal: seal.as_ref() }),
            })
            .collect();
        self.store.save_secrets(&store_writes)?;
        drop(store_writes);
        drop(seals);
        for write in &writes {
            tracing::info!(secret = write.name, "secret saved");
        }
        self.load_secrets()
    }

    pub(super) fn scope_secret(&mut self, secret: SecretId, scope: &SecretScope) -> Result<(), CoreError> {
        let name = self.saved_secret(secret)?.name.clone();
        let scope = self.checked_scope(scope)?;
        self.write_secrets(vec![Write { id: Some(secret), name: name.clone(), scope: scope.clone(), value: None }])?;
        self.log(ActivityKind::Secret, format!("Gave secret {name} to {}", self.scope_label(&scope)));
        Ok(())
    }

    pub(super) fn rename_secret(&mut self, secret: SecretId, name: &str) -> Result<(), CoreError> {
        let saved = self.saved_secret(secret)?;
        let (old, scope) = (saved.name.clone(), saved.scope.clone());
        let name = Secret::normalize_name(name);
        Secret::validate_name(&name)?;
        if name == old {
            return Ok(());
        }
        self.write_secrets(vec![Write { id: Some(secret), name: name.clone(), scope, value: None }])?;
        self.log(ActivityKind::Secret, format!("Renamed secret {old} to {name}"));
        Ok(())
    }

    pub(super) fn delete_secret(&mut self, secret: SecretId) -> Result<(), CoreError> {
        if let Some(account) = self.account_using(secret) {
            return Err(rtveli_model::AccountError::SecretInUse(account.name.clone()).into());
        }
        let saved = self.saved_secret(secret)?;
        let (name, scope) = (saved.name.clone(), saved.scope.clone());
        // Everyone it reaches keeps it, and so does anyone still holding an earlier value.
        let mut keeping = self.running(&scope);
        if let Some((at, agents)) = self.secrets.stale.get(&secret) {
            keeping.extend(self.still_holding(*at, agents));
        }
        keeping.sort();
        keeping.dedup();
        self.retire(secret);
        self.store.delete_secret(secret)?;
        self.secrets.stale.remove(&secret);
        if !keeping.is_empty() {
            self.secrets.gone.push((name.clone(), Timestamp::now(), keeping));
        }
        self.load_secrets()?;
        self.log(ActivityKind::Secret, format!("Deleted secret {name}"));
        Ok(())
    }

    /// Add a Marketplace app to agents (skipping those with a server by its name), setting the
    /// variables it reads given in `secrets` for those agents.
    pub(super) fn add_app(
        &mut self,
        app: &str,
        agents: &[AgentId],
        secrets: &BTreeMap<String, SecretValue>,
    ) -> Result<Outcome, CoreError> {
        let app = self.catalog.app(app).ok_or(CoreError::NoSuchApp)?;
        if agents.is_empty() {
            return Err(CoreError::AddAppToNobody);
        }
        let scope = self.checked_scope(&SecretScope::Agents(agents.to_vec()))?;
        let mut given = Vec::new();
        for (name, value) in secrets {
            let name = Secret::normalize_name(name);
            Secret::validate_name(&name)?;
            if !app.needs.contains(&name) {
                return Err(CoreError::NotNeeded { app: app.name.clone(), name });
            }
            if self.secret_named(&name).is_some() {
                return Err(SecretError::Taken(name).into());
            }
            given.push((name, value.normalized()?));
        }
        let mut changes = Vec::new();
        for &agent in agents {
            let mut spec = self.agent(agent).ok_or(StoreError::NoSuchAgent(agent))?.spec.clone();
            if spec.mcp_servers.iter().any(|s| s.name.eq_ignore_ascii_case(&app.mcp.name)) {
                continue;
            }
            spec.mcp_servers.push(app.mcp.clone());
            spec.validate()?;
            changes.push((agent, spec));
        }
        let names: Vec<String> = given.iter().map(|(name, _)| name.clone()).collect();
        let writes =
            given.into_iter().map(|(name, value)| Write { id: None, name, scope: scope.clone(), value: Some(value) });
        self.write_secrets(writes.collect())?;
        for name in names {
            self.log(ActivityKind::Secret, format!("Set secret {name} for {}", self.scope_label(&scope)));
        }
        for (agent, spec) in changes {
            self.update_agent(agent, &spec)?;
        }
        Ok(Outcome::Done)
    }

    /// The team tool: post the agent's ask for a secret as a card. It never sees the value.
    pub(super) fn ask_for_secret(&mut self, key: SessionKey, name: &str, why: &str) -> Result<String, String> {
        let name = Secret::normalize_name(name);
        Secret::validate_name(&name).map_err(|e| e.to_string())?;
        let exists = self.secret_named(&name).is_some();
        let author = Author::Agent(self.agent_ref(key.agent));
        let conversation = self.conversations.get_mut(&key.at()).ok_or("This channel no longer exists.")?;
        let body = MessageBody::SecretAsk { name: name.clone(), why: why.into(), exists, answer: None };
        conversation.push(&self.store, author, body).map_err(|e| e.to_string())?;
        Ok(format!(
            "Asked. If an owner sets it, it's in your environment as {name} from your next start. You'll hear \
             either way; carry on with what doesn't need it, or end your turn."
        ))
    }

    /// An owner answered an agent's ask: set the secret (replacing one by that name only when
    /// asked to), keep the one there for the agent too, or decline. The agent hears whether it
    /// has it now, never the value.
    pub(super) fn answer_secret_ask(
        &mut self,
        channel: ChannelId,
        message: MessageId,
        reply: &crate::command::SecretReply,
    ) -> Result<(), CoreError> {
        use crate::command::SecretReply;
        let at = self.holding(channel, message).ok_or(CoreError::NoSuchSecretAsk)?;
        let ask = self.conversations.get(&at).and_then(|c| c.messages().iter().find(|m| m.id == message)).and_then(
            |m| match (&m.body, m.author.agent()) {
                (MessageBody::SecretAsk { name, answer: None, .. }, Some(agent)) => Some((name.clone(), agent)),
                _ => None,
            },
        );
        let (name, agent) = ask.ok_or(CoreError::NoSuchSecretAsk)?;
        let with_agent = |scope: SecretScope| match scope {
            SecretScope::All => SecretScope::All,
            SecretScope::Agents(agents) => SecretScope::Agents(agents.into_iter().chain([agent]).collect()),
        };
        let (set, kept) = match reply {
            SecretReply::Set { value, every, replace } => {
                let value = value.normalized()?;
                let scope = match self.secret_named(&name).map(|s| s.scope.clone()) {
                    Some(_) if !replace => return Err(CoreError::SecretExists { name }),
                    _ if *every => SecretScope::All,
                    Some(scope) => with_agent(scope),
                    None => SecretScope::Agents(vec![agent]),
                };
                let scope = self.checked_scope(&scope)?;
                let id = self.secret_named(&name).map(|s| s.id);
                self.write_secrets(vec![Write { id, name: name.clone(), scope: scope.clone(), value: Some(value) }])?;
                let label = self.scope_label(&scope);
                self.log(ActivityKind::Secret, format!("Set secret {name} for {label}, as asked"));
                (true, false)
            }
            SecretReply::Keep => {
                let secret = self
                    .secret_named(&name)
                    .filter(|s| self.secrets.values.contains_key(&s.id))
                    .map(|s| (s.id, s.scope.clone()));
                let Some((id, scope)) = secret else { return Err(CoreError::NothingToKeep { name }) };
                if !scope.allows(agent) {
                    let scope = self.checked_scope(&with_agent(scope))?;
                    self.write_secrets(vec![Write { id: Some(id), name: name.clone(), scope, value: None }])?;
                }
                let who = self.agent_name(agent);
                self.log(ActivityKind::Secret, format!("Let {who} use secret {name}, as asked"));
                (true, true)
            }
            SecretReply::No => {
                let who = self.agent_name(agent);
                self.log(ActivityKind::Secret, format!("Said no to {who}'s ask for secret {name}"));
                (false, false)
            }
        };
        let by = match &self.actor {
            Author::Person(person) => person.name.clone(),
            _ => "The user".to_string(),
        };
        if let Some(conversation) = self.conversations.get_mut(&at) {
            conversation.edit(message, |body| {
                if let MessageBody::SecretAsk { answer, .. } = body {
                    *answer = Some(SecretAnswer { set, kept, by });
                }
            });
        }
        let text = if set { told_set(&name) } else { TOLD_NO.to_string() };
        let key = SessionKey { agent, channel, thread: at.1 };
        self.queue.push_back(key, Work::Message { id: message, text, from: None, model: None, plan: false });
        self.start_next(key);
        Ok(())
    }
}

/// `event` with every secret's value hidden, except streamed text, which [`Held`] hides.
pub(super) fn redact_event(redactor: &Redactor, event: SessionEvent) -> SessionEvent {
    if redactor.is_empty() {
        return event;
    }
    let hide = |text: &mut String| redactor.redact_in(text);
    let hide_some = |text: &mut Option<String>| {
        if let Some(text) = text {
            redactor.redact_in(text);
        }
    };
    let hide_edits = |edits: &mut [rtveli_model::FileEdit]| {
        for edit in edits {
            hide(&mut edit.new_text);
            hide_some(&mut edit.old_text);
            hide_some(&mut edit.diff);
        }
    };
    let hide_call = |call: &mut ToolCall| {
        hide(&mut call.title);
        hide_some(&mut call.input);
        hide_some(&mut call.output);
        hide_edits(&mut call.edits);
    };
    match event {
        SessionEvent::ToolCall(mut call) => {
            hide_call(&mut call);
            SessionEvent::ToolCall(call)
        }
        SessionEvent::ToolCallUpdate(mut update) => {
            let ToolCallUpdate { title, input, output, edits, .. } = &mut update;
            hide_some(title);
            hide_some(input);
            hide_some(output);
            hide_edits(edits);
            SessionEvent::ToolCallUpdate(update)
        }
        SessionEvent::Plan(mut steps) => {
            steps.iter_mut().for_each(|s| hide(&mut s.text));
            SessionEvent::Plan(steps)
        }
        SessionEvent::PermissionRequest(mut request) => {
            hide(&mut request.title);
            SessionEvent::PermissionRequest(request)
        }
        SessionEvent::Notice(mut text) => {
            hide(&mut text);
            SessionEvent::Notice(text)
        }
        SessionEvent::LimitReached(mut text) => {
            hide(&mut text);
            SessionEvent::LimitReached(text)
        }
        SessionEvent::Error(mut text) => {
            hide(&mut text);
            SessionEvent::Error(text)
        }
        other => other,
    }
}

/// Every string in a team tool call's arguments with secrets' values hidden, before the call
/// posts or keeps anything.
pub(super) fn redact_value(redactor: &Redactor, value: &mut serde_json::Value) {
    match value {
        serde_json::Value::String(text) => redactor.redact_in(text),
        serde_json::Value::Array(items) => items.iter_mut().for_each(|v| redact_value(redactor, v)),
        serde_json::Value::Object(fields) => fields.values_mut().for_each(|v| redact_value(redactor, v)),
        _ => {}
    }
}

/// Whether `event` ends a run of streamed text of `kind`, so text held back from it comes out:
/// text of the other kind, a tool call, a permission request, the turn ending, the program
/// exiting, or an error. Anything else (spending, context use, a steer's answer) can come between
/// two pieces of one value, so it doesn't.
pub(super) fn ends_text(event: &SessionEvent, kind: Stream) -> bool {
    match event {
        SessionEvent::MessageChunk(_) => kind != Stream::Reply,
        SessionEvent::ThoughtChunk(_) => kind != Stream::Thought,
        SessionEvent::ToolCall(_)
        | SessionEvent::PermissionRequest(_)
        | SessionEvent::TurnEnded { .. }
        | SessionEvent::Exited(_)
        | SessionEvent::Error(_)
        | SessionEvent::LimitReached(_) => true,
        _ => false,
    }
}

/// Streamed text, with secrets' values hidden even when one comes split across pieces: what
/// could be the start of a value waits for the next piece, or for the stream to end.
#[derive(Debug, Default)]
pub(super) struct Held {
    kind: Option<Stream>,
    text: String,
}

impl Held {
    /// The kind of text held back, if any.
    pub(super) fn kind(&self) -> Option<Stream> {
        self.kind.filter(|_| !self.text.is_empty())
    }

    /// Take a piece of `kind`: what can be shown now. Text held of another kind must be
    /// [released](Self::release) first.
    pub(super) fn take(&mut self, redactor: &Redactor, kind: Stream, piece: &str) -> String {
        let mut all = std::mem::take(&mut self.text);
        all.push_str(piece);
        let all = redactor.redact(&all).into_owned();
        let cut = all.len() - redactor.hold_back(&all);
        self.text = all[cut..].to_string();
        self.kind = Some(kind);
        all[..cut].to_string()
    }

    /// What was held back: the stream ended without a value.
    pub(super) fn release(&mut self) -> Option<(Stream, String)> {
        let text = std::mem::take(&mut self.text);
        let kind = self.kind.take()?;
        (!text.is_empty()).then_some((kind, text))
    }
}

#[cfg(test)]
mod tests {
    use rtveli_model::{FileEdit, PlanStep, ToolStatus};

    use super::*;

    fn redactor() -> Redactor {
        Redactor::new([("API_KEY", "sk-0123456789")])
    }

    #[test]
    fn a_value_split_across_pieces_is_hidden_whole() {
        let redactor = redactor();
        let mut held = Held::default();
        let mut shown = String::new();
        for piece in ["My key is sk-01", "2345", "6789, and that's", " it."] {
            shown.push_str(&held.take(&redactor, Stream::Reply, piece));
            assert!(!shown.contains("sk-01"), "part of the value showed: {shown}");
        }
        assert_eq!(held.release(), None);
        assert_eq!(shown, "My key is •••• (API_KEY), and that's it.");

        // What looked like the start of a value but wasn't comes out when the stream ends.
        let shown = held.take(&redactor, Stream::Thought, "ends in sk-0");
        assert_eq!(shown, "ends in ");
        assert_eq!(held.kind(), Some(Stream::Thought));
        assert_eq!(held.release(), Some((Stream::Thought, "sk-0".to_string())));
    }

    #[test]
    fn every_text_an_event_carries_is_hidden() {
        let redactor = redactor();
        let key = "sk-0123456789";
        let call = ToolCall {
            call_id: "c".into(),
            title: format!("Run `curl -H {key}`"),
            kind: "execute".into(),
            status: ToolStatus::Completed,
            edits: vec![FileEdit {
                path: ".env".into(),
                old_text: Some(format!("KEY={key}")),
                new_text: format!("KEY={key}\nOTHER=1"),
                diff: Some(format!("+KEY={key}")),
            }],
            input: Some(key.into()),
            output: Some(format!("token {key} ok")),
        };
        let SessionEvent::ToolCall(hidden) = redact_event(&redactor, SessionEvent::ToolCall(call)) else { panic!() };
        let json = serde_json::to_string(&hidden).unwrap();
        assert!(!json.contains(key) && json.contains("•••• (API_KEY)"), "{json}");
        assert_eq!(hidden.output.as_deref(), Some("token •••• (API_KEY) ok"));

        let update = ToolCallUpdate { output: Some(key.into()), ..ToolCallUpdate::default() };
        let SessionEvent::ToolCallUpdate(update) = redact_event(&redactor, SessionEvent::ToolCallUpdate(update)) else {
            panic!()
        };
        assert_eq!(update.output.as_deref(), Some("•••• (API_KEY)"));
        for event in
            [SessionEvent::Error(key.into()), SessionEvent::Notice(key.into()), SessionEvent::LimitReached(key.into())]
        {
            assert!(!format!("{:?}", redact_event(&redactor, event)).contains(key));
        }
        let plan = redact_event(&redactor, SessionEvent::Plan(vec![PlanStep::new(format!("Use {key}"))]));
        assert!(!format!("{plan:?}").contains(key));

        let mut args = serde_json::json!({ "text": format!("the key is {key}"), "list": [key], "n": 1 });
        redact_value(&redactor, &mut args);
        assert!(!args.to_string().contains(key), "{args}");
    }
}
