//! Rtveli updating itself (a Mac app from a release, not a build from source): it looks for a new
//! version a minute after it starts, unless it looked less than a day ago, and then once a day,
//! while Settings allows, or whenever asked; a new version downloads by itself, and installs only
//! when Restart to update is pressed. Looking, downloading and installing take a while, so they
//! run on a thread of their own and report through `poll`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rtveli_core::Place;
use rtveli_core::model::Timestamp;
use rtveli_update::{Release, Staged};

use super::{App, Pane, SettingsTab};

/// How long after the window opens the first look waits, in seconds, so starting stays quick.
pub const FIRST_CHECK: i64 = 60;
/// Between looks, in seconds of the computer's clock, which counts while the Mac sleeps.
pub const EVERY: i64 = 24 * 60 * 60;
/// The longest the window waits before looking at the clock again: Rune's timers don't count
/// sleep, so a Mac that slept past a due look catches up within this of waking.
const NAP: Duration = Duration::from_secs(15 * 60);

/// The computer's clock, in seconds since 1970; tests give their own.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// What updating does on the computer: the real one asks GitHub and replaces this app's bundle;
/// tests give their own.
pub trait UpdateWork: Send + Sync {
    /// Whether this copy can replace itself where it is.
    fn replaceable(&self) -> bool;
    /// The newest release, when it's newer than `current`.
    fn check(&self, current: &str) -> Result<Option<Release>, String>;
    /// Download `release`, checked, and keep it under `staging`.
    fn download(&self, release: &Release, staging: &Path) -> Result<Staged, String>;
    /// Check the kept download again and put it in this app's place.
    fn install(&self, staged: &Staged) -> Result<(), String>;
}

/// This app's own bundle, from GitHub Releases.
struct ThisBundle {
    bundle: PathBuf,
}

impl UpdateWork for ThisBundle {
    fn replaceable(&self) -> bool {
        rtveli_update::replaceable(&self.bundle)
    }

    fn check(&self, current: &str) -> Result<Option<Release>, String> {
        rtveli_update::check(&rtveli_update::get, current).map_err(|e| e.to_string())
    }

    fn download(&self, release: &Release, staging: &Path) -> Result<Staged, String> {
        rtveli_update::download(&rtveli_update::get, release, staging).map_err(|e| e.to_string())
    }

    fn install(&self, staged: &Staged) -> Result<(), String> {
        rtveli_update::install(staged, &self.bundle).map_err(|e| e.to_string())
    }
}

/// Where updating stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    /// Nothing looked yet.
    Idle,
    Checking,
    /// No newer version, as of `at`.
    UpToDate {
        at: Timestamp,
    },
    Downloading {
        version: String,
    },
    /// Downloaded and checked: Restart to update installs it.
    Ready {
        version: String,
        notes: String,
    },
    /// Checking the download again and putting it in place; the app restarts once it's done.
    Installing {
        version: String,
    },
    /// Why the last look or download failed, in the person's words.
    Failed(String),
    /// Run from where it can't replace itself (a disk image, a folder it can't write to, or
    /// where macOS keeps an app it hasn't moved apart): it asks to be moved to Applications.
    Stuck,
    /// A build from source, or a window with nothing to update (previews, tests): it doesn't
    /// update itself.
    #[default]
    NotHere,
}

/// What the thread reports.
enum News {
    /// Under way: checking, then downloading.
    Step(UpdateState),
    /// A look ended: up to date, ready (with its download), failed, or stuck.
    Looked(UpdateState, Option<Staged>),
    Installed,
    NotInstalled(String),
}

/// Updating's side of the window.
pub struct Updates {
    pub state: UpdateState,
    /// The downloaded version, for Restart to update.
    staged: Option<Staged>,
    /// Why the last Restart to update didn't install; the download stays, to try again.
    pub install_error: Option<String>,
    /// Restart to update was pressed while agents work here: the confirm row shows.
    pub confirm: bool,
    work: Option<Arc<dyn UpdateWork>>,
    /// A look, download or install is under way.
    running: bool,
    /// When this window first looked at the clock: the first look waits a minute from then.
    launched: Option<i64>,
    clock: Clock,
    /// The new version is in place: the app quits and starts again.
    relaunch: bool,
    tx: mpsc::Sender<News>,
    rx: mpsc::Receiver<News>,
}

impl Default for Updates {
    fn default() -> Updates {
        let (tx, rx) = mpsc::channel();
        Updates {
            state: UpdateState::NotHere,
            staged: None,
            install_error: None,
            confirm: false,
            work: None,
            running: false,
            launched: None,
            clock: Arc::new(now),
            relaunch: false,
            tx,
            rx,
        }
    }
}

impl App {
    /// On start: when this is a Mac app's bundle, clear what an earlier update left and get
    /// ready to look; otherwise there's nothing to update.
    pub fn start_updates(&mut self) {
        let Some(bundle) = rtveli_update::this_bundle() else { return };
        if self.places.is_none() {
            return;
        }
        rtveli_update::tidy(&bundle, &self.update_staging());
        self.set_update_work(Arc::new(ThisBundle { bundle }));
    }

    /// Update with this instead (tests, previews).
    pub fn set_update_work(&mut self, work: Arc<dyn UpdateWork>) {
        self.updates.state = if work.replaceable() { UpdateState::Idle } else { UpdateState::Stuck };
        self.updates.work = Some(work);
    }

    /// Read the time from this instead of the computer's clock.
    #[cfg(test)]
    pub fn set_update_clock(&mut self, clock: Clock) {
        self.updates.clock = clock;
    }

    /// Where a download is kept: in the data folder, removed whole on the next start.
    fn update_staging(&self) -> PathBuf {
        match &self.places {
            Some(places) => places.data().join("updates"),
            None => std::env::temp_dir().join("rtveli-updates"),
        }
    }

    /// Whether this copy looks for updates at all: a release, where it can replace itself.
    pub fn updates_offered(&self) -> bool {
        !matches!(self.updates.state, UpdateState::NotHere | UpdateState::Stuck)
    }

    /// Look for a new version now, and download it if there is one. Nothing starts while a look,
    /// download or install runs, or once a version is ready.
    pub fn check_for_updates(&mut self) {
        let Some(work) = self.updates.work.clone() else { return };
        let settled = matches!(
            self.updates.state,
            UpdateState::Ready { .. } | UpdateState::Installing { .. } | UpdateState::Stuck
        );
        if self.updates.running || settled {
            return;
        }
        self.updates.running = true;
        self.updates.state = UpdateState::Checking;
        let staging = self.update_staging();
        let say = self.update_news();
        std::thread::spawn(move || {
            let release = match work.check(env!("CARGO_PKG_VERSION")) {
                Ok(Some(release)) => release,
                Ok(None) => return say(News::Looked(UpdateState::UpToDate { at: Timestamp::now() }, None)),
                Err(why) => return say(News::Looked(UpdateState::Failed(why), None)),
            };
            // Nothing is downloaded that couldn't be put in place.
            if !work.replaceable() {
                return say(News::Looked(UpdateState::Stuck, None));
            }
            say(News::Step(UpdateState::Downloading { version: release.version.clone() }));
            match work.download(&release, &staging) {
                Ok(staged) => {
                    tracing::info!(version = %release.version, "an update is ready");
                    let ready = UpdateState::Ready { version: release.version.clone(), notes: release.notes.clone() };
                    say(News::Looked(ready, Some(staged)));
                }
                Err(why) => say(News::Looked(UpdateState::Failed(why), None)),
            }
        });
    }

    /// Sends news from the thread, and wakes the window to take it in.
    fn update_news(&self) -> impl Fn(News) + Send + 'static {
        let (tx, wake) = (self.updates.tx.clone(), self.wake.clone());
        move |news| {
            let _ = tx.send(news);
            wake();
        }
    }

    /// From the palette: show About, and look.
    pub fn check_for_updates_in_about(&mut self) {
        self.open_settings_tab(SettingsTab::About);
        self.check_for_updates();
    }

    /// Take in what the look, download or install reported. Called from `poll`.
    pub(super) fn take_update_news(&mut self) -> bool {
        let mut changed = false;
        while let Ok(news) = self.updates.rx.try_recv() {
            changed = true;
            match news {
                News::Step(state) => self.updates.state = state,
                News::Looked(state, staged) => {
                    self.updates.running = false;
                    self.updates.staged = staged;
                    self.updates.state = state;
                    // A day from now, whatever it found; kept, so a restart doesn't look again.
                    self.prefs.update_checked_at = Some((self.updates.clock)());
                    self.save_prefs();
                }
                News::Installed => {
                    self.updates.running = false;
                    self.updates.relaunch = true;
                }
                News::NotInstalled(why) => {
                    tracing::warn!(%why, "the update wasn't installed");
                    self.updates.running = false;
                    self.updates.install_error = Some(why);
                    if let Some(staged) = &self.updates.staged {
                        let release = &staged.release;
                        self.updates.state =
                            UpdateState::Ready { version: release.version.clone(), notes: release.notes.clone() };
                    }
                    // Wherever Restart was pressed (the help menu, the palette), About says why.
                    if !(self.pane == Pane::Settings && self.settings_tab == SettingsTab::About) {
                        self.open_settings_tab(SettingsTab::About);
                    }
                }
            }
        }
        // Shown already when it's ready while About is open.
        if changed && self.pane == Pane::Settings && self.settings_tab == SettingsTab::About {
            self.see_update();
        }
        // The confirm row goes once the agents are done.
        if self.updates.confirm && !self.agents_at_work() {
            self.updates.confirm = false;
            changed = true;
        }
        changed
    }

    /// Called each frame: look when one is due (a minute after the window opens, and a day after
    /// the last look, by the computer's clock), while Settings allows. Whether a look started, and
    /// how long the window may wait before asking again.
    pub fn updates_soon(&mut self) -> (bool, Option<Duration>) {
        if self.updates.work.is_none() {
            return (false, None);
        }
        let now = (self.updates.clock)();
        let launched = *self.updates.launched.get_or_insert(now);
        let waits =
            matches!(self.updates.state, UpdateState::Idle | UpdateState::UpToDate { .. } | UpdateState::Failed(_));
        if !self.prefs.check_updates || self.updates.running || !waits {
            return (false, None);
        }
        let after_last = self.prefs.update_checked_at.map_or(i64::MIN, |at| at.saturating_add(EVERY));
        let due = (launched + FIRST_CHECK).max(after_last);
        if now >= due {
            self.check_for_updates();
            return (true, None);
        }
        let wait = Duration::from_secs(u64::try_from(due - now).unwrap_or(0));
        (false, Some(wait.min(NAP)))
    }

    /// Turn the daily look on or off.
    pub fn set_check_updates(&mut self, on: bool) {
        self.prefs.check_updates = on;
        self.save_prefs();
    }

    /// The version that's ready, if one is.
    pub fn update_ready(&self) -> Option<&str> {
        match &self.updates.state {
            UpdateState::Ready { version, .. } => Some(version),
            _ => None,
        }
    }

    /// A version is ready and the person hasn't been told yet: the rail's ? shows a dot.
    pub fn update_unseen(&self) -> bool {
        self.update_ready().is_some_and(|v| self.prefs.update_seen.as_deref() != Some(v))
    }

    /// The person has seen that a version is ready (in the help menu, or About).
    pub(super) fn see_update(&mut self) {
        if let Some(version) = self.update_ready().map(str::to_string)
            && self.prefs.update_seen.as_deref() != Some(&version)
        {
            self.prefs.update_seen = Some(version);
            self.save_prefs();
        }
    }

    /// Agents work on this computer, so restarting would stop them. A server's agents go on
    /// without this window.
    pub fn agents_at_work(&self) -> bool {
        matches!(self.core.place(), Place::Here) && self.core.any_busy()
    }

    /// Install the ready version and restart into it. While agents work, About asks first.
    pub fn restart_to_update(&mut self) {
        self.help_menu = false;
        if self.update_ready().is_none() {
            return;
        }
        if self.agents_at_work() {
            self.updates.confirm = true;
            self.open_settings_tab(SettingsTab::About);
            return;
        }
        self.install_update();
    }

    pub fn cancel_restart_to_update(&mut self) {
        self.updates.confirm = false;
    }

    /// Stop the agents, then install and restart.
    pub fn stop_and_restart_to_update(&mut self) {
        self.updates.confirm = false;
        self.stop_all();
        self.install_update();
    }

    /// Check the download again and put it in place, on the thread: the window stays live.
    fn install_update(&mut self) {
        let (Some(work), Some(staged)) = (self.updates.work.clone(), self.updates.staged.clone()) else { return };
        if self.updates.running {
            return;
        }
        self.updates.running = true;
        self.updates.install_error = None;
        self.updates.state = UpdateState::Installing { version: staged.release.version.clone() };
        let say = self.update_news();
        std::thread::spawn(move || match work.install(&staged) {
            Ok(()) => say(News::Installed),
            Err(why) => say(News::NotInstalled(why)),
        });
    }

    /// Whether the app should quit and start again now, the new version being in place. Asked
    /// once a frame.
    pub fn take_relaunch(&mut self) -> bool {
        std::mem::take(&mut self.updates.relaunch)
    }

    /// Show this state as though it came (previews).
    pub fn force_update_state(&mut self, state: UpdateState) {
        let shown = match &state {
            UpdateState::Ready { version, notes } => Some((version, notes.as_str())),
            UpdateState::Installing { version } => Some((version, "")),
            _ => None,
        };
        if let Some((version, notes)) = shown {
            let release = Release {
                version: version.clone(),
                date: None,
                notes: notes.to_string(),
                url: String::new(),
                size: 0,
                sha256: String::new(),
                signature: String::new(),
            };
            self.updates.staged = Some(Staged { archive: PathBuf::new(), release });
        }
        self.updates.state = state;
    }

    /// Show Restart to update as having failed with `why` (previews).
    pub fn force_install_error(&mut self, why: &str) {
        self.updates.install_error = Some(why.to_string());
    }
}
