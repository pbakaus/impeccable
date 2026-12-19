//! `acquire::settle` loads lazy images for a capture without touching the
//! page's markup. A framework that hydrates after `load` compares the server's
//! attributes with the DOM, so rewriting `loading="lazy"` to `eager` was a
//! hydration mismatch in the page under test (issue #2252). Skips cleanly when
//! no browser is installed.

#[path = "support/http.rs"]
mod http;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use impeccable_browser::acquire::settle;
use impeccable_browser::{cdp::Browser, discovery};
use serde_json::{json, Value};

const PICTURE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30"><rect width="40" height="30" fill="navy"/></svg>"#;

/// The issue's repro: a lazy image already in view, and an observer that logs
/// every change to its `loading` attribute.
const OBSERVED: &str = r#"<!doctype html><meta charset="utf-8">
<img id="sample" loading="lazy" alt="" width="1" height="1"
     src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==">
<pre id="log"></pre>
<script>
  const img = document.querySelector('#sample')
  const log = document.querySelector('#log')
  log.textContent = img.loading
  new MutationObserver(() => {
    log.textContent += ' -> ' + img.loading
  }).observe(img, { attributeFilter: ['loading'] })
</script>"#;

/// Lazy images far below the fold, at two depths, one inside a hidden box
/// that no scroll reaches, and an observer that logs any attribute change on
/// any of them.
const FAR: &str = r#"<!doctype html><html><body style="margin:0;height:12000px;position:relative">
<img id="near" loading="lazy" src="/near.svg" alt="" width="40" height="30">
<img id="far" loading="lazy" src="/far.svg" alt="" width="40" height="30" style="position:absolute;top:6000px;left:0">
<img id="farther" loading="lazy" src="/farther.svg" alt="" width="40" height="30" style="position:absolute;top:11000px;left:0">
<div style="display:none"><img id="hidden" loading="lazy" src="/hidden.svg" alt="" width="40" height="30"></div>
<script>
  window.__changes = []
  new MutationObserver((records) => {
    for (const r of records) window.__changes.push(r.target.id + ':' + r.attributeName)
  }).observe(document.body, { subtree: true, attributes: true })
</script>
</body></html>"#;

fn browser() -> Option<Browser> {
    let env: HashMap<String, String> = std::env::vars().collect();
    let Ok(exe) = discovery::find_browser(&env) else {
        eprintln!("skip: no installed browser found");
        return None;
    };
    Browser::launch(&exe, &[], false)
        .map_err(|e| eprintln!("skip: could not launch browser: {}", e.message))
        .ok()
}

fn serve() -> String {
    http::serve(|path| match path {
        "/observed" => Some(("text/html; charset=utf-8", OBSERVED.as_bytes().to_vec())),
        "/far" => Some(("text/html; charset=utf-8", FAR.as_bytes().to_vec())),
        "/near.svg" | "/far.svg" | "/farther.svg" | "/hidden.svg" => {
            Some(("image/svg+xml", PICTURE.as_bytes().to_vec()))
        }
        _ => None,
    })
}

#[test]
fn settle_leaves_the_loading_attribute_alone() {
    let Some(mut browser) = browser() else { return };
    let origin = serve();
    let mut page = browser.new_page().unwrap();
    page.goto(&format!("{origin}/observed"), "load", Duration::from_secs(15)).unwrap();
    settle(&mut page);

    let read = page
        .evaluate_value("({ log: document.querySelector('#log').textContent, loading: document.querySelector('#sample').getAttribute('loading') })")
        .unwrap();
    assert_eq!(read, json!({ "log": "lazy", "loading": "lazy" }));

    page.close();
    browser.close();
}

#[test]
fn settle_still_loads_lazy_images_below_the_fold() {
    let Some(mut browser) = browser() else { return };
    let origin = serve();
    let mut page = browser.new_page().unwrap();
    page.goto(&format!("{origin}/far"), "load", Duration::from_secs(15)).unwrap();

    // Before settling, the browser has not requested the far images.
    let before = page.evaluate_value("document.querySelector('#far').complete").unwrap();
    assert_eq!(before, Value::Bool(false), "the far image should start unloaded");

    let started = Instant::now();
    settle(&mut page);
    let took = started.elapsed();

    let read = page
        .evaluate_value(
            "(() => { const s = (id) => { const i = document.getElementById(id); return [i.complete, i.naturalWidth, i.getAttribute('loading')]; }; \
             return { near: s('near'), far: s('far'), farther: s('farther'), hidden: s('hidden'), scrollY: window.scrollY, changes: window.__changes }; })()",
        )
        .unwrap();
    assert_eq!(read["near"], json!([true, 40, "lazy"]));
    assert_eq!(read["far"], json!([true, 40, "lazy"]));
    assert_eq!(read["farther"], json!([true, 40, "lazy"]));
    // No scroll reaches the hidden image, so it stays unrequested.
    assert_eq!(read["hidden"], json!([false, 0, "lazy"]));
    // The page is back where it was, and no attribute changed anywhere.
    assert_eq!(read["scrollY"], json!(0));
    assert_eq!(read["changes"], json!([]));
    // Waiting on the hidden image would cost the full five-second cap.
    assert!(took < Duration::from_secs(4), "settle took {took:?}");

    page.close();
    browser.close();
}
