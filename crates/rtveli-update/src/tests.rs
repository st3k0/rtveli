use std::fs;
use std::path::{Path, PathBuf};

use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::*;

const ARCHIVE_URL: &str = "https://github.com/st3k0/rtveli/releases/download/v0.2.0/Rtveli.app.tar.gz";

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// A key of the tests' own, and its public half as the app holds it.
fn keys() -> (Ed25519KeyPair, String) {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
    let public = b64(pair.public_key().as_ref());
    (pair, public)
}

fn plist(version: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n\
         \t<key>CFBundleName</key>\n\t<string>Rtveli</string>\n\
         \t<key>CFBundleShortVersionString</key>\n\t<string>{version}</string>\n</dict>\n</plist>\n"
    )
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

/// A bundle laid out as a release's: its program, its Info.plist and a resource.
fn fake_app(dir: &Path, version: &str) -> PathBuf {
    let app = dir.join("Rtveli.app");
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::create_dir_all(app.join("Contents/Resources")).unwrap();
    fs::write(app.join("Contents/Info.plist"), plist(version)).unwrap();
    fs::write(app.join("Contents/MacOS/rtveli"), format!("#!/bin/sh\necho {version}\n")).unwrap();
    fs::write(app.join("Contents/Resources/Rtveli.icns"), b"icon").unwrap();
    #[cfg(unix)]
    set_mode(&app.join("Contents/MacOS/rtveli"), 0o755);
    app
}

type Tar<'a> = tar::Builder<flate2::write::GzEncoder<&'a mut Vec<u8>>>;

fn tgz(build: impl FnOnce(&mut Tar<'_>)) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(&mut bytes, flate2::Compression::fast()));
        build(&mut tar);
        tar.into_inner().unwrap().finish().unwrap();
    }
    bytes
}

/// What the release workflow makes: `tar -czf … -C dir Rtveli.app`.
fn release_archive(version: &str) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let app = fake_app(dir.path(), version);
    tgz(|tar| tar.append_dir_all("Rtveli.app", &app).unwrap())
}

/// An entry written byte for byte, as a hostile archive could: no checks on its name or link.
fn raw_entry(tar: &mut Tar<'_>, name: &str, kind: tar::EntryType, link: &str, data: &[u8]) {
    let mut header = tar::Header::new_old();
    header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
    header.as_old_mut().linkname[..link.len()].copy_from_slice(link.as_bytes());
    header.set_entry_type(kind);
    header.set_size(data.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append(&header, data).unwrap();
}

/// A release that checks out for `archive`, signed with `pair`.
fn release_for(archive: &[u8], version: &str, pair: &Ed25519KeyPair) -> Release {
    Release {
        version: version.into(),
        date: None,
        notes: String::new(),
        url: ARCHIVE_URL.into(),
        size: archive.len() as u64,
        sha256: Sha256::digest(archive).iter().map(|b| format!("{b:02x}")).collect(),
        signature: b64(pair.sign(archive).as_ref()),
    }
}

fn list(version: &str, url: &str) -> Value {
    json!({
        "version": version,
        "date": "2026-12-01T10:00:00Z",
        "notes": "## Fixed\n- Ada's replies no longer stall.",
        "targets": { TARGET: { "url": url, "size": 12345, "sha256": "ab".repeat(32), "signature": "c2ln" } }
    })
}

fn serving(at: &str, body: Value) -> impl Fn(&str) -> Result<Vec<u8>, String> {
    let at = at.to_string();
    move |url: &str| if url == at { Ok(body.to_string().into_bytes()) } else { Err(format!("nothing at {url}")) }
}

fn archive_at(archive: Vec<u8>) -> impl Fn(&str) -> Result<Vec<u8>, String> {
    move |url: &str| if url == ARCHIVE_URL { Ok(archive.clone()) } else { Err(format!("nothing at {url}")) }
}

fn checked(version: &str, current: &str) -> Option<Release> {
    check_at(&serving(LIST_URL, list(version, ARCHIVE_URL)), LIST_URL, current).unwrap()
}

#[test]
fn only_a_strictly_newer_release_is_offered() {
    let newer = checked("0.2.0", "0.1.9").unwrap();
    assert_eq!(
        newer,
        Release {
            version: "0.2.0".into(),
            date: Some("2026-12-01T10:00:00Z".into()),
            notes: "## Fixed\n- Ada's replies no longer stall.".into(),
            url: ARCHIVE_URL.into(),
            size: 12345,
            sha256: "ab".repeat(32),
            signature: "c2ln".into(),
        }
    );
    assert_eq!(checked("v0.10.0", "0.9.0").map(|r| r.version), Some("0.10.0".into()), "compared as versions");
    assert_eq!(checked("0.2.0", "0.2.0"), None, "the same version");
    assert_eq!(checked("0.2.0+build.7", "0.2.0"), None, "build metadata isn't a new version");
    assert_eq!(checked("0.1.0", "0.2.0"), None, "an older one");
}

#[test]
fn a_pre_release_is_never_offered_but_its_release_is() {
    assert_eq!(checked("0.3.0-beta.1", "0.2.0"), None);
    assert_eq!(checked("0.3.0", "0.3.0-beta.1").map(|r| r.version), Some("0.3.0".into()));
}

#[test]
fn a_version_that_isnt_one_is_an_error() {
    let fetch = serving(LIST_URL, list("soon", ARCHIVE_URL));
    assert!(check_at(&fetch, LIST_URL, "0.1.0").unwrap_err().to_string().contains("“soon” isn't a version"));
    let fetch = serving(LIST_URL, list("0.2.0", ARCHIVE_URL));
    assert!(matches!(check_at(&fetch, LIST_URL, "dev"), Err(UpdateError::Version(v)) if v == "dev"));
}

#[test]
fn a_release_without_this_computers_archive_offers_nothing() {
    let mut body = list("0.2.0", ARCHIVE_URL);
    body["targets"] = json!({ "linux-x64": { "url": ARCHIVE_URL, "size": 1, "sha256": "00", "signature": "" } });
    assert_eq!(check_at(&serving(LIST_URL, body), LIST_URL, "0.1.0").unwrap(), None);
    let mut broken = list("0.2.0", ARCHIVE_URL);
    broken["targets"][TARGET]["size"] = json!("big");
    let error = check_at(&serving(LIST_URL, broken), LIST_URL, "0.1.0").unwrap_err().to_string();
    assert!(
        error.starts_with("The list of Rtveli's releases didn't make sense: its macos-universal archive"),
        "{error}"
    );
}

#[test]
fn a_list_or_archive_off_https_is_refused() {
    let plain_archive = "http://github.com/st3k0/rtveli/releases/download/v0.2.0/Rtveli.app.tar.gz";
    let error = check_at(&serving(LIST_URL, list("0.2.0", plain_archive)), LIST_URL, "0.1.0").unwrap_err();
    assert!(matches!(&error, UpdateError::Insecure(url) if url == plain_archive), "{error}");
    assert!(error.to_string().starts_with("The update isn't on a secure (https) address"));

    let plain_list = "http://example.com/latest.json";
    let error = check_at(&serving(plain_list, list("0.2.0", ARCHIVE_URL)), plain_list, "0.1.0").unwrap_err();
    assert!(matches!(error, UpdateError::Insecure(url) if url == plain_list));

    // Even a list moved to this computer can't send the download to plain http elsewhere.
    let local_list = "http://127.0.0.1:8123/latest.json";
    let error = check_at(&serving(local_list, list("0.2.0", plain_archive)), local_list, "0.1.0").unwrap_err();
    assert!(matches!(error, UpdateError::Insecure(_)));

    let (pair, key) = keys();
    let archive = release_archive("0.2.0");
    let release = Release { url: plain_archive.into(), ..release_for(&archive, "0.2.0", &pair) };
    let staging = tempfile::tempdir().unwrap();
    let error = download_with(&archive_at(archive), &release, staging.path(), &key, false).unwrap_err();
    assert!(matches!(error, UpdateError::Insecure(_)));
}

#[test]
fn plain_http_is_allowed_only_to_this_computer_and_only_when_the_list_is_moved() {
    let local_list = "http://127.0.0.1:8123/latest.json";
    let local_archive = "http://localhost:8123/Rtveli.app.tar.gz";
    let release = check_at(&serving(local_list, list("0.2.0", local_archive)), local_list, "0.1.0").unwrap();
    assert_eq!(release.map(|r| r.url), Some(local_archive.into()));

    assert!(secure("https://example.com/x", false));
    assert!(secure("http://[::1]:9000/x", true));
    assert!(secure("http://localhost/x", true));
    assert!(!secure("http://localhost/x", false), "not with the real list");
    assert!(!secure("http://localhost.example.com/x", true));
    assert!(!secure("http://localhost@example.com/x", true));
    assert!(!secure("http://127.0.0.1.example.com/x", true));
    assert!(!secure("ftp://localhost/x", true));

    assert!(!local_allowed(LIST_URL));
    assert!(local_allowed(local_list));
}

#[test]
fn the_list_can_be_moved_with_an_environment_variable() {
    assert_eq!(list_url_from(None), LIST_URL);
    assert_eq!(list_url_from(Some("  ".into())), LIST_URL);
    assert_eq!(list_url_from(Some("http://127.0.0.1:8123/latest.json\n".into())), "http://127.0.0.1:8123/latest.json");
}

#[test]
fn a_checked_release_keeps_only_its_archive() {
    let (pair, key) = keys();
    let archive = release_archive("0.2.0");
    let release = release_for(&archive, "0.2.0", &pair);
    let staging = tempfile::tempdir().unwrap();
    let staging = staging.path().join("updates");
    let staged = download_with(&archive_at(archive.clone()), &release, &staging, &key, false).unwrap();
    assert_eq!(staged.release, release);
    assert!(staged.archive.starts_with(&staging), "{}", staged.archive.display());
    assert_eq!(fs::read(&staged.archive).unwrap(), archive);
    let left: Vec<_> = fs::read_dir(&staging).unwrap().map(|e| e.unwrap().path()).collect();
    assert_eq!(left, std::slice::from_ref(&staged.archive), "the copy unpacked to check it is gone");
}

/// Nothing under `staging` at all: not even an empty folder for the update.
fn untouched(staging: &Path) -> bool {
    !staging.exists() || fs::read_dir(staging).unwrap().next().is_none()
}

#[test]
fn a_download_that_doesnt_check_out_is_refused_before_anything_is_unpacked() {
    let (pair, key) = keys();
    let archive = release_archive("0.2.0");
    let good = release_for(&archive, "0.2.0", &pair);
    let staging = tempfile::tempdir().unwrap();
    let try_with = |release: Release| {
        download_with(&archive_at(archive.clone()), &release, staging.path(), &key, false).unwrap_err()
    };

    let error = try_with(Release { size: good.size + 1, ..good.clone() });
    assert!(matches!(error, UpdateError::Size));
    assert_eq!(error.to_string(), "The download wasn't the size the release says, so it wasn't installed.");

    let error = try_with(Release { sha256: "00".repeat(32), ..good.clone() });
    assert_eq!(error.to_string(), "The download didn't match the release's checksum, so it wasn't installed.");

    let (other, _) = keys();
    let error = try_with(Release { signature: b64(other.sign(&archive).as_ref()), ..good.clone() });
    assert_eq!(error.to_string(), "The download isn't signed with Rtveli's release key, so it wasn't installed.");
    assert!(matches!(try_with(Release { signature: "not base64!".into(), ..good.clone() }), UpdateError::Signature));
    assert!(matches!(try_with(Release { signature: String::new(), ..good.clone() }), UpdateError::Signature));

    let error = download_with(&|_: &str| Err("offline".into()), &good, staging.path(), &key, false).unwrap_err();
    assert_eq!(error.to_string(), "Couldn't download the update: offline");

    assert!(untouched(staging.path()), "nothing was unpacked");
}

#[test]
fn a_signature_split_over_lines_still_checks() {
    let (pair, key) = keys();
    let archive = release_archive("0.2.0");
    let mut release = release_for(&archive, "0.2.0", &pair);
    release.signature = format!("{}\n{}\n", &release.signature[..76], &release.signature[76..]);
    let staging = tempfile::tempdir().unwrap();
    assert!(download_with(&archive_at(archive), &release, staging.path(), &key, false).is_ok());
}

#[test]
fn signatures_made_with_openssl_check_out() {
    // Made with `openssl genpkey -algorithm ed25519` and `openssl pkeyutl -sign -rawin`, as the
    // release workflow signs; the key is the last 32 bytes of `openssl pkey -pubout -outform DER`.
    let key = "fJkaB0OfNF/QI3yEVnKJnZKtMaJXiZ6tK3scfA7u2XM=";
    let signature = "9BCiE4Ln4mYH71Ef7RYPzC0QXGzSuh+z9P1/xOakHPCd9Gcjdqj1i2sWCislrpMlLiK7SXc4UmZ4I4SJm8HiBA==";
    assert!(verify(b"Rtveli 0.2.0", signature, key).is_ok());
    assert!(verify(b"Rtveli 0.1.0", signature, key).is_err());
    assert!(verify(b"Rtveli 0.2.0", signature, PUBLIC_KEY).is_err(), "not with the release key");
    assert_eq!(base64::engine::general_purpose::STANDARD.decode(PUBLIC_KEY).unwrap().len(), 32);
}

/// Sign `archive` and try to stage it; the error, and whether anything was left.
fn staging_fails(archive: Vec<u8>, version: &str) -> (String, bool) {
    let (pair, key) = keys();
    let release = release_for(&archive, version, &pair);
    let staging = tempfile::tempdir().unwrap();
    let error = download_with(&archive_at(archive), &release, staging.path(), &key, false).unwrap_err().to_string();
    (error, untouched(staging.path()))
}

#[test]
fn an_archive_reaching_outside_its_folder_is_refused() {
    let with = |name: &'static str, kind: tar::EntryType, link: &'static str| {
        tgz(move |tar| {
            raw_entry(tar, "Rtveli.app/Contents/Info.plist", tar::EntryType::Regular, "", plist("0.2.0").as_bytes());
            raw_entry(tar, name, kind, link, b"x");
        })
    };
    let cases = [
        (with("../evil", tar::EntryType::Regular, ""), "“../evil” would be written outside its folder"),
        (with("/tmp/evil", tar::EntryType::Regular, ""), "“/tmp/evil” would be written outside its folder"),
        (
            with("Rtveli.app/../../evil", tar::EntryType::Regular, ""),
            "“Rtveli.app/../../evil” would be written outside its folder",
        ),
        (with("Rtveli.app/Contents/x", tar::EntryType::Symlink, "/etc"), "it holds a link, “Rtveli.app/Contents/x”"),
        (with("Rtveli.app/Contents/y", tar::EntryType::Link, "../../z"), "it holds a link, “Rtveli.app/Contents/y”"),
        (with("Rtveli.app/fifo", tar::EntryType::Fifo, ""), "“Rtveli.app/fifo” isn't a file or a folder"),
    ];
    for (archive, why) in cases {
        let (error, untouched) = staging_fails(archive, "0.2.0");
        assert_eq!(error, format!("The download isn't a Rtveli release, so it wasn't installed: {why}"));
        assert!(untouched, "{why}: nothing was written");
    }
}

#[test]
fn an_archive_not_holding_rtveli_app_is_refused() {
    let other = tgz(|tar| raw_entry(tar, "Other.app/Contents/Info.plist", tar::EntryType::Regular, "", b"x"));
    assert!(staging_fails(other, "0.2.0").0.ends_with("it holds “Other.app/Contents/Info.plist”, outside Rtveli.app"));

    let extra = {
        let dir = tempfile::tempdir().unwrap();
        let app = fake_app(dir.path(), "0.2.0");
        tgz(|tar| {
            tar.append_dir_all("Rtveli.app", &app).unwrap();
            raw_entry(tar, "README.txt", tar::EntryType::Regular, "", b"x");
        })
    };
    let (error, untouched) = staging_fails(extra, "0.2.0");
    assert!(error.ends_with("it holds “README.txt”, outside Rtveli.app"), "{error}");
    assert!(untouched);

    assert!(staging_fails(tgz(|_| {}), "0.2.0").0.ends_with("it doesn't hold Rtveli.app"));
    assert!(staging_fails(b"not an archive".to_vec(), "0.2.0").0.ends_with("it isn't a readable .tar.gz"));

    let no_program = tgz(|tar| {
        raw_entry(tar, "Rtveli.app/Contents/Info.plist", tar::EntryType::Regular, "", plist("0.2.0").as_bytes())
    });
    let (error, untouched) = staging_fails(no_program, "0.2.0");
    assert!(error.ends_with("it has no Contents/MacOS/rtveli"), "{error}");
    assert!(untouched, "the half-unpacked folder is removed");
}

#[test]
fn an_older_signed_release_cant_pass_for_a_newer_one() {
    let (error, untouched) = staging_fails(release_archive("0.1.0"), "0.2.0");
    assert_eq!(error, "The download holds Rtveli 0.1.0, not 0.2.0, so it wasn't installed.");
    assert!(untouched);
}

#[test]
fn files_macos_tar_adds_for_attributes_are_left_out() {
    let (pair, key) = keys();
    let dir = tempfile::tempdir().unwrap();
    let app = fake_app(dir.path(), "0.2.0");
    let archive = tgz(|tar| {
        raw_entry(tar, "._Rtveli.app", tar::EntryType::Regular, "", b"attributes");
        tar.append_dir_all("Rtveli.app", &app).unwrap();
        raw_entry(tar, "Rtveli.app/Contents/._Info.plist", tar::EntryType::Regular, "", b"attributes");
    });
    let release = release_for(&archive, "0.2.0", &pair);
    let staging = tempfile::tempdir().unwrap();
    let staged = download_with(&archive_at(archive), &release, staging.path(), &key, false).unwrap();
    let bundle = installed(dir.path());
    install_with(&staged, &bundle, &key).unwrap();
    assert_eq!(version_at(&bundle), "0.2.0");
    assert!(!bundle.join("Contents/._Info.plist").exists());
    assert!(!dir.path().join("Applications/._Rtveli.app").exists());
}

#[test]
fn the_version_is_read_from_info_plist() {
    assert_eq!(bundle_version(&plist("0.2.0")), Some("0.2.0"));
    let tight = "<dict><key>CFBundleShortVersionString</key><string> 1.4.2 </string></dict>";
    assert_eq!(bundle_version(tight), Some("1.4.2"));
    assert_eq!(bundle_version("<dict><key>CFBundleVersion</key><string>7</string></dict>"), None);
    assert_eq!(bundle_version("<key>CFBundleShortVersionString</key><integer>2</integer>"), None);
}

#[test]
fn the_bundle_is_found_around_its_program() {
    assert_eq!(
        bundle_of(Path::new("/Applications/Rtveli.app/Contents/MacOS/rtveli")),
        Some(PathBuf::from("/Applications/Rtveli.app"))
    );
    assert_eq!(
        bundle_of(Path::new("/Users/nino/Apps/Rtveli Beta.app/Contents/MacOS/rtveli")),
        Some(PathBuf::from("/Users/nino/Apps/Rtveli Beta.app"))
    );
    assert_eq!(bundle_of(Path::new("/Users/nino/rtveli/target/debug/rtveli")), None, "cargo run");
    assert_eq!(bundle_of(Path::new("/Applications/Rtveli.app/Contents/Resources/rtveli")), None);
    assert_eq!(bundle_of(Path::new("/Applications/Rtveli/Contents/MacOS/rtveli")), None);
    assert_eq!(bundle_of(Path::new("rtveli")), None);
    // The test program isn't in a bundle.
    assert_eq!(this_bundle(), None);
}

/// An installed app at `<dir>/Applications/Rtveli.app`.
fn installed(dir: &Path) -> PathBuf {
    let applications = dir.join("Applications");
    fs::create_dir_all(&applications).unwrap();
    fake_app(&applications, "0.1.0")
}

/// `version` downloaded and checked into `<dir>/staging`, with the key it's signed with.
fn staged(dir: &Path, version: &str) -> (Staged, String) {
    let (pair, key) = keys();
    let archive = release_archive(version);
    let release = release_for(&archive, version, &pair);
    let staged = download_with(&archive_at(archive), &release, &dir.join("staging"), &key, false).unwrap();
    (staged, key)
}

fn version_at(app: &Path) -> String {
    bundle_version(&fs::read_to_string(app.join("Contents/Info.plist")).unwrap()).unwrap().to_string()
}

/// Nothing left beside the bundle or in staging but the archive: no unpacked copy.
fn only_the_archive(dir: &Path, staged: &Staged) -> bool {
    let staging: Vec<_> = fs::read_dir(dir.join("staging")).unwrap().map(|e| e.unwrap().path()).collect();
    staging == std::slice::from_ref(&staged.archive) && !dir.join("Applications/Rtveli.app.new").exists()
}

#[test]
fn installing_swaps_the_app_and_keeps_the_old_one_until_tidied() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = installed(dir.path());
    let (update, key) = staged(dir.path(), "0.2.0");
    install_with(&update, &bundle, &key).unwrap();
    assert_eq!(version_at(&bundle), "0.2.0");
    #[cfg(unix)]
    assert_eq!(mode(&bundle.join("Contents/MacOS/rtveli")), 0o755, "it runs");
    assert_eq!(fs::read(bundle.join("Contents/Resources/Rtveli.icns")).unwrap(), b"icon");
    let old = dir.path().join("Applications/Rtveli.app.old");
    assert_eq!(version_at(&old), "0.1.0", "the running app is moved aside");
    assert!(only_the_archive(dir.path(), &update));

    // A second update replaces the leftover.
    let (next, key) = staged(dir.path(), "0.3.0");
    install_with(&next, &bundle, &key).unwrap();
    assert_eq!(version_at(&old), "0.2.0");

    tidy(&bundle, &dir.path().join("staging"));
    assert!(!old.exists());
    assert!(!dir.path().join("staging").exists());
    assert_eq!(version_at(&bundle), "0.3.0", "the app itself stays");
    tidy(&bundle, &dir.path().join("staging")); // and there being nothing to tidy is fine
}

#[test]
fn installing_checks_the_kept_archive_again() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = installed(dir.path());
    let (update, key) = staged(dir.path(), "0.2.0");
    // Changed on disk between download and Restart, keeping its size.
    let mut tampered = fs::read(&update.archive).unwrap();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xff;
    fs::write(&update.archive, &tampered).unwrap();
    let error = install_with(&update, &bundle, &key).unwrap_err();
    assert!(matches!(error, UpdateError::Checksum), "{error}");
    assert_eq!(version_at(&bundle), "0.1.0", "nothing swapped");
    assert!(only_the_archive(dir.path(), &update));

    fs::remove_file(&update.archive).unwrap();
    let error = install_with(&update, &bundle, &key).unwrap_err();
    assert!(error.to_string().starts_with("Couldn't read the downloaded update: "), "{error}");
    assert_eq!(version_at(&bundle), "0.1.0");
}

#[test]
fn a_failed_install_keeps_the_archive_to_try_again() {
    let dir = tempfile::tempdir().unwrap();
    let (update, key) = staged(dir.path(), "0.2.0");
    let missing = dir.path().join("Elsewhere/Rtveli.app");
    fs::create_dir_all(missing.parent().unwrap()).unwrap();
    let error = install_with(&update, &missing, &key).unwrap_err();
    assert!(error.to_string().starts_with("Couldn't put the new version in place: "), "{error}");
    assert!(update.archive.exists(), "still kept");
    assert!(!dir.path().join("Elsewhere/Rtveli.app.new").exists());
    let staging: Vec<_> = fs::read_dir(dir.path().join("staging")).unwrap().collect();
    assert_eq!(staging.len(), 1, "no unpacked copy left");
}

#[test]
fn an_app_kept_apart_or_on_a_disk_image_cant_replace_itself() {
    assert!(settled(Path::new("/Applications/Rtveli.app")));
    assert!(settled(Path::new("/Users/ada/Applications/Rtveli.app")));
    assert!(!settled(Path::new("/private/var/folders/x1/abc/T/AppTranslocation/5E1C-44A2/d/Rtveli.app")));
    assert!(!settled(Path::new("/Volumes/Rtveli 0.2.0/Rtveli.app")));
    let dir = tempfile::tempdir().unwrap();
    let bundle = installed(dir.path());
    assert!(replaceable(&bundle));
    assert_eq!(fs::read_dir(dir.path().join("Applications")).unwrap().count(), 1, "the probe is removed");
    assert!(!replaceable(&dir.path().join("Gone/Rtveli.app")), "no folder to write in");
}

#[cfg(unix)]
#[test]
fn an_app_in_a_folder_it_cant_write_cant_replace_itself() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = installed(dir.path());
    let applications = dir.path().join("Applications");
    set_mode(&applications, 0o555);
    // Root writes anywhere, so there's nothing to check.
    let as_root = fs::write(applications.join("probe"), b"").is_ok();
    let can = replaceable(&bundle);
    set_mode(&applications, 0o755);
    assert!(as_root || !can);
}

#[cfg(unix)]
#[test]
fn an_app_in_a_folder_it_cant_write_says_to_download_the_update() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = installed(dir.path());
    let (update, key) = staged(dir.path(), "0.2.0");
    let applications = dir.path().join("Applications");
    set_mode(&applications, 0o555);
    // Root writes anywhere, so there's nothing to check.
    let as_root = fs::write(applications.join("probe"), b"").is_ok();
    let result = install_with(&update, &bundle, &key);
    set_mode(&applications, 0o755);
    if as_root {
        return;
    }
    assert_eq!(
        result.unwrap_err().to_string(),
        format!(
            "Rtveli can't replace itself in {}. Download the new version from https://github.com/st3k0/rtveli/releases/latest.",
            applications.display()
        )
    );
    assert_eq!(version_at(&bundle), "0.1.0");
    assert!(update.archive.exists());
}

#[cfg(unix)]
#[test]
fn an_update_copied_from_another_disk_keeps_its_permissions() {
    let dir = tempfile::tempdir().unwrap();
    let app = fake_app(dir.path(), "0.2.0");
    let copy = dir.path().join("Rtveli.app.new");
    copy_tree(&app, &copy).unwrap();
    assert_eq!(mode(&copy.join("Contents/MacOS/rtveli")), 0o755);
    assert_eq!(fs::read(copy.join("Contents/Resources/Rtveli.icns")).unwrap(), b"icon");
    assert_eq!(fs::read_to_string(copy.join("Contents/Info.plist")).unwrap(), plist("0.2.0"));
}
