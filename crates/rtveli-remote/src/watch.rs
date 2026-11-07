//! Following a server: a listener thread on the events WebSocket marks the state stale, and a
//! fetcher thread fetches it, then hands it to the window's thread and wakes it. Changes that
//! arrive while a fetch runs make one more fetch, not one each.

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use rtveli_core::model::ChannelId;
use rtveli_core::{ChannelMessages, Snapshot, Wake};
use tungstenite::client::IntoClientRequest;
use tungstenite::http::Uri;

use crate::http::Http;
use crate::{Link, RemoteError};

/// How long the listener waits for the server before checking whether to stop.
const READ_TICK: Duration = Duration::from_secs(1);
/// How long to wait before connecting again after losing the server.
const RETRY: Duration = Duration::from_secs(2);
/// How long connecting may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// The least time between fetches. While an agent streams, the state changes many times a
/// second; this keeps a server across the internet from sending all of it each time.
const FETCH_GAP: Duration = Duration::from_millis(150);

/// What the threads found, for the window's thread.
pub(crate) enum News {
    Fresh { snapshot: Snapshot, messages: Option<ChannelMessages> },
    Problem(String),
}

#[derive(Default)]
struct Shared {
    news: Mutex<VecDeque<News>>,
    /// The state may have changed since the last fetch.
    stale: Mutex<bool>,
    stale_changed: Condvar,
    shown: Mutex<Option<ChannelId>>,
    wake: Mutex<Option<Wake>>,
    stop: AtomicBool,
}

impl Shared {
    fn mark_stale(&self) {
        *lock(&self.stale) = true;
        self.stale_changed.notify_one();
    }

    fn publish(&self, news: News) {
        let mut queue = lock(&self.news);
        // Only the latest state matters; a problem is shown until fresh state replaces it.
        if matches!(news, News::Fresh { .. }) {
            queue.clear();
        }
        queue.push_back(news);
        drop(queue);
        if let Some(wake) = lock(&self.wake).clone() {
            wake();
        }
    }
}

/// The two threads, stopped on drop.
pub(crate) struct Watch {
    shared: Arc<Shared>,
}

impl Watch {
    pub fn start(link: Link, wake: Wake) -> Watch {
        let shared = Arc::new(Shared { wake: Mutex::new(Some(wake)), ..Shared::default() });
        let listener = (shared.clone(), link.clone());
        let fetcher = (shared.clone(), Http::new(link));
        let spawned =
            thread::Builder::new().name("rtveli-remote-events".into()).spawn(move || listen(&listener.0, &listener.1));
        if let Err(e) = spawned {
            tracing::error!("can't follow the server's events: {e}");
        }
        let spawned =
            thread::Builder::new().name("rtveli-remote-fetch".into()).spawn(move || fetch(&fetcher.0, &fetcher.1));
        if let Err(e) = spawned {
            tracing::error!("can't fetch the server's state: {e}");
        }
        Watch { shared }
    }

    /// The next news, oldest first.
    pub fn next(&self) -> Option<News> {
        lock(&self.shared.news).pop_front()
    }

    pub fn set_wake(&self, wake: Wake) {
        *lock(&self.shared.wake) = Some(wake);
    }

    /// Fetch this channel's messages from now on.
    pub fn show(&self, channel: Option<ChannelId>) {
        *lock(&self.shared.shown) = channel;
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.stale_changed.notify_all();
    }
}

/// Fetch whenever the state is stale, until stopped.
fn fetch(shared: &Shared, http: &Http) {
    loop {
        {
            let mut stale = lock(&shared.stale);
            while !*stale && !shared.stop.load(Ordering::Relaxed) {
                stale = shared.stale_changed.wait(stale).unwrap_or_else(PoisonError::into_inner);
            }
            *stale = false;
        }
        if shared.stop.load(Ordering::Relaxed) {
            return;
        }
        let started = Instant::now();
        let shown = *lock(&shared.shown);
        let fetched = http.get::<Snapshot>("/api/state").and_then(|snapshot| {
            let messages = shown.map(|c| http.get::<ChannelMessages>(&format!("/api/channels/{}", c.0))).transpose()?;
            Ok(News::Fresh { snapshot, messages })
        });
        shared.publish(fetched.unwrap_or_else(|e| News::Problem(e.to_string())));
        thread::sleep(FETCH_GAP.saturating_sub(started.elapsed()));
    }
}

/// Listen to the events WebSocket, reconnecting when it drops, until stopped.
fn listen(shared: &Shared, link: &Link) {
    while !shared.stop.load(Ordering::Relaxed) {
        match follow(shared, link) {
            Ok(()) => return,
            Err(e) => {
                tracing::debug!("events: {e}");
                shared.publish(News::Problem(e.to_string()));
                thread::sleep(RETRY);
            }
        }
    }
}

/// One connection: every message from the server means the state may have changed. Returns
/// `Ok` only when stopped.
fn follow(shared: &Shared, link: &Link) -> Result<(), RemoteError> {
    let unreachable = |reason: String| RemoteError::Unreachable { server: link.host().to_string(), reason };
    let url = link.events_url();
    let uri: Uri = url.parse().map_err(|e| unreachable(format!("{e}")))?;
    let host = uri.host().ok_or_else(|| unreachable("no host".into()))?;
    let port = uri.port_u16().unwrap_or(if uri.scheme_str() == Some("wss") { 443 } else { 80 });
    let address = (host, port).to_socket_addrs().map_err(|e| unreachable(e.to_string()))?.next();
    let address = address.ok_or_else(|| unreachable("no address".into()))?;
    let stream = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).map_err(|e| unreachable(e.to_string()))?;
    stream.set_read_timeout(Some(CONNECT_TIMEOUT)).map_err(|e| unreachable(e.to_string()))?;
    let handle = stream.try_clone().map_err(|e| unreachable(e.to_string()))?;
    let request = url.into_client_request().map_err(|e| unreachable(e.to_string()))?;
    let (mut socket, _) = tungstenite::client_tls_with_config(request, stream, None, None).map_err(|e| match e {
        tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response))
            if response.status() == tungstenite::http::StatusCode::UNAUTHORIZED =>
        {
            RemoteError::Refused("This link no longer works. Ask for a new one.".into())
        }
        other => unreachable(other.to_string()),
    })?;
    handle.set_read_timeout(Some(READ_TICK)).map_err(|e| unreachable(e.to_string()))?;
    // Whatever happened while disconnected.
    shared.mark_stale();
    while !shared.stop.load(Ordering::Relaxed) {
        match socket.read() {
            Ok(message) if message.is_text() || message.is_binary() => shared.mark_stale(),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => return Err(unreachable(e.to_string())),
        }
        // Sends the pongs tungstenite queued for the server's pings.
        match socket.flush() {
            Ok(()) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => return Err(unreachable(e.to_string())),
        }
    }
    let _ = socket.close(None);
    Ok(())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
