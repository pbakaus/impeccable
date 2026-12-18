//! How strongly each part of a picture stands out, for [`crate::views::weight`] and
//! [`crate::views::weight_scores`].
//!
//! A surface is a stretch of even color big enough to hold things: a page, a band, a card. A surface scores nothing,
//! however far its color is from the rest of the picture. Everything else scores by how far its color is from the
//! surface it sits on, so white type on a dark band is measured against the band and the band against nothing.
//! A hairline does not cut a surface in two: a list split by rules and a sheet split into cells are still one.
//!
//! The scale is the same for every picture: the same thing scores the same wherever it is and whatever is next to it.
//!
//! Floats only meet `+ - * /` and `sqrt` here, so every machine gets the same bits (the weight goldens pin them).

use crate::metrics::{self, Gray};
use crate::raster::Image;
use once_cell::sync::Lazy;

/// The two color axes count this much against lightness: a vivid thing stands out more than a gray one as light.
const CHROMA: f32 = 2.5;
/// Colors are averaged over this radius before stretches are joined, so grain does not break a surface up.
const CALM: i64 = 2;
/// Neighbors whose averaged colors are closer than this belong to the same stretch.
const EVEN: f32 = 0.004;
/// A stretch starts to be a surface when a square of this half-side fits in it, and is one at the second value...
const ROOM: (f32, f32) = (4.0, 12.0);
/// ...if it also covers this many working pixels: a button is a thing, a card is a surface.
const AREA: (f32, f32) = (3000.0, 12000.0);
/// Averaged colors this close join up to this many working pixels apart, as neighbors do: a line up to four pixels
/// wide does not cut a surface in two.
const LOOK: usize = 7;
/// A break band no more than twice this thick is a hairline's, and takes no room from a surface.
const THIN: u32 = 2;
/// A surface's color may fade over this many working pixels and still be the surface: a soft shadow at its edge.
const FADE: u32 = 12;
/// Surfaces met on different sides of a pixel are the same one when their colors are closer than this.
const SAME: f32 = 0.05;
/// A difference from the surface that still scores nothing.
const SLACK: f32 = 0.02;
/// Softening radius in working pixels, applied twice.
const SOFTEN: i64 = 5;
/// The scale: a softened difference of `STEADY` is 0.6 of the way up and `FULL` is the top. Type and controls spread
/// over the lower part; the upper part rises slowly so a large picture keeps its shading instead of filling up.
const STEADY: f32 = 0.24;
const FULL: f32 = 0.7;
/// A picture whose softened differences are all within this of each other has nothing on it.
const FLAT: f32 = 0.03;

const NONE: u32 = u32::MAX;

/// See [`field`].
pub(crate) struct Field {
    /// The working picture's width: half the picture's, rounded up.
    width: usize,
    /// One value per working pixel, from 0 (blends in) to 1 (stands out).
    data: Vec<f32>,
    /// Center of mass in the picture's pixels, from the values before softening.
    pub center: (f64, f64),
}

impl Field {
    /// The value under pixel (`x`, `y`) of the picture.
    pub fn at(&self, x: usize, y: usize) -> f32 {
        self.data[y / 2 * self.width + x / 2]
    }
}

/// The fifth root of 0..=1.
fn fifth_root(a: f64) -> f64 {
    if a <= 0.0 {
        return 0.0;
    }
    let mut y = 1.0f64;
    for _ in 0..80 {
        y = (4.0 * y + a / (y * y * y * y)) / 5.0;
    }
    y
}

/// The cube root of 0..=1.
fn cube_root(x: f32) -> f32 {
    if x <= 1e-9 {
        return 0.0;
    }
    let mut y = f32::from_bits(x.to_bits() / 3 + 709_921_077);
    for _ in 0..3 {
        y = (2.0 * y + x / (y * y)) * (1.0 / 3.0);
    }
    y
}

/// A stored color value (0..=255, in quarter steps) as light: the sRGB curve.
static LIGHT: Lazy<Vec<f32>> = Lazy::new(|| {
    (0..=1020)
        .map(|i| {
            let c = i as f64 / 1020.0;
            if c <= 0.04045 {
                (c / 12.92) as f32
            } else {
                let x = (c + 0.055) / 1.055;
                (x * x * fifth_root(x * x)) as f32 // x^2.4
            }
        })
        .collect()
});

/// The picture at half size as lightness and two color axes (Oklab, the color axes times [`CHROMA`]).
///
/// Each working pixel is the average of its pixels as stored, over white, so a thin dark stroke on light counts the
/// same as a thin light stroke on dark. Lightness is Ottosson's toe-corrected one: plain Oklab lightness spreads
/// dark tones far apart, which made every dark page hot.
fn colors(img: &Image) -> [Gray; 3] {
    let (w, h) = (img.width, img.height);
    let (w2, h2) = (w.div_ceil(2), h.div_ceil(2));
    let mut lab: [Gray; 3] = std::array::from_fn(|_| Gray { width: w2, height: h2, data: vec![0f32; w2 * h2] });
    let (k1, k2) = (0.206f32, 0.03f32);
    let k3 = (1.0 + k1) / (1.0 + k2);
    // Neighbors are mostly the same color: keep the last answer.
    let mut last = ([u32::MAX; 3], [0f32; 3]);
    for y2 in 0..h2 {
        for x2 in 0..w2 {
            let mut sum = [0u32; 3];
            let mut n = 0u32;
            for y in (y2 * 2)..(y2 * 2 + 2).min(h) {
                for x in (x2 * 2)..(x2 * 2 + 2).min(w) {
                    let p = (y * w + x) * 4;
                    let a = img.data[p + 3] as u32;
                    for c in 0..3 {
                        sum[c] += (img.data[p + c] as u32 * a + 255 * (255 - a) + 127) / 255;
                    }
                    n += 1;
                }
            }
            let key = [sum[0] * 4 / n, sum[1] * 4 / n, sum[2] * 4 / n];
            if key != last.0 {
                let rgb = [LIGHT[key[0] as usize], LIGHT[key[1] as usize], LIGHT[key[2] as usize]];
                let l = cube_root(0.412_221_47 * rgb[0] + 0.536_332_54 * rgb[1] + 0.051_445_993 * rgb[2]);
                let m = cube_root(0.211_903_5 * rgb[0] + 0.680_699_55 * rgb[1] + 0.107_396_96 * rgb[2]);
                let s = cube_root(0.088_302_46 * rgb[0] + 0.281_718_84 * rgb[1] + 0.629_978_7 * rgb[2]);
                let plain = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
                let toe = k3 * plain - k1;
                last = (
                    key,
                    [
                        0.5 * (toe + (toe * toe + 4.0 * k2 * k3 * plain).sqrt()),
                        (1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s) * CHROMA,
                        (0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s) * CHROMA,
                    ],
                );
            }
            for c in 0..3 {
                lab[c].data[y2 * w2 + x2] = last.1[c];
            }
        }
    }
    lab
}

fn at(planes: &[Gray; 3], i: usize) -> [f32; 3] {
    [planes[0].data[i], planes[1].data[i], planes[2].data[i]]
}

/// How far apart two colors are.
fn gap(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    let (dl, da, db) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    (dl * dl + da * da + db * db).sqrt()
}

fn find(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        let up = parent[parent[i as usize] as usize];
        parent[i as usize] = up;
        i = up;
    }
    i
}

/// 0 at `lo` and under, 1 at `hi` and over.
fn ramp(v: f32, (lo, hi): (f32, f32)) -> f32 {
    if v >= hi {
        1.0
    } else if v <= lo {
        0.0
    } else {
        (v - lo) / (hi - lo)
    }
}

/// Chessboard distance to the nearest pixel that is 0 in `d`, in place. The picture's edge is not one.
fn spread(w: usize, h: usize, d: &mut [u32]) {
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let mut v = d[i];
            if x > 0 {
                v = v.min(d[i - 1] + 1);
            }
            if y > 0 {
                v = v.min(d[i - w] + 1);
                if x > 0 {
                    v = v.min(d[i - w - 1] + 1);
                }
                if x + 1 < w {
                    v = v.min(d[i - w + 1] + 1);
                }
            }
            d[i] = v;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            let mut v = d[i];
            if x + 1 < w {
                v = v.min(d[i + 1] + 1);
            }
            if y + 1 < h {
                v = v.min(d[i + w] + 1);
                if x + 1 < w {
                    v = v.min(d[i + w + 1] + 1);
                }
                if x > 0 {
                    v = v.min(d[i + w - 1] + 1);
                }
            }
            d[i] = v;
        }
    }
}

/// The stretch every working pixel is in, and how much of a surface that stretch is: 1 for a surface, 0 for something
/// that sits on one, between for a stretch that is only partly roomy or big enough.
fn surfaces(lab: &[Gray; 3]) -> (Vec<u32>, Vec<f32>) {
    let (w, h) = (lab[0].width, lab[0].height);
    let n = w * h;
    let far = (w + h) as u32;
    // Stretches of even color: neighbors that are close join up, and where two are not there is a break.
    let mut label: Vec<u32> = (0..n as u32).collect();
    let mut cut = vec![false; n];
    {
        let even: [Gray; 3] = std::array::from_fn(|c| metrics::blur_gray(&lab[c], CALM));
        let close = |i: usize, j: usize| {
            let d: [f32; 3] = std::array::from_fn(|c| even[c].data[i] - even[c].data[j]);
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < EVEN * EVEN
        };
        let mut join = |i: usize, j: usize| {
            let (a, b) = (find(&mut label, i as u32), find(&mut label, j as u32));
            if a != b {
                label[a.max(b) as usize] = a.min(b);
            }
        };
        for i in 0..n {
            for j in [if (i + 1) % w != 0 { i + 1 } else { i }, if i + w < n { i + w } else { i }] {
                if j == i {
                    continue;
                }
                if close(i, j) {
                    join(i, j);
                } else {
                    cut[i] = true;
                    cut[j] = true;
                }
            }
        }
        // A hairline does not cut a surface: the same color a little further left or up is the same stretch, so a
        // list split by rules or a sheet split into cells is still one page.
        for i in 0..n {
            for (step, reach) in [(1, i % w), (w, i / w)] {
                for k in 2..=LOOK.min(reach) {
                    if close(i, i - k * step) {
                        join(i, i - k * step);
                        break;
                    }
                }
            }
        }
    }
    for i in 0..n {
        label[i] = find(&mut label, i as u32);
    }
    // Room: how far each pixel is from the nearest break (the half-side of the square that fits around it). A break
    // band counts only where it is thicker than a hairline's: take away what is within `THIN` of its own edge, and
    // what is left, grown back by as much, is the break. The picture's edge is not a break: a band the screen cuts off
    // is still a band.
    let mut room: Vec<u32> = cut.iter().map(|&c| if c { far } else { 0 }).collect();
    spread(w, h, &mut room);
    for (i, d) in room.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        let inside = (*d).min(x as u32 + 1).min(y as u32 + 1).min((w - x) as u32).min((h - y) as u32);
        *d = if cut[i] && inside > THIN { 0 } else { far };
    }
    spread(w, h, &mut room);
    for d in room.iter_mut() {
        *d = if *d <= THIN { 0 } else { far };
    }
    spread(w, h, &mut room);
    drop(cut);
    // Each stretch, under the index of its first pixel: how many pixels, the most room in it, and which of the
    // picture's edges it touches (left 1, right 2, top 4, bottom 8).
    let mut size = vec![0u32; n];
    let mut most = vec![0u32; n];
    let mut edges = vec![0u8; n];
    for i in 0..n {
        let l = label[i] as usize;
        size[l] += 1;
        most[l] = most[l].max(room[i]);
        let (x, y) = (i % w, i / w);
        edges[l] |= (x == 0) as u8 | ((x + 1 == w) as u8) << 1 | ((y == 0) as u8) << 2 | ((y + 1 == h) as u8) << 3;
    }
    drop(room);
    // The biggest stretch is always a surface, so there is always something to measure against.
    let mut biggest = 0;
    for l in 0..n {
        if size[l] > size[biggest] {
            biggest = l;
        }
    }
    let mut share = vec![0f32; n];
    for l in 0..n {
        if size[l] == 0 {
            continue;
        }
        // A stretch that runs from one side of the picture to the other is a band however small the screen makes it.
        let across = edges[l] & 3 == 3 || edges[l] & 12 == 12;
        let big = if across { 1.0 } else { ramp(size[l] as f32, AREA) };
        share[l] = if l == biggest { 1.0 } else { ramp(most[l] as f32, ROOM).min(big) };
    }
    let own = label.iter().map(|&l| share[l as usize]).collect();
    (label, own)
}

/// For every pixel, the nearest pixel that `seed` marks, counting steps in any of the eight directions.
fn nearest(w: usize, h: usize, seed: impl Fn(usize) -> bool) -> Vec<u32> {
    let n = w * h;
    let mut from = vec![NONE; n];
    let mut away = vec![(w + h) as u32; n];
    for i in 0..n {
        if seed(i) {
            from[i] = i as u32;
            away[i] = 0;
        }
    }
    let mut take = |i: usize, j: usize| {
        if away[j] + 1 < away[i] {
            away[i] = away[j] + 1;
            from[i] = from[j];
        }
    };
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if x > 0 {
                take(i, i - 1);
            }
            if y > 0 {
                take(i, i - w);
                if x > 0 {
                    take(i, i - w - 1);
                }
                if x + 1 < w {
                    take(i, i - w + 1);
                }
            }
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            if x + 1 < w {
                take(i, i + 1);
            }
            if y + 1 < h {
                take(i, i + w);
                if x + 1 < w {
                    take(i, i + w + 1);
                }
                if x > 0 {
                    take(i, i + w - 1);
                }
            }
        }
    }
    from
}

/// One pass of [`ground`]. The surface around a pixel is the first settled pixel going left, right, up and down. Three
/// sides that agree settle which; short of that it is the one closest to the pixel's own color, so a thing between
/// two surfaces is not lit by the one it does not sit on.
///
/// The `first` pass is for stretches that are partly a surface, against the colors of the other stretches around
/// them; the answer is mixed with the pixel's own color by how much of a surface it is. The second is for every pixel
/// not settled by then, against whatever the surface around it is measured against.
fn sit(lab: &[Gray; 3], label: &[u32], own: &[f32], settled: &[bool], against: &mut [Vec<f32>; 3], first: bool) {
    let (w, h) = (lab[0].width, lab[0].height);
    let n = w * h;
    let who = |i: usize| if first { own[i] > 0.0 && own[i] < 1.0 } else { !settled[i] };
    if !(0..n).any(who) {
        return;
    }
    // Along a line of pixels: the last settled pixel met and, in the first pass, the last one before it of another
    // stretch.
    let step = |i: usize, last: (u32, u32)| {
        if !settled[i] {
            last
        } else if first && last.0 != NONE && label[last.0 as usize] != label[i] {
            (i as u32, last.0)
        } else {
            (i as u32, last.1)
        }
    };
    let other = |i: usize, seen: (u32, u32)| {
        if first && seen.0 != NONE && label[seen.0 as usize] == label[i] {
            seen.1
        } else {
            seen.0
        }
    };
    let mut up = vec![(NONE, NONE); n];
    for i in 0..n {
        up[i] = step(i, if i >= w { up[i - w] } else { (NONE, NONE) });
    }
    let mut down = vec![(NONE, NONE); n];
    for i in (0..n).rev() {
        down[i] = step(i, if i + w < n { down[i + w] } else { (NONE, NONE) });
    }
    let mut right = vec![(NONE, NONE); w];
    // Only for a pixel with nothing settled on its row or column.
    let mut anywhere: Option<Vec<u32>> = None;
    for y in 0..h {
        let mut last = (NONE, NONE);
        for x in (0..w).rev() {
            last = step(y * w + x, last);
            right[x] = last;
        }
        let mut left = (NONE, NONE);
        for x in 0..w {
            let i = y * w + x;
            left = step(i, left);
            if !who(i) {
                continue;
            }
            let me = at(lab, i);
            let color = |j: u32, against: &[Vec<f32>; 3]| {
                let j = j as usize;
                if first {
                    at(lab, j)
                } else {
                    [against[0][j], against[1][j], against[2][j]]
                }
            };
            let seen = [other(i, left), other(i, right[x]), other(i, up[i]), other(i, down[i])]
                .map(|j| (j != NONE).then(|| color(j, against)));
            let mut pick: Option<([f32; 3], u32, f32)> = None;
            for a in seen.iter().flatten() {
                let agree = seen.iter().flatten().filter(|b| gap(a, b) < SAME).count() as u32;
                let votes = if agree >= 3 { agree } else { 0 };
                let d = gap(a, &me);
                if pick.map_or(true, |(_, v, pd)| votes > v || (votes == v && d < pd)) {
                    pick = Some((*a, votes, d));
                }
            }
            let outer = match pick {
                Some((c, _, _)) => c,
                None => match anywhere.get_or_insert_with(|| nearest(w, h, |k| settled[k] && !who(k)))[i] {
                    NONE => me,
                    j => color(j, against),
                },
            };
            for c in 0..3 {
                against[c][i] = own[i] * me[c] + (1.0 - own[i]) * outer[c];
            }
        }
    }
}

/// Lets every surface take in what it runs into without an edge, up to `FADE` pixels out: its rim and the pixels
/// beside a hairline on it, which the averaging keeps out of its stretch, and a soft shadow at its edge. They are
/// measured against what the surface is.
fn grow(lab: &[Gray; 3], settled: &mut [bool], against: &mut [Vec<f32>; 3]) {
    let (w, n) = (lab[0].width, settled.len());
    // Each pixel reached, with the surface pixel it was reached from and how many steps away that is.
    let mut reached: Vec<(u32, u32, u32)> = (0..n as u32).filter(|&i| settled[i as usize]).map(|i| (i, i, 0)).collect();
    let mut next = 0;
    while next < reached.len() {
        let (i, from, steps) = (reached[next].0 as usize, reached[next].1 as usize, reached[next].2);
        next += 1;
        if steps >= FADE {
            continue;
        }
        let here = at(lab, i);
        let (x, y) = (i % w, i / w);
        let sides = [(i.wrapping_sub(1), x > 0), (i + 1, x + 1 < w), (i.wrapping_sub(w), y > 0), (i + w, i + w < n)];
        for (j, there) in sides {
            if there && !settled[j] && gap(&here, &at(lab, j)) < SLACK {
                settled[j] = true;
                for c in 0..3 {
                    against[c][j] = against[c][from];
                }
                reached.push((j as u32, from as u32, steps + 1));
            }
        }
    }
}

/// The color every working pixel is measured against. A surface is measured against itself. A stretch that is partly
/// a surface is measured partly against itself, partly against the stretches around it. Everything else is measured
/// against whatever the surface it sits on is measured against.
fn ground(lab: &[Gray; 3], label: &[u32], own: &[f32]) -> [Vec<f32>; 3] {
    let mut against: [Vec<f32>; 3] = std::array::from_fn(|c| lab[c].data.clone());
    let mut settled: Vec<bool> = own.iter().map(|&o| o > 0.0).collect();
    sit(lab, label, own, &settled, &mut against, true);
    grow(lab, &mut settled, &mut against);
    sit(lab, label, own, &settled, &mut against, false);
    against
}

/// How strongly each part of `img` stands out. `img` must not be empty.
pub(crate) fn field(img: &Image) -> Field {
    let lab = colors(img);
    let (w, h) = (lab[0].width, lab[0].height);
    let (label, own) = surfaces(&lab);
    let against = ground(&lab, &label, &own);
    let mut raw = vec![0f32; w * h];
    let (mut sum, mut sum_x, mut sum_y) = (0f64, 0f64, 0f64);
    for (i, v) in raw.iter_mut().enumerate() {
        *v = (gap(&at(&lab, i), &[against[0][i], against[1][i], against[2][i]]) - SLACK).max(0.0);
        let (x, y) = (i % w * 2, i / w * 2);
        sum += *v as f64;
        sum_x += (x + (x + 2).min(img.width)) as f64 / 2.0 * *v as f64;
        sum_y += (y + (y + 2).min(img.height)) as f64 / 2.0 * *v as f64;
    }
    let center = if sum > 1e-6 { (sum_x / sum, sum_y / sum) } else { (img.width as f64 / 2.0, img.height as f64 / 2.0) };
    let soft = metrics::blur_gray(&metrics::blur_gray(&Gray { width: w, height: h, data: raw }, SOFTEN), SOFTEN);
    let (lo, hi) = soft.data.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
    let mut data = soft.data;
    for v in data.iter_mut() {
        *v = if hi - lo < FLAT {
            0.0
        } else if *v <= STEADY {
            0.6 * *v / STEADY
        } else {
            (0.6 + 0.4 * (*v - STEADY) / (FULL - STEADY)).min(1.0)
        };
    }
    Field { width: w, data, center }
}
