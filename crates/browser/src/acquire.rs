//! Page acquisition shared by the verbs that look at a rendered page
//! (`first-viewport`, `shot`, `measure`): find and launch a browser, turn a
//! path or URL into something to load, and let a loaded page settle.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use crate::cdp::{default_chrome_args, Browser, Page, Viewport};
use crate::discovery;

/// True only for strictly local page targets (`file://` without a remote host,
/// or `http(s)://` on `localhost`, `127.0.0.0/8`, or `[::1]`). Every other
/// scheme, host, or malformed URL fails closed to `false`.
pub fn is_local_target(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    match parsed.scheme() {
        "file" => match parsed.host() {
            None => true,
            Some(url::Host::Domain(h)) => h.eq_ignore_ascii_case("localhost"),
            _ => false,
        },
        "http" | "https" => match parsed.host() {
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            Some(url::Host::Domain(h)) => h.eq_ignore_ascii_case("localhost"),
            None => false,
        },
        _ => false,
    }
}

/// Pure sandbox-flag policy: honors explicit `PUPPETEER_DANGEROUS_NO_SANDBOX=true`,
/// or — only when the kernel reports we are already confined by macOS Seatbelt —
/// permits `--no-sandbox` strictly for verified local targets so Chromium does
/// not abort trying to nest a second Seatbelt sandbox. Never disables the
/// browser sandbox for remote URLs or on unsandboxed hosts.
pub fn allow_no_sandbox_for_target(
    explicit_dangerous: bool,
    in_seatbelt: bool,
    target_url: Option<&str>,
) -> bool {
    explicit_dangerous || (in_seatbelt && target_url.is_some_and(is_local_target))
}

/// Evaluate [`allow_no_sandbox_for_target`] against `env` and the current
/// process's macOS Seatbelt state.
pub fn no_sandbox_for_target(env: &HashMap<String, String>, target_url: Option<&str>) -> bool {
    let explicit_dangerous =
        env.get("PUPPETEER_DANGEROUS_NO_SANDBOX").map(String::as_str) == Some("true");
    allow_no_sandbox_for_target(explicit_dangerous, discovery::in_macos_seatbelt(), target_url)
}

/// Launch a headless browser from the environment's discovery and sandbox
/// settings (`CI`, `PUPPETEER_DANGEROUS_NO_SANDBOX`). Without a target URL,
/// Seatbelt `--no-sandbox` fallback stays off (fail closed).
pub fn launch(env: &HashMap<String, String>) -> Result<Browser, String> {
    launch_inner(env, None, None)
}

/// Launch a headless browser for `target_url`, permitting the macOS Seatbelt
/// nested-sandbox fallback strictly when `target_url` is local (`file://` or
/// loopback).
pub fn launch_for_target(env: &HashMap<String, String>, target_url: &str) -> Result<Browser, String> {
    launch_inner(env, Some(target_url), None)
}

/// [`launch_for_target`] with a job deadline on browser launch and CDP calls.
pub fn launch_for_target_until(
    env: &HashMap<String, String>,
    target_url: &str,
    deadline: Instant,
) -> Result<Browser, String> {
    launch_inner(env, Some(target_url), Some(deadline))
}

fn launch_inner(
    env: &HashMap<String, String>,
    target_url: Option<&str>,
    deadline: Option<Instant>,
) -> Result<Browser, String> {
    let exe = discovery::find_browser(env)?;
    let mut user_args: Vec<String> = Vec::new();
    if env.get("CI").map(|v| !v.is_empty()).unwrap_or(false) {
        user_args.push("--no-sandbox".into());
        user_args.push("--disable-setuid-sandbox".into());
    }
    let no_sandbox = no_sandbox_for_target(env, target_url);
    let _ = default_chrome_args(&user_args, no_sandbox);
    match deadline {
        Some(d) => Browser::launch_until(&exe, &user_args, no_sandbox, d),
        None => Browser::launch(&exe, &user_args, no_sandbox),
    }
    .map_err(|e| e.message)
}

/// A `file://` URL for an absolute path, on Windows too (without the `\\?\\`
/// prefix `canonicalize` adds there).
pub fn file_url(path: &Path) -> String {
    let shown = path.display().to_string();
    let plain = std::path::PathBuf::from(shown.strip_prefix(r"\\?\").unwrap_or(&shown));
    url::Url::from_file_path(&plain).map(|u| u.to_string()).unwrap_or_else(|_| format!("file://{shown}"))
}

/// A URL as given, or a page on disk (relative to `cwd`) as a `file://` URL.
pub fn resolve_page(page: &str, cwd: &Path) -> Result<String, String> {
    if page.contains("://") {
        return Ok(page.to_string());
    }
    cwd.join(page).canonicalize().map(|p| file_url(&p)).map_err(|_| format!("No page at {page}"))
}

/// `WIDTHxHEIGHT`.
pub fn parse_viewport(s: &str) -> Option<Viewport> {
    let (w, h) = s.split_once('x')?;
    Some(Viewport { width: w.trim().parse().ok()?, height: h.trim().parse().ok()? })
}

/// Let the page finish arriving: lazy images loaded (below the fold they would
/// capture as blank boxes), fonts ready, and a short beat for late scripts.
///
/// Lazy images are loaded by scrolling them into view, never by rewriting
/// their `loading` attribute: a framework that has not hydrated yet compares
/// the server's markup with the DOM, and a changed attribute is a hydration
/// mismatch in the page under test. See [`SETTLE_JS`].
pub fn settle(page: &mut Page<'_>) {
    let _ = page.evaluate(SETTLE_JS);
}

/// The script behind [`settle`]. It changes nothing in the DOM. For each lazy
/// image that has not loaded and has a layout box, it scrolls the image into
/// view (the page and any scroll container around it, which is what a
/// full-page capture shows), unless an earlier step already brought it into
/// view. An `IntersectionObserver` with no margin records which images have
/// been in view, and the browser starts the load for those itself. Every
/// scroll position is then put back at once, containers inside shadow roots
/// included (a smooth scroll back could still be moving at capture time), and
/// `settle` waits for those images and every other unfinished image, five
/// seconds at most, then fonts, then a short beat. A lazy image no scroll
/// brings into view (in a hidden or clipped box) is not in a capture either,
/// so it is not waited on.
pub const SETTLE_JS: &str = r#"(async () => {
  const frame = () => new Promise((r) => requestAnimationFrame(() => setTimeout(r, 0)));
  const loaded = (img) => img.complete ? null : new Promise((r) => {
    img.addEventListener('load', r, { once: true });
    img.addEventListener('error', r, { once: true });
    setTimeout(r, 5000);
  });
  const lazy = [...document.images].filter((i) => i.loading === 'lazy' && !i.complete && i.getClientRects().length > 0);
  const shown = new Set();
  if (lazy.length) {
    // Up through slots and shadow hosts too: scrollIntoView moves a scroll container inside a shadow root.
    const up = (n) => n.assignedSlot || n.parentElement || (n.parentNode && n.parentNode.host) || null;
    const scrolled = new Map();
    const remember = (el) => { if (!scrolled.has(el)) scrolled.set(el, [el.scrollLeft, el.scrollTop]); };
    remember(document.scrollingElement || document.documentElement);
    for (const img of lazy) {
      for (let el = up(img); el; el = up(el)) {
        if (el.scrollHeight > el.clientHeight || el.scrollWidth > el.clientWidth) remember(el);
      }
    }
    const io = new IntersectionObserver((entries) => {
      for (const e of entries) if (e.isIntersecting) shown.add(e.target);
    });
    lazy.forEach((i) => io.observe(i));
    await frame(); await frame();
    for (const img of lazy) {
      if (shown.has(img) || img.complete) continue;
      img.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
      await frame(); await frame();
    }
    io.disconnect();
    // Instant, so a page with `scroll-behavior: smooth` is not still scrolling back at capture time.
    for (const [el, [left, top]] of scrolled) el.scrollTo({ left, top, behavior: 'instant' });
  }
  await Promise.all([...[...document.images].filter((i) => i.loading !== 'lazy'), ...shown].map(loaded));
  await document.fonts.ready;
  await new Promise((r) => setTimeout(r, 400));
})()"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_local_target_accepts_only_local_file_and_loopback_urls() {
        for ok in [
            "file:///Users/alice/site/index.html",
            "file:///C:/Users/alice/index.html",
            "file://localhost/Users/alice/index.html",
            "http://localhost:3000/app",
            "https://LOCALHOST:8443/",
            "http://127.0.0.1:5173/",
            "http://127.0.0.2:8080/page",
            "https://[::1]:3000/dashboard",
        ] {
            assert!(is_local_target(ok), "expected local target: {ok}");
        }

        for bad in [
            "",
            "not-a-url",
            "https://example.com/",
            "http://example.com:3000/",
            "http://evil.localhost:3000/",
            "http://localhost.evil.com/",
            "http://127.0.0.1.nip.io/",
            "http://0.0.0.0:3000/",
            "http://192.168.1.10:3000/",
            "http://10.0.0.5/",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::]:3000/",
            "http://[::ffff:127.0.0.1]:3000/",
            "file://evil.com/share/index.html",
            "file://192.168.1.5/share/index.html",
            "data:text/html,<h1>hi</h1>",
            "javascript:alert(1)",
            "about:blank",
            "ws://127.0.0.1:9222/",
        ] {
            assert!(!is_local_target(bad), "must reject non-local target: {bad}");
        }
    }

    #[test]
    fn allow_no_sandbox_requires_seatbelt_and_local_target_unless_explicit() {
        // Unsandboxed host never auto-disables Chrome's sandbox, even for local files.
        assert!(!allow_no_sandbox_for_target(false, false, Some("file:///tmp/index.html")));
        assert!(!allow_no_sandbox_for_target(false, false, Some("http://127.0.0.1:3000/")));
        assert!(!allow_no_sandbox_for_target(false, false, Some("https://example.com/")));
        assert!(!allow_no_sandbox_for_target(false, false, None));

        // Inside macOS Seatbelt: local targets only; missing or remote targets fail closed.
        assert!(allow_no_sandbox_for_target(false, true, Some("file:///tmp/index.html")));
        assert!(allow_no_sandbox_for_target(false, true, Some("http://localhost:3000/")));
        assert!(allow_no_sandbox_for_target(false, true, Some("http://127.0.0.1:5173/")));
        assert!(allow_no_sandbox_for_target(false, true, Some("http://[::1]:8080/")));
        assert!(!allow_no_sandbox_for_target(false, true, None));
        assert!(!allow_no_sandbox_for_target(false, true, Some("https://example.com/")));
        assert!(!allow_no_sandbox_for_target(false, true, Some("http://evil.localhost/")));
        assert!(!allow_no_sandbox_for_target(false, true, Some("file://evil.com/x.html")));

        // Explicit PUPPETEER_DANGEROUS_NO_SANDBOX=true continues to work as before.
        assert!(allow_no_sandbox_for_target(true, false, Some("https://example.com/")));
        assert!(allow_no_sandbox_for_target(true, false, None));
    }
}
