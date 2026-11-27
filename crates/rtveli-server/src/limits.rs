//! Rate limits: a token bucket per key. The API is limited per token, generously, so a client
//! that runs wild can't starve the others; webhooks, which anyone with the address may post to,
//! per address.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, Request};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;

/// Above this many keys, buckets that have filled up again are dropped.
const MAX_KEYS: usize = 10_000;

/// So many requests a minute, in bursts of up to `burst`.
#[derive(Clone, Copy, Debug)]
pub struct Rate {
    pub per_minute: u32,
    pub burst: u32,
}

/// The server's limits.
#[derive(Clone, Copy, Debug)]
pub struct Rates {
    /// Each person's token, across the API.
    pub api: Rate,
    /// Each address posting to webhooks.
    pub hooks: Rate,
    /// Each person's token asking for diagrams and maths to be drawn (`/api/render`), apart from
    /// the rest, so a chat full of formulas doesn't use up the budget for reading the workspace.
    pub renders: Rate,
}

impl Default for Rates {
    fn default() -> Rates {
        // A busy web client refetches at most ten times a second while agents stream, two
        // requests each. These only stop floods.
        // A long chat may hold a few hundred formulas, all asked for when it opens, and again in
        // the other theme; answers the server already has are cheap.
        Rates {
            api: Rate { per_minute: 2_400, burst: 200 },
            hooks: Rate { per_minute: 30, burst: 10 },
            renders: Rate { per_minute: 1_200, burst: 600 },
        }
    }
}

impl Rates {
    /// No limit to speak of: for tests and scripts that send many requests on purpose.
    pub fn unlimited() -> Rates {
        let open = Rate { per_minute: u32::MAX, burst: u32::MAX };
        Rates { api: open, hooks: open, renders: open }
    }
}

struct Bucket {
    tokens: f64,
    at: Instant,
}

/// Token buckets by key.
#[derive(Clone)]
pub struct Limiter {
    rate: Rate,
    buckets: Arc<Mutex<HashMap<String, Bucket>>>,
}

impl Limiter {
    pub fn new(rate: Rate) -> Limiter {
        Limiter { rate, buckets: Arc::new(Mutex::new(HashMap::new())) }
    }

    /// Take one from `key`'s bucket, or say how long until there's one.
    pub fn take(&self, key: &str, now: Instant) -> Result<(), Duration> {
        let per_second = f64::from(self.rate.per_minute) / 60.0;
        let burst = f64::from(self.rate.burst.max(1));
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        if buckets.len() >= MAX_KEYS {
            buckets.retain(|_, b| b.tokens + now.duration_since(b.at).as_secs_f64() * per_second < burst);
        }
        let bucket = buckets.entry(key.to_string()).or_insert(Bucket { tokens: burst, at: now });
        bucket.tokens = (bucket.tokens + now.duration_since(bucket.at).as_secs_f64() * per_second).min(burst);
        bucket.at = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else {
            Err(Duration::from_secs_f64((1.0 - bucket.tokens) / per_second.max(f64::MIN_POSITIVE)))
        }
    }
}

/// The limiters the router uses.
#[derive(Clone)]
pub struct Limits {
    pub api: Limiter,
    pub hooks: Limiter,
    pub renders: Limiter,
}

impl Limits {
    pub fn new(rates: Rates) -> Limits {
        Limits { api: Limiter::new(rates.api), hooks: Limiter::new(rates.hooks), renders: Limiter::new(rates.renders) }
    }
}

/// Middleware: webhooks by address, drawings by token in a bucket of their own, everything else
/// under `/api` by token.
pub async fn limit(limits: Limits, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let verdict = if is_hook(path) {
        let address = client_address(&request).map_or_else(|| "unknown".to_string(), |a| a.to_string());
        limits.hooks.take(&address, Instant::now())
    } else if path.starts_with("/api/") {
        let limiter = if path == "/api/render" { &limits.renders } else { &limits.api };
        match token_of(request.headers(), request.uri().query()) {
            Some(token) => limiter.take(&token, Instant::now()),
            // No token: the handler refuses it anyway.
            None => Ok(()),
        }
    } else {
        Ok(())
    };
    match verdict {
        Ok(()) => next.run(request).await,
        Err(wait) => too_many(wait),
    }
}

/// Whether the path is a webhook's, which anyone with its address may post to: a task webhook's
/// (`/api/hooks/{token}`) or a workflow's (`/api/workflows/{id}/hook/{token}`).
fn is_hook(path: &str) -> bool {
    path.starts_with("/api/hooks/")
        || path.strip_prefix("/api/workflows/").is_some_and(|rest| rest.split('/').nth(1) == Some("hook"))
}

/// Whether an address is on this machine or a network next to it: loopback, a private network
/// (RFC 1918, or IPv6's unique local addresses), link-local, or the shared range Tailscale
/// hands out (100.64.0.0/10). Nothing the wider internet can come from.
pub fn is_nearby(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_loopback() || v4.is_private() || v4.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_nearby(IpAddr::V4(v4)),
            None => {
                let first = v6.segments()[0];
                v6.is_loopback() || first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80
            }
        },
    }
}

/// Middleware: refuse anyone who isn't [nearby](is_nearby), going by the connection itself (a
/// header can say anything). For a workspace shared from someone's own computer.
pub async fn nearby_only(request: Request, next: Next) -> Response {
    let peer = request.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip());
    if peer.is_some_and(is_nearby) {
        next.run(request).await
    } else {
        tracing::warn!(?peer, "refused a connection from outside the networks nearby");
        (
            StatusCode::FORBIDDEN,
            axum::Json(json!({ "error": "This computer only answers devices on its own network." })),
        )
            .into_response()
    }
}

fn too_many(wait: Duration) -> Response {
    let seconds = wait.as_secs().max(1);
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::RETRY_AFTER, seconds.to_string())],
        axum::Json(json!({ "error": format!("Too many requests. Try again in {seconds} s.") })),
    )
        .into_response()
}

/// Who's asking: the peer, or, when the peer is a proxy on this machine, the address it says
/// it forwards for. A remote peer can't claim another address that way.
fn client_address(request: &Request) -> Option<IpAddr> {
    let peer = request.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip())?;
    if !peer.is_loopback() {
        return Some(peer);
    }
    let forwarded = request
        .headers()
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .and_then(|v| v.trim().parse().ok());
    Some(forwarded.unwrap_or(peer))
}

fn token_of(headers: &HeaderMap, query: Option<&str>) -> Option<String> {
    let header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let query = query.and_then(|q| q.split('&').find_map(|pair| pair.strip_prefix("token="))).filter(|t| !t.is_empty());
    header.or(query).map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_and_workflow_webhooks_are_limited_as_webhooks() {
        assert!(is_hook("/api/hooks/abc"));
        assert!(is_hook("/api/workflows/7/hook/abc"));
        assert!(!is_hook("/api/workflows/7/runs"));
        assert!(!is_hook("/api/state"));
    }

    #[test]
    fn a_bucket_lets_a_burst_through_then_refills_at_its_rate() {
        let limiter = Limiter::new(Rate { per_minute: 60, burst: 3 });
        let start = Instant::now();
        for _ in 0..3 {
            assert!(limiter.take("a", start).is_ok());
        }
        let wait = limiter.take("a", start).unwrap_err();
        assert!((0.9..=1.0).contains(&wait.as_secs_f64()), "{wait:?}");
        assert!(limiter.take("b", start).is_ok(), "each key has its own");
        assert!(limiter.take("a", start + Duration::from_millis(1_100)).is_ok(), "one a second comes back");
        assert!(limiter.take("a", start + Duration::from_millis(1_200)).is_err());
    }

    #[test]
    fn only_nearby_addresses_are_let_in() {
        let nearby = [
            "127.0.0.1",
            "10.0.0.7",
            "172.16.4.1",
            "172.31.255.254",
            "192.168.1.23",
            "169.254.10.2",
            "100.64.0.1",
            "100.127.255.254",
            "::1",
            "::ffff:192.168.1.23",
            "fe80::1",
            "fd12:3456:789a::1",
        ];
        for address in nearby {
            assert!(is_nearby(address.parse().unwrap()), "{address} is nearby");
        }
        let far = [
            "8.8.8.8",
            "172.32.0.1",
            "172.15.255.255",
            "192.169.0.1",
            "100.63.255.255",
            "100.128.0.1",
            "0.0.0.0",
            "2001:4860:4860::8888",
            "::ffff:8.8.8.8",
        ];
        for address in far {
            assert!(!is_nearby(address.parse().unwrap()), "{address} is not nearby");
        }
    }

    #[test]
    fn tokens_come_from_the_header_or_the_query() {
        let mut headers = HeaderMap::new();
        assert_eq!(token_of(&headers, Some("x=1&token=abc")), Some("abc".into()));
        headers.insert(header::AUTHORIZATION, "Bearer xyz".parse().unwrap());
        assert_eq!(token_of(&headers, None), Some("xyz".into()));
        assert_eq!(token_of(&HeaderMap::new(), Some("token=")), None);
    }
}
