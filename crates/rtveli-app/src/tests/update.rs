//! Rtveli updating itself, in the window: Settings → About's check and restart, the confirm row
//! while agents work, a failed install, a copy that can't replace itself, the rail's dot and the
//! help menu, the daily look on the computer's clock, and its switch. A fake does the work;
//! nothing reaches the network or replaces an app.

use std::path::Path;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use rtveli_core::Core;
use rtveli_update::{Release, Staged};
use rune::{Runtime, Shell};

use super::{press, preview, pump, runtime, set, text_of, visible, words};
use crate::app::update::{EVERY, FIRST_CHECK, UpdateWork};
use crate::app::{App, Pane, Places, SettingsTab, UpdateState};
use crate::scenes;

const NOTES: &str = "## Faster\n\n- Chats open at once.\n";
/// A day in 2026, in seconds since 1970: the fake clock's start.
const START: i64 = 1_790_000_000;

/// Finds 0.2.0 (or nothing, or fails), and records what it was asked to do.
#[derive(Default)]
struct Fake {
    finds: Option<&'static str>,
    fails: Option<&'static str>,
    /// Installing refuses, as with a download changed since it came.
    install_fails: Option<&'static str>,
    /// Where it runs can't be replaced (a disk image, say).
    stuck: bool,
    /// Downloading waits for a word from the test, so its state can be seen.
    gate: Mutex<Option<mpsc::Receiver<()>>>,
    /// The same for installing.
    install_gate: Mutex<Option<mpsc::Receiver<()>>>,
    checks: AtomicUsize,
    downloads: AtomicUsize,
    installs: AtomicUsize,
}

impl Fake {
    fn finding(version: &'static str) -> Fake {
        Fake { finds: Some(version), ..Fake::default() }
    }

    fn count(n: &AtomicUsize) -> usize {
        n.load(Ordering::SeqCst)
    }
}

impl UpdateWork for Fake {
    fn replaceable(&self) -> bool {
        !self.stuck
    }

    fn check(&self, _current: &str) -> Result<Option<Release>, String> {
        self.checks.fetch_add(1, Ordering::SeqCst);
        if let Some(why) = self.fails {
            return Err(why.into());
        }
        Ok(self.finds.map(|version| Release {
            version: version.into(),
            date: None,
            notes: NOTES.into(),
            url: "https://example.com/Rtveli.tar.gz".into(),
            size: 1,
            sha256: String::new(),
            signature: String::new(),
        }))
    }

    fn download(&self, release: &Release, staging: &Path) -> Result<Staged, String> {
        self.downloads.fetch_add(1, Ordering::SeqCst);
        if let Some(gate) = self.gate.lock().unwrap().take() {
            let _ = gate.recv();
        }
        Ok(Staged { archive: staging.join("Rtveli.tar.gz"), release: release.clone() })
    }

    fn install(&self, staged: &Staged) -> Result<(), String> {
        self.installs.fetch_add(1, Ordering::SeqCst);
        if let Some(gate) = self.install_gate.lock().unwrap().take() {
            let _ = gate.recv();
        }
        assert_eq!(staged.release.version, "0.2.0");
        match self.install_fails {
            Some(why) => Err(why.into()),
            None => Ok(()),
        }
    }
}

fn with_fake(rt: &mut Runtime<App>, fake: &Arc<Fake>) {
    let work: Arc<dyn UpdateWork> = fake.clone();
    set(rt, |app| app.set_update_work(work));
}

fn about(rt: &mut Runtime<App>) {
    set(rt, |app| app.open_settings_tab(SettingsTab::About));
}

fn ready(rt: &mut Runtime<App>) {
    pump(rt, Duration::from_secs(5), |app| app.update_ready().is_some());
    rt.frame(1.0 / 60.0);
}

/// Until the app asks to start again, once the fake has installed.
fn relaunched(rt: &mut Runtime<App>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while rt.shell_request != Some(Shell::Relaunch) {
        assert!(std::time::Instant::now() < deadline, "no relaunch; state {:?}", rt.state.updates.state);
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn places_in(dir: &Path) -> Places {
    Places::new(dir.to_path_buf(), false)
}

fn app_in(dir: &Path) -> App {
    App::with(Box::new(Core::in_memory(Arc::new(|| {})).unwrap()), Some(places_in(dir)))
}

#[test]
fn check_for_updates_downloads_and_offers_the_new_version() {
    let (go, gate) = mpsc::channel();
    let fake = Arc::new(Fake { gate: Mutex::new(Some(gate)), ..Fake::finding("0.2.0") });
    let mut rt = preview(scenes::team);
    with_fake(&mut rt, &fake);
    about(&mut rt);
    assert_eq!(text_of(&rt, "update-status").as_deref(), Some("Rtveli looks for a new version once a day."));
    press(&mut rt, "update-check");
    pump(&mut rt, Duration::from_secs(5), |app| matches!(app.updates.state, UpdateState::Downloading { .. }));
    rt.frame(1.0 / 60.0);
    assert_eq!(text_of(&rt, "update-status").as_deref(), Some("Downloading Rtveli 0.2.0…"));
    assert!(!visible(&rt, "update-restart"), "nothing to restart into yet");
    go.send(()).unwrap();
    ready(&mut rt);
    assert_eq!(
        text_of(&rt, "update-status").as_deref(),
        Some("Rtveli 0.2.0 is ready. Restarting installs it and reopens the window.")
    );
    assert!(visible(&rt, "update-restart") && visible(&rt, "update-notes"));
    assert!(!visible(&rt, "update-check"), "one button: Restart to update");
    assert_eq!(Fake::count(&fake.installs), 0, "installing waits for the press");
}

#[test]
fn nothing_newer_says_up_to_date() {
    let fake = Arc::new(Fake::default());
    let mut rt = preview(scenes::team);
    with_fake(&mut rt, &fake);
    about(&mut rt);
    press(&mut rt, "update-check");
    pump(&mut rt, Duration::from_secs(5), |app| matches!(app.updates.state, UpdateState::UpToDate { .. }));
    rt.frame(1.0 / 60.0);
    assert_eq!(text_of(&rt, "update-status").as_deref(), Some("Up to date. Checked just now."));
}

#[test]
fn restart_to_update_installs_off_the_window_and_relaunches() {
    let (go, gate) = mpsc::channel();
    let fake = Arc::new(Fake { install_gate: Mutex::new(Some(gate)), ..Fake::finding("0.2.0") });
    let mut rt = preview(scenes::team);
    with_fake(&mut rt, &fake);
    about(&mut rt);
    press(&mut rt, "update-check");
    ready(&mut rt);
    press(&mut rt, "update-restart");
    // The install waits on its thread; the window goes on drawing meanwhile.
    pump(&mut rt, Duration::from_secs(5), |_| Fake::count(&fake.installs) == 1);
    rt.frame(1.0 / 60.0);
    assert_eq!(text_of(&rt, "update-status").as_deref(), Some("Installing Rtveli 0.2.0…"));
    assert_eq!(rt.shell_request, None);
    go.send(()).unwrap();
    relaunched(&mut rt);
    assert_eq!(Fake::count(&fake.downloads), 1);
}

#[test]
fn a_failed_install_shows_why_in_about_and_tries_the_same_download_again() {
    let fake = Arc::new(Fake {
        install_fails: Some("The download didn't match the release's checksum, so it wasn't installed."),
        ..Fake::finding("0.2.0")
    });
    let mut rt = preview(scenes::team);
    with_fake(&mut rt, &fake);
    set(&mut rt, App::check_for_updates);
    ready(&mut rt);
    // Pressed in the help menu, away from Settings: About opens to say why.
    press(&mut rt, "rail-help");
    press(&mut rt, "help-update");
    pump(&mut rt, Duration::from_secs(5), |app| app.updates.install_error.is_some());
    rt.frame(1.0 / 60.0);
    assert_eq!((rt.state.pane, rt.state.settings_tab), (Pane::Settings, SettingsTab::About));
    assert_eq!(
        text_of(&rt, "update-status").as_deref(),
        Some("The download didn't match the release's checksum, so it wasn't installed.")
    );
    assert_eq!(rt.shell_request, None, "nothing to restart into");
    assert_eq!(rt.state.update_ready(), Some("0.2.0"), "still ready, and still in the help menu");
    press(&mut rt, "update-restart");
    pump(&mut rt, Duration::from_secs(5), |app| {
        Fake::count(&fake.installs) == 2 && app.updates.install_error.is_some()
    });
    assert_eq!(Fake::count(&fake.downloads), 1, "not downloaded again");
}

#[test]
fn restarting_while_agents_work_asks_first() {
    let fake = Arc::new(Fake::finding("0.2.0"));
    let mut rt = preview(scenes::at_work);
    assert!(rt.state.agents_at_work());
    with_fake(&mut rt, &fake);
    set(&mut rt, App::check_for_updates);
    ready(&mut rt);
    // From the help menu, away from Settings: About opens to ask.
    press(&mut rt, "rail-help");
    press(&mut rt, "help-update");
    assert!(visible(&rt, "update-confirm"), "About asks first");
    assert!(!visible(&rt, "update-restart"), "its button waits behind the question");
    assert_eq!(Fake::count(&fake.installs), 0);
    press(&mut rt, "update-cancel");
    assert!(!visible(&rt, "update-confirm") && visible(&rt, "update-restart"));
    press(&mut rt, "update-restart");
    assert!(visible(&rt, "update-confirm"));
    press(&mut rt, "update-confirm-yes");
    relaunched(&mut rt);
    assert_eq!(Fake::count(&fake.installs), 1);
}

#[test]
fn a_failed_check_says_why_and_offers_to_try_again() {
    let fake = Arc::new(Fake { fails: Some("Couldn't download the update: no network"), ..Fake::default() });
    let mut rt = preview(scenes::team);
    with_fake(&mut rt, &fake);
    about(&mut rt);
    press(&mut rt, "update-check");
    pump(&mut rt, Duration::from_secs(5), |app| matches!(app.updates.state, UpdateState::Failed(_)));
    rt.frame(1.0 / 60.0);
    assert_eq!(text_of(&rt, "update-status").as_deref(), Some("Couldn't download the update: no network"));
    assert_eq!(words(&rt, "update-check").as_deref(), Some("Try again"));
    press(&mut rt, "update-check");
    pump(&mut rt, Duration::from_secs(5), |_| Fake::count(&fake.checks) == 2);
}

#[test]
fn a_build_from_source_says_it_doesnt_update_itself() {
    let mut rt = preview(scenes::team);
    about(&mut rt);
    assert_eq!(
        text_of(&rt, "update-status").as_deref(),
        Some("This copy was built from source; it doesn't update itself.")
    );
    assert!(!visible(&rt, "update-check") && !visible(&rt, "update-restart"));
    set(&mut rt, |app| app.open_settings_tab(SettingsTab::General));
    assert!(visible(&rt, "setting-notifications"));
    assert!(!visible(&rt, "setting-auto-update"), "nothing to switch on");
}

#[test]
fn a_copy_that_cant_replace_itself_asks_to_be_moved_and_downloads_nothing() {
    let fake = Arc::new(Fake { stuck: true, ..Fake::finding("0.2.0") });
    let mut rt = preview(scenes::team);
    let clock = Arc::new(AtomicI64::new(START));
    let read = clock.clone();
    set(&mut rt, |app| app.set_update_clock(Arc::new(move || read.load(Ordering::SeqCst))));
    with_fake(&mut rt, &fake);
    about(&mut rt);
    assert_eq!(
        text_of(&rt, "update-status").as_deref(),
        Some("Move Rtveli to your Applications folder, then open it from there, to keep it up to date.")
    );
    assert!(!visible(&rt, "update-check") && !visible(&rt, "update-restart"));
    clock.store(START + EVERY, Ordering::SeqCst);
    assert!(!tick(&mut rt), "no daily look either");
    set(&mut rt, App::check_for_updates);
    assert_eq!((Fake::count(&fake.checks), Fake::count(&fake.downloads)), (0, 0));
    assert!(!visible(&rt, "rail-help-update"));
    set(&mut rt, |app| app.open_settings_tab(SettingsTab::General));
    assert!(!visible(&rt, "setting-auto-update"));
}

#[test]
fn the_rail_dot_shows_a_ready_version_until_the_help_menu_opens() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(Fake::finding("0.2.0"));
    let mut rt = runtime(app_in(dir.path()));
    with_fake(&mut rt, &fake);
    assert!(!visible(&rt, "rail-help-update"));
    set(&mut rt, App::check_for_updates);
    ready(&mut rt);
    assert!(visible(&rt, "rail-help-update"), "a dot on ?");
    press(&mut rt, "rail-help");
    assert!(visible(&rt, "help-update"), "the menu offers to restart");
    assert!(!visible(&rt, "rail-help-update"), "seen");
    press(&mut rt, "rail-help");
    assert!(!visible(&rt, "rail-help-update"));
    assert_eq!(places_in(dir.path()).prefs().update_seen.as_deref(), Some("0.2.0"), "kept");
    // Next time, the same version shows no dot; a newer one does.
    let mut again = runtime(app_in(dir.path()));
    set(&mut again, |app| app.force_update_state(UpdateState::Ready { version: "0.2.0".into(), notes: String::new() }));
    assert!(!visible(&again, "rail-help-update"));
    set(&mut again, |app| app.force_update_state(UpdateState::Ready { version: "0.3.0".into(), notes: String::new() }));
    assert!(visible(&again, "rail-help-update"));
}

#[test]
fn opening_about_counts_as_seeing_the_new_version() {
    let dir = tempfile::tempdir().unwrap();
    let mut rt = runtime(app_in(dir.path()));
    set(&mut rt, |app| app.force_update_state(UpdateState::Ready { version: "0.2.0".into(), notes: String::new() }));
    assert!(visible(&rt, "rail-help-update"));
    about(&mut rt);
    assert!(!visible(&rt, "rail-help-update"));
    assert_eq!(places_in(dir.path()).prefs().update_seen.as_deref(), Some("0.2.0"));
}

#[test]
fn the_automatic_check_switch_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(Fake::default());
    let mut rt = runtime(app_in(dir.path()));
    with_fake(&mut rt, &fake);
    press(&mut rt, "rail-settings");
    assert!(visible(&rt, "setting-auto-update"));
    press(&mut rt, "auto-update");
    assert!(!rt.state.prefs.check_updates);
    assert!(!places_in(dir.path()).prefs().check_updates, "kept");
    about(&mut rt);
    assert_eq!(text_of(&rt, "update-status").as_deref(), Some("Automatic checks are off."));
    set(&mut rt, |app| app.open_settings_tab(SettingsTab::General));
    press(&mut rt, "auto-update");
    assert!(places_in(dir.path()).prefs().check_updates);
}

/// The poll's question, asked now: whether a look started.
fn tick(rt: &mut Runtime<App>) -> bool {
    let mut started = false;
    rt.update(|app, _| started = app.updates_soon().0);
    rt.frame(1.0 / 60.0);
    started
}

/// An app on a fake clock reading `clock`, with `fake` doing the work.
fn on_clock(app: App, fake: &Arc<Fake>, clock: &Arc<AtomicI64>) -> Runtime<App> {
    let mut rt = runtime(app);
    let read = clock.clone();
    set(&mut rt, |app| app.set_update_clock(Arc::new(move || read.load(Ordering::SeqCst))));
    with_fake(&mut rt, fake);
    rt
}

fn looked(app: &App) -> bool {
    matches!(app.updates.state, UpdateState::UpToDate { .. })
}

#[test]
fn the_daily_check_counts_the_computers_clock_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(Fake::default());
    let clock = Arc::new(AtomicI64::new(START));
    let at = |t: i64| clock.store(t, Ordering::SeqCst);
    let mut rt = on_clock(app_in(dir.path()), &fake, &clock);
    assert!(!tick(&mut rt), "not as the window opens");
    at(START + FIRST_CHECK - 1);
    assert!(!tick(&mut rt), "not in the first minute");
    at(START + FIRST_CHECK);
    assert!(tick(&mut rt), "a minute after opening");
    pump(&mut rt, Duration::from_secs(5), looked);
    let checked = places_in(dir.path()).prefs().update_checked_at;
    assert_eq!(checked, Some(START + FIRST_CHECK), "kept");
    // Half a day of sleep later: Rune's clock didn't count it, the computer's does.
    at(START + FIRST_CHECK + EVERY / 2);
    assert!(!tick(&mut rt));
    at(START + FIRST_CHECK + EVERY);
    assert!(tick(&mut rt), "a day after the last look");
    pump(&mut rt, Duration::from_secs(5), |app| Fake::count(&fake.checks) == 2 && looked(app));
    drop(rt);

    // Opened again an hour later: the last look was less than a day ago.
    let last = START + FIRST_CHECK + EVERY;
    at(last + 3600);
    let mut again = on_clock(app_in(dir.path()), &fake, &clock);
    at(last + 3600 + FIRST_CHECK + 1);
    assert!(!tick(&mut again), "not again within the day");
    at(last + EVERY);
    assert!(tick(&mut again));
    pump(&mut again, Duration::from_secs(5), |app| Fake::count(&fake.checks) == 3 && looked(app));
}

#[test]
fn opened_more_than_a_day_after_the_last_look_it_looks_a_minute_in() {
    let dir = tempfile::tempdir().unwrap();
    let mut prefs = places_in(dir.path()).prefs();
    prefs.update_checked_at = Some(START - 3 * EVERY);
    places_in(dir.path()).save_prefs(&prefs);
    let fake = Arc::new(Fake::default());
    let clock = Arc::new(AtomicI64::new(START));
    let mut rt = on_clock(app_in(dir.path()), &fake, &clock);
    assert!(!tick(&mut rt), "starting stays quick");
    clock.store(START + FIRST_CHECK, Ordering::SeqCst);
    assert!(tick(&mut rt));
}

#[test]
fn the_daily_check_never_runs_when_off() {
    let fake = Arc::new(Fake::default());
    let clock = Arc::new(AtomicI64::new(START));
    let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
    app.prefs.check_updates = false;
    let mut rt = on_clock(app, &fake, &clock);
    clock.store(START + FIRST_CHECK + 1, Ordering::SeqCst);
    assert!(!tick(&mut rt));
    clock.store(START + 3 * EVERY, Ordering::SeqCst);
    assert!(!tick(&mut rt));
    assert_eq!(Fake::count(&fake.checks), 0);
    assert_eq!(rt.state.updates.state, UpdateState::Idle);
}

#[test]
fn the_palette_checks_and_restarts() {
    let fake = Arc::new(Fake::finding("0.2.0"));
    let mut rt = preview(scenes::team);
    with_fake(&mut rt, &fake);
    let go = |rt: &mut Runtime<App>, title: &str| {
        rt.state.toggle_palette();
        let items = rt.state.palette_items();
        let Some(i) = items.iter().position(|item| item.title == title) else { panic!("no {title}: {items:?}") };
        rt.update(|app, tx| app.palette_go(Some(i), tx));
        rt.frame(1.0 / 60.0);
    };
    go(&mut rt, "Check for updates");
    assert_eq!(rt.state.settings_tab, SettingsTab::About);
    ready(&mut rt);
    go(&mut rt, "Restart to update");
    relaunched(&mut rt);
}
