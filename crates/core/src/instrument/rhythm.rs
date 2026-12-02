//! `rhythm`: vertical spacing rhythm. Measures vertical gaps between stacked
//! normal-flow blocks against the page's own spacing scale (`DESIGN.md`
//! `spacing:` tokens when present, otherwise inferred from the page's dominant
//! vertical gaps) and checks peer-stack consistency and vertical proximity.
//!
//! Each finding returns the exact shared [`Measurement`] / [`InstrumentFinding`]
//! / [`Mark`] schema as `align`, naming the element to move, how many px up or
//! down, the anchor block above it, and why the gap is off.
//!
//! Scope boundary (REN-2635): `rhythm` owns vertical spacing and vertical
//! proximity only — heading size collisions belong to a separate type-scale
//! check rather than spacing rhythm.

use std::collections::{BTreeMap, BTreeSet};

use crate::browser::dom::{tag_lower, Dom, ElId, ElStyle, Rect};
use crate::checks::measures::{is_screen_reader_only_text_style, SrOnlyMetrics};
use crate::instrument::align::{label_of, selector_of};
use crate::instrument::layout::{
    has_visible_border, has_visible_fill, has_visible_shadow, is_element_drawn, skip_subtree_tag,
    walk_elements,
};
use crate::instrument::Options;
use crate::instruments::{
    Crop, DocRect, Fix, InstrumentFinding, Mark, MarkRole, Measure, Measurement, Severity, Stats,
    Subject, Target, SCHEMA,
};

const CHECKS: &[&str] = &["rhythm.inconsistent", "rhythm.off-scale", "rhythm.proximity"];
const MIN_GAP_PX: f64 = 1.5;
const MAX_GAP_PX: f64 = 200.0;
const CROP_TARGET_PX: f64 = 720.0;

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum BlockKind {
    Heading,
    Painted,
    Text,
    Media,
    Box,
}

impl BlockKind {
    fn label(self) -> &'static str {
        match self {
            BlockKind::Heading | BlockKind::Text => "text",
            BlockKind::Media => "media",
            BlockKind::Painted | BlockKind::Box => "surface",
        }
    }
}

#[derive(Debug, Clone)]
struct Block {
    el: ElId,
    tag: String,
    kind: BlockKind,
    rect: DocRect,
    paints: bool,
}

#[derive(Debug, Clone)]
struct VGap {
    parent: ElId,
    a: Block,
    b: Block,
    gap: f64,
    from_section_padding: bool,
}

#[derive(Debug, Clone)]
struct Scale {
    source: String,
    from_design: bool,
    /// Sorted unique spacing stops in CSS px.
    stops: Vec<f64>,
    /// Base grid step (e.g. 8.0 or 4.0) when one governs the stops.
    base_unit: Option<f64>,
    /// Share of measured gaps fitting the scale (1.0 for explicit DESIGN.md).
    fit_ratio: f64,
}

impl Scale {
    /// Nearest scale stop to `gap` and signed delta `gap - target`.
    /// For gaps larger than `max(stops)` on an explicit `DESIGN.md` scale that
    /// only lists compact tokens (e.g. `4..16px`), falls back to multiples of
    /// `base_unit` so clean section breaks (`48px`, `64px`) never false-positive.
    fn nearest(&self, gap: f64) -> Option<f64> {
        if self.stops.is_empty() {
            return None;
        }
        let max_stop = *self.stops.last().unwrap_or(&0.0);
        if gap > max_stop + 2.0 {
            if let Some(u) = self.base_unit {
                let mult = (gap / u).round().max(1.0) * u;
                return Some(mult);
            }
            // No base unit and gap exceeds the explicit token list: abstain.
            return None;
        }
        let mut best = self.stops[0];
        let mut best_d = (gap - best).abs();
        for &s in &self.stops[1..] {
            let d = (gap - s).abs();
            if d < best_d {
                best = s;
                best_d = d;
            }
        }
        if let Some(u) = self.base_unit {
            let mult = (gap / u).round().max(1.0) * u;
            if mult >= 4.0 && (gap - mult).abs() + 0.25 < best_d && !self.from_design {
                best = mult;
            }
        }
        Some(best)
    }
}

// ── DESIGN.md spacing token parser ─────────────────────────────────────────

const NON_VERTICAL_KEYS: &[&str] = &[
    "page-max",
    "max-width",
    "max-content-width",
    "content-width",
    "measure",
    "rail",
    "sidebar",
    "column-gap",
    "col-gap",
    "col-",
    "indent",
    "masthead-height",
    "status-height",
    "bar",
];

fn eval_simple_len(raw: &str, root_fs: f64, vw: f64) -> Option<f64> {
    let s = raw.trim().trim_matches(['"', '\'']).trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    if let Some(inner) = lower.strip_prefix("clamp(").and_then(|x| x.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() == 3 {
            let lo = eval_simple_len(parts[0], root_fs, vw)?;
            let mid = eval_sum_len(parts[1], root_fs, vw)?;
            let hi = eval_simple_len(parts[2], root_fs, vw)?;
            return Some(mid.clamp(lo.min(hi), lo.max(hi)));
        }
        return None;
    }
    if let Some(inner) = lower.strip_prefix("min(").and_then(|x| x.strip_suffix(')')) {
        let vals: Option<Vec<f64>> = inner.split(',').map(|p| eval_sum_len(p, root_fs, vw)).collect();
        return vals?.into_iter().reduce(f64::min);
    }
    if let Some(inner) = lower.strip_prefix("max(").and_then(|x| x.strip_suffix(')')) {
        let vals: Option<Vec<f64>> = inner.split(',').map(|p| eval_sum_len(p, root_fs, vw)).collect();
        return vals?.into_iter().reduce(f64::max);
    }
    eval_sum_len(&lower, root_fs, vw)
}

fn eval_sum_len(s: &str, root_fs: f64, vw: f64) -> Option<f64> {
    let trimmed = s.trim();
    if trimmed.contains("var(") || trimmed.contains("calc(") || trimmed.contains('*') || trimmed.contains('/') {
        return None;
    }
    if trimmed.contains(" + ") {
        let mut total = 0.0;
        for part in trimmed.split(" + ") {
            total += eval_atom_len(part.trim(), root_fs, vw)?;
        }
        return Some(total);
    }
    eval_atom_len(trimmed, root_fs, vw)
}

fn eval_atom_len(s: &str, root_fs: f64, vw: f64) -> Option<f64> {
    if let Some(n) = s.strip_suffix("px") {
        let v = n.trim().parse::<f64>().ok()?;
        return v.is_finite().then_some(v);
    }
    if let Some(n) = s.strip_suffix("rem") {
        let v = n.trim().parse::<f64>().ok()?;
        return v.is_finite().then_some(v * root_fs);
    }
    if let Some(n) = s.strip_suffix("vw") {
        let v = n.trim().parse::<f64>().ok()?;
        return v.is_finite().then_some(v * vw / 100.0);
    }
    None
}

/// Extract vertical spacing stops (in CSS px) from a `DESIGN.md` frontmatter
/// `spacing:` map. Evaluates `px`, `rem`, `vw`, `clamp()`, `min()`, `max()`
/// against `root_fs` (usually 16px) and `viewport_w`, filtering out horizontal
/// measure/width tokens (`page-max`, `measure`, `rail`, `ch`, `> 200px`).
pub fn parse_design_spacing_tokens<'a>(
    entries: impl IntoIterator<Item = (&'a str, &'a str)>,
    root_fs: f64,
    viewport_w: f64,
) -> Vec<f64> {
    let mut vals: Vec<f64> = Vec::new();
    for (k, v) in entries {
        let kl = k.trim().to_ascii_lowercase();
        if NON_VERTICAL_KEYS.iter().any(|bad| kl == *bad || kl.starts_with(bad)) {
            continue;
        }
        if let Some(px) = eval_simple_len(v, root_fs, viewport_w) {
            if (2.0..=200.0).contains(&px) {
                let rounded = r1(px);
                if !vals.iter().any(|&e| (e - rounded).abs() < 0.4) {
                    vals.push(rounded);
                }
            }
        }
    }
    vals.sort_by(|a, b| a.total_cmp(b));
    vals
}

fn infer_base_unit(stops: &[f64]) -> Option<f64> {
    if stops.len() < 3 {
        return None;
    }
    for unit in [8.0, 4.0, 6.0, 5.0] {
        let fit = stops
            .iter()
            .filter(|&&s| {
                let m = (s / unit).round().max(1.0) * unit;
                (s - m).abs() <= 0.75
            })
            .count();
        if fit * 10 >= stops.len() * 8 {
            return Some(unit);
        }
    }
    None
}

fn build_scale(gaps: &[VGap], options: &Options) -> Option<Scale> {
    if options.spacing_scale.len() >= 3 {
        let mut stops = options.spacing_scale.clone();
        stops.sort_by(|a, b| a.total_cmp(b));
        stops.dedup_by(|a, b| (*a - *b).abs() < 0.4);
        let base_unit = infer_base_unit(&stops);
        let source = options
            .spacing_source
            .clone()
            .unwrap_or_else(|| "DESIGN.md".to_string());
        return Some(Scale {
            source,
            from_design: true,
            stops,
            base_unit,
            fit_ratio: 1.0,
        });
    }

    // Inferred page scale from vertical gaps in [4, 160]px.
    let eligible: Vec<&VGap> = gaps.iter().filter(|g| (4.0..=160.0).contains(&g.gap)).collect();
    if eligible.len() < 8 {
        return None;
    }

    // Cluster gaps by rounded integer px (merging ±1px neighbours into the heavier peak).
    let mut counts: BTreeMap<i32, (usize, BTreeSet<ElId>)> = BTreeMap::new();
    for g in &eligible {
        let k = g.gap.round() as i32;
        let e = counts.entry(k).or_insert_with(|| (0, BTreeSet::new()));
        e.0 += 1;
        e.1.insert(g.parent);
    }

    let mut modal_stops: Vec<f64> = counts
        .iter()
        .filter(|(_, (cnt, parents))| *cnt >= 3 && parents.len() >= 2)
        .map(|(&px, _)| px as f64)
        .collect();
    modal_stops.sort_by(|a, b| a.total_cmp(b));

    // Candidate base unit: pick the largest unit in [8, 4, 6, 5] that explains >= 70% of gaps.
    let mut best_unit: Option<(f64, f64)> = None;
    for unit in [8.0, 4.0, 6.0, 5.0] {
        let fit = eligible
            .iter()
            .filter(|g| {
                let m = (g.gap / unit).round().max(1.0) * unit;
                (g.gap - m).abs() <= 1.0
                    || modal_stops.iter().any(|&s| (g.gap - s).abs() <= 1.0)
            })
            .count();
        let ratio = fit as f64 / eligible.len() as f64;
        if ratio >= 0.70 {
            best_unit = Some((unit, ratio));
            break;
        }
    }

    if let Some((unit, ratio)) = best_unit {
        // Combine observed modal stops + base multiples within observed range.
        let max_g = eligible.iter().map(|g| g.gap).fold(0.0_f64, f64::max).min(160.0);
        let mut stops = modal_stops;
        let mut m = unit;
        while m <= max_g + unit {
            if !stops.iter().any(|&s| (s - m).abs() < 1.0) {
                stops.push(m);
            }
            m += unit;
        }
        stops.sort_by(|a, b| a.total_cmp(b));
        return Some(Scale {
            source: format!("inferred {}px scale", unit as i32),
            from_design: false,
            stops,
            base_unit: Some(unit),
            fit_ratio: ratio,
        });
    }

    // Fallback: purely modal stop vocabulary if >= 70% of gaps hit repeated modal stops.
    if modal_stops.len() >= 2 {
        let fit = eligible
            .iter()
            .filter(|g| modal_stops.iter().any(|&s| (g.gap - s).abs() <= 1.0))
            .count();
        let ratio = fit as f64 / eligible.len() as f64;
        if ratio >= 0.70 {
            return Some(Scale {
                source: "inferred page scale".to_string(),
                from_design: false,
                stops: modal_stops,
                base_unit: None,
                fit_ratio: ratio,
            });
        }
    }

    None
}

// ── DOM collection ─────────────────────────────────────────────────────────

fn is_heading_tag(tag: &str) -> bool {
    matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

fn has_skipped_ancestor(dom: &dyn Dom, mut el: ElId) -> bool {
    while let Some(p) = dom.parent(el) {
        let t = tag_lower(dom, p);
        if matches!(t.as_str(), "table" | "thead" | "tbody" | "tfoot" | "tr" | "pre" | "code" | "svg") {
            return true;
        }
        el = p;
    }
    false
}

fn font_size_px(dom: &dyn Dom, el: ElId) -> f64 {
    let raw = dom.style(el, "fontSize");
    raw.trim()
        .strip_suffix("px")
        .unwrap_or(raw.trim())
        .trim()
        .parse::<f64>()
        .unwrap_or(16.0)
}

fn font_weight_num(dom: &dyn Dom, el: ElId) -> f64 {
    let raw = dom.style(el, "fontWeight");
    let t = raw.trim().to_ascii_lowercase();
    match t.as_str() {
        "bold" | "bolder" => 700.0,
        "normal" | "lighter" | "" => 400.0,
        _ => t.parse::<f64>().unwrap_or(400.0),
    }
}

fn line_height_px(dom: &dyn Dom, el: ElId, fs: f64) -> f64 {
    let raw = dom.style(el, "lineHeight");
    let t = raw.trim().to_ascii_lowercase();
    if let Some(n) = t.strip_suffix("px") {
        if let Ok(v) = n.trim().parse::<f64>() {
            if v.is_finite() && v > 0.0 {
                return v;
            }
        }
    } else if let Ok(mult) = t.parse::<f64>() {
        if mult.is_finite() && mult > 0.0 {
            return mult * fs;
        }
    }
    fs * 1.2
}

/// Top or bottom vertical half-leading inside an unpainted text block's line box.
/// Painted/bordered blocks have hard visual edges (0px half-leading).
fn half_leading_px(dom: &dyn Dom, b: &Block) -> f64 {
    if b.paints || matches!(b.kind, BlockKind::Painted | BlockKind::Media) {
        return 0.0;
    }
    let fs = font_size_px(dom, b.el);
    let lh = line_height_px(dom, b.el, fs);
    ((lh - fs) / 2.0).clamp(0.0, 12.0)
}

fn contains_heading(dom: &dyn Dom, el: ElId, depth: usize) -> bool {
    if is_heading_tag(&tag_lower(dom, el)) {
        return true;
    }
    if depth == 0 {
        return false;
    }
    for kid in dom.children(el) {
        if contains_heading(dom, kid, depth - 1) {
            return true;
        }
    }
    false
}

/// Visual heading: semantic `h1`–`h6`, or a short single-line bold/larger `<p>`
/// directly introducing a normal body block below it (excluding full sentences
/// ending in `.` and excluding pairs where `below` is an uppercase micro-label).
fn is_visual_heading_over(dom: &dyn Dom, cand: &Block, below: &Block) -> bool {
    if cand.kind == BlockKind::Heading {
        return true;
    }
    if cand.paints || cand.kind != BlockKind::Text || cand.rect.h > 40.0 {
        return false;
    }
    if below.kind != BlockKind::Text || below.paints {
        return false;
    }
    let text = dom.text_content(cand.el);
    let trimmed = text.trim();
    let len = trimmed.chars().count();
    if !(3..=90).contains(&len) || trimmed.ends_with('.') {
        return false;
    }
    if dom.style(below.el, "textTransform").trim().eq_ignore_ascii_case("uppercase") {
        return false;
    }
    let cfs = font_size_px(dom, cand.el);
    let bfs = font_size_px(dom, below.el);
    if bfs < 13.0 {
        return false;
    }
    let cw = font_weight_num(dom, cand.el);
    let bw = font_weight_num(dom, below.el);
    (cw >= 600.0 && cw >= bw + 150.0) || cfs >= bfs * 1.15
}

fn contains_interactive(dom: &dyn Dom, el: ElId, depth: usize) -> bool {
    let t = tag_lower(dom, el);
    if matches!(t.as_str(), "a" | "button" | "input" | "select" | "textarea") {
        return true;
    }
    if depth == 0 {
        return false;
    }
    for kid in dom.children(el) {
        if contains_interactive(dom, kid, depth - 1) {
            return true;
        }
    }
    false
}

fn contains_button(dom: &dyn Dom, el: ElId, depth: usize) -> bool {
    let t = tag_lower(dom, el);
    if t == "button" || (t == "input" && matches!(dom.attr(el, "type").as_deref(), Some("submit" | "button"))) {
        return true;
    }
    if depth == 0 {
        return false;
    }
    for kid in dom.children(el) {
        if contains_button(dom, kid, depth - 1) {
            return true;
        }
    }
    false
}

fn shares_class_role(dom: &dyn Dom, a: ElId, b: ElId) -> bool {
    let ca = dom.attr(a, "class").unwrap_or_default();
    let cb = dom.attr(b, "class").unwrap_or_default();
    let ta: Vec<&str> = ca.split_whitespace().collect();
    let tb: Vec<&str> = cb.split_whitespace().collect();
    if ta.is_empty() && tb.is_empty() {
        return true;
    }
    if ta.is_empty() || tb.is_empty() {
        return false;
    }
    ta.iter().any(|c| tb.contains(c))
}

fn looks_like_connector(dom: &dyn Dom, el: ElId) -> bool {
    let text = dom.text_content(el);
    if text.chars().any(|c| matches!(c, '↓' | '↑' | '▼' | '▲' | '→' | '←' | '↔' | '⋮' | '|' | '+')) {
        return true;
    }
    dom.children(el).into_iter().any(|c| tag_lower(dom, c) == "svg")
}

/// Eyebrow / kicker (unpainted caption or compact painted badge/pill) directly
/// introducing a heading below it — belongs visually to that heading lockup,
/// not to an unrelated prior section.
fn is_eyebrow_for(dom: &dyn Dom, above: &Block, heading: &Block) -> bool {
    let afs = font_size_px(dom, above.el);
    let hfs = font_size_px(dom, heading.el);
    if !above.paints {
        return above.rect.h <= 30.0 && afs < hfs * 0.78;
    }
    above.rect.h <= 36.0 && afs < hfs * 0.55 && above.rect.w <= heading.rect.w * 0.75
}

fn is_sr_only(dom: &dyn Dom, el: ElId, r: Rect) -> bool {
    let style = ElStyle { dom, el };
    is_screen_reader_only_text_style(
        Some(&style),
        &SrOnlyMetrics {
            width: Some(r.width),
            client_width: Some(dom.client_width(el)),
            height: Some(r.height),
            client_height: Some(dom.client_height(el)),
        },
    )
}

fn doc_rect(r: Rect, sx: f64, sy: f64) -> DocRect {
    DocRect { x: r.left + sx, y: r.top + sy, w: r.width, h: r.height }
}

fn classify_block(dom: &dyn Dom, el: ElId, sx: f64, sy: f64) -> Option<Block> {
    let tag = tag_lower(dom, el);
    if skip_subtree_tag(&tag) || !is_element_drawn(dom, el) {
        return None;
    }
    let display = dom.style(el, "display");
    if display == "inline" || display == "contents" || display == "none" {
        return None;
    }
    let pos = dom.style(el, "position");
    if pos == "absolute" || pos == "fixed" {
        return None;
    }
    let r = dom.rect(el);
    if !r.all_finite() || r.width < 4.0 || r.height < 4.0 || is_sr_only(dom, el, r) {
        return None;
    }
    let dr = doc_rect(r, sx, sy);
    if dr.right() <= 1.0 || dr.bottom() <= 1.0 {
        return None;
    }
    let paints = has_visible_fill(dom, el) || has_visible_border(dom, el) || has_visible_shadow(dom, el);
    let kind = if is_heading_tag(&tag) {
        BlockKind::Heading
    } else if matches!(tag.as_str(), "img" | "svg" | "canvas" | "video" | "picture" | "iframe") {
        BlockKind::Media
    } else if paints {
        BlockKind::Painted
    } else if matches!(tag.as_str(), "p" | "blockquote" | "figcaption" | "label" | "dt" | "dd")
        || (dom.children(el).is_empty() && !dom.text_content(el).trim().is_empty())
    {
        BlockKind::Text
    } else {
        BlockKind::Box
    };
    Some(Block { el, tag, kind, rect: dr, paints })
}

fn first_visible_descendant(dom: &dyn Dom, parent: ElId, sx: f64, sy: f64) -> Option<Block> {
    let mut best: Option<Block> = None;
    for kid in dom.children(parent) {
        if let Some(b) = classify_block(dom, kid, sx, sy) {
            if best.as_ref().map_or(true, |cur| b.rect.y < cur.rect.y) {
                best = Some(b);
            }
        }
    }
    best
}

fn last_visible_descendant(dom: &dyn Dom, parent: ElId, sx: f64, sy: f64) -> Option<Block> {
    let mut best: Option<Block> = None;
    for kid in dom.children(parent) {
        if let Some(b) = classify_block(dom, kid, sx, sy) {
            if best.as_ref().map_or(true, |cur| b.rect.bottom() > cur.rect.bottom()) {
                best = Some(b);
            }
        }
    }
    best
}

fn horizontal_overlap_ok(a: &DocRect, b: &DocRect) -> bool {
    let ox = a.right().min(b.right()) - a.x.max(b.x);
    ox >= 4.0 && ox >= a.w.min(b.w) * 0.25
}

fn visible_stack_children(dom: &dyn Dom, parent: ElId, sx: f64, sy: f64) -> Vec<Block> {
    let mut kids: Vec<Block> = dom
        .children(parent)
        .into_iter()
        .filter_map(|c| classify_block(dom, c, sx, sy))
        .collect();
    kids.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y).then(a.rect.x.total_cmp(&b.rect.x)));
    kids
}

fn collect_gaps(
    dom: &dyn Dom,
    scope: Option<&[ElId]>,
    sx: f64,
    sy: f64,
) -> (Vec<VGap>, Vec<(ElId, Vec<Block>)>, usize) {
    let mut parents = Vec::new();
    if let Some(body) = dom.body().or_else(|| dom.document_element()) {
        parents.push(body);
    }
    parents.extend(walk_elements(dom));

    let in_scope = |el: ElId| -> bool {
        let Some(roots) = scope else { return true };
        let mut cur = Some(el);
        while let Some(c) = cur {
            if roots.contains(&c) {
                return true;
            }
            cur = dom.parent(c);
        }
        false
    };

    let mut gaps: Vec<VGap> = Vec::new();
    let mut stacks: Vec<(ElId, Vec<Block>)> = Vec::new();
    let mut considered_els: BTreeSet<ElId> = BTreeSet::new();

    for parent in parents {
        if !in_scope(parent) {
            continue;
        }
        let ptag = tag_lower(dom, parent);
        if matches!(ptag.as_str(), "table" | "thead" | "tbody" | "tfoot" | "tr" | "pre" | "code" | "svg" | "p" | "span")
            || has_skipped_ancestor(dom, parent)
        {
            continue;
        }
        let kids = visible_stack_children(dom, parent, sx, sy);
        if kids.len() < 2 {
            continue;
        }
        for k in &kids {
            considered_els.insert(k.el);
        }
        let mut parent_gaps: Vec<VGap> = Vec::new();
        for i in 0..kids.len() {
            let a = &kids[i];
            let mut best: Option<(f64, usize)> = None;
            for j in 0..kids.len() {
                if i == j {
                    continue;
                }
                let b = &kids[j];
                let vg = b.rect.y - a.rect.bottom();
                if vg < -1.0 || vg > MAX_GAP_PX {
                    continue;
                }
                if !horizontal_overlap_ok(&a.rect, &b.rect) {
                    continue;
                }
                if best.map_or(true, |(d, _)| vg < d) {
                    best = Some((vg, j));
                }
            }
            let Some((vg, j)) = best else { continue };
            let b = &kids[j];
            // If another sibling on the same horizontal row as `a` also sits
            // above `b` and extends lower than `a` (e.g. a wrapped multi-column
            // cell above a spanning sub-row), that taller sibling controls the
            // vertical gap to `b`, not `a`.
            let occluded_by_row_mate = kids.iter().enumerate().any(|(k, c)| {
                k != i
                    && k != j
                    && c.rect.y < a.rect.bottom() - 1.0
                    && c.rect.bottom() > a.rect.y + 1.0
                    && c.rect.bottom() > a.rect.bottom() + 1.0
                    && c.rect.bottom() <= b.rect.y + 1.0
                    && horizontal_overlap_ok(&c.rect, &b.rect)
            });
            if occluded_by_row_mate {
                continue;
            }
            if vg >= MIN_GAP_PX {
                parent_gaps.push(VGap {
                    parent,
                    a: a.clone(),
                    b: b.clone(),
                    gap: vg,
                    from_section_padding: false,
                });
            } else if vg.abs() <= 1.0 && !a.paints && !b.paints {
                // Adjacent unpainted padded bands (e.g. `<section>` with
                // vertical padding): measure visible whitespace between the
                // last content block of `a` and the first content block of `b`.
                if let (Some(inner_a), Some(inner_b)) =
                    (last_visible_descendant(dom, a.el, sx, sy), first_visible_descendant(dom, b.el, sx, sy))
                {
                    let eff = inner_b.rect.y - inner_a.rect.bottom();
                    if (4.0..=MAX_GAP_PX).contains(&eff) && horizontal_overlap_ok(&inner_a.rect, &inner_b.rect) {
                        parent_gaps.push(VGap {
                            parent,
                            a: inner_a,
                            b: inner_b,
                            gap: eff,
                            from_section_padding: true,
                        });
                    }
                }
            }
        }
        if !parent_gaps.is_empty() {
            gaps.extend(parent_gaps);
        }
        stacks.push((parent, kids));
    }

    (gaps, stacks, considered_els.len())
}

// ── Findings construction ──────────────────────────────────────────────────

struct Candidate {
    check: &'static str,
    group_key: String,
    subject: Block,
    anchor: Block,
    actual: f64,
    target: f64,
    window: [f64; 2],
    summary: String,
    why: String,
    label_text: String,
    /// When true, `Fix` shifts `subject` vertically by `delta` (`subject` is
    /// the lower block or interstitial centred between two blocks).
    fix_px: f64,
    fix_dir: &'static str,
    /// Optional second band (for `rhythm.proximity` showing both above & below gaps).
    guide_y: f64,
}

fn crop_for_gap(a: &DocRect, b: &DocRect, doc_w: f64, doc_h: f64) -> Crop {
    let u = a.union(b);
    let pad_x = 28.0;
    let pad_y = 24.0;
    let x = (u.x - pad_x).max(0.0);
    let y = (u.y - pad_y).max(0.0);
    let r = (u.right() + pad_x).min(doc_w.max(u.right() + pad_x));
    let bot = (u.bottom() + pad_y).min(doc_h.max(u.bottom() + pad_y));
    let w = (r - x).max(60.0);
    let h = (bot - y).max(60.0);
    let scale = (CROP_TARGET_PX / w).clamp(1.0, 4.0);
    Crop { rect: DocRect { x: r1(x), y: r1(y), w: r1(w), h: r1(h) }, scale: r2(scale) }
}

fn build_marks(c: &Candidate) -> Vec<Mark> {
    let a = c.anchor.rect;
    let b = c.subject.rect;
    let x0 = a.x.max(b.x);
    let x1 = a.right().min(b.right());
    let (band_x, band_w) = if x1 > x0 + 4.0 {
        (x0, x1 - x0)
    } else {
        (a.x.min(b.x), a.right().max(b.right()) - a.x.min(b.x))
    };
    let y0 = a.bottom().min(b.y);
    let y1 = a.bottom().max(b.y);
    let mid_x = band_x + band_w / 2.0;

    vec![
        Mark::Box { rect: a, role: MarkRole::Anchor },
        Mark::Box { rect: b, role: MarkRole::Subject },
        Mark::Box {
            rect: DocRect { x: r1(band_x), y: r1(y0), w: r1(band_w.max(2.0)), h: r1((y1 - y0).max(1.0)) },
            role: MarkRole::Delta,
        },
        Mark::Line { x1: r1(mid_x), y1: r1(y0), x2: r1(mid_x), y2: r1(y1), role: MarkRole::Delta },
        Mark::Line {
            x1: r1(band_x),
            y1: r1(c.guide_y),
            x2: r1(band_x + band_w),
            y2: r1(c.guide_y),
            role: MarkRole::Guide,
        },
        Mark::Label {
            x: r1(band_x + 4.0),
            y: r1((y0 + y1) / 2.0 - 8.0),
            text: c.label_text.clone(),
            role: MarkRole::Delta,
        },
    ]
}

fn modal_cluster(vals: &[f64]) -> Option<(f64, usize)> {
    if vals.is_empty() {
        return None;
    }
    let mut best_val = vals[0];
    let mut best_cnt = 0usize;
    for &v in vals {
        let cluster: Vec<f64> = vals.iter().copied().filter(|&x| (x - v).abs() <= 1.0).collect();
        if cluster.len() > best_cnt || (cluster.len() == best_cnt && v < best_val) {
            best_cnt = cluster.len();
            best_val = cluster.iter().sum::<f64>() / cluster.len() as f64;
        }
    }
    Some((r1(best_val), best_cnt))
}

// ── Public entry point ─────────────────────────────────────────────────────

pub fn measure(dom: &dyn Dom, target: Target, options: &Options) -> Result<Measurement, String> {
    let scope = match &options.selector {
        Some(s) => {
            let els = dom
                .query_all(None, s)
                .map_err(|e| format!("invalid selector {s:?}: {e:?}"))?;
            if els.is_empty() {
                return Err(format!("selector {s:?} matched no elements"));
            }
            Some(els)
        }
        None => None,
    };

    let sx = dom.scroll_x();
    let sy = dom.scroll_y();
    let (gaps, stacks, considered_count) = collect_gaps(dom, scope.as_deref(), sx, sy);
    let scale = build_scale(&gaps, options);

    let mut candidates: Vec<Candidate> = Vec::new();
    let mut flagged_pairs: BTreeSet<(ElId, ElId)> = BTreeSet::new();

    // 1. `rhythm.inconsistent` (intra-stack outliers)
    let mut by_parent: BTreeMap<ElId, Vec<&VGap>> = BTreeMap::new();
    for g in &gaps {
        by_parent.entry(g.parent).or_default().push(g);
    }

    for (&parent, pgaps) in &by_parent {
        // Group gaps by comparable sibling pair tag + kind so heterogeneous
        // transitions (e.g. overview table -> first API card) are not mixed
        // with homogeneous repeating siblings.
        let mut by_sig: BTreeMap<(String, String, BlockKind, BlockKind, bool), Vec<&VGap>> = BTreeMap::new();
        for &g in pgaps {
            by_sig
                .entry((g.a.tag.clone(), g.b.tag.clone(), g.a.kind, g.b.kind, g.from_section_padding))
                .or_default()
                .push(g);
        }
        for ((ta, tb, ka, kb, is_pad), list) in by_sig {
            if list.len() < 3 {
                continue;
            }
            // Don't treat alternating heading/body pairs as a uniform stack.
            if ka == BlockKind::Heading || kb == BlockKind::Heading {
                continue;
            }
            let vals: Vec<f64> = list.iter().map(|g| g.gap).collect();
            let Some((modal, mcnt)) = modal_cluster(&vals) else { continue };
            let total = vals.len();
            // Micro-tight gaps (< 6px) inside compact metric tiles or inline
            // stacks routinely step 2px -> 4px between distinct child roles.
            if modal < 6.0 || mcnt < 2 || (mcnt as f64 / total as f64) < 0.55 {
                continue;
            }
            // Check whether the modal siblings share a CSS class role; if so,
            // a transition between two elements with disjoint classes (e.g.
            // hero intro -> bordered callout widget) is a heterogeneous break.
            let modal_same_class = list
                .iter()
                .filter(|g| (g.gap - modal).abs() <= 1.0)
                .filter(|g| shares_class_role(dom, g.a.el, g.b.el))
                .count();
            let modal_is_homogeneous = modal_same_class * 2 >= mcnt;
            let min_drift = (0.20 * modal).max(4.0);
            let max_drift = (0.65 * modal).max(24.0);
            let p_sel = selector_of(dom, parent);
            let last_idx = list.len().saturating_sub(1);
            for (idx, g) in list.into_iter().enumerate() {
                if g.gap < 4.0 {
                    continue;
                }
                let ratio = g.gap / modal.max(1.0);
                // Outside [0.55, 1.65], the gap is a different hierarchy tier
                // (e.g. tight 2px leaf items vs 10px parent groups, or 2.5x
                // intentional group break), not accidental spacing drift.
                if !(0.55..=1.65).contains(&ratio) {
                    continue;
                }
                let diff = g.gap - modal;
                let ad = diff.abs();
                if ad < min_drift || ad > max_drift {
                    continue;
                }
                if modal_is_homogeneous && !shares_class_role(dom, g.a.el, g.b.el) {
                    continue;
                }
                // Extra breathing room before a trailing action/submit footer
                // row (e.g. a form submit bar below stacked fields) is intentional.
                if idx == last_idx
                    && diff > 0.0
                    && contains_button(dom, g.b.el, 3)
                    && !contains_button(dom, g.a.el, 3)
                {
                    continue;
                }
                let h_ratio = g.a.rect.h.max(g.b.rect.h) / g.a.rect.h.min(g.b.rect.h).max(1.0);
                if h_ratio > 2.5 && (g.a.tag != g.b.tag || g.a.tag == "li") {
                    continue;
                }
                if !flagged_pairs.insert((g.a.el, g.b.el)) {
                    continue;
                }
                let dir = if diff > 0.0 { "up" } else { "down" };
                let s_sel = selector_of(dom, g.b.el);
                let kind_word = if is_pad { "section padding gap" } else { "vertical gap" };
                candidates.push(Candidate {
                    check: "rhythm.inconsistent",
                    group_key: format!("inconsistent:{:?}:{ta}:{tb}:{:?}:{:?}", parent, ka, kb),
                    subject: g.b.clone(),
                    anchor: g.a.clone(),
                    actual: g.gap,
                    target: modal,
                    window: [min_drift, max_drift],
                    summary: format!(
                        "Move {s_sel} {}px {dir} so its {kind_word} is {}px (matching {} sibling gaps in {p_sel}).",
                        r1(ad),
                        r1(modal),
                        mcnt
                    ),
                    why: format!(
                        "gap is {}px vs {}px modal rhythm across {} of {} stacked siblings in {p_sel}",
                        r1(g.gap),
                        r1(modal),
                        mcnt,
                        total
                    ),
                    label_text: format!("{}px to {}px", r1(g.gap), r1(modal)),
                    fix_px: r1(ad),
                    fix_dir: dir,
                    guide_y: g.a.rect.bottom() + modal,
                });
            }
        }
    }

    // 2. `rhythm.inconsistent` (cross-peer container slot drift, e.g. cards in a row)
    for (parent, kids) in &stacks {
        if kids.len() < 3 {
            continue;
        }
        // Only compare horizontal peer containers (cards/columns laid out side
        // by side in a row or grid, NOT vertically stacked document sections).
        let peer_stacks: Vec<(&Block, Vec<&VGap>)> = kids
            .iter()
            .filter_map(|k| {
                let pg = by_parent.get(&k.el)?;
                if pg.is_empty() {
                    return None;
                }
                Some((k, pg.clone()))
            })
            .collect();
        if peer_stacks.len() < 3 {
            continue;
        }
        let has_horizontal_peers = peer_stacks.iter().enumerate().any(|(i, (a, _))| {
            peer_stacks.iter().skip(i + 1).any(|(b, _)| {
                (a.rect.y - b.rect.y).abs() <= 16.0
                    && (a.rect.x - b.rect.x).abs() >= 20.0
                    && a.tag == b.tag
                    && (a.rect.w.min(b.rect.w) / a.rect.w.max(b.rect.w).max(1.0)) >= 0.75
            })
        });
        if !has_horizontal_peers {
            continue;
        }
        let max_slots = peer_stacks.iter().map(|(_, v)| v.len()).max().unwrap_or(0).min(4);
        let p_sel = selector_of(dom, *parent);
        for slot in 0..max_slots {
            // Collect peers that share the same structural tag/kind transition at `slot`.
            let mut by_slot_sig: BTreeMap<(String, String), Vec<&VGap>> = BTreeMap::new();
            for (_, pg) in &peer_stacks {
                if let Some(&g) = pg.get(slot) {
                    by_slot_sig.entry((g.a.tag.clone(), g.b.tag.clone())).or_default().push(g);
                }
            }
            for ((ta, tb), slot_gaps) in by_slot_sig {
                if slot_gaps.len() < 3 {
                    continue;
                }
                let vals: Vec<f64> = slot_gaps.iter().map(|g| g.gap).collect();
                let Some((modal, mcnt)) = modal_cluster(&vals) else { continue };
                if modal < 6.0 || mcnt < 2 || (mcnt as f64 / vals.len() as f64) < 0.60 {
                    continue;
                }
                let min_drift = (0.20 * modal).max(4.0);
                let max_drift = (0.55 * modal).max(20.0);
                for g in slot_gaps {
                    let diff = g.gap - modal;
                    let ad = diff.abs();
                    if ad < min_drift || ad > max_drift {
                        continue;
                    }
                    if !flagged_pairs.insert((g.a.el, g.b.el)) {
                        continue;
                    }
                    let dir = if diff > 0.0 { "up" } else { "down" };
                    let s_sel = selector_of(dom, g.b.el);
                    candidates.push(Candidate {
                        check: "rhythm.inconsistent",
                        group_key: format!("peer-slot:{:?}:{slot}:{ta}:{tb}", parent),
                        subject: g.b.clone(),
                        anchor: g.a.clone(),
                        actual: g.gap,
                        target: modal,
                        window: [min_drift, max_drift],
                        summary: format!(
                            "Move {s_sel} {}px {dir} so its <{ta}>-to-<{tb}> gap matches peer cards ({}px).",
                            r1(ad),
                            r1(modal)
                        ),
                        why: format!(
                            "peer slot gap is {}px vs {}px across {} of {} sibling containers in {p_sel}",
                            r1(g.gap),
                            r1(modal),
                            mcnt,
                            vals.len()
                        ),
                        label_text: format!("{}px to {}px", r1(g.gap), r1(modal)),
                        fix_px: r1(ad),
                        fix_dir: dir,
                        guide_y: g.a.rect.bottom() + modal,
                    });
                }
            }
        }
    }

    // 3. `rhythm.proximity` (lopsided interstitial connectors & equidistant headings)
    // Flatten transparent single-column unpainted wrappers (`div`s grouping a
    // card+connector or a heading+paragraph) into a local visual flow sequence.
    let mut check_proximity_triplet = |parent: ElId, a: &Block, mid: &Block, b: &Block| {
        if !horizontal_overlap_ok(&a.rect, &mid.rect) || !horizontal_overlap_ok(&mid.rect, &b.rect) {
            return;
        }
        let above = mid.rect.y - a.rect.bottom();
        let below = b.rect.y - mid.rect.bottom();
        if above < 0.0 || below < 0.0 {
            return;
        }
        let p_sel = selector_of(dom, parent);

        // Form A: compact unpainted interstitial connector between two peer painted/bordered cards.
        // Never detach form `<label>`s, interactive action bars, or headings.
        let ab_h_ratio = a.rect.h.max(b.rect.h) / a.rect.h.min(b.rect.h).max(1.0);
        if a.paints
            && b.paints
            && a.tag == b.tag
            && !matches!(b.tag.as_str(), "input" | "select" | "textarea")
            && !mid.paints
            && mid.tag != "label"
            && mid.kind != BlockKind::Heading
            && !contains_heading(dom, mid.el, 3)
            && !contains_interactive(dom, mid.el, 3)
            && mid.rect.h <= 28.0
            && a.rect.h >= 24.0
            && b.rect.h >= 24.0
            && ab_h_ratio <= 2.5
            && (a.rect.w.min(b.rect.w) / a.rect.w.max(b.rect.w).max(1.0)) >= 0.75
        {
            let total = above + below;
            let diff = (above - below).abs();
            let lo = above.min(below);
            let hi = above.max(below);
            // When `above > below`, the element sits closer to the block it
            // introduces (standard Gestalt grouping for a nav/group title) —
            // only treat it as a lopsided connector if it explicitly looks like
            // a connector arrow/divider rather than a group title.
            let allowed_orientation = above < below || looks_like_connector(dom, mid.el);
            if allowed_orientation && total >= 10.0 && diff >= 4.0 && hi >= 2.0 * lo.max(1.0) && hi <= 48.0 {
                if flagged_pairs.insert((a.el, mid.el)) {
                    let target_gap = total / 2.0;
                    let shift = diff / 2.0;
                    let dir = if above < below { "down" } else { "up" };
                    let s_sel = selector_of(dom, mid.el);
                    candidates.push(Candidate {
                        check: "rhythm.proximity",
                        group_key: format!("connector:{:?}", parent),
                        subject: mid.clone(),
                        anchor: a.clone(),
                        actual: above,
                        target: target_gap,
                        window: [4.0, 48.0],
                        summary: format!(
                            "Move {s_sel} {}px {dir} to centre it vertically between sibling blocks ({}px above vs {}px below).",
                            r1(shift),
                            r1(above),
                            r1(below)
                        ),
                        why: format!(
                            "interstitial label sits {}px below upper block vs {}px above lower block in {p_sel}",
                            r1(above),
                            r1(below)
                        ),
                        label_text: format!("{}px / {}px", r1(above), r1(below)),
                        fix_px: r1(shift),
                        fix_dir: dir,
                        guide_y: a.rect.bottom() + target_gap,
                    });
                }
                return;
            }
        }

        // Form B: heading (semantic h1-h6 or bold/larger visual subheading)
        // floating equidistant or closer to an unrelated block above than to
        // its own body content below. Compare optical gaps (including text
        // line-box half-leading) so a hard border above vs generous line-height
        // below is judged as the human eye sees it. Eyebrows/kickers belong to
        // the heading and are skipped.
        let vis_above = above + half_leading_px(dom, a) + half_leading_px(dom, mid);
        let vis_below = below + half_leading_px(dom, mid) + half_leading_px(dom, b);
        let hfs = font_size_px(dom, mid.el);
        let min_detached_below = (hfs * 0.55).max(16.0);
        if is_visual_heading_over(dom, mid, b)
            && !mid.paints
            && a.kind != BlockKind::Heading
            && b.kind != BlockKind::Heading
            && !is_eyebrow_for(dom, a, mid)
            && above >= 8.0
            && above <= 64.0
            && below >= min_detached_below
            && below <= 64.0
            && vis_below >= 0.85 * vis_above
        {
            if flagged_pairs.insert((mid.el, b.el)) {
                let desired = (above * 0.5).clamp(8.0, 16.0);
                let target_gap = scale
                    .as_ref()
                    .and_then(|sc| sc.nearest(desired))
                    .filter(|&s| s >= 6.0 && s <= above * 0.65)
                    .unwrap_or_else(|| r1(desired));
                let shift = (below - target_gap).max(2.0);
                let s_sel = selector_of(dom, b.el);
                candidates.push(Candidate {
                    check: "rhythm.proximity",
                    group_key: format!("heading-prox:{:?}", mid.el),
                    subject: b.clone(),
                    anchor: mid.clone(),
                    actual: below,
                    target: target_gap,
                    window: [0.85, 4.0],
                    summary: format!(
                        "Move {s_sel} {}px up so its heading sits closer to its content ({}px) than to the block above ({}px).",
                        r1(shift),
                        r1(target_gap),
                        r1(above)
                    ),
                    why: format!(
                        "heading has {}px above vs {}px below in {p_sel}, detaching it from its content",
                        r1(above),
                        r1(below)
                    ),
                    label_text: format!("{}px above / {}px below", r1(above), r1(below)),
                    fix_px: r1(shift),
                    fix_dir: "up",
                    guide_y: mid.rect.bottom() + target_gap,
                });
            }
        }
    };

    for (parent, kids) in &stacks {
        if kids.len() >= 3 {
            for w in kids.windows(3) {
                check_proximity_triplet(*parent, &w[0], &w[1], &w[2]);
            }
        }
        // Unwrap one level of generic unpainted `<div>` wrappers (e.g. React
        // keyed `<div><card/><connector/></div>` or `<div class="prose"><h/><p/></div>`),
        // never semantic section/article containers.
        let mut flat: Vec<Block> = Vec::new();
        let mut unwrapped_any = false;
        for k in kids {
            if !k.paints && k.kind == BlockKind::Box && k.tag == "div" {
                let inner = visible_stack_children(dom, k.el, sx, sy);
                if (1..=4).contains(&inner.len())
                    && inner.windows(2).all(|p| p[1].rect.y >= p[0].rect.bottom() - 1.0)
                {
                    flat.extend(inner);
                    unwrapped_any = true;
                    continue;
                }
            }
            flat.push(k.clone());
        }
        if unwrapped_any && flat.len() >= 3 {
            for w in flat.windows(3) {
                check_proximity_triplet(*parent, &w[0], &w[1], &w[2]);
            }
        }
    }

    // 4. `rhythm.off-scale` (gaps off the DESIGN.md or coherent inferred scale)
    if let Some(sc) = &scale {
        let mut gap_freq: BTreeMap<i32, usize> = BTreeMap::new();
        for g in &gaps {
            *gap_freq.entry(g.gap.round() as i32).or_default() += 1;
        }
        let max_rare = if sc.from_design { 2 } else { 1 };
        for g in &gaps {
            if g.gap < 4.0 || g.gap > 160.0 {
                continue;
            }
            // Require hard painted edges on both blocks so line-height
            // half-leading never masquerades as an off-scale CSS gap.
            if !g.a.paints || !g.b.paints {
                continue;
            }
            if g.a.rect.h < 16.0 && g.b.rect.h < 16.0 {
                continue;
            }
            if flagged_pairs.contains(&(g.a.el, g.b.el)) {
                continue;
            }
            let freq = gap_freq.get(&(g.gap.round() as i32)).copied().unwrap_or(0);
            if freq > max_rare {
                continue;
            }
            // Standard 4px half-steps (12, 16, 20, 24, 28, 32px) are visually
            // clean on 4px/8px scales and should never fire pedantic off-scale noise.
            let is_4px_based = matches!(sc.base_unit, Some(4.0) | Some(8.0))
                || (!sc.from_design && sc.base_unit.is_none());
            if is_4px_based && (g.gap - (g.gap / 4.0).round() * 4.0).abs() <= 0.4 {
                continue;
            }
            let Some(nearest) = sc.nearest(g.gap) else { continue };
            let diff = g.gap - nearest;
            let ad = diff.abs();
            let min_slip = if sc.from_design { 2.5 } else { 3.0 };
            let max_slip = (0.35 * nearest).min(6.0);
            // Sub-perceptual drift (< 3px on inferred scales, < 2.5px on DESIGN.md,
            // or < 15% relative to the target stop) is indistinguishable from
            // rem/clamp/line-height rounding and should not fire.
            if ad < min_slip || ad > max_slip || (ad / nearest.max(1.0)) < 0.15 {
                continue;
            }
            if !flagged_pairs.insert((g.a.el, g.b.el)) {
                continue;
            }
            let dir = if diff > 0.0 { "up" } else { "down" };
            let s_sel = selector_of(dom, g.b.el);
            let p_sel = selector_of(dom, g.parent);
            candidates.push(Candidate {
                check: "rhythm.off-scale",
                group_key: format!("off-scale:{}:{}", g.gap.round() as i32, nearest.round() as i32),
                subject: g.b.clone(),
                anchor: g.a.clone(),
                actual: g.gap,
                target: nearest,
                window: [min_slip, r1(max_slip)],
                summary: format!(
                    "Move {s_sel} {}px {dir} to snap its {}px gap to {}px ({}).",
                    r1(ad),
                    r1(g.gap),
                    r1(nearest),
                    sc.source
                ),
                why: format!(
                    "{}px gap in {p_sel} sits {}px off nearest {} stop ({}px)",
                    r1(g.gap),
                    r1(ad),
                    sc.source,
                    r1(nearest)
                ),
                label_text: format!("{}px to {}px", r1(g.gap), r1(nearest)),
                fix_px: r1(ad),
                fix_dir: dir,
                guide_y: g.a.rect.bottom() + nearest,
            });
        }
    }

    // Assign stable group ids (`g1`, `g2`, ...) and sort top-to-bottom.
    candidates.sort_by(|a, b| {
        a.subject
            .rect
            .y
            .total_cmp(&b.subject.rect.y)
            .then(a.subject.rect.x.total_cmp(&b.subject.rect.x))
    });
    let mut group_ids: BTreeMap<String, String> = BTreeMap::new();
    let mut per_check: BTreeMap<&str, usize> = CHECKS.iter().map(|&c| (c, 0)).collect();
    let mut findings: Vec<InstrumentFinding> = Vec::new();

    for c in candidates {
        let next_n = group_ids.len() + 1;
        let gid = group_ids
            .entry(c.group_key.clone())
            .or_insert_with(|| format!("g{next_n}"))
            .clone();
        *per_check.entry(c.check).or_default() += 1;

        let s_sel = selector_of(dom, c.subject.el);
        let a_sel = selector_of(dom, c.anchor.el);
        let subject = Subject {
            selector: s_sel.clone(),
            label: label_of(dom, c.subject.el),
            kind: c.subject.kind.label().into(),
            rect: c.subject.rect,
            at: Some(r2(c.subject.rect.y)),
            measured_by: "border box top".into(),
        };
        let anchor = Subject {
            selector: a_sel,
            label: label_of(dom, c.anchor.el),
            kind: c.anchor.kind.label().into(),
            rect: c.anchor.rect,
            at: Some(r2(c.anchor.rect.bottom())),
            measured_by: "border box bottom".into(),
        };
        let crop = crop_for_gap(&c.anchor.rect, &c.subject.rect, target.document.w, target.document.h);
        let marks = build_marks(&c);
        findings.push(InstrumentFinding {
            instrument: "rhythm".into(),
            check: c.check.into(),
            severity: Severity::Warn,
            summary: c.summary,
            group: gid,
            subject,
            anchor: Some(anchor),
            measure: Measure {
                value: r2(c.actual - c.target),
                unit: "px".into(),
                window: Some(c.window),
            },
            fix: Some(Fix {
                selector: s_sel,
                px: c.fix_px,
                direction: c.fix_dir.into(),
            }),
            why: c.why,
            crop,
            marks,
        });
    }

    let mut extra = vec![
        ("gaps_measured".into(), gaps.len() as f64),
        (
            "scale_from_design_md".into(),
            if scale.as_ref().is_some_and(|s| s.from_design) { 1.0 } else { 0.0 },
        ),
    ];
    if let Some(sc) = &scale {
        if let Some(u) = sc.base_unit {
            extra.push(("scale_unit_px".into(), u));
        }
        extra.push(("scale_fit_ratio".into(), r2(sc.fit_ratio)));
        extra.push(("scale_stops".into(), sc.stops.len() as f64));
    }

    Ok(Measurement {
        schema: SCHEMA,
        instrument: "rhythm".into(),
        target,
        device_pixel_ratio: dom.device_pixel_ratio().unwrap_or(1.0),
        findings,
        stats: Stats {
            considered: vec![("block".into(), considered_count)],
            pairs_compared: gaps.len(),
            findings_per_check: CHECKS
                .iter()
                .map(|&c| (c.to_string(), per_check.get(c).copied().unwrap_or(0)))
                .collect(),
            extra,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn design_spacing_parser_evaluates_px_rem_vw_and_clamp_and_skips_measure_keys() {
        let stops = parse_design_spacing_tokens(
            [
                ("xs", "4px"),
                ("sm", "0.5rem"),
                ("md", "1rem"),
                ("section", "clamp(60px, 6.5vw, 108px)"),
                ("page-max", "96rem"),
                ("measure", "62ch"),
                ("rail", "13.5rem"),
                ("indent", "calc(3.7 * var(--u))"),
            ],
            16.0,
            1440.0,
        );
        // 4px, 8px (0.5rem), 16px (1rem), 93.6px (6.5vw of 1440 clamped to [60, 108])
        assert_eq!(stops, vec![4.0, 8.0, 16.0, 93.6]);
    }

    #[test]
    fn scale_nearest_accepts_base_multiples_above_compact_design_tokens() {
        let sc = Scale {
            source: "DESIGN.md".into(),
            from_design: true,
            stops: vec![4.0, 8.0, 12.0, 16.0],
            base_unit: Some(4.0),
            fit_ratio: 1.0,
        };
        assert_eq!(sc.nearest(16.0), Some(16.0));
        assert_eq!(sc.nearest(19.0), Some(20.0));
        // 48px section gap is a clean multiple of 4px -> delta 0 (no false positive!)
        assert_eq!(sc.nearest(48.0), Some(48.0));
        // 50px section gap is 2px off 48px/52px
        assert!((50.0 - sc.nearest(50.0).unwrap()).abs() >= 1.9);
    }
}
