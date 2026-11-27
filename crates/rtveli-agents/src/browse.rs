//! Browse (<https://opencode.ai/product/browse>): an MCP server, started as `browse mcp`, that
//! lets an agent use the person's own browser through a browser extension. Rtveli finds the
//! program and hands it to the agents allowed to browse, and sets it up when asked: it downloads
//! Browse's release itself, checks it against the release's checksum, puts it where Browse's own
//! installer would (so Browse updates itself), and lets `browse install` connect the extension.
//! No script from the internet runs.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::checkup::{Ran, System};
use crate::launch::McpServer;

/// Where Browse's releases are described: each computer's archive, its size and checksum.
pub const RELEASES: &str = "https://anoma.ly/release/browse/cli/stable.json";
/// Where a release's paths point.
const ORIGIN: &str = "https://anoma.ly";
/// How long a download may take.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);

/// Why Browse couldn't be set up, in the person's words.
#[derive(Debug, thiserror::Error)]
pub enum BrowseError {
    #[error("Browse doesn't support this computer ({0}).")]
    Unsupported(String),
    #[error("Couldn't download Browse: {0}")]
    Download(String),
    #[error("Browse's release list didn't make sense: {0}")]
    Manifest(String),
    #[error("The download didn't match Browse's checksum, so it wasn't installed.")]
    Checksum,
    #[error("The download wasn't the size Browse's release says, so it wasn't installed.")]
    Size,
    #[error("Browse's download didn't hold its program.")]
    Archive,
    #[error("Couldn't put Browse in {0}: {1}")]
    Write(String, String),
    #[error("Browse didn't finish setting up: {0}")]
    Setup(String),
}

/// What installing put where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub program: PathBuf,
    pub version: String,
}

/// Where Browse is, as `browse status` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowseStatus {
    pub version: Option<String>,
    /// Its browser extension is connected: agents can use it.
    pub connected: bool,
    /// The extension is in a browser but not paired: `browse install` opens its setup page with
    /// the code.
    pub unpaired: bool,
    /// What to do next, when it isn't.
    pub step: Option<String>,
}

/// The release this computer takes (`macos-arm64`, `linux-x64-musl`…), or what it is when Browse
/// has none for it.
pub fn target() -> Result<String, BrowseError> {
    target_for(std::env::consts::OS, std::env::consts::ARCH, cfg!(target_env = "musl"))
}

fn target_for(os: &str, arch: &str, musl: bool) -> Result<String, BrowseError> {
    let os_name = match os {
        "macos" => "macos",
        "linux" => "linux",
        "windows" => "windows",
        other => return Err(BrowseError::Unsupported(other.to_string())),
    };
    let arch_name = match arch {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        other => return Err(BrowseError::Unsupported(format!("{os} on {other}"))),
    };
    if os_name == "windows" && arch_name == "arm64" {
        return Err(BrowseError::Unsupported("Windows on Arm".into()));
    }
    let musl = if musl && os_name == "linux" { "-musl" } else { "" };
    Ok(format!("{os_name}-{arch_name}{musl}"))
}

/// Download Browse's release for this computer into `dir`, checked, and make it the program
/// there. `fetch` gets what's at an address (the network; a stand-in in tests).
pub fn install(fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>, dir: &Path) -> Result<Installed, BrowseError> {
    install_target(fetch, dir, &target()?)
}

fn install_target(
    fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    dir: &Path,
    target: &str,
) -> Result<Installed, BrowseError> {
    let manifest: Value = serde_json::from_slice(&fetch(RELEASES).map_err(BrowseError::Download)?)
        .map_err(|e| BrowseError::Manifest(e.to_string()))?;
    let field = |path: &str| manifest.pointer(path).and_then(Value::as_str).unwrap_or_default();
    if field("/app") != "browse" || field("/artifact") != "cli" || field("/channel") != "stable" {
        return Err(BrowseError::Manifest("it describes something other than Browse's stable release".into()));
    }
    let version = field("/release/version").to_string();
    let entry = manifest
        .pointer(&format!("/release/targets/{target}"))
        .ok_or_else(|| BrowseError::Unsupported(format!("no release for {target}")))?;
    let url =
        entry.get("url").and_then(Value::as_str).ok_or(BrowseError::Manifest("a release has no address".into()))?;
    let sha256 =
        entry.get("sha256").and_then(Value::as_str).ok_or(BrowseError::Manifest("a release has no checksum".into()))?;
    let url = if url.starts_with('/') { format!("{ORIGIN}{url}") } else { url.to_string() };
    if !url.starts_with("https://") {
        return Err(BrowseError::Manifest("a release isn't on an https address".into()));
    }
    let archive = fetch(&url).map_err(BrowseError::Download)?;
    if let Some(size) = entry.get("size").and_then(Value::as_u64)
        && archive.len() as u64 != size
    {
        return Err(BrowseError::Size);
    }
    let digest: String = Sha256::digest(&archive).iter().map(|b| format!("{b:02x}")).collect();
    if !digest.eq_ignore_ascii_case(sha256) {
        return Err(BrowseError::Checksum);
    }
    let file = format!("{PROGRAM}{}", std::env::consts::EXE_SUFFIX);
    let binary = unpack(&archive, &format!("package/bin/{file}"))?;
    let program = place(dir, &file, &binary)?;
    Ok(Installed { program, version })
}

/// The file at `inside` in a `.tgz`.
fn unpack(archive: &[u8], inside: &str) -> Result<Vec<u8>, BrowseError> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    let entries = tar.entries().map_err(|_| BrowseError::Archive)?;
    for entry in entries {
        let mut entry = entry.map_err(|_| BrowseError::Archive)?;
        let path = entry.path().map_err(|_| BrowseError::Archive)?.to_string_lossy().into_owned();
        if path.trim_start_matches("./") == inside {
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).map_err(|_| BrowseError::Archive)?;
            return Ok(bytes);
        }
    }
    Err(BrowseError::Archive)
}

/// Write the program into `dir` as `file`: beside it first, then moved into place, so a program
/// that's running keeps working until it's replaced whole.
fn place(dir: &Path, file: &str, binary: &[u8]) -> Result<PathBuf, BrowseError> {
    let fail = |e: io::Error| BrowseError::Write(dir.display().to_string(), e.to_string());
    std::fs::create_dir_all(dir).map_err(fail)?;
    let program = dir.join(file);
    let new = dir.join(format!("{file}.new"));
    std::fs::write(&new, binary).map_err(fail)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)).map_err(fail)?;
    }
    // Windows won't replace a program that's running; it can be moved aside.
    #[cfg(windows)]
    if program.exists() {
        let _ = std::fs::rename(&program, dir.join(format!("{file}.old")));
    }
    std::fs::rename(&new, &program).map_err(fail)?;
    Ok(program)
}

/// What's at an https address, for [`install`].
pub fn download(url: &str) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(DOWNLOAD_TIMEOUT)).build().into();
    let response = agent.get(url).header("User-Agent", "rtveli").call().map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    response.into_body().into_reader().take(200 * 1024 * 1024).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// Where Browse goes on this computer: where its own installer puts it.
pub fn install_dir(system: &dyn System) -> Option<PathBuf> {
    let xdg = system.env("XDG_BIN_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    xdg.or_else(|| system.home().map(|h| h.join(".local").join("bin")))
}

/// Let Browse finish setting itself up, for Rtveli's agents only: it starts its relay and opens
/// the person's browser, at the extension's store page or at its setup page with the pairing
/// code. It changes no other program's settings and no shell file, and doesn't wait.
pub fn finish_setup(system: &dyn System, program: &Path) -> Result<(), BrowseError> {
    let program = program.to_string_lossy();
    match system.run(&program, &["install", "--agent", "none", "--no-modify-path", "--no-wait"]) {
        Ran::Done { ok: true, .. } => Ok(()),
        Ran::Done { out, .. } => Err(BrowseError::Setup(last_line(&out))),
        Ran::TimedOut => Err(BrowseError::Setup("it didn't answer in time".into())),
        Ran::Missing => Err(BrowseError::Setup("its program isn't there".into())),
    }
}

/// Ask Browse where it stands (`browse status --json`, which starts nothing).
pub fn status(system: &dyn System, program: &Path) -> BrowseStatus {
    match system.run(&program.to_string_lossy(), &["status", "--json"]) {
        Ran::Done { out, .. } => status_from(&out),
        Ran::TimedOut => BrowseStatus {
            version: None,
            connected: false,
            unpaired: false,
            step: Some("Browse didn't answer in time.".into()),
        },
        Ran::Missing => BrowseStatus {
            version: None,
            connected: false,
            unpaired: false,
            step: Some("Browse isn't installed.".into()),
        },
    }
}

/// What `browse status --json` printed, as where Browse stands.
pub fn status_from(out: &str) -> BrowseStatus {
    let json = out.find('{').zip(out.rfind('}')).and_then(|(a, b)| serde_json::from_str::<Value>(&out[a..=b]).ok());
    let Some(status) = json else {
        return BrowseStatus {
            version: None,
            connected: false,
            unpaired: false,
            step: Some(format!("Browse said: {}", last_line(out))),
        };
    };
    let version = status.pointer("/setup/version").and_then(Value::as_str).map(String::from);
    let connected = status.get("connected").and_then(Value::as_bool).unwrap_or(false);
    if connected {
        return BrowseStatus { version, connected, unpaired: false, step: None };
    }
    let relay = status.pointer("/relay/running").and_then(Value::as_bool) != Some(false);
    let pairing = status.get("pairingState").and_then(Value::as_str);
    let unpaired = relay && pairing == Some("unpaired");
    let step = match pairing {
        _ if !relay => "Browse isn't running. Connect your browser to start it.",
        Some("unpaired" | "refused") => "Pair the Browse extension: connect your browser, and its page takes the code.",
        Some("paired-offline") => "Open your browser: the Browse extension connects when it's running.",
        Some("incompatible") => "Update the Browse extension in your browser, then check again.",
        _ => "Add the Browse extension to your browser, then come back.",
    };
    BrowseStatus { version, connected, unpaired, step: Some(step.to_string()) }
}

fn last_line(out: &str) -> String {
    out.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("it gave no reason").to_string()
}

/// The program, and the name its tools go by (`mcp__browse__execute`).
pub const PROGRAM: &str = "browse";
pub const NAME: &str = rtveli_model::McpServerSpec::BROWSE;
/// Where to install it and its browser extension.
pub const INSTALL_PAGE: &str = "https://opencode.ai/product/browse";

/// How long an agent waits on one of its tools. Its hand-back waits up to ten minutes for the
/// person to sign in and press Continue; Codex's own limit, a minute, would cut that short.
pub const TOOL_TIMEOUT_SECS: u64 = 11 * 60;

/// Where Browse is installed: on the PATH, or where its installer puts it. An app opened from
/// the Dock or Finder doesn't get the PATH a terminal has, so `~/.local/bin` is looked in too.
pub fn locate(system: &dyn System) -> Option<PathBuf> {
    let file = format!("{PROGRAM}{}", std::env::consts::EXE_SUFFIX);
    let on_path = system.env("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    let installed =
        [system.env("XDG_BIN_HOME").map(PathBuf::from), system.home().map(|h| h.join(".local").join("bin"))];
    on_path
        .into_iter()
        .chain(installed.into_iter().flatten())
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&file))
        .find(|path| system.exists(path))
}

/// Browse's server for an agent, from where it's installed.
pub fn server(program: PathBuf) -> McpServer {
    McpServer::Stdio { name: NAME.to_string(), command: program, args: vec!["mcp".into()], env: crate::Env::default() }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;

    use super::*;
    use crate::checkup::Ran;

    #[derive(Default)]
    struct Fake {
        env: HashMap<&'static str, String>,
        files: Vec<PathBuf>,
    }

    impl System for Fake {
        fn run(&self, _program: &str, _args: &[&str]) -> Ran {
            Ran::Missing
        }
        fn env(&self, var: &str) -> Option<String> {
            self.env.get(var).cloned()
        }
        fn exists(&self, path: &Path) -> bool {
            self.files.iter().any(|f| f == path)
        }
        fn home(&self) -> Option<PathBuf> {
            Some(PathBuf::from("/home/nino"))
        }
    }

    fn program(dir: &str) -> PathBuf {
        Path::new(dir).join(format!("{PROGRAM}{}", std::env::consts::EXE_SUFFIX))
    }

    /// A release as Browse publishes it: a `.tgz` holding `package/bin/browse`, and a manifest
    /// naming it for `target`. `size` and `sha256` can be made wrong.
    fn release(target: &str, program: &[u8], tamper: impl Fn(&mut Value)) -> (Value, Vec<u8>) {
        let mut tgz = Vec::new();
        {
            let encoder = flate2::write::GzEncoder::new(&mut tgz, flate2::Compression::fast());
            let mut tar = tar::Builder::new(encoder);
            let mut header = tar::Header::new_gnu();
            header.set_size(program.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            let file = format!("package/bin/{PROGRAM}{}", std::env::consts::EXE_SUFFIX);
            tar.append_data(&mut header, file, program).unwrap();
            tar.into_inner().unwrap().finish().unwrap();
        }
        let sha: String = Sha256::digest(&tgz).iter().map(|b| format!("{b:02x}")).collect();
        let mut manifest = serde_json::json!({
            "schema": 1, "app": "browse", "artifact": "cli", "channel": "stable",
            "release": { "version": "0.1.5", "targets": {
                target: { "url": format!("/release/browse/files/{sha}/browse.tgz"), "size": tgz.len(), "sha256": sha }
            } }
        });
        tamper(&mut manifest);
        (manifest, tgz)
    }

    fn fetching(manifest: Value, tgz: Vec<u8>) -> impl Fn(&str) -> Result<Vec<u8>, String> {
        move |url: &str| {
            if url == RELEASES {
                Ok(manifest.to_string().into_bytes())
            } else if url.starts_with("https://anoma.ly/release/browse/files/") {
                Ok(tgz.clone())
            } else {
                Err(format!("nothing at {url}"))
            }
        }
    }

    #[test]
    fn each_computer_takes_its_own_release() {
        assert_eq!(target_for("macos", "aarch64", false).unwrap(), "macos-arm64");
        assert_eq!(target_for("macos", "x86_64", false).unwrap(), "macos-x64");
        assert_eq!(target_for("windows", "x86_64", false).unwrap(), "windows-x64");
        assert_eq!(target_for("linux", "x86_64", true).unwrap(), "linux-x64-musl");
        assert_eq!(target_for("linux", "aarch64", false).unwrap(), "linux-arm64");
        assert!(target_for("windows", "aarch64", false).is_err());
        assert!(
            target_for("freebsd", "x86_64", false).unwrap_err().to_string().contains("doesn't support this computer")
        );
    }

    #[test]
    fn a_checked_release_is_installed_where_browse_would_put_itself() {
        let dir = tempfile::tempdir().unwrap();
        let (manifest, tgz) = release("macos-arm64", b"#!/bin/sh\necho browse\n", |_| {});
        let installed = install_target(&fetching(manifest, tgz), dir.path(), "macos-arm64").unwrap();
        let file = format!("{PROGRAM}{}", std::env::consts::EXE_SUFFIX);
        assert_eq!(installed, Installed { program: dir.path().join(&file), version: "0.1.5".into() });
        assert_eq!(std::fs::read(&installed.program).unwrap(), b"#!/bin/sh\necho browse\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&installed.program).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755, "it runs");
        }
        assert!(!dir.path().join(format!("{file}.new")).exists(), "nothing left beside it");
    }

    #[test]
    fn a_release_that_doesnt_check_out_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let try_with = |tamper: &dyn Fn(&mut Value), target: &str| {
            let (manifest, tgz) = release("macos-arm64", b"browse", tamper);
            install_target(&fetching(manifest, tgz), dir.path(), target).unwrap_err().to_string()
        };
        let checksum = |m: &mut Value| m["release"]["targets"]["macos-arm64"]["sha256"] = "00".repeat(32).into();
        // The address carries the real checksum; only the one checked is wrong.
        assert!(try_with(&checksum, "macos-arm64").contains("checksum"));
        let size = |m: &mut Value| m["release"]["targets"]["macos-arm64"]["size"] = 3.into();
        assert!(try_with(&size, "macos-arm64").contains("size"));
        assert!(try_with(&|_| {}, "linux-arm64").contains("no release for linux-arm64"));
        let other = |m: &mut Value| m["app"] = "something-else".into();
        assert!(try_with(&other, "macos-arm64").contains("something other than Browse"));
        let plain = |m: &mut Value| m["release"]["targets"]["macos-arm64"]["url"] = "http://anoma.ly/x.tgz".into();
        assert!(try_with(&plain, "macos-arm64").contains("https"));
        assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none(), "nothing was installed");
    }

    #[test]
    fn browse_says_where_it_stands_and_what_to_do_next() {
        let connected = r#"{"connected":true,"pairingState":"connected","setup":{"version":"0.1.5"}}"#;
        let ready = BrowseStatus { version: Some("0.1.5".into()), connected: true, unpaired: false, step: None };
        assert_eq!(status_from(connected), ready);
        let unpaired =
            r#"{"connected":false,"pairingState":"unpaired","relay":{"running":true},"setup":{"version":"0.1.5"}}"#;
        let unpaired = status_from(unpaired);
        assert!(unpaired.unpaired && unpaired.step.unwrap().starts_with("Pair the Browse extension"));
        let not_seen = r#"{"connected":false,"pairingState":"not-seen","setup":{"version":"0.1.5"}}"#;
        assert!(status_from(not_seen).step.unwrap().starts_with("Add the Browse extension"));
        let stopped = r#"{"relay":{"running":false,"endpoint":"x"},"setup":{"installed":true,"version":"0.1.5"}}"#;
        assert!(status_from(stopped).step.unwrap().starts_with("Browse isn't running"));
        assert_eq!(status_from("boom\npanic: something").step.as_deref(), Some("Browse said: panic: something"));
    }

    #[test]
    fn browse_is_found_on_the_path_or_where_its_installer_puts_it() {
        assert_eq!(locate(&Fake::default()), None);

        let local = Fake { files: vec![program("/home/nino/.local/bin")], ..Fake::default() };
        assert_eq!(locate(&local), Some(program("/home/nino/.local/bin")), "an app opened from the Dock");

        let path = std::env::join_paths(["/usr/bin", "/opt/tools"]).unwrap().into_string().unwrap();
        let both = Fake {
            env: HashMap::from([("PATH", path)]),
            files: vec![program("/home/nino/.local/bin"), program("/opt/tools")],
        };
        assert_eq!(locate(&both), Some(program("/opt/tools")), "the PATH comes first");

        let xdg = Fake {
            env: HashMap::from([("XDG_BIN_HOME", "/home/nino/bin".to_string())]),
            files: vec![program("/home/nino/bin")],
        };
        assert_eq!(locate(&xdg), Some(program("/home/nino/bin")));
    }

    #[test]
    fn agents_start_browse_as_its_mcp_server() {
        let server = server(PathBuf::from("/home/nino/.local/bin/browse"));
        assert_eq!(server.name(), "browse");
        let McpServer::Stdio { command, args, env, .. } = server else { panic!("Browse is started, not reached") };
        assert_eq!(
            (command, args, env),
            (PathBuf::from("/home/nino/.local/bin/browse"), vec!["mcp".into()], crate::Env::default())
        );
    }
}
