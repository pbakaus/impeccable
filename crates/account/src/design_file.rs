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
use crate::session::{self, now, Session, SessionError};
use crate::store::{self, State, Store};
use impeccable_common::Io;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Largest account-served `DESIGN.md` body accepted from the service (512 KiB).
pub const DESIGN_FILE_MAX: usize = 512 * 1024;
/// Streaming cap on the JSON response envelope (512 KiB markdown + JSON escaping/metadata headroom).
const DESIGN_JSON_MAX: u64 = (DESIGN_FILE_MAX + 64 * 1024) as u64;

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

fn read_claim_ts(path: &Path) -> Option<u64> {
    let bytes = store::read_private(path).ok()??;
    std::str::from_utf8(&bytes).ok()?.trim().parse::<u64>().ok()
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
    if read_claim_ts(&claim_path(&account, state.login, &key))
        .is_some_and(|at| at <= now && now - at < CLAIM_COOLDOWN_SECS)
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
    // If metadata says ready but the markdown file was deleted, fetch again.
    meta["state"] == "ready" && !markdown_path(&account, state.login, &key).is_file()
}

/// Atomically claim a background refresh slot for `(login, repo_key)` so
/// concurrent `context` invocations never pile up detached workers.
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
    // Keep context boot snappy: if another process holds the account lock,
    // skip spawning this turn rather than blocking boot.
    let Ok(_lock) = store.lock_for(Duration::from_millis(200)) else {
        return false;
    };
    let Some(state) = store.state().filter(|s| s.signed_in && has_scope(s)) else {
        return false;
    };
    let cpath = claim_path(&account, state.login, &key);
    let ts = now();
    if read_claim_ts(&cpath).is_some_and(|at| at <= ts && ts - at < CLAIM_COOLDOWN_SECS) {
        return false;
    }
    if store::private_dir(&account.dir()).is_err() {
        return false;
    }
    store::write_private(&cpath, ts.to_string().as_bytes()).is_ok()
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
/// (caller holds the account lock).
fn prune_expired(account: &Account, current_login: u64, ts: u64) {
    let Ok(entries) = fs::read_dir(account.dir()) else {
        return;
    };
    let current_prefix = format!("design-file-{current_login}-");
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        if s.starts_with(".design-file-") {
            let _ = fs::remove_file(entry.path());
            continue;
        }
        if !s.starts_with("design-file-") {
            continue;
        }
        if !s.starts_with(&current_prefix) {
            let _ = fs::remove_file(entry.path());
            continue;
        }
        if s.ends_with(".claim") {
            let expired = read_claim_ts(&entry.path())
                .is_none_or(|at| at > ts || ts - at >= CLAIM_COOLDOWN_SECS);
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

/// Authenticated bounded GET that verifies login and `design:read` scope
/// AFTER any token renewal and BEFORE sending the request (and again on 401
/// retry), with DNS + HTTP bounded by `WORKER_DEADLINE`.
fn fetch_design_file(
    account: &Account,
    session: &mut Session,
    expected_login: u64,
    key: &str,
    etag: Option<&str>,
) -> Result<Option<(u16, Option<String>, Value)>, SessionError> {
    let token = session.access_token()?;
    if !session.state.signed_in
        || session.state.login != expected_login
        || !has_scope(&session.state)
    {
        return Ok(None);
    }
    let do_get = |token: String| {
        let acct = account.clone();
        let url = format!("{}/cli/v1/design/file", acct.issuer);
        let key_owned = key.to_string();
        let etag_owned = etag.map(str::to_string);
        session::read_within(WORKER_DEADLINE, move || {
            let client = Client::with_deadline(&acct, WORKER_DEADLINE);
            client.get_conditional_bounded(
                &url,
                &token,
                etag_owned.as_deref(),
                &[("Impeccable-Project", &key_owned)],
                DESIGN_JSON_MAX,
            )
        })
        .unwrap_or_else(|| Err(ApiError::Network("request timed out".into())))
    };
    match do_get(token) {
        Ok(ans) => Ok(Some(ans)),
        Err(ApiError::Status { status: 401, .. }) => {
            session.refresh()?;
            if !session.state.signed_in
                || session.state.login != expected_login
                || !has_scope(&session.state)
            {
                return Ok(None);
            }
            let renewed = session.access_token()?;
            if !session.state.signed_in
                || session.state.login != expected_login
                || !has_scope(&session.state)
            {
                return Ok(None);
            }
            do_get(renewed).map(Some).map_err(SessionError::Api)
        }
        Err(e) => Err(SessionError::Api(e)),
    }
}

/// Hidden detached worker `context` starts: `design-file-refresh --key <key>`.
/// Non-interactive, bounded, silent, exit 0 on normal and network failure paths.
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
    let store = Store::new(&account);
    let Some(state) = store.state().filter(|s| s.signed_in && has_scope(s)) else {
        return 0;
    };
    let Some(mut session) = Session::load_for_upload_waiting(&account, Duration::from_secs(4))
    else {
        return 0;
    };
    if session.state.login != state.login || !has_scope(&session.state) {
        return 0;
    }
    let login = session.state.login;
    let started_at = now();
    let mpath = meta_path(&account, login, &key);
    let mdpath = markdown_path(&account, login, &key);
    let cpath = claim_path(&account, login, &key);
    // Stamp the claim even when `design-file-refresh` is invoked directly.
    if store::private_dir(&account.dir()).is_ok() {
        let _ = store::write_private(&cpath, started_at.to_string().as_bytes());
    }
    let existing = read_meta(&mpath).filter(|v| {
        v["version"] == 1
            && v["issuer"] == account.issuer
            && v["login"].as_u64() == Some(login)
            && v["repoKey"].as_str() == Some(key.as_str())
    });
    // Only send If-None-Match when we still have a usable body for a `ready` entry.
    let etag = existing
        .as_ref()
        .filter(|v| v["state"] != "ready" || valid_markdown_file(&mdpath))
        .and_then(|v| v["etag"].as_str())
        .filter(|e| !e.is_empty())
        .map(str::to_string);

    let answer = fetch_design_file(&account, &mut session, login, &key, etag.as_deref());

    // Order cache writes and deletions with logout / sign-in replacement.
    let Ok(_lock) = store.lock_for(Duration::from_secs(3)) else {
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
    prune_expired(&account, login, ts);

    // Reject out-of-order writes if a newer worker already wrote a fresher reply.
    if read_meta(&mpath)
        .and_then(|v| v["checkedAt"].as_u64().or_else(|| v["fetchedAt"].as_u64()))
        .is_some_and(|at| at > started_at)
    {
        return 0;
    }

    match answer {
        Ok(None) => {
            // Renewal dropped `design:read` or changed login before the GET.
            remove_file_quiet(&mdpath);
            remove_file_quiet(&mpath);
            remove_file_quiet(&cpath);
        }
        Ok(Some((304, new_etag, _))) => {
            if let Some(mut meta) = existing {
                if meta["state"] == "ready" && !valid_markdown_file(&mdpath) {
                    return 0;
                }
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
        Ok(Some((200, new_etag, body))) => {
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
        Err(SessionError::Api(ApiError::Status { status: 422, .. })) => {
            remove_file_quiet(&mdpath);
            let meta = json!({
                "version": 1,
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
        Err(SessionError::Api(ApiError::Status { status: 403, ref code })) => {
            remove_file_quiet(&mdpath);
            let state_label = if code.as_deref() == Some("not_entitled") {
                "not_entitled"
            } else {
                "forbidden"
            };
            let meta = json!({
                "version": 1,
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
        Err(SessionError::Api(ApiError::Status { status: 404, .. })) => {
            remove_file_quiet(&mdpath);
            let meta = json!({
                "version": 1,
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
        Err(SessionError::Api(ApiError::Status { status: 429, .. })) => {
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
            meta["checkedAt"] = ts.into();
            meta["retryAfter"] = REFRESH_AFTER_SECS.into();
            write_meta(&account, &mpath, &meta);
            remove_file_quiet(&cpath);
        }
        Ok(Some(_)) | Err(_) => {
            // Keep the claim file in place for CLAIM_COOLDOWN_SECS as failure cooldown.
        }
    }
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
    fn renewal_dropping_design_read_scope_skips_fetch_and_clears_cache() {
        let fake = Fake::start();
        {
            let mut k = fake.knobs.lock().unwrap();
            k.design_read = true;
            k.access_ttl = 1; // expire immediately so next refresh renews token
        }
        let env = fake.env("design-file-scope-drop");
        crate::login(&env, &mut |u| browser(u), Duration::from_secs(10)).unwrap();

        // Force access token expiry and tell the fake server to drop `design:read` on renewal.
        let account = Account::from_env(&env).unwrap();
        let store = Store::new(&account);
        let lock = store.lock().unwrap();
        let state = store.state().unwrap();
        let mut secret = store.secret(&state).unwrap();
        secret.access_expires_at = 0;
        store.save(&lock, &state, &secret).unwrap();
        drop(lock);
        fake.knobs.lock().unwrap().refresh_drops = vec!["design:read"];

        let mut io = io_with(env);
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        assert_eq!(
            fake.hits("/cli/v1/design/file"),
            0,
            "must not fetch /cli/v1/design/file after renewal drops design:read"
        );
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
}
