//! Serving a router from a thread of its own, for programs that aren't a server themselves:
//! the desktop app while phones may connect, and tests.

use std::io;
use std::net::SocketAddr;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use axum::Router;
use tokio::sync::oneshot;

/// A router being served. Dropping it closes the listener and every connection.
pub struct Serving {
    address: SocketAddr,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Serving {
    /// The address listened on (the port the system chose, when asked for port 0).
    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// How long connections get to end once serving stops.
const STOP_WITHIN: Duration = Duration::from_secs(1);

/// Serve `app` on `listener` until the answer is dropped. Handlers see each peer's address.
pub fn serve(listener: std::net::TcpListener, app: Router) -> io::Result<Serving> {
    let address = listener.local_addr()?;
    listener.set_nonblocking(true)?;
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    let listener = {
        let _in_runtime = runtime.enter();
        tokio::net::TcpListener::from_std(listener)?
    };
    let (stop, stopped) = oneshot::channel::<()>();
    let thread = thread::Builder::new().name("rtveli-serve".into()).spawn(move || {
        runtime.block_on(async move {
            let serving = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>());
            tokio::select! {
                result = serving => {
                    if let Err(e) = result {
                        tracing::error!("serving stopped: {e}");
                    }
                }
                // Stopped, or the handle is gone: either way, no more.
                _ = stopped => {}
            }
        });
        // Open sockets (the events') would otherwise keep it alive.
        runtime.shutdown_timeout(STOP_WITHIN);
    })?;
    Ok(Serving { address, stop: Some(stop), thread: Some(thread) })
}
