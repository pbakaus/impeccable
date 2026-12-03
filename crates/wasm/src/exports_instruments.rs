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

/// The align instrument over the loaded snapshot: attaches `facts_json`
/// (`{ dpr, glyphs, drawn, centred_x }`) to it and measures for
/// `target_json` (`{ url, viewport: { w, h }, document: { w, h } }`).
/// Returns the Measurement as JSON (document coordinates), or
/// `{ "error": … }`. The snapshot stays loaded; the caller clears it.
#[wasm_bindgen]
pub fn measure_align_json(facts_json: &str, target_json: &str) -> String {
    let run = || -> Result<String, String> {
        let facts: InstrumentFacts = serde_json::from_str(facts_json).map_err(|e| format!("facts did not parse: {e}"))?;
        let target: Target = serde_json::from_str(target_json).map_err(|e| format!("target did not parse: {e}"))?;
        with_snapshot_mut(|dom| {
            let dom = dom.ok_or("no snapshot loaded")?;
            dom.attach_instrument_facts(facts);
            let m = instrument::run("align", &*dom, target, &Options::default()).expect("align is an instrument")?;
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
        assert!(measure_align_json("{}", target).contains("no snapshot loaded"));

        assert_eq!(snapshot_load(SNAPSHOT), 5);
        let facts = serde_json::json!({ "dpr": 1, "glyphs": [para(3, 100.0, 0.0), para(4, 100.0, 40.0), para(5, 102.0, 80.0)] }).to_string();
        let m: serde_json::Value = serde_json::from_str(&measure_align_json(&facts, target)).unwrap();
        let findings = m["findings"].as_array().unwrap_or_else(|| panic!("{m}"));
        assert_eq!(findings.len(), 1, "{m:#}");
        assert_eq!(findings[0]["check"], "align.left");
        assert_eq!(findings[0]["fix"]["direction"], "left");
        assert_eq!(m["target"]["url"], "https://example.test/");

        assert!(measure_align_json("not json", target).contains("facts did not parse"));
        snapshot_clear();
    }

    /// REN-2053: over the snapshot the extension captures, a password field's value attribute (the one-time code's,
    /// the card number's) never reaches the Measurement the agent reads, even with the field the one that's off.
    #[test]
    fn a_secret_fields_value_never_reaches_the_measurement() {
        let snapshot = r#"{
          "v": 1, "innerWidth": 1280, "innerHeight": 800,
          "styleProps": ["display", "backgroundColor"], "strings": ["block", "rgb(240, 240, 244)", "rgba(0, 0, 0, 0)"],
          "documentElement": 1, "body": 2,
          "els": [
            {"t":"HTML","c":[2],"s":[0,2],"r":[0,0,1280,800]},
            {"t":"BODY","p":1,"c":[3,4,5],"s":[0,2],"r":[0,0,1280,800]},
            {"t":"INPUT","p":2,"c":[],"a":[["type","text"],["autocomplete","cc-number"],["value","4242424242424242"]],"s":[0,1],"r":[100,0,240,40]},
            {"t":"INPUT","p":2,"c":[],"a":[["type","text"],["autocomplete","one-time-code"],["value","918273"]],"s":[0,1],"r":[100,60,240,40]},
            {"t":"INPUT","p":2,"c":[],"a":[["type","password"],["value","hunter2-secret"]],"s":[0,1],"r":[102,120,240,40]}
          ]
        }"#;
        let target = r#"{"url":"https://example.test/","viewport":{"w":1280,"h":800},"document":{"w":1280,"h":800}}"#;
        assert_eq!(snapshot_load(snapshot), 5);
        let out = measure_align_json("{}", target);
        snapshot_clear();
        let m: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(m["findings"].as_array().map(Vec::len), Some(1), "{m:#}");
        assert_eq!(m["findings"][0]["subject"]["label"], "input");
        for value in ["4242424242424242", "918273", "hunter2-secret"] {
            assert!(!out.contains(value), "{value} leaked: {out}");
        }
    }
}
