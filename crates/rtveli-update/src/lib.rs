//! The desktop app updating itself on macOS from GitHub Releases. Each release publishes a list,
//! `latest.json`, naming its version and, for each kind of computer, an archive of `Rtveli.app`
//! with its size, SHA-256 and an Ed25519 signature. [`check`] reads the list; [`download`] fetches
//! the archive, checks all three, makes sure it unpacks to the release it claims to be, and keeps
//! it beside the app's data; [`install`] checks the kept archive all over again, unpacks it, and
//! swaps the running app's bundle for it. The app then quits and starts again (Rune's
//! `Tx::relaunch`). [`replaceable`] tells whether this copy can replace itself at all. Everything
//! blocks, so the app runs it on a thread of its own.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use serde::Deserialize;
use sha2::{Digest, Sha256};

/// The archive this app takes from a release: one bundle for Intel and Apple silicon Macs.
pub const TARGET: &str = "macos-universal";
/// Where the newest release's list is. GitHub redirects it to the newest release that isn't a
/// pre-release.
pub const LIST_URL: &str = "https://github.com/st3k0/rtveli/releases/latest/download/latest.json";
/// Where a person can download the newest release themselves.
pub const RELEASES_PAGE: &str = "https://github.com/st3k0/rtveli/releases/latest";
/// Reads the list from somewhere else, to try an update against a list served locally.
pub const URL_VAR: &str = "RTVELI_UPDATE_URL";
/// The key releases are signed with: base64 of its raw 32 bytes. How it was made, where its
/// private half is kept and how to replace it: docs/releasing.md.
pub const PUBLIC_KEY: &str = "REMAHpwTZI8CuNh30Rt1PHS4Cq7WmdL8EcFcgHoyRwM=";

/// The bundle at the top of a release's archive.
const APP: &str = "Rtveli.app";
/// How long connecting may take, and a whole download.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// More than any release will be; a download that grows past it is cut off.
const MAX_DOWNLOAD: u64 = 500 * 1024 * 1024;

/// Why Rtveli couldn't update itself, in the person's words.
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("Couldn't download the update: {0}")]
    Download(String),
    #[error("The list of Rtveli's releases didn't make sense: {0}")]
    List(String),
    #[error("This copy of Rtveli has a version, “{0}”, that updates can't be compared with.")]
    Version(String),
    #[error("The update isn't on a secure (https) address, so it wasn't downloaded: {0}")]
    Insecure(String),
    #[error("The download wasn't the size the release says, so it wasn't installed.")]
    Size,
    #[error("The download didn't match the release's checksum, so it wasn't installed.")]
    Checksum,
    #[error("The download isn't signed with Rtveli's release key, so it wasn't installed.")]
    Signature,
    #[error("The download isn't a Rtveli release, so it wasn't installed: {0}")]
    Archive(String),
    #[error("The download holds Rtveli {found}, not {expected}, so it wasn't installed.")]
    Mismatch { expected: String, found: String },
    #[error("Couldn't unpack the update in {0}: {1}")]
    Stage(String, String),
    #[error(
        "Rtveli can't replace itself in {0}. Download the new version from https://github.com/st3k0/rtveli/releases/latest."
    )]
    CantReplace(String),
    #[error("Couldn't put the new version in place: {0}")]
    Install(String),
    #[error("Couldn't read the downloaded update: {0}")]
    Read(String),
}

/// A release newer than this copy, as its list describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// Without a leading `v`: `0.2.0`.
    pub version: String,
    /// When it was published, as the list says (RFC 3339), if it does.
    pub date: Option<String>,
    /// What changed, in Markdown.
    pub notes: String,
    /// Where this computer's archive is, and what it must be.
    pub url: String,
    pub size: u64,
    /// Lowercase or uppercase hex.
    pub sha256: String,
    /// Base64 of a raw 64-byte Ed25519 signature over the archive's bytes.
    pub signature: String,
}

/// A release downloaded and checked, its archive kept for [`install`], which checks it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Staged {
    /// The archive, as downloaded.
    pub archive: PathBuf,
    /// What it must be: its size, checksum and signature, and its version.
    pub release: Release,
}

#[derive(Deserialize)]
struct List {
    version: String,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    targets: HashMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct Target {
    url: String,
    size: u64,
    sha256: String,
    signature: String,
}

/// Where the release list is read from: [`LIST_URL`], unless `RTVELI_UPDATE_URL` says otherwise.
pub fn list_url() -> String {
    list_url_from(std::env::var(URL_VAR).ok())
}

fn list_url_from(var: Option<String>) -> String {
    var.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).unwrap_or_else(|| LIST_URL.to_string())
}

/// The newest release, when it's newer than `current` (this copy's version); `None` when this
/// copy is up to date, or the newest release has nothing for this computer. Pre-releases are never
/// offered. `fetch` gets what's at an address: [`get`], or a stand-in in tests.
pub fn check(fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>, current: &str) -> Result<Option<Release>, UpdateError> {
    check_at(fetch, &list_url(), current)
}

fn check_at(
    fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    list_url: &str,
    current: &str,
) -> Result<Option<Release>, UpdateError> {
    let running = version(current).ok_or_else(|| UpdateError::Version(current.to_string()))?;
    let local = local_allowed(list_url);
    if !secure(list_url, local) {
        return Err(UpdateError::Insecure(list_url.to_string()));
    }
    let list: List = serde_json::from_slice(&fetch(list_url).map_err(UpdateError::Download)?)
        .map_err(|e| UpdateError::List(e.to_string()))?;
    let newest =
        version(&list.version).ok_or_else(|| UpdateError::List(format!("“{}” isn't a version", list.version)))?;
    if !newest.pre.is_empty() {
        tracing::debug!(version = %newest, "the newest release is a pre-release; not offered");
        return Ok(None);
    }
    if newest.cmp_precedence(&running) != Ordering::Greater {
        tracing::debug!(newest = %newest, running = %running, "Rtveli is up to date");
        return Ok(None);
    }
    // A release without a Mac build is no reason to stop checking for the next one.
    let Some(target) = list.targets.get(TARGET) else {
        tracing::warn!(version = %newest, "the newest release has nothing for {TARGET}");
        return Ok(None);
    };
    let target: Target =
        serde_json::from_value(target.clone()).map_err(|e| UpdateError::List(format!("its {TARGET} archive: {e}")))?;
    if !secure(&target.url, local) {
        return Err(UpdateError::Insecure(target.url));
    }
    Ok(Some(Release {
        version: newest.to_string(),
        date: list.date,
        notes: list.notes,
        url: target.url,
        size: target.size,
        sha256: target.sha256,
        signature: target.signature,
    }))
}

fn version(text: &str) -> Option<semver::Version> {
    let text = text.trim();
    semver::Version::parse(text.strip_prefix('v').unwrap_or(text)).ok()
}

/// Download `release`'s archive and check its size, checksum and signature; then unpack it into a
/// folder under `staging` (which is created if missing) to make sure it's the release it claims to
/// be, and keep only the archive there. The caller owns `staging`: [`tidy`] removes it whole.
pub fn download(
    fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    release: &Release,
    staging: &Path,
) -> Result<Staged, UpdateError> {
    download_with(fetch, release, staging, PUBLIC_KEY, local_allowed(&list_url()))
}

fn download_with(
    fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    release: &Release,
    staging: &Path,
    key: &str,
    local: bool,
) -> Result<Staged, UpdateError> {
    if !secure(&release.url, local) {
        return Err(UpdateError::Insecure(release.url.clone()));
    }
    let archive = fetch(&release.url).map_err(UpdateError::Download)?;
    check_archive(&archive, release, key)?;
    // Unpacked once now, so an archive that isn't the release fails here rather than at Restart;
    // the copy goes when `unpacked` does.
    let unpacked = unpack(&archive, staging, &release.version)?;
    drop(unpacked);
    let fail = |e: io::Error| UpdateError::Stage(staging.display().to_string(), e.to_string());
    let path = staging.join(format!("Rtveli-{}.tar.gz", release.version));
    fs::write(&path, &archive).map_err(fail)?;
    Ok(Staged { archive: path, release: release.clone() })
}

/// Check `archive`'s size, checksum and signature against `release`.
fn check_archive(archive: &[u8], release: &Release, key: &str) -> Result<(), UpdateError> {
    if archive.len() as u64 != release.size {
        return Err(UpdateError::Size);
    }
    let digest: String = Sha256::digest(archive).iter().map(|b| format!("{b:02x}")).collect();
    if !digest.eq_ignore_ascii_case(release.sha256.trim()) {
        return Err(UpdateError::Checksum);
    }
    verify(archive, &release.signature, key)
}

/// Check `signature` (base64) over `archive` with `key` (base64 of a raw Ed25519 public key).
fn verify(archive: &[u8], signature: &str, key: &str) -> Result<(), UpdateError> {
    // `base64` on Linux wraps its output at 76 columns; a signature's 88 characters take two lines.
    let decode = |text: &str| {
        let text: String = text.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        base64::engine::general_purpose::STANDARD.decode(text).ok()
    };
    let key = decode(key).ok_or(UpdateError::Signature)?;
    let signature = decode(signature).ok_or(UpdateError::Signature)?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(archive, &signature)
        .map_err(|_| UpdateError::Signature)
}

/// An archive unpacked into a folder of its own, removed when this goes.
struct Unpacked {
    dir: tempfile::TempDir,
}

impl Unpacked {
    /// The unpacked `Rtveli.app`.
    fn app(&self) -> PathBuf {
        self.dir.path().join(APP)
    }
}

/// Unpack a checked archive into a new folder under `staging`, and make sure it's the release it
/// claims to be.
fn unpack(archive: &[u8], staging: &Path, version: &str) -> Result<Unpacked, UpdateError> {
    // Every entry is looked at before any is written, so a bad archive writes nothing.
    look_over(archive)?;
    let fail = |e: io::Error| UpdateError::Stage(staging.display().to_string(), e.to_string());
    fs::create_dir_all(staging).map_err(fail)?;
    let dir = tempfile::Builder::new().prefix("update-").tempdir_in(staging).map_err(fail)?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    // Keeps each file's read and run bits; drops set-id bits and anyone else's write.
    tar.set_mask(0o022);
    for entry in tar.entries().map_err(fail)? {
        let mut entry = entry.map_err(fail)?;
        if apple_double(&entry.path().map_err(fail)?) {
            continue;
        }
        if !entry.unpack_in(dir.path()).map_err(fail)? {
            return Err(UpdateError::Archive("it holds a file outside its folder".into()));
        }
    }
    let app = dir.path().join(APP);
    if !app.join("Contents").join("MacOS").join("rtveli").is_file() {
        return Err(UpdateError::Archive("it has no Contents/MacOS/rtveli".into()));
    }
    let plist = fs::read_to_string(app.join("Contents").join("Info.plist"))
        .map_err(|_| UpdateError::Archive("it has no Contents/Info.plist".into()))?;
    let found =
        bundle_version(&plist).ok_or_else(|| UpdateError::Archive("its Info.plist doesn't give its version".into()))?;
    // A signed archive of an older release mustn't pass for a newer one.
    if found != version {
        return Err(UpdateError::Mismatch { expected: version.to_string(), found: found.to_string() });
    }
    Ok(Unpacked { dir })
}

/// Refuse an archive holding anything but files and folders inside `Rtveli.app`. Links are refused
/// too: the app holds none, and one pointing out of the bundle would let a later entry write there.
fn look_over(archive: &[u8]) -> Result<(), UpdateError> {
    let unreadable = |_| UpdateError::Archive("it isn't a readable .tar.gz".into());
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    let mut holds_app = false;
    for entry in tar.entries().map_err(unreadable)? {
        let entry = entry.map_err(unreadable)?;
        let path = entry.path().map_err(unreadable)?.into_owned();
        if apple_double(&path) {
            continue;
        }
        let shown = path.display();
        let mut parts = Vec::new();
        for part in path.components() {
            match part {
                Component::CurDir => {}
                Component::Normal(name) => parts.push(name),
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(UpdateError::Archive(format!("“{shown}” would be written outside its folder")));
                }
            }
        }
        if parts.first() != Some(&OsStr::new(APP)) {
            return Err(UpdateError::Archive(format!("it holds “{shown}”, outside {APP}")));
        }
        let kind = entry.header().entry_type();
        if kind.is_symlink() || kind.is_hard_link() {
            return Err(UpdateError::Archive(format!("it holds a link, “{shown}”")));
        }
        if !kind.is_file() && !kind.is_dir() {
            return Err(UpdateError::Archive(format!("“{shown}” isn't a file or a folder")));
        }
        holds_app = true;
    }
    if !holds_app {
        return Err(UpdateError::Archive(format!("it doesn't hold {APP}")));
    }
    Ok(())
}

/// The `._name` files macOS's `tar` adds for a file's extended attributes. They aren't part of
/// the app, so they're left out.
fn apple_double(path: &Path) -> bool {
    path.file_name().and_then(OsStr::to_str).is_some_and(|name| name.starts_with("._"))
}

/// `CFBundleShortVersionString` from an XML `Info.plist`.
fn bundle_version(plist: &str) -> Option<&str> {
    let after = plist.split_once("<key>CFBundleShortVersionString</key>")?.1;
    let value = after.trim_start().strip_prefix("<string>")?.split_once("</string>")?.0.trim();
    (!value.is_empty()).then_some(value)
}

/// An address it's safe to download from: https, or plain http to this computer when the list
/// itself was moved there with `RTVELI_UPDATE_URL`.
fn secure(url: &str, local: bool) -> bool {
    url.starts_with("https://") || (local && loopback(url))
}

/// The list was moved with `RTVELI_UPDATE_URL`, so plain http to this computer is allowed.
fn local_allowed(list_url: &str) -> bool {
    list_url != LIST_URL
}

/// `http://` to this computer only: `localhost`, `127.0.0.1` or `[::1]`, with any port.
fn loopback(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // `http://localhost@example.com` goes to example.com.
    if authority.contains('@') {
        return false;
    }
    if let Some(port) = authority.strip_prefix("[::1]") {
        return port.is_empty() || port.starts_with(':');
    }
    matches!(authority.split(':').next(), Some("localhost" | "127.0.0.1"))
}

/// What's at an address, for [`check`] and [`download`]: https only (redirects too), except plain
/// http to this computer, which they allow only when the list was moved there.
pub fn get(url: &str) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(!loopback(url))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(DOWNLOAD_TIMEOUT))
        .build()
        .into();
    let response = agent.get(url).header("User-Agent", "rtveli").call().map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    response.into_body().into_reader().take(MAX_DOWNLOAD).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// The app bundle a program is in: `/Applications/Rtveli.app/Contents/MacOS/rtveli` →
/// `/Applications/Rtveli.app`. `None` when it isn't in one (a build run with `cargo run`).
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let fits = macos.file_name() == Some(OsStr::new("MacOS"))
        && contents.file_name() == Some(OsStr::new("Contents"))
        && bundle.extension() == Some(OsStr::new("app"));
    fits.then(|| bundle.to_path_buf())
}

/// The bundle this program runs from, on a Mac; `None` elsewhere, or when it isn't in one.
pub fn this_bundle() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    bundle_of(&std::env::current_exe().ok()?)
}

/// `<bundle>.old`, `<bundle>.new`: beside the bundle, on its disk, so a rename moves them.
fn beside(bundle: &Path, suffix: &str) -> PathBuf {
    let mut name = bundle.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    bundle.with_file_name(name)
}

/// Replace `bundle` with the staged release. Its kept archive is read back and checked again
/// (size, checksum, signature, and the version inside), since hours may pass between download
/// and install, then unpacked afresh beside it. The running app is moved aside to `<bundle>.old`,
/// not deleted: it keeps running, and [`tidy`] removes it on the next start. If the new one can't
/// be put in place, the old one goes back; the archive stays either way, to try again.
pub fn install(staged: &Staged, bundle: &Path) -> Result<(), UpdateError> {
    install_with(staged, bundle, PUBLIC_KEY)
}

fn install_with(staged: &Staged, bundle: &Path, key: &str) -> Result<(), UpdateError> {
    let archive = fs::read(&staged.archive).map_err(|e| UpdateError::Read(e.to_string()))?;
    check_archive(&archive, &staged.release, key)?;
    let staging = staged.archive.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let unpacked = unpack(&archive, staging, &staged.release.version)?;
    let folder = bundle.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let fail = |e: io::Error| match e.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            UpdateError::CantReplace(folder.display().to_string())
        }
        _ => UpdateError::Install(e.to_string()),
    };
    let incoming = beside(bundle, ".new");
    let old = beside(bundle, ".old");
    remove_any(&incoming).map_err(fail)?;
    // First onto the bundle's disk, so the swap is two renames.
    match fs::rename(unpacked.app(), &incoming) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            if let Err(e) = copy_tree(&unpacked.app(), &incoming) {
                let _ = remove_any(&incoming);
                return Err(fail(e));
            }
        }
        Err(e) => return Err(fail(e)),
    }
    // What was unpacked is only a copy: on a failure it goes, and the archive stays.
    let drop_incoming = || {
        if let Err(e) = remove_any(&incoming) {
            tracing::warn!(path = %incoming.display(), "couldn't remove the unpacked update: {e}");
        }
    };
    if let Err(e) = remove_any(&old).and_then(|()| fs::rename(bundle, &old)) {
        drop_incoming();
        return Err(fail(e));
    }
    if let Err(e) = fs::rename(&incoming, bundle) {
        if let Err(back) = fs::rename(&old, bundle) {
            tracing::error!(bundle = %bundle.display(), "couldn't put the running app back: {back}");
        }
        drop_incoming();
        return Err(fail(e));
    }
    tracing::info!(version = %staged.release.version, bundle = %bundle.display(), "installed the update");
    Ok(())
}

/// Whether the app at `bundle` can replace itself: not run from where macOS put it to keep it
/// apart (App Translocation, for an app opened where it was downloaded), not from a disk image or
/// another disk, and in a folder it may write to.
pub fn replaceable(bundle: &Path) -> bool {
    let folder = bundle.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    settled(bundle) && writable(folder)
}

/// Where a bundle's path says it can't stay: translocated, or on a disk image.
fn settled(bundle: &Path) -> bool {
    let translocated = bundle.components().any(|c| c.as_os_str() == "AppTranslocation");
    !translocated && !bundle.starts_with("/Volumes")
}

/// Whether a file can be made (and removed) in `folder`, as installing makes `<bundle>.new` there.
fn writable(folder: &Path) -> bool {
    tempfile::Builder::new().prefix(".rtveli-probe-").tempfile_in(folder).is_ok()
}

/// Copy a folder of files, keeping their permissions. The staged app holds no links (they're
/// refused when it's unpacked), so none are copied as links.
fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    fs::set_permissions(to, fs::metadata(from)?.permissions())
}

fn remove_any(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
    }
}

/// On start: remove what an earlier update left, the old app beside `bundle` and the `staging`
/// folder. Nothing is reported; a failure is logged.
pub fn tidy(bundle: &Path, staging: &Path) {
    for path in [beside(bundle, ".old"), beside(bundle, ".new"), staging.to_path_buf()] {
        if let Err(e) = remove_any(&path) {
            tracing::warn!(path = %path.display(), "couldn't tidy up after an update: {e}");
        }
    }
}

#[cfg(test)]
mod tests;
