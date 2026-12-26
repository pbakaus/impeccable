//! After a skill directory is written, make sure its engine exists: when its
//! `scripts/VERSION` names an engine release, fetch that release's binary for
//! this platform from this repo's `engine-v<version>` GitHub Release (the same
//! asset naming the launcher uses), verify it against the digest the skill
//! dir's own `scripts/engine-checksums.txt` records, and put it in the
//! version-pinned user cache the launchers read
//! (`$IMPECCABLE_HOME` or `~/.impeccable`, then `bin/<version>/`), with the
//! `<digest> <size>` stamp that lets them skip the rehash. One copy per
//! machine, not one per harness skill dir (#1175). A skill dir that already
//! holds `scripts/bin/<os>-<arch>/` (an offline bundle) is left as it is. Not
//! part of the JS; see the crate docs.

use std::collections::HashMap;

use impeccable_common::Io;
use sha2::{Digest, Sha256};

use crate::bundle::{download, hex};
use crate::providers::Sys;
use crate::util::{self, jsp};

pub const DEFAULT_DOWNLOAD_BASE: &str = "https://github.com/pbakaus/impeccable/releases/download";

/// The `<os>-<arch>` tag the launcher computes (`darwin|linux|windows` x
/// `arm64|x64`); `None` on a platform without a release asset.
pub fn platform_tag() -> Option<(&'static str, &'static str)> {
    let os = if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        return None;
    };
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "x86_64") {
        "x64"
    } else {
        return None;
    };
    Some((os, arch))
}

/// Where the binary for `(os, arch)` lives inside a skill directory.
pub fn binary_path(skill_dir: &str, os: &str, arch: &str) -> String {
    let name = if os == "windows" { "impeccable.exe" } else { "impeccable" };
    jsp::join(&[skill_dir, "scripts", "bin", &format!("{os}-{arch}"), name])
}

/// Where the launchers look for a version's engine:
/// `<IMPECCABLE_HOME or ~/.impeccable>/bin/<version>/impeccable[.exe]`.
pub fn cache_binary_path(sys: &Sys, version: &str, os: &str) -> String {
    let root = sys
        .env
        .get("IMPECCABLE_HOME")
        .filter(|v| !v.is_empty())
        .cloned()
        .unwrap_or_else(|| jsp::join(&[&sys.home, ".impeccable"]));
    let name = if os == "windows" { "impeccable.exe" } else { "impeccable" };
    jsp::join(&[&root, "bin", version, name])
}

/// The cached engine is good when its stamp holds the expected digest and
/// the binary's size and the binary is not newer than the stamp: the rule
/// the launchers apply before they run it without rehashing.
fn cache_is_verified(cached: &str, expected: &str) -> bool {
    let (Ok(bin), Ok(stamp_meta)) = (std::fs::metadata(cached), std::fs::metadata(format!("{cached}.verified"))) else {
        return false;
    };
    let Ok(stamp) = util::read_text(&format!("{cached}.verified")) else { return false };
    let mut fields = stamp.split_whitespace();
    let fresh = match (bin.modified(), stamp_meta.modified()) {
        (Ok(b), Ok(v)) => b <= v,
        _ => false,
    };
    fields.next().is_some_and(|d| d.eq_ignore_ascii_case(expected))
        && fields.next() == Some(bin.len().to_string().as_str())
        && fresh
}

/// The release asset URL for a version and platform. Engine releases are
/// tagged `engine-v<version>` because the repo also carries skill, CLI,
/// extension and detector tags.
pub fn asset_url(base: &str, version: &str, os: &str, arch: &str) -> String {
    format!("{}/engine-v{version}/{}", base.trim_end_matches('/'), asset_name(os, arch))
}

/// The architectures whose release binary `(os, arch)` can run, best first.
/// Windows on ARM runs x64 binaries, so x64 follows the native one there, the
/// order the launchers use.
fn runnable_arches<'a>(os: &str, arch: &'a str) -> Vec<&'a str> {
    if os == "windows" && arch == "arm64" {
        vec![arch, "x64"]
    } else {
        vec![arch]
    }
}

fn asset_name(os: &str, arch: &str) -> String {
    let ext = if os == "windows" { ".exe" } else { "" };
    format!("impeccable-{os}-{arch}{ext}")
}

/// The digest `engine-checksums.txt` records for `version` and `asset`. Lines
/// are `<version> <asset> <sha256>`; blank lines and `#` comments are skipped.
fn manifest_digest(manifest: &str, version: &str, asset: &str) -> Option<String> {
    manifest.lines().find_map(|line| {
        let mut f = line.split_whitespace();
        match (f.next(), f.next(), f.next()) {
            (Some(v), Some(a), Some(sum)) if v == version && a == asset => Some(sum.to_lowercase()),
            _ => None,
        }
    })
}

/// Fetch one release binary, verified against the digest `expected` from the
/// manifest. Fails closed, mirroring the launchers: only a binary whose hash
/// matches the committed digest is ever installed.
fn fetch_binary(url: &str, expected: &str) -> Result<Vec<u8>, String> {
    let bytes = download(url)?;
    if hex(&Sha256::digest(&bytes)) != expected {
        return Err(format!("checksum mismatch downloading {url}"));
    }
    Ok(bytes)
}

/// Belt and suspenders for the executable bit: chmod +x the launcher
/// (`scripts/impeccable`) and every staged engine binary
/// (`scripts/bin/**/impeccable*`) inside a skill dir. Zip extraction and the
/// dir copy preserve modes themselves, but any channel that loses them (a
/// zip with no unix modes, a mode-dropping copier) would otherwise turn every
/// hook and Setup call into "Permission denied". No-op off unix and for
/// missing paths.
pub fn ensure_executable_scripts(skill_dir: &str) {
    let launcher = jsp::join(&[skill_dir, "scripts", "impeccable"]);
    if util::exists(&launcher) {
        let _ = util::set_executable(&launcher);
    }
    let bin_root = jsp::join(&[skill_dir, "scripts", "bin"]);
    for tag in util::read_dir_names(&bin_root).unwrap_or_default() {
        let dir = jsp::join(&[&bin_root, &tag]);
        if !util::is_dir(&dir) {
            continue;
        }
        for name in util::read_dir_names(&dir).unwrap_or_default() {
            if name.starts_with("impeccable") {
                let _ = util::set_executable(&jsp::join(&[&dir, &name]));
            }
        }
    }
}

/// Make sure the engine every skill dir in `skill_dirs` pins is in the user
/// cache. Prints one line per binary installed; download failures are
/// reported on stderr and do not fail the install (the launcher fetches the
/// binary on first run as a fallback). Also repairs the executable bit on the
/// launcher and any binaries already present in those dirs.
pub fn install_engine_binaries(sys: &Sys, io: &mut Io, skill_dirs: &[String]) {
    for skill_dir in skill_dirs {
        ensure_executable_scripts(skill_dir);
    }
    let Some((os, arch)) = platform_tag() else { return };
    install_engine_binaries_for(os, arch, sys, io, skill_dirs);
}

fn install_engine_binaries_for(os: &str, arch: &str, sys: &Sys, io: &mut Io, skill_dirs: &[String]) {
    let base = sys
        .env
        .get("IMPECCABLE_DOWNLOAD_BASE")
        .filter(|v| !v.is_empty())
        .cloned()
        .unwrap_or_else(|| DEFAULT_DOWNLOAD_BASE.to_string());
    let arches = runnable_arches(os, arch);
    // One attempt per version, whatever the number of skill dirs.
    let mut done: HashMap<String, ()> = HashMap::new();
    for skill_dir in skill_dirs {
        let version_file = jsp::join(&[skill_dir, "scripts", "VERSION"]);
        let Ok(raw) = util::read_text(&version_file) else { continue };
        let version = raw.trim().to_string();
        if version.is_empty() || done.contains_key(&version) {
            continue;
        }
        // An offline bundle stages its own binary; the launcher runs it.
        if arches.iter().any(|a| util::exists(&binary_path(skill_dir, os, a))) {
            continue;
        }
        done.insert(version.clone(), ());
        // Resolve the digest before any network traffic: no line, no download.
        let manifest = jsp::join(&[skill_dir, "scripts", "engine-checksums.txt"]);
        let text = util::read_text(&manifest).unwrap_or_default();
        let wanted: Vec<(&str, String)> = arches
            .iter()
            .filter_map(|&a| manifest_digest(&text, &version, &asset_name(os, a)).map(|d| (a, d)))
            .collect();
        if wanted.is_empty() {
            let asset = asset_name(os, arch);
            io.err(&format!(
                "Could not download the impeccable engine v{version} for {os}-{arch}: no checksum for engine {version} ({asset}) in {manifest}; refusing the unverified download. The launcher fetches it on first run.\n"
            ));
            continue;
        }
        let cached = cache_binary_path(sys, &version, os);
        if wanted.iter().any(|(_, expected)| cache_is_verified(&cached, expected)) {
            // A cache restored without modes would pass the stamp yet be
            // skipped by the POSIX launcher, so put the bit back.
            let _ = util::set_executable(&cached);
            continue;
        }
        // An asset that cannot be fetched passes to the next one. An asset
        // that arrives with the wrong bytes does not.
        let mut fetched = None;
        let mut failure = String::new();
        for (a, expected) in &wanted {
            let url = asset_url(&base, &version, os, a);
            match fetch_binary(&url, expected) {
                Ok(bytes) => {
                    fetched = Some((*a, expected.clone(), bytes));
                    break;
                }
                Err(e) => {
                    failure = format!(
                        "Could not download the impeccable engine v{version} for {os}-{a} ({url}): {e}. The launcher fetches it on first run.\n"
                    );
                    if e.starts_with("checksum mismatch") {
                        break;
                    }
                }
            }
        }
        let Some((arch, expected, bytes)) = fetched else {
            io.err(&failure);
            continue;
        };
        // Stage beside the target and rename, so a launcher never runs half a file.
        let staging = format!("{cached}.part.{}", std::process::id());
        let written = util::mkdir_p(&jsp::dirname(&cached))
            .and_then(|_| util::write_bytes(&staging, &bytes))
            .and_then(|_| util::set_executable(&staging))
            .and_then(|_| std::fs::rename(&staging, &cached).map_err(|e| e.to_string()))
            .and_then(|_| util::write_bytes(&format!("{cached}.verified"), format!("{expected} {}\n", bytes.len()).as_bytes()));
        match written {
            Ok(()) => io.out(&format!(
                "Installed impeccable engine v{version} ({os}-{arch}) into: {}\n",
                sys.format_path_for_display(&cached)
            )),
            Err(e) => {
                let _ = std::fs::remove_file(&staging);
                io.err(&format!(
                    "Could not write the impeccable engine v{version} ({os}-{arch}) into {}: {e}\n",
                    sys.format_path_for_display(&cached)
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_naming_matches_launcher() {
        assert_eq!(
            asset_url(DEFAULT_DOWNLOAD_BASE, "1.2.3", "darwin", "arm64"),
            "https://github.com/pbakaus/impeccable/releases/download/engine-v1.2.3/impeccable-darwin-arm64"
        );
        assert_eq!(asset_url("http://x/", "1", "windows", "x64"), "http://x/engine-v1/impeccable-windows-x64.exe");
        // The sibling binary path is joined with the host's path semantics
        // (backslashes on Windows); only the asset name is platform-keyed.
        assert_eq!(
            binary_path("/s", "linux", "x64"),
            jsp::join(&["/s", "scripts", "bin", "linux-x64", "impeccable"])
        );
        assert_eq!(
            binary_path("/s", "windows", "arm64"),
            jsp::join(&["/s", "scripts", "bin", "windows-arm64", "impeccable.exe"])
        );
    }

    /// Serves `body` to every request on 127.0.0.1 and counts them.
    fn counting_server(body: &'static [u8]) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = hits.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(body));
            }
        });
        (base, hits)
    }

    #[test]
    fn install_fills_the_version_cache_once_and_copies_into_no_skill_dir() {
        // #1175: one 16 MB engine per machine, not one per harness skill dir.
        let Some((os, arch)) = platform_tag() else { return };
        const BODY: &[u8] = b"#!/bin/sh\necho engine\n";
        let digest = hex(&Sha256::digest(BODY));
        let root = std::env::temp_dir().join(format!("impeccable-cache-only-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("cache").to_string_lossy().into_owned();
        let dirs: Vec<String> = ["claude", "agents"].iter().map(|h| {
            let d = root.join(h);
            std::fs::create_dir_all(d.join("scripts")).unwrap();
            std::fs::write(d.join("scripts/VERSION"), "7.7.7\n").unwrap();
            std::fs::write(d.join("scripts/engine-checksums.txt"), format!("7.7.7 {} {digest}\n", asset_name(os, arch))).unwrap();
            d.to_string_lossy().into_owned()
        }).collect();
        let (base, hits) = counting_server(BODY);
        let env: util::Env = [
            ("IMPECCABLE_DOWNLOAD_BASE".to_string(), base),
            ("IMPECCABLE_HOME".to_string(), home.clone()),
        ].into();
        for _ in 0..2 {
            let (mut io, captured) = Io::captured("", root.clone(), env.clone());
            install_engine_binaries(&Sys::new(env.clone(), root.to_string_lossy().into_owned()), &mut io, &dirs);
            assert_eq!(String::from_utf8_lossy(&captured.stderr.borrow()), "");
        }
        let cached = cache_binary_path(&Sys::new(env.clone(), String::new()), "7.7.7", os);
        assert_eq!(std::fs::read(&cached).unwrap(), BODY);
        assert_eq!(util::read_text(&format!("{cached}.verified")).unwrap(), format!("{digest} {}\n", BODY.len()));
        for d in &dirs {
            assert!(!util::exists(&binary_path(d, os, arch)), "no copy in {d}");
        }
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1, "one download for both dirs and both runs");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_verified_cache_that_lost_its_executable_bit_gets_it_back() {
        use std::os::unix::fs::PermissionsExt;
        let Some((os, arch)) = platform_tag() else { return };
        const BODY: &[u8] = b"#!/bin/sh\necho engine\n";
        let digest = hex(&Sha256::digest(BODY));
        let root = std::env::temp_dir().join(format!("impeccable-cache-mode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let skill = root.join("skill");
        std::fs::create_dir_all(skill.join("scripts")).unwrap();
        std::fs::write(skill.join("scripts/VERSION"), "7.7.8\n").unwrap();
        std::fs::write(skill.join("scripts/engine-checksums.txt"), format!("7.7.8 {} {digest}\n", asset_name(os, arch))).unwrap();
        // A refused port: any download attempt would fail and print.
        let env: util::Env = [
            ("IMPECCABLE_DOWNLOAD_BASE".to_string(), "http://127.0.0.1:9".to_string()),
            ("IMPECCABLE_HOME".to_string(), root.join("cache").to_string_lossy().into_owned()),
        ].into();
        let cached = cache_binary_path(&Sys::new(env.clone(), String::new()), "7.7.8", os);
        util::mkdir_p(&jsp::dirname(&cached)).unwrap();
        std::fs::write(&cached, BODY).unwrap();
        std::fs::set_permissions(&cached, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::write(format!("{cached}.verified"), format!("{digest} {}\n", BODY.len())).unwrap();
        let (mut io, captured) = Io::captured("", root.clone(), env.clone());
        install_engine_binaries(&Sys::new(env, root.to_string_lossy().into_owned()), &mut io, &[skill.to_string_lossy().into_owned()]);
        assert_eq!(String::from_utf8_lossy(&captured.stderr.borrow()), "", "a cache hit makes no request");
        assert_eq!(std::fs::metadata(&cached).unwrap().permissions().mode() & 0o111, 0o111);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Serves `files` by path on 127.0.0.1, 404 otherwise, and records each path.
    fn routing_server(files: &'static [(&'static str, &'static [u8])]) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]);
                let path = request.split_whitespace().nth(1).unwrap_or_default().to_string();
                let body = files.iter().find(|(p, _)| *p == path).map(|(_, b)| *b);
                log.lock().unwrap().push(path);
                let (status, body) = body.map_or(("404 Not Found", &b""[..]), |b| ("200 OK", b));
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(body));
            }
        });
        (base, seen)
    }

    // Distinct bytes, so a digest checked or stamped for the wrong asset shows.
    const ENGINE: &[u8] = b"arm64 engine";
    const ENGINE_X64: &[u8] = b"x64 engine, another length";
    const ARM_PATH: &str = "/engine-v7.7.9/impeccable-windows-arm64.exe";
    const X64_PATH: &str = "/engine-v7.7.9/impeccable-windows-x64.exe";

    /// Runs the install as Windows on ARM against a manifest listing `assets`,
    /// each with the digest of its own engine. A filled cache must carry a
    /// stamp for the bytes in it. Returns (cached bytes, requests, stderr).
    fn install_on_windows_arm(
        name: &str,
        assets: &[&str],
        files: &'static [(&'static str, &'static [u8])],
    ) -> (Option<Vec<u8>>, Vec<String>, String) {
        let root = std::env::temp_dir().join(format!("impeccable-woa-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let skill = root.join("skill");
        std::fs::create_dir_all(skill.join("scripts")).unwrap();
        std::fs::write(skill.join("scripts/VERSION"), "7.7.9\n").unwrap();
        let manifest: String = assets
            .iter()
            .map(|a| {
                let engine = if a.contains("x64") { ENGINE_X64 } else { ENGINE };
                format!("7.7.9 {a} {}\n", hex(&Sha256::digest(engine)))
            })
            .collect();
        std::fs::write(skill.join("scripts/engine-checksums.txt"), manifest).unwrap();
        let (base, seen) = routing_server(files);
        let env: util::Env = [
            ("IMPECCABLE_DOWNLOAD_BASE".to_string(), base),
            ("IMPECCABLE_HOME".to_string(), root.join("cache").to_string_lossy().into_owned()),
        ].into();
        let sys = Sys::new(env.clone(), root.to_string_lossy().into_owned());
        let (mut io, captured) = Io::captured("", root.clone(), env);
        let dirs = [skill.to_string_lossy().into_owned()];
        // Twice: a cache filled by either asset must count as verified.
        install_engine_binaries_for("windows", "arm64", &sys, &mut io, &dirs);
        install_engine_binaries_for("windows", "arm64", &sys, &mut io, &dirs);
        let cache_path = cache_binary_path(&sys, "7.7.9", "windows");
        let cached = std::fs::read(&cache_path).ok();
        if let Some(bytes) = &cached {
            assert_eq!(
                util::read_text(&format!("{cache_path}.verified")).unwrap(),
                format!("{} {}\n", hex(&Sha256::digest(bytes)), bytes.len())
            );
        }
        let requests = seen.lock().unwrap().clone();
        let stderr = String::from_utf8_lossy(&captured.stderr.borrow()).into_owned();
        let _ = std::fs::remove_dir_all(&root);
        (cached, requests, stderr)
    }

    #[test]
    fn only_windows_on_arm_has_a_second_runnable_arch() {
        assert_eq!(runnable_arches("windows", "arm64"), ["arm64", "x64"]);
        for (os, arch) in [("windows", "x64"), ("linux", "arm64"), ("darwin", "arm64"), ("darwin", "x64")] {
            assert_eq!(runnable_arches(os, arch), [arch], "{os}-{arch}");
        }
    }

    #[test]
    fn windows_on_arm_installs_x64_when_the_manifest_has_no_arm64_line() {
        let (cached, requests, stderr) = install_on_windows_arm(
            "x64-only",
            &["impeccable-windows-x64.exe"],
            &[(X64_PATH, ENGINE_X64)],
        );
        assert_eq!(cached.as_deref(), Some(ENGINE_X64), "{stderr}");
        assert_eq!(requests, [X64_PATH]);
        assert_eq!(stderr, "");
    }

    #[test]
    fn windows_on_arm_prefers_the_native_asset() {
        let (cached, requests, stderr) = install_on_windows_arm(
            "native",
            &["impeccable-windows-arm64.exe", "impeccable-windows-x64.exe"],
            &[(ARM_PATH, ENGINE), (X64_PATH, ENGINE_X64)],
        );
        assert_eq!(cached.as_deref(), Some(ENGINE), "{stderr}");
        assert_eq!(requests, [ARM_PATH]);
    }

    #[test]
    fn windows_on_arm_falls_back_when_the_native_asset_is_missing() {
        let (cached, requests, stderr) = install_on_windows_arm(
            "missing",
            &["impeccable-windows-arm64.exe", "impeccable-windows-x64.exe"],
            &[(X64_PATH, ENGINE_X64)],
        );
        assert_eq!(cached.as_deref(), Some(ENGINE_X64), "{stderr}");
        assert_eq!(requests, [ARM_PATH, X64_PATH]);
        assert_eq!(stderr, "");
    }

    #[test]
    fn windows_on_arm_does_not_fall_back_past_a_checksum_mismatch() {
        let (cached, requests, stderr) = install_on_windows_arm(
            "mismatch",
            &["impeccable-windows-arm64.exe", "impeccable-windows-x64.exe"],
            &[(ARM_PATH, b"tampered"), (X64_PATH, ENGINE_X64)],
        );
        assert_eq!(cached, None);
        assert_eq!(requests, [ARM_PATH, ARM_PATH], "one attempt per run");
        assert!(stderr.contains("checksum mismatch"), "{stderr}");
    }

    #[test]
    fn windows_on_arm_leaves_an_x64_offline_bundle_alone() {
        let root = std::env::temp_dir().join(format!("impeccable-woa-bundle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let skill = root.join("skill");
        std::fs::create_dir_all(skill.join("scripts/bin/windows-x64")).unwrap();
        std::fs::write(skill.join("scripts/bin/windows-x64/impeccable.exe"), "MZ").unwrap();
        std::fs::write(skill.join("scripts/VERSION"), "7.7.9\n").unwrap();
        // No manifest: anything past the bundle check would print a refusal.
        let env: util::Env = [("IMPECCABLE_DOWNLOAD_BASE".to_string(), "http://127.0.0.1:9".to_string())].into();
        let sys = Sys::new(env.clone(), root.to_string_lossy().into_owned());
        let (mut io, captured) = Io::captured("", root.clone(), env);
        install_engine_binaries_for("windows", "arm64", &sys, &mut io, &[skill.to_string_lossy().into_owned()]);
        assert_eq!(String::from_utf8_lossy(&captured.stderr.borrow()), "");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn install_refuses_a_version_with_no_manifest_line() {
        let Some((os, arch)) = platform_tag() else { return };
        let dir = std::env::temp_dir().join(format!("impeccable-no-manifest-line-{}", std::process::id()));
        let skill_dir = dir.to_string_lossy().into_owned();
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        std::fs::write(dir.join("scripts/VERSION"), "9.9.9\n").unwrap();
        std::fs::write(dir.join("scripts/engine-checksums.txt"), "1.0.0 impeccable-linux-x64 abc\n").unwrap();
        // A refused port: reaching the network would fail with a different error.
        let env: util::Env = [("IMPECCABLE_DOWNLOAD_BASE".to_string(), "http://127.0.0.1:9".to_string())].into();
        let (mut io, captured) = Io::captured("", dir.clone(), env.clone());
        install_engine_binaries(&Sys::new(env, skill_dir.clone()), &mut io, &[skill_dir.clone()]);
        let stderr = String::from_utf8_lossy(&captured.stderr.borrow()).into_owned();
        assert!(stderr.contains("no checksum for engine 9.9.9"), "{stderr}");
        assert!(!util::exists(&binary_path(&skill_dir, os, arch)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manifest_digest_matches_version_and_asset() {
        let manifest = "# header: 1.2.3 impeccable-linux-x64 ffff\n\n\
            1.2.3 impeccable-linux-x64 ABC123\n\
            1.2.3 impeccable-windows-x64.exe def456\n\
            1.2.2 impeccable-linux-x64 old\n";
        assert_eq!(manifest_digest(manifest, "1.2.3", "impeccable-linux-x64").as_deref(), Some("abc123"));
        assert_eq!(manifest_digest(manifest, "1.2.3", "impeccable-windows-x64.exe").as_deref(), Some("def456"));
        assert_eq!(manifest_digest(manifest, "1.2.2", "impeccable-linux-x64").as_deref(), Some("old"));
        assert_eq!(manifest_digest(manifest, "1.2.3", "impeccable-darwin-arm64"), None);
        assert_eq!(manifest_digest(manifest, "9.9.9", "impeccable-linux-x64"), None);
        assert_eq!(manifest_digest("# only 1.2.3 impeccable-linux-x64 ffff\n", "1.2.3", "impeccable-linux-x64"), None);
        assert_eq!(manifest_digest("", "1.2.3", "impeccable-linux-x64"), None);
    }
}
