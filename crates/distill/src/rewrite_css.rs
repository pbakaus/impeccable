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
use impeccable_core::inline_ignores::{is_inline_ignored, IgnorableFinding, InlineIgnores};
use impeccable_html::adapters::{
    check_element_borders, check_element_glow, check_element_radial_spotlight, scoped_ignore_active,
};
use impeccable_html::background::{
    resolve_background, resolve_background_info, resolve_border_radius_scalar_px,
    resolve_side_accent_corners, sv,
};
use impeccable_html::dom::{StaticDocument, StaticElement};
use impeccable_html::quality::pf0;
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::{HashMap, HashSet};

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

/// Closed-world & cross-file safety metadata for standalone `.css` files paired
/// via the static project import graph (REN-2876 Phase 1). `None` for HTML-linked CSS.
pub struct StandaloneCssGuard<'a> {
    pub is_css_module: bool,
    pub module_closed_world: bool,
    pub module_bailout_reason: Option<&'a str>,
    pub closed_world_tokens: &'a HashSet<String>,
    pub open_world_tokens: &'a HashSet<String>,
    pub project_has_multi_theme: bool,
    pub conditional_only_classes: &'a HashSet<String>,
    pub cotoggled_class_groups: &'a [Vec<String>],
    /// Optional exact source-rule byte offsets (`CssRuleSpan::rule_start`) proven by
    /// `--rendered` Tier 1 source-map binding (REN-2876 Phase 2).
    pub mapped_rule_starts: Option<&'a HashSet<usize>>,
    /// Optional compiled selector override(s) per `source_rule.rule_start` when a
    /// bundler transformed/hashed the selector in rendered HTML.
    pub selector_overrides: Option<&'a HashMap<usize, Vec<String>>>,
}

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
    /// `true` when rewriting an element's inline `style="..."` attribute.
    pub is_inline: bool,
    /// Stylesheet rules active on the page (used when `is_inline` is true to
    /// detect whether removing an inline `box-shadow` would unmask a stylesheet shadow rule).
    pub stylesheet_rules: &'a [CssRuleSpan],
    /// Referencing HTML sources (with `<script>` stripped) so orphan custom
    /// property cleanup never deletes a variable still used in inline styles.
    pub extra_sources: &'a [String],
    /// Parsed `impeccable-disable*` comment waivers aligned 1-to-1 with `docs`,
    /// so HTML comment ignores above an element also waive CSS rules matching it.
    pub doc_ignores: &'a [Option<InlineIgnores>],
    /// Present when rewriting a standalone `.css` file paired with importing components.
    pub standalone_guard: Option<&'a StandaloneCssGuard<'a>>,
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
    rewrite_css_file_with_context(source, docs, &[], &[], rules_filter)
}

/// Rewrite a `.css` file with referencing page DOMs and stripped HTML sources
/// (for cross-file orphan custom-property and keyframe verification).
pub fn rewrite_css_file_with_context(
    source: &str,
    docs: &[&StaticDocument],
    extra_sources: &[String],
    doc_ignores: &[Option<InlineIgnores>],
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
        is_inline: false,
        stylesheet_rules: &parsed,
        extra_sources,
        doc_ignores,
        standalone_guard: None,
    };
    let mut edits = Vec::new();
    let mut skipped = Vec::new();
    rewrite_css_rules(&parsed, &ctx, &mut edits, &mut skipped);
    cleanup_empty_at_rules(source, &[(0, source.len())], &mut edits);
    cleanup_orphan_keyframes(source, &[(0, source.len())], extra_sources, &mut edits);
    (edits, skipped)
}

/// Rewrite a standalone `.css` file verified against synthesized component/page DOMs
/// and project-wide closed-world / cross-sheet guards (REN-2876 Phase 1).
pub fn rewrite_css_file_with_standalone_guard(
    source: &str,
    docs: &[&StaticDocument],
    extra_sources: &[String],
    project_other_css: &[&str],
    doc_ignores: &[Option<InlineIgnores>],
    guard: &StandaloneCssGuard<'_>,
    rules_filter: Option<&HashSet<String>>,
) -> (Vec<SpanEdit>, Vec<SkipRecord>) {
    let parsed = parse_css_rules_spanned(source, 0);
    // Combine target rules + all other non-module project stylesheet rules so cross-file
    // `var(--...)` resolution, gradient override checks, and state-series guards
    // see the entire project's global stylesheets.
    let mut all_project_rules: Vec<CssRuleSpan> = parsed.clone();
    for other_css in project_other_css {
        all_project_rules.extend(parse_css_rules_spanned(other_css, 0));
    }
    let dark_page = if docs.is_empty() {
        infer_dark_page_from_css(&all_project_rules)
    } else {
        docs.iter().any(|d| infer_dark_page_from_doc(d))
            || infer_dark_page_from_css(&all_project_rules)
    };
    let mut all_extra: Vec<String> = extra_sources.to_vec();
    all_extra.extend(project_other_css.iter().map(|s| (*s).to_string()));

    let ctx = CssRewriteCtx {
        file_source: source,
        rules_filter,
        docs,
        dark_page,
        full_css: source,
        is_inline: false,
        stylesheet_rules: &all_project_rules,
        extra_sources: &all_extra,
        doc_ignores,
        standalone_guard: Some(guard),
    };
    let mut edits = Vec::new();
    let mut skipped = Vec::new();
    rewrite_css_rules(&parsed, &ctx, &mut edits, &mut skipped);
    cleanup_empty_at_rules(source, &[(0, source.len())], &mut edits);
    // CSS Modules scope `@keyframes` locally to the module file; another `.module.css`
    // defining its own same-named `@keyframes` cannot reference this module's keyframe.
    let kf_extra: &[String] = if guard.is_css_module {
        extra_sources
    } else {
        &all_extra
    };
    cleanup_orphan_keyframes(source, &[(0, source.len())], kf_extra, &mut edits);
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
    let inline_ctx = CssRewriteCtx {
        file_source: ctx.file_source,
        rules_filter: ctx.rules_filter,
        docs: ctx.docs,
        dark_page: ctx.dark_page,
        full_css: ctx.full_css,
        is_inline: true,
        stylesheet_rules: ctx.stylesheet_rules,
        extra_sources: ctx.extra_sources,
        doc_ignores: ctx.doc_ignores,
        standalone_guard: ctx.standalone_guard,
    };
    let matched_els = [*el];
    let empty_set: HashSet<String> = HashSet::new();
    run_checks_for_rule(rule, &[], &matched_els, &empty_set, &empty_set, &inline_ctx, edits, skipped);
}

/// Return the effective selector text for `rule` after applying `edits`:
/// `None` if `rule` was deleted whole, the replacement text if its selector prelude
/// was pruned (e.g. `.logoWrapper, .glowEffect` -> `.logoWrapper`), or its original selector.
pub(crate) fn rule_selector_after_edits<'a>(
    rule: &'a CssRuleSpan,
    edits: &'a [SpanEdit],
) -> Option<&'a str> {
    if edit_covers_span(edits, rule.rule_start, rule.rule_end) {
        return None;
    }
    if let Some(sel_edit) = edits
        .iter()
        .find(|e| e.start == rule.selector_start && e.end == rule.selector_end)
    {
        return Some(sel_edit.replacement.as_str());
    }
    Some(rule.selector.as_str())
}

pub(crate) fn is_non_painting_overlay_utility(tok: &str) -> bool {
    matches!(
        tok,
        "absolute"
            | "fixed"
            | "inset-0"
            | "pointer-events-none"
            | "overflow-hidden"
            | "select-none"
            | "block"
    ) || tok.starts_with("inset-")
        || tok.starts_with("opacity-")
        || tok.starts_with("z-")
        || tok.starts_with("-z-")
}

pub(crate) fn inline_style_is_non_painting_overlay(style_raw: &str) -> bool {
    let trimmed = style_raw.trim();
    if trimmed.is_empty() {
        return true;
    }
    let decls = crate::css_spans::parse_inline_decls_spanned(trimmed, 0);
    if decls.is_empty() {
        return false;
    }
    decls.iter().all(|d| {
        matches!(
            d.prop_lower.as_str(),
            "opacity"
                | "transform"
                | "will-change"
                | "position"
                | "inset"
                | "top"
                | "right"
                | "bottom"
                | "left"
                | "z-index"
                | "pointer-events"
                | "display"
                | "animation"
                | "animation-delay"
                | "animation-duration"
                | "animation-name"
                | "transition"
                | "user-select"
                | "overflow"
                | "visibility"
        )
    })
}

/// Extract simple class names (e.g. `grid-bg`, `glowEffect`) whose CSS overlay rule was
/// deleted via `remove-empty-rule` and no remaining post-edit rule in the stylesheet
/// (or any sibling stylesheet / `<style>` block passed in `other_css_sources`) references,
/// so referencing HTML files can also delete now-empty decorative overlay elements.
pub fn extract_deleted_overlay_classes(
    css_source: &str,
    other_css_sources: &[String],
    edits: &[SpanEdit],
) -> Vec<(String, String)> {
    let parsed = parse_css_rules_spanned(css_source, 0);
    let mut out = Vec::new();
    for e in edits {
        if e.action != "remove-empty-rule" {
            continue;
        }
        for rule in &parsed {
            if e.start <= rule.rule_start && e.end >= rule.rule_end {
                if let Some(cls) = extract_trailing_single_class(&rule.selector) {
                    // Only safe to delete `<div class="cls">` if NO remaining CSS rule in this
                    // stylesheet or any sibling stylesheet loaded by the page still references `.cls`.
                    let dot_cls = format!(".{cls}");
                    let still_referenced = parsed.iter().any(|other| {
                        rule_selector_after_edits(other, edits)
                            .is_some_and(|sel| count_ident_occurrences(sel, &dot_cls) > 0)
                    }) || other_css_sources
                        .iter()
                        .any(|s| count_ident_occurrences(s, &dot_cls) > 0);
                    if !still_referenced && !out.iter().any(|(c, _)| c == &cls) {
                        out.push((cls, e.rule.clone()));
                    }
                }
            }
        }
    }
    out
}

pub fn extract_trailing_single_class(selector: &str) -> Option<String> {
    let trimmed = selector.trim();
    if trimmed.contains(',') || trimmed.contains(':') {
        return None;
    }
    let last_part = trimmed
        .split(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~'))
        .filter(|s| !s.is_empty())
        .last()?;
    // Strip optional trailing Vue/Svelte scoped attribute qualifier (`[data-v-...]`).
    let stripped = last_part.split('[').next().unwrap_or(last_part);
    let cls = stripped.strip_prefix('.')?;
    if !cls.is_empty()
        && cls
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        Some(cls.to_string())
    } else {
        None
    }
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

    // Track dedicated glow-only orb classes whose base rules were removed whole so
    // sibling `@media` / comma-grouped selector references can be pruned atomically
    // after `revert_partial_dark_glow_state_series`.
    let mut removed_orb_classes: Vec<(String, String, usize, usize)> = Vec::new();
    for rule in rules {
        let matched_els = if let Some(overrides) = ctx
            .standalone_guard
            .and_then(|g| g.selector_overrides)
            .and_then(|map| map.get(&rule.rule_start))
        {
            let mut combined = Vec::new();
            for sel in overrides {
                combined.extend(match_rule_elements(ctx.docs, sel));
            }
            if combined.is_empty() {
                match_rule_elements(ctx.docs, &rule.selector)
            } else {
                combined
            }
        } else {
            match_rule_elements(ctx.docs, &rule.selector)
        };

        // Safety gate (c): never guess on CSS with no page DOM behind it, on CSS
        // selectors that match zero elements in the page DOM, or on standalone CSS
        // selectors that fail closed-world proof (REN-2876 Phase 1 & Phase 2).
        let standalone_skip_reason: Option<String> = ctx.standalone_guard.and_then(|g| {
            if let Some(mapped_starts) = g.mapped_rule_starts {
                if let Some(reason) = g.module_bailout_reason {
                    return Some(reason.to_string());
                }
                if !mapped_starts.contains(&rule.rule_start) {
                    return Some(
                        "source rule not mapped from rendered CSS source map".to_string(),
                    );
                }
            }
            if g.is_css_module {
                if !g.module_closed_world {
                    return Some(
                        g.module_bailout_reason
                            .unwrap_or("CSS Module cannot prove closed-world elements")
                            .to_string(),
                    );
                }
                if rule.selector.to_ascii_lowercase().contains(":global") {
                    return Some(
                        "CSS Module selector uses :global(...); cannot prove closed-world elements"
                            .to_string(),
                    );
                }
                None
            } else {
                let anchors =
                    impeccable_detect::css_graph::extract_single_selector_anchors(&rule.selector);
                if anchors.is_empty() {
                    return Some(
                        "global CSS tag-only selector has no class/ID anchor; cannot prove closed-world elements"
                            .to_string(),
                    );
                }
                if anchors
                    .iter()
                    .any(|a| g.open_world_tokens.contains(a) || !g.closed_world_tokens.contains(a))
                {
                    return Some(
                        "global CSS selector has unobserved or dynamic references outside parsed importers"
                            .to_string(),
                    );
                }
                None
            }
        });

        if !ctx.has_dom() || matched_els.is_empty() || standalone_skip_reason.is_some() {
            let reason = if !ctx.has_dom() {
                "no page DOM to verify CSS rewrite safely".to_string()
            } else if let Some(r) = standalone_skip_reason {
                r
            } else {
                "selector matches no element in page DOM".to_string()
            };
            let mut probe_edits = Vec::new();
            let mut probe_skips = Vec::new();
            run_checks_for_rule(
                rule,
                rules,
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
                        reason: reason.clone(),
                    });
                }
            }
            continue;
        }

        let mut rule_edits = Vec::new();
        run_checks_for_rule(
            rule,
            rules,
            &matched_els,
            &rounded_hosts,
            &reset_square_hosts,
            ctx,
            &mut rule_edits,
            skipped,
        );
        collapse_dead_css_rule_with_context(
            rule,
            rules,
            &matched_els,
            ctx,
            rule_edits,
            edits,
            skipped,
            &mut removed_orb_classes,
        );
    }

    // Round 8 (#31 codecanary.org): enforce all-or-none on sibling `dark-glow`
    // state/variant series (e.g. `.uniq-pct`, `.uniq-pct.warn`, `.uniq-pct.mid`, `.uniq-pct.ok`):
    // if any sibling state rule kept its shadow, revert the whole family's `dark-glow` edits.
    revert_partial_dark_glow_state_series(rules, ctx, edits, skipped);
    annotate_dark_glow_pair_details(rules, edits);

    // Whole-element glow-only orb cleanup: prune dead orb class selectors from all
    // sibling `@media` / responsive rules (trimming comma-grouped selectors like
    // `.logoWrapper, .glowEffect` -> `.logoWrapper` or deleting dedicated rules).
    cleanup_removed_orb_sibling_rules(rules, &removed_orb_classes, ctx, edits, skipped);

    // Dead-code cleanup passes across the stylesheet:
    // 1. Remove zero `box-shadow: 0 0 0 0 ...` left on the base of a hover transition (#20).
    // 2. Remove `animation-delay` (and sibling `animation-*`) rules whose base animation was removed (#29).
    // 3. Remove orphan `::before`/`::after` modifier rules whose base pseudo-element was deleted (#56).
    // 4. Remove orphan custom properties (`--*`) whose sole reference was deleted (#6, #23).
    // 5. Remove orphan `z-index` lift declarations left behind by a deleted `::before`/`::after` overlay (#2, #6).
    // 6. Collapse any CSS rule (including rules inside `@media`) whose declarations were all deleted by passes 1-5 (R3 #19).
    cleanup_zero_hover_shadows(rules, ctx, edits);
    cleanup_orphan_animation_delays(rules, ctx, edits);
    cleanup_orphan_pseudo_modifiers(rules, ctx, edits);
    cleanup_orphan_tw_gradient_sibling_rules(rules, ctx, edits);
    cleanup_orphan_custom_props(rules, ctx, edits);
    cleanup_orphan_z_lifts(rules, ctx, edits);
    collapse_all_emptied_css_rules(rules, ctx, edits);
}

static EXTRA_STATE_PSEUDO_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i):(?:hover|active|focus-visible|focus-within|focus|checked|disabled|enabled|visited|target|indeterminate|invalid|valid|placeholder-shown|not\(\s*:(?:disabled|active|focus|hover)\s*\))",
    )
    .expect("EXTRA_STATE_PSEUDO_RE")
});

/// Strip interactive/form state pseudo-classes anywhere in `selector`, including
/// before pseudo-elements (e.g. `input[type='range']:focus-visible::-webkit-slider-thumb`).
fn strip_all_state_pseudos(selector: &str) -> String {
    let base = without_state_pseudos(selector.trim());
    EXTRA_STATE_PSEUDO_RE.replace_all(&base, "").into_owned()
}

/// Canonicalize browser-vendor pseudo-element twins so WebKit/Firefox/MS rules
/// for the same control part group into one all-or-none state family (R2 #21).
fn normalize_vendor_pseudo(selector: &str) -> String {
    let mut s = selector.to_string();
    for (pat, canon) in [
        ("::-webkit-slider-thumb", "::range-thumb"),
        ("::-moz-range-thumb", "::range-thumb"),
        ("::-ms-thumb", "::range-thumb"),
        ("::-webkit-slider-runnable-track", "::range-track"),
        ("::-moz-range-track", "::range-track"),
        ("::-ms-track", "::range-track"),
        ("::-webkit-progress-value", "::progress-bar"),
        ("::-moz-progress-bar", "::progress-bar"),
        ("::-webkit-meter-optimum-value", "::meter-bar"),
        ("::-moz-meter-bar", "::meter-bar"),
        ("::-webkit-input-placeholder", "::placeholder"),
        ("::-moz-placeholder", "::placeholder"),
        (":-ms-input-placeholder", "::placeholder"),
    ] {
        if s.contains(pat) {
            s = s.replace(pat, canon);
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Extract the base state-series stem from a selector so sibling state variants
/// (`.uniq-pct`, `.uniq-pct.warn`, `.uniq-pct.mid`, `.uniq-pct.ok`, `.badge--warn`,
/// `.badge--ok`, AND interactive state pseudo-classes like `.hp-btn-primary:hover`)
/// group into one series (#31, R8 #16).
fn extract_state_series_stem(selector: &str) -> Option<String> {
    let trimmed = selector.trim();
    if trimmed.is_empty() || trimmed.contains(',') {
        return None;
    }
    let base = strip_all_state_pseudos(trimmed);
    let last = base
        .trim()
        .split(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~'))
        .filter(|s| !s.is_empty())
        .last()?;
    if !last.starts_with('.') {
        return None;
    }
    // Take first class token before any chained `.mod` or `[attr]` or `:pseudo`.
    let rest = &last[1..];
    let first_end = rest
        .find(|c: char| matches!(c, '.' | '[' | ':' | '#'))
        .unwrap_or(rest.len());
    let first_cls = &rest[..first_end];
    if first_cls.is_empty() {
        return None;
    }
    // Also normalize BEM modifier `--variant` to its base block/element stem.
    let stem = first_cls.split("--").next().unwrap_or(first_cls);
    if stem.is_empty() {
        return None;
    }
    Some(format!(".{stem}"))
}

fn decl_has_unresolved_or_chromatic_glow(prop: &str, value_raw: &str, dark_page: bool) -> bool {
    let lower = value_raw.to_ascii_lowercase();
    if lower.contains("var(") {
        return true;
    }
    let is_box = prop == "box-shadow";
    let bg = if dark_page {
        Rgba { r: 15.0, g: 23.0, b: 42.0, a: Some(1.0) }
    } else {
        Rgba { r: 255.0, g: 255.0, b: 255.0, a: Some(1.0) }
    };
    let opts = GlowOpts {
        box_shadow: is_box.then(|| value_raw.to_string()),
        text_shadow: (!is_box).then(|| value_raw.to_string()),
        effective_bg: Some(bg),
        element_opacity: None,
        element_size: None,
        surface: None,
    };
    !check_glow(&opts).is_empty()
}

/// Extract all state-family grouping keys for `selector`:
/// - `stem:.foo` for trailing class stems (groups `.uniq-pct`, `.uniq-pct.mid`, `.parent:hover .child`), AND
/// - `full:<normalized>` for full state-stripped + vendor-twin-normalized selectors
///   (groups `input[type='range']::-webkit-slider-thumb` + `:hover` + `:active` + `:focus-visible` + `::-moz-range-thumb`, `.creator a` + `.creator a:hover`, etc.).
fn extract_state_family_keys(selector: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for part in split_top_level_commas(selector) {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(stem) = extract_state_series_stem(trimmed) {
            let k = format!("stem:{stem}");
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
        let canon = normalize_vendor_pseudo(&strip_all_state_pseudos(trimmed));
        if !canon.is_empty() {
            let k = format!("full:{canon}");
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    keys
}

fn filter_decl_has_glow_drop_shadow(value_raw: &str, dark_page: bool) -> bool {
    let lower = value_raw.to_ascii_lowercase();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("drop-shadow(") {
        let open = pos + rel + "drop-shadow(".len();
        let mut depth = 1usize;
        let mut close = value_raw.len();
        for (off, ch) in value_raw[open..].char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        close = open + off;
                        break;
                    }
                }
                _ => {}
            }
        }
        let inner = value_raw[open..close].trim();
        if !inner.is_empty()
            && !inner.eq_ignore_ascii_case("none")
            && decl_has_unresolved_or_chromatic_glow("text-shadow", inner, dark_page)
        {
            return true;
        }
        pos = close.min(value_raw.len());
    }
    false
}

/// Strip all CSS block comments (`/* ... */`) from a declaration value before tokenizing.
fn strip_css_block_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(idx) = rest.find("/*") {
        out.push_str(&rest[..idx]);
        let after = &rest[idx + 2..];
        if let Some(end) = after.find("*/") {
            out.push(' ');
            rest = &after[end + 2..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// Extract concrete animation names declared on `rule`'s `animation` / `animation-name` declarations.
fn extract_rule_animation_names(rule: &CssRuleSpan) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_unique = |name: &str| {
        if !out.iter().any(|x: &String| x == name) {
            out.push(name.to_string());
        }
    };
    for d in &rule.decls {
        if !matches!(d.prop_lower.as_str(), "animation" | "animation-name") {
            continue;
        }
        let uncommented = strip_css_block_comments(&d.value_raw);
        if d.prop_lower == "animation-name" {
            for layer in split_top_level_commas(&uncommented) {
                let trimmed = layer.trim().trim_matches('"').trim_matches('\'');
                if trimmed.is_empty()
                    || trimmed.starts_with("var(")
                    || trimmed.contains('(')
                    || trimmed.contains(')')
                    || matches!(
                        trimmed.to_ascii_lowercase().as_str(),
                        "none" | "inherit" | "initial" | "unset" | "revert"
                    )
                {
                    continue;
                }
                push_unique(trimmed);
            }
            continue;
        }
        for layer in split_top_level_commas(&uncommented) {
            let mut cleaned = String::with_capacity(layer.len());
            let mut depth = 0usize;
            for ch in layer.chars() {
                if ch == '(' {
                    depth += 1;
                } else if ch == ')' {
                    depth = depth.saturating_sub(1);
                } else if depth == 0 {
                    cleaned.push(ch);
                }
            }
            for tok in cleaned.split_whitespace() {
                let trimmed = tok.trim().trim_matches('"').trim_matches('\'');
                let is_numeric_or_neg_num = trimmed.chars().next().is_some_and(|c| {
                    c.is_ascii_digit()
                        || c == '.'
                        || (c == '-'
                            && trimmed[1..]
                                .chars()
                                .next()
                                .is_some_and(|n| n.is_ascii_digit() || n == '.'))
                });
                if trimmed.is_empty()
                    || trimmed.starts_with("var(")
                    || trimmed.starts_with("--")
                    || is_numeric_or_neg_num
                    || matches!(
                        trimmed.to_ascii_lowercase().as_str(),
                        "ease"
                            | "linear"
                            | "ease-in"
                            | "ease-out"
                            | "ease-in-out"
                            | "step-start"
                            | "step-end"
                            | "infinite"
                            | "normal"
                            | "reverse"
                            | "alternate"
                            | "alternate-reverse"
                            | "none"
                            | "forwards"
                            | "backwards"
                            | "both"
                            | "running"
                            | "paused"
                            | "inherit"
                            | "initial"
                            | "unset"
                            | "revert"
                    )
                    || trimmed.contains('(')
                    || trimmed.contains(')')
                {
                    continue;
                }
                push_unique(trimmed);
            }
        }
    }
    out
}

/// Check whether `@keyframes <anim_name>` (or `@-webkit-keyframes <anim_name>`) inside `css`
/// defines any chromatic glow or `var(...)` shadow on `prop` (`box-shadow` / `text-shadow`)
/// or `filter: drop-shadow(...)`.
fn keyframes_in_css_animates_glow(css: &str, anim_name: &str, prop: &str, dark_page: bool) -> bool {
    let lower = css.to_ascii_lowercase();
    for kw in ["@keyframes", "@-webkit-keyframes"] {
        let mut pos = 0usize;
        while let Some(rel) = lower[pos..].find(kw) {
            let after_kw = pos + rel + kw.len();
            let rest = &css[after_kw..];
            let ws = rest.len() - rest.trim_start().len();
            let name_start = after_kw + ws;
            let name_end = css[name_start..]
                .find(|c: char| c.is_ascii_whitespace() || c == '{')
                .map(|o| name_start + o)
                .unwrap_or(name_start);
            let kf_name = css[name_start..name_end]
                .trim()
                .trim_matches('"')
                .trim_matches('\'');
            let Some(block) = extract_braced_block(css, name_end) else {
                break;
            };
            let block_end = (block.as_ptr() as usize - css.as_ptr() as usize) + block.len();
            pos = block_end;
            if kf_name != anim_name {
                continue;
            }
            let inner = &block[1..block.len().saturating_sub(1)];
            for stop_rule in parse_css_rules_spanned(inner, 0) {
                for d in &stop_rule.decls {
                    if d.prop_lower == prop
                        && !d.value_raw.eq_ignore_ascii_case("none")
                        && !is_all_zero_box_shadow(&d.value_raw)
                        && decl_has_unresolved_or_chromatic_glow(prop, &d.value_raw, dark_page)
                    {
                        return true;
                    }
                    if matches!(d.prop_lower.as_str(), "filter" | "-webkit-filter")
                        && filter_decl_has_glow_drop_shadow(&d.value_raw, dark_page)
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Returns `true` if `rule` triggers a CSS `@keyframes` animation that paints a chromatic glow
/// (or `var(...)` shadow) via `prop` (`box-shadow` / `text-shadow`) or `filter: drop-shadow(...)`.
fn rule_animates_glow_in_keyframes(rule: &CssRuleSpan, prop: &str, ctx: &CssRewriteCtx<'_>) -> bool {
    let names = extract_rule_animation_names(rule);
    if names.is_empty() {
        return false;
    }
    for name in &names {
        if keyframes_in_css_animates_glow(ctx.full_css, name, prop, ctx.dark_page) {
            return true;
        }
        if ctx
            .extra_sources
            .iter()
            .any(|src| keyframes_in_css_animates_glow(src, name, prop, ctx.dark_page))
        {
            return true;
        }
    }
    false
}

/// All-or-none guard for sibling `dark-glow` state/variant series (#31 `codecanary.org`,
/// R8 #16 `soc-workflows-ai-cyb-tstb.bolt.host`, REN-2876 R1 #5 `bengoEOZZ/portfolio`):
/// if `.uniq-pct` and `.uniq-pct.warn` had their `text-shadow` removed while sibling
/// state rules `.uniq-pct.mid` / `.uniq-pct.ok` kept theirs, OR if `.hp-btn-primary`
/// had its glow removed while `.hp-btn-primary:hover` kept its chromatic glow (directly
/// or via an `animation` referencing a `@keyframes` glow), revert the whole series so
/// states never render inconsistently.
fn revert_partial_dark_glow_state_series(
    rules: &[CssRuleSpan],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    if edits.is_empty() {
        return;
    }
    let rule_prop_edited = |r: &CssRuleSpan, prop: &str, edits: &[SpanEdit]| {
        edits.iter().any(|e| {
            e.rule == "dark-glow"
                && ((e.start <= r.rule_start && e.end >= r.rule_end)
                    || r.decls.iter().any(|d| {
                        d.prop_lower == prop
                            && ((e.start <= d.full_start && e.end >= d.full_end)
                                || (e.start >= d.full_start && e.end <= d.full_end))
                    }))
        })
    };

    // Repeat until fixed point so rolling back a shared comma-separated rule (e.g. `.a, .b`)
    // also rolls back sibling state rules in other families sharing that rule (e.g. `.b:hover`).
    let mut logged: HashSet<usize> = HashSet::new();
    loop {
        if edits.is_empty() {
            break;
        }
        // Collect `(family_key, prop_lower)` pairs touched by remaining `dark-glow` edits.
        let rule_family_keys = |selector: &str| -> Vec<String> {
            let mut keys = extract_state_family_keys(selector);
            if let Some(g) = ctx.standalone_guard {
                if !g.cotoggled_class_groups.is_empty() {
                    let anchors = impeccable_detect::css_graph::extract_single_selector_anchors(selector);
                    for (g_idx, group) in g.cotoggled_class_groups.iter().enumerate() {
                        if anchors.iter().any(|a| group.iter().any(|m| m == a)) {
                            let k = format!("cotoggle:{g_idx}");
                            if !keys.contains(&k) {
                                keys.push(k);
                            }
                        }
                    }
                }
            }
            keys
        };
        let mut touched_families: HashSet<(String, &'static str)> = HashSet::new();
        for rule in rules {
            let keys = rule_family_keys(&rule.selector);
            if keys.is_empty() {
                continue;
            }
            for prop in ["box-shadow", "text-shadow"] {
                let rule_has_prop = rule.decls.iter().any(|d| d.prop_lower == prop);
                if !rule_has_prop {
                    continue;
                }
                if rule_prop_edited(rule, prop, edits) {
                    for key in &keys {
                        touched_families.insert((key.clone(), prop));
                    }
                }
            }
        }
        if touched_families.is_empty() {
            break;
        }

        let mut rules_to_revert: Vec<(usize, usize, String, &'static str)> = Vec::new();
        for (key, prop) in touched_families {
            let is_full_key = key.starts_with("full:") || key.starts_with("cotoggle:");
            let mut animated_state_glow = false;
            let family: Vec<&CssRuleSpan> = rules
                .iter()
                .filter(|r| {
                    let keys = rule_family_keys(&r.selector);
                    if !keys.iter().any(|k| k == &key) {
                        return false;
                    }
                    let trimmed_sel = r.selector.trim();
                    let is_state_pseudo = strip_all_state_pseudos(trimmed_sel) != trimmed_sel;
                    let edited_by_dark_glow = rule_prop_edited(r, prop, edits);
                    let has_direct_shadow = r.decls.iter().any(|d| {
                        if d.prop_lower != prop
                            || d.value_raw.eq_ignore_ascii_case("none")
                            || is_all_zero_box_shadow(&d.value_raw)
                        {
                            return false;
                        }
                        // For interactive state pseudos (`:hover`, `:focus`, `:active`) or
                        // full-selector base/vendor-twin siblings that were not edited, only
                        // join the all-or-none series if the unedited rule itself carries a
                        // chromatic glow (or `var(...)` shadow) rather than a neutral drop shadow.
                        if (is_state_pseudo || is_full_key) && !edited_by_dark_glow {
                            decl_has_unresolved_or_chromatic_glow(prop, &d.value_raw, ctx.dark_page)
                        } else {
                            true
                        }
                    });
                    if has_direct_shadow {
                        return true;
                    }
                    if !edited_by_dark_glow && rule_animates_glow_in_keyframes(r, prop, ctx) {
                        animated_state_glow = true;
                        return true;
                    }
                    false
                })
                .collect();
            // Cross-file sibling state check for standalone CSS (REN-2876): if another
            // stylesheet in `ctx.stylesheet_rules` defines a sibling state/variant rule
            // sharing `stem` that keeps a glow, `var(...)` shadow, or `@keyframes` glow,
            // revert this family too.
            let external_sibling_keeps_glow = ctx.standalone_guard.is_some()
                && ctx.stylesheet_rules.iter().any(|other| {
                    if rule_matches_in_slice(other, rules) {
                        return false;
                    }
                    if !rule_family_keys(&other.selector)
                        .iter()
                        .any(|s| s == &key)
                    {
                        return false;
                    }
                    let is_state_pseudo =
                        strip_all_state_pseudos(other.selector.trim()) != other.selector.trim();
                    let direct_keep = other.decls.iter().any(|d| {
                        if d.prop_lower != prop
                            || d.value_raw.eq_ignore_ascii_case("none")
                            || is_all_zero_box_shadow(&d.value_raw)
                        {
                            return false;
                        }
                        if is_state_pseudo || is_full_key {
                            decl_has_unresolved_or_chromatic_glow(prop, &d.value_raw, ctx.dark_page)
                        } else {
                            true
                        }
                    });
                    if direct_keep {
                        return true;
                    }
                    if rule_animates_glow_in_keyframes(other, prop, ctx) {
                        animated_state_glow = true;
                        return true;
                    }
                    false
                });
            // Also revert if an edited rule itself runs a `@keyframes` animation painting a glow
            // (removing the static shadow while keeping an animated glow leaves the glow active).
            let self_animates_glow = family.iter().any(|r| {
                rule_prop_edited(r, prop, edits) && rule_animates_glow_in_keyframes(r, prop, ctx)
            });
            if self_animates_glow {
                animated_state_glow = true;
            }
            // Only a multi-variant series (at least 2 distinct selectors sharing `stem`, e.g. `.uniq-pct` + `.uniq-pct.mid` or `.hp-btn-primary` + `.hp-btn-primary:hover`), unless the edited rule itself runs a glow `@keyframes` or an external sibling keeps one.
            let distinct_sels: HashSet<&str> = family.iter().map(|r| r.selector.trim()).collect();
            if distinct_sels.len() < 2 && !self_animates_glow && !external_sibling_keeps_glow {
                continue;
            }
            let all_edited = !self_animates_glow
                && !external_sibling_keeps_glow
                && family.iter().all(|r| rule_prop_edited(r, prop, edits));
            if !all_edited {
                let reason = if animated_state_glow {
                    "partial state/variant glow series (paired @keyframes animation paints glow; remove all or none)"
                } else {
                    "partial state/variant glow series (sibling state rules keep theirs; remove all or none)"
                };
                for r in family {
                    rules_to_revert.push((r.rule_start, r.rule_end, r.selector.clone(), reason));
                }
            }
        }

        if rules_to_revert.is_empty() {
            break;
        }
        let before_len = edits.len();
        edits.retain(|e| {
            if e.rule != "dark-glow" {
                return true;
            }
            for (rs, re, sel, reason) in &rules_to_revert {
                if (e.start <= *rs && e.end >= *re) || (e.start >= *rs && e.end <= *re) {
                    if logged.insert(*rs) {
                        skipped.push(SkipRecord {
                            rule: "dark-glow".to_string(),
                            line: line_of_offset(ctx.file_source, *rs),
                            snippet: sel.clone(),
                            reason: (*reason).to_string(),
                        });
                    }
                    return false;
                }
            }
            true
        });
        if edits.len() == before_len {
            break;
        }
    }
}

/// Annotate each CSS `dark-glow` edit's detail with whether a paired base /
/// `:hover` (or `:focus`/`:active`) shadow rule exists and whether it was also
/// removed (R9 Diff #2 / #3 reviewer clarity).
fn annotate_dark_glow_pair_details(rules: &[CssRuleSpan], edits: &mut [SpanEdit]) {
    if edits.is_empty() {
        return;
    }
    let edited_rule_indices: HashSet<usize> = rules
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            edits.iter().any(|e| {
                e.rule == "dark-glow"
                    && ((e.start <= r.rule_start && e.end >= r.rule_end)
                        || (e.start >= r.rule_start && e.end <= r.rule_end))
            })
        })
        .map(|(i, _)| i)
        .collect();
    if edited_rule_indices.is_empty() {
        return;
    }
    let mut notes: HashMap<usize, String> = HashMap::new();
    for &idx in &edited_rule_indices {
        let r = &rules[idx];
        let sel = r.selector.trim();
        let base = strip_all_state_pseudos(sel);
        let is_state = base != sel;
        let family_keys = extract_state_family_keys(sel);
        let edited_props: HashSet<&str> = r
            .decls
            .iter()
            .filter(|d| {
                matches!(d.prop_lower.as_str(), "box-shadow" | "text-shadow")
                    && edits.iter().any(|e| {
                        e.rule == "dark-glow"
                            && ((e.start <= r.rule_start && e.end >= r.rule_end)
                                || (e.start <= d.full_start && e.end >= d.full_end)
                                || (e.start >= d.full_start && e.end <= d.full_end))
                    })
            })
            .map(|d| d.prop_lower.as_str())
            .collect();
        let mut removed_pairs: Vec<String> = Vec::new();
        let mut kept_pairs: Vec<String> = Vec::new();
        for (other_idx, other) in rules.iter().enumerate() {
            if other_idx == idx {
                continue;
            }
            let has_shadow = other.decls.iter().any(|d| {
                (edited_props.is_empty() || edited_props.contains(d.prop_lower.as_str()))
                    && matches!(d.prop_lower.as_str(), "box-shadow" | "text-shadow")
                    && !d.value_raw.eq_ignore_ascii_case("none")
                    && !is_all_zero_box_shadow(&d.value_raw)
            });
            if !has_shadow {
                continue;
            }
            let o_sel = other.selector.trim();
            let o_base = strip_all_state_pseudos(o_sel);
            let o_is_state = o_base != o_sel;
            let exact_pair = if is_state {
                o_sel == base
            } else {
                o_base == base && o_sel != base
            };
            // Also match ancestor-state descendant pairs (`.briefcaseLabel` <-> `.briefcase:hover .briefcaseLabel`)
            // and vendor-twin pairs (`::-webkit-slider-thumb` <-> `::-moz-range-thumb`).
            let other_keys = extract_state_family_keys(o_sel);
            let stem_pair = !exact_pair
                && !family_keys.is_empty()
                && other_keys.iter().any(|ok| {
                    family_keys.contains(ok)
                        && (ok.starts_with("full:") || is_state != o_is_state)
                });
            if !exact_pair && !stem_pair {
                continue;
            }
            if edited_rule_indices.contains(&other_idx) {
                if !removed_pairs.contains(&o_sel.to_string()) {
                    removed_pairs.push(o_sel.to_string());
                }
            } else if !kept_pairs.contains(&o_sel.to_string()) {
                kept_pairs.push(o_sel.to_string());
            }
        }
        let note = if !removed_pairs.is_empty() {
            format!(" [paired {} glow also removed]", removed_pairs.join(", "))
        } else if !kept_pairs.is_empty() {
            format!(" [paired {} kept non-glow shadow]", kept_pairs.join(", "))
        } else {
            " [no paired base/:hover shadow rule]".to_string()
        };
        notes.insert(idx, note);
    }
    for e in edits.iter_mut() {
        if e.rule != "dark-glow" {
            continue;
        }
        for (&idx, note) in &notes {
            let r = &rules[idx];
            if (e.start <= r.rule_start && e.end >= r.rule_end)
                || (e.start >= r.rule_start && e.end <= r.rule_end)
            {
                if !e.detail.contains("[paired ") && !e.detail.contains("[no paired ") {
                    e.detail.push_str(note);
                }
                break;
            }
        }
    }
}

/// Remove modifier rules targeting a `::before`/`::after` pseudo-element whose
/// base rule (the sole `content:` provider) was deleted (#56, e.g.
/// `.AskAiButton_play__eJkPS .AskAiButton_label__4YyvX::after { animation: ... }`).
/// Deleting those modifier rules also lets `cleanup_orphan_keyframes` clean up
/// their now-unreferenced `@keyframes`.
fn cleanup_orphan_pseudo_modifiers(
    rules: &[CssRuleSpan],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
) {
    let mut deleted_pseudos: Vec<(String, String)> = Vec::new();
    for rule in rules {
        if !edit_covers_span(edits, rule.rule_start, rule.rule_end) {
            continue;
        }
        let Some(edit) = edits.iter().find(|e| {
            e.replacement.is_empty() && e.start <= rule.rule_start && e.end >= rule.rule_end
        }) else {
            continue;
        };
        for part in split_top_level_commas(&rule.selector) {
            let trimmed = part.trim();
            if trimmed.ends_with("::before")
                || trimmed.ends_with("::after")
                || trimmed.ends_with(":before")
                || trimmed.ends_with(":after")
            {
                if !deleted_pseudos.iter().any(|(s, _)| s == trimmed) {
                    deleted_pseudos.push((trimmed.to_string(), edit.rule.clone()));
                }
            }
        }
    }
    if deleted_pseudos.is_empty() {
        return;
    }

    // Keep only deleted pseudo-elements that have NO remaining rule providing `content:`.
    deleted_pseudos.retain(|(pseudo_sel, _)| {
        !rules.iter().any(|r| {
            !edit_covers_span(edits, r.rule_start, r.rule_end)
                && split_top_level_commas(&r.selector).iter().any(|p| {
                    let pt = p.trim();
                    pt == pseudo_sel.as_str()
                        || pt.strip_suffix(pseudo_sel.as_str()).is_some_and(|pre| {
                            pre.chars()
                                .last()
                                .is_some_and(|c| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~'))
                        })
                })
                && r.decls.iter().any(|d| d.prop_lower == "content")
        })
    });
    if deleted_pseudos.is_empty() {
        return;
    }

    let mut extra = Vec::new();
    for rule in rules {
        if edit_covers_span(edits, rule.rule_start, rule.rule_end) {
            continue;
        }
        if rule.decls.iter().any(|d| d.prop_lower == "content") {
            continue;
        }
        let parts = split_top_level_commas(&rule.selector);
        if parts.is_empty() {
            continue;
        }
        // Match comma-separated modifier rules (e.g. `@media (...) { .a::before, .a::after { ... } }`)
        // whenever EVERY comma-part targets a deleted pseudo-element, even across distinct entries.
        let mut matched_rule_id: Option<&str> = None;
        let mut matched_pseudos: Vec<&str> = Vec::new();
        let all_parts_deleted = parts.iter().all(|p| {
            let pt = p.trim();
            if let Some((pseudo_sel, rid)) = deleted_pseudos.iter().find(|(pseudo_sel, _)| {
                pt == pseudo_sel.as_str()
                    || pt.strip_suffix(pseudo_sel.as_str()).is_some_and(|pre| {
                        pre.chars()
                            .last()
                            .is_some_and(|c| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~'))
                    })
            }) {
                if matched_rule_id.is_none() {
                    matched_rule_id = Some(rid.as_str());
                }
                if !matched_pseudos.contains(&pseudo_sel.as_str()) {
                    matched_pseudos.push(pseudo_sel.as_str());
                }
                true
            } else {
                false
            }
        });
        if all_parts_deleted {
            if let Some(rule_id) = matched_rule_id {
                let (start, end) =
                    expand_css_rule_deletion(ctx.file_source, rule.rule_start, rule.rule_end);
                extra.push(SpanEdit {
                    start,
                    end,
                    replacement: String::new(),
                    rule: rule_id.to_string(),
                    line: line_of_offset(ctx.file_source, rule.rule_start),
                    action: "remove-orphan-pseudo-rule".to_string(),
                    detail: format!(
                        "remove orphaned pseudo-element modifier rule `{}` (`{}` removed)",
                        rule.selector,
                        matched_pseudos.join(", ")
                    ),
                });
            }
        }
    }
    edits.extend(extra);
}

fn is_tw_gradient_prop(prop_lower: &str) -> bool {
    matches!(
        prop_lower,
        "--tw-gradient-from"
            | "--tw-gradient-via"
            | "--tw-gradient-to"
            | "--tw-gradient-stops"
            | "--tw-gradient-position"
            | "--tw-gradient-from-position"
            | "--tw-gradient-via-position"
            | "--tw-gradient-to-position"
    )
}

/// Returns `true` if any element matched by `consumer_selector` is either an element
/// matched by `owner_selector` or a descendant of one (so CSS custom properties defined
/// on `owner_selector` can inherit into `consumer_selector`). Conservatively returns
/// `true` when `docs` is empty or either selector cannot be parsed statically.
fn selector_can_inherit_from_owner(
    consumer_selector: &str,
    owner_selector: &str,
    docs: &[&StaticDocument],
) -> bool {
    if docs.is_empty() {
        return true;
    }
    let collect_ids = |doc: &StaticDocument, sel: &str| {
        let mut ids = HashSet::new();
        for part in split_top_level_commas(sel) {
            let base = without_state_pseudos(part.trim());
            let base = PSEUDO_EL_RE.replace_all(&base, "");
            let base = base.trim();
            if base.is_empty() {
                return None;
            }
            let matched = doc.select_ids_quiet(base)?;
            ids.extend(matched);
        }
        Some(ids)
    };
    for doc in docs {
        let Some(owner_ids) = collect_ids(doc, owner_selector) else {
            return true;
        };
        if owner_ids.is_empty() {
            continue;
        }
        let Some(consumer_ids) = collect_ids(doc, consumer_selector) else {
            return true;
        };
        for cid in consumer_ids {
            if owner_ids.contains(&cid) {
                return true;
            }
            let mut cur = doc.element(cid).and_then(|el| el.parent_element());
            while let Some(anc) = cur {
                if owner_ids.contains(&anc.id()) {
                    return true;
                }
                cur = anc.parent_element();
            }
        }
    }
    false
}

fn tw_gradient_prop_still_referenced(
    var_name: &str,
    owner_rule: &CssRuleSpan,
    rules: &[CssRuleSpan],
    ctx: &CssRewriteCtx<'_>,
    edits: &[SpanEdit],
) -> bool {
    let check_var = |needle: &str| -> bool {
        // 1. Referenced by a surviving non-gradient-var declaration on the same rule.
        let used_in_owner = owner_rule.decls.iter().any(|d| {
            d.prop_lower != needle
                && !is_tw_gradient_prop(&d.prop_lower)
                && !(matches!(d.prop_lower.as_str(), "background" | "background-image")
                    && d.value_raw.to_ascii_lowercase().contains("gradient("))
                && !edit_covers_span(edits, d.full_start, d.full_end)
                && count_ident_occurrences(&d.value_raw, needle) > 0
        });
        if used_in_owner {
            return true;
        }
        // 2. Referenced by any other surviving rule in the current stylesheet slice
        // whose matched elements can actually inherit custom properties from `owner_rule`.
        let used_in_rules = rules.iter().any(|other| {
            if other.rule_start == owner_rule.rule_start
                || edit_covers_span(edits, other.rule_start, other.rule_end)
            {
                return false;
            }
            let refs_var = other.decls.iter().any(|d| {
                d.prop_lower != needle
                    && !edit_covers_span(edits, d.full_start, d.full_end)
                    && count_ident_occurrences(&d.value_raw, needle) > 0
            });
            refs_var && selector_can_inherit_from_owner(&other.selector, &owner_rule.selector, ctx.docs)
        });
        if used_in_rules {
            return true;
        }
        // 3. Referenced by any external stylesheet rule in `ctx.stylesheet_rules`
        // whose matched elements can inherit from `owner_rule`.
        let used_external = ctx.stylesheet_rules.iter().any(|other| {
            if rule_matches_in_slice(other, rules)
                || rule_matches_in_slice(other, std::slice::from_ref(owner_rule))
            {
                return false;
            }
            let refs_var = other.decls.iter().any(|d| {
                d.prop_lower != needle && count_ident_occurrences(&d.value_raw, needle) > 0
            });
            refs_var && selector_can_inherit_from_owner(&other.selector, &owner_rule.selector, ctx.docs)
        });
        if used_external {
            return true;
        }
        // 4. Referenced by an inline `style` on an element matched by `owner_rule`
        // or any descendant of one.
        ctx.docs.iter().any(|doc| {
            let mut owner_ids = HashSet::new();
            for part in split_top_level_commas(&owner_rule.selector) {
                let base = without_state_pseudos(part.trim());
                let base = PSEUDO_EL_RE.replace_all(&base, "");
                let base = base.trim();
                if base.is_empty() {
                    return true;
                }
                let Some(matched) = doc.select_ids_quiet(base) else {
                    return true;
                };
                owner_ids.extend(matched);
            }
            if owner_ids.is_empty() {
                return false;
            }
            doc.query_selector_all("[style]").iter().any(|el| {
                if !el
                    .get_attribute("style")
                    .is_some_and(|s| count_ident_occurrences(s, needle) > 0)
                {
                    return false;
                }
                if owner_ids.contains(&el.id()) {
                    return true;
                }
                let mut cur = el.parent_element();
                while let Some(anc) = cur {
                    if owner_ids.contains(&anc.id()) {
                        return true;
                    }
                    cur = anc.parent_element();
                }
                false
            })
        })
    };

    if check_var(var_name) {
        return true;
    }
    // If a surviving consumer inheriting from `owner_rule` still reads `--tw-gradient-stops`
    // (which transitively expands `--tw-gradient-from`/`via`/`to`), preserve those stops too.
    if var_name != "--tw-gradient-stops" && check_var("--tw-gradient-stops") {
        return true;
    }
    false
}

/// Remove orphaned Tailwind `--tw-gradient-*` declarations on sibling CSS rules
/// sharing the exact same selector whose gradient `background-image` was removed
/// (R8 #27 `vantage.neuron.com`: `.text-gradient { --tw-gradient-position: to right; }`).
fn cleanup_orphan_tw_gradient_sibling_rules(
    rules: &[CssRuleSpan],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
) {
    let mut grad_removed_selectors: HashSet<&str> = HashSet::new();
    for rule in rules {
        let removed_grad = rule.decls.iter().any(|d| {
            matches!(d.prop_lower.as_str(), "background" | "background-image")
                && d.value_raw.to_ascii_lowercase().contains("gradient(")
                && edits.iter().any(|e| {
                    e.rule == "gradient-text"
                        && e.start <= d.full_start
                        && e.end >= d.full_end
                })
        });
        if removed_grad {
            grad_removed_selectors.insert(rule.selector.trim());
        }
    }
    if grad_removed_selectors.is_empty() {
        return;
    }

    // Never clean sibling `--tw-gradient-*` if another rule on the exact same selector
    // still keeps an unedited `background`/`background-image` gradient.
    for rule in rules {
        let sel = rule.selector.trim();
        if !grad_removed_selectors.contains(sel) {
            continue;
        }
        let keeps_grad = rule.decls.iter().any(|d| {
            matches!(d.prop_lower.as_str(), "background" | "background-image")
                && d.value_raw.to_ascii_lowercase().contains("gradient(")
                && !edits
                    .iter()
                    .any(|e| e.start <= d.full_start && e.end >= d.full_end)
        });
        if keeps_grad {
            grad_removed_selectors.remove(sel);
        }
    }
    if grad_removed_selectors.is_empty() {
        return;
    }

    for rule in rules {
        let sel = rule.selector.trim();
        if !grad_removed_selectors.contains(sel)
            || edit_covers_span(edits, rule.rule_start, rule.rule_end)
        {
            continue;
        }
        let mut rule_edits = Vec::new();
        for d in &rule.decls {
            if is_tw_gradient_prop(&d.prop_lower)
                && !edits
                    .iter()
                    .any(|e| e.start <= d.full_start && e.end >= d.full_end)
                && !tw_gradient_prop_still_referenced(&d.prop_lower, rule, rules, ctx, edits)
            {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "gradient-text",
                    "remove-orphan-custom-prop",
                    format!(
                        "remove orphaned `{}` paired with removed text gradient on {}",
                        d.prop_lower, rule.selector
                    ),
                    &mut rule_edits,
                );
            }
        }
        if !rule_edits.is_empty() {
            collapse_dead_css_rule(rule, &[], ctx.file_source, rule_edits, edits);
        }
    }
}

/// Strip `<script>...</script>` blocks from HTML so JS flight payloads (e.g. Next.js
/// `__next_f`) don't falsely look like live CSS identifier or custom-property references.
pub fn strip_script_blocks(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("<script") {
        let start = pos + rel;
        out.push_str(&html[pos..start]);
        if let Some(end_rel) = lower[start..].find("</script>") {
            pos = start + end_rel + "</script>".len();
        } else {
            pos = html.len();
            break;
        }
    }
    if pos < html.len() {
        out.push_str(&html[pos..]);
    }
    out
}

/// Count whole CSS identifier occurrences of `ident` in `haystack` so e.g.
/// `qr-drift` NEVER falsely matches `qr-drift2`.
pub fn count_ident_occurrences(haystack: &str, ident: &str) -> usize {
    if ident.is_empty() {
        return 0;
    }
    let ident_has_underscore = ident.contains('_');
    let is_ident_char = |b: u8| -> bool {
        b.is_ascii_alphanumeric() || b == b'-' || (ident_has_underscore && b == b'_')
    };
    let bytes = haystack.as_bytes();
    let mut count = 0usize;
    let mut pos = 0usize;
    while let Some(rel) = haystack[pos..].find(ident) {
        let start = pos + rel;
        let end = start + ident.len();
        let left_ok = start == 0 || !is_ident_char(bytes[start - 1]);
        let right_ok = end == bytes.len() || !is_ident_char(bytes[end]);
        if left_ok && right_ok {
            count += 1;
        }
        pos = start + 1;
    }
    count
}

fn edit_covers_span(edits: &[SpanEdit], start: usize, end: usize) -> bool {
    edits
        .iter()
        .any(|e| e.replacement.is_empty() && e.start <= start && e.end >= end)
}

fn is_all_zero_box_shadow(val: &str) -> bool {
    let trimmed = val.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return false;
    }
    let layers = split_top_level_commas(trimmed);
    if layers.is_empty() {
        return false;
    }
    for layer in layers {
        let mut lengths: Vec<f64> = Vec::new();
        let bytes = layer.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let s = i;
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
            let tok = &layer[s..i];
            if tok == "0" {
                lengths.push(0.0);
            } else if let Some(px) = css_length_to_px(tok) {
                lengths.push(px);
            }
        }
        if lengths.len() < 2 || lengths.iter().any(|&v| v.abs() > 0.01) {
            return false;
        }
    }
    true
}

/// Remove `box-shadow: 0 0 0 0 rgba(...)` left on the base rule when a `:hover`
/// / `:active` glow transition shadow was removed and no other state rule keeps one.
fn cleanup_zero_hover_shadows(
    rules: &[CssRuleSpan],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
) {
    let mut cleared_bases: HashSet<String> = HashSet::new();
    for rule in rules {
        let base = without_state_pseudos(&rule.selector).trim().to_string();
        if base.is_empty() || base == rule.selector.trim() {
            continue;
        }
        let deleted_shadow = rule.decls.iter().any(|d| {
            d.prop_lower == "box-shadow" && edit_covers_span(edits, d.full_start, d.full_end)
        });
        if deleted_shadow {
            for part in split_top_level_commas(&base) {
                let p = part.trim();
                if !p.is_empty() {
                    cleared_bases.insert(p.to_string());
                }
            }
        }
    }
    if cleared_bases.is_empty() {
        return;
    }

    // Don't remove base transition seed if ANY other state rule for `base` still keeps a `box-shadow`.
    for rule in rules {
        let base = without_state_pseudos(&rule.selector).trim().to_string();
        if base == rule.selector.trim() {
            continue;
        }
        let keeps_shadow = rule.decls.iter().any(|d| {
            d.prop_lower == "box-shadow"
                && !d.value_raw.eq_ignore_ascii_case("none")
                && !edit_covers_span(edits, d.full_start, d.full_end)
        });
        if keeps_shadow {
            for part in split_top_level_commas(&base) {
                cleared_bases.remove(part.trim());
            }
        }
    }

    let mut extra = Vec::new();
    for rule in rules {
        let sel = rule.selector.trim();
        if !cleared_bases.contains(sel) || edit_covers_span(edits, rule.rule_start, rule.rule_end) {
            continue;
        }
        let mut local = Vec::new();
        for d in &rule.decls {
            if d.prop_lower == "box-shadow"
                && is_all_zero_box_shadow(&d.value_raw)
                && !edit_covers_span(edits, d.full_start, d.full_end)
            {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "dark-glow",
                    "remove-zero-hover-shadow",
                    format!("remove dead zero `box-shadow` transition base on {sel}"),
                    &mut local,
                );
            }
        }
        if !local.is_empty() {
            collapse_dead_css_rule(rule, &[], ctx.file_source, local, &mut extra);
        }
    }
    edits.extend(extra);
}


/// Remove `animation-delay` (and other orphan `animation-*` longhands/rules)
/// targeting selectors whose `animation` / `animation-name` was deleted.
fn cleanup_orphan_animation_delays(
    rules: &[CssRuleSpan],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
) {
    let mut anim_removed_sels: Vec<(String, String)> = Vec::new();
    for rule in rules {
        let removed_anim_edit = edits.iter().find(|e| {
            e.replacement.is_empty()
                && rule.decls.iter().any(|d| {
                    matches!(d.prop_lower.as_str(), "animation" | "animation-name")
                        && e.start <= d.full_start
                        && e.end >= d.full_end
                })
        });
        if let Some(e) = removed_anim_edit {
            for part in split_top_level_commas(&rule.selector) {
                let p = part.trim();
                if !p.is_empty() {
                    anim_removed_sels.push((p.to_string(), e.rule.clone()));
                }
            }
        }
    }
    if anim_removed_sels.is_empty() {
        return;
    }

    // Filter out selectors that still have a non-deleted `animation` / `animation-name` elsewhere.
    anim_removed_sels.retain(|(sel, _)| {
        !rules.iter().any(|r| {
            split_top_level_commas(&r.selector)
                .iter()
                .any(|p| p.trim() == sel.as_str())
                && r.decls.iter().any(|d| {
                    matches!(d.prop_lower.as_str(), "animation" | "animation-name")
                        && !d.value_raw.eq_ignore_ascii_case("none")
                        && !edit_covers_span(edits, d.full_start, d.full_end)
                })
        })
    });
    if anim_removed_sels.is_empty() {
        return;
    }

    let selector_targets = |other_part: &str, base_sel: &str| -> bool {
        if other_part == base_sel {
            return true;
        }
        // e.g. `.studio-report-strategy:nth-child(2) .studio-report-strategy__start-label`
        // ends with ` .studio-report-strategy__start-label` or `> .foo`
        if let Some(prefix) = other_part.strip_suffix(base_sel) {
            if prefix
                .chars()
                .last()
                .is_some_and(|c| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~'))
            {
                return true;
            }
        }
        // e.g. `.foo:nth-child(2)` when `base_sel == ".foo"`
        if let Some(rest) = other_part.strip_prefix(base_sel) {
            if rest.starts_with(':') {
                return true;
            }
        }
        false
    };

    let mut extra = Vec::new();
    for rule in rules {
        if edit_covers_span(edits, rule.rule_start, rule.rule_end) {
            continue;
        }
        let has_own_anim = rule.decls.iter().any(|d| {
            matches!(d.prop_lower.as_str(), "animation" | "animation-name")
                && !edit_covers_span(edits, d.full_start, d.full_end)
        });
        if has_own_anim {
            continue;
        }
        let parts = split_top_level_commas(&rule.selector);
        let matched_rule_id = anim_removed_sels.iter().find_map(|(base_sel, rid)| {
            if !parts.is_empty() && parts.iter().all(|p| selector_targets(p.trim(), base_sel)) {
                Some(rid.as_str())
            } else {
                None
            }
        });
        let Some(rule_id) = matched_rule_id else {
            continue;
        };
        let mut local = Vec::new();
        for d in &rule.decls {
            if matches!(
                d.prop_lower.as_str(),
                "animation-delay"
                    | "animation-duration"
                    | "animation-timing-function"
                    | "animation-iteration-count"
                    | "animation-direction"
                    | "animation-fill-mode"
            ) && !edit_covers_span(edits, d.full_start, d.full_end)
            {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    rule_id,
                    "remove-orphan-animation-delay",
                    format!("remove dead `{}` on {} (animation removed)", d.prop_lower, rule.selector),
                    &mut local,
                );
            }
        }
        if !local.is_empty() {
            collapse_dead_css_rule(rule, &[], ctx.file_source, local, &mut extra);
        }
    }
    edits.extend(extra);
}


/// Collect `var(--name...)` custom property names from a CSS snippet.
fn extract_var_refs(snippet: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = snippet[pos..].find("var(") {
        let start = pos + rel + "var(".len();
        let rest = snippet[start..].trim_start();
        if rest.starts_with("--") {
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                .unwrap_or(rest.len());
            let name = &rest[..end];
            if name.len() > 2 && !out.iter().any(|x| x == name) {
                out.push(name.to_string());
            }
        }
        pos = start;
    }
    out
}

fn rule_matches_in_slice(other: &CssRuleSpan, rules: &[CssRuleSpan]) -> bool {
    let o_sel = other.selector.trim();
    rules.iter().any(|r| {
        r.selector.trim() == o_sel
            && r.decls.len() == other.decls.len()
            && r.decls
                .iter()
                .zip(other.decls.iter())
                .all(|(a, b)| a.prop_lower == b.prop_lower && a.value_raw == b.value_raw)
    })
}

/// Remove CSS custom-property definitions (`--foo: ...;`) that became completely
/// unreferenced after our edits deleted their sole `var(--foo)` consumer (#6, #23).
/// Handles both:
/// - Rule-local custom properties defined on the exact same rule whose `var(--foo)`
///   consumer was deleted (even if an unrelated sibling layout class defines its own `--foo`).
/// - Stylesheet-global custom properties whose sole `var(--foo)` reference anywhere
///   in CSS/HTML was deleted.
fn cleanup_orphan_custom_props(
    rules: &[CssRuleSpan],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
) {
    if edits.is_empty() {
        return;
    }

    let mut extra = Vec::new();

    // Pass A: Rule-local orphan custom properties (#23):
    // When rule `R` defines `--foo: ...;` AND a deleted declaration inside the SAME rule `R`
    // consumed `var(--foo)`, delete `--foo` if neither `R`'s remaining declarations nor any
    // descendant/pseudo/state rule of `R` still references `--foo`.
    for rule in rules {
        if edit_covers_span(edits, rule.rule_start, rule.rule_end) {
            continue;
        }
        let mut local_deleted_vars: Vec<(String, String)> = Vec::new();
        for d in &rule.decls {
            if let Some(e) = edits.iter().find(|e| {
                e.replacement.is_empty() && e.start <= d.full_start && e.end >= d.full_end
            }) {
                let removed = &ctx.file_source[d.full_start..d.full_end];
                for vn in extract_var_refs(removed) {
                    if !local_deleted_vars.iter().any(|(x, _)| x == &vn) {
                        local_deleted_vars.push((vn, e.rule.clone()));
                    }
                }
            }
        }
        if local_deleted_vars.is_empty() {
            continue;
        }
        let sel_trim = rule.selector.trim();
        for (var_name, rule_id) in local_deleted_vars {
            let local_defs: Vec<&CssDeclSpan> = rule
                .decls
                .iter()
                .filter(|d| {
                    d.prop_lower == var_name && !edit_covers_span(edits, d.full_start, d.full_end)
                })
                .collect();
            if local_defs.is_empty() {
                continue;
            }
            // Still referenced by another non-deleted declaration on the same rule?
            let still_used_in_rule = rule.decls.iter().any(|d| {
                d.prop_lower != var_name
                    && !edit_covers_span(edits, d.full_start, d.full_end)
                    && count_ident_occurrences(&d.value_raw, &var_name) > 0
            });
            if still_used_in_rule {
                continue;
            }
            // Still referenced by ANY non-deleted declaration in the same stylesheet or
            // any linked/cascaded stylesheet in the stylesheet set (#47)?
            let still_used_in_rules = rules.iter().any(|other| {
                if other.rule_start == rule.rule_start
                    || edit_covers_span(edits, other.rule_start, other.rule_end)
                {
                    return false;
                }
                other.decls.iter().any(|d| {
                    d.prop_lower != var_name
                        && !edit_covers_span(edits, d.full_start, d.full_end)
                        && count_ident_occurrences(&d.value_raw, &var_name) > 0
                })
            });
            if still_used_in_rules {
                continue;
            }
            // Also check external stylesheets (`ctx.stylesheet_rules` when rewriting `<style>`
            // inside HTML) and referencing HTML sources (`ctx.extra_sources`).
            let still_used_external = ctx.stylesheet_rules.iter().any(|other| {
                if rule_matches_in_slice(other, rules) {
                    return false;
                }
                other.decls.iter().any(|d| {
                    d.prop_lower != var_name && count_ident_occurrences(&d.value_raw, &var_name) > 0
                })
            }) || ctx
                .extra_sources
                .iter()
                .any(|s| count_ident_occurrences(s, &var_name) > 0);
            if still_used_external {
                continue;
            }
            // Still referenced in any inline `style` anywhere in the page DOM?
            let used_inline = ctx.docs.iter().any(|doc| {
                doc.query_selector_all("[style]").iter().any(|el| {
                    el.get_attribute("style")
                        .is_some_and(|s| count_ident_occurrences(s, &var_name) > 0)
                })
            });
            if used_inline {
                continue;
            }
            for d in local_defs {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    &rule_id,
                    "remove-orphan-custom-prop",
                    format!("remove unreferenced local custom property `{var_name}` on {sel_trim}"),
                    &mut extra,
                );
            }
        }
    }
    edits.extend(extra);

    // Pass B: Stylesheet-global orphan custom properties (#6).
    let mut candidates: Vec<(String, String)> = Vec::new();
    for e in edits.iter() {
        if e.start < e.end && e.end <= ctx.file_source.len() && e.replacement.is_empty() {
            let removed = &ctx.file_source[e.start..e.end];
            for var_name in extract_var_refs(removed) {
                if !candidates.iter().any(|(v, _)| v == &var_name) {
                    candidates.push((var_name, e.rule.clone()));
                }
            }
        }
    }
    if candidates.is_empty() {
        return;
    }

    let (tentative_raw, _) = crate::edit::apply_span_edits(ctx.file_source, edits.clone());
    let tentative = if tentative_raw.contains("<script") || tentative_raw.contains("<SCRIPT") {
        strip_script_blocks(&tentative_raw)
    } else {
        tentative_raw
    };
    let mut global_extra = Vec::new();
    for (var_name, rule_id) in candidates {
        let mut def_decls: Vec<(&CssRuleSpan, &CssDeclSpan)> = Vec::new();
        for rule in rules {
            if edit_covers_span(edits, rule.rule_start, rule.rule_end) {
                continue;
            }
            for d in &rule.decls {
                if d.prop_lower == var_name && !edit_covers_span(edits, d.full_start, d.full_end) {
                    def_decls.push((rule, d));
                }
            }
        }
        if def_decls.is_empty() {
            continue;
        }
        let extra_refs: usize = ctx
            .extra_sources
            .iter()
            .map(|s| count_ident_occurrences(s, &var_name))
            .sum();
        let external_sheet_ref = ctx.stylesheet_rules.iter().any(|other| {
            !rule_matches_in_slice(other, rules)
                && other.decls.iter().any(|d| {
                    d.prop_lower != var_name && count_ident_occurrences(&d.value_raw, &var_name) > 0
                })
        });
        let any_live_decl_ref = rules.iter().any(|r| {
            !edit_covers_span(edits, r.rule_start, r.rule_end)
                && r.decls.iter().any(|d| {
                    d.prop_lower != var_name
                        && !edit_covers_span(edits, d.full_start, d.full_end)
                        && count_ident_occurrences(&d.value_raw, &var_name) > 0
                })
        });
        if extra_refs > 0 || external_sheet_ref || any_live_decl_ref {
            continue;
        }
        let total_in_tentative = count_ident_occurrences(&tentative, &var_name);
        if total_in_tentative <= def_decls.len() {
            for (rule, d) in def_decls {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    &rule_id,
                    "remove-orphan-custom-prop",
                    format!("remove unreferenced custom property `{var_name}` on {}", rule.selector),
                    &mut global_extra,
                );
            }
        }
    }
    edits.extend(global_extra);
}

/// Remove `@media` / `@supports` / `@container` wrapper blocks that became
/// completely empty after our edits deleted every rule inside them (#15).
pub fn cleanup_empty_at_rules(
    source: &str,
    css_ranges: &[(usize, usize)],
    edits: &mut Vec<SpanEdit>,
) {
    if edits.is_empty() || css_ranges.is_empty() {
        return;
    }
    let at_keywords = ["@media", "@supports", "@container"];
    for &(r_start, r_end) in css_ranges {
        if r_start >= r_end || r_end > source.len() {
            continue;
        }
        let slice = &source[r_start..r_end];
        let lower = slice.to_ascii_lowercase();
        let mut pos = 0usize;
        while pos < slice.len() {
            let next_kw = at_keywords
                .iter()
                .filter_map(|kw| lower[pos..].find(kw).map(|rel| (pos + rel, *kw)))
                .min_by_key(|&(idx, _)| idx);
            let Some((kw_rel, kw)) = next_kw else {
                break;
            };
            let Some(block) = extract_braced_block(slice, kw_rel + kw.len()) else {
                pos = kw_rel + kw.len();
                continue;
            };
            let open_rel = block.as_ptr() as usize - slice.as_ptr() as usize;
            let close_rel = open_rel + block.len();
            pos = close_rel;

            let abs_at_start = r_start + kw_rel;
            let abs_open = r_start + open_rel;
            let abs_close = r_start + close_rel;
            if edit_covers_span(edits, abs_at_start, abs_close) {
                continue;
            }

            // Only collapse `@media` blocks where our edits actually touched the inside.
            let inside_edits: Vec<SpanEdit> = edits
                .iter()
                .filter(|e| e.start >= abs_open + 1 && e.end <= abs_close - 1)
                .cloned()
                .collect();
            if inside_edits.is_empty() {
                continue;
            }
            // Apply just the edits inside `abs_open + 1 .. abs_close - 1` to check if body is empty.
            let inner_src = &source[abs_open + 1..abs_close - 1];
            let shifted: Vec<SpanEdit> = inside_edits
                .iter()
                .map(|e| SpanEdit {
                    start: e.start - (abs_open + 1),
                    end: e.end - (abs_open + 1),
                    ..e.clone()
                })
                .collect();
            let (inner_after, _) = crate::edit::apply_span_edits(inner_src, shifted);
            if inner_after.trim().is_empty() {
                let primary_rule = inside_edits[0].rule.clone();
                let header = source[abs_at_start..abs_open].trim();
                let (del_start, del_end) =
                    expand_whole_line_deletion(source, abs_at_start, abs_close);
                // Replace the inner edits with one clean deletion of the emptied `@media` block.
                edits.retain(|e| !(e.start >= abs_open + 1 && e.end <= abs_close - 1));
                edits.push(SpanEdit {
                    start: del_start,
                    end: del_end,
                    replacement: String::new(),
                    rule: primary_rule,
                    line: line_of_offset(source, abs_at_start),
                    action: "remove-empty-at-rule".to_string(),
                    detail: format!("remove emptied `{header} {{}}` block"),
                });
            }
        }
    }
}

/// Remove pure child z-index lift rules (`position: relative; z-index: 1;` with
/// no other declarations) left orphaned when a host's ONLY `::before`/`::after`
/// decorative overlay was deleted (#6), while preserving them if any other
/// pseudo-element or absolute overlay remains on the host (#43).
fn cleanup_orphan_z_lifts(
    rules: &[CssRuleSpan],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
) {
    let mut deleted_pseudo_hosts: Vec<(String, String)> = Vec::new();
    for rule in rules {
        if !edit_covers_span(edits, rule.rule_start, rule.rule_end) {
            continue;
        }
        let Some(edit) = edits
            .iter()
            .find(|e| e.replacement.is_empty() && e.start <= rule.rule_start && e.end >= rule.rule_end)
        else {
            continue;
        };
        for part in split_top_level_commas(&rule.selector) {
            let trimmed = part.trim();
            let host = trimmed
                .strip_suffix("::before")
                .or_else(|| trimmed.strip_suffix("::after"))
                .or_else(|| trimmed.strip_suffix(":before"))
                .or_else(|| trimmed.strip_suffix(":after"));
            if let Some(h) = host {
                let h = h.trim();
                if !h.is_empty() && !deleted_pseudo_hosts.iter().any(|(x, _)| x == h) {
                    deleted_pseudo_hosts.push((h.to_string(), edit.rule.clone()));
                }
            }
        }
    }
    if deleted_pseudo_hosts.is_empty() {
        return;
    }

    // Keep only hosts that have ZERO remaining `::before`/`::after` rules in `rules`
    // and ZERO remaining `position: absolute|fixed` decorative overlay children in DOM.
    deleted_pseudo_hosts.retain(|(host, _)| {
        let has_remaining_pseudo = rules.iter().any(|r| {
            !edit_covers_span(edits, r.rule_start, r.rule_end)
                && split_top_level_commas(&r.selector).iter().any(|p| {
                    let pt = p.trim();
                    pt.strip_suffix("::before")
                        .or_else(|| pt.strip_suffix("::after"))
                        .or_else(|| pt.strip_suffix(":before"))
                        .or_else(|| pt.strip_suffix(":after"))
                        .is_some_and(|h| h.trim() == host.as_str())
                })
        });
        if has_remaining_pseudo {
            return false;
        }
        let host_els = match_rule_elements(ctx.docs, host);
        let has_abs_child = host_els.iter().any(|el| {
            el.children().iter().any(|ch| {
                let pos = sv(ch.style(), "position").to_ascii_lowercase();
                pos == "absolute" || pos == "fixed"
            })
        });
        !has_abs_child
    });
    if deleted_pseudo_hosts.is_empty() {
        return;
    }

    let mut extra = Vec::new();
    for rule in rules {
        if edit_covers_span(edits, rule.rule_start, rule.rule_end) || rule.decls.is_empty() {
            continue;
        }
        // Rule must contain ONLY `position: relative` and a small `z-index` (1..=10).
        let mut has_pos_rel = false;
        let mut has_small_z = false;
        let mut all_lift_only = true;
        for d in &rule.decls {
            if d.prop_lower == "position" && d.value_raw.eq_ignore_ascii_case("relative") {
                has_pos_rel = true;
            } else if d.prop_lower == "z-index" {
                if let Ok(z) = d.value_raw.trim().parse::<i32>() {
                    if (1..=10).contains(&z) {
                        has_small_z = true;
                        continue;
                    }
                }
                all_lift_only = false;
                break;
            } else {
                all_lift_only = false;
                break;
            }
        }
        if !(all_lift_only && has_pos_rel && has_small_z) {
            continue;
        }

        let parts = split_top_level_commas(&rule.selector);
        if parts.is_empty() {
            continue;
        }
        let matched_host = deleted_pseudo_hosts.iter().find_map(|(host, rid)| {
            let all_descendants = parts.iter().all(|p| {
                let pt = p.trim();
                pt.strip_prefix(host.as_str()).is_some_and(|rest| {
                    rest.starts_with(|c: char| c.is_ascii_whitespace() || c == '>')
                })
            });
            all_descendants.then_some((host.as_str(), rid.as_str()))
        });
        if let Some((host, rule_id)) = matched_host {
            // Round 6 safety (#2, #7): ALWAYS keep `position: relative` so no positioned
            // descendant or stretched-link `::after` can lose its positioning anchor;
            // strip only the orphaned `z-index` lift declaration.
            if let Some(z_decl) = rule.decls.iter().find(|d| d.prop_lower == "z-index") {
                push_decl_delete(
                    ctx.file_source,
                    z_decl,
                    rule_id,
                    "remove-orphan-z-lift",
                    format!(
                        "remove orphaned `z-index` on `{}` (keeping `position: relative` anchor; overlay on `{host}` removed)",
                        rule.selector
                    ),
                    &mut extra,
                );
            }
        }
    }
    edits.extend(extra);
}


/// Dead-code cleanup (Item 4): never leave behind an empty `{ }` CSS rule, an
/// orphan invisible `::before`/`::after` pseudo-element, or a paintless
/// `pointer-events: none` absolute/fixed decorative overlay rule.
/// Returns `true` if any other rule in `all_rules` or `stylesheet_rules` references
/// a trailing class from `rule.selector` (e.g. responsive `@media` overrides like
/// `.logoWrapper, .glowEffect { width: 250px; height: 250px; }`, R3 #3).
fn selector_has_other_css_rules(
    rule: &CssRuleSpan,
    all_rules: &[CssRuleSpan],
    stylesheet_rules: &[CssRuleSpan],
) -> bool {
    let mut classes: Vec<String> = Vec::new();
    for part in split_top_level_commas(&rule.selector) {
        let base = strip_all_state_pseudos(&part);
        if let Some(last) = base
            .split(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~'))
            .filter(|s| !s.is_empty())
            .last()
        {
            for cls in last.split('.').skip(1) {
                let clean = cls.split([':', '[']).next().unwrap_or("");
                if !clean.is_empty() {
                    let dot = format!(".{clean}");
                    if !classes.contains(&dot) {
                        classes.push(dot);
                    }
                }
            }
        }
    }
    if classes.is_empty() {
        return false;
    }
    let matches_other = |other: &CssRuleSpan| {
        classes
            .iter()
            .any(|dot| count_ident_occurrences(&other.selector, dot) > 0)
    };
    all_rules.iter().any(|other| {
        !(other.rule_start == rule.rule_start && other.rule_end == rule.rule_end)
            && matches_other(other)
    }) || stylesheet_rules.iter().any(|other| {
        !rule_matches_in_slice(other, all_rules)
            && !rule_matches_in_slice(other, std::slice::from_ref(rule))
            && matches_other(other)
    })
}

/// Collapse any CSS rule (including rules nested inside `@media` / `@supports`) whose
/// declarations were all deleted by post-pass cleanups such as `cleanup_orphan_custom_props`
/// or `cleanup_orphan_z_lifts` so empty `selector {}` blocks are never left behind (R3 #19).
fn collapse_all_emptied_css_rules(
    rules: &[CssRuleSpan],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
) {
    if edits.is_empty() {
        return;
    }
    // Pass 1: collapse any rule whose declarations are all covered by deletion edits.
    for rule in rules {
        if rule.decls.is_empty() || edit_covers_span(edits, rule.rule_start, rule.rule_end) {
            continue;
        }
        let has_nested_block = rule.block_open + 1 < rule.block_close
            && rule.block_close <= ctx.file_source.len()
            && ctx.file_source[rule.block_open + 1..rule.block_close].contains('{');
        if has_nested_block {
            continue;
        }
        let all_deleted = rule.decls.iter().all(|d| {
            edits.iter().any(|e| {
                e.replacement.is_empty() && e.start <= d.full_start && e.end >= d.full_end
            })
        });
        if !all_deleted {
            continue;
        }
        let first_inner = edits
            .iter()
            .find(|e| e.start >= rule.rule_start && e.end <= rule.rule_end)
            .cloned();
        let Some(primary) = first_inner else {
            continue;
        };
        edits.retain(|e| !(e.start >= rule.rule_start && e.end <= rule.rule_end));
        let (start, end) =
            expand_css_rule_deletion(ctx.file_source, rule.rule_start, rule.rule_end);
        let is_pseudo = rule.selector.contains("::before")
            || rule.selector.contains("::after")
            || rule.selector.contains(":before")
            || rule.selector.contains(":after");
        edits.push(SpanEdit {
            start,
            end,
            replacement: String::new(),
            rule: primary.rule,
            line: line_of_offset(ctx.file_source, rule.rule_start),
            action: if is_pseudo {
                "remove-orphan-pseudo-rule".to_string()
            } else {
                "remove-empty-rule".to_string()
            },
            detail: format!("{} (removed emptied rule {})", primary.detail, rule.selector),
        });
    }

    // Pass 2: if Pass 1 removed the last sibling `@media` rule (e.g. a `--grid-color`
    // override) for a paintless decorative overlay rule like `.hero-grid { position: absolute; inset: 0; }`,
    // collapse the now-dead overlay rule as well so no empty positioned shell remains.
    for rule in rules {
        if rule.decls.is_empty() || edit_covers_span(edits, rule.rule_start, rule.rule_end) {
            continue;
        }
        let has_nested_block = rule.block_open + 1 < rule.block_close
            && rule.block_close <= ctx.file_source.len()
            && ctx.file_source[rule.block_open + 1..rule.block_close].contains('{');
        if has_nested_block {
            continue;
        }
        let inner_paint_edit = edits.iter().find(|e| {
            e.start >= rule.rule_start
                && e.end <= rule.rule_end
                && matches!(
                    e.rule.as_str(),
                    "codex-grid-background" | "radial-halo" | "radial-spotlight-glow"
                )
        }).cloned();
        let Some(primary) = inner_paint_edit else {
            continue;
        };
        let remaining_decls: Vec<&crate::css_spans::CssDeclSpan> = rule
            .decls
            .iter()
            .filter(|d| {
                !edits.iter().any(|e| {
                    e.replacement.is_empty() && e.start <= d.full_start && e.end >= d.full_end
                })
            })
            .collect();
        if remaining_decls.is_empty() {
            continue;
        }
        let is_abs_or_fixed = remaining_decls.iter().any(|d| {
            d.prop_lower == "position"
                && (d.value_raw.eq_ignore_ascii_case("absolute")
                    || d.value_raw.eq_ignore_ascii_case("fixed"))
        });
        let only_overlay = remaining_decls.iter().all(|d| {
            matches!(
                d.prop_lower.as_str(),
                "position" | "inset" | "top" | "right" | "bottom" | "left"
                    | "width" | "height" | "opacity" | "z-index" | "pointer-events"
                    | "overflow" | "transform" | "will-change" | "display"
            ) || d.prop_lower.starts_with("animation")
        });
        if !is_abs_or_fixed || !only_overlay {
            continue;
        }
        let still_has_live_sibling = rules.iter().any(|other| {
            !(other.rule_start == rule.rule_start && other.rule_end == rule.rule_end)
                && !edit_covers_span(edits, other.rule_start, other.rule_end)
                && selector_has_other_css_rules(rule, std::slice::from_ref(other), &[])
        }) || ctx.stylesheet_rules.iter().any(|other| {
            !rule_matches_in_slice(other, rules)
                && !rule_matches_in_slice(other, std::slice::from_ref(rule))
                && selector_has_other_css_rules(rule, std::slice::from_ref(other), &[])
        });
        if still_has_live_sibling {
            continue;
        }
        let matched = match_rule_elements(ctx.docs, &rule.selector);
        let all_empty = !matched.is_empty()
            && matched.iter().all(|el| {
                matches!(el.tag_lower().as_str(), "div" | "span")
                    && el.children().is_empty()
                    && el.text_content().trim().is_empty()
            });
        if !all_empty {
            continue;
        }
        edits.retain(|e| !(e.start >= rule.rule_start && e.end <= rule.rule_end));
        let (start, end) =
            expand_css_rule_deletion(ctx.file_source, rule.rule_start, rule.rule_end);
        edits.push(SpanEdit {
            start,
            end,
            replacement: String::new(),
            rule: primary.rule,
            line: line_of_offset(ctx.file_source, rule.rule_start),
            action: "remove-empty-rule".to_string(),
            detail: format!("{} (removed emptied rule {})", primary.detail, rule.selector),
        });
    }
}

/// Split a raw CSS selector prelude into top-level comma-separated branches,
/// respecting CSS backslash escapes, `/* ... */` comments, `"..."`/`'...'` strings, `(...)`, and `[...]`.
fn split_css_selector_branches(raw_sel: &str) -> Vec<&str> {
    let mut branches = Vec::new();
    let bytes = raw_sel.as_bytes();
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut in_quote: Option<u8> = None;
    let mut in_comment = false;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_comment {
            if b == b'*' && bytes.get(i + 1) == Some(&b'/') {
                in_comment = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if let Some(q) = in_quote {
            if b == b'\\' {
                i += 1;
                if let Some(ch) = raw_sel[i..].chars().next() {
                    i += ch.len_utf8();
                }
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'\\' {
            i += 1;
            if let Some(ch) = raw_sel[i..].chars().next() {
                i += ch.len_utf8();
            }
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            in_comment = true;
            i += 2;
            continue;
        }
        match b {
            b'"' | b'\'' => in_quote = Some(b),
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'[' => bracket += 1,
            b']' => bracket = bracket.saturating_sub(1),
            b',' if paren == 0 && bracket == 0 => {
                branches.push(&raw_sel[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    branches.push(&raw_sel[start..]);
    branches
}

fn strip_css_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut in_quote: Option<u8> = None;
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(q) = in_quote {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                out.push('\\');
                if let Some(ch) = s[i + 1..].chars().next() {
                    out.push(ch);
                    i += 1 + ch.len_utf8();
                } else {
                    i += 1;
                }
                continue;
            }
            if bytes[i] == q {
                in_quote = None;
            }
            if let Some(ch) = s[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
            continue;
        }
        if bytes[i] == b'\\' {
            out.push('\\');
            if let Some(ch) = s[i + 1..].chars().next() {
                out.push(ch);
                i += 1 + ch.len_utf8();
            } else {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            in_quote = Some(bytes[i]);
            out.push(bytes[i] as char);
            i += 1;
            continue;
        }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            while i < bytes.len() {
                if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    i += 2;
                    break;
                }
                i += 1;
            }
            out.push(' ');
            continue;
        }
        if let Some(ch) = s[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Returns `true` when `branch` strictly targets `.{cls}` as its sole subject class
/// (e.g. `.glowEffect`, `.hero .glowEffect`, `.glowEffect:nth-child(2)`) and NEVER uses
/// `.{cls}` as an ancestor/sibling combinator (`.glowEffect + .title`, `.glowEffect .child`),
/// inside `:has(.glowEffect)`/`:not(.glowEffect)`, or compounded with another class.
fn selector_branch_strictly_targets_class(branch: &str, cls: &str) -> bool {
    let clean = strip_css_comments(branch);
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return false;
    }
    let dot_cls = format!(".{cls}");
    let (prefix, subject) = split_selector_prefix_and_subject(trimmed);
    if count_ident_occurrences(prefix, &dot_cls) > 0 {
        return false;
    }
    let subj = parse_compound_subject(subject);
    if subj.classes.len() != 1 || subj.classes[0] != cls || !subj.ids.is_empty() {
        return false;
    }
    // Reject if `.{cls}` only appeared inside a functional pseudo-class or attribute
    // selector on the subject, or if a non-div/span tag precedes `.{cls}`.
    let tag_part = subject
        .split(['.', '#', ':', '['])
        .next()
        .unwrap_or("")
        .trim();
    if !tag_part.is_empty()
        && !tag_part.eq_ignore_ascii_case("div")
        && !tag_part.eq_ignore_ascii_case("span")
        && tag_part != "*"
    {
        return false;
    }
    true
}

/// Verify that a sibling rule referencing a glow-only orb introduces NO paint
/// outside what the currently selected glow rules (`ctx.allows(...)`) would
/// themselves completely delete. Pure geometry/sizing/filter/animation/display
/// sibling rules pass immediately; any non-glow paint (`border*`, `outline`,
/// `color`, `background-color`, non-empty `content`) is rejected; and any
/// `background`/`background-image`/`box-shadow`/`text-shadow` declaration must
/// be completely removed by the selected rewrite checks (so unselected rules
/// and non-removable radial artwork are never deleted).
fn sibling_rule_paint_is_selected_removable(
    other: &CssRuleSpan,
    all_rules: &[CssRuleSpan],
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
) -> bool {
    let mut glow_paint_decls: Vec<&CssDeclSpan> = Vec::new();
    for d in &other.decls {
        let p = d.prop_lower.as_str();
        let v = d.value_raw.trim();
        if v.eq_ignore_ascii_case("none") || v.eq_ignore_ascii_case("transparent") {
            continue;
        }
        match p {
            "border"
            | "border-top"
            | "border-right"
            | "border-bottom"
            | "border-left"
            | "border-inline-start"
            | "border-inline-end"
            | "outline"
            | "color"
            | "background-color" => return false,
            "content" => {
                if !matches!(v, "\"\"" | "''" | "normal") {
                    return false;
                }
            }
            "background" | "background-image" | "box-shadow" | "text-shadow" => {
                glow_paint_decls.push(d);
            }
            _ => {}
        }
    }
    if glow_paint_decls.is_empty() {
        return true;
    }

    let mut sib_edits: Vec<SpanEdit> = Vec::new();
    let mut sib_skipped: Vec<SkipRecord> = Vec::new();
    if ctx.allows("dark-glow") {
        check_rule_dark_glow(other, all_rules, matched_els, ctx, &mut sib_edits, &mut sib_skipped);
    }
    if ctx.allows("radial-halo") || ctx.allows("radial-spotlight-glow") {
        check_rule_radial_glow(other, all_rules, matched_els, ctx, &mut sib_edits, &mut sib_skipped);
    }

    glow_paint_decls.iter().all(|d| {
        sib_edits.iter().any(|e| {
            e.replacement.is_empty() && e.start <= d.full_start && e.end >= d.full_end
        })
    })
}

fn doc_scripts_mention_class(docs: &[&StaticDocument], cls: &str) -> bool {
    for doc in docs {
        for script in doc.query_selector_all("script") {
            if count_ident_occurrences(&script.direct_text(), cls) > 0 {
                return true;
            }
            for (_, v) in script.attributes() {
                if count_ident_occurrences(v, cls) > 0 {
                    return true;
                }
            }
        }
    }
    false
}

/// Extract class names toggled by inline `<script>` in `docs`:
/// - `classList.toggle('cls', ...)` / `.toggleClass('cls', ...)` (first string arg)
/// - `classList.replace('old', 'new')` (both string args)
/// - `classList.add('cls', ...)` / `.addClass('cls')` paired with
///   `classList.remove('cls', ...)` / `.removeClass('cls')` in the same document
///   (excluding one-way scroll-reveal `classList.add('reveal')` that never removes).
fn collect_doc_script_toggled_classes(docs: &[&StaticDocument]) -> HashSet<String> {
    let mut toggled = HashSet::new();
    let push_lit = |raw_arg: &str, dst: &mut HashSet<String>| {
        if let Some(lit) = parse_js_constant_literal(raw_arg) {
            for tok in lit.split_whitespace() {
                if !tok.is_empty() && !matches!(tok, "true" | "false" | "null" | "undefined") {
                    dst.insert(tok.to_string());
                }
            }
        }
    };
    for doc in docs {
        let mut added = HashSet::new();
        let mut removed = HashSet::new();
        for script in doc.query_selector_all("script") {
            let js = script.direct_text();
            if js.is_empty() {
                continue;
            }
            for needle in ["classList.toggle(", ".toggleClass("] {
                for (idx, _) in js.match_indices(needle) {
                    if let Some(inner) = extract_balanced_paren_inner(&js[idx + needle.len()..]) {
                        if let Some(first) = split_commas_quoted(inner).into_iter().next() {
                            push_lit(&first, &mut toggled);
                        }
                    }
                }
            }
            for (idx, _) in js.match_indices("classList.replace(") {
                if let Some(inner) =
                    extract_balanced_paren_inner(&js[idx + "classList.replace(".len()..])
                {
                    for arg in split_commas_quoted(inner).into_iter().take(2) {
                        push_lit(&arg, &mut toggled);
                    }
                }
            }
            for needle in ["classList.add(", ".addClass("] {
                for (idx, _) in js.match_indices(needle) {
                    if let Some(inner) = extract_balanced_paren_inner(&js[idx + needle.len()..]) {
                        for arg in split_commas_quoted(inner) {
                            push_lit(&arg, &mut added);
                        }
                    }
                }
            }
            for needle in ["classList.remove(", ".removeClass("] {
                for (idx, _) in js.match_indices(needle) {
                    if let Some(inner) = extract_balanced_paren_inner(&js[idx + needle.len()..]) {
                        for arg in split_commas_quoted(inner) {
                            push_lit(&arg, &mut removed);
                        }
                    }
                }
            }
        }
        for cls in added.intersection(&removed) {
            toggled.insert(cls.clone());
        }
    }
    toggled
}

fn selector_mentions_any_class(selector: &str, classes: &HashSet<String>) -> bool {
    if classes.is_empty() {
        return false;
    }
    classes.iter().any(|c| {
        let dot = format!(".{c}");
        count_ident_occurrences(selector, &dot) > 0
    })
}

/// Returns `true` when `branch` is an interactive-state or script-toggled dynamic rule
/// that must refuse whole-element glow-orb removal:
/// - carries any interactive/form state pseudo-class (`:hover`, `:focus`, `:focus-within`,
///   `:focus-visible`, `:active`, `:checked`, `:disabled`, `:target`, etc.) anywhere in the branch,
/// - references a script-toggled state class (`classList.toggle`/`replace`/paired `add`+`remove`), or
/// - matches zero elements in the static page DOM (catching runtime/external-JS state classes
///   such as `.card.is-dragging .orb`, `.panel.open .orb`, or `[data-active="true"] .orb`).
fn branch_is_interactive_or_dynamic_state(
    branch: &str,
    toggled_classes: &HashSet<String>,
    matched_els: &[StaticElement<'_>],
    docs: &[&StaticDocument],
) -> bool {
    let clean = strip_css_comments(branch);
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return true;
    }
    if strip_all_state_pseudos(trimmed) != trimmed {
        return true;
    }
    if selector_mentions_any_class(trimmed, toggled_classes) {
        return true;
    }
    let matches_any_orb = docs.iter().any(|d| {
        let doc_ptr = *d as *const StaticDocument as usize;
        let cand_ids: Vec<_> = matched_els
            .iter()
            .filter(|e| e.doc as *const StaticDocument as usize == doc_ptr)
            .map(|e| e.id())
            .collect();
        !cand_ids.is_empty()
            && d.matching_ids_quiet(trimmed, &cand_ids)
                .is_some_and(|ids| !ids.is_empty())
    });
    if !matches_any_orb {
        return true;
    }
    false
}

/// Verify every invariant required to remove a dedicated glow-only orb whole (its base
/// rule, all sibling `@media` / responsive selector references, orphaned `@keyframes`,
/// and its empty DOM `<div>`/`<span>`):
/// 1. Base selector targets a single clean class `.{cls}`.
/// 2. Every `.{cls}` element across `ctx.docs` is in `matched_els`, is an empty
///    `<div>`/`<span>` with no functional attrs (`id`/`role`/`tabindex`/`on*`), no
///    painting inline style, and no non-utility extra classes (1:1 with HTML cleanup).
/// 3. No `<script>` in `ctx.docs` mentions `cls`.
/// 4. No OTHER stylesheet (`ctx.stylesheet_rules` outside `all_rules` or `ctx.extra_sources`)
///    references `.{cls}`.
/// 5. Every sibling rule in `all_rules` referencing `.{cls}` has no nested `{` block,
///    introduces no non-glow surface paint, and every branch mentioning `.{cls}` strictly
///    targets `.{cls}` as its sole subject class (never combinators like `.{cls} + .title`).
fn can_remove_dedicated_glow_orb_whole_with_siblings(
    rule: &CssRuleSpan,
    all_rules: &[CssRuleSpan],
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
) -> Option<String> {
    if !ctx.has_dom() || matched_els.is_empty() {
        return None;
    }
    let cls = extract_trailing_single_class(&rule.selector)?;
    let dot_cls = format!(".{cls}");

    if doc_scripts_mention_class(ctx.docs, &cls) {
        return None;
    }
    let toggled_classes = collect_doc_script_toggled_classes(ctx.docs);
    if branch_is_interactive_or_dynamic_state(&rule.selector, &toggled_classes, matched_els, ctx.docs) {
        return None;
    }

    let matched_keys: HashSet<(usize, _)> = matched_els
        .iter()
        .map(|e| (e.doc as *const StaticDocument as usize, e.id()))
        .collect();

    let mut total_cls_els = 0usize;
    for doc in ctx.docs {
        let doc_key = *doc as *const StaticDocument as usize;
        for el in doc.query_selector_all(&dot_cls) {
            total_cls_els += 1;
            if !matched_keys.contains(&(doc_key, el.id())) {
                return None;
            }
            let tag = el.tag_lower();
            if !matches!(tag.as_str(), "div" | "span")
                || !el.children().is_empty()
                || !el.text_content().trim().is_empty()
            {
                return None;
            }
            let class_raw = el.class_name();
            if class_raw.contains('{') {
                return None;
            }
            let has_functional_attr = el.get_attribute("id").is_some()
                || el.get_attribute("role").is_some()
                || el.get_attribute("tabindex").is_some()
                || el
                    .attributes()
                    .any(|(k, _)| k.to_ascii_lowercase().starts_with("on"));
            if has_functional_attr {
                return None;
            }
            let other_classes_ok = class_raw
                .split_whitespace()
                .filter(|&c| c != cls.as_str())
                .all(is_non_painting_overlay_utility);
            if !other_classes_ok {
                return None;
            }
            if let Some(style_val) = el.get_attribute("style") {
                if !inline_style_is_non_painting_overlay(style_val) {
                    return None;
                }
            }
        }
    }
    if total_cls_els == 0 {
        return None;
    }

    // Refuse if any OTHER stylesheet (`ctx.stylesheet_rules` outside `all_rules`,
    // or sibling stylesheets / `<style>` blocks in `ctx.extra_sources`) references `.{cls}`.
    let referenced_in_other_stylesheet = ctx.stylesheet_rules.iter().any(|other| {
        !rule_matches_in_slice(other, all_rules)
            && count_ident_occurrences(&other.selector, &dot_cls) > 0
    }) || ctx
        .extra_sources
        .iter()
        .any(|s| count_ident_occurrences(s, &dot_cls) > 0);
    if referenced_in_other_stylesheet {
        return None;
    }

    // Verify every sibling rule in `all_rules` referencing `.{cls}` can be cleanly pruned.
    for other in all_rules {
        if other.rule_start == rule.rule_start && other.rule_end == rule.rule_end {
            continue;
        }
        if count_ident_occurrences(&other.selector, &dot_cls) == 0 {
            continue;
        }
        let other_has_nested = other.block_open + 1 < other.block_close
            && other.block_close <= ctx.file_source.len()
            && ctx.file_source[other.block_open + 1..other.block_close].contains('{');
        if other_has_nested {
            return None;
        }
        if !sibling_rule_paint_is_selected_removable(other, all_rules, matched_els, ctx) {
            return None;
        }
        if other.selector_end > ctx.file_source.len() || other.selector_start >= other.selector_end {
            return None;
        }
        let raw_sel = &ctx.file_source[other.selector_start..other.selector_end];
        let branches = split_css_selector_branches(raw_sel);
        let mut saw_cls_branch = false;
        for branch in branches {
            if count_ident_occurrences(branch, &dot_cls) > 0 {
                saw_cls_branch = true;
                if !selector_branch_strictly_targets_class(branch, &cls)
                    || branch_is_interactive_or_dynamic_state(branch, &toggled_classes, matched_els, ctx.docs)
                {
                    return None;
                }
            }
        }
        if !saw_cls_branch {
            return None;
        }
    }

    Some(cls)
}

/// Prune dead orb class selectors from all sibling rules in `rules` (including all
/// `@media` / `@supports` blocks): deletes dedicated rules whole and trims dead
/// branches from comma-grouped selector lists (e.g. `.logoWrapper,\n  .glowEffect` -> `.logoWrapper`).
fn cleanup_removed_orb_sibling_rules(
    rules: &[CssRuleSpan],
    removed_orb_classes: &[(String, String, usize, usize)],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    // Only process orb classes whose base rule deletion survived `revert_partial_dark_glow_state_series`.
    let active_orbs: Vec<(&str, &str)> = removed_orb_classes
        .iter()
        .filter(|(_, _, base_start, base_end)| edit_covers_span(edits, *base_start, *base_end))
        .map(|(cls, rule_id, _, _)| (cls.as_str(), rule_id.as_str()))
        .collect();
    if active_orbs.is_empty() {
        return;
    }

    for rule in rules {
        if edit_covers_span(edits, rule.rule_start, rule.rule_end) {
            continue;
        }
        if rule.selector_end > ctx.file_source.len() || rule.selector_start >= rule.selector_end {
            continue;
        }
        let matching_orb = active_orbs.iter().find(|(cls, _)| {
            let dot_cls = format!(".{cls}");
            count_ident_occurrences(&rule.selector, &dot_cls) > 0
        });
        let Some(&(first_cls, primary_rule_id)) = matching_orb else {
            continue;
        };

        let raw_sel = &ctx.file_source[rule.selector_start..rule.selector_end];
        let branches = split_css_selector_branches(raw_sel);
        let mut kept: Vec<&str> = Vec::new();
        let mut removed_any: Vec<&str> = Vec::new();
        for branch in branches {
            let removed_by = active_orbs.iter().find(|(cls, _)| {
                let dot_cls = format!(".{cls}");
                count_ident_occurrences(branch, &dot_cls) > 0
                    && selector_branch_strictly_targets_class(branch, cls)
            });
            if let Some(&(cls, _)) = removed_by {
                if !removed_any.contains(&cls) {
                    removed_any.push(cls);
                }
            } else {
                let trimmed = branch.trim();
                if !trimmed.is_empty() {
                    kept.push(trimmed);
                }
            }
        }
        if removed_any.is_empty() {
            continue;
        }

        let rule_line = line_of_offset(ctx.file_source, rule.rule_start);
        if kept.is_empty() {
            // Every selector branch in this rule targeted a removed orb class: delete whole rule.
            edits.retain(|e| !(e.start >= rule.rule_start && e.end <= rule.rule_end));
            skipped.retain(|s| !(s.line == rule_line && s.snippet == rule.selector));
            let (start, end) =
                expand_css_rule_deletion(ctx.file_source, rule.rule_start, rule.rule_end);
            edits.push(SpanEdit {
                start,
                end,
                replacement: String::new(),
                rule: primary_rule_id.to_string(),
                line: rule_line,
                action: "remove-empty-rule".to_string(),
                detail: format!(
                    "remove dead responsive/sibling rule `{}` for removed glow-only orb `.{first_cls}`",
                    rule.selector
                ),
            });
        } else {
            // Comma-grouped rule (e.g. `.logoWrapper,\n  .glowEffect`): prune only the dead orb selector(s).
            let line_start = ctx.file_source[..rule.selector_start]
                .rfind('\n')
                .map_or(0, |p| p + 1);
            let indent = &ctx.file_source[line_start..rule.selector_start];
            let indent_ws: String = indent
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect();
            let sep = if raw_sel.contains('\n') {
                format!(",\n{indent_ws}")
            } else {
                ", ".to_string()
            };
            let replacement = kept.join(&sep);
            if replacement != raw_sel {
                edits.push(SpanEdit {
                    start: rule.selector_start,
                    end: rule.selector_end,
                    replacement,
                    rule: primary_rule_id.to_string(),
                    line: rule_line,
                    action: "remove-dead-orb-selector".to_string(),
                    detail: format!(
                        "remove dead glow-only selector `.{}` from `{}`",
                        removed_any.join("`, `."),
                        rule.selector
                    ),
                });
            }
        }
    }
}

fn collapse_dead_css_rule(
    rule: &CssRuleSpan,
    matched_els: &[StaticElement<'_>],
    file_source: &str,
    rule_edits: Vec<SpanEdit>,
    out: &mut Vec<SpanEdit>,
) {
    collapse_dead_css_rule_inner(
        rule,
        None,
        matched_els,
        file_source,
        &[],
        None,
        rule_edits,
        out,
        None,
        None,
    );
}

#[allow(clippy::too_many_arguments)]
fn collapse_dead_css_rule_with_context(
    rule: &CssRuleSpan,
    all_rules: &[CssRuleSpan],
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
    rule_edits: Vec<SpanEdit>,
    out: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
    removed_orb_classes: &mut Vec<(String, String, usize, usize)>,
) {
    collapse_dead_css_rule_inner(
        rule,
        Some(all_rules),
        matched_els,
        ctx.file_source,
        ctx.stylesheet_rules,
        Some(ctx),
        rule_edits,
        out,
        Some(skipped),
        Some(removed_orb_classes),
    );
}

#[allow(clippy::too_many_arguments)]
fn collapse_dead_css_rule_inner(
    rule: &CssRuleSpan,
    all_rules: Option<&[CssRuleSpan]>,
    matched_els: &[StaticElement<'_>],
    file_source: &str,
    stylesheet_rules: &[CssRuleSpan],
    ctx_opt: Option<&CssRewriteCtx<'_>>,
    rule_edits: Vec<SpanEdit>,
    out: &mut Vec<SpanEdit>,
    skipped: Option<&mut Vec<SkipRecord>>,
    removed_orb_classes: Option<&mut Vec<(String, String, usize, usize)>>,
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
    let is_abs_or_fixed = remaining_decls.iter().any(|d| {
        d.prop_lower == "position"
            && (d.value_raw.eq_ignore_ascii_case("absolute")
                || d.value_raw.eq_ignore_ascii_case("fixed"))
    });
    let is_decorative_overlay = is_abs_or_fixed
        && remaining_decls.iter().any(|d| {
            d.prop_lower == "pointer-events" && d.value_raw.eq_ignore_ascii_case("none")
        });
    let has_filter_blur = remaining_decls.iter().any(|d| {
        matches!(d.prop_lower.as_str(), "filter" | "-webkit-filter")
            && d.value_raw.to_ascii_lowercase().contains("blur(")
    });
    let has_animation = remaining_decls.iter().any(|d| {
        matches!(d.prop_lower.as_str(), "animation" | "animation-name")
            && !d.value_raw.trim().eq_ignore_ascii_case("none")
    });
    // Also collapse an emptied absolute/fixed decorative box (e.g. `.hero-bg-grid`
    // left with only `position: absolute; inset: ...; animation: grid-drift ...`, #5)
    // when every matched DOM element is an empty `<div>`/`<span>`.
    let only_overlay_decls = remaining_decls.iter().all(|d| {
        matches!(
            d.prop_lower.as_str(),
            "position"
                | "inset"
                | "top"
                | "right"
                | "bottom"
                | "left"
                | "width"
                | "height"
                | "opacity"
                | "z-index"
                | "pointer-events"
                | "overflow"
                | "transform"
                | "will-change"
                | "display"
        ) || d.prop_lower.starts_with("animation")
    });
    // A dedicated glow-orb shell (e.g. `.glowEffect` with `width/height/border-radius: 50%/
    // filter: blur(30px)/animation: pulse`, R3 #3) exists solely to glow: stripping either
    // its radial-gradient or its box-shadow without removing the whole element and its
    // `@media` overrides leaves a broken half-stripped or paintless animated/blurred ghost.
    let has_non_glow_paint = remaining_decls.iter().any(|d| {
        let p = d.prop_lower.as_str();
        let v = d.value_raw.trim();
        if v.eq_ignore_ascii_case("none") || v.eq_ignore_ascii_case("transparent") {
            return false;
        }
        match p {
            "border" | "border-top" | "border-right" | "border-bottom" | "border-left"
            | "border-inline-start" | "border-inline-end" | "outline" | "color" => true,
            "background-color" => true,
            "background" | "background-image" => !v.to_ascii_lowercase().contains("radial-gradient("),
            _ => false,
        }
    });
    let only_orb_shell_decls = remaining_decls.iter().all(|d| {
        let p = d.prop_lower.as_str();
        matches!(
            p,
            "position"
                | "inset"
                | "top"
                | "right"
                | "bottom"
                | "left"
                | "width"
                | "height"
                | "opacity"
                | "z-index"
                | "pointer-events"
                | "overflow"
                | "transform"
                | "will-change"
                | "display"
                | "border-radius"
                | "filter"
                | "-webkit-filter"
                | "mix-blend-mode"
                | "isolation"
                | "margin"
                | "transition"
                | "box-shadow"
        ) || p.starts_with("animation")
            || (matches!(p, "background" | "background-image")
                && d.value_raw.to_ascii_lowercase().contains("radial-gradient("))
    });
    let all_matched_empty_boxes = !matched_els.is_empty()
        && matched_els.iter().all(|el| {
            matches!(el.tag_lower().as_str(), "div" | "span")
                && el.children().is_empty()
                && el.text_content().trim().is_empty()
        });
    let has_other_css_rules = all_rules
        .is_some_and(|all| selector_has_other_css_rules(rule, all, stylesheet_rules));
    let is_empty_animated_overlay =
        is_abs_or_fixed && only_overlay_decls && all_matched_empty_boxes && !has_other_css_rules;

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

    // Never collapse a rule block that contains nested CSS rules (`& strong { ... }`
    // or nested `@media { ... }`) because `parse_decl_list` only parses top-level declarations.
    let has_nested_block = rule.block_open + 1 < rule.block_close
        && rule.block_close <= file_source.len()
        && file_source[rule.block_open + 1..rule.block_close].contains('{');

    // Dedicated glow-only element guard (R3 #3): if stripping glow paint touches a
    // positioned orb shell carrying `filter: blur(...)`, `animation`, or sibling `@media`
    // sizing rules (with no non-glow surface paint), either remove the whole empty element
    // cleanly when ALL paint is gone and no other rules reference it, or skip completely.
    let removed_glow_paint = rule_edits.iter().any(|e| {
        matches!(
            e.rule.as_str(),
            "radial-halo" | "radial-spotlight-glow" | "dark-glow"
        )
    });
    let is_dedicated_glow_orb_shell = removed_glow_paint
        && !has_non_glow_paint
        && !is_pseudo
        && !all_deleted
        && is_abs_or_fixed
        && only_orb_shell_decls
        && (has_filter_blur || has_animation || has_other_css_rules);

    if is_dedicated_glow_orb_shell {
        let base_is_interactive_or_dynamic =
            strip_all_state_pseudos(rule.selector.trim()) != rule.selector.trim()
                || ctx_opt.is_some_and(|ctx| {
                    let toggled = collect_doc_script_toggled_classes(ctx.docs);
                    selector_mentions_any_class(&rule.selector, &toggled)
                });
        let can_remove_no_siblings = !has_nested_block
            && !has_remaining_paint
            && !base_is_interactive_or_dynamic
            && all_matched_empty_boxes
            && !has_other_css_rules;
        let removable_with_siblings_cls = if !can_remove_no_siblings
            && !has_nested_block
            && !has_remaining_paint
            && !base_is_interactive_or_dynamic
            && all_matched_empty_boxes
        {
            match (all_rules, ctx_opt) {
                (Some(all), Some(ctx)) => {
                    can_remove_dedicated_glow_orb_whole_with_siblings(rule, all, matched_els, ctx)
                }
                _ => None,
            }
        } else {
            None
        };
        if can_remove_no_siblings || removable_with_siblings_cls.is_some() {
            let primary = &rule_edits[0];
            let (start, end) =
                expand_css_rule_deletion(file_source, rule.rule_start, rule.rule_end);
            out.push(SpanEdit {
                start,
                end,
                replacement: String::new(),
                rule: primary.rule.clone(),
                line: line_of_offset(file_source, rule.rule_start),
                action: "remove-empty-rule".to_string(),
                detail: format!("{} (removed emptied rule {})", primary.detail, rule.selector),
            });
            if let (Some(cls), Some(orb_vec)) = (removable_with_siblings_cls, removed_orb_classes) {
                orb_vec.push((cls, primary.rule.clone(), rule.rule_start, rule.rule_end));
            }
        } else if let Some(skip_vec) = skipped {
            let mut seen_rules: HashSet<String> = HashSet::new();
            let line = line_of_offset(file_source, rule.rule_start);
            for e in &rule_edits {
                if seen_rules.insert(e.rule.clone()) {
                    skip_vec.push(SkipRecord {
                        rule: e.rule.clone(),
                        line,
                        snippet: rule.selector.clone(),
                        reason: "dedicated glow-only element cannot be removed whole (retains filter, animation, or responsive sizing)".to_string(),
                    });
                }
            }
        }
        return;
    }

    let should_delete_whole_rule = !has_nested_block
        && (all_deleted
            || (removed_paint && !has_remaining_paint && is_pseudo && has_empty_content)
            || (removed_paint
                && !has_remaining_paint
                && ((is_decorative_overlay && !has_other_css_rules)
                    || is_empty_animated_overlay)));

    if should_delete_whole_rule {
        let primary = &rule_edits[0];
        let (start, end) = expand_css_rule_deletion(file_source, rule.rule_start, rule.rule_end);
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
    all_rules: &[CssRuleSpan],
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
        check_rule_dark_glow(rule, all_rules, matched_els, ctx, edits, skipped);
    }
    if ctx.allows("radial-halo") || ctx.allows("radial-spotlight-glow") {
        check_rule_radial_glow(rule, all_rules, matched_els, ctx, edits, skipped);
    }
    if ctx.allows("codex-grid-background") {
        check_rule_grid_background(rule, all_rules, matched_els, ctx, edits, skipped);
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

struct ElementIgnoreProbe<'a> {
    rule: &'a str,
    line: f64,
}

impl IgnorableFinding for ElementIgnoreProbe<'_> {
    fn antipattern(&self) -> Option<&str> {
        Some(self.rule)
    }

    fn line_number(&self) -> f64 {
        self.line
    }
}

fn any_waived(
    ctx: &CssRewriteCtx<'_>,
    els: &[StaticElement<'_>],
    selector: &str,
    rule_id: &str,
) -> bool {
    if els.iter().any(|el| scoped_ignore_active(el, rule_id)) {
        return true;
    }
    if !ctx.doc_ignores.iter().any(Option::is_some) {
        return false;
    }
    if ctx.is_inline || ctx.docs.len() == 1 {
        if let Some(ig) = ctx.doc_ignores.first().and_then(|o| o.as_ref()) {
            return els.iter().any(|el| {
                is_inline_ignored(
                    &ElementIgnoreProbe {
                        rule: rule_id,
                        line: el.source_line(),
                    },
                    ig,
                )
            });
        }
        return false;
    }
    for (doc_idx, doc) in ctx.docs.iter().enumerate() {
        let Some(ig) = ctx.doc_ignores.get(doc_idx).and_then(|o| o.as_ref()) else {
            continue;
        };
        let one_doc = [*doc];
        let doc_els = match_rule_elements(&one_doc, selector);
        if doc_els.iter().any(|el| {
            is_inline_ignored(
                &ElementIgnoreProbe {
                    rule: rule_id,
                    line: el.source_line(),
                },
                ig,
            )
        }) {
            return true;
        }
    }
    false
}

/// Extend a deleted declaration's end offset past any trailing same-line CSS
/// comment(s) (`/* ... */`) that belong solely to this declaration (i.e. only
/// horizontal whitespace and single-line `/* ... */` comments remain before
/// `\r`, `\n`, `}`, or EOF, and none is an `impeccable-*` directive comment).
fn extend_decl_end_past_trailing_line_comment(source: &str, end: usize) -> usize {
    let bytes = source.as_bytes();
    let mut cur = end;
    let mut last_comment_end = end;
    loop {
        let mut ws = cur;
        while ws < bytes.len() && (bytes[ws] == b' ' || bytes[ws] == b'\t') {
            ws += 1;
        }
        if ws + 1 < bytes.len() && bytes[ws] == b'/' && bytes[ws + 1] == b'*' {
            let Some(close_rel) = source[ws + 2..].find("*/") else {
                return end;
            };
            let comment_body = &source[ws + 2..ws + 2 + close_rel];
            // Never consume multi-line block comments or `impeccable-*` directive comments.
            if comment_body.contains('\n')
                || comment_body.contains('\r')
                || comment_body.to_ascii_lowercase().contains("impeccable-")
            {
                return end;
            }
            cur = ws + 2 + close_rel + 2;
            last_comment_end = cur;
        } else {
            // Only consume the trailing comment(s) if nothing else follows on this line
            // (or only a closing `}` on a single-line rule).
            if last_comment_end > end
                && (ws >= bytes.len()
                    || bytes[ws] == b'\n'
                    || bytes[ws] == b'\r'
                    || bytes[ws] == b'}')
            {
                return last_comment_end;
            }
            return end;
        }
    }
}

/// Expand a deleted whole CSS rule (`rule_start..rule_end`) to consume:
/// 1. Its full line(s) via `expand_whole_line_deletion`.
/// 2. Any single-line comment immediately above it (no blank line between them,
///    preceded by a blank line / `{` / SOF, not a directive or section banner).
/// 3. One duplicate blank line if both sides would otherwise leave consecutive blank lines.
fn expand_css_rule_deletion(source: &str, rule_start: usize, rule_end: usize) -> (usize, usize) {
    let (mut start, mut end) = expand_whole_line_deletion(source, rule_start, rule_end);
    // 1. Pull in a single-line header comment directly attached to this rule.
    if start > 0 && source.as_bytes()[start - 1] == b'\n' {
        let prev_end = start - 1;
        let prev_line_start = source[..prev_end].rfind('\n').map_or(0, |i| i + 1);
        let prev_trimmed = source[prev_line_start..prev_end].trim();
        let is_single_line_comment = prev_trimmed.starts_with("/*")
            && prev_trimmed.ends_with("*/")
            && !prev_trimmed[2..prev_trimmed.len() - 2].contains("*/");
        let lower_comment = prev_trimmed.to_ascii_lowercase();
        let is_banner_or_directive = lower_comment.contains("impeccable-")
            || prev_trimmed.contains("===")
            || prev_trimmed.contains("---")
            || prev_trimmed.contains("***")
            || {
                let inner = lower_comment
                    .trim_start_matches("/*")
                    .trim_end_matches("*/")
                    .trim();
                let last_word = inner.split_whitespace().last().unwrap_or("");
                matches!(
                    last_word,
                    "elements"
                        | "styles"
                        | "rules"
                        | "section"
                        | "sections"
                        | "effects"
                        | "animations"
                        | "utilities"
                        | "helpers"
                        | "variants"
                        | "states"
                        | "classes"
                        | "components"
                )
            };
        let preceded_by_boundary = if prev_line_start == 0 {
            true
        } else {
            let above_end = prev_line_start - 1;
            let above_start = source[..above_end].rfind('\n').map_or(0, |i| i + 1);
            let above_trimmed = source[above_start..above_end].trim();
            above_trimmed.is_empty() || above_trimmed.ends_with('{')
        };
        if is_single_line_comment && !is_banner_or_directive && preceded_by_boundary {
            start = prev_line_start;
        }
    }
    // 2. Collapse consecutive blank lines left behind by rule deletion.
    let before_is_blank_or_open = if start == 0 {
        true
    } else if source.as_bytes()[start - 1] == b'\n' {
        let prev_end = start - 1;
        let prev_start = source[..prev_end].rfind('\n').map_or(0, |i| i + 1);
        let t = source[prev_start..prev_end].trim();
        t.is_empty() || t.ends_with('{')
    } else {
        false
    };
    if before_is_blank_or_open && end < source.len() {
        let bytes = source.as_bytes();
        let mut probe = end;
        while probe < bytes.len() && (bytes[probe] == b' ' || bytes[probe] == b'\t') {
            probe += 1;
        }
        if probe < bytes.len() && bytes[probe] == b'\r' {
            probe += 1;
        }
        if probe < bytes.len() && bytes[probe] == b'\n' {
            end = probe + 1;
        }
    }
    (start, end)
}

/// Join remaining comma-separated CSS layers while preserving original multi-line
/// indentation when `original_value` spanned multiple lines (avoids needless reflow, R2 #21).
fn format_preserved_layer_list(original_value: &str, kept: &[String]) -> String {
    if kept.len() <= 1 || !original_value.contains('\n') {
        return kept.join(", ");
    }
    // Detect indentation of subsequent lines in the original multi-line declaration value.
    let indent = original_value
        .lines()
        .skip(1)
        .find(|ln| !ln.trim().is_empty())
        .map(|ln| {
            let ws_len = ln.len() - ln.trim_start_matches([' ', '\t']).len();
            &ln[..ws_len]
        })
        .unwrap_or("  ");
    kept.join(&format!(",\n{indent}"))
}

fn push_decl_delete(
    source: &str,
    decl: &CssDeclSpan,
    rule_id: &str,
    action: &str,
    detail: String,
    edits: &mut Vec<SpanEdit>,
) {
    let extended_end = extend_decl_end_past_trailing_line_comment(source, decl.full_end);
    let (start, mut end) = expand_whole_line_deletion(source, decl.full_start, extended_end);
    // Avoid leaving double spaces on single-line CSS rules when deleting a middle declaration.
    if start == decl.full_start && end == extended_end {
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

/// Parse a CSS color token, also extracting the fallback value inside
/// `var(--name, <fallback>)` (common in Framer and design-system tokens, #34).
pub fn parse_color_or_var_fallback(raw: &str) -> Option<Rgba> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(c) = parse_any_color(Some(trimmed)) {
        return Some(c);
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(start) = lower.find("var(") {
        let rest = &trimmed[start + 4..];
        let mut depth = 1usize;
        let mut comma_pos = None;
        let mut end_pos = rest.len();
        for (i, ch) in rest.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end_pos = i;
                        break;
                    }
                }
                ',' if depth == 1 && comma_pos.is_none() => {
                    comma_pos = Some(i);
                }
                _ => {}
            }
        }
        if let Some(cp) = comma_pos {
            let fallback = rest[cp + 1..end_pos].trim();
            return parse_color_or_var_fallback(fallback);
        }
    }
    None
}

/// WCAG contrast ratio between two opaque colors (1.0 .. 21.0).
pub fn contrast_ratio(a: &Rgba, b: &Rgba) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Format an `Rgba` color as `#rrggbb`.
pub fn format_color_hex(c: &Rgba) -> String {
    let r = c.r.round().clamp(0.0, 255.0) as u8;
    let g = c.g.round().clamp(0.0, 255.0) as u8;
    let b = c.b.round().clamp(0.0, 255.0) as u8;
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Approximate `Rgba` for common Tailwind v3/v4 named palette color tokens
/// (e.g. `white`, `black`, `slate-900`, `indigo-400`, `amber-500`, `[#E5B962]`).
pub fn parse_tailwind_color_spec(spec: &str) -> Option<Rgba> {
    let (base, alpha_opt) = match spec.split_once('/') {
        Some((b, a)) => (b, a.parse::<f64>().ok().map(|p| (p / 100.0).clamp(0.0, 1.0))),
        None => (spec, None),
    };
    let mut color = if let Some(arb) = base.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        parse_color_or_var_fallback(&arb.replace('_', " "))?
    } else {
        let hex = match base {
            "white" => "#ffffff",
            "black" => "#000000",
            "slate-50" | "gray-50" | "zinc-50" | "neutral-50" | "stone-50" => "#f8fafc",
            "slate-100" | "gray-100" | "zinc-100" | "neutral-100" | "stone-100" => "#f1f5f9",
            "slate-200" | "gray-200" | "zinc-200" | "neutral-200" | "stone-200" => "#e2e8f0",
            "slate-300" | "gray-300" | "zinc-300" | "neutral-300" | "stone-300" => "#cbd5e1",
            "slate-400" | "gray-400" | "zinc-400" | "neutral-400" | "stone-400" => "#94a3b8",
            "slate-500" | "gray-500" | "zinc-500" | "neutral-500" | "stone-500" => "#64748b",
            "slate-600" | "gray-600" | "zinc-600" | "neutral-600" | "stone-600" => "#475569",
            "slate-700" | "gray-700" | "zinc-700" | "neutral-700" | "stone-700" => "#334155",
            "slate-800" | "gray-800" | "zinc-800" | "neutral-800" | "stone-800" => "#1e293b",
            "slate-900" | "gray-900" | "zinc-900" | "neutral-900" | "stone-900" => "#0f172a",
            "slate-950" | "gray-950" | "zinc-950" | "neutral-950" | "stone-950" => "#020617",
            "red-300" => "#fca5a5", "red-400" => "#f87171", "red-500" => "#ef4444", "red-600" => "#dc2626", "red-700" => "#b91c1c",
            "orange-300" => "#fdba74", "orange-400" => "#fb923c", "orange-500" => "#f97316", "orange-600" => "#ea580c", "orange-700" => "#c2410c",
            "amber-200" => "#fde68a", "amber-300" => "#fcd34d", "amber-400" => "#fbbf24", "amber-500" => "#f59e0b", "amber-600" => "#d97706", "amber-700" => "#b45309",
            "yellow-300" => "#fde047", "yellow-400" => "#facc15", "yellow-500" => "#eab308", "yellow-600" => "#ca8a04",
            "lime-300" => "#bef264", "lime-400" => "#a3e635", "lime-500" => "#84cc16", "lime-600" => "#65a30d",
            "green-300" => "#86efac", "green-400" => "#4ade80", "green-500" => "#22c55e", "green-600" => "#16a34a", "green-700" => "#15803d",
            "emerald-300" => "#6ee7b7", "emerald-400" => "#34d399", "emerald-500" => "#10b981", "emerald-600" => "#059669", "emerald-700" => "#047857",
            "teal-300" => "#5eead4", "teal-400" => "#2dd4bf", "teal-500" => "#14b8a6", "teal-600" => "#0d9488", "teal-700" => "#0f766e",
            "cyan-300" => "#67e8f9", "cyan-400" => "#22d3ee", "cyan-500" => "#06b6d4", "cyan-600" => "#0891b2", "cyan-700" => "#0e7490",
            "sky-300" => "#7dd3fc", "sky-400" => "#38bdf8", "sky-500" => "#0ea5e9", "sky-600" => "#0284c7", "sky-700" => "#0369a1",
            "blue-300" => "#93c5fd", "blue-400" => "#60a5fa", "blue-500" => "#3b82f6", "blue-600" => "#2563eb", "blue-700" => "#1d4ed8",
            "indigo-300" => "#a5b4fc", "indigo-400" => "#818cf8", "indigo-500" => "#6366f1", "indigo-600" => "#4f46e5", "indigo-700" => "#4338ca",
            "violet-300" => "#c4b5fd", "violet-400" => "#a78bfa", "violet-500" => "#8b5cf6", "violet-600" => "#7c3aed", "violet-700" => "#6d28d9",
            "purple-300" => "#d8b4fe", "purple-400" => "#c084fc", "purple-500" => "#a855f7", "purple-600" => "#9333ea", "purple-700" => "#7e22ce",
            "fuchsia-300" => "#f0abfc", "fuchsia-400" => "#e879f9", "fuchsia-500" => "#d946ef", "fuchsia-600" => "#c026d3",
            "pink-300" => "#f9a8d4", "pink-400" => "#f472b6", "pink-500" => "#ec4899", "pink-600" => "#db2777", "pink-700" => "#be185d",
            "rose-300" => "#fda4af", "rose-400" => "#fb7185", "rose-500" => "#f43f5e", "rose-600" => "#e11d48", "rose-700" => "#be123c",
            _ => return None,
        };
        parse_any_color(Some(hex))?
    };
    if let Some(a) = alpha_opt {
        color.a = Some(a);
    }
    Some(color)
}

fn split_tailwind_color_alpha(spec: &str) -> (&str, Option<f64>) {
    if spec.starts_with('[') {
        if let Some(close) = spec.rfind(']') {
            let base = &spec[..=close];
            let alpha = spec[close + 1..]
                .strip_prefix('/')
                .and_then(|a| a.parse::<f64>().ok().map(|p| (p / 100.0).clamp(0.0, 1.0)));
            return (base, alpha);
        }
        return (spec, None);
    }
    match spec.split_once('/') {
        Some((b, a)) => (b, a.parse::<f64>().ok().map(|p| (p / 100.0).clamp(0.0, 1.0))),
        None => (spec, None),
    }
}

/// Resolve a Tailwind color utility token (`indigo-400`, `[#E5B962]`, `[hsl(var(--primary))]`,
/// or a theme token such as `primary` backed by `.text-primary { color: hsl(var(--primary)); }`)
/// against `rules`.
pub fn parse_tailwind_color_spec_with_rules(spec: &str, rules: &[CssRuleSpan]) -> Option<Rgba> {
    if let Some(c) = parse_tailwind_color_spec(spec) {
        return Some(c);
    }
    let (base, alpha_opt) = split_tailwind_color_alpha(spec);
    let mut color = if let Some(arb) = base.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        parse_color_with_rules(&arb.replace('_', " "), rules)?
    } else if !rules.is_empty() && !base.is_empty() {
        let target_cls = format!(".text-{base}");
        let mut resolved: Option<Rgba> = None;
        let mut has_bare_utility = false;
        for r in rules {
            // Check every rule referencing `.text-{base}` (including `.dark .text-primary`,
            // `.text-primary:hover`, or `@media (prefers-color-scheme: dark) { .text-primary { ... } }`);
            // if any rule gives `.text-{base}` a different or unresolvable color, refuse to emit
            // `text-{base}`. Also require at least one bare `.text-{base}` utility definition so
            // hover-only or ancestor-scoped rules like `.text-primary:hover` never pass alone.
            let mentions_cls = count_ident_occurrences(&r.selector, &target_cls) > 0;
            if !mentions_cls {
                continue;
            }
            let is_bare_utility = split_top_level_commas(&r.selector)
                .iter()
                .any(|part| part.trim() == target_cls);
            for d in &r.decls {
                if d.prop_lower != "color" || is_transparent_color_value(&d.value_raw) {
                    continue;
                }
                let Some(c) = parse_color_with_rule_context(&d.value_raw, Some(r), rules) else {
                    return None;
                };
                if is_bare_utility {
                    has_bare_utility = true;
                }
                match resolved {
                    None => resolved = Some(c),
                    Some(prev) => {
                        if (prev.r - c.r).abs() > 1.0
                            || (prev.g - c.g).abs() > 1.0
                            || (prev.b - c.b).abs() > 1.0
                            || (prev.alpha_or_one() - c.alpha_or_one()).abs() > 0.02
                        {
                            return None;
                        }
                    }
                }
            }
        }
        if !has_bare_utility {
            return None;
        }
        resolved?
    } else {
        return None;
    };
    if let Some(a) = alpha_opt {
        color.a = Some(a);
    }
    Some(color)
}

fn normalize_css_var_value(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

enum CustomPropLookup<'a> {
    Resolved(&'a str),
    Ambiguous,
    NotFound,
}

fn lookup_custom_prop_raw<'a>(
    var_name: &str,
    local_rule: Option<&'a CssRuleSpan>,
    rules: &'a [CssRuleSpan],
) -> CustomPropLookup<'a> {
    if let Some(local) = local_rule {
        if let Some(d) = local.decls.iter().rev().find(|d| d.prop_raw == var_name) {
            let trimmed = d.value_raw.trim();
            if !trimmed.is_empty() {
                return CustomPropLookup::Resolved(trimmed);
            }
        }
    }
    // Check EVERY rule (both global/theme and scoped component rules) with exact
    // case-sensitive custom-property matching: if any scoped or theme rule overrides
    // `var_name` with a different value, refuse to guess (`Ambiguous`).
    let mut unique_val: Option<(&'a str, String)> = None;
    for r in rules {
        for d in &r.decls {
            if d.prop_raw != var_name {
                continue;
            }
            let trimmed = d.value_raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let norm = normalize_css_var_value(trimmed);
            match &unique_val {
                None => unique_val = Some((trimmed, norm)),
                Some((_, prev_norm)) if *prev_norm != norm => {
                    return CustomPropLookup::Ambiguous;
                }
                _ => {}
            }
        }
    }
    match unique_val {
        Some((val, _)) => CustomPropLookup::Resolved(val),
        None => CustomPropLookup::NotFound,
    }
}

fn expand_css_vars_inner(
    raw: &str,
    local_rule: Option<&CssRuleSpan>,
    rules: &[CssRuleSpan],
    depth: usize,
    visiting: &mut Vec<String>,
) -> Option<String> {
    if depth > 4 {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    if !lower.contains("var(") {
        return Some(raw.to_string());
    }
    let mut out = String::with_capacity(raw.len());
    let mut cursor = 0usize;
    while cursor < raw.len() {
        let rem_lower = &lower[cursor..];
        let Some(rel_start) = rem_lower.find("var(") else {
            out.push_str(&raw[cursor..]);
            break;
        };
        let var_start = cursor + rel_start;
        // Make sure `var(` is not part of a longer identifier like `myvar(`.
        if var_start > cursor {
            let prev_ch = raw[..var_start].chars().next_back().unwrap_or(' ');
            if prev_ch.is_ascii_alphanumeric() || prev_ch == '-' || prev_ch == '_' {
                out.push_str(&raw[cursor..var_start + 4]);
                cursor = var_start + 4;
                continue;
            }
        }
        out.push_str(&raw[cursor..var_start]);
        let content_start = var_start + 4;
        let rest = &raw[content_start..];
        let mut paren_depth = 1usize;
        let mut comma_pos = None;
        let mut close_rel = None;
        for (i, ch) in rest.char_indices() {
            match ch {
                '(' => paren_depth += 1,
                ')' => {
                    paren_depth -= 1;
                    if paren_depth == 0 {
                        close_rel = Some(i);
                        break;
                    }
                }
                ',' if paren_depth == 1 && comma_pos.is_none() => {
                    comma_pos = Some(i);
                }
                _ => {}
            }
        }
        let close_rel = close_rel?;
        let (name_slice, fallback_slice) = match comma_pos {
            Some(cp) => (&rest[..cp], Some(rest[cp + 1..close_rel].trim())),
            None => (&rest[..close_rel], None),
        };
        let var_name = name_slice.trim().to_string();
        if !var_name.starts_with("--") || visiting.iter().any(|v| v == &var_name) {
            return None;
        }
        let expanded = match lookup_custom_prop_raw(&var_name, local_rule, rules) {
            CustomPropLookup::Resolved(val) => {
                visiting.push(var_name);
                let res = expand_css_vars_inner(val, local_rule, rules, depth + 1, visiting);
                visiting.pop();
                res?
            }
            CustomPropLookup::Ambiguous => {
                // Multi-theme or conflicting definitions: the browser will resolve one
                // of those definitions (not the var() fallback), so refuse to guess.
                return None;
            }
            CustomPropLookup::NotFound => {
                let fb = fallback_slice?;
                if fb.is_empty() {
                    return None;
                }
                expand_css_vars_inner(fb, local_rule, rules, depth + 1, visiting)?
            }
        };
        out.push_str(&expanded);
        cursor = content_start + close_rel + 1;
    }
    Some(out)
}

fn expand_css_vars_in_value(
    raw: &str,
    local_rule: Option<&CssRuleSpan>,
    rules: &[CssRuleSpan],
) -> Option<String> {
    let mut visiting = Vec::new();
    expand_css_vars_inner(raw.trim(), local_rule, rules, 0, &mut visiting)
}

fn parse_color_with_rule_context(
    raw: &str,
    local_rule: Option<&CssRuleSpan>,
    rules: &[CssRuleSpan],
) -> Option<Rgba> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(c) = parse_any_color(Some(trimmed)) {
        return Some(c);
    }
    if trimmed.to_ascii_lowercase().contains("var(") {
        if let Some(expanded) = expand_css_vars_in_value(trimmed, local_rule, rules) {
            if let Some(c) = parse_any_color(Some(&expanded)) {
                return Some(c);
            }
        }
    }
    None
}

fn parse_color_with_rules(raw: &str, rules: &[CssRuleSpan]) -> Option<Rgba> {
    parse_color_with_rule_context(raw, None, rules)
}

fn resolve_gradient_decl_value<'a>(
    raw: &'a str,
    rule: &CssRuleSpan,
    rules: &[CssRuleSpan],
) -> Option<std::borrow::Cow<'a, str>> {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("gradient(") {
        return Some(std::borrow::Cow::Borrowed(raw));
    }
    if lower.contains("var(") {
        let expanded = expand_css_vars_in_value(raw, Some(rule), rules)?;
        if expanded.to_ascii_lowercase().contains("gradient(") {
            return Some(std::borrow::Cow::Owned(expanded));
        }
    }
    None
}

enum AncBg {
    Solid(Rgba),
    Unresolved,
    None,
}

fn is_non_color_tw_bg_utility(spec: &str) -> bool {
    matches!(
        spec,
        "transparent"
            | "none"
            | "current"
            | "inherit"
            | "cover"
            | "contain"
            | "auto"
            | "center"
            | "top"
            | "bottom"
            | "left"
            | "right"
            | "left-top"
            | "left-bottom"
            | "right-top"
            | "right-bottom"
            | "fixed"
            | "local"
            | "scroll"
            | "no-repeat"
            | "repeat"
            | "repeat-x"
            | "repeat-y"
            | "repeat-round"
            | "repeat-space"
    ) || spec.starts_with("clip-")
        || spec.starts_with("origin-")
        || spec.starts_with("opacity-")
        || spec.starts_with("blend-")
        || spec.starts_with("[length:")
        || spec.starts_with("[size:")
        || spec.starts_with("[position:")
}

fn element_own_bg_probe(el: &StaticElement<'_>, rules: &[CssRuleSpan]) -> AncBg {
    // Synthesized PascalCase component wrapper (e.g. `<ThemeCard>`) or sibling CSS Module
    // wrapper whose real background lives elsewhere: never read through it.
    if el.get_attribute("data-impeccable-unknown-bg").is_some() {
        return AncBg::Unresolved;
    }

    // If this ancestor carries conditionally toggled classes (e.g. `flag ? styles.day : styles.night`),
    // and ANY of those conditional classes sets a background (via CSS rule or Tailwind `bg-*`),
    // treat the surface as unresolved rather than trusting whichever branch won cascade order.
    if let Some(cond_attr) = el.get_attribute("data-impeccable-cond-classes") {
        let cond_tokens: HashSet<&str> = cond_attr.split_whitespace().collect();
        if !cond_tokens.is_empty() {
            for tok in &cond_tokens {
                if let Some(spec) = tok.strip_prefix("bg-") {
                    if !is_non_color_tw_bg_utility(spec) {
                        return AncBg::Unresolved;
                    }
                }
            }
            for r in rules {
                let sets_bg = r
                    .decls
                    .iter()
                    .any(|d| matches!(d.prop_lower.as_str(), "background" | "background-color"));
                if !sets_bg {
                    continue;
                }
                let anchors =
                    impeccable_detect::css_graph::extract_single_selector_anchors(&r.selector);
                if anchors.iter().any(|a| cond_tokens.contains(a.as_str())) {
                    return AncBg::Unresolved;
                }
            }
        }
    }

    let is_text_clipped = el
        .style()
        .get("backgroundClip")
        .is_some_and(|v| v.eq_ignore_ascii_case("text"))
        || el
            .style()
            .get("webkitBackgroundClip")
            .is_some_and(|v| v.eq_ignore_ascii_case("text"));

    // Any ancestor painting a gradient or image covers lower ancestors with an unproven surface.
    if !is_text_clipped {
        if let Some(bg_img) = el.style().get("backgroundImage") {
            let lower = bg_img.to_ascii_lowercase();
            if lower.contains("gradient(") || lower.contains("url(") {
                return AncBg::Unresolved;
            }
        }
    }
    if let Some(raw) = el.style().get("backgroundColor") {
        let lower = raw.trim().to_ascii_lowercase();
        if !lower.is_empty()
            && !matches!(
                lower.as_str(),
                "transparent" | "none" | "initial" | "inherit" | "unset" | "rgba(0, 0, 0, 0)" | "rgba(0,0,0,0)"
            )
        {
            if let Some(c) = parse_color_with_rules(raw, rules) {
                let alpha = c.alpha_or_one();
                if alpha >= 0.85 {
                    return AncBg::Solid(c);
                } else if alpha > 0.05 {
                    return AncBg::Unresolved;
                }
            } else {
                return AncBg::Unresolved;
            }
        }
    }
    if let Some(style_attr) = el.get_attribute("style") {
        for d in crate::css_spans::parse_inline_decls_spanned(style_attr, 0) {
            let val_lower = d.value_raw.trim().to_ascii_lowercase();
            if matches!(d.prop_lower.as_str(), "background" | "background-image")
                && !is_text_clipped
                && (val_lower.contains("gradient(") || val_lower.contains("url("))
            {
                return AncBg::Unresolved;
            }
            if matches!(d.prop_lower.as_str(), "background-color" | "background")
                && !val_lower.is_empty()
                && !matches!(
                    val_lower.as_str(),
                    "transparent" | "none" | "initial" | "inherit" | "unset"
                )
            {
                if let Some(c) = parse_color_with_rules(&d.value_raw, rules) {
                    let alpha = c.alpha_or_one();
                    if alpha >= 0.85 {
                        return AncBg::Solid(c);
                    } else if alpha > 0.05 {
                        return AncBg::Unresolved;
                    }
                } else {
                    return AncBg::Unresolved;
                }
            }
        }
    }
    if let Some(cls) = el.get_attribute("class") {
        let has_clip_text_cls = cls.split_whitespace().any(|t| t == "bg-clip-text");
        for tok in cls.split_whitespace() {
            if tok.contains(':') {
                continue;
            }
            if !has_clip_text_cls
                && (tok.starts_with("bg-gradient-to-")
                    || tok.starts_with("bg-linear-to-")
                    || tok.starts_with("bg-radial")
                    || tok.starts_with("bg-conic")
                    || tok.starts_with("bg-[linear-gradient(")
                    || tok.starts_with("bg-[radial-gradient(")
                    || tok.starts_with("bg-[url("))
            {
                return AncBg::Unresolved;
            }
            if let Some(spec) = tok.strip_prefix("bg-") {
                if is_non_color_tw_bg_utility(spec) {
                    continue;
                }
                if let Some(c) = parse_tailwind_color_spec(spec) {
                    let alpha = c.alpha_or_one();
                    if alpha >= 0.85 {
                        return AncBg::Solid(c);
                    } else if alpha > 0.05 {
                        return AncBg::Unresolved;
                    }
                } else {
                    // Unrecognized Tailwind color token (e.g. `bg-background`, `bg-card`):
                    // cannot prove the background color statically.
                    return AncBg::Unresolved;
                }
            }
        }
    }
    AncBg::None
}

fn element_own_bg_color(el: &StaticElement<'_>, rules: &[CssRuleSpan]) -> Option<Rgba> {
    match element_own_bg_probe(el, rules) {
        AncBg::Solid(c) => Some(c),
        _ => None,
    }
}

fn is_fullbleed_backdrop_sibling(sib: &StaticElement<'_>, rules: &[CssRuleSpan]) -> bool {
    if !sib.children().is_empty() || !sib.text_content().trim().is_empty() {
        return false;
    }
    let Some(cls) = sib.get_attribute("class") else {
        return false;
    };
    let lower = cls.to_ascii_lowercase();
    if lower.contains("grid") {
        return false;
    }
    let mut has_abs = false;
    let mut has_inset0 = false;
    let mut has_opaque_backdrop_bg = false;
    for tok in cls.split_whitespace() {
        if tok == "absolute" || tok == "fixed" {
            has_abs = true;
        } else if tok == "inset-0" {
            has_inset0 = true;
        } else if matches!(
            tok,
            "opacity-0" | "opacity-5" | "opacity-10" | "opacity-15" | "opacity-20"
        ) || tok
            .strip_prefix("opacity-[")
            .and_then(|s| s.strip_suffix(']'))
            .and_then(|n| n.parse::<f64>().ok())
            .is_some_and(|o| o <= 0.25)
        {
            return false;
        } else if !tok.contains(':')
            && (tok.starts_with("bg-gradient-to-")
                || tok.starts_with("bg-linear-to-")
                || tok.starts_with("bg-[linear-gradient(")
                || tok.starts_with("bg-[radial-gradient(")
                || tok.starts_with("bg-[url("))
        {
            has_opaque_backdrop_bg = true;
        } else if let Some(spec) = tok.strip_prefix("bg-") {
            if !tok.contains(':')
                && !is_non_color_tw_bg_utility(spec)
                && parse_tailwind_color_spec_with_rules(spec, rules)
                    .is_some_and(|c| c.alpha_or_one() >= 0.6)
            {
                has_opaque_backdrop_bg = true;
            }
        }
    }
    has_abs && has_inset0 && has_opaque_backdrop_bg
}

/// Explicitly authored text color on `el` via Tailwind `text-*` class or inline
/// `style="color: ..."` (ignoring UA default computed `rgb(0, 0, 0)`).
fn element_authored_text_color(el: &StaticElement<'_>, rules: &[CssRuleSpan]) -> Option<Rgba> {
    if let Some(style_attr) = el.get_attribute("style") {
        for d in crate::css_spans::parse_inline_decls_spanned(style_attr, 0) {
            if d.prop_lower == "color" && !is_transparent_color_value(&d.value_raw) {
                if let Some(c) = parse_color_with_rules(&d.value_raw, rules) {
                    if c.alpha_or_one() >= 0.5 {
                        return Some(c);
                    }
                }
            }
        }
    }
    if let Some(cls) = el.get_attribute("class") {
        for tok in cls.split_whitespace() {
            if tok.contains(':') {
                continue;
            }
            if let Some(spec) = tok.strip_prefix("text-") {
                if !matches!(
                    spec,
                    "transparent" | "current" | "inherit" | "left" | "center" | "right" | "justify"
                        | "xs" | "sm" | "base" | "lg" | "xl" | "2xl" | "3xl" | "4xl" | "5xl" | "6xl" | "7xl" | "8xl" | "9xl"
                        | "wrap" | "nowrap" | "balance" | "pretty" | "ellipsis" | "clip"
                ) {
                    if let Some(c) = parse_tailwind_color_spec_with_rules(spec, rules) {
                        if c.alpha_or_one() >= 0.5 {
                            return Some(c);
                        }
                    }
                }
            }
        }
    }
    None
}

/// Like [`resolve_bg_for_text`], but NEVER falls back to the browser's implicit
/// white canvas (`#ffffff`) when no ancestor explicitly declares a solid background.
/// Required for synthesized standalone component DOMs (`REN-2876`), where the
/// synthetic `<body>` wrapper has no knowledge of `layout.tsx` / `globals.css`.
fn resolve_explicit_bg_for_text(
    el: &StaticElement<'_>,
    rules: &[CssRuleSpan],
) -> Option<Rgba> {
    resolve_bg_for_text_inner(el, rules, false)
}

/// Resolve a **proven** opaque background color behind `el` for text readability checks.
/// Returns `None` whenever an ancestor paints a gradient/image/unresolvable custom color,
/// an ancestor contains a full-bleed positioned backdrop sibling, the resolved background
/// contradicts an explicitly authored ancestor ink color (e.g. `text-white` on `#ffffff`),
/// or the background cannot be resolved (R8 #37: skip rather than guess).
pub fn resolve_bg_for_text(
    el: &StaticElement<'_>,
    rules: &[CssRuleSpan],
) -> Option<Rgba> {
    resolve_bg_for_text_inner(el, rules, true)
}

fn resolve_bg_for_text_inner(
    el: &StaticElement<'_>,
    rules: &[CssRuleSpan],
    allow_default_canvas: bool,
) -> Option<Rgba> {
    if el.get_attribute("data-impeccable-unknown-bg").is_some() {
        return None;
    }
    let mut resolved: Option<Rgba> = None;
    let mut child_id = el.id();
    let mut cur = el.parent_element();
    while let Some(anc) = cur {
        if anc
            .children()
            .iter()
            .any(|sib| sib.id() != child_id && is_fullbleed_backdrop_sibling(sib, rules))
        {
            return None;
        }
        match element_own_bg_probe(&anc, rules) {
            AncBg::Solid(c) => {
                resolved = Some(c);
                break;
            }
            AncBg::Unresolved => return None,
            AncBg::None => {}
        }
        child_id = anc.id();
        cur = anc.parent_element();
    }
    let bg = match resolved {
        Some(c) => c,
        None if allow_default_canvas => {
            let parent = el.parent_element()?;
            let info = resolve_background_info(&parent, None);
            if info.unresolved {
                return None;
            }
            info.color?
        }
        None => return None,
    };
    // Sanity check: if an explicitly authored ancestor ink color (e.g. `h2.text-white`)
    // would be virtually invisible against `bg` (< 2.0:1), a non-ancestor backdrop layer
    // is painting behind this section, so `bg` is not the true visual surface.
    let mut anc_cur = el.parent_element();
    while let Some(anc) = anc_cur {
        if let Some(ink) = element_authored_text_color(&anc, rules) {
            if contrast_ratio(&ink, &bg) < 2.0 {
                return None;
            }
            break;
        }
        anc_cur = anc.parent_element();
    }
    Some(bg)
}

fn element_explicit_text_color(el: &StaticElement<'_>, rules: &[CssRuleSpan]) -> Option<Rgba> {
    if let Some(raw) = el.style().get("color") {
        if !is_transparent_color_value(raw) {
            if let Some(c) = parse_color_with_rules(raw, rules) {
                if c.alpha_or_one() >= 0.5 {
                    return Some(c);
                }
            }
        }
    }
    if let Some(cls) = el.get_attribute("class") {
        for tok in cls.split_whitespace() {
            if tok.contains(':') {
                continue;
            }
            if let Some(spec) = tok.strip_prefix("text-") {
                if !matches!(
                    spec,
                    "transparent" | "current" | "inherit" | "left" | "center" | "right" | "justify"
                        | "xs" | "sm" | "base" | "lg" | "xl" | "2xl" | "3xl" | "4xl" | "5xl" | "6xl" | "7xl" | "8xl" | "9xl"
                        | "wrap" | "nowrap" | "balance" | "pretty" | "ellipsis" | "clip"
                ) {
                    if let Some(c) = parse_tailwind_color_spec(spec) {
                        if c.alpha_or_one() >= 0.5 {
                            return Some(c);
                        }
                    }
                }
            }
        }
    }
    None
}

/// Walk `el`'s ancestors to find an explicitly declared inherited text color.
pub fn resolve_inherited_text_color(
    el: &StaticElement<'_>,
    rules: &[CssRuleSpan],
) -> Option<Rgba> {
    let mut cur = el.parent_element();
    while let Some(anc) = cur {
        if let Some(c) = element_explicit_text_color(&anc, rules) {
            return Some(c);
        }
        cur = anc.parent_element();
    }
    None
}

/// Minimum WCAG contrast threshold for `el` (3.0 for large headings/bold >= 18.66px, else 4.5).
pub fn min_text_contrast_for_element(el: &StaticElement<'_>) -> f64 {
    min_text_contrast_for_element_with_rules(el, &[])
}

/// Minimum WCAG contrast threshold for `el`, also honoring explicit small `font-size`
/// rules in `rules` (e.g. `.caption { font-size: 12px }` or `16px` on a `<span>` inside `<h1>`).
pub fn min_text_contrast_for_element_with_rules(
    el: &StaticElement<'_>,
    rules: &[CssRuleSpan],
) -> f64 {
    if matches!(el.tag_lower().as_str(), "h1" | "h2" | "h3") {
        return 3.0;
    }
    let fs = pf0(sv(el.style(), "fontSize"));
    let fw = sv(el.style(), "fontWeight");
    let bold = fw.eq_ignore_ascii_case("bold") || pf0(fw) >= 600.0;
    if fs >= 24.0 || (fs >= 18.66 && bold) {
        return 3.0;
    }
    let has_resolved_small_font_size = fs > 0.0 && (fs - 16.0).abs() > 0.01 && fs < 18.66;
    let has_explicit_small_font_class = el.get_attribute("class").is_some_and(|cls| {
        cls.split_whitespace().any(|t| {
            let b = t.rsplit(':').next().unwrap_or(t);
            matches!(b, "text-xs" | "text-sm" | "text-base" | "text-lg")
        })
    });
    let has_explicit_inline_font_size = el
        .get_attribute("style")
        .is_some_and(|s| s.to_ascii_lowercase().contains("font-size"));
    let has_css_small_font_size = !rules.is_empty()
        && el.get_attribute("class").is_some_and(|cls| {
            let cls_set: HashSet<&str> = cls.split_whitespace().collect();
            rules.iter().any(|r| {
                let sets_small_fs = r.decls.iter().any(|d| {
                    d.prop_lower == "font-size"
                        && css_length_to_px(&d.value_raw).is_some_and(|px| px > 0.0 && px < 18.66)
                });
                if !sets_small_fs {
                    return false;
                }
                split_top_level_commas(&r.selector).iter().any(|part| {
                    let last = part
                        .split(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~'))
                        .filter(|s| !s.is_empty())
                        .last()
                        .unwrap_or("");
                    last.split('.').skip(1).any(|c| {
                        let clean = c.split([':', '[']).next().unwrap_or("");
                        !clean.is_empty() && cls_set.contains(clean)
                    })
                })
            })
        });
    if !has_resolved_small_font_size
        && !has_explicit_small_font_class
        && !has_explicit_inline_font_size
        && !has_css_small_font_size
        && matches!(
            el.tag_lower().as_str(),
            "span" | "em" | "strong" | "b" | "i" | "mark" | "a"
        )
        && el
            .parent_element()
            .is_some_and(|p| matches!(p.tag_lower().as_str(), "h1" | "h2" | "h3"))
    {
        return 3.0;
    }
    if let Some(cls) = el.get_attribute("class") {
        if cls.split_whitespace().any(|t| {
            let b = t.rsplit(':').next().unwrap_or(t);
            matches!(b, "text-2xl" | "text-3xl" | "text-4xl" | "text-5xl" | "text-6xl" | "text-7xl" | "text-8xl" | "text-9xl")
        }) {
            return 3.0;
        }
    }
    4.5
}

fn extract_css_gradient_stops(
    rule: &CssRuleSpan,
    grad_val: &str,
    ctx: &CssRewriteCtx<'_>,
) -> Vec<Rgba> {
    let lower = grad_val.to_ascii_lowercase();
    let Some(g_idx) = lower.find("gradient(") else {
        return Vec::new();
    };
    let open = g_idx + "gradient(".len();
    let mut depth = 1usize;
    let mut close = grad_val.len();
    for (off, ch) in grad_val[open..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close = open + off;
                    break;
                }
            }
            _ => {}
        }
    }
    let inner = &grad_val[open..close];
    let mut out = Vec::new();
    for part in split_top_level_commas(inner) {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        for tok in split_shadow_tokens(trimmed) {
            if tok.eq_ignore_ascii_case("transparent") {
                continue;
            }
            if let Some(c) = parse_color_with_rule_context(tok, Some(rule), ctx.stylesheet_rules) {
                if c.alpha_or_one() >= 0.5 {
                    out.push(c);
                    break;
                }
            }
        }
    }
    // When a Tailwind rule expands `var(--tw-gradient-stops)` using `--tw-gradient-from`/`via`/`to`
    // declared on the same rule, extract those stop colors too so repainting picks the best stop.
    if out.is_empty() && lower.contains("--tw-gradient-stops") {
        for d in &rule.decls {
            if matches!(
                d.prop_lower.as_str(),
                "--tw-gradient-from" | "--tw-gradient-via" | "--tw-gradient-to"
            ) {
                for tok in split_shadow_tokens(d.value_raw.trim()) {
                    if let Some(c) =
                        parse_color_with_rule_context(tok, Some(rule), ctx.stylesheet_rules)
                    {
                        if c.alpha_or_one() >= 0.5 {
                            out.push(c);
                            break;
                        }
                    }
                }
            }
        }
    }
    out
}

/// Choose the gradient stop with the **best** WCAG contrast against `bg` meeting
/// `min_cr` (R8 #37, #39: prefer the higher-contrast stop, e.g. `#111` over `#828282`,
/// never the lightest or first stop blindly).
pub fn pick_readable_stop(stops: &[Rgba], bg: &Rgba, min_cr: f64) -> Option<Rgba> {
    stops
        .iter()
        .copied()
        .filter(|c| contrast_ratio(c, bg) >= min_cr)
        .max_by(|a, b| {
            contrast_ratio(a, bg)
                .partial_cmp(&contrast_ratio(b, bg))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
}

/// Returns `true` when `el` is an inline accent span inside a heading (`<h1>..<h4>`)
/// whose parent heading ALREADY carries a proven-readable explicit text color on `bg`.
pub fn parent_heading_has_proven_readable_ink(
    el: &StaticElement<'_>,
    bg: &Rgba,
    min_cr: f64,
    rules: &[CssRuleSpan],
) -> bool {
    let Some(parent) = el.parent_element() else {
        return false;
    };
    if !matches!(parent.tag_lower().as_str(), "h1" | "h2" | "h3" | "h4") {
        return false;
    }
    element_explicit_text_color(&parent, rules).is_some_and(|c| contrast_ratio(&c, bg) >= min_cr)
}

/// HSL lightness in `0.0..=1.0` for `c`.
pub fn color_hsl_lightness(c: &Rgba) -> f64 {
    let r = (c.r / 255.0).clamp(0.0, 1.0);
    let g = (c.g / 255.0).clamp(0.0, 1.0);
    let b = (c.b / 255.0).clamp(0.0, 1.0);
    0.5 * (r.max(g).max(b) + r.min(g).min(b))
}

/// Format an optional `"checked against #rrggbb"` note whenever `chosen` sits
/// at extreme lightness (HSL `> 85%` / `< 15%` or perceptual relative luminance
/// `>= 0.85` / `<= 0.03`, e.g. `#fff3b0` at luminance `0.89`), so reviewers see
/// the exact resolved surface contrast was verified against (R9 #38).
pub fn extreme_lightness_bg_note(chosen: &Rgba, bg: &Rgba) -> Option<String> {
    let l = color_hsl_lightness(chosen);
    let lum = relative_luminance(chosen);
    if l > 0.85 || l < 0.15 || lum >= 0.85 || lum <= 0.03 {
        Some(format!("checked against {}", format_color_hex(bg)))
    } else {
        None
    }
}

fn selector_has_theme_qualifier(selector: &str) -> bool {
    let lower = selector.to_ascii_lowercase();
    lower.contains(".dark")
        || lower.contains(".light")
        || lower.contains(".theme-")
        || lower.contains("[data-theme")
        || lower.contains("[data-color-scheme")
        || lower.contains("[data-mode")
}

/// In a multi-theme project (`.dark`, `[data-theme=...]`, `prefers-color-scheme`),
/// returns `true` if `el`'s effective background depends on a CSS custom property,
/// a `dark:bg-*` class, a literal-color theme override (`.dark .surface { background: #111 }`
/// or `@media (prefers-color-scheme: dark) { .surface { background: #111 } }`), or the root
/// `body`/`html` surface (as opposed to a local hardcoded theme-invariant surface).
fn ancestor_bg_is_theme_dependent(el: &StaticElement<'_>, rules: &[CssRuleSpan]) -> bool {
    let mut cur = el.parent_element();
    while let Some(anc) = cur {
        let tag = anc.tag_lower();
        if matches!(tag.as_str(), "body" | "html") {
            return true;
        }
        let mut anc_anchors: HashSet<&str> = HashSet::new();
        if let Some(cls) = anc.get_attribute("class") {
            if cls.split_whitespace().any(|t| t.starts_with("dark:bg-")) {
                return true;
            }
            anc_anchors.extend(cls.split_whitespace());
        }
        if let Some(id) = anc.get_attribute("id") {
            let trimmed = id.trim();
            if !trimmed.is_empty() {
                anc_anchors.insert(trimmed);
            }
        }
        if !anc_anchors.is_empty() {
            // Inspect every rule targeting one of `anc`'s classes/ID that sets a background:
            // 1. Any `var(...)` background (e.g. Docusaurus `--ifm-color-background-base`),
            // 2. Any theme-qualified selector (e.g. `.dark .surface { background: #111 }`),
            // 3. Multiple distinct background colors across rules targeting the same anchor
            //    (e.g. `@media (prefers-color-scheme: dark) { .surface { background: #111 } }`).
            let mut seen_solid_bg: Option<(u8, u8, u8)> = None;
            for r in rules {
                let bg_decls: Vec<&CssDeclSpan> = r
                    .decls
                    .iter()
                    .filter(|d| matches!(d.prop_lower.as_str(), "background" | "background-color"))
                    .collect();
                if bg_decls.is_empty() {
                    continue;
                }
                let anchors =
                    impeccable_detect::css_graph::extract_single_selector_anchors(&r.selector);
                if anchors.is_empty() || !anchors.iter().any(|a| anc_anchors.contains(a.as_str())) {
                    continue;
                }
                if selector_has_theme_qualifier(&r.selector) {
                    return true;
                }
                for d in bg_decls {
                    let val_lower = d.value_raw.to_ascii_lowercase();
                    if val_lower.contains("var(") {
                        return true;
                    }
                    if let Some(c) = parse_color_or_var_fallback(&d.value_raw) {
                        let rgb = (c.r.round() as u8, c.g.round() as u8, c.b.round() as u8);
                        if let Some(prev) = seen_solid_bg {
                            if prev != rgb {
                                return true;
                            }
                        } else {
                            seen_solid_bg = Some(rgb);
                        }
                    }
                }
            }
        }
        if let Some(raw) = anc.style().get("backgroundColor") {
            let trimmed = raw.trim();
            if trimmed.to_ascii_lowercase().contains("var(") {
                return true;
            }
            if !trimmed.is_empty()
                && !matches!(
                    trimmed.to_ascii_lowercase().as_str(),
                    "transparent" | "none" | "initial" | "inherit" | "unset" | "rgba(0, 0, 0, 0)" | "rgba(0,0,0,0)"
                )
            {
                if let Some(c) = parse_color_or_var_fallback(trimmed) {
                    if c.alpha_or_one() >= 0.85 {
                        return false;
                    }
                }
            }
        }
        match element_own_bg_probe(&anc, rules) {
            AncBg::Solid(_) => {
                // Check if inline style used `var(`
                if anc
                    .get_attribute("style")
                    .is_some_and(|s| s.to_ascii_lowercase().contains("var("))
                {
                    return true;
                }
                return false;
            }
            AncBg::Unresolved => return true,
            AncBg::None => {}
        }
        cur = anc.parent_element();
    }
    true
}

fn decide_css_gradient_fallback_color(
    rule: &CssRuleSpan,
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
) -> Result<Option<(Rgba, Rgba)>, ()> {
    if matched_els.is_empty() {
        return Ok(None);
    }

    // Every matched element must have a proven resolvable background (R8 #37).
    // In multi-theme standalone CSS projects (`.dark`, `[data-theme=...]`,
    // `prefers-color-scheme: dark`), also reject any element whose surface relies
    // on a theme-variable (`var(--...)`) or root `body`/`html` background so a
    // single hardcoded fallback hex cannot break the opposite theme.
    let multi_theme = ctx
        .standalone_guard
        .is_some_and(|g| g.project_has_multi_theme);
    let require_explicit_bg = ctx.standalone_guard.is_some();
    let mut resolved_bgs: Vec<(Rgba, f64)> = Vec::with_capacity(matched_els.len());
    for el in matched_els {
        if multi_theme && ancestor_bg_is_theme_dependent(el, ctx.stylesheet_rules) {
            return Err(());
        }
        let bg_opt = if require_explicit_bg {
            resolve_explicit_bg_for_text(el, ctx.stylesheet_rules)
        } else {
            resolve_bg_for_text(el, ctx.stylesheet_rules)
        };
        let Some(ebg) = bg_opt else {
            return Err(());
        };
        resolved_bgs.push((
            ebg,
            min_text_contrast_for_element_with_rules(el, ctx.stylesheet_rules),
        ));
    }

    // If the rule already declares a non-transparent `color`, only keep it when
    // it actually passes readability contrast against every resolved background.
    if let Some(existing) = rule
        .decls
        .iter()
        .rev()
        .find(|d| d.prop_lower == "color" && !is_transparent_color_value(&d.value_raw))
    {
        if let Some(c) = parse_color_with_rule_context(&existing.value_raw, Some(rule), ctx.stylesheet_rules) {
            if c.alpha_or_one() >= 0.85
                && resolved_bgs
                    .iter()
                    .all(|(ebg, mcr)| contrast_ratio(&c, ebg) >= *mcr)
            {
                return Ok(None);
            }
        }
    }

    let grad_val = rule
        .decls
        .iter()
        .find_map(|d| {
            matches!(d.prop_lower.as_str(), "background" | "background-image")
                .then(|| resolve_gradient_decl_value(&d.value_raw, rule, ctx.stylesheet_rules))
                .flatten()
        })
        .unwrap_or_default();
    let stops = extract_css_gradient_stops(rule, &grad_val, ctx);

    // Pick the gradient stop with the highest worst-case contrast across all matched
    // elements (meeting every element's contrast threshold) (#42, #57, R8 #37, #39).
    // Always prefer repainting with a contrast-checked solid accent stop over dropping
    // styling to plain parent inheritance (R2 #9: accent spans keep a solid color).
    let best_stop = stops
        .iter()
        .copied()
        .filter_map(|stop| {
            let mut min_seen = f64::INFINITY;
            let mut worst_bg = resolved_bgs[0].0;
            for (ebg, mcr) in &resolved_bgs {
                let cr = contrast_ratio(&stop, ebg);
                if cr < *mcr {
                    return None;
                }
                if cr < min_seen {
                    min_seen = cr;
                    worst_bg = *ebg;
                }
            }
            Some((stop, worst_bg, min_seen))
        })
        .max_by(|(_, _, a), (_, _, b)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(c, bg, _)| (c, bg));
    if let Some((best, bg)) = best_stop {
        return Ok(Some((best, bg)));
    }

    // Fall back to inheritance only when an explicit ancestor text color is proven
    // readable against the resolved background on every matched element (and never
    // for inline accent spans or rules that would be emptied — guarded by caller).
    let has_existing_solid_color = rule
        .decls
        .iter()
        .any(|d| d.prop_lower == "color" && !is_transparent_color_value(&d.value_raw));
    let all_in_readable_heading = !has_existing_solid_color
        && matched_els
            .iter()
            .zip(resolved_bgs.iter())
            .all(|(el, (ebg, mcr))| {
                parent_heading_has_proven_readable_ink(el, ebg, *mcr, ctx.stylesheet_rules)
            });
    if all_in_readable_heading {
        return Ok(None);
    }
    let all_inherited_readable = !has_existing_solid_color
        && matched_els
            .iter()
            .zip(resolved_bgs.iter())
            .all(|(el, (ebg, mcr))| {
                resolve_inherited_text_color(el, ctx.stylesheet_rules)
                    .is_some_and(|c| contrast_ratio(&c, ebg) >= *mcr)
            });
    if all_inherited_readable {
        return Ok(None);
    }

    Err(())
}

/// Returns `true` if another stylesheet rule (e.g. an Elementor page-specific
/// override `.elementor-element-xxx .pxl-heading__style-gradient { background-image: linear-gradient(...) }`)
/// sets a gradient background on any of `matched_els` without its own `background-clip: text`.
/// Removing `background-clip: text` from the base rule would unmask that override as a solid box!
fn another_rule_overrides_gradient_bg(
    rule: &CssRuleSpan,
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
) -> bool {
    if ctx.is_inline || matched_els.is_empty() {
        return false;
    }
    let self_sel = rule.selector.trim();
    for other in ctx.stylesheet_rules {
        let o_sel = other.selector.trim();
        if o_sel == self_sel {
            continue;
        }
        let sets_grad = other.decls.iter().any(|d| {
            matches!(d.prop_lower.as_str(), "background" | "background-image")
                && resolve_gradient_decl_value(&d.value_raw, other, ctx.stylesheet_rules).is_some()
        });
        if !sets_grad {
            continue;
        }
        let has_clip = other.decls.iter().any(|d| {
            matches!(d.prop_lower.as_str(), "background-clip" | "-webkit-background-clip")
                && d.value_raw.eq_ignore_ascii_case("text")
        });
        if has_clip {
            continue;
        }
        let other_matched = match_rule_elements(ctx.docs, o_sel);
        if matched_els
            .iter()
            .any(|el| other_matched.iter().any(|m| m.id() == el.id()))
        {
            return true;
        }
    }
    false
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
        if !matches!(d.prop_lower.as_str(), "background" | "background-image") {
            return false;
        }
        let Some(resolved) = resolve_gradient_decl_value(&d.value_raw, rule, ctx.stylesheet_rules)
        else {
            return false;
        };
        let expanded = expand_css_vars_in_value(&resolved, Some(rule), ctx.stylesheet_rules);
        let check_str = expanded.as_deref().unwrap_or(resolved.as_ref());
        !gradient_stops_are_one_colour(check_str)
    });
    if !has_grad {
        return;
    }

    let line = line_of_offset(ctx.file_source, rule.rule_start);
    if any_waived(ctx, matched_els, &rule.selector, "gradient-text") {
        skipped.push(SkipRecord {
            rule: "gradient-text".to_string(),
            line,
            snippet: rule.selector.clone(),
            reason: "waived via data-impeccable-ignore".to_string(),
        });
        return;
    }
    let is_product_name = !matched_els.is_empty() && {
        let mut brand_names: Vec<String> = Vec::new();
        for doc in ctx.docs {
            for b in guards::extract_site_brand_names(doc) {
                if !brand_names.contains(&b) {
                    brand_names.push(b);
                }
            }
        }
        matched_els
            .iter()
            .any(|el| guards::element_text_is_product_name(el, &brand_names))
    };
    if guards::selector_is_brand_mark(&rule.selector)
        || matched_els.iter().any(guards::element_is_brand_mark)
        || matched_els.iter().any(guards::element_is_wordmark_next_to_logo)
        || is_product_name
    {
        skipped.push(SkipRecord {
            rule: "gradient-text".to_string(),
            line,
            snippet: rule.selector.clone(),
            reason: "gradient brand mark, product name, or wordmark next to logo".to_string(),
        });
        return;
    }
    // Skip watermark, dot-pattern, or texture fills clipped to text (removing
    // `color: transparent` turns a subtle dotted watermark into solid ink),
    // checking both raw declarations and resolved `var(--...)` gradient values.
    let has_pattern_fill = rule.decls.iter().any(|d| {
        if matches!(d.prop_lower.as_str(), "background" | "background-image") {
            let resolved = resolve_gradient_decl_value(&d.value_raw, rule, ctx.stylesheet_rules);
            let check_val = resolved.as_deref().unwrap_or(&d.value_raw);
            let lower = check_val.to_ascii_lowercase();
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

    // Only delete a `::before` / `::after` rule when it is strictly a duplicate
    // shimmer or blurred backdrop copy (`content: attr(...)`, empty `content: ""`,
    // or `filter: blur(...)` sitting behind at negative `z-index`). NEVER delete a
    // pseudo-element carrying visible literal glyph content like `content: "◆"`
    // (R2 #4: `gradient-text` always repaints visible content and never deletes it).
    let is_pseudo = rule.selector.contains("::before")
        || rule.selector.contains("::after")
        || rule.selector.contains(":before")
        || rule.selector.contains(":after");
    let is_abs_overlay = rule.decls.iter().any(|d| {
        d.prop_lower == "position" && d.value_raw.eq_ignore_ascii_case("absolute")
    });
    let content_val = rule
        .decls
        .iter()
        .find(|d| d.prop_lower == "content")
        .map(|d| d.value_raw.trim().to_ascii_lowercase());
    let is_duplicate_attr_or_empty = content_val.as_deref().is_some_and(|c| {
        c.contains("attr(") || matches!(c, "\"\"" | "''" | "none" | "normal")
    });
    let is_blurred_backdrop_copy = rule.decls.iter().any(|d| {
        matches!(d.prop_lower.as_str(), "filter" | "-webkit-filter")
            && d.value_raw.to_ascii_lowercase().contains("blur(")
    }) && rule.decls.iter().any(|d| {
        d.prop_lower == "z-index"
            && d.value_raw
                .trim()
                .parse::<i32>()
                .is_ok_and(|z| z < 0)
    });
    if is_pseudo && is_abs_overlay && (is_duplicate_attr_or_empty || is_blurred_backdrop_copy) {
        let (start, end) =
            expand_css_rule_deletion(ctx.file_source, rule.rule_start, rule.rule_end);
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

    if another_rule_overrides_gradient_bg(rule, matched_els, ctx) {
        skipped.push(SkipRecord {
            rule: "gradient-text".to_string(),
            line,
            snippet: rule.selector.clone(),
            reason: "another stylesheet rule overrides background-image on matched elements"
                .to_string(),
        });
        return;
    }

    // Round 8 (#42, #57): verify readable fallback color against resolved background;
    // when inheritance isn't proven readable, write the contrast-verified dominant stop
    // explicitly instead of relying on uncertain inheritance (or skip if unverifiable).
    let explicit_color = match decide_css_gradient_fallback_color(rule, matched_els, ctx) {
        Ok(c) => c,
        Err(()) => {
            skipped.push(SkipRecord {
                rule: "gradient-text".to_string(),
                line,
                snippet: rule.selector.clone(),
                reason: "cannot verify readable fallback color against resolved background".to_string(),
            });
            return;
        }
    };
    let explicit_hex = explicit_color.as_ref().map(|(c, _)| format_color_hex(c));
    // Never delete/empty a `gradient-text` CSS rule or strip an inline accent span
    // with no solid fallback color left behind (R2 #9: repaint, never erase styling).
    let has_surviving_non_gradient_decl = rule.decls.iter().any(|d| {
        !matches!(
            d.prop_lower.as_str(),
            "background"
                | "background-image"
                | "background-clip"
                | "-webkit-background-clip"
                | "webkit-background-clip"
                | "-webkit-text-fill-color"
                | "background-size"
                | "background-position"
                | "background-position-x"
                | "background-position-y"
                | "background-repeat"
                | "background-origin"
                | "background-attachment"
        ) && !(d.prop_lower == "color" && is_transparent_color_value(&d.value_raw))
            && !is_tw_gradient_prop(&d.prop_lower)
            && !(matches!(d.prop_lower.as_str(), "animation" | "animation-name")
                && animation_targets_only_bg_position(&d.value_raw, ctx.full_css))
    });
    if !ctx.is_inline && explicit_hex.is_none() && !has_surviving_non_gradient_decl {
        skipped.push(SkipRecord {
            rule: "gradient-text".to_string(),
            line,
            snippet: rule.selector.clone(),
            reason: "gradient-text would empty rule with no solid fallback color".to_string(),
        });
        return;
    }
    let explicit_bg_note = explicit_color
        .as_ref()
        .and_then(|(c, bg)| extreme_lightness_bg_note(c, bg))
        .map(|n| format!(" ({n})"))
        .unwrap_or_default();
    let has_color_decl = rule.decls.iter().any(|d| d.prop_lower == "color");
    let mut wrote_explicit_color = false;

    let mut removed_sweep_anim = false;
    for d in &rule.decls {
        match d.prop_lower.as_str() {
            "background-clip" | "-webkit-background-clip" | "webkit-background-clip"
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
                if !has_color_decl && !wrote_explicit_color {
                    if let Some(ref hex) = explicit_hex {
                        wrote_explicit_color = true;
                        let orig_slice = &ctx.file_source[d.full_start..d.full_end];
                        let semi = if orig_slice.trim_end().ends_with(';') { ";" } else { "" };
                        let lead_ws_len = orig_slice.len() - orig_slice.trim_start().len();
                        let lead_ws = &orig_slice[..lead_ws_len];
                        edits.push(SpanEdit {
                            start: d.full_start,
                            end: d.full_end,
                            replacement: format!("{lead_ws}color: {hex}{semi}"),
                            rule: "gradient-text".to_string(),
                            line: line_of_offset(ctx.file_source, d.full_start),
                            action: "set-readable-fallback-color".to_string(),
                            detail: format!(
                                "replace `-webkit-text-fill-color: {}` with contrast-checked `color: {hex}`{explicit_bg_note} on {}",
                                d.value_raw, rule.selector
                            ),
                        });
                        continue;
                    }
                }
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
                if !wrote_explicit_color {
                    if let Some(ref hex) = explicit_hex {
                        wrote_explicit_color = true;
                        push_value_replace(
                            ctx.file_source,
                            d,
                            hex.clone(),
                            "gradient-text",
                            "set-readable-fallback-color",
                            format!(
                                "replace `color: {}` with contrast-checked `color: {hex}`{explicit_bg_note} on {}",
                                d.value_raw, rule.selector
                            ),
                            edits,
                        );
                        continue;
                    }
                }
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "gradient-text",
                    "remove-css-decl",
                    format!("remove `color: {}` on {} to inherit solid ink", d.value_raw, rule.selector),
                    edits,
                );
            }
            "color" if explicit_hex.is_some() && !wrote_explicit_color => {
                if let Some(ref hex) = explicit_hex {
                    wrote_explicit_color = true;
                    push_value_replace(
                        ctx.file_source,
                        d,
                        hex.clone(),
                        "gradient-text",
                        "set-readable-fallback-color",
                        format!(
                            "replace low-contrast `color: {}` with contrast-checked `color: {hex}`{explicit_bg_note} on {}",
                            d.value_raw, rule.selector
                        ),
                        edits,
                    );
                }
            }
            "background" | "background-image"
                if resolve_gradient_decl_value(&d.value_raw, rule, ctx.stylesheet_rules)
                    .is_some() =>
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
            // Any earlier non-gradient `background` / `background-color` fallback on the same
            // `background-clip: text` rule was clipped to the text glyphs; removing `background-clip: text`
            // would unmask it as a solid rectangle behind the heading (e.g. `fitbit-sleep-vis`).
            "background" | "background-color" => {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "gradient-text",
                    "remove-css-decl",
                    format!("remove fallback `{}` previously clipped to text on {}", d.prop_lower, rule.selector),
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
            prop if is_tw_gradient_prop(prop)
                && !tw_gradient_prop_still_referenced(prop, rule, &[], ctx, edits) =>
            {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "gradient-text",
                    "remove-orphan-custom-prop",
                    format!("remove dead Tailwind gradient variable `{}` on {}", d.prop_lower, rule.selector),
                    edits,
                );
            }
            // Clean dead gradient-sweep animation if the referenced @keyframes only animates background-position.
            "animation" | "animation-name"
                if animation_targets_only_bg_position(&d.value_raw, ctx.full_css) =>
            {
                removed_sweep_anim = true;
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
    if removed_sweep_anim {
        for d in &rule.decls {
            if matches!(
                d.prop_lower.as_str(),
                "animation-delay"
                    | "animation-duration"
                    | "animation-timing-function"
                    | "animation-iteration-count"
                    | "animation-direction"
                    | "animation-fill-mode"
            ) {
                push_decl_delete(
                    ctx.file_source,
                    d,
                    "gradient-text",
                    "remove-orphan-animation-delay",
                    format!("remove dead `{}` paired with gradient-sweep on {}", d.prop_lower, rule.selector),
                    edits,
                );
            }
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

/// Extract concrete animation names referenced by `animation:` / `animation-name:`
/// declarations (or Tailwind `[animation:<name>_...]`) inside a deleted CSS/HTML snippet.
/// Strictly ignores unrelated identifiers in comments or other declarations (#56).
fn extract_animation_names_from_snippet(snippet: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push_name = |name: &str| {
        let trimmed = name.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("var(")
            || trimmed.starts_with('-')
            || trimmed.chars().next().is_some_and(|c| c.is_ascii_digit() || c == '.')
            || matches!(
                trimmed.to_ascii_lowercase().as_str(),
                "ease"
                    | "linear"
                    | "ease-in"
                    | "ease-out"
                    | "ease-in-out"
                    | "step-start"
                    | "step-end"
                    | "infinite"
                    | "normal"
                    | "reverse"
                    | "alternate"
                    | "alternate-reverse"
                    | "none"
                    | "forwards"
                    | "backwards"
                    | "both"
                    | "running"
                    | "paused"
                    | "inherit"
                    | "initial"
                    | "unset"
                    | "revert"
            )
            || trimmed.contains('(')
            || trimmed.contains(')')
        {
            return;
        }
        if !out.iter().any(|x| x == trimmed) {
            out.push(trimmed.to_string());
        }
    };

    // 1. Parse CSS rules or standalone declarations for `animation` / `animation-name`.
    let mut scan_decls = |decls: &[CssDeclSpan]| {
        for d in decls {
            if matches!(d.prop_lower.as_str(), "animation" | "animation-name") {
                for layer in split_top_level_commas(&d.value_raw) {
                    // Strip parenthesized timing functions (`cubic-bezier(...)`, `steps(...)`).
                    let mut cleaned = String::with_capacity(layer.len());
                    let mut depth = 0usize;
                    for ch in layer.chars() {
                        if ch == '(' {
                            depth += 1;
                        } else if ch == ')' {
                            depth = depth.saturating_sub(1);
                        } else if depth == 0 {
                            cleaned.push(ch);
                        }
                    }
                    for tok in cleaned.split_whitespace() {
                        push_name(tok);
                    }
                }
            }
        }
    };

    let parsed_rules = parse_css_rules_spanned(snippet, 0);
    if !parsed_rules.is_empty() {
        for r in &parsed_rules {
            scan_decls(&r.decls);
        }
    } else {
        let inline_decls = crate::css_spans::parse_inline_decls_spanned(snippet, 0);
        scan_decls(&inline_decls);
    }

    // 2. Also handle Tailwind arbitrary `[animation:<name>_...]` tokens in deleted HTML.
    let mut pos = 0usize;
    while let Some(rel) = snippet[pos..].find("[animation:") {
        let start = pos + rel + "[animation:".len();
        let end = snippet[start..].find(']').map_or(snippet.len(), |r| start + r);
        let inner = &snippet[start..end];
        for tok in inner.split('_') {
            push_name(tok);
        }
        pos = end;
    }

    out
}

fn extract_owner_selector_from_detail(detail: &str) -> Option<String> {
    if let Some(idx) = detail.rfind(" on ") {
        let rest = detail[idx + 4..].trim();
        let clean = rest
            .split(" (")
            .next()
            .unwrap_or(rest)
            .trim_end_matches([';', '.', ','])
            .trim();
        if !clean.is_empty() {
            return Some(clean.to_string());
        }
    }
    None
}

/// Remove any `@keyframes <name> { ... }` block that became unreferenced after
/// our edits removed the `animation` / `animation-name` declaration or decorative
/// element that referenced `<name>` (#56).
pub fn cleanup_orphan_keyframes(
    source: &str,
    css_ranges: &[(usize, usize)],
    extra_sources: &[String],
    edits: &mut Vec<SpanEdit>,
) {
    if edits.is_empty() || css_ranges.is_empty() {
        return;
    }
    // Map each animation name strictly referenced by a deleted `animation`/`animation-name`
    // declaration -> `(rule_id, optional owning selector)`.
    let mut anim_owners: Vec<(String, String, Option<String>)> = Vec::new();
    for e in edits.iter() {
        if e.start < e.end && e.end <= source.len() && e.replacement.is_empty() {
            let deleted = &source[e.start..e.end];
            let owner = extract_owner_selector_from_detail(&e.detail);
            for name in extract_animation_names_from_snippet(deleted) {
                if !anim_owners.iter().any(|(n, _, _)| n == &name) {
                    anim_owners.push((name, e.rule.clone(), owner.clone()));
                }
            }
        }
    }
    if anim_owners.is_empty() {
        return;
    }
    cleanup_orphan_keyframes_for_names(source, css_ranges, &anim_owners, extra_sources, edits);
}

/// Cross-file orphan `@keyframes` (and orphaned Tailwind arbitrary `[animation:...]`
/// utility rule) cleanup for a linked `.css` file when a referencing HTML file
/// deleted elements referencing those animations (#44).
pub fn cleanup_cross_file_orphan_animations(
    css_source: &str,
    post_edit_docs: &[&StaticDocument],
    post_edit_html_stripped: &[String],
    deleted_html_text: &str,
    rule_id: &str,
    edits: &mut Vec<SpanEdit>,
) {
    if deleted_html_text.is_empty() {
        return;
    }
    let parsed = parse_css_rules_spanned(css_source, 0);
    let mut anim_owners: Vec<(String, String, Option<String>)> = Vec::new();
    for name in extract_animation_names_from_snippet(deleted_html_text) {
        if !anim_owners.iter().any(|(n, _, _)| n == &name) {
            anim_owners.push((name, rule_id.to_string(), None));
        }
    }

    // Step 1: If a Tailwind arbitrary animation utility rule (e.g.
    // `.\[animation\:qr-drift_17s_ease-in-out_infinite\] { animation: ... qr-drift; }`)
    // now matches ZERO elements across all post-edit HTML docs AND its animation
    // name / class appeared in the deleted HTML spans, delete that dead utility rule first.
    let mut util_edits = Vec::new();
    for rule in &parsed {
        if edit_covers_span(edits, rule.rule_start, rule.rule_end) {
            continue;
        }
        let sel = rule.selector.trim();
        if !sel.contains(r"\[animation\:") {
            continue;
        }
        let only_anim_decls = !rule.decls.is_empty()
            && rule
                .decls
                .iter()
                .all(|d| d.prop_lower.starts_with("animation"));
        if !only_anim_decls {
            continue;
        }
        let unescaped = sel.trim_start_matches('.').replace('\\', "");
        if !deleted_html_text.contains(&unescaped) {
            continue;
        }
        let still_in_html = post_edit_html_stripped
            .iter()
            .any(|h| h.contains(&unescaped))
            || !match_rule_elements(post_edit_docs, sel).is_empty();
        if !still_in_html {
            for name in extract_animation_names_from_snippet(&css_source[rule.rule_start..rule.rule_end]) {
                if !anim_owners.iter().any(|(n, _, _)| n == &name) {
                    anim_owners.push((name, rule_id.to_string(), Some(sel.to_string())));
                }
            }
            let (start, end) =
                expand_whole_line_deletion(css_source, rule.rule_start, rule.rule_end);
            util_edits.push(SpanEdit {
                start,
                end,
                replacement: String::new(),
                rule: rule_id.to_string(),
                line: line_of_offset(css_source, rule.rule_start),
                action: "remove-empty-rule".to_string(),
                detail: format!("remove dead animation utility rule `{sel}`"),
            });
        }
    }
    edits.extend(util_edits);

    if anim_owners.is_empty() {
        return;
    }

    // Step 2: Clean up any `@keyframes <name>` now completely unreferenced across CSS + post-edit HTML.
    cleanup_orphan_keyframes_for_names(
        css_source,
        &[(0, css_source.len())],
        &anim_owners,
        post_edit_html_stripped,
        edits,
    );
}

fn cleanup_orphan_keyframes_for_names(
    source: &str,
    css_ranges: &[(usize, usize)],
    anim_owners: &[(String, String, Option<String>)],
    extra_sources: &[String],
    edits: &mut Vec<SpanEdit>,
) {
    let (tentative_raw, _) = crate::edit::apply_span_edits(source, edits.clone());
    // Strip `<script>` blocks from tentative if `source` is HTML so Next.js flight
    // payloads don't keep `@keyframes` falsely alive.
    let tentative = if tentative_raw.contains("<script") || tentative_raw.contains("<SCRIPT") {
        strip_script_blocks(&tentative_raw)
    } else {
        tentative_raw
    };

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

            let Some((_, rule_id, owner_sel)) =
                anim_owners.iter().find(|(n, _, _)| n == kf_name)
            else {
                continue;
            };
            let abs_start = r_start + kf_rel;
            let abs_end = r_start + block_end_rel;
            if edit_covers_span(edits, abs_start, abs_end) {
                continue;
            }
            // Count whole-identifier occurrences of `kf_name` across tentative + extra HTML sources:
            // if it only appears once (its own `@keyframes <name>` definition), it is an orphan!
            let occurrences = count_ident_occurrences(&tentative, kf_name)
                + extra_sources
                    .iter()
                    .map(|s| count_ident_occurrences(s, kf_name))
                    .sum::<usize>();
            if occurrences <= 1 {
                let (del_start, del_end) = expand_css_rule_deletion(source, abs_start, abs_end);
                let detail = match owner_sel {
                    Some(sel) => format!("remove unreferenced `@keyframes {kf_name}` on {sel}"),
                    None => format!("remove unreferenced `@keyframes {kf_name}`"),
                };
                kf_edits.push(SpanEdit {
                    start: del_start,
                    end: del_end,
                    replacement: String::new(),
                    rule: rule_id.clone(),
                    line: line_of_offset(source, abs_start),
                    action: "remove-orphan-keyframes".to_string(),
                    detail,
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
            if any_waived(ctx, matched_els, &rule.selector, "side-tab") {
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
            if any_waived(ctx, matched_els, &rule.selector, "side-tab") {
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
        if any_waived(ctx, matched_els, &rule.selector, rule_id) {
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

fn split_shadow_tokens(layer: &str) -> Vec<&str> {
    let trimmed = layer.trim();
    let bytes = trimmed.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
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
        out.push(&trimmed[start..i]);
    }
    out
}

/// Strict chromatic glow layer predicate shared by CSS `dark-glow` and Tailwind
/// `shadow-[...]`. Returns `Some(alpha)` for genuine chromatic glow layers and
/// `None` for neutral near-black / low-alpha elevation shadows.
pub fn chromatic_glow_layer_alpha(layer: &str) -> Option<f64> {
    let trimmed = strip_leading_css_comments(layer).trim();
    if trimmed.is_empty() {
        return None;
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
            // Standalone inset shadows (e.g. glassmorphism bevels / inner lighting)
            // are NEVER primary chromatic glow triggers; an inset halo is only stripped
            // as a companion layer when an outer chromatic glow on the same declaration
            // is also being removed on a non-glass element (`.neon-border`).
            return None;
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
    let c = found_color?;
    let r = (c.r / 255.0).clamp(0.0, 1.0);
    let g = (c.g / 255.0).clamp(0.0, 1.0);
    let b = (c.b / 255.0).clamp(0.0, 1.0);
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let delta = max_c - min_c;
    let lightness = 0.5 * (max_c + min_c);
    let saturation = if delta < 1e-6 {
        0.0
    } else {
        delta / (1.0 - (2.0 * lightness - 1.0).abs()).max(1e-6)
    };
    let alpha = c.alpha_or_one();
    // Round 5 lightness & saturation floor (#16, #19): keep dark or muted tinted
    // elevation shadows (e.g. `oklch(0.2 0.1 250 / .35)` with L~0.14 or
    // `rgba(70, 27, 118, .15)` with L=0.28) and count only bright, saturated glows.
    if lightness < 0.35 || lightness > 0.85 || max_c < 0.55 || saturation < 0.45 || delta < 0.20 {
        return None;
    }
    if alpha < 0.12 {
        return None;
    }
    // Require real blur/spread glow radius (not a 1-2px shadow-xs) AND a minimum
    // blur-to-offset ratio so small tinted elevation drop shadows (e.g.
    // `0px 4px 12px rgba(102, 126, 234, 0.3)` with blur/offset = 3.0) stay intact (R9 Diff #3),
    // while large high-alpha neon blooms (`0 14px 40px rgba(..., 0.7)`) still qualify.
    let ox = lengths.first().copied().unwrap_or(0.0).abs();
    let oy = lengths.get(1).copied().unwrap_or(0.0).abs();
    let max_offset = ox.max(oy);
    let blur = lengths.get(2).copied().unwrap_or(0.0).abs();
    let spread = lengths.get(3).copied().unwrap_or(0.0);
    if max_offset > 1.0 && blur < max_offset * 4.0 && (blur < 24.0 || alpha < 0.5) {
        return None;
    }
    // Reject giant, very faint ambient elevation halos (`0 0 150px 20px rgba(..., 0.15)`).
    if blur >= 60.0 && alpha < 0.22 {
        return None;
    }
    if blur >= 10.0 || spread >= 4.0 {
        Some(alpha)
    } else {
        None
    }
}

pub fn is_true_chromatic_glow_layer(layer: &str) -> bool {
    chromatic_glow_layer_alpha(layer).is_some()
}

/// Strip leading CSS block comments (`/* ... */`) from a comma-split shadow layer
/// (in multi-line shadows like `0 0 12px red, /* 12px */\n 0 2px 4px #000`, the comment
/// on line 1 attaches to the start of layer 2 after splitting on `,`).
fn strip_leading_css_comments(mut s: &str) -> &str {
    loop {
        let t = s.trim_start();
        if let Some(rest) = t.strip_prefix("/*") {
            if let Some(end) = rest.find("*/") {
                s = &rest[end + 2..];
                continue;
            }
        }
        return t;
    }
}

/// Returns `true` if any layer in a CSS `background` / `background-color` /
/// `background-image` value paints a translucent fill (`0.02 < alpha < 0.85`),
/// typical of glassmorphism panels (`0xDebabrata/commonplace`).
fn bg_value_has_translucent_fill(val: &str, rules: &[CssRuleSpan]) -> bool {
    for layer in split_top_level_commas(val) {
        let trimmed = layer.trim();
        let lower = trimmed.to_ascii_lowercase();
        let mut pos = 0usize;
        while let Some(rel) = lower[pos..].find("gradient(") {
            let open = pos + rel + "gradient(".len();
            let mut depth = 1usize;
            let mut close = trimmed.len();
            for (off, ch) in trimmed[open..].char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            close = open + off;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let inner = &trimmed[open..close];
            for part in split_top_level_commas(inner) {
                for tok in split_shadow_tokens(part.trim()) {
                    if let Some(c) = parse_color_with_rules(tok, rules) {
                        let a = c.alpha_or_one();
                        if a > 0.02 && a < 0.85 {
                            return true;
                        }
                    }
                }
            }
            pos = (close + 1).min(trimmed.len());
        }
        for tok in split_shadow_tokens(trimmed) {
            if let Some(c) = parse_color_with_rules(tok, rules) {
                let a = c.alpha_or_one();
                if a > 0.02 && a < 0.85 {
                    return true;
                }
            }
        }
    }
    false
}

/// Returns `true` if `rule` itself declares glass-material styling
/// (`backdrop-filter` / `-webkit-backdrop-filter` other than `none`, or a
/// translucent background fill). Inset shadows declared on a glass-material rule
/// are interior refraction/bevel lighting and must not be stripped even when an
/// outer glow on the same rule is removed; meanwhile a dedicated utility class
/// like `.neon-border` (which declares only `border` + paired outer/inset neon
/// `box-shadow`s) still strips both halos even when applied to a `backdrop-blur`
/// card (`void5.lovable.app`).
fn rule_has_glass_material(rule: &CssRuleSpan, rules: &[CssRuleSpan]) -> bool {
    for d in &rule.decls {
        if matches!(
            d.prop_lower.as_str(),
            "backdrop-filter" | "-webkit-backdrop-filter"
        ) {
            let v = d.value_raw.trim().to_ascii_lowercase();
            if !v.is_empty() && !matches!(v.as_str(), "none" | "initial" | "inherit" | "unset") {
                return true;
            }
        }
        if matches!(
            d.prop_lower.as_str(),
            "background" | "background-color" | "background-image"
        ) && bg_value_has_translucent_fill(&d.value_raw, rules)
        {
            return true;
        }
    }
    false
}

/// Returns `true` when a companion layer inside a multi-layer `box-shadow` or
/// `text-shadow` that already has a bright outer chromatic glow layer is a
/// zero-offset chromatic ambient halo — including blurred `inset` glows like
/// `oklch(0.7 0.21 302 / 0.12) 0px 0px 24px inset` (R7 #32, R9 Diff #20) when
/// `allow_inset` is `true` (non-glass elements), while preserving crisp inset
/// rings/highlights (`blur < 16px`, `spread < 8px` on `box-shadow`; `blur >= 4px`
/// for zero-offset inner chromatic `text-shadow` halos).
fn is_companion_chromatic_halo_layer(layer: &str, is_box: bool, allow_inset: bool) -> bool {
    let cleaned = strip_leading_css_comments(layer);
    let mut is_inset = false;
    let mut lengths: Vec<f64> = Vec::new();
    let mut found_color: Option<Rgba> = None;
    for tok in split_shadow_tokens(cleaned) {
        if tok.eq_ignore_ascii_case("inset") {
            is_inset = true;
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
    if is_inset && !allow_inset {
        return false;
    }
    let Some(c) = found_color else {
        return false;
    };
    let ox = lengths.first().copied().unwrap_or(0.0).abs();
    let oy = lengths.get(1).copied().unwrap_or(0.0).abs();
    let blur = lengths.get(2).copied().unwrap_or(0.0).abs();
    let spread = lengths.get(3).copied().unwrap_or(0.0);
    let min_blur = if is_box { 16.0 } else { 4.0 };
    if ox > 1.0 || oy > 1.0 || (blur < min_blur && spread < 8.0) {
        return false;
    }
    let r = (c.r / 255.0).clamp(0.0, 1.0);
    let g = (c.g / 255.0).clamp(0.0, 1.0);
    let b = (c.b / 255.0).clamp(0.0, 1.0);
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let delta = max_c - min_c;
    let lightness = 0.5 * (max_c + min_c);
    let saturation = if delta < 1e-6 {
        0.0
    } else {
        delta / (1.0 - (2.0 * lightness - 1.0).abs()).max(1e-6)
    };
    c.alpha_or_one() > 0.0
        && lightness >= 0.35
        && lightness <= 0.85
        && max_c >= 0.55
        && saturation >= 0.45
        && delta >= 0.20
}

fn is_neutral_elevation_layer(layer: &str) -> bool {
    let mut is_inset = false;
    let mut found_color: Option<Rgba> = None;
    for tok in split_shadow_tokens(layer) {
        if tok.eq_ignore_ascii_case("inset") {
            is_inset = true;
            continue;
        }
        if tok != "0" && css_length_to_px(tok).is_none() && found_color.is_none() {
            if let Some(c) = parse_any_color(Some(tok)) {
                found_color = Some(c);
            }
        }
    }
    if is_inset {
        return false;
    }
    match found_color {
        Some(c) => {
            let max_c = c.r.max(c.g).max(c.b);
            let min_c = c.r.min(c.g).min(c.b);
            (max_c - min_c) < 24.0
        }
        None => true,
    }
}

fn element_has_visible_border_or_ring(el: &StaticElement<'_>) -> bool {
    let s = el.style();
    let border_style = sv(s, "borderStyle").to_ascii_lowercase();
    let border_top_style = sv(s, "borderTopStyle").to_ascii_lowercase();
    let has_style = (!border_style.is_empty() && border_style != "none" && border_style != "hidden")
        || (!border_top_style.is_empty()
            && border_top_style != "none"
            && border_top_style != "hidden");
    let bw = pf0(sv(s, "borderWidth")).max(pf0(sv(s, "borderTopWidth")));
    let border_color_visible = parse_color_or_var_fallback(
        s.get("borderColor")
            .or_else(|| s.get("borderTopColor"))
            .map(String::as_str)
            .unwrap_or(""),
    )
    .map_or(true, |c| c.alpha_or_one() > 0.05);
    if has_style && bw >= 0.5 && border_color_visible {
        return true;
    }
    if let Some(cls) = el.get_attribute("class") {
        let has_tw_edge = cls.split_whitespace().any(|tok| {
            if tok.contains(':') {
                return false;
            }
            tok == "border"
                || tok == "ring"
                || (tok.starts_with("border-")
                    && !matches!(
                        tok,
                        "border-0" | "border-none" | "border-transparent" | "border-collapse"
                    )
                    && (tok == "border-2"
                        || tok == "border-4"
                        || tok.starts_with("border-[")
                        || tok.starts_with("border-solid")))
                || (tok.starts_with("ring-") && tok != "ring-0" && tok != "ring-transparent")
        });
        if has_tw_edge {
            return true;
        }
    }
    false
}

/// Returns `true` if `el`'s shadow is its ONLY visible edge because it has no
/// visible border/ring, no gradient/image fill, and its fill color nearly matches
/// its parent's background (#34 Framer toggle `Indicator`: `rgb(0,16,79)` on `rgb(0,11,42)`).
pub fn shadow_is_sole_visible_edge_against_parent(el: &StaticElement<'_>) -> bool {
    if element_has_visible_border_or_ring(el) {
        return false;
    }
    let s = el.style();
    let bg_img = sv(s, "backgroundImage").trim();
    if !bg_img.is_empty() && !bg_img.eq_ignore_ascii_case("none") {
        return false;
    }
    if el.get_attribute("class").is_some_and(|c| {
        c.split_whitespace()
            .any(|t| t.starts_with("bg-gradient-to-") || t.starts_with("bg-[linear-gradient("))
    }) {
        return false;
    }
    let own_bg = element_own_bg_color(el, &[]);
    let mut parent_bg = None;
    let mut cur = el.parent_element();
    while let Some(anc) = cur {
        if let Some(c) = element_own_bg_color(&anc, &[]) {
            parent_bg = Some(c);
            break;
        }
        cur = anc.parent_element();
    }
    if let (Some(own), Some(par)) = (own_bg, parent_bg) {
        let dr = own.r - par.r;
        let dg = own.g - par.g;
        let db = own.b - par.b;
        let dist = (dr * dr + dg * dg + db * db).sqrt();
        let lum_diff = (relative_luminance(&own) - relative_luminance(&par)).abs();
        let cr = contrast_ratio(&own, &par);
        if dist < 45.0 && lum_diff < 0.08 && cr < 1.35 {
            return true;
        }
    }
    // Empty borderless box with no background fill whose sole paint is its shadow.
    if own_bg.is_none() && el.children().is_empty() && el.text_content().trim().is_empty() {
        return true;
    }
    false
}

/// Returns `true` if `el` has a visible border/ring OR a provably contrasting
/// solid fill against its parent background, so removing a soft low-alpha shadow
/// won't erase the control's only visible edge (#17).
pub fn control_has_visible_non_shadow_edge(el: &StaticElement<'_>) -> bool {
    if element_has_visible_border_or_ring(el) {
        return true;
    }
    // 2. Check provably contrasting opaque background fill against parent background.
    let own_bg = element_own_bg_color(el, &[]).filter(|c| c.alpha_or_one() >= 0.85);
    let parent_bg = el
        .parent_element()
        .and_then(|p| element_own_bg_color(&p, &[]).or_else(|| resolve_background(&p, None)));
    if let (Some(own), Some(par)) = (own_bg, parent_bg) {
        let dr = own.r - par.r;
        let dg = own.g - par.g;
        let db = own.b - par.b;
        let dist = (dr * dr + dg * dg + db * db).sqrt();
        let lum_diff = (relative_luminance(&own) - relative_luminance(&par)).abs();
        if dist >= 45.0 || lum_diff >= 0.12 {
            return true;
        }
    }
    false
}

/// Returns `true` if removing an inline `box-shadow` / `text-shadow` on `el`
/// would uncover an underlying Tailwind shadow utility class or stylesheet rule (#19).
fn inline_shadow_removal_uncovers_underlying(
    el: &StaticElement<'_>,
    prop_lower: &str,
    ctx: &CssRewriteCtx<'_>,
) -> bool {
    if prop_lower == "box-shadow" && guards::element_has_shadow_utility_class(el) {
        return true;
    }
    for rule in ctx.stylesheet_rules {
        // Ignore state-only rules (`:hover`, `:focus`, `:active`); base shadow rules matter.
        if without_state_pseudos(&rule.selector) != rule.selector {
            continue;
        }
        let sets_shadow = rule.decls.iter().any(|d| {
            d.prop_lower == prop_lower
                && !d.value_raw.eq_ignore_ascii_case("none")
                && !is_all_zero_box_shadow(&d.value_raw)
        });
        if !sets_shadow {
            continue;
        }
        let matched = match_rule_elements(ctx.docs, &rule.selector);
        if matched.iter().any(|m| m.id() == el.id()) {
            return true;
        }
    }
    false
}

/// Returns `true` if `rule` is a non-state CSS modifier rule whose ONLY job is
/// overriding `prop_lower` (`box-shadow` / `text-shadow`) over another base rule
/// (or Tailwind shadow utility) on the same DOM elements (#23 `biglobe.ne.jp`,
/// `.Service.--plus` over `.Service`). Removing it would uncover the base shadow
/// and erase the variant marker.
fn css_modifier_shadow_removal_uncovers_base(
    rule: &CssRuleSpan,
    matched_els: &[StaticElement<'_>],
    prop_lower: &str,
    ctx: &CssRewriteCtx<'_>,
) -> bool {
    if ctx.is_inline || matched_els.is_empty() {
        return false;
    }
    // Only applies when deleting `prop_lower` would empty this rule (its sole job is overriding the shadow).
    let sole_shadow_rule = rule
        .decls
        .iter()
        .all(|d| d.prop_lower == prop_lower);
    if !sole_shadow_rule {
        return false;
    }
    if prop_lower == "box-shadow"
        && matched_els
            .iter()
            .any(guards::element_has_shadow_utility_class)
    {
        return true;
    }
    let self_sel = rule.selector.trim();
    for other in ctx.stylesheet_rules {
        let other_sel = other.selector.trim();
        // Same selector in another `@media` block is the same modifier, not an underlying base rule.
        if other_sel == self_sel {
            continue;
        }
        if without_state_pseudos(other_sel) != other_sel {
            continue;
        }
        let sets_base_shadow = other.decls.iter().any(|d| {
            d.prop_lower == prop_lower
                && !d.value_raw.eq_ignore_ascii_case("none")
                && !is_all_zero_box_shadow(&d.value_raw)
        });
        if !sets_base_shadow {
            continue;
        }
        let other_matched = match_rule_elements(ctx.docs, other_sel);
        if matched_els
            .iter()
            .any(|el| other_matched.iter().any(|m| m.id() == el.id()))
        {
            return true;
        }
    }
    false
}

fn normalize_css_val_for_eq(v: &str) -> String {
    v.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

/// Returns `true` if applying the combined `proposed_edits` (`(full_start, full_end,
/// replacement_val)`) on an interactive state rule (`:hover`, `:active`, `:focus`, etc.)
/// would leave the state rule with ZERO declarations differing from its base selector
/// rule(s) — e.g. `.creator a:hover` repeating the exact same gradient as `.creator a`
/// with only `text-shadow` added, or `.action:hover` whose only declarations are both
/// `box-shadow` and `text-shadow` glows (R2 #8, #25; Greptile PR #1834).
fn state_rule_would_equal_base(
    rule: &CssRuleSpan,
    all_rules: &[CssRuleSpan],
    proposed_edits: &[(usize, usize, Option<String>)],
    ctx: &CssRewriteCtx<'_>,
) -> bool {
    let sel_trimmed = rule.selector.trim();
    if strip_all_state_pseudos(sel_trimmed) == sel_trimmed {
        return false;
    }

    // Collect effective declarations on matching base rules for each comma-part.
    let state_parts: Vec<String> = split_top_level_commas(sel_trimmed)
        .into_iter()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    let base_targets: Vec<String> = state_parts
        .iter()
        .map(|p| {
            strip_all_state_pseudos(p)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();

    let mut base_decls_by_sel: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut sibling_state_decls_by_part: HashMap<String, Vec<(String, String)>> = HashMap::new();
    let mut collect_other = |other: &CssRuleSpan| {
        for op in split_top_level_commas(&other.selector) {
            let op_norm = op.split_whitespace().collect::<Vec<_>>().join(" ");
            if base_targets.iter().any(|b| b == &op_norm) {
                let entry = base_decls_by_sel.entry(op_norm.clone()).or_default();
                for d in &other.decls {
                    entry.insert(d.prop_lower.clone(), normalize_css_val_for_eq(&d.value_raw));
                }
            }
            if state_parts
                .iter()
                .any(|sp| sp.split_whitespace().collect::<Vec<_>>().join(" ") == op_norm)
            {
                let entry = sibling_state_decls_by_part.entry(op_norm).or_default();
                for d in &other.decls {
                    entry.push((d.prop_lower.clone(), normalize_css_val_for_eq(&d.value_raw)));
                }
            }
        }
    };
    for other in all_rules {
        if other.rule_start == rule.rule_start && other.rule_end == rule.rule_end {
            continue;
        }
        collect_other(other);
    }
    for other in ctx.stylesheet_rules {
        if rule_matches_in_slice(other, all_rules)
            || rule_matches_in_slice(other, std::slice::from_ref(rule))
        {
            continue;
        }
        collect_other(other);
    }

    // Build surviving declarations on this state rule after ALL proposed edits combined.
    let mut own_surviving: Vec<(String, String)> = Vec::new();
    for d in &rule.decls {
        if let Some((_, _, repl)) = proposed_edits
            .iter()
            .find(|(s, e, _)| *s == d.full_start && *e == d.full_end)
        {
            if let Some(new_val) = repl {
                own_surviving.push((d.prop_lower.clone(), normalize_css_val_for_eq(new_val)));
            }
        } else {
            own_surviving.push((d.prop_lower.clone(), normalize_css_val_for_eq(&d.value_raw)));
        }
    }

    // If ANY selector part in this state rule would become indistinguishable from its
    // own base rule (0 surviving decls, or every surviving decl already identically
    // declared on that base selector), skip the edit.
    for (sp, base_sel) in state_parts.iter().zip(base_targets.iter()) {
        let sp_norm = sp.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut surviving = own_surviving.clone();
        if let Some(extra) = sibling_state_decls_by_part.get(&sp_norm) {
            surviving.extend(extra.iter().cloned());
        }
        if surviving.is_empty() {
            return true;
        }
        if let Some(base_decls) = base_decls_by_sel.get(base_sel) {
            if surviving
                .iter()
                .all(|(prop, val)| base_decls.get(prop).is_some_and(|bv| bv == val))
            {
                return true;
            }
        }
    }
    false
}

fn is_state_flag_class(clean_lower: &str) -> bool {
    if clean_lower.starts_with("state-") {
        return true;
    }
    if let Some(suffix) = clean_lower.strip_prefix("is-") {
        return matches!(
            suffix,
            "active"
                | "selected"
                | "open"
                | "opened"
                | "expanded"
                | "expand"
                | "checked"
                | "pressed"
                | "focused"
                | "focus"
                | "current"
                | "hovered"
                | "hover"
                | "dragging"
                | "dragged"
                | "target"
                | "on"
                | "enabled"
                | "disabled"
                | "highlight"
                | "highlighted"
                | "featured"
                | "glow"
                | "glowing"
                | "lit"
                | "hot"
                | "live"
                | "playing"
                | "recording"
                | "ghost"
                | "pulse"
                | "pulsing"
                | "unread"
                | "new"
                | "error"
                | "invalid"
                | "warning"
                | "warn"
                | "success"
                | "valid"
                | "danger"
                | "alert"
                | "pending"
                | "loading"
        );
    }
    if let Some(suffix) = clean_lower.strip_prefix("has-") {
        return matches!(
            suffix,
            "error"
                | "errors"
                | "invalid"
                | "warning"
                | "warn"
                | "success"
                | "focus"
                | "focused"
                | "active"
                | "selected"
                | "open"
                | "glow"
                | "highlight"
                | "highlighted"
                | "alert"
                | "notification"
                | "unread"
        );
    }
    false
}

fn is_camelcase_state_modifier_suffix(suffix: &str) -> bool {
    matches!(
        suffix.to_ascii_lowercase().as_str(),
        "ghost"
            | "glow"
            | "glowing"
            | "neon"
            | "active"
            | "selected"
            | "focus"
            | "focused"
            | "hover"
            | "hovered"
            | "open"
            | "opened"
            | "expanded"
            | "checked"
            | "pressed"
            | "current"
            | "highlight"
            | "highlighted"
            | "featured"
            | "lit"
            | "hot"
            | "live"
            | "on"
            | "error"
            | "invalid"
            | "warning"
            | "warn"
            | "success"
            | "danger"
            | "disabled"
            | "enabled"
            | "dragging"
            | "playing"
            | "recording"
            | "unread"
            | "new"
            | "pulse"
            | "pulsing"
            | "variant"
    )
}

/// Returns `true` if `rule` is a state-flag, variant, or modifier selector (e.g.
/// `[data-state="active"]`, `[data-variant=...]`, `[aria-selected="true"]`, `.is-active`,
/// `.has-error`, `.state-*`, BEM `--glow`/`--active`/`--ghost`, or a camelCase state modifier like
/// `.panelInputGhost` overriding base `.panelInput` in the same stylesheet, R2 #1).
fn selector_is_state_flag_or_variant(
    rule: &CssRuleSpan,
    all_rules: &[CssRuleSpan],
    ctx: &CssRewriteCtx<'_>,
) -> Option<&'static str> {
    if let Some(g) = ctx.standalone_guard {
        if !g.conditional_only_classes.is_empty() {
            let anchors =
                impeccable_detect::css_graph::extract_single_selector_anchors(&rule.selector);
            if !anchors.is_empty()
                && anchors
                    .iter()
                    .any(|a| g.conditional_only_classes.contains(a))
            {
                return Some("conditionally toggled state or variant class in component");
            }
        }
    }
    let lower = rule.selector.to_ascii_lowercase();
    for attr in [
        "[data-state",
        "[data-variant",
        "[data-active",
        "[data-selected",
        "[data-open",
        "[data-status",
        "[aria-selected",
        "[aria-current",
        "[aria-pressed",
        "[aria-expanded",
        "[aria-checked",
    ] {
        if lower.contains(attr) {
            return Some("state-flag or variant attribute selector");
        }
    }
    for part in split_top_level_commas(&rule.selector) {
        let base = strip_all_state_pseudos(&part);
        let segments: Vec<&str> = base
            .split(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~'))
            .filter(|s| !s.is_empty())
            .collect();
        // Check EVERY segment (including ancestor qualifiers like `.menu.is-open .entry`)
        // for curated `.is-*` / `.has-*` / `.state-*` state flags and BEM `--*` variants.
        for seg in &segments {
            for cls in seg.split('.').skip(1) {
                let clean = cls.split([':', '[']).next().unwrap_or("");
                let clean_lower = clean.to_ascii_lowercase();
                if is_state_flag_class(&clean_lower) {
                    return Some("state-flag class selector");
                }
                if let Some((_, modifier)) = clean_lower.split_once("--") {
                    if matches!(
                        modifier,
                        "glow"
                            | "neon"
                            | "ghost"
                            | "active"
                            | "selected"
                            | "focused"
                            | "highlighted"
                            | "highlight"
                            | "featured"
                            | "error"
                            | "warning"
                            | "success"
                    ) {
                        return Some("named variant or state-modifier selector");
                    }
                }
            }
        }
        let last = segments.last().copied().unwrap_or("");
        for cls in last.split('.').skip(1) {
            let clean = cls.split([':', '[']).next().unwrap_or("");
            // CamelCase state/modifier class overriding a base prefix class in the same
            // stylesheet (e.g. `.panelInputGhost` overriding `.panelInput` with only
            // border/color/shadow declarations, R2 #1). Require the suffix to be an
            // actual state/variant modifier so child elements like `.heroTitle` over
            // `.hero` are not falsely treated as state modifiers.
            let only_visual_overrides = !rule.decls.is_empty()
                && rule.decls.iter().all(|d| {
                    matches!(
                        d.prop_lower.as_str(),
                        "box-shadow"
                            | "text-shadow"
                            | "border"
                            | "border-color"
                            | "outline"
                            | "outline-color"
                            | "color"
                            | "background"
                            | "background-color"
                            | "opacity"
                    )
                });
            if only_visual_overrides && clean.len() >= 4 {
                let matches_base_prefix = |other: &CssRuleSpan| {
                    split_top_level_commas(&other.selector).iter().any(|op| {
                        let ob = strip_all_state_pseudos(op);
                        let ol = ob
                            .split(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~'))
                            .filter(|s| !s.is_empty())
                            .last()
                            .unwrap_or("");
                        ol.strip_prefix('.').is_some_and(|oc| {
                            let oc_clean = oc.split(['.', ':', '[']).next().unwrap_or("");
                            oc_clean.len() >= 3
                                && clean.len() > oc_clean.len()
                                && clean.starts_with(oc_clean)
                                && clean.as_bytes()[oc_clean.len()].is_ascii_uppercase()
                                && is_camelcase_state_modifier_suffix(&clean[oc_clean.len()..])
                        })
                    })
                };
                let has_base_prefix_in_sheet = all_rules.iter().any(|other| {
                    !(other.rule_start == rule.rule_start && other.rule_end == rule.rule_end)
                        && matches_base_prefix(other)
                }) || ctx.stylesheet_rules.iter().any(|other| {
                    !rule_matches_in_slice(other, all_rules)
                        && !rule_matches_in_slice(other, std::slice::from_ref(rule))
                        && matches_base_prefix(other)
                });
                if has_base_prefix_in_sheet {
                    return Some("state-modifier class overriding base rule");
                }
            }
        }
    }
    None
}

fn check_rule_dark_glow(
    rule: &CssRuleSpan,
    all_rules: &[CssRuleSpan],
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    let is_state_rule = strip_all_state_pseudos(&rule.selector) != rule.selector;
    let mut local_edits: Vec<SpanEdit> = Vec::new();
    let mut proposed_spans: Vec<(usize, usize, Option<String>)> = Vec::new();
    let mut first_proposed_line: Option<usize> = None;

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
        let mut max_removed_alpha: f64 = 0.0;

        for layer in &layers {
            let trimmed = strip_leading_css_comments(layer).trim();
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
            let glow_alpha = chromatic_glow_layer_alpha(trimmed);
            let is_glow = glow_alpha.is_some()
                && (!check_glow(&opts).is_empty()
                    || !scan_css_text_for_glow_with(
                        &format!("{}: {};", d.prop_lower, trimmed),
                        Some(effective_bg.map_or(ctx.dark_page, |bg| relative_luminance(&bg) < 0.1)),
                    )
                    .is_empty());
            if is_glow {
                removed_any = true;
                if let Some(a) = glow_alpha {
                    max_removed_alpha = max_removed_alpha.max(a);
                }
            } else {
                kept.push(trimmed.to_string());
            }
        }

        if !removed_any {
            continue;
        }

        // Round 7 (#32) & REN-2876: once a real outer chromatic glow layer was found on
        // this multi-layer `box-shadow` or `text-shadow`, also strip companion zero-offset
        // chromatic halo layers (keeping `inset` layers intact on glass-material surfaces
        // with `backdrop-filter` or translucent fills) and any leading inline comment
        // orphaned by a removed earlier layer.
        if !kept.is_empty() {
            let allow_inset_companion =
                is_box && !rule_has_glass_material(rule, ctx.stylesheet_rules);
            kept.retain(|l| !is_companion_chromatic_halo_layer(l, is_box, allow_inset_companion));
            for l in &mut kept {
                let cleaned = strip_leading_css_comments(l).to_string();
                *l = cleaned;
            }
            kept.retain(|l| !l.trim().is_empty());
        }

        // Cascade-truth gate: when a DOM is available and this is not a state-only selector,
        // verify at least one matched element actually fires `check_element_glow` (respects
        // opacity: 0, perceptibility floor, negative spread, and resolved backdrop).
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
        if d.important {
            skipped.push(SkipRecord {
                rule: "dark-glow".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "!important shadow override (state flag or modifier)".to_string(),
            });
            continue;
        }
        if let Some(reason) = selector_is_state_flag_or_variant(rule, all_rules, ctx) {
            skipped.push(SkipRecord {
                rule: "dark-glow".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: reason.to_string(),
            });
            continue;
        }
        let replacement_preview = (!kept.is_empty()).then(|| format_preserved_layer_list(&d.value_raw, &kept));
        if guards::selector_is_focus_state(&rule.selector) {
            skipped.push(SkipRecord {
                rule: "dark-glow".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "focus indicator shadow".to_string(),
            });
            continue;
        }
        if any_waived(ctx, matched_els, &rule.selector, "dark-glow") {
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

        // Round 4 guard (1a, #19): if removing an inline shadow would uncover an
        // underlying shadow utility class (e.g. `shadow-2xl`) or stylesheet shadow rule,
        // skip the element so we never unmask a shadow the author never shipped.
        if ctx.is_inline
            && kept.is_empty()
            && matched_els
                .iter()
                .any(|el| inline_shadow_removal_uncovers_underlying(el, &d.prop_lower, ctx))
        {
            skipped.push(SkipRecord {
                rule: "dark-glow".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "removing inline shadow would uncover underlying shadow class or rule"
                    .to_string(),
            });
            continue;
        }

        // Round 7 guard (#23 biglobe.ne.jp): never delete a non-state modifier CSS rule
        // whose only job is overriding a base shadow (e.g. `.Service.--plus` over `.Service`):
        // removing it uncovers the base shadow and erases the variant marker.
        if !ctx.is_inline
            && !is_state_rule
            && kept.is_empty()
            && css_modifier_shadow_removal_uncovers_base(rule, matched_els, &d.prop_lower, ctx)
        {
            skipped.push(SkipRecord {
                rule: "dark-glow".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "modifier rule overriding base shadow (removing would uncover base and erase variant marker)".to_string(),
            });
            continue;
        }

        // Round 8 guard (#34 Framer toggle): skip any `box-shadow` that is the
        // element's only visible edge because it has no border/gradient and its
        // fill nearly matches its parent background.
        if is_box
            && kept.is_empty()
            && !is_state_rule
            && matched_els
                .iter()
                .any(shadow_is_sole_visible_edge_against_parent)
        {
            skipped.push(SkipRecord {
                rule: "dark-glow".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "shadow is element's only visible edge (fill nearly matches parent background)"
                    .to_string(),
            });
            continue;
        }

        // Round 4 guard (1b, #17): skip a soft low-alpha shadow (<= 0.25) when it
        // may be the sole visual edge separating a button or interactive control
        // from its background.
        if is_box
            && kept.is_empty()
            && !is_state_rule
            && max_removed_alpha <= 0.25
            && (guards::selector_is_button_or_control(&rule.selector)
                || matched_els.iter().any(guards::element_is_button_or_control))
            && (matched_els.is_empty()
                || matched_els
                    .iter()
                    .any(|el| !control_has_visible_non_shadow_edge(el)))
        {
            skipped.push(SkipRecord {
                rule: "dark-glow".to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "low-alpha shadow may be sole edge of button or control".to_string(),
            });
            continue;
        }

        if first_proposed_line.is_none() {
            first_proposed_line = Some(d_line);
        }
        if kept.is_empty() {
            proposed_spans.push((d.full_start, d.full_end, None));
            push_decl_delete(
                ctx.file_source,
                d,
                "dark-glow",
                "remove-glow-shadow",
                format!("remove chromatic glow `{}` on {}", d.prop_lower, rule.selector),
                &mut local_edits,
            );
        } else {
            let all_kept_neutral = kept.iter().all(|l| is_neutral_elevation_layer(l));
            let suffix = if all_kept_neutral {
                "preserving neutral elevation"
            } else {
                "preserving non-glow shadow/ring layer"
            };
            let formatted_kept = replacement_preview
                .unwrap_or_else(|| format_preserved_layer_list(&d.value_raw, &kept));
            proposed_spans.push((d.full_start, d.full_end, Some(formatted_kept.clone())));
            push_value_replace(
                ctx.file_source,
                d,
                formatted_kept,
                "dark-glow",
                "strip-glow-layer",
                format!("strip chromatic glow layer from `{}` on {} ({suffix})", d.prop_lower, rule.selector),
                &mut local_edits,
            );
        }
    }

    if !local_edits.is_empty() {
        if is_state_rule
            && state_rule_would_equal_base(rule, all_rules, &proposed_spans, ctx)
        {
            skipped.push(SkipRecord {
                rule: "dark-glow".to_string(),
                line: first_proposed_line.unwrap_or_else(|| line_of_offset(ctx.file_source, rule.rule_start)),
                snippet: rule.selector.clone(),
                reason: "removing state glow would leave interactive state identical to base rule"
                    .to_string(),
            });
            return;
        }
        edits.extend(local_edits);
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
    all_rules: &[CssRuleSpan],
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    let mut is_selectable_variant: Option<bool> = None;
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

    let last_bg_decl_start = rule
        .decls
        .iter()
        .rev()
        .find(|d| matches!(d.prop_lower.as_str(), "background" | "background-image"))
        .map(|d| d.full_start);
    let mut winning_paired_trim: Option<(Vec<usize>, &'static str)> = None;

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
        let mut kept_layer_indices: Vec<usize> = Vec::new();
        let mut matched_rule: Option<&'static str> = None;

        for (layer_idx, layer) in layers.iter().enumerate() {
            let trimmed = strip_leading_css_comments(layer).trim();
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
            kept_layer_indices.push(layer_idx);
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
        if any_waived(ctx, matched_els, &rule.selector, rule_id)
            || any_waived(ctx, matched_els, &rule.selector, "radial-halo")
            || any_waived(ctx, matched_els, &rule.selector, "radial-spotlight-glow")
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
        let selectable_variant = *is_selectable_variant
            .get_or_insert_with(|| elements_are_selectable_variant_layer(matched_els, all_rules, ctx));
        if selectable_variant {
            skipped.push(SkipRecord {
                rule: rule_id.to_string(),
                line: d_line,
                snippet: rule.selector.clone(),
                reason: "selectable variant layer (sibling layers switched by CSS state, controls, or script)"
                    .to_string(),
            });
            continue;
        }

        // Round 4 guard (2, #44): for stylesheet radial-glow rules on non-pseudo elements,
        // do not strip one orb of a sibling radial-glow series if sibling orbs in the same
        // container aren't also matched by this rule.
        let is_pseudo = rule.selector.contains("::before")
            || rule.selector.contains("::after")
            || rule.selector.contains(":before")
            || rule.selector.contains(":after");
        if !ctx.is_inline && !is_pseudo && !matched_els.is_empty() {
            let matched_ids: HashSet<_> = matched_els.iter().map(|e| e.id()).collect();
            let has_unmatched_glow_sibling = matched_els.iter().any(|el| {
                el.parent_element().is_some_and(|parent| {
                    parent.children().iter().any(|sib| {
                        !matched_ids.contains(&sib.id())
                            && matches!(sib.tag_lower().as_str(), "div" | "span")
                            && sib.children().is_empty()
                            && sib.text_content().trim().is_empty()
                            && is_decorative_radial_orb_element(sib)
                    })
                })
            });
            if has_unmatched_glow_sibling {
                skipped.push(SkipRecord {
                    rule: rule_id.to_string(),
                    line: d_line,
                    snippet: rule.selector.clone(),
                    reason: "sibling radial-glow series cannot be removed whole (remove all or none)"
                        .to_string(),
                });
                continue;
            }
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
                format_preserved_layer_list(&d.value_raw, &kept),
                rule_id,
                "strip-radial-glow-layer",
                format!("strip decorative radial-gradient layer on {} (preserving base surface)", rule.selector),
                edits,
            );
            if last_bg_decl_start == Some(d.full_start)
                && layers.len() >= 2
                && !kept_layer_indices.is_empty()
                && kept_layer_indices.len() < layers.len()
            {
                winning_paired_trim = Some((kept_layer_indices, rule_id));
            }
        }
    }
    if let Some((indices, rule_id)) = winning_paired_trim {
        trim_paired_background_layer_lists(rule, &indices, rule_id, ctx, edits);
    }
}

/// Returns `true` when `el` is an empty decorative radial-gradient glow orb
/// (`radial-gradient(` in inline style, Tailwind class, or computed `backgroundImage`,
/// excluding dot-grid patterns and masked textures).
pub fn is_decorative_radial_orb_element(el: &StaticElement<'_>) -> bool {
    let style_attr = el.get_attribute("style").unwrap_or("");
    let class_attr = el.get_attribute("class").unwrap_or("");
    let computed_bg = sv(el.style(), "backgroundImage");
    let lower_style = style_attr.to_ascii_lowercase();
    let lower_class = class_attr.to_ascii_lowercase();
    let lower_computed = computed_bg.to_ascii_lowercase();

    // Masked elements (e.g. noise/grid textures inside the same backdrop div) are NOT radial orbs.
    if lower_style.contains("mask-image")
        || lower_style.contains("mask:")
        || lower_class.contains("mask-image")
        || !sv(el.style(), "maskImage").is_empty()
        || !sv(el.style(), "webkitMaskImage").is_empty()
    {
        return false;
    }

    let bg_candidate = if lower_style.contains("radial-gradient(") {
        style_attr
    } else if lower_computed.contains("radial-gradient(") {
        computed_bg
    } else if lower_class.contains("radial-gradient(") {
        class_attr
    } else {
        return false;
    };
    !is_dot_pattern_radial(bg_candidate) && !is_rich_opaque_radial_composition(bg_candidate)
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
        if any_waived(ctx, matched_els, &rule.selector, "bounce-easing") {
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
        if any_waived(ctx, matched_els, &rule.selector, "pulsing-dot") {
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
        if any_waived(ctx, matched_els, &rule.selector, "repeating-stripes-gradient") {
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

/// When layers are stripped from a multi-layer `background` or `background-image`,
/// shorten parallel comma-separated layer lists (`background-size`, `background-position`,
/// `background-repeat`, etc.) to the exact surviving layer indices (R3 #15).
fn trim_paired_background_layer_lists(
    rule: &CssRuleSpan,
    kept_image_indices: &[usize],
    rule_id: &str,
    ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
) {
    if kept_image_indices.is_empty() {
        return;
    }
    for pd in &rule.decls {
        if !matches!(
            pd.prop_lower.as_str(),
            "background-size"
                | "background-position"
                | "background-position-x"
                | "background-position-y"
                | "background-repeat"
                | "background-origin"
                | "background-clip"
                | "background-attachment"
        ) {
            continue;
        }
        if edits.iter().any(|e| e.start <= pd.value_start && e.end >= pd.value_end) {
            continue;
        }
        let vals = split_top_level_commas(&pd.value_raw);
        if vals.len() < 2 {
            continue;
        }
        let trimmed: Vec<String> = kept_image_indices
            .iter()
            .map(|&idx| vals[idx % vals.len()].trim().to_string())
            .collect();
        let replacement = format_preserved_layer_list(&pd.value_raw, &trimmed);
        if replacement != pd.value_raw.trim() {
            push_value_replace(
                ctx.file_source,
                pd,
                replacement,
                rule_id,
                "trim-paired-background-layer-list",
                format!("shorten paired `{}` to match surviving layers on {}", pd.prop_lower, rule.selector),
                edits,
            );
        }
    }
}

/// Returns `true` if a preceding CSS section/rule comment (up to 1 sibling rule back)
/// marks `rule` as a selectable design, preset, theme, or variant option (e.g.
/// `/* Design 2: Grid Mask */` sibling of `Design 1` / `Design 3`, R3 #11 & #19).
fn preceding_comment_marks_selectable_variant(
    rule: &CssRuleSpan,
    all_rules: &[CssRuleSpan],
    file_source: &str,
) -> bool {
    static VARIANT_COMMENT_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)\b(?:design|variant|preset|option|theme|style|mode|pattern|background)\s*(?:#?\d+\b|:\s*[^*/\n]*\bgrid\b)")
            .expect("VARIANT_COMMENT_RE")
    });
    let rule_idx = all_rules
        .iter()
        .position(|r| r.rule_start == rule.rule_start && r.rule_end == rule.rule_end);
    // Inspect the gap immediately before `rule`, and if there is no comment there,
    // also inspect the gap before the immediately preceding sibling rule (e.g.
    // `/* Design 2: Grid Mask */ .grid-mask-bg { ... } .grid-pattern { ... }`).
    let mut check_starts = vec![rule.rule_start];
    if let Some(i) = rule_idx {
        if i > 0 {
            let prev = &all_rules[i - 1];
            let between = &file_source[prev.rule_end..rule.rule_start];
            if !between.contains("/*") && !between.contains('}') {
                check_starts.push(prev.rule_start);
            }
        }
    }
    for (step, &target_start) in check_starts.iter().enumerate() {
        let prev_end = if step == 0 {
            rule_idx
                .and_then(|i| i.checked_sub(1))
                .map_or(0, |i| all_rules[i].rule_end)
        } else {
            rule_idx
                .and_then(|i| i.checked_sub(2))
                .map_or(0, |i| all_rules[i].rule_end)
        };
        if prev_end >= target_start || target_start > file_source.len() {
            continue;
        }
        let gap = &file_source[prev_end..target_start];
        if let (Some(cs), Some(ce)) = (gap.rfind("/*"), gap.rfind("*/")) {
            if cs < ce {
                let comment_body = &gap[cs + 2..ce];
                if VARIANT_COMMENT_RE.is_match(comment_body) {
                    return true;
                }
            }
        }
    }
    false
}

/// Returns `true` if `cls` is a generic CSS/Tailwind layout, visual, state, or
/// scroll-reveal utility class rather than a semantic layer-group or variant class.
fn is_generic_layer_utility_class(cls: &str) -> bool {
    let lower = cls.to_ascii_lowercase();
    if lower.len() < 2 {
        return true;
    }
    if matches!(
        lower.as_str(),
        "absolute"
            | "fixed"
            | "relative"
            | "static"
            | "sticky"
            | "inset-0"
            | "inset-x-0"
            | "inset-y-0"
            | "top-0"
            | "right-0"
            | "bottom-0"
            | "left-0"
            | "w-full"
            | "h-full"
            | "w-screen"
            | "h-screen"
            | "min-h-screen"
            | "min-w-full"
            | "size-full"
            | "pointer-events-none"
            | "pointer-events-auto"
            | "select-none"
            | "overflow-hidden"
            | "overflow-clip"
            | "overflow-visible"
            | "overflow-auto"
            | "block"
            | "inline"
            | "inline-block"
            | "flex"
            | "inline-flex"
            | "grid"
            | "inline-grid"
            | "hidden"
            | "invisible"
            | "visible"
            | "active"
            | "selected"
            | "current"
            | "open"
            | "show"
            | "shown"
            | "is-active"
            | "is-visible"
            | "is-open"
            | "is-selected"
            | "on"
            | "off"
            | "transition"
            | "transition-all"
            | "transition-opacity"
            | "transition-colors"
            | "transition-transform"
            | "ease-in"
            | "ease-out"
            | "ease-in-out"
            | "ease-linear"
            | "sr-only"
            | "not-sr-only"
            | "container"
            | "mx-auto"
            | "my-auto"
            | "items-center"
            | "justify-center"
            | "flex-col"
            | "flex-row"
            | "flex-1"
            | "grow"
            | "shrink-0"
            | "rounded"
            | "rounded-none"
            | "rounded-full"
            | "border"
            | "shadow"
            | "blur"
            | "backdrop-blur"
            | "reveal"
            | "scroll-reveal"
            | "fade-in"
            | "fade-up"
            | "fade-down"
            | "animate-on-scroll"
            | "aos"
            | "appear"
            | "stagger"
            | "parallax"
            | "bg-transparent"
            | "bg-black"
            | "bg-white"
            | "bg-current"
            | "bg-inherit"
            | "bg-none"
    ) {
        return true;
    }
    const UTILITY_PREFIXES: &[&str] = &[
        "z-",
        "opacity-",
        "duration-",
        "delay-",
        "scale-",
        "translate-",
        "rotate-",
        "skew-",
        "origin-",
        "top-",
        "right-",
        "bottom-",
        "left-",
        "inset-",
        "w-",
        "h-",
        "min-w-",
        "min-h-",
        "max-w-",
        "max-h-",
        "size-",
        "p-",
        "px-",
        "py-",
        "pt-",
        "pr-",
        "pb-",
        "pl-",
        "m-",
        "mx-",
        "my-",
        "mt-",
        "mr-",
        "mb-",
        "ml-",
        "gap-",
        "space-",
        "rounded-",
        "border-",
        "ring-",
        "shadow-",
        "blur-",
        "backdrop-",
        "mix-blend-",
        "bg-blend-",
        "bg-gradient-",
        "bg-opacity-",
        "bg-[",
        "bg-slate-",
        "bg-gray-",
        "bg-zinc-",
        "bg-neutral-",
        "bg-stone-",
        "bg-red-",
        "bg-orange-",
        "bg-amber-",
        "bg-yellow-",
        "bg-lime-",
        "bg-green-",
        "bg-emerald-",
        "bg-teal-",
        "bg-cyan-",
        "bg-sky-",
        "bg-blue-",
        "bg-indigo-",
        "bg-violet-",
        "bg-purple-",
        "bg-fuchsia-",
        "bg-pink-",
        "bg-rose-",
        "from-",
        "via-",
        "to-",
        "text-",
        "font-",
        "leading-",
        "tracking-",
        "sm:",
        "md:",
        "lg:",
        "xl:",
        "2xl:",
        "dark:",
        "hover:",
        "focus:",
        "group-hover:",
        "peer-",
        "data-[",
        "aria-[",
        "col-",
        "row-",
        "grid-cols-",
        "grid-rows-",
        "aspect-",
        "object-",
        "overflow-",
        "cursor-",
        "animate-",
    ];
    UTILITY_PREFIXES.iter().any(|p| lower.starts_with(p))
}

/// Returns `true` when `el` is a visual/background/swatch layer rather than a
/// prose-bearing content panel (such as a feature tab panel, carousel slide with
/// marketing copy, form, or article).
fn is_visual_variant_layer(el: &StaticElement<'_>, is_parent_wrapper: bool) -> bool {
    let tag = el.tag_lower();
    if matches!(
        tag.as_str(),
        "input"
            | "label"
            | "button"
            | "select"
            | "option"
            | "optgroup"
            | "textarea"
            | "form"
            | "fieldset"
            | "legend"
            | "script"
            | "style"
            | "link"
            | "meta"
            | "noscript"
            | "template"
            | "head"
            | "title"
            | "nav"
            | "header"
            | "footer"
            | "main"
            | "article"
            | "aside"
            | "table"
            | "ul"
            | "ol"
            | "p"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
    ) {
        return false;
    }
    let max_text_len = if is_parent_wrapper { 40 } else { 60 };
    if el.text_content().trim().len() > max_text_len {
        return false;
    }
    let mut stack = el.children();
    let mut visited = 0usize;
    while let Some(child) = stack.pop() {
        visited += 1;
        if visited > 128 {
            break;
        }
        let ct = child.tag_lower();
        if ct == "svg" || ct == "canvas" || ct == "picture" || ct == "img" {
            continue;
        }
        if matches!(
            ct.as_str(),
            "p" | "form"
                | "table"
                | "ul"
                | "ol"
                | "article"
                | "textarea"
                | "blockquote"
                | "pre"
                | "input"
                | "select"
                | "button"
                | "nav"
        ) {
            return false;
        }
        if is_parent_wrapper
            && matches!(ct.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "a")
        {
            return false;
        }
        stack.extend(child.children());
    }
    true
}

/// Split a single CSS selector into `(ancestor_prefix, subject_compound)`,
/// respecting `[...]` attribute brackets and `(...)` functional pseudo-classes.
fn split_selector_prefix_and_subject(sel: &str) -> (&str, &str) {
    let bytes = sel.as_bytes();
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut in_quote: Option<u8> = None;
    let mut last_split = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => in_quote = Some(b),
            b'(' => paren_depth += 1,
            b')' => paren_depth = paren_depth.saturating_sub(1),
            b'[' => bracket_depth += 1,
            b']' => bracket_depth = bracket_depth.saturating_sub(1),
            b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'+' | b'~'
                if paren_depth == 0 && bracket_depth == 0 =>
            {
                last_split = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    (&sel[..last_split], sel[last_split..].trim())
}

struct ParsedSubject<'a> {
    classes: Vec<&'a str>,
    ids: Vec<&'a str>,
    has_attr: bool,
    has_pseudo_element: bool,
    has_ephemeral_pseudo: bool,
}

fn parse_compound_subject(compound: &str) -> ParsedSubject<'_> {
    let mut classes = Vec::new();
    let mut ids = Vec::new();
    let mut has_attr = false;
    let mut has_pseudo_element = false;
    let mut has_ephemeral_pseudo = false;
    let bytes = compound.as_bytes();
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut in_quote: Option<u8> = None;
    let mut i = 0usize;
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => {
                in_quote = Some(b);
                i += 1;
            }
            b'(' => {
                paren_depth += 1;
                i += 1;
            }
            b')' => {
                paren_depth = paren_depth.saturating_sub(1);
                i += 1;
            }
            b'[' if paren_depth == 0 => {
                if bracket_depth == 0 {
                    has_attr = true;
                }
                bracket_depth += 1;
                i += 1;
            }
            b']' if paren_depth == 0 => {
                bracket_depth = bracket_depth.saturating_sub(1);
                i += 1;
            }
            b'.' if paren_depth == 0 && bracket_depth == 0 => {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len() && is_ident(bytes[end]) {
                    end += 1;
                }
                if end > start {
                    classes.push(&compound[start..end]);
                }
                i = end;
            }
            b'#' if paren_depth == 0 && bracket_depth == 0 => {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len() && is_ident(bytes[end]) {
                    end += 1;
                }
                if end > start {
                    ids.push(&compound[start..end]);
                }
                i = end;
            }
            b':' if paren_depth == 0 && bracket_depth == 0 => {
                let double = bytes.get(i + 1) == Some(&b':');
                let start = if double { i + 2 } else { i + 1 };
                let mut end = start;
                while end < bytes.len() && is_ident(bytes[end]) {
                    end += 1;
                }
                let name = &compound[start..end];
                if double
                    || name.eq_ignore_ascii_case("before")
                    || name.eq_ignore_ascii_case("after")
                {
                    has_pseudo_element = true;
                } else if name.eq_ignore_ascii_case("hover")
                    || name.eq_ignore_ascii_case("focus")
                    || name.eq_ignore_ascii_case("focus-visible")
                    || name.eq_ignore_ascii_case("focus-within")
                    || name.eq_ignore_ascii_case("active")
                {
                    has_ephemeral_pseudo = true;
                }
                i = end;
            }
            _ => i += 1,
        }
    }
    ParsedSubject {
        classes,
        ids,
        has_attr,
        has_pseudo_element,
        has_ephemeral_pseudo,
    }
}

fn strip_important_trimmed(val: &str) -> &str {
    let t = val.trim();
    let bytes = t.as_bytes();
    if bytes.len() >= 10 && bytes[bytes.len() - 10..].eq_ignore_ascii_case(b"!important") {
        t[..bytes.len() - 10].trim()
    } else {
        t
    }
}

fn parse_opacity_number(val: &str) -> Option<f32> {
    let v = strip_important_trimmed(val);
    if let Some(pct) = v.strip_suffix('%') {
        pct.trim().parse::<f32>().ok().map(|n| n / 100.0)
    } else {
        v.parse::<f32>().ok()
    }
}

/// Returns `true` if `rule` hides its target element as a switcher base state
/// (`display: none`, `visibility: hidden`, or `opacity: 0` without a scroll-reveal
/// `transform: translate(...)` offset).
fn css_rule_hides_layer(rule: &CssRuleSpan) -> bool {
    let mut last_display: Option<&str> = None;
    let mut last_visibility: Option<&str> = None;
    let mut last_opacity: Option<f32> = None;
    let mut is_abs_or_fixed = false;
    let mut has_translate = false;
    for d in &rule.decls {
        match d.prop_lower.as_str() {
            "display" => last_display = Some(strip_important_trimmed(&d.value_raw)),
            "visibility" => last_visibility = Some(strip_important_trimmed(&d.value_raw)),
            "opacity" => last_opacity = parse_opacity_number(&d.value_raw),
            "position" => {
                let v = strip_important_trimmed(&d.value_raw);
                if v.eq_ignore_ascii_case("absolute") || v.eq_ignore_ascii_case("fixed") {
                    is_abs_or_fixed = true;
                }
            }
            "transform" => {
                if d.value_raw.to_ascii_lowercase().contains("translate") {
                    has_translate = true;
                }
            }
            _ => {}
        }
    }
    if last_display.is_some_and(|v| v.eq_ignore_ascii_case("none")) {
        return true;
    }
    if last_visibility
        .is_some_and(|v| v.eq_ignore_ascii_case("hidden") || v.eq_ignore_ascii_case("collapse"))
    {
        return true;
    }
    if last_opacity.is_some_and(|o| o <= 0.001) {
        return is_abs_or_fixed || !has_translate;
    }
    false
}

/// Returns `true` if `rule` reveals its target element (`display != none`,
/// `visibility: visible`, or `opacity > 0`).
fn css_rule_reveals_layer(rule: &CssRuleSpan) -> bool {
    let mut last_display: Option<&str> = None;
    let mut last_visibility: Option<&str> = None;
    let mut last_opacity: Option<f32> = None;
    for d in &rule.decls {
        match d.prop_lower.as_str() {
            "display" => last_display = Some(strip_important_trimmed(&d.value_raw)),
            "visibility" => last_visibility = Some(strip_important_trimmed(&d.value_raw)),
            "opacity" => last_opacity = parse_opacity_number(&d.value_raw),
            _ => {}
        }
    }
    last_display.is_some_and(|v| !v.is_empty() && !v.eq_ignore_ascii_case("none"))
        || last_visibility.is_some_and(|v| v.eq_ignore_ascii_case("visible"))
        || last_opacity.is_some_and(|o| o > 0.05)
}

/// Split `s` on top-level commas while respecting `(...)`, `[...]`, and quoted
/// strings (`'...'`, `"..."`, `` `...` ``) with backslash escapes.
fn split_commas_quoted(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let bytes = s.as_bytes();
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut in_quote: Option<u8> = None;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' | b'"' | b'`' => in_quote = Some(b),
            b'(' => paren_depth += 1,
            b')' => paren_depth = paren_depth.saturating_sub(1),
            b'[' => bracket_depth += 1,
            b']' => bracket_depth = bracket_depth.saturating_sub(1),
            b',' if paren_depth == 0 && bracket_depth == 0 => {
                parts.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(&s[start..]);
    parts
}

/// Strip dynamic `:checked` and `[data-*]` state qualifiers (including functional
/// pseudo-classes like `:not([data-off])` or `:has(:checked)` that wrap them) from
/// an ancestor/sibling selector prefix so static structural scopes (e.g. `.modal `,
/// `.host `, `.stage > `, `#pick-b ~ `) remain valid CSS for `matching_ids_quiet`.
fn strip_dynamic_state_from_prefix(prefix: &str) -> String {
    let mut out = String::with_capacity(prefix.len());
    let bytes = prefix.as_bytes();
    let mut in_quote: Option<u8> = None;
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(q) = in_quote {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                out.push('\\');
                if let Some(escaped) = prefix[i + 1..].chars().next() {
                    out.push(escaped);
                    i += 1 + escaped.len_utf8();
                } else {
                    i += 1;
                }
                continue;
            }
            if bytes[i] == q {
                in_quote = None;
            }
            if let Some(ch) = prefix[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            in_quote = Some(bytes[i]);
            out.push(bytes[i] as char);
            i += 1;
            continue;
        }
        if bytes[i] == b':' {
            // Check `:checked` (bounded identifier).
            if bytes.len() - i >= 8 && bytes[i..i + 8].eq_ignore_ascii_case(b":checked") {
                let after = i + 8;
                if after >= bytes.len() || !is_ident_byte(bytes[after]) {
                    i = after;
                    continue;
                }
            }
            // Check functional pseudo-classes like `:not(...)`, `:is(...)`, `:where(...)`, `:has(...)`.
            let mut end_name = i + 1;
            while end_name < bytes.len() && is_ident_byte(bytes[end_name]) {
                end_name += 1;
            }
            if end_name > i + 1 && bytes.get(end_name) == Some(&b'(') {
                if let Some(inner) = extract_balanced_paren_inner(&prefix[end_name + 1..]) {
                    let full_end = end_name + 1 + inner.len() + 1;
                    let func_name = &prefix[i + 1..end_name];
                    let inner_lower = inner.to_ascii_lowercase();
                    if inner_lower.contains("[data-") || inner_lower.contains(":checked") {
                        if func_name.eq_ignore_ascii_case("is")
                            || func_name.eq_ignore_ascii_case("where")
                            || func_name.eq_ignore_ascii_case("matches")
                        {
                            let cleaned_branches: Vec<String> = split_commas_quoted(inner)
                                .into_iter()
                                .map(|branch| {
                                    strip_dynamic_state_from_prefix(branch)
                                        .trim()
                                        .trim_start_matches(['>', '+', '~', ' ', '\t'])
                                        .trim_end_matches(['>', '+', '~', ' ', '\t'])
                                        .to_string()
                                })
                                .collect();
                            // Preserve static scopes inside `:is()`/`:where()` when every branch
                            // still has a non-empty static selector; if any branch was pure dynamic
                            // state, the disjunction can match any ancestor so drop the pseudo.
                            let branch_has_static = |b: &str| {
                                b.bytes().any(|c| {
                                    !matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'+' | b'~' | b'*')
                                })
                            };
                            if !cleaned_branches.is_empty()
                                && cleaned_branches.iter().all(|b| branch_has_static(b))
                            {
                                out.push(':');
                                out.push_str(func_name);
                                out.push('(');
                                out.push_str(&cleaned_branches.join(", "));
                                out.push(')');
                            }
                        }
                        i = full_end;
                        continue;
                    }
                    out.push_str(&prefix[i..full_end]);
                    i = full_end;
                    continue;
                }
            }
        }
        if bytes[i] == b'[' && bytes.len() - i >= 6 && bytes[i..i + 6].eq_ignore_ascii_case(b"[data-") {
            let mut j = i + 6;
            let mut in_quote: Option<u8> = None;
            while j < bytes.len() {
                let b = bytes[j];
                if let Some(q) = in_quote {
                    if b == b'\\' {
                        j += 2;
                        continue;
                    }
                    if b == q {
                        in_quote = None;
                    }
                    j += 1;
                    continue;
                }
                if b == b'"' || b == b'\'' {
                    in_quote = Some(b);
                } else if b == b']' {
                    j += 1;
                    break;
                }
                j += 1;
            }
            // If `[data-*]` was a standalone element between two combinators (e.g. `.a > [data-x] > .b`),
            // keep a wildcard `*` placeholder so the combinator chain remains valid CSS (`.a > * > .b`).
            let prev_is_comb = out.trim_end().ends_with(['>', '+', '~']);
            let next_is_comb = prefix[j..].trim_start().starts_with(['>', '+', '~']);
            if prev_is_comb && next_is_comb {
                out.push_str(" * ");
            }
            i = j;
            continue;
        }
        if let Some(ch) = prefix[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Returns the subset of `visual_siblings` whose surrounding ancestor/sibling
/// conditions satisfy `prefix` (the selector portion before the subject compound).
fn prefix_matching_sibling_indices(
    prefix: &str,
    visual_siblings: &[StaticElement<'_>],
) -> HashSet<usize> {
    let all_indices = || (0..visual_siblings.len()).collect::<HashSet<usize>>();
    if prefix.trim().is_empty() {
        return all_indices();
    }
    let cleaned = strip_dynamic_state_from_prefix(prefix);
    let cleaned_trim = cleaned.trim();
    // If the prefix only consisted of dynamic `[data-*]` / `:checked` plus combinators,
    // no static ancestor constraint remains.
    let has_static_scope = cleaned_trim
        .bytes()
        .any(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'+' | b'~'));
    if !has_static_scope {
        return all_indices();
    }
    // Trim leading stray combinators left over after removing a leading `[data-*]`.
    let cleaned_probe = cleaned_trim.trim_start_matches(['>', '+', '~', ' ', '\t']);
    if cleaned_probe.is_empty() {
        return all_indices();
    }
    let probe_selector = format!("{cleaned_probe} *");
    let doc = visual_siblings[0].doc;
    let cand_ids: Vec<_> = visual_siblings.iter().map(|s| s.id()).collect();
    let Some(matched) = doc.matching_ids_quiet(&probe_selector, &cand_ids) else {
        return HashSet::new();
    };
    let matched_set: HashSet<_> = matched.into_iter().collect();
    visual_siblings
        .iter()
        .enumerate()
        .filter(|(_, s)| matched_set.contains(&s.id()))
        .map(|(i, _)| i)
        .collect()
}

fn selector_has_checked_combinator(sel: &str) -> bool {
    let lower = sel.to_ascii_lowercase();
    let Some(pos) = lower.find(":checked") else {
        return false;
    };
    let after = &lower[pos + ":checked".len()..];
    after.contains('~') || after.contains('+')
}

fn selector_has_non_color_scheme_data_attr(sel: &str) -> bool {
    let lower = sel.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(rel) = lower[from..].find("[data-") {
        let start = from + rel;
        let rest = &lower[start..];
        let end = rest.find(']').map_or(rest.len(), |i| i + 1);
        let attr_sel = &rest[..end];
        let is_color_scheme = attr_sel.contains("data-color-scheme")
            || attr_sel.contains("data-theme=\"dark\"")
            || attr_sel.contains("data-theme='dark'")
            || attr_sel.contains("data-theme=\"light\"")
            || attr_sel.contains("data-theme='light'");
        if !is_color_scheme {
            return true;
        }
        from = start + end;
    }
    false
}

fn subject_matches_element(subj: &ParsedSubject<'_>, el: &StaticElement<'_>) -> bool {
    if subj.classes.is_empty() && subj.ids.is_empty() {
        return false;
    }
    let el_id = el.id_attr();
    for id in &subj.ids {
        if el_id != *id {
            return false;
        }
    }
    if !subj.classes.is_empty() {
        let el_classes: Vec<&str> = el.class_name().split_whitespace().collect();
        for cls in &subj.classes {
            if !el_classes.contains(cls) {
                return false;
            }
        }
    }
    true
}

/// Signal 1: CSS mutually-exclusive sibling layer stack — either a shared non-utility
/// class hidden by default and revealed by a state qualifier (`.pane` -> `.pane.active`
/// / `.pane[data-*]` / `:checked ~ .pane`), or `>= 2` sibling layers individually
/// revealed by `:checked ~` or `[data-*]` state selectors.
fn css_toggles_sibling_layers(
    layer_idx: usize,
    visual_siblings: &[StaticElement<'_>],
    shared_classes: &[&str],
    all_rules: &[CssRuleSpan],
    stylesheet_rules: &[CssRuleSpan],
) -> bool {
    let mut hidden_shared: HashSet<&str> = HashSet::new();
    let mut revealed_shared: HashSet<&str> = HashSet::new();
    let mut hidden_sibs: HashSet<usize> = HashSet::new();
    let mut checked_revealed_sibs: HashSet<usize> = HashSet::new();
    let mut data_revealed_sibs: HashSet<usize> = HashSet::new();

    for rule in all_rules.iter().chain(stylesheet_rules.iter()) {
        let hides = css_rule_hides_layer(rule);
        let reveals = css_rule_reveals_layer(rule);
        if !hides && !reveals {
            continue;
        }
        for part in split_commas_quoted(&rule.selector) {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let (prefix, compound) = split_selector_prefix_and_subject(trimmed);
            let subj = parse_compound_subject(compound);
            if subj.has_pseudo_element || subj.has_ephemeral_pseudo {
                continue;
            }
            let scope_matches = prefix_matching_sibling_indices(prefix, visual_siblings);
            if scope_matches.is_empty() {
                continue;
            }

            if hides {
                if scope_matches.contains(&layer_idx) && scope_matches.len() >= 2 {
                    for &cls in shared_classes {
                        if subj.classes.len() == 1
                            && subj.classes[0] == cls
                            && subj.ids.is_empty()
                            && !subj.has_attr
                        {
                            hidden_shared.insert(cls);
                        }
                    }
                }
                for (i, sib) in visual_siblings.iter().enumerate() {
                    if scope_matches.contains(&i) && subject_matches_element(&subj, sib) {
                        hidden_sibs.insert(i);
                    }
                }
            }

            if reveals {
                let is_checked = selector_has_checked_combinator(trimmed);
                let has_data_attr = selector_has_non_color_scheme_data_attr(trimmed);
                if scope_matches.contains(&layer_idx) {
                    for &cls in shared_classes {
                        if subj.classes.contains(&cls)
                            && (subj.classes.len() >= 2 || subj.has_attr || is_checked)
                        {
                            revealed_shared.insert(cls);
                        }
                    }
                }
                if is_checked {
                    for (i, sib) in visual_siblings.iter().enumerate() {
                        if scope_matches.contains(&i) && subject_matches_element(&subj, sib) {
                            checked_revealed_sibs.insert(i);
                        }
                    }
                }
                if has_data_attr {
                    for (i, sib) in visual_siblings.iter().enumerate() {
                        if scope_matches.contains(&i) && subject_matches_element(&subj, sib) {
                            data_revealed_sibs.insert(i);
                        }
                    }
                }
            }
        }
    }

    if shared_classes
        .iter()
        .any(|cls| hidden_shared.contains(cls) && revealed_shared.contains(cls))
    {
        return true;
    }
    if checked_revealed_sibs.len() >= 2 && checked_revealed_sibs.contains(&layer_idx) {
        return true;
    }
    if hidden_sibs.len() >= 2
        && hidden_sibs.contains(&layer_idx)
        && data_revealed_sibs.len() >= 2
        && data_revealed_sibs.contains(&layer_idx)
    {
        return true;
    }
    false
}

fn is_framework_noise_data_attr(name_lower: &str) -> bool {
    name_lower.starts_with("data-v-")
        || name_lower.starts_with("data-astro-")
        || name_lower.starts_with("data-svelte-")
        || name_lower.starts_with("data-radix-")
        || name_lower.starts_with("data-headlessui-")
        || matches!(
            name_lower,
            "data-testid"
                | "data-test-id"
                | "data-cy"
                | "data-qa"
                | "data-slot"
                | "data-state"
                | "data-orientation"
                | "data-side"
                | "data-align"
                | "data-aos"
                | "data-scroll"
                | "data-speed"
                | "data-active"
                | "data-open"
                | "data-selected"
                | "data-hidden"
                | "data-visible"
                | "data-impeccable-ignore"
        )
}

fn is_trivial_switcher_value(val_lower: &str) -> bool {
    val_lower.len() < 2
        || matches!(
            val_lower,
            "true"
                | "false"
                | "yes"
                | "no"
                | "on"
                | "off"
                | "none"
                | "auto"
                | "default"
                | "null"
                | "undefined"
                | "all"
                | "active"
                | "open"
                | "closed"
                | "hidden"
                | "visible"
        )
}

/// Extract common `-` or `_` separated prefixes shared by `>= 2` sibling identifiers
/// (e.g. `pane-solid`, `pane-lines` -> suffixes `solid`, `lines` keyed by sibling index).
fn collect_shared_prefix_suffixes(per_sib: &[Vec<String>]) -> Vec<(usize, String)> {
    let mut by_prefix: HashMap<String, Vec<(usize, String)>> = HashMap::new();
    for (i, idents) in per_sib.iter().enumerate() {
        for ident in idents {
            for sep in ['-', '_'] {
                for (pos, _) in ident.match_indices(sep) {
                    let prefix = &ident[..=pos];
                    let suffix = &ident[pos + 1..];
                    if prefix.len() >= 3
                        && !is_trivial_switcher_value(suffix)
                        && !is_generic_layer_utility_class(&format!("{prefix}x"))
                    {
                        by_prefix
                            .entry(prefix.to_string())
                            .or_default()
                            .push((i, suffix.to_string()));
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for entries in by_prefix.values() {
        let distinct_sibs: HashSet<usize> = entries.iter().map(|(i, _)| *i).collect();
        let distinct_vals: HashSet<&str> = entries.iter().map(|(_, s)| s.as_str()).collect();
        if distinct_sibs.len() >= 2 && distinct_vals.len() >= 2 {
            out.extend(entries.iter().cloned());
        }
    }
    out
}

/// Signal 2: Interactive switcher controls (`<input type="radio">`, `<select><option>`,
/// `<button>` / `[role="button"|"tab"|"radio"|"option"]`, `<label for>`) in the same
/// document matching `>= 2` distinct visual sibling layers (including `layer_idx`)
/// within one coherent control group.
fn dom_switcher_controls_target_siblings(
    layer_idx: usize,
    visual_siblings: &[StaticElement<'_>],
) -> bool {
    let doc = visual_siblings[layer_idx].doc;

    // 1. Collect sibling IDs, unique non-utility classes, and shared sibling `data-*` values.
    let mut id_to_sib: HashMap<String, usize> = HashMap::new();
    let mut class_counts: HashMap<String, usize> = HashMap::new();
    let mut sib_classes: Vec<Vec<String>> = Vec::with_capacity(visual_siblings.len());
    let mut sib_ids: Vec<Vec<String>> = Vec::with_capacity(visual_siblings.len());
    let mut data_attr_entries: HashMap<String, Vec<(usize, String)>> = HashMap::new();

    for (i, sib) in visual_siblings.iter().enumerate() {
        let id = sib.id_attr().trim().to_ascii_lowercase();
        if !id.is_empty() {
            id_to_sib.insert(id.clone(), i);
            sib_ids.push(vec![id]);
        } else {
            sib_ids.push(Vec::new());
        }
        let mut classes = Vec::new();
        for tok in sib.class_name().split_whitespace() {
            if !is_generic_layer_utility_class(tok) {
                let tl = tok.to_ascii_lowercase();
                *class_counts.entry(tl.clone()).or_insert(0) += 1;
                classes.push(tl);
            }
        }
        sib_classes.push(classes);
        for (k, v) in sib.attributes() {
            let kl = k.to_ascii_lowercase();
            let vl = v.trim().to_ascii_lowercase();
            if kl.starts_with("data-") && !vl.is_empty() && !is_framework_noise_data_attr(&kl) {
                data_attr_entries.entry(kl).or_default().push((i, vl));
            }
        }
    }

    // Unique non-utility class token per sibling (appears on exactly 1 sibling).
    let mut key_to_sib: HashMap<String, usize> = HashMap::new();
    let mut unique_sib_classes: Vec<Vec<String>> = Vec::with_capacity(visual_siblings.len());
    for (i, classes) in sib_classes.iter().enumerate() {
        let mut uniq = Vec::new();
        for cls in classes {
            if class_counts.get(cls).copied() == Some(1) {
                uniq.push(cls.clone());
                if cls.len() >= 3 && !is_trivial_switcher_value(cls) {
                    key_to_sib.entry(cls.clone()).or_insert(i);
                }
            }
        }
        unique_sib_classes.push(uniq);
    }
    for (id, &i) in &id_to_sib {
        if !is_trivial_switcher_value(id) {
            key_to_sib.insert(id.clone(), i);
        }
    }
    for (i, suffix) in collect_shared_prefix_suffixes(&sib_ids)
        .into_iter()
        .chain(collect_shared_prefix_suffixes(&unique_sib_classes))
    {
        key_to_sib.entry(suffix).or_insert(i);
    }

    // Shared `data-*` attributes present on `>= 2` siblings with distinct values.
    let mut exact_data_map: HashMap<(String, String), usize> = HashMap::new();
    for (attr, entries) in &data_attr_entries {
        let distinct_sibs: HashSet<usize> = entries.iter().map(|(i, _)| *i).collect();
        let distinct_vals: HashSet<&str> = entries.iter().map(|(_, v)| v.as_str()).collect();
        if distinct_sibs.len() >= 2 && distinct_vals.len() >= 2 {
            for (i, val) in entries {
                exact_data_map.insert((attr.clone(), val.clone()), *i);
                if !is_trivial_switcher_value(val) {
                    key_to_sib.entry(val.clone()).or_insert(*i);
                }
            }
        }
    }

    if id_to_sib.is_empty() && key_to_sib.is_empty() && exact_data_map.is_empty() {
        return false;
    }

    // Group matched sibling indices by coherent control group so unrelated controls cannot combine.
    let mut radio_groups: HashMap<String, HashSet<usize>> = HashMap::new();
    let mut select_groups: HashMap<_, HashSet<usize>> = HashMap::new();
    let mut button_groups: HashMap<String, HashSet<usize>> = HashMap::new();
    let mut label_for_sibs: HashSet<usize> = HashSet::new();

    let match_val_generic = |raw: &str| -> Option<usize> {
        let clean = raw.trim().trim_start_matches(['#', '.']).to_ascii_lowercase();
        if clean.is_empty() {
            return None;
        }
        key_to_sib.get(&clean).copied()
    };

    for el in doc.all_elements() {
        let tag = el.tag_lower();
        match tag.as_str() {
            "input" => {
                if !el
                    .get_attribute("type")
                    .is_some_and(|t| t.eq_ignore_ascii_case("radio"))
                {
                    continue;
                }
                let group = el.get_attribute("name").unwrap_or("").trim().to_ascii_lowercase();
                if group.is_empty() {
                    continue;
                }
                if let Some(val) = el.get_attribute("value") {
                    if let Some(sib_i) = match_val_generic(val) {
                        radio_groups.entry(group.clone()).or_default().insert(sib_i);
                    }
                }
                for (k, v) in el.attributes() {
                    let kl = k.to_ascii_lowercase();
                    if kl.starts_with("data-") && !is_framework_noise_data_attr(&kl) {
                        let vl = v.trim().to_ascii_lowercase();
                        if let Some(&sib_i) = exact_data_map.get(&(kl.clone(), vl)) {
                            radio_groups.entry(group.clone()).or_default().insert(sib_i);
                        } else if let Some(sib_i) = match_val_generic(v) {
                            radio_groups.entry(group.clone()).or_default().insert(sib_i);
                        }
                    }
                }
            }
            "option" => {
                let mut cur = el.parent_element();
                let mut select_id = None;
                for _ in 0..2 {
                    let Some(p) = cur else { break };
                    if p.tag_lower() == "select" {
                        select_id = Some(p.id());
                        break;
                    }
                    cur = p.parent_element();
                }
                let Some(sel_id) = select_id else { continue };
                if let Some(val) = el.get_attribute("value") {
                    if let Some(sib_i) = match_val_generic(val) {
                        select_groups.entry(sel_id).or_default().insert(sib_i);
                    }
                }
                for (k, v) in el.attributes() {
                    let kl = k.to_ascii_lowercase();
                    if kl.starts_with("data-") && !is_framework_noise_data_attr(&kl) {
                        let vl = v.trim().to_ascii_lowercase();
                        if let Some(&sib_i) = exact_data_map.get(&(kl.clone(), vl)) {
                            select_groups.entry(sel_id).or_default().insert(sib_i);
                        } else if let Some(sib_i) = match_val_generic(v) {
                            select_groups.entry(sel_id).or_default().insert(sib_i);
                        }
                    }
                }
            }
            "label" => {
                if let Some(f) = el.get_attribute("for") {
                    let fl = f.trim().to_ascii_lowercase();
                    if let Some(&sib_i) = id_to_sib.get(&fl) {
                        label_for_sibs.insert(sib_i);
                    }
                }
            }
            _ => {
                let is_button_control = tag == "button"
                    || el.get_attribute("role").is_some_and(|r| {
                        matches!(
                            r.trim().to_ascii_lowercase().as_str(),
                            "button" | "tab" | "radio" | "option"
                        )
                    });
                if !is_button_control {
                    continue;
                }
                if let Some(ac) = el.get_attribute("aria-controls") {
                    for tok in ac.split_whitespace() {
                        let tl = tok.to_ascii_lowercase();
                        if let Some(&sib_i) = id_to_sib.get(&tl) {
                            button_groups
                                .entry("aria-controls".to_string())
                                .or_default()
                                .insert(sib_i);
                        }
                    }
                }
                if let Some(val) = el.get_attribute("value") {
                    if let Some(sib_i) = match_val_generic(val) {
                        button_groups
                            .entry("value".to_string())
                            .or_default()
                            .insert(sib_i);
                    }
                }
                for (k, v) in el.attributes() {
                    let kl = k.to_ascii_lowercase();
                    if kl.starts_with("data-") && !is_framework_noise_data_attr(&kl) {
                        let vl = v.trim().to_ascii_lowercase();
                        if let Some(&sib_i) = exact_data_map.get(&(kl.clone(), vl)) {
                            button_groups.entry(kl).or_default().insert(sib_i);
                        } else if let Some(sib_i) = match_val_generic(v) {
                            button_groups.entry(kl).or_default().insert(sib_i);
                        }
                    }
                }
            }
        }
    }

    let group_matches = |s: &HashSet<usize>| s.len() >= 2 && s.contains(&layer_idx);
    radio_groups.values().any(group_matches)
        || select_groups.values().any(group_matches)
        || button_groups.values().any(group_matches)
        || group_matches(&label_for_sibs)
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

/// Extract a balanced call argument slice starting immediately after `(`.
fn extract_balanced_paren_inner(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    let mut depth = 1usize;
    let mut in_quote: Option<u8> = None;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' | b'"' | b'`' => in_quote = Some(b),
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&s[..i]);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Extract a simple JS RHS expression immediately after `=`, up to `;`, `\n`, `)`, or `}` at depth 0.
fn extract_js_assignment_rhs(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut in_quote: Option<u8> = None;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' | b'"' | b'`' => in_quote = Some(b),
            b'(' => paren += 1,
            b')' => {
                if paren == 0 {
                    break;
                }
                paren -= 1;
            }
            b'[' => bracket += 1,
            b']' => bracket = bracket.saturating_sub(1),
            b';' | b'\n' | b'\r' | b'}' | b',' if paren == 0 && bracket == 0 => break,
            _ => {}
        }
        i += 1;
    }
    s[..i].trim()
}

/// If `expr` is a single constant JS literal (quoted string without `${`, boolean,
/// null/undefined, or number), return its normalized literal string; otherwise `None`
/// (meaning it is dynamic, e.g. ternary or variable).
fn parse_js_constant_literal(expr: &str) -> Option<String> {
    let t = expr.trim();
    if t.is_empty() {
        return None;
    }
    let bytes = t.as_bytes();
    if matches!(bytes[0], b'\'' | b'"' | b'`') {
        let q = bytes[0];
        let mut i = 1usize;
        while i < bytes.len() {
            if bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if bytes[i] == q {
                if i + 1 == bytes.len() {
                    let inner = &t[1..i];
                    if q == b'`' && inner.contains("${") {
                        return None;
                    }
                    return Some(inner.to_string());
                }
                return None;
            }
            i += 1;
        }
        return None;
    }
    if matches!(t, "true" | "false" | "null" | "undefined")
        || t.parse::<f64>().is_ok()
    {
        return Some(t.to_string());
    }
    None
}

fn is_static_metadata_attr(attr_lower: &str) -> bool {
    matches!(
        attr_lower,
        "aria-label"
            | "aria-labelledby"
            | "aria-describedby"
            | "role"
            | "tabindex"
            | "title"
            | "alt"
            | "id"
            | "name"
            | "type"
            | "placeholder"
            | "href"
            | "src"
            | "rel"
            | "target"
    )
}

fn is_state_or_visibility_attr(attr_lower: &str) -> bool {
    attr_lower.starts_with("data-")
        || matches!(
            attr_lower,
            "aria-hidden"
                | "aria-selected"
                | "aria-current"
                | "aria-pressed"
                | "aria-expanded"
                | "hidden"
                | "class"
                | "style"
        )
}

/// Find byte offsets of two-way DOM visibility/class/attribute toggle operations in
/// inline JS. One-way `classList.add(...)` without a matching remove/toggle (e.g.
/// scroll-reveal `IntersectionObserver`) and constant one-way metadata writes (e.g.
/// `setAttribute('aria-hidden', 'true')` with no dynamic or opposite value) are excluded.
fn collect_js_toggle_offsets(js: &str) -> Vec<usize> {
    let mut offsets = Vec::new();
    let has_add = js.contains("classList.add(");
    let has_remove = js.contains("classList.remove(");
    for (idx, _) in js.match_indices("classList.toggle(") {
        offsets.push(idx);
    }
    for (idx, _) in js.match_indices("classList.replace(") {
        offsets.push(idx);
    }
    if has_add && has_remove {
        for (idx, _) in js.match_indices("classList.add(") {
            offsets.push(idx);
        }
        for (idx, _) in js.match_indices("classList.remove(") {
            offsets.push(idx);
        }
    }

    // Track constant assignments per canonical property/attribute key so one-way
    // constant writes (e.g. `setAttribute('aria-hidden', 'true')`) only count when
    // paired with an opposite value or matching removal in the same script, including
    // mixed property/attribute pairs (`el.hidden = true` + `el.removeAttribute('hidden')`
    // or `el.dataset.fooBar = 'on'` + `el.removeAttribute('data-foo-bar')`).
    let mut const_prop_writes: HashMap<String, Vec<(String, usize)>> = HashMap::new();
    let mut removed_attrs: HashMap<String, Vec<usize>> = HashMap::new();
    let camel_to_kebab = |s: &str| -> String {
        let mut out = String::with_capacity(s.len() + 4);
        for ch in s.chars() {
            if ch.is_ascii_uppercase() {
                out.push('-');
                out.push(ch.to_ascii_lowercase());
            } else {
                out.push(ch.to_ascii_lowercase());
            }
        }
        out
    };

    for (needle, canonical_key) in [
        (".style.display", "prop:.style.display"),
        (".style.opacity", "prop:.style.opacity"),
        (".style.visibility", "prop:.style.visibility"),
        (".hidden", "attr:hidden"),
        (".className", "attr:class"),
    ] {
        for (idx, _) in js.match_indices(needle) {
            let after = js[idx + needle.len()..].trim_start();
            if after.starts_with('=') && !after.starts_with("==") {
                let rhs = extract_js_assignment_rhs(&after[1..]);
                if let Some(lit) = parse_js_constant_literal(rhs) {
                    const_prop_writes
                        .entry(canonical_key.to_string())
                        .or_default()
                        .push((lit, idx));
                } else if !rhs.is_empty() {
                    offsets.push(idx);
                }
            }
        }
    }

    for (idx, _) in js.match_indices(".removeAttribute(") {
        if let Some(inner) = extract_balanced_paren_inner(&js[idx + ".removeAttribute(".len()..]) {
            if let Some(attr) = parse_js_constant_literal(inner) {
                let al = attr.to_ascii_lowercase();
                if is_state_or_visibility_attr(&al) && !is_static_metadata_attr(&al) {
                    removed_attrs.entry(al).or_default().push(idx);
                }
            }
        }
    }
    for (idx, _) in js.match_indices(".toggleAttribute(") {
        if let Some(inner) = extract_balanced_paren_inner(&js[idx + ".toggleAttribute(".len()..]) {
            let first = split_commas_quoted(inner)
                .into_iter()
                .next()
                .unwrap_or_default();
            let allowed = parse_js_constant_literal(first).is_none_or(|attr| {
                let al = attr.to_ascii_lowercase();
                is_state_or_visibility_attr(&al) && !is_static_metadata_attr(&al)
            });
            if allowed {
                offsets.push(idx);
            }
        }
    }
    for (idx, _) in js.match_indices(".setAttribute(") {
        if let Some(inner) = extract_balanced_paren_inner(&js[idx + ".setAttribute(".len()..]) {
            let args = split_commas_quoted(inner);
            if args.len() < 2 {
                continue;
            }
            let attr_key = match parse_js_constant_literal(args[0]) {
                Some(attr) => {
                    let al = attr.to_ascii_lowercase();
                    if is_static_metadata_attr(&al) || !is_state_or_visibility_attr(&al) {
                        continue;
                    }
                    al
                }
                None => "*".to_string(),
            };
            if let Some(val_lit) = parse_js_constant_literal(args[1]) {
                if attr_key != "*" {
                    const_prop_writes
                        .entry(format!("attr:{attr_key}"))
                        .or_default()
                        .push((val_lit, idx));
                }
            } else if !args[1].trim().is_empty() {
                offsets.push(idx);
            }
        }
    }
    for (idx, _) in js.match_indices(".dataset.") {
        let rest = &js[idx + ".dataset.".len()..];
        let end = rest
            .bytes()
            .position(|b| !b.is_ascii_alphanumeric() && b != b'_' && b != b'$')
            .unwrap_or(rest.len());
        let prop = &rest[..end];
        if end == 0 {
            continue;
        }
        let data_attr = format!("data-{}", camel_to_kebab(prop));
        let before = js[..idx].trim_end();
        if before.contains("delete ") {
            // Check if `delete <ident>.dataset.<prop>` on the same statement.
            let stmt_start = before.rfind([';', '\n', '{', '(', ',']).map_or(0, |p| p + 1);
            if before[stmt_start..].trim_start().starts_with("delete ") {
                removed_attrs.entry(data_attr.clone()).or_default().push(idx);
                continue;
            }
        }
        let after = rest[end..].trim_start();
        if after.starts_with('=') && !after.starts_with("==") {
            let rhs = extract_js_assignment_rhs(&after[1..]);
            if let Some(lit) = parse_js_constant_literal(rhs) {
                const_prop_writes
                    .entry(format!("attr:{data_attr}"))
                    .or_default()
                    .push((lit, idx));
            } else if !rhs.is_empty() {
                offsets.push(idx);
            }
        }
    }

    for (key, writes) in const_prop_writes {
        let distinct_vals: HashSet<&str> = writes.iter().map(|(v, _)| v.as_str()).collect();
        let matching_removes = key
            .strip_prefix("attr:")
            .and_then(|attr| removed_attrs.get(attr));
        if distinct_vals.len() >= 2 || matching_removes.is_some() {
            for (_, idx) in writes {
                offsets.push(idx);
            }
            if let Some(rem_idxs) = matching_removes {
                offsets.extend(rem_idxs.iter().copied());
            }
        }
    }
    offsets
}

/// Find byte offsets where `js` references a CSS class selector `.cls` inside a
/// string/selector or via `getElementsByClassName('cls')`.
fn find_js_class_selector_refs(js: &str, cls: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let bytes = js.as_bytes();
    let dot_needle = format!(".{cls}");
    for (idx, _) in js.match_indices(&dot_needle) {
        let prev_ok = idx == 0
            || matches!(
                bytes[idx - 1],
                b'\'' | b'"' | b'`' | b' ' | b'\t' | b'>' | b'+' | b'~' | b',' | b'('
            );
        let after_idx = idx + dot_needle.len();
        let next_ok = after_idx >= bytes.len() || !is_ident_byte(bytes[after_idx]);
        if prev_ok && next_ok {
            out.push(idx);
        }
    }
    for q in ['\'', '"', '`'] {
        let needle = format!("getElementsByClassName({q}{cls}{q}");
        for (idx, _) in js.match_indices(&needle) {
            out.push(idx);
        }
    }
    out
}

/// Find byte offsets where `js` references an identifier `ident` as a quoted string
/// literal or `#ident` / `.ident` selector token.
fn find_js_quoted_or_selector_refs(js: &str, ident: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let bytes = js.as_bytes();
    for q in ['\'', '"', '`'] {
        let needle = format!("{q}{ident}{q}");
        for (idx, _) in js.match_indices(&needle) {
            out.push(idx);
        }
    }
    for prefix in ['#', '.'] {
        let needle = format!("{prefix}{ident}");
        for (idx, _) in js.match_indices(&needle) {
            let prev_ok = idx == 0
                || matches!(
                    bytes[idx - 1],
                    b'\'' | b'"' | b'`' | b' ' | b'\t' | b'>' | b'+' | b'~' | b',' | b'('
                );
            let after_idx = idx + needle.len();
            let next_ok = after_idx >= bytes.len() || !is_ident_byte(bytes[after_idx]);
            if prev_ok && next_ok {
                out.push(idx);
            }
        }
    }
    out
}

fn any_within_proximity(refs: &[usize], toggles: &[usize], js_len: usize) -> bool {
    if refs.is_empty() || toggles.is_empty() {
        return false;
    }
    if js_len <= 4000 {
        return true;
    }
    const PROXIMITY: usize = 800;
    refs.iter()
        .any(|&r| toggles.iter().any(|&t| r.abs_diff(t) <= PROXIMITY))
}

/// Signal 3: Same-document inline `<script>` JS toggling a shared sibling layer
/// class (`.pane`) or `>= 2` distinct sibling IDs/unique classes (including dynamic
/// prefix interpolation like `` `pane-${i}` ``).
fn inline_script_toggles_sibling_layers(
    layer_idx: usize,
    visual_siblings: &[StaticElement<'_>],
    shared_classes: &[&str],
) -> bool {
    let doc = visual_siblings[layer_idx].doc;

    let mut class_counts: HashMap<&str, usize> = HashMap::new();
    for sib in visual_siblings {
        for tok in sib.class_name().split_whitespace() {
            if !is_generic_layer_utility_class(tok) {
                *class_counts.entry(tok).or_insert(0) += 1;
            }
        }
    }
    let mut sib_idents: Vec<Vec<String>> = Vec::with_capacity(visual_siblings.len());
    for sib in visual_siblings {
        let mut ids = Vec::new();
        let id = sib.id_attr().trim();
        if !id.is_empty() && !is_trivial_switcher_value(&id.to_ascii_lowercase()) {
            ids.push(id.to_string());
        }
        for tok in sib.class_name().split_whitespace() {
            if !is_generic_layer_utility_class(tok)
                && class_counts.get(tok).copied() == Some(1)
                && tok.len() >= 3
                && !is_trivial_switcher_value(&tok.to_ascii_lowercase())
            {
                ids.push(tok.to_string());
            }
        }
        sib_idents.push(ids);
    }
    // Common prefix shared by `>= 2` siblings (including `layer_idx`), e.g. `pane-` from `pane-0`/`pane-1`.
    let mut prefix_sibs: HashMap<String, HashSet<usize>> = HashMap::new();
    for (i, idents) in sib_idents.iter().enumerate() {
        for ident in idents {
            for sep in ['-', '_'] {
                if let Some(pos) = ident.rfind(sep) {
                    let prefix = &ident[..=pos];
                    if prefix.len() >= 3
                        && !is_generic_layer_utility_class(&format!("{prefix}x"))
                    {
                        prefix_sibs.entry(prefix.to_string()).or_default().insert(i);
                    }
                }
            }
        }
    }
    let shared_prefixes: Vec<String> = prefix_sibs
        .into_iter()
        .filter(|(_, set)| set.len() >= 2 && set.contains(&layer_idx))
        .map(|(p, _)| p)
        .collect();

    for script in doc.query_selector_all("script") {
        if let Some(ty) = script.get_attribute("type") {
            let tl = ty.trim().to_ascii_lowercase();
            if !tl.is_empty()
                && !matches!(
                    tl.as_str(),
                    "text/javascript"
                        | "application/javascript"
                        | "module"
                        | "text/ecmascript"
                        | "application/ecmascript"
                )
            {
                continue;
            }
        }
        let js = script.direct_text();
        let js_trimmed = js.trim_start();
        if js_trimmed.is_empty()
            || js_trimmed.starts_with("self.__next_f.push(")
            || js_trimmed.starts_with("window.__NUXT__")
            || js_trimmed.starts_with("window.__INITIAL_STATE__")
            || js_trimmed.starts_with("window.__remixContext")
        {
            continue;
        }
        let toggles = collect_js_toggle_offsets(&js);
        if toggles.is_empty() {
            continue;
        }

        // 3a. Shared sibling class referenced + toggled in JS.
        for &cls in shared_classes {
            let refs = find_js_class_selector_refs(&js, cls);
            if any_within_proximity(&refs, &toggles, js.len()) {
                return true;
            }
        }

        // 3b. `>= 2` distinct siblings (including `layer_idx`) each referenced near a toggle in JS.
        let mut toggled_sibs: HashSet<usize> = HashSet::new();
        for (i, idents) in sib_idents.iter().enumerate() {
            let mut refs = Vec::new();
            for ident in idents {
                refs.extend(find_js_quoted_or_selector_refs(&js, ident));
            }
            if any_within_proximity(&refs, &toggles, js.len()) {
                toggled_sibs.insert(i);
            }
        }
        if toggled_sibs.len() >= 2 && toggled_sibs.contains(&layer_idx) {
            return true;
        }

        // 3c. Dynamic template / string-concat prefix reference (e.g. `` `pane-${i}` `` or `'pane-' + i`).
        for prefix in &shared_prefixes {
            let mut refs = Vec::new();
            for pat in [
                format!("{prefix}${}", "{"),
                format!("{prefix}' +"),
                format!("{prefix}'+"),
                format!("{prefix}\" +"),
                format!("{prefix}\"+"),
            ] {
                for (idx, _) in js.match_indices(&pat) {
                    let prev_ok = idx == 0
                        || matches!(
                            js.as_bytes()[idx - 1],
                            b'\'' | b'"' | b'`' | b'#' | b'.' | b' ' | b'\t' | b'>'
                        );
                    if prev_ok {
                        refs.push(idx);
                    }
                }
            }
            if any_within_proximity(&refs, &toggles, js.len()) {
                return true;
            }
        }
    }
    false
}

/// Normalized fingerprint of an element's effective background settings (both its
/// inline `background`/`background-image`/mask declarations AND its cascaded computed
/// `StyleValues` for size, position, repeat, color, and mask), so identical inline
/// grids fail the strict-subset check while siblings sharing an inline gradient with
/// different stylesheet `background-size` / `background-color` / `mask-image` remain
/// distinct choices.
fn inline_background_fingerprint(el: &StaticElement<'_>) -> Option<String> {
    let style = el.get_attribute("style")?;
    let decls = crate::css_spans::parse_inline_decls_spanned(style, 0);
    let norm = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase()
    };
    let mut inline_bg: Option<String> = None;
    let mut inline_mask: Option<String> = None;
    for d in &decls {
        match d.prop_lower.as_str() {
            "background" | "background-image" => inline_bg = Some(norm(&d.value_raw)),
            "mask" | "mask-image" | "-webkit-mask" | "-webkit-mask-image" => {
                inline_mask = Some(norm(&d.value_raw));
            }
            _ => {}
        }
    }
    let inline_bg = inline_bg?;
    let computed = el.style();
    let eff = |prop: &str| norm(sv(computed, prop));
    Some(format!(
        "{inline_bg}|img={}|sz={}|pos={}|rep={}|col={}|org={}|clip={}|blend={}|imask={}|mask={}|wmask={}",
        eff("backgroundImage"),
        eff("backgroundSize"),
        eff("backgroundPosition"),
        eff("backgroundRepeat"),
        eff("backgroundColor"),
        eff("backgroundOrigin"),
        eff("backgroundClip"),
        eff("backgroundBlendMode"),
        inline_mask.unwrap_or_default(),
        eff("maskImage"),
        eff("webkitMaskImage"),
    ))
}

/// Structural selectable-variant guard (name-independent complement to
/// `selector_is_named_grid_variant`): returns `true` when any matched element (or
/// its visual-layer wrapper) is one of `>= 2` visual sibling layers under the same
/// parent, this rule styles only a strict subset of those siblings (not all of them),
/// and a structural switcher chooses between them via:
/// 1. CSS hidden-by-default + state-reveal rules (or pure-CSS `:checked ~` rules),
/// 2. DOM switcher controls (radio group, `<select>`, buttons with `data-*` / `aria-controls`, `<label for>`), or
/// 3. Inline `<script>` JS toggling the sibling layers' classes/visibility/attributes.
fn elements_are_selectable_variant_layer(
    matched_els: &[StaticElement<'_>],
    all_rules: &[CssRuleSpan],
    ctx: &CssRewriteCtx<'_>,
) -> bool {
    if matched_els.is_empty() {
        return false;
    }
    let matched_ids: HashSet<(usize, _)> = matched_els
        .iter()
        .map(|e| (e.doc as *const StaticDocument as usize, e.id()))
        .collect();

    for el in matched_els {
        let mut candidates: Vec<(StaticElement<'_>, bool)> = Vec::with_capacity(2);
        if is_visual_variant_layer(el, false) {
            candidates.push((*el, false));
        }
        if let Some(parent) = el.parent_element() {
            if is_visual_variant_layer(&parent, true) {
                candidates.push((parent, true));
            }
        }

        for (layer_el, is_parent_wrapper) in candidates {
            let Some(container) = layer_el.parent_element() else {
                continue;
            };
            if matches!(container.tag_lower().as_str(), "html" | "head") {
                continue;
            }
            let visual_siblings: Vec<StaticElement<'_>> = container
                .children()
                .into_iter()
                .filter(|c| is_visual_variant_layer(c, is_parent_wrapper))
                .collect();
            if visual_siblings.len() < 2 {
                continue;
            }
            let Some(layer_idx) = visual_siblings.iter().position(|s| s.id() == layer_el.id())
            else {
                continue;
            };

            let doc_key = layer_el.doc as *const StaticDocument as usize;
            // The rule must style a strict subset of the sibling layers, not apply
            // the same decorative grid/glow identically to every sibling.
            let covered_count = if ctx.is_inline {
                if let Some(fp) = inline_background_fingerprint(el) {
                    visual_siblings
                        .iter()
                        .filter(|sib| {
                            if is_parent_wrapper {
                                inline_background_fingerprint(sib).as_deref() == Some(fp.as_str())
                                    || sib.children().iter().any(|c| {
                                        inline_background_fingerprint(c).as_deref()
                                            == Some(fp.as_str())
                                    })
                            } else {
                                inline_background_fingerprint(sib).as_deref() == Some(fp.as_str())
                            }
                        })
                        .count()
                } else {
                    1
                }
            } else {
                visual_siblings
                    .iter()
                    .filter(|sib| {
                        if is_parent_wrapper {
                            matched_ids.contains(&(doc_key, sib.id()))
                                || sib
                                    .children()
                                    .iter()
                                    .any(|c| matched_ids.contains(&(doc_key, c.id())))
                        } else {
                            matched_ids.contains(&(doc_key, sib.id()))
                        }
                    })
                    .count()
            };
            if covered_count >= visual_siblings.len() {
                continue;
            }

            // Collect non-utility classes shared between `layer_el` and at least one other visual sibling.
            let shared_classes: Vec<&str> = layer_el
                .class_name()
                .split_whitespace()
                .filter(|cls| !is_generic_layer_utility_class(cls))
                .filter(|cls| {
                    visual_siblings.iter().enumerate().any(|(i, sib)| {
                        i != layer_idx
                            && sib.class_name().split_whitespace().any(|other| other == *cls)
                    })
                })
                .collect();

            if css_toggles_sibling_layers(
                layer_idx,
                &visual_siblings,
                &shared_classes,
                all_rules,
                ctx.stylesheet_rules,
            ) || dom_switcher_controls_target_siblings(layer_idx, &visual_siblings)
                || inline_script_toggles_sibling_layers(
                    layer_idx,
                    &visual_siblings,
                    &shared_classes,
                )
            {
                return true;
            }
        }
    }
    false
}

/// Returns `true` if `rule` defines a named `grid` variant or selectable background design
/// (e.g. `.snake-card-component--grid`, `[data-variant="grid"]`, a BEM child
/// `.snake-card-component__grid` paired with `.snake-card-component--grid` (R2 #24),
/// or a selectable design option under `/* Design 2: Grid Mask */` / `.bg-layer-*`, R3 #11 & #19).
fn selector_is_named_grid_variant(
    rule: &CssRuleSpan,
    all_rules: &[CssRuleSpan],
    matched_els: &[StaticElement<'_>],
    ctx: &CssRewriteCtx<'_>,
) -> bool {
    if let Some(g) = ctx.standalone_guard {
        if !g.conditional_only_classes.is_empty() {
            let anchors =
                impeccable_detect::css_graph::extract_single_selector_anchors(&rule.selector);
            if !anchors.is_empty()
                && anchors
                    .iter()
                    .any(|a| g.conditional_only_classes.contains(a))
            {
                return true;
            }
        }
    }
    let lower = rule.selector.to_ascii_lowercase();
    if lower.contains("--grid")
        || lower.contains("[data-variant")
        || lower.contains("[data-pattern")
        || lower.contains("[data-background")
        || lower.contains("[data-design")
        || lower.contains("[data-theme")
        || lower.contains("[data-preset")
        || lower.contains("[data-mode")
    {
        return true;
    }
    for part in split_top_level_commas(&rule.selector) {
        for tok in part
            .split(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~'))
            .filter(|s| !s.is_empty())
        {
            for cls in tok.split('.').skip(1) {
                let clean = cls.split([':', '[']).next().unwrap_or("");
                let clean_lower = clean.to_ascii_lowercase();
                if matches!(
                    clean_lower.as_str(),
                    "variant-grid"
                        | "grid-variant"
                        | "theme-grid"
                        | "grid-theme"
                        | "preset-grid"
                        | "grid-preset"
                        | "design-grid"
                        | "grid-design"
                        | "option-grid"
                        | "grid-option"
                        | "mode-grid"
                        | "grid-mode"
                ) || clean_lower.starts_with("bg-layer-")
                    || clean_lower.starts_with("design-")
                    || clean_lower.starts_with("preset-")
                {
                    return true;
                }
                if let Some((block, elem)) = clean.split_once("__") {
                    if !block.is_empty() && elem.to_ascii_lowercase().starts_with("grid") {
                        let variant_prefix = format!(".{block}--grid").to_ascii_lowercase();
                        if all_rules
                            .iter()
                            .chain(ctx.stylesheet_rules.iter())
                            .any(|other| {
                                other.selector.to_ascii_lowercase().contains(&variant_prefix)
                            })
                        {
                            return true;
                        }
                    }
                }
            }
        }
    }
    if preceding_comment_marks_selectable_variant(rule, all_rules, ctx.file_source) {
        return true;
    }
    for el in matched_els {
        let mut cur = Some(*el);
        for _ in 0..3 {
            let Some(node) = cur else { break };
            if node.get_attribute("data-variant").is_some()
                || node.get_attribute("data-design").is_some()
                || node.get_attribute("data-pattern").is_some()
                || node.get_attribute("data-preset").is_some()
                || node.get_attribute("data-bg").is_some()
            {
                return true;
            }
            if let Some(cls) = node.get_attribute("class") {
                if cls.split_whitespace().any(|t| {
                    let tl = t.to_ascii_lowercase();
                    tl == "bg-layer"
                        || tl.starts_with("bg-layer-")
                        || tl.starts_with("design-")
                        || tl.starts_with("preset-")
                        || tl.contains("grid-mask-bg")
                }) {
                    return true;
                }
            }
            cur = node.parent_element();
        }
    }
    false
}

fn check_rule_grid_background(
    rule: &CssRuleSpan,
    all_rules: &[CssRuleSpan],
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
    if any_waived(ctx, matched_els, &rule.selector, "codex-grid-background") {
        skipped.push(SkipRecord {
            rule: "codex-grid-background".to_string(),
            line,
            snippet: rule.selector.clone(),
            reason: "waived via data-impeccable-ignore".to_string(),
        });
        return;
    }
    let is_pseudo = rule.selector.contains("::before")
        || rule.selector.contains("::after")
        || rule.selector.contains(":before")
        || rule.selector.contains(":after");
    // Refuse grids applied directly to a bordered/framed canvas element holding
    // content children (e.g. `.flow-frame` product demo holding `.flow-window`, #11).
    let is_framed_content_canvas = !is_pseudo
        && !matched_els.is_empty()
        && matched_els
            .iter()
            .any(|el| !el.children().is_empty() && !el.text_content().trim().is_empty())
        && rule.decls.iter().any(|d| d.prop_lower.starts_with("border"))
        && rule
            .decls
            .iter()
            .any(|d| d.prop_lower == "overflow" && d.value_raw.eq_ignore_ascii_case("hidden"));
    if selector_is_named_grid_variant(rule, all_rules, matched_els, ctx) {
        skipped.push(SkipRecord {
            rule: "codex-grid-background".to_string(),
            line,
            snippet: rule.selector.clone(),
            reason: "named grid variant or component modifier (grid defines the variant)"
                .to_string(),
        });
        return;
    }
    if elements_are_selectable_variant_layer(matched_els, all_rules, ctx) {
        skipped.push(SkipRecord {
            rule: "codex-grid-background".to_string(),
            line,
            snippet: rule.selector.clone(),
            reason: "selectable variant layer (sibling layers switched by CSS state, controls, or script)"
                .to_string(),
        });
        return;
    }
    // Refuse 3D perspective synthwave floor grids (`transform: perspective(...) rotateX(...)`).
    let is_3d_perspective_grid = rule.decls.iter().any(|d| {
        d.prop_lower == "transform" && {
            let lower = d.value_raw.to_ascii_lowercase();
            lower.contains("perspective(")
                && (lower.contains("rotatex(")
                    || lower.contains("rotatey(")
                    || lower.contains("rotate3d("))
        }
    });
    if is_framed_content_canvas
        || is_3d_perspective_grid
        || guards::selector_is_functional_grid(&rule.selector)
        || matched_els.iter().any(guards::element_is_functional_grid)
    {
        skipped.push(SkipRecord {
            rule: "codex-grid-background".to_string(),
            line,
            snippet: rule.selector.clone(),
            reason: "functional canvas, framed demo, illustration, or measurement grid".to_string(),
        });
        return;
    }

    let mut removed_bg_image = false;
    let mut keeps_other_bg_image = false;
    let last_bg_decl_start = rule
        .decls
        .iter()
        .rev()
        .find(|d| matches!(d.prop_lower.as_str(), "background" | "background-image"))
        .map(|d| d.full_start);
    let mut winning_paired_indices: Option<Vec<usize>> = None;
    for d in &rule.decls {
        if matches!(d.prop_lower.as_str(), "background" | "background-image")
            && d.value_raw.to_ascii_lowercase().contains("linear-gradient(")
        {
            let is_shorthand = d.prop_lower == "background";
            let layers = split_top_level_commas(&d.value_raw);
            let mut stripped_any = false;
            let mut kept: Vec<String> = Vec::new();
            let mut kept_layer_indices: Vec<usize> = Vec::new();
            for (layer_idx, l) in layers.iter().enumerate() {
                if is_grid_line_gradient_layer(l) {
                    stripped_any = true;
                    if let Some(preserved) =
                        strip_grid_gradient_preserving_solid_color(l, is_shorthand)
                    {
                        kept.push(preserved);
                    }
                } else {
                    let t = l.trim();
                    if !t.is_empty() {
                        kept_layer_indices.push(layer_idx);
                        let low = t.to_ascii_lowercase();
                        if low.contains("url(")
                            || low.contains("gradient(")
                            || low.contains("var(")
                            || low.contains("image-set(")
                        {
                            keeps_other_bg_image = true;
                        }
                        kept.push(t.to_string());
                    }
                }
            }
            if !stripped_any {
                continue;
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
                    format_preserved_layer_list(&d.value_raw, &kept),
                    "codex-grid-background",
                    "strip-grid-background-layers",
                    format!("strip decorative grid-line gradient layers on {}", rule.selector),
                    edits,
                );
                if last_bg_decl_start == Some(d.full_start)
                    && layers.len() >= 2
                    && !kept_layer_indices.is_empty()
                    && kept_layer_indices.len() < layers.len()
                {
                    winning_paired_indices = Some(kept_layer_indices);
                }
            }
        }
    }
    if let Some(indices) = winning_paired_indices {
        trim_paired_background_layer_lists(rule, &indices, "codex-grid-background", ctx, edits);
    }
    if removed_bg_image && !keeps_other_bg_image {
        for d in &rule.decls {
            if matches!(
                d.prop_lower.as_str(),
                "background-size"
                    | "background-position"
                    | "background-position-x"
                    | "background-position-y"
                    | "background-repeat"
                    | "mask-image"
                    | "-webkit-mask-image"
                    | "mask"
                    | "-webkit-mask"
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

/// Returns `true` if a single `background` / `background-image` layer is a
/// thin grid-line `linear-gradient(...)` (thin 1–2px color stop paired with
/// `transparent`) rather than a real gradient backdrop.
fn is_grid_line_gradient_layer(layer: &str) -> bool {
    let lower = layer.to_ascii_lowercase();
    let Some(g_idx) = lower.find("linear-gradient(") else {
        return false;
    };
    let open = g_idx + "linear-gradient(".len();
    let mut depth = 1usize;
    let mut close = lower.len();
    for (off, ch) in lower[open..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close = open + off;
                    break;
                }
            }
            _ => {}
        }
    }
    let inner = &lower[open..close];
    if !inner.contains("transparent") {
        return false;
    }
    inner.contains(" 1px")
        || inner.contains(" 2px")
        || inner.contains(" 1.5px")
        || inner.contains(" 0.5px")
        || inner.contains(") 1px")
        || inner.contains(") 2px")
}

/// Remove only the `linear-gradient(...)` function call from a grid-line
/// `background` shorthand layer while preserving any trailing solid color
/// (e.g. `#0f172a`, `rgb(...)`, `var(--bg)`) that sits on the final layer.
fn strip_grid_gradient_preserving_solid_color(layer: &str, is_shorthand: bool) -> Option<String> {
    if !is_grid_line_gradient_layer(layer) {
        let t = layer.trim();
        return (!t.is_empty()).then(|| t.to_string());
    }
    if !is_shorthand {
        return None;
    }
    let lower = layer.to_ascii_lowercase();
    let g_idx = lower.find("linear-gradient(")?;
    let open = g_idx + "linear-gradient(".len();
    let mut depth = 1usize;
    let mut end = layer.len();
    for (off, ch) in layer[open..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    end = open + off + 1;
                    break;
                }
            }
            _ => {}
        }
    }
    let remainder = format!("{} {}", &layer[..g_idx], &layer[end..]);
    let mut solid_colors: Vec<&str> = Vec::new();
    for tok in split_shadow_tokens(&remainder) {
        if tok.eq_ignore_ascii_case("transparent") || tok.eq_ignore_ascii_case("none") {
            continue;
        }
        if parse_any_color(Some(tok)).is_some()
            || tok.to_ascii_lowercase().starts_with("var(")
        {
            solid_colors.push(tok);
        }
    }
    if solid_colors.is_empty() {
        None
    } else {
        Some(solid_colors.join(" "))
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

        if any_waived(ctx, matched_els, &rule.selector, "extreme-negative-tracking") {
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
