//! Deterministic pixel views and contact-sheet composition for
//! `impeccable shot --view <name> [--sheet]`.
//!
//! Pure over RGBA8 [`Image`]s and reuses [`crate::metrics`] (`to_gray`,
//! `blur_gray`, `dominant_colors`) plus [`crate::raster`] so every pixel view
//! is deterministic, fast, and unit-testable without a browser.

use crate::jsnum::u8w;
use crate::metrics::{self, Gray};
use crate::raster::{self, Image};

fn gray_to_rgba(g: &Gray) -> Image {
    let mut out = Image::new(g.width, g.height);
    for (i, &v) in g.data.iter().enumerate() {
        let b = v.round().clamp(0.0, 255.0) as u8;
        let o = i * 4;
        out.data[o] = b;
        out.data[o + 1] = b;
        out.data[o + 2] = b;
        out.data[o + 3] = 255;
    }
    out
}

/// Pure grayscale (Rec.709 luminance via `metrics::to_gray`).
pub fn gray(img: &Image) -> Image {
    gray_to_rgba(&metrics::to_gray(img))
}

/// Squint view: grayscale + 3-pass separable box blur (Gaussian approximation)
/// at ~0.7% of image width radius, removing high-frequency text identity so
/// only value mass, hierarchy, grouping, and silhouette survive.
pub fn squint(img: &Image) -> Image {
    let g = metrics::to_gray(img);
    let r = ((img.width as f64 * 0.007).round() as i64).clamp(2, 12);
    let b1 = metrics::blur_gray(&g, r);
    let b2 = metrics::blur_gray(&b1, r);
    let b3 = metrics::blur_gray(&b2, r);
    gray_to_rgba(&b3)
}

/// Compute 2-threshold (3-class) Otsu cutpoints `(t1, t2)` over a 256-bin
/// luminance histogram, requiring each class mean to separate by at least
/// `min_sep` luminance levels so flat backgrounds never split on rounding noise.
fn otsu_two_thresholds(data: &[f32], min_sep: f64) -> (f32, f32) {
    if data.is_empty() {
        return (85.0, 170.0);
    }
    let mut hist = [0u64; 256];
    for &v in data {
        let bin = v.round().clamp(0.0, 255.0) as usize;
        hist[bin] += 1;
    }
    let total = data.len() as f64;
    let mut p = [0.0f64; 256];
    let mut s = [0.0f64; 256];
    let mut cp = 0.0;
    let mut cs = 0.0;
    for i in 0..256 {
        let pi = hist[i] as f64 / total;
        cp += pi;
        cs += (i as f64) * pi;
        p[i] = cp;
        s[i] = cs;
    }
    let mu_t = s[255];

    let mut best_var = -1.0f64;
    let mut best = None;
    for t1 in 1..254 {
        let w0 = p[t1];
        if w0 < 1e-4 {
            continue;
        }
        let m0 = s[t1] / w0;
        for t2 in (t1 + 1)..255 {
            let w1 = p[t2] - w0;
            let w2 = 1.0 - p[t2];
            if w1 < 1e-4 || w2 < 1e-4 {
                continue;
            }
            let m1 = (s[t2] - s[t1]) / w1;
            let m2 = (mu_t - s[t2]) / w2;
            if m1 - m0 < min_sep || m2 - m1 < min_sep {
                continue;
            }
            let var = w0 * (m0 - mu_t).powi(2) + w1 * (m1 - mu_t).powi(2) + w2 * (m2 - mu_t).powi(2);
            if var > best_var {
                best_var = var;
                best = Some((t1 as f32 + 0.5, t2 as f32 + 0.5));
            }
        }
    }
    best.unwrap_or((85.0, 170.0))
}

/// Notan view: the page posterized to exactly 3 stark flat values (black,
/// mid-grey, white) via 3-class Otsu thresholding over lightly smoothed
/// luminance so figure/ground and surface value hierarchy read starkly without
/// gradients or anti-aliasing fuzz.
pub fn notan(img: &Image) -> Image {
    let g = metrics::to_gray(img);
    let smooth = metrics::blur_gray(&g, 1);
    let (t1, t2) = otsu_two_thresholds(&smooth.data, 6.0);
    let mut out = Image::new(smooth.width, smooth.height);
    for (i, &v) in smooth.data.iter().enumerate() {
        let px: [u8; 4] = if v < t1 {
            [0, 0, 0, 255]
        } else if v < t2 {
            [128, 128, 128, 255]
        } else {
            [255, 255, 255, 255]
        };
        let o = i * 4;
        out.data[o..o + 4].copy_from_slice(&px);
    }
    out
}

/// Horizontal mirror view: breaks semantic familiarity so balance and
/// asymmetrical weight read as pure shape.
pub fn mirror(img: &Image) -> Image {
    let mut out = Image::new(img.width, img.height);
    let w = img.width;
    for y in 0..img.height {
        let row = y * w;
        for x in 0..w {
            let src = (row + x) * 4;
            let dst = (row + (w - 1 - x)) * 4;
            out.data[dst..dst + 4].copy_from_slice(&img.data[src..src + 4]);
        }
    }
    out
}

fn parse_hex_luma(hex: &str) -> Option<f64> {
    let h = hex.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()? as f64;
    let g = u8::from_str_radix(&h[2..4], 16).ok()? as f64;
    let b = u8::from_str_radix(&h[4..6], 16).ok()? as f64;
    Some(0.2126 * r + 0.7152 * g + 0.0722 * b)
}

fn heat_color(t: f64) -> [f64; 3] {
    let stops: [(f64, [f64; 3]); 5] = [
        (0.00, [18.0, 24.0, 38.0]),
        (0.25, [20.0, 122.0, 152.0]),
        (0.50, [238.0, 190.0, 44.0]),
        (0.75, [236.0, 96.0, 34.0]),
        (1.00, [246.0, 32.0, 56.0]),
    ];
    let t = t.clamp(0.0, 1.0);
    for w in stops.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let u = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
            return [
                c0[0] + (c1[0] - c0[0]) * u,
                c0[1] + (c1[1] - c0[1]) * u,
                c0[2] + (c1[2] - c0[2]) * u,
            ];
        }
    }
    stops[4].1
}

/// How strongly each pixel stands out, for [`weight`] and [`weight_scores`].
struct Standing {
    gray: Gray,
    smooth: Gray,
    /// The smoothed value that counts as 1.
    ceil: f64,
    /// Centre of mass, from the values before smoothing.
    center: (f64, f64),
}

impl Standing {
    /// Pixel `i`, from 0 (blends in) to 1 (stands out).
    fn at(&self, i: usize) -> f64 {
        (self.smooth.data[i] as f64 / self.ceil).clamp(0.0, 1.0)
    }
}

/// Works on both light and dark grounds by measuring value contrast from the
/// page's dominant background luminance, plus chroma (saturation) and local
/// edge energy. `img` must not be empty.
fn standing(img: &Image) -> Standing {
    let w = img.width;
    let h = img.height;
    let g = metrics::to_gray(img);
    let bg_luma = metrics::dominant_colors(img, 4, 4)
        .first()
        .and_then(|c| parse_hex_luma(&c.hex))
        .unwrap_or(255.0);

    let n = w * h;
    let mut raw = vec![0f32; n];
    let mut sum_w = 0f64;
    let mut sum_x = 0f64;
    let mut sum_y = 0f64;

    for y in 0..h {
        let row = y * w;
        let ym1 = y.saturating_sub(1) * w;
        let yp1 = (y + 1).min(h - 1) * w;
        for x in 0..w {
            let idx = row + x;
            let p = idx * 4;
            let a = img.data[p + 3] as f64 / 255.0;
            let r = img.data[p] as f64 * a + 255.0 * (1.0 - a);
            let gg = img.data[p + 1] as f64 * a + 255.0 * (1.0 - a);
            let b = img.data[p + 2] as f64 * a + 255.0 * (1.0 - a);
            let dv = ((g.data[idx] as f64) - bg_luma).abs() / 255.0;
            let sat = (r.max(gg).max(b) - r.min(gg).min(b)) / 255.0;
            let xm1 = x.saturating_sub(1);
            let xp1 = (x + 1).min(w - 1);
            let gx = (g.data[row + xp1] as f64 - g.data[row + xm1] as f64).abs();
            let gy = (g.data[yp1 + x] as f64 - g.data[ym1 + x] as f64).abs();
            let edge = ((gx + gy) / 255.0).min(1.0);
            let wt = (0.50 * dv + 0.35 * sat + 0.15 * edge + 0.25 * dv * sat).min(1.0);
            raw[idx] = wt as f32;
            sum_w += wt;
            sum_x += (x as f64 + 0.5) * wt;
            sum_y += (y as f64 + 0.5) * wt;
        }
    }

    let center = if sum_w > 1e-6 {
        (sum_x / sum_w, sum_y / sum_w)
    } else {
        (w as f64 / 2.0, h as f64 / 2.0)
    };

    let blur_r = ((w as f64 * 0.014).round() as i64).clamp(3, 22);
    let smooth = metrics::blur_gray(
        &metrics::blur_gray(&Gray { width: w, height: h, data: raw }, blur_r),
        blur_r,
    );

    // 99th-percentile ceiling (floored at 0.30 so sparse pages don't blow up noise).
    let mut sample: Vec<f32> = smooth.data.iter().step_by(7).copied().collect();
    sample.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p99 = sample
        .get((sample.len() * 99) / 100)
        .copied()
        .unwrap_or(0.5) as f64;
    let ceil = p99.max(0.30);
    Standing { gray: g, smooth, ceil, center }
}

/// [`weight_scores`]: one score per `cell` x `cell` pixels, row by row, the last
/// column and row over what is left of the picture.
pub struct Scores {
    pub cell: usize,
    pub cols: usize,
    pub rows: usize,
    /// 0 (blends in) to 255 (stands out).
    pub data: Vec<u8>,
}

/// A smoothed picture whose values are all within this of each other has nothing
/// on it. On a plain ground it is a tenth of the way up the scale.
const FLAT: f32 = 0.03;

/// The numbers [`weight`] colors, averaged over a grid and with nothing drawn.
/// [`weight`] scales every picture to its own strongest part, so one flat strong
/// color is all 1 there; here a picture with nothing on it is all 0.
pub fn weight_scores(img: &Image, cell: usize) -> Scores {
    let cell = cell.max(1);
    let (w, h) = (img.width, img.height);
    let (cols, rows) = (w.div_ceil(cell), h.div_ceil(cell));
    let mut data = vec![0u8; cols * rows];
    if data.is_empty() {
        return Scores { cell, cols, rows, data };
    }
    let field = standing(img);
    let (lo, hi) = field.smooth.data.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
    if hi - lo >= FLAT {
        for (k, score) in data.iter_mut().enumerate() {
            let (x0, y0) = (k % cols * cell, k / cols * cell);
            let (x1, y1) = ((x0 + cell).min(w), (y0 + cell).min(h));
            let sum: f64 = (y0..y1).flat_map(|y| (y * w + x0)..(y * w + x1)).map(|i| field.at(i)).sum();
            *score = (sum / ((x1 - x0) * (y1 - y0)) as f64 * 255.0).round() as u8;
        }
    }
    Scores { cell, cols, rows, data }
}

/// Visual-weight heat map ([`standing`]) with centre-of-mass crosshair and
/// geometric center reference axes.
pub fn weight(img: &Image) -> Image {
    let w = img.width;
    let h = img.height;
    if w == 0 || h == 0 {
        return img.clone();
    }
    let field = standing(img);
    let (g, (cx, cy)) = (&field.gray, field.center);

    let mut out = Image::new(w, h);
    for i in 0..w * h {
        let hc = heat_color(field.at(i));
        // Subtle 18% grayscale page ghost so the viewer can see which element sits under each mass.
        let lum = g.data[i] as f64;
        let ghost = 0.18;
        let o = i * 4;
        out.data[o] = u8w(hc[0] * (1.0 - ghost) + lum * ghost);
        out.data[o + 1] = u8w(hc[1] * (1.0 - ghost) + lum * ghost);
        out.data[o + 2] = u8w(hc[2] * (1.0 - ghost) + lum * ghost);
        out.data[o + 3] = 255;
    }

    // Geometric center axes (faint dashed white).
    let mid_x = w as f64 / 2.0;
    let mid_y = h as f64 / 2.0;
    draw_dashed_vline(&mut out, mid_x, 0.0, h as f64, [255.0, 255.0, 255.0, 125.0], 1.0, 6.0, 6.0);
    draw_dashed_hline(&mut out, mid_y, 0.0, w as f64, [255.0, 255.0, 255.0, 125.0], 1.0, 6.0, 6.0);

    // Centroid crosshair (dark outline + crisp white foreground).
    let arm = 26.0;
    let rad = 14.0;
    let dark = [14.0, 16.0, 22.0, 240.0];
    let white = [255.0, 255.0, 255.0, 255.0];
    raster::fill_rect(&mut out, cx - arm - 1.0, cy - 2.0, (arm + 1.0) * 2.0, 4.0, dark);
    raster::fill_rect(&mut out, cx - 2.0, cy - arm - 1.0, 4.0, (arm + 1.0) * 2.0, dark);
    draw_circle_outline(&mut out, cx, cy, rad, 4.0, dark);
    raster::fill_rect(&mut out, cx - arm, cy - 1.0, arm * 2.0, 2.0, white);
    raster::fill_rect(&mut out, cx - 1.0, cy - arm, 2.0, arm * 2.0, white);
    draw_circle_outline(&mut out, cx, cy, rad, 2.0, white);
    raster::fill_rect(&mut out, cx - 3.0, cy - 3.0, 6.0, 6.0, [255.0, 64.0, 82.0, 255.0]);

    // Offset badge near centroid (clamped inside frame).
    let dx_pct = ((cx - mid_x) / w as f64 * 100.0).round() as i64;
    let dy_pct = ((cy - mid_y) / h as f64 * 100.0).round() as i64;
    let sx = if dx_pct >= 0 { "+" } else { "" };
    let sy = if dy_pct >= 0 { "+" } else { "" };
    let label = format!("COM {sx}{dx_pct}%X {sy}{dy_pct}%Y");
    let lw = raster::text_width(&label, 2.0) + 10.0;
    let lx = (cx + rad + 8.0).min((w as f64 - lw - 6.0).max(4.0)).max(4.0);
    let ly = (cy - 12.0).clamp(4.0, (h as f64 - 28.0).max(4.0));
    raster::draw_label(&mut out, &label, lx, ly, white, [16.0, 18.0, 24.0, 230.0], 2.0, 5.0);

    out
}

/// Fade an image toward white by `amount` in `0.0..=1.0`, making overlays
/// (hairlines, gap bars, labels) readable without losing page context.
pub fn fade_toward_white(img: &Image, amount: f64) -> Image {
    let a = amount.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let mut out = img.clone();
    let mut i = 0;
    while i < out.data.len() {
        out.data[i] = u8w(out.data[i] as f64 * inv + 255.0 * a);
        out.data[i + 1] = u8w(out.data[i + 1] as f64 * inv + 255.0 * a);
        out.data[i + 2] = u8w(out.data[i + 2] as f64 * inv + 255.0 * a);
        out.data[i + 3] = 255;
        i += 4;
    }
    out
}

/// Alpha-blend a single pixel safely.
#[inline]
fn blend_px(img: &mut Image, x: i64, y: i64, rgba: [f64; 4]) {
    if x < 0 || y < 0 || x >= img.width as i64 || y >= img.height as i64 {
        return;
    }
    let a = (rgba[3] / 255.0).clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let o = ((y as usize) * img.width + x as usize) * 4;
    if a >= 1.0 {
        img.data[o] = u8w(rgba[0]);
        img.data[o + 1] = u8w(rgba[1]);
        img.data[o + 2] = u8w(rgba[2]);
        img.data[o + 3] = 255;
    } else {
        for c in 0..3 {
            img.data[o + c] = u8w(rgba[c] * a + img.data[o + c] as f64 * (1.0 - a));
        }
        img.data[o + 3] = u8w((img.data[o + 3] as f64).max(a * 255.0));
    }
}

/// Draw a filled rounded rectangle (radius `r` clamped to `min(w, h) / 2`).
pub fn fill_rounded_rect(img: &mut Image, x: f64, y: f64, w: f64, h: f64, r: f64, rgba: [f64; 4]) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let rad = r.max(0.0).min(w / 2.0).min(h / 2.0);
    if rad < 1.0 {
        raster::fill_rect(img, x, y, w, h, rgba);
        return;
    }
    let x0 = x.floor().max(0.0) as i64;
    let y0 = y.floor().max(0.0) as i64;
    let x1 = (x + w).ceil().min(img.width as f64) as i64;
    let y1 = (y + h).ceil().min(img.height as f64) as i64;
    let left_c = x + rad;
    let right_c = x + w - rad;
    let top_c = y + rad;
    let bot_c = y + h - rad;
    let r2 = rad * rad;
    for py in y0..y1 {
        let fy = py as f64 + 0.5;
        let dy = if fy < top_c {
            top_c - fy
        } else if fy > bot_c {
            fy - bot_c
        } else {
            0.0
        };
        for px in x0..x1 {
            let fx = px as f64 + 0.5;
            if fx < x || fx > x + w || fy < y || fy > y + h {
                continue;
            }
            let dx = if fx < left_c {
                left_c - fx
            } else if fx > right_c {
                fx - right_c
            } else {
                0.0
            };
            if dx * dx + dy * dy <= r2 {
                blend_px(img, px, py, rgba);
            }
        }
    }
}

/// Draw a stroked rounded rectangle outline of `thickness` px.
pub fn stroke_rounded_rect(
    img: &mut Image,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    r: f64,
    rgba: [f64; 4],
    thickness: f64,
) {
    if w <= 0.0 || h <= 0.0 || thickness <= 0.0 {
        return;
    }
    let rad = r.max(0.0).min(w / 2.0).min(h / 2.0);
    if rad < 1.0 {
        raster::stroke_rect(img, x, y, w, h, rgba, thickness);
        return;
    }
    let x0 = x.floor().max(0.0) as i64;
    let y0 = y.floor().max(0.0) as i64;
    let x1 = (x + w).ceil().min(img.width as f64) as i64;
    let y1 = (y + h).ceil().min(img.height as f64) as i64;
    let left_c = x + rad;
    let right_c = x + w - rad;
    let top_c = y + rad;
    let bot_c = y + h - rad;
    let inner_r = (rad - thickness).max(0.0);
    let r2_out = rad * rad;
    let r2_in = inner_r * inner_r;
    for py in y0..y1 {
        let fy = py as f64 + 0.5;
        if fy < y || fy > y + h {
            continue;
        }
        let dy = if fy < top_c {
            top_c - fy
        } else if fy > bot_c {
            fy - bot_c
        } else {
            0.0
        };
        for px in x0..x1 {
            let fx = px as f64 + 0.5;
            if fx < x || fx > x + w {
                continue;
            }
            let dx = if fx < left_c {
                left_c - fx
            } else if fx > right_c {
                fx - right_c
            } else {
                0.0
            };
            let inside_outer = dx * dx + dy * dy <= r2_out;
            if !inside_outer {
                continue;
            }
            let in_inner = fx >= x + thickness
                && fx <= x + w - thickness
                && fy >= y + thickness
                && fy <= y + h - thickness
                && (dx == 0.0 || dy == 0.0 || dx * dx + dy * dy <= r2_in);
            if !in_inner {
                blend_px(img, px, py, rgba);
            }
        }
    }
}

/// Dashed vertical line from `y0` to `y1` at `x`.
pub fn draw_dashed_vline(
    img: &mut Image,
    x: f64,
    y0: f64,
    y1: f64,
    rgba: [f64; 4],
    thickness: f64,
    dash: f64,
    gap: f64,
) {
    let mut y = y0.min(y1);
    let end = y0.max(y1);
    let step = (dash + gap).max(1.0);
    while y < end {
        let len = (end - y).min(dash);
        raster::fill_rect(img, x - thickness / 2.0, y, thickness, len, rgba);
        y += step;
    }
}

/// Dashed horizontal line from `x0` to `x1` at `y`.
pub fn draw_dashed_hline(
    img: &mut Image,
    y: f64,
    x0: f64,
    x1: f64,
    rgba: [f64; 4],
    thickness: f64,
    dash: f64,
    gap: f64,
) {
    let mut x = x0.min(x1);
    let end = x0.max(x1);
    let step = (dash + gap).max(1.0);
    while x < end {
        let len = (end - x).min(dash);
        raster::fill_rect(img, x, y - thickness / 2.0, len, thickness, rgba);
        x += step;
    }
}

/// Crisp circle outline centered at `(cx, cy)`.
pub fn draw_circle_outline(
    img: &mut Image,
    cx: f64,
    cy: f64,
    radius: f64,
    thickness: f64,
    rgba: [f64; 4],
) {
    let outer = radius + thickness / 2.0;
    let inner = (radius - thickness / 2.0).max(0.0);
    let r2_out = outer * outer;
    let r2_in = inner * inner;
    let x0 = (cx - outer - 1.0).floor().max(0.0) as i64;
    let y0 = (cy - outer - 1.0).floor().max(0.0) as i64;
    let x1 = (cx + outer + 1.0).ceil().min(img.width as f64) as i64;
    let y1 = (cy + outer + 1.0).ceil().min(img.height as f64) as i64;
    for py in y0..y1 {
        let dy = py as f64 + 0.5 - cy;
        for px in x0..x1 {
            let dx = px as f64 + 0.5 - cx;
            let d2 = dx * dx + dy * dy;
            if d2 <= r2_out && d2 >= r2_in {
                blend_px(img, px, py, rgba);
            }
        }
    }
}

fn resize_nearest(img: &Image, width: f64, height: f64) -> Image {
    let w = (1f64.max(width.round())) as usize;
    let h = (1f64.max(height.round())) as usize;
    if w == img.width && h == img.height {
        return img.clone();
    }
    let mut out = Image::new(w, h);
    let sx = img.width as f64 / w as f64;
    let sy = img.height as f64 / h as f64;
    for y in 0..h {
        let sy_i = (((y as f64 + 0.5) * sy).floor() as usize).min(img.height - 1);
        for x in 0..w {
            let sx_i = (((x as f64 + 0.5) * sx).floor() as usize).min(img.width - 1);
            let src = (sy_i * img.width + sx_i) * 4;
            let dst = (y * w + x) * 4;
            out.data[dst..dst + 4].copy_from_slice(&img.data[src..src + 4]);
        }
    }
    out
}

/// Compose labelled views into one deterministic contact-sheet PNG so a vision
/// model gets one batched look.
pub fn contact_sheet(items: &[(&str, &Image)]) -> Image {
    if items.is_empty() {
        return raster::create_image(64, 64, [238, 240, 244, 255]);
    }
    let n = items.len();
    let cols = if n <= 1 {
        1
    } else if n <= 4 {
        2
    } else {
        3
    };
    let rows = (n + cols - 1) / cols;

    let max_src_w = items.iter().map(|(_, i)| i.width).max().unwrap_or(1);
    let target_w = match cols {
        1 => max_src_w.min(1440),
        2 => max_src_w.min(1200),
        _ => max_src_w.min(760),
    }
    .max(64);

    // Resize every tile to `target_w` preserving aspect ratio (never upscaling).
    // Preserve NOTAN's 3 flat posterized values with nearest-neighbor scaling.
    let tiles: Vec<(&str, Image)> = items
        .iter()
        .map(|(label, img)| {
            let scale = (target_w as f64 / img.width.max(1) as f64).min(1.0);
            let scaled = if (scale - 1.0).abs() < 1e-6 {
                (*img).clone()
            } else if *label == "NOTAN" {
                resize_nearest(img, img.width as f64 * scale, img.height as f64 * scale)
            } else {
                raster::resize(img, img.width as f64 * scale, img.height as f64 * scale)
            };
            (*label, scaled)
        })
        .collect();

    let cell_w = tiles.iter().map(|(_, t)| t.width).max().unwrap_or(target_w);
    let pad = 16usize;
    let gutter = 16usize;
    let header_h = 34usize;

    let mut row_heights = vec![0usize; rows];
    for (idx, (_, t)) in tiles.iter().enumerate() {
        let r = idx / cols;
        row_heights[r] = row_heights[r].max(t.height);
    }

    let total_w = pad * 2 + cols * cell_w + (cols - 1) * gutter;
    let total_h = pad * 2
        + row_heights.iter().map(|&h| h + header_h).sum::<usize>()
        + (rows - 1) * gutter;

    let mut sheet = raster::create_image(total_w, total_h, [238, 240, 244, 255]);
    let header_bg = [24.0, 26.0, 32.0, 255.0];
    let border_col = [188.0, 192.0, 202.0, 255.0];
    let title_fg = [244.0, 246.0, 250.0, 255.0];

    let mut y = pad;
    for r in 0..rows {
        let rh = row_heights[r];
        for c in 0..cols {
            let idx = r * cols + c;
            if idx >= tiles.len() {
                break;
            }
            let (label, ref tile) = tiles[idx];
            let x = pad + c * (cell_w + gutter);
            // Tile backdrop + header strip.
            raster::fill_rect(
                &mut sheet,
                x as f64,
                y as f64,
                cell_w as f64,
                (header_h + rh) as f64,
                [255.0, 255.0, 255.0, 255.0],
            );
            raster::fill_rect(
                &mut sheet,
                x as f64,
                y as f64,
                cell_w as f64,
                header_h as f64,
                header_bg,
            );
            raster::draw_text(
                &mut sheet,
                label,
                x as f64 + 10.0,
                y as f64 + 10.0,
                title_fg,
                2.0,
            );
            // Center tile horizontally if narrower than cell_w.
            let tx = x + (cell_w - tile.width) / 2;
            raster::blit(&mut sheet, tile, tx as f64, (y + header_h) as f64);
            raster::stroke_rect(
                &mut sheet,
                x as f64 - 1.0,
                y as f64 - 1.0,
                cell_w as f64 + 2.0,
                (header_h + rh) as f64 + 2.0,
                border_col,
                1.0,
            );
        }
        y += header_h + rh + gutter;
    }
    sheet
}

/// Colour-blindness empathy view (deuteranopia, Machado et al. 2009 at severity
/// 1.0, applied in linear sRGB light — matching `extension/walks/sight.js`).
pub fn deuteranopia(img: &Image) -> Image {
    let mut out = Image::new(img.width, img.height);
    let srgb_to_lin = |v: u8| -> f64 {
        let c = v as f64 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let lin_to_srgb = |c: f64| -> u8 {
        let c = c.clamp(0.0, 1.0);
        let s = if c <= 0.0031308 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0).round().clamp(0.0, 255.0) as u8
    };
    const M: [[f64; 3]; 3] = [
        [0.367322, 0.860646, -0.227968],
        [0.280085, 0.672501, 0.047413],
        [-0.011820, 0.042940, 0.968881],
    ];
    for (src, dst) in img.data.chunks_exact(4).zip(out.data.chunks_exact_mut(4)) {
        let r = srgb_to_lin(src[0]);
        let g = srgb_to_lin(src[1]);
        let b = srgb_to_lin(src[2]);
        dst[0] = lin_to_srgb(M[0][0] * r + M[0][1] * g + M[0][2] * b);
        dst[1] = lin_to_srgb(M[1][0] * r + M[1][1] * g + M[1][2] * b);
        dst[2] = lin_to_srgb(M[2][0] * r + M[2][1] * g + M[2][2] * b);
        dst[3] = src[3];
    }
    out
}

/// Older-eyes empathy view (presbyopia blur, reduced contrast sensitivity, and
/// yellowed lens attenuation — matching `extension/walks/sight.js`).
pub fn older_eyes(img: &Image) -> Image {
    let w = img.width;
    let h = img.height;
    let channel = |idx: usize| -> Gray {
        let mut data = Vec::with_capacity(w * h);
        for px in img.data.chunks_exact(4) {
            data.push(px[idx] as f32);
        }
        metrics::blur_gray(&Gray { width: w, height: h, data }, 2)
    };
    let rb = channel(0);
    let gb = channel(1);
    let bb = channel(2);
    const GAIN: [f64; 3] = [0.94, 0.92, 0.80];
    const CONTRAST: f64 = 0.74;
    let add = [
        GAIN[0] * (1.0 - CONTRAST) * 0.5,
        GAIN[1] * (1.0 - CONTRAST) * 0.5,
        GAIN[2] * (1.0 - CONTRAST) * 0.5,
    ];
    let mut out = Image::new(w, h);
    for i in 0..(w * h) {
        let o = i * 4;
        let ch = [rb.data[i] as f64 / 255.0, gb.data[i] as f64 / 255.0, bb.data[i] as f64 / 255.0];
        for c in 0..3 {
            let v = GAIN[c] * CONTRAST * ch[c] + add[c];
            out.data[o + c] = (v * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        out.data[o + 3] = img.data[o + 3];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn sample_scene() -> Image {
        let mut img = raster::create_image(120, 80, [250, 250, 250, 255]);
        // Heavy dark-blue block in top-left quadrant.
        raster::fill_rect(&mut img, 8.0, 8.0, 32.0, 24.0, [20.0, 40.0, 210.0, 255.0]);
        // Midtone gray bar on right.
        raster::fill_rect(&mut img, 70.0, 40.0, 36.0, 12.0, [130.0, 130.0, 130.0, 255.0]);
        img
    }

    #[test]
    fn gray_removes_chroma_deterministically() {
        let s = sample_scene();
        let a = gray(&s);
        let b = gray(&s);
        assert_eq!(a.data, b.data);
        for px in a.data.chunks_exact(4) {
            assert_eq!(px[0], px[1]);
            assert_eq!(px[1], px[2]);
            assert_eq!(px[3], 255);
        }
    }

    #[test]
    fn notan_has_at_most_three_values() {
        let s = sample_scene();
        let n = notan(&s);
        let unique: BTreeSet<[u8; 4]> = n.data.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
        assert_eq!(unique.len(), 3, "expected 3 notan values, got {unique:?}");
    }

    #[test]
    fn mirror_is_involution() {
        let s = sample_scene();
        let m = mirror(&s);
        assert_ne!(m.data, s.data);
        assert_eq!(mirror(&m).data, s.data);
    }

    #[test]
    fn squint_blurs_high_frequency_pattern() {
        let mut chk = raster::create_image(80, 60, [255, 255, 255, 255]);
        for y in 0..60 {
            for x in 0..80 {
                if (x + y) % 2 == 0 {
                    let o = (y * 80 + x) * 4;
                    chk.data[o] = 0;
                    chk.data[o + 1] = 0;
                    chk.data[o + 2] = 0;
                }
            }
        }
        let sq = squint(&chk);
        // Center pixel of a 50/50 checkerboard blurs near mid-gray (~128).
        let o = (30 * 80 + 40) * 4;
        assert!((sq.data[o] as i32 - 128).abs() <= 8, "center={}", sq.data[o]);
    }

    #[test]
    fn weight_is_deterministic_and_preserves_size() {
        let s = sample_scene();
        let w1 = weight(&s);
        let w2 = weight(&s);
        assert_eq!((w1.width, w1.height), (s.width, s.height));
        assert_eq!(w1.data, w2.data);
    }

    /// Every pixel is its score's color over the 18% page ghost, but for the lines, crosshair and label drawn on top.
    #[test]
    fn weight_scores_are_the_numbers_weight_colors() {
        let mut img = raster::create_image(640, 400, [250, 250, 250, 255]);
        raster::fill_rect(&mut img, 40.0, 40.0, 160.0, 48.0, [20.0, 40.0, 210.0, 255.0]);
        raster::fill_rect(&mut img, 360.0, 220.0, 200.0, 90.0, [130.0, 160.0, 130.0, 255.0]);
        let (picture, scores, g) = (weight(&img), weight_scores(&img, 1), metrics::to_gray(&img));
        let off = (0..640 * 400)
            .filter(|&i| {
                let color = heat_color(scores.data[i] as f64 / 255.0);
                (0..3).any(|c| (color[c] * 0.82 + g.data[i] as f64 * 0.18 - picture.data[i * 4 + c] as f64).abs() > 3.0)
            })
            .count();
        assert!(off < 640 * 400 / 25, "{off} pixels differ");
        assert!(scores.data.contains(&255) && scores.data.iter().any(|&s| s < 20));
    }

    #[test]
    fn deuteranopia_collapses_red_green_separation() {
        let mut img = raster::create_image(4, 2, [0, 0, 0, 255]);
        raster::fill_rect(&mut img, 0.0, 0.0, 2.0, 2.0, [220.0, 40.0, 40.0, 255.0]);
        raster::fill_rect(&mut img, 2.0, 0.0, 2.0, 2.0, [40.0, 180.0, 60.0, 255.0]);
        let d = deuteranopia(&img);
        assert_eq!((d.width, d.height), (4, 2));
        // Red vs green channel spread is dramatically smaller after deuteranopia.
        let red_diff_before = (img.data[0] as i32 - img.data[8] as i32).abs();
        let red_diff_after = (d.data[0] as i32 - d.data[8] as i32).abs();
        assert!(red_diff_after < red_diff_before / 2, "before={red_diff_before} after={red_diff_after}");
    }

    #[test]
    fn older_eyes_compresses_contrast_and_warms_white() {
        let mut img = raster::create_image(16, 16, [255, 255, 255, 255]);
        raster::fill_rect(&mut img, 0.0, 0.0, 8.0, 16.0, [0.0, 0.0, 0.0, 255.0]);
        let oe = older_eyes(&img);
        assert_eq!((oe.width, oe.height), (16, 16));
        let white_px = (8 * 16 + 14) * 4;
        let black_px = (8 * 16 + 1) * 4;
        // Yellowed lens reduces blue relative to red on white.
        assert!(oe.data[white_px] > oe.data[white_px + 2]);
        // Contrast compression lifts pure black above 20.
        assert!(oe.data[black_px] > 20);
    }

    #[test]
    fn contact_sheet_lays_out_grid_deterministically() {
        let s = sample_scene();
        let g = gray(&s);
        let n = notan(&s);
        let m = mirror(&s);
        let sheet1 = contact_sheet(&[("ORIGINAL", &s), ("GRAY", &g), ("NOTAN", &n), ("MIRROR", &m)]);
        let sheet2 = contact_sheet(&[("ORIGINAL", &s), ("GRAY", &g), ("NOTAN", &n), ("MIRROR", &m)]);
        assert_eq!(sheet1.data, sheet2.data);
        // 2x2 grid of 120x80 tiles -> wider than 240, taller than 160.
        assert!(sheet1.width > 240 && sheet1.height > 160);
    }
}
