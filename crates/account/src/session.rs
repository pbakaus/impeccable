//! A signed-in session: the stored tokens, refreshed under the lifecycle lock.
//!
//! The service rotates refresh tokens and treats reuse as theft (it revokes
//! the grant). So a refresh happens only under the lock, after re-reading
//! the store; when another process already rotated (the generation moved),
//! its tokens are adopted instead of spending the old refresh token again.

use crate::config::Account;
use crate::http::{ApiError, Client};
use crate::oauth;
use crate::store::{Backend, Lock, Secret, State, Store};
use std::io::Write;

/// Refresh this long before the access token's stated expiry.
const SKEW_SECS: u64 = 60;

/// Emitted and flushed to stderr (never stdout) right before the single
/// Keychain read that moves an existing macOS Keychain sign-in to the private
/// file store on an unsigned macOS release build.
pub const MOVE_TO_FILE_NOTICE: &str = "Moving your Impeccable sign-in to a private file in ~/.impeccable so updates stop asking for your Keychain. Choose Allow once if macOS asks.\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MigrationPolicy {
    None,
    MoveKeychainToFile,
    ReturnFileToKeychain,
}

impl MigrationPolicy {
    fn current() -> Self {
        if crate::store::macos_unsigned_release() {
            Self::MoveKeychainToFile
        } else if crate::store::macos_signed_release() {
            Self::ReturnFileToKeychain
        } else {
            Self::None
        }
    }
}

trait SecretOps {
    fn try_state(&mut self, store: &Store) -> Result<Option<State>, String>;
    fn write_state(&mut self, store: &Store, lock: &Lock, state: &State) -> Result<(), String>;
    fn read_interactive(&mut self, store: &Store, state: &State) -> Result<Option<Secret>, String>;
    fn read_migration(
        &mut self,
        store: &Store,
        lock: &Lock,
        state: &State,
    ) -> Result<Option<Secret>, String>;
    fn read_noninteractive(
        &mut self,
        store: &Store,
        state: &State,
    ) -> Result<Option<Secret>, String>;
    fn save_interactive(
        &mut self,
        store: &Store,
        lock: &Lock,
        state: &State,
        secret: &Secret,
    ) -> Result<(), String>;
    fn save_noninteractive(
        &mut self,
        store: &Store,
        lock: &Lock,
        state: &mut State,
        secret: &Secret,
    ) -> Result<(), String>;
    fn finish_pending_file_cleanup(&mut self, store: &Store, lock: &Lock, state: &mut State);
    fn keychain_unlocked(&mut self) -> bool;
    fn emit_stderr_notice(&mut self, msg: &str);
}

struct RealOps;

impl SecretOps for RealOps {
    fn try_state(&mut self, store: &Store) -> Result<Option<State>, String> {
        store.try_state()
    }
    fn write_state(&mut self, store: &Store, _lock: &Lock, state: &State) -> Result<(), String> {
        store.write_state(state)
    }
    fn read_interactive(&mut self, store: &Store, state: &State) -> Result<Option<Secret>, String> {
        store.try_secret(state)
    }
    fn read_migration(
        &mut self,
        store: &Store,
        lock: &Lock,
        state: &State,
    ) -> Result<Option<Secret>, String> {
        store.try_secret_for_migration(lock, state)
    }
    fn read_noninteractive(
        &mut self,
        store: &Store,
        state: &State,
    ) -> Result<Option<Secret>, String> {
        store.try_secret_noninteractive(state)
    }
    fn save_interactive(
        &mut self,
        store: &Store,
        lock: &Lock,
        state: &State,
        secret: &Secret,
    ) -> Result<(), String> {
        store.save(lock, state, secret)
    }
    fn save_noninteractive(
        &mut self,
        store: &Store,
        lock: &Lock,
        state: &mut State,
        secret: &Secret,
    ) -> Result<(), String> {
        store.save_noninteractive_tracking(lock, state, secret)
    }
    fn finish_pending_file_cleanup(&mut self, store: &Store, lock: &Lock, state: &mut State) {
        let _ = store.finish_pending_file_cleanup(lock, state);
    }
    fn keychain_unlocked(&mut self) -> bool {
        crate::store::default_keychain_unlocked()
    }
    fn emit_stderr_notice(&mut self, msg: &str) {
        let mut err = std::io::stderr();
        let _ = err.write_all(msg.as_bytes());
        let _ = err.flush();
    }
}

/// Machine-readable reason why a recorded macOS Keychain sign-in cannot be
/// used without prompting and needs migration or a fresh sign-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInNeeded {
    /// Recorded in Keychain and not yet tried on an unsigned macOS release.
    KeychainMigration,
    /// One-shot migration was already attempted and denied/failed; the CLI
    /// will not prompt Keychain again until a fresh sign-in.
    KeychainRefused,
}

impl SignInNeeded {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::KeychainMigration => "keychain-migration",
            Self::KeychainRefused => "keychain-refused",
        }
    }
}

/// Non-interactive sign-in state for status commands (`loop status --json`,
/// `whoami --json`, `status --json`). Never triggers a macOS Keychain dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuietSignInStatus {
    /// Usable credentials can be loaded with zero prompts.
    SignedIn,
    /// Not signed in (no state, signed out, or file-backed secret unreadable).
    SignedOut,
    /// A Keychain sign-in is recorded in `state.json` but unreadable without
    /// prompting.
    NeedsSignIn(SignInNeeded),
}

#[derive(Debug, PartialEq, Eq)]
pub enum SessionError {
    /// No sign-in, or a logout happened (the tombstone).
    NotSignedIn,
    /// The service no longer honours the refresh token; signed out locally.
    Expired,
    /// Another Impeccable process held the lifecycle lock past the wait budget.
    Busy(String),
    /// The OS credential store (e.g. macOS Keychain) refused or was unavailable
    /// without user interaction.
    CredentialStore(String),
    /// A one-shot unsigned-macOS Keychain migration was already attempted (or
    /// just declined/failed) for this sign-in, so the CLI will not prompt the
    /// macOS Keychain again until the person signs in again.
    KeychainMigrationRefused(String),
    Api(ApiError),
    Local(String),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionError::NotSignedIn => f.write_str("not signed in"),
            SessionError::Expired => f.write_str("your sign-in expired"),
            SessionError::Api(e) => write!(f, "{e}"),
            SessionError::Busy(e)
            | SessionError::CredentialStore(e)
            | SessionError::KeychainMigrationRefused(e)
            | SessionError::Local(e) => f.write_str(e),
        }
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub struct Session {
    pub store: Store,
    pub client: Client,
    pub state: State,
    secret: Secret,
    noninteractive: bool,
}

impl Session {
    pub fn load(account: &Account) -> Result<Session, SessionError> {
        Self::load_with_prompt(
            account,
            None,
            MigrationPolicy::current(),
            crate::store::env_credential_store_override(),
            crate::store::no_keychain_prompt(),
            &mut RealOps,
        )
    }

    /// [`Session::load`] for a caller that already holds the lifecycle lock
    /// (such as `setup forget`), avoiding self-deadlock during one-time
    /// credential backend migration.
    pub(crate) fn load_holding(account: &Account, lock: &Lock) -> Result<Session, SessionError> {
        Self::load_with_prompt(
            account,
            Some(lock),
            MigrationPolicy::current(),
            crate::store::env_credential_store_override(),
            crate::store::no_keychain_prompt(),
            &mut RealOps,
        )
    }

    /// Shared under-lock return from temporary `file_until_signed` file store
    /// back to the OS keychain on a Developer ID-signed macOS release build.
    /// Used by interactive `load`/`load_holding` as well as non-interactive
    /// `load_quietly` and `load_for_upload_locked` so MCP-only and background
    /// users also return cleanly to Keychain with zero prompts.
    fn maybe_return_file_to_keychain_locked(
        store: &Store,
        lock: &Lock,
        state: State,
        secret: Secret,
        policy: MigrationPolicy,
        store_override: Option<Backend>,
        ops: &mut dyn SecretOps,
    ) -> (State, Secret) {
        if policy == MigrationPolicy::ReturnFileToKeychain
            && store_override != Some(Backend::File)
            && state.backend == Backend::File
            && state.file_until_signed
            && secret.generation == state.generation
            && ops.keychain_unlocked()
        {
            let next_gen = state.generation + 1;
            let mut next_state = State {
                backend: Backend::Keychain,
                file_until_signed: false,
                pending_file_cleanup: true,
                keychain_migration_attempted: false,
                generation: next_gen,
                ..state.clone()
            };
            let next_secret = Secret {
                generation: next_gen,
                ..secret.clone()
            };
            if ops
                .save_noninteractive(store, lock, &mut next_state, &next_secret)
                .is_ok()
            {
                return (next_state, next_secret);
            }
        }
        (state, secret)
    }

    #[cfg(test)]
    fn load_with(
        account: &Account,
        held_lock: Option<&Lock>,
        policy: MigrationPolicy,
        store_override: Option<Backend>,
        ops: &mut dyn SecretOps,
    ) -> Result<Session, SessionError> {
        Self::load_with_prompt(account, held_lock, policy, store_override, false, ops)
    }

    fn load_with_prompt(
        account: &Account,
        held_lock: Option<&Lock>,
        policy: MigrationPolicy,
        store_override: Option<Backend>,
        no_keychain_prompt: bool,
        ops: &mut dyn SecretOps,
    ) -> Result<Session, SessionError> {
        let store = Store::new(account);
        if no_keychain_prompt {
            if matches!(
                std::fs::symlink_metadata(store.dir().join("state.json")),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound
            ) {
                return Err(SessionError::NotSignedIn);
            }
            let owned_lock = if held_lock.is_none() {
                Some(
                    store
                        .lock_for(std::time::Duration::from_secs(2))
                        .map_err(SessionError::Busy)?,
                )
            } else {
                None
            };
            let lock = held_lock.or(owned_lock.as_ref()).unwrap();
            let state = ops
                .try_state(&store)
                .map_err(SessionError::Local)?
                .filter(|s| s.signed_in)
                .ok_or(SessionError::NotSignedIn)?;
            return match Self::load_noninteractive_locked_with(
                account,
                lock,
                policy,
                store_override,
                ops,
            ) {
                Ok(session) => Ok(session),
                Err(SessionError::NotSignedIn) if state.backend == Backend::Keychain => {
                    Err(SessionError::CredentialStore(format!(
                        "Sign-in stored in macOS Keychain could not be read without prompting (IMPECCABLE_NO_KEYCHAIN_PROMPT is set). Run `{}` to sign in again.",
                        crate::next_step::login_command_here()
                    )))
                }
                Err(e) => Err(e),
            };
        }
        let mut state = ops
            .try_state(&store)
            .map_err(SessionError::Local)?
            .filter(|s| s.signed_in)
            .ok_or(SessionError::NotSignedIn)?;

        if state.backend == Backend::Keychain && state.pending_file_cleanup {
            let owned_lock = if held_lock.is_none() {
                Some(store.lock().map_err(SessionError::Local)?)
            } else {
                None
            };
            let lock = held_lock.or(owned_lock.as_ref()).unwrap();
            state = ops
                .try_state(&store)
                .map_err(SessionError::Local)?
                .filter(|s| s.signed_in)
                .ok_or(SessionError::NotSignedIn)?;
            if state.backend == Backend::Keychain && state.pending_file_cleanup {
                ops.finish_pending_file_cleanup(&store, lock, &mut state);
            }
            // Fall through (dropping any lock we acquired) so backend migration
            // policies still apply to `state`.
        }

        if policy == MigrationPolicy::MoveKeychainToFile
            && store_override != Some(Backend::Keychain)
            && state.backend == Backend::Keychain
        {
            let owned_lock = if held_lock.is_none() {
                Some(store.lock().map_err(SessionError::Local)?)
            } else {
                None
            };
            let lock = held_lock.or(owned_lock.as_ref()).unwrap();
            let state = ops
                .try_state(&store)
                .map_err(SessionError::Local)?
                .filter(|s| s.signed_in)
                .ok_or(SessionError::NotSignedIn)?;
            if state.backend != Backend::Keychain {
                let secret = ops
                    .read_interactive(&store, &state)
                    .map_err(SessionError::Local)?
                    .ok_or(SessionError::NotSignedIn)?;
                return Ok(Session {
                    client: Client::new(account),
                    store,
                    state,
                    secret,
                    noninteractive: false,
                });
            }
            // Hard one-shot guard: if an unsigned macOS release already tried
            // once to move this Keychain sign-in, never trigger another
            // interactive Keychain dialog.
            if state.keychain_migration_attempted {
                return Err(SessionError::KeychainMigrationRefused(format!(
                    "Couldn't move your Impeccable sign-in out of the macOS Keychain on an earlier run, so Impeccable won't ask again. Run `{}` to sign in again.",
                    crate::next_step::login_command_here()
                )));
            }
            // Persist the durable marker under the lifecycle lock BEFORE
            // emitting the notice or calling interactive Keychain so a deny,
            // lock, auth failure, Ctrl-C, or kill can never re-trigger a prompt.
            let mut marked = state.clone();
            marked.keychain_migration_attempted = true;
            ops.write_state(&store, lock, &marked)
                .map_err(SessionError::Local)?;
            // Emit and flush unconditionally to stderr (never stdout, not gated on TTY)
            // right before the single Keychain read so both humans and agents see why
            // macOS may prompt.
            ops.emit_stderr_notice(MOVE_TO_FILE_NOTICE);
            let secret = match ops.read_migration(&store, lock, &marked) {
                Ok(Some(secret)) => secret,
                Ok(None) => return Err(SessionError::NotSignedIn),
                Err(e) => {
                    return Err(SessionError::KeychainMigrationRefused(format!(
                        "Couldn't move your Impeccable sign-in out of the macOS Keychain ({e}). Run `{}` to sign in again.",
                        crate::next_step::login_command_here()
                    )));
                }
            };
            if secret.generation != marked.generation {
                return Err(SessionError::NotSignedIn);
            }
            let next_gen = marked.generation + 1;
            let next_state = State {
                backend: Backend::File,
                file_until_signed: true,
                pending_file_cleanup: false,
                keychain_migration_attempted: false,
                generation: next_gen,
                ..marked
            };
            let next_secret = Secret {
                generation: next_gen,
                ..secret
            };
            ops.save_interactive(&store, lock, &next_state, &next_secret)
                .map_err(SessionError::Local)?;
            return Ok(Session {
                client: Client::new(account),
                store,
                state: next_state,
                secret: next_secret,
                noninteractive: false,
            });
        }

        // Once Developer ID signing lands, clear any earlier unsigned-release
        // migration marker on a Keychain sign-in so it behaves normally again.
        if policy == MigrationPolicy::ReturnFileToKeychain
            && state.backend == Backend::Keychain
            && state.keychain_migration_attempted
        {
            let owned_lock = if held_lock.is_none() {
                Some(store.lock().map_err(SessionError::Local)?)
            } else {
                None
            };
            let lock = held_lock.or(owned_lock.as_ref()).unwrap();
            state = ops
                .try_state(&store)
                .map_err(SessionError::Local)?
                .filter(|s| s.signed_in)
                .ok_or(SessionError::NotSignedIn)?;
            if state.backend == Backend::Keychain && state.keychain_migration_attempted {
                state.keychain_migration_attempted = false;
                let _ = ops.write_state(&store, lock, &state);
            }
        }

        if policy == MigrationPolicy::ReturnFileToKeychain
            && store_override != Some(Backend::File)
            && state.backend == Backend::File
            && state.file_until_signed
            && ops.keychain_unlocked()
        {
            let owned_lock = if held_lock.is_none() {
                Some(store.lock().map_err(SessionError::Local)?)
            } else {
                None
            };
            let lock = held_lock.or(owned_lock.as_ref()).unwrap();
            let state = ops
                .try_state(&store)
                .map_err(SessionError::Local)?
                .filter(|s| s.signed_in)
                .ok_or(SessionError::NotSignedIn)?;
            let secret = ops
                .read_interactive(&store, &state)
                .map_err(SessionError::Local)?
                .ok_or(SessionError::NotSignedIn)?;
            let (state, secret) = Self::maybe_return_file_to_keychain_locked(
                &store,
                lock,
                state,
                secret,
                policy,
                store_override,
                ops,
            );
            return Ok(Session {
                client: Client::new(account),
                store,
                state,
                secret,
                noninteractive: false,
            });
        }

        let secret = ops
            .read_interactive(&store, &state)
            .map_err(SessionError::Local)?
            .ok_or(SessionError::NotSignedIn)?;
        Ok(Session {
            client: Client::new(account),
            store,
            state,
            secret,
            noninteractive: false,
        })
    }

    /// [`Session::load`] that never prompts (no macOS Keychain dialog): for a process an agent started, which nobody
    /// is watching. A secret that can only be read with a prompt reads as not signed in.
    pub fn load_quietly(account: &Account) -> Result<Session, SessionError> {
        Self::load_quietly_with(
            account,
            MigrationPolicy::current(),
            crate::store::env_credential_store_override(),
            &mut RealOps,
        )
    }

    fn load_quietly_with(
        account: &Account,
        policy: MigrationPolicy,
        store_override: Option<Backend>,
        ops: &mut dyn SecretOps,
    ) -> Result<Session, SessionError> {
        let store = Store::new(account);
        // Never create ~/.impeccable/account/<hash>/lock on disk for a signed-out user.
        if matches!(
            std::fs::symlink_metadata(store.dir().join("state.json")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound
        ) {
            return Err(SessionError::NotSignedIn);
        }
        // Read state and secret under a bounded lock so a concurrent backend
        // move or rotation cannot hand back a mismatched pair.
        let lock = store
            .lock_for(std::time::Duration::from_secs(2))
            .map_err(SessionError::Local)?;
        Self::load_noninteractive_locked_with(account, &lock, policy, store_override, ops)
    }

    /// Shared under-lock non-interactive loader for `load_quietly` and
    /// `load_for_upload_locked`: validates `secret.generation == state.generation`,
    /// retries pending `credentials.json` cleanup, moves Keychain -> File on
    /// unsigned macOS releases, and returns File -> Keychain on signed macOS releases.
    fn load_noninteractive_locked_with(
        account: &Account,
        lock: &Lock,
        policy: MigrationPolicy,
        store_override: Option<Backend>,
        ops: &mut dyn SecretOps,
    ) -> Result<Session, SessionError> {
        let store = Store::new(account);
        let mut state = ops
            .try_state(&store)
            .map_err(SessionError::Local)?
            .filter(|s| s.signed_in)
            .ok_or(SessionError::NotSignedIn)?;
        if state.backend == Backend::Keychain && state.pending_file_cleanup {
            ops.finish_pending_file_cleanup(&store, lock, &mut state);
        }
        let secret = ops
            .read_noninteractive(&store, &state)
            .map_err(SessionError::Local)?
            .ok_or(SessionError::NotSignedIn)?;
        // Never adopt the secret-first crash window of a replacement login or rotation.
        if secret.generation != state.generation {
            return Err(SessionError::NotSignedIn);
        }
        if policy == MigrationPolicy::MoveKeychainToFile
            && store_override != Some(Backend::Keychain)
            && state.backend == Backend::Keychain
        {
            let next_gen = state.generation + 1;
            let mut next_state = State {
                backend: Backend::File,
                file_until_signed: true,
                pending_file_cleanup: false,
                keychain_migration_attempted: false,
                generation: next_gen,
                ..state.clone()
            };
            let next_secret = Secret {
                generation: next_gen,
                ..secret.clone()
            };
            if ops
                .save_noninteractive(&store, lock, &mut next_state, &next_secret)
                .is_ok()
            {
                return Ok(Session {
                    client: Client::new(account),
                    store,
                    state: next_state,
                    secret: next_secret,
                    noninteractive: true,
                });
            }
        }
        let (state, secret) = Self::maybe_return_file_to_keychain_locked(
            &store,
            lock,
            state,
            secret,
            policy,
            store_override,
            ops,
        );
        Ok(Session {
            client: Client::new(account),
            store,
            state,
            secret,
            noninteractive: true,
        })
    }
}

/// Outcome of a non-interactive background credential load, distinguishing a
/// transient lock contention / deadline miss or signed-out state from a
/// credential/keychain refusal.
pub(crate) enum UploadLoad {
    Ready(Session),
    /// Not signed in (no recorded sign-in or signed out).
    NotSignedIn,
    /// Another worker held the account lock, a replacement login was mid-write,
    /// or the read budget elapsed.
    Busy,
    /// Credentials could not be read non-interactively (e.g. keychain locked,
    /// denied, missing, or missing/corrupt secret for a signed-in account).
    Refused,
}

impl Session {
    /// [`Session::load_for_upload`] distinguishing lock contention and signed-out
    /// state from a non-interactive credential/keychain refusal.
    pub(crate) fn try_load_for_upload(
        account: &Account,
        wait: std::time::Duration,
    ) -> UploadLoad {
        let account = account.clone();
        read_within(wait, move || {
            let store = Store::new(&account);
            let Ok(lock) = store.lock_for(std::time::Duration::ZERO) else {
                return UploadLoad::Busy;
            };
            Self::load_for_upload_outcome_with(
                &account,
                &lock,
                MigrationPolicy::current(),
                crate::store::env_credential_store_override(),
                &mut RealOps,
            )
        })
        .unwrap_or(UploadLoad::Busy)
    }

    /// Read existing credentials without prompting, with a caller-owned deadline.
    /// The worker only reads; timing out cannot rotate tokens or upload later.
    pub(crate) fn load_for_upload(account: &Account, wait: std::time::Duration) -> Option<Session> {
        match Self::try_load_for_upload(account, wait) {
            UploadLoad::Ready(session) => Some(session),
            UploadLoad::NotSignedIn | UploadLoad::Busy | UploadLoad::Refused => None,
        }
    }

    /// `load_for_upload`, waiting up to `wait` for the sign-in lock instead of trying it once:
    /// for a worker another worker may be starting beside (`context` starts the switch and
    /// taste refreshes together), so the second waits its turn rather than skipping (REN-2056 walk).
    pub(crate) fn load_for_upload_waiting(account: &Account, wait: std::time::Duration) -> Option<Session> {
        let account = account.clone();
        let lock_wait = wait.saturating_sub(std::time::Duration::from_millis(250));
        read_within(wait, move || {
            let store = Store::new(&account);
            let lock = store.lock_for(lock_wait).ok()?;
            Self::load_for_upload_locked(&account, &lock)
        })
        .flatten()
    }

    /// Renewal may advance the generation, but must retain this upload's login lineage.
    pub(crate) fn matches_upload(&self, original: &State) -> bool {
        self.state.signed_in
            && original.signed_in
            && self.state.issuer == original.issuer
            && self.state.login == original.login
            && self.state.subject == original.subject
            && self.state.signed_out_at == original.signed_out_at
            && self.state.generation >= original.generation
            && self.secret.generation == self.state.generation
    }

    /// Caller already holds the lifecycle lock.
    pub(crate) fn load_for_upload_locked(account: &Account, lock: &Lock) -> Option<Session> {
        Self::load_for_upload_locked_with(
            account,
            lock,
            MigrationPolicy::current(),
            crate::store::env_credential_store_override(),
            &mut RealOps,
        )
    }

    fn load_for_upload_locked_with(
        account: &Account,
        lock: &Lock,
        policy: MigrationPolicy,
        store_override: Option<Backend>,
        ops: &mut dyn SecretOps,
    ) -> Option<Session> {
        match Self::load_for_upload_outcome_with(account, lock, policy, store_override, ops) {
            UploadLoad::Ready(session) => Some(session),
            UploadLoad::NotSignedIn | UploadLoad::Busy | UploadLoad::Refused => None,
        }
    }

    fn load_for_upload_outcome_with(
        account: &Account,
        lock: &Lock,
        policy: MigrationPolicy,
        store_override: Option<Backend>,
        ops: &mut dyn SecretOps,
    ) -> UploadLoad {
        let store = Store::new(account);
        let mut state = match ops.try_state(&store) {
            Ok(Some(state)) if state.signed_in => state,
            Ok(_) => return UploadLoad::NotSignedIn,
            Err(_) => return UploadLoad::Busy,
        };
        if state.backend == Backend::Keychain && state.pending_file_cleanup {
            ops.finish_pending_file_cleanup(&store, lock, &mut state);
        }
        let secret = match ops.read_noninteractive(&store, &state) {
            Ok(Some(secret)) => secret,
            Ok(None) | Err(_) => return UploadLoad::Refused,
        };
        // Never adopt the secret-first crash window of a replacement login.
        if secret.generation != state.generation {
            return UploadLoad::Busy;
        }
        if policy == MigrationPolicy::MoveKeychainToFile
            && store_override != Some(Backend::Keychain)
            && state.backend == Backend::Keychain
        {
            let next_gen = state.generation + 1;
            let mut next_state = State {
                backend: Backend::File,
                file_until_signed: true,
                pending_file_cleanup: false,
                keychain_migration_attempted: false,
                generation: next_gen,
                ..state.clone()
            };
            let next_secret = Secret {
                generation: next_gen,
                ..secret.clone()
            };
            if ops
                .save_noninteractive(&store, lock, &mut next_state, &next_secret)
                .is_ok()
            {
                return UploadLoad::Ready(Session {
                    client: Client::new(account),
                    store,
                    state: next_state,
                    secret: next_secret,
                    noninteractive: true,
                });
            }
        }
        let (state, secret) = Self::maybe_return_file_to_keychain_locked(
            &store,
            lock,
            state,
            secret,
            policy,
            store_override,
            ops,
        );
        UploadLoad::Ready(Session {
            client: Client::new(account),
            store,
            state,
            secret,
            noninteractive: true,
        })
    }

    /// Load a session non-interactively, returning either the live `Session` or
    /// the machine-readable reason why a recorded Keychain sign-in could not be
    /// read without prompting. Single lock acquisition; never prompts Keychain.
    pub fn load_quietly_or_needed(
        account: &Account,
    ) -> Result<Result<Session, SignInNeeded>, SessionError> {
        Self::load_quietly_or_needed_with(
            account,
            MigrationPolicy::current(),
            crate::store::env_credential_store_override(),
            &mut RealOps,
        )
    }

    fn load_quietly_or_needed_with(
        account: &Account,
        policy: MigrationPolicy,
        store_override: Option<Backend>,
        ops: &mut dyn SecretOps,
    ) -> Result<Result<Session, SignInNeeded>, SessionError> {
        let store = Store::new(account);
        if matches!(
            std::fs::symlink_metadata(store.dir().join("state.json")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound
        ) {
            return Err(SessionError::NotSignedIn);
        }
        let lock = match store.lock_for(std::time::Duration::from_secs(2)) {
            Ok(lock) => lock,
            Err(e) => {
                if let Some(state) = ops.try_state(&store).ok().flatten().filter(|s| s.signed_in) {
                    if state.backend == Backend::Keychain {
                        return Ok(Err(if state.keychain_migration_attempted {
                            SignInNeeded::KeychainRefused
                        } else {
                            SignInNeeded::KeychainMigration
                        }));
                    }
                }
                return Err(SessionError::Local(e));
            }
        };
        let state = ops
            .try_state(&store)
            .map_err(SessionError::Local)?
            .filter(|s| s.signed_in)
            .ok_or(SessionError::NotSignedIn)?;
        match Self::load_noninteractive_locked_with(account, &lock, policy, store_override, ops) {
            Ok(session) => Ok(Ok(session)),
            Err(_) if state.backend == Backend::Keychain => {
                Ok(Err(if state.keychain_migration_attempted {
                    SignInNeeded::KeychainRefused
                } else {
                    SignInNeeded::KeychainMigration
                }))
            }
            Err(e) => Err(e),
        }
    }

    /// Inspect sign-in status without ever triggering a macOS Keychain prompt.
    /// Used by `loop status --json`, `whoami --json`, and `status --json` so
    /// Loop and scripts can distinguish a usable sign-in from a Keychain
    /// sign-in that needs migration or a fresh sign-in.
    pub fn quiet_sign_in_status(account: &Account) -> QuietSignInStatus {
        Self::quiet_sign_in_status_with(
            account,
            MigrationPolicy::current(),
            crate::store::env_credential_store_override(),
            &mut RealOps,
        )
    }

    fn quiet_sign_in_status_with(
        account: &Account,
        policy: MigrationPolicy,
        store_override: Option<Backend>,
        ops: &mut dyn SecretOps,
    ) -> QuietSignInStatus {
        match Self::load_quietly_or_needed_with(account, policy, store_override, ops) {
            Ok(Ok(_)) => QuietSignInStatus::SignedIn,
            Ok(Err(reason)) => QuietSignInStatus::NeedsSignIn(reason),
            Err(_) => QuietSignInStatus::SignedOut,
        }
    }

    /// Trigger the one-shot Keychain -> File migration for an interactive
    /// command (such as `impeccable update`) when an unsigned macOS release
    /// finds an existing Keychain sign-in that has not been attempted yet.
    /// Returns `Ok(true)` if migration moved credentials to File, `Ok(false)`
    /// if nothing needed migration, or `Err(msg)` if the single attempt failed
    /// or was declined (with `keychain_migration_attempted` durably recorded).
    pub fn migrate_keychain_if_needed(account: &Account) -> Result<bool, String> {
        Self::migrate_keychain_if_needed_with(
            account,
            MigrationPolicy::current(),
            crate::store::env_credential_store_override(),
            crate::store::no_keychain_prompt(),
            &mut RealOps,
        )
    }

    fn migrate_keychain_if_needed_with(
        account: &Account,
        policy: MigrationPolicy,
        store_override: Option<Backend>,
        no_keychain_prompt: bool,
        ops: &mut dyn SecretOps,
    ) -> Result<bool, String> {
        if no_keychain_prompt
            || policy != MigrationPolicy::MoveKeychainToFile
            || store_override == Some(Backend::Keychain)
        {
            return Ok(false);
        }
        let store = Store::new(account);
        let Some(state) = ops.try_state(&store).ok().flatten() else {
            return Ok(false);
        };
        if !state.signed_in
            || state.backend != Backend::Keychain
            || state.keychain_migration_attempted
        {
            return Ok(false);
        }
        match Self::load_with_prompt(account, None, policy, store_override, false, ops) {
            Ok(session) => Ok(session.state.backend == Backend::File),
            Err(SessionError::NotSignedIn) => Ok(false),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Uploads with a short deadline skip refresh rather than risk losing a rotated token.
    pub fn existing_access_token(&self) -> Option<&str> {
        (self.secret.access_expires_at > now() + SKEW_SECS)
            .then_some(self.secret.access_token.as_str())
    }

    pub fn account(&self) -> &Account {
        &self.store.account
    }

    /// A live access token, refreshing first when it is (nearly) expired.
    pub fn access_token(&mut self) -> Result<String, SessionError> {
        if self.secret.access_expires_at > now() + SKEW_SECS {
            return Ok(self.secret.access_token.clone());
        }
        self.refresh()?;
        Ok(self.secret.access_token.clone())
    }

    /// [`Session::access_token`] for a caller that would rather fail than
    /// wait more than `wait` for another command's sign-in step.
    pub fn access_token_within(
        &mut self,
        wait: std::time::Duration,
    ) -> Result<String, SessionError> {
        if self.secret.access_expires_at > now() + SKEW_SECS {
            return Ok(self.secret.access_token.clone());
        }
        let lock = self.store.lock_for(wait).map_err(SessionError::Busy)?;
        self.refresh_holding(&lock)?;
        Ok(self.secret.access_token.clone())
    }

    /// A token for a caller already holding the lifecycle lock.
    pub fn access_token_locked(&mut self, lock: &Lock) -> Result<String, SessionError> {
        if self.secret.access_expires_at <= now() + SKEW_SECS {
            self.refresh_holding(lock)?;
        }
        Ok(self.secret.access_token.clone())
    }

    /// Rotate the tokens under the lock (see the module note).
    pub fn refresh(&mut self) -> Result<(), SessionError> {
        let lock = self.store.lock().map_err(SessionError::Busy)?;
        self.refresh_holding(&lock)
    }

    /// [`Session::refresh`] for a caller that already holds the lock.
    pub fn refresh_holding(&mut self, lock: &Lock) -> Result<(), SessionError> {
        let state = self
            .store
            .state()
            .filter(|s| s.signed_in)
            .ok_or(SessionError::NotSignedIn)?;
        let noninteractive = self.noninteractive || crate::store::no_keychain_prompt();
        if !noninteractive
            && state.backend == Backend::Keychain
            && crate::store::macos_unsigned_release()
            && crate::store::env_credential_store_override() != Some(Backend::Keychain)
        {
            return Err(SessionError::CredentialStore(format!(
                "macOS keychain sign-in cannot be refreshed on an unsigned release build; run `{}`",
                crate::next_step::login_command_here()
            )));
        }
        let secret = if noninteractive {
            self.store
                .try_secret_noninteractive(&state)
                .map_err(|e| match state.backend {
                    Backend::Keychain => SessionError::CredentialStore(e),
                    Backend::File => SessionError::Local(e),
                })?
        } else {
            self.store.secret(&state)
        }
        .ok_or(SessionError::NotSignedIn)?;
        if noninteractive && secret.generation != state.generation {
            return Err(SessionError::NotSignedIn);
        }
        if state.generation != self.state.generation && secret.access_expires_at > now() + SKEW_SECS
        {
            self.state = state;
            self.secret = secret;
            return Ok(());
        }
        // Check that a non-interactive caller can persist a rotated token before
        // spending the single-use refresh token on the server.
        if noninteractive && !self.store.can_save_noninteractive(&state) {
            return Err(SessionError::CredentialStore(
                "credential store is unavailable without user interaction".into(),
            ));
        }
        match oauth::refresh(
            &self.client,
            self.account(),
            &state.token_endpoint,
            &secret.refresh_token,
            &state.scopes,
        ) {
            Ok(tokens) => {
                if let (Some(prev), Some(next)) = (state.subject.as_deref(), tokens.subject.as_deref()) {
                    if prev != next {
                        return Err(SessionError::Api(ApiError::Network(
                            "the account service sent a different account subject on refresh".into(),
                        )));
                    }
                }
                // A renewal that drops `taste:read` takes the cached rules with
                // it, under this lock and before the grant is saved: a crash in
                // between costs a refetch, never rules nothing would refresh.
                if !tokens.taste {
                    self.store.clear_taste(lock);
                }
                let had_subject = state.subject.is_some();
                let generation = state.generation + 1;
                let subject = state.subject.clone().or(tokens.subject);
                let next_state = State {
                    taste: tokens.taste,
                    scopes: tokens.scopes.unwrap_or_else(|| state.scopes.clone()),
                    subject,
                    generation,
                    ..state
                };
                let next_secret = Secret {
                    generation,
                    refresh_token: tokens.refresh_token,
                    access_token: tokens.access_token,
                    access_expires_at: now() + tokens.expires_in,
                };
                let saved = if noninteractive {
                    self.store
                        .save_noninteractive(lock, &next_state, &next_secret)
                } else {
                    self.store.save(lock, &next_state, &next_secret)
                };
                saved.map_err(|e| match next_state.backend {
                    Backend::Keychain if noninteractive => SessionError::CredentialStore(e),
                    _ => SessionError::Local(e),
                })?;
                if !had_subject {
                    if let Some(sub) = next_state.subject.as_deref() {
                        crate::uploads::clear_unless_same_subject(self.account(), None, Some(sub));
                    }
                }
                self.state = next_state;
                self.secret = next_secret;
                Ok(())
            }
            Err(ApiError::Status { status: 400, code, .. })
                if code.as_deref() == Some("invalid_grant") =>
            {
                // The service already ended this grant; write the tombstone and
                // clean up locally without popping a keychain dialog or masking
                // SessionError::Expired behind a keychain error.
                self.store
                    .sign_out_noninteractive(lock, Some(&state), Backend::File)
                    .map_err(SessionError::Local)?;
                Err(SessionError::Expired)
            }
            Err(e) => Err(SessionError::Api(e)),
        }
    }

    /// An authorized call: on a 401 the tokens are refreshed once and the
    /// call repeated.
    pub fn call<T>(
        &mut self,
        mut f: impl FnMut(&Client, &str) -> Result<T, ApiError>,
    ) -> Result<T, SessionError> {
        let token = self.access_token()?;
        match f(&self.client, &token) {
            Err(ApiError::Status { status: 401, .. }) => {
                self.refresh()?;
                f(&self.client, &self.secret.access_token).map_err(SessionError::Api)
            }
            other => other.map_err(SessionError::Api),
        }
    }

    /// [`Session::call`] for a caller that already holds the lock.
    pub fn call_locked<T>(
        &mut self,
        lock: &Lock,
        mut f: impl FnMut(&Client, &str) -> Result<T, ApiError>,
    ) -> Result<T, SessionError> {
        if self.secret.access_expires_at <= now() + SKEW_SECS {
            self.refresh_holding(lock)?;
        }
        match f(&self.client, &self.secret.access_token) {
            Err(ApiError::Status { status: 401, .. }) => {
                self.refresh_holding(lock)?;
                f(&self.client, &self.secret.access_token).map_err(SessionError::Api)
            }
            other => other.map_err(SessionError::Api),
        }
    }

    pub fn get(&mut self, path: &str) -> Result<serde_json::Value, SessionError> {
        let url = format!("{}{path}", self.account().issuer);
        self.call(|client, token| client.get_json(&url, Some(token)))
    }

    /// [`Session::get`] that is over by `by`: waiting for another command's
    /// sign-in step and the read come out of that time, and no token refresh
    /// starts after it (one that started runs to its end). The read runs on
    /// the caller's client, which the caller bounds, or after a refresh on one
    /// bounded by what is left.
    pub fn get_by(
        &mut self,
        path: &str,
        by: std::time::Instant,
    ) -> Result<serde_json::Value, SessionError> {
        self.get_by_with(path, by, &[])
    }

    /// [`Session::get_by`] with extra request headers. Refuses paths outside
    /// the session's issuer origin before attaching a bearer token.
    pub fn get_by_with(
        &mut self,
        path: &str,
        by: std::time::Instant,
        headers: &[(&str, &str)],
    ) -> Result<serde_json::Value, SessionError> {
        if !path.starts_with('/') || path.starts_with("//") || self.state.issuer != self.account().issuer {
            return Err(SessionError::Local(
                "refused a request outside the account service".into(),
            ));
        }
        let url = format!("{}{path}", self.account().issuer);
        let fresh = self.secret.access_expires_at > now() + SKEW_SECS;
        if !fresh {
            self.renew_by(by)?;
        }
        let read = |s: &Session, renewed: bool| {
            if s.state.issuer != s.account().issuer {
                return Err(ApiError::Network(
                    "refused a request outside the account service".into(),
                ));
            }
            let token = Some(s.secret.access_token.as_str());
            if renewed {
                let rem = left(by);
                if rem.is_zero() {
                    return Err(ApiError::Network("the account service took too long to answer".into()));
                }
                Client::with_deadline(s.account(), rem).get_json_with(&url, token, headers)
            } else {
                s.client.get_json_with(&url, token, headers)
            }
        };
        match read(self, !fresh) {
            Err(ApiError::Status { status: 401, .. }) => {
                self.renew_by(by)?;
                read(self, true).map_err(SessionError::Api)
            }
            other => other.map_err(SessionError::Api),
        }
    }

    /// A refresh that waits for the lock no later than `by` and starts only
    /// before it. Once started it runs on the ordinary client and saves what
    /// comes back: one cut short after the service has rotated spends the
    /// refresh token.
    fn renew_by(&mut self, by: std::time::Instant) -> Result<(), SessionError> {
        let lock = self
            .store
            .lock_for(left(by))
            .map_err(SessionError::Busy)?;
        if left(by).is_zero() {
            return Err(SessionError::Busy("out of time to renew the sign-in".into()));
        }
        let ordinary = Client::new(self.account());
        let kept = std::mem::replace(&mut self.client, ordinary);
        let renewed = self.refresh_holding(&lock);
        self.client = kept;
        renewed
    }
}

fn left(by: std::time::Instant) -> std::time::Duration {
    by.saturating_duration_since(std::time::Instant::now())
}

/// What `/cli/v1/entitlement` says about this account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entitlement {
    pub pro: bool,
    pub reason: String,
    /// The plan id, when the service names one the catalog knows
    /// (`free`, `pro`, `team`, `enterprise`). Without it, `pro` decides.
    pub plan: Option<String>,
}

pub fn entitlement(session: &mut Session) -> Result<Entitlement, SessionError> {
    let v = session.get("/cli/v1/entitlement")?;
    let pro = v
        .get("pro")
        .and_then(|p| p.as_bool())
        .ok_or_else(|| SessionError::Local("the entitlement answer was malformed".into()))?;
    let reason = v
        .get("reason")
        .and_then(|r| r.as_str())
        .filter(|r| r.len() <= 64 && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .unwrap_or("unknown")
        .to_string();
    let plan = v
        .get("plan")
        .and_then(|p| p.as_str())
        .filter(|p| crate::plans::known(p))
        .map(str::to_string);
    let entitlement = Entitlement { pro, reason, plan };
    // The plan `context` may name at boot; a hint only (see plan_hint).
    crate::plan_hint::keep(session.account(), session.state.login, &entitlement);
    Ok(entitlement)
}

pub(crate) fn read_within<T: Send + 'static>(
    wait: std::time::Duration,
    read: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .spawn(move || {
            let _ = send.send(read());
        })
        .ok()?;
    receive.recv_timeout(wait).ok()
}

#[cfg(test)]
mod upload_refresh_tests {
    use super::*;
    #[test]
    fn upload_renewal_rechecks_generations_under_its_lock() {
        let home = std::env::temp_dir().join(format!(
            "design-renew-snapshot-{}",
            crate::oauth::random_b64(12)
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(home.clone());
        let account = Account {
            issuer: "http://127.0.0.1:1".into(),
            home,
        };
        let store = Store::new(&account);
        let state = State {
            schema: 1,
            taste: false,
            scopes: vec![],
            issuer: account.issuer.clone(),
            generation: 1,
            signed_in: true,
            backend: Backend::File,
            token_endpoint: format!("{}/oauth/token", account.issuer),
            revocation_endpoint: None,
            login: 1,
            subject: None,
            signed_out_at: 0,
            file_until_signed: false,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
        };
        let mut secret = Secret {
            generation: 1,
            refresh_token: "test-refresh".into(),
            access_token: "test-access".into(),
            access_expires_at: 0,
        };
        let lock = store.lock().unwrap();
        store.save(&lock, &state, &secret).unwrap();
        drop(lock);
        let mut session =
            Session::load_for_upload(&account, std::time::Duration::from_secs(1)).unwrap();
        let lock = session.store.lock().unwrap();
        secret.generation = 2;
        session.store.save(&lock, &state, &secret).unwrap();
        assert_eq!(
            session.refresh_holding(&lock),
            Err(SessionError::NotSignedIn)
        );
    }
}

#[cfg(test)]
mod upload_budget_tests {
    #[test]
    fn a_stalled_credential_backend_does_not_hold_the_caller() {
        let start = std::time::Instant::now();
        let result = super::read_within(std::time::Duration::from_millis(20), || {
            std::thread::sleep(std::time::Duration::from_secs(1));
            7
        });
        assert!(start.elapsed() < std::time::Duration::from_millis(500));
        assert!(result.is_none());
    }
}

/// Waits for the renewal within the caller's upload `budget`, measured from `started`
/// (two seconds, or what a loaded-runner test lifted it to). Only renewal runs independently. No body, upload request, or sync admission
/// is handed to this process. Once rotation starts it keeps the ordinary client
/// timeout and persists under the lifecycle lock even if the parent has exited.
pub(crate) fn renew_for_upload(
    io: &impeccable_common::Io,
    account: &Account,
    started: std::time::Instant,
    budget: std::time::Duration,
    verb: &str,
) -> Option<Session> {
    renew_for_upload_env(&io.env, account, started, budget, verb)
}

/// [`renew_for_upload`] for callers that hold only the process environment.
pub(crate) fn renew_for_upload_env(
    env: &std::collections::HashMap<String, String>,
    account: &Account,
    started: std::time::Instant,
    budget: std::time::Duration,
    verb: &str,
) -> Option<Session> {
    use std::process::{Command, Stdio};
    let mut command = Command::new(std::env::current_exe().ok()?);
    command
        .arg(verb)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    impeccable_common::proc::detach(&mut command);
    #[cfg(windows)]
    prevent_refresh_stdio_inheritance()?;
    let mut child = command.spawn().ok()?;
    loop {
        if child.try_wait().ok()?.is_some() {
            let left = budget.checked_sub(started.elapsed())?;
            return Session::load_for_upload(account, left);
        }
        if started.elapsed() >= budget {
            // Reap when possible, but never kill a rotation in flight.
            let _ = std::thread::Builder::new().spawn(move || {
                let _ = child.wait();
            });
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Hidden renewal-only verb. A busy lifecycle lock skips renewal immediately.
pub(crate) fn run_upload_refresh(args: &[String], io: &mut impeccable_common::Io) -> i32 {
    if !args.is_empty() {
        return 1;
    }
    let Ok(account) = Account::from_env(&io.env) else {
        return 0;
    };
    let Some(mut session) = Session::load_for_upload(&account, std::time::Duration::from_secs(2))
    else {
        return 0;
    };
    let _ = session.access_token_within(std::time::Duration::ZERO);
    0
}

/// A detached Windows child can inherit the CLI's original capture-pipe
/// handles even with its own stdio redirected to NUL. That keeps a harness's
/// output() waiting for EOF until renewal ends. Clearing only inheritance
/// leaves the parent's streams usable and keeps renewal independent of them.
#[cfg(windows)]
fn prevent_refresh_stdio_inheritance() -> Option<()> {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(kind: u32) -> *mut c_void;
        fn GetFileType(handle: *mut c_void) -> u32;
        fn SetHandleInformation(handle: *mut c_void, mask: u32, flags: u32) -> i32;
    }
    for kind in [-10i32, -11, -12] {
        // SAFETY: these are the three documented standard-handle selectors.
        // We change no ownership and clear only HANDLE_FLAG_INHERIT.
        unsafe {
            let handle = GetStdHandle(kind as u32);
            // Only capture pipes need EOF isolation; console handles are left alone.
            if !handle.is_null()
                && handle as isize != -1
                && GetFileType(handle) == 3
                && SetHandleInformation(handle, 1, 0) == 0
            {
                return None;
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod review_regressions {
    use super::*;
    fn fixture() -> (Account, State, Secret) {
        let account = Account {
            issuer: "http://127.0.0.1:1".into(),
            home: std::env::temp_dir().join(format!("review-session-{}", oauth::random_b64(12))),
        };
        let state = State {
            schema: 1,
            taste: false,
            scopes: vec![],
            issuer: account.issuer.clone(),
            generation: 3,
            signed_in: true,
            backend: Backend::File,
            token_endpoint: format!("{}/oauth/token", account.issuer),
            revocation_endpoint: None,
            login: 1,
            subject: None,
            signed_out_at: 0,
            file_until_signed: false,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
        };
        let secret = Secret {
            generation: 3,
            access_token: "test-access".into(),
            refresh_token: "test-refresh".into(),
            access_expires_at: now() + 900,
        };
        (account, state, secret)
    }
    #[test]
    fn upload_cannot_adopt_another_login_or_generation_lineage() {
        let (account, state, secret) = fixture();
        let store = Store::new(&account);
        let lock = store.lock().unwrap();
        store.save(&lock, &state, &secret).unwrap();
        drop(lock);
        let session =
            Session::load_for_upload(&account, std::time::Duration::from_secs(1)).unwrap();
        assert!(session.matches_upload(&state));
        let mut earlier = state.clone();
        earlier.generation -= 1;
        assert!(
            session.matches_upload(&earlier),
            "ordinary refresh is allowed"
        );
        let mut original = state.clone();
        original.login += 1;
        assert!(!session.matches_upload(&original));
        original = state.clone();
        original.generation += 1;
        assert!(
            !session.matches_upload(&original),
            "generation must not go backwards"
        );
        original = state.clone();
        original.signed_out_at = 2;
        assert!(!session.matches_upload(&original), "logout lineage changed");
        std::fs::remove_dir_all(account.home).unwrap();
    }
    #[test]
    fn taste_loader_keeps_renewal_noninteractive() {
        let fake = crate::test_fake::Fake::start();
        fake.knobs.lock().unwrap().taste = true;
        let env = fake.env("taste-noninteractive");
        crate::login(&env, &mut |url| crate::test_fake::browser(url), std::time::Duration::from_secs(10)).unwrap();
        let account = Account::from_env(&env).unwrap();
        let store = Store::new(&account);
        let state = store.state().unwrap();
        assert_eq!(state.backend, Backend::File);
        let mut secret = store.secret(&state).unwrap();
        let mut session = crate::taste::load_session(&account).unwrap();
        assert!(session.noninteractive);
        let lock = store.lock().unwrap();
        secret.generation += 1;
        store.save(&lock, &state, &secret).unwrap();
        // Renewal must reject a replacement secret before making a request.
        assert!(matches!(session.refresh_holding(&lock), Err(SessionError::NotSignedIn)));
        drop(lock);
        assert!(crate::taste::load_session(&account).is_none());
        std::fs::remove_dir_all(account.home).unwrap();
    }

    #[test]
    fn a_started_refresh_outlives_the_reads_time_and_keeps_the_new_token() {
        // Catches: a read's deadline cutting short a refresh the service has already rotated, so the spent token is kept and the next refresh signs the person out.
        let fake = crate::test_fake::Fake::start();
        let env = fake.env("renew-outlives-deadline");
        crate::login(&env, &mut |url| crate::test_fake::browser(url), std::time::Duration::from_secs(10)).unwrap();
        let account = Account::from_env(&env).unwrap();
        let mut session = Session::load(&account).unwrap();
        session.secret.access_expires_at = 0;
        let asked = fake.hits("/oauth/token");
        let gate = fake.hold("/oauth/token");
        let ms = std::time::Duration::from_millis;
        let by = std::time::Instant::now() + ms(250);
        let reading = std::thread::spawn(move || {
            let _ = session.get_by("/cli/v1/entitlement", by);
        });
        fake.wait_for_hits("/oauth/token", asked + 1);
        // The service has rotated; it answers well after the read's time.
        while std::time::Instant::now() < by + ms(100) {
            std::thread::yield_now();
        }
        gate.open();
        reading.join().unwrap();
        let store = Store::new(&account);
        let saved = store.secret(&store.state().unwrap()).unwrap();
        assert!(fake.record.lock().unwrap().refresh_is_live(&saved.refresh_token));
        std::fs::remove_dir_all(account.home).unwrap();
    }

    #[test]
    fn setup_locked_loader_is_noninteractive_and_rejects_mismatched_generations() {
        let (account, state, mut secret) = fixture();
        let store = Store::new(&account);
        let lock = store.lock().unwrap();
        store.save(&lock, &state, &secret).unwrap();
        assert!(
            Session::load_for_upload_locked(&account, &lock)
                .unwrap()
                .noninteractive
        );
        secret.generation += 1;
        store.save(&lock, &state, &secret).unwrap();
        assert!(Session::load_for_upload_locked(&account, &lock).is_none());
        drop(lock);
        std::fs::remove_dir_all(account.home).unwrap();
    }
}

#[cfg(test)]
mod migration_tests {
    use super::*;
    use crate::store::{read_private, write_private};

    struct FakeOps {
        keychain_secret: Option<Secret>,
        keychain_read_err: Option<String>,
        keychain_noninteractive_blocked: bool,
        keychain_write_err: Option<String>,
        keychain_unlocked: bool,
        interactive_reads: usize,
        noninteractive_reads: usize,
        noninteractive_keychain_writes: usize,
        keychain_deletes: usize,
        file_delete_fail: bool,
        cleanup_attempts: usize,
        stderr: Vec<String>,
        /// Optional hook run on the second `try_state` call (inside the lock) to simulate a racing migrator or logout.
        on_second_state_read: Option<Box<dyn FnOnce(&Store)>>,
        state_reads: usize,
    }

    impl FakeOps {
        fn new(secret: Option<Secret>) -> Self {
            Self {
                keychain_secret: secret,
                keychain_read_err: None,
                keychain_noninteractive_blocked: false,
                keychain_write_err: None,
                keychain_unlocked: true,
                interactive_reads: 0,
                noninteractive_reads: 0,
                noninteractive_keychain_writes: 0,
                keychain_deletes: 0,
                file_delete_fail: false,
                cleanup_attempts: 0,
                stderr: Vec::new(),
                on_second_state_read: None,
                state_reads: 0,
            }
        }
    }

    impl SecretOps for FakeOps {
        fn try_state(&mut self, store: &Store) -> Result<Option<State>, String> {
            self.state_reads += 1;
            if self.state_reads == 2 {
                if let Some(hook) = self.on_second_state_read.take() {
                    hook(store);
                }
            }
            store.try_recorded_state()
        }

        fn write_state(&mut self, store: &Store, _lock: &Lock, state: &State) -> Result<(), String> {
            store.write_state(state)
        }

        fn read_interactive(
            &mut self,
            store: &Store,
            state: &State,
        ) -> Result<Option<Secret>, String> {
            self.interactive_reads += 1;
            match state.backend {
                Backend::File => Ok(read_private(&store.dir().join("credentials.json"))?
                    .and_then(|b| serde_json::from_slice(&b).ok())),
                Backend::Keychain => {
                    if let Some(err) = &self.keychain_read_err {
                        return Err(err.clone());
                    }
                    Ok(self.keychain_secret.clone())
                }
            }
        }

        fn read_migration(
            &mut self,
            store: &Store,
            _lock: &Lock,
            state: &State,
        ) -> Result<Option<Secret>, String> {
            assert!(
                state.keychain_migration_attempted,
                "one-shot marker must be set in state before interactive Keychain migration read"
            );
            assert!(
                store.recorded_state().is_some_and(|s| s.keychain_migration_attempted),
                "one-shot marker must be durably persisted on disk before interactive Keychain migration read"
            );
            self.read_interactive(store, state)
        }

        fn read_noninteractive(
            &mut self,
            store: &Store,
            state: &State,
        ) -> Result<Option<Secret>, String> {
            self.noninteractive_reads += 1;
            match state.backend {
                Backend::File => Ok(read_private(&store.dir().join("credentials.json"))?
                    .and_then(|b| serde_json::from_slice(&b).ok())),
                Backend::Keychain => {
                    if self.keychain_noninteractive_blocked {
                        return Ok(None);
                    }
                    if let Some(err) = &self.keychain_read_err {
                        return Err(err.clone());
                    }
                    Ok(self.keychain_secret.clone())
                }
            }
        }

        fn save_interactive(
            &mut self,
            store: &Store,
            _lock: &Lock,
            state: &State,
            secret: &Secret,
        ) -> Result<(), String> {
            let bytes = serde_json::to_vec(secret).unwrap();
            match state.backend {
                Backend::File => {
                    write_private(&store.dir().join("credentials.json"), &bytes)?;
                    store.write_state(state)?;
                    self.keychain_secret = None;
                    self.keychain_deletes += 1;
                }
                Backend::Keychain => {
                    if let Some(err) = &self.keychain_write_err {
                        return Err(err.clone());
                    }
                    self.keychain_secret = Some(secret.clone());
                    store.write_state(state)?;
                    let _ = std::fs::remove_file(store.dir().join("credentials.json"));
                }
            }
            Ok(())
        }

        fn save_noninteractive(
            &mut self,
            store: &Store,
            lock: &Lock,
            state: &mut State,
            secret: &Secret,
        ) -> Result<(), String> {
            let bytes = serde_json::to_vec(secret).unwrap();
            match state.backend {
                Backend::File => {
                    write_private(&store.dir().join("credentials.json"), &bytes)?;
                    state.pending_file_cleanup = false;
                    store.write_state(state)?;
                    self.keychain_secret = None;
                    self.keychain_deletes += 1;
                }
                Backend::Keychain => {
                    self.noninteractive_keychain_writes += 1;
                    if let Some(err) = &self.keychain_write_err {
                        return Err(err.clone());
                    }
                    if self.keychain_noninteractive_blocked {
                        return Err("keychain item could not be verified without user interaction".into());
                    }
                    let needs_cleanup = state.pending_file_cleanup
                        || std::fs::symlink_metadata(store.dir().join("credentials.json")).is_ok();
                    self.keychain_secret = Some(secret.clone());
                    state.pending_file_cleanup = needs_cleanup;
                    store.write_state(state)?;
                    if needs_cleanup {
                        self.finish_pending_file_cleanup(store, lock, state);
                    }
                }
            }
            Ok(())
        }

        fn finish_pending_file_cleanup(&mut self, store: &Store, lock: &Lock, state: &mut State) {
            self.cleanup_attempts += 1;
            if self.file_delete_fail {
                return;
            }
            let _ = store.finish_pending_file_cleanup(lock, state);
        }

        fn keychain_unlocked(&mut self) -> bool {
            self.keychain_unlocked
        }

        fn emit_stderr_notice(&mut self, msg: &str) {
            self.stderr.push(msg.to_string());
        }
    }

    fn setup_state(backend: Backend, file_until_signed: bool, generation: u64) -> (Account, Store, State, Secret) {
        let home = std::env::temp_dir().join(format!(
            "migrate-test-{}",
            crate::oauth::random_b64(12)
        ));
        let account = Account {
            issuer: "https://api.example.test".into(),
            home,
        };
        let store = Store::new(&account);
        let state = State {
            schema: 1,
            taste: true,
            scopes: vec!["account:read".into(), "rules:read".into()],
            issuer: account.issuer.clone(),
            generation,
            signed_in: true,
            backend,
            token_endpoint: "https://api.example.test/oauth/token".into(),
            revocation_endpoint: Some("https://api.example.test/oauth/revoke".into()),
            login: 1,
            subject: None,
            signed_out_at: 0,
            file_until_signed,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
        };
        let secret = Secret {
            generation,
            refresh_token: "rt-1".into(),
            access_token: "at-1".into(),
            access_expires_at: now() + 3600,
        };
        store.write_state(&state).unwrap();
        if backend == Backend::File {
            let bytes = serde_json::to_vec(&secret).unwrap();
            write_private(&store.dir().join("credentials.json"), &bytes).unwrap();
        }
        (account, store, state, secret)
    }

    #[test]
    fn interactive_move_keychain_to_file_emits_notice_moves_once_and_deletes_keychain() {
        let (account, store, _state, secret) = setup_state(Backend::Keychain, false, 4);
        let mut ops = FakeOps::new(Some(secret.clone()));
        let session = Session::load_with(
            &account,
            None,
            MigrationPolicy::MoveKeychainToFile,
            None,
            &mut ops,
        )
        .unwrap();

        assert_eq!(ops.stderr, vec![MOVE_TO_FILE_NOTICE]);
        assert_eq!(ops.interactive_reads, 1);
        assert_eq!(ops.keychain_deletes, 1);
        assert!(ops.keychain_secret.is_none());
        assert_eq!(session.state.backend, Backend::File);
        assert!(session.state.file_until_signed);
        assert_eq!(session.state.generation, 5);
        assert_eq!(session.state.login, 1, "login lineage must stay intact");
        assert_eq!(session.secret.generation, 5);
        assert_eq!(session.secret.refresh_token, "rt-1");

        let disk_state = store.recorded_state().unwrap();
        assert_eq!(disk_state.backend, Backend::File);
        assert!(disk_state.file_until_signed);
        assert_eq!(disk_state.generation, 5);
        let disk_secret: Secret =
            serde_json::from_slice(&read_private(&store.dir().join("credentials.json")).unwrap().unwrap()).unwrap();
        assert_eq!(disk_secret.generation, 5);
        assert_eq!(disk_secret.refresh_token, "rt-1");

        // Second load sees Backend::File: no notice, no keychain read.
        let mut ops2 = FakeOps::new(None);
        let session2 = Session::load_with(
            &account,
            None,
            MigrationPolicy::MoveKeychainToFile,
            None,
            &mut ops2,
        )
        .unwrap();
        assert!(ops2.stderr.is_empty());
        assert_eq!(session2.state.generation, 5);
        let _ = std::fs::remove_dir_all(account.home);
    }

    #[test]
    fn interactive_move_handles_racing_migrator_and_racing_logout() {
        // 1. Racing migrator already moved state.json to File before we took the lock.
        let (account, _store, state, secret) = setup_state(Backend::Keychain, false, 2);
        let migrated_state = State {
            backend: Backend::File,
            file_until_signed: true,
            generation: 3,
            ..state.clone()
        };
        let migrated_secret = Secret { generation: 3, ..secret.clone() };
        let mut ops = FakeOps::new(Some(secret.clone()));
        ops.on_second_state_read = Some(Box::new(move |s| {
            write_private(
                &s.dir().join("credentials.json"),
                &serde_json::to_vec(&migrated_secret).unwrap(),
            )
            .unwrap();
            s.write_state(&migrated_state).unwrap();
        }));
        let session = Session::load_with(
            &account,
            None,
            MigrationPolicy::MoveKeychainToFile,
            None,
            &mut ops,
        )
        .unwrap();
        assert!(ops.stderr.is_empty(), "must not emit notice when racing migrator already moved");
        assert_eq!(session.state.backend, Backend::File);
        assert_eq!(session.state.generation, 3);
        let _ = std::fs::remove_dir_all(account.home);

        // 2. Racing logout wrote a tombstone before we took the lock.
        let (account, _store, state, secret) = setup_state(Backend::Keychain, false, 2);
        let tomb = State { signed_in: false, generation: 3, signed_out_at: 3, login: 0, ..state };
        let mut ops = FakeOps::new(Some(secret));
        ops.on_second_state_read = Some(Box::new(move |s| {
            s.write_state(&tomb).unwrap();
        }));
        let err = Session::load_with(
            &account,
            None,
            MigrationPolicy::MoveKeychainToFile,
            None,
            &mut ops,
        )
        .err()
        .unwrap();
        assert_eq!(err, SessionError::NotSignedIn);
        assert!(ops.stderr.is_empty());
        assert_eq!(ops.interactive_reads, 0);
        let _ = std::fs::remove_dir_all(account.home);
    }

    #[test]
    fn interactive_move_fails_fast_on_keychain_error_and_mismatched_generation() {
        // 1. Keychain read error (denied/locked/missing) fails fast and names the login command.
        let (account, store, _state, secret) = setup_state(Backend::Keychain, false, 2);
        let mut ops = FakeOps::new(Some(secret));
        ops.keychain_read_err = Some("the keychain prompt was declined".into());
        let err = Session::load_with(
            &account,
            None,
            MigrationPolicy::MoveKeychainToFile,
            None,
            &mut ops,
        )
        .err()
        .unwrap();
        assert!(
            matches!(&err, SessionError::KeychainMigrationRefused(msg) if msg.contains(&crate::next_step::login_command_here())),
            "{err:?}"
        );
        assert_eq!(ops.stderr, vec![MOVE_TO_FILE_NOTICE]);
        let disk = store.recorded_state().unwrap();
        assert_eq!(disk.backend, Backend::Keychain);
        assert!(disk.keychain_migration_attempted, "one-shot marker must persist after decline");
        assert!(!store.dir().join("credentials.json").exists());
        let _ = std::fs::remove_dir_all(account.home);

        // 2. Generation mismatch refuses migration and keeps state untouched.
        let (account, store, _state, mut secret) = setup_state(Backend::Keychain, false, 2);
        secret.generation = 99;
        let mut ops = FakeOps::new(Some(secret));
        let err = Session::load_with(
            &account,
            None,
            MigrationPolicy::MoveKeychainToFile,
            None,
            &mut ops,
        )
        .err()
        .unwrap();
        assert_eq!(err, SessionError::NotSignedIn);
        assert_eq!(store.recorded_state().unwrap().backend, Backend::Keychain);
        assert!(!store.dir().join("credentials.json").exists());
        let _ = std::fs::remove_dir_all(account.home);
    }

    #[test]
    fn explicit_keychain_override_skips_move_to_file() {
        let (account, store, _state, secret) = setup_state(Backend::Keychain, false, 2);
        let mut ops = FakeOps::new(Some(secret));
        let session = Session::load_with(
            &account,
            None,
            MigrationPolicy::MoveKeychainToFile,
            Some(Backend::Keychain),
            &mut ops,
        )
        .unwrap();
        assert!(ops.stderr.is_empty());
        assert_eq!(session.state.backend, Backend::Keychain);
        assert_eq!(store.recorded_state().unwrap().backend, Backend::Keychain);
        assert!(!store.dir().join("credentials.json").exists());
        let _ = std::fs::remove_dir_all(account.home);
    }

    #[test]
    fn noninteractive_loaders_migrate_quietly_when_readable_and_fail_fast_without_prompting() {
        // 1. load_quietly when Keychain is readable without prompt -> migrates quietly.
        let (account, store, _state, secret) = setup_state(Backend::Keychain, false, 3);
        let mut ops = FakeOps::new(Some(secret));
        let session = Session::load_quietly_with(
            &account,
            MigrationPolicy::MoveKeychainToFile,
            None,
            &mut ops,
        )
        .unwrap();
        assert!(ops.stderr.is_empty());
        assert_eq!(ops.interactive_reads, 0);
        assert_eq!(session.state.backend, Backend::File);
        assert!(session.state.file_until_signed);
        assert_eq!(session.state.generation, 4);
        assert_eq!(store.recorded_state().unwrap().backend, Backend::File);
        let _ = std::fs::remove_dir_all(account.home);

        // 2. load_quietly when Keychain requires interaction -> fails fast, zero prompt, zero notice.
        let (account, store, _state, secret) = setup_state(Backend::Keychain, false, 3);
        let mut ops = FakeOps::new(Some(secret));
        ops.keychain_noninteractive_blocked = true;
        let err = Session::load_quietly_with(
            &account,
            MigrationPolicy::MoveKeychainToFile,
            None,
            &mut ops,
        )
        .err()
        .unwrap();
        assert_eq!(err, SessionError::NotSignedIn);
        assert!(ops.stderr.is_empty());
        assert_eq!(ops.interactive_reads, 0);
        assert_eq!(store.recorded_state().unwrap().backend, Backend::Keychain);
        let _ = std::fs::remove_dir_all(account.home);

        // 3. load_for_upload_locked migrates quietly under caller's lock when readable,
        // and returns None immediately when blocked.
        let (account, store, _state, secret) = setup_state(Backend::Keychain, false, 3);
        let lock = store.lock().unwrap();
        let mut ops = FakeOps::new(Some(secret.clone()));
        ops.keychain_noninteractive_blocked = true;
        assert!(
            Session::load_for_upload_locked_with(
                &account,
                &lock,
                MigrationPolicy::MoveKeychainToFile,
                None,
                &mut ops,
            )
            .is_none()
        );
        assert_eq!(ops.interactive_reads, 0);

        ops.keychain_noninteractive_blocked = false;
        let session = Session::load_for_upload_locked_with(
            &account,
            &lock,
            MigrationPolicy::MoveKeychainToFile,
            None,
            &mut ops,
        )
        .unwrap();
        assert!(ops.stderr.is_empty());
        assert_eq!(ops.interactive_reads, 0);
        assert_eq!(session.state.backend, Backend::File);
        assert!(session.state.file_until_signed);
        assert_eq!(session.state.generation, 4);
        drop(lock);
        let _ = std::fs::remove_dir_all(account.home);
    }

    #[test]
    fn signed_release_returns_file_until_signed_to_keychain_and_preserves_explicit_file() {
        // 1. file_until_signed=true + unlocked Keychain -> returns cleanly to Keychain, deletes credentials.json.
        let (account, store, _state, _secret) = setup_state(Backend::File, true, 5);
        let mut ops = FakeOps::new(None);
        let session = Session::load_with(
            &account,
            None,
            MigrationPolicy::ReturnFileToKeychain,
            None,
            &mut ops,
        )
        .unwrap();
        assert!(ops.stderr.is_empty());
        assert_eq!(ops.noninteractive_keychain_writes, 1);
        assert_eq!(session.state.backend, Backend::Keychain);
        assert!(!session.state.file_until_signed);
        assert_eq!(session.state.generation, 6);
        assert_eq!(session.state.login, 1);
        assert_eq!(ops.keychain_secret.as_ref().unwrap().generation, 6);
        assert!(!store.dir().join("credentials.json").exists());
        let disk_state = store.recorded_state().unwrap();
        assert_eq!(disk_state.backend, Backend::Keychain);
        assert!(!disk_state.file_until_signed);
        let _ = std::fs::remove_dir_all(account.home);

        // 2. Explicit =file login (file_until_signed=false) is NEVER auto-migrated.
        let (account, store, _state, _secret) = setup_state(Backend::File, false, 5);
        let mut ops = FakeOps::new(None);
        let session = Session::load_with(
            &account,
            None,
            MigrationPolicy::ReturnFileToKeychain,
            None,
            &mut ops,
        )
        .unwrap();
        assert_eq!(ops.noninteractive_keychain_writes, 0);
        assert_eq!(session.state.backend, Backend::File);
        assert!(store.dir().join("credentials.json").exists());
        let _ = std::fs::remove_dir_all(account.home);

        // 3. Runtime IMPECCABLE_CREDENTIAL_STORE=file prevents auto-return.
        let (account, store, _state, _secret) = setup_state(Backend::File, true, 5);
        let mut ops = FakeOps::new(None);
        let session = Session::load_with(
            &account,
            None,
            MigrationPolicy::ReturnFileToKeychain,
            Some(Backend::File),
            &mut ops,
        )
        .unwrap();
        assert_eq!(ops.noninteractive_keychain_writes, 0);
        assert_eq!(session.state.backend, Backend::File);
        assert!(store.dir().join("credentials.json").exists());
        let _ = std::fs::remove_dir_all(account.home);

        // 4. Locked keychain stays cleanly on File.
        let (account, store, _state, _secret) = setup_state(Backend::File, true, 5);
        let mut ops = FakeOps::new(None);
        ops.keychain_unlocked = false;
        let session = Session::load_with(
            &account,
            None,
            MigrationPolicy::ReturnFileToKeychain,
            None,
            &mut ops,
        )
        .unwrap();
        assert_eq!(ops.noninteractive_keychain_writes, 0);
        assert_eq!(session.state.backend, Backend::File);
        assert!(store.dir().join("credentials.json").exists());
        let _ = std::fs::remove_dir_all(account.home);

        // 5. Keychain write failure stays cleanly on File with credentials.json intact.
        let (account, store, _state, _secret) = setup_state(Backend::File, true, 5);
        let mut ops = FakeOps::new(None);
        ops.keychain_write_err = Some("keychain write failed (-25308)".into());
        let session = Session::load_with(
            &account,
            None,
            MigrationPolicy::ReturnFileToKeychain,
            None,
            &mut ops,
        )
        .unwrap();
        assert_eq!(ops.noninteractive_keychain_writes, 1);
        assert_eq!(session.state.backend, Backend::File);
        assert!(session.state.file_until_signed);
        assert_eq!(session.state.generation, 5);
        assert!(store.dir().join("credentials.json").exists());
        assert_eq!(store.recorded_state().unwrap().backend, Backend::File);
        let _ = std::fs::remove_dir_all(account.home);

        // 6. Non-interactive load_quietly ALSO returns file_until_signed to Keychain cleanly
        // (zero prompt, deletes credentials.json) so MCP-only users don't stay stuck on File.
        let (account, store, _state, _secret) = setup_state(Backend::File, true, 5);
        let mut ops = FakeOps::new(None);
        let session = Session::load_quietly_with(
            &account,
            MigrationPolicy::ReturnFileToKeychain,
            None,
            &mut ops,
        )
        .unwrap();
        assert_eq!(ops.interactive_reads, 0);
        assert_eq!(ops.noninteractive_keychain_writes, 1);
        assert_eq!(session.state.backend, Backend::Keychain);
        assert!(!session.state.file_until_signed);
        assert!(!session.state.pending_file_cleanup);
        assert_eq!(session.state.generation, 6);
        assert!(!store.dir().join("credentials.json").exists());
        let _ = std::fs::remove_dir_all(account.home);

        // 7. Background load_for_upload_locked ALSO returns file_until_signed to Keychain.
        let (account, store, _state, _secret) = setup_state(Backend::File, true, 5);
        let lock = store.lock().unwrap();
        let mut ops = FakeOps::new(None);
        let session = Session::load_for_upload_locked_with(
            &account,
            &lock,
            MigrationPolicy::ReturnFileToKeychain,
            None,
            &mut ops,
        )
        .unwrap();
        assert_eq!(ops.interactive_reads, 0);
        assert_eq!(ops.noninteractive_keychain_writes, 1);
        assert_eq!(session.state.backend, Backend::Keychain);
        assert!(!session.state.file_until_signed);
        assert!(!session.state.pending_file_cleanup);
        assert!(!store.dir().join("credentials.json").exists());
        drop(lock);
        let _ = std::fs::remove_dir_all(account.home);
    }

    #[test]
    fn failed_credentials_delete_marks_pending_cleanup_and_retries_on_later_loads() {
        let (account, store, _state, _secret) = setup_state(Backend::File, true, 5);
        let mut ops = FakeOps::new(None);
        ops.file_delete_fail = true;
        // Return to Keychain commits state with pending_file_cleanup=true, then delete fails.
        let session = Session::load_with(
            &account,
            None,
            MigrationPolicy::ReturnFileToKeychain,
            None,
            &mut ops,
        )
        .unwrap();
        assert_eq!(session.state.backend, Backend::Keychain);
        assert!(session.state.pending_file_cleanup);
        assert!(store.recorded_state().unwrap().pending_file_cleanup);
        assert!(store.dir().join("credentials.json").exists());
        assert_eq!(ops.cleanup_attempts, 1);

        // Next load (even non-interactive load_quietly) retries cleanup, unlinks credentials.json,
        // and clears pending_file_cleanup on disk.
        ops.file_delete_fail = false;
        let session2 = Session::load_quietly_with(
            &account,
            MigrationPolicy::ReturnFileToKeychain,
            None,
            &mut ops,
        )
        .unwrap();
        assert_eq!(session2.state.backend, Backend::Keychain);
        assert!(!session2.state.pending_file_cleanup);
        assert!(!store.recorded_state().unwrap().pending_file_cleanup);
        assert!(!store.dir().join("credentials.json").exists());
        assert_eq!(ops.cleanup_attempts, 2);
        let _ = std::fs::remove_dir_all(account.home);

        // If non-interactive Keychain readback is blocked, background ReturnFileToKeychain
        // must NOT commit Backend::Keychain or delete credentials.json.
        let (account, store, _state, _secret) = setup_state(Backend::File, true, 5);
        let mut ops = FakeOps::new(None);
        ops.keychain_noninteractive_blocked = true;
        let session = Session::load_quietly_with(
            &account,
            MigrationPolicy::ReturnFileToKeychain,
            None,
            &mut ops,
        )
        .unwrap();
        assert_eq!(session.state.backend, Backend::File);
        assert!(session.state.file_until_signed);
        assert!(store.dir().join("credentials.json").exists());
        assert_eq!(store.recorded_state().unwrap().backend, Backend::File);
        let _ = std::fs::remove_dir_all(account.home);

        // Pending cleanup in load_with must NOT skip the backend policy (e.g. a downgrade
        // to MoveKeychainToFile while pending_file_cleanup was still true).
        let (account, store, mut state, secret) = setup_state(Backend::Keychain, false, 6);
        write_private(&store.dir().join("credentials.json"), b"stale-old-file").unwrap();
        state.pending_file_cleanup = true;
        store.write_state(&state).unwrap();
        let mut ops = FakeOps::new(Some(secret));
        let session = Session::load_with(
            &account,
            None,
            MigrationPolicy::MoveKeychainToFile,
            None,
            &mut ops,
        )
        .unwrap();
        assert_eq!(ops.cleanup_attempts, 1);
        assert_eq!(session.state.backend, Backend::File);
        assert!(session.state.file_until_signed);
        assert!(!session.state.pending_file_cleanup);
        assert_eq!(session.state.generation, 7);
        let _ = std::fs::remove_dir_all(account.home);
    }

    #[test]
    fn load_quietly_reads_under_lock_and_refuses_generation_mismatch() {
        // 1. Mismatched generation between state.json and secret is refused with NotSignedIn.
        let (account, store, state, mut secret) = setup_state(Backend::File, false, 3);
        secret.generation = 4;
        write_private(
            &store.dir().join("credentials.json"),
            &serde_json::to_vec(&secret).unwrap(),
        )
        .unwrap();
        assert_eq!(state.generation, 3);
        let mut ops = FakeOps::new(None);
        let err = Session::load_quietly_with(&account, MigrationPolicy::None, None, &mut ops)
            .err()
            .unwrap();
        assert_eq!(err, SessionError::NotSignedIn);
        let _ = std::fs::remove_dir_all(account.home);

        // 2. While another process holds store.lock(), load_quietly waits on the bounded lock
        // instead of reading unlocked state/secret.
        let (account, store, _state, _secret) = setup_state(Backend::File, false, 3);
        let lock = store.lock().unwrap();
        let mut ops = FakeOps::new(None);
        let err = Session::load_quietly_with(&account, MigrationPolicy::None, None, &mut ops)
            .err()
            .unwrap();
        assert!(matches!(err, SessionError::Local(_)), "{err:?}");
        assert_eq!(ops.state_reads, 0, "must not read state before acquiring lock");
        assert_eq!(ops.noninteractive_reads, 0, "must not read secret before acquiring lock");
        drop(lock);
        let _ = std::fs::remove_dir_all(account.home);
    }

    #[test]
    fn load_holding_migrates_without_deadlocking_in_either_direction() {
        // 1. Keychain -> File while caller already holds store.lock() (e.g. `setup forget`).
        let (account, store, _state, secret) = setup_state(Backend::Keychain, false, 2);
        let lock = store.lock().unwrap();
        let mut ops = FakeOps::new(Some(secret));
        let session = Session::load_with(
            &account,
            Some(&lock),
            MigrationPolicy::MoveKeychainToFile,
            None,
            &mut ops,
        )
        .unwrap();
        assert_eq!(session.state.backend, Backend::File);
        assert!(session.state.file_until_signed);
        assert_eq!(session.state.generation, 3);
        drop(lock);
        let _ = std::fs::remove_dir_all(account.home);

        // 2. File -> Keychain while caller already holds store.lock().
        let (account, store, _state, _secret) = setup_state(Backend::File, true, 4);
        let lock = store.lock().unwrap();
        let mut ops = FakeOps::new(None);
        let session = Session::load_with(
            &account,
            Some(&lock),
            MigrationPolicy::ReturnFileToKeychain,
            None,
            &mut ops,
        )
        .unwrap();
        assert_eq!(session.state.backend, Backend::Keychain);
        assert!(!session.state.file_until_signed);
        assert_eq!(session.state.generation, 5);
        drop(lock);
        let _ = std::fs::remove_dir_all(account.home);
    }

    #[test]
    fn oneshot_guard_never_repeats_interactive_keychain_read_after_deny_auth_fail_or_locked() {
        for (label, code) in [
            ("deny (-128)", -128),
            ("auth fail (-25293)", -25293),
            ("locked (-25308)", -25308),
        ] {
            let (account, store, _state, secret) = setup_state(Backend::Keychain, false, 2);
            let mut ops = FakeOps::new(Some(secret));
            ops.keychain_read_err = Some(crate::store::keychain_error("read", code));

            // Repeated interactive Session::load calls must invoke the interactive
            // Keychain reader AT MOST ONCE across N calls and never loop.
            for attempt in 1..=5 {
                let err = Session::load_with(
                    &account,
                    None,
                    MigrationPolicy::MoveKeychainToFile,
                    None,
                    &mut ops,
                )
                .err()
                .unwrap();
                assert!(
                    matches!(&err, SessionError::KeychainMigrationRefused(msg) if msg.contains(&crate::next_step::login_command_here())),
                    "{label} attempt {attempt}: unexpected error {err:?}"
                );
            }
            assert_eq!(
                ops.interactive_reads, 1,
                "{label}: interactive Keychain read must run at most once"
            );
            assert_eq!(
                ops.stderr,
                vec![MOVE_TO_FILE_NOTICE],
                "{label}: migration notice must only be emitted before the single attempt"
            );
            let disk = store.recorded_state().unwrap();
            assert_eq!(disk.backend, Backend::Keychain);
            assert!(disk.keychain_migration_attempted);
            assert!(!store.dir().join("credentials.json").exists());

            // Once Developer ID signing lands (ReturnFileToKeychain), the marker
            // resets cleanly and Keychain reads work again.
            ops.keychain_read_err = None;
            let signed_session = Session::load_with(
                &account,
                None,
                MigrationPolicy::ReturnFileToKeychain,
                None,
                &mut ops,
            )
            .unwrap();
            assert_eq!(signed_session.state.backend, Backend::Keychain);
            assert!(!signed_session.state.keychain_migration_attempted);
            assert!(!store.recorded_state().unwrap().keychain_migration_attempted);
            let _ = std::fs::remove_dir_all(account.home);
        }
    }

    #[test]
    fn quiet_sign_in_status_distinguishes_migration_and_refused_without_prompting() {
        // 1. Keychain recorded + non-interactive read blocked + not yet attempted -> keychain-migration.
        let (account, store, mut state, secret) = setup_state(Backend::Keychain, false, 3);
        let mut ops = FakeOps::new(Some(secret.clone()));
        ops.keychain_noninteractive_blocked = true;
        assert_eq!(
            Session::quiet_sign_in_status_with(
                &account,
                MigrationPolicy::MoveKeychainToFile,
                None,
                &mut ops,
            ),
            QuietSignInStatus::NeedsSignIn(SignInNeeded::KeychainMigration)
        );
        assert_eq!(ops.interactive_reads, 0, "quiet status must never prompt Keychain");
        assert!(ops.stderr.is_empty());

        // 2. Once keychain_migration_attempted is true -> keychain-refused (still zero prompt).
        state.keychain_migration_attempted = true;
        store.write_state(&state).unwrap();
        assert_eq!(
            Session::quiet_sign_in_status_with(
                &account,
                MigrationPolicy::MoveKeychainToFile,
                None,
                &mut ops,
            ),
            QuietSignInStatus::NeedsSignIn(SignInNeeded::KeychainRefused)
        );
        assert_eq!(ops.interactive_reads, 0);

        // 3. When non-interactive Keychain read succeeds -> migrates quietly and reports SignedIn.
        ops.keychain_noninteractive_blocked = false;
        assert_eq!(
            Session::quiet_sign_in_status_with(
                &account,
                MigrationPolicy::MoveKeychainToFile,
                None,
                &mut ops,
            ),
            QuietSignInStatus::SignedIn
        );
        assert_eq!(ops.interactive_reads, 0);
        assert_eq!(store.recorded_state().unwrap().backend, Backend::File);
        assert!(!store.recorded_state().unwrap().keychain_migration_attempted);

        // 4. Signed-out state -> SignedOut.
        state.signed_in = false;
        store.write_state(&state).unwrap();
        assert_eq!(
            Session::quiet_sign_in_status_with(
                &account,
                MigrationPolicy::MoveKeychainToFile,
                None,
                &mut ops,
            ),
            QuietSignInStatus::SignedOut
        );
        let _ = std::fs::remove_dir_all(account.home);
    }

    #[test]
    fn migrate_keychain_if_needed_runs_once_for_interactive_update() {
        // 1. Successful one-shot move on unsigned macOS release.
        let (account, store, _state, secret) = setup_state(Backend::Keychain, false, 2);
        let mut ops = FakeOps::new(Some(secret));
        assert_eq!(
            Session::migrate_keychain_if_needed_with(
                &account,
                MigrationPolicy::MoveKeychainToFile,
                None,
                false,
                &mut ops,
            ),
            Ok(true)
        );
        assert_eq!(ops.interactive_reads, 1);
        assert_eq!(store.recorded_state().unwrap().backend, Backend::File);
        // Second call sees Backend::File and does nothing.
        assert_eq!(
            Session::migrate_keychain_if_needed_with(
                &account,
                MigrationPolicy::MoveKeychainToFile,
                None,
                false,
                &mut ops,
            ),
            Ok(false)
        );
        assert_eq!(ops.interactive_reads, 1);
        let _ = std::fs::remove_dir_all(account.home);

        // 2. Declined once -> persists marker, returns Err, and a second update does nothing (0 reads).
        let (account, store, _state, secret) = setup_state(Backend::Keychain, false, 2);
        let mut ops = FakeOps::new(Some(secret));
        ops.keychain_read_err = Some(crate::store::keychain_error("read", -128));
        let err = Session::migrate_keychain_if_needed_with(
            &account,
            MigrationPolicy::MoveKeychainToFile,
            None,
            false,
            &mut ops,
        )
        .unwrap_err();
        assert!(err.contains(&crate::next_step::login_command_here()), "{err}");
        assert_eq!(ops.interactive_reads, 1);
        assert!(store.recorded_state().unwrap().keychain_migration_attempted);
        assert_eq!(
            Session::migrate_keychain_if_needed_with(
                &account,
                MigrationPolicy::MoveKeychainToFile,
                None,
                false,
                &mut ops,
            ),
            Ok(false)
        );
        assert_eq!(ops.interactive_reads, 1);
        let _ = std::fs::remove_dir_all(account.home);
    }

    #[test]
    fn no_keychain_prompt_disables_all_interactive_keychain_calls_even_on_session_load() {
        // 1. Blocked Keychain + no_keychain_prompt=true on both MoveKeychainToFile and None:
        //    interactive_reads == 0, no notice emitted, marker NOT burned.
        for policy in [MigrationPolicy::MoveKeychainToFile, MigrationPolicy::None] {
            let (account, store, _state, secret) = setup_state(Backend::Keychain, false, 2);
            let mut ops = FakeOps::new(Some(secret));
            ops.keychain_noninteractive_blocked = true;
            let err = Session::load_with_prompt(&account, None, policy, None, true, &mut ops)
                .err()
                .unwrap();
            assert!(
                matches!(err, SessionError::CredentialStore(_)),
                "{policy:?}: expected CredentialStore, got {err:?}"
            );
            assert_eq!(ops.interactive_reads, 0, "{policy:?}: must never call interactive Keychain");
            assert_eq!(ops.noninteractive_reads, 1);
            assert!(ops.stderr.is_empty(), "{policy:?}: must not emit interactive migration notice");
            assert!(
                !store.recorded_state().unwrap().keychain_migration_attempted,
                "{policy:?}: must not burn one-shot migration marker when prompts are suppressed"
            );
            let _ = std::fs::remove_dir_all(account.home);
        }

        // 2. Readable Keychain + no_keychain_prompt=true: uses non-interactive read only,
        //    migrates quietly to File on MoveKeychainToFile, and marks session noninteractive.
        let (account, store, _state, secret) = setup_state(Backend::Keychain, false, 2);
        let mut ops = FakeOps::new(Some(secret));
        let session = Session::load_with_prompt(
            &account,
            None,
            MigrationPolicy::MoveKeychainToFile,
            None,
            true,
            &mut ops,
        )
        .unwrap();
        assert_eq!(ops.interactive_reads, 0);
        assert_eq!(ops.noninteractive_reads, 1);
        assert!(session.noninteractive);
        assert_eq!(session.state.backend, Backend::File);
        assert_eq!(store.recorded_state().unwrap().backend, Backend::File);
        let _ = std::fs::remove_dir_all(account.home);

        // 3. migrate_keychain_if_needed with no_keychain_prompt=true is a complete no-op.
        let (account, store, _state, secret) = setup_state(Backend::Keychain, false, 2);
        let mut ops = FakeOps::new(Some(secret));
        assert_eq!(
            Session::migrate_keychain_if_needed_with(
                &account,
                MigrationPolicy::MoveKeychainToFile,
                None,
                true,
                &mut ops,
            ),
            Ok(false)
        );
        assert_eq!(ops.interactive_reads, 0);
        assert!(!store.recorded_state().unwrap().keychain_migration_attempted);
        let _ = std::fs::remove_dir_all(account.home);
    }
}
