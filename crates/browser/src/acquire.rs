//! Page acquisition shared by the verbs that look at a rendered page
//! (`first-viewport`, `shot`, `measure`): find and launch a browser, turn a
//! path or URL into something to load, and let a loaded page settle.

use std::collections::HashMap;
use std::path::Path;

use crate::cdp::{default_chrome_args, Browser, Page, Viewport};
use crate::discovery;

/// Launch a headless browser from the environment's discovery and sandbox
/// settings (`CI`, `PUPPETEER_DANGEROUS_NO_SANDBOX`).
pub fn launch(env: &HashMap<String, String>) -> Result<Browser, String> {
    let exe = discovery::find_browser(env)?;
    let mut user_args: Vec<String> = Vec::new();
    if env.get("CI").map(|v| !v.is_empty()).unwrap_or(false) {
        user_args.push("--no-sandbox".into());
        user_args.push("--disable-setuid-sandbox".into());
    }
    let dangerous = env.get("PUPPETEER_DANGEROUS_NO_SANDBOX").map(String::as_str) == Some("true");
    let _ = default_chrome_args(&user_args, dangerous);
    Browser::launch(&exe, &user_args, dangerous).map_err(|e| e.message)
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
pub fn settle(page: &mut Page<'_>) {
    let _ = page.evaluate(
        "(async () => { for (const i of document.querySelectorAll('img[loading=lazy]')) i.loading = 'eager'; \
         await Promise.all([...document.images].map((i) => i.complete ? null : new Promise((r) => { i.addEventListener('load', r, { once: true }); i.addEventListener('error', r, { once: true }); setTimeout(r, 5000); }))); \
         await document.fonts.ready; await new Promise((r) => setTimeout(r, 400)); })()",
    );
}
