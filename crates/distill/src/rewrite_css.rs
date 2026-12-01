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

#[allow(dead_code)]
static BEZIER_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"cubic-bezier\(\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*,\s*([0-9.-]+)\s*\)",
    )
    .expect("BEZIER_RE")
});

static PSEUDO_EL_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"::?[a-zA-Z-]+(\([^)]*\))?").expect("PSEUDO_EL_RE"));

#[allow(dead_code)]
static REPEATING_GRADIENT_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)repeating-(?:linear|radial|conic)-gradient\s*\(")
        .expect("REPEATING_GRADIENT_RE")
});

/// Configuration passed into the CSS rewriter.
pub struct CssRewriteCtx<'a> {
    pub file_source: &'a str,
    pub rules_filter: Option<&'a HashSet<String>>,
    /// One or more parsed page DOMs that actually load this CSS. When empty
    /// (standalone `.css` with no page behind it), rewrites are skipped rather
    /// than guessed.
    pub docs: &'a [&'a StaticDocument],
    pub dark_page: bool,
    /// Full CSS text (for `@keyframes` inspection on pulse/bounce animations).
    pub full_css: &'a str,
}

impl<'a> CssRewriteCtx<'a> {
    pub fn allows(&self, rule_id: &str) -> bool {
        self.rules_filter
            .map_or(true, |set| set.contains(rule_id))
    }

    pub fn has_dom(&self) -> bool {
        !self.docs.is_empty()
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

/// Rewrite a standalone `.css` file with no page DOM behind it.
/// Because there is no DOM to verify cascade truth or safety guards, candidate
/// rewrites are skipped rather than guessed.
pub fn rewrite_css_file(
    source: &str,
    rules_filter: Option<&HashSet<String>>,
) -> (Vec<SpanEdit>, Vec<SkipRecord>) {
    rewrite_css_file_with_docs(source, &[], rules_filter)
}

/// Rewrite a `.css` file verified against one or more parsed page DOMs that
/// link it. When `docs` is empty, candidate rewrites are skipped cleanly.
pub fn rewrite_css_file_with_docs(
    source: &str,
    docs: &[&StaticDocument],
    rules_filter: Option<&HashSet<String>>,
) -> (Vec<SpanEdit>, Vec<SkipRecord>) {
    let parsed = parse_css_rules_spanned(source, 0);
    let dark_page = if docs.is_empty() {
        infer_dark_page_from_css(&parsed)
    } else {
        docs.iter().any(|d| infer_dark_page_from_doc(d)) || infer_dark_page_from_css(&parsed)
    };
    let ctx = CssRewriteCtx {
        file_source: source,
        rules_filter,
        docs,
        dark_page,
        full_css: source,
    };
    let mut edits = Vec::new();
    let mut skipped = Vec::new();
    rewrite_css_rules(&parsed, &ctx, &mut edits, &mut skipped);
    cleanup_orphan_keyframes(source, &[(0, source.len())], &mut edits);
    (edits, skipped)
}

fn infer_dark_page_from_doc(doc: &StaticDocument) -> bool {
    for sel in ["body", "html"] {
        if let Some(el) = doc.query_selector(sel) {
            if let Some(bg) = resolve_background(&el, None) {
                if bg.alpha_or_one() > 0.5 && relative_luminance(&bg) < 0.1 {
                    return true;
                }
            }
        }
    }
    false
}

/// Rewrite a single inline `style="..."` rule verified directly against its
/// owning DOM element `el`.
pub fn rewrite_inline_css_rule(
    rule: &CssRuleSpan,
    el: &StaticElement<'_>,
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    let matched_els = [*el];
    let empty_set: HashSet<String> = HashSet::new();
    run_checks_for_rule(rule, &matched_els, &empty_set, &empty_set, ctx, edits, skipped);
}

/// Rewrite parsed CSS rules (used for both linked `.css` and `<style>` blocks).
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
        let matched_els = match_rule_elements(ctx.docs, &rule.selector);

        // Safety gate (c): never guess on CSS with no page DOM behind it, or on
        // CSS selectors that match zero elements in the page DOM. Record clean
        // skip entries for any candidate rewrite that would otherwise fire.
        if !ctx.has_dom() || matched_els.is_empty() {
            let reason = if !ctx.has_dom() {
                "no page DOM to verify CSS rewrite safely"
            } else {
                "selector matches no element in page DOM"
            };
            let mut probe_edits = Vec::new();
            let mut probe_skips = Vec::new();
            run_checks_for_rule(
                rule,
                &matched_els,
                &rounded_hosts,
                &reset_square_hosts,
                ctx,
                &mut probe_edits,
                &mut probe_skips,
            );
            let mut seen_rule_line: HashSet<(String, usize)> = HashSet::new();
            for pe in probe_edits {
                if seen_rule_line.insert((pe.rule.clone(), pe.line)) {
                    skipped.push(SkipRecord {
                        rule: pe.rule,
                        line: pe.line,
                        snippet: rule.selector.clone(),
                        reason: reason.to_string(),
                    });
                }
            }
            continue;
        }

        let mut rule_edits = Vec::new();
        run_checks_for_rule(
            rule,
            &matched_els,
            &rounded_hosts,
            &reset_square_hosts,
            ctx,
            &mut rule_edits,
            skipped,
        );
        collapse_dead_css_rule(rule, ctx.file_source, rule_edits, edits);
    }
}

/// Dead-code cleanup (Item 4): never leave behind an empty `{ }` CSS rule, an
/// orphan invisible `::before`/`::after` pseudo-element, or a paintless
/// `pointer-events: none` absolute/fixed decorative overlay rule.
fn collapse_dead_css_rule(
    rule: &CssRuleSpan,
    file_source: &str,
    rule_edits: Vec<SpanEdit>,
    out: &mut Vec<SpanEdit>,
) {
    if rule_edits.is_empty() {
        return;
    }
    // If a whole-rule deletion was already emitted (e.g. pseudo-stripe), pass through.
    if rule_edits
        .iter()
        .any(|e| e.start <= rule.rule_start && e.end >= rule.rule_end)
    {
        out.extend(rule_edits);
        return;
    }
    // Count how many declarations in `rule.decls` remain non-deleted after `rule_edits`.
    let remaining_decls: Vec<&crate::css_spans::CssDeclSpan> = rule
        .decls
        .iter()
        .filter(|d| {
            !rule_edits.iter().any(|e| {
                e.replacement.is_empty() && e.start <= d.full_start && e.end >= d.full_end
            })
        })
        .collect();

    let all_deleted = remaining_decls.is_empty();
    let is_pseudo = rule.selector.contains("::before")
        || rule.selector.contains("::after")
        || rule.selector.contains(":before")
        || rule.selector.contains(":after");
    let has_empty_content = remaining_decls.iter().any(|d| {
        d.prop_lower == "content"
            && matches!(d.value_raw.trim(), "\"\"" | "''" | "none" | "normal")
    });
    let has_remaining_paint = remaining_decls.iter().any(|d| {
        let p = d.prop_lower.as_str();
        matches!(
            p,
            "background"
                | "background-color"
                | "background-image"
                | "border"
                | "border-top"
                | "border-right"
                | "border-bottom"
                | "border-left"
                | "border-inline-start"
                | "border-inline-end"
                | "box-shadow"
                | "text-shadow"
                | "outline"
                | "color"
        ) && !d.value_raw.eq_ignore_ascii_case("none")
            && !d.value_raw.eq_ignore_ascii_case("transparent")
    });
    let is_decorative_overlay = remaining_decls.iter().any(|d| {
        d.prop_lower == "pointer-events" && d.value_raw.eq_ignore_ascii_case("none")
    }) && remaining_decls.iter().any(|d| {
        d.prop_lower == "position"
            && (d.value_raw.eq_ignore_ascii_case("absolute")
                || d.value_raw.eq_ignore_ascii_case("fixed"))
    });
    let removed_paint = rule_edits.iter().any(|e| {
        matches!(
            e.rule.as_str(),
            "radial-halo"
                | "radial-spotlight-glow"
                | "codex-grid-background"
                | "repeating-stripes-gradient"
                | "dark-glow"
                | "side-tab"
        )
    });

    let should_delete_whole_rule = all_deleted
        || (removed_paint && !has_remaining_paint && is_pseudo && has_empty_content)
        || (removed_paint && !has_remaining_paint && is_decorative_overlay);

    if should_delete_whole_rule {
        let primary = &rule_edits[0];
        let (start, end) = expand_whole_line_deletion(file_source, rule.rule_start, rule.rule_end);
        let action = if is_pseudo {
            "remove-orphan-pseudo-rule"
        } else {
            "remove-empty-rule"
        };
        out.push(SpanEdit {
            start,
            end,
            replacement: String::new(),
            rule: primary.rule.clone(),
            line: line_of_offset(file_source, rule.rule_start),
            action: action.to_string(),
            detail: format!(
                "{} (removed emptied rule {})",
                primary.detail, rule.selector
            ),
        });
    } else {
        out.extend(rule_edits);
    }
}

fn run_checks_for_rule(
    rule: &CssRuleSpan,
    matched_els: &[StaticElement<'_>],
    _rounded_hosts: &HashSet<String>,
    _reset_square_hosts: &HashSet<String>,
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    // Strict 7-rule allowlist: only run the proven mechanical CSS rules
    // (codex-grid-background, dark-glow, radial-halo, radial-spotlight-glow,
    // extreme-negative-tracking, gradient-text). All other rules (pulsing-dot,
    // repeating-stripes-gradient, side-tab, border-accent-on-rounded,
    // bounce-easing) are intentionally disabled and left to the model.
    if ctx.allows("gradient-text") {
        check_rule_gradient_text(rule, matched_els, ctx, edits, skipped);
    }
    if ctx.allows("dark-glow") {
        check_rule_dark_glow(rule, matched_els, ctx, edits, skipped);
    }
    if ctx.allows("radial-halo") || ctx.allows("radial-spotlight-glow") {
        check_rule_radial_glow(rule, matched_els, ctx, edits, skipped);
    }
    if ctx.allows("codex-grid-background") {
        check_rule_grid_background(rule, matched_els, ctx, edits, skipped);
    }
    if ctx.allows("extreme-negative-tracking") {
        check_rule_extreme_negative_tracking(rule, matched_els, ctx, edits, skipped);
    }
}

fn match_rule_elements<'a>(
    docs: &'a [&'a StaticDocument],
    selector: &str,
) -> Vec<StaticElement<'a>> {
    if docs.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (doc_idx, doc) in docs.iter().enumerate() {
        let mut seen = HashSet::new();
        for part in split_top_level_commas(selector) {
            let base = without_state_pseudos(part.trim());
            let base = PSEUDO_EL_RE.replace_all(&base, "");
            let base = base.trim();
            if base.is_empty() {
                continue;
            }
            for el in doc.query_selector_all(base) {
                if seen.insert((doc_idx, el.id())) {
                    out.push(el);
                }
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
    let (start, mut end) = expand_whole_line_deletion(source, decl.full_start, decl.full_end);
    // Avoid leaving double spaces on single-line CSS rules when deleting a middle declaration.
    if start == decl.full_start && end == decl.full_end {
        let bytes = source.as_bytes();
        if start > 0
            && bytes[start - 1] == b' '
            && end < bytes.len()
            && bytes[end] == b' '
        {
            end += 1;
        }
    }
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

/// Returns `true` if a CSS color value renders fully transparent (`transparent`,
/// `rgba(0, 0, 0, 0)`, `rgb(0 0 0 / 0)`, `#0000`, `#00000000`, `hsla(..., 0)`).
fn is_transparent_color_value(val: &str) -> bool {
    let trimmed = val.trim();
    if trimmed.eq_ignore_ascii_case("transparent") {
        return true;
    }
    parse_any_color(Some(trimmed)).is_some_and(|c| c.alpha_or_one() <= 0.01)
}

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
    // Skip watermark, dot-pattern, or texture fills clipped to text (removing
    // `color: transparent` turns a subtle dotted watermark into solid ink).
    let has_pattern_fill = rule.decls.iter().any(|d| {
        if matches!(d.prop_lower.as_str(), "background" | "background-image") {
            let lower = d.value_raw.to_ascii_lowercase();
            lower.contains("url(")
                || lower.contains("repeating-")
                || (lower.contains("radial-gradient(")
                    && rule.decls.iter().any(|bs| bs.prop_lower == "background-size"))
        } else {
            false
        }
    });
    let has_giant_watermark_size = rule.decls.iter().any(|d| {
        if d.prop_lower != "font-size" {
            return false;
        }
        let lower = d.value_raw.trim().to_ascii_lowercase();
        for unit in ["cqw", "cqi", "vw", "vi"] {
            if let Some(n) = lower.strip_suffix(unit).and_then(|s| s.trim().parse::<f64>().ok()) {
                if n >= 15.0 {
                    return true;
                }
            }
        }
        css_length_to_px(&lower).is_some_and(|px| px >= 160.0)
    });
    if has_pattern_fill
        || has_giant_watermark_size
        || guards::selector_is_watermark_text(&rule.selector)
        || matched_els.iter().any(guards::element_is_watermark_text)
    {
        skipped.push(SkipRecord {
            rule: "gradient-text".to_string(),
            line,
            snippet: rule.selector.clone(),
            reason: "watermark or pattern text fill".to_string(),
        });
        return;
    }

    // If this is a decorative `::before` / `::after` shimmer overlay duplicating the label
    // (`position: absolute` + `content: attr(...)`), delete the whole pseudo-element overlay
    // instead of leaving an orphan transparent/duplicate overlay rule behind.
    let is_pseudo = rule.selector.contains("::before")
        || rule.selector.contains("::after")
        || rule.selector.contains(":before")
        || rule.selector.contains(":after");
    let is_abs_overlay = rule.decls.iter().any(|d| {
        d.prop_lower == "position" && d.value_raw.eq_ignore_ascii_case("absolute")
    });
    if is_pseudo && is_abs_overlay {
        let (start, end) =
            expand_whole_line_deletion(ctx.file_source, rule.rule_start, rule.rule_end);
        edits.push(SpanEdit {
            start,
            end,
            replacement: String::new(),
            rule: "gradient-text".to_string(),
            line,
            action: "remove-orphan-pseudo-rule".to_string(),
            detail: format!("remove decorative gradient-text shimmer overlay `{}`", rule.selector),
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
            "-webkit-text-fill-color" if is_transparent_color_value(&d.value_raw) => {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "gradient-text",
                    "remove-css-decl",
                    format!("remove `-webkit-text-fill-color: {}` on {}", d.value_raw, rule.selector),
                    edits,
                );
            }
            "color" if is_transparent_color_value(&d.value_raw) => {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "gradient-text",
                    "remove-css-decl",
                    format!("remove `color: {}` on {} to inherit solid ink", d.value_raw, rule.selector),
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
            // Clean dead paired background-* declarations that only existed for the clipped text gradient.
            "background-size"
            | "background-position"
            | "background-position-x"
            | "background-position-y"
            | "background-repeat"
            | "background-origin"
            | "background-attachment" => {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "gradient-text",
                    "remove-css-decl",
                    format!("remove dead `{}` paired with text gradient on {}", d.prop_lower, rule.selector),
                    edits,
                );
            }
            // Clean dead gradient-sweep animation if the referenced @keyframes only animates background-position.
            "animation" | "animation-name"
                if animation_targets_only_bg_position(&d.value_raw, ctx.full_css) =>
            {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "gradient-text",
                    "remove-css-decl",
                    format!("remove dead gradient-sweep `{}` on {}", d.prop_lower, rule.selector),
                    edits,
                );
            }
            _ => {}
        }
    }
}

fn animation_targets_only_bg_position(anim_val: &str, full_css: &str) -> bool {
    let lower_css = full_css.to_ascii_lowercase();
    for tok in anim_val.split(|c: char| c.is_ascii_whitespace() || c == ',') {
        let name = tok.trim();
        if name.is_empty()
            || name.chars().next().is_some_and(|c| c.is_ascii_digit())
            || matches!(
                name.to_ascii_lowercase().as_str(),
                "ease" | "linear" | "ease-in" | "ease-out" | "ease-in-out" | "infinite"
                    | "normal" | "reverse" | "alternate" | "alternate-reverse" | "none"
                    | "forwards" | "backwards" | "both" | "running" | "paused"
            )
        {
            continue;
        }
        let needle = format!("@keyframes {}", name.to_ascii_lowercase());
        if let Some(pos) = lower_css.find(&needle) {
            if let Some(body) = extract_braced_block(full_css, pos) {
                let body_lower = body.to_ascii_lowercase();
                if body_lower.contains("background-position")
                    && !body_lower.contains("transform")
                    && !body_lower.contains("opacity")
                {
                    return true;
                }
            }
        }
    }
    false
}

fn extract_braced_block(css: &str, from: usize) -> Option<&str> {
    let open_rel = css[from..].find('{')?;
    let start = from + open_rel;
    let bytes = css.as_bytes();
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate().skip(start) {
        if b == b'{' {
            depth += 1;
        } else if b == b'}' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(&css[start..=i]);
            }
        }
    }
    None
}

/// Remove any `@keyframes <name> { ... }` block that became unreferenced after
/// our edits removed the animation / decorative element that used it.
pub fn cleanup_orphan_keyframes(
    source: &str,
    css_ranges: &[(usize, usize)],
    edits: &mut Vec<SpanEdit>,
) {
    if edits.is_empty() || css_ranges.is_empty() {
        return;
    }
    // Collect candidate animation names mentioned inside deleted spans.
    let mut removed_text = String::new();
    for e in edits.iter() {
        if e.start < e.end && e.end <= source.len() && e.replacement.is_empty() {
            removed_text.push_str(&source[e.start..e.end]);
            removed_text.push('\n');
        }
    }
    if removed_text.is_empty() {
        return;
    }
    let (tentative, _) = crate::edit::apply_span_edits(source, edits.clone());
    let primary_rule = edits[0].rule.clone();

    let mut kf_edits = Vec::new();
    for &(r_start, r_end) in css_ranges {
        if r_start >= r_end || r_end > source.len() {
            continue;
        }
        let slice = &source[r_start..r_end];
        let lower = slice.to_ascii_lowercase();
        let mut pos = 0usize;
        while let Some(rel) = lower[pos..].find("@keyframes") {
            let kf_rel = pos + rel;
            let after_kw = kf_rel + "@keyframes".len();
            let rest = &slice[after_kw..];
            let trimmed_start = rest.len() - rest.trim_start().len();
            let name_start = after_kw + trimmed_start;
            let name_end = slice[name_start..]
                .find(|c: char| c.is_ascii_whitespace() || c == '{')
                .map(|o| name_start + o)
                .unwrap_or(name_start);
            let kf_name = slice[name_start..name_end].trim();
            let Some(block) = extract_braced_block(slice, name_end) else {
                break;
            };
            let block_end_rel = (block.as_ptr() as usize - slice.as_ptr() as usize) + block.len();
            pos = block_end_rel;

            if kf_name.is_empty() || !removed_text.contains(kf_name) {
                continue;
            }
            // Count occurrences of `kf_name` in `tentative`: if it only appears once
            // (its own `@keyframes <name>` definition), it is an orphan!
            let occurrences = tentative.matches(kf_name).count();
            if occurrences <= 1 {
                let abs_start = r_start + kf_rel;
                let abs_end = r_start + block_end_rel;
                let (del_start, del_end) = expand_whole_line_deletion(source, abs_start, abs_end);
                kf_edits.push(SpanEdit {
                    start: del_start,
                    end: del_end,
                    replacement: String::new(),
                    rule: primary_rule.clone(),
                    line: line_of_offset(source, abs_start),
                    action: "remove-orphan-keyframes".to_string(),
                    detail: format!("remove unreferenced `@keyframes {kf_name}`"),
                });
            }
        }
    }
    edits.extend(kf_edits);
}

// ─── 2. side-tab & border-accent-on-rounded ───────────────────────────────────

#[allow(dead_code)]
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
    if !ctx.has_dom() && reset_square_hosts.contains(rule.selector.trim()) {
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
            if ctx.has_dom() {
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
            let is_rounded_box = if ctx.has_dom() {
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
        // Only left/right side-tab edges (`border-accent-on-rounded` top/bottom is disabled).
        let side = match d.prop_lower.as_str() {
            "border-left" | "border-left-width" | "border-inline-start" => Some(("left", "side-tab")),
            "border-right" | "border-right-width" | "border-inline-end" => Some(("right", "side-tab")),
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
        // Safety gate (a): never treat a 0px / sub-1px border reset (`border-left: 0px`)
        // as a decorative side accent border.
        if !w.is_finite() || w < 1.0 {
            continue;
        }
        let val_lower = d.value_raw.to_ascii_lowercase();
        if val_lower.contains("transparent")
            || val_lower.contains("none")
            || val_lower.contains("hidden")
        {
            continue;
        }
        if !is_bar_beside(w, full_border_px) {
            continue;
        }

        // Cascade-truth gate: when a DOM is available and this is not a state-only rule
        // (like `:hover`), verify at least one matched element actually fires this border rule.
        let is_state_rule = without_state_pseudos(&rule.selector) != rule.selector;
        if ctx.has_dom() && !is_state_rule && !matched_els.is_empty() {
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

#[allow(dead_code)]
fn element_is_rounded(el: &StaticElement<'_>) -> bool {
    let style = el.style();
    let corners = resolve_side_accent_corners(el, style, pf0(sv(style, "width")));
    corners_round(corners.as_ref())
}

#[allow(dead_code)]
fn rule_declares_rounded(rule: &CssRuleSpan) -> bool {
    rule.decls.iter().rev().any(|d| {
        (d.prop_lower == "border-radius"
            || (d.prop_lower.starts_with("border-") && d.prop_lower.ends_with("-radius")))
            && !guards::is_circular_radius_value(&d.value_raw)
            && css_length_to_px(d.value_raw.split_whitespace().next().unwrap_or(""))
                .is_some_and(|px| px > 0.0)
    })
}

#[allow(dead_code)]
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

#[allow(dead_code)]
fn extract_border_width_px(val: &str) -> Option<f64> {
    for tok in val.split_whitespace() {
        if let Some(px) = css_length_to_px(tok) {
            return Some(px);
        }
    }
    None
}

// ─── 3. dark-glow ─────────────────────────────────────────────────────────────

/// Strict chromatic glow layer predicate shared by CSS `dark-glow` and Tailwind
/// `shadow-[...]`. Rejects neutral near-black / low-alpha elevation shadows
/// (e.g. `0 8px 22px rgba(26,25,21,.035)` or `0 1px 2px rgb(16 24 40 / 0.05)`).
pub fn is_true_chromatic_glow_layer(layer: &str) -> bool {
    let trimmed = layer.trim();
    if trimmed.is_empty() {
        return false;
    }
    // Extract color token(s) from the shadow layer (functional or hex).
    let mut found_color: Option<Rgba> = None;
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    let mut lengths: Vec<f64> = Vec::new();
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        let mut depth = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'(' {
                depth += 1;
            } else if bytes[i] == b')' {
                depth = depth.saturating_sub(1);
            } else if bytes[i].is_ascii_whitespace() && depth == 0 {
                break;
            }
            i += 1;
        }
        let tok = &trimmed[start..i];
        if tok.eq_ignore_ascii_case("inset") {
            continue;
        }
        if tok == "0" {
            lengths.push(0.0);
        } else if let Some(px) = css_length_to_px(tok) {
            lengths.push(px);
        } else if found_color.is_none() {
            if let Some(c) = parse_any_color(Some(tok)) {
                found_color = Some(c);
            }
        }
    }
    let Some(c) = found_color else {
        return false;
    };
    let hue_spread = c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b);
    let alpha = c.alpha_or_one();
    // Require genuine chromatic hue and visible opacity (never near-black at <= 0.05).
    if hue_spread < 24.0 || alpha < 0.12 {
        return false;
    }
    // Require real blur/spread glow radius (not a 1-2px shadow-xs).
    let blur = lengths.get(2).copied().unwrap_or(0.0).abs();
    let spread = lengths.get(3).copied().unwrap_or(0.0);
    blur >= 10.0 || spread >= 4.0
}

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
            let is_glow = is_true_chromatic_glow_layer(trimmed)
                && (!check_glow(&opts).is_empty()
                    || !scan_css_text_for_glow_with(
                        &format!("{}: {};", d.prop_lower, trimmed),
                        Some(effective_bg.map_or(ctx.dark_page, |bg| relative_luminance(&bg) < 0.1)),
                    )
                    .is_empty());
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
        if ctx.has_dom() && !is_state_rule && !matched_els.is_empty() {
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
        if ctx.has_dom() && !matched_els.is_empty() {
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
                guards::element_is_slider_or_section_modifier(el)
                    || ["class", "id", "aria-label"]
                        .iter()
                        .filter_map(|a| el.get_attribute(a))
                        .any(guards::selector_is_illustrative_gradient)
            })
        {
            skipped.push(SkipRecord {
                rule: rule_id.to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "illustrative, section modifier, slider control, or brand gradient".to_string(),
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

#[allow(dead_code)]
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

#[allow(dead_code)]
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
        // Clean paired animation-* longhands on the same rule so no dead animation-delay/duration stays behind.
        for paired in &rule.decls {
            if matches!(
                paired.prop_lower.as_str(),
                "animation-duration"
                    | "animation-delay"
                    | "animation-iteration-count"
                    | "animation-timing-function"
                    | "animation-direction"
                    | "animation-fill-mode"
            ) {
                push_decl_delete(
                    ctx.file_source,
                    paired,
                    "pulsing-dot",
                    "remove-pulse-animation-paired",
                    format!("remove dead `{}` paired with pulse animation on {}", paired.prop_lower, rule.selector),
                    edits,
                );
            }
        }
    }
}

#[allow(dead_code)]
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

#[allow(dead_code)]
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
        // Never mutate Tailwind arbitrary-value class definitions (`\[...\]`) or
        // thin hairline dashed lines (<= 1.5px, e.g. timeline connectors / rules).
        if rule.selector.contains(r"\[") || is_thin_hairline_stripe(&d.value_raw) {
            skipped.push(SkipRecord {
                rule: "repeating-stripes-gradient".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "hairline dashed connector (<=1px) or arbitrary utility class".to_string(),
            });
            continue;
        }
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

/// Returns true when a `repeating-linear-gradient(...)` paints thin hairline
/// stripes / dashes (<= 1.5px band width, e.g. timeline connectors or rules)
/// or is used on a 1px-wide/1px-tall element.
#[allow(dead_code)]
fn is_thin_hairline_stripe(val: &str) -> bool {
    let lower = val.to_ascii_lowercase();
    let Some(open) = lower.find("repeating-linear-gradient(").map(|p| p + "repeating-linear-gradient(".len()) else {
        return false;
    };
    let bytes = val.as_bytes();
    let mut depth = 1usize;
    let mut close = val.len();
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
    let inner = &val[open..close];
    let mut px_stops: Vec<f64> = Vec::new();
    for part in split_top_level_commas(inner) {
        for tok in part.split_whitespace() {
            let clean = tok.trim_end_matches(')');
            if clean == "0" {
                px_stops.push(0.0);
            } else if let Some(px) = css_length_to_px(clean) {
                px_stops.push(px);
            }
        }
    }
    // Check if any consecutive non-zero stop delta is <= 1.5px (1px hairline stripe or dashed rule).
    for win in px_stops.windows(2) {
        let delta = (win[1] - win[0]).abs();
        if delta > 0.0 && delta <= 1.5 {
            return true;
        }
    }
    // Also check if the first positive stop is <= 1.5px (e.g. `0, #ccc 1px, transparent 1px`).
    px_stops.iter().any(|&p| p > 0.0 && p <= 1.5)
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
            if matches!(
                d.prop_lower.as_str(),
                "background-size" | "mask-image" | "-webkit-mask-image" | "mask" | "-webkit-mask"
            ) {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "codex-grid-background",
                    "remove-grid-background-size",
                    format!("remove paired `{}` on {}", d.prop_lower, rule.selector),
                    edits,
                );
            }
        }
    }
}

// ─── 9. extreme-negative-tracking ─────────────────────────────────────────────

fn explicit_root_font_size_px(docs: &[&StaticDocument]) -> Option<f64> {
    for doc in docs {
        if let Some(html) = doc.query_selector("html") {
            if let Some(raw) = html.style().get("fontSize") {
                if let Some(pct) = raw.trim().strip_suffix('%').and_then(|s| s.parse::<f64>().ok()) {
                    if pct > 0.0 {
                        return Some(16.0 * (pct / 100.0));
                    }
                }
                if let Some(px) = css_length_to_px(raw) {
                    if px > 0.0 {
                        return Some(px);
                    }
                }
            }
        }
    }
    None
}

fn resolve_tracking_px(raw: &str, font_size: f64, root_fs: Option<f64>) -> Option<f64> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if let Some(num) = trimmed.strip_suffix("rem").and_then(|s| s.parse::<f64>().ok()) {
        // Safety gate: never guess `rem` tracking without an explicit root `html` font-size.
        return root_fs.map(|r| num * r);
    }
    resolve_length_px(Some(raw), font_size)
}

fn check_rule_extreme_negative_tracking(
    rule: &CssRuleSpan,
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    // Never rewrite Tailwind arbitrary-value class definitions (`md:tracking-[-2.16px]`)
    // because changing the CSS value makes the class name contradict its own value.
    if rule.selector.contains(r"\[") {
        return;
    }
    let root_fs = explicit_root_font_size_px(ctx.docs);
    let rule_font_size = rule
        .decls
        .iter()
        .find(|d| d.prop_lower == "font-size")
        .and_then(|d| resolve_tracking_px(&d.value_raw, 16.0, root_fs));

    for d in &rule.decls {
        if d.prop_lower != "letter-spacing" {
            continue;
        }
        let d_line = line_of_offset(ctx.file_source, d.full_start);
        if d.value_raw.trim().to_ascii_lowercase().ends_with("rem") && root_fs.is_none() {
            skipped.push(SkipRecord {
                rule: "extreme-negative-tracking".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "rem letter-spacing without explicit root html font-size".to_string(),
            });
            continue;
        }
        let font_size = rule_font_size.or_else(|| {
            matched_els.first().and_then(|el| {
                el.style()
                    .get("fontSize")
                    .and_then(|s| resolve_tracking_px(s, 16.0, root_fs))
            })
        });
        let Some(font_size) = font_size.filter(|&fs| fs > 0.0) else {
            continue;
        };
        let Some(ls_px) = resolve_tracking_px(&d.value_raw, font_size, root_fs) else {
            continue;
        };
        if ls_px >= 0.0 {
            continue;
        }
        let tracking_em = ls_px / font_size;
        if !tracking_is_crushed(tracking_em, font_size) {
            continue;
        }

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
