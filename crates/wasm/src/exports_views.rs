//! The pixel views (`squint`, `gray`, `notan`, `weight`, `mirror`) over a screenshot's RGBA, for the extension's
//! Views lens (REN-2750): exactly what the CLI's `shot --view` draws, from `impeccable_comp::views`.

use impeccable_comp::raster::Image;
use impeccable_comp::views;
use wasm_bindgen::prelude::*;

/// `kind` drawn over `rgba` (`width * height * 4` bytes, RGBA8), as RGBA8 of the same size. Empty for a kind it
/// doesn't know, an empty size, or bytes that don't match the size.
#[wasm_bindgen]
pub fn pixel_view(kind: &str, width: u32, height: u32, rgba: Vec<u8>) -> Vec<u8> {
    let (width, height) = (width as usize, height as usize);
    // Checked: on wasm32 the product could wrap, and an empty image has nothing for the blur to read.
    let bytes = width.checked_mul(height).and_then(|px| px.checked_mul(4));
    if width == 0 || height == 0 || bytes != Some(rgba.len()) {
        return Vec::new();
    }
    let base = Image { width, height, data: rgba };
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
