//! Per-kind consent for what a signed-in CLI sends to the account service.
//!
//! Every kind starts off until the person explicitly says yes: either once in place at their own
//! terminal when a feature first needs it, or in their Impeccable account Settings. Reading the
//! switches never writes `uploads.json` and never turns any switch on. A remembered "no" stays
//! quiet and never asks again unless the person turns the kind on in Settings.
//!
//! Nothing uploads before its switch is on: each upload checks its switch where it builds its
//! request, detached jobs included. A telemetry opt-out (`DO_NOT_TRACK`, `IMPECCABLE_NO_TELEMETRY`,
//! `telemetry: false`) and `CI` always beat an on switch.
//!
//! The switches live per account service (`<account dir>/uploads.json`, 0600), so a yes on staging
//! is no yes on production. Signing out clears them so the next sign-in chooses freshly.
//! `--quiet`, `--json`, hooks, CI, and non-terminal (agent) runs never prompt and never turn a
//! switch on.
use crate::config::Account;
use crate::http::Client;
use crate::session::Session;
use crate::store::Store;
use impeccable_common::Io;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const SHARING_PATH: &str = "/cli/v1/sharing";
const SHARING_DEADLINE: Duration = Duration::from_secs(2);

fn remaining(deadline: Instant) -> Option<Duration> {
    deadline.checked_duration_since(Instant::now()).filter(|d| !d.is_zero())
}

/// One kind of data a signed-in Pro/Team CLI can send to the account service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Design,
    Critiques,
    Screenshots,
    Prototypes,
    Setup,
}

impl Kind {
    pub const ALL: [Kind; 5] = [
        Kind::Design,
        Kind::Critiques,
        Kind::Screenshots,
        Kind::Prototypes,
        Kind::Setup,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Kind::Design => "design",
            Kind::Critiques => "critiques",
            Kind::Screenshots => "screenshots",
            Kind::Prototypes => "prototypes",
            Kind::Setup => "setup",
        }
    }

    pub fn from_id(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == id)
    }

    /// Plain human label used in prompts and Settings hints.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Design => "DESIGN.md sync",
            Kind::Critiques => "critique uploads",
            Kind::Screenshots => "critique screenshots",
            Kind::Prototypes => "accepted prototype tracking",
            Kind::Setup => "machine setup status",
        }
    }

    /// What goes and when, matching the exact request payloads (`design_sync.rs`, `critiques.rs`,
    /// `critique_frames.rs`, `prototypes.rs`, `setup.rs`).
    pub fn sends(self) -> &'static str {
        match self {
            Kind::Design => "Your DESIGN.md and its sidecar, in full, with the repository's name and key, each time it changes.",
            Kind::Critiques => "Each critique or audit you save, in full: its title, target, scores, findings and report text, with the repository's name and key, the branch, the commit and the pull request number.",
            Kind::Screenshots => "After a saved critique of a web page: a full-page desktop and phone screenshot of that page, localhost included, taken by a browser on this machine.",
            Kind::Prototypes => "Each prototype you accept: its target path, how many variants it had, when, and the repository's key.",
            Kind::Setup => "Once a day: this device's id, its OS, the CLI, engine and skill versions, and which agents have Impeccable's hooks, MCP servers and instructions.",
        }
    }

    /// One-line plain question asked once in place at the person's own terminal.
    /// For the choices Impeccable recommends: what saying no means, said before the person
    /// answers. `None` for the rest, which are asked plainly.
    pub fn if_no(self) -> Option<&'static str> {
        match self {
            Kind::Setup => Some("Nothing is sent. `impeccable status` and your account page can't see this machine's setup, so they can't tell you what's missing or the one next step."),
            _ => None,
        }
    }

    pub fn prompt(self) -> &'static str {
        match self {
            Kind::Design => "Save your DESIGN.md to your Impeccable account when it changes?",
            Kind::Critiques => "Save your critique and audit reports to your Impeccable account?",
            Kind::Screenshots => "Attach full-page desktop and phone screenshots to your saved web critiques?",
            Kind::Prototypes => "Record accepted prototypes in your Impeccable account?",
            Kind::Setup => "Report this machine's installed Impeccable setup once a day to your account?",
        }
    }
}

fn path(account: &Account) -> PathBuf {
    account.dir().join("uploads.json")
}

/// URL of the person's Settings section where sharing switches can be changed later, or `None` for
/// custom/rehearsal issuers.
pub fn settings_url(account: &Account) -> Option<String> {
    account
        .home_url()
        .map(|home| format!("{home}/-/account?line=machines"))
}

/// Plain "Settings" destination text for user-facing lines.
pub fn settings_destination(account: &Account) -> String {
    match settings_url(account) {
        Some(url) => format!("Settings ({url})"),
        None => "your Impeccable account Settings".to_string(),
    }
}

pub(crate) fn is_valid_subject(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && !s.chars().any(|c| c.is_control() || c.is_whitespace())
}

struct Stored {
    subject: Option<String>,
    on: Vec<Kind>,
    declined: Vec<Kind>,
    health_migrated: bool,
    screenshots_migrated: bool,
    local_rev: u64,
    server_rev: Option<u64>,
    server_updated_at: Option<String>,
    pending_push: Vec<Kind>,
    held_off: Vec<Kind>,
}

fn read_raw(account: &Account) -> Option<Stored> {
    let bytes = crate::store::read_private(&path(account)).ok()??;
    let v = serde_json::from_slice::<Value>(&bytes).ok()?;
    let subject = v
        .get("subject")
        .and_then(Value::as_str)
        .filter(|s| is_valid_subject(s))
        .map(str::to_string);
    let read_kinds = |key: &str| -> Vec<Kind> {
        v[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().and_then(Kind::from_id))
            .collect()
    };
    let on = read_kinds("on");
    let mut declined = read_kinds("declined");
    // Honor legacy `"off"` entries written by older CLIs so declined kinds stay quiet.
    for k in read_kinds("off") {
        if !declined.contains(&k) {
            declined.push(k);
        }
    }
    let health_migrated = v.get("healthMigrated").and_then(Value::as_bool) == Some(true);
    let screenshots_migrated = v.get("screenshotsMigrated").and_then(Value::as_bool) == Some(true);
    let local_rev = v.get("localRev").and_then(Value::as_u64).unwrap_or(0);
    let server_rev = v.get("serverRev").and_then(Value::as_u64);
    let server_updated_at = v
        .get("serverUpdatedAt")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let pending_push = read_kinds("pendingPush");
    let held_off = read_kinds("heldOff");
    Some(Stored {
        subject,
        on,
        declined,
        health_migrated,
        screenshots_migrated,
        local_rev,
        server_rev,
        server_updated_at,
        pending_push,
        held_off,
    })
}

fn subject_unknown_path(account: &Account, login: u64) -> std::path::PathBuf {
    // `uploads-` prefix: a sign-out's `clear_locked` removes it with the switches.
    account.dir().join(format!("uploads-subject-unknown-{login}"))
}

/// Whether a renewal of sign-in `login` already completed without naming an account subject.
pub(crate) fn subject_unknown(account: &Account, login: u64) -> bool {
    crate::store::read_private(&subject_unknown_path(account, login))
        .ok()
        .flatten()
        .is_some()
}

pub(crate) fn mark_subject_unknown(account: &Account, login: u64) {
    let _ = crate::store::write_private(&subject_unknown_path(account, login), b"renewed");
}

/// Whether the stored sign-in names no account subject (one an older CLI saved). Nothing can be
/// sent until a renewal learns it. Stored state only.
pub fn subjectless(account: &Account) -> bool {
    is_signed_in(account) && active_subject_identity(account).is_none()
}

/// Whether a subjectless sign-in already renewed and still names no subject, so only signing in
/// again can fix it. Stored state only.
pub fn needs_fresh_sign_in(account: &Account) -> bool {
    subjectless(account)
        && Store::new(account)
            .state()
            .filter(|s| s.signed_in)
            .is_some_and(|s| subject_unknown(account, s.login))
}

/// A subjectless sign-in learns its subject from one renewal, run by the detached
/// renewal verb so a rotation in flight is never cut off, waiting at most `wait` for it. Returns
/// whether the sign-in now names a subject. Never prompts; skips in CI.
fn backfill_subject(io: &Io, account: &Account, wait: Duration) -> bool {
    if active_subject_identity(account).is_some() {
        return true;
    }
    let Some(state) = Store::new(account).state().filter(|s| s.signed_in) else {
        return false;
    };
    if wait.is_zero()
        || io.env.get("CI").is_some_and(|v| !v.is_empty())
        || subject_unknown(account, state.login)
    {
        return false;
    }
    let _ = crate::session::renew_subject_for_upload(io, account, state.login, Instant::now(), wait);
    active_subject_identity(account).is_some_and(|a| a.login == state.login)
}

/// Verified sign-in identity for subject-bound upload consent. Never constructed when `sub` is
/// absent: without a server subject, consent is never read from disk, persisted, or pushed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SubjectIdentity {
    login: u64,
    subject: String,
}

fn active_subject_identity(account: &Account) -> Option<SubjectIdentity> {
    let state = Store::new(account).state().filter(|s| s.signed_in)?;
    let subject = state.subject.filter(|s| is_valid_subject(s))?;
    Some(SubjectIdentity {
        login: state.login,
        subject,
    })
}

/// Read `uploads.json` directly for `subject` without re-resolving current account state.
/// Legacy files without `"subject"` and files belonging to another subject fail closed as absent.
fn read_for_subject(account: &Account, subject: &str) -> Option<Stored> {
    if !is_valid_subject(subject) {
        return None;
    }
    let stored = read_raw(account)?;
    (stored.subject.as_deref() == Some(subject)).then_some(stored)
}

fn on_for_subject(account: &Account, subject: &str) -> Vec<Kind> {
    let Some(stored) = read_for_subject(account, subject) else {
        return Vec::new();
    };
    effective_on(account, stored)
}

fn is_declined_for_subject(account: &Account, subject: &str, kind: Kind) -> bool {
    let Some(stored) = read_for_subject(account, subject) else {
        return kind == Kind::Design && legacy_health_design_off(&account.home);
    };
    if stored.declined.contains(&kind) {
        return true;
    }
    kind == Kind::Design && !stored.health_migrated && legacy_health_design_off(&account.home)
}

fn is_signed_in(account: &Account) -> bool {
    Store::new(account).state().is_some_and(|s| s.signed_in)
}

fn current_login(account: &Account) -> Option<u64> {
    Store::new(account)
        .state()
        .filter(|s| s.signed_in)
        .map(|s| s.login)
}

fn canonical(kinds: &[Kind]) -> Vec<Kind> {
    Kind::ALL
        .into_iter()
        .filter(|k| kinds.contains(k))
        .collect()
}

/// Whether a legacy `health.json` (`impeccable health off` or `impeccable health design off`)
/// turned DESIGN.md uploads off before design health was removed. Missing file: false.
/// Unreadable or corrupt file: true (fail closed, matching the old reader). Never turns anything on.
fn legacy_health_design_off(home: &Path) -> bool {
    let path = home.join("health.json");
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return false,
        Err(_) => return true,
    };
    let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
        return true;
    };
    let Some(obj) = v.as_object() else {
        return true;
    };
    obj.get("sync").and_then(Value::as_bool) == Some(false)
        || obj.get("design").and_then(Value::as_bool) == Some(false)
}

fn effective_on(account: &Account, mut stored: Stored) -> Vec<Kind> {
    if !stored.health_migrated
        && stored.on.contains(&Kind::Design)
        && legacy_health_design_off(&account.home)
    {
        stored.on.retain(|k| *k != Kind::Design);
    }
    // Earlier releases could turn `screenshots` on during a read and mark `screenshotsMigrated: true`.
    // Fail closed for those files so nobody who did not explicitly choose `screenshots` stays on.
    if stored.screenshots_migrated {
        stored.on.retain(|k| *k != Kind::Screenshots);
    }
    canonical(&stored.on)
}

/// The kinds switched on for this account service and active subject. Missing, subjectless, or
/// unreadable: none. Pure read: never writes `uploads.json` and never turns any switch on.
pub fn on(account: &Account) -> Vec<Kind> {
    let Some(active) = active_subject_identity(account) else {
        return Vec::new();
    };
    on_for_subject(account, &active.subject)
}

/// Whether the person already declined (or turned off) `kind` for this account service and active subject.
/// Pure read: never writes `uploads.json`.
pub fn is_declined(account: &Account, kind: Kind) -> bool {
    match active_subject_identity(account) {
        Some(active) => is_declined_for_subject(account, &active.subject, kind),
        None => kind == Kind::Design && legacy_health_design_off(&account.home),
    }
}

/// Whether the one-time non-terminal Settings hint for `kind` was already shown on this sign-in.
/// Pure read: never creates or modifies files.
pub fn hint_shown(account: &Account, kind: Kind) -> bool {
    let Some(login) = current_login(account) else {
        return false;
    };
    account
        .dir()
        .join(format!("sharing-hint-{}-{login}", kind.id()))
        .exists()
}

/// Whether `kind` has neither been turned on nor declined yet for this account service.
/// Pure read: never writes `uploads.json`.
pub fn is_undecided(account: &Account, kind: Kind) -> bool {
    !on(account).contains(&kind) && !is_declined(account, kind)
}

#[derive(Clone, Default)]
struct StoredMeta {
    local_rev: u64,
    server_rev: Option<u64>,
    server_updated_at: Option<String>,
    pending_push: Vec<Kind>,
    /// Kinds a fail-closed rule (`screenshotsMigrated`, a legacy `health.json` opt-out) keeps off,
    /// including ones an earlier write already carried over as `heldOff`. They stay undecided, but
    /// a reply at the same rev never counts them as never recorded. Saved as `heldOff` until the
    /// edit turns them on or declines them.
    vetoed: Vec<Kind>,
}

/// Persist `uploads.json` stamped exclusively with the caller-supplied, already-verified `subject`.
/// Never reads current account state, so a concurrent login can never re-stamp one person's consent
/// with another person's subject.
fn save_with_meta(
    account: &Account,
    subject: &str,
    kinds: &[Kind],
    declined: &[Kind],
    meta: &StoredMeta,
) -> Result<(), String> {
    if !is_valid_subject(subject) {
        return Err("missing valid account subject".into());
    }
    crate::store::private_dir(&account.dir())?;
    let ids: Vec<&str> = Kind::ALL
        .into_iter()
        .filter(|k| kinds.contains(k))
        .map(Kind::id)
        .collect();
    let declined_ids: Vec<&str> = Kind::ALL
        .into_iter()
        .filter(|k| declined.contains(k) && !kinds.contains(k))
        .map(Kind::id)
        .collect();
    let pending_ids: Vec<&str> = Kind::ALL
        .into_iter()
        .filter(|k| meta.pending_push.contains(k))
        .map(Kind::id)
        .collect();
    let mut doc = json!({
        "subject": subject,
        "on": ids,
        "healthMigrated": true,
    });
    if !declined_ids.is_empty() {
        doc["declined"] = json!(declined_ids);
    }
    if meta.local_rev > 0 {
        doc["localRev"] = json!(meta.local_rev);
    }
    if let Some(rev) = meta.server_rev {
        doc["serverRev"] = json!(rev);
    }
    if let Some(at) = &meta.server_updated_at {
        doc["serverUpdatedAt"] = json!(at);
    }
    if !pending_ids.is_empty() {
        doc["pendingPush"] = json!(pending_ids);
    }
    let held_ids: Vec<&str> = Kind::ALL
        .into_iter()
        .filter(|k| meta.vetoed.contains(k) && !kinds.contains(k) && !declined.contains(k))
        .map(Kind::id)
        .collect();
    if !held_ids.is_empty() {
        doc["heldOff"] = json!(held_ids);
    }
    crate::store::write_private(&path(account), doc.to_string().as_bytes())
}

fn save_for_subject(account: &Account, subject: &str, kinds: &[Kind]) -> Result<(), String> {
    save_with_meta(account, subject, kinds, &[], &StoredMeta::default())
}

/// Whether a choice can be recorded for the stored sign-in: it is signed in and names its account
/// (a subject). [`set_explicit_for_signed_in`] saves nothing otherwise.
pub fn can_record_choice(io: &Io) -> bool {
    Account::from_env(&io.env).is_ok_and(|a| active_subject_identity(&a).is_some())
}

/// Whether this machine holds a sign-in (the stored state only: no Keychain prompt, no network).
pub fn signed_in(io: &Io) -> bool {
    Account::from_env(&io.env).is_ok_and(|a| is_signed_in(&a))
}

/// One-line Settings hint printed by per-feature status commands when a kind is still off.
pub fn still_off(io: &Io, kind: Kind) -> Option<String> {
    let account = Account::from_env(&io.env).ok()?;
    if needs_fresh_sign_in(&account) {
        return Some(format!("{}\n", sign_in_again(&io.env)));
    }
    // Not renewed yet: the next upload renews it, and Settings can't help either way.
    if subjectless(&account) {
        return None;
    }
    (signed_in(io) && !on(&account).contains(&kind)).then(|| {
        format!(
            "Nothing is sent until you turn on {} in {}.\n",
            kind.label(),
            settings_destination(&account),
        )
    })
}

/// What a subjectless sign-in says in place of the Settings hint: Settings can't help it.
pub fn sign_in_again(env: &std::collections::HashMap<String, String>) -> String {
    format!(
        "This sign-in is from an older Impeccable and can't send anything. Run `{}` to sign in again.",
        crate::next_step::login_command(env)
    )
}

/// Switch `kinds` on with no question asked: only for tests, which stand in for a person who said
/// yes. No command reaches it.
#[doc(hidden)]
pub fn seed(account: &Account, kinds: &[Kind]) {
    let active = active_subject_identity(account)
        .expect("uploads::seed requires a signed-in state with a subject");
    let mut now = on_for_subject(account, &active.subject);
    now.extend(
        kinds
            .iter()
            .filter(|k| !now.contains(k))
            .copied()
            .collect::<Vec<_>>(),
    );
    save_for_subject(account, &active.subject, &now).expect("uploads.json");
}

fn clear_locked(account: &Account) {
    let _ = std::fs::remove_file(path(account));
    if let Ok(entries) = std::fs::read_dir(account.dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("sharing-hint-") || name.starts_with("uploads-") || name.starts_with("frame-marks-") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

/// Every switch off: a sign-out's, so the next sign-in chooses again. Under the uploads lock, so a
/// change already reading the switches can't write them back after this. A lock that never frees
/// still clears.
pub fn clear(account: &Account) {
    let _lock = Store::uploads_lock_for(&account.home, Duration::from_secs(3));
    clear_locked(account);
}

/// Clear local upload consent and sharing hints on sign-in when `next_subject` is a verified
/// subject (`Some(next)`) that differs from either the previous sign-in's subject or the subject
/// recorded in `uploads.json` (including legacy files with no `"subject"`).
///
/// When `next_subject` is `None` (unknown subject from an older server), leave `uploads.json`
/// untouched: `read_for_subject` already fails closed while `subject` is absent, and keeping the
/// file prevents a subjectless re-login from deleting a pending refusal before a later refresh
/// supplies the same person's `sub`.
pub fn clear_unless_same_subject(
    account: &Account,
    previous_subject: Option<&str>,
    next_subject: Option<&str>,
) {
    let Some(next) = next_subject.filter(|s| is_valid_subject(s)) else {
        return;
    };
    let _lock = Store::uploads_lock_for(&account.home, Duration::from_secs(3));
    let keep = previous_subject.is_none_or(|prev| prev == next)
        && read_raw(account)
            .and_then(|s| s.subject)
            .as_deref()
            == Some(next);
    if keep {
        return;
    }
    clear_locked(account);
}

/// Whether `kind` may upload from `io.cwd` (and `root`, when the upload is about another folder):
/// its switch is on for this account service and no telemetry opt-out applies there.
pub fn allowed(io: &Io, kind: Kind, root: Option<&Path>) -> bool {
    allowed_in(&io.env, &io.cwd, kind, root)
}

/// [`allowed`], from the environment and folder alone (for checks made on another thread, under an
/// upload's lock).
pub fn allowed_in(
    env: &HashMap<String, String>,
    cwd: &Path,
    kind: Kind,
    root: Option<&Path>,
) -> bool {
    if env.get("CI").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    let Ok(account) = Account::from_env(env) else {
        return false;
    };
    if !on(&account).contains(&kind) {
        return false;
    }
    let opted_out = |dir: &Path| {
        impeccable_context::telemetry::opt_out_reason(env, &dir.to_string_lossy()).is_some()
    };
    !opted_out(cwd) && !root.is_some_and(opted_out)
}

/// Like [`allowed`], additionally requiring that the active sign-in still matches the request's
/// `state` (`login` and `subject`) so an in-flight upload never borrows consent from another account
/// or replacement sign-in.
pub fn allowed_for_state(
    io: &Io,
    kind: Kind,
    root: Option<&Path>,
    state: &crate::store::State,
) -> bool {
    allowed_in_for_identity(
        &io.env,
        &io.cwd,
        kind,
        root,
        state.login,
        state.subject.as_deref(),
    )
}

/// Like [`allowed`], additionally requiring that the active sign-in still matches
/// `(expected_login, expected_subject)`.
pub fn allowed_for_identity(
    io: &Io,
    kind: Kind,
    root: Option<&Path>,
    expected_login: u64,
    expected_subject: Option<&str>,
) -> bool {
    allowed_in_for_identity(&io.env, &io.cwd, kind, root, expected_login, expected_subject)
}

/// Like [`allowed_in`], verifying the request's sign-in `(expected_login, expected_subject)` is
/// still active and evaluating stored consent directly against `expected_subject` with no second
/// current-account lookup. Returns `false` when `expected_subject` is absent or invalid.
pub fn allowed_in_for_identity(
    env: &HashMap<String, String>,
    cwd: &Path,
    kind: Kind,
    root: Option<&Path>,
    expected_login: u64,
    expected_subject: Option<&str>,
) -> bool {
    let Some(expected_subject) = expected_subject.filter(|s| is_valid_subject(s)) else {
        return false;
    };
    if env.get("CI").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    let Ok(account) = Account::from_env(env) else {
        return false;
    };
    let opted_out = |dir: &Path| {
        impeccable_context::telemetry::opt_out_reason(env, &dir.to_string_lossy()).is_some()
    };
    if opted_out(cwd) || root.is_some_and(opted_out) {
        return false;
    }
    let Some(active) = active_subject_identity(&account) else {
        return false;
    };
    if active.login != expected_login || active.subject != expected_subject {
        return false;
    }
    on_for_subject(&account, expected_subject).contains(&kind)
}

/// Change the switches for `subject` under the uploads lock, bounded by an optional shared
/// end-to-end deadline. Turning a kind off also waits for that kind's own upload lock (as
/// `critiques off` does), so an upload already past its last check finishes first and none starts
/// after `off` returns. Always reads and writes exclusively for `subject`.
fn change_within_for_subject(
    account: &Account,
    subject: &str,
    deadline: Option<Instant>,
    edit: impl FnOnce(Vec<Kind>, Vec<Kind>, StoredMeta) -> Result<Option<(Vec<Kind>, Vec<Kind>, StoredMeta)>, String>,
    turning_off: &[Kind],
) -> Result<(), String> {
    if !is_valid_subject(subject) {
        return Err("missing valid account subject".into());
    }
    let lock_wait = || -> Result<Duration, String> {
        match deadline {
            Some(end) => remaining(end).ok_or_else(|| "timed out waiting for uploads lock".to_string()),
            None => Ok(Duration::from_secs(3)),
        }
    };
    let _design = if turning_off.contains(&Kind::Design) {
        Some(Store::design_lock_for(&account.home, lock_wait()?)?)
    } else {
        None
    };
    let _critique = if turning_off
        .iter()
        .any(|k| matches!(k, Kind::Critiques | Kind::Screenshots))
    {
        let critique_wait = match deadline {
            Some(end) => remaining(end).ok_or_else(|| "timed out waiting for uploads lock".to_string())?,
            None => crate::critiques::ADMISSION_OFF_WAIT,
        };
        Some(Store::critique_lock_for(&account.home, critique_wait)?)
    } else {
        None
    };
    let _lock = Store::uploads_lock_for(&account.home, lock_wait()?)?;
    let (now, declined, meta) = match read_for_subject(account, subject) {
        Some(stored) => {
            let declined = stored.declined.clone();
            let meta = StoredMeta {
                local_rev: stored.local_rev,
                server_rev: stored.server_rev,
                server_updated_at: stored.server_updated_at.clone(),
                pending_push: stored.pending_push.clone(),
                vetoed: Vec::new(),
            };
            let raw_on = stored.on.clone();
            let held_off = stored.held_off.clone();
            let legacy_design_off =
                !stored.health_migrated && legacy_health_design_off(&account.home);
            let now = effective_on(account, stored);
            let mut vetoed: Vec<Kind> = raw_on.into_iter().filter(|k| !now.contains(k)).collect();
            if legacy_design_off && !vetoed.contains(&Kind::Design) {
                vetoed.push(Kind::Design);
            }
            for k in held_off {
                if !vetoed.contains(&k) {
                    vetoed.push(k);
                }
            }
            let meta = StoredMeta { vetoed, ..meta };
            (now, declined, meta)
        }
        None => (Vec::new(), Vec::new(), StoredMeta::default()),
    };
    let Some((next_on, mut next_declined, next_meta)) = edit(now, declined, meta)? else {
        return Ok(());
    };
    next_declined.retain(|k| !next_on.contains(k));
    save_with_meta(account, subject, &next_on, &next_declined, &next_meta)
}

/// Record an explicit local choice (`on` or `declined`) for `kind` under the uploads lock and
/// feature admission lock (when turning off). Requires an active sign-in with a verified subject.
pub fn set_choice(account: &Account, kind: Kind, enabled: bool) -> Result<(), String> {
    let Some(expected) = active_subject_identity(account) else {
        return Err("sign-in has no account subject".into());
    };
    set_choice_for_identity(account, &expected, kind, enabled).map(|_| ())
}

/// Apply an explicit CLI command choice (e.g. `impeccable critiques on|off`) when signed in with a
/// verified subject. Never prompts on stdin, never modifies other upload kinds (such as
/// `Screenshots`), leaves `uploads.json` untouched when `kind` is already in the requested state,
/// and syncs the choice best-effort to `POST /cli/v1/sharing`.
pub fn set_explicit_for_signed_in(io: &Io, kind: Kind, enabled: bool) -> Result<(), String> {
    let Ok(account) = Account::from_env(&io.env) else {
        return Ok(());
    };
    backfill_subject(io, &account, SHARING_DEADLINE);
    let Some(expected) = active_subject_identity(&account) else {
        return Ok(());
    };
    let already_matches = if enabled {
        on_for_subject(&account, &expected.subject).contains(&kind)
            && !is_declined_for_subject(&account, &expected.subject, kind)
    } else {
        !on_for_subject(&account, &expected.subject).contains(&kind)
            && is_declined_for_subject(&account, &expected.subject, kind)
    };
    let mut pushed_rev = read_for_subject(&account, &expected.subject).map_or(0, |s| s.local_rev);
    if !already_matches {
        pushed_rev = set_choice_for_identity(&account, &expected, kind, enabled)?;
    }
    if !io.env.get("CI").is_some_and(|v| !v.is_empty()) {
        push_choice_best_effort(&account, &expected, kind, enabled, pushed_rev);
    }
    Ok(())
}

/// Record a choice for `expected`, verifying under the uploads lock that the active sign-in still
/// matches `expected` and stamping exclusively `expected.subject`. Returns the new `local_rev`.
fn set_choice_for_identity(
    account: &Account,
    expected: &SubjectIdentity,
    kind: Kind,
    enabled: bool,
) -> Result<u64, String> {
    let turning_off = if enabled { &[][..] } else { &[kind][..] };
    let mut saved_rev = 0u64;
    change_within_for_subject(
        account,
        &expected.subject,
        None,
        |mut now, mut declined, mut meta| {
            if active_subject_identity(account).as_ref() != Some(expected) {
                return Err("sign-in changed while saving your choice".into());
            }
            if enabled {
                if !now.contains(&kind) {
                    now.push(kind);
                }
                declined.retain(|k| *k != kind);
            } else {
                now.retain(|k| *k != kind);
                if !declined.contains(&kind) {
                    declined.push(kind);
                }
            }
            meta.local_rev = meta.local_rev.saturating_add(1);
            if !meta.pending_push.contains(&kind) {
                meta.pending_push.push(kind);
            }
            saved_rev = meta.local_rev;
            Ok(Some((now, declined, meta)))
        },
        turning_off,
    )?;
    Ok(saved_rev)
}

/// Whether this is a person at their own terminal: stdin and stderr are terminals, and not CI.
pub fn at_terminal(io: &Io) -> bool {
    io.stdin_is_tty
        && std::io::IsTerminal::is_terminal(&std::io::stderr())
        && !io.env.get("CI").is_some_and(|v| !v.is_empty())
}

/// A yes/no question on stderr; only `y` or `yes` is `Some(true)`. Explicit `n`, `no`, or empty
/// Enter is `Some(false)`. EOF or an unreadable stream returns `None` so nothing is silently saved.
fn ask_stdin(io: &mut Io, question: &str) -> Option<bool> {
    use std::io::Write;
    io.err(&format!("{question} [y/N] "));
    let _ = io.stderr.flush();
    let mut line = String::new();
    match std::io::stdin().read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => match line.trim().to_ascii_lowercase().as_str() {
            "y" | "yes" => Some(true),
            "" | "n" | "no" => Some(false),
            _ => None,
        },
    }
}

/// Ask once, in place, before a Pro/Team feature sends `kind` from this machine.
///
/// - Outside `CI` and telemetry opt-outs, pulls the person's own authenticated Settings from
///   `GET /cli/v1/sharing` first (non-interactive, bounded by `SHARING_DEADLINE`, fail-closed)
///   so turning a kind on or off in Settings takes effect immediately without needing a manual
///   terminal `status` run.
/// - Already enabled (and not opted out) → `true` with no prompt.
/// - Signed out, `CI`, telemetry opt-out, `quiet` (`--quiet`/`--json`/`--github`/hooks), or
///   already declined → `false` silently.
/// - At the person's own terminal → explain what is sent, ask once (`[y/N]`), remember the answer
///   locally, push it best-effort to account Settings, and return `true` only on an explicit yes.
/// - Non-terminal (agent, pipe) → never prompts, never enables on its own; emits at most one
///   Settings hint per sign-in per kind and returns `false`.
pub fn ask_in_place(io: &mut Io, kind: Kind, root: Option<&Path>, quiet: bool) -> bool {
    ask_in_place_within(io, kind, root, quiet, SHARING_DEADLINE)
}

/// [`ask_in_place`] with a caller-supplied maximum wait for the Settings sync.
pub fn ask_in_place_within(
    io: &mut Io,
    kind: Kind,
    root: Option<&Path>,
    quiet: bool,
    max_sync_wait: Duration,
) -> bool {
    let terminal = at_terminal(io);
    ask_in_place_with_budget(io, kind, root, quiet, terminal, max_sync_wait, &mut ask_stdin)
}

/// [`ask_in_place`] with the terminal check and prompt handed in (tests).
pub fn ask_in_place_with(
    io: &mut Io,
    kind: Kind,
    root: Option<&Path>,
    quiet: bool,
    terminal: bool,
    ask: &mut dyn FnMut(&mut Io, &str) -> Option<bool>,
) -> bool {
    ask_in_place_with_budget(io, kind, root, quiet, terminal, SHARING_DEADLINE, ask)
}

fn ask_in_place_with_budget(
    io: &mut Io,
    kind: Kind,
    root: Option<&Path>,
    quiet: bool,
    terminal: bool,
    max_sync_wait: Duration,
    ask: &mut dyn FnMut(&mut Io, &str) -> Option<bool>,
) -> bool {
    if io.env.get("CI").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    let opted_out = |dir: &Path| {
        impeccable_context::telemetry::opt_out_reason(&io.env, &dir.to_string_lossy()).is_some()
    };
    if opted_out(&io.cwd) || root.is_some_and(opted_out) {
        return false;
    }
    let Ok(account) = Account::from_env(&io.env) else {
        return false;
    };
    let Some(login) = Store::new(&account).state().filter(|s| s.signed_in).map(|s| s.login) else {
        return false;
    };
    // A subjectless sign-in may learn its subject in this sync, so the identity is read after it:
    // the same login, with the subject it had or the one it first learned.
    let before = active_subject_identity(&account);
    sync_from_server_for_upload(io, &account, root, max_sync_wait);
    let Some(expected) = active_subject_identity(&account) else {
        return false;
    };
    if expected.login != login || before.as_ref().is_some_and(|b| b != &expected) {
        return false;
    }
    if allowed_in_for_identity(
        &io.env,
        &io.cwd,
        kind,
        root,
        expected.login,
        Some(&expected.subject),
    ) {
        return true;
    }
    if quiet || is_declined_for_subject(&account, &expected.subject, kind) {
        return false;
    }
    if !terminal {
        emit_settings_hint_once(io, &account, expected.login, kind);
        return false;
    }
    let where_to_change = settings_destination(&account);
    match kind.if_no() {
        Some(no) => io.err(&format!(
            "\nWe strongly recommend yes.\nYes: {}\nNo: {no}\nChange this any time in {where_to_change}.\n",
            kind.sends()
        )),
        None => io.err(&format!(
            "\n{}\nChange this any time in {where_to_change}.\n",
            kind.sends()
        )),
    }
    let Some(yes) = ask(io, kind.prompt()) else {
        return false;
    };
    let pushed_rev = match set_choice_for_identity(&account, &expected, kind, yes) {
        Ok(rev) => rev,
        Err(e) => {
            io.err(&format!("Couldn't save your choice ({e}); nothing was sent.\n"));
            return false;
        }
    };
    if yes {
        io.err(&format!(
            "Saved: {} is on. Change this any time in {where_to_change}.\n",
            kind.label()
        ));
    } else {
        io.err(&format!(
            "Okay, {} stays off. Turn it on any time in {where_to_change}.\n",
            kind.label()
        ));
    }
    push_choice_best_effort(&account, &expected, kind, yes, pushed_rev);
    yes
}

fn emit_settings_hint_once(io: &mut Io, account: &Account, login: u64, kind: Kind) {
    let marker = account
        .dir()
        .join(format!("sharing-hint-{}-{login}", kind.id()));
    let _ = crate::store::private_dir(&account.dir());
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    if let Err(e) = opts.open(&marker) {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            return;
        }
    }
    io.err(&format!(
        "Not sent to Impeccable: {} is off. Turn it on in {}.\n",
        kind.label(),
        settings_destination(account),
    ));
}

/// Best-effort sync of a single in-place terminal choice to `POST /cli/v1/sharing` so the app's
/// Settings page reflects what the person answered. Bound to `expected_login` and one shared
/// end-to-end deadline, using an existing unexpired access token only: never prompts Keychain,
/// never rotates a refresh token, and ignores 404/network failures cleanly. On confirmation, clears
/// `kind` from `pendingPush` so subsequent `GET /cli/v1/sharing` syncs can accept newer server edits.
fn push_choice_best_effort(
    account: &Account,
    expected: &SubjectIdentity,
    kind: Kind,
    enabled: bool,
    pushed_local_rev: u64,
) {
    let deadline = Instant::now() + SHARING_DEADLINE;
    let Some(wait) = remaining(deadline) else {
        return;
    };
    let Some(session) = Session::load_for_upload(account, wait) else {
        return;
    };
    if session.state.login != expected.login
        || session.state.subject.as_deref() != Some(expected.subject.as_str())
    {
        return;
    }
    let Some(token) = session.existing_access_token() else {
        return;
    };
    push_kind_with_token(account, expected, &token, kind, enabled, pushed_local_rev, deadline);
}

fn push_kind_with_token(
    account: &Account,
    expected: &SubjectIdentity,
    token: &str,
    kind: Kind,
    enabled: bool,
    pushed_local_rev: u64,
    deadline: Instant,
) {
    let Some(wait) = remaining(deadline) else {
        return;
    };
    let url = format!("{}{SHARING_PATH}", account.issuer);
    let body = json!({
        "version": 1,
        "sharing": { kind.id(): enabled },
    });
    if let Ok(reply) = Client::with_deadline(account, wait).post_json(&url, token, body) {
        let _ = mark_pushed(account, expected, kind, pushed_local_rev, Some(deadline), &reply);
    }
}

fn mark_pushed(
    account: &Account,
    expected: &SubjectIdentity,
    kind: Kind,
    pushed_local_rev: u64,
    deadline: Option<Instant>,
    reply: &Value,
) -> Result<(), String> {
    // Only the service's own confirmation clears a pending choice: version 1 with a numeric
    // `rev`, which every reply to `POST /cli/v1/sharing` carries. A proxy's `200 {}` or an error
    // page keeps the choice pending, so a delayed older GET still cannot overwrite it.
    if reply["version"] != 1 {
        return Ok(());
    }
    let Some(reply_rev) = reply.get("rev").and_then(Value::as_u64) else {
        return Ok(());
    };
    let reply_updated_at = reply
        .get("updatedAt")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    change_within_for_subject(
        account,
        &expected.subject,
        deadline,
        |now, declined, mut meta| {
            if active_subject_identity(account).as_ref() != Some(expected)
                || meta.local_rev != pushed_local_rev
            {
                return Ok(None);
            }
            if !meta.pending_push.contains(&kind) {
                return Ok(None);
            }
            // A confirmation older than the rev this file holds is not this write's.
            if meta.server_rev.is_some_and(|prev| reply_rev < prev) {
                return Ok(None);
            }
            meta.pending_push.retain(|k| *k != kind);
            if meta.pending_push.is_empty() {
                if meta.server_rev.is_none_or(|prev| reply_rev > prev) {
                    meta.server_rev = Some(reply_rev);
                }
                if let Some(ref at) = reply_updated_at {
                    if utc_key(at).is_some()
                        && meta.server_updated_at.as_deref().is_none_or(|prev| strictly_later(Some(at), prev))
                    {
                        meta.server_updated_at = Some(at.clone());
                    }
                }
            }
            Ok(Some((now, declined, meta)))
        },
        &[],
    )
}

/// Best-effort pull of the person's Settings toggles from `GET /cli/v1/sharing` (called after
/// interactive `login` and human `status`). Runs only at the person's own terminal (`at_terminal`),
/// keeping read-only `status --json` / piped `status` pure.
pub fn sync_from_server(io: &Io, account: &Account) {
    sync_from_server_with(io, account, at_terminal(io));
}

/// [`sync_from_server`] with the terminal check handed in (tests).
pub fn sync_from_server_with(io: &Io, account: &Account, terminal: bool) {
    if !terminal {
        return;
    }
    sync_from_server_for_upload(io, account, None, SHARING_DEADLINE);
}

/// Non-terminal-safe pull of the person's own authenticated account Settings from
/// `GET /cli/v1/sharing` before an upload decision (`ask_in_place`, `design_sync`, `critiques`,
/// `critique-frames`, `prototypes`, `setup-report`).
///
/// Never runs in `CI`, under a telemetry opt-out (in `io.cwd` or `root`), or when signed out.
/// Uses `Session::load_for_upload` (strictly non-interactive, never prompts Keychain, never
/// rotates a refresh token) and one shared end-to-end deadline bounded by `SHARING_DEADLINE`.
/// Fails closed on any 404, network error, missing revision/timestamp, stale revision, account
/// switch, or concurrent local change. Must be called without any upload or lifecycle lock held.
pub fn sync_from_server_for_upload(
    io: &Io,
    account: &Account,
    root: Option<&Path>,
    max_wait: Duration,
) {
    let opted_out = |dir: &Path| {
        impeccable_context::telemetry::opt_out_reason(&io.env, &dir.to_string_lossy()).is_some()
    };
    if max_wait.is_zero()
        || io.env.get("CI").is_some_and(|v| !v.is_empty())
        || opted_out(&io.cwd)
        || root.is_some_and(opted_out)
    {
        return;
    }
    let deadline = Instant::now() + max_wait.min(SHARING_DEADLINE);
    // The pull below has to follow the backfill: a new subject clears a legacy `uploads.json`,
    // so the person's Settings can only come back from the server.
    if !backfill_subject(io, account, remaining(deadline).unwrap_or_default()) {
        return;
    }
    let Some(wait) = remaining(deadline) else {
        return;
    };
    let Some(session) = Session::load_for_upload(account, wait) else {
        return;
    };
    let Some(token) = session.existing_access_token() else {
        return;
    };
    let Some(subject) = session
        .state
        .subject
        .clone()
        .filter(|s| is_valid_subject(s))
    else {
        return;
    };
    let expected = SubjectIdentity {
        login: session.state.login,
        subject,
    };
    // Flush any local choices that were saved while offline before pulling server settings so
    // an older server snapshot cannot overwrite an unconfirmed local opt-in or opt-out.
    if active_subject_identity(account).as_ref() == Some(&expected) {
        if let Some(stored) = read_for_subject(account, &expected.subject) {
            if !stored.pending_push.is_empty() {
                let local_rev = stored.local_rev;
                let on_now = effective_on(account, Stored {
                    subject: stored.subject,
                    on: stored.on,
                    declined: stored.declined,
                    health_migrated: stored.health_migrated,
                    screenshots_migrated: stored.screenshots_migrated,
                    local_rev,
                    server_rev: stored.server_rev,
                    server_updated_at: stored.server_updated_at,
                    pending_push: Vec::new(),
                    held_off: Vec::new(),
                });
                for kind in stored.pending_push {
                    push_kind_with_token(
                        account,
                        &expected,
                        &token,
                        kind,
                        on_now.contains(&kind),
                        local_rev,
                        deadline,
                    );
                }
            }
        }
    }
    let start_local_rev = read_for_subject(account, &expected.subject).map_or(0, |s| s.local_rev);
    let Some(wait) = remaining(deadline) else {
        return;
    };
    let url = format!("{}{SHARING_PATH}", account.issuer);
    let Ok(v) = Client::with_deadline(account, wait).get_json(&url, Some(&token)) else {
        return;
    };
    let _ = apply_server_sharing(account, &expected, start_local_rev, Some(deadline), &v);
}

/// A canonical UTC timestamp (`YYYY-MM-DDTHH:MM:SS[.fraction]Z`, as the service's
/// `toISOString()` writes) as a comparable key: the date and time, then the fraction padded to
/// nanoseconds. Anything else (an offset, a missing `Z`, stray text) is None.
fn utc_key(s: &str) -> Option<(&str, u32)> {
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| b.get(r.clone()).is_some_and(|d| d.iter().all(u8::is_ascii_digit));
    let shape = b.len() >= 20
        && digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
        && b[10] == b'T'
        && digits(11..13)
        && b[13] == b':'
        && digits(14..16)
        && b[16] == b':'
        && digits(17..19);
    if !shape || b[b.len() - 1] != b'Z' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s[r].parse::<u32>().unwrap_or(u32::MAX);
    let in_range = (1..=12).contains(&num(5..7))
        && (1..=31).contains(&num(8..10))
        && num(11..13) < 24
        && num(14..16) < 60
        && num(17..19) < 61;
    if !in_range {
        return None;
    }
    let frac = &s[19..s.len() - 1];
    let nanos = match frac.strip_prefix('.') {
        None if frac.is_empty() => 0,
        Some(d) if (1..=9).contains(&d.len()) && d.bytes().all(|c| c.is_ascii_digit()) => {
            format!("{d:0<9}").parse().ok()?
        }
        _ => return None,
    };
    Some((&s[..19], nanos))
}

/// Whether `at` is a canonical UTC timestamp strictly later than `prev`. Fails closed: a missing
/// or non-canonical `at`, or a `prev` that is not canonical, is never later.
fn strictly_later(at: Option<&str>, prev: &str) -> bool {
    match (at.and_then(utc_key), utc_key(prev)) {
        (Some(a), Some(p)) => a > p,
        _ => false,
    }
}

/// Whether `at` is a canonical UTC timestamp no earlier than `prev`. Fails closed like
/// [`strictly_later`].
fn not_earlier(at: Option<&str>, prev: &str) -> bool {
    match (at.and_then(utc_key), utc_key(prev)) {
        (Some(a), Some(p)) => a >= p,
        _ => false,
    }
}

fn apply_server_sharing(
    account: &Account,
    expected: &SubjectIdentity,
    start_local_rev: u64,
    deadline: Option<Instant>,
    v: &Value,
) -> Result<(), String> {
    if v["version"] != 1 {
        return Ok(());
    }
    let Some(sharing) = v["sharing"].as_object() else {
        return Ok(());
    };
    // Require a monotonic ordering token (`rev` or `updatedAt`) so concurrent or delayed replies
    // can never restore an older `true` over a newer opt-out.
    let incoming_rev = v.get("rev").and_then(Value::as_u64);
    let incoming_updated_at = v
        .get("updatedAt")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if incoming_rev.is_none() && incoming_updated_at.is_none() {
        return Ok(());
    }
    let mut updates: Vec<(Kind, bool)> = Vec::new();
    for kind in Kind::ALL {
        if let Some(enabled) = sharing.get(kind.id()).and_then(Value::as_bool) {
            updates.push((kind, enabled));
        }
    }
    if updates.is_empty() {
        return Ok(());
    }
    let turning_off: Vec<Kind> = updates
        .iter()
        .filter_map(|&(k, enabled)| (!enabled).then_some(k))
        .collect();
    change_within_for_subject(
        account,
        &expected.subject,
        deadline,
        |mut now, mut declined, mut meta| {
            // If the person signed out, switched accounts, or recorded a newer local choice while
            // the GET was in flight, never apply this reply.
            if active_subject_identity(account).as_ref() != Some(expected)
                || meta.local_rev != start_local_rev
            {
                return Ok(None);
            }
            // A reply at the very rev this file already holds can still name a kind the file has
            // no choice for at all, written by a build that predates the kind. Settings changes
            // only by moving the rev, so that kind's value is the person's current choice: apply
            // it, and leave every kind the file already decided alone. Older replies stay ignored.
            let same = if let Some(rev) = incoming_rev {
                match meta.server_rev {
                    Some(prev) if rev < prev => return Ok(None),
                    Some(prev) if rev == prev => true,
                    // A file ordered only by `updatedAt` (no `rev` yet) cannot place a numeric rev
                    // against what it holds, so the reply must not be older by time. An equal time
                    // is taken: the file then holds the rev, and every later reply orders by it.
                    None if meta.server_updated_at.as_deref().is_some_and(|prev| {
                        !not_earlier(incoming_updated_at.as_deref(), prev)
                    }) =>
                    {
                        return Ok(None)
                    }
                    _ => {
                        if meta.pending_push.is_empty() {
                            meta.server_rev = Some(rev);
                        }
                        false
                    }
                }
            } else if let Some(ref at) = incoming_updated_at {
                // A timestamp is not a revision: two Settings states can share one, so an equal
                // `updatedAt` stays ignored, as an older one is. Only a numeric `rev` fills. A
                // timestamp that is not canonical UTC cannot be ordered, so it is ignored too.
                let newer = match meta.server_updated_at.as_deref() {
                    Some(prev) => strictly_later(Some(at), prev),
                    None => utc_key(at).is_some(),
                };
                if !newer {
                    return Ok(None);
                }
                false
            } else {
                false
            };
            if !same && meta.pending_push.is_empty() {
                if let Some(at) = incoming_updated_at.clone() {
                    meta.server_updated_at = Some(at);
                }
            }
            // A kind a fail-closed rule keeps off was recorded, even though it is not on now:
            // only a fresh choice or a newer rev may turn it on.
            let unknown = |kind: Kind| {
                !now.contains(&kind) && !declined.contains(&kind) && !meta.vetoed.contains(&kind)
            };
            let apply: Vec<(Kind, bool)> =
                updates.iter().copied().filter(|&(kind, _)| !same || unknown(kind)).collect();
            if apply.is_empty() {
                return Ok(None);
            }
            for &(kind, enabled) in &apply {
                if meta.pending_push.contains(&kind) {
                    continue;
                }
                if enabled {
                    if !now.contains(&kind) {
                        now.push(kind);
                    }
                    declined.retain(|k| *k != kind);
                } else {
                    now.retain(|k| *k != kind);
                    if !declined.contains(&kind) {
                        declined.push(kind);
                    }
                }
            }
            Ok(Some((now, declined, meta)))
        },
        &turning_off,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> (PathBuf, HashMap<String, String>) {
        let dir = std::env::temp_dir().join(format!(
            "impeccable-uploads-{}-{}",
            std::process::id(),
            rand_suffix()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut env = HashMap::new();
        env.insert("HOME".to_string(), dir.display().to_string());
        env.insert(
            "IMPECCABLE_HOME".to_string(),
            dir.join(".impeccable").display().to_string(),
        );
        env.insert(
            "IMPECCABLE_ACCOUNT_URL".to_string(),
            "https://api.impeccable-staging.style".to_string(),
        );
        (dir, env)
    }

    fn rand_suffix() -> String {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        format!("{ts}-{n}")
    }

    fn seed_signed_in(account: &Account, login: u64) {
        seed_signed_in_as(account, login, Some("user-1"));
    }

    fn seed_signed_in_as(account: &Account, login: u64, subject: Option<&str>) {
        crate::store::private_dir(&account.dir()).unwrap();
        let mut state = json!({
            "schema": 1,
            "issuer": account.issuer,
            "backend": "file",
            "generation": login,
            "signed_in": true,
            "token_endpoint": format!("{}/oauth/token", account.issuer),
            "login": login,
        });
        if let Some(sub) = subject {
            state["subject"] = json!(sub);
        }
        crate::store::write_private(
            &account.dir().join("state.json"),
            state.to_string().as_bytes(),
        )
        .unwrap();
    }

    fn id(login: u64, subject: &str) -> SubjectIdentity {
        SubjectIdentity {
            login,
            subject: subject.to_string(),
        }
    }

    #[test]
    fn every_kind_starts_off_and_asks_once_at_a_terminal_only() {
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        seed_signed_in(&account, 1);

        // Starts off and undecided.
        assert!(on(&account).is_empty());
        assert!(Kind::ALL.iter().all(|k| is_undecided(&account, *k)));

        // Non-terminal (agent) never prompts and never turns a switch on; emits Settings hint once.
        let (mut io, cap) = Io::captured("", dir.clone(), env.clone());
        let mut prompted = false;
        assert!(!ask_in_place_with(
            &mut io,
            Kind::Critiques,
            None,
            false,
            false,
            &mut |_, _| {
                prompted = true;
                Some(true)
            }
        ));
        assert!(!prompted);
        assert!(on(&account).is_empty());
        let first_err = String::from_utf8(cap.stderr.borrow().clone()).unwrap();
        assert!(first_err.contains("Settings"), "{first_err}");
        assert!(!first_err.contains("impeccable uploads"), "{first_err}");
        // Second non-terminal call does not repeat the hint.
        let (mut io2, cap2) = Io::captured("", dir.clone(), env.clone());
        assert!(!ask_in_place_with(
            &mut io2,
            Kind::Critiques,
            None,
            false,
            false,
            &mut |_, _| Some(true)
        ));
        assert!(cap2.stderr.borrow().is_empty());

        // Quiet mode at a terminal never prompts and never turns a switch on.
        let (mut io_q, _) = Io::captured("", dir.clone(), env.clone());
        assert!(!ask_in_place_with(
            &mut io_q,
            Kind::Critiques,
            None,
            true,
            true,
            &mut |_, _| Some(true)
        ));
        assert!(on(&account).is_empty());

        // EOF (None) leaves it undecided and off.
        let (mut io_eof, _) = Io::captured("", dir.clone(), env.clone());
        assert!(!ask_in_place_with(
            &mut io_eof,
            Kind::Critiques,
            None,
            false,
            true,
            &mut |_, _| None
        ));
        assert!(is_undecided(&account, Kind::Critiques));

        // Explicit no is remembered and never asks again.
        let (mut io_no, _) = Io::captured("", dir.clone(), env.clone());
        assert!(!ask_in_place_with(
            &mut io_no,
            Kind::Design,
            None,
            false,
            true,
            &mut |_, _| Some(false)
        ));
        assert!(is_declined(&account, Kind::Design));
        let mut asked_again = false;
        assert!(!ask_in_place_with(
            &mut io_no,
            Kind::Design,
            None,
            false,
            true,
            &mut |_, _| {
                asked_again = true;
                Some(true)
            }
        ));
        assert!(!asked_again, "a remembered no must never ask again");

        // Explicit yes enables ONLY that kind (never screenshots).
        let (mut io_yes, _) = Io::captured("", dir.clone(), env.clone());
        let mut asked = String::new();
        assert!(ask_in_place_with(
            &mut io_yes,
            Kind::Critiques,
            None,
            false,
            true,
            &mut |_, q| {
                asked = q.to_string();
                Some(true)
            }
        ));
        assert!(asked.contains("critique"), "{asked}");
        assert_eq!(on(&account), vec![Kind::Critiques]);
        assert!(allowed(&io_yes, Kind::Critiques, None));
        assert!(!allowed(&io_yes, Kind::Screenshots, None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn switches_belong_to_one_account_service_and_a_sign_out_clears_them() {
        let (dir, mut env) = home();
        let staging = Account::from_env(&env).unwrap();
        seed_signed_in(&staging, 1);
        seed(&staging, &[Kind::Critiques]);
        env.remove("IMPECCABLE_ACCOUNT_URL");
        let prod = Account::from_env(&env).unwrap();
        seed_signed_in(&prod, 1);
        assert!(on(&prod).is_empty());
        clear(&staging);
        assert!(on(&staging).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_telemetry_opt_out_beats_an_on_switch() {
        let (dir, mut env) = home();
        let account = Account::from_env(&env).unwrap();
        seed_signed_in(&account, 1);
        seed(&account, &Kind::ALL);
        let (io, _) = Io::captured("", dir.clone(), env.clone());
        assert!(allowed(&io, Kind::Design, None));
        env.insert("DO_NOT_TRACK".into(), "1".into());
        let (io, _) = Io::captured("", dir.clone(), env);
        assert!(!allowed(&io, Kind::Design, None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reading_switches_never_writes_or_enables_screenshots_and_migrated_files_fail_closed() {
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        seed_signed_in(&account, 1);
        let file = path(&account);

        // A legacy subject-less uploads.json (even with a matching login) fails closed without mutating on read.
        let legacy = br#"{"login":1,"on":["critiques"],"healthMigrated":true}"#;
        crate::store::write_private(&file, legacy).unwrap();
        assert!(on(&account).is_empty(), "subject-less uploads.json must fail closed");
        assert_eq!(std::fs::read(&file).unwrap(), legacy);

        let before = br#"{"subject":"user-1","on":["critiques"],"healthMigrated":true}"#;
        crate::store::write_private(&file, before).unwrap();
        assert_eq!(on(&account), vec![Kind::Critiques]);
        assert_eq!(std::fs::read(&file).unwrap(), before);

        let migrated =
            br#"{"subject":"user-1","on":["critiques","screenshots"],"healthMigrated":true,"screenshotsMigrated":true}"#;
        crate::store::write_private(&file, migrated).unwrap();
        assert_eq!(on(&account), vec![Kind::Critiques]);
        assert!(!on(&account).contains(&Kind::Screenshots));
        assert!(is_undecided(&account, Kind::Screenshots));
        assert_eq!(std::fs::read(&file).unwrap(), migrated);

        // Answering yes for another kind MUST NOT silently enable migrated screenshots.
        set_choice(&account, Kind::Design, true).unwrap();
        assert_eq!(on(&account), vec![Kind::Design, Kind::Critiques]);
        assert!(!on(&account).contains(&Kind::Screenshots));

        // Explicit opt-in for screenshots enables it cleanly.
        set_choice(&account, Kind::Screenshots, true).unwrap();
        assert_eq!(
            on(&account),
            vec![Kind::Design, Kind::Critiques, Kind::Screenshots]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_health_json_off_applies_without_mutating_on_read_and_never_turns_anything_on() {
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        seed_signed_in(&account, 1);
        let imp_home = dir.join(".impeccable");
        std::fs::create_dir_all(&imp_home).unwrap();
        std::fs::write(imp_home.join("health.json"), br#"{"design":false}"#).unwrap();

        assert!(on(&account).is_empty());
        assert!(!path(&account).exists());
        assert!(is_declined(&account, Kind::Design));

        let pre = br#"{"subject":"user-1","on":["design","critiques"]}"#;
        crate::store::write_private(&path(&account), pre).unwrap();
        assert_eq!(on(&account), vec![Kind::Critiques]);
        assert_eq!(std::fs::read(path(&account)).unwrap(), pre);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn account_switch_mid_prompt_never_saves_to_the_new_account() {
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        seed_signed_in_as(&account, 10, Some("user-a"));
        let (mut io, _) = Io::captured("", dir.clone(), env);
        let switched = ask_in_place_with(
            &mut io,
            Kind::Design,
            None,
            false,
            true,
            &mut |_, _| {
                // Another terminal signs in as account B before the person hits y.
                seed_signed_in_as(&account, 11, Some("user-b"));
                Some(true)
            },
        );
        assert!(!switched, "mid-prompt account switch must not enable the new account");
        assert!(on(&account).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn server_sharing_sync_requires_newer_revision_and_respects_local_changes() {
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        seed_signed_in(&account, 5);
        seed(&account, &[Kind::Design]);

        // Unknown version or payload without rev/updatedAt is ignored fail-closed.
        apply_server_sharing(&account, &id(5, "user-1"), 0, None, &json!({ "version": 99, "rev": 1, "sharing": { "critiques": true } })).unwrap();
        apply_server_sharing(&account, &id(5, "user-1"), 0, None, &json!({ "version": 1, "sharing": { "critiques": true } })).unwrap();
        assert_eq!(on(&account), vec![Kind::Design]);

        // Newer rev 2 applies cleanly.
        apply_server_sharing(
            &account,
            &id(5, "user-1"),
            0,
            None,
            &json!({
                "version": 1,
                "rev": 2,
                "sharing": { "design": false, "critiques": true, "screenshots": null }
            }),
        )
        .unwrap();
        assert_eq!(on(&account), vec![Kind::Critiques]);
        assert!(is_declined(&account, Kind::Design));
        assert!(is_undecided(&account, Kind::Screenshots));

        // Out-of-order older rev 1 or duplicate rev 2 cannot restore an earlier `true`.
        apply_server_sharing(
            &account,
            &id(5, "user-1"),
            0,
            None,
            &json!({ "version": 1, "rev": 1, "sharing": { "design": true } }),
        )
        .unwrap();
        assert!(!on(&account).contains(&Kind::Design));

        // A local opt-out while a GET was in flight bumps localRev, so the stale GET is ignored.
        let before_local = read_raw(&account).unwrap().local_rev;
        set_choice(&account, Kind::Critiques, false).unwrap();
        apply_server_sharing(
            &account,
            &id(5, "user-1"),
            before_local,
            None,
            &json!({ "version": 1, "rev": 3, "sharing": { "critiques": true } }),
        )
        .unwrap();
        assert!(!on(&account).contains(&Kind::Critiques));

        // Stale login (after sign-out/re-login) never overwrites the new sign-in's choices.
        let cur_local = read_raw(&account).unwrap().local_rev;
        seed_signed_in(&account, 6);
        apply_server_sharing(
            &account,
            &id(5, "user-1"),
            cur_local,
            None,
            &json!({ "version": 1, "rev": 4, "sharing": { "screenshots": true } }),
        )
        .unwrap();
        assert!(!on(&account).contains(&Kind::Screenshots));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn same_revision_fills_only_kinds_the_file_never_recorded() {
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        seed_signed_in(&account, 5);

        // A build that did not know `screenshots` recorded rev 5 with critiques on and design off.
        apply_server_sharing(
            &account,
            &id(5, "user-1"),
            0,
            None,
            &json!({ "version": 1, "rev": 5, "sharing": { "critiques": true, "design": false } }),
        )
        .unwrap();
        assert_eq!(on(&account), vec![Kind::Critiques]);
        assert!(is_undecided(&account, Kind::Screenshots));

        // The same rev 5 also names screenshots on: Settings could only have it at rev 5 already,
        // so it applies, while the kinds the file decided stay as they are.
        apply_server_sharing(
            &account,
            &id(5, "user-1"),
            0,
            None,
            &json!({
                "version": 1,
                "rev": 5,
                "sharing": { "critiques": false, "design": true, "screenshots": true }
            }),
        )
        .unwrap();
        assert!(on(&account).contains(&Kind::Screenshots));
        assert!(on(&account).contains(&Kind::Critiques), "a decided kind is not rewritten at the same rev");
        assert!(is_declined(&account, Kind::Design));
        assert_eq!(read_raw(&account).unwrap().server_rev, Some(5));

        // An older rev still changes nothing, even for a kind the file never recorded.
        apply_server_sharing(
            &account,
            &id(5, "user-1"),
            0,
            None,
            &json!({ "version": 1, "rev": 4, "sharing": { "prototypes": true } }),
        )
        .unwrap();
        assert!(is_undecided(&account, Kind::Prototypes));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn same_revision_never_turns_on_a_kind_a_fail_closed_rule_keeps_off() {
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        seed_signed_in(&account, 5);
        let imp_home = dir.join(".impeccable");
        std::fs::create_dir_all(&imp_home).unwrap();
        std::fs::write(imp_home.join("health.json"), br#"{"design":false}"#).unwrap();

        // An older build turned screenshots on by itself and marked it migrated; a legacy
        // health.json turned design off. Neither is on now, and a reply at the same rev must not
        // turn them on, whether or not the file lists design.
        for listed in [r#""critiques","screenshots","design""#, r#""critiques","screenshots""#] {
            let file = format!(
                r#"{{"subject":"user-1","on":[{listed}],"screenshotsMigrated":true,"serverRev":5}}"#
            );
            crate::store::write_private(&path(&account), file.as_bytes()).unwrap();
            assert_eq!(on(&account), vec![Kind::Critiques]);
            apply_server_sharing(
                &account,
                &id(5, "user-1"),
                0,
                None,
                &json!({
                    "version": 1,
                    "rev": 5,
                    "sharing": { "critiques": true, "screenshots": true, "design": true }
                }),
            )
            .unwrap();
            assert_eq!(on(&account), vec![Kind::Critiques], "files listed {listed}");
        }

        // The hold outlives the next write: a local choice on another kind, then a same-rev
        // reply, still leaves screenshots and design off (and screenshots still undecided).
        for listed in [r#""critiques","screenshots","design""#, r#""critiques","screenshots""#] {
            let file = format!(
                r#"{{"subject":"user-1","on":[{listed}],"screenshotsMigrated":true,"serverRev":5}}"#
            );
            crate::store::write_private(&path(&account), file.as_bytes()).unwrap();
            set_choice(&account, Kind::Prototypes, true).unwrap();
            let saved = std::fs::read_to_string(path(&account)).unwrap();
            assert!(!saved.contains("screenshotsMigrated"), "{saved}");
            for _ in 0..2 {
                apply_server_sharing(
                    &account,
                    &id(5, "user-1"),
                    read_raw(&account).unwrap().local_rev,
                    None,
                    &json!({
                        "version": 1,
                        "rev": 5,
                        "sharing": { "screenshots": true, "design": true, "critiques": true }
                    }),
                )
                .unwrap();
            }
            let now = on(&account);
            assert!(!now.contains(&Kind::Screenshots), "files listed {listed}: {now:?}");
            assert!(!now.contains(&Kind::Design), "files listed {listed}: {now:?}");
            assert!(is_undecided(&account, Kind::Screenshots));
        }

        // A newer rev is a fresh server-side choice and still applies.
        apply_server_sharing(
            &account,
            &id(5, "user-1"),
            read_raw(&account).unwrap().local_rev,
            None,
            &json!({ "version": 1, "rev": 6, "sharing": { "screenshots": true } }),
        )
        .unwrap();
        assert!(on(&account).contains(&Kind::Screenshots));
        assert_eq!(read_raw(&account).unwrap().held_off, vec![Kind::Design], "a newer rev clears only the kinds it names");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_timestamp_only_reply_is_ordered_as_a_utc_instant() {
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        seed_signed_in(&account, 5);
        crate::store::write_private(
            &path(&account),
            br#"{"subject":"user-1","on":["critiques"],"declined":["screenshots"],"healthMigrated":true,"serverUpdatedAt":"2026-12-29T12:00:00Z"}"#,
        )
        .unwrap();
        // 12:30+01:00 is 11:30 UTC, older than the file: it sorts later as text but must not apply.
        for at in ["2026-12-29T12:30:00+01:00", "2026-12-29T12:00:00.000Z", "garbage"] {
            apply_server_sharing(
                &account,
                &id(5, "user-1"),
                0,
                None,
                &json!({ "version": 1, "updatedAt": at, "sharing": { "screenshots": true } }),
            )
            .unwrap();
            assert!(is_declined(&account, Kind::Screenshots), "{at} must not apply");
        }
        apply_server_sharing(
            &account,
            &id(5, "user-1"),
            0,
            None,
            &json!({ "version": 1, "updatedAt": "2026-12-29T12:00:00.001Z", "sharing": { "screenshots": true } }),
        )
        .unwrap();
        assert!(on(&account).contains(&Kind::Screenshots));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_equal_timestamp_without_a_rev_never_fills_a_kind() {
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        seed_signed_in(&account, 5);
        let at = "2026-12-29T10:00:00Z";
        apply_server_sharing(
            &account,
            &id(5, "user-1"),
            0,
            None,
            &json!({ "version": 1, "updatedAt": at, "sharing": { "critiques": true } }),
        )
        .unwrap();
        assert_eq!(on(&account), vec![Kind::Critiques]);
        apply_server_sharing(
            &account,
            &id(5, "user-1"),
            0,
            None,
            &json!({ "version": 1, "updatedAt": at, "sharing": { "screenshots": true } }),
        )
        .unwrap();
        assert!(is_undecided(&account, Kind::Screenshots));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn utc_timestamps_compare_by_instant_and_anything_else_is_never_later() {
        let at = |a: &str, p: &str| strictly_later(Some(a), p);
        assert!(at("2026-12-29T12:00:00.500Z", "2026-12-29T12:00:00Z"));
        assert!(!at("2026-12-29T12:00:00Z", "2026-12-29T12:00:00.500Z"));
        assert!(at("2026-12-29T12:00:00.1Z", "2026-12-29T12:00:00.099Z"));
        assert!(!at("2026-12-29T12:00:00.000Z", "2026-12-29T12:00:00Z"));
        assert!(!at("2026-12-29T13:00:00+01:00", "2026-12-29T11:00:00Z"));
        assert!(!at("2026-12-29T13:00:00Z", "2026-12-29 11:00:00"));
        assert!(!at("2026-12-29T13:00:00.Z", "2026-12-29T11:00:00Z"));
        assert!(!at("2026-99-99T99:99:99Z", "2026-12-29T11:00:00Z"));
        assert!(!at("2026-12-29T24:00:00Z", "2026-12-29T11:00:00Z"));
        assert!(!strictly_later(None, "2026-12-29T11:00:00Z"));
    }

    #[test]
    fn a_rev_reply_to_a_file_ordered_only_by_time_must_not_be_older_by_time() {
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        seed_signed_in(&account, 5);
        // A file an earlier exchange ordered only by `updatedAt`, with screenshots turned off.
        crate::store::write_private(
            &path(&account),
            br#"{"subject":"user-1","on":["critiques"],"declined":["screenshots"],"healthMigrated":true,"serverUpdatedAt":"2026-12-29T12:00:00Z"}"#,
        )
        .unwrap();
        let stale = |reply: Value| {
            apply_server_sharing(&account, &id(5, "user-1"), 0, None, &reply).unwrap();
            assert!(is_declined(&account, Kind::Screenshots), "{reply} must not apply");
            assert_eq!(read_raw(&account).unwrap().server_rev, None);
        };
        stale(json!({ "version": 1, "rev": 1, "sharing": { "screenshots": true } }));
        stale(json!({ "version": 1, "rev": 1, "updatedAt": "2026-12-29T11:00:00Z", "sharing": { "screenshots": true } }));
        stale(json!({ "version": 1, "rev": 1, "updatedAt": "2026-12-29T11:59:59.999Z", "sharing": { "screenshots": true } }));
        // Later in fact but not canonical UTC: fails closed rather than trusting string order.
        stale(json!({ "version": 1, "rev": 1, "updatedAt": "2026-12-29T05:00:01-07:00", "sharing": { "screenshots": true } }));

        // Not older by time (here the same instant, as a second write within one millisecond
        // would give): it applies, and from then on the file is ordered by rev.
        apply_server_sharing(
            &account,
            &id(5, "user-1"),
            0,
            None,
            &json!({ "version": 1, "rev": 4, "updatedAt": "2026-12-29T12:00:00.000Z", "sharing": { "screenshots": true } }),
        )
        .unwrap();
        assert!(on(&account).contains(&Kind::Screenshots));
        assert_eq!(read_raw(&account).unwrap().server_rev, Some(4));

        // A confirmation older than the rev the file now holds is not this write's: still pending.
        let pushed = set_choice_for_identity(&account, &id(5, "user-1"), Kind::Screenshots, false).unwrap();
        let ack = |rev: u64| {
            mark_pushed(&account, &id(5, "user-1"), Kind::Screenshots, pushed, None, &json!({ "version": 1, "rev": rev }))
                .unwrap();
            read_raw(&account).unwrap().pending_push.contains(&Kind::Screenshots)
        };
        assert!(ack(3), "an older rev must not clear pendingPush");
        assert!(!ack(5));
        assert_eq!(read_raw(&account).unwrap().server_rev, Some(5));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsent_offline_choice_survives_server_sync_until_confirmed() {
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        seed_signed_in(&account, 7);

        // Save explicit local consent while offline (no serverRev yet, POST fails).
        let pushed_rev = set_choice_for_identity(&account, &id(7, "user-1"), Kind::Critiques, true).unwrap();
        assert!(on(&account).contains(&Kind::Critiques));
        assert!(read_raw(&account).unwrap().pending_push.contains(&Kind::Critiques));

        // Next online sync fetches the server's unchanged `critiques: false` while POST still hasn't confirmed:
        // local consent for Critiques MUST be preserved, while non-pending kinds still apply.
        apply_server_sharing(
            &account,
            &id(7, "user-1"),
            pushed_rev,
            None,
            &json!({ "version": 1, "rev": 1, "sharing": { "critiques": false, "design": true } }),
        )
        .unwrap();
        assert!(on(&account).contains(&Kind::Critiques), "unsent local opt-in must not be overwritten");
        assert!(on(&account).contains(&Kind::Design), "non-pending server toggle still applies");
        assert!(read_raw(&account).unwrap().pending_push.contains(&Kind::Critiques));

        // A reply that is not the service's confirmation (a proxy's `{}`, no version, or no rev)
        // keeps the choice pending.
        for reply in [
            json!({}),
            json!({ "rev": 2 }),
            json!({ "version": 1 }),
            json!({ "version": 1, "updatedAt": "2026-12-29T10:00:00Z" }),
        ] {
            mark_pushed(&account, &id(7, "user-1"), Kind::Critiques, pushed_rev, None, &reply).unwrap();
            assert!(
                read_raw(&account).unwrap().pending_push.contains(&Kind::Critiques),
                "{reply} must not clear pendingPush"
            );
        }

        // Once the POST confirms (rev 2), pendingPush clears and a later Settings opt-out (rev 3) applies.
        mark_pushed(
            &account,
            &id(7, "user-1"),
            Kind::Critiques,
            pushed_rev,
            None,
            &json!({ "version": 1, "rev": 2 }),
        )
        .unwrap();
        assert!(read_raw(&account).unwrap().pending_push.is_empty());
        apply_server_sharing(
            &account,
            &id(7, "user-1"),
            pushed_rev,
            None,
            &json!({ "version": 1, "rev": 3, "sharing": { "critiques": false } }),
        )
        .unwrap();
        assert!(!on(&account).contains(&Kind::Critiques));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn consent_is_keyed_per_subject_and_fails_closed_across_switches_and_legacy_files() {
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        let (mut io, _) = Io::captured("", dir.clone(), env);

        // Account A (subject "user-a", login 1) opts into Critiques, declines Design (offline pendingPush).
        seed_signed_in_as(&account, 1, Some("user-a"));
        let rev_a = set_choice_for_identity(&account, &id(1, "user-a"), Kind::Critiques, true).unwrap();
        let _ = set_choice_for_identity(&account, &id(1, "user-a"), Kind::Design, false).unwrap();
        assert_eq!(read_raw(&account).unwrap().subject.as_deref(), Some("user-a"));
        assert!(on(&account).contains(&Kind::Critiques));
        assert!(allowed_for_identity(&io, Kind::Critiques, None, 1, Some("user-a")));
        assert!(is_declined(&account, Kind::Design));
        assert!(rev_a >= 1);

        // Same-person re-login (subject "user-a", login 2) keeps declines and pendingPush!
        seed_signed_in_as(&account, 2, Some("user-a"));
        clear_unless_same_subject(&account, Some("user-a"), Some("user-a"));
        assert!(on(&account).contains(&Kind::Critiques));
        assert!(is_declined(&account, Kind::Design));
        assert!(read_raw(&account).unwrap().pending_push.contains(&Kind::Design));
        // An in-flight upload that started on login 1 fails its identity check once login moved to 2.
        assert!(!allowed_for_identity(&io, Kind::Critiques, None, 1, Some("user-a")));
        assert!(allowed_for_identity(&io, Kind::Critiques, None, 2, Some("user-a")));

        // Account B (subject "user-b", login 3) takes over without uploads.json being cleared (crash/race):
        // Account A's consent, declines, and pendingPush must fail closed as absent for Account B.
        seed_signed_in_as(&account, 3, Some("user-b"));
        assert!(on(&account).is_empty(), "Account B must not inherit Account A's upload consent");
        assert!(!allowed(&io, Kind::Critiques, None));
        assert!(!allowed_for_identity(&io, Kind::Critiques, None, 2, Some("user-a")));
        assert!(!is_declined(&account, Kind::Design));
        assert!(is_undecided(&account, Kind::Critiques));

        // clear_unless_same_subject clears on subject change AND when next_subject is None (older server).
        clear_unless_same_subject(&account, Some("user-a"), Some("user-b"));
        assert!(!path(&account).exists());

        // Legacy file without subject fails closed when signed in with a subject.
        crate::store::write_private(
            &path(&account),
            br#"{"login":3,"on":["critiques"],"pendingPush":["critiques"],"healthMigrated":true}"#,
        )
        .unwrap();
        assert!(on(&account).is_empty(), "subject-less file must fail closed when state has subject");

        // Recording Account B's own choice starts clean at subject "user-b" without carrying A's kinds.
        let _ = set_choice_for_identity(&account, &id(3, "user-b"), Kind::Setup, true).unwrap();
        let stored_b = read_raw(&account).unwrap();
        assert_eq!(stored_b.subject.as_deref(), Some("user-b"));
        assert_eq!(on(&account), vec![Kind::Setup]);
        assert!(!on(&account).contains(&Kind::Critiques));
        assert!(!stored_b.pending_push.contains(&Kind::Critiques));

        // Without a server subject (older server), nothing is read, persisted, or allowed,
        // and clear_unless_same_subject keeps the existing subject-bound file intact on disk
        // (unreadable while sub is absent) so a later refresh supplying the same sub preserves
        // any pending refusal while a different sub clears it.
        seed_signed_in_as(&account, 4, None);
        clear_unless_same_subject(&account, Some("user-b"), None);
        assert!(
            path(&account).exists(),
            "unknown next subject must not delete an existing subject-bound uploads.json"
        );
        assert!(on(&account).is_empty());
        assert!(!allowed(&io, Kind::Setup, None));
        assert!(!allowed_for_identity(&io, Kind::Setup, None, 4, None));
        assert!(set_choice(&account, Kind::Critiques, true).is_err());
        assert!(!ask_in_place_with(&mut io, Kind::Critiques, None, false, true, &mut |_, _| Some(true)));
        // Once sub = "user-b" returns (e.g. via refresh), user-b's choices are readable again.
        seed_signed_in_as(&account, 4, Some("user-b"));
        clear_unless_same_subject(&account, None, Some("user-b"));
        assert_eq!(on(&account), vec![Kind::Setup]);
        // A different verified subject ("user-c") clears user-b's file.
        clear_unless_same_subject(&account, None, Some("user-c"));
        assert!(!path(&account).exists(), "a different verified subject must clear uploads.json");

        // Signing out makes subject-bound consent fail closed even if uploads.json remains on disk.
        seed_signed_in_as(&account, 5, Some("user-b"));
        let _ = set_choice_for_identity(&account, &id(5, "user-b"), Kind::Setup, true).unwrap();
        let signed_out = json!({
            "schema": 1,
            "issuer": account.issuer,
            "backend": "file",
            "generation": 6,
            "signed_in": false,
            "token_endpoint": format!("{}/oauth/token", account.issuer),
            "login": 0,
        });
        crate::store::write_private(
            &account.dir().join("state.json"),
            signed_out.to_string().as_bytes(),
        )
        .unwrap();
        assert!(on(&account).is_empty());
        assert!(!allowed(&io, Kind::Setup, None));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
