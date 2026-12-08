//! Workspace cache for catalog world reference images (board and hero cards).
//!
//! New downloads land under `.impeccable/reference/<id>-<board|hero>.<ext>` so
//! agents can open workspace-relative paths directly without shelling out to
//! `curl`, and reference images never sit under `.impeccable/mocks/` (where
//! comps live). Existing files under `.impeccable/mocks/worlds/` are still
//! read as a back-compat fallback so rounds in flight never break.

use crate::jsp;
use crate::util::{exists, Env};
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Where engine-cached world reference images are written, relative to the
/// project root.
pub const WORLD_REFS_DIR: &str = ".impeccable/reference";

/// Legacy cache directory kept as a read-only fallback for in-flight rounds
/// and workspaces populated before `.impeccable/reference/` took over.
pub const LEGACY_WORLD_CARDS_DIR: &str = ".impeccable/mocks/worlds";

/// Hard total wall-clock budget for a parallel card batch, so one slow or
/// blocked card never stalls a roll or round start.
pub const WORLD_CARD_TIMEOUT: Duration = Duration::from_secs(8);

/// Extensions checked when reusing an already-kept card image, in priority order.
const WORLD_CARD_EXTS: [&str; 4] = ["webp", "png", "jpg", "jpeg"];

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// A world id safe to embed as the stem of a cache file name.
pub fn valid_card_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 120
        && !id.starts_with('.')
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Extracts a safe world id from a card URL's last path segment when the
/// caller only has the URL (e.g. an ANSWER payload whose card was not matched
/// back to `hand.worlds`).
pub fn card_id_from_url(url: &str, kind: &str) -> Option<String> {
    let without_qf = url.split(['?', '#']).next().unwrap_or("");
    let rest = without_qf.split_once("://").map(|(_, r)| r)?;
    let (_, path) = rest.split_once('/')?;
    let segment = path.rsplit('/').next().filter(|s| !s.is_empty())?;
    let lower = segment.to_ascii_lowercase();
    let stem = WORLD_CARD_EXTS
        .iter()
        .find_map(|ext| lower.strip_suffix(&format!(".{ext}")).map(|_| &segment[..segment.len() - ext.len() - 1]))
        .unwrap_or(segment);
    let suffix = format!("-{kind}");
    let id = stem.strip_suffix(&suffix).unwrap_or(stem);
    valid_card_id(id).then(|| id.to_string())
}

/// The workspace-relative path of a world's card image when one is already
/// kept: checks `.impeccable/reference/` first, then falls back to the legacy
/// `.impeccable/mocks/worlds/` directory so existing workspaces and in-flight
/// rounds keep working without re-fetching.
pub fn kept_world_card(cwd: &str, id: &str, kind: &str) -> Option<String> {
    if !valid_card_id(id) || !matches!(kind, "board" | "hero") {
        return None;
    }
    for dir in [WORLD_REFS_DIR, LEGACY_WORLD_CARDS_DIR] {
        if let Some(rel) = WORLD_CARD_EXTS
            .iter()
            .map(|ext| format!("{dir}/{id}-{kind}.{ext}"))
            .find(|rel| exists(&jsp::resolve(cwd, &[rel.as_str()])))
        {
            return Some(rel);
        }
    }
    None
}

/// Whether card downloads over the network are disabled in this environment
/// (`IMPECCABLE_OFFLINE` or `IMPECCABLE_IMAGE_GEN_FAKE`).
pub fn fetch_disabled(env: &Env) -> bool {
    crate::telemetry::offline(env)
        || env.get("IMPECCABLE_IMAGE_GEN_FAKE").is_some_and(|v| !v.is_empty())
}

/// Whether the engine may request a card URL on its own. The URLs may come
/// from a roll record, a payload, or DESIGN.md, so a crafted input must not
/// turn the engine into a probe of loopback, link-local, or private services:
/// a URL is fetched only when it sits under the configured card base
/// (`IMPECCABLE_CARD_BASE`, else impeccable.style's), or is `https` to a named
/// public-looking host (no IP address in any spelling, no userinfo, no
/// single-label, `localhost`, `.local` or `.internal` name). Card fetches
/// follow no redirect either.
pub fn card_fetch_allowed(env: &Env, url: &str) -> bool {
    let base = crate::concept_seed::card_base(env);
    if url.starts_with(&format!("{}/", base.trim_end_matches('/'))) {
        return true;
    }
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') || authority.starts_with('[') {
        return false;
    }
    let host = authority
        .rsplit_once(':')
        .map(|(h, _)| h)
        .unwrap_or(authority)
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let private_name = host == "localhost"
        || [".localhost", ".local", ".internal", ".lan", ".home.arpa"]
            .iter()
            .any(|s| host.ends_with(s));
    // A numeric host is an address however it is spelled (`127.1`,
    // `0177.0.0.1`, `0x7f.1` all resolve to loopback), so the last label
    // must be a name: letters only, or punycode.
    let tld = host.rsplit('.').next().unwrap_or("");
    let named = !tld.is_empty()
        && (tld.bytes().all(|b| b.is_ascii_alphabetic())
            || (tld.starts_with("xn--")
                && tld.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')));
    host.contains('.') && named && host.parse::<std::net::IpAddr>().is_err() && !private_name
}

/// Maps a sniffed image MIME type from `generate_image::fetch_image` to its
/// cache file extension.
pub fn ext_for_mime(ty: &str) -> &'static str {
    match ty {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        _ => "webp",
    }
}

/// Downloads one card image in memory under the SSRF guard and `timeout`,
/// returning its verified image bytes and sniffed extension. Returns `None`
/// when network fetching is disabled, the URL is disallowed, or the request
/// fails.
pub fn fetch_card_bytes(env: &Env, url: &str, timeout: Duration) -> Option<(Vec<u8>, &'static str)> {
    if timeout.is_zero() || fetch_disabled(env) || !card_fetch_allowed(env, url) {
        return None;
    }
    let (bytes, ty) = crate::generate_image::fetch_image(url, timeout, 0).ok()?;
    Some((bytes, ext_for_mime(ty)))
}

/// Returns true when `path` does not exist yet or is a real non-symlink directory.
fn safe_dir_or_missing(path: &std::path::Path) -> bool {
    match path.symlink_metadata() {
        Ok(m) => m.is_dir() && !m.file_type().is_symlink(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => false,
    }
}

/// Atomically writes one verified card image into `.impeccable/reference/`
/// and marks the directory gitignored (`*`). Refuses to follow symlinks at
/// `.impeccable` or `.impeccable/reference`.
pub fn write_world_ref(cwd: &str, id: &str, kind: &str, ext: &str, bytes: &[u8]) -> Option<String> {
    if !valid_card_id(id) || !matches!(kind, "board" | "hero") {
        return None;
    }
    let dot_imp = jsp::resolve(cwd, &[".impeccable"]);
    let ref_dir = jsp::resolve(cwd, &[WORLD_REFS_DIR]);
    if !safe_dir_or_missing(std::path::Path::new(&dot_imp))
        || !safe_dir_or_missing(std::path::Path::new(&ref_dir))
    {
        return None;
    }
    let rel = format!("{WORLD_REFS_DIR}/{id}-{kind}.{ext}");
    let abs = jsp::resolve(cwd, &[rel.as_str()]);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp = format!("{abs}.tmp-{}-{seq}", std::process::id());
    if std::fs::create_dir_all(&ref_dir).is_err() {
        return None;
    }
    impeccable_common::git::ensure_dir_ignored(&ref_dir, &["*"]);
    let written = std::fs::write(&temp, bytes).and_then(|_| std::fs::rename(&temp, &abs));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
        return None;
    }
    Some(rel)
}

/// Resolves every dealt world's board and hero to a workspace-relative path
/// when cached (`.impeccable/reference/`, with `.impeccable/mocks/worlds/`
/// fallback) or freshly downloaded into `.impeccable/reference/`, leaving the
/// URL in place whenever an image cannot be fetched. When `allow_network` is
/// false, only already-kept files on disk are resolved and zero requests run.
pub fn resolve_world_cards(
    env: &Env,
    cwd: &str,
    worlds: &[Value],
    allow_network: bool,
) -> Vec<(String, String, String)> {
    resolve_world_cards_with_timeout(env, cwd, worlds, allow_network, WORLD_CARD_TIMEOUT)
}

/// Like [`resolve_world_cards`], always permitting network fetches (subject to
/// `fetch_disabled` and `card_fetch_allowed`).
pub fn fetch_world_cards(env: &Env, cwd: &str, worlds: &[Value]) -> Vec<(String, String, String)> {
    resolve_world_cards(env, cwd, worlds, true)
}

pub(crate) fn resolve_world_cards_with_timeout(
    env: &Env,
    cwd: &str,
    worlds: &[Value],
    allow_network: bool,
    budget: Duration,
) -> Vec<(String, String, String)> {
    let s = |w: &Value, k: &str| w.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let do_network = allow_network && !fetch_disabled(env);
    let deadline = Instant::now() + budget;
    let images: Vec<(String, &str, String)> = worlds
        .iter()
        .flat_map(|w| ["board", "hero"].map(|kind| (s(w, "id"), kind, s(w, kind))))
        .collect();
    let resolve_one = |id: &str, kind: &str, url: &str| -> Option<String> {
        if let Some(kept) = kept_world_card(cwd, id, kind) {
            return Some(kept);
        }
        if !do_network {
            return None;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        let (bytes, ext) = fetch_card_bytes(env, url, remaining)?;
        write_world_ref(cwd, id, kind, ext, &bytes)
    };
    let have: Vec<Option<String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = images
            .iter()
            .map(|(id, kind, url)| scope.spawn(|| resolve_one(id, kind, url)))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or(None)).collect()
    });
    let named = |i: usize| have[i].clone().unwrap_or_else(|| images[i].2.clone());
    worlds
        .iter()
        .enumerate()
        .map(|(i, w)| (s(w, "id"), named(i * 2), named(i * 2 + 1)))
        .collect()
}

/// Resolves an ANSWER payload's chosen `board` and/or `hero` URLs to
/// workspace-relative paths under `.impeccable/reference/` (or legacy
/// `.impeccable/mocks/worlds/` when already on disk), fetching in parallel
/// under one shared `WORLD_CARD_TIMEOUT` budget. Returns `(Some(rel), ...)`
/// only for slots that were URLs and resolved to local files.
pub fn resolve_answer_card_images(
    env: &Env,
    cwd: &str,
    board: Option<&str>,
    hero: Option<&str>,
    hand_worlds: &[Value],
) -> (Option<String>, Option<String>) {
    resolve_answer_card_images_with_timeout(env, cwd, board, hero, hand_worlds, WORLD_CARD_TIMEOUT)
}

pub(crate) fn resolve_answer_card_images_with_timeout(
    env: &Env,
    cwd: &str,
    board: Option<&str>,
    hero: Option<&str>,
    hand_worlds: &[Value],
    budget: Duration,
) -> (Option<String>, Option<String>) {
    let deadline = Instant::now() + budget;
    let id_for = |url: &str, kind: &str| -> Option<String> {
        for w in hand_worlds {
            let Some(id) = w.get("id").and_then(Value::as_str) else { continue };
            if !valid_card_id(id) {
                continue;
            }
            if w.get(kind).and_then(Value::as_str) == Some(url)
                || w.get("board").and_then(Value::as_str) == Some(url)
                || w.get("hero").and_then(Value::as_str) == Some(url)
            {
                return Some(id.to_string());
            }
        }
        card_id_from_url(url, kind)
    };
    let resolve_slot = |slot: Option<&str>, kind: &str| -> Option<String> {
        let url = slot.filter(|s| crate::generate_image::is_url(s))?;
        let id = id_for(url, kind)?;
        if let Some(kept) = kept_world_card(cwd, &id, kind) {
            return Some(kept);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        let (bytes, ext) = fetch_card_bytes(env, url, remaining)?;
        write_world_ref(cwd, &id, kind, ext, &bytes)
    };
    std::thread::scope(|scope| {
        let b = scope.spawn(|| resolve_slot(board, "board"));
        let h = scope.spawn(|| resolve_slot(hero, "hero"));
        (b.join().unwrap_or(None), h.join().unwrap_or(None))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const WEBP: &[u8] = b"RIFF\x10\x00\x00\x00WEBPVP8 01234567";
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest-of-png";

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "impeccable-world-refs-{name}-{}-{}",
            std::process::id(),
            TMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn kept_world_card_prefers_reference_and_falls_back_to_legacy_mocks_worlds() {
        let dir = temp_dir("fallback");
        let cwd = dir.to_string_lossy().into_owned();
        let legacy = dir.join(LEGACY_WORLD_CARDS_DIR);
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("alpha-board.webp"), WEBP).unwrap();
        assert_eq!(
            kept_world_card(&cwd, "alpha", "board").as_deref(),
            Some(".impeccable/mocks/worlds/alpha-board.webp")
        );
        let refs = dir.join(WORLD_REFS_DIR);
        std::fs::create_dir_all(&refs).unwrap();
        std::fs::write(refs.join("alpha-board.png"), PNG).unwrap();
        assert_eq!(
            kept_world_card(&cwd, "alpha", "board").as_deref(),
            Some(".impeccable/reference/alpha-board.png")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn card_id_from_url_strips_extension_and_kind_suffix() {
        assert_eq!(
            card_id_from_url("https://impeccable.style/worlds/cards/fillmore-handbill.webp", "board").as_deref(),
            Some("fillmore-handbill")
        );
        assert_eq!(
            card_id_from_url("https://impeccable.style/worlds/cards/fillmore-handbill-hero.webp?v=2", "hero").as_deref(),
            Some("fillmore-handbill")
        );
        assert_eq!(
            card_id_from_url("https://impeccable.style/worlds/cards/..hidden.webp", "board"),
            None
        );
    }

    #[test]
    fn offline_env_disables_fetch_while_reusing_kept_files() {
        let dir = temp_dir("offline");
        let cwd = dir.to_string_lossy().into_owned();
        std::fs::create_dir_all(dir.join(WORLD_REFS_DIR)).unwrap();
        std::fs::write(dir.join(WORLD_REFS_DIR).join("w1-board.webp"), WEBP).unwrap();
        let env = Env::from([
            ("IMPECCABLE_OFFLINE".into(), "1".into()),
            ("IMPECCABLE_CARD_BASE".into(), "http://127.0.0.1:9/cards".into()),
        ]);
        let worlds = vec![json!({
            "id": "w1",
            "board": "http://127.0.0.1:9/cards/w1.webp",
            "hero": "http://127.0.0.1:9/cards/w1-hero.webp"
        })];
        let resolved = fetch_world_cards(&env, &cwd, &worlds);
        assert_eq!(
            resolved,
            vec![(
                "w1".to_string(),
                ".impeccable/reference/w1-board.webp".to_string(),
                "http://127.0.0.1:9/cards/w1-hero.webp".to_string(),
            )]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn slow_card_respects_hard_total_budget_and_falls_back_to_url() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}/cards");
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        let stop_rx = std::sync::Arc::new(std::sync::Mutex::new(stop_rx));
        let server_handle = std::thread::spawn(move || {
            let mut conns = Vec::new();
            for _ in 0..2 {
                let Ok((mut stream, _)) = listener.accept() else { break };
                let stop_rx = stop_rx.clone();
                conns.push(std::thread::spawn(move || {
                    let mut buf = [0u8; 512];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if req.contains("/slow-hero.webp") {
                        // Hold the connection open until test finishes.
                        let _ = stop_rx.lock().unwrap().recv_timeout(Duration::from_secs(3));
                    } else {
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: image/webp\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            WEBP.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        let _ = stream.write_all(WEBP);
                    }
                }));
            }
            for c in conns {
                let _ = c.join();
            }
        });

        let dir = temp_dir("budget");
        let cwd = dir.to_string_lossy().into_owned();
        let env = Env::from([("IMPECCABLE_CARD_BASE".into(), base.clone())]);
        let worlds = vec![json!({
            "id": "slow",
            "board": format!("{base}/slow.webp"),
            "hero": format!("{base}/slow-hero.webp")
        })];
        let started = Instant::now();
        let resolved =
            resolve_world_cards_with_timeout(&env, &cwd, &worlds, true, Duration::from_millis(350));
        let elapsed = started.elapsed();
        let _ = stop_tx.send(());
        let _ = server_handle.join();
        assert!(elapsed < Duration::from_secs(2), "hard budget exceeded: {elapsed:?}");
        assert_eq!(
            resolved,
            vec![(
                "slow".to_string(),
                ".impeccable/reference/slow-board.webp".to_string(),
                format!("{base}/slow-hero.webp"),
            )]
        );
        assert_eq!(std::fs::read(dir.join(".impeccable/reference/slow-board.webp")).unwrap(), WEBP);
        assert!(dir.join(".impeccable/reference/.gitignore").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn write_world_ref_refuses_symlinked_reference_dir() {
        let dir = temp_dir("symlink");
        let outside = temp_dir("symlink-outside");
        std::fs::create_dir_all(dir.join(".impeccable")).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join(".impeccable/reference")).unwrap();
        let cwd = dir.to_string_lossy().into_owned();
        assert_eq!(write_world_ref(&cwd, "w1", "board", "webp", WEBP), None);
        assert!(!outside.join("w1-board.webp").exists());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&outside);
    }
}
