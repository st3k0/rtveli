//! The core on its own thread. [`Core`] is a plain single-threaded object, so it lives on one
//! thread and request handlers send it jobs. Agents wake that thread when they have news; after
//! every job or wake it polls, and when anything changed it bumps a version that subscribers
//! (the clients' WebSockets) hear about.
//!
//! Only [`Engine::change`] and the agents' news bump the version, never [`Engine::read`]:
//! clients read when the version moves, so a read that moved it would make them read forever.
//!
//! A program that already has a core on a thread of its own (the desktop app, whose window owns
//! one) hosts the engine instead ([`Engine::hosted`]): jobs wait for that thread to run them
//! with [`Host::serve`], and it says when something changed with [`Host::publish`].

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use rtveli_core::Core;
use tokio::sync::{broadcast, oneshot};

/// Work for the core's thread: a job (which may change the core), or a wake-up to poll.
enum Message {
    Job { run: Box<dyn FnOnce(&mut Core) + Send>, changes: bool },
    Wake,
}

/// A handle to the core's thread. Cheap to clone.
#[derive(Clone)]
pub struct Engine {
    jobs: Sender<Message>,
    versions: broadcast::Sender<u64>,
    /// Hosted: what tells the host's thread a job waits.
    wake: Option<Arc<Mutex<rtveli_core::Wake>>>,
}

/// The other end of a hosted engine, kept by the thread that owns the core. Dropping it ends
/// the engine: requests are answered that the core has stopped.
pub struct Host {
    inbox: Receiver<Message>,
    versions: broadcast::Sender<u64>,
    version: u64,
    wake: Arc<Mutex<rtveli_core::Wake>>,
}

/// The most jobs one [`Host::serve`] runs, so a flood of requests can't hold the host's thread.
const JOBS_PER_SERVE: usize = 64;

impl Host {
    /// Run the jobs that wait, on this thread. `true` when one of them was a change: the host
    /// then publishes, once it has polled the core.
    pub fn serve(&mut self, core: &mut Core) -> bool {
        let mut changed = false;
        for _ in 0..JOBS_PER_SERVE {
            match self.inbox.try_recv() {
                Ok(Message::Job { run, changes }) => {
                    run(core);
                    changed |= changes;
                }
                Ok(Message::Wake) => {}
                Err(_) => return changed,
            }
        }
        // More may wait: come back for them.
        self.waker()();
        changed
    }

    /// Tell every client something changed.
    pub fn publish(&mut self) {
        self.version += 1;
        // Nobody listening is fine.
        let _ = self.versions.send(self.version);
    }

    /// The version clients were last told: how many times this host has published.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// What tells the host's thread a job waits, from now on.
    pub fn set_wake(&self, wake: rtveli_core::Wake) {
        *self.wake.lock().unwrap_or_else(PoisonError::into_inner) = wake;
    }

    fn waker(&self) -> rtveli_core::Wake {
        self.wake.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// The longest the core thread sleeps without polling: schedules need a clock.
const IDLE_POLL: Duration = Duration::from_secs(5);

impl Engine {
    /// Start the core's thread with the core `open` makes there.
    pub fn start(
        open: impl FnOnce(rtveli_core::Wake) -> Result<Core, String> + Send + 'static,
    ) -> Result<Engine, String> {
        let (jobs, inbox) = mpsc::channel::<Message>();
        let (versions, _) = broadcast::channel(64);
        let (ready_tx, ready) = mpsc::channel();
        let waker = jobs.clone();
        let publish = versions.clone();
        thread::Builder::new()
            .name("rtveli-core".into())
            .spawn(move || {
                let wake: rtveli_core::Wake = Arc::new(move || {
                    let _ = waker.send(Message::Wake);
                });
                let mut core = match open(wake) {
                    Ok(core) => {
                        let _ = ready_tx.send(Ok(()));
                        core
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let mut version = 0u64;
                loop {
                    let mut changed = match inbox.recv_timeout(IDLE_POLL) {
                        Ok(Message::Job { run, changes }) => {
                            run(&mut core);
                            changes
                        }
                        Ok(Message::Wake) | Err(RecvTimeoutError::Timeout) => false,
                        Err(RecvTimeoutError::Disconnected) => return,
                    };
                    changed |= core.poll();
                    if changed {
                        version += 1;
                        // Nobody listening is fine.
                        let _ = publish.send(version);
                    }
                }
            })
            .map_err(|e| format!("could not start the core: {e}"))?;
        ready.recv().map_err(|_| "the core stopped while starting".to_string())??;
        Ok(Engine { jobs, versions, wake: None })
    }

    /// An engine for a core that lives on its owner's thread. Requests become jobs and call
    /// `wake`; the owner then runs them with [`Host::serve`] and publishes what changed.
    pub fn hosted(wake: rtveli_core::Wake) -> (Engine, Host) {
        let (jobs, inbox) = mpsc::channel::<Message>();
        let (versions, _) = broadcast::channel(64);
        let wake = Arc::new(Mutex::new(wake));
        let host = Host { inbox, versions: versions.clone(), version: 0, wake: wake.clone() };
        (Engine { jobs, versions, wake: Some(wake) }, host)
    }

    /// Whether the core is a program's own, shared with these clients (the desktop app's):
    /// what its own person writes is the core's local user's.
    pub fn is_hosted(&self) -> bool {
        self.wake.is_some()
    }

    /// Read from the core and wait for the answer. Clients aren't told.
    pub async fn read<R: Send + 'static>(&self, f: impl FnOnce(&Core) -> R + Send + 'static) -> Result<R, Gone> {
        self.run(move |core| f(core), false).await
    }

    /// Change the core and wait for the answer. Clients are told something changed.
    pub async fn change<R: Send + 'static>(&self, f: impl FnOnce(&mut Core) -> R + Send + 'static) -> Result<R, Gone> {
        self.run(f, true).await
    }

    async fn run<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Core) -> R + Send + 'static,
        changes: bool,
    ) -> Result<R, Gone> {
        let (tx, rx) = oneshot::channel();
        let run = Box::new(move |core: &mut Core| {
            let _ = tx.send(f(core));
        });
        self.jobs.send(Message::Job { run, changes }).map_err(|_| Gone)?;
        if let Some(wake) = &self.wake {
            let wake = wake.lock().unwrap_or_else(PoisonError::into_inner).clone();
            wake();
        }
        rx.await.map_err(|_| Gone)
    }

    /// Hear about every change, as a growing version number.
    pub fn subscribe(&self) -> broadcast::Receiver<u64> {
        self.versions.subscribe()
    }
}

/// The core's thread has stopped.
#[derive(Debug)]
pub struct Gone;
