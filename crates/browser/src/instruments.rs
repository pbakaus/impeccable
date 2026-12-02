//! The CDP adapter of the instruments (`impeccable measure`): take a loaded
//! page into a [`SnapshotDom`] carrying the instrument facts, run a core
//! instrument over it, and take the magnified crops its findings name.
//!
//! The measurement itself is `impeccable_core::instrument`, written against
//! the `Dom` trait; nothing here decides anything about a design. The
//! extension and the live overlay reach the same instruments through their
//! own `Dom` and need none of this.

use base64::Engine;
use impeccable_core::browser::dom::Dom;
use impeccable_core::browser::snapshot::{InstrumentFacts, SnapshotDom};
use impeccable_core::instrument::{self, Options};
use impeccable_core::instruments::{Crop, Measurement, Size, Target};

use crate::cdp::Page;
use crate::snapshot_engine::{capture_snapshot, ensure_snapshot_js};

/// The page-side pass behind `Dom::glyph_edges` and `Dom::drawn_bounds`
/// (`browser-bundle/16-instrument-facts.js`, installed with the snapshot
/// producer) over the capture [`capture_snapshot`] just kept.
const INSTRUMENT_FACTS_JS: &str = "window.__impeccableSnapshot.instrumentFacts(window.__impCap)";

/// Snapshot the page at the top of the document and attach the instrument
/// facts measured over the same elements. Runs a reveal sweep first on
/// scrollable pages so below-the-fold `IntersectionObserver` scroll-reveal
/// sections reach their settled opacity before measurement.
pub fn capture_instrument_dom(page: &mut Page<'_>) -> Result<SnapshotDom, String> {
    let scrollable = page
        .evaluate_value(
            "Math.max(document.documentElement.scrollHeight || 0, document.body?.scrollHeight || 0) > window.innerHeight + 1",
        )
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if scrollable {
        let _ = crate::reveal_sweep(page);
    }
    let _ = page.evaluate("window.scrollTo({ left: 0, top: 0, behavior: 'instant' })");
    ensure_snapshot_js(page).map_err(|e| e.message)?;
    let mut dom = capture_snapshot(page).map_err(|e| e.message)?;
    let raw = page.evaluate_value(INSTRUMENT_FACTS_JS).map_err(|e| e.message)?;
    if let Some(e) = raw.get("error").and_then(|v| v.as_str()) {
        return Err(e.to_string());
    }
    let facts: InstrumentFacts = serde_json::from_value(raw).map_err(|e| format!("instrument facts did not parse: {e}"))?;
    dom.attach_instrument_facts(facts);
    Ok(dom)
}

/// Run `name` over the loaded page. `Err` for an unknown instrument or a
/// page that could not be measured.
pub fn measure(page: &mut Page<'_>, url: &str, name: &str, options: &Options) -> Result<Measurement, String> {
    if !instrument::INSTRUMENTS.contains(&name) {
        return Err(format!("no instrument named {name} (instruments: {})", instrument::INSTRUMENTS.join(", ")));
    }
    let dom = capture_instrument_dom(page)?;
    let (dw, dh) = page.content_size().unwrap_or((dom.inner_width(), dom.inner_height()));
    let target = Target {
        url: url.to_string(),
        viewport: Size { w: dom.inner_width(), h: dom.inner_height() },
        document: Size { w: dw, h: dh },
    };
    instrument::run(name, &dom, target, options).expect("listed instrument")
}

/// A crop's PNG bytes, rendered at the crop's scale.
pub fn crop_png(page: &mut Page<'_>, crop: &Crop) -> Result<Vec<u8>, String> {
    let r = crop.rect;
    let data = page.screenshot_clip_scaled(r.x, r.y, r.w, r.h, crop.scale).map_err(|e| e.message)?;
    base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| e.to_string())
}
