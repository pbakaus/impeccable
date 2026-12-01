//! SPIKE (REN-2575 follow-up): the design views and the align instrument for
//! the extension. The page side (browser-bundle snapshot capture plus
//! crates/browser/src/instrument_facts.js) runs in the content script; this
//! takes its JSON, and for the views the visible tab's pixels as RGBA.
//!
//! The views renderer is the CLI's own file, compiled in unchanged, to
//! measure what the real thing costs. A real port moves it into a crate both
//! can depend on.

#[cfg(feature = "views")]
#[path = "../../cli/src/shot_views.rs"]
#[allow(dead_code)]
mod shot_views;

#[cfg(feature = "views")]
use impeccable_comp::raster::Image;
use impeccable_core::browser::snapshot::{InstrumentFacts, SnapshotDom};
use impeccable_core::instrument::{self, Options};
use impeccable_core::instruments::Target;
use wasm_bindgen::prelude::*;

fn dom_of(snapshot_json: &str, facts_json: &str) -> Result<SnapshotDom, String> {
    let mut dom = SnapshotDom::from_json(snapshot_json).map_err(|e| format!("snapshot: {e}"))?;
    let facts: InstrumentFacts = serde_json::from_str(facts_json).map_err(|e| format!("facts: {e}"))?;
    dom.attach_instrument_facts(facts);
    Ok(dom)
}

/// The align instrument's Measurement as JSON, or `{ "error": … }`.
#[wasm_bindgen]
pub fn measure_align_json(snapshot_json: &str, facts_json: &str, target_json: &str) -> String {
    let run = || -> Result<String, String> {
        let dom = dom_of(snapshot_json, facts_json)?;
        let target: Target = serde_json::from_str(target_json).map_err(|e| format!("target: {e}"))?;
        let m = instrument::run("align", &dom, target, &Options::default()).ok_or("no align")??;
        serde_json::to_string(&m).map_err(|e| e.to_string())
    };
    run().unwrap_or_else(|e| serde_json::json!({ "error": e }).to_string())
}

/// One view (`guides`, `boxes`, `gaps`, `squint`, `gray`, `notan`, `weight`,
/// `mirror`) over the RGBA base at `scale` device px per CSS px. Returns the
/// view's RGBA (its size can differ: mirror and boxes keep the base's), or an
/// empty vector on an error.
/// The guides view's lines as data (`[{ vertical, pos, kind }]`, CSS px in document space) over a
/// `width` × `height` CSS-px frame: the live overlay draws these instead of pixels.
#[cfg(feature = "views")]
#[wasm_bindgen]
pub fn guide_lines_json(snapshot_json: &str, facts_json: &str, width: f64, height: f64) -> String {
    let Ok(dom) = dom_of(snapshot_json, facts_json) else { return "[]".into() };
    let lines: Vec<serde_json::Value> = shot_views::guide_lines(&dom, width, height)
        .into_iter()
        .map(|l| serde_json::json!({ "vertical": l.vertical, "pos": l.pos, "kind": l.kind }))
        .collect();
    serde_json::Value::Array(lines).to_string()
}

#[cfg(feature = "views")]
#[wasm_bindgen]
pub fn render_view_rgba(view: &str, snapshot_json: &str, facts_json: &str, width: usize, height: usize, rgba: Vec<u8>, scale: f64) -> Vec<u8> {
    let Ok(kinds) = shot_views::parse_views(view) else { return Vec::new() };
    let Ok(dom) = dom_of(snapshot_json, facts_json) else { return Vec::new() };
    let base = Image { width, height, data: rgba };
    match shot_views::render_view(kinds[0], &base, Some(&dom), scale) {
        Ok(img) if img.width == width && img.height == height => img.data,
        _ => Vec::new(),
    }
}
