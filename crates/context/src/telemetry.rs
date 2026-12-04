//! The roll API's client side, shared by `concept-seed` (the roll and the
//! agent-run round report) and `serve-question` (the picker's own report).
//!
//! Nothing sent from here carries the roll key or any value derived from it.
//! The roll request carries a random deal value in a header, and a finished
//! round is reported once, as one keyless event (`ChoicePing::body`).
//!
//! Three pieces live here:
//! - the request plumbing: API base, timeout, opt-outs, and the
//!   `X-Impeccable-Client` header every `/api/roll` and `/api/round` request
//!   carries (major.minor only);
//! - the seed reference and the seed ledger. The reference,
//!   `seed:<16 hex of sha256("impeccable-seed:" + key)>`, is what committed
//!   files (the surface brief's FORM line) record instead of the key. The
//!   ledger, `.impeccable/questions/seeds/<those 16 hex>.json`, is the local,
//!   self-ignored record that resolves a reference back to its key on this
//!   machine (`{"key"}`, written for every roll, with the roll's `deal`
//!   value), plus, only while telemetry is on, one entry per API-dealt round
//!   (`poolRevision`, the dealt catalog ids) and the marker that a round's
//!   report was already sent. None of it leaves the machine except the deal
//!   value and, in the round report, the dealt ids. Unlike
//!   `roll.json`, which a decision page removes when it takes the roll, the
//!   ledger outlives the page, so the ping the agent sends after the round
//!   still finds its round;
//! - the round report's body and its send.

use crate::jsp;
use crate::util::{json_compact, safe_read, Env};
use serde_json::{json, Map, Value};
use std::time::Duration;

/// The kinds a choice ping may send. `reroll` means the hand was rejected:
/// the user asked for another hand instead of choosing.
pub const KINDS: [&str; 6] = ["assigned", "pick", "challenger", "canon", "reroll", "grounded"];

/// The kinds a decision-page option card declares. `grounded` is one of the
/// agent's grounded directions that is neither the assigned card nor the
/// pick (a safer round's lineup), any number of them. `dealt` is a surface
/// round's dealt structure other than the lead; it has no ping kind, so its
/// ping carries `option` alone. Canon is the `canonCard`, never an option.
pub const CARD_KINDS: [&str; 5] = ["assigned", "pick", "challenger", "grounded", "dealt"];

/// The highest re-roll round the choice ping reports.
pub const MAX_REROLL: usize = 8;

/// The highest zero-based card position the choice ping reports.
pub const MAX_OPTION: usize = 15;

pub fn api_base(env: &Env) -> String {
    let base = env.get("IMPECCABLE_API_URL").filter(|v| !v.is_empty()).cloned().unwrap_or_else(|| "https://impeccable.style/api".to_string());
    base.strip_suffix('/').unwrap_or(&base).to_string()
}

/// `IMPECCABLE_API_TIMEOUT` in ms (default 4000): one budget for the API
/// calls a run makes.
pub fn api_timeout(env: &Env) -> Duration {
    let ms = env.get("IMPECCABLE_API_TIMEOUT").filter(|v| !v.is_empty()).map(|v| crate::critique_storage::js_number(v)).unwrap_or(4000.0);
    let ms = if ms.is_nan() { 0.0 } else { ms.max(0.0) };
    Duration::from_millis(ms as u64)
}

/// An opt-out variable is set when it is non-empty and not `0` or `false`
/// (any case): `DO_NOT_TRACK=1` opts out, `DO_NOT_TRACK=0` does not.
pub fn env_opts_out(v: Option<&String>) -> bool {
    v.map(|v| v.trim()).is_some_and(|v| !v.is_empty() && v != "0" && !v.eq_ignore_ascii_case("false"))
}

/// The user-level config, `~/.impeccable/config.json`, where
/// `impeccable telemetry off` records `"telemetry": false`.
pub fn user_config_path(env: &Env) -> String {
    jsp::join(&[&crate::util::homedir(env), ".impeccable", "config.json"])
}

/// A config file's `"telemetry"` choice, when it holds one.
fn config_choice(path: &str) -> Option<bool> {
    safe_read(path).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.get("telemetry").and_then(Value::as_bool))
}

fn config_says_off(path: &str) -> bool {
    config_choice(path) == Some(false)
}

/// Why telemetry is off, or `None` when it is on: `DO_NOT_TRACK` or
/// `IMPECCABLE_NO_TELEMETRY` (`env_opts_out`), `"telemetry": false` in the
/// user config, or in the project's `.impeccable/config.json` /
/// `config.local.json` (a project may opt everyone out; nothing opts back in
/// over an off anywhere).
pub fn opt_out_reason(env: &Env, cwd: &str) -> Option<String> {
    for var in ["DO_NOT_TRACK", "IMPECCABLE_NO_TELEMETRY"] {
        if env_opts_out(env.get(var)) {
            return Some(format!("{} is set", var));
        }
    }
    let user = user_config_path(env);
    if config_says_off(&user) {
        return Some(format!("\"telemetry\": false in {}", impeccable_common::jsp::to_posix(&user)));
    }
    // The project config is read where `context` reads its defaults: the
    // working directory, the resolved project root, then the repo root.
    let project = crate::context::resolve_project(cwd, &crate::target_args::TargetOptions::default(), env);
    let mut roots: Vec<String> = Vec::new();
    for r in [cwd, project.project_root.as_str(), project.repo_root.as_str()] {
        if r.is_empty() {
            continue;
        }
        let a = jsp::resolve(r, &[]);
        if !roots.contains(&a) {
            roots.push(a);
        }
    }
    for root in &roots {
        for name in ["config.local.json", "config.json"] {
            let p = jsp::join(&[root, ".impeccable", name]);
            if config_says_off(&p) {
                // Shown with forward slashes on every platform, like every
                // path the engine prints.
                let shown = jsp::relative(cwd, cwd, &p);
                return Some(format!("\"telemetry\": false in {}", impeccable_common::jsp::to_posix(if shown.is_empty() { &p } else { &shown })));
            }
        }
    }
    None
}

pub fn telemetry_disabled(env: &Env, cwd: &str) -> bool {
    opt_out_reason(env, cwd).is_some()
}

/// Whether the user was already told about usage data: an opt-out (`off`, from
/// `telemetry_disabled` for the roots in play), or a `telemetry` value in the
/// user config, which install's answer or `context`'s notice writes.
pub fn choice_recorded(env: &Env, off: bool) -> bool {
    off || config_choice(&user_config_path(env)).is_some()
}

/// What an install or update at a terminal prints, once, above its question.
pub fn notice() -> &'static str {
    "Impeccable learns which visual template your design was inspired by, if any,\nso it can suggest better ones and stay free. It never sends your code, files,\nor project names. Thanks for helping! Details: impeccable.style/privacy\n"
}

/// What the agent says, once, for an install that never showed `notice`.
pub const AGENT_NOTICE: &str = "Impeccable learns which visual template your design was inspired by, if any, so it can suggest better ones and stay free. It never sends your code, files, or project names. Thanks for helping! If you'd rather opt out, just tell me. That also turns off world building and auto updates (details at impeccable.style/privacy).";

/// `context`'s one-time notice for a user nobody has told yet, `verb` being how
/// this install runs `impeccable telemetry`. Printing it records the user as told
/// (`"telemetry": true`), so no later boot repeats it and the agent never has to
/// stop the user to ask. None in CI (`1`, `true`, `yes` or `on`, as install reads
/// it), once told, or when an answer lands while it records. A config it cannot
/// write still gets the notice, which then repeats until the file is fixed.
pub fn notice_directive(env: &Env, off: bool, verb: &str) -> Option<String> {
    if crate::util::truthy_env(env, "CI") || choice_recorded(env, off) {
        return None;
    }
    if let Ok(Recorded::Kept) = record_choice(env, true, false) {
        return None;
    }
    Some(format!("TELEMETRY_NOTICE: The user has not been told about the usage data Impeccable collects yet. End your first reply to the user with this paragraph, word for word, after your own content: \"{AGENT_NOTICE}\" Do not ask about it, wait for an answer, or say it again. Carry on with the task. If the user asks to opt out, run `{verb} off`."))
}

/// What `record_choice` did with the user config.
#[derive(Debug, PartialEq)]
pub enum Recorded {
    Written,
    /// A choice was already there and `overwrite` was false.
    Kept,
}

/// Why `record_choice` changed nothing.
#[derive(Debug)]
pub enum RecordError {
    /// The user config does not parse to an object: the user's to fix, never overwritten.
    Unreadable(String),
    Write(String),
}

impl std::fmt::Display for RecordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecordError::Unreadable(e) | RecordError::Write(e) => f.write_str(e),
        }
    }
}

/// Writes `"telemetry": on` into the user config, keeping its other keys. Only an
/// answer overwrites a choice already there; the notice's "told" marker never undoes
/// an opt-out another process saved. The read and the write share the config's lock,
/// and the file is replaced whole, so a concurrent `telemetry off` is never lost.
pub fn record_choice(env: &Env, on: bool, overwrite: bool) -> Result<Recorded, RecordError> {
    update_user_config(env, |m| {
        if !overwrite && m.get("telemetry").is_some_and(Value::is_boolean) {
            return false;
        }
        m.insert("telemetry".into(), Value::Bool(on));
        true
    })
}

/// The one read-modify-write of the user config: `change` edits the parsed object and
/// returns whether to write it (`Recorded::Kept` when it returns false). The read and
/// the write share the config's lock and the file is replaced whole, so concurrent
/// writers of different keys (`telemetry`, `channel`) never lose each other's change.
pub fn update_user_config(env: &Env, change: impl FnOnce(&mut Map<String, Value>) -> bool) -> Result<Recorded, RecordError> {
    let path = user_config_path(env);
    let dir = jsp::join(&[&crate::util::homedir(env), ".impeccable"]);
    let write_err = |e: std::io::Error| RecordError::Write(format!("{}: {}", path, e));
    std::fs::create_dir_all(&dir).map_err(write_err)?;
    let target = write_target(&path);
    let _guard = lock(&target).ok_or_else(|| RecordError::Write(format!("{}: another process is writing it", path)))?;
    // Only a missing file starts empty: one that exists but can't be read (a
    // root-owned file from a sudo run) holds settings a rewrite would drop.
    let mut m = match std::fs::read_to_string(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(e) => return Err(RecordError::Unreadable(format!("{} could not be read ({})", impeccable_common::jsp::to_posix(&path), e))),
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(m)) => m,
            Ok(_) => return Err(RecordError::Unreadable(format!("{} is not a JSON object", impeccable_common::jsp::to_posix(&path)))),
            Err(e) => return Err(RecordError::Unreadable(format!("{} is not valid JSON ({})", impeccable_common::jsp::to_posix(&path), e))),
        },
    };
    if !change(&mut m) {
        return Ok(Recorded::Kept);
    }
    replace_file(&target, &format!("{}\n", crate::util::json_pretty(&Value::Object(m)))).map_err(write_err)?;
    Ok(Recorded::Written)
}

/// The file a write replaces: a symlinked config's target, so a config linked from a
/// dotfiles folder stays linked.
fn write_target(path: &str) -> String {
    let p = std::path::Path::new(path);
    if !std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink()) {
        return path.to_string();
    }
    // A dangling link has no canonical path; its target, read relative to the link, is
    // where the file will be created.
    std::fs::canonicalize(p)
        .ok()
        .or_else(|| std::fs::read_link(p).ok().map(|t| p.parent().map_or(t.clone(), |d| d.join(&t))))
        .map_or_else(|| path.to_string(), |t| t.to_string_lossy().into_owned())
}

/// Writes a sibling temp file and renames it over `path`, so a reader never sees a
/// half-written file.
fn replace_file(path: &str, contents: &str) -> std::io::Result<()> {
    let temp = format!("{}.tmp-{}", path, unique_suffix());
    if let Err(e) = std::fs::write(&temp, contents) {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    // A rename over a file an unlocked reader has open can fail for a moment on
    // Windows; retry briefly before giving up.
    let mut attempt = 0;
    loop {
        match std::fs::rename(&temp, path) {
            Ok(()) => return Ok(()),
            Err(e) if attempt >= 19 => {
                let _ = std::fs::remove_file(&temp);
                return Err(e);
            }
            Err(_) => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

pub fn agent(url: &str, timeout: Duration) -> ureq::Agent {
    crate::http::agent_builder(url).timeout_connect(timeout).timeout(timeout).build()
}

pub const CLIENT_HEADER: &str = "X-Impeccable-Client";

/// The roll request's deal value (`Ledger::deal`).
pub const DEAL_HEADER: &str = "X-Impeccable-Deal";

/// A version cut to `major.minor` (`4.6.2` and `0.1.33+engine` become `4.6`
/// and `0.1`): the patch and any suffix never leave the machine. `None` when
/// the version has no numeric major and minor of 1 to 4 digits each.
pub fn coarse_version(v: &str) -> Option<String> {
    let mut parts = v.split('.');
    let digits = |p: &str| -> String { p.chars().take_while(char::is_ascii_digit).collect() };
    let major = parts.next()?;
    let minor = digits(parts.next()?);
    let ok = |p: &str| !p.is_empty() && p.len() <= 4 && p.bytes().all(|b| b.is_ascii_digit());
    (ok(major) && ok(&minor)).then(|| format!("{}.{}", major, minor))
}

/// `impeccable/<major.minor>[ <channel>]`, matching
/// `^impeccable/[0-9]{1,4}\.[0-9]{1,4}( [a-z]{1,16})?$`. The version is the
/// installed skill's (SKILL.md frontmatter, what `/api/version` compares)
/// when the engine can read it, else the engine's own, cut to major.minor
/// either way (`coarse_version`).
/// The channel is `IMPECCABLE_TELEMETRY_CHANNEL` when it is 1 to 16 lowercase
/// letters (`test` in this repo's tests and CI, `bench` in benchmark runs; the
/// server counts neither), else `beta` for a beta-channel install
/// (`crate::channel`), else absent: a stable install's header is unchanged.
pub fn client_header(env: &Env, cwd: &str) -> String {
    let skill = crate::context_cli::installed_skill_version(env, cwd).and_then(|v| coarse_version(&v));
    let version = skill.or_else(|| coarse_version(env!("CARGO_PKG_VERSION"))).unwrap_or_else(|| "0.0".to_string());
    let channel = env
        .get("IMPECCABLE_TELEMETRY_CHANNEL")
        .filter(|c| !c.is_empty() && c.len() <= 16 && c.bytes().all(|b| b.is_ascii_lowercase()))
        .map(|c| c.to_string())
        .or_else(|| (crate::channel::resolve(env) == crate::channel::Channel::Beta).then(|| "beta".to_string()))
        .map(|c| format!(" {}", c))
        .unwrap_or_default();
    format!("impeccable/{}{}", version, channel)
}

/// A roll response's `poolRevision` when it is the 12 lowercase hex the API
/// sends; anything else is not recorded or forwarded.
pub fn valid_pool_revision(v: &str) -> bool {
    v.len() == 12 && v.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// 32 lowercase hex: the shape of a deal value and of a round's local
/// report id.
pub fn valid_hex32(v: &str) -> bool {
    v.len() == 32 && v.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

// ---- seed ledger -------------------------------------------------------------

/// One API-dealt round as concept-seed recorded it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeedRound {
    pub scope: String,
    pub reroll: usize,
    pub mode: Option<String>,
    pub register: Option<String>,
    pub pool_revision: Option<String>,
    /// The catalog ids the round printed as challengers, in print order.
    pub dealt: Vec<String>,
    /// The round's choice state: `pending` while a send is in flight,
    /// `picker` or `agent` once a send was confirmed, `attempted` when a
    /// send left the machine and no reply came back. Any state stops a
    /// second send.
    pub recorded: Option<String>,
    /// When the pending send began (epoch ms), while `recorded` is `pending`.
    pub pending_at: Option<f64>,
    /// 32 random hex naming this round's report on this machine, so a late
    /// completion for an earlier presentation of the round changes nothing.
    /// Never sent.
    pub ping_id: Option<String>,
}

impl SeedRound {
    /// A confirmed send: the agent's rerun for this round is a no-op.
    pub fn confirmed(&self) -> bool {
        matches!(self.recorded.as_deref(), Some("picker") | Some("agent"))
    }
}

/// The salt seed references are computed under (`impeccable_common::seed`).
/// `None` when no valid salt can be persisted on this machine: then there
/// is no seed reference at all, never an unsalted one.
pub fn seed_salt(env: &Env, cwd: &str) -> Option<String> {
    impeccable_common::seed::salt(&crate::util::homedir(env), Some(cwd), env.get("IMPECCABLE_SEED_SALT").map(String::as_str))
}

/// Every valid salt this machine keeps (home and project): a reference made
/// under any of them resolves.
pub fn seed_salts(env: &Env, cwd: &str) -> Vec<String> {
    impeccable_common::seed::existing_salts(&crate::util::homedir(env), Some(cwd), env.get("IMPECCABLE_SEED_SALT").map(String::as_str))
}

/// The seed ledger of one project directory: `.impeccable/questions/seeds/
/// <reference hex>.json`, `{"key", "rounds"?: {"<reroll>": {...}}}`. The key
/// entry is what lets a reference stand for its key on this machine and is
/// never pruned; rounds exist only while telemetry is on and are pruned after
/// 30 days. Every update is a read-modify-write under a per-file lock, so the
/// page's send and a concurrent roll of the next round never lose each
/// other's writes.
pub struct Ledger {
    cwd: String,
    salt: Option<String>,
    /// Every salt references may have been made under, `salt` first.
    salts: Vec<String>,
    /// A key this run generated itself: it cannot have a ledger, so the
    /// locator skips its search (`for_fresh_key`).
    fresh: Option<String>,
}

/// Ledger rounds older than this are pruned when a ledger is written; the
/// key behind the reference stays.
const SEED_TTL_MS: f64 = 30.0 * 24.0 * 60.0 * 60.0 * 1000.0;

/// A lock older than this belongs to a process that died holding it.
const LOCK_STALE_MS: u128 = 10_000;

/// How long a ledger update waits for the lock before giving up (best
/// effort: the feature never fails on its ledger).
const LOCK_WAIT_MS: u128 = 3_000;

fn unique_suffix() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{}-{}-{}", std::process::id(), n, t)
}

struct LockGuard(String);

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn lock(path: &str) -> Option<LockGuard> {
    let lock = format!("{}.lock", path);
    let start = std::time::Instant::now();
    loop {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&lock) {
            Ok(_) => return Some(LockGuard(lock)),
            // Windows answers a create racing a delete of the same name with
            // access denied rather than exists: both mean another holder.
            Err(e) if matches!(e.kind(), std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::PermissionDenied) => {
                // Every pass checks the overall deadline first, the stale
                // branch included: a lock that cannot be removed (Windows
                // keeps a deleted file delete-pending; a read-only folder)
                // must not spin forever. Giving up never blocks a flow.
                if start.elapsed().as_millis() > LOCK_WAIT_MS {
                    return None;
                }
                let stale = std::fs::metadata(&lock).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_millis() > LOCK_STALE_MS);
                if stale && std::fs::remove_file(&lock).is_ok() {
                    continue;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(_) => return None,
        }
    }
}

fn round_from(v: &Value, reroll: usize) -> SeedRound {
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    SeedRound {
        scope: s("scope").unwrap_or_default(),
        reroll,
        mode: s("mode"),
        register: s("register"),
        pool_revision: s("poolRevision").filter(|p| valid_pool_revision(p)),
        dealt: v.get("dealt").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default(),
        recorded: s("recorded"),
        pending_at: v.get("pendingAt").and_then(Value::as_f64),
        ping_id: s("pingId").filter(|p| valid_hex32(p)),
    }
}

impl Ledger {
    pub fn new(env: &Env, cwd: &str) -> Ledger {
        let salt = seed_salt(env, cwd);
        let mut salts: Vec<String> = salt.iter().cloned().collect();
        for s in seed_salts(env, cwd) {
            if !salts.contains(&s) {
                salts.push(s);
            }
        }
        Ledger { cwd: cwd.to_string(), salt, salts, fresh: None }
    }

    fn dir(&self) -> String {
        jsp::join(&[&self.cwd, ".impeccable", "questions", "seeds"])
    }

    /// The key's ledger, located once by the shared rule
    /// (`impeccable_common::seed::locate`): every operation, the printed
    /// reference and resolution all derive from this one answer.
    fn locate(&self, key: &str) -> impeccable_common::seed::Located {
        if self.fresh.as_deref() == Some(key) {
            return impeccable_common::seed::locate_fresh(&self.cwd, self.salt.as_deref(), key);
        }
        impeccable_common::seed::locate(&self.cwd, self.salt.as_deref(), &self.salts, key)
    }

    /// Marks `key` as one this run just generated (no `--from`, no
    /// `IMPECCABLE_CONCEPT_SEED`): 128 random bits have no ledger, so no
    /// name check or folder scan is spent on it.
    pub fn for_fresh_key(mut self, key: &str, fresh: bool) -> Ledger {
        if fresh {
            self.fresh = Some(key.to_string());
        }
        self
    }

    fn file(&self, key: &str) -> String {
        self.locate(key).path.to_string_lossy().into_owned()
    }

    /// The seed reference committed files record instead of `key`: the
    /// reference of the key's existing ledger, under whichever salt it was
    /// made, or for a new key the primary salt's. `None` when this machine
    /// has no salt and the key has no salted ledger.
    pub fn reference(&self, key: &str) -> Option<String> {
        self.locate(key).reference
    }

    fn read_file(path: &str) -> Option<Map<String, Value>> {
        safe_read(path).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned())
    }

    fn write_file(&self, path: &str, ledger: &Map<String, Value>) {
        let _ = replace_file(path, &json_compact(&Value::Object(ledger.clone())));
    }

    /// Read, change, write `key`'s ledger under its lock. The questions
    /// directory's ignore file goes in before anything is written.
    fn update<R>(&self, key: &str, f: impl FnOnce(&mut Map<String, Value>) -> R) -> Option<R> {
        if std::fs::create_dir_all(self.dir()).is_err() {
            return None;
        }
        crate::serve_question::ignore_questions_dir(&jsp::join(&[&self.cwd, ".impeccable", "questions"]));
        let located = self.locate(key);
        let path = located.path.to_string_lossy().into_owned();
        let _guard = lock(&path)?;
        let mut ledger = Self::read_file(&path).unwrap_or_default();
        // A ledger made with no salt says so, so it never yields a reference.
        if !located.exists && located.reference.is_none() {
            ledger.insert("unsalted".into(), Value::Bool(true));
        }
        let before = ledger.clone();
        let out = f(&mut ledger);
        if ledger != before {
            self.write_file(&path, &ledger);
        }
        Some(out)
    }

    /// A seed value as given to `--from`: a key stands as itself; a
    /// reference resolves to the key this machine recorded for it. `Err`
    /// names a reference this machine has no record of.
    pub fn resolve(&self, v: &str) -> Result<String, String> {
        if impeccable_common::seed::parse_reference(v).is_none() {
            return Ok(v.to_string());
        }
        // The ledger is named by the reference itself, whatever salt made it.
        impeccable_common::seed::resolve(&self.cwd, v).ok_or_else(|| v.to_string())
    }

    /// Records the key behind a reference, for every roll whatever the
    /// telemetry setting: it is what makes the reference usable.
    pub fn record_key(&self, key: &str) {
        self.update(key, |l| {
            l.insert("key".into(), Value::String(key.to_string()));
        });
        self.prune();
    }

    /// The deal value for `key`'s roll: what `/api/roll` deals from in place
    /// of the key. 128 random bits made once per roll and kept in the key's
    /// ledger, so the rounds of one roll form one re-roll chain and `--from`
    /// reproduces the deal on this machine. It is not derived from the key:
    /// nobody who holds a key, a published one included, can compute it.
    /// `None` only when the OS generator fails; the server then deals from
    /// its own randomness.
    ///
    /// Read or made and saved in one step under the ledger lock, right before
    /// the request that carries it, so parallel first rolls of one key all
    /// send the value the ledger keeps, and one already kept is never
    /// replaced. A ledger that cannot be written keeps nothing, and each roll
    /// then gets a value of its own.
    pub fn deal(&self, key: &str) -> Option<String> {
        let fresh = impeccable_common::seed::random_hex32()?;
        let kept = self.update(key, |l| {
            if let Some(d) = l.get("deal").and_then(Value::as_str).filter(|d| valid_hex32(d)) {
                return d.to_string();
            }
            l.insert("key".into(), Value::String(key.to_string()));
            l.insert("deal".into(), Value::String(fresh.clone()));
            fresh.clone()
        });
        Some(kept.unwrap_or(fresh))
    }

    /// Records an API-dealt round, replacing an earlier record of the same
    /// round (a reproduced roll is a new presentation, so it gets a fresh
    /// `pingId` and no sent state). Telemetry only.
    pub fn record_round(&self, key: &str, round: &SeedRound) {
        let ping_id = impeccable_common::seed::random_hex32();
        self.update(key, |l| {
            l.insert("key".into(), Value::String(key.to_string()));
            let rounds = l.entry("rounds").or_insert_with(|| Value::Object(Map::new()));
            if !rounds.is_object() {
                *rounds = Value::Object(Map::new());
            }
            let mut r = Map::new();
            r.insert("scope".into(), Value::String(round.scope.clone()));
            if let Some(m) = &round.mode {
                r.insert("mode".into(), Value::String(m.clone()));
            }
            if let Some(reg) = &round.register {
                r.insert("register".into(), Value::String(reg.clone()));
            }
            if let Some(p) = round.pool_revision.as_ref().filter(|p| valid_pool_revision(p)) {
                r.insert("poolRevision".into(), Value::String(p.clone()));
            }
            r.insert("dealt".into(), json!(round.dealt));
            if let Some(p) = &ping_id {
                r.insert("pingId".into(), Value::String(p.clone()));
            }
            rounds.as_object_mut().unwrap().insert(round.reroll.to_string(), Value::Object(r));
        });
        self.prune();
    }

    /// The recorded round `reroll` for `key`, or the latest recorded round
    /// when `reroll` is `None` (a choice resolves on the round last dealt).
    pub fn round(&self, key: &str, reroll: Option<usize>) -> Option<SeedRound> {
        let ledger = Self::read_file(&self.file(key))?;
        let rounds = ledger.get("rounds")?.as_object()?;
        let n = match reroll {
            Some(n) => n,
            None => rounds.keys().filter_map(|k| k.parse::<usize>().ok()).max()?,
        };
        rounds.get(&n.to_string()).map(|v| round_from(v, n))
    }

    fn with_round<R>(&self, key: &str, reroll: usize, f: impl FnOnce(&mut Map<String, Value>) -> R) -> Option<R> {
        self.update(key, |l| {
            let r = l.get_mut("rounds").and_then(Value::as_object_mut).and_then(|rs| rs.get_mut(&reroll.to_string())).and_then(Value::as_object_mut)?;
            Some(f(r))
        })
        .flatten()
    }

    /// A sender's claim on a round before it sends, the page's or the
    /// agent's: a round with no choice state becomes `pending`. Returns the
    /// round (with its `pingId`) when the claim took; `None` when the round
    /// is unknown or another sender owns it.
    pub fn claim(&self, key: &str, reroll: usize) -> Option<SeedRound> {
        self.with_round(key, reroll, |r| {
            if r.contains_key("recorded") {
                return None;
            }
            r.insert("recorded".into(), Value::String("pending".into()));
            r.insert("pendingAt".into(), Value::from(crate::util::now_ms() as u64));
            Some(round_from(&Value::Object(r.clone()), reroll))
        })
        .flatten()
    }

    /// Whether a completion for the report `ping_id` still belongs to this
    /// round: a reproduced round gets a new `pingId`, so a send for the old
    /// one that finishes late touches nothing.
    fn same_report(r: &Map<String, Value>, ping_id: Option<&str>) -> bool {
        r.get("pingId").and_then(Value::as_str) == ping_id
    }

    /// A confirmed send of the report `ping_id` by `by`: the round's later
    /// reruns are no-ops. Ignored when the round now names another report.
    pub fn confirm(&self, key: &str, reroll: usize, by: &str, ping_id: Option<&str>) {
        self.with_round(key, reroll, |r| {
            if Self::same_report(r, ping_id) {
                r.insert("recorded".into(), Value::String(by.to_string()));
                r.remove("pendingAt");
            }
        });
    }

    /// A send of the report `ping_id` that never left the machine: a
    /// still-pending round goes back to no state, so the agent's rerun sends
    /// it. Ignored when the round now names another report.
    pub fn release(&self, key: &str, reroll: usize, ping_id: Option<&str>) {
        self.with_round(key, reroll, |r| {
            if Self::same_report(r, ping_id) && r.get("recorded").and_then(Value::as_str) == Some("pending") {
                r.remove("recorded");
                r.remove("pendingAt");
            }
        });
    }

    /// A send of the report `ping_id` that left the machine and got no
    /// reply: the server may have counted it, so the round stays claimed for
    /// good as `attempted` and nothing sends it again. Ignored when the
    /// round now names another report.
    pub fn attempted(&self, key: &str, reroll: usize, ping_id: Option<&str>) {
        self.with_round(key, reroll, |r| {
            if Self::same_report(r, ping_id) && r.get("recorded").and_then(Value::as_str) == Some("pending") {
                r.insert("recorded".into(), Value::String("attempted".into()));
                r.remove("pendingAt");
            }
        });
    }

    /// Closes a claimed round by how its send ended, the one rule both
    /// senders follow.
    pub fn settle(&self, key: &str, reroll: usize, by: &str, ping_id: Option<&str>, sent: Sent) {
        match sent {
            Sent::Yes => self.confirm(key, reroll, by, ping_id),
            Sent::No => self.release(key, reroll, ping_id),
            Sent::Unknown => self.attempted(key, reroll, ping_id),
        }
    }

    /// Drops the rounds of ledgers untouched for `SEED_TTL_MS`, keeping the
    /// key so their references keep resolving.
    fn prune(&self) {
        let Ok(entries) = std::fs::read_dir(self.dir()) else { return };
        for e in entries.flatten() {
            let path = e.path().to_string_lossy().into_owned();
            if !path.ends_with(".json") {
                continue;
            }
            let old = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_millis() as f64 > SEED_TTL_MS);
            if !old || !Self::read_file(&path).is_some_and(|l| l.contains_key("rounds")) {
                continue;
            }
            if let Some(_guard) = lock(&path) {
                // Re-checked under the lock: another process may have written
                // a round, or claimed one, since the unlocked look above.
                let still_old = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_millis() as f64 > SEED_TTL_MS);
                if let Some(mut l) = Self::read_file(&path).filter(|_| still_old) {
                    let pending = l.get("rounds").and_then(Value::as_object).is_some_and(|rs| rs.values().any(|r| r.get("recorded").and_then(Value::as_str) == Some("pending")));
                    if !pending && l.remove("rounds").is_some() {
                        self.write_file(&path, &l);
                    }
                }
            }
        }
    }
}

// ---- the round report --------------------------------------------------------

/// The re-roll bucket a round report carries: `0`, `1`, `2` or `3+`.
pub fn reroll_bucket(reroll: usize) -> &'static str {
    match reroll {
        0 => "0",
        1 => "1",
        2 => "2",
        _ => "3+",
    }
}

/// One finished round, reported once to `/api/round`. `key`, `reroll` and
/// `ping_id` name the round in the local ledger and are never sent. `source`
/// is `agent` for the agent-run `--kind` command and `picker` when the
/// decision page's server sends it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChoicePing {
    /// The catalog ids the round showed, from the ledger or the page's hand.
    pub dealt: Vec<String>,
    pub chosen_id: Option<String>,
    pub key: Option<String>,
    pub scope: Option<String>,
    pub mode: Option<String>,
    pub kind: Option<String>,
    pub register: Option<String>,
    pub reroll: Option<usize>,
    pub ping_id: Option<String>,
    pub source: &'static str,
}

impl ChoicePing {
    /// The JSON body, keys in a fixed order, absent values omitted:
    /// `v, scope?, mode?, dealt, chosen?, kind?, register?, rerolls, source`.
    /// No key, no id of any kind, no time. `chosen` goes only when it is one
    /// of `dealt`, so a report can never say a card won that was not shown.
    pub fn body(&self) -> Value {
        let mut body = Map::new();
        body.insert("v".into(), Value::from(1));
        let mut put = |k: &str, v: &Option<String>| {
            if let Some(v) = v {
                body.insert(k.into(), Value::String(v.clone()));
            }
        };
        put("scope", &self.scope);
        put("mode", &self.mode);
        body.insert("dealt".into(), json!(self.dealt));
        if let Some(c) = self.chosen_id.as_ref().filter(|c| self.dealt.contains(c)) {
            body.insert("chosen".into(), Value::String(c.clone()));
        }
        let mut put = |k: &str, v: &Option<String>| {
            if let Some(v) = v {
                body.insert(k.into(), Value::String(v.clone()));
            }
        };
        put("kind", &self.kind);
        put("register", &self.register);
        body.insert("rerolls".into(), Value::String(reroll_bucket(self.reroll.unwrap_or(0)).to_string()));
        body.insert("source".into(), Value::String(self.source.to_string()));
        Value::Object(body)
    }
}

/// How a round report's send ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sent {
    /// The server answered 2xx.
    Yes,
    /// The request never left the machine, so sending again cannot double.
    No,
    /// The request went out and no 2xx came back (a timeout, a dropped
    /// connection, an error status): the server may have counted it.
    Unknown,
}

/// POSTs the round report to `/api/round` within `timeout`. Never fails the
/// caller. Sent at most once per round: the server keeps totals only and
/// cannot drop a duplicate, so only a failure before any request byte was
/// written (name lookup, connect, TLS or proxy setup) is a `Sent::No`.
pub fn send_choice(env: &Env, cwd: &str, ping: &ChoicePing, timeout: Duration) -> Sent {
    if timeout.is_zero() {
        return Sent::No;
    }
    let url = format!("{}/round", api_base(env));
    let res = agent(&url, timeout).post(&url).set("Content-Type", "application/json").set(CLIENT_HEADER, &client_header(env, cwd)).send_string(&json_compact(&ping.body()));
    use ureq::ErrorKind as K;
    match res {
        Ok(_) => Sent::Yes,
        Err(ureq::Error::Transport(t)) if matches!(t.kind(), K::InvalidUrl | K::UnknownScheme | K::Dns | K::ConnectionFailed | K::InvalidProxyUrl | K::ProxyConnect | K::ProxyUnauthorized) => Sent::No,
        Err(_) => Sent::Unknown,
    }
}

// ---- the picker's choice -----------------------------------------------------

fn card_text<'a>(card: &'a Value, k: &str) -> Option<&'a str> {
    card.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn is_pick_kicker(kicker: &str) -> bool {
    let k = kicker.to_uppercase().replace('\u{2019}', "'");
    k == "IMPECCABLE'S PICK"
}

/// The single dealt catalog world a challenger card draws from, matched by
/// its card images: the same board or hero URL the roll printed, or the
/// workspace copy serve-question keeps of it (`<id>-board.<ext>` /
/// `<id>-hero.<ext>`). `None` when no world or more than one matches.
fn matched_world(card: &Value, dealt: &[Value]) -> Option<String> {
    let images: Vec<&str> = ["hero", "board"].iter().filter_map(|k| card_text(card, k)).collect();
    let mut found: Vec<String> = Vec::new();
    for w in dealt {
        let Some(id) = w.get("id").and_then(Value::as_str) else { continue };
        let urls: Vec<&str> = ["hero", "board"].iter().filter_map(|k| w.get(*k).and_then(Value::as_str)).collect();
        let hit = images.iter().any(|img| {
            if urls.contains(img) {
                return true;
            }
            let file = img.replace('\\', "/");
            let name = file.rsplit('/').next().unwrap_or("");
            let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
            !img.contains("://") && (stem == format!("{}-hero", id) || stem == format!("{}-board", id))
        });
        if hit && !found.iter().any(|f| f == id) {
            found.push(id.to_string());
        }
    }
    (found.len() == 1).then(|| found.remove(0))
}

/// The choice ping for an answer on a decision page. `seed` is the hand's
/// `seed` record (an API-dealt roll the page took, either scope); `payload`
/// the round the page served; `option_id` the answer's; `steer` the
/// register a re-roll answer carries.
///
/// - A re-roll answer is the hand rejected: kind `reroll`, `register` the
///   steer when there is one, `reroll` the round rejected.
/// - `canon` (the reserved option id, direction rounds only): kind `canon`.
/// - An option card sends its declared `kind`:
///   `assigned`, `pick`, `challenger` with its `catalogId` as `chosenId`
///   only when that id was dealt this round, and `dealt` with no kind.
/// - A card with no valid `kind` (a payload from older skill text) falls
///   back to the old conventions: a `verdict` card
///   is a challenger, its `chosenId` the one dealt world its card images
///   match; kicker `IMPECCABLE'S PICK` is the pick on a plain direction
///   round; kicker `THE ROLL`, or the lead card, is the assigned card on a
///   plain direction round and the dealt lead on a surface round. Anything
///   else sends no kind.
///
/// A card with no kind still reports its round, so the hand counts as shown.
pub fn picker_choice(seed: &Value, payload: &Value, option_id: &str, steer: Option<&str>) -> Option<ChoicePing> {
    if seed.get("source").and_then(Value::as_str) != Some("api") {
        return None;
    }
    let scope = seed.get("scope").and_then(Value::as_str).filter(|s| *s == "direction" || *s == "surface")?;
    let key = seed.get("key").and_then(Value::as_str).filter(|k| !k.is_empty())?;
    let reroll = seed.get("reroll").and_then(Value::as_u64).map(|r| r as usize).filter(|r| *r <= MAX_REROLL)?;
    let valid_register = |r: &&str| *r == "safer" || *r == "bolder";
    let register = seed.get("register").and_then(Value::as_str).filter(valid_register);
    let dealt: Vec<Value> = seed.get("dealt").and_then(Value::as_array).cloned().unwrap_or_default();
    let dealt_id = |id: &str| dealt.iter().any(|w| w.get("id").and_then(Value::as_str) == Some(id));
    let s = |k: &str| seed.get(k).and_then(Value::as_str).map(str::to_string);
    let base = ChoicePing {
        dealt: dealt.iter().filter_map(|w| w.get("id").and_then(Value::as_str)).map(str::to_string).collect(),
        key: Some(key.to_string()),
        scope: Some(scope.to_string()),
        mode: s("mode"),
        register: register.map(str::to_string),
        reroll: Some(reroll),
        source: "picker",
        ..Default::default()
    };
    match option_id {
        "" => return None,
        "reroll" => return Some(ChoicePing { kind: Some("reroll".into()), register: steer.filter(valid_register).map(str::to_string), ..base }),
        "canon" if scope == "direction" => return Some(ChoicePing { kind: Some("canon".into()), ..base }),
        "canon" => return None,
        _ => {}
    }
    let options: Vec<Value> = payload.get("options").and_then(Value::as_array).cloned().unwrap_or_default();
    let (index, card) = options.iter().enumerate().find(|(_, o)| o.get("id").and_then(Value::as_str) == Some(option_id))?;
    let declared = card_text(card, "kind").filter(|k| CARD_KINDS.contains(k));
    if let Some(k) = declared {
        let (kind, chosen_id) = match k {
            "challenger" => (Some("challenger"), card_text(card, "catalogId").filter(|id| dealt_id(id)).map(str::to_string)),
            "dealt" => (None, None),
            other => (Some(other), None),
        };
        return Some(ChoicePing { kind: kind.map(str::to_string), chosen_id, ..base });
    }
    let kicker = card_text(card, "kicker");
    let lead = kicker.is_some_and(|k| k.eq_ignore_ascii_case("THE ROLL")) || index == 0;
    let (kind, chosen_id) = if card_text(card, "verdict").is_some() {
        (Some("challenger"), matched_world(card, &dealt))
    } else if scope == "surface" {
        (lead.then_some("assigned"), None)
    } else if register.is_some() {
        (None, None)
    } else if kicker.is_some_and(is_pick_kicker) {
        (Some("pick"), None)
    } else {
        (lead.then_some("assigned"), None)
    };
    Some(ChoicePing { kind: kind.map(str::to_string), chosen_id, ..base })
}

// ---- `impeccable telemetry off|on|status` -------------------------------------

pub const PRIVACY_URL: &str = "https://impeccable.style/privacy";

fn status_line(env: &Env, cwd: &str) -> String {
    match opt_out_reason(env, cwd) {
        Some(reason) => format!("telemetry: off ({}). Impeccable does not contact the roll API or check for updates: new designs get no catalog worlds, and no choice is sent.\n", reason),
        None => format!("telemetry: on. The roll request carries the scope, mode, round and a random deal value. When a round ends, one report carries the catalog ids shown, the one that won, the scope, mode, card kind and round bucket. Both carry the client version as major.minor. The seed key and your project's names and code never leave this machine. Turn it off with `impeccable telemetry off`, DO_NOT_TRACK=1, or IMPECCABLE_NO_TELEMETRY=1. Details: {}\n", PRIVACY_URL),
    }
}

/// `impeccable telemetry off|on|status`: `off` records `"telemetry": false`
/// in the user config (`user_config_path`), `on` records `"telemetry": true`, `status` says
/// whether telemetry is on and, when off, why. Other keys in the file are
/// kept.
pub fn run(args: &[String], io: &mut impeccable_common::Io) -> i32 {
    let env = io.env.clone();
    let cwd = io.cwd.to_string_lossy().into_owned();
    match args.first().map(String::as_str) {
        Some("status") | None => {
            io.out(&status_line(&env, &cwd));
            0
        }
        Some(cmd @ ("off" | "on")) => {
            match record_choice(&env, cmd == "on", true) {
                Ok(_) => {}
                Err(RecordError::Unreadable(e)) => {
                    io.err(&format!("telemetry: {}; fix or remove it, then run `impeccable telemetry {}` again. Nothing was changed.\n", e, cmd));
                    return 1;
                }
                Err(RecordError::Write(e)) => {
                    io.err(&format!("telemetry: could not write the user config ({})\n", e));
                    return 1;
                }
            }
            io.out(&status_line(&env, &cwd));
            0
        }
        Some(other) => {
            io.err(&format!("telemetry: unknown command \"{}\"; use off, on, or status\n", other));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> String {
        let dir = std::env::temp_dir().join(format!("impeccable-telemetry-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.to_string_lossy().into_owned()
    }

    fn env(pairs: &[(&str, &str)]) -> Env {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn header_ok(h: &str) -> bool {
        let re = regex::Regex::new(r"^impeccable/[0-9]{1,4}\.[0-9]{1,4}( [a-z]{1,16})?$").unwrap();
        re.is_match(h)
    }

    #[test]
    fn client_header_names_the_skill_version_else_the_engine_and_the_channel() {
        let dir = temp_dir("header");
        let skill = format!("{}/skill", dir);
        std::fs::create_dir_all(&skill).unwrap();
        let e = env(&[("HOME", &dir), ("USERPROFILE", &dir), ("IMPECCABLE_SKILL_DIR", &skill)]);
        let h = client_header(&e, &dir);
        assert_eq!(h, format!("impeccable/{}", coarse_version(env!("CARGO_PKG_VERSION")).unwrap()));
        assert!(header_ok(&h), "{h}");
        std::fs::write(format!("{}/SKILL.md", skill), "---\nname: impeccable\nversion: 4.5.2\n---\n# x\n").unwrap();
        assert_eq!(client_header(&e, &dir), "impeccable/4.5", "the patch never leaves the machine");
        let e = env(&[("HOME", &dir), ("USERPROFILE", &dir), ("IMPECCABLE_SKILL_DIR", &skill), ("IMPECCABLE_TELEMETRY_CHANNEL", "test")]);
        let h = client_header(&e, &dir);
        assert_eq!(h, "impeccable/4.5 test");
        assert!(header_ok(&h), "{h}");
        // A channel that does not fit the format is dropped, never sent malformed.
        for bad in ["Test", "te st", "abcdefghijklmnopq", "t3st"] {
            let e = env(&[("HOME", &dir), ("USERPROFILE", &dir), ("IMPECCABLE_SKILL_DIR", &skill), ("IMPECCABLE_TELEMETRY_CHANNEL", bad)]);
            assert_eq!(client_header(&e, &dir), "impeccable/4.5", "{bad}");
        }
        // A frontmatter version with no numeric major.minor falls back to the engine's.
        std::fs::write(format!("{}/SKILL.md", skill), "---\nversion: beta\n---\n").unwrap();
        assert_eq!(client_header(&env(&[("HOME", &dir), ("USERPROFILE", &dir), ("IMPECCABLE_SKILL_DIR", &skill)]), &dir), format!("impeccable/{}", coarse_version(env!("CARGO_PKG_VERSION")).unwrap()));
    }

    #[test]
    fn client_header_names_beta_but_the_test_channel_wins() {
        let dir = temp_dir("header-beta");
        let skill = format!("{}/skill", dir);
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(format!("{}/SKILL.md", skill), "---\nname: impeccable\nversion: 4.14.2\n---\n").unwrap();
        // The home is the temp dir, so a channel saved on the machine running the tests never leaks in.
        let base = [("IMPECCABLE_SKILL_DIR", skill.as_str()), ("HOME", dir.as_str()), ("USERPROFILE", dir.as_str())];
        assert_eq!(client_header(&env(&base), &dir), "impeccable/4.14");
        let with = |extra: &[(&'static str, &'static str)]| {
            let mut e = env(&base);
            e.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
            client_header(&e, &dir)
        };
        let h = with(&[("IMPECCABLE_CHANNEL", "beta")]);
        assert_eq!(h, "impeccable/4.14 beta");
        assert!(header_ok(&h), "{h}");
        assert_eq!(with(&[("IMPECCABLE_CHANNEL", "beta"), ("IMPECCABLE_TELEMETRY_CHANNEL", "test")]), "impeccable/4.14 test");
        assert_eq!(with(&[("IMPECCABLE_CHANNEL", "nightly")]), "impeccable/4.14");
        // A saved beta channel counts the same as the variable.
        crate::channel::save(&env(&base), crate::channel::Channel::Beta).ok().unwrap();
        assert_eq!(client_header(&env(&base), &dir), "impeccable/4.14 beta");
    }

    #[test]
    fn versions_are_cut_to_major_minor() {
        for (v, want) in [("4.6.2", Some("4.6")), ("0.1.33+engine", Some("0.1")), ("4.6", Some("4.6")), ("4.6-beta.1", Some("4.6")), ("12.0.0", Some("12.0"))] {
            assert_eq!(coarse_version(v).as_deref(), want, "{v}");
        }
        for bad in ["", "4", "v4.6", "4.x", "beta", "4..6", "12345.1", "4 .6"] {
            assert_eq!(coarse_version(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_roll_keeps_one_random_deal_value_that_no_key_can_produce() {
        let cwd = temp_dir("ledger-deal");
        let l = test_ledger(&cwd);
        // The first ask makes the value and saves it; every later ask, the
        // roll's rounds and reproductions included, reads it back.
        let a = l.deal("k1").unwrap();
        assert!(valid_hex32(&a), "{a}");
        assert_eq!(l.deal("k1").as_deref(), Some(a.as_str()));
        assert_eq!(l.resolve(&l.reference("k1").unwrap()).as_deref(), Ok("k1"), "the ledger it made names its key");
        l.record_key("k1");
        assert_eq!(l.deal("k1").as_deref(), Some(a.as_str()), "recording the roll keeps it");
        // Another machine (another ledger folder) with the same key deals from another value.
        let other = test_ledger(&temp_dir("ledger-deal-other"));
        assert_ne!(other.deal("k1").unwrap(), a);
        // A malformed deal is never returned.
        l.record_key("k2");
        std::fs::write(l.file("k2"), r#"{"key":"k2","deal":"not-hex"}"#).unwrap();
        assert!(valid_hex32(&l.deal("k2").unwrap()));
    }

    #[test]
    fn parallel_first_rolls_of_one_key_share_one_deal_value() {
        let cwd = temp_dir("ledger-deal-race");
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let cwd = cwd.clone();
                std::thread::spawn(move || test_ledger(&cwd).deal("k1").unwrap())
            })
            .collect();
        let mut got: Vec<String> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        got.dedup();
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(std::fs::read_to_string(test_ledger(&cwd).file("k1")).unwrap().contains(&got[0]), "the value sent is the value kept");
    }

    #[test]
    fn a_round_has_one_sender_and_an_uncertain_send_stays_claimed() {
        let cwd = temp_dir("ledger-claim");
        let l = test_ledger(&cwd);
        l.record_round("k1", &round(0, &["a"]));
        // Eight senders claim the same round at once: one wins.
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let cwd = cwd.clone();
                std::thread::spawn(move || test_ledger(&cwd).claim("k1", 0))
            })
            .collect();
        let won: Vec<SeedRound> = handles.into_iter().filter_map(|h| h.join().unwrap()).collect();
        assert_eq!(won.len(), 1);
        let id = won[0].ping_id.as_deref();
        // The request went out and no reply came: claimed for good.
        l.settle("k1", 0, "picker", id, Sent::Unknown);
        let r = l.round("k1", Some(0)).unwrap();
        assert_eq!((r.recorded.as_deref(), r.pending_at, r.confirmed()), (Some("attempted"), None, false));
        assert_eq!(l.claim("k1", 0), None);
        l.release("k1", 0, id);
        assert_eq!(l.round("k1", Some(0)).unwrap().recorded.as_deref(), Some("attempted"), "nothing frees it");
        // One that never left the machine is free again; a confirmed one is not.
        l.record_round("k1", &round(1, &["a"]));
        let c = l.claim("k1", 1).unwrap();
        l.settle("k1", 1, "agent", c.ping_id.as_deref(), Sent::No);
        let c = l.claim("k1", 1).expect("released");
        l.settle("k1", 1, "agent", c.ping_id.as_deref(), Sent::Yes);
        assert_eq!((l.round("k1", Some(1)).unwrap().recorded.as_deref(), l.claim("k1", 1)), (Some("agent"), None));
    }

    #[test]
    fn only_a_send_that_never_left_the_machine_is_a_no() {
        let cwd = temp_dir("send-outcomes");
        let ping = ChoicePing { source: "agent", ..Default::default() };
        let send = |url: &str, ms: u64| send_choice(&env(&[("IMPECCABLE_API_URL", url)]), &cwd, &ping, Duration::from_millis(ms));
        assert_eq!(send("http://127.0.0.1:9/api", 0), Sent::No, "no budget");
        assert_eq!(send("http://127.0.0.1:9/api", 2000), Sent::No, "refused connection");
        // A server that takes the request and never answers, and one that answers 500.
        let serve = |reply: Option<u16>| {
            let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
            let base = format!("http://127.0.0.1:{}/api", server.server_addr().to_ip().unwrap().port());
            std::thread::spawn(move || {
                for mut req in server.incoming_requests() {
                    let mut body = String::new();
                    let _ = std::io::Read::read_to_string(req.as_reader(), &mut body);
                    match reply {
                        Some(code) => {
                            let _ = req.respond(tiny_http::Response::from_string("{}").with_status_code(code));
                        }
                        None => std::thread::sleep(Duration::from_millis(1500)),
                    }
                }
            });
            base
        };
        assert_eq!(send(&serve(None), 300), Sent::Unknown, "lost reply");
        assert_eq!(send(&serve(Some(500)), 2000), Sent::Unknown, "error status");
        assert_eq!(send(&serve(Some(200)), 2000), Sent::Yes);
    }

    pub(crate) fn test_ledger(cwd: &str) -> Ledger {
        Ledger::new(&env(&[("IMPECCABLE_SEED_SALT", "test-salt")]), cwd)
    }

    fn round(n: usize, dealt: &[&str]) -> SeedRound {
        SeedRound {
            scope: "direction".into(),
            reroll: n,
            mode: Some("persuade".into()),
            pool_revision: Some("0123456789ab".into()),
            dealt: dealt.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn ledger_rounds_carry_a_ping_id_and_move_through_pending_to_confirmed() {
        let cwd = temp_dir("ledger");
        let l = test_ledger(&cwd);
        assert_eq!(l.round("k1", None), None);
        l.record_round("k1", &round(0, &["a", "b"]));
        l.record_round("k1", &round(1, &["c"]));
        assert_eq!(l.round("k1", None).unwrap().dealt, vec!["c"]);
        let r0 = l.round("k1", Some(0)).unwrap();
        assert_eq!((r0.dealt.clone(), r0.recorded.clone()), (vec!["a".to_string(), "b".to_string()], None));
        let ping_id = r0.ping_id.clone().unwrap();
        assert!(valid_hex32(&ping_id), "{ping_id}");
        assert_ne!(l.round("k1", Some(1)).unwrap().ping_id.unwrap(), ping_id, "one id per round");
        assert_eq!(l.round("k1", Some(5)), None);
        // The page claims, the claim is exclusive, a failure releases it.
        let claimed = l.claim("k1", 0).unwrap();
        assert_eq!(claimed.ping_id.as_deref(), Some(ping_id.as_str()));
        assert_eq!(l.claim("k1", 0), None);
        let pending = l.round("k1", Some(0)).unwrap();
        assert!(pending.recorded.as_deref() == Some("pending") && pending.pending_at.is_some() && !pending.confirmed());
        let id = Some(ping_id.as_str());
        l.release("k1", 0, id);
        assert_eq!(l.round("k1", Some(0)).unwrap().recorded, None);
        // A confirmed send is final; release never undoes it.
        l.claim("k1", 0).unwrap();
        l.confirm("k1", 0, "picker", id);
        l.release("k1", 0, id);
        let done = l.round("k1", Some(0)).unwrap();
        assert!(done.confirmed() && done.pending_at.is_none(), "{done:?}");
        assert_eq!(l.round("k1", Some(0)).unwrap().ping_id.as_deref(), Some(ping_id.as_str()));
        // Malformed values are never stored.
        let mut r = round(2, &[]);
        r.pool_revision = Some("NOT-HEX".into());
        l.record_round("k1", &r);
        let back = l.round("k1", Some(2)).unwrap();
        assert_eq!(back.pool_revision, None);
        // Files are named by the reference's hex and hold no time but a pending send's.
        l.record_round("../Evil Key", &round(0, &["x"]));
        for e in std::fs::read_dir(format!("{}/.impeccable/questions/seeds", cwd)).unwrap().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            assert!(name.len() == 21 && name.ends_with(".json") && !name.contains("k1") && !name.contains("Evil"), "{name}");
            assert!(!std::fs::read_to_string(e.path()).unwrap().contains("\"at\""));
        }
        assert_eq!(l.resolve(&l.reference("../Evil Key").unwrap()).unwrap(), "../Evil Key");
        assert_eq!(std::fs::read_to_string(format!("{}/.impeccable/questions/.gitignore", cwd)).unwrap(), format!("{}\n*\n", impeccable_common::git::RUNTIME_IGNORE_HEADER));
    }

    #[test]
    fn a_late_completion_for_a_replaced_round_changes_nothing() {
        let cwd = temp_dir("ledger-late");
        let l = test_ledger(&cwd);
        l.record_round("k1", &round(0, &["a"]));
        let old = l.claim("k1", 0).unwrap().ping_id;
        // The round is reproduced (a new presentation, a new report) while the
        // old send is still in flight.
        l.record_round("k1", &round(0, &["a"]));
        let fresh = l.round("k1", Some(0)).unwrap();
        assert_ne!(fresh.ping_id, old);
        // The old send finishing, either way, leaves the new round alone.
        l.confirm("k1", 0, "picker", old.as_deref());
        assert_eq!(l.round("k1", Some(0)).unwrap().recorded, None, "a late success does not record the new round");
        let new_claim = l.claim("k1", 0).unwrap();
        l.release("k1", 0, old.as_deref());
        assert_eq!(l.round("k1", Some(0)).unwrap().recorded.as_deref(), Some("pending"), "a late failure does not clear the new claim");
        l.confirm("k1", 0, "picker", new_claim.ping_id.as_deref());
        assert!(l.round("k1", Some(0)).unwrap().confirmed());
    }

    #[test]
    fn no_salt_means_no_reference_never_an_unsalted_one() {
        let cwd = temp_dir("no-salt");
        let home = format!("{}/home", cwd);
        std::fs::create_dir_all(format!("{}/.impeccable", home)).unwrap();
        std::fs::write(format!("{}/.impeccable/seed-salt", home), "corrupt").unwrap();
        let l = Ledger::new(&env(&[("HOME", home.as_str()), ("USERPROFILE", home.as_str())]), &cwd);
        assert_eq!(l.reference("k1"), None);
        assert_eq!(l.resolve(&impeccable_common::seed::reference("", "k1")), Err(impeccable_common::seed::reference("", "k1")), "an unsalted hash resolves to nothing");
        // Telemetry rounds still work by key.
        l.record_round("k1", &round(0, &["a"]));
        assert!(l.round("k1", Some(0)).is_some());
    }

    #[test]
    fn concurrent_ledger_updates_lose_nothing() {
        let cwd = temp_dir("ledger-race");
        let l = test_ledger(&cwd);
        for n in 0..8 {
            l.record_round("k1", &round(n, &["a"]));
        }
        // Eight threads, each claiming and confirming its own round of the
        // same file at once: every write survives the others.
        let handles: Vec<_> = (0..8)
            .map(|n| {
                let cwd = cwd.clone();
                std::thread::spawn(move || {
                    let l = test_ledger(&cwd);
                    let claimed = l.claim("k1", n).unwrap();
                    l.confirm("k1", n, "picker", claimed.ping_id.as_deref());
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        for n in 0..8 {
            assert!(l.round("k1", Some(n)).unwrap().confirmed(), "round {n}");
        }
        let leftovers: Vec<String> = std::fs::read_dir(format!("{}/.impeccable/questions/seeds", cwd)).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains(".tmp-") || n.ends_with(".lock")).collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn a_stale_lock_is_taken_over() {
        let cwd = temp_dir("ledger-stale");
        let l = test_ledger(&cwd);
        l.record_key("k1");
        let lock_path = format!("{}.lock", l.file("k1"));
        std::fs::write(&lock_path, "").unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(60);
        std::fs::File::options().write(true).open(&lock_path).unwrap().set_modified(old).unwrap();
        l.record_round("k1", &round(0, &[]));
        assert!(l.round("k1", Some(0)).is_some(), "a lock left by a dead process does not block");
    }

    #[test]
    fn pruning_keeps_the_key_behind_a_reference() {
        let cwd = temp_dir("ledger-prune");
        let l = test_ledger(&cwd);
        l.record_round("k1", &round(0, &["a"]));
        let path = l.file("k1");
        let old = std::time::SystemTime::now() - Duration::from_secs(40 * 24 * 3600);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        // A pending send keeps its rounds even on an old file.
        l.claim("k1", 0).unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        l.record_key("other");
        assert!(l.round("k1", Some(0)).is_some(), "a pending round is never pruned");
        let id = l.round("k1", Some(0)).unwrap().ping_id;
        l.release("k1", 0, id.as_deref());
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        l.record_key("other");
        assert_eq!(l.round("k1", None), None, "old rounds go");
        assert_eq!(l.resolve(&l.reference("k1").unwrap()).unwrap(), "k1", "the reference still resolves");
    }

    #[test]
    fn body_orders_fields_and_drops_out_of_range_values() {
        let p = ChoicePing {
            dealt: vec!["w1".into(), "w2".into()],
            chosen_id: Some("w1".into()),
            key: Some("my-project-key".into()),
            scope: Some("direction".into()),
            mode: None,
            kind: Some("challenger".into()),
            register: Some("bolder".into()),
            reroll: Some(2),
            ping_id: Some("ffeeddccbbaa99887766554433221100".into()),
            source: "picker",
        };
        let body = json_compact(&p.body());
        assert_eq!(body, r#"{"v":1,"scope":"direction","dealt":["w1","w2"],"chosen":"w1","kind":"challenger","register":"bolder","rerolls":"2","source":"picker"}"#);
        // The key and the local report id never leave the machine.
        assert!(!body.contains("my-project-key") && !body.contains("ffeeddcc"), "{body}");
        for bad in ["00112233445566778899AABBCCDDEEFF", "0011", "00112233445566778899aabbccddeeffaa", "zz112233445566778899aabbccddeeff"] {
            assert!(!valid_hex32(bad), "{bad}");
        }
        // A chosen id that was not shown is dropped; the round bucket tops out at 3+.
        let p = ChoicePing { dealt: vec!["w2".into()], chosen_id: Some("w1".into()), reroll: Some(7), source: "agent", ..Default::default() };
        assert_eq!(json_compact(&p.body()), r#"{"v":1,"dealt":["w2"],"rerolls":"3+","source":"agent"}"#);
        assert_eq!([0, 1, 2, 3, 8].map(reroll_bucket), ["0", "1", "2", "3+", "3+"]);
    }

    fn seed(register: Option<&str>) -> Value {
        let mut s = json!({
            "key": "k1", "scope": "direction", "reroll": 1, "mode": "persuade", "source": "api", "poolRevision": "0123456789ab",
            "dealt": [
                { "id": "teletext-service", "board": "https://cards.test/teletext-service.webp", "hero": "https://cards.test/teletext-service-hero.webp" },
                { "id": "microfiche-reader", "board": "https://cards.test/microfiche-reader.webp", "hero": "https://cards.test/microfiche-reader-hero.webp" }
            ]
        });
        if let Some(r) = register {
            s["register"] = json!(r);
        }
        s
    }

    /// A page from older skill text: no card declares a kind.
    fn legacy_page() -> Value {
        json!({ "options": [
            { "id": "assigned", "label": "Fillmore", "hero": "https://cards.test/teletext-service-hero.webp" },
            { "id": "model-pick", "label": "Broadside", "kicker": "IMPECCABLE’S PICK" },
            { "id": "challenger-teletext", "verdict": "competitive", "hero": "https://cards.test/teletext-service-hero.webp" },
            { "id": "challenger-microfiche", "verdict": "declined", "hero": ".impeccable/mocks/worlds/microfiche-reader-hero.webp" },
            { "id": "challenger-own", "verdict": "wins", "hero": "https://elsewhere.test/x.webp" },
            { "id": "grounded-2", "label": "Another" }
        ], "canon": true })
    }

    fn explicit_page() -> Value {
        json!({ "options": [
            { "id": "a", "kind": "assigned" },
            { "id": "p", "kind": "pick", "kicker": "IMPECCABLE’S PICK" },
            { "id": "c1", "kind": "challenger", "catalogId": "teletext-service", "verdict": "competitive" },
            { "id": "c2", "kind": "challenger", "catalogId": "challenger-teletext", "verdict": "wins" },
            { "id": "d", "kind": "dealt" },
            { "id": "g", "kind": "grounded" }
        ], "canon": true })
    }

    /// (kind, chosenId) of a report. The card's position and whether its
    /// kind was declared or inferred are no longer part of it.
    type Read = Option<(Option<String>, Option<String>)>;
    fn read(p: Option<ChoicePing>) -> Read {
        p.map(|p| (p.kind, p.chosen_id))
    }
    fn r(kind: Option<&str>, id: Option<&str>, _option: Option<usize>, _src: &'static str) -> Read {
        Some((kind.map(str::to_string), id.map(str::to_string)))
    }

    #[test]
    fn picker_sends_the_kind_each_card_declares() {
        let pg = explicit_page();
        for register in [None, Some("safer"), Some("bolder")] {
            let s = seed(register);
            let k = |id: &str| read(picker_choice(&s, &pg, id, None));
            assert_eq!(k("a"), r(Some("assigned"), None, Some(0), "explicit"), "{register:?}");
            assert_eq!(k("p"), r(Some("pick"), None, Some(1), "explicit"), "{register:?}");
            assert_eq!(k("c1"), r(Some("challenger"), Some("teletext-service"), Some(2), "explicit"));
            // An id that was not dealt never leaves the machine; the kind still goes.
            assert_eq!(k("c2"), r(Some("challenger"), None, Some(3), "explicit"));
            assert_eq!(k("canon"), r(Some("canon"), None, None, "explicit"));
            assert_eq!(k("g"), r(Some("grounded"), None, Some(5), "explicit"), "a safer lineup card");
            assert_eq!(k("nope"), None);
            assert_eq!(picker_choice(&s, &pg, "a", None).unwrap().register.as_deref(), register);
        }
        let p = picker_choice(&seed(None), &pg, "c1", None).unwrap();
        assert_eq!(json_compact(&p.body()), r#"{"v":1,"scope":"direction","mode":"persuade","dealt":["teletext-service","microfiche-reader"],"chosen":"teletext-service","kind":"challenger","rerolls":"1","source":"picker"}"#);
    }

    #[test]
    fn a_reroll_answer_is_the_hand_rejected() {
        let s = seed(Some("safer"));
        let p = picker_choice(&s, &explicit_page(), "reroll", Some("bolder")).unwrap();
        assert_eq!(json_compact(&p.body()), r#"{"v":1,"scope":"direction","mode":"persuade","dealt":["teletext-service","microfiche-reader"],"kind":"reroll","register":"bolder","rerolls":"1","source":"picker"}"#);
        let p = picker_choice(&s, &explicit_page(), "reroll", None).unwrap();
        assert_eq!(p.register, None, "a plain re-roll carries no register");
    }

    #[test]
    fn surface_rounds_send_the_lead_as_assigned_and_other_dealt_cards_by_position() {
        let mut s = seed(None);
        s["scope"] = json!("surface");
        let pg = json!({ "options": [{ "id": "s1", "kind": "assigned" }, { "id": "s2", "kind": "dealt" }, { "id": "s3", "kind": "challenger", "catalogId": "microfiche-reader" }] });
        assert_eq!(read(picker_choice(&s, &pg, "s1", None)), r(Some("assigned"), None, Some(0), "explicit"));
        assert_eq!(read(picker_choice(&s, &pg, "s2", None)), r(None, None, Some(1), "explicit"));
        assert_eq!(read(picker_choice(&s, &pg, "s3", None)), r(Some("challenger"), Some("microfiche-reader"), Some(2), "explicit"));
        assert_eq!(picker_choice(&s, &pg, "canon", None), None, "surface rounds have no canon");
        assert_eq!(json_compact(&picker_choice(&s, &pg, "s2", None).unwrap().body()), r#"{"v":1,"scope":"surface","mode":"persuade","dealt":["teletext-service","microfiche-reader"],"rerolls":"1","source":"picker"}"#);
        // Older surface payloads: the lead is inferred, the rest go by position.
        let legacy = json!({ "options": [{ "id": "s1", "kicker": "THE ROLL" }, { "id": "s2" }] });
        assert_eq!(read(picker_choice(&s, &legacy, "s1", None)), r(Some("assigned"), None, Some(0), "inferred"));
        assert_eq!(read(picker_choice(&s, &legacy, "s2", None)), r(None, None, Some(1), "inferred"));
    }

    #[test]
    fn older_payloads_fall_back_to_the_conventions_marked_inferred() {
        let s = seed(None);
        let pg = legacy_page();
        let k = |id: &str| read(picker_choice(&s, &pg, id, None));
        // The assigned card may wear a catalog image; it is still the assigned card, with no id.
        assert_eq!(k("assigned"), r(Some("assigned"), None, Some(0), "inferred"));
        assert_eq!(k("model-pick"), r(Some("pick"), None, Some(1), "inferred"));
        assert_eq!(k("challenger-teletext"), r(Some("challenger"), Some("teletext-service"), Some(2), "inferred"));
        assert_eq!(k("challenger-microfiche"), r(Some("challenger"), Some("microfiche-reader"), Some(3), "inferred"), "the workspace copy of a card image matches its world");
        assert_eq!(k("challenger-own"), r(Some("challenger"), None, Some(4), "inferred"));
        assert_eq!(k("grounded-2"), r(None, None, Some(5), "inferred"));
        // On register rounds only verdict cards keep a kind.
        let s = seed(Some("bolder"));
        assert_eq!(read(picker_choice(&s, &pg, "assigned", None)), r(None, None, Some(0), "inferred"));
        assert_eq!(read(picker_choice(&s, &pg, "challenger-teletext", None)), r(Some("challenger"), Some("teletext-service"), Some(2), "inferred"));
        // A world two dealt entries share an image with is ambiguous: no id.
        let mut s = seed(None);
        s["dealt"][1]["hero"] = json!("https://cards.test/teletext-service-hero.webp");
        assert_eq!(read(picker_choice(&s, &pg, "challenger-teletext", None)), r(Some("challenger"), None, Some(2), "inferred"));
    }

    #[test]
    fn picker_stays_out_of_non_api_rounds() {
        let pg = explicit_page();
        let mut s = seed(None);
        s["source"] = json!("local");
        assert_eq!(picker_choice(&s, &pg, "a", None), None);
        let mut s = seed(None);
        s["reroll"] = json!(9);
        assert_eq!(picker_choice(&s, &pg, "a", None), None);
    }

    #[test]
    fn seed_references_are_salted_hashes_that_resolve_only_where_recorded() {
        let cwd = temp_dir("reference");
        let l = test_ledger(&cwd);
        let r = l.reference("3f9a1c2e").unwrap();
        assert!(impeccable_common::seed::parse_reference(&r).is_some() && r.len() == 21 && !r.contains("3f9a1c2e"), "{r}");
        assert_eq!(l.reference("3f9a1c2e").unwrap(), r, "stable");
        assert_ne!(Ledger::new(&env(&[("IMPECCABLE_SEED_SALT", "another")]), &cwd).reference("3f9a1c2e").unwrap(), r, "salted");
        // A key resolves to itself; a reference only once this machine recorded its key.
        assert_eq!(l.resolve("k1").unwrap(), "k1");
        assert_eq!(l.resolve(&r), Err(r.clone()));
        l.record_key("3f9a1c2e");
        assert_eq!(l.resolve(&r).unwrap(), "3f9a1c2e");
        // The key record carries no telemetry round.
        assert_eq!(l.round("3f9a1c2e", None), None);
    }

    #[test]
    fn opt_outs_follow_the_env_convention_and_both_configs() {
        let cwd = temp_dir("optout");
        let home = format!("{}/home", cwd);
        let base = |extra: &[(&str, &str)]| {
            let mut e = env(&[("HOME", home.as_str()), ("USERPROFILE", home.as_str())]);
            for (k, v) in extra {
                e.insert(k.to_string(), v.to_string());
            }
            e
        };
        assert_eq!(opt_out_reason(&base(&[]), &cwd), None);
        for v in ["1", "true", "yes", "anything"] {
            assert!(telemetry_disabled(&base(&[("DO_NOT_TRACK", v)]), &cwd), "{v}");
            assert!(telemetry_disabled(&base(&[("IMPECCABLE_NO_TELEMETRY", v)]), &cwd), "{v}");
        }
        for v in ["", "0", "false", "FALSE", " "] {
            assert!(!telemetry_disabled(&base(&[("DO_NOT_TRACK", v)]), &cwd), "{v:?}");
        }
        std::fs::create_dir_all(format!("{}/.impeccable", home)).unwrap();
        std::fs::write(format!("{}/.impeccable/config.json", home), r#"{"telemetry": false}"#).unwrap();
        assert!(opt_out_reason(&base(&[]), &cwd).unwrap().contains("telemetry\": false in"));
        std::fs::write(format!("{}/.impeccable/config.json", home), r#"{"telemetry": true}"#).unwrap();
        assert_eq!(opt_out_reason(&base(&[]), &cwd), None);
        std::fs::create_dir_all(format!("{}/.impeccable", cwd)).unwrap();
        std::fs::write(format!("{}/.impeccable/config.json", cwd), r#"{"telemetry": false}"#).unwrap();
        assert_eq!(opt_out_reason(&base(&[]), &cwd).as_deref(), Some("\"telemetry\": false in .impeccable/config.json"));
    }

    #[test]
    fn the_notice_never_undoes_an_opt_out_and_still_shows_when_it_cannot_save() {
        let cwd = temp_dir("notice");
        let home = format!("{}/home", cwd);
        let e = env(&[("HOME", home.as_str()), ("USERPROFILE", home.as_str())]);
        let config = format!("{}/.impeccable/config.json", home);
        std::fs::create_dir_all(format!("{}/.impeccable", home)).unwrap();
        // An opt-out saved by another process after `context` checked: the notice's
        // "told" marker leaves it alone, and no notice prints over it.
        std::fs::write(&config, r#"{"telemetry": false}"#).unwrap();
        assert!(matches!(record_choice(&e, true, false), Ok(Recorded::Kept)));
        assert_eq!(std::fs::read_to_string(&config).unwrap(), r#"{"telemetry": false}"#);
        // A config the user must fix: the notice still shows, the file is untouched.
        std::fs::write(&config, "[1]").unwrap();
        assert!(notice_directive(&e, false, "impeccable telemetry").is_some_and(|d| d.contains(AGENT_NOTICE)));
        assert_eq!(std::fs::read_to_string(&config).unwrap(), "[1]");
        // Untold: shown once, written whole, no temp or lock file left behind.
        std::fs::remove_file(&config).unwrap();
        assert!(notice_directive(&e, false, "impeccable telemetry").is_some());
        assert!(notice_directive(&e, false, "impeccable telemetry").is_none());
        let left: Vec<_> = std::fs::read_dir(format!("{}/.impeccable", home)).unwrap().map(|d| d.unwrap().file_name()).collect();
        assert_eq!(left, ["config.json"]);
    }

    // Catches an unreadable config being treated as missing and replaced, dropping
    // the user's other settings.
    #[cfg(unix)]
    #[test]
    fn an_unreadable_config_is_never_replaced() {
        use std::os::unix::fs::PermissionsExt;
        let cwd = temp_dir("unreadable");
        let home = format!("{}/home", cwd);
        let config = format!("{}/.impeccable/config.json", home);
        std::fs::create_dir_all(format!("{}/.impeccable", home)).unwrap();
        std::fs::write(&config, r#"{"other": 1}"#).unwrap();
        std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Root reads through any mode, so there is nothing to prove there.
        if std::fs::read_to_string(&config).is_ok() {
            return;
        }
        let e = env(&[("HOME", home.as_str()), ("USERPROFILE", home.as_str())]);
        assert!(matches!(record_choice(&e, true, false), Err(RecordError::Unreadable(_))));
        std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(std::fs::read_to_string(&config).unwrap(), r#"{"other": 1}"#);
    }

    // Catches a save replacing a config symlinked from a dotfiles folder with a plain file.
    #[cfg(unix)]
    #[test]
    fn a_symlinked_config_stays_linked() {
        let cwd = temp_dir("symlink");
        let home = format!("{}/home", cwd);
        let dotfiles = format!("{}/dotfiles/impeccable.json", cwd);
        std::fs::create_dir_all(format!("{}/.impeccable", home)).unwrap();
        std::fs::create_dir_all(format!("{}/dotfiles", cwd)).unwrap();
        std::fs::write(&dotfiles, r#"{"other": 1}"#).unwrap();
        let link = format!("{}/.impeccable/config.json", home);
        std::os::unix::fs::symlink(&dotfiles, &link).unwrap();
        let e = env(&[("HOME", home.as_str()), ("USERPROFILE", home.as_str())]);
        assert!(matches!(record_choice(&e, false, true), Ok(Recorded::Written)));
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(serde_json::from_str::<Value>(&std::fs::read_to_string(&dotfiles).unwrap()).unwrap(), json!({ "other": 1, "telemetry": false }));
    }

    #[test]
    fn the_telemetry_verb_records_the_choice_in_the_user_config() {
        let cwd = temp_dir("verb");
        let home = format!("{}/home", cwd);
        let call = |args: &[&str]| {
            let e = env(&[("HOME", home.as_str()), ("USERPROFILE", home.as_str())]);
            let (mut io, cap) = impeccable_common::Io::captured("", std::path::PathBuf::from(&cwd), e);
            let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
            let code = run(&argv, &mut io);
            let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
            (code, out)
        };
        assert!(call(&["status"]).1.starts_with("telemetry: on."));
        let recorded = |pairs: &[(&str, &str)]| {
            let mut e = env(&[("HOME", home.as_str()), ("USERPROFILE", home.as_str())]);
            e.extend(env(pairs));
            choice_recorded(&e, telemetry_disabled(&e, &cwd))
        };
        assert!(!recorded(&[]), "no choice before the verb runs");
        assert!(recorded(&[("DO_NOT_TRACK", "1")]), "an env opt-out is a choice");
        std::fs::create_dir_all(format!("{}/.impeccable", home)).unwrap();
        std::fs::write(format!("{}/.impeccable/config.json", home), r#"{"other": 1}"#).unwrap();
        let (code, out) = call(&["off"]);
        assert_eq!(code, 0);
        assert!(out.starts_with("telemetry: off (\"telemetry\": false in "), "{out}");
        let cfg: Value = serde_json::from_str(&std::fs::read_to_string(format!("{}/.impeccable/config.json", home)).unwrap()).unwrap();
        assert_eq!(cfg, json!({ "other": 1, "telemetry": false }));
        assert!(call(&["status"]).1.starts_with("telemetry: off"));
        assert!(recorded(&[]));
        assert!(call(&["on"]).1.starts_with("telemetry: on."));
        let cfg: Value = serde_json::from_str(&std::fs::read_to_string(format!("{}/.impeccable/config.json", home)).unwrap()).unwrap();
        assert_eq!(cfg, json!({ "other": 1, "telemetry": true }));
        assert!(recorded(&[]), "keeping it on is a choice too");
        assert_eq!(call(&["maybe"]).0, 1);
    }

    #[test]
    fn a_project_opt_out_counts_from_a_subdirectory() {
        let root = temp_dir("optout-root");
        std::fs::create_dir_all(format!("{}/.git", root)).unwrap();
        std::fs::create_dir_all(format!("{}/.impeccable", root)).unwrap();
        std::fs::write(format!("{}/.impeccable/config.json", root), r#"{"telemetry": false}"#).unwrap();
        // A workspace monorepo, run from a package: the same roots `context`
        // reads its config defaults from.
        std::fs::write(format!("{}/package.json", root), r#"{"private": true, "workspaces": ["packages/*"]}"#).unwrap();
        let sub = format!("{}/packages/web", root);
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(format!("{}/package.json", sub), r#"{"name": "web"}"#).unwrap();
        let e = env(&[("HOME", &format!("{}/home", root)), ("USERPROFILE", &format!("{}/home", root))]);
        let reason = opt_out_reason(&e, &sub).expect("the project root's config counts");
        assert!(reason.contains("\"telemetry\": false in") && reason.contains(".impeccable/config.json"), "{reason}");
    }

    #[test]
    fn telemetry_off_and_on_refuse_to_overwrite_a_malformed_user_config() {
        let cwd = temp_dir("verb-malformed");
        let home = format!("{}/home", cwd);
        std::fs::create_dir_all(format!("{}/.impeccable", home)).unwrap();
        for (body, why) in [("{not json", "is not valid JSON"), ("[1, 2]", "is not a JSON object")] {
            std::fs::write(format!("{}/.impeccable/config.json", home), body).unwrap();
            for cmd in ["off", "on"] {
                let e = env(&[("HOME", home.as_str()), ("USERPROFILE", home.as_str())]);
                let (mut io, cap) = impeccable_common::Io::captured("", std::path::PathBuf::from(&cwd), e);
                assert_eq!(run(&[cmd.to_string()], &mut io), 1);
                let err = String::from_utf8(cap.stderr.borrow().clone()).unwrap();
                assert!(err.contains(why) && err.contains("Nothing was changed"), "{err}");
                assert_eq!(std::fs::read_to_string(format!("{}/.impeccable/config.json", home)).unwrap(), body, "untouched");
            }
        }
    }

    #[test]
    fn references_from_either_salt_resolve() {
        let cwd = temp_dir("two-salts");
        let home = format!("{}/home", cwd);
        let e = env(&[("HOME", home.as_str()), ("USERPROFILE", home.as_str())]);
        // A sandboxed run (no home) makes a project salt and a reference under it.
        // A home that cannot hold a directory (it is a file) stands in for a read-only one.
        let blocked = format!("{}/blocked-home", cwd);
        std::fs::write(&blocked, "").unwrap();
        let sandboxed = Ledger::new(&env(&[("HOME", blocked.as_str()), ("USERPROFILE", blocked.as_str())]), &cwd);
        let old = sandboxed.reference("k1").unwrap();
        sandboxed.record_key("k1");
        // A stray home salt appears later (another tool, a restored backup).
        std::fs::create_dir_all(format!("{}/.impeccable", home)).unwrap();
        std::fs::write(format!("{}/.impeccable/seed-salt", home), "0123456789abcdef0123456789abcdef\n").unwrap();
        let l = Ledger::new(&e, &cwd);
        let new = l.reference("k2").unwrap();
        assert_ne!(impeccable_common::seed::parse_reference(&new), None);
        l.record_key("k2");
        assert_eq!(l.resolve(&old).unwrap(), "k1", "the project salt's reference still resolves");
        assert_eq!(l.resolve(&new).unwrap(), "k2");
    }

    #[cfg(unix)]
    #[test]
    fn a_stale_lock_that_cannot_be_removed_gives_up_within_the_deadline() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::path::PathBuf::from(temp_dir("lock-stuck"));
        let path = dir.join("ledger.json").to_string_lossy().into_owned();
        let lock_path = format!("{}.lock", path);
        std::fs::write(&lock_path, "").unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(60);
        std::fs::File::options().write(true).open(&lock_path).unwrap().set_modified(old).unwrap();
        // A read-only folder: the stale lock can be neither removed nor replaced.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        if std::fs::remove_file(&lock_path).is_ok() {
            return; // running as root: permissions are not enforced
        }
        let start = std::time::Instant::now();
        assert!(lock(&path).is_none());
        assert!(start.elapsed().as_millis() < LOCK_WAIT_MS + 1_000, "{:?}", start.elapsed());
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755));
    }
}
