//! Source-span scanner for HTML, Vue, and Svelte templates.
//!
//! Aligns `StaticDocument` elements with exact byte ranges in the original
//! source string (opening tag, attributes, inner text nodes, full element span)
//! and extracts `<style>` / `<template>` blocks with exact file byte offsets.

use ego_tree::NodeId;
use impeccable_html::dom::StaticDocument;
use std::collections::HashMap;

const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

const RAW_TEXT_ELEMENTS: &[&str] = &[
    "script", "style", "textarea", "title", "xmp", "noscript", "iframe",
];

#[derive(Debug, Clone)]
pub struct AttrSpan {
    pub name_lower: String,
    pub full_start: usize,
    pub full_end: usize,
    pub value_start: usize,
    pub value_end: usize,
    pub value: String,
}

#[derive(Debug, Clone)]
pub struct HtmlElementSpan {
    pub tag_lower: String,
    pub start_line: u32,
    /// Full byte span from `<tag` to end of `</tag>` (or `>` for void/self-closing).
    pub full_start: usize,
    pub full_end: usize,
    /// Byte span of the opening tag `<tag ...>`.
    pub open_start: usize,
    pub open_end: usize,
    pub attrs: Vec<AttrSpan>,
}

impl HtmlElementSpan {
    pub fn attr(&self, name: &str) -> Option<&AttrSpan> {
        self.attrs.iter().find(|a| a.name_lower == name)
    }
}

#[derive(Debug, Clone)]
pub struct StyleBlockSpan {
    /// Byte span of the inner CSS content between `<style...>` and `</style>`.
    pub content_start: usize,
    pub content_end: usize,
}

#[derive(Debug, Clone)]
pub struct TextNodeSpan {
    pub start: usize,
    pub end: usize,
    pub ancestor_tags: Vec<String>,
}

#[derive(Debug, Default)]
pub struct HtmlSourceIndex {
    pub elements: Vec<HtmlElementSpan>,
    pub style_blocks: Vec<StyleBlockSpan>,
    pub text_nodes: Vec<TextNodeSpan>,
}

/// Scan an HTML / Vue / Svelte document to record exact byte spans of all
/// elements, `<style>` blocks, and text nodes (outside `<script>`/`<style>`).
pub fn scan_html_source(source: &str) -> HtmlSourceIndex {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut line_starts: Vec<usize> = vec![0];
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\n' {
            line_starts.push(i + 1);
        }
    }
    let line_of = |offset: usize| -> u32 {
        line_starts.partition_point(|&s| s <= offset) as u32
    };

    let mut idx = HtmlSourceIndex::default();
    // Stack of open elements: indices into `idx.elements`.
    let mut stack: Vec<usize> = Vec::new();
    let mut i = 0usize;

    while i < len {
        if bytes[i] == b'<' {
            // Comment `<!-- ... -->`
            if bytes[i..].starts_with(b"<!--") {
                if let Some(rel) = source[i + 4..].find("-->") {
                    i = i + 4 + rel + 3;
                } else {
                    break;
                }
                continue;
            }
            // Doctype / CDATA / processing instruction `<!...>` or `<?...>`
            if i + 1 < len && (bytes[i + 1] == b'!' || bytes[i + 1] == b'?') {
                if let Some(rel) = source[i..].find('>') {
                    i += rel + 1;
                } else {
                    break;
                }
                continue;
            }
            // Closing tag `</tag>`
            if i + 1 < len && bytes[i + 1] == b'/' {
                let name_start = i + 2;
                let mut name_end = name_start;
                while name_end < len
                    && (bytes[name_end].is_ascii_alphanumeric()
                        || bytes[name_end] == b'-'
                        || bytes[name_end] == b':'
                        || bytes[name_end] == b'_')
                {
                    name_end += 1;
                }
                let close_tag = source[name_start..name_end].to_ascii_lowercase();
                let tag_end = source[name_end..].find('>').map_or(len, |r| name_end + r + 1);
                // Match nearest open tag on stack.
                if let Some(pos) = stack
                    .iter()
                    .rposition(|&el_idx| idx.elements[el_idx].tag_lower == close_tag)
                {
                    // Close any unclosed inner elements at `i`, and this element at `tag_end`.
                    for &inner_idx in &stack[pos + 1..] {
                        idx.elements[inner_idx].full_end = i;
                    }
                    let matched = stack[pos];
                    idx.elements[matched].full_end = tag_end;
                    stack.truncate(pos);
                }
                i = tag_end;
                continue;
            }
            // Opening tag `<tag ...>`
            if i + 1 < len && bytes[i + 1].is_ascii_alphabetic() {
                let open_start = i;
                let name_start = i + 1;
                let mut name_end = name_start;
                while name_end < len
                    && (bytes[name_end].is_ascii_alphanumeric()
                        || bytes[name_end] == b'-'
                        || bytes[name_end] == b':'
                        || bytes[name_end] == b'_')
                {
                    name_end += 1;
                }
                let tag_lower = source[name_start..name_end].to_ascii_lowercase();
                let (attrs, close_gt, self_closing) = parse_tag_attrs(source, name_end);
                let open_end = (close_gt + 1).min(len);
                let start_line = line_of(open_start);

                // Auto-close `<p>` when another block-level element opens (HTML5 rule).
                if is_p_closing_tag(&tag_lower) {
                    if let Some(&top) = stack.last() {
                        if idx.elements[top].tag_lower == "p" {
                            idx.elements[top].full_end = open_start;
                            stack.pop();
                        }
                    }
                }

                let el_idx = idx.elements.len();
                idx.elements.push(HtmlElementSpan {
                    tag_lower: tag_lower.clone(),
                    start_line,
                    full_start: open_start,
                    full_end: open_end,
                    open_start,
                    open_end,
                    attrs,
                });

                if RAW_TEXT_ELEMENTS.contains(&tag_lower.as_str()) && !self_closing {
                    let closing_needle = format!("</{tag_lower}");
                    let content_start = open_end;
                    let (content_end, after_close) =
                        find_case_insensitive_close(source, content_start, &closing_needle);
                    idx.elements[el_idx].full_end = after_close;
                    if tag_lower == "style" {
                        idx.style_blocks.push(StyleBlockSpan {
                            content_start,
                            content_end,
                        });
                    }
                    i = after_close;
                    continue;
                }

                if !self_closing && !VOID_ELEMENTS.contains(&tag_lower.as_str()) {
                    stack.push(el_idx);
                }
                i = open_end;
                continue;
            }
        }

        // Plain text node up to next `<`.
        let text_start = i;
        i += 1;
        while i < len && bytes[i] != b'<' {
            i += 1;
        }
        let text_end = i;
        if text_end > text_start {
            let ancestor_tags: Vec<String> = stack
                .iter()
                .map(|&el_idx| idx.elements[el_idx].tag_lower.clone())
                .collect();
            idx.text_nodes.push(TextNodeSpan {
                start: text_start,
                end: text_end,
                ancestor_tags,
            });
        }
    }

    // Close any unclosed tags at EOF.
    for el_idx in stack {
        idx.elements[el_idx].full_end = len;
    }

    idx
}

fn is_p_closing_tag(tag: &str) -> bool {
    matches!(
        tag,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "details"
            | "div"
            | "dl"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hr"
            | "main"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "table"
            | "ul"
    )
}

fn find_case_insensitive_close(source: &str, from: usize, needle_lower: &str) -> (usize, usize) {
    let bytes = source.as_bytes();
    let nb = needle_lower.as_bytes();
    let mut pos = from;
    while pos + nb.len() <= bytes.len() {
        if bytes[pos..pos + nb.len()].eq_ignore_ascii_case(nb) {
            let after_name = pos + nb.len();
            if let Some(gt) = source[after_name..].find('>') {
                return (pos, after_name + gt + 1);
            }
            return (pos, bytes.len());
        }
        pos += 1;
    }
    (bytes.len(), bytes.len())
}

fn parse_tag_attrs(source: &str, mut i: usize) -> (Vec<AttrSpan>, usize, bool) {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut attrs = Vec::new();
    let mut self_closing = false;

    while i < len {
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len {
            return (attrs, len.saturating_sub(1), self_closing);
        }
        if bytes[i] == b'>' {
            return (attrs, i, self_closing);
        }
        if bytes[i] == b'/' {
            if i + 1 < len && bytes[i + 1] == b'>' {
                self_closing = true;
                return (attrs, i + 1, self_closing);
            }
            i += 1;
            continue;
        }

        let attr_start = i;
        while i < len
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let name_end = i;
        if name_end == attr_start {
            i += 1;
            continue;
        }
        let name_lower = source[attr_start..name_end].to_ascii_lowercase();

        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < len && bytes[i] == b'=' {
            i += 1;
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < len && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                let val_start = i + 1;
                i = val_start;
                while i < len && bytes[i] != quote {
                    i += 1;
                }
                let val_end = i;
                if i < len && bytes[i] == quote {
                    i += 1;
                }
                attrs.push(AttrSpan {
                    name_lower,
                    full_start: attr_start,
                    full_end: i,
                    value_start: val_start,
                    value_end: val_end,
                    value: source[val_start..val_end].to_string(),
                });
            } else {
                let val_start = i;
                while i < len && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
                let val_end = i;
                attrs.push(AttrSpan {
                    name_lower,
                    full_start: attr_start,
                    full_end: val_end,
                    value_start: val_start,
                    value_end: val_end,
                    value: source[val_start..val_end].to_string(),
                });
            }
        } else {
            attrs.push(AttrSpan {
                name_lower,
                full_start: attr_start,
                full_end: name_end,
                value_start: name_end,
                value_end: name_end,
                value: String::new(),
            });
        }
    }
    (attrs, len.saturating_sub(1), self_closing)
}

fn decode_basic_html_entities(raw: &str) -> std::borrow::Cow<'_, str> {
    if !raw.contains('&') {
        return std::borrow::Cow::Borrowed(raw);
    }
    std::borrow::Cow::Owned(
        raw.replace("&quot;", "\"")
            .replace("&#34;", "\"")
            .replace("&#x22;", "\"")
            .replace("&#39;", "'")
            .replace("&#x27;", "'")
            .replace("&apos;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    )
}

/// Strictly verify that a source `HtmlElementSpan` actually represents the exact
/// same element as html5ever's `StaticElement`. Prevents minified single-line HTML
/// pages from ever drifting off-by-one onto an unrelated element of the same tag.
pub fn span_matches_dom_element(
    el: &impeccable_html::dom::StaticElement<'_>,
    span: &HtmlElementSpan,
) -> bool {
    if span.tag_lower != el.tag_lower() {
        return false;
    }
    for key in ["id", "class", "style", "href", "src", "role", "aria-label", "name"] {
        let dom_val = el.get_attribute(key);
        let span_val = span.attr(key).map(|a| decode_basic_html_entities(&a.value));
        match (dom_val, span_val) {
            (None, None) => {}
            (Some(d), Some(s)) if d == s.as_ref() => {}
            _ => return false,
        }
    }
    true
}

/// Align `StaticDocument` element `NodeId`s to indices in `HtmlSourceIndex::elements`.
/// Requires BOTH `(tag_lower, start_line)` AND exact key-attribute identity
/// (`span_matches_dom_element`) so a DOM-vs-scanner discrepancy on a minified line
/// can never shift edits onto an unrelated sibling element.
pub fn map_doc_nodes_to_spans(
    doc: &StaticDocument,
    index: &HtmlSourceIndex,
) -> HashMap<NodeId, usize> {
    let mut map = HashMap::new();
    let mut used = vec![false; index.elements.len()];
    let mut cursor = 0usize;

    for el in doc.query_selector_all("*") {
        let tag = el.tag_lower();
        let line = el.source_line() as u32;
        let matches_exact = |j: usize| -> bool {
            !used[j]
                && index.elements[j].tag_lower == tag
                && index.elements[j].start_line == line
                && span_matches_dom_element(&el, &index.elements[j])
        };
        // Try at or after cursor first, then anywhere on the same line, then anywhere in file
        // (with exact attribute match) if html5ever reported a slightly shifted line number.
        let found = (cursor..index.elements.len())
            .find(|&j| matches_exact(j))
            .or_else(|| (0..index.elements.len()).find(|&j| matches_exact(j)));
        if let Some(j) = found {
            used[j] = true;
            map.insert(el.id(), j);
            if j >= cursor {
                cursor = j + 1;
            }
        }
    }
    map
}
