//! Account-served `DESIGN.md` reader (`GET /cli/v1/design/file`).
//!
//! Used by `context` and `design-lookup` only when a repository has no local
//! `DESIGN.md`. Signed-out and scope-less runs make no network calls and never
//! prompt. Cached copies live per `issuer + login + repoKey` under the private
//! account folder, revalidate with `ETag` / `If-None-Match`, and are cleared
//! on logout or sign-in replacement.
use crate::config::Account;
use crate::http::{ApiError, Client};
use crate::oauth;
use crate::session::{self, now, Session};
use crate::store::{self, State, Store};
use impeccable_common::Io;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Largest account-served `DESIGN.md` body accepted from the service (512 KiB
/// decoded UTF-8 markdown).
pub const DESIGN_FILE_MAX: usize = 512 * 1024;
/// Separate streaming cap on the raw HTTP JSON envelope (576 KiB: 512 KiB
/// markdown plus 64 KiB for JSON escaping and metadata fields). Decoded
/// markdown is still strictly capped at [`DESIGN_FILE_MAX`] (512 KiB).
const DESIGN_ENVELOPE_MAX: u64 = (DESIGN_FILE_MAX + 64 * 1024) as u64;

/// How old a cached reply may be before `context` schedules a background check.
const REFRESH_AFTER_SECS: u64 = 60;
/// Shorter recheck when the service indicated it is refreshing the brief.
const REFRESHING_AFTER_SECS: u64 = 15;
/// Per-key in-flight claim / failure cooldown so repeated `context` boots
/// never pile up detached workers during outages.
const CLAIM_COOLDOWN_SECS: u64 = 30;
/// Overall wall-clock budget for one detached refresh worker (DNS + connect + read).
const WORKER_DEADLINE: Duration = Duration::from_secs(10);
/// Longer backoff for status codes that will not clear on the next command
/// (`403`, `404`, `422`, or `plan` state).
const BACKOFF_AFTER_SECS: u64 = 6 * 3600;
/// Maximum age of a cached `DESIGN.md` served offline while signed in.
const CACHE_TTL_SECS: u64 = 86_400;

fn valid_repo_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())
}

fn normalize_key(key: &str) -> Option<String> {
    valid_repo_key(key).then(|| key.to_ascii_lowercase())
}

fn has_scope(state: &State) -> bool {
    state.scopes.iter().any(|s| s == oauth::DESIGN_READ_SCOPE)
}

fn meta_path(account: &Account, login: u64, key_lower: &str) -> PathBuf {
    account
        .dir()
        .join(format!("design-file-{login}-{key_lower}.json"))
}

fn markdown_path(account: &Account, login: u64, key_lower: &str) -> PathBuf {
    account
        .dir()
        .join(format!("design-file-{login}-{key_lower}.md"))
}

fn claim_path(account: &Account, login: u64, key_lower: &str) -> PathBuf {
    account
        .dir()
        .join(format!("design-file-{login}-{key_lower}.claim"))
}

fn read_meta(path: &Path) -> Option<Value> {
    let bytes = store::read_private(path).ok()??;
    serde_json::from_slice(&bytes).ok()
}

fn read_claim(path: &Path) -> Option<(u64, u64)> {
    let bytes = store::read_private(path).ok()??;
    let text = std::str::from_utf8(&bytes).ok()?.trim();
    let mut parts = text.split_whitespace();
    let ts = parts.next()?.parse::<u64>().ok()?;
    let gen = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    Some((ts, gen))
}

fn write_claim(account: &Account, path: &Path, ts: u64, gen: u64) -> bool {
    store::private_dir(&account.dir()).is_ok()
        && store::write_private(path, format!("{ts} {gen}").as_bytes()).is_ok()
}

fn valid_markdown_file(path: &Path) -> bool {
    let Ok(Some(bytes)) = store::read_private(path) else {
        return false;
    };
    if bytes.is_empty() || bytes.len() > DESIGN_FILE_MAX {
        return false;
    }
    std::str::from_utf8(&bytes).is_ok_and(|s| !s.trim().is_empty())
}

/// Fast file-only check: whether this machine has a recorded sign-in that holds
/// `design:read`. Returns `false` for signed-out runs and older sign-ins, so
/// `context` and `design-lookup` do zero extra work for them.
pub fn signed_in_for_read(io: &Io) -> bool {
    let Ok(account) = Account::from_env(&io.env) else {
        return false;
    };
    Store::new(&account)
        .state()
        .is_some_and(|s| s.signed_in && has_scope(&s))
}

/// Repository key for the account-served `DESIGN.md` cache at `repo_dir`,
/// derived from `origin` without spawning git or touching the network. Returns
/// `None` outside a repository or when no account dir exists.
pub fn boot_key_at(io: &Io, origin: &crate::repo::Origin, repo_dir: &str) -> Option<String> {
    let account = Account::from_env(&io.env).ok()?;
    if !account.dir().is_dir() {
        return None;
    }
    origin.boot_repo_key(repo_dir, &io.env)?
}

/// Path to a cached, usable account-served `DESIGN.md` for `repo_key`, or
/// `None`. Strictly file-only: never touches the network, git, or keychain.
/// Cache filenames include the sign-in's `login` generation so a concurrent
/// sign-in replacement cannot swap the file's content underneath the caller.
pub fn boot_cached_path(io: &Io, repo_key: &str) -> Option<PathBuf> {
    let key = normalize_key(repo_key)?;
    let account = Account::from_env(&io.env).ok()?;
    let state = Store::new(&account)
        .state()
        .filter(|s| s.signed_in && has_scope(s))?;
    let meta = read_meta(&meta_path(&account, state.login, &key))?;
    let now = now();
    let validated_at = meta["validatedAt"]
        .as_u64()
        .or_else(|| meta["fetchedAt"].as_u64())?;
    if meta["version"] != 1
        || meta["issuer"] != account.issuer
        || meta["login"].as_u64() != Some(state.login)
        || meta["repoKey"].as_str() != Some(key.as_str())
        || meta["state"] != "ready"
        || validated_at > now
        || now - validated_at >= CACHE_TTL_SECS
    {
        return None;
    }
    let md = markdown_path(&account, state.login, &key);
    valid_markdown_file(&md).then_some(md)
}

/// File-only gate for `context`'s detached `design-file-refresh` worker.
pub fn refresh_wanted(io: &Io, repo_key: &str) -> bool {
    let off = |k: &str| io.env.get(k).is_some_and(|v| !v.is_empty());
    if off("CI") || off("IMPECCABLE_OFFLINE") {
        return false;
    }
    let Some(key) = normalize_key(repo_key) else {
        return false;
    };
    let Ok(account) = Account::from_env(&io.env) else {
        return false;
    };
    let Some(state) = Store::new(&account)
        .state()
        .filter(|s| s.signed_in && has_scope(s))
    else {
        return false;
    };
    let now = now();
    if read_claim(&claim_path(&account, state.login, &key))
        .is_some_and(|(at, _)| at <= now && now - at < CLAIM_COOLDOWN_SECS)
    {
        return false;
    }
    let Some(meta) = read_meta(&meta_path(&account, state.login, &key)) else {
        return true;
    };
    let matches_identity = meta["version"] == 1
        && meta["issuer"] == account.issuer
        && meta["login"].as_u64() == Some(state.login)
        && meta["repoKey"].as_str() == Some(key.as_str());
    if !matches_identity {
        return true;
    }
    let has_backoff = meta["retryAfter"].as_u64().is_some();
    let interval = meta["retryAfter"].as_u64().unwrap_or_else(|| {
        match meta["state"].as_str() {
            Some("ready") if meta["refreshing"] == true => REFRESHING_AFTER_SECS,
            Some("too_large" | "not_entitled" | "plan" | "forbidden" | "unavailable") => {
                BACKOFF_AFTER_SECS
            }
            _ => REFRESH_AFTER_SECS,
        }
    });
    let checked_at = meta["checkedAt"]
        .as_u64()
        .or_else(|| meta["fetchedAt"].as_u64());
    let fresh = checked_at.is_some_and(|at| at <= now && now - at < interval);
    if !fresh {
        return true;
    }
    // Always honor an explicit backoff window regardless of whether content exists.
    if has_backoff {
        return false;
    }
    // If metadata says ready without backoff but the markdown file was deleted, fetch again.
    meta["state"] == "ready" && !markdown_path(&account, state.login, &key).is_file()
}

/// Atomically claim a background refresh slot for `(login, repo_key)` without
/// blocking foreground `context` boot, so concurrent runs never pile up workers.
pub fn claim_refresh(io: &Io, repo_key: &str) -> bool {
    if !refresh_wanted(io, repo_key) {
        return false;
    }
    let Some(key) = normalize_key(repo_key) else {
        return false;
    };
    let Ok(account) = Account::from_env(&io.env) else {
        return false;
    };
    let store = Store::new(&account);
    // Strictly non-blocking on foreground `context` boot.
    let Ok(_lock) = store.lock_for(Duration::ZERO) else {
        return false;
    };
    let Some(state) = store.state().filter(|s| s.signed_in && has_scope(s)) else {
        return false;
    };
    let cpath = claim_path(&account, state.login, &key);
    let ts = now();
    let prev = read_claim(&cpath);
    if prev.is_some_and(|(at, _)| at <= ts && ts - at < CLAIM_COOLDOWN_SECS) {
        return false;
    }
    let meta_gen = read_meta(&meta_path(&account, state.login, &key))
        .and_then(|v| v["gen"].as_u64())
        .unwrap_or(0);
    let keep_gen = prev.map(|(_, g)| g).unwrap_or(0).max(meta_gen);
    write_claim(&account, &cpath, ts, keep_gen)
}

/// Remove every cached account-served `DESIGN.md` file (including claims and
/// crash-orphaned `.tmp` staging files) under this account folder. Called on
/// logout and when a new sign-in replaces the previous one.
pub fn clear(account: &Account) {
    let Ok(entries) = fs::read_dir(account.dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        if s.starts_with("design-file-") || s.starts_with(".design-file-") {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Lazily prune expired cache entries and files left by previous sign-ins
/// (caller holds the account lock), always skipping `active_key`.
fn prune_expired(account: &Account, current_login: u64, ts: u64, active_key: &str) {
    let Ok(entries) = fs::read_dir(account.dir()) else {
        return;
    };
    let current_prefix = format!("design-file-{current_login}-");
    let active_prefix = format!("design-file-{current_login}-{active_key}.");
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        if s.starts_with(".design-file-") {
            let _ = fs::remove_file(entry.path());
            continue;
        }
        if !s.starts_with("design-file-") || s.starts_with(&active_prefix) {
            continue;
        }
        if !s.starts_with(&current_prefix) {
            let _ = fs::remove_file(entry.path());
            continue;
        }
        if s.ends_with(".claim") {
            let expired = read_claim(&entry.path())
                .is_none_or(|(at, _)| at > ts || ts - at >= CLAIM_COOLDOWN_SECS);
            if expired {
                let _ = fs::remove_file(entry.path());
            }
        } else if s.ends_with(".json") {
            let expired = read_meta(&entry.path()).is_none_or(|v| {
                let at = v["checkedAt"]
                    .as_u64()
                    .or_else(|| v["validatedAt"].as_u64())
                    .or_else(|| v["fetchedAt"].as_u64());
                at.is_none_or(|at| at > ts || ts - at >= CACHE_TTL_SECS)
            });
            if expired {
                let _ = fs::remove_file(entry.path());
                let md = entry.path().with_extension("md");
                let _ = fs::remove_file(md);
            }
        }
    }
}

fn remove_file_quiet(path: &Path) {
    let _ = fs::remove_file(path);
}

fn write_meta(account: &Account, path: &Path, entry: &Value) {
    if store::private_dir(&account.dir()).is_ok() {
        let _ = store::write_private(path, entry.to_string().as_bytes());
    }
}

/// Authenticated bounded GET using an already-live access token (never renews
/// or spends a refresh token inside a detached worker). DNS, connect, and body
/// read are bounded by `deadline`.
fn fetch_design_file_within(
    account: Account,
    token: String,
    key: String,
    etag: Option<String>,
    deadline: std::time::Instant,
) -> Result<(u16, Option<String>, Value), ApiError> {
    let left = deadline.saturating_duration_since(std::time::Instant::now());
    if left.is_zero() {
        return Err(ApiError::Network("request timed out".into()));
    }
    session::read_within(left, move || {
        let rem = deadline.saturating_duration_since(std::time::Instant::now());
        if rem.is_zero() {
            return Err(ApiError::Network("request timed out".into()));
        }
        let url = format!("{}/cli/v1/design/file", account.issuer);
        let client = Client::with_deadline(&account, rem);
        client.get_conditional_bounded(
            &url,
            &token,
            etag.as_deref(),
            &[("Impeccable-Project", key.as_str())],
            DESIGN_ENVELOPE_MAX,
        )
    })
    .unwrap_or_else(|| Err(ApiError::Network("request timed out".into())))
}

/// Hidden detached worker `context` starts: `design-file-refresh --key <key>`.
/// Non-interactive, bounded, silent, exit 0 on normal and network failure paths.
/// Never renews a token: if no unexpired access token is available, it skips
/// the read and leaves cached metadata untouched.
pub fn run_refresh(args: &[String], io: &mut Io) -> i32 {
    let key_arg = match args {
        [flag, key] if flag == "--key" => key.as_str(),
        _ => {
            io.err("Usage: impeccable design-file-refresh --key <repository key>\n");
            return 2;
        }
    };
    if io.env.get("IMPECCABLE_OFFLINE").is_some_and(|v| !v.is_empty()) {
        return 0;
    }
    let Some(key) = normalize_key(key_arg) else {
        return 0;
    };
    let Ok(account) = Account::from_env(&io.env) else {
        return 0;
    };
    let deadline = std::time::Instant::now() + WORKER_DEADLINE;
    let store = Store::new(&account);
    let Some(state) = store.state().filter(|s| s.signed_in && has_scope(s)) else {
        return 0;
    };
    let login = state.login;
    let session_wait = deadline
        .saturating_duration_since(std::time::Instant::now())
        .min(Duration::from_secs(4));
    let Some(session) = Session::load_for_upload_waiting(&account, session_wait) else {
        return 0;
    };
    if !session.state.signed_in || session.state.login != login || !has_scope(&session.state) {
        return 0;
    }
    // Never spend a refresh token in a bounded detached worker: use only an
    // unexpired access token, otherwise skip cleanly with metadata untouched.
    let Some(token) = session.existing_access_token().map(str::to_string) else {
        return 0;
    };
    let mpath = meta_path(&account, login, &key);
    let mdpath = markdown_path(&account, login, &key);
    let cpath = claim_path(&account, login, &key);

    // Allocate a strictly monotonic per-key generation under the lock so
    // out-of-order responses can never overwrite a newer worker's commit.
    // Abort before fetching if the claim reservation cannot be written.
    let (my_gen, existing, etag) = {
        let lock_wait = deadline
            .saturating_duration_since(std::time::Instant::now())
            .min(Duration::from_secs(1));
        let Ok(_lock) = store.lock_for(lock_wait) else {
            return 0;
        };
        if !store
            .state()
            .is_some_and(|s| s.signed_in && s.login == login && has_scope(&s))
        {
            return 0;
        }
        let existing = read_meta(&mpath).filter(|v| {
            v["version"] == 1
                && v["issuer"] == account.issuer
                && v["login"].as_u64() == Some(login)
                && v["repoKey"].as_str() == Some(key.as_str())
        });
        let prev_claim_gen = read_claim(&cpath).map(|(_, g)| g).unwrap_or(0);
        let prev_meta_gen = existing.as_ref().and_then(|v| v["gen"].as_u64()).unwrap_or(0);
        let my_gen = prev_claim_gen.max(prev_meta_gen).saturating_add(1);
        if !write_claim(&account, &cpath, now(), my_gen) {
            return 0;
        }
        // Only send If-None-Match when we still have a usable body for a `ready` entry.
        let etag = existing
            .as_ref()
            .filter(|v| v["state"] != "ready" || valid_markdown_file(&mdpath))
            .and_then(|v| v["etag"].as_str())
            .filter(|e| !e.is_empty())
            .map(str::to_string);
        (my_gen, existing, etag)
    };

    let answer = fetch_design_file_within(account.clone(), token, key.clone(), etag, deadline);

    // Order cache writes and deletions with logout / sign-in replacement.
    let lock_wait = deadline
        .saturating_duration_since(std::time::Instant::now())
        .min(Duration::from_secs(3));
    let Ok(_lock) = store.lock_for(lock_wait) else {
        return 0;
    };
    let ts = now();
    match store.state() {
        Some(current) if current.signed_in && current.login == login => {
            if !has_scope(&current) {
                remove_file_quiet(&mdpath);
                remove_file_quiet(&mpath);
                remove_file_quiet(&cpath);
                return 0;
            }
        }
        _ => return 0,
    }

    // Require our exact claim reservation to still match at commit and no newer
    // generation to have committed before writing anything.
    let reservation_matches = read_claim(&cpath).is_some_and(|(_, g)| g == my_gen);
    let committed_gen = read_meta(&mpath)
        .and_then(|v| v["gen"].as_u64())
        .unwrap_or(0);
    if !reservation_matches || committed_gen >= my_gen {
        return 0;
    }

    match answer {
        Ok((304, new_etag, _)) => {
            if let Some(mut meta) = existing {
                if meta["state"] == "ready" && !valid_markdown_file(&mdpath) {
                    return 0;
                }
                meta["gen"] = my_gen.into();
                meta["validatedAt"] = ts.into();
                meta["checkedAt"] = ts.into();
                meta["fetchedAt"] = ts.into();
                if let Some(e) = new_etag.filter(|e| !e.is_empty()) {
                    meta["etag"] = e.into();
                }
                if let Some(obj) = meta.as_object_mut() {
                    obj.remove("retryAfter");
                }
                write_meta(&account, &mpath, &meta);
            }
            remove_file_quiet(&cpath);
        }
        Ok((200, new_etag, body)) => {
            if body["version"] != 1 {
                return 0;
            }
            let Some(st) = body["state"].as_str() else {
                return 0;
            };
            match st {
                "ready" => {
                    let Some(markdown) = body["markdown"].as_str() else {
                        return 0;
                    };
                    if markdown.trim().is_empty() || markdown.len() > DESIGN_FILE_MAX {
                        return 0;
                    }
                    if store::private_dir(&account.dir()).is_err() {
                        return 0;
                    }
                    // Write the markdown before metadata so metadata never points
                    // at a missing or half-written file.
                    if store::write_private(&mdpath, markdown.as_bytes()).is_err() {
                        return 0;
                    }
                    let mut meta = json!({
                        "version": 1,
                        "gen": my_gen,
                        "issuer": account.issuer,
                        "login": login,
                        "repoKey": key,
                        "state": "ready",
                        "etag": new_etag.unwrap_or_default(),
                        "validatedAt": ts,
                        "checkedAt": ts,
                        "fetchedAt": ts,
                        "refreshing": body["refreshing"] == true,
                    });
                    if let Some(repo) = body["repo"].as_str() {
                        meta["repo"] = repo.into();
                    }
                    if let Some(commit) = body["commit"].as_str() {
                        meta["commit"] = commit.into();
                    }
                    write_meta(&account, &mpath, &meta);
                }
                "none" | "unmatched" | "plan" => {
                    remove_file_quiet(&mdpath);
                    let mut meta = json!({
                        "version": 1,
                        "gen": my_gen,
                        "issuer": account.issuer,
                        "login": login,
                        "repoKey": key,
                        "state": st,
                        "etag": new_etag.unwrap_or_default(),
                        "validatedAt": ts,
                        "checkedAt": ts,
                        "fetchedAt": ts,
                    });
                    if let Some(repo) = body["repo"].as_str() {
                        meta["repo"] = repo.into();
                    }
                    if st == "plan" {
                        meta["retryAfter"] = BACKOFF_AFTER_SECS.into();
                    }
                    write_meta(&account, &mpath, &meta);
                }
                _ => {}
            }
            remove_file_quiet(&cpath);
        }
        Err(ApiError::Status { status: 401, .. }) => {
            // Never renew inside a detached worker: skip cleanly and leave
            // cached metadata untouched (claim stays as short cooldown).
        }
        Err(ApiError::Status { status: 422, .. }) => {
            remove_file_quiet(&mdpath);
            let meta = json!({
                "version": 1,
                "gen": my_gen,
                "issuer": account.issuer,
                "login": login,
                "repoKey": key,
                "state": "too_large",
                "etag": "",
                "validatedAt": ts,
                "checkedAt": ts,
                "fetchedAt": ts,
                "retryAfter": BACKOFF_AFTER_SECS,
            });
            write_meta(&account, &mpath, &meta);
            remove_file_quiet(&cpath);
        }
        Err(ApiError::Status { status: 403, ref code, .. }) => {
            remove_file_quiet(&mdpath);
            let state_label = if code.as_deref() == Some("not_entitled") {
                "not_entitled"
            } else {
                "forbidden"
            };
            let meta = json!({
                "version": 1,
                "gen": my_gen,
                "issuer": account.issuer,
                "login": login,
                "repoKey": key,
                "state": state_label,
                "etag": "",
                "validatedAt": ts,
                "checkedAt": ts,
                "fetchedAt": ts,
                "retryAfter": BACKOFF_AFTER_SECS,
            });
            write_meta(&account, &mpath, &meta);
            remove_file_quiet(&cpath);
        }
        Err(ApiError::Status { status: 404, .. }) => {
            remove_file_quiet(&mdpath);
            let meta = json!({
                "version": 1,
                "gen": my_gen,
                "issuer": account.issuer,
                "login": login,
                "repoKey": key,
                "state": "unavailable",
                "etag": "",
                "validatedAt": ts,
                "checkedAt": ts,
                "fetchedAt": ts,
                "retryAfter": BACKOFF_AFTER_SECS,
            });
            write_meta(&account, &mpath, &meta);
            remove_file_quiet(&cpath);
        }
        Err(ApiError::Status { status: 429, .. }) => {
            // Keep existing markdown AND its `validatedAt` freshness clock intact;
            // only bump `checkedAt` + `retryAfter` so rate limiting cannot keep
            // expired content alive forever.
            let mut meta = existing.unwrap_or_else(|| {
                json!({
                    "version": 1,
                    "issuer": account.issuer,
                    "login": login,
                    "repoKey": key,
                    "state": "none",
                    "etag": "",
                    "validatedAt": 0,
                })
            });
            meta["gen"] = my_gen.into();
            meta["checkedAt"] = ts.into();
            meta["retryAfter"] = REFRESH_AFTER_SECS.into();
            write_meta(&account, &mpath, &meta);
            remove_file_quiet(&cpath);
        }
        Ok(_) | Err(_) => {
            // Keep the claim file in place for CLAIM_COOLDOWN_SECS as failure cooldown.
        }
    }
    // Prune other expired entries AFTER committing the active entry, always
    // skipping `key` so a 304 or 429 on an older entry never loses its body.
    prune_expired(&account, login, ts, &key);
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fake::{browser, Fake};
    use std::collections::HashMap;

    const KEY_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const KEY_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn signed_in_env(name: &str, design_read: bool) -> (Fake, HashMap<String, String>) {
        let fake = Fake::start();
        fake.knobs.lock().unwrap().design_read = design_read;
        let env = fake.env(name);
        crate::login(&env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();
        (fake, env)
    }

    fn io_with(env: HashMap<String, String>) -> Io {
        let home = PathBuf::from(env.get("HOME").cloned().unwrap_or_else(|| "/tmp".into()));
        Io::captured("", home, env).0
    }

    #[test]
    fn signed_out_and_missing_scope_never_refresh_or_serve() {
        let fake = Fake::start();
        let env = fake.env("design-file-signed-out");
        let mut io = io_with(env);
        assert!(!signed_in_for_read(&io));
        assert!(!refresh_wanted(&io, KEY_A));
        assert!(!claim_refresh(&io, KEY_A));
        assert!(boot_cached_path(&io, KEY_A).is_none());
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        assert_eq!(fake.hits("/cli/v1/design/file"), 0);

        // Signed in WITHOUT design:read scope.
        let (fake2, env2) = signed_in_env("design-file-no-scope", false);
        let mut io2 = io_with(env2);
        assert!(!signed_in_for_read(&io2));
        assert!(!refresh_wanted(&io2, KEY_A));
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io2), 0);
        assert_eq!(fake2.hits("/cli/v1/design/file"), 0);
    }

    #[test]
    fn ready_response_caches_privately_per_login_and_revalidates_with_etag() {
        let (fake, env) = signed_in_env("design-file-ready", true);
        let body = json!({
            "version": 1,
            "state": "ready",
            "markdown": "# Acme Design\n\n## Palette\n- Ink: #111\n",
            "repo": "acme/web",
            "bytes": 41,
            "commit": "abcdef1234",
        });
        fake.route(
            "GET",
            "/cli/v1/design/file",
            200,
            vec![("etag", "\"etag-v1\"".into())],
            body.to_string(),
        );
        let mut io = io_with(env.clone());
        let account = Account::from_env(&env).unwrap();
        let login = Store::new(&account).state().unwrap().login;
        assert!(signed_in_for_read(&io));
        assert!(refresh_wanted(&io, KEY_A));
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);

        let cached = boot_cached_path(&io, KEY_A).expect("cached markdown path");
        assert!(
            cached
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(&format!("design-file-{login}-")),
            "cache filename must include login generation: {}",
            cached.display()
        );
        assert_eq!(
            fs::read_to_string(&cached).unwrap(),
            "# Acme Design\n\n## Palette\n- Ink: #111\n"
        );
        assert!(!refresh_wanted(&io, KEY_A));
        assert!(boot_cached_path(&io, KEY_B).is_none());
        {
            let reads = &fake.record.lock().unwrap().design_file_reads;
            assert_eq!(reads.len(), 1);
            assert_eq!(reads[0], (Some(KEY_A.into()), None));
        }

        // Age checkedAt past 60s and return 304 Not Modified.
        let mpath = meta_path(&account, login, KEY_A);
        let mut meta = read_meta(&mpath).unwrap();
        meta["checkedAt"] = (now() - 120).into();
        meta["fetchedAt"] = (now() - 120).into();
        write_meta(&account, &mpath, &meta);
        assert!(refresh_wanted(&io, KEY_A));

        fake.route(
            "GET",
            "/cli/v1/design/file",
            304,
            vec![("etag", "\"etag-v1\"".into())],
            b"",
        );
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        assert!(!refresh_wanted(&io, KEY_A));
        assert_eq!(
            fs::read_to_string(boot_cached_path(&io, KEY_A).unwrap()).unwrap(),
            "# Acme Design\n\n## Palette\n- Ink: #111\n"
        );
        {
            let reads = &fake.record.lock().unwrap().design_file_reads;
            assert_eq!(reads.len(), 2);
            assert_eq!(reads[1], (Some(KEY_A.into()), Some("\"etag-v1\"".into())));
        }

        // Plant a crash-orphaned .tmp staging file and verify logout clears everything.
        let orphan = account.dir().join(".design-file-1-abc.tmp");
        store::write_private(&orphan, b"partial").unwrap();
        crate::logout(&env).unwrap();
        assert!(boot_cached_path(&io, KEY_A).is_none());
        assert!(!mpath.exists());
        assert!(!cached.exists());
        assert!(!orphan.exists());
    }

    #[test]
    fn rate_limit_429_does_not_renew_24h_freshness_clock() {
        let (fake, env) = signed_in_env("design-file-429-ttl", true);
        let mut io = io_with(env.clone());
        let account = Account::from_env(&env).unwrap();
        let login = Store::new(&account).state().unwrap().login;

        fake.route(
            "GET",
            "/cli/v1/design/file",
            200,
            vec![("etag", "\"e1\"".into())],
            json!({ "version": 1, "state": "ready", "markdown": "# Initial\n" }).to_string(),
        );
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);

        // Age validatedAt close to expiry, then get 429: validatedAt must NOT move.
        let mpath = meta_path(&account, login, KEY_A);
        let mut meta = read_meta(&mpath).unwrap();
        let old_validated = now() - (CACHE_TTL_SECS - 10);
        meta["validatedAt"] = old_validated.into();
        meta["checkedAt"] = (now() - 120).into();
        write_meta(&account, &mpath, &meta);

        fake.route(
            "GET",
            "/cli/v1/design/file",
            429,
            vec![],
            json!({ "error": "too_many_requests" }).to_string(),
        );
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        let after = read_meta(&mpath).unwrap();
        assert_eq!(after["validatedAt"].as_u64(), Some(old_validated));
        assert!(boot_cached_path(&io, KEY_A).is_some());
        assert!(!refresh_wanted(&io, KEY_A));

        // Once validatedAt crosses 24h, even after a recent 429, content is not served.
        let mut expired = after;
        expired["validatedAt"] = (now() - CACHE_TTL_SECS - 1).into();
        write_meta(&account, &mpath, &expired);
        assert!(boot_cached_path(&io, KEY_A).is_none());
    }

    #[test]
    fn status_based_backoff_handles_any_403_404_and_422() {
        let (fake, env) = signed_in_env("design-file-status-backoff", true);
        let mut io = io_with(env.clone());
        let account = Account::from_env(&env).unwrap();
        let login = Store::new(&account).state().unwrap().login;
        let mpath = meta_path(&account, login, KEY_A);

        for (status, code, expected_state) in [
            (422, "other_unprocessable", "too_large"),
            (403, "insufficient_scope", "forbidden"),
            (403, "not_entitled", "not_entitled"),
            (404, "not_found", "unavailable"),
        ] {
            fake.route(
                "GET",
                "/cli/v1/design/file",
                200,
                vec![],
                json!({ "version": 1, "state": "ready", "markdown": "# Seed\n" }).to_string(),
            );
            assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
            let md = boot_cached_path(&io, KEY_A).unwrap();
            assert!(md.exists());

            fake.route(
                "GET",
                "/cli/v1/design/file",
                status,
                vec![],
                json!({ "error": code }).to_string(),
            );
            assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
            assert!(boot_cached_path(&io, KEY_A).is_none());
            assert!(!md.exists());
            let meta = read_meta(&mpath).unwrap();
            assert_eq!(meta["state"], expected_state);
            assert_eq!(meta["retryAfter"], BACKOFF_AFTER_SECS);
            assert!(!refresh_wanted(&io, KEY_A));
        }
    }

    #[test]
    fn claim_refresh_prevents_concurrent_spawn_pileups() {
        let (_fake, env) = signed_in_env("design-file-claim", true);
        let io = io_with(env);
        assert!(claim_refresh(&io, KEY_A));
        assert!(!refresh_wanted(&io, KEY_A));
        assert!(!claim_refresh(&io, KEY_A));
    }

    #[test]
    fn expired_token_and_401_skip_without_renewing_or_touching_metadata() {
        let fake = Fake::start();
        fake.knobs.lock().unwrap().design_read = true;
        let env = fake.env("design-file-no-renew");
        crate::login(&env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();

        let account = Account::from_env(&env).unwrap();
        let store = Store::new(&account);
        let state = store.state().unwrap();
        let mpath = meta_path(&account, state.login, KEY_A);
        let mut io = io_with(env.clone());

        // Seed cached metadata first.
        fake.route(
            "GET",
            "/cli/v1/design/file",
            200,
            vec![("etag", "\"e1\"".into())],
            json!({ "version": 1, "state": "ready", "markdown": "# Cached\n" }).to_string(),
        );
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        let meta_before = fs::read_to_string(&mpath).unwrap();
        let token_hits_before = fake.hits("/oauth/token");

        // 1. Expired access token: skips cleanly with zero /oauth/token and zero /cli/v1/design/file hits.
        let lock = store.lock().unwrap();
        let mut secret = store.secret(&state).unwrap();
        let orig_exp = secret.access_expires_at;
        secret.access_expires_at = 0;
        store.save(&lock, &state, &secret).unwrap();
        drop(lock);

        let file_hits_before = fake.hits("/cli/v1/design/file");
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        assert_eq!(fake.hits("/oauth/token"), token_hits_before, "worker must never renew tokens");
        assert_eq!(fake.hits("/cli/v1/design/file"), file_hits_before, "expired token must skip GET");
        assert_eq!(fs::read_to_string(&mpath).unwrap(), meta_before, "metadata must stay untouched");

        // 2. Live access token receiving 401: skips without calling /oauth/token and keeps metadata untouched.
        let lock = store.lock().unwrap();
        secret.access_expires_at = orig_exp;
        store.save(&lock, &state, &secret).unwrap();
        drop(lock);
        fake.route("GET", "/cli/v1/design/file", 401, vec![], b"");
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        assert_eq!(fake.hits("/oauth/token"), token_hits_before, "401 must not trigger token renewal");
        assert_eq!(fs::read_to_string(&mpath).unwrap(), meta_before, "401 must leave metadata untouched");
    }

    #[test]
    fn oversized_markdown_and_invalid_repo_keys_are_refused() {
        let (fake, env) = signed_in_env("design-file-limits", true);
        let mut io = io_with(env);

        assert!(!refresh_wanted(&io, "../evil"));
        assert!(boot_cached_path(&io, "../evil").is_none());
        assert_eq!(run_refresh(&["--key".into(), "../evil".into()], &mut io), 0);
        assert_eq!(fake.hits("/cli/v1/design/file"), 0);

        // > 512 KiB markdown refused both by streaming cap and decoded bound.
        let huge = "x".repeat(DESIGN_FILE_MAX + 1);
        fake.route(
            "GET",
            "/cli/v1/design/file",
            200,
            vec![],
            json!({ "version": 1, "state": "ready", "markdown": huge }).to_string(),
        );
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        assert!(boot_cached_path(&io, KEY_A).is_none());
    }

    #[test]
    fn new_sign_in_clears_previous_sign_ins_cache() {
        let (fake, env) = signed_in_env("design-file-relogin", true);
        fake.route(
            "GET",
            "/cli/v1/design/file",
            200,
            vec![("etag", "\"e1\"".into())],
            json!({ "version": 1, "state": "ready", "markdown": "# First user\n" }).to_string(),
        );
        let mut io = io_with(env.clone());
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        let cached = boot_cached_path(&io, KEY_A).unwrap();
        assert!(cached.exists());

        crate::login(&env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();
        assert!(boot_cached_path(&io, KEY_A).is_none());
        assert!(!cached.exists());
    }

    #[test]
    fn offline_and_ci_gates_block_background_refresh() {
        let (_fake, mut env) = signed_in_env("design-file-gates", true);
        env.insert("CI".into(), "1".into());
        let io_ci = io_with(env.clone());
        assert!(!refresh_wanted(&io_ci, KEY_A));

        env.remove("CI");
        env.insert("IMPECCABLE_OFFLINE".into(), "1".into());
        let mut io_off = io_with(env);
        assert!(!refresh_wanted(&io_off, KEY_A));
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io_off), 0);
    }

    #[test]
    fn active_entry_is_not_pruned_before_304_and_429_backoff_holds_without_body() {
        let (fake, env) = signed_in_env("design-file-prune-304", true);
        let mut io = io_with(env.clone());
        let account = Account::from_env(&env).unwrap();
        let login = Store::new(&account).state().unwrap().login;

        // Seed KEY_A (ready) and KEY_B (expired > 24h).
        fake.route(
            "GET",
            "/cli/v1/design/file",
            200,
            vec![("etag", "\"e-a\"".into())],
            json!({ "version": 1, "state": "ready", "markdown": "# Keep Me\n" }).to_string(),
        );
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);

        let mpath_a = meta_path(&account, login, KEY_A);
        let mpath_b = meta_path(&account, login, KEY_B);
        let mut meta_a = read_meta(&mpath_a).unwrap();
        meta_a["validatedAt"] = (now() - CACHE_TTL_SECS - 60).into();
        meta_a["checkedAt"] = (now() - CACHE_TTL_SECS - 60).into();
        write_meta(&account, &mpath_a, &meta_a);
        let mut meta_b = meta_a.clone();
        meta_b["repoKey"] = KEY_B.into();
        write_meta(&account, &mpath_b, &meta_b);

        // 304 on expired KEY_A must keep its body and refresh validatedAt, while pruning KEY_B.
        fake.route("GET", "/cli/v1/design/file", 304, vec![("etag", "\"e-a\"".into())], b"");
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        assert_eq!(
            fs::read_to_string(boot_cached_path(&io, KEY_A).unwrap()).unwrap(),
            "# Keep Me\n"
        );
        assert!(!mpath_b.exists(), "expired inactive entry must be pruned");

        // Even if markdown file is absent, an explicit retryAfter backoff still stops retries.
        let md_a = markdown_path(&account, login, KEY_A);
        let _ = fs::remove_file(&md_a);
        let mut meta_backoff = read_meta(&mpath_a).unwrap();
        meta_backoff["checkedAt"] = now().into();
        meta_backoff["retryAfter"] = REFRESH_AFTER_SECS.into();
        write_meta(&account, &mpath_a, &meta_backoff);
        assert!(!refresh_wanted(&io, KEY_A));
    }
}
