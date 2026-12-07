//! `rem` in the static engine resolves against the `<html>` element's font
//! size, as it does in a browser, not a fixed 16px. Pages that scale the root
//! (`html { font-size: 62.5% }` and friends) were measured wrong in both
//! directions: real tiny text was missed and readable text was flagged.

use impeccable_html::{detect_html_source, DetectHtmlOptions};
use std::path::Path;

const COPY: &str = "This paragraph is reading copy that is comfortably longer than the characters the text checks ask for before they measure it.";

fn tiny_text(style: &str) -> Vec<String> {
    let html = format!(
        "<!DOCTYPE html><html><head><style>{style}</style></head><body><main><p>{COPY}</p></main></body></html>"
    );
    detect_html_source(&html, Path::new("/tmp/root-font-size.html"), &DetectHtmlOptions::default())
        .into_iter()
        .filter(|f| f.antipattern == "tiny-text")
        .map(|f| f.snippet)
        .collect()
}

#[test]
fn rem_reads_a_scaled_down_root() {
    // 62.5% of 16px is 10px, so 1.1rem is 11px: under the floor.
    let found = tiny_text("html { font-size: 62.5%; } p { font-size: 1.1rem; }");
    assert!(found.iter().any(|s| s.contains("11px")), "{found:?}");
    // 1.6rem is 16px.
    let found = tiny_text("html { font-size: 62.5%; } p { font-size: 1.6rem; }");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn rem_reads_a_scaled_up_root() {
    // 125% of 16px is 20px, so 0.7rem is 14px, not 11.2px.
    let found = tiny_text("html { font-size: 125%; } p { font-size: 0.7rem; }");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn rem_on_the_root_itself_reads_the_initial_size() {
    // The root's own `rem` is against the initial 16px: 0.625rem is 10px.
    let found = tiny_text("html { font-size: 0.625rem; } p { font-size: 1.1rem; }");
    assert!(found.iter().any(|s| s.contains("11px")), "{found:?}");
}

#[test]
fn an_unscaled_root_keeps_16px() {
    let found = tiny_text("p { font-size: 0.7rem; }");
    assert!(found.iter().any(|s| s.contains("11.2px")), "{found:?}");
    let found = tiny_text("p { font-size: 1rem; }");
    assert!(found.is_empty(), "{found:?}");
}

fn wide_tracking(style: &str) -> Vec<String> {
    let html = format!(
        "<!DOCTYPE html><html><head><style>{style}</style></head><body><main><p>{COPY}</p></main></body></html>"
    );
    detect_html_source(&html, Path::new("/tmp/root-font-size.html"), &DetectHtmlOptions::default())
        .into_iter()
        .filter(|f| f.antipattern == "wide-tracking")
        .map(|f| f.snippet)
        .collect()
}

#[test]
fn the_roots_own_rem_spacing_reads_its_computed_size() {
    // Only the root's `font-size` reads the initial 16px. Its other `rem`
    // lengths read its own computed 10px: 0.06rem is 0.6px, and the 16px
    // text below inherits that (0.04em), not 0.96px (0.06em).
    let found = wide_tracking("html { font-size: 62.5%; letter-spacing: 0.06rem; } body { font-size: 16px; }");
    assert!(found.is_empty(), "{found:?}");
    // 0.2rem is 2px, 0.125em on that text.
    let found = wide_tracking("html { font-size: 62.5%; letter-spacing: 0.2rem; } body { font-size: 16px; }");
    assert!(found.iter().any(|s| s.contains("0.13em") || s.contains("0.12em")), "{found:?}");
}
