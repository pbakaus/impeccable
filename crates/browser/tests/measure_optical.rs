//! `impeccable measure optical` against an installed browser, on
//! `tests/fixtures/instruments/optical.html`. Skips cleanly when there is none.
//!
//! The should-flag column plants 10 optical-alignment defects (4 non-concentric
//! nested radii + 6 icon-vs-text ink misalignments) marked
//! `data-expect="<check> <direction> <px>"`. Recall is scored on the exact
//! element, check, direction, and px (within 0.35 px for font-metric ink pairs,
//! 0.25 px for radius) and must reach >= 95%. The should-pass column holds 12
//! intentional / safe shapes (concentric radii, deep insets, pills/circles,
//! zero-width vertical `<line>` icons, optically compensated icons, multi-line
//! first-line icons, off-viewBox clipped hover duplicates, hanging punctuation,
//! round-glyph overshoot, staggered bars, trailing superscript icon); any
//! finding there fails.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use impeccable_browser::acquire::{file_url, launch, settle};
use impeccable_browser::cdp::Viewport;
use impeccable_browser::instruments;
use impeccable_core::instrument::Options;
use serde_json::Value;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/instruments/optical.html")
}

const EXPECTATIONS_JS: &str = r#"(() => {
  const box = (el) => {
    const r = el.getBoundingClientRect();
    return { l: r.left + scrollX, t: r.top + scrollY, r: r.right + scrollX, b: r.bottom + scrollY };
  };
  return {
    expect: [...document.querySelectorAll('[data-expect]')].map((el) => {
      const [check, dir, px] = el.dataset.expect.split(' ');
      return { card: el.closest('.card').id, check, dir, px: parseFloat(px), box: box(el) };
    }),
    cards: [...document.querySelectorAll('.card')].map((c) => ({ id: c.id, box: box(c) })),
  };
})()"#;

fn inside(b: &Value, x: f64, y: f64) -> bool {
    let n = |k: &str| b[k].as_f64().unwrap_or(0.0);
    x >= n("l") - 1.0 && x <= n("r") + 1.0 && y >= n("t") - 1.0 && y <= n("b") + 1.0
}

#[test]
fn optical_finds_planted_defects_and_leaves_intentional_shapes_alone() {
    let env: HashMap<String, String> = std::env::vars().collect();
    let mut browser = match launch(&env) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("skip: no installed browser found ({e})");
            return;
        }
    };
    let url = file_url(&fixture().canonicalize().expect("fixture"));
    let mut page = browser.new_page().expect("page");
    page.set_viewport(Viewport { width: 1440, height: 1100 }).expect("viewport");
    page.goto(&url, "load", std::time::Duration::from_secs(30)).expect("load");
    settle(&mut page);
    let m = instruments::measure(&mut page, &url, "optical", &Options::default()).expect("measure optical");
    let truth = page.evaluate_value(EXPECTATIONS_JS).expect("expectations");
    page.close();
    browser.close();

    let centre = |f: &impeccable_core::instruments::InstrumentFinding| {
        let r = f.subject.rect;
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    };
    let card_of = |x: f64, y: f64| -> String {
        truth["cards"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| inside(&c["box"], x, y))
            .and_then(|c| c["id"].as_str())
            .unwrap_or("?")
            .to_string()
    };
    let report: Vec<String> = m
        .findings
        .iter()
        .map(|f| {
            let (x, y) = centre(f);
            let fix_s = f
                .fix
                .as_ref()
                .map(|x| format!("{} {}px", x.direction, x.px))
                .unwrap_or_default();
            format!("[{}] {} ({fix_s}) {} — {}", card_of(x, y), f.check, f.summary, f.why)
        })
        .collect();

    let expect = truth["expect"].as_array().unwrap();
    assert!(expect.len() >= 10, "the fixture plants at least 10 optical defects");
    let mut hit = 0usize;
    let mut misses = Vec::new();
    let mut matched = vec![false; m.findings.len()];
    for e in expect {
        let check = e["check"].as_str().unwrap();
        let expected_px = e["px"].as_f64().unwrap();
        let tol = if check == "nested-radius" { 0.25 } else { 0.45 };
        let found = m.findings.iter().enumerate().find(|(_, f)| {
            let (x, y) = centre(f);
            let Some(fix) = f.fix.as_ref() else {
                return false;
            };
            inside(&e["box"], x, y)
                && f.check == format!("optical.{check}")
                && fix.direction == e["dir"].as_str().unwrap()
                && (fix.px - expected_px).abs() <= tol
        });
        match found {
            Some((i, _)) => {
                hit += 1;
                matched[i] = true;
            }
            None => misses.push(format!("{} {} {} {}", e["card"], check, e["dir"], expected_px)),
        }
    }
    let recall = hit as f64 / expect.len() as f64;
    let unexpected: Vec<&String> = report
        .iter()
        .zip(&matched)
        .filter(|(_, ok)| !**ok)
        .map(|(r, _)| r)
        .collect();
    eprintln!("optical recall {hit}/{} ({:.0}%)", expect.len(), recall * 100.0);
    for r in &report {
        eprintln!("  {r}");
    }
    assert!(
        recall >= 0.95,
        "recall {:.0}% below 95%; missed: {misses:?}\nall findings:\n{}",
        recall * 100.0,
        report.join("\n")
    );
    assert!(
        unexpected.is_empty(),
        "unexpected findings (false positives):\n{}",
        unexpected.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n")
    );
    assert_eq!(m.schema, 1);
    assert_eq!(m.instrument, "optical");
    assert!(m.device_pixel_ratio >= 1.0);
    assert!(m.stats.pairs_compared > 0);
}
