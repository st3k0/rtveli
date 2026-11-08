//! Checking a provider's program: is it installed, and signed in? The check runs commands that
//! can take seconds (some ask over the network), so it runs on a thread of its own and its
//! answer comes back through `poll`.

use std::sync::Arc;
use std::sync::mpsc;

use rtveli_model::{ProviderCheck, ProviderKind};

use super::Core;
use crate::command::{CoreError, Outcome};

/// What checks a provider: the real one runs its program; tests give their own.
pub type Checker = Arc<dyn Fn(ProviderKind) -> Option<ProviderCheck> + Send + Sync>;

/// Checks under way and done.
pub(super) struct Checks {
    pub(super) done: std::collections::HashMap<ProviderKind, ProviderCheck>,
    pub(super) running: std::collections::HashSet<ProviderKind>,
    checker: Checker,
    tx: mpsc::Sender<(ProviderKind, Option<ProviderCheck>)>,
    rx: mpsc::Receiver<(ProviderKind, Option<ProviderCheck>)>,
}

impl Default for Checks {
    fn default() -> Checks {
        let (tx, rx) = mpsc::channel();
        Checks {
            done: Default::default(),
            running: Default::default(),
            checker: Arc::new(rtveli_agents::checkup::check),
            tx,
            rx,
        }
    }
}

impl Core {
    /// Check with this instead of running the programs (tests).
    pub fn set_checker(&mut self, checker: Checker) {
        self.checks.checker = checker;
    }

    /// Start checking the provider's program; its answer shows in `provider_check` when it comes.
    pub(super) fn check_provider(&mut self, kind: ProviderKind) -> Result<Outcome, CoreError> {
        if !kind.is_program() || !self.checks.running.insert(kind) {
            return Ok(Outcome::Done);
        }
        let (checker, tx, wake) = (self.checks.checker.clone(), self.checks.tx.clone(), self.waker());
        let started = std::thread::Builder::new().name("provider-check".into()).spawn(move || {
            let _ = tx.send((kind, checker(kind)));
            wake();
        });
        if let Err(e) = started {
            self.checks.running.remove(&kind);
            return Err(CoreError::Io(format!("Could not check {}: {e}", kind.label())));
        }
        Ok(Outcome::Done)
    }

    /// Take in finished checks. `true` when one finished.
    pub(super) fn poll_checks(&mut self) -> bool {
        let mut changed = false;
        while let Ok((kind, check)) = self.checks.rx.try_recv() {
            self.checks.running.remove(&kind);
            if let Some(check) = check {
                self.checks.done.insert(kind, check);
            }
            changed = true;
        }
        changed
    }

    /// What the latest check of the provider found.
    pub fn provider_check(&self, kind: ProviderKind) -> Option<&ProviderCheck> {
        self.checks.done.get(&kind)
    }

    pub fn checking_provider(&self, kind: ProviderKind) -> bool {
        self.checks.running.contains(&kind)
    }
}
