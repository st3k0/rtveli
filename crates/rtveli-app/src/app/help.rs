//! Help, from the rail: the keyboard shortcuts, the documentation, reporting a problem, and
//! what's new in this version.

use rune::Tx;

use super::App;

/// Where Rtveli's documentation lives. The repository is private for now, so this works for
/// people with access to it; change it here once Rtveli has a public home.
pub const DOCS: &str = "https://github.com/st3k0/rtveli#readme";

/// Where problems are reported: a new issue, with the version filled in (see [`issue_url`]).
pub const ISSUES: &str = "https://github.com/st3k0/rtveli/issues/new";

/// What changed lately, newest first, as Markdown. The web client shows the same file.
pub const WHATS_NEW: &str = include_str!("../../../../assets/whats-new.md");

/// A new issue's address, its body saying which Rtveli and which system it's about.
pub fn issue_url() -> String {
    let body = format!("Rtveli {} on {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS);
    format!("{ISSUES}?body={}", body.replace(' ', "%20"))
}

impl App {
    pub fn toggle_help_menu(&mut self) {
        self.help_menu = !self.help_menu;
        self.create_menu = false;
        self.workspace_menu = false;
        // The menu offers the ready version first: opening it tells the person.
        if self.help_menu {
            self.see_update();
        }
    }

    pub fn close_help_menu(&mut self) {
        self.help_menu = false;
    }

    pub fn open_whats_new(&mut self) {
        self.help_menu = false;
        self.whats_new = true;
    }

    pub fn close_whats_new(&mut self) {
        self.whats_new = false;
    }

    /// The shortcut sheet, from the help menu.
    pub fn show_shortcuts(&mut self) {
        self.help_menu = false;
        self.shortcuts = true;
    }

    pub fn open_docs(&mut self, tx: &mut Tx) {
        self.help_menu = false;
        self.open_web(DOCS, tx);
    }

    pub fn report_problem(&mut self, tx: &mut Tx) {
        self.help_menu = false;
        self.open_web(&issue_url(), tx);
    }

    /// A page in the browser, saying so if it can't be opened.
    fn open_web(&mut self, url: &str, tx: &mut Tx) {
        if let Err(e) = tx.open_url(url) {
            tracing::warn!(%e, url, "the page wasn't opened");
            self.error = Some(rtveli_i18n::trf("Couldn't open {url}.", &[("url", url)]));
        }
    }
}
