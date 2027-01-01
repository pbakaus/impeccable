//! Uploads of newly saved critique reports. No retries or hook integration.
use crate::config::{impeccable_home, Account};
use crate::http::Client;
use crate::session::{Session, SessionError};
use impeccable_common::Io;
use impeccable_context::critique_storage::SavedReport;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub const CRITIQUE_SYNC_DEFAULT_ON: bool = true;

pub(crate) fn enabled(io: &Io) -> bool {
    let Some(home) = impeccable_home(&io.env) else {
        return false;
    };
    match std::fs::read(home.join("critiques.json")) {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v.get("sync").and_then(Value::as_bool))
            .unwrap_or(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => CRITIQUE_SYNC_DEFAULT_ON,
        Err(_) => false,
    }
}

/// Uses only saved metadata. Missing heuristic detail stays null, never inferred from prose.
/// What a saved report is: a critique (ten heuristics out of 40) or an audit
/// (five dimensions out of 20, none n/a, no heuristics). The cloud keeps
/// both in the person's critique history and marks audits.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Report {
    Critique,
    Audit,
}

/// Uses only saved metadata. Missing heuristic detail stays null, never inferred from prose.
/// The pull request the agent says it checked out (meta `pr`), when it gave one
/// (REN-2377). A number or its digits; anything else is left out.
fn pull_number(meta: &serde_json::Map<String, Value>) -> Option<u64> {
    let n = match meta.get("pr")? {
        Value::Number(n) => n.as_u64()?,
        Value::String(s) => s.trim().trim_start_matches('#').parse().ok()?,
        _ => return None,
    };
    (1..=i32::MAX as u64).contains(&n).then_some(n)
}

/// All ten heuristic rows the cloud takes, n/a ones as null, or null when the
/// agent's scores miss an applicable heuristic or don't add up to the total:
/// the panel is optional, and a partial one would cost the whole upload.
fn heuristic_rows(scored: Option<&Value>, na: &[u64], total: u64) -> Value {
    let scored = scored.and_then(Value::as_array).cloned().unwrap_or_default();
    let score = |n: u64| {
        scored.iter().find(|r| r["n"].as_u64() == Some(n)).and_then(|r| r["score"].as_u64())
    };
    let rows: Option<Vec<Value>> = (1..=10u64)
        .map(|n| match (na.contains(&n), score(n)) {
            (true, None) => Some(json!({ "n": n, "score": null })),
            (false, Some(s)) => Some(json!({ "n": n, "score": s })),
            _ => None,
        })
        .collect();
    match rows {
        Some(rows) if rows.iter().filter_map(|r| r["score"].as_u64()).sum::<u64>() == total => {
            Value::Array(rows)
        }
        _ => Value::Null,
    }
}

fn payload(snapshot: &SavedReport, report: Report, id: Option<String>) -> Option<Value> {
    let mut metadata = snapshot.meta.clone();
    impeccable_context::critique_storage::clean_report_metadata(&mut metadata);
    let m = &metadata;
    let total = m.get("total_score")?.as_u64()?;
    let max = m.get("max_score")?.as_u64()?;
    // The storage parser reads a single N/A index as a number, a list as text.
    if report == Report::Audit && (max != 20 || m.get("na_heuristics").is_some()) {
        return None;
    }
    // The storage parser reads a single N/A index as a number, a list as text.
    let na: Vec<u64> = match m.get("na_heuristics").unwrap_or(&Value::String(String::new())) {
        Value::Number(n) => vec![n.as_u64()?],
        Value::String(s) if s.is_empty() => vec![],
        Value::String(s) => s
            .split(',')
            .map(|s| s.trim().parse().ok())
            .collect::<Option<_>>()?,
        _ => return None,
    };
    let unique: std::collections::HashSet<_> = na.iter().collect();
    if na.len() > 9
        || unique.len() != na.len()
        || na.iter().any(|n| !(1..=10).contains(n))
        || (report == Report::Critique && max != 4 * (10 - na.len() as u64))
        || total > max
    {
        return None;
    }
    let count = |k| m.get(k).and_then(Value::as_u64).filter(|n| *n <= 100);
    let p0 = count("p0_count")?;
    let p1 = count("p1_count")?;
    let body = &snapshot.body;
    if body.trim().is_empty() || body.len() > 64 * 1024 || body.contains('\0') {
        return None;
    }
    let target = m.get("target")?.as_str()?;
    if target.trim().is_empty()
        || target.chars().count() > 200
        || target.chars().any(char::is_control)
    {
        return None;
    }
    // The id a begun run's page is waiting for, else a fresh one.
    let id = match id {
        Some(id) => id,
        None => crate::critique_run::new_id()?,
    };
    let stamp = m.get("timestamp")?.as_str()?;
    if stamp.len() != 20 || !stamp.is_ascii() {
        return None;
    }
    let created_at = format!("{}:{}:{}Z", &stamp[..13], &stamp[14..16], &stamp[17..19]);
    let mut out = json!({
        "version": 1, "critiqueId": id, "createdAt": created_at,
        "target": target, "score": { "total": total, "max": max }, "na": na,
        "heuristics": if report == Report::Critique { heuristic_rows(m.get("heuristics"), &na, total) } else { Value::Null }, "counts": { "p0": p0, "p1": p1, "p2": count("p2_count"), "p3": count("p3_count") },
        "body": body
    });
    if let Some(title) = m.get("title") {
        out["title"] = title.clone();
    }
    // Only an audit names its kind: a critique's upload stays as every server so far reads it.
    if report == Report::Audit {
        out["kind"] = "audit".into();
    }
    Some(out)
}

/// One line on stdout, where the person's agent reads it, after a saved
/// critique (journey 3): where it went, why it didn't, or once a day per
/// project while signed out, how to keep its history. Nothing when sync is off,
/// in CI, or with `--json`/`--quiet`/`--github`. Telemetry opt-outs get a daily explanation.
pub fn after_save(io: &mut Io, snapshot: &SavedReport, report: Report, quiet: bool) {
    // Quiet saves still upload; they only say nothing, and spend no once-only line.
    if let Some(line) = upload(io, snapshot, report, quiet).filter(|_| !quiet) {
        io.out(&line);
    }
}

/// The closing words of a line about a sign-in that can't save.
pub(crate) fn relogin(env: &std::collections::HashMap<String, String>) -> String {
    format!("sign in again with {}", crate::next_step::login_command(env))
}

fn not_saved(reason: impl std::fmt::Display) -> Option<String> {
    Some(format!("Not saved to Impeccable: {reason}\n"))
}

/// The project a saved report belongs to: `<root>/.impeccable/critique/<file>`.
fn project_root(snapshot: &SavedReport) -> Option<&std::path::Path> {
    std::path::Path::new(&snapshot.path)
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
}

fn daily_nudge(account: &Account, root: Option<&std::path::Path>, kind: &str, line: String) -> Option<String> {
    use sha2::{Digest, Sha256};
    let project = root.map(|r| r.to_string_lossy().into_owned()).unwrap_or_default();
    let digest = Sha256::digest(project.as_bytes());
    let key: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    let today = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0);
    let marker = |day: u64| account.dir().join(format!("critique-{kind}-nudge-{key}-{day}"));
    let _ = crate::store::private_dir(&account.dir());
    // Creating today's marker is the claim, so parallel saves print the line once.
    match std::fs::OpenOptions::new().write(true).create_new(true).open(marker(today)) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return None,
        // A marker that can't be written never hides the line; it can only repeat it.
        _ => {}
    }
    let _ = std::fs::remove_file(marker(today.saturating_sub(1)));
    Some(line)
}

/// Explain the effective opt-out at most once per project per day.
pub fn opt_out_nudge(io: &Io, root: &std::path::Path) -> Option<String> {
    let reason = impeccable_context::telemetry::opt_out_reason(&io.env, &root.to_string_lossy())
        .or_else(|| impeccable_context::telemetry::opt_out_reason(&io.env, &io.cwd.to_string_lossy()))?;
    let account = Account::from_env(&io.env).ok()?;
    let step = if reason.starts_with("DO_NOT_TRACK") { "Unset DO_NOT_TRACK" }
        else if reason.starts_with("IMPECCABLE_NO_TELEMETRY") { "Unset IMPECCABLE_NO_TELEMETRY" }
        else { "Set telemetry to true in that file" };
    let target = root.to_string_lossy().into_owned();
    let boundary = impeccable_context::context::find_git_boundary_root(&target, &io.env)
        .unwrap_or_else(|| target.clone());
    let project = impeccable_context::context::resolve_project_root(
        &boundary,
        &impeccable_context::target_args::TargetOptions { target_path: Some(target) },
        &io.env,
    );
    daily_nudge(&account, Some(std::path::Path::new(&project)), "telemetry", format!("Not saved to Impeccable: {reason}. {step} to enable saving.\n"))
}

/// Why an upload stopped before an answer. Each caller words its own line.
#[derive(Debug)]
pub(crate) enum Stop {
    /// Sync off, CI, or a sign-in the service would not widen: say nothing.
    Silent,
    OptOut,
    SignedOut,
    NoAccount(String),
    Slow,
    Unreadable,
    Expired,
    Switched,
    Busy,
    /// Codex's sandbox kept the sign-in from being read or renewed.
    Codex,
    /// This sign-in lacks `critiques:write` and signing in again would grant it.
    NoScope,
}

/// The opt-outs and the sign-in an upload needs before it builds a body:
/// sync on, not CI, no telemetry opt-out (here or at `root`), signed in.
pub(crate) fn ready(io: &Io, root: Option<&std::path::Path>) -> Result<(Account, crate::store::State), Stop> {
    if !enabled(io)
        || io.env.get("CI").is_some_and(|v| !v.is_empty())
    {
        return Err(Stop::Silent);
    }
    if impeccable_context::telemetry::opt_out_reason(&io.env, &io.cwd.to_string_lossy()).is_some() {
        return Err(Stop::OptOut);
    }
    let account = Account::from_env(&io.env).map_err(Stop::NoAccount)?;
    // Also honor an opt-out at the project root.
    if root.is_some_and(|root| {
        impeccable_context::telemetry::opt_out_reason(&io.env, &root.to_string_lossy()).is_some()
    }) {
        return Err(Stop::OptOut);
    }
    match crate::store::Store::new(&account).state().filter(|s| s.signed_in) {
        Some(state) => Ok((account, state)),
        None => Err(Stop::SignedOut),
    }
}

/// The sign-in as it stands after a Settings sync. The sync may renew a subjectless sign-in to
/// learn its subject, so a snapshot taken before it would no longer match the session and the
/// save would stop as switched. Anything else that moved still stops it.
pub(crate) fn after_sync(
    (account, before): (Account, crate::store::State),
) -> Result<(Account, crate::store::State), Stop> {
    match crate::store::Store::new(&account).state().filter(|s| s.signed_in) {
        Some(now) if same_sign_in_after_sync(&before, &now) => Ok((account, now)),
        _ => Err(Stop::Switched),
    }
}

/// One sign-in, renewed at most: same login, issuer and sign-out lineage, a generation that never
/// went back, and a subject that stayed put or was first learned.
fn same_sign_in_after_sync(before: &crate::store::State, now: &crate::store::State) -> bool {
    now.signed_in
        && now.login == before.login
        && now.issuer == before.issuer
        && now.signed_out_at == before.signed_out_at
        && now.generation >= before.generation
        && (now.subject == before.subject || before.subject.is_none())
}

/// OAuth metadata boolean controlling whether CLI critique and critique-frame uploads are enabled.
/// Missing, false, offline, or unreadable metadata all fail closed (local-only, silent).
pub(crate) const CRITIQUE_UPLOADS_FIELD: &str = "impeccable_critique_uploads";
const UPLOADS_OFFERED_FILE: &str = "critique-uploads-offered";
/// Cache valid metadata answers for 5 minutes so flipping the flag takes effect promptly without a release.
const UPLOADS_OFFERED_TTL: u64 = 300;
/// Cache failed/timed-out reads for 1 minute so offline saves stay fast while recovering quickly.
const UPLOADS_OFFERED_FAILED_TTL: u64 = 60;
const UPLOADS_OFFERED_DEADLINE: Duration = Duration::from_secs(2);

pub(crate) fn keep_uploads_offered(account: &Account, offered: bool, ok: bool) {
    let dir = account.dir();
    if crate::store::private_dir(&dir).is_ok() {
        let ttl = if ok { UPLOADS_OFFERED_TTL } else { UPLOADS_OFFERED_FAILED_TTL };
        let until = crate::session::now().saturating_add(ttl);
        let line = format!("{} {until}\n", u8::from(offered));
        let _ = crate::store::write_private(&dir.join(UPLOADS_OFFERED_FILE), line.as_bytes());
    }
}

fn cached_uploads_offered(account: &Account) -> Option<bool> {
    let bytes = crate::store::read_private(&account.dir().join(UPLOADS_OFFERED_FILE)).ok()??;
    let s = std::str::from_utf8(&bytes).ok()?;
    let (flag, until) = s.trim().split_once(' ')?;
    let until = until.parse::<u64>().ok()?;
    let now = crate::session::now();
    // Guard against far-future corrupt timestamps as well as expired entries.
    if now >= until || until.saturating_sub(now) > UPLOADS_OFFERED_TTL.saturating_add(60) {
        return None;
    }
    match flag {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// Whether the account service currently enables CLI critique (and critique-frame) uploads via
/// `impeccable_critique_uploads: true` in `/.well-known/oauth-authorization-server`.
/// Cached per issuer for 5 minutes; missing, false, wrong issuer, offline, or error fails closed.
pub fn uploads_offered_for(account: &Account) -> bool {
    if let Some(offered) = cached_uploads_offered(account) {
        return offered;
    }
    let worker_account = account.clone();
    let url = format!("{}/.well-known/oauth-authorization-server", account.issuer);
    let fetched = crate::session::read_within(UPLOADS_OFFERED_DEADLINE, move || {
        Client::with_deadline(&worker_account, UPLOADS_OFFERED_DEADLINE)
            .get_json(&url, None)
            .ok()
    })
    .flatten();
    let (offered, ok) = match fetched {
        Some(doc) => {
            let valid = doc.get("issuer").and_then(Value::as_str) == Some(account.issuer.as_str())
                && doc.get(CRITIQUE_UPLOADS_FIELD) == Some(&Value::Bool(true));
            (valid, true)
        }
        None => (false, false),
    };
    keep_uploads_offered(account, offered, ok);
    offered
}

/// Total time budget for uploading one saved critique report (including up to one retry on a
/// transient timeout or 5xx answer).
const UPLOAD_BUDGET: Duration = Duration::from_secs(10);
/// Maximum wait for one HTTP upload attempt so a first timeout still leaves budget for the retry.
const UPLOAD_ATTEMPT_CAP: Duration = Duration::from_secs(5);
/// Wait for `critiques off` / `critiques forget` (and upload consent opt-outs) to acquire the
/// admission lock: strictly longer than `UPLOAD_ATTEMPT_CAP` so an in-flight stalled attempt
/// finishes and drops the lock before any retry can start.
pub(crate) const ADMISSION_OFF_WAIT: Duration = Duration::from_secs(6);
/// Short pause before retrying a transient upload failure.
const UPLOAD_RETRY_BACKOFF: Duration = Duration::from_millis(250);

fn is_transient_upload_error(err: &crate::http::ApiError) -> bool {
    matches!(
        err,
        crate::http::ApiError::Network(_)
            | crate::http::ApiError::Status {
                status: 500..=599,
                ..
            }
    )
}

/// Posts `body` to `path` on the account service within `UPLOAD_BUDGET` of
/// `started`, the way every critique-scoped upload does: a readable session
/// with `critiques:write`, renewed if it expired, the same sign-in it started
/// with, and the upload lock. Retries once on a transient timeout or 5xx
/// answer, re-checking consent under the lock before the retry. `quiet` keeps
/// the shared scope notice owed.
pub(crate) fn send(
    io: &mut Io,
    started: Instant,
    (account, state): &(Account, crate::store::State),
    path: &str,
    kind: crate::uploads::Kind,
    body: Value,
    quiet: bool,
) -> Result<(Result<Value, crate::http::ApiError>, u64), Stop> {
    // Ten seconds across up to two attempts; a test that lifts git's deadline on a
    // loaded runner lifts this with it, as design.rs does (REN-2190).
    let budget = crate::repo::test_git_deadline()
        .map_or(UPLOAD_BUDGET, |git| git.max(UPLOAD_BUDGET));
    // Keep local session lock reads and token renewals tightly bounded so a busy
    // lifecycle lock or hung token endpoint still returns promptly.
    let local_budget = crate::repo::test_git_deadline()
        .map_or(Duration::from_secs(2), |git| git.max(Duration::from_secs(2)));
    let left = || {
        budget
            .checked_sub(started.elapsed())
            .filter(|d| !d.is_zero())
    };
    let wait = left().ok_or(Stop::Slow)?.min(local_budget);
    let or_codex = |stop, env| if crate::codex::blocks(env) { Stop::Codex } else { stop };
    let session = Session::load_for_upload(&account, wait).ok_or_else(|| or_codex(Stop::Unreadable, &io.env))?;
    let has_scope =
        |s: &crate::store::State| s.scopes.iter().any(|s| s == crate::oauth::CRITIQUES_SCOPE);
    // A service that does not take critiques at all has nothing to sign in for.
    // The answer is kept per sign-in, so a stale sign-in costs one metadata read, not one per save.
    let offered_mark = account
        .dir()
        .join(format!("critique-scope-offered-{}", state.login));
    let missing_scope = |io: &Io| {
        let offered = crate::store::read_private(&offered_mark)
            .ok()
            .flatten()
            .is_some()
            || (crate::stale_grant::offers(
                &account,
                crate::oauth::CRITIQUES_SCOPE,
                left().unwrap_or_default().min(local_budget),
            ) && {
                let _ = crate::store::write_private(&offered_mark, b"offered");
                true
            });
        let say = offered && enabled(io);
        // A quiet save prints nothing, so the shared notice stays owed.
        if say && !quiet {
            crate::stale_grant::mark_shown(&account, state.login);
        }
        if say { Stop::NoScope } else { Stop::Silent }
    };
    if !has_scope(&state) {
        return Err(missing_scope(io));
    }
    let session = if session.existing_access_token().is_none() {
        let renew_start = Instant::now();
        match crate::session::renew_for_upload(
            io,
            &account,
            renew_start,
            local_budget,
            "critiques-refresh",
        ) {
            Some(fresh) => fresh,
            // Out of time, the refresh carries on and may still succeed.
            None if renew_start.elapsed() >= local_budget || left().is_none() => {
                return Err(or_codex(Stop::Slow, &io.env));
            }
            None => return Err(or_codex(Stop::Expired, &io.env)),
        }
    } else {
        session
    };
    if !session.matches_upload(&state) {
        return Err(Stop::Switched);
    }
    let token = session.existing_access_token().ok_or_else(|| or_codex(Stop::Expired, &io.env))?;
    let url = format!("{}{path}", account.issuer);
    for attempt in 0..2 {
        // Re-check the server-controlled critique-uploads gate before every attempt (including
        // retries) before taking the admission lock so a flag flip off stops any retry cleanly
        // without holding `critiques.lock` across a metadata fetch.
        if kind == crate::uploads::Kind::Critiques && !uploads_offered_for(account) {
            return Err(Stop::Silent);
        }
        let Ok(_admission) =
            crate::store::Store::critique_lock_for(&account.home, Duration::ZERO)
        else {
            return Err(if crate::codex::home_denied(&io.env, "critiques.lock") { Stop::Codex } else { Stop::Busy });
        };
        // Under the lock turning critiques off waits for, so a save never starts after it returns.
        if !enabled(io)
            || !crate::uploads::allowed_for_state(io, kind, None, &session.state)
            || (kind == crate::uploads::Kind::Critiques
                && cached_uploads_offered(account) == Some(false))
        {
            return Err(Stop::Silent);
        }
        if !has_scope(&session.state) {
            return Err(missing_scope(io));
        }
        let wait = left().ok_or(Stop::Slow)?.min(UPLOAD_ATTEMPT_CAP);
        let answer = Client::with_deadline(&account, wait).post_json(&url, token, body.clone());
        drop(_admission);
        if attempt == 0 {
            if let Err(ref err) = answer {
                if is_transient_upload_error(err) {
                    if let Some(rem) = left() {
                        let pause = UPLOAD_RETRY_BACKOFF.min(rem);
                        if !pause.is_zero() {
                            std::thread::sleep(pause);
                        }
                        if left().is_some() {
                            continue;
                        }
                    }
                }
            }
        }
        return Ok((answer, session.state.login));
    }
    Err(Stop::Slow)
}

fn frame_marks_path(account: &Account, critique_id: &str) -> std::path::PathBuf {
    account.dir().join(format!("frame-marks-{critique_id}.json"))
}

/// The marks a saved critique left for its screenshot worker, read once: the file is removed
/// whether or not the worker goes on to capture. `None` when there are none.
pub fn take_frame_marks(account: &Account, critique_id: &str) -> Option<String> {
    // The worker's own id rule: 36 hex digits and dashes, so the name can't leave the folder.
    if critique_id.len() != 36 || !critique_id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
        return None;
    }
    let path = frame_marks_path(account, critique_id);
    let bytes = crate::store::read_private(&path).ok().flatten();
    let _ = std::fs::remove_file(&path);
    String::from_utf8(bytes?).ok()
}

/// The saved report's `marks` for the screenshot worker, as JSON: only ids of this kind of
/// report (`F` for a critique, which must also appear in its text; `A` for an audit, keyed by
/// order), with selectors the storage step already checked. `{}` when there are none.
fn marks_arg(snapshot: &SavedReport, report: Report) -> String {
    let parsed = snapshot
        .meta
        .get("marks")
        .and_then(Value::as_str)
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .unwrap_or(Value::Null);
    let letter = match report {
        Report::Critique => 'F',
        Report::Audit => 'A',
    };
    let named = |id: &str| {
        report == Report::Audit
            || snapshot.body.match_indices(id).any(|(at, _)| {
                let before = snapshot.body[..at].chars().next_back();
                let after = snapshot.body[at + id.len()..].chars().next();
                !before.is_some_and(|c| c.is_ascii_alphanumeric())
                    && !after.is_some_and(|c| c.is_ascii_alphanumeric())
            })
    };
    let marks: serde_json::Map<String, Value> = impeccable_context::critique_storage::clean_marks(&parsed)
        .into_iter()
        .filter(|(id, _)| id.starts_with(letter) && named(id))
        .collect();
    Value::Object(marks).to_string()
}

fn upload(io: &mut Io, snapshot: &SavedReport, report: Report, quiet: bool) -> Option<String> {
    let root = project_root(snapshot);
    const SLOW: &str = "Impeccable took too long to answer; the report is saved locally. Run it again to save it.";
    let relogin = relogin(&io.env);
    let stopped = |stop: Stop| match stop {
        Stop::Silent => None,
        Stop::OptOut => None,
        // Signed out, a saved report is whole as it is: nothing about Pro or an account (REN-3177).
        Stop::SignedOut => None,
        Stop::NoAccount(e) => not_saved(e),
        Stop::Slow => not_saved(SLOW),
        Stop::Unreadable => not_saved(format!("your sign-in couldn't be read; {relogin}")),
        Stop::Expired => not_saved(format!("your sign-in expired; {relogin}")),
        Stop::Switched => not_saved("you signed in or out while it was saving; save the critique again"),
        Stop::Codex => not_saved(crate::codex::BLOCKED_LINE),
        Stop::Busy => not_saved("another critique was uploading; save this one again to upload it"),
        Stop::NoScope => {
            Some(format!("Not saved to Impeccable: this sign-in can't save critiques; {relogin}\n"))
        }
    };
    let signed_in = match ready(io, root) {
        Ok(signed_in) => signed_in,
        Err(Stop::OptOut) if !quiet => {
            // Only mention enabling saving when uploads are already known to be offered for this
            // issuer; opted-out runs never hit the network.
            let offered = Account::from_env(&io.env)
                .ok()
                .and_then(|a| cached_uploads_offered(&a))
                == Some(true);
            return if offered {
                opt_out_nudge(io, root.unwrap_or(&io.cwd))
            } else {
                None
            };
        }
        Err(stop) => return stopped(stop),
    };
    // Server-controlled kill switch: when `impeccable_critique_uploads` is off, missing, or
    // unreachable, keep the critique local silently with zero upload/sync requests and no prompts.
    if !uploads_offered_for(&signed_in.0) {
        return None;
    }
    // Sync Settings non-interactively; never prompt on stdin (coding agents run in a PTY
    // where reading stdin hangs indefinitely). When uploads are off, keep the local report
    // and report one plain honest line on stdout.
    crate::uploads::sync_from_server_for_upload(
        io,
        &signed_in.0,
        root,
        Duration::from_secs(2),
    );
    let signed_in = match after_sync(signed_in) {
        Ok(signed_in) => signed_in,
        Err(stop) => return stopped(stop),
    };
    if crate::uploads::needs_fresh_sign_in(&signed_in.0) {
        return not_saved(crate::uploads::sign_in_again(&io.env));
    }
    if crate::uploads::subjectless(&signed_in.0) {
        if crate::codex::blocks(&io.env) {
            return not_saved(crate::codex::BLOCKED_LINE);
        }
        // The renewal that learns the subject timed out (it carries on) or failed (no marker is
        // set, so the next save tries again). Either way, saving again is the step.
        return not_saved("your sign-in couldn't be renewed in time; save the critique again to retry");
    }
    if !crate::uploads::allowed(io, crate::uploads::Kind::Critiques, root) {
        let on_cmd = crate::next_step::command(&io.env, "critiques on");
        let where_to = crate::uploads::settings_destination(&signed_in.0);
        return not_saved(format!(
            "critique uploads are off; the report is saved locally. Run {on_cmd} or turn on critique uploads in {where_to} to sync reports to your account."
        ));
    }
    // Start the upload budget after Settings sync finishes.
    let started = Instant::now();
    // A run begun for this report (its page already open) uploads under the id it minted.
    let begun_key = root.map(|r| r.to_string_lossy().into_owned()).zip(
        snapshot.meta.get("slug").and_then(Value::as_str).map(str::to_owned),
    );
    let begun = begun_key.as_ref().and_then(|(root, slug)| {
        crate::critique_run::begun(&signed_in.0, signed_in.1.login, report, root, slug)
    });
    let Some(mut body) = payload(snapshot, report, begun) else {
        return not_saved("the report's scores were missing or invalid (IMPECCABLE_CRITIQUE_META); save it again with the metadata critique.md shows");
    };
    let mut was = None;
    if let Some(root) = root {
        if let Some(repo) = crate::repo::critique_repo_at(&root.to_string_lossy(), &io.env) {
            body["repoKey"] = repo.key.into();
            crate::repo::name_body(&mut body, repo.label.as_deref());
            crate::repo::Was::put(repo.was.as_ref(), &mut body);
            was = repo.was;
            // Where it ran, so a critique of a pull request's checkout files under it (REN-2377).
            if let Some(sha) = repo.head_sha {
                body["headSha"] = sha.into();
            }
            if let Some(branch) = repo.branch {
                body["branch"] = branch.into();
            }
            if let Some(n) = pull_number(&snapshot.meta) {
                body["pr"] = n.into();
            }
        }
    }
    if serde_json::to_vec(&body).map_or(true, |bytes| bytes.len() > 80 * 1024) {
        return not_saved("the report is over 80 KB; save a shorter report");
    }
    let critique_id = body["critiqueId"].as_str().unwrap_or("").to_string();
    let label = body["title"].as_str().unwrap_or("").to_string();
    let (answer, login) = match send(io, started, &signed_in, "/cli/v1/critiques", crate::uploads::Kind::Critiques, body, quiet) {
        Ok(sent) => sent,
        Err(stop) => return stopped(stop),
    };
    if answer.is_ok() {
        crate::repo::Was::settled(was.as_ref());
    }
    use crate::http::ApiError;
    match answer {
        Ok(v) if matches!(v["outcome"].as_str(), Some("recorded" | "repeat")) => {
            if let Some((root, slug)) = &begun_key {
                crate::critique_run::finish(&signed_in.0, login, report, root, slug, &critique_id);
            }
            // Screenshots have their own switch; never prompt on stdin during critique-storage
            // write. Settings were just synced above, and the detached job re-checks the switch
            // before opening a browser.
            let valid_url = snapshot.meta.get("url").and_then(Value::as_str).filter(|u| {
                url::Url::parse(u).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
            });
            if let Some(url) = valid_url {
                if crate::uploads::allowed(io, crate::uploads::Kind::Screenshots, root) {
                    // The marks' selectors go to the worker in a private file, never on its
                    // command line, where other people on this machine could read them.
                    let marks = marks_arg(snapshot, report);
                    if marks != "{}" {
                        let _ = crate::store::write_private(&frame_marks_path(&signed_in.0, &critique_id), marks.as_bytes());
                    }
                    impeccable_common::proc::spawn_refresh_args(
                        io, project_root(snapshot).unwrap_or(&io.cwd), "critique-frames",
                        &[&critique_id, &login.to_string(), url, &label],
                    );
                }
            }
            let at = crate::receipt::landed(&v, crate::receipt::page(&signed_in.0, "critiques", None));
            let line = match &at {
                Some(url) => format!("Saved to Impeccable: {url}"),
                None => "Saved to Impeccable.".to_string(),
            };
            if quiet { crate::receipt::saved(io, at, quiet); }
            Some(line + "\n")
        }
        Ok(_) => not_saved("the account service gave an answer this version doesn't read; update with npx impeccable update"),
        Err(ApiError::Status { status: 401, .. }) => not_saved(format!("your sign-in expired; {relogin}")),
        Err(error) if error.not_entitled() => None,
        Err(ApiError::Status { status: 403, .. }) => not_saved(format!("this sign-in can't save critiques; {relogin}")),
        Err(ApiError::Status { status: 409, .. }) => not_saved("it was made before you deleted your critique history"),
        Err(ApiError::Status { status: 429, .. }) => not_saved("you've reached the upload limit (10 a minute, 200 a day); run it again later to save it"),
        Err(ApiError::Status { status: 413, .. }) => {
            not_saved("the report is too large for Impeccable to accept; it is saved locally.")
        }
        Err(ApiError::Status { status: 400, code, field, .. }) => {
            let detail = match (code.as_deref(), field.as_deref()) {
                (Some(c), Some(f)) => format!("{c}: {f}"),
                (None, Some(f)) => format!("field: {f}"),
                (Some(c), None) => c.to_string(),
                (None, None) => "HTTP 400".to_string(),
            };
            not_saved(format!(
                "the account service rejected the report ({detail}); the report is saved locally."
            ))
        }
        Err(ApiError::Status { .. }) => not_saved("Impeccable had a problem; the report is saved locally. Run it again to save it.".to_string()),
        Err(ApiError::Network(_)) if crate::codex::network_off(&io.env) => not_saved(crate::codex::BLOCKED_LINE),
        Err(ApiError::Network(_)) => not_saved("Impeccable couldn't be reached; the report is saved locally. Run it again to save it.".to_string()),
    }
}

pub fn run(args: &[String], io: &mut Io) -> i32 {
    let choice = args.first().map(String::as_str).unwrap_or("status");
    if args.len() > 1 || !["status", "on", "off", "forget"].contains(&choice) {
        io.err("Usage: impeccable critiques status|on|off|forget\n");
        return 1;
    }
    if choice == "status" {
        let stale = format!("Critique sync: on, but this sign-in can't save yet. Run {}.\n", crate::next_step::login_command(&io.env));
        io.out(if enabled(io) {
            if !crate::uploads::signed_in(io) {
                "Critique sync: on; nothing is sent while you're signed out.\n"
            } else if crate::stale_grant::status(io, crate::oauth::CRITIQUES_SCOPE) {
                &stale
            } else {
                "Critique sync: on.\n"
            }
        } else {
            "Critique sync: off.\n"
        });
        if enabled(io) {
            if let Some(line) = crate::uploads::still_off(io, crate::uploads::Kind::Critiques) { io.out(&line); }
        }
        return 0;
    }
    let admission = impeccable_home(&io.env).and_then(|home| {
        crate::store::Store::critique_lock_for(&home, ADMISSION_OFF_WAIT).ok()
    });
    let Some(_admission) = admission else {
        io.err("Critique sync: couldn't save the setting.\n");
        return 1;
    };
    let save = impeccable_home(&io.env)
        .ok_or_else(|| "no home directory; set IMPECCABLE_HOME".to_string())
        .and_then(|home| {
            std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
            crate::store::write_private(
                &home.join("critiques.json"),
                json!({"sync": choice == "on"}).to_string().as_bytes(),
            )
        });
    if save.is_err() {
        io.err("Critique sync: couldn't save the setting.\n");
        return 1;
    }
    // Release the critique admission lock before updating uploads.json: turning a kind off
    // acquires the critique lock before the uploads lock, so holding it here would self-deadlock.
    drop(_admission);
    if let Err(e) = crate::uploads::set_explicit_for_signed_in(
        io,
        crate::uploads::Kind::Critiques,
        choice == "on",
    ) {
        if choice == "on" {
            io.err(&format!("Critique sync: couldn't save upload consent ({e}).\n"));
            return 1;
        }
    }
    if choice != "forget" {
        if choice == "on" {
            let off_cmd = crate::next_step::command(&io.env, "critiques off");
            io.out(&format!(
                "Critique sync: on. Each critique report you save uploads to your Impeccable account. To stop: {off_cmd}\n"
            ));
        } else {
            io.out("Critique sync: off.\n");
        }
        if choice == "on" {
            if let Some(line) = crate::uploads::still_off(io, crate::uploads::Kind::Critiques) { io.out(&line); }
        }
        return 0;
    }
    let result = Account::from_env(&io.env)
        .map_err(SessionError::Local)
        .and_then(|account| {
            let url = format!("{}/cli/v1/critiques/forget", account.issuer);
            Session::load(&account)
                .and_then(|mut s| s.call(|c, token| c.post_json(&url, token, json!({}))))
        });
    match result {
        Ok(ref answer) if answer.get("forgot").and_then(Value::as_u64).is_some() => {
            io.out("Critique history deleted; sync is off.\n");
            0
        }
        Err(ref e) if crate::codex::blocked(&io.env, e) => {
            io.err(&format!("Critique sync is off, but deleting your history couldn't be confirmed. {}\n", crate::codex::BLOCKED_LINE));
            1
        }
        _ => {
            let forget_cmd = crate::next_step::command(&io.env, "critiques forget");
            io.err(&format!(
                "Critique sync is off, but deleting your history couldn't be confirmed. Run {forget_cmd} again.\n"
            ));
            1
        }
    }
}

/// Hidden renewal-only verb; shared with DESIGN.md uploads.
pub fn run_refresh(args: &[String], io: &mut Io) -> i32 {
    crate::session::run_upload_refresh(args, io)
}

#[cfg(test)]
mod after_sync_tests {
    use super::*;
    use crate::store::{Backend, State};

    fn state(subject: Option<&str>) -> State {
        State {
            schema: 1,
            taste: false,
            scopes: vec![],
            issuer: "http://127.0.0.1:1".into(),
            generation: 3,
            signed_in: true,
            backend: Backend::File,
            token_endpoint: "http://127.0.0.1:1/oauth/token".into(),
            revocation_endpoint: None,
            login: 2,
            subject: subject.map(Into::into),
            signed_out_at: 1,
            file_until_signed: false,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
        }
    }

    #[test]
    fn only_a_renewal_or_a_first_learned_subject_passes() {
        let before = state(None);
        let renewed = State { generation: 4, subject: Some("user-1".into()), ..before.clone() };
        assert!(same_sign_in_after_sync(&before, &renewed), "learning the subject keeps the save");
        assert!(same_sign_in_after_sync(&renewed, &State { generation: 5, ..renewed.clone() }));

        let other = State { subject: Some("user-2".into()), ..renewed.clone() };
        assert!(!same_sign_in_after_sync(&renewed, &other), "a different subject is a switch");
        assert!(!same_sign_in_after_sync(&renewed, &State { subject: None, ..renewed.clone() }));
        assert!(!same_sign_in_after_sync(&before, &State { login: 4, ..renewed.clone() }));
        assert!(!same_sign_in_after_sync(&before, &State { signed_out_at: 3, ..renewed.clone() }));
        assert!(!same_sign_in_after_sync(&before, &State { generation: 2, ..before.clone() }));
        assert!(!same_sign_in_after_sync(&before, &State { issuer: "http://x".into(), ..before.clone() }));
        assert!(!same_sign_in_after_sync(&before, &State { signed_in: false, ..before.clone() }));
    }
}

#[cfg(test)]
mod preference_tests {
    use super::*;

    #[test]
    fn optional_report_details_survive_payload_validation() {
        let mut meta = json!({
            "target": "localhost", "timestamp": "2026-11-22T12-00-00Z",
            "total_score": 24, "max_score": 40, "p0_count": 1, "p1_count": 2,
            "p2_count": 3, "p3_count": 4,
            "title": format!("  Plans\t \n\u{200e}{}\0", "界".repeat(200)),
            "heuristics": [{"n":1,"score":4}, {"n":11,"score":2}, {"n":2,"score":5},
                {"n":3,"score":"2"}, {"n":4.5,"score":2}, null, {"n":1,"score":0}]
        }).as_object().unwrap().clone();
        let snapshot = |meta| SavedReport { path: String::new(), body: "Report".into(), meta };
        let out = payload(&snapshot(meta.clone()), Report::Critique, None).unwrap();
        assert_eq!(out["title"], format!("Plans {}", "界".repeat(114)));
        // A partial list never costs the upload: the panel is left out.
        assert!(out["heuristics"].is_null());
        assert_eq!(out["counts"], json!({"p0":1,"p1":2,"p2":3,"p3":4}));
        // The skill omits n/a heuristics; the cloud takes all ten, n/a as null.
        let mut scored = meta.clone();
        scored.insert("max_score".into(), 32.into());
        scored.insert("total_score".into(), 24.into());
        scored.insert("na_heuristics".into(), "7,10".into());
        scored.insert("heuristics".into(), json!([1, 2, 3, 4, 5, 6, 8, 9]
            .iter().map(|n| json!({"n": n, "score": 3})).collect::<Vec<_>>()));
        let rows = payload(&snapshot(scored.clone()), Report::Critique, None).unwrap()["heuristics"].clone();
        assert_eq!(rows.as_array().unwrap().len(), 10);
        assert_eq!(rows[6], json!({"n":7,"score":null}));
        assert_eq!(rows[9], json!({"n":10,"score":null}));
        assert_eq!(rows[7], json!({"n":8,"score":3}));
        scored.insert("total_score".into(), 23.into());
        assert!(payload(&snapshot(scored), Report::Critique, None).unwrap()["heuristics"].is_null());
        meta.insert("title".into(), " \0\u{200d} \n".into());
        meta.insert("p2_count".into(), (-1).into());
        meta.insert("p3_count".into(), 101.into());
        let out = payload(&snapshot(meta), Report::Critique, None).unwrap();
        assert!(out.get("title").is_none());
        assert!(out["counts"]["p2"].is_null());
        assert!(out["counts"]["p3"].is_null());
    }

    #[test]
    fn admission_off_wait_outlasts_one_upload_attempt() {
        assert!(
            ADMISSION_OFF_WAIT > UPLOAD_ATTEMPT_CAP,
            "critiques off/forget must outlast a single stalled upload attempt"
        );
    }

    #[test]
    fn uploads_offered_cache_honors_ttl_and_rejects_corrupt_entries() {
        let home = std::env::temp_dir().join(format!(
            "impeccable-critique-flag-cache-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&home);
        let account = Account {
            issuer: "https://api.impeccable.style".into(),
            home: home.clone(),
        };
        assert_eq!(cached_uploads_offered(&account), None);
        keep_uploads_offered(&account, true, true);
        assert_eq!(cached_uploads_offered(&account), Some(true));
        keep_uploads_offered(&account, false, true);
        assert_eq!(cached_uploads_offered(&account), Some(false));
        // Expired timestamp reads as cache miss.
        crate::store::write_private(
            &account.dir().join(UPLOADS_OFFERED_FILE),
            b"1 1\n",
        )
        .unwrap();
        assert_eq!(cached_uploads_offered(&account), None);
        // Far-future corrupt timestamp (> TTL + 60s) reads as cache miss.
        let far_future = crate::session::now() + 999_999;
        crate::store::write_private(
            &account.dir().join(UPLOADS_OFFERED_FILE),
            format!("1 {far_future}\n").as_bytes(),
        )
        .unwrap();
        assert_eq!(cached_uploads_offered(&account), None);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn critique_default_is_on_and_explicit_off_wins() {
        let home =
            std::env::temp_dir().join(format!("critique-default-{}", crate::oauth::random_b64(12)));
        let env = [(
            "IMPECCABLE_HOME".into(),
            home.to_string_lossy().into_owned(),
        )]
        .into();
        let (io, _) = Io::captured("", home.clone(), env);
        assert!(enabled(&io));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("critiques.json"), br#"{"sync":false}"#).unwrap();
        assert!(!enabled(&io));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn transient_500_retries_once_with_same_critique_id_and_succeeds() {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut seen_ids = Vec::new();
            for attempt in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut len = 0usize;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; len];
                reader.read_exact(&mut body).unwrap();
                let v: Value = serde_json::from_slice(&body).unwrap();
                seen_ids.push(v["critiqueId"].as_str().unwrap_or("").to_string());
                let (status_line, resp_body) = if attempt == 0 {
                    ("HTTP/1.1 500 Internal Server Error", r#"{"error":"server_error"}"#)
                } else {
                    ("HTTP/1.1 200 OK", r#"{"outcome":"recorded"}"#)
                };
                write!(
                    stream,
                    "{status_line}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{resp_body}",
                    resp_body.len()
                )
                .unwrap();
            }
            seen_ids
        });

        let home = std::env::temp_dir().join(format!(
            "critique-retry-{}",
            crate::oauth::random_b64(12)
        ));
        let issuer = format!("http://127.0.0.1:{port}");
        let account = Account {
            issuer: issuer.clone(),
            home: home.clone(),
        };
        let state = crate::store::State {
            taste: false,
            schema: 1,
            scopes: vec![crate::oauth::CRITIQUES_SCOPE.to_string()],
            issuer: issuer.clone(),
            generation: 1,
            signed_in: true,
            backend: crate::store::Backend::File,
            token_endpoint: format!("{issuer}/oauth/token"),
            revocation_endpoint: None,
            login: 42,
            subject: Some("user-1".into()),
            signed_out_at: 0,
            file_until_signed: false,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
        };
        let store = crate::store::Store::new(&account);
        let lock = store.lock_for(Duration::from_secs(2)).unwrap();
        let env: std::collections::HashMap<String, String> = [
            ("IMPECCABLE_HOME".into(), home.to_string_lossy().into_owned()),
            ("IMPECCABLE_ACCOUNT_URL".into(), issuer),
            ("IMPECCABLE_CREDENTIAL_STORE".into(), "file".into()),
        ]
        .into();
        store
            .save(
                &lock,
                &state,
                &crate::store::Secret {
                    generation: 1,
                    access_token: "tok_test_12345".into(),
                    refresh_token: "ref_test_12345".into(),
                    access_expires_at: crate::session::now() + 900,
                },
            )
            .unwrap();
        drop(lock);
        crate::uploads::seed(&account, &[crate::uploads::Kind::Critiques]);
        keep_uploads_offered(&account, true, true);

        let (mut io, _) = Io::captured("", home.clone(), env);
        let body = json!({ "version": 1, "critiqueId": "11111111-2222-4333-8444-555555555555" });
        let (answer, login) = send(
            &mut io,
            Instant::now(),
            &(account, state),
            "/cli/v1/critiques",
            crate::uploads::Kind::Critiques,
            body,
            false,
        )
        .expect("send must succeed after retry");
        assert_eq!(login, 42);
        assert_eq!(answer.unwrap()["outcome"], "recorded");
        let ids = server.join().unwrap();
        assert_eq!(ids.len(), 2);
        assert_eq!(ids[0], ids[1]);
        assert_eq!(ids[0], "11111111-2222-4333-8444-555555555555");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn transient_500_retry_stops_when_critique_uploads_flag_turns_off() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let home = std::env::temp_dir().join(format!(
            "critique-retry-flag-off-{}",
            crate::oauth::random_b64(12)
        ));
        let issuer = format!("http://127.0.0.1:{port}");
        let account = Account {
            issuer: issuer.clone(),
            home: home.clone(),
        };
        let server_account = account.clone();
        let server = std::thread::spawn(move || {
            listener.set_nonblocking(false).unwrap();
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            // Flip the cached server flag off while attempt 0 is in flight.
            keep_uploads_offered(&server_account, false, true);
            let resp_body = r#"{"error":"server_error"}"#;
            write!(
                stream,
                "HTTP/1.1 500 Internal Server Error\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{resp_body}",
                resp_body.len()
            )
            .unwrap();
            drop(stream);
            listener.set_nonblocking(true).unwrap();
            std::thread::sleep(Duration::from_millis(450));
            // Must NOT receive a second request after the flag turned off.
            matches!(listener.accept(), Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock)
        });

        let state = crate::store::State {
            taste: false,
            schema: 1,
            scopes: vec![crate::oauth::CRITIQUES_SCOPE.to_string()],
            issuer: issuer.clone(),
            generation: 1,
            signed_in: true,
            backend: crate::store::Backend::File,
            token_endpoint: format!("{issuer}/oauth/token"),
            revocation_endpoint: None,
            login: 42,
            subject: Some("user-1".into()),
            signed_out_at: 0,
            file_until_signed: false,
            pending_file_cleanup: false,
            keychain_migration_attempted: false,
        };
        let store = crate::store::Store::new(&account);
        let lock = store.lock_for(Duration::from_secs(2)).unwrap();
        let env: std::collections::HashMap<String, String> = [
            ("IMPECCABLE_HOME".into(), home.to_string_lossy().into_owned()),
            ("IMPECCABLE_ACCOUNT_URL".into(), issuer),
            ("IMPECCABLE_CREDENTIAL_STORE".into(), "file".into()),
        ]
        .into();
        store
            .save(
                &lock,
                &state,
                &crate::store::Secret {
                    generation: 1,
                    access_token: "tok_test_12345".into(),
                    refresh_token: "ref_test_12345".into(),
                    access_expires_at: crate::session::now() + 900,
                },
            )
            .unwrap();
        drop(lock);
        crate::uploads::seed(&account, &[crate::uploads::Kind::Critiques]);
        keep_uploads_offered(&account, true, true);

        let (mut io, _) = Io::captured("", home.clone(), env);
        let body = json!({ "version": 1, "critiqueId": "11111111-2222-4333-8444-555555555555" });
        let res = send(
            &mut io,
            Instant::now(),
            &(account, state),
            "/cli/v1/critiques",
            crate::uploads::Kind::Critiques,
            body,
            false,
        );
        assert!(matches!(res, Err(Stop::Silent)), "{res:?}");
        assert!(server.join().unwrap(), "retry must not fire after flag flips off");
        let _ = std::fs::remove_dir_all(home);
    }
}

/// Credentials for the detached frame job: the sign-in the critique uploaded
/// under (`login`), with `critiques:write` and the same upload opt-outs. No
/// renewal or prompt: an expired or switched session simply drops frames.
pub fn frame_session(io: &Io, login: u64, wait: Duration) -> Option<Session> {
    let (account, state) = ready(io, Some(&io.cwd)).ok()?;
    if !uploads_offered_for(&account) {
        return None;
    }
    let session = Session::load_for_upload(&account, wait)?;
    if !session.matches_upload(&state)
        || session.state.login != login
        || !session.state.scopes.iter().any(|s| s == crate::oauth::CRITIQUES_SCOPE)
        || session.existing_access_token().is_none()
    { return None; }
    Some(session)
}

/// One frame request, ordered against `critiques off` and `forget` like a
/// report upload: it rechecks the sign-in and consent under the upload lock
/// and sends while holding it. `None` when any check fails or the lock is busy.
pub fn frame_request<R>(
    io: &Io,
    login: u64,
    wait: Duration,
    send: impl FnOnce(&Client, &str) -> R,
) -> Option<R> {
    // Under the lock, like a report upload: two seconds at most, well below
    // `ADMISSION_OFF_WAIT` so `critiques off` and `forget` always get their turn.
    frame_request_within(io, login, wait.min(Duration::from_secs(2)), send)
}

/// [`frame_request`] for a frame's image bytes (up to 300,000): five seconds at most, still
/// below `ADMISSION_OFF_WAIT`, so a slower uplink still lands it.
pub fn frame_image_request<R>(
    io: &Io,
    login: u64,
    wait: Duration,
    send: impl FnOnce(&Client, &str) -> R,
) -> Option<R> {
    const _: () = assert!(FRAME_IMAGE_WAIT.as_secs() < ADMISSION_OFF_WAIT.as_secs());
    frame_request_within(io, login, wait.min(FRAME_IMAGE_WAIT), send)
}

const FRAME_IMAGE_WAIT: Duration = Duration::from_secs(5);

fn frame_request_within<R>(
    io: &Io,
    login: u64,
    wait: Duration,
    send: impl FnOnce(&Client, &str) -> R,
) -> Option<R> {
    let session = frame_session(io, login, wait)?;
    let account = session.account();
    let _admission = crate::store::Store::critique_lock_for(&account.home, Duration::ZERO).ok()?;
    // Under the lock `uploads off screenshots` also takes: a switch turned off while this job waited stops it here.
    if !enabled(io)
        || !crate::uploads::allowed_for_state(io, crate::uploads::Kind::Screenshots, None, &session.state)
        || cached_uploads_offered(account) == Some(false)
    {
        return None;
    }
    Some(send(&Client::with_deadline(account, wait), session.existing_access_token()?))
}
