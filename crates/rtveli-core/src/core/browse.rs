//! Browse, the person's own browser for agents: whether it's set up where agents run, and setting
//! it up with one press ([`Command::SetUpBrowse`](crate::Command::SetUpBrowse)): download it if it's
//! missing, let it open the person's browser at its extension, then wait for the extension to
//! connect. Each step takes seconds or minutes, so it runs on a thread of its own and reports
//! through `poll`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use rtveli_agents::browse::BrowseStatus;
use rtveli_agents::checkup::Here;
use rtveli_model::{BrowseState, BrowseStep};

use super::Core;
use crate::command::{CoreError, Outcome};

/// How many times setup looks for the extension before it leaves the person to finish: with
/// [`BrowseWork::pause`] between, three minutes.
const LOOKS: usize = 90;

/// What setting Browse up does on the computer: the real one downloads and runs it; tests give
/// their own.
pub trait BrowseWork: Send + Sync {
    /// Where its program is, if it's installed.
    fn locate(&self) -> Option<PathBuf>;
    /// Download it, checked, and put it in place: where its program is now.
    fn install(&self) -> Result<PathBuf, String>;
    /// Let it start and open the person's browser at its extension.
    fn finish(&self, program: &Path) -> Result<(), String>;
    /// Where it stands.
    fn status(&self, program: &Path) -> BrowseStatus;
    /// Between looks while waiting for the extension.
    fn pause(&self) {
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// This computer.
struct OnThisComputer;

impl BrowseWork for OnThisComputer {
    fn locate(&self) -> Option<PathBuf> {
        rtveli_agents::browse::locate(&Here)
    }

    fn install(&self) -> Result<PathBuf, String> {
        let dir =
            rtveli_agents::browse::install_dir(&Here).ok_or("This computer has no home folder to put Browse in.")?;
        let installed =
            rtveli_agents::browse::install(&rtveli_agents::browse::download, &dir).map_err(|e| e.to_string())?;
        tracing::info!(version = installed.version, program = %installed.program.display(), "Browse installed");
        Ok(installed.program)
    }

    fn finish(&self, program: &Path) -> Result<(), String> {
        rtveli_agents::browse::finish_setup(&Here, program).map_err(|e| e.to_string())
    }

    fn status(&self, program: &Path) -> BrowseStatus {
        rtveli_agents::browse::status(&Here, program)
    }
}

/// Browse's side of the core.
pub(super) struct Browse {
    /// Where it stands, once someone looked.
    pub(super) state: Option<BrowseState>,
    /// A check or setup is under way.
    running: bool,
    /// Setup was asked for while a check ran: it starts when the check ends.
    set_up_next: bool,
    work: Arc<dyn BrowseWork>,
    /// States as they come, and whether the work is over.
    tx: mpsc::Sender<(BrowseState, bool)>,
    rx: mpsc::Receiver<(BrowseState, bool)>,
}

impl Default for Browse {
    fn default() -> Browse {
        let (tx, rx) = mpsc::channel();
        Browse { state: None, running: false, set_up_next: false, work: Arc::new(OnThisComputer), tx, rx }
    }
}

fn ready(status: BrowseStatus) -> BrowseState {
    BrowseState::Ready { version: status.version, connected: status.connected, step: status.step }
}

impl Core {
    /// Set Browse up with this instead of on this computer (tests).
    pub fn set_browse_work(&mut self, work: Arc<dyn BrowseWork>) {
        self.browse.work = work;
    }

    /// Where Browse stands where agents run, once someone looked.
    pub fn browse_state(&self) -> Option<&BrowseState> {
        self.browse.state.as_ref()
    }

    /// A look at Browse, or its setup, is under way.
    pub fn browse_running(&self) -> bool {
        self.browse.running
    }

    /// Where Browse is installed, looked up now so installing it needs no restart.
    pub(super) fn browse_program(&mut self) -> Option<PathBuf> {
        let program = self.browse.work.locate();
        if program.is_none() && !self.browse.running {
            self.browse.state = Some(BrowseState::Missing);
        }
        program
    }

    /// Look at where Browse stands; the answer shows in `browse_state` when it comes.
    pub(super) fn check_browser(&mut self) -> Result<Outcome, CoreError> {
        self.run_browse(|work, say| {
            let state = match work.locate() {
                Some(program) => ready(work.status(&program)),
                None => BrowseState::Missing,
            };
            say(state, true);
        })
    }

    /// Set Browse up: download it if it's missing, open the person's browser at its extension,
    /// and wait for the extension to connect. Nothing new starts while it runs.
    pub(super) fn set_up_browse(&mut self) -> Result<Outcome, CoreError> {
        if self.browse.running {
            // A check that's under way ends soon; a setup that is needs nothing more.
            if !self.browse.state.as_ref().is_some_and(BrowseState::is_busy) {
                self.browse.set_up_next = true;
            }
            return Ok(Outcome::Done);
        }
        // Its first step shows at once, for the press to answer.
        let step = if self.browse.work.locate().is_some() { BrowseStep::Opening } else { BrowseStep::Downloading };
        self.browse.state = Some(BrowseState::Busy { step });
        self.run_browse(|work, say| {
            let program = match work.locate() {
                Some(program) => program,
                None => {
                    say(BrowseState::Busy { step: BrowseStep::Downloading }, false);
                    match work.install() {
                        Ok(program) => program,
                        Err(why) => return say(BrowseState::Failed { why }, true),
                    }
                }
            };
            say(BrowseState::Busy { step: BrowseStep::Opening }, false);
            if let Err(why) = work.finish(&program) {
                return say(BrowseState::Failed { why }, true);
            }
            say(BrowseState::Busy { step: BrowseStep::Waiting }, false);
            let mut status = work.status(&program);
            let mut paired = false;
            for _ in 1..LOOKS {
                if status.connected {
                    break;
                }
                // The extension was just added: Browse opens its setup page with the code.
                if status.unpaired && !paired {
                    paired = true;
                    if let Err(why) = work.finish(&program) {
                        return say(BrowseState::Failed { why }, true);
                    }
                }
                work.pause();
                status = work.status(&program);
            }
            say(ready(status), true);
        })
    }

    /// Run `job` on a thread of its own, unless Browse work is already under way.
    fn run_browse(
        &mut self,
        job: impl FnOnce(&dyn BrowseWork, &dyn Fn(BrowseState, bool)) + Send + 'static,
    ) -> Result<Outcome, CoreError> {
        if self.browse.running {
            return Ok(Outcome::Done);
        }
        self.browse.running = true;
        let (work, tx, wake) = (self.browse.work.clone(), self.browse.tx.clone(), self.waker());
        let started = std::thread::Builder::new().name("browse-setup".into()).spawn(move || {
            let say = |state: BrowseState, done: bool| {
                let _ = tx.send((state, done));
                wake();
            };
            job(work.as_ref(), &say);
        });
        if let Err(e) = started {
            self.browse.running = false;
            return Err(CoreError::Io(format!("Could not look at Browse: {e}")));
        }
        Ok(Outcome::Done)
    }

    /// Take in how Browse work went. `true` when something came.
    pub(super) fn poll_browse(&mut self) -> bool {
        let mut changed = false;
        while let Ok((state, done)) = self.browse.rx.try_recv() {
            self.browse.state = Some(state);
            if done {
                self.browse.running = false;
            }
            changed = true;
        }
        if !self.browse.running
            && std::mem::take(&mut self.browse.set_up_next)
            && let Err(error) = self.set_up_browse()
        {
            tracing::warn!(%error, "Browse's setup didn't start");
        }
        changed
    }
}
