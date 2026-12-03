//! Phones: while "Let phones connect" is on, this computer's workspace is served to Rtveli for
//! iPhone and iPad (and a browser) on the networks nearby, with the server's own API.
//!
//! The window keeps its core. Requests wait in a hosted [`rtveli_server::Engine`] and wake the
//! window; [`App::poll`] runs them on the core ([`App::serve_phones`]) and, when a command ran or
//! agents had news, tells the phones to look again ([`App::tell_phones`]).
//!
//! Each phone is a person with a link of its own, an owner: pairing makes the link and shows it
//! once, as text and as a QR code; removing the phone ends it. Switching off closes the port and
//! keeps the links for next time.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, UdpSocket};

use rtveli_core::model::{Person, PersonId, Role};
use rtveli_i18n::trf;
use rtveli_server::limits::Rates;
use rtveli_server::{Engine, Host, Serving};
use rune::{TextEdit, Tx};

use super::App;
use super::prefs::PhonePrefs;

/// What `copied` holds once a phone's link is copied.
pub const PHONE_COPIED: &str = "phone-link";

/// A phone paired just now: its name, its link, and the link as a QR code. Shown once.
#[derive(Clone, Debug)]
pub struct Paired {
    pub name: String,
    pub link: String,
    pub code: Option<rune::Pixels>,
}

/// The port open, and the queue its requests wait in.
struct Sharing {
    host: Host,
    serving: Serving,
}

/// Settings → Workspace → Phones, and what serves them.
#[derive(Default)]
pub struct Phones {
    sharing: Option<Sharing>,
    /// Where phones reach this computer, `http://192.168.1.23:7421`, while they may.
    pub address: Option<String>,
    /// Nothing but this computer can open that address: it's on no network.
    pub alone: bool,
    /// Everyone with a link, as last read.
    pub people: Vec<Person>,
    /// The name of the phone to pair.
    pub name: TextEdit,
    pub paired: Option<Paired>,
    /// The phone whose Remove was pressed once, waiting for the second press.
    pub confirm_remove: Option<PersonId>,
    pub error: Option<String>,
    /// How many commands the core had run when phones were last told.
    told: u64,
    /// Listen on this computer alone, not its networks: for tests, which open no port to others.
    pub local_only: bool,
}

impl Phones {
    /// Forget the form and the link it showed; who's paired and what's served stay.
    fn forget_secret(&mut self) {
        self.name = TextEdit::default();
        self.paired = None;
        self.confirm_remove = None;
    }

    /// Whether the port is open.
    #[cfg(test)]
    pub fn serving(&self) -> bool {
        self.sharing.is_some()
    }

    /// How many times phones have been told to look again.
    #[cfg(test)]
    pub fn told_times(&self) -> u64 {
        self.sharing.as_ref().map_or(0, |sharing| sharing.host.version())
    }
}

impl App {
    /// Forget the pairing form and the link it showed: a part of Settings opened or closed.
    pub(super) fn reset_phone_secret(&mut self) {
        self.phones.forget_secret();
    }

    /// Let phones connect, or stop: the switch.
    pub fn set_phones(&mut self, on: bool) {
        self.prefs.phones.on = on;
        self.save_prefs();
        self.phones.error = None;
        if on {
            self.start_phones();
        } else {
            self.stop_phones();
        }
    }

    /// Serve phones if the switch was left on and this is this computer's workspace: at launch,
    /// and back from a server.
    pub fn resume_phones(&mut self) {
        if self.prefs.phones.on {
            self.start_phones();
        }
    }

    /// Open the port on every network this computer is on.
    pub fn start_phones(&mut self) {
        let on = if self.phones.local_only { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
        self.share_with_phones(SocketAddr::from((on, self.prefs.phones.port)));
    }

    /// Serve this computer's workspace at `listen`. A server's workspace isn't this window's to
    /// share, and a port that can't be had says why in the card.
    pub fn share_with_phones(&mut self, listen: SocketAddr) {
        if self.phones.sharing.is_some() {
            return;
        }
        let Some(core) = self.core.local() else { return };
        self.phones.told = core.commands_run();
        let (engine, host) = Engine::hosted(self.wake.clone());
        let serving = TcpListener::bind(listen).and_then(|listener| {
            rtveli_server::serve(listener, rtveli_server::api::router_nearby(engine, Rates::default()))
        });
        match serving {
            Ok(serving) => {
                let port = serving.address().port();
                tracing::info!(port, "phones may connect");
                self.phones.sharing = Some(Sharing { host, serving });
                self.phones.error = None;
                self.find_phone_address();
                self.read_phones();
            }
            Err(e) => {
                tracing::warn!(%listen, "could not listen for phones: {e}");
                self.phones.error = Some(trf(
                    "Could not listen on port {port}: {error}. Switch off and on to try again.",
                    &[("port", &listen.port().to_string()), ("error", &e.to_string())],
                ));
            }
        }
    }

    /// Close the port. Phones keep their links for when it opens again.
    pub fn stop_phones(&mut self) {
        if self.phones.sharing.take().is_some() {
            tracing::info!("phones may no longer connect");
        }
        self.phones.address = None;
        self.phones.forget_secret();
    }

    /// Where phones reach this computer now: the address chosen in the preferences, or the one
    /// it has on its network. Looked up again when the card opens, as networks come and go.
    pub(super) fn find_phone_address(&mut self) {
        let Some(sharing) = &self.phones.sharing else { return };
        let listening = sharing.serving.address();
        let host = match (listening.ip(), self.prefs.phones.host(), lan_address()) {
            // Listening at one address only: that's the one there is.
            (ip, ..) if !ip.is_unspecified() => bracketed(&ip.to_string()),
            (_, Some(chosen), _) => bracketed(chosen),
            (_, None, Some(found)) => found.to_string(),
            (_, None, None) => Ipv4Addr::LOCALHOST.to_string(),
        };
        self.phones.alone = host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
        self.phones.address = Some(format!("http://{host}:{}", listening.port()));
    }

    /// Another of this computer's workspaces took this one's place (a backup restored): phones
    /// are told to look again, and the list is that workspace's.
    pub(super) fn phones_changed_workspace(&mut self) {
        if let Some(core) = self.core.local() {
            self.phones.told = core.commands_run();
        }
        self.read_phones();
        self.publish_to_phones();
    }

    /// For previews: the card as it is right after pairing `name`, at a made-up address with a
    /// made-up link. Nothing listens, and the link opens nothing.
    pub fn preview_phones(&mut self, address: &str, name: &str, token: &str) {
        self.prefs.phones.on = true;
        self.phones.address = Some(address.to_string());
        if let Some(core) = self.core.local() {
            let _ = core.invite(name, Role::Owner);
        }
        self.read_phones();
        let link = format!("{address}/#token={token}");
        self.phones.paired = Some(Paired { name: name.to_string(), code: qr_pixels(&link), link });
    }

    /// Read who has a link.
    fn read_phones(&mut self) {
        if let Some(core) = self.core.local() {
            match core.people() {
                Ok(people) => self.phones.people = people,
                Err(e) => self.phones.error = Some(e.to_string()),
            }
        }
    }

    /// Pair the phone named in the form: it gets a link of its own, shown until the part closes.
    pub fn pair_phone(&mut self) {
        let name = self.phones.name.text.trim().to_string();
        let Some(address) = self.phones.address.clone() else { return };
        let Some(core) = self.core.local() else { return };
        // An owner: at this computer there's nobody else to be, and the phone is its person's.
        match core.invite(&name, Role::Owner) {
            Ok((person, token)) => {
                let link = format!("{address}/#token={token}");
                let code = qr_pixels(&link);
                self.phones.forget_secret();
                self.phones.paired = Some(Paired { name: person.name, link, code });
                self.phones.error = None;
                self.copied = None;
                self.read_phones();
                self.publish_to_phones();
            }
            Err(e) => self.phones.error = Some(e.to_string()),
        }
    }

    pub fn copy_phone_link(&mut self, tx: &mut Tx) {
        if let Some(paired) = self.phones.paired.clone() {
            self.copy(PHONE_COPIED.into(), &paired.link, tx);
        }
    }

    /// The first press asks; the second removes the phone, and its link stops working at once.
    pub fn unpair_phone(&mut self, person: PersonId) {
        if self.phones.confirm_remove != Some(person) {
            self.phones.confirm_remove = Some(person);
            return;
        }
        self.phones.confirm_remove = None;
        let Some(core) = self.core.local() else { return };
        self.phones.error = core.remove_person(person).err().map(|e| e.to_string());
        self.read_phones();
        self.publish_to_phones();
    }

    /// Run what phones asked for since the last poll, on this window's core. `true` when one of
    /// them changed something, so the window draws again.
    pub(super) fn serve_phones(&mut self) -> bool {
        let (Some(sharing), Some(core)) = (&mut self.phones.sharing, self.core.local()) else { return false };
        let changed = sharing.host.serve(core);
        if changed {
            // An owner's phone may have changed who has a link.
            self.read_phones();
        }
        changed
    }

    /// Tell phones to look again when something they show may have changed: a command ran (here
    /// or from a phone), or `news` came from agents. What only the window shows differently
    /// (maths typeset, its browser panel, a new version of the app) isn't `news`.
    pub(super) fn tell_phones(&mut self, news: bool) {
        let (Some(sharing), Some(core)) = (&mut self.phones.sharing, self.core.local()) else { return };
        let run = core.commands_run();
        if news || run != self.phones.told {
            self.phones.told = run;
            sharing.host.publish();
        }
    }

    fn publish_to_phones(&mut self) {
        if let Some(sharing) = &mut self.phones.sharing {
            sharing.host.publish();
        }
    }

    /// Requests wake the window with what wakes it for agents' news.
    pub(super) fn set_phones_wake(&mut self) {
        if let Some(sharing) = &self.phones.sharing {
            sharing.host.set_wake(self.wake.clone());
        }
    }
}

impl PhonePrefs {
    /// The host as a link may carry it, if it may: see [`host_allowed`].
    pub fn host(&self) -> Option<&str> {
        self.host.as_deref().map(str::trim).filter(|h| host_allowed(h))
    }
}

/// This computer's address on its network: the one it would send from, found by aiming a UDP
/// socket (which sends nothing) at an address beyond it. `None` when it's on no network.
pub fn lan_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // 192.0.2.0/24 is set aside for examples: nothing is there, and nothing is sent.
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) if !address.is_loopback() && !address.is_unspecified() => Some(address),
        _ => None,
    }
}

/// Whether a link may carry `host`: an IP address, a bare name (`studio`) or a `.local` name
/// (`studio.local`). Those are what a phone may open over plain http; a full name isn't.
pub fn host_allowed(host: &str) -> bool {
    if host.parse::<IpAddr>().is_ok() {
        return true;
    }
    let name = host.strip_suffix(".local").unwrap_or(host);
    !name.is_empty()
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// A host as an address writes it: an IPv6 address goes in brackets.
fn bracketed(host: &str) -> String {
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V6(address)) => format!("[{address}]"),
        _ => host.to_string(),
    }
}

/// The quiet border a QR code needs around it, in modules, and how many pixels a module gets:
/// enough that scaling the picture never blurs one module into the next.
const QR_BORDER: usize = 4;
const QR_SCALE: usize = 8;

/// `text` as a QR code, black on white: the picture's side in pixels and its RGBA pixels, rows
/// top first. `None` when the text is too long for a code.
pub fn qr_image(text: &str) -> Option<(u32, Vec<u8>)> {
    let code = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium).ok()?;
    let modules = usize::try_from(code.size()).ok()?;
    let side = (modules + 2 * QR_BORDER) * QR_SCALE;
    let mut rgba = vec![255u8; side * side * 4];
    for y in 0..side {
        for x in 0..side {
            // Outside the code (the border), `get_module` says light.
            let module = |at: usize| i32::try_from(at / QR_SCALE).map_or(-1, |m| m - QR_BORDER as i32);
            if code.get_module(module(x), module(y)) {
                let at = (y * side + x) * 4;
                rgba[at..at + 3].fill(0);
            }
        }
    }
    Some((u32::try_from(side).ok()?, rgba))
}

/// `text` as a QR code the window can draw.
pub fn qr_pixels(text: &str) -> Option<rune::Pixels> {
    let (side, rgba) = qr_image(text)?;
    let pixels = rune::Pixels::new();
    pixels.set(side, side, rgba);
    Some(pixels)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::Arc;

    use rtveli_core::Core;

    use super::*;

    #[test]
    fn the_link_is_one_a_phone_may_open() {
        let mut app = App::new(Core::in_memory(Arc::new(|| {})).unwrap());
        app.share_with_phones("127.0.0.1:0".parse().unwrap());
        let address = app.phones.address.clone().unwrap();
        app.phones.name = TextEdit::new("Mirian's iPhone");
        app.pair_phone();
        let paired = app.phones.paired.clone().unwrap();

        // The app's own reader takes it, and finds the address and a token there.
        let link = rtveli_remote::Link::parse(&paired.link).unwrap();
        assert_eq!(link.server, address);
        assert_eq!(link.token.len(), 64);
        // Plain http to an IP address: what a phone is allowed without encryption.
        let host = link.host().rsplit_once(':').unwrap().0;
        assert!(link.server.starts_with("http://") && host.parse::<Ipv4Addr>().is_ok(), "{}", link.server);
        // And the token is the phone's, an owner here.
        let person = app.core.local().unwrap().person_for_token(&link.token).unwrap().unwrap();
        assert_eq!((person.name.as_str(), person.role), ("Mirian's iPhone", Role::Owner));
    }

    #[test]
    fn links_carry_only_hosts_a_phone_may_reach_unencrypted() {
        for host in ["192.168.1.23", "100.101.102.103", "fe80::1", "studio", "studio.local", "mac-mini.local"] {
            assert!(host_allowed(host), "{host}");
        }
        for host in ["", "studio.example.com", "tail1234.ts.net", "a b", "-x", ".local", "http://x", "x:7421", "x/y"] {
            assert!(!host_allowed(host), "{host}");
        }
        assert_eq!(bracketed("fe80::1"), "[fe80::1]");
        assert_eq!(bracketed("studio.local"), "studio.local");
    }

    /// The picture's modules, read back from its pixels: dark or light at each module's middle.
    fn modules(side: u32, rgba: &[u8]) -> Vec<Vec<bool>> {
        let side = side as usize;
        let count = side / QR_SCALE - 2 * QR_BORDER;
        let dark = |x: usize, y: usize| rgba[(y * side + x) * 4] < 128;
        let middle = |module: usize| (module + QR_BORDER) * QR_SCALE + QR_SCALE / 2;
        (0..count).map(|y| (0..count).map(|x| dark(middle(x), middle(y))).collect()).collect()
    }

    #[test]
    fn the_code_says_the_link() {
        let link = "http://192.168.1.23:7421/#token=3f9a52c81d07e64b3f9a52c81d07e64b3f9a52c81d07e64b3f9a52c81d07e64b";
        let (side, rgba) = qr_image(link).unwrap();
        assert_eq!(rgba.len(), (side * side * 4) as usize);
        assert!(rgba.chunks(4).all(|p| p[3] == 255 && (p[..3] == [0, 0, 0] || p[..3] == [255, 255, 255])));

        // Module for module, it's the link's code, the right way up.
        let code = qrcodegen::QrCode::encode_text(link, qrcodegen::QrCodeEcc::Medium).unwrap();
        let drawn = modules(side, &rgba);
        assert_eq!(drawn.len(), code.size() as usize);
        for (y, line) in drawn.iter().enumerate() {
            for (x, &dark) in line.iter().enumerate() {
                assert_eq!(dark, code.get_module(x as i32, y as i32), "module {x},{y}");
            }
        }
        // With the quiet border a camera needs: nothing dark in it.
        let edge = QR_BORDER * QR_SCALE;
        let side = side as usize;
        let in_border = |i: usize| {
            let (x, y) = (i % side, i / side);
            x < edge || y < edge || x >= side - edge || y >= side - edge
        };
        assert!(rgba.chunks(4).enumerate().filter(|(i, _)| in_border(*i)).all(|(_, p)| p[0] == 255));
        // Another link is another code.
        assert_ne!(qr_image(&link.replace("3f9a", "0000")).unwrap().1, rgba);
    }
}
