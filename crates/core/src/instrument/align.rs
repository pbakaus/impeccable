//! `align`: near-miss alignment. Elements a reader sees as related (stacked
//! in one column, side by side in one row, on one of the page's dominant
//! grid lines) whose edges are off by [`MIN_EDGE_DELTA`] to [`MAX_DELTA`]
//! px: close enough to have been meant to line up, far enough to show.
//!
//! Each finding names the element to move, by how many px, which way, the
//! anchor it should meet, and why the two are related.
//!
//! Edges come from what is seen: a text block's glyphs (advance origin and
//! ink, [`Dom::glyph_edges`]), a picture's drawn bounds
//! ([`Dom::drawn_bounds`]), a painted box's border box. Where the probe did
//! not measure glyphs, a text block is skipped rather than read by its box.
//!
//! Left alone on purpose:
//! - a pair that lines up under any reading of either element (glyph origin
//!   or ink, the first letter after a hanging quote, top, centre, bottom),
//!   so hanging punctuation and the optical overshoot of a round glyph pass;
//! - edges a block does not align by: the left of centred text, the ragged
//!   right of left-aligned text;
//! - list items against the text that leads them (the indent is the design);
//! - two lines side by side, each held by two or more elements: a stagger is
//!   a pattern, and a near-miss is one element off a pattern;
//! - an element inside another (padding, not alignment).

use std::collections::BTreeMap;

use crate::browser::dom::{Dom, DomChild, ElId, ElStyle};
use crate::checks::measures::{is_screen_reader_only_text_style, SrOnlyMetrics};
use crate::instrument::Options;
use crate::instruments::{
    Crop, DocRect, Fix, InstrumentFinding, Mark, MarkRole, Measure, Measurement, Severity, Stats, Subject, Target, SCHEMA,
};

/// The smallest offset reported on an edge, CSS px.
pub const MIN_EDGE_DELTA: f64 = 0.5;
/// A centred box of odd width lands on a half pixel, so a centre needs a
/// little more before it counts as off.
pub const MIN_CENTRE_DELTA: f64 = 0.75;
/// Sub-pixel baseline differences read as fine to the eye.
pub const MIN_BASELINE_DELTA: f64 = 1.2;
/// Cross-container grid strays need to clear 2px before they read as visibly
/// off at 1x across borders and whitespace.
pub const MIN_GRID_DELTA: f64 = 2.0;
/// Unsupported 1-vs-1 pairs (no third peer confirming a line) need a clear
/// 1x-visible offset before reporting.
pub const MIN_SOLO_DELTA: f64 = 3.5;
/// The largest offset still read as a near-miss for an unsupported pair.
pub const MAX_DELTA: f64 = 4.0;
/// Nothing under a pixel is reported: at 1x it can't be seen.
pub const MIN_REPORT_DELTA: f64 = 1.0;
/// The largest offset reported against an established cluster (`support >= 2`
/// in column/row comparisons or `>= 3` unnested peers in left/right shared grid).
pub const MAX_CLUSTER_DELTA: f64 = 16.0;
/// Two values this close hold the same line.
const SAME_LINE: f64 = 0.3;
/// How close (vertically) a grid stray must sit to a member of the line.
const GRID_NEIGHBOUR_GAP: f64 = 48.0;
/// Crops are taken at a scale that makes them about this wide.
const CROP_TARGET_PX: f64 = 720.0;

const CHECKS: &[&str] = &[
    "align.left",
    "align.right",
    "align.centre-x",
    "align.top",
    "align.bottom",
    "align.centre-y",
    "align.baseline",
    "align.grid",
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct R {
    pub l: f64,
    pub t: f64,
    pub r: f64,
    pub b: f64,
}

impl R {
    fn w(&self) -> f64 {
        self.r - self.l
    }
    fn h(&self) -> f64 {
        self.b - self.t
    }
    fn cx(&self) -> f64 {
        (self.l + self.r) / 2.0
    }
    fn cy(&self) -> f64 {
        (self.t + self.b) / 2.0
    }
    fn union(&self, o: &R) -> R {
        R { l: self.l.min(o.l), t: self.t.min(o.t), r: self.r.max(o.r), b: self.b.max(o.b) }
    }
    fn intersect(&self, o: &R) -> R {
        R { l: self.l.max(o.l), t: self.t.max(o.t), r: self.r.min(o.r), b: self.b.min(o.b) }
    }
    fn doc(&self) -> DocRect {
        DocRect::from_edges(r2(self.l), r2(self.t), r2(self.r), r2(self.b))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Media,
    Surface,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::Media => "media",
            Kind::Surface => "surface",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Glyph {
    pub ch: char,
    pub first_letter: bool,
    pub origin: f64,
    pub ink: f64,
}

/// A text block's geometry, document coordinates.
#[derive(Debug, Clone)]
pub struct TextGeom {
    pub align: String,
    pub lines: usize,
    pub font_size: f64,
    pub baseline: f64,
    pub last_baseline: f64,
    pub cap_height: f64,
    pub x_height: f64,
    /// The first glyph, then the first letter when punctuation leads.
    pub starts: Vec<Glyph>,
    /// The last glyph's advance end and ink right.
    pub end: Option<(f64, f64)>,
    /// The width of the block box the text sits in.
    pub block_w: f64,
    pub list_item: bool,
    pub all_caps: bool,
    /// Single punctuation/separator character (e.g. `›`, `/`, `·`), not a word
    /// with a Latin baseline.
    pub single_symbol: bool,
}

/// One thing the eye reads as one object.
#[derive(Debug, Clone)]
pub struct Atom {
    pub el: ElId,
    pub kind: Kind,
    pub how: &'static str,
    pub rect: R,
    pub container: ElId,
    /// Nearest enclosing semantic isolation boundary (`aside`, `footer`,
    /// `header`), so elements inside a sidebar/footer/header are not paired
    /// with unrelated page content outside it.
    pub landmark: Option<ElId>,
    /// Nearest enclosing `<table>`, if any.
    pub table: Option<ElId>,
    /// True when this atom is a `<td>` or `<th>` cell itself.
    pub is_cell: bool,
    /// True when inside a non-first `<td>`/`<th>` cell of its `<tr>`.
    pub interior_cell: bool,
    pub ancestors: Vec<ElId>,
    pub order: usize,
    pub centred_x: bool,
    /// Horizontally coordinate-positioned via `position: absolute` with an
    /// inline `left`/`right` style (e.g. Gantt/waterfall bars, sparkline dots).
    pub abs_x: bool,
    /// Inside `aria-hidden="true"`: decoration, never paired with decoration.
    pub decor: bool,
    pub text: Option<TextGeom>,
}

impl Atom {
    fn is_text(&self) -> bool {
        self.kind == Kind::Text
    }
    fn contains(&self, o: &Atom) -> bool {
        if self.kind == Kind::Surface {
            return o.ancestors.contains(&self.el) || (o.el == self.el && o.kind != Kind::Surface);
        }
        if o.ancestors.contains(&self.el) {
            // Direct text of a container (e.g. `<button><svg/> Save</button>`
            // or `<span class="pill"><i>■</i> CRITICAL</span>` or
            // `<h2><span class="n">2</span> Title</h2>`) does not visually
            // contain a side-by-side child whose box is horizontally disjoint
            // from the text's line rects.
            if self.kind == Kind::Text && matches!(o.kind, Kind::Media | Kind::Text) && self.container == o.container {
                let hoverlap = self.rect.r.min(o.rect.r) - self.rect.l.max(o.rect.l);
                if hoverlap <= 0.5 {
                    return false;
                }
            }
            return true;
        }
        false
    }
    fn font_size(&self) -> f64 {
        self.text.as_ref().map(|t| t.font_size).unwrap_or(16.0)
    }
    fn list_item(&self) -> bool {
        self.text.as_ref().map(|t| t.list_item).unwrap_or(false)
    }
    /// One line of text in a box that hugs it: every edge of it is one it
    /// can be aligned by.
    fn shrink_wrapped(&self) -> bool {
        self.text.as_ref().map(|t| t.lines == 1 && (t.block_w - self.rect.w()).abs() < 2.0).unwrap_or(false)
    }
}

// ── collection ─────────────────────────────────────────────────────────

fn px(v: &str) -> f64 {
    v.trim().trim_end_matches("px").parse::<f64>().unwrap_or(0.0)
}

fn color_alpha(c: &str) -> f64 {
    let c = c.trim();
    if c.is_empty() || c == "transparent" {
        return 0.0;
    }
    let Some(open) = c.find('(') else { return 1.0 };
    let inner = c[open + 1..].trim_end_matches(')');
    let parts: Vec<&str> = inner.split(|ch: char| ch == ',' || ch == '/' || ch.is_whitespace()).filter(|p| !p.is_empty()).collect();
    if parts.len() >= 4 {
        let a = parts[3];
        if let Some(p) = a.strip_suffix('%') {
            return p.parse::<f64>().map(|v| v / 100.0).unwrap_or(1.0);
        }
        return a.parse::<f64>().unwrap_or(1.0);
    }
    1.0
}

fn has_border(dom: &dyn Dom, el: ElId, side: &str) -> bool {
    px(&dom.style(el, &format!("border{side}Width"))) > 0.0
        && !matches!(dom.style(el, &format!("border{side}Style")).as_str(), "none" | "hidden" | "")
        && color_alpha(&dom.style(el, &format!("border{side}Color"))) > 0.04
}

fn paints(dom: &dyn Dom, el: ElId) -> bool {
    if color_alpha(&dom.style(el, "backgroundColor")) > 0.04 {
        return true;
    }
    let none = |v: String| v.is_empty() || v == "none";
    if !none(dom.style(el, "backgroundImage")) || !none(dom.style(el, "boxShadow")) {
        return true;
    }
    ["Top", "Right", "Bottom", "Left"].iter().any(|side| has_border(dom, el, side))
}

/// True when an element paints only a vertical `border-left` guide rail (e.g.
/// a nested sub-nav tree or blockquote indent bar) with no fill or other edges.
fn paints_only_left_border(dom: &dyn Dom, el: ElId) -> bool {
    if color_alpha(&dom.style(el, "backgroundColor")) > 0.04 {
        return false;
    }
    let none = |v: String| v.is_empty() || v == "none";
    if !none(dom.style(el, "backgroundImage")) || !none(dom.style(el, "boxShadow")) {
        return false;
    }
    has_border(dom, el, "Left") && !["Top", "Right", "Bottom"].iter().any(|side| has_border(dom, el, side))
}

/// A transform that only moves the element keeps its edges comparable; a
/// rotation, skew or scale does not.
fn plain_transform(t: &str) -> bool {
    let t = t.trim();
    if t.is_empty() || t == "none" {
        return true;
    }
    let Some(inner) = t.strip_prefix("matrix(").and_then(|s| s.strip_suffix(')')) else { return false };
    let p: Vec<f64> = inner.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    p.len() == 6 && (p[0] - 1.0).abs() < 1e-3 && p[1].abs() < 1e-3 && p[2].abs() < 1e-3 && (p[3] - 1.0).abs() < 1e-3
}

/// Whether `el` is an inline phrase (like `<code>`, `<mark>`, `<span class="hl">`,
/// or an `inline-block` pill) sitting inside running prose text. Such phrases
/// flow with the sentence and never need to meet a layout edge.
fn is_inline_phrase_in_prose(dom: &dyn Dom, el: ElId) -> bool {
    let d = dom.style(el, "display");
    if d != "inline" && !d.starts_with("inline-") {
        return false;
    }
    let mut cur = el;
    while let Some(p) = dom.parent(cur) {
        let pd = dom.style(p, "display");
        if pd.contains("flex") || pd.contains("grid") {
            return false;
        }
        let has_other_prose = dom.child_nodes(p).iter().any(|n| match n {
            DomChild::Text(t) => !t.trim().is_empty(),
            DomChild::Element(c) if *c != cur => {
                let cd = dom.style(*c, "display");
                (cd == "inline" || cd == "contents") && !dom.text_content(*c).trim().is_empty()
            }
            _ => false,
        });
        if has_other_prose {
            return true;
        }
        if pd != "inline" && pd != "contents" {
            return false;
        }
        cur = p;
    }
    false
}

fn clips_axis(v: &str) -> bool {
    matches!(v, "hidden" | "scroll" | "auto" | "clip")
}

fn clip_rect_for(existing: Option<R>, box_r: R, clip_x: bool, clip_y: bool) -> Option<R> {
    if !clip_x && !clip_y {
        return existing;
    }
    let inf = 1e9;
    let added = R {
        l: if clip_x { box_r.l } else { -inf },
        t: if clip_y { box_r.t } else { -inf },
        r: if clip_x { box_r.r } else { inf },
        b: if clip_y { box_r.b } else { inf },
    };
    Some(match existing {
        Some(prev) => prev.intersect(&added),
        None => added,
    })
}

fn visible_in_clip(r: R, clip: Option<R>) -> bool {
    match clip {
        None => true,
        Some(c) => {
            let inter = r.intersect(&c);
            inter.w() >= (0.5 * r.w()).max(1.0) && inter.h() >= (0.5 * r.h()).max(1.0)
        }
    }
}

fn is_abs_x_positioned(dom: &dyn Dom, el: ElId) -> bool {
    if dom.style(el, "position") != "absolute" {
        return false;
    }
    let Some(s) = dom.attr(el, "style") else { return false };
    let lower = s.to_ascii_lowercase();
    lower.contains("left:") || lower.contains("left :") || lower.contains("right:") || lower.contains("right :")
}

fn is_landmark_tag(tag: &str) -> bool {
    matches!(tag, "aside" | "footer" | "header")
}

fn is_interior_table_cell(dom: &dyn Dom, el: ElId, tag: &str) -> bool {
    if tag != "td" && tag != "th" {
        return false;
    }
    let Some(p) = dom.parent(el) else { return false };
    for c in dom.children(p) {
        let ct = dom.tag_name(c).to_ascii_lowercase();
        if ct == "td" || ct == "th" {
            return c != el;
        }
    }
    false
}

fn visible_in_doc_and_clip(r: R, clip: Option<R>) -> bool {
    // Skip off-screen elements tucked above/left of the document (e.g. skip-links).
    if r.r <= 1.0 || r.b <= 1.0 {
        return false;
    }
    visible_in_clip(r, clip)
}

const SKIP: &[&str] = &["script", "style", "noscript", "template", "head", "meta", "link", "title", "br", "wbr", "option"];
const MEDIA: &[&str] = &["img", "svg", "canvas", "video", "iframe", "object", "embed"];

/// A horizontal multi-column grid or flex layout container and its direct
/// substantive column children, collected during the DOM walk so adjacent
/// column tops can be compared even across wrapper/painted sub-containers.
#[derive(Debug, Clone)]
pub struct LayoutRow {
    pub el: ElId,
    pub cols: Vec<(ElId, R)>,
}

struct Walk<'a> {
    dom: &'a dyn Dom,
    sx: f64,
    sy: f64,
    vw: f64,
    scope: Option<Vec<ElId>>,
    atoms: Vec<Atom>,
    rows: Vec<LayoutRow>,
}

impl Walk<'_> {
    fn doc(&self, r: crate::browser::dom::Rect) -> R {
        R { l: r.left + self.sx, t: r.top + self.sy, r: r.right + self.sx, b: r.bottom + self.sy }
    }

    fn content_box(&self, el: ElId) -> R {
        let d = self.dom;
        let r = self.doc(d.rect(el));
        let side = |s: &str| px(&d.style(el, &format!("padding{s}"))) + px(&d.style(el, &format!("border{s}Width")));
        R { l: r.l + side("Left"), t: r.t + side("Top"), r: r.r - side("Right"), b: r.b - side("Bottom") }
    }

    #[allow(clippy::too_many_arguments)]
    fn visit(
        &mut self,
        el: ElId,
        opacity: f64,
        in_scope: bool,
        container: ElId,
        landmark: Option<ElId>,
        table: Option<ElId>,
        interior_cell: bool,
        clip_all: Option<R>,
        clip_pos: Option<R>,
        ancestors: &mut Vec<ElId>,
    ) {
        let d = self.dom;
        let tag = d.tag_name(el).to_ascii_lowercase();
        if SKIP.contains(&tag.as_str()) {
            return;
        }
        if d.style(el, "display") == "none" || !plain_transform(&d.style(el, "transform")) {
            return;
        }
        // Not rendered for the reader: `[hidden]`, a skipped subtree, or the
        // body of a closed <details> (its summary still shows).
        if d.attr(el, "hidden").is_some() || d.style(el, "contentVisibility") == "hidden" {
            return;
        }
        if tag != "summary" && d.parent(el).is_some_and(|p| d.tag_name(p).eq_ignore_ascii_case("details") && d.attr(p, "open").is_none()) {
            return;
        }
        let rect = d.rect(el);
        let is_body = Some(el) == d.body();
        if !is_body {
            let style = ElStyle { dom: d, el };
            if is_screen_reader_only_text_style(
                Some(&style),
                &SrOnlyMetrics {
                    width: Some(rect.width),
                    client_width: Some(d.client_width(el)),
                    height: Some(rect.height),
                    client_height: Some(d.client_height(el)),
                },
            ) {
                return;
            }
        }
        let pos = d.style(el, "position");
        let active_clip = match pos.as_str() {
            "fixed" => None,
            "absolute" => clip_pos,
            _ => clip_all,
        };
        let op = opacity * d.style(el, "opacity").trim().parse::<f64>().unwrap_or(1.0);
        let in_scope = in_scope || self.scope.as_ref().map(|s| s.contains(&el)).unwrap_or(true);
        let visible = op >= 0.1 && matches!(d.style(el, "visibility").as_str(), "visible" | "");
        let sized = rect.width >= 1.0 && rect.height >= 1.0;
        let is_media = MEDIA.contains(&tag.as_str());
        let icon_drawn = if !is_media { d.drawn_bounds(el) } else { None };
        let centred_x = d.centred_x(el).unwrap_or(false);
        let abs_x = is_abs_x_positioned(d, el);
        let my_landmark = if is_landmark_tag(&tag) { Some(el) } else { landmark };
        let my_table = if tag == "table" { Some(el) } else { table };
        let my_is_cell = tag == "td" || tag == "th";
        let my_interior_cell = if tag == "table" {
            false
        } else {
            interior_cell || is_interior_table_cell(d, el, &tag)
        };
        if in_scope && visible && sized && !is_body {
            if is_media {
                let (r, how) = match d.drawn_bounds(el) {
                    Some(b) => (self.doc(b.rect), how_static(&b.how)),
                    None => (self.content_box(el), "content box"),
                };
                if r.w() >= 1.0 && r.h() >= 1.0 && visible_in_doc_and_clip(r, active_clip) {
                    self.push(el, Kind::Media, how, r, container, my_landmark, my_table, my_is_cell, my_interior_cell, ancestors, centred_x, abs_x, None);
                }
            } else {
                let el_paints = paints(d, el) && rect.width < self.vw - 1.0;
                let skip_prose = is_inline_phrase_in_prose(d, el);
                if !skip_prose && el_paints && !paints_only_left_border(d, el) {
                    let r = self.doc(rect);
                    // An outline drawn outside the box (with its offset) is
                    // the edge a reader sees — except a transient focus ring
                    // on the currently focused element (`:focus` / `:focus-visible`).
                    let focused = d.matches(el, ":focus").unwrap_or(false)
                        || d.matches(el, ":focus-visible").unwrap_or(false);
                    let ow = if focused || matches!(d.style(el, "outlineStyle").as_str(), "" | "none") { 0.0 } else { px(&d.style(el, "outlineWidth")) };
                    let out = if ow > 0.0 { (ow + px(&d.style(el, "outlineOffset"))).max(0.0) } else { 0.0 };
                    let r = R { l: r.l - out, t: r.t - out, r: r.r + out, b: r.b + out };
                    if visible_in_doc_and_clip(r, active_clip) {
                        self.push(el, Kind::Surface, "border box", r, container, my_landmark, my_table, my_is_cell, my_interior_cell, ancestors, centred_x, abs_x, None);
                    }
                }
                if let Some(b) = icon_drawn {
                    if !skip_prose || d.glyph_edges(el).is_some() {
                        let r = self.doc(b.rect);
                        if r.w() >= 1.0 && r.h() >= 1.0 && visible_in_doc_and_clip(r, active_clip) {
                            if el_paints {
                                let mut inner = ancestors.to_vec();
                                inner.push(el);
                                self.push(el, Kind::Media, how_static(&b.how), r, el, my_landmark, my_table, false, my_interior_cell, &inner, centred_x, abs_x, None);
                            } else {
                                self.push(el, Kind::Media, how_static(&b.how), r, container, my_landmark, my_table, false, my_interior_cell, ancestors, centred_x, abs_x, None);
                            }
                        }
                    }
                }
                if !skip_prose {
                    if let Some(g) = d.glyph_edges(el).filter(|g| !g.lines.is_empty()) {
                        let lines: Vec<R> = g.lines.iter().map(|l| self.doc(*l)).collect();
                        let r = lines.iter().skip(1).fold(lines[0], |a, b| a.union(b));
                        if visible_in_doc_and_clip(r, active_clip) {
                            let mut starts = Vec::new();
                            if let Some(f) = &g.first {
                                starts.push(Glyph {
                                    ch: f.ch.chars().next().unwrap_or(' '),
                                    first_letter: false,
                                    origin: f.origin + self.sx,
                                    ink: f.ink_left + self.sx,
                                });
                            }
                            if let Some(f) = &g.first_letter {
                                starts.push(Glyph {
                                    ch: f.ch.chars().next().unwrap_or(' '),
                                    first_letter: true,
                                    origin: f.origin + self.sx,
                                    ink: f.ink_left + self.sx,
                                });
                            }
                            let text_align = d.style(el, "textAlign");
                            let text_centred = centred_x || matches!(text_align.as_str(), "center" | "-webkit-center");
                            let raw_text = d.text_content(el);
                            let tt = d.style(el, "textTransform");
                            let has_upper = raw_text.chars().any(|c| c.is_ascii_uppercase());
                            let has_lower = raw_text.chars().any(|c| c.is_ascii_lowercase());
                            let all_caps = tt.eq_ignore_ascii_case("uppercase") || (has_upper && !has_lower);
                            let trimmed_raw = raw_text.trim();
                            let single_symbol = trimmed_raw.chars().count() == 1 && !trimmed_raw.chars().next().unwrap().is_alphanumeric();
                            let baseline = g.baseline + self.sy;
                            let last_baseline = lines.last().map(|l| l.t + (baseline - lines[0].t)).unwrap_or(baseline);
                            let text = TextGeom {
                                align: text_align,
                                lines: lines.len(),
                                font_size: g.font_size,
                                baseline,
                                last_baseline,
                                cap_height: g.cap_height,
                                x_height: g.x_height,
                                starts,
                                end: g.last.as_ref().map(|e| (e.end + self.sx, e.ink_right + self.sx)),
                                block_w: rect.width,
                                list_item: tag == "li" || ancestors.iter().any(|&a| d.tag_name(a).eq_ignore_ascii_case("li")),
                                all_caps,
                                single_symbol,
                            };
                            // Text inside its own painted box sits in that box: it
                            // is compared with the box's other contents, not with the
                            // box's neighbours, and never with the box itself.
                            if el_paints {
                                let mut inner = ancestors.to_vec();
                                inner.push(el);
                                self.push(el, Kind::Text, "glyphs", r, el, my_landmark, my_table, my_is_cell, my_interior_cell, &inner, text_centred, abs_x, Some(text));
                            } else {
                                self.push(el, Kind::Text, "glyphs", r, container, my_landmark, my_table, my_is_cell, my_interior_cell, ancestors, text_centred, abs_x, Some(text));
                            }
                        }
                    }
                }
            }
        }
        if is_media && tag == "svg" {
            return;
        }
        let (next_clip_all, next_clip_pos) = if is_body {
            (clip_all, clip_pos)
        } else {
            let ov = d.style(el, "overflow");
            let ox = d.style(el, "overflowX");
            let oy = d.style(el, "overflowY");
            let cx = clips_axis(&ov) || clips_axis(&ox);
            let cy = clips_axis(&ov) || clips_axis(&oy);
            let doc_r = self.doc(rect);
            let base_all = if pos == "fixed" { None } else { clip_all };
            let base_pos = if pos == "fixed" { None } else { clip_pos };
            let na = clip_rect_for(base_all, doc_r, cx, cy);
            let np = if pos != "static" && !pos.is_empty() {
                clip_rect_for(base_pos, doc_r, cx, cy)
            } else {
                base_pos
            };
            (na, np)
        };
        // The container the children share: this element when it paints a
        // box a reader sees as one (not a full-bleed band), or when it is a
        // self-contained `<button>` control (so an icon/swatch inside a button
        // compares with its own label, not distant siblings outside).
        let next_container = if is_body || ((paints(d, el) || tag == "button") && rect.width < self.vw - 1.0 && visible) {
            el
        } else {
            container
        };
        let disp = d.style(el, "display");
        if in_scope
            && visible
            && !is_body
            && my_landmark.is_none()
            && my_table.is_none()
            && tag != "nav"
            && matches!(disp.as_str(), "grid" | "inline-grid" | "flex" | "inline-flex")
        {
            let cols: Vec<(ElId, R)> = d
                .children(el)
                .into_iter()
                .filter_map(|c| {
                    let ctag = d.tag_name(c).to_ascii_lowercase();
                    if SKIP.contains(&ctag.as_str()) || d.style(c, "display") == "none" {
                        return None;
                    }
                    let cr = self.doc(d.rect(c));
                    if cr.w() >= 120.0 && cr.h() >= 16.0 && visible_in_doc_and_clip(cr, next_clip_all) {
                        Some((c, cr))
                    } else {
                        None
                    }
                })
                .collect();
            if cols.len() >= 2 {
                self.rows.push(LayoutRow { el, cols });
            }
        }
        ancestors.push(el);
        for c in d.children(el) {
            self.visit(c, op, in_scope, next_container, my_landmark, my_table, my_interior_cell, next_clip_all, next_clip_pos, ancestors);
        }
        ancestors.pop();
    }

    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        el: ElId,
        kind: Kind,
        how: &'static str,
        rect: R,
        container: ElId,
        landmark: Option<ElId>,
        table: Option<ElId>,
        is_cell: bool,
        interior_cell: bool,
        ancestors: &[ElId],
        centred_x: bool,
        abs_x: bool,
        text: Option<TextGeom>,
    ) {
        let order = self.atoms.len();
        let decor = ancestors.iter().chain([&el]).any(|&e| self.dom.attr(e, "aria-hidden").as_deref() == Some("true"));
        self.atoms.push(Atom {
            el,
            kind,
            how,
            rect,
            container,
            landmark,
            table,
            is_cell,
            interior_cell,
            ancestors: ancestors.to_vec(),
            order,
            centred_x,
            abs_x,
            decor,
            text,
        });
    }
}

fn how_static(h: &str) -> &'static str {
    match h {
        "opaque pixels" => "opaque pixels",
        "drawn bbox" => "drawn bbox",
        "chart frame" => "chart frame",
        "marker box" => "marker box",
        "object-fit box" => "object-fit box",
        "glyph ink" => "glyph ink",
        _ => "content box",
    }
}

/// Collect the atoms of the page (or of `options.selector`'s elements).
pub fn collect(dom: &dyn Dom, options: &Options) -> Result<Vec<Atom>, String> {
    collect_with_rows(dom, options).map(|(atoms, _)| atoms)
}

fn collect_with_rows(dom: &dyn Dom, options: &Options) -> Result<(Vec<Atom>, Vec<LayoutRow>), String> {
    let body = dom.body().ok_or("the page has no body")?;
    let scope = match &options.selector {
        Some(sel) => {
            let found = dom.query_all(None, sel).map_err(|_| format!("not a valid selector: {sel}"))?;
            if found.is_empty() {
                return Err(format!("no element matches {sel}"));
            }
            Some(found)
        }
        None => None,
    };
    let mut w = Walk { dom, sx: dom.scroll_x(), sy: dom.scroll_y(), vw: dom.inner_width(), scope, atoms: Vec::new(), rows: Vec::new() };
    let mut ancestors = Vec::new();
    let mut opacity = 1.0;
    if let Some(html) = dom.document_element() {
        opacity *= dom.style(html, "opacity").trim().parse::<f64>().unwrap_or(1.0);
        ancestors.push(html);
    }
    w.visit(body, opacity, false, body, None, None, false, None, None, &mut ancestors);
    Ok((w.atoms, w.rows))
}

// ── comparison ─────────────────────────────────────────────────────────

/// The edges compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Edge {
    Left,
    Right,
    CentreX,
    Top,
    Bottom,
    CentreY,
    Baseline,
}

impl Edge {
    pub fn name(self) -> &'static str {
        match self {
            Edge::Left => "left",
            Edge::Right => "right",
            Edge::CentreX => "centre-x",
            Edge::Top => "top",
            Edge::Bottom => "bottom",
            Edge::CentreY => "centre-y",
            Edge::Baseline => "baseline",
        }
    }
    fn horizontal(self) -> bool {
        matches!(self, Edge::Left | Edge::Right | Edge::CentreX)
    }
    fn min_delta(self) -> f64 {
        match self {
            Edge::CentreX | Edge::CentreY => MIN_CENTRE_DELTA,
            Edge::Baseline => MIN_BASELINE_DELTA,
            _ => MIN_EDGE_DELTA,
        }
    }
}

/// One reading of an edge: where it is and how that was measured.
#[derive(Debug, Clone, Copy)]
struct Reading {
    v: f64,
    how: &'static str,
    /// Escape-only readings can suppress a finding (`nearest < min_delta`)
    /// when an element is already aligned by them, but are not reported as
    /// the target to move toward.
    escape_only: bool,
}

fn reading(v: f64, how: &'static str) -> Reading {
    Reading { v, how, escape_only: false }
}

fn escape_reading(v: f64, how: &'static str) -> Reading {
    Reading { v, how, escape_only: true }
}

/// Whether `a`'s leading non-alphanumeric symbol/rule glyph sits far inside its
/// advance box (e.g. a monospace `|` centred in a wide em-cell), so the advance
/// origin is empty whitespace and the reader sees only the glyph's ink edge.
fn large_left_bearing(a: &Atom) -> bool {
    a.text.as_ref().is_some_and(|t| {
        t.starts.first().is_some_and(|g| {
            !g.first_letter && !g.ch.is_alphanumeric() && g.ink - g.origin >= 4.0 && g.ink - g.origin >= 0.15 * t.font_size
        })
    })
}

/// Whether `a` is an icon-sized SVG measured by its vector `drawn bbox`:
/// SVG viewBox padding and stroke asymmetry make `drawn bbox` noisy against
/// text and adjacent surfaces at 1x.
fn is_svg_drawn_icon(a: &Atom) -> bool {
    a.kind == Kind::Media && a.how == "drawn bbox" && a.rect.w() <= 64.0 && a.rect.h() <= 64.0
}

fn is_compact_swatch(a: &Atom) -> bool {
    a.kind == Kind::Surface && a.rect.w() <= 14.0 && a.rect.h() <= 14.0
}

/// A structural container, card, panel, or media block (`>= 120x36px`),
/// distinct from text lines, inline badges, and compact nav pills whose
/// 8-16px left offsets are routinely intentional indentation or padding.
fn is_structural_box(a: &Atom) -> bool {
    !a.is_text() && a.rect.w() >= 120.0 && a.rect.h() >= 36.0
}

/// The readings of `edge` on `a`, and whether `a` aligns by that edge
/// (strong) or only might (weak: a miss on it counts only beside an
/// established line or a partner of the same size).
fn readings(a: &Atom, edge: Edge) -> (Vec<Reading>, bool) {
    if a.abs_x && edge.horizontal() {
        return (Vec::new(), false);
    }
    if is_svg_drawn_icon(a) {
        return (Vec::new(), false);
    }
    // Small hand-drawn emblems/crests measured by opaque-pixel bbox can be
    // optically asymmetric by 1-3px inside a centred square box.
    if edge == Edge::CentreX && a.kind == Kind::Media && a.how == "opaque pixels" && a.rect.w() <= 64.0 && a.rect.h() <= 64.0 {
        return (Vec::new(), false);
    }
    let r = a.rect;
    let how = a.how;
    match (&a.text, edge) {
        (Some(t), Edge::Left) => {
            let explicit_other = matches!(t.align.as_str(), "right" | "end" | "-webkit-right" | "center" | "-webkit-center");
            let strong = !explicit_other && (matches!(t.align.as_str(), "left" | "start" | "justify" | "-webkit-left" | "") || a.shrink_wrapped());
            if !strong {
                return (Vec::new(), false);
            }
            if large_left_bearing(a) {
                if let Some(g) = t.starts.first() {
                    return (vec![reading(g.ink, "glyph ink")], true);
                }
            }
            let mut v = vec![reading(r.l, "glyph origin")];
            for g in &t.starts {
                if g.first_letter {
                    v.push(reading(g.origin, "first letter after punctuation"));
                    v.push(reading(g.ink, "first letter ink"));
                } else {
                    v.push(reading(g.ink, "glyph ink"));
                }
            }
            (v, true)
        }
        (Some(t), Edge::Right) => {
            let strong = matches!(t.align.as_str(), "right" | "end" | "-webkit-right");
            if strong {
                let mut v = vec![reading(r.r, "glyph end")];
                if let Some((_, ink)) = t.end {
                    v.push(reading(ink, "glyph ink"));
                }
                return (v, true);
            }
            if a.shrink_wrapped() {
                // Stacked shrink-wrapped items whose right edges already align
                // (e.g. right-aligned flex column values `418ms` / `+165%`)
                // escape `align.left` without emitting false `align.right` misses.
                let mut v = vec![escape_reading(r.r, "glyph end")];
                if let Some((_, ink)) = t.end {
                    v.push(escape_reading(ink, "glyph ink"));
                }
                return (v, false);
            }
            (Vec::new(), false)
        }
        (Some(t), Edge::CentreX) => {
            if !a.centred_x {
                return (Vec::new(), false);
            }
            let mut v = vec![reading(r.cx(), "glyph centre")];
            if let (Some(f), Some((_, ink))) = (t.starts.first(), t.end) {
                v.push(reading((f.ink + ink) / 2.0, "ink centre"));
            }
            (v, true)
        }
        (Some(t), Edge::Baseline) => (vec![reading(t.baseline, "baseline")], true),
        (Some(t), Edge::CentreY) => {
            let mut v = vec![reading(t.baseline - t.cap_height / 2.0, "cap-height middle")];
            if !t.all_caps {
                v.push(escape_reading(t.baseline - t.x_height / 2.0, "x-height middle"));
            }
            (v, true)
        }
        (Some(t), Edge::Top) => (
            vec![reading(r.t, "line top"), reading(t.baseline - t.cap_height, "cap top")],
            false,
        ),
        (Some(_), Edge::Bottom) => (Vec::new(), false),
        (None, Edge::Left) => (vec![reading(r.l, how)], true),
        (None, Edge::Right) => (vec![reading(r.r, how)], false),
        (None, Edge::CentreX) => {
            if a.centred_x {
                (vec![reading(r.cx(), how)], true)
            } else {
                (Vec::new(), false)
            }
        }
        (None, Edge::Top) => (vec![reading(r.t, how)], true),
        (None, Edge::Bottom) => (vec![reading(r.b, how)], false),
        (None, Edge::CentreY) => (vec![reading(r.cy(), how)], r.h() <= 64.0),
        (None, Edge::Baseline) => (Vec::new(), false),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Relation {
    Column,
    Row,
}

/// How two atoms are related, if they are: stacked in one column or side by
/// side in one row, inside the same visual container, near each other.
fn relation(a: &Atom, b: &Atom) -> Option<(Relation, f64)> {
    if (a.kind == Kind::Media && (a.how == "marker box" || a.how == "chart frame"))
        || (b.kind == Kind::Media && (b.how == "marker box" || b.how == "chart frame"))
    {
        return None;
    }
    let same_el_icon_label = a.el == b.el
        && ((a.kind == Kind::Media && a.how == "glyph ink" && b.kind == Kind::Text)
            || (b.kind == Kind::Media && b.how == "glyph ink" && a.kind == Kind::Text));
    if (!same_el_icon_label && (a.el == b.el || a.contains(b) || b.contains(a)))
        || (a.decor && !is_compact_swatch(a))
        || (b.decor && !is_compact_swatch(b))
        || a.container != b.container
        || a.landmark != b.landmark
        || ((a.interior_cell || b.interior_cell) && a.table != b.table)
    {
        return None;
    }
    let (ra, rb) = (a.rect, b.rect);
    let font = a.font_size().max(b.font_size());
    let is_glyph_icon = (a.kind == Kind::Media && a.how == "glyph ink") || (b.kind == Kind::Media && b.how == "glyph ink");
    let vgap = ra.t.max(rb.t) - ra.b.min(rb.b);
    let hoverlap = ra.r.min(rb.r) - ra.l.max(rb.l);
    if !is_glyph_icon && vgap >= -1.0 && vgap <= (3.0 * font).clamp(48.0, 160.0) && hoverlap > 0.0 {
        return Some((Relation::Column, vgap.max(0.0)));
    }
    let hgap = ra.l.max(rb.l) - ra.r.min(rb.r);
    let voverlap = ra.b.min(rb.b) - ra.t.max(rb.t);
    if hgap >= -1.0 && hgap <= (2.5 * font).clamp(40.0, 120.0) && voverlap >= 0.4 * ra.h().min(rb.h()) {
        return Some((Relation::Row, hgap.max(0.0)));
    }
    None
}

fn edges_for(rel: Relation, a: &Atom, b: &Atom) -> &'static [Edge] {
    match rel {
        Relation::Column => &[Edge::Left, Edge::Right, Edge::CentreX],
        Relation::Row => match (a.is_text(), b.is_text()) {
            (true, true) => &[Edge::Baseline],
            (true, false) | (false, true) => {
                let (text, other) = if a.is_text() { (a, b) } else { (b, a) };
                let single_line = text.text.as_ref().map(|t| t.lines == 1).unwrap_or(true);
                if single_line && other.rect.h() <= 2.5 * text.font_size().max(12.0) {
                    &[Edge::CentreY]
                } else {
                    &[Edge::Top]
                }
            }
            (false, false) => &[Edge::Top, Edge::Bottom, Edge::CentreY],
        },
    }
}

/// Which readings of two text blocks may be compared: an advance with an
/// advance and ink with ink. One block's ink against the other's origin
/// would line up whenever a side bearing happens to equal the miss.
fn family(how: &str) -> u8 {
    match how {
        "glyph origin" | "first letter after punctuation" | "glyph end" | "glyph centre" => 1,
        "glyph ink" | "first letter ink" | "ink centre" => 2,
        _ => 0,
    }
}

/// The comparable pairs of readings: `(nearest, reported)`. The nearest
/// decides whether the two line up at all (including escape-only readings);
/// the reported one is the move, which prefers advances (and boxes) over ink,
/// since text is set by its advance and ink differs from glyph to glyph by
/// design.
fn closest(ra: &[Reading], rb: &[Reading]) -> (f64, Option<(Reading, Reading, f64)>) {
    let mut nearest = f64::INFINITY;
    let mut best: Option<((bool, f64), (Reading, Reading, f64))> = None;
    for x in ra {
        for y in rb {
            let (fx, fy) = (family(x.how), family(y.how));
            if fx != 0 && fy != 0 && fx != fy {
                continue;
            }
            let d = (x.v - y.v).abs();
            nearest = nearest.min(d);
            if x.escape_only || y.escape_only {
                continue;
            }
            let key = (fx == 2 || fy == 2, d);
            if best.as_ref().map(|(k, _)| key.0 < k.0 || (key.0 == k.0 && key.1 < k.1)).unwrap_or(true) {
                best = Some((key, (*x, *y, d)));
            }
        }
    }
    (nearest, best.map(|(_, b)| b))
}

/// How many nearby atoms of `group` hold the line at `v` on `edge`, not
/// counting `skip`. Bounding support to a 240px neighbourhood prevents an
/// unrelated section thousands of pixels away on `body` from manufacturing
/// line support for an isolated pair.
fn support(atoms: &[Atom], group: &[usize], edge: Edge, at: Reading, ref_rect: R, skip: &[usize]) -> usize {
    let f = family(at.how);
    group
        .iter()
        .filter(|i| !skip.contains(i))
        .filter(|&&i| {
            let o = atoms[i].rect;
            if edge.horizontal() {
                let vgap = (o.t.max(ref_rect.t) - o.b.min(ref_rect.b)).max(0.0);
                let hoverlap = o.r.min(ref_rect.r) - o.l.max(ref_rect.l);
                if vgap > 240.0 || hoverlap <= 0.0 {
                    return false;
                }
            } else {
                let hgap = (o.l.max(ref_rect.l) - o.r.min(ref_rect.r)).max(0.0);
                let voverlap = o.b.min(ref_rect.b) - o.t.max(ref_rect.t);
                if hgap > 240.0 || voverlap <= 0.0 {
                    return false;
                }
            }
            readings(&atoms[i], edge).0.iter().any(|r| {
                let g = family(r.how);
                (f == 0 || g == 0 || f == g) && (r.v - at.v).abs() <= SAME_LINE
            })
        })
        .count()
}

/// A near-miss before it is dressed as a finding.
#[derive(Debug, Clone)]
pub struct Miss {
    pub edge: Edge,
    pub grid: bool,
    pub mover: usize,
    pub anchor: usize,
    pub mover_at: (f64, &'static str),
    pub anchor_at: (f64, &'static str),
    pub support: usize,
    pub why: String,
}

impl Miss {
    /// Signed: where the mover's edge must go minus where it is.
    pub fn delta(&self) -> f64 {
        self.anchor_at.0 - self.mover_at.0
    }
    pub fn direction(&self) -> &'static str {
        match (self.edge.horizontal(), self.delta() > 0.0) {
            (true, true) => "right",
            (true, false) => "left",
            (false, true) => "down",
            (false, false) => "up",
        }
    }
}

/// What the analysis looked at.
#[derive(Debug, Clone, Default)]
pub struct Counts {
    pub pairs_compared: usize,
    pub pairs_aligned: usize,
    pub patterns_skipped: usize,
}

fn describe(rel: Relation, gap: f64, container: &str) -> String {
    let inside = if container.is_empty() { "on the page".to_string() } else { format!("inside {container}") };
    match rel {
        Relation::Column => format!("stacked in one column, {}px apart, {inside}", r1(gap)),
        Relation::Row => format!("side by side in one row, {}px apart, {inside}", r1(gap)),
    }
}

/// Whether `idx` sits immediately to the right of a sibling on the same
/// horizontal row under the same parent (e.g. a subtitle after a heading, or
/// the second item in a flex row whose `x` depends on what precedes it).
fn has_row_predecessor(atoms: &[Atom], group: &[usize], idx: usize) -> bool {
    let a = &atoms[idx];
    let a_parent = a.ancestors.last();
    group.iter().copied().any(|k| {
        if k == idx {
            return false;
        }
        let s = &atoms[k];
        if s.el == a.el || s.ancestors.last() != a_parent || a.contains(s) || s.contains(a) || (s.kind == Kind::Media && s.how == "glyph ink") {
            return false;
        }
        let hgap = a.rect.l - s.rect.r;
        let voverlap = a.rect.b.min(s.rect.b) - a.rect.t.max(s.rect.t);
        hgap >= -1.0 && hgap <= 32.0 && voverlap >= 0.4 * a.rect.h().min(s.rect.h())
    })
}

/// Relate, compare, report. `container_name` names a container for the
/// `why` line. Deterministic: same atoms, same misses, same order.
pub fn analyze(atoms: &[Atom], container_name: &dyn Fn(ElId) -> String) -> (Vec<Miss>, Counts) {
    analyze_with_rows(atoms, &[], container_name)
}

fn analyze_with_rows(atoms: &[Atom], rows: &[LayoutRow], container_name: &dyn Fn(ElId) -> String) -> (Vec<Miss>, Counts) {
    let n = atoms.len();
    let mut groups: BTreeMap<ElId, Vec<usize>> = BTreeMap::new();
    for (i, a) in atoms.iter().enumerate() {
        groups.entry(a.container).or_default().push(i);
    }
    let mut counts = Counts::default();
    let mut found: Vec<Miss> = Vec::new();
    for i in 0..n {
        for j in (i + 1)..n {
            let (a, b) = (&atoms[i], &atoms[j]);
            let Some((rel, gap)) = relation(a, b) else { continue };
            counts.pairs_compared += 1;
            let group = &groups[&a.container];
            let pair_rect = a.rect.union(&b.rect);
            let mut aligned = false;
            let mut best: Option<(Edge, Reading, Reading, f64, bool)> = None;
            for &edge in edges_for(rel, a, b) {
                // A list's indent against the text that leads it is the design.
                if rel == Relation::Column && edge == Edge::Left && a.list_item() != b.list_item() {
                    aligned = true;
                    break;
                }
                // Inline text placed immediately after its parent's own text
                // (e.g. a trailing count after a heading) and micro surfaces
                // (tiny 3-6px readiness bar ticks) are not column edges.
                if rel == Relation::Column
                    && matches!(edge, Edge::Left | Edge::Right)
                    && (follows_parent_text(atoms, a)
                        || follows_parent_text(atoms, b)
                        || is_micro_surface(a)
                        || is_micro_surface(b))
                {
                    continue;
                }
                // If either stacked item is centred horizontally and their
                // centres already meet (e.g. a centred rail item below a
                // full-width rail header), they are intentionally centred.
                if rel == Relation::Column
                    && edge == Edge::CentreX
                    && (a.centred_x || b.centred_x)
                    && (a.rect.cx() - b.rect.cx()).abs() < MIN_CENTRE_DELTA
                {
                    aligned = true;
                    break;
                }
                // Baseline comparison applies to tight, single-line typographic
                // lockups (`gap <= 32px`, `ratio <= 3.0`), not multi-line
                // descriptions or widely separated columns; mixed-size peers
                // whose centres meet are intentionally vertically centred.
                if edge == Edge::Baseline {
                    if gap > 32.0 {
                        continue;
                    }
                    let (Some(ta), Some(tb)) = (&a.text, &b.text) else { continue };
                    if ta.single_symbol || tb.single_symbol || ta.lines != 1 || tb.lines != 1 {
                        continue;
                    }
                    let (fa, fb) = (ta.font_size, tb.font_size);
                    let ratio = fa.max(fb) / fa.min(fb).max(1.0);
                    if ratio > 3.0 {
                        continue;
                    }
                    if (fa - fb).abs() >= 2.0 {
                        let ca = ta.baseline - ta.cap_height / 2.0;
                        let cb = tb.baseline - tb.cap_height / 2.0;
                        if (ca - cb).abs() < MIN_CENTRE_DELTA || (a.rect.cy() - b.rect.cy()).abs() < MIN_CENTRE_DELTA {
                            aligned = true;
                            break;
                        }
                    }
                }
                // Text vs non-text centre-y only compares compact icon glyphs
                // or status swatches against cap-height middle (not padded CTA
                // buttons beside nav text links, whose CSS line-box centring
                // legitimately differs from cap middle by 1-2.5px).
                if edge == Edge::CentreY && (a.is_text() != b.is_text()) {
                    let other = if a.is_text() { b } else { a };
                    let compact = (other.kind == Kind::Media && other.how == "glyph ink") || is_compact_swatch(other);
                    if !compact {
                        continue;
                    }
                    // When CSS flex/inline-flex centres a compact status dot/bar
                    // on the text's line-box centre, a tiny font-metric/descender
                    // offset (< 1.5px from cap/x-height middle) is not a layout bug.
                    if is_compact_swatch(other) && (a.rect.cy() - b.rect.cy()).abs() <= 0.75 {
                        let (ra, _) = readings(a, edge);
                        let (rb, _) = readings(b, edge);
                        let (nearest, _) = closest(&ra, &rb);
                        if nearest <= 1.5 {
                            aligned = true;
                            break;
                        }
                    }
                }
                // Top, bottom, and box-to-box centre-y alignment only apply to
                // peers of comparable height (not a 115px card vs a 22px chip);
                // row top ignores short inline badges/chips (`h < 32px`) whose
                // padding shifts their top box relative to baseline-aligned text.
                if matches!(edge, Edge::Top | Edge::Bottom) || (edge == Edge::CentreY && !a.is_text() && !b.is_text()) {
                    if edge == Edge::Top
                        && a.is_text() != b.is_text()
                        && (a.rect.h() - b.rect.h()).abs() >= 2.0
                        && (a.rect.cy() - b.rect.cy()).abs() < MIN_CENTRE_DELTA
                    {
                        aligned = true;
                        break;
                    }
                    let h_ratio = a.rect.h().max(b.rect.h()) / a.rect.h().min(b.rect.h()).max(1.0);
                    if h_ratio > 2.5
                        || (edge == Edge::Bottom && a.kind != b.kind)
                        || (matches!(edge, Edge::Top | Edge::Bottom) && a.rect.h().min(b.rect.h()) < 32.0)
                    {
                        continue;
                    }
                }
                let (ra, sa) = readings(a, edge);
                let (rb, sb) = readings(b, edge);
                let (nearest, reported) = closest(&ra, &rb);
                let right_escape_same_width = edge == Edge::Right && reported.is_none() && (a.rect.w() - b.rect.w()).abs() < 1.0;
                if nearest < edge.min_delta() && !right_escape_same_width {
                    aligned = true;
                    break;
                }
                let Some((x, y, d)) = reported else { continue };
                let same_size = if edge.horizontal() { (a.rect.w() - b.rect.w()).abs() < 1.0 } else { (a.rect.h() - b.rect.h()).abs() < 1.0 };
                let max_sup = support(atoms, group, edge, x, pair_rect, &[i, j]).max(support(atoms, group, edge, y, pair_rect, &[i, j]));
                // An item sitting after a sibling on a horizontal flex row has
                // its left edge driven by that sibling's width, not a column
                // margin, unless an established column line already sits there.
                if rel == Relation::Column
                    && edge == Edge::Left
                    && max_sup == 0
                    && (has_row_predecessor(atoms, group, i) || has_row_predecessor(atoms, group, j))
                {
                    continue;
                }
                // Centre-x requires both sides to be centre-aligned; other weak
                // edges count beside a same-size partner or an established line.
                let eligible = if edge == Edge::CentreX {
                    sa && sb
                } else {
                    (sa && sb) || same_size || max_sup >= 1
                };
                // Tight optical side-bearing miss: advance boxes align (<= 2px),
                // but one leading glyph sits far inside empty advance space
                // (e.g. monospace `|` above `T`).
                let optical_bearing = rel == Relation::Column
                    && edge == Edge::Left
                    && gap <= 24.0
                    && (large_left_bearing(a) != large_left_bearing(b))
                    && (a.rect.l - b.rect.l).abs() <= 2.0;
                // Relation-aware max delta: established clusters (`max_sup >= 1`,
                // i.e. support >= 2) allow up to MAX_CLUSTER_DELTA (16px) for
                // structural boxes outside tables (preventing 8-16px text/nav/
                // table indents from firing as misalignments); optical
                // side-bearing misses allow up to 18px; centre-y up to
                // MAX_DELTA + 2px when escape reading is within window.
                let cluster_structural = max_sup >= 1
                    && a.table.is_none()
                    && b.table.is_none()
                    && match edge {
                        Edge::Left | Edge::Right | Edge::CentreX => is_structural_box(a) || is_structural_box(b),
                        Edge::Top | Edge::Bottom => is_structural_box(a) && is_structural_box(b),
                        _ => false,
                    };
                let within_window = d <= MAX_DELTA
                    || (cluster_structural && d <= MAX_CLUSTER_DELTA)
                    || (edge == Edge::CentreY && nearest <= MAX_DELTA && d <= MAX_DELTA + 2.0)
                    || (optical_bearing && d <= 18.0);
                if eligible && within_window && best.map(|bst| d < bst.3).unwrap_or(true) {
                    best = Some((edge, x, y, d, optical_bearing));
                }
            }
            if aligned {
                counts.pairs_aligned += 1;
                continue;
            }
            let Some((edge, x, y, _, optical_bearing)) = best else { continue };
            let sup_a = support(atoms, group, edge, x, pair_rect, &[i, j]);
            let sup_b = support(atoms, group, edge, y, pair_rect, &[i, j]);
            // A horizontal legend/status row of repeated `icon + label` items
            // (e.g. `■ CRIT  ■ WARN  ■ OK`) inside one container puts every icon
            // on one `cy` line and every label on another; that is a repeated
            // centring defect, not two deliberate staggered columns.
            let icon_label_centrey = edge == Edge::CentreY
                && ((a.kind == Kind::Media && a.how == "glyph ink" && b.is_text())
                    || (b.kind == Kind::Media && b.how == "glyph ink" && a.is_text())
                    || (is_compact_swatch(a) && b.is_text())
                    || (is_compact_swatch(b) && a.is_text()));
            if !optical_bearing && !icon_label_centrey && sup_a >= 1 && sup_b >= 1 {
                counts.patterns_skipped += 1;
                continue;
            }
            // The one holding fewer others on its line moves; then the
            // smaller; then the later in the document (for an optical
            // side-bearing miss, the inset glyph moves to meet normal ink;
            // for an icon+label legend miss, the icon/swatch moves to meet text).
            let a_moves = if optical_bearing {
                large_left_bearing(a)
            } else if icon_label_centrey {
                !a.is_text()
            } else if sup_a != sup_b {
                sup_a < sup_b
            } else {
                let (aa, ab) = (a.rect.w() * a.rect.h(), b.rect.w() * b.rect.h());
                if (aa - ab).abs() > 1.0 { aa < ab } else { a.order > b.order }
            };
            let (mover, anchor, mr, ar, sup) = if a_moves { (i, j, x, y, sup_b) } else { (j, i, y, x, sup_a) };
            // A painted, padded box that would move, whose own leading content
            // already meets the anchor (or meets the anchor box's own leading
            // content), is lined up by that content (a header or footer band
            // over a card's body, or a full-bleed band over a padded card).
            // Likewise, a full-bleed band spanning both inner walls of a shared
            // enclosing card and a padded item inset inside that card belong to
            // different layers (wall vs padded body), so neither should be
            // pulled onto the other's wall/inset line.
            if content_meets(atoms, &atoms[mover], edge, ar.v)
                || contents_meet(atoms, &atoms[mover], &atoms[anchor], edge)
                || full_bleed_band_in_container(atoms, &atoms[mover], &atoms[anchor], edge)
                || full_bleed_band_in_container(atoms, &atoms[anchor], &atoms[mover], edge)
            {
                continue;
            }
            let delta_abs = (ar.v - mr.v).abs();
            // Above MAX_DELTA, the widened 16px cluster window applies only
            // when the outlier itself is a structural box (`>= 120x36px`), not
            // an indented text line or compact nav pill. Also skip a painted
            // pill/surface hanging left of a text column when its own inner
            // text already aligns flush to that column (optical outdent, e.g.
            // active sidebar links with `padding-left` + negative margin).
            if delta_abs > MAX_DELTA && !optical_bearing && edge != Edge::CentreY {
                let ma = &atoms[mover];
                if !is_structural_box(ma) {
                    continue;
                }
                if edge == Edge::Left
                    && ma.kind == Kind::Surface
                    && atoms[anchor].is_text()
                    && atoms.iter().any(|o| {
                        (o.is_text() || o.kind == Kind::Media)
                            && (o.el == ma.el || o.ancestors.contains(&ma.el))
                            && (o.rect.l - ar.v).abs() <= 4.0
                    })
                {
                    continue;
                }
            }
            // Silence-first gate on unsupported 1-vs-1 pairs: without a third
            // peer confirming an established line, micro-offsets below
            // MIN_SOLO_DELTA do not read as defects at 1x. Solo centre-y only
            // fires for compact icon glyphs or swatches beside a label.
            if sup == 0 && !optical_bearing {
                if edge == Edge::CentreY {
                    let compact = |at: &Atom| (at.kind == Kind::Media && at.how == "glyph ink") || is_compact_swatch(at);
                    if !compact(a) && !compact(b) {
                        continue;
                    }
                } else if delta_abs < MIN_SOLO_DELTA {
                    continue;
                }
            }
            found.push(Miss {
                edge,
                grid: false,
                mover,
                anchor,
                mover_at: (mr.v, mr.how),
                anchor_at: (ar.v, ar.how),
                support: sup + 1,
                why: describe(rel, gap, &container_name(atoms[mover].container)),
            });
        }
    }
    // One per element and axis: same-element icon+label pairing first, then
    // the best-held anchor, then the smallest move.
    found.sort_by(|p, q| {
        let p_same = atoms[p.mover].el == atoms[p.anchor].el;
        let q_same = atoms[q.mover].el == atoms[q.anchor].el;
        (p.mover, p.edge.horizontal())
            .cmp(&(q.mover, q.edge.horizontal()))
            .then(q_same.cmp(&p_same))
            .then(q.support.cmp(&p.support))
            .then(p.delta().abs().total_cmp(&q.delta().abs()))
            .then(p.anchor.cmp(&q.anchor))
    });
    found.dedup_by(|q, p| p.mover == q.mover && p.edge.horizontal() == q.edge.horizontal());
    grid_pass(atoms, &groups, &mut found);
    grid_right_pass(atoms, &groups, &mut found);
    chart_and_row_right_pass(atoms, &groups, container_name, &mut found);
    column_top_pass(atoms, rows, container_name, &mut found);
    marker_heading_pass(atoms, container_name, &mut found);
    found.retain(|m| m.delta().abs() >= MIN_REPORT_DELTA);
    found.sort_by(|p, q| {
        let (a, b) = (&atoms[p.mover].rect, &atoms[q.mover].rect);
        a.t.total_cmp(&b.t).then(a.l.total_cmp(&b.l)).then(p.edge.cmp(&q.edge))
    });
    (found, counts)
}

/// The element a box hangs from in the DOM: the last of its ancestors.
fn parent_of(a: &Atom) -> Option<ElId> {
    a.ancestors.last().copied()
}

/// Set inline after its parent's own text on the same line (a tag after a
/// name of varying width): where it starts is that text's width.
fn follows_parent_text(atoms: &[Atom], a: &Atom) -> bool {
    let Some(p) = parent_of(a) else { return false };
    atoms.iter().any(|o| {
        o.is_text() && o.el == p && o.rect.r <= a.rect.l + 1.0 && o.rect.b.min(a.rect.b) - o.rect.t.max(a.rect.t) > 0.0
    })
}

/// Text inside its own painted pill or badge: the pill's border is the edge
/// a reader lines up, not the text in its padding.
fn text_in_own_pill(atoms: &[Atom], a: &Atom) -> bool {
    a.is_text() && atoms.iter().any(|o| o.kind == Kind::Surface && o.el == a.el && o.rect.l < a.rect.l - 1.0 && o.rect.h() < 32.0)
}

/// Leading inset content edge of a painted `surface` along `edge` (ignoring
/// full-bleed decorative hairlines/rules that span the surface's width or height).
fn leading_content_edge(atoms: &[Atom], surface: &Atom, edge: Edge) -> Option<f64> {
    if surface.kind != Kind::Surface || !matches!(edge, Edge::Left | Edge::Right | Edge::Top) {
        return None;
    }
    let is_full_bleed_rule = |o: &Atom| {
        o.kind == Kind::Surface
            && ((o.rect.h() <= 6.0 && o.rect.w() >= surface.rect.w() - 4.0)
                || (o.rect.w() <= 6.0 && o.rect.h() >= surface.rect.h() - 4.0))
    };
    let mut lead: Option<f64> = None;
    for o in atoms {
        let inside_surface = (o.el == surface.el && o.kind != Kind::Surface) || o.ancestors.contains(&surface.el);
        if !inside_surface || is_full_bleed_rule(o) {
            continue;
        }
        let v = match edge {
            Edge::Left => o.rect.l,
            Edge::Right => o.rect.r,
            Edge::Top => o.rect.t,
            _ => continue,
        };
        let strictly_inset = match edge {
            Edge::Left => v > surface.rect.l + 1.0,
            Edge::Right => v < surface.rect.r - 1.0,
            Edge::Top => v > surface.rect.t + 1.0,
            _ => false,
        };
        // Skip full-bleed child surfaces flush with `surface`'s own edge (e.g.
        // a card header band inside a panel) and full-bleed decorative overlays,
        // while keeping inset leading marks/icons/bars inside a padded band.
        if (o.kind == Kind::Surface || (o.decor && o.kind != Kind::Media)) && !strictly_inset {
            continue;
        }
        lead = Some(match (lead, edge) {
            (None, _) => v,
            (Some(cur), Edge::Left | Edge::Top) => cur.min(v),
            (Some(cur), Edge::Right) => cur.max(v),
            (Some(cur), _) => cur,
        });
    }
    lead
}

/// A painted box whose own leading content (text, icon/media, inset mark, or
/// inner control box — ignoring full-bleed decorative rules/hairlines) already
/// sits on `at` along `edge`: the box's edge is its padding or bleed, and what
/// a reader lines up is the content (a header/footer band over a card's body,
/// a sticky bleed toolbar over a grid).
fn content_meets(atoms: &[Atom], surface: &Atom, edge: Edge, at: f64) -> bool {
    let Some(lead) = leading_content_edge(atoms, surface, edge) else { return false };
    let tol = edge.min_delta().max(1.0);
    (lead - at).abs() < tol
}

/// Two stacked painted surfaces (e.g. a full-bleed notice band above a padded
/// card) whose own inset leading content already aligns on the same line.
fn contents_meet(atoms: &[Atom], a: &Atom, b: &Atom, edge: Edge) -> bool {
    if a.kind != Kind::Surface || b.kind != Kind::Surface {
        return false;
    }
    let (Some(la), Some(lb)) = (leading_content_edge(atoms, a, edge), leading_content_edge(atoms, b, edge)) else {
        return false;
    };
    let inset_a = match edge {
        Edge::Left => la > a.rect.l + 1.0,
        Edge::Right => la < a.rect.r - 1.0,
        Edge::Top => la > a.rect.t + 1.0,
        _ => false,
    };
    let inset_b = match edge {
        Edge::Left => lb > b.rect.l + 1.0,
        Edge::Right => lb < b.rect.r - 1.0,
        Edge::Top => lb > b.rect.t + 1.0,
        _ => false,
    };
    inset_a && inset_b && (la - lb).abs() < edge.min_delta().max(1.0)
}

/// True when `band` is a full-bleed painted header/footer/divider band flush
/// with both horizontal walls of an enclosing painted surface that also
/// contains `inset`, while `inset` is strictly inset inside that container
/// along `edge`. Comparing the two would either pull `band` off its card wall
/// or strip `inset`'s container padding; any inner text misalignment is judged
/// on the text atoms directly instead.
fn full_bleed_band_in_container(atoms: &[Atom], band: &Atom, inset: &Atom, edge: Edge) -> bool {
    if band.kind != Kind::Surface || !matches!(edge, Edge::Left | Edge::Right) {
        return false;
    }
    atoms.iter().any(|outer| {
        if outer.kind != Kind::Surface
            || !band.ancestors.contains(&outer.el)
            || !inset.ancestors.contains(&outer.el)
        {
            return false;
        }
        let flush_l = (band.rect.l - outer.rect.l).abs() <= 2.5;
        let flush_r = (band.rect.r - outer.rect.r).abs() <= 2.5;
        if !(flush_l && flush_r) {
            return false;
        }
        match edge {
            Edge::Left => inset.rect.l > outer.rect.l + 3.0,
            Edge::Right => inset.rect.r < outer.rect.r - 3.0,
            _ => false,
        }
    })
}

// ── across regions ─────────────────────────────────────────────────────
//
// The sibling window (0.5 to 4 px, 16 px for clusters) never compares a top
// bar with the page under it, a sidebar with the bar beside it, or one card
// with the next. Cross-region misalignments (often 8 to 50 px) include the top
// bar's first control off the page's content column, the sidebar's logo off
// the bar's centre line, icon rows whose labels start at different x, and
// cards in a row whose footers don't share a line. Each rule here needs the
// structure to say the two were meant to meet, so a bigger window doesn't
// bring back unrelated neighbours.

/// Furthest a cross-region miss may be and still read as meant to meet.
const MAX_REGION_DELTA: f64 = 56.0;
/// Least a cross-region miss must be to be worth reporting.
const MIN_REGION_DELTA: f64 = 2.0;

fn inside(a: &Atom, el: ElId) -> bool {
    a.el == el || a.ancestors.contains(&el)
}

/// Something a reader lines up by: text, or a picture or icon. A hidden-from-
/// assistive-tech icon still counts when it is a control's (inside a button
/// or link); elsewhere aria-hidden marks decoration.
fn content(dom: &dyn Dom, a: &Atom) -> bool {
    let control_icon = || a.ancestors.iter().any(|&e| matches!(dom.tag_name(e).to_ascii_lowercase().as_str(), "button" | "a"));
    (a.is_text() || (a.kind == Kind::Media && a.how != "marker box" && a.how != "chart frame")) && (!a.decor || (a.kind == Kind::Media && control_icon()))
}

fn own_shape(dom: &dyn Dom, el: ElId) -> String {
    format!(
        "{}.{}",
        dom.tag_name(el).to_ascii_lowercase(),
        dom.attr(el, "class").unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(".")
    )
}

fn region_pass(dom: &dyn Dom, atoms: &[Atom], found: &mut Vec<Miss>) {
    let tag = |el: ElId| dom.tag_name(el).to_ascii_lowercase();
    let (sx, sy) = (dom.scroll_x(), dom.scroll_y());
    let doc_rect = |el: ElId| {
        let r = dom.rect(el);
        R { l: r.left + sx, t: r.top + sy, r: r.right + sx, b: r.bottom + sy }
    };
    let has_ancestor_tag = |el: ElId, names: &[&str]| {
        std::iter::successors(dom.parent(el), |&p| dom.parent(p)).any(|p| names.contains(&tag(p).as_str()))
    };
    let first_with_tag = |t: &str| atoms.iter().flat_map(|a| a.ancestors.iter().copied()).find(|&e| tag(e) == t);
    // Only a page-level banner <header> (outside <main>, <article>, <section>,
    // <aside>, <nav>) counts as the shell's top bar, never a card/article header.
    let header = atoms
        .iter()
        .flat_map(|a| a.ancestors.iter().copied())
        .find(|&e| tag(e) == "header" && !has_ancestor_tag(e, &["main", "article", "section", "aside", "nav"]));
    let (aside, main) = (first_with_tag("aside"), first_with_tag("main"));
    let push = |found: &mut Vec<Miss>, edge: Edge, mover: usize, anchor: usize, mv: (f64, &'static str), av: (f64, &'static str), why: &str| {
        let d = (mv.0 - av.0).abs();
        if (MIN_REGION_DELTA..=MAX_REGION_DELTA).contains(&d) && !found.iter().any(|f| f.mover == mover && f.edge.horizontal() == edge.horizontal()) {
            found.push(Miss { edge, grid: false, mover, anchor, mover_at: mv, anchor_at: av, support: 1, why: why.into() });
        }
    };
    let left_of = |i: usize| readings(&atoms[i], Edge::Left).0.first().map(|r| (r.v, r.how));
    // 1. The top bar's first control starts on the page's content column.
    if let (Some(h), Some(m)) = (header, main) {
        let hr = doc_rect(h);
        let lead = (0..atoms.len()).filter(|&i| inside(&atoms[i], h) && content(dom, &atoms[i])).min_by(|&p, &q| atoms[p].rect.l.total_cmp(&atoms[q].rect.l));
        // The page's title: its first h1, else its first h2 (a notice line
        // above it isn't the content column), including text nested in a span/link.
        let heading = |level: &str| {
            (0..atoms.len())
                .filter(|&i| {
                    inside(&atoms[i], m)
                        && atoms[i].is_text()
                        && !atoms[i].decor
                        && !inside(&atoms[i], h)
                        && (tag(atoms[i].el) == level || atoms[i].ancestors.iter().any(|&e| tag(e) == level))
                })
                .min_by_key(|&i| atoms[i].order)
        };
        let title = heading("h1").or_else(|| heading("h2"));
        if let (Some(l), Some(t)) = (lead, title) {
            let over = atoms[t].rect.l >= hr.l - 1.0 && atoms[t].rect.l <= hr.r;
            if over && atoms[t].rect.t > atoms[l].rect.b {
                // Control icons (`drawn bbox` SVGs) return empty `readings()`,
                // so fall back to their measured box left edge.
                let lv = left_of(l).unwrap_or((atoms[l].rect.l, atoms[l].how));
                // If the heading sits inside a padded card/panel whose own outer
                // box already lines up with the top bar's first control, the bar
                // meets the content column through that card.
                let card_aligned = atoms.iter().any(|o| {
                    o.kind == Kind::Surface
                        && inside(o, m)
                        && !inside(o, h)
                        && atoms[t].ancestors.contains(&o.el)
                        && (o.rect.l - lv.0).abs() < MIN_REGION_DELTA
                });
                if !card_aligned {
                    if let Some(tv) = left_of(t) {
                        push(found, Edge::Left, l, t, lv, tv, "the top bar's first control and the page's content start on different lines");
                    }
                }
            }
        }
    }
    // 2. The sidebar's top item sits on the top bar's centre line.
    if let (Some(h), Some(a)) = (header, aside) {
        let lead = (0..atoms.len()).filter(|&i| inside(&atoms[i], h) && content(dom, &atoms[i])).min_by(|&p, &q| atoms[p].rect.l.total_cmp(&atoms[q].rect.l));
        let top = (0..atoms.len()).filter(|&i| inside(&atoms[i], a) && content(dom, &atoms[i])).min_by(|&p, &q| atoms[p].rect.t.total_cmp(&atoms[q].rect.t));
        if let (Some(l), Some(t)) = (lead, top) {
            let (lr, tr) = (atoms[l].rect, atoms[t].rect);
            let side_by_side = tr.r <= lr.l && tr.t < lr.b + MAX_REGION_DELTA && tr.b > lr.t - MAX_REGION_DELTA;
            if side_by_side {
                push(found, Edge::CentreY, t, l, (tr.cy(), "box centre"), (lr.cy(), "box centre"), "the sidebar's top item and the top bar beside it are centred on different lines");
            }
        }
    }
    // 3. Rows led by an icon or picture: the icons line up, so the labels should.
    let rows: Vec<(usize, usize)> = (0..atoms.len())
        .filter(|&t| atoms[t].is_text() && !atoms[t].decor)
        .filter_map(|t| {
            let tr = atoms[t].rect;
            (0..atoms.len())
                .filter(|&m| {
                    let mr = atoms[m].rect;
                    atoms[m].kind != Kind::Text
                        && atoms[m].landmark == atoms[t].landmark
                        && mr.r <= tr.l + 0.5
                        && tr.l - mr.r <= 24.0
                        && mr.h() <= 2.5 * atoms[t].font_size().max(12.0)
                        && mr.b.min(tr.b) - mr.t.max(tr.t) > 0.5 * mr.h().min(tr.h())
                })
                .max_by(|&p, &q| atoms[p].rect.r.total_cmp(&atoms[q].rect.r))
                .map(|m| (m, t))
        })
        .collect();
    // The row an icon and its label share: their nearest common ancestor.
    let row_of = |m: usize, t: usize| -> Option<ElId> {
        atoms[t].ancestors.iter().rev().copied().find(|e| atoms[m].el == *e || atoms[m].ancestors.contains(e))
    };
    // Rows of one list are as wide as each other; wrapped chips aren't.
    let same_list = |(m1, t1): (usize, usize), (m2, t2): (usize, usize)| match (row_of(m1, t1), row_of(m2, t2)) {
        (Some(r1), Some(r2)) => {
            let (a, b) = (doc_rect(r1), doc_rect(r2));
            (a.l - b.l).abs() <= 1.0 && (a.w() - b.w()).abs() <= 1.0 && (a.t - b.t).abs() >= a.h().min(b.h()) - 1.0
        }
        _ => false,
    };
    for &(m1, t1) in &rows {
        // Those on the same icon line within reach, and how many labels hold each x.
        let col: Vec<(usize, usize)> = rows
            .iter()
            .copied()
            .filter(|&(m2, t2)| {
                ((m2, t2) == (m1, t1) || same_list((m1, t1), (m2, t2)))
                    && (atoms[m2].rect.l - atoms[m1].rect.l).abs() <= 1.0
                    && atoms[m2].landmark == atoms[m1].landmark
                    && (atoms[t2].rect.t - atoms[t1].rect.t).abs() <= 160.0
            })
            .collect();
        if col.len() < 2 {
            continue;
        }
        let holds = |v: f64| col.iter().filter(|&&(_, t)| (atoms[t].rect.l - v).abs() <= 0.5).count();
        let mine = holds(atoms[t1].rect.l);
        if let Some(&(_, t2)) = col.iter().filter(|&&(_, t)| holds(atoms[t].rect.l) > mine || (holds(atoms[t].rect.l) == mine && t < t1)).min_by(|&&(_, p), &&(_, q)| {
            (atoms[p].rect.t - atoms[t1].rect.t).abs().total_cmp(&(atoms[q].rect.t - atoms[t1].rect.t).abs())
        }) {
            if (atoms[t2].rect.l - atoms[t1].rect.l).abs() >= MIN_REGION_DELTA {
                if let (Some(a), Some(b)) = (left_of(t1), left_of(t2)) {
                    push(found, Edge::Left, t1, t2, a, b, "rows whose icons line up but whose labels start at different x");
                }
            }
        }
    }
    // 4. Bands of one kind side by side (card footers in a row of cards) that
    // end on one line but start on different ones: one is taller than the
    // others, so the cards' footers don't line up. Match on the band's own
    // shape (not the parent card's status classes) plus equal-row parent cards.
    let bands: Vec<usize> = (0..atoms.len())
        .filter(|&i| atoms[i].kind == Kind::Surface && !atoms[i].decor && atoms[i].rect.w() >= 120.0 && atoms[i].rect.h() >= 24.0)
        .collect();
    for &c in &bands {
        let cr = atoms[c].rect;
        let Some(pc) = dom.parent(atoms[c].el) else { continue };
        let prc = doc_rect(pc);
        if cr.h() >= 0.5 * prc.h() || (cr.b - prc.b).abs() > 2.0 {
            continue;
        }
        let c_shape = own_shape(dom, atoms[c].el);
        let peers: Vec<usize> = bands
            .iter()
            .copied()
            .filter(|&o| {
                if o == c || own_shape(dom, atoms[o].el) != c_shape {
                    return false;
                }
                let or = atoms[o].rect;
                let Some(po) = dom.parent(atoms[o].el) else { return false };
                let pro = doc_rect(po);
                (or.b - cr.b).abs() <= 2.0
                    && (or.b - pro.b).abs() <= 2.0
                    && (pro.t - prc.t).abs() <= 2.0
                    && (pro.b - prc.b).abs() <= 2.0
                    && (or.w() - cr.w()).abs() <= 8.0
                    && (pro.l >= prc.r - 1.0 || pro.r <= prc.l + 1.0)
            })
            .collect();
        if peers.is_empty() {
            continue;
        }
        // Count how many bands on this row (including c) share each top line.
        let mut row_all = peers.clone();
        row_all.push(c);
        let count_at = |t: f64| row_all.iter().filter(|&&o| (atoms[o].rect.t - t).abs() <= 0.5).count();
        let my_count = count_at(cr.t);
        // Prefer an anchor with strictly more peers holding its top line; on a
        // 2-card tie (my_count == 1, best_count == 1), flag the taller footer
        // (cr.t < or.t) once so both cards aren't reported against each other.
        let anchor = peers
            .iter()
            .copied()
            .filter(|&o| {
                let oc = count_at(atoms[o].rect.t);
                (atoms[o].rect.t - cr.t).abs() >= MIN_REGION_DELTA
                    && (oc > my_count || (peers.len() == 1 && cr.t < atoms[o].rect.t))
            })
            .max_by_key(|&o| count_at(atoms[o].rect.t));
        if let Some(line) = anchor {
            push(found, Edge::Top, c, line, (cr.t, "box top"), (atoms[line].rect.t, "box top"), "bands of one kind side by side (card footers) that end on one line but start on different ones");
        }
    }
}

fn is_micro_surface(a: &Atom) -> bool {
    a.kind == Kind::Surface && ((a.rect.w() <= 14.0 && a.rect.h() <= 14.0) || a.rect.h() <= 6.0 || a.rect.w() <= 6.0)
}

/// Whether `atoms[idx]` shares its right edge with a vertically adjacent
/// neighbour (e.g. a right-aligned column of tabular durations like `5ms` / `63ms`).
fn aligned_right_with_neighbour(atoms: &[Atom], idx: usize) -> bool {
    let a = &atoms[idx];
    let ar = a.rect.r;
    atoms.iter().enumerate().any(|(k, o)| {
        if k == idx || o.el == a.el || a.contains(o) || o.contains(a) || o.landmark != a.landmark {
            return false;
        }
        if (o.rect.r - ar).abs() > SAME_LINE {
            return false;
        }
        let hoverlap = o.rect.r.min(a.rect.r) - o.rect.l.max(a.rect.l);
        let vgap = (o.rect.t.max(a.rect.t) - o.rect.b.min(a.rect.b)).max(0.0);
        hoverlap > 0.0 && vgap <= GRID_NEIGHBOUR_GAP && (o.rect.w() - a.rect.w()).abs() >= MIN_GRID_DELTA
    })
}

/// The intended grid: left edges three or more unnested elements share
/// across the page. An element just off one of those lines, stacked next to
/// a member of it, is reported against it, even across containers.
fn grid_pass(atoms: &[Atom], groups: &BTreeMap<ElId, Vec<usize>>, found: &mut Vec<Miss>) {
    let lefts: Vec<(usize, f64)> = atoms
        .iter()
        .enumerate()
        .filter(|(i, a)| {
            !a.abs_x
                && !a.decor
                && !is_micro_surface(a)
                && !(a.kind == Kind::Media && (a.how == "glyph ink" || a.how == "chart frame" || a.how == "marker box"))
                && !(!a.is_cell && has_row_predecessor(atoms, &groups[&a.container], *i))
        })
        .filter_map(|(i, a)| {
            let (r, strong) = readings(a, Edge::Left);
            if strong { r.first().map(|x| (i, x.v)) } else { None }
        })
        .collect();
    let mut sorted = lefts.clone();
    sorted.sort_by(|p, q| p.1.total_cmp(&q.1).then(p.0.cmp(&q.0)));
    let mut lines: Vec<(f64, Vec<usize>)> = Vec::new();
    for (i, v) in sorted {
        match lines.last_mut() {
            Some((lv, members)) if (v - *lv).abs() <= SAME_LINE => members.push(i),
            _ => lines.push((v, vec![i])),
        }
    }
    let dominant: Vec<&(f64, Vec<usize>)> = lines.iter().filter(|(_, m)| unnested(atoms, m) >= 3).collect();
    for &(i, own) in &lefts {
        let a = &atoms[i];
        if found.iter().any(|f| f.mover == i && f.edge.horizontal()) {
            continue;
        }
        if aligned_right_with_neighbour(atoms, i) {
            continue;
        }
        // A pill's text and an inline tag after a name are placed by something
        // other than the grid line; a badge-sized painted box isn't a column
        // of the page's grid.
        if text_in_own_pill(atoms, a) || follows_parent_text(atoms, a) || (a.kind == Kind::Surface && a.rect.h() < 24.0) {
            continue;
        }
        let (rs, _) = readings(a, Edge::Left);
        if dominant.iter().any(|(v, _)| rs.iter().any(|r| (r.v - v).abs() < MIN_GRID_DELTA)) {
            continue;
        }
        // On a line of its own that others hold too: a line, not a stray.
        if lines.iter().any(|(v, m)| m.len() >= 2 && m.contains(&i) && (v - own).abs() <= SAME_LINE) {
            continue;
        }
        let mut best: Option<(usize, Reading, f64, f64, usize)> = None;
        for (v, members) in &dominant {
            // If a painted container enclosing this atom already sits on the
            // grid line, the element is intentionally inset inside that box
            // (e.g. a tab inside an aligned tab bar), not a stray.
            if atoms.iter().any(|o| o.kind == Kind::Surface && a.ancestors.contains(&o.el) && (o.rect.l - v).abs() < MIN_EDGE_DELTA) {
                continue;
            }
            let Some(r) = rs.iter().min_by(|p, q| (p.v - v).abs().total_cmp(&(q.v - v).abs())) else { continue };
            let d = (r.v - v).abs();
            // The wider window is for boxes; a drawing (an SVG backdrop, a
            // plot) that far off a text line is not meant to meet it.
            let max_d = if a.table.is_none() && a.kind == Kind::Surface && is_structural_box(a) { MAX_CLUSTER_DELTA } else { MAX_DELTA };
            if d < MIN_GRID_DELTA || d > max_d {
                continue;
            }
            // Skip a padded/bleed surface whose own leading content already
            // sits flush on the left grid line `v` (e.g. sticky bleed toolbars
            // or optically outdented pills/cards).
            if content_meets(atoms, a, Edge::Left, *v) {
                continue;
            }
            if d > MAX_DELTA
                && a.kind == Kind::Surface
                && atoms.iter().any(|o| {
                    (o.is_text() || o.kind == Kind::Media)
                        && (o.el == a.el || o.ancestors.contains(&a.el))
                        && (o.rect.l - v).abs() <= 4.0
                })
            {
                continue;
            }
            // An interior table column (col 2..N) is auto-sized by preceding
            // column widths, not a page grid line: it only pairs with other
            // cells in the same table, never elements outside that table.
            let peer_ok = |k: usize| {
                k != i
                    && !atoms[k].contains(a)
                    && !a.contains(&atoms[k])
                    && atoms[k].list_item() == a.list_item()
                    && atoms[k].landmark == a.landmark
                    && (!atoms[k].interior_cell || atoms[k].table == a.table)
                    && (!a.interior_cell || a.table == atoms[k].table)
            };
            // Members, plus strays already reported against this line: a
            // chain of near-misses reaches the line through them, while the
            // reported anchor stays a true member sitting on the line itself.
            let mut reach: Vec<usize> = members.clone();
            reach.extend(found.iter().filter(|f| f.edge == Edge::Left && (f.anchor_at.0 - v).abs() <= SAME_LINE).map(|f| f.mover));
            let near_any = reach
                .iter()
                .copied()
                .filter(|&k| peer_ok(k))
                // A stray sits next to a member: stacked close above or
                // below it and overlapping it horizontally. A line elsewhere
                // on the page that the element merely falls near is not its
                // line.
                .filter(|&k| {
                    let o = atoms[k].rect;
                    o.r.min(a.rect.r) - o.l.max(a.rect.l) > 0.0
                })
                .map(|k| {
                    let o = atoms[k].rect;
                    (k, (o.t.max(a.rect.t) - o.b.min(a.rect.b)).max(0.0))
                })
                .filter(|(_, gap)| *gap <= GRID_NEIGHBOUR_GAP)
                .min_by(|p, q| p.1.total_cmp(&q.1).then(p.0.cmp(&q.0)));
            let near = near_any.and_then(|_| {
                members
                    .iter()
                    .copied()
                    .filter(|&k| peer_ok(k))
                    .map(|k| {
                        let o = atoms[k].rect;
                        (k, (o.t.max(a.rect.t) - o.b.min(a.rect.b)).max(0.0))
                    })
                    .min_by(|p, q| p.1.total_cmp(&q.1).then(p.0.cmp(&q.0)))
            });
            if let Some((k, _)) = near {
                if best.map(|b| d < b.2).unwrap_or(true) {
                    best = Some((k, *r, d, *v, unnested(atoms, members)));
                }
            }
        }
        if let Some((k, r, d, line, count)) = best {
            // A display numeral's side bearing against body text or a panel
            // box: the gap is in the glyph, not the layout.
            let anchor_font = atoms[k].font_size();
            if a.is_text()
                && ((atoms[k].is_text() && a.font_size() >= 1.75 * anchor_font) || a.font_size() >= 28.0)
                && d <= 0.08 * a.font_size()
            {
                continue;
            }
            found.push(Miss {
                edge: Edge::Left,
                grid: true,
                mover: i,
                anchor: k,
                mover_at: (r.v, r.how),
                anchor_at: (line, readings(&atoms[k], Edge::Left).0[0].how),
                support: count,
                why: format!("just off the page's x={} grid line, which {} elements share", r1(line), count),
            });
        }
    }
}

/// Whether `idx` sits immediately to the left of a sibling on the same
/// horizontal row under the same parent (so its right edge is driven by its
/// own content width rather than a shared right margin).
fn has_row_successor(atoms: &[Atom], group: &[usize], idx: usize) -> bool {
    let a = &atoms[idx];
    let a_parent = a.ancestors.last();
    group.iter().copied().any(|k| {
        if k == idx {
            return false;
        }
        let s = &atoms[k];
        if s.el == a.el || s.ancestors.last() != a_parent || a.contains(s) || s.contains(a) || (s.kind == Kind::Media && s.how == "glyph ink") {
            return false;
        }
        let hgap = s.rect.l - a.rect.r;
        let voverlap = a.rect.b.min(s.rect.b) - a.rect.t.max(s.rect.t);
        hgap >= -1.0 && hgap <= 32.0 && voverlap >= 0.4 * a.rect.h().min(s.rect.h())
    })
}

/// Whether the nearest atom to the left of `idx` on the same horizontal row
/// sits well to the left (`hgap >= 24px`, e.g. a card title on the left and a
/// right-anchored readout or hint on the right in a `space-between` header,
/// not an inline label sitting right after an avatar stack or icon group).
fn has_row_sibling_left(atoms: &[Atom], group: &[usize], idx: usize) -> bool {
    let a = &atoms[idx];
    let mut min_hgap: Option<f64> = None;
    for &k in group {
        if k == idx {
            continue;
        }
        let s = &atoms[k];
        if s.el == a.el || a.contains(s) || s.contains(a) || (s.kind == Kind::Media && s.how == "glyph ink") {
            continue;
        }
        let hgap = a.rect.l - s.rect.r;
        let voverlap = a.rect.b.min(s.rect.b) - a.rect.t.max(s.rect.t);
        if hgap >= -1.0 && voverlap >= 0.4 * a.rect.h().min(s.rect.h()) {
            min_hgap = Some(min_hgap.map_or(hgap, |m| m.min(hgap)));
        }
    }
    min_hgap.is_some_and(|g| g >= 24.0)
}

/// Whether `atoms[idx]` shares its left edge with a vertically adjacent
/// neighbour of different width (i.e. a left-aligned column, not right-aligned).
fn aligned_left_with_neighbour(atoms: &[Atom], idx: usize) -> bool {
    let a = &atoms[idx];
    let al = a.rect.l;
    atoms.iter().enumerate().any(|(k, o)| {
        if k == idx || o.el == a.el || a.contains(o) || o.contains(a) || o.landmark != a.landmark {
            return false;
        }
        if (o.rect.l - al).abs() > SAME_LINE {
            return false;
        }
        let hoverlap = o.rect.r.min(a.rect.r) - o.rect.l.max(a.rect.l);
        let vgap = (o.rect.t.max(a.rect.t) - o.rect.b.min(a.rect.b)).max(0.0);
        hoverlap > 0.0 && vgap <= GRID_NEIGHBOUR_GAP && (o.rect.w() - a.rect.w()).abs() >= MIN_GRID_DELTA
    })
}

/// Shared-grid conformance on right edges: right edges three or more unnested
/// elements share across containers (e.g. stacked card edges or right-anchored
/// data rows). A nearby right-anchored element off that line by `MIN_GRID_DELTA`
/// to `MAX_CLUSTER_DELTA` is reported against it.
fn grid_right_pass(atoms: &[Atom], groups: &BTreeMap<ElId, Vec<usize>>, found: &mut Vec<Miss>) {
    let rights: Vec<(usize, f64, &'static str)> = atoms
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            if a.abs_x
                || a.decor
                || is_micro_surface(a)
                || (a.kind == Kind::Surface && (a.rect.h() < 24.0 || a.rect.w() < 24.0))
                || is_svg_drawn_icon(a)
                || (a.kind == Kind::Media && (a.how == "glyph ink" || a.how == "chart frame" || a.how == "marker box"))
                || (!a.is_cell && has_row_successor(atoms, &groups[&a.container], i))
            {
                return None;
            }
            match &a.text {
                Some(t) => {
                    let explicit_right = matches!(t.align.as_str(), "right" | "end" | "-webkit-right");
                    if explicit_right || (a.shrink_wrapped() && has_row_sibling_left(atoms, &groups[&a.container], i)) {
                        Some((i, a.rect.r, "glyph end"))
                    } else {
                        None
                    }
                }
                None => Some((i, a.rect.r, a.how)),
            }
        })
        .collect();
    let mut sorted = rights.clone();
    sorted.sort_by(|p, q| p.1.total_cmp(&q.1).then(p.0.cmp(&q.0)));
    let mut lines: Vec<(f64, Vec<usize>)> = Vec::new();
    for (i, v, _) in sorted {
        match lines.last_mut() {
            Some((lv, members)) if (v - *lv).abs() <= SAME_LINE => members.push(i),
            _ => lines.push((v, vec![i])),
        }
    }
    let dominant: Vec<&(f64, Vec<usize>)> = lines.iter().filter(|(_, m)| unnested(atoms, m) >= 3).collect();
    for &(i, own, own_how) in &rights {
        let a = &atoms[i];
        if found.iter().any(|f| f.mover == i && f.edge.horizontal()) {
            continue;
        }
        // Only flag structural surfaces/media (cards, panels, rows) or
        // right-anchored text; small inline chips/badges are not right-grid strays.
        if !a.is_text() && (a.rect.w() < 120.0 || a.rect.h() < 36.0) {
            continue;
        }
        let max_d = if a.table.is_some() { MAX_DELTA } else { MAX_CLUSTER_DELTA };
        if let Some(t) = &a.text {
            let explicit_right = matches!(t.align.as_str(), "right" | "end" | "-webkit-right");
            if !explicit_right && aligned_left_with_neighbour(atoms, i) {
                continue;
            }
        }
        let ink_r = a.text.as_ref().and_then(|t| t.end.map(|(_, ink)| ink));
        let dist_to = |v: f64| {
            let d = (own - v).abs();
            match ink_r {
                Some(ir) => d.min((ir - v).abs()),
                None => d,
            }
        };
        if dominant.iter().any(|(v, _)| dist_to(*v) < MIN_GRID_DELTA) {
            continue;
        }
        if lines.iter().any(|(v, m)| m.len() >= 2 && m.contains(&i) && (v - own).abs() <= SAME_LINE) {
            continue;
        }
        let mut best: Option<(usize, f64, f64, usize)> = None;
        for (v, members) in &dominant {
            // If an enclosing painted container already sits on this right grid
            // line, the element is intentionally padded inside it.
            if atoms.iter().any(|o| o.kind == Kind::Surface && a.ancestors.contains(&o.el) && (o.rect.r - v).abs() < MIN_EDGE_DELTA) {
                continue;
            }
            if content_meets(atoms, a, Edge::Right, *v) {
                continue;
            }
            let d = dist_to(*v);
            if d < MIN_GRID_DELTA || d > max_d {
                continue;
            }
            let peer_ok = |k: usize| {
                k != i
                    && !atoms[k].contains(a)
                    && !a.contains(&atoms[k])
                    && (!a.is_text() || atoms[k].kind != Kind::Media)
                    && atoms[k].list_item() == a.list_item()
                    && atoms[k].landmark == a.landmark
                    && (!atoms[k].interior_cell || atoms[k].table == a.table)
                    && (!a.interior_cell || a.table == atoms[k].table)
                    // A surface already flush with the outer card that encloses
                    // a padded inner right line is aligned to the card, not off.
                    && (a.is_text()
                        || !atoms.iter().any(|o| {
                            o.kind == Kind::Surface && atoms[k].ancestors.contains(&o.el) && (o.rect.r - own).abs() < MIN_EDGE_DELTA
                        }))
            };
            let near_any = members
                .iter()
                .copied()
                .filter(|&k| peer_ok(k))
                .filter(|&k| {
                    let o = atoms[k].rect;
                    o.r.min(a.rect.r) - o.l.max(a.rect.l) > 0.0
                })
                .map(|k| {
                    let o = atoms[k].rect;
                    (k, (o.t.max(a.rect.t) - o.b.min(a.rect.b)).max(0.0))
                })
                .filter(|(_, gap)| *gap <= GRID_NEIGHBOUR_GAP)
                .min_by(|p, q| p.1.total_cmp(&q.1).then(p.0.cmp(&q.0)));
            if let Some((k, _)) = near_any {
                if best.map(|b| d < b.1).unwrap_or(true) {
                    best = Some((k, d, *v, unnested(atoms, members)));
                }
            }
        }
        if let Some((k, _, line, count)) = best {
            let anchor_how = if atoms[k].is_text() { "glyph end" } else { atoms[k].how };
            found.push(Miss {
                edge: Edge::Right,
                grid: true,
                mover: i,
                anchor: k,
                mover_at: (own, own_how),
                anchor_at: (line, anchor_how),
                support: count,
                why: format!("just off the page's x={} right grid line, which {} elements share", r1(line), count),
            });
        }
    }
}

/// Card/panel right-edge alignment against internal content frames:
/// 1. A `chart frame` SVG whose structural gridlines/axes end `MIN_SOLO_DELTA`
///    to `MAX_CLUSTER_DELTA` short of a right-anchored header readout directly
///    above it in the same container (e.g. a chart with excess `PAD_R` under
///    `p50 51.0ms` or `252 err/s`).
/// 2. A right-anchored header hint sitting directly above 3+ stacked rows inside
///    the same container whose trailing elements (including trailing small SVG
///    icons such as `94% ↗`) share one right edge `MIN_SOLO_DELTA` to
///    `MAX_CLUSTER_DELTA` short of the header.
fn chart_and_row_right_pass(
    atoms: &[Atom],
    groups: &BTreeMap<ElId, Vec<usize>>,
    container_name: &dyn Fn(ElId) -> String,
    found: &mut Vec<Miss>,
) {
    for (&container, group) in groups {
        let cname = container_name(container);
        let inside = if cname.is_empty() {
            "in the same container".to_string()
        } else {
            format!("inside {cname}")
        };
        let is_right_header = |idx: usize| -> bool {
            let h = &atoms[idx];
            if !h.is_text()
                || h.abs_x
                || h.rect.h() > 32.0
                || has_row_successor(atoms, group, idx)
            {
                return false;
            }
            let explicit_right = h
                .text
                .as_ref()
                .map(|t| matches!(t.align.as_str(), "right" | "end" | "-webkit-right"))
                .unwrap_or(false);
            explicit_right || (h.shrink_wrapped() && has_row_sibling_left(atoms, group, idx))
        };

        // 1. Chart frame right edge vs right-anchored card header directly above.
        for &ci in group {
            let chart = &atoms[ci];
            if chart.kind != Kind::Media || chart.how != "chart frame" {
                continue;
            }
            if found.iter().any(|f| f.mover == ci && f.edge.horizontal()) {
                continue;
            }
            let mut best_head: Option<(usize, f64, f64)> = None;
            for &hi in group {
                if hi == ci || !is_right_header(hi) {
                    continue;
                }
                let h = &atoms[hi];
                let vgap = chart.rect.t - h.rect.b;
                if vgap < -2.0 || vgap > 14.0 {
                    continue;
                }
                let hoverlap = h.rect.r.min(chart.rect.r) - h.rect.l.max(chart.rect.l);
                if hoverlap <= 0.0 {
                    continue;
                }
                // Skip if another atom sits vertically between the header and the chart.
                let blocked = group.iter().copied().any(|oi| {
                    if oi == hi || oi == ci {
                        return false;
                    }
                    let o = &atoms[oi];
                    o.rect.t >= h.rect.b - 1.0
                        && o.rect.b <= chart.rect.t + 1.0
                        && o.rect.r.min(chart.rect.r) - o.rect.l.max(chart.rect.l) > 0.0
                });
                if blocked {
                    continue;
                }
                // Only flag when the right-anchored header overhangs past the
                // recessed chart frame (`h.rect.r > chart.rect.r`), never when
                // a left-justified inline subtitle simply ends left of the chart.
                // Require >= 8px so normal 4-6px SVG right padding (used to keep
                // stroke caps and data-point circles from clipping on viewBox)
                // stays silent, while clearly recessed chart frames fire.
                let d = h.rect.r - chart.rect.r;
                if d < 8.0 || d > MAX_CLUSTER_DELTA {
                    continue;
                }
                if best_head.map(|b| vgap < b.1).unwrap_or(true) {
                    best_head = Some((hi, vgap.max(0.0), d));
                }
            }
            if let Some((hi, vgap, _)) = best_head {
                let h = &atoms[hi];
                found.push(Miss {
                    edge: Edge::Right,
                    grid: false,
                    mover: ci,
                    anchor: hi,
                    mover_at: (chart.rect.r, chart.how),
                    anchor_at: (h.rect.r, "glyph end"),
                    support: 1,
                    why: format!("chart frame below header, {}px apart, {inside}", r1(vgap)),
                });
            }
        }

        // 2. Right-anchored header hint vs 3+ stacked trailing-icon rows in the
        //    same container (compact inline icons <= 14x14 where viewBox margin
        //    is <= ~2px, requiring >= 5px offset so real row padding inset fires
        //    without viewBox-padding false positives).
        let trailing_icons: Vec<(usize, f64)> = group
            .iter()
            .copied()
            .filter(|&i| {
                let a = &atoms[i];
                is_svg_drawn_icon(a)
                    && a.rect.w() <= 14.0
                    && a.rect.h() <= 14.0
                    && !a.abs_x
                    && has_row_sibling_left(atoms, group, i)
                    && !has_row_successor(atoms, group, i)
            })
            .map(|i| (i, atoms[i].rect.r))
            .collect();
        if trailing_icons.len() < 3 {
            continue;
        }
        let mut sorted = trailing_icons;
        sorted.sort_by(|p, q| p.1.total_cmp(&q.1).then(p.0.cmp(&q.0)));
        let mut icon_lines: Vec<(f64, Vec<usize>)> = Vec::new();
        for (i, v) in sorted {
            match icon_lines.last_mut() {
                Some((lv, members)) if (v - *lv).abs() <= SAME_LINE => members.push(i),
                _ => icon_lines.push((v, vec![i])),
            }
        }
        let dom_icon_lines: Vec<&(f64, Vec<usize>)> = icon_lines
            .iter()
            .filter(|(_, m)| unnested(atoms, m) >= 3)
            .collect();
        if dom_icon_lines.is_empty() {
            continue;
        }
        for &hi in group {
            if !is_right_header(hi) || found.iter().any(|f| f.mover == hi && f.edge.horizontal()) {
                continue;
            }
            let h = &atoms[hi];
            let mut best: Option<(usize, f64, f64, usize)> = None;
            for (v, members) in &dom_icon_lines {
                let d = h.rect.r - *v;
                if d < 5.0 || d > MAX_CLUSTER_DELTA {
                    continue;
                }
                // Pick the topmost stacked row icon directly below the header.
                let nearest = members
                    .iter()
                    .copied()
                    .filter(|&k| {
                        let o = atoms[k].rect;
                        let vgap = o.t - h.rect.b;
                        vgap >= -1.0 && vgap <= 48.0 && o.r.min(h.rect.r) - o.l.max(h.rect.l) > 0.0
                    })
                    .min_by(|&p, &q| atoms[p].rect.t.total_cmp(&atoms[q].rect.t));
                if let Some(k) = nearest {
                    let count = unnested(atoms, members);
                    if best.map(|b| d < b.1).unwrap_or(true) {
                        best = Some((k, d, *v, count));
                    }
                }
            }
            if let Some((k, _, line, count)) = best {
                let vgap = (atoms[k].rect.t - h.rect.b).max(0.0);
                found.push(Miss {
                    edge: Edge::Right,
                    grid: false,
                    mover: hi,
                    anchor: k,
                    mover_at: (h.rect.r, "glyph end"),
                    anchor_at: (line, atoms[k].how),
                    support: count,
                    why: format!("header above {} stacked rows, {}px apart, {inside}", count, r1(vgap)),
                });
            }
        }
    }
}

/// Topmost visual atom inside a grid/flex column `col_el`. Prefers a `Surface`
/// sitting flush at the top of the column so a bordered/filled card represents
/// itself rather than padded content inside it.
fn topmost_in_column(atoms: &[Atom], col_el: ElId) -> Option<usize> {
    let mut best: Option<(usize, f64, bool)> = None;
    for (i, a) in atoms.iter().enumerate() {
        if a.abs_x || (a.kind == Kind::Media && (a.how == "glyph ink" || a.how == "marker box")) {
            continue;
        }
        if a.el != col_el && !a.ancestors.contains(&col_el) {
            continue;
        }
        let is_surface = a.kind == Kind::Surface;
        let t = a.rect.t;
        let better = match best {
            None => true,
            Some((_, bt, bsurf)) => {
                if (t - bt).abs() <= 1.0 {
                    is_surface && !bsurf
                } else {
                    t < bt
                }
            }
        };
        if better {
            best = Some((i, t, is_surface));
        }
    }
    best.map(|(i, _, _)| i)
}

/// Whether `atom` is a photo/media plate or a text-free painted frame
/// directly wrapping media (e.g. `<div class="plate__frame"><img/></div>`).
fn is_pure_media_plate(atoms: &[Atom], atom: &Atom) -> bool {
    if atom.kind == Kind::Media {
        return true;
    }
    if atom.kind != Kind::Surface {
        return false;
    }
    let has_media = atoms.iter().any(|o| o.kind == Kind::Media && o.ancestors.contains(&atom.el));
    let has_text = atoms.iter().any(|o| o.is_text() && (o.el == atom.el || o.ancestors.contains(&atom.el)));
    has_media && !has_text
}

/// Returns the sole `Kind::Text` atom inside `col_el` when that column holds
/// exactly one text block (e.g. a heading, a short intro paragraph, or a
/// painted badge containing one text run), and `None` for multi-block columns.
fn single_text_in_column(atoms: &[Atom], col_el: ElId) -> Option<usize> {
    let mut hit: Option<usize> = None;
    for (i, a) in atoms.iter().enumerate() {
        if a.kind != Kind::Text || a.abs_x {
            continue;
        }
        if a.el != col_el && !a.ancestors.contains(&col_el) {
            continue;
        }
        if hit.is_some() {
            return None;
        }
        hit = Some(i);
    }
    hit
}

/// Cross-column top alignment inside horizontal CSS Grid / Flex rows: compares
/// the topmost visual atom of adjacent direct child columns (e.g. a label
/// column beside a prose column with a stray `margin-top`, a padded kicker
/// beside a display heading, or an editorial heading beside a full-bleed photo).
/// Uses wider, relation-specific windows guarded against intentional vertical
/// centring.
fn column_top_pass(atoms: &[Atom], rows: &[LayoutRow], container_name: &dyn Fn(ElId) -> String, found: &mut Vec<Miss>) {
    for row in rows {
        let mut cols = row.cols.clone();
        cols.sort_by(|p, q| p.1.l.total_cmp(&q.1.l).then(p.1.t.total_cmp(&q.1.t)));
        let max_row_hgap = if cols.len() == 2 { 260.0 } else { 120.0 };
        for a_idx in 0..cols.len() {
            let (c1, rect1) = cols[a_idx];
            // Pick the nearest horizontally adjacent column on the same row.
            let mut next: Option<(ElId, R, f64)> = None;
            for &(c2, rect2) in &cols[a_idx + 1..] {
                let hgap = rect2.l - rect1.r;
                if hgap < -1.0 || hgap > max_row_hgap {
                    continue;
                }
                let voverlap = rect1.b.min(rect2.b) - rect1.t.max(rect2.t);
                if voverlap < 0.4 * rect1.h().min(rect2.h()) {
                    continue;
                }
                if next.map(|n| hgap < n.2).unwrap_or(true) {
                    next = Some((c2, rect2, hgap.max(0.0)));
                }
            }
            let Some((c2, rect2, hgap)) = next else { continue };
            let (Some(i), Some(j)) = (topmost_in_column(atoms, c1), topmost_in_column(atoms, c2)) else { continue };
            if i == j || atoms[i].contains(&atoms[j]) || atoms[j].contains(&atoms[i]) {
                continue;
            }
            if found.iter().any(|f| !f.edge.horizontal() && (f.mover == i || f.mover == j)) {
                continue;
            }
            let (a, b) = (&atoms[i], &atoms[j]);
            let min_col_h = rect1.h().min(rect2.h());
            let max_col_h = rect1.h().max(rect2.h());
            // Skip page-level app shells (`sidebar | main`, >900px tall).
            if max_col_h > 900.0 {
                continue;
            }
            let col_top_diff = (rect1.t - rect2.t).abs();
            let row_name = container_name(row.el);
            let why = if row_name.is_empty() {
                format!("adjacent columns in one row, {}px apart", r1(hgap))
            } else {
                format!("adjacent columns in one row, {}px apart, inside {row_name}", r1(hgap))
            };
            // Bottom-aligned mixed-size split header row (e.g. `align-items:
            // flex-end` on a display heading beside a 2-line intro paragraph,
            // or a heading with stray `margin-bottom` beside a wrapped 2-line
            // badge): measure the selected visible atoms (`a`, `b`) using cap
            // top for text and box top for painted surfaces so unpainted column
            // wrappers with unequal top padding never skew the fix.
            let vis_top = |at: &Atom| -> (f64, &'static str) {
                match &at.text {
                    Some(t) => (t.baseline - t.cap_height, "cap top"),
                    None => (at.rect.t, at.how),
                }
            };
            let (vt1, vh1) = vis_top(a);
            let (vt2, vh2) = vis_top(b);
            let vis_top_diff = (vt1 - vt2).abs();
            let vis_min_h = a.rect.h().min(b.rect.h());
            let vis_max_h = a.rect.h().max(b.rect.h());
            if cols.len() == 2
                && vis_min_h >= 24.0
                && vis_max_h <= 120.0
                && vis_max_h / vis_min_h.max(1.0) <= 1.75
                && ((rect1.b - rect2.b).abs() <= 2.5 || (a.rect.b - b.rect.b).abs() <= 2.5)
                && (4.0..=20.0).contains(&vis_top_diff)
                && (rect1.cy() - rect2.cy()).abs() >= 2.0
            {
                if let (Some(ti1), Some(ti2)) = (single_text_in_column(atoms, c1), single_text_in_column(atoms, c2)) {
                    if let (Some(t1), Some(t2)) = (&atoms[ti1].text, &atoms[ti2].text) {
                        let fs_ratio = t1.font_size.max(t2.font_size) / t1.font_size.min(t2.font_size).max(1.0);
                        let cap_d = ((t1.baseline - t1.cap_height) - (t2.baseline - t2.cap_height)).abs();
                        let base0_d = (t1.baseline - t2.baseline).abs();
                        let base_last_d = (t1.last_baseline - t2.last_baseline).abs();
                        if (t1.lines >= 2 || t2.lines >= 2)
                            && fs_ratio >= 1.35
                            && cap_d >= 4.0
                            && base0_d >= 1.5
                            && base_last_d >= 1.5
                        {
                            let (mover, anchor, mv, av) = if vt1 > vt2 {
                                (i, j, (vt1, vh1), (vt2, vh2))
                            } else {
                                (j, i, (vt2, vh2), (vt1, vh1))
                            };
                            found.push(Miss {
                                edge: Edge::Top,
                                grid: false,
                                mover,
                                anchor,
                                mover_at: mv,
                                anchor_at: av,
                                support: 1,
                                why,
                            });
                            continue;
                        }
                    }
                }
            }
            if hgap > 120.0 {
                continue;
            }
            match (&a.text, &b.text) {
                (Some(ta), Some(tb)) => {
                    if hgap > 80.0 {
                        continue;
                    }
                    let ratio = ta.font_size.max(tb.font_size) / ta.font_size.min(tb.font_size).max(1.0);
                    // Padded small kicker (`fs <= 14px`) in one column beside a
                    // large display heading (`fs >= 28px`) in the next column:
                    // if padded off the top and missing both cap-top and baseline,
                    // it floats visibly between the two.
                    if col_top_diff < 0.75 && ratio >= 2.0 {
                        let ((ki, ka, kt, kcol), (hi, ha, ht, hcol)) = if ta.font_size < tb.font_size {
                            ((i, a, ta, rect1), (j, b, tb, rect2))
                        } else {
                            ((j, b, tb, rect2), (i, a, ta, rect1))
                        };
                        if kt.lines == 1
                            && kt.font_size <= 14.0
                            && ht.font_size >= 28.0
                            && ka.rect.t - kcol.t >= 2.0
                            && ha.rect.t - hcol.t <= 4.0
                        {
                            let k_cap = kt.baseline - kt.cap_height;
                            let h_cap = ht.baseline - ht.cap_height;
                            let cap_d = (k_cap - h_cap).abs();
                            let base_d = (kt.baseline - ht.baseline).abs();
                            let top_d = (ka.rect.t - ha.rect.t).abs();
                            if cap_d >= 4.0 && cap_d <= 18.0 && base_d >= 4.0 && top_d >= 4.0 {
                                found.push(Miss {
                                    edge: Edge::Top,
                                    grid: false,
                                    mover: ki,
                                    anchor: hi,
                                    mover_at: (k_cap, "cap top"),
                                    anchor_at: (h_cap, "cap top"),
                                    support: 1,
                                    why,
                                });
                            }
                        }
                        continue;
                    }
                    if col_top_diff < 0.75 || ratio > 2.0 {
                        continue;
                    }
                    // Skip intentional vertical centring of two different-height columns
                    // (e.g. a stacked two-line column centred beside a single-line status
                    // column in an `align-items: center` row): measure the columns' own
                    // content bounds so a stretched grid cell whose text sits at the top
                    // isn't mistaken for centred content.
                    let col_span = |col: ElId| -> Option<R> {
                        atoms
                            .iter()
                            .filter(|o| !o.decor && (o.el == col || o.ancestors.contains(&col)))
                            .map(|o| o.rect)
                            .reduce(|acc, r| acc.union(&r))
                    };
                    if let (Some(cr1), Some(cr2)) = (col_span(c1), col_span(c2)) {
                        if (cr1.h() - cr2.h()).abs() >= 2.0 && (cr1.cy() - cr2.cy()).abs() <= 3.0 {
                            continue;
                        }
                    }
                    if (a.rect.h() - b.rect.h()).abs() >= 2.0 && (a.rect.cy() - b.rect.cy()).abs() <= 3.0 {
                        continue;
                    }
                    let base_d = (ta.baseline - tb.baseline).abs();
                    let cap_d = ((ta.baseline - ta.cap_height) - (tb.baseline - tb.cap_height)).abs();
                    if base_d.min(cap_d) < 2.5 || base_d > 28.0 {
                        continue;
                    }
                    let (mover, anchor, mv, av) = if ta.baseline > tb.baseline {
                        (i, j, ta.baseline, tb.baseline)
                    } else {
                        (j, i, tb.baseline, ta.baseline)
                    };
                    found.push(Miss {
                        edge: Edge::Baseline,
                        grid: false,
                        mover,
                        anchor,
                        mover_at: (mv, "baseline"),
                        anchor_at: (av, "baseline"),
                        support: 1,
                        why,
                    });
                }
                (Some(_), None) | (None, Some(_)) => {
                    // Skip intentional vertical centring (`align-items: center`)
                    // of a text column beside a different-height media/card column,
                    // matching the `(Some, Some)` and `(None, None)` branches.
                    if (rect1.h() - rect2.h()).abs() >= 2.0
                        && (rect1.cy() - rect2.cy()).abs() < MIN_CENTRE_DELTA
                    {
                        continue;
                    }
                    let (ti, bi) = if a.is_text() { (i, j) } else { (j, i) };
                    let (t_atom, b_atom) = (&atoms[ti], &atoms[bi]);
                    let Some(tt) = &t_atom.text else { continue };
                    let spread_media = is_pure_media_plate(atoms, b_atom) && b_atom.rect.h() >= 200.0 && min_col_h >= 200.0 && tt.font_size >= 36.0;
                    if col_top_diff < 0.75 && !spread_media {
                        continue;
                    }
                    if min_col_h < 120.0 || b_atom.rect.h() < 100.0 {
                        continue;
                    }
                    let cap_top = tt.baseline - tt.cap_height;
                    let box_top = b_atom.rect.t;
                    let d = (cap_top - box_top).abs();
                    let min_d = if col_top_diff < 0.75 { 6.5 } else { 4.0 };
                    if d < min_d || d > 24.0 || d > 0.12 * min_col_h {
                        continue;
                    }
                    // A heading moved up into the line above it (its kicker) is
                    // not a fix: it is placed by that line.
                    if box_top < cap_top
                        && atoms.iter().any(|o| {
                            o.el != t_atom.el
                                && !o.ancestors.contains(&t_atom.el)
                                && o.rect.r.min(t_atom.rect.r) - o.rect.l.max(t_atom.rect.l) > 0.0
                                && o.rect.b <= t_atom.rect.t + 1.0
                                && o.rect.b > t_atom.rect.t - d - 2.0
                        })
                    {
                        continue;
                    }
                    let (mover, anchor, mr, ar) = if box_top > cap_top {
                        (bi, ti, (box_top, b_atom.how), (cap_top, "cap top"))
                    } else {
                        (ti, bi, (cap_top, "cap top"), (box_top, b_atom.how))
                    };
                    found.push(Miss {
                        edge: Edge::Top,
                        grid: false,
                        mover,
                        anchor,
                        mover_at: mr,
                        anchor_at: ar,
                        support: 1,
                        why,
                    });
                }
                (None, None) => {
                    if col_top_diff < 0.75 {
                        continue;
                    }
                    // Skip intentional vertical centring (`align-items: center`)
                    // or bottom alignment (`align-items: flex-end`) of
                    // different-height cards/panels, matching the normal row pass.
                    let atom_aligned = (a.rect.h() - b.rect.h()).abs() >= 2.0
                        && ((a.rect.cy() - b.rect.cy()).abs() < Edge::CentreY.min_delta()
                            || (a.rect.b - b.rect.b).abs() < Edge::Bottom.min_delta());
                    let col_aligned = (rect1.h() - rect2.h()).abs() >= 2.0
                        && ((rect1.cy() - rect2.cy()).abs() < Edge::CentreY.min_delta()
                            || (rect1.b - rect2.b).abs() < Edge::Bottom.min_delta());
                    if atom_aligned || col_aligned {
                        continue;
                    }
                    let row_peers = cols
                        .iter()
                        .filter(|(_, r)| (r.b.min(rect1.b) - r.t.max(rect1.t)) >= 0.4 * r.h().min(rect1.h()))
                        .count();
                    let (req_col_h, req_atom_h, max_frac) = if row_peers >= 3 {
                        (40.0, 40.0, 0.22)
                    } else {
                        (100.0, 80.0, 0.12)
                    };
                    if min_col_h < req_col_h || a.rect.h().min(b.rect.h()) < req_atom_h {
                        continue;
                    }
                    let d = (a.rect.t - b.rect.t).abs();
                    if d < 2.0 || d > 24.0 || d > max_frac * min_col_h {
                        continue;
                    }
                    let (mover, anchor) = if a.rect.t > b.rect.t { (i, j) } else { (j, i) };
                    found.push(Miss {
                        edge: Edge::Top,
                        grid: false,
                        mover,
                        anchor,
                        mover_at: (atoms[mover].rect.t, atoms[mover].how),
                        anchor_at: (atoms[anchor].rect.t, atoms[anchor].how),
                        support: if row_peers >= 3 { row_peers - 1 } else { 1 },
                        why,
                    });
                }
            }
        }
    }
}

/// Vertical centring of an in-flow painted `::before` marker/step box (e.g. a
/// numbered step square `1`, `2`, `3`) against the single-line heading sitting
/// immediately to its right inside the same grid/flex row.
fn marker_heading_pass(atoms: &[Atom], container_name: &dyn Fn(ElId) -> String, found: &mut Vec<Miss>) {
    for (mi, m) in atoms.iter().enumerate() {
        if m.kind != Kind::Media || m.how != "marker box" {
            continue;
        }
        if found.iter().any(|f| !f.edge.horizontal() && f.mover == mi) {
            continue;
        }
        // Pick the topmost single-line text block inside `m.el` sitting
        // immediately to the right of the marker box.
        let mut best: Option<(usize, f64, f64)> = None;
        for (ti, t) in atoms.iter().enumerate() {
            if ti == mi || !t.is_text() || t.abs_x || !t.ancestors.contains(&m.el) {
                continue;
            }
            let Some(tt) = &t.text else { continue };
            if tt.lines != 1 {
                continue;
            }
            let hgap = t.rect.l - m.rect.r;
            if !(-1.0..=48.0).contains(&hgap) {
                continue;
            }
            let voverlap = m.rect.b.min(t.rect.b) - m.rect.t.max(t.rect.t);
            if voverlap <= 0.0 || (t.rect.t - m.rect.t).abs() > 24.0 {
                continue;
            }
            if best.map(|b| t.rect.t < b.1).unwrap_or(true) {
                best = Some((ti, t.rect.t, hgap.max(0.0)));
            }
        }
        let Some((ti, _, hgap)) = best else { continue };
        if found.iter().any(|f| !f.edge.horizontal() && f.mover == ti) {
            continue;
        }
        let t = &atoms[ti];
        let Some(tt) = &t.text else { continue };
        let cap_mid = tt.baseline - tt.cap_height / 2.0;
        let line_mid = t.rect.cy();
        let m_cy = m.rect.cy();
        let d_cap = (cap_mid - m_cy).abs();
        let d_line = (line_mid - m_cy).abs();
        if d_cap < 2.0 || d_line < 2.0 || d_cap > 12.0 {
            continue;
        }
        let cname = container_name(m.container);
        let inside = if cname.is_empty() {
            "on the page".to_string()
        } else {
            format!("inside {cname}")
        };
        found.push(Miss {
            edge: Edge::CentreY,
            grid: false,
            mover: ti,
            anchor: mi,
            mover_at: (cap_mid, "cap-height middle"),
            anchor_at: (m_cy, "marker box"),
            support: 1,
            why: format!("heading beside marker box, {}px apart, {inside}", r1(hgap)),
        });
    }
}

/// Members of a line not nested in one another: a card and the text flush
/// inside it count once.
fn unnested(atoms: &[Atom], members: &[usize]) -> usize {
    let mut kept: Vec<usize> = Vec::new();
    for &m in members {
        if !kept.iter().any(|&k| atoms[k].contains(&atoms[m]) || atoms[m].contains(&atoms[k])) {
            kept.push(m);
        }
    }
    kept.len()
}

// ── the finding ────────────────────────────────────────────────────────

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// A selector that names `el`: its id when unique, else a short path of
/// tag, up to two classes and `:nth-of-type`, from the nearest ancestor with
/// a unique id (or `body`), checked for uniqueness as it grows.
pub fn selector_of(dom: &dyn Dom, el: ElId) -> String {
    let unique = |sel: &str| dom.query_all(None, sel).map(|v| v.len() == 1).unwrap_or(false);
    // A secret field, and anything in one, is named by its tag and place alone: never its id or classes (REN-2053).
    let id_sel = |e: ElId| -> Option<String> {
        if in_secret(dom, e) {
            return None;
        }
        let id = dom.attr(e, "id")?;
        if id.is_empty() {
            return None;
        }
        let s = format!("#{}", dom.css_escape(&id));
        unique(&s).then_some(s)
    };
    if let Some(s) = id_sel(el) {
        return s;
    }
    let mut parts: Vec<String> = Vec::new();
    let mut cur = Some(el);
    while let Some(e) = cur {
        if Some(e) == dom.document_element() {
            break;
        }
        if let Some(s) = id_sel(e) {
            parts.insert(0, s);
            break;
        }
        let tag = dom.tag_name(e).to_ascii_lowercase();
        let mut part = tag.clone();
        let classes: Vec<String> = (if in_secret(dom, e) { None } else { dom.attr(e, "class") })
            .unwrap_or_default()
            .split_whitespace()
            .filter(|c| c.chars().next().is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_' || ch == '-') && c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'))
            .take(2)
            .map(String::from)
            .collect();
        for c in &classes {
            part.push('.');
            part.push_str(c);
        }
        if let Some(p) = dom.parent(e) {
            let same: Vec<ElId> = dom.children(p).into_iter().filter(|&c| dom.tag_name(c).eq_ignore_ascii_case(&tag)).collect();
            if same.len() > 1 {
                if let Some(ix) = same.iter().position(|&c| c == e) {
                    part.push_str(&format!(":nth-of-type({})", ix + 1));
                }
            }
        }
        parts.insert(0, part);
        if Some(e) == dom.body() {
            break;
        }
        if parts.len() >= 2 && unique(&parts.join(" > ")) {
            break;
        }
        cur = dom.parent(e);
    }
    parts.join(" > ")
}

/// An element's shape for grouping: its tag and classes and its parent's,
/// without positions, so the same cell in every row reads the same.
fn shape_of(dom: &dyn Dom, el: ElId) -> String {
    let one = |e: ElId| format!("{}.{}", dom.tag_name(e).to_ascii_lowercase(), dom.attr(e, "class").unwrap_or_default().split_whitespace().collect::<Vec<_>>().join("."));
    match dom.parent(el) {
        Some(p) => format!("{}>{}", one(p), one(el)),
        None => one(el),
    }
}

/// A password, card or one-time-code field (the extension's walks' `secret`): its words are never a label (REN-2053:
/// the person's own agent reads these findings).
fn is_secret(dom: &dyn Dom, el: ElId) -> bool {
    let attr = |name: &str| dom.attr(el, name).unwrap_or_default().to_ascii_lowercase();
    (dom.tag_name(el).eq_ignore_ascii_case("input") && attr("type") == "password")
        || dom.attr(el, "data-impeccable-secret-field").is_some()
        || dom.attr(el, "data-impeccable-secret-maybe").is_some()
        || attr("autocomplete").split_whitespace().any(|t| t == "current-password" || t == "new-password" || t == "one-time-code" || t.starts_with("cc-"))
}

/// `el` is a secret field or inside one.
fn in_secret(dom: &dyn Dom, el: ElId) -> bool {
    std::iter::successors(Some(el), |&e| dom.parent(e)).any(|e| is_secret(dom, e))
}

/// A secret field is somewhere inside `el`.
fn holds_secret(dom: &dyn Dom, el: ElId) -> bool {
    dom.children(el).into_iter().any(|c| is_secret(dom, c) || holds_secret(dom, c))
}

/// `el`'s text as `textContent` reads it, but for any secret field's inside it.
fn open_text(dom: &dyn Dom, el: ElId, out: &mut String) {
    for child in dom.child_nodes(el) {
        match child {
            DomChild::Text(t) => out.push_str(&t),
            DomChild::Element(c) if !is_secret(dom, c) => open_text(dom, c, out),
            DomChild::Element(_) => out.push(' '),
        }
    }
}

pub(crate) fn label_of(dom: &dyn Dom, el: ElId) -> String {
    // A secret field, or anything inside one, is named by its tag alone, whatever its aria-label or alt says.
    if in_secret(dom, el) {
        return dom.tag_name(el).to_ascii_lowercase();
    }
    let raw = dom
        .attr(el, "aria-label")
        .filter(|s| !s.trim().is_empty())
        .or_else(|| dom.attr(el, "alt").filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| {
            // textContent as ever (CDATA and all), unless a secret field is inside.
            if !holds_secret(dom, el) {
                return dom.text_content(el);
            }
            let mut text = String::new();
            open_text(dom, el, &mut text);
            text
        });
    let t = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        return dom.tag_name(el).to_ascii_lowercase();
    }
    if t.chars().count() > 48 {
        format!("{}…", t.chars().take(47).collect::<String>())
    } else {
        t
    }
}

fn crop_for(edge: Edge, m: &R, a: &R, mv: f64, av: f64) -> R {
    let u = m.union(a);
    let (lo, hi) = (mv.min(av), mv.max(av));
    if edge.horizontal() {
        let l = (lo - 72.0).max(u.l - 24.0).min(lo - 24.0);
        let r = (hi + 96.0).min(u.r + 24.0).max(hi + 24.0);
        let seam = if m.b <= a.t { (m.b + a.t) / 2.0 } else if a.b <= m.t { (a.b + m.t) / 2.0 } else { u.cy() };
        let t = (seam - 120.0).max(u.t - 16.0);
        let b = (seam + 120.0).min(u.b + 16.0);
        R { l: l.max(0.0), t: t.max(0.0), r, b }
    } else {
        let t = (lo - 48.0).max(u.t - 16.0).min(lo - 16.0);
        let b = (hi + 48.0).min(u.b + 16.0).max(hi + 16.0);
        let seam = if m.r <= a.l { (m.r + a.l) / 2.0 } else if a.r <= m.l { (a.r + m.l) / 2.0 } else { u.cx() };
        let l = (seam - 180.0).max(u.l - 16.0);
        let r = (seam + 180.0).min(u.r + 16.0);
        R { l: l.max(0.0), t: t.max(0.0), r, b }
    }
}

/// The scale a crop is taken at: about [`CROP_TARGET_PX`] wide, between 2x
/// and 6x, in half steps, so a 1 px miss is several device pixels.
fn crop_scale(w: f64) -> f64 {
    ((CROP_TARGET_PX / w.max(1.0)).clamp(2.0, 6.0) * 2.0).floor() / 2.0
}

fn marks(m: &Miss, mover: &R, anchor: &R, crop: &R) -> Vec<Mark> {
    let (mv, av) = (m.mover_at.0, m.anchor_at.0);
    let mut out = vec![
        Mark::Box { rect: mover.doc(), role: MarkRole::Subject },
        Mark::Box { rect: anchor.doc(), role: MarkRole::Anchor },
    ];
    let text = format!("{} {}px {}", m.edge.name(), r1(m.delta().abs()), m.direction());
    if m.edge.horizontal() {
        out.push(Mark::Line { x1: r2(av), y1: r2(crop.t), x2: r2(av), y2: r2(crop.b), role: MarkRole::Anchor });
        out.push(Mark::Line { x1: r2(mv), y1: r2(crop.t), x2: r2(mv), y2: r2(crop.b), role: MarkRole::Subject });
        let y = mover.cy().clamp(crop.t + 8.0, crop.b - 8.0);
        out.push(Mark::Line { x1: r2(mv), y1: r2(y), x2: r2(av), y2: r2(y), role: MarkRole::Delta });
        out.push(Mark::Label { x: r2(mv.max(av) + 6.0), y: r2(crop.t + 4.0), text, role: MarkRole::Delta });
    } else {
        out.push(Mark::Line { x1: r2(crop.l), y1: r2(av), x2: r2(crop.r), y2: r2(av), role: MarkRole::Anchor });
        out.push(Mark::Line { x1: r2(crop.l), y1: r2(mv), x2: r2(crop.r), y2: r2(mv), role: MarkRole::Subject });
        let x = mover.cx().clamp(crop.l + 8.0, crop.r - 8.0);
        out.push(Mark::Line { x1: r2(x), y1: r2(mv), x2: r2(x), y2: r2(av), role: MarkRole::Delta });
        out.push(Mark::Label { x: r2(crop.l + 4.0), y: r2(crop.t + 4.0), text, role: MarkRole::Delta });
    }
    out
}

/// Collect, analyse and dress the findings in the shared schema.
pub fn measure(dom: &dyn Dom, target: Target, options: &Options) -> Result<Measurement, String> {
    let (atoms, rows) = collect_with_rows(dom, options)?;
    let body = dom.body();
    let name = |c: ElId| if Some(c) == body { String::new() } else { selector_of(dom, c) };
    let (mut misses, counts) = analyze_with_rows(&atoms, &rows, &name);
    region_pass(dom, &atoms, &mut misses);
    // Groups: misses on the same edge against the same line, in the same
    // container or off the same page grid line, are one problem.
    // A repeat of one structure (the same cell off in every table row) is
    // one problem too: same edge, same move, same element shapes.
    let mut group_keys: Vec<(ElId, Edge, bool, f64)> = Vec::new();
    let mut group_of: Vec<usize> = Vec::new();
    let mut shapes: Vec<(String, usize)> = Vec::new();
    for m in &misses {
        let (ma, aa) = (&atoms[m.mover], &atoms[m.anchor]);
        let key = (ma.container, m.edge, m.grid, m.anchor_at.0);
        let shape = format!("{}|{}|{}|{}", m.edge.name(), (m.delta() * 4.0).round(), shape_of(dom, ma.el), shape_of(dom, aa.el));
        // A grid stray joins the line's group whatever its container.
        let by_line = group_keys.iter().position(|k| (k.0 == key.0 || k.2 || key.2) && k.1 == key.1 && (k.3 - key.3).abs() <= SAME_LINE);
        let by_shape = shapes.iter().find(|(s, _)| *s == shape).map(|(_, g)| *g);
        let gi = match by_line.or(by_shape) {
            Some(p) => p,
            None => {
                group_keys.push(key);
                group_keys.len() - 1
            }
        };
        if by_shape.is_none() {
            shapes.push((shape, gi));
        }
        group_of.push(gi);
    }
    // A repeat of one structure is one fix: report it once, with the count.
    // Only collapse misses that live inside the same non-root repeating
    // container (either direct siblings under one parent, or identical relative
    // paths under a shared list/table/grid container whose repeated item
    // carries a class or is a semantic list/table row) so unrelated classless
    // blocks on the page keep their own locations.
    let same_repeated_structure = |a: ElId, b: ElId| -> bool {
        let lineage = |el: ElId| -> Vec<ElId> {
            let mut v: Vec<ElId> = std::iter::successors(Some(el), |&e| dom.parent(e)).collect();
            v.reverse();
            v
        };
        let (la, lb) = (lineage(a), lineage(b));
        let common = la.iter().zip(&lb).take_while(|(x, y)| x == y).count();
        if common == 0 {
            return false;
        }
        let nca = la[common - 1];
        let nca_tag = dom.tag_name(nca).to_ascii_lowercase();
        if matches!(nca_tag.as_str(), "html" | "body" | "main") {
            return false;
        }
        let (ra, rb) = (&la[common..], &lb[common..]);
        if ra.is_empty() || ra.len() != rb.len() || ra.len() > 7 {
            return false;
        }
        if ra.len() == 1 {
            // Direct siblings under the same non-root parent (e.g. legend items).
            return own_shape(dom, ra[0]) == own_shape(dom, rb[0]);
        }
        if !ra.iter().zip(rb).all(|(&x, &y)| own_shape(dom, x) == own_shape(dom, y)) {
            return false;
        }
        // Repeated items under the shared container: require either a CSS class
        // on the repeated item or a semantic row/item tag (li, tr, article, section).
        let item = ra[0];
        let has_class = dom.attr(item, "class").is_some_and(|c| !c.trim().is_empty());
        let item_tag = dom.tag_name(item).to_ascii_lowercase();
        has_class || matches!(item_tag.as_str(), "li" | "tr" | "article" | "section")
    };
    let mut repeats: Vec<usize> = vec![0; misses.len()];
    let mut first_of_shape: Vec<(String, ElId, usize)> = Vec::new();
    let mut keep: Vec<bool> = vec![true; misses.len()];
    for (n, m) in misses.iter().enumerate() {
        let mover_el = atoms[m.mover].el;
        let shape = format!("{}|{}|{}|{}", m.edge.name(), (m.delta() * 4.0).round(), shape_of(dom, mover_el), shape_of(dom, atoms[m.anchor].el));
        match first_of_shape.iter().find(|(s, prev_el, _)| *s == shape && same_repeated_structure(*prev_el, mover_el)) {
            Some(&(_, _, first)) => {
                repeats[first] += 1;
                keep[n] = false;
            }
            None => first_of_shape.push((shape, mover_el, n)),
        }
    }
    let mut findings = Vec::new();
    for (n, m) in misses.iter().enumerate() {
        if !keep[n] {
            continue;
        }
        let (ma, aa) = (&atoms[m.mover], &atoms[m.anchor]);
        let gi = group_of[n];
        let crop = crop_for(m.edge, &ma.rect, &aa.rect, m.mover_at.0, m.anchor_at.0);
        let subject = |a: &Atom, at: (f64, &'static str)| {
            let label = if a.kind == Kind::Media && a.how == "glyph ink" {
                "icon".into()
            } else {
                label_of(dom, a.el)
            };
            Subject {
                selector: selector_of(dom, a.el),
                label,
                kind: a.kind.name().into(),
                rect: a.rect.doc(),
                at: Some(r2(at.0)),
                measured_by: at.1.into(),
            }
        };
        let s = subject(ma, m.mover_at);
        let an = subject(aa, m.anchor_at);
        let pxv = r1(m.delta().abs());
        findings.push(InstrumentFinding {
            instrument: "align".into(),
            check: if m.grid { "align.grid".into() } else { format!("align.{}", m.edge.name()) },
            // Under a pixel shows only on a dense display: worth fixing, not
            // worth leading with.
            severity: if m.delta().abs() < 1.0 { Severity::Info } else { Severity::Warn },
            summary: format!(
                "Move {} {}px {} so its {} edge meets {}.{}",
                s.selector,
                pxv,
                m.direction(),
                m.edge.name(),
                an.selector,
                match repeats[n] {
                    0 => String::new(),
                    k => format!(" The same miss repeats {k} more times in this structure; fix it once."),
                }
            ),
            group: format!("g{}", gi + 1),
            measure: Measure { value: r2(m.delta()), unit: "px".into(), window: Some([MIN_EDGE_DELTA, MAX_DELTA]) },
            fix: Some(Fix { selector: s.selector.clone(), px: pxv, direction: m.direction().into() }),
            why: m.why.clone(),
            crop: Crop { rect: crop.doc(), scale: crop_scale(crop.w()) },
            marks: marks(m, &ma.rect, &aa.rect, &crop),
            subject: s,
            anchor: Some(an),
        });
    }
    let mut considered: Vec<(String, usize)> = Vec::new();
    for k in [Kind::Text, Kind::Media, Kind::Surface] {
        considered.push((k.name().into(), atoms.iter().filter(|a| a.kind == k).count()));
    }
    let findings_per_check = CHECKS.iter().map(|c| (c.to_string(), findings.iter().filter(|f| f.check == *c).count())).collect();
    Ok(Measurement {
        schema: SCHEMA,
        instrument: "align".into(),
        target,
        device_pixel_ratio: dom.device_pixel_ratio().unwrap_or(1.0),
        findings,
        stats: Stats {
            considered,
            pairs_compared: counts.pairs_compared,
            findings_per_check,
            extra: vec![
                ("pairsAligned".into(), counts.pairs_aligned as f64),
                ("patternsSkipped".into(), counts.patterns_skipped as f64),
                ("groups".into(), group_keys.len() as f64),
            ],
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::dom::{DrawnBounds, GlyphEdges, GlyphStart, Rect};
    use crate::browser::fake_dom::FakeDom;

    fn page() -> (FakeDom, ElId) {
        let mut d = FakeDom::new();
        let (_, body) = d.with_page();
        d.set_rect(body, 0.0, 0.0, 1280.0, 2000.0);
        (d, body)
    }

    fn bar(d: &mut FakeDom, parent: ElId, x: f64, y: f64, w: f64, h: f64) -> ElId {
        let e = d.add(Some(parent), "div");
        d.set_rect(e, x, y, w, h);
        d.set_style(e, "backgroundColor", "rgb(58, 91, 217)");
        e
    }

    fn para(d: &mut FakeDom, parent: ElId, x: f64, y: f64, w: f64, align: &str, lead: Option<f64>) -> ElId {
        let e = d.add(Some(parent), "p");
        d.set_rect(e, x, y, 480.0, 24.0);
        d.set_style(e, "textAlign", align);
        let first = GlyphStart { ch: if lead.is_some() { "‘".into() } else { "H".into() }, origin: x, ink_left: x + 1.0 };
        let first_letter = lead.map(|l| GlyphStart { ch: "W".into(), origin: x + l, ink_left: x + l + 0.5 });
        d.el_mut(e).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(x, y + 2.0, w, 20.0)],
            first: Some(first),
            first_letter,
            last: None,
            baseline: y + 18.0,
            cap_height: 11.0,
            x_height: 8.0,
            font_size: 16.0,
        });
        e
    }

    fn run(d: &FakeDom) -> Measurement {
        measure(d, Target::default(), &Options::default()).expect("measure")
    }

    #[test]
    fn a_two_px_miss_names_the_minority_and_the_way_it_moves() {
        let (mut d, body) = page();
        bar(&mut d, body, 100.0, 0.0, 200.0, 40.0);
        bar(&mut d, body, 100.0, 60.0, 150.0, 40.0);
        let off = bar(&mut d, body, 102.0, 120.0, 180.0, 40.0);
        let m = run(&d);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        let f = &m.findings[0];
        assert_eq!(f.check, "align.left");
        assert_eq!(f.fix.as_ref().unwrap().direction, "left");
        assert_eq!(f.fix.as_ref().unwrap().px, 2.0);
        assert_eq!(f.subject.rect.y, 120.0);
        assert_eq!(m.schema, 1);
        assert!(m.stats.pairs_compared >= 2);
        let _ = off;
    }

    /// REN-2053: an agent reads these findings through the extension's bridge. A password, card or one-time-code
    /// field's value is never a finding's label (label_of reads aria-label, alt or text content, never a value), nor
    /// anywhere else in the Measurement, whether the field is the one that's off or the one it should meet.
    #[test]
    fn a_secret_fields_value_is_never_in_a_finding() {
        let fields = [("password", "current-password", "hunter2-secret"), ("text", "cc-number", "4242424242424242"), ("text", "one-time-code", "918273")];
        for off in 0..fields.len() {
            let (mut d, body) = page();
            for (k, (kind, autocomplete, value)) in fields.iter().enumerate() {
                let x = if k == off { 102.0 } else { 100.0 };
                let input = d.add(Some(body), "input");
                d.set_rect(input, x, k as f64 * 60.0, 240.0, 40.0);
                d.set_style(input, "backgroundColor", "rgb(240, 240, 244)");
                d.set_attr(input, "type", kind).set_attr(input, "autocomplete", autocomplete).set_attr(input, "value", value);
            }
            let m = run(&d);
            assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
            let f = &m.findings[0];
            assert_eq!(f.subject.label, "input", "the off field is measured, labelled by its tag");
            assert_eq!(f.anchor.as_ref().map(|a| a.label.as_str()), Some("input"));
            let all = serde_json::to_string(&m).unwrap();
            for (_, _, value) in fields {
                assert!(!all.contains(value), "{value} leaked: {all}");
            }
        }
    }

    #[test]
    fn exact_and_far_offsets_pass() {
        let (mut d, body) = page();
        bar(&mut d, body, 100.0, 0.0, 200.0, 40.0);
        bar(&mut d, body, 100.2, 60.0, 150.0, 40.0);
        bar(&mut d, body, 124.0, 120.0, 180.0, 40.0);
        assert!(run(&d).findings.is_empty());
    }

    #[test]
    fn hanging_punctuation_aligns_by_its_first_letter() {
        let (mut d, body) = page();
        para(&mut d, body, 100.0, 0.0, 300.0, "left", None);
        para(&mut d, body, 97.0, 40.0, 300.0, "left", Some(3.0));
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);
    }

    #[test]
    fn one_blocks_ink_is_not_matched_to_the_others_origin() {
        let (mut d, body) = page();
        // Ink sits 1 px right of the origin on both; the second block is 1 px
        // in, so its origin meets the first one's ink. Still a 1 px miss.
        para(&mut d, body, 100.0, 0.0, 300.0, "left", None);
        para(&mut d, body, 100.0, 40.0, 300.0, "left", None);
        para(&mut d, body, 101.0, 80.0, 300.0, "left", None);
        let m = run(&d);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "align.left");
    }

    #[test]
    fn a_weak_edge_counts_beside_an_established_line() {
        let (mut d, body) = page();
        // Right-aligned bars of different widths; the third ends 2 px short.
        bar(&mut d, body, 200.0, 0.0, 300.0, 40.0);
        bar(&mut d, body, 280.0, 56.0, 220.0, 40.0);
        bar(&mut d, body, 238.0, 112.0, 260.0, 40.0);
        let m = run(&d);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "align.right");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().direction, "right");
    }

    #[test]
    fn centred_text_is_not_compared_by_its_left_edge() {
        let (mut d, body) = page();
        para(&mut d, body, 102.0, 0.0, 300.0, "center", None);
        para(&mut d, body, 100.0, 40.0, 420.0, "left", None);
        assert!(run(&d).findings.is_empty());
    }

    #[test]
    fn two_established_lines_are_a_pattern() {
        let (mut d, body) = page();
        for (k, x) in [100.0, 103.0, 100.0, 103.0].iter().enumerate() {
            bar(&mut d, body, *x, k as f64 * 60.0, 100.0, 40.0);
        }
        assert!(run(&d).findings.is_empty());
    }

    #[test]
    fn a_box_inside_another_is_padding() {
        let (mut d, body) = page();
        let outer = bar(&mut d, body, 100.0, 0.0, 200.0, 40.0);
        bar(&mut d, outer, 102.0, 2.0, 100.0, 30.0);
        assert!(run(&d).findings.is_empty());
    }

    #[test]
    fn small_svg_drawn_bbox_is_silenced_against_text_while_large_svg_still_checks() {
        let (mut d, body) = page();
        // Small 20x24 SVG icon beside a label: SVG drawn bbox is silenced on centre-y and left.
        para(&mut d, body, 140.0, 100.0, 80.0, "left", None);
        let icon = d.add(Some(body), "svg");
        d.set_rect(icon, 116.0, 100.0, 20.0, 24.0);
        d.el_mut(icon).drawn_bounds = Some(DrawnBounds { rect: Rect::from_xywh(118.0, 103.0, 16.0, 16.0), how: "drawn bbox".into() });
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);

        // Large 200x80 SVG block illustration above two established paragraphs (F3 shape) still fires.
        let (mut d2, body2) = page();
        let fig = d2.add(Some(body2), "svg");
        d2.set_rect(fig, 102.0, 40.0, 200.0, 80.0);
        d2.el_mut(fig).drawn_bounds = Some(DrawnBounds { rect: Rect::from_xywh(102.0, 40.0, 200.0, 80.0), how: "drawn bbox".into() });
        para(&mut d2, body2, 100.0, 136.0, 300.0, "left", None);
        para(&mut d2, body2, 100.0, 176.0, 300.0, "left", None);
        let m = run(&d2);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "align.left");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().px, 2.0);
    }

    #[test]
    fn centre_x_requires_both_sides_centred() {
        let (mut d, body) = page();
        // Stacked boxes with centres 2px apart, neither explicitly centred.
        bar(&mut d, body, 100.0, 0.0, 200.0, 40.0); // cx = 200
        bar(&mut d, body, 150.0, 60.0, 100.0, 40.0); // cx = 200 (support on 200)
        bar(&mut d, body, 142.0, 120.0, 120.0, 40.0); // cx = 202
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);

        // When explicitly centred, the 2px miss IS reported.
        let (mut d2, body2) = page();
        let b1 = bar(&mut d2, body2, 100.0, 0.0, 200.0, 40.0);
        let b2 = bar(&mut d2, body2, 150.0, 60.0, 100.0, 40.0);
        let b3 = bar(&mut d2, body2, 142.0, 120.0, 120.0, 40.0);
        for e in [b1, b2, b3] {
            d2.el_mut(e).centred_x = Some(true);
        }
        let m = run(&d2);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "align.centre-x");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().direction, "left");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().px, 2.0);
    }

    #[test]
    fn centre_y_escapes_when_aligned_to_x_height_middle() {
        let (mut d, body) = page();
        // Baseline 118, cap middle 112.5, x-height middle 114.0.
        para(&mut d, body, 140.0, 100.0, 80.0, "left", None);
        let icon = d.add(Some(body), "svg");
        d.set_rect(icon, 116.0, 106.0, 16.0, 16.0);
        // Drawing centred at 114.0 (matches x-height middle exactly).
        d.el_mut(icon).drawn_bounds = Some(DrawnBounds { rect: Rect::from_xywh(116.0, 106.0, 16.0, 16.0), how: "drawn bbox".into() });
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);
    }

    #[test]
    fn inline_phrase_inside_running_text_is_skipped() {
        let (mut d, body) = page();
        let p = d.add(Some(body), "p");
        d.set_rect(p, 100.0, 0.0, 400.0, 24.0);
        d.set_style(p, "display", "block");
        d.add_text(p, "Returns a ");
        let code = d.add(Some(p), "code");
        d.set_rect(code, 182.0, 2.0, 60.0, 20.0);
        d.set_style(code, "display", "inline");
        d.set_style(code, "backgroundColor", "rgb(230, 234, 240)");
        d.add_text(code, "Dataset");
        d.add_text(p, " by default.");
        // A chip sitting 2px left of the inline `Dataset` phrase below it.
        bar(&mut d, body, 180.0, 40.0, 80.0, 28.0);
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);
    }

    #[test]
    fn grid_stray_is_dropped_when_its_container_sits_on_the_line() {
        let (mut d, body) = page();
        // Three boxes establishing the x=100 grid line.
        bar(&mut d, body, 100.0, 0.0, 200.0, 30.0);
        bar(&mut d, body, 100.0, 50.0, 200.0, 30.0);
        bar(&mut d, body, 100.0, 100.0, 200.0, 30.0);
        // A bordered tab bar sitting cleanly on x=100, with an inner tab inset 3px.
        let tab_bar = bar(&mut d, body, 100.0, 140.0, 200.0, 36.0);
        bar(&mut d, tab_bar, 103.0, 143.0, 90.0, 30.0);
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);
    }

    #[test]
    fn sr_only_and_overflow_clipped_elements_are_skipped() {
        let (mut d, body) = page();
        bar(&mut d, body, 100.0, 0.0, 200.0, 30.0);
        bar(&mut d, body, 100.0, 45.0, 200.0, 30.0);
        // Visually hidden element 2px off.
        let sr = para(&mut d, body, 102.0, 90.0, 120.0, "left", None);
        d.set_rect(sr, 102.0, 90.0, 1.0, 1.0);
        d.set_style(sr, "overflow", "hidden");
        d.set_style(sr, "clip", "rect(0px, 0px, 0px, 0px)");
        // Overflow-clipped container with a row scrolled out of view.
        let scroller = d.add(Some(body), "div");
        d.set_rect(scroller, 100.0, 120.0, 300.0, 80.0);
        d.set_style(scroller, "overflowY", "auto");
        bar(&mut d, scroller, 100.0, 125.0, 200.0, 30.0);
        bar(&mut d, scroller, 102.0, 220.0, 200.0, 30.0); // below scroller bottom (200)
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);
    }

    #[test]
    fn mixed_size_text_vertically_centred_passes_baseline() {
        let (mut d, body) = page();
        // Brand text: 22px font, baseline 122, cap_height 16 -> cap middle 114.
        let brand = d.add(Some(body), "span");
        d.set_rect(brand, 40.0, 100.0, 100.0, 28.0);
        d.el_mut(brand).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(40.0, 100.0, 100.0, 28.0)],
            first: Some(GlyphStart { ch: "B".into(), origin: 40.0, ink_left: 41.0 }),
            first_letter: None,
            last: None,
            baseline: 122.0,
            cap_height: 16.0,
            x_height: 11.0,
            font_size: 22.0,
        });
        // Nav link: 14px font, baseline 119, cap_height 10 -> cap middle 114.
        // Baselines are 3px apart, but cap-height middles match exactly.
        let link = d.add(Some(body), "span");
        d.set_rect(link, 160.0, 105.0, 80.0, 18.0);
        d.el_mut(link).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(160.0, 105.0, 80.0, 18.0)],
            first: Some(GlyphStart { ch: "Q".into(), origin: 160.0, ink_left: 161.0 }),
            first_letter: None,
            last: None,
            baseline: 119.0,
            cap_height: 10.0,
            x_height: 7.0,
            font_size: 14.0,
        });
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);
    }

    #[test]
    fn data_positioned_waterfall_bars_and_landmarks_do_not_cross_pair() {
        let (mut d, body) = page();
        let b1 = bar(&mut d, body, 100.0, 0.0, 200.0, 10.0);
        d.set_style(b1, "position", "absolute");
        d.set_attr(b1, "style", "left: 10%; width: 50%");
        let b2 = bar(&mut d, body, 102.0, 20.0, 180.0, 10.0);
        d.set_style(b2, "position", "absolute");
        d.set_attr(b2, "style", "left: 10.5%; width: 45%");
        // Aside vs main content should not pair.
        let aside = d.add(Some(body), "aside");
        d.set_rect(aside, 0.0, 100.0, 200.0, 200.0);
        bar(&mut d, aside, 20.0, 120.0, 160.0, 40.0);
        bar(&mut d, body, 210.0, 122.0, 200.0, 40.0);
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);
    }

    #[test]
    fn icon_glyph_inside_painted_pill_compares_with_pills_direct_text() {
        let (mut d, body) = page();
        // A painted status pill containing a child icon glyph `■` and direct text "CRITICAL".
        let pill = d.add(Some(body), "span");
        d.set_rect(pill, 100.0, 100.0, 80.0, 20.0);
        d.set_style(pill, "backgroundColor", "rgb(200, 40, 40)");
        // Pill's direct text "CRITICAL": baseline 114, cap_height 8 -> cap middle 110.0.
        d.el_mut(pill).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(118.0, 104.0, 56.0, 12.0)],
            first: Some(GlyphStart { ch: "C".into(), origin: 118.0, ink_left: 118.5 }),
            first_letter: None,
            last: None,
            baseline: 114.0,
            cap_height: 8.0,
            x_height: 6.0,
            font_size: 10.0,
        });
        // Child icon glyph `■` sitting 2px too low (cy = 112.0 vs cap middle 110.0).
        let icon = d.add(Some(pill), "i");
        d.set_rect(icon, 106.0, 106.0, 8.0, 12.0);
        d.el_mut(icon).drawn_bounds = Some(DrawnBounds { rect: Rect::from_xywh(107.0, 109.0, 6.0, 6.0), how: "glyph ink".into() });
        let m = run(&d);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "align.centre-y");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().direction, "up");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().px, 2.0);
    }

    #[test]
    fn misses_against_one_line_share_a_group_and_marks_carry_both_edges() {
        let (mut d, body) = page();
        bar(&mut d, body, 100.0, 0.0, 300.0, 40.0);
        bar(&mut d, body, 100.0, 60.0, 300.0, 40.0);
        bar(&mut d, body, 100.0, 120.0, 300.0, 40.0);
        bar(&mut d, body, 101.0, 180.0, 220.0, 40.0);
        bar(&mut d, body, 102.0, 240.0, 260.0, 40.0);
        let m = run(&d);
        assert_eq!(m.findings.len(), 2, "{:#?}", m.findings);
        assert_eq!(m.findings[0].group, m.findings[1].group, "{:#?}", m.findings.iter().map(|f| (&f.check, &f.summary, &f.anchor.as_ref().unwrap().at, &f.why)).collect::<Vec<_>>());
        let lines = m.findings[0].marks.iter().filter(|k| matches!(k, Mark::Line { .. })).count();
        assert_eq!(lines, 3);
        assert!(m.findings[0].crop.scale >= 2.0);
    }

    #[test]
    fn text_without_glyph_geometry_is_skipped_not_read_by_its_box() {
        let (mut d, body) = page();
        bar(&mut d, body, 100.0, 0.0, 200.0, 40.0);
        let p = d.add(Some(body), "p");
        d.set_rect(p, 102.0, 60.0, 200.0, 24.0);
        d.add_text(p, "No glyph facts here");
        bar(&mut d, body, 100.0, 120.0, 200.0, 40.0);
        assert!(run(&d).findings.is_empty());
    }

    #[test]
    fn right_aligned_shrink_wrapped_stack_escapes_left_check() {
        let (mut d, body) = page();
        // Two shrink-wrapped spans right-aligned at x=300; left edges differ by 3px.
        let top = d.add(Some(body), "span");
        d.set_rect(top, 267.0, 100.0, 33.0, 16.0);
        d.set_style(top, "textAlign", "left");
        d.el_mut(top).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(267.0, 100.0, 33.0, 16.0)],
            first: Some(GlyphStart { ch: "4".into(), origin: 267.0, ink_left: 267.5 }),
            first_letter: None,
            last: None,
            baseline: 113.0,
            cap_height: 10.0,
            x_height: 7.0,
            font_size: 13.0,
        });
        let bot = d.add(Some(body), "span");
        d.set_rect(bot, 264.0, 120.0, 36.0, 16.0);
        d.set_style(bot, "textAlign", "left");
        d.el_mut(bot).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(264.0, 120.0, 36.0, 16.0)],
            first: Some(GlyphStart { ch: "+".into(), origin: 264.0, ink_left: 264.5 }),
            first_letter: None,
            last: None,
            baseline: 133.0,
            cap_height: 10.0,
            x_height: 7.0,
            font_size: 13.0,
        });
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);
    }

    #[test]
    fn interior_table_column_does_not_anchor_outside_elements_in_grid() {
        let (mut d, body) = page();
        // Chart surface above the table sitting 3px left of column 2.
        bar(&mut d, body, 361.0, 100.0, 350.0, 90.0);
        let table = d.add(Some(body), "table");
        d.set_rect(table, 40.0, 210.0, 700.0, 150.0);
        for row in 0..3 {
            let tr = d.add(Some(table), "tr");
            d.set_rect(tr, 40.0, 210.0 + row as f64 * 32.0, 700.0, 28.0);
            let td1 = d.add(Some(tr), "td");
            d.set_rect(td1, 40.0, 210.0 + row as f64 * 32.0, 320.0, 28.0);
            d.set_style(td1, "borderBottomWidth", "1px");
            d.set_style(td1, "borderBottomStyle", "solid");
            d.set_style(td1, "borderBottomColor", "rgb(200, 200, 200)");
            let td2 = d.add(Some(tr), "td");
            d.set_rect(td2, 364.0, 210.0 + row as f64 * 32.0, 120.0, 28.0);
            d.set_style(td2, "borderBottomWidth", "1px");
            d.set_style(td2, "borderBottomStyle", "solid");
            d.set_style(td2, "borderBottomColor", "rgb(200, 200, 200)");
        }
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);
    }

    #[test]
    fn multiline_paragraph_and_tall_card_do_not_centre_y_against_chips() {
        let (mut d, body) = page();
        // 20px chip beside a 2-line 40px paragraph whose line-1 cap middle is 2px off.
        bar(&mut d, body, 100.0, 100.0, 50.0, 20.0);
        let p = d.add(Some(body), "p");
        d.set_rect(p, 170.0, 100.0, 300.0, 40.0);
        d.el_mut(p).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(170.0, 100.0, 300.0, 18.0), Rect::from_xywh(170.0, 120.0, 200.0, 18.0)],
            first: Some(GlyphStart { ch: "O".into(), origin: 170.0, ink_left: 170.5 }),
            first_letter: None,
            last: None,
            baseline: 117.0,
            cap_height: 10.0,
            x_height: 7.0,
            font_size: 14.0,
        });
        // Tall 115px card beside a 22px chip.
        bar(&mut d, body, 100.0, 200.0, 300.0, 115.0);
        bar(&mut d, body, 420.0, 248.0, 50.0, 22.0);
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);
    }

    #[test]
    fn large_leading_side_bearing_flags_optical_ink_offset() {
        let (mut d, body) = page();
        // Monospace `|` at 44px: advance origin 120, ink left 130.45 (+10.45px bearing).
        let code = d.add(Some(body), "code");
        d.set_rect(code, 120.0, 100.0, 400.0, 50.0);
        d.el_mut(code).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(120.0, 100.0, 400.0, 50.0)],
            first: Some(GlyphStart { ch: "|".into(), origin: 120.0, ink_left: 130.45 }),
            first_letter: None,
            last: None,
            baseline: 140.0,
            cap_height: 32.0,
            x_height: 22.0,
            font_size: 44.0,
        });
        // Paragraph `The scope` 6px below: origin 120, ink left 120.32.
        let p = d.add(Some(body), "p");
        d.set_rect(p, 120.0, 156.0, 400.0, 26.0);
        d.el_mut(p).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(120.0, 156.0, 400.0, 26.0)],
            first: Some(GlyphStart { ch: "T".into(), origin: 120.0, ink_left: 120.32 }),
            first_letter: None,
            last: None,
            baseline: 174.0,
            cap_height: 12.0,
            x_height: 8.5,
            font_size: 17.0,
        });
        let m = run(&d);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "align.left");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().direction, "left");
        assert!((m.findings[0].fix.as_ref().unwrap().px - 10.1).abs() < 0.2);
    }

    #[test]
    fn grid_column_top_pass_catches_margin_slip_and_editorial_spread_step() {
        let (mut d, body) = page();
        // 1. Two-column grid: label column vs prose column with 20px baseline slip.
        let grid1 = d.add(Some(body), "div");
        d.set_rect(grid1, 100.0, 100.0, 900.0, 120.0);
        d.set_style(grid1, "display", "grid");
        let lbl = d.add(Some(grid1), "p");
        d.set_rect(lbl, 100.0, 100.0, 280.0, 120.0);
        d.el_mut(lbl).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(100.0, 105.0, 160.0, 20.0)],
            first: Some(GlyphStart { ch: "T".into(), origin: 100.0, ink_left: 100.3 }),
            first_letter: None,
            last: None,
            baseline: 117.0,
            cap_height: 12.0,
            x_height: 8.5,
            font_size: 17.0,
        });
        let prose = d.add(Some(grid1), "p");
        d.set_rect(prose, 412.0, 117.0, 588.0, 86.0);
        d.el_mut(prose).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(412.0, 121.0, 580.0, 22.0), Rect::from_xywh(412.0, 145.0, 560.0, 22.0)],
            first: Some(GlyphStart { ch: "T".into(), origin: 412.0, ink_left: 412.4 }),
            first_letter: None,
            last: None,
            baseline: 137.0,
            cap_height: 12.0,
            x_height: 8.5,
            font_size: 17.0,
        });

        // 2. Two-column editorial spread: heading col (h=430) vs figure col (h=390), 18px top step.
        let grid2 = d.add(Some(body), "div");
        d.set_rect(grid2, 100.0, 300.0, 1000.0, 430.0);
        d.set_style(grid2, "display", "grid");
        let col_l = d.add(Some(grid2), "div");
        d.set_rect(col_l, 100.0, 300.0, 460.0, 430.0);
        let h2 = d.add(Some(col_l), "h2");
        d.set_rect(h2, 100.0, 300.0, 460.0, 88.0);
        d.el_mut(h2).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(100.0, 302.0, 420.0, 42.0), Rect::from_xywh(100.0, 346.0, 260.0, 42.0)],
            first: Some(GlyphStart { ch: "T".into(), origin: 100.0, ink_left: 100.8 }),
            first_letter: None,
            last: None,
            baseline: 330.0,
            cap_height: 26.0,
            x_height: 18.0,
            font_size: 38.0,
        });
        let col_r = d.add(Some(grid2), "figure");
        d.set_rect(col_r, 632.0, 322.0, 468.0, 390.0);
        bar(&mut d, col_r, 632.0, 322.0, 468.0, 360.0);

        // 3. Intentionally centred short text (h=120) beside tall image (h=400): 140px offset -> skipped.
        let grid3 = d.add(Some(body), "div");
        d.set_rect(grid3, 100.0, 800.0, 1000.0, 400.0);
        d.set_style(grid3, "display", "grid");
        let short_col = d.add(Some(grid3), "div");
        d.set_rect(short_col, 100.0, 940.0, 440.0, 120.0);
        para(&mut d, short_col, 100.0, 940.0, 380.0, "left", None);
        let tall_col = d.add(Some(grid3), "figure");
        d.set_rect(tall_col, 600.0, 800.0, 500.0, 400.0);
        bar(&mut d, tall_col, 600.0, 800.0, 500.0, 400.0);

        let m = run(&d);
        assert_eq!(m.findings.len(), 2, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "align.baseline");
        assert_eq!(m.findings[1].check, "align.top");
    }

    #[test]
    fn vertically_centred_one_line_vs_two_line_text_passes_baseline() {
        let (mut d, body) = page();
        // 1-line label (h=20, cy=120) beside 2-line description (h=40, cy=120):
        // line-1 baselines are 10px apart due to vertical-align: middle.
        let lbl = d.add(Some(body), "span");
        d.set_rect(lbl, 100.0, 110.0, 80.0, 20.0);
        d.el_mut(lbl).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(100.0, 110.0, 80.0, 20.0)],
            first: Some(GlyphStart { ch: "f".into(), origin: 100.0, ink_left: 100.3 }),
            first_letter: None,
            last: None,
            baseline: 126.0,
            cap_height: 10.0,
            x_height: 7.0,
            font_size: 14.0,
        });
        let desc = d.add(Some(body), "p");
        d.set_rect(desc, 200.0, 100.0, 300.0, 40.0);
        d.el_mut(desc).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(200.0, 100.0, 300.0, 20.0), Rect::from_xywh(200.0, 120.0, 240.0, 20.0)],
            first: Some(GlyphStart { ch: "I".into(), origin: 200.0, ink_left: 200.3 }),
            first_letter: None,
            last: None,
            baseline: 116.0,
            cap_height: 10.0,
            x_height: 7.0,
            font_size: 14.0,
        });
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);
    }

    #[test]
    fn grid_right_pass_flags_header_hint_off_stacked_row_right_edge() {
        let (mut d, body) = page();
        let card = bar(&mut d, body, 1000.0, 100.0, 440.0, 260.0);
        // Header row: left title + right-anchored hint ending at 1425 (5px past rows).
        let title = d.add(Some(card), "span");
        d.set_rect(title, 1020.0, 116.0, 180.0, 16.0);
        d.el_mut(title).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(1020.0, 116.0, 180.0, 16.0)],
            first: Some(GlyphStart { ch: "S".into(), origin: 1020.0, ink_left: 1020.5 }),
            first_letter: None,
            last: None,
            baseline: 129.0,
            cap_height: 10.0,
            x_height: 7.0,
            font_size: 12.0,
        });
        let hint = d.add(Some(card), "span");
        d.set_rect(hint, 1325.0, 116.0, 100.0, 16.0);
        d.el_mut(hint).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(1325.0, 116.0, 100.0, 16.0)],
            first: Some(GlyphStart { ch: "c".into(), origin: 1325.0, ink_left: 1325.5 }),
            first_letter: None,
            last: None,
            baseline: 129.0,
            cap_height: 10.0,
            x_height: 7.0,
            font_size: 12.0,
        });
        // Four stacked data rows whose right-aligned values end at 1420.
        for row in 0..4 {
            let y = 148.0 + row as f64 * 32.0;
            let lbl = d.add(Some(card), "span");
            d.set_rect(lbl, 1020.0, y, 120.0, 16.0);
            d.el_mut(lbl).glyph_edges = Some(GlyphEdges {
                lines: vec![Rect::from_xywh(1020.0, y, 120.0, 16.0)],
                first: Some(GlyphStart { ch: "a".into(), origin: 1020.0, ink_left: 1020.5 }),
                first_letter: None,
                last: None,
                baseline: y + 13.0,
                cap_height: 10.0,
                x_height: 7.0,
                font_size: 12.0,
            });
            let val = d.add(Some(card), "span");
            d.set_rect(val, 1370.0, y, 50.0, 16.0);
            d.set_style(val, "textAlign", "right");
            d.el_mut(val).glyph_edges = Some(GlyphEdges {
                lines: vec![Rect::from_xywh(1370.0, y, 50.0, 16.0)],
                first: Some(GlyphStart { ch: "9".into(), origin: 1370.0, ink_left: 1370.5 }),
                first_letter: None,
                last: None,
                baseline: y + 13.0,
                cap_height: 10.0,
                x_height: 7.0,
                font_size: 12.0,
            });
        }
        let m = run(&d);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "align.grid");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().direction, "left");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().px, 5.0);
    }

    #[test]
    fn solo_pair_micro_offsets_are_silenced_below_min_solo_delta() {
        let (mut d, body) = page();
        // Two stacked bars 2.5px apart (support == 1): below MIN_SOLO_DELTA (3.5px).
        bar(&mut d, body, 100.0, 0.0, 200.0, 40.0);
        bar(&mut d, body, 102.5, 60.0, 180.0, 40.0);
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);

        // Two stacked bars 3.5px apart (support == 1): clearly visible, fires.
        let (mut d2, body2) = page();
        bar(&mut d2, body2, 100.0, 0.0, 200.0, 40.0);
        bar(&mut d2, body2, 103.5, 60.0, 180.0, 40.0);
        let m = run(&d2);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].fix.as_ref().unwrap().px, 3.5);
    }

    #[test]
    fn padded_kicker_vs_heading_fires_and_left_border_nav_guide_passes() {
        let (mut d, body) = page();
        // 1. Two-column row with padded kicker (`fs=12`, +7.2px) vs display `h2` (`fs=42`).
        let sec = d.add(Some(body), "div");
        d.set_rect(sec, 280.0, 100.0, 900.0, 200.0);
        d.set_style(sec, "display", "grid");
        let kcol = d.add(Some(sec), "div");
        d.set_rect(kcol, 280.0, 100.0, 180.0, 200.0);
        let kicker = d.add(Some(kcol), "p");
        d.set_rect(kicker, 280.0, 107.2, 120.0, 16.0);
        d.el_mut(kicker).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(280.0, 107.2, 120.0, 16.0)],
            first: Some(GlyphStart { ch: "W".into(), origin: 280.0, ink_left: 280.3 }),
            first_letter: None,
            last: None,
            baseline: 120.0,
            cap_height: 9.0,
            x_height: 6.5,
            font_size: 12.0,
        });
        let hcol = d.add(Some(sec), "div");
        d.set_rect(hcol, 492.0, 100.0, 680.0, 200.0);
        let h2 = d.add(Some(hcol), "h2");
        d.set_rect(h2, 492.0, 100.0, 500.0, 48.0);
        d.el_mut(h2).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(492.0, 100.0, 500.0, 48.0)],
            first: Some(GlyphStart { ch: "S".into(), origin: 492.0, ink_left: 492.6 }),
            first_letter: None,
            last: None,
            baseline: 134.0,
            cap_height: 30.0,
            x_height: 21.0,
            font_size: 42.0,
        });

        // 2. Left-border-only nested nav guide rail indented 3px under parent link passes.
        let nav = d.add(Some(body), "div");
        d.set_rect(nav, 24.0, 400.0, 200.0, 200.0);
        para(&mut d, nav, 34.0, 400.0, 100.0, "left", None);
        para(&mut d, nav, 34.0, 428.0, 100.0, "left", None);
        let children = d.add(Some(nav), "div");
        d.set_rect(children, 37.0, 456.0, 180.0, 100.0);
        d.set_style(children, "borderLeftWidth", "1px");
        d.set_style(children, "borderLeftStyle", "solid");
        d.set_style(children, "borderLeftColor", "rgb(200, 200, 200)");

        let m = run(&d);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "align.top");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().px, 7.0);
    }

    #[test]
    fn grid_right_pass_flags_card_right_edge_and_ignores_ragged_prose() {
        let (mut d, body) = page();
        // Three stacked cards establishing x=600 right grid line across containers.
        bar(&mut d, body, 100.0, 0.0, 500.0, 48.0);
        bar(&mut d, body, 140.0, 64.0, 460.0, 48.0);
        bar(&mut d, body, 180.0, 128.0, 420.0, 48.0);
        // Fourth card in its own separate painted wrapper ends 8px short at x=592
        // (cross-container -> caught by grid_right_pass, not same-container column).
        let wrap = bar(&mut d, body, 80.0, 184.0, 560.0, 120.0);
        bar(&mut d, wrap, 120.0, 192.0, 472.0, 48.0);
        // Left-aligned ragged prose ending at x=590 must NOT be flagged by right grid.
        para(&mut d, wrap, 120.0, 256.0, 470.0, "left", None);

        let m = run(&d);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "align.grid");
        assert_eq!(m.findings[0].subject.rect.y, 192.0);
        assert_eq!(m.findings[0].fix.as_ref().unwrap().direction, "right");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().px, 8.0);
    }

    #[test]
    fn column_top_pass_catches_flush_media_plate_vs_large_editorial_heading() {
        let (mut d, body) = page();
        // 1. Editorial grid (`align-items: start`, col_top_diff == 0): framed
        // photo (`h=360`, t=100) beside a 42px display heading whose cap top
        // drops 8.5px below the photo top -> fires `align.top`.
        let grid = d.add(Some(body), "div");
        d.set_rect(grid, 100.0, 100.0, 1000.0, 360.0);
        d.set_style(grid, "display", "grid");
        let fig = d.add(Some(grid), "figure");
        d.set_rect(fig, 100.0, 100.0, 520.0, 360.0);
        let frame = bar(&mut d, fig, 100.0, 100.0, 520.0, 360.0);
        let img = d.add(Some(frame), "img");
        d.set_rect(img, 100.0, 100.0, 520.0, 360.0);
        let copy = d.add(Some(grid), "div");
        d.set_rect(copy, 680.0, 100.0, 420.0, 360.0);
        let h2 = d.add(Some(copy), "h2");
        d.set_rect(h2, 680.0, 100.0, 400.0, 50.0);
        d.el_mut(h2).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(680.0, 100.0, 400.0, 50.0)],
            first: Some(GlyphStart { ch: "T".into(), origin: 680.0, ink_left: 680.5 }),
            first_letter: None,
            last: None,
            baseline: 138.5,
            cap_height: 30.0,
            x_height: 21.0,
            font_size: 42.0,
        });

        // 2. Smaller 24px heading beside a flush photo (`col_top_diff == 0`):
        // does not meet the >= 36px editorial display threshold -> passes.
        let grid2 = d.add(Some(body), "div");
        d.set_rect(grid2, 100.0, 600.0, 1000.0, 300.0);
        d.set_style(grid2, "display", "grid");
        let fig2 = d.add(Some(grid2), "figure");
        d.set_rect(fig2, 100.0, 600.0, 520.0, 300.0);
        let img2 = d.add(Some(fig2), "img");
        d.set_rect(img2, 100.0, 600.0, 520.0, 300.0);
        let copy2 = d.add(Some(grid2), "div");
        d.set_rect(copy2, 680.0, 600.0, 420.0, 300.0);
        let h3 = d.add(Some(copy2), "h3");
        d.set_rect(h3, 680.0, 600.0, 360.0, 32.0);
        d.el_mut(h3).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(680.0, 600.0, 360.0, 32.0)],
            first: Some(GlyphStart { ch: "S".into(), origin: 680.0, ink_left: 680.4 }),
            first_letter: None,
            last: None,
            baseline: 625.0,
            cap_height: 17.5,
            x_height: 12.0,
            font_size: 24.0,
        });

        let m = run(&d);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "align.top");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().direction, "up");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().px, 8.5);
    }

    #[test]
    fn cluster_window_lifts_to_16px_only_when_support_at_least_two() {
        // 1. Established 3-bar column (`support >= 2`): 8px shift fires.
        let (mut d, body) = page();
        bar(&mut d, body, 100.0, 0.0, 240.0, 40.0);
        bar(&mut d, body, 100.0, 56.0, 240.0, 40.0);
        bar(&mut d, body, 108.0, 112.0, 240.0, 40.0);
        let m = run(&d);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "align.left");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().px, 8.0);

        // 2. Solo 2-bar pair (`support == 1`): 8px stays capped at MAX_DELTA (4px) and passes.
        let (mut d2, body2) = page();
        bar(&mut d2, body2, 100.0, 0.0, 240.0, 40.0);
        bar(&mut d2, body2, 108.0, 56.0, 240.0, 40.0);
        assert!(run(&d2).findings.is_empty(), "{:#?}", run(&d2).findings);
    }

    #[test]
    fn column_top_pass_relaxes_min_height_only_for_rows_with_three_or_more_peers() {
        // 1. Compact 60px KPI ribbon with 4 horizontal peers: 8px drop on tile 2 fires.
        let (mut d, body) = page();
        let ribbon = d.add(Some(body), "div");
        d.set_rect(ribbon, 40.0, 80.0, 920.0, 68.0);
        d.set_style(ribbon, "display", "grid");
        for k in 0..4 {
            let y = if k == 1 { 88.0 } else { 80.0 };
            bar(&mut d, ribbon, 40.0 + k as f64 * 230.0, y, 210.0, 60.0);
        }
        let m = run(&d);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "align.top");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().px, 8.0);

        // 2. Compact 60px row with only 2 peers: still requires >=100px height -> passes.
        let (mut d2, body2) = page();
        let pair = d2.add(Some(body2), "div");
        d2.set_rect(pair, 40.0, 80.0, 460.0, 68.0);
        d2.set_style(pair, "display", "grid");
        bar(&mut d2, pair, 40.0, 80.0, 210.0, 60.0);
        bar(&mut d2, pair, 270.0, 88.0, 210.0, 60.0);
        assert!(run(&d2).findings.is_empty(), "{:#?}", run(&d2).findings);
    }

    #[test]
    fn column_top_pass_ignores_intentionally_centered_or_bottom_aligned_cards() {
        // 1. Three 200px cards (100px, 120px, 120px) vertically centered (`align-items: center`):
        // tops are 10px apart, but centers match at y=160 -> must NOT fire.
        let (mut d, body) = page();
        let row = d.add(Some(body), "div");
        d.set_rect(row, 40.0, 100.0, 660.0, 120.0);
        d.set_style(row, "display", "flex");
        bar(&mut d, row, 40.0, 110.0, 200.0, 100.0);
        bar(&mut d, row, 260.0, 100.0, 200.0, 120.0);
        bar(&mut d, row, 480.0, 100.0, 200.0, 120.0);
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);

        // 2. Three 200px cards (108px, 120px, 120px) bottom-aligned (`align-items: flex-end`):
        // tops are 12px apart, but bottoms match at y=220 -> must NOT fire.
        let (mut d2, body2) = page();
        let row2 = d2.add(Some(body2), "div");
        d2.set_rect(row2, 40.0, 100.0, 660.0, 120.0);
        d2.set_style(row2, "display", "flex");
        bar(&mut d2, row2, 40.0, 112.0, 200.0, 108.0);
        bar(&mut d2, row2, 260.0, 100.0, 200.0, 120.0);
        bar(&mut d2, row2, 480.0, 100.0, 200.0, 120.0);
        assert!(run(&d2).findings.is_empty(), "{:#?}", run(&d2).findings);

        // 3. Vertically centered photo beside taller copy column (`(Some, None)`):
        // centers match at y=300, tops are 12px apart -> must NOT fire.
        let (mut d3, body3) = page();
        let spread = d3.add(Some(body3), "div");
        d3.set_rect(spread, 40.0, 100.0, 960.0, 400.0);
        d3.set_style(spread, "display", "grid");
        let media_col = d3.add(Some(spread), "figure");
        d3.set_rect(media_col, 40.0, 112.0, 500.0, 376.0);
        let img = d3.add(Some(media_col), "img");
        d3.set_rect(img, 40.0, 112.0, 500.0, 376.0);
        let copy_col = d3.add(Some(spread), "div");
        d3.set_rect(copy_col, 600.0, 100.0, 400.0, 400.0);
        let h3 = d3.add(Some(copy_col), "h3");
        d3.set_rect(h3, 600.0, 100.0, 360.0, 44.0);
        d3.el_mut(h3).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(600.0, 100.0, 360.0, 44.0)],
            first: Some(GlyphStart { ch: "M".into(), origin: 600.0, ink_left: 600.5 }),
            first_letter: None,
            last: None,
            baseline: 132.0,
            cap_height: 28.0,
            x_height: 20.0,
            font_size: 38.0,
        });
        assert!(run(&d3).findings.is_empty(), "{:#?}", run(&d3).findings);
    }

    #[test]
    fn compact_legend_row_icon_glyphs_are_not_skipped_as_two_line_pattern() {
        let (mut d, body) = page();
        let header = bar(&mut d, body, 40.0, 40.0, 600.0, 28.0);
        for (idx, label) in ["CRIT", "WARN", "OK"].iter().enumerate() {
            let x = 360.0 + idx as f64 * 48.0;
            let item = d.add(Some(header), "span");
            d.set_rect(item, x, 47.0, 38.0, 14.0);
            d.add_text(item, &format!("■ {label}"));
            d.el_mut(item).drawn_bounds = Some(DrawnBounds {
                rect: Rect::from_xywh(x, 51.6, 6.0, 6.0), // cy = 54.6
                how: "glyph ink".into(),
            });
            d.el_mut(item).glyph_edges = Some(GlyphEdges {
                lines: vec![Rect::from_xywh(x + 10.0, 47.0, 28.0, 14.0)],
                first: Some(GlyphStart { ch: label.chars().next().unwrap().to_string(), origin: x + 10.0, ink_left: x + 10.3 }),
                first_letter: None,
                last: None,
                baseline: 57.5,
                cap_height: 8.0, // cap middle = 53.5 (1.1px above icon cy 54.6)
                x_height: 5.5,
                font_size: 10.0,
            });
        }
        let m = run(&d);
        // One structure repeated three times is one fix, with its count.
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert!(m.findings[0].summary.ends_with("The same miss repeats 2 more times in this structure; fix it once."), "{}", m.findings[0].summary);
        for f in &m.findings {
            assert_eq!(f.check, "align.centre-y");
            assert_eq!(f.fix.as_ref().unwrap().direction, "up");
            assert!((f.fix.as_ref().unwrap().px - 1.1).abs() <= 0.15);
            assert_eq!(f.subject.selector, f.anchor.as_ref().unwrap().selector);
        }
    }

    #[test]
    fn chart_frame_and_stacked_trailing_icon_rows_catch_header_right_edge_overhang() {
        let (mut d, body) = page();
        // 1. Card with right-anchored header readout 9.5px past chart frame right edge.
        let card1 = bar(&mut d, body, 40.0, 40.0, 400.0, 200.0);
        let title1 = d.add(Some(card1), "span");
        d.set_rect(title1, 48.0, 48.0, 120.0, 14.0);
        d.el_mut(title1).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(48.0, 48.0, 120.0, 14.0)],
            first: Some(GlyphStart { ch: "L".into(), origin: 48.0, ink_left: 48.3 }),
            first_letter: None,
            last: None,
            baseline: 59.0,
            cap_height: 9.0,
            x_height: 6.0,
            font_size: 11.0,
        });
        let val1 = d.add(Some(card1), "span");
        d.set_rect(val1, 360.0, 48.0, 72.0, 14.0); // right = 432
        d.el_mut(val1).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(360.0, 48.0, 72.0, 14.0)],
            first: Some(GlyphStart { ch: "5".into(), origin: 360.0, ink_left: 360.3 }),
            first_letter: None,
            last: None,
            baseline: 59.0,
            cap_height: 9.0,
            x_height: 6.0,
            font_size: 11.0,
        });
        let svg1 = d.add(Some(card1), "svg");
        d.set_rect(svg1, 48.0, 66.0, 384.0, 150.0);
        d.el_mut(svg1).drawn_bounds = Some(DrawnBounds {
            rect: Rect::from_xywh(48.0, 66.0, 374.5, 150.0), // right = 422.5 (9.5px short)
            how: "chart frame".into(),
        });

        // 2. Card with 4 stacked rows ending in compact 10x10 trailing SVG icons 7.5px short of header hint.
        let card2 = bar(&mut d, body, 480.0, 40.0, 400.0, 200.0);
        let title2 = d.add(Some(card2), "span");
        d.set_rect(title2, 488.0, 48.0, 120.0, 14.0);
        d.el_mut(title2).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(488.0, 48.0, 120.0, 14.0)],
            first: Some(GlyphStart { ch: "S".into(), origin: 488.0, ink_left: 488.3 }),
            first_letter: None,
            last: None,
            baseline: 59.0,
            cap_height: 9.0,
            x_height: 6.0,
            font_size: 11.0,
        });
        let hint2 = d.add(Some(card2), "span");
        d.set_rect(hint2, 772.0, 48.0, 100.0, 14.0); // right = 872
        d.el_mut(hint2).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(772.0, 48.0, 100.0, 14.0)],
            first: Some(GlyphStart { ch: "c".into(), origin: 772.0, ink_left: 772.3 }),
            first_letter: None,
            last: None,
            baseline: 59.0,
            cap_height: 9.0,
            x_height: 6.0,
            font_size: 10.0,
        });
        for row in 0..4 {
            let y = 74.0 + row as f64 * 36.0;
            let lbl = d.add(Some(card2), "span");
            d.set_rect(lbl, 488.0, y, 110.0, 14.0);
            d.el_mut(lbl).glyph_edges = Some(GlyphEdges {
                lines: vec![Rect::from_xywh(488.0, y, 110.0, 14.0)],
                first: Some(GlyphStart { ch: "d".into(), origin: 488.0, ink_left: 488.3 }),
                first_letter: None,
                last: None,
                baseline: y + 11.0,
                cap_height: 9.0,
                x_height: 6.0,
                font_size: 10.0,
            });
            let icon = d.add(Some(card2), "svg");
            d.set_rect(icon, 856.5, y + 2.0, 8.0, 8.0); // right = 864.5 (7.5px short)
            d.el_mut(icon).drawn_bounds = Some(DrawnBounds {
                rect: Rect::from_xywh(856.5, y + 2.0, 8.0, 8.0),
                how: "drawn bbox".into(),
            });
        }

        let m = run(&d);
        assert_eq!(m.findings.len(), 2, "{:#?}", m.findings);
        assert!(m.findings.iter().any(|f| f.check == "align.right" && f.fix.as_ref().unwrap().direction == "right" && (f.fix.as_ref().unwrap().px - 9.5).abs() <= 0.1));
        assert!(m.findings.iter().any(|f| f.check == "align.right" && f.fix.as_ref().unwrap().direction == "left" && (f.fix.as_ref().unwrap().px - 7.5).abs() <= 0.1));
    }

    #[test]
    fn grid_pass_skips_chart_frame_left_edge() {
        let (mut d, body) = page();
        // Establish a dominant x=40 left grid line with 3 cards, then place a
        // chart frame whose internal plot area starts 8px right at x=48.
        bar(&mut d, body, 40.0, 40.0, 400.0, 40.0);
        bar(&mut d, body, 40.0, 96.0, 400.0, 40.0);
        bar(&mut d, body, 40.0, 152.0, 400.0, 40.0);
        let svg = d.add(Some(body), "svg");
        d.set_rect(svg, 40.0, 208.0, 400.0, 160.0);
        d.el_mut(svg).drawn_bounds = Some(DrawnBounds {
            rect: Rect::from_xywh(48.0, 208.0, 384.0, 160.0),
            how: "chart frame".into(),
        });
        assert!(run(&d).findings.is_empty(), "{:#?}", run(&d).findings);
    }

    #[test]
    fn marker_box_centres_against_adjacent_heading() {
        let (mut d, body) = page();
        // 1. Misaligned step row: 36x36 marker box (cy = 58) beside heading
        // whose cap-height middle (54.5) and line-box middle (54.5) sit 3.5px above.
        let li1 = d.add(Some(body), "li");
        d.set_rect(li1, 40.0, 40.0, 600.0, 80.0);
        d.set_style(li1, "display", "grid");
        d.el_mut(li1).drawn_bounds = Some(DrawnBounds {
            rect: Rect::from_xywh(40.0, 40.0, 36.0, 36.0), // cy = 58.0
            how: "marker box".into(),
        });
        let body1 = d.add(Some(li1), "div");
        d.set_rect(body1, 92.0, 40.0, 540.0, 80.0);
        let h1 = d.add(Some(body1), "h3");
        d.set_rect(h1, 92.0, 43.0, 300.0, 23.0); // line_mid = 54.5
        d.el_mut(h1).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(92.0, 43.0, 300.0, 23.0)],
            first: Some(GlyphStart { ch: "P".into(), origin: 92.0, ink_left: 92.4 }),
            first_letter: None,
            last: None,
            baseline: 61.5,
            cap_height: 14.0, // cap_mid = 54.5 (3.5px above 58.0)
            x_height: 10.0,
            font_size: 20.0,
        });

        // 2. Properly centred step row: marker cy = 178, heading cap_mid = 177.5 -> silent.
        let li2 = d.add(Some(body), "li");
        d.set_rect(li2, 40.0, 160.0, 600.0, 80.0);
        d.set_style(li2, "display", "grid");
        d.el_mut(li2).drawn_bounds = Some(DrawnBounds {
            rect: Rect::from_xywh(40.0, 160.0, 36.0, 36.0), // cy = 178.0
            how: "marker box".into(),
        });
        let body2 = d.add(Some(li2), "div");
        d.set_rect(body2, 92.0, 160.0, 540.0, 80.0);
        let h2 = d.add(Some(body2), "h3");
        d.set_rect(h2, 92.0, 166.0, 300.0, 23.0); // line_mid = 177.5
        d.el_mut(h2).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(92.0, 166.0, 300.0, 23.0)],
            first: Some(GlyphStart { ch: "A".into(), origin: 92.0, ink_left: 92.4 }),
            first_letter: None,
            last: None,
            baseline: 184.5,
            cap_height: 14.0, // cap_mid = 177.5 (0.5px from 178.0)
            x_height: 10.0,
            font_size: 20.0,
        });

        let m = run(&d);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "align.centre-y");
        let fix = m.findings[0].fix.as_ref().unwrap();
        assert_eq!(fix.direction, "down");
        assert!((fix.px - 3.5).abs() <= 0.15, "got {}", fix.px);
    }

    #[test]
    fn bottom_aligned_split_header_flags_mismatched_top_and_skips_baseline_aligned() {
        // 1. Flex-end split header: 43px 1-line heading beside 17px 2-line intro
        // (166px gap), bottom boxes aligned at y=158 while tops miss by 9.4px
        // and last-line baselines miss by 2.5px -> MUST flag align.top.
        let (mut d, body) = page();
        let row = d.add(Some(body), "div");
        d.set_rect(row, 40.0, 100.0, 1156.0, 58.0);
        d.set_style(row, "display", "flex");
        let h2 = d.add(Some(row), "h2");
        d.set_rect(h2, 40.0, 109.4, 572.0, 48.6); // bottom = 158.0
        d.el_mut(h2).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(40.0, 109.4, 572.0, 48.6)],
            first: Some(GlyphStart { ch: "R".into(), origin: 40.0, ink_left: 40.5 }),
            first_letter: None,
            last: None,
            baseline: 143.5,
            cap_height: 30.0, // cap_top = 113.5
            x_height: 20.0,
            font_size: 43.2,
        });
        let intro = d.add(Some(row), "p");
        d.set_rect(intro, 778.0, 100.0, 418.0, 58.0); // bottom = 158.0, hgap = 166
        d.el_mut(intro).glyph_edges = Some(GlyphEdges {
            lines: vec![
                Rect::from_xywh(778.0, 100.0, 418.0, 29.0),
                Rect::from_xywh(778.0, 129.0, 390.0, 29.0),
            ],
            first: Some(GlyphStart { ch: "F".into(), origin: 778.0, ink_left: 778.3 }),
            first_letter: None,
            last: None,
            baseline: 117.0, // last_baseline = 129 + 17 = 146.0 (2.5px below 143.5)
            cap_height: 12.0, // cap_top = 105.0 (8.5px above 113.5)
            x_height: 8.5,
            font_size: 17.0,
        });
        let m = run(&d);
        assert_eq!(m.findings.len(), 1, "{:#?}", m.findings);
        assert_eq!(m.findings[0].check, "align.top");
        assert_eq!(m.findings[0].fix.as_ref().unwrap().direction, "up");
        assert!((m.findings[0].fix.as_ref().unwrap().px - 8.5).abs() <= 0.2);

        // 2. Same geometry, except last-line baselines align (`143.5 == 143.5`)
        // -> intentionally baseline-aligned, MUST pass.
        let (mut d2, body2) = page();
        let row2 = d2.add(Some(body2), "div");
        d2.set_rect(row2, 40.0, 100.0, 1156.0, 58.0);
        d2.set_style(row2, "display", "flex");
        let h2b = d2.add(Some(row2), "h2");
        d2.set_rect(h2b, 40.0, 109.4, 572.0, 48.6);
        d2.el_mut(h2b).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(40.0, 109.4, 572.0, 48.6)],
            first: Some(GlyphStart { ch: "R".into(), origin: 40.0, ink_left: 40.5 }),
            first_letter: None,
            last: None,
            baseline: 143.5,
            cap_height: 30.0,
            x_height: 20.0,
            font_size: 43.2,
        });
        let intro2 = d2.add(Some(row2), "p");
        d2.set_rect(intro2, 778.0, 100.0, 418.0, 58.0);
        d2.el_mut(intro2).glyph_edges = Some(GlyphEdges {
            lines: vec![
                Rect::from_xywh(778.0, 100.0, 418.0, 29.0),
                Rect::from_xywh(778.0, 129.0, 390.0, 29.0),
            ],
            first: Some(GlyphStart { ch: "F".into(), origin: 778.0, ink_left: 778.3 }),
            first_letter: None,
            last: None,
            baseline: 114.5, // last_baseline = 129 + 14.5 = 143.5 (matches h2b!)
            cap_height: 12.0,
            x_height: 8.5,
            font_size: 17.0,
        });
        assert!(run(&d2).findings.is_empty(), "{:#?}", run(&d2).findings);

        // 3. Unpainted column wrapper with 8px top padding around the heading:
        // wrapper top is 108.0 while visible h2 sits at 116.0 (16.0px below intro at 100.0).
        // The reported fix must measure the visible h2 top (16px), not the wrapper (8px).
        let (mut d3, body3) = page();
        let row3 = d3.add(Some(body3), "div");
        d3.set_rect(row3, 40.0, 100.0, 1156.0, 58.0);
        d3.set_style(row3, "display", "flex");
        let wrap3 = d3.add(Some(row3), "div");
        d3.set_rect(wrap3, 40.0, 108.0, 572.0, 50.0); // bottom = 158.0, top padding = 8px
        let h2c = d3.add(Some(wrap3), "h2");
        d3.set_rect(h2c, 40.0, 116.0, 572.0, 42.0); // bottom = 158.0, visible top = 116.0
        d3.el_mut(h2c).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(40.0, 116.0, 572.0, 42.0)],
            first: Some(GlyphStart { ch: "R".into(), origin: 40.0, ink_left: 40.5 }),
            first_letter: None,
            last: None,
            baseline: 143.5,
            cap_height: 26.0,
            x_height: 18.0,
            font_size: 38.0,
        });
        let intro3 = d3.add(Some(row3), "p");
        d3.set_rect(intro3, 778.0, 100.0, 418.0, 58.0); // bottom = 158.0, top = 100.0
        d3.el_mut(intro3).glyph_edges = Some(GlyphEdges {
            lines: vec![
                Rect::from_xywh(778.0, 100.0, 418.0, 29.0),
                Rect::from_xywh(778.0, 129.0, 390.0, 29.0),
            ],
            first: Some(GlyphStart { ch: "F".into(), origin: 778.0, ink_left: 778.3 }),
            first_letter: None,
            last: None,
            baseline: 117.0, // last_baseline = 146.0 (2.5px below 143.5)
            cap_height: 12.0,
            x_height: 8.5,
            font_size: 17.0,
        });
        let m3 = run(&d3);
        assert_eq!(m3.findings.len(), 1, "{:#?}", m3.findings);
        assert_eq!(m3.findings[0].check, "align.top");
        // Visible cap-top diff is (143.5 - 26.0) - (117.0 - 12.0) = 117.5 - 105.0 = 12.5px,
        // reflecting the inner h2 rather than the 8px unpainted wrapper offset.
        assert!((m3.findings[0].fix.as_ref().unwrap().px - 12.5).abs() <= 0.2, "got {}", m3.findings[0].fix.as_ref().unwrap().px);
    }

    #[test]
    fn region_pass_catches_top_bar_sidebar_logo_icon_rows_and_uneven_card_footers() {
        let (mut d, body) = page();
        // Sidebar with logo 7px below top bar icon centre (cy=35 vs cy=28) and
        // 3 equal-width icon rows where row 3's label starts 12px right.
        let aside = d.add(Some(body), "aside");
        d.set_rect(aside, 0.0, 0.0, 240.0, 900.0);
        let brand = d.add(Some(aside), "a");
        d.set_rect(brand, 20.0, 25.0, 120.0, 20.0);
        let logo = d.add(Some(brand), "svg");
        d.set_rect(logo, 20.0, 25.0, 100.0, 20.0); // cy = 35.0
        d.el_mut(logo).drawn_bounds = Some(DrawnBounds { rect: Rect::from_xywh(20.0, 25.0, 100.0, 20.0), how: "drawn bbox".into() });
        for (idx, (icon_w, label_x, label_text)) in [(16.0, 48.0, "Home"), (16.0, 48.0, "Settings"), (28.0, 60.0, "Alex")].into_iter().enumerate() {
            let y = 100.0 + idx as f64 * 44.0;
            let row = d.add(Some(aside), "button");
            d.set_rect(row, 16.0, y, 208.0, 36.0);
            let ico = bar(&mut d, row, 24.0, y + 10.0, icon_w, 16.0);
            let _ = ico;
            let txt = d.add(Some(row), "span");
            d.set_rect(txt, label_x, y + 10.0, 80.0, 16.0);
            d.add_text(txt, label_text);
            d.el_mut(txt).glyph_edges = Some(GlyphEdges {
                lines: vec![Rect::from_xywh(label_x, y + 10.0, 80.0, 16.0)],
                first: Some(GlyphStart { ch: label_text[..1].into(), origin: label_x, ink_left: label_x + 0.3 }),
                first_letter: None,
                last: None,
                baseline: y + 23.0,
                cap_height: 10.0,
                x_height: 7.0,
                font_size: 14.0,
            });
        }
        // Top bar with SVG toggle icon at x=288, cy=28 (8px right of main h1 at x=280).
        let header = d.add(Some(body), "header");
        d.set_rect(header, 240.0, 0.0, 1200.0, 56.0);
        let toggle = d.add(Some(header), "button");
        d.set_rect(toggle, 280.0, 12.0, 32.0, 32.0);
        let toggle_svg = d.add(Some(toggle), "svg");
        d.set_rect(toggle_svg, 288.0, 20.0, 16.0, 16.0); // cy = 28.0, l = 288.0
        d.set_attr(toggle_svg, "aria-hidden", "true");
        d.el_mut(toggle_svg).drawn_bounds = Some(DrawnBounds { rect: Rect::from_xywh(288.0, 20.0, 16.0, 16.0), how: "drawn bbox".into() });
        // Main with h1 at x=280 and 3 cards in a row with different status classes,
        // card 2's footer 28px taller than cards 1 & 3.
        let main = d.add(Some(body), "main");
        d.set_rect(main, 240.0, 56.0, 1200.0, 844.0);
        let h1 = d.add(Some(main), "h1");
        d.set_rect(h1, 280.0, 88.0, 300.0, 32.0);
        d.add_text(h1, "Repositories");
        d.el_mut(h1).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(280.0, 88.0, 300.0, 32.0)],
            first: Some(GlyphStart { ch: "R".into(), origin: 280.0, ink_left: 280.4 }),
            first_letter: None,
            last: None,
            baseline: 112.0,
            cap_height: 20.0,
            x_height: 14.0,
            font_size: 24.0,
        });
        for (idx, (cls, foot_h)) in [("pr-sheet tile is-flowing", 48.0), ("pr-sheet tile is-waiting", 76.0), ("pr-sheet tile is-broken", 48.0)].into_iter().enumerate() {
            let x = 280.0 + idx as f64 * 360.0;
            let card = bar(&mut d, main, x, 160.0, 340.0, 220.0);
            d.set_attr(card, "class", cls);
            let foot = bar(&mut d, card, x, 380.0 - foot_h, 340.0, foot_h);
            d.set_attr(foot, "class", "pr-sheet__foot foot");
        }
        let m = run(&d);
        assert!(m.findings.iter().any(|f| f.check == "align.left" && (f.fix.as_ref().unwrap().px - 8.0).abs() <= 0.2), "missing top-bar vs h1: {:#?}", m.findings);
        assert!(m.findings.iter().any(|f| f.check == "align.centre-y" && (f.fix.as_ref().unwrap().px - 7.0).abs() <= 0.2), "missing logo centre-y: {:#?}", m.findings);
        assert!(m.findings.iter().any(|f| f.check == "align.left" && (f.fix.as_ref().unwrap().px - 12.0).abs() <= 0.2), "missing sidebar foot label: {:#?}", m.findings);
        assert!(m.findings.iter().any(|f| f.check == "align.top" && (f.fix.as_ref().unwrap().px - 28.0).abs() <= 0.2), "missing uneven card footer: {:#?}", m.findings);

        // When main's first heading sits inside a padded card whose outer left
        // edge already meets the top bar's first control, top-bar rule stays quiet.
        let (mut d2, body2) = page();
        let h2 = d2.add(Some(body2), "header");
        d2.set_rect(h2, 0.0, 0.0, 390.0, 56.0);
        let btn2 = d2.add(Some(h2), "button");
        d2.set_rect(btn2, 8.0, 12.0, 32.0, 32.0);
        let ico2 = d2.add(Some(btn2), "svg");
        d2.set_rect(ico2, 16.0, 20.0, 16.0, 16.0);
        d2.set_attr(ico2, "aria-hidden", "true");
        d2.el_mut(ico2).drawn_bounds = Some(DrawnBounds { rect: Rect::from_xywh(16.0, 20.0, 16.0, 16.0), how: "drawn bbox".into() });
        let m2 = d2.add(Some(body2), "main");
        d2.set_rect(m2, 0.0, 56.0, 390.0, 700.0);
        let card2 = bar(&mut d2, m2, 16.0, 80.0, 358.0, 300.0);
        let title2 = d2.add(Some(card2), "h2");
        d2.set_rect(title2, 32.0, 100.0, 300.0, 24.0);
        d2.add_text(title2, "Does this look right?");
        d2.el_mut(title2).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(32.0, 100.0, 300.0, 24.0)],
            first: Some(GlyphStart { ch: "D".into(), origin: 32.0, ink_left: 32.3 }),
            first_letter: None,
            last: None,
            baseline: 118.0,
            cap_height: 14.0,
            x_height: 10.0,
            font_size: 18.0,
        });
        assert!(run(&d2).findings.is_empty(), "padded card heading should not trip top bar: {:#?}", run(&d2).findings);
    }

    #[test]
    fn precision_gates_skip_padded_footers_matching_band_contents_and_swatch_line_centring() {
        // 1. Full-bleed card footer with full-width 3px rule + inset aria-hidden
        // readiness mark sitting on the body text's x=56 line -> silent.
        let (mut d, body) = page();
        let card = bar(&mut d, body, 40.0, 40.0, 340.0, 180.0);
        let p = d.add(Some(card), "p");
        d.set_rect(p, 56.0, 100.0, 200.0, 20.0);
        d.add_text(p, "Next.js · Tailwind");
        d.el_mut(p).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(56.0, 100.0, 200.0, 20.0)],
            first: Some(GlyphStart { ch: "N".into(), origin: 56.0, ink_left: 56.3 }),
            first_letter: None,
            last: None,
            baseline: 115.0,
            cap_height: 10.0,
            x_height: 7.0,
            font_size: 13.0,
        });
        let foot = bar(&mut d, card, 40.0, 164.0, 340.0, 56.0);
        let rule = bar(&mut d, foot, 40.0, 164.0, 340.0, 3.0);
        d.set_attr(rule, "aria-hidden", "true");
        let bar_wrap = d.add(Some(foot), "span");
        d.set_rect(bar_wrap, 56.0, 188.0, 60.0, 6.0);
        d.set_attr(bar_wrap, "aria-hidden", "true");
        let dot = bar(&mut d, bar_wrap, 56.0, 188.0, 10.0, 4.0);
        let _ = dot;
        assert!(run(&d).findings.is_empty(), "padded footer with inset bar should pass: {:#?}", run(&d).findings);

        // 2. Two stacked surfaces whose outer edges differ by 16px while their
        // inset leading contents both sit at x=36 -> silent.
        let (mut d2, body2) = page();
        let band = bar(&mut d2, body2, 12.0, 40.0, 366.0, 80.0);
        let band_txt = d2.add(Some(band), "p");
        d2.set_rect(band_txt, 36.0, 60.0, 240.0, 20.0);
        d2.add_text(band_txt, "3 more things wait on you");
        d2.el_mut(band_txt).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(36.0, 60.0, 240.0, 20.0)],
            first: Some(GlyphStart { ch: "3".into(), origin: 36.0, ink_left: 36.3 }),
            first_letter: None,
            last: None,
            baseline: 75.0,
            cap_height: 10.0,
            x_height: 7.0,
            font_size: 14.0,
        });
        let panel = bar(&mut d2, body2, 28.0, 136.0, 334.0, 120.0);
        let inner = bar(&mut d2, panel, 36.0, 144.0, 318.0, 104.0);
        let _ = inner;
        assert!(run(&d2).findings.is_empty(), "surfaces with aligned inset content should pass: {:#?}", run(&d2).findings);

        // 3. Compact status dot centred on text line-box centre (cy=50) with
        // 1.2px descender/cap-middle difference -> silent.
        let (mut d3, body3) = page();
        let row = d3.add(Some(body3), "div");
        d3.set_rect(row, 40.0, 40.0, 200.0, 20.0);
        let swatch = bar(&mut d3, row, 40.0, 47.0, 8.0, 6.0); // cy = 50.0
        let _ = swatch;
        let word = d3.add(Some(row), "span");
        d3.set_rect(word, 56.0, 41.0, 80.0, 18.0); // cy = 50.0
        d3.add_text(word, "Critiqued");
        d3.el_mut(word).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(56.0, 41.0, 80.0, 18.0)],
            first: Some(GlyphStart { ch: "C".into(), origin: 56.0, ink_left: 56.3 }),
            first_letter: None,
            last: None,
            baseline: 56.2,
            cap_height: 10.0, // cap middle = 51.2 (1.2px below cy=50.0)
            x_height: 7.0,
            font_size: 13.0,
        });
        assert!(run(&d3).findings.is_empty(), "line-box centred compact swatch should pass: {:#?}", run(&d3).findings);
    }

    #[test]
    fn region_pass_handles_scroll_ignores_article_headers_and_dedup_keeps_unrelated_classless_blocks() {
        // 1. Scrolled page (scroll_y = 240): card footers in document coords
        // still match their parent cards' doc bottoms and report the uneven footer.
        let (mut d, body) = page();
        d.scroll_y = 240.0;
        let main = d.add(Some(body), "main");
        d.set_rect(main, 0.0, -240.0, 1200.0, 1200.0);
        for (idx, foot_h) in [48.0, 76.0, 48.0].into_iter().enumerate() {
            let x = 40.0 + idx as f64 * 360.0;
            // Viewport y = 100..320 (doc y = 340..560).
            let card = bar(&mut d, main, x, 100.0, 340.0, 220.0);
            d.set_attr(card, "class", "pr-sheet tile");
            let foot = bar(&mut d, card, x, 320.0 - foot_h, 340.0, foot_h);
            d.set_attr(foot, "class", "pr-sheet__foot foot");
        }
        let m = run(&d);
        assert!(
            m.findings.iter().any(|f| f.check == "align.top" && (f.fix.as_ref().unwrap().px - 28.0).abs() <= 0.2),
            "scrolled uneven card footer must still fire: {:#?}",
            m.findings
        );

        // 2. An <article><header> inside <main> without a site-level <header>
        // must not be treated as the shell's top bar.
        let (mut d2, body2) = page();
        let main2 = d2.add(Some(body2), "main");
        d2.set_rect(main2, 0.0, 0.0, 1200.0, 800.0);
        let art = d2.add(Some(main2), "article");
        d2.set_rect(art, 40.0, 40.0, 800.0, 400.0);
        let art_head = d2.add(Some(art), "header");
        d2.set_rect(art_head, 40.0, 40.0, 800.0, 48.0);
        let art_h1 = d2.add(Some(art_head), "h1");
        d2.set_rect(art_h1, 40.0, 48.0, 300.0, 32.0);
        d2.add_text(art_h1, "Article");
        d2.el_mut(art_h1).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(40.0, 48.0, 300.0, 32.0)],
            first: Some(GlyphStart { ch: "A".into(), origin: 40.0, ink_left: 40.4 }),
            first_letter: None,
            last: None,
            baseline: 72.0,
            cap_height: 20.0,
            x_height: 14.0,
            font_size: 24.0,
        });
        let sec = d2.add(Some(art), "section");
        d2.set_rect(sec, 56.0, 140.0, 760.0, 200.0);
        let sec_h2 = d2.add(Some(sec), "h2");
        d2.set_rect(sec_h2, 56.0, 140.0, 300.0, 28.0);
        d2.add_text(sec_h2, "Section");
        d2.el_mut(sec_h2).glyph_edges = Some(GlyphEdges {
            lines: vec![Rect::from_xywh(56.0, 140.0, 300.0, 28.0)],
            first: Some(GlyphStart { ch: "S".into(), origin: 56.0, ink_left: 56.4 }),
            first_letter: None,
            last: None,
            baseline: 162.0,
            cap_height: 18.0,
            x_height: 12.0,
            font_size: 20.0,
        });
        assert!(run(&d2).findings.is_empty(), "article header inside main must not trip top-bar check: {:#?}", run(&d2).findings);

        // 3. Two independent classless <div> containers under <body> with the
        // same 2px <p> offset must stay two separate findings, not collapse.
        let (mut d3, body3) = page();
        for y in [40.0, 340.0] {
            let box_el = bar(&mut d3, body3, 40.0, y, 400.0, 140.0);
            for (idx, x) in [56.0, 56.0, 58.0].into_iter().enumerate() {
                let p = d3.add(Some(box_el), "p");
                let py = y + 16.0 + idx as f64 * 32.0;
                d3.set_rect(p, x, py, 200.0, 20.0);
                d3.add_text(p, "Line");
                d3.el_mut(p).glyph_edges = Some(GlyphEdges {
                    lines: vec![Rect::from_xywh(x, py, 200.0, 20.0)],
                    first: Some(GlyphStart { ch: "L".into(), origin: x, ink_left: x + 0.3 }),
                    first_letter: None,
                    last: None,
                    baseline: py + 15.0,
                    cap_height: 10.0,
                    x_height: 7.0,
                    font_size: 14.0,
                });
            }
        }
        let m3 = run(&d3);
        assert_eq!(m3.findings.len(), 2, "unrelated classless blocks must not collapse: {:#?}", m3.findings);
    }

    #[test]
    fn focused_element_outline_does_not_expand_surface_edge() {
        // 1. Focused textarea with :focus-visible outline: 2px solid + outline-offset: 2px
        // stacked flush on x=40 with its unfocused labels/siblings must NOT fire align.left.
        let (mut d, body) = page();
        let form = d.add(Some(body), "form");
        d.set_rect(form, 40.0, 40.0, 480.0, 320.0);
        let lbl1 = para(&mut d, form, 40.0, 40.0, 200.0, "left", None);
        let _ = lbl1;
        let ta = d.add(Some(form), "textarea");
        d.set_rect(ta, 40.0, 76.0, 420.0, 96.0);
        d.set_style(ta, "backgroundColor", "rgb(255, 255, 255)");
        d.set_style(ta, "borderTopWidth", "1px");
        d.set_style(ta, "borderTopStyle", "solid");
        d.set_style(ta, "borderTopColor", "rgb(200, 200, 200)");
        d.set_style(ta, "outlineStyle", "solid");
        d.set_style(ta, "outlineWidth", "2px");
        d.set_style(ta, "outlineOffset", "2px");
        d.el_mut(ta).selectors.push(":focus".into());
        d.el_mut(ta).selectors.push(":focus-visible".into());
        let lbl2 = para(&mut d, form, 40.0, 188.0, 200.0, "left", None);
        let _ = lbl2;
        let lbl3 = para(&mut d, form, 40.0, 224.0, 200.0, "left", None);
        let _ = lbl3;
        let m = run(&d);
        assert!(
            m.findings.is_empty(),
            "focused element focus-ring outline must not expand its visual box: {:#?}",
            m.findings
        );

        // 2. Unfocused surface with a static outline: 2px + outline-offset: 2px
        // still counts its painted outline edge (4px left of x=40).
        d.el_mut(ta).selectors.clear();
        let m2 = run(&d);
        assert!(
            m2.findings.iter().any(|f| f.check == "align.left"),
            "unfocused static outline should still expand the painted surface edge: {:#?}",
            m2.findings
        );
    }

    #[test]
    fn full_bleed_band_in_card_skips_box_shift_while_preserving_misaligned_inner_text_and_staggered_cards() {
        let make_text = |d: &mut FakeDom, parent: ElId, tag: &str, text: &str, x: f64, y: f64, w: f64, h: f64| {
            let el = d.add(Some(parent), tag);
            d.set_rect(el, x, y, w, h);
            d.add_text(el, text);
            d.el_mut(el).glyph_edges = Some(GlyphEdges {
                lines: vec![Rect::from_xywh(x, y, w, h)],
                first: Some(GlyphStart { ch: text.chars().next().unwrap_or('A').to_string(), origin: x, ink_left: x + 0.3 }),
                first_letter: None,
                last: None,
                baseline: y + h - 4.0,
                cap_height: 10.0,
                x_height: 7.0,
                font_size: 14.0,
            });
            el
        };

        // 1. Padded-band FP shape: full-bleed grey header bar flush with its
        // enclosing 1px-bordered card (`442..1262` -> inner `443..1261`) above
        // padded inner cards (`459..713`, 16px inset). Header text sits at 457
        // (14px padding). Moving the header bar 16px right would detach it from
        // the card wall -> must pass cleanly.
        let (mut d1, body1) = page();
        let panel = bar(&mut d1, body1, 442.0, 100.0, 820.0, 320.0);
        let header = bar(&mut d1, panel, 443.0, 101.0, 818.0, 50.0);
        make_text(&mut d1, header, "span", "Inspecting ValidationReport", 457.0, 116.0, 220.0, 20.0);
        let datum1 = bar(&mut d1, panel, 459.0, 165.0, 254.0, 100.0);
        make_text(&mut d1, datum1, "p", "flags=ioos", 471.0, 180.0, 120.0, 20.0);
        let datum2 = bar(&mut d1, panel, 459.0, 280.0, 254.0, 100.0);
        make_text(&mut d1, datum2, "p", "strict=False", 471.0, 295.0, 120.0, 20.0);
        assert!(
            run(&d1).findings.is_empty(),
            "full-bleed header band inside card must not be pulled off card wall: {:#?}",
            run(&d1).findings
        );

        // 2. Misaligned inner text TP preservation: full-bleed header band
        // flush with card walls (`100..500`), whose inner `h3` starts 4px right
        // (`120`) of the 3 body paragraphs (`116`) below it -> must flag `h3`
        // (moving text left 4px), never the full-bleed header band box.
        let (mut d2, body2) = page();
        let card = bar(&mut d2, body2, 100.0, 40.0, 400.0, 260.0);
        let band = bar(&mut d2, card, 101.0, 41.0, 398.0, 48.0);
        make_text(&mut d2, band, "h3", "Summary", 120.0, 55.0, 140.0, 20.0);
        for (i, y) in [108.0, 140.0, 172.0].into_iter().enumerate() {
            make_text(&mut d2, card, "p", &format!("Row {i}"), 116.0, y, 220.0, 20.0);
        }
        let m2 = run(&d2);
        assert_eq!(m2.findings.len(), 1, "expected 1 finding on misaligned header text: {:#?}", m2.findings);
        assert!(
            m2.findings[0].subject.selector.contains("h3"),
            "finding must target inner h3 text, not header band: {:#?}",
            m2.findings[0]
        );
        assert_eq!(m2.findings[0].fix.as_ref().unwrap().direction, "left");
        assert!((m2.findings[0].fix.as_ref().unwrap().px - 4.0).abs() <= 0.2);

        // 3. Staggered standalone cards TP preservation: a non-full-bleed card
        // at x=100 (inner text at x=108, not aligned to 116) stacked over two
        // cards at x=116 on the page must still fire `align.left` 16px right.
        let (mut d3, body3) = page();
        let stray = bar(&mut d3, body3, 100.0, 40.0, 320.0, 80.0);
        make_text(&mut d3, stray, "p", "Stray card", 108.0, 60.0, 140.0, 20.0);
        let c1 = bar(&mut d3, body3, 116.0, 140.0, 320.0, 80.0);
        make_text(&mut d3, c1, "p", "Aligned 1", 132.0, 160.0, 140.0, 20.0);
        let c2 = bar(&mut d3, body3, 116.0, 240.0, 320.0, 80.0);
        make_text(&mut d3, c2, "p", "Aligned 2", 132.0, 260.0, 140.0, 20.0);
        let m3 = run(&d3);
        assert!(
            m3.findings.iter().any(|f| {
                f.check == "align.left"
                    && f.fix.as_ref().is_some_and(|x| x.direction == "right" && (x.px - 16.0).abs() <= 0.2)
            }),
            "staggered non-full-bleed card must still fire 16px right: {:#?}",
            m3.findings
        );

        // 4. Reverse direction (header + footer full-bleed bands supporting x=101
        // around a padded body card at x=117..371): the body card becomes `mover`
        // with less support than the two bands, and must keep its 16px padding
        // instead of being pulled left onto the card wall.
        let (mut d4, body4) = page();
        let outer4 = bar(&mut d4, body4, 100.0, 40.0, 400.0, 320.0);
        let hdr4 = bar(&mut d4, outer4, 101.0, 41.0, 398.0, 48.0);
        make_text(&mut d4, hdr4, "span", "Header", 117.0, 55.0, 120.0, 20.0);
        let mid4 = bar(&mut d4, outer4, 117.0, 105.0, 254.0, 120.0);
        make_text(&mut d4, mid4, "p", "Body card", 133.0, 120.0, 120.0, 20.0);
        let ftr4 = bar(&mut d4, outer4, 101.0, 241.0, 398.0, 48.0);
        make_text(&mut d4, ftr4, "span", "Footer", 117.0, 255.0, 120.0, 20.0);
        let m4 = run(&d4);
        assert!(
            m4.findings.is_empty(),
            "padded body card between full-bleed header and footer bands must keep its padding: {:#?}",
            m4.findings
        );
    }
}
