//! A `font` shorthand whose size is `clamp()`, `min()`, `max()`, `calc()`, or
//! `var()` must expand into the same longhands as a plain length or longhand
//! `font-size`, instead of dropping the shorthand and letting headings inherit
//! the body size.

use impeccable_html::{detect_html_source, DetectHtmlOptions};
use std::path::Path;

fn flat_type_findings(css: &str) -> Vec<String> {
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>t</title><style>\n\
         body {{ margin: 24px; font: 400 17px/1.6 system-ui, sans-serif; }}\n\
         {css}\n\
         </style></head><body><main>\n\
         <h1>Quarterly report</h1>\n\
         <p>Sample paragraph text that is long enough to count as readable body copy on the page.</p>\n\
         <h2>Revenue by region</h2>\n\
         <p>More sample paragraph text that is long enough to count as readable body copy on the page.</p>\n\
         </main></body></html>"
    );
    detect_html_source(&html, Path::new("/tmp/font-shorthand.html"), &DetectHtmlOptions::default())
        .into_iter()
        .filter(|f| f.antipattern == "flat-type-hierarchy")
        .map(|f| f.snippet)
        .collect()
}

#[test]
fn font_shorthand_with_clamp_min_max_calc_and_var_matches_longhand() {
    let cases = [
        (
            "clamp",
            "h1 { font: 900 clamp(40px, 6vw, 72px)/1 system-ui, sans-serif; }\n\
             h2 { font: 800 clamp(24px, 3vw, 32px)/1.1 system-ui, sans-serif; }",
        ),
        (
            "var",
            ":root { --h1: 72px; --h2: 32px; }\n\
             h1 { font: 900 var(--h1)/1 system-ui, sans-serif; }\n\
             h2 { font: 800 var(--h2)/1.1 system-ui, sans-serif; }",
        ),
        (
            "min",
            "h1 { font: 900 min(6vw, 72px)/1 system-ui, sans-serif; }\n\
             h2 { font: 800 min(3vw, 32px)/1.1 system-ui, sans-serif; }",
        ),
        (
            "max",
            "h1 { font: 900 max(40px, 6vw)/1 system-ui, sans-serif; }\n\
             h2 { font: 800 max(24px, 3vw)/1.1 system-ui, sans-serif; }",
        ),
        (
            "calc",
            "h1 { font: 900 calc(2rem + 2vw)/1 system-ui, sans-serif; }\n\
             h2 { font: 800 calc(1.25rem + 1vw)/1.1 system-ui, sans-serif; }",
        ),
        (
            "variable-weight-and-var-family",
            ":root { --face-title: 'Newsreader', Georgia, serif; }\n\
             h1 { font: 850 clamp(30px, 3.6vw, 48px)/1.02 var(--face-title); }\n\
             h2 { font: 750 clamp(22px, 2.4vw, 32px) / 1.1 var(--face-title); }",
        ),
        (
            "quoted-family-without-line-height",
            "h1 { font: 900 clamp(40px, 6vw, 72px) \"Plus Jakarta Sans\", sans-serif; }\n\
             h2 { font: 800 var(--h2, 32px) \"Plus Jakarta Sans\", sans-serif; }",
        ),
        (
            "nested-parens-and-var-line-height",
            ":root { --lh: 1.05; }\n\
             h1 { font: 900 clamp(2rem, calc(2vw + 1.5rem), 4.5rem) / var(--lh) \"Inter\", sans-serif; }\n\
             h2 { font: 800 clamp(1.5rem, calc(1vw + 1rem), 2rem) / var(--lh) \"Inter\", sans-serif; }",
        ),
        (
            "plain-length",
            "h1 { font: 900 72px/1 system-ui, sans-serif; }\n\
             h2 { font: 800 32px/1.1 system-ui, sans-serif; }",
        ),
        (
            "longhand-parity",
            "h1 { font-weight: 900; font-size: clamp(40px, 6vw, 72px); }\n\
             h2 { font-weight: 800; font-size: clamp(24px, 3vw, 32px); }",
        ),
    ];

    for (label, css) in cases {
        let found = flat_type_findings(css);
        assert!(found.is_empty(), "{label} should not flag flat-type-hierarchy: {found:?}");
    }
}

#[test]
fn font_shorthand_var_still_flags_genuinely_flat_hierarchy() {
    let css = ":root { --h1: 17px; --h2: 17px; }\n\
               h1 { font: 400 var(--h1)/1.2 system-ui, sans-serif; }\n\
               h2 { font: 400 var(--h2)/1.2 system-ui, sans-serif; }";
    let found = flat_type_findings(css);
    assert_eq!(found.len(), 1, "genuinely flat var() shorthand must still flag: {found:?}");
}

#[test]
fn font_shorthand_with_var_and_spaced_slash_preserves_line_height_for_checks() {
    // Tight leading inside a `font` shorthand with `var()` size + `var()` line-height
    // and spaces around `/` (both in stylesheet and inline `style=`) must still be read.
    let html = "<!doctype html><html><head><style>\n\
        :root { --body-size: 18px; --face-body: Georgia, serif; --lh-tight: 0.9; }\n\
        body { color: #111; background: #fff; margin: 40px; }\n\
        p.sheet { font: 400 var(--body-size) / var(--lh-tight) var(--face-body); }\n\
        </style></head><body><main>\n\
        <p class=\"sheet\">This paragraph is long enough reading copy that tight leading should notice a cramped line height even when written inside a font shorthand using custom properties and spaces around the slash.</p>\n\
        <p style=\"font: 400 18px / 0.9 Georgia, serif\">This second paragraph uses an inline style attribute with spaces around the slash so tight leading must also read the line height directly without stylesheet normalization.</p>\n\
        </main></body></html>";
    let findings = detect_html_source(html, Path::new("/tmp/font-shorthand-lh.html"), &DetectHtmlOptions::default());
    let tight: Vec<_> = findings
        .iter()
        .filter(|f| f.antipattern == "tight-leading")
        .collect();
    assert_eq!(
        tight.len(),
        2,
        "expected tight-leading on both stylesheet var() and inline spaced-slash shorthands: {findings:?}"
    );
}

#[test]
fn font_shorthand_clamp_reaches_downstream_checks_and_inline_comments_and_prefix_fns_work() {
    // Proves `clamp()` from a `font` shorthand is stored on `fontSize` and
    // positively read by checks that inspect `clamp()` (e.g. italic-serif-display).
    let scan_italic = |html: &str| {
        detect_html_source(html, Path::new("/tmp/font-shorthand-display.html"), &DetectHtmlOptions::default())
            .into_iter()
            .filter(|f| f.antipattern == "italic-serif-display")
            .count()
    };
    assert_eq!(
        scan_italic("<h1 style='font: 400 clamp(58px, 5.55vw, 88px)/1 Georgia, serif'>Stay with <em>you</em></h1>"),
        1
    );
    assert_eq!(
        scan_italic("<h1 style='font: 400 clamp(20px, 2vw, 36px)/1 Georgia, serif'>Stay with <em>you</em></h1>"),
        0
    );

    // Inline CSS comments and function-based weight prefixes before a plain size
    // must still resolve the declared size rather than falling back to inherited body size.
    let html = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>t</title><style>\n\
        body { margin: 24px; font: 400 17px/1.6 system-ui, sans-serif; }\n\
        h1 { font: calc(400 + 300) 48px serif; }\n\
        </style></head><body><main>\n\
        <h1>Quarterly report</h1>\n\
        <p>Sample paragraph text that is long enough to count as readable body copy on the page.</p>\n\
        <h2 style=\"font: italic /* note */ 700 32px serif\">Revenue by region</h2>\n\
        <p>More sample paragraph text that is long enough to count as readable body copy on the page.</p>\n\
        <h2 style=\"font: var(--weight) italic 32px serif\">Margins by quarter</h2>\n\
        </main></body></html>";
    let flat: Vec<_> = detect_html_source(html, Path::new("/tmp/font-shorthand-inline.html"), &DetectHtmlOptions::default())
        .into_iter()
        .filter(|f| f.antipattern == "flat-type-hierarchy")
        .collect();
    assert!(flat.is_empty(), "commented and function-prefixed shorthands must not read as flat: {flat:?}");
}
