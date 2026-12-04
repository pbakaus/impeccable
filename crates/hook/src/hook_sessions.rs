//! Which project roots a session's per-edit pass wrote a hook cache in, so
//! the Stop pass can find them from a session cwd above the projects (#1101).
//!
//! The per-edit pass keys its cache to the edited file's nearest project root.
//! A Stop event names no file, and walking up from the session cwd misses a
//! project below it: a session started in `~/code` that edits `~/code/app`.
//! So the first time a session writes a root's cache, the per-edit pass also
//! records that root here:
//!
//! `~/.impeccable/hook-sessions/<sha256(session id)>/<sha256(root)>`
//!
//! The file holds the root path. One file per (session, root) means writers
//! never read-modify-write a shared list, so parallel first edits each land
//! once (`create_new`, and losing that race is success). The Stop pass lists
//! the session's dir and keeps an entry only when its content hashes back to
//! its name, which drops partial writes and anything that is not ours. The
//! dir also holds the Stop marker (`stop_marker`), which dates the session's
//! last Stop pass (#1670).
//!
//! The directories get the same checks as the claim dirs (`hook_claim`): a
//! real directory, not a symlink, owned by the current user with no group or
//! other write bit on Unix, created 0700 one level at a time. Every failure
//! fails open: nothing is recorded, and Stop falls back to the walk up.
//!
//! Cost per edit: two hashes and one `lstat` once the root is recorded. The
//! first edit of a root in a session adds a few `lstat`s, a `create_dir` and
//! a `create_new`. A new session's first record sweeps session dirs untouched
//! for [`EXPIRE_SECONDS`]: it reads the root once, looks at no more than
//! [`SWEEP_SCAN_LIMIT`] entries and removes no more than
//! [`SWEEP_REMOVE_LIMIT`] dirs. It removes only `<64 hex>` dirs, and in them
//! only `<64 hex>` regular files, then the dir if that left it empty.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::hook_claim::{private_file_mode, ensure_safe_dir, is_claim_name, is_safe_dir, safe_user_dir, sha256_hex, user_dir};
use crate::hook_lib::Runtime;

const OVERRIDE_ENV: &str = "IMPECCABLE_HOOK_SESSION_DIR";
const DIR_NAME: &str = "hook-sessions";

/// A session dir no edit has added a root to for this long is removed. A
/// live session can run for days, so this is generous; a session past it
/// that edits a new root records again, and Stop's walk up still runs.
pub const EXPIRE_SECONDS: u64 = 30 * 24 * 60 * 60;
/// Entries one sweep looks at, and session dirs one sweep removes.
pub const SWEEP_SCAN_LIMIT: usize = 256;
pub const SWEEP_REMOVE_LIMIT: usize = 16;
/// Roots one Stop pass reads from the index.
pub const MAX_ROOTS: usize = 16;
/// A recorded path longer than this is not ours.
const MAX_ENTRY_BYTES: u64 = 4096;
/// Max bytes for a single project root's per-session state JSON.
pub const MAX_STATE_BYTES: u64 = 256 * 1024;
pub const MAX_REPORTED_FINDINGS: usize = 2048;
pub const MAX_EDITED_FILES_PER_ROOT: usize = 256;

static NEXT_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Per-(session, project root) hook state stored in its own file under
/// `~/.impeccable/hook-sessions/<sha256(session)>/<sha256("root-state:" + root)>`.
/// Splitting by project root keeps each file within [`MAX_STATE_BYTES`], lets
/// `impeccable hooks reset` clear one project without touching unrelated
/// projects, and isolates concurrent writes across projects.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RootState {
    pub reported: Vec<String>,
    pub edited_files: Vec<String>,
}

impl RootState {
    pub fn is_empty(&self) -> bool {
        self.reported.is_empty() && self.edited_files.is_empty()
    }

    pub fn record_reported(&mut self, key: &str) -> bool {
        if key.is_empty() || self.reported.iter().any(|k| k == key) {
            return false;
        }
        if self.reported.len() >= MAX_REPORTED_FINDINGS {
            self.reported.remove(0);
        }
        self.reported.push(key.to_string());
        true
    }

    pub fn record_edited_file(&mut self, file: &str) -> bool {
        if file.is_empty() || self.edited_files.iter().any(|f| f == file) {
            return false;
        }
        if self.edited_files.len() >= MAX_EDITED_FILES_PER_ROOT {
            self.edited_files.remove(0);
        }
        self.edited_files.push(file.to_string());
        true
    }

    pub fn merge_from(&mut self, other: &RootState) {
        for k in &other.reported {
            self.record_reported(k);
        }
        for f in &other.edited_files {
            self.record_edited_file(f);
        }
    }

    fn from_json(text: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(text).ok()?;
        let obj = v.as_object()?;
        if obj.get("version").and_then(Value::as_u64) != Some(1) {
            return None;
        }
        let mut out = RootState::default();
        if let Some(arr) = obj.get("reported").and_then(Value::as_array) {
            for item in arr.iter().filter_map(Value::as_str) {
                out.record_reported(item);
            }
        }
        if let Some(arr) = obj.get("editedFiles").and_then(Value::as_array) {
            for file in arr.iter().filter_map(Value::as_str) {
                out.record_edited_file(file);
            }
        }
        Some(out)
    }

    fn to_json(&self) -> String {
        json!({
            "version": 1,
            "reported": self.reported,
            "editedFiles": self.edited_files,
        })
        .to_string()
    }

    /// Serializes this root's state while guaranteeing the output fits within
    /// [`MAX_STATE_BYTES`] so [`load_session_state`] can always read it back.
    fn to_json_bounded(&mut self) -> String {
        let mut body = self.to_json();
        while body.len() as u64 > MAX_STATE_BYTES {
            if !self.reported.is_empty() {
                let drop_n = (self.reported.len() / 8).max(1);
                self.reported.drain(..drop_n);
            } else if !self.edited_files.is_empty() {
                let drop_n = (self.edited_files.len() / 8).max(1);
                self.edited_files.drain(..drop_n);
            } else {
                break;
            }
            body = self.to_json();
        }
        body
    }
}

/// Session-wide once-per-session notice flags stored in their own tiny file
/// (`sha256("session-flags")`), shared across all project roots in the session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct SessionFlags {
    design_note_shown: bool,
    footer_shown: bool,
}

impl SessionFlags {
    fn from_json(text: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(text).ok()?;
        let obj = v.as_object()?;
        if obj.get("version").and_then(Value::as_u64) != Some(1) {
            return None;
        }
        Some(SessionFlags {
            design_note_shown: obj.get("designNoteShown").and_then(Value::as_bool).unwrap_or(false),
            footer_shown: obj.get("footerShown").and_then(Value::as_bool).unwrap_or(false),
        })
    }

    fn to_json(&self) -> String {
        json!({
            "version": 1,
            "designNoteShown": self.design_note_shown,
            "footerShown": self.footer_shown,
        })
        .to_string()
    }
}

/// Per-session hook state indexed by project root, stored outside the shared
/// project `hook.cache.json` so concurrent sessions in a shared checkout cannot
/// evict or clobber this session's reported findings, edited files, or
/// once-per-session notices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionState {
    pub roots: BTreeMap<String, RootState>,
    pub design_note_shown: bool,
    pub footer_shown: bool,
}

impl SessionState {
    pub fn is_empty(&self) -> bool {
        !self.design_note_shown
            && !self.footer_shown
            && self.roots.values().all(RootState::is_empty)
    }

    pub fn reported_for(&self, root: &str) -> &[String] {
        self.roots
            .get(root)
            .map(|r| r.reported.as_slice())
            .unwrap_or(&[])
    }

    pub fn edited_files_for(&self, root: &str) -> &[String] {
        self.roots
            .get(root)
            .map(|r| r.edited_files.as_slice())
            .unwrap_or(&[])
    }

    pub fn record_reported(&mut self, root: &str, key: &str) -> bool {
        if root.is_empty() || key.is_empty() {
            return false;
        }
        self.roots
            .entry(root.to_string())
            .or_default()
            .record_reported(key)
    }

    pub fn record_edited_file(&mut self, root: &str, file: &str) -> bool {
        if root.is_empty() || file.is_empty() {
            return false;
        }
        self.roots
            .entry(root.to_string())
            .or_default()
            .record_edited_file(file)
    }
}

fn session_flags_file(session_dir: &Path) -> PathBuf {
    session_dir.join(sha256_hex("session-flags"))
}

fn session_flags_lock_file(session_dir: &Path) -> PathBuf {
    session_dir.join(sha256_hex("session-flags-lock"))
}

fn root_state_file(session_dir: &Path, root: &str) -> PathBuf {
    session_dir.join(sha256_hex(&format!("root-state:{root}")))
}

fn root_lock_file(session_dir: &Path, root: &str) -> PathBuf {
    session_dir.join(sha256_hex(&format!("root-state-lock:{root}")))
}

fn read_limited(path: &Path, limit: u64) -> Option<String> {
    let f = std::fs::File::open(path).ok()?;
    let mut buf = String::new();
    f.take(limit + 1).read_to_string(&mut buf).ok()?;
    (!buf.is_empty() && buf.len() as u64 <= limit).then_some(buf)
}

fn read_session_flags(path: &Path) -> SessionFlags {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => read_limited(path, 4096)
            .and_then(|s| SessionFlags::from_json(&s))
            .unwrap_or_default(),
        _ => SessionFlags::default(),
    }
}

fn read_root_state(path: &Path) -> RootState {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => read_limited(path, MAX_STATE_BYTES)
            .and_then(|s| RootState::from_json(&s))
            .unwrap_or_default(),
        _ => RootState::default(),
    }
}

fn open_lock_file(path: &Path) -> Option<std::fs::File> {
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true).write(true).create(true);
    private_file_mode(&mut opts);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut opts, libc::O_NOFOLLOW);
    let file = opts.open(path).ok()?;
    if file.lock().is_err() {
        return None;
    }
    Some(file)
}

fn atomic_write_json(session_dir: &Path, target: &Path, temp_tag: &str, body: &str) -> bool {
    let seq = NEXT_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp = session_dir.join(sha256_hex(&format!(
        "{temp_tag}.tmp.{}.{seq}",
        std::process::id()
    )));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    private_file_mode(&mut opts);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut opts, libc::O_NOFOLLOW);
    let Ok(mut file) = opts.open(&temp) else { return false };
    if file.write_all(body.as_bytes()).is_err() {
        drop(file);
        let _ = std::fs::remove_file(&temp);
        return false;
    }
    drop(file);
    if std::fs::rename(&temp, target).is_err() {
        let _ = std::fs::remove_file(&temp);
        return false;
    }
    true
}

/// Once-per-session notice flags atomically claimed under the shared session
/// flags lock so parallel edits in the same session never emit the same notice
/// twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionFlag {
    DesignNoteShown,
    FooterShown,
}

/// Atomically checks and claims `flag` under the session-flags OS lock.
/// Returns `true` if THIS invocation won the right to emit the notice (or for
/// unnamed sessions / fail-open I/O), and `false` if another invocation in the
/// same session already claimed it.
pub fn claim_session_flag(rt: &Runtime, session: &str, flag: SessionFlag) -> bool {
    if session.is_empty() || session == "unknown" {
        return true;
    }
    let Some(base) = index_dir(rt) else { return true };
    let session_name = sha256_hex(session);
    let Some(base) = safe_user_dir(base) else { return true };
    let session_dir = base.join(&session_name);
    let Some(created) = ensure_safe_dir(&session_dir) else { return true };
    if created {
        sweep_expired(&base, &session_name);
    }
    let lock_path = session_flags_lock_file(&session_dir);
    let Some(_lock_guard) = open_lock_file(&lock_path) else { return true };
    let target = session_flags_file(&session_dir);
    let can_write = match std::fs::symlink_metadata(&target) {
        Ok(meta) => meta.is_file(),
        Err(_) => true,
    };
    if !can_write {
        return true;
    }
    let mut flags = read_session_flags(&target);
    let slot = match flag {
        SessionFlag::DesignNoteShown => &mut flags.design_note_shown,
        SessionFlag::FooterShown => &mut flags.footer_shown,
    };
    if *slot {
        return false;
    }
    *slot = true;
    if atomic_write_json(&session_dir, &target, "session-flags", &flags.to_json()) {
        if let Ok(dir) = std::fs::File::open(&session_dir) {
            let _ = dir.set_modified(SystemTime::now());
        }
    }
    true
}

/// Loads per-session state for `roots` in a named session (`session` non-empty
/// and not `"unknown"`). Returns default state on missing files or any I/O error.
pub fn load_session_state<S: AsRef<str>>(rt: &Runtime, session: &str, roots: &[S]) -> SessionState {
    if session.is_empty() || session == "unknown" {
        return SessionState::default();
    }
    let Some(base) = index_dir(rt) else {
        return SessionState::default();
    };
    let session_name = sha256_hex(session);
    let session_dir = base.join(&session_name);
    for d in [&base, &session_dir] {
        match std::fs::symlink_metadata(d) {
            Ok(meta) if is_safe_dir(&meta) => {}
            _ => return SessionState::default(),
        }
    }
    let flags = read_session_flags(&session_flags_file(&session_dir));
    let mut out = SessionState {
        roots: BTreeMap::new(),
        design_note_shown: flags.design_note_shown,
        footer_shown: flags.footer_shown,
    };
    for root in roots {
        let root = root.as_ref();
        if root.is_empty() {
            continue;
        }
        let path = root_state_file(&session_dir, root);
        let state = read_root_state(&path);
        if !state.is_empty() {
            out.roots.insert(root.to_string(), state);
        }
    }
    out
}

/// Monotonically merges `delta` into each touched project root's per-session
/// state file (and the shared session notice flags file) under an exclusive
/// lock and publishes atomically. A no-op for unnamed sessions, empty deltas,
/// or on any I/O failure.
pub fn save_session_state(rt: &Runtime, session: &str, delta: &SessionState) {
    if session.is_empty() || session == "unknown" || delta.is_empty() {
        return;
    }
    let Some(base) = index_dir(rt) else { return };
    let session_name = sha256_hex(session);
    let Some(base) = safe_user_dir(base) else { return };
    let session_dir = base.join(&session_name);
    let Some(created) = ensure_safe_dir(&session_dir) else { return };
    if created {
        sweep_expired(&base, &session_name);
    }
    let mut wrote_any = false;
    if delta.design_note_shown || delta.footer_shown {
        let lock_path = session_flags_lock_file(&session_dir);
        if let Some(_lock_guard) = open_lock_file(&lock_path) {
            let target = session_flags_file(&session_dir);
            let can_write = match std::fs::symlink_metadata(&target) {
                Ok(meta) => meta.is_file(),
                Err(_) => true,
            };
            if can_write {
                let mut flags = read_session_flags(&target);
                flags.design_note_shown |= delta.design_note_shown;
                flags.footer_shown |= delta.footer_shown;
                if atomic_write_json(&session_dir, &target, "session-flags", &flags.to_json()) {
                    wrote_any = true;
                }
            }
        }
    }
    for (root, root_delta) in &delta.roots {
        if root.is_empty() || root_delta.is_empty() {
            continue;
        }
        let lock_path = root_lock_file(&session_dir, root);
        let Some(_lock_guard) = open_lock_file(&lock_path) else { continue };
        let target = root_state_file(&session_dir, root);
        let mut merged = match std::fs::symlink_metadata(&target) {
            Ok(meta) if meta.is_file() => read_limited(&target, MAX_STATE_BYTES)
                .and_then(|s| RootState::from_json(&s))
                .unwrap_or_default(),
            Ok(_) => continue,
            Err(_) => RootState::default(),
        };
        merged.merge_from(root_delta);
        let body = merged.to_json_bounded();
        if atomic_write_json(&session_dir, &target, &format!("root-state.{root}"), &body) {
            wrote_any = true;
        }
    }
    if wrote_any {
        if let Ok(dir) = std::fs::File::open(&session_dir) {
            let _ = dir.set_modified(SystemTime::now());
        }
    }
}

/// Removes saved session state and recorded-root entries for `project_root`
/// across all sessions under `~/.impeccable/hook-sessions`, leaving unrelated
/// projects intact. Called by `impeccable hooks reset`.
pub fn clear_project_state(rt: &Runtime, project_root: &str) -> usize {
    if project_root.is_empty() {
        return 0;
    }
    let Some(base) = index_dir(rt) else { return 0 };
    match std::fs::symlink_metadata(&base) {
        Ok(meta) if is_safe_dir(&meta) => {}
        _ => return 0,
    }
    let mut roots = vec![project_root.to_string()];
    if let Ok(canon) = std::fs::canonicalize(project_root) {
        let s = canon.to_string_lossy().into_owned();
        if !s.is_empty() && !roots.contains(&s) {
            roots.push(s);
        }
    }
    let Ok(entries) = std::fs::read_dir(&base) else { return 0 };
    let mut removed = 0usize;
    for entry in entries.flatten().take(SWEEP_SCAN_LIMIT) {
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|n| is_claim_name(n)) else { continue };
        let session_dir = base.join(name);
        let Ok(meta) = std::fs::symlink_metadata(&session_dir) else { continue };
        if !is_safe_dir(&meta) {
            continue;
        }
        for root in &roots {
            let lock_path = root_lock_file(&session_dir, root);
            let state_path = root_state_file(&session_dir, root);
            let root_marker = session_dir.join(sha256_hex(root));
            let has_state = std::fs::symlink_metadata(&state_path).is_ok_and(|m| m.is_file());
            let has_marker = std::fs::symlink_metadata(&root_marker).is_ok_and(|m| m.is_file());
            if !has_state && !has_marker {
                continue;
            }
            // Leave the lock file in place so concurrent writers keep locking
            // the same inode; expired session cleanup sweeps it later.
            let _lock = if has_state { open_lock_file(&lock_path) } else { None };
            if has_state && std::fs::remove_file(&state_path).is_ok() {
                removed += 1;
            }
            if has_marker && std::fs::remove_file(&root_marker).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

fn index_dir(rt: &Runtime) -> Option<PathBuf> {
    user_dir(rt, OVERRIDE_ENV, DIR_NAME)
}

/// Records that `session`'s per-edit pass wrote the hook cache under `root`.
/// A no-op once recorded, and on any failure.
pub fn record_root(rt: &Runtime, session: &str, root: &str) {
    if session.is_empty() || root.is_empty() || !Path::new(root).is_absolute() {
        return;
    }
    let Some(base) = index_dir(rt) else { return };
    let session_name = sha256_hex(session);
    let file = base.join(&session_name).join(sha256_hex(root));
    // Recorded on an earlier edit: the common case, one lstat.
    if std::fs::symlink_metadata(&file).is_ok() {
        return;
    }
    let Some(base) = safe_user_dir(base) else { return };
    let dir = base.join(&session_name);
    let Some(created) = ensure_safe_dir(&dir) else { return };
    if created {
        sweep_expired(&base, &session_name);
    }
    // `create_new` is O_CREAT|O_EXCL: it never follows a symlink at the path,
    // and a parallel first edit that got there first has already recorded it.
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    private_file_mode(&mut opts);
    if let Ok(mut f) = opts.open(&file) {
        if f.write_all(root.as_bytes()).is_err() {
            // Ours, and unreadable as a record: remove it so the next edit retries.
            drop(f);
            let _ = std::fs::remove_file(&file);
        }
    }
}

/// The roots recorded for `session`, sorted, at most [`MAX_ROOTS`]. Empty
/// when there is no index, or it is not a safe directory.
pub fn recorded_roots(rt: &Runtime, session: &str) -> Vec<String> {
    if session.is_empty() {
        return vec![];
    }
    let Some(base) = index_dir(rt) else { return vec![] };
    let dir = base.join(sha256_hex(session));
    for d in [&base, &dir] {
        match std::fs::symlink_metadata(d) {
            Ok(meta) if is_safe_dir(&meta) => {}
            _ => return vec![],
        }
    }
    let Ok(entries) = std::fs::read_dir(&dir) else { return vec![] };
    let mut roots: Vec<String> = Vec::new();
    for entry in entries.flatten().take(SWEEP_SCAN_LIMIT) {
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|n| is_claim_name(n)) else { continue };
        // `DirEntry::file_type` does not follow symlinks.
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let Some(root) = read_entry(&entry.path()) else { continue };
        // A root that is gone (a deleted project, a test's temp dir) never
        // takes one of the [`MAX_ROOTS`] places.
        if sha256_hex(&root) == name && Path::new(&root).is_absolute() && Path::new(&root).is_dir() && !roots.contains(&root) {
            roots.push(root);
        }
    }
    roots.sort();
    roots.truncate(MAX_ROOTS);
    roots
}

fn read_entry(path: &Path) -> Option<String> {
    let f = std::fs::File::open(path).ok()?;
    let mut buf = String::new();
    f.take(MAX_ENTRY_BYTES + 1).read_to_string(&mut buf).ok()?;
    (!buf.is_empty() && buf.len() as u64 <= MAX_ENTRY_BYTES).then_some(buf)
}

/// Removes session dirs whose mtime is older than [`EXPIRE_SECONDS`]. Runs
/// only when this invocation created a session dir, so it is paid once per
/// session. Only safe `<64 hex>` dirs are touched, and in them only
/// `<64 hex>` regular files; a dir holding anything else is left in place.
fn sweep_expired(base: &Path, keep: &str) {
    let Some(cutoff) = SystemTime::now().checked_sub(Duration::from_secs(EXPIRE_SECONDS)) else { return };
    let Ok(entries) = std::fs::read_dir(base) else { return };
    let mut removed = 0usize;
    for entry in entries.flatten().take(SWEEP_SCAN_LIMIT) {
        if removed >= SWEEP_REMOVE_LIMIT {
            break;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|n| is_claim_name(n) && *n != keep) else { continue };
        let dir = base.join(name);
        let Ok(meta) = std::fs::symlink_metadata(&dir) else { continue };
        if !is_safe_dir(&meta) || meta.modified().map_or(true, |m| m > cutoff) {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&dir) else { continue };
        for file in files.flatten().take(SWEEP_SCAN_LIMIT) {
            let ok_name = file.file_name().to_str().is_some_and(is_claim_name);
            if ok_name && file.file_type().is_ok_and(|t| t.is_file()) {
                let _ = std::fs::remove_file(file.path());
            }
        }
        if std::fs::remove_dir(&dir).is_ok() {
            removed += 1;
        }
    }
}
