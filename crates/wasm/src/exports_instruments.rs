//! The instruments for the extension: `impeccable_core::instrument` over the
//! snapshot `snapshot_load` holds, with the geometry facts
//! (`browser-bundle/16-instrument-facts.js`) the content script measured over
//! the same capture. The CLI runs the same instrument over the same
//! `SnapshotDom` (crates/browser/src/instruments.rs).

use crate::dom_source::with_snapshot_mut;
use impeccable_core::browser::snapshot::InstrumentFacts;
use impeccable_core::instrument::{self, Options};
use impeccable_core::instruments::Target;
use wasm_bindgen::prelude::*;

/// The instrument `name` (`align` or `optical`, `instrument::INSTRUMENTS`)
/// over the loaded snapshot: attaches `facts_json` (`{ dpr, glyphs, drawn,
/// centred_x }`) to it and measures for `target_json` (`{ url, viewport:
/// { w, h }, document: { w, h } }`). A non-empty `selector` measures only
/// inside the elements it matches (a pick); empty measures the whole page.
/// Returns the Measurement as JSON (document coordinates), or
/// `{ "error": … }`. The snapshot stays loaded; the caller clears it.
#[wasm_bindgen]
pub fn measure_instrument_json(name: &str, facts_json: &str, target_json: &str, selector: &str) -> String {
    let run = || -> Result<String, String> {
        let facts: InstrumentFacts = serde_json::from_str(facts_json).map_err(|e| format!("facts did not parse: {e}"))?;
        let target: Target = serde_json::from_str(target_json).map_err(|e| format!("target did not parse: {e}"))?;
        with_snapshot_mut(|dom| {
            let dom = dom.ok_or("no snapshot loaded")?;
            dom.attach_instrument_facts(facts);
            let options = Options { selector: (!selector.is_empty()).then(|| selector.to_string()) };
            let m = instrument::run(name, &*dom, target, &options).ok_or_else(|| format!("{name} is not an instrument"))??;
            serde_json::to_string(&m).map_err(|e| e.to_string())
        })
    };
    run().unwrap_or_else(|e| serde_json::json!({ "error": e }).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dom_source::{snapshot_clear, snapshot_load};

    /// Three paragraphs whose boxes line up; the facts put the third one's
    /// text 2 px right of the others, so only facts that reached the
    /// instrument can find the miss.
    const SNAPSHOT: &str = r#"{
      "v": 1, "innerWidth": 1280, "innerHeight": 800,
      "styleProps": ["display", "textAlign"], "strings": ["block", "left"],
      "documentElement": 1, "body": 2,
      "els": [
        {"t":"HTML","c":[2],"s":[0,1],"r":[0,0,1280,800]},
        {"t":"BODY","p":1,"c":[3,4,5],"s":[0,1],"r":[0,0,1280,800]},
        {"t":"P","p":2,"c":["Hello there"],"s":[0,1],"r":[100,0,480,24]},
        {"t":"P","p":2,"c":["Hello again"],"s":[0,1],"r":[100,40,480,24]},
        {"t":"P","p":2,"c":["Hello later"],"s":[0,1],"r":[100,80,480,24]}
      ]
    }"#;

    fn para(id: u32, x: f64, y: f64) -> serde_json::Value {
        serde_json::json!([id, {
            "lines": [{ "x": x, "y": y + 2.0, "width": 300.0, "height": 20.0, "top": y + 2.0, "right": x + 300.0, "bottom": y + 22.0, "left": x }],
            "first": { "ch": "H", "origin": x, "ink_left": x + 1.0 },
            "first_letter": null, "last": null,
            "baseline": y + 18.0, "cap_height": 11.0, "x_height": 8.0, "font_size": 16.0
        }])
    }

    #[test]
    fn align_measures_the_loaded_snapshot_with_its_facts() {
        let target = r#"{"url":"https://example.test/","viewport":{"w":1280,"h":800},"document":{"w":1280,"h":800}}"#;
        snapshot_clear();
        assert!(measure_instrument_json("align", "{}", target, "").contains("no snapshot loaded"));

        assert_eq!(snapshot_load(SNAPSHOT), 5);
        let facts = serde_json::json!({ "dpr": 1, "glyphs": [para(3, 100.0, 0.0), para(4, 100.0, 40.0), para(5, 102.0, 80.0)] }).to_string();
        let m: serde_json::Value = serde_json::from_str(&measure_instrument_json("align", &facts, target, "")).unwrap();
        let findings = m["findings"].as_array().unwrap_or_else(|| panic!("{m}"));
        assert_eq!(findings.len(), 1, "{m:#}");
        assert_eq!(findings[0]["check"], "align.left");
        assert_eq!(findings[0]["fix"]["direction"], "left");
        assert_eq!(m["target"]["url"], "https://example.test/");
        // Scoped to a pick: the three paragraphs aren't inside the first one alone, so nothing is off there.
        let scoped: serde_json::Value = serde_json::from_str(&measure_instrument_json("align", &facts, target, "p:first-child")).unwrap();
        assert_eq!(scoped["findings"].as_array().map(Vec::len), Some(0), "{scoped:#}");

        assert!(measure_instrument_json("align", "not json", target, "").contains("facts did not parse"));
        assert!(measure_instrument_json("ruler", "{}", target, "").contains("ruler is not an instrument"));
        snapshot_clear();
    }

    /// REN-2053: over the snapshot the extension captures, no secret field's words reach the Measurement the agent
    /// reads: a password's value attribute, a one-time code's text, an aria-label, id or class on a field marked secret, or a card
    /// code's text inside a labelled row. Each one the element that's off in turn, and each one an anchor.
    #[test]
    fn a_secret_fields_words_never_reach_the_measurement() {
        let els = [
            r#""t":"TEXTAREA","p":2,"c":["918273"],"a":[["autocomplete","one-time-code"]]"#,
            r#""t":"DIV","p":2,"c":["swordfish"],"a":[["data-impeccable-secret-field",""],["aria-label","hunter2-secret"],["id","otp-482913"],["class","code-551177 wide"]]"#,
            r#""t":"INPUT","p":2,"c":[],"a":[["type","password"],["value","pa55word-value"]]"#,
            r#""t":"DIV","p":2,"c":["Plans ",7],"a":[]"#,
        ];
        let target = r#"{"url":"https://example.test/","viewport":{"w":1280,"h":800},"document":{"w":1280,"h":800}}"#;
        for off in 0..els.len() {
            let mut rows: Vec<String> = els
                .iter()
                .enumerate()
                .map(|(k, e)| format!(r#"{{{e},"s":[0,1],"r":[{},{},240,40]}}"#, if k == off { 102 } else { 100 }, k * 60))
                .collect();
            rows.push(r#"{"t":"TEXTAREA","p":6,"c":["737"],"a":[["autocomplete","cc-csc"]],"s":[0,2],"r":[400,180,40,20]}"#.into());
            let snapshot = format!(
                r#"{{"v": 1, "innerWidth": 1280, "innerHeight": 800,
                  "styleProps": ["display", "backgroundColor"], "strings": ["block", "rgb(240, 240, 244)", "rgba(0, 0, 0, 0)"],
                  "documentElement": 1, "body": 2,
                  "els": [{{"t":"HTML","c":[2],"s":[0,2],"r":[0,0,1280,800]}}, {{"t":"BODY","p":1,"c":[3,4,5,6],"s":[0,2],"r":[0,0,1280,800]}}, {}]}}"#,
                rows.join(", ")
            );
            assert_eq!(snapshot_load(&snapshot), 7, "{snapshot}");
            let out = measure_instrument_json("align", "{}", target, "");
            snapshot_clear();
            let m: serde_json::Value = serde_json::from_str(&out).unwrap();
            assert!(!m["findings"].as_array().map(Vec::is_empty).unwrap_or(true), "{off}: {m:#}");
            for value in ["918273", "swordfish", "hunter2-secret", "pa55word-value", "737", "482913", "551177"] {
                assert!(!out.contains(value), "{off}: {value} leaked: {out}");
            }
            if off == 3 {
                assert!(out.contains("Plans"), "the row's own words still label it: {out}");
            }
        }
    }
}
