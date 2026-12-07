//! Design health over time (REN-1559): after a full `detect` of a git work
//! tree, a signed-in CLI uploads the scan's counts to
//! `POST /cli/v1/health/scans`, so the account can show a per-repo trend.
//! The body carries counts and opaque hashes only: no remote, path, snippet
//! or code. docs/RUNTIME-ENV.md (Design health) has the whole contract.
//!
//! An upload never changes what `detect` printed or its exit code: it runs
//! after the output, has one 5-second deadline (token refresh included), and
//! failures are reported without changing its exit code. It is skipped, before anything is read from the
//! network or git, when `CI` is set, when telemetry is off (`DO_NOT_TRACK`,
//! `IMPECCABLE_NO_TELEMETRY`, `"telemetry": false`), when sync is off
//! (`impeccable health off`), or when nobody is signed in.

use crate::config::{impeccable_home, Account};
use crate::http::{ApiError, Client};
use crate::session::{Session, SessionError};
use impeccable_common::Io;
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[path = "design.rs"]
mod design;
pub use design::DESIGN_SYNC_DEFAULT_ON;

/// Sync is on for a signed-in person unless they turn it off (decision 1 on
/// REN-1559 is the decider's; this is the recommended default).
pub const SYNC_BY_DEFAULT: bool = true;
/// The whole upload, refresh included.
const DEADLINE: Duration = Duration::from_secs(5);
/// Bumped whenever the fingerprint or ruleset recipe below changes, so the
/// service starts a new baseline instead of reporting false new and fixed.
pub const FINGERPRINT_VERSION: u32 = 1;
const MAX_BYTES: usize = 256 * 1024;
/// Each git question (top level, remote, branch).
const GIT_DEADLINE: Duration = Duration::from_secs(2);

/// [`GIT_DEADLINE`], unless a test raises it (see [`test_git_deadline`]).
fn git_deadline() -> Duration {
    test_git_deadline().unwrap_or(GIT_DEADLINE)
}

/// `IMPECCABLE_TEST_GIT_DEADLINE_MS`, set only by tests: a loaded CI runner has
/// taken over 2 s to answer a git question (REN-2117). It lifts git's deadline
/// and the DESIGN.md and critique upload budgets that contain those questions
/// (REN-2190).
pub(crate) fn test_git_deadline() -> Option<Duration> {
    std::env::var("IMPECCABLE_TEST_GIT_DEADLINE_MS")
        .ok()
        .and_then(|ms| ms.parse().ok())
        .map(Duration::from_millis)
}

/// A critique's repo questions share its two-second upload budget, so each gets
/// 150 ms, unless a test raises it: a loaded runner misses that and the
/// critique uploads without its repo key.
fn critique_git_deadline() -> Duration {
    test_git_deadline().unwrap_or(Duration::from_millis(150))
}

/// How long a change to `health.json` waits for one in another process.
const LOCK_WAIT: Duration = Duration::from_secs(5);
const MAX_RULES: usize = 300;
const MAX_FINGERPRINTS: usize = 5000;
const MAX_LABEL: usize = 100;
const SCANS: &str = "/cli/v1/health/scans";
const FORGET: &str = "/cli/v1/health/forget";

/// One finding, as much of it as the upload uses.
pub struct Hit {
    pub rule: String,
    /// As detect reported it: absolute for a directory scan.
    pub file: String,
    pub snippet: String,
    pub advisory: bool,
}

/// A full scan, from `impeccable_detect::cli::FullScan`.
pub struct Scan {
    /// Catalog evidence only. Missing checks are never inferred as passing.
    pub foundations: std::collections::BTreeMap<String, String>,
    pub root: String,
    pub files_scanned: usize,
    pub hits: Vec<Hit>,
    pub ruleset: Vec<String>,
    pub engine_version: String,
    /// When the scan started.
    pub started: SystemTime,
}

/// Whether a full scan could be uploaded at all: the cheap checks, run
/// before detect is asked for a report. Reads only the environment, the
/// telemetry config, `health.json` and the sign-in's `state.json` (never the
/// keychain, git or the network). `CI`, a telemetry opt-out in the working
/// directory, sync off (or an unreadable `health.json`) or no sign-in: no.
pub fn wanted(io: &Io) -> bool {
    use crate::uploads::{allowed, Kind};
    ready(io) && (allowed(io, Kind::Health, None) || allowed(io, Kind::Design, None))
}

/// Whether the sign-in's one scan of its repository may upload: its own switch (`scan`), which a telemetry opt-out
/// beats like every other (REN-2534).
pub fn wanted_at_sign_in(io: &Io) -> bool {
    ready(io) && crate::uploads::allowed(io, crate::uploads::Kind::Scan, None)
}

/// Signed in, sync on and not CI: whether a scan's upload would be up to its switches and the opt-outs.
pub fn ready(io: &Io) -> bool {
    if !io.env.get("CI").is_none_or(|v| v.is_empty()) {
        return false;
    }
    if !Local::read(&io.env).is_some_and(|l| l.sync()) {
        return false;
    }
    let Ok(account) = Account::from_env(&io.env) else {
        return false;
    };
    if !crate::store::Store::new(&account)
        .state()
        .is_some_and(|s| s.signed_in)
    {
        return false;
    }
    true
}

/// Whether the signed-in grant includes foundations consent, from the saved
/// sign-in state alone (no keychain, git or network), so a scan that won't
/// upload foundations doesn't compute them.
pub fn foundations_wanted(io: &Io) -> bool {
    let Ok(account) = Account::from_env(&io.env) else {
        return false;
    };
    crate::store::Store::new(&account)
        .state()
        .is_some_and(|s| s.signed_in && s.foundations)
}

/// Whether the saved grant lets a scan add a repository to the account:
/// `health:write` or foundations consent. From the saved sign-in state
/// alone, so a sign-in the service gave neither scope never scans.
pub fn can_record(io: &Io) -> bool {
    let Ok(account) = Account::from_env(&io.env) else {
        return false;
    };
    crate::store::Store::new(&account).state().is_some_and(|s| {
        s.signed_in && (s.foundations || s.scopes.iter().any(|x| x == crate::oauth::HEALTH_SCOPE))
    })
}

/// What [`after_scan`] got the service to record.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Synced {
    /// The foundations states landed, which also founds a Pro or Team
    /// city and records the repository.
    pub foundations: bool,
    /// The health counts landed, which records the repository too.
    pub health: bool,
    /// The health page's next findings to fix, in the service's order.
    pub health_next: Option<Vec<Value>>,
    /// The repository's name went with them; it has one only from a remote.
    pub named: bool,
}

impl Synced {
    /// Whether the repository is now in the person's account.
    pub fn recorded(&self) -> bool {
        self.foundations || self.health
    }
}

/// Upload `scan` if everything allows it. `quiet` keeps the one-time notice
/// and hint off stderr. The caller has checked [`wanted`].
pub fn after_scan(io: &mut Io, scan: &Scan, quiet: bool) -> Synced {
    // The scanned root's own config may opt out too (an off anywhere wins).
    if impeccable_context::telemetry::opt_out_reason(&io.env, &scan.root).is_some() {
        if !quiet {
            if let Some(line) = crate::critiques::opt_out_nudge(io, Path::new(&scan.root)) { io.err(&line); }
        }
        return Synced::default();
    }
    let root = Path::new(&scan.root);
    if crate::uploads::allowed(io, crate::uploads::Kind::Design, Some(root)) {
        design::after_scan(io, scan, quiet);
    }
    if !crate::uploads::allowed(io, crate::uploads::Kind::Health, Some(root)) {
        crate::uploads::skipped(io, crate::uploads::Kind::Health, quiet);
        return Synced::default();
    }
    upload(io, scan, crate::uploads::Kind::Health, quiet)
}

/// The uploads for the one scan a sign-in makes of its repository, under its
/// own switch (`scan`) and the telemetry opt-out like every upload;
/// DESIGN.md contents are never part of it (the next `detect` syncs them).
/// The caller has checked [`wanted_at_sign_in`] and [`can_record`].
pub fn after_sign_in_scan(io: &mut Io, scan: &Scan) -> Synced {
    if !crate::uploads::allowed(io, crate::uploads::Kind::Scan, Some(Path::new(&scan.root))) {
        return Synced::default();
    }
    let (synced, urls) = crate::receipt::capture(|| upload(io, scan, crate::uploads::Kind::Scan, true));
    for url in urls { crate::receipt::saved(io, Some(url), false); }
    synced
}

fn upload(io: &mut Io, scan: &Scan, kind: crate::uploads::Kind, quiet: bool) -> Synced {
    let synced = upload_inner(io, scan, kind, quiet);
    if synced.recorded() {
        mark_first_scan(&io.env, &scan.root);
    }
    synced
}

fn upload_inner(io: &mut Io, scan: &Scan, kind: crate::uploads::Kind, quiet: bool) -> Synced {
    let mut synced = Synced::default();
    let Ok(account) = Account::from_env(&io.env) else {
        return synced;
    };
    let Ok(mut session) = Session::load(&account) else {
        if !quiet { io.err("Not saved to Impeccable: your sign-in could not be read. Run npx impeccable login.\n"); }
        return synced;
    };
    let Some(repo) = Repo::of(&scan.root, &io.env) else {
        return synced;
    };
    synced.named = repo.label.is_some();
    let Some(body) = payload(scan, &repo, &scan_id(), FINGERPRINT_VERSION) else {
        return synced;
    };
    // A token refresh, when one is due, goes through the ordinary sign-in
    // path and client, exactly as `whoami` does: a short timeout there could
    // drop a rotated refresh token the service already spent.
    // A busy sign-in (another command mid-refresh) skips this upload rather
    // than holding detect on the lock.
    let Ok(token) = session.access_token_within(std::time::Duration::ZERO) else {
        if !quiet { io.err("Not saved to Impeccable: your sign-in could not be renewed. Run npx impeccable login.\n"); }
        return synced;
    };
    // The one-time notice and hint belong to this sign-in on this service.
    let marker = format!("{} {}", account.issuer, session.state.login);
    // `off`, `forget` or `uploads off` may have run while the scan did.
    let still_on = |io: &Io| {
        Local::read(&io.env).is_some_and(|l| l.sync()) && crate::uploads::allowed(io, kind, Some(Path::new(&scan.root)))
    };
    if !still_on(io) {
        return synced;
    }
    if !session.state.taste && !impeccable_context::taste::disabled(&io.env) {
        crate::stale_grant::emit(
            io,
            &account,
            session.state.login,
            Some(crate::oauth::TASTE_READ_SCOPE),
            Duration::from_secs(2),
            quiet,
        );
    }
    // Its own request and consent: a switched-off route (404) or any other
    // failure is reported and never prevents the health upload.
    if session.state.foundations && still_on(io) {
        let mut foundation_body = json!({
            "version": 1,
            "scanId": body["scanId"],
            "repoKey": repo.key,
            "scannedAt": body["scannedAt"],
            "productType": null,
            "items": scan.foundations,
        });
        name_body(&mut foundation_body, repo.label.as_deref());
        Was::put(repo.was.as_ref(), &mut foundation_body);
        let foundation_result = Client::with_deadline(&account, Duration::from_secs(2))
            .post_json(
                &format!("{}/cli/v1/foundations", account.issuer),
                &token,
                foundation_body,
            );
        synced.foundations = foundation_result.is_ok();
        if synced.foundations {
            Was::settled(repo.was.as_ref());
        }
        match foundation_result {
            Ok(answer) => {
                crate::receipt::saved_first(
                    io,
                    crate::receipt::landed(&answer, crate::receipt::page(&account, "foundations", repo.label.as_deref())),
                    quiet,
                );
                crate::receipt::next(io, &answer, quiet);
            }
            Err(error) => crate::receipt::failed_upload(io, "Foundations", &error, quiet),
        }
    } else {
        crate::stale_grant::emit(
            io,
            &account,
            session.state.login,
            Some(crate::oauth::FOUNDATIONS_SCOPE),
            // The same bound as the foundations request a granted sign-in
            // makes here instead, so a stale one never waits longer.
            Duration::from_secs(2),
            quiet,
        );
    }
    // The foundations request may have been in flight when another
    // terminal saved `off`, `forget` or `uploads off`. Do not start a second upload then.
    if !still_on(io) {
        return synced;
    }
    // One request, one deadline, no retry: a 401 waits for the next scan.
    // `--quiet` hides the notice, so it stays owed to the next scan that shows it.
    let url = format!("{}{SCANS}", account.issuer);
    match Client::with_deadline(&account, DEADLINE).post_json(&url, &token, body) {
        Ok(answer) => {
            synced.health = true;
            synced.health_next = answer["next"].as_array().cloned();
            Was::settled(repo.was.as_ref());
            crate::receipt::saved(io, crate::receipt::landed(&answer, crate::receipt::page(&account, "design-health", None)), quiet);
            let fresh = Local::read(&io.env).unwrap_or_default();
            if !quiet && fresh.noticed.as_deref() != Some(marker.as_str()) {
                // In the person's words, not a feature's name: what was kept, where, and how to stop.
                // A sign-in other than production's names its account (as the Loop question does); Home only where one is hosted.
                let whose = if account.issuer == crate::config::DEFAULT_ACCOUNT_URL { "your account".to_string() } else { format!("your {} account", account.display_name()) };
                let trend = if account.home_url().is_some() { "so Home shows this repository's trend" } else { "so you can follow this repository's trend" };
                io.err(&format!("Saved this scan's counts to {whose}, {trend}. Never your code or file names.\nTo stop: impeccable health off\n"));
                let _ = Local::update(&io.env, |l| l.noticed = Some(marker));
            }
        }
        // No plan: nothing to save to, and nothing to say on every detect (REN-3034).
        Err(error) if error.not_entitled() => {}
        Err(ApiError::Status { status: 403, .. }) => {
            crate::stale_grant::note_health_denied(&account, session.state.login);
            if !quiet { io.err("Not saved to Impeccable: this sign-in can't save scans. Run npx impeccable login.\n"); }
        }
        Err(error) => crate::receipt::failed_upload(io, "This scan", &error, quiet),
    }
    synced
}

/// The key a first sign-in scan is remembered under: the service and the
/// repository's opaque key, never its path or remote.
fn first_scan_key(env: &std::collections::HashMap<String, String>, root: &str) -> Option<String> {
    let account = Account::from_env(env).ok()?;
    let repo = Repo::of(root, env)?;
    Some(hex(&hash(&[&account.issuer, &repo.key])))
}

/// Whether the repository at `root` (its top level) already had the scan a
/// sign-in runs, on this service, from this machine. Unknown counts as done,
/// so a git that can't answer never scans on every sign-in.
pub fn first_scan_done(env: &std::collections::HashMap<String, String>, root: &str) -> bool {
    let Some(key) = first_scan_key(env, root) else {
        return true;
    };
    Local::read(env).is_none_or(|l| l.first_scans.contains(&key))
}

/// The top level of the git work tree `dir` is in, or `None` outside one
/// (or when git can't answer in time).
pub fn repo_top(dir: &str) -> Option<String> {
    git(dir, &["rev-parse", "--show-toplevel"])
}

/// [`repo_top`], telling a git that didn't answer in time (`Err`) from a folder
/// outside any repository (`Ok(None)`).
pub fn repo_top_in_time(dir: &str) -> Result<Option<String>, ()> {
    git_run(dir, &["rev-parse", "--show-toplevel"], git_deadline())
}

/// Remember that the repository at `root` had its sign-in scan.
pub fn mark_first_scan(env: &std::collections::HashMap<String, String>, root: &str) {
    if let Some(key) = first_scan_key(env, root) {
        // Under the file's lock: `forget` (which turns sync off and clears
        // the marks) may have run while the upload did, and a mark written
        // back after it would skip the next sign-in's scan.
        let _ = Local::update(env, |l| {
            if l.sync() && !l.first_scans.contains(&key) {
                l.first_scans.push(key);
            }
        });
    }
}

/// A successful critique/audit upload can refresh the full repository silently.
/// Detect uploads scans, never critiques, so this worker cannot recurse.
/// `top` is the repository top the upload already read, so this adds no git lookup.
pub(crate) fn refresh_after_report(io: &Io, top: &str) {
    if !wanted(io) {
        return;
    }
    let root = top;
    let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return;
    };
    if claim_report_refresh(&io.env, &root, now.as_secs()) {
        impeccable_common::proc::spawn_refresh_args(io, Path::new(root), "detect", &[".", "--quiet"]);
    }
}

/// How long a report-refresh claim waits for a busy `health.json.lock` (REN-2190).
const CLAIM_WAIT: Duration = Duration::from_millis(250);

fn claim_report_refresh(env: &std::collections::HashMap<String, String>, root: &str, now: u64) -> bool {
    // Local repository tops, not remotes: separate clones each need their own scan.
    // Persist only an opaque key, just as firstScans does.
    let key = hex(&Sha256::digest(root.as_bytes()));
    let due = |l: &Local| l.sync() && l.critique_refreshes.get(&key).is_none_or(|last| now.saturating_sub(*last) >= 86_400);
    // Most saves find today's refresh already claimed: read only, never rewrite the file.
    if !Local::read(env).is_some_and(|l| due(&l)) {
        return false;
    }
    let mut claimed = false;
    // One health.json holds every top's claim, so one lock: a claim for another
    // top (or a child process that briefly inherited the lock) can hold it. Wait
    // a moment for it rather than skip this top's refresh until its next save.
    // try_lock answers at once when the lock is free, so this costs nothing then.
    let saved = Local::update_with_wait(env, CLAIM_WAIT, |l| {
        if due(l) {
            l.critique_refreshes.insert(key.clone(), now);
            claimed = true;
        }
    });
    // Failure (including a lock still busy after the wait) never spawns an unthrottled worker.
    saved.is_ok() && claimed
}

/// `impeccable health [status|on|off|forget]`.
pub fn run(args: &[String], io: &mut Io) -> i32 {
    if args.first().map(String::as_str) == Some("design") {
        return design::run(&args[1..], io);
    }
    let env = io.env.clone();
    // An unreadable health.json reads as off.
    let local = Local::read(&env).unwrap_or(Local {
        sync: Some(false),
        ..Local::default()
    });
    let _admission = if args.len() == 1 && matches!(args[0].as_str(), "on" | "off" | "forget") {
        let result = impeccable_home(&env)
            .ok_or_else(|| "no home directory; set IMPECCABLE_HOME".to_string())
            .and_then(|home| crate::store::Store::design_lock_for(&home, Duration::from_secs(3)));
        match result {
            Ok(lock) => Some(lock),
            Err(e) => {
                io.err(&format!("Design health: couldn't save the setting: {e}.\n"));
                return 1;
            }
        }
    } else {
        None
    };
    let set = |io: &mut Io, on: bool| match Local::update(&env, |l| {
        l.sync = Some(on);
        if !on {
            l.design_generation = l.design_generation.wrapping_add(1);
        }
    }) {
        Ok(()) => true,
        Err(e) => {
            io.err(&format!("Design health: couldn't save the setting: {e}.\n"));
            false
        }
    };
    match args.first().map(String::as_str) {
        None | Some("status") if args.len() <= 1 => {
            let cwd = io.cwd.to_string_lossy().into_owned();

            let account = Account::from_env(&env).ok();
            let signed_in = account.as_ref().is_some_and(|a| Session::load(a).is_ok());
            let why_not = if !local.sync() {
                Some("turned off (`impeccable health on` turns it back on)".to_string())
            } else if !env.get("CI").is_none_or(|v| v.is_empty()) {
                Some("off while CI is set".to_string())
            } else if let Some(reason) = impeccable_context::telemetry::opt_out_reason(&env, &cwd)
            {
                Some(format!("off because {reason}"))
            } else if !signed_in {
                Some("off; it saves to an Impeccable account, and you're signed out".to_string())
            } else {
                None
            };
            match why_not {
                None if crate::stale_grant::status(io, crate::oauth::HEALTH_SCOPE) => {
                    io.out("Design health: on, but this sign-in can't save yet. Run npx impeccable login.\n")
                }
                None => io.out(&format!(
                    "Design health: on. Each full `impeccable detect` of a git repo saves its counts to {}: findings by rule and opaque fingerprints, never code or file names.\n",
                    account.as_ref().map(|a| a.display_host().to_string()).unwrap_or_default()
                )),
                Some(why) => io.out(&format!("Design health: {why}.\n")),
            }
            0
        }
        Some("on") if args.len() == 1 => {
            if !set(io, true) {
                return 1;
            }
            io.out("Design health: on.\n");
            if let Some(line) = crate::uploads::still_off(io, crate::uploads::Kind::Health) { io.out(&line); }
            0
        }
        Some("off") if args.len() == 1 => {
            if !set(io, false) {
                return 1;
            }
            io.out("Design health: off. Nothing more is sent; `impeccable health forget` also deletes what was saved.\n");
            0
        }
        Some("forget") if args.len() == 1 => {
            // Off first, so a scan that runs meanwhile can't start a new trend.
            if !set(io, false) {
                return 1;
            }
            let account = match Account::from_env(&env) {
                Ok(a) => a,
                Err(e) => {
                    io.err(&format!("{e}.\n"));
                    return 1;
                }
            };
            let url = format!("{}{FORGET}", account.issuer);
            let result = Session::load(&account)
                .and_then(|mut s| s.call(|c, token| c.post_json(&url, token, json!({}))));
            match result {
                Ok(_) => {
                    design::forget(io);
                    // Deleted at the service, so a later sign-in may add them again.
                    let _ = Local::update(&env, |l| l.first_scans.clear());
                    io.out(&format!(
                        "Design health: deleted everything saved on {}, and turned sync off.\n",
                        account.display_host()
                    ));
                    0
                }
                Err(SessionError::Api(ApiError::Status { status: 404, .. })) => {
                    io.err(&format!(
                        "Sync is off, but {} doesn't offer design health right now, so deleting what was saved couldn't be confirmed. Run `impeccable health forget` again later.\n",
                        account.display_host()
                    ));
                    1
                }
                Err(SessionError::NotSignedIn | SessionError::Expired) => {
                    io.err("Sync is off. To delete what was saved, run `npx impeccable login` and then `impeccable health forget`.\n");
                    1
                }
                Err(e) => {
                    io.err(&format!(
                        "Sync is off, but deleting the saved results failed: {e}.\n"
                    ));
                    1
                }
            }
        }
        _ => {
            io.err("Usage: impeccable health [status|on|off|forget]\n");
            1
        }
    }
}

/// `$IMPECCABLE_HOME/health.json`: the person's choice, and which sign-in
/// has already seen the notice or the hint.
#[derive(Default, Clone)]
struct Local {
    sync: Option<bool>,
    design: Option<bool>,
    design_generation: u64,
    /// `<issuer> <login>` of the sign-in the notice was shown for.
    noticed: Option<String>,
    hinted: Option<String>,
    /// Opaque keys of the repositories a sign-in already scanned.
    first_scans: Vec<String>,
    /// Last critique-triggered refresh attempt, by hashed repository top.
    critique_refreshes: std::collections::BTreeMap<String, u64>,
}

impl Local {
    fn path(env: &std::collections::HashMap<String, String>) -> Option<PathBuf> {
        impeccable_home(env).map(|h| h.join("health.json"))
    }
    /// The saved state; the default when there is none yet. `None` when a
    /// file is there but can't be read, which callers treat as off.
    fn read(env: &std::collections::HashMap<String, String>) -> Option<Local> {
        let path = Local::path(env)?;
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Local::default()),
            Err(_) => return None,
        };
        let v: Value = serde_json::from_slice(&bytes).ok()?;
        let v = v.as_object()?;
        Some(Local {
            sync: v.get("sync").and_then(Value::as_bool),
            design: v.get("design").and_then(Value::as_bool),
            design_generation: v
                .get("designGeneration")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            noticed: v.get("noticed").and_then(Value::as_str).map(str::to_string),
            hinted: v.get("hinted").and_then(Value::as_str).map(str::to_string),
            first_scans: v
                .get("firstScans")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|k| k.as_str().map(str::to_string)).collect())
                .unwrap_or_default(),
            critique_refreshes: v
                .get("critiqueRefreshes")
                .and_then(Value::as_object)
                .map(|m| m.iter().filter_map(|(k, v)| v.as_u64().map(|t| (k.clone(), t))).collect())
                .unwrap_or_default(),
        })
    }
    fn sync(&self) -> bool {
        self.sync.unwrap_or(SYNC_BY_DEFAULT)
    }
    /// Re-read, change one thing, save, all under `health.json.lock`, so a
    /// scan's notice can't read "on", lose the race to an `off` in another
    /// process and then write its stale state over it. The OS drops the lock
    /// if the process dies. An unreadable file is replaced only by a choice of
    /// sync, never by a notice.
    fn update(
        env: &std::collections::HashMap<String, String>,
        change: impl FnOnce(&mut Local),
    ) -> Result<(), String> {
        Self::update_with_wait(env, LOCK_WAIT, change)
    }
    fn update_with_wait(
        env: &std::collections::HashMap<String, String>,
        wait: Duration,
        change: impl FnOnce(&mut Local),
    ) -> Result<(), String> {
        let path = Local::path(env).ok_or("no home directory; set IMPECCABLE_HOME")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("json.lock"))
            .map_err(|e| format!("could not open the design health lock: {e}"))?;
        let deadline = std::time::Instant::now() + wait;
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(25))
                }
                Err(std::fs::TryLockError::WouldBlock) => {
                    return Err("another impeccable health change is still running; retry shortly".into())
                }
                Err(std::fs::TryLockError::Error(e)) => {
                    return Err(format!("could not take the design health lock: {e}"))
                }
            }
        }
        let mut local = Local::read(env).unwrap_or(Local {
            sync: Some(false),
            ..Local::default()
        });
        change(&mut local);
        let mut m = Map::new();
        if let Some(s) = local.sync {
            m.insert("sync".into(), s.into());
        }
        if local.design_generation != 0 {
            m.insert("designGeneration".into(), local.design_generation.into());
        }
        if let Some(d) = local.design {
            m.insert("design".into(), d.into());
        }
        if let Some(n) = local.noticed {
            m.insert("noticed".into(), n.into());
        }
        if let Some(h) = local.hinted {
            m.insert("hinted".into(), h.into());
        }
        if !local.first_scans.is_empty() {
            m.insert("firstScans".into(), local.first_scans.into());
        }
        if !local.critique_refreshes.is_empty() {
            m.insert("critiqueRefreshes".into(), json!(local.critique_refreshes));
        }
        let saved = crate::store::write_private(&path, Value::Object(m).to_string().as_bytes());
        drop(lock);
        saved
    }
}

/// The repo a scan belongs to, as the service sees it.
struct Repo {
    key: String,
    stream: String,
    label: Option<String>,
    was: Option<Was>,
}

impl Repo {
    /// `None` unless `root` is the top of a git work tree.
    fn of(root: &str, env: &std::collections::HashMap<String, String>) -> Option<Repo> {
        let top = git(root, &["rev-parse", "--show-toplevel"])?;
        let same = |a: &str, b: &str| match (Path::new(a).canonicalize(), Path::new(b).canonicalize()) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        };
        if !same(&top, root) {
            return None;
        }
        let configured = git(root, &["config", "--get", "remote.origin.url"]);
        let remote = configured.as_deref().and_then(resolve_remote);
        let key = match &remote {
            Some(remote) => hex(&Sha256::digest(remote.as_bytes())),
            None => hex(&Sha256::digest(local_repo_id(&top, env)?.as_bytes())),
        };
        // The branch, also before the first commit; "HEAD" when detached. A
        // git that fails or times out here skips the upload rather than file
        // the scan under a branch it couldn't read.
        let branch = git(root, &["symbolic-ref", "--short", "-q", "HEAD"])
            .or_else(|| git(root, &["rev-parse", "--abbrev-ref", "HEAD"]))?;
        let stream = hex(&hash(&[&key, &branch]));
        let label = repo_name(&top, configured.is_some(), remote.as_deref());
        let was = remote.is_some().then(|| Was::of(&top, env)).flatten();
        Some(Repo { key, stream, label, was })
    }
}

/// One short git question, given at most [`git_deadline`] and never
/// fsmonitor, which can hang. `None` on any failure.
pub(crate) fn git(dir: &str, args: &[&str]) -> Option<String> {
    git_with_timeout(dir, args, git_deadline())
}

/// The repository at `root` as the service keys it (SHA-256 of its normalized origin, as every upload sends) and
/// its label: what an agent's presence record names its repository by (REN-2124).
pub fn repo_key(root: &str, env: &std::collections::HashMap<String, String>) -> Option<(String, Option<String>)> {
    critique_repo(root, env)
}

/// [`repo_key`]'s key and the branch checked out (`None` when detached), from the same deadline-bounded git reads.
pub fn repo_key_and_branch(root: &str, env: &std::collections::HashMap<String, String>) -> Option<(String, Option<String>)> {
    critique_repo_at(root, env).map(|r| (r.key, r.branch))
}

/// Critiques use the same repo identity, including for native projects and subdirectories.
pub(crate) fn critique_repo(
    root: &str,
    env: &std::collections::HashMap<String, String>,
) -> Option<(String, Option<String>)> {
    critique_repo_at(root, env).map(|r| (r.key, r.label))
}

/// Where a critique ran, as its upload names it.
pub(crate) struct CritiqueRepo {
    pub top: String,
    pub key: String,
    pub label: Option<String>,
    /// `HEAD`'s commit, once the repository has one.
    pub head_sha: Option<String>,
    /// The checked-out branch's short name; `None` when HEAD is detached.
    pub branch: Option<String>,
    pub was: Option<Was>,
}

/// [`critique_repo`] plus the repository top it read, so a caller needs no second git lookup.
pub(crate) fn critique_repo_at(
    root: &str,
    env: &std::collections::HashMap<String, String>,
) -> Option<CritiqueRepo> {
    let short = env
        .get("IMPECCABLE_TEST_GIT_DEADLINE_MS")
        .and_then(|ms| ms.parse().ok())
        .map(Duration::from_millis)
        .unwrap_or_else(critique_git_deadline);
    // One question answers the top, HEAD's commit and the branch. It fails
    // only before the first commit, which then asks for the top alone; a git
    // that ran out of time ends the lookup, as it always has.
    let (top, head_sha, branch) = match git_run(root, &["rev-parse", "--show-toplevel", "HEAD", "--abbrev-ref", "HEAD"], short).ok()? {
        Some(out) => {
            let mut lines = out.lines().map(str::trim);
            let top = lines.next().filter(|t| !t.is_empty())?.to_string();
            let sha = lines.next().filter(|s| matches!(s.len(), 40 | 64) && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
            let branch = lines.next().filter(|b| *b != "HEAD" && !b.is_empty() && b.chars().count() <= 255 && !b.chars().any(char::is_control));
            (top, sha.map(str::to_owned), branch.map(str::to_owned))
        }
        None => (git_with_timeout(root, &["rev-parse", "--show-toplevel"], short)?, None, None),
    };
    // The remote is resolved once (an SSH host can take `ssh -G`'s half second) for the key and `was` alike.
    let configured = git_run(root, &["config", "--get", "remote.origin.url"], short).ok()?;
    let resolved = configured.as_deref().and_then(resolve_remote);
    let pushed = resolved.is_some();
    let (key, label) = identity_of(&top, configured.is_some(), resolved, env)?;
    let was = pushed.then(|| Was::of(&top, env)).flatten();
    Some(CritiqueRepo { top, key, label, head_sha, branch, was })
}

/// GitHub owner/name using the same bounded origin read and resolver as uploads.
pub fn github_repository(root: &str) -> Option<String> {
    Origin::read(root).github_repository()
}

/// The `origin` remote, read once (one bounded git question) and resolved once, for a caller that
/// needs both the Taste repository name and the repository key, as `context`'s boot does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin(Result<Option<Remote>, ()>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Remote {
    /// [`resolve_remote`]'s reading; `None` for a remote that can't be read as a host's URL (a local path).
    resolved: Option<String>,
}

impl Origin {
    /// The same read [`github_repository`] has always made. A read that ran out of time is kept apart
    /// from "no remote", since only the second may fall back to a local id.
    pub fn read(root: &str) -> Origin {
        let raw = git_run(root, &["config", "--get", "remote.origin.url"], critique_git_deadline());
        Origin(raw.map(|r| r.map(|raw| Remote { resolved: resolve_remote(&raw) })))
    }

    /// An origin as read elsewhere: `Ok(None)` for no remote, `Err(())` for a read that didn't answer.
    pub fn from_raw(raw: Result<Option<&str>, ()>) -> Origin {
        Origin(raw.map(|r| r.map(|raw| Remote { resolved: resolve_remote(raw) })))
    }

    /// GitHub owner/name, for Taste.
    pub fn github_repository(&self) -> Option<String> {
        let remote = self.0.as_ref().ok()?.as_ref()?.resolved.as_deref()?;
        let name = remote.strip_prefix("https://github.com/")?;
        crate::taste::valid_repository(name).then(|| name.to_string())
    }

    /// [`repo_key`]'s key for the repository at `cwd`, from this read and files alone: no git process
    /// and no write. A remote gives its key. Without one, the repository top is found by its `.git`
    /// boundary and its local id read if one was ever kept (never created here). `Some(None)` outside
    /// any repository (the person's own key). `None` when the key can't be known that way: a read that
    /// didn't answer, or a repository without a remote or a kept id.
    pub fn boot_repo_key(&self, cwd: &str, env: &std::collections::HashMap<String, String>) -> Option<Option<String>> {
        let remote = self.0.as_ref().ok()?;
        if let Some(resolved) = remote.as_ref().and_then(|r| r.resolved.as_deref()) {
            return Some(Some(hex(&Sha256::digest(resolved.as_bytes()))));
        }
        let Some(top) = git_top(cwd, env) else {
            // A remote that isn't a host's URL outside any repository is not a repository either.
            return Some(None);
        };
        let id = read_id(&local_id_file(&top, env)?)?;
        Some(Some(hex(&Sha256::digest(id.as_bytes()))))
    }
}

/// The nearest folder at or above `cwd` holding a `.git`, from file checks alone. Unlike the
/// context crate's boundary walk, the home folder's own `.git` counts (a repository rooted at
/// HOME is a repository); the walk stops after it.
fn git_top(cwd: &str, env: &std::collections::HashMap<String, String>) -> Option<String> {
    let home = impeccable_context::jsp::resolve(&impeccable_context::util::homedir(env), &[]);
    let mut dir = impeccable_context::jsp::resolve(cwd, &[]);
    loop {
        if impeccable_context::context::has_git_boundary(&dir) {
            return Some(dir);
        }
        let parent = impeccable_context::jsp::dirname(&dir);
        if dir == home || parent == dir {
            return None;
        }
        dir = parent;
    }
}

/// The repo's name as the service shows it: from its remote; with none, its folder's
/// name, so two local repositories aren't both "Local repository" (Paul, REN-2028, 15 Nov 2026).
/// Only a repository with no remote at all: one whose remote can't be read as a
/// host's URL (a local path) sends no name rather than its folder's.
fn repo_name(top: &str, configured: bool, remote: Option<&str>) -> Option<String> {
    match (remote, configured) {
        (Some(remote), _) => repo_label(remote),
        (None, true) => None,
        (None, false) => Path::new(top).file_name().and_then(|n| n.to_str()).and_then(label),
    }
}

/// The key and label from the remote read's outcome. A read that timed out is
/// not a repo without a remote: falling back to the local id then would name a
/// different project, so it sends no key.
fn repo_identity(
    top: &str,
    remote: Result<Option<String>, ()>,
    env: &std::collections::HashMap<String, String>,
) -> Option<(String, Option<String>)> {
    let configured = remote.ok()?;
    let resolved = configured.as_deref().and_then(resolve_remote);
    identity_of(top, configured.is_some(), resolved, env)
}

/// [`repo_identity`] from a remote already resolved: the key and the name.
fn identity_of(
    top: &str,
    configured: bool,
    remote: Option<String>,
    env: &std::collections::HashMap<String, String>,
) -> Option<(String, Option<String>)> {
    let label = repo_name(top, configured, remote.as_deref());
    let identity = remote.or_else(|| local_repo_id(top, env))?;
    Some((hex(&Sha256::digest(identity.as_bytes())), label))
}

/// A repository's name on an upload body, only when known. Never the folder
/// it sits in (REN-2530).
pub(crate) fn name_body(body: &mut Value, label: Option<&str>) {
    if let Some(label) = label {
        body["label"] = label.into();
    }
}

fn git_with_timeout(dir: &str, args: &[&str], timeout: Duration) -> Option<String> {
    git_run(dir, args, timeout).ok().flatten()
}

#[cfg(test)]
thread_local! {
    /// Git processes this thread started, so a test can pin a path that must start none.
    pub(crate) static GIT_RUNS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `Err` when git didn't answer in time (or couldn't start), `Ok(None)` when it
/// answered with a failure or nothing.
fn git_run(dir: &str, args: &[&str], timeout: Duration) -> Result<Option<String>, ()> {
    #[cfg(test)]
    GIT_RUNS.with(|n| n.set(n.get() + 1));
    let mut git = Command::new("git");
    git.args(["-c", "core.fsmonitor=false", "-C", dir]).args(args);
    output_within(git, timeout, false)
}

/// A command's trimmed stdout, given at most `timeout`: `Err` when it didn't
/// answer in time (or couldn't start), `Ok(None)` on a failure or no output.
/// With `drain`, stdout is read while it runs, for output that can pass the
/// pipe's buffer (`ssh -G` on a large config); git's answers here never do.
fn output_within(mut command: Command, timeout: Duration, drain: bool) -> Result<Option<String>, ()> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ())?;
    let read = |mut stdout: std::process::ChildStdout| {
        let mut out = String::new();
        std::io::Read::read_to_string(&mut stdout, &mut out).ok().map(|_| out)
    };
    let reader = match drain {
        true => child.stdout.take().map(|o| std::thread::spawn(move || read(o))),
        false => None,
    };
    let until = std::time::Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if std::time::Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(5))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(());
            }
        }
    };
    let out = match reader {
        Some(reader) => reader.join().ok().flatten(),
        None => child.stdout.take().and_then(read),
    };
    let Some(out) = out else { return Ok(None) };
    let s = out.trim().to_string();
    Ok((status.success() && !s.is_empty()).then_some(s))
}

/// A repo with no `origin` gets a random id, kept under `IMPECCABLE_HOME`
/// by the repo's path, never in the work tree (whose files the repo
/// controls). A moved repo starts a new trend.
fn local_repo_id(top: &str, env: &std::collections::HashMap<String, String>) -> Option<String> {
    let file = local_id_file(top, env)?;
    if let Some(id) = read_id(&file) {
        return Some(id);
    }
    let mut bytes = [0u8; 16];
    SystemRandom::new().fill(&mut bytes).ok()?;
    std::fs::create_dir_all(file.parent()?).ok()?;
    publish_id(&file, &hex(&bytes))
}

/// Where [`local_repo_id`] keeps the id of the repository at `top`.
fn local_id_file(top: &str, env: &std::collections::HashMap<String, String>) -> Option<std::path::PathBuf> {
    let canonical = Path::new(top).canonicalize().ok()?;
    let name = hex(&Sha256::digest(canonical.to_string_lossy().as_bytes()));
    Some(impeccable_home(env)?.join("health").join("repos").join(name))
}

/// The key a repository had before it gained an `origin` (REN-2047): the
/// key its saved local id gave it. Uploads send it as `was` beside the new
/// key, so the service can move the person's own stream to it. The first
/// answered upload settles it either way, and the saved id is then removed.
#[derive(Clone)]
pub(crate) struct Was {
    key: String,
    file: std::path::PathBuf,
}

impl Was {
    /// Only reads: a pushed repository never gets a local id of its own.
    fn of(top: &str, env: &std::collections::HashMap<String, String>) -> Option<Was> {
        let file = local_id_file(top, env)?;
        let id = read_id(&file)?;
        Some(Was { key: hex(&Sha256::digest(id.as_bytes())), file })
    }

    pub(crate) fn put(was: Option<&Was>, body: &mut Value) {
        if let Some(was) = was {
            body["was"] = was.key.clone().into();
        }
    }

    /// The service answered an upload that carried it.
    pub(crate) fn settled(was: Option<&Was>) {
        if let Some(was) = was {
            let _ = std::fs::remove_file(&was.file);
        }
    }
}

fn read_id(file: &Path) -> Option<String> {
    let id = std::fs::read_to_string(file).ok()?;
    let id = id.trim();
    (id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())).then(|| id.to_string())
}

/// Save `id` as the repo's id unless another scan saved one first, and
/// return whichever won: two first scans racing must not split one repo
/// into two trends. A hard link never replaces an existing file.
fn publish_id(file: &Path, id: &str) -> Option<String> {
    let staged = file.with_extension(format!("{id}.new"));
    crate::store::write_private(&staged, format!("{id}\n").as_bytes()).ok()?;
    let linked = std::fs::hard_link(&staged, file);
    let _ = std::fs::remove_file(&staged);
    match linked {
        Ok(()) => Some(id.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => read_id(file),
        Err(_) => None,
    }
}

/// The `origin` remote as [`normalize_remote`] spells it, after reading an SSH
/// host alias as the host it stands for, so a clone of `git@work:org/repo`
/// (`Host work` with `HostName github.com` in the SSH config) is keyed as its
/// repository (REN-2058).
pub fn resolve_remote(raw: &str) -> Option<String> {
    normalize_remote(&unalias(raw, ssh_hostname))
}

/// `raw` with its SSH host replaced by what `hostname` says it stands for.
/// Any other remote, or a host `hostname` can't resolve, is unchanged.
fn unalias(raw: &str, hostname: impl Fn(&str, &str) -> Option<String>) -> String {
    let raw = raw.trim();
    if !raw.contains("://") {
        // scp-like: [user@]host:path
        let Some((login, path)) = raw.split_once(':') else { return raw.to_string() };
        let (user, host) = login.rsplit_once('@').map_or(("", login), |(u, h)| (u, h));
        return match hostname(user, host) {
            Some(real) if !login.contains('/') && real != host => {
                let at = if user.is_empty() { "" } else { "@" };
                format!("{user}{at}{real}:{path}")
            }
            _ => raw.to_string(),
        };
    }
    let Ok(mut url) = url::Url::parse(raw) else { return raw.to_string() };
    if !matches!(url.scheme(), "ssh" | "git+ssh") {
        return raw.to_string();
    }
    let user = url.username().to_string();
    match url.host_str().and_then(|h| hostname(&user, h)) {
        Some(real) if url.set_host(Some(&real)).is_ok() => url.to_string(),
        _ => raw.to_string(),
    }
}

/// The host `ssh` connects to for `alias` as `user` (the remote's login, which a
/// `Match user` block can depend on), from the SSH config (`ssh -G`, which reads
/// it and connects nowhere). `None` for anything that isn't a plain name or when
/// ssh can't say within half a second.
fn ssh_hostname(user: &str, alias: &str) -> Option<String> {
    let plain = |v: &str| {
        !v.starts_with('-') && v.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    if alias.is_empty() || !plain(alias) || !plain(user) {
        return None;
    }
    let mut ssh = Command::new("ssh");
    ssh.arg("-G");
    if !user.is_empty() {
        ssh.args(["-l", user]);
    }
    ssh.arg(alias);
    let out = output_within(ssh, Duration::from_millis(500), true).ok()??;
    let real = out.lines().find_map(|l| l.strip_prefix("hostname "))?.trim().to_lowercase();
    (!real.is_empty()).then_some(real)
}

/// The `origin` remote in one spelling, so every clone of a repo hashes the
/// same: credentials dropped, `git@host:path` and `ssh://` read as
/// `https://host/path`, scheme and host lower-cased, a trailing `/` and
/// `.git` removed. GitHub reads owner and name in any case, so a github.com
/// path is lower-cased too: `Org/Repo` and `org/repo` are one repository, as
/// the service matches it (REN-2058).
pub fn normalize_remote(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let (host, path) = if !raw.contains("://") {
        // scp-like: [user@]host:path
        let (host, path) = raw.split_once(':')?;
        if host.contains('/') {
            return None; // a local path
        }
        let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
        (host.to_lowercase(), path.trim_start_matches('/').to_string())
    } else {
        let url = url::Url::parse(raw).ok()?;
        let host = url.host_str()?.to_lowercase();
        let host = match (url.scheme(), url.port()) {
            ("https" | "http", Some(port)) => format!("{host}:{port}"),
            _ => host,
        };
        (host, url.path().trim_start_matches('/').to_string())
    };
    let mut path = path.trim_end_matches('/');
    path = path.strip_suffix(".git").unwrap_or(path);
    let path = path.trim_end_matches('/');
    if host.is_empty() || path.is_empty() {
        return None;
    }
    if host == "github.com" {
        return Some(format!("https://{host}/{}", path.to_lowercase()));
    }
    Some(format!("https://{host}/{path}"))
}

/// The body of one upload, or `None` when the scan can't be described
/// within the service's rules (then nothing is sent).
fn payload(scan: &Scan, repo: &Repo, scan_id: &str, fingerprint_version: u32) -> Option<Value> {
    if !semver(&scan.engine_version) {
        return None;
    }
    let mut rules: std::collections::BTreeMap<&str, (u64, u64)> = Default::default();
    let mut prints: std::collections::BTreeMap<String, u64> = Default::default();
    let (mut findings, mut advisory) = (0u64, 0u64);
    for hit in &scan.hits {
        if !rule_id(&hit.rule) {
            return None;
        }
        let slot = rules.entry(&hit.rule).or_default();
        if hit.advisory {
            slot.1 += 1;
            advisory += 1;
        } else {
            slot.0 += 1;
            findings += 1;
            *prints
                .entry(fingerprint(&scan.root, hit))
                .or_default() += 1;
        }
    }
    if rules.len() > MAX_RULES {
        return None;
    }
    let mut ruleset: Vec<&str> = vec![&scan.engine_version];
    let fv = fingerprint_version.to_string();
    ruleset.push(&fv);
    ruleset.extend(scan.ruleset.iter().map(String::as_str));
    let started = scan
        .started
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0);
    let mut body = json!({
        "version": 1,
        "scanId": scan_id,
        "repoKey": repo.key,
        "streamKey": repo.stream,
        "scannedAt": impeccable_context::util::iso_from_ms(started),
        "coverage": "full",
        "rulesetId": hex(&hash(&ruleset)),
        "fingerprintVersion": fingerprint_version,
        "engineVersion": scan.engine_version,
        "filesScanned": scan.files_scanned,
        "findings": findings,
        "advisory": advisory,
        "rules": rules.iter().map(|(id, (f, a))| (id.to_string(), json!({ "findings": f, "advisory": a }))).collect::<Map<_, _>>(),
        "fingerprints": prints,
    });
    name_body(&mut body, repo.label.as_deref());
    Was::put(repo.was.as_ref(), &mut body);
    if prints.len() > MAX_FINGERPRINTS || body.to_string().len() > MAX_BYTES {
        body["fingerprints"] = Value::Null;
        body["truncated"] = true.into();
    }
    (body.to_string().len() <= MAX_BYTES).then_some(body)
}

/// One finding, opaque: its rule, its path from the repo root (with `/`) and
/// its snippet with whitespace collapsed. The line is left out, so code that
/// moves isn't counted as fixed and new.
fn fingerprint(root: &str, hit: &Hit) -> String {
    let file = hit.file.replace('\\', "/");
    let root = root.replace('\\', "/");
    let path = file
        .strip_prefix(root.trim_end_matches('/'))
        .map(|p| p.trim_start_matches('/'))
        .unwrap_or(&file);
    let snippet = hit.snippet.split_whitespace().collect::<Vec<_>>().join(" ");
    hex(&hash(&[&hit.rule, path, &snippet])[..16])
}

/// SHA-256 over length-prefixed parts, so no two lists hash alike.
fn hash(parts: &[&str]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts {
        h.update((p.len() as u64).to_be_bytes());
        h.update(p.as_bytes());
    }
    h.finalize().into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A random version 4 UUID.
fn scan_id() -> String {
    let mut b = [0u8; 16];
    SystemRandom::new()
        .fill(&mut b)
        .expect("the OS random source");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex(&b);
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// The service's rule id shape: `^[a-z0-9][a-z0-9/-]{0,79}$`.
fn rule_id(id: &str) -> bool {
    let b = id.as_bytes();
    !b.is_empty()
        && b.len() <= 80
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'/' || *c == b'-')
}

/// `MAJOR.MINOR.PATCH`, optionally with `-pre` and `+build`, at most 64.
fn semver(v: &str) -> bool {
    let (core, rest) = v.split_at(v.find(['-', '+']).unwrap_or(v.len()));
    let nums: Vec<&str> = core.split('.').collect();
    v.len() <= 64
        && nums.len() == 3
        && nums.iter().all(|n| {
            !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && (n.len() == 1 || !n.starts_with('0'))
        })
        && rest
            .split(['-', '+'])
            .skip(1)
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-'))
}

/// The repo's name, the last path segment of its normalized remote, as its
/// label. No remote, no label.
fn repo_label(remote: &str) -> Option<String> {
    let path = remote.split_once("://").map_or(remote, |(_, rest)| rest);
    let (_, path) = path.split_once('/')?;
    label(path.rsplit('/').find(|s| !s.is_empty())?)
}

/// A name as a label, unless it looks like an address or carries invisible
/// characters (the service's rule).
fn label(name: &str) -> Option<String> {
    let l = name.trim();
    let format = |c: char| {
        matches!(c, '\u{AD}' | '\u{600}'..='\u{605}' | '\u{61C}' | '\u{6DD}' | '\u{70F}' | '\u{180E}'
            | '\u{890}'..='\u{891}' | '\u{8E2}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}'
            | '\u{110BD}' | '\u{110CD}' | '\u{13430}'..='\u{1343F}' | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}' | '\u{E0001}' | '\u{E0020}'..='\u{E007F}')
    };
    let ok = !l.is_empty()
        && l.chars().count() <= MAX_LABEL
        && !name
            .chars()
            .any(|c| matches!(c, '@' | ':' | '/' | '\\') || c.is_control() || format(c));
    ok.then(|| l.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_refresh_claim_is_per_top_atomic_and_expires_after_24_hours() {
        let env = std::collections::HashMap::from([(
            "IMPECCABLE_HOME".into(),
            crate::test_fake::temp_home("report-refresh-claim").to_string_lossy().into_owned(),
        )]);
        let now = 1_794_000_000;
        let claims: Vec<_> = (0..8).map(|_| {
            let env = env.clone();
            std::thread::spawn(move || claim_report_refresh(&env, "/repo", now))
        }).collect();
        assert_eq!(claims.into_iter().map(|t| t.join().unwrap() as usize).sum::<usize>(), 1);
        assert!(!claim_report_refresh(&env, "/repo", now + 86_399));
        assert!(!claim_report_refresh(&env, "/repo", now - 1));
        // Other tests spawn processes, and a child forked while a claim held the
        // lock keeps it until it execs; a claim that loses writes nothing, so retry.
        let claims = |root: &str, at: u64| {
            let until = std::time::Instant::now() + Duration::from_secs(5);
            loop {
                if claim_report_refresh(&env, root, at) {
                    return true;
                }
                if std::time::Instant::now() >= until {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        assert!(claims("/repo", now + 86_400));
        assert!(claims("/another-clone", now));
        let local = Local::read(&env).unwrap();
        assert_eq!(local.critique_refreshes.len(), 2);
        // A lock held past the bounded wait skips; unreadable/disabled state cannot claim.
        let path = Local::path(&env).unwrap();
        let lock = std::fs::OpenOptions::new().write(true).open(path.with_extension("json.lock")).unwrap();
        lock.lock().unwrap();
        let start = std::time::Instant::now();
        assert!(!claim_report_refresh(&env, "/busy", now));
        assert!(start.elapsed() >= CLAIM_WAIT && start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
        drop(lock);
        std::fs::write(&path, b"unreadable").unwrap();
        assert!(!claim_report_refresh(&env, "/bad-state", now));
        Local::update(&env, |l| l.sync = Some(false)).unwrap();
        assert!(!claim_report_refresh(&env, "/disabled", now));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_claim_waits_briefly_for_another_tops_claim_instead_of_skipping() {
        let env = std::collections::HashMap::from([(
            "IMPECCABLE_HOME".into(),
            crate::test_fake::temp_home("report-refresh-contended").to_string_lossy().into_owned(),
        )]);
        let now = 1_794_000_000;
        assert!(claim_report_refresh(&env, "/first", now));
        let path = Local::path(&env).unwrap();
        let lock = std::fs::OpenOptions::new().write(true).open(path.with_extension("json.lock")).unwrap();
        lock.lock().unwrap();
        // The holder lets go well inside the wait: the second top still claims.
        let holder = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            drop(lock);
        });
        assert!(claim_report_refresh(&env, "/second", now));
        holder.join().unwrap();
        assert_eq!(Local::read(&env).unwrap().critique_refreshes.len(), 2);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    fn scan(hits: Vec<(&str, &str, &str, bool)>) -> Scan {
        Scan {
            foundations: Default::default(),
            root: "/w/repo".into(),
            files_scanned: 3,
            hits: hits
                .into_iter()
                .map(|(rule, file, snippet, advisory)| Hit {
                    rule: rule.into(),
                    file: file.into(),
                    snippet: snippet.into(),
                    advisory,
                })
                .collect(),
            ruleset: vec!["a-rule".into(), "config=true".into()],
            engine_version: "0.1.19".into(),
            started: UNIX_EPOCH + Duration::from_secs(1_794_000_000),
        }
    }

    fn repo() -> Repo {
        Repo {
            key: "a".repeat(64),
            stream: "b".repeat(64),
            label: Some("repo".into()),
            was: None,
        }
    }

    #[test]
    fn every_spelling_of_a_remote_is_one_repo() {
        // Catches: one repo splitting into several trends because clones spell the remote differently, or credentials reaching the hash.
        for raw in [
            "git@github.com:a/b.git",
            "ssh://git@GitHub.com/a/b/",
            "https://user:tok@github.com/a/b",
            "HTTPS://github.com/a/b.git/",
            "ssh://git@github.com:22/a/b.git",
        ] {
            assert_eq!(
                normalize_remote(raw).as_deref(),
                Some("https://github.com/a/b"),
                "{raw}"
            );
        }
        // A self-hosted server's SSH port is how this clone connects, not
        // which repo it is: its HTTPS clone (no port) is the same repo.
        assert_eq!(
            normalize_remote("ssh://git@git.example.com:2222/a/b.git"),
            normalize_remote("https://git.example.com/a/b")
        );
        assert_eq!(
            normalize_remote("https://git.example.com:8443/a/b").as_deref(),
            Some("https://git.example.com:8443/a/b")
        );
        // Catches (REN-2058): a mixed-case GitHub clone missing its repository. Other hosts keep the path's case.
        assert_eq!(normalize_remote("git@github.com:Crit-Co/Web.git").as_deref(), Some("https://github.com/crit-co/web"));
        assert_eq!(normalize_remote("https://git.example.com/A/b").as_deref(), Some("https://git.example.com/A/b"));
        assert_eq!(normalize_remote("/srv/repos/b.git"), None);
        assert_eq!(normalize_remote("../b"), None);
    }

    #[test]
    fn an_ssh_host_alias_reads_as_the_host_it_stands_for() {
        // Catches (REN-2058): a clone through an SSH host alias never matching its repository.
        let config = |user: &str, host: &str| match (user, host) {
            ("git", "work") | (_, "github.com-work") => Some("github.com".to_string()),
            (_, other) => Some(other.to_lowercase()),
        };
        for raw in ["git@work:a/b.git", "github.com-work:a/b", "ssh://git@work/a/b.git", "git+ssh://git@github.com-work:22/a/b"] {
            assert_eq!(normalize_remote(&unalias(raw, config)).as_deref(), Some("https://github.com/a/b"), "{raw}");
        }
        // Not SSH, a local path, or a host ssh can't resolve: unchanged.
        for raw in ["https://work/a/b", "/srv/work:a/b", "git@unknown:a/b"] {
            assert_eq!(unalias(raw, |_, _| None), raw);
        }
        assert_eq!(unalias("https://work/a/b", config), "https://work/a/b");
        // The remote's login reaches the lookup, for a `Match user` block.
        assert_eq!(normalize_remote(&unalias("deploy@work:a/b", config)).as_deref(), Some("https://work/a/b"));
        // Only plain names reach ssh.
        assert_eq!(ssh_hostname("git", "-oProxyCommand=x"), None);
        assert_eq!(ssh_hostname("-oProxyCommand=x", "work"), None);
        assert_eq!(ssh_hostname("", "a b"), None);
    }

    #[test]
    fn a_github_clone_is_keyed_as_the_cloud_keys_its_repository() {
        // Catches: the repository key drifting from the one the account service computes
        // to show a person's local critiques on their team's repository (pristine
        // src/app-rpc/views/local-critiques.ts `cliRepoKey`, pinned to the same hex).
        // The key a clone gets is the one critique uploads send: `critique_repo` on a real repository.
        let dir = std::env::temp_dir().join(format!("impeccable-health-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| assert!(Command::new("git").args(["-c", "core.fsmonitor=false", "-C"]).arg(&dir).args(args).output().unwrap().status.success());
        git(&["init", "-q"]);
        for raw in ["git@github.com:crit-co/web.git", "https://github.com/crit-co/web", "https://github.com/Crit-Co/Web.git"] {
            git(&["config", "remote.origin.url", raw]);
            // `critique_repo` gives git 150 ms a call; a loaded machine gets a few tries.
            let key = (0..5).find_map(|_| critique_repo(&dir.to_string_lossy(), &std::collections::HashMap::new())).map(|(key, _)| key);
            assert_eq!(key.as_deref(), Some("589c2f960e539d4adf1f5100f4b185bf4e5f972a8f9ee47b948ad732d788f7e6"), "{raw}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repo_key_matches_with_and_without_dot_git_suffix() {
        // Catches (REN-3029): a clone with `.git` and one without hashing to different
        // `Impeccable-Project` keys so the service can't match the repository's workspace.
        assert_eq!(
            normalize_remote("https://github.com/acme/crewline.git").as_deref(),
            Some("https://github.com/acme/crewline")
        );
        assert_eq!(
            normalize_remote("https://github.com/acme/crewline.git"),
            normalize_remote("https://github.com/acme/crewline")
        );
        let dir = std::env::temp_dir().join(format!("impeccable-health-dotgit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            assert!(Command::new("git").args(["-c", "core.fsmonitor=false", "-C"]).arg(&dir).args(args).output().unwrap().status.success());
        };
        git(&["init", "-q"]);
        let env = std::collections::HashMap::from([(
            "IMPECCABLE_TEST_GIT_DEADLINE_MS".to_string(),
            "15000".to_string(),
        )]);
        let key_for = |raw: &str| {
            git(&["config", "remote.origin.url", raw]);
            (0..5)
                .find_map(|_| repo_key(&dir.to_string_lossy(), &env))
                .map(|(key, _)| key)
                .expect("repo_key")
        };
        let with_git = key_for("https://github.com/acme/crewline.git");
        let without_git = key_for("https://github.com/acme/crewline");
        assert_eq!(with_git, without_git);
        assert_eq!(with_git.len(), 64);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_body_keeps_to_the_services_rules() {
        // Catches: a body the service refuses (sums, advisory in fingerprints, a stray field) or one that carries a path or snippet.
        let s = scan(vec![
            ("side-tab", "/w/repo/src/a.tsx", "border-left:  4px", false),
            ("side-tab", "/w/repo/src/a.tsx", "border-left: 4px", false),
            ("low-contrast", "/w/repo/src/b.tsx", "color: #777", false),
            ("dark-glow", "/w/repo/src/b.tsx", "glow", true),
        ]);
        let body = payload(&s, &repo(), "00000000-0000-4000-8000-000000000000", 1).unwrap();
        let keys: Vec<&str> = body.as_object().unwrap().keys().map(String::as_str).collect();
        for k in &keys {
            assert!(
                [
                    "version", "scanId", "repoKey", "streamKey", "scannedAt", "coverage",
                    "rulesetId", "fingerprintVersion", "engineVersion", "filesScanned",
                    "findings", "advisory", "rules", "fingerprints", "truncated", "label"
                ]
                .contains(k),
                "{k}"
            );
        }
        assert_eq!((body["findings"].as_u64(), body["advisory"].as_u64()), (Some(3), Some(1)));
        assert_eq!(body["rules"]["side-tab"], json!({ "findings": 2, "advisory": 0 }));
        assert_eq!(body["rules"]["dark-glow"], json!({ "findings": 0, "advisory": 1 }));
        // The two side-tab snippets differ only in spacing: one fingerprint, counted twice.
        let prints = body["fingerprints"].as_object().unwrap();
        assert_eq!(prints.len(), 2);
        assert_eq!(prints.values().map(|v| v.as_u64().unwrap()).sum::<u64>(), 3);
        assert!(prints.keys().all(|k| k.len() == 32));
        assert!(body.get("truncated").is_none());
        assert_eq!(body["scannedAt"], "2026-11-06T21:20:00.000Z");
        let text = body.to_string();
        assert!(!text.contains("src/") && !text.contains("border") && !text.contains("#777"), "{text}");
    }

    #[test]
    fn a_scan_too_big_to_fingerprint_is_sent_truncated() {
        // Catches: a 413 (or a refused body) for a large repo instead of its counts.
        let files: Vec<String> = (0..MAX_FINGERPRINTS + 1).map(|i| format!("/w/repo/f{i}.css")).collect();
        let s = scan(files.iter().map(|f| ("side-tab", f.as_str(), "x", false)).collect());
        let body = payload(&s, &repo(), "00000000-0000-4000-8000-000000000000", 1).unwrap();
        assert_eq!(body["fingerprints"], Value::Null);
        assert_eq!(body["truncated"], true);
        assert_eq!(body["findings"].as_u64(), Some(MAX_FINGERPRINTS as u64 + 1));
    }

    #[test]
    fn a_rule_id_the_service_would_refuse_sends_nothing() {
        // Catches: one odd pack rule id turning every upload into a 400.
        let s = scan(vec![("Pack.Rule", "/w/repo/a.css", "x", false)]);
        assert!(payload(&s, &repo(), "00000000-0000-4000-8000-000000000000", 1).is_none());
        let mut s = scan(vec![]);
        s.engine_version = "0.1.19+engine.x/y".into();
        assert!(payload(&s, &repo(), "00000000-0000-4000-8000-000000000000", 1).is_none());
    }

    #[test]
    fn the_fingerprint_reads_the_path_from_the_repo_root() {
        // Catches: `detect .` and `detect /abs/repo` (or Windows separators) giving the same finding different fingerprints.
        let hit = |file: &str| Hit { rule: "r".into(), file: file.into(), snippet: "s".into(), advisory: false };
        let a = fingerprint("/w/repo", &hit("/w/repo/src/a.css"));
        assert_eq!(a, fingerprint("/w/repo/", &hit("/w/repo/src/a.css")));
        assert_eq!(a, fingerprint("C:\\w\\repo", &hit("C:\\w\\repo\\src\\a.css")));
        assert_ne!(a, fingerprint("/w/repo", &hit("/w/repo/src/b.css")));
    }

    #[test]
    fn recording_the_notice_never_undoes_an_off_saved_meanwhile() {
        // Catches (review F3): a scan that read "on" writing its notice over an `off` (or `forget`) saved during the scan.
        let home = std::env::temp_dir().join(format!("impeccable-health-local-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let env = std::collections::HashMap::from([(
            "IMPECCABLE_HOME".to_string(),
            home.to_string_lossy().into_owned(),
        )]);
        let seen_by_scan = Local::read(&env).unwrap();
        assert!(seen_by_scan.sync());
        Local::update(&env, |l| l.sync = Some(false)).unwrap(); // `health off` meanwhile
        Local::update(&env, |l| l.noticed = Some("https://issuer 7".into())).unwrap(); // the scan's notice
        let now = Local::read(&env).unwrap();
        assert_eq!((now.sync, now.noticed.as_deref()), (Some(false), Some("https://issuer 7")));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn an_update_waits_for_one_in_progress_in_another_process() {
        // Catches (review, Greptile P1 on #1343): a scan's notice reading "on", an `off` saving
        // meanwhile, then the notice writing its stale state over it, so uploads resume.
        let home = std::env::temp_dir().join(format!("impeccable-health-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let env = std::collections::HashMap::from([(
            "IMPECCABLE_HOME".to_string(),
            home.to_string_lossy().into_owned(),
        )]);
        // Another process is mid-update: it holds the lock.
        let held = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(home.join("health.json.lock"))
            .unwrap();
        held.lock().unwrap();
        let scan = {
            let env = env.clone();
            std::thread::spawn(move || Local::update(&env, |l| l.noticed = Some("https://issuer 7".into())))
        };
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!home.join("health.json").exists(), "the notice wrote while another update held the lock");
        // The other process saves `off`, then lets go.
        crate::store::write_private(&home.join("health.json"), br#"{"sync":false}"#).unwrap();
        drop(held);
        scan.join().unwrap().unwrap();
        let now = Local::read(&env).unwrap();
        assert_eq!((now.sync, now.noticed.as_deref()), (Some(false), Some("https://issuer 7")));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn labels_and_versions_follow_the_services_rules() {
        assert_eq!(label(" impeccable ").as_deref(), Some("impeccable"));
        assert_eq!(label("me@host"), None);
        assert_eq!(label("repo\\secret"), None);
        assert_eq!(label("\tname"), None);
        assert_eq!(label("a\u{E0001}b"), None);
        assert_eq!(label("a\u{200B}b"), None);
        // The service refuses a backslash anywhere (pristine#4721), so it is never sent.
        assert_eq!(label("acme\\site"), None);
        assert_eq!(label(&"x".repeat(101)), None);
        // A remote names the repository by its own name, never its host or owner.
        assert_eq!(repo_label("https://github.com/acme/site-repo").as_deref(), Some("site-repo"));
        assert_eq!(repo_label("https://gitlab.com/group/sub/tool").as_deref(), Some("tool"));
        assert_eq!(repo_label("https://github.com"), None);
        assert!(semver("0.1.19") && semver("1.0.0-rc.1+b5") && !semver("0.1") && !semver("01.0.0"));
        let id = scan_id();
        assert!(id.len() == 36 && &id[14..15] == "4", "{id}");
    }

    #[test]
    fn a_racing_first_scan_takes_the_id_already_saved() {
        // Catches (review, Greptile): two first scans of a repo without a remote each keeping their own id.
        let dir = std::env::temp_dir().join(format!("impeccable-health-id-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("repo");
        let first = "a".repeat(32);
        assert_eq!(publish_id(&file, &first).as_deref(), Some(first.as_str()));
        assert_eq!(publish_id(&file, &"b".repeat(32)).as_deref(), Some(first.as_str()));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no staged file left behind");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// Internal renewal-only entry point. It never receives file contents.
pub fn run_design_refresh(args: &[String], io: &mut Io) -> i32 {
    design::run_refresh(args, io)
}

#[cfg(test)]
mod taste_notice_tests {
    use super::*;
    use crate::test_fake::{browser, Fake};

    #[test]
    fn foreground_scan_notices_an_old_taste_grant_once_and_honors_quiet() {
        let fake = Fake::start();
        {
            let mut knobs = fake.knobs.lock().unwrap();
            knobs.health = true;
            knobs.foundations = true;
        }
        let env = fake.env("taste-foreground-notice");
        crate::login(&env, &mut |url| browser(url), Duration::from_secs(10)).unwrap();
        let account = Account::from_env(&env).unwrap();
        crate::uploads::seed(&account, &crate::uploads::Kind::ALL);
        let root = account.home.join("repo");
        std::fs::create_dir_all(&root).unwrap();
        assert!(Command::new("git").arg("init").arg(&root).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap().success());
        // Only the fake issuer changes its advertised scopes after sign-in.
        fake.knobs.lock().unwrap().taste = true;
        let scan = Scan {
            foundations: Default::default(), root: root.to_string_lossy().into_owned(),
            files_scanned: 1, hits: vec![], ruleset: vec![], engine_version: "1.2.3".into(),
            started: SystemTime::now(),
        };
        let (mut io, cap) = Io::captured("", root, env);
        after_scan(&mut io, &scan, true);
        assert!(cap.stderr.borrow().is_empty());
        after_scan(&mut io, &scan, false);
        after_scan(&mut io, &scan, false);
        let output = String::from_utf8(cap.stderr.borrow().clone()).unwrap();
        assert_eq!(output.matches("needs a fresh sign-in").count(), 1, "{output}");
        std::fs::remove_dir_all(account.home).unwrap();
    }
}

#[cfg(test)]
mod repo_identity_tests {
    use super::*;

    #[test]
    fn a_timed_out_remote_sends_no_key_and_a_missing_one_keeps_the_local_id() {
        // Catches: a slow `git config` read under load fell back to the local id, so one
        // repo was reported as another project.
        let home = std::env::temp_dir().join(format!("impeccable-repo-identity-{}", std::process::id()));
        let top = home.join("repo");
        std::fs::create_dir_all(&top).unwrap();
        let env: std::collections::HashMap<String, String> =
            [("IMPECCABLE_HOME".to_string(), home.join(".impeccable").display().to_string())].into();
        let top = top.to_string_lossy().into_owned();
        assert_eq!(repo_identity(&top, Err(()), &env), None);
        let local = repo_identity(&top, Ok(None), &env).expect("local id");
        // No remote: named after its folder (Paul, REN-2028).
        assert_eq!(local.1.as_deref(), Some("repo"));
        // A remote that is a local path is still a remote: no name, never the folder's.
        for path in ["/srv/repos/site.git", "file:///srv/repos/site.git"] {
            assert_eq!(repo_identity(&top, Ok(Some(path.into())), &env).expect("local id").1, None, "{path}");
        }
        assert_eq!(repo_identity(&top, Ok(None), &env), Some(local.clone()), "the local id is kept");
        let remote = repo_identity(&top, Ok(Some("git@github.com:ada/pristine.git".into())), &env).unwrap();
        assert_ne!(remote.0, local.0);
        assert!(remote.1.is_some());
        std::fs::remove_dir_all(home).unwrap();
    }
}
