//! Agents' page tools, carried out in the browser panel: each agent gets a tab of its own, its
//! calls become scripts the pages host runs there (`crate::pages`), and what the scripts return
//! is written up for the agent as its tool's answer. The core decided before whether the agent
//! may (`Core::take_page_calls`); a call not answered in time is answered with that.

use std::time::{Duration, Instant};

use rtveli_core::PageCall;
use rtveli_core::model::AgentId;
use serde_json::Value;

use super::App;
use super::browser::Job;

/// How long a page may take to load before it's read as it is.
const LOAD_WAIT: Duration = Duration::from_secs(15);
/// How long after a click or typing the page is read: what it does settles first.
const SETTLE: Duration = Duration::from_millis(700);
/// How long a call may wait in all; the hub stops waiting at a minute.
const DEADLINE: Duration = Duration::from_secs(50);

/// What the page's script was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// Its text and controls: the answer.
    Read,
    /// A click or typing; the page is read after.
    Act,
    /// What it logged: the answer.
    Logs,
}

/// An agent's page tool call under way.
pub(crate) struct AgentCall {
    call: PageCall,
    job: u64,
    step: Step,
}

const SNAPSHOT: &str =
    "JSON.stringify(window.__rtveli ? window.__rtveli.snapshot() : { error: \"This page can't be read yet.\" })";
const LOGS: &str = "JSON.stringify(window.__rtveli ? { logs: window.__rtveli.logs() } : { logs: [] })";

impl App {
    /// Take the page tool calls the core holds, and tell it whether pages can show here.
    /// `true` when there were some.
    pub(super) fn take_page_calls(&mut self) -> bool {
        let host = self.pages.is_some();
        let Some(core) = self.core.local() else { return false };
        core.set_pages_host(host);
        let calls = core.take_page_calls();
        let any = !calls.is_empty();
        for call in calls {
            self.start_page_call(call);
        }
        any
    }

    fn start_page_call(&mut self, call: PageCall) {
        let tab = self.agent_tab(call.agent);
        let text = |name: &str| call.args.get(name).and_then(Value::as_str).unwrap_or_default().trim().to_string();
        let (url, target, typed) = (text("url"), json_text(&text("ref")), json_text(&text("text")));
        let submit = call.args.get("submit").and_then(Value::as_bool).unwrap_or(false);
        let opened = self.browser.tabs.iter().any(|t| t.id == tab && !t.url.is_empty());
        let tool = call.tool.clone();
        let (script, step, wait_load) = match tool.as_str() {
            "open_page" => {
                if let Some(t) = self.browser.tabs.iter_mut().find(|t| t.id == tab) {
                    t.url.clone_from(&url);
                    t.title.clear();
                    t.loading = true;
                    t.asked += 1;
                }
                // The person watches it happen.
                self.browser.open = true;
                self.browser.show(tab);
                (SNAPSHOT.to_string(), Step::Read, true)
            }
            _ if !opened => return call.answer(Err("Open a page first, with open_page.".into())),
            "read_page" => (SNAPSHOT.to_string(), Step::Read, true),
            "page_logs" => (LOGS.to_string(), Step::Logs, false),
            "click" => (format!("JSON.stringify(window.__rtveli.click({target}))"), Step::Act, false),
            "type_text" => {
                (format!("JSON.stringify(window.__rtveli.type({target}, {typed}, {submit}))"), Step::Act, false)
            }
            other => return call.answer(Err(format!("There is no tool called {other}."))),
        };
        let job = self.queue_job(tab, script, None, wait_load);
        self.wake_in(DEADLINE);
        self.browser.calls.push(AgentCall { call, job, step });
    }

    /// The agent's own tab: made, empty, the first time it needs one.
    fn agent_tab(&mut self, agent: AgentId) -> u64 {
        if let Some(tab) = self.browser.tabs.iter().find(|t| t.agent == Some(agent)) {
            return tab.id;
        }
        let id = self.browser.next_id();
        let tab = super::browser::Tab {
            id,
            url: String::new(),
            title: String::new(),
            loading: false,
            asked: 0,
            agent: Some(agent),
        };
        self.browser.tabs.push(tab);
        id
    }

    fn queue_job(&mut self, tab: u64, script: String, not_before: Option<Instant>, wait_load: bool) -> u64 {
        let id = self.browser.next_id();
        let load_by = wait_load.then(|| Instant::now() + LOAD_WAIT);
        if let Some(by) = load_by {
            self.wake_in(by - Instant::now());
        }
        self.browser.jobs.push(Job { id, tab, script, not_before, load_by });
        id
    }

    /// A job's script answered: the agent's answer, or, after a click or typing, the page read.
    pub(super) fn page_answered(&mut self, job: u64, result: Result<String, String>) {
        let Some(at) = self.browser.calls.iter().position(|c| c.job == job) else { return };
        let step = self.browser.calls[at].step;
        let value = result.map(|r| decode(&r));
        match (step, value) {
            (_, Err(why)) => self.browser.calls.remove(at).call.answer(Err(why)),
            (_, Ok(value)) if value.get("error").is_some() => {
                let why = value["error"].as_str().unwrap_or("The page couldn't do that.").to_string();
                self.browser.calls.remove(at).call.answer(Err(why));
            }
            (Step::Read, Ok(value)) => self.browser.calls.remove(at).call.answer(Ok(page_text(&value))),
            (Step::Logs, Ok(value)) => self.browser.calls.remove(at).call.answer(Ok(logs_text(&value))),
            (Step::Act, Ok(_)) => {
                let tab = self.browser.tabs.iter().find(|t| t.agent == Some(self.browser.calls[at].call.agent));
                let Some(tab) = tab.map(|t| t.id) else {
                    return self.browser.calls.remove(at).call.answer(Err("Its tab was closed.".into()));
                };
                let next = self.queue_job(tab, SNAPSHOT.to_string(), Some(Instant::now() + SETTLE), true);
                self.wake_in(SETTLE);
                let call = &mut self.browser.calls[at];
                call.job = next;
                call.step = Step::Read;
            }
        }
    }

    /// Answer the calls that waited too long, before the hub gives up on them. `true` when any.
    pub(super) fn expire_page_calls(&mut self) -> bool {
        let now = Instant::now();
        let (late, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.browser.calls)
            .into_iter()
            .partition(|c| now.duration_since(c.call.at) >= DEADLINE);
        self.browser.calls = waiting;
        let any = !late.is_empty();
        for call in late {
            self.browser.jobs.retain(|j| j.id != call.job);
            call.call.answer(Err("The page didn't answer in time.".into()));
        }
        any
    }

    /// Poll again after `after`, for a page that settles or a call that runs out of time.
    fn wake_in(&self, after: Duration) {
        let wake = self.wake.clone();
        let spawned = std::thread::Builder::new().name("page-timer".into()).spawn(move || {
            std::thread::sleep(after);
            wake();
        });
        if let Err(error) = spawned {
            tracing::warn!(%error, "a page timer didn't start");
        }
    }
}

/// A string as a JavaScript literal.
fn json_text(text: &str) -> String {
    Value::String(text.to_string()).to_string()
}

/// What a script returned: it returns JSON text, which the web view hands over JSON-encoded again.
fn decode(result: &str) -> Value {
    match serde_json::from_str::<Value>(result) {
        Ok(Value::String(inner)) => serde_json::from_str(&inner).unwrap_or(Value::String(inner)),
        Ok(value) => value,
        Err(_) => Value::String(result.to_string()),
    }
}

/// A page, as the agent reads it: where it is, its text, then its controls by number.
pub fn page_text(page: &Value) -> String {
    let field = |name: &str| page.get(name).and_then(Value::as_str).unwrap_or_default();
    let mut out = format!("{} \u{2014} {}\n", field("title").trim(), field("url"));
    let text = field("text").trim();
    out.push('\n');
    out.push_str(if text.is_empty() { "(No text on the page.)" } else { text });
    out.push('\n');
    if page.get("cut").and_then(Value::as_bool).unwrap_or(false) {
        out.push_str("(The page goes on; this is its start.)\n");
    }
    let controls = page.get("controls").and_then(Value::as_array).cloned().unwrap_or_default();
    if !controls.is_empty() {
        out.push_str("\nControls:\n");
        for c in &controls {
            let get = |name: &str| c.get(name).and_then(Value::as_str).unwrap_or_default();
            out.push_str(&format!("[{}] {} \"{}\"", get("ref"), get("role"), get("name")));
            if let Some(value) = c.get("value").and_then(Value::as_str) {
                out.push_str(&format!(" = \"{value}\""));
            }
            if c.get("checked").and_then(Value::as_bool) == Some(true) {
                out.push_str(" (checked)");
            }
            if let Some(href) = c.get("href").and_then(Value::as_str) {
                out.push_str(&format!(" \u{2192} {href}"));
            }
            out.push('\n');
        }
    }
    out
}

/// What a page logged, one line each.
pub fn logs_text(logs: &Value) -> String {
    let lines: Vec<String> = logs
        .get("logs")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .map(|l| {
                    let get = |name: &str| l.get(name).and_then(Value::as_str).unwrap_or_default();
                    format!("[{}] {}", get("level"), get("text"))
                })
                .collect()
        })
        .unwrap_or_default();
    if lines.is_empty() { "Nothing logged since the page loaded.".into() } else { lines.join("\n") }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_page_reads_as_its_text_then_its_controls_by_number() {
        let page = json!({
            "title": "Harvest tastings", "url": "http://localhost:5173/", "text": "Book a tasting\nOpen daily", "cut": false,
            "controls": [
                { "ref": "e1", "role": "link", "name": "About", "href": "/about" },
                { "ref": "e2", "role": "textbox", "name": "Email", "value": "" },
                { "ref": "e3", "role": "checkbox", "name": "Remember me", "checked": true },
                { "ref": "e4", "role": "button", "name": "Book" }
            ]
        });
        assert_eq!(
            page_text(&page),
            "Harvest tastings \u{2014} http://localhost:5173/\n\nBook a tasting\nOpen daily\n\nControls:\n\
             [e1] link \"About\" \u{2192} /about\n[e2] textbox \"Email\" = \"\"\n[e3] checkbox \"Remember me\" (checked)\n\
             [e4] button \"Book\"\n"
        );
        let cut = json!({ "title": "", "url": "http://localhost:5173/", "text": "", "cut": true, "controls": [] });
        assert!(page_text(&cut).contains("(No text on the page.)\n(The page goes on; this is its start.)"));
    }

    #[test]
    fn what_scripts_return_is_read_however_the_view_wraps_it() {
        assert_eq!(decode("\"{\\\"ok\\\":true}\""), json!({ "ok": true }), "JSON text, encoded again");
        assert_eq!(decode("{\"ok\":true}"), json!({ "ok": true }));
        assert_eq!(logs_text(&json!({ "logs": [] })), "Nothing logged since the page loaded.");
        let logs = json!({ "logs": [{ "level": "error", "text": "x is undefined" }, { "level": "network", "text": "404 /api" }] });
        assert_eq!(logs_text(&logs), "[error] x is undefined\n[network] 404 /api");
    }
}
