//! The static cascade reads a page's `<style>` elements and local linked
//! stylesheets in document order, as a browser does. It read every `<style>`
//! first and every `<link>` after, so a `<style>` written after a `<link>`
//! lost the ties it wins in the browser: pale text it sets was passed, and a
//! pale color it overrides was reported.
//!
//! Every color below fails on white, so the `low-contrast` snippet names the
//! declaration that won.

use impeccable_html::{detect_html_source, DetectHtmlOptions};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The text color `low-contrast` reports for the paragraph of a page whose
/// `<head>` ends with `head` and whose `<main>` ends with `body`, written next
/// to `sheets` (path, CSS).
fn ink(sheets: &[(&str, &str)], head: &str, body: &str) -> String {
    static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "impeccable-sheet-order-{}-{}",
        std::process::id(),
        NEXT_DIR.fetch_add(1, Ordering::Relaxed)
    ));
    for (path, css) in sheets {
        let file = dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, css).unwrap();
    }
    let html = format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>t</title><style>body{{background:#fff;font:16px/1.5 Georgia,serif}}</style>{head}</head><body><main><p class="note">Reading copy long enough to be measured.</p>{body}</main></body></html>"#
    );
    let found: Vec<String> = detect_html_source(
        &html,
        &dir.join("index.html"),
        &DetectHtmlOptions::default(),
    )
    .into_iter()
    .filter(|f| f.antipattern == "low-contrast")
    .filter_map(|f| {
        let at = f.snippet.find("text #")? + "text ".len();
        Some(f.snippet[at..at + 7].to_string())
    })
    .collect();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(found.len(), 1, "{head} {body}: {found:?}");
    found[0].clone()
}

const LINK_A: &str = r#"<link rel="stylesheet" href="a.css">"#;
const LINK_B: &str = r#"<link rel="stylesheet" href="b.css">"#;

#[test]
fn a_style_after_a_link_wins_a_tie() {
    let a = [("a.css", ".note { color: #b1b1b1 }")];
    assert_eq!(
        ink(
            &a,
            &format!("{LINK_A}<style>.note {{ color: #c2c2c2 }}</style>"),
            ""
        ),
        "#c2c2c2"
    );
    let a = [("a.css", ".note { color: #b1b1b1 !important }")];
    assert_eq!(
        ink(
            &a,
            &format!("{LINK_A}<style>.note {{ color: #c2c2c2 !important }}</style>"),
            ""
        ),
        "#c2c2c2"
    );
}

#[test]
fn a_link_after_a_style_still_wins_a_tie() {
    let a = [("a.css", ".note { color: #b1b1b1 }")];
    assert_eq!(
        ink(
            &a,
            &format!("<style>.note {{ color: #c2c2c2 }}</style>{LINK_A}"),
            ""
        ),
        "#b1b1b1"
    );
}

#[test]
fn styles_and_links_interleave_in_document_order() {
    let ab = [
        ("a.css", ".note { color: #b1b1b1 }"),
        ("b.css", ".note { color: #d3d3d3 }"),
    ];
    assert_eq!(
        ink(
            &ab,
            &format!("{LINK_A}<style>.note {{ color: #c2c2c2 }}</style>{LINK_B}<style>.note {{ color: #e4e4e4 }}</style>"),
            ""
        ),
        "#e4e4e4"
    );
    assert_eq!(
        ink(
            &ab,
            &format!("<style>.note {{ color: #c2c2c2 }}</style>{LINK_A}<style>.note {{ color: #e4e4e4 }}</style>{LINK_B}"),
            ""
        ),
        "#d3d3d3"
    );
}

#[test]
fn sheets_in_the_body_come_after_those_in_the_head() {
    let a = [("a.css", ".note { color: #b1b1b1 }")];
    assert_eq!(
        ink(&a, LINK_A, "<style>.note { color: #c2c2c2 }</style>"),
        "#c2c2c2"
    );
    assert_eq!(
        ink(&a, "<style>.note { color: #c2c2c2 }</style>", LINK_A),
        "#b1b1b1"
    );
}

#[test]
fn a_sheet_from_another_directory_keeps_its_place() {
    let a = [("css/a.css", ".note { color: #b1b1b1 }")];
    let link = r#"<link rel="stylesheet" href="css/a.css">"#;
    assert_eq!(
        ink(
            &a,
            &format!("{link}<style>.note {{ color: #c2c2c2 }}</style>"),
            ""
        ),
        "#c2c2c2"
    );
    assert_eq!(
        ink(
            &a,
            &format!("<style>.note {{ color: #c2c2c2 }}</style>{link}"),
            ""
        ),
        "#b1b1b1"
    );
}

#[test]
fn custom_properties_follow_document_order() {
    let a = [(
        "a.css",
        ":root { --ink: #b1b1b1 } .note { color: var(--ink) }",
    )];
    assert_eq!(
        ink(
            &a,
            &format!("{LINK_A}<style>:root {{ --ink: #c2c2c2 }}</style>"),
            ""
        ),
        "#c2c2c2"
    );
    assert_eq!(
        ink(
            &a,
            &format!("<style>:root {{ --ink: #c2c2c2 }}</style>{LINK_A}"),
            ""
        ),
        "#b1b1b1"
    );
}
