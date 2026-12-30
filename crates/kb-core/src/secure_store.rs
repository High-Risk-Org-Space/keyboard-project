//! Encrypted-at-rest storage for the user learning file.
//!
//! File layout (`.kbl`, "KB learning"):
//!
//! ```text
//! "KBLN" | version (1) | algorithm (1 = XChaCha20-Poly1305) | nonce (24) | ciphertext | tag (16)
//! ```
//!
//! The 6-byte header is bound into the AEAD as associated data, so any change
//! to it, to the nonce or to the ciphertext fails authentication. A fresh random
//! nonce is drawn for every write. Keys come from a [`KeyProvider`]: the OS
//! credential store on Windows (Credential Manager) and macOS (Keychain), with
//! a 0600 key file next to the data file as the only store on Linux and Android
//! (no Secret Service: an input method must never block on an unlock prompt).
//! Neither keys nor plaintext are ever logged.
//!
//! Keys are resolved deterministically so a flapping key source can never cost
//! the user their data: a new key is minted only when no key exists anywhere
//! *and* no encrypted file exists (see [`key_for_write`]).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use chacha20poly1305::aead::{Aead, KeyInit, OsRng, Payload};
use chacha20poly1305::{AeadCore, XChaCha20Poly1305, XNonce};

/// Magic bytes at the start of every encrypted learning file.
pub const MAGIC: &[u8; 4] = b"KBLN";
/// Current container version.
pub const VERSION: u8 = 1;
const ALG_XCHACHA20POLY1305: u8 = 1;
const HEADER_LEN: usize = 6;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
/// Key length in bytes (256-bit).
pub const KEY_LEN: usize = 32;
/// A wrong-length key file younger than this may still be being written.
const PARTIAL_KEY_GRACE: std::time::Duration = std::time::Duration::from_secs(10);

/// Reasons a key could not be obtained.
#[derive(Debug)]
pub struct KeyError(pub String);

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "key unavailable: {}", self.0)
    }
}
impl std::error::Error for KeyError {}

/// Reasons a container could not be opened.
#[derive(Debug, PartialEq, Eq)]
pub enum OpenError {
    /// The data does not start with the `KBLN` magic.
    NotEncrypted,
    /// Truncated, or an unknown version/algorithm.
    Malformed,
    /// Authentication failed: wrong key or tampered/corrupt data.
    Auth,
}

/// A 256-bit data-encryption key.
pub type Key = [u8; KEY_LEN];

/// Source of the 256-bit data-encryption key. Injectable for tests.
pub trait KeyProvider: Send + Sync {
    /// Every key that currently exists, most-preferred (the one to encrypt with)
    /// first. Never creates a key.
    ///
    /// `Ok(vec![])` means "reachable, and no key exists"; `Err` means the source
    /// is temporarily unusable (locked, daemon missing, permission denied, ...)
    /// and says nothing about whether a key exists.
    fn existing_keys(&self) -> Result<Vec<Key>, KeyError>;

    /// Create and persist a new key. Callers must only do this when
    /// [`KeyProvider::existing_keys`] returned `Ok(vec![])` and no encrypted file
    /// exists; use [`key_for_write`].
    fn create_key(&self) -> Result<Key, KeyError>;

    /// Create a key although [`KeyProvider::existing_keys`] failed. Only called
    /// by [`key_for_write`] when no encrypted file exists. Providers return
    /// `Err` unless they can prove no key exists anywhere. Default: `Err`.
    fn create_key_degraded(&self) -> Result<Key, KeyError> {
        Err(KeyError("key source unavailable".into()))
    }
}

/// Key to encrypt with. Mints a key only if none exists anywhere and there is no
/// encrypted file (`ciphertext_exists`) that a new key would orphan.
pub fn key_for_write(p: &dyn KeyProvider, ciphertext_exists: bool) -> Result<Key, KeyError> {
    let existing = match p.existing_keys() {
        Ok(v) => v,
        // Source unusable: still allow a first key, but only if there is no
        // ciphertext that a new key could orphan.
        Err(e) if ciphertext_exists => return Err(e),
        Err(_) => return p.create_key_degraded(),
    };
    if let Some(k) = existing.first() {
        return Ok(*k);
    }
    if ciphertext_exists {
        return Err(KeyError("no key for the existing encrypted file".into()));
    }
    p.create_key()
}

/// A fixed in-memory key (tests, or hosts that manage keys themselves).
pub struct StaticKey(pub Key);

impl KeyProvider for StaticKey {
    fn existing_keys(&self) -> Result<Vec<Key>, KeyError> {
        Ok(vec![self.0])
    }
    fn create_key(&self) -> Result<Key, KeyError> {
        Ok(self.0)
    }
}

/// Per-user random key stored in a file (0600 on Unix).
///
/// This protects against the data file leaking on its own (backups, sync,
/// copying); it does not protect against anything that can read both files as
/// the same user. On Windows the file inherits the ACL of the user-profile
/// directory it lives in; no explicit ACL is set.
pub struct KeyFileProvider {
    path: PathBuf,
}

impl KeyFileProvider {
    /// Use `path` as the key file.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Key-file location used for the learning file at `data_path`.
    pub fn path_for(data_path: &Path) -> PathBuf {
        data_path.with_extension("key")
    }

    /// Where this provider keeps its key.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl KeyProvider for KeyFileProvider {
    fn existing_keys(&self) -> Result<Vec<Key>, KeyError> {
        match fs::read(&self.path) {
            Ok(bytes) => Ok(Key::try_from(bytes.as_slice()).into_iter().collect()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            // Unreadable (e.g. PermissionDenied): do not touch the file.
            Err(e) => Err(KeyError(format!("key file: {}", e.kind()))),
        }
    }

    fn create_key(&self) -> Result<Key, KeyError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| KeyError(e.to_string()))?;
            }
        }
        // A file of the wrong length is unusable; keep it aside. A *young* one
        // may be another process still writing its key, so leave that alone.
        if let Ok(meta) = fs::symlink_metadata(&self.path) {
            if meta.len() != KEY_LEN as u64 {
                let old = meta
                    .modified()
                    .ok()
                    .and_then(|m| m.elapsed().ok())
                    .is_some_and(|age| age >= PARTIAL_KEY_GRACE);
                if !old {
                    return self.adopt_existing();
                }
                let _ = fs::rename(&self.path, self.path.with_extension("key.bak"));
            }
        }
        // Publish with O_EXCL directly (no hard links or renames: those are
        // denied or unsupported on Android app dirs, FAT and FUSE). A concurrent
        // reader may briefly see a short file; it is treated as "not ready yet".
        let key = random_key();
        match open_new_private(&self.path) {
            Ok(mut f) => {
                if let Err(e) = f.write_all(&key).and_then(|()| f.sync_all()) {
                    drop(f);
                    let _ = fs::remove_file(&self.path);
                    return Err(KeyError(e.to_string()));
                }
                Ok(key)
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => self.adopt_existing(),
            Err(e) => Err(KeyError(e.to_string())),
        }
    }
}

impl KeyFileProvider {
    /// Wait briefly for a concurrent creator to finish writing, then use its key.
    fn adopt_existing(&self) -> Result<Key, KeyError> {
        for _ in 0..50 {
            if let Some(k) = self.existing_keys()?.first() {
                return Ok(*k);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Err(KeyError("key file not ready".into()))
    }
}

/// One secret slot in an OS credential store.
pub trait SecretStore: Send + Sync {
    /// `Ok(None)` if the slot is empty; `Err` if the store is unavailable/locked.
    fn get(&self) -> Result<Option<Vec<u8>>, KeyError>;
    /// Store `secret`.
    fn set(&self, secret: &[u8]) -> Result<(), KeyError>;
}

/// [`SecretStore`] backed by the OS credential store: Credential Manager on
/// Windows, Keychain on macOS. Not compiled elsewhere.
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub struct OsKeyring {
    entry: Result<keyring::Entry, String>,
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
impl OsKeyring {
    /// Entry `service`/`user` in the OS credential store.
    pub fn new(service: &str, user: &str) -> Self {
        Self {
            entry: keyring::Entry::new(service, user).map_err(|e| e.to_string()),
        }
    }

    fn entry(&self) -> Result<&keyring::Entry, KeyError> {
        self.entry.as_ref().map_err(|e| KeyError(e.clone()))
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
impl SecretStore for OsKeyring {
    fn get(&self) -> Result<Option<Vec<u8>>, KeyError> {
        match self.entry()?.get_secret() {
            Ok(s) => Ok(Some(s)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(KeyError(e.to_string())),
        }
    }
    fn set(&self, secret: &[u8]) -> Result<(), KeyError> {
        self.entry()?
            .set_secret(secret)
            .map_err(|e| KeyError(e.to_string()))
    }
}

/// Key held in a [`SecretStore`] (the OS keyring), with a [`KeyFileProvider`]
/// beside it as a fallback and as the source for migrating an older key file.
///
/// * Store has the key: it is the preferred key. A different key-file key is
///   still offered (for decryption) so data written during an outage survives;
///   an identical key file is deleted (the store value was just read back).
/// * Store empty, key file has a key: the key is copied into the store; the key
///   file is deleted only after a verified write + read-back.
/// * Store unavailable (locked, errors): the key file is used if it exists.
///   Otherwise `existing_keys` is `Err` and nothing is minted for existing
///   ciphertext (the caller keeps its data and runs without persistence). With
///   no encrypted file at all, [`key_for_write`] mints the first key into the
///   key file; it moves into the store once the store works again.
/// * New keys go to the store, or to the key file if the store refuses them.
pub struct KeyringProvider {
    store: Box<dyn SecretStore>,
    fallback: KeyFileProvider,
}

impl KeyringProvider {
    /// Create a provider over `store` with `fallback` as the key file.
    pub fn new(store: Box<dyn SecretStore>, fallback: KeyFileProvider) -> Self {
        Self { store, fallback }
    }

    fn stored_matches(&self, key: &Key) -> bool {
        matches!(self.store.get(), Ok(Some(s)) if s.as_slice() == key)
    }
}

impl KeyProvider for KeyringProvider {
    /// `Err` if *either* source is unreadable: a missing candidate key must never
    /// look like "no key decrypts", or the caller would quarantine good data.
    fn existing_keys(&self) -> Result<Vec<Key>, KeyError> {
        let file = self.fallback.existing_keys()?;
        match self.store.get()? {
            Some(secret) => {
                let k = Key::try_from(secret.as_slice())
                    .map_err(|_| KeyError("keyring entry invalid".into()))?;
                let mut out = vec![k];
                for f in file {
                    if f == k {
                        secure_remove(self.fallback.path());
                    } else {
                        out.push(f);
                    }
                }
                Ok(out)
            }
            None => {
                if let Some(k) = file.first() {
                    if self.store.set(k).is_ok() && self.stored_matches(k) {
                        secure_remove(self.fallback.path());
                    }
                }
                Ok(file)
            }
        }
    }

    fn create_key(&self) -> Result<Key, KeyError> {
        let key = random_key();
        if self.store.set(&key).is_ok() {
            // Whoever wrote last owns the slot; adopt it so racing processes
            // converge on the stored key instead of minting another one.
            if let Ok(Some(s)) = self.store.get() {
                if let Ok(k) = Key::try_from(s.as_slice()) {
                    return Ok(k);
                }
            }
        }
        self.fallback.create_key()
    }

    fn create_key_degraded(&self) -> Result<Key, KeyError> {
        // Only when the store itself is erroring (not an invalid entry) and the
        // key file is readable and holds no key.
        if self.store.get().is_ok()
            || !matches!(self.fallback.existing_keys(), Ok(v) if v.is_empty())
        {
            return Err(KeyError("key source unavailable".into()));
        }
        self.fallback.create_key()
    }
}

/// Stable per-profile credential-store account for the learning file at
/// `data_path` (FNV-1a of its canonical path; only a name, not a secret).
pub fn keyring_account(data_path: &Path) -> String {
    let canon = match (data_path.parent(), data_path.file_name()) {
        (Some(dir), Some(name)) if !dir.as_os_str().is_empty() => dir
            .canonicalize()
            .map(|d| d.join(name))
            .unwrap_or_else(|_| data_path.to_path_buf()),
        _ => data_path.to_path_buf(),
    };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in canon.to_string_lossy().as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("user-learning-key-{h:016x}")
}

#[cfg(any(test, feature = "test-keyring"))]
static IN_MEMORY_KEYRING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(any(test, feature = "test-keyring"))]
fn memory_slots() -> &'static std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>> {
    static SLOTS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>,
    > = std::sync::OnceLock::new();
    SLOTS.get_or_init(Default::default)
}

/// Test hook (feature `test-keyring`): make [`default_provider`] use a
/// process-local in-memory credential store (one slot per account) so tests
/// never touch a real OS keyring, on any platform.
#[cfg(any(test, feature = "test-keyring"))]
pub fn use_in_memory_keyring() {
    IN_MEMORY_KEYRING.store(true, Ordering::SeqCst);
}

#[cfg(any(test, feature = "test-keyring"))]
struct MemoryStore(String);

#[cfg(any(test, feature = "test-keyring"))]
impl SecretStore for MemoryStore {
    fn get(&self) -> Result<Option<Vec<u8>>, KeyError> {
        Ok(memory_slots().lock().unwrap().get(&self.0).cloned())
    }
    fn set(&self, secret: &[u8]) -> Result<(), KeyError> {
        memory_slots()
            .lock()
            .unwrap()
            .insert(self.0.clone(), secret.to_vec());
        Ok(())
    }
}

fn secret_store(account: &str) -> Option<Box<dyn SecretStore>> {
    #[cfg(any(test, feature = "test-keyring"))]
    if IN_MEMORY_KEYRING.load(Ordering::SeqCst) {
        return Some(Box::new(MemoryStore(account.to_string())));
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    return Some(Box::new(OsKeyring::new("kb-ime", account)));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = account;
        None
    }
}

/// Default provider for the learning file at `data_path`: the OS keyring (with
/// the key file as fallback) on Windows and macOS, the key file elsewhere. The
/// keyring slot is per data path, so profiles never share or overwrite a key.
pub fn default_provider(data_path: &Path) -> Box<dyn KeyProvider> {
    let file = KeyFileProvider::new(KeyFileProvider::path_for(data_path));
    match secret_store(&keyring_account(data_path)) {
        Some(store) => Box::new(KeyringProvider::new(store, file)),
        None => Box::new(file),
    }
}

fn random_key() -> Key {
    XChaCha20Poly1305::generate_key(&mut OsRng).into()
}

/// Encrypt `plaintext` into a versioned container with a fresh random nonce.
pub fn seal(key: &[u8; KEY_LEN], plaintext: &[u8]) -> Vec<u8> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
    let header = [
        MAGIC[0],
        MAGIC[1],
        MAGIC[2],
        MAGIC[3],
        VERSION,
        ALG_XCHACHA20POLY1305,
    ];
    let ct = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad: &header,
            },
        )
        .expect("XChaCha20-Poly1305 encryption cannot fail for in-memory input");
    let mut out = Vec::with_capacity(HEADER_LEN + NONCE_LEN + ct.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    out
}

/// True if `data` starts with the container magic.
pub fn is_container(data: &[u8]) -> bool {
    data.starts_with(MAGIC)
}

/// Authenticate and decrypt a container produced by [`seal`].
pub fn open(key: &[u8; KEY_LEN], data: &[u8]) -> Result<Vec<u8>, OpenError> {
    if !is_container(data) {
        return Err(OpenError::NotEncrypted);
    }
    if data.len() < HEADER_LEN + NONCE_LEN + TAG_LEN
        || data[4] != VERSION
        || data[5] != ALG_XCHACHA20POLY1305
    {
        return Err(OpenError::Malformed);
    }
    let (header, rest) = data.split_at(HEADER_LEN);
    let (nonce, ct) = rest.split_at(NONCE_LEN);
    XChaCha20Poly1305::new(key.into())
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: ct,
                aad: header,
            },
        )
        .map_err(|_| OpenError::Auth)
}

#[cfg(unix)]
fn open_new_private(path: &Path) -> io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

#[cfg(not(unix))]
fn open_new_private(path: &Path) -> io::Result<fs::File> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
}

/// A unique sibling temp path for `path` (process id + per-process counter).
fn unique_tmp(path: &Path) -> io::Result<PathBuf> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?
        .to_os_string();
    name.push(format!(
        ".tmp{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    Ok(path.with_file_name(name))
}

/// Atomically replace `path` with `bytes`: write a 0600 temp file in the same
/// directory, fsync it, rename over the target, then fsync the directory (Unix).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic_inner(path, bytes, false)
}

/// Like [`write_atomic`], but afterwards overwrites the *replaced* file's old
/// contents with zeros (best effort, Unix only) so plaintext does not linger in
/// freed blocks. The old file is opened first, the new one is renamed into place
/// (so a failure or crash never loses data), and only then is the old inode
/// zeroed through the descriptor held from before the rename.
pub fn write_atomic_scrub(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic_inner(path, bytes, true)
}

fn write_atomic_inner(path: &Path, bytes: &[u8], scrub_old: bool) -> io::Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty());
    if let Some(d) = dir {
        fs::create_dir_all(d)?;
    }
    let old = if scrub_old && cfg!(unix) {
        open_for_zero(path)
    } else {
        None
    };
    let tmp = unique_tmp(path)?;
    let result = (|| {
        let mut f = open_new_private(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
        return result;
    }
    if let Some(f) = old {
        zero_open(f);
    }
    #[cfg(unix)]
    if let Some(d) = dir {
        if let Ok(df) = fs::File::open(d) {
            let _ = df.sync_all();
        }
    }
    Ok(())
}

#[cfg(all(unix, any(target_os = "linux", target_os = "android")))]
#[cfg(any(target_arch = "arm", target_arch = "aarch64"))]
const O_NOFOLLOW: i32 = 0o100000;
#[cfg(all(unix, any(target_os = "linux", target_os = "android")))]
#[cfg(not(any(target_arch = "arm", target_arch = "aarch64")))]
const O_NOFOLLOW: i32 = 0o400000;
#[cfg(any(target_os = "macos", target_os = "ios"))]
const O_NOFOLLOW: i32 = 0x100;

/// Open a regular file (never through a symlink) for overwriting; `None` if it
/// is missing, not a regular file, or shared via hard links (zeroing would
/// damage the other names).
fn open_for_zero(path: &Path) -> Option<fs::File> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mut opts = fs::OpenOptions::new();
    opts.write(true);
    #[cfg(any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        target_os = "ios"
    ))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(O_NOFOLLOW);
    }
    let f = opts.open(path).ok()?;
    let m = f.metadata().ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if m.nlink() > 1 {
            return None;
        }
    }
    m.is_file().then_some(f)
}

/// Overwrite the whole file behind `f` with zeros. Best effort.
fn zero_open(mut f: fs::File) {
    let Ok(meta) = f.metadata() else {
        return;
    };
    let zeros = [0u8; 4096];
    let mut left = meta.len();
    while left > 0 {
        let n = left.min(zeros.len() as u64) as usize;
        if f.write_all(&zeros[..n]).is_err() {
            break;
        }
        left -= n as u64;
    }
    let _ = f.sync_all();
}

/// Best-effort secure delete: overwrite a regular file with zeros, fsync,
/// unlink. A symlink is only unlinked, never followed. Journaling,
/// copy-on-write and flash wear-levelling can still retain old blocks.
pub fn secure_remove(path: &Path) {
    if let Some(f) = open_for_zero(path) {
        zero_open(f);
    }
    let _ = fs::remove_file(path);
}

/// Credential store with switchable failure, for `KeyringProvider` tests.
#[cfg(test)]
pub(crate) mod mock {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    pub(crate) struct MockStore {
        pub slot: Arc<Mutex<Option<Vec<u8>>>>,
        pub locked: Arc<AtomicBool>,
        pub refuse_writes: Arc<AtomicBool>,
    }
    impl SecretStore for MockStore {
        fn get(&self) -> Result<Option<Vec<u8>>, KeyError> {
            if self.locked.load(Ordering::SeqCst) {
                return Err(KeyError("locked".into()));
            }
            Ok(self.slot.lock().unwrap().clone())
        }
        fn set(&self, s: &[u8]) -> Result<(), KeyError> {
            if self.locked.load(Ordering::SeqCst) || self.refuse_writes.load(Ordering::SeqCst) {
                return Err(KeyError("refused".into()));
            }
            *self.slot.lock().unwrap() = Some(s.to_vec());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::mock::MockStore;
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kb-core-secure-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn roundtrip_and_fresh_nonce() {
        let k = [7u8; KEY_LEN];
        let a = seal(&k, "你好 hello".as_bytes());
        let b = seal(&k, "你好 hello".as_bytes());
        assert!(is_container(&a));
        assert_ne!(a, b, "nonce must differ per write");
        assert_eq!(open(&k, &a).unwrap(), "你好 hello".as_bytes());
        assert!(!a.windows(5).any(|w| w == b"hello"));
    }

    #[test]
    fn tamper_and_wrong_key_are_detected() {
        let k = [1u8; KEY_LEN];
        let sealed = seal(&k, b"secret words");
        assert_eq!(open(&[2u8; KEY_LEN], &sealed), Err(OpenError::Auth));
        for i in [4usize, 5, 8, HEADER_LEN + NONCE_LEN + 2, sealed.len() - 1] {
            let mut t = sealed.clone();
            t[i] ^= 1;
            assert!(open(&k, &t).is_err(), "flip at {i} must fail");
        }
        assert_eq!(open(&k, &sealed[..10]), Err(OpenError::Malformed));
        assert_eq!(open(&k, b"U\tni\t"), Err(OpenError::NotEncrypted));
    }

    #[test]
    fn key_file_is_created_private_and_stable() {
        let d = dir("keyfile");
        let p = KeyFileProvider::new(d.join("sub").join("k.key"));
        assert!(p.existing_keys().unwrap().is_empty());
        let k1 = key_for_write(&p, false).unwrap();
        assert_eq!(key_for_write(&p, true).unwrap(), k1);
        assert_eq!(fs::read(p.path()).unwrap().len(), KEY_LEN);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = fs::metadata(p.path()).unwrap().permissions().mode() & 0o777;
            assert_eq!(m, 0o600);
        }
        let leftovers = fs::read_dir(d.join("sub")).unwrap().count();
        assert_eq!(leftovers, 1, "no temp files left behind");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn no_key_is_minted_when_ciphertext_exists() {
        let d = dir("nomint");
        let p = KeyFileProvider::new(d.join("k.key"));
        assert!(key_for_write(&p, true).is_err());
        assert!(!p.path().exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn invalid_key_file_is_set_aside_only_on_create() {
        let d = dir("badkey");
        let p = KeyFileProvider::new(d.join("k.key"));
        fs::write(p.path(), b"short").unwrap();
        assert!(p.existing_keys().unwrap().is_empty());
        assert!(p.path().exists(), "reading must not move the file");
        // Backdate it: a stale short file is a crashed writer, not a live one.
        fs::File::options()
            .write(true)
            .open(p.path())
            .unwrap()
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60))
            .unwrap();
        let k = p.create_key().unwrap();
        assert_eq!(p.existing_keys().unwrap(), vec![k]);
        assert!(d.join("k.key.bak").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_key_file_is_an_error_and_untouched() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("unreadable");
        let p = KeyFileProvider::new(d.join("k.key"));
        let k = p.create_key().unwrap();
        fs::set_permissions(p.path(), fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read(p.path()).is_err() {
            // (Skipped when running as root, which can read anything.)
            assert!(p.existing_keys().is_err());
            assert!(key_for_write(&p, false).is_err());
            assert!(!d.join("k.key.bak").exists());
        }
        fs::set_permissions(p.path(), fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(p.existing_keys().unwrap(), vec![k]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn concurrent_key_creation_converges_on_one_key() {
        let d = dir("race");
        let path = d.join("k.key");
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let path = path.clone();
                std::thread::spawn(move || KeyFileProvider::new(path).create_key().unwrap())
            })
            .collect();
        let keys: Vec<Key> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let on_disk = KeyFileProvider::new(&path).existing_keys().unwrap();
        assert_eq!(on_disk.len(), 1);
        assert!(keys.iter().all(|k| *k == on_disk[0]));
        assert!(!d.join("k.key.bak").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn concurrent_write_atomic_does_not_collide() {
        let d = dir("atomic-race");
        let f = d.join("x.kbl");
        let handles: Vec<_> = (0..8u8)
            .map(|i| {
                let f = f.clone();
                std::thread::spawn(move || {
                    for _ in 0..20 {
                        write_atomic(&f, &[i; 64]).unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let got = fs::read(&f).unwrap();
        assert_eq!(got.len(), 64);
        assert!(got.iter().all(|b| *b == got[0]));
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn secure_remove_does_not_follow_symlinks() {
        let d = dir("symlink");
        let target = d.join("target.txt");
        fs::write(&target, b"keep me").unwrap();
        let link = d.join("link.db");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        secure_remove(&link);
        assert!(fs::symlink_metadata(&link).is_err(), "link removed");
        assert_eq!(fs::read(&target).unwrap(), b"keep me");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn write_atomic_scrub_replaces_content() {
        let d = dir("scrub");
        let f = d.join("x.kbl");
        fs::write(&f, b"plaintext").unwrap();
        write_atomic_scrub(&f, b"new").unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"new");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&d);
    }

    fn keyring(d: &Path, store: &MockStore) -> KeyringProvider {
        KeyringProvider::new(
            Box::new(store.clone()),
            KeyFileProvider::new(d.join("k.key")),
        )
    }

    #[test]
    fn keyring_new_key_goes_to_store_only() {
        let d = dir("kr-new");
        let store = MockStore::default();
        let kp = keyring(&d, &store);
        assert!(kp.existing_keys().unwrap().is_empty());
        let k = key_for_write(&kp, false).unwrap();
        assert_eq!(store.get().unwrap().unwrap(), k);
        assert!(!d.join("k.key").exists());
        assert_eq!(kp.existing_keys().unwrap(), vec![k]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn keyring_migrates_key_file_and_deletes_it_after_verification() {
        let d = dir("kr-migrate");
        let store = MockStore::default();
        let fk = KeyFileProvider::new(d.join("k.key")).create_key().unwrap();
        let kp = keyring(&d, &store);
        assert_eq!(kp.existing_keys().unwrap(), vec![fk]);
        assert_eq!(store.get().unwrap().unwrap(), fk);
        assert!(!d.join("k.key").exists(), "raw key must not stay on disk");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn keyring_keeps_key_file_if_store_refuses_writes() {
        let d = dir("kr-refuse");
        let store = MockStore::default();
        store.refuse_writes.store(true, Ordering::SeqCst);
        let fk = KeyFileProvider::new(d.join("k.key")).create_key().unwrap();
        let kp = keyring(&d, &store);
        assert_eq!(kp.existing_keys().unwrap(), vec![fk]);
        assert!(d.join("k.key").exists());
        // A brand-new key falls back to the key file too.
        let d2 = dir("kr-refuse2");
        let kp2 = keyring(&d2, &store);
        let k = key_for_write(&kp2, false).unwrap();
        assert_eq!(fs::read(d2.join("k.key")).unwrap(), k);
        let _ = fs::remove_dir_all(&d);
        let _ = fs::remove_dir_all(&d2);
    }

    #[test]
    fn keyring_locked_errors_even_with_key_file_and_never_mints_over_ciphertext() {
        let d = dir("kr-locked");
        let store = MockStore::default();
        store.locked.store(true, Ordering::SeqCst);
        let kp = keyring(&d, &store);
        assert!(kp.existing_keys().is_err());
        assert!(key_for_write(&kp, true).is_err());
        assert!(!d.join("k.key").exists(), "nothing minted over ciphertext");
        // A key file does not hide the locked keyring: the keyring key may be
        // the one that decrypts, so the answer must stay "unavailable".
        KeyFileProvider::new(d.join("k.key")).create_key().unwrap();
        assert!(kp.existing_keys().is_err());
        store.locked.store(false, Ordering::SeqCst);
        assert_eq!(kp.existing_keys().unwrap().len(), 1);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn keyring_locked_mints_into_key_file_when_nothing_exists_then_migrates() {
        let d = dir("kr-degraded");
        let store = MockStore::default();
        store.locked.store(true, Ordering::SeqCst);
        let kp = keyring(&d, &store);
        // Ciphertext exists but no key: never mint.
        assert!(key_for_write(&kp, true).is_err());
        assert!(!d.join("k.key").exists());
        // No ciphertext, nothing anywhere: key file is minted (0600).
        let k = key_for_write(&kp, false).unwrap();
        assert_eq!(fs::read(d.join("k.key")).unwrap(), k);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = fs::metadata(d.join("k.key")).unwrap().permissions().mode() & 0o777;
            assert_eq!(m, 0o600);
        }
        // While still locked the key is "unavailable" (never re-minted).
        assert!(key_for_write(&kp, true).is_err());
        assert_eq!(fs::read(d.join("k.key")).unwrap(), k);
        // Keyring recovers: key migrates, file deleted after read-back.
        store.locked.store(false, Ordering::SeqCst);
        assert_eq!(kp.existing_keys().unwrap(), vec![k]);
        assert_eq!(store.get().unwrap().unwrap(), k);
        assert!(!d.join("k.key").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn degraded_mint_never_happens_for_unreadable_key_file_or_invalid_entry() {
        let d = dir("kr-nodegrade");
        let store = MockStore::default();
        store.set(b"garbage").unwrap();
        let kp = keyring(&d, &store);
        assert!(key_for_write(&kp, false).is_err());
        assert!(!d.join("k.key").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn keyring_offers_both_keys_when_they_differ() {
        let d = dir("kr-both");
        let store = MockStore::default();
        let fk = KeyFileProvider::new(d.join("k.key")).create_key().unwrap();
        let sk = [0x5au8; KEY_LEN];
        store.set(&sk).unwrap();
        let kp = keyring(&d, &store);
        assert_eq!(kp.existing_keys().unwrap(), vec![sk, fk]);
        assert!(d.join("k.key").exists(), "different key file is kept");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn keyring_invalid_entry_is_never_overwritten() {
        let d = dir("kr-invalid");
        let store = MockStore::default();
        store.set(b"garbage").unwrap();
        let kp = keyring(&d, &store);
        assert!(kp.existing_keys().is_err());
        assert_eq!(store.get().unwrap().unwrap(), b"garbage");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn write_atomic_replaces_with_private_perms() {
        let d = dir("atomic");
        let f = d.join("x.kbl");
        write_atomic(&f, b"one").unwrap();
        write_atomic(&f, b"two").unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"two");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&f).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let leftovers: Vec<_> = fs::read_dir(&d).unwrap().collect();
        assert_eq!(leftovers.len(), 1, "no temp files left behind");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn secure_remove_deletes() {
        let d = dir("rm");
        let f = d.join("p.db");
        fs::write(&f, vec![b'a'; 10_000]).unwrap();
        secure_remove(&f);
        assert!(!f.exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn unreadable_key_file_with_working_keyring_is_an_error() {
        let d = dir("kr-badfile");
        let store = MockStore::default();
        store.set(&[9u8; KEY_LEN]).unwrap();
        // A key path that cannot be read as a file (a directory).
        fs::create_dir_all(d.join("k.key")).unwrap();
        let kp = keyring(&d, &store);
        assert!(kp.existing_keys().is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn keyring_create_adopts_the_stored_winner() {
        let d = dir("kr-adopt");
        // Store whose set() "loses" to another process: it keeps its old value.
        struct Loser(Key);
        impl SecretStore for Loser {
            fn get(&self) -> Result<Option<Vec<u8>>, KeyError> {
                Ok(Some(self.0.to_vec()))
            }
            fn set(&self, _: &[u8]) -> Result<(), KeyError> {
                Ok(())
            }
        }
        let winner = [0x33u8; KEY_LEN];
        let kp = KeyringProvider::new(
            Box::new(Loser(winner)),
            KeyFileProvider::new(d.join("k.key")),
        );
        assert_eq!(kp.create_key().unwrap(), winner);
        assert!(!d.join("k.key").exists(), "no third key minted");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn key_file_creation_does_not_need_hard_links_and_leaves_no_temp() {
        let d = dir("kf-nolink");
        let p = KeyFileProvider::new(d.join("k.key"));
        let k = p.create_key().unwrap();
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
        assert_eq!(p.existing_keys().unwrap(), vec![k]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn young_partial_key_file_is_not_moved_aside() {
        let d = dir("kf-partial");
        let p = KeyFileProvider::new(d.join("k.key"));
        fs::write(p.path(), b"half").unwrap();
        assert!(p.create_key().is_err());
        assert_eq!(fs::read(p.path()).unwrap(), b"half");
        assert!(!d.join("k.key.bak").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn keyring_account_is_per_path_and_stable() {
        let d = dir("acct");
        let a = keyring_account(&d.join("a.kbl"));
        assert_eq!(a, keyring_account(&d.join("a.kbl")));
        assert_ne!(a, keyring_account(&d.join("b.kbl")));
        assert!(a.starts_with("user-learning-key-"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn default_provider_uses_in_memory_keyring_per_path() {
        use_in_memory_keyring();
        let d = dir("default-mem");
        let (a, b) = (d.join("a.kbl"), d.join("b.kbl"));
        let ka = key_for_write(default_provider(&a).as_ref(), false).unwrap();
        let kb = key_for_write(default_provider(&b).as_ref(), false).unwrap();
        assert_ne!(ka, kb, "profiles must not share a key");
        assert_eq!(
            default_provider(&a).existing_keys().unwrap(),
            vec![ka],
            "same path sees the same key"
        );
        assert!(!d.join("a.key").exists(), "key lives in the (mock) keyring");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn write_atomic_scrub_failed_rename_keeps_old_file_intact() {
        let d = dir("scrub-fail");
        let f = d.join("x.kbl");
        fs::write(&f, b"plaintext").unwrap();
        // Rename onto a non-empty directory fails.
        let blocked = d.join("blocked");
        fs::create_dir_all(blocked.join("child")).unwrap();
        assert!(write_atomic_scrub(&blocked, b"new").is_err());
        assert_eq!(fs::read(&f).unwrap(), b"plaintext");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 2, "no temp left");
        // And a successful scrub zeroes the old inode, not the new file.
        #[cfg(unix)]
        {
            let held = fs::File::open(&f).unwrap();
            write_atomic_scrub(&f, b"new").unwrap();
            assert_eq!(fs::read(&f).unwrap(), b"new");
            use std::io::Read;
            let mut old = Vec::new();
            (&held).read_to_end(&mut old).unwrap();
            assert_eq!(old, vec![0u8; 9], "old inode scrubbed");
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_scrub_does_not_follow_symlink_or_zero_hard_links() {
        let d = dir("scrub-links");
        let target = d.join("target.txt");
        fs::write(&target, b"keep me").unwrap();
        let link = d.join("x.kbl");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        write_atomic_scrub(&link, b"new").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"keep me");
        assert_eq!(fs::read(&link).unwrap(), b"new");

        let a = d.join("a.db");
        let b = d.join("b.db");
        fs::write(&a, b"shared").unwrap();
        fs::hard_link(&a, &b).unwrap();
        secure_remove(&a);
        assert_eq!(fs::read(&b).unwrap(), b"shared");
        let _ = fs::remove_dir_all(&d);
    }
}
