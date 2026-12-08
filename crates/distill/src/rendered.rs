//! Built rendered-page CSS resolution via Source Map v3 (Tier 1) and
//! exact unique normalized rule fingerprinting (Tier 2) (REN-2876 Phase 2).
//!
//! Offline, zero-browser, zero-external-crate resolution for `impeccable detect --fix --rendered <dir>`:
//! walks compiled HTML + CSS inside `<rendered_dir>`, resolves relative and web-root-relative
//! `<link rel="stylesheet">` hrefs plus inline `<style>` blocks, decodes Source Map v3
//! (`/*# sourceMappingURL=... */`, inline base64 or external `.css.map`) with strict repository
//! containment and symlink refusal (Tier 1), and for sheets without source maps performs
//! exact normalized fingerprint matching requiring a single unambiguous source match across
//! the entire repository (Tier 2).

use crate::css_spans::{parse_css_rules_spanned, CssRuleSpan};
use crate::edit::{apply_span_edits, line_of_offset, SpanEdit};
use crate::html_spans::scan_html_source;
use impeccable_detect::css_graph::{extract_css_selector_anchors, extract_single_selector_anchors};
use impeccable_detect::file_system::SKIP_DIRS;
use impeccable_detect::project_tokens::project_roots;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

/// Hard caps on rendered site walking so `--rendered` stays fast and bounded.
pub const MAX_RENDERED_HTML: usize = 250;
pub const MAX_RENDERED_FILE_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_SOURCEMAP_BYTES: u64 = 4 * 1024 * 1024;

const MAX_PROJECT_FILES: usize = 2000;
const MAX_PROJECT_FILE_BYTES: u64 = 512 * 1024;
const PROJECT_SKIP_TOO: &[&str] = &[
    "target",
    "vendor",
    "coverage",
    "out",
    "build",
    "dist",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".astro",
];
const JS_TS_EXTS: &[&str] = &[".js", ".jsx", ".ts", ".tsx", ".mjs", ".cjs", ".vue", ".svelte", ".astro"];
const PREPROCESSOR_EXTS: &[&str] = &[".scss", ".sass", ".less", ".styl", ".stylus", ".pcss"];

/// Reason a source map or source-map target path was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathRefusal {
    Symlink(String),
    OutsideRepo(String),
    Preprocessor(String),
    InvalidUrl(String),
    Io(String),
}

impl PathRefusal {
    pub fn message(&self) -> String {
        match self {
            PathRefusal::Symlink(p) => {
                format!("rendered source map refused: symlink not permitted ({p})")
            }
            PathRefusal::OutsideRepo(p) => {
                format!("rendered source map refused: path escapes repository root ({p})")
            }
            PathRefusal::Preprocessor(p) => {
                format!("rendered source map targets preprocessor file ({p})")
            }
            PathRefusal::InvalidUrl(u) => {
                format!("rendered source map refused: unsupported URL ({u})")
            }
            PathRefusal::Io(e) => format!("rendered source map unreadable: {e}"),
        }
    }
}

/// Recorded refusal encountered while loading or resolving source maps in `<rendered_dir>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedRefusal {
    pub built_sheet: String,
    pub refusal: PathRefusal,
}

/// One built rendered HTML page with all local stylesheets inlined into `inlined_html`
/// so both relative and web-root-relative (`/_astro/...`) stylesheets cascade accurately
/// through `impeccable-html`.
#[derive(Debug, Clone)]
pub struct RenderedPage {
    pub html_path: String,
    pub inlined_html: String,
}

/// How a built CSS rule was bound back to its source `CssRuleSpan`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchTier {
    /// Tier 1: ECMA-426 Source Map v3 (`/*# sourceMappingURL=... */`).
    SourceMap,
    /// Tier 2: exact normalized rule fingerprint with a single repo-wide source match.
    Fingerprint,
}

/// One built CSS rule span inside a `RenderedPage::inlined_html` bound via Tier 1
/// (Source Map v3) or Tier 2 (unique normalized fingerprint) to an exact `CssRuleSpan`
/// in a target source `.css` file.
#[derive(Debug, Clone)]
pub struct MappedBuiltRule {
    pub page_idx: usize,
    pub match_tier: MatchTier,
    pub inlined_rule_start: usize,
    pub inlined_rule_end: usize,
    pub built_selector: String,
    pub source_rule_start: usize,
    pub source_rule_end: usize,
    pub source_block_open: usize,
    pub source_block_close: usize,
}

/// Canonical normalized fingerprint of a single CSS style rule for Tier 2 matching.
/// Equality requires identical normalized selector AND identical ordered list of
/// `(property_lower, normalized_value, important)` declarations.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RuleFingerprint {
    pub selector: String,
    pub decls: Vec<(String, String, bool)>,
}

fn strip_css_comments_preserving_strings(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        if let Some(q) = quote {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                out.push('\\');
                i += 1;
                if let Some(ch) = src[i..].chars().next() {
                    out.push(ch);
                    i += ch.len_utf8();
                }
                continue;
            }
            if bytes[i] == q {
                quote = None;
            }
            let ch = src[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            quote = Some(bytes[i]);
            out.push(bytes[i] as char);
            i += 1;
            continue;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            out.push(' ');
            continue;
        }
        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Normalize a CSS selector for exact Tier 2 fingerprint equality.
/// Preserves class/ID/attribute identifier case and descendant combinator spaces;
/// normalizes whitespace around combinators/delimiters (`>`, `+`, `~`, `,`, `=`, `(`, `)`, `[`, `]`)
/// and normalizes simple single-quoted attribute values to double-quoted.
pub fn normalize_selector(raw: &str) -> String {
    let cleaned = strip_css_comments_preserving_strings(raw);
    let chars: Vec<char> = cleaned.chars().collect();
    let mut out = String::with_capacity(cleaned.len());
    let mut i = 0usize;
    let mut pending_space = false;

    while i < chars.len() {
        let c = chars[i];
        if c == '"' || c == '\'' {
            if pending_space && !out.is_empty() && !matches!(out.chars().last(), Some('(' | '[' | ',' | '>' | '+' | '~' | '=')) {
                out.push(' ');
            }
            pending_space = false;
            let q = c;
            let mut inner = String::new();
            let mut j = i + 1;
            while j < chars.len() {
                if chars[j] == '\\' && j + 1 < chars.len() {
                    inner.push(chars[j]);
                    inner.push(chars[j + 1]);
                    j += 2;
                    continue;
                }
                if chars[j] == q {
                    j += 1;
                    break;
                }
                inner.push(chars[j]);
                j += 1;
            }
            if q == '\'' && !inner.contains('"') {
                out.push('"');
                out.push_str(&inner);
                out.push('"');
            } else {
                out.push(q);
                out.push_str(&inner);
                out.push(q);
            }
            i = j;
            continue;
        }
        if c.is_ascii_whitespace() {
            pending_space = true;
            i += 1;
            continue;
        }
        let strip_before = matches!(c, ',' | '>' | '+' | '~' | '=' | ')' | ']');
        if pending_space
            && !strip_before
            && !out.is_empty()
            && !matches!(out.chars().last(), Some('(' | '[' | ',' | '>' | '+' | '~' | '='))
        {
            out.push(' ');
        }
        pending_space = false;
        out.push(c);
        i += 1;
    }
    out
}

fn is_value_num_boundary_before(prev: Option<char>) -> bool {
    matches!(prev, None | Some(' ' | '(' | ',' | '/' | '+' | '-' | ':'))
}

fn is_ident_continue(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// Normalize a CSS declaration value for exact Tier 2 fingerprint equality.
/// Performs only lossless syntactic canonicalization across minifiers:
/// comment stripping, whitespace collapse, punctuation spacing around `(`, `)`, `,`,
/// simple quote normalization, ASCII lowercasing outside strings and `--custom-props`,
/// 3-digit hex expansion (`#fff` -> `#ffffff`), leading-zero decimal normalization
/// (`0.06` -> `.06`, `-0.12em` -> `-.12em`), and zero-length unit stripping (`0px`/`0em`/`0rem` -> `0`).
pub fn normalize_css_value(raw: &str) -> String {
    let cleaned = strip_css_comments_preserving_strings(raw);
    let chars: Vec<char> = cleaned.chars().collect();
    let mut pass1 = String::with_capacity(cleaned.len());
    let mut i = 0usize;
    let mut pending_space = false;

    while i < chars.len() {
        let c = chars[i];
        if c == '"' || c == '\'' {
            if pending_space && !pass1.is_empty() && !matches!(pass1.chars().last(), Some('(' | ',')) {
                pass1.push(' ');
            }
            pending_space = false;
            let q = c;
            let mut inner = String::new();
            let mut j = i + 1;
            while j < chars.len() {
                if chars[j] == '\\' && j + 1 < chars.len() {
                    inner.push(chars[j]);
                    inner.push(chars[j + 1]);
                    j += 2;
                    continue;
                }
                if chars[j] == q {
                    j += 1;
                    break;
                }
                inner.push(chars[j]);
                j += 1;
            }
            if q == '\'' && !inner.contains('"') {
                pass1.push('"');
                pass1.push_str(&inner);
                pass1.push('"');
            } else {
                pass1.push(q);
                pass1.push_str(&inner);
                pass1.push(q);
            }
            i = j;
            continue;
        }
        if c.is_ascii_whitespace() {
            pending_space = true;
            i += 1;
            continue;
        }
        // Preserve CSS custom property case (`--BrandAccent` stays `--BrandAccent`).
        if c == '-' && i + 1 < chars.len() && chars[i + 1] == '-' {
            if pending_space && !pass1.is_empty() && !matches!(pass1.chars().last(), Some('(' | ',')) {
                pass1.push(' ');
            }
            pending_space = false;
            pass1.push('-');
            pass1.push('-');
            i += 2;
            while i < chars.len() && is_ident_continue(chars[i]) {
                pass1.push(chars[i]);
                i += 1;
            }
            continue;
        }
        let strip_before = matches!(c, ',' | ')');
        if pending_space
            && !strip_before
            && !pass1.is_empty()
            && !matches!(pass1.chars().last(), Some('(' | ','))
        {
            pass1.push(' ');
        }
        pending_space = false;
        pass1.push(c.to_ascii_lowercase());
        i += 1;
    }

    // Pass 2: lossless token-level normalization outside quoted strings:
    // 3-digit hex -> 6-digit hex, `0.x` -> `.x`, `0px`/`0em`/`0rem` -> `0`.
    let pchars: Vec<char> = pass1.chars().collect();
    let mut out = String::with_capacity(pass1.len());
    let mut k = 0usize;
    let mut in_quote: Option<char> = None;
    while k < pchars.len() {
        let c = pchars[k];
        if let Some(q) = in_quote {
            if c == '\\' && k + 1 < pchars.len() {
                out.push(c);
                out.push(pchars[k + 1]);
                k += 2;
                continue;
            }
            if c == q {
                in_quote = None;
            }
            out.push(c);
            k += 1;
            continue;
        }
        if c == '"' || c == '\'' {
            in_quote = Some(c);
            out.push(c);
            k += 1;
            continue;
        }
        // 3-digit hex expansion: `#abc` -> `#aabbcc`.
        if c == '#'
            && k + 3 < pchars.len()
            && pchars[k + 1].is_ascii_hexdigit()
            && pchars[k + 2].is_ascii_hexdigit()
            && pchars[k + 3].is_ascii_hexdigit()
            && !pchars.get(k + 4).is_some_and(|&nc| is_ident_continue(nc))
        {
            out.push('#');
            for &hx in &pchars[k + 1..k + 4] {
                out.push(hx);
                out.push(hx);
            }
            k += 4;
            continue;
        }
        let prev = out.chars().last();
        // Leading-zero decimal: `0.06` -> `.06` (also handles `-0.12` -> `-.12`).
        if c == '0'
            && is_value_num_boundary_before(prev)
            && pchars.get(k + 1) == Some(&'.')
            && pchars.get(k + 2).is_some_and(|nc| nc.is_ascii_digit())
        {
            k += 1;
            continue;
        }
        // Zero length unit stripping: `0px` / `0em` / `0rem` -> `0`.
        if c == '0' && is_value_num_boundary_before(prev) {
            let unit_len = if pchars.get(k + 1..k + 3) == Some(&['p', 'x'])
                || pchars.get(k + 1..k + 3) == Some(&['e', 'm'])
            {
                Some(2)
            } else if pchars.get(k + 1..k + 4) == Some(&['r', 'e', 'm']) {
                Some(3)
            } else {
                None
            };
            if let Some(ulen) = unit_len {
                let after = pchars.get(k + 1 + ulen).copied();
                if !after.is_some_and(|nc| is_ident_continue(nc) || nc == '%') {
                    out.push('0');
                    k += 1 + ulen;
                    continue;
                }
            }
        }
        out.push(c);
        k += 1;
    }
    out
}

/// Build a canonical Tier 2 fingerprint for `rule`, returning `None` if the rule is
/// empty or lacks a class/ID selector anchor (tag-only rules never match by fingerprint).
pub fn rule_fingerprint(rule: &CssRuleSpan) -> Option<RuleFingerprint> {
    if rule.decls.is_empty() {
        return None;
    }
    if extract_single_selector_anchors(&rule.selector).is_empty() {
        return None;
    }
    let selector = normalize_selector(&rule.selector);
    if selector.is_empty() {
        return None;
    }
    let decls = rule
        .decls
        .iter()
        .map(|d| (d.prop_lower.clone(), normalize_css_value(&d.value_raw), d.important))
        .collect();
    Some(RuleFingerprint { selector, decls })
}

/// Aggregated Tier 1 rendered-DOM binding and safety metadata for one target source `.css` file.
#[derive(Debug, Clone)]
pub struct RenderedSourceBinding {
    pub css_canon: PathBuf,
    pub page_indices: Vec<usize>,
    pub mapped_rules: Vec<MappedBuiltRule>,
    pub mapped_rule_starts: HashSet<usize>,
    pub selector_overrides: HashMap<usize, Vec<String>>,
    /// Other project and rendered CSS stylesheets for cross-sheet state-series,
    /// custom-property, and `@keyframes` checks.
    pub other_css_sources: Vec<String>,
    pub project_has_multi_theme: bool,
    pub closed_world_tokens: HashSet<String>,
    pub open_world_tokens: HashSet<String>,
    pub bailout_reason: Option<String>,
    pub refusal_reasons: Vec<String>,
}

/// Complete Tier 1 rendered-site index built from `--rendered <dir>`.
#[derive(Debug, Clone)]
pub struct RenderedCssIndex {
    pub rendered_dir: PathBuf,
    pub rendered_truncated: bool,
    pub pages: Vec<RenderedPage>,
    pub bindings: HashMap<PathBuf, RenderedSourceBinding>,
    pub refusals: Vec<RenderedRefusal>,
}

/// One decoded ECMA-426 Source Map v3 mapping segment (all coordinates 0-based).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MappingSegment {
    pub gen_col: usize,
    pub source_idx: usize,
    pub orig_line: usize,
    pub orig_col: usize,
}

/// Parsed Source Map v3 with per-generated-line sorted segments.
#[derive(Debug, Clone)]
pub struct SourceMapV3 {
    pub sources: Vec<Option<String>>,
    pub source_root: Option<String>,
    pub lines: Vec<Vec<MappingSegment>>,
}

#[derive(Deserialize)]
struct RawSourceMapV3 {
    version: u32,
    #[serde(default)]
    sources: Vec<Option<String>>,
    #[serde(rename = "sourceRoot", default)]
    source_root: Option<String>,
    #[serde(default)]
    mappings: String,
}

/// Decode standard RFC 4648 base64 (ignoring ASCII whitespace).
pub fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let mut vals: Vec<u8> = Vec::with_capacity(input.len());
    let mut pad_count = 0usize;
    for b in input.bytes() {
        if matches!(b, b' ' | b'\t' | b'\n' | b'\r') {
            continue;
        }
        if b == b'=' {
            pad_count += 1;
            continue;
        }
        if pad_count > 0 {
            return Err("unexpected base64 data after padding".to_string());
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(format!("invalid base64 byte 0x{b:02x}")),
        };
        vals.push(v);
    }
    if pad_count > 2 {
        return Err("invalid base64 padding length".to_string());
    }
    let total_chars = vals.len() + pad_count;
    if total_chars % 4 != 0 && pad_count > 0 {
        return Err("misaligned padded base64 input".to_string());
    }
    if vals.len() % 4 == 1 {
        return Err("truncated base64 quantum".to_string());
    }
    let mut out = Vec::with_capacity((vals.len() * 3) / 4);
    let mut i = 0usize;
    while i + 4 <= vals.len() {
        let n = ((vals[i] as u32) << 18)
            | ((vals[i + 1] as u32) << 12)
            | ((vals[i + 2] as u32) << 6)
            | (vals[i + 3] as u32);
        out.push(((n >> 16) & 0xff) as u8);
        out.push(((n >> 8) & 0xff) as u8);
        out.push((n & 0xff) as u8);
        i += 4;
    }
    let rem = vals.len() - i;
    if rem == 2 {
        let n = ((vals[i] as u32) << 18) | ((vals[i + 1] as u32) << 12);
        out.push(((n >> 16) & 0xff) as u8);
    } else if rem == 3 {
        let n = ((vals[i] as u32) << 18) | ((vals[i + 1] as u32) << 12) | ((vals[i + 2] as u32) << 6);
        out.push(((n >> 16) & 0xff) as u8);
        out.push(((n >> 8) & 0xff) as u8);
    }
    Ok(out)
}

fn vlq_digit(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Decode one signed Base64-VLQ integer from `bytes[*pos..]`.
fn decode_vlq(bytes: &[u8], pos: &mut usize) -> Result<i64, String> {
    let mut result: u64 = 0;
    let mut shift: u32 = 0;
    loop {
        if *pos >= bytes.len() {
            return Err("unexpected end of VLQ integer".to_string());
        }
        let digit = vlq_digit(bytes[*pos])
            .ok_or_else(|| format!("invalid VLQ byte 0x{:02x}", bytes[*pos]))?;
        *pos += 1;
        if shift >= 60 {
            return Err("VLQ integer overflow".to_string());
        }
        result |= ((digit & 0x1f) as u64) << shift;
        shift += 5;
        if (digit & 0x20) == 0 {
            break;
        }
    }
    let is_neg = (result & 1) == 1;
    let mag = (result >> 1) as i64;
    Ok(if is_neg { -mag } else { mag })
}

/// Parse an ECMA-426 Source Map v3 JSON payload.
pub fn parse_source_map_v3(json_text: &str) -> Result<SourceMapV3, String> {
    let raw: RawSourceMapV3 =
        serde_json::from_str(json_text).map_err(|e| format!("invalid source map JSON: {e}"))?;
    if raw.version != 3 {
        return Err(format!("unsupported source map version {}", raw.version));
    }

    let mut lines: Vec<Vec<MappingSegment>> = Vec::new();
    let mut cur_line: Vec<MappingSegment> = Vec::new();
    let mut gen_col: i64 = 0;
    let mut source_idx: i64 = 0;
    let mut orig_line: i64 = 0;
    let mut orig_col: i64 = 0;
    let mut _name_idx: i64 = 0;

    let bytes = raw.mappings.as_bytes();
    let mut pos = 0usize;
    while pos < bytes.len() {
        match bytes[pos] {
            b';' => {
                cur_line.sort_by_key(|s| s.gen_col);
                lines.push(cur_line);
                cur_line = Vec::new();
                gen_col = 0;
                pos += 1;
            }
            b',' => {
                pos += 1;
            }
            _ => {
                let seg_end = bytes[pos..]
                    .iter()
                    .position(|&b| b == b',' || b == b';')
                    .map(|rel| pos + rel)
                    .unwrap_or(bytes.len());
                let seg = &bytes[pos..seg_end];
                let mut sp = 0usize;
                let mut fields: Vec<i64> = Vec::with_capacity(5);
                while sp < seg.len() {
                    fields.push(decode_vlq(seg, &mut sp)?);
                    if fields.len() > 5 {
                        return Err("source map segment has more than 5 VLQ fields".to_string());
                    }
                }
                if fields.is_empty() {
                    pos = seg_end;
                    continue;
                }
                if fields.len() != 1 && fields.len() != 4 && fields.len() != 5 {
                    return Err(format!(
                        "invalid source map segment with {} VLQ fields",
                        fields.len()
                    ));
                }
                gen_col += fields[0];
                if gen_col < 0 {
                    return Err("negative generated column in source map".to_string());
                }
                if fields.len() >= 4 {
                    source_idx += fields[1];
                    orig_line += fields[2];
                    orig_col += fields[3];
                    if fields.len() == 5 {
                        _name_idx += fields[4];
                    }
                    if source_idx < 0 || orig_line < 0 || orig_col < 0 {
                        return Err("negative original position in source map".to_string());
                    }
                    cur_line.push(MappingSegment {
                        gen_col: gen_col as usize,
                        source_idx: source_idx as usize,
                        orig_line: orig_line as usize,
                        orig_col: orig_col as usize,
                    });
                }
                pos = seg_end;
            }
        }
    }
    cur_line.sort_by_key(|s| s.gen_col);
    lines.push(cur_line);

    Ok(SourceMapV3 {
        sources: raw.sources,
        source_root: raw.source_root,
        lines,
    })
}

impl SourceMapV3 {
    /// Find the original `(source_idx, orig_line, orig_col)` for 0-based `(gen_line, gen_col)`.
    pub fn lookup(&self, gen_line: usize, gen_col: usize) -> Option<(usize, usize, usize)> {
        let segs = self.lines.get(gen_line)?;
        if segs.is_empty() {
            return None;
        }
        let idx = segs.partition_point(|s| s.gen_col <= gen_col);
        if idx == 0 {
            return None;
        }
        let seg = segs[idx - 1];
        Some((seg.source_idx, seg.orig_line, seg.orig_col))
    }
}

/// Extract the last `/*# sourceMappingURL=... */` (or legacy `/*@ ... */`) URL from CSS text.
pub fn extract_source_mapping_url(css: &str) -> Option<String> {
    static MAP_URL_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"/\*[#@][ \t]*sourceMappingURL=([^\s*]+)[ \t]*\*/").expect("MAP_URL_RE")
    });
    let mut last: Option<String> = None;
    for cap in MAP_URL_RE.captures_iter(css) {
        last = Some(cap[1].trim().to_string());
    }
    last
}

/// Parse an inline `data:application/json;...;base64,...` source map URI.
pub fn parse_inline_source_map_uri(uri: &str) -> Result<SourceMapV3, PathRefusal> {
    let rest = uri
        .strip_prefix("data:")
        .or_else(|| uri.strip_prefix("DATA:"))
        .ok_or_else(|| PathRefusal::InvalidUrl(uri.to_string()))?;
    let (meta, payload) = rest
        .split_once(',')
        .ok_or_else(|| PathRefusal::InvalidUrl(uri.to_string()))?;
    let meta_lower = meta.to_ascii_lowercase();
    if !meta_lower.starts_with("application/json") || !meta_lower.contains(";base64") {
        return Err(PathRefusal::InvalidUrl(uri.to_string()));
    }
    if payload.len() as u64 > MAX_SOURCEMAP_BYTES.saturating_mul(2) {
        return Err(PathRefusal::Io(
            "inline source map exceeds size cap".to_string(),
        ));
    }
    let decoded = decode_base64(payload).map_err(|e| PathRefusal::InvalidUrl(e))?;
    if decoded.len() as u64 > MAX_SOURCEMAP_BYTES {
        return Err(PathRefusal::Io("inline source map exceeds size cap".to_string()));
    }
    let json_text =
        String::from_utf8(decoded).map_err(|e| PathRefusal::InvalidUrl(e.to_string()))?;
    parse_source_map_v3(&json_text).map_err(PathRefusal::Io)
}

/// Lexically normalize a path without touching the filesystem (resolving `.` and `..`).
fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Walk every component strictly below `root_canon` on `candidate` and return `true`
/// if any intermediate directory or leaf file is a symlink.
fn has_symlink_below_root(candidate: &Path, root_canon: &Path) -> bool {
    let Ok(rel) = candidate.strip_prefix(root_canon) else {
        // Also check the candidate leaf itself even if outside root.
        return std::fs::symlink_metadata(candidate).is_ok_and(|m| m.file_type().is_symlink());
    };
    let mut cur = root_canon.to_path_buf();
    for comp in rel.components() {
        cur.push(comp.as_os_str());
        if let Ok(meta) = std::fs::symlink_metadata(&cur) {
            if meta.file_type().is_symlink() {
                return true;
            }
        }
    }
    false
}

/// Check symlink components along the raw (pre-normalization) traversal starting at `base_dir`
/// so a symlink like `base_dir/link/../inside.css` is also caught before `..` collapses it.
fn raw_traversal_hits_symlink(base_dir: &Path, rel_str: &str) -> bool {
    let mut cur = base_dir.to_path_buf();
    for part in rel_str.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        cur.push(part);
        if part != ".." {
            if let Ok(meta) = std::fs::symlink_metadata(&cur) {
                if meta.file_type().is_symlink() {
                    return true;
                }
            }
        }
    }
    false
}

/// Strip known bundler virtual URL prefixes from a Source Map v3 `sources[]` entry.
fn strip_bundler_prefix(raw: &str) -> Result<String, PathRefusal> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(PathRefusal::InvalidUrl(raw.to_string()));
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("//") {
        return Err(PathRefusal::InvalidUrl(trimmed.to_string()));
    }
    if let Some(rest) = trimmed.strip_prefix("file://") {
        // Strip file:// so containment checks still reject outside-repo absolute paths.
        return Ok(rest.to_string());
    }
    if let Some(rest) = trimmed.strip_prefix("webpack:///") {
        return Ok(rest.to_string());
    }
    if let Some(rest) = trimmed.strip_prefix("webpack://") {
        // `webpack://<pkg>/src/foo.css` -> `src/foo.css`
        if let Some((_, tail)) = rest.split_once('/') {
            return Ok(tail.to_string());
        }
        return Ok(rest.to_string());
    }
    if let Some(rest) = trimmed.strip_prefix("vite://") {
        return Ok(rest.trim_start_matches('/').to_string());
    }
    if let Some(rest) = trimmed.strip_prefix("/@fs/") {
        return Ok(format!("/{rest}"));
    }
    Ok(trimmed.to_string())
}

/// Resolve an external `.css.map` URL relative to `sheet_dir` (or web-root `rendered_root_canon`
/// when root-relative), refusing symlinks and any path escaping `allowed_roots`.
pub fn resolve_external_map_path(
    map_url: &str,
    sheet_dir: &Path,
    rendered_root_canon: &Path,
    allowed_roots: &[PathBuf],
) -> Result<PathBuf, PathRefusal> {
    let clean = map_url.split(['?', '#']).next().unwrap_or(map_url).trim();
    let lower = clean.to_ascii_lowercase();
    if clean.is_empty()
        || lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("//")
        || lower.starts_with("file://")
    {
        return Err(PathRefusal::InvalidUrl(map_url.to_string()));
    }

    let (base, rel_str) = if let Some(stripped) = clean.strip_prefix('/') {
        (rendered_root_canon, stripped)
    } else {
        (sheet_dir, clean)
    };

    if raw_traversal_hits_symlink(base, rel_str) {
        return Err(PathRefusal::Symlink(map_url.to_string()));
    }
    let lexical = lexical_normalize(&base.join(rel_str));
    for root in allowed_roots {
        if has_symlink_below_root(&lexical, root) {
            return Err(PathRefusal::Symlink(map_url.to_string()));
        }
    }
    if !allowed_roots.iter().any(|r| lexical.starts_with(r)) {
        return Err(PathRefusal::OutsideRepo(map_url.to_string()));
    }
    if std::fs::symlink_metadata(&lexical).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(PathRefusal::Symlink(map_url.to_string()));
    }
    let canon = std::fs::canonicalize(&lexical).map_err(|e| PathRefusal::Io(e.to_string()))?;
    if !allowed_roots.iter().any(|r| canon.starts_with(r)) {
        return Err(PathRefusal::OutsideRepo(map_url.to_string()));
    }
    Ok(canon)
}

/// Resolve one Source Map v3 `sources[]` entry against `map_dir` (and optional `source_root`),
/// refusing preprocessors, symlinks, and any path escaping `repo_root_canon`.
pub fn resolve_source_path(
    raw_source: &str,
    source_root: Option<&str>,
    map_dir: &Path,
    repo_root_canon: &Path,
) -> Result<PathBuf, PathRefusal> {
    let combined = match source_root.map(str::trim).filter(|s| !s.is_empty()) {
        Some(sr) if !raw_source.starts_with('/') && !raw_source.contains("://") => {
            format!("{}/{}", sr.trim_end_matches('/'), raw_source.trim_start_matches('/'))
        }
        _ => raw_source.to_string(),
    };
    let stripped_raw = strip_bundler_prefix(&combined)?;
    let stripped = stripped_raw
        .split(['?', '#'])
        .next()
        .unwrap_or(&stripped_raw)
        .trim()
        .to_string();
    if stripped.is_empty() {
        return Err(PathRefusal::InvalidUrl(raw_source.to_string()));
    }
    let lower = stripped.to_ascii_lowercase();
    if PREPROCESSOR_EXTS.iter().any(|ext| lower.ends_with(ext)) {
        return Err(PathRefusal::Preprocessor(raw_source.to_string()));
    }

    let p = Path::new(&stripped);
    let lexical = if p.is_absolute() {
        // Check symlinks on the raw path before normalizing or canonicalizing.
        if has_symlink_below_root(p, repo_root_canon) {
            return Err(PathRefusal::Symlink(raw_source.to_string()));
        }
        lexical_normalize(p)
    } else {
        if raw_traversal_hits_symlink(map_dir, &stripped) {
            return Err(PathRefusal::Symlink(raw_source.to_string()));
        }
        let cand = lexical_normalize(&map_dir.join(p));
        if cand.exists() {
            cand
        } else if !cand.starts_with(repo_root_canon) {
            // Do not retry against `repo_root_canon` when relative traversal already escaped.
            cand
        } else {
            // Bundlers like webpack/vite sometimes emit paths relative to repo root (`src/styles/a.css`).
            if raw_traversal_hits_symlink(repo_root_canon, &stripped) {
                return Err(PathRefusal::Symlink(raw_source.to_string()));
            }
            let from_repo = lexical_normalize(&repo_root_canon.join(p));
            if from_repo.exists() {
                from_repo
            } else {
                cand
            }
        }
    };

    if has_symlink_below_root(&lexical, repo_root_canon) {
        return Err(PathRefusal::Symlink(raw_source.to_string()));
    }
    if !lexical.starts_with(repo_root_canon) {
        return Err(PathRefusal::OutsideRepo(raw_source.to_string()));
    }
    if std::fs::symlink_metadata(&lexical).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(PathRefusal::Symlink(raw_source.to_string()));
    }
    let canon = std::fs::canonicalize(&lexical).map_err(|e| PathRefusal::Io(e.to_string()))?;
    if !canon.starts_with(repo_root_canon) {
        return Err(PathRefusal::OutsideRepo(raw_source.to_string()));
    }
    Ok(canon)
}

/// Deterministic bounded walk of `<rendered_dir>` for built `.html`/`.htm` files.
/// Refuses symlinks; skips `.git` and `node_modules`; caps at `MAX_RENDERED_HTML` files
/// and `MAX_RENDERED_FILE_BYTES` per file; returns `(html_files, truncated)`.
pub fn walk_rendered_html(rendered_dir: &Path) -> Result<(Vec<PathBuf>, bool), String> {
    let sym = std::fs::symlink_metadata(rendered_dir)
        .map_err(|_| format!("cannot access --rendered directory {}", rendered_dir.display()))?;
    if sym.file_type().is_symlink() {
        return Err(format!(
            "--rendered path must not be a symlink: {}",
            rendered_dir.display()
        ));
    }
    if !sym.is_dir() {
        return Err(format!(
            "--rendered path is not a directory: {}",
            rendered_dir.display()
        ));
    }
    let root_canon = std::fs::canonicalize(rendered_dir).map_err(|e| {
        format!(
            "cannot resolve --rendered directory {}: {e}",
            rendered_dir.display()
        )
    })?;
    let mut out: Vec<PathBuf> = Vec::new();
    let mut truncated = false;
    walk_rendered_html_rec(&root_canon, &mut out, &mut truncated);
    if out.is_empty() {
        return Err(format!(
            "--rendered directory contains no .html/.htm files: {}",
            rendered_dir.display()
        ));
    }
    Ok((out, truncated))
}

fn walk_rendered_html_rec(dir: &Path, out: &mut Vec<PathBuf>, truncated: &mut bool) {
    if *truncated {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        *truncated = true;
        return;
    };
    let mut entries: Vec<(String, PathBuf, bool)> = Vec::new();
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        entries.push((name, entry.path(), ft.is_dir()));
    }
    entries.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut subdirs = Vec::new();
    for (name, path, is_dir) in entries {
        if is_dir {
            if matches!(name.as_str(), ".git" | "node_modules" | "__pycache__") {
                continue;
            }
            subdirs.push(path);
        } else {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".html") || lower.ends_with(".htm") {
                if out.len() >= MAX_RENDERED_HTML {
                    *truncated = true;
                    return;
                }
                match std::fs::metadata(&path) {
                    Ok(m) if m.len() <= MAX_RENDERED_FILE_BYTES => out.push(path),
                    _ => {
                        // Skipping an oversized or unreadable HTML page means the rendered
                        // set is incomplete and cannot prove closed-world elements.
                        *truncated = true;
                    }
                }
            }
        }
    }
    for sub in subdirs {
        if *truncated {
            break;
        }
        walk_rendered_html_rec(&sub, out, truncated);
    }
}

struct LineColIndex {
    line_starts: Vec<usize>,
}

impl LineColIndex {
    fn new(src: &str) -> Self {
        let mut line_starts = vec![0];
        for (i, b) in src.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        Self { line_starts }
    }

    /// Convert byte offset in `src` to 0-based `(line, utf16_col)` per ECMA-426.
    fn line_col(&self, src: &str, byte_offset: usize) -> (usize, usize) {
        let clamped = byte_offset.min(src.len());
        let line = self.line_starts.partition_point(|&s| s <= clamped).saturating_sub(1);
        let ls = self.line_starts[line];
        let col = src[ls..clamped].encode_utf16().count();
        (line, col)
    }
}

fn css_has_multi_theme_markers(css: &str) -> bool {
    static MULTI_THEME_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(
            r#"(?i)(prefers-color-scheme\s*:\s*dark|\[data-theme\s*=|\.dark\b|\.theme-dark\b|--ifm-)"#,
        )
        .expect("MULTI_THEME_RE")
    });
    MULTI_THEME_RE.is_match(css)
}

/// Detect dynamic JS/TS class construction or runtime classList toggles for `anchors`.
fn find_dynamic_js_open_tokens(src: &str, anchors: &HashSet<String>, out: &mut HashSet<String>) {
    if anchors.is_empty() {
        return;
    }
    static DYN_PREFIX_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"([A-Za-z_][A-Za-z0-9_-]*-)\$\{").expect("DYN_PREFIX_RE"));
    for cap in DYN_PREFIX_RE.captures_iter(src) {
        let prefix = &cap[1];
        for a in anchors {
            if a.starts_with(prefix) {
                out.insert(a.clone());
            }
        }
    }
    static CONCAT_PREFIX_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"['"]([A-Za-z_][A-Za-z0-9_-]*-)['"]\s*\+"#).expect("CONCAT_PREFIX_RE")
    });
    for cap in CONCAT_PREFIX_RE.captures_iter(src) {
        let prefix = &cap[1];
        for a in anchors {
            if a.starts_with(prefix) {
                out.insert(a.clone());
            }
        }
    }
    static CLASSLIST_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"classList\.(?:add|remove|toggle|replace)\s*\(([^)]*)\)"#)
            .expect("CLASSLIST_RE")
    });
    static QUOTED_IDENT_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r#"['"]([A-Za-z_-][A-Za-z0-9_-]*)['"]"#).expect("QUOTED_IDENT_RE"));
    for cap in CLASSLIST_RE.captures_iter(src) {
        for q in QUOTED_IDENT_RE.captures_iter(&cap[1]) {
            let tok = &q[1];
            if anchors.contains(tok) {
                out.insert(tok.to_string());
            }
        }
    }
}

fn extract_inline_scripts(html: &str) -> Vec<String> {
    static SCRIPT_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?is)<script\b[^>]*>(.*?)</script>").expect("SCRIPT_RE"));
    SCRIPT_RE
        .captures_iter(html)
        .filter_map(|c| {
            let body = c.get(1)?.as_str().trim();
            if body.is_empty() {
                None
            } else {
                Some(body.to_string())
            }
        })
        .collect()
}

fn walk_project_source_files(
    root: &Path,
    skip_canon: &Path,
    out: &mut Vec<PathBuf>,
    budget: &mut usize,
    truncated: &mut bool,
) {
    if *truncated {
        return;
    }
    let Ok(rd) = std::fs::read_dir(root) else {
        *truncated = true;
        return;
    };
    let mut entries: Vec<(String, PathBuf, bool)> = Vec::new();
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        entries.push((name, entry.path(), ft.is_dir()));
    }
    entries.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut subdirs = Vec::new();
    for (name, path, is_dir) in entries {
        if is_dir {
            if SKIP_DIRS.contains(&name.as_str())
                || PROJECT_SKIP_TOO.contains(&name.as_str())
                || name.starts_with('.')
            {
                continue;
            }
            if std::fs::canonicalize(&path).is_ok_and(|c| c == skip_canon) {
                continue;
            }
            subdirs.push(path);
        } else {
            let lower = name.to_ascii_lowercase();
            let relevant = lower.ends_with(".css")
                || PREPROCESSOR_EXTS.iter().any(|ext| lower.ends_with(ext))
                || JS_TS_EXTS.iter().any(|ext| lower.ends_with(ext));
            if relevant {
                if *budget == 0 {
                    *truncated = true;
                    return;
                }
                match std::fs::metadata(&path) {
                    Ok(m) if m.len() <= MAX_PROJECT_FILE_BYTES => {
                        out.push(path);
                        *budget = budget.saturating_sub(1);
                    }
                    _ => {
                        if lower.ends_with(".css")
                            || PREPROCESSOR_EXTS.iter().any(|ext| lower.ends_with(ext))
                        {
                            *truncated = true;
                        }
                    }
                }
            }
        }
    }
    for sub in subdirs {
        if *truncated {
            break;
        }
        walk_project_source_files(&sub, skip_canon, out, budget, truncated);
    }
}

struct InlinedBuiltSheet {
    inlined_content_start: usize,
    css_text: String,
    sheet_dir: PathBuf,
    sheet_label: String,
}

fn escape_closing_style_tags(css: &str) -> String {
    static CLOSE_STYLE_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?i)</style").expect("CLOSE_STYLE_RE"));
    if CLOSE_STYLE_RE.is_match(css) {
        CLOSE_STYLE_RE.replace_all(css, "<\\/style").into_owned()
    } else {
        css.to_string()
    }
}

fn escape_html_attr_value(val: &str) -> String {
    val.replace('&', "&amp;").replace('"', "&quot;")
}

fn is_active_stylesheet_rel(rel: &str) -> bool {
    let mut has_stylesheet = false;
    for tok in rel.split_ascii_whitespace() {
        if tok.eq_ignore_ascii_case("alternate") {
            return false;
        }
        if tok.eq_ignore_ascii_case("stylesheet") {
            has_stylesheet = true;
        }
    }
    has_stylesheet
}

/// Build an in-memory HTML page with every active local `<link rel="stylesheet">` (both relative
/// and web-root-relative against `rendered_root_canon`) inlined as `<style>...</style>` (preserving
/// `media` and `onload` attributes), returning the inlined HTML and metadata for every inlined link
/// + inline `<style>` block.
fn inline_rendered_page_stylesheets(
    html_source: &str,
    html_file: &Path,
    rendered_root_canon: &Path,
    refusals: &mut Vec<RenderedRefusal>,
    truncated: &mut bool,
    has_multi_theme_media: &mut bool,
) -> (String, Vec<InlinedBuiltSheet>) {
    let html_dir = html_file.parent().unwrap_or(rendered_root_canon);
    let idx = scan_html_source(html_source);

    // Collect local stylesheet `<link>` replacements:
    // `(full_start, full_end, open_tag, css_text, sheet_dir, label)`.
    let mut link_repls: Vec<(usize, usize, String, String, PathBuf, String)> = Vec::new();
    for el in &idx.elements {
        if el.tag_lower == "style" {
            if let Some(m) = el.attr("media") {
                if css_has_multi_theme_markers(&m.value) {
                    *has_multi_theme_media = true;
                }
            }
            continue;
        }
        if el.tag_lower != "link" {
            continue;
        }
        let is_stylesheet = el
            .attr("rel")
            .is_some_and(|a| is_active_stylesheet_rel(&a.value));
        if !is_stylesheet {
            continue;
        }
        let media_val = el.attr("media").map(|a| a.value.trim().to_string()).filter(|s| !s.is_empty());
        if let Some(ref m) = media_val {
            if css_has_multi_theme_markers(m) {
                *has_multi_theme_media = true;
            }
        }
        let onload_val = el.attr("onload").map(|a| a.value.trim().to_string()).filter(|s| !s.is_empty());
        let Some(href_attr) = el.attr("href") else {
            continue;
        };
        let href = href_attr.value.trim();
        let lower = href.to_ascii_lowercase();
        if href.is_empty()
            || lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("//")
            || lower.starts_with("data:")
        {
            continue;
        }
        let clean = href.split(['?', '#']).next().unwrap_or(href);
        let (base, rel_str) = if let Some(stripped) = clean.strip_prefix('/') {
            (rendered_root_canon, stripped)
        } else {
            (html_dir, clean)
        };
        if raw_traversal_hits_symlink(base, rel_str) {
            refusals.push(RenderedRefusal {
                built_sheet: href.to_string(),
                refusal: PathRefusal::Symlink(href.to_string()),
            });
            continue;
        }
        let lexical = lexical_normalize(&base.join(rel_str));
        if has_symlink_below_root(&lexical, rendered_root_canon) {
            refusals.push(RenderedRefusal {
                built_sheet: href.to_string(),
                refusal: PathRefusal::Symlink(href.to_string()),
            });
            continue;
        }
        if !lexical.starts_with(rendered_root_canon) {
            refusals.push(RenderedRefusal {
                built_sheet: href.to_string(),
                refusal: PathRefusal::OutsideRepo(href.to_string()),
            });
            continue;
        }
        let Ok(canon) = std::fs::canonicalize(&lexical) else {
            continue;
        };
        if !canon.starts_with(rendered_root_canon) {
            refusals.push(RenderedRefusal {
                built_sheet: href.to_string(),
                refusal: PathRefusal::OutsideRepo(href.to_string()),
            });
            continue;
        }
        if !std::fs::metadata(&canon).is_ok_and(|m| m.len() <= MAX_RENDERED_FILE_BYTES) {
            *truncated = true;
            continue;
        }
        let Ok(css_text) = std::fs::read_to_string(&canon) else {
            *truncated = true;
            continue;
        };
        let safe_css = escape_closing_style_tags(&css_text);
        let mut open_tag = String::from("<style");
        if let Some(ref m) = media_val {
            open_tag.push_str(" media=\"");
            open_tag.push_str(&escape_html_attr_value(m));
            open_tag.push('"');
        }
        if let Some(ref o) = onload_val {
            open_tag.push_str(" onload=\"");
            open_tag.push_str(&escape_html_attr_value(o));
            open_tag.push('"');
        }
        open_tag.push('>');
        let sheet_dir = canon.parent().unwrap_or(rendered_root_canon).to_path_buf();
        let label = canon.to_string_lossy().into_owned();
        link_repls.push((el.full_start, el.full_end, open_tag, safe_css, sheet_dir, label));
    }

    link_repls.sort_by_key(|r| r.0);

    // Build `inlined_html` forward while tracking exact offsets for both inlined `<link>`s
    // and pre-existing `<style>` blocks.
    let mut inlined = String::with_capacity(html_source.len() + 1024);
    let mut sheets: Vec<InlinedBuiltSheet> = Vec::new();
    let mut cursor = 0usize;
    let mut offset_delta: isize = 0;

    let mut style_iter = idx.style_blocks.iter().peekable();
    let html_label = html_file.to_string_lossy().into_owned();

    for (start, end, open_tag, css_text, sheet_dir, label) in link_repls {
        if start < cursor || end > html_source.len() {
            continue;
        }
        // Record any original `<style>` blocks ending before this `<link>`.
        while let Some(sb) = style_iter.peek() {
            if sb.content_end <= start {
                let adj_start = (sb.content_start as isize + offset_delta) as usize;
                sheets.push(InlinedBuiltSheet {
                    inlined_content_start: adj_start,
                    css_text: html_source[sb.content_start..sb.content_end].to_string(),
                    sheet_dir: html_dir.to_path_buf(),
                    sheet_label: html_label.clone(),
                });
                style_iter.next();
            } else {
                break;
            }
        }
        inlined.push_str(&html_source[cursor..start]);
        inlined.push_str(&open_tag);
        let content_start = inlined.len();
        inlined.push_str(&css_text);
        inlined.push_str("</style>");
        sheets.push(InlinedBuiltSheet {
            inlined_content_start: content_start,
            css_text: css_text.clone(),
            sheet_dir,
            sheet_label: label,
        });
        let old_len = (end - start) as isize;
        let new_len = (open_tag.len() + css_text.len() + "</style>".len()) as isize;
        offset_delta += new_len - old_len;
        cursor = end;
    }

    // Record any remaining original `<style>` blocks.
    for sb in style_iter {
        let adj_start = (sb.content_start as isize + offset_delta) as usize;
        sheets.push(InlinedBuiltSheet {
            inlined_content_start: adj_start,
            css_text: html_source[sb.content_start..sb.content_end].to_string(),
            sheet_dir: html_dir.to_path_buf(),
            sheet_label: html_label.clone(),
        });
    }

    inlined.push_str(&html_source[cursor..]);
    (inlined, sheets)
}

struct ParsedSourceCss {
    source: String,
    rules: Vec<CssRuleSpan>,
    /// 1-based `(start_line, end_line)` per rule in `rules`.
    rule_lines: Vec<(usize, usize)>,
    line_index: LineColIndex,
}

impl ParsedSourceCss {
    fn byte_offset_for_line_col(&self, orig_line: usize, orig_col_utf16: usize) -> Option<usize> {
        let line_start = *self.line_index.line_starts.get(orig_line)?;
        let line_end = self
            .line_index
            .line_starts
            .get(orig_line + 1)
            .copied()
            .unwrap_or(self.source.len());
        let slice = &self.source[line_start..line_end];
        let mut units = 0usize;
        for (rel_b, ch) in slice.char_indices() {
            if units >= orig_col_utf16 {
                return Some(line_start + rel_b);
            }
            units += ch.len_utf16();
        }
        Some(line_end)
    }
}

/// Confirm the built rule and source rule share at least one declaration property name
/// (guarding against stale or shifted source maps binding to an unrelated rule).
fn rules_share_declaration_property(built: &CssRuleSpan, src: &CssRuleSpan) -> bool {
    if built.decls.is_empty() || src.decls.is_empty() {
        return false;
    }
    built
        .decls
        .iter()
        .any(|bd| src.decls.iter().any(|sd| sd.prop_lower == bd.prop_lower))
}

/// Determine the governing repository root for containment checks.
/// Prefers the innermost package root (`package.json`) when it contains both
/// `rendered_root_canon` and every scanned target CSS file; otherwise falls back to the
/// enclosing `.git` root (for monorepos where compiled output and shared CSS live in
/// sibling packages).
fn resolve_repo_root(target_css_files: &[PathBuf], rendered_root_canon: &Path) -> PathBuf {
    let target_canons: Vec<PathBuf> = target_css_files
        .iter()
        .filter_map(|p| std::fs::canonicalize(p).ok())
        .collect();
    if let Some(first) = target_canons.first() {
        let first_str = first.to_string_lossy();
        let roots: Vec<PathBuf> = project_roots(&first_str)
            .into_iter()
            .filter_map(|r| std::fs::canonicalize(r).ok())
            .collect();
        // 1. Prefer innermost root that contains every target CSS file AND rendered_dir.
        for r in &roots {
            if rendered_root_canon.starts_with(r)
                && target_canons.iter().all(|tc| tc.starts_with(r))
            {
                return r.clone();
            }
        }
        // 2. Otherwise prefer innermost root containing every target CSS file
        //    (e.g. when `--rendered /tmp/out` lives outside the repo).
        for r in &roots {
            if target_canons.iter().all(|tc| tc.starts_with(r)) {
                return r.clone();
            }
        }
        if let Some(outermost) = roots.last() {
            return outermost.clone();
        }
        if let Some(parent) = first.parent() {
            return parent.to_path_buf();
        }
    }
    rendered_root_canon
        .parent()
        .and_then(|p| std::fs::canonicalize(p).ok())
        .unwrap_or_else(|| rendered_root_canon.to_path_buf())
}

/// Build the Tier 1 (`--rendered <dir>`, Source Map v3) CSS index for `target_css_files`.
pub fn build_rendered_css_index(
    rendered_dir: &Path,
    target_css_files: &[PathBuf],
) -> Result<RenderedCssIndex, String> {
    let (html_files, mut rendered_truncated) = walk_rendered_html(rendered_dir)?;
    let rendered_root_canon = std::fs::canonicalize(rendered_dir).map_err(|e| {
        format!(
            "cannot resolve --rendered directory {}: {e}",
            rendered_dir.display()
        )
    })?;
    let repo_root_canon = resolve_repo_root(target_css_files, &rendered_root_canon);
    let map_allowed_roots = vec![rendered_root_canon.clone(), repo_root_canon.clone()];

    // Pre-parse every scanned target source `.css` file.
    let mut parsed_targets: HashMap<PathBuf, ParsedSourceCss> = HashMap::new();
    for path in target_css_files {
        let Ok(canon) = std::fs::canonicalize(path) else {
            continue;
        };
        let Ok(source) = std::fs::read_to_string(&canon) else {
            continue;
        };
        let rules = parse_css_rules_spanned(&source, 0);
        let rule_lines = rules
            .iter()
            .map(|r| {
                let sl = line_of_offset(&source, r.rule_start);
                let el = line_of_offset(&source, r.rule_end.saturating_sub(1).max(r.rule_start));
                (sl, el)
            })
            .collect();
        let line_index = LineColIndex::new(&source);
        parsed_targets.insert(
            canon,
            ParsedSourceCss {
                source,
                rules,
                rule_lines,
                line_index,
            },
        );
    }

    // Walk project source files once for cross-sheet CSS, multi-theme, dynamic JS guards,
    // and repo-wide Tier 2 fingerprint uniqueness.
    let mut project_files = Vec::new();
    let mut budget = MAX_PROJECT_FILES;
    let mut project_walk_truncated = false;
    walk_project_source_files(
        &repo_root_canon,
        &rendered_root_canon,
        &mut project_files,
        &mut budget,
        &mut project_walk_truncated,
    );
    let mut project_css_sheets: Vec<(PathBuf, String)> = Vec::new();
    let mut project_preproc_texts: Vec<String> = Vec::new();
    let mut project_js_texts: Vec<String> = Vec::new();
    let mut project_has_multi_theme = false;
    for pf in &project_files {
        let lower = pf.to_string_lossy().to_ascii_lowercase();
        if lower.ends_with(".css") {
            if let (Ok(canon), Ok(text)) = (std::fs::canonicalize(pf), std::fs::read_to_string(pf))
            {
                if css_has_multi_theme_markers(&text) {
                    project_has_multi_theme = true;
                }
                project_css_sheets.push((canon, text));
            }
        } else if PREPROCESSOR_EXTS.iter().any(|ext| lower.ends_with(ext)) {
            if let Ok(text) = std::fs::read_to_string(pf) {
                if css_has_multi_theme_markers(&text) {
                    project_has_multi_theme = true;
                }
                project_preproc_texts.push(text);
            }
        } else if JS_TS_EXTS.iter().any(|ext| lower.ends_with(ext)) {
            if let Ok(text) = std::fs::read_to_string(pf) {
                project_js_texts.push(text);
            }
        }
    }

    // Build repo-wide Tier 2 fingerprint index: a fingerprint binds ONLY if it matches
    // exactly one source rule across ALL scanned target `.css` files, all other project
    // `.css` files, and all preprocessor stylesheets in the repository.
    enum FingerprintSlot {
        UniqueTarget(PathBuf, usize),
        Ambiguous(Vec<PathBuf>),
    }
    let mut fingerprint_index: HashMap<RuleFingerprint, FingerprintSlot> = HashMap::new();
    if !project_walk_truncated {
        for (canon, parsed) in &parsed_targets {
            for (r_idx, sr) in parsed.rules.iter().enumerate() {
                let Some(fp) = rule_fingerprint(sr) else {
                    continue;
                };
                match fingerprint_index.get_mut(&fp) {
                    None => {
                        fingerprint_index
                            .insert(fp, FingerprintSlot::UniqueTarget(canon.clone(), r_idx));
                    }
                    Some(slot) => match slot {
                        FingerprintSlot::UniqueTarget(prev, _) => {
                            let mut targets = vec![prev.clone()];
                            if !targets.contains(canon) {
                                targets.push(canon.clone());
                            }
                            *slot = FingerprintSlot::Ambiguous(targets);
                        }
                        FingerprintSlot::Ambiguous(targets) => {
                            if !targets.contains(canon) {
                                targets.push(canon.clone());
                            }
                        }
                    },
                }
            }
        }
        // Any collision with a non-target project `.css` file marks the fingerprint ambiguous.
        for (canon, text) in &project_css_sheets {
            if parsed_targets.contains_key(canon) {
                continue;
            }
            for sr in parse_css_rules_spanned(text, 0) {
                let Some(fp) = rule_fingerprint(&sr) else {
                    continue;
                };
                match fingerprint_index.get_mut(&fp) {
                    None => {
                        fingerprint_index.insert(fp, FingerprintSlot::Ambiguous(Vec::new()));
                    }
                    Some(slot) => {
                        let prev_targets = match slot {
                            FingerprintSlot::UniqueTarget(p, _) => vec![p.clone()],
                            FingerprintSlot::Ambiguous(v) => v.clone(),
                        };
                        *slot = FingerprintSlot::Ambiguous(prev_targets);
                    }
                }
            }
        }
        // Any collision with a preprocessor stylesheet (`.scss`, `.less`, etc.) also marks
        // the fingerprint ambiguous so a compiled preprocessor rule can never hijack a `.css` file.
        for text in &project_preproc_texts {
            for sr in parse_css_rules_spanned(text, 0) {
                let Some(fp) = rule_fingerprint(&sr) else {
                    continue;
                };
                if let Some(slot) = fingerprint_index.get_mut(&fp) {
                    let prev_targets = match slot {
                        FingerprintSlot::UniqueTarget(p, _) => vec![p.clone()],
                        FingerprintSlot::Ambiguous(v) => v.clone(),
                    };
                    *slot = FingerprintSlot::Ambiguous(prev_targets);
                }
            }
        }
    }

    let mut pages: Vec<RenderedPage> = Vec::with_capacity(html_files.len());
    let mut refusals: Vec<RenderedRefusal> = Vec::new();
    let mut all_rendered_css: Vec<String> = Vec::new();
    let mut per_target_rules: HashMap<PathBuf, Vec<MappedBuiltRule>> = HashMap::new();
    let mut per_target_refusals: HashMap<PathBuf, Vec<String>> = HashMap::new();

    // Cache decoded source maps per external `.css.map` canonical path.
    let mut map_cache: HashMap<PathBuf, Result<(SourceMapV3, PathBuf), PathRefusal>> =
        HashMap::new();

    for html_file in html_files {
        let Ok(html_source) = std::fs::read_to_string(&html_file) else {
            rendered_truncated = true;
            continue;
        };
        for script in extract_inline_scripts(&html_source) {
            project_js_texts.push(script);
        }
        let (inlined_html, sheets) = inline_rendered_page_stylesheets(
            &html_source,
            &html_file,
            &rendered_root_canon,
            &mut refusals,
            &mut rendered_truncated,
            &mut project_has_multi_theme,
        );
        let page_idx = pages.len();
        pages.push(RenderedPage {
            html_path: html_file.to_string_lossy().into_owned(),
            inlined_html,
        });

        for sheet in sheets {
            if css_has_multi_theme_markers(&sheet.css_text) {
                project_has_multi_theme = true;
            }
            all_rendered_css.push(sheet.css_text.clone());

            let Some(map_url) = extract_source_mapping_url(&sheet.css_text) else {
                // Tier 2 (no `sourceMappingURL`): exact normalized fingerprint matching,
                // binding ONLY when the fingerprint occurs once in the built sheet AND
                // matches exactly one source rule across the entire repository.
                if project_walk_truncated || fingerprint_index.is_empty() {
                    continue;
                }
                let built_rules = parse_css_rules_spanned(&sheet.css_text, 0);
                let mut built_fps: Vec<Option<RuleFingerprint>> =
                    Vec::with_capacity(built_rules.len());
                let mut built_fp_counts: HashMap<RuleFingerprint, usize> = HashMap::new();
                for br in &built_rules {
                    let fp = rule_fingerprint(br);
                    if let Some(ref f) = fp {
                        *built_fp_counts.entry(f.clone()).or_insert(0) += 1;
                    }
                    built_fps.push(fp);
                }
                for (br, fp_opt) in built_rules.iter().zip(built_fps.into_iter()) {
                    let Some(fp) = fp_opt else {
                        continue;
                    };
                    if built_fp_counts.get(&fp).copied().unwrap_or(0) != 1 {
                        continue;
                    }
                    match fingerprint_index.get(&fp) {
                        Some(FingerprintSlot::UniqueTarget(src_canon, src_rule_idx)) => {
                            let parsed = &parsed_targets[src_canon];
                            let sr = &parsed.rules[*src_rule_idx];
                            per_target_rules
                                .entry(src_canon.clone())
                                .or_default()
                                .push(MappedBuiltRule {
                                    page_idx,
                                    match_tier: MatchTier::Fingerprint,
                                    inlined_rule_start: sheet.inlined_content_start + br.rule_start,
                                    inlined_rule_end: sheet.inlined_content_start + br.rule_end,
                                    built_selector: br.selector.clone(),
                                    source_rule_start: sr.rule_start,
                                    source_rule_end: sr.rule_end,
                                    source_block_open: sr.block_open,
                                    source_block_close: sr.block_close,
                                });
                        }
                        Some(FingerprintSlot::Ambiguous(targets)) => {
                            for src_canon in targets {
                                let msg = format!(
                                    "ambiguous rendered CSS fingerprint for selector '{}' (multiple matching source rules)",
                                    br.selector
                                );
                                let entry = per_target_refusals.entry(src_canon.clone()).or_default();
                                if !entry.contains(&msg) {
                                    entry.push(msg);
                                }
                            }
                        }
                        None => {}
                    }
                }
                continue;
            };

            let loaded_map: Result<(SourceMapV3, PathBuf), PathRefusal> =
                if map_url.to_ascii_lowercase().starts_with("data:") {
                    parse_inline_source_map_uri(&map_url).map(|sm| (sm, sheet.sheet_dir.clone()))
                } else {
                    match resolve_external_map_path(
                        &map_url,
                        &sheet.sheet_dir,
                        &rendered_root_canon,
                        &map_allowed_roots,
                    ) {
                        Ok(map_canon) => {
                            let entry = map_cache.entry(map_canon.clone()).or_insert_with(|| {
                                let meta = std::fs::metadata(&map_canon)
                                    .map_err(|e| PathRefusal::Io(e.to_string()))?;
                                if meta.len() > MAX_SOURCEMAP_BYTES {
                                    return Err(PathRefusal::Io(
                                        "source map exceeds size cap".to_string(),
                                    ));
                                }
                                let text = std::fs::read_to_string(&map_canon)
                                    .map_err(|e| PathRefusal::Io(e.to_string()))?;
                                let sm = parse_source_map_v3(&text).map_err(PathRefusal::Io)?;
                                let dir = map_canon
                                    .parent()
                                    .unwrap_or(&rendered_root_canon)
                                    .to_path_buf();
                                Ok((sm, dir))
                            });
                            entry.clone()
                        }
                        Err(refusal) => Err(refusal),
                    }
                };

            let (source_map, map_dir) = match loaded_map {
                Ok(v) => v,
                Err(refusal) => {
                    refusals.push(RenderedRefusal {
                        built_sheet: sheet.sheet_label.clone(),
                        refusal,
                    });
                    continue;
                }
            };

            // Pre-resolve every `sources[]` entry with strict repo containment & symlink refusal.
            let mut resolved_sources: Vec<Result<PathBuf, PathRefusal>> =
                Vec::with_capacity(source_map.sources.len());
            for src_opt in &source_map.sources {
                match src_opt {
                    Some(raw) => {
                        let res = resolve_source_path(
                            raw,
                            source_map.source_root.as_deref(),
                            &map_dir,
                            &repo_root_canon,
                        );
                        if let Err(ref r) = res {
                            refusals.push(RenderedRefusal {
                                built_sheet: sheet.sheet_label.clone(),
                                refusal: r.clone(),
                            });
                        }
                        resolved_sources.push(res);
                    }
                    None => resolved_sources.push(Err(PathRefusal::InvalidUrl(
                        "null source entry".to_string(),
                    ))),
                }
            }

            let built_rules = parse_css_rules_spanned(&sheet.css_text, 0);
            let lc = LineColIndex::new(&sheet.css_text);

            for br in &built_rules {
                // Probe source map at selector start and declaration starts; require unambiguous
                // agreement on a single `(source_canon, source_rule_idx)` pair.
                let mut probe_offsets: Vec<usize> = vec![br.selector_start];
                for d in &br.decls {
                    probe_offsets.push(d.prop_start);
                }

                let mut matched_targets: Vec<(PathBuf, usize)> = Vec::new();
                for off in probe_offsets {
                    let (gl, gc) = lc.line_col(&sheet.css_text, off);
                    let Some((src_idx, orig_line, orig_col)) = source_map.lookup(gl, gc) else {
                        continue;
                    };
                    let Some(Ok(src_canon)) = resolved_sources.get(src_idx) else {
                        continue;
                    };
                    let Some(parsed) = parsed_targets.get(src_canon) else {
                        continue;
                    };
                    let target_line_1based = orig_line + 1;
                    let line_matches: Vec<usize> = parsed
                        .rule_lines
                        .iter()
                        .enumerate()
                        .filter_map(|(r_idx, &(sl, el))| {
                            if target_line_1based >= sl && target_line_1based <= el {
                                Some(r_idx)
                            } else {
                                None
                            }
                        })
                        .collect();
                    let chosen: Vec<usize> = if line_matches.len() > 1 {
                        if let Some(byte_off) = parsed.byte_offset_for_line_col(orig_line, orig_col)
                        {
                            let exact: Vec<usize> = line_matches
                                .iter()
                                .copied()
                                .filter(|&r_idx| {
                                    let r = &parsed.rules[r_idx];
                                    byte_off >= r.rule_start && byte_off <= r.rule_end
                                })
                                .collect();
                            if exact.len() == 1 {
                                exact
                            } else {
                                line_matches
                            }
                        } else {
                            line_matches
                        }
                    } else {
                        line_matches
                    };
                    for r_idx in chosen {
                        let pair = (src_canon.clone(), r_idx);
                        if !matched_targets.contains(&pair) {
                            matched_targets.push(pair);
                        }
                    }
                }

                if matched_targets.len() != 1 {
                    continue;
                }
                let (src_canon, src_rule_idx) = &matched_targets[0];
                let parsed = &parsed_targets[src_canon];
                let sr = &parsed.rules[*src_rule_idx];

                // Sanity check: built rule and source rule must share >= 1 declaration property
                // so a stale source map cannot bind to an unrelated rule.
                if !rules_share_declaration_property(br, sr) {
                    per_target_refusals
                        .entry(src_canon.clone())
                        .or_default()
                        .push(format!(
                            "source map line mismatch for selector '{}' (no overlapping declarations)",
                            sr.selector
                        ));
                    continue;
                }

                per_target_rules
                    .entry(src_canon.clone())
                    .or_default()
                    .push(MappedBuiltRule {
                        page_idx,
                        match_tier: MatchTier::SourceMap,
                        inlined_rule_start: sheet.inlined_content_start + br.rule_start,
                        inlined_rule_end: sheet.inlined_content_start + br.rule_end,
                        built_selector: br.selector.clone(),
                        source_rule_start: sr.rule_start,
                        source_rule_end: sr.rule_end,
                        source_block_open: sr.block_open,
                        source_block_close: sr.block_close,
                    });
            }
        }
    }

    // Build per-target `RenderedSourceBinding` records.
    let mut bindings: HashMap<PathBuf, RenderedSourceBinding> = HashMap::new();
    for (src_canon, parsed) in &parsed_targets {
        let mapped_rules = per_target_rules.remove(src_canon).unwrap_or_default();
        let refusal_reasons = per_target_refusals.remove(src_canon).unwrap_or_default();
        if mapped_rules.is_empty() && refusal_reasons.is_empty() {
            continue;
        }

        let mut page_indices: Vec<usize> = Vec::new();
        let mut mapped_rule_starts: HashSet<usize> = HashSet::new();
        let mut selector_overrides: HashMap<usize, Vec<String>> = HashMap::new();
        let mut closed_world_tokens: HashSet<String> = HashSet::new();

        for mr in &mapped_rules {
            if !page_indices.contains(&mr.page_idx) {
                page_indices.push(mr.page_idx);
            }
            mapped_rule_starts.insert(mr.source_rule_start);
            let entry = selector_overrides.entry(mr.source_rule_start).or_default();
            if !entry.contains(&mr.built_selector) {
                entry.push(mr.built_selector.clone());
            }
        }

        let all_anchors = extract_css_selector_anchors(&parsed.source);
        let mut open_world_tokens: HashSet<String> = HashSet::new();
        for js in &project_js_texts {
            find_dynamic_js_open_tokens(js, &all_anchors, &mut open_world_tokens);
        }
        for sr in &parsed.rules {
            if mapped_rule_starts.contains(&sr.rule_start) {
                for a in extract_single_selector_anchors(&sr.selector) {
                    if !open_world_tokens.contains(&a) {
                        closed_world_tokens.insert(a);
                    }
                }
            }
        }

        let mut other_css_sources: Vec<String> = project_css_sheets
            .iter()
            .filter(|(c, _)| c != src_canon)
            .map(|(_, text)| text.clone())
            .collect();
        // Exclude exact self sheets; include all rendered sheets so cross-sheet state-series
        // and custom-property references across compiled bundles remain visible.
        for rcss in &all_rendered_css {
            if rcss != &parsed.source {
                other_css_sources.push(rcss.clone());
            }
        }

        let bailout_reason = if rendered_truncated {
            Some(format!(
                "rendered directory truncated or incomplete (>{MAX_RENDERED_HTML} HTML pages or oversized/unreadable asset); cannot prove closed-world elements"
            ))
        } else {
            None
        };

        bindings.insert(
            src_canon.clone(),
            RenderedSourceBinding {
                css_canon: src_canon.clone(),
                page_indices,
                mapped_rules,
                mapped_rule_starts,
                selector_overrides,
                other_css_sources,
                project_has_multi_theme,
                closed_world_tokens,
                open_world_tokens,
                bailout_reason,
                refusal_reasons,
            },
        );
    }

    Ok(RenderedCssIndex {
        rendered_dir: rendered_root_canon,
        rendered_truncated,
        pages,
        bindings,
        refusals,
    })
}

/// Blank all built rules mapped to the target source `.css` inside `page.inlined_html`
/// for differential detector attribution (proving which findings on `page` come from `source`).
pub fn blank_mapped_rules_in_page(page: &RenderedPage, mapped_rules: &[MappedBuiltRule]) -> String {
    let mut spans: Vec<(usize, usize)> = mapped_rules
        .iter()
        .filter(|m| m.inlined_rule_start < m.inlined_rule_end && m.inlined_rule_end <= page.inlined_html.len())
        .map(|m| (m.inlined_rule_start, m.inlined_rule_end))
        .collect();
    if spans.is_empty() {
        return page.inlined_html.clone();
    }
    spans.sort_by(|a, b| b.0.cmp(&a.0));
    spans.dedup();
    let mut out = page.inlined_html.clone();
    let mut last_start = out.len();
    for (s, e) in spans {
        if e <= last_start {
            out.replace_range(s..e, "");
            last_start = s;
        }
    }
    out
}

/// Splice candidate source `.css` edits (`rule_edits`) into the corresponding mapped built
/// rule spans inside `page.inlined_html` for apples-to-apples in-memory post-edit verification.
pub fn splice_source_edits_into_page(
    page: &RenderedPage,
    source_css: &str,
    mapped_rules: &[MappedBuiltRule],
    rule_edits: &[SpanEdit],
) -> String {
    let mut repls: Vec<(usize, usize, String)> = Vec::new();
    for mr in mapped_rules {
        if mr.inlined_rule_start >= mr.inlined_rule_end
            || mr.inlined_rule_end > page.inlined_html.len()
            || mr.source_block_open > mr.source_block_close
            || mr.source_block_close >= source_css.len()
        {
            continue;
        }
        let whole_deleted = rule_edits
            .iter()
            .any(|e| e.replacement.is_empty() && e.start <= mr.source_rule_start && e.end >= mr.source_rule_end);
        if whole_deleted {
            repls.push((mr.inlined_rule_start, mr.inlined_rule_end, String::new()));
            continue;
        }
        // Apply any edits inside this source rule's `{ ... }` block (or selector header when
        // the built selector is identical to the source selector).
        let block_slice = &source_css[mr.source_block_open..=mr.source_block_close];
        let local_block_edits: Vec<SpanEdit> = rule_edits
            .iter()
            .filter(|e| e.start >= mr.source_block_open && e.end <= mr.source_block_close + 1)
            .map(|e| SpanEdit {
                start: e.start - mr.source_block_open,
                end: e.end - mr.source_block_open,
                replacement: e.replacement.clone(),
                rule: e.rule.clone(),
                line: e.line,
                action: e.action.clone(),
                detail: e.detail.clone(),
            })
            .collect();
        let local_sel_edits: Vec<SpanEdit> = rule_edits
            .iter()
            .filter(|e| e.start >= mr.source_rule_start && e.end <= mr.source_block_open)
            .map(|e| SpanEdit {
                start: e.start - mr.source_rule_start,
                end: e.end - mr.source_rule_start,
                replacement: e.replacement.clone(),
                rule: e.rule.clone(),
                line: e.line,
                action: e.action.clone(),
                detail: e.detail.clone(),
            })
            .collect();
        if local_block_edits.is_empty() && local_sel_edits.is_empty() {
            continue;
        }
        let rewritten_block = if local_block_edits.is_empty() {
            block_slice.to_string()
        } else {
            apply_span_edits(block_slice, local_block_edits).0
        };
        let rewritten_selector = if !local_sel_edits.is_empty()
            && mr.source_rule_start < mr.source_block_open
            && source_css[mr.source_rule_start..mr.source_block_open].trim() == mr.built_selector
        {
            apply_span_edits(
                &source_css[mr.source_rule_start..mr.source_block_open],
                local_sel_edits,
            )
            .0
            .trim()
            .to_string()
        } else {
            mr.built_selector.clone()
        };
        let built_replacement = format!("{rewritten_selector} {rewritten_block}");
        repls.push((mr.inlined_rule_start, mr.inlined_rule_end, built_replacement));
    }

    if repls.is_empty() {
        return page.inlined_html.clone();
    }
    repls.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = page.inlined_html.clone();
    let mut last_start = out.len();
    for (s, e, rep) in repls {
        if e <= last_start {
            out.replace_range(s..e, &rep);
            last_start = s;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn mk_tmp(label: &str) -> PathBuf {
        let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "impeccable-rendered-test-{}-{}-{n}",
            std::process::id(),
            label
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::canonicalize(&dir).unwrap()
    }

    #[test]
    fn base64_decoder_handles_standard_and_padded_inputs() {
        assert_eq!(decode_base64("SGVsbG8=").unwrap(), b"Hello");
        assert_eq!(decode_base64("eyJ2ZXJzaW9uIjozfQ==").unwrap(), b"{\"version\":3}");
        assert_eq!(decode_base64("  SGVs\nbG8= ").unwrap(), b"Hello");
        assert!(decode_base64("!!!").is_err());
    }

    #[test]
    fn sourcemap_v3_vlq_decodes_multi_line_and_multi_source() {
        // Line 0 col 0 -> src 0 line 0 col 0 (AAAA)
        // Line 1 col 0 -> src 0 line 4 col 0 (AAIA)
        // Line 1 col 10 -> src 1 line 0 col 2 (UCJE -> delta gen_col=+10 [U], src=+1 [C], orig_line=-4 [J], orig_col=+2 [E])
        let sm_json = r#"{
            "version": 3,
            "sources": ["../src/a.css", "../src/b.css"],
            "mappings": "AAAA;AAIA,UCJE"
        }"#;
        let sm = parse_source_map_v3(sm_json).unwrap();
        assert_eq!(sm.lookup(0, 0), Some((0, 0, 0)));
        assert_eq!(sm.lookup(1, 0), Some((0, 4, 0)));
        assert_eq!(sm.lookup(1, 5), Some((0, 4, 0)));
        assert_eq!(sm.lookup(1, 10), Some((1, 0, 2)));
        assert_eq!(sm.lookup(1, 20), Some((1, 0, 2)));
        assert_eq!(sm.lookup(2, 0), None);
    }

    #[test]
    fn extract_source_mapping_url_prefers_last_comment() {
        let css = "/*# sourceMappingURL=first.map */\n.a { color: red; }\n/*# sourceMappingURL=bundle.css.map */";
        assert_eq!(
            extract_source_mapping_url(css).as_deref(),
            Some("bundle.css.map")
        );
    }

    #[test]
    fn inline_base64_source_map_parses() {
        // `{"version":3,"sources":["../src/home.css"],"mappings":"AAAA"}`
        let b64 = "eyJ2ZXJzaW9uIjozLCJzb3VyY2VzIjpbIi4uL3NyYy9ob21lLmNzcyJdLCJtYXBwaW5ncyI6IkFBQUEifQ==";
        let uri = format!("data:application/json;charset=utf-8;base64,{b64}");
        let sm = parse_inline_source_map_uri(&uri).unwrap();
        assert_eq!(sm.sources, vec![Some("../src/home.css".to_string())]);
        assert_eq!(sm.lookup(0, 0), Some((0, 0, 0)));
    }

    #[test]
    fn refuses_source_map_pointing_outside_repo() {
        let outer = mk_tmp("outside-repo");
        let repo = outer.join("repo");
        let dist = repo.join("dist");
        let src = repo.join("src");
        fs::create_dir_all(&dist).unwrap();
        fs::create_dir_all(&src).unwrap();

        // A real file sitting OUTSIDE `repo`.
        let outside_css = outer.join("secret.css");
        fs::write(&outside_css, ".hero { background-image: linear-gradient(#000, #fff); }\n").unwrap();
        let outside_map = outer.join("evil.css.map");
        fs::write(&outside_map, r#"{"version":3,"sources":["secret.css"],"mappings":"AAAA"}"#).unwrap();

        // External `.css.map` escaping outside repo root.
        let res_map = resolve_external_map_path(
            "../../evil.css.map",
            &dist,
            &dist,
            &[dist.clone(), repo.clone()],
        );
        assert!(matches!(res_map, Err(PathRefusal::OutsideRepo(_))), "got {res_map:?}");

        // Source entry inside `.css.map` escaping outside repo root.
        let res_src = resolve_source_path("../../secret.css", None, &dist, &repo);
        assert!(matches!(res_src, Err(PathRefusal::OutsideRepo(_))), "got {res_src:?}");

        // Absolute `file://` source entry escaping outside repo root.
        let file_uri = format!("file://{}", outside_css.display());
        let res_abs = resolve_source_path(&file_uri, None, &dist, &repo);
        assert!(matches!(res_abs, Err(PathRefusal::OutsideRepo(_))), "got {res_abs:?}");

        let _ = fs::remove_dir_all(&outer);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_source_map_and_sources_through_symlinks() {
        use std::os::unix::fs::symlink;

        let outer = mk_tmp("symlink-refusal");
        let repo = outer.join("repo");
        let dist = repo.join("dist");
        let src = repo.join("src");
        fs::create_dir_all(&dist).unwrap();
        fs::create_dir_all(&src).unwrap();

        let real_css = src.join("real.css");
        fs::write(&real_css, ".hero { letter-spacing: -0.1em; }\n").unwrap();
        let real_map = dist.join("real.css.map");
        fs::write(&real_map, r#"{"version":3,"sources":["../src/real.css"],"mappings":"AAAA"}"#).unwrap();

        // 1. Symlinked `.css.map` file inside `dist` (even pointing inside repo).
        let link_map = dist.join("linked.css.map");
        symlink(&real_map, &link_map).unwrap();
        let res_link_map = resolve_external_map_path(
            "linked.css.map",
            &dist,
            &dist,
            &[dist.clone(), repo.clone()],
        );
        assert!(
            matches!(res_link_map, Err(PathRefusal::Symlink(_))),
            "expected Symlink refusal for linked .css.map, got {res_link_map:?}"
        );

        // 2. Symlinked source `.css` file inside `src`.
        let link_css = src.join("linked.css");
        symlink(&real_css, &link_css).unwrap();
        let res_link_src = resolve_source_path("../src/linked.css", None, &dist, &repo);
        assert!(
            matches!(res_link_src, Err(PathRefusal::Symlink(_))),
            "expected Symlink refusal for linked source .css, got {res_link_src:?}"
        );

        // 3. Symlinked intermediate directory inside `repo` pointing outside repo.
        let outside_dir = outer.join("outside");
        fs::create_dir_all(&outside_dir).unwrap();
        fs::write(outside_dir.join("escape.css"), ".x { color: red; }\n").unwrap();
        symlink(&outside_dir, src.join("escape-dir")).unwrap();
        let res_link_dir = resolve_source_path("../src/escape-dir/escape.css", None, &dist, &repo);
        assert!(
            matches!(res_link_dir, Err(PathRefusal::Symlink(_))),
            "expected Symlink refusal for linked directory, got {res_link_dir:?}"
        );

        let _ = fs::remove_dir_all(&outer);
    }

    #[test]
    fn refuses_preprocessor_source_entries() {
        let repo = mk_tmp("preproc");
        let dist = repo.join("dist");
        fs::create_dir_all(&dist).unwrap();
        let res = resolve_source_path("../src/app.scss", None, &dist, &repo);
        assert!(matches!(res, Err(PathRefusal::Preprocessor(_))));
        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn builds_index_with_root_relative_astro_link_and_sourcemap() {
        let repo = mk_tmp("astro-root-rel");
        fs::write(repo.join("package.json"), r#"{"name":"demo"}"#).unwrap();
        let src_styles = repo.join("src").join("styles");
        let dist_blog = repo.join("dist").join("blog");
        let dist_astro = repo.join("dist").join("_astro");
        fs::create_dir_all(&src_styles).unwrap();
        fs::create_dir_all(&dist_blog).unwrap();
        fs::create_dir_all(&dist_astro).unwrap();

        let src_css = src_styles.join("home.css");
        fs::write(
            &src_css,
            ".hero-grid {\n  background-image: linear-gradient(to right, rgba(255,255,255,0.06) 1px, transparent 1px), linear-gradient(to bottom, rgba(255,255,255,0.06) 1px, transparent 1px);\n  background-size: 40px 40px;\n}\n",
        )
        .unwrap();

        let built_css = dist_astro.join("home.abc.css");
        fs::write(
            &built_css,
            ".hero-grid{background-image:linear-gradient(to right,rgba(255,255,255,.06) 1px,transparent 1px),linear-gradient(to bottom,rgba(255,255,255,.06) 1px,transparent 1px);background-size:40px 40px}\n/*# sourceMappingURL=home.abc.css.map */\n",
        )
        .unwrap();
        let built_map = dist_astro.join("home.abc.css.map");
        fs::write(
            &built_map,
            r#"{"version":3,"sources":["../../src/styles/home.css"],"mappings":"AAAA"}"#,
        )
        .unwrap();

        // Nested page linking web-root-relative `/_astro/home.abc.css`.
        fs::write(
            dist_blog.join("index.html"),
            r#"<!doctype html><html><head><link rel="stylesheet" href="/_astro/home.abc.css"></head><body style="background:#0b0f19"><div class="hero-grid"></div></body></html>"#,
        )
        .unwrap();

        let idx = build_rendered_css_index(&repo.join("dist"), &[src_css.clone()]).unwrap();
        assert!(!idx.rendered_truncated);
        assert_eq!(idx.pages.len(), 1);
        assert!(idx.refusals.is_empty(), "unexpected refusals: {:?}", idx.refusals);
        let binding = idx
            .bindings
            .get(&fs::canonicalize(&src_css).unwrap())
            .expect("expected binding for home.css");
        assert_eq!(binding.mapped_rules.len(), 1);
        assert!(binding.mapped_rule_starts.contains(&0));
        assert!(binding.closed_world_tokens.contains("hero-grid"));

        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn walker_is_sorted_skips_git_and_node_modules_and_enforces_caps() {
        let dir = mk_tmp("walker-caps");
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::create_dir_all(dir.join("node_modules/pkg")).unwrap();
        fs::create_dir_all(dir.join("build")).unwrap();
        fs::create_dir_all(dir.join("assets")).unwrap();
        fs::write(dir.join(".git/ignored.html"), "<html></html>").unwrap();
        fs::write(dir.join("node_modules/pkg/ignored.html"), "<html></html>").unwrap();
        fs::write(dir.join("build/route.html"), "<html><body>build route</body></html>").unwrap();
        fs::write(dir.join("z.html"), "<html></html>").unwrap();
        fs::write(dir.join("a.html"), "<html></html>").unwrap();
        fs::write(dir.join("assets/site.css"), ".a { color: red; }").unwrap();

        let (files, truncated) = walk_rendered_html(&dir).unwrap();
        assert!(!truncated);
        let names: Vec<String> = files
            .iter()
            .map(|p| p.strip_prefix(&dir).unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["a.html", "z.html", "build/route.html"]);

        // Exact 250 HTML files + non-HTML assets dir must NOT trigger truncation.
        let cap_dir = mk_tmp("walker-exact-250");
        fs::create_dir_all(cap_dir.join("assets")).unwrap();
        fs::write(cap_dir.join("assets/a.css"), ".a{}").unwrap();
        for i in 0..MAX_RENDERED_HTML {
            fs::write(cap_dir.join(format!("p-{i:03}.html")), "<html></html>").unwrap();
        }
        let (f250, trunc250) = walk_rendered_html(&cap_dir).unwrap();
        assert_eq!(f250.len(), MAX_RENDERED_HTML);
        assert!(!trunc250, "exact cap with assets dir must not truncate");

        // Adding a 251st HTML file MUST trigger truncation.
        fs::write(cap_dir.join("p-999.html"), "<html></html>").unwrap();
        let (f251, trunc251) = walk_rendered_html(&cap_dir).unwrap();
        assert_eq!(f251.len(), MAX_RENDERED_HTML);
        assert!(trunc251, "251 HTML files must trigger truncation");

        // Oversized HTML file (> 2 MB) MUST trigger truncation.
        let big_dir = mk_tmp("walker-oversized");
        fs::write(big_dir.join("ok.html"), "<html></html>").unwrap();
        let big_bytes = vec![b'a'; (MAX_RENDERED_FILE_BYTES as usize) + 64];
        fs::write(big_dir.join("huge.html"), &big_bytes).unwrap();
        let (fbig, truncbig) = walk_rendered_html(&big_dir).unwrap();
        assert_eq!(fbig.len(), 1);
        assert!(truncbig, "oversized HTML file must mark rendered dir truncated");

        // Missing path and non-directory path must error loudly.
        assert!(walk_rendered_html(&dir.join("does-not-exist")).is_err());
        assert!(walk_rendered_html(&dir.join("a.html")).is_err());

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&cap_dir);
        let _ = fs::remove_dir_all(&big_dir);
    }

    #[test]
    fn stale_source_map_with_mismatched_property_is_refused() {
        let repo = mk_tmp("stale-map");
        fs::write(repo.join("package.json"), r#"{"name":"stale"}"#).unwrap();
        let src_dir = repo.join("src");
        let dist_dir = repo.join("dist");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dist_dir).unwrap();

        let src_css = src_dir.join("home.css");
        fs::write(&src_css, ".unrelated {\n  display: flex;\n  gap: 12px;\n}\n").unwrap();
        fs::write(
            dist_dir.join("bundle.css"),
            ".hero-title{letter-spacing:-0.12em}\n/*# sourceMappingURL=bundle.css.map */\n",
        )
        .unwrap();
        fs::write(
            dist_dir.join("bundle.css.map"),
            r#"{"version":3,"sources":["../src/home.css"],"mappings":"AAAA"}"#,
        )
        .unwrap();
        fs::write(
            dist_dir.join("index.html"),
            r#"<!doctype html><html><head><link rel="stylesheet" href="bundle.css"></head><body><h1 class="hero-title">Hello</h1></body></html>"#,
        )
        .unwrap();

        let idx = build_rendered_css_index(&dist_dir, &[src_css.clone()]).unwrap();
        let binding = idx
            .bindings
            .get(&fs::canonicalize(&src_css).unwrap())
            .expect("expected binding record carrying stale-map refusal");
        assert!(binding.mapped_rules.is_empty());
        assert!(
            binding
                .refusal_reasons
                .iter()
                .any(|r| r.contains("no overlapping declarations")),
            "expected property-mismatch refusal, got {:?}",
            binding.refusal_reasons
        );
        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn minified_source_css_disambiguates_same_line_rules_by_column() {
        let repo = mk_tmp("same-line-src");
        fs::write(repo.join("package.json"), r#"{"name":"min"}"#).unwrap();
        let src_dir = repo.join("src");
        let dist_dir = repo.join("dist");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dist_dir).unwrap();

        // Two rules on line 0: `.a{color:red}` (cols 0..13), `.b{letter-spacing:-0.12em}` (col 14).
        let src_css = src_dir.join("min.css");
        fs::write(&src_css, ".a{color:red} .b{letter-spacing:-0.12em}\n").unwrap();
        // Built rule maps gen (0, 0) -> src 0 line 0 col 14 (`AAAc`: 0,0,0,14 => VLQ 14*2 = 28 -> 'c').
        fs::write(
            dist_dir.join("bundle.css"),
            ".b{letter-spacing:-0.12em}\n/*# sourceMappingURL=bundle.css.map */\n",
        )
        .unwrap();
        fs::write(
            dist_dir.join("bundle.css.map"),
            r#"{"version":3,"sources":["../src/min.css"],"mappings":"AAAc"}"#,
        )
        .unwrap();
        fs::write(
            dist_dir.join("index.html"),
            r#"<!doctype html><html><head><link rel="stylesheet" href="bundle.css"></head><body><h1 class="b">Hi</h1></body></html>"#,
        )
        .unwrap();

        let idx = build_rendered_css_index(&dist_dir, &[src_css.clone()]).unwrap();
        let binding = idx
            .bindings
            .get(&fs::canonicalize(&src_css).unwrap())
            .expect("expected binding");
        assert_eq!(binding.mapped_rules.len(), 1);
        assert_eq!(binding.mapped_rules[0].source_rule_start, 14);
        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn dynamic_js_and_inline_script_mark_tokens_open_world() {
        let anchors: HashSet<String> = ["card-glow", "hero-title", "static-only"]
            .into_iter()
            .map(String::from)
            .collect();
        let mut open = HashSet::new();
        find_dynamic_js_open_tokens(
            "const cls = `card-${kind}`; el.classList.toggle('hero-title');",
            &anchors,
            &mut open,
        );
        assert!(open.contains("card-glow"));
        assert!(open.contains("hero-title"));
        assert!(!open.contains("static-only"));

        let mut open2 = HashSet::new();
        find_dynamic_js_open_tokens("el.className = 'card-' + variant;", &anchors, &mut open2);
        assert!(open2.contains("card-glow"));
    }

    #[test]
    fn fingerprint_normalization_handles_minification_without_false_equivalences() {
        // Combinators & attribute quotes normalize; descendant space & class case preserved.
        assert_eq!(
            normalize_selector(".card > .title, .hero + .sub"),
            ".card>.title,.hero+.sub"
        );
        assert_eq!(
            normalize_selector("a[data-x = 'hero']"),
            r#"a[data-x="hero"]"#
        );
        assert_ne!(
            normalize_selector(".card [data-active]"),
            normalize_selector(".card[data-active]")
        );
        assert_ne!(normalize_selector(".HeroTitle"), normalize_selector(".herotitle"));

        // Value normalization: whitespace, 0.x -> .x, -0.x -> -.x, 0px -> 0, #fff -> #ffffff.
        assert_eq!(
            normalize_css_value(
                "linear-gradient(to right, rgba(255, 255, 255, 0.06) 1px, transparent 1px)"
            ),
            normalize_css_value(
                "linear-gradient(to right,rgba(255,255,255,.06) 1px,transparent 1px)"
            )
        );
        assert_eq!(normalize_css_value("-0.12em"), normalize_css_value("-.12em"));
        assert_eq!(
            normalize_css_value("0px 0px 24px 0px rgba(56, 189, 248, 0.55)"),
            normalize_css_value("0 0 24px 0 rgba(56,189,248,.55)")
        );
        assert_eq!(
            normalize_css_value("linear-gradient(135deg, #38BDF8, #FFF)"),
            normalize_css_value("linear-gradient(135deg,#38bdf8,#ffffff)")
        );
        // Must NOT mangle `10.06`, `10px`, custom property case, or quoted strings.
        assert_eq!(normalize_css_value("10.06px"), "10.06px");
        assert_eq!(normalize_css_value("10px"), "10px");
        assert_eq!(normalize_css_value("var(--HeroAccent)"), "var(--HeroAccent)");
        assert_ne!(normalize_css_value("var(--HeroAccent)"), normalize_css_value("var(--heroaccent)"));
        assert_eq!(normalize_css_value("content: '0px #FFF'"), r#"content: "0px #FFF""#);

        // Tag-only rules return None (never match by fingerprint).
        let tag_rules = parse_css_rules_spanned("h1 { letter-spacing: -0.12em; }", 0);
        assert!(rule_fingerprint(&tag_rules[0]).is_none());
    }

    #[test]
    fn tier2_binds_unique_fingerprint_and_skips_ambiguous_or_preproc_collisions() {
        // 1. Unique fingerprint across minified built CSS (no source map).
        let repo = mk_tmp("tier2-unique");
        fs::write(repo.join("package.json"), r#"{"name":"t2-unique"}"#).unwrap();
        let src_dir = repo.join("src");
        let dist_dir = repo.join("dist");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dist_dir).unwrap();

        let src_css = src_dir.join("landing.css");
        fs::write(
            &src_css,
            ".hero-title {\n  font-size: 56px;\n  letter-spacing: -0.12em;\n  color: #FFF;\n}\n",
        )
        .unwrap();
        fs::write(
            dist_dir.join("bundle.css"),
            ".hero-title{font-size:56px;letter-spacing:-.12em;color:#ffffff}\n",
        )
        .unwrap();
        fs::write(
            dist_dir.join("index.html"),
            r#"<!doctype html><html><head><link rel="stylesheet" href="bundle.css"></head><body><h1 class="hero-title">Observe Faster With Deterministic Precision</h1></body></html>"#,
        )
        .unwrap();

        let idx = build_rendered_css_index(&dist_dir, &[src_css.clone()]).unwrap();
        let binding = idx
            .bindings
            .get(&fs::canonicalize(&src_css).unwrap())
            .expect("expected Tier 2 binding");
        assert_eq!(binding.mapped_rules.len(), 1);
        assert_eq!(binding.mapped_rules[0].match_tier, MatchTier::Fingerprint);

        // 2. Adding a second `.css` file (or `.scss` file) with the identical rule MUST make it ambiguous!
        let dup_css = src_dir.join("other.css");
        fs::write(
            &dup_css,
            ".hero-title {\n  font-size: 56px;\n  letter-spacing: -0.12em;\n  color: #ffffff;\n}\n",
        )
        .unwrap();
        // Even when only `src_css` is in target_css_files, repo-wide uniqueness catches `other.css`!
        let idx_amb = build_rendered_css_index(&dist_dir, &[src_css.clone()]).unwrap();
        let amb_binding = idx_amb.bindings.get(&fs::canonicalize(&src_css).unwrap());
        assert!(
            amb_binding.is_none_or(|b| b.mapped_rules.is_empty()),
            "ambiguous fingerprint across repo must bind 0 rules: {amb_binding:?}"
        );

        // 3. Remove `other.css` and add `.scss` collision -> still ambiguous (0 bound rules)!
        let _ = fs::remove_file(&dup_css);
        fs::write(
            src_dir.join("brand.scss"),
            ".hero-title {\n  font-size: 56px;\n  letter-spacing: -0.12em;\n  color: #fff;\n}\n",
        )
        .unwrap();
        let idx_scss = build_rendered_css_index(&dist_dir, &[src_css.clone()]).unwrap();
        let scss_binding = idx_scss.bindings.get(&fs::canonicalize(&src_css).unwrap());
        assert!(
            scss_binding.is_none_or(|b| b.mapped_rules.is_empty()),
            "collision with .scss file must prevent Tier 2 binding: {scss_binding:?}"
        );

        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn tier2_never_bypasses_refused_sourcemap() {
        let outer = mk_tmp("tier2-no-bypass");
        let repo = outer.join("repo");
        let src_dir = repo.join("src");
        let dist_dir = repo.join("dist");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dist_dir).unwrap();
        fs::write(repo.join("package.json"), r#"{"name":"no-bypass"}"#).unwrap();

        let src_css = src_dir.join("home.css");
        fs::write(&src_css, ".hero-title {\n  font-size: 56px;\n  letter-spacing: -0.12em;\n}\n").unwrap();
        // Built sheet has identical fingerprint to `src/home.css`, BUT carries a refused sourceMappingURL!
        fs::write(
            dist_dir.join("bundle.css"),
            ".hero-title{font-size:56px;letter-spacing:-.12em}\n/*# sourceMappingURL=../../evil.map */\n",
        )
        .unwrap();
        fs::write(
            dist_dir.join("index.html"),
            r#"<!doctype html><html><head><link rel="stylesheet" href="bundle.css"></head><body><h1 class="hero-title">Observe Faster With Deterministic Precision</h1></body></html>"#,
        )
        .unwrap();

        let idx = build_rendered_css_index(&dist_dir, &[src_css.clone()]).unwrap();
        assert!(!idx.refusals.is_empty());
        assert!(
            idx.bindings
                .get(&fs::canonicalize(&src_css).unwrap())
                .is_none_or(|b| b.mapped_rules.is_empty()),
            "refused sourceMappingURL must never fall back to Tier 2"
        );
        let _ = fs::remove_dir_all(&outer);
    }

    #[test]
    fn inline_preserves_media_skips_alternate_escapes_style_and_flags_oversized_css() {
        let repo = mk_tmp("media-and-caps");
        fs::write(repo.join("package.json"), r#"{"name":"media-caps"}"#).unwrap();
        let src_dir = repo.join("src");
        let dist_dir = repo.join("dist");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dist_dir).unwrap();

        let src_css = src_dir.join("main.css");
        fs::write(&src_css, ".hero-title {\n  font-size: 56px;\n  letter-spacing: -0.12em;\n}\n")
            .unwrap();
        fs::write(
            dist_dir.join("main.css"),
            "/* </STYLE> */\n.hero-title{font-size:56px;letter-spacing:-.12em}\n",
        )
        .unwrap();
        fs::write(dist_dir.join("print.css"), ".print-only{letter-spacing:-0.12em}\n").unwrap();
        fs::write(dist_dir.join("dark.css"), ".hero-title{color:#fff}\n").unwrap();
        fs::write(dist_dir.join("alt.css"), ".alt-only{letter-spacing:-0.12em}\n").unwrap();
        fs::write(
            dist_dir.join("index.html"),
            r#"<!doctype html><html><head>
<link rel="stylesheet" href="main.css">
<link rel="stylesheet" media="print" href="print.css">
<link rel="stylesheet" media="(prefers-color-scheme: dark)" href="dark.css">
<link rel="alternate stylesheet" href="alt.css">
</head><body><h1 class="hero-title">Observe Faster With Deterministic Precision</h1></body></html>"#,
        )
        .unwrap();

        let idx = build_rendered_css_index(&dist_dir, &[src_css.clone()]).unwrap();
        assert!(!idx.rendered_truncated);
        let inlined = &idx.pages[0].inlined_html;
        assert!(inlined.contains(r#"<style media="print">"#), "{inlined}");
        assert!(
            inlined.contains(r#"<style media="(prefers-color-scheme: dark)">"#),
            "{inlined}"
        );
        assert!(!inlined.contains(".alt-only"), "alternate stylesheet must not be inlined: {inlined}");
        assert!(!inlined.contains("</STYLE>"), "uppercase </STYLE> must be escaped: {inlined}");
        assert!(inlined.contains("<\\/style>"), "{inlined}");

        let binding = idx
            .bindings
            .get(&fs::canonicalize(&src_css).unwrap())
            .expect("expected binding for main.css");
        assert!(
            binding.project_has_multi_theme,
            "link media=(prefers-color-scheme: dark) must set project_has_multi_theme"
        );

        // Oversized built CSS (> MAX_RENDERED_FILE_BYTES) must fail-closed by setting rendered_truncated.
        let huge_css = vec![b' '; (MAX_RENDERED_FILE_BYTES as usize) + 64];
        fs::write(dist_dir.join("huge.css"), &huge_css).unwrap();
        fs::write(
            dist_dir.join("index.html"),
            r#"<!doctype html><html><head><link rel="stylesheet" href="main.css"><link rel="stylesheet" href="huge.css"></head><body><h1 class="hero-title">Observe Faster With Deterministic Precision</h1></body></html>"#,
        )
        .unwrap();
        let idx_trunc = build_rendered_css_index(&dist_dir, &[src_css.clone()]).unwrap();
        assert!(idx_trunc.rendered_truncated, "oversized linked CSS must mark rendered_truncated");
        let b_trunc = idx_trunc
            .bindings
            .get(&fs::canonicalize(&src_css).unwrap())
            .expect("expected binding");
        assert!(b_trunc.bailout_reason.is_some());

        let _ = fs::remove_dir_all(&repo);
    }
}
