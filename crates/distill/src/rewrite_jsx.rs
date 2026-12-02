//! Structured JSX / TSX lexer and rewriter.
//!
//! Tokenizes JSX/TSX source while respecting JS comments (`//`, `/* */`),
//! strings (`'`, `"`, `` ` ``), and nested `{ ... }` expressions so we NEVER
//! mutate JavaScript code or dynamic expressions. Handles:
//! - Tailwind `className="..."` utilities (`gradient-text`, `side-tab`,
//!   `border-accent-on-rounded`, `dark-glow`, `pulsing-dot`)
//! - Static boilerplate/redundant hero eyebrows & kickers above `<h1..h4>`
//! - Static prose `em-dash-overuse` inside JSX text nodes (outside `<code>`/`<pre>`/`<blockquote>`/`<footer>`)

use crate::edit::{expand_whole_line_deletion, line_of_offset, SkipRecord, SpanEdit};
use crate::guards;
use crate::rewrite_html::{
    contains_em_dash_token, decode_em_dash_entities, rewrite_prose_em_dashes,
    rewrite_tailwind_class_attr,
};
use impeccable_core::checks::text_rules::{check_em_dash_overuse, is_cjk_text};
use std::collections::HashSet;

#[derive(Debug, Clone)]
struct JsxAttr {
    name: String,
    val_start: usize,
    val_end: usize,
    value: String,
    is_static_string: bool,
}

#[derive(Debug, Clone)]
struct JsxElement {
    tag: String,
    full_start: usize,
    full_end: usize,
    open_end: usize,
    close_start: usize,
    parent: Option<usize>,
    attrs: Vec<JsxAttr>,
    has_child_elements: bool,
    has_dynamic_expr: bool,
}

#[derive(Debug, Clone)]
struct JsxTextNode {
    start: usize,
    end: usize,
    ancestors: Vec<String>,
}

/// Rewrite a `.jsx` or `.tsx` file.
pub fn rewrite_jsx_file(
    source: &str,
    rules_filter: Option<&HashSet<String>>,
) -> (Vec<SpanEdit>, Vec<SkipRecord>) {
    let (elements, text_nodes) = scan_jsx(source);
    let mut edits = Vec::new();
    let mut skipped = Vec::new();
    let allows = |id: &str| rules_filter.map_or(true, |set| set.contains(id));

    let dark_page = source.contains("bg-slate-9")
        || source.contains("bg-gray-9")
        || source.contains("bg-zinc-9")
        || source.contains("bg-neutral-9")
        || source.contains("bg-black")
        || source.contains("bg-[#0")
        || source.contains("bg-[#1");

    // 1. Tailwind `className="..."` cleanup on every static className attribute.
    for el in &elements {
        let tag_lower = el.tag.to_ascii_lowercase();
        let role = el
            .attrs
            .iter()
            .find(|a| a.name == "role" && a.is_static_string)
            .map(|a| a.value.as_str());
        let ignore_attr = el
            .attrs
            .iter()
            .find(|a| a.name == "data-impeccable-ignore" && a.is_static_string)
            .map(|a| a.value.to_ascii_lowercase());
        let ignored = |rule: &str| -> bool {
            ignore_attr
                .as_deref()
                .is_some_and(|v| v.is_empty() || v == "*" || v.contains(rule))
        };

        if let Some(cls) = el
            .attrs
            .iter()
            .find(|a| (a.name == "className" || a.name == "class") && a.is_static_string)
        {
            let is_brand = guards::selector_is_brand_mark(&cls.value)
                || (tag_lower == "a"
                    && el
                        .attrs
                        .iter()
                        .any(|a| a.name == "href" && a.is_static_string && matches!(a.value.as_str(), "/" | "#")));
            let is_live_dot = guards::selector_is_live_status_dot(&cls.value)
                || matches!(role, Some("status" | "alert"));

            rewrite_tailwind_class_attr(
                &cls.value,
                cls.val_start,
                cls.val_end,
                0,
                0,
                None,
                &tag_lower,
                role,
                is_brand,
                guards::selector_is_meaningful_border(&cls.value),
                if is_brand {
                    Some("brand or logo mark treatment")
                } else if is_live_dot {
                    Some("status or indicator element")
                } else {
                    None
                },
                matches!(tag_lower.as_str(), "button" | "a" | "input" | "select" | "textarea")
                    && !cls.value.split_whitespace().any(|t| t == "border" || t.starts_with("ring")),
                false,
                is_live_dot,
                ignored("gradient-text"),
                ignored("side-tab"),
                ignored("dark-glow"),
                ignored("pulsing-dot"),
                dark_page,
                Err("cannot prove readable fallback ink statically in JSX"),
                source,
                rules_filter,
                None,
                &mut edits,
                &mut skipped,
            );
        }
    }

    // 2. Static boilerplate/redundant hero eyebrows & kickers directly preceding `<h1..h4>`.
    if allows("hero-eyebrow-chip") || allows("kicker-above-heading") {
        // Group children by parent to find immediate element siblings.
        for (idx, el) in elements.iter().enumerate() {
            let tag_lower = el.tag.to_ascii_lowercase();
            if !matches!(tag_lower.as_str(), "h1" | "h2" | "h3" | "h4") {
                continue;
            }
            let rule_id = if tag_lower == "h1" {
                "hero-eyebrow-chip"
            } else {
                "kicker-above-heading"
            };
            if !allows(rule_id) {
                continue;
            }
            // Find immediate previous sibling element with the same parent.
            let prev_sib = (0..idx)
                .rev()
                .find(|&j| elements[j].parent == el.parent);
            let Some(sib_idx) = prev_sib else {
                continue;
            };
            let sib = &elements[sib_idx];
            let sib_tag = sib.tag.to_ascii_lowercase();
            if !matches!(sib_tag.as_str(), "span" | "p" | "div" | "small") {
                continue;
            }
            let sib_cls = sib
                .attrs
                .iter()
                .find(|a| (a.name == "className" || a.name == "class") && a.is_static_string)
                .map(|a| a.value.as_str())
                .unwrap_or("");
            let looks_like_eyebrow = (sib_cls.contains("uppercase")
                && (sib_cls.contains("tracking-wide")
                    || sib_cls.contains("tracking-wider")
                    || sib_cls.contains("tracking-widest")
                    || sib_cls.contains("tracking-[")))
                || guards::has_any_token(sib_cls, &["eyebrow", "kicker"]);
            if !looks_like_eyebrow {
                continue;
            }

            let line = line_of_offset(source, sib.full_start);
            if sib.has_dynamic_expr || sib.has_child_elements {
                skipped.push(SkipRecord {
                    rule: rule_id.to_string(),
                    line,
                    snippet: sib_cls.to_string(),
                    reason: "dynamic expression or nested children".to_string(),
                });
                continue;
            }
            if sib.attrs.iter().any(|a| {
                matches!(
                    a.name.as_str(),
                    "onClick" | "href" | "role" | "aria-live" | "data-impeccable-ignore"
                )
            }) {
                skipped.push(SkipRecord {
                    rule: rule_id.to_string(),
                    line,
                    snippet: sib_cls.to_string(),
                    reason: "interactive, ARIA, or waived attribute".to_string(),
                });
                continue;
            }

            let eyebrow_text = source[sib.open_end..sib.close_start].trim().to_string();
            let heading_text = source[el.open_end..el.close_start].trim().to_string();
            match guards::prove_eyebrow_safe_to_delete(&eyebrow_text, &heading_text, 1) {
                Ok(why) => {
                    let (start, end) =
                        expand_whole_line_deletion(source, sib.full_start, sib.full_end);
                    edits.push(SpanEdit {
                        start,
                        end,
                        replacement: String::new(),
                        rule: rule_id.to_string(),
                        line,
                        action: "remove-eyebrow-element".to_string(),
                        detail: format!("remove {why} \"{eyebrow_text}\" above <{tag_lower}>"),
                    });
                }
                Err(skip_reason) => {
                    skipped.push(SkipRecord {
                        rule: rule_id.to_string(),
                        line,
                        snippet: eyebrow_text,
                        reason: skip_reason.to_string(),
                    });
                }
            }
        }
    }

    // 3. Static JSX prose `em-dash-overuse`.
    if allows("em-dash-overuse") {
        let mut combined = String::new();
        for tn in &text_nodes {
            combined.push_str(&decode_em_dash_entities(&source[tn.start..tn.end]));
            combined.push(' ');
        }
        if !check_em_dash_overuse(Some(&combined)).is_empty() && !is_cjk_text(&combined) {
            for tn in &text_nodes {
                let raw = &source[tn.start..tn.end];
                if !contains_em_dash_token(raw) {
                    continue;
                }
                if tn.ancestors.iter().any(|t| {
                    matches!(
                        t.as_str(),
                        "code" | "pre" | "kbd" | "samp" | "blockquote" | "cite" | "footer" | "figcaption" | "svg"
                    )
                }) {
                    continue;
                }
                if !tn
                    .ancestors
                    .iter()
                    .any(|t| matches!(t.as_str(), "p" | "li" | "div" | "span" | "dd"))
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
                            detail: "replace JSX body prose em-dashes with commas/parentheses"
                                .to_string(),
                        });
                    }
                }
            }
        }
    }

    (edits, skipped)
}

fn scan_jsx(source: &str) -> (Vec<JsxElement>, Vec<JsxTextNode>) {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut elements: Vec<JsxElement> = Vec::new();
    let mut text_nodes: Vec<JsxTextNode> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut i = 0usize;

    while i < len {
        // When inside a JSX element body (stack non-empty), read JSX children (tags, `{expr}`, text).
        if !stack.is_empty() {
            if bytes[i] == b'{' {
                if let Some(&top) = stack.last() {
                    elements[top].has_dynamic_expr = true;
                }
                i = skip_balanced_braces(source, i);
                continue;
            }
            if bytes[i] == b'<' {
                if i + 1 < len && bytes[i + 1] == b'/' {
                    // Closing tag `</tag>`
                    let close_start = i;
                    let mut name_end = i + 2;
                    while name_end < len
                        && (bytes[name_end].is_ascii_alphanumeric()
                            || bytes[name_end] == b'.'
                            || bytes[name_end] == b'-'
                            || bytes[name_end] == b'_')
                    {
                        name_end += 1;
                    }
                    let close_name = &source[i + 2..name_end];
                    let tag_end = source[name_end..]
                        .find('>')
                        .map_or(len, |r| name_end + r + 1);
                    if let Some(pos) = stack
                        .iter()
                        .rposition(|&idx| elements[idx].tag == close_name)
                    {
                        let matched = stack[pos];
                        elements[matched].close_start = close_start;
                        elements[matched].full_end = tag_end;
                        stack.truncate(pos);
                    }
                    i = tag_end;
                    continue;
                }
                if i + 1 < len && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'>') {
                    if let Some((el_idx, next_i, self_closing)) =
                        try_parse_jsx_open_tag(source, i, stack.last().copied(), &mut elements)
                    {
                        if let Some(&parent_idx) = stack.last() {
                            elements[parent_idx].has_child_elements = true;
                        }
                        if !self_closing {
                            stack.push(el_idx);
                        }
                        i = next_i;
                        continue;
                    }
                }
            }
            // JSX text node until `<` or `{`.
            let text_start = i;
            i += 1;
            while i < len && bytes[i] != b'<' && bytes[i] != b'{' {
                i += 1;
            }
            if i > text_start {
                let ancestors: Vec<String> = stack
                    .iter()
                    .map(|&idx| elements[idx].tag.to_ascii_lowercase())
                    .collect();
                text_nodes.push(JsxTextNode {
                    start: text_start,
                    end: i,
                    ancestors,
                });
            }
            continue;
        }

        // Outside JSX: skip JS comments, strings, and template literals; look for JSX open tags.
        if bytes[i] == b'/' && i + 1 < len {
            if bytes[i + 1] == b'/' {
                i = source[i + 2..].find('\n').map_or(len, |r| i + 2 + r + 1);
                continue;
            }
            if bytes[i + 1] == b'*' {
                i = source[i + 2..].find("*/").map_or(len, |r| i + 2 + r + 2);
                continue;
            }
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' || bytes[i] == b'`' {
            i = skip_js_string(source, i);
            continue;
        }
        if bytes[i] == b'<'
            && i + 1 < len
            && bytes[i + 1].is_ascii_alphabetic()
            && looks_like_jsx_start_context(bytes, i)
        {
            if let Some((el_idx, next_i, self_closing)) =
                try_parse_jsx_open_tag(source, i, None, &mut elements)
            {
                if !self_closing {
                    stack.push(el_idx);
                }
                i = next_i;
                continue;
            }
        }
        i += 1;
    }

    (elements, text_nodes)
}

fn looks_like_jsx_start_context(bytes: &[u8], lt_pos: usize) -> bool {
    let mut k = lt_pos;
    while k > 0 {
        k -= 1;
        if !bytes[k].is_ascii_whitespace() {
            return matches!(
                bytes[k],
                b'(' | b'[' | b'{' | b'=' | b':' | b',' | b'?' | b'&' | b'|' | b';' | b'>' | b'\n'
            ) || (k >= 5 && &bytes[k.saturating_sub(5)..=k] == b"return");
        }
    }
    true
}

fn try_parse_jsx_open_tag(
    source: &str,
    start: usize,
    parent: Option<usize>,
    elements: &mut Vec<JsxElement>,
) -> Option<(usize, usize, bool)> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    // Fragment `<>`
    if start + 1 < len && bytes[start + 1] == b'>' {
        let idx = elements.len();
        elements.push(JsxElement {
            tag: String::new(),
            full_start: start,
            full_end: start + 2,
            open_end: start + 2,
            close_start: start + 2,
            parent,
            attrs: Vec::new(),
            has_child_elements: false,
            has_dynamic_expr: false,
        });
        return Some((idx, start + 2, false));
    }

    let mut i = start + 1;
    while i < len
        && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'-' || bytes[i] == b'_')
    {
        i += 1;
    }
    if i == start + 1 {
        return None;
    }
    let tag = source[start + 1..i].to_string();
    // Reject TS generic syntax like `Array<string>` where immediately followed by `,` or `>` without whitespace/attr unless it's a valid HTML tag or uppercase component.
    if i < len && bytes[i] == b'<' {
        return None;
    }

    let mut attrs = Vec::new();
    let mut self_closing = false;

    while i < len {
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len {
            return None;
        }
        if bytes[i] == b'>' {
            let open_end = i + 1;
            let idx = elements.len();
            elements.push(JsxElement {
                tag,
                full_start: start,
                full_end: open_end,
                open_end,
                close_start: open_end,
                parent,
                attrs,
                has_child_elements: false,
                has_dynamic_expr: false,
            });
            return Some((idx, open_end, self_closing));
        }
        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'>' {
            self_closing = true;
            let open_end = i + 2;
            let idx = elements.len();
            elements.push(JsxElement {
                tag,
                full_start: start,
                full_end: open_end,
                open_end,
                close_start: open_end,
                parent,
                attrs,
                has_child_elements: false,
                has_dynamic_expr: false,
            });
            return Some((idx, open_end, self_closing));
        }
        if bytes[i] == b'{' {
            // Spread props `{...props}`
            i = skip_balanced_braces(source, i);
            continue;
        }
        // Attribute name
        let name_start = i;
        while i < len
            && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_' || bytes[i] == b':')
        {
            i += 1;
        }
        if i == name_start {
            // Not a valid JSX tag (likely a `<` comparison operator in JS).
            return None;
        }
        let name = source[name_start..i].to_string();
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < len && bytes[i] == b'=' {
            i += 1;
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < len && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                let val_start = i + 1;
                i = val_start;
                while i < len && bytes[i] != q {
                    if bytes[i] == b'\\' && i + 1 < len {
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                let val_end = i;
                if i < len {
                    i += 1;
                }
                attrs.push(JsxAttr {
                    name,
                    val_start,
                    val_end,
                    value: source[val_start..val_end].to_string(),
                    is_static_string: true,
                });
            } else if i < len && bytes[i] == b'{' {
                let expr_start = i;
                let expr_end = skip_balanced_braces(source, i);
                attrs.push(JsxAttr {
                    name,
                    val_start: expr_start,
                    val_end: expr_end,
                    value: source[expr_start..expr_end].to_string(),
                    is_static_string: false,
                });
                i = expr_end;
            } else {
                return None;
            }
        } else {
            attrs.push(JsxAttr {
                name,
                val_start: i,
                val_end: i,
                value: String::new(),
                is_static_string: true,
            });
        }
    }
    None
}

fn skip_js_string(source: &str, start: usize) -> usize {
    let bytes = source.as_bytes();
    let quote = bytes[start];
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

fn skip_balanced_braces(source: &str, start: usize) -> usize {
    let bytes = source.as_bytes();
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' | b'`' => {
                i = skip_js_string(source, i);
                continue;
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                i = source[i + 2..].find('\n').map_or(bytes.len(), |r| i + 2 + r + 1);
                continue;
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                i = source[i + 2..].find("*/").map_or(bytes.len(), |r| i + 2 + r + 2);
                continue;
            }
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}
