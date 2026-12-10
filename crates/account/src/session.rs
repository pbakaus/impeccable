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

/// Refresh this long before the access token's stated expiry.
const SKEW_SECS: u64 = 60;

#[derive(Debug, PartialEq, Eq)]
pub enum SessionError {
    /// No sign-in, or a logout happened (the tombstone).
    NotSignedIn,
    /// The service no longer honours the refresh token; signed out locally.
    Expired,
    Api(ApiError),
    Local(String),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionError::NotSignedIn => f.write_str("not signed in"),
            SessionError::Expired => f.write_str("your sign-in expired"),
            SessionError::Api(e) => write!(f, "{e}"),
            SessionError::Local(e) => f.write_str(e),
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
        let store = Store::new(account);
        let state = store
            .try_state()
            .map_err(SessionError::Local)?
            .filter(|s| s.signed_in)
            .ok_or(SessionError::NotSignedIn)?;
        let secret = store
            .try_secret(&state)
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
        let store = Store::new(account);
        let state = store
            .try_state()
            .map_err(SessionError::Local)?
            .filter(|s| s.signed_in)
            .ok_or(SessionError::NotSignedIn)?;
        let secret = store
            .try_secret_noninteractive(&state)
            .map_err(SessionError::Local)?
            .ok_or(SessionError::NotSignedIn)?;
        Ok(Session {
            client: Client::new(account),
            store,
            state,
            secret,
            noninteractive: true,
        })
    }

    /// Read existing credentials without prompting, with a caller-owned deadline.
    /// The worker only reads; timing out cannot rotate tokens or upload later.
    pub(crate) fn load_for_upload(account: &Account, wait: std::time::Duration) -> Option<Session> {
        let account = account.clone();
        read_within(wait, move || {
            let store = Store::new(&account);
            let _lock = store.lock_for(std::time::Duration::ZERO).ok()?;
            Self::load_for_upload_locked(&account)
        })
        .flatten()
    }

    /// `load_for_upload`, waiting up to `wait` for the sign-in lock instead of trying it once:
    /// for a worker another worker may be starting beside (`context` starts the switch and
    /// taste refreshes together), so the second waits its turn rather than skipping (REN-2056 walk).
    pub(crate) fn load_for_upload_waiting(account: &Account, wait: std::time::Duration) -> Option<Session> {
        let account = account.clone();
        let lock_wait = wait.saturating_sub(std::time::Duration::from_millis(250));
        read_within(wait, move || {
            let store = Store::new(&account);
            let _lock = store.lock_for(lock_wait).ok()?;
            Self::load_for_upload_locked(&account)
        })
        .flatten()
    }

    /// Renewal may advance the generation, but must retain this upload's login lineage.
    pub(crate) fn matches_upload(&self, original: &State) -> bool {
        self.state.signed_in
            && original.signed_in
            && self.state.issuer == original.issuer
            && self.state.login == original.login
            && self.state.signed_out_at == original.signed_out_at
            && self.state.generation >= original.generation
            && self.secret.generation == self.state.generation
    }

    /// Caller already holds the lifecycle lock.
    pub(crate) fn load_for_upload_locked(account: &Account) -> Option<Session> {
        let store = Store::new(account);
        let state = store.try_state().ok()??;
        if !state.signed_in {
            return None;
        }
        let secret = store.try_secret_noninteractive(&state).ok()??;
        // Never adopt the secret-first crash window of a replacement login.
        if secret.generation != state.generation {
            return None;
        }
        Some(Session {
            client: Client::new(account),
            store,
            state,
            secret,
            noninteractive: true,
        })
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
        let lock = self.store.lock_for(wait).map_err(SessionError::Local)?;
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
        let lock = self.store.lock().map_err(SessionError::Local)?;
        self.refresh_holding(&lock)
    }

    /// [`Session::refresh`] for a caller that already holds the lock.
    pub fn refresh_holding(&mut self, lock: &Lock) -> Result<(), SessionError> {
        let state = self
            .store
            .state()
            .filter(|s| s.signed_in)
            .ok_or(SessionError::NotSignedIn)?;
        let secret = if self.noninteractive {
            self.store
                .try_secret_noninteractive(&state)
                .map_err(SessionError::Local)?
        } else {
            self.store.secret(&state)
        }
        .ok_or(SessionError::NotSignedIn)?;
        if self.noninteractive && secret.generation != state.generation {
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
        if self.noninteractive && !self.store.can_save_noninteractive(&state) {
            return Err(SessionError::NotSignedIn);
        }
        match oauth::refresh(
            &self.client,
            self.account(),
            &state.token_endpoint,
            &secret.refresh_token,
            &state.scopes,
        ) {
            Ok(tokens) => {
                // A renewal that drops `taste:read` takes the cached rules with
                // it, under this lock and before the grant is saved: a crash in
                // between costs a refetch, never rules nothing would refresh.
                if !tokens.taste {
                    self.store.clear_taste(lock);
                }
                let generation = state.generation + 1;
                let next_state = State {
                    taste: tokens.taste,
                    scopes: tokens.scopes.unwrap_or_else(|| state.scopes.clone()),
                    generation,
                    ..state
                };
                let next_secret = Secret {
                    generation,
                    refresh_token: tokens.refresh_token,
                    access_token: tokens.access_token,
                    access_expires_at: now() + tokens.expires_in,
                };
                let saved = if self.noninteractive {
                    self.store
                        .save_noninteractive(lock, &next_state, &next_secret)
                } else {
                    self.store.save(lock, &next_state, &next_secret)
                };
                saved.map_err(SessionError::Local)?;
                self.state = next_state;
                self.secret = next_secret;
                Ok(())
            }
            Err(ApiError::Status { status: 400, code })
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
        let url = format!("{}{path}", self.account().issuer);
        let fresh = self.secret.access_expires_at > now() + SKEW_SECS;
        if !fresh {
            self.renew_by(by)?;
        }
        let read = |s: &Session, renewed: bool| {
            let token = Some(s.secret.access_token.as_str());
            if renewed {
                Client::with_deadline(s.account(), left(by)).get_json(&url, token)
            } else {
                s.client.get_json(&url, token)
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
            .map_err(SessionError::Local)?;
        if left(by).is_zero() {
            return Err(SessionError::Local("out of time to renew the sign-in".into()));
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
            signed_out_at: 0,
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
    use std::process::{Command, Stdio};
    let mut command = Command::new(std::env::current_exe().ok()?);
    command
        .arg(verb)
        .env_clear()
        .envs(&io.env)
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
            signed_out_at: 0,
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
            Session::load_for_upload_locked(&account)
                .unwrap()
                .noninteractive
        );
        secret.generation += 1;
        store.save(&lock, &state, &secret).unwrap();
        assert!(Session::load_for_upload_locked(&account).is_none());
        drop(lock);
        std::fs::remove_dir_all(account.home).unwrap();
    }
}
