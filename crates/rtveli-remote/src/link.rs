//! Invite links: `https://rtveli.example.com/#token=…`, the server's address and a person's token.

use std::fmt;

use crate::RemoteError;

/// A server and the token that signs one person in there.
#[derive(Clone, PartialEq, Eq)]
pub struct Link {
    /// `https://rtveli.example.com`, without a trailing slash.
    pub server: String,
    pub token: String,
}

impl Link {
    /// Read a link as people paste it: the invite link, with or without the page's path.
    pub fn parse(text: &str) -> Result<Link, RemoteError> {
        let text = text.trim();
        let (address, token) = text.split_once("#token=").ok_or(RemoteError::BadLink)?;
        let token = token.trim();
        if token.is_empty() || !token.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(RemoteError::BadLink);
        }
        let server = address.trim_end_matches('/');
        let rest = server.strip_prefix("https://").or_else(|| server.strip_prefix("http://"));
        if rest.is_none_or(|host| host.is_empty() || host.contains(char::is_whitespace)) {
            return Err(RemoteError::BadLink);
        }
        Ok(Link { server: server.to_string(), token: token.to_string() })
    }

    /// The address without its scheme, as people say it: `rtveli.example.com`.
    pub fn host(&self) -> &str {
        self.server.split_once("://").map_or(self.server.as_str(), |(_, host)| host)
    }

    /// The events WebSocket's address.
    pub(crate) fn events_url(&self) -> String {
        let socket = match self.server.strip_prefix("https://") {
            Some(host) => format!("wss://{host}"),
            None => self.server.replacen("http://", "ws://", 1),
        };
        format!("{socket}/api/events?token={}", self.token)
    }
}

impl fmt::Display for Link {
    /// The link as the server printed it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/#token={}", self.server, self.token)
    }
}

/// Never print the token by accident.
impl fmt::Debug for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Link").field("server", &self.server).finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn links_are_read_as_people_paste_them() {
        let link = Link::parse("  https://rtveli.example.com/#token=ab12\n").unwrap();
        assert_eq!((link.server.as_str(), link.token.as_str()), ("https://rtveli.example.com", "ab12"));
        assert_eq!(link.host(), "rtveli.example.com");
        assert_eq!(link.events_url(), "wss://rtveli.example.com/api/events?token=ab12");
        assert_eq!(link.to_string(), "https://rtveli.example.com/#token=ab12");

        let local = Link::parse("http://127.0.0.1:7420#token=ff").unwrap();
        assert_eq!(local.events_url(), "ws://127.0.0.1:7420/api/events?token=ff");
    }

    #[test]
    fn broken_links_are_refused() {
        for text in [
            "",
            "https://x.com",
            "https://x.com/#token=",
            "x.com/#token=ab",
            "https:///#token=ab",
            "https://x/#token=a b",
        ] {
            assert!(Link::parse(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn debug_hides_the_token() {
        let link = Link::parse("https://x.com/#token=secret").unwrap();
        assert!(!format!("{link:?}").contains("secret"));
    }
}
