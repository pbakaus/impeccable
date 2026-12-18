//! `views::weight`, the picture `impeccable shot --view weight` draws, and the scores under it that the extension's
//! Heat map reads. The picture is pinned by the CRC32 of its RGBA: a change to the scoring moves every one of them, so
//! look at the new pictures before recording new numbers.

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
        ("build_flat.png", 0xa0fab8de),
        ("build_recolor.png", 0xd0beaa35),
        ("build_shift.png", 0x6b1fc778),
        ("comp.png", 0x30ea565f),
        ("hero_build_crop.png", 0x3b56f140),
        ("hero_comp_crop.png", 0x6ef0c388),
        ("sample.png", 0x318020f2),
        ("text_heavy.png", 0xe95aec66),
        ("text_multi.png", 0x1de5f3f1),
        ("text_s4.png", 0x40d018b3),
        ("text_s6.png", 0xf17b1d9b),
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

/// A band is a surface: it scores nothing however far its color is from the page's, and what sits on it scores
/// against it. So too on a phone-wide screen, where the band is small, and with grain in every pixel.
#[test]
fn a_band_scores_nothing_and_what_is_on_it_stands_out() {
    for (w, h, band, grain) in [(800.0, 500.0, 180.0, 0u32), (390.0, 700.0, 56.0, 0), (800.0, 500.0, 180.0, 4)] {
        let mut img = raster::create_image(w as usize, h as usize, [255, 255, 255, 255]);
        raster::fill_rect(&mut img, 0.0, 0.0, w, band, [31.0, 46.0, 107.0, 255.0]);
        let (logo, button) = ((24.0, band / 2.0 - 12.0, 96.0, 24.0), (24.0, band + 120.0, 120.0, 48.0));
        raster::fill_rect(&mut img, logo.0, logo.1, logo.2, logo.3, [255.0, 255.0, 255.0, 255.0]);
        raster::fill_rect(&mut img, button.0, button.1, button.2, button.3, [20.0, 90.0, 230.0, 255.0]);
        let mut seed = 1u32;
        for (i, v) in img.data.iter_mut().enumerate() {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if grain > 0 && i % 4 != 3 { *v = v.saturating_add((seed >> 24) as u8 % (2 * grain as u8 + 1)).saturating_sub(grain as u8); }
        }
        let s = views::weight_scores(&img, 4);
        let at = |x: f64, y: f64| s.data[(y / 4.0) as usize * s.cols + (x / 4.0) as usize];
        let (on_band, on_page) = (at(w - 40.0, band / 2.0), at(w - 40.0, h - 40.0));
        let (on_logo, on_button) = (at(logo.0 + logo.2 / 2.0, logo.1 + logo.3 / 2.0), at(button.0 + button.2 / 2.0, button.1 + button.3 / 2.0));
        assert!(on_band <= grain as u8 && on_page <= grain as u8, "{w} wide, grain {grain}: band {on_band}, page {on_page}");
        assert!(on_logo > 200 && on_button > 200, "{w} wide, grain {grain}: logo {on_logo}, button {on_button}");
    }
}

/// One scale for every screen: a faint thing scores the same alone as with a strong one far from it.
#[test]
fn a_thing_scores_the_same_whatever_else_is_on_the_page() {
    let left_half = |button: bool| {
        let mut img = raster::create_image(1280, 800, [255, 255, 255, 255]);
        raster::fill_rect(&mut img, 120.0, 140.0, 240.0, 40.0, [240.0, 241.0, 243.0, 255.0]);
        if button { raster::fill_rect(&mut img, 1040.0, 640.0, 140.0, 44.0, [20.0, 90.0, 230.0, 255.0]); }
        let s = views::weight_scores(&img, 4);
        s.data.chunks(s.cols).flat_map(|row| row[..s.cols / 2].to_vec()).collect::<Vec<u8>>()
    };
    let (alone, beside) = (left_half(false), left_half(true));
    let top = |s: &[u8]| s.iter().copied().max().unwrap();
    assert!(top(&alone) > 0 && alone == beside, "alone {}, beside a button {}", top(&alone), top(&beside));
}

/// A surface is one to its very edge: a card that floats on the page gets no frame, and no line where its lower edge
/// fades into a shadow.
#[test]
fn a_card_has_no_frame() {
    let (white, navy) = ([255.0; 4], [15.0, 23.0, 42.0, 255.0]);
    for (page, card, fades) in [(white, navy, false), (navy, white, false), (navy, white, true)] {
        let mut img = raster::create_image(800, 500, page.map(|c| c as u8));
        raster::fill_rect(&mut img, 150.0, 100.0, 500.0, 300.0, card);
        for k in 0..if fades { 20 } else { 0 } {
            raster::fill_rect(&mut img, 150.0, 380.0 + k as f64, 500.0, 1.0, [255.0 - k as f64, 255.0 - k as f64, 255.0 - k as f64, 255.0]);
        }
        let hottest = views::weight_scores(&img, 4).data.into_iter().max().unwrap();
        assert!(hottest <= 8, "card {card:?} on {page:?}, fades {fades}: {hottest}");
    }
}

/// A hairline does not cut a surface in two: a list split by rules and a sheet split into cells are still one page,
/// however dark the bar, the sidebar or the page next to them, and a button on them still stands out.
#[test]
fn rules_and_cells_leave_a_surface_whole() {
    let (navy, rule, blue) = ([15.0, 23.0, 42.0, 255.0], [229.0, 231.0, 235.0, 255.0], [20.0, 90.0, 230.0, 255.0]);
    for (name, w, h, dark, sheet, row, col) in [
        ("a list under a bar", 390.0, 844.0, (0.0, 0.0, 390.0, 56.0), (0.0, 56.0, 390.0, 788.0), 48.0, 390.0),
        ("cells beside a sidebar", 1280.0, 800.0, (0.0, 0.0, 220.0, 800.0), (220.0, 0.0, 1060.0, 800.0), 28.0, 120.0),
        ("a table on a dark page", 1280.0, 800.0, (0.0, 0.0, 1280.0, 800.0), (290.0, 150.0, 700.0, 504.0), 28.0, 175.0),
    ] {
        let mut img = raster::create_image(w as usize, h as usize, [255, 255, 255, 255]);
        raster::fill_rect(&mut img, dark.0, dark.1, dark.2, dark.3, navy);
        raster::fill_rect(&mut img, sheet.0, sheet.1, sheet.2, sheet.3, [255.0; 4]);
        for k in 0..(sheet.3 / row) as usize {
            raster::fill_rect(&mut img, sheet.0, sheet.1 + k as f64 * row, sheet.2, 1.0, rule);
        }
        for k in 0..(sheet.2 / col) as usize {
            raster::fill_rect(&mut img, sheet.0 + k as f64 * col, sheet.1, 1.0, sheet.3, rule);
        }
        let button = (sheet.0 + 16.0, sheet.1 + 3.0 * row + 4.0, 88.0, 20.0);
        raster::fill_rect(&mut img, button.0, button.1, button.2, button.3, blue);
        let s = views::weight_scores(&img, 4);
        let at = |x: f64, y: f64| s.data[(y / 4.0) as usize * s.cols + (x / 4.0) as usize];
        let on_button = at(button.0 + button.2 / 2.0, button.1 + button.3 / 2.0);
        // The lower half of the sheet, away from the button and from the sheet's own edge.
        let (mut x, mut on_sheet) = (sheet.0 + 32.0, 0);
        while x < sheet.0 + sheet.2 - 32.0 {
            let mut y = sheet.1 + sheet.3 / 2.0;
            while y < sheet.1 + sheet.3 - 32.0 {
                on_sheet = on_sheet.max(at(x, y));
                y += 4.0;
            }
            x += 4.0;
        }
        assert!(on_sheet <= 12 && on_button > 200, "{name}: sheet {on_sheet}, button {on_button}");
    }
}
