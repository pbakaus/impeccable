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

/// A page opened on a deep fragment: one lazy image far above where it opens,
/// one far down inside a scrolling box near it, and one slotted into a
/// scrolling box inside a shadow root. A full-page capture shows all three.
/// The image above sits at 4000 px, beyond Chrome's lazy-load distance from
/// both the top (where parsing starts) and the fragment at 9500 px, so it is
/// unloaded when settle starts. The test turns on smooth scrolling once the
/// page is open.
const DEEP: &str = r#"<!doctype html><html><body style="margin:0;height:13000px;position:relative">
<img id="above" loading="lazy" src="/above.svg" alt="" width="40" height="30" style="position:absolute;top:4000px;left:0">
<div id="anchor" style="position:absolute;top:9500px">Deep</div>
<div id="box" style="position:absolute;top:9600px;left:0;width:300px;height:200px;overflow:auto">
  <div style="height:5000px"></div>
  <img id="inbox" loading="lazy" src="/inbox.svg" alt="" width="40" height="30">
</div>
<div id="host" style="position:absolute;top:9820px;left:0">
  <template shadowrootmode="open"><div id="sbox" style="width:300px;height:200px;overflow:auto"><div style="height:5000px"></div><slot name="pic"></slot></div></template>
  <img slot="pic" id="slotted" loading="lazy" src="/slotted.svg" alt="" width="40" height="30">
</div>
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
        "/deep" => Some(("text/html; charset=utf-8", DEEP.as_bytes().to_vec())),
        "/near.svg" | "/far.svg" | "/farther.svg" | "/hidden.svg" | "/above.svg" | "/inbox.svg" | "/slotted.svg" => {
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

#[test]
fn settle_loads_lazy_images_above_a_fragment_and_inside_scrolling_boxes_and_restores_scroll_at_once() {
    let Some(mut browser) = browser() else { return };
    let origin = serve();
    let mut page = browser.new_page().unwrap();
    page.goto(&format!("{origin}/deep#anchor"), "load", Duration::from_secs(15)).unwrap();

    let state = "(() => { const s = (id) => { const i = document.getElementById(id); return [i.complete, i.naturalWidth, i.getAttribute('loading')]; }; \
                 return { above: s('above'), inbox: s('inbox'), slotted: s('slotted'), scrollY: Math.round(window.scrollY), \
                 boxTop: document.getElementById('box').scrollTop, shadowBoxTop: document.getElementById('host').shadowRoot.getElementById('sbox').scrollTop }; })()";
    let before = page.evaluate_value(state).unwrap();
    assert_eq!(before["above"], json!([false, 0, "lazy"]), "the image above the fragment should start unloaded");
    assert_eq!(before["inbox"], json!([false, 0, "lazy"]), "the image deep in the box should start unloaded");
    assert_eq!(before["slotted"], json!([false, 0, "lazy"]), "the slotted image should start unloaded");
    assert!(before["scrollY"].as_f64().unwrap() > 8000.0, "the page should open at the fragment: {before}");
    // Smooth scrolling from here on: restoring the scroll position must not
    // animate, so the page's last scroll event comes well before settle ends
    // (it still waits on fonts and a 400 ms beat after the restore).
    page.evaluate(
        "document.documentElement.style.scrollBehavior = 'smooth'; \
         addEventListener('scroll', () => { window.__lastScroll = performance.now() }, { capture: true })",
    )
    .unwrap();

    settle(&mut page);
    let quiet = page.evaluate_value("performance.now() - window.__lastScroll").unwrap();
    assert!(quiet.as_f64().unwrap() >= 300.0, "the page was still scrolling {quiet} ms before settle ended");

    let after = page.evaluate_value(state).unwrap();
    assert_eq!(after["above"], json!([true, 40, "lazy"]));
    assert_eq!(after["inbox"], json!([true, 40, "lazy"]));
    assert_eq!(after["slotted"], json!([true, 40, "lazy"]));
    // Every scroll position is back where the page had it, already, though the
    // page scrolls smoothly, and inside the shadow root too.
    assert_eq!(after["scrollY"], before["scrollY"]);
    assert_eq!(after["boxTop"], json!(0));
    assert_eq!(after["shadowBoxTop"], json!(0));

    page.close();
    browser.close();
}
