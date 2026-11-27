//! Permission rules: standing answers to agents' permission questions, so the user isn't asked
//! about the same safe command again and again.

use rtveli_model::{AgentId, PermissionKind, PermissionRequest, PermissionRule, RuleId};

use super::{Core, SessionKey};
use crate::CoreError;

/// What a rule makes of a question: the option to answer with, and a note for the channel.
pub(super) struct Ruling {
    pub option_id: String,
    pub note: String,
}

impl Core {
    pub fn rules(&self) -> &[PermissionRule] {
        &self.rules
    }

    /// The rule that answers `agent`'s question titled `title`: the agent's own rules come before
    /// rules for everyone, and among either a refusal wins.
    pub fn rule_for(&self, agent: AgentId, title: &str) -> Option<&PermissionRule> {
        let matching = |scope: Option<AgentId>| {
            let mut found = self.rules.iter().filter(|r| r.agent == scope && r.matches(title));
            let first = found.clone().find(|r| !r.allow);
            first.or_else(|| found.next())
        };
        matching(Some(agent)).or_else(|| matching(None))
    }

    /// How the rules answer `agent`'s question, if they do and the agent offers a fitting option.
    pub(super) fn ruling(&self, agent: AgentId, request: &PermissionRequest) -> Option<Ruling> {
        let rule = self.rule_for(agent, &request.title)?;
        let (once, any): (PermissionKind, fn(PermissionKind) -> bool) = if rule.allow {
            (PermissionKind::AllowOnce, PermissionKind::allows)
        } else {
            (PermissionKind::RejectOnce, |k| !k.allows())
        };
        let option =
            request.options.iter().find(|o| o.kind == once).or_else(|| request.options.iter().find(|o| any(o.kind)))?;
        let verb = if rule.allow { "Allowed" } else { "Refused" };
        Some(Ruling { option_id: option.id.clone(), note: format!("{verb} by your rule: {}", request.title) })
    }

    pub(super) fn add_rule(&mut self, agent: Option<AgentId>, pattern: &str, allow: bool) -> Result<(), CoreError> {
        let pattern = pattern.trim();
        if pattern.is_empty() || pattern.chars().count() > PermissionRule::MAX_PATTERN {
            return Err(CoreError::BadRule);
        }
        if let Some(agent) = agent {
            self.agent(agent).ok_or(rtveli_store::StoreError::NoSuchAgent(agent))?;
        }
        let rule = self.store.add_rule(agent, pattern, allow)?;
        self.rules.retain(|r| !(r.agent == agent && r.pattern == pattern));
        self.rules.push(rule);
        self.answer_by_rules();
        // Only Rtveli applies a refusal: sessions it covers stop acting unasked at once.
        if !allow {
            self.lower_running(agent);
        }
        Ok(())
    }

    pub(super) fn remove_rule(&mut self, rule: RuleId) -> Result<(), CoreError> {
        self.store.remove_rule(rule)?;
        self.rules.retain(|r| r.id != rule);
        Ok(())
    }

    /// Answer the questions waiting now that a rule covers.
    fn answer_by_rules(&mut self) {
        let waiting: Vec<(SessionKey, Ruling)> = self
            .live
            .iter()
            .filter_map(|(key, live)| Some((*key, self.ruling(key.agent, live.permission.as_ref()?)?)))
            .collect();
        for (key, ruling) in waiting {
            let Some(request) = self.live.get_mut(&key).and_then(|l| l.permission.take()) else { continue };
            if let Some(live) = self.live.get_mut(&key) {
                live.send(rtveli_agents::SessionCommand::Permission {
                    request_id: request.request_id,
                    option_id: Some(ruling.option_id),
                });
            }
            self.note(key.channel, ruling.note);
        }
        self.flush();
    }
}
