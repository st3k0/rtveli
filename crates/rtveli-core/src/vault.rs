//! The vault's key and sealing. Each value is sealed with AES-256-GCM under a key of 32 random
//! bytes kept in `vault.key` beside the database (owner-only), with a random nonce per value:
//! sealed = nonce (12 bytes) ‖ ciphertext ‖ tag. The seal is bound to the secret's id, so a sealed
//! value moved to another row doesn't open; a rename keeps the id. The key is made the first time
//! a value is sealed. Without the key, or with another one (a backup restored on another
//! computer), a value doesn't open, and its secret shows as unreadable: never an error that stops
//! the app.

use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use rtveli_model::{SecretId, SecretValue, Timestamp};

use crate::command::CoreError;

const KEY_LEN: usize = 32;

/// What the key file was when the vault opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    Key,
    Missing,
    /// Read, and not a key (the wrong length): set aside when a new one is made.
    Malformed,
    /// There, but it couldn't be read (permissions, I/O): never replaced.
    Unreadable,
}

pub(crate) struct Vault {
    path: PathBuf,
    key: Option<LessSafeKey>,
    found: Found,
}

impl Vault {
    /// The vault whose key is (or will be) `vault.key` in `dir`.
    pub(crate) fn open(dir: &Path) -> Vault {
        let path = dir.join(crate::paths::VAULT_KEY_FILE);
        let (key, found) = match std::fs::read(&path) {
            Ok(bytes) => {
                narrow(&path);
                match key_from(&bytes) {
                    Some(key) => (Some(key), Found::Key),
                    None => {
                        tracing::warn!(path = %path.display(), "the vault's key isn't one: secrets can't be read until set again");
                        (None, Found::Malformed)
                    }
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => (None, Found::Missing),
            Err(e) => {
                tracing::warn!(path = %path.display(), "could not read the vault's key: {e}");
                (None, Found::Unreadable)
            }
        };
        Vault { path, key, found }
    }

    /// Make sure there's a key to seal with: the one read when the vault opened, one another
    /// process made since, or a new one. A key file that can't be read is never replaced.
    pub(crate) fn ready(&mut self) -> Result<(), CoreError> {
        if self.key.is_none() {
            self.key = Some(self.load_or_make()?);
        }
        Ok(())
    }

    fn load_or_make(&mut self) -> Result<LessSafeKey, CoreError> {
        let path = self.path.display().to_string();
        match std::fs::read(&self.path) {
            Ok(bytes) => match key_from(&bytes) {
                Some(key) => return Ok(key),
                // Malformed when the vault opened, and still: set it aside below.
                None if self.found == Found::Malformed => self.set_aside()?,
                None => {
                    return Err(CoreError::Io(format!(
                        "The vault's key in {path} isn't one Rtveli can use, and it appeared while Rtveli \
                         was running, so Rtveli left it alone. Move it away to start a new vault."
                    )));
                }
            },
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => {
                return Err(CoreError::Io(format!(
                    "Could not read the vault's key in {path}: {e}. Check that Rtveli may read it; it won't \
                     replace it."
                )));
            }
        }
        make_key(&self.path)
    }

    /// Move a malformed key file out of the way, under a name no other file has.
    fn set_aside(&mut self) -> Result<(), CoreError> {
        let stamp = Timestamp::now().0;
        let aside = (0..)
            .map(|n| match n {
                0 => self.path.with_extension(format!("key.unusable-{stamp}")),
                n => self.path.with_extension(format!("key.unusable-{stamp}-{n}")),
            })
            .find(|candidate| !candidate.exists())
            .unwrap_or_else(|| self.path.with_extension("key.unusable"));
        std::fs::rename(&self.path, &aside).map_err(|e| {
            CoreError::Io(format!("Could not set the unusable vault key {} aside: {e}", self.path.display()))
        })?;
        tracing::warn!(aside = %aside.display(), "set the vault's unusable key aside");
        self.found = Found::Missing;
        Ok(())
    }

    /// Seal `value` for the secret `id`. Needs [`ready`](Self::ready) first.
    pub(crate) fn seal(&self, id: SecretId, value: &SecretValue) -> Result<Vec<u8>, String> {
        let key = self.key.as_ref().ok_or("the vault has no key")?;
        let mut nonce = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
        let mut sealed = value.expose().as_bytes().to_vec();
        key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(aad(id)), &mut sealed)
            .map_err(|_| "sealing it failed".to_string())?;
        let mut out = nonce.to_vec();
        out.append(&mut sealed);
        Ok(out)
    }

    /// The value sealed in `sealed` for the secret `id`, if this vault's key opens it.
    pub(crate) fn unseal(&self, id: SecretId, sealed: &[u8]) -> Option<SecretValue> {
        let key = self.key.as_ref()?;
        if sealed.len() < NONCE_LEN {
            return None;
        }
        let (nonce, rest) = sealed.split_at(NONCE_LEN);
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let mut rest = rest.to_vec();
        let plain = key.open_in_place(nonce, Aad::from(aad(id)), &mut rest).ok()?;
        String::from_utf8(plain.to_vec()).ok().map(SecretValue::new)
    }
}

/// What a seal is bound to: the vault's format and the secret's row.
fn aad(id: SecretId) -> [u8; 24] {
    let mut aad = *b"rtveli vault v2\0\0\0\0\0\0\0\0\0";
    aad[16..].copy_from_slice(&id.0.to_be_bytes());
    aad
}

fn key_from(bytes: &[u8]) -> Option<LessSafeKey> {
    if bytes.len() != KEY_LEN {
        return None;
    }
    UnboundKey::new(&AES_256_GCM, bytes).ok().map(LessSafeKey::new)
}

/// A key file anyone else can read is narrowed to its owner.
fn narrow(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path)
            && meta.permissions().mode() & 0o077 != 0
        {
            match std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)) {
                Ok(()) => {
                    tracing::warn!(path = %path.display(), "the vault's key was readable by others: narrowed it to its owner")
                }
                Err(e) => {
                    tracing::warn!(path = %path.display(), "the vault's key is readable by others, and narrowing it failed: {e}")
                }
            }
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// A new key in `path`, created only if no file is there (owner-only from the start). When
/// another process made one first, that one is used.
fn make_key(path: &Path) -> Result<LessSafeKey, CoreError> {
    let io = |e: std::io::Error| CoreError::Io(format!("Could not make the vault's key in {}: {e}", path.display()));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let mut bytes = [0u8; KEY_LEN];
    getrandom::fill(&mut bytes).map_err(|e| CoreError::Io(format!("Could not make the vault's key: {e}")))?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    match options.open(path) {
        Ok(mut file) => {
            file.write_all(&bytes).and_then(|()| file.sync_all()).map_err(io)?;
            tracing::info!(path = %path.display(), "made the vault's key");
            key_from(&bytes).ok_or_else(|| CoreError::Io("Could not make the vault's key.".into()))
        }
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            let theirs = std::fs::read(path).map_err(io)?;
            key_from(&theirs).ok_or_else(|| {
                CoreError::Io(format!(
                    "Another program made a vault key in {} that Rtveli can't use. Move it away to start a new vault.",
                    path.display()
                ))
            })
        }
        Err(e) => Err(io(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: SecretId = SecretId(7);

    fn key_file(dir: &Path) -> PathBuf {
        dir.join(crate::paths::VAULT_KEY_FILE)
    }

    #[test]
    fn a_value_round_trips_for_its_own_row_and_the_key_is_made_once_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path());
        assert!(vault.unseal(ID, b"anything at all here").is_none(), "no key yet");
        vault.ready().unwrap();
        let value = SecretValue::new("sk-a-real-looking-key");
        let sealed = vault.seal(ID, &value).unwrap();
        assert!(!sealed.windows(5).any(|w| w == b"sk-a-"), "the value is sealed");
        assert_ne!(vault.seal(ID, &value).unwrap(), sealed, "each seal has its own nonce");
        assert_eq!(vault.unseal(ID, &sealed), Some(value.clone()));
        assert_eq!(vault.unseal(SecretId(8), &sealed), None, "moved to another row, it doesn't open");
        assert_eq!(Vault::open(dir.path()).unseal(ID, &sealed), Some(value), "the same key, opened again");
        assert_eq!(std::fs::read(key_file(dir.path())).unwrap().len(), KEY_LEN);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(key_file(dir.path())).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn a_missing_or_other_key_opens_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path());
        vault.ready().unwrap();
        let sealed = vault.seal(ID, &SecretValue::new("sk-a-real-looking-key")).unwrap();
        let other = tempfile::tempdir().unwrap();
        let mut elsewhere = Vault::open(other.path());
        elsewhere.ready().unwrap();
        assert_eq!(elsewhere.unseal(ID, &sealed), None, "another computer's key");
        std::fs::remove_file(key_file(dir.path())).unwrap();
        assert_eq!(Vault::open(dir.path()).unseal(ID, &sealed), None, "no key");
    }

    #[test]
    fn a_malformed_key_is_set_aside_under_a_name_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        for _ in 0..2 {
            std::fs::write(key_file(dir.path()), b"short").unwrap();
            let mut broken = Vault::open(dir.path());
            broken.ready().unwrap();
        }
        let aside: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.starts_with("vault.key.unusable-"))
            .collect();
        assert_eq!(aside.len(), 2, "{aside:?}");
    }

    #[test]
    fn a_key_made_by_another_process_meanwhile_is_used_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let mut late = Vault::open(dir.path());
        let mut first = Vault::open(dir.path());
        first.ready().unwrap();
        let theirs = std::fs::read(key_file(dir.path())).unwrap();
        late.ready().unwrap();
        assert_eq!(std::fs::read(key_file(dir.path())).unwrap(), theirs, "the first key stays");
        let sealed = late.seal(ID, &SecretValue::new("sealed-by-the-late-one")).unwrap();
        assert!(first.unseal(ID, &sealed).is_some(), "both use the one key");
        // Made by the other process with `create_new` lost: it reads the winner's key.
        assert!(make_key(&key_file(dir.path())).is_ok());
        assert_eq!(std::fs::read(key_file(dir.path())).unwrap(), theirs);
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_key_is_never_replaced_and_a_wide_one_is_narrowed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = key_file(dir.path());
        let mut vault = Vault::open(dir.path());
        vault.ready().unwrap();
        let key = std::fs::read(&path).unwrap();

        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        Vault::open(dir.path());
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600, "narrowed");

        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Root reads anything: then there's nothing to check.
        if std::fs::read(&path).is_err() {
            let mut locked = Vault::open(dir.path());
            let error = locked.ready().unwrap_err().to_string();
            assert!(error.contains("Could not read the vault's key") && error.contains("won't replace it"), "{error}");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), key, "the key is as it was");
        }
    }
}
