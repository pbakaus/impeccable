//! `impeccable measure align` against an installed browser, on
//! tests/fixtures/instruments/align.html. Skips cleanly when there is none.
//!
//! The should-flag column plants one element per card off its anchor by 0.5
//! to 4 px and marks it `data-expect="<edge> <direction> <px>"`. Recall is
//! scored on the element, the edge, the direction and the px (within 0.25),
//! and must reach 95%. The should-pass column holds intentional shapes whose
//! offsets land in the same window; any finding on an element there fails,
//! and so does any unexpected finding in the flag column.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use impeccable_browser::acquire::{file_url, launch, settle};
use impeccable_browser::cdp::Viewport;
use impeccable_browser::instruments;
use impeccable_core::instrument::Options;
use serde_json::Value;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/instruments/align.html")
}

const EXPECTATIONS_JS: &str = r#"(() => {
  const box = (el) => { const r = el.getBoundingClientRect(); return { l: r.left + scrollX, t: r.top + scrollY, r: r.right + scrollX, b: r.bottom + scrollY }; };
  return {
    expect: [...document.querySelectorAll('[data-expect]')].map((el) => {
      const [edge, dir, px] = el.dataset.expect.split(' ');
      return { card: el.closest('.card').id, edge, dir, px: parseFloat(px), box: box(el) };
    }),
    zones: [...document.querySelectorAll('[data-zone]')].map((z) => ({ zone: z.dataset.zone, box: box(z) })),
    cards: [...document.querySelectorAll('.card')].map((c) => ({ id: c.id, box: box(c) })),
  };
})()"#;

fn inside(b: &Value, x: f64, y: f64) -> bool {
    let n = |k: &str| b[k].as_f64().unwrap_or(0.0);
    x >= n("l") - 0.5 && x <= n("r") + 0.5 && y >= n("t") - 0.5 && y <= n("b") + 0.5
}

#[test]
fn align_finds_planted_misses_and_leaves_intentional_shapes_alone() {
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
    page.set_viewport(Viewport { width: 1440, height: 1000 }).expect("viewport");
    page.goto(&url, "load", std::time::Duration::from_secs(30)).expect("load");
    settle(&mut page);
    let m = instruments::measure(&mut page, &url, "align", &Options::default()).expect("measure");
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
            format!("[{}] {} {} ({})", card_of(x, y), f.check, f.summary, f.why)
        })
        .collect();

    let expect = truth["expect"].as_array().unwrap();
    assert!(expect.len() >= 10, "the fixture plants at least 10 misses");
    let mut hit = 0;
    let mut misses = Vec::new();
    let mut matched = vec![false; m.findings.len()];
    for e in expect {
        let edge = e["edge"].as_str().unwrap();
        let found = m.findings.iter().enumerate().find(|(_, f)| {
            let (x, y) = centre(f);
            let fix = f.fix.as_ref().unwrap();
            let check_ok = f.check == format!("align.{edge}") || (edge == "left" && f.check == "align.grid");
            inside(&e["box"], x, y)
                && check_ok
                && fix.direction == e["dir"].as_str().unwrap()
                && (fix.px - e["px"].as_f64().unwrap()).abs() <= 0.25
        });
        match found {
            Some((i, _)) => {
                hit += 1;
                matched[i] = true;
            }
            None => misses.push(format!("{} {}", e["card"], e["edge"])),
        }
    }
    let recall = hit as f64 / expect.len() as f64;
    let unexpected: Vec<&String> = report.iter().zip(&matched).filter(|(_, m)| !**m).map(|(r, _)| r).collect();
    eprintln!("recall {hit}/{} ({:.0}%)", expect.len(), recall * 100.0);
    for r in &report {
        eprintln!("  {r}");
    }
    assert!(recall >= 0.95, "recall {:.0}% below 95%; missed: {misses:?}\nall findings:\n{}", recall * 100.0, report.join("\n"));
    assert!(unexpected.is_empty(), "findings the fixture did not plant (false positives):\n{}", unexpected.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"));
    assert_eq!(m.schema, 1);
    assert!(m.device_pixel_ratio >= 1.0);
    assert!(m.stats.pairs_compared > 0);
}
