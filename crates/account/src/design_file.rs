//! Account-served `DESIGN.md` reader (`GET /cli/v1/design/file`).
//!
//! Used by `context` and `design-lookup` only when a repository has no local
//! `DESIGN.md`. Signed-out and scope-less runs make no network calls and never
//! prompt. Cached copies live per `issuer + login + repoKey` under the private
//! account folder, revalidate with `ETag` / `If-None-Match`, and are cleared
//! on logout or sign-in replacement.
use crate::config::Account;
use crate::http::ApiError;
use crate::oauth;
use crate::session::{now, Session, SessionError};
use crate::store::{self, State, Store};
use impeccable_common::Io;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Largest account-served `DESIGN.md` body accepted from the service (512 KiB).
pub const DESIGN_FILE_MAX: usize = 512 * 1024;

/// How old a cached reply may be before `context` schedules a background check.
const REFRESH_AFTER_SECS: u64 = 60;
/// Shorter recheck when the service indicated it is refreshing the brief.
const REFRESHING_AFTER_SECS: u64 = 15;
/// Longer backoff for states that will not change on the next command
/// (`design_file_too_large`, `not_entitled`, `plan`).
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

fn meta_path(account: &Account, key_lower: &str) -> PathBuf {
    account.dir().join(format!("design-file-{key_lower}.json"))
}

fn markdown_path(account: &Account, key_lower: &str) -> PathBuf {
    account.dir().join(format!("design-file-{key_lower}.md"))
}

fn read_meta(path: &Path) -> Option<Value> {
    let bytes = store::read_private(path).ok()??;
    serde_json::from_slice(&bytes).ok()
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

/// Repository key for the account-served `DESIGN.md` cache, derived from the
/// already-read [`crate::repo::Origin`] without spawning git or touching the
/// network. Returns `None` outside a repository or when no account dir exists.
pub fn boot_key(io: &Io, origin: &crate::repo::Origin) -> Option<String> {
    let account = Account::from_env(&io.env).ok()?;
    if !account.dir().is_dir() {
        return None;
    }
    origin.boot_repo_key(&io.cwd.to_string_lossy(), &io.env)?
}

/// Path to a cached, usable account-served `DESIGN.md` for `repo_key`, or
/// `None`. Strictly file-only: never touches the network, git, or keychain.
pub fn boot_cached_path(io: &Io, repo_key: &str) -> Option<PathBuf> {
    let key = normalize_key(repo_key)?;
    let account = Account::from_env(&io.env).ok()?;
    let state = Store::new(&account)
        .state()
        .filter(|s| s.signed_in && has_scope(s))?;
    let meta = read_meta(&meta_path(&account, &key))?;
    let now = now();
    let fetched_at = meta["fetchedAt"].as_u64()?;
    if meta["version"] != 1
        || meta["issuer"] != account.issuer
        || meta["login"].as_u64() != Some(state.login)
        || meta["repoKey"].as_str() != Some(key.as_str())
        || meta["state"] != "ready"
        || fetched_at > now
        || now - fetched_at >= CACHE_TTL_SECS
    {
        return None;
    }
    let md = markdown_path(&account, &key);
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
    let Some(meta) = read_meta(&meta_path(&account, &key)) else {
        return true;
    };
    let now = now();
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
            Some("too_large" | "not_entitled" | "plan") => BACKOFF_AFTER_SECS,
            _ => REFRESH_AFTER_SECS,
        }
    });
    let fresh = meta["fetchedAt"]
        .as_u64()
        .is_some_and(|at| at <= now && now - at < interval);
    if !fresh {
        return true;
    }
    // If metadata says ready but the markdown file was deleted, fetch again.
    meta["state"] == "ready" && !markdown_path(&account, &key).is_file()
}

/// Remove every cached account-served `DESIGN.md` entry under this account
/// folder. Called on logout and when a new sign-in replaces the previous one.
pub fn clear(account: &Account) {
    let Ok(entries) = fs::read_dir(account.dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        if s.starts_with("design-file-") && (s.ends_with(".json") || s.ends_with(".md")) {
            let _ = fs::remove_file(entry.path());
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

/// Hidden detached worker `context` starts: `design-file-refresh --key <key>`.
/// Non-interactive, silent, exit 0 on normal and network failure paths.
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
    let mpath = meta_path(&account, &key);
    let mdpath = markdown_path(&account, &key);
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

    let url = format!("{}/cli/v1/design/file", account.issuer);
    let answer = session.call(|c, token| {
        c.get_conditional(&url, token, etag.as_deref(), &[("Impeccable-Project", &key)])
    });

    // Order cache writes and deletions with logout / sign-in replacement.
    let Ok(_lock) = store.lock_for(Duration::from_secs(3)) else {
        return 0;
    };
    match store.state() {
        Some(current) if current.signed_in && current.login == login => {
            if !has_scope(&current) {
                remove_file_quiet(&mdpath);
                remove_file_quiet(&mpath);
                return 0;
            }
        }
        _ => return 0,
    }

    let ts = now();
    match answer {
        Ok((304, new_etag, _)) => {
            if let Some(mut meta) = existing {
                if meta["state"] == "ready" && !valid_markdown_file(&mdpath) {
                    return 0;
                }
                meta["fetchedAt"] = ts.into();
                if let Some(e) = new_etag.filter(|e| !e.is_empty()) {
                    meta["etag"] = e.into();
                }
                if let Some(obj) = meta.as_object_mut() {
                    obj.remove("retryAfter");
                }
                write_meta(&account, &mpath, &meta);
            }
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
                        "issuer": account.issuer,
                        "login": login,
                        "repoKey": key,
                        "state": "ready",
                        "etag": new_etag.unwrap_or_default(),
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
        }
        Err(SessionError::Api(ApiError::Status { status: 422, code }))
            if code.as_deref() == Some("design_file_too_large") =>
        {
            remove_file_quiet(&mdpath);
            let meta = json!({
                "version": 1,
                "issuer": account.issuer,
                "login": login,
                "repoKey": key,
                "state": "too_large",
                "etag": "",
                "fetchedAt": ts,
                "retryAfter": BACKOFF_AFTER_SECS,
            });
            write_meta(&account, &mpath, &meta);
        }
        Err(SessionError::Api(ref e)) if e.not_entitled() => {
            remove_file_quiet(&mdpath);
            let meta = json!({
                "version": 1,
                "issuer": account.issuer,
                "login": login,
                "repoKey": key,
                "state": "not_entitled",
                "etag": "",
                "fetchedAt": ts,
                "retryAfter": BACKOFF_AFTER_SECS,
            });
            write_meta(&account, &mpath, &meta);
        }
        Err(SessionError::Api(ApiError::Status { status: 403 | 404, .. })) => {
            remove_file_quiet(&mdpath);
            remove_file_quiet(&mpath);
        }
        Err(SessionError::Api(ApiError::Status { status: 429, .. })) => {
            // Keep any cached markdown intact; just back off retries.
            let mut meta = existing.unwrap_or_else(|| {
                json!({
                    "version": 1,
                    "issuer": account.issuer,
                    "login": login,
                    "repoKey": key,
                    "state": "none",
                    "etag": "",
                })
            });
            meta["fetchedAt"] = ts.into();
            meta["retryAfter"] = REFRESH_AFTER_SECS.into();
            write_meta(&account, &mpath, &meta);
        }
        Err(_) | Ok(_) => {}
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
    fn ready_response_caches_privately_and_revalidates_with_etag() {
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
        assert!(signed_in_for_read(&io));
        assert!(refresh_wanted(&io, KEY_A));
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);

        let cached = boot_cached_path(&io, KEY_A).expect("cached markdown path");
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

        // Age fetchedAt past 60s and return 304 Not Modified.
        let account = Account::from_env(&env).unwrap();
        let mpath = meta_path(&account, KEY_A);
        let mut meta = read_meta(&mpath).unwrap();
        meta["fetchedAt"] = (now() - 120).into();
        write_meta(&account, &mpath, &meta);
        assert!(refresh_wanted(&io, KEY_A));

        fake.route("GET", "/cli/v1/design/file", 304, vec![("etag", "\"etag-v1\"".into())], b"");
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        assert!(!refresh_wanted(&io, KEY_A));
        assert_eq!(
            fs::read_to_string(boot_cached_path(&io, KEY_A).unwrap()).unwrap(),
            "# Acme Design\n\n## Palette\n- Ink: #111\n"
        );
        let reads = &fake.record.lock().unwrap().design_file_reads;
        assert_eq!(reads.len(), 2);
        assert_eq!(reads[1], (Some(KEY_A.into()), Some("\"etag-v1\"".into())));

        // Logout clears cached files.
        crate::logout(&env).unwrap();
        assert!(boot_cached_path(&io, KEY_A).is_none());
        assert!(!mpath.exists());
        assert!(!cached.exists());
    }

    #[test]
    fn negative_and_error_states_clear_stale_markdown_and_backoff() {
        let (fake, env) = signed_in_env("design-file-negative", true);
        let mut io = io_with(env.clone());
        let account = Account::from_env(&env).unwrap();

        // Seed a ready file first.
        fake.route(
            "GET",
            "/cli/v1/design/file",
            200,
            vec![("etag", "\"e1\"".into())],
            json!({ "version": 1, "state": "ready", "markdown": "# Initial\n" }).to_string(),
        );
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        let md = boot_cached_path(&io, KEY_A).unwrap();
        assert!(md.exists());

        // 429 keeps existing markdown and backs off.
        fake.route(
            "GET",
            "/cli/v1/design/file",
            429,
            vec![],
            json!({ "error": "too_many_requests" }).to_string(),
        );
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        assert!(boot_cached_path(&io, KEY_A).is_some());
        assert!(!refresh_wanted(&io, KEY_A));

        // 200 none removes stale markdown.
        fake.route(
            "GET",
            "/cli/v1/design/file",
            200,
            vec![("etag", "\"e2\"".into())],
            json!({ "version": 1, "state": "none", "repo": "acme/web" }).to_string(),
        );
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        assert!(boot_cached_path(&io, KEY_A).is_none());
        assert!(!md.exists());
        assert!(!refresh_wanted(&io, KEY_A));

        // 422 design_file_too_large backs off for 6 hours.
        fake.route(
            "GET",
            "/cli/v1/design/file",
            422,
            vec![],
            json!({ "error": "design_file_too_large" }).to_string(),
        );
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        let meta = read_meta(&meta_path(&account, KEY_A)).unwrap();
        assert_eq!(meta["state"], "too_large");
        assert_eq!(meta["retryAfter"], BACKOFF_AFTER_SECS);
        assert!(!refresh_wanted(&io, KEY_A));

        // 403 not_entitled backs off for 6 hours.
        fake.route(
            "GET",
            "/cli/v1/design/file",
            403,
            vec![],
            json!({ "error": "not_entitled" }).to_string(),
        );
        assert_eq!(run_refresh(&["--key".into(), KEY_A.into()], &mut io), 0);
        let meta = read_meta(&meta_path(&account, KEY_A)).unwrap();
        assert_eq!(meta["state"], "not_entitled");
        assert!(!refresh_wanted(&io, KEY_A));
    }

    #[test]
    fn oversized_markdown_and_invalid_repo_keys_are_refused() {
        let (fake, env) = signed_in_env("design-file-limits", true);
        let mut io = io_with(env);

        // Path traversal / malformed repo keys rejected cleanly.
        assert!(!refresh_wanted(&io, "../evil"));
        assert!(boot_cached_path(&io, "../evil").is_none());
        assert_eq!(run_refresh(&["--key".into(), "../evil".into()], &mut io), 0);
        assert_eq!(fake.hits("/cli/v1/design/file"), 0);

        // > 512 KiB markdown refused.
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

        // Sign in again: previous cache files are wiped immediately.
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
