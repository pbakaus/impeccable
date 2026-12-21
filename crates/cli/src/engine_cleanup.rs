//! First-run macOS engine seeding and monotonic refresh under `~/.impeccable`.
//!
//! Strictly additive / in-place under `<IMPECCABLE_HOME>` only:
//! - Never deletes any older `<IMPECCABLE_HOME>/bin/<ver>/` directory or legacy
//!   binary (so no user or project MCP config can ever break).
//! - Never rewrites any harness MCP config or project/user skill directory.
//!
//! Under a cross-version OS lock (`<IMPECCABLE_HOME>/bin/.consolidate.lock`):
//! 1. Verifies `<IMPECCABLE_HOME>/bin/<VERSION>/impeccable` + `.verified` is
//!    present, seeding it from the running binary only when its SHA-256
//!    matches a committed `engine-checksums.txt` manifest (or keeping an
//!    already-verified cache entry written by `cli/bin/cli.js` / `update`).
//! 2. Monotonically refreshes existing `<IMPECCABLE_HOME>/bin/mcp-engine` +
//!    `bin/mcp` and `<IMPECCABLE_HOME>/codex-hooks/bin/impeccable`, preserving
//!    existing copies when a version probe fails, times out, or reports
//!    `>= VERSION`.
//! 3. Writes `.consolidated-<VERSION>` only when every step succeeded.

use impeccable_common::Io;
use impeccable_skills::providers::{Sys, PROVIDER_DIRS};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Only release builds run consolidation automatically so local `cargo`
/// development builds and test binaries never touch a developer's installed
/// engines. Matches `crates/account/src/store.rs`.
const RELEASE_BUILD: bool = option_env!("IMPECCABLE_RELEASE_BUILD").is_some();

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Whether `verb` + `rest` should trigger first-run consolidation. Excludes
/// help requests (`--help` / `-h`), hooks, probes, version, long-lived stdio
/// MCP servers, detached workers, and `agents running` (polled every 30s by Loop).
pub(crate) fn should_trigger(verb: &str, rest: &[String]) -> bool {
    if has_help_flag(rest) {
        return false;
    }
    if verb == "agents" && rest.first().map(String::as_str) == Some("running") {
        return false;
    }
    matches!(
        verb,
        "context"
            | "detect"
            | "doctor"
            | "whoami"
            | "login"
            | "logout"
            | "taste"
            | "loop"
            | "agents"
            | "skills"
            | "install"
            | "update"
            | "check"
            | "hooks"
            | "live"
            | "shot"
    )
}

fn has_help_flag(args: &[String]) -> bool {
    args.iter().any(|a| a == "--help" || a == "-h")
}

/// Run consolidation once per engine version on macOS release builds.
pub(crate) fn consolidate_once(io: &Io, verb: &str, rest: &[String]) {
    if !enabled(io) || !should_trigger(verb, rest) {
        return;
    }
    let Some(home) = impeccable_account::config::impeccable_home(&io.env) else {
        return;
    };
    let stamp = stamp_path(&home, crate::VERSION);
    if stamp.is_file() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if consolidate_with_exe(io, &home, &exe, crate::VERSION, platform_tag()) {
        let _ = write_atomic(&stamp, format!("{}\n", crate::VERSION).as_bytes(), 0o600);
    }
}

/// Re-run consolidation unconditionally after `install` / `update` on macOS
/// release builds (unless `--help` / `-h` was requested).
pub(crate) fn consolidate_force(io: &Io, rest: &[String]) {
    if !enabled(io) || has_help_flag(rest) {
        return;
    }
    let Some(home) = impeccable_account::config::impeccable_home(&io.env) else {
        return;
    };
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if consolidate_with_exe(io, &home, &exe, crate::VERSION, platform_tag()) {
        let _ = write_atomic(
            &stamp_path(&home, crate::VERSION),
            format!("{}\n", crate::VERSION).as_bytes(),
            0o600,
        );
    }
}

/// Says once, on stderr, when this engine is newer than the last one that ran a command
/// here. The launcher agents and Loop run (`bin/mcp`) picks the newest verified engine in
/// `bin/`, so one that another command put there (a newer `npx impeccable`, `update`)
/// takes over from the next call, and nothing else would say so. Only on commands a person
/// or an agent runs and reads: the MCP server, hooks, live mode's helpers and workers
/// would use the notice up unseen.
pub(crate) fn note_engine_change(io: &mut Io, verb: &str) {
    let read = matches!(
        verb,
        "context" | "detect" | "doctor" | "whoami" | "login" | "logout" | "status" | "taste" | "loop"
            | "skills" | "install" | "update" | "check" | "journeys" | "world" | "walkthrough"
    );
    if !RELEASE_BUILD || !read {
        return;
    }
    let Some(home) = impeccable_account::config::impeccable_home(&io.env) else {
        return;
    };
    if let Some(line) = engine_change(&home, crate::VERSION) {
        io.err(&line);
    }
}

/// The notice when `version` is newer than the one on file, recording it. The first
/// record says nothing: there is no earlier engine to name.
fn engine_change(impeccable_home: &Path, version: &str) -> Option<String> {
    let current = parse_plain_semver(version)?;
    let bin_root = impeccable_home.join("bin");
    if !bin_root.is_dir() || has_symlink_ancestor(impeccable_home, &bin_root) {
        return None;
    }
    let stamp = bin_root.join(".engine-announced");
    let last = fs::read_to_string(&stamp).ok().and_then(|s| parse_plain_semver(&s));
    if last.as_ref().is_some_and(|l| *l >= current) {
        return None;
    }
    write_atomic(&stamp, format!("{version}\n").as_bytes(), 0o600).ok()?;
    let last = last?;
    Some(format!(
        "Impeccable's engine is now {version} (was {last}). Agents already running keep {last} until they restart.\n"
    ))
}

fn enabled(io: &Io) -> bool {
    if !cfg!(target_os = "macos") {
        return false;
    }
    let forced = io
        .env
        .get("IMPECCABLE_FORCE_ENGINE_CONSOLIDATION")
        .is_some_and(|v| v == "1");
    if !RELEASE_BUILD && !forced {
        return false;
    }
    if (!forced && io.env.get("CI").is_some_and(|v| !v.is_empty()))
        || io
            .env
            .get("IMPECCABLE_NO_ENGINE_CONSOLIDATION")
            .is_some_and(|v| !v.is_empty())
    {
        return false;
    }
    true
}

fn stamp_path(impeccable_home: &Path, version: &str) -> PathBuf {
    impeccable_home.join("bin").join(format!(".consolidated-{version}"))
}

fn platform_tag() -> Option<(&'static str, &'static str)> {
    impeccable_skills::engine_binary::platform_tag()
}

/// Strict `major.minor.patch` semver parser (digits and dots only, no
/// pre-release, build metadata, or path components).
pub(crate) fn parse_plain_semver(raw: &str) -> Option<semver::Version> {
    let trimmed = raw.trim();
    let v = semver::Version::parse(trimmed).ok()?;
    if !v.pre.is_empty() || !v.build.is_empty() {
        return None;
    }
    (format!("{}.{}.{}", v.major, v.minor, v.patch) == trimmed).then_some(v)
}

/// True when `target` or any ancestor component from `root` down to `target`
/// is a symlink.
pub(crate) fn has_symlink_ancestor(root: &Path, target: &Path) -> bool {
    if is_symlink(root) {
        return true;
    }
    let Ok(rel) = target.strip_prefix(root) else {
        return is_symlink(target);
    };
    let mut cur = root.to_path_buf();
    for comp in rel.components() {
        cur.push(comp);
        if is_symlink(&cur) {
            return true;
        }
    }
    false
}

/// An older `impeccable` executable discovered on `PATH`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StalePathBinary {
    pub path: PathBuf,
    pub version: String,
}

/// Minimum engine version that includes the non-interactive Keychain guard and
/// file-until-signed fallback. Any PATH binary older than this OR older than
/// the running engine is reported as stale.
const MIN_SAFE_ENGINE: (u64, u64, u64) = (0, 1, 44);

/// Max age of a cached `PATH` probe result when the `PATH` candidate
/// fingerprint (paths + canonical targets + file size/mtime) is unchanged.
const STALE_PATH_CACHE_TTL_SECS: u64 = 600;
const STALE_PATH_CACHE_FILE: &str = "stale-path-cache.json";

fn unix_now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Pure-`stat` walk of `PATH` collecting trusted `impeccable` candidates and a
/// SHA-256 fingerprint of `(current_version, current_exe, PATH, candidate
/// metadata)`. Spawns zero subprocesses.
fn collect_path_candidates(
    path_env: &str,
    current_exe: Option<&Path>,
    current_version: &str,
) -> (String, Vec<(PathBuf, PathBuf)>) {
    let current_canon = current_exe.and_then(|p| fs::canonicalize(p).ok());
    let exe_name = if cfg!(windows) {
        "impeccable.exe"
    } else {
        "impeccable"
    };
    let mut seen_dirs: HashSet<PathBuf> = HashSet::new();
    let mut seen_canon: HashSet<PathBuf> = HashSet::new();
    let mut candidates: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut hasher = Sha256::new();
    hasher.update(b"stale-path-v1\0");
    hasher.update(current_version.as_bytes());
    hasher.update(b"\0");
    if let Some(cur) = current_canon.as_deref().or(current_exe) {
        hasher.update(cur.to_string_lossy().as_bytes());
    }
    hasher.update(b"\0");
    hasher.update(path_env.as_bytes());

    for dir in std::env::split_paths(path_env) {
        if candidates.len() >= 8 {
            break;
        }
        // Never execute relative PATH entries (e.g. `.` or `""`) inside a workspace.
        if !dir.is_absolute() || !seen_dirs.insert(dir.clone()) {
            continue;
        }
        let cand = dir.join(exe_name);
        if fs::symlink_metadata(&cand).is_err() {
            continue;
        }
        let Ok(meta) = fs::metadata(&cand) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Ok(canon) = fs::canonicalize(&cand) else {
            continue;
        };
        if !trusted_path_candidate(&cand, &canon) {
            continue;
        }
        if current_exe.is_some_and(|cur| cur == cand.as_path())
            || current_canon.as_deref() == Some(canon.as_path())
        {
            continue;
        }
        if !seen_canon.insert(canon.clone()) {
            continue;
        }
        hasher.update(b"\0cand:");
        hasher.update(cand.to_string_lossy().as_bytes());
        hasher.update(b"=");
        hasher.update(canon.to_string_lossy().as_bytes());
        hasher.update(b":");
        hasher.update(meta.len().to_le_bytes());
        if let Ok(mtime) = meta.modified() {
            if let Ok(dur) = mtime.duration_since(std::time::UNIX_EPOCH) {
                hasher.update(dur.as_secs().to_le_bytes());
                hasher.update(dur.subsec_nanos().to_le_bytes());
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            hasher.update(meta.dev().to_le_bytes());
            hasher.update(meta.ino().to_le_bytes());
        }
        candidates.push((cand, canon));
    }

    let digest = hasher.finalize();
    let mut fp = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut fp, "{b:02x}");
    }
    (fp, candidates)
}

const STALE_PATH_CACHE_MAX_BYTES: u64 = 64 * 1024;

fn read_stale_path_cache(impeccable_home: &Path, fingerprint: &str) -> Option<Vec<StalePathBinary>> {
    if is_symlink(impeccable_home) || !impeccable_home.is_dir() {
        return None;
    }
    let path = impeccable_home.join(STALE_PATH_CACHE_FILE);
    #[cfg(not(unix))]
    {
        let lmeta = fs::symlink_metadata(&path).ok()?;
        if !lmeta.file_type().is_file() {
            return None;
        }
    }
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = opts.open(&path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.file_type().is_file() || meta.len() > STALE_PATH_CACHE_MAX_BYTES {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no preconditions.
        if meta.uid() != unsafe { libc::geteuid() } || (meta.mode() & 0o077) != 0 {
            return None;
        }
    }
    let mut bytes = Vec::new();
    file.take(STALE_PATH_CACHE_MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > STALE_PATH_CACHE_MAX_BYTES {
        return None;
    }
    let cache: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    if cache.get("version").and_then(serde_json::Value::as_u64) != Some(1)
        || cache.get("fingerprint").and_then(serde_json::Value::as_str) != Some(fingerprint)
    {
        return None;
    }
    let checked_at = cache.get("checkedAt").and_then(serde_json::Value::as_u64)?;
    let now = unix_now_secs();
    if checked_at > now.saturating_add(60)
        || now.saturating_sub(checked_at) > STALE_PATH_CACHE_TTL_SECS
    {
        return None;
    }
    let arr = cache.get("stale").and_then(serde_json::Value::as_array)?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let p = item.get("path").and_then(serde_json::Value::as_str)?;
        let v = item.get("version").and_then(serde_json::Value::as_str)?;
        out.push(StalePathBinary {
            path: PathBuf::from(p),
            version: v.to_string(),
        });
    }
    Some(out)
}

fn write_stale_path_cache(impeccable_home: &Path, fingerprint: &str, stale: &[StalePathBinary]) {
    // Only write into an existing non-symlink `<IMPECCABLE_HOME>` directory so
    // read-only invocations like `doctor` never create `~/.impeccable`.
    if is_symlink(impeccable_home) || !impeccable_home.is_dir() {
        return;
    }
    let path = impeccable_home.join(STALE_PATH_CACHE_FILE);
    if is_symlink(&path) {
        return;
    }
    let entries: Vec<serde_json::Value> = stale
        .iter()
        .map(|b| {
            serde_json::json!({
                "path": b.path.to_string_lossy(),
                "version": b.version,
            })
        })
        .collect();
    let payload = serde_json::json!({
        "version": 1,
        "fingerprint": fingerprint,
        "checkedAt": unix_now_secs(),
        "stale": entries,
    });
    if let Ok(bytes) = serde_json::to_vec(&payload) {
        let _ = write_atomic(&path, &bytes, 0o600);
    }
}

struct ProbeScan {
    stale: Vec<StalePathBinary>,
    complete: bool,
}

enum ProbeResult {
    Version(semver::Version),
    NotImpeccable,
    Incomplete,
}

fn probe_candidates(
    candidates: &[(PathBuf, PathBuf)],
    current_version: &str,
    total_budget: Duration,
    per_probe_budget: Duration,
) -> ProbeScan {
    let min_safe = semver::Version::new(MIN_SAFE_ENGINE.0, MIN_SAFE_ENGINE.1, MIN_SAFE_ENGINE.2);
    let threshold = match parse_plain_semver(current_version) {
        Some(cur) if cur > min_safe => cur,
        _ => min_safe,
    };
    let mut stale = Vec::new();
    let mut complete = true;
    let total_deadline = Instant::now() + total_budget;
    for (cand, canon) in candidates {
        let remaining = total_deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            complete = false;
            break;
        }
        let budget = remaining.min(per_probe_budget);
        match probe_path_candidate(canon, budget) {
            ProbeResult::Version(ver) => {
                if ver < threshold {
                    stale.push(StalePathBinary {
                        path: cand.clone(),
                        version: ver.to_string(),
                    });
                }
            }
            ProbeResult::NotImpeccable => {}
            ProbeResult::Incomplete => {
                complete = false;
            }
        }
    }
    ProbeScan { stale, complete }
}

/// Scan `io.env["PATH"]` for older `impeccable` executables (bounded timeout
/// via `engine-probe`, symlink-safe, skipping relative entries and
/// `current_exe`). Always probes fresh (for `update`) and refreshes the
/// fingerprint cache when the scan completed cleanly and `<IMPECCABLE_HOME>`
/// already exists. Never deletes or modifies anything on `PATH`.
pub(crate) fn find_stale_path_binaries(io: &Io) -> Vec<StalePathBinary> {
    if io
        .env
        .get("IMPECCABLE_NO_PATH_PROBE")
        .is_some_and(|v| !v.is_empty() && v != "0")
    {
        return Vec::new();
    }
    let Some(path_env) = io.env.get("PATH").filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    let current_exe = std::env::current_exe().ok();
    let (fp, candidates) = collect_path_candidates(path_env, current_exe.as_deref(), crate::VERSION);
    let scan = if candidates.is_empty() {
        ProbeScan {
            stale: Vec::new(),
            complete: true,
        }
    } else {
        probe_candidates(
            &candidates,
            crate::VERSION,
            Duration::from_secs(4),
            Duration::from_millis(1500),
        )
    };
    if scan.complete {
        if let Some(home) = impeccable_account::config::impeccable_home(&io.env) {
            write_stale_path_cache(&home, &fp, &scan.stale);
        }
    }
    scan.stale
}

/// Cached variant for frequent read-only checks (`doctor`, `loop status`):
/// returns immediately (<1 ms) when the `PATH` candidate fingerprint is
/// unchanged within 10 minutes, and bounds any cache-miss probe to 1.5 s total.
pub(crate) fn find_stale_path_binaries_cached(io: &Io) -> Vec<StalePathBinary> {
    if io
        .env
        .get("IMPECCABLE_NO_PATH_PROBE")
        .is_some_and(|v| !v.is_empty() && v != "0")
    {
        return Vec::new();
    }
    let Some(path_env) = io.env.get("PATH").filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    let current_exe = std::env::current_exe().ok();
    let home = impeccable_account::config::impeccable_home(&io.env);
    find_stale_path_binaries_cached_in(
        path_env,
        current_exe.as_deref(),
        crate::VERSION,
        home.as_deref(),
    )
}

pub(crate) fn find_stale_path_binaries_cached_in(
    path_env: &str,
    current_exe: Option<&Path>,
    current_version: &str,
    impeccable_home: Option<&Path>,
) -> Vec<StalePathBinary> {
    let (fp, candidates) = collect_path_candidates(path_env, current_exe, current_version);
    if candidates.is_empty() {
        return Vec::new();
    }
    if let Some(home) = impeccable_home {
        if let Some(cached) = read_stale_path_cache(home, &fp) {
            return cached;
        }
    }
    let scan = probe_candidates(
        &candidates,
        current_version,
        Duration::from_millis(1500),
        Duration::from_millis(750),
    );
    if scan.complete {
        if let Some(home) = impeccable_home {
            write_stale_path_cache(home, &fp, &scan.stale);
        }
    }
    scan.stale
}

pub(crate) fn find_stale_path_binaries_in(
    path_env: &str,
    current_exe: Option<&Path>,
    current_version: &str,
) -> Vec<StalePathBinary> {
    let (_fp, candidates) = collect_path_candidates(path_env, current_exe, current_version);
    probe_candidates(
        &candidates,
        current_version,
        Duration::from_secs(4),
        Duration::from_millis(1500),
    )
    .stale
}

/// Verify that a `PATH` candidate and its resolved canonical target are
/// trustworthy to execute: owned by the current user or root, executable,
/// not world-writable, and with no untrusted or writable parent/ancestor
/// directories that another user could use to plant or replace the binary.
fn trusted_path_candidate(cand: &Path, canon: &Path) -> bool {
    #[cfg(not(unix))]
    {
        let _ = (cand, canon);
        true
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no preconditions.
        let uid = unsafe { libc::geteuid() };
        let owned = |m: &fs::Metadata| m.uid() == uid || m.uid() == 0;
        let dir_safe = |m: &fs::Metadata, is_direct_parent: bool| {
            let mode = m.mode();
            if !m.is_dir() || !owned(m) {
                return false;
            }
            // Reject any world-writable direct parent (even sticky /tmp, where
            // another user could plant `impeccable`). Higher ancestors may be
            // root-owned sticky dirs (e.g. /tmp on Linux) because the sticky bit
            // prevents other non-root users from replacing owned subdirs.
            if (mode & 0o002) != 0 {
                return !is_direct_parent && m.uid() == 0 && (mode & 0o1000) != 0;
            }
            true
        };
        let check_chain = |p: &Path| -> bool {
            let Ok(lmeta) = fs::symlink_metadata(p) else {
                return false;
            };
            if !owned(&lmeta) {
                return false;
            }
            let Some(mut cur) = p.parent() else {
                return false;
            };
            let mut direct = true;
            loop {
                let Ok(m) = fs::metadata(cur) else {
                    return false;
                };
                if !dir_safe(&m, direct) {
                    return false;
                }
                direct = false;
                match cur.parent() {
                    Some(parent) if parent != cur => cur = parent,
                    _ => break,
                }
            }
            true
        };
        let Ok(target_meta) = fs::symlink_metadata(canon) else {
            return false;
        };
        let mode = target_meta.mode();
        if !target_meta.file_type().is_file()
            || !owned(&target_meta)
            || (mode & 0o111) == 0
            || (mode & 0o002) != 0
        {
            return false;
        }
        check_chain(cand) && check_chain(canon)
    }
}

/// Emit plain warnings on stderr for any older `impeccable` executables found
/// on `PATH` after `update` (skipped for `--help`, `--quiet`, `--json`).
pub(crate) fn warn_stale_path_binaries(rest: &[String], io: &mut Io) {
    if rest
        .iter()
        .any(|a| matches!(a.as_str(), "-h" | "--help" | "-q" | "--quiet" | "--json"))
    {
        return;
    }
    let stale = find_stale_path_binaries(io);
    for b in stale {
        io.err(&format!(
            "Warning: older impeccable binary found on PATH: {} (engine {}, current is {}). Remove or update it so tools don't run the older version.\n",
            b.path.display(),
            b.version,
            crate::VERSION
        ));
    }
}

/// Bounded read-only `engine-probe` for a `PATH` candidate (follows validated
/// symlinks such as Homebrew/npm shims, strips `IMPECCABLE_BIN`, and blocks
/// downloads/consolidation/telemetry/recursion).
fn probe_path_candidate(path: &Path, timeout: Duration) -> ProbeResult {
    struct Remove(PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let out_path = std::env::temp_dir().join(format!(
        "impeccable-path-probe-{}-{seq}.out",
        std::process::id()
    ));
    let mut opts = fs::OpenOptions::new();
    opts.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let Ok(mut file) = opts.open(&out_path) else {
        return ProbeResult::Incomplete;
    };
    let _remove = Remove(out_path);
    let Ok(stdout_handle) = file.try_clone() else {
        return ProbeResult::Incomplete;
    };

    let mut cmd = Command::new(path);
    cmd.arg("engine-probe")
        .env_remove("IMPECCABLE_BIN")
        .env("IMPECCABLE_LAUNCHER_PROBE", "1")
        .env("IMPECCABLE_NO_PATH_PROBE", "1")
        .env("IMPECCABLE_NO_ENGINE_CONSOLIDATION", "1")
        .env("IMPECCABLE_NO_TELEMETRY", "1")
        .env("IMPECCABLE_NO_UPDATE_CHECK", "1")
        .env("IMPECCABLE_OFFLINE", "1")
        .env("IMPECCABLE_DOWNLOAD_BASE", "http://127.0.0.1:1")
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout_handle))
        .stderr(Stdio::null());
    impeccable_common::proc::detach(&mut cmd);
    let Ok(mut child) = cmd.spawn() else {
        return ProbeResult::Incomplete;
    };
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return ProbeResult::NotImpeccable;
                }
                break;
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                kill_probe_tree(&mut child);
                return ProbeResult::Incomplete;
            }
        }
    }
    if file.seek(SeekFrom::Start(0)).is_err() {
        return ProbeResult::Incomplete;
    }
    let mut buf = Vec::new();
    if file.take(256).read_to_end(&mut buf).is_err() {
        return ProbeResult::Incomplete;
    }
    let text = String::from_utf8_lossy(&buf);
    let Some(ver) = text.trim().strip_prefix("impeccable-engine ") else {
        return ProbeResult::NotImpeccable;
    };
    match semver::Version::parse(ver.trim()) {
        Ok(v) => ProbeResult::Version(v),
        Err(_) => ProbeResult::NotImpeccable,
    }
}

fn kill_probe_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    unsafe {
        // Probe runs in its own session (`proc::detach`); kill the whole group so
        // wrapper descendants (e.g. an npm shim or child process) never leak.
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    #[cfg(windows)]
    {
        let exe = std::env::var_os("SystemRoot")
            .map(|r| PathBuf::from(r).join("System32/taskkill.exe"))
            .unwrap_or_else(|| PathBuf::from("taskkill.exe"));
        let mut cmd = Command::new(exe);
        cmd.args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        impeccable_common::proc::hide_window(&mut cmd);
        if let Ok(mut killer) = cmd.spawn() {
            let end = Instant::now() + Duration::from_secs(2);
            while matches!(killer.try_wait(), Ok(None)) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = killer.kill();
            let _ = killer.wait();
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Probe an engine binary's reported version using the `engine-probe`
/// handshake (`impeccable-engine <semver>`), capturing stdout to a private
/// temp file so one 2-second deadline bounds both execution and output
/// collection without any pipe-buffer or inherited-fd deadlock.
pub(crate) fn probe_engine_version(path: &Path) -> Option<semver::Version> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    struct Remove(PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let out_path = std::env::temp_dir().join(format!(
        "impeccable-probe-{}-{seq}.out",
        std::process::id()
    ));
    let mut opts = fs::OpenOptions::new();
    opts.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let mut file = opts.open(&out_path).ok()?;
    let _remove = Remove(out_path);
    let stdout_handle = file.try_clone().ok()?;

    let mut cmd = Command::new(path);
    cmd.arg("engine-probe")
        .env("IMPECCABLE_LAUNCHER_PROBE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout_handle))
        .stderr(Stdio::null());
    let mut child = cmd.spawn().ok()?;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                break;
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    file.seek(SeekFrom::Start(0)).ok()?;
    let mut buf = Vec::new();
    file.take(256).read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let ver = text.trim().strip_prefix("impeccable-engine ")?;
    semver::Version::parse(ver.trim()).ok()
}

/// Core consolidation pass: seed verified current cache + monotonically
/// refresh existing shared binaries under `<impeccable_home>/`.
/// Returns `true` ONLY when every step succeeded cleanly (gating `.consolidated-<VERSION>`).
pub(crate) fn consolidate_with_exe(
    io: &Io,
    impeccable_home: &Path,
    current_exe: &Path,
    current_version: &str,
    platform: Option<(&str, &str)>,
) -> bool {
    let Some(current_ver) = parse_plain_semver(current_version) else {
        return false;
    };
    let bin_root = impeccable_home.join("bin");
    if has_symlink_ancestor(impeccable_home, &bin_root) {
        return false;
    }
    if fs::create_dir_all(&bin_root).is_err() {
        return false;
    }
    let Some(_lock) = acquire_lock(&bin_root.join(".consolidate.lock"), Duration::from_secs(2)) else {
        return false;
    };

    let Ok(exe_bytes) = fs::read(current_exe) else {
        return false;
    };
    if exe_bytes.is_empty() {
        return false;
    }
    let digest = sha256_hex(&exe_bytes);
    let exe_name = if cfg!(windows) { "impeccable.exe" } else { "impeccable" };

    // 1. Ensure `<impeccable_home>/bin/<current_version>/impeccable` + `.verified`
    //    is in place using ONLY an independently trusted manifest digest (or an
    //    already-verified cache entry written by `cli.js` / `impeccable update`).
    let trusted_digest =
        platform.and_then(|(os, arch)| find_trusted_digest(io, current_version, os, arch));
    if !ensure_verified_current_cache(
        impeccable_home,
        &bin_root,
        current_version,
        exe_name,
        &exe_bytes,
        &digest,
        trusted_digest.as_deref(),
    ) {
        return false;
    }

    // 2. Monotonically refresh `bin/mcp-engine` + `bin/mcp` (when present) and
    //    `codex-hooks/bin/impeccable` (when present). Propagate errors so the
    //    stamp is only written when every refresh succeeded cleanly.
    let mut all_ok = true;
    if bin_root.join("mcp-engine").exists() || bin_root.join("mcp").exists() {
        if crate::loop_connect::write_launcher_with_bytes(io, &exe_bytes, current_version, true).is_err() {
            all_ok = false;
        }
    }
    let codex_hooks_bin = impeccable_home
        .join("codex-hooks")
        .join("bin")
        .join(exe_name);
    if fs::symlink_metadata(&codex_hooks_bin).is_ok() {
        if has_symlink_ancestor(impeccable_home, &codex_hooks_bin)
            || refresh_existing_copy_monotonic(&codex_hooks_bin, &exe_bytes, &current_ver).is_err()
        {
            all_ok = false;
        }
    }

    all_ok
}

fn acquire_lock(path: &Path, wait: Duration) -> Option<fs::File> {
    if is_symlink(path) {
        return None;
    }
    let mut opts = fs::OpenOptions::new();
    opts.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let file = opts.open(path).ok()?;
    let end = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Some(file),
            Err(fs::TryLockError::WouldBlock) if Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return None,
        }
    }
}

/// Read-only lookup of a committed `engine-checksums.txt` manifest (passed via
/// `IMPECCABLE_ENGINE_MANIFEST` by `cli/bin/cli.js` or present in a user-level
/// installed skill dir). Never modifies any file.
fn find_trusted_digest(io: &Io, version: &str, os: &str, arch: &str) -> Option<String> {
    let asset = format!("impeccable-{os}-{arch}{}", if os == "windows" { ".exe" } else { "" });
    let mut manifests = Vec::new();
    if let Some(m) = io.env.get("IMPECCABLE_ENGINE_MANIFEST").filter(|s| !s.is_empty()) {
        manifests.push(PathBuf::from(m));
    }
    if !crate::install_sign_in::own_home(&io.env) {
        let sys = Sys::new(io.env.clone(), io.cwd.to_string_lossy().into_owned());
        if !sys.home.is_empty() {
            for provider in PROVIDER_DIRS {
                for skills_dir in sys.provider_skills_dir_candidates(&sys.home, provider, None) {
                    manifests.push(
                        PathBuf::from(&skills_dir)
                            .join("impeccable")
                            .join("scripts")
                            .join("engine-checksums.txt"),
                    );
                }
            }
        }
    }
    for manifest in manifests {
        let Ok(text) = fs::read_to_string(&manifest) else {
            continue;
        };
        for line in text.lines() {
            let mut f = line.split_whitespace();
            if let (Some(v), Some(a), Some(sum)) = (f.next(), f.next(), f.next()) {
                if v == version && a == asset {
                    return Some(sum.to_lowercase());
                }
            }
        }
    }
    None
}

fn ensure_verified_current_cache(
    impeccable_home: &Path,
    bin_root: &Path,
    version: &str,
    exe_name: &str,
    exe_bytes: &[u8],
    exe_digest: &str,
    trusted_digest: Option<&str>,
) -> bool {
    let ver_dir = bin_root.join(version);
    let cached = ver_dir.join(exe_name);
    let stamp = ver_dir.join(format!("{exe_name}.verified"));
    if has_symlink_ancestor(impeccable_home, &cached)
        || has_symlink_ancestor(impeccable_home, &stamp)
    {
        return false;
    }
    // Keep an already-verified binary on disk (seeded by `cli/bin/cli.js` or
    // downloaded by `impeccable update`) that matches the trusted/running hash.
    let expected = trusted_digest.unwrap_or(exe_digest);
    if verified_current(&cached, &stamp, expected, exe_bytes.len()) {
        return true;
    }
    // Never fabricate a `.verified` stamp without an independently trusted manifest.
    let Some(trusted) = trusted_digest else {
        return false;
    };
    if !exe_digest.eq_ignore_ascii_case(trusted) {
        return false;
    }
    if fs::create_dir_all(&ver_dir).is_err() {
        return false;
    }
    if has_symlink_ancestor(impeccable_home, &cached) {
        return false;
    }
    if write_atomic(&cached, exe_bytes, 0o755).is_err() {
        return false;
    }
    let want_stamp = format!("{trusted} {}\n", exe_bytes.len());
    write_atomic(&stamp, want_stamp.as_bytes(), 0o644).is_ok()
}

fn verified_current(cached: &Path, stamp: &Path, expected_digest: &str, expected_len: usize) -> bool {
    let (Ok(bin_meta), Ok(stamp_meta)) =
        (fs::symlink_metadata(cached), fs::symlink_metadata(stamp))
    else {
        return false;
    };
    if !bin_meta.file_type().is_file() || !stamp_meta.file_type().is_file() {
        return false;
    }
    if bin_meta.len() != expected_len as u64 {
        return false;
    }
    let fresh = match (bin_meta.modified(), stamp_meta.modified()) {
        (Ok(b), Ok(s)) => b <= s,
        _ => false,
    };
    if !fresh {
        return false;
    }
    let Ok(text) = fs::read_to_string(stamp) else {
        return false;
    };
    let mut parts = text.split_whitespace();
    parts.next().is_some_and(|d| d.eq_ignore_ascii_case(expected_digest))
        && parts.next() == Some(expected_len.to_string().as_str())
}

/// Monotonically refresh an existing regular file copy:
/// - Already identical bytes -> Ok(())
/// - Probes `>= current_ver` -> Ok(()) (preserve newer copy)
/// - Probes `< current_ver` -> atomically replace
/// - Probe fails or times out (`None`) -> Err (preserve existing copy; do not downgrade)
fn refresh_existing_copy_monotonic(
    path: &Path,
    exe_bytes: &[u8],
    current_ver: &semver::Version,
) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.file_type().is_file() {
        return Err(format!("{} is not a regular file", path.display()));
    }
    if fs::read(path).is_ok_and(|b| b == exe_bytes) {
        return Ok(());
    }
    match probe_engine_version(path) {
        Some(existing) if existing >= *current_ver => Ok(()),
        Some(_) => write_atomic(path, exe_bytes, 0o755),
        None => Err(format!("could not probe {}; preserving existing copy", path.display())),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    #[cfg(not(unix))]
    let _ = mode;
    if is_symlink(path) {
        return Err(format!("refusing to write through symlink {}", path.display()));
    }
    let parent = path.parent().ok_or("no parent directory")?;
    if is_symlink(parent) {
        return Err(format!("refusing to write under symlink {}", parent.display()));
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{name}.{}.{seq}.tmp", std::process::id()));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(mode).custom_flags(libc::O_NOFOLLOW);
    }
    let res = (|| -> std::io::Result<()> {
        let mut f = opts.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res.map_err(|e| format!("could not write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn temp_root(tag: &str) -> PathBuf {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "impeccable-engine-cleanup-{tag}-{}-{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    fn write_probe_script(path: &Path, version: &str) -> Vec<u8> {
        use std::os::unix::fs::PermissionsExt;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let body = format!("#!/bin/sh\necho 'impeccable-engine {version}'\n");
        fs::write(path, &body).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        body.into_bytes()
    }

    #[test]
    fn a_newer_engine_says_so_once_and_an_older_one_never() {
        // Catches: the launcher's newest-engine pick changing the engine between two
        // commands with nothing said, the notice repeating, and an older engine (an
        // npx pinned to an earlier release) announcing itself as a change.
        let home = temp_root("engine-change");
        assert_eq!(engine_change(&home, "0.1.53"), None, "no bin folder: nothing to say");
        fs::create_dir_all(home.join("bin")).unwrap();
        assert_eq!(engine_change(&home, "0.1.53"), None, "the first record names no earlier engine");
        assert_eq!(engine_change(&home, "0.1.53"), None);
        let line = engine_change(&home, "0.1.54").expect("a newer engine says so");
        assert!(line.starts_with("Impeccable's engine is now 0.1.54 (was 0.1.53)."), "{line}");
        assert_eq!(engine_change(&home, "0.1.54"), None, "once");
        assert_eq!(engine_change(&home, "0.1.51"), None, "an older engine is no update");
        assert_eq!(engine_change(&home, "0.1.54"), None, "and doesn't reset the record");
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn trigger_excludes_agents_running_and_hooks_and_workers() {
        assert!(!should_trigger("agents", &["running".into(), "--json".into()]));
        assert!(!should_trigger("install", &["--help".into()]));
        assert!(!should_trigger("update", &["-h".into()]));
        assert!(!should_trigger("skills", &["update".into(), "--help".into()]));
        assert!(should_trigger("agents", &["list".into()]));
        assert!(should_trigger("update", &[]));
        assert!(should_trigger("whoami", &[]));
        assert!(should_trigger("login", &[]));
        assert!(should_trigger("loop", &["status".into()]));
        assert!(!should_trigger("mcp", &[]));
        assert!(!should_trigger("engine-probe", &[]));
        assert!(!should_trigger("hook", &[]));
        assert!(!should_trigger("taste-refresh", &[]));
        assert!(!should_trigger("setup-report", &[]));
    }

    #[cfg(unix)]
    #[test]
    fn seeds_current_and_refreshes_shared_bins_without_deleting_older_versions() {
        let base = temp_root("seed-and-refresh");
        let home = base.join("home");
        let imp_home = home.join(".impeccable");
        let bin = imp_home.join("bin");

        fs::create_dir_all(bin.join("0.1.36")).unwrap();
        fs::create_dir_all(bin.join("0.1.41")).unwrap();
        fs::write(bin.join("0.1.36/impeccable"), b"old-36").unwrap();
        fs::write(bin.join("0.1.41/impeccable"), b"old-41").unwrap();
        write_probe_script(&bin.join("impeccable"), "0.1.36");
        write_probe_script(&bin.join("mcp-engine"), "0.1.42");
        fs::write(bin.join("mcp"), "#!/bin/sh\nconnected_version='0.1.42'\n").unwrap();
        let codex_hooks_bin = imp_home.join("codex-hooks/bin/impeccable");
        write_probe_script(&codex_hooks_bin, "0.1.42");

        let fake_exe = base.join("npx-cache/impeccable");
        let new_bytes = write_probe_script(&fake_exe, "0.1.45");
        let expected_digest = sha256_hex(&new_bytes);
        let manifest_path = base.join("engine-checksums.txt");
        fs::write(
            &manifest_path,
            format!("0.1.45 impeccable-darwin-arm64 {expected_digest}\n"),
        )
        .unwrap();

        let env = HashMap::from([
            ("HOME".into(), home.display().to_string()),
            ("USERPROFILE".into(), home.display().to_string()),
            ("IMPECCABLE_ENGINE_MANIFEST".into(), manifest_path.display().to_string()),
        ]);
        let (io, _) = Io::captured("", base.clone(), env);

        assert!(consolidate_with_exe(&io, &imp_home, &fake_exe, "0.1.45", Some(("darwin", "arm64"))));

        // Current version seeded + verified.
        assert_eq!(fs::read(bin.join("0.1.45/impeccable")).unwrap(), new_bytes);
        assert_eq!(
            fs::read_to_string(bin.join("0.1.45/impeccable.verified")).unwrap(),
            format!("{expected_digest} {}\n", new_bytes.len())
        );
        // Shared binaries monotonically refreshed.
        assert_eq!(fs::read(bin.join("mcp-engine")).unwrap(), new_bytes);
        assert_eq!(fs::read(&codex_hooks_bin).unwrap(), new_bytes);
        assert!(fs::read_to_string(bin.join("mcp")).unwrap().contains("connected_version='0.1.45'"));
        // Zero deletion: older version dirs and legacy bin remain untouched on disk.
        assert!(bin.join("0.1.36/impeccable").is_file());
        assert!(bin.join("0.1.41/impeccable").is_file());
        assert!(bin.join("impeccable").is_file());

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn failed_probe_preserves_existing_copy_and_returns_false() {
        use std::os::unix::fs::PermissionsExt;
        let base = temp_root("failed-probe");
        let home = base.join("home");
        let imp_home = home.join(".impeccable");
        let bin = imp_home.join("bin");
        fs::create_dir_all(&bin).unwrap();

        let mcp_engine = bin.join("mcp-engine");
        let broken_bytes = b"#!/bin/sh\nexit 1\n";
        fs::write(&mcp_engine, broken_bytes).unwrap();
        fs::set_permissions(&mcp_engine, fs::Permissions::from_mode(0o755)).unwrap();

        let fake_exe = base.join("exe-0.1.45");
        let new_bytes = write_probe_script(&fake_exe, "0.1.45");
        let manifest = base.join("engine-checksums.txt");
        fs::write(
            &manifest,
            format!("0.1.45 impeccable-darwin-arm64 {}\n", sha256_hex(&new_bytes)),
        )
        .unwrap();

        let env = HashMap::from([
            ("HOME".into(), home.display().to_string()),
            ("IMPECCABLE_ENGINE_MANIFEST".into(), manifest.display().to_string()),
        ]);
        let (io, _) = Io::captured("", base.clone(), env);

        assert!(!consolidate_with_exe(&io, &imp_home, &fake_exe, "0.1.45", Some(("darwin", "arm64"))));
        assert_eq!(fs::read(&mcp_engine).unwrap(), broken_bytes, "failed probe must preserve existing copy");
        assert!(bin.join("0.1.45/impeccable").is_file(), "current version cache still seeded");

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn older_cli_never_downgrades_newer_shared_binaries() {
        let base = temp_root("monotonic");
        let home = base.join("home");
        let imp_home = home.join(".impeccable");
        let bin = imp_home.join("bin");
        let mcp_engine = bin.join("mcp-engine");
        let codex_hooks = imp_home.join("codex-hooks/bin/impeccable");
        let newer_bytes = write_probe_script(&mcp_engine, "0.1.50");
        write_probe_script(&codex_hooks, "0.1.50");
        let newer_launcher = "#!/bin/sh\nconnected_version='0.1.50'\n";
        fs::write(bin.join("mcp"), newer_launcher).unwrap();

        let older_exe = base.join("exe-0.1.45");
        let older_bytes = write_probe_script(&older_exe, "0.1.45");
        let manifest = base.join("engine-checksums.txt");
        fs::write(
            &manifest,
            format!("0.1.45 impeccable-darwin-arm64 {}\n", sha256_hex(&older_bytes)),
        )
        .unwrap();

        let env = HashMap::from([
            ("HOME".into(), home.display().to_string()),
            ("IMPECCABLE_ENGINE_MANIFEST".into(), manifest.display().to_string()),
        ]);
        let (io, _) = Io::captured("", base.clone(), env);

        assert!(consolidate_with_exe(&io, &imp_home, &older_exe, "0.1.45", Some(("darwin", "arm64"))));
        assert_eq!(fs::read(&mcp_engine).unwrap(), newer_bytes, "mcp-engine must not be downgraded");
        assert_eq!(fs::read(&codex_hooks).unwrap(), newer_bytes, "codex-hooks bin must not be downgraded");
        assert_eq!(fs::read_to_string(bin.join("mcp")).unwrap(), newer_launcher, "mcp launcher must not be downgraded");

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_without_trusted_manifest_and_never_overwrites_symlinks() {
        use std::os::unix::fs::symlink;
        let base = temp_root("trust-and-symlink");
        let home = base.join("home");
        let imp_home = home.join(".impeccable");
        let bin = imp_home.join("bin");
        let victim = base.join("victim");
        fs::create_dir_all(&bin).unwrap();
        fs::write(&victim, b"precious").unwrap();
        symlink(&victim, bin.join("mcp-engine")).unwrap();

        let fake_exe = base.join("exe");
        let bytes = write_probe_script(&fake_exe, "0.1.45");
        let env_no_manifest = HashMap::from([
            ("HOME".into(), home.display().to_string()),
            ("IMPECCABLE_HOME".into(), imp_home.display().to_string()),
        ]);
        let (io_no_manifest, _) = Io::captured("", base.clone(), env_no_manifest);
        assert!(!consolidate_with_exe(&io_no_manifest, &imp_home, &fake_exe, "0.1.45", Some(("darwin", "arm64"))));

        let manifest = base.join("engine-checksums.txt");
        fs::write(
            &manifest,
            format!("0.1.45 impeccable-darwin-arm64 {}\n", sha256_hex(&bytes)),
        )
        .unwrap();
        let env = HashMap::from([
            ("HOME".into(), home.display().to_string()),
            ("IMPECCABLE_HOME".into(), imp_home.display().to_string()),
            ("IMPECCABLE_ENGINE_MANIFEST".into(), manifest.display().to_string()),
        ]);
        let (io, _) = Io::captured("", base.clone(), env);

        assert!(!consolidate_with_exe(&io, &imp_home, &fake_exe, "0.1.45", Some(("darwin", "arm64"))));
        assert_eq!(fs::read(&victim).unwrap(), b"precious", "symlink target must never be overwritten");

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn finds_stale_path_binaries_safely_and_skips_current_newer_relative_and_hanging() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let base = temp_root("stale-path");
        let dir_old = base.join("old-bin");
        let dir_symlink = base.join("symlink-bin");
        let dir_cur = base.join("cur-bin");
        let dir_newer = base.join("newer-bin");
        let dir_hang = base.join("hang-bin");
        let dir_writable = base.join("writable-bin");
        let dir_shared_parent = base.join("shared-writable-dir");
        let dir_link_to_shared = base.join("link-to-shared");
        for d in [
            &dir_old,
            &dir_symlink,
            &dir_cur,
            &dir_newer,
            &dir_hang,
            &dir_writable,
            &dir_shared_parent,
            &dir_link_to_shared,
        ] {
            fs::create_dir_all(d).unwrap();
        }

        // 0.1.30 stale binary (like ~/.local/bin/impeccable)
        let old_bin = dir_old.join("impeccable");
        write_probe_script(&old_bin, "0.1.30");
        // Duplicate symlink pointing at the same 0.1.30 target should be deduped.
        symlink(&old_bin, dir_symlink.join("impeccable")).unwrap();
        // Current executable (older version script, but skipped because it IS current_exe).
        let cur_bin = dir_cur.join("impeccable");
        write_probe_script(&cur_bin, "0.1.30");
        // Newer binary (0.1.50) must NOT be flagged.
        write_probe_script(&dir_newer.join("impeccable"), "0.1.50");
        // Hanging binary spawning a child must time out AND kill its descendant group.
        let hang_pid_file = base.join("hang-child.pid");
        let hang_bin = dir_hang.join("impeccable");
        fs::write(
            &hang_bin,
            format!("#!/bin/sh\nsleep 30 &\necho $! > '{}'\nwait\n", hang_pid_file.display()),
        )
        .unwrap();
        fs::set_permissions(&hang_bin, fs::Permissions::from_mode(0o755)).unwrap();
        // World-writable binary must be skipped rather than executed.
        let writable_bin = dir_writable.join("impeccable");
        write_probe_script(&writable_bin, "0.1.20");
        fs::set_permissions(&writable_bin, fs::Permissions::from_mode(0o777)).unwrap();
        // Mode-0755 binary inside a world-writable parent dir (and a symlink to it) must be skipped.
        let planted_marker = base.join("planted-ran");
        let planted_bin = dir_shared_parent.join("impeccable");
        fs::write(
            &planted_bin,
            format!("#!/bin/sh\ntouch '{}'\necho 'impeccable-engine 0.1.20'\n", planted_marker.display()),
        )
        .unwrap();
        fs::set_permissions(&planted_bin, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&dir_shared_parent, fs::Permissions::from_mode(0o777)).unwrap();
        symlink(&planted_bin, dir_link_to_shared.join("impeccable")).unwrap();

        let path_env = std::env::join_paths([
            Path::new("."),
            dir_cur.as_path(),
            dir_old.as_path(),
            dir_symlink.as_path(),
            dir_newer.as_path(),
            dir_writable.as_path(),
            dir_shared_parent.as_path(),
            dir_link_to_shared.as_path(),
            dir_hang.as_path(),
        ])
        .unwrap()
        .to_string_lossy()
        .into_owned();

        let found = find_stale_path_binaries_in(&path_env, Some(&cur_bin), "0.1.48");
        assert_eq!(
            found,
            vec![StalePathBinary {
                path: old_bin.clone(),
                version: "0.1.30".into(),
            }]
        );
        assert!(
            !planted_marker.exists(),
            "binary inside world-writable parent (direct or symlinked) must never execute"
        );
        if let Ok(pid_text) = fs::read_to_string(&hang_pid_file) {
            if let Ok(pid) = pid_text.trim().parse::<i32>() {
                // Allow kernel a brief moment to reap SIGKILLed descendant.
                let mut alive = true;
                for _ in 0..20 {
                    // SAFETY: kill(pid, 0) checks existence without sending a signal.
                    if unsafe { libc::kill(pid, 0) } != 0 {
                        alive = false;
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                assert!(!alive, "hanging probe descendant pid {pid} must be killed on timeout");
            }
        }
        // Never deletes the binary.
        assert!(old_bin.is_file());

        // warn_stale_path_binaries emits exact path + version on stderr, and respects --quiet / --help.
        let env = HashMap::from([("PATH".into(), path_env)]);
        let (mut io, cap) = Io::captured("", base.clone(), env.clone());
        warn_stale_path_binaries(&[], &mut io);
        let stderr = String::from_utf8(cap.stderr.borrow().clone()).unwrap();
        assert!(stderr.contains(&old_bin.display().to_string()), "{stderr}");
        assert!(stderr.contains("0.1.30"), "{stderr}");
        assert!(old_bin.is_file(), "warning must never delete the binary");

        for flag in ["--quiet", "-q", "--help", "-h", "--json"] {
            let (mut io_q, cap_q) = Io::captured("", base.clone(), env.clone());
            warn_stale_path_binaries(&[flag.into()], &mut io_q);
            assert!(cap_q.stderr.borrow().is_empty(), "{flag} must suppress stderr warning");
        }

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn cached_path_probe_skips_reprobing_when_unchanged_and_invalidates_on_change() {
        use std::os::unix::fs::PermissionsExt;

        let base = temp_root("stale-path-cache");
        let home = base.join("impeccable-home");
        let dir_old = base.join("bin-old");
        let dir_cur = base.join("bin-cur");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&dir_old).unwrap();
        fs::create_dir_all(&dir_cur).unwrap();

        let count_file = base.join("probe-count.txt");
        let old_bin = dir_old.join("impeccable");
        let cur_bin = dir_cur.join("impeccable");
        let script = format!(
            "#!/bin/sh\necho x >> '{}'\necho 'impeccable-engine 0.1.30'\n",
            count_file.display()
        );
        fs::write(&old_bin, &script).unwrap();
        fs::set_permissions(&old_bin, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(&cur_bin, "#!/bin/sh\necho 'impeccable-engine 0.1.48'\n").unwrap();
        fs::set_permissions(&cur_bin, fs::Permissions::from_mode(0o755)).unwrap();

        let path_env = std::env::join_paths([dir_old.as_path(), dir_cur.as_path()])
            .unwrap()
            .to_string_lossy()
            .into_owned();

        // 1. First cached call probes once and writes the cache.
        let first = find_stale_path_binaries_cached_in(&path_env, Some(&cur_bin), "0.1.48", Some(&home));
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].version, "0.1.30");
        assert_eq!(fs::read_to_string(&count_file).unwrap().lines().count(), 1);

        // 2. Second cached call with identical PATH & binary metadata returns cached result without probing.
        let second = find_stale_path_binaries_cached_in(&path_env, Some(&cur_bin), "0.1.48", Some(&home));
        assert_eq!(second, first);
        assert_eq!(
            fs::read_to_string(&count_file).unwrap().lines().count(),
            1,
            "cache hit must not re-spawn probe binary"
        );

        // 3. Updating the binary in place changes size/mtime -> invalidates cache immediately.
        let upgraded = format!(
            "#!/bin/sh\necho x >> '{}'\necho 'impeccable-engine 0.1.48' # upgraded\n",
            count_file.display()
        );
        fs::write(&old_bin, &upgraded).unwrap();
        let third = find_stale_path_binaries_cached_in(&path_env, Some(&cur_bin), "0.1.48", Some(&home));
        assert!(third.is_empty(), "updated binary must invalidate cache immediately: {third:?}");
        assert_eq!(fs::read_to_string(&count_file).unwrap().lines().count(), 2);

        // 4. Symlink planted at stale-path-cache.json is refused on read (O_NOFOLLOW).
        let cache_path = home.join(STALE_PATH_CACHE_FILE);
        let decoy = base.join("decoy-cache.json");
        fs::copy(&cache_path, &decoy).unwrap();
        fs::remove_file(&cache_path).unwrap();
        std::os::unix::fs::symlink(&decoy, &cache_path).unwrap();
        let (fp, _) = collect_path_candidates(&path_env, Some(&cur_bin), "0.1.48");
        assert!(
            read_stale_path_cache(&home, &fp).is_none(),
            "symlinked cache file must be rejected"
        );
        let _ = fs::remove_file(&cache_path);

        // 5. An incomplete scan (timed-out candidate) must NOT be cached as clean.
        let dir_hang = base.join("bin-hang");
        fs::create_dir_all(&dir_hang).unwrap();
        let hang_bin = dir_hang.join("impeccable");
        fs::write(&hang_bin, "#!/bin/sh\nsleep 5\n").unwrap();
        fs::set_permissions(&hang_bin, fs::Permissions::from_mode(0o755)).unwrap();
        let hang_path_env = std::env::join_paths([dir_hang.as_path(), dir_cur.as_path()])
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let res_hang = find_stale_path_binaries_cached_in(&hang_path_env, Some(&cur_bin), "0.1.48", Some(&home));
        assert!(res_hang.is_empty());
        assert!(
            !cache_path.exists(),
            "incomplete/timed-out probe scan must never write stale-path-cache.json"
        );

        let _ = fs::remove_dir_all(&base);
    }
}
