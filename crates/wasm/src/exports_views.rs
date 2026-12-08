//! The views of what's on screen, exactly what the CLI's `shot --view` draws: the pixel views (`squint`, `gray`,
//! `notan`, `weight`, `mirror`) over a screenshot's RGBA from `impeccable_comp::views`, for the extension's Views lens
//! (REN-2750), and the layout views (`boxes`, `guides`, `gaps`) over the loaded snapshot from `impeccable_shot`, for
//! the agent's `browser_look view` (REN-2053).

use crate::dom_source::with_snapshot_mut;
use base64::{engine::general_purpose::STANDARD, Engine};
use impeccable_comp::raster::Image;
use impeccable_comp::views;
use impeccable_core::browser::snapshot::InstrumentFacts;
use wasm_bindgen::prelude::*;

/// `rgba` as an image of `width` x `height`, when its bytes are exactly that size.
fn image(width: u32, height: u32, rgba: Vec<u8>) -> Option<Image> {
    let (width, height) = (width as usize, height as usize);
    // Checked: on wasm32 the product could wrap, and an empty image has nothing for the blur to read.
    let bytes = width.checked_mul(height).and_then(|px| px.checked_mul(4));
    (width != 0 && height != 0 && bytes == Some(rgba.len())).then_some(Image { width, height, data: rgba })
}

/// `kind` drawn over `rgba` (`width * height * 4` bytes, RGBA8), as RGBA8 of the same size. Empty for a kind it
/// doesn't know, an empty size, or bytes that don't match the size.
#[wasm_bindgen]
pub fn pixel_view(kind: &str, width: u32, height: u32, rgba: Vec<u8>) -> Vec<u8> {
    let Some(base) = image(width, height, rgba) else { return Vec::new() };
    let drawn = match kind {
        "squint" => views::squint(&base),
        "gray" => views::gray(&base),
        "notan" => views::notan(&base),
        "weight" => views::weight(&base),
        "mirror" => views::mirror(&base),
        _ => return Vec::new(),
    };
    drawn.data
}

/// The grid the Heat map's scores come in, in pixels of the picture.
const SCORE_CELL: usize = 4;

/// How strongly each part of a picture stands out, for the extension's Heat map: the numbers behind the `weight` view of
/// the same `rgba`, without its picture. `{"cell":4,"cols":360,"rows":225,"scores":"…"}`: one score for each `cell` x
/// `cell` pixels, row by row, 0 (blends in) to 255 (stands out), as base64, so it goes through a message as it is. Give
/// it the capture at CSS size, as the views get it: the blur and the grid are in the picture's pixels. A picture with
/// nothing on it is all 0. Empty where `pixel_view` is.
#[wasm_bindgen]
pub fn weight_scores_json(width: u32, height: u32, rgba: Vec<u8>) -> String {
    let Some(base) = image(width, height, rgba) else { return String::new() };
    let views::Scores { cell, cols, rows, data } = views::weight_scores(&base, SCORE_CELL);
    format!(r#"{{"cell":{cell},"cols":{cols},"rows":{rows},"scores":"{}"}}"#, STANDARD.encode(data))
}

/// The layout view `kind` (`boxes`, `guides`, `gaps`) of the loaded snapshot, with the instrument facts `facts_json`
/// (`{ dpr, glyphs, drawn, centred_x }`, measured over the same capture) attached, over `rgba`: a picture of the
/// snapshot's viewport, scaled to `width` x `height`. RGBA8 of the same size; empty for a kind it doesn't know, a
/// size that doesn't match, facts that don't parse, or no snapshot loaded. The snapshot stays loaded; the caller
/// clears it.
#[wasm_bindgen]
pub fn layout_view(kind: &str, width: u32, height: u32, rgba: Vec<u8>, facts_json: &str) -> Vec<u8> {
    let Some(base) = image(width, height, rgba) else { return Vec::new() };
    let Ok(facts) = serde_json::from_str::<InstrumentFacts>(facts_json) else { return Vec::new() };
    with_snapshot_mut(|dom| {
        let Some(dom) = dom else { return Vec::new() };
        dom.attach_instrument_facts(facts);
        let scale = if dom.snap.inner_width > 0.0 { base.width as f64 / dom.snap.inner_width } else { 1.0 };
        let drawn = match kind {
            "boxes" => impeccable_shot::render_boxes(&*dom, base.width, base.height, scale),
            "guides" => impeccable_shot::render_guides(&base, &*dom, scale),
            "gaps" => impeccable_shot::render_gaps(&base, &*dom, scale),
            _ => return Vec::new(),
        };
        drawn.data
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dom_source::{snapshot_clear, snapshot_load};

    fn page() -> Vec<u8> {
        // A white page with a dark block in its left half: every view keeps the size, and mirror moves the block.
        let (w, h) = (8, 4);
        let mut data = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w / 2 {
                let i = (y * w + x) * 4;
                data[i..i + 3].copy_from_slice(&[20, 20, 20]);
            }
        }
        data
    }

    #[test]
    fn each_view_keeps_the_size_and_mirror_flips() {
        for kind in ["squint", "gray", "notan", "weight", "mirror"] {
            assert_eq!(pixel_view(kind, 8, 4, page()).len(), 8 * 4 * 4, "{kind}");
        }
        let mirrored = pixel_view("mirror", 8, 4, page());
        assert_eq!(&mirrored[0..3], &[255, 255, 255], "the dark block moved to the right");
    }

    #[test]
    fn refuses_unknown_kinds_and_wrong_sizes() {
        assert!(pixel_view("boxes", 8, 4, page()).is_empty());
        assert!(pixel_view("gray", 9, 4, page()).is_empty());
        assert!(pixel_view("squint", 0, 1, Vec::new()).is_empty(), "no size, nothing to blur");
        assert!(pixel_view("mirror", u32::MAX, u32::MAX, page()).is_empty(), "a size that would wrap");
    }

    #[test]
    fn scores_come_with_their_grid() {
        let out: serde_json::Value = serde_json::from_str(&weight_scores_json(8, 4, page())).unwrap();
        assert_eq!((&out["cell"], &out["cols"], &out["rows"]), (&4.into(), &2.into(), &1.into()));
        let scores = STANDARD.decode(out["scores"].as_str().unwrap()).unwrap();
        assert_eq!(scores.len(), 2);
        assert!(weight_scores_json(9, 4, page()).is_empty(), "a size that doesn't match");
        assert!(weight_scores_json(0, 1, Vec::new()).is_empty());
        assert!(weight_scores_json(u32::MAX, u32::MAX, page()).is_empty(), "a size that would wrap");
    }

    /// Three filled bars on a 400 x 300 viewport, the third 2 px right of the others: one `measure align` miss.
    fn snapshot(scroll_y: f64) -> String {
        snapshot_at(scroll_y, 0.0)
    }

    /// The same bars `dy` px further down the viewport (up, when negative).
    fn snapshot_at(scroll_y: f64, dy: f64) -> String {
        let (a, b, c) = (20.0 + dy, 80.0 + dy, 140.0 + dy);
        format!(
            r#"{{
              "v": 1, "innerWidth": 400, "innerHeight": 300, "scrollX": 0, "scrollY": {scroll_y},
              "styleProps": ["display", "backgroundColor"], "strings": ["block", "rgb(58, 91, 217)", "rgba(0, 0, 0, 0)"],
              "documentElement": 1, "body": 2,
              "els": [
                {{"t":"HTML","c":[2],"s":[0,2],"r":[0,0,400,300]}},
                {{"t":"BODY","p":1,"c":[3,4,5],"s":[0,2],"r":[0,0,400,300]}},
                {{"t":"DIV","p":2,"c":[],"s":[0,1],"r":[100,{a},200,40]}},
                {{"t":"DIV","p":2,"c":[],"s":[0,1],"r":[100,{b},150,40]}},
                {{"t":"DIV","p":2,"c":[],"s":[0,1],"r":[102,{c},180,40]}}
              ]
            }}"#
        )
    }

    fn drawn(kind: &str, snap: &str, width: u32, height: u32) -> Vec<u8> {
        assert_eq!(snapshot_load(snap), 5);
        let out = layout_view(kind, width, height, vec![255u8; (width * height * 4) as usize], "{}");
        snapshot_clear();
        out
    }

    #[test]
    fn layout_views_draw_the_loaded_snapshot_at_the_pictures_scale() {
        snapshot_clear();
        assert!(layout_view("boxes", 400, 300, vec![255u8; 400 * 300 * 4], "{}").is_empty(), "no snapshot loaded");
        for kind in ["boxes", "guides", "gaps"] {
            let out = drawn(kind, &snapshot(0.0), 400, 300);
            assert_eq!(out.len(), 400 * 300 * 4, "{kind}");
            assert!(out.chunks_exact(4).any(|p| p[..3] != [255, 255, 255]), "{kind} drew something");
        }
        // A picture at half the CSS size draws at half the scale: the first bar's left edge is at x 50, not 100.
        let half = drawn("boxes", &snapshot(0.0), 200, 150);
        let at = |x: usize, y: usize| &half[(y * 200 + x) * 4..(y * 200 + x) * 4 + 3];
        assert_ne!(at(55, 20), &[255, 255, 255], "inside the first bar");
        assert_eq!(at(45, 20), &[255, 255, 255], "left of it");
        assert!(drawn("squint", &snapshot(0.0), 400, 300).is_empty(), "a pixel view isn't a layout view");
        assert_eq!(snapshot_load(&snapshot(0.0)), 5);
        assert!(layout_view("guides", 400, 300, vec![255u8; 400 * 300 * 4], "not json").is_empty());
        snapshot_clear();
    }

    /// The agent’s tab is rarely at the top: `guides` (impeccable-shot) draws its align callouts where the elements are in the picture,
    /// however far the page is scrolled.
    #[test]
    fn guides_draw_the_same_picture_wherever_the_page_is_scrolled() {
        let top = drawn("guides", &snapshot(0.0), 400, 300);
        let red = top.chunks_exact(4).filter(|p| p[0] > 180 && p[1] < 70 && p[2] < 70).count();
        assert!(red > 50, "the miss is called out ({red} red px)");
        assert!(drawn("guides", &snapshot(900.0), 400, 300) == top, "scrolled 900 px, the same picture");
        // Scrolled so the two bars it should meet are above the picture and the one that's off is at its top: still
        // called out where it is.
        let past = drawn("guides", &snapshot_at(1000.0, -140.0), 400, 300);
        let red = past.chunks_exact(4).filter(|p| p[0] > 180 && p[1] < 70 && p[2] < 70).count();
        assert!(red > 50, "the miss is called out with its anchors scrolled away ({red} red px)");
    }
}
