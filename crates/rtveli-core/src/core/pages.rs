//! The browser panel's tools: agents open, read and use pages in the desktop app's browser panel.
//! The app owns the pages, so a call isn't answered here: it waits as a [`PageCall`] until the
//! app takes it ([`Core::take_page_calls`]) and answers it. What the core decides first: whether
//! this session has the panel, whether a planning turn may change a page, and whether the agent
//! may open the site, asking the person for one that isn't this computer's.

use std::collections::HashSet;
use std::time::Instant;

use rtveli_hub::{Call, tools};
use rtveli_model::{AgentId, ChannelId};
use serde_json::Value;

use super::Core;
use super::turns::{SessionKey, Work};
use crate::CoreError;

/// A page tool call, for the app to carry out and answer.
pub struct PageCall {
    pub agent: AgentId,
    pub channel: ChannelId,
    /// `open_page`, `read_page`, `click`, `type_text` or `page_logs`.
    pub tool: String,
    pub args: Value,
    /// When it came: the app answers it before the hub stops waiting.
    pub at: Instant,
    call: Call,
}

impl PageCall {
    pub fn answer(self, result: Result<String, String>) {
        self.call.answer(result);
    }
}

/// The browser panel's side of the core.
#[derive(Default)]
pub(super) struct Pages {
    /// The app can show pages here; only then do sessions get the tools.
    pub(super) host: bool,
    waiting: Vec<PageCall>,
    /// Sites an agent asked to open, waiting for the person's answer: (channel, agent, site).
    pub(super) asking: Vec<(ChannelId, AgentId, String)>,
    /// Sites the person let an agent open this once, until the app restarts.
    allowed: HashSet<(AgentId, String)>,
}

/// The rule pattern that lets an agent open `site` without asking.
pub fn site_rule(site: &str) -> String {
    format!("Use the browser panel on {site}")
}

/// The site an address is on, and whether it's this computer: `None` for what isn't a web page.
pub fn site_of(url: &str) -> Option<(String, bool)> {
    let rest = url.trim().strip_prefix("http://").or_else(|| url.trim().strip_prefix("https://"))?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let name = if host.starts_with('[') {
        host.split_inclusive(']').next().unwrap_or(host)
    } else {
        host.split(':').next().unwrap_or(host)
    }
    .to_ascii_lowercase();
    if name.is_empty() {
        return None;
    }
    let here = matches!(name.as_str(), "localhost" | "127.0.0.1" | "[::1]" | "0.0.0.0") || name.ends_with(".localhost");
    Some((name, here))
}

impl Core {
    /// Whether the app can show pages (a desktop app on macOS or Windows): sessions started from
    /// now on get the browser panel's tools, where their agent may use the browser.
    pub fn set_pages_host(&mut self, host: bool) {
        self.pages.host = host;
    }

    /// Whether `agent`'s sessions get the browser panel's tools.
    pub(super) fn has_pages(&self, agent: &rtveli_model::Agent, has_tools: bool) -> bool {
        self.pages.host && has_tools && agent.spec.browser && !agent.spec.browse
    }

    /// The page tool calls waiting for the app, oldest first.
    pub fn take_page_calls(&mut self) -> Vec<PageCall> {
        std::mem::take(&mut self.pages.waiting)
    }

    /// A page tool call came: hold it for the app, or answer now why not.
    pub(super) fn page_call(&mut self, key: SessionKey, call: Call) {
        match self.check_page_call(key, &call.tool, &call.arguments) {
            Ok(None) => self.pages.waiting.push(PageCall {
                agent: key.agent,
                channel: key.channel,
                tool: call.tool.clone(),
                args: call.arguments.clone(),
                at: Instant::now(),
                call,
            }),
            Ok(Some(said)) => call.answer(Ok(said)),
            Err(why) => {
                tracing::info!(tool = call.tool, "page tool refused: {why}");
                call.answer(Err(why));
            }
        }
    }

    /// `Ok(None)`: the app carries it out. `Ok(Some(_))`: answered here (the person is asked).
    fn check_page_call(&mut self, key: SessionKey, tool: &str, args: &Value) -> Result<Option<String>, String> {
        let agent = self.agent(key.agent).ok_or("This agent no longer exists.")?;
        if !self.pages.host || !agent.spec.browser || agent.spec.browse {
            return Err("The browser panel isn't available to you here.".into());
        }
        let planning = self.live.get(&key).is_some_and(|l| l.planning);
        if planning && matches!(tool, tools::CLICK | tools::TYPE_TEXT) {
            return Err("You're planning: don't change anything yet. Read pages with open_page and read_page.".into());
        }
        if tool != tools::OPEN_PAGE {
            return Ok(None);
        }
        let url = args.get("url").and_then(Value::as_str).map(str::trim).unwrap_or_default();
        let (site, here) = site_of(url).ok_or("Give `url`, a web address starting with http:// or https://.")?;
        if here || self.pages.allowed.contains(&(key.agent, site.clone())) {
            return Ok(None);
        }
        match self.rule_for(key.agent, &site_rule(&site)) {
            Some(rule) if rule.allow => return Ok(None),
            Some(_) => return Err(format!("The user doesn't let you open pages on {site}.")),
            None => {}
        }
        // Full access asks nothing, but a turn that plans still asks before it goes somewhere new.
        let access = self.live.get(&key).map_or(agent.spec.access, |l| l.access);
        if access == rtveli_model::Access::FullAccess && !planning {
            return Ok(None);
        }
        if !self.pages.asking.iter().any(|(c, a, s)| *c == key.channel && *a == key.agent && *s == site) {
            self.pages.asking.push((key.channel, key.agent, site.clone()));
        }
        Ok(Some(format!(
            "Asked the user to let you open pages on {site}. You'll hear their answer as a new message; until then, \
             carry on with what doesn't need it, or end your turn."
        )))
    }

    /// The person answered an agent's ask to open pages on `site`: always, once, or no. The agent
    /// hears it.
    pub(super) fn allow_site(
        &mut self,
        channel: ChannelId,
        agent: AgentId,
        site: &str,
        allow: bool,
        always: bool,
    ) -> Result<(), CoreError> {
        let before = self.pages.asking.len();
        self.pages.asking.retain(|(c, a, s)| !(*c == channel && *a == agent && s == site));
        if self.pages.asking.len() == before {
            return Err(CoreError::NoSuchQuestion);
        }
        if always {
            self.add_rule(Some(agent), &site_rule(site), allow)?;
        } else if allow {
            self.pages.allowed.insert((agent, site.to_string()));
        }
        let by = match &self.actor {
            rtveli_model::Author::Person(person) => person.name.clone(),
            _ => "You".to_string(),
        };
        let name = self.agent(agent).map(|a| a.name().to_string()).unwrap_or_default();
        let (said, text) = if allow {
            (
                format!("{by} let {name} open pages on {site}."),
                format!("The user let you open pages on {site}. Open the page again."),
            )
        } else {
            (
                format!("{by} didn't let {name} open pages on {site}."),
                format!("The user didn't let you open pages on {site}."),
            )
        };
        // Said in the chat, and heard by the agent as that message.
        let conversation = self.conversations.get_mut(&(channel, None)).ok_or(CoreError::NoSuchQuestion)?;
        let id = conversation
            .push(&self.store, rtveli_model::Author::System, rtveli_model::MessageBody::Notice { text: said })?
            .id;
        let key = SessionKey::main(agent, channel);
        self.queue.push_back(key, Work::Message { id, text, from: None, model: None, plan: false });
        self.start_next(key);
        Ok(())
    }

    /// Sites agents in `channel` asked to open, waiting for the person: (agent, site).
    pub fn page_sites(&self, channel: ChannelId) -> Vec<(AgentId, String)> {
        self.pages.asking.iter().filter(|(c, _, _)| *c == channel).map(|(_, a, s)| (*a, s.clone())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_are_named_and_this_computers_known() {
        assert_eq!(site_of("http://localhost:5173/app"), Some(("localhost".into(), true)));
        assert_eq!(site_of("http://127.0.0.1:8000"), Some(("127.0.0.1".into(), true)));
        assert_eq!(site_of("http://[::1]:3000/"), Some(("[::1]".into(), true)));
        assert_eq!(site_of("http://shop.localhost"), Some(("shop.localhost".into(), true)));
        assert_eq!(site_of("https://Example.com/docs?q=1"), Some(("example.com".into(), false)));
        assert_eq!(site_of("https://user@example.com:8443"), Some(("example.com".into(), false)));
        assert_eq!(site_of("file:///etc/passwd"), None);
        assert_eq!(site_of("example.com"), None);
        assert_eq!(site_of("https://"), None);
    }
}
