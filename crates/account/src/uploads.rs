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
use std::time::Duration;

const SHARING_PATH: &str = "/cli/v1/sharing";
const SHARING_DEADLINE: Duration = Duration::from_secs(2);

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
            Kind::Screenshots => "After a saved critique of a web page: a desktop and a phone screenshot of that page, localhost included, taken by a browser on this machine.",
            Kind::Prototypes => "Each prototype you accept: its target path, how many variants it had, when, and the repository's key.",
            Kind::Setup => "Once a day: this device's id, its OS, the CLI, engine and skill versions, and which agents have Impeccable's hooks, MCP servers and instructions.",
        }
    }

    /// One-line plain question asked once in place at the person's own terminal.
    pub fn prompt(self) -> &'static str {
        match self {
            Kind::Design => "Save your DESIGN.md to your Impeccable account when it changes?",
            Kind::Critiques => "Save your critique and audit reports to your Impeccable account?",
            Kind::Screenshots => "Attach desktop and phone screenshots to your saved web critiques?",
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

struct Stored {
    on: Vec<Kind>,
    declined: Vec<Kind>,
    health_migrated: bool,
    screenshots_migrated: bool,
}

fn read_raw(account: &Account) -> Option<Stored> {
    let bytes = crate::store::read_private(&path(account)).ok()??;
    let v = serde_json::from_slice::<Value>(&bytes).ok()?;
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
    Some(Stored {
        on,
        declined,
        health_migrated,
        screenshots_migrated,
    })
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

/// The kinds switched on for this account service. Missing or unreadable: none.
/// Pure read: never writes `uploads.json` and never turns any switch on.
pub fn on(account: &Account) -> Vec<Kind> {
    let Some(stored) = read_raw(account) else {
        return Vec::new();
    };
    effective_on(account, stored)
}

/// Whether the person already declined (or turned off) `kind` for this account service.
/// Pure read: never writes `uploads.json`.
pub fn is_declined(account: &Account, kind: Kind) -> bool {
    let Some(stored) = read_raw(account) else {
        return kind == Kind::Design && legacy_health_design_off(&account.home);
    };
    if stored.declined.contains(&kind) {
        return true;
    }
    kind == Kind::Design && !stored.health_migrated && legacy_health_design_off(&account.home)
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

fn save_with(account: &Account, kinds: &[Kind], declined: &[Kind]) -> Result<(), String> {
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
    let mut doc = json!({ "on": ids, "healthMigrated": true });
    if !declined_ids.is_empty() {
        doc["declined"] = json!(declined_ids);
    }
    crate::store::write_private(&path(account), doc.to_string().as_bytes())
}

fn save(account: &Account, kinds: &[Kind]) -> Result<(), String> {
    save_with(account, kinds, &[])
}

/// Whether this machine holds a sign-in (the stored state only: no Keychain prompt, no network).
pub fn signed_in(io: &Io) -> bool {
    Account::from_env(&io.env).is_ok_and(|a| is_signed_in(&a))
}

/// One-line Settings hint printed by per-feature status commands when a kind is still off.
pub fn still_off(io: &Io, kind: Kind) -> Option<String> {
    let account = Account::from_env(&io.env).ok()?;
    (signed_in(io) && !on(&account).contains(&kind)).then(|| {
        format!(
            "Nothing is sent until you turn on {} in {}.\n",
            kind.label(),
            settings_destination(&account),
        )
    })
}

/// Switch `kinds` on with no question asked: only for tests, which stand in for a person who said
/// yes. No command reaches it.
#[doc(hidden)]
pub fn seed(account: &Account, kinds: &[Kind]) {
    let mut now = on(account);
    now.extend(
        kinds
            .iter()
            .filter(|k| !now.contains(k))
            .copied()
            .collect::<Vec<_>>(),
    );
    save(account, &now).expect("uploads.json");
}

/// Every switch off: a sign-out's, so the next sign-in chooses again. Under the uploads lock, so a
/// change already reading the switches can't write them back after this. A lock that never frees
/// still clears.
pub fn clear(account: &Account) {
    let _lock = Store::uploads_lock_for(&account.home, Duration::from_secs(3));
    let _ = std::fs::remove_file(path(account));
    if let Ok(entries) = std::fs::read_dir(account.dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("sharing-hint-") || name.starts_with("uploads-") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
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

/// Change the switches under the uploads lock. Turning a kind off also waits for that kind's own
/// upload lock (as `critiques off` does), so an upload already past its last check finishes first
/// and none starts after `off` returns.
fn change(
    account: &Account,
    edit: impl FnOnce(Vec<Kind>, Vec<Kind>) -> (Vec<Kind>, Vec<Kind>),
    turning_off: &[Kind],
) -> Result<(), String> {
    let wait = Duration::from_secs(3);
    let _design = if turning_off.contains(&Kind::Design) {
        Some(Store::design_lock_for(&account.home, wait)?)
    } else {
        None
    };
    let _critique = if turning_off
        .iter()
        .any(|k| matches!(k, Kind::Critiques | Kind::Screenshots))
    {
        Some(Store::critique_lock_for(&account.home, wait)?)
    } else {
        None
    };
    let _lock = Store::uploads_lock_for(&account.home, wait)?;
    let (now, declined) = match read_raw(account) {
        Some(stored) => {
            let declined = stored.declined.clone();
            (effective_on(account, stored), declined)
        }
        None => (Vec::new(), Vec::new()),
    };
    let (next_on, mut next_declined) = edit(now, declined);
    next_declined.retain(|k| !next_on.contains(k));
    save_with(account, &next_on, &next_declined)
}

/// Record an explicit local choice (`on` or `declined`) for `kind` under the uploads lock and
/// feature admission lock (when turning off).
pub fn set_choice(account: &Account, kind: Kind, enabled: bool) -> Result<(), String> {
    let turning_off = if enabled { &[][..] } else { &[kind][..] };
    change(
        account,
        |mut now, mut declined| {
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
            (now, declined)
        },
        turning_off,
    )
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
/// - Already enabled (and not opted out) → `true` with no prompt.
/// - Signed out, `CI`, telemetry opt-out, `quiet` (`--quiet`/`--json`/`--github`/hooks), or
///   already declined → `false` silently.
/// - At the person's own terminal → explain what is sent, ask once (`[y/N]`), remember the answer
///   locally, push it best-effort to account Settings, and return `true` only on an explicit yes.
/// - Non-terminal (agent, pipe) → never prompts, never enables; emits at most one Settings hint
///   per sign-in per kind and returns `false`.
pub fn ask_in_place(io: &mut Io, kind: Kind, root: Option<&Path>, quiet: bool) -> bool {
    let terminal = at_terminal(io);
    ask_in_place_with(io, kind, root, quiet, terminal, &mut ask_stdin)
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
    if allowed(io, kind, root) {
        return true;
    }
    if quiet || io.env.get("CI").is_some_and(|v| !v.is_empty()) {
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
    let Some(login) = current_login(&account) else {
        return false;
    };
    if is_declined(&account, kind) {
        return false;
    }
    if !terminal {
        emit_settings_hint_once(io, &account, login, kind);
        return false;
    }
    let where_to_change = settings_destination(&account);
    io.err(&format!(
        "\n{}\nChange this any time in {where_to_change}.\n",
        kind.sends()
    ));
    let Some(yes) = ask(io, kind.prompt()) else {
        return false;
    };
    if let Err(e) = set_choice(&account, kind, yes) {
        io.err(&format!("Couldn't save your choice ({e}); nothing was sent.\n"));
        return false;
    }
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
    push_choice_best_effort(&account, kind, yes);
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
/// Settings page reflects what the person answered. Uses an existing unexpired access token only:
/// never prompts Keychain, never rotates a refresh token, and ignores 404/network failures cleanly.
fn push_choice_best_effort(account: &Account, kind: Kind, enabled: bool) {
    let Some(session) = Session::load_for_upload(account, SHARING_DEADLINE) else {
        return;
    };
    let Some(token) = session.existing_access_token() else {
        return;
    };
    let url = format!("{}{SHARING_PATH}", account.issuer);
    let body = json!({
        "version": 1,
        "sharing": { kind.id(): enabled },
    });
    let _ = Client::with_deadline(account, SHARING_DEADLINE).post_json(&url, &token, body);
}

/// Best-effort pull of the person's Settings toggles from `GET /cli/v1/sharing` (called after
/// `login` and on `status`). Fails closed: any missing route (404), network error, or unreadable
/// response leaves `uploads.json` untouched and never turns any switch on.
pub fn sync_from_server(account: &Account) {
    let Some(session) = Session::load_for_upload(account, SHARING_DEADLINE) else {
        return;
    };
    let Some(token) = session.existing_access_token() else {
        return;
    };
    let expected_login = session.state.login;
    let url = format!("{}{SHARING_PATH}", account.issuer);
    let Ok(v) = Client::with_deadline(account, SHARING_DEADLINE).get_json(&url, Some(&token)) else {
        return;
    };
    let _ = apply_server_sharing(account, expected_login, &v);
}

fn apply_server_sharing(account: &Account, expected_login: u64, v: &Value) -> Result<(), String> {
    if v["version"] != 1 {
        return Ok(());
    }
    let Some(sharing) = v["sharing"].as_object() else {
        return Ok(());
    };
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
    change(
        account,
        |mut now, mut declined| {
            // If the person signed out or switched accounts while the GET was in flight,
            // never apply the earlier sign-in's settings to the new state.
            if current_login(account) != Some(expected_login) {
                return (now, declined);
            }
            for &(kind, enabled) in &updates {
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
            (now, declined)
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
        crate::store::private_dir(&account.dir()).unwrap();
        let state = json!({
            "schema": 1,
            "issuer": account.issuer,
            "backend": "file",
            "generation": 1,
            "signed_in": true,
            "token_endpoint": format!("{}/oauth/token", account.issuer),
            "login": login,
        });
        crate::store::write_private(
            &account.dir().join("state.json"),
            state.to_string().as_bytes(),
        )
        .unwrap();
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
        seed(&staging, &[Kind::Critiques]);
        env.remove("IMPECCABLE_ACCOUNT_URL");
        let prod = Account::from_env(&env).unwrap();
        assert!(on(&prod).is_empty());
        clear(&staging);
        assert!(on(&staging).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_telemetry_opt_out_beats_an_on_switch() {
        let (dir, mut env) = home();
        let account = Account::from_env(&env).unwrap();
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
        crate::store::private_dir(&account.dir()).unwrap();
        let file = path(&account);

        let before = br#"{"on":["critiques"],"healthMigrated":true}"#;
        crate::store::write_private(&file, before).unwrap();
        assert_eq!(on(&account), vec![Kind::Critiques]);
        assert_eq!(std::fs::read(&file).unwrap(), before);

        let migrated =
            br#"{"on":["critiques","screenshots"],"healthMigrated":true,"screenshotsMigrated":true}"#;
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
        let imp_home = dir.join(".impeccable");
        std::fs::create_dir_all(&imp_home).unwrap();
        std::fs::write(imp_home.join("health.json"), br#"{"design":false}"#).unwrap();

        assert!(on(&account).is_empty());
        assert!(!path(&account).exists());
        assert!(is_declined(&account, Kind::Design));

        crate::store::private_dir(&account.dir()).unwrap();
        let pre = br#"{"on":["design","critiques"]}"#;
        crate::store::write_private(&path(&account), pre).unwrap();
        assert_eq!(on(&account), vec![Kind::Critiques]);
        assert_eq!(std::fs::read(path(&account)).unwrap(), pre);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn server_sharing_sync_applies_explicit_values_and_ignores_stale_logins() {
        let (dir, env) = home();
        let account = Account::from_env(&env).unwrap();
        seed_signed_in(&account, 5);
        seed(&account, &[Kind::Design]);

        // Unknown version or malformed payload is ignored without writing.
        apply_server_sharing(&account, 5, &json!({ "version": 99, "sharing": { "critiques": true } })).unwrap();
        assert_eq!(on(&account), vec![Kind::Design]);

        // Valid server response turns critiques on and design off, leaving null kinds untouched.
        apply_server_sharing(
            &account,
            5,
            &json!({
                "version": 1,
                "sharing": { "design": false, "critiques": true, "screenshots": null }
            }),
        )
        .unwrap();
        assert_eq!(on(&account), vec![Kind::Critiques]);
        assert!(is_declined(&account, Kind::Design));
        assert!(is_undecided(&account, Kind::Screenshots));

        // Stale login (after sign-out/re-login) never overwrites the new sign-in's choices.
        seed_signed_in(&account, 6);
        apply_server_sharing(
            &account,
            5,
            &json!({ "version": 1, "sharing": { "screenshots": true } }),
        )
        .unwrap();
        assert!(!on(&account).contains(&Kind::Screenshots));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
