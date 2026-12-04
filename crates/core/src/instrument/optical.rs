//! `optical`: optical-alignment measurements — things that are aligned or
//! uniform in CSS code, but visibly off to a designer's eye.
//!
//! Currently measures two high-frequency optical defects (ranked #1 and #2 on
//! `run-1011` in REN-3036):
//! - `optical.nested-radius`: a visibly bounded rounded element nested tightly
//!   inside a visibly bounded rounded container whose `border-radius` is equal,
//!   larger, or barely reduced relative to the inset (`outer_r - inset`), so
//!   the diagonal corner gap visibly balloons.
//! - `optical.icon-text`: a small icon (`<svg>`, small raster `<img>`, or
//!   standalone geometric glyph) sitting horizontally beside text whose painted
//!   ink vertical centre misses the text's optical band (`cap-height` middle
//!   for all-caps, `[cap-height middle, x-height middle]` for mixed-case) by
//!   [`MIN_ICON_DELTA`] to [`MAX_ICON_DELTA`] px.
//!
//! Reuses the shared `Measurement` schema (`SCHEMA = 1`), `Dom::drawn_bounds` /
//! `Dom::glyph_edges` from `16-instrument-facts.js`, secret-field masking from
//! [`super::align`], and the `impeccable measure --overlay` renderer.

use std::collections::{HashMap, HashSet};

use crate::browser::dom::{tag_lower, Dom, ElId, ElStyle, Rect};
use crate::checks::measures::{
    box_shadow_paints, is_screen_reader_only_text_style, parse_radius_corners_em,
    parse_shadow_layers, SrOnlyMetrics,
};
use crate::color::{composite_color_over, parse_any_color, Rgba};
use crate::instrument::align::{label_of, selector_of};
use crate::instrument::Options;
use crate::instruments::{
    Crop, DocRect, Fix, InstrumentFinding, Mark, MarkRole, Measure, Measurement, Severity, Stats,
    Subject, Target, SCHEMA,
};
use crate::js::parse_float;

/// Minimum vertical ink-vs-optical-band offset reported for `optical.icon-text`.
pub const MIN_ICON_DELTA: f64 = 1.5;
/// Maximum vertical offset still treated as a near-miss for `optical.icon-text`.
pub const MAX_ICON_DELTA: f64 = 5.0;

const CROP_TARGET_PX: f64 = 720.0;
const CHECKS: &[&str] = &["optical.nested-radius", "optical.icon-text"];

const SKIP_TAGS: &[&str] = &[
    "head", "script", "style", "noscript", "template", "meta", "link", "title",
];

#[derive(Debug, Clone, Copy)]
struct DocBox {
    l: f64,
    t: f64,
    r: f64,
    b: f64,
}

impl DocBox {
    fn from_client(r: Rect, sx: f64, sy: f64) -> Self {
        Self {
            l: r.left + sx,
            t: r.top + sy,
            r: r.right + sx,
            b: r.bottom + sy,
        }
    }
    fn w(self) -> f64 {
        self.r - self.l
    }
    fn h(self) -> f64 {
        self.b - self.t
    }
    fn cy(self) -> f64 {
        (self.t + self.b) / 2.0
    }
    fn union(self, o: Self) -> Self {
        Self {
            l: self.l.min(o.l),
            t: self.t.min(o.t),
            r: self.r.max(o.r),
            b: self.b.max(o.b),
        }
    }
    fn doc(self) -> DocRect {
        DocRect::from_edges(r2(self.l), r2(self.t), r2(self.r), r2(self.b))
    }
}

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn crop_scale(w: f64) -> f64 {
    ((CROP_TARGET_PX / w.max(1.0)).clamp(2.0, 6.0) * 2.0).floor() / 2.0
}

fn style_px(dom: &dyn Dom, el: ElId, prop: &str) -> f64 {
    let raw = dom.style(el, prop);
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return 0.0;
    }
    let v = parse_float(trimmed);
    if v.is_finite() { v } else { 0.0 }
}

fn effective_opacity(dom: &dyn Dom, el: ElId) -> f64 {
    let mut op = 1.0;
    let mut cur = Some(el);
    while let Some(e) = cur {
        let raw = dom.style(e, "opacity");
        if !raw.is_empty() {
            let v = parse_float(&raw);
            if v.is_finite() {
                op *= v.clamp(0.0, 1.0);
            }
        }
        cur = dom.parent(e);
    }
    op
}

fn is_rendered(dom: &dyn Dom, el: ElId) -> bool {
    if dom.hidden_prop(el) || dom.check_visibility(el) == Some(false) {
        return false;
    }
    let mut cur = Some(el);
    while let Some(e) = cur {
        let disp = dom.style(e, "display");
        if disp == "none" {
            return false;
        }
        if e == el {
            let vis = dom.style(e, "visibility");
            if vis == "hidden" || vis == "collapse" {
                return false;
            }
        }
        cur = dom.parent(e);
    }
    if effective_opacity(dom, el) <= 0.25 {
        return false;
    }
    let rect = dom.rect(el);
    if !rect.all_finite() || rect.width < 1.0 || rect.height < 1.0 {
        return false;
    }
    let sr = SrOnlyMetrics {
        width: Some(rect.width),
        height: Some(rect.height),
        client_width: None,
        client_height: None,
    };
    if is_screen_reader_only_text_style(Some(&ElStyle { dom, el }), &sr) {
        return false;
    }
    // Skip elements scrolled outside an overflow-clipping ancestor container
    // (e.g. rows past the bottom of a scrollable table body).
    let mut anc = dom.parent(el);
    while let Some(a) = anc {
        if Some(a) == dom.body() || Some(a) == dom.document_element() {
            break;
        }
        let ox = dom.style(a, "overflowX");
        let oy = dom.style(a, "overflowY");
        let ov = dom.style(a, "overflow");
        let clips_x = matches!(ox.as_str(), "hidden" | "scroll" | "auto" | "clip")
            || matches!(ov.as_str(), "hidden" | "scroll" | "auto" | "clip");
        let clips_y = matches!(oy.as_str(), "hidden" | "scroll" | "auto" | "clip")
            || matches!(ov.as_str(), "hidden" | "scroll" | "auto" | "clip");
        if clips_x || clips_y {
            let ar = dom.rect(a);
            if ar.all_finite() && ar.width >= 1.0 && ar.height >= 1.0 {
                if clips_x && (rect.right <= ar.left + 1.0 || rect.left >= ar.right - 1.0) {
                    return false;
                }
                if clips_y && (rect.bottom <= ar.top + 1.0 || rect.top >= ar.bottom - 1.0) {
                    return false;
                }
            }
        }
        anc = dom.parent(a);
    }
    true
}

/// True when `el` or any ancestor applies a rotation, skew, scale, or 3D
/// transform that changes rendered geometry relative to unscaled CSS lengths.
fn has_non_translation_transform(dom: &dyn Dom, el: ElId) -> bool {
    let mut cur = Some(el);
    while let Some(e) = cur {
        let sc = dom.style(e, "scale");
        let sc_t = sc.trim();
        if !sc_t.is_empty() && sc_t != "none" {
            let parts: Vec<f64> = sc_t.split_whitespace().map(parse_float).collect();
            if parts.iter().any(|v| v.is_finite() && (v - 1.0).abs() > 0.01) {
                return true;
            }
        }
        let t = dom.style(e, "transform");
        let trimmed = t.trim();
        if !trimmed.is_empty() && trimmed != "none" {
            if trimmed.starts_with("matrix3d(") {
                return true;
            }
            if let Some(inner) = trimmed
                .strip_prefix("matrix(")
                .and_then(|s| s.strip_suffix(')'))
            {
                let nums: Vec<f64> = inner.split(',').map(|p| parse_float(p.trim())).collect();
                if nums.len() == 6
                    && ((nums[0] - 1.0).abs() > 0.01
                        || nums[1].abs() > 0.01
                        || nums[2].abs() > 0.01
                        || (nums[3] - 1.0).abs() > 0.01)
                {
                    return true;
                }
            }
        }
        cur = dom.parent(e);
    }
    false
}

fn color_distance_rgb(a: Rgba, b: Rgba) -> f64 {
    let dr = a.r - b.r;
    let dg = a.g - b.g;
    let db = a.b - b.b;
    (dr * dr + dg * dg + db * db).sqrt()
}

fn composited_color_distance(fg: Rgba, backdrop: Rgba) -> f64 {
    let eff = if fg.alpha_or_one() < 0.999 {
        composite_color_over(&fg, &backdrop)
    } else {
        fg
    };
    color_distance_rgb(eff, backdrop)
}

fn is_device_mockup_class(dom: &dyn Dom, el: ElId) -> bool {
    let Some(cls) = dom.attr(el, "class") else {
        return false;
    };
    if cls.is_empty() {
        return false;
    }
    crate::checks::decorative_text::token_parts(&cls)
        .into_iter()
        .any(|tok| {
            matches!(
                tok.as_str(),
                "phone"
                    | "iphone"
                    | "smartphone"
                    | "handset"
                    | "mockup"
                    | "ipad"
                    | "macbook"
                    | "browserframe"
            )
        })
}

/// Whether a `box-shadow` draws a visible perimeter around corners (not merely
/// a 1px directional `inset 0 1px 0 0 ...` top/bottom hairline highlight).
fn box_shadow_frames_corners(box_shadow: &str) -> bool {
    if !box_shadow_paints(box_shadow) {
        return false;
    }
    parse_shadow_layers(box_shadow).into_iter().any(|l| {
        if l.alpha <= 0.04 {
            return false;
        }
        if !l.inset {
            return true;
        }
        l.blur >= 1.0 || l.spread.abs() >= 0.5
    })
}

#[derive(Clone, Copy)]
struct NestedBoxBoundary {
    has_non_bg_edge: bool,
    has_bg_image: bool,
    bg_color: Option<Rgba>,
}

impl NestedBoxBoundary {
    fn is_visible(self) -> bool {
        self.has_non_bg_edge || self.bg_color.is_some()
    }
}

fn nested_box_boundary(
    dom: &dyn Dom,
    el: ElId,
    tag: &str,
    backdrop: Option<Rgba>,
) -> NestedBoxBoundary {
    let replaced_media = matches!(tag, "img" | "video" | "canvas" | "picture");
    let bg_img = dom.style(el, "backgroundImage");
    let bg_img_trimmed = bg_img.trim();
    let has_bg_image = !bg_img_trimmed.is_empty() && bg_img_trimmed != "none";
    let has_shadow = box_shadow_frames_corners(&dom.style(el, "boxShadow"));
    let mut border_sides = 0usize;
    for side in ["Top", "Right", "Bottom", "Left"] {
        let bw = style_px(dom, el, &format!("border{side}Width"));
        if bw < 0.5 {
            continue;
        }
        let bs = dom.style(el, &format!("border{side}Style"));
        if bs.is_empty() || bs == "none" || bs == "hidden" {
            continue;
        }
        let bc = dom.style(el, &format!("border{side}Color"));
        if let Some(c) = parse_any_color(Some(&bc)) {
            if c.alpha_or_one() <= 0.04 {
                continue;
            }
            if backdrop.is_some_and(|back| composited_color_distance(c, back) <= 20.0) {
                continue;
            }
            border_sides += 1;
        }
    }
    let bg_color = parse_any_color(Some(&dom.style(el, "backgroundColor")))
        .filter(|c| c.alpha_or_one() > 0.04)
        .filter(|c| backdrop.is_none_or(|back| composited_color_distance(*c, back) > 16.0));
    let has_non_bg_edge = replaced_media || has_bg_image || has_shadow || border_sides >= 2;
    NestedBoxBoundary {
        has_non_bg_edge,
        has_bg_image,
        bg_color,
    }
}

fn clamped_corner_radii(dom: &dyn Dom, el: ElId, rect: Rect) -> Option<[f64; 4]> {
    let raw = dom.style(el, "borderRadius");
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "0px" || trimmed == "none" {
        return None;
    }
    // Elliptical corners (`rx / ry`, or percentage radii on a non-square box
    // where horizontal and vertical percentages resolve to different px) cannot
    // be represented by a single circular radius per corner.
    if trimmed.contains('/') {
        return None;
    }
    if trimmed.contains('%') && (rect.width - rect.height).abs() > 1.0 {
        return None;
    }
    let fs = style_px(dom, el, "fontSize");
    let em_px = if fs > 0.0 { fs } else { 16.0 };
    let min_dim = rect.width.min(rect.height);
    let c = parse_radius_corners_em(Some(trimmed), min_dim, em_px)?;
    let (tl, tr, br, bl) = (c.top_left, c.top_right, c.bottom_right, c.bottom_left);
    let mut f = 1.0_f64;
    for (sum, dim) in [
        (tl + tr, rect.width),
        (bl + br, rect.width),
        (tl + bl, rect.height),
        (tr + br, rect.height),
    ] {
        if sum > dim && sum > 0.0 {
            f = f.min(dim / sum);
        }
    }
    Some([tl * f, tr * f, br * f, bl * f])
}

/// Effective painted backdrop colour behind `el`, compositing intervening
/// translucent ancestor backgrounds over the nearest opaque surface (or page white).
fn effective_backdrop_color(dom: &dyn Dom, el: ElId) -> Option<Rgba> {
    let mut translucent = Vec::new();
    let mut base = Rgba {
        r: 255.0,
        g: 255.0,
        b: 255.0,
        a: Some(1.0),
    };
    let mut cur = dom.parent(el);
    while let Some(anc) = cur {
        let bg_img = dom.style(anc, "backgroundImage");
        let bg_img_trimmed = bg_img.trim();
        if !bg_img_trimmed.is_empty() && bg_img_trimmed != "none" {
            return None;
        }
        if let Some(c) = parse_any_color(Some(&dom.style(anc, "backgroundColor"))) {
            let a = c.alpha_or_one();
            if a >= 0.99 {
                base = c;
                break;
            }
            if a > 0.01 {
                translucent.push(c);
            }
        }
        cur = dom.parent(anc);
    }
    let mut acc = base;
    for layer in translucent.into_iter().rev() {
        acc = composite_color_over(&layer, &acc);
    }
    Some(acc)
}

fn collect_scoped_elements(dom: &dyn Dom, selector: Option<&str>) -> Result<Vec<ElId>, String> {
    let roots: Vec<ElId> = match selector {
        Some(sel) => dom
            .query_all(None, sel)
            .map_err(|_| format!("invalid selector: {sel}"))?,
        None => match dom.body().or_else(|| dom.document_element()) {
            Some(b) => vec![b],
            None => return Ok(Vec::new()),
        },
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut stack: Vec<ElId> = roots.into_iter().rev().collect();
    while let Some(el) = stack.pop() {
        if !seen.insert(el) {
            continue;
        }
        let tag = tag_lower(dom, el);
        if SKIP_TAGS.contains(&tag.as_str()) {
            continue;
        }
        out.push(el);
        // Do not descend into SVG interiors.
        if tag == "svg" {
            continue;
        }
        let kids = dom.children(el);
        for k in kids.into_iter().rev() {
            stack.push(k);
        }
    }
    Ok(out)
}

// ── Check 1: optical.nested-radius ─────────────────────────────────────────

struct NestedRadiusHit {
    parent: ElId,
    child: ElId,
    parent_box: DocBox,
    child_box: DocBox,
    outer_r: f64,
    inner_r: f64,
    inset: f64,
    expected: f64,
    excess: f64,
    diag_ratio: f64,
    corner_idx: usize,
    clashing_corners: usize,
    extra_children: usize,
}

fn nested_radius_pass(
    dom: &dyn Dom,
    elements: &[ElId],
    sx: f64,
    sy: f64,
    doc_w: f64,
    doc_h: f64,
) -> (Vec<InstrumentFinding>, usize, usize) {
    const SQRT_2: f64 = std::f64::consts::SQRT_2;
    let mut by_parent: HashMap<ElId, usize> = HashMap::new();
    let mut hits: Vec<NestedRadiusHit> = Vec::new();
    let mut considered = 0usize;
    let mut pairs_compared = 0usize;

    for &el in elements {
        if Some(el) == dom.document_element() || Some(el) == dom.body() {
            continue;
        }
        if dom.namespace_uri(el) == "http://www.w3.org/2000/svg" {
            continue;
        }
        let tag = tag_lower(dom, el);
        if SKIP_TAGS.contains(&tag.as_str()) || !is_rendered(dom, el) {
            continue;
        }
        let rect = dom.rect(el);
        if rect.width < 24.0 || rect.height < 24.0 || rect.width > 1280.0 {
            continue;
        }
        if has_non_translation_transform(dom, el) || is_device_mockup_class(dom, el) {
            continue;
        }
        let Some(child_radii) = clamped_corner_radii(dom, el, rect) else {
            continue;
        };
        let child_max_r = child_radii.iter().copied().fold(0.0_f64, f64::max);
        let child_min_dim = rect.width.min(rect.height);
        if child_max_r < 6.0 || child_max_r >= child_min_dim * 0.45 {
            continue;
        }
        let child_raw_b = nested_box_boundary(dom, el, &tag, None);
        if !child_raw_b.is_visible() {
            continue;
        }
        considered += 1;

        let mut cur = dom.parent(el);
        let mut depth = 0usize;
        while let Some(parent) = cur {
            if depth >= 3 {
                break;
            }
            depth += 1;
            if Some(parent) == dom.document_element() || Some(parent) == dom.body() {
                break;
            }
            if has_non_translation_transform(dom, parent) || is_device_mockup_class(dom, parent) {
                break;
            }
            if !is_rendered(dom, parent) {
                cur = dom.parent(parent);
                continue;
            }
            let p_rect = dom.rect(parent);
            if !p_rect.all_finite()
                || p_rect.width < rect.width + 6.0
                || p_rect.height < rect.height + 6.0
                || rect.left < p_rect.left - 0.5
                || rect.top < p_rect.top - 0.5
                || rect.right > p_rect.right + 0.5
                || rect.bottom > p_rect.bottom + 0.5
            {
                cur = dom.parent(parent);
                continue;
            }
            let p_tag = tag_lower(dom, parent);
            let parent_backdrop = effective_backdrop_color(dom, parent);
            let parent_b = nested_box_boundary(dom, parent, &p_tag, parent_backdrop);
            if !parent_b.is_visible() {
                cur = dom.parent(parent);
                continue;
            }
            let Some(parent_radii) = clamped_corner_radii(dom, parent, p_rect) else {
                break;
            };
            let parent_max_r = parent_radii.iter().copied().fold(0.0_f64, f64::max);
            let parent_min_dim = p_rect.width.min(p_rect.height);
            if parent_max_r < 8.0 || parent_max_r >= parent_min_dim * 0.45 {
                break;
            }
            let child_backdrop = if parent_b.has_bg_image {
                None
            } else {
                match (
                    parse_any_color(Some(&dom.style(parent, "backgroundColor")))
                        .filter(|c| c.alpha_or_one() > 0.04),
                    parent_backdrop,
                ) {
                    (Some(pb), Some(back)) if pb.alpha_or_one() < 0.999 => {
                        Some(composite_color_over(&pb, &back))
                    }
                    (Some(pb), _) if pb.alpha_or_one() >= 0.999 => Some(pb),
                    (None, back) => back,
                    _ => None,
                }
            };
            let child_b = nested_box_boundary(dom, el, &tag, child_backdrop);
            if !child_b.is_visible() {
                break;
            }

            pairs_compared += 1;
            let dx_l = rect.left - p_rect.left;
            let dx_r = p_rect.right - rect.right;
            let dy_t = rect.top - p_rect.top;
            let dy_b = p_rect.bottom - rect.bottom;
            let full_w =
                dx_l >= 3.0 && dx_r >= 3.0 && (dx_l - dx_r).abs() <= 2.5 && rect.width >= 80.0;
            let full_h = dy_t >= 3.0
                && dy_b >= 3.0
                && (dy_t - dy_b).abs() <= 2.5
                && rect.height >= 80.0
                && rect.width >= 80.0;

            let corners = [
                (parent_radii[0], child_radii[0], dx_l, dy_t),
                (parent_radii[1], child_radii[1], dx_r, dy_t),
                (parent_radii[2], child_radii[2], dx_r, dy_b),
                (parent_radii[3], child_radii[3], dx_l, dy_b),
            ];
            let mut clashing_corners = 0usize;
            let mut worst: Option<(usize, f64, f64, f64, f64, f64, f64)> = None;
            for (ci, (outer_r, inner_r, dx, dy)) in corners.into_iter().enumerate() {
                if outer_r < 8.0 || inner_r < 6.0 || dx < 3.0 || dy < 3.0 {
                    continue;
                }
                let inset = dx.min(dy);
                let max_gap = dx.max(dy);
                if (max_gap - inset) > 2.5 || max_gap / inset > 1.35 {
                    continue;
                }
                if !(4.0..=24.0).contains(&inset) {
                    continue;
                }
                let expected = (outer_r - inset).max(0.0);
                let excess = inner_r - expected;
                let diag_ratio = SQRT_2 + ((inner_r - outer_r) / inset) * (SQRT_2 - 1.0);
                let near_pill_control = child_min_dim <= 48.0 && inner_r >= child_min_dim * 0.35;
                let inside_arc_clash = inset <= outer_r - 2.0
                    && ((inner_r >= outer_r - 0.5 && excess >= 3.0)
                        || (!near_pill_control && diag_ratio >= 1.28 && excess >= 4.0));
                let full_span_equal = (full_w || full_h)
                    && inset <= outer_r + 3.5
                    && inner_r >= outer_r - 0.5
                    && excess >= 4.0;
                if inside_arc_clash || full_span_equal {
                    clashing_corners += 1;
                    if worst.is_none_or(|w| diag_ratio > w.6) {
                        worst = Some((ci, outer_r, inner_r, inset, expected, excess, diag_ratio));
                    }
                }
            }

            if clashing_corners >= 2 {
                if let Some((ci, outer_r, inner_r, inset, expected, excess, diag_ratio)) = worst {
                    let parent_box = DocBox::from_client(p_rect, sx, sy);
                    let child_box = DocBox::from_client(rect, sx, sy);
                    if let Some(&idx) = by_parent.get(&parent) {
                        let entry = &mut hits[idx];
                        entry.extra_children += 1;
                        if diag_ratio > entry.diag_ratio {
                            entry.child = el;
                            entry.child_box = child_box;
                            entry.outer_r = outer_r;
                            entry.inner_r = inner_r;
                            entry.inset = inset;
                            entry.expected = expected;
                            entry.excess = excess;
                            entry.diag_ratio = diag_ratio;
                            entry.corner_idx = ci;
                            entry.clashing_corners = clashing_corners;
                        }
                    } else {
                        by_parent.insert(parent, hits.len());
                        hits.push(NestedRadiusHit {
                            parent,
                            child: el,
                            parent_box,
                            child_box,
                            outer_r,
                            inner_r,
                            inset,
                            expected,
                            excess,
                            diag_ratio,
                            corner_idx: ci,
                            clashing_corners,
                            extra_children: 0,
                        });
                    }
                }
            }
            break;
        }
    }

    let mut findings = Vec::with_capacity(hits.len());
    for (idx, h) in hits.into_iter().enumerate() {
        let child_sel = selector_of(dom, h.child);
        let parent_sel = selector_of(dom, h.parent);
        let target_r = r1(h.expected);
        let inner_r = r1(h.inner_r);
        let outer_r = r1(h.outer_r);
        let inset = r1(h.inset);
        let excess = r1(h.excess);

        // Zoom in on the worst clashing corner so the outer & inner arcs fill the crop cleanly.
        let (cx, cy) = match h.corner_idx {
            0 => (h.parent_box.l, h.parent_box.t),
            1 => (h.parent_box.r, h.parent_box.t),
            2 => (h.parent_box.r, h.parent_box.b),
            _ => (h.parent_box.l, h.parent_box.b),
        };
        let reach = (h.outer_r + h.inset + 36.0).clamp(80.0, 180.0);
        let crop_l = (cx - if matches!(h.corner_idx, 1 | 2) { reach } else { 24.0 }).max(0.0);
        let crop_t = (cy - if matches!(h.corner_idx, 2 | 3) { reach } else { 24.0 }).max(0.0);
        let crop_r = (cx + if matches!(h.corner_idx, 1 | 2) { 24.0 } else { reach }).min(doc_w.max(cx + 24.0));
        let crop_b = (cy + if matches!(h.corner_idx, 2 | 3) { 24.0 } else { reach }).min(doc_h.max(cy + 24.0));
        let crop_box = DocBox {
            l: crop_l,
            t: crop_t,
            r: (crop_r).max(crop_l + 40.0),
            b: (crop_b).max(crop_t + 40.0),
        };

        let mut marks = vec![
            Mark::Box { rect: h.child_box.doc(), role: MarkRole::Subject },
            Mark::Box { rect: h.parent_box.doc(), role: MarkRole::Anchor },
        ];
        // Draw the horizontal & vertical inset legs meeting at the worst corner.
        let (ix, iy) = match h.corner_idx {
            0 => (h.child_box.l, h.child_box.t),
            1 => (h.child_box.r, h.child_box.t),
            2 => (h.child_box.r, h.child_box.b),
            _ => (h.child_box.l, h.child_box.b),
        };
        marks.push(Mark::Line {
            x1: r2(cx),
            y1: r2(iy),
            x2: r2(ix),
            y2: r2(iy),
            role: MarkRole::Delta,
        });
        marks.push(Mark::Line {
            x1: r2(ix),
            y1: r2(cy),
            x2: r2(ix),
            y2: r2(iy),
            role: MarkRole::Delta,
        });
        marks.push(Mark::Label {
            x: r2(ix.min(crop_box.r - 80.0).max(crop_box.l + 4.0)),
            y: r2((iy + 8.0).clamp(crop_box.t + 4.0, (crop_box.b - 20.0).max(crop_box.t + 4.0))),
            text: format!("R {inner_r}px to {target_r}px"),
            role: MarkRole::Delta,
        });

        let extra_note = if h.extra_children > 0 {
            format!(" (+{} more in container)", h.extra_children)
        } else {
            String::new()
        };
        let why = format!(
            "nested inside {parent_sel} ({} corners, {inset}px inset, diagonal gap {:.2}x){extra_note}",
            h.clashing_corners, h.diag_ratio
        );

        findings.push(InstrumentFinding {
            instrument: "optical".into(),
            check: "optical.nested-radius".into(),
            severity: Severity::Warn,
            summary: format!(
                "Set {child_sel} border-radius from {inner_r}px to {target_r}px (outer {outer_r}px minus {inset}px inset)."
            ),
            group: format!("nr{}", idx + 1),
            subject: Subject {
                selector: child_sel.clone(),
                label: format!("inner {inner_r}px radius"),
                kind: "surface".into(),
                rect: h.child_box.doc(),
                at: Some(r2(h.inner_r)),
                measured_by: "border-radius".into(),
            },
            anchor: Some(Subject {
                selector: parent_sel,
                label: format!("outer {outer_r}px radius"),
                kind: "surface".into(),
                rect: h.parent_box.doc(),
                at: Some(r2(h.outer_r)),
                measured_by: "border-radius".into(),
            }),
            measure: Measure {
                value: excess,
                unit: "px".into(),
                window: Some([3.0, 24.0]),
            },
            fix: Some(Fix {
                selector: child_sel,
                px: target_r,
                direction: "radius".into(),
            }),
            why,
            crop: Crop {
                rect: crop_box.doc(),
                scale: crop_scale(crop_box.w()),
            },
            marks,
        });
    }

    (findings, considered, pairs_compared)
}

// ── Check 2: optical.icon-text ─────────────────────────────────────────────

struct IconCand {
    el: ElId,
    box_rect: DocBox,
    ink_rect: DocBox,
    how: String,
    ancestors: Vec<ElId>,
}

struct TextCand {
    el: ElId,
    line0: DocBox,
    lines_count: usize,
    para_mid: f64,
    cap_top: f64,
    cap_mid: f64,
    x_mid: f64,
    baseline: f64,
    all_caps: bool,
    ancestors: Vec<ElId>,
}

fn ancestor_chain(dom: &dyn Dom, el: ElId) -> Vec<ElId> {
    let mut out = Vec::new();
    let mut cur = dom.parent(el);
    while let Some(p) = cur {
        out.push(p);
        cur = dom.parent(p);
    }
    out
}

fn has_active_animation(dom: &dyn Dom, el: ElId) -> bool {
    let mut cur = Some(el);
    while let Some(e) = cur {
        if let Some(props) = dom.running_animation_properties(e) {
            if !props.is_empty() {
                return true;
            }
        }
        cur = dom.parent(e);
    }
    false
}

/// True when `text_el` is part of a multi-line vertical text stack inside its
/// parent (e.g. a name + subtitle column beside an icon/avatar) whose overall
/// vertical midpoint already aligns with `icon_cy`.
fn centered_on_text_stack(dom: &dyn Dom, text_el: ElId, common_el: ElId, icon_cy: f64, sy: f64) -> bool {
    let Some(parent) = dom.parent(text_el) else {
        return false;
    };
    if parent == common_el {
        return false;
    }
    let siblings: Vec<ElId> = dom
        .children(parent)
        .into_iter()
        .filter(|&c| is_rendered(dom, c))
        .collect();
    if siblings.len() < 2 {
        return false;
    }
    let mut top = f64::INFINITY;
    let mut bot = f64::NEG_INFINITY;
    let mut distinct_rows = 0usize;
    let mut prev_bot = f64::NEG_INFINITY;
    let mut rects: Vec<Rect> = siblings.into_iter().map(|c| dom.rect(c)).collect();
    rects.sort_by(|a, b| a.top.partial_cmp(&b.top).unwrap_or(std::cmp::Ordering::Equal));
    for r in rects {
        if !r.all_finite() || r.height < 4.0 {
            continue;
        }
        if r.top >= prev_bot - 2.0 {
            distinct_rows += 1;
            prev_bot = r.bottom;
        }
        top = top.min(r.top + sy);
        bot = bot.max(r.bottom + sy);
    }
    if distinct_rows < 2 || !top.is_finite() || !bot.is_finite() {
        return false;
    }
    let stack_mid = (top + bot) / 2.0;
    (icon_cy - stack_mid).abs() <= 2.5
}
fn is_all_caps_text(dom: &dyn Dom, el: ElId) -> bool {
    if dom.style(el, "textTransform") == "uppercase" {
        return true;
    }
    let text = dom.text_content(el);
    let mut letters = 0usize;
    let mut uppers = 0usize;
    for ch in text.chars() {
        if ch.is_alphabetic() {
            letters += 1;
            if ch.is_uppercase() {
                uppers += 1;
            }
        }
    }
    letters >= 2 && uppers == letters
}

fn is_isolation_boundary(dom: &dyn Dom, e: ElId) -> bool {
    let tag = tag_lower(dom, e);
    if matches!(
        tag.as_str(),
        "label" | "button" | "a" | "input" | "select" | "textarea" | "td" | "th" | "li"
    ) {
        return true;
    }
    if parse_any_color(Some(&dom.style(e, "backgroundColor")))
        .is_some_and(|c| c.alpha_or_one() > 0.04)
    {
        return true;
    }
    let bg_img = dom.style(e, "backgroundImage");
    if !bg_img.trim().is_empty() && bg_img.trim() != "none" {
        return true;
    }
    ["Top", "Right", "Bottom", "Left"].iter().any(|side| {
        style_px(dom, e, &format!("border{side}Width")) >= 0.5
            && !matches!(dom.style(e, &format!("border{side}Style")).as_str(), "" | "none" | "hidden")
            && parse_any_color(Some(&dom.style(e, &format!("border{side}Color"))))
                .is_some_and(|c| c.alpha_or_one() > 0.04)
    })
}

fn crosses_isolation_boundary(dom: &dyn Dom, start: ElId, stop: ElId) -> bool {
    let mut cur = dom.parent(start);
    while let Some(e) = cur {
        if e == stop {
            return false;
        }
        if is_isolation_boundary(dom, e) {
            return true;
        }
        cur = dom.parent(e);
    }
    false
}

fn near_common_ancestor(dom: &dyn Dom, icon: &IconCand, text: &TextCand) -> Option<ElId> {
    // Case A: `<button><svg/> Deploy</button>` — text lives directly on icon's parent (or grandparent).
    for &anc in icon.ancestors.iter().take(2) {
        if anc == text.el {
            if !crosses_isolation_boundary(dom, icon.el, anc) {
                return Some(anc);
            }
            return None;
        }
    }
    // Case B: Siblings or close cousins sharing a non-body/non-html ancestor within 2 hops each,
    // without crossing an intermediate control/painted box and without pairing across a
    // separate painted/control text element (e.g. a standalone icon next to a `<button>Save</button>`).
    if is_isolation_boundary(dom, text.el) {
        return None;
    }
    let body = dom.body();
    let doc_el = dom.document_element();
    for &ia in icon.ancestors.iter().take(2) {
        if Some(ia) == body || Some(ia) == doc_el {
            continue;
        }
        if text.ancestors.iter().take(2).any(|&ta| ta == ia) {
            if !crosses_isolation_boundary(dom, icon.el, ia)
                && !crosses_isolation_boundary(dom, text.el, ia)
            {
                return Some(ia);
            }
            return None;
        }
    }
    None
}

fn icon_text_pass(
    dom: &dyn Dom,
    elements: &[ElId],
    sx: f64,
    sy: f64,
    doc_w: f64,
    doc_h: f64,
) -> (Vec<InstrumentFinding>, usize, usize) {
    let mut icons = Vec::new();
    let mut texts = Vec::new();

    for &el in elements {
        if Some(el) == dom.document_element() || Some(el) == dom.body() {
            continue;
        }
        if !is_rendered(dom, el) {
            continue;
        }
        let tag = tag_lower(dom, el);
        if let Some(drawn) = dom.drawn_bounds(el) {
            let is_icon_kind = matches!(tag.as_str(), "svg" | "img") || drawn.how == "glyph ink";
            if is_icon_kind
                && !has_non_translation_transform(dom, el)
                && !has_active_animation(dom, el)
            {
                let r = dom.rect(el);
                let box_rect = DocBox::from_client(r, sx, sy);
                let ink_rect = DocBox::from_client(drawn.rect, sx, sy);
                let va = dom.style(el, "verticalAlign");
                let is_super_sub = box_rect.w() <= 13.0
                    && box_rect.h() <= 13.0
                    && matches!(va.as_str(), "super" | "sub" | "top" | "text-top");
                // Circular portrait avatars (`img` with `border-radius: 50%`) are
                // photos, not UI icons.
                let is_circular_avatar = tag == "img"
                    && clamped_corner_radii(dom, el, r)
                        .is_some_and(|rs| rs.iter().copied().fold(0.0_f64, f64::max) >= r.width.min(r.height) * 0.45);
                // Standalone roughly-square icons (<= 36x36 for svg, <= 32x32 for img)
                // with meaningful painted ink (>= 3px). Wide mini trend sparklines
                // (e.g. 24x8, aspect > 1.85) are data visuals, not icons.
                let max_dim = if tag == "img" { 32.0 } else { 36.0 };
                let aspect = box_rect.w() / box_rect.h().max(1.0);
                let ok_box = (drawn.how == "glyph ink"
                    && ink_rect.w() >= 3.0
                    && ink_rect.w() <= 32.0
                    && ink_rect.h() >= 3.0
                    && ink_rect.h() <= 32.0)
                    || (!is_circular_avatar
                        && box_rect.w() >= 8.0
                        && box_rect.w() <= max_dim
                        && box_rect.h() >= 8.0
                        && box_rect.h() <= max_dim
                        && (0.55..=1.85).contains(&aspect)
                        && ink_rect.w() >= 3.0
                        && ink_rect.h() >= 3.0);
                if ok_box && !is_super_sub {
                    icons.push(IconCand {
                        el,
                        box_rect: if drawn.how == "glyph ink" {
                            ink_rect
                        } else {
                            box_rect
                        },
                        ink_rect,
                        how: drawn.how,
                        ancestors: ancestor_chain(dom, el),
                    });
                }
            }
        }
        if let Some(g) = dom.glyph_edges(el) {
            if !g.lines.is_empty()
                && g.cap_height >= 4.0
                && g.font_size >= 10.0
                && g.font_size <= 48.0
            {
                let line0 = DocBox::from_client(g.lines[0], sx, sy);
                let last_line = DocBox::from_client(*g.lines.last().unwrap(), sx, sy);
                if line0.w() >= 4.0 && line0.h() >= 6.0 {
                    let baseline = g.baseline + sy;
                    let cap_top = baseline - g.cap_height;
                    let cap_mid = baseline - g.cap_height / 2.0;
                    let x_mid = if g.x_height > 2.0 {
                        baseline - g.x_height / 2.0
                    } else {
                        cap_mid
                    };
                    let para_mid = (line0.t + last_line.b) / 2.0;
                    texts.push(TextCand {
                        el,
                        line0,
                        lines_count: g.lines.len(),
                        para_mid,
                        cap_top,
                        cap_mid,
                        x_mid,
                        baseline,
                        all_caps: is_all_caps_text(dom, el),
                        ancestors: ancestor_chain(dom, el),
                    });
                }
            }
        }
    }

    let mut pairs_compared = 0usize;
    let mut findings = Vec::new();
    let mut group_idx = 0usize;

    for icon in &icons {
        let mut best_text: Option<(&TextCand, ElId, f64)> = None;
        for text in &texts {
            // Skip glyph-ink inside the same element unless they are horizontally disjoint.
            let common = if icon.el == text.el && icon.how == "glyph ink" {
                Some(icon.el)
            } else {
                near_common_ancestor(dom, icon, text)
            };
            let Some(common_el) = common else {
                continue;
            };
            // Must be horizontally disjoint and adjacent on the same row.
            let hoverlap = icon.box_rect.r.min(text.line0.r) - icon.box_rect.l.max(text.line0.l);
            if hoverlap > 2.0 {
                continue;
            }
            let hgap = if icon.box_rect.r <= text.line0.l {
                text.line0.l - icon.box_rect.r
            } else {
                icon.box_rect.l - text.line0.r
            };
            if !(-2.0..=18.0).contains(&hgap) {
                continue;
            }
            // Must sit on the same horizontal line band as line 0.
            if icon.ink_rect.b < text.line0.t - 6.0 || icon.ink_rect.t > text.line0.b + 6.0 {
                continue;
            }
            let gap_abs = hgap.max(0.0);
            if best_text.is_none_or(|b| gap_abs < b.2) {
                best_text = Some((text, common_el, gap_abs));
            }
        }

        let Some((text, common_el, hgap)) = best_text else {
            continue;
        };
        pairs_compared += 1;

        let icon_cy = icon.ink_rect.cy();
        // Multi-line text or a 2-line title+subtitle stack where the icon is
        // intentionally vertically centered against the whole block passes.
        if text.lines_count >= 2 && (icon_cy - text.para_mid).abs() <= 2.0 {
            continue;
        }
        if centered_on_text_stack(dom, text.el, common_el, icon_cy, sy) {
            continue;
        }

        // Optical vertical band of line 1:
        // - ALL-CAPS / numeric: exact cap-height middle (`cap_mid`).
        // - Mixed-case: `[cap_mid, x_mid]` optical band (centered anywhere from
        //   cap-height middle to x-height middle reads centered to the eye).
        let (band_top, band_bot, anchor_label) = if text.all_caps {
            (text.cap_mid, text.cap_mid, "cap-height middle")
        } else {
            (
                text.cap_mid.min(text.x_mid),
                text.cap_mid.max(text.x_mid),
                "optical text centre",
            )
        };

        let (delta, target_y) = if icon_cy < band_top {
            (icon_cy - band_top, band_top)
        } else if icon_cy > band_bot {
            (icon_cy - band_bot, band_bot)
        } else {
            (0.0, icon_cy)
        };
        let abs_delta = delta.abs();
        if !(MIN_ICON_DELTA..=MAX_ICON_DELTA).contains(&abs_delta) {
            continue;
        }

        group_idx += 1;
        let direction = if delta > 0.0 { "up" } else { "down" };
        let pxv = r1(abs_delta);
        let icon_sel = selector_of(dom, icon.el);
        let text_sel = selector_of(dom, text.el);
        let common_sel = selector_of(dom, common_el);

        let u = icon.ink_rect.union(text.line0);
        let crop_l = (u.l - 16.0).max(0.0);
        let crop_t = (u.t - 20.0).max(0.0);
        let crop_r = (u.r + 16.0).min(doc_w.max(u.r + 16.0));
        let crop_b = (u.b + 20.0).min(doc_h.max(u.b + 20.0));
        let crop_box = DocBox {
            l: crop_l,
            t: crop_t,
            r: crop_r.max(crop_l + 60.0),
            b: crop_b.max(crop_t + 36.0),
        };

        let cap_band = DocBox {
            l: text.line0.l,
            t: text.cap_top,
            r: text.line0.r,
            b: text.baseline,
        };
        let seam_x = if icon.ink_rect.r <= text.line0.l {
            (icon.ink_rect.r + text.line0.l) / 2.0
        } else {
            (text.line0.r + icon.ink_rect.l) / 2.0
        };
        let marks = vec![
            Mark::Box { rect: icon.ink_rect.doc(), role: MarkRole::Subject },
            Mark::Box { rect: cap_band.doc(), role: MarkRole::Anchor },
            Mark::Line {
                x1: r2(crop_box.l),
                y1: r2(target_y),
                x2: r2(crop_box.r),
                y2: r2(target_y),
                role: MarkRole::Anchor,
            },
            Mark::Line {
                x1: r2(crop_box.l),
                y1: r2(icon_cy),
                x2: r2(crop_box.r),
                y2: r2(icon_cy),
                role: MarkRole::Subject,
            },
            Mark::Line {
                x1: r2(seam_x),
                y1: r2(icon_cy.min(target_y)),
                x2: r2(seam_x),
                y2: r2(icon_cy.max(target_y)),
                role: MarkRole::Delta,
            },
            Mark::Label {
                x: r2((seam_x + 6.0).min(crop_box.r - 72.0).max(crop_box.l + 4.0)),
                y: r2((icon_cy.min(target_y) - 18.0).clamp(crop_box.t + 2.0, (crop_box.b - 20.0).max(crop_box.t + 2.0))),
                text: format!("{pxv}px {direction}"),
                role: MarkRole::Delta,
            },
        ];

        let icon_label = if icon.how == "glyph ink" {
            "icon".into()
        } else {
            label_of(dom, icon.el)
        };
        let why = format!(
            "icon ({}) sits {}px {} {anchor_label} of adjacent label ({}px gap, inside {common_sel})",
            icon.how,
            pxv,
            if delta > 0.0 { "below" } else { "above" },
            r1(hgap)
        );

        let shared_el = icon.el == text.el;
        let summary = if shared_el {
            format!(
                "Leading glyph inside {icon_sel} sits {pxv}px {} the {anchor_label} of its label (wrap the glyph to nudge it {pxv}px {direction}).",
                if delta > 0.0 { "below" } else { "above" }
            )
        } else {
            format!(
                "Move {icon_sel} {pxv}px {direction} so its painted ink meets the {anchor_label} of {text_sel}."
            )
        };
        let fix = if shared_el {
            None
        } else {
            Some(Fix {
                selector: icon_sel.clone(),
                px: pxv,
                direction: direction.into(),
            })
        };

        findings.push(InstrumentFinding {
            instrument: "optical".into(),
            check: "optical.icon-text".into(),
            severity: if abs_delta >= 2.0 { Severity::Warn } else { Severity::Info },
            summary,
            group: format!("it{group_idx}"),
            subject: Subject {
                selector: icon_sel,
                label: icon_label,
                kind: "media".into(),
                rect: icon.ink_rect.doc(),
                at: Some(r2(icon_cy)),
                measured_by: format!("{} centre", icon.how),
            },
            anchor: Some(Subject {
                selector: text_sel,
                label: label_of(dom, text.el),
                kind: "text".into(),
                rect: cap_band.doc(),
                at: Some(r2(target_y)),
                measured_by: anchor_label.into(),
            }),
            measure: Measure {
                value: r2(delta),
                unit: "px".into(),
                window: Some([MIN_ICON_DELTA, MAX_ICON_DELTA]),
            },
            fix,
            why,
            crop: Crop {
                rect: crop_box.doc(),
                scale: crop_scale(crop_box.w()),
            },
            marks,
        });
    }

    (findings, icons.len() + texts.len(), pairs_compared)
}

pub fn measure(dom: &dyn Dom, target: Target, options: &Options) -> Result<Measurement, String> {
    let elements = collect_scoped_elements(dom, options.selector.as_deref())?;
    let sx = dom.scroll_x();
    let sy = dom.scroll_y();
    let doc_w = target.document.w.max(dom.inner_width());
    let doc_h = target.document.h.max(dom.inner_height());

    let (nr_findings, nr_considered, nr_pairs) =
        nested_radius_pass(dom, &elements, sx, sy, doc_w, doc_h);
    let (it_findings, it_considered, it_pairs) =
        icon_text_pass(dom, &elements, sx, sy, doc_w, doc_h);

    let mut findings = Vec::with_capacity(nr_findings.len() + it_findings.len());
    findings.extend(nr_findings);
    findings.extend(it_findings);

    let findings_per_check = CHECKS
        .iter()
        .map(|c| (c.to_string(), findings.iter().filter(|f| f.check == *c).count()))
        .collect();

    Ok(Measurement {
        schema: SCHEMA,
        instrument: "optical".into(),
        target,
        device_pixel_ratio: dom.device_pixel_ratio().unwrap_or(1.0).max(1.0),
        findings,
        stats: Stats {
            considered: vec![
                ("nested-surface".into(), nr_considered),
                ("icon-text-element".into(), it_considered),
            ],
            pairs_compared: nr_pairs + it_pairs,
            findings_per_check,
            extra: Vec::new(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::dom::{DrawnBounds, GlyphEdges};
    use crate::browser::fake_dom::FakeDom;
    use crate::instruments::Size;

    fn test_target() -> Target {
        Target {
            url: "http://optical.test/".into(),
            viewport: Size { w: 1280.0, h: 900.0 },
            document: Size { w: 1280.0, h: 900.0 },
        }
    }

    #[test]
    fn nested_radius_flags_non_concentric_and_skips_concentric() {
        let mut d = FakeDom::new();
        let (_, body) = d.with_page();
        d.set_style(body, "backgroundColor", "rgb(255, 255, 255)");

        // Should flag: 16px outer, 8px inset, 16px inner -> expected 8px
        let outer = d.add(Some(body), "div");
        d.set_rect(outer, 40.0, 40.0, 320.0, 140.0);
        d.set_style(outer, "backgroundColor", "rgb(226, 232, 240)");
        d.set_style(outer, "borderRadius", "16px");
        let inner = d.add(Some(outer), "div");
        d.set_rect(inner, 48.0, 48.0, 304.0, 124.0);
        d.set_style(inner, "backgroundColor", "rgb(15, 23, 42)");
        d.set_style(inner, "borderRadius", "16px");

        // Should pass: 16px outer, 8px inset, 8px inner (concentric)
        let ok_outer = d.add(Some(body), "div");
        d.set_rect(ok_outer, 40.0, 220.0, 320.0, 140.0);
        d.set_style(ok_outer, "backgroundColor", "rgb(226, 232, 240)");
        d.set_style(ok_outer, "borderRadius", "16px");
        let ok_inner = d.add(Some(ok_outer), "div");
        d.set_rect(ok_inner, 48.0, 228.0, 304.0, 124.0);
        d.set_style(ok_inner, "backgroundColor", "rgb(15, 23, 42)");
        d.set_style(ok_inner, "borderRadius", "8px");

        let m = measure(&d, test_target(), &Options::default()).unwrap();
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "optical.nested-radius");
        let fix = m.findings[0].fix.as_ref().unwrap();
        assert_eq!(fix.direction, "radius");
        assert!((fix.px - 8.0).abs() <= 0.1);
    }

    #[test]
    fn icon_text_flags_ink_offset_and_skips_aligned_or_multiline_centered() {
        let mut d = FakeDom::new();
        let (_, body) = d.with_page();

        // Flag: box-aligned 24x24 SVG whose painted ink sits 3px below ALL-CAPS cap-mid (y=60)
        let row1 = d.add(Some(body), "div");
        d.set_rect(row1, 40.0, 40.0, 200.0, 40.0);
        let svg1 = d.add(Some(row1), "svg");
        d.set_rect(svg1, 48.0, 48.0, 24.0, 24.0);
        d.el_mut(svg1).drawn_bounds = Some(DrawnBounds {
            rect: Rect::from_xywh(54.0, 57.0, 12.0, 12.0), // ink cy = 63.0
            how: "drawn bbox".into(),
        });
        let span1 = d.add(Some(row1), "span");
        d.set_rect(span1, 80.0, 48.0, 72.0, 24.0);
        d.add_text(span1, "DEPLOY");
        d.el_mut(span1).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(80.0, 52.0, 72.0, 16.0)],
            first: None,
            first_letter: None,
            last: None,
            baseline: 65.0,
            cap_height: 10.0, // cap_mid = 60.0 -> icon is 3.0px low -> move up 3px
            x_height: 7.0,
            font_size: 14.0,
        });

        // Pass: mixed-case label where icon sits cleanly between cap_mid (160.0) and x_mid (161.5)
        let row2 = d.add(Some(body), "div");
        d.set_rect(row2, 40.0, 140.0, 200.0, 40.0);
        let svg2 = d.add(Some(row2), "svg");
        d.set_rect(svg2, 48.0, 148.0, 24.0, 24.0);
        d.el_mut(svg2).drawn_bounds = Some(DrawnBounds {
            rect: Rect::from_xywh(54.0, 155.0, 12.0, 12.0), // ink cy = 161.0 (inside [160.0, 161.5])
            how: "drawn bbox".into(),
        });
        let span2 = d.add(Some(row2), "span");
        d.set_rect(span2, 80.0, 148.0, 72.0, 24.0);
        d.add_text(span2, "Deploy");
        d.el_mut(span2).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(80.0, 152.0, 72.0, 16.0)],
            first: None,
            first_letter: None,
            last: None,
            baseline: 165.0,
            cap_height: 10.0,
            x_height: 7.0,
            font_size: 14.0,
        });

        let m = measure(&d, test_target(), &Options::default()).unwrap();
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "optical.icon-text");
        let fix = m.findings[0].fix.as_ref().unwrap();
        assert_eq!(fix.direction, "up");
        assert!((fix.px - 3.0).abs() <= 0.1);
    }

    #[test]
    fn secret_field_values_never_leak_in_optical_findings() {
        let mut d = FakeDom::new();
        let (_, body) = d.with_page();
        d.set_style(body, "backgroundColor", "rgb(255, 255, 255)");

        let outer = d.add(Some(body), "div");
        d.set_rect(outer, 40.0, 40.0, 320.0, 120.0);
        d.set_style(outer, "backgroundColor", "rgb(226, 232, 240)");
        d.set_style(outer, "borderRadius", "16px");
        let secret = d.add(Some(outer), "input");
        d.set_rect(secret, 48.0, 48.0, 304.0, 104.0);
        d.set_style(secret, "backgroundColor", "rgb(15, 23, 42)");
        d.set_style(secret, "borderRadius", "16px");
        d.set_attr(secret, "type", "password");
        d.set_attr(secret, "id", "secret-id-99");
        d.set_attr(secret, "aria-label", "hunter2-secret");
        d.add_text(secret, "pa55word-val");

        let m = measure(&d, test_target(), &Options::default()).unwrap();
        assert_eq!(m.findings.len(), 1);
        let json = serde_json::to_string(&m).unwrap();
        for tok in ["secret-id-99", "hunter2-secret", "pa55word-val"] {
            assert!(!json.contains(tok), "leaked {tok} in {json}");
        }
    }

    #[test]
    fn skips_overflow_clipped_sparklines_and_cross_control_pairs() {
        let mut d = FakeDom::new();
        let (_, body) = d.with_page();

        // 1. Wide 24x10 sparkline SVG beside "-2%" -> aspect 2.4 -> must skip
        let spark_row = d.add(Some(body), "div");
        d.set_rect(spark_row, 40.0, 40.0, 120.0, 24.0);
        let spark = d.add(Some(spark_row), "svg");
        d.set_rect(spark, 44.0, 46.0, 24.0, 10.0);
        d.el_mut(spark).drawn_bounds = Some(DrawnBounds {
            rect: Rect::from_xywh(44.0, 50.0, 24.0, 6.0),
            how: "drawn bbox".into(),
        });
        let pct = d.add(Some(spark_row), "span");
        d.set_rect(pct, 72.0, 44.0, 32.0, 16.0);
        d.add_text(pct, "-2%");
        d.el_mut(pct).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(72.0, 44.0, 32.0, 16.0)],
            first: None,
            first_letter: None,
            last: None,
            baseline: 56.0,
            cap_height: 10.0,
            x_height: 7.0,
            font_size: 14.0,
        });

        // 2. Icon inside <label> next to sibling <div> text -> crosses <label> boundary -> must skip
        let bar = d.add(Some(body), "div");
        d.set_rect(bar, 40.0, 100.0, 300.0, 40.0);
        let lbl = d.add(Some(bar), "label");
        d.set_rect(lbl, 44.0, 108.0, 24.0, 24.0);
        let search_ico = d.add(Some(lbl), "svg");
        d.set_rect(search_ico, 48.0, 110.0, 16.0, 16.0);
        d.el_mut(search_ico).drawn_bounds = Some(DrawnBounds {
            rect: Rect::from_xywh(48.0, 110.0, 16.0, 16.0),
            how: "drawn bbox".into(),
        });
        let other = d.add(Some(bar), "div");
        d.set_rect(other, 78.0, 108.0, 80.0, 24.0);
        let other_txt = d.add(Some(other), "span");
        d.set_rect(other_txt, 78.0, 112.0, 80.0, 16.0);
        d.add_text(other_txt, "PROD");
        d.el_mut(other_txt).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(78.0, 112.0, 80.0, 16.0)],
            first: None,
            first_letter: None,
            last: None,
            baseline: 127.0,
            cap_height: 10.0,
            x_height: 7.0,
            font_size: 14.0,
        });

        // 3. Scrolled-out row below overflow:auto scroll container -> must skip
        let scroll = d.add(Some(body), "div");
        d.set_rect(scroll, 40.0, 180.0, 240.0, 60.0);
        d.set_style(scroll, "overflowY", "auto");
        let hidden_row = d.add(Some(scroll), "div");
        d.set_rect(hidden_row, 40.0, 320.0, 200.0, 32.0);
        let hidden_ico = d.add(Some(hidden_row), "svg");
        d.set_rect(hidden_ico, 48.0, 324.0, 16.0, 16.0);
        d.el_mut(hidden_ico).drawn_bounds = Some(DrawnBounds {
            rect: Rect::from_xywh(48.0, 328.0, 16.0, 12.0),
            how: "drawn bbox".into(),
        });
        let hidden_lbl = d.add(Some(hidden_row), "span");
        d.set_rect(hidden_lbl, 72.0, 324.0, 80.0, 16.0);
        d.add_text(hidden_lbl, "HIDDEN");
        d.el_mut(hidden_lbl).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(72.0, 324.0, 80.0, 16.0)],
            first: None,
            first_letter: None,
            last: None,
            baseline: 335.0,
            cap_height: 10.0,
            x_height: 7.0,
            font_size: 14.0,
        });

        let m = measure(&d, test_target(), &Options::default()).unwrap();
        assert!(m.findings.is_empty(), "expected 0 findings, got {:#?}", m.findings);
    }

    #[test]
    fn handles_scaled_elliptical_translucent_controls_and_same_element_glyphs() {
        let mut d = FakeDom::new();
        let (_, body) = d.with_page();
        d.set_style(body, "backgroundColor", "rgb(255, 255, 255)");

        // 1. Scaled ancestor (`transform: matrix(2, 0, 0, 2, 0, 0)`) -> skip
        let scaled = d.add(Some(body), "div");
        d.set_rect(scaled, 20.0, 20.0, 400.0, 200.0);
        d.set_style(scaled, "transform", "matrix(2, 0, 0, 2, 0, 0)");
        let s_out = d.add(Some(scaled), "div");
        d.set_rect(s_out, 20.0, 20.0, 320.0, 140.0);
        d.set_style(s_out, "backgroundColor", "rgb(226, 232, 240)");
        d.set_style(s_out, "borderRadius", "28px");
        let s_in = d.add(Some(s_out), "div");
        d.set_rect(s_in, 36.0, 36.0, 288.0, 108.0);
        d.set_style(s_in, "backgroundColor", "rgb(15, 23, 42)");
        d.set_style(s_in, "borderRadius", "20px");

        // 2. Elliptical percentage radius on non-square box (`10%` on 320x120) -> skip
        let e_out = d.add(Some(body), "div");
        d.set_rect(e_out, 20.0, 240.0, 320.0, 120.0);
        d.set_style(e_out, "backgroundColor", "rgb(226, 232, 240)");
        d.set_style(e_out, "borderRadius", "10%");
        let e_in = d.add(Some(e_out), "div");
        d.set_rect(e_in, 28.0, 248.0, 304.0, 104.0);
        d.set_style(e_in, "backgroundColor", "rgb(15, 23, 42)");
        d.set_style(e_in, "borderRadius", "10%");

        // 3. Translucent dark scrim `rgba(0,0,0,0.5)` over white -> effective gray `rgb(128,128,128)`,
        //    so a `rgb(128,128,128)` outer container is invisible against the scrim -> skip
        let scrim = d.add(Some(body), "div");
        d.set_rect(scrim, 20.0, 380.0, 360.0, 160.0);
        d.set_style(scrim, "backgroundColor", "rgba(0, 0, 0, 0.5)");
        let t_out = d.add(Some(scrim), "div");
        d.set_rect(t_out, 40.0, 400.0, 320.0, 120.0);
        d.set_style(t_out, "backgroundColor", "rgb(128, 128, 128)");
        d.set_style(t_out, "borderRadius", "16px");
        let t_in = d.add(Some(t_out), "div");
        d.set_rect(t_in, 48.0, 408.0, 304.0, 104.0);
        d.set_style(t_in, "backgroundColor", "rgb(15, 23, 42)");
        d.set_style(t_in, "borderRadius", "16px");

        // 4. Standalone SVG next to a separate `<button>Save</button>` -> must NOT pair
        let toolbar = d.add(Some(body), "div");
        d.set_rect(toolbar, 20.0, 560.0, 240.0, 40.0);
        let lone_ico = d.add(Some(toolbar), "svg");
        d.set_rect(lone_ico, 24.0, 568.0, 16.0, 16.0);
        d.el_mut(lone_ico).drawn_bounds = Some(DrawnBounds {
            rect: Rect::from_xywh(24.0, 568.0, 16.0, 16.0),
            how: "drawn bbox".into(),
        });
        let sep_btn = d.add(Some(toolbar), "button");
        d.set_rect(sep_btn, 48.0, 568.0, 72.0, 24.0);
        d.set_style(sep_btn, "backgroundColor", "rgb(29, 78, 216)");
        d.add_text(sep_btn, "SAVE");
        d.el_mut(sep_btn).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(56.0, 574.0, 56.0, 16.0)],
            first: None,
            first_letter: None,
            last: None,
            baseline: 584.0,
            cap_height: 10.0,
            x_height: 7.0,
            font_size: 14.0,
        });

        // 5. Same-element leading geometric glyph (`■ CRITICAL`) -> reports finding with `fix: None`
        let badge = d.add(Some(body), "span");
        d.set_rect(badge, 20.0, 640.0, 110.0, 24.0);
        d.add_text(badge, "■ CRITICAL");
        d.el_mut(badge).drawn_bounds = Some(DrawnBounds {
            rect: Rect::from_xywh(24.0, 650.0, 8.0, 8.0), // ink cy = 654.0 (3px below cap_mid 651.0)
            how: "glyph ink".into(),
        });
        d.el_mut(badge).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(36.0, 644.0, 72.0, 16.0)],
            first: None,
            first_letter: None,
            last: None,
            baseline: 656.0,
            cap_height: 10.0, // cap_mid = 651.0
            x_height: 7.0,
            font_size: 12.0,
        });

        let m = measure(&d, test_target(), &Options::default()).unwrap();
        assert_eq!(m.findings.len(), 1, "only same-element badge should report: {:#?}", m.findings);
        assert_eq!(m.findings[0].check, "optical.icon-text");
        assert!(m.findings[0].fix.is_none(), "same-element glyph must omit move fix: {:#?}", m.findings[0]);
        assert!(m.findings[0].summary.contains("wrap the glyph"), "{}", m.findings[0].summary);
    }
}
