//! The browser panel: web pages beside the chat, in tabs, such as the app an agent is building
//! (`http://localhost:5173`). This is what the panel holds and what its buttons do; the pages
//! themselves are the system's web views, placed over the panel by a [`Pages`] host
//! (`crate::pages`). Without one (headless runs, tests, Linux) the panel still works as state,
//! and links open in the person's own browser.

use std::time::Instant;

use rtveli_core::model::AgentId;
use rtveli_i18n::{tr, trf};
use rune::{TextEdit, Tx};
use rune_kit::shell::PaneState;

use super::App;

/// A tab: the page it shows, as the web view last said.
#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: u64,
    /// Where it is now: what was asked for, then where the page went.
    pub url: String,
    /// The page's title; empty until it says.
    pub title: String,
    pub loading: bool,
    /// Bumped each time the person asks for a page (`url`), so the host loads it once.
    pub asked: u64,
    /// The agent whose tab it is: its page tools work here, and only here.
    pub agent: Option<AgentId>,
}

impl Tab {
    /// What its tab says: the page's title, else its address without the scheme.
    pub fn label(&self) -> String {
        let title = self.title.trim();
        if !title.is_empty() {
            return title.to_string();
        }
        let bare = self.url.split_once("://").map_or(self.url.as_str(), |(_, rest)| rest);
        if bare.is_empty() { tr("New tab") } else { bare.trim_end_matches('/').to_string() }
    }
}

/// Something the person asked a page to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageCommand {
    Back,
    Forward,
    Reload,
}

/// What a page told its host, for the panel to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageEvent {
    Title {
        tab: u64,
        title: String,
    },
    /// It went somewhere: a link, a redirect, its own script.
    Went {
        tab: u64,
        url: String,
    },
    Loading {
        tab: u64,
        loading: bool,
    },
    /// It asked for a new window (`target=_blank`, `window.open`).
    NewTab {
        url: String,
    },
    /// A job's script ran: what it returned, as JSON, or why it couldn't run.
    Answer {
        job: u64,
        result: Result<String, String>,
    },
}

/// A script to run in a tab's page for an agent's tool, and when.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub id: u64,
    pub tab: u64,
    pub script: String,
    /// Not before then: a click's effects settle first.
    pub not_before: Option<Instant>,
    /// Only once the tab has loaded the page it was last asked for, or this time has passed.
    pub load_by: Option<Instant>,
}

/// Puts the panel's pages on screen: the system's web views, one per tab, over the panel's page
/// area. Told the panel's state after each change; reports what pages did.
pub trait Pages {
    fn sync(&mut self, browser: &mut Browser, covered: bool) -> Vec<PageEvent>;
}

/// The browser panel.
pub struct Browser {
    /// It shows beside the chat (in place of the details).
    pub open: bool,
    pub tabs: Vec<Tab>,
    /// The tab shown, by index.
    pub active: usize,
    /// The address bar, while typed in; else it follows the tab.
    pub address: TextEdit,
    /// Where the page shows, `[x, y, w, h]` in window points, as last laid out.
    pub page: Option<[f32; 4]>,
    /// Its width beside the chat.
    pub pane: PaneState,
    /// Whether pages can show here: a host started (this is a Mac or a Windows PC).
    pub available: bool,
    /// What the person asked pages to do, for the host to carry out.
    pub commands: Vec<(u64, PageCommand)>,
    /// Scripts agents' tools need run, for the host to carry out.
    pub jobs: Vec<Job>,
    /// Agents' page tool calls under way.
    pub(crate) calls: Vec<super::agent_pages::AgentCall>,
    next: u64,
}

impl Default for Browser {
    fn default() -> Browser {
        Browser {
            open: false,
            tabs: Vec::new(),
            active: 0,
            address: TextEdit::default(),
            page: None,
            pane: PaneState::new(560.0).range(360.0, 1100.0),
            available: false,
            commands: Vec::new(),
            jobs: Vec::new(),
            calls: Vec::new(),
            next: 1,
        }
    }
}

impl Browser {
    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    fn tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    /// A new tab at `url`, shown.
    pub fn add(&mut self, url: &str) {
        let id = self.next_id();
        let tab =
            Tab { id, url: url.to_string(), title: String::new(), loading: !url.is_empty(), asked: 1, agent: None };
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        self.address = TextEdit::new(url);
        self.address.focused = url.is_empty();
    }

    /// A number no tab or job has had.
    pub fn next_id(&mut self) -> u64 {
        let id = self.next;
        self.next += 1;
        id
    }

    /// Show the tab with this id.
    pub fn show(&mut self, tab: u64) {
        if let Some(i) = self.tabs.iter().position(|t| t.id == tab) {
            self.active = i;
            self.address = TextEdit::new(&self.tabs[i].url);
        }
    }

    /// Take in what pages reported.
    pub fn apply(&mut self, events: Vec<PageEvent>) {
        for event in events {
            match event {
                PageEvent::Title { tab, title } => {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) {
                        t.title = title;
                    }
                }
                PageEvent::Went { tab, url } => {
                    let shown = self.tab().is_some_and(|t| t.id == tab);
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) {
                        t.url.clone_from(&url);
                    }
                    if shown && !self.address.focused {
                        self.address = TextEdit::new(url);
                    }
                }
                PageEvent::Loading { tab, loading } => {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) {
                        t.loading = loading;
                    }
                }
                PageEvent::NewTab { url } => self.add(&url),
                // Answers go to the agents' calls, before this.
                PageEvent::Answer { .. } => {}
            }
        }
    }
}

/// What the address bar's text means: an address as typed (`localhost:3000` gets `http://`,
/// `example.com` gets `https://`), else `None`.
pub fn address_of(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() || typed.contains(char::is_whitespace) {
        return None;
    }
    if typed.starts_with("http://") || typed.starts_with("https://") || typed.starts_with("file://") {
        return Some(typed.to_string());
    }
    let host = typed.split(['/', '?', '#']).next().unwrap_or(typed);
    let name = host.rsplit_once(':').map_or(
        host,
        |(name, port)| {
            if port.chars().all(|c| c.is_ascii_digit()) { name } else { host }
        },
    );
    let local = name == "localhost"
        || name.ends_with(".localhost")
        || name.ends_with(".local")
        || name.parse::<std::net::IpAddr>().is_ok()
        || name.starts_with('[');
    if local {
        Some(format!("http://{typed}"))
    } else if name.contains('.') {
        Some(format!("https://{typed}"))
    } else {
        None
    }
}

impl App {
    /// Open `url` in the panel, in a new tab, and show the panel.
    pub fn open_in_panel(&mut self, url: &str) {
        self.browser.add(url);
        self.browser.open = true;
    }

    /// Show the panel, with a new tab when it has none; or hide it.
    pub fn toggle_panel(&mut self) {
        // The thread has the panel's place: asking for the browser puts it back, and the thread
        // closes.
        if self.thread_shown() {
            self.close_thread();
            self.browser.open = false;
        }
        self.browser.open = !self.browser.open;
        if self.browser.open && self.browser.tabs.is_empty() {
            self.browser.add("");
        }
    }

    pub fn close_panel(&mut self) {
        self.browser.open = false;
    }

    pub fn new_tab(&mut self) {
        self.browser.add("");
    }

    pub fn select_tab(&mut self, index: usize) {
        if let Some(tab) = self.browser.tabs.get(index) {
            self.browser.active = index;
            self.browser.address = TextEdit::new(&tab.url);
        }
    }

    /// Close a tab; the panel closes with its last.
    pub fn close_tab(&mut self, index: usize) {
        if index >= self.browser.tabs.len() {
            return;
        }
        self.browser.tabs.remove(index);
        if self.browser.tabs.is_empty() {
            self.browser.active = 0;
            self.browser.open = false;
            return;
        }
        if self.browser.active > index || self.browser.active == self.browser.tabs.len() {
            self.browser.active -= 1;
        }
        let url = self.browser.tab().map(|t| t.url.clone()).unwrap_or_default();
        self.browser.address = TextEdit::new(url);
    }

    /// Go where the address bar says.
    pub fn go_to_address(&mut self) {
        let typed = self.browser.address.text.clone();
        let Some(url) = address_of(&typed) else {
            self.error = Some(trf("\u{201c}{address}\u{201d} isn't a web address.", &[("address", typed.trim())]));
            return;
        };
        if self.browser.tabs.is_empty() {
            self.browser.add("");
        }
        if let Some(tab) = self.browser.tab_mut() {
            tab.url.clone_from(&url);
            tab.title.clear();
            tab.loading = true;
            tab.asked += 1;
        }
        self.browser.address = TextEdit::new(url);
    }

    pub fn page_back(&mut self) {
        self.page_command(PageCommand::Back);
    }

    pub fn page_forward(&mut self) {
        self.page_command(PageCommand::Forward);
    }

    pub fn page_reload(&mut self) {
        self.page_command(PageCommand::Reload);
    }

    fn page_command(&mut self, command: PageCommand) {
        if let Some(tab) = self.browser.tab() {
            let id = tab.id;
            self.browser.commands.push((id, command));
        }
    }

    /// The shown page, in the person's own browser.
    pub fn open_page_outside(&mut self, tx: &mut Tx) {
        if let Some(url) = self.browser.tab().map(|t| t.url.clone()).filter(|u| !u.is_empty()) {
            self.open_outside(&url, tx);
        }
    }

    /// A page in the person's own browser, never the panel: one they're signed in to there,
    /// such as a pull request on GitHub.
    pub fn open_outside(&mut self, url: &str, tx: &mut Tx) {
        if let Err(e) = tx.open_url(url) {
            self.error = Some(trf("Could not open {name}: {error}", &[("name", url), ("error", &e.to_string())]));
        }
    }

    /// The panel's page area was laid out.
    pub fn place_page(&mut self, rect: [f32; 4]) {
        self.browser.page = Some(rect);
    }

    /// Whether something drawn over the window (a menu, the palette, a dialog) would sit under
    /// the page, which the system draws over everything Rtveli does: the page steps aside.
    pub fn page_covered(&self) -> bool {
        self.palette.is_some()
            || self.menu.is_some()
            || self.thread_menu_open()
            || self.shortcuts
            || self.help_menu
            || self.language_list_open()
            || self.whats_new
            || self.workspace_menu
            || self.details_menu
            || self.create_menu
            || self.model_menu
            || self.add_step_menu_open()
            || self.fields_menu_open()
    }

    /// Bring the pages in line with the panel, and take in what they did. `true` when that
    /// changed what the panel shows.
    pub(crate) fn sync_pages(&mut self) -> bool {
        let covered = self.page_covered() || self.pane_hides_browser();
        let events = match self.pages.take() {
            Some(mut pages) => {
                let events = pages.sync(&mut self.browser, covered);
                self.pages = Some(pages);
                events
            }
            // Nothing can run a page's script here (the window went, or never could).
            None => std::mem::take(&mut self.browser.jobs)
                .into_iter()
                .map(|job| PageEvent::Answer {
                    job: job.id,
                    result: Err("The browser panel can't show pages here.".into()),
                })
                .collect(),
        };
        let changed = !events.is_empty();
        let (answers, events): (Vec<_>, Vec<_>) =
            events.into_iter().partition(|e| matches!(e, PageEvent::Answer { .. }));
        self.browser.apply(events);
        for answer in answers {
            if let PageEvent::Answer { job, result } = answer {
                self.page_answered(job, result);
            }
        }
        changed
    }

    /// Panes that take the whole card leave no room for the panel.
    fn pane_hides_browser(&self) -> bool {
        !self.browser_fits()
    }

    /// Whether the panel shows: open, and the window wide enough for it beside the main pane.
    /// An open thread takes its place, and the pages stay alive under it: agents' page tools
    /// keep working, and the panel comes back as the thread closes.
    pub fn browser_fits(&self) -> bool {
        self.browser.open
            && !self.thread_shown()
            && !matches!(self.pane, super::Pane::Market | super::Pane::Board | super::Pane::Usage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_addresses_get_the_scheme_a_browser_would_give_them() {
        assert_eq!(address_of("localhost:5173").as_deref(), Some("http://localhost:5173"));
        assert_eq!(address_of("127.0.0.1:8080/app").as_deref(), Some("http://127.0.0.1:8080/app"));
        assert_eq!(address_of("my-mac.local").as_deref(), Some("http://my-mac.local"));
        assert_eq!(address_of("example.com/docs").as_deref(), Some("https://example.com/docs"));
        assert_eq!(address_of(" https://x.dev ").as_deref(), Some("https://x.dev"));
        assert_eq!(address_of("not an address"), None);
        assert_eq!(address_of("cargo"), None);
        assert_eq!(address_of(""), None);
    }

    #[test]
    fn a_tab_is_called_by_its_title_else_its_address() {
        let tab = |url: &str, title: &str| Tab {
            id: 1,
            url: url.into(),
            title: title.into(),
            loading: false,
            asked: 1,
            agent: None,
        };
        assert_eq!(tab("http://localhost:5173/", "").label(), "localhost:5173");
        assert_eq!(tab("http://localhost:5173/", "Harvest").label(), "Harvest");
        assert_eq!(tab("", "").label(), "New tab");
    }

    #[test]
    fn pages_report_where_they_went_and_what_they_are_called() {
        let mut browser = Browser::default();
        browser.add("http://localhost:3000");
        browser.add("https://example.com");
        let (first, second) = (browser.tabs[0].id, browser.tabs[1].id);
        browser.apply(vec![
            PageEvent::Title { tab: first, title: "Dashboard".into() },
            PageEvent::Went { tab: second, url: "https://example.com/docs".into() },
            PageEvent::Loading { tab: second, loading: false },
        ]);
        assert_eq!(browser.tabs[0].title, "Dashboard");
        assert_eq!(browser.tabs[1].url, "https://example.com/docs");
        assert_eq!(browser.address.text, "https://example.com/docs", "the shown tab's address follows it");
        assert!(!browser.tabs[1].loading);
        browser.apply(vec![PageEvent::NewTab { url: "https://example.com/help".into() }]);
        assert_eq!((browser.tabs.len(), browser.active), (3, 2), "a page's new window is a new tab, shown");
    }
}
