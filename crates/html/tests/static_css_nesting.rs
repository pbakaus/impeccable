use std::path::Path;

use impeccable_html::{detect_html_source, DetectHtmlOptions};

fn detect_ids(style: &str, body: &str) -> Vec<String> {
    let html = format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>t</title>
<style>body{{margin:0;font:16px/1.5 system-ui;background:#fff;color:#111}}
{style}</style></head>
<body>{body}</body></html>"#
    );
    detect_html_source(&html, Path::new("nesting.html"), &DetectHtmlOptions::default())
        .into_iter()
        .map(|f| f.antipattern)
        .collect()
}

const LONG_COPY: &str = "This paragraph is reading copy that is comfortably longer than the characters the text checks ask for before they measure it, with a few more words.";

#[test]
fn nested_descendant_and_combinator_rules_apply() {
    for style in [
        "main { p { font-size: 11px; } }",
        "main { & p { font-size: 11px; } }",
        "main { > p { font-size: 11px; } }",
        "main { & > p { font-size: 11px; } }",
    ] {
        let ids = detect_ids(style, &format!("<main><p>{LONG_COPY}</p></main>"));
        assert!(ids.iter().any(|id| id == "tiny-text"), "{style}: {ids:?}");
    }
}

#[test]
fn nested_ampersand_in_compound_and_prefix_positions() {
    let ids = detect_ids(
        ".card { &.small { font-size: 11px; } }",
        &format!(r#"<p class="card small">{LONG_COPY}</p>"#),
    );
    assert!(ids.iter().any(|id| id == "tiny-text"), "{ids:?}");

    let prefix_ids = detect_ids(
        "p { .tight & { line-height: 1; } }",
        &format!(r#"<div class="tight"><p>{LONG_COPY}</p></div>"#),
    );
    assert!(prefix_ids.iter().any(|id| id == "tight-leading"), "{prefix_ids:?}");
}

#[test]
fn multi_level_nesting_and_selector_lists() {
    let deep = detect_ids(
        "main { section { p { font-size: 11px; } } }",
        &format!("<main><section><p>{LONG_COPY}</p></section></main>"),
    );
    assert!(deep.iter().any(|id| id == "tiny-text"), "{deep:?}");

    let list = detect_ids(
        "main, article { p { font-size: 11px; } }",
        &format!("<article><p>{LONG_COPY}</p></article>"),
    );
    assert!(list.iter().any(|id| id == "tiny-text"), "{list:?}");
}

#[test]
fn nested_conditional_and_layer_at_rules() {
    for style in [
        "p { @media (min-width: 1px) { font-size: 11px; } }",
        "p { @supports (display: grid) { font-size: 11px; } }",
        "@layer base { main { p { font-size: 11px; } } }",
        "main { @layer inner { p { font-size: 11px; } } }",
    ] {
        let ids = detect_ids(style, &format!("<main><p>{LONG_COPY}</p></main>"));
        assert!(ids.iter().any(|id| id == "tiny-text"), "{style}: {ids:?}");
    }
}

#[test]
fn declarations_after_nested_rule_are_preserved() {
    let ids = detect_ids(
        "main { background: #fff; p { font-size: 16px } color: #bbb; }",
        &format!("<main><p>{LONG_COPY}</p></main>"),
    );
    assert!(ids.iter().any(|id| id == "low-contrast"), "{ids:?}");
}

#[test]
fn nested_specificity_and_source_order() {
    // Later declaration after nested rule overrides earlier declaration on parent.
    let ids = detect_ids(
        "main { color: #bbb; p { font-size: 16px; } color: #111; }",
        &format!("<main><p>{LONG_COPY}</p></main>"),
    );
    assert!(
        ids.iter().all(|id| id != "low-contrast"),
        "later color: #111 after nested rule must win: {ids:?}"
    );

    // Higher-specificity nested rule beats lower-specificity flat rule.
    let spec = detect_ids(
        "#hero { p { font-size: 11px; } } p { font-size: 16px; }",
        &format!(r#"<section id="hero"><p>{LONG_COPY}</p></section>"#),
    );
    assert!(spec.iter().any(|id| id == "tiny-text"), "{spec:?}");
}

#[test]
fn nested_hover_is_tagged_as_hover_not_resting() {
    let ids = detect_ids(
        "a { color: #111; &:hover { color: #eee; } }",
        r#"<a href="/go">Readable link label</a>"#,
    );
    assert!(
        ids.iter().all(|id| id != "low-contrast"),
        "nested &:hover must not be scored as resting contrast: {ids:?}"
    );
}

#[test]
fn custom_property_holding_braces_stays_a_declaration() {
    let ids = detect_ids(
        "main { --cfg: { a: 1 }; p { font-size: 11px; } }",
        &format!("<main><p>{LONG_COPY}</p></main>"),
    );
    assert!(ids.iter().any(|id| id == "tiny-text"), "{ids:?}");
}

#[test]
fn ampersand_inside_quoted_attribute_selector_is_not_treated_as_nesting_ref() {
    let ids = detect_ids(
        r#"main { p[data-tag*="a&b"] { font-size: 11px; } }"#,
        &format!(r#"<main><p data-tag="x?a&b">{LONG_COPY}</p></main>"#),
    );
    assert!(ids.iter().any(|id| id == "tiny-text"), "{ids:?}");
}
