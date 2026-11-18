//! The browser panel's pages on screen: one system web view per tab (WebKit on macOS, WebView2
//! on Windows, through `wry`), a child of the window, put over the panel's page area. The system
//! draws it over everything Rtveli draws, so it hides while something sits over the panel.
//! Pages tell what they do (title, address, loading, new windows) through `events`, and wake the
//! window so `poll` takes it in. Agents' tools run scripts in their tab's page (`agent.js`, put in
//! every page before its own), whose results come back on `answers`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Instant;

use rune::{Waker, WindowHandle};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebView, WebViewBuilder};

use crate::app::browser::{Job, PageCommand};
use crate::app::{Browser, PageEvent, Pages};

/// What lets agents read and use a page: see the file.
const AGENT_SCRIPT: &str = include_str!("pages/agent.js");

pub struct WebPages {
    window: WindowHandle,
    wake: Waker,
    views: HashMap<u64, Shown>,
    events: Rc<RefCell<Vec<PageEvent>>>,
    /// Scripts' results, which the web view hands over from any thread.
    answers: (mpsc::Sender<PageEvent>, mpsc::Receiver<PageEvent>),
}

/// A tab's web view, and what it was last told.
struct Shown {
    view: WebView,
    /// The tab's `asked` it loaded.
    asked: u64,
    /// Between a page starting to load and finishing.
    loading: bool,
    visible: bool,
    bounds: Option<[f32; 4]>,
}

impl WebPages {
    pub fn new(window: WindowHandle, wake: Waker) -> WebPages {
        WebPages { window, wake, views: HashMap::new(), events: Rc::default(), answers: mpsc::channel() }
    }

    fn open(&self, tab: u64, url: &str) -> Result<WebView, String> {
        let push = |events: &Rc<RefCell<Vec<PageEvent>>>, wake: &Waker| {
            let (events, wake) = (events.clone(), wake.clone());
            move |event: PageEvent| {
                events.borrow_mut().push(event);
                wake();
            }
        };
        let on_title = push(&self.events, &self.wake);
        let on_load = push(&self.events, &self.wake);
        let on_new = push(&self.events, &self.wake);
        let builder = WebViewBuilder::new()
            .with_url(url)
            .with_visible(false)
            .with_devtools(true)
            .with_accept_first_mouse(true)
            .with_initialization_script(AGENT_SCRIPT)
            .with_document_title_changed_handler(move |title| on_title(PageEvent::Title { tab, title }))
            .with_on_page_load_handler(move |event, url| {
                let loading = matches!(event, PageLoadEvent::Started);
                on_load(PageEvent::Went { tab, url });
                on_load(PageEvent::Loading { tab, loading });
            })
            // A link that opens a window opens a tab instead.
            .with_new_window_req_handler(move |url, _| {
                on_new(PageEvent::NewTab { url });
                NewWindowResponse::Deny
            });
        self.window
            .with_raw_handle(|handle| builder.build_as_child(&handle).map_err(|e| e.to_string()))
            .and_then(|built| built)
    }

    /// Run a job's script in its tab's page, if it may run now. `false` when it waits.
    fn run(&self, job: &Job, now: Instant) -> bool {
        if job.not_before.is_some_and(|at| now < at) {
            return false;
        }
        let answer = |result| {
            let _ = self.answers.0.send(PageEvent::Answer { job: job.id, result });
            (self.wake)();
        };
        let Some(shown) = self.views.get(&job.tab) else {
            answer(Err("Its tab has no page open.".into()));
            return true;
        };
        if shown.loading && job.load_by.is_some_and(|by| now < by) {
            return false;
        }
        let (send, wake, id) = (self.answers.0.clone(), self.wake.clone(), job.id);
        let ran = shown.view.evaluate_script_with_callback(&job.script, move |result| {
            let _ = send.send(PageEvent::Answer { job: id, result: Ok(result) });
            wake();
        });
        if let Err(error) = ran {
            answer(Err(format!("The page couldn't run it: {error}")));
        }
        true
    }
}

impl Pages for WebPages {
    fn sync(&mut self, browser: &mut Browser, covered: bool) -> Vec<PageEvent> {
        let mut events = std::mem::take(&mut *self.events.borrow_mut());
        for event in &events {
            if let PageEvent::Loading { tab, loading } = event
                && let Some(shown) = self.views.get_mut(tab)
            {
                shown.loading = *loading;
            }
        }
        // Closed tabs take their pages along.
        self.views.retain(|id, _| browser.tabs.iter().any(|t| t.id == *id));
        for tab in &browser.tabs {
            if tab.url.is_empty() {
                continue;
            }
            match self.views.get_mut(&tab.id) {
                Some(shown) if shown.asked != tab.asked => {
                    if let Err(error) = shown.view.load_url(&tab.url) {
                        tracing::warn!(%error, "a page didn't load");
                    }
                    shown.asked = tab.asked;
                    shown.loading = true;
                }
                Some(_) => {}
                None => match self.open(tab.id, &tab.url) {
                    Ok(view) => {
                        let shown = Shown { view, asked: tab.asked, loading: true, visible: false, bounds: None };
                        self.views.insert(tab.id, shown);
                    }
                    Err(error) => tracing::warn!(%error, "the browser panel couldn't open a page"),
                },
            }
        }
        for (tab, command) in browser.commands.drain(..) {
            let Some(shown) = self.views.get(&tab) else { continue };
            let done = match command {
                PageCommand::Back => shown.view.go_back(),
                PageCommand::Forward => shown.view.evaluate_script("history.forward()"),
                PageCommand::Reload => shown.view.reload(),
            };
            if let Err(error) = done {
                tracing::warn!(%error, ?command, "a page didn't do what was asked");
            }
        }
        let now = Instant::now();
        let jobs = std::mem::take(&mut browser.jobs);
        browser.jobs = jobs.into_iter().filter(|job| !self.run(job, now)).collect();
        let active = browser.tab().map(|t| t.id);
        let place = browser.page.filter(|_| browser.open && !covered);
        for (id, shown) in &mut self.views {
            let rect = place.filter(|_| Some(*id) == active);
            if let Some(rect) = rect
                && shown.bounds != Some(rect)
            {
                let [x, y, w, h] = rect;
                let bounds = Rect {
                    position: LogicalPosition::new(f64::from(x), f64::from(y)).into(),
                    size: LogicalSize::new(f64::from(w.max(1.0)), f64::from(h.max(1.0))).into(),
                };
                if let Err(error) = shown.view.set_bounds(bounds) {
                    tracing::warn!(%error, "a page couldn't move");
                }
                shown.bounds = Some(rect);
            }
            if shown.visible != rect.is_some() {
                if let Err(error) = shown.view.set_visible(rect.is_some()) {
                    tracing::warn!(%error, "a page couldn't show or hide");
                }
                shown.visible = rect.is_some();
            }
        }
        events.extend(self.answers.1.try_iter());
        events
    }
}
