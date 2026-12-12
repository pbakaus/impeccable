//! First-run macOS single-engine consolidation under `~/.impeccable`.
//!
//! Touches ONLY files we own under `<IMPECCABLE_HOME>` (never rewrites any
//! harness MCP config, never touches project or user skill directories).
//!
//! Under a cross-version OS lock (`<IMPECCABLE_HOME>/bin/.consolidate.lock`):
//! 1. Verifies `<IMPECCABLE_HOME>/bin/<VERSION>/impeccable` + `.verified` is
//!    present, seeding it from the running binary only when its SHA-256
//!    matches a committed `engine-checksums.txt` manifest (or keeping an
//!    already-verified cache entry written by `cli/bin/cli.js` / `update`).
//! 2. Monotonically refreshes `<IMPECCABLE_HOME>/bin/mcp-engine` + `bin/mcp`
//!    (when present) and `<IMPECCABLE_HOME>/codex-hooks/bin/impeccable`
//!    (when present), never downgrading a newer version.
//! 3. After Step 1 succeeds, prunes older managed `<IMPECCABLE_HOME>/bin/<ver>/`
//!    directories (`ver < VERSION`) and older `<IMPECCABLE_HOME>/bin/impeccable`,
//!    skipping any version still referenced in any harness MCP config (read-only
//!    check) or containing unrelated files.

use impeccable_common::Io;
use impeccable_skills::providers::{Sys, PROVIDER_DIRS};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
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
/// hooks, probes, help/version, long-lived stdio MCP servers, detached workers,
/// and `agents running` (polled every 30s by Loop).
pub(crate) fn should_trigger(verb: &str, rest: &[String]) -> bool {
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
            | "uploads"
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
/// release builds.
pub(crate) fn consolidate_force(io: &Io) {
    if !enabled(io) {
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

/// Probe an engine binary's reported version using the `engine-probe`
/// handshake (`impeccable-engine <semver>`), with a bounded 2s timeout.
pub(crate) fn probe_engine_version(path: &Path) -> Option<semver::Version> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    let mut cmd = Command::new(path);
    cmd.arg("engine-probe")
        .env("IMPECCABLE_LAUNCHER_PROBE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().ok()?;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let out = child.wait_with_output().ok()?;
                let text = String::from_utf8_lossy(&out.stdout);
                let ver = text.trim().strip_prefix("impeccable-engine ")?;
                return semver::Version::parse(ver.trim()).ok();
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Core consolidation pass, touching ONLY `<impeccable_home>/`.
/// Returns `true` when the current engine is verified in cache and no
/// referenced older binaries were left behind.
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

    // Read current executable bytes ONCE before any pruning so running from
    // legacy `bin/impeccable` keeps bytes intact in memory.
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
    let cache_ready = ensure_verified_current_cache(
        impeccable_home,
        &bin_root,
        current_version,
        exe_name,
        &exe_bytes,
        &digest,
        trusted_digest.as_deref(),
    );
    if !cache_ready {
        return false;
    }

    // 2. Monotonically refresh `bin/mcp-engine` + `bin/mcp` (when present) and
    //    `codex-hooks/bin/impeccable` (when present). Never downgrade a newer binary.
    if bin_root.join("mcp-engine").exists() || bin_root.join("mcp").exists() {
        let _ = crate::loop_connect::write_launcher_with_bytes(io, &exe_bytes, current_version, true);
    }
    let codex_hooks_bin = impeccable_home
        .join("codex-hooks")
        .join("bin")
        .join(exe_name);
    if !has_symlink_ancestor(impeccable_home, &codex_hooks_bin) {
        refresh_existing_copy_monotonic(&codex_hooks_bin, &exe_bytes, &current_ver);
    }

    // 3. Read-only check of existing harness MCP configs so we never delete an
    //    older binary that any config still points to.
    let refs = crate::loop_connect::referenced_bin_versions(io, impeccable_home);

    // 4. Prune older managed `<bin_root>/<old-ver>/` directories and older
    //    `<bin_root>/impeccable` ONLY after Step 1 succeeded and ONLY when
    //    unreferenced.
    if !refs.unreadable_config {
        prune_older_cache_entries(
            impeccable_home,
            &bin_root,
            &current_ver,
            exe_name,
            &refs.versions,
            refs.legacy_bin,
        );
    }

    !refs.unreadable_config && refs.versions.is_empty() && !refs.legacy_bin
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

/// Only delete a semver directory if it holds strictly our managed engine cache
/// layout (`impeccable[.exe]` plus optional `.verified` / `.part.*` files) and
/// no unrelated user files or subdirectories.
fn is_managed_engine_dir(dir: &Path, exe_name: &str) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let verified_name = format!("{exe_name}.verified");
    let part_prefix = format!(".{exe_name}.part.");
    let alt_part_prefix = format!("{exe_name}.part.");
    let mut saw_exe = false;
    for entry in entries {
        let Ok(entry) = entry else {
            return false;
        };
        let Ok(ft) = entry.file_type() else {
            return false;
        };
        if !ft.is_file() {
            return false;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            return false;
        };
        if name == exe_name {
            saw_exe = true;
        } else if name == verified_name
            || name.starts_with(&part_prefix)
            || name.starts_with(&alt_part_prefix)
        {
            continue;
        } else {
            return false;
        }
    }
    saw_exe
}

fn prune_older_cache_entries(
    impeccable_home: &Path,
    bin_root: &Path,
    current_ver: &semver::Version,
    exe_name: &str,
    referenced_versions: &HashSet<String>,
    legacy_bin_referenced: bool,
) {
    if !legacy_bin_referenced {
        let legacy = bin_root.join(exe_name);
        if !has_symlink_ancestor(impeccable_home, &legacy) {
            if let Ok(meta) = fs::symlink_metadata(&legacy) {
                if meta.file_type().is_file()
                    && probe_engine_version(&legacy).is_some_and(|v| v < *current_ver)
                {
                    let _ = fs::remove_file(&legacy);
                }
            }
        }
    }
    let Ok(entries) = fs::read_dir(bin_root) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if referenced_versions.contains(name) {
            continue;
        }
        if let Some(v) = parse_plain_semver(name) {
            let path = entry.path();
            if v < *current_ver
                && !has_symlink_ancestor(impeccable_home, &path)
                && is_managed_engine_dir(&path, exe_name)
            {
                let _ = fs::remove_dir_all(&path);
            }
        }
    }
}

fn refresh_existing_copy_monotonic(path: &Path, exe_bytes: &[u8], current_ver: &semver::Version) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if !meta.file_type().is_file() {
        return;
    }
    if probe_engine_version(path).is_some_and(|existing| existing >= *current_ver) {
        return;
    }
    if fs::read(path).is_ok_and(|b| b == exe_bytes) {
        return;
    }
    let _ = write_atomic(path, exe_bytes, 0o755);
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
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
    fn trigger_excludes_agents_running_and_hooks_and_workers() {
        assert!(!should_trigger("agents", &["running".into(), "--json".into()]));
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
    fn consolidates_owned_impeccable_bins_without_touching_configs_or_skills() {
        let base = temp_root("owned-only");
        let home = base.join("home");
        let imp_home = home.join(".impeccable");
        let bin = imp_home.join("bin");

        fs::create_dir_all(bin.join("0.1.36")).unwrap();
        fs::create_dir_all(bin.join("0.1.41")).unwrap();
        fs::create_dir_all(bin.join("0.1.40")).unwrap();
        fs::create_dir_all(bin.join("0.2.0")).unwrap();
        fs::write(bin.join("0.1.36/impeccable"), b"old-36").unwrap();
        fs::write(bin.join("0.1.41/impeccable"), b"old-41").unwrap();
        fs::write(bin.join("0.1.40/impeccable"), b"old-40").unwrap();
        fs::write(bin.join("0.1.40/notes.txt"), b"user-file").unwrap();
        fs::write(bin.join("0.2.0/impeccable"), b"newer-20").unwrap();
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

        // Skill files must NEVER be edited or deleted by consolidation.
        let skill = home.join(".claude/skills/impeccable");
        fs::create_dir_all(skill.join("scripts")).unwrap();
        fs::write(skill.join("scripts/VERSION"), "0.1.41\n").unwrap();
        fs::write(skill.join("scripts/engine-checksums.txt"), "keep-me\n").unwrap();

        let env = HashMap::from([
            ("HOME".into(), home.display().to_string()),
            ("USERPROFILE".into(), home.display().to_string()),
            ("IMPECCABLE_ENGINE_MANIFEST".into(), manifest_path.display().to_string()),
        ]);
        let (io, _) = Io::captured("", base.clone(), env);

        assert!(consolidate_with_exe(&io, &imp_home, &fake_exe, "0.1.45", Some(("darwin", "arm64"))));

        assert_eq!(fs::read(bin.join("0.1.45/impeccable")).unwrap(), new_bytes);
        assert_eq!(
            fs::read_to_string(bin.join("0.1.45/impeccable.verified")).unwrap(),
            format!("{expected_digest} {}\n", new_bytes.len())
        );
        assert!(!bin.join("0.1.36").exists());
        assert!(!bin.join("0.1.41").exists());
        assert!(!bin.join("impeccable").exists());
        assert!(bin.join("0.1.40/notes.txt").is_file(), "non-managed semver dir preserved");
        assert!(bin.join("0.2.0/impeccable").is_file(), "newer version dir preserved");
        assert_eq!(fs::read(bin.join("mcp-engine")).unwrap(), new_bytes);
        assert_eq!(fs::read(&codex_hooks_bin).unwrap(), new_bytes);
        assert_eq!(fs::read_to_string(skill.join("scripts/VERSION")).unwrap(), "0.1.41\n");
        assert_eq!(fs::read_to_string(skill.join("scripts/engine-checksums.txt")).unwrap(), "keep-me\n");

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn referenced_mcp_version_is_never_pruned_and_mcp_config_is_never_rewritten() {
        let base = temp_root("referenced");
        let home = base.join("home");
        let imp_home = home.join(".impeccable");
        let bin = imp_home.join("bin");
        fs::create_dir_all(bin.join("0.1.36")).unwrap();
        fs::create_dir_all(bin.join("0.1.41")).unwrap();
        fs::write(bin.join("0.1.36/impeccable"), b"old-36").unwrap();
        fs::write(bin.join("0.1.41/impeccable"), b"old-41").unwrap();

        let fake_exe = base.join("exe");
        let new_bytes = write_probe_script(&fake_exe, "0.1.45");
        let manifest = base.join("engine-checksums.txt");
        fs::write(
            &manifest,
            format!("0.1.45 impeccable-darwin-arm64 {}\n", sha256_hex(&new_bytes)),
        )
        .unwrap();

        let codex_cfg = home.join(".codex/config.toml");
        fs::create_dir_all(codex_cfg.parent().unwrap()).unwrap();
        let original_toml = format!(
            "[mcp_servers.impeccable]\ncommand = \"{}\"\nargs = [\"mcp\"]\nstartup_timeout_sec = 45\n",
            bin.join("0.1.36/impeccable").display()
        );
        fs::write(&codex_cfg, &original_toml).unwrap();

        let env = HashMap::from([
            ("HOME".into(), home.display().to_string()),
            ("IMPECCABLE_ENGINE_MANIFEST".into(), manifest.display().to_string()),
        ]);
        let (io, _) = Io::captured("", base.clone(), env);

        assert!(!consolidate_with_exe(&io, &imp_home, &fake_exe, "0.1.45", Some(("darwin", "arm64"))));
        assert_eq!(fs::read_to_string(&codex_cfg).unwrap(), original_toml, "MCP config must never be rewritten");
        assert!(bin.join("0.1.36/impeccable").is_file(), "referenced version must not be pruned");
        assert!(!bin.join("0.1.41").exists(), "unreferenced older version is pruned");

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
    fn refuses_without_trusted_manifest_and_never_follows_symlinks() {
        use std::os::unix::fs::symlink;
        let base = temp_root("trust-and-symlink");
        let home = base.join("home");
        let imp_home = home.join(".impeccable");
        let bin = imp_home.join("bin");
        let victim_dir = base.join("victim-dir");
        let victim_file = base.join("victim-file");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&victim_dir).unwrap();
        fs::write(victim_dir.join("keep"), b"precious").unwrap();
        fs::write(&victim_file, b"precious-file").unwrap();
        symlink(&victim_dir, bin.join("0.1.36")).unwrap();
        symlink(&victim_file, bin.join("impeccable")).unwrap();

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

        assert!(consolidate_with_exe(&io, &imp_home, &fake_exe, "0.1.45", Some(("darwin", "arm64"))));
        assert!(victim_dir.join("keep").is_file(), "symlinked dir target must never be deleted");
        assert!(victim_file.is_file(), "symlinked file target must never be deleted");

        let _ = fs::remove_dir_all(&base);
    }
}
