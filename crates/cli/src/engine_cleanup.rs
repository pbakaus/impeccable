//! First-run macOS single-engine consolidation.
//!
//! Multiple unsigned engine copies on a Mac (`~/.impeccable/bin/<old-ver>/`,
//! `~/.impeccable/bin/impeccable`, `~/.impeccable/bin/mcp-engine`,
//! `~/.impeccable/codex-hooks/bin/impeccable`, sibling binaries inside skill
//! dirs, or harness MCP configs pointing at versioned paths) carry distinct
//! ad-hoc code identities, which causes macOS Keychain ACL mismatches and
//! lets timers like Loop's `RunningAgentsWatch` keep invoking older engines
//! even after `npx impeccable@latest` runs from an npm optional dependency.
//!
//! On the first normal command of a macOS release binary (and unconditionally
//! after `install` / `update`), this module:
//! 1. Seeds `<IMPECCABLE_HOME>/bin/<VERSION>/impeccable` + `.verified` from
//!    the running binary so versioned-cache scanners immediately pick it.
//! 2. Removes older `<IMPECCABLE_HOME>/bin/<ver>/` directories (`ver < VERSION`)
//!    and any legacy unversioned `<IMPECCABLE_HOME>/bin/impeccable` file.
//! 3. Refreshes `<IMPECCABLE_HOME>/bin/mcp-engine` + `<IMPECCABLE_HOME>/bin/mcp`
//!    (when present) and `<IMPECCABLE_HOME>/codex-hooks/bin/impeccable` (when
//!    present).
//! 4. Removes stale sibling binaries under installed skill directories and
//!    advances stale `scripts/VERSION` + `scripts/engine-checksums.txt` pins
//!    (`< VERSION`) so old skill launchers never re-download an older engine.
//! 5. Upgrades any harness MCP config pointing at a stale/versioned local
//!    engine path to `<IMPECCABLE_HOME>/bin/mcp`.
//!
//! Every step is best-effort, symlink-safe, and stamped once per version so
//! ordinary runs pay only one `stat()`.

use impeccable_common::Io;
use impeccable_skills::providers::{Sys, PROVIDER_DIRS};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Only release builds touch `~/.impeccable/bin` automatically so local `cargo`
/// development builds and test binaries never overwrite a developer's installed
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
/// release builds so freshly installed or updated skill directories and caches
/// leave only the current engine behind.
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
        let _ = write_atomic(&stamp_path(&home, crate::VERSION), format!("{}\n", crate::VERSION).as_bytes(), 0o600);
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
/// pre-release or path components).
pub(crate) fn parse_plain_semver(raw: &str) -> Option<semver::Version> {
    let trimmed = raw.trim();
    let v = semver::Version::parse(trimmed).ok()?;
    if !v.pre.is_empty() || !v.build.is_empty() {
        return None;
    }
    (format!("{}.{}.{}", v.major, v.minor, v.patch) == trimmed).then_some(v)
}

/// Core consolidation pass, parameterized for deterministic testing.
/// Returns `true` when Step 1 (seeding `<home>/bin/<version>/impeccable` +
/// `.verified`) succeeded, gating whether the per-version stamp is written.
pub(crate) fn consolidate_with_exe(
    io: &Io,
    impeccable_home: &Path,
    current_exe: &Path,
    current_version: &str,
    platform: Option<(&str, &str)>,
) -> bool {
    if !consolidate_files(io, impeccable_home, current_exe, current_version, platform) {
        return false;
    }

    // 5. Upgrade any harness MCP config pointing at a stale/versioned local engine path.
    crate::loop_connect::upgrade_stale_mcp_configs(io, current_exe, current_version);

    true
}

/// Steps 1-4: pure filesystem consolidation (seed current cache, prune older
/// caches, refresh `mcp-engine`/`mcp`/`codex-hooks`, clean stale skill sibling
/// binaries and advance stale `scripts/VERSION` pins).
pub(crate) fn consolidate_files(
    io: &Io,
    impeccable_home: &Path,
    current_exe: &Path,
    current_version: &str,
    platform: Option<(&str, &str)>,
) -> bool {
    let Some(current_ver) = parse_plain_semver(current_version) else {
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

    // 1. Seed `<impeccable_home>/bin/<current_version>/impeccable` + `.verified`.
    let bin_root = impeccable_home.join("bin");
    if is_symlink(impeccable_home) || is_symlink(&bin_root) {
        return false;
    }
    let seeded = seed_current_cache(&bin_root, current_version, exe_name, &exe_bytes, &digest);
    if !seeded {
        return false;
    }

    // 2. Prune older `<impeccable_home>/bin/<old-ver>/` dirs and legacy `<impeccable_home>/bin/impeccable`.
    prune_older_cache_entries(&bin_root, &current_ver, exe_name);

    // 3. Refresh `<impeccable_home>/bin/mcp-engine` + `bin/mcp` (when present)
    //    and `<impeccable_home>/codex-hooks/bin/impeccable` (when present).
    if bin_root.join("mcp-engine").exists() || bin_root.join("mcp").exists() {
        let _ = crate::loop_connect::write_launcher_with_exe(io, current_exe, current_version);
    }
    refresh_existing_copy(
        &impeccable_home.join("codex-hooks").join("bin").join(exe_name),
        &exe_bytes,
    );

    // 4. Clean stale sibling binaries and advance stale `scripts/VERSION` pins
    //    under installed skill directories so launchers never re-download old engines.
    if let Some((os, arch)) = platform {
        let asset = format!("impeccable-{os}-{arch}{}", if os == "windows" { ".exe" } else { "" });
        for skill_dir in discover_skill_dirs(io) {
            consolidate_skill_dir(&skill_dir, &current_ver, current_version, os, arch, &asset, &digest);
        }
    }

    true
}

fn seed_current_cache(
    bin_root: &Path,
    version: &str,
    exe_name: &str,
    exe_bytes: &[u8],
    digest: &str,
) -> bool {
    let ver_dir = bin_root.join(version);
    if is_symlink(&ver_dir) {
        return false;
    }
    if fs::create_dir_all(&ver_dir).is_err() {
        return false;
    }
    let cached = ver_dir.join(exe_name);
    let stamp = ver_dir.join(format!("{exe_name}.verified"));
    if is_symlink(&cached) || is_symlink(&stamp) {
        return false;
    }
    let want_stamp = format!("{digest} {}\n", exe_bytes.len());
    if verified_current(&cached, &stamp, digest, exe_bytes.len()) {
        return true;
    }
    if write_atomic(&cached, exe_bytes, 0o755).is_err() {
        return false;
    }
    write_atomic(&stamp, want_stamp.as_bytes(), 0o644).is_ok()
}

fn verified_current(cached: &Path, stamp: &Path, expected_digest: &str, expected_len: usize) -> bool {
    let (Ok(bin_meta), Ok(stamp_meta)) = (fs::symlink_metadata(cached), fs::symlink_metadata(stamp)) else {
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

fn prune_older_cache_entries(bin_root: &Path, current_ver: &semver::Version, exe_name: &str) {
    let legacy = bin_root.join(exe_name);
    if let Ok(meta) = fs::symlink_metadata(&legacy) {
        if meta.file_type().is_file() {
            let _ = fs::remove_file(&legacy);
        }
    }
    let Ok(entries) = fs::read_dir(bin_root) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        // Never follow symlinks when deleting directories.
        if !ft.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if let Some(v) = parse_plain_semver(name) {
            if v < *current_ver {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

fn refresh_existing_copy(path: &Path, exe_bytes: &[u8]) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if !meta.file_type().is_file() {
        return;
    }
    if fs::read(path).is_ok_and(|b| b == exe_bytes) {
        return;
    }
    let _ = write_atomic(path, exe_bytes, 0o755);
}

fn discover_skill_dirs(io: &Io) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |p: PathBuf| {
        if p.is_dir() && seen.insert(p.clone()) {
            out.push(p);
        }
    };
    if let Some(dir) = io.env.get("IMPECCABLE_SKILL_DIR").filter(|s| !s.is_empty()) {
        push(PathBuf::from(dir));
    }
    // Isolated IMPECCABLE_HOME: never touch real HOME skill dirs.
    if crate::install_sign_in::own_home(&io.env) {
        return out;
    }
    let sys = Sys::new(io.env.clone(), io.cwd.to_string_lossy().into_owned());
    if !sys.home.is_empty() {
        for provider in PROVIDER_DIRS {
            for skills_dir in sys.provider_skills_dir_candidates(&sys.home, provider, None) {
                push(PathBuf::from(&skills_dir).join("impeccable"));
            }
        }
        // Also check Codex's direct `~/.codex/skills/impeccable` and `$CODEX_HOME/skills/impeccable`.
        push(PathBuf::from(&sys.home).join(".codex").join("skills").join("impeccable"));
        if let Some(codex_home) = io.env.get("CODEX_HOME").filter(|s| !s.is_empty()) {
            push(PathBuf::from(codex_home).join("skills").join("impeccable"));
        }
    }
    let project = sys.find_project_root();
    if !project.is_empty() && !sys.is_home_dir(&project) {
        for provider in PROVIDER_DIRS {
            for skills_dir in sys.provider_skills_dir_candidates(&project, provider, None) {
                push(PathBuf::from(&skills_dir).join("impeccable"));
            }
        }
    }
    out
}

fn consolidate_skill_dir(
    skill_dir: &Path,
    current_ver: &semver::Version,
    current_version: &str,
    os: &str,
    arch: &str,
    asset: &str,
    digest: &str,
) {
    let scripts_dir = skill_dir.join("scripts");
    if !scripts_dir.is_dir() || is_symlink(&scripts_dir) {
        return;
    }
    let version_file = scripts_dir.join("VERSION");
    let pinned_ver = fs::symlink_metadata(&version_file)
        .ok()
        .filter(|m| m.file_type().is_file())
        .and_then(|_| fs::read_to_string(&version_file).ok())
        .and_then(|s| parse_plain_semver(&s));

    // Only touch skill dirs pinned to an older engine version (or unpinned).
    if pinned_ver.as_ref().is_some_and(|v| v > current_ver) {
        return;
    }

    // Remove any stale sibling binary under `scripts/bin/<os>-<arch>/impeccable[.exe]`.
    let exe_name = if os == "windows" { "impeccable.exe" } else { "impeccable" };
    let sibling = scripts_dir.join("bin").join(format!("{os}-{arch}")).join(exe_name);
    if let Ok(meta) = fs::symlink_metadata(&sibling) {
        if meta.file_type().is_file() && pinned_ver.as_ref().is_none_or(|v| v < current_ver) {
            let _ = fs::remove_file(&sibling);
        }
    }

    // Advance stale `scripts/VERSION` + `scripts/engine-checksums.txt` so the
    // launcher resolves directly to `<IMPECCABLE_HOME>/bin/<current_version>/impeccable`
    // and never re-downloads an older engine from GitHub.
    if pinned_ver.as_ref().is_some_and(|v| v < current_ver) {
        let manifest = scripts_dir.join("engine-checksums.txt");
        if ensure_manifest_entry(&manifest, current_version, asset, digest) {
            let _ = write_atomic(&version_file, format!("{current_version}\n").as_bytes(), 0o644);
        }
    }
}

fn ensure_manifest_entry(manifest: &Path, version: &str, asset: &str, digest: &str) -> bool {
    if is_symlink(manifest) {
        return false;
    }
    let existing = match fs::read_to_string(manifest) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return false,
    };
    let already_has = existing.lines().any(|line| {
        let mut f = line.split_whitespace();
        matches!((f.next(), f.next(), f.next()), (Some(v), Some(a), Some(sum)) if v == version && a == asset && sum.eq_ignore_ascii_case(digest))
    });
    if already_has {
        return true;
    }
    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(&format!("{version} {asset} {digest}\n"));
    write_atomic(manifest, updated.as_bytes(), 0o644).is_ok()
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
    fn consolidates_all_older_engine_copies_and_preserves_newer_ones() {
        let base = temp_root("full");
        let home = base.join("home");
        let imp_home = home.join(".impeccable");
        let bin = imp_home.join("bin");
        fs::create_dir_all(bin.join("0.1.36")).unwrap();
        fs::create_dir_all(bin.join("0.1.41")).unwrap();
        fs::create_dir_all(bin.join("0.1.42")).unwrap();
        fs::create_dir_all(bin.join("0.2.0")).unwrap();
        fs::create_dir_all(bin.join("custom-folder")).unwrap();
        fs::write(bin.join("0.1.36/impeccable"), b"old-36").unwrap();
        fs::write(bin.join("0.1.41/impeccable"), b"old-41").unwrap();
        fs::write(bin.join("0.1.42/impeccable"), b"old-42").unwrap();
        fs::write(bin.join("0.2.0/impeccable"), b"newer-20").unwrap();
        fs::write(bin.join("impeccable"), b"legacy-home-bin").unwrap();
        fs::write(bin.join("mcp-engine"), b"old-mcp-engine").unwrap();
        let codex_hooks_bin = imp_home.join("codex-hooks/bin/impeccable");
        fs::create_dir_all(codex_hooks_bin.parent().unwrap()).unwrap();
        fs::write(&codex_hooks_bin, b"old-codex-hooks").unwrap();

        // Stale installed skill dir with sibling binary and old VERSION pin.
        let skill = home.join(".claude/skills/impeccable");
        let sibling = skill.join("scripts/bin/darwin-arm64/impeccable");
        fs::create_dir_all(sibling.parent().unwrap()).unwrap();
        fs::write(&sibling, b"old-sibling").unwrap();
        fs::write(skill.join("scripts/VERSION"), "0.1.41\n").unwrap();
        fs::write(skill.join("scripts/engine-checksums.txt"), "0.1.41 impeccable-darwin-arm64 deadbeef\n").unwrap();

        // Fake current 0.1.45 release binary sitting in an npx cache outside ~/.impeccable.
        let fake_exe = base.join("npx-cache/impeccable");
        fs::create_dir_all(fake_exe.parent().unwrap()).unwrap();
        let new_bytes = b"engine-0.1.45-bytes";
        fs::write(&fake_exe, new_bytes).unwrap();

        let env = HashMap::from([
            ("HOME".into(), home.display().to_string()),
            ("USERPROFILE".into(), home.display().to_string()),
        ]);
        let (io, _) = Io::captured("", base.clone(), env);

        assert!(consolidate_files(&io, &imp_home, &fake_exe, "0.1.45", Some(("darwin", "arm64"))));

        // Step 1: 0.1.45 seeded + verified stamp valid.
        let seeded = bin.join("0.1.45/impeccable");
        assert_eq!(fs::read(&seeded).unwrap(), new_bytes);
        let expected_digest = sha256_hex(new_bytes);
        assert_eq!(
            fs::read_to_string(bin.join("0.1.45/impeccable.verified")).unwrap(),
            format!("{expected_digest} {}\n", new_bytes.len())
        );

        // Step 2: older semver dirs & legacy bin/impeccable removed; newer & custom untouched.
        assert!(!bin.join("0.1.36").exists());
        assert!(!bin.join("0.1.41").exists());
        assert!(!bin.join("0.1.42").exists());
        assert!(!bin.join("impeccable").exists());
        assert!(bin.join("0.2.0/impeccable").is_file());
        assert!(bin.join("custom-folder").is_dir());

        // Step 3: mcp-engine & codex-hooks bin refreshed to 0.1.45 bytes.
        assert_eq!(fs::read(bin.join("mcp-engine")).unwrap(), new_bytes);
        assert!(bin.join("mcp").is_file());
        assert_eq!(fs::read(&codex_hooks_bin).unwrap(), new_bytes);

        // Step 4: stale sibling removed, VERSION + engine-checksums.txt updated to 0.1.45.
        assert!(!sibling.exists());
        assert_eq!(fs::read_to_string(skill.join("scripts/VERSION")).unwrap().trim(), "0.1.45");
        let manifest = fs::read_to_string(skill.join("scripts/engine-checksums.txt")).unwrap();
        assert!(manifest.contains(&format!("0.1.45 impeccable-darwin-arm64 {expected_digest}")));

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_never_followed_during_pruning_or_skill_cleanup() {
        use std::os::unix::fs::symlink;
        let base = temp_root("symlink");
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
        fs::write(&fake_exe, b"engine-0.1.45").unwrap();
        let env = HashMap::from([
            ("HOME".into(), home.display().to_string()),
            ("IMPECCABLE_HOME".into(), imp_home.display().to_string()),
        ]);
        let (io, _) = Io::captured("", base.clone(), env);

        assert!(consolidate_files(&io, &imp_home, &fake_exe, "0.1.45", Some(("darwin", "arm64"))));
        assert!(victim_dir.join("keep").is_file(), "symlinked dir target must never be deleted");
        assert!(victim_file.is_file(), "symlinked file target must never be deleted");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn isolated_impeccable_home_never_touches_real_home_skills() {
        let base = temp_root("isolated");
        let home = base.join("home");
        let custom_imp = base.join("custom-impeccable");
        let skill = home.join(".claude/skills/impeccable");
        fs::create_dir_all(skill.join("scripts")).unwrap();
        fs::write(skill.join("scripts/VERSION"), "0.1.41\n").unwrap();
        let fake_exe = base.join("exe");
        fs::write(&fake_exe, b"engine-0.1.45").unwrap();
        let env = HashMap::from([
            ("HOME".into(), home.display().to_string()),
            ("IMPECCABLE_HOME".into(), custom_imp.display().to_string()),
        ]);
        let (io, _) = Io::captured("", base.clone(), env);

        assert!(consolidate_files(&io, &custom_imp, &fake_exe, "0.1.45", Some(("darwin", "arm64"))));
        assert_eq!(fs::read_to_string(skill.join("scripts/VERSION")).unwrap().trim(), "0.1.41");
        let exe_name = if cfg!(windows) { "impeccable.exe" } else { "impeccable" };
        assert!(custom_imp.join("bin/0.1.45").join(exe_name).is_file());

        let _ = fs::remove_dir_all(&base);
    }
}
