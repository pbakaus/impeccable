//! Rendering of `--view` abstractions for `impeccable shot`:
//! - pixel views (`squint`, `gray`, `notan`, `weight`, `mirror`) delegate to
//!   [`impeccable_comp::views`] over [`impeccable_comp::metrics`];
//! - layout views (`boxes`, `guides`, `gaps`) read the page's layout geometry
//!   from a [`Dom`] captured through the shared acquisition adapter
//!   (`impeccable_browser::instruments::capture_instrument_dom`) without
//!   mutating source files or the live page.

use std::collections::{BTreeMap, BTreeSet};

use impeccable_comp::raster::{self, Image};
use impeccable_comp::views;
use impeccable_core::browser::dom::{tag_lower, Dom, ElId, Rect};
use impeccable_core::instrument::layout::{
    border_radius_px, guide_lines, has_ancestor_in, has_ancestor_tag, has_visible_border, has_visible_fill, has_visible_shadow,
    is_control, is_element_drawn, is_media_tag, rect_in_frame, skip_subtree_tag, walk_elements,
};
use impeccable_core::instrument::{align, rhythm, Options};
use impeccable_core::instruments::{DocRect, InstrumentFinding, Mark, MarkRole, Target};

/// Every supported view name, in canonical sheet order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewKind {
    Boxes,
    Guides,
    /// Hairlines-only guides ablation (no `measure align` highlights);
    /// intentionally excluded from `ALL_VIEWS` and `DEFAULT_SHEET_VIEWS`.
    GuidesHairlines,
    Gaps,
    Squint,
    Gray,
    Notan,
    Weight,
    Mirror,
}

/// Default views included in `--sheet` when `--view` is not specified.
pub const DEFAULT_SHEET_VIEWS: &[ViewKind] = &[
    ViewKind::Boxes,
    ViewKind::Guides,
    ViewKind::Gaps,
];

pub const ALL_VIEWS: &[ViewKind] = &[
    ViewKind::Boxes,
    ViewKind::Guides,
    ViewKind::Gaps,
    ViewKind::Squint,
    ViewKind::Gray,
    ViewKind::Notan,
    ViewKind::Weight,
    ViewKind::Mirror,
];

impl ViewKind {
    pub fn name(self) -> &'static str {
        match self {
            ViewKind::Boxes => "boxes",
            ViewKind::Guides => "guides",
            ViewKind::GuidesHairlines => "guides-hairlines",
            ViewKind::Gaps => "gaps",
            ViewKind::Squint => "squint",
            ViewKind::Gray => "gray",
            ViewKind::Notan => "notan",
            ViewKind::Weight => "weight",
            ViewKind::Mirror => "mirror",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ViewKind::Boxes => "BOXES",
            ViewKind::Guides | ViewKind::GuidesHairlines => "GUIDES",
            ViewKind::Gaps => "GAPS",
            ViewKind::Squint => "SQUINT",
            ViewKind::Gray => "GRAY",
            ViewKind::Notan => "NOTAN",
            ViewKind::Weight => "WEIGHT",
            ViewKind::Mirror => "MIRROR",
        }
    }

    pub fn needs_layout(self) -> bool {
        matches!(
            self,
            ViewKind::Boxes | ViewKind::Guides | ViewKind::GuidesHairlines | ViewKind::Gaps
        )
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "boxes" => Some(ViewKind::Boxes),
            "guides" => Some(ViewKind::Guides),
            "guides-hairlines" => Some(ViewKind::GuidesHairlines),
            "gaps" => Some(ViewKind::Gaps),
            "squint" => Some(ViewKind::Squint),
            "gray" | "grey" => Some(ViewKind::Gray),
            "notan" => Some(ViewKind::Notan),
            "weight" => Some(ViewKind::Weight),
            "mirror" => Some(ViewKind::Mirror),
            _ => None,
        }
    }
}

pub fn valid_view_names() -> String {
    ALL_VIEWS.iter().map(|v| v.name()).collect::<Vec<_>>().join(", ")
}

/// Parse a comma-separated `--view` list (supports `all` as shorthand).
pub fn parse_views(spec: &str) -> Result<Vec<ViewKind>, String> {
    let mut out = Vec::new();
    for raw in spec.split(',') {
        let tok = raw.trim();
        if tok.is_empty() {
            continue;
        }
        if tok.eq_ignore_ascii_case("all") {
            for &v in ALL_VIEWS {
                if !out.contains(&v) {
                    out.push(v);
                }
            }
            continue;
        }
        let kind = ViewKind::from_name(tok).ok_or_else(|| {
            format!("Unknown view \"{tok}\". Valid views: {}", valid_view_names())
        })?;
        if !out.contains(&kind) {
            out.push(kind);
        }
    }
    if out.is_empty() {
        return Err(format!("--view expects a view name ({})", valid_view_names()));
    }
    Ok(out)
}

/// Render a single view from the base screenshot and (for layout views) the
/// captured [`Dom`].
pub fn render_view(
    kind: ViewKind,
    base: &Image,
    dom: Option<&dyn Dom>,
    scale: f64,
) -> Result<Image, String> {
    match kind {
        ViewKind::Gray => Ok(views::gray(base)),
        ViewKind::Squint => Ok(views::squint(base)),
        ViewKind::Notan => Ok(views::notan(base)),
        ViewKind::Weight => Ok(views::weight(base)),
        ViewKind::Mirror => Ok(views::mirror(base)),
        ViewKind::Boxes => {
            let d = dom.ok_or("boxes view requires layout snapshot")?;
            Ok(render_boxes(d, base.width, base.height, scale))
        }
        ViewKind::Guides => {
            let d = dom.ok_or("guides view requires layout snapshot")?;
            Ok(render_guides(base, d, scale))
        }
        ViewKind::GuidesHairlines => {
            let d = dom.ok_or("guides view requires layout snapshot")?;
            Ok(render_guides_hairlines(base, d, scale))
        }
        ViewKind::Gaps => {
            let d = dom.ok_or("gaps view requires layout snapshot")?;
            Ok(render_gaps(base, d, scale))
        }
    }
}

// ── 1. `boxes` (black-box wireframe on pure white) ─────────────────────────

pub fn render_boxes(dom: &dyn Dom, width: usize, height: usize, scale: f64) -> Image {
    let mut img = raster::create_image(width, height, [255, 255, 255, 255]);
    let css_w = width as f64 / scale.max(1e-6);
    let css_h = height as f64 / scale.max(1e-6);
    let elements = walk_elements(dom);

    let mut surface_containers: BTreeSet<ElId> = BTreeSet::new();
    let mut filled_controls: BTreeSet<ElId> = BTreeSet::new();
    let mut controls: Vec<(ElId, Rect, bool, f64)> = Vec::new();
    let mut media: Vec<(Rect, f64)> = Vec::new();
    let mut containers: Vec<(ElId, Rect, usize, f64, bool)> = Vec::new();
    let mut rules: Vec<Rect> = Vec::new();

    for &el in &elements {
        if !is_element_drawn(dom, el) {
            continue;
        }
        let tag = tag_lower(dom, el);
        let r = dom.rect(el);
        if !rect_in_frame(r, css_w, css_h) {
            continue;
        }
        if tag == "hr" {
            rules.push(r);
            continue;
        }
        if is_media_tag(&tag) || (tag == "figure" && has_visible_fill(dom, el)) || dom.attr(el, "role").as_deref() == Some("img") {
            let draw_r = dom.drawn_bounds(el).map(|d| d.rect).unwrap_or(r);
            if rect_in_frame(draw_r, css_w, css_h) {
                media.push((draw_r, border_radius_px(dom, el, draw_r)));
            }
            continue;
        }
        if is_control(dom, el, &tag, r) {
            let filled = has_visible_fill(dom, el) && !matches!(tag.as_str(), "input" | "select" | "textarea");
            if filled {
                filled_controls.insert(el);
            }
            controls.push((el, r, filled, border_radius_px(dom, el, r)));
            continue;
        }
        // Surface container: bordered, filled, or shadowed box.
        let fill = has_visible_fill(dom, el);
        let border = has_visible_border(dom, el);
        let shadow = has_visible_shadow(dom, el);
        if fill || border || shadow {
            // Skip full-canvas page wrappers that would tint the entire background.
            let full_canvas = r.width >= css_w * 0.96 && r.height >= css_h * 0.90;
            if full_canvas {
                continue;
            }
            let is_band = r.width >= css_w * 0.92 && !border && !shadow;
            let mut depth = 0usize;
            let mut cur = dom.parent(el);
            while let Some(p) = cur {
                if surface_containers.contains(&p) {
                    depth += 1;
                }
                cur = dom.parent(p);
            }
            surface_containers.insert(el);
            containers.push((el, r, depth, border_radius_px(dom, el, r), is_band));
        }
    }

    // Layer 1: Bordered / filled containers (soft light greys, darkening slightly with nesting).
    for &(_, r, depth, rad, is_band) in &containers {
        let (fill_col, stroke_col) = if is_band {
            ([245.0, 245.0, 248.0, 255.0], [212.0, 212.0, 220.0, 255.0])
        } else {
            match depth {
                0 => ([236.0, 236.0, 241.0, 255.0], [176.0, 176.0, 188.0, 255.0]),
                1 => ([218.0, 218.0, 226.0, 255.0], [150.0, 150.0, 164.0, 255.0]),
                _ => ([198.0, 198.0, 210.0, 255.0], [124.0, 124.0, 140.0, 255.0]),
            }
        };
        views::fill_rounded_rect(&mut img, r.x * scale, r.y * scale, r.width * scale, r.height * scale, rad * scale, fill_col);
        views::stroke_rounded_rect(&mut img, r.x * scale, r.y * scale, r.width * scale, r.height * scale, rad * scale, stroke_col, 1.0 * scale.max(1.0));
    }

    // Layer 2: Horizontal rules.
    for r in &rules {
        raster::fill_rect(&mut img, r.x * scale, r.y * scale, r.width * scale, (r.height * scale).max(1.0), [160.0, 160.0, 172.0, 255.0]);
    }

    // Layer 3: Interactive controls.
    for &(_, r, filled, rad) in &controls {
        if filled {
            views::fill_rounded_rect(&mut img, r.x * scale, r.y * scale, r.width * scale, r.height * scale, rad * scale, [42.0, 42.0, 50.0, 255.0]);
        } else {
            views::fill_rounded_rect(&mut img, r.x * scale, r.y * scale, r.width * scale, r.height * scale, rad * scale, [252.0, 252.0, 254.0, 255.0]);
            views::stroke_rounded_rect(&mut img, r.x * scale, r.y * scale, r.width * scale, r.height * scale, rad * scale, [64.0, 64.0, 74.0, 255.0], 1.5 * scale.max(1.0));
        }
    }

    // Layer 4: Media / images / SVGs / icons.
    for &(r, rad) in &media {
        views::fill_rounded_rect(&mut img, r.x * scale, r.y * scale, r.width * scale, r.height * scale, rad * scale, [126.0, 126.0, 138.0, 255.0]);
        views::stroke_rounded_rect(&mut img, r.x * scale, r.y * scale, r.width * scale, r.height * scale, rad * scale, [94.0, 94.0, 106.0, 255.0], 1.0 * scale.max(1.0));
    }

    // Layer 5: Text lines as flat black bars (skipping lines inside solid filled controls).
    for &el in &elements {
        if !is_element_drawn(dom, el) {
            continue;
        }
        if filled_controls.contains(&el) || has_ancestor_in(dom, el, &filled_controls) {
            continue;
        }
        let Some(ge) = dom.glyph_edges(el) else {
            continue;
        };
        for (idx, line) in ge.lines.iter().enumerate() {
            if !rect_in_frame(*line, css_w, css_h) {
                continue;
            }
            let left = if idx == 0 {
                ge.first.as_ref().map(|f| f.origin).unwrap_or(line.left)
            } else {
                line.left
            };
            let right = line.right.max(left + 1.0);
            let inset = (line.height * 0.14).min(4.0);
            let y = line.top + inset;
            let h = (line.height - inset * 2.0).max(2.0);
            raster::fill_rect(
                &mut img,
                left * scale,
                y * scale,
                (right - left) * scale,
                h * scale,
                [18.0, 18.0, 22.0, 255.0],
            );
        }
    }

    img
}

// ── 2. `guides` (clustered alignment hairlines) ───────────────────────────

fn rects_overlap_padded(a: [f64; 4], b: [f64; 4], margin: f64) -> bool {
    a[0] - margin < b[0] + b[2]
        && a[0] + a[2] + margin > b[0]
        && a[1] - margin < b[1] + b[3]
        && a[1] + a[3] + margin > b[1]
}

/// Place a non-overlapping label pill, trying clean offset positions and
/// dropping the label if every position would collide (with 6px clearance).
fn place_pill_candidates(
    img: &mut Image,
    placed: &mut Vec<[f64; 4]>,
    text: &str,
    positions: &[(f64, f64)],
    fg: [f64; 4],
    bg: [f64; 4],
    scale: f64,
) -> bool {
    let pad = 3.0;
    let margin = 6.0;
    let w = raster::text_width(text, scale) + pad * 2.0;
    let h = 7.0 * scale + pad * 2.0;
    let max_x = (img.width as f64 - w - 2.0).max(2.0);
    let max_y = (img.height as f64 - h - 2.0).max(2.0);
    let min_y = 26.0_f64.min(max_y);
    for &(px, py) in positions {
        let cx = px.clamp(2.0, max_x);
        let cy = py.clamp(min_y, max_y);
        let box4 = [cx, cy, w, h];
        if !placed.iter().any(|&p| rects_overlap_padded(p, box4, margin)) {
            raster::draw_label(img, text, cx, cy, fg, bg, scale, pad);
            placed.push(box4);
            return true;
        }
    }
    false
}

pub fn render_guides(base: &Image, dom: &dyn Dom, scale: f64) -> Image {
    render_guides_inner(base, dom, scale, true)
}

pub fn render_guides_hairlines(base: &Image, dom: &dyn Dom, scale: f64) -> Image {
    render_guides_inner(base, dom, scale, false)
}

fn format_px_compact(px: f64) -> String {
    let a = px.abs();
    if (a - a.round()).abs() < 0.05 {
        format!("{}", a.round() as i32)
    } else {
        format!("{:.1}", a)
    }
}

fn align_pill_info(f: &InstrumentFinding) -> (String, bool) {
    let px = f.fix.as_ref().map(|x| x.px).unwrap_or_else(|| f.measure.value.abs());
    let px_s = format_px_compact(px);
    match f.check.as_str() {
        "align.left" => (format!("L {px_s}PX"), true),
        "align.right" => (format!("R {px_s}PX"), true),
        "align.centre-x" => (format!("CX {px_s}PX"), true),
        "align.grid" => {
            let sr = &f.subject.rect;
            let at = f.subject.at.unwrap_or(sr.x);
            let is_right = (at - (sr.x + sr.w)).abs() < (at - sr.x).abs();
            let prefix = if is_right { "R" } else { "L" };
            (format!("{prefix} {px_s}PX"), true)
        }
        "align.top" => (format!("TOP {px_s}PX"), false),
        "align.bottom" => (format!("BOT {px_s}PX"), false),
        "align.centre-y" => (format!("CY {px_s}PX"), false),
        "align.baseline" => (format!("BASE {px_s}PX"), false),
        _ => (format!("{px_s}PX"), true),
    }
}

fn draw_verified_align_highlights(
    img: &mut Image,
    findings: &[&InstrumentFinding],
    scale: f64,
    placed: &mut Vec<[f64; 4]>,
) {
    const MAX_HIGHLIGHTS: usize = 12;
    let img_w = img.width as f64;
    let img_h = img.height as f64;
    let red_wash = [229.0, 45.0, 45.0, 26.0];
    let red_stroke = [229.0, 45.0, 45.0, 235.0];
    let red_line = [229.0, 45.0, 45.0, 245.0];
    let red_pill = [196.0, 20.0, 24.0, 245.0];
    let anchor_h = [0.0, 110.0, 240.0, 220.0];
    let anchor_v = [12.0, 148.0, 115.0, 220.0];
    let white = [255.0, 255.0, 255.0, 255.0];

    // Order by distinct group first, then larger offset, so every independent
    // verified alignment cluster gets a clear callout even on dense pages.
    let mut ordered: Vec<(usize, bool, f64)> = Vec::with_capacity(findings.len());
    let mut seen_groups: BTreeSet<&str> = BTreeSet::new();
    for (idx, f) in findings.iter().enumerate() {
        let first_in_group = seen_groups.insert(f.group.as_str());
        ordered.push((idx, first_in_group, f.measure.value.abs()));
    }
    ordered.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then(b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal))
            .then(a.0.cmp(&b.0))
    });

    let line_t = (2.0 * scale).max(2.0);
    let tick_t = (3.0 * scale).max(3.0);
    let lscale = (2.0 * scale).max(2.0);

    for (idx, _, _) in ordered.into_iter().take(MAX_HIGHLIGHTS) {
        let f = findings[idx];
        let sr = &f.subject.rect;
        let sx = sr.x * scale;
        let sy = sr.y * scale;
        let sw = (sr.w * scale).max(2.0);
        let sh = (sr.h * scale).max(2.0);

        raster::fill_rect(img, sx, sy, sw, sh, red_wash);
        raster::stroke_rect(img, sx, sy, sw, sh, red_stroke, line_t);

        let (label, is_horiz) = align_pill_info(f);
        let lw = raster::text_width(&label, lscale) + 6.0;
        let lh = 7.0 * lscale + 6.0;

        if let (Some(mv), Some(anc)) = (f.subject.at, f.anchor.as_ref()) {
            let av = anc.at.unwrap_or(mv);
            let ar = &anc.rect;
            if is_horiz {
                let y0 = (sr.y.min(ar.y) - 12.0).max(0.0) * scale;
                let y1 = ((sr.y + sr.h).max(ar.y + ar.h) + 12.0).min(img_h / scale) * scale;
                let span_h = (y1 - y0).max(4.0);
                raster::fill_rect(img, av * scale - line_t / 2.0, y0, line_t, span_h, anchor_h);
                raster::fill_rect(img, mv * scale - line_t / 2.0, y0, line_t, span_h, red_line);
                let mid_y = (sy + sh / 2.0).clamp(4.0, (img_h - 4.0).max(4.0));
                let x_lo = mv.min(av) * scale;
                let x_hi = mv.max(av) * scale;
                raster::fill_rect(img, x_lo, mid_y - tick_t / 2.0, (x_hi - x_lo).max(line_t), tick_t, red_line);
            } else {
                let x0 = (sr.x.min(ar.x) - 12.0).max(0.0) * scale;
                let x1 = ((sr.x + sr.w).max(ar.x + ar.w) + 12.0).min(img_w / scale) * scale;
                let span_w = (x1 - x0).max(4.0);
                raster::fill_rect(img, x0, av * scale - line_t / 2.0, span_w, line_t, anchor_v);
                raster::fill_rect(img, x0, mv * scale - line_t / 2.0, span_w, line_t, red_line);
                let mid_x = (sx + sw / 2.0).clamp(4.0, (img_w - 4.0).max(4.0));
                let y_lo = mv.min(av) * scale;
                let y_hi = mv.max(av) * scale;
                raster::fill_rect(img, mid_x - tick_t / 2.0, y_lo, tick_t, (y_hi - y_lo).max(line_t), red_line);
            }
        }

        let is_right_edge = is_horiz
            && (f.check == "align.right"
                || (f.check == "align.grid"
                    && f.subject
                        .at
                        .is_some_and(|at| (at - (sr.x + sr.w)).abs() < (at - sr.x).abs())));
        let candidates = if is_horiz {
            let edge_x = f.subject.at.unwrap_or(sr.x) * scale;
            let mid_y = sy + sh / 2.0 - lh / 2.0;
            if is_right_edge {
                let outer_r = f
                    .anchor
                    .as_ref()
                    .and_then(|a| a.at)
                    .map(|av| av.max(f.subject.at.unwrap_or(sr.x + sr.w)))
                    .unwrap_or(sr.x + sr.w)
                    * scale;
                vec![
                    (outer_r + 8.0, mid_y),
                    (edge_x - lw - 8.0, mid_y),
                    (sx + sw - lw, sy - lh - 6.0),
                    (sx + sw - lw, sy + sh + 6.0),
                ]
            } else {
                vec![
                    (edge_x - lw - 8.0, mid_y),
                    (sx + sw + 8.0, mid_y),
                    (sx, sy - lh - 6.0),
                    (sx, sy + sh + 6.0),
                ]
            }
        } else {
            let cx = sx + sw / 2.0 - lw / 2.0;
            vec![
                (cx, sy - lh - 8.0),
                (cx, sy + sh + 8.0),
                (sx + sw + 8.0, sy),
                (sx - lw - 8.0, sy),
            ]
        };
        place_pill_candidates(img, placed, &label, &candidates, white, red_pill, lscale);
    }
}

fn render_guides_inner(base: &Image, dom: &dyn Dom, scale: f64, with_align_highlights: bool) -> Image {
    let mut img = views::fade_toward_white(base, 0.24);
    let css_w = base.width as f64 / scale.max(1e-6);
    let css_h = base.height as f64 / scale.max(1e-6);
    let img_w = img.width as f64;
    let img_h = img.height as f64;
    for l in guide_lines(dom, css_w, css_h) {
        match (l.vertical, l.kind) {
            (true, "centre") => views::draw_dashed_vline(&mut img, l.pos * scale, 0.0, img_h, [168.0, 85.0, 247.0, 130.0], 1.0, 6.0, 4.0),
            (true, kind) => {
                let c = if kind == "left" { [0.0, 130.0, 255.0, 155.0] } else { [99.0, 102.0, 241.0, 120.0] };
                raster::fill_rect(&mut img, l.pos * scale, 0.0, 1.0, img_h, c)
            }
            (false, kind) => {
                let c = if kind == "baseline" { [16.0, 163.0, 127.0, 145.0] } else { [16.0, 163.0, 127.0, 120.0] };
                raster::fill_rect(&mut img, 0.0, l.pos * scale, img_w, 1.0, c)
            }
        }
    }

    let measurement = if with_align_highlights {
        align::measure(dom, Target::default(), &Options::default()).ok()
    } else {
        None
    };
    let visible_findings: Vec<&InstrumentFinding> = measurement
        .as_ref()
        .map(|m| {
            m.findings
                .iter()
                .filter(|f| {
                    let r = &f.subject.rect;
                    r.w >= 1.0 && r.h >= 1.0 && r.x + r.w > 0.0 && r.y + r.h > 0.0 && r.x < css_w && r.y < css_h
                })
                .collect()
        })
        .unwrap_or_default();

    let legend = if visible_findings.is_empty() {
        "GUIDES L:BLUE R:INDIGO C:VIOLET ROW:TEAL"
    } else {
        "GUIDES L:BLUE R:INDIGO C:VIOLET ROW:TEAL OFF:RED"
    };
    let legend_sz = raster::draw_label(
        &mut img,
        legend,
        6.0,
        4.0,
        [244.0, 246.0, 250.0, 255.0],
        [20.0, 22.0, 28.0, 220.0],
        1.5,
        3.0,
    );
    if !visible_findings.is_empty() {
        let mut placed: Vec<[f64; 4]> = vec![[6.0, 4.0, legend_sz.w, legend_sz.h]];
        draw_verified_align_highlights(&mut img, &visible_findings, scale, &mut placed);
    }

    img
}

// ── 3. `gaps` (coloured sibling gap bars labelled in px) ───────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Axis {
    Vert,
    Horiz,
}

#[derive(Clone)]
struct GapBar {
    parent: ElId,
    axis: Axis,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    px: i32,
}

fn gap_overlap_ratio(a: &GapBar, b: &GapBar) -> f64 {
    let ix0 = a.x.max(b.x);
    let iy0 = a.y.max(b.y);
    let ix1 = (a.x + a.w).min(b.x + b.w);
    let iy1 = (a.y + a.h).min(b.y + b.h);
    let inter = (ix1 - ix0).max(0.0) * (iy1 - iy0).max(0.0);
    let min_area = (a.w * a.h).min(b.w * b.h).max(1.0);
    inter / min_area
}

fn collect_sibling_gaps(dom: &dyn Dom, css_w: f64, css_h: f64) -> Vec<GapBar> {
    let mut parents = Vec::new();
    if let Some(body) = dom.body().or_else(|| dom.document_element()) {
        parents.push(body);
    }
    parents.extend(walk_elements(dom));

    let mut raw: Vec<GapBar> = Vec::new();

    for parent in parents {
        let ptag = tag_lower(dom, parent);
        // Skip data tables and code/prose inline parents so syntax spans and
        // table cell alignment never pollute layout sibling gaps.
        if matches!(ptag.as_str(), "table" | "thead" | "tbody" | "tfoot" | "tr" | "pre" | "code" | "p" | "span")
            || has_ancestor_tag(dom, parent, &["table", "pre", "code"])
        {
            continue;
        }
        let mut kids: Vec<(ElId, Rect)> = Vec::new();
        for kid in dom.children(parent) {
            let tag = tag_lower(dom, kid);
            if skip_subtree_tag(&tag) || !is_element_drawn(dom, kid) {
                continue;
            }
            let display = dom.style(kid, "display");
            if display == "inline" || display == "contents" {
                continue;
            }
            let pos = dom.style(kid, "position");
            if pos == "absolute" || pos == "fixed" {
                continue;
            }
            let r = dom.rect(kid);
            if r.width < 2.0 || r.height < 2.0 || !rect_in_frame(r, css_w, css_h) {
                continue;
            }
            kids.push((kid, r));
        }
        if kids.len() < 2 {
            continue;
        }

        // For each child `a`, find its nearest vertically-following overlapping sibling `b`
        // and nearest horizontally-following overlapping sibling `c`.
        for i in 0..kids.len() {
            let (_, a) = kids[i];
            let mut best_v: Option<(f64, Rect)> = None;
            let mut best_h: Option<(f64, Rect)> = None;

            for j in 0..kids.len() {
                if i == j {
                    continue;
                }
                let (_, b) = kids[j];

                // Vertical gap: b sits below a with meaningful horizontal overlap.
                let vg = b.top - a.bottom;
                if vg >= 1.5 && vg <= 128.0 {
                    let ox0 = a.left.max(b.left);
                    let ox1 = a.right.min(b.right);
                    let ox = ox1 - ox0;
                    if ox >= 4.0 && ox >= a.width.min(b.width) * 0.25 {
                        if best_v.map_or(true, |(d, _)| vg < d) {
                            best_v = Some((vg, b));
                        }
                    }
                }

                // Horizontal gap: b sits right of a with meaningful vertical overlap.
                let hg = b.left - a.right;
                if hg >= 1.5 && hg <= 128.0 {
                    let oy0 = a.top.max(b.top);
                    let oy1 = a.bottom.min(b.bottom);
                    let oy = oy1 - oy0;
                    if oy >= 4.0 && oy >= a.height.min(b.height) * 0.25 {
                        if best_h.map_or(true, |(d, _)| hg < d) {
                            best_h = Some((hg, b));
                        }
                    }
                }
            }

            if let Some((vg, b)) = best_v {
                let x = a.left.max(b.left);
                let w = (a.right.min(b.right) - x).max(2.0);
                raw.push(GapBar {
                    parent,
                    axis: Axis::Vert,
                    x,
                    y: a.bottom,
                    w,
                    h: vg,
                    px: vg.round() as i32,
                });
            }
            if let Some((hg, b)) = best_h {
                let y = a.top.max(b.top);
                let h = (a.bottom.min(b.bottom) - y).max(2.0);
                raw.push(GapBar {
                    parent,
                    axis: Axis::Horiz,
                    x: a.right,
                    y,
                    w: hg,
                    h,
                    px: hg.round() as i32,
                });
            }
        }
    }

    // Deduplicate overlapping gap bars (keep tighter/more specific bar).
    let mut dedup: Vec<GapBar> = Vec::new();
    for g in raw {
        if let Some(existing) = dedup.iter_mut().find(|e| {
            e.axis == g.axis && (e.px - g.px).abs() <= 1 && gap_overlap_ratio(e, &g) >= 0.65
        }) {
            if g.w * g.h < existing.w * existing.h {
                *existing = g;
            }
        } else {
            dedup.push(g);
        }
    }
    dedup
}

fn gap_bucket_colors(px: i32, flagged: bool) -> ([f64; 4], [f64; 4], [f64; 4]) {
    if flagged {
        return (
            [229.0, 45.0, 45.0, 165.0],
            [196.0, 20.0, 24.0, 255.0],
            [196.0, 20.0, 24.0, 240.0],
        );
    }
    match px {
        ..=10 => (
            [14.0, 165.0, 233.0, 115.0],
            [2.0, 132.0, 199.0, 220.0],
            [14.0, 116.0, 164.0, 235.0],
        ),
        11..=20 => (
            [16.0, 185.0, 129.0, 115.0],
            [5.0, 150.0, 105.0, 220.0],
            [6.0, 120.0, 86.0, 235.0],
        ),
        21..=36 => (
            [245.0, 158.0, 11.0, 125.0],
            [217.0, 119.0, 6.0, 230.0],
            [166.0, 88.0, 6.0, 235.0],
        ),
        37..=64 => (
            [139.0, 92.0, 246.0, 120.0],
            [109.0, 40.0, 217.0, 225.0],
            [92.0, 34.0, 184.0, 235.0],
        ),
        _ => (
            [236.0, 72.0, 153.0, 110.0],
            [190.0, 24.0, 93.0, 220.0],
            [157.0, 23.0, 77.0, 235.0],
        ),
    }
}

pub fn render_gaps(base: &Image, dom: &dyn Dom, scale: f64) -> Image {
    let mut img = views::fade_toward_white(base, 0.24);
    let css_w = base.width as f64 / scale.max(1e-6);
    let css_h = base.height as f64 / scale.max(1e-6);
    let gaps = collect_sibling_gaps(dom, css_w, css_h);

    // Verified vertical-rhythm anomalies come from `measure rhythm` (matching
    // how `guides` highlights verified `measure align` findings); horizontal
    // sibling gaps still flag single-outlier drift among >= 3 siblings.
    let rhythm_bands: Vec<DocRect> = rhythm::measure(dom, Target::default(), &Options::default())
        .ok()
        .map(|m| {
            m.findings
                .iter()
                .flat_map(|f| f.marks.iter())
                .filter_map(|mk| match mk {
                    Mark::Box { rect, role: MarkRole::Delta } => Some(*rect),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();

    let mut group_counts: BTreeMap<(ElId, u8), BTreeMap<i32, usize>> = BTreeMap::new();
    for g in &gaps {
        let ak = if g.axis == Axis::Vert { 0 } else { 1 };
        *group_counts.entry((g.parent, ak)).or_default().entry(g.px).or_default() += 1;
    }

    let is_flagged = |g: &GapBar| -> bool {
        if g.axis == Axis::Vert {
            return rhythm_bands.iter().any(|rb| {
                let ix = (g.x + g.w).min(rb.right()) - g.x.max(rb.x);
                let iy = (g.y + g.h).min(rb.bottom()) - g.y.max(rb.y);
                if ix <= 0.0 || iy <= 0.0 {
                    return false;
                }
                let inter = ix * iy;
                let min_area = (g.w * g.h).min(rb.w * rb.h).max(1.0);
                inter / min_area >= 0.45
            });
        }
        // Horizontal single outlier among >= 3 siblings in the same container.
        if let Some(map) = group_counts.get(&(g.parent, 1)) {
            let total: usize = map.values().sum();
            let this_count = map.get(&g.px).copied().unwrap_or(0);
            let modal = map
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then(a.0.cmp(b.0)))
                .map(|(&px, &cnt)| (px, cnt));
            if let Some((m_px, m_cnt)) = modal {
                if total >= 3 && m_cnt >= 2 && this_count == 1 && (g.px - m_px).abs() >= 2 {
                    return true;
                }
            }
        }
        false
    };

    // Draw normal bars first, flagged bars second so anomalies always sit on top.
    for pass_flagged in [false, true] {
        for g in &gaps {
            let flagged = is_flagged(g);
            if flagged != pass_flagged {
                continue;
            }
            let (fill_c, stroke_c, _) = gap_bucket_colors(g.px, flagged);
            let x = g.x * scale;
            let y = g.y * scale;
            let w = (g.w * scale).max(2.0);
            let h = (g.h * scale).max(2.0);
            raster::fill_rect(&mut img, x, y, w, h, fill_c);
            if g.axis == Axis::Vert {
                raster::fill_rect(&mut img, x, y, w, 1.0, stroke_c);
                raster::fill_rect(&mut img, x, y + h - 1.0, w, 1.0, stroke_c);
            } else {
                raster::fill_rect(&mut img, x, y, 1.0, h, stroke_c);
                raster::fill_rect(&mut img, x + w - 1.0, y, 1.0, h, stroke_c);
            }
        }
    }

    // Reserve legend area first so no gap label ever collides with it.
    let legend_sz = raster::draw_label(
        &mut img,
        "GAPS(PX) 2-10:BLUE 11-20:GREEN 21-36:AMBER 37-64:VIOLET ANOMALY:RED",
        6.0,
        4.0,
        [244.0, 246.0, 250.0, 255.0],
        [20.0, 22.0, 28.0, 220.0],
        1.5,
        3.0,
    );
    let mut placed: Vec<[f64; 4]> = vec![[6.0, 4.0, legend_sz.w, legend_sz.h]];

    // Prioritize flagged anomalies first, then larger structural gaps; deduplicate
    // repeated identical non-flagged gaps within the same container so dense lists
    // (sidebars, TOCs) get one clean label instead of colliding stacks over text.
    let mut order: Vec<(usize, bool, i32, f64)> = gaps
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let f = is_flagged(g);
            let span = if g.axis == Axis::Vert { g.w } else { g.h };
            (i, f, g.px, span)
        })
        .collect();
    order.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then(b.2.cmp(&a.2))
            .then(b.3.partial_cmp(&a.3).unwrap_or(std::cmp::Ordering::Equal))
            .then(a.0.cmp(&b.0))
    });

    const MAX_GAP_LABELS: usize = 20;
    let mut seen_group_px: BTreeSet<(ElId, u8, i32)> = BTreeSet::new();
    let mut labels_drawn = 0usize;

    for (idx, flagged, _, _) in order {
        if labels_drawn >= MAX_GAP_LABELS {
            break;
        }
        let g = &gaps[idx];
        let ak = if g.axis == Axis::Vert { 0 } else { 1 };
        if !flagged && !seen_group_px.insert((g.parent, ak, g.px)) {
            continue;
        }
        let (_, _, pill_bg) = gap_bucket_colors(g.px, flagged);
        let label = format!("{}PX", g.px);
        let lscale = if flagged { 2.0 } else { 1.5 };
        let lw = raster::text_width(&label, lscale) + 6.0;
        let lh = 7.0 * lscale + 6.0;
        let bar_x = g.x * scale;
        let bar_y = g.y * scale;
        let bar_w = g.w * scale;
        let bar_h = g.h * scale;
        let cx = bar_x + bar_w / 2.0 - lw / 2.0;
        let cy = bar_y + bar_h / 2.0 - lh / 2.0;

        // If the pill fits cleanly inside the gap bar, center it inside the bar
        // (never touching content!). If the gap is too narrow/thin, offset the
        // pill cleanly to the bar's margin instead of covering adjacent text.
        let fits_inside = if g.axis == Axis::Vert {
            bar_h >= lh - 2.0 && bar_w >= lw
        } else {
            bar_w >= lw - 2.0 && bar_h >= lh
        };
        let candidates: Vec<(f64, f64)> = if fits_inside {
            vec![
                (cx, cy),
                (bar_x + bar_w - lw - 4.0, cy),
                (bar_x + 4.0, cy),
            ]
        } else if g.axis == Axis::Vert {
            vec![
                (bar_x + bar_w + 6.0, cy),
                (bar_x - lw - 6.0, cy),
                (bar_x + bar_w - lw - 2.0, cy),
            ]
        } else {
            vec![
                (cx, bar_y - lh - 4.0),
                (cx, bar_y + bar_h + 4.0),
                (cx, cy),
            ]
        };

        if place_pill_candidates(
            &mut img,
            &mut placed,
            &label,
            &candidates,
            [255.0, 255.0, 255.0, 255.0],
            pill_bg,
            lscale,
        ) {
            labels_drawn += 1;
        }
    }

    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_views_accepts_known_names_and_all() {
        assert_eq!(
            parse_views("boxes,guides,squint").unwrap(),
            vec![ViewKind::Boxes, ViewKind::Guides, ViewKind::Squint]
        );
        assert_eq!(
            parse_views("guides-hairlines").unwrap(),
            vec![ViewKind::GuidesHairlines]
        );
        assert_eq!(parse_views("grey,gray").unwrap(), vec![ViewKind::Gray]);
        assert_eq!(parse_views("all").unwrap(), ALL_VIEWS.to_vec());
        assert!(!ALL_VIEWS.contains(&ViewKind::GuidesHairlines));
        assert!(parse_views("nope").is_err());
        assert!(parse_views("").is_err());
    }

    #[test]
    fn format_px_compact_drops_integer_decimals() {
        assert_eq!(format_px_compact(2.0), "2");
        assert_eq!(format_px_compact(-4.01), "4");
        assert_eq!(format_px_compact(1.5), "1.5");
    }

    #[test]
    fn draw_verified_align_highlights_paints_red_callout_and_label() {
        use impeccable_core::instruments::{Crop, DocRect, Fix, Measure, Severity, Subject};

        let mut img = raster::create_image(640, 480, [255, 255, 255, 255]);
        let f = InstrumentFinding {
            instrument: "align".into(),
            check: "align.left".into(),
            severity: Severity::Warn,
            summary: "Move .b 2px left".into(),
            group: "g1".into(),
            measure: Measure { value: -2.0, unit: "px".into(), window: Some([0.5, 4.0]) },
            fix: Some(Fix { selector: ".b".into(), px: 2.0, direction: "left".into() }),
            why: "stacked".into(),
            crop: Crop { rect: DocRect { x: 80.0, y: 40.0, w: 300.0, h: 160.0 }, scale: 2.0 },
            marks: Vec::new(),
            subject: Subject {
                selector: ".b".into(),
                label: "b".into(),
                kind: "surface".into(),
                rect: DocRect { x: 102.0, y: 120.0, w: 220.0, h: 40.0 },
                at: Some(102.0),
                measured_by: "border box".into(),
            },
            anchor: Some(Subject {
                selector: ".a".into(),
                label: "a".into(),
                kind: "surface".into(),
                rect: DocRect { x: 100.0, y: 60.0, w: 220.0, h: 40.0 },
                at: Some(100.0),
                measured_by: "border box".into(),
            }),
        };
        assert_eq!(align_pill_info(&f), ("L 2PX".to_string(), true));

        let mut placed = vec![[6.0, 4.0, 260.0, 18.0]];
        draw_verified_align_highlights(&mut img, &[&f], 1.0, &mut placed);
        let red_px = img
            .data
            .chunks_exact(4)
            .filter(|p| p[0] > 180 && p[1] < 70 && p[2] < 70)
            .count();
        assert!(red_px > 200, "expected crisp red highlight + pill, got {red_px}");
        assert_eq!(placed.len(), 2, "callout pill should be placed without collision");
    }
}
