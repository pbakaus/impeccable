//! Spanned CSS rewriter shared by standalone `.css` files and `<style>` blocks
//! inside HTML, Vue, and Svelte files.
//!
//! Operates strictly on tokenized `CssRuleSpan` / `CssDeclSpan` ASTs produced
//! by `css_spans` (backed by `csstree::tokenizer`) and cross-checks matched
//! `StaticDocument` elements when a DOM is available.

use crate::css_spans::{parse_css_rules_spanned, CssDeclSpan, CssRuleSpan};
use crate::edit::{expand_whole_line_deletion, line_of_offset, SkipRecord, SpanEdit};
use crate::guards;
use impeccable_core::checks::css_scan::{
    css_length_to_px, grid_background_hits, scan_css_text_for_glow_with,
    scan_css_text_for_pseudo_stripe, scan_css_text_for_pulsing_dot,
    scan_css_text_for_radial_halo_with,
};
use impeccable_core::checks::measures::{radial_spotlight_stops, resolve_length_px};
use impeccable_core::checks::rules::{check_glow, gradient_stops_are_one_colour, GlowOpts};
use impeccable_core::checks::side_bar::{
    corners_round, is_bar_beside, scan_css_text_for_side_bars_with, without_state_pseudos,
};
use impeccable_core::checks::text_rules::{is_cjk_text, tracking_is_crushed, DISPLAY_FONT_SIZE_PX};
use impeccable_core::color::{
    parse_any_color, relative_luminance, split_top_level_commas, Rgba,
};
use impeccable_html::adapters::{
    check_element_borders, check_element_glow, check_element_radial_spotlight, scoped_ignore_active,
};
use impeccable_html::background::{
    resolve_background, resolve_border_radius_scalar_px, resolve_side_accent_corners, sv,
};
use impeccable_html::dom::{StaticDocument, StaticElement};
use impeccable_html::quality::pf0;
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::HashSet;

static BEZIER_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"cubic-bezier\(\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*\)",
    )
    .expect("BEZIER_RE")
});

static PSEUDO_EL_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"::?[a-zA-Z-]+(\([^)]*\))?").expect("PSEUDO_EL_RE"));

static REPEATING_GRADIENT_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)repeating-(?:linear|radial|conic)-gradient\s*\(")
        .expect("REPEATING_GRADIENT_RE")
});

/// Configuration passed into the CSS rewriter.
pub struct CssRewriteCtx<'a> {
    pub file_source: &'a str,
    pub rules_filter: Option<&'a HashSet<String>>,
    pub doc: Option<&'a StaticDocument>,
    pub dark_page: bool,
    /// Full CSS text (for `@keyframes` inspection on pulse/bounce animations).
    pub full_css: &'a str,
}

impl<'a> CssRewriteCtx<'a> {
    pub fn allows(&self, rule_id: &str) -> bool {
        self.rules_filter
            .map_or(true, |set| set.contains(rule_id))
    }
}

/// Detect whether a standalone stylesheet defines a dark page background on
/// `body`, `html`, or `:root`.
pub fn infer_dark_page_from_css(rules: &[CssRuleSpan]) -> bool {
    for rule in rules {
        let sel = rule.selector.trim().to_ascii_lowercase();
        let is_page = sel
            .split(',')
            .map(str::trim)
            .any(|s| matches!(s, "body" | "html" | ":root" | "html, body"));
        if !is_page {
            continue;
        }
        for d in &rule.decls {
            if matches!(d.prop_lower.as_str(), "background" | "background-color") {
                for tok in d.value_raw.split_whitespace() {
                    if let Some(c) = parse_any_color(Some(tok)) {
                        if c.alpha_or_one() > 0.5 && relative_luminance(&c) < 0.1 {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

/// Rewrite a standalone `.css` file.
pub fn rewrite_css_file(
    source: &str,
    rules_filter: Option<&HashSet<String>>,
) -> (Vec<SpanEdit>, Vec<SkipRecord>) {
    let parsed = parse_css_rules_spanned(source, 0);
    let dark_page = infer_dark_page_from_css(&parsed);
    let ctx = CssRewriteCtx {
        file_source: source,
        rules_filter,
        doc: None,
        dark_page,
        full_css: source,
    };
    let mut edits = Vec::new();
    let mut skipped = Vec::new();
    rewrite_css_rules(&parsed, &ctx, &mut edits, &mut skipped);
    (edits, skipped)
}

/// Rewrite parsed CSS rules (used for both standalone `.css` and `<style>` blocks).
pub fn rewrite_css_rules(
    rules: &[CssRuleSpan],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    // Track effective rounded hosts across the stylesheet (later `border-radius: 0` resets it).
    let mut rounded_hosts: HashSet<String> = HashSet::new();
    let mut reset_square_hosts: HashSet<String> = HashSet::new();
    for rule in rules {
        if let Some(rd) = rule.decls.iter().rev().find(|d| d.prop_lower == "border-radius") {
            let first = rd.value_raw.split_whitespace().next().unwrap_or("");
            let is_rounded = !guards::is_circular_radius_value(&rd.value_raw)
                && css_length_to_px(first).is_some_and(|px| px > 0.0);
            let is_zero = first == "0"
                || first.eq_ignore_ascii_case("none")
                || css_length_to_px(first).is_some_and(|px| px == 0.0);
            for part in rule.selector.split(',') {
                let key = part.trim().to_string();
                if is_rounded {
                    rounded_hosts.insert(key.clone());
                    reset_square_hosts.remove(&key);
                } else if is_zero {
                    rounded_hosts.remove(&key);
                    reset_square_hosts.insert(key);
                }
            }
        }
    }

    for rule in rules {
        let matched_els = match_rule_elements(ctx.doc, &rule.selector);

        if ctx.allows("gradient-text") {
            check_rule_gradient_text(rule, &matched_els, ctx, edits, skipped);
        }
        if ctx.allows("side-tab") || ctx.allows("border-accent-on-rounded") {
            check_rule_side_tab(
                rule,
                &matched_els,
                &rounded_hosts,
                &reset_square_hosts,
                ctx,
                edits,
                skipped,
            );
        }
        if ctx.allows("dark-glow") {
            check_rule_dark_glow(rule, &matched_els, ctx, edits, skipped);
        }
        if ctx.allows("radial-halo") || ctx.allows("radial-spotlight-glow") {
            check_rule_radial_glow(rule, &matched_els, ctx, edits, skipped);
        }
        if ctx.allows("bounce-easing") {
            check_rule_bounce_easing(rule, &matched_els, ctx, edits, skipped);
        }
        if ctx.allows("pulsing-dot") {
            check_rule_pulsing_dot(rule, &matched_els, ctx, edits, skipped);
        }
        if ctx.allows("repeating-stripes-gradient") {
            check_rule_repeating_stripes(rule, &matched_els, ctx, edits, skipped);
        }
        if ctx.allows("codex-grid-background") {
            check_rule_grid_background(rule, &matched_els, ctx, edits, skipped);
        }
        if ctx.allows("extreme-negative-tracking") {
            check_rule_extreme_negative_tracking(rule, &matched_els, ctx, edits, skipped);
        }
    }
}

fn match_rule_elements<'a>(
    doc: Option<&'a StaticDocument>,
    selector: &str,
) -> Vec<StaticElement<'a>> {
    let Some(doc) = doc else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for part in split_top_level_commas(selector) {
        let base = without_state_pseudos(part.trim());
        let base = PSEUDO_EL_RE.replace_all(&base, "");
        let base = base.trim();
        if base.is_empty() {
            continue;
        }
        for el in doc.query_selector_all(base) {
            if seen.insert(el.id()) {
                out.push(el);
            }
        }
    }
    out
}

fn any_waived(els: &[StaticElement<'_>], rule_id: &str) -> bool {
    els.iter().any(|el| scoped_ignore_active(el, rule_id))
}

fn push_decl_delete(
    source: &str,
    decl: &CssDeclSpan,
    rule_id: &str,
    action: &str,
    detail: String,
    edits: &mut Vec<SpanEdit>,
) {
    let (start, end) = expand_whole_line_deletion(source, decl.full_start, decl.full_end);
    edits.push(SpanEdit {
        start,
        end,
        replacement: String::new(),
        rule: rule_id.to_string(),
        line: line_of_offset(source, decl.full_start),
        action: action.to_string(),
        detail,
    });
}

fn push_value_replace(
    source: &str,
    decl: &CssDeclSpan,
    new_val: String,
    rule_id: &str,
    action: &str,
    detail: String,
    edits: &mut Vec<SpanEdit>,
) {
    edits.push(SpanEdit {
        start: decl.value_start,
        end: decl.value_end,
        replacement: new_val,
        rule: rule_id.to_string(),
        line: line_of_offset(source, decl.full_start),
        action: action.to_string(),
        detail,
    });
}

// ─── 1. gradient-text ─────────────────────────────────────────────────────────

fn check_rule_gradient_text(
    rule: &CssRuleSpan,
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    let has_clip_text = rule.decls.iter().any(|d| {
        matches!(d.prop_lower.as_str(), "background-clip" | "-webkit-background-clip")
            && d.value_raw.eq_ignore_ascii_case("text")
    });
    if !has_clip_text {
        return;
    }
    let has_grad = rule.decls.iter().any(|d| {
        matches!(d.prop_lower.as_str(), "background" | "background-image")
            && d.value_raw.to_ascii_lowercase().contains("gradient(")
            && !gradient_stops_are_one_colour(&d.value_raw)
    });
    if !has_grad {
        return;
    }

    let line = line_of_offset(ctx.file_source, rule.rule_start);
    if any_waived(matched_els, "gradient-text") {
        skipped.push(SkipRecord {
            rule: "gradient-text".to_string(),
            line,
            snippet: rule.selector.clone(),
            reason: "waived via data-impeccable-ignore".to_string(),
        });
        return;
    }
    if guards::selector_is_brand_mark(&rule.selector)
        || matched_els.iter().any(guards::element_is_brand_mark)
    {
        skipped.push(SkipRecord {
            rule: "gradient-text".to_string(),
            line,
            snippet: rule.selector.clone(),
            reason: "gradient brand mark or logo".to_string(),
        });
        return;
    }

    for d in &rule.decls {
        match d.prop_lower.as_str() {
            "background-clip" | "-webkit-background-clip"
                if d.value_raw.eq_ignore_ascii_case("text") =>
            {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "gradient-text",
                    "remove-css-decl",
                    format!("remove `{}: text` on {}", d.prop_lower, rule.selector),
                    edits,
                );
            }
            "-webkit-text-fill-color"
                if d.value_raw.eq_ignore_ascii_case("transparent") =>
            {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "gradient-text",
                    "remove-css-decl",
                    format!("remove `-webkit-text-fill-color: transparent` on {}", rule.selector),
                    edits,
                );
            }
            "color" if d.value_raw.eq_ignore_ascii_case("transparent") => {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "gradient-text",
                    "remove-css-decl",
                    format!("remove `color: transparent` on {} to inherit solid ink", rule.selector),
                    edits,
                );
            }
            "background" | "background-image"
                if d.value_raw.to_ascii_lowercase().contains("gradient(") =>
            {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "gradient-text",
                    "remove-css-decl",
                    format!("remove text gradient `{}` on {}", d.prop_lower, rule.selector),
                    edits,
                );
            }
            _ => {}
        }
    }
}

// ─── 2. side-tab & border-accent-on-rounded ───────────────────────────────────

fn check_rule_side_tab(
    rule: &CssRuleSpan,
    matched_els: &[StaticElement<'_>],
    rounded_hosts: &HashSet<String>,
    reset_square_hosts: &HashSet<String>,
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    let line = line_of_offset(ctx.file_source, rule.rule_start);
    let rule_text = &ctx.file_source[rule.rule_start..rule.rule_end];

    // If a standalone stylesheet later resets `border-radius: 0` on this selector, it's square.
    if ctx.doc.is_none() && reset_square_hosts.contains(rule.selector.trim()) {
        return;
    }

    // (a) Decorative `::before` / `::after` side-bar rule.
    if ctx.allows("side-tab")
        && (rule.selector.contains("::before")
            || rule.selector.contains("::after")
            || rule.selector.contains(":before")
            || rule.selector.contains(":after"))
    {
        let pseudo_hits = scan_css_text_for_pseudo_stripe(rule_text);
        let side_bar_hits = scan_css_text_for_side_bars_with(rule_text, false);
        if !pseudo_hits.is_empty() || !side_bar_hits.is_empty() {
            // Cascade-truth gate: a side bar only flags on a ROUNDED host box.
            if ctx.doc.is_some() {
                let any_rounded_host = matched_els.iter().any(element_is_rounded);
                if !any_rounded_host {
                    return;
                }
            } else {
                // Standalone CSS: only remove a pseudo-stripe if the host selector has `border-radius > 0`
                // in this stylesheet (square-box pseudo-bars are legal).
                let host_rounded = rule.selector.split(',').any(|part| {
                    let host = PSEUDO_EL_RE.replace_all(part.trim(), "").trim().to_string();
                    rounded_hosts.contains(&host)
                });
                if !host_rounded {
                    return;
                }
            }
            if any_waived(matched_els, "side-tab") {
                skipped.push(SkipRecord {
                    rule: "side-tab".to_string(),
                    line,
                    snippet: rule.selector.clone(),
                    reason: "waived via data-impeccable-ignore".to_string(),
                });
                return;
            }
            if let Some(reason) = guards::selector_is_meaningful_border(&rule.selector)
                .or_else(|| matched_els.iter().find_map(guards::element_is_meaningful_border))
            {
                skipped.push(SkipRecord {
                    rule: "side-tab".to_string(),
                    line,
                    snippet: rule.selector.clone(),
                    reason: reason.to_string(),
                });
                return;
            }
            let (start, end) =
                expand_whole_line_deletion(ctx.file_source, rule.rule_start, rule.rule_end);
            edits.push(SpanEdit {
                start,
                end,
                replacement: String::new(),
                rule: "side-tab".to_string(),
                line,
                action: "remove-pseudo-stripe-rule".to_string(),
                detail: format!("remove decorative pseudo-element stripe `{}`", rule.selector),
            });
            return;
        }
    }

    // (b) Inset `box-shadow` side stripe (e.g. `inset 4px 0 0 #4f46e5`).
    if ctx.allows("side-tab") {
        let rule_has_radius = rule_declares_rounded(rule);
        for d in &rule.decls {
            if d.prop_lower != "box-shadow" {
                continue;
            }
            if !d.value_raw.to_ascii_lowercase().contains("inset") {
                continue;
            }
            // Cascade-truth gate: inset side bar only flags on a rounded box.
            let is_rounded_box = if ctx.doc.is_some() {
                matched_els.iter().any(element_is_rounded) || rule_has_radius
            } else {
                rule_has_radius
            };
            if !is_rounded_box {
                continue;
            }
            let layers = split_top_level_commas(&d.value_raw);
            let mut kept = Vec::new();
            let mut removed = false;
            for layer in &layers {
                if is_inset_side_stripe_layer(layer) {
                    removed = true;
                } else {
                    kept.push(layer.trim().to_string());
                }
            }
            if !removed {
                continue;
            }
            if any_waived(matched_els, "side-tab") {
                skipped.push(SkipRecord {
                    rule: "side-tab".to_string(),
                    line: line_of_offset(ctx.file_source, d.full_start),
                    snippet: rule.selector.clone(),
                    reason: "waived via data-impeccable-ignore".to_string(),
                });
                continue;
            }
            if let Some(reason) = guards::selector_is_meaningful_border(&rule.selector)
                .or_else(|| matched_els.iter().find_map(guards::element_is_meaningful_border))
            {
                skipped.push(SkipRecord {
                    rule: "side-tab".to_string(),
                    line: line_of_offset(ctx.file_source, d.full_start),
                    snippet: rule.selector.clone(),
                    reason: reason.to_string(),
                });
                continue;
            }
            if kept.is_empty() {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "side-tab",
                    "remove-inset-stripe",
                    format!("remove inset side-tab box-shadow on {}", rule.selector),
                    edits,
                );
            } else {
                push_value_replace(
                    ctx.file_source,
                    d,
                    kept.join(", "),
                    "side-tab",
                    "strip-inset-stripe-layer",
                    format!("strip inset side-tab layer from box-shadow on {}", rule.selector),
                    edits,
                );
            }
        }
    }

    // (c) Thick single-side `border-left` / `border-right` / `border-top` / `border-bottom` on rounded box.
    let radius_decl = rule
        .decls
        .iter()
        .rev()
        .find(|d| d.prop_lower == "border-radius" || d.prop_lower.starts_with("border-") && d.prop_lower.ends_with("-radius"));

    let mut has_radius = false;
    let mut is_circle = false;
    if let Some(rd) = radius_decl {
        if guards::is_circular_radius_value(&rd.value_raw) {
            is_circle = true;
        } else if css_length_to_px(rd.value_raw.split_whitespace().next().unwrap_or(""))
            .is_some_and(|px| px > 0.0)
        {
            has_radius = true;
        }
    }
    // Also check cascaded radius from matched DOM elements.
    if !has_radius && !is_circle && !matched_els.is_empty() {
        for el in matched_els {
            let r = el.style().get("borderRadius").map(String::as_str).unwrap_or("");
            if guards::is_circular_radius_value(r) {
                is_circle = true;
                break;
            }
            if css_length_to_px(r.split_whitespace().next().unwrap_or(""))
                .is_some_and(|px| px > 0.0)
            {
                has_radius = true;
            }
        }
    }
    if !has_radius {
        return;
    }

    let has_full_border = rule.decls.iter().any(|d| d.prop_lower == "border");
    let has_other_boundary = has_full_border
        || rule.decls.iter().any(|d| {
            matches!(
                d.prop_lower.as_str(),
                "background" | "background-color" | "box-shadow"
            )
        })
        || matched_els.iter().any(|el| {
            let s = el.style();
            s.get("boxShadow").is_some_and(|v| !v.is_empty() && v != "none")
                || s.get("backgroundColor")
                    .and_then(|v| parse_any_color(Some(v)))
                    .is_some_and(|c| c.alpha_or_one() > 0.1)
        });

    let full_border_px = rule
        .decls
        .iter()
        .find(|d| d.prop_lower == "border")
        .and_then(|d| extract_border_width_px(&d.value_raw))
        .unwrap_or(0.0);

    for d in &rule.decls {
        let side = match d.prop_lower.as_str() {
            "border-left" | "border-left-width" | "border-inline-start" => Some(("left", "side-tab")),
            "border-right" | "border-right-width" | "border-inline-end" => Some(("right", "side-tab")),
            "border-top" | "border-top-width" => Some(("top", "border-accent-on-rounded")),
            "border-bottom" | "border-bottom-width" => Some(("bottom", "border-accent-on-rounded")),
            _ => None,
        };
        let Some((side_name, rule_id)) = side else {
            continue;
        };
        if !ctx.allows(rule_id) {
            continue;
        }
        let Some(w) = extract_border_width_px(&d.value_raw) else {
            continue;
        };
        let val_lower = d.value_raw.to_ascii_lowercase();
        if val_lower.contains("transparent") || val_lower.contains("none") {
            continue;
        }
        // For top/bottom accent borders (`border-accent-on-rounded`), require a non-neutral color
        // (matching `check_borders`: neutral borders are normal structural dividers or keycaps).
        if rule_id == "border-accent-on-rounded" {
            let border_color = extract_border_color(&d.value_raw);
            if border_color
                .as_ref()
                .is_some_and(|c| {
                    let spread = c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b);
                    spread < 24.0 || c.alpha_or_one() < 0.1
                })
            {
                continue;
            }
        }
        if !is_bar_beside(w, full_border_px) {
            continue;
        }

        // Cascade-truth gate: when a DOM is available and this is not a state-only rule
        // (like `:hover`), verify at least one matched element actually fires this border rule.
        let is_state_rule = without_state_pseudos(&rule.selector) != rule.selector;
        if ctx.doc.is_some() && !is_state_rule && !matched_els.is_empty() {
            let any_fires = matched_els.iter().any(|el| {
                let s = el.style();
                let rad = resolve_border_radius_scalar_px(s, pf0(sv(s, "width")));
                check_element_borders(&el.tag_lower(), s, rad, el)
                    .iter()
                    .any(|h| h.id == rule_id)
            });
            if !any_fires {
                continue;
            }
        }

        let d_line = line_of_offset(ctx.file_source, d.full_start);
        if is_circle {
            skipped.push(SkipRecord {
                rule: rule_id.to_string(),
                line: d_line,
                snippet: format!("{} ({}: {})", rule.selector, d.prop_lower, d.value_raw),
                reason: "circular/pill border-radius".to_string(),
            });
            continue;
        }
        if any_waived(matched_els, rule_id) {
            skipped.push(SkipRecord {
                rule: rule_id.to_string(),
                line: d_line,
                snippet: format!("{} ({}: {})", rule.selector, d.prop_lower, d.value_raw),
                reason: "waived via data-impeccable-ignore".to_string(),
            });
            continue;
        }
        if let Some(reason) = guards::selector_is_meaningful_border(&rule.selector)
            .or_else(|| matched_els.iter().find_map(guards::element_is_meaningful_border))
        {
            skipped.push(SkipRecord {
                rule: rule_id.to_string(),
                line: d_line,
                snippet: format!("{} ({}: {})", rule.selector, d.prop_lower, d.value_raw),
                reason: reason.to_string(),
            });
            continue;
        }
        if !has_other_boundary {
            skipped.push(SkipRecord {
                rule: rule_id.to_string(),
                line: d_line,
                snippet: format!("{} ({}: {})", rule.selector, d.prop_lower, d.value_raw),
                reason: "sole visual boundary of container".to_string(),
            });
            continue;
        }

        push_decl_delete(
            ctx.file_source,
            d,
            rule_id,
            "remove-side-accent-border",
            format!("remove decorative border-{side_name} accent on rounded {}", rule.selector),
            edits,
        );
    }
}

fn element_is_rounded(el: &StaticElement<'_>) -> bool {
    let style = el.style();
    let corners = resolve_side_accent_corners(el, style, pf0(sv(style, "width")));
    corners_round(corners.as_ref())
}

fn rule_declares_rounded(rule: &CssRuleSpan) -> bool {
    rule.decls.iter().rev().any(|d| {
        (d.prop_lower == "border-radius"
            || (d.prop_lower.starts_with("border-") && d.prop_lower.ends_with("-radius")))
            && !guards::is_circular_radius_value(&d.value_raw)
            && css_length_to_px(d.value_raw.split_whitespace().next().unwrap_or(""))
                .is_some_and(|px| px > 0.0)
    })
}

fn is_inset_side_stripe_layer(layer: &str) -> bool {
    let lower = layer.to_ascii_lowercase();
    if !lower.contains("inset") {
        return false;
    }
    let lengths: Vec<f64> = layer
        .split_whitespace()
        .filter_map(|tok| {
            if tok == "0" {
                Some(0.0)
            } else {
                css_length_to_px(tok)
            }
        })
        .collect();
    if lengths.len() < 2 {
        return false;
    }
    let x = lengths[0].abs();
    let y = lengths[1].abs();
    let blur = lengths.get(2).copied().unwrap_or(0.0).abs();
    let spread = lengths.get(3).copied().unwrap_or(0.0).abs();
    x >= 1.0 && x <= 12.0 && y <= 0.5 && blur <= 0.5 && spread <= 0.5
}

fn extract_border_width_px(val: &str) -> Option<f64> {
    for tok in val.split_whitespace() {
        if let Some(px) = css_length_to_px(tok) {
            return Some(px);
        }
    }
    None
}

fn extract_border_color(val: &str) -> Option<Rgba> {
    for tok in val.split_whitespace() {
        if let Some(c) = parse_any_color(Some(tok)) {
            return Some(c);
        }
    }
    None
}

// ─── 3. dark-glow ─────────────────────────────────────────────────────────────

fn check_rule_dark_glow(
    rule: &CssRuleSpan,
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    for d in &rule.decls {
        if !matches!(d.prop_lower.as_str(), "box-shadow" | "text-shadow") {
            continue;
        }
        if d.value_raw.eq_ignore_ascii_case("none") {
            continue;
        }
        let is_box = d.prop_lower == "box-shadow";
        let effective_bg = resolve_rule_bg_for_glow(matched_els, ctx.dark_page);
        let layers = split_top_level_commas(&d.value_raw);
        let mut kept = Vec::new();
        let mut removed_any = false;

        for layer in &layers {
            let trimmed = layer.trim();
            if trimmed.is_empty() {
                continue;
            }
            let opts = GlowOpts {
                box_shadow: is_box.then(|| trimmed.to_string()),
                text_shadow: (!is_box).then(|| trimmed.to_string()),
                effective_bg,
                element_opacity: None,
                element_size: None,
                surface: None,
            };
            let is_glow = !check_glow(&opts).is_empty()
                || !scan_css_text_for_glow_with(
                    &format!("{}: {};", d.prop_lower, trimmed),
                    Some(ctx.dark_page || effective_bg.is_some_and(|bg| relative_luminance(&bg) < 0.1)),
                )
                .is_empty();
            if is_glow {
                removed_any = true;
            } else {
                kept.push(trimmed.to_string());
            }
        }

        if !removed_any {
            continue;
        }

        // Cascade-truth gate: when a DOM is available and this is not a state-only selector,
        // verify at least one matched element actually fires `check_element_glow` (respects
        // opacity: 0, perceptibility floor, negative spread, and resolved backdrop).
        let is_state_rule = without_state_pseudos(&rule.selector) != rule.selector;
        if ctx.doc.is_some() && !is_state_rule && !matched_els.is_empty() {
            let any_fires = matched_els.iter().any(|el| {
                let s = el.style();
                let op = s
                    .get("opacity")
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .unwrap_or(1.0);
                if op <= 0.02 {
                    return false;
                }
                let base = el.parent_element().unwrap_or(*el);
                !check_element_glow(s, resolve_background(&base, None)).is_empty()
            });
            if !any_fires {
                continue;
            }
        }

        let d_line = line_of_offset(ctx.file_source, d.full_start);
        if guards::selector_is_focus_state(&rule.selector) {
            skipped.push(SkipRecord {
                rule: "dark-glow".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "focus indicator shadow".to_string(),
            });
            continue;
        }
        if any_waived(matched_els, "dark-glow") {
            skipped.push(SkipRecord {
                rule: "dark-glow".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "waived via data-impeccable-ignore".to_string(),
            });
            continue;
        }
        if guards::selector_is_brand_mark(&rule.selector) {
            skipped.push(SkipRecord {
                rule: "dark-glow".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "brand or logo mark treatment".to_string(),
            });
            continue;
        }
        if guards::selector_is_status_indicator(&rule.selector) {
            skipped.push(SkipRecord {
                rule: "dark-glow".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "status or indicator element".to_string(),
            });
            continue;
        }
        if let Some(reason) = matched_els.iter().find_map(guards::element_is_protected_glow) {
            skipped.push(SkipRecord {
                rule: "dark-glow".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: reason.to_string(),
            });
            continue;
        }

        if kept.is_empty() {
            push_decl_delete(
                ctx.file_source,
                d,
                "dark-glow",
                "remove-glow-shadow",
                format!("remove chromatic glow `{}` on {}", d.prop_lower, rule.selector),
                edits,
            );
        } else {
            push_value_replace(
                ctx.file_source,
                d,
                kept.join(", "),
                "dark-glow",
                "strip-glow-layer",
                format!("strip chromatic glow layer from `{}` on {} (preserving neutral elevation)", d.prop_lower, rule.selector),
                edits,
            );
        }
    }
}

fn resolve_rule_bg_for_glow(matched_els: &[StaticElement<'_>], dark_page: bool) -> Option<Rgba> {
    for el in matched_els {
        let base = el.parent_element().unwrap_or(*el);
        if let Some(bg) = impeccable_html::background::resolve_background(&base, None) {
            return Some(bg);
        }
    }
    if dark_page {
        Some(Rgba {
            r: 15.0,
            g: 23.0,
            b: 42.0,
            a: Some(1.0),
        })
    } else {
        None
    }
}

// ─── 4. radial-halo & radial-spotlight-glow ───────────────────────────────────

fn check_rule_radial_glow(
    rule: &CssRuleSpan,
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    let has_mask = rule.decls.iter().any(|d| {
        matches!(
            d.prop_lower.as_str(),
            "mask" | "mask-image" | "-webkit-mask" | "-webkit-mask-image"
        )
    });
    // Small tiled `background-size` (<= 40px) with a radial-gradient is a dot-grid pattern, not a spotlight/halo glow.
    let has_small_tile_size = rule.decls.iter().any(|d| {
        d.prop_lower == "background-size"
            && d.value_raw
                .split_whitespace()
                .filter_map(css_length_to_px)
                .any(|px| px > 0.0 && px <= 40.0)
    });

    for d in &rule.decls {
        if !matches!(d.prop_lower.as_str(), "background" | "background-image") {
            continue;
        }
        if !d.value_raw.to_ascii_lowercase().contains("radial-gradient(") {
            continue;
        }
        if has_small_tile_size {
            continue;
        }

        let layers = split_top_level_commas(&d.value_raw);
        let mut kept = Vec::new();
        let mut matched_rule: Option<&'static str> = None;

        for layer in &layers {
            let trimmed = layer.trim();
            if trimmed.is_empty() {
                continue;
            }
            let lower = trimmed.to_ascii_lowercase();
            if lower.contains("radial-gradient(") && !is_dot_pattern_radial(trimmed) {
                let is_rich_art = is_rich_opaque_radial_composition(trimmed);
                let is_halo = !is_rich_art
                    && !scan_css_text_for_radial_halo_with(
                        &format!("background-image: {trimmed};"),
                        Some(true),
                    )
                    .is_empty();
                let spotlight_stops = radial_spotlight_stops(Some(trimmed));
                let is_spotlight = !is_rich_art
                    && !spotlight_stops.is_empty()
                    && spotlight_stops.iter().any(|s| {
                        let spread = s.r.max(s.g).max(s.b) - s.r.min(s.g).min(s.b);
                        spread >= 24.0 && s.alpha_or_one() >= 0.15
                    });
                let is_dark_chromatic_radial = !is_rich_art
                    && ctx.dark_page
                    && lower.contains("transparent")
                    && has_chromatic_radial_stop(trimmed, 0.25);
                if (is_halo || is_dark_chromatic_radial) && ctx.allows("radial-halo") && !is_spotlight {
                    matched_rule = Some("radial-halo");
                    if d.prop_lower == "background" {
                        if let Some(solid) = extract_trailing_color_after_gradient(trimmed) {
                            kept.push(solid);
                        }
                    }
                    continue;
                }
                if is_spotlight && ctx.allows("radial-spotlight-glow") {
                    matched_rule = Some("radial-spotlight-glow");
                    if d.prop_lower == "background" {
                        if let Some(solid) = extract_trailing_color_after_gradient(trimmed) {
                            kept.push(solid);
                        }
                    }
                    continue;
                }
            }
            kept.push(trimmed.to_string());
        }

        let Some(rule_id) = matched_rule else {
            continue;
        };

        // Cascade-truth gate: when a DOM is available, verify at least one matched element
        // actually fires `radial-spotlight-glow` (or `radial-halo` on a dark page), so faint
        // washes, opacity-scaled layers, zero-opacity layers, and non-text art stay untouched.
        if ctx.doc.is_some() && !matched_els.is_empty() {
            let dom_fires_spotlight = matched_els
                .iter()
                .any(|el| !check_element_radial_spotlight(el, el.style()).is_empty());
            let dom_fires_halo = ctx.dark_page
                && !scan_css_text_for_radial_halo_with(
                    &format!("background-image: {};", d.value_raw),
                    Some(true),
                )
                .is_empty();
            if !dom_fires_spotlight && !dom_fires_halo {
                continue;
            }
        }

        let d_line = line_of_offset(ctx.file_source, d.full_start);
        if has_mask {
            skipped.push(SkipRecord {
                rule: rule_id.to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "masked texture or artwork".to_string(),
            });
            continue;
        }
        if any_waived(matched_els, rule_id)
            || any_waived(matched_els, "radial-halo")
            || any_waived(matched_els, "radial-spotlight-glow")
        {
            skipped.push(SkipRecord {
                rule: rule_id.to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "waived via data-impeccable-ignore".to_string(),
            });
            continue;
        }
        if guards::selector_is_illustrative_gradient(&rule.selector)
            || matched_els.iter().any(|el| {
                ["class", "id", "aria-label"]
                    .iter()
                    .filter_map(|a| el.get_attribute(a))
                    .any(guards::selector_is_illustrative_gradient)
            })
        {
            skipped.push(SkipRecord {
                rule: rule_id.to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "illustrative, swatch, or brand gradient".to_string(),
            });
            continue;
        }

        if kept.is_empty() {
            push_decl_delete(
                ctx.file_source,
                d,
                rule_id,
                "remove-radial-glow",
                format!("remove decorative radial-gradient glow on {}", rule.selector),
                edits,
            );
        } else {
            push_value_replace(
                ctx.file_source,
                d,
                kept.join(", "),
                rule_id,
                "strip-radial-glow-layer",
                format!("strip decorative radial-gradient layer on {} (preserving base surface)", rule.selector),
                edits,
            );
        }
    }
}

fn is_dot_pattern_radial(layer: &str) -> bool {
    let lower = layer.to_ascii_lowercase();
    let Some(open) = lower.find("radial-gradient(").map(|p| p + "radial-gradient(".len()) else {
        return false;
    };
    let inner = &layer[open..];
    for arg in split_top_level_commas(inner) {
        for tok in arg.split_whitespace() {
            let clean = tok.trim_end_matches(')');
            if let Some(px) = clean.strip_suffix("px").and_then(|n| n.parse::<f64>().ok()) {
                if px > 0.0 && px <= 24.0 {
                    return true;
                }
            }
        }
    }
    false
}

fn is_rich_opaque_radial_composition(layer: &str) -> bool {
    let lower = layer.to_ascii_lowercase();
    let Some(open) = lower.find("radial-gradient(").map(|p| p + "radial-gradient(".len()) else {
        return false;
    };
    let bytes = layer.as_bytes();
    let mut depth = 1usize;
    let mut close = layer.len();
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth -= 1;
            if depth == 0 {
                close = i;
                break;
            }
        }
    }
    let inner = &layer[open..close];
    let mut opaque_chromatic = 0usize;
    for arg in split_top_level_commas(inner) {
        let trimmed = arg.trim();
        let color_candidate = if let Some(p) = trimmed.find(')') {
            &trimmed[..=p]
        } else {
            trimmed.split_whitespace().next().unwrap_or("")
        };
        if let Some(c) = parse_any_color(Some(color_candidate)) {
            let spread = c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b);
            if spread >= 24.0 && c.alpha_or_one() >= 0.80 {
                opaque_chromatic += 1;
            }
        }
    }
    opaque_chromatic >= 2
}

fn has_chromatic_radial_stop(layer: &str, min_alpha: f64) -> bool {
    let lower = layer.to_ascii_lowercase();
    let Some(open) = lower.find("radial-gradient(").map(|p| p + "radial-gradient(".len()) else {
        return false;
    };
    // Find matching closing `)` of `radial-gradient(...)`.
    let bytes = layer.as_bytes();
    let mut depth = 1usize;
    let mut close = layer.len();
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth -= 1;
            if depth == 0 {
                close = i;
                break;
            }
        }
    }
    let inner = &layer[open..close];
    for arg in split_top_level_commas(inner) {
        let trimmed = arg.trim();
        // Extract leading color token (including functional colors like `rgba(...)`).
        let color_candidate = if let Some(p) = trimmed.find(')') {
            &trimmed[..=p]
        } else {
            trimmed.split_whitespace().next().unwrap_or("")
        };
        if let Some(c) = parse_any_color(Some(color_candidate)) {
            let spread = c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b);
            if spread >= 24.0 && c.alpha_or_one() >= min_alpha {
                return true;
            }
        }
    }
    false
}

fn extract_trailing_color_after_gradient(layer: &str) -> Option<String> {
    let lower = layer.to_ascii_lowercase();
    let start = lower.find("radial-gradient(")?;
    let bytes = layer.as_bytes();
    let mut depth = 0usize;
    let mut end = start;
    for (i, &b) in bytes.iter().enumerate().skip(start) {
        if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                end = i + 1;
                break;
            }
        }
    }
    let after = layer[end..].trim();
    if !after.is_empty() && parse_any_color(Some(after)).is_some() {
        Some(after.to_string())
    } else {
        None
    }
}

// ─── 5. bounce-easing ─────────────────────────────────────────────────────────

fn check_rule_bounce_easing(
    rule: &CssRuleSpan,
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    for d in &rule.decls {
        // Never touch custom properties (may be unused / token definitions).
        if d.prop_lower.starts_with("--") {
            continue;
        }
        if !matches!(
            d.prop_lower.as_str(),
            "transition"
                | "transition-timing-function"
                | "animation"
                | "animation-timing-function"
        ) {
            continue;
        }
        let mut new_val = d.value_raw.clone();
        let mut changed = false;
        let mut offset_shift: isize = 0;

        for m in BEZIER_RE.captures_iter(&d.value_raw) {
            let y1: f64 = m[2].parse().unwrap_or(0.0);
            let y2: f64 = m[4].parse().unwrap_or(0.0);
            if y1 < -0.1 || y1 > 1.1 || y2 < -0.1 || y2 > 1.1 {
                let full = m.get(0).unwrap();
                let s = (full.start() as isize + offset_shift) as usize;
                let e = (full.end() as isize + offset_shift) as usize;
                let replacement = "cubic-bezier(0.22, 1, 0.36, 1)";
                new_val.replace_range(s..e, replacement);
                offset_shift += replacement.len() as isize - (full.end() - full.start()) as isize;
                changed = true;
            }
        }

        if !changed {
            continue;
        }

        let d_line = line_of_offset(ctx.file_source, d.full_start);
        if any_waived(matched_els, "bounce-easing") {
            skipped.push(SkipRecord {
                rule: "bounce-easing".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "waived via data-impeccable-ignore".to_string(),
            });
            continue;
        }
        if guards::selector_is_loader(&rule.selector) {
            skipped.push(SkipRecord {
                rule: "bounce-easing".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "loader or spinner animation".to_string(),
            });
            continue;
        }

        push_value_replace(
            ctx.file_source,
            d,
            new_val,
            "bounce-easing",
            "replace-overshoot-bezier",
            format!("replace overshoot cubic-bezier with ease-out-quint on {}", rule.selector),
            edits,
        );
    }
}

// ─── 6. pulsing-dot ───────────────────────────────────────────────────────────

fn check_rule_pulsing_dot(
    rule: &CssRuleSpan,
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    let w = rule
        .decls
        .iter()
        .find(|d| d.prop_lower == "width")
        .and_then(|d| css_length_to_px(&d.value_raw));
    let h = rule
        .decls
        .iter()
        .find(|d| d.prop_lower == "height")
        .and_then(|d| css_length_to_px(&d.value_raw));
    let is_small_dot = matches!((w, h), (Some(w), Some(h)) if w > 0.0 && w <= 16.0 && h > 0.0 && h <= 16.0);
    let is_round = rule
        .decls
        .iter()
        .any(|d| d.prop_lower == "border-radius" && guards::is_circular_radius_value(&d.value_raw));
    if !is_small_dot || !is_round {
        return;
    }

    let has_infinite = rule.decls.iter().any(|d| {
        matches!(d.prop_lower.as_str(), "animation" | "animation-iteration-count")
            && d.value_raw.to_ascii_lowercase().contains("infinite")
    });
    if !has_infinite {
        return;
    }

    let keyframes_css = extract_keyframes_css(ctx.full_css);
    let rule_slice = &ctx.file_source[rule.rule_start..rule.rule_end];
    let detector_flags_pulse = !scan_css_text_for_pulsing_dot(
        &format!("{keyframes_css}\n{rule_slice}"),
        None,
    )
    .is_empty();
    if !detector_flags_pulse {
        return;
    }

    for d in &rule.decls {
        if !matches!(d.prop_lower.as_str(), "animation" | "animation-name") {
            continue;
        }
        let lower = d.value_raw.to_ascii_lowercase();
        // If animation name is purely `blink`/`caret`/`cursor`/`spin`/`rotate`, skip.
        if (lower.contains("blink")
            || lower.contains("caret")
            || lower.contains("cursor")
            || lower.contains("spin")
            || lower.contains("rotate"))
            && !(lower.contains("pulse") || lower.contains("ping"))
        {
            continue;
        }
        let d_line = line_of_offset(ctx.file_source, d.full_start);
        if any_waived(matched_els, "pulsing-dot") {
            skipped.push(SkipRecord {
                rule: "pulsing-dot".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "waived via data-impeccable-ignore".to_string(),
            });
            continue;
        }
        if guards::selector_is_loader(&rule.selector) {
            skipped.push(SkipRecord {
                rule: "pulsing-dot".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "loader or spinner animation".to_string(),
            });
            continue;
        }
        if guards::selector_is_live_status_dot(&rule.selector)
            || matched_els.iter().any(guards::element_is_live_status_dot)
        {
            skipped.push(SkipRecord {
                rule: "pulsing-dot".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "live status or presence indicator".to_string(),
            });
            continue;
        }

        push_decl_delete(
            ctx.file_source,
            d,
            "pulsing-dot",
            "remove-pulse-animation",
            format!("remove decorative pulse animation on static dot {}", rule.selector),
            edits,
        );
    }
}

fn extract_keyframes_css(css: &str) -> String {
    let lower = css.to_ascii_lowercase();
    let mut out = String::new();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("@keyframes") {
        let start = pos + rel;
        let Some(open_rel) = css[start..].find('{') else {
            break;
        };
        let bytes = css.as_bytes();
        let mut i = start + open_rel;
        let mut depth = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'{' {
                depth += 1;
            } else if bytes[i] == b'}' {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    out.push_str(&css[start..=i]);
                    out.push('\n');
                    i += 1;
                    break;
                }
            }
            i += 1;
        }
        pos = i;
    }
    out
}

// ─── 7. repeating-stripes-gradient ────────────────────────────────────────────

fn check_rule_repeating_stripes(
    rule: &CssRuleSpan,
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    let has_mask = rule.decls.iter().any(|d| {
        matches!(
            d.prop_lower.as_str(),
            "mask" | "mask-image" | "-webkit-mask" | "-webkit-mask-image"
        )
    });
    let is_inline_dashed_badge = rule.decls.iter().any(|d| {
        d.prop_lower == "display" && d.value_raw.eq_ignore_ascii_case("inline-block")
    }) && rule.decls.iter().any(|d| {
        matches!(d.prop_lower.as_str(), "border" | "border-style")
            && d.value_raw.to_ascii_lowercase().contains("dashed")
    });
    for d in &rule.decls {
        if !matches!(d.prop_lower.as_str(), "background" | "background-image") {
            continue;
        }
        if !REPEATING_GRADIENT_RE.is_match(&d.value_raw) {
            continue;
        }

        let d_line = line_of_offset(ctx.file_source, d.full_start);
        if has_mask || is_inline_dashed_badge || d.value_raw.to_ascii_lowercase().contains("--hatch") {
            skipped.push(SkipRecord {
                rule: "repeating-stripes-gradient".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "masked texture or hatched status badge".to_string(),
            });
            continue;
        }
        if any_waived(matched_els, "repeating-stripes-gradient") {
            skipped.push(SkipRecord {
                rule: "repeating-stripes-gradient".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "waived via data-impeccable-ignore".to_string(),
            });
            continue;
        }
        if guards::selector_is_functional_stripes(&rule.selector)
            || matched_els.iter().any(guards::element_is_functional_stripes)
        {
            skipped.push(SkipRecord {
                rule: "repeating-stripes-gradient".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "functional progress, warning, or chart stripes".to_string(),
            });
            continue;
        }

        let layers = split_top_level_commas(&d.value_raw);
        let kept: Vec<String> = layers
            .into_iter()
            .filter(|l| !REPEATING_GRADIENT_RE.is_match(l))
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();

        if kept.is_empty() {
            push_decl_delete(
                ctx.file_source,
                d,
                "repeating-stripes-gradient",
                "remove-repeating-stripes",
                format!("remove decorative repeating-gradient stripes on {}", rule.selector),
                edits,
            );
        } else {
            push_value_replace(
                ctx.file_source,
                d,
                kept.join(", "),
                "repeating-stripes-gradient",
                "strip-repeating-stripes-layer",
                format!("strip repeating-gradient stripe layer on {}", rule.selector),
                edits,
            );
        }
    }
}

// ─── 8. codex-grid-background ─────────────────────────────────────────────────

fn check_rule_grid_background(
    rule: &CssRuleSpan,
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    let rule_text = &ctx.file_source[rule.rule_start..rule.rule_end];
    if grid_background_hits(rule_text).next().is_none() {
        return;
    }

    let line = line_of_offset(ctx.file_source, rule.rule_start);
    if any_waived(matched_els, "codex-grid-background") {
        skipped.push(SkipRecord {
            rule: "codex-grid-background".to_string(),
            line,
            snippet: rule.selector.clone(),
            reason: "waived via data-impeccable-ignore".to_string(),
        });
        return;
    }
    if guards::selector_is_functional_grid(&rule.selector)
        || matched_els.iter().any(guards::element_is_functional_grid)
    {
        skipped.push(SkipRecord {
            rule: "codex-grid-background".to_string(),
            line,
            snippet: rule.selector.clone(),
            reason: "functional canvas, blueprint, map, or measurement grid".to_string(),
        });
        return;
    }

    let mut removed_bg_image = false;
    let mut keeps_url_image = false;
    for d in &rule.decls {
        if matches!(d.prop_lower.as_str(), "background" | "background-image")
            && d.value_raw.to_ascii_lowercase().contains("linear-gradient(")
        {
            let layers = split_top_level_commas(&d.value_raw);
            let kept: Vec<String> = layers
                .into_iter()
                .filter(|l| !l.to_ascii_lowercase().contains("linear-gradient("))
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            if kept.iter().any(|l| l.to_ascii_lowercase().contains("url(")) {
                keeps_url_image = true;
            }
            removed_bg_image = true;
            if kept.is_empty() {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "codex-grid-background",
                    "remove-grid-background",
                    format!("remove decorative grid-line background on {}", rule.selector),
                    edits,
                );
            } else {
                push_value_replace(
                    ctx.file_source,
                    d,
                    kept.join(", "),
                    "codex-grid-background",
                    "strip-grid-background-layers",
                    format!("strip decorative grid-line gradient layers on {}", rule.selector),
                    edits,
                );
            }
        }
    }
    if removed_bg_image && !keeps_url_image {
        for d in &rule.decls {
            if d.prop_lower == "background-size" {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "codex-grid-background",
                    "remove-grid-background-size",
                    format!("remove paired background-size on {}", rule.selector),
                    edits,
                );
            }
        }
    }
}

// ─── 9. extreme-negative-tracking ─────────────────────────────────────────────

fn check_rule_extreme_negative_tracking(
    rule: &CssRuleSpan,
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    let rule_font_size = rule
        .decls
        .iter()
        .find(|d| d.prop_lower == "font-size")
        .and_then(|d| css_length_to_px(&d.value_raw));

    for d in &rule.decls {
        if d.prop_lower != "letter-spacing" {
            continue;
        }
        let font_size = rule_font_size
            .or_else(|| {
                matched_els.first().and_then(|el| {
                    el.style()
                        .get("fontSize")
                        .and_then(|s| css_length_to_px(s))
                })
            })
            .unwrap_or(16.0);
        let Some(ls_px) = resolve_length_px(Some(&d.value_raw), font_size) else {
            continue;
        };
        if font_size <= 0.0 || ls_px >= 0.0 {
            continue;
        }
        let tracking_em = ls_px / font_size;
        if !tracking_is_crushed(tracking_em, font_size) {
            continue;
        }

        let d_line = line_of_offset(ctx.file_source, d.full_start);
        if any_waived(matched_els, "extreme-negative-tracking") {
            skipped.push(SkipRecord {
                rule: "extreme-negative-tracking".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "waived via data-impeccable-ignore".to_string(),
            });
            continue;
        }
        if guards::selector_is_brand_mark(&rule.selector)
            || matched_els.iter().any(guards::element_is_brand_mark)
        {
            skipped.push(SkipRecord {
                rule: "extreme-negative-tracking".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "brand wordmark or logo tracking".to_string(),
            });
            continue;
        }
        if matched_els.iter().any(|el| is_cjk_text(&el.text_content())) {
            skipped.push(SkipRecord {
                rule: "extreme-negative-tracking".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "CJK typesetting".to_string(),
            });
            continue;
        }

        let safe_val = if font_size >= DISPLAY_FONT_SIZE_PX {
            "-0.04em"
        } else {
            "-0.02em"
        };
        push_value_replace(
            ctx.file_source,
            d,
            safe_val.to_string(),
            "extreme-negative-tracking",
            "clamp-negative-tracking",
            format!(
                "clamp crushed letter-spacing `{}` to `{safe_val}` on {}",
                d.value_raw, rule.selector
            ),
            edits,
        );
    }
}
