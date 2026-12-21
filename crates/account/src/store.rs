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
    /// Immutable account subject (`sub`) returned by the account service at
    /// sign-in (and refresh), used to bind local upload consent to one account
    /// across same-person re-logins while clearing on account switches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    /// The generation of the latest logout, carried through every later
    /// sign-in and refresh, so a sign-in that started before it can tell.
    #[serde(default)]
    pub signed_out_at: u64,
    /// Set when an unsigned macOS release build defaulted or moved a sign-in to
    /// the file store until Developer ID signing lands. Explicit
    /// `IMPECCABLE_CREDENTIAL_STORE=file` sign-ins keep this `false` so they
    /// are never auto-migrated later.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub file_until_signed: bool,
    /// Set when a sign-in moved from the file store back to the OS keychain so
    /// a failed delete or crash before `credentials.json` is unlinked and
    /// synced is retried on later loads.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pending_file_cleanup: bool,
    /// Set durably under the lifecycle lock BEFORE an unsigned macOS release
    /// build's single interactive Keychain read to move an existing Keychain
    /// sign-in to the private file store. Once set, the CLI never prompts the
    /// macOS Keychain again for this sign-in until a fresh login or a
    /// Developer ID-signed build clears it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keychain_migration_attempted: bool,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ChosenBackend {
    pub backend: Backend,
    pub file_until_signed: bool,
}

/// Which backend a new sign-in uses: `IMPECCABLE_CREDENTIAL_STORE=file` or
/// `keychain`, else the platform's keychain where this build may use one (or the
/// file store on unsigned macOS release builds until Developer ID signing lands).
pub fn chosen_backend(env: &HashMap<String, String>) -> Result<Backend, String> {
    chosen_backend_choice(env).map(|c| c.backend)
}

pub(crate) fn chosen_backend_choice(
    env: &HashMap<String, String>,
) -> Result<ChosenBackend, String> {
    let chosen = requested_backend(env)?;
    if chosen.backend == Backend::File {
        windows_file_backend_allowed(env)?;
    }
    Ok(chosen)
}

/// Explicit `IMPECCABLE_CREDENTIAL_STORE` override from a raw env string.
pub(crate) fn parse_credential_store_override(raw: &str) -> Option<Backend> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "file" => Some(Backend::File),
        "keychain" => Some(Backend::Keychain),
        _ => None,
    }
}

/// Explicit `IMPECCABLE_CREDENTIAL_STORE` override from the current process env.
pub(crate) fn env_credential_store_override() -> Option<Backend> {
    std::env::var("IMPECCABLE_CREDENTIAL_STORE")
        .ok()
        .and_then(|v| parse_credential_store_override(&v))
}

/// Whether a raw `IMPECCABLE_NO_KEYCHAIN_PROMPT` env value disables all
/// interactive OS keychain operations.
pub(crate) fn parse_no_keychain_prompt(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes"
    )
}

/// True when `IMPECCABLE_NO_KEYCHAIN_PROMPT` is truthy in the current process
/// environment, forcing every Keychain operation across every verb to be
/// strictly non-interactive (zero macOS Keychain dialogs).
pub fn no_keychain_prompt() -> bool {
    std::env::var("IMPECCABLE_NO_KEYCHAIN_PROMPT")
        .ok()
        .is_some_and(|v| parse_no_keychain_prompt(&v))
}

/// [`no_keychain_prompt`], consulting `env` first when a caller passes an
/// explicit environment map.
pub fn no_keychain_prompt_in(env: &HashMap<String, String>) -> bool {
    env.get("IMPECCABLE_NO_KEYCHAIN_PROMPT")
        .map_or_else(no_keychain_prompt, |v| parse_no_keychain_prompt(v))
}

/// True on an unsigned macOS release build: new sign-ins default to the file
/// store (`file_until_signed: true`) and existing Keychain sign-ins move once
/// to the file store until Developer ID signing lands.
pub(crate) fn macos_unsigned_release() -> bool {
    #[cfg(target_os = "macos")]
    {
        RELEASE_BUILD && !os_keychain::macos_developer_id_signed()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// True on a Developer ID-signed macOS release build: sign-ins placed in the
/// file store temporarily (`file_until_signed: true`) return to the macOS
/// Keychain automatically on interactive `Session::load`.
pub(crate) fn macos_signed_release() -> bool {
    #[cfg(target_os = "macos")]
    {
        RELEASE_BUILD && os_keychain::macos_developer_id_signed()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

pub(crate) fn default_keychain_unlocked() -> bool {
    keychain::is_unlocked_noninteractive()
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

fn requested_backend(env: &HashMap<String, String>) -> Result<ChosenBackend, String> {
    let macos_unsigned = macos_unsigned_release();
    let explicit_keychain = env
        .get("IMPECCABLE_CREDENTIAL_STORE")
        .is_some_and(|v| parse_credential_store_override(v) == Some(Backend::Keychain));
    let probe = if keychain::AVAILABLE && (!macos_unsigned || explicit_keychain) {
        os_keychain::default_keychain_state()
    } else {
        DefaultKeychain::Unlocked
    };
    requested_backend_for(
        env,
        keychain::AVAILABLE,
        os_keychain::AVAILABLE,
        macos_unsigned,
        probe,
    )
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DefaultKeychain {
    /// Default keychain is present and unlocked (or the OS backend doesn't use macOS keychains).
    Unlocked,
    /// Default keychain exists but is locked.
    Locked,
    /// No usable default keychain in this session (changed HOME, sandbox, SSH, deleted file).
    Missing(i32),
}

/// `keychain`: this build may use the OS keychain; `os`: the OS has one;
/// `macos_unsigned_release`: this is a macOS release build without a Developer ID
/// signature; `probe`: live availability of the default keychain in this session.
fn requested_backend_for(
    env: &HashMap<String, String>,
    keychain: bool,
    os: bool,
    macos_unsigned_release: bool,
    probe: DefaultKeychain,
) -> Result<ChosenBackend, String> {
    let chosen = |backend, file_until_signed| {
        Ok(ChosenBackend {
            backend,
            file_until_signed,
        })
    };
    match env
        .get("IMPECCABLE_CREDENTIAL_STORE")
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("file") => chosen(Backend::File, false),
        Some("keychain") if keychain => match probe {
            DefaultKeychain::Unlocked | DefaultKeychain::Locked => chosen(Backend::Keychain, false),
            DefaultKeychain::Missing(code) => Err(keychain_error("write", code)),
        },
        Some("keychain") if os => Err(
            "This impeccable was built from source, so it never uses the keychain; set IMPECCABLE_CREDENTIAL_STORE=file and IMPECCABLE_HOME to a scratch folder"
                .into(),
        ),
        Some("keychain") => Err(
            "This system has no keychain the CLI can use; set IMPECCABLE_CREDENTIAL_STORE=file"
                .into(),
        ),
        Some("") | None => {
            if keychain && macos_unsigned_release {
                chosen(Backend::File, true)
            } else if keychain && !matches!(probe, DefaultKeychain::Missing(_)) {
                chosen(Backend::Keychain, false)
            } else {
                chosen(Backend::File, false)
            }
        }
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

    pub(crate) fn try_recorded_state(&self) -> Result<Option<State>, String> {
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
            Backend::Keychain => {
                if no_keychain_prompt() {
                    return self.try_secret_noninteractive(state);
                }
                if macos_unsigned_release()
                    && env_credential_store_override() != Some(Backend::Keychain)
                {
                    return Err(
                        "refusing interactive macOS keychain read on an unsigned release build; sign in again to store credentials privately in ~/.impeccable".into(),
                    );
                }
                keychain::get(SERVICE, &self.keychain_account())?
            }
        };
        Ok(bytes.and_then(|b| serde_json::from_slice(&b).ok()))
    }

    /// The single permitted interactive Keychain read on an unsigned macOS
    /// release build: caller MUST hold the lifecycle lock and MUST have already
    /// durably persisted `state.keychain_migration_attempted = true` to disk.
    pub(crate) fn try_secret_for_migration(
        &self,
        _lock: &Lock,
        state: &State,
    ) -> Result<Option<Secret>, String> {
        if !state.signed_in || state.backend != Backend::Keychain {
            return Ok(None);
        }
        if no_keychain_prompt() {
            return self.try_secret_noninteractive(state);
        }
        if !state.keychain_migration_attempted
            || !self.try_recorded_state()?.is_some_and(|disk| {
                disk.signed_in
                    && disk.backend == Backend::Keychain
                    && disk.keychain_migration_attempted
                    && disk.generation == state.generation
            })
        {
            return Err(
                "refusing interactive keychain migration read before recording one-shot marker"
                    .into(),
            );
        }
        let bytes = keychain::get(SERVICE, &self.keychain_account())?;
        Ok(bytes.and_then(|b| serde_json::from_slice(&b).ok()))
    }

    /// Background uploads must never ask for Keychain approval.
    pub(crate) fn try_secret_noninteractive(
        &self,
        state: &State,
    ) -> Result<Option<Secret>, String> {
        if !state.signed_in {
            return Ok(None);
        }
        #[cfg(target_os = "macos")]
        if state.backend == Backend::Keychain {
            return Ok(
                keychain::get_noninteractive(SERVICE, &self.keychain_account())?
                    .and_then(|b| serde_json::from_slice(&b).ok()),
            );
        }
        #[cfg(not(target_os = "macos"))]
        if state.backend == Backend::Keychain && no_keychain_prompt() {
            return Err(
                "interactive keychain read disabled by IMPECCABLE_NO_KEYCHAIN_PROMPT".into(),
            );
        }
        self.try_secret(state)
    }

    /// Read a private file-store secret copy if one exists beside `state.json`
    /// for the same sign-in generation. Used during non-interactive logout so a
    /// Keychain sign-in whose file copy is present can still revoke its grant.
    pub(crate) fn file_secret_fallback(&self, state: &State) -> Option<Secret> {
        read_private(&self.dir.join("credentials.json"))
            .ok()
            .flatten()
            .and_then(|b| serde_json::from_slice::<Secret>(&b).ok())
            .filter(|sec| sec.generation == state.generation)
    }

    /// Whether a non-interactive caller (MCP server, background worker) can
    /// save a rotated token to `state.backend` without raising a keychain UI.
    /// Checked before spending a single-use refresh token on the server.
    pub(crate) fn can_save_noninteractive(&self, state: &State) -> bool {
        match state.backend {
            Backend::File => true,
            Backend::Keychain => keychain::is_unlocked_noninteractive(),
        }
    }

    /// Write a secret and then the state naming it (caller holds the lock).
    /// The secret goes first: a rotated refresh token is never lost to a
    /// crash between the two writes.
    pub fn save(&self, _lock: &Lock, state: &State, secret: &Secret) -> Result<(), String> {
        self.ensure_dir()?;
        let bytes = serde_json::to_vec(secret).map_err(|e| e.to_string())?;
        match state.backend {
            Backend::File => {
                write_private(&self.dir.join("credentials.json"), &bytes)?;
                let mut committed = state.clone();
                committed.pending_file_cleanup = false;
                self.write_state(&committed)?;
                let _ = self.remove_keychain_secret_noninteractive();
            }
            Backend::Keychain => {
                if no_keychain_prompt() {
                    return self.save_noninteractive(_lock, state, secret);
                }
                if macos_unsigned_release()
                    && env_credential_store_override() != Some(Backend::Keychain)
                {
                    return Err(
                        "refusing interactive macOS keychain write on an unsigned release build"
                            .into(),
                    );
                }
                let needs_file_cleanup = state.pending_file_cleanup || self.has_credentials_files();
                keychain::set(SERVICE, &self.keychain_account(), &bytes)?;
                let mut committed = state.clone();
                committed.pending_file_cleanup = needs_file_cleanup;
                self.write_state(&committed)?;
                if needs_file_cleanup {
                    // Check the delete and sync the directory; if either fails,
                    // `pending_file_cleanup` stays true on disk for later loads to retry.
                    let _ = self.finish_pending_file_cleanup(_lock, &mut committed);
                }
            }
        }
        Ok(())
    }

    /// [`Store::save`] for a non-interactive caller (MCP server, background
    /// worker): never triggers a macOS Keychain dialog.
    pub(crate) fn save_noninteractive(
        &self,
        _lock: &Lock,
        state: &State,
        secret: &Secret,
    ) -> Result<(), String> {
        let mut next = state.clone();
        self.save_noninteractive_tracking(_lock, &mut next, secret)
    }

    /// [`Store::save_noninteractive`], updating `state.pending_file_cleanup` to
    /// reflect whether old `credentials.json` cleanup finished or remains pending.
    pub(crate) fn save_noninteractive_tracking(
        &self,
        _lock: &Lock,
        state: &mut State,
        secret: &Secret,
    ) -> Result<(), String> {
        self.ensure_dir()?;
        let bytes = serde_json::to_vec(secret).map_err(|e| e.to_string())?;
        match state.backend {
            Backend::File => {
                write_private(&self.dir.join("credentials.json"), &bytes)?;
                state.pending_file_cleanup = false;
                self.write_state(state)?;
                let _ = self.remove_keychain_secret_noninteractive();
            }
            Backend::Keychain => {
                let needs_file_cleanup = state.pending_file_cleanup || self.has_credentials_files();
                keychain::set_noninteractive(SERVICE, &self.keychain_account(), &bytes)?;
                // Verify the written Keychain item can be read back without user
                // interaction before committing state.json or deleting credentials.json.
                self.verify_keychain_readback_noninteractive(secret)?;
                state.pending_file_cleanup = needs_file_cleanup;
                self.write_state(state)?;
                if needs_file_cleanup {
                    let _ = self.finish_pending_file_cleanup(_lock, state);
                }
            }
        }
        Ok(())
    }

    fn verify_keychain_readback_noninteractive(&self, expected: &Secret) -> Result<(), String> {
        let raw = {
            #[cfg(target_os = "macos")]
            {
                keychain::get_noninteractive(SERVICE, &self.keychain_account())?
            }
            #[cfg(not(target_os = "macos"))]
            {
                keychain::get(SERVICE, &self.keychain_account())?
            }
        };
        let verified = raw
            .as_deref()
            .and_then(|b| serde_json::from_slice::<Secret>(b).ok())
            .is_some_and(|s| s == *expected);
        if !verified {
            return Err("keychain item could not be verified without user interaction".into());
        }
        Ok(())
    }

    fn is_credentials_staging_name(name: &str) -> bool {
        name.starts_with(".credentials.json.") && name.ends_with(".tmp")
    }

    fn has_credentials_files(&self) -> bool {
        if fs::symlink_metadata(self.dir.join("credentials.json")).is_ok() {
            return true;
        }
        fs::read_dir(&self.dir).ok().is_some_and(|entries| {
            entries.flatten().any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(Self::is_credentials_staging_name)
            })
        })
    }

    fn remove_credentials_file_synced(&self) -> Result<(), String> {
        match fs::remove_file(self.dir.join("credentials.json")) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("could not delete the stored sign-in: {e}")),
        }
        match fs::read_dir(&self.dir) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    if entry
                        .file_name()
                        .to_str()
                        .is_some_and(Self::is_credentials_staging_name)
                    {
                        match fs::remove_file(entry.path()) {
                            Ok(()) => {}
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                            Err(e) => {
                                return Err(format!(
                                    "could not delete abandoned sign-in staging file: {e}"
                                ))
                            }
                        }
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("could not scan sign-in directory: {e}")),
        }
        #[cfg(unix)]
        sync_dir(&self.dir)
            .map_err(|e| format!("could not sync the sign-in directory: {e}"))?;
        Ok(())
    }

    /// Remove a leftover `credentials.json` (and any abandoned `.credentials.json.*.tmp`
    /// staging files) after returning to the OS keychain, sync the account directory so
    /// the unlink is durable, and clear `pending_file_cleanup` on disk only once both
    /// succeed. When the OS keychain is available, verifies the Keychain secret is
    /// readable without interaction before deleting the file copy.
    pub(crate) fn finish_pending_file_cleanup(
        &self,
        _lock: &Lock,
        state: &mut State,
    ) -> Result<(), String> {
        if state.backend != Backend::Keychain || !state.pending_file_cleanup {
            return Ok(());
        }
        if keychain::AVAILABLE {
            let readable = self
                .try_secret_noninteractive(state)?
                .is_some_and(|s| s.generation == state.generation);
            if !readable {
                return Err("keychain item could not be verified without user interaction".into());
            }
        }
        self.remove_credentials_file_synced()?;
        state.pending_file_cleanup = false;
        self.write_state(state)?;
        Ok(())
    }

    fn remove_keychain_secret_noninteractive(&self) -> Result<KeychainDeleteOutcome, String> {
        if keychain::AVAILABLE {
            keychain::delete_noninteractive(SERVICE, &self.keychain_account())
        } else {
            Ok(KeychainDeleteOutcome::Removed)
        }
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
        crate::taste::clear_bg_paused(&self.account);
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
    /// removed (caller holds the lock). When the previous sign-in was in the
    /// file store (or absent), never fail or prompt on a locked/missing OS
    /// keychain.
    pub fn sign_out(
        &self,
        _lock: &Lock,
        previous: Option<&State>,
        fallback: Backend,
    ) -> Result<(), String> {
        self.sign_out_report(_lock, previous, fallback).map(|_| ())
    }

    pub(crate) fn sign_out_report(
        &self,
        _lock: &Lock,
        previous: Option<&State>,
        fallback: Backend,
    ) -> Result<SignOutCleanup, String> {
        self.write_tombstone(_lock, previous, fallback)?;
        self.remove_secret_after_sign_out(
            previous.map(|s| s.backend),
            keychain::AVAILABLE,
            macos_unsigned_release() || no_keychain_prompt(),
            || keychain::delete(SERVICE, &self.keychain_account()),
            || keychain::delete_noninteractive(SERVICE, &self.keychain_account()),
        )
    }

    fn remove_secret_after_sign_out(
        &self,
        previous_backend: Option<Backend>,
        keychain_available: bool,
        macos_unsigned: bool,
        delete_interactive: impl FnOnce() -> Result<(), String>,
        delete_noninteractive: impl FnOnce() -> Result<KeychainDeleteOutcome, String>,
    ) -> Result<SignOutCleanup, String> {
        self.remove_credentials_file_synced()?;
        let mut cleanup = SignOutCleanup::default();
        if previous_backend == Some(Backend::Keychain) && !macos_unsigned {
            if keychain_available {
                delete_interactive()?;
            }
        } else if keychain_available {
            // Best-effort cleanup of any stale keychain entry when signing out
            // of a file-backed store, an empty store, or on an unsigned macOS
            // release build; never fail or prompt on a missing/locked keychain.
            let deleted = delete_noninteractive();
            if previous_backend == Some(Backend::Keychain)
                && !matches!(deleted, Ok(KeychainDeleteOutcome::Removed))
            {
                cleanup.keychain_delete_skipped = true;
            }
        }
        Ok(cleanup)
    }

    /// [`Store::sign_out`] for a non-interactive caller (MCP server, background
    /// worker): writes the tombstone and removes the stored secret without
    /// ever triggering a macOS Keychain dialog.
    pub(crate) fn sign_out_noninteractive(
        &self,
        _lock: &Lock,
        previous: Option<&State>,
        fallback: Backend,
    ) -> Result<(), String> {
        self.sign_out_noninteractive_report(_lock, previous, fallback)
            .map(|_| ())
    }

    pub(crate) fn sign_out_noninteractive_report(
        &self,
        _lock: &Lock,
        previous: Option<&State>,
        fallback: Backend,
    ) -> Result<SignOutCleanup, String> {
        self.write_tombstone(_lock, previous, fallback)?;
        self.remove_credentials_file_synced()?;
        let kc_removed = if keychain::AVAILABLE {
            matches!(
                self.remove_keychain_secret_noninteractive(),
                Ok(KeychainDeleteOutcome::Removed)
            )
        } else {
            true
        };
        let keychain_delete_skipped =
            previous.is_some_and(|s| s.backend == Backend::Keychain) && !kc_removed;
        Ok(SignOutCleanup {
            keychain_delete_skipped,
        })
    }

    fn write_tombstone(
        &self,
        _lock: &Lock,
        previous: Option<&State>,
        fallback: Backend,
    ) -> Result<(), String> {
        let generation = previous.map(|s| s.generation + 1).unwrap_or(1);
        let tomb = State {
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
            subject: None,
            file_until_signed: false,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
        };
        self.write_state(&tomb)?;
        // A signed-out person keeps no plan for `context` to name.
        crate::plan_hint::clear(&self.account);
        crate::design_file::clear(&self.account);
        self.clear_taste(_lock);
        Ok(())
    }
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    fs::File::open(dir)?.sync_all()
}

#[cfg(target_os = "macos")]
mod macos_acl {
    use std::ffi::c_void;
    use std::os::unix::io::RawFd;

    const ACL_TYPE_EXTENDED: u32 = 0x0000_0100;
    const ACL_FIRST_ENTRY: libc::c_int = 0;

    unsafe extern "C" {
        fn acl_init(count: libc::c_int) -> *mut c_void;
        fn acl_free(obj_p: *mut c_void) -> libc::c_int;
        fn acl_get_fd_np(fd: libc::c_int, acl_type: u32) -> *mut c_void;
        fn acl_set_fd_np(fd: libc::c_int, acl: *mut c_void, acl_type: u32) -> libc::c_int;
        fn acl_get_entry(
            acl: *mut c_void,
            entry_id: libc::c_int,
            entry_p: *mut *mut c_void,
        ) -> libc::c_int;
    }

    struct OwnedAcl(*mut c_void);
    impl Drop for OwnedAcl {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` came from `acl_init` or `acl_get_fd_np`.
                unsafe {
                    acl_free(self.0);
                }
            }
        }
    }

    /// Clear any extended (including inherited) macOS ACL on `fd`, then verify
    /// no extended ACL entries remain. Fails closed if ACLs cannot be established
    /// on this filesystem so secrets are never written with an inherited sharing ACL.
    pub(crate) fn clear_and_verify_fd(fd: RawFd) -> std::io::Result<()> {
        // SAFETY: `acl_init(0)` allocates an empty ACL.
        let empty = unsafe { acl_init(0) };
        if empty.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let _guard = OwnedAcl(empty);
        // SAFETY: `fd` is an open descriptor and `empty` is a valid empty ACL.
        if unsafe { acl_set_fd_np(fd, empty, ACL_TYPE_EXTENDED) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        verify_empty_fd(fd)
    }

    /// Verify `fd` carries no extended macOS ACL entries.
    pub(crate) fn verify_empty_fd(fd: RawFd) -> std::io::Result<()> {
        // SAFETY: `__error()` returns the thread-local errno pointer on macOS.
        unsafe {
            *libc::__error() = 0;
        }
        // SAFETY: `fd` is an open descriptor.
        let acl = unsafe { acl_get_fd_np(fd, ACL_TYPE_EXTENDED) };
        if acl.is_null() {
            let err = std::io::Error::last_os_error();
            if matches!(err.raw_os_error(), None | Some(0) | Some(libc::ENOENT)) {
                return Ok(());
            }
            return Err(err);
        }
        let _guard = OwnedAcl(acl);
        let mut entry: *mut c_void = std::ptr::null_mut();
        // SAFETY: `acl` is non-null and `entry` is valid output storage.
        if unsafe { acl_get_entry(acl, ACL_FIRST_ENTRY, &mut entry) } == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "extended macOS ACL is present",
            ));
        }
        Ok(())
    }
}

/// Create (or check) a directory only this user can enter.
pub fn private_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    #[cfg(not(unix))]
    {
        let meta = fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(format!("{} is not a plain directory", dir.display()));
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        use std::os::unix::io::AsRawFd;
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { libc::getuid() };
        let open_dir = || {
            fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
                .open(dir)
        };
        let d = match open_dir() {
            Ok(d) => d,
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                // An owned directory whose mode is 0000/0300 cannot be opened
                // read-only until its permissions are repaired. Verify it is a
                // plain owned directory, repair mode without following symlinks,
                // then re-open with O_NOFOLLOW | O_DIRECTORY.
                let lmeta = fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
                if lmeta.file_type().is_symlink() || !lmeta.is_dir() {
                    return Err(format!("{} is not a plain directory", dir.display()));
                }
                if lmeta.uid() != uid {
                    return Err(format!("{} belongs to another user", dir.display()));
                }
                #[cfg(target_os = "macos")]
                {
                    use std::ffi::CString;
                    use std::os::unix::ffi::OsStrExt;
                    let c_path = CString::new(dir.as_os_str().as_bytes())
                        .map_err(|_| format!("{} is not a valid path", dir.display()))?;
                    // SAFETY: `c_path` is a valid NUL-terminated path and
                    // AT_SYMLINK_NOFOLLOW refuses symlinks in the kernel.
                    if unsafe {
                        libc::fchmodat(
                            libc::AT_FDCWD,
                            c_path.as_ptr(),
                            0o700,
                            libc::AT_SYMLINK_NOFOLLOW,
                        )
                    } != 0
                    {
                        return Err(std::io::Error::last_os_error().to_string());
                    }
                }
                #[cfg(not(target_os = "macos"))]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
                        .map_err(|e| e.to_string())?;
                }
                open_dir().map_err(|_| format!("{} is not a plain directory", dir.display()))?
            }
            Err(_) => return Err(format!("{} is not a plain directory", dir.display())),
        };
        let meta = d.metadata().map_err(|e| e.to_string())?;
        if meta.uid() != uid {
            return Err(format!("{} belongs to another user", dir.display()));
        }
        if meta.mode() & 0o777 != 0o700 {
            // SAFETY: `d` is an open directory descriptor owned by this user.
            if unsafe { libc::fchmod(d.as_raw_fd(), 0o700) } != 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
        }
        #[cfg(target_os = "macos")]
        macos_acl::clear_and_verify_fd(d.as_raw_fd())
            .map_err(|e| format!("{} could not establish a private ACL: {e}", dir.display()))?;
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
        #[cfg(target_os = "macos")]
        macos_acl::verify_empty_fd(std::os::unix::io::AsRawFd::as_raw_fd(&f))
            .map_err(|_| format!("{} is not private to this user", path.display()))?;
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
        // Strip any inherited macOS ACL on the open descriptor BEFORE writing
        // secret bytes so they never exist on disk under a sharing ACL.
        #[cfg(target_os = "macos")]
        macos_acl::clear_and_verify_fd(std::os::unix::io::AsRawFd::as_raw_fd(&f))?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&temp, path)?;
        // The rename itself survives a power loss only once the directory is synced.
        #[cfg(unix)]
        sync_dir(parent)?;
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
    let file = format!(
        "To keep the sign-in in ~/.impeccable instead, run: IMPECCABLE_CREDENTIAL_STORE=file {}",
        crate::next_step::login_command_here()
    );
    // Sign-out advice must finish signing out, never sign back in.
    if action == "delete" {
        return match code {
            // No keychain in this session: no prompt can appear, so retrying here can't work.
            -25307 | -25294 | -60006 => format!(
                "this session has no macOS keychain to remove the sign-in from ({code}), as over SSH or with a changed HOME. Run npx impeccable logout from a terminal on the Mac itself"
            ),
            _ => format!(
                "macOS wouldn't let the CLI remove its keychain entry ({code}). Unlock your keychain or choose Allow if asked, then run npx impeccable logout again"
            ),
        };
    }
    match code {
        // errSecNoDefaultKeychain; errSecNoSuchKeychain; errAuthorizationCanceled,
        // which is what a write returns when HOME has no keychain (measured on macOS 27)
        -25307 | -25294 | -60006 => format!(
            "macOS wouldn't let the CLI {action} its keychain here (no keychain in this session, as over SSH or with a changed HOME, or its prompt was declined). {file}"
        ),
        // errSecInteractionNotAllowed, errSecAuthFailed: locked, and no way to ask
        -25308 | -25293 => format!(
            "the macOS keychain is locked and can't ask to unlock here. Unlock it and try again, or {}",
            file.replacen("To keep", "to keep", 1)
        ),
        // errSecUserCanceled
        -128 => format!(
            "the keychain prompt was declined. Run {} again and choose Allow. {file}",
            crate::next_step::login_command_here()
        ),
        code => format!("keychain {action} failed ({code}). {file}"),
    }
}

/// The one way to the OS keychain: shut in every build but a release one, so
/// a build from source never calls into it at all.
mod keychain {
    use super::{os_keychain as os, DefaultKeychain};
    pub const AVAILABLE: bool = super::RELEASE_BUILD && os::AVAILABLE;
    const SHUT: &str = "this impeccable was built from source, so it never uses the keychain";

    pub fn is_unlocked_noninteractive() -> bool {
        AVAILABLE && os::default_keychain_state() == DefaultKeychain::Unlocked
    }
    pub fn get(service: &str, account: &str) -> Result<Option<Vec<u8>>, String> {
        if !AVAILABLE {
            return Err(SHUT.into());
        }
        if super::no_keychain_prompt() {
            #[cfg(target_os = "macos")]
            return os::get_noninteractive(service, account);
            #[cfg(not(target_os = "macos"))]
            return Err("interactive keychain read disabled by IMPECCABLE_NO_KEYCHAIN_PROMPT".into());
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
        if super::no_keychain_prompt() {
            return os::set_noninteractive(service, account, secret);
        }
        os::set(service, account, secret)
    }
    pub fn set_noninteractive(service: &str, account: &str, secret: &[u8]) -> Result<(), String> {
        if !AVAILABLE {
            return Err(SHUT.into());
        }
        os::set_noninteractive(service, account, secret)
    }
    pub fn delete(service: &str, account: &str) -> Result<(), String> {
        if !AVAILABLE {
            return Ok(());
        }
        if super::no_keychain_prompt() {
            return os::delete_noninteractive(service, account).map(|_| ());
        }
        os::delete(service, account)
    }
    pub fn delete_noninteractive(
        service: &str,
        account: &str,
    ) -> Result<super::KeychainDeleteOutcome, String> {
        if !AVAILABLE {
            return Ok(super::KeychainDeleteOutcome::Removed);
        }
        os::delete_noninteractive(service, account)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeychainDeleteOutcome {
    /// Entry was deleted, or no Keychain / no matching entry existed.
    Removed,
    /// Keychain was locked or required user interaction, so the entry could not
    /// be deleted non-interactively.
    Skipped,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SignOutCleanup {
    /// True when a Keychain-backed sign-in's Keychain entry could not be
    /// removed non-interactively and may still sit in Keychain.
    pub(crate) keychain_delete_skipped: bool,
}

#[cfg(target_os = "macos")]
mod os_keychain {
    use super::DefaultKeychain;
    use security_framework::os::macos::keychain::SecKeychain;
    use security_framework::passwords;
    use std::ffi::c_void;
    use std::sync::{Mutex, OnceLock};

    pub const AVAILABLE: bool = true;
    /// Apple's Developer ID Application code-signing requirement (Developer ID
    /// intermediate CA OID `1.2.840.113635.100.6.2.6` and Developer ID
    /// Application leaf OID `1.2.840.113635.100.6.1.13`).
    const DEVELOPER_ID_REQUIREMENT: &str = "anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] and certificate leaf[field.1.2.840.113635.100.6.1.13]";
    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

    static DEVELOPER_ID_SIGNED: OnceLock<bool> = OnceLock::new();
    // errSecItemNotFound
    const NOT_FOUND: i32 = -25300;
    // errSecInteractionNotAllowed, errSecAuthFailed, errSecUserCanceled,
    // errSecNoDefaultKeychain, errSecNoSuchKeychain
    const INTERACTION_NOT_ALLOWED: i32 = -25308;
    const AUTH_FAILED: i32 = -25293;
    const USER_CANCELED: i32 = -128;
    const NO_DEFAULT_KEYCHAIN: i32 = -25307;
    const NO_SUCH_KEYCHAIN: i32 = -25294;
    // <Security/SecKeychain.h>: kSecUnlockStateStatus
    const K_SEC_UNLOCK_STATE_STATUS: u32 = 1;

    /// `SecKeychainSetUserInteractionAllowed` is process-global; serialize
    /// every guarded call so two threads cannot race enabling/disabling UI.
    static KEYCHAIN_UI_LOCK: Mutex<()> = Mutex::new(());

    #[link(name = "Security", kind = "framework")]
    extern "C" {
        fn SecKeychainCopyDefault(keychain: *mut *mut c_void) -> i32;
        fn SecKeychainGetStatus(keychain: *mut c_void, status: *mut u32) -> i32;
        fn SecCodeCopySelf(flags: u32, self_code: *mut *mut c_void) -> i32;
        fn SecRequirementCreateWithString(
            text: *const c_void,
            flags: u32,
            requirement: *mut *mut c_void,
        ) -> i32;
        fn SecCodeCheckValidity(
            code: *mut c_void,
            flags: u32,
            requirement: *mut c_void,
        ) -> i32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringCreateWithBytes(
            alloc: *const c_void,
            bytes: *const u8,
            num_bytes: isize,
            encoding: u32,
            is_external_representation: u8,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    pub(crate) fn create_developer_id_requirement() -> Result<*mut c_void, i32> {
        let bytes = DEVELOPER_ID_REQUIREMENT.as_bytes();
        // SAFETY: `bytes` is valid UTF-8 for the duration of the call; `cf_text`
        // is released before returning.
        let cf_text = unsafe {
            CFStringCreateWithBytes(
                std::ptr::null(),
                bytes.as_ptr(),
                bytes.len() as isize,
                K_CF_STRING_ENCODING_UTF8,
                0,
            )
        };
        if cf_text.is_null() {
            return Err(-1);
        }
        let mut req: *mut c_void = std::ptr::null_mut();
        // SAFETY: `cf_text` is a valid CFStringRef; `req` is an out-pointer.
        let status = unsafe {
            let s = SecRequirementCreateWithString(cf_text, 0, &mut req);
            CFRelease(cf_text);
            s
        };
        if status != 0 || req.is_null() {
            if !req.is_null() {
                // SAFETY: `req` was populated by SecRequirementCreateWithString.
                unsafe { CFRelease(req) };
            }
            return Err(if status != 0 { status } else { -1 });
        }
        Ok(req)
    }

    pub(crate) fn release_cf(ptr: *const c_void) {
        if !ptr.is_null() {
            // SAFETY: caller passes a valid CFTypeRef.
            unsafe { CFRelease(ptr) };
        }
    }

    fn check_developer_id_signed() -> bool {
        let mut code: *mut c_void = std::ptr::null_mut();
        // SAFETY: `code` is an out-pointer; released below if non-null.
        let status = unsafe { SecCodeCopySelf(0, &mut code) };
        if status != 0 || code.is_null() {
            release_cf(code);
            return false;
        }
        let Ok(req) = create_developer_id_requirement() else {
            release_cf(code);
            return false;
        };
        // SAFETY: `code` and `req` are valid non-null CF objects; both released immediately.
        let valid = unsafe {
            let s = SecCodeCheckValidity(code, 0, req);
            CFRelease(req);
            CFRelease(code);
            s == 0
        };
        valid
    }

    /// True only when this running macOS binary carries a valid Apple Developer ID
    /// Application signature. Fails closed to `false` on any Security.framework error.
    pub(crate) fn macos_developer_id_signed() -> bool {
        *DEVELOPER_ID_SIGNED.get_or_init(check_developer_id_signed)
    }

    fn probe_default_keychain_locked() -> DefaultKeychain {
        let mut kc: *mut c_void = std::ptr::null_mut();
        // SAFETY: `kc` is an out-pointer; released with CFRelease on success.
        let copy_status = unsafe { SecKeychainCopyDefault(&mut kc) };
        if copy_status != 0 || kc.is_null() {
            return DefaultKeychain::Missing(if copy_status != 0 {
                copy_status
            } else {
                NO_DEFAULT_KEYCHAIN
            });
        }
        let mut status: u32 = 0;
        // SAFETY: `kc` is a valid SecKeychainRef returned by SecKeychainCopyDefault.
        let get_status = unsafe {
            let s = SecKeychainGetStatus(kc, &mut status);
            CFRelease(kc);
            s
        };
        if get_status != 0 {
            return DefaultKeychain::Missing(get_status);
        }
        if status & K_SEC_UNLOCK_STATE_STATUS != 0 {
            DefaultKeychain::Unlocked
        } else {
            DefaultKeychain::Locked
        }
    }

    fn without_user_interaction<T>(f: impl FnOnce() -> Result<T, i32>) -> Result<T, i32> {
        let _mutex = KEYCHAIN_UI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _guard = SecKeychain::disable_user_interaction().map_err(|e| e.code())?;
        f()
    }

    /// Check whether this session has an unlocked default login keychain
    /// without ever showing a macOS dialog (including "Keychain 'login'
    /// cannot be found … Reset To Defaults" when `HOME` has no login keychain).
    pub(crate) fn default_keychain_state() -> DefaultKeychain {
        without_user_interaction(|| Ok(probe_default_keychain_locked()))
            .unwrap_or(DefaultKeychain::Missing(NO_DEFAULT_KEYCHAIN))
    }

    /// Serialize interactive keychain calls with `KEYCHAIN_UI_LOCK` so no
    /// concurrent non-interactive call can leave `SecKeychainSetUserInteractionAllowed(0)`
    /// active while an interactive call runs. Short-circuit only when no default
    /// keychain exists (changed HOME, sandbox, deleted file); a locked real
    /// keychain keeps its normal interactive behavior.
    fn with_interactive_default<T>(
        action: &str,
        f: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let _mutex = KEYCHAIN_UI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let state = {
            let _guard = SecKeychain::disable_user_interaction()
                .map_err(|e| super::keychain_error(action, e.code()))?;
            probe_default_keychain_locked()
        };
        if let DefaultKeychain::Missing(code) = state {
            return Err(super::keychain_error(action, code));
        }
        f()
    }

    pub fn get(service: &str, account: &str) -> Result<Option<Vec<u8>>, String> {
        with_interactive_default("read", || match passwords::get_generic_password(service, account) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(super::keychain_error("read", e.code())),
        })
    }

    pub fn get_noninteractive(service: &str, account: &str) -> Result<Option<Vec<u8>>, String> {
        use security_framework::item::{ItemClass, ItemSearchOptions, SearchResult};
        let result = without_user_interaction(|| {
            if probe_default_keychain_locked() != DefaultKeychain::Unlocked {
                return Ok(None);
            }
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
                Err(e)
                    if matches!(
                        e.code(),
                        NOT_FOUND
                            | INTERACTION_NOT_ALLOWED
                            | AUTH_FAILED
                            | USER_CANCELED
                            | NO_DEFAULT_KEYCHAIN
                            | NO_SUCH_KEYCHAIN
                    ) =>
                {
                    Ok(None)
                }
                Err(e) => Err(e.code()),
            }
        });
        result.map_err(|code| super::keychain_error("read", code))
    }

    pub fn set(service: &str, account: &str, secret: &[u8]) -> Result<(), String> {
        with_interactive_default("write", || {
            passwords::set_generic_password(service, account, secret)
                .map_err(|e| super::keychain_error("write", e.code()))
        })
    }

    pub fn set_noninteractive(service: &str, account: &str, secret: &[u8]) -> Result<(), String> {
        let result = without_user_interaction(|| match probe_default_keychain_locked() {
            DefaultKeychain::Unlocked => {
                passwords::set_generic_password(service, account, secret).map_err(|e| e.code())
            }
            DefaultKeychain::Locked => Err(INTERACTION_NOT_ALLOWED),
            DefaultKeychain::Missing(code) => Err(code),
        });
        result.map_err(|code| super::keychain_error("write", code))
    }

    pub fn delete(service: &str, account: &str) -> Result<(), String> {
        with_interactive_default("delete", || {
            match passwords::delete_generic_password(service, account) {
                Ok(()) => Ok(()),
                Err(e) if e.code() == NOT_FOUND => Ok(()),
                Err(e) => Err(super::keychain_error("delete", e.code())),
            }
        })
    }

    pub fn delete_noninteractive(
        service: &str,
        account: &str,
    ) -> Result<super::KeychainDeleteOutcome, String> {
        let result = without_user_interaction(|| {
            match probe_default_keychain_locked() {
                DefaultKeychain::Unlocked => {}
                DefaultKeychain::Missing(_) => return Ok(super::KeychainDeleteOutcome::Removed),
                DefaultKeychain::Locked => return Ok(super::KeychainDeleteOutcome::Skipped),
            }
            match passwords::delete_generic_password(service, account) {
                Ok(()) => Ok(super::KeychainDeleteOutcome::Removed),
                Err(e)
                    if matches!(
                        e.code(),
                        NOT_FOUND | NO_DEFAULT_KEYCHAIN | NO_SUCH_KEYCHAIN
                    ) =>
                {
                    Ok(super::KeychainDeleteOutcome::Removed)
                }
                Err(e)
                    if matches!(
                        e.code(),
                        INTERACTION_NOT_ALLOWED | AUTH_FAILED | USER_CANCELED
                    ) =>
                {
                    Ok(super::KeychainDeleteOutcome::Skipped)
                }
                Err(e) => Err(e.code()),
            }
        });
        result.map_err(|code| super::keychain_error("delete", code))
    }
}

/// Windows Credential Manager, generic credentials scoped to this user.
#[cfg(windows)]
mod os_keychain {
    use super::DefaultKeychain;
    pub const AVAILABLE: bool = true;
    use std::ffi::c_void;

    pub(crate) fn default_keychain_state() -> DefaultKeychain {
        DefaultKeychain::Unlocked
    }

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
    pub fn set_noninteractive(service: &str, account: &str, secret: &[u8]) -> Result<(), String> {
        set(service, account, secret)
    }
    pub fn delete_noninteractive(
        service: &str,
        account: &str,
    ) -> Result<super::KeychainDeleteOutcome, String> {
        delete(service, account).map(|()| super::KeychainDeleteOutcome::Removed)
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod os_keychain {
    use super::DefaultKeychain;
    pub const AVAILABLE: bool = false;
    pub(crate) fn default_keychain_state() -> DefaultKeychain {
        DefaultKeychain::Missing(-25307)
    }
    pub fn get(_: &str, _: &str) -> Result<Option<Vec<u8>>, String> {
        Err("no keychain".into())
    }
    pub fn set(_: &str, _: &str, _: &[u8]) -> Result<(), String> {
        Err("no keychain".into())
    }
    pub fn set_noninteractive(_: &str, _: &str, _: &[u8]) -> Result<(), String> {
        Err("no keychain".into())
    }
    pub fn delete(_: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    pub fn delete_noninteractive(
        _: &str,
        _: &str,
    ) -> Result<super::KeychainDeleteOutcome, String> {
        Ok(super::KeychainDeleteOutcome::Removed)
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
        assert_eq!(missing, keychain_error("write", -25294));
        assert!(missing.ends_with(&format!("IMPECCABLE_CREDENTIAL_STORE=file {}", crate::next_step::login_command_here())));
        assert!(keychain_error("read", -25308).starts_with("the macOS keychain is locked"));
        assert!(keychain_error("read", -25308).contains("or to keep the sign-in in ~/.impeccable"));
        assert!(keychain_error("write", -128).starts_with("the keychain prompt was declined"));
        let other = keychain_error("read", -1);
        assert!(other.starts_with("keychain read failed (-1). To keep"));
        // Sign-out advice must never be "sign in": a failed delete says how to finish signing out.
        for code in [-25307, -25294, -60006, -25308, -128, -1] {
            let delete = keychain_error("delete", code);
            assert!(!delete.contains("impeccable login"), "{delete}");
            assert!(delete.contains("impeccable logout"), "{delete}");
            // With no keychain in the session no prompt can appear, so the advice is another terminal.
            let missing = matches!(code, -25307 | -25294 | -60006);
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
        assert_eq!(
            requested_backend(&env(None)),
            Ok(ChosenBackend { backend: Backend::File, file_until_signed: false })
        );
        assert_eq!(
            requested_backend(&env(Some("file"))),
            Ok(ChosenBackend { backend: Backend::File, file_until_signed: false })
        );
        let asked = requested_backend(&env(Some("keychain"))).unwrap_err();
        assert!(asked.contains("IMPECCABLE_CREDENTIAL_STORE=file"), "{asked}");
        // The gate answers before the OS is asked; delete finds nothing to remove.
        assert!(keychain::get(SERVICE, "gate test").is_err());
        assert!(keychain::set(SERVICE, "gate test", b"x").is_err());
        assert_eq!(keychain::delete(SERVICE, "gate test"), Ok(()));
    }

    #[test]
    fn a_release_build_still_keeps_sign_ins_in_the_keychain() {
        let kc = ChosenBackend { backend: Backend::Keychain, file_until_signed: false };
        let file = ChosenBackend { backend: Backend::File, file_until_signed: false };
        let file_temp = ChosenBackend { backend: Backend::File, file_until_signed: true };

        // Signed macOS / Windows release builds default to Keychain.
        assert_eq!(
            requested_backend_for(&env(None), true, true, false, DefaultKeychain::Unlocked),
            Ok(kc)
        );
        assert_eq!(
            requested_backend_for(&env(Some("keychain")), true, true, false, DefaultKeychain::Unlocked),
            Ok(kc)
        );
        assert_eq!(
            requested_backend_for(&env(Some("file")), true, true, false, DefaultKeychain::Unlocked),
            Ok(file)
        );
        // Unsigned macOS release builds default to File with file_until_signed=true when unset,
        // keep file_until_signed=false for explicit =file, and still honor explicit =keychain.
        assert_eq!(
            requested_backend_for(&env(None), true, true, true, DefaultKeychain::Unlocked),
            Ok(file_temp)
        );
        assert_eq!(
            requested_backend_for(&env(None), true, true, true, DefaultKeychain::Locked),
            Ok(file_temp)
        );
        assert_eq!(
            requested_backend_for(&env(Some("file")), true, true, true, DefaultKeychain::Unlocked),
            Ok(file)
        );
        assert_eq!(
            requested_backend_for(&env(Some("keychain")), true, true, true, DefaultKeychain::Unlocked),
            Ok(kc)
        );
        assert_eq!(
            requested_backend_for(&env(Some("keychain")), true, true, true, DefaultKeychain::Locked),
            Ok(kc)
        );
        // A locked real keychain keeps using the keychain on interactive login
        // instead of silently downgrading refresh tokens into a file.
        assert_eq!(
            requested_backend_for(&env(None), true, true, false, DefaultKeychain::Locked),
            Ok(kc)
        );
        assert_eq!(
            requested_backend_for(&env(Some("keychain")), true, true, false, DefaultKeychain::Locked),
            Ok(kc)
        );
        // Without a default keychain at all (changed HOME, sandbox, CI, deleted file),
        // unset falls back quietly to the 0600 file store and explicit `keychain` explains why
        // without ever calling into macOS's missing-keychain dialog.
        for missing in [DefaultKeychain::Missing(-25307), DefaultKeychain::Missing(-25294)] {
            assert_eq!(
                requested_backend_for(&env(None), true, true, false, missing),
                Ok(file)
            );
            let explicit = requested_backend_for(&env(Some("keychain")), true, true, false, missing)
                .unwrap_err();
            assert!(
                explicit.contains("IMPECCABLE_CREDENTIAL_STORE=file"),
                "{missing:?}: {explicit}"
            );
        }
        // A system with no keychain at all keeps its own answer.
        assert_eq!(
            requested_backend_for(&env(None), false, false, false, DefaultKeychain::Missing(-25307)),
            Ok(file)
        );
        assert!(
            requested_backend_for(&env(Some("keychain")), false, false, false, DefaultKeychain::Missing(-25307))
                .unwrap_err()
                .starts_with("This system has no keychain")
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_developer_id_requirement_parses_and_unsigned_binary_fails_closed() {
        let req = os_keychain::create_developer_id_requirement()
            .expect("Apple Developer ID requirement string must parse cleanly");
        os_keychain::release_cf(req);
        // Test binaries are unsigned/ad-hoc signed, never Apple Developer ID signed.
        assert!(!os_keychain::macos_developer_id_signed());
        // Source builds also keep RELEASE_BUILD false, so both release-gated helpers stay false.
        assert!(!macos_unsigned_release());
        assert!(!macos_signed_release());
    }

    #[test]
    fn file_until_signed_is_omitted_when_false_and_defaults_to_false_on_old_state() {
        let state = State {
            taste: false,
            schema: 1,
            scopes: Vec::new(),
            issuer: "https://api.example.test".into(),
            generation: 1,
            signed_in: true,
            backend: Backend::File,
            token_endpoint: "https://api.example.test/oauth/token".into(),
            revocation_endpoint: None,
            login: 1,
            subject: None,
            signed_out_at: 0,
            file_until_signed: false,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
        };
        let raw = serde_json::to_string(&state).unwrap();
        assert!(!raw.contains("file_until_signed"), "{raw}");
        assert!(!raw.contains("pending_file_cleanup"), "{raw}");
        assert!(!raw.contains("keychain_migration_attempted"), "{raw}");
        let parsed: State = serde_json::from_str(&raw).unwrap();
        assert!(!parsed.file_until_signed);
        assert!(!parsed.pending_file_cleanup);
        assert!(!parsed.keychain_migration_attempted);

        let temp = State {
            file_until_signed: true,
            pending_file_cleanup: true,
            keychain_migration_attempted: true,
            ..state
        };
        let raw_temp = serde_json::to_string(&temp).unwrap();
        assert!(raw_temp.contains("\"file_until_signed\":true"), "{raw_temp}");
        assert!(raw_temp.contains("\"pending_file_cleanup\":true"), "{raw_temp}");
        assert!(raw_temp.contains("\"keychain_migration_attempted\":true"), "{raw_temp}");
        let parsed_temp: State = serde_json::from_str(&raw_temp).unwrap();
        assert!(parsed_temp.file_until_signed);
        assert!(parsed_temp.pending_file_cleanup);
        assert!(parsed_temp.keychain_migration_attempted);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_acl_is_stripped_from_private_dir_and_staged_files_and_refused_on_read() {
        use std::os::unix::io::AsRawFd;

        let apply_acl = |path: &Path, spec: &str| {
            let status = std::process::Command::new("/bin/chmod")
                .arg("+a")
                .arg(spec)
                .arg(path)
                .status()
                .expect("run /bin/chmod +a");
            assert!(status.success(), "/bin/chmod +a '{spec}' failed on {}", path.display());
        };

        let root = std::env::temp_dir().join(format!("acl-test-{}", crate::oauth::random_b64(12)));
        fs::create_dir_all(&root).unwrap();
        // Attach an inheritable sharing ACL on the parent directory (simulating
        // an IMPECCABLE_HOME under a shared directory).
        apply_acl(&root, "everyone allow read,file_inherit,directory_inherit");
        let root_fd = fs::File::open(&root).unwrap();
        assert!(
            macos_acl::verify_empty_fd(root_fd.as_raw_fd()).is_err(),
            "verifier must detect the attached sharing ACL on parent dir"
        );

        let sub = root.join("acct");
        private_dir(&sub).unwrap();
        let d = fs::File::open(&sub).unwrap();
        macos_acl::verify_empty_fd(d.as_raw_fd()).expect("private_dir must strip inherited ACL");

        // Writing inside a directory that still carries an inheritable ACL must
        // strip the inherited ACL on the staged file descriptor before writing.
        let file = root.join("credentials.json");
        write_private(&file, b"secret-bytes").unwrap();
        assert_eq!(read_private(&file).unwrap().as_deref(), Some(&b"secret-bytes"[..]));

        // Adding a sharing ACL onto an existing private file must cause read_private to refuse it.
        apply_acl(&file, "everyone allow read");
        assert!(read_private(&file).is_err(), "read_private must refuse a file with a macOS ACL");

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn private_dir_repairs_unreadable_owned_directory() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("repair-dir-{}", crate::oauth::random_b64(12)));
        for mode in [0o000, 0o300] {
            let dir = root.join(format!("mode-{mode:o}"));
            fs::create_dir_all(&dir).unwrap();
            fs::set_permissions(&dir, fs::Permissions::from_mode(mode)).unwrap();
            private_dir(&dir).unwrap();
            let repaired = fs::symlink_metadata(&dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(repaired, 0o700, "mode {mode:o} must be repaired to 0700");
        }
        // Symlinks must still be refused even when unreadable or pointing to a directory.
        let target = root.join("real");
        fs::create_dir_all(&target).unwrap();
        let link = root.join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(private_dir(&link).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn finish_pending_file_cleanup_removes_credentials_and_clears_flag_on_disk() {
        let home = std::env::temp_dir().join(format!("cleanup-{}", crate::oauth::random_b64(12)));
        let store = Store::new(&Account { home: home.clone(), issuer: "http://127.0.0.1:1".into() });
        let lock = store.lock().unwrap();
        write_private(&store.dir().join("credentials.json"), b"{}").unwrap();
        let abandoned_tmp = store.dir().join(".credentials.json.99999-0-12345.tmp");
        write_private(&abandoned_tmp, b"partial-secret").unwrap();
        let mut state = State {
            taste: false,
            schema: 1,
            scopes: Vec::new(),
            issuer: "http://127.0.0.1:1".into(),
            generation: 4,
            signed_in: true,
            backend: Backend::Keychain,
            token_endpoint: String::new(),
            revocation_endpoint: None,
            login: 1,
            subject: None,
            signed_out_at: 0,
            file_until_signed: false,
            pending_file_cleanup: true,
            keychain_migration_attempted: false,
        };
        store.write_state(&state).unwrap();
        assert!(store.dir().join("credentials.json").exists());
        assert!(abandoned_tmp.exists());
        store.finish_pending_file_cleanup(&lock, &mut state).unwrap();
        assert!(!state.pending_file_cleanup);
        assert!(!store.dir().join("credentials.json").exists());
        assert!(!abandoned_tmp.exists(), "abandoned staging files must be removed on cleanup");
        assert!(!store.recorded_state().unwrap().pending_file_cleanup);

        // Logout must also remove abandoned .credentials.json.*.tmp staging files.
        write_private(&abandoned_tmp, b"partial-secret-2").unwrap();
        store.sign_out(&lock, Some(&state), Backend::File).unwrap();
        assert!(!abandoned_tmp.exists(), "abandoned staging files must be removed on logout");
        drop(lock);
        let _ = fs::remove_dir_all(home);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_keychain_probe_reports_missing_when_home_has_no_login_keychain() {
        // Re-exec this single test under an empty throwaway HOME so macOS
        // Security.framework sees no login keychain without touching the real
        // user keychain or mutating process-wide env across parallel tests.
        if std::env::var_os("IMPECCABLE_TEST_EMPTY_HOME_PROBE").is_some() {
            assert!(
                matches!(
                    os_keychain::default_keychain_state(),
                    DefaultKeychain::Missing(_)
                ),
                "expected missing default keychain under empty HOME, got {:?}",
                os_keychain::default_keychain_state()
            );
            // Every macOS keychain operation must short-circuit with zero UI
            // dialog and never create a keychain under the throwaway HOME.
            assert_eq!(
                os_keychain::get_noninteractive(SERVICE, "empty-home-probe"),
                Ok(None)
            );
            assert_eq!(
                os_keychain::delete_noninteractive(SERVICE, "empty-home-probe"),
                Ok(KeychainDeleteOutcome::Removed)
            );
            assert!(os_keychain::get(SERVICE, "empty-home-probe")
                .unwrap_err()
                .contains("no keychain in this session"));
            assert!(os_keychain::set(SERVICE, "empty-home-probe", b"x")
                .unwrap_err()
                .contains("no keychain in this session"));
            assert!(
                os_keychain::set_noninteractive(SERVICE, "empty-home-probe", b"x")
                    .unwrap_err()
                    .contains("no keychain in this session")
            );
            assert!(os_keychain::delete(SERVICE, "empty-home-probe")
                .unwrap_err()
                .contains("this session has no macOS keychain"));
            // Also exercise the real macOS file-backed sign-out cleanup path
            // under this empty process HOME with keychain_available = true.
            let scratch = std::env::temp_dir().join(format!(
                "impeccable-empty-home-signout-{}",
                crate::oauth::random_b64(12)
            ));
            let store = Store::new(&Account {
                home: scratch.clone(),
                issuer: "http://127.0.0.1:1".into(),
            });
            let _lock = store.lock().unwrap();
            write_private(&store.dir().join("credentials.json"), b"{}").unwrap();
            let sign_out_res = store.remove_secret_after_sign_out(
                Some(Backend::File),
                true,
                false,
                || os_keychain::delete(SERVICE, "empty-home-probe"),
                || os_keychain::delete_noninteractive(SERVICE, "empty-home-probe"),
            );
            let cred_gone = !store.dir().join("credentials.json").exists();
            let _ = fs::remove_dir_all(&scratch);
            assert!(sign_out_res.is_ok(), "file-backed sign-out under empty HOME failed: {sign_out_res:?}");
            assert!(cred_gone, "credentials.json must be removed");
            return;
        }
        let empty_home = std::env::temp_dir().join(format!(
            "impeccable-empty-home-probe-{}",
            crate::oauth::random_b64(12)
        ));
        fs::create_dir_all(&empty_home).unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "store::release_gate_tests::macos_keychain_probe_reports_missing_when_home_has_no_login_keychain",
                "--nocapture",
            ])
            .env("HOME", &empty_home)
            .env("IMPECCABLE_TEST_EMPTY_HOME_PROBE", "1")
            .output()
            .unwrap();
        let created_anything = fs::read_dir(&empty_home).unwrap().next().is_some();
        let _ = fs::remove_dir_all(&empty_home);
        assert!(
            !created_anything,
            "keychain probe must never create files or keychains in an empty HOME"
        );
        assert!(
            out.status.success(),
            "child probe failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn file_backed_sign_out_never_fails_or_prompts_when_keychain_is_locked_or_missing() {
        let home = std::env::temp_dir().join(format!(
            "signout-file-{}",
            crate::oauth::random_b64(12)
        ));
        let store = Store::new(&Account {
            home: home.clone(),
            issuer: "http://127.0.0.1:1".into(),
        });
        let _lock = store.lock().unwrap();
        for (label, kc_err) in [
            ("locked", keychain_error("delete", -25308)),
            ("missing", keychain_error("delete", -25307)),
        ] {
            write_private(&store.dir().join("credentials.json"), b"{}").unwrap();
            let mut noninteractive_called = false;
            let res = store.remove_secret_after_sign_out(
                Some(Backend::File),
                true,
                false,
                || panic!("file-backed sign_out must not call interactive keychain delete ({label})"),
                || {
                    noninteractive_called = true;
                    Err(kc_err.clone())
                },
            );
            assert!(res.is_ok(), "file-backed sign_out must succeed when keychain is {label}: {res:?}");
            assert!(!res.unwrap().keychain_delete_skipped);
            assert!(noninteractive_called, "best-effort noninteractive cleanup should run ({label})");
            assert!(!store.dir().join("credentials.json").exists());
        }
        // Keychain-backed sign_out on unsigned macOS releases MUST use noninteractive
        // delete (best-effort) and never prompt interactively or fail logout,
        // and reports keychain_delete_skipped when delete fails or is skipped.
        let mut unsigned_nonint_called = false;
        let unsigned_kc_res = store.remove_secret_after_sign_out(
            Some(Backend::Keychain),
            true,
            true,
            || panic!("unsigned macOS sign_out must never call interactive keychain delete"),
            || {
                unsigned_nonint_called = true;
                Ok(KeychainDeleteOutcome::Skipped)
            },
        );
        assert_eq!(
            unsigned_kc_res,
            Ok(SignOutCleanup {
                keychain_delete_skipped: true
            })
        );
        assert!(unsigned_nonint_called);

        let unsigned_kc_removed = store.remove_secret_after_sign_out(
            Some(Backend::Keychain),
            true,
            true,
            || panic!("unsigned macOS sign_out must never call interactive keychain delete"),
            || Ok(KeychainDeleteOutcome::Removed),
        );
        assert_eq!(
            unsigned_kc_removed,
            Ok(SignOutCleanup {
                keychain_delete_skipped: false
            })
        );

        // Keychain-backed sign_out on signed builds still propagates interactive delete failures.
        let kc_res = store.remove_secret_after_sign_out(
            Some(Backend::Keychain),
            true,
            false,
            || Err(keychain_error("delete", -25307)),
            || panic!("keychain-backed sign_out should use interactive delete"),
        );
        assert!(kc_res.is_err());

        // try_secret_for_migration refuses to read until keychain_migration_attempted is true.
        let unmarked = State {
            taste: false,
            schema: 1,
            scopes: Vec::new(),
            issuer: "http://127.0.0.1:1".into(),
            generation: 1,
            signed_in: true,
            backend: Backend::Keychain,
            token_endpoint: String::new(),
            revocation_endpoint: None,
            login: 1,
            subject: None,
            signed_out_at: 0,
            file_until_signed: false,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
        };
        let err = store.try_secret_for_migration(&_lock, &unmarked).unwrap_err();
        assert!(err.contains("one-shot marker"), "{err}");

        for truthy in ["1", "true", "TRUE", "yes", " Yes "] {
            assert!(parse_no_keychain_prompt(truthy), "{truthy}");
        }
        for falsy in ["", "0", "false", "no", "off"] {
            assert!(!parse_no_keychain_prompt(falsy), "{falsy}");
        }

        let _ = fs::remove_dir_all(home);
    }

    #[test]
    fn a_keychain_sign_in_reads_as_signed_out_in_a_build_from_source() {
        let home = std::env::temp_dir().join(format!("gate-{}", crate::oauth::random_b64(12)));
        let store = Store::new(&Account { home: home.clone(), issuer: "http://127.0.0.1:1".into() });
        let kept = State {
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
            subject: None,
            signed_out_at: 0,
            file_until_signed: false,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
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
