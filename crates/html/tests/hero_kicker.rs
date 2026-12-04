//! An eyebrow over a page's h1 is a kicker however it is dressed: in a
//! small-caps face ("IM Fell English SC") rather than `font-variant`, with a
//! middle dot, inside the `<article>` that holds the hero, over a fluid
//! `clamp()` heading. A byline, a dated or path line, a Simplified Chinese
//! face named "… SC" and untracked small caps are not.

use impeccable_html::{detect_html_source, DetectHtmlOptions};
use std::path::{Path, PathBuf};

fn fixture() -> Option<PathBuf> {
    let root = std::env::var("IMPECCABLE_PUBLIC_REPO")
        .map(PathBuf::from)
        .unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    let p = root.join("tests/fixtures/antipatterns/kicker-over-hero.html");
    p.is_file().then_some(p)
}

#[test]
fn an_eyebrow_over_the_page_h1_is_a_kicker() {
    let Some(path) = fixture() else {
        eprintln!("fixture not found; skipping");
        return;
    };
    let src = std::fs::read_to_string(&path).unwrap();
    let mut headings: Vec<String> = detect_html_source(&src, &path, &DetectHtmlOptions::default())
        .into_iter()
        .filter(|f| f.antipattern == "kicker-above-heading")
        .filter_map(|f| f.snippet.split(" above h1 \"").nth(1).map(|h| h.trim_end_matches('"').to_string()))
        .collect();
    headings.sort_unstable();
    assert_eq!(
        headings,
        ["Field notes for the season", "Grow the whole year", "Plant once, save forever", "Seeds that come back"]
    );
}

#[test]
fn sentence_case_icon_pill_above_hero_flags_and_passes_announcements() {
    let root = std::env::var("IMPECCABLE_PUBLIC_REPO")
        .map(PathBuf::from)
        .unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    let path = root.join("tests/fixtures/antipatterns/hero-eyebrow-sentence-pill.html");
    if !path.is_file() {
        eprintln!("fixture not found; skipping");
        return;
    }
    let src = std::fs::read_to_string(&path).unwrap();
    let findings = detect_html_source(&src, &path, &DetectHtmlOptions::default());
    let mut headings: Vec<String> = findings
        .iter()
        .filter(|f| f.antipattern == "hero-eyebrow-chip")
        .filter_map(|f| f.snippet.split(" above h1 \"").nth(1).map(|h| h.trim_end_matches('"').to_string()))
        .collect();
    headings.sort_unstable();
    assert_eq!(
        headings,
        [
            "Build your data infrastructure with confidence",
            "Deploy every service from a single manifest",
            "Knowledge that compounds across every review",
            "Reproducible builds that finish before your tests start",
            "Ship deterministic release artifacts anywhere",
        ],
        "unexpected hero-eyebrow-chip findings: {findings:#?}"
    );
    let kickers: Vec<&str> = findings
        .iter()
        .filter(|f| f.antipattern == "kicker-above-heading")
        .map(|f| f.snippet.as_str())
        .collect();
    assert!(kickers.is_empty(), "no duplicate kicker findings expected: {kickers:?}");

    // Canonical URL on an inner content path (/blog/, /kennisbank/, /products/) suppresses the pill check.
    let inner_blog = r#"<!doctype html><html><head>
        <link rel="canonical" href="https://example.test/blog/repricing">
        <style>.pill{display:inline-flex;align-items:center;border-radius:999px;border:1px solid #ccc;background:#f6f8fa;font-size:12px;font-weight:500;padding:4px 12px;}h1{font-size:48px;}</style>
        </head><body><main><div class="pill"><svg width="14" height="14"></svg>Built for modern platform teams</div><h1>How repricing works</h1></main></body></html>"#;
    let blog_hits: Vec<_> = detect_html_source(inner_blog, Path::new("post.html"), &DetectHtmlOptions::default())
        .into_iter()
        .filter(|f| f.antipattern == "hero-eyebrow-chip")
        .collect();
    assert!(blog_hits.is_empty(), "inner /blog/ canonical URL must skip: {blog_hits:#?}");

    // Hidden pills (display:none, opacity:0, hidden ancestor), oversized banners,
    // and yearless date / reading-time pills must not fire in static HTML.
    let edge_cases = [
        (
            "display-none-pill",
            r#"<div class="pill" style="display:none"><svg width="14" height="14"></svg>Built for modern platform teams</div>"#,
        ),
        (
            "opacity-zero-pill",
            r#"<div class="pill" style="opacity:0"><svg width="14" height="14"></svg>Built for modern platform teams</div>"#,
        ),
        (
            "hidden-wrapper",
            r#"<div style="display:none"><div class="pill"><svg width="14" height="14"></svg>Built for modern platform teams</div></div>"#,
        ),
        (
            "wide-rounded-banner",
            r#"<div style="width:800px;border-radius:12px;background:#f6f8fa;border:1px solid #ccc;font-size:12px;font-weight:500"><svg width="14" height="14"></svg>Built for modern platform teams</div>"#,
        ),
        (
            "tall-rounded-banner",
            r#"<div style="height:200px;border-radius:12px;background:#f6f8fa;border:1px solid #ccc;font-size:12px;font-weight:500"><svg width="14" height="14"></svg>Built for modern platform teams</div>"#,
        ),
        (
            "square-icon-box",
            r#"<div style="width:40px;height:40px;border-radius:20px;background:#f6f8fa;border:1px solid #ccc;font-size:12px;font-weight:500"><svg width="14" height="14"></svg>Go</div>"#,
        ),
        (
            "yearless-date-pill",
            r#"<div class="pill"><svg width="14" height="14"></svg>Sep 12</div>"#,
        ),
        (
            "reading-time-pill",
            r#"<div class="pill"><svg width="14" height="14"></svg>6 min read</div>"#,
        ),
    ];
    for (name, pill_markup) in edge_cases {
        let html = format!(
            r#"<!doctype html><html><head>
            <style>.pill{{display:inline-flex;align-items:center;border-radius:999px;border:1px solid #ccc;background:#f6f8fa;font-size:12px;font-weight:500;padding:4px 12px;}}h1{{font-size:48px;}}</style>
            </head><body><main>{pill_markup}<h1>Reproducible builds for every team</h1></main></body></html>"#
        );
        let hits: Vec<_> = detect_html_source(&html, Path::new("edge.html"), &DetectHtmlOptions::default())
            .into_iter()
            .filter(|f| f.antipattern == "hero-eyebrow-chip")
            .collect();
        assert!(hits.is_empty(), "{name} must not fire hero-eyebrow-chip: {hits:#?}");
    }

    // Percentage and viewport widths are unknown without layout, so they must not
    // suppress a valid pill that carries an explicit pill height (e.g. width:100% in a 300px wrapper).
    for (name, width_css) in [("percent-width", "100%"), ("viewport-width", "50vw")] {
        let html = format!(
            r#"<!doctype html><html><head>
            <style>.wrap{{width:300px;}}.pill{{display:inline-flex;align-items:center;width:{width_css};height:28px;border-radius:999px;border:1px solid #ccc;background:#f6f8fa;font-size:12px;font-weight:500;padding:4px 12px;}}h1{{font-size:48px;}}</style>
            </head><body><main><div class="wrap"><div class="pill"><svg width="14" height="14"></svg>Built for modern platform teams</div></div><h1>Reproducible builds for every team</h1></main></body></html>"#
        );
        let hits: Vec<_> = detect_html_source(&html, Path::new("pct.html"), &DetectHtmlOptions::default())
            .into_iter()
            .filter(|f| f.antipattern == "hero-eyebrow-chip")
            .collect();
        assert_eq!(hits.len(), 1, "{name} pill must still fire hero-eyebrow-chip: {hits:#?}");
    }
}
