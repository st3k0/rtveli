use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use crate::{Launch, SessionCommand, SessionEvent};

/// Called after each event is queued, so the caller can wake up and drain it.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// A running agent session, whatever the provider. Dropping it ends the session (and stops the
/// agent program, if there is one).
pub struct Session {
    events: Receiver<SessionEvent>,
    commands: Sender<SessionCommand>,
    stop: Option<Box<dyn FnOnce() + Send>>,
}

impl Session {
    pub(crate) fn new(
        events: Receiver<SessionEvent>,
        commands: Sender<SessionCommand>,
        stop: impl FnOnce() + Send + 'static,
    ) -> Session {
        Session { events, commands, stop: Some(Box::new(stop)) }
    }

    /// Queue a command; false once the session has ended.
    pub fn send(&self, command: SessionCommand) -> bool {
        self.commands.send(command).is_ok()
    }

    /// The next event, if one is waiting.
    pub fn try_event(&self) -> Option<SessionEvent> {
        self.events.try_recv().ok()
    }

    /// The next event, waiting up to `timeout`.
    pub fn next_event(&self, timeout: Duration) -> Option<SessionEvent> {
        self.events.recv_timeout(timeout).ok()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop();
        }
    }
}

/// Start a session as `launch` describes. Events arrive on the session; `wake` runs after each.
pub fn spawn(launch: &Launch, wake: Wake) -> std::io::Result<Session> {
    match launch {
        Launch::Acp(acp) => crate::acp::spawn(acp, wake),
        Launch::Codex(codex) => crate::codex::spawn(codex, wake),
        Launch::Http(http) => crate::http::spawn(http, wake),
    }
}

/// Queues events and wakes the caller.
#[derive(Clone)]
pub(crate) struct Emit {
    tx: Sender<SessionEvent>,
    wake: Wake,
}

impl Emit {
    pub(crate) fn new(tx: Sender<SessionEvent>, wake: Wake) -> Emit {
        Emit { tx, wake }
    }

    pub(crate) fn send(&self, event: SessionEvent) {
        if self.tx.send(event).is_ok() {
            (self.wake)();
        }
    }
}
