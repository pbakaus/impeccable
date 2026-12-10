//! `hover-layout-shift` in an installed browser: forced `:hover`
//! and `:focus` on every control of `tests/fixtures/hover-layout-shift/`.
//! Each `#flag-*` control moves layout in a state and is reported once; each
//! `#pass-*` control changes paint or transform only and is not. Skips
//! cleanly when there is no browser.

#[path = "support/http.rs"]
mod http;

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use impeccable_browser::acquire::launch;
use impeccable_browser::{hover_shift, snapshot_engine, BrowserEngine};
use impeccable_detect::engines::{ScanOptions, UrlEngine};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/hover-layout-shift").join(name))
        .expect("fixture")
}

/// A page of `n` nav links whose hover adds padding: every one shifts.
fn many(n: usize) -> Vec<u8> {
    let links: String = (0..n).map(|i| format!("<a href=\"#l{i}\">Link {i}</a>")).collect();
    format!(
        "<!doctype html><html lang=en><head><meta charset=utf-8><title>Many</title><style>nav{{display:flex;flex-wrap:wrap;gap:8px}}a{{padding:4px}}a:hover{{padding:4px 10px}}</style></head><body><nav>{links}</nav></body></html>"
    )
    .into_bytes()
}

fn browser_env() -> Option<HashMap<String, String>> {
    let env: HashMap<String, String> = std::env::vars().collect();
    if impeccable_browser::discovery::find_browser(&env).is_err() {
        eprintln!("skip: no installed browser found");
        return None;
    }
    Some(env)
}

/// A page whose shifting controls carry `data-impeccable-ignore` waivers (direct
/// rule id, ancestor `*`, and an unrelated rule that must still report).
fn waived() -> Vec<u8> {
    concat!(
        "<!doctype html><html lang=en><head><meta charset=utf-8><title>Waived</title>",
        "<style>body{display:flex;gap:8px;padding:16px}button{border:0;padding:8px 12px}",
        "button:hover{border:3px solid #111}</style></head><body>",
        "<button id=\"waived-direct\" data-impeccable-ignore=\"hover-layout-shift\">Direct</button>",
        "<div data-impeccable-ignore=\"*\"><button id=\"waived-ancestor\">Ancestor</button></div>",
        "<button id=\"waived-empty\" data-impeccable-ignore=\"\">Empty</button>",
        "<button id=\"other-rule\" data-impeccable-ignore=\"low-contrast\">Other</button>",
        "</body></html>",
    )
    .as_bytes()
    .to_vec()
}

fn origin() -> String {
    http::serve(|path| match path {
        "/states.html" => Some(("text/html; charset=utf-8", fixture("states.html"))),
        "/many.html" => Some(("text/html; charset=utf-8", many(80))),
        "/waived.html" => Some(("text/html; charset=utf-8", waived())),
        _ => None,
    })
}

#[test]
fn layout_that_moves_on_hover_or_focus_is_reported_once_per_control() {
    let Some(env) = browser_env() else { return };
    let url = format!("{}/states.html", origin());
    let scan = BrowserEngine::new(env).detect_url_scan(&url, &ScanOptions::default()).expect("scan");
    let shifts: Vec<(String, String)> = scan
        .findings
        .iter()
        .filter(|f| f.antipattern == hover_shift::RULE)
        .map(|f| (f.extras.get("selector").and_then(|s| s.as_str()).unwrap_or("").to_string(), f.snippet.clone()))
        .collect();
    assert!(
        !scan.notes.iter().any(|n| n.contains(hover_shift::RULE)),
        "the pass covered every control: {:?}",
        scan.notes
    );
    let mut flagged: Vec<&str> = shifts.iter().map(|(s, _)| s.as_str()).collect();
    flagged.sort();
    assert_eq!(
        flagged,
        [
            "#flag-bold-hover",
            "#flag-border-hover",
            "#flag-focus-border",
            "#flag-margin-hover",
            "#flag-padding-hover",
            "#flag-size-hover"
        ],
        "{shifts:#?}"
    );
    let said = |sel: &str| shifts.iter().find(|(s, _)| s == sel).map(|(_, m)| m.as_str()).unwrap();
    assert_eq!(
        said("#flag-border-hover"),
        "Hovering \"Get started\" resizes it by 4px and moves 2 siblings by 4px: its border goes from 0px to 2px. Keep a border of the same width at rest (transparent) and change only its color."
    );
    assert!(said("#flag-focus-border").starts_with("Focusing \"Subscribe\""), "{shifts:#?}");
    assert!(said("#flag-bold-hover").contains("its text weight goes from 400 to 700"), "{shifts:#?}");
    assert!(said("#flag-padding-hover").contains("its padding changes by 8px"), "{shifts:#?}");
    assert!(said("#flag-margin-hover").contains("its margin changes by 10px"), "{shifts:#?}");
    assert!(said("#flag-size-hover").contains("its font size goes from 16px to 19px"), "{shifts:#?}");
}

#[test]
fn the_page_is_put_back_and_a_second_pass_reads_the_same() {
    let Some(env) = browser_env() else { return };
    let url = format!("{}/states.html", origin());
    let mut browser = launch(&env).expect("launch");
    let mut page = browser.new_page().expect("page");
    page.goto(&url, "load", Duration::from_secs(30)).expect("load");
    snapshot_engine::ensure_snapshot_js(&mut page).expect("snapshot script");
    let base = snapshot_engine::parse_snapshot(&snapshot_engine::capture_snapshot_json(&mut page).expect("capture"))
        .expect("parse");
    let first = hover_shift::run(&mut page, &base).expect("first pass");
    let rest = page
        .evaluate_value(
            "(() => { const b = getComputedStyle(document.querySelector('#flag-border-hover')); const p = getComputedStyle(document.querySelector('#pass-paint')); return [b.borderTopWidth, p.backgroundColor, b.transitionDuration, typeof globalThis.__impeccableHoverShift]; })()",
        )
        .expect("read");
    let second = hover_shift::run(&mut page, &base).expect("second pass");
    page.close();
    browser.close();
    assert_eq!(rest, serde_json::json!(["0px", "rgb(238, 238, 238)", "0s", "undefined"]));
    assert_eq!(first.findings, second.findings);
    assert_eq!(first.findings.len(), 6);
    assert_eq!((first.measured, first.shown), (first.shown, 15));
}

#[test]
fn a_page_with_more_controls_than_the_cap_says_what_it_left_out() {
    let Some(env) = browser_env() else { return };
    let url = format!("{}/many.html", origin());
    let scan = BrowserEngine::new(env).detect_url_scan(&url, &ScanOptions::default()).expect("scan");
    let shifts: Vec<&str> =
        scan.findings.iter().filter(|f| f.antipattern == hover_shift::RULE).map(|f| f.snippet.as_str()).collect();
    assert!(
        !shifts.is_empty() && shifts.len() <= hover_shift::CAP,
        "expected 1..={} findings, got {}: {shifts:#?}",
        hover_shift::CAP,
        shifts.len()
    );
    let checked = shifts.len();
    let expected_suffix = format!("(Checked the first {checked} of 80 controls on the page.)");
    assert!(shifts.iter().all(|s| s.ends_with(&expected_suffix)), "{shifts:#?}");
    let expected_why = if checked == hover_shift::CAP {
        format!("it checks at most {} per page", hover_shift::CAP)
    } else {
        format!("the check's {}ms budget ran out", hover_shift::BUDGET.as_millis())
    };
    assert_eq!(
        scan.notes.iter().filter(|n| n.contains(hover_shift::RULE)).collect::<Vec<_>>(),
        [&format!("Capture note: hover-layout-shift hovered and focused the first {checked} of 80 controls on {url} ({expected_why}); the rest were not checked.")]
    );
}

#[test]
fn data_impeccable_ignore_waives_controls_and_subtrees() {
    let Some(env) = browser_env() else { return };
    let url = format!("{}/waived.html", origin());
    let scan = BrowserEngine::new(env).detect_url_scan(&url, &ScanOptions::default()).expect("scan");
    let flagged: Vec<&str> = scan
        .findings
        .iter()
        .filter(|f| f.antipattern == hover_shift::RULE)
        .filter_map(|f| f.extras.get("selector").and_then(|s| s.as_str()))
        .collect();
    assert_eq!(flagged, ["#other-rule"], "only the unwaived control should report: {:?}", scan.findings);
}
