//! `views::weight`, the picture `impeccable shot --view weight` draws, byte for byte as it was before its scores were
//! split out for the extension's Heat map (CRC32 of its RGBA, recorded from the code before the split), and those scores.

use impeccable_comp::raster::{self, Image};
use impeccable_comp::{crc32, png_io, views};
use std::path::PathBuf;

fn load(name: &str) -> Image {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    png_io::decode_png(&std::fs::read(path).unwrap()).unwrap().image
}

#[test]
fn weight_draws_the_same_bytes() {
    for (name, crc) in [
        ("build_flat.png", 0xff24da4d),
        ("build_recolor.png", 0x7303ecb5),
        ("build_shift.png", 0x6cbdf2b8),
        ("comp.png", 0xea955651),
        ("hero_build_crop.png", 0xa1be8931),
        ("hero_comp_crop.png", 0x0acb8722),
        ("sample.png", 0xe754a073),
        ("text_heavy.png", 0x5c593d9a),
        ("text_multi.png", 0xe04cf88c),
        ("text_s4.png", 0xdcd87c63),
        ("text_s6.png", 0x0d81d4c0),
    ] {
        assert_eq!(crc32(&views::weight(&load(name)).data), crc, "{name}");
    }
}

#[test]
fn a_cell_is_the_average_of_its_pixels() {
    let img = load("hero_comp_crop.png"); // 616 x 82: the last row of cells is 2 px tall
    let (full, grid) = (views::weight_scores(&img, 1), views::weight_scores(&img, 4));
    assert_eq!((full.cols, full.rows, grid.cols, grid.rows), (616, 82, 154, 21));
    for (k, &score) in grid.data.iter().enumerate() {
        let (x, y) = (k % 154 * 4, k / 154 * 4);
        let cell: Vec<f64> = (y..(y + 4).min(82)).flat_map(|y| (x..x + 4).map(move |x| y * 616 + x)).map(|i| full.data[i] as f64).collect();
        let mean = cell.iter().sum::<f64>() / cell.len() as f64;
        assert!((mean - score as f64).abs() <= 1.0, "cell {k}: {score}, its pixels {mean}");
    }
}

#[test]
fn nothing_on_screen_scores_nothing() {
    for color in [[255, 255, 255, 255], [0, 0, 0, 255], [127, 127, 127, 255], [255, 0, 0, 255], [255, 224, 27, 255], [29, 112, 184, 255], [0, 0, 0, 0]] {
        let mut img = raster::create_image(320, 200, color);
        assert!(views::weight_scores(&img, 4).data.iter().all(|&s| s == 0), "{color:?}");
        for (i, v) in img.data.iter_mut().enumerate() {
            if i % 4 != 3 { *v = v.saturating_add((i * 7 % 5) as u8); }
        }
        assert!(views::weight_scores(&img, 4).data.iter().all(|&s| s == 0), "{color:?} with noise");
    }
}

#[test]
fn any_size_has_a_grid_that_covers_it() {
    for (w, h, cols, rows) in [(0, 0, 0, 0), (9, 0, 3, 0), (1, 1, 1, 1), (3, 2, 1, 1), (10, 7, 3, 2), (6000, 12, 1500, 3), (12, 6000, 3, 1500)] {
        let mut img = raster::create_image(w, h, [255, 255, 255, 255]);
        if w > 0 && h > 0 { raster::fill_rect(&mut img, 0.0, 0.0, w as f64 / 2.0, h as f64, [0.0, 0.0, 0.0, 255.0]); }
        let s = views::weight_scores(&img, 4);
        assert_eq!((s.cols, s.rows, s.data.len()), (cols, rows, cols * rows), "{w} x {h}");
    }
}

/// The extension captures device pixels and scales them to CSS size first.
#[test]
fn a_screen_scores_the_same_at_every_pixel_ratio() {
    let buttons = [(37.0, 41.0, 121.0, 43.0, [20.0, 90.0, 230.0, 255.0]), (203.0, 41.0, 121.0, 43.0, [225.0, 228.0, 232.0, 255.0])];
    let scores = |ratio: f64| {
        let mut shot = raster::create_image((400.0 * ratio) as usize, (240.0 * ratio) as usize, [255, 255, 255, 255]);
        for (x, y, w, h, color) in buttons { raster::fill_rect(&mut shot, (x * ratio).round(), (y * ratio).round(), (w * ratio).round(), (h * ratio).round(), color); }
        let s = views::weight_scores(&raster::resize(&shot, 400.0, 240.0), 4);
        buttons.map(|(x, y, w, h, _)| s.data[((y + h / 2.0) / 4.0) as usize * s.cols + ((x + w / 2.0) / 4.0) as usize] as i32)
    };
    let [strong, quiet] = scores(1.0);
    assert!(strong > 240 && quiet < 64, "{strong} {quiet}");
    for ratio in [1.25, 2.0] {
        let [a, b] = scores(ratio);
        assert!((a - strong).abs() <= 3 && (b - quiet).abs() <= 3, "at {ratio}: {a} {b}, at 1: {strong} {quiet}");
    }
}
