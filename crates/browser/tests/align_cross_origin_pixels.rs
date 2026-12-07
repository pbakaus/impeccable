//! `measure align` places a small icon by the pixels already drawn on the page
//! (`browser-bundle/16-instrument-facts.js` `opaque`), in an installed browser.
//! Skips cleanly when there is none.
//!
//! REN-2053, edge 3 of the agent bridge's `browser_look align`: a cross-origin
//! image taints the canvas, so the browser refuses the read; the icon is placed
//! by its box, and nothing new is requested to read it another way. A
//! same-origin icon is the control: its drawing is read.

#[path = "support/http.rs"]
mod http;

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use impeccable_browser::acquire::{launch, settle};
use impeccable_browser::cdp::Viewport;
use impeccable_browser::instruments::capture_instrument_dom;
use impeccable_core::browser::Dom;

/// A 32 px icon whose drawing is the middle 16 px: transparent margins all round.
const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><rect x="8" y="8" width="16" height="16" fill="navy"/></svg>"#;

#[test]
fn a_cross_origin_icons_pixels_are_never_read_or_fetched_again() {
    let cross_requests = Arc::new(AtomicUsize::new(0));
    let counted = cross_requests.clone();
    // One server, two origins: the page on 127.0.0.1, the cross-origin icon on localhost.
    let page_html: Arc<std::sync::OnceLock<String>> = Arc::new(std::sync::OnceLock::new());
    let html = page_html.clone();
    let origin = http::serve(move |path| match path {
        "/" => Some(("text/html; charset=utf-8", html.get().cloned().unwrap_or_default().into_bytes())),
        "/icon.svg?same" => Some(("image/svg+xml", ICON.as_bytes().to_vec())),
        "/icon.svg?cross" => {
            counted.fetch_add(1, Ordering::SeqCst);
            Some(("image/svg+xml", ICON.as_bytes().to_vec()))
        }
        _ => None,
    });
    let cross_origin = origin.replace("127.0.0.1", "localhost");
    page_html
        .set(format!(
            r#"<!doctype html><html><body style="margin:0">
<img id="same" src="/icon.svg?same" alt="" style="position:absolute;left:10px;top:10px;width:32px;height:32px">
<img id="cross" src="{cross_origin}/icon.svg?cross" alt="" style="position:absolute;left:10px;top:60px;width:32px;height:32px">
</body></html>"#
        ))
        .unwrap();

    let env: HashMap<String, String> = std::env::vars().collect();
    let mut browser = match launch(&env) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("skip: no installed browser found ({e})");
            return;
        }
    };
    let mut page = browser.new_page().expect("page");
    page.set_viewport(Viewport { width: 400, height: 300 }).expect("viewport");
    page.goto(&format!("{origin}/"), "load", Duration::from_secs(30)).expect("load");
    settle(&mut page);
    let loaded_before = cross_requests.load(Ordering::SeqCst);
    let dom = capture_instrument_dom(&mut page).expect("capture");
    page.close();
    browser.close();

    let by_id = |id: &str| (1..=dom.snap.len() as u32).find(|&el| dom.attr(el, "id").as_deref() == Some(id)).expect(id);
    let same = dom.drawn_bounds(by_id("same")).expect("the same-origin icon is placed");
    assert_eq!(same.how, "opaque pixels", "the control: a same-origin drawing is read");
    assert!((same.rect.left - 18.0).abs() < 0.5 && (same.rect.right - 34.0).abs() < 0.5, "{:?}", same.rect);
    let cross = dom.drawn_bounds(by_id("cross")).expect("the cross-origin icon is placed");
    assert_eq!(cross.how, "content box", "the browser refused the read: placed by its box");
    assert!((cross.rect.left - 10.0).abs() < 0.5 && (cross.rect.right - 42.0).abs() < 0.5, "{:?}", cross.rect);
    assert_eq!(loaded_before, 1, "the page loaded the icon once");
    assert_eq!(cross_requests.load(Ordering::SeqCst), 1, "measuring loaded nothing more");
}
