//! Find an installed Chromium-based browser. The JS engine launches
//! puppeteer's bundled Chrome (on Windows the system `channel: 'chrome'`
//! first, then bundled); the binary downloads nothing, so it discovers an
//! installed browser instead. Order:
//!
//! 1. `IMPECCABLE_BROWSER` (explicit override)
//! 2. `PUPPETEER_EXECUTABLE_PATH` (what puppeteer honors)
//! 3. `CHROME_PATH` (chrome-launcher convention)
//! 4. Cached Chrome for Testing (`~/.cache/puppeteer/chrome/<platform>-<newest>/...`,
//!    or `$PUPPETEER_CACHE_DIR/chrome/...`), newest numeric version first. On macOS
//!    this avoids launching `/Applications/Google Chrome.app` (which shares the
//!    user's bundle ID and triggers expensive code-sign clones under WindowServer).
//! 5. Per-OS standard locations: Google Chrome, Chromium, Microsoft Edge,
//!    Brave (macOS `/Applications` and `~/Applications` bundles; Linux
//!    binaries on `PATH`; Windows Program Files / LOCALAPPDATA paths).
//! 6. Cached Playwright `chrome-headless-shell` (`$PLAYWRIGHT_BROWSERS_PATH` or
//!    the OS Playwright cache, newest numeric revision first). Inside a macOS
//!    Seatbelt sandbox (`sandbox-exec`), full `.app` bundles abort on Crashpad /
//!    `ProcessSingleton`, so Playwright's `chrome-headless-shell` is preferred
//!    ahead of Chrome for Testing and system bundles (explicit env overrides
//!    still win).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Env keys consulted, in order.
pub const ENV_KEYS: [&str; 3] = [
    "IMPECCABLE_BROWSER",
    "PUPPETEER_EXECUTABLE_PATH",
    "CHROME_PATH",
];

/// Message when nothing is found (rendered by detect as `Error: ${message}`).
pub const NOT_FOUND_MESSAGE: &str = "No Chrome, Chromium, Edge, or Brave installation found for URL scanning. Install Google Chrome, or point IMPECCABLE_BROWSER at a Chromium-based browser executable.";

/// One `@puppeteer/browsers` Chrome for Testing platform directory prefix and
/// the relative executable path inside that version directory.
#[derive(Debug, Clone, Copy)]
struct CftSpec {
    prefix: &'static str,
    rel_exe: &'static str,
}

const CFT_MAC_ARM: CftSpec = CftSpec {
    prefix: "mac_arm-",
    rel_exe: "chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing",
};
const CFT_MAC_X64: CftSpec = CftSpec {
    prefix: "mac-",
    rel_exe: "chrome-mac-x64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing",
};
const CFT_LINUX_X64: CftSpec = CftSpec {
    prefix: "linux-",
    rel_exe: "chrome-linux64/chrome",
};
const CFT_LINUX_ARM: CftSpec = CftSpec {
    prefix: "linux_arm-",
    rel_exe: "chrome-linux-arm64/chrome",
};
const CFT_WIN64: CftSpec = CftSpec {
    prefix: "win64-",
    rel_exe: r"chrome-win64\chrome.exe",
};
const CFT_WIN32: CftSpec = CftSpec {
    prefix: "win32-",
    rel_exe: r"chrome-win32\chrome.exe",
};

/// Locate a browser executable, honoring env overrides then standard paths.
/// An env override that names a missing file is reported instead of being
/// silently skipped (mirrors puppeteer's `Browser was not found at the
/// configured executablePath (...)`).
pub fn find_browser(env: &HashMap<String, String>) -> Result<PathBuf, String> {
    for key in ENV_KEYS {
        if let Some(raw) = env.get(key) {
            let raw = raw.trim();
            if raw.is_empty() {
                continue;
            }
            let path = PathBuf::from(raw);
            if is_executable_file(&path) {
                return Ok(path);
            }
            return Err(format!(
                "Browser was not found at the configured executablePath ({raw}) from {key}"
            ));
        }
    }
    for candidate in standard_candidates(env) {
        if is_executable_file(&candidate) {
            return Ok(candidate);
        }
    }
    Err(NOT_FOUND_MESSAGE.to_string())
}

fn is_executable_file(path: &Path) -> bool {
    match std::fs::metadata(path) {
        Ok(m) => m.is_file(),
        Err(_) => false,
    }
}

fn env_lookup<'a>(env: &'a HashMap<String, String>, name: &str) -> Option<&'a str> {
    if cfg!(target_os = "windows") {
        env.iter()
            .find(|(k, v)| k.eq_ignore_ascii_case(name) && !v.trim().is_empty())
            .map(|(_, v)| v.trim())
    } else {
        env.get(name).map(|v| v.trim()).filter(|v| !v.is_empty())
    }
}

fn home_dir(env: &HashMap<String, String>) -> Option<PathBuf> {
    if cfg!(target_os = "windows") {
        env_lookup(env, "USERPROFILE")
            .or_else(|| env_lookup(env, "HOME"))
            .map(PathBuf::from)
    } else {
        env_lookup(env, "HOME")
            .or_else(|| env_lookup(env, "USERPROFILE"))
            .map(PathBuf::from)
    }
}

/// Parses a 4-component numeric Chrome version suffix (`158.0.8127.88`).
fn parse_chrome_version(suffix: &str) -> Option<[u64; 4]> {
    let mut parts = suffix.split('.');
    let mut out = [0u64; 4];
    for slot in &mut out {
        let seg = parts.next()?;
        if seg.is_empty() || !seg.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *slot = seg.parse::<u64>().ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(out)
}

/// Filters `names` to `<prefix><v0>.<v1>.<v2>.<v3>` entries and sorts them
/// newest-first by numeric Chrome version (matching `scripts/find-chrome.mjs`).
fn cached_versions(names: &[String], prefix: &str) -> Vec<String> {
    let mut matched: Vec<([u64; 4], &str)> = names
        .iter()
        .filter_map(|name| {
            let suffix = name.strip_prefix(prefix)?;
            let ver = parse_chrome_version(suffix)?;
            Some((ver, name.as_str()))
        })
        .collect();
    matched.sort_by(|(av, an), (bv, bn)| bv.cmp(av).then_with(|| bn.cmp(an)));
    matched.into_iter().map(|(_, n)| n.to_string()).collect()
}

fn cft_candidates_in(chrome_cache_dir: &Path, specs: &[CftSpec]) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(chrome_cache_dir) else {
        return Vec::new();
    };
    let names: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    let mut out = Vec::new();
    for spec in specs {
        for dir_name in cached_versions(&names, spec.prefix) {
            out.push(chrome_cache_dir.join(dir_name).join(spec.rel_exe));
        }
    }
    out
}

fn cft_specs_for(os: &str, arch: &str) -> &'static [CftSpec] {
    match (os, arch) {
        ("macos", "aarch64") => &[CFT_MAC_ARM],
        ("macos", _) => &[CFT_MAC_X64],
        ("windows", _) => &[CFT_WIN64, CFT_WIN32],
        (_, "aarch64") => &[CFT_LINUX_ARM],
        _ => &[CFT_LINUX_X64],
    }
}

fn host_cft_specs() -> &'static [CftSpec] {
    cft_specs_for(std::env::consts::OS, std::env::consts::ARCH)
}

fn puppeteer_chrome_cache_dirs(env: &HashMap<String, String>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(override_dir) = env_lookup(env, "PUPPETEER_CACHE_DIR") {
        dirs.push(Path::new(override_dir).join("chrome"));
    }
    if let Some(home) = home_dir(env) {
        let default_dir = home.join(".cache").join("puppeteer").join("chrome");
        if !dirs.contains(&default_dir) {
            dirs.push(default_dir);
        }
    }
    dirs
}

/// Returns `true` when the current process is already confined by a macOS
/// Seatbelt sandbox (`sandbox-exec`, Claude Code, Codex, etc.), queried
/// directly from the kernel (`sandbox_check`). Fails closed to `false` on
/// errors and on non-macOS platforms.
#[cfg(target_os = "macos")]
pub fn in_macos_seatbelt() -> bool {
    const SANDBOX_FILTER_NONE: libc::c_int = 0;
    extern "C" {
        fn sandbox_check(
            pid: libc::pid_t,
            operation: *const libc::c_char,
            filter: libc::c_int,
            ...
        ) -> libc::c_int;
    }
    // SAFETY: `sandbox_check(getpid(), NULL, SANDBOX_FILTER_NONE)` is a
    // read-only libSystem query returning 1 when sandboxed, 0 when not, and
    // -1 on error.
    unsafe { sandbox_check(libc::getpid(), std::ptr::null(), SANDBOX_FILTER_NONE) == 1 }
}

#[cfg(not(target_os = "macos"))]
pub fn in_macos_seatbelt() -> bool {
    false
}

/// Playwright `chromium_headless_shell-<rev>` relative executable paths per OS/arch.
fn playwright_headless_shell_rel_exes_for(os: &str, arch: &str) -> &'static [&'static str] {
    match (os, arch) {
        ("macos", "aarch64") => &["chrome-headless-shell-mac-arm64/chrome-headless-shell"],
        ("macos", _) => &["chrome-headless-shell-mac-x64/chrome-headless-shell"],
        ("windows", _) => &[
            r"chrome-headless-shell-win64\chrome-headless-shell.exe",
            r"chrome-headless-shell-win32\chrome-headless-shell.exe",
        ],
        (_, "aarch64") => &["chrome-headless-shell-linux-arm64/chrome-headless-shell"],
        _ => &["chrome-headless-shell-linux64/chrome-headless-shell"],
    }
}

fn host_playwright_rel_exes() -> &'static [&'static str] {
    playwright_headless_shell_rel_exes_for(std::env::consts::OS, std::env::consts::ARCH)
}

fn playwright_revision_dirs(names: &[String]) -> Vec<String> {
    const PREFIX: &str = "chromium_headless_shell-";
    let mut matched: Vec<(u64, &str)> = names
        .iter()
        .filter_map(|name| {
            let suffix = name.strip_prefix(PREFIX)?;
            if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let rev = suffix.parse::<u64>().ok()?;
            Some((rev, name.as_str()))
        })
        .collect();
    matched.sort_by(|(av, an), (bv, bn)| bv.cmp(av).then_with(|| bn.cmp(an)));
    matched.into_iter().map(|(_, n)| n.to_string()).collect()
}

fn playwright_candidates_in(cache_dir: &Path, rel_exes: &[&str]) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return Vec::new();
    };
    let names: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    let mut out = Vec::new();
    for dir_name in playwright_revision_dirs(&names) {
        for rel in rel_exes {
            out.push(cache_dir.join(&dir_name).join(rel));
        }
    }
    out
}

fn playwright_cache_dirs(env: &HashMap<String, String>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(override_dir) = env_lookup(env, "PLAYWRIGHT_BROWSERS_PATH") {
        // Playwright treats "0" as a sentinel for package-local browsers, not a path.
        if override_dir != "0" {
            dirs.push(PathBuf::from(override_dir));
        }
    }
    let default_dir = if cfg!(target_os = "macos") {
        home_dir(env).map(|h| h.join("Library").join("Caches").join("ms-playwright"))
    } else if cfg!(target_os = "windows") {
        env_lookup(env, "LOCALAPPDATA")
            .map(|d| Path::new(d).join("ms-playwright"))
            .or_else(|| {
                home_dir(env).map(|h| h.join("AppData").join("Local").join("ms-playwright"))
            })
    } else {
        env_lookup(env, "XDG_CACHE_HOME")
            .map(|d| Path::new(d).join("ms-playwright"))
            .or_else(|| home_dir(env).map(|h| h.join(".cache").join("ms-playwright")))
    };
    if let Some(dir) = default_dir {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// The per-OS candidate list, in priority order: cached Chrome for Testing
/// (newest version first), then system Chrome, Chromium, Edge, Brave, then
/// Playwright's cached `chrome-headless-shell`. Inside a macOS Seatbelt
/// sandbox, Playwright's `chrome-headless-shell` is tried first because full
/// Chrome `.app` bundles abort under Seatbelt.
pub fn standard_candidates(env: &HashMap<String, String>) -> Vec<PathBuf> {
    standard_candidates_with(env, in_macos_seatbelt())
}

fn standard_candidates_with(env: &HashMap<String, String>, prefer_headless_shell: bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut pw = Vec::new();
    let pw_rels = host_playwright_rel_exes();
    for cache_dir in playwright_cache_dirs(env) {
        pw.extend(playwright_candidates_in(&cache_dir, pw_rels));
    }
    if prefer_headless_shell {
        out.extend(pw.iter().cloned());
    }
    let specs = host_cft_specs();
    for cache_dir in puppeteer_chrome_cache_dirs(env) {
        out.extend(cft_candidates_in(&cache_dir, specs));
    }
    if cfg!(target_os = "macos") {
        let bundles = [
            "Google Chrome.app/Contents/MacOS/Google Chrome",
            "Google Chrome Canary.app/Contents/MacOS/Google Chrome Canary",
            "Chromium.app/Contents/MacOS/Chromium",
            "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "Brave Browser.app/Contents/MacOS/Brave Browser",
        ];
        let mut roots = vec![PathBuf::from("/Applications")];
        if let Some(home) = env_lookup(env, "HOME") {
            roots.push(Path::new(home).join("Applications"));
        }
        for bundle in bundles {
            for root in &roots {
                out.push(root.join(bundle));
            }
        }
    } else if cfg!(target_os = "windows") {
        let rel = [
            "Google\\Chrome\\Application\\chrome.exe",
            "Chromium\\Application\\chrome.exe",
            "Microsoft\\Edge\\Application\\msedge.exe",
            "BraveSoftware\\Brave-Browser\\Application\\brave.exe",
        ];
        let roots = windows_roots(env);
        for r in rel {
            for root in &roots {
                out.push(root.join(r));
            }
        }
    } else {
        let names = [
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
            "microsoft-edge",
            "microsoft-edge-stable",
            "brave-browser",
        ];
        let path_var = env.get("PATH").cloned().unwrap_or_default();
        let dirs: Vec<PathBuf> = path_var
            .split(':')
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .chain(
                [
                    "/usr/bin",
                    "/usr/local/bin",
                    "/snap/bin",
                    "/opt/google/chrome",
                ]
                .iter()
                .map(PathBuf::from),
            )
            .collect();
        for name in names {
            for dir in &dirs {
                out.push(dir.join(name));
            }
        }
        out.push(PathBuf::from("/opt/google/chrome/chrome"));
        out.push(PathBuf::from("/opt/microsoft/msedge/msedge"));
        out.push(PathBuf::from("/opt/brave.com/brave/brave"));
    }
    if !prefer_headless_shell {
        out.extend(pw);
    }
    out
}

// Windows environment names are case-insensitive, but std::env::vars keeps
// their original casing when collected into a Rust HashMap. LOCALAPPDATA alone
// must not suppress the Program Files locations where system browsers live.
fn windows_roots(env: &HashMap<String, String>) -> Vec<PathBuf> {
    let value = |name: &str| env.iter().find(|(key, value)|
        key.eq_ignore_ascii_case(name) && !value.is_empty()).map(|(_, value)| value);
    let mut roots = vec![
        PathBuf::from(value("ProgramFiles").map(String::as_str).unwrap_or(r"C:\Program Files")),
        PathBuf::from(value("ProgramFiles(x86)").map(String::as_str).unwrap_or(r"C:\Program Files (x86)")),
    ];
    if let Some(local) = value("LOCALAPPDATA") { roots.push(PathBuf::from(local)); }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TmpDir(PathBuf);
    impl TmpDir {
        fn new(tag: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "impeccable-discovery-{tag}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for TmpDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn env_override_wins_and_missing_override_errors() {
        let mut env = HashMap::new();
        env.insert(
            "IMPECCABLE_BROWSER".to_string(),
            "/definitely/missing".to_string(),
        );
        let err = find_browser(&env).unwrap_err();
        assert!(err.contains("/definitely/missing"));
        assert!(err.contains("IMPECCABLE_BROWSER"));
        let me = std::env::current_exe().unwrap();
        env.insert(
            "IMPECCABLE_BROWSER".to_string(),
            me.to_string_lossy().to_string(),
        );
        assert_eq!(find_browser(&env).unwrap(), me);
    }

    #[test]
    fn windows_roots_preserve_system_locations_with_mixed_case_environment() {
        let env = HashMap::from([
            ("ProgramFiles".into(), r"D:\Apps".into()),
            ("ProgramFiles(x86)".into(), r"D:\Apps32".into()),
            ("LOCALAPPDATA".into(), r"C:\Users\runner\AppData\Local".into()),
        ]);
        assert_eq!(windows_roots(&env), vec![PathBuf::from(r"D:\Apps"), PathBuf::from(r"D:\Apps32"), PathBuf::from(r"C:\Users\runner\AppData\Local")]);
        let partial = HashMap::from([("LOCALAPPDATA".into(), r"C:\Users\runner\AppData\Local".into())]);
        let roots = windows_roots(&partial);
        assert_eq!(roots[0], PathBuf::from(r"C:\Program Files"));
        assert_eq!(roots[1], PathBuf::from(r"C:\Program Files (x86)"));
    }

    #[test]
    fn candidates_are_ordered_chrome_first() {
        let env = HashMap::new();
        let list = standard_candidates(&env);
        assert!(!list.is_empty());
        let first = list[0].to_string_lossy().to_lowercase();
        assert!(first.contains("chrome"), "{first}");
    }

    #[test]
    fn cached_versions_sorts_numerically_descending_and_ignores_non_versions() {
        let names: Vec<String> = [
            "mac_arm-99.0.9999.1",
            "mac_arm-156.0.8078.47",
            "mac_arm-158.0.8127.88",
            "mac_arm-157.0.8103.50",
            "mac_arm-157.0.8103.78",
            "mac_arm-latest",
            "mac_arm-158.0.8127",
            "linux-160.0.0.1",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            cached_versions(&names, "mac_arm-"),
            vec![
                "mac_arm-158.0.8127.88",
                "mac_arm-157.0.8103.78",
                "mac_arm-157.0.8103.50",
                "mac_arm-156.0.8078.47",
                "mac_arm-99.0.9999.1",
            ]
        );
    }

    #[test]
    fn chrome_for_testing_precedes_system_chrome_and_honors_env_override() {
        let tmp = TmpDir::new("cft-order");
        let spec = host_cft_specs()[0];
        let cache = tmp.0.join(".cache").join("puppeteer").join("chrome");

        // Create an older version, a newest version, and an even-newer incomplete
        // directory (missing the binary) to verify fallthrough.
        let v_old = cache.join(format!("{}99.0.1.0", spec.prefix)).join(spec.rel_exe);
        let v_new = cache.join(format!("{}158.0.8127.88", spec.prefix)).join(spec.rel_exe);
        let v_broken = cache.join(format!("{}159.0.0.1", spec.prefix));
        std::fs::create_dir_all(v_old.parent().unwrap()).unwrap();
        std::fs::create_dir_all(v_new.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&v_broken).unwrap();
        std::fs::write(&v_old, b"old").unwrap();
        std::fs::write(&v_new, b"new").unwrap();

        let mut env = HashMap::new();
        env.insert("HOME".to_string(), tmp.0.to_string_lossy().into_owned());
        env.insert("USERPROFILE".to_string(), tmp.0.to_string_lossy().into_owned());

        let candidates = standard_candidates(&env);
        let idx_broken = candidates.iter().position(|p| *p == v_broken.join(spec.rel_exe)).unwrap();
        let idx_new = candidates.iter().position(|p| *p == v_new).unwrap();
        let idx_old = candidates.iter().position(|p| *p == v_old).unwrap();
        assert!(idx_broken < idx_new && idx_new < idx_old, "expected newest CFT first: {candidates:?}");
        // System browsers must come strictly after all cached CFT candidates.
        assert!(idx_old + 1 < candidates.len(), "system candidates still follow CFT");

        // find_browser skips the incomplete 159 dir and picks 158 over any system Chrome.
        assert_eq!(find_browser(&env).unwrap(), v_new);

        // Explicit env override still takes highest priority over Chrome for Testing.
        let custom = tmp.0.join("custom-chrome");
        std::fs::write(&custom, b"custom").unwrap();
        env.insert("IMPECCABLE_BROWSER".to_string(), custom.to_string_lossy().into_owned());
        assert_eq!(find_browser(&env).unwrap(), custom);
    }

    #[test]
    fn chrome_for_testing_candidates_cover_macos_linux_and_windows_layouts() {
        let tmp = TmpDir::new("cft-os");
        let cache = tmp.0.join("chrome");
        for dir in [
            "mac_arm-156.0.8078.47",
            "mac_arm-158.0.8127.88",
            "mac-157.0.8103.50",
            "linux-157.0.0.1",
            "linux-158.0.0.2",
            "win64-158.0.0.2",
            "win32-158.0.0.2",
        ] {
            std::fs::create_dir_all(cache.join(dir)).unwrap();
        }
        let mac = cft_candidates_in(&cache, &[CFT_MAC_ARM, CFT_MAC_X64]);
        assert_eq!(
            mac,
            vec![
                cache.join("mac_arm-158.0.8127.88").join(CFT_MAC_ARM.rel_exe),
                cache.join("mac_arm-156.0.8078.47").join(CFT_MAC_ARM.rel_exe),
                cache.join("mac-157.0.8103.50").join(CFT_MAC_X64.rel_exe),
            ]
        );
        let linux = cft_candidates_in(&cache, &[CFT_LINUX_X64]);
        assert_eq!(
            linux,
            vec![
                cache.join("linux-158.0.0.2").join(CFT_LINUX_X64.rel_exe),
                cache.join("linux-157.0.0.1").join(CFT_LINUX_X64.rel_exe),
            ]
        );
        let win = cft_candidates_in(&cache, &[CFT_WIN64, CFT_WIN32]);
        assert_eq!(
            win,
            vec![
                cache.join("win64-158.0.0.2").join(CFT_WIN64.rel_exe),
                cache.join("win32-158.0.0.2").join(CFT_WIN32.rel_exe),
            ]
        );
        // ARM64 hosts never fall back to x64 Chrome for Testing binaries that
        // may not be executable without emulation.
        assert_eq!(cft_specs_for("linux", "aarch64").len(), 1);
        assert_eq!(cft_specs_for("linux", "aarch64")[0].prefix, "linux_arm-");
        assert_eq!(cft_specs_for("linux", "x86_64").len(), 1);
        assert_eq!(cft_specs_for("linux", "x86_64")[0].prefix, "linux-");
        assert_eq!(cft_specs_for("macos", "aarch64").len(), 1);
        assert_eq!(cft_specs_for("macos", "aarch64")[0].prefix, "mac_arm-");
        assert_eq!(cft_specs_for("macos", "x86_64")[0].prefix, "mac-");
        assert_eq!(cft_specs_for("windows", "x86_64").len(), 2);
    }

    #[test]
    fn playwright_headless_shell_sorts_newest_and_respects_seatbelt_priority() {
        let tmp = TmpDir::new("pw-shell");
        let pw_cache = tmp.0.join("ms-playwright");
        let rel = host_playwright_rel_exes()[0];
        let v_old = pw_cache.join("chromium_headless_shell-1100").join(rel);
        let v_new = pw_cache.join("chromium_headless_shell-1217").join(rel);
        let v_bad = pw_cache.join("chromium_headless_shell-latest").join(rel);
        let v_full = pw_cache.join("chromium-1300").join(rel);
        for p in [&v_old, &v_new, &v_bad, &v_full] {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"bin").unwrap();
        }

        // Also seed a Puppeteer Chrome for Testing binary to verify relative priority.
        let cft_spec = host_cft_specs()[0];
        let cft_bin = tmp
            .0
            .join(".cache")
            .join("puppeteer")
            .join("chrome")
            .join(format!("{}158.0.8127.88", cft_spec.prefix))
            .join(cft_spec.rel_exe);
        std::fs::create_dir_all(cft_bin.parent().unwrap()).unwrap();
        std::fs::write(&cft_bin, b"cft").unwrap();

        let mut env = HashMap::new();
        env.insert("HOME".into(), tmp.0.to_string_lossy().into_owned());
        env.insert("USERPROFILE".into(), tmp.0.to_string_lossy().into_owned());
        env.insert(
            "PLAYWRIGHT_BROWSERS_PATH".into(),
            pw_cache.to_string_lossy().into_owned(),
        );

        // Unsandboxed: Chrome for Testing stays ahead of Playwright headless shell.
        let normal = standard_candidates_with(&env, false);
        let cft_idx = normal.iter().position(|p| *p == cft_bin).unwrap();
        let new_idx = normal.iter().position(|p| *p == v_new).unwrap();
        let old_idx = normal.iter().position(|p| *p == v_old).unwrap();
        assert!(cft_idx < new_idx && new_idx < old_idx, "{normal:?}");
        assert!(!normal.contains(&v_bad) && !normal.contains(&v_full));

        // Inside macOS Seatbelt: Playwright headless shell takes priority ahead of CfT and system Chrome.
        let seatbelt = standard_candidates_with(&env, true);
        let sb_new = seatbelt.iter().position(|p| *p == v_new).unwrap();
        let sb_old = seatbelt.iter().position(|p| *p == v_old).unwrap();
        let sb_cft = seatbelt.iter().position(|p| *p == cft_bin).unwrap();
        assert!(sb_new < sb_old && sb_old < sb_cft, "{seatbelt:?}");

        // PLAYWRIGHT_BROWSERS_PATH="0" is ignored (not treated as a relative "./0" directory).
        let mut sentinel_env = HashMap::new();
        sentinel_env.insert("PLAYWRIGHT_BROWSERS_PATH".into(), "0".into());
        assert!(
            !playwright_cache_dirs(&sentinel_env)
                .iter()
                .any(|p| p == Path::new("0"))
        );
    }

    #[test]
    fn playwright_headless_shell_specs_cover_all_platforms() {
        assert_eq!(
            playwright_headless_shell_rel_exes_for("macos", "aarch64"),
            &["chrome-headless-shell-mac-arm64/chrome-headless-shell"]
        );
        assert_eq!(
            playwright_headless_shell_rel_exes_for("macos", "x86_64"),
            &["chrome-headless-shell-mac-x64/chrome-headless-shell"]
        );
        assert_eq!(
            playwright_headless_shell_rel_exes_for("linux", "x86_64"),
            &["chrome-headless-shell-linux64/chrome-headless-shell"]
        );
        assert_eq!(
            playwright_headless_shell_rel_exes_for("linux", "aarch64"),
            &["chrome-headless-shell-linux-arm64/chrome-headless-shell"]
        );
        assert_eq!(
            playwright_headless_shell_rel_exes_for("windows", "x86_64")[0],
            r"chrome-headless-shell-win64\chrome-headless-shell.exe"
        );
    }
}
