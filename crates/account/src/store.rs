//! The credential lifecycle on disk.
//!
//! - `state.json` (private, not secret) says whether this machine is signed
//!   in, under which **generation**, with which secret **backend**, and the
//!   service's token endpoints.
//! - The secret (refresh and access token) lives in the backend pinned at
//!   sign-in: the OS keychain where there is one (macOS Keychain, Windows
//!   Credential Manager), otherwise a private file (`credentials.json`, 0600
//!   in a 0700 directory, owner and symlink checked). There is no silent
//!   switch between backends. A same-user process can read a private file.
//! - One OS lock (`lock`) covers login, logout, refresh and lease renewal.
//!   Every writer takes it, re-reads, and bumps the generation, so a writer
//!   holding an older read never overwrites a newer one.
//! - `logout` writes the signed-out state (the tombstone) first, then
//!   deletes the secret: a refresh racing it sees the tombstone and stops.

use crate::config::Account;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

const SERVICE: &str = "impeccable-cli";

/// Only the release workflow's build may touch the OS keychain (REN-2638). macOS
/// treats every fresh unsigned build as a new app, so a build from source that
/// asked would put a Keychain prompt on the developer's screen. release-engine.yml
/// sets this at compile time; every other build keeps sign-ins in the file store.
const RELEASE_BUILD: bool = option_env!("IMPECCABLE_RELEASE_BUILD").is_some();

/// Said where a source build finds a sign-in it may not read.
pub const KEYCHAIN_UNREAD: &str = "This impeccable was built from source, so it never reads the keychain, where this sign-in is kept. To sign in, set IMPECCABLE_HOME to a scratch folder and run `IMPECCABLE_CREDENTIAL_STORE=file impeccable login`.";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    Keychain,
    File,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct State {
    #[serde(default)]
    pub foundations: bool,
    #[serde(default)]
    pub taste: bool,
    pub schema: u32,
    #[serde(default)]
    pub scopes: Vec<String>,
    pub issuer: String,
    pub generation: u64,
    pub signed_in: bool,
    pub backend: Backend,
    pub token_endpoint: String,
    #[serde(default)]
    pub revocation_endpoint: Option<String>,
    /// The generation this sign-in was made at. Token refreshes keep it, so
    /// it names one sign-in (Pro leases are bound to it); a new sign-in or a
    /// sign-out moves it.
    #[serde(default)]
    pub login: u64,
    /// The generation of the latest logout, carried through every later
    /// sign-in and refresh, so a sign-in that started before it can tell.
    #[serde(default)]
    pub signed_out_at: u64,
}

/// The most a saved secret may take: one Windows Credential Manager blob
/// (CRED_MAX_CREDENTIAL_BLOB_SIZE), the smallest of the backends.
pub const MAX_SECRET: usize = 5 * 512;

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Secret {
    pub generation: u64,
    pub refresh_token: String,
    pub access_token: String,
    /// Unix seconds.
    pub access_expires_at: u64,
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Secret {{ generation: {}, .. }}", self.generation)
    }
}

/// Which backend a new sign-in uses: `IMPECCABLE_CREDENTIAL_STORE=file` or
/// `keychain`, else the platform's keychain where this build may use one.
pub fn chosen_backend(env: &HashMap<String, String>) -> Result<Backend, String> {
    let backend = requested_backend(env)?;
    if backend == Backend::File {
        windows_file_backend_allowed(env)?;
    }
    Ok(backend)
}

/// Windows has no mode bits: a file is as private as the ACL it inherits.
/// The user's profile is private to that user by default, anywhere else (a
/// CI workspace, a shared drive) may not be, so the file backend is refused
/// outside it rather than written with an unknown ACL.
fn windows_file_backend_allowed(env: &HashMap<String, String>) -> Result<(), String> {
    if !cfg!(windows) {
        return Ok(());
    }
    let refuse = || {
        "On Windows, IMPECCABLE_CREDENTIAL_STORE=file needs IMPECCABLE_HOME inside your user profile"
            .to_string()
    };
    let home = crate::config::impeccable_home(env).ok_or_else(refuse)?;
    let profile = env
        .get("USERPROFILE")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .ok_or_else(refuse)?;
    let profile = fs::canonicalize(&profile).map_err(|_| refuse())?;
    if existing_ancestor(&home).is_some_and(|h| h.starts_with(&profile)) {
        Ok(())
    } else {
        Err(refuse())
    }
}

/// The canonical form of `path`'s nearest existing ancestor, with the rest
/// appended; `None` when a component is `..` (it could climb out).
fn existing_ancestor(path: &Path) -> Option<PathBuf> {
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return None;
    }
    let mut rest = Vec::new();
    let mut cur = path;
    loop {
        if let Ok(real) = fs::canonicalize(cur) {
            return Some(rest.iter().rev().fold(real, |p, c| p.join(c)));
        }
        rest.push(cur.file_name()?.to_owned());
        cur = cur.parent()?;
    }
}

fn requested_backend(env: &HashMap<String, String>) -> Result<Backend, String> {
    requested_backend_for(env, keychain::AVAILABLE, os_keychain::AVAILABLE)
}

/// `keychain`: this build may use the OS keychain; `os`: the OS has one.
fn requested_backend_for(
    env: &HashMap<String, String>,
    keychain: bool,
    os: bool,
) -> Result<Backend, String> {
    match env
        .get("IMPECCABLE_CREDENTIAL_STORE")
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("file") => Ok(Backend::File),
        Some("keychain") if keychain => Ok(Backend::Keychain),
        Some("keychain") if os => Err(
            "This impeccable was built from source, so it never uses the keychain; set IMPECCABLE_CREDENTIAL_STORE=file and IMPECCABLE_HOME to a scratch folder"
                .into(),
        ),
        Some("keychain") => Err(
            "This system has no keychain the CLI can use; set IMPECCABLE_CREDENTIAL_STORE=file"
                .into(),
        ),
        Some("") | None => Ok(if keychain {
            Backend::Keychain
        } else {
            Backend::File
        }),
        Some(_) => Err("IMPECCABLE_CREDENTIAL_STORE must be file or keychain".into()),
    }
}

pub struct Store {
    pub account: Account,
    dir: PathBuf,
}

/// Held while a lifecycle step runs; the OS releases it if the process dies.
pub struct Lock(fs::File);

/// Unlock explicitly rather than by closing: a process another thread is
/// spawning holds a copy of this handle until it execs, and the lock lasts
/// as long as any copy does, so a close alone can leave it held for a moment.
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Store {
    pub fn new(account: &Account) -> Store {
        Store {
            dir: account.dir(),
            account: account.clone(),
        }
    }

    /// The keychain item belongs to this store (issuer and
    /// `$IMPECCABLE_HOME`), like the lock and the generation: two homes never
    /// share one secret under two locks.
    fn keychain_account(&self) -> String {
        format!("{} {}", self.account.issuer, self.dir.display())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn ensure_dir(&self) -> Result<(), String> {
        private_dir(&self.dir)
    }

    /// The lifecycle lock, waiting up to a minute (a refresh in flight holds
    /// it for one network round trip).
    pub fn lock(&self) -> Result<Lock, String> {
        self.lock_for(Duration::from_secs(60))
    }

    pub fn lock_for(&self, wait: Duration) -> Result<Lock, String> {
        self.ensure_dir()?;
        let f = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .no_follow()
            .open(self.dir.join("lock"))
            .map_err(|e| format!("could not open the sign-in lock: {e}"))?;
        let deadline = std::time::Instant::now() + wait;
        loop {
            match f.try_lock() {
                Ok(()) => return Ok(Lock(f)),
                Err(fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(25))
                }
                Err(fs::TryLockError::WouldBlock) => {
                    return Err(
                        "another impeccable sign-in step is still running; retry shortly".into(),
                    )
                }
                Err(fs::TryLockError::Error(e)) => {
                    return Err(format!("could not take the sign-in lock: {e}"))
                }
            }
        }
    }

    /// Global preference, so this lock is shared across account issuers too.
    /// Uploads hold it from their final preference check through transmission.
    pub(crate) fn design_lock_for(home: &Path, wait: Duration) -> Result<Lock, String> {
        fs::create_dir_all(home).map_err(|e| e.to_string())?;
        let mut options = fs::OpenOptions::new();
        options
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .no_follow();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options
            .open(home.join("design.lock"))
            .map_err(|e| e.to_string())?;
        let deadline = std::time::Instant::now() + wait;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Lock(file)),
                Err(fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                _ => return Err("another impeccable command is using it; try again".into()),
            }
        }
    }
    /// The lock around reading and rewriting the upload switches (`uploads.json`), so two changes at once never
    /// undo each other.
    pub(crate) fn uploads_lock_for(home: &Path, wait: Duration) -> Result<Lock, String> {
        fs::create_dir_all(home).map_err(|e| e.to_string())?;
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false).no_follow();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(home.join("uploads.lock")).map_err(|e| e.to_string())?;
        let deadline = std::time::Instant::now() + wait;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Lock(file)),
                Err(fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                _ => return Err("another impeccable command is using it; try again".into()),
            }
        }
    }
    pub(crate) fn critique_lock_for(home: &Path, wait: Duration) -> Result<Lock, String> {
        fs::create_dir_all(home).map_err(|e| e.to_string())?;
        let mut options = fs::OpenOptions::new();
        options
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .no_follow();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options
            .open(home.join("critiques.lock"))
            .map_err(|e| e.to_string())?;
        let deadline = std::time::Instant::now() + wait;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Lock(file)),
                Err(fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                _ => return Err("critique sync lock unavailable".into()),
            }
        }
    }

    pub fn state(&self) -> Option<State> {
        self.try_state().ok().flatten()
    }

    /// [`Store::state`], with a file that is there but can't be read as an
    /// error rather than as no sign-in.
    ///
    /// A sign-in kept in the keychain reads as signed out in a build that may
    /// not use it, so nothing downstream ever asks the keychain for its secret.
    pub fn try_state(&self) -> Result<Option<State>, String> {
        Ok(self.try_recorded_state()?.map(|mut state| {
            if state.backend == Backend::Keychain && !keychain::AVAILABLE {
                state.signed_in = false;
            }
            state
        }))
    }

    /// Whether a sign-in is kept in the keychain that this build may not read.
    pub fn keychain_unread(&self) -> bool {
        !keychain::AVAILABLE
            && self
                .recorded_state()
                .is_some_and(|s| s.signed_in && s.backend == Backend::Keychain)
    }

    /// The state as written, whatever this build may use: for the sign-in
    /// lifecycle's generation checks, never to decide that a secret can be read.
    pub fn recorded_state(&self) -> Option<State> {
        self.try_recorded_state().ok().flatten()
    }

    fn try_recorded_state(&self) -> Result<Option<State>, String> {
        let Some(bytes) = read_private(&self.dir.join("state.json"))? else {
            return Ok(None);
        };
        let Ok(state) = serde_json::from_slice::<State>(&bytes) else {
            return Ok(None);
        };
        Ok((state.schema == 1 && state.issuer == self.account.issuer).then_some(state))
    }

    /// The secret for a signed-in state, from that state's backend only.
    pub fn secret(&self, state: &State) -> Option<Secret> {
        self.try_secret(state).ok().flatten()
    }

    /// [`Store::secret`], with a backend that refuses the read (a denied
    /// Keychain prompt, an unreadable file) as an error rather than as no
    /// sign-in.
    pub fn try_secret(&self, state: &State) -> Result<Option<Secret>, String> {
        if !state.signed_in {
            return Ok(None);
        }
        let bytes = match state.backend {
            Backend::File => read_private(&self.dir.join("credentials.json"))?,
            Backend::Keychain => keychain::get(SERVICE, &self.keychain_account())?,
        };
        Ok(bytes.and_then(|b| serde_json::from_slice(&b).ok()))
    }

    /// Background uploads must never ask for Keychain approval.
    pub(crate) fn try_secret_noninteractive(
        &self,
        state: &State,
    ) -> Result<Option<Secret>, String> {
        #[cfg(target_os = "macos")]
        if state.signed_in && state.backend == Backend::Keychain {
            return Ok(
                keychain::get_noninteractive(SERVICE, &self.keychain_account())?
                    .and_then(|b| serde_json::from_slice(&b).ok()),
            );
        }
        self.try_secret(state)
    }

    /// Write a secret and then the state naming it (caller holds the lock).
    /// The secret goes first: a rotated refresh token is never lost to a
    /// crash between the two writes.
    pub fn save(&self, _lock: &Lock, state: &State, secret: &Secret) -> Result<(), String> {
        self.ensure_dir()?;
        let bytes = serde_json::to_vec(secret).map_err(|e| e.to_string())?;
        match state.backend {
            Backend::File => write_private(&self.dir.join("credentials.json"), &bytes)?,
            Backend::Keychain => keychain::set(SERVICE, &self.keychain_account(), &bytes)?,
        }
        self.write_state(state)?;
        // A sign-in that moved to the other backend leaves nothing behind.
        let _ = self.remove_secret(Some(state.backend));
        Ok(())
    }

    /// Delete the secret from every backend except `keep`.
    fn remove_secret(&self, keep: Option<Backend>) -> Result<(), String> {
        if keep != Some(Backend::File) {
            match fs::remove_file(self.dir.join("credentials.json")) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!("could not delete the stored sign-in: {e}"))
                }
                _ => {}
            }
        }
        if keychain::AVAILABLE && keep != Some(Backend::Keychain) {
            keychain::delete(SERVICE, &self.keychain_account())?;
        }
        Ok(())
    }

    pub fn write_state(&self, state: &State) -> Result<(), String> {
        self.ensure_dir()?;
        let bytes = serde_json::to_vec_pretty(state).map_err(|e| e.to_string())?;
        write_private(&self.dir.join("state.json"), &bytes)
    }

    /// Drop this issuer's cached taste rules (caller holds the lifecycle
    /// lock). Every issuer under one home shares the copy, so a copy another
    /// issuer wrote is left alone, and the change is ordered with theirs by
    /// [`Store::taste_lock_for`].
    pub fn clear_taste(&self, _lock: &Lock) {
        if let Ok(taste) = Store::taste_lock_for(&self.account.home, Duration::from_secs(3)) {
            self.clear_taste_holding(&taste);
        }
    }

    /// [`Store::clear_taste`] for a caller already holding the taste lock.
    pub(crate) fn clear_taste_holding(&self, _taste: &Lock) {
        for focus in [None, Some("web"), Some("slides"), Some("motion")] {
            let path = self.account.home.join(impeccable_context::taste::cache_name(focus));
            if impeccable_context::taste::read(&path).is_some_and(|v| v["issuer"] == self.account.issuer) {
                let _ = fs::remove_file(path);
            }
        }
    }

    /// The taste cache family under a home, shared by every issuer: writes and
    /// deletions hold this home-wide lock, taken after the lifecycle lock.
    pub(crate) fn taste_lock_for(home: &Path, wait: Duration) -> Result<Lock, String> {
        fs::create_dir_all(home).map_err(|e| e.to_string())?;
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false).no_follow();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(home.join("taste.lock")).map_err(|e| e.to_string())?;
        let deadline = std::time::Instant::now() + wait;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Lock(file)),
                Err(fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                _ => return Err("another impeccable command is using the taste copy".into()),
            }
        }
    }

    /// The tombstone: signed out under a new generation, then the secret
    /// removed from every backend (caller holds the lock).
    pub fn sign_out(
        &self,
        _lock: &Lock,
        previous: Option<&State>,
        fallback: Backend,
    ) -> Result<(), String> {
        let generation = previous.map(|s| s.generation + 1).unwrap_or(1);
        let tomb = State {
            foundations: false,
            taste: false,
            scopes: Vec::new(),
            schema: 1,
            issuer: self.account.issuer.clone(),
            generation,
            signed_out_at: generation,
            signed_in: false,
            backend: previous.map(|s| s.backend).unwrap_or(fallback),
            token_endpoint: previous
                .map(|s| s.token_endpoint.clone())
                .unwrap_or_default(),
            revocation_endpoint: previous.and_then(|s| s.revocation_endpoint.clone()),
            login: 0,
        };
        self.write_state(&tomb)?;
        // A signed-out person keeps no plan for `context` to name.
        crate::plan_hint::clear(&self.account);
        self.clear_taste(_lock);
        self.remove_secret(None)
    }
}

/// Create (or check) a directory only this user can enter.
pub fn private_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let meta = fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(format!("{} is not a plain directory", dir.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // SAFETY: getuid has no preconditions.
        if meta.uid() != unsafe { libc::getuid() } {
            return Err(format!("{} belongs to another user", dir.display()));
        }
        if meta.mode() & 0o777 != 0o700 {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Opening never follows a final symlink (Unix), so the checks below are
/// made on the file that is read, not on a path that can be swapped.
pub(crate) trait NoFollow {
    fn no_follow(&mut self) -> &mut Self;
}

impl NoFollow for fs::OpenOptions {
    fn no_follow(&mut self) -> &mut Self {
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            self.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        self
    }
}

/// Read a private file: `None` when absent; refused when it is a symlink,
/// not a regular file, someone else's, or readable by others. The checks
/// are made on the opened handle.
pub fn read_private(path: &Path) -> Result<Option<Vec<u8>>, String> {
    use std::io::Read;
    let mut f = match fs::OpenOptions::new().read(true).no_follow().open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(format!("{} is not a plain file", path.display())),
    };
    let meta = f.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err(format!("{} is not a plain file", path.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: getuid has no preconditions.
        if meta.uid() != unsafe { libc::getuid() } || meta.mode() & 0o077 != 0 {
            return Err(format!("{} is not private to this user", path.display()));
        }
    }
    let mut buf = Vec::new();
    Read::by_ref(&mut f)
        .take(1024 * 1024)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    Ok(Some(buf))
}

/// Replace a file with a 0600 one by rename, never following a link.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_private_mode(path, bytes, 0o600)
}

/// [`write_private`] with another mode (0700 for an executable). The staging
/// file is created fresh (`create_new`, no symlink followed), so nothing
/// planted at its name is written through.
pub fn write_private_mode(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    #[cfg(not(unix))]
    let _ = mode;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().ok_or("no parent directory")?;
    let name = path.file_name().ok_or("no file name")?.to_string_lossy();
    let temp = parent.join(format!(
        ".{name}.{}-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0)
    ));
    let result = (|| -> std::io::Result<()> {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(mode).custom_flags(libc::O_NOFOLLOW);
        }
        let mut f = opts.open(&temp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&temp, path)?;
        // The rename itself survives a power loss only once the directory is synced.
        #[cfg(unix)]
        fs::File::open(parent)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|e| format!("could not write {}: {e}", path.display()))
}

/// What a macOS keychain failure means for the person, with the way out.
/// The bare OSStatus told nobody anything: the keychain is missing in an SSH
/// session or under a changed HOME, locked without a way to ask, or the
/// person declined the prompt. The file store is the documented alternative,
/// and a sign-in remembers its store, so setting it once for `login` is enough.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn keychain_error(action: &str, code: i32) -> String {
    const FILE: &str = "To keep the sign-in in ~/.impeccable instead, run: IMPECCABLE_CREDENTIAL_STORE=file npx impeccable login";
    // Sign-out advice must finish signing out, never sign back in.
    if action == "delete" {
        return match code {
            // No keychain in this session: no prompt can appear, so retrying here can't work.
            -25307 | -60006 => format!(
                "this session has no macOS keychain to remove the sign-in from ({code}), as over SSH or with a changed HOME. Run impeccable logout from a terminal on the Mac itself"
            ),
            _ => format!(
                "macOS wouldn't let the CLI remove its keychain entry ({code}). Unlock your keychain or choose Allow if asked, then run impeccable logout again"
            ),
        };
    }
    match code {
        // errSecNoDefaultKeychain; errAuthorizationCanceled, which is what a
        // write returns when HOME has no keychain (measured on macOS 27)
        -25307 | -60006 => format!(
            "macOS wouldn't let the CLI {action} its keychain here (no keychain in this session, as over SSH or with a changed HOME, or its prompt was declined). {FILE}"
        ),
        // errSecInteractionNotAllowed, errSecAuthFailed: locked, and no way to ask
        -25308 | -25293 => format!(
            "the macOS keychain is locked and can't ask to unlock here. Unlock it and try again, or {}",
            FILE.replacen("To keep", "to keep", 1)
        ),
        // errSecUserCanceled
        -128 => format!(
            "the keychain prompt was declined. Run npx impeccable login again and choose Allow. {FILE}"
        ),
        code => format!("keychain {action} failed ({code}). {FILE}"),
    }
}

/// The one way to the OS keychain: shut in every build but a release one, so
/// a build from source never calls into it at all.
mod keychain {
    use super::os_keychain as os;
    pub const AVAILABLE: bool = super::RELEASE_BUILD && os::AVAILABLE;
    const SHUT: &str = "this impeccable was built from source, so it never uses the keychain";

    pub fn get(service: &str, account: &str) -> Result<Option<Vec<u8>>, String> {
        if !AVAILABLE {
            return Err(SHUT.into());
        }
        os::get(service, account)
    }
    #[cfg(target_os = "macos")]
    pub fn get_noninteractive(service: &str, account: &str) -> Result<Option<Vec<u8>>, String> {
        if !AVAILABLE {
            return Err(SHUT.into());
        }
        os::get_noninteractive(service, account)
    }
    pub fn set(service: &str, account: &str, secret: &[u8]) -> Result<(), String> {
        if !AVAILABLE {
            return Err(SHUT.into());
        }
        os::set(service, account, secret)
    }
    pub fn delete(service: &str, account: &str) -> Result<(), String> {
        if !AVAILABLE {
            return Ok(());
        }
        os::delete(service, account)
    }
}

#[cfg(target_os = "macos")]
mod os_keychain {
    pub const AVAILABLE: bool = true;
    use security_framework::passwords;
    // errSecItemNotFound
    const NOT_FOUND: i32 = -25300;

    pub fn get(service: &str, account: &str) -> Result<Option<Vec<u8>>, String> {
        match passwords::get_generic_password(service, account) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(super::keychain_error("read", e.code())),
        }
    }
    pub fn get_noninteractive(service: &str, account: &str) -> Result<Option<Vec<u8>>, String> {
        use security_framework::item::{ItemClass, ItemSearchOptions, SearchResult};
        let mut options = ItemSearchOptions::new();
        options
            .class(ItemClass::generic_password())
            .service(service)
            .account(account)
            .load_data(true)
            .skip_authenticated_items(true);
        match options.search() {
            Ok(items) => Ok(items.into_iter().find_map(|item| match item {
                SearchResult::Data(bytes) => Some(bytes),
                _ => None,
            })),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(super::keychain_error("read", e.code())),
        }
    }

    pub fn set(service: &str, account: &str, secret: &[u8]) -> Result<(), String> {
        passwords::set_generic_password(service, account, secret)
            .map_err(|e| super::keychain_error("write", e.code()))
    }
    pub fn delete(service: &str, account: &str) -> Result<(), String> {
        match passwords::delete_generic_password(service, account) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == NOT_FOUND => Ok(()),
            Err(e) => Err(super::keychain_error("delete", e.code())),
        }
    }
}

/// Windows Credential Manager, generic credentials scoped to this user.
#[cfg(windows)]
mod os_keychain {
    pub const AVAILABLE: bool = true;
    use std::ffi::c_void;

    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[repr(C)]
    struct Credential {
        flags: u32,
        kind: u32,
        target_name: *mut u16,
        comment: *mut u16,
        last_written: FileTime,
        blob_size: u32,
        blob: *mut u8,
        persist: u32,
        attribute_count: u32,
        attributes: *mut c_void,
        target_alias: *mut u16,
        user_name: *mut u16,
    }
    #[link(name = "advapi32")]
    extern "system" {
        fn CredWriteW(credential: *const Credential, flags: u32) -> i32;
        fn CredReadW(
            target: *const u16,
            kind: u32,
            flags: u32,
            credential: *mut *mut Credential,
        ) -> i32;
        fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
        fn CredFree(buffer: *const c_void);
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLastError() -> u32;
    }
    const GENERIC: u32 = 1;
    const PERSIST_LOCAL_MACHINE: u32 = 2;
    const ERROR_NOT_FOUND: u32 = 1168;
    const MAX_BLOB: usize = super::MAX_SECRET;

    fn target(service: &str, account: &str) -> Vec<u16> {
        format!("{service}:{account}")
            .encode_utf16()
            .chain(Some(0))
            .collect()
    }
    pub fn get(service: &str, account: &str) -> Result<Option<Vec<u8>>, String> {
        let name = target(service, account);
        let mut out: *mut Credential = std::ptr::null_mut();
        // SAFETY: name is NUL-terminated; out is freed with CredFree below.
        unsafe {
            if CredReadW(name.as_ptr(), GENERIC, 0, &mut out) == 0 {
                let code = GetLastError();
                return if code == ERROR_NOT_FOUND {
                    Ok(None)
                } else {
                    Err(format!("credential read failed ({code})"))
                };
            }
            let c = &*out;
            let bytes = std::slice::from_raw_parts(c.blob, c.blob_size as usize).to_vec();
            CredFree(out as *const c_void);
            Ok(Some(bytes))
        }
    }
    pub fn set(service: &str, account: &str, secret: &[u8]) -> Result<(), String> {
        if secret.len() > MAX_BLOB {
            return Err("credential too large for the Windows credential store".into());
        }
        let mut name = target(service, account);
        let mut blob = secret.to_vec();
        let c = Credential {
            flags: 0,
            kind: GENERIC,
            target_name: name.as_mut_ptr(),
            comment: std::ptr::null_mut(),
            last_written: FileTime { low: 0, high: 0 },
            blob_size: blob.len() as u32,
            blob: blob.as_mut_ptr(),
            persist: PERSIST_LOCAL_MACHINE,
            attribute_count: 0,
            attributes: std::ptr::null_mut(),
            target_alias: std::ptr::null_mut(),
            user_name: std::ptr::null_mut(),
        };
        // SAFETY: every pointer outlives the call.
        if unsafe { CredWriteW(&c, 0) } == 0 {
            return Err(format!("credential write failed ({})", unsafe {
                GetLastError()
            }));
        }
        Ok(())
    }
    pub fn delete(service: &str, account: &str) -> Result<(), String> {
        let name = target(service, account);
        // SAFETY: name is NUL-terminated.
        unsafe {
            if CredDeleteW(name.as_ptr(), GENERIC, 0) == 0 {
                let code = GetLastError();
                if code != ERROR_NOT_FOUND {
                    return Err(format!("credential delete failed ({code})"));
                }
            }
        }
        Ok(())
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod os_keychain {
    pub const AVAILABLE: bool = false;
    pub fn get(_: &str, _: &str) -> Result<Option<Vec<u8>>, String> {
        Err("no keychain".into())
    }
    pub fn set(_: &str, _: &str, _: &[u8]) -> Result<(), String> {
        Err("no keychain".into())
    }
    pub fn delete(_: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod keychain_error_tests {
    use super::keychain_error;
    #[test]
    fn each_keychain_failure_says_what_happened_and_how_out() {
        let missing = keychain_error("write", -60006);
        assert!(missing.starts_with(
            "macOS wouldn't let the CLI write its keychain here (no keychain in this session"
        ));
        assert_eq!(missing, keychain_error("write", -25307));
        assert!(missing.ends_with("IMPECCABLE_CREDENTIAL_STORE=file npx impeccable login"));
        assert!(keychain_error("read", -25308).starts_with("the macOS keychain is locked"));
        assert!(keychain_error("read", -25308).contains("or to keep the sign-in in ~/.impeccable"));
        assert!(keychain_error("write", -128).starts_with("the keychain prompt was declined"));
        let other = keychain_error("read", -1);
        assert!(other.starts_with("keychain read failed (-1). To keep"));
        // Sign-out advice must never be "sign in": a failed delete says how to finish signing out.
        for code in [-25307, -60006, -25308, -128, -1] {
            let delete = keychain_error("delete", code);
            assert!(!delete.contains("impeccable login"), "{delete}");
            assert!(delete.contains("impeccable logout"), "{delete}");
            // With no keychain in the session no prompt can appear, so the advice is another terminal.
            let missing = matches!(code, -25307 | -60006);
            assert_eq!(delete.contains("choose Allow"), !missing, "{delete}");
            assert_eq!(
                delete.contains("from a terminal on the Mac itself"),
                missing,
                "{delete}"
            );
        }
        // Login prints "Sign-in failed: {e}." so no message may end in a period.
        for code in [-25307, -60006, -25308, -25293, -128, -1] {
            assert!(!keychain_error("write", code).ends_with('.'));
        }
    }
}

#[cfg(test)]
mod size_tests {
    use super::*;

    #[test]
    fn the_largest_sign_in_the_client_accepts_fits_windows_credential_manager() {
        // Catches (review, Greptile): tokens the client accepts that the default Windows store can't save, failing sign-in after the browser step.
        let biggest = "a".repeat(crate::http::MAX_TOKEN);
        assert!(crate::http::valid_token(&biggest));
        assert!(!crate::http::valid_token(&format!("{biggest}a")));
        let secret = Secret {
            generation: u64::MAX,
            refresh_token: biggest.clone(),
            access_token: biggest,
            access_expires_at: u64::MAX,
        };
        let bytes = serde_json::to_vec(&secret).unwrap();
        assert!(bytes.len() <= MAX_SECRET, "{} > {MAX_SECRET}", bytes.len());
    }
}

#[cfg(test)]
mod lock_tests {
    use super::*;

    #[test]
    fn a_dropped_lock_is_free_while_a_copy_of_its_handle_lives_on() {
        // Catches (REN-2117): a stale-grant notice skipped on Linux CI because a
        // process spawned on another thread still held a copy of the lock's handle.
        let home =
            std::env::temp_dir().join(format!("lock-copy-{}", crate::oauth::random_b64(12)));
        let store = Store::new(&Account {
            home: home.clone(),
            issuer: "http://127.0.0.1:1".into(),
        });
        let lock = store.lock().unwrap();
        let copy = lock.0.try_clone().unwrap();
        drop(lock);
        assert!(store.lock_for(Duration::ZERO).is_ok());
        drop(copy);
        std::fs::remove_dir_all(home).unwrap();
    }
}

#[cfg(test)]
mod release_gate_tests {
    use super::*;

    fn env(store: Option<&str>) -> HashMap<String, String> {
        store
            .map(|s| HashMap::from([("IMPECCABLE_CREDENTIAL_STORE".to_string(), s.to_string())]))
            .unwrap_or_default()
    }

    #[test]
    fn a_build_from_source_never_calls_into_the_keychain() {
        // Catches (REN-2638): every fresh unsigned build is a new app to macOS
        // Keychain, so a source build reading the sign-in prompted on Paul's screen.
        // Tests carry no release marker, so they are such a build.
        assert!(!keychain::AVAILABLE);
        assert_eq!(requested_backend(&env(None)), Ok(Backend::File));
        assert_eq!(requested_backend(&env(Some("file"))), Ok(Backend::File));
        let asked = requested_backend(&env(Some("keychain"))).unwrap_err();
        assert!(asked.contains("IMPECCABLE_CREDENTIAL_STORE=file"), "{asked}");
        // The gate answers before the OS is asked; delete finds nothing to remove.
        assert!(keychain::get(SERVICE, "gate test").is_err());
        assert!(keychain::set(SERVICE, "gate test", b"x").is_err());
        assert_eq!(keychain::delete(SERVICE, "gate test"), Ok(()));
    }

    #[test]
    fn a_release_build_still_keeps_sign_ins_in_the_keychain() {
        assert_eq!(requested_backend_for(&env(None), true, true), Ok(Backend::Keychain));
        assert_eq!(requested_backend_for(&env(Some("keychain")), true, true), Ok(Backend::Keychain));
        assert_eq!(requested_backend_for(&env(Some("file")), true, true), Ok(Backend::File));
        // A system with no keychain at all keeps its own answer.
        assert_eq!(requested_backend_for(&env(None), false, false), Ok(Backend::File));
        assert!(requested_backend_for(&env(Some("keychain")), false, false)
            .unwrap_err()
            .starts_with("This system has no keychain"));
    }

    #[test]
    fn a_keychain_sign_in_reads_as_signed_out_in_a_build_from_source() {
        let home = std::env::temp_dir().join(format!("gate-{}", crate::oauth::random_b64(12)));
        let store = Store::new(&Account { home: home.clone(), issuer: "http://127.0.0.1:1".into() });
        let kept = State {
            foundations: false,
            taste: true,
            schema: 1,
            scopes: Vec::new(),
            issuer: "http://127.0.0.1:1".into(),
            generation: 3,
            signed_in: true,
            backend: Backend::Keychain,
            token_endpoint: String::new(),
            revocation_endpoint: None,
            login: 3,
            signed_out_at: 0,
        };
        store.write_state(&kept).unwrap();
        let read = store.state().unwrap();
        assert!(!read.signed_in);
        assert_eq!(read.generation, 3);
        assert!(store.keychain_unread());
        assert!(matches!(
            crate::session::Session::load(&store.account),
            Err(crate::session::SessionError::NotSignedIn)
        ));
        // A file sign-in reads as it is.
        store.write_state(&State { backend: Backend::File, ..kept }).unwrap();
        assert!(store.state().unwrap().signed_in);
        assert!(!store.keychain_unread());
        let _ = fs::remove_dir_all(home);
    }
}
