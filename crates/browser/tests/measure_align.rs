//! `impeccable measure align` against an installed browser, on
//! tests/fixtures/instruments/align.html. Skips cleanly when there is none.
//!
//! The should-flag column plants one element per card off its anchor by 1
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

#[test]
fn emoji_text_and_pixel_object_position_measure_cleanly() {
    let env: HashMap<String, String> = std::env::vars().collect();
    let mut browser = match launch(&env) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("skip: no installed browser found ({e})");
            return;
        }
    };
    // 1x1 solid blue PNG data URL (square natural aspect ratio):
    // - `.zero`: 148x140 `object-fit: contain; object-position: 0px 0px` -> drawn
    //   at x=40..180, aligned with the 2 reference bars at x=40 (if `0px` fell
    //   back to 50%, it would land at x=44 and trigger a 4px false positive).
    // - `.shifted`: 148x140 `object-fit: contain; object-position: 6px 0px` ->
    //   drawn at x=46..186, exactly 6px right of the x=40 reference bars (if
    //   lengths fell back to 50% or 0px, it would land at x=44 or x=40 instead).
    let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let html = format!(
        r#"<!doctype html>
<html><head><meta charset="utf-8"><style>
  body {{ margin: 40px; font: 16px/1.4 sans-serif; background: #fff; color: #111; }}
  h1, p {{ margin: 0 0 12px 0; }}
  .box {{ width: 148px; height: 140px; display: block; object-fit: contain; margin-bottom: 12px; }}
  .zero {{ object-position: 0px 0px; }}
  .shifted {{ object-position: 6px 0px; }}
  .ref {{ width: 148px; height: 40px; background: #111; margin-bottom: 12px; }}
</style></head><body>
  <h1>🚀 Launch checklist 🎉</h1>
  <p>Ship clean releases 🚀</p>
  <div class="ref"></div>
  <div class="ref"></div>
  <img class="box zero" src="{png}" alt="">
  <img class="box shifted" src="{png}" alt="">
</body></html>"#
    );
    let tmp = std::env::temp_dir().join(format!(
        "impeccable-measure-align-emoji-{}.html",
        std::process::id()
    ));
    std::fs::write(&tmp, html).expect("write temp fixture");
    let url = file_url(&tmp.canonicalize().expect("canonicalize"));

    let mut page = browser.new_page().expect("page");
    page.set_viewport(Viewport { width: 800, height: 800 }).expect("viewport");
    page.goto(&url, "load", std::time::Duration::from_secs(15)).expect("load");
    settle(&mut page);
    let m = instruments::measure(&mut page, &url, "align", &Options::default())
        .expect("emoji and pixel object-position must not time out or error");
    page.close();
    browser.close();
    let _ = std::fs::remove_file(&tmp);

    // Only `.shifted` (6px off the x=40 axis) should fire; `.zero` (0px) and
    // both emoji lines must align cleanly without timeout or false positives.
    assert_eq!(m.findings.len(), 1, "expected only .shifted finding: {:#?}", m.findings);
    let f = &m.findings[0];
    assert!(f.subject.selector.contains("shifted"), "unexpected subject: {}", f.subject.selector);
    let fix = f.fix.as_ref().expect("fix");
    assert_eq!(fix.direction, "left");
    assert!((fix.px - 6.0).abs() <= 0.25, "expected ~6px left fix, got {}", fix.px);
}

#[test]
fn chart_frame_right_edge_and_compact_legend_row_measure_cleanly() {
    let env: HashMap<String, String> = std::env::vars().collect();
    let mut browser = match launch(&env) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("skip: no installed browser found ({e})");
            return;
        }
    };
    let html = r##"<!doctype html>
<html><head><meta charset="utf-8"><style>
  * { box-sizing: border-box; }
  body { margin: 24px; font: 11px/1.4 monospace; background: #0c0f14; color: #e2e8f0; }
  .grid { display: grid; grid-template-columns: 380px 380px; gap: 24px; }
  .card { background: #121720; border: 1px solid #263244; padding: 8px; }
  .head { display: flex; justify-content: space-between; align-items: baseline; margin-bottom: 4px; }
  svg.chart { width: 100%; height: 140px; display: block; }
  .legend { display: flex; gap: 10px; align-items: center; margin-top: 20px; background: #121720; border: 1px solid #263244; padding: 6px 10px; width: 380px; }
  .legend > span { display: block; }
  .swatch { font-size: 13px; vertical-align: -3px; }
</style></head><body>
  <div class="grid">
    <!-- 1. Anchored chart frame recessed ~11px inside viewBox right edge -> MUST flag align.right -->
    <div class="card" id="recessed-chart">
      <div class="head">
        <span>LATENCY</span>
        <span>p50 51.0ms</span>
      </div>
      <svg class="chart" viewBox="0 0 364 140" preserveAspectRatio="none">
        <line x1="36" y1="16" x2="353" y2="16" stroke="#2a3545" stroke-width="1" />
        <line x1="36" y1="68" x2="353" y2="68" stroke="#2a3545" stroke-width="1" />
        <line x1="36" y1="120" x2="353" y2="120" stroke="#2a3545" stroke-width="1" />
        <text x="32" y="20" text-anchor="end" fill="#8896a8" font-size="9">850</text>
        <text x="32" y="124" text-anchor="end" fill="#8896a8" font-size="9">0</text>
        <text x="353" y="136" text-anchor="end" fill="#8896a8" font-size="9">14:22</text>
        <polyline fill="none" stroke="#f85149" stroke-width="1.5" points="36,100 180,40 353,70" />
      </svg>
    </div>

    <!-- 2. Open hairline chart with transparent hover rect and no right tick/border -> MUST pass -->
    <div class="card" id="open-chart">
      <div class="head">
        <span>TRAFFIC</span>
        <span>4.6k req/s</span>
      </div>
      <svg class="chart" viewBox="0 0 364 140" preserveAspectRatio="none">
        <rect x="36" y="16" width="317" height="104" fill="transparent" stroke="none" />
        <line x1="36" y1="16" x2="353" y2="16" stroke="#1a2c40" stroke-width="1" />
        <line x1="36" y1="68" x2="353" y2="68" stroke="#1a2c40" stroke-width="1" />
        <line x1="36" y1="120" x2="353" y2="120" stroke="#1a2c40" stroke-width="1" />
        <text x="32" y="20" text-anchor="end" fill="#8896a8" font-size="9">8k</text>
        <text x="200" y="136" text-anchor="middle" fill="#8896a8" font-size="9">14:15</text>
        <polyline fill="none" stroke="#58a6ff" stroke-width="1.5" points="36,80 180,60 353,55" />
      </svg>
    </div>

    <!-- 3. Invisible chart frame (`stroke-opacity: 0` / `<g opacity="0">`) -> MUST pass -->
    <div class="card" id="invisible-chart">
      <div class="head">
        <span>HIDDEN GRID</span>
        <span>p99 42.0ms</span>
      </div>
      <svg class="chart" viewBox="0 0 364 140" preserveAspectRatio="none">
        <g opacity="0">
          <line x1="36" y1="16" x2="353" y2="16" stroke="#2a3545" stroke-width="1" />
          <line x1="36" y1="68" x2="353" y2="68" stroke="#2a3545" stroke-width="1" />
          <line x1="36" y1="120" x2="353" y2="120" stroke="#2a3545" stroke-width="1" />
          <text x="353" y="136" text-anchor="end" fill="#8896a8" font-size="9">14:22</text>
        </g>
        <line x1="353" y1="16" x2="353" y2="120" stroke="#2a3545" stroke-opacity="0" stroke-width="1" />
      </svg>
    </div>
  </div>

  <!-- 3. Compact legend row with repeated misaligned icon glyphs -> MUST flag all 3 -->
  <div class="legend" id="legend-row">
    <span><span class="swatch">■</span> CRIT</span>
    <span><span class="swatch">■</span> WARN</span>
    <span><span class="swatch">■</span> OK</span>
  </div>
</body></html>"##;
    let tmp = std::env::temp_dir().join(format!(
        "impeccable-measure-align-chart-legend-{}.html",
        std::process::id()
    ));
    std::fs::write(&tmp, html).expect("write temp fixture");
    let url = file_url(&tmp.canonicalize().expect("canonicalize"));

    let mut page = browser.new_page().expect("page");
    page.set_viewport(Viewport { width: 900, height: 400 }).expect("viewport");
    page.goto(&url, "load", std::time::Duration::from_secs(15)).expect("load");
    settle(&mut page);
    let m = instruments::measure(&mut page, &url, "align", &Options::default()).expect("measure");
    page.close();
    browser.close();
    let _ = std::fs::remove_file(&tmp);

    let chart_hits: Vec<_> = m.findings.iter().filter(|f| f.check == "align.right").collect();
    assert_eq!(chart_hits.len(), 1, "expected only #recessed-chart align.right: {:#?}", m.findings);
    assert!(chart_hits[0].subject.selector.contains("recessed-chart"), "unexpected chart hit: {:#?}", chart_hits[0]);
    let fix = chart_hits[0].fix.as_ref().expect("fix");
    assert_eq!(fix.direction, "right");
    assert!((fix.px - 11.0).abs() <= 1.0, "expected ~11px right fix, got {}", fix.px);

    let legend_hits: Vec<_> = m.findings.iter().filter(|f| f.check == "align.centre-y").collect();
    assert_eq!(legend_hits.len(), 1, "expected 1 deduplicated legend align.centre-y hit: {:#?}", m.findings);
    assert!(legend_hits[0].subject.selector.contains("legend-row"), "unexpected legend hit: {:#?}", legend_hits[0]);
    assert!(
        legend_hits[0].summary.contains("The same miss repeats 2 more times in this structure; fix it once."),
        "expected repeat count in summary: {}",
        legend_hits[0].summary
    );
}

#[test]
fn pseudo_marker_box_split_header_and_scroll_reveal_measure_cleanly() {
    let env: HashMap<String, String> = std::env::vars().collect();
    let mut browser = match launch(&env) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("skip: no installed browser found ({e})");
            return;
        }
    };
    let html = r##"<!doctype html>
<html><head><meta charset="utf-8"><style>
  * { box-sizing: border-box; }
  body { margin: 40px; font: 16px/1.5 sans-serif; background: #fff; color: #111; }
  .steps { list-style: none; margin: 0 0 600px 0; padding: 0; display: grid; gap: 24px; counter-reset: step; }
  .steps > li { display: grid; grid-template-columns: 38px minmax(0, 1fr); gap: 0 16px; counter-increment: step; }
  .steps > li::before {
    content: counter(step); width: 36px; height: 36px; display: grid; place-items: center;
    border: 1.5px solid #111; font: 700 18px/1 sans-serif;
  }
  .steps > li.content-box-good { grid-template-columns: 44px minmax(0, 1fr); }
  .steps > li.content-box-good::before {
    box-sizing: content-box; width: 32px; height: 32px; border: 4px solid #111;
  }
  .steps > li.content-box-good h3 { padding-top: 8px; }
  .steps > li.hidden-marker::before { opacity: 0; }
  .steps > li.hidden-marker h3 { padding-top: 2px; }
  .steps > li.rel-marker::before { position: relative; top: -5px; }
  .steps > li.rel-marker h3 { padding-top: 2px; }
  .steps > li.good { align-items: center; }
  .steps h3 { margin: 0; font: 700 20px/1.2 sans-serif; }
  .steps > li.bad h3 { padding-top: 2px; }
  .reveal { opacity: 0; transition: none; margin-top: 40px; }
  .reveal.is-visible { opacity: 1; }
  .rooms-head { display: flex; align-items: flex-end; justify-content: space-between; gap: 48px; width: 560px; }
  .rooms-head h2 { margin: 0; font: 400 36px/1.2 serif; white-space: nowrap; }
  .rooms-head p { margin: 0; min-width: 240px; font: 400 16px/1.05 serif; white-space: nowrap; }
</style></head><body>
  <ol class="steps">
    <li class="bad" id="bad-step"><div><h3>Point it at your collector</h3></div></li>
    <li class="good" id="good-step"><div><h3>Ask for the critical path</h3></div></li>
    <li class="content-box-good" id="content-box-step"><div><h3>Bordered content-box step</h3></div></li>
    <li class="hidden-marker" id="hidden-marker-step"><div><h3>Invisible marker stays silent</h3></div></li>
    <li class="rel-marker" id="rel-marker-step"><div><h3>Relative-offset marker aligns</h3></div></li>
  </ol>

  <section class="reveal" id="below-fold">
    <div class="rooms-head" id="split-head">
      <h2>Rooms here</h2>
      <p>Line one here.<br>Line two here.<br>Line three here.</p>
    </div>
  </section>

  <script>
    const el = document.getElementById('below-fold');
    const io = new IntersectionObserver((entries) => {
      for (const e of entries) if (e.isIntersecting) el.classList.add('is-visible');
    });
    io.observe(el);
  </script>
</body></html>"##;
    let tmp = std::env::temp_dir().join(format!(
        "impeccable-measure-align-marker-reveal-{}.html",
        std::process::id()
    ));
    std::fs::write(&tmp, html).expect("write temp fixture");
    let url = file_url(&tmp.canonicalize().expect("canonicalize"));

    let mut page = browser.new_page().expect("page");
    page.set_viewport(Viewport { width: 1280, height: 600 }).expect("viewport");
    page.goto(&url, "load", std::time::Duration::from_secs(15)).expect("load");
    settle(&mut page);
    let m = instruments::measure(&mut page, &url, "align", &Options::default()).expect("measure");
    let diag = page
        .evaluate_value(
            r#"(() => {
              const s = document.getElementById('below-fold');
              const h2 = document.querySelector('#split-head h2');
              const p = document.querySelector('#split-head p');
              return {
                opacity: getComputedStyle(s).opacity,
                h2: h2.getBoundingClientRect().toJSON(),
                p: p.getBoundingClientRect().toJSON(),
              };
            })()"#,
        )
        .unwrap_or_default();
    page.close();
    browser.close();
    let _ = std::fs::remove_file(&tmp);

    // 1. `#bad-step` `::before` marker box vs heading MUST flag `align.centre-y`;
    //    `#good-step` (`align-items: center`) MUST stay silent.
    let marker_hits: Vec<_> = m.findings.iter().filter(|f| f.check == "align.centre-y").collect();
    assert_eq!(marker_hits.len(), 1, "expected only #bad-step align.centre-y: {:#?}", m.findings);
    assert!(marker_hits[0].subject.selector.contains("bad-step"), "unexpected marker hit: {:#?}", marker_hits[0]);

    // 2. `#below-fold` scroll-reveal section MUST be revealed by `reveal_sweep`
    //    and `#split-head` flex-end split header MUST flag `align.top`.
    assert_eq!(diag.get("opacity").and_then(|v| v.as_str()), Some("1"), "expected #below-fold revealed: {diag}");
    let split_hits: Vec<_> = m.findings.iter().filter(|f| f.check == "align.top").collect();
    assert_eq!(split_hits.len(), 1, "expected #split-head align.top after reveal_sweep (diag={diag}): {:#?}", m.findings);
    assert!(split_hits[0].subject.selector.contains("split-head"), "unexpected split hit: {:#?}", split_hits[0]);
}

#[test]
fn autofocused_control_focus_ring_does_not_flag_align_left() {
    let env: HashMap<String, String> = std::env::vars().collect();
    let mut browser = match launch(&env) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("skip: no installed browser found ({e})");
            return;
        }
    };
    let html = r##"<!doctype html>
<html><head><meta charset="utf-8"><style>
  * { box-sizing: border-box; }
  body { margin: 40px; font: 16px/1.4 sans-serif; background: #fff; color: #111; }
  form { width: 420px; }
  label, p { display: block; margin: 0 0 10px 0; }
  textarea {
    display: block; width: 420px; height: 96px; margin: 0 0 12px 0;
    padding: 10px; border: 1px solid #cbd5e1; background: #fff;
  }
  textarea:focus, textarea:focus-visible {
    outline: 2px solid #2563eb;
    outline-offset: 2px;
  }
</style></head><body>
  <form>
    <label for="invite-emails">Invite teammates</label>
    <textarea id="invite-emails" autofocus placeholder="name@company.com"></textarea>
    <p>Separate multiple email addresses with commas.</p>
    <p>Invites expire after seven days.</p>
  </form>
</body></html>"##;
    let tmp = std::env::temp_dir().join(format!(
        "impeccable-measure-align-focus-ring-{}.html",
        std::process::id()
    ));
    std::fs::write(&tmp, html).expect("write temp fixture");
    let url = file_url(&tmp.canonicalize().expect("canonicalize"));

    let mut page = browser.new_page().expect("page");
    page.set_viewport(Viewport { width: 800, height: 600 }).expect("viewport");
    page.goto(&url, "load", std::time::Duration::from_secs(15)).expect("load");
    settle(&mut page);
    let active_id = page
        .evaluate_value("document.activeElement && document.activeElement.id")
        .unwrap_or_default();
    let m = instruments::measure(&mut page, &url, "align", &Options::default()).expect("measure");
    page.close();
    browser.close();
    let _ = std::fs::remove_file(&tmp);

    assert_eq!(active_id.as_str(), Some("invite-emails"), "expected #invite-emails focused");
    assert!(
        m.findings.is_empty(),
        "autofocused focus ring outline must not trigger alignment findings: {:#?}",
        m.findings
    );
}
