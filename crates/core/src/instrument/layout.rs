//! Layout geometry read from a [`Dom`]: which elements draw, what they
//! paint, and the alignment lines the `guides` view shows. The CLI paints
//! these onto a screenshot (`impeccable shot --view guides`); the extension
//! draws the same lines live over the page.

use std::collections::BTreeSet;

use crate::browser::dom::{tag_lower, Dom, ElId, Rect};

// ── shared DOM inspection helpers ──────────────────────────────────────────

pub fn skip_subtree_tag(tag: &str) -> bool {
    matches!(tag, "script" | "style" | "noscript" | "template" | "head" | "meta" | "link" | "title")
}

pub fn is_media_tag(tag: &str) -> bool {
    matches!(tag, "img" | "svg" | "canvas" | "video" | "iframe" | "object" | "embed" | "picture")
}

fn parse_f64_prefix(s: &str) -> f64 {
    let trimmed = s.trim();
    let end = trimmed
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(trimmed.len());
    trimmed[..end].parse::<f64>().unwrap_or(0.0)
}

fn parse_alpha(color: &str) -> f64 {
    let c = color.trim();
    if c.is_empty() || c.eq_ignore_ascii_case("transparent") || c.eq_ignore_ascii_case("none") {
        return 0.0;
    }
    if let Some(start) = c.find('(') {
        if let Some(end) = c.rfind(')') {
            let inner = &c[start + 1..end];
            if let Some((_, rhs)) = inner.split_once('/') {
                let tok = rhs.trim();
                if let Some(pct) = tok.strip_suffix('%') {
                    return (pct.trim().parse::<f64>().unwrap_or(100.0) / 100.0).clamp(0.0, 1.0);
                }
                return tok.parse::<f64>().unwrap_or(1.0).clamp(0.0, 1.0);
            }
            let parts: Vec<&str> = inner.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
            if parts.len() >= 4 {
                let tok = parts[3];
                if let Some(pct) = tok.strip_suffix('%') {
                    return (pct.trim().parse::<f64>().unwrap_or(100.0) / 100.0).clamp(0.0, 1.0);
                }
                return tok.parse::<f64>().unwrap_or(1.0).clamp(0.0, 1.0);
            }
        }
    }
    1.0
}

pub fn is_element_drawn(dom: &dyn Dom, el: ElId) -> bool {
    if dom.hidden_prop(el) {
        return false;
    }
    let display = dom.style(el, "display");
    if display == "none" {
        return false;
    }
    let vis = dom.style(el, "visibility");
    if vis == "hidden" || vis == "collapse" {
        return false;
    }
    let opacity = dom.style(el, "opacity");
    if !opacity.is_empty() && parse_f64_prefix(&opacity) <= 0.01 {
        return false;
    }
    if dom.check_visibility(el) == Some(false) {
        return false;
    }
    let r = dom.rect(el);
    r.all_finite() && r.width >= 1.0 && r.height >= 1.0
}

pub fn rect_in_frame(r: Rect, max_w: f64, max_h: f64) -> bool {
    r.all_finite() && r.width >= 1.0 && r.height >= 1.0 && r.right > 0.0 && r.bottom > 0.0 && r.left < max_w && r.top < max_h
}

pub fn has_visible_fill(dom: &dyn Dom, el: ElId) -> bool {
    if parse_alpha(&dom.style(el, "backgroundColor")) > 0.04 {
        return true;
    }
    let bg_img = dom.style(el, "backgroundImage");
    !bg_img.is_empty() && bg_img != "none"
}

pub fn has_visible_border(dom: &dyn Dom, el: ElId) -> bool {
    for side in ["Top", "Right", "Bottom", "Left"] {
        let style = dom.style(el, &format!("border{side}Style"));
        if style.is_empty() || style == "none" || style == "hidden" {
            continue;
        }
        let width = parse_f64_prefix(&dom.style(el, &format!("border{side}Width")));
        if width < 0.5 {
            continue;
        }
        if parse_alpha(&dom.style(el, &format!("border{side}Color"))) > 0.04 {
            return true;
        }
    }
    false
}

pub fn has_visible_shadow(dom: &dyn Dom, el: ElId) -> bool {
    let s = dom.style(el, "boxShadow");
    !s.is_empty() && s != "none"
}

pub fn border_radius_px(dom: &dyn Dom, el: ElId, r: Rect) -> f64 {
    let raw = dom.style(el, "borderRadius");
    let first = raw.split_whitespace().next().unwrap_or("");
    if first.is_empty() {
        return 0.0;
    }
    if let Some(pct) = first.strip_suffix('%') {
        let p = pct.parse::<f64>().unwrap_or(0.0);
        return (r.width.min(r.height) * p / 100.0).max(0.0);
    }
    parse_f64_prefix(first).max(0.0)
}

pub fn is_control(dom: &dyn Dom, el: ElId, tag: &str, r: Rect) -> bool {
    if matches!(tag, "button" | "input" | "select" | "textarea") {
        return true;
    }
    if let Some(role) = dom.attr(el, "role") {
        if matches!(
            role.trim().to_ascii_lowercase().as_str(),
            "button" | "switch" | "tab" | "textbox" | "combobox" | "searchbox"
        ) {
            return true;
        }
    }
    // Anchor styled as a button/pill.
    if tag == "a" && r.height <= 72.0 && r.width <= 460.0 && (has_visible_fill(dom, el) || has_visible_border(dom, el)) {
        return true;
    }
    false
}

/// Preorder walk of all elements under `body` (skipping `display: none`
/// subtrees, non-visual tags, and interior descendants of `<svg>`).
pub fn walk_elements(dom: &dyn Dom) -> Vec<ElId> {
    let mut out = Vec::new();
    let Some(body) = dom.body().or_else(|| dom.document_element()) else {
        return out;
    };
    fn rec(dom: &dyn Dom, el: ElId, out: &mut Vec<ElId>) {
        let tag = tag_lower(dom, el);
        if skip_subtree_tag(&tag) {
            return;
        }
        if dom.hidden_prop(el) || dom.style(el, "display") == "none" {
            return;
        }
        out.push(el);
        if tag == "svg" {
            // Treat each SVG as an atomic media leaf.
            return;
        }
        for kid in dom.children(el) {
            rec(dom, kid, out);
        }
    }
    for kid in dom.children(body) {
        rec(dom, kid, &mut out);
    }
    out
}

pub fn has_ancestor_tag(dom: &dyn Dom, el: ElId, tags: &[&str]) -> bool {
    let mut cur = dom.parent(el);
    while let Some(p) = cur {
        let t = tag_lower(dom, p);
        if tags.contains(&t.as_str()) {
            return true;
        }
        cur = dom.parent(p);
    }
    false
}

pub fn has_ancestor_in(dom: &dyn Dom, el: ElId, set: &BTreeSet<ElId>) -> bool {
    let mut cur = dom.parent(el);
    while let Some(p) = cur {
        if set.contains(&p) {
            return true;
        }
        cur = dom.parent(p);
    }
    false
}

// ── guides (clustered alignment lines) ────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum GuideKind {
    Text,
    Media,
    Surface,
}

struct GuideItem {
    kind: GuideKind,
    rect: Rect,
    left: f64,
    right: f64,
    centre_x: Option<f64>,
    baseline: Option<f64>,
}

#[derive(Clone)]
struct EdgeCluster {
    pos: f64,
    members: Vec<usize>,
}

fn cluster_1d(points: &[(f64, usize)], tol: f64) -> Vec<EdgeCluster> {
    if points.is_empty() {
        return Vec::new();
    }
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| {
        a.0.partial_cmp(&b.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.1.cmp(&b.1))
    });
    let mut clusters: Vec<EdgeCluster> = Vec::new();
    let mut group: Vec<(f64, usize)> = vec![sorted[0]];
    let flush = |grp: &[(f64, usize)], out: &mut Vec<EdgeCluster>| {
        if grp.is_empty() {
            return;
        }
        let mid = grp[grp.len() / 2].0;
        let members: Vec<usize> = grp.iter().map(|g| g.1).collect();
        out.push(EdgeCluster { pos: mid, members });
    };
    for &pt in &sorted[1..] {
        let anchor = group[0].0;
        if (pt.0 - anchor).abs() <= tol {
            group.push(pt);
        } else {
            flush(&group, &mut clusters);
            group.clear();
            group.push(pt);
        }
    }
    flush(&group, &mut clusters);
    clusters
}

fn cap_clusters(mut clusters: Vec<EdgeCluster>, max_count: usize) -> Vec<EdgeCluster> {
    clusters.retain(|c| c.members.len() >= 2);
    clusters.sort_by(|a, b| {
        b.members
            .len()
            .cmp(&a.members.len())
            .then(a.pos.partial_cmp(&b.pos).unwrap_or(std::cmp::Ordering::Equal))
    });
    clusters.truncate(max_count);
    clusters.sort_by(|a, b| a.pos.partial_cmp(&b.pos).unwrap_or(std::cmp::Ordering::Equal));
    clusters
}

/// One guide line in CSS px: a vertical at x or a horizontal at y, and the edge family that drew it
/// (`left`, `right`, `centre`, `baseline`, `top`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuideLine {
    pub vertical: bool,
    pub pos: f64,
    pub kind: &'static str,
}

/// The guides view's lines as data, for a painter on pixels (the CLI) or one that draws them live
/// (the extension's overlay). `css_w` × `css_h` is the frame elements must fall in.
pub fn guide_lines(dom: &dyn Dom, css_w: f64, css_h: f64) -> Vec<GuideLine> {
    let elements = walk_elements(dom);

    let mut items: Vec<GuideItem> = Vec::new();
    for &el in &elements {
        if !is_element_drawn(dom, el) {
            continue;
        }
        let tag = tag_lower(dom, el);
        let r = dom.rect(el);
        if !rect_in_frame(r, css_w, css_h) {
            continue;
        }
        // Exclude table cells and code blocks so dense tabular data does not
        // crowd out page-level alignment axes.
        let in_data = matches!(tag.as_str(), "table" | "tr" | "td" | "th" | "pre" | "code")
            || has_ancestor_tag(dom, el, &["table", "pre", "code"]);
        if in_data {
            continue;
        }
        if let Some(ge) = dom.glyph_edges(el) {
            if let Some(l0) = ge.lines.first() {
                let left = ge.first.as_ref().map(|f| f.origin).unwrap_or(l0.left);
                let right = ge.lines.iter().map(|l| l.right).fold(left, f64::max);
                let cx = (dom.centred_x(el) == Some(true)).then(|| (left + right) / 2.0);
                items.push(GuideItem {
                    kind: GuideKind::Text,
                    rect: Rect::from_xywh(left, l0.top, (right - left).max(1.0), (ge.lines.last().unwrap().bottom - l0.top).max(1.0)),
                    left,
                    right,
                    centre_x: cx,
                    baseline: Some(ge.baseline),
                });
                continue;
            }
        }
        if is_media_tag(&tag) {
            let draw_r = dom.drawn_bounds(el).map(|d| d.rect).unwrap_or(r);
            if rect_in_frame(draw_r, css_w, css_h) {
                items.push(GuideItem {
                    kind: GuideKind::Media,
                    rect: draw_r,
                    left: draw_r.left,
                    right: draw_r.right,
                    centre_x: Some((draw_r.left + draw_r.right) / 2.0),
                    baseline: None,
                });
            }
            continue;
        }
        // Bordered, filled, shadowed containers or interactive controls (skip full-bleed page shells).
        if r.width < css_w * 0.96
            && (is_control(dom, el, &tag, r)
                || has_visible_fill(dom, el)
                || has_visible_border(dom, el)
                || has_visible_shadow(dom, el))
        {
            items.push(GuideItem {
                kind: GuideKind::Surface,
                rect: r,
                left: r.left,
                right: r.right,
                centre_x: Some((r.left + r.right) / 2.0),
                baseline: None,
            });
        }
    }

    let left_pts: Vec<(f64, usize)> = items.iter().enumerate().map(|(i, it)| (it.left, i)).collect();
    let right_pts: Vec<(f64, usize)> = items.iter().enumerate().map(|(i, it)| (it.right, i)).collect();
    let centre_pts: Vec<(f64, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, it)| it.centre_x.map(|cx| (cx, i)))
        .collect();
    let base_pts: Vec<(f64, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, it)| it.baseline.map(|b| (b, i)))
        .collect();
    let surf_top_pts: Vec<(f64, usize)> = items
        .iter()
        .enumerate()
        .filter(|(_, it)| it.kind == GuideKind::Surface && it.rect.height >= 40.0)
        .map(|(i, it)| (it.rect.top, i))
        .collect();

    let has_horiz_pair = |c: &EdgeCluster| -> bool {
        c.members.len() >= 2
            && c.members.iter().any(|&i| {
                c.members.iter().any(|&j| {
                    i != j
                        && (items[i].rect.right <= items[j].rect.left + 2.0
                            || items[j].rect.right <= items[i].rect.left + 2.0)
                })
            })
    };

    let tol = 1.5;
    // Draw only structural alignment clusters with >= 2 members; no heuristic
    // near-miss callouts or red markers.
    let left_clusters = cap_clusters(cluster_1d(&left_pts, tol), 12);
    let right_clusters = cap_clusters(cluster_1d(&right_pts, tol), 8);
    let centre_clusters = cap_clusters(cluster_1d(&centre_pts, tol), 4);

    let mut base_clusters = cluster_1d(&base_pts, tol);
    base_clusters.retain(&has_horiz_pair);
    let base_clusters = cap_clusters(base_clusters, 12);

    let mut top_clusters = cluster_1d(&surf_top_pts, tol);
    top_clusters.retain(&has_horiz_pair);
    let top_clusters = cap_clusters(top_clusters, 6);

    // A right or centre line within 3px of a drawn left or right is skipped; centres are never
    // recorded, so two close centres both stay. Tops skip near baselines and earlier tops.
    let mut lines: Vec<GuideLine> = Vec::new();
    let mut drawn_vx: Vec<f64> = Vec::new();
    for c in &left_clusters {
        lines.push(GuideLine { vertical: true, pos: c.pos, kind: "left" });
        drawn_vx.push(c.pos);
    }
    for c in &right_clusters {
        if drawn_vx.iter().any(|&x| (x - c.pos).abs() < 3.0) {
            continue;
        }
        lines.push(GuideLine { vertical: true, pos: c.pos, kind: "right" });
        drawn_vx.push(c.pos);
    }
    for c in &centre_clusters {
        if drawn_vx.iter().any(|&x| (x - c.pos).abs() < 3.0) {
            continue;
        }
        lines.push(GuideLine { vertical: true, pos: c.pos, kind: "centre" });
    }

    let mut drawn_hy: Vec<f64> = Vec::new();
    for c in &base_clusters {
        lines.push(GuideLine { vertical: false, pos: c.pos, kind: "baseline" });
        drawn_hy.push(c.pos);
    }
    for c in &top_clusters {
        if drawn_hy.iter().any(|&y| (y - c.pos).abs() < 3.0) {
            continue;
        }
        lines.push(GuideLine { vertical: false, pos: c.pos, kind: "top" });
        drawn_hy.push(c.pos);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::fake_dom::FakeDom;

    #[test]
    fn cluster_1d_groups_within_tolerance() {
        let pts = vec![(40.0, 0), (40.5, 1), (44.0, 2)];
        let cs = cluster_1d(&pts, 1.5);
        assert_eq!(cs.len(), 2);
        assert_eq!(cs[0].members, vec![0, 1]);
        assert_eq!(cs[1].members, vec![2]);
    }

    #[test]
    fn parse_alpha_handles_common_css_forms() {
        assert_eq!(parse_alpha("transparent"), 0.0);
        assert_eq!(parse_alpha("rgba(0, 0, 0, 0)"), 0.0);
        assert!((parse_alpha("rgba(255, 0, 0, 0.5)") - 0.5).abs() < 1e-6);
        assert!((parse_alpha("rgb(255 0 0 / 50%)") - 0.5).abs() < 1e-6);
        assert_eq!(parse_alpha("rgb(10, 20, 30)"), 1.0);
    }

    #[test]
    fn two_left_aligned_surfaces_give_one_left_line() {
        let mut d = FakeDom::new();
        let (_, body) = d.with_page();
        d.set_rect(body, 0.0, 0.0, 1280.0, 900.0);
        for (y, w) in [(100.0, 300.0), (200.0, 420.0)] {
            let e = d.add(Some(body), "div");
            d.set_rect(e, 80.0, y, w, 60.0);
            d.set_style(e, "backgroundColor", "rgb(58, 91, 217)");
        }
        assert_eq!(guide_lines(&d, 1280.0, 900.0), vec![GuideLine { vertical: true, pos: 80.0, kind: "left" }]);
    }
}
