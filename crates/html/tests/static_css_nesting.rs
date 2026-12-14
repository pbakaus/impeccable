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

#[test]
fn selector_list_parent_uses_strongest_argument_specificity() {
    let rules = impeccable_html::cascade::collect_static_css_rules(
        "#hero, .card { p { font-size: 11px; } } #hero p { font-size: 16px; }",
    );
    let nested = rules
        .iter()
        .find(|r| r.selector.contains(":is("))
        .expect("nested rule");
    assert_eq!(nested.specificity, [1, 0, 1], "got {:?}", nested.specificity);

    // Later flat `#hero p` ties [1,0,1] and wins by source order -> no tiny-text.
    let ids = detect_ids(
        "#hero, .card { p { font-size: 11px; } } #hero p { font-size: 16px; }",
        &format!(r#"<section id="hero"><p>{LONG_COPY}</p></section>"#),
    );
    assert!(
        ids.iter().all(|id| id != "tiny-text"),
        "later flat rule with equal specificity must win: {ids:?}"
    );
}

#[test]
fn mixed_hover_and_resting_parent_list_preserves_resting_branch() {
    let rules = impeccable_html::cascade::collect_static_css_rules(
        ".card:hover, .panel { p { font-size: 11px; } }",
    );
    assert!(
        rules.iter().any(|r| r.selector == ".panel p" && !r.is_hover),
        "expected resting `.panel p` rule, got {rules:?}"
    );
    assert!(
        rules.iter().any(|r| r.selector == ".card:hover p" && r.is_hover),
        "expected hovered `.card:hover p` rule, got {rules:?}"
    );

    let ids = detect_ids(
        ".card:hover, .panel { p { font-size: 11px; } }",
        &format!(r#"<div class="panel"><p>{LONG_COPY}</p></div>"#),
    );
    assert!(
        ids.iter().any(|id| id == "tiny-text"),
        "resting `.panel p` must keep its font-size: {ids:?}"
    );
}

#[test]
fn bare_type_parent_wraps_with_is_when_preceded_by_compound_token() {
    let rules = impeccable_html::cascade::collect_static_css_rules(
        "p { p& { font-size: 11px; } .lead& { font-size: 11px; } }",
    );
    let type_rule = rules
        .iter()
        .find(|r| r.selector == "p:is(p)")
        .expect("p:is(p) rule");
    assert_eq!(type_rule.specificity, [0, 0, 2]);

    let class_rule = rules
        .iter()
        .find(|r| r.selector == ".lead:is(p)")
        .expect(".lead:is(p) rule");
    assert_eq!(class_rule.specificity, [0, 1, 1]);

    let ids = detect_ids(
        "p { p& { font-size: 11px; } }",
        &format!("<p>{LONG_COPY}</p>"),
    );
    assert!(
        ids.iter().any(|id| id == "tiny-text"),
        "`p {{ p& {{ ... }} }}` must match `<p>`: {ids:?}"
    );
}

#[test]
fn exponential_ampersand_nesting_is_bounded_without_oom() {
    // 35 nested `& &` levels would exceed 2^35 bytes without an output size cap.
    let mut css = String::from(".a { ");
    for _ in 0..35 {
        css.push_str("& & { ");
    }
    css.push_str("font-size: 11px;");
    for _ in 0..36 {
        css.push_str(" }");
    }
    css.push_str(" main { p { font-size: 11px; } }");

    let rules = impeccable_html::cascade::collect_static_css_rules(&css);
    assert!(
        rules.iter().all(|r| r.selector.len() <= 4096),
        "all emitted selectors must stay within byte budget"
    );
    assert!(
        rules.iter().any(|r| r.selector == "main p"),
        "following valid nested rule must still be collected"
    );
}
