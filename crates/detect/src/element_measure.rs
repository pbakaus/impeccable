//! Single-element rendered-page measurements for `impeccable detect --element`.
//!
//! Pure data types, contrast compositing, focus-indicator diffing, and text
//! formatting live here so `crates/detect` stays free of browser/CDP
//! dependencies while `crates/browser` populates the raw DOM/CDP reads.

use impeccable_core::color::{
    color_to_hex, composite_color_over, contrast_ratio, parse_any_color, Rgba,
};
use serde::{Deserialize, Serialize};

/// Complete rendered measurement of one element on a page.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ElementMeasure {
    pub url: String,
    pub selector: String,
    pub matched_count: usize,
    pub viewport: ViewportSize,
    pub element: ElementIdentity,
    pub target_size: TargetSizeReport,
    pub contrast: ContrastReport,
    pub focus: FocusReport,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct ViewportSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ElementIdentity {
    pub tag: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub selector: String,
    #[serde(rename = "box")]
    pub rect: ElementBox,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct ElementBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl ElementBox {
    pub fn rounded(x: f64, y: f64, width: f64, height: f64) -> Self {
        let r = |v: f64| (v * 10.0).round() / 10.0;
        Self { x: r(x), y: r(y), width: r(width), height: r(height) }
    }

    pub fn meets_24px(&self) -> bool {
        self.width >= 24.0 && self.height >= 24.0
    }

    pub fn meets_44px(&self) -> bool {
        self.width >= 44.0 && self.height >= 44.0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TargetSizeReport {
    #[serde(rename = "box")]
    pub rect: ElementBox,
    pub interactive: bool,
    pub meets_24px: bool,
    pub meets_44px: bool,
    pub interactive_children: Vec<InteractiveChild>,
    #[serde(skip_serializing_if = "is_false", default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InteractiveChild {
    pub selector: String,
    pub tag: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub width: f64,
    pub height: f64,
    pub x: f64,
    pub y: f64,
    pub meets_24px: bool,
    pub meets_44px: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ContrastReport {
    pub run_count: usize,
    pub failing_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_ratio: Option<f64>,
    pub runs: Vec<ContrastRun>,
    #[serde(skip_serializing_if = "is_false", default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ContrastRun {
    pub text: String,
    pub selector: String,
    pub ratio: f64,
    pub fg: String,
    pub bg: String,
    pub font_size_px: f64,
    pub font_weight: u16,
    pub large_text: bool,
    pub aa_threshold: f64,
    pub passes_aa: bool,
    #[serde(skip_serializing_if = "is_false", default)]
    pub has_background_image: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FocusReport {
    pub focusable_count: usize,
    pub missing_visible_focus_count: usize,
    pub entries: Vec<FocusEntry>,
    #[serde(skip_serializing_if = "is_false", default)]
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FocusEntry {
    pub selector: String,
    pub tag: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub focus_visible_changed: bool,
    pub focus_changed: bool,
    pub outline_suppressed: bool,
    pub indicators: Vec<String>,
    pub outline: String,
    pub box_shadow: String,
    #[serde(skip_serializing_if = "is_false", default)]
    pub unmeasured: bool,
}

/// Raw computed style snapshot captured at rest or under a forced CDP
/// `:focus-visible` / `:focus` pseudo-state.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FocusStyleSnapshot {
    pub outline_style: String,
    pub outline_width: String,
    pub outline_color: String,
    pub outline_offset: String,
    pub box_shadow: String,
    pub border_top: String,
    pub border_right: String,
    pub border_bottom: String,
    pub border_left: String,
    pub background_color: String,
    pub color: String,
    pub text_decoration_line: String,
}

/// One ancestor layer in outermost-to-innermost DOM order (`html` -> element),
/// carrying that element's own CSS `opacity` so opacity stacking contexts blend
/// both the subtree's background and foreground over the outer backdrop.
#[derive(Debug, Clone, PartialEq)]
pub struct AncestorLayer {
    pub background_color: Option<String>,
    pub opacity: f64,
}

/// Raw text run captured from the DOM before WCAG contrast compositing.
#[derive(Debug, Clone, PartialEq)]
pub struct RawContrastRun {
    pub text: String,
    pub selector: String,
    pub fg_color: String,
    /// Ancestor layers ordered outermost-first (`html` -> owning element).
    pub layers: Vec<AncestorLayer>,
    pub font_size_px: f64,
    pub font_weight: u16,
    pub has_background_image: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Blend `over` (already opaque) on top of `under` (opaque) at group opacity `alpha`.
fn blend_group(over: &Rgba, under: &Rgba, alpha: f64) -> Rgba {
    let a = alpha.clamp(0.0, 1.0);
    Rgba::new(
        (over.r * a + under.r * (1.0 - a)).round(),
        (over.g * a + under.g * (1.0 - a)).round(),
        (over.b * a + under.b * (1.0 - a)).round(),
        1.0,
    )
}

/// Composite outermost-to-innermost ancestor layers (honoring CSS group
/// `opacity` on each ancestor stacking context) over a white browser canvas,
/// then score WCAG 2.1 contrast between the painted foreground and background.
pub fn compute_contrast_run(raw: &RawContrastRun) -> Option<ContrastRun> {
    let fg = parse_any_color(Some(&raw.fg_color))?;
    if raw.layers.iter().any(|l| l.opacity <= 0.0) {
        return None;
    }

    fn eval_layers(layers: &[AncestorLayer], fg: &Rgba, outer: &Rgba) -> (Rgba, Rgba) {
        let Some((first, rest)) = layers.split_first() else {
            return (outer.clone(), composite_color_over(fg, outer));
        };
        let op = first.opacity.clamp(0.0, 1.0);
        let mut local_bg = outer.clone();
        if let Some(ref bg_str) = first.background_color {
            if let Some(c) = parse_any_color(Some(bg_str)) {
                if c.a.unwrap_or(1.0) > 0.0 {
                    local_bg = composite_color_over(&c, outer);
                }
            }
        }
        let (child_bg, child_fg) = eval_layers(rest, fg, &local_bg);
        if op < 1.0 {
            (blend_group(&child_bg, outer, op), blend_group(&child_fg, outer, op))
        } else {
            (child_bg, child_fg)
        }
    }

    let canvas = Rgba::new(255.0, 255.0, 255.0, 1.0);
    let (painted_bg, painted_fg) = eval_layers(&raw.layers, &fg, &canvas);

    let ratio = round2(contrast_ratio(&painted_fg, &painted_bg));
    // WCAG 2.1 large text: >= 18pt (24px) regular, or >= 14pt (~18.66px) bold (>= 700).
    let large_text = raw.font_size_px >= 24.0
        || (raw.font_size_px >= 18.66 && raw.font_weight >= 700);
    let aa_threshold = if large_text { 3.0 } else { 4.5 };
    Some(ContrastRun {
        text: raw.text.clone(),
        selector: raw.selector.clone(),
        ratio,
        fg: color_to_hex(Some(&painted_fg)),
        bg: color_to_hex(Some(&painted_bg)),
        font_size_px: round1(raw.font_size_px),
        font_weight: raw.font_weight,
        large_text,
        aa_threshold,
        passes_aa: ratio >= aa_threshold,
        has_background_image: raw.has_background_image,
    })
}

fn parse_px(value: &str) -> f64 {
    value
        .trim()
        .strip_suffix("px")
        .unwrap_or(value.trim())
        .parse::<f64>()
        .unwrap_or(0.0)
}

fn is_visible_outline(s: &FocusStyleSnapshot) -> bool {
    let style = s.outline_style.trim().to_ascii_lowercase();
    if style.is_empty() || style == "none" || style == "hidden" {
        return false;
    }
    if parse_px(&s.outline_width) <= 0.0 {
        return false;
    }
    match parse_any_color(Some(&s.outline_color)) {
        Some(c) => c.a.unwrap_or(1.0) > 0.0,
        None => true,
    }
}

fn format_outline(s: &FocusStyleSnapshot) -> String {
    if !is_visible_outline(s) {
        return "none".to_string();
    }
    let color = parse_any_color(Some(&s.outline_color))
        .map(|c| color_to_hex(Some(&c)))
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| s.outline_color.trim().to_string());
    let offset = parse_px(&s.outline_offset);
    if offset.abs() > 0.01 {
        format!(
            "{} {} {} (offset {})",
            s.outline_width.trim(),
            s.outline_style.trim(),
            color,
            s.outline_offset.trim()
        )
    } else {
        format!("{} {} {}", s.outline_width.trim(), s.outline_style.trim(), color)
    }
}

fn format_border_side(raw: &str) -> String {
    let trimmed = raw.trim();
    let mut parts = trimmed.splitn(3, ' ');
    let (Some(w), Some(style), Some(color)) = (parts.next(), parts.next(), parts.next()) else {
        return trimmed.to_string();
    };
    let hex = parse_any_color(Some(color.trim()))
        .map(|c| color_to_hex(Some(&c)))
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| color.trim().to_string());
    format!("{w} {style} {hex}")
}

fn is_visible_shadow(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && !t.eq_ignore_ascii_case("none")
}

fn diff_state_indicators(rest: &FocusStyleSnapshot, focused: &FocusStyleSnapshot) -> Vec<String> {
    let mut indicators = Vec::new();

    let rest_outline = format_outline(rest);
    let foc_outline = format_outline(focused);
    if foc_outline != "none" && foc_outline != rest_outline {
        indicators.push(format!("outline: {foc_outline}"));
    }

    if focused.box_shadow.trim() != rest.box_shadow.trim() && is_visible_shadow(&focused.box_shadow) {
        indicators.push(format!("box-shadow: {}", focused.box_shadow.trim()));
    }

    let sides = [
        ("border-top", rest.border_top.trim(), focused.border_top.trim()),
        ("border-right", rest.border_right.trim(), focused.border_right.trim()),
        ("border-bottom", rest.border_bottom.trim(), focused.border_bottom.trim()),
        ("border-left", rest.border_left.trim(), focused.border_left.trim()),
    ];
    let changed_sides: Vec<(&str, &str)> = sides
        .iter()
        .filter(|(_, r, f)| r != f)
        .map(|(name, _, f)| (*name, *f))
        .collect();
    if !changed_sides.is_empty() {
        let all_same = changed_sides.len() == 4
            && changed_sides.iter().all(|(_, v)| *v == changed_sides[0].1);
        if all_same {
            indicators.push(format!("border: {}", format_border_side(changed_sides[0].1)));
        } else {
            for (name, val) in changed_sides {
                indicators.push(format!("{name}: {}", format_border_side(val)));
            }
        }
    }

    if focused.background_color.trim() != rest.background_color.trim() {
        let bg = parse_any_color(Some(&focused.background_color))
            .map(|c| color_to_hex(Some(&c)))
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| focused.background_color.trim().to_string());
        indicators.push(format!("background: {bg}"));
    }

    if focused.color.trim() != rest.color.trim() {
        let fg = parse_any_color(Some(&focused.color))
            .map(|c| color_to_hex(Some(&c)))
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| focused.color.trim().to_string());
        indicators.push(format!("color: {fg}"));
    }

    if focused.text_decoration_line.trim() != rest.text_decoration_line.trim()
        && !focused.text_decoration_line.trim().eq_ignore_ascii_case("none")
    {
        indicators.push(format!("text-decoration: {}", focused.text_decoration_line.trim()));
    }

    indicators
}

/// Compare rest, `:focus-visible`, and `:focus` computed styles for one
/// focusable element.
pub fn diff_focus_styles(
    selector: String,
    tag: String,
    role: Option<String>,
    label: Option<String>,
    rest: &FocusStyleSnapshot,
    focus_visible: &FocusStyleSnapshot,
    focus: &FocusStyleSnapshot,
) -> FocusEntry {
    let fv_indicators = diff_state_indicators(rest, focus_visible);
    let f_indicators = diff_state_indicators(rest, focus);
    let focus_visible_changed = !fv_indicators.is_empty();
    let focus_changed = !f_indicators.is_empty();
    let outline = format_outline(focus_visible);
    let box_shadow = if is_visible_shadow(&focus_visible.box_shadow) {
        focus_visible.box_shadow.trim().to_string()
    } else {
        "none".to_string()
    };
    let outline_suppressed = !focus_visible_changed && outline == "none";
    let indicators = if !fv_indicators.is_empty() {
        fv_indicators
    } else if !f_indicators.is_empty() {
        f_indicators
    } else {
        vec!["none".to_string()]
    };
    FocusEntry {
        selector,
        tag,
        role,
        label,
        focus_visible_changed,
        focus_changed,
        outline_suppressed,
        indicators,
        outline,
        box_shadow,
        unmeasured: false,
    }
}

/// Record a focusable control whose pseudo-state could not be queried via CDP
/// (e.g. detached mid-probe or inside an unreachable shadow root) without
/// fabricating a missing-focus failure.
pub fn unmeasured_focus_entry(
    selector: String,
    tag: String,
    role: Option<String>,
    label: Option<String>,
    rest: &FocusStyleSnapshot,
) -> FocusEntry {
    FocusEntry {
        selector,
        tag,
        role,
        label,
        focus_visible_changed: false,
        focus_changed: false,
        outline_suppressed: false,
        indicators: vec!["unmeasured".to_string()],
        outline: format_outline(rest),
        box_shadow: if is_visible_shadow(&rest.box_shadow) {
            rest.box_shadow.trim().to_string()
        } else {
            "none".to_string()
        },
        unmeasured: true,
    }
}

/// Concise human- and agent-readable summary for text mode (non-`--json`).
pub fn format_element_measure_text(m: &ElementMeasure) -> String {
    let mut out = String::new();
    let role_part = m
        .element
        .role
        .as_deref()
        .map(|r| format!(" role={r}"))
        .unwrap_or_default();
    let label_part = m
        .element
        .label
        .as_deref()
        .map(|l| format!(" \"{l}\""))
        .unwrap_or_default();
    out.push_str(&format!(
        "Element: {} (<{}{}>{}) at {} ({}x{}, matched {})\n",
        m.selector,
        m.element.tag,
        role_part,
        label_part,
        m.url,
        m.viewport.width,
        m.viewport.height,
        m.matched_count,
    ));

    out.push_str(&format!(
        "\nTarget size:\n  root: {:.1}x{:.1}px (at {:.1}, {:.1}) interactive={} 24px={} 44px={}\n",
        m.target_size.rect.width,
        m.target_size.rect.height,
        m.target_size.rect.x,
        m.target_size.rect.y,
        m.target_size.interactive,
        if m.target_size.meets_24px { "pass" } else { "fail" },
        if m.target_size.meets_44px { "pass" } else { "fail" },
    ));
    for c in &m.target_size.interactive_children {
        let lbl = c.label.as_deref().unwrap_or("");
        out.push_str(&format!(
            "  child {}: {:.1}x{:.1}px ({}{}) 24px={} 44px={}\n",
            c.selector,
            c.width,
            c.height,
            c.tag,
            if lbl.is_empty() { String::new() } else { format!(" \"{lbl}\"") },
            if c.meets_24px { "pass" } else { "fail" },
            if c.meets_44px { "pass" } else { "fail" },
        ));
    }

    out.push_str(&format!(
        "\nContrast ({} runs, {} failing AA{}):\n",
        m.contrast.run_count,
        m.contrast.failing_count,
        m.contrast
            .min_ratio
            .map(|r| format!(", min {:.2}:1", r))
            .unwrap_or_default(),
    ));
    for r in &m.contrast.runs {
        let img_note = if r.has_background_image { " [over background-image]" } else { "" };
        out.push_str(&format!(
            "  {:.2}:1 (need {:.1}:1 {}) {} on {} ({:.1}px/{}) \"{}\"{}\n",
            r.ratio,
            r.aa_threshold,
            if r.passes_aa { "pass" } else { "FAIL" },
            r.fg,
            r.bg,
            r.font_size_px,
            r.font_weight,
            r.text,
            img_note,
        ));
    }

    out.push_str(&format!(
        "\nFocus ({} focusable, {} missing visible :focus-visible):\n",
        m.focus.focusable_count, m.focus.missing_visible_focus_count,
    ));
    if let Some(note) = &m.focus.note {
        out.push_str(&format!("  {note}\n"));
    }
    for e in &m.focus.entries {
        let status = if e.unmeasured {
            "unmeasured"
        } else if e.focus_visible_changed {
            "visible"
        } else if e.outline_suppressed {
            "MISSING (outline suppressed)"
        } else {
            "MISSING"
        };
        out.push_str(&format!(
            "  {} (<{}>): {} — {}\n",
            e.selector,
            e.tag,
            status,
            e.indicators.join("; "),
        ));
    }
    for n in &m.notes {
        out.push_str(&format!("\nNote: {n}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_composites_stacked_backgrounds_and_ancestor_group_opacity() {
        let run = compute_contrast_run(&RawContrastRun {
            text: "Continue".into(),
            selector: "button.cta".into(),
            fg_color: "rgb(204, 204, 204)".into(),
            layers: vec![
                AncestorLayer { background_color: Some("rgb(255, 255, 255)".into()), opacity: 1.0 },
                AncestorLayer { background_color: Some("rgba(0, 0, 0, 0)".into()), opacity: 1.0 },
            ],
            font_size_px: 14.0,
            font_weight: 500,
            has_background_image: false,
        })
        .expect("valid colors");
        assert!((run.ratio - 1.61).abs() < 0.05, "got {}", run.ratio);
        assert!(!run.large_text);
        assert_eq!(run.aa_threshold, 4.5);
        assert!(!run.passes_aa);
        assert_eq!(run.fg, "#cccccc");
        assert_eq!(run.bg, "#ffffff");

        // Group opacity on an ancestor (#000 bg + #fff text inside opacity: 0.5 on #fff):
        // bg becomes #808080 and fg stays #ffffff (50% white over 50% white = #ffffff),
        // giving ~3.95:1 rather than mis-compositing 50% fg onto opaque #000.
        let grouped = compute_contrast_run(&RawContrastRun {
            text: "Faded pill".into(),
            selector: "span".into(),
            fg_color: "rgb(255, 255, 255)".into(),
            layers: vec![
                AncestorLayer { background_color: Some("rgb(255, 255, 255)".into()), opacity: 1.0 },
                AncestorLayer { background_color: Some("rgb(0, 0, 0)".into()), opacity: 0.5 },
                AncestorLayer { background_color: None, opacity: 1.0 },
            ],
            font_size_px: 14.0,
            font_weight: 400,
            has_background_image: false,
        })
        .expect("valid grouped opacity");
        assert_eq!(grouped.bg, "#808080");
        assert_eq!(grouped.fg, "#ffffff");
        assert!((grouped.ratio - 3.95).abs() < 0.08, "got {}", grouped.ratio);
        assert!(!grouped.passes_aa);

        // Zero ancestor opacity yields None (invisible text).
        assert!(compute_contrast_run(&RawContrastRun {
            text: "Hidden".into(),
            selector: "span".into(),
            fg_color: "rgb(0, 0, 0)".into(),
            layers: vec![AncestorLayer { background_color: None, opacity: 0.0 }],
            font_size_px: 14.0,
            font_weight: 400,
            has_background_image: false,
        })
        .is_none());
    }

    #[test]
    fn contrast_uses_3_to_1_for_large_bold_text() {
        let run = compute_contrast_run(&RawContrastRun {
            text: "Headline".into(),
            selector: "h2".into(),
            fg_color: "rgb(118, 118, 118)".into(),
            layers: vec![AncestorLayer {
                background_color: Some("rgb(255, 255, 255)".into()),
                opacity: 1.0,
            }],
            font_size_px: 19.0,
            font_weight: 700,
            has_background_image: false,
        })
        .expect("valid colors");
        assert!(run.large_text);
        assert_eq!(run.aa_threshold, 3.0);
        assert!(run.passes_aa);
    }

    #[test]
    fn focus_detects_outline_box_shadow_single_border_side_and_suppressed() {
        let rest = FocusStyleSnapshot {
            outline_style: "none".into(),
            outline_width: "0px".into(),
            outline_color: "rgb(0, 0, 0)".into(),
            outline_offset: "0px".into(),
            box_shadow: "rgba(0, 0, 0, 0.1) 0px 1px 2px 0px".into(),
            border_top: "0px none rgb(0, 0, 0)".into(),
            border_right: "0px none rgb(0, 0, 0)".into(),
            border_bottom: "1px solid rgb(200, 200, 200)".into(),
            border_left: "0px none rgb(0, 0, 0)".into(),
            background_color: "rgb(255, 255, 255)".into(),
            color: "rgb(20, 20, 20)".into(),
            text_decoration_line: "none".into(),
        };

        // Case 1: explicit :focus-visible outline
        let mut with_outline = rest.clone();
        with_outline.outline_style = "solid".into();
        with_outline.outline_width = "2px".into();
        with_outline.outline_color = "rgb(11, 95, 255)".into();
        with_outline.outline_offset = "2px".into();
        let e1 = diff_focus_styles("button.ok".into(), "button".into(), None, None, &rest, &with_outline, &rest);
        assert!(e1.focus_visible_changed);
        assert!(!e1.focus_changed);
        assert!(!e1.outline_suppressed);
        assert_eq!(e1.indicators, vec!["outline: 2px solid #0b5fff (offset 2px)"]);

        // Case 2: outline: none replaced with a box-shadow ring
        let mut with_ring = rest.clone();
        with_ring.box_shadow = "rgb(11, 95, 255) 0px 0px 0px 3px".into();
        let e2 = diff_focus_styles("button.ring".into(), "button".into(), None, None, &rest, &with_ring, &with_ring);
        assert!(e2.focus_visible_changed);
        assert!(!e2.outline_suppressed);
        assert!(e2.indicators[0].starts_with("box-shadow:"));

        // Case 3: single-side border-bottom change reports border-bottom (not border-top)
        let mut with_underline = rest.clone();
        with_underline.border_bottom = "2px solid rgb(11, 95, 255)".into();
        let e3 = diff_focus_styles("input.line".into(), "input".into(), None, None, &rest, &with_underline, &with_underline);
        assert!(e3.focus_visible_changed);
        assert_eq!(e3.indicators, vec!["border-bottom: 2px solid #0b5fff"]);

        // Case 4: outline: none with unchanged rest box-shadow -> missing!
        let e4 = diff_focus_styles("button.bad".into(), "button".into(), None, None, &rest, &rest, &rest);
        assert!(!e4.focus_visible_changed);
        assert!(e4.outline_suppressed);
        assert_eq!(e4.indicators, vec!["none"]);
    }
}
