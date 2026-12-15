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

    pub fn meets_px(raw_width: f64, raw_height: f64, min_px: f64) -> bool {
        raw_width >= min_px && raw_height >= min_px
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
    #[serde(skip_serializing_if = "is_zero", default)]
    pub unmeasured_count: usize,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ratio: Option<f64>,
    pub fg: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bg: Option<String>,
    pub font_size_px: f64,
    pub font_weight: u16,
    pub large_text: bool,
    pub aa_threshold: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passes_aa: Option<bool>,
    #[serde(skip_serializing_if = "is_false", default)]
    pub has_background_image: bool,
    #[serde(skip_serializing_if = "is_false", default)]
    pub unmeasured: bool,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub unmeasured_reason: Option<String>,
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

fn is_zero(n: &usize) -> bool {
    *n == 0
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
///
/// When `has_background_image` is true, CSS `backgroundColor` alone cannot
/// prove the painted backdrop behind the text (e.g. a dark gradient on a white
/// page), so the run is reported as `unmeasured` with `ratio: None` and
/// `passes_aa: None` instead of emitting a false pass or fail.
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

    // WCAG 2.1 large text: >= 18pt (24px) regular, or >= 14pt (~18.66px) bold (>= 700).
    // Compare unrounded font size and contrast ratio against thresholds; round only for display.
    let large_text = raw.font_size_px >= 24.0
        || (raw.font_size_px >= 18.66 && raw.font_weight >= 700);
    let aa_threshold = if large_text { 3.0 } else { 4.5 };

    if raw.has_background_image {
        return Some(ContrastRun {
            text: raw.text.clone(),
            selector: raw.selector.clone(),
            ratio: None,
            fg: color_to_hex(Some(&painted_fg)),
            bg: None,
            font_size_px: round1(raw.font_size_px),
            font_weight: raw.font_weight,
            large_text,
            aa_threshold,
            passes_aa: None,
            has_background_image: true,
            unmeasured: true,
            unmeasured_reason: Some("over background-image or gradient".to_string()),
        });
    }

    let raw_ratio = contrast_ratio(&painted_fg, &painted_bg);
    Some(ContrastRun {
        text: raw.text.clone(),
        selector: raw.selector.clone(),
        ratio: Some(round2(raw_ratio)),
        fg: color_to_hex(Some(&painted_fg)),
        bg: Some(color_to_hex(Some(&painted_bg))),
        font_size_px: round1(raw.font_size_px),
        font_weight: raw.font_weight,
        large_text,
        aa_threshold,
        passes_aa: Some(raw_ratio >= aa_threshold),
        has_background_image: false,
        unmeasured: false,
        unmeasured_reason: None,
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

/// True only when a computed border shorthand (`"<width> <style> <color>"`)
/// can actually paint pixels (non-empty/non-none/non-hidden style, width > 0,
/// and color alpha > 0).
fn is_visible_border(raw: &str) -> bool {
    let trimmed = raw.trim();
    let mut parts = trimmed.splitn(3, ' ');
    let (Some(w), Some(style), Some(color)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let st = style.trim().to_ascii_lowercase();
    if st.is_empty() || st == "none" || st == "hidden" {
        return false;
    }
    if parse_px(w) <= 0.0 {
        return false;
    }
    match parse_any_color(Some(color.trim())) {
        Some(c) => c.a.unwrap_or(1.0) > 0.0,
        None => true,
    }
}

fn format_border_side(raw: &str) -> String {
    let trimmed = raw.trim();
    if !is_visible_border(trimmed) {
        return "none".to_string();
    }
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

/// Split a CSS `box-shadow` value into top-level comma-separated shadow layers
/// without splitting inside `rgb(...)` / `rgba(...)` / `color(...)` parentheses.
fn split_shadow_layers(s: &str) -> Vec<&str> {
    let mut layers = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                layers.push(s[start..idx].trim());
                start = idx + 1;
            }
            _ => {}
        }
    }
    let tail = s[start..].trim();
    if !tail.is_empty() {
        layers.push(tail);
    }
    layers
}

/// True only when at least one shadow layer paints visible pixels (non-zero
/// alpha color AND at least one non-zero offset, blur, or spread length).
fn is_visible_shadow(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("none") {
        return false;
    }
    for layer in split_shadow_layers(t) {
        if layer.is_empty() || layer.eq_ignore_ascii_case("none") {
            continue;
        }
        // Extract computed color token (Chrome serializes color first or last,
        // e.g. `rgba(0, 0, 0, 0) 0px 0px 0px 3px`).
        let mut color_alpha_ok = true;
        if let Some(open) = layer.find('(') {
            if let Some(close_rel) = layer[open..].find(')') {
                let fn_start = layer[..open]
                    .rfind(|c: char| c.is_whitespace())
                    .map(|i| i + 1)
                    .unwrap_or(0);
                let color_token = &layer[fn_start..=open + close_rel];
                if let Some(c) = parse_any_color(Some(color_token)) {
                    color_alpha_ok = c.a.unwrap_or(1.0) > 0.0;
                }
            }
        } else {
            for tok in layer.split_whitespace() {
                if tok.eq_ignore_ascii_case("transparent") {
                    color_alpha_ok = false;
                } else if let Some(c) = parse_any_color(Some(tok)) {
                    color_alpha_ok = c.a.unwrap_or(1.0) > 0.0;
                }
            }
        }
        if !color_alpha_ok {
            continue;
        }
        // Strip parenthesized color expressions before checking pixel lengths.
        let mut stripped = String::with_capacity(layer.len());
        let mut depth = 0usize;
        for ch in layer.chars() {
            match ch {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                _ if depth == 0 => stripped.push(ch),
                _ => {}
            }
        }
        let has_nonzero_len = stripped
            .split_whitespace()
            .any(|tok| tok.ends_with("px") && parse_px(tok).abs() > 0.01);
        if has_nonzero_len {
            return true;
        }
    }
    false
}

fn colors_visually_differ(a: &str, b: &str) -> bool {
    let ta = a.trim();
    let tb = b.trim();
    if ta == tb {
        return false;
    }
    if let (Some(ca), Some(cb)) = (parse_any_color(Some(ta)), parse_any_color(Some(tb))) {
        let aa = ca.a.unwrap_or(1.0);
        let ab = cb.a.unwrap_or(1.0);
        if aa <= 0.0 && ab <= 0.0 {
            return false;
        }
        return (ca.r - cb.r).abs() > 0.5
            || (ca.g - cb.g).abs() > 0.5
            || (ca.b - cb.b).abs() > 0.5
            || (aa - ab).abs() > 0.01;
    }
    true
}

fn diff_state_indicators(rest: &FocusStyleSnapshot, focused: &FocusStyleSnapshot) -> Vec<String> {
    let mut indicators = Vec::new();

    let rest_outline = format_outline(rest);
    let foc_outline = format_outline(focused);
    if foc_outline != "none" && foc_outline != rest_outline {
        indicators.push(format!("outline: {foc_outline}"));
    }

    if focused.box_shadow.trim() != rest.box_shadow.trim()
        && (is_visible_shadow(&rest.box_shadow) || is_visible_shadow(&focused.box_shadow))
    {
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
        .filter(|(_, r, f)| r != f && (is_visible_border(r) || is_visible_border(f)))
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

    if colors_visually_differ(&rest.background_color, &focused.background_color) {
        let bg = parse_any_color(Some(&focused.background_color))
            .map(|c| color_to_hex(Some(&c)))
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| focused.background_color.trim().to_string());
        indicators.push(format!("background: {bg}"));
    }

    if colors_visually_differ(&rest.color, &focused.color) {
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

/// Record a focusable control whose pseudo-state could not be cleanly compared
/// (e.g. already focused on an attached page, detached mid-probe, or inside an
/// unreachable shadow root) without fabricating a missing-focus failure.
pub fn unmeasured_focus_entry(
    selector: String,
    tag: String,
    role: Option<String>,
    label: Option<String>,
    rest: &FocusStyleSnapshot,
    reason: &str,
) -> FocusEntry {
    FocusEntry {
        selector,
        tag,
        role,
        label,
        focus_visible_changed: false,
        focus_changed: false,
        outline_suppressed: false,
        indicators: vec![format!("unmeasured ({reason})")],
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
    if m.target_size.truncated {
        out.push_str("  (truncated: interactive children cap reached; later controls were not checked)\n");
    }

    let unmeasured_part = if m.contrast.unmeasured_count > 0 {
        format!(", {} unmeasured", m.contrast.unmeasured_count)
    } else {
        String::new()
    };
    out.push_str(&format!(
        "\nContrast ({} runs, {} failing AA{}{}):\n",
        m.contrast.run_count,
        m.contrast.failing_count,
        unmeasured_part,
        m.contrast
            .min_ratio
            .map(|r| format!(", min {:.2}:1", r))
            .unwrap_or_default(),
    ));
    for r in &m.contrast.runs {
        if r.unmeasured {
            let reason = r
                .unmeasured_reason
                .as_deref()
                .unwrap_or("background cannot be determined from background-color");
            out.push_str(&format!(
                "  unmeasured ({reason}) fg {} ({:.1}px/{}) \"{}\"\n",
                r.fg, r.font_size_px, r.font_weight, r.text,
            ));
        } else {
            out.push_str(&format!(
                "  {:.2}:1 (need {:.1}:1 {}) {} on {} ({:.1}px/{}) \"{}\"\n",
                r.ratio.unwrap_or(0.0),
                r.aa_threshold,
                if r.passes_aa == Some(true) { "pass" } else { "FAIL" },
                r.fg,
                r.bg.as_deref().unwrap_or("?"),
                r.font_size_px,
                r.font_weight,
                r.text,
            ));
        }
    }
    if m.contrast.truncated {
        out.push_str("  (truncated: text run cap reached; remaining text was not checked)\n");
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
    if m.focus.truncated {
        out.push_str("  (truncated: focus target cap reached; remaining controls were not checked)\n");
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
        assert!((run.ratio.unwrap() - 1.61).abs() < 0.05, "got {:?}", run.ratio);
        assert!(!run.large_text);
        assert_eq!(run.aa_threshold, 4.5);
        assert_eq!(run.passes_aa, Some(false));
        assert_eq!(run.fg, "#cccccc");
        assert_eq!(run.bg.as_deref(), Some("#ffffff"));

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
        assert_eq!(grouped.bg.as_deref(), Some("#808080"));
        assert_eq!(grouped.fg, "#ffffff");
        assert!((grouped.ratio.unwrap() - 3.95).abs() < 0.08, "got {:?}", grouped.ratio);
        assert_eq!(grouped.passes_aa, Some(false));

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
    fn contrast_marks_background_image_unmeasured_and_compares_unrounded_thresholds() {
        // Black text over linear-gradient(black, black) on white canvas must NOT pass AA.
        let over_grad = compute_contrast_run(&RawContrastRun {
            text: "Hero title".into(),
            selector: "h1".into(),
            fg_color: "rgb(0, 0, 0)".into(),
            layers: vec![AncestorLayer {
                background_color: Some("rgb(255, 255, 255)".into()),
                opacity: 1.0,
            }],
            font_size_px: 20.0,
            font_weight: 400,
            has_background_image: true,
        })
        .expect("unmeasured run");
        assert!(over_grad.unmeasured);
        assert_eq!(over_grad.passes_aa, None);
        assert_eq!(over_grad.ratio, None);
        assert_eq!(over_grad.bg, None);

        // #767776 on #ffffff has raw contrast ~4.4962 (< 4.5) even though round2() is 4.50.
        let borderline = compute_contrast_run(&RawContrastRun {
            text: "Borderline".into(),
            selector: "p".into(),
            fg_color: "rgb(118, 119, 118)".into(),
            layers: vec![AncestorLayer {
                background_color: Some("rgb(255, 255, 255)".into()),
                opacity: 1.0,
            }],
            font_size_px: 14.0,
            font_weight: 400,
            has_background_image: false,
        })
        .expect("valid borderline");
        assert_eq!(borderline.ratio, Some(4.5));
        assert_eq!(borderline.passes_aa, Some(false));

        // 23.96px rounds to 24.0px for display but fails the raw 24px target-size threshold.
        assert!(!ElementBox::meets_px(23.96, 24.0, 24.0));
        assert!(ElementBox::meets_px(24.0, 24.0, 24.0));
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
        assert_eq!(run.passes_aa, Some(true));
    }

    #[test]
    fn focus_detects_visible_indicators_and_rejects_invisible_borders_and_shadows() {
        let rest = FocusStyleSnapshot {
            outline_style: "none".into(),
            outline_width: "0px".into(),
            outline_color: "rgb(0, 0, 0)".into(),
            outline_offset: "0px".into(),
            box_shadow: "rgba(0, 0, 0, 0.1) 0px 1px 2px 0px".into(),
            border_top: "0px solid rgba(0, 0, 0, 0)".into(),
            border_right: "0px solid rgba(0, 0, 0, 0)".into(),
            border_bottom: "1px solid rgb(200, 200, 200)".into(),
            border_left: "0px solid rgba(0, 0, 0, 0)".into(),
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

        // Case 4: invisible 0px border-color change + transparent/zero-size shadow must NOT pass!
        let mut flat_rest = rest.clone();
        flat_rest.box_shadow = "none".into();
        let mut invisible = flat_rest.clone();
        invisible.border_top = "0px solid rgb(11, 95, 255)".into();
        invisible.box_shadow = "rgba(11, 95, 255, 0) 0px 0px 0px 3px, rgb(11, 95, 255) 0px 0px 0px 0px".into();
        let e4 = diff_focus_styles("button.ghost".into(), "button".into(), None, None, &flat_rest, &invisible, &invisible);
        assert!(!e4.focus_visible_changed, "{:?}", e4.indicators);
        assert!(e4.outline_suppressed);
        assert_eq!(e4.indicators, vec!["none"]);

        // Case 5: removing a visible resting border on focus (e.g. border-color: transparent) IS visible!
        let mut border_removed = rest.clone();
        border_removed.border_bottom = "1px solid rgba(0, 0, 0, 0)".into();
        let e5 = diff_focus_styles("button.unborder".into(), "button".into(), None, None, &rest, &border_removed, &border_removed);
        assert!(e5.focus_visible_changed, "{:?}", e5.indicators);
        assert_eq!(e5.indicators, vec!["border-bottom: none"]);

        // Case 6: removing a visible resting box-shadow on focus IS visible!
        let mut shadow_removed = rest.clone();
        shadow_removed.box_shadow = "none".into();
        let e6 = diff_focus_styles("button.flatten".into(), "button".into(), None, None, &rest, &shadow_removed, &shadow_removed);
        assert!(e6.focus_visible_changed, "{:?}", e6.indicators);
        assert_eq!(e6.indicators, vec!["box-shadow: none"]);
    }

    #[test]
    fn text_output_warns_when_sections_are_truncated_or_unmeasured() {
        let m = ElementMeasure {
            url: "http://localhost:5173".into(),
            selector: ".card".into(),
            matched_count: 1,
            viewport: ViewportSize { width: 1280, height: 800 },
            element: ElementIdentity {
                tag: "section".into(),
                role: None,
                label: None,
                selector: "section.card".into(),
                rect: ElementBox { x: 0.0, y: 0.0, width: 400.0, height: 200.0 },
            },
            target_size: TargetSizeReport {
                rect: ElementBox { x: 0.0, y: 0.0, width: 400.0, height: 200.0 },
                interactive: false,
                meets_24px: true,
                meets_44px: true,
                interactive_children: Vec::new(),
                truncated: true,
            },
            contrast: ContrastReport {
                run_count: 1,
                failing_count: 0,
                unmeasured_count: 1,
                min_ratio: None,
                runs: vec![ContrastRun {
                    text: "Hero".into(),
                    selector: "h1".into(),
                    ratio: None,
                    fg: "#000000".into(),
                    bg: None,
                    font_size_px: 32.0,
                    font_weight: 700,
                    large_text: true,
                    aa_threshold: 3.0,
                    passes_aa: None,
                    has_background_image: true,
                    unmeasured: true,
                    unmeasured_reason: Some("over background-image or gradient".into()),
                }],
                truncated: true,
            },
            focus: FocusReport {
                focusable_count: 0,
                missing_visible_focus_count: 0,
                entries: Vec::new(),
                truncated: true,
                note: None,
            },
            notes: Vec::new(),
        };
        let text = format_element_measure_text(&m);
        assert!(text.contains("interactive children cap reached"), "{text}");
        assert!(text.contains("text run cap reached"), "{text}");
        assert!(text.contains("focus target cap reached"), "{text}");
        assert!(text.contains("unmeasured (over background-image or gradient)"), "{text}");
    }
}
