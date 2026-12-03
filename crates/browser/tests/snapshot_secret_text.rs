//! The capture's `secret` option, in an installed browser. Skips cleanly when
//! there is none.
//!
//! REN-2053: the agent's `browser_look align` labels findings by an element's
//! text, so the extension captures with `secret` (content-script.js
//! `isSecret`): a one-time-code textarea's text, and an editable secret
//! field's down to its nested elements, are never an element's text; the
//! text around them still is.

use std::collections::HashMap;
use std::time::Duration;

use impeccable_browser::{cdp::Browser, discovery, snapshot_engine};

#[path = "support/http.rs"]
mod http;

const PAGE: &str = r#"<!doctype html><html><body>
<label>Code <textarea autocomplete="one-time-code">918273</textarea></label>
<div contenteditable data-impeccable-secret-field>hunter2 <b>swordfish</b></div>
<p>Plans and pricing</p>
</body></html>"#;

#[test]
fn a_secret_fields_text_is_captured_as_a_bullet() {
    let env: HashMap<String, String> = std::env::vars().collect();
    let Ok(exe) = discovery::find_browser(&env) else {
        eprintln!("skip: no installed browser found");
        return;
    };
    let mut browser = Browser::launch(&exe, &[], false).unwrap_or_else(|e| panic!("launch: {}", e.message));
    let origin = http::serve(|path| (path == "/").then(|| ("text/html; charset=utf-8", PAGE.as_bytes().to_vec())));
    let mut page = browser.new_page().unwrap();
    page.goto(&format!("{origin}/"), "load", Duration::from_secs(15)).unwrap();
    snapshot_engine::ensure_snapshot_js(&mut page).unwrap();
    let secret = "el => el.tagName === 'TEXTAREA' && el.getAttribute('autocomplete') === 'one-time-code' || el.hasAttribute('data-impeccable-secret-field')";
    let json = page
        .evaluate_value(&format!("window.__impeccableSnapshot.capture({{ secret: {secret} }}).json"))
        .expect("capture");
    let plain = page.evaluate_value("window.__impeccableSnapshot.capture().json").expect("capture");
    page.close();
    // The elements' text, which a finding's label reads (align.rs `label_of`); the document's own HTML and body text
    // stay in the capture for the detector's rules, and never reach a finding.
    let els = |s: &serde_json::Value| -> String {
        let v: serde_json::Value = serde_json::from_str(s.as_str().expect("json")).expect("capture json");
        v["els"].to_string()
    };
    let (json, plain) = (els(&json), els(&plain));
    for value in ["918273", "hunter2", "swordfish"] {
        assert!(!json.contains(value), "{value} captured: {json}");
        assert!(plain.contains(value), "the control: without `secret`, {value} is captured");
    }
    assert!(json.contains("Plans and pricing") && json.contains("Code "), "the text around them is captured");
    assert_eq!(json.matches('•').count(), 3, "one bullet a hidden text node: {json}");
}
