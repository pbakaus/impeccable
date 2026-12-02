//! Integration test for the `rhythm` instrument (`impeccable measure rhythm`)
//! over Chrome CDP: planted vertical-rhythm defects + false-positive shapes +
//! explicit `DESIGN.md` spacing scale.

use std::collections::HashMap;
use std::path::PathBuf;

use impeccable_browser::acquire::{file_url, launch, settle};
use impeccable_browser::cdp::Viewport;
use impeccable_browser::instruments;
use impeccable_core::instrument::Options;

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/fixtures/instruments/rhythm.html")
        .canonicalize()
        .expect("tests/fixtures/instruments/rhythm.html must exist")
}

#[test]
fn rhythm_finds_planted_misses_and_leaves_clean_shapes_alone() {
    let env: HashMap<String, String> = std::env::vars().collect();
    let mut browser = match launch(&env) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("skip: no installed browser found ({e})");
            return;
        }
    };
    let url = file_url(&fixture_path());
    let mut page = browser.new_page().expect("page");
    page.set_viewport(Viewport { width: 1440, height: 900 }).expect("viewport");
    page.goto(&url, "load", std::time::Duration::from_secs(15)).expect("load");
    settle(&mut page);
    let m = instruments::measure(&mut page, &url, "rhythm", &Options::default()).expect("measure rhythm");
    page.close();
    browser.close();

    // Every finding must sit inside `#should-flag`, never inside `#should-pass`.
    let pass_hits: Vec<_> = m
        .findings
        .iter()
        .filter(|f| f.subject.selector.contains("pass-") || f.subject.selector.contains("should-pass"))
        .collect();
    assert!(pass_hits.is_empty(), "unexpected false positives in #should-pass: {pass_hits:#?}");

    // Every planted defect must be caught by its expected check.
    let expected = [
        ("flag-wide-subject", "rhythm.inconsistent"),
        ("flag-tight-subject", "rhythm.inconsistent"),
        ("flag-peer-subject", "rhythm.inconsistent"),
        ("flag-offscale-subject", "rhythm.off-scale"),
        ("flag-band-subject", "rhythm.inconsistent"),
        ("flag-conn-1", "rhythm.proximity"),
        ("flag-conn-2", "rhythm.proximity"),
        ("flag-heading-subject", "rhythm.proximity"),
        ("flag-wrapped-conn", "rhythm.proximity"),
        ("flag-prose-subhead", "rhythm.proximity"),
    ];
    for (id, check) in expected {
        let hit = m.findings.iter().any(|f| {
            f.check == check
                && (f.subject.selector.contains(id)
                    || f.anchor.as_ref().is_some_and(|a| a.selector.contains(id)))
        });
        assert!(hit, "missing expected {check} finding for #{id}; got: {:#?}", m.findings);
    }
}

#[test]
fn rhythm_honours_explicit_design_md_spacing_scale() {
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
  body { margin: 24px; width: 640px; font: 15px/1.5 sans-serif; background: #fff; color: #111; }
  .card { background: #f1f5f9; border: 1px solid #cbd5e1; height: 40px; padding: 8px 12px; }
  .g10 { margin-top: 10px; }
  .g15 { margin-top: 15px; }
  .g19 { margin-top: 19px; }
</style></head><body>
  <div class="card">First</div>
  <div class="card g10">On-scale 10px</div>
  <div class="card g15" id="on-scale-15">On-scale 15px (odd but in DESIGN.md!)</div>
  <div class="card g19" id="off-scale-19">Off-scale 19px (4px off 15px)</div>
</body></html>"##;
    let tmp = std::env::temp_dir().join(format!("impeccable-rhythm-design-{}.html", std::process::id()));
    std::fs::write(&tmp, html).expect("write temp fixture");
    let url = file_url(&tmp.canonicalize().expect("canonicalize"));

    let mut page = browser.new_page().expect("page");
    page.set_viewport(Viewport { width: 800, height: 600 }).expect("viewport");
    page.goto(&url, "load", std::time::Duration::from_secs(15)).expect("load");
    settle(&mut page);
    let opts = Options {
        selector: None,
        spacing_scale: vec![5.0, 10.0, 15.0, 25.0],
        spacing_source: Some("DESIGN.md".into()),
    };
    let m = instruments::measure(&mut page, &url, "rhythm", &opts).expect("measure rhythm");
    page.close();
    browser.close();
    let _ = std::fs::remove_file(&tmp);

    // 15px is odd but on the DESIGN.md 5px scale -> must pass!
    assert!(
        !m.findings.iter().any(|f| f.subject.selector.contains("on-scale-15")),
        "15px token from DESIGN.md should not flag: {:#?}",
        m.findings
    );
    // 19px is 4px off 15px (26.7%) -> must flag rhythm.off-scale citing DESIGN.md!
    let off = m
        .findings
        .iter()
        .find(|f| f.check == "rhythm.off-scale" && f.subject.selector.contains("off-scale-19"));
    assert!(off.is_some(), "expected off-scale finding for #off-scale-19: {:#?}", m.findings);
    assert!(off.unwrap().summary.contains("DESIGN.md"), "expected DESIGN.md in summary: {:#?}", off);
}
