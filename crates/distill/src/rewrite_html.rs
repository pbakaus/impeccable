//! Cascade-driven rewriter for HTML, Vue, and Svelte files.
//!
//! Parses with `StaticDocument::new_with_lines` + `build_static_style_map`,
//! maps `NodeId`s to exact source spans via `html_spans`, and rewrites both
//! `<style>` blocks (via `rewrite_css`) and DOM elements / text nodes.

use crate::css_spans::{parse_css_rules_spanned, parse_inline_decls_spanned, CssRuleSpan};
use crate::edit::{expand_whole_line_deletion, line_of_offset, SkipRecord, SpanEdit};
use crate::guards;
use crate::html_spans::{map_doc_nodes_to_spans, scan_html_source, HtmlElementSpan};
use crate::rewrite_css::{
    chromatic_glow_layer_alpha, cleanup_empty_at_rules, cleanup_orphan_keyframes, contrast_ratio,
    control_has_visible_non_shadow_edge, count_ident_occurrences, extract_trailing_single_class,
    extreme_lightness_bg_note, infer_dark_page_from_css, is_decorative_radial_orb_element,
    min_text_contrast_for_element_with_rules, parent_heading_has_proven_readable_ink,
    parse_tailwind_color_spec_with_rules, resolve_bg_for_text, resolve_inherited_text_color,
    rewrite_css_rules, rewrite_inline_css_rule, shadow_is_sole_visible_edge_against_parent,
    strip_script_blocks, CssRewriteCtx,
};
use impeccable_core::checks::measures::resolve_length_px;
use impeccable_core::checks::rules::{check_glow, resolve_hero_heading_size_px, GlowOpts};
use impeccable_core::checks::text_rules::{
    check_em_dash_overuse, is_cjk_text, is_kicker_candidate, kicker_caps, KickerCandidateInput,
    CURSOR_GLYPH_RE, KICKER_CARD_CONTEXT_SELECTOR, KICKER_SKIP_SELECTOR,
};
use impeccable_core::color::{relative_luminance, split_top_level_commas, Rgba};
use impeccable_core::js::parse_int;
use impeccable_core::js_ext_a::num_truthy;
use impeccable_html::adapters::{
    check_element_hero_eyebrow, check_element_stripe_child, clean_inline_text, scoped_ignore_active,
};
use impeccable_html::background::{resolve_background, sv, sv_opt};
use impeccable_html::cascade::{build_static_style_map, collect_static_css_text};
use impeccable_html::dom::{StaticDocument, StaticElement};
use impeccable_html::quality::{collapse_ws, pf0};
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::{HashMap, HashSet};

static HEADING_LEVEL_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^h([1-6])$").expect("HEADING_LEVEL_RE"));

/// Mask Vue SFC outer `<template...>` / `</template>` wrapper tags with equal-length
/// spaces (preserving newlines and every byte offset 1:1) so html5ever cascades
/// `<style>` onto template elements instead of parking `<template>` inside `<head>`.
fn prepare_source_for_cascade<'a>(source: &'a str, file_path: &str) -> std::borrow::Cow<'a, str> {
    if !file_path.to_ascii_lowercase().ends_with(".vue") {
        return std::borrow::Cow::Borrowed(source);
    }
    let mut bytes = source.as_bytes().to_vec();
    let lower = source.to_ascii_lowercase();
    for needle in ["<template", "</template"] {
        let mut from = 0usize;
        while let Some(rel) = lower[from..].find(needle) {
            let start = from + rel;
            let after_name = start + needle.len();
            let boundary = bytes
                .get(after_name)
                .is_none_or(|b| b.is_ascii_whitespace() || *b == b'>');
            if boundary {
                if let Some(gt) = source[after_name..].find('>') {
                    let end = after_name + gt + 1;
                    for b in &mut bytes[start..end] {
                        if *b != b'\n' && *b != b'\r' {
                            *b = b' ';
                        }
                    }
                    from = end;
                    continue;
                }
            }
            from = after_name;
        }
    }
    std::borrow::Cow::Owned(String::from_utf8(bytes).unwrap_or_else(|_| source.to_string()))
}

/// Rewrite an HTML, Vue, or Svelte file through the real HTML5 parse and CSS cascade.
pub fn rewrite_html_file(
    source: &str,
    file_path: &str,
    rules_filter: Option<&HashSet<String>>,
) -> (Vec<SpanEdit>, Vec<SkipRecord>) {
    rewrite_html_file_with_options(source, file_path, rules_filter, true)
}

/// Rewrite an HTML, Vue, or Svelte file with explicit control over whether inline
/// `impeccable-disable*` comment waivers are honored (matching `detect --no-inline-ignores`).
pub fn rewrite_html_file_with_options(
    source: &str,
    file_path: &str,
    rules_filter: Option<&HashSet<String>>,
    inline_ignores_enabled: bool,
) -> (Vec<SpanEdit>, Vec<SkipRecord>) {
    let parse_src = prepare_source_for_cascade(source, file_path);
    let mut doc = StaticDocument::parse(&parse_src);
    let file_dir = std::path::Path::new(file_path)
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let (css, _) = collect_static_css_text(&doc, &file_dir, None, file_path, None, None);
    build_static_style_map(&mut doc, &css, None, file_path);

    let index = scan_html_source(source);
    let node_spans = map_doc_nodes_to_spans(&doc, &index);
    let referenced_ids = collect_referenced_ids(&doc);

    let mut edits = Vec::new();
    let mut skipped = Vec::new();

    // 1. Parse and rewrite all `<style>` blocks with full DOM cross-checking.
    let mut all_css_rules: Vec<CssRuleSpan> = Vec::new();
    let mut full_css = String::new();
    let mut style_ranges: Vec<(usize, usize)> = Vec::new();
    for sb in &index.style_blocks {
        style_ranges.push((sb.content_start, sb.content_end));
        let slice = &source[sb.content_start..sb.content_end];
        full_css.push_str(slice);
        full_css.push('\n');
        all_css_rules.extend(parse_css_rules_spanned(slice, sb.content_start));
    }

    let dark_page = infer_dark_page(&doc, &all_css_rules);
    let docs_slice = [&doc];
    // Parse all stylesheet rules (raw `<style>` blocks + raw linked local stylesheets
    // + cascaded CSS text) so `@media (prefers-color-scheme: ...)` overrides stripped by
    // `screen_styles` remain visible to custom-property and theme-conflict checks.
    let mut cascaded_rules: Vec<CssRuleSpan> = all_css_rules.clone();
    for link in doc.query_selector_all("link") {
        let rel = link.get_attribute("rel").unwrap_or("");
        let href = link.get_attribute("href").unwrap_or("");
        if !rel.to_ascii_lowercase().contains("stylesheet")
            || href.is_empty()
            || href.starts_with("http://")
            || href.starts_with("https://")
            || href.starts_with("//")
            || href.starts_with("data:")
        {
            continue;
        }
        let clean_href = href.split(['?', '#']).next().unwrap_or(href);
        let candidate = file_dir.join(clean_href.trim_start_matches('/'));
        let fallback = file_dir.join(clean_href);
        let target = if fallback.exists() {
            fallback
        } else {
            candidate
        };
        if let Ok(raw_css) = std::fs::read_to_string(&target) {
            cascaded_rules.extend(parse_css_rules_spanned(&raw_css, 0));
        }
    }
    if !css.text.is_empty() {
        cascaded_rules.extend(parse_css_rules_spanned(&css.text, 0));
    }
    let effective_full_css = if css.text.is_empty() {
        full_css.as_str()
    } else {
        css.text.as_str()
    };
    let stripped_html_no_scripts = vec![strip_script_blocks(source)];
    let doc_ignores = [if inline_ignores_enabled
        && source.to_ascii_lowercase().contains("impeccable-disable")
    {
        Some(impeccable_core::inline_ignores::parse_inline_ignores(Some(
            source,
        )))
    } else {
        None
    }];
    let css_ctx = CssRewriteCtx {
        file_source: source,
        rules_filter,
        docs: &docs_slice,
        dark_page,
        full_css: effective_full_css,
        is_inline: false,
        stylesheet_rules: &cascaded_rules,
        extra_sources: &[],
        doc_ignores: &doc_ignores,
    };
    let css_edit_start = edits.len();
    rewrite_css_rules(&all_css_rules, &css_ctx, &mut edits, &mut skipped);

    // Dead-code cleanup (C): if a `<style>` rule was removed as an emptied overlay rule
    // (e.g. `.grid-bg`, `.grid-overlay`), also delete any pure empty decorative overlay
    // `<div>`/`<span>` in this HTML whose sole class was that deleted rule.
    let overlay_edits = cleanup_dead_overlay_elements_for_removed_rules(
        &doc,
        source,
        &index.elements,
        &node_spans,
        &all_css_rules,
        &edits[css_edit_start..],
    );
    edits.extend(overlay_edits);

    let allows = |id: &str| rules_filter.map_or(true, |set| set.contains(id));

    // 2. Hero eyebrows (`hero-eyebrow-chip`). (`kicker-above-heading` is disabled.)
    if allows("hero-eyebrow-chip") {
        rewrite_eyebrows_and_kickers(
            &doc,
            source,
            &index.elements,
            &node_spans,
            &referenced_ids,
            rules_filter,
            &mut edits,
            &mut skipped,
        );
    }

    // 3. Inline `style="..."` declarations and Tailwind `class="..."` utilities on elements.
    rewrite_inline_styles_and_tailwind(
        &doc,
        source,
        &index.elements,
        &node_spans,
        &css_ctx,
        &mut edits,
        &mut skipped,
    );

    // 4. Dead-code cleanup (C): remove emptied `@media`/`@supports` blocks and
    // any `@keyframes` block left unreferenced after edits.
    let _ = stripped_html_no_scripts;
    cleanup_empty_at_rules(source, &style_ranges, &mut edits);
    cleanup_orphan_keyframes(source, &style_ranges, &[], &mut edits);

    (edits, skipped)
}

/// Verify that `slice` is a cleanly balanced HTML element `<tag ...>...</tag>`
/// before deleting or unwrapping it (never produces unbalanced tags).
pub fn is_tag_balanced(slice: &str, tag_lower: &str) -> bool {
    let trimmed = slice.trim();
    let open_prefix = format!("<{tag_lower}");
    let close_tag = format!("</{tag_lower}>");
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with(&open_prefix) || !lower.ends_with(&close_tag) {
        return false;
    }
    let after_open = lower.as_bytes().get(open_prefix.len()).copied();
    if !matches!(after_open, Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/')) {
        return false;
    }
    // Count matching open vs close occurrences of `<tag` / `</tag>` inside `lower`.
    let mut depth: i32 = 0;
    let bytes = lower.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if lower[i..].starts_with(&close_tag) {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
                i += close_tag.len();
                continue;
            }
            if lower[i..].starts_with(&open_prefix) {
                let next = bytes.get(i + open_prefix.len()).copied();
                if matches!(next, Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/')) {
                    depth += 1;
                    i += open_prefix.len();
                    continue;
                }
            }
        }
        i += 1;
    }
    depth == 0
}

fn cleanup_dead_overlay_elements_for_removed_rules(
    doc: &StaticDocument,
    source: &str,
    el_spans: &[HtmlElementSpan],
    node_spans: &HashMap<ego_tree::NodeId, usize>,
    all_css_rules: &[CssRuleSpan],
    css_edits: &[SpanEdit],
) -> Vec<SpanEdit> {
    let mut removed_classes: Vec<(String, String)> = Vec::new();
    for e in css_edits {
        if e.action != "remove-empty-rule" {
            continue;
        }
        for rule in all_css_rules {
            if e.start <= rule.rule_start && e.end >= rule.rule_end {
                if let Some(cls) = extract_trailing_single_class(&rule.selector) {
                    let dot_cls = format!(".{cls}");
                    let still_referenced = all_css_rules.iter().any(|other| {
                        !(css_edits.iter().any(|ce| {
                            ce.replacement.is_empty()
                                && ce.start <= other.rule_start
                                && ce.end >= other.rule_end
                        })) && count_ident_occurrences(&other.selector, &dot_cls) > 0
                    });
                    if !still_referenced && !removed_classes.iter().any(|(c, _)| c == &cls) {
                        removed_classes.push((cls, e.rule.clone()));
                    }
                }
            }
        }
    }
    cleanup_dead_overlay_elements_in_doc(doc, source, el_spans, node_spans, &removed_classes)
}

/// Cross-file dead overlay element cleanup: when a linked `.css` file deleted a
/// pure overlay rule (e.g. `.grid-bg`), delete any empty decorative `<div class="grid-bg">`
/// in the referencing HTML file (#1, #7).
pub fn cleanup_dead_overlay_elements_for_classes(
    source: &str,
    file_path: &str,
    removed_classes: &[(String, String)],
) -> Vec<SpanEdit> {
    if removed_classes.is_empty() {
        return Vec::new();
    }
    let parse_src = prepare_source_for_cascade(source, file_path);
    let doc = StaticDocument::parse(&parse_src);
    let index = scan_html_source(source);
    let node_spans = map_doc_nodes_to_spans(&doc, &index);
    cleanup_dead_overlay_elements_in_doc(&doc, source, &index.elements, &node_spans, removed_classes)
}

fn is_non_painting_overlay_utility(tok: &str) -> bool {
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

fn script_mentions_class(source: &str, cls: &str) -> bool {
    let lower = source.to_ascii_lowercase();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("<script") {
        let start = pos + rel;
        let end = lower[start..]
            .find("</script>")
            .map(|e| start + e)
            .unwrap_or(source.len());
        let body = &source[start..end];
        if count_ident_occurrences(body, cls) > 0 {
            return true;
        }
        pos = end;
    }
    false
}

fn inline_style_is_non_painting_overlay(style_raw: &str) -> bool {
    let trimmed = style_raw.trim();
    if trimmed.is_empty() {
        return true;
    }
    let decls = parse_inline_decls_spanned(trimmed, 0);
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

fn is_gradient_text_animate_utility(tok: &str) -> bool {
    let base = tok.rsplit(':').next().unwrap_or(tok);
    base == "animate-gradient"
        || base.starts_with("animate-gradient-")
        || base == "animate-shimmer"
        || base.starts_with("animate-shimmer-")
        || base == "animate-shiny"
        || base.starts_with("animate-shiny-")
        || base == "animate-shine"
        || base.starts_with("animate-shine-")
        || base.starts_with("animate-bg-pan")
        || base.starts_with("animate-hue")
        || base.starts_with("animate-rainbow")
        || base.starts_with("animate-color-shift")
        || matches!(
            base,
            "animate-text-gradient"
                | "animate-bg-gradient"
                | "animate-text-shimmer"
                | "animate-text-shine"
                | "animate-text-shiny"
                | "animate-text-flow"
        )
}

/// Also recognize any custom `animate-*` class whose CSS rule in `css_ctx`
/// drives a `@keyframes` that only animates `background-position*` / `background-size`
/// (i.e. a gradient-sweep animation that becomes dead once the gradient is removed).
fn is_dead_gradient_animate_token(tok: &str, css_ctx: &CssRewriteCtx<'_>) -> bool {
    if is_gradient_text_animate_utility(tok) {
        return true;
    }
    let base = tok.rsplit(':').next().unwrap_or(tok);
    if !base.starts_with("animate-")
        || matches!(
            base,
            "animate-none" | "animate-spin" | "animate-ping" | "animate-pulse" | "animate-bounce"
        )
        || base.starts_with("animate-fade")
        || base.starts_with("animate-slide")
        || base.starts_with("animate-in")
        || base.starts_with("animate-out")
    {
        return false;
    }
    let dot_cls = format!(".{base}");
    let mut kf_names: Vec<String> = Vec::new();
    for rule in css_ctx.stylesheet_rules {
        if count_ident_occurrences(&rule.selector, &dot_cls) == 0 {
            continue;
        }
        for d in &rule.decls {
            if matches!(d.prop_lower.as_str(), "animation" | "animation-name") {
                for word in d.value_raw.split(|c: char| c.is_ascii_whitespace() || c == ',') {
                    let w = word.trim();
                    if w.is_empty()
                        || w.chars().next().is_some_and(|c| c.is_ascii_digit() || c == '.')
                        || matches!(
                            w.to_ascii_lowercase().as_str(),
                            "linear"
                                | "ease"
                                | "ease-in"
                                | "ease-out"
                                | "ease-in-out"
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
                        )
                    {
                        continue;
                    }
                    kf_names.push(w.to_string());
                }
            }
        }
    }
    if kf_names.is_empty() {
        return false;
    }
    let css_lower = css_ctx.full_css.to_ascii_lowercase();
    for name in kf_names {
        let needle = format!("@keyframes {}", name.to_ascii_lowercase());
        if let Some(pos) = css_lower.find(&needle) {
            if let Some(open_rel) = css_lower[pos..].find('{') {
                let start = pos + open_rel;
                let mut depth = 0i32;
                let mut end = start;
                for (off, b) in css_lower[start..].bytes().enumerate() {
                    if b == b'{' {
                        depth += 1;
                    } else if b == b'}' {
                        depth -= 1;
                        if depth == 0 {
                            end = start + off + 1;
                            break;
                        }
                    }
                }
                if end > start {
                    let body = &css_lower[start..end];
                    let animates_bg = body.contains("background-position") || body.contains("background-size");
                    let animates_other = body.contains("transform")
                        || body.contains("opacity")
                        || body.contains("color")
                        || body.contains("filter")
                        || body.contains("scale")
                        || body.contains("translate");
                    if animates_bg && !animates_other {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Normalize whitespace in a leftover inline `style="..."` value after removing
/// declarations: trims leading/trailing whitespace and collapses consecutive spaces
/// without ever splitting HTML entities like `&quot;` (#54, #58, #61).
fn normalize_inline_style_value(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(trimmed.len());
    let mut prev_space = false;
    for ch in trimmed.chars() {
        if ch == ' ' || ch == '\t' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out
}

fn cleanup_dead_overlay_elements_in_doc(
    doc: &StaticDocument,
    source: &str,
    el_spans: &[HtmlElementSpan],
    node_spans: &HashMap<ego_tree::NodeId, usize>,
    removed_classes: &[(String, String)],
) -> Vec<SpanEdit> {
    if removed_classes.is_empty() {
        return Vec::new();
    }
    let mut extra = Vec::new();
    for (cls, rule_id) in removed_classes {
        let selector = format!(".{cls}");
        // Never delete elements or strip classes that a `<script>` references
        // (e.g. `document.querySelector('.grid-bg').animate(...)`).
        if script_mentions_class(source, cls) {
            continue;
        }
        for el in doc.query_selector_all(&selector) {
            let Some(&span_idx) = node_spans.get(&el.id()) else {
                continue;
            };
            let span = &el_spans[span_idx];
            let el_tag = el.tag_lower();
            if span.tag_lower != el_tag {
                continue;
            }
            // Defense-in-depth: read the class list straight from the matched source span
            // so we NEVER edit an element whose source span doesn't literally carry `cls`.
            let Some(class_attr) = span.attr("class") else {
                continue;
            };
            let classes: Vec<&str> = class_attr.value.split_whitespace().collect();
            if !classes.contains(&cls.as_str()) {
                continue;
            }
            let other_classes: Vec<&str> = classes
                .iter()
                .copied()
                .filter(|&c| c != cls.as_str())
                .collect();
            let style_non_painting = span
                .attr("style")
                .map_or(true, |s| inline_style_is_non_painting_overlay(&s.value));
            let has_functional_attr = span.attr("id").is_some()
                || span.attr("role").is_some()
                || span.attr("tabindex").is_some()
                || span.attrs.iter().any(|a| a.name_lower.starts_with("on"));

            let close_tag_len = 3 + el_tag.len(); // `</tag>`
            let source_inner_empty = span.full_end >= span.open_end + close_tag_len
                && source[span.open_end..span.full_end - close_tag_len]
                    .trim()
                    .is_empty();

            let is_empty_overlay = matches!(el_tag.as_str(), "div" | "span")
                && el.children().is_empty()
                && el.text_content().trim().is_empty()
                && source_inner_empty
                && !has_functional_attr
                && style_non_painting
                && other_classes.iter().all(|c| is_non_painting_overlay_utility(c))
                && is_tag_balanced(&source[span.full_start..span.full_end], &el_tag);

            if is_empty_overlay {
                let (start, end) =
                    expand_whole_line_deletion(source, span.full_start, span.full_end);
                extra.push(SpanEdit {
                    start,
                    end,
                    replacement: String::new(),
                    rule: rule_id.clone(),
                    line: line_of_offset(source, span.full_start),
                    action: "remove-empty-decorative-element".to_string(),
                    detail: format!(
                        "remove dead decorative overlay `<{} class=\"{}\">`",
                        el_tag,
                        class_attr.value
                    ),
                });
                continue;
            }

            // Round 5 dead-code cleanup (#8): when the element stays (e.g. has children/text
            // or other styles), strip the now-dead class token `cls` from its `class="..."`
            // attribute.
            if class_attr.value.contains('{') {
                continue;
            }
            if other_classes.is_empty() {
                let bytes = source.as_bytes();
                let mut s = class_attr.full_start;
                if s > 0 && (bytes[s - 1] == b' ' || bytes[s - 1] == b'\t') {
                    s -= 1;
                }
                extra.push(SpanEdit {
                    start: s,
                    end: class_attr.full_end,
                    replacement: String::new(),
                    rule: rule_id.clone(),
                    line: line_of_offset(source, class_attr.full_start),
                    action: "remove-dead-class".to_string(),
                    detail: format!(
                        "remove dead class `{cls}` (and empty class attribute) from <{el_tag}>"
                    ),
                });
            } else {
                extra.push(SpanEdit {
                    start: class_attr.value_start,
                    end: class_attr.value_end,
                    replacement: other_classes.join(" "),
                    rule: rule_id.clone(),
                    line: line_of_offset(source, class_attr.value_start),
                    action: "remove-dead-class".to_string(),
                    detail: format!("remove dead class `{cls}` from <{el_tag}>"),
                });
            }
        }
    }
    extra
}

fn infer_dark_page(doc: &StaticDocument, rules: &[CssRuleSpan]) -> bool {
    if let Some(body) = doc.query_selector("body") {
        if let Some(bg) = resolve_background(&body, None) {
            if relative_luminance(&bg) < 0.1 {
                return true;
            }
        }
    }
    infer_dark_page_from_css(rules)
}

fn collect_referenced_ids(doc: &StaticDocument) -> HashSet<String> {
    let mut ids = HashSet::new();
    for el in doc.query_selector_all("[aria-labelledby], [aria-describedby], label[for]") {
        for attr in ["aria-labelledby", "aria-describedby", "for"] {
            if let Some(v) = el.get_attribute(attr) {
                for tok in v.split_whitespace() {
                    if !tok.is_empty() {
                        ids.insert(tok.to_string());
                    }
                }
            }
        }
    }
    ids
}

fn collapsed_text(el: &StaticElement<'_>) -> String {
    collapse_ws(&el.text_content()).trim().to_string()
}

fn font_size_px(style: &impeccable_html::cascade::StyleValues) -> f64 {
    let raw = sv(style, "fontSize");
    if let Some(n) = resolve_length_px(Some(raw), 16.0) {
        if num_truthy(n) {
            return n;
        }
    }
    pf0(raw)
}

fn heading_level(el: &StaticElement<'_>) -> f64 {
    let tag = el.tag_lower();
    if let Some(m) = HEADING_LEVEL_RE.captures(&tag) {
        return parse_int(&m[1], 10);
    }
    if el
        .get_attribute("role")
        .is_some_and(|r| r.eq_ignore_ascii_case("heading"))
    {
        let lv = parse_int(el.get_attribute("aria-level").unwrap_or(""), 10);
        if lv.is_finite() && lv >= 1.0 {
            return lv;
        }
        return 2.0;
    }
    0.0
}

#[allow(clippy::too_many_arguments)]
fn rewrite_eyebrows_and_kickers(
    doc: &StaticDocument,
    source: &str,
    el_spans: &[HtmlElementSpan],
    node_spans: &HashMap<ego_tree::NodeId, usize>,
    referenced_ids: &HashSet<String>,
    rules_filter: Option<&HashSet<String>>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    let allows = |id: &str| rules_filter.map_or(true, |set| set.contains(id));

    // First collect all candidate `(rule_id, eyebrow_el, eyebrow_text, heading_text, series_key)`.
    let mut candidates: Vec<(&'static str, StaticElement<'_>, String, String, Option<String>)> =
        Vec::new();
    let mut seen_nodes: HashSet<ego_tree::NodeId> = HashSet::new();

    // Hero eyebrow candidates (on h1).
    if allows("hero-eyebrow-chip") {
        for h1 in doc.query_selector_all("h1") {
            let hits = check_element_hero_eyebrow(&h1, h1.style(), "h1");
            if hits.is_empty() {
                continue;
            }
            let Some(sib) = h1.previous_element_sibling() else {
                continue;
            };
            if seen_nodes.insert(sib.id()) {
                candidates.push((
                    "hero-eyebrow-chip",
                    sib,
                    collapsed_text(&sib),
                    collapsed_text(&h1),
                    None,
                ));
            }
        }
    }

    // Kicker-above-heading candidates (on h1..h4).
    if allows("kicker-above-heading") {
        for heading in doc.query_selector_all("h1, h2, h3, h4, [role=\"heading\"]") {
            let level = heading_level(&heading);
            if !num_truthy(level) || level > 4.0 {
                continue;
            }
            if heading.closest(KICKER_SKIP_SELECTOR).is_some()
                || heading
                    .closest("[role=\"tabpanel\"], [role=\"dialog\"], [role=\"application\"], dialog")
                    .is_some()
            {
                continue;
            }
            let Some(kicker) = heading.previous_element_sibling() else {
                continue;
            };
            if seen_nodes.contains(&kicker.id()) {
                continue;
            }
            if kicker.closest(KICKER_SKIP_SELECTOR).is_some() {
                continue;
            }
            let in_card = heading.tag_lower() != "h1"
                && heading
                    .closest(KICKER_CARD_CONTEXT_SELECTOR)
                    .is_some_and(|c| c.contains(&kicker));
            if in_card {
                continue;
            }

            let h_style = heading.style();
            let k_style = kicker.style();
            let h_text = collapsed_text(&heading);
            let k_text = {
                let t = clean_inline_text(&kicker);
                if t.is_empty() {
                    collapsed_text(&kicker)
                } else {
                    t
                }
            };
            let h_size = match font_size_px(h_style) {
                n if n > 0.0 => n,
                _ => {
                    let hero_sz = resolve_hero_heading_size_px(sv_opt(h_style, "fontSize"));
                    if hero_sz > 0.0 {
                        hero_sz
                    } else {
                        match heading.tag_lower().as_str() {
                            "h1" => 32.0,
                            "h2" => 24.0,
                            "h3" => 20.0,
                            _ => 0.0,
                        }
                    }
                }
            };
            let k_size = font_size_px(k_style);
            let k_ls = resolve_length_px(Some(sv(k_style, "letterSpacing")), k_size)
                .filter(|n| num_truthy(*n))
                .unwrap_or(0.0);
            let k_variant = kicker_caps(
                sv(k_style, "fontVariant"),
                sv(k_style, "fontVariantCaps"),
                sv(k_style, "fontFamily"),
            );
            if !is_kicker_candidate(&KickerCandidateInput {
                heading_level: level,
                heading_text: &h_text,
                heading_font_size: h_size,
                kicker_tag: &kicker.tag_lower(),
                kicker_text: &k_text,
                kicker_text_transform: sv(k_style, "textTransform"),
                kicker_font_variant: &k_variant,
                kicker_font_size: k_size,
                kicker_letter_spacing: k_ls,
            }) {
                continue;
            }
            if seen_nodes.insert(kicker.id()) {
                // Series key groups sibling kickers of the same heading level & kicker style
                // so we remove ALL of a series or NONE (preventing inconsistent half-stripped tours).
                let k_cls = kicker
                    .get_attribute("class")
                    .map(|c| c.split_whitespace().collect::<Vec<_>>().join(" "))
                    .unwrap_or_default();
                let series_key = format!("{}|{}|{}", heading.tag_lower(), kicker.tag_lower(), k_cls);
                candidates.push((
                    "kicker-above-heading",
                    kicker,
                    k_text,
                    h_text,
                    Some(series_key),
                ));
            }
        }
    }

    // Count normalized label frequency across the page (for repeated generic labels like "Guide").
    let mut freq: HashMap<String, usize> = HashMap::new();
    for (_, _, text, _, _) in &candidates {
        let key = text.trim().to_ascii_lowercase();
        *freq.entry(key).or_insert(0) += 1;
    }

    // Collect breadcrumb labels and nav active/current item labels for strict
    // `hero-eyebrow-chip` redundancy proof (only remove chips repeating the h1,
    // a breadcrumb, or the nav's current item).
    let mut breadcrumb_labels: Vec<String> = Vec::new();
    for bc in doc.query_selector_all(
        "nav[aria-label*=\"breadcrumb\" i], [aria-label*=\"breadcrumb\" i], [class*=\"breadcrumb\" i], [id*=\"breadcrumb\" i], [itemtype*=\"BreadcrumbList\" i]",
    ) {
        for item in bc.query_selector_all("a, span, li") {
            if item.query_selector("a, li").is_some() {
                continue;
            }
            let norm = guards::normalize_label_text(&collapsed_text(&item));
            if !norm.is_empty() && norm.len() <= 60 && !breadcrumb_labels.contains(&norm) {
                breadcrumb_labels.push(norm);
            }
        }
    }
    let mut nav_current_labels: Vec<String> = Vec::new();
    for cur in doc.query_selector_all(
        "nav [aria-current=\"page\"], nav [aria-current=\"true\"], header [aria-current=\"page\"], header [aria-current=\"true\"], nav a.active, nav a.is-active, nav a.current, nav a.is-current, nav a[data-active=\"true\"], nav a[data-current=\"true\"], nav li.active > a, nav li.current > a",
    ) {
        if cur.query_selector("a").is_some() {
            continue;
        }
        let norm = guards::normalize_label_text(&collapsed_text(&cur));
        if !norm.is_empty() && norm.len() <= 48 && !nav_current_labels.contains(&norm) {
            nav_current_labels.push(norm);
        }
    }

    // First evaluate every candidate, tracking which kicker series have any skipped sibling.
    let mut evaluated: Vec<(Option<String>, Result<(SpanEdit, String), SkipRecord>)> =
        Vec::with_capacity(candidates.len());
    let mut series_total: HashMap<String, usize> = HashMap::new();
    let mut series_has_skip: HashSet<String> = HashSet::new();

    for (rule_id, el, eyebrow_text, heading_text, series_key) in candidates {
        let Some(&span_idx) = node_spans.get(&el.id()) else {
            continue;
        };
        let span = &el_spans[span_idx];
        let line = line_of_offset(source, span.full_start);
        if let Some(ref sk) = series_key {
            *series_total.entry(sk.clone()).or_insert(0) += 1;
        }

        if scoped_ignore_active(&el, rule_id) {
            if let Some(ref sk) = series_key {
                series_has_skip.insert(sk.clone());
            }
            evaluated.push((
                series_key,
                Err(SkipRecord {
                    rule: rule_id.to_string(),
                    line,
                    snippet: eyebrow_text,
                    reason: "waived via data-impeccable-ignore".to_string(),
                }),
            ));
            continue;
        }
        if let Some(dom_reason) = guards::eyebrow_dom_skip_reason(&el, referenced_ids) {
            if let Some(ref sk) = series_key {
                series_has_skip.insert(sk.clone());
            }
            evaluated.push((
                series_key,
                Err(SkipRecord {
                    rule: rule_id.to_string(),
                    line,
                    snippet: eyebrow_text,
                    reason: dom_reason.to_string(),
                }),
            ));
            continue;
        }
        let _count = freq
            .get(&eyebrow_text.trim().to_ascii_lowercase())
            .copied()
            .unwrap_or(1);
        match guards::prove_hero_eyebrow_redundant(
            &eyebrow_text,
            &heading_text,
            &breadcrumb_labels,
            &nav_current_labels,
        ) {
            Ok(why) => {
                // Assert exact tag balance before deleting the eyebrow element.
                if !is_tag_balanced(&source[span.full_start..span.full_end], &el.tag_lower()) {
                    if let Some(ref sk) = series_key {
                        series_has_skip.insert(sk.clone());
                    }
                    evaluated.push((
                        series_key,
                        Err(SkipRecord {
                            rule: rule_id.to_string(),
                            line,
                            snippet: eyebrow_text,
                            reason: "unbalanced element tag span".to_string(),
                        }),
                    ));
                    continue;
                }
                let (start, end) = expand_whole_line_deletion(source, span.full_start, span.full_end);
                evaluated.push((
                    series_key,
                    Ok((
                        SpanEdit {
                            start,
                            end,
                            replacement: String::new(),
                            rule: rule_id.to_string(),
                            line,
                            action: "remove-eyebrow-element".to_string(),
                            detail: format!("remove hero eyebrow \"{eyebrow_text}\" ({why}) above \"{heading_text}\""),
                        },
                        eyebrow_text,
                    )),
                ));
            }
            Err(skip_reason) => {
                if let Some(ref sk) = series_key {
                    series_has_skip.insert(sk.clone());
                }
                evaluated.push((
                    series_key,
                    Err(SkipRecord {
                        rule: rule_id.to_string(),
                        line,
                        snippet: eyebrow_text,
                        reason: skip_reason.to_string(),
                    }),
                ));
            }
        }
    }

    // Enforce all-or-none for `kicker-above-heading` series (size >= 2).
    for (series_key, res) in evaluated {
        match res {
            Ok((edit, eyebrow_text)) => {
                let partial_series = series_key.as_ref().is_some_and(|sk| {
                    series_total.get(sk).copied().unwrap_or(0) >= 2 && series_has_skip.contains(sk)
                });
                if partial_series {
                    skipped.push(SkipRecord {
                        rule: edit.rule,
                        line: edit.line,
                        snippet: eyebrow_text,
                        reason: "sibling kickers in series are informational (remove all or none)".to_string(),
                    });
                } else {
                    edits.push(edit);
                }
            }
            Err(skip) => skipped.push(skip),
        }
    }
}

#[allow(dead_code)]
fn rewrite_stripe_children(
    doc: &StaticDocument,
    source: &str,
    el_spans: &[HtmlElementSpan],
    node_spans: &HashMap<ego_tree::NodeId, usize>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    for el in doc.query_selector_all("div, span") {
        let hits = check_element_stripe_child(&el, el.style());
        if hits.is_empty() {
            continue;
        }
        let Some(&span_idx) = node_spans.get(&el.id()) else {
            continue;
        };
        let span = &el_spans[span_idx];
        let line = line_of_offset(source, span.full_start);

        if scoped_ignore_active(&el, "side-tab") {
            skipped.push(SkipRecord {
                rule: "side-tab".to_string(),
                line,
                snippet: hits[0].snippet.clone(),
                reason: "waived via data-impeccable-ignore".to_string(),
            });
            continue;
        }
        if let Some(host) = el.parent_element() {
            if let Some(reason) = guards::element_is_meaningful_border(&host) {
                skipped.push(SkipRecord {
                    rule: "side-tab".to_string(),
                    line,
                    snippet: hits[0].snippet.clone(),
                    reason: reason.to_string(),
                });
                continue;
            }
        }
        if el.get_attribute("aria-label").is_some()
            || el.get_attribute("role").is_some_and(|r| !matches!(r, "presentation" | "none"))
        {
            skipped.push(SkipRecord {
                rule: "side-tab".to_string(),
                line,
                snippet: hits[0].snippet.clone(),
                reason: "carries semantic ARIA attribute".to_string(),
            });
            continue;
        }

        let (start, end) = expand_whole_line_deletion(source, span.full_start, span.full_end);
        edits.push(SpanEdit {
            start,
            end,
            replacement: String::new(),
            rule: "side-tab".to_string(),
            line,
            action: "remove-stripe-child".to_string(),
            detail: format!("remove decorative empty stripe child ({})", hits[0].snippet),
        });
    }
}

#[allow(dead_code)]
fn rewrite_blinking_cursors(
    doc: &StaticDocument,
    source: &str,
    el_spans: &[HtmlElementSpan],
    node_spans: &HashMap<ego_tree::NodeId, usize>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    for el in doc.query_selector_all("span, i, b") {
        if !el.children().is_empty() {
            continue;
        }
        let text = el.text_content();
        let trimmed = text.trim();
        let is_glyph_cursor = trimmed.chars().count() == 1 && CURSOR_GLYPH_RE.is_match(trimmed);
        if !is_glyph_cursor && !trimmed.is_empty() {
            continue;
        }
        let s = el.style();
        let anim = sv(s, "animationName").to_ascii_lowercase();
        let anim_full = sv(s, "animation").to_ascii_lowercase();
        let iter = sv(s, "animationIterationCount").to_ascii_lowercase();
        if (!iter.is_empty() && !iter.contains("infinite"))
            || (!anim_full.is_empty() && !anim_full.contains("infinite") && iter.is_empty())
        {
            continue;
        }
        let blinks = anim.contains("blink")
            || anim.contains("caret")
            || anim.contains("cursor")
            || anim_full.contains("blink")
            || anim_full.contains("caret")
            || anim_full.contains("cursor");
        if !blinks {
            continue;
        }
        if !is_glyph_cursor {
            // Mirror `check_element_blinking_cursor_dom` caret geometry & non-circularity gates.
            let radius = sv(s, "borderRadius");
            if guards::is_circular_radius_value(radius) {
                continue;
            }
            let w = pf0(sv(s, "width"));
            let h = pf0(sv(s, "height"));
            let vertical = w >= 1.0 && w <= 24.0 && h >= 6.0 && h <= 48.0 && h >= w;
            let underscore = h >= 1.0 && h <= 6.0 && w >= 4.0 && w <= 24.0;
            if !vertical && !underscore {
                continue;
            }
            let radius_px = pf0(radius);
            if radius_px >= 0.4 * w.min(h) {
                continue;
            }
        }
        let Some(&span_idx) = node_spans.get(&el.id()) else {
            continue;
        };
        let span = &el_spans[span_idx];
        let line = line_of_offset(source, span.full_start);

        if scoped_ignore_active(&el, "blinking-cursor") {
            skipped.push(SkipRecord {
                rule: "blinking-cursor".to_string(),
                line,
                snippet: format!("<{}>{trimmed}</{}>", el.tag_lower(), el.tag_lower()),
                reason: "waived via data-impeccable-ignore".to_string(),
            });
            continue;
        }
        if guards::element_is_terminal_or_code(&el) {
            skipped.push(SkipRecord {
                rule: "blinking-cursor".to_string(),
                line,
                snippet: format!("<{}>{trimmed}</{}>", el.tag_lower(), el.tag_lower()),
                reason: "cursor inside code, terminal, or editable input".to_string(),
            });
            continue;
        }
        // Only remove decorative blinking cursors inside headings/hero contexts.
        if el.closest("h1, h2, h3, .hero, [class*=\"hero\"]").is_none() {
            skipped.push(SkipRecord {
                rule: "blinking-cursor".to_string(),
                line,
                snippet: format!("<{}>{trimmed}</{}>", el.tag_lower(), el.tag_lower()),
                reason: "outside hero/heading context".to_string(),
            });
            continue;
        }

        edits.push(SpanEdit {
            start: span.full_start,
            end: span.full_end,
            replacement: String::new(),
            rule: "blinking-cursor".to_string(),
            line,
            action: "remove-blinking-cursor".to_string(),
            detail: format!("remove decorative blinking cursor span `{trimmed}`"),
        });
    }
}

fn rewrite_inline_styles_and_tailwind(
    doc: &StaticDocument,
    source: &str,
    el_spans: &[HtmlElementSpan],
    node_spans: &HashMap<ego_tree::NodeId, usize>,
    css_ctx: &CssRewriteCtx<'_>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    let brand_names = guards::extract_site_brand_names(doc);
    let mut handled_nodes: HashSet<ego_tree::NodeId> = HashSet::new();
    for el in doc.query_selector_all("[style], [class]") {
        if handled_nodes.contains(&el.id()) {
            continue;
        }
        let Some(&span_idx) = node_spans.get(&el.id()) else {
            continue;
        };
        let span = &el_spans[span_idx];

        // Inline `style="..."` -> synthesize a temporary single-element CssRuleSpan.
        if let Some(style_attr) = span.attr("style") {
            let decls = parse_inline_decls_spanned(&style_attr.value, style_attr.value_start);
            if !decls.is_empty() {
                let synthetic_rule = CssRuleSpan {
                    rule_start: style_attr.full_start,
                    rule_end: style_attr.full_end,
                    selector_start: span.open_start,
                    selector_end: span.open_end,
                    selector: format!(
                        "{} {}",
                        el.tag_lower(),
                        el.get_attribute("class").unwrap_or("")
                    ),
                    block_open: style_attr.value_start,
                    block_close: style_attr.value_end,
                    decls,
                };
                let deleted_whole_el = rewrite_inline_rule(
                    &synthetic_rule,
                    &el,
                    span,
                    style_attr,
                    el_spans,
                    node_spans,
                    css_ctx,
                    &mut handled_nodes,
                    edits,
                    skipped,
                );
                if deleted_whole_el {
                    continue;
                }
            }
        }

        // Tailwind `class="..."` utility cleanup.
        if let Some(class_attr) = span.attr("class") {
            if !class_attr.value.contains('{') {
                // If this is a plain `<span>` whose ONLY attribute is `class`, record its
                // open/close tag spans so we can unwrap bare `<span>text</span>` -> `text`
                // instead of leaving dead empty `<span>` tags behind.
                let bare_span_tags = if el.tag_lower() == "span"
                    && span.attrs.len() == 1
                    && is_tag_balanced(&source[span.full_start..span.full_end], "span")
                {
                    let close_len = "</span>".len();
                    if span.full_end >= span.open_end + close_len {
                        Some((
                            span.open_start,
                            span.open_end,
                            span.full_end - close_len,
                            span.full_end,
                        ))
                    } else {
                        None
                    }
                } else {
                    None
                };
                let is_control_without_edge = guards::element_is_button_or_control(&el)
                    && !control_has_visible_non_shadow_edge(&el);
                let sole_edge_against_parent = shadow_is_sole_visible_edge_against_parent(&el);
                let is_brand = guards::element_is_wordmark_next_to_logo(&el)
                    || guards::element_text_is_product_name(&el, &brand_names);
                let tw_gradient_fallback = decide_tailwind_gradient_fallback(
                    &el,
                    &class_attr.value,
                    css_ctx.dark_page,
                    css_ctx.stylesheet_rules,
                );
                rewrite_tailwind_class_attr(
                    &class_attr.value,
                    class_attr.value_start,
                    class_attr.value_end,
                    class_attr.full_start,
                    class_attr.full_end,
                    bare_span_tags,
                    &el.tag_lower(),
                    el.get_attribute("role"),
                    is_brand,
                    guards::element_is_meaningful_border(&el),
                    guards::element_is_protected_glow(&el),
                    is_control_without_edge,
                    sole_edge_against_parent,
                    guards::element_is_live_status_dot(&el),
                    scoped_ignore_active(&el, "gradient-text"),
                    scoped_ignore_active(&el, "side-tab"),
                    scoped_ignore_active(&el, "dark-glow"),
                    scoped_ignore_active(&el, "pulsing-dot"),
                    css_ctx.dark_page,
                    tw_gradient_fallback,
                    source,
                    css_ctx.rules_filter,
                    Some(css_ctx),
                    edits,
                    skipped,
                );
            }
        }
    }
}

fn is_safe_empty_radial_orb_to_delete(
    el: &StaticElement<'_>,
    span: &HtmlElementSpan,
    source: &str,
) -> bool {
    if !matches!(el.tag_lower().as_str(), "div" | "span")
        || !el.children().is_empty()
        || !el.text_content().trim().is_empty()
    {
        return false;
    }
    if scoped_ignore_active(el, "radial-spotlight-glow")
        || scoped_ignore_active(el, "radial-halo")
    {
        return false;
    }
    if guards::element_is_slider_or_section_modifier(el)
        || ["class", "id", "aria-label"]
            .iter()
            .filter_map(|a| el.get_attribute(a))
            .any(guards::selector_is_illustrative_gradient)
    {
        return false;
    }
    let has_functional_attr = el.get_attribute("id").is_some()
        || el.get_attribute("role").is_some()
        || el.get_attribute("tabindex").is_some()
        || span.attrs.iter().any(|a| a.name_lower.starts_with("on"));
    if has_functional_attr {
        return false;
    }
    let class_tokens: Vec<&str> = el
        .get_attribute("class")
        .map(|c| c.split_whitespace().collect())
        .unwrap_or_default();
    let class_has_other_paint = class_tokens.iter().any(|t| {
        (t.starts_with("bg-")
            && !t.starts_with("bg-clip-")
            && !t.starts_with("bg-[radial-gradient(")
            && *t != "bg-transparent"
            && *t != "bg-none")
            || *t == "border"
            || t.starts_with("border-")
            || t.starts_with("shadow")
            || t.starts_with("ring")
    });
    if class_has_other_paint {
        return false;
    }
    is_tag_balanced(&source[span.full_start..span.full_end], &el.tag_lower())
}

/// Returns `true` if the entire element was deleted as an empty decorative overlay.
#[allow(clippy::too_many_arguments)]
fn rewrite_inline_rule(
    rule: &CssRuleSpan,
    el: &StaticElement<'_>,
    span: &HtmlElementSpan,
    style_attr: &crate::html_spans::AttrSpan,
    el_spans: &[HtmlElementSpan],
    node_spans: &HashMap<ego_tree::NodeId, usize>,
    css_ctx: &CssRewriteCtx<'_>,
    handled_nodes: &mut HashSet<ego_tree::NodeId>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) -> bool {
    let mut local_edits = Vec::new();
    rewrite_inline_css_rule(rule, el, css_ctx, &mut local_edits, skipped);
    // Keep edits strictly inside the `style="..."` value bounds.
    local_edits.retain(|e| e.start >= rule.block_open && e.end <= rule.block_close);
    if local_edits.is_empty() {
        return false;
    }

    // Dead-code cleanup (C): check remaining inline declarations after `local_edits`.
    let remaining_decls: Vec<&crate::css_spans::CssDeclSpan> = rule
        .decls
        .iter()
        .filter(|d| {
            !local_edits.iter().any(|e| {
                e.replacement.is_empty() && e.start <= d.full_start && e.end >= d.full_end
            })
        })
        .collect();
    let all_deleted = remaining_decls.is_empty();
    let has_remaining_paint = remaining_decls.iter().any(|d| {
        matches!(
            d.prop_lower.as_str(),
            "background"
                | "background-color"
                | "background-image"
                | "border"
                | "border-top"
                | "border-right"
                | "border-bottom"
                | "border-left"
                | "box-shadow"
                | "color"
        ) && !d.value_raw.eq_ignore_ascii_case("none")
            && !d.value_raw.eq_ignore_ascii_case("transparent")
    });
    let class_tokens: Vec<&str> = el
        .get_attribute("class")
        .map(|c| c.split_whitespace().collect())
        .unwrap_or_default();
    let class_has_paint = class_tokens.iter().any(|t| {
        (t.starts_with("bg-") && !t.starts_with("bg-clip-") && *t != "bg-transparent" && *t != "bg-none")
            || *t == "border"
            || t.starts_with("border-")
            || t.starts_with("shadow")
            || t.starts_with("ring")
    });
    let removed_paint = local_edits.iter().any(|e| {
        matches!(
            e.rule.as_str(),
            "codex-grid-background" | "radial-halo" | "radial-spotlight-glow" | "dark-glow"
        )
    });
    let is_radial_rule = local_edits
        .iter()
        .any(|e| matches!(e.rule.as_str(), "radial-spotlight-glow" | "radial-halo"));

    // If this is an empty decorative overlay (`<div>`/`<span>` with zero text, zero
    // children, no interactive/identifying attributes, and `aria-hidden="true"`,
    // `pointer-events: none`, or `position: absolute|fixed`) whose only paint was
    // just removed, delete the entire element instead of leaving an empty overlay behind.
    let is_positioned_overlay = el
        .get_attribute("aria-hidden")
        .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        || rule.decls.iter().any(|d| {
            (d.prop_lower == "pointer-events" && d.value_raw.eq_ignore_ascii_case("none"))
                || (d.prop_lower == "position"
                    && (d.value_raw.eq_ignore_ascii_case("absolute")
                        || d.value_raw.eq_ignore_ascii_case("fixed")))
        })
        || sv(el.style(), "pointerEvents").eq_ignore_ascii_case("none")
        || matches!(
            sv(el.style(), "position").to_ascii_lowercase().as_str(),
            "absolute" | "fixed"
        )
        || class_tokens
            .iter()
            .any(|t| matches!(*t, "absolute" | "fixed" | "pointer-events-none"));

    let has_functional_attr = el.get_attribute("id").is_some()
        || el.get_attribute("role").is_some()
        || el.get_attribute("tabindex").is_some()
        || span.attrs.iter().any(|a| a.name_lower.starts_with("on"));

    let is_empty_overlay_el = matches!(el.tag_lower().as_str(), "div" | "span")
        && el.children().is_empty()
        && el.text_content().trim().is_empty()
        && !has_functional_attr
        && !class_has_paint
        && is_positioned_overlay
        && is_tag_balanced(
            &css_ctx.file_source[span.full_start..span.full_end],
            &el.tag_lower(),
        );

    // Round 4 guard (2, #44): for `radial-spotlight-glow` / `radial-halo`,
    // remove a sibling glow orb series WHOLE or not at all!
    if is_radial_rule {
        if let Some(parent) = el.parent_element() {
            let sibling_orbs: Vec<StaticElement<'_>> = parent
                .children()
                .into_iter()
                .filter(|sib| sib.id() != el.id() && is_decorative_radial_orb_element(sib))
                .collect();
            if !sibling_orbs.is_empty() {
                let primary = &local_edits[0];
                let all_safe = removed_paint
                    && !has_remaining_paint
                    && is_empty_overlay_el
                    && sibling_orbs.iter().all(|sib| {
                        node_spans.get(&sib.id()).is_some_and(|&idx| {
                            is_safe_empty_radial_orb_to_delete(
                                sib,
                                &el_spans[idx],
                                css_ctx.file_source,
                            )
                        })
                    });
                if !all_safe {
                    handled_nodes.insert(el.id());
                    for sib in &sibling_orbs {
                        handled_nodes.insert(sib.id());
                    }
                    skipped.push(SkipRecord {
                        rule: primary.rule.clone(),
                        line: line_of_offset(css_ctx.file_source, span.full_start),
                        snippet: rule.selector.clone(),
                        reason: "sibling radial-glow series cannot be removed whole (remove all or none)".to_string(),
                    });
                    return false;
                }

                // Mark entire series handled.
                handled_nodes.insert(el.id());
                for sib in &sibling_orbs {
                    handled_nodes.insert(sib.id());
                }

                // If removing the series empties a decorative `aria-hidden` / `pointer-events-none`
                // parent wrapper with no other children/text, delete the whole empty wrapper!
                let series_count = 1 + sibling_orbs.len();
                let parent_emptied = parent.children().len() == series_count
                    && parent.text_content().trim().is_empty()
                    && matches!(parent.tag_lower().as_str(), "div" | "span")
                    && parent.get_attribute("id").is_none()
                    && parent.get_attribute("role").is_none()
                    && (parent
                        .get_attribute("aria-hidden")
                        .is_some_and(|v| v.eq_ignore_ascii_case("true"))
                        || parent.get_attribute("class").is_some_and(|c| {
                            c.split_whitespace().any(|t| t == "pointer-events-none")
                        }));
                if parent_emptied {
                    if let Some(&p_idx) = node_spans.get(&parent.id()) {
                        let p_span = &el_spans[p_idx];
                        if is_tag_balanced(
                            &css_ctx.file_source[p_span.full_start..p_span.full_end],
                            &parent.tag_lower(),
                        ) {
                            let (start, end) = expand_whole_line_deletion(
                                css_ctx.file_source,
                                p_span.full_start,
                                p_span.full_end,
                            );
                            edits.push(SpanEdit {
                                start,
                                end,
                                replacement: String::new(),
                                rule: primary.rule.clone(),
                                line: line_of_offset(css_ctx.file_source, p_span.full_start),
                                action: "remove-empty-decorative-element".to_string(),
                                detail: format!(
                                    "remove entire decorative radial-glow series ({series_count} orbs + empty <{}> wrapper)",
                                    parent.tag_lower()
                                ),
                            });
                            return true;
                        }
                    }
                }

                // Otherwise delete `el` + every sibling glow orb atomically.
                let mut all_orbs: Vec<(StaticElement<'_>, &HtmlElementSpan)> =
                    Vec::with_capacity(series_count);
                all_orbs.push((*el, span));
                for sib in sibling_orbs {
                    if let Some(&s_idx) = node_spans.get(&sib.id()) {
                        all_orbs.push((sib, &el_spans[s_idx]));
                    }
                }
                all_orbs.sort_by_key(|(_, sp)| sp.full_start);
                for (orb_el, orb_span) in all_orbs {
                    let (start, end) = expand_whole_line_deletion(
                        css_ctx.file_source,
                        orb_span.full_start,
                        orb_span.full_end,
                    );
                    edits.push(SpanEdit {
                        start,
                        end,
                        replacement: String::new(),
                        rule: primary.rule.clone(),
                        line: line_of_offset(css_ctx.file_source, orb_span.full_start),
                        action: "remove-empty-decorative-element".to_string(),
                        detail: format!(
                            "remove decorative radial-glow orb <{}> (whole {series_count}-orb series)",
                            orb_el.tag_lower()
                        ),
                    });
                }
                return true;
            }
        }
    }

    if removed_paint && !has_remaining_paint && is_empty_overlay_el {
        let primary = &local_edits[0];
        let (start, end) =
            expand_whole_line_deletion(css_ctx.file_source, span.full_start, span.full_end);
        edits.push(SpanEdit {
            start,
            end,
            replacement: String::new(),
            rule: primary.rule.clone(),
            line: line_of_offset(css_ctx.file_source, span.full_start),
            action: "remove-empty-decorative-element".to_string(),
            detail: format!("{} (removed empty decorative <{}>)", primary.detail, el.tag_lower()),
        });
        return true;
    }

    // Round 6 (#49): when inline `gradient-text` is removed, also check for dead
    // gradient/shimmer animation classes (`animate-shiny`, `animate-gradient`, etc.)
    // on the same element's `class="..."` attribute.
    let removed_gradient_text = local_edits.iter().any(|e| e.rule == "gradient-text");
    let mut dead_anim_class_edit: Option<(SpanEdit, bool)> = None;
    if removed_gradient_text {
        if let Some(class_attr) = span.attr("class") {
            if !class_attr.value.contains('{') {
                let toks: Vec<&str> = class_attr.value.split_whitespace().collect();
                let tailwind_handles_gradient = toks.iter().any(|&t| t == "bg-clip-text")
                    && toks.iter().any(|&t| {
                        t.starts_with("bg-gradient-to-") || t.starts_with("bg-[linear-gradient(")
                    });
                if !tailwind_handles_gradient
                    && toks
                        .iter()
                        .any(|&t| is_dead_gradient_animate_token(t, css_ctx))
                {
                    let kept: Vec<&str> = toks
                        .iter()
                        .copied()
                        .filter(|&t| !is_dead_gradient_animate_token(t, css_ctx))
                        .collect();
                    let line = line_of_offset(css_ctx.file_source, class_attr.full_start);
                    if kept.is_empty() {
                        let bytes = css_ctx.file_source.as_bytes();
                        let mut s = class_attr.full_start;
                        if s > 0 && (bytes[s - 1] == b' ' || bytes[s - 1] == b'\t') {
                            s -= 1;
                        }
                        dead_anim_class_edit = Some((
                            SpanEdit {
                                start: s,
                                end: class_attr.full_end,
                                replacement: String::new(),
                                rule: "gradient-text".to_string(),
                                line,
                                action: "strip-dead-animate-class".to_string(),
                                detail: format!(
                                    "remove dead gradient animation class attribute on <{}>",
                                    el.tag_lower()
                                ),
                            },
                            true,
                        ));
                    } else {
                        dead_anim_class_edit = Some((
                            SpanEdit {
                                start: class_attr.value_start,
                                end: class_attr.value_end,
                                replacement: kept.join(" "),
                                rule: "gradient-text".to_string(),
                                line,
                                action: "strip-dead-animate-class".to_string(),
                                detail: format!(
                                    "strip dead gradient animation class on <{}>",
                                    el.tag_lower()
                                ),
                            },
                            false,
                        ));
                    }
                }
            }
        }
    }

    // Never leave behind an empty `style=""` attribute, and unwrap bare `<span>`
    // consistently (#45) when removing its inline gradient-text style leaves zero attributes.
    if all_deleted {
        let primary = &local_edits[0];
        let class_also_emptied = dead_anim_class_edit
            .as_ref()
            .is_some_and(|(_, emptied)| *emptied);
        let all_attrs_gone = span.attrs.len() == 1
            || (span.attrs.len() == 2 && class_also_emptied);
        if el.tag_lower() == "span"
            && all_attrs_gone
            && is_tag_balanced(&css_ctx.file_source[span.full_start..span.full_end], "span")
        {
            let close_len = "</span>".len();
            if span.full_end >= span.open_end + close_len {
                let close_s = span.full_end - close_len;
                edits.push(SpanEdit {
                    start: span.open_start,
                    end: span.open_end,
                    replacement: String::new(),
                    rule: primary.rule.clone(),
                    line: primary.line,
                    action: "unwrap-bare-span".to_string(),
                    detail: format!("{} (unwrapped bare <span>)", primary.detail),
                });
                edits.push(SpanEdit {
                    start: close_s,
                    end: span.full_end,
                    replacement: String::new(),
                    rule: primary.rule.clone(),
                    line: line_of_offset(css_ctx.file_source, close_s),
                    action: "unwrap-bare-span".to_string(),
                    detail: "unwrap closing </span>".to_string(),
                });
                return true;
            }
        }
        let bytes = css_ctx.file_source.as_bytes();
        let mut attr_start = style_attr.full_start;
        if attr_start > 0 && (bytes[attr_start - 1] == b' ' || bytes[attr_start - 1] == b'\t') {
            attr_start -= 1;
        }
        edits.push(SpanEdit {
            start: attr_start,
            end: style_attr.full_end,
            replacement: String::new(),
            rule: primary.rule.clone(),
            line: primary.line,
            action: "remove-empty-style-attr".to_string(),
            detail: format!("{} (removed empty style attribute)", primary.detail),
        });
        if let Some((cls_edit, _)) = dead_anim_class_edit {
            edits.push(cls_edit);
        }
        return false;
    }

    // Reconstruct a cleanly normalized `style="..."` value from `local_edits` so
    // removing leading declarations never leaves `style=" filter: ..."` (#54, #58, #61).
    let raw_style_val = &css_ctx.file_source[style_attr.value_start..style_attr.value_end];
    let rel_edits: Vec<SpanEdit> = local_edits
        .iter()
        .map(|e| SpanEdit {
            start: e.start.saturating_sub(style_attr.value_start),
            end: e.end.saturating_sub(style_attr.value_start),
            replacement: e.replacement.clone(),
            rule: e.rule.clone(),
            line: e.line,
            action: e.action.clone(),
            detail: e.detail.clone(),
        })
        .collect();
    let (applied_val, _) = crate::edit::apply_span_edits(raw_style_val, rel_edits);
    let normalized_val = normalize_inline_style_value(&applied_val);
    let primary = &local_edits[0];
    let combined_detail = local_edits
        .iter()
        .map(|e| e.detail.as_str())
        .collect::<Vec<_>>()
        .join("; ");
    if normalized_val.is_empty() {
        let bytes = css_ctx.file_source.as_bytes();
        let mut attr_start = style_attr.full_start;
        if attr_start > 0 && (bytes[attr_start - 1] == b' ' || bytes[attr_start - 1] == b'\t') {
            attr_start -= 1;
        }
        edits.push(SpanEdit {
            start: attr_start,
            end: style_attr.full_end,
            replacement: String::new(),
            rule: primary.rule.clone(),
            line: primary.line,
            action: "remove-empty-style-attr".to_string(),
            detail: format!("{combined_detail} (removed empty style attribute)"),
        });
    } else if normalized_val != raw_style_val {
        edits.push(SpanEdit {
            start: style_attr.value_start,
            end: style_attr.value_end,
            replacement: normalized_val,
            rule: primary.rule.clone(),
            line: primary.line,
            action: primary.action.clone(),
            detail: combined_detail,
        });
    }
    if let Some((cls_edit, _)) = dead_anim_class_edit {
        edits.push(cls_edit);
    }
    false
}

/// Strip non-interactive theme/responsive prefixes (`dark:`, `light:`, `sm:`, `md:`,
/// `lg:`, `xl:`, `2xl:`, `max-*`) from a Tailwind utility token so paired gradient
/// stops like `dark:from-accent` and `dark:to-purple-400` are cleaned up too (#52).
fn strip_non_state_tw_variant(tok: &str) -> Option<&str> {
    // Split on `:` ONLY outside `[...]` brackets so `bg-[length:200%_auto]` is
    // treated as a bare token with zero variant prefixes, while `dark:from-accent`
    // and `dark:bg-[length:200%_auto]` strip their `dark:` prefix (#52).
    let mut parts: Vec<&str> = Vec::new();
    let mut start = 0usize;
    let mut bracket_depth = 0usize;
    for (i, ch) in tok.char_indices() {
        match ch {
            '[' => bracket_depth += 1,
            ']' => bracket_depth = bracket_depth.saturating_sub(1),
            ':' if bracket_depth == 0 => {
                parts.push(&tok[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&tok[start..]);
    if parts.len() == 1 {
        return Some(tok);
    }
    let (base, prefixes) = parts.split_last()?;
    let all_non_state = prefixes.iter().all(|&p| {
        matches!(
            p,
            "dark" | "light" | "sm" | "md" | "lg" | "xl" | "2xl"
                | "max-sm" | "max-md" | "max-lg" | "max-xl" | "max-2xl"
        )
    });
    all_non_state.then_some(*base)
}

/// Decide the explicit Tailwind fallback color class when stripping Tailwind
/// `gradient-text` on `el` (#57 `myrecomy.com`):
/// - `Ok(None)`: safe to inherit parent color (parent heading has proven-readable ink,
///   or an explicit inherited ancestor color meets contrast against resolved `bg`).
/// - `Ok(Some(text_cls))`: replace `text-transparent` with this contrast-verified
///   dominant stop class (e.g. `text-[#E5B962]` or `text-indigo-400`).
/// - `Err(reason)`: neither a readable stop nor a proven-readable inherited color
///   could be verified -> skip rather than risk unreadable text.
fn decide_tailwind_gradient_fallback(
    el: &StaticElement<'_>,
    class_val: &str,
    _dark_page: bool,
    stylesheet_rules: &[CssRuleSpan],
) -> Result<Option<(String, Option<String>)>, &'static str> {
    let tokens: Vec<&str> = class_val.split_whitespace().collect();
    let has_clip = tokens.iter().any(|&t| t == "bg-clip-text");
    let has_grad = tokens
        .iter()
        .any(|&t| t.starts_with("bg-gradient-to-") || t.starts_with("bg-[linear-gradient("));
    if !(has_clip && has_grad) {
        return Ok(None);
    }

    let Some(bg) = resolve_bg_for_text(el, stylesheet_rules) else {
        return Err("cannot prove background color behind gradient text");
    };
    let min_cr = min_text_contrast_for_element_with_rules(el, stylesheet_rules);

    // Collect candidate Tailwind stops (`from-*`, `via-*`, `to-*`), ignoring `dark:`/`sm:`
    // prefixed overrides, and pick the stop with the **best** WCAG contrast against `bg`
    // (R8 #37, #39; R2 #9: prefer solid accent stop over dropping accent span styling).
    let mut stops: Vec<(String, Rgba)> = Vec::new();
    for prefix in ["from-", "via-", "to-"] {
        for &tok in &tokens {
            if tok.contains(':') {
                continue;
            }
            if let Some(spec) = tok.strip_prefix(prefix) {
                if let Some(rgba) = parse_tailwind_color_spec_with_rules(spec, stylesheet_rules) {
                    if rgba.alpha_or_one() >= 0.5 {
                        let clean_spec = if spec.starts_with('[') {
                            spec.rfind(']').map_or(spec, |end| &spec[..=end])
                        } else {
                            spec.split('/').next().unwrap_or(spec)
                        };
                        stops.push((format!("text-{clean_spec}"), rgba));
                    }
                }
            }
        }
    }
    if let Some((cls, chosen)) = stops
        .iter()
        .filter(|(_, c)| contrast_ratio(c, &bg) >= min_cr)
        .max_by(|(_, a), (_, b)| {
            contrast_ratio(a, &bg)
                .partial_cmp(&contrast_ratio(b, &bg))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    {
        return Ok(Some((cls.clone(), extreme_lightness_bg_note(chosen, &bg))));
    }
    if parent_heading_has_proven_readable_ink(el, &bg, min_cr, stylesheet_rules) {
        return Ok(None);
    }
    let inherited_readable = resolve_inherited_text_color(el, stylesheet_rules)
        .is_some_and(|c| contrast_ratio(&c, &bg) >= min_cr);
    if inherited_readable {
        return Ok(None);
    }
    Err("cannot verify readable fallback color against resolved background")
}

/// Shared Tailwind class-attribute cleaner (used by both HTML/Vue/Svelte and JSX/TSX).
#[allow(clippy::too_many_arguments)]
pub fn rewrite_tailwind_class_attr(
    class_val: &str,
    val_start: usize,
    val_end: usize,
    attr_full_start: usize,
    attr_full_end: usize,
    bare_span_tags: Option<(usize, usize, usize, usize)>,
    tag_lower: &str,
    role: Option<&str>,
    is_brand: bool,
    meaningful_border: Option<&'static str>,
    protected_glow: Option<&'static str>,
    is_control_without_edge: bool,
    sole_edge_against_parent: bool,
    is_live_dot: bool,
    ignore_gradient: bool,
    ignore_side_tab: bool,
    ignore_dark_glow: bool,
    ignore_pulsing_dot: bool,
    dark_page: bool,
    gradient_fallback_color: Result<Option<(String, Option<String>)>, &'static str>,
    source: &str,
    rules_filter: Option<&HashSet<String>>,
    css_ctx: Option<&CssRewriteCtx<'_>>,
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    let allows = |id: &str| rules_filter.map_or(true, |set| set.contains(id));
    let tokens: Vec<&str> = class_val.split_whitespace().collect();
    if tokens.is_empty() {
        return;
    }
    let line = line_of_offset(source, val_start);
    let mut remove_indices: HashSet<usize> = HashSet::new();
    let mut added_tokens: Vec<String> = Vec::new();
    let mut reasons: Vec<(&'static str, String)> = Vec::new();

    // 1. Tailwind `gradient-text` (`bg-clip-text` + `bg-gradient-to-*`).
    if allows("gradient-text") {
        let has_clip = tokens.iter().any(|&t| t == "bg-clip-text");
        let has_grad = tokens
            .iter()
            .any(|&t| t.starts_with("bg-gradient-to-") || t.starts_with("bg-[linear-gradient("));
        if has_clip && has_grad {
            if ignore_gradient {
                skipped.push(SkipRecord {
                    rule: "gradient-text".to_string(),
                    line,
                    snippet: format!("<{tag_lower} class=\"{class_val}\">"),
                    reason: "waived via data-impeccable-ignore".to_string(),
                });
            } else if is_brand || guards::selector_is_brand_mark(class_val) {
                skipped.push(SkipRecord {
                    rule: "gradient-text".to_string(),
                    line,
                    snippet: format!("<{tag_lower} class=\"{class_val}\">"),
                    reason: "gradient brand mark or logo".to_string(),
                });
            } else if let Err(reason) = gradient_fallback_color {
                skipped.push(SkipRecord {
                    rule: "gradient-text".to_string(),
                    line,
                    snippet: format!("<{tag_lower} class=\"{class_val}\">"),
                    reason: reason.to_string(),
                });
            } else {
                for (i, &t) in tokens.iter().enumerate() {
                    let is_grad_tok = strip_non_state_tw_variant(t).is_some_and(|base| {
                        base == "bg-clip-text"
                            || base == "text-transparent"
                            || base.starts_with("bg-gradient-to-")
                            || base.starts_with("bg-[linear-gradient(")
                            || base.starts_with("bg-[length:")
                            || base.starts_with("bg-[size:")
                            || base.starts_with("from-")
                            || base.starts_with("via-")
                            || base.starts_with("to-")
                    });
                    if is_grad_tok
                        || css_ctx.map_or_else(
                            || is_gradient_text_animate_utility(t),
                            |ctx| is_dead_gradient_animate_token(t, ctx),
                        )
                    {
                        remove_indices.insert(i);
                    }
                }
                if let Ok(Some((fallback_cls, bg_note))) = gradient_fallback_color {
                    if !tokens.iter().enumerate().any(|(i, &t)| !remove_indices.contains(&i) && t == fallback_cls) {
                        added_tokens.push(fallback_cls.clone());
                    }
                    let note_suffix = bg_note.map(|n| format!(" ({n})")).unwrap_or_default();
                    reasons.push((
                        "gradient-text",
                        format!(
                            "strip Tailwind gradient-text utilities on <{tag_lower}> (set contrast-checked `{fallback_cls}`{note_suffix})"
                        ),
                    ));
                } else {
                    reasons.push((
                        "gradient-text",
                        format!("strip Tailwind gradient-text utilities on <{tag_lower}>"),
                    ));
                }
            }
        }
    }

    // 2. Tailwind `side-tab` (`rounded-*` + `border-l-4` / `border-r-4`).
    // Note: `border-accent-on-rounded` (`border-t-*` / `border-b-*`) is disabled.
    if allows("side-tab") {
        let has_rounded = tokens
            .iter()
            .any(|&t| t.starts_with("rounded") && t != "rounded-none" && t != "rounded-full");
        let is_circle = tokens.iter().any(|&t| t == "rounded-full");
        let has_other_boundary = tokens.iter().any(|&t| {
            t == "border"
                || t.starts_with("bg-")
                || t.starts_with("shadow")
        });
        let side_tokens: Vec<(usize, &'static str)> = tokens
            .iter()
            .enumerate()
            .filter_map(|(i, &t)| {
                if matches!(t, "border-l-2" | "border-l-4" | "border-l-8" | "border-r-2" | "border-r-4" | "border-r-8")
                    || t.starts_with("border-l-[")
                    || t.starts_with("border-r-[")
                {
                    Some((i, "side-tab"))
                } else {
                    None
                }
            })
            .collect();

        if has_rounded && !is_circle && !side_tokens.is_empty() {
            let primary_rule = side_tokens[0].1;
            if allows(primary_rule) {
                let border_reason = meaningful_border
                    .or_else(|| guards::selector_is_meaningful_border(class_val))
                    .or_else(|| {
                        if matches!(role, Some("alert" | "status" | "tab" | "tablist")) {
                            Some("meaningful ARIA role border")
                        } else if matches!(tag_lower, "blockquote" | "nav" | "tr" | "td" | "th") {
                            Some("meaningful semantic element border")
                        } else {
                            None
                        }
                    });
                if ignore_side_tab {
                    skipped.push(SkipRecord {
                        rule: primary_rule.to_string(),
                        line,
                        snippet: format!("<{tag_lower}>"),
                        reason: "waived via data-impeccable-ignore".to_string(),
                    });
                } else if let Some(reason) = border_reason {
                    skipped.push(SkipRecord {
                        rule: primary_rule.to_string(),
                        line,
                        snippet: format!("<{tag_lower}>"),
                        reason: reason.to_string(),
                    });
                } else if !has_other_boundary {
                    skipped.push(SkipRecord {
                        rule: primary_rule.to_string(),
                        line,
                        snippet: format!("<{tag_lower}>"),
                        reason: "sole visual boundary of container".to_string(),
                    });
                } else {
                    let mut removed_prefixes = Vec::new();
                    for (idx, _) in &side_tokens {
                        let t = tokens[*idx];
                        remove_indices.insert(*idx);
                        if t.starts_with("border-l-") {
                            removed_prefixes.push("border-l-");
                        } else if t.starts_with("border-r-") {
                            removed_prefixes.push("border-r-");
                        } else if t.starts_with("border-t-") {
                            removed_prefixes.push("border-t-");
                        } else if t.starts_with("border-b-") {
                            removed_prefixes.push("border-b-");
                        }
                    }
                    // Also remove matching side color token (`border-l-indigo-500`).
                    for (i, &t) in tokens.iter().enumerate() {
                        if removed_prefixes.iter().any(|p| t.starts_with(p)) {
                            remove_indices.insert(i);
                        }
                    }
                    reasons.push((
                        primary_rule,
                        format!("strip Tailwind side-accent border utilities on <{tag_lower}>"),
                    ));
                }
            }
        }
    }

    // 3. Tailwind `dark-glow` (`shadow-[0_0_28px_rgba(...)]` or chromatic `shadow-indigo-500/50`).
    if allows("dark-glow") {
        let glow_tokens: Vec<(usize, f64)> = tokens
            .iter()
            .enumerate()
            .filter_map(|(i, &t)| tailwind_glow_token_alpha(t, dark_page).map(|a| (i, a)))
            .collect();
        if !glow_tokens.is_empty() {
            let max_alpha = glow_tokens
                .iter()
                .map(|&(_, a)| a)
                .fold(0.0_f64, f64::max);
            if ignore_dark_glow {
                skipped.push(SkipRecord {
                    rule: "dark-glow".to_string(),
                    line,
                    snippet: format!("<{tag_lower}>"),
                    reason: "waived via data-impeccable-ignore".to_string(),
                });
            } else if let Some(reason) = protected_glow
                .or_else(|| is_brand.then_some("brand or logo mark treatment"))
                .or_else(|| guards::selector_is_brand_mark(class_val).then_some("brand or logo mark treatment"))
                .or_else(|| guards::selector_is_status_indicator(class_val).then_some("status or indicator element"))
                .or_else(|| {
                    sole_edge_against_parent.then_some(
                        "shadow is element's only visible edge (fill nearly matches parent background)",
                    )
                })
                .or_else(|| {
                    (is_control_without_edge && max_alpha <= 0.25)
                        .then_some("low-alpha shadow may be sole edge of button or control")
                })
            {
                skipped.push(SkipRecord {
                    rule: "dark-glow".to_string(),
                    line,
                    snippet: format!("<{tag_lower}>"),
                    reason: reason.to_string(),
                });
            } else {
                for (idx, _) in glow_tokens {
                    remove_indices.insert(idx);
                }
                reasons.push((
                    "dark-glow",
                    format!("strip Tailwind chromatic glow shadow utility on <{tag_lower}>"),
                ));
            }
        }
    }

    // 4. Tailwind `pulsing-dot` (`animate-ping` / `animate-pulse` on small rounded dot).
    if allows("pulsing-dot") {
        let has_round = tokens.iter().any(|&t| t == "rounded-full");
        let is_small = tokens
            .iter()
            .any(|&t| matches!(t, "w-1.5" | "w-2" | "w-2.5" | "w-3" | "h-1.5" | "h-2" | "h-2.5" | "h-3"));
        let pulse_idxs: Vec<usize> = tokens
            .iter()
            .enumerate()
            .filter_map(|(i, &t)| matches!(t, "animate-ping" | "animate-pulse").then_some(i))
            .collect();
        if has_round && is_small && !pulse_idxs.is_empty() {
            if ignore_pulsing_dot {
                skipped.push(SkipRecord {
                    rule: "pulsing-dot".to_string(),
                    line,
                    snippet: format!("<{tag_lower}>"),
                    reason: "waived via data-impeccable-ignore".to_string(),
                });
            } else if is_live_dot || guards::selector_is_live_status_dot(class_val) {
                skipped.push(SkipRecord {
                    rule: "pulsing-dot".to_string(),
                    line,
                    snippet: format!("<{tag_lower}>"),
                    reason: "live status or presence indicator".to_string(),
                });
            } else {
                for idx in pulse_idxs {
                    remove_indices.insert(idx);
                }
                reasons.push((
                    "pulsing-dot",
                    format!("strip decorative pulse animation utility on <{tag_lower}>"),
                ));
            }
        }
    }

    if remove_indices.is_empty() {
        return;
    }

    let mut kept: Vec<String> = tokens
        .iter()
        .enumerate()
        .filter_map(|(i, &t)| (!remove_indices.contains(&i)).then(|| t.to_string()))
        .collect();
    kept.extend(added_tokens);
    let primary_rule = reasons[0].0;
    let detail = reasons
        .into_iter()
        .map(|(_, d)| d)
        .collect::<Vec<_>>()
        .join("; ");

    // Dead-code cleanup (C): if a bare `<span>` had ONLY gradient-text classes and
    // zero other attributes, unwrap `<span class="...">text</span>` -> `text` so no
    // dead bare `<span>` remains. Otherwise, if `kept` is empty, drop ` class=""`.
    if kept.is_empty() {
        if let Some((open_s, open_e, close_s, close_e)) = bare_span_tags {
            edits.push(SpanEdit {
                start: open_s,
                end: open_e,
                replacement: String::new(),
                rule: primary_rule.to_string(),
                line,
                action: "unwrap-bare-span".to_string(),
                detail: format!("{detail} (unwrapped bare <span>)"),
            });
            edits.push(SpanEdit {
                start: close_s,
                end: close_e,
                replacement: String::new(),
                rule: primary_rule.to_string(),
                line: line_of_offset(source, close_s),
                action: "unwrap-bare-span".to_string(),
                detail: "unwrap closing </span>".to_string(),
            });
        } else if attr_full_start < attr_full_end {
            let bytes = source.as_bytes();
            let mut s = attr_full_start;
            if s > 0 && (bytes[s - 1] == b' ' || bytes[s - 1] == b'\t') {
                s -= 1;
            }
            edits.push(SpanEdit {
                start: s,
                end: attr_full_end,
                replacement: String::new(),
                rule: primary_rule.to_string(),
                line,
                action: "remove-empty-class-attr".to_string(),
                detail: format!("{detail} (removed empty class attribute)"),
            });
        } else {
            edits.push(SpanEdit {
                start: val_start,
                end: val_end,
                replacement: String::new(),
                rule: primary_rule.to_string(),
                line,
                action: "strip-tailwind-utilities".to_string(),
                detail,
            });
        }
    } else {
        let replacement = kept.join(" ");
        edits.push(SpanEdit {
            start: val_start,
            end: val_end,
            replacement,
            rule: primary_rule.to_string(),
            line,
            action: "strip-tailwind-utilities".to_string(),
            detail,
        });
    }
}

fn tailwind_glow_token_alpha(tok: &str, dark_page: bool) -> Option<f64> {
    // NEVER touch focus/focus-visible/focus-within/hover/active state utilities.
    if tok.contains(':') {
        return None;
    }
    // Safety gate (b): require BOTH `chromatic_glow_layer_alpha` (non-neutral hue
    // spread >= 24, alpha >= 0.12, blur >= 10px or spread >= 4px) AND `check_glow`,
    // so neutral low-alpha shadows (`shadow-[0_8px_22px_rgba(26,25,21,.035)]` or
    // `shadow-[0_1px_2px_rgb(16_24_40/0.05)]`) are NEVER stripped.
    if let Some(inner) = tok.strip_prefix("shadow-[").and_then(|s| s.strip_suffix(']')) {
        let normalized = inner.replace('_', " ");
        let bg = if dark_page {
            Some(Rgba { r: 15.0, g: 23.0, b: 42.0, a: Some(1.0) })
        } else {
            Some(Rgba { r: 255.0, g: 255.0, b: 255.0, a: Some(1.0) })
        };
        let mut max_alpha: Option<f64> = None;
        for layer in split_top_level_commas(&normalized) {
            let trimmed = layer.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some(alpha) = chromatic_glow_layer_alpha(trimmed) else {
                continue;
            };
            let opts = GlowOpts {
                box_shadow: Some(trimmed.to_string()),
                text_shadow: None,
                effective_bg: bg,
                element_opacity: None,
                element_size: None,
                surface: None,
            };
            if !check_glow(&opts).is_empty() {
                max_alpha = Some(max_alpha.map_or(alpha, |m| m.max(alpha)));
            }
        }
        return max_alpha;
    }
    // Named Tailwind chromatic shadow colors (`shadow-indigo-500/50`, `shadow-cyan-400`):
    // only on dark surfaces and never at very low opacity (`/5`..`/20`).
    if !dark_page {
        return None;
    }
    const CHROMATIC_FAMILIES: &[&str] = &[
        "red-", "orange-", "amber-", "yellow-", "lime-", "green-", "emerald-", "teal-", "cyan-",
        "sky-", "blue-", "indigo-", "violet-", "purple-", "fuchsia-", "pink-", "rose-",
    ];
    if let Some(rest) = tok.strip_prefix("shadow-") {
        if CHROMATIC_FAMILIES.iter().any(|f| rest.starts_with(f)) {
            if let Some((_, alpha_str)) = rest.split_once('/') {
                if let Ok(pct) = alpha_str.parse::<u32>() {
                    if pct < 25 {
                        return None;
                    }
                    return Some(pct as f64 / 100.0);
                }
            }
            return Some(1.0);
        }
    }
    None
}

// ─── Em-dash overuse rewriter ─────────────────────────────────────────────────

#[allow(dead_code)]
const EM_DASH_FORBIDDEN_ANCESTORS: &[&str] = &[
    "code",
    "pre",
    "kbd",
    "samp",
    "script",
    "style",
    "textarea",
    "title",
    "blockquote",
    "cite",
    "footer",
    "figcaption",
    "svg",
    "table",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "td",
    "th",
    // Leave headings, definitions, and UI labels/controls alone.
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "dt",
    "label",
    "button",
    "a",
    "nav",
    "header",
];

#[allow(dead_code)]
fn rewrite_em_dashes_html(
    doc: &StaticDocument,
    source: &str,
    text_nodes: &[crate::html_spans::TextNodeSpan],
    edits: &mut Vec<SpanEdit>,
    skipped: &mut Vec<SkipRecord>,
) {
    // Gate strictly on the engine's exact `check_em_dash_overuse` check over
    // body prose (excluding code/table/quote/footer cells and list term-description
    // separators so pricing matrices and glossary lists never trigger prose rewrites).
    let mut visible_text = String::new();
    for tn in text_nodes {
        if tn.ancestor_tags.iter().any(|t| {
            matches!(t.as_str(), "script" | "style" | "head" | "title" | "noscript")
                || EM_DASH_FORBIDDEN_ANCESTORS.contains(&t.as_str())
        }) {
            continue;
        }
        let decoded = decode_em_dash_entities(&source[tn.start..tn.end]);
        let in_li = tn.ancestor_tags.iter().any(|t| t == "li");
        if in_li && is_list_term_separator(&decoded) {
            continue;
        }
        visible_text.push_str(&decoded);
        visible_text.push(' ');
    }
    if check_em_dash_overuse(Some(&visible_text)).is_empty() {
        return;
    }
    if is_cjk_text(&visible_text) {
        skipped.push(SkipRecord {
            rule: "em-dash-overuse".to_string(),
            line: 1,
            snippet: "document body".to_string(),
            reason: "CJK text (paired dash punctuation)".to_string(),
        });
        return;
    }
    // Check whole-body waiver.
    if doc
        .query_selector("body")
        .is_some_and(|b| scoped_ignore_active(&b, "em-dash-overuse"))
    {
        skipped.push(SkipRecord {
            rule: "em-dash-overuse".to_string(),
            line: 1,
            snippet: "<body>".to_string(),
            reason: "waived via data-impeccable-ignore".to_string(),
        });
        return;
    }

    for tn in text_nodes {
        let raw = &source[tn.start..tn.end];
        if !contains_em_dash_token(raw) {
            continue;
        }
        if tn
            .ancestor_tags
            .iter()
            .any(|t| EM_DASH_FORBIDDEN_ANCESTORS.contains(&t.as_str()))
        {
            continue;
        }
        let in_li = tn.ancestor_tags.iter().any(|t| t == "li");
        if in_li && is_list_term_separator(&decode_em_dash_entities(raw)) {
            continue;
        }
        // Only rewrite prose inside body-level containers.
        if !tn
            .ancestor_tags
            .iter()
            .any(|t| matches!(t.as_str(), "p" | "li" | "div" | "span" | "dd" | "section" | "main" | "article"))
        {
            continue;
        }
        if let Some(rewritten) = rewrite_prose_em_dashes(raw) {
            if rewritten != raw {
                edits.push(SpanEdit {
                    start: tn.start,
                    end: tn.end,
                    replacement: rewritten,
                    rule: "em-dash-overuse".to_string(),
                    line: line_of_offset(source, tn.start),
                    action: "replace-prose-em-dashes".to_string(),
                    detail: "replace body prose em-dashes with commas/parentheses".to_string(),
                });
            }
        }
    }
}

/// Mirror `impeccable-core`'s `list_separator_dashes` shape: inside an `<li>`,
/// a dash that separates a short leading term (`<= 6` words, `<= 60` chars, no
/// sentence end) from a capitalized description (or starts right after a linked
/// term element `<a>Term</a> — description`) acts as a structural colon, not
/// prose em-dash punctuation.
#[allow(dead_code)]
fn is_list_term_separator(decoded: &str) -> bool {
    let trimmed = decoded.trim();
    if trimmed.starts_with('—') {
        return true;
    }
    let clean = trimmed.trim_start_matches(|c: char| !c.is_alphanumeric());
    let Some((term, rest)) = clean.split_once('—') else {
        return false;
    };
    let term = term.trim();
    let rest = rest.trim();
    if term.is_empty()
        || rest.is_empty()
        || rest.contains('—')
        || term.chars().count() > 60
        || term.split_whitespace().count() > 6
        || term.contains(['.', '!', '?', '。', '！', '？'])
    {
        return false;
    }
    rest.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() && !c.is_lowercase())
}

pub fn decode_em_dash_entities(s: &str) -> String {
    s.replace("&mdash;", "—")
        .replace("&#8212;", "—")
        .replace("&#x2014;", "—")
        .replace("&#X2014;", "—")
}

pub fn contains_em_dash_token(s: &str) -> bool {
    s.contains('—')
        || s.contains("&mdash;")
        || s.contains("&#8212;")
        || s.contains("&#x2014;")
        || s.contains("&#X2014;")
}

/// First words that grammatically continue the preceding clause with a comma
/// (coordinating conjunctions, subordinators, participles, prepositions, modifiers)
/// without creating a comma splice. Anything else gets a semicolon `; ` so two
/// independent clauses never become a comma splice.
const COMMA_SAFE_FOLLOWERS: &[&str] = &[
    "and", "but", "or", "so", "yet", "nor",
    "which", "where", "while", "when", "whenever", "whereas", "though", "although",
    "even", "because", "unless", "until", "since", "whether", "than",
    "not", "never", "no", "without", "plus", "with", "from", "for", "into", "across",
    "including", "especially", "particularly", "namely", "meaning", "making",
    "giving", "turning", "allowing", "helping", "leaving", "causing", "keeping",
    "running", "using", "showing", "offering", "bringing", "saving", "taking",
    "built", "designed", "powered", "handed", "backed", "driven", "crafted",
    "written", "stored", "served", "tuned", "tailored", "made", "done", "ready",
    "all", "both", "each", "either", "neither", "only", "just", "mostly", "mainly",
    "often", "still", "already", "then", "too", "instead", "rather", "like", "such",
    "zero", "fast", "simple", "clean", "clear", "free", "open", "pure",
];

fn looks_like_field_separator(working: &str, parts: &[&str]) -> bool {
    let trimmed = working.trim();
    // Trailing or leading dash adjacent to inline sibling tags (`R2 — Tooling — <code>`).
    if trimmed.ends_with('—') || trimmed.starts_with('—') {
        return true;
    }
    // Every segment is a short non-sentence label/token (<= 3 words, no period) -> field separator!
    if parts.len() >= 2
        && parts.iter().all(|p| {
            let t = p.trim();
            !t.is_empty() && t.split_whitespace().count() <= 3 && !t.contains('.')
        })
    {
        return true;
    }
    false
}

fn comma_safe_after_dash(right_trimmed: &str) -> bool {
    let first_word = right_trimmed
        .split(|c: char| !c.is_alphabetic() && c != '\'')
        .next()
        .unwrap_or("");
    if first_word.is_empty() {
        return false;
    }
    // Capitalized proper-noun or new-sentence start after a dash is usually a new clause or title.
    if first_word.chars().next().is_some_and(|c| c.is_uppercase()) {
        return false;
    }
    let lower = first_word.to_ascii_lowercase();
    if COMMA_SAFE_FOLLOWERS.contains(&lower.as_str()) {
        return true;
    }
    // Gerunds / participles (`-ing`, `-ed`) continuing a clause.
    (lower.len() >= 5 && lower.ends_with("ing")) || (lower.len() >= 5 && lower.ends_with("ed"))
}

/// Mechanically replace prose em-dashes in a single plain-text node while
/// preserving every word and grammatical structure without creating comma splices:
/// - Skips attribution lines, field separators (`R2 — Tooling —`), and CJK `——`.
/// - Paired parenthetical `A — B — C` -> `A (B) C` if `B` contains a comma,
///   else `A, B, C`.
/// - Single `A — B` -> `A, B` when `B` opens with a conjunction/subordinator/participle/modifier,
///   else `A; B` (semicolon avoids comma splices between independent clauses).
pub fn rewrite_prose_em_dashes(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || is_cjk_text(trimmed) {
        return None;
    }
    // Skip attribution lines (`— Jane Doe`).
    if trimmed.starts_with('—')
        || trimmed.starts_with("&mdash;")
        || trimmed.starts_with("&#8212;")
        || trimmed.starts_with("&#x2014;")
    {
        return None;
    }
    // Skip Chinese paired dash `——`.
    if raw.contains("——") {
        return None;
    }
    // Normalize HTML em-dash entities inside this prose node to handle uniformly.
    let working = decode_em_dash_entities(raw);
    let dash_positions: Vec<usize> = working.match_indices('—').map(|(i, _)| i).collect();
    if dash_positions.is_empty() {
        return None;
    }

    // Split into segments separated by `—`, preserving surrounding text.
    let mut parts: Vec<&str> = Vec::with_capacity(dash_positions.len() + 1);
    let mut prev = 0usize;
    for &pos in &dash_positions {
        parts.push(&working[prev..pos]);
        prev = pos + '—'.len_utf8();
    }
    parts.push(&working[prev..]);

    if looks_like_field_separator(&working, &parts) {
        return None;
    }

    // Case 1: Exactly two em-dashes forming a parenthetical aside `left — mid — right`.
    if parts.len() == 3 {
        let left = parts[0].trim_end_matches(|c| c == ' ' || c == '\t');
        let mid = parts[1].trim();
        let right = parts[2].trim_start_matches(|c| c == ' ' || c == '\t');
        if !left.is_empty() && !mid.is_empty() && !right.is_empty() {
            let out = if mid.contains(',') {
                format!("{left} ({mid}) {right}")
            } else {
                format!("{left}, {mid}, {right}")
            };
            return Some(out);
        }
    }

    // General case: replace each prose em-dash between two non-empty clauses with
    // `, ` (when grammatically continuing) or `; ` (to avoid comma splices).
    let mut out = String::with_capacity(working.len());
    out.push_str(parts[0]);
    for seg in &parts[1..] {
        let left_trimmed = out.trim_end_matches(|c| c == ' ' || c == '\t').len();
        let right_trimmed = seg.trim_start_matches(|c| c == ' ' || c == '\t');
        if left_trimmed > 0 && !right_trimmed.is_empty() {
            out.truncate(left_trimmed);
            if comma_safe_after_dash(right_trimmed) {
                out.push_str(", ");
            } else {
                out.push_str("; ");
            }
            out.push_str(right_trimmed);
        } else {
            out.push('—');
            out.push_str(seg);
        }
    }
    Some(out)
}
