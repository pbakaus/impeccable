//! `impeccable login | logout | whoami`: sign in to the Impeccable account
//! service with OAuth (loopback PKCE), and keep the credential lifecycle
//! (storage, lock, generation, logout tombstone). docs/RUNTIME-ENV.md (Account sign-in) has the
//! whole contract. Tokens are never printed or logged.

// Reuse the integration fake issuer in unit tests, including its Pro helpers.
#[cfg(test)]
extern crate self as impeccable_account;
#[cfg(test)]
#[path = "../tests/support/fake.rs"]
mod test_fake;

pub mod codex;
pub mod config;
pub mod critique_run;
pub mod critiques;
pub mod design_file;
mod design_read;
pub mod design_sync;
pub mod http;
pub mod journeys;
pub mod oauth;
pub mod plan_hint;
pub mod plans;
pub mod prototypes;
pub mod receipt;
pub mod repo;
pub mod pro;
pub mod session;
pub mod setup;
pub mod setup_status;
mod sign_in_offer;
pub use sign_in_offer::{offered_for as sign_in_offered_for, run_refresh as run_sign_in_offer_refresh, sign_in_offered, sign_in_offered_at_boot, sign_in_offered_cached, NEVER_OFFER_SIGN_IN};
mod next_step;
pub use next_step::{cli_prefix, command as cli_command, login_command, login_command_here, SIGNED_OUT};
mod stale_grant;
pub mod store;
pub mod switches;
pub mod taste;
pub mod uploads;
pub mod world;

use config::Account;
use impeccable_common::Io;
use session::{Entitlement, Session, SessionError};
use std::collections::HashMap;
use std::io::Write;
use std::time::Duration;
use store::{Secret, State, Store};

/// How long `login` waits for the browser to come back.
const DEFAULT_LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

/// The outcome of a completed sign-in.
pub struct LoggedIn {
    pub account: Account,
    /// The sign-in this made (`State::login`).
    pub login: u64,
    pub entitlement: Result<Entitlement, SessionError>,
}

/// Sign in. `open` is handed the authorization URL and returns whether a
/// browser was started; the caller prints the URL either way.
pub fn login(
    env: &HashMap<String, String>,
    open: &mut dyn FnMut(&str),
    timeout: Duration,
) -> Result<LoggedIn, String> {
    login_with_loop(env, open, timeout, false)
}

/// [`login`], optionally passing `loop=1` on the authorization URL so the
/// browser consent page asks whether connecting also signs in Loop on this Mac.
pub fn login_with_loop(
    env: &HashMap<String, String>,
    open: &mut dyn FnMut(&str),
    timeout: Duration,
    loop_opt_in: bool,
) -> Result<LoggedIn, String> {
    let account = Account::from_env(env)?;
    let chosen = store::chosen_backend_choice(env)?;
    let client = http::Client::new(&account);
    let store = Store::new(&account);
    // The generation this attempt started from. A logout while the browser
    // is open writes a newer tombstone, and this attempt then must not sign
    // the machine back in. (A token refresh also moves the generation, but
    // leaves the machine signed in; replacing that sign-in is fine.)
    let started = {
        let _lock = store.lock()?;
        store.recorded_state().map(|s| s.generation).unwrap_or(0)
    };
    let meta = oauth::metadata(&client, &account)?;
    let pending = oauth::start_with_loop(&account, &meta, &login_command(env), loop_opt_in)?;
    open(&pending.url);
    // The browser waits on `callback` until the sign-in is saved; dropped on any
    // early return, it tells the browser the sign-in didn't finish.
    let (code, callback) = pending
        .wait(&account.issuer, timeout)
        .map_err(|e| e.to_string())?;
    let tokens = oauth::exchange(&client, &account, &meta.token_endpoint, &pending, &code)
        .map_err(|e| match e {
            http::ApiError::Status { code: Some(c), .. } if c == "invalid_grant" => {
                "this sign-in expired or was already used".to_string()
            }
            // No answer, a refusal, or an answer it couldn't use: one plain line for all of them.
            _ => "Impeccable couldn't finish this sign-in".to_string(),
        })?;
    let (replaced, heir, login) = {
        let lock = store.lock()?;
        // As recorded: a keychain sign-in this build can't use is still signed in, so
        // its refresh meanwhile isn't mistaken for a logout.
        let previous = store.recorded_state();
        // A logout since this attempt started, even one a newer sign-in
        // has followed, ends this attempt: it must not replace that sign-in.
        let signed_out_since = previous.as_ref().is_some_and(|s| {
            s.signed_out_at > started || (s.generation != started && !s.signed_in)
        });
        if signed_out_since {
            drop(lock);
            if let Some(endpoint) = &meta.revocation_endpoint {
                let _ = oauth::revoke(&client, endpoint, &tokens.refresh_token, None);
            }
            return Err("you signed out while this sign-in was waiting".into());
        }
        let replaced = previous.as_ref().and_then(|s| {
            let endpoint = s.revocation_endpoint.clone()?;
            // On an unsigned macOS release, read an existing Keychain item
            // non-interactively so a user running `login` to recover from a
            // stuck Keychain prompt never hits it again.
            let secret = if s.backend == store::Backend::Keychain
                && (chosen.backend == store::Backend::File
                    || store::macos_unsigned_release()
                    || store::no_keychain_prompt_in(env))
            {
                store.try_secret_noninteractive(s).ok().flatten()?
            } else {
                store.secret(s)?
            };
            Some((endpoint, secret))
        });
        // The new sign-in's refresh token goes with the revoke only to the
        // service that issued it, so the old grant's questions move to it.
        let heir = replaced
            .as_ref()
            .filter(|(endpoint, _)| meta.revocation_endpoint.as_deref() == Some(endpoint.as_str()))
            .map(|_| tokens.refresh_token.clone());
        let generation = previous.as_ref().map(|s| s.generation).unwrap_or(0) + 1;
        // A new sign-in may be another person: their taste is never the last one's.
        store.clear_taste(&lock);
        let state = State {
            taste: tokens.taste,
            scopes: tokens.scopes.unwrap_or_default(),
            schema: 1,
            issuer: account.issuer.clone(),
            generation,
            signed_in: true,
            backend: chosen.backend,
            token_endpoint: meta.token_endpoint.clone(),
            revocation_endpoint: meta.revocation_endpoint.clone(),
            login: generation,
            subject: tokens.subject.clone(),
            signed_out_at: previous.as_ref().map(|s| s.signed_out_at).unwrap_or(0),
            file_until_signed: chosen.file_until_signed,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
        };
        let secret = Secret {
            generation,
            refresh_token: tokens.refresh_token,
            access_token: tokens.access_token,
            access_expires_at: session::now() + tokens.expires_in,
        };
        store.save(&lock, &state, &secret)?;
        setup::grant(&account, generation, tokens.setup);
        // Nothing Pro from an earlier sign-in carries over to this one. Upload
        // consent clears whenever the account subject changes or is unknown, so
        // an account switch never inherits prior consent while a same-person
        // re-login preserves local declines and pending refusals. Still under
        // the lifecycle lock.
        pro::reset_holding(&lock, &account);
        plan_hint::clear(&account);
        design_file::clear(&account);
        let prev_subject = previous
            .as_ref()
            .filter(|s| s.signed_in)
            .and_then(|s| s.subject.as_deref());
        uploads::clear_unless_same_subject(&account, prev_subject, state.subject.as_deref());
        (replaced, heir, generation)
    };
    callback.signed_in();
    // The grant this sign-in replaced is ended at the service too, and hands
    // its questions to this one (REN-2610): an answer still reaches the agent.
    if let Some((endpoint, old)) = replaced {
        let _ = oauth::revoke(&client, &endpoint, &old.refresh_token, heir.as_deref());
    }
    let entitlement = Session::load(&account).and_then(|mut s| session::entitlement(&mut s));
    Ok(LoggedIn {
        account,
        login,
        entitlement,
    })
}

/// How best-effort server grant revocation ended during [`logout_outcome`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevokeOutcome {
    /// Grant was revoked at the server.
    Revoked,
    /// Server metadata carried no revocation endpoint.
    NoEndpoint,
    /// Couldn't read the Keychain secret without prompting, so revocation was not attempted.
    SkippedKeychainLocked,
    /// Stored secret was missing locally, so revocation could not run.
    SkippedNoSecret,
    /// Revocation HTTP request failed (e.g. offline or server error).
    Failed,
}

/// Outcome of signing out locally and attempting best-effort server revocation.
#[derive(Debug, Clone)]
pub struct LogoutOutcome {
    pub account: Account,
    pub revoke: RevokeOutcome,
    /// True when a Keychain-backed sign-in's Keychain entry could not be
    /// removed non-interactively and may still sit in Keychain.
    pub keychain_delete_skipped: bool,
}

/// Sign out: tombstone and delete locally under the lock, then revoke the
/// grant at the service (best effort). Returns whether anyone was signed in.
pub fn logout(env: &HashMap<String, String>) -> Result<Option<Account>, String> {
    logout_outcome(env).map(|o| o.map(|x| x.account))
}

/// Like [`logout`], also reporting server revocation and non-interactive
/// Keychain cleanup outcomes.
pub fn logout_outcome(env: &HashMap<String, String>) -> Result<Option<LogoutOutcome>, String> {
    let account = Account::from_env(env)?;
    let store = Store::new(&account);
    let no_prompt = store::no_keychain_prompt_in(env);
    logout_with(
        &account,
        &store,
        None,
        no_prompt || store::macos_unsigned_release(),
        |lock, state| {
            if no_prompt {
                store.sign_out_noninteractive_report(lock, state, store::Backend::File)
            } else {
                store.sign_out_report(lock, state, store::Backend::File)
            }
        },
        |endpoint, refresh_token| {
            oauth::revoke(&http::Client::new(&account), endpoint, refresh_token, None)
                .map_err(|e| e.to_string())
        },
    )
}

fn logout_with(
    account: &Account,
    store: &Store,
    state_override: Option<Option<store::State>>,
    noninteractive_keychain_only: bool,
    sign_out: impl FnOnce(&store::Lock, Option<&store::State>) -> Result<store::SignOutCleanup, String>,
    do_revoke: impl FnOnce(&str, &str) -> Result<(), String>,
) -> Result<Option<LogoutOutcome>, String> {
    let (was, revoke_req, initial_revoke, sign_out_res) = {
        let lock = store.lock()?;
        let state = match state_override {
            Some(s) => s,
            None => store.state(),
        };
        let was = state.as_ref().is_some_and(|s| s.signed_in);
        let noninteractive_keychain = state
            .as_ref()
            .is_some_and(|s| s.signed_in && s.backend == store::Backend::Keychain && noninteractive_keychain_only);
        let secret = state.as_ref().and_then(|s| {
            if noninteractive_keychain {
                store
                    .try_secret_noninteractive(s)
                    .ok()
                    .flatten()
                    .or_else(|| store.file_secret_fallback(s))
            } else {
                store.secret(s)
            }
        });
        let (revoke_req, initial_revoke) = match state.as_ref().and_then(|s| s.revocation_endpoint.clone()) {
            None => (None, RevokeOutcome::NoEndpoint),
            Some(endpoint) => match secret.map(|s| s.refresh_token) {
                Some(rt) => (Some((endpoint, rt)), RevokeOutcome::Revoked),
                None if noninteractive_keychain => (None, RevokeOutcome::SkippedKeychainLocked),
                None => (None, RevokeOutcome::SkippedNoSecret),
            },
        };
        // Always a tombstone, even with nothing stored: a sign-in still
        // waiting in the browser sees the generation move and stops. Even if
        // local secret deletion fails (e.g. a missing keychain), finish
        // clearing local Pro/upload state and revoking the grant at the
        // service before returning the error so a retry cannot lose the token.
        let sign_out_res = sign_out(&lock, state.as_ref());
        // The next sign-in, perhaps someone else's, chooses what's sent again (REN-2530).
        uploads::clear(account);
        pro::reset_holding(&lock, account);
        (was, revoke_req, initial_revoke, sign_out_res)
    };
    let revoke = match revoke_req {
        Some((endpoint, refresh_token)) => match do_revoke(&endpoint, &refresh_token) {
            Ok(()) => RevokeOutcome::Revoked,
            Err(_) => RevokeOutcome::Failed,
        },
        None => initial_revoke,
    };
    let cleanup = sign_out_res?;
    Ok(was.then_some(LogoutOutcome {
        account: account.clone(),
        revoke,
        keychain_delete_skipped: cleanup.keychain_delete_skipped,
    }))
}

fn format_logout_stderr(outcome: &LogoutOutcome) -> String {
    let mut out = format!("Signed out of {}.\n", outcome.account.display_name());
    let note = match (outcome.revoke, outcome.keychain_delete_skipped) {
        (RevokeOutcome::SkippedKeychainLocked, true) => Some(
            "Note: couldn't read or remove the Keychain copy without a Keychain prompt, so this device's grant wasn't revoked at the server. Revoke it in your Impeccable account Settings if needed.\n",
        ),
        (RevokeOutcome::SkippedKeychainLocked, false) => Some(
            "Note: couldn't read the Keychain copy without a Keychain prompt, so this device's grant wasn't revoked at the server. Revoke it in your Impeccable account Settings if needed.\n",
        ),
        (RevokeOutcome::Failed, true) => Some(
            "Note: couldn't reach the server to revoke this device's grant, and couldn't remove the Keychain copy without a Keychain prompt. Revoke this device in your Impeccable account Settings if needed.\n",
        ),
        (RevokeOutcome::Failed, false) => Some(
            "Note: couldn't reach the server to revoke this device's grant. Revoke this device in your Impeccable account Settings if needed.\n",
        ),
        (RevokeOutcome::SkippedNoSecret, true) => Some(
            "Note: couldn't read the stored token to revoke this device's grant, and couldn't remove the Keychain copy without a Keychain prompt. Revoke this device in your Impeccable account Settings if needed.\n",
        ),
        (RevokeOutcome::SkippedNoSecret, false) => Some(
            "Note: couldn't read the stored token to revoke this device's grant at the server. Revoke this device in your Impeccable account Settings if needed.\n",
        ),
        (RevokeOutcome::Revoked | RevokeOutcome::NoEndpoint, true) => Some(
            "Note: couldn't remove the Keychain copy without a Keychain prompt, though this device is signed out locally.\n",
        ),
        (RevokeOutcome::Revoked | RevokeOutcome::NoEndpoint, false) => None,
    };
    if let Some(note) = note {
        out.push_str(note);
    }
    out
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn unknown_args(args: &[String], allowed: &[&str], io: &mut Io, verb: &str) -> bool {
    if let Some(bad) = args.iter().find(|a| !allowed.contains(&a.as_str())) {
        io.err(&format!("Unknown option for {verb}: {bad}\n"));
        return true;
    }
    false
}

/// `impeccable login [--no-browser]`. With `--no-browser` (or
/// `IMPECCABLE_NO_BROWSER=1`) the authorization URL is the only line on
/// stdout, so a script can open it itself.
/// How a sign-in attempt ended, for callers that act on it (`install`'s sign-in offer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginOutcome {
    /// A usable sign-in was already here; no browser was opened.
    Already,
    /// A fresh sign-in, to this account.
    SignedIn(Account),
    /// Declined, timed out, or the service refused it; the reason is on stderr.
    Failed,
}

pub fn run_login(args: &[String], io: &mut Io) -> i32 {
    if has_flag(args, "--help") || has_flag(args, "-h") {
        io.out(LOGIN_USAGE);
        return 0;
    }
    if unknown_args(args, &["--no-browser", "--force", "--auth-only"], io, "login") {
        return 1;
    }
    let skip = if has_flag(args, "--force") { Skip::Never } else { Skip::UnlessStale };
    let auth_only = has_flag(args, "--auth-only");
    plain_for_the_run(args, io);
    match sign_in_with_options(io, has_flag(args, "--no-browser"), skip, false, auth_only) {
        LoginOutcome::Failed => 1,
        LoginOutcome::Already => 0,
        // The setup lines come from the caller, after its follow-ups (MCP, first scan, Loop), so they
        // count what those just connected and never name a step the next line performs.
        LoginOutcome::SignedIn(_) => 0,
    }
}

/// `--no-browser` keeps the rest of the run (setup, the first scan, Loop, the summary) plain too:
/// impeccable_common::steps reads IMPECCABLE_NO_BROWSER.
fn plain_for_the_run(args: &[String], io: &mut Io) {
    if has_flag(args, "--no-browser") {
        io.env.insert("IMPECCABLE_NO_BROWSER".to_string(), "1".to_string());
    }
}

/// The sign-in `install` offers at its end. Only a fresh sign-in reaches here (the
/// offer is made only when none is stored), and it prints what `login` prints.
pub fn login_after_install(io: &mut Io) -> LoginOutcome {
    sign_in_with_loop(io, false, Skip::AnyUsable, false)
}

/// The sign-in `loop connect` runs when the CLI is not signed in yet and Loop
/// is running: adds `loop=1` to the authorization URL so the browser consent
/// page asks the person to opt in to signing in Loop on this Mac too.
pub fn login_for_loop(io: &mut Io) -> LoginOutcome {
    sign_in_with_loop(io, false, Skip::AnyUsable, true)
}

/// Whether a sign-in is stored here, read offline and silently: `install` asks this
/// before it offers one. Uses `load_quietly` so a locked or denied Keychain item
/// never triggers an interactive prompt during install or login pre-checks.
pub fn has_sign_in(io: &Io) -> bool {
    Account::from_env(&io.env).ok().is_some_and(|account| Session::load_quietly(&account).is_ok())
}

/// Whether a sign-in is recorded, from the stored state alone: the credential isn't
/// read, so an unattended run never meets a Keychain prompt.
pub fn sign_in_recorded(io: &Io) -> bool {
    Account::from_env(&io.env).ok().is_some_and(|account| {
        store::Store::new(&account).try_state().ok().flatten().is_some_and(|s| s.signed_in)
    })
}

/// Whether the account service's current OAuth metadata advertises `scope` as a scope
/// `impeccable login` will request (bounded by `within`). Returns `Some(true)` when offered,
/// `Some(false)` when metadata was read and omits `scope`, or `None` when metadata could not
/// be read (network error or timeout).
pub fn scope_offered(account: &config::Account, scope: &str, within: std::time::Duration) -> Option<bool> {
    stale_grant::offers_checked(account, scope, within)
}

/// Whether a sign-in to another account service is recorded in this Impeccable home: production
/// while staging signs out, say. Their agents' lines are the same, so a sign-out leaves them while
/// the other sign-in stands. Files only.
pub fn other_sign_in_recorded(io: &Io) -> bool {
    let Ok(account) = Account::from_env(&io.env) else { return false };
    let own = account.dir();
    let Ok(entries) = std::fs::read_dir(account.home.join("account")) else { return false };
    entries.flatten().map(|e| e.path()).filter(|dir| *dir != own).any(|dir| {
        let Ok(Some(bytes)) = store::read_private(&dir.join("state.json")) else { return false };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return false };
        // The state names its service; it counts only where it sits in that service's own folder.
        v["signed_in"] == true
            && v["issuer"].as_str().is_some_and(|issuer| Account { issuer: issuer.to_string(), home: account.home.clone() }.dir() == dir)
    })
}

/// Whether an active sign-in is recorded on this machine and lacks `taste:read`
/// (pure local state read: no network, no Keychain prompt). Returns `false` when
/// signed out or when the current sign-in already holds `taste:read`.
pub fn sign_in_lacks_taste_read(io: &Io) -> bool {
    Account::from_env(&io.env).ok().is_some_and(|account| {
        store::Store::new(&account)
            .try_state()
            .ok()
            .flatten()
            .filter(|s| s.signed_in)
            .is_some_and(|s| {
                !s.taste && !s.scopes.iter().any(|sc| sc == oauth::TASTE_READ_SCOPE)
            })
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Skip {
    Never,
    UnlessStale,
    AnyUsable,
}

fn sign_in_with_loop(io: &mut Io, no_browser: bool, skip: Skip, loop_opt_in: bool) -> LoginOutcome {
    sign_in_with_options(io, no_browser, skip, loop_opt_in, false)
}

fn sign_in_with_options(
    io: &mut Io,
    no_browser: bool,
    skip: Skip,
    loop_opt_in: bool,
    auth_only: bool,
) -> LoginOutcome {
    if skip != Skip::Never && already_signed_in(io, skip == Skip::UnlessStale) {
        return LoginOutcome::Already;
    }
    let no_browser = no_browser || io.env_truthy("IMPECCABLE_NO_BROWSER");
    let timeout = io
        .env("IMPECCABLE_LOGIN_TIMEOUT")
        .and_then(|s| s.parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_LOGIN_TIMEOUT);
    let env = io.env.clone();
    // A person at a terminal gets install's steps (impeccable_common::steps); anything else the plain lines below.
    let steps = if no_browser { None } else { impeccable_common::steps::Steps::new(io) };
    let mut waiting: Option<impeccable_common::steps::Progress> = None;
    // The link has to reach the terminal before the wait starts.
    let mut open = |url: &str| {
        if let Some(steps) = &steps {
            // Install opened with its own header; a sign-in on its own opens with one.
            if skip != Skip::AnyUsable {
                steps.header(io, "sign in");
            }
            let label = if open_browser(url) { "Opening your browser. If it doesn't open, use this link:" } else { "Open this link to sign in:" };
            steps.link(io, label, url);
            waiting = Some(steps.progress(io, "Waiting for you in the browser"));
            return;
        }
        if no_browser {
            io.out(&format!("{url}\n"));
            // Flush immediately so callers reading stdout over a pipe receive the
            // authorization URL before `pending.wait()` blocks on the loopback callback.
            let _ = io.stdout.flush();
        } else if open_browser(url) {
            io.err(&format!(
                // The link alone on its line, so a terminal that wraps it never splits it inside a sentence.
                "Opening your browser to sign in. If it doesn't open, visit this link:\n\n{url}\n\n"
            ));
        } else {
            io.err(&format!("Open this link to sign in:\n\n{url}\n\n"));
        }
        let _ = io.stdout.flush();
        let _ = io.stderr.flush();
    };
    let result = login_with_loop(&env, &mut open, timeout, loop_opt_in);
    if let Some(steps) = &steps {
        // The waiting line turns into the outcome in place.
        let finish = |io: &mut Io, waiting: Option<impeccable_common::steps::Progress>, title: &str, ok: bool| match (waiting, ok) {
            (Some(p), true) => p.done(steps, io, title, &[]),
            (Some(p), false) => p.failed(steps, io, title, &[]),
            (None, true) => steps.done(io, title, &[]),
            (None, false) => steps.failed(io, title, &[]),
        };
        return match result {
            Ok(done) => {
                if auth_only {
                    finish(io, waiting.take(), &format!("Signed in to {}", done.account.display_name()), true);
                } else {
                    // The plan's lines under the step, as the plain path prints them.
                    let ((), plan) = steps.held(io, |io| report_after_sign_in(io, &done, &env));
                    finish(io, waiting.take(), &format!("Signed in to {}", done.account.display_name()), true);
                    steps.details(io, &plan);
                }
                LoginOutcome::SignedIn(done.account)
            }
            Err(e) => {
                finish(io, waiting.take(), &sign_in_failed(&env, &e), false);
                LoginOutcome::Failed
            }
        };
    }
    match result {
        Ok(done) => {
            io.err(&format!("Signed in to {}.\n", done.account.display_name()));
            if !auth_only {
                report_after_sign_in(io, &done, &env);
            }
            LoginOutcome::SignedIn(done.account)
        }
        Err(e) => {
            io.err(&format!("{}\n", sign_in_failed(&env, &e)));
            LoginOutcome::Failed
        }
    }
}

/// A failed sign-in, ending with the command that tries again.
pub(crate) fn sign_in_failed(env: &HashMap<String, String>, e: &str) -> String {
    if Account::from_env(env).is_ok() && codex::blocks(env) {
        return codex::BLOCKED.into();
    }
    format!("Sign-in failed: {}. {}", e.trim_end_matches('.'), next_step::run_login(env))
}

/// What a fresh sign-in's plan includes, said after it: Pro rules refreshed, or the plan.
fn report_after_sign_in(io: &mut Io, done: &LoggedIn, env: &std::collections::HashMap<String, String>) {
    {
        {
            match &done.entitlement {
                Ok(Entitlement { pro: true, .. }) => {
                    let outcome = pro::refresh(&done.account, &pro::verify::pinned_keys(&env));
                    pro::report_after_sign_in(io, &outcome);
                }
                Ok(_) => {
                    pro::settle(&done.account, done.login, false);
                    report_entitlement(io, &done.entitlement);
                }
                Err(_) => report_entitlement(io, &done.entitlement),
            }
        }
    }
}

/// `login` on a machine already signed in to this account: say so and stop, with no
/// browser. False when there is no usable sign-in (none, expired, ended by the
/// service, unreadable), so the browser sign-in goes ahead.
fn already_signed_in(io: &mut Io, unless_stale: bool) -> bool {
    already_signed_in_inner(io, unless_stale).is_some()
}

fn already_signed_in_inner(io: &mut Io, unless_stale: bool) -> Option<()> {
    let account = Account::from_env(&io.env).ok()?;
    // If the person explicitly asked for a credential store (`IMPECCABLE_CREDENTIAL_STORE=file`
    // or `keychain`), never say "Already signed in" and keep a sign-in stored in the other
    // backend (or a temporary `file_until_signed` copy when explicit `=file` was asked for):
    // let `login` proceed and store the fresh sign-in in the requested backend.
    let explicit_store = io
        .env
        .get("IMPECCABLE_CREDENTIAL_STORE")
        .and_then(|v| store::parse_credential_store_override(v));
    if let Some(wanted) = explicit_store {
        let recorded = store::Store::new(&account).try_recorded_state().ok()??;
        if !recorded.signed_in
            || recorded.backend != wanted
            || (wanted == store::Backend::File && recorded.file_until_signed)
        {
            return None;
        }
    }
    // Non-interactive read: if an existing Keychain entry would prompt (for example
    // after a person declined the migration prompt and ran `npx impeccable login`
    // as advised), skip straight to the fresh browser sign-in instead of repeating
    // the Keychain dialog.
    let mut session = Session::load_quietly(&account).ok()?;
    // A sign-in missing a scope the service now offers is the one the "needs a fresh
    // sign-in" notices send here: that one signs in again.
    if unless_stale && stale_grant::fresh_sign_in_adds(&account, &session.state) {
        return None;
    }
    let login = session.state.login;
    let name = account.display_name();
    let force_cmd = next_step::command(&io.env, "login --force");
    match session::entitlement(&mut session) {
        Ok(e) => {
            pro::settle(&account, login, e.pro);
            io.err(&format!("Already signed in to {name}. To sign in again: {force_cmd}\n"));
            report_entitlement(io, &Ok(e));
            Some(())
        }
        // Offline or the service is down: the sign-in stored here still stands.
        Err(SessionError::Api(e)) => {
            io.err(&format!("Already signed in to {name}. Couldn't reach it to check the sign-in: {e}.\n"));
            Some(())
        }
        Err(_) => None,
    }
}

fn report_entitlement(io: &mut Io, e: &Result<Entitlement, SessionError>) {
    match e {
        Ok(Entitlement { pro: true, .. }) => io.err("Pro rules: included.\n"),
        // Pro is on sale (10 Dec 2026): an account without it hears where its trial starts.
        Ok(_) => io.err(&not_pro_line(&io.env)),
        Err(e) => io.err(&format!("Couldn't check Pro access: {e}.\n")),
    }
}

/// What `login` and `whoami` tell an account without Pro: the trial, on the Plan page of
/// the service signed in to (production's for a test or local service).
fn not_pro_line(env: &HashMap<String, String>) -> String {
    let home = Account::from_env(env).ok().and_then(|a| a.home_url()).unwrap_or("https://app.impeccable.style/app");
    format!("This account doesn't include Pro. Start your 14-day trial at {home}/-/account?tab=plan\n")
}

/// `Plan: Pro. Everything in Free, plus:` and one line per item, with
/// announced items marked `(soon)` as the catalog's own markdown does.
fn plan_lines(p: &plans::Plan) -> String {
    format!("Plan: {}. {}", p.name, plan_items(p))
}

/// `Everything in Free, plus:` (or `Includes:`) and one line per item.
fn plan_items(p: &plans::Plan) -> String {
    let mut out = match &p.builds {
        Some(b) => format!("Everything in {b}, plus:\n"),
        None => "Includes:\n".to_string(),
    };
    for item in &p.adds {
        let soon = if item.soon { " (soon)" } else { "" };
        out.push_str(&format!("  - {}{soon}\n", item.text));
    }
    out
}

pub fn run_logout(args: &[String], io: &mut Io) -> i32 {
    if unknown_args(args, &[], io, "logout") {
        return 1;
    }
    match logout_outcome(&io.env.clone()) {
        Ok(Some(outcome)) => {
            io.err(&format_logout_stderr(&outcome));
            0
        }
        Ok(None) => {
            io.err("Not signed in.\n");
            0
        }
        Err(_) if codex::folder_denied(&io.env) => {
            io.err(&format!("{}\n", codex::BLOCKED));
            1
        }
        Err(e) => {
            io.err(&format!("Sign-out failed: {e}.\n"));
            1
        }
    }
}

/// `impeccable whoami [--json]`: whether this machine is signed in, to which
/// service, and whether that account includes Pro rules. Exit 1 when not
/// signed in or the service cannot be asked.
pub fn run_whoami(args: &[String], io: &mut Io) -> i32 {
    if unknown_args(args, &["--json"], io, "whoami") {
        return 1;
    }
    let json = has_flag(args, "--json");
    let account = match Account::from_env(&io.env) {
        Ok(a) => a,
        Err(e) => {
            io.err(&format!("{e}.\n"));
            return 1;
        }
    };
    let mut login = None;
    let load = if json {
        match Session::load_quietly_or_needed(&account) {
            Ok(Ok(session)) => Ok(session),
            Ok(Err(reason)) => {
                let v = serde_json::json!({
                    "account_url": account.issuer,
                    "signed_in": false,
                    "sign_in_needed": reason.as_str(),
                    "error": if codex::folder_denied(&io.env) {
                        codex::BLOCKED.to_string()
                    } else {
                        format!(
                            "Sign-in stored in macOS Keychain needs re-authentication. {}",
                            next_step::run_login(&io.env)
                        )
                    },
                });
                io.out(&format!("{v}\n"));
                return next_step::SIGNED_OUT;
            }
            Err(e) => Err(e),
        }
    } else {
        Session::load(&account)
    };
    // The setup read `status` draws from, in the same session: whoami names the person and
    // the plan from it, so the two commands agree. A service without it keeps the old lines.
    let mut setup = None;
    let result = load.and_then(|mut s| {
        login = Some(s.state.login);
        let e = session::entitlement(&mut s)?;
        setup = setup_status::read_in(&mut s, io);
        Ok(e)
    });
    // An explicit answer applies at once, to the sign-in it was about: "not
    // entitled" ends the offline grace, "entitled" lifts an earlier "no".
    if let (Ok(e), Some(login)) = (&result, login) {
        pro::settle(&account, login, e.pro);
    }
    // What the plan includes, from the public catalog; optional.
    let tier = setup.as_ref().map(|v| v["plan"]["tier"].as_str().filter(|t| *t != "free" && plans::known(t)));
    let plan = result.as_ref().ok().and_then(|e| {
        // No plan named and no Pro: there is no free account to describe (REN-3034).
        let id = match tier {
            Some(tier) => tier?,
            None => e.plan.as_deref().or(e.pro.then_some("pro"))?,
        };
        plans::fetch(&account, id)
    });
    if json {
        let mut v = serde_json::json!({ "account_url": account.issuer, "signed_in": false });
        match &result {
            Ok(e) => {
                v["signed_in"] = true.into();
                v["pro"] = e.pro.into();
                v["reason"] = e.reason.clone().into();
                if let Some(p) = &plan {
                    v["plan"] = serde_json::json!({
                        "id": p.id,
                        "name": p.name,
                        "builds": p.builds,
                        "adds": p.adds.iter()
                            .map(|i| serde_json::json!({ "text": i.text, "soon": i.soon }))
                            .collect::<Vec<_>>(),
                    });
                }
            }
            Err(SessionError::NotSignedIn | SessionError::Expired) => {}
            Err(SessionError::KeychainMigrationRefused(e)) => {
                v["sign_in_needed"] = session::SignInNeeded::KeychainRefused.as_str().into();
                v["error"] = e.clone().into();
            }
            Err(e) => {
                v["signed_in"] = true.into();
                v["error"] = if codex::blocked(&io.env, e) { codex::BLOCKED.into() } else { e.to_string().into() };
            }
        }
        io.out(&format!("{v}\n"));
        return match &result {
            Ok(_) => 0,
            Err(SessionError::NotSignedIn | SessionError::Expired | SessionError::KeychainMigrationRefused(_)) => {
                next_step::SIGNED_OUT
            }
            Err(_) => 1,
        };
    }
    match result {
        Ok(e) => {
            io.out(&setup_status::signed_in_line(&account, setup.as_ref()));
            // `status`'s own plan line, then what the plan includes. The trial line only when
            // no plan is named, so a paid plan whose Pro answer says no never reads as both.
            match (setup.as_ref().and_then(setup_status::plan_line), &plan) {
                (Some(line), Some(p)) => io.out(&format!("{line}{}", plan_items(p))),
                (Some(line), None) => io.out(&line),
                (None, Some(p)) => io.out(&plan_lines(p)),
                (None, None) if e.pro => io.out("Pro rules: included.\n"),
                (None, None) => io.out(&not_pro_line(&io.env)),
            }
            0
        }
        Err(SessionError::NotSignedIn) if Store::new(&account).keychain_unread() => {
            io.err(&format!("Not signed in. {}\n", store::KEYCHAIN_UNREAD));
            next_step::SIGNED_OUT
        }
        Err(SessionError::NotSignedIn) => {
            io.err(&format!("Not signed in. {}\n", next_step::run_login(&io.env)));
            next_step::SIGNED_OUT
        }
        Err(SessionError::Expired) => {
            io.err(&format!("Your sign-in expired. {}\n", next_step::run_login(&io.env)));
            next_step::SIGNED_OUT
        }
        Err(SessionError::KeychainMigrationRefused(msg)) => {
            io.err(&format!("{msg}\n"));
            next_step::SIGNED_OUT
        }
        Err(e) if codex::blocked(&io.env, &e) => {
            io.err(&format!("{}\n", codex::BLOCKED));
            1
        }
        Err(e) => {
            io.err(&format!(
                "Signed in to {}, but couldn't reach it: {e}.\n",
                account.display_name()
            ));
            1
        }
    }
}

const LOGIN_USAGE: &str = "Usage: impeccable login [--no-browser] [--force] [--auth-only]
       impeccable login [--agent-files yes|no] [--setup-report yes|no]

Set up Impeccable: installs the skills for your coding tools first if they aren't
there yet (as `impeccable install -y` does), then signs in to your Impeccable
account in the browser. Already signed in, it says so and opens nothing.

Options:
  --no-browser   Print the sign-in link on stdout instead of opening a browser
  --force        Sign in again even when already signed in
  --auth-only    Sign in only; skip skill install, MCP setup, and post-login follow-ups

Recording the person's answers (an agent that helped them sign in asks them, then runs this):
  --agent-files yes|no    Whether Impeccable adds its session lines to your agents' user settings
  --setup-report yes|no   Whether this machine reports its Impeccable setup to your account once a day
";

/// Start the system browser on `url`. Never through a shell: the URL is an
/// argument, so `&` and quotes in it are inert.
#[doc(hidden)]
pub fn open_browser(url: &str) -> bool {
    let mut cmd = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        std::process::Command::new("xdg-open")
    };
    cmd.arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // Started, not waited on: an opener that hangs must not hold the
    // sign-in before its own deadline starts.
    cmd.spawn().is_ok()
}

#[cfg(test)]
mod plain_run_tests {
    use super::*;

    // Catches `login --no-browser` going on to draw setup, the first scan, Loop and the summary as steps, where the
    // CLI contract pins the plain lines (#1536 review).
    #[test]
    fn no_browser_keeps_the_whole_run_plain() {
        for (args, plain) in [(vec!["--no-browser"], true), (vec!["--force"], false), (vec![], false)] {
            let (mut io, _) = Io::captured("", std::env::temp_dir(), Default::default());
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            plain_for_the_run(&args, &mut io);
            assert_eq!(impeccable_common::steps::plain_for(&io), plain, "{args:?}");
        }
    }

    #[test]
    fn logout_still_revokes_and_clears_when_local_delete_fails() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::{Arc, Mutex};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let seen = Arc::new(Mutex::new(String::new()));
        let seen_srv = seen.clone();
        let server = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            let mut stream = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        if std::time::Instant::now() >= deadline {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => return,
                }
            };
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut req = Vec::new();
            let mut chunk = [0u8; 1024];
            let mut expected_total: Option<usize> = None;
            while std::time::Instant::now() < deadline {
                match stream.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        req.extend_from_slice(&chunk[..n]);
                        if expected_total.is_none() {
                            if let Some(pos) = req.windows(4).position(|w| w == b"\r\n\r\n") {
                                let headers = String::from_utf8_lossy(&req[..pos]);
                                let cl = headers
                                    .lines()
                                    .find_map(|l| {
                                        let (k, v) = l.split_once(':')?;
                                        k.eq_ignore_ascii_case("content-length")
                                            .then(|| v.trim().parse::<usize>().ok())
                                            .flatten()
                                    })
                                    .unwrap_or(0);
                                expected_total = Some(pos + 4 + cl);
                            }
                        }
                        if expected_total.is_some_and(|need| req.len() >= need) {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            *seen_srv.lock().unwrap() = String::from_utf8_lossy(&req).into_owned();
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        });

        let home = std::env::temp_dir().join(format!("logout-revoke-fail-{}", oauth::random_b64(12)));
        let issuer = format!("http://{addr}");
        let account = Account {
            home: home.clone(),
            issuer: issuer.clone(),
        };
        let store = Store::new(&account);
        let state = store::State {
            taste: false,
            scopes: Vec::new(),
            schema: 1,
            issuer: issuer.clone(),
            generation: 1,
            signed_in: true,
            backend: store::Backend::File,
            token_endpoint: format!("{issuer}/oauth/token"),
            revocation_endpoint: Some(format!("{issuer}/oauth/revoke")),
            login: 1,
            subject: None,
            signed_out_at: 0,
            file_until_signed: false,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
        };
        let secret = store::Secret {
            generation: 1,
            refresh_token: "rt_must_be_revoked_even_on_delete_err".into(),
            access_token: "at_1".into(),
            access_expires_at: session::now() + 600,
        };
        {
            let lock = store.lock().unwrap();
            store.save(&lock, &state, &secret).unwrap();
        }
        // Seed an uploads preference file so we can verify logout clears it even on error.
        let uploads_file = store.dir().join("uploads.json");
        std::fs::write(&uploads_file, b"{}").unwrap();

        let res = logout_with(
            &account,
            &store,
            None,
            false,
            |lock, prev| {
                store.sign_out(lock, prev, store::Backend::File)?;
                Err("simulated keychain delete failure".into())
            },
            |endpoint, refresh_token| {
                oauth::revoke(&http::Client::new(&account), endpoint, refresh_token, None)
                    .map_err(|e| e.to_string())
            },
        );
        server.join().unwrap();
        let body = seen.lock().unwrap().clone();
        let uploads_gone = !uploads_file.exists();
        let _ = std::fs::remove_dir_all(&home);

        assert_eq!(res.unwrap_err(), "simulated keychain delete failure");
        assert!(uploads_gone, "logout must still clear uploads preference on local delete error");
        assert!(
            body.contains("/oauth/revoke") && body.contains("rt_must_be_revoked_even_on_delete_err"),
            "logout must still revoke the refresh token at the service: {body}"
        );
    }

    #[test]
    fn explicit_credential_store_override_does_not_short_circuit_already_signed_in() {
        let fake = crate::test_fake::Fake::start();
        let mut env = fake.env("store-override-relogin");
        let account = Account::from_env(&env).unwrap();
        let store = Store::new(&account);
        let secret = store::Secret {
            generation: 1,
            refresh_token: "rt_1".into(),
            access_token: "at_1".into(),
            access_expires_at: session::now() + 3600,
        };
        let state = store::State {
            taste: false,
            scopes: vec!["account:read".into(), "rules:read".into()],
            schema: 1,
            issuer: account.issuer.clone(),
            generation: 1,
            signed_in: true,
            backend: store::Backend::Keychain,
            token_endpoint: format!("{}/oauth/token", account.issuer),
            revocation_endpoint: None,
            login: 1,
            subject: None,
            signed_out_at: 0,
            file_until_signed: false,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
        };
        store.write_state(&state).unwrap();

        // 1. Existing Keychain sign-in + IMPECCABLE_CREDENTIAL_STORE=file -> must NOT say "Already signed in".
        env.insert("IMPECCABLE_CREDENTIAL_STORE".into(), "file".into());
        let (mut io, cap) = Io::captured("", account.home.clone(), env.clone());
        assert!(!already_signed_in(&mut io, false));
        assert!(cap.stderr.borrow().is_empty());

        // 2. Temporary file_until_signed=true + explicit IMPECCABLE_CREDENTIAL_STORE=file -> also re-signs in.
        let temp_file_state = store::State {
            backend: store::Backend::File,
            file_until_signed: true,
            ..state.clone()
        };
        {
            let lock = store.lock().unwrap();
            store.save(&lock, &temp_file_state, &secret).unwrap();
        }
        let (mut io2, cap2) = Io::captured("", account.home.clone(), env.clone());
        assert!(!already_signed_in(&mut io2, false));
        assert!(cap2.stderr.borrow().is_empty());

        // 3. Explicit File sign-in + IMPECCABLE_CREDENTIAL_STORE=keychain -> must NOT say "Already signed in".
        let file_state = store::State {
            backend: store::Backend::File,
            file_until_signed: false,
            ..state
        };
        {
            let lock = store.lock().unwrap();
            store.save(&lock, &file_state, &secret).unwrap();
        }
        let mut kc_env = env.clone();
        kc_env.insert("IMPECCABLE_CREDENTIAL_STORE".into(), "keychain".into());
        let (mut io3, cap3) = Io::captured("", account.home.clone(), kc_env);
        assert!(!already_signed_in(&mut io3, false));
        assert!(cap3.stderr.borrow().is_empty());

        // 4. Explicit File sign-in + IMPECCABLE_CREDENTIAL_STORE=file -> matches, says Already signed in with runnable command.
        crate::login(&env, &mut |u| crate::test_fake::browser(u), Duration::from_secs(10)).unwrap();
        let (mut io4, cap4) = Io::captured("", account.home.clone(), env);
        assert!(already_signed_in(&mut io4, false));
        let err = String::from_utf8(cap4.stderr.borrow().clone()).unwrap();
        assert!(err.contains("Already signed in"), "{err}");
        assert!(err.contains("npx impeccable@latest login --force"), "{err}");
        let _ = std::fs::remove_dir_all(&account.home);
    }

    #[test]
    fn noninteractive_keychain_logout_warns_when_revoke_skipped_and_uses_file_copy_when_present() {
        let home = std::env::temp_dir().join(format!("logout-kc-note-{}", oauth::random_b64(12)));
        let issuer = "http://127.0.0.1:1".to_string();
        let account = Account {
            home: home.clone(),
            issuer: issuer.clone(),
        };
        let store = Store::new(&account);
        let state = store::State {
            taste: false,
            scopes: Vec::new(),
            schema: 1,
            issuer: issuer.clone(),
            generation: 1,
            signed_in: true,
            backend: store::Backend::Keychain,
            token_endpoint: format!("{issuer}/oauth/token"),
            revocation_endpoint: Some(format!("{issuer}/oauth/revoke")),
            login: 1,
            subject: None,
            signed_out_at: 0,
            file_until_signed: false,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
        };
        store.write_state(&state).unwrap();

        // 1. Keychain-backed sign-in with non-interactive guard and no file copy:
        // signs out locally and reports SkippedKeychainLocked + keychain_delete_skipped.
        let outcome = logout_with(
            &account,
            &store,
            Some(Some(state.clone())),
            true,
            |lock, prev| {
                store.sign_out_noninteractive_report(lock, prev, store::Backend::File)?;
                Ok(store::SignOutCleanup {
                    keychain_delete_skipped: true,
                })
            },
            |_, _| panic!("revoke must not run when no secret was read"),
        )
        .unwrap()
        .unwrap();
        assert_eq!(outcome.revoke, RevokeOutcome::SkippedKeychainLocked);
        assert!(outcome.keychain_delete_skipped);
        let err = format_logout_stderr(&outcome);
        assert!(err.contains("Signed out of"), "{err}");
        assert!(
            err.contains("couldn't read or remove the Keychain copy"),
            "expected explicit stderr note when Keychain read and delete are skipped: {err}"
        );
        assert!(!store.recorded_state().unwrap().signed_in);

        // 2. Same Keychain state with a matching-generation private file copy:
        // logout uses the file copy for revocation; if server revoke succeeds and
        // Keychain delete succeeds, no note is emitted.
        let secret = store::Secret {
            generation: 2,
            refresh_token: "rt_file_fallback".into(),
            access_token: "at_2".into(),
            access_expires_at: session::now() + 600,
        };
        let file_state = store::State {
            generation: 2,
            backend: store::Backend::File,
            ..state.clone()
        };
        {
            let lock = store.lock().unwrap();
            store.save(&lock, &file_state, &secret).unwrap();
        }
        let kc_state = store::State {
            generation: 2,
            backend: store::Backend::Keychain,
            ..state.clone()
        };
        store.write_state(&kc_state).unwrap();
        let mut revoked_token = String::new();
        let outcome2 = logout_with(
            &account,
            &store,
            Some(Some(kc_state.clone())),
            true,
            |lock, prev| {
                store.sign_out_noninteractive_report(lock, prev, store::Backend::File)?;
                Ok(store::SignOutCleanup {
                    keychain_delete_skipped: false,
                })
            },
            |_, rt| {
                revoked_token = rt.to_string();
                Ok(())
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(revoked_token, "rt_file_fallback");
        assert_eq!(outcome2.revoke, RevokeOutcome::Revoked);
        assert!(!outcome2.keychain_delete_skipped);
        let err2 = format_logout_stderr(&outcome2);
        assert_eq!(err2, format!("Signed out of {}.\n", account.display_name()));
        assert!(!store.recorded_state().unwrap().signed_in);

        // 3. Offline revoke failure + skipped Keychain delete: stderr clearly
        // warns about BOTH the unreachable server and the leftover Keychain copy.
        {
            let lock = store.lock().unwrap();
            store.save(&lock, &file_state, &secret).unwrap();
        }
        store.write_state(&kc_state).unwrap();
        let outcome3 = logout_with(
            &account,
            &store,
            Some(Some(kc_state)),
            true,
            |lock, prev| {
                store.sign_out_noninteractive_report(lock, prev, store::Backend::File)?;
                Ok(store::SignOutCleanup {
                    keychain_delete_skipped: true,
                })
            },
            |_, _| Err("offline".into()),
        )
        .unwrap()
        .unwrap();
        assert_eq!(outcome3.revoke, RevokeOutcome::Failed);
        assert!(outcome3.keychain_delete_skipped);
        let err3 = format_logout_stderr(&outcome3);
        assert!(err3.contains("couldn't reach the server to revoke"), "{err3}");
        assert!(err3.contains("couldn't remove the Keychain copy"), "{err3}");

        // 4. Revoke succeeded via file copy, only Keychain delete was skipped:
        // stderr notes the leftover Keychain copy without claiming revoke failed.
        let err4 = format_logout_stderr(&LogoutOutcome {
            account: account.clone(),
            revoke: RevokeOutcome::Revoked,
            keychain_delete_skipped: true,
        });
        assert!(err4.contains("couldn't remove the Keychain copy"), "{err4}");
        assert!(!err4.contains("wasn't revoked"), "{err4}");

        let _ = std::fs::remove_dir_all(&home);
    }
}
