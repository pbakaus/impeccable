use std::path::Path;

use impeccable_html::{detect_html_source, DetectHtmlOptions};

#[test]
fn unstyled_headings_get_browser_ua_sizes() {
    // Exact #1866 repro: headings with no author font-size get browser UA sizes
    // (2em, 1.5em, 1.17em, 1em, 0.83em, 0.67em), so no false flat-type-hierarchy
    // fires, and h6 (10.72px) reports undersized-ui-text.
    let html = r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>t</title>
<style>body{font-family:system-ui,sans-serif;margin:24px}</style></head>
<body><main><h1>Quarterly report</h1><h2>Revenue by region</h2>
<p>Sample paragraph text that is long enough to count as readable body copy on the page.</p>
<h3>Notes</h3><h4>Method</h4><h5>Sources</h5><h6>Footnotes</h6></main></body></html>"#;
    let findings = detect_html_source(html, Path::new("headings.html"), &DetectHtmlOptions::default());
    assert!(
        findings.iter().all(|f| f.antipattern != "flat-type-hierarchy"),
        "unstyled h1-h6 must not trigger false flat-type-hierarchy: {findings:?}"
    );
    assert!(
        findings
            .iter()
            .any(|f| f.antipattern == "undersized-ui-text" && f.snippet.contains("10.72px")),
        "h6 at 0.67em (10.72px) should report undersized-ui-text: {findings:?}"
    );
}

#[test]
fn scaled_root_heading_uses_parent_size_and_author_resets_still_win() {
    // Scaled root (10px): unstyled h1 renders at 20px (not 10px), so no undersized-ui-text on h1.
    let scaled = r#"<!doctype html><html style="font-size:10px"><body>
<h1>Dashboard</h1>
<p style="font-size:16px">Body copy long enough to read clearly on the page without issues.</p>
</body></html>"#;
    let findings = detect_html_source(scaled, Path::new("scaled.html"), &DetectHtmlOptions::default());
    assert!(
        findings
            .iter()
            .all(|f| !(f.antipattern == "undersized-ui-text" && f.snippet.contains("Dashboard"))),
        "h1 under 10px root is 20px, not 10px: {findings:?}"
    );

    // Explicit author reset (font-size: inherit; font-weight: 400) overrides UA defaults and
    // still triggers flat-type-hierarchy when every heading is flattened to body size.
    let reset = r#"<!doctype html><html><head><style>
body { font-size: 16px; }
h1, h2, h3 { font-size: inherit; font-weight: 400; }
</style></head><body>
<h1>Title</h1><h2>Section</h2><h3>Subsection</h3>
<p>Body paragraph one with normal reading size.</p>
<p>Body paragraph two with normal reading size.</p>
</body></html>"#;
    let findings = detect_html_source(reset, Path::new("reset.html"), &DetectHtmlOptions::default());
    assert!(
        findings.iter().any(|f| f.antipattern == "flat-type-hierarchy"),
        "explicit font-size: inherit reset must override UA heading sizes: {findings:?}"
    );

    // Declaration order: letter-spacing before author font-size on a heading must
    // resolve em against the author font-size (16px -> 0.64px = 0.04em), not UA 32px.
    let order = r#"<!doctype html><html><head><style>
body { font-size: 16px; }
h1 { letter-spacing: 0.04em; font-size: 16px; }
</style></head><body>
<h1>A long sentence heading that exceeds twenty characters comfortably</h1>
</body></html>"#;
    let findings = detect_html_source(order, Path::new("order.html"), &DetectHtmlOptions::default());
    assert!(
        findings.iter().all(|f| f.antipattern != "wide-tracking"),
        "letter-spacing before font-size must resolve against author font-size: {findings:?}"
    );
}
