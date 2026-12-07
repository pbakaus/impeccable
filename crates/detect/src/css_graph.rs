//! Static project CSS-consumer graph for standalone `.css` files (REN-2876 Phase 1).
//!
//! Pairs standalone `.css` files (CSS Modules `*.module.css` and direct component/page
//! CSS imports in `.jsx`, `.tsx`, `.astro`, `.vue`, `.svelte`) with synthesized static
//! HTML documents representing their importing components/pages, plus project-wide
//! closed-world / cross-sheet / multi-theme metadata.
//!
//! Strictly offline, bounded (same limits as [`crate::project_tokens`]), and NEVER used
//! by the per-file edit hook (`crates/hook`).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use once_cell::sync::Lazy;
use regex::Regex;

use crate::file_system::{resolve_import, SKIP_DIRS};
use crate::jsp;
use crate::project_tokens::project_roots;

const MAX_PROJECT_FILES: usize = 2000;
const MAX_FILE_BYTES: u64 = 512 * 1024;
const SKIP_TOO: &[&str] = &["target", "vendor", "coverage", "out", "build", "dist", ".next", ".nuxt", ".svelte-kit", ".astro"];

/// Extensions scanned for project-wide class/ID token references when proving
/// whether a global `.css` selector is closed-world.
const PROJECT_REF_EXTS: &[&str] = &[
    ".html", ".htm", ".jsx", ".tsx", ".js", ".ts", ".mjs", ".cjs",
    ".astro", ".vue", ".svelte", ".hbs", ".handlebars", ".erb", ".twig",
    ".php", ".mdx", ".njk", ".ejs", ".pug",
];

/// Component/page extensions whose static markup can be synthesized into a `StaticDocument`.
const IMPORTER_MARKUP_EXTS: &[&str] = &[".jsx", ".tsx", ".js", ".ts", ".astro", ".vue", ".svelte"];

/// CSS-backed rules that directory-mode `detect` surfaces from paired standalone `.css` files.
pub const PAIRED_CSS_RULE_IDS: &[&str] = &[
    "codex-grid-background",
    "dark-glow",
    "extreme-negative-tracking",
    "gradient-text",
    "radial-halo",
    "radial-spotlight-glow",
];

/// Synthesized HTML document pairing one importing component/page with the target `.css`.
#[derive(Debug, Clone)]
pub struct PairedCssDoc {
    pub importer_path: String,
    pub synthesized_html: String,
    /// Byte span `(start, end)` of the target `.css` content inside `synthesized_html`,
    /// enabling exact apples-to-apples differential detection and post-edit verification.
    pub target_css_span: (usize, usize),
    /// Sibling stylesheets imported by the same component/page (excluding target `.css`).
    pub sibling_css_sources: Vec<String>,
}

/// Complete static pairing and closed-world proof metadata for one standalone `.css` file.
#[derive(Debug, Clone)]
pub struct PairedStandaloneCss {
    pub css_path: String,
    /// Canonical path of `css_path` (used to exclude self when iterating `project_css_sheets`).
    pub css_canon: String,
    pub is_css_module: bool,
    pub module_closed_world: bool,
    pub module_bailout_reason: Option<String>,
    pub docs: Vec<PairedCssDoc>,
    /// Shared project-wide non-module `.css` sheets `(canonical_path, content)` for cross-sheet
    /// state-series, override, custom-property, and `@keyframes` safety checks.
    /// Shared via `Rc` across all paired results in the same project root (`O(N)` memory).
    pub project_css_sheets: Rc<Vec<(String, Rc<String>)>>,
    /// True when the target or any project stylesheet defines light/dark theme switches
    /// (`.dark`, `[data-theme=...]`, `@media (prefers-color-scheme: dark)`).
    pub project_has_multi_theme: bool,
    /// Anchor class/ID tokens of the target `.css` proved to appear ONLY in statically
    /// parsed markup of `docs` across the entire project root.
    pub closed_world_tokens: HashSet<String>,
    /// Anchor class/ID tokens found in unobserved files, unparsed templates, or dynamic
    /// string expressions (global `.css` selectors touching these are open-world -> skip).
    pub open_world_tokens: HashSet<String>,
    /// Class names that are ONLY applied conditionally in importing components
    /// (e.g. `isGhostActive ? styles.panelInputGhost : ""`, `variant === 'grid' && styles.grid`),
    /// never unconditionally — state-flag or variant classes.
    pub conditional_only_classes: HashSet<String>,
    /// Groups of `>= 2` classes toggled by the same condition expression in an importing
    /// component (e.g. `isGhostActive` toggling both `ghostGlow` and `panelInputGhost`).
    pub cotoggled_class_groups: Vec<Vec<String>>,
}

impl PairedStandaloneCss {
    /// Splice replacement CSS into `doc.synthesized_html` at `doc.target_css_span`.
    pub fn splice_target_css(doc: &PairedCssDoc, replacement_css: &str) -> String {
        let (s, e) = doc.target_css_span;
        let mut out = String::with_capacity(doc.synthesized_html.len() + replacement_css.len());
        out.push_str(&doc.synthesized_html[..s]);
        out.push_str(replacement_css);
        out.push_str(&doc.synthesized_html[e..]);
        out
    }

    /// Splice replacement CSS at `doc.target_css_span`, padding with newlines when
    /// `replacement_css` has fewer lines than the original target CSS so every HTML
    /// element below `<style>` keeps its exact 1-based line number for identity diffing.
    pub fn splice_target_css_preserving_lines(doc: &PairedCssDoc, replacement_css: &str) -> String {
        let (s, e) = doc.target_css_span;
        let orig_newlines = doc.synthesized_html[s..e]
            .bytes()
            .filter(|&b| b == b'\n')
            .count();
        let repl_newlines = replacement_css.bytes().filter(|&b| b == b'\n').count();
        let pad = orig_newlines.saturating_sub(repl_newlines);
        let mut out =
            String::with_capacity(doc.synthesized_html.len() + replacement_css.len() + pad);
        out.push_str(&doc.synthesized_html[..s]);
        out.push_str(replacement_css);
        for _ in 0..pad {
            out.push('\n');
        }
        out.push_str(&doc.synthesized_html[e..]);
        out
    }
}

pub fn is_css_module_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".module.css")
}

pub fn is_importer_markup_file(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    IMPORTER_MARKUP_EXTS.iter().any(|ext| lower.ends_with(ext))
}

fn canonical_str(path: &str) -> String {
    std::fs::canonicalize(path)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| jsp::resolve(path, &[]))
}

fn walk_project_files(
    root: &str,
    out: &mut Vec<String>,
    budget: &mut usize,
    truncated: &mut bool,
) {
    if *budget == 0 {
        *truncated = true;
        return;
    }
    let Ok(rd) = std::fs::read_dir(root) else {
        return;
    };
    let mut entries: Vec<(String, bool)> = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        entries.push((name, ft.is_dir()));
    }
    entries.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut subdirs = Vec::new();
    for (name, is_dir) in entries {
        if is_dir {
            if SKIP_DIRS.contains(&name.as_str())
                || SKIP_TOO.contains(&name.as_str())
                || name.starts_with('.')
            {
                continue;
            }
            subdirs.push(jsp::join(&[root, &name]));
        } else {
            let lower = name.to_ascii_lowercase();
            let relevant = lower.ends_with(".css")
                || PROJECT_REF_EXTS.iter().any(|ext| lower.ends_with(ext));
            if relevant {
                if *budget == 0 {
                    *truncated = true;
                    return;
                }
                let full = jsp::join(&[root, &name]);
                match std::fs::metadata(&full) {
                    Ok(m) if m.len() <= MAX_FILE_BYTES => {
                        out.push(full);
                        *budget = budget.saturating_sub(1);
                    }
                    Ok(_) => {
                        // A >512 KB `.js`/`.mjs`/`.cjs` file is almost always a compiled/vendored
                        // bundle (e.g. wasm/vendor asset), not a hand-authored CSS Module importer.
                        // Still mark truncated if an oversized component/template file is skipped.
                        let is_js_bundle = lower.ends_with(".js")
                            || lower.ends_with(".mjs")
                            || lower.ends_with(".cjs");
                        if !is_js_bundle {
                            *truncated = true;
                        }
                    }
                    Err(_) => {
                        *truncated = true;
                    }
                }
            }
        }
    }
    for sub in subdirs {
        if *budget == 0 {
            *truncated = true;
            break;
        }
        walk_project_files(&sub, out, budget, truncated);
    }
}

/// Extract `.class` and `#id` anchor tokens referenced in CSS rule selectors.
pub fn extract_css_selector_anchors(css: &str) -> HashSet<String> {
    static COMMENT_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?s)/\*.*?\*/").unwrap());
    static SELECTOR_ANCHOR_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"([.#])([A-Za-z_-][A-Za-z0-9_-]*)").unwrap());

    let stripped = COMMENT_RE.replace_all(css, " ");
    let mut out = HashSet::new();
    // Walk top-level/nested selector headers (text before `{` outside declaration bodies).
    let bytes = stripped.as_bytes();
    let mut i = 0usize;
    let mut seg_start = 0usize;
    let mut in_rule_body_depth = 0usize;
    let mut brace_kinds: Vec<bool> = Vec::new(); // true = at-rule block (nested selectors), false = decl block
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                let header = stripped[seg_start..i].trim();
                let is_at_block = header.starts_with('@')
                    && !header.to_ascii_lowercase().starts_with("@font-face")
                    && !header.to_ascii_lowercase().starts_with("@page")
                    && !header.to_ascii_lowercase().starts_with("@keyframes")
                    && !header.to_ascii_lowercase().starts_with("@-webkit-keyframes");
                if in_rule_body_depth == 0 && !header.starts_with('@') && !header.is_empty() {
                    for cap in SELECTOR_ANCHOR_RE.captures_iter(header) {
                        out.insert(cap[2].to_string());
                    }
                }
                if is_at_block {
                    brace_kinds.push(true);
                } else {
                    brace_kinds.push(false);
                    in_rule_body_depth += 1;
                }
                seg_start = i + 1;
            }
            b'}' => {
                if let Some(is_at) = brace_kinds.pop() {
                    if !is_at && in_rule_body_depth > 0 {
                        in_rule_body_depth -= 1;
                    }
                }
                seg_start = i + 1;
            }
            b';' if in_rule_body_depth == 0 => {
                seg_start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// Extract `.class` and `#id` anchor names from a single CSS selector string.
pub fn extract_single_selector_anchors(selector: &str) -> Vec<String> {
    static ANCHOR_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"[.#]([A-Za-z_-][A-Za-z0-9_-]*)").unwrap());
    let mut out = Vec::new();
    for cap in ANCHOR_RE.captures_iter(selector) {
        let name = cap[1].to_string();
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

fn css_has_multi_theme_markers(css: &str) -> bool {
    static MULTI_THEME_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?i)(prefers-color-scheme\s*:\s*dark|\[data-theme\s*=|\.dark\b|\.theme-dark\b|--ifm-)"#)
            .unwrap()
    });
    MULTI_THEME_RE.is_match(css)
}

#[derive(Debug, Clone)]
enum ModuleImportBinding {
    /// `import styles from './X.module.css'` or `import * as styles from './X.module.css'`
    Namespace(String),
    /// `import { foo, bar as baz } from './X.module.css'` -> `(local_ident, css_class_name)`
    Named(Vec<(String, String)>),
}

fn parse_module_imports_for_css(
    importer_src: &str,
    importer_dir: &str,
    target_css_canon: &str,
    all_files: &[String],
) -> (Vec<ModuleImportBinding>, Option<String>) {
    static DEFAULT_OR_NS_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?m)^\s*import\s+(?:\*\s+as\s+)?([A-Za-z_$][A-Za-z0-9_$]*)\s+from\s+['"]([^'"]+)['"]"#)
            .unwrap()
    });
    static NAMED_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?m)^\s*import\s+\{([^}]+)\}\s+from\s+['"]([^'"]+)['"]"#).unwrap()
    });
    static REEXPORT_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?m)^\s*export\s+(?:\*|\{[^}]*\})\s+from\s+['"]([^'"]+)['"]"#).unwrap()
    });
    static DYNAMIC_IMPORT_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?:import|require)\s*\(\s*['"]([^'"]+)['"]\s*\)"#).unwrap()
    });

    let resolves_to_target = |spec: &str| -> bool {
        if let Some(res) = resolve_import(spec, importer_dir, all_files) {
            canonical_str(&res) == target_css_canon
        } else {
            let candidate = jsp::resolve(importer_dir, &[spec]);
            canonical_str(&candidate) == target_css_canon
        }
    };

    for cap in REEXPORT_RE.captures_iter(importer_src) {
        if resolves_to_target(&cap[1]) {
            return (
                Vec::new(),
                Some("CSS Module is re-exported; cannot prove closed-world elements".to_string()),
            );
        }
    }
    for cap in DYNAMIC_IMPORT_RE.captures_iter(importer_src) {
        if resolves_to_target(&cap[1]) {
            return (
                Vec::new(),
                Some("CSS Module is dynamically imported/required; cannot prove closed-world elements".to_string()),
            );
        }
    }

    let mut bindings = Vec::new();
    for cap in DEFAULT_OR_NS_RE.captures_iter(importer_src) {
        if resolves_to_target(&cap[2]) {
            bindings.push(ModuleImportBinding::Namespace(cap[1].to_string()));
        }
    }
    for cap in NAMED_RE.captures_iter(importer_src) {
        if resolves_to_target(&cap[2]) {
            let mut pairs = Vec::new();
            for item in cap[1].split(',') {
                let t = item.trim();
                if t.is_empty() {
                    continue;
                }
                if let Some((orig, alias)) = t.split_once(" as ") {
                    pairs.push((alias.trim().to_string(), orig.trim().to_string()));
                } else {
                    pairs.push((t.to_string(), t.to_string()));
                }
            }
            if !pairs.is_empty() {
                bindings.push(ModuleImportBinding::Named(pairs));
            }
        }
    }

    // Validate bindings: reject dynamic `styles[expr]`, bare value escapes, and any
    // `styles.foo` or named CSS Module binding used outside direct `className`/`class`
    // attributes (e.g. `export const headingClass = styles.title`, `const c = styles.foo`,
    // `<Card titleClass={styles.title} />`), which could reach unobserved consumers.
    let direct_class_spans = collect_direct_class_attr_spans(importer_src);
    for b in &bindings {
        match b {
            ModuleImportBinding::Namespace(ns) => {
                if let Some(reason) =
                    check_namespace_binding_escapes(importer_src, ns, &direct_class_spans)
                {
                    return (bindings, Some(reason));
                }
            }
            ModuleImportBinding::Named(pairs) => {
                for (local, _) in pairs {
                    if let Some(reason) =
                        check_named_binding_escapes(importer_src, local, &direct_class_spans)
                    {
                        return (bindings, Some(reason));
                    }
                }
            }
        }
    }

    (bindings, None)
}

/// Collect namespace/named identifiers imported from OTHER `*.module.css` files in `importer_src`
/// (excluding `target_css_canon`) so elements styled by a sibling CSS Module can be marked
/// `data-impeccable-unknown-bg="1"` without leaking private sibling module classes.
fn parse_other_module_bindings(
    importer_src: &str,
    importer_dir: &str,
    target_css_canon: &str,
    all_files: &[String],
) -> Vec<String> {
    static DEFAULT_OR_NS_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?m)^\s*import\s+(?:\*\s+as\s+)?([A-Za-z_$][A-Za-z0-9_$]*)\s+from\s+['"]([^'"]+\.module\.css)['"]"#)
            .unwrap()
    });
    static NAMED_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?m)^\s*import\s+\{([^}]+)\}\s+from\s+['"]([^'"]+\.module\.css)['"]"#).unwrap()
    });
    let is_other_module = |spec: &str| -> bool {
        let resolved = resolve_import(spec, importer_dir, all_files)
            .map(|r| canonical_str(&r))
            .unwrap_or_else(|| canonical_str(&jsp::resolve(importer_dir, &[spec])));
        resolved != target_css_canon
    };
    let mut out = Vec::new();
    for cap in DEFAULT_OR_NS_RE.captures_iter(importer_src) {
        if is_other_module(&cap[2]) {
            let ident = cap[1].to_string();
            if !out.contains(&ident) {
                out.push(ident);
            }
        }
    }
    for cap in NAMED_RE.captures_iter(importer_src) {
        if is_other_module(&cap[2]) {
            for item in cap[1].split(',') {
                let t = item.trim();
                if t.is_empty() {
                    continue;
                }
                let local = t
                    .split_once(" as ")
                    .map(|(_, a)| a.trim())
                    .unwrap_or(t)
                    .to_string();
                if !local.is_empty() && !out.contains(&local) {
                    out.push(local);
                }
            }
        }
    }
    out
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

/// Collect byte spans `(start, end)` of direct JSX/template class attribute expressions
/// (`className={...}`, `class={...}`, `class="..."`, `className="..."`), ignoring comments
/// and `<script>...</script>` / `<style>...</style>` blocks so script-applied classes
/// (`el.className = 'title'`) are never mistaken for static markup attributes.
fn collect_direct_class_attr_spans(src: &str) -> Vec<(usize, usize)> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut spans = Vec::new();
    let mut i = 0usize;
    'scan: while i < len {
        // Skip `<script ...>...</script>` and `<style ...>...</style>` blocks completely.
        if bytes[i] == b'<' {
            for tag in [b"<script".as_slice(), b"<style".as_slice()] {
                if bytes.len() >= i + tag.len()
                    && bytes[i..i + tag.len()].eq_ignore_ascii_case(tag)
                    && bytes
                        .get(i + tag.len())
                        .is_some_and(|&b| b.is_ascii_whitespace() || b == b'>')
                {
                    let close_tag = if tag == b"<script" {
                        b"</script>" as &[u8]
                    } else {
                        b"</style>" as &[u8]
                    };
                    let mut k = i + tag.len();
                    while k + close_tag.len() <= len {
                        if bytes[k..k + close_tag.len()].eq_ignore_ascii_case(close_tag) {
                            i = k + close_tag.len();
                            continue 'scan;
                        }
                        k += 1;
                    }
                    break 'scan;
                }
            }
        }
        // Skip comments so commented-out attributes don't count as live class spans.
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        for kw in [b"className".as_slice(), b"class".as_slice()] {
            if bytes[i..].starts_with(kw) {
                let prev_ok = i == 0 || !is_ident_char(bytes[i - 1]);
                let after_kw = i + kw.len();
                let next_ok = after_kw < len && !is_ident_char(bytes[after_kw]);
                if prev_ok && next_ok {
                    let mut j = after_kw;
                    while j < len && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < len && bytes[j] == b'=' {
                        j += 1;
                        while j < len && bytes[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        if j < len && bytes[j] == b'{' {
                            if let Some(close) = find_balanced_brace(src, j) {
                                spans.push((j + 1, close));
                                i = close + 1;
                                continue 'scan;
                            }
                        } else if j < len && (bytes[j] == b'"' || bytes[j] == b'\'') {
                            let q = bytes[j];
                            let start = j + 1;
                            let mut k = start;
                            while k < len && bytes[k] != q {
                                if bytes[k] == b'\\' {
                                    k += 2;
                                    continue;
                                }
                                k += 1;
                            }
                            if k < len {
                                spans.push((start, k));
                                i = k + 1;
                                continue 'scan;
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    spans
}

fn pos_in_spans(pos: usize, spans: &[(usize, usize)]) -> bool {
    spans.iter().any(|&(s, e)| pos >= s && pos < e)
}

/// Verify every occurrence of `ns` outside its `import` line and comments is `ns.ident` or
/// `ns['ident']` / `ns["ident"]` AND appears directly inside a `className`/`class` attribute
/// (never dynamic `ns[expr]`, passing `ns` as a value, or `export const x = ns.foo`).
fn check_namespace_binding_escapes(
    src: &str,
    ns: &str,
    direct_class_spans: &[(usize, usize)],
) -> Option<String> {
    let bytes = src.as_bytes();
    let ns_bytes = ns.as_bytes();
    let mut i = 0usize;
    while i + ns_bytes.len() <= bytes.len() {
        // Skip JS comments.
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        if &bytes[i..i + ns_bytes.len()] == ns_bytes {
            let prev_ok = i == 0 || !is_ident_char(bytes[i - 1]);
            let end = i + ns_bytes.len();
            let next_ok = end == bytes.len() || !is_ident_char(bytes[end]);
            // Ignore property access on another object (`foo.styles`)
            let after_dot = i > 0 && bytes[i - 1] == b'.';
            if prev_ok && next_ok && !after_dot {
                // Skip the `import ...` declaration line itself.
                let line_start = src[..i].rfind('\n').map(|p| p + 1).unwrap_or(0);
                let line_prefix = src[line_start..i].trim_start();
                if line_prefix.starts_with("import ") || line_prefix.starts_with("import\t") {
                    i = end;
                    continue;
                }
                let rest = src[end..].trim_start();
                let valid_member_access = if rest.starts_with('.') {
                    let after = rest[1..].trim_start();
                    after.as_bytes().first().is_some_and(|&c| is_ident_char(c))
                } else if rest.starts_with('[') {
                    let inner = rest[1..].trim_start();
                    let quote = inner.as_bytes().first().copied();
                    let mut ok = false;
                    if matches!(quote, Some(b'\'' | b'"')) {
                        let q = quote.unwrap() as char;
                        if let Some(close_q) = inner[1..].find(q) {
                            let lit = &inner[1..1 + close_q];
                            let after_q = inner[2 + close_q..].trim_start();
                            if after_q.starts_with(']')
                                && !lit.is_empty()
                                && lit
                                    .bytes()
                                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                            {
                                ok = true;
                            }
                        }
                    }
                    if !ok {
                        return Some(format!(
                            "CSS Module uses dynamic `{ns}[...]` lookup; cannot prove closed-world elements"
                        ));
                    }
                    true
                } else {
                    false
                };
                if !valid_member_access {
                    return Some(format!(
                        "CSS Module binding `{ns}` escapes as a value/prop/export; cannot prove closed-world elements"
                    ));
                }
                if !pos_in_spans(i, direct_class_spans) {
                    return Some(format!(
                        "CSS Module class value `{ns}...` is used outside a direct className/class attribute; cannot prove closed-world elements"
                    ));
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    None
}

/// Verify every occurrence of a named CSS Module import (`import { title } from './X.module.css'`)
/// outside its `import` line and comments appears directly inside a `className`/`class` attribute.
fn check_named_binding_escapes(
    src: &str,
    local: &str,
    direct_class_spans: &[(usize, usize)],
) -> Option<String> {
    let bytes = src.as_bytes();
    let tok = local.as_bytes();
    let mut i = 0usize;
    while i + tok.len() <= bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        if &bytes[i..i + tok.len()] == tok {
            let prev_ok = i == 0 || !is_ident_char(bytes[i - 1]);
            let end = i + tok.len();
            let next_ok = end == bytes.len() || !is_ident_char(bytes[end]);
            let after_dot = i > 0 && bytes[i - 1] == b'.';
            if prev_ok && next_ok && !after_dot {
                let line_start = src[..i].rfind('\n').map(|p| p + 1).unwrap_or(0);
                let line_prefix = src[line_start..i].trim_start();
                if line_prefix.starts_with("import ") || line_prefix.starts_with("import\t") {
                    i = end;
                    continue;
                }
                if !pos_in_spans(i, direct_class_spans) {
                    return Some(format!(
                        "CSS Module named class `{local}` is used outside a direct className/class attribute; cannot prove closed-world elements"
                    ));
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    None
}

/// Convert camelCase CSS property name (`backgroundColor`) to kebab-case (`background-color`).
fn camel_to_kebab(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        if ch.is_ascii_uppercase() {
            out.push('-');
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Extract static class tokens from a JSX `className={...}` expression, resolving
/// CSS Module `styles.foo` / `styles['foo']` and named bindings to their CSS class names.
fn extract_jsx_class_tokens(expr: &str, bindings: &[ModuleImportBinding]) -> String {
    static DOT_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"\b([A-Za-z_$][A-Za-z0-9_$]*)\.([A-Za-z_-][A-Za-z0-9_-]*)").unwrap());
    static BRACKET_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"\b([A-Za-z_$][A-Za-z0-9_$]*)\s*\[\s*['"]([A-Za-z_-][A-Za-z0-9_-]*)['"]\s*\]"#)
            .unwrap()
    });
    static STR_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r#"['"`]([^'"`$\{\}]+)['"`]"#).unwrap());

    let mut tokens: Vec<String> = Vec::new();
    let ns_names: HashSet<&str> = bindings
        .iter()
        .filter_map(|b| match b {
            ModuleImportBinding::Namespace(n) => Some(n.as_str()),
            _ => None,
        })
        .collect();
    let named_map: HashMap<&str, &str> = bindings
        .iter()
        .flat_map(|b| match b {
            ModuleImportBinding::Named(pairs) => pairs
                .iter()
                .map(|(l, c)| (l.as_str(), c.as_str()))
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        })
        .collect();

    for cap in DOT_RE.captures_iter(expr) {
        if ns_names.contains(&cap[1]) {
            let cls = cap[2].to_string();
            if !tokens.contains(&cls) {
                tokens.push(cls);
            }
        }
    }
    for cap in BRACKET_RE.captures_iter(expr) {
        if ns_names.contains(&cap[1]) {
            let cls = cap[2].to_string();
            if !tokens.contains(&cls) {
                tokens.push(cls);
            }
        }
    }
    if !named_map.is_empty() {
        for word in expr.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '$')) {
            if let Some(&cls) = named_map.get(word) {
                let s = cls.to_string();
                if !tokens.contains(&s) {
                    tokens.push(s);
                }
            }
        }
    }
    // Also keep static literal classes inside template literals or `clsx('page', styles.card)`.
    // Strip `${...}` first so template literal pieces parse cleanly.
    static INTERP_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\$\{[^}]*\}").unwrap());
    let cleaned = INTERP_RE.replace_all(expr, " ");
    for cap in STR_RE.captures_iter(&cleaned) {
        for tok in cap[1].split_whitespace() {
            if tok
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'/' | b'[' | b']' | b'#' | b'.' | b'%'))
            {
                let s = tok.to_string();
                if !tokens.contains(&s) {
                    tokens.push(s);
                }
            }
        }
    }
    tokens.join(" ")
}

/// Extract class names from a single JSX/JS branch expression (e.g. `styles.panelInputGhost`,
/// `styles['foo']`, named binding `foo`, or string literal `'is-active'`).
fn extract_branch_class_names(expr: &str, bindings: &[ModuleImportBinding]) -> Vec<String> {
    let raw = extract_jsx_class_tokens(expr, bindings);
    raw.split_whitespace()
        .filter(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .map(String::from)
        .collect()
}

/// Normalize a JS condition expression (`isGhostActive`, `variant === 'grid'`, `!disabled`)
/// into a canonical key so co-toggled elements in the same component group together.
fn normalize_condition_key(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_start_matches(['(', '{', '[', ',', '?', ':'])
        .trim_end_matches([')', '}', ']'])
        .trim();
    trimmed.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Inspect a JSX `className={expr}` expression to classify conditional vs unconditional
/// classes and record groups of classes toggled by the same condition expression
/// (e.g. `isGhostActive ? styles.panelInputGhost : ""` + `isGhostActive ? styles.ghostGlow : ""`).
fn analyze_jsx_class_expr_conditionals(
    expr: &str,
    bindings: &[ModuleImportBinding],
    cond_classes: &mut HashSet<String>,
    uncond_classes: &mut HashSet<String>,
    cotoggled: &mut HashMap<String, Vec<String>>,
) {
    let mut local_cond: HashSet<String> = HashSet::new();

    // Helper: scan a JS sub-expression for ternary (`cond ? a : b`) and logical-AND (`cond && a`).
    let mut scan_subexpr = |sub: &str| {
        static TERNARY_RE: Lazy<Regex> = Lazy::new(|| {
            Regex::new(r"([A-Za-z0-9_$.!()'&|=\s<>-]+?)\s*\?\s*([^:?]+?)\s*:\s*([^,;}`\)]+)").unwrap()
        });
        static AND_RE: Lazy<Regex> = Lazy::new(|| {
            Regex::new(r"([A-Za-z0-9_$.!()'=\s<>-]+?)\s*&&\s*([^,;}`\)]+)").unwrap()
        });
        for cap in TERNARY_RE.captures_iter(sub) {
            let cond_key = normalize_condition_key(&cap[1]);
            let mut branch_classes = extract_branch_class_names(&cap[2], bindings);
            for c in extract_branch_class_names(&cap[3], bindings) {
                if !branch_classes.contains(&c) {
                    branch_classes.push(c);
                }
            }
            for cls in branch_classes {
                local_cond.insert(cls.clone());
                cond_classes.insert(cls.clone());
                if !cond_key.is_empty() {
                    let entry = cotoggled.entry(cond_key.clone()).or_default();
                    if !entry.contains(&cls) {
                        entry.push(cls);
                    }
                }
            }
        }
        for cap in AND_RE.captures_iter(sub) {
            let cond_key = normalize_condition_key(&cap[1]);
            for cls in extract_branch_class_names(&cap[2], bindings) {
                local_cond.insert(cls.clone());
                cond_classes.insert(cls.clone());
                if !cond_key.is_empty() {
                    let entry = cotoggled.entry(cond_key.clone()).or_default();
                    if !entry.contains(&cls) {
                        entry.push(cls);
                    }
                }
            }
        }
    };

    // Scan template-literal `${...}` interpolations individually first, then top-level `expr`.
    static INTERP_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\$\{([^}]*)\}").unwrap());
    let mut had_interp = false;
    for cap in INTERP_RE.captures_iter(expr) {
        had_interp = true;
        let inner = &cap[1];
        if inner.contains('?') || inner.contains("&&") {
            scan_subexpr(inner);
        } else {
            for cls in extract_branch_class_names(inner, bindings) {
                uncond_classes.insert(cls);
            }
        }
    }
    if !had_interp {
        if expr.contains('?') || expr.contains("&&") {
            scan_subexpr(expr);
        }
    }

    // Any token in `expr` that wasn't seen inside a conditional branch here is unconditional.
    for cls in extract_branch_class_names(expr, bindings) {
        if !local_cond.contains(&cls) {
            uncond_classes.insert(cls);
        }
    }
}

/// Scan an importer file (JSX/TSX/Vue/Svelte) for conditional vs unconditional classes
/// and co-toggled class groups.
fn collect_importer_conditional_classes(
    importer_path: &str,
    src: &str,
    bindings: &[ModuleImportBinding],
    cond_classes: &mut HashSet<String>,
    uncond_classes: &mut HashSet<String>,
    cotoggled: &mut HashMap<String, Vec<String>>,
) {
    let lower = importer_path.to_ascii_lowercase();
    if lower.ends_with(".svelte") {
        static SVELTE_DIR_RE: Lazy<Regex> = Lazy::new(|| {
            Regex::new(r"\bclass:([A-Za-z_-][A-Za-z0-9_-]*)(?:\s*=\s*\{([^}]*)\})?").unwrap()
        });
        for cap in SVELTE_DIR_RE.captures_iter(src) {
            let cls = cap[1].to_string();
            let cond_key = cap
                .get(2)
                .map(|m| normalize_condition_key(m.as_str()))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| cls.clone());
            cond_classes.insert(cls.clone());
            let entry = cotoggled.entry(cond_key).or_default();
            if !entry.contains(&cls) {
                entry.push(cls);
            }
        }
    }
    if lower.ends_with(".vue") {
        static VUE_OBJ_RE: Lazy<Regex> = Lazy::new(|| {
            Regex::new(r#"(?::class|v-bind:class)\s*=\s*["']\s*\{([^}]*)\}\s*["']"#).unwrap()
        });
        static KV_RE: Lazy<Regex> = Lazy::new(|| {
            Regex::new(r#"['"]?([A-Za-z_-][A-Za-z0-9_-]*)['"]?\s*:\s*([^,}]+)"#).unwrap()
        });
        for cap in VUE_OBJ_RE.captures_iter(src) {
            for kv in KV_RE.captures_iter(&cap[1]) {
                let cls = kv[1].to_string();
                let cond_key = normalize_condition_key(&kv[2]);
                cond_classes.insert(cls.clone());
                if !cond_key.is_empty() {
                    let entry = cotoggled.entry(cond_key).or_default();
                    if !entry.contains(&cls) {
                        entry.push(cls);
                    }
                }
            }
        }
    }

    // Static string `class="..."` / `className="..."` attributes are unconditional.
    static STATIC_CLS_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r#"\b(?:className|class)\s*=\s*["']([^"']+)["']"#).unwrap());
    for cap in STATIC_CLS_RE.captures_iter(src) {
        for tok in cap[1].split_whitespace() {
            if tok
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                uncond_classes.insert(tok.to_string());
            }
        }
    }

    // JSX `className={...}` / `class={...}` expressions.
    let bytes = src.as_bytes();
    let mut pos = 0usize;
    while pos < bytes.len() {
        let next = src[pos..]
            .find("className=")
            .map(|r| (pos + r, "className=".len()))
            .into_iter()
            .chain(
                src[pos..]
                    .find("class=")
                    .map(|r| (pos + r, "class=".len())),
            )
            .min_by_key(|(p, _)| *p);
        let Some((idx, kw_len)) = next else {
            break;
        };
        let prev_ok = idx == 0 || !is_ident_char(bytes[idx - 1]);
        let mut j = idx + kw_len;
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if prev_ok && j < bytes.len() && bytes[j] == b'{' {
            if let Some(close) = find_balanced_brace(src, j) {
                let expr = &src[j + 1..close];
                analyze_jsx_class_expr_conditionals(
                    expr,
                    bindings,
                    cond_classes,
                    uncond_classes,
                    cotoggled,
                );
                pos = close + 1;
                continue;
            }
        }
        pos = idx + kw_len;
    }
}

/// Convert a static JSX `style={{ backgroundColor: '#0f172a', fontSize: 48 }}` object
/// literal into a CSS inline style string.
fn extract_jsx_inline_style(expr: &str) -> Option<String> {
    let trimmed = expr.trim();
    if !(trimmed.starts_with('{') && trimmed.ends_with('}')) {
        return None;
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    static PROP_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"([A-Za-z_][A-Za-z0-9_-]*|['"][^'"]+['"])\s*:\s*(?:['"]([^'"]+)['"]|(-?\d+(?:\.\d+)?))"#)
            .unwrap()
    });
    let mut decls = Vec::new();
    for cap in PROP_RE.captures_iter(inner) {
        let raw_key = cap[1].trim_matches(|c| c == '\'' || c == '"');
        let prop = if raw_key.starts_with("--") {
            raw_key.to_string()
        } else {
            camel_to_kebab(raw_key)
        };
        if let Some(s) = cap.get(2) {
            decls.push(format!("{prop}: {}", s.as_str()));
        } else if let Some(n) = cap.get(3) {
            let val = if matches!(
                prop.as_str(),
                "opacity" | "z-index" | "font-weight" | "line-height" | "flex" | "flex-grow" | "flex-shrink"
            ) {
                n.as_str().to_string()
            } else {
                format!("{}px", n.as_str())
            };
            decls.push(format!("{prop}: {val}"));
        }
    }
    if decls.is_empty() {
        None
    } else {
        Some(decls.join("; "))
    }
}

fn is_void_html_tag(tag_lower: &str) -> bool {
    matches!(
        tag_lower,
        "area" | "base" | "br" | "col" | "embed" | "hr" | "img" | "input" | "link" | "meta" | "param" | "source" | "track" | "wbr"
    )
}

/// Synthesize clean static HTML markup from a JSX/TSX source file by scanning JSX
/// opening/closing tags, normalizing `className`/`style`, expanding non-void self-closing
/// tags, and marking PascalCase component wrappers with `data-impeccable-unknown-bg="1"`
/// so CSS background resolution never falsely reads through opaque child components.
fn synthesize_jsx_markup(
    src: &str,
    bindings: &[ModuleImportBinding],
    other_module_idents: &[String],
) -> String {
    // Only scan markup regions starting at the first JSX `<Tag` after imports/top-level code.
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len / 2);
    let mut i = 0usize;
    let mut tag_stack: Vec<(String, bool)> = Vec::new(); // (emitted_tag, was_component)
    let mut in_jsx = false;

    while i < len {
        // Skip JS single-line / block comments when not inside JSX text.
        if !in_jsx && i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if !in_jsx && i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }

        if bytes[i] == b'<' {
            // Closing tag `</Tag>` or `</>`
            if i + 1 < len && bytes[i + 1] == b'/' {
                let start = i + 2;
                let mut j = start;
                while j < len && (bytes[j].is_ascii_alphanumeric() || matches!(bytes[j], b'_' | b'-' | b'.')) {
                    j += 1;
                }
                while j < len && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < len && bytes[j] == b'>' {
                    let close_name = &src[start..j];
                    if close_name.is_empty() {
                        // Fragment `</>`
                        if let Some((emitted, _)) = tag_stack.pop() {
                            out.push_str(&format!("</{emitted}>"));
                        }
                    } else if let Some((emitted, _)) = tag_stack.pop() {
                        out.push_str(&format!("</{emitted}>"));
                    }
                    in_jsx = !tag_stack.is_empty();
                    i = j + 1;
                    continue;
                }
            }
            // Fragment open `<>`
            if i + 1 < len && bytes[i + 1] == b'>' {
                tag_stack.push(("div".to_string(), false));
                out.push_str("<div>");
                in_jsx = true;
                i += 2;
                continue;
            }
            // Opening tag `<Tag ...>`
            if i + 1 < len && bytes[i + 1].is_ascii_alphabetic() {
                // Guard against TS generic `<T>` or comparison `a < b`: require previous
                // non-whitespace char (when not already in_jsx) to be one that can precede JSX.
                let prev_non_ws = src[..i].bytes().rev().find(|b| !b.is_ascii_whitespace());
                let jsx_ctx_ok = in_jsx
                    || matches!(
                        prev_non_ws,
                        None | Some(b'(' | b'=' | b':' | b'?' | b',' | b'[' | b'{' | b'>' | b'&' | b'|' | b'\n')
                    )
                    || src[..i].trim_end().ends_with("return")
                    || src[..i].trim_end().ends_with("=>");
                if jsx_ctx_ok {
                    if let Some((tag_name, attrs, self_closing, next_i)) =
                        parse_jsx_open_tag(src, i, bindings, other_module_idents)
                    {
                        let is_component = tag_name
                            .as_bytes()
                            .first()
                            .is_some_and(|b| b.is_ascii_uppercase())
                            || tag_name.contains('.');
                        let emitted = if is_component {
                            "div".to_string()
                        } else {
                            tag_name.to_ascii_lowercase()
                        };
                        if !out.is_empty() && !out.ends_with('\n') {
                            out.push('\n');
                        }
                        out.push('<');
                        out.push_str(&emitted);
                        if is_component {
                            out.push_str(" data-impeccable-unknown-bg=\"1\"");
                        }
                        for (k, v) in &attrs {
                            let esc = v.replace('&', "&amp;").replace('"', "&quot;");
                            out.push(' ');
                            out.push_str(k);
                            out.push_str("=\"");
                            out.push_str(&esc);
                            out.push('"');
                        }
                        out.push('>');
                        if self_closing {
                            if !is_void_html_tag(&emitted) {
                                out.push_str(&format!("</{emitted}>"));
                            }
                        } else if !is_void_html_tag(&emitted) {
                            tag_stack.push((emitted, is_component));
                            in_jsx = true;
                        }
                        i = next_i;
                        continue;
                    }
                }
            }
        }

        if in_jsx {
            // Inside JSX text: emit plain text, skip `{expr}` unless it contains nested JSX `<`.
            if bytes[i] == b'{' {
                // Find balanced `}`; if it contains `<`, step inside so nested JSX tags are parsed!
                if let Some(close) = find_balanced_brace(src, i) {
                    let inner = &src[i + 1..close];
                    if inner.contains('<') {
                        i += 1;
                        continue;
                    } else {
                        // Emit short placeholder text if expression looks like dynamic text content
                        // inside a heading/paragraph so typography rules see non-empty text.
                        if !inner.trim().is_empty() && !inner.trim_start().starts_with("/*") {
                            out.push_str("Text");
                        }
                        i = close + 1;
                        continue;
                    }
                }
            }
            if bytes[i] != b'}' {
                out.push(bytes[i] as char);
            }
        }
        i += 1;
    }

    while let Some((emitted, _)) = tag_stack.pop() {
        out.push_str(&format!("</{emitted}>"));
    }
    out
}

fn find_balanced_brace(src: &str, open_pos: usize) -> Option<usize> {
    let bytes = src.as_bytes();
    let mut depth = 0usize;
    let mut i = open_pos;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
        } else {
            match b {
                b'\'' | b'"' | b'`' => quote = Some(b),
                b'{' => depth += 1,
                b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn expr_references_ident(expr: &str, idents: &[String]) -> bool {
    if idents.is_empty() {
        return false;
    }
    let bytes = expr.as_bytes();
    for ident in idents {
        let tb = ident.as_bytes();
        if tb.is_empty() || bytes.len() < tb.len() {
            continue;
        }
        let mut i = 0usize;
        while i + tb.len() <= bytes.len() {
            if &bytes[i..i + tb.len()] == tb {
                let prev_ok = i == 0 || !is_ident_char(bytes[i - 1]);
                let end = i + tb.len();
                let next_ok = end == bytes.len() || !is_ident_char(bytes[end]);
                let after_dot = i > 0 && bytes[i - 1] == b'.';
                if prev_ok && next_ok && !after_dot {
                    return true;
                }
            }
            i += 1;
        }
    }
    false
}

fn parse_jsx_open_tag(
    src: &str,
    start: usize,
    bindings: &[ModuleImportBinding],
    other_module_idents: &[String],
) -> Option<(String, Vec<(String, String)>, bool, usize)> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = start + 1;
    let name_start = i;
    while i < len && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-' | b'.')) {
        i += 1;
    }
    if i == name_start {
        return None;
    }
    let tag_name = src[name_start..i].to_string();
    // Reject obvious TypeScript generic like `Array<string>` where immediately followed by `,` or `>`
    // with no JSX body: wait — `<div>` IS immediately followed by `>`. For PascalCase `<T>` with
    // single uppercase letter and no space/attrs, avoid false-matching TS generics.
    if tag_name.len() == 1 && tag_name.as_bytes()[0].is_ascii_uppercase() {
        return None;
    }

    let mut attrs: Vec<(String, String)> = Vec::new();
    while i < len {
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len {
            return None;
        }
        if bytes[i] == b'>' {
            return Some((tag_name, attrs, false, i + 1));
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'>' {
            return Some((tag_name, attrs, true, i + 2));
        }
        if bytes[i] == b'{' {
            // Spread `{...props}` — skip cleanly
            let close = find_balanced_brace(src, i)?;
            i = close + 1;
            continue;
        }
        let attr_start = i;
        while i < len && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'-' | b'_' | b':')) {
            i += 1;
        }
        if i == attr_start {
            return None;
        }
        let attr_name = &src[attr_start..i];
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len {
            return None;
        }
        let raw_val: String;
        let mut is_expr = false;
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            i += 1;
            let vs = i;
            while i < len && bytes[i] != q {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                i += 1;
            }
            if i >= len {
                return None;
            }
            raw_val = src[vs..i].to_string();
            i += 1;
        } else if bytes[i] == b'{' {
            let close = find_balanced_brace(src, i)?;
            raw_val = src[i + 1..close].to_string();
            is_expr = true;
            i = close + 1;
        } else {
            return None;
        }

        let val = raw_val;
        match attr_name {
            "className" | "class" => {
                if is_expr && expr_references_ident(&val, other_module_idents) {
                    attrs.push(("data-impeccable-unknown-bg".to_string(), "1".to_string()));
                }
                if is_expr {
                    let mut el_cond = HashSet::new();
                    let mut el_uncond = HashSet::new();
                    let mut el_cotog = HashMap::new();
                    analyze_jsx_class_expr_conditionals(
                        &val,
                        bindings,
                        &mut el_cond,
                        &mut el_uncond,
                        &mut el_cotog,
                    );
                    if !el_cond.is_empty() {
                        let mut sorted_cond: Vec<String> = el_cond.into_iter().collect();
                        sorted_cond.sort();
                        attrs.push((
                            "data-impeccable-cond-classes".to_string(),
                            sorted_cond.join(" "),
                        ));
                    }
                }
                let cls = if is_expr {
                    extract_jsx_class_tokens(&val, bindings)
                } else {
                    val
                };
                if !cls.trim().is_empty() {
                    attrs.push(("class".to_string(), cls));
                }
            }
            "style" => {
                let css = if is_expr {
                    extract_jsx_inline_style(&val)
                } else {
                    Some(val)
                };
                if let Some(s) = css {
                    attrs.push(("style".to_string(), s));
                }
            }
            "id" | "role" | "href" | "src" | "aria-label" | "type" | "data-impeccable-ignore"
                if !is_expr =>
            {
                attrs.push((attr_name.to_string(), val));
            }
            _ => {}
        }
    }
    None
}

/// Extract static HTML markup + embedded `<style>` text from `.astro`, `.vue`, `.svelte`,
/// or `.jsx`/`.tsx` importer files.
fn extract_importer_markup_and_styles(
    importer_path: &str,
    src: &str,
    bindings: &[ModuleImportBinding],
    other_module_idents: &[String],
) -> (String, Vec<String>) {
    let lower = importer_path.to_ascii_lowercase();
    if lower.ends_with(".astro") {
        // Strip leading `--- ... ---` frontmatter fence.
        let body = if let Some(rest) = src.trim_start().strip_prefix("---") {
            if let Some(end) = rest.find("\n---") {
                &rest[end + 4..]
            } else {
                src
            }
        } else {
            src
        };
        return extract_html_template_and_styles(body);
    }
    if lower.ends_with(".vue") {
        static TEMPLATE_RE: Lazy<Regex> =
            Lazy::new(|| Regex::new(r"(?is)<template[^>]*>([\s\S]*?)</template>").unwrap());
        let markup = TEMPLATE_RE
            .captures(src)
            .map(|c| c[1].to_string())
            .unwrap_or_default();
        let (_, styles) = extract_html_template_and_styles(src);
        return (markup, styles);
    }
    if lower.ends_with(".svelte") {
        static SCRIPT_RE: Lazy<Regex> =
            Lazy::new(|| Regex::new(r"(?is)<script\b[^>]*>[\s\S]*?</script>").unwrap());
        let no_script = SCRIPT_RE.replace_all(src, "");
        return extract_html_template_and_styles(&no_script);
    }
    (
        synthesize_jsx_markup(src, bindings, other_module_idents),
        Vec::new(),
    )
}

fn extract_html_template_and_styles(src: &str) -> (String, Vec<String>) {
    static STYLE_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?is)<style\b[^>]*>([\s\S]*?)</style>").unwrap());
    static SCRIPT_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(?is)<script\b[^>]*>[\s\S]*?</script>").unwrap());
    let mut styles = Vec::new();
    for cap in STYLE_RE.captures_iter(src) {
        let s = cap[1].trim();
        if !s.is_empty() {
            styles.push(s.to_string());
        }
    }
    let without_styles = STYLE_RE.replace_all(src, "");
    let without_scripts = SCRIPT_RE.replace_all(&without_styles, "");
    // Mark PascalCase Astro/Vue/Svelte component tags as unknown-bg wrappers so
    // `gradient-text` does not falsely read through an imported component's background.
    static COMP_OPEN_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"<([A-Z][A-Za-z0-9_.-]*)(\s[^>]*)?>").unwrap());
    static COMP_CLOSE_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"</[A-Z][A-Za-z0-9_.-]*\s*>").unwrap());
    let marked = COMP_OPEN_RE.replace_all(&without_scripts, |caps: &regex::Captures| {
        let rest = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        if rest.trim_end().ends_with('/') {
            "<div data-impeccable-unknown-bg=\"1\"></div>".to_string()
        } else {
            "<div data-impeccable-unknown-bg=\"1\">".to_string()
        }
    });
    let marked = COMP_CLOSE_RE.replace_all(&marked, "</div>");
    // Mark elements with Vue `:class` / `v-bind:class` or Svelte `class:*` directives as
    // having conditional backgrounds so a conditionally toggled surface is never trusted as fixed.
    static DYN_TMPL_CLS_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"<([a-z][a-z0-9_-]*)([^>]*\b(?::class|v-bind:class|class:[A-Za-z_-][A-Za-z0-9_-]*)\s*=[^>]*)>"#)
            .unwrap()
    });
    let marked = DYN_TMPL_CLS_RE.replace_all(&marked, |caps: &regex::Captures| {
        let tag = &caps[1];
        let rest = &caps[2];
        if rest.trim_end().ends_with('/') {
            let trimmed = rest.trim_end().trim_end_matches('/');
            format!("<{tag}{trimmed} data-impeccable-unknown-bg=\"1\" />")
        } else {
            format!("<{tag}{rest} data-impeccable-unknown-bg=\"1\">")
        }
    });
    (marked.into_owned(), styles)
}

/// Extract ONLY `:root` / `html` custom-property (`--*`) declarations from an unimported
/// project token stylesheet so `var(--...)` values resolve without ever injecting
/// selector/background rules from a stylesheet the component never imported.
fn extract_root_custom_props_only(css: &str) -> Option<String> {
    static COMMENT_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?s)/\*.*?\*/").unwrap());
    static CUSTOM_PROP_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"(--[A-Za-z0-9_-]+)\s*:\s*([^;{}]+);?").unwrap());
    let stripped = COMMENT_RE.replace_all(css, " ");
    let bytes = stripped.as_bytes();
    let mut i = 0usize;
    let mut seg_start = 0usize;
    let mut decls = Vec::new();
    let mut depth = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                if depth == 0 {
                    let header = stripped[seg_start..i].trim().to_ascii_lowercase();
                    let is_root = header
                        .split(',')
                        .map(str::trim)
                        .any(|s| matches!(s, ":root" | "html"));
                    if let Some(close) = find_balanced_brace(&stripped, i) {
                        if is_root {
                            let body = &stripped[i + 1..close];
                            for cap in CUSTOM_PROP_RE.captures_iter(body) {
                                let name = cap[1].trim();
                                let val = cap[2].trim();
                                if !val.is_empty() {
                                    decls.push(format!("{name}: {val};"));
                                }
                            }
                        }
                        i = close + 1;
                        seg_start = i;
                        continue;
                    }
                }
                depth += 1;
                seg_start = i + 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                seg_start = i + 1;
            }
            b';' if depth == 0 => {
                seg_start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if decls.is_empty() {
        None
    } else {
        Some(format!(":root {{\n  {}\n}}", decls.join("\n  ")))
    }
}

/// Check whether a parsed importer file references `token` outside statically understood
/// `class` / `className` markup attributes — e.g. inside `<script>el.classList.add('title')</script>`,
/// Astro frontmatter, or a JS variable (`const cls = 'title'`) — which could apply the class
/// to an unobserved element at runtime.
fn has_unobserved_token_in_importer(imp_path: &str, imp_src: &str, token: &str) -> bool {
    if has_dynamic_prefix_for_token(imp_src, token) {
        return true;
    }
    let lower = imp_path.to_ascii_lowercase();
    // 1. In Astro/Vue/Svelte, any reference inside `<script>...</script>` or Astro frontmatter
    //    is outside static markup and counts as unobserved.
    if lower.ends_with(".astro") || lower.ends_with(".vue") || lower.ends_with(".svelte") {
        if lower.ends_with(".astro") {
            if let Some(rest) = imp_src.trim_start().strip_prefix("---") {
                if let Some(end) = rest.find("\n---") {
                    if contains_word_token(&rest[..end], token) {
                        return true;
                    }
                }
            }
        }
        static SCRIPT_BODY_RE: Lazy<Regex> =
            Lazy::new(|| Regex::new(r"(?is)<script\b[^>]*>([\s\S]*?)</script>").unwrap());
        for cap in SCRIPT_BODY_RE.captures_iter(imp_src) {
            if contains_word_token(&cap[1], token) {
                return true;
            }
        }
    }

    // 2. Any quoted string literal (`'...'`, `"..."`, `` `...` ``) outside `<style>`, comments,
    //    `import ...` lines, and direct `class`/`className` attribute spans that contains `token`
    //    (e.g. `const cls = 'title'`, `classList.add('title')`, `<Card titleClass="title" />`).
    let direct_class_spans = collect_direct_class_attr_spans(imp_src);
    let bytes = imp_src.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    'lit_scan: while i < len {
        // Skip `<style ...>...</style>` blocks.
        if bytes[i] == b'<'
            && bytes.len() >= i + 6
            && bytes[i..i + 6].eq_ignore_ascii_case(b"<style")
            && bytes
                .get(i + 6)
                .is_some_and(|&b| b.is_ascii_whitespace() || b == b'>')
        {
            let mut k = i + 6;
            while k + 8 <= len {
                if bytes[k..k + 8].eq_ignore_ascii_case(b"</style>") {
                    i = k + 8;
                    continue 'lit_scan;
                }
                k += 1;
            }
            break;
        }
        // Skip JS comments.
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        if matches!(bytes[i], b'\'' | b'"' | b'`') {
            let q = bytes[i];
            let lit_start = i + 1;
            let mut k = lit_start;
            while k < len && bytes[k] != q {
                if bytes[k] == b'\\' {
                    k += 2;
                    continue;
                }
                k += 1;
            }
            if k < len {
                if !pos_in_spans(lit_start, &direct_class_spans) {
                    let line_start = imp_src[..i].rfind('\n').map(|p| p + 1).unwrap_or(0);
                    let line_prefix = imp_src[line_start..i].trim_start();
                    let is_import =
                        line_prefix.starts_with("import ") || line_prefix.starts_with("import\t");
                    if !is_import && contains_word_token(&imp_src[lit_start..k], token) {
                        return true;
                    }
                }
                i = k + 1;
                continue;
            }
        }
        i += 1;
    }
    false
}

/// Collect transitive CSS `@import` targets for a stylesheet (cycle-safe, max depth 8).
fn collect_transitive_css_imports(
    css_path: &str,
    all_files: &[String],
    visited: &mut HashSet<String>,
    out_sources: &mut Vec<String>,
    depth: usize,
) {
    if depth > 8 {
        return;
    }
    let canon = canonical_str(css_path);
    if !visited.insert(canon) {
        return;
    }
    let Ok(text) = std::fs::read_to_string(css_path) else {
        return;
    };
    static CSS_IMPORT_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"@import\s+(?:url\(\s*)?['"]?([^'");\s]+)['"]?\s*\)?"#).unwrap()
    });
    let dir = jsp::dirname(css_path);
    for cap in CSS_IMPORT_RE.captures_iter(&text) {
        let spec = &cap[1];
        if let Some(resolved) = resolve_import(spec, &dir, all_files) {
            if resolved.to_ascii_lowercase().ends_with(".css") {
                if let Ok(imp_text) = std::fs::read_to_string(&resolved) {
                    out_sources.push(imp_text);
                }
                collect_transitive_css_imports(&resolved, all_files, visited, out_sources, depth + 1);
            }
        }
    }
}

/// Extract CSS stylesheet imports from an importer file in exact authored source order,
/// returning resolved `(canonical_path, raw_path)` pairs.
fn extract_ordered_css_imports(
    imp_src: &str,
    imp_dir: &str,
    project_files: &[String],
) -> Vec<(String, String)> {
    static ORDERED_CSS_IMPORT_RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r#"(?:import(?:\s+[^'"]+\s+from)?\s*|require\s*\(\s*|href\s*=\s*)['"]([^'"]+\.css)['"]"#)
            .unwrap()
    });
    let mut out: Vec<(String, String)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for cap in ORDERED_CSS_IMPORT_RE.captures_iter(imp_src) {
        let spec = &cap[1];
        let resolved = if let Some(r) = resolve_import(spec, imp_dir, project_files) {
            r
        } else if spec.starts_with('.') {
            jsp::resolve(imp_dir, &[spec])
        } else {
            continue;
        };
        let canon = canonical_str(&resolved);
        if seen.insert(canon.clone()) {
            out.push((canon, resolved));
        }
    }
    out
}

/// Build the synthesized HTML document wrapping `markup`, `before_css`, `target_css`, and
/// `after_css` in exact authored cascade order, returning `(synthesized_html, target_css_span)`.
fn build_synthesized_html(
    markup: &str,
    before_css: &[String],
    target_css: &str,
    after_css: &[String],
) -> (String, (usize, usize)) {
    let mut html = String::with_capacity(markup.len() + target_css.len() + 256);
    let already_has_doc = markup.to_ascii_lowercase().contains("<html")
        && markup.to_ascii_lowercase().contains("<body");
    if already_has_doc {
        let mut head_styles = String::new();
        for s in before_css {
            head_styles.push_str("<style>\n");
            head_styles.push_str(s);
            head_styles.push_str("\n</style>\n");
        }
        head_styles.push_str("<style>\n");
        let target_offset_in_head = head_styles.len();
        head_styles.push_str(target_css);
        let target_end_in_head = head_styles.len();
        head_styles.push_str("\n</style>\n");
        for s in after_css {
            head_styles.push_str("<style>\n");
            head_styles.push_str(s);
            head_styles.push_str("\n</style>\n");
        }

        let lower = markup.to_ascii_lowercase();
        if let Some(pos) = lower.find("</head>") {
            html.push_str(&markup[..pos]);
            let base = html.len();
            html.push_str(&head_styles);
            html.push_str(&markup[pos..]);
            return (html, (base + target_offset_in_head, base + target_end_in_head));
        }
        let base = 0;
        html.push_str(&head_styles);
        html.push_str(markup);
        return (html, (base + target_offset_in_head, base + target_end_in_head));
    }

    html.push_str("<!doctype html><html><head>\n");
    for s in before_css {
        html.push_str("<style>\n");
        html.push_str(s);
        html.push_str("\n</style>\n");
    }
    html.push_str("<style>\n");
    let target_start = html.len();
    html.push_str(target_css);
    let target_end = html.len();
    html.push_str("\n</style>\n");
    for s in after_css {
        html.push_str("<style>\n");
        html.push_str(s);
        html.push_str("\n</style>\n");
    }
    html.push_str("</head><body>\n");
    html.push_str(markup);
    html.push_str("\n</body></html>\n");
    (html, (target_start, target_end))
}

fn contains_word_token(haystack: &str, token: &str) -> bool {
    if token.is_empty() || haystack.len() < token.len() {
        return false;
    }
    let hb = haystack.as_bytes();
    let tb = token.as_bytes();
    let is_tok_char = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(token) {
        let pos = start + rel;
        let end = pos + tb.len();
        let before_ok = pos == 0 || !is_tok_char(hb[pos - 1]);
        let after_ok = end == hb.len() || !is_tok_char(hb[end]);
        if before_ok && after_ok {
            return true;
        }
        start = pos + 1;
    }
    false
}

/// Detect dynamic template-prefix concatenation inside an importer (e.g. `` `hero-${kind}` ``)
/// that could synthesize `token` (e.g. `hero-card`).
fn has_dynamic_prefix_for_token(src: &str, token: &str) -> bool {
    static DYN_PREFIX_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"([A-Za-z_][A-Za-z0-9_-]*-)\$\{").unwrap());
    for cap in DYN_PREFIX_RE.captures_iter(src) {
        if token.starts_with(&cap[1]) {
            return true;
        }
    }
    false
}

/// Nearest app/package root for `css_file`: prefers a nearer framework config
/// (`next.config.*`, `astro.config.*`, `vite.config.*`, `nuxt.config.*`, `svelte.config.*`)
/// inside the owning `project_roots` boundary so nested apps and standalone fixtures
/// do not walk an entire surrounding repository.
fn nearest_app_root(css_file: &str) -> String {
    const APP_MARKERS: &[&str] = &[
        "next.config.mjs",
        "next.config.js",
        "next.config.ts",
        "next.config.cjs",
        "astro.config.mjs",
        "astro.config.ts",
        "astro.config.js",
        "nuxt.config.ts",
        "nuxt.config.js",
        "svelte.config.js",
        "svelte.config.ts",
        "vite.config.ts",
        "vite.config.js",
        "vite.config.mjs",
    ];
    let roots = project_roots(css_file);
    let base_root = roots
        .first()
        .cloned()
        .unwrap_or_else(|| jsp::dirname(css_file));
    let mut dir = jsp::dirname(&jsp::resolve(css_file, &[]));
    while dir.len() > base_root.len() && dir.starts_with(&base_root) {
        if APP_MARKERS
            .iter()
            .any(|m| std::path::Path::new(&jsp::join(&[&dir, m])).exists())
        {
            return dir;
        }
        let parent = jsp::dirname(&dir);
        if parent == dir {
            break;
        }
        dir = parent;
    }
    base_root
}

/// Build Phase 1 standalone CSS pairings for the target `.css` files discovered in a directory scan.
///
/// `target_css_files`: candidate `.css` files (not already linked from HTML `<link>`).
/// `import_graph`: `(importer_file, Vec<imported_file>)` from `build_import_graph_reporting`.
/// Returns a map from canonical CSS file path -> [`PairedStandaloneCss`].
pub fn build_paired_standalone_css(
    target_css_files: &[String],
    import_graph: &[(String, Vec<String>)],
) -> HashMap<String, PairedStandaloneCss> {
    let mut result = HashMap::new();
    if target_css_files.is_empty() {
        return result;
    }

    // Build reverse lookup: canonical css path -> Vec<importer file path>
    // Also follow CSS `@import` transitively (if `index.astro` imports `main.css` which `@import`s `sub.css`).
    let mut direct_importers: HashMap<String, Vec<String>> = HashMap::new();
    let mut forward_imports: HashMap<String, Vec<String>> = HashMap::new();
    for (importer, imports) in import_graph {
        let imp_canon = canonical_str(importer);
        forward_imports.insert(imp_canon.clone(), imports.clone());
        for target in imports {
            let t_canon = canonical_str(target);
            let slot = direct_importers.entry(t_canon).or_default();
            if !slot.contains(importer) {
                slot.push(importer.clone());
            }
        }
    }

    // Collect project files once per unique project root for cross-sheet & closed-world checks.
    struct RootCacheEntry {
        files: Vec<String>,
        truncated: bool,
        /// Shared non-module `.css` sheets `(canonical_path, content)` for O(N) memory reuse.
        non_module_css_sheets: Rc<Vec<(String, Rc<String>)>>,
        has_multi_theme: bool,
    }
    let mut root_cache: HashMap<String, RootCacheEntry> = HashMap::new();
    // File contents cache to avoid re-reading project files across multiple target `.css` files.
    let mut file_text_cache: HashMap<String, Rc<String>> = HashMap::new();

    for css_file in target_css_files {
        let css_canon = canonical_str(css_file);
        let target_css_src = if let Some(s) = file_text_cache.get(css_file) {
            Rc::clone(s)
        } else {
            let Ok(text) = std::fs::read_to_string(css_file) else {
                continue;
            };
            let rc = Rc::new(text);
            file_text_cache.insert(css_file.to_string(), Rc::clone(&rc));
            rc
        };
        let is_css_module = is_css_module_path(css_file);

        // Ensure project root cache is populated (once per project root, sharing all CSS via Rc).
        let root_key = nearest_app_root(css_file);
        if !root_cache.contains_key(&root_key) {
            let mut files = Vec::new();
            let mut budget = MAX_PROJECT_FILES;
            let mut truncated = false;
            walk_project_files(&root_key, &mut files, &mut budget, &mut truncated);
            let mut sheets: Vec<(String, Rc<String>)> = Vec::new();
            let mut has_multi_theme = false;
            for pf in &files {
                if pf.to_ascii_lowercase().ends_with(".css") {
                    let text_rc = if let Some(s) = file_text_cache.get(pf) {
                        Some(Rc::clone(s))
                    } else if let Ok(t) = std::fs::read_to_string(pf) {
                        let rc = Rc::new(t);
                        file_text_cache.insert(pf.clone(), Rc::clone(&rc));
                        Some(rc)
                    } else {
                        None
                    };
                    if let Some(s) = text_rc {
                        if !has_multi_theme && css_has_multi_theme_markers(&s) {
                            has_multi_theme = true;
                        }
                        // Never pool private `*.module.css` files into cross-sheet rules so
                        // same-named private module classes cannot collide across modules.
                        if !is_css_module_path(pf) {
                            sheets.push((canonical_str(pf), s));
                        }
                    }
                }
            }
            root_cache.insert(
                root_key.clone(),
                RootCacheEntry {
                    files,
                    truncated,
                    non_module_css_sheets: Rc::new(sheets),
                    has_multi_theme,
                },
            );
        }
        let (project_files, project_walk_truncated, project_css_sheets, root_multi_theme) = {
            let entry = &root_cache[&root_key];
            (
                entry.files.clone(),
                entry.truncated,
                Rc::clone(&entry.non_module_css_sheets),
                entry.has_multi_theme,
            )
        };
        let project_has_multi_theme =
            root_multi_theme || css_has_multi_theme_markers(&target_css_src);

        let mut read_cached = |path: &str| -> Option<Rc<String>> {
            if let Some(s) = file_text_cache.get(path) {
                return Some(Rc::clone(s));
            }
            let text = std::fs::read_to_string(path).ok()?;
            let rc = Rc::new(text);
            file_text_cache.insert(path.to_string(), Rc::clone(&rc));
            Some(rc)
        };

        // Find all markup importers (direct, or via CSS `@import` chain of length <= 4).
        let mut importer_files: Vec<String> = Vec::new();
        let mut queue: Vec<String> = vec![css_canon.clone()];
        let mut seen_css: HashSet<String> = HashSet::new();
        let mut steps = 0usize;
        while let Some(cur) = queue.pop() {
            if steps > 16 || !seen_css.insert(cur.clone()) {
                continue;
            }
            steps += 1;
            if let Some(imps) = direct_importers.get(&cur) {
                for imp in imps {
                    if imp.to_ascii_lowercase().ends_with(".css") {
                        queue.push(canonical_str(imp));
                    } else if is_importer_markup_file(imp) && !importer_files.contains(imp) {
                        importer_files.push(imp.clone());
                    }
                }
            }
        }

        // Always scan project files outside the scanned subset too so partial-dir or
        // single-file invocations still find sibling/cross-dir importers (e.g. a second
        // page importing the same `.module.css` with dynamic `styles[kind]`).
        let mut seen_importer_canons: HashSet<String> =
            importer_files.iter().map(|p| canonical_str(p)).collect();
        for pf in &project_files {
            if !is_importer_markup_file(pf) {
                continue;
            }
            let pf_canon = canonical_str(pf);
            if seen_importer_canons.contains(&pf_canon) {
                continue;
            }
            let Some(text) = read_cached(pf) else {
                continue;
            };
            if !text.contains(".css") {
                continue;
            }
            let pf_dir = jsp::dirname(pf);
            static SPEC_RE: Lazy<Regex> =
                Lazy::new(|| Regex::new(r#"['"]([^'"]+\.css)['"]"#).unwrap());
            for cap in SPEC_RE.captures_iter(&text) {
                let spec = &cap[1];
                let resolved_canon = if let Some(res) = resolve_import(spec, &pf_dir, &project_files)
                {
                    canonical_str(&res)
                } else if spec.starts_with('.') {
                    canonical_str(&jsp::resolve(&pf_dir, &[spec]))
                } else {
                    continue;
                };
                if resolved_canon == css_canon && seen_importer_canons.insert(pf_canon.clone()) {
                    importer_files.push(pf.clone());
                    break;
                }
            }
        }

        if importer_files.is_empty() {
            continue;
        }

        // For each importer, parse bindings / bailouts and synthesize its HTML doc.
        let mut module_closed_world = is_css_module && !project_walk_truncated;
        let mut module_bailout_reason: Option<String> = if is_css_module && project_walk_truncated {
            Some("project file walk hit file/size cap; cannot prove all CSS Module importers are observed".to_string())
        } else {
            None
        };
        let mut docs: Vec<PairedCssDoc> = Vec::new();
        let mut parsed_importer_canons: HashSet<String> = HashSet::new();
        let mut cond_classes: HashSet<String> = HashSet::new();
        let mut uncond_classes: HashSet<String> = HashSet::new();
        let mut cotoggled_map: HashMap<String, Vec<String>> = HashMap::new();

        for imp in &importer_files {
            let Some(imp_src) = read_cached(imp) else {
                if is_css_module {
                    module_closed_world = false;
                    module_bailout_reason = Some(format!("could not read CSS Module importer {imp}"));
                }
                continue;
            };
            let imp_dir = jsp::dirname(imp);
            let bindings = if is_css_module {
                let (b, bailout) =
                    parse_module_imports_for_css(&imp_src, &imp_dir, &css_canon, &project_files);
                if let Some(reason) = bailout {
                    module_closed_world = false;
                    if module_bailout_reason.is_none() {
                        module_bailout_reason = Some(reason);
                    }
                }
                if b.is_empty() && module_bailout_reason.is_none() {
                    module_closed_world = false;
                    module_bailout_reason = Some(format!(
                        "CSS Module imported without static binding in {}",
                        jsp::basename(imp)
                    ));
                }
                b
            } else {
                Vec::new()
            };
            let other_module_idents =
                parse_other_module_bindings(&imp_src, &imp_dir, &css_canon, &project_files);

            collect_importer_conditional_classes(
                imp,
                &imp_src,
                &bindings,
                &mut cond_classes,
                &mut uncond_classes,
                &mut cotoggled_map,
            );
            let (markup, inline_styles) = extract_importer_markup_and_styles(
                imp,
                &imp_src,
                &bindings,
                &other_module_idents,
            );
            if markup.trim().is_empty() {
                continue;
            }

            // Collect non-module sibling CSS in EXACT authored import order so later
            // overrides stay after the target stylesheet in the synthesized cascade.
            let mut before_target_css: Vec<String> = Vec::new();
            let mut after_target_css: Vec<String> = Vec::new();
            let mut seen_sibling_canons: HashSet<String> = HashSet::new();

            // 1. From unimported shallow token sheets (`*token*`, `*variable*`, `theme.css`),
            //    inject ONLY `:root` / `html` custom-property (`--*`) declarations so `var(--...)`
            //    tokens resolve without ever inventing selector/background rules from a sheet
            //    the component never imported. (If the component DOES import that sheet, step 3
            //    includes it in full at its exact authored position.)
            for pf in &project_files {
                let base = jsp::basename(pf).to_ascii_lowercase();
                if (base.contains("token") || base.contains("variable") || base == "theme.css")
                    && base.ends_with(".css")
                    && !is_css_module_path(pf)
                {
                    let pf_canon = canonical_str(pf);
                    if pf_canon != css_canon {
                        if let Some(s) = read_cached(pf) {
                            if let Some(root_vars) = extract_root_custom_props_only(&s) {
                                before_target_css.push(root_vars);
                            }
                        }
                    }
                }
            }

            // 2. Transitive CSS `@import`s inside the target stylesheet come before its rules.
            let mut visited_css = HashSet::new();
            collect_transitive_css_imports(
                css_file,
                &project_files,
                &mut visited_css,
                &mut before_target_css,
                0,
            );

            // 3. Direct non-module CSS imports in the importer, preserving before vs after target.
            let ordered_imports = extract_ordered_css_imports(&imp_src, &imp_dir, &project_files);
            let mut seen_target_import = false;
            for (t_canon, t_path) in &ordered_imports {
                if t_canon == &css_canon {
                    seen_target_import = true;
                    continue;
                }
                if is_css_module_path(t_path) {
                    // Never inject another CSS Module's private classes into the synthesized doc.
                    continue;
                }
                if seen_sibling_canons.insert(t_canon.clone()) {
                    if let Some(s) = read_cached(t_path) {
                        if seen_target_import {
                            after_target_css.push((*s).clone());
                        } else {
                            before_target_css.push((*s).clone());
                        }
                    }
                }
            }

            // Fallback: include any non-module CSS forward imports from `graph` not matched above.
            let imp_canon = canonical_str(imp);
            if let Some(imp_targets) = forward_imports.get(&imp_canon) {
                for t in imp_targets {
                    if t.to_ascii_lowercase().ends_with(".css") && !is_css_module_path(t) {
                        let t_canon = canonical_str(t);
                        if t_canon != css_canon && seen_sibling_canons.insert(t_canon) {
                            if let Some(s) = read_cached(t) {
                                before_target_css.push((*s).clone());
                            }
                        }
                    }
                }
            }

            // 4. Component inline `<style>` blocks (Astro/Vue/Svelte) appear after imports.
            after_target_css.extend(inline_styles);

            let (synthesized_html, target_css_span) = build_synthesized_html(
                &markup,
                &before_target_css,
                &target_css_src,
                &after_target_css,
            );
            let mut all_siblings = before_target_css;
            all_siblings.extend(after_target_css);
            parsed_importer_canons.insert(imp_canon);
            docs.push(PairedCssDoc {
                importer_path: imp.clone(),
                synthesized_html,
                target_css_span,
                sibling_css_sources: all_siblings,
            });
        }

        if docs.is_empty() {
            continue;
        }

        // For global `.css` files, classify each selector anchor token as closed-world vs open-world
        // by scanning every non-CSS source/template file in the project root.
        let mut closed_world_tokens = HashSet::new();
        let mut open_world_tokens = HashSet::new();
        if !is_css_module {
            let anchors = extract_css_selector_anchors(&target_css_src);
            if project_walk_truncated {
                // Incomplete project scan cannot prove global selectors are closed-world.
                open_world_tokens.extend(anchors);
            } else if !anchors.is_empty() {
                for token in &anchors {
                    let mut is_open = false;
                    // Check for dynamic template prefixes or script/variable references
                    // (e.g. `classList.add('title')`, `const c = 'title'`) inside parsed importers.
                    for imp in &importer_files {
                        if let Some(imp_src) = read_cached(imp) {
                            if has_unobserved_token_in_importer(imp, &imp_src, token) {
                                is_open = true;
                                break;
                            }
                        }
                    }
                    if !is_open {
                        for pf in &project_files {
                            if pf.to_ascii_lowercase().ends_with(".css") {
                                continue;
                            }
                            if parsed_importer_canons.contains(&canonical_str(pf)) {
                                continue;
                            }
                            if let Some(text) = read_cached(pf) {
                                if contains_word_token(&text, token)
                                    || has_dynamic_prefix_for_token(&text, token)
                                {
                                    is_open = true;
                                    break;
                                }
                            }
                        }
                    }
                    if is_open {
                        open_world_tokens.insert(token.clone());
                    } else {
                        closed_world_tokens.insert(token.clone());
                    }
                }
            }
        }

        let conditional_only_classes: HashSet<String> = cond_classes
            .into_iter()
            .filter(|c| !uncond_classes.contains(c))
            .collect();
        let mut cotoggled_class_groups: Vec<Vec<String>> = cotoggled_map
            .into_values()
            .filter(|g| g.len() >= 2)
            .collect();
        cotoggled_class_groups.sort();
        cotoggled_class_groups.dedup();

        result.insert(
            css_canon.clone(),
            PairedStandaloneCss {
                css_path: css_file.clone(),
                css_canon,
                is_css_module,
                module_closed_world,
                module_bailout_reason,
                docs,
                project_css_sheets,
                project_has_multi_theme,
                closed_world_tokens,
                open_world_tokens,
                conditional_only_classes,
                cotoggled_class_groups,
            },
        );
    }

    result
}

/// Convenience helper for `impeccable-distill` (given `PathBuf` slice).
pub fn build_paired_standalone_css_for_paths(
    all_scan_files: &[PathBuf],
    standalone_css_files: &[PathBuf],
) -> HashMap<PathBuf, PairedStandaloneCss> {
    if standalone_css_files.is_empty() {
        return HashMap::new();
    }
    let all_strs: Vec<String> = all_scan_files
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let target_strs: Vec<String> = standalone_css_files
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let graph = crate::file_system::build_import_graph(&all_strs);
    build_paired_standalone_css(&target_strs, &graph)
        .into_iter()
        .map(|(k, v)| (PathBuf::from(k), v))
        .collect()
}

/// Parsed lightweight CSS rule block with exact 1-based declaration line numbers.
struct CssRuleLineBlock {
    selector: String,
    decls: Vec<(String, String, usize)>, // (prop_lower, value_trimmed, line_1based)
}

fn parse_css_rule_line_blocks(css_src: &str) -> Vec<CssRuleLineBlock> {
    let bytes = css_src.as_bytes();
    let len = bytes.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut seg_start = 0usize;
    let mut brace_kinds: Vec<bool> = Vec::new(); // true = nested at-rule, false = decl block
    let mut active_rule: Option<CssRuleLineBlock> = None;
    let mut quote: Option<u8> = None;

    while i < len {
        let b = bytes[i];
        if b == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        if let Some(q) = quote {
            if b == b'\\' && i + 1 < len {
                if bytes[i + 1] == b'\n' {
                    line += 1;
                }
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if i + 1 < len && b == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    line += 1;
                }
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        match b {
            b'\'' | b'"' => quote = Some(b),
            b'{' => {
                let header = css_src[seg_start..i].trim();
                let header_lower = header.to_ascii_lowercase();
                let is_nested_at = header.starts_with('@')
                    && !header_lower.starts_with("@font-face")
                    && !header_lower.starts_with("@page")
                    && !header_lower.starts_with("@keyframes")
                    && !header_lower.starts_with("@-webkit-keyframes");
                if is_nested_at {
                    brace_kinds.push(true);
                } else {
                    brace_kinds.push(false);
                    if active_rule.is_none() && !header.starts_with('@') && !header.is_empty() {
                        active_rule = Some(CssRuleLineBlock {
                            selector: header.to_string(),
                            decls: Vec::new(),
                        });
                    }
                }
                seg_start = i + 1;
            }
            b';' if active_rule.is_some() => {
                let raw = css_src[seg_start..i].trim();
                if let Some((prop, val)) = raw.split_once(':') {
                    let decl_offset = seg_start
                        + css_src[seg_start..i]
                            .bytes()
                            .take_while(|c| c.is_ascii_whitespace())
                            .count();
                    let decl_line = 1 + css_src[..decl_offset]
                        .bytes()
                        .filter(|&c| c == b'\n')
                        .count();
                    if let Some(rule) = active_rule.as_mut() {
                        rule.decls.push((
                            prop.trim().to_ascii_lowercase(),
                            val.trim().to_string(),
                            decl_line,
                        ));
                    }
                }
                seg_start = i + 1;
            }
            b'}' => {
                if let Some(mut rule) = active_rule.take() {
                    let tail = css_src[seg_start..i].trim();
                    if let Some((prop, val)) = tail.split_once(':') {
                        let decl_offset = seg_start
                            + css_src[seg_start..i]
                                .bytes()
                                .take_while(|c| c.is_ascii_whitespace())
                                .count();
                        let decl_line = 1 + css_src[..decl_offset]
                            .bytes()
                            .filter(|&c| c == b'\n')
                            .count();
                        rule.decls.push((
                            prop.trim().to_ascii_lowercase(),
                            val.trim().to_string(),
                            decl_line,
                        ));
                    }
                    out.push(rule);
                }
                brace_kinds.pop();
                seg_start = i + 1;
            }
            b';' => {
                seg_start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    let _ = line;
    out
}

/// Extract `(tag_lower, classes, optional_id)` for all HTML start tags on 1-based `html_line`.
fn extract_element_identities_at_line(
    html_src: &str,
    html_line: f64,
) -> Vec<(String, HashSet<String>, Option<String>)> {
    let target_line = html_line as usize;
    if target_line == 0 {
        return Vec::new();
    }
    let Some(line_text) = html_src.lines().nth(target_line.saturating_sub(1)) else {
        return Vec::new();
    };
    static TAG_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"<([A-Za-z][A-Za-z0-9_-]*)([^>]*)>").unwrap());
    static CLASS_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r#"\bclass\s*=\s*["']([^"']+)["']"#).unwrap());
    static ID_RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r#"\bid\s*=\s*["']([^"']+)["']"#).unwrap());
    let mut out = Vec::new();
    for cap in TAG_RE.captures_iter(line_text) {
        let tag = cap[1].to_ascii_lowercase();
        let attrs = &cap[2];
        let classes: HashSet<String> = CLASS_RE
            .captures(attrs)
            .map(|c| c[1].split_whitespace().map(str::to_string).collect())
            .unwrap_or_default();
        let id = ID_RE.captures(attrs).map(|c| c[1].to_string());
        out.push((tag, classes, id));
    }
    out
}

fn selector_matches_element_identity(
    selector: &str,
    tag: &str,
    classes: &HashSet<String>,
    id: Option<&str>,
) -> bool {
    for part in selector.split(',') {
        let trimmed = part.trim();
        let last_compound = trimmed
            .rsplit(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~'))
            .find(|s| !s.is_empty())
            .unwrap_or(trimmed);
        let anchors = extract_single_selector_anchors(last_compound);
        if !anchors.is_empty() {
            if anchors
                .iter()
                .all(|a| classes.contains(a) || id.is_some_and(|i| i == a))
            {
                return true;
            }
        } else {
            let lead_tag: String = last_compound
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if !lead_tag.is_empty() && lead_tag.eq_ignore_ascii_case(tag) {
                return true;
            }
        }
    }
    false
}

fn hex_color_matches_css_value(hex: &str, val_lower: &str) -> bool {
    let h = hex.trim().trim_start_matches('#').to_ascii_lowercase();
    if val_lower.contains(&format!("#{h}")) {
        return true;
    }
    if h.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&h[0..2], 16),
            u8::from_str_radix(&h[2..4], 16),
            u8::from_str_radix(&h[4..6], 16),
        ) {
            let compact = format!("{r},{g},{b}");
            let spaced = format!("{r}, {g}, {b}");
            let space_sep = format!("{r} {g} {b}");
            let no_spaces: String = val_lower.chars().filter(|c| !c.is_ascii_whitespace()).collect();
            if no_spaces.contains(&compact)
                || val_lower.contains(&spaced)
                || val_lower.contains(&space_sep)
            {
                return true;
            }
        }
    }
    false
}

fn decl_matches_rule_and_snippet(
    rule_id: &str,
    prop_lower: &str,
    val_raw: &str,
    snippet: &str,
) -> (bool, bool) {
    // Returns `(prop_matches, value_strongly_matches)`
    let val_lower = val_raw.to_ascii_lowercase();
    match rule_id {
        "gradient-text" => {
            let prop_ok = matches!(prop_lower, "background-clip" | "-webkit-background-clip");
            (prop_ok, prop_ok && val_lower.contains("text"))
        }
        "dark-glow" => {
            let prop_ok = matches!(prop_lower, "box-shadow" | "text-shadow");
            if !prop_ok || val_lower == "none" {
                return (false, false);
            }
            static HEX_RE: Lazy<Regex> =
                Lazy::new(|| Regex::new(r"#[0-9a-fA-F]{3,8}\b").unwrap());
            let hex_match = HEX_RE
                .find_iter(snippet)
                .any(|m| hex_color_matches_css_value(m.as_str(), &val_lower));
            if hex_match {
                return (true, true);
            }
            // Reject obviously neutral black/white elevation shadows (`rgba(0,0,0,...)`).
            let no_ws: String = val_lower.chars().filter(|c| !c.is_ascii_whitespace()).collect();
            let is_pure_neutral = no_ws.contains("rgba(0,0,0,")
                || no_ws.contains("rgb(0,0,0)")
                || no_ws.contains("rgba(255,255,255,");
            (true, !is_pure_neutral)
        }
        "extreme-negative-tracking" => {
            let prop_ok = prop_lower == "letter-spacing";
            (prop_ok, prop_ok && val_lower.trim_start().starts_with('-'))
        }
        "codex-grid-background" => {
            let prop_ok = matches!(
                prop_lower,
                "background" | "background-image" | "background-size"
            );
            let strong = prop_ok
                && (val_lower.contains("linear-gradient")
                    || prop_lower == "background-size");
            (prop_ok, strong)
        }
        "radial-halo" | "radial-spotlight-glow" => {
            let prop_ok = matches!(prop_lower, "background" | "background-image");
            (prop_ok, prop_ok && val_lower.contains("radial-gradient"))
        }
        _ => (false, false),
    }
}

/// Map a paired-HTML finding back to the exact 1-based declaration line in `css_src`
/// by matching the flagged HTML element's identity (from `html_src` at `html_line`)
/// and the finding's rule + snippet color/value against parsed CSS rule declarations.
pub fn find_finding_line_in_css(
    css_src: &str,
    rule_id: &str,
    snippet: &str,
    html_src: &str,
    html_line: f64,
) -> f64 {
    let blocks = parse_css_rule_line_blocks(css_src);
    let elems = extract_element_identities_at_line(html_src, html_line);

    // Tier 1: selector matches a flagged element on `html_line` AND declaration value strongly matches.
    if !elems.is_empty() {
        for b in &blocks {
            let matches_any = elems.iter().any(|(tag, classes, id)| {
                selector_matches_element_identity(&b.selector, tag, classes, id.as_deref())
            });
            if !matches_any {
                continue;
            }
            for (prop, val, line) in &b.decls {
                let (_, strong) = decl_matches_rule_and_snippet(rule_id, prop, val, snippet);
                if strong {
                    return *line as f64;
                }
            }
        }
        // Tier 2: selector matches a flagged element on `html_line` AND property matches.
        for b in &blocks {
            let matches_any = elems.iter().any(|(tag, classes, id)| {
                selector_matches_element_identity(&b.selector, tag, classes, id.as_deref())
            });
            if !matches_any {
                continue;
            }
            for (prop, val, line) in &b.decls {
                let (prop_ok, _) = decl_matches_rule_and_snippet(rule_id, prop, val, snippet);
                if prop_ok {
                    return *line as f64;
                }
            }
        }
    }

    // Tier 3: any rule whose declaration value strongly matches (e.g. hex color or negative tracking).
    for b in &blocks {
        for (prop, val, line) in &b.decls {
            let (_, strong) = decl_matches_rule_and_snippet(rule_id, prop, val, snippet);
            if strong {
                return *line as f64;
            }
        }
    }

    find_rule_line_in_css_fallback(css_src, rule_id)
}

/// Last-resort fallback line lookup when no element identity or strong declaration value matched.
fn find_rule_line_in_css_fallback(css_src: &str, rule_id: &str) -> f64 {
    let needle_pats: &[&str] = match rule_id {
        "gradient-text" => &["background-clip", "-webkit-background-clip"],
        "dark-glow" => &["box-shadow", "text-shadow"],
        "extreme-negative-tracking" => &["letter-spacing"],
        "codex-grid-background" => &["linear-gradient", "background-size"],
        "radial-halo" | "radial-spotlight-glow" => &["radial-gradient"],
        _ => &[],
    };
    for (idx, line) in css_src.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("/*") || trimmed.starts_with('*') || trimmed.starts_with("//") {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if needle_pats.iter().any(|p| lower.contains(p)) {
            return (idx + 1) as f64;
        }
    }
    1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_module_jsx_synthesis_and_closed_world_proof() {
        let dir = std::env::temp_dir().join(format!(
            "impeccable-css-graph-mod-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let css_path = dir.join("Card.module.css");
        let jsx_path = dir.join("Card.tsx");
        std::fs::write(
            &css_path,
            ".wrap { background: #0f172a; color: #f8fafc; }\n.glowCard { background: #1e293b; border: 1px solid #334155; box-shadow: 0 0 24px rgba(99, 102, 241, 0.55); }\n.gridBg { position: absolute; inset: 0; background-image: linear-gradient(rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.08) 1px, transparent 1px); background-size: 32px 32px; }\n",
        )
        .unwrap();
        std::fs::write(
            &jsx_path,
            "import styles from './Card.module.css';\nexport function Card() {\n  return (\n    <section className={styles.wrap}>\n      <div className={styles.gridBg} />\n      <article className={`box ${styles.glowCard}`}><h2>Metrics</h2></article>\n    </section>\n  );\n}\n",
        )
        .unwrap();

        let files = vec![
            css_path.to_string_lossy().into_owned(),
            jsx_path.to_string_lossy().into_owned(),
        ];
        let graph = crate::file_system::build_import_graph(&files);
        let paired = build_paired_standalone_css(&[files[0].clone()], &graph);
        let info = paired.values().next().expect("CSS module should be paired");
        assert!(info.is_css_module);
        assert!(info.module_closed_world, "bailout: {:?}", info.module_bailout_reason);
        assert_eq!(info.docs.len(), 1);
        let html = &info.docs[0].synthesized_html;
        assert!(html.contains("<section class=\"wrap\">"), "html={html}");
        assert!(html.contains("<div class=\"gridBg\"></div>"), "self-closing div must expand: {html}");
        assert!(html.contains("class=\"glowCard box\"") || html.contains("class=\"box glowCard\""), "html={html}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn css_module_dynamic_lookup_bails_out_of_closed_world() {
        let dir = std::env::temp_dir().join(format!(
            "impeccable-css-graph-dyn-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let css_path = dir.join("Btn.module.css");
        let jsx_path = dir.join("Btn.tsx");
        std::fs::write(&css_path, ".primary { box-shadow: 0 0 24px rgba(99,102,241,0.6); }\n").unwrap();
        std::fs::write(
            &jsx_path,
            "import styles from './Btn.module.css';\nexport function Btn({ kind }: { kind: string }) {\n  return <button className={styles[kind]}>Go</button>;\n}\n",
        )
        .unwrap();

        let files = vec![
            css_path.to_string_lossy().into_owned(),
            jsx_path.to_string_lossy().into_owned(),
        ];
        let graph = crate::file_system::build_import_graph(&files);
        let paired = build_paired_standalone_css(&[files[0].clone()], &graph);
        let info = paired.values().next().expect("paired");
        assert!(!info.module_closed_world, "dynamic styles[kind] must bail out");
        assert!(info.module_bailout_reason.as_deref().unwrap_or("").contains("dynamic"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn global_css_detects_open_world_reference_in_unparsed_file() {
        let dir = std::env::temp_dir().join(format!(
            "impeccable-css-graph-global-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let css_path = dir.join("home.css");
        let astro_path = dir.join("index.astro");
        let other_hbs = dir.join("partial.hbs");
        std::fs::write(
            &css_path,
            ".hero-only { color: #fff; }\n.shared-card { box-shadow: 0 0 24px rgba(99,102,241,0.6); }\n",
        )
        .unwrap();
        std::fs::write(
            &astro_path,
            "---\nimport './home.css';\n---\n<main><h1 class=\"hero-only\">Hi</h1><div class=\"shared-card\">Card</div></main>\n",
        )
        .unwrap();
        std::fs::write(&other_hbs, "<div class=\"shared-card\">Other</div>\n").unwrap();

        let files = vec![
            css_path.to_string_lossy().into_owned(),
            astro_path.to_string_lossy().into_owned(),
        ];
        let graph = crate::file_system::build_import_graph(&files);
        let paired = build_paired_standalone_css(&[files[0].clone()], &graph);
        let info = paired.values().next().expect("paired");
        assert!(!info.is_css_module);
        assert!(info.closed_world_tokens.contains("hero-only"), "closed={:?}", info.closed_world_tokens);
        assert!(info.open_world_tokens.contains("shared-card"), "open={:?}", info.open_world_tokens);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pascal_case_component_wrapper_gets_unknown_bg_marker() {
        let html = synthesize_jsx_markup(
            "export function App() { return <ThemeCard><h1 className={styles.title}>Hi</h1></ThemeCard>; }",
            &[ModuleImportBinding::Namespace("styles".to_string())],
            &[],
        );
        assert!(html.contains("data-impeccable-unknown-bg=\"1\""), "html={html}");
        assert!(html.contains("<h1 class=\"title\">Hi</h1>"), "html={html}");
    }

    #[test]
    fn exported_css_module_class_escapes_closed_world() {
        let dir = std::env::temp_dir().join(format!(
            "impeccable-css-graph-export-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let css_path = dir.join("Hero.module.css");
        let jsx_path = dir.join("Hero.tsx");
        std::fs::write(&css_path, ".title { color: transparent; }\n").unwrap();
        std::fs::write(
            &jsx_path,
            "import styles from './Hero.module.css';\nexport const headingClass = styles.title;\nexport function Hero() { return <h1 className={styles.title}>Hi</h1>; }\n",
        )
        .unwrap();
        let scanned = vec![
            css_path.to_string_lossy().into_owned(),
            jsx_path.to_string_lossy().into_owned(),
        ];
        let graph = crate::file_system::build_import_graph(&scanned);
        let paired = build_paired_standalone_css(&[scanned[0].clone()], &graph);
        let info = paired.values().next().expect("paired");
        assert!(
            !info.module_closed_world,
            "exported styles.title must bail out of closed-world"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sibling_css_modules_do_not_collide_and_authored_order_preserved() {
        let dir = std::env::temp_dir().join(format!(
            "impeccable-css-graph-order-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // 1. Sibling CSS Modules must not inject private classes into each other.
        let a_css = dir.join("A.module.css");
        let b_css = dir.join("B.module.css");
        let comp_tsx = dir.join("Comp.tsx");
        std::fs::write(&a_css, ".surface { padding: 1rem; }\n.title { color: #fff; }\n").unwrap();
        std::fs::write(&b_css, ".surface { background: #ffffff; }\n").unwrap();
        std::fs::write(
            &comp_tsx,
            "import a from './A.module.css';\nimport b from './B.module.css';\nexport function Comp() { return <div className={a.surface}><span className={b.surface} /><h1 className={a.title}>Hi</h1></div>; }\n",
        )
        .unwrap();
        let scanned = vec![
            a_css.to_string_lossy().into_owned(),
            b_css.to_string_lossy().into_owned(),
            comp_tsx.to_string_lossy().into_owned(),
        ];
        let graph = crate::file_system::build_import_graph(&scanned);
        let paired = build_paired_standalone_css(&[scanned[0].clone()], &graph);
        let info = paired.values().next().expect("paired");
        assert!(
            !info.docs[0].synthesized_html.contains("background: #ffffff"),
            "sibling B.module.css must not leak into A.module.css synthesized HTML: {}",
            info.docs[0].synthesized_html
        );
        assert!(
            info.docs[0].synthesized_html.contains("data-impeccable-unknown-bg=\"1\""),
            "element using sibling module binding b.surface should be marked unknown-bg"
        );

        // 2. Authored import order: page.css imported BEFORE overrides.css must stay before it.
        let page_css = dir.join("page.css");
        let overrides_css = dir.join("overrides.css");
        let page_tsx = dir.join("Page.tsx");
        std::fs::write(&page_css, ".surface { background: #ffffff; }\n").unwrap();
        std::fs::write(&overrides_css, ".surface { background: #111111; }\n").unwrap();
        std::fs::write(
            &page_tsx,
            "import './page.css';\nimport './overrides.css';\nexport function Page() { return <section className=\"surface\"><h1>Hi</h1></section>; }\n",
        )
        .unwrap();
        let scanned2 = vec![
            page_css.to_string_lossy().into_owned(),
            overrides_css.to_string_lossy().into_owned(),
            page_tsx.to_string_lossy().into_owned(),
        ];
        let graph2 = crate::file_system::build_import_graph(&scanned2);
        let paired2 = build_paired_standalone_css(&[scanned2[0].clone()], &graph2);
        let info2 = paired2.values().next().expect("paired page.css");
        let html = &info2.docs[0].synthesized_html;
        let pos_page = html.find("#ffffff").expect("page.css present");
        let pos_over = html.find("#111111").expect("overrides.css present");
        assert!(
            pos_page < pos_over,
            "page.css must remain BEFORE overrides.css in synthesized HTML: {html}"
        );

        // 3. Accurate declaration line mapping skips harmless early box-shadow.
        let multi_css = ".toolbar {\n  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.08);\n}\n.card {\n  background: #1e1e2e;\n  box-shadow: 0 0 30px rgba(99, 102, 241, 0.3);\n}\n";
        let synth = "<!doctype html><html><head></head><body>\n<header class=\"toolbar\">Nav</header>\n<article class=\"card\">Stat</article>\n</body></html>\n";
        let line = find_finding_line_in_css(
            multi_css,
            "dark-glow",
            "Zero-offset box-shadow glow (#6366f1)",
            synth,
            3.0,
        );
        assert_eq!(line, 6.0, "must point to .card's glow on line 6, not .toolbar's line 2");

        // 4. Unimported theme.css must NOT inject `.surface { background: #fff }` selector rules
        //    (only `:root` custom properties may enter from unimported token sheets).
        let unused_dir = dir.join("unused-theme");
        std::fs::create_dir_all(&unused_dir).unwrap();
        let u_css = unused_dir.join("Hero.module.css");
        let u_theme = unused_dir.join("theme.css");
        let u_tsx = unused_dir.join("Hero.tsx");
        std::fs::write(&u_css, ".surface { padding: 1rem; }\n.title { color: #fff; }\n").unwrap();
        std::fs::write(
            &u_theme,
            ":root { --brand: #38bdf8; }\n.surface { background: #ffffff; }\n",
        )
        .unwrap();
        std::fs::write(
            &u_tsx,
            "import styles from './Hero.module.css';\nexport function Hero() { return <section className={styles.surface}><h1 className={styles.title}>Hi</h1></section>; }\n",
        )
        .unwrap();
        let scanned4 = vec![
            u_css.to_string_lossy().into_owned(),
            u_tsx.to_string_lossy().into_owned(),
        ];
        let graph4 = crate::file_system::build_import_graph(&scanned4);
        let paired4 = build_paired_standalone_css(&[scanned4[0].clone()], &graph4);
        let info4 = paired4.values().next().expect("paired Hero.module.css");
        let u_html = &info4.docs[0].synthesized_html;
        assert!(
            !u_html.contains("background: #ffffff"),
            "unimported theme.css selector rules must NOT leak into synthesized HTML: {u_html}"
        );
        assert!(
            u_html.contains("--brand: #38bdf8"),
            "unimported theme.css :root custom properties may still resolve: {u_html}"
        );

        // 5. Script-applied global class inside a parsed Astro importer (`classList.add('title')`)
        //    must mark `title` as open-world.
        let astro_dir = dir.join("astro-script");
        std::fs::create_dir_all(&astro_dir).unwrap();
        let a_global = astro_dir.join("hero.css");
        let a_page = astro_dir.join("index.astro");
        std::fs::write(&a_global, ".title { color: #fff; }\n.clean { color: #eee; }\n").unwrap();
        std::fs::write(
            &a_page,
            "---\nimport './hero.css';\n---\n<h1 class=\"title\">Hi</h1><p class=\"clean\">Ok</p>\n<script>document.querySelector('h2').classList.add('title');</script>\n",
        )
        .unwrap();
        let scanned5 = vec![
            a_global.to_string_lossy().into_owned(),
            a_page.to_string_lossy().into_owned(),
        ];
        let graph5 = crate::file_system::build_import_graph(&scanned5);
        let paired5 = build_paired_standalone_css(&[scanned5[0].clone()], &graph5);
        let info5 = paired5.values().next().expect("paired hero.css");
        assert!(
            info5.open_world_tokens.contains("title"),
            "script-applied classList.add('title') must mark title open-world: closed={:?} open={:?}",
            info5.closed_world_tokens,
            info5.open_world_tokens
        );
        assert!(
            info5.closed_world_tokens.contains("clean"),
            "static-only .clean should stay closed-world: closed={:?}",
            info5.closed_world_tokens
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_scan_still_discovers_sibling_dynamic_css_module_importer() {
        let dir = std::env::temp_dir().join(format!(
            "impeccable-css-graph-partial-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let css_path = dir.join("Card.module.css");
        let safe_jsx = dir.join("Card.tsx");
        let dyn_jsx = dir.join("DynamicConsumer.tsx");
        std::fs::write(&css_path, ".card { box-shadow: 0 0 24px rgba(99,102,241,0.6); }\n").unwrap();
        std::fs::write(
            &safe_jsx,
            "import styles from './Card.module.css';\nexport function Card() { return <div className={styles.card}>Hi</div>; }\n",
        )
        .unwrap();
        std::fs::write(
            &dyn_jsx,
            "import styles from './Card.module.css';\nexport function Dyn({ k }: { k: string }) { return <div className={styles[k]}>Hi</div>; }\n",
        )
        .unwrap();

        // Simulate a partial scan that only passed Card.module.css + Card.tsx (not DynamicConsumer.tsx).
        let scanned = vec![
            css_path.to_string_lossy().into_owned(),
            safe_jsx.to_string_lossy().into_owned(),
        ];
        let graph = crate::file_system::build_import_graph(&scanned);
        let paired = build_paired_standalone_css(&[scanned[0].clone()], &graph);
        let info = paired.values().next().expect("paired");
        assert!(
            !info.module_closed_world,
            "unscanned sibling DynamicConsumer.tsx with styles[k] must still bail out closed-world"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
