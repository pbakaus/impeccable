//! The static cascade sorts by cascade layer before specificity, as a browser
//! does (CSS Cascade 5, 6.1). Flattened layers picked the wrong winner in both
//! directions: text a layered page paints pale was passed, and a pale color an
//! unlayered rule or a later layer overrides was reported.
//!
//! Every color below fails on white, so the `low-contrast` snippet names the
//! declaration that won.

use impeccable_html::{detect_html_source, DetectHtmlOptions};
use std::path::Path;

/// The text colors `low-contrast` reports on the page, in order.
fn inks(head: &str, body: &str, path: &Path) -> Vec<String> {
    let html = format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>t</title>{head}</head><body><main>{body}</main></body></html>"#
    );
    detect_html_source(&html, path, &DetectHtmlOptions::default())
        .into_iter()
        .filter(|f| f.antipattern == "low-contrast")
        .filter_map(|f| {
            let at = f.snippet.find("text #")? + "text ".len();
            Some(f.snippet[at..at + 7].to_string())
        })
        .collect()
}

const COPY: &str = r#"<div class="card"><p class="note" id="note">Reading copy long enough to be measured.</p></div>"#;

/// The color the paragraph in [`COPY`] ends up with.
fn ink(css: &str) -> String {
    let found = inks(&format!("<style>{css}</style>"), COPY, Path::new("layers.html"));
    assert_eq!(found.len(), 1, "{css}: {found:?}");
    found[0].clone()
}

#[test]
fn an_unlayered_rule_beats_a_layered_one_of_higher_specificity() {
    assert_eq!(ink("@layer base { #note { color: #b1b1b1 } } .note { color: #c2c2c2 }"), "#c2c2c2");
    assert_eq!(ink(".note { color: #c2c2c2 } @layer base { #note { color: #b1b1b1 } }"), "#c2c2c2");
}

#[test]
fn a_later_layer_wins_whatever_the_specificity_and_source_order() {
    assert_eq!(
        ink("@layer base { .card #note { color: #b1b1b1 } } @layer utilities { .note { color: #c2c2c2 } }"),
        "#c2c2c2"
    );
    // The statement sets the order; a comment in it is not part of a name.
    assert_eq!(
        ink("@layer reset, base /* tags */, utilities; @layer utilities { .note { color: #c2c2c2 } } @layer base { .note { color: #b1b1b1 } }"),
        "#c2c2c2"
    );
    // So does the first block to name a layer; naming it again moves nothing.
    assert_eq!(
        ink("@layer a { p { color: #b1b1b1 } } @layer b { p { color: #c2c2c2 } } @layer a { p { color: #d3d3d3 } } @layer b, a;"),
        "#c2c2c2"
    );
}

#[test]
fn specificity_and_order_still_decide_inside_one_layer() {
    assert_eq!(
        ink("@layer a { #note { color: #b1b1b1 } } @layer a { .note { color: #c2c2c2 } }"),
        "#b1b1b1"
    );
    assert_eq!(ink("@layer a { .note { color: #b1b1b1 } .note { color: #c2c2c2 } }"), "#c2c2c2");
}

#[test]
fn important_reverses_the_layer_order() {
    assert_eq!(
        ink("@layer a { .note { color: #b1b1b1 !important } } @layer b { #note { color: #c2c2c2 !important } }"),
        "#b1b1b1"
    );
    assert_eq!(
        ink("@layer a { .note { color: #b1b1b1 !important } } #note { color: #c2c2c2 !important }"),
        "#b1b1b1"
    );
}

#[test]
fn a_layers_own_rules_beat_its_sublayers() {
    assert_eq!(
        ink("@layer a { .note { color: #b1b1b1 } @layer b { #note { color: #c2c2c2 } } }"),
        "#b1b1b1"
    );
    // `a.b` is the sublayer, and it stays below the layer after `a`.
    assert_eq!(
        ink("@layer a, z; @layer z { p { color: #d3d3d3 } } @layer a.b { #note { color: #c2c2c2 } }"),
        "#d3d3d3"
    );
    assert_eq!(
        ink("@layer a { @layer b, c; } @layer a.c { p { color: #b1b1b1 } } @layer a.b { #note { color: #c2c2c2 } }"),
        "#b1b1b1"
    );
    // A `b` at the top is not the `b` inside `a`.
    assert_eq!(
        ink("@layer a.b, b; @layer b { p { color: #b1b1b1 } } @layer a { @layer b { #note { color: #c2c2c2 } } }"),
        "#b1b1b1"
    );
}

#[test]
fn every_anonymous_layer_is_its_own() {
    assert_eq!(
        ink("@layer { #note { color: #b1b1b1 } } @layer { .note { color: #c2c2c2 } }"),
        "#c2c2c2"
    );
}

#[test]
fn a_layer_nested_in_a_style_rule_counts() {
    assert_eq!(
        ink(".card { p { color: #c2c2c2 } @layer a { #note { color: #b1b1b1 } } }"),
        "#c2c2c2"
    );
    // A statement is invalid there and sets no order.
    assert_eq!(
        ink(".card { @layer b, a; } @layer a { #note { color: #b1b1b1 } } @layer b { p { color: #c2c2c2 } }"),
        "#c2c2c2"
    );
}

#[test]
fn a_style_attribute_beats_every_layer() {
    let found = |css: &str, style: &str| {
        inks(
            &format!("<style>{css}</style>"),
            &format!(r#"<p id="note" style="{style}">Reading copy long enough to be measured.</p>"#),
            Path::new("layers.html"),
        )
    };
    assert_eq!(
        found("@layer a { #note { color: #a0a0a0 } } #note { color: #b1b1b1 }", "color: #c2c2c2"),
        ["#c2c2c2"]
    );
    assert_eq!(
        found("@layer a { #note { color: #b1b1b1 !important } }", "color: #c2c2c2 !important"),
        ["#c2c2c2"]
    );
}

#[test]
fn a_layer_named_only_under_an_inactive_media_query_sets_no_order() {
    assert_eq!(
        ink("@media print { @layer b, a; } @layer a { #note { color: #b1b1b1 } } @layer b { p { color: #c2c2c2 } }"),
        "#c2c2c2"
    );
}

#[test]
fn a_malformed_layer_prelude_drops_the_whole_rule() {
    // A statement a browser drops sets no order, so the blocks do.
    for prelude in ["b,,a", "b, a,", ",b, a", "b x, a", "b . x, a", "b., a", "b, 1a", "b, a {}"] {
        let end = if prelude.ends_with('}') { "" } else { ";" };
        assert_eq!(
            ink(&format!("@layer {prelude}{end} @layer a {{ p {{ color: #b1b1b1 }} }} @layer b {{ p {{ color: #c2c2c2 }} }}")),
            "#c2c2c2",
            "@layer {prelude}"
        );
    }
    // A block takes one name at most, and its rules go with it.
    for prelude in ["a, b", "a,", "a . b", "1a"] {
        assert_eq!(
            ink(&format!("p {{ color: #c2c2c2 }} @layer {prelude} {{ p {{ color: #b1b1b1 !important }} }}")),
            "#c2c2c2",
            "@layer {prelude} {{}}"
        );
    }
}

#[test]
fn custom_properties_follow_the_layers() {
    assert_eq!(
        ink("@layer base, theme; @layer theme { :root { --ink: #c2c2c2 } } @layer base { html:root { --ink: #b1b1b1 } } p { color: var(--ink) }"),
        "#c2c2c2"
    );
}

#[test]
fn hover_and_placeholder_rules_follow_the_layers() {
    // The unlayered resting color outranks the layered hover, so the link
    // never turns pale.
    let link = r##"<a class="cta" href="#">Buy the annual plan today</a>"##;
    let hover = |css: &str| {
        inks(&format!("<style>.cta {{ background: #fff }} {css}</style>"), link, Path::new("layers.html"))
    };
    assert_eq!(hover("@layer a { .cta { color: #222 } .cta:hover { color: #c2c2c2 } }"), ["#c2c2c2"]);
    assert!(hover("@layer a { .cta:hover { color: #c2c2c2 } } .cta { color: #222 }").is_empty());

    let field = r#"<input class="search" id="q" placeholder="Search the archive">"#;
    assert_eq!(
        inks(
            "<style>@layer a { #q::placeholder { color: #222 } } .search::placeholder { color: #c2c2c2 } input { background: #fff; font-size: 16px; width: 200px; height: 40px }</style>",
            field,
            Path::new("layers.html"),
        ),
        ["#c2c2c2"]
    );
}

#[test]
fn sheets_share_one_layer_order() {
    // The order the first sheet sets holds in the next, also when a sheet
    // from another directory is parsed on its own.
    let dir = std::env::temp_dir().join(format!("impeccable-layers-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("css")).unwrap();
    std::fs::write(
        dir.join("css/app.css"),
        "@layer utilities { .note { color: #c2c2c2 } } @layer base { #note { color: #b1b1b1 } }",
    )
    .unwrap();
    let order = "<style>@layer base, utilities;</style>";
    let same_page = inks(
        &format!("{order}<style>@layer utilities {{ .note {{ color: #c2c2c2 }} }} @layer base {{ #note {{ color: #b1b1b1 }} }}</style>"),
        COPY,
        &dir.join("index.html"),
    );
    let linked = inks(
        &format!(r#"{order}<link rel="stylesheet" href="css/app.css">"#),
        COPY,
        &dir.join("index.html"),
    );
    // A sheet linked before the statement has set the order already.
    let linked_first = inks(
        &format!(r#"<link rel="stylesheet" href="css/app.css">{order}"#),
        COPY,
        &dir.join("index.html"),
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(same_page, ["#c2c2c2"]);
    assert_eq!(linked, ["#c2c2c2"]);
    assert_eq!(linked_first, ["#b1b1b1"]);
}
