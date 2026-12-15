//! End-to-end headless browser test for `impeccable detect --element`.
//! Skips cleanly when no Chromium browser is available or launchable.

use std::collections::HashMap;

use impeccable_browser::acquire::file_url;
use impeccable_browser::BrowserEngine;
use impeccable_detect::engines::{ScanOptions, UrlEngine};

#[test]
fn element_measure_reads_contrast_target_size_and_focus() {
    let env: HashMap<String, String> = std::env::vars().collect();
    if impeccable_browser::discovery::find_browser(&env).is_err() {
        eprintln!("skipping element_measure browser test: no Chromium browser found");
        return;
    }

    let dir = std::env::temp_dir().join(format!(
        "impeccable-el-measure-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let html = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<style>
  body { margin: 0; padding: 32px; background: #ffffff; font: 15px/1.4 system-ui, sans-serif; }
  .card { width: 420px; padding: 20px; background: #ffffff; }
  .good-text { color: #111111; }
  .weak-text { color: #cccccc; font-size: 14px; }
  .faded-pill { display: inline-block; background: #000000; opacity: 0.5; padding: 4px 8px; }
  .faded-pill span { color: #ffffff; font-size: 14px; }
  .hidden-wrap { opacity: 0; }
  .btn-outline {
    width: 120px; height: 44px; background: #0b5fff; color: #ffffff; border: 0;
  }
  .btn-outline:focus-visible { outline: 2px solid #0b5fff; outline-offset: 2px; }
  .btn-ring {
    width: 100px; height: 32px; background: #222222; color: #ffffff; border: 0;
  }
  .btn-ring:focus-visible { outline: none; box-shadow: 0 0 0 3px #0b5fff; }
  .line-input {
    width: 160px; height: 36px; border: 0; border-bottom: 1px solid #cccccc; background: #ffffff; color: #111111;
  }
  .line-input:focus-visible { outline: none; border-bottom: 2px solid #0b5fff; }
  .btn-bad {
    width: 18px; height: 18px; padding: 0; background: #eeeeee; color: #222222; border: 0;
  }
  .btn-bad:focus, .btn-bad:focus-visible { outline: none; }
</style>
</head>
<body>
  <section class="card" id="card">
    <p class="good-text">Readable heading text</p>
    <p class="weak-text">Low contrast caption</p>
    <div class="faded-pill"><span>Faded pill text</span></div>
    <div class="hidden-wrap"><button id="b-hidden">Hidden button</button></div>
    <div inert><button id="b-inert">Inert button</button></div>
    <button class="btn-outline" id="b-outline">Save changes</button>
    <button class="btn-ring" id="b-ring">Cancel</button>
    <input class="line-input" id="i-line" aria-label="Email">
    <button class="btn-bad" id="b-bad" aria-label="Close">×</button>
  </section>
</body>
</html>"#;
    let page_path = dir.join("index.html");
    std::fs::write(&page_path, html).unwrap();
    let url = file_url(&page_path);

    let engine = BrowserEngine::new(env);
    let opts = ScanOptions { viewport: Some((1280, 800)), ..Default::default() };
    let measured = engine
        .measure_element_url(&url, "#card", &opts)
        .expect("measure_element_url should succeed");

    assert_eq!(measured.matched_count, 1);
    assert_eq!(measured.element.tag, "section");
    assert_eq!(measured.viewport.width, 1280);
    assert_eq!(measured.viewport.height, 800);

    // Target size: 4 visible active controls (opacity:0 and inert excluded)
    assert_eq!(measured.target_size.interactive_children.len(), 4, "{:#?}", measured.target_size);
    assert!(measured.target_size.interactive_children.iter().all(|c| c.selector != "#b-hidden" && c.selector != "#b-inert"));

    let bad_btn = measured
        .target_size
        .interactive_children
        .iter()
        .find(|c| c.selector == "#b-bad")
        .expect("b-bad child");
    assert!((bad_btn.width - 18.0).abs() < 1.0);
    assert!(!bad_btn.meets_24px);

    let ok_btn = measured
        .target_size
        .interactive_children
        .iter()
        .find(|c| c.selector == "#b-outline")
        .expect("b-outline child");
    assert!(ok_btn.meets_24px && ok_btn.meets_44px);

    // Contrast: weak-text (~1.61:1) and faded-pill (~3.95:1) fail AA; hidden text excluded
    assert!(measured.contrast.failing_count >= 2, "{:#?}", measured.contrast);
    assert!(measured.contrast.runs.iter().all(|r| !r.text.contains("Hidden button")));
    let weak = measured
        .contrast
        .runs
        .iter()
        .find(|r| r.text.contains("Low contrast"))
        .expect("weak text run");
    assert!((weak.ratio - 1.61).abs() < 0.08, "got {}", weak.ratio);
    assert!(!weak.passes_aa);
    let faded = measured
        .contrast
        .runs
        .iter()
        .find(|r| r.text.contains("Faded pill"))
        .expect("faded pill run");
    assert_eq!(faded.bg, "#808080");
    assert_eq!(faded.fg, "#ffffff");
    assert!((faded.ratio - 3.95).abs() < 0.1, "got {}", faded.ratio);
    assert!(!faded.passes_aa);

    // Focus: outline + ring + single-side border-bottom report visible change; b-bad reports outlineSuppressed
    assert_eq!(measured.focus.focusable_count, 4);
    assert_eq!(measured.focus.missing_visible_focus_count, 1, "{:#?}", measured.focus);
    let f_out = measured.focus.entries.iter().find(|e| e.selector == "#b-outline").unwrap();
    assert!(f_out.focus_visible_changed);
    assert!(f_out.outline.contains("2px solid #0b5fff"), "{}", f_out.outline);
    let f_ring = measured.focus.entries.iter().find(|e| e.selector == "#b-ring").unwrap();
    assert!(f_ring.focus_visible_changed);
    assert!(f_ring.indicators.iter().any(|i| i.starts_with("box-shadow:")), "{:?}", f_ring.indicators);
    let f_line = measured.focus.entries.iter().find(|e| e.selector == "#i-line").unwrap();
    assert!(f_line.focus_visible_changed);
    assert!(f_line.indicators.iter().any(|i| i == "border-bottom: 2px solid #0b5fff"), "{:?}", f_line.indicators);
    let f_bad = measured.focus.entries.iter().find(|e| e.selector == "#b-bad").unwrap();
    assert!(!f_bad.focus_visible_changed);
    assert!(f_bad.outline_suppressed);

    // Missing selector returns an error
    let err = engine.measure_element_url(&url, "#does-not-exist", &opts).unwrap_err();
    assert!(err.message.contains("No element matched selector"), "{}", err.message);

    let _ = std::fs::remove_dir_all(&dir);
}
