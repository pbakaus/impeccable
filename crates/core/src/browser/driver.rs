//! index.mjs driver: `scopedIgnoreActive`, `collectBrowserFindings`, the
//! design-system checks, `serializeFindings`, `generateSelector`. See
//! browser/mod.rs. (Pipeline-proof skeleton; the full port replaces the body
//! of `collect_browser_findings`.)

#![allow(unused_imports)]
use super::dom::{tag_lower, Dom, ElId, Rect, SelectorError};
use super::element_checks::check_element_borders_dom;
use super::{BrowserConfig, BrowserFinding, DisabledValue, FindingGroup};
use crate::js_ext_a::JsMap;
use serde::Serialize;

/// The collect result type is shared.
pub use impeccable_foundation::browser::CollectResult;

/// JS: checks.mjs#scopedIgnoreActive(el, ruleId)
pub fn scoped_ignore_active(dom: &dyn Dom, el: ElId, rule_id: &str) -> bool {
    let rule = crate::js::to_lower_case(rule_id);
    // Handle 0 is JS null (a missing document.body): the walk never runs.
    let mut cur = if el == 0 { None } else { Some(el) };
    while let Some(c) = cur {
        if let Some(attr) = dom.attr(c, "data-impeccable-ignore") {
            let lowered = crate::js::to_lower_case(crate::js::trim(&attr));
            let rules: Vec<&str> = SPLIT_RE
                .split(&lowered)
                .filter(|s| !s.is_empty())
                .collect();
            if rules.is_empty() || rules.contains(&"*") || rules.contains(&rule.as_str()) {
                return true;
            }
        }
        cur = super::dom::composed_parent(dom, c);
    }
    false
}

static SPLIT_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
    regex::Regex::new(&format!("[{},]+", crate::js::WS_CHARS)).expect("SPLIT_RE")
});

/// Group-map insertion (`addBrowserFindings`): scoped-ignore filter, then
/// append to the element's list or start one.
pub fn add_browser_findings(
    dom: &dyn Dom,
    groups: &mut Vec<FindingGroup>,
    el: ElId,
    findings: Vec<BrowserFinding>,
) {
    if findings.is_empty() {
        return;
    }
    let kept: Vec<BrowserFinding> = findings
        .into_iter()
        .filter(|f| !scoped_ignore_active(dom, el, &f.type_))
        .collect();
    if kept.is_empty() {
        return;
    }
    if let Some(g) = groups.iter_mut().find(|g| g.el == el) {
        g.findings.extend(kept);
    } else {
        groups.push(FindingGroup { el, findings: kept });
    }
}

// ─── Design system (index.mjs) ──────────────────────────────────────────────

/// The `seen` sets `collectBrowserFindings` threads through the element loop
/// (JS `designSeen = { fonts: new Set(), colors: new Set(), radii: new Set() }`).
#[derive(Debug, Default)]
pub struct DesignSeen {
    pub fonts: Vec<String>,
    pub colors: Vec<String>,
    pub radii: Vec<String>,
    /// When true, do not suppress duplicate element findings across elements;
    /// `fonts` is still recorded so page-level stylesheet checks stay deduped.
    pub unfold_repeats: bool,
}

/// JS: index.mjs#browserDesignSystemConfig() — parsed once per collect;
/// `None` when `!raw?.present`.
#[derive(Debug, Clone, Default)]
pub struct DesignSystemConfig {
    /// Selectors the repository's design document names as its own, e.g.
    /// `.eyebrow` written into DESIGN.md. A rule that would charge one of
    /// these is reviewing the design system rather than the change (REN-406).
    pub declared_selectors: Vec<String>,
    pub has_fonts: bool,
    pub allowed_fonts: Vec<String>,
    pub has_colors: bool,
    pub allowed_colors: Vec<crate::color::Rgba>,
    pub has_radii: bool,
    pub allowed_radii: Vec<f64>,
    pub has_pill_radius: bool,
}

const DESIGN_COLOR_TOLERANCE: f64 = 6.0;
const DESIGN_RADIUS_TOLERANCE_PX: f64 = 0.5;
const DESIGN_SKIP_TAGS: &[&str] = &[
    "head", "title", "meta", "link", "style", "script", "noscript", "template", "source",
];

static WS_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
    regex::Regex::new(&format!("{}+", crate::js::WS)).expect("WS_RE")
});
static VAR_RE: once_cell::sync::Lazy<regex::Regex> =
    once_cell::sync::Lazy::new(|| regex::Regex::new(&format!("{}\\(", crate::js::ci("var"))).expect("VAR_RE"));
static SLASH_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
    regex::Regex::new(&format!("{ws}*/{ws}*", ws = crate::js::WS)).expect("SLASH_RE")
});

/// JS `String(value || '')` for a JSON value.
fn js_string_or_empty(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => {
            let f = n.as_f64().unwrap_or(f64::NAN);
            if f == 0.0 || f.is_nan() {
                String::new()
            } else {
                crate::js::number_to_string(f)
            }
        }
        serde_json::Value::Bool(true) => "true".to_string(),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => v.to_string(),
        _ => String::new(),
    }
}

/// JS `Number(value)` for a JSON value.
fn js_number(v: &serde_json::Value) -> f64 {
    match v {
        serde_json::Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        serde_json::Value::String(s) => crate::js::string_to_number(s),
        serde_json::Value::Bool(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        serde_json::Value::Null => 0.0,
        serde_json::Value::Array(a) => {
            if a.is_empty() {
                0.0
            } else if a.len() == 1 {
                js_number(&a[0])
            } else {
                f64::NAN
            }
        }
        serde_json::Value::Object(_) => f64::NAN,
    }
}

/// JS truthiness of a JSON value.
fn truthy(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(b) => *b,
        serde_json::Value::Number(n) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(false),
        serde_json::Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// JS: index.mjs#normalizeBrowserFontName(value)
pub fn normalize_browser_font_name(value: &str) -> String {
    let t = crate::js::trim(value);
    // `.replace(/^["']|["']$/g, '')`: one leading and one trailing quote.
    let t = t.strip_prefix(['"', '\'']).unwrap_or(t);
    let t = t.strip_suffix(['"', '\'']).unwrap_or(t);
    let t = t.replace('+', " ");
    let t = WS_RE.replace_all(&t, " ");
    crate::js::to_lower_case(&t)
}

fn split_browser_font_stack(stack: &str) -> Vec<String> {
    let mut fonts = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut escaped = false;
    for ch in stack.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if quote.is_some() && ch == '\\' {
            current.push(ch);
            escaped = true;
            continue;
        }
        if quote == Some(ch) {
            quote = None;
        } else if quote.is_none() && (ch == '\'' || ch == '"') {
            quote = Some(ch);
        }
        if ch == ',' && quote.is_none() {
            fonts.push(current.trim().to_string());
            current.clear();
            continue;
        }
        current.push(ch);
    }
    if !current.trim().is_empty() {
        fonts.push(current.trim().to_string());
    }
    fonts
}

/// JS: index.mjs#browserPrimaryFont(stack)
pub fn browser_primary_font(stack: &str) -> String {
    if stack.is_empty() || VAR_RE.is_match(stack) {
        return String::new();
    }
    split_browser_font_stack(stack)
        .into_iter()
        .map(|font| normalize_browser_font_name(&font))
        .find(|font| !font.is_empty() && !crate::constants::GENERIC_FONTS.contains(&font.as_str()))
        .unwrap_or_default()
}

/// JS: index.mjs#browserDesignSystemConfig()
pub fn browser_design_system_config(config: &BrowserConfig) -> Option<DesignSystemConfig> {
    let raw = config.design_system.as_ref()?;
    let obj = raw.as_object()?;
    // JS `!raw?.present`.
    if !obj.get("present").map_or(false, truthy) {
        return None;
    }
    let arr = |k: &str| -> Vec<serde_json::Value> {
        obj.get(k).and_then(|v| v.as_array()).cloned().unwrap_or_default()
    };
    let mut allowed_fonts: Vec<String> = Vec::new();
    for v in arr("allowedFonts") {
        let f = normalize_browser_font_name(&js_string_or_empty(&v));
        if !f.is_empty() && !allowed_fonts.contains(&f) {
            allowed_fonts.push(f);
        }
    }
    let allowed_colors: Vec<crate::color::Rgba> = arr("allowedColors")
        .iter()
        .filter_map(|c| {
            let o = c.as_object()?;
            let r = o.get("r").and_then(|v| v.as_f64())?;
            let g = o.get("g").and_then(|v| v.as_f64())?;
            let b = o.get("b").and_then(|v| v.as_f64())?;
            if r.is_finite() && g.is_finite() && b.is_finite() {
                Some(crate::color::Rgba { r, g, b, a: None })
            } else {
                None
            }
        })
        .collect();
    let allowed_radii: Vec<f64> = arr("allowedRadii")
        .iter()
        .map(js_number)
        .filter(|px| px.is_finite())
        .collect();
    let declared_selectors: Vec<String> = arr("declaredSelectors")
        .iter()
        .map(js_string_or_empty)
        .map(|s| crate::js::trim(&s).to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let is_true = |k: &str| matches!(obj.get(k), Some(serde_json::Value::Bool(true)));
    Some(DesignSystemConfig {
        declared_selectors,
        has_fonts: is_true("hasFonts") && !allowed_fonts.is_empty(),
        allowed_fonts,
        has_colors: is_true("hasColors") && !allowed_colors.is_empty(),
        allowed_colors,
        has_radii: is_true("hasRadii") && !allowed_radii.is_empty(),
        allowed_radii,
        has_pill_radius: is_true("hasPillRadius"),
    })
}

/// JS: index.mjs#browserColorsClose(a, b)
pub fn browser_colors_close(a: &crate::color::Rgba, b: &crate::color::Rgba) -> bool {
    crate::js::math_max3((a.r - b.r).abs(), (a.g - b.g).abs(), (a.b - b.b).abs())
        <= DESIGN_COLOR_TOLERANCE
}

/// JS: index.mjs#isBrowserDesignColorAllowed(raw, designSystem)
pub fn is_browser_design_color_allowed(raw: &str, ds: Option<&DesignSystemConfig>) -> bool {
    let Some(ds) = ds else { return true };
    if !ds.has_colors {
        return true;
    }
    let text = crate::js::to_lower_case(crate::js::trim(raw));
    if text.is_empty()
        || text == "transparent"
        || text == "currentcolor"
        || text == "inherit"
        || text == "initial"
    {
        return true;
    }
    if text.contains("var(") {
        return true;
    }
    let Some(parsed) = crate::color::parse_any_color(Some(&text)) else {
        return true;
    };
    if parsed.alpha_or_one() <= 0.05 {
        return true;
    }
    ds.allowed_colors
        .iter()
        .any(|c| browser_colors_close(&parsed, c))
}

/// JS: index.mjs#isBrowserTransparentCss(value)
pub fn is_browser_transparent_css(value: &str) -> bool {
    let text = crate::js::to_lower_case(crate::js::trim(value));
    if text.is_empty() || text == "transparent" {
        return true;
    }
    match crate::color::parse_any_color(Some(&text)) {
        Some(c) => c.alpha_or_one() <= 0.05,
        None => false,
    }
}

/// JS: index.mjs#isBrowserDesignRadiusAllowed(raw, designSystem)
pub fn is_browser_design_radius_allowed(raw: &str, ds: Option<&DesignSystemConfig>) -> bool {
    let Some(ds) = ds else { return true };
    if !ds.has_radii {
        return true;
    }
    let text = crate::js::to_lower_case(crate::js::trim(raw));
    if text.is_empty() || text == "0" || text == "none" || text == "initial" || text == "inherit" {
        return true;
    }
    if text.contains("var(") || text.contains('%') {
        return true;
    }
    let Some(px) = crate::checks::measures::resolve_length_px(Some(&text), 16.0) else {
        return true;
    };
    if !px.is_finite() || px <= DESIGN_RADIUS_TOLERANCE_PX {
        return true;
    }
    if ds.has_pill_radius && px >= 99.0 {
        return true;
    }
    ds.allowed_radii
        .iter()
        .any(|allowed| (allowed - px).abs() <= DESIGN_RADIUS_TOLERANCE_PX)
}

/// JS: index.mjs#browserRadiusTokens(value)
pub fn browser_radius_tokens(value: &str) -> Vec<String> {
    let v = SLASH_RE.replace_all(value, " ");
    WS_RE
        .split(&v)
        .map(|t| crate::js::trim(t).to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

/// JS: index.mjs#browserHasDirectText(el)
pub fn browser_has_direct_text(dom: &dyn Dom, el: ElId) -> bool {
    dom.direct_text_nodes(el)
        .iter()
        .any(|t| !crate::js::trim(t).is_empty())
}

/// JS: index.mjs#browserSampleText(el)
pub fn browser_sample_text(dom: &dyn Dom, el: ElId) -> String {
    let raw = dom.text_content(el);
    let text = WS_RE.replace_all(&raw, " ");
    let text = crate::js::trim(&text);
    if text.is_empty() {
        String::new()
    } else {
        format!(" \"{}\"", crate::js_ext_b::slice_utf16_prefix(text, 40))
    }
}

/// JS: index.mjs#shouldSkipDesignElement(el)
pub fn should_skip_design_element(dom: &dyn Dom, el: ElId) -> bool {
    let tag = tag_lower(dom, el);
    DESIGN_SKIP_TAGS.contains(&tag.as_str()) || is_element_hidden(dom, el)
}

/// JS: index.mjs#checkElementDesignSystemDOM(el, designSystem, seen)
pub fn check_element_design_system_dom(
    dom: &dyn Dom,
    el: ElId,
    ds: Option<&DesignSystemConfig>,
    seen: &mut DesignSeen,
) -> Vec<BrowserFinding> {
    let Some(ds) = ds else { return Vec::new() };
    if should_skip_design_element(dom, el) {
        return Vec::new();
    }
    let mut findings = Vec::new();
    let tag = {
        let t = tag_lower(dom, el);
        if t.is_empty() {
            "unknown".to_string()
        } else {
            t
        }
    };
    let ignore = |type_: &str, detail: String, value: String| BrowserFinding {
        type_: type_.to_string(),
        detail,
        severity: None,
        ignore_value: Some(value),
    };

    if ds.has_fonts && browser_has_direct_text(dom, el) {
        let font = browser_primary_font(&dom.style(el, "fontFamily"));
        if !font.is_empty()
            && !ds.allowed_fonts.contains(&font)
            && (seen.unfold_repeats || !seen.fonts.contains(&font))
        {
            if !seen.fonts.contains(&font) {
                seen.fonts.push(font.clone());
            }
            findings.push(ignore(
                "design-system-font",
                format!(
                    "{}{} uses {}; not declared in DESIGN.md typography",
                    tag,
                    browser_sample_text(dom, el),
                    font
                ),
                font,
            ));
        }
    }

    if ds.has_colors {
        let mut color_checks: Vec<(String, String)> = Vec::new();
        if browser_has_direct_text(dom, el) {
            color_checks.push(("text color".to_string(), dom.style(el, "color")));
        }
        let bg = dom.style(el, "backgroundColor");
        if !is_browser_transparent_css(&bg) {
            color_checks.push(("background".to_string(), bg));
        }
        for side in ["Top", "Right", "Bottom", "Left"] {
            if super::dom::style_px(dom, el, &format!("border{side}Width")) > 0.0 {
                color_checks.push((
                    format!("border-{}", crate::js::to_lower_case(side)),
                    dom.style(el, &format!("border{side}Color")),
                ));
            }
        }
        if super::dom::style_px(dom, el, "outlineWidth") > 0.0 {
            color_checks.push(("outline".to_string(), dom.style(el, "outlineColor")));
        }
        let mut el_colors: Vec<String> = Vec::new();
        for (kind, raw) in color_checks {
            let label = WS_RE.replace_all(crate::js::trim(&raw), " ").into_owned();
            if is_browser_design_color_allowed(&label, Some(ds)) {
                continue;
            }
            let key = format!("{kind}:{label}");
            if seen.unfold_repeats {
                if el_colors.contains(&key) {
                    continue;
                }
                el_colors.push(key);
            } else {
                if seen.colors.contains(&key) {
                    continue;
                }
                seen.colors.push(key);
            }
            findings.push(ignore(
                "design-system-color",
                format!(
                    "{} {} on {}{} is outside DESIGN.md colors",
                    kind,
                    label,
                    tag,
                    browser_sample_text(dom, el)
                ),
                label,
            ));
        }
    }

    if ds.has_radii {
        let mut el_radii: Vec<String> = Vec::new();
        for token in browser_radius_tokens(&dom.style(el, "borderRadius")) {
            if is_browser_design_radius_allowed(&token, Some(ds)) {
                continue;
            }
            if seen.unfold_repeats {
                if el_radii.contains(&token) {
                    continue;
                }
                el_radii.push(token.clone());
            } else {
                if seen.radii.contains(&token) {
                    continue;
                }
                seen.radii.push(token.clone());
            }
            findings.push(ignore(
                "design-system-radius",
                format!(
                    "border-radius {} on {}{} is outside the DESIGN.md rounded scale",
                    token,
                    tag,
                    browser_sample_text(dom, el)
                ),
                token,
            ));
        }
    }

    findings
}

/// JS `decodeURIComponent(s)`: `None` where it throws (malformed escape,
/// invalid UTF-8).
pub fn decode_uri_component(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let h = (bytes[i + 1] as char).to_digit(16)?;
            let l = (bytes[i + 2] as char).to_digit(16)?;
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// JS: index.mjs#decodeBrowserGoogleFamily(value)
pub fn decode_browser_google_family(value: &str) -> String {
    let family = value.split(':').next().unwrap_or("").replace('+', " ");
    decode_uri_component(&family).unwrap_or(family)
}

static GOOGLE_FAMILY_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
    regex::Regex::new(r"[?&]family=([^&]+)").expect("GOOGLE_FAMILY_RE")
});

/// JS: index.mjs#checkBrowserDesignSystemSources(designSystem, seen)
pub fn check_browser_design_system_sources(
    dom: &dyn Dom,
    ds: Option<&DesignSystemConfig>,
    seen: &mut DesignSeen,
) -> Vec<BrowserFinding> {
    let Some(ds) = ds else { return Vec::new() };
    if !ds.has_fonts {
        return Vec::new();
    }
    let mut findings = Vec::new();
    for link in dom
        .query_all(None, "link[href*=\"fonts.googleapis.com/css\"]")
        .unwrap_or_default()
    {
        let href = dom.attr(link, "href").unwrap_or_default();
        for m in GOOGLE_FAMILY_RE.captures_iter(&href) {
            let display = decode_browser_google_family(&m[1]);
            let font = normalize_browser_font_name(&display);
            if font.is_empty() || ds.allowed_fonts.contains(&font) || seen.fonts.contains(&font) {
                continue;
            }
            seen.fonts.push(font);
            findings.push(BrowserFinding {
                type_: "design-system-font".to_string(),
                detail: format!(
                    "Google Fonts: {} is not declared in DESIGN.md typography",
                    display
                ),
                severity: None,
                ignore_value: Some(display),
            });
        }
    }
    findings
}

// ─── Regex-on-HTML pass ─────────────────────────────────────────────────────

static PSEUDO_SEGMENT_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
    regex::Regex::new(r"::?[a-zA-Z-]+(\([^)]*\))?").expect("PSEUDO_SEGMENT_RE")
});
static ONLY_COMMAS_WS_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
    regex::Regex::new(&format!("^[,{}]*$", crate::js::WS_CHARS)).expect("ONLY_COMMAS_WS_RE")
});

/// JS `s.replace(/,\s*(?=,|$)/g, '')`: drop a comma (and the whitespace
/// after it) that is followed by another comma or the end.
fn drop_dangling_commas(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == ',' {
            let mut j = i + 1;
            while j < chars.len() && crate::js::is_js_whitespace(chars[j]) {
                j += 1;
            }
            if j >= chars.len() || chars[j] == ',' {
                i = j;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// The live-DOM scope of a CSS-text finding's selector: pseudo segments
/// stripped, dangling commas removed. `None` when nothing queryable is left
/// (the finding stays page-level).
///
/// Superseded by [`pseudo_element_host_selector`] for the driver's own
/// filter (#709); kept because the static engine still spells the scope this
/// way.
pub fn html_pattern_query(selector: &str) -> Option<String> {
    let stripped = PSEUDO_SEGMENT_RE.replace_all(selector, "");
    let query = drop_dangling_commas(crate::js::trim(&stripped));
    if query.is_empty() || ONLY_COMMAS_WS_RE.is_match(&query) {
        return None;
    }
    Some(query)
}

fn is_selector_name_char(c: Option<char>) -> bool {
    matches!(c, Some(c) if c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// JS: injected/index.mjs#pseudoElementHostSelector
///
/// Rewrites a selector so its pseudo-elements resolve to the live element
/// that originates them: `.card::before` to `.card`, and a hostless
/// `main > ::before` to `main > *`. `None` when the selector carries no
/// pseudo-element at all, which is the caller's signal that the full
/// selector is queryable as written.
///
/// JS-PARITY: the JS indexes UTF-16 code units; this walks chars, which
/// differs only for an astral character inside a selector literal.
pub fn pseudo_element_host_selector(selector: &str) -> Option<String> {
    const LEGACY_NAMES: &[&str] = &["before", "after", "first-letter", "first-line"];
    let raw: Vec<char> = selector.chars().collect();
    let consume_function = |start: usize| -> usize {
        let mut depth: i32 = 0;
        let mut quote: Option<char> = None;
        let mut i = start;
        while i < raw.len() {
            let ch = raw[i];
            if ch == '\\' {
                i += 2;
                continue;
            }
            if let Some(q) = quote {
                if ch == q {
                    quote = None;
                }
                i += 1;
                continue;
            }
            if ch == '"' || ch == '\'' {
                quote = Some(ch);
                i += 1;
                continue;
            }
            if ch == '(' {
                depth += 1;
            }
            if ch == ')' {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            i += 1;
        }
        raw.len()
    };

    let mut output = String::new();
    let mut found = false;
    let mut i = 0usize;
    while i < raw.len() {
        let ch = raw[i];
        if ch == '\\' {
            let end = raw.len().min(i + 2);
            output.extend(&raw[i..end]);
            i += 2;
            continue;
        }
        if ch == '"' || ch == '\'' {
            let quote = ch;
            let start = i;
            i += 1;
            while i < raw.len() {
                if raw[i] == '\\' {
                    i += 2;
                    continue;
                }
                let value = raw[i];
                i += 1;
                if value == quote {
                    break;
                }
            }
            output.extend(&raw[start..raw.len().min(i)]);
            continue;
        }
        if ch != ':' {
            output.push(ch);
            i += 1;
            continue;
        }

        let mut end = i + 1;
        let is_pseudo_element;
        if raw.get(end) == Some(&':') {
            end += 1;
            let name_start = end;
            while is_selector_name_char(raw.get(end).copied()) {
                end += 1;
            }
            is_pseudo_element = end > name_start;
        } else {
            let name_start = end;
            while is_selector_name_char(raw.get(end).copied()) {
                end += 1;
            }
            let name: String = raw[name_start..end].iter().collect();
            is_pseudo_element = LEGACY_NAMES.contains(&crate::js::to_lower_case(&name).as_str());
        }
        if !is_pseudo_element {
            output.push(ch);
            i += 1;
            continue;
        }
        if raw.get(end) == Some(&'(') {
            end = consume_function(end);
        }
        found = true;
        let last = output.chars().last();
        if last.is_none()
            || matches!(last, Some(c) if crate::js::is_js_whitespace(c)
                || c == '>' || c == '+' || c == '~' || c == ',')
        {
            output.push('*');
        }
        i = end;
    }
    if !found {
        return None;
    }
    Some(drop_dangling_commas(crate::js::trim(&output)))
}

/// JS: injected/index.mjs#selectorNodesForLiveDom
///
/// `None` means "unresolvable": the DOM API refused the selector, or the
/// pseudo-element rewrite left nothing queryable. An empty vector from a
/// selector the DOM did accept is authoritative, so an inactive
/// `:hover` / `:focus` / `:not()` rule is never broadened to its host.
pub fn selector_nodes_for_live_dom(dom: &dyn Dom, selector: &str) -> Option<Vec<ElId>> {
    let raw = crate::js::trim(selector);
    if raw.is_empty() {
        return None;
    }
    let Some(fallback) = pseudo_element_host_selector(raw) else {
        return dom.query_all(None, raw).ok();
    };
    if fallback.is_empty() || ONLY_COMMAS_WS_RE.is_match(&fallback) {
        return None;
    }
    dom.query_all(None, &fallback).ok()
}

/// The page-level accent finding read off the stylesheet alone.
const PURPLE_ACCENT_SNIPPET: &str = "Purple/violet accent colors detected";

/// The stock violet hexes as sRGB, for the painted-color test below.
static PURPLE_ACCENT_RGB: once_cell::sync::Lazy<Vec<crate::color::Rgba>> =
    once_cell::sync::Lazy::new(|| {
        crate::checks::html_patterns::PURPLE_ACCENT_HEXES
            .iter()
            .filter_map(|h| crate::color::parse_any_color(Some(&format!("#{h}"))))
            .collect()
    });

/// Computed colors round-trip through the browser exactly for hex-declared
/// values; the slack covers a token that reached the same color by another
/// notation.
fn is_stock_violet(c: &crate::color::Rgba) -> bool {
    PURPLE_ACCENT_RGB.iter().any(|p| {
        (p.r - c.r).abs() <= 8.0 && (p.g - c.g).abs() <= 8.0 && (p.b - c.b).abs() <= 8.0
    })
}

/// Whether any element a visitor can see wears one of the stock violet
/// hexes. A palette that only exists in a stylesheet is a dead token, not a
/// design decision, so the page-level accent finding asks for paint first.
/// Visibility is the rule's own model, the same one the element path uses,
/// so a violet that only appears inside a scroll-reveal wrapper still counts
/// as painted here.
fn page_paints_stock_violet(dom: &dyn Dom) -> bool {
    use super::element_checks::{ai_palette_is_visible, element_rect};
    let (root, body) = (dom.document_element(), dom.body());
    for el in dom.query_all(None, "*").unwrap_or_default() {
        if element_rect(dom, el).is_none() || !ai_palette_is_visible(dom, el) {
            continue;
        }
        // The page's own paint: not the overlay, live mode or an extension's
        // chrome, which the element rules never scan either. The root and
        // the body are the page, though the element rules skip them.
        if Some(el) != root && Some(el) != body && !element_is_scanned(dom, el) {
            continue;
        }
        if super::dom::has_direct_text_longer_than(dom, el, 0) {
            if let Some(c) = crate::color::parse_any_color(Some(&dom.style(el, "color"))) {
                if c.alpha_or_one() > 0.1 && is_stock_violet(&c) {
                    return true;
                }
            }
        }
        if let Some(c) = crate::color::parse_any_color(Some(&dom.style(el, "backgroundColor"))) {
            if c.alpha_or_one() > 0.1 && is_stock_violet(&c) {
                return true;
            }
        }
        let bg_image = dom.style(el, "backgroundImage");
        if crate::color::parse_gradient_colors(Some(&bg_image))
            .iter()
            .any(|c| c.alpha_or_one() > 0.1 && is_stock_violet(c))
        {
            return true;
        }
        // A border, an outline or a shadow paints its colour too.
        let painted = |c: Option<crate::color::Rgba>| c.is_some_and(|c| c.alpha_or_one() > 0.1 && is_stock_violet(&c));
        for side in ["Top", "Right", "Bottom", "Left"] {
            let width = crate::js::parse_float(&dom.style(el, &format!("border{side}Width")));
            let style = dom.style(el, &format!("border{side}Style"));
            if width > 0.0
                && style != "none"
                && style != "hidden"
                && painted(crate::color::parse_any_color(Some(&dom.style(el, &format!("border{side}Color")))))
            {
                return true;
            }
        }
        let outline = crate::js::parse_float(&dom.style(el, "outlineWidth"));
        let outline_style = dom.style(el, "outlineStyle");
        if outline > 0.0
            && !outline_style.is_empty()
            && outline_style != "none"
            && painted(crate::color::parse_any_color(Some(&dom.style(el, "outlineColor"))))
        {
            return true;
        }
        // Each shadow layer, `rgb(...) x y blur spread`: one with no offset, no
        // blur and no spread draws nothing outside the box it sits under.
        let shadow = dom.style(el, "boxShadow");
        if shadow != "none"
            && SHADOW_COLOR_RE.captures_iter(&shadow).any(|c| {
                let lengths = &c[2];
                let draws = lengths
                    .split_whitespace()
                    .filter_map(|t| t.strip_suffix("px"))
                    .any(|n| n.parse::<f64>().is_ok_and(|v| v != 0.0));
                draws && painted(crate::color::parse_any_color(Some(&c[1])))
            })
        {
            return true;
        }
    }
    false
}

/// One layer of a computed `box-shadow`: its colour (`rgb(...)` /
/// `rgba(...)`, which the computed value puts first) and the lengths after it.
static SHADOW_COLOR_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
    regex::Regex::new(r"(rgba?\([^)]*\))([^,]*)").expect("SHADOW_COLOR_RE")
});

// ─── Brand hue (corpus decision r3-23-ai-color-palette-brand-hue) ──────────

/// How far apart two hues may sit and still be one brand colour, in degrees.
const BRAND_HUE_TOLERANCE_DEG: f64 = 12.0;
/// A band across the page (a footer, a hero, a feature band) this share of
/// the viewport's area or larger is a brand surface whatever it is.
const BRAND_SURFACE_MIN_VIEWPORT_SHARE: f64 = 0.2;
/// A band spans at least this share of the viewport's width. A card or a
/// panel beside other content is not a band, however large: context.dev's
/// blue brand keeps a violet feature panel that does not make violet its
/// brand.
const BRAND_BAND_MIN_WIDTH_SHARE: f64 = 0.9;
/// A nav bar or header spans at least this share of the viewport's width.
const BRAND_BAR_MIN_WIDTH_SHARE: f64 = 0.5;

/// The heading forms of ai-color-palette: purple text on a heading, as a
/// computed colour or a Tailwind class.
fn is_heading_palette_finding(f: &BrowserFinding) -> bool {
    f.type_ == "ai-color-palette" && f.detail.ends_with(" on heading")
}

fn is_heading_tag(tag: &str) -> bool {
    matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

fn names_logo(dom: &dyn Dom, el: ElId) -> bool {
    ["id", "class", "alt", "aria-label"].iter().any(|attr| {
        dom.attr(el, attr)
            .map(|v| v.to_ascii_lowercase().contains("logo"))
            .unwrap_or(false)
    })
}

/// Words that make a name about logos rather than the name of one: a row,
/// a gallery or a title for partner logos.
const LOGO_COLLECTION_WORDS: &[&str] = &[
    "logos", "gallery", "grid", "wall", "list", "strip", "row", "carousel", "cloud", "title", "heading", "section",
];

/// A class or id token that names a logo (`logo`, `site-logo`, `logo-text`,
/// `logotype`, `wordmark`) rather than something about logos
/// (`logo-gallery-title`, `partner-logos`).
fn is_named_logo(dom: &dyn Dom, el: ElId) -> bool {
    ["id", "class"].iter().any(|attr| {
        dom.attr(el, attr).is_some_and(|v| {
            v.split_whitespace().any(|token| {
                let words: Vec<String> = token.split(['-', '_']).map(|w| w.to_ascii_lowercase()).collect();
                words.iter().any(|w| w == "logo" || w == "logotype" || w == "wordmark")
                    && !words.iter().any(|w| LOGO_COLLECTION_WORDS.contains(&w.as_str()))
            })
        })
    })
}

fn is_nav_bar(dom: &dyn Dom, el: ElId, tag: &str) -> bool {
    let role = dom.attr(el, "role").unwrap_or_default();
    matches!(tag, "nav" | "header") || role == "navigation" || role == "banner"
}

/// The chromatic colours the page paints on its brand surfaces: the logo
/// (its background, or its text when the logo is set in type), the nav bar
/// or header, and any solid band across the page covering a fifth of the
/// viewport or more.
/// Headings and gradients are not brand surfaces: purple that shows up only
/// there is the palette the rule is about.
fn brand_surface_colors(dom: &dyn Dom) -> Vec<crate::color::Rgba> {
    use super::element_checks::{ai_palette_is_visible, element_rect};
    use crate::color::{has_chroma, parse_any_color, parse_gradient_colors};
    let viewport_w = dom.inner_width();
    let viewport_area = viewport_w * dom.inner_height();
    let mut out: Vec<crate::color::Rgba> = Vec::new();
    for el in dom.query_all(None, "*").unwrap_or_default() {
        let tag = tag_lower(dom, el);
        // A heading is not a brand surface, unless it is the logo itself (a
        // type logo set as `h1.logo`, `h1.logo-text`, `h1.wordmark`). A
        // heading about logos (`logo-gallery-title`) is not.
        if is_heading_tag(&tag) && !is_named_logo(dom, el) {
            continue;
        }
        let Some(rect) = element_rect(dom, el) else { continue };
        if !ai_palette_is_visible(dom, el) {
            continue;
        }
        // A logo or bar inside the page's content (an article's own header,
        // a pagination nav, a row of partner logos in `main`) is local chrome,
        // not the site's brand.
        let local = dom
            .parent(el)
            .and_then(|p| super::dom::closest_or_none(dom, p, "main, article"))
            .is_some();
        // A heading names its logo strictly (logo, wordmark, logotype); any
        // other element counts when its name contains logo, as before. A
        // partner's `span.wordmark` in a footer is not the site's brand.
        let logo = !local
            && if is_heading_tag(&tag) { is_named_logo(dom, el) } else { names_logo(dom, el) };
        let bar = !local
            && is_nav_bar(dom, el, &tag)
            && rect.width >= BRAND_BAR_MIN_WIDTH_SHARE * viewport_w;
        let large = rect.width >= BRAND_BAND_MIN_WIDTH_SHARE * viewport_w
            && rect.width * rect.height >= BRAND_SURFACE_MIN_VIEWPORT_SHARE * viewport_area;
        if !(logo || bar || large) {
            continue;
        }
        // A gradient paints over the background colour.
        let painted_gradient = !parse_gradient_colors(Some(&dom.style(el, "backgroundImage"))).is_empty();
        if !painted_gradient {
            if let Some(bg) = parse_any_color(Some(&dom.style(el, "backgroundColor"))) {
                if bg.alpha_or_one() >= 0.9 && has_chroma(Some(&bg), Some(50.0)) {
                    out.push(bg);
                }
            }
        }
        // A type logo's letters can sit in a child (`<a class=logo><span>`):
        // its ink is the first visible text in the logo, wherever it is set.
        let ink_el = if !logo {
            None
        } else if super::dom::has_direct_text_longer_than(dom, el, 0) {
            Some(el)
        } else {
            dom.query_all(Some(el), "*")
                .unwrap_or_default()
                .into_iter()
                .find(|d| {
                    super::dom::has_direct_text_longer_than(dom, *d, 0)
                        && element_rect(dom, *d).is_some()
                        && ai_palette_is_visible(dom, *d)
                })
        };
        if let Some(ink_el) = ink_el {
            if let Some(ink) = parse_any_color(Some(&dom.style(ink_el, "color"))) {
                if ink.alpha_or_one() >= 0.9 && has_chroma(Some(&ink), Some(50.0)) {
                    out.push(ink);
                }
            }
        }
    }
    out
}

fn hues_match(a: &crate::color::Rgba, b: &crate::color::Rgba) -> bool {
    use crate::color::get_hue;
    let d = (get_hue(Some(a)) - get_hue(Some(b))).abs();
    d.min(360.0 - d) <= BRAND_HUE_TOLERANCE_DEG
}

/// Drop the heading forms of ai-color-palette whose heading wears the hue
/// the page's brand surfaces are painted in (te.eg: `#5c2d91` section
/// headings under a `#5c2d91` nav bar). The gradient and neon forms stand.
fn drop_brand_hue_headings(dom: &dyn Dom, groups: &mut [FindingGroup]) {
    let mut brand: Option<Vec<crate::color::Rgba>> = None;
    for g in groups.iter_mut() {
        if !g.findings.iter().any(is_heading_palette_finding) {
            continue;
        }
        let Some(ink) = crate::color::parse_any_color(Some(&dom.style(g.el, "color"))) else {
            continue;
        };
        let colors = brand.get_or_insert_with(|| brand_surface_colors(dom));
        if colors.iter().any(|c| hues_match(c, &ink)) {
            g.findings.retain(|f| !is_heading_palette_finding(f));
        }
    }
}

// ─── Category colours (corpus decision r5-p28-ai-color-palette-category-colours) ──

/// How many distinct hues the elements in one role carry before the colour
/// is read as coding a category.
const CATEGORY_MIN_HUES: usize = 6;
/// Two hues closer than this are one hue: a `blue-600` beside a `blue-400`
/// is one colour in two shades.
const CATEGORY_HUE_SEPARATION_DEG: f64 = 5.0;

/// The two ways an element wears a palette colour: as its ink (the heading
/// and neon-text forms) or as its fill (the gradient forms).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaletteRole {
    Ink,
    Fill,
}

/// Which colour an element-level ai-color-palette finding is about.
fn palette_finding_role(f: &BrowserFinding) -> Option<PaletteRole> {
    if f.type_ != "ai-color-palette" {
        return None;
    }
    if f.detail.ends_with(" on heading") || f.detail.ends_with(" neon text on dark background") {
        Some(PaletteRole::Ink)
    } else if f.detail.ends_with(" gradient background") || f.detail == "Purple/violet gradient (Tailwind)" {
        Some(PaletteRole::Fill)
    } else {
        None
    }
}

/// The role an element plays and the hue it plays it in. Elements in one
/// role are the same kind of thing drawn the same way: for ink, one tag set
/// at one font size and weight (every section heading of a news front page);
/// for a fill, one tag at one box size (the icon tile of every feature
/// card). `None` when the element paints no chromatic colour in that role.
fn category_role_key(dom: &dyn Dom, el: ElId, role: PaletteRole) -> Option<(String, f64)> {
    use super::element_checks::{ai_palette_is_visible, element_rect};
    use crate::color::{get_hue, has_chroma, parse_any_color, parse_gradient_colors};
    let rect = element_rect(dom, el)?;
    if !ai_palette_is_visible(dom, el) {
        return None;
    }
    let tag = tag_lower(dom, el);
    match role {
        PaletteRole::Ink => {
            let ink = parse_any_color(Some(&dom.style(el, "color")))?;
            if ink.alpha_or_one() < 0.5 || !has_chroma(Some(&ink), Some(50.0)) {
                return None;
            }
            let key = format!(
                "{tag}|{}|{}",
                dom.style(el, "fontSize"),
                dom.style(el, "fontWeight")
            );
            Some((key, get_hue(Some(&ink))))
        }
        PaletteRole::Fill => {
            let stops = parse_gradient_colors(Some(&dom.style(el, "backgroundImage")));
            let first = stops
                .iter()
                .find(|c| c.alpha_or_one() > 0.1 && has_chroma(Some(c), Some(50.0)))?;
            let key = format!("{tag}|{}x{}", rect.width.round(), rect.height.round());
            Some((key, get_hue(Some(first))))
        }
    }
}

/// True when the hues are a category system: six or more distinct ones, at
/// least half of them outside the violet and cyan bands. A set of tiles that
/// runs violet, purple, fuchsia, cyan, teal and sky is the palette in six
/// shades, not a colour per category.
fn hues_are_a_category_system(hues: &[f64]) -> bool {
    let mut sorted: Vec<f64> = hues.iter().copied().filter(|h| h.is_finite()).collect();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let mut distinct: Vec<f64> = Vec::new();
    for h in sorted {
        if distinct.last().is_none_or(|last| h - last >= CATEGORY_HUE_SEPARATION_DEG) {
            distinct.push(h);
        }
    }
    // The wheel closes: 358 and 2 are one red.
    if distinct.len() > 1 && distinct[0] + 360.0 - distinct[distinct.len() - 1] < CATEGORY_HUE_SEPARATION_DEG {
        distinct.pop();
    }
    let outside = distinct
        .iter()
        .filter(|h| super::element_checks::TellHue::of_hue(**h).is_none())
        .count();
    distinct.len() >= CATEGORY_MIN_HUES && outside * 2 >= distinct.len()
}

/// The page's elements grouped by role, with the hues each role carries.
/// Built on the first palette finding that asks, once per role, so a page
/// with no violet or cyan never pays for the walk.
#[derive(Default)]
struct CategoryHues {
    ink: std::cell::OnceCell<std::collections::HashMap<String, Vec<f64>>>,
    fill: std::cell::OnceCell<std::collections::HashMap<String, Vec<f64>>>,
}

impl CategoryHues {
    /// True when `el` wears its colour as one of a category system's hues:
    /// the elements in its role carry six or more distinct hues between them.
    fn is_category_colour(&self, dom: &dyn Dom, el: ElId, role: PaletteRole) -> bool {
        let Some((key, _)) = category_role_key(dom, el, role) else {
            return false;
        };
        let cell = match role {
            PaletteRole::Ink => &self.ink,
            PaletteRole::Fill => &self.fill,
        };
        let groups = cell.get_or_init(|| {
            let mut groups: std::collections::HashMap<String, Vec<f64>> = std::collections::HashMap::new();
            for other in dom.query_all(None, "*").unwrap_or_default() {
                if !element_is_scanned(dom, other) {
                    continue;
                }
                if let Some((key, hue)) = category_role_key(dom, other, role) {
                    groups.entry(key).or_default().push(hue);
                }
            }
            groups
        });
        groups.get(&key).is_some_and(|hues| hues_are_a_category_system(hues))
    }
}

/// The regex-on-HTML pass of collectBrowserFindings: `checkHtmlPatterns` on
/// the live document's HTML, selector-scoped filtering against the live DOM
/// (a selector matching nothing drops the finding; a match under a
/// data-impeccable-ignore ancestor is waived), and the mapping with the
/// pulsing-dot hero promotion. Returns `{ type, detail, severity? }`; the
/// caller applies `_ruleOk`.
pub fn scoped_html_pattern_findings(dom: &dyn Dom) -> Vec<BrowserFinding> {
    html_pattern_items(dom, &crate::checks::html_patterns::PatternContext::default())
        .0
        .into_iter()
        .map(|item| item.finding)
        .collect()
}

/// One finding of the pattern pass with what the pass resolved about it.
struct PatternItem {
    finding: BrowserFinding,
    /// The CSS selector the finding names, as the style text spells it.
    selector: Option<String>,
    /// The live elements `selector` resolves to (hosts for a pseudo-element
    /// selector); `None` when the finding names no selector.
    matches: Option<Vec<ElId>>,
}

/// Whether a pattern finding stands on the live page: `None` when its
/// selector resolves to nothing, only to waived elements, only to elements
/// nobody sees, or (for a style-text stripe) to no card rounded away from
/// it; otherwise the elements its selector resolves to (`None` inside when
/// it names no selector).
fn pattern_finding_stands<'s>(
    dom: &dyn Dom,
    f: &crate::checks::css_scan::PatternFinding,
    style_text: &'s str,
    index: &once_cell::unsync::OnceCell<crate::checks::css_scan::CssHostIndex<'s>>,
) -> Option<Option<Vec<ElId>>> {
    let Some(selector) = f.selector.as_deref().filter(|s| !s.is_empty()) else {
        if f.id == "pulsing-dot" {
            if let Some(anim) = crate::checks::css_scan::tailwind_pulsing_dot_anim(&f.snippet) {
                let tw_matches: Vec<ElId> = super::dom::elements_deep(dom)
                    .into_iter()
                    .filter(|&el| {
                        dom.attr(el, "class").is_some_and(|cls| {
                            crate::checks::css_scan::class_matches_tailwind_pulsing_dot(&cls, anim)
                        })
                    })
                    .collect();
                if !tw_matches.is_empty()
                    && tw_matches.iter().all(|&el| live_pulsing_dot_is_loader(dom, el, &tw_matches))
                {
                    return None;
                }
            }
        }
        return Some(None);
    };
    // A side bar in a hover or focus state paints on the elements its
    // selector names in any state.
    let state_free;
    let selector = if f.id == "side-tab" {
        state_free = crate::checks::side_bar::without_state_pseudos(selector);
        state_free.as_str()
    } else {
        selector
    };
    let matches = selector_nodes_for_live_dom(dom, selector)?;
    if matches.is_empty() {
        return None;
    }
    if !matches.iter().any(|el| !scoped_ignore_active(dom, *el, &f.id)) {
        return None;
    }
    // A motion, glow or dot declared for elements a visitor never
    // sees (a loader at `display: none`, a progress bar inside a
    // transparent wrapper, the rail of a stepper not drawn at this
    // width) is not on the page.
    if !super::painted::page_form_painted(dom, &f.id, &matches) {
        return None;
    }
    // A stripe, glow, halo or grid rule inside an `@media` or `@supports`
    // block that does not apply, or one a later rule overrides, paints
    // nothing on the element it names: the element's computed style must
    // carry what the rule declares ([`computed_paint_applies`]).
    if !matches.iter().any(|&el| computed_paint_applies(dom, el, selector, &f.id, &f.snippet)) {
        return None;
    }
    // Repeating-gradient hatches on data marks (progress/meter fills, chart
    // bars, legend swatches) or patterns repeated in a live legend/key swatch
    // encode data rather than surface ornament (REN-2880).
    if f.id == "repeating-stripes-gradient"
        && matches.iter().all(|&el| live_stripe_is_data_mark_or_legend_pattern(dom, el))
    {
        return None;
    }
    // Pulsing dots inside an active loading/progress indicator (`aria-busy="true"`,
    // `role="progressbar"`, or a dedicated 3+ dot empty sibling loader such as
    // `<span class="dots"><i></i><i></i><i></i></span>`) represent work in
    // progress rather than a decorative static status dot.
    if f.id == "pulsing-dot"
        && matches.iter().all(|&el| live_pulsing_dot_is_loader(dom, el, &matches))
    {
        return None;
    }
    // A side bar from the style text stands at 2px on any element it
    // paints, and thinner on a rounded one; a band across the top or bottom
    // only on a card rounded away from it.
    if let Some(side) = crate::checks::css_scan::side_stripe_index(f) {
        let corners = |el: ElId| {
            crate::checks::measures::parse_radius_corners(Some(&dom.style(el, "borderRadius")), dom.rect(el).width)
        };
        let stands = if side % 2 == 1 {
            let thickness = crate::checks::side_bar::side_bar_thickness(&f.snippet).unwrap_or(0.0);
            matches.iter().any(|&el| {
                crate::checks::side_bar::side_bar_stands(
                    thickness,
                    crate::checks::side_bar::corners_round(corners(el).as_ref()),
                )
            }) || (crate::checks::side_bar::is_state_side_bar(f)
                && matches
                    .iter()
                    .any(|&el| !crate::checks::side_bar::inline_style_squares_box(dom.attr(el, "style").as_deref()))
                && crate::checks::side_bar::side_bar_stands(
                    thickness,
                    index.get_or_init(|| crate::checks::css_scan::CssHostIndex::new(style_text)).side_bar_on_rounded_host(f),
                ))
        } else {
            matches
                .iter()
                .any(|&el| crate::checks::rules::is_rounded_away_from_side(corners(el).as_ref(), side))
        };
        if !stands {
            return None;
        }
    }
    Some(Some(matches))
}

/// Whether the box a pattern rule's selector names on `el` computes what
/// the rule declares: the `::before` / `::after` box for a part of the
/// selector list that names one, `el` itself for a part that does not.
/// A stripe needs a repeating gradient as its background or mask image, a
/// radial halo a radial gradient as its background image, a grid-line
/// background a gradient as its background image, and a glow the shadow
/// property its snippet names. A value the Dom did not record answers yes:
/// a host with none of the properties recorded, a pseudo-element whose mask
/// the capture predates, or the pseudo-element of a glow, halo or grid.
/// Other rules answer yes.
fn computed_paint_applies(dom: &dyn Dom, el: ElId, selector: &str, rule: &str, snippet: &str) -> bool {
    let has = |v: &str, needle: &str| v.to_ascii_lowercase().contains(needle);
    let drawn = |v: &str| v != "none" && v != "initial";
    let shadow_props: &[&str] = if snippet.contains("text-shadow") {
        &["textShadow"]
    } else {
        &["boxShadow"]
    };
    // Read off the host, or off a pseudo-element (`pseudo`) through `read`.
    let applies = |read: &dyn Fn(&str) -> String, pseudo: bool| match rule {
        "repeating-stripes-gradient" if pseudo => {
            let mask = read("maskImage");
            mask.is_empty() || has(&mask, "repeating-") || has(&read("backgroundImage"), "repeating-")
        }
        "repeating-stripes-gradient" => {
            let values = [read("backgroundImage"), read("maskImage"), read("webkitMaskImage")];
            values.iter().all(|v| v.is_empty()) || values.iter().any(|v| has(v, "repeating-"))
        }
        "radial-halo" => {
            let image = read("backgroundImage");
            image.is_empty() || has(&image, "radial-gradient")
        }
        "codex-grid-background" => {
            let image = read("backgroundImage");
            image.is_empty() || has(&image, "gradient")
        }
        "dark-glow" => shadow_props.iter().any(|p| {
            let v = read(p);
            v.is_empty() || drawn(&v)
        }),
        _ => true,
    };
    if !matches!(rule, "repeating-stripes-gradient" | "radial-halo" | "codex-grid-background" | "dark-glow") {
        return true;
    }
    let host = || applies(&|prop: &str| dom.style(el, prop), false);
    let pseudo = |name: &str| {
        // The capture records a pseudo-element only where its `content`
        // is a non-empty value, so the `content: ''` box a glow, halo or
        // grid decoration is usually drawn on reads as `none`: unrecorded,
        // which answers yes.
        if rule != "repeating-stripes-gradient" {
            return true;
        }
        let content = dom.pseudo_style(el, name, "content").unwrap_or_default();
        if content == "none" || content == "normal" {
            return false;
        }
        applies(&|prop: &str| dom.pseudo_style(el, name, prop).unwrap_or_default(), true)
    };
    selector_list_pseudos(selector).into_iter().any(|part| match part {
        Some(name) => pseudo(name),
        None => host(),
    })
}

fn token_in_ident(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    let nlen = needle.len();
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(needle) {
        let i = start + rel;
        let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        let next_ok = i + nlen == bytes.len() || !bytes[i + nlen].is_ascii_alphanumeric();
        if prev_ok && next_ok {
            return true;
        }
        start = i + 1;
    }
    false
}

fn live_el_is_data_mark_or_legend_container(dom: &dyn Dom, el: ElId) -> bool {
    let tag = dom.tag_name(el).to_ascii_lowercase();
    if matches!(tag.as_str(), "progress" | "meter") {
        return true;
    }
    if let Some(role) = dom.attr(el, "role") {
        let rl = role.trim().to_ascii_lowercase();
        if matches!(rl.as_str(), "progressbar" | "meter" | "graphics-document") {
            return true;
        }
        if rl == "img" && tag == "figure" {
            return true;
        }
    }
    if dom.attr(el, "aria-valuenow").is_some()
        || dom.attr(el, "aria-valuemin").is_some()
        || dom.attr(el, "aria-valuemax").is_some()
    {
        return true;
    }
    for attr in ["class", "id", "aria-label"] {
        if let Some(v) = dom.attr(el, attr) {
            let vl = v.to_ascii_lowercase();
            if ["progressbar", "progress-bar", "progress-fill", "meter-bar", "meter-fill", "chart-bar", "chart-bars", "bar-chart", "legend", "swatch", "map-key", "chart-key"]
                .iter()
                .any(|tok| token_in_ident(&vl, tok))
            {
                return true;
            }
        }
    }
    false
}

fn live_el_is_legend_swatch(dom: &dyn Dom, el: ElId) -> bool {
    let r = dom.rect(el);
    if !r.all_finite() || r.width <= 0.0 || r.height <= 0.0 || r.width > 64.0 || r.height > 64.0 {
        return false;
    }
    let mut cur = Some(el);
    for _ in 0..3 {
        let Some(c) = cur else { break };
        for attr in ["class", "id", "aria-label"] {
            if let Some(v) = dom.attr(c, attr) {
                let vl = v.to_ascii_lowercase();
                if ["legend", "swatch", "map-key", "chart-key", "key"]
                    .iter()
                    .any(|tok| token_in_ident(&vl, tok))
                {
                    return true;
                }
            }
        }
        cur = dom.parent(c);
    }
    false
}

fn live_stripe_is_data_mark_or_legend_pattern(dom: &dyn Dom, el: ElId) -> bool {
    let mut cur = Some(el);
    for _ in 0..3 {
        let Some(c) = cur else { break };
        if live_el_is_data_mark_or_legend_container(dom, c) {
            return true;
        }
        cur = dom.parent(c);
    }
    if live_el_is_legend_swatch(dom, el) {
        return true;
    }
    // Pattern repeated in a live legend/key swatch sharing the same computed
    // repeating-gradient `backgroundImage`.
    let bg = dom.style(el, "backgroundImage").to_ascii_lowercase();
    if bg.contains("repeating-") {
        if let Ok(all) = dom.query_all(None, "*") {
            for other in all {
                if other == el {
                    continue;
                }
                if live_el_is_legend_swatch(dom, other)
                    && dom.style(other, "backgroundImage").to_ascii_lowercase() == bg
                {
                    return true;
                }
            }
        }
    }
    false
}

/// Whether `el` (one of the `matches` of a `pulsing-dot` CSS rule) belongs to
/// an active loading/progress indicator rather than a decorative status dot:
/// either it sits inside an `aria-busy="true"` or `role="progressbar"` subtree,
/// or it is one of 3+ empty identical-tag sibling dots inside a dedicated
/// non-root wrapper element (e.g. `<span class="dots"><i></i><i></i><i></i></span>`).
fn live_pulsing_dot_is_loader(dom: &dyn Dom, el: ElId, matches: &[ElId]) -> bool {
    let mut cur = if el == 0 { None } else { Some(el) };
    while let Some(c) = cur {
        if dom.attr(c, "aria-busy").is_some_and(|v| v.trim().eq_ignore_ascii_case("true")) {
            return true;
        }
        if dom
            .attr(c, "role")
            .is_some_and(|v| v.split_ascii_whitespace().any(|t| t.eq_ignore_ascii_case("progressbar")))
        {
            return true;
        }
        cur = super::dom::composed_parent(dom, c);
    }
    if !dom.text_content(el).trim().is_empty() || !dom.children(el).is_empty() {
        return false;
    }
    let Some(parent) = dom.parent(el) else { return false };
    let parent_tag = tag_lower(dom, parent);
    if matches!(parent_tag.as_str(), "html" | "body" | "main") {
        return false;
    }
    if !dom.text_content(parent).trim().is_empty() {
        return false;
    }
    let kids = dom.children(parent);
    if kids.len() < 3 {
        return false;
    }
    let el_tag = tag_lower(dom, el);
    kids.iter().all(|k| {
        matches.contains(k)
            && tag_lower(dom, *k) == el_tag
            && dom.text_content(*k).trim().is_empty()
            && dom.children(*k).is_empty()
    })
}

/// For each part of a selector list (split on commas outside quotes,
/// brackets and parentheses), the `::before` / `::after` it names at its
/// top level, if any. A comma inside `:is()` or a `:before` inside an
/// attribute value (`[data-icon=":before"]`) is not one.
fn selector_list_pseudos(selector: &str) -> Vec<Option<&'static str>> {
    let bytes = selector.as_bytes();
    let mut parts = Vec::new();
    let mut current: Option<&'static str> = None;
    let mut quote: Option<u8> = None;
    let mut depth = 0i32;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            i += 2;
            continue;
        }
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b',' if depth <= 0 => parts.push(current.take()),
            b':' if depth <= 0 => {
                let rest = &selector[i..];
                let name = rest.trim_start_matches(':');
                for (word, pseudo) in [("before", "::before"), ("after", "::after")] {
                    let ends = name
                        .as_bytes()
                        .get(word.len())
                        .is_none_or(|c| !(c.is_ascii_alphanumeric() || *c == b'-' || *c == b'_'));
                    if name.len() >= word.len()
                        && name.as_bytes()[..word.len()].eq_ignore_ascii_case(word.as_bytes())
                        && ends
                    {
                        current = Some(pseudo);
                    }
                }
                i += rest.len() - name.len();
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(current);
    parts
}

/// `html` with the text inside every `<script>` element removed and the
/// tags kept. A serialized document cannot hold `</script` inside a script,
/// so the first one after the start tag closes it. A `<script` inside an
/// HTML comment or a `<style>` block is not a script, and a script with no `</script` after it
/// keeps its text: the rest of the document stays as it was.
fn without_script_text(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut from = 0usize;
    let mut search = 0usize;
    while let Some(rel) = lower[search..].find("<script") {
        let start = search + rel;
        // A comment or a `<style>` block before it is skipped whole: a
        // `<script` in either is text, not a tag.
        let comment = lower[search..start].find("<!--").map(|p| (search + p, "<!--".len(), "-->"));
        let style = lower[search..start]
            .match_indices("<style")
            .map(|(p, _)| search + p)
            .find(|&p| lower.as_bytes().get(p + 6).is_some_and(|b| b.is_ascii_whitespace() || *b == b'>'))
            .map(|p| (p, "<style".len(), "</style"));
        if let Some((at, open_len, close)) = [comment, style].into_iter().flatten().min_by_key(|(at, _, _)| *at) {
            match lower[at + open_len..].find(close) {
                Some(end) => {
                    search = at + open_len + end + close.len();
                    continue;
                }
                None => break,
            }
        }
        let after = start + "<script".len();
        let delimited = lower
            .as_bytes()
            .get(after)
            .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/');
        if !delimited {
            search = after;
            continue;
        }
        let Some(open_end) = lower[after..].find('>').map(|p| after + p + 1) else {
            break;
        };
        let closing = lower[open_end..].match_indices("</script").map(|(p, _)| open_end + p).find(|&p| {
            lower
                .as_bytes()
                .get(p + "</script".len())
                .is_none_or(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
        });
        let Some(close) = closing else {
            break;
        };
        out.push_str(&html[from..open_end]);
        from = close;
        search = close + "</script".len();
    }
    out.push_str(&html[from..]);
    out
}

/// [`scoped_html_pattern_findings`] keeping each finding's selector and the
/// elements it resolves to, plus the style corpus the pass read.
fn html_pattern_items(
    dom: &dyn Dom,
    context: &crate::checks::html_patterns::PatternContext,
) -> (Vec<PatternItem>, String) {
    // A script's text is not markup: a `style` attribute or a `<style>`
    // block written inside a JS string (gseek.kr's course cards, built by a
    // template literal) paints only once the script inserts it, and then
    // the live DOM carries it as an element of its own.
    let html = without_script_text(&dom.document_html_for_patterns());
    // Linked stylesheets are absent from the page's outerHTML, so the probe
    // hands their readable, live-resolving rules to the style corpus (#709).
    let mut corpora = crate::checks::html_patterns::build_html_pattern_corpora(&html);
    let linked_css = dom.linked_stylesheet_text();
    if !linked_css.is_empty() {
        corpora.style_text.push('\n');
        corpora.style_text.push_str(&linked_css);
    }
    // A rule that reports one candidate reports the first that stands here.
    let host_index = once_cell::unsync::OnceCell::new();
    let all = crate::checks::html_patterns::check_html_patterns_picking(
        &html,
        Some(&corpora),
        context,
        &|f| pattern_finding_stands(dom, f, &corpora.style_text, &host_index).is_some(),
    );
    // Left and right side bars are read by the side bar scan, whatever state
    // or colour; the recorded stripe scans keep the top and bottom bands.
    let all = all
        .into_iter()
        .filter(|f| !crate::checks::side_bar::is_inline_side_tab(&f.id, &f.snippet))
        .chain(crate::checks::side_bar::scan_css_text_for_side_bars_with(&corpora.style_text, true));
    let mut out = Vec::new();
    // Computed lazily: the accent check below is the only caller and it is
    // rare, so an unrelated page never pays for the sweep.
    let mut paints_stock_violet: Option<bool> = None;
    for f in all {
        if f.id == "ai-color-palette" && f.snippet == PURPLE_ACCENT_SNIPPET {
            let painted = match paints_stock_violet {
                Some(v) => v,
                None => {
                    let v = page_paints_stock_violet(dom);
                    paints_stock_violet = Some(v);
                    v
                }
            };
            if !painted {
                continue;
            }
        }
        let Some(resolved) = pattern_finding_stands(dom, &f, &corpora.style_text, &host_index) else {
            continue;
        };
        let mut item = BrowserFinding::new(f.id.clone(), f.snippet.clone());
        if let Some(sev) = f.severity.as_ref().filter(|s| !s.is_empty()) {
            item.severity = Some(sev.clone());
        } else if f.id == "pulsing-dot" {
            if let Some(selector) = f.selector.as_deref().filter(|s| !s.is_empty()) {
                if let Ok(Some(dot)) = dom.query_one(None, selector) {
                    let rect = dom.rect(dot);
                    let page_top = rect.top + dom.scroll_y();
                    if page_top <= 900.0 {
                        item.severity = Some("error".to_string());
                    }
                }
            }
        }
        out.push(PatternItem {
            finding: item,
            selector: f.selector.clone().filter(|s| !s.is_empty()),
            matches: resolved,
        });
    }
    (out, corpora.style_text)
}

// ─── One report per declaration ─────────────────────────────────────────────
//
// Several rules read one declaration twice: off the element's computed style
// and off the stylesheet text (or the class attribute). In the URL engine the
// element forms run first and read every element, so a text form stands only
// where no element form already speaks for the same declaration, and, where
// the rule is about paint, only where an element it names could show it.

/// The class-attribute findings' snippet suffix.
const CLASS_FORM_SUFFIX: &str = "(Tailwind)";

/// The utility-class form of gradient text and bounce easing names the
/// treatment the computed form reads off the same element. Once the computed
/// form has reported that treatment on that element, the class form is a
/// second report of one declaration. For bounce easing only the animation
/// name is that twin (`animate-bounce` computes to `animation: bounce`); an
/// overshooting `cubic-bezier()` is a separate declaration and leaves the
/// class form standing.
fn drop_covered_class_forms(findings: &mut Vec<BrowserFinding>) {
    let computed: Vec<String> = findings
        .iter()
        .filter(|f| {
            !f.detail.ends_with(CLASS_FORM_SUFFIX)
                && (f.type_ == "gradient-text"
                    || (f.type_ == "bounce-easing" && f.detail.starts_with("animation: ")))
        })
        .map(|f| f.type_.clone())
        .collect();
    if !computed.is_empty() {
        findings.retain(|f| !(f.detail.ends_with(CLASS_FORM_SUFFIX) && computed.contains(&f.type_)));
    }
    drop_covered_palette_forms(findings);
}

/// The contrast below which an element's text is as good as gone: its size
/// is not what a reader misses. Read off the ratio low-contrast prints, at
/// one decimal this far under its bar ([`crate::color::ratio_label`]): a
/// printed `1.2` is a measured ratio under 1.25 and a printed `1.3` is not,
/// so the cutoff on the printed value is exactly the cutoff on the measured
/// one.
const VANISHING_INK_RATIO: f64 = 1.25;

/// Text the element's own low-contrast finding scores under
/// [`VANISHING_INK_RATIO`] belongs to that finding alone: `tiny-text` and
/// `undersized-ui-text` on the same element report a size nobody can see
/// (vps.dance's `p.nid`, #eee on #f8f8f8 at 1.07:1). Where low-contrast did
/// not report on the element, or its verdict is provisional (handed to the
/// pixel pass, turned off, ignored inline), the size findings stand.
fn drop_size_findings_on_vanishing_ink(findings: &mut Vec<BrowserFinding>) {
    let vanishes = findings.iter().any(|f| {
        f.type_ == "low-contrast"
            && f.detail
                .split_once(':')
                .and_then(|(ratio, _)| ratio.trim().parse::<f64>().ok())
                .is_some_and(|ratio| ratio < VANISHING_INK_RATIO)
    });
    if vanishes {
        findings.retain(|f| f.type_ != "tiny-text" && f.type_ != "undersized-ui-text");
    }
}

/// ai-color-palette reports one finding per element and concern. Its class
/// forms (`Purple/violet gradient (Tailwind)`, `text-purple-600 on heading`)
/// name what its computed forms read off the same element, so a computed
/// form speaks for them. And a gradient clipped to the text is what
/// gradient-text reports: the palette's gradient forms on that element are a
/// second report of one fill (observations-28, round 7 branch 5).
fn drop_covered_palette_forms(findings: &mut Vec<BrowserFinding>) {
    let palette = |f: &BrowserFinding| f.type_ == "ai-color-palette";
    let is_gradient_form = |f: &BrowserFinding| {
        palette(f) && (f.detail.ends_with(" gradient background") || f.detail == "Purple/violet gradient (Tailwind)")
    };
    let is_class_text_form = |f: &BrowserFinding| {
        palette(f) && f.detail.starts_with("text-") && f.detail.ends_with(" on heading")
    };
    let computed_gradient = findings
        .iter()
        .any(|f| palette(f) && f.detail.ends_with(" gradient background"));
    let computed_text = findings
        .iter()
        .any(|f| palette(f) && f.detail.starts_with("Purple/violet text (") && f.detail.ends_with(" on heading"));
    let clipped_gradient = findings.iter().any(|f| f.type_ == "gradient-text");
    if !(computed_gradient || computed_text || clipped_gradient) {
        return;
    }
    findings.retain(|f| {
        if clipped_gradient && is_gradient_form(f) {
            return false;
        }
        if computed_gradient && palette(f) && f.detail == "Purple/violet gradient (Tailwind)" {
            return false;
        }
        !(computed_text && is_class_text_form(f))
    });
}

/// Whether the page's painted root background is dark: the first of `html`
/// and `body` with an opaque fill, which is what the canvas shows. `None`
/// where that cannot be read off the root (neither paints a fill, or the
/// fill sits under an image or a gradient), which leaves the decision to the
/// stylesheet text. A root where neither paints anything at all shows the
/// browser's white canvas, and reads light where nothing else on the page
/// stands in for the ground ([`unpainted_root_reads_light`]).
///
/// [`unpainted_root_reads_light`]: super::page_checks::unpainted_root_reads_light
fn painted_root_is_dark(dom: &dyn Dom) -> Option<bool> {
    let mut tinted = false;
    for el in [dom.document_element(), dom.body()].into_iter().flatten() {
        let image = dom.style(el, "backgroundImage");
        // A gradient wash too faint to change the ground (looot.ai's 8%
        // mint corner over a white body) leaves the fill under it readable.
        let paints_image = !image.is_empty() && image != "none" && !is_faint_gradient_wash(&image);
        match crate::color::parse_any_color(Some(&dom.style(el, "backgroundColor"))) {
            Some(fill) if fill.alpha_or_one() > 0.5 => {
                return if paints_image {
                    None
                } else {
                    Some(crate::color::relative_luminance(&fill) < 0.1)
                };
            }
            _ if paints_image => return None,
            Some(fill) if fill.alpha_or_one() > 0.0 => tinted = true,
            _ => {}
        }
    }
    if !tinted && dom.body().is_some() && super::page_checks::unpainted_root_reads_light(dom) {
        return Some(false);
    }
    None
}

/// The alpha under which every stop of a root's gradient leaves the fill
/// beneath it as the colour a visitor reads.
const ROOT_WASH_MAX_STOP_ALPHA: f64 = 0.1;

/// Whether a `background-image` is only gradients whose colour stops all
/// paint at [`ROOT_WASH_MAX_STOP_ALPHA`] or less. A picture, or a stop that
/// cannot be read, is not.
fn is_faint_gradient_wash(image: &str) -> bool {
    if image.contains("url(") || image.contains("image-set(") || image.contains("element(") || image.contains("paint(") {
        return false;
    }
    let stops = crate::color::parse_gradient_colors(Some(image));
    !stops.is_empty() && stops.iter().all(|c| c.alpha_or_one() <= ROOT_WASH_MAX_STOP_ALPHA)
}

/// Whether a resolved surface is light (the dark-background forms' threshold).
fn is_light_surface(surface: &crate::color::Rgba) -> bool {
    crate::color::relative_luminance(surface) >= 0.1
}

/// Whether a page form that claims a dark page stands, from the painted root
/// and the surfaces the engine read under the elements it names (`None` for
/// a surface it could not read). A dark surface makes it stand whatever the
/// root is: a halo in the dark band of a light page is on a dark surface.
/// Surfaces all read as light drop it. With no element to read, the painted
/// root decides, and an unread root keeps the stylesheet's decision. A
/// surface the walk could not read (a gradient, an image) keeps the finding.
fn dark_claim_stands(root_dark: Option<bool>, surfaces: &[Option<crate::color::Rgba>]) -> bool {
    if surfaces
        .iter()
        .any(|s| s.as_ref().map_or(false, |c| !is_light_surface(c)))
    {
        return true;
    }
    if surfaces.is_empty() {
        return root_dark != Some(false);
    }
    !surfaces.iter().all(|s| s.as_ref().map_or(false, is_light_surface))
}

/// The page-level forms of gradient-text, bounce-easing, dark-glow,
/// radial-halo, marquee and side-tab, reconciled with the element
/// findings already on the page. Other rules pass through unchanged.
fn reconcile_page_level_forms(
    dom: &dyn Dom,
    groups: &[FindingGroup],
    items: Vec<PatternItem>,
    style_text: &str,
    root_dark: Option<bool>,
) -> Vec<BrowserFinding> {
    let element_findings = |rule: &str| -> Vec<&BrowserFinding> {
        groups
            .iter()
            .flat_map(|g| g.findings.iter())
            .filter(|f| f.type_ == rule)
            .collect()
    };
    let mut marquees: Vec<(Vec<ElId>, Vec<ElId>)> = Vec::new();
    let mut out = Vec::new();
    for item in items {
        let stands = match item.finding.type_.as_str() {
            // Both page forms describe one treatment, text clipped to a
            // gradient, and the element forms read it off every element.
            "gradient-text" => {
                element_findings("gradient-text").is_empty() && !gradient_declaration_silent(dom, &item)
            }
            "bounce-easing" => {
                let page = bounce_declarations(&item.finding.detail);
                !element_findings("bounce-easing").iter().any(|f| {
                    let own = bounce_declarations(&f.detail);
                    page.iter().any(|p| own.iter().any(|o| o.same_as(p)))
                })
            }
            "dark-glow" => {
                dark_glow_page_form_stands(dom, &element_findings("dark-glow"), &item, style_text, root_dark)
            }
            "radial-halo" => radial_halo_page_form_stands(dom, &item, root_dark),
            "marquee" => marquee_page_form_stands(dom, &item, &mut marquees),
            "side-tab" => side_tab_page_form_stands(groups, &item),
            _ => true,
        };
        if stands {
            let mut finding = item.finding;
            // A dark claim that stands on a light root stands on the dark
            // surfaces under its elements (looot.ai's halo in a dark card on
            // a mint-washed white page), which is the element form's wording.
            if root_dark == Some(false)
                && matches!(finding.type_.as_str(), "dark-glow" | "radial-halo")
            {
                if let Some(head) = finding.detail.strip_suffix("on dark page") {
                    finding.detail = format!("{head}on dark background");
                }
            }
            out.push(finding);
        }
    }
    out
}

/// Whether every element on the page that computes a gradient clipped to its
/// text was measured silent by the element form: not painted at capture, or
/// painting no ramp on its glyphs (a watermark, one colour over the text).
/// Then the stylesheet's declaration shows nothing either. With no such
/// element (the clip sits on a pseudo-element), or one the element form did
/// not read (a wrapper of per-word spans), the text form stands as before.
fn clipped_gradients_all_silent(dom: &dyn Dom) -> bool {
    let clipped: Vec<ElId> = dom
        .query_all(None, "*")
        .unwrap_or_default()
        .into_iter()
        .filter(|&el| computes_clipped_gradient(dom, el))
        .collect();
    !clipped.is_empty() && clipped.into_iter().all(|el| clipped_gradient_silent(dom, el))
}

fn computes_clipped_gradient(dom: &dyn Dom, el: ElId) -> bool {
    let clip = dom.style(el, "webkitBackgroundClip");
    let clip = if clip.is_empty() { dom.style(el, "backgroundClip") } else { clip };
    // A multi-layer `text, text` clip is not read here: whether ardainc's
    // shimmer eyebrows report per element waits on taste call r9-t4.
    clip == "text" && dom.style(el, "backgroundImage").contains("gradient")
}

fn clipped_gradient_silent(dom: &dyn Dom, el: ElId) -> bool {
    super::painted::unpainted_for(dom, el, super::painted::PaintGate::Text).is_some()
        || !super::element_checks::gradient_text_paints_a_ramp(dom, el)
        || super::element_checks::gradient_text_is_a_shimmer(dom, el)
}

/// Whether the declaration a stylesheet gradient-text form names is silent:
/// every element its selector resolves to computes the clipped gradient and
/// was measured silent. A selector whose elements do not compute it (the
/// hosts of a pseudo-element, which carries the gradient itself) is not
/// silent, whatever other elements on the page do. A form with no resolved
/// selector falls back to [`clipped_gradients_all_silent`].
fn gradient_declaration_silent(dom: &dyn Dom, item: &PatternItem) -> bool {
    match item.matches.as_deref() {
        Some(matches) if !matches.is_empty() => matches
            .iter()
            .all(|&el| computes_clipped_gradient(dom, el) && clipped_gradient_silent(dom, el)),
        _ => clipped_gradients_all_silent(dom),
    }
}

/// One bounce declaration as a finding names it.
#[derive(Debug, Clone, PartialEq)]
enum BounceDeclaration {
    /// An animation name, lowercased.
    Name(String),
    /// An overshooting timing function's four numbers.
    Bezier([f64; 4]),
}

impl BounceDeclaration {
    fn same_as(&self, other: &BounceDeclaration) -> bool {
        match (self, other) {
            (Self::Name(a), Self::Name(b)) => a == b,
            (Self::Bezier(a), Self::Bezier(b)) => {
                a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 1e-6)
            }
            _ => false,
        }
    }
}

static BOUNCE_NAME_SPLIT_RE: once_cell::sync::Lazy<regex::Regex> =
    once_cell::sync::Lazy::new(|| {
        regex::Regex::new(&format!("[,{}]+", crate::js::WS_CHARS)).expect("BOUNCE_NAME_SPLIT_RE")
    });

/// The declarations a bounce-easing snippet names: `animation: <names>`,
/// `animate-bounce (Tailwind)` (Tailwind's `bounce` keyframes) or
/// `cubic-bezier(a, b, c, d)`. The text form's spelling of the numbers
/// (`.34`) and the computed form's (`0.34`) compare equal.
fn bounce_declarations(detail: &str) -> Vec<BounceDeclaration> {
    if let Some(names) = detail.strip_prefix("animation: ") {
        return BOUNCE_NAME_SPLIT_RE
            .split(names)
            .filter(|n| !n.is_empty())
            .map(|n| BounceDeclaration::Name(crate::js::to_lower_case(n)))
            .collect();
    }
    if detail.starts_with("animate-bounce") {
        return vec![BounceDeclaration::Name("bounce".to_string())];
    }
    if let Some(m) = crate::checks::rules::BEZIER_RE.captures(detail) {
        let n = |i: usize| crate::js::parse_float(&m[i]);
        return vec![BounceDeclaration::Bezier([n(1), n(2), n(3), n(4)])];
    }
    Vec::new()
}

static GLOW_DECLARATION_RE: once_cell::sync::Lazy<regex::Regex> =
    once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"(box-shadow|text-shadow) glow \((#[0-9a-fA-F]+)\)")
            .expect("GLOW_DECLARATION_RE")
    });

/// A dark-glow snippet's shadow property and colour.
fn glow_declaration(detail: &str) -> Option<(String, String)> {
    GLOW_DECLARATION_RE
        .captures(detail)
        .map(|m| (m[1].to_string(), crate::js::to_lower_case(&m[2])))
}

/// The dark-glow page form stands where the element form cannot speak for
/// it. An element finding of the same shadow and colour already reports it.
/// A selector that names elements (no pseudo-element) is answered by the
/// element form, which read those elements' computed shadows, their size,
/// opacity and surface: it either reported them or measured no glow (an
/// override such as a later `text-shadow: none`, a box with no area, a light
/// surface). A pseudo-element's shadow is not in its host's computed style,
/// so that form stands, and where it claims a dark page the hosts' surfaces
/// and the painted root decide ([`dark_claim_stands`]). A form with no
/// selector (a keyframe step, an inline `style` attribute) stands as before,
/// unless it claims a dark page and the painted root is light, or it is a
/// step of `@keyframes` that no painted element runs
/// ([`glow_keyframes_run_nowhere`]).
fn dark_glow_page_form_stands(
    dom: &dyn Dom,
    element_findings: &[&BrowserFinding],
    item: &PatternItem,
    style_text: &str,
    root_dark: Option<bool>,
) -> bool {
    if let Some(page) = glow_declaration(&item.finding.detail) {
        if element_findings
            .iter()
            .any(|f| glow_declaration(&f.detail).as_ref() == Some(&page))
        {
            return false;
        }
    }
    let claims_dark = item.finding.detail.ends_with("on dark page");
    let (Some(selector), Some(hosts)) = (item.selector.as_deref(), item.matches.as_ref()) else {
        // No rule to name (an inline `style` attribute, a keyframe step):
        // the declaration reaches the page through the elements whose
        // computed shadow carries it, and the element form read each of
        // those, its size, opacity, surface and paint at capture, and
        // reported it or measured no glow (liquid-log-glow.lovable.app's
        // progress fill at width 0, jyes.com.tw's loading toast). Only a
        // declaration no element computes is left to the text.
        let casters = glow_declaration(&item.finding.detail)
            .map(|(prop, hex)| elements_casting_glow(dom, &prop, &hex))
            .unwrap_or_default();
        if !casters.is_empty() {
            return false;
        }
        if let Some((prop, hex)) = glow_declaration(&item.finding.detail) {
            if glow_keyframes_run_nowhere(dom, style_text, &prop, &hex) {
                return false;
            }
        }
        if !claims_dark {
            return true;
        }
        // No rule to name (a keyframe step, an inline `style` attribute):
        // read the surfaces under the elements that cast the shadow.
        let surfaces: Vec<Option<crate::color::Rgba>> = glow_declaration(&item.finding.detail)
            .map(|(prop, hex)| elements_casting_glow(dom, &prop, &hex))
            .unwrap_or_default()
            .into_iter()
            .map(|el| dom.parent(el).and_then(|p| super::background::resolve_background_info(dom, p).color))
            .collect();
        return dark_claim_stands(root_dark, &surfaces);
    };
    if pseudo_element_host_selector(selector).is_none() {
        return false;
    }
    if claims_dark {
        let surfaces: Vec<Option<crate::color::Rgba>> = hosts
            .iter()
            .map(|&host| super::background::resolve_background_info(dom, host).color)
            .collect();
        return dark_claim_stands(root_dark, &surfaces);
    }
    true
}

/// The radial-halo page form claims a dark page. The surface under each
/// element its selector names (its own opaque fill, else what lies behind
/// it) and the painted root decide ([`dark_claim_stands`]).
fn radial_halo_page_form_stands(dom: &dyn Dom, item: &PatternItem, root_dark: Option<bool>) -> bool {
    let surface = |el: ElId| -> Option<crate::color::Rgba> {
        if let Some(fill) = crate::color::parse_any_color(Some(&dom.style(el, "backgroundColor"))) {
            if fill.alpha_or_one() > 0.5 {
                return Some(fill);
            }
        }
        dom.parent(el)
            .and_then(|p| super::background::resolve_background_info(dom, p).color)
    };
    // With no rule to name (an inline `style` attribute), the elements whose
    // computed background paints the halo's colour are the ones it names.
    let elements: Vec<ElId> = match item.matches.as_ref() {
        Some(elements) => elements.clone(),
        None => HALO_COLOR_RE
            .captures(&item.finding.detail)
            .map(|m| elements_painting_halo(dom, &crate::js::to_lower_case(&m[1])))
            .unwrap_or_default(),
    };
    let surfaces: Vec<Option<crate::color::Rgba>> = elements.iter().map(|&el| surface(el)).collect();
    // A halo is light thrown on a darker surface. A stop no lighter than
    // every surface it was read on is a vignette in the surface's own tone
    // (weborama.com's dark green wash on its dark green band), not a glow.
    // An unread surface keeps the finding.
    let halo = HALO_COLOR_RE
        .captures(&item.finding.detail)
        .and_then(|m| crate::color::parse_any_color(Some(&m[1])));
    if let Some(halo) = halo {
        let halo_luminance = crate::color::relative_luminance(&halo);
        if !surfaces.is_empty()
            && surfaces.iter().all(|s| {
                s.as_ref()
                    .is_some_and(|c| crate::color::relative_luminance(c) >= halo_luminance)
            })
        {
            return false;
        }
    }
    dark_claim_stands(root_dark, &surfaces)
}

/// The element a page-level stylesheet finding (reported on `body`) can be
/// shown on: the first element painted at capture whose computed style
/// carries the declaration the finding names: a radial-gradient halo or a
/// glow in the finding's colour, a `polygon()` clip with the finding's
/// vertex count, or the finding's overshooting timing function or bounce
/// animation. Computed values have every `var()`
/// resolved, so this finds the element a declaration spelled through a
/// custom property paints on (`.g1 { background: radial-gradient(circle,
/// var(--accent) 0%, transparent 70%) }`), which a reader of the stylesheet
/// text cannot. Evidence only: the finding still names the page. `None` for
/// other rules and when no painted element carries it.
pub fn page_form_anchor(dom: &dyn Dom, rule: &str, detail: &str) -> Option<ElId> {
    let mut carriers = match rule {
        "radial-halo" => HALO_COLOR_RE
            .captures(detail)
            .map(|m| elements_painting_halo(dom, &crate::js::to_lower_case(&m[1])))?,
        "dark-glow" => glow_declaration(detail).map(|(prop, hex)| elements_casting_glow(dom, &prop, &hex))?,
        "organic-clip-path" => ORGANIC_VERTICES_RE
            .captures(detail)
            .and_then(|m| m[1].parse::<usize>().ok())
            .map(|n| elements_clipped_to_polygon(dom, n))?,
        "bounce-easing" => {
            let declared = bounce_declarations(detail);
            if declared.is_empty() {
                return None;
            }
            elements_easing_with(dom, &declared)
        }
        _ => return None,
    };
    // A halo fades to transparent: an opaque radial fill in the same colour
    // earlier in the page is not the declaration the finding names, so the
    // gradients that fade out go first.
    if rule == "radial-halo" {
        carriers.sort_by_key(|&el| !FADES_OUT_RE.is_match(&dom.style(el, "backgroundImage")));
    }
    carriers
        .into_iter()
        .find(|&el| super::painted::unpainted_for(dom, el, super::painted::PaintGate::Box).is_none())
}

/// A computed gradient with a fully transparent stop (`transparent`
/// computes to `rgba(0, 0, 0, 0)`).
static FADES_OUT_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
    regex::Regex::new(r"rgba\([^)]*,\s*0(?:\.0+)?\s*\)|transparent").expect("FADES_OUT_RE")
});

static ORGANIC_VERTICES_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
    regex::Regex::new(r"polygon\(\) with (\d+) vertices").expect("ORGANIC_VERTICES_RE")
});

/// The elements whose computed `clip-path` is a `polygon()` the
/// organic-clip-path rule would report with `vertices` points
/// ([`crate::checks::css_scan::organic_polygon_vertices`]: the same count,
/// grid, rectilinear and zigzag tests the scan applies to the stylesheet).
fn elements_clipped_to_polygon(dom: &dyn Dom, vertices: usize) -> Vec<ElId> {
    dom.query_all(None, "*")
        .unwrap_or_default()
        .into_iter()
        .filter(|&el| {
            let clip = dom.style(el, "clipPath");
            clip.trim()
                .strip_prefix("polygon(")
                .and_then(|b| b.strip_suffix(')'))
                .and_then(crate::checks::css_scan::organic_polygon_vertices)
                == Some(vertices)
        })
        .collect()
}

/// The elements whose computed animation or transition timing function is
/// one of the `declared` overshooting curves, or whose computed animation
/// name is one of the `declared` names.
fn elements_easing_with(dom: &dyn Dom, declared: &[BounceDeclaration]) -> Vec<ElId> {
    dom.query_all(None, "*")
        .unwrap_or_default()
        .into_iter()
        .filter(|&el| {
            let mut own: Vec<BounceDeclaration> = Vec::new();
            for prop in ["animationTimingFunction", "transitionTimingFunction"] {
                let value = dom.style(el, prop);
                for m in crate::checks::rules::BEZIER_RE.captures_iter(&value) {
                    let n = |i: usize| crate::js::parse_float(&m[i]);
                    own.push(BounceDeclaration::Bezier([n(1), n(2), n(3), n(4)]));
                }
            }
            let names = dom.style(el, "animationName");
            if names != "none" {
                own.extend(
                    BOUNCE_NAME_SPLIT_RE
                        .split(&names)
                        .filter(|n| !n.is_empty() && *n != "none")
                        .map(|n| BounceDeclaration::Name(crate::js::to_lower_case(n))),
                );
            }
            own.iter().any(|o| declared.iter().any(|d| o.same_as(d)))
        })
        .collect()
}

static HALO_COLOR_RE: once_cell::sync::Lazy<regex::Regex> =
    once_cell::sync::Lazy::new(|| regex::Regex::new(r"halo \((#[0-9a-fA-F]+) ").expect("HALO_COLOR_RE"));

/// The elements whose computed background draws a radial gradient with a
/// stop in `hex` (lowercase `#rrggbb`).
fn elements_painting_halo(dom: &dyn Dom, hex: &str) -> Vec<ElId> {
    dom.query_all(None, "*")
        .unwrap_or_default()
        .into_iter()
        .filter(|&el| {
            let image = dom.style(el, "backgroundImage");
            image.contains("radial-gradient")
                && crate::color::parse_gradient_colors(Some(&image))
                    .iter()
                    .any(|c| crate::color::color_to_hex(Some(c)) == hex)
        })
        .collect()
}

/// The elements whose computed `prop` (`box-shadow` / `text-shadow`) has a
/// layer in `hex` (lowercase `#rrggbb`) that is a glow: blurred by more than
/// 4px, the floor the rule itself reads a glow from. A hard ring in the same
/// colour (`0 0 0 1px`) is an outline, not the glow the finding names.
fn elements_casting_glow(dom: &dyn Dom, prop: &str, hex: &str) -> Vec<ElId> {
    let computed = if prop == "text-shadow" { "textShadow" } else { "boxShadow" };
    dom.query_all(None, "*")
        .unwrap_or_default()
        .into_iter()
        .filter(|&el| {
            let value = dom.style(el, computed);
            value != "none"
                && crate::js_ext_a::split_commas_outside_parens(&value).into_iter().any(|layer| {
                    crate::checks::rules::find_shadow_color(layer).map_or(false, |info| {
                        let blur = crate::checks::rules::extract_shadow_lengths(layer, Some((info.start, info.end)))
                            .get(2)
                            .copied();
                        blur.is_some_and(|b| b > 4.0)
                            && info.color.map_or(false, |c| crate::color::color_to_hex(Some(&c)) == hex)
                    })
                })
        })
        .collect()
}

static KEYFRAMES_NAME_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
    regex::Regex::new(r#"@(?:-webkit-|-moz-)?keyframes\s+["']?([^\s{"']+)"#).expect("KEYFRAMES_NAME_RE")
});

/// Whether a glow no element computes is a step of `@keyframes` that nothing
/// on the page runs: the style text declares at least one `@keyframes` whose
/// frames set `prop` to a shadow of colour `hex`, and no element painted at
/// capture carries one of those names in its `animation-name`. A stylesheet
/// that ships an animation for a class the page does not use (a cart button
/// that is not rendered) puts no glow in front of a visitor.
///
/// Keyframes the probe cannot read, and a declaration no readable keyframes
/// carry (an inline `style` attribute), answer no: the form stands as before.
fn glow_keyframes_run_nowhere(dom: &dyn Dom, style_text: &str, prop: &str, hex: &str) -> bool {
    let mut names: Vec<String> = Vec::new();
    for m in KEYFRAMES_NAME_RE.captures_iter(style_text) {
        let name = m[1].to_string();
        if names.contains(&name) {
            continue;
        }
        let casts = dom.keyframes(&name).is_some_and(|frames| {
            frames.iter().flat_map(|f| f.decls.iter()).any(|(p, value)| {
                p == prop
                    && crate::js_ext_a::split_commas_outside_parens(value).into_iter().any(|layer| {
                        crate::checks::rules::find_shadow_color(layer)
                            .and_then(|info| info.color)
                            .is_some_and(|c| crate::color::color_to_hex(Some(&c)) == hex)
                    })
            })
        });
        if casts {
            names.push(name);
        }
    }
    if names.is_empty() {
        return false;
    }
    !dom.query_all(None, "*").unwrap_or_default().into_iter().any(|el| {
        let running = dom.style(el, "animationName");
        running != "none"
            && running.split(',').map(crate::js::trim).any(|n| names.iter().any(|k| k == n))
            && super::painted::unpainted_for(dom, el, super::painted::PaintGate::Box).is_none()
    })
}

/// One strip, one report. Rule blocks that name the same elements (a base
/// rule and a page builder's more specific copy), and the copy of a track
/// that loops with it (`text--clone`, animated by `...-clone` keyframes)
/// beside the original under one parent, are one marquee. A form whose
/// selector names no element stands as before.
fn marquee_page_form_stands(
    dom: &dyn Dom,
    item: &PatternItem,
    seen: &mut Vec<(Vec<ElId>, Vec<ElId>)>,
) -> bool {
    let Some(elements) = item.matches.as_ref().filter(|m| !m.is_empty()) else {
        return true;
    };
    // A marquee is content crawling past: words, logos, pictures. A loop that
    // moves nothing a visitor reads or looks at (a wave drawn as one SVG
    // path, a highlight sweeping across a pill) is an ornament in motion.
    // A loop declared on a pseudo-element moves that pseudo-element, not its
    // host: a `content: ""` gradient sweeping across a banner with text in
    // it (zcad.ai's `.home-announcement::before`, mypip.dev's
    // `.feature-asset-stack::after`) carries nothing, whatever the host
    // holds. A selector list that also names a host reads the hosts.
    // Each part of a list asks its own pseudo-element of its own hosts.
    let pseudos = item.selector.as_deref().map(selector_list_pseudos).unwrap_or_default();
    let carries = if !pseudos.is_empty() && pseudos.iter().all(Option::is_some) {
        match item.selector.as_deref().and_then(|s| pseudo_parts_carry_content(dom, s, elements)) {
            Some(carries) => carries,
            None => elements
                .iter()
                .any(|&el| pseudos.iter().flatten().any(|which| pseudo_carries_content(dom, el, which))),
        }
    } else {
        elements.iter().any(|&el| marquee_carries_content(dom, el))
    };
    if !carries {
        return false;
    }
    let root_like = |el: ElId| Some(el) == dom.body() || Some(el) == dom.document_element();
    let parents: Vec<ElId> = elements
        .iter()
        .filter_map(|&el| dom.parent(el))
        .filter(|&p| !root_like(p))
        .collect();
    let duplicate = seen.iter().any(|(seen_elements, seen_parents)| {
        elements.iter().any(|el| seen_elements.contains(el))
            || parents.iter().any(|p| seen_parents.contains(p))
    });
    if duplicate {
        return false;
    }
    seen.push((elements.clone(), parents));
    true
}

/// Whether an element a marquee animation moves carries anything to read or
/// look at: text, an image, video, canvas or frame, an SVG inside it (a logo
/// in a strip; the element being one bare SVG drawing is not content), a
/// `url()` background on it or under it, or generated content.
/// Whether `el` holds text a visitor sees: text outside the elements that
/// never paint theirs (an SVG's `title`, `desc` or `metadata`, a `style`
/// or `script`), which a decorative drawing carries for its label, and
/// outside boxes that render none (`display: none`, a `content-visibility:
/// hidden` box's contents, a transparent descendant). A `visibility:
/// hidden` box hides its own text; a child that sets `visible` again shows.
fn shows_text(dom: &dyn Dom, el: ElId) -> bool {
    shows_text_at(dom, el, true)
}

fn shows_text_at(dom: &dyn Dom, el: ElId, root: bool) -> bool {
    if matches!(tag_lower(dom, el).as_str(), "title" | "desc" | "metadata" | "style" | "script" | "template")
        || super::dom::renders_no_text(dom, el)
        || (!root && crate::js::parse_float(&dom.style(el, "opacity")) == 0.0)
    {
        return false;
    }
    let visible = !matches!(dom.style(el, "visibility").as_str(), "hidden" | "collapse");
    (visible && dom.direct_text_nodes(el).iter().any(|t| !crate::js::trim(t).is_empty()))
        || dom.children(el).into_iter().any(|k| shows_text_at(dom, k, false))
}

fn marquee_carries_content(dom: &dyn Dom, el: ElId) -> bool {
    const MEDIA: &str = "img, picture, video, canvas, iframe, object, embed, svg, image, use";
    const MEDIA_TAGS: [&str; 8] = ["img", "picture", "video", "canvas", "iframe", "object", "embed", "marquee"];
    if shows_text(dom, el) {
        return true;
    }
    if MEDIA_TAGS.contains(&tag_lower(dom, el).as_str()) {
        return true;
    }
    // Inside one bare SVG drawing, its `use` copies and nested `svg`
    // viewports are parts of the drawing (a wave tiled with `use`); only a
    // raster `image` in it is a picture.
    let media = if tag_lower(dom, el) == "svg" { "image" } else { MEDIA };
    if dom.query_all(Some(el), media).map_or(true, |m| !m.is_empty()) {
        return true;
    }
    let paints_image = |e: ElId| dom.style(e, "backgroundImage").contains("url(");
    if paints_image(el) || dom.query_all(Some(el), "*").unwrap_or_default().into_iter().any(paints_image) {
        return true;
    }
    ["::before", "::after"].iter().any(|which| pseudo_carries_content(dom, el, which))
}

/// For a selector list whose every part names a `::before` or `::after`,
/// whether any part's own pseudo-element carries content on that part's own
/// hosts (among `elements`). `None` where a part cannot be split off or
/// resolved, and the caller reads every pseudo-element on every host.
fn pseudo_parts_carry_content(dom: &dyn Dom, selector: &str, elements: &[ElId]) -> Option<bool> {
    let parts = crate::color::split_top_level_commas(selector);
    let mut any = false;
    for part in &parts {
        let which = (*selector_list_pseudos(part).first()?)?;
        let host = pseudo_element_host_selector(part)?;
        let hosts = selector_nodes_for_live_dom(dom, &host)?;
        any |= hosts
            .iter()
            .filter(|h| elements.contains(h))
            .any(|&h| pseudo_carries_content(dom, h, which));
    }
    Some(any)
}

/// Whether `el`'s `::before` or `::after` (`which`) generates something to
/// read or look at: a string that is not empty, an image (`content: url()`
/// is not empty either), or a `url()` background.
fn pseudo_carries_content(dom: &dyn Dom, el: ElId, which: &str) -> bool {
    dom.pseudo_style(el, which, "content").map_or(false, |c| {
        let c = crate::js::trim(&c).to_string();
        !(c.is_empty() || c == "none" || c == "normal" || c == "\"\"" || c == "''")
            || dom.pseudo_style(el, which, "backgroundImage").map_or(false, |b| b.contains("url("))
    })
}

/// The pseudo-element a stripe snippet names, `::before` or `::after`.
fn stripe_pseudo(detail: &str) -> Option<&'static str> {
    let head = detail.split(" — ").next().unwrap_or("");
    if head.ends_with(":before") {
        Some("::before")
    } else if head.ends_with(":after") {
        Some("::after")
    } else {
        None
    }
}

/// The stylesheet form of a pseudo-element stripe stands unless a host it
/// resolves to already carries the element form for the same pseudo-element:
/// that finding read the stripe off the rendered box and names the element,
/// and the two describe one stripe. An inset box-shadow stripe reads the same
/// way against the element form of an inset stripe.
fn side_tab_page_form_stands(groups: &[FindingGroup], item: &PatternItem) -> bool {
    const STRIPE: &str = "pseudo-element stripe";
    const INSET: &str = "inset box-shadow";
    let Some(hosts) = item.matches.as_ref().filter(|m| !m.is_empty()) else {
        return true;
    };
    if item.finding.detail.contains(INSET) {
        return !groups
            .iter()
            .filter(|g| hosts.contains(&g.el))
            .any(|g| g.findings.iter().any(|f| f.type_ == "side-tab" && f.detail.contains(INSET)));
    }
    if !item.finding.detail.contains(STRIPE) {
        return true;
    }
    let Some(pseudo) = stripe_pseudo(&item.finding.detail) else {
        return true;
    };
    !groups.iter().filter(|g| hosts.contains(&g.el)).any(|g| {
        g.findings.iter().any(|f| {
            f.type_ == "side-tab" && f.detail.contains(STRIPE) && stripe_pseudo(&f.detail) == Some(pseudo)
        })
    })
}

/// JS: index.mjs#serializeFindings(allFindings)
pub fn serialize_findings(dom: &dyn Dom, groups: &[FindingGroup]) -> serde_json::Value {
    use crate::registry::get_antipattern;
    use serde_json::{json, Map, Value};
    let body = dom.body();
    let root = dom.document_element();
    let mut out = Vec::with_capacity(groups.len());
    for g in groups {
        let el = g.el;
        let is_page_level = Some(el) == body || Some(el) == root;
        // JS `el.tagName?.toLowerCase() || 'unknown'`; a null body key has no
        // tagName.
        let tag_name = if el == 0 {
            "unknown".to_string()
        } else {
            let t = tag_lower(dom, el);
            if t.is_empty() {
                "unknown".to_string()
            } else {
                t
            }
        };
        let rect: Value = if el != 0 && !is_page_level {
            let r = dom.rect(el);
            json!({
                "x": r.x, "y": r.y, "width": r.width, "height": r.height,
                "top": r.top, "right": r.right, "bottom": r.bottom, "left": r.left,
            })
        } else {
            Value::Null
        };
        // Markup a known widget vendor owns keeps its findings, tagged with
        // the vendor so the report says where the fix lives.
        let vendor = if el != 0 && !is_page_level {
            crate::third_party::widget_vendor(dom, el)
        } else {
            None
        };
        let findings: Vec<Value> = g
            .findings
            .iter()
            .map(|f| {
                let ap = get_antipattern(&f.type_);
                let severity = match (&f.severity, ap) {
                    (Some(s), _) if !s.is_empty() => s.clone(),
                    (_, Some(ap)) => ap.severity.unwrap_or("warning").to_string(),
                    _ => "warning".to_string(),
                };
                let mut m = Map::new();
                m.insert("type".into(), Value::String(f.type_.clone()));
                m.insert(
                    "category".into(),
                    Value::String(ap.map(|a| a.category).unwrap_or("quality").to_string()),
                );
                // Per-finding promotions override the registry default, so
                // derive the advisory flag strictly from the effective
                // severity (#709).
                let advisory = severity == "advisory";
                m.insert("severity".into(), Value::String(severity));
                m.insert("advisory".into(), Value::Bool(advisory));
                m.insert(
                    "detail".into(),
                    Value::String(match vendor {
                        Some(v) => crate::third_party::tag_detail(&f.detail, v),
                        None => f.detail.clone(),
                    }),
                );
                m.insert(
                    "ignoreValue".into(),
                    Value::String(f.ignore_value.clone().unwrap_or_default()),
                );
                m.insert(
                    "name".into(),
                    Value::String(ap.map(|a| a.name.to_string()).unwrap_or_else(|| f.type_.clone())),
                );
                m.insert(
                    "description".into(),
                    Value::String(ap.map(|a| a.description).unwrap_or("").to_string()),
                );
                if let Some(v) = vendor {
                    m.insert("thirdParty".into(), Value::String(v.to_string()));
                }
                Value::Object(m)
            })
            .collect();
        let mut m = Map::new();
        m.insert(
            "selector".into(),
            Value::String(if el == 0 { "body".into() } else { generate_selector(dom, el) }),
        );
        m.insert("tagName".into(), Value::String(tag_name));
        m.insert("rect".into(), rect);
        m.insert("isPageLevel".into(), Value::Bool(is_page_level));
        m.insert("isHidden".into(), Value::Bool(if el == 0 { false } else { is_element_hidden(dom, el) }));
        m.insert("findings".into(), Value::Array(findings));
        out.push(Value::Object(m));
    }
    Value::Array(out)
}

// JS `/^(css|sc|emotion|jsx|module)-[\w-]{4,}$/i`, `/^_[\w-]{5,}$/`,
// `/^[a-z0-9]{6,}$/i` (JS `\w` is ASCII; the `i` flag folds ASCII only).
static HASHED_1: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
    regex::Regex::new(&format!(
        "^({}|{}|{}|{}|{})-[A-Za-z0-9_-]{{4,}}$",
        crate::js::ci("css"),
        crate::js::ci("sc"),
        crate::js::ci("emotion"),
        crate::js::ci("jsx"),
        crate::js::ci("module")
    ))
    .expect("HASHED_1")
});
static HASHED_2: once_cell::sync::Lazy<regex::Regex> =
    once_cell::sync::Lazy::new(|| regex::Regex::new(r"^_[A-Za-z0-9_-]{5,}$").expect("HASHED_2"));
static HASHED_3: once_cell::sync::Lazy<regex::Regex> =
    once_cell::sync::Lazy::new(|| regex::Regex::new(r"^[a-zA-Z0-9]{6,}$").expect("HASHED_3"));

/// JS: index.mjs#isLikelyHashedClass(c)
pub fn is_likely_hashed_class(c: &str) -> bool {
    if c.is_empty() {
        return true;
    }
    if HASHED_1.is_match(c) {
        return true;
    }
    if HASHED_2.is_match(c) {
        return true;
    }
    if HASHED_3.is_match(c) && c.bytes().any(|b| b.is_ascii_digit()) {
        return true;
    }
    false
}

/// JS `[...el.classList]`: the class attribute split on ASCII whitespace,
/// duplicates removed (DOMTokenList semantics), order preserved.
fn class_list(dom: &dyn Dom, el: ElId) -> Vec<String> {
    let cls = dom.attr(el, "class").unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    for tok in cls.split(|c: char| matches!(c, ' ' | '\t' | '\n' | '\x0C' | '\r')) {
        if tok.is_empty() || out.iter().any(|t| t == tok) {
            continue;
        }
        out.push(tok.to_string());
    }
    out
}

/// JS: index.mjs#buildSelectorSegment(el)
pub fn build_selector_segment(dom: &dyn Dom, el: ElId) -> String {
    let tag = tag_lower(dom, el);
    let mut sel = tag.clone();
    let classes: Vec<String> = class_list(dom, el)
        .into_iter()
        .filter(|c| !c.starts_with("impeccable-") && !is_likely_hashed_class(c))
        .take(2)
        .collect();
    if !classes.is_empty() {
        sel.push('.');
        sel.push_str(
            &classes
                .iter()
                .map(|c| dom.css_escape(c))
                .collect::<Vec<_>>()
                .join("."),
        );
    }
    // A top-level node of a shadow tree has no parent; its siblings are the
    // tree's other top-level nodes.
    let (matching, siblings) = if let Some(parent) = dom.parent(el) {
        (dom.query_all(Some(parent), &format!(":scope > {sel}")), dom.children(parent))
    } else if let Some(host) = dom.shadow_host(el) {
        let sibs = dom.shadow_children(host);
        let matching = sibs.iter().try_fold(Vec::new(), |mut v, &s| {
            if dom.matches(s, &sel)? {
                v.push(s);
            }
            Ok(v)
        });
        (matching, sibs)
    } else {
        return sel;
    };
    match matching {
        Ok(matching) => {
            if matching.len() > 1 {
                let tag_name = dom.tag_name(el);
                let same_type: Vec<ElId> = siblings.into_iter().filter(|c| dom.tag_name(*c) == tag_name).collect();
                let idx = same_type.iter().position(|c| *c == el).map(|i| i as i64).unwrap_or(-1) + 1;
                sel.push_str(&format!(":nth-of-type({idx})"));
            }
        }
        Err(_) => {
            let idx = siblings.iter().position(|c| *c == el).map(|i| i as i64).unwrap_or(-1) + 1;
            sel = format!("{tag}:nth-child({idx})");
        }
    }
    sel
}

/// JS: index.mjs#generateSelector(el). An element inside an open shadow tree
/// gets the selector through each host, `host >>> inner` (Playwright-style),
/// so a light-DOM twin is never picked in its place.
pub fn generate_selector(dom: &dyn Dom, el: ElId) -> String {
    if let Some(host) = super::dom::tree_host(dom, el) {
        let inner = selector_in_tree(dom, el, &|s| super::dom::query_shadow_root(dom, host, s));
        return format!("{} >>> {inner}", generate_selector(dom, host));
    }
    selector_in_tree(dom, el, &|s| dom.query_all(None, s))
}

/// The selector for `el` within its own tree; `query` lists what a selector
/// matches in that tree.
fn selector_in_tree(
    dom: &dyn Dom,
    el: ElId,
    query: &dyn Fn(&str) -> Result<Vec<ElId>, SelectorError>,
) -> String {
    let body = dom.body();
    let root = dom.document_element();
    if Some(el) == body {
        return "body".to_string();
    }
    if Some(el) == root {
        return "html".to_string();
    }
    let el_id = super::dom::safe_id(dom, el);
    if !el_id.is_empty() {
        return format!("#{}", dom.css_escape(&el_id));
    }
    let mut parts: Vec<String> = Vec::new();
    let mut current = Some(el);
    let mut depth = 0;
    const MAX_DEPTH: usize = 10;
    while let Some(cur) = current {
        if Some(cur) == body || Some(cur) == root || depth >= MAX_DEPTH {
            break;
        }
        parts.insert(0, build_selector_segment(dom, cur));
        // JS `current.id` (the raw property, truthy check). Where the
        // property is not a string (shadowed by a named control) the object
        // is truthy and CSS.escape stringifies it; that garbage-selector case
        // is exactly issue #407 for the anchor path and is left as the JS
        // does it: id_prop None means the getter returned an element, which
        // is truthy → escape("[object HTMLInputElement]").
        let cur_id = match dom.id_prop(cur) {
            Some(id) => id,
            None => "[object HTMLInputElement]".to_string(),
        };
        if !cur_id.is_empty() {
            parts[0] = format!("#{}", dom.css_escape(&cur_id));
            break;
        }
        let try_selector = parts.join(" > ");
        if let Ok(matches) = query(&try_selector) {
            if matches.len() == 1 && matches[0] == el {
                return try_selector;
            }
        }
        current = dom.parent(cur);
        depth += 1;
    }
    parts.join(" > ")
}

/// JS: index.mjs#isElementHidden(el)
pub fn is_element_hidden(dom: &dyn Dom, el: ElId) -> bool {
    if Some(el) == dom.body() || Some(el) == dom.document_element() {
        return false;
    }
    if let Some(v) = dom.check_visibility(el) {
        return !v;
    }
    dom.offset_width(el) == 0.0 && dom.offset_height(el) == 0.0
}

/// The `addVisualContrastResult` decision, split so the JS group map (keyed
/// by live Element) can stay a plain map: first resolve the target element
/// (`None` when the result is not a fail / has no finding / selector
/// unresolvable), then produce the finding to add given the element's
/// existing findings (`None` when a same-type finding exists or the scoped
/// ignore waives it).
pub fn visual_contrast_result_el(dom: &dyn Dom, result: &serde_json::Value) -> Option<ElId> {
    if result.get("status").and_then(|v| v.as_str()) != Some("fail") {
        return None;
    }
    if !result.get("finding").map_or(false, truthy) {
        return None;
    }
    let selector = result.get("selector")?;
    if !truthy(selector) {
        return None;
    }
    let sel = js_string_or_empty(selector);
    match super::dom::query_one_deep(dom, &sel) {
        Ok(Some(el)) => Some(el),
        _ => None,
    }
}

/// JS `a || b` over JSON values, stringified.
fn first_truthy_string(values: &[Option<&serde_json::Value>]) -> Option<String> {
    values
        .iter()
        .flatten()
        .find(|v| truthy(v))
        .map(|v| js_string_or_empty(v))
}

pub fn visual_contrast_result_finding(
    dom: &dyn Dom,
    el: ElId,
    existing: &[BrowserFinding],
    result: &serde_json::Value,
) -> Option<BrowserFinding> {
    let finding = result.get("finding")?;
    let finding_type = first_truthy_string(&[finding.get("type"), finding.get("id")])
        .unwrap_or_else(|| "low-contrast".to_string());
    if existing.iter().any(|f| f.type_ == finding_type) {
        return None;
    }
    let detail =
        first_truthy_string(&[finding.get("detail"), finding.get("snippet")]).unwrap_or_default();
    if scoped_ignore_active(dom, el, &finding_type) {
        return None;
    }
    let mut item = BrowserFinding::new(finding_type, detail);
    item.severity = finding
        .get("severity")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from);
    Some(item)
}

fn hits(v: Vec<crate::checks::rules::RuleHit>) -> Vec<BrowserFinding> {
    v.iter().map(BrowserFinding::from_hit).collect()
}

// ─── value-level suppression (JS: index.mjs#collectBrowserFindings tail) ────
//
// `disabledRules` waives whole rules; this applies the config's remaining
// `ignoreValues` entries, which the CLI filters through
// `isIgnoredFindingValue` (crates/detect config.rs), so a project waiver like
// `overused-font = "geist mono"` reaches the overlay and the extension too.

/// The six rules whose findings carry a matchable value; keep in step with
/// `extract_finding_ignore_value` in crates/detect. Everything else is
/// suppressed by rule or by file scope, both already resolved into
/// `disabledRules` before the scan message was sent.
const DIRECT_VALUE_RULES: &[&str] = &[
    "overused-font",
    "bounce-easing",
    "design-system-font",
    "design-system-color",
    "design-system-radius",
    "design-system-font-size",
];

static EDGE_QUOTE_RE: once_cell::sync::Lazy<regex::Regex> =
    once_cell::sync::Lazy::new(|| regex::Regex::new(r#"^["']|["']$"#).expect("EDGE_QUOTE_RE"));
static WS_RUN_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
    regex::Regex::new(&format!("[{}]+", crate::js::WS_CHARS)).expect("WS_RUN_RE")
});
static PRIMARY_FONT_RE: once_cell::sync::Lazy<regex::Regex> =
    once_cell::sync::Lazy::new(|| {
        regex::Regex::new(&format!(
            "(?i:Primary font):[{}]*([^()\n;]+)",
            crate::js::WS_CHARS
        ))
        .expect("PRIMARY_FONT_RE")
    });
static GOOGLE_LABEL_RE: once_cell::sync::Lazy<regex::Regex> =
    once_cell::sync::Lazy::new(|| {
        regex::Regex::new(&format!(
            "(?i:Google Fonts):[{}]*([^()\n;]+)",
            crate::js::WS_CHARS
        ))
        .expect("GOOGLE_LABEL_RE")
    });
static FAMILY_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
    regex::Regex::new(&format!(
        r#"(?i:font-family)[{ws}]*:[{ws}]*["']?([^'",;\n]+)"#,
        ws = crate::js::WS_CHARS
    ))
    .expect("FAMILY_RE")
});
static COLOR_HEX_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
    regex::Regex::new("^#([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$").expect("COLOR_HEX_RE")
});
static COLOR_RGB_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
    regex::Regex::new(r"^rgba?\(([\s\S]*)\)$").expect("COLOR_RGB_RE")
});
static COLOR_CHANNEL_RE: once_cell::sync::Lazy<regex::Regex> =
    once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"^(-?\d*\.?\d+)(%)?$").expect("COLOR_CHANNEL_RE")
    });

/// JS `_normValue`: trim, drop one edge quote at each end, `+` to space,
/// collapse whitespace runs, lowercase.
pub fn normalize_browser_ignore_value(value: &str) -> String {
    let t = crate::js::trim(value);
    let t = EDGE_QUOTE_RE.replace_all(t, "");
    let t = t.replace('+', " ");
    let t = WS_RUN_RE.replace_all(&t, " ");
    crate::js::to_lower_case(&t)
}

/// JS `_colorKey`: `design-system-color` compares by color value, not by
/// spelling, because the browser reports computed `rgb(...)` strings while
/// waivers are usually written as hex. Mirrors `colorIgnoreKey` in
/// crates/detect for the hex and `rgb()`/`rgba()` forms; hsl stays CLI-only,
/// as it was in the JS engine.
pub fn browser_color_ignore_key(value: &str) -> String {
    let text = crate::js::to_lower_case(crate::js::trim(value));
    if let Some(m) = COLOR_HEX_RE.captures(&text) {
        let digits = m.get(1).unwrap().as_str();
        let expanded: String = if digits.len() <= 4 {
            digits.chars().flat_map(|c| [c, c]).collect()
        } else {
            digits.to_string()
        };
        let bytes: Vec<u32> = expanded
            .as_bytes()
            .chunks(2)
            .map(|c| u32::from_str_radix(std::str::from_utf8(c).unwrap_or("0"), 16).unwrap_or(0))
            .collect();
        let a = bytes.get(3).copied().unwrap_or(255);
        return format!("{},{},{},{}", bytes[0], bytes[1], bytes[2], a);
    }
    let Some(m) = COLOR_RGB_RE.captures(&text) else {
        return String::new();
    };
    // JS: body.trim().replace(/\s*\/\s*/g, ' / '), then split on ',' with the
    // trailing `a / b` group re-split, or on whitespace when there is no comma.
    let body = crate::js::trim(m.get(1).unwrap().as_str()).to_string();
    let body = slash_spaced(&body);
    let parts: Vec<String> = if body.contains(',') {
        let mut parts: Vec<String> = body
            .split(',')
            .map(|p| crate::js::trim(p).to_string())
            .filter(|p| !p.is_empty())
            .collect();
        if let Some(last) = parts.last().cloned() {
            if last.contains('/') {
                parts.pop();
                parts.extend(
                    last.split('/')
                        .map(|p| crate::js::trim(p).to_string())
                        .filter(|p| !p.is_empty()),
                );
            }
        }
        parts
    } else {
        WS_RUN_RE
            .split(&body)
            .filter(|p| !p.is_empty() && *p != "/")
            .map(|p| p.to_string())
            .collect()
    };
    if parts.len() < 3 || parts.len() > 4 {
        return String::new();
    }
    let channel = |raw: &str, is_alpha: bool| -> Option<f64> {
        let m = COLOR_CHANNEL_RE.captures(crate::js::trim(raw))?;
        let mut v: f64 = m.get(1).unwrap().as_str().parse().ok()?;
        if m.get(2).is_some() {
            v = if is_alpha { v / 100.0 } else { v * 2.55 };
        }
        let max = if is_alpha { 1.0 } else { 255.0 };
        if !v.is_finite() || v < 0.0 || v > max {
            return None;
        }
        Some(if is_alpha { v } else { v.round() })
    };
    let (Some(r), Some(g), Some(b)) = (
        channel(&parts[0], false),
        channel(&parts[1], false),
        channel(&parts[2], false),
    ) else {
        return String::new();
    };
    let a = match parts.get(3) {
        None => 1.0,
        Some(p) => match channel(p, true) {
            Some(v) => v,
            None => return String::new(),
        },
    };
    format!(
        "{},{},{},{}",
        crate::js::number_to_string(r),
        crate::js::number_to_string(g),
        crate::js::number_to_string(b),
        crate::js::number_to_string((a * 255.0).round())
    )
}

/// JS `.replace(/\s*\/\s*/g, ' / ')`.
fn slash_spaced(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let is_ws = |c: char| c.is_whitespace() || c == '\u{feff}';
    let mut i = 0;
    while i < chars.len() {
        let start = i;
        while i < chars.len() && is_ws(chars[i]) {
            i += 1;
        }
        if i < chars.len() && chars[i] == '/' {
            i += 1;
            while i < chars.len() && is_ws(chars[i]) {
                i += 1;
            }
            out.push_str(" / ");
            continue;
        }
        i = start;
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// JS `_findingValue`: the value a finding of a value-scoped rule offers to a
/// waiver, or empty when it offers none.
fn browser_finding_ignore_value(f: &BrowserFinding) -> String {
    if !DIRECT_VALUE_RULES.contains(&f.type_.as_str()) {
        return String::new();
    }
    if let Some(direct) = f.ignore_value.as_deref().filter(|s| !s.is_empty()) {
        return normalize_browser_ignore_value(direct);
    }
    // The CLI routes bounce-easing through extractMotionIgnoreValue and never
    // the font regexes; without a direct ignoreValue there is no value to
    // match, so do not invent one from unrelated CSS text.
    if f.type_ == "bounce-easing" {
        return String::new();
    }
    // The design-system checks set `ignoreValue` on their findings; the detail
    // fallback catches overused-font, whose value lives in its sentence.
    for re in [&*PRIMARY_FONT_RE, &*GOOGLE_LABEL_RE, &*FAMILY_RE] {
        if let Some(m) = re.captures(&f.detail) {
            return normalize_browser_ignore_value(m.get(1).unwrap().as_str());
        }
    }
    String::new()
}

/// JS `_valueIgnored`.
fn browser_value_ignored(f: &BrowserFinding, entries: &[(String, String)]) -> bool {
    let value = browser_finding_ignore_value(f);
    if value.is_empty() {
        return false;
    }
    entries.iter().any(|(rule, entry_value)| {
        rule == &f.type_
            && (entry_value == &value
                || (f.type_ == "design-system-color" && {
                    let key = browser_color_ignore_key(entry_value);
                    !key.is_empty() && key == browser_color_ignore_key(&value)
                }))
    })
}

/// The elements the element-level scan visits. `document.body` and the
/// document element hold the page rather than any component in it, and the
/// overlay, live-mode and host-extension subtrees are not the page's own
/// markup. Nothing outside this set can ever produce a finding, so a check
/// that hands a finding to an ancestor has to ask this first.
pub fn element_is_scanned(dom: &dyn Dom, el: ElId) -> bool {
    if Some(el) == dom.body() || Some(el) == dom.document_element() {
        return false;
    }
    if super::dom::closest_or_none(
        dom,
        el,
        ".impeccable-overlay, .impeccable-label, .impeccable-banner, .impeccable-tooltip",
    )
    .is_some()
    {
        return false;
    }
    let el_id = super::dom::safe_id(dom, el);
    if el_id.starts_with("claude-") || el_id.starts_with("cic-") {
        return false;
    }
    super::dom::closest_or_none(dom, el, "[id^=\"impeccable-live-\"]").is_none()
}

/// Drops the [`super::hidden_mockup::DROP_RULES`] findings of an element
/// inside a declared mockup, and reports them as advisory inside a box
/// labelled as a screenshot or illustration.
fn apply_mockup_signals(mockups: &super::hidden_mockup::HiddenMockups<'_>, groups: &mut Vec<FindingGroup>) {
    use super::hidden_mockup::{MockupSignal, DROP_RULES};
    if mockups.is_empty() {
        return;
    }
    for g in groups.iter_mut() {
        if !g.findings.iter().any(|f| DROP_RULES.contains(&f.type_.as_str())) {
            continue;
        }
        match mockups.signal(g.el) {
            Some(MockupSignal::Declared) => {
                g.findings.retain(|f| !DROP_RULES.contains(&f.type_.as_str()));
            }
            Some(MockupSignal::Labelled) => {
                for f in g.findings.iter_mut().filter(|f| DROP_RULES.contains(&f.type_.as_str())) {
                    f.severity = Some(crate::checks::rules::ADVISORY_SEVERITY.to_string());
                }
            }
            None => {}
        }
    }
    groups.retain(|g| !g.findings.is_empty());
}

/// JS: index.mjs#collectBrowserFindings()
pub fn collect_browser_findings(dom: &dyn Dom, config: &BrowserConfig) -> CollectResult {
    use super::element_checks as ec;
    use super::page_checks as pc;
    use super::quality as q;
    use super::text_collectors as tc;

    // A page matched by detector.ignoreFiles is waived wholesale: every scan
    // stage answers empty so the badge and toast read zero. Mirrors
    // shouldIgnoreDetectionFile in cli/lib/impeccable-config.mjs; the live
    // overlay resolves the globs per page (live-browser-ignores.js) and
    // forwards the verdict as config.skipScan. JS: index.mjs#skipScanActive().
    if config.extension_mode && config.skip_scan {
        return CollectResult { groups: Vec::new(), page_level: Vec::new(), collapsed: Vec::new() };
    }

    let mut groups: Vec<FindingGroup> = Vec::new();
    let mut page_level: Vec<BrowserFinding> = Vec::new();
    let disabled: Vec<String> = if config.extension_mode {
        config.disabled_rules.clone()
    } else {
        Vec::new()
    };
    let rule_ok = |id: &str| disabled.is_empty() || !disabled.iter().any(|d| d == id);
    let design_system = browser_design_system_config(config);
    let mut design_seen = DesignSeen {
        unfold_repeats: config.unfold_repeats,
        ..DesignSeen::default()
    };
    // One page, one set of already-reported SAFE_TAGS text colours (unless unfolded).
    let mut color_seen = if config.unfold_repeats {
        crate::checks::rules::SafeTagTextSeen::unfolded()
    } else {
        crate::checks::rules::SafeTagTextSeen::default()
    };
    let mut vanishing_ink_candidates: std::collections::HashSet<ElId> = std::collections::HashSet::new();
    let low_contrast_reported = !config.unreported_rules.iter().any(|r| r == "low-contrast");
    // The AI palette is read over the whole page: neon ink on a near-black
    // ground waits here until a second tell hue turns up somewhere, so one
    // deliberate accent stays an accent (REN-405).
    let mut palette_tells: Vec<ec::TellHue> = Vec::new();
    // Category colour systems: a violet or cyan that is one of six or more
    // hues its role carries codes a category and is not the palette (r5-p28).
    let category_hues = CategoryHues::default();
    let mut palette_ink: Vec<(ElId, BrowserFinding)> = Vec::new();
    let body = dom.body();
    // JS `document.body` may be null on a bare document; every
    // `addBrowserFindings(groupMap, document.body, ...)` then keys on null.
    // Elements never equal null, so the page-level groups collapse under
    // handle 0 the same way they collapse under null.
    let body_key = body.unwrap_or(0);

    let glow_text = ec::GlowTextRects::default();
    let pretty_wrap = super::line_breaks::TextWrapRules::default();
    // Product mockups the page declares are not content (decision 1 of round
    // 13), and boxes labelled as a screenshot report as advisory (r13-t5).
    let mockups = super::hidden_mockup::HiddenMockups::scan(dom);
    let all_elements = super::dom::elements_deep(dom);
    for &el in &all_elements {
        if !element_is_scanned(dom, el) {
            continue;
        }

        let mut findings: Vec<BrowserFinding> = Vec::new();
        findings.extend(hits(ec::check_element_borders_dom(dom, el)));
        findings.extend(hits(ec::check_element_pseudo_stripe_dom(dom, el)));
        findings.extend(hits(ec::check_element_inset_stripe_dom(dom, el)));
        findings.extend(hits(ec::check_element_stripe_child_dom(dom, el)));
        findings.extend(hits(ec::check_element_colors_dom_in(dom, el, &mut color_seen, Some(&mockups))));
        findings.extend(hits(ec::check_element_motion_dom(dom, el)));
        findings.extend(hits(ec::check_element_glow_dom(dom, el)));
        findings.extend(hits(ec::check_element_hard_offset_shadow_dom(dom, el)));
        let mut palette = ec::check_element_ai_palette_dom(dom, el, design_system.as_ref());
        // A category colour neither reports nor votes. Its gradient hit is
        // withdrawn with the class forms below; the tell and the held ink
        // are withdrawn here. The reading lists the gradient's tell first.
        if !palette.tells.is_empty() {
            let has_fill = !palette.hits.is_empty();
            let fill_is_category =
                has_fill && category_hues.is_category_colour(dom, el, PaletteRole::Fill);
            let ink_is_category = palette.ink.is_some()
                && category_hues.is_category_colour(dom, el, PaletteRole::Ink);
            let mut index = 0;
            palette.tells.retain(|_| {
                let is_fill_tell = has_fill && index == 0;
                index += 1;
                if is_fill_tell { !fill_is_category } else { !ink_is_category }
            });
            if ink_is_category {
                palette.ink = None;
            }
        }
        // The palette is a rule about what is painted: an element that is not
        // painted at capture neither reports nor votes. Its gradient hits go
        // through `retain_painted` below with the rest; the held ink and the
        // tells are gated here by the same predicate.
        let palette_painted = (!palette.tells.is_empty() || palette.ink.is_some())
            && super::painted::unpainted_for(dom, el, super::painted::PaintGate::Box).is_none();
        // An ignored subtree gets no vote in the page-wide reading. A cyan
        // tell inside `data-impeccable-ignore="ai-color-palette"` would
        // otherwise open the two-hue gate and charge neon ink somewhere else
        // on the page that nobody waived: ignored content changing the
        // result for content that was not ignored.
        if palette_painted && !scoped_ignore_active(dom, el, "ai-color-palette") {
            palette_tells.extend(palette.tells.iter().copied());
        }
        if palette_painted {
            if let Some(ink) = palette.ink {
                palette_ink.push((el, BrowserFinding::new(ink.id, ink.snippet)));
            }
        }
        findings.extend(hits(palette.hits));
        findings.extend(hits(ec::check_element_radial_spotlight_dom_with(
            dom,
            el,
            &glow_text,
        )));
        findings.extend(hits(ec::check_element_icon_tile_dom(dom, el)));
        findings.extend(hits(ec::check_element_italic_serif_dom(dom, el)));
        findings.extend(hits(q::check_element_quality_dom(dom, el, config)));
        findings.extend(hits(super::line_breaks::check_element_line_breaks_dom_with(dom, el, &pretty_wrap)));
        findings.extend(hits(ec::check_element_oversized_h1_dom(dom, el)));
        findings.extend(hits(ec::check_element_clipped_overflow_dom(dom, el)));
        findings.extend(hits(ec::check_element_gpt_border_shadow_dom(dom, el)));
        findings.extend(hits(ec::check_element_text_overflow_dom(dom, el)));
        findings.extend(ec::check_element_blinking_cursor_dom(dom, el));
        findings.extend(check_element_design_system_dom(
            dom,
            el,
            design_system.as_ref(),
            &mut design_seen,
        ));
        // Text and raster measurements score what a visitor sees, so an
        // element that is not painted at capture (a collapsed submenu, a
        // scroller cell past its edge, a crossfade layer) has nothing for
        // them to score.
        super::painted::retain_painted(dom, el, &mut findings);
        drop_covered_class_forms(&mut findings);
        findings.retain(|f| {
            palette_finding_role(f)
                .is_none_or(|role| !category_hues.is_category_colour(dom, el, role))
        });
        // Rule-pack element rules run last, so the built-in findings for this
        // element keep their order and their position in the group.
        if let Some(pack) = config.rule_pack {
            findings.extend(pack.check_element_dom(dom, el));
        }
        let findings: Vec<BrowserFinding> =
            findings.into_iter().filter(|f| rule_ok(&f.type_)).collect();
        // Only a low-contrast finding the element keeps speaks for its size
        // findings: one the configuration turned off is gone by now, one the
        // host removes after the scan (the CLI's `ignoreRules` or `--scope`)
        // or an inline ignore drops is not counted, and a verdict handed to
        // the pixel pass may be replaced there. The drop waits until the colour
        // claims settle below, where a later copy can withdraw this one.
        if low_contrast_reported
            && !scoped_ignore_active(dom, el, "low-contrast")
            && super::visual::routed_reason(dom, el).is_none()
        {
            vanishing_ink_candidates.insert(el);
        }
        add_browser_findings(dom, &mut groups, el, findings);

        // Hero eyebrow: highlight the previous sibling instead.
        let eyebrow: Vec<BrowserFinding> =
            hits(ec::check_element_hero_eyebrow_dom_with_url(dom, el, config.page_url.as_deref()))
                .into_iter()
                .filter(|f| rule_ok(&f.type_))
                .collect();
        if !eyebrow.is_empty() {
            if let Some(target) = ec::hero_eyebrow_target_dom(dom, el) {
                add_browser_findings(dom, &mut groups, target, eyebrow);
            }
        }
    }
    // A colour pair first claimed by a copy cut by the page's edge goes to the
    // copy wholly on screen that wore it later; the partial copy's report is
    // withdrawn where it was grouped.
    for (owner, snippet) in color_seen.take_superseded() {
        let Ok(owner) = ElId::try_from(owner) else { continue };
        if let Some(g) = groups.iter_mut().find(|g| g.el == owner) {
            g.findings
                .retain(|f| !(f.type_ == "low-contrast" && f.detail == snippet));
        }
    }
    // The copies the dedupe dropped, counted below for the element whose
    // report speaks for them. A copy counts where a reader sees it wearing
    // the pair: painted at capture, not waived inline, and not inside a
    // mockup the page declares.
    let mut pair_copies: Vec<(ElId, ElId)> = Vec::new();
    for (owner, copy) in color_seen.take_copies() {
        let (Ok(owner), Ok(copy)) = (ElId::try_from(owner), ElId::try_from(copy)) else { continue };
        // A copy counts only on the owner's side of the pair's other
        // boundaries: a copy the pixels read never adds to a verdict they
        // do not, and a vendor's copy never adds to the page's own.
        if pair_copies.contains(&(owner, copy))
            || scoped_ignore_active(dom, copy, "low-contrast")
            || mockups.declared(copy)
            || super::painted::unpainted_for(dom, copy, super::painted::PaintGate::Text).is_some()
            || super::visual::routed_reason(dom, copy).is_some() != super::visual::routed_reason(dom, owner).is_some()
            || crate::third_party::widget_vendor(dom, copy) != crate::third_party::widget_vendor(dom, owner)
        {
            continue;
        }
        pair_copies.push((owner, copy));
    }
    // With the colour claims settled, a low-contrast finding still on an
    // element speaks for its size findings.
    for g in groups.iter_mut().filter(|g| vanishing_ink_candidates.contains(&g.el)) {
        drop_size_findings_on_vanishing_ink(&mut g.findings);
    }
    drop_brand_hue_headings(dom, &mut groups);
    groups.retain(|g| !g.findings.is_empty());

    // Two different tell hues on one page is the palette; one is an accent.
    if palette_tells.iter().any(|t| *t == ec::TellHue::Cyan)
        && palette_tells.iter().any(|t| *t == ec::TellHue::Purple)
    {
        for (el, finding) in palette_ink {
            if rule_ok(&finding.type_) {
                add_browser_findings(dom, &mut groups, el, vec![finding]);
            }
        }
    }

    let page_pass = |groups: &mut Vec<FindingGroup>, page_level: &mut Vec<BrowserFinding>, list: Vec<BrowserFinding>| {
        let list: Vec<BrowserFinding> = list.into_iter().filter(|f| rule_ok(&f.type_)).collect();
        if !list.is_empty() {
            page_level.extend(list.iter().cloned());
            add_browser_findings(dom, groups, body_key, list);
        }
    };

    let el_pass = |groups: &mut Vec<FindingGroup>, list: Vec<super::ElFinding>| {
        for f in list {
            if !rule_ok(&f.finding.type_) {
                continue;
            }
            let target = f.el.unwrap_or(body_key);
            // A check's own severity (an inner card in a mockup) rides along.
            let mut item = BrowserFinding::new(f.finding.type_.clone(), f.finding.detail.clone());
            item.severity = f.finding.severity.clone();
            add_browser_findings(dom, groups, target, vec![item]);
        }
    };

    page_pass(
        &mut groups,
        &mut page_level,
        check_browser_design_system_sources(dom, design_system.as_ref(), &mut design_seen),
    );
    page_pass(&mut groups, &mut page_level, pc::check_typography(dom));
    el_pass(
        &mut groups,
        tc::check_kicker_above_heading_dom_with_url(dom, design_system.as_ref(), config.page_url.as_deref()),
    );
    page_pass(&mut groups, &mut page_level, hits(tc::check_numbered_section_labels_dom(dom)));
    page_pass(&mut groups, &mut page_level, hits(tc::check_repeated_container_text_dom(dom)));
    page_pass(&mut groups, &mut page_level, hits(tc::check_em_dash_overuse_dom(dom)));

    el_pass(&mut groups, pc::check_layout(dom));
    el_pass(&mut groups, pc::check_heading_rhythm_dom(dom));
    el_pass(&mut groups, pc::check_edge_flush_cards_dom(dom));
    el_pass(&mut groups, pc::check_text_occlusion_dom(dom));
    el_pass(&mut groups, pc::check_first_viewport_column_overflow_dom(dom));

    page_pass(&mut groups, &mut page_level, q::check_page_quality_dom_in(dom, Some(&mockups)));
    page_pass(&mut groups, &mut page_level, q::check_page_overflow_dom(dom));
    page_pass(&mut groups, &mut page_level, hits(pc::check_cream_palette(dom)));
    // The stylesheet-text forms go last among the built-in passes because
    // they defer to what the element forms above have already read.
    // A dark root settles the scan's "dark page". A light or unread root
    // leaves the candidates to the stylesheet as before, and each claim is
    // then decided against the surfaces its elements sit on.
    let root_dark = painted_root_is_dark(dom);
    let pattern_context = crate::checks::html_patterns::PatternContext {
        dark_page: root_dark.filter(|dark| *dark),
    };
    let (pattern_items, pattern_style_text) = html_pattern_items(dom, &pattern_context);
    let page_forms =
        reconcile_page_level_forms(dom, &groups, pattern_items, &pattern_style_text, root_dark);
    page_pass(&mut groups, &mut page_level, page_forms);

    // The rules that score a mockup's text and boxes as the page's content
    // report nothing inside a mockup the page declares, and advisory inside
    // a box labelled as a screenshot.
    apply_mockup_signals(&mockups, &mut groups);

    // Rule-pack page rules run after every built-in page pass, through the
    // same attribution as the built-in checks that name their own element.
    if let Some(pack) = config.rule_pack {
        el_pass(&mut groups, pack.check_page_dom(dom));
    }

    // Value-level suppression runs last, over everything the passes produced,
    // so a project waiver covers a rule pack's findings the same way it covers
    // the built-in ones. JS: index.mjs#collectBrowserFindings() tail.
    let disabled_values: Vec<(String, String)> = if config.extension_mode {
        config
            .disabled_values
            .iter()
            .map(|e| {
                (
                    crate::js::to_lower_case(crate::js::trim(&e.rule)),
                    normalize_browser_ignore_value(&e.value),
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    if !disabled_values.is_empty() {
        for group in groups.iter_mut() {
            group.findings.retain(|f| !browser_value_ignored(f, &disabled_values));
        }
        groups.retain(|g| !g.findings.is_empty());
        page_level.retain(|f| !browser_value_ignored(f, &disabled_values));
    }

    // Once every waiver has spoken, one report per colour pair and one per
    // outer panel, each counting the rest (taste calls r14-t2, r14-t5), unless
    // the caller requested unfolded per-element findings.
    let collapsed = if config.unfold_repeats {
        Vec::new()
    } else {
        count_repeats(dom, &mut groups, &pair_copies, &all_elements)
    };

    CollectResult { groups, page_level, collapsed }
}

/// One `low-contrast` finding per colour pair, and one `nested-cards`
/// finding per outer panel, each saying how many more elements it speaks
/// for (taste calls r14-t2 and r14-t5). Returns the elements whose
/// `low-contrast` verdict is now counted by another finding.
///
/// A `low-contrast` pair is the finding's text (ratio, bar, ink, ground),
/// its severity, whether the element pass hands the text to the pixels
/// ([`super::visual::routed_reason`]), and the widget vendor whose markup
/// holds it: a verdict the pixels may replace never speaks for one they do
/// not read, and a vendor's copy never speaks for the page's own. The first
/// element in document order reports, unless its text holds fewer than
/// [`WORD_LETTERS`] letters (an icon glyph, a digit) and a copy in the pair
/// holds a word: then the first such copy reports, so the crop shows text
/// a reader reads (jaksa.me's share pair reported on an `𝕏` button).
/// `pair_copies` adds the copies the SAFE_TAGS dedupe dropped before they
/// reached a group, to the element that claimed their pair.
///
/// A `nested-cards` panel is the inner card's nearest card-like ancestor,
/// the box `check_layout` found it in, with the severity: the first inner
/// card in document order reports.
///
/// Runs after every waiver, so an inline ignore or a declared mockup on the
/// first copy never silences the rest.
fn count_repeats(
    dom: &dyn Dom,
    groups: &mut Vec<FindingGroup>,
    pair_copies: &[(ElId, ElId)],
    all_elements: &[ElId],
) -> Vec<ElId> {
    use std::collections::{HashMap, HashSet};
    let mut order: Option<HashMap<ElId, usize>> = None;
    let mut position = |el: ElId| -> usize {
        let map = order.get_or_insert_with(|| {
            all_elements.iter().enumerate().map(|(i, e)| (*e, i)).collect()
        });
        map.get(&el).copied().unwrap_or(usize::MAX)
    };

    // (group index, finding index, key) for every finding the pass counts.
    let mut pair_members: Vec<(usize, usize, (String, Option<String>, bool, Option<&'static str>))> = Vec::new();
    let mut panel_members: Vec<(usize, usize, (Option<ElId>, Option<String>))> = Vec::new();
    for (gi, g) in groups.iter().enumerate() {
        let mut routed: Option<bool> = None;
        let mut vendor: Option<Option<&'static str>> = None;
        let mut outer: Option<Option<ElId>> = None;
        for (fi, f) in g.findings.iter().enumerate() {
            if f.type_ == "low-contrast" {
                let routed = *routed.get_or_insert_with(|| super::visual::routed_reason(dom, g.el).is_some());
                let vendor = *vendor.get_or_insert_with(|| crate::third_party::widget_vendor(dom, g.el));
                pair_members.push((gi, fi, (f.detail.clone(), f.severity.clone(), routed, vendor)));
            } else if f.type_ == "nested-cards" {
                let outer = *outer.get_or_insert_with(|| outer_card(dom, g.el));
                panel_members.push((gi, fi, (outer, f.severity.clone())));
            }
        }
    }

    // The copies the SAFE_TAGS dedupe dropped, per element that claimed
    // them; counted once, on that element's first low-contrast finding.
    let mut copies_of: HashMap<ElId, Vec<ElId>> = HashMap::new();
    for (owner, copy) in pair_copies {
        copies_of.entry(*owner).or_default().push(*copy);
    }
    let mut first_pair_finding: HashMap<usize, usize> = HashMap::new();
    for (gi, fi, _) in &pair_members {
        first_pair_finding.entry(*gi).or_insert(*fi);
    }

    let mut collapsed: Vec<ElId> = pair_copies.iter().map(|(_, c)| *c).collect();
    let mut drop: HashSet<(usize, usize)> = HashSet::new();
    let mut rename: Vec<(usize, usize, usize)> = Vec::new();
    // A reporting finding handed to a copy the dedupe dropped: (group,
    // finding, copy).
    let mut moves: Vec<(usize, usize, ElId)> = Vec::new();

    // Low-contrast: group by key, the first in document order reports.
    let mut by_pair: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut pair_index: HashMap<&(String, Option<String>, bool, Option<&'static str>), usize> = HashMap::new();
    for (gi, fi, key) in &pair_members {
        let i = *pair_index.entry(key).or_insert_with(|| {
            by_pair.push(Vec::new());
            by_pair.len() - 1
        });
        by_pair[i].push((*gi, *fi));
    }
    for mut members in by_pair {
        if members.len() > 1 {
            members.sort_by_key(|(gi, fi)| (position(groups[*gi].el), *gi, *fi));
        }
        let mut more = members.len() - 1;
        let mut member_copies: Vec<ElId> = Vec::new();
        for (gi, fi) in &members {
            if first_pair_finding.get(gi) == Some(fi) {
                if let Some(cs) = copies_of.get(&groups[*gi].el) {
                    more += cs.len();
                    member_copies.extend(cs.iter().copied());
                }
            }
        }
        let mut rep = members[0];
        let mut moved_to: Option<ElId> = None;
        if word_letters(dom, groups[rep.0].el) < WORD_LETTERS {
            // A member or a copy wholly on screen whose text holds a word,
            // the first in document order.
            let mut best: Option<(usize, Result<(usize, usize), ElId>)> = None;
            for m in members.iter().skip(1) {
                let el = groups[m.0].el;
                if word_letters(dom, el) >= WORD_LETTERS {
                    let p = position(el);
                    if best.as_ref().is_none_or(|(bp, _)| p < *bp) {
                        best = Some((p, Ok(*m)));
                    }
                }
            }
            for &c in &member_copies {
                if word_letters(dom, c) >= WORD_LETTERS
                    && super::element_checks::wholly_within_page_width(dom, &dom.rect(c))
                {
                    let p = position(c);
                    if best.as_ref().is_none_or(|(bp, _)| p < *bp) {
                        best = Some((p, Err(c)));
                    }
                }
            }
            match best {
                Some((_, Ok(m))) => rep = m,
                Some((_, Err(c))) => moved_to = Some(c),
                None => {}
            }
        }
        for m in &members {
            if *m != rep {
                drop.insert(*m);
                collapsed.push(groups[m.0].el);
            }
        }
        rename.push((rep.0, rep.1, more));
        if let Some(c) = moved_to {
            moves.push((rep.0, rep.1, c));
            collapsed.retain(|e| *e != c);
            collapsed.push(groups[rep.0].el);
        }
    }

    // Nested cards: group by outer panel and severity.
    // An inner card with no panel found (none should reach here) stands alone.
    let mut by_panel: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut panel_index: HashMap<&(Option<ElId>, Option<String>), usize> = HashMap::new();
    for (gi, fi, key) in &panel_members {
        if key.0.is_none() {
            by_panel.push(vec![(*gi, *fi)]);
            continue;
        }
        let i = *panel_index.entry(key).or_insert_with(|| {
            by_panel.push(Vec::new());
            by_panel.len() - 1
        });
        by_panel[i].push((*gi, *fi));
    }
    for mut members in by_panel {
        if members.len() > 1 {
            members.sort_by_key(|(gi, fi)| (position(groups[*gi].el), *gi, *fi));
        }
        let (rep_g, rep_f) = members[0];
        rename.push((rep_g, rep_f, members.len() - 1));
        drop.extend(members.into_iter().skip(1));
    }

    if rename.iter().all(|(_, _, more)| *more == 0) && drop.is_empty() && moves.is_empty() {
        return collapsed;
    }
    for (gi, fi, more) in rename {
        let f = &mut groups[gi].findings[fi];
        f.detail = crate::checks::rules::with_more_count(&f.detail, more);
    }
    // A finding handed to a copy leaves its element and joins the copy's
    // group, or a new group in the place the element's group held.
    let mut moved: HashMap<usize, Vec<(ElId, BrowserFinding)>> = HashMap::new();
    for (gi, fi, copy) in moves {
        let f = groups[gi].findings[fi].clone();
        drop.insert((gi, fi));
        moved.entry(gi).or_default().push((copy, f));
    }
    let old = std::mem::take(groups);
    // A copy that already holds a group anywhere takes the finding there, so
    // one element never ends up with two groups.
    let grouped: HashSet<ElId> = old.iter().map(|g| g.el).collect();
    let targets: HashSet<ElId> = moved.values().flatten().map(|(c, _)| *c).collect();
    let mut joins: Vec<(ElId, BrowserFinding)> = Vec::new();
    for (gi, g) in old.into_iter().enumerate() {
        let el = g.el;
        let findings: Vec<BrowserFinding> = g
            .findings
            .into_iter()
            .enumerate()
            .filter(|(fi, _)| !drop.contains(&(gi, *fi)))
            .map(|(_, f)| f)
            .collect();
        if !findings.is_empty() || targets.contains(&el) {
            groups.push(FindingGroup { el, findings });
        }
        for (copy, f) in moved.remove(&gi).unwrap_or_default() {
            joins.push((copy, f));
            if !grouped.contains(&copy) && !groups.iter().any(|g| g.el == copy) {
                groups.push(FindingGroup { el: copy, findings: Vec::new() });
            }
        }
    }
    for (copy, f) in joins {
        if let Some(g) = groups.iter_mut().find(|g| g.el == copy) {
            g.findings.push(f);
        }
    }
    groups.retain(|g| !g.findings.is_empty());
    collapsed
}

/// The letters a reporting element needs before it reads as a word rather
/// than a mark ([`count_repeats`]).
const WORD_LETTERS: usize = 3;

/// The letters in an element's text, leaving out the mathematical
/// alphanumerics (`𝕏`) that brand marks are set in.
fn word_letters(dom: &dyn Dom, el: ElId) -> usize {
    dom.text_content(el)
        .chars()
        .filter(|c| c.is_alphabetic() && !('\u{1D400}'..='\u{1D7FF}').contains(c))
        .take(WORD_LETTERS)
        .count()
}

/// The panel an inner card sits in for `nested-cards`: its nearest
/// card-like ancestor that is not the page's own frame, the test
/// `check_layout` walks with.
fn outer_card(dom: &dyn Dom, el: ElId) -> Option<ElId> {
    let mut parent = dom.parent(el);
    let mut steps = 0;
    while let Some(p) = parent {
        if super::page_checks::is_card_like_dom(dom, p) && !super::page_checks::is_page_frame(dom, p) {
            return Some(p);
        }
        steps += 1;
        if steps > 10_000 {
            return None;
        }
        parent = dom.parent(p);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::fake_dom::FakeDom;
    use serde_json::json;

    /// review of #941: the overlay's, live mode's and an extension's chrome
    /// is not the page, so its violet does not count as the page's paint.
    #[test]
    fn stock_violet_is_read_off_the_page_not_its_chrome() {
        let mut d = FakeDom::new();
        let (_html, body) = d.with_page();
        let badge = d.add(Some(body), "div");
        d.set_rect(badge, 0.0, 0.0, 120.0, 32.0);
        d.set_styles(badge, &[("backgroundColor", "rgb(124, 58, 237)")]);
        d.add_selector(badge, ".impeccable-overlay");
        assert!(!page_paints_stock_violet(&d), "overlay chrome");
        d.el_mut(badge).selectors.clear();
        d.set_attr(badge, "id", "claude-agent-glow");
        assert!(!page_paints_stock_violet(&d), "an extension's node");
        d.set_attr(badge, "id", "pricing-badge");
        assert!(page_paints_stock_violet(&d), "the page's own badge");
        // The body is the page.
        d.set_attr(badge, "id", "claude-agent-glow");
        d.set_rect(body, 0.0, 0.0, 1280.0, 800.0);
        d.set_styles(body, &[("backgroundColor", "rgb(124, 58, 237)")]);
        assert!(page_paints_stock_violet(&d), "a violet body");
    }

    /// The style-text side bar scan runs in the browser too: a bar reports
    /// only on a rounded element, at any width.
    #[test]
    fn style_text_side_bars_read_the_elements_they_paint() {
        let mut d = FakeDom::new();
        let (_html, body) = d.with_page();
        for (selector, radius) in [
            (".sq", "0px"),
            (".rd", "12px"),
            (".sh", "0px"),
            (".rs", "12px"),
            (".h1", "0px"),
            (".h2", "6px"),
        ] {
            let el = d.add(Some(body), "div");
            d.add_selector(el, selector);
            d.add_selector(el, &format!("{selector}[aria-pressed=true]"));
            d.set_rect(el, 0.0, 0.0, 300.0, 120.0);
            d.set_styles(el, &[("borderRadius", radius)]);
        }
        d.html_for_patterns = "<html><head><style>\
.sq::before{position:absolute;width:4px;left:0;top:0;bottom:0;background:#3b82f6}\
.rd::before{position:absolute;width:5px;left:0;top:0;bottom:0;background:#3b82f6}\
.sh{box-shadow:inset 6px 0 0 #6366f1}\
.rs{box-shadow:inset 7px 0 0 #6366f1}\
.h1:hover{box-shadow:inset 1px 0 0 #ddd}\
.h2[aria-pressed=true]{box-shadow:inset 1px 0 0 var(--text)}\
</style></head><body><div class=\"sq\"></div><div class=\"rd\"></div><div class=\"sh\"></div><div class=\"rs\"></div><div class=\"h1\"></div><div class=\"h2\"></div></body></html>"
            .to_string();
        let mut details: Vec<String> = scoped_html_pattern_findings(&d)
            .into_iter()
            .filter(|f| f.type_ == "side-tab")
            .map(|f| f.detail)
            .collect();
        details.sort();
        assert_eq!(
            details,
            vec![
                ".h2[aria-pressed=true] — inset box-shadow 1px stripe (left)".to_string(),
                ".rd::before — absolute 5px pseudo-element stripe (left: 0)".to_string(),
                ".rs — inset box-shadow 7px stripe (left)".to_string(),
            ]
        );
    }

    /// The page-level forms of bounce-easing, dark-glow, pulsing-dot and
    /// repeating-stripes-gradient name the selector their declaration sits
    /// in. When that selector matches only elements nobody sees (centene.com's
    /// loader at `display: none`, tryrote.com's stepper rail not drawn at
    /// 390px, ascenix.co's chart gridlines in a closed panel), the form
    /// reports nothing; a rule outside the list keeps base behavior.
    #[test]
    fn page_forms_of_gated_rules_need_a_painted_match() {
        let run = |hidden: bool| {
            let mut d = FakeDom::new();
            let (html, body) = d.with_page();
            d.set_rect(html, 0.0, 0.0, 1280.0, 2000.0);
            d.set_rect(body, 0.0, 0.0, 1280.0, 2000.0);
            d.el_mut(html).scroll_width = 1280.0;
            let wrap = d.add(Some(body), "div");
            d.set_rect(wrap, 0.0, 100.0, 600.0, 400.0);
            if hidden {
                d.set_style(wrap, "display", "none");
                d.el_mut(wrap).check_visibility = Some(false);
            }
            for (selector, y) in [
                (".loader", 100.0),
                (".bar", 160.0),
                (".rail .node", 220.0),
                (".stripes", 280.0),
                (".blob", 340.0),
            ] {
                let el = d.add(Some(wrap), "div");
                d.add_selector(el, selector);
                d.set_rect(el, 0.0, y, 200.0, 40.0);
                if hidden {
                    d.el_mut(el).check_visibility = Some(false);
                }
            }
            d.html_for_patterns = "<html><head><style>\
.loader{animation:bounce 1s infinite}\
.bar{box-shadow:0 0 16px rgba(26, 58, 214, 0.8)}\
.rail .node::after{content:\"\";display:block;width:7px;height:7px;border-radius:50%;background:#22c55e;animation:pulse 2.4s ease-out infinite}\
@keyframes pulse{0%,100%{opacity:1}50%{opacity:0.3}}\
.stripes{background:repeating-linear-gradient(45deg,#000 0 2px,#fff 2px 4px)}\
.blob{clip-path:polygon(50% 0%, 61% 8%, 74% 6%, 82% 16%, 94% 22%, 96% 36%, 100% 50%, 92% 63%, 88% 78%, 74% 88%, 60% 100%, 46% 96%)}\
</style></head><body><div><div class=\"loader\"></div><div class=\"bar\"></div><div class=\"rail\"><div class=\"node\"></div></div><div class=\"stripes\"></div><div class=\"blob\"></div></div></body></html>"
                .to_string();
            let mut ids: Vec<String> = scoped_html_pattern_findings(&d).into_iter().map(|f| f.type_).collect();
            ids.sort();
            ids.dedup();
            ids
        };
        assert_eq!(
            run(false),
            vec!["bounce-easing", "dark-glow", "organic-clip-path", "pulsing-dot", "repeating-stripes-gradient"]
        );
        assert_eq!(run(true), vec!["organic-clip-path"]);
    }

    /// Review of #1042: a rule that reports its first candidate reports the
    /// first one the page shows. A stripe or glow declared inside an
    /// `@media` block for an element that is not on the page does not hide
    /// a later one that is painted.
    #[test]
    fn a_first_candidate_the_page_does_not_show_hides_nothing() {
        let run = |later: bool| {
            let mut d = FakeDom::new();
            let (html, body) = d.with_page();
            d.set_rect(html, 0.0, 0.0, 1280.0, 2000.0);
            d.set_rect(body, 0.0, 0.0, 1280.0, 2000.0);
            d.el_mut(html).scroll_width = 1280.0;
            for (selector, y) in [(".stripes", 100.0), (".bar", 200.0)] {
                let el = d.add(Some(body), "div");
                d.add_selector(el, selector);
                d.set_rect(el, 0.0, y, 200.0, 40.0);
            }
            let tail = if later {
                ".stripes{background:repeating-linear-gradient(45deg,#000 0 2px,#fff 2px 4px)}\
.bar{box-shadow:0 0 16px rgba(26, 58, 214, 0.8)}"
            } else {
                ""
            };
            d.html_for_patterns = format!(
                "<html><head><style>\
@media (min-width: 1024px) {{ .gone {{ background: repeating-linear-gradient(45deg,#000 0 2px,#fff 2px 4px); box-shadow: 0 0 16px rgba(26, 58, 214, 0.8) }} }}\
{tail}</style></head><body><div class=\"stripes\"></div><div class=\"bar\"></div></body></html>"
            );
            let mut ids: Vec<String> = scoped_html_pattern_findings(&d).into_iter().map(|f| f.type_).collect();
            ids.sort();
            ids
        };
        assert_eq!(run(true), vec!["dark-glow", "repeating-stripes-gradient"]);
        assert!(run(false).is_empty());
    }

    #[test]
    fn repeating_stripes_exempts_live_data_marks_and_legend_swatches() {
        let grad = "repeating-linear-gradient(135deg, rgba(0, 0, 0, 0) 0px, rgba(0, 0, 0, 0) 5px, rgba(125, 95, 12, 0.55) 5px, rgba(125, 95, 12, 0.55) 6px)";
        let run = |with_role_progressbar: bool, with_legend_swatch: bool| -> Vec<String> {
            let mut d = FakeDom::new();
            let (html, body) = d.with_page();
            d.set_rect(html, 0.0, 0.0, 1280.0, 2000.0);
            d.set_rect(body, 0.0, 0.0, 1280.0, 2000.0);
            d.el_mut(html).scroll_width = 1280.0;

            let track = d.add(Some(body), "div");
            d.set_rect(track, 20.0, 100.0, 300.0, 16.0);
            if with_role_progressbar {
                d.set_attr(track, "role", "progressbar");
                d.set_attr(track, "aria-valuenow", "60");
            }
            let fill = d.add(Some(track), "div");
            d.add_selector(fill, ".fill");
            d.set_rect(fill, 20.0, 100.0, 180.0, 16.0);
            d.set_styles(fill, &[("backgroundImage", grad), ("maskImage", "none")]);

            if with_legend_swatch {
                let legend = d.add(Some(body), "div");
                d.set_attr(legend, "class", "map-key");
                d.set_rect(legend, 20.0, 40.0, 200.0, 24.0);
                let swatch = d.add(Some(legend), "span");
                d.set_attr(swatch, "class", "swatch");
                d.set_rect(swatch, 20.0, 40.0, 34.0, 22.0);
                d.set_styles(swatch, &[("backgroundImage", grad), ("maskImage", "none")]);
            }

            d.html_for_patterns = "<html><head><style>.fill { background: #edcb5f repeating-linear-gradient(135deg, transparent 0 5px, rgba(125,95,12,.55) 5px 6px); }</style></head><body><div><div class=\"fill\"></div></div></body></html>".into();
            scoped_html_pattern_findings(&d)
                .into_iter()
                .filter(|f| f.type_ == "repeating-stripes-gradient")
                .map(|f| f.type_)
                .collect()
        };

        assert_eq!(run(false, false), vec!["repeating-stripes-gradient"]);
        assert!(run(true, false).is_empty());
        assert!(run(false, true).is_empty());
    }

    /// Second review of #1042: a stripe rule for a visible element inside an
    /// `@media` block that does not apply is not on the page. The element's
    /// computed image says whether the rule applied.
    #[test]
    fn a_stripe_rule_the_element_does_not_compute_is_not_reported() {
        let run = |image: &str| {
            let mut d = FakeDom::new();
            let (html, body) = d.with_page();
            d.set_rect(html, 0.0, 0.0, 1280.0, 2000.0);
            d.set_rect(body, 0.0, 0.0, 1280.0, 2000.0);
            d.el_mut(html).scroll_width = 1280.0;
            let card = d.add(Some(body), "div");
            d.add_selector(card, ".card");
            d.set_rect(card, 0.0, 100.0, 200.0, 40.0);
            d.set_styles(card, &[("backgroundImage", image), ("maskImage", "none")]);
            d.html_for_patterns = "<html><head><style>\
.gone{background:repeating-linear-gradient(45deg,#000 0 2px,#fff 2px 4px)}\
@media (min-width: 2000px) { .card { background: repeating-linear-gradient(45deg,#000 0 2px,#fff 2px 4px) } }\
</style></head><body><div class=\"card\"></div></body></html>"
                .to_string();
            scoped_html_pattern_findings(&d).into_iter().map(|f| f.type_).collect::<Vec<_>>()
        };
        assert!(run("none").is_empty());
        assert_eq!(
            run("repeating-linear-gradient(45deg, rgb(0, 0, 0) 0px, rgb(0, 0, 0) 2px, rgb(255, 255, 255) 2px, rgb(255, 255, 255) 4px)"),
            vec!["repeating-stripes-gradient"]
        );
    }

    /// #1076: a glow, a radial halo or a grid-line background declared for a
    /// visible element inside an `@media` block that does not apply paints
    /// nothing there either, so it hides no later candidate the page shows.
    #[test]
    fn a_glow_halo_or_grid_rule_the_element_does_not_compute_is_passed_over() {
        // (rule, the inactive candidate's declaration, the active one's, the
        // computed property, what an element under the active rule computes)
        let cases = [
            (
                "dark-glow",
                "box-shadow: 0 0 24px rgba(255, 0, 255, 0.8)",
                "box-shadow: 0 0 24px rgba(0, 169, 255, 0.8)",
                "boxShadow",
                "rgba(0, 169, 255, 0.8) 0px 0px 24px 0px",
            ),
            (
                "radial-halo",
                "background: radial-gradient(circle, #ff00ff 0%, transparent 70%)",
                "background: radial-gradient(circle, #00a9ff 0%, transparent 70%)",
                "backgroundImage",
                "radial-gradient(circle, rgb(0, 169, 255) 0%, rgba(0, 0, 0, 0) 70%)",
            ),
            (
                "codex-grid-background",
                "background-image: linear-gradient(90deg, #fff 1px, transparent 1px), linear-gradient(#fff 1px, transparent 1px); background-size: 24px 24px",
                "background-image: linear-gradient(90deg, #fff 1px, transparent 1px), linear-gradient(#fff 1px, transparent 1px); background-size: 32px 32px",
                "backgroundImage",
                "linear-gradient(90deg, rgb(255, 255, 255) 1px, rgba(0, 0, 0, 0) 1px), linear-gradient(rgb(255, 255, 255) 1px, rgba(0, 0, 0, 0) 1px)",
            ),
        ];
        for (rule, inactive, active, prop, computed) in cases {
            let run = |with_active: bool| {
                let mut d = FakeDom::new();
                let (html, body) = d.with_page();
                d.set_rect(html, 0.0, 0.0, 1280.0, 2000.0);
                d.set_rect(body, 0.0, 0.0, 1280.0, 2000.0);
                d.el_mut(html).scroll_width = 1280.0;
                for (selector, y, value) in [(".wide", 100.0, "none"), (".on", 300.0, computed)] {
                    let el = d.add(Some(body), "div");
                    d.add_selector(el, selector);
                    d.set_rect(el, 0.0, y, 320.0, 120.0);
                    d.set_styles(el, &[(prop, value), ("textShadow", "none")]);
                }
                let tail = if with_active { format!(".on {{ {active} }}") } else { String::new() };
                d.html_for_patterns = format!(
                    "<html><head><style>body{{background:#0b0b0f}}\
@media (min-width: 4000px) {{ .wide {{ {inactive} }} }}\
{tail}</style></head><body><div class=\"wide\"></div><div class=\"on\"></div></body></html>"
                );
                scoped_html_pattern_findings(&d)
                    .into_iter()
                    .filter(|f| f.type_ == rule)
                    .map(|f| f.detail)
                    .collect::<Vec<_>>()
            };
            assert!(run(false).is_empty(), "{rule}: {:?}", run(false));
            let found = run(true);
            assert_eq!(found.len(), 1, "{rule}: {found:?}");
            assert!(!found[0].contains("#ff00ff"), "{rule}: {found:?}");
        }
    }

    /// Fourth review of #1042: a selector list splits on its top-level
    /// commas only, and a pseudo-element counts only outside quotes,
    /// brackets and parentheses.
    #[test]
    fn selector_list_pseudos_reads_the_top_level_only() {
        let cases: &[(&str, &[Option<&str>])] = &[
            (".a", &[None]),
            (".a::before", &[Some("::before")]),
            (".a:AFTER", &[Some("::after")]),
            (".a, .b::before", &[None, Some("::before")]),
            (":is(.a, .b)::before", &[Some("::before")]),
            (":where(.a, .b), .c:after", &[None, Some("::after")]),
            (".card:not(.x, .y)", &[None]),
            ("[data-icon=\":before\"]", &[None]),
            ("[data-icon=\":before\"]::after", &[Some("::after")]),
            ("[title='a,b'] .c", &[None]),
            (".a\\:before", &[None]),
            (".a:before-ish", &[None]),
        ];
        for (selector, want) in cases {
            assert_eq!(selector_list_pseudos(selector).as_slice(), *want, "{selector:?}");
        }
        // The reviewers' cases through the gate: a quoted `:before` paints on
        // the host; an `:is()` comma does not let the host's stripes stand
        // in for a pseudo rule that did not apply.
        let mut d = FakeDom::new();
        let (_, body) = d.with_page();
        let el = d.add(Some(body), "div");
        d.set_styles(el, &[("backgroundImage", "repeating-linear-gradient(90deg, black 0px 2px, white 2px 4px)"), ("maskImage", "none")]);
        d.set_pseudo_style(el, "::before", "content", "\"\"");
        d.set_pseudo_style(el, "::before", "backgroundImage", "none");
        d.set_pseudo_style(el, "::before", "maskImage", "none");
        assert!(computed_paint_applies(&d, el, "[data-icon=\":before\"]", "repeating-stripes-gradient", ""));
        assert!(!computed_paint_applies(&d, el, ":is(.a, .b)::before", "repeating-stripes-gradient", ""));
    }

    /// Third review of #1042: a `::before` stripe is judged by the
    /// pseudo-element's own paint, its mask included, never the host's.
    #[test]
    fn a_pseudo_stripe_is_judged_by_the_pseudo_element() {
        const STRIPES: &str = "repeating-linear-gradient(90deg, rgb(0, 0, 0) 0px, rgb(0, 0, 0) 2px, rgba(0, 0, 0, 0) 2px, rgba(0, 0, 0, 0) 4px)";
        let run = |host_image: &str, pseudo: &[(&str, &str)]| {
            let mut d = FakeDom::new();
            let (html, body) = d.with_page();
            d.set_rect(html, 0.0, 0.0, 1280.0, 2000.0);
            d.set_rect(body, 0.0, 0.0, 1280.0, 2000.0);
            d.el_mut(html).scroll_width = 1280.0;
            let card = d.add(Some(body), "div");
            d.add_selector(card, ".card");
            d.set_rect(card, 0.0, 100.0, 200.0, 40.0);
            d.set_styles(card, &[("backgroundImage", host_image), ("maskImage", "none")]);
            for (prop, value) in pseudo {
                d.set_pseudo_style(card, "::before", prop, value);
            }
            d.html_for_patterns = "<html><head><style>\
.card::before { content: \"\"; background: black; mask-image: repeating-linear-gradient(90deg, black 0 2px, transparent 2px 4px) }\
</style></head><body><div class=\"card\"></div></body></html>"
                .to_string();
            scoped_html_pattern_findings(&d).into_iter().map(|f| f.type_).collect::<Vec<_>>()
        };
        let drawn = |mask: &'static str| {
            vec![("content", "\"\""), ("backgroundImage", "none"), ("maskImage", mask)]
        };
        // Stripes drawn through the pseudo-element's mask, host plain.
        assert_eq!(run("none", &drawn(STRIPES)), vec!["repeating-stripes-gradient"]);
        // The pseudo rule did not apply; the host's own stripes say nothing.
        assert!(run(STRIPES, &drawn("none")).is_empty());
        // No pseudo box at all.
        assert!(run(STRIPES, &[("content", "none")]).is_empty());
        // A capture that predates the pseudo mask column lets it stand.
        assert_eq!(
            run("none", &[("content", "\"\""), ("backgroundImage", "none")]),
            vec!["repeating-stripes-gradient"]
        );
    }

    /// te.eg: `#5c2d91` section headings under a `#5c2d91` nav bar. The
    /// heading form goes; a gradient on the same page still reports; a page
    /// whose only purple is its headings keeps the heading finding.
    #[test]
    fn purple_headings_in_the_brand_hue_are_skipped() {
        let run = |nav_bg: &str, bar_width: f64| {
            let mut d = FakeDom::new();
            let (html, body) = d.with_page();
            d.set_rect(html, 0.0, 0.0, 1280.0, 3000.0);
            d.set_rect(body, 0.0, 0.0, 1280.0, 3000.0);
            let nav = d.add(Some(body), "nav");
            d.set_rect(nav, 0.0, 0.0, bar_width, 50.0);
            d.set_styles(nav, &[("backgroundColor", nav_bg), ("backgroundImage", "none")]);
            let h2 = d.add(Some(body), "h2");
            d.set_rect(h2, 15.0, 944.0, 1250.0, 43.0);
            d.set_style(h2, "color", "rgb(92, 45, 145)");
            let hero = d.add(Some(body), "div");
            d.set_rect(hero, 0.0, 100.0, 1280.0, 400.0);
            let mut groups = vec![
                FindingGroup {
                    el: h2,
                    findings: vec![BrowserFinding::new("ai-color-palette", "Purple/violet text (#5c2d91) on heading")],
                },
                FindingGroup {
                    el: hero,
                    findings: vec![BrowserFinding::new("ai-color-palette", "Purple/violet gradient background")],
                },
            ];
            drop_brand_hue_headings(&d, &mut groups);
            groups.iter().flat_map(|g| g.findings.iter().map(|f| f.detail.clone())).collect::<Vec<_>>()
        };
        assert_eq!(run("rgb(92, 45, 145)", 1280.0), vec!["Purple/violet gradient background"]);
        // A nearby hue is the same brand colour; a teal bar is not.
        assert_eq!(run("rgb(110, 50, 160)", 1280.0), vec!["Purple/violet gradient background"]);
        assert_eq!(run("rgb(0, 128, 128)", 1280.0).len(), 2);
        // A short nav pill is not the nav bar.
        assert_eq!(run("rgb(92, 45, 145)", 200.0).len(), 2);
    }

    /// r5-p28: a violet that is one of six or more hues its role carries is
    /// a category colour; a lone violet, a short set, and a set that stays
    /// inside the violet and cyan bands are not.
    #[test]
    fn category_hue_sets() {
        // cnnbrasil.com.br's section headings.
        assert!(hues_are_a_category_system(&[0.0, 200.0, 25.0, 173.0, 45.0, 258.0, 142.0, 189.0, 271.0, 330.0]));
        // arbiproseller's icon tiles: two blues 8 degrees apart are two hues.
        assert!(hues_are_a_category_system(&[255.0, 221.2, 213.1, 158.0, 43.0, 188.0]));
        // Five hues, and one hue repeated.
        assert!(!hues_are_a_category_system(&[0.0, 25.0, 142.0, 217.0, 271.0]));
        assert!(!hues_are_a_category_system(&[271.0, 271.0, 271.0, 271.0, 272.0, 273.0, 189.0]));
        // Six hues, all of them the palette's own.
        assert!(!hues_are_a_category_system(&[262.0, 271.0, 293.0, 192.0, 175.0, 199.0]));
        // 358 and 2 are one red.
        assert!(!hues_are_a_category_system(&[358.0, 2.0, 25.0, 142.0, 217.0, 271.0]));
    }

    #[test]
    fn category_colours_are_read_per_role() {
        let mut d = FakeDom::new();
        let (html, body) = d.with_page();
        d.set_rect(html, 0.0, 0.0, 1280.0, 3000.0);
        d.set_rect(body, 0.0, 0.0, 1280.0, 3000.0);
        let heading = |d: &mut FakeDom, color: &str, size: &str| {
            let h = d.add(Some(body), "h2");
            d.set_rect(h, 0.0, 100.0, 300.0, 36.0);
            d.set_styles(h, &[("color", color), ("fontSize", size), ("fontWeight", "700")]);
            h
        };
        let section_inks = [
            "rgb(220, 38, 38)",
            "rgb(234, 88, 12)",
            "rgb(22, 163, 74)",
            "rgb(37, 99, 235)",
            "rgb(219, 39, 119)",
        ];
        for ink in section_inks {
            heading(&mut d, ink, "22px");
        }
        let violet = heading(&mut d, "rgb(124, 58, 237)", "22px");
        // The same violet at another size is not one of the section headings.
        let lone = heading(&mut d, "rgb(124, 58, 237)", "40px");
        let tile = |d: &mut FakeDom, stops: &str, side: f64| {
            let t = d.add(Some(body), "div");
            d.set_rect(t, 0.0, 400.0, side, side);
            d.set_style(t, "backgroundImage", &format!("linear-gradient(135deg, {stops})"));
            t
        };
        let purple_tile = tile(&mut d, "rgb(147, 51, 234), rgb(168, 85, 247)", 56.0);
        for stops in [
            "rgb(37, 99, 235), rgb(59, 130, 246)",
            "rgb(22, 163, 74), rgb(34, 197, 94)",
            "rgb(234, 88, 12), rgb(249, 115, 22)",
            "rgb(225, 29, 72), rgb(244, 63, 94)",
        ] {
            tile(&mut d, stops, 56.0);
        }
        let hues = CategoryHues::default();
        assert!(hues.is_category_colour(&d, violet, PaletteRole::Ink));
        assert!(!hues.is_category_colour(&d, lone, PaletteRole::Ink));
        // Five tiles are not six.
        assert!(!hues.is_category_colour(&d, purple_tile, PaletteRole::Fill));
        tile(&mut d, "rgb(8, 145, 178), rgb(6, 182, 212)", 56.0);
        let hues = CategoryHues::default();
        assert!(hues.is_category_colour(&d, purple_tile, PaletteRole::Fill));
        // A heading has no gradient to be a fill in.
        assert!(!hues.is_category_colour(&d, violet, PaletteRole::Fill));
    }

    #[test]
    fn palette_findings_name_their_role() {
        let role = |detail: &str| palette_finding_role(&BrowserFinding::new("ai-color-palette", detail));
        assert_eq!(role("text-violet-500 on heading"), Some(PaletteRole::Ink));
        assert_eq!(role("Purple/violet text (#7c3aed) on heading"), Some(PaletteRole::Ink));
        assert_eq!(role("Cyan neon text on dark background"), Some(PaletteRole::Ink));
        assert_eq!(role("Cyan gradient background"), Some(PaletteRole::Fill));
        assert_eq!(role("Purple/violet gradient (Tailwind)"), Some(PaletteRole::Fill));
        assert_eq!(role("Purple/violet accent colors detected"), None);
        assert_eq!(palette_finding_role(&BrowserFinding::new("low-contrast", "x on heading")), None);
    }

    #[test]
    fn purple_headings_match_a_logo_or_a_large_surface() {
        let run = |setup: &dyn Fn(&mut FakeDom, ElId)| {
            let mut d = FakeDom::new();
            let (html, body) = d.with_page();
            d.set_rect(html, 0.0, 0.0, 1280.0, 3000.0);
            d.set_rect(body, 0.0, 0.0, 1280.0, 3000.0);
            setup(&mut d, body);
            let h1 = d.add(Some(body), "h1");
            d.set_rect(h1, 0.0, 600.0, 800.0, 60.0);
            d.set_style(h1, "color", "rgb(124, 58, 237)");
            let mut groups = vec![FindingGroup {
                el: h1,
                findings: vec![BrowserFinding::new("ai-color-palette", "text-violet-600 on heading")],
            }];
            drop_brand_hue_headings(&d, &mut groups);
            groups[0].findings.len()
        };
        // A text logo set in the heading's violet.
        assert_eq!(
            run(&|d, body| {
                let logo = d.add(Some(body), "a");
                d.set_attr(logo, "class", "site-logo");
                d.set_rect(logo, 0.0, 0.0, 120.0, 40.0);
                d.add_text(logo, "Acme");
                d.set_style(logo, "color", "rgb(124, 58, 237)");
            }),
            0
        );
        // The letters of a type logo set in a child span.
        assert_eq!(
            run(&|d, body| {
                let logo = d.add(Some(body), "a");
                d.set_attr(logo, "class", "site-logo");
                d.set_rect(logo, 0.0, 0.0, 120.0, 40.0);
                let word = d.add(Some(logo), "span");
                d.set_rect(word, 0.0, 0.0, 120.0, 40.0);
                d.add_text(word, "Acme");
                d.set_style(word, "color", "rgb(124, 58, 237)");
            }),
            0
        );
        // A type logo set as a heading.
        assert_eq!(
            run(&|d, body| {
                let logo = d.add(Some(body), "h1");
                d.set_attr(logo, "class", "logo");
                d.set_rect(logo, 0.0, 0.0, 120.0, 40.0);
                d.add_text(logo, "Acme");
                d.set_style(logo, "color", "rgb(124, 58, 237)");
            }),
            0
        );
        // A wordmark heading is the logo.
        for name in ["logo-text", "wordmark"] {
            assert_eq!(
                run(&|d, body| {
                    let logo = d.add(Some(body), "h1");
                    d.set_attr(logo, "class", name);
                    d.set_rect(logo, 0.0, 0.0, 120.0, 40.0);
                    d.add_text(logo, "Acme");
                    d.set_style(logo, "color", "rgb(124, 58, 237)");
                }),
                0,
                "{name}"
            );
        }
        // A partner's wordmark that is not a heading is not the brand.
        assert_eq!(
            run(&|d, body| {
                let footer = d.add(Some(body), "footer");
                d.set_rect(footer, 0.0, 2600.0, 1280.0, 100.0);
                let partner = d.add(Some(footer), "span");
                d.set_attr(partner, "class", "wordmark");
                d.set_rect(partner, 0.0, 2620.0, 120.0, 40.0);
                d.add_text(partner, "Partner");
                d.set_style(partner, "color", "rgb(124, 58, 237)");
            }),
            1
        );
        // A heading about logos is not the logo.
        assert_eq!(
            run(&|d, body| {
                let title = d.add(Some(body), "h2");
                d.set_attr(title, "class", "logo-gallery-title");
                d.set_rect(title, 0.0, 300.0, 400.0, 40.0);
                d.add_text(title, "Our partners");
                d.set_style(title, "color", "rgb(124, 58, 237)");
            }),
            1
        );
        // A hidden label before the logotype does not set the ink.
        assert_eq!(
            run(&|d, body| {
                let logo = d.add(Some(body), "a");
                d.set_attr(logo, "class", "site-logo");
                d.set_rect(logo, 0.0, 0.0, 120.0, 40.0);
                let label = d.add(Some(logo), "span");
                d.add_text(label, "Home");
                d.set_style(label, "color", "rgb(124, 58, 237)");
                d.set_style(label, "display", "none");
                let word = d.add(Some(logo), "span");
                d.set_rect(word, 0.0, 0.0, 120.0, 40.0);
                d.add_text(word, "Acme");
                d.set_style(word, "color", "rgb(37, 99, 235)");
            }),
            1
        );
        // A partner logo in the page's content is not the site's brand, and
        // neither is an article's own header bar.
        assert_eq!(
            run(&|d, body| {
                let main = d.add(Some(body), "main");
                d.set_rect(main, 0.0, 0.0, 1280.0, 3000.0);
                let logo = d.add(Some(main), "a");
                d.set_attr(logo, "class", "partner-logo");
                d.set_rect(logo, 0.0, 1200.0, 120.0, 40.0);
                d.add_text(logo, "Partner");
                d.set_style(logo, "color", "rgb(124, 58, 237)");
                let article = d.add(Some(main), "article");
                d.set_rect(article, 0.0, 1300.0, 1280.0, 1000.0);
                let header = d.add(Some(article), "header");
                d.set_rect(header, 0.0, 1300.0, 1280.0, 80.0);
                d.set_style(header, "backgroundColor", "rgb(124, 58, 237)");
            }),
            1
        );
        // A footer band in the same violet.
        assert_eq!(
            run(&|d, body| {
                let footer = d.add(Some(body), "footer");
                d.set_rect(footer, 0.0, 2600.0, 1280.0, 400.0);
                d.set_style(footer, "backgroundColor", "rgb(124, 58, 237)");
            }),
            0
        );
        // A large panel beside other content is not a band.
        assert_eq!(
            run(&|d, body| {
                let panel = d.add(Some(body), "div");
                d.set_rect(panel, 457.0, 2600.0, 669.0, 713.0);
                d.set_style(panel, "backgroundColor", "rgb(124, 58, 237)");
            }),
            1
        );
        // The same band painted as a gradient is not a brand surface.
        assert_eq!(
            run(&|d, body| {
                let band = d.add(Some(body), "section");
                d.set_rect(band, 0.0, 2600.0, 1280.0, 400.0);
                d.set_styles(
                    band,
                    &[
                        ("backgroundColor", "rgb(124, 58, 237)"),
                        ("backgroundImage", "linear-gradient(90deg, rgb(124, 58, 237), rgb(219, 39, 119))"),
                    ],
                );
            }),
            1
        );
        // Another purple heading is not a brand surface either.
        assert_eq!(
            run(&|d, body| {
                let other = d.add(Some(body), "h2");
                d.set_rect(other, 0.0, 1000.0, 1280.0, 400.0);
                d.set_style(other, "backgroundColor", "rgb(124, 58, 237)");
            }),
            1
        );
    }

    /// Findings on Taboola's injected cards name the vendor in the message
    /// and carry it as `thirdParty`; their severity is unchanged.
    #[test]
    fn serialized_findings_name_a_widget_vendor() {
        let mut d = FakeDom::new();
        let (_html, body) = d.with_page();
        let feed = d.add(Some(body), "div");
        d.set_attr(feed, "id", "taboola-mid-home-page-thumbnails-nd");
        let button = d.add(Some(feed), "button");
        d.set_rect(button, 10.0, 10.0, 72.0, 24.0);
        let own = d.add(Some(body), "button");
        d.set_rect(own, 10.0, 100.0, 72.0, 24.0);
        let finding = || BrowserFinding::new("undersized-ui-text", "10px functional text \"Learn More\" (below 11px floor)");
        let groups = vec![
            FindingGroup { el: button, findings: vec![finding()] },
            FindingGroup { el: own, findings: vec![finding()] },
        ];
        let out = serialize_findings(&d, &groups);
        let first = &out[0]["findings"][0];
        assert_eq!(
            first["detail"],
            json!("10px functional text \"Learn More\" (below 11px floor) (third-party: Taboola)")
        );
        assert_eq!(first["thirdParty"], json!("Taboola"));
        assert_eq!(first["severity"], json!("warning"));
        let second = &out[1]["findings"][0];
        assert_eq!(second["detail"], json!("10px functional text \"Learn More\" (below 11px floor)"));
        assert!(second.get("thirdParty").is_none());
    }

    fn ds_config(v: serde_json::Value) -> BrowserConfig {
        BrowserConfig {
            design_system: Some(v),
            ..Default::default()
        }
    }

    #[test]
    fn design_system_config_parses_and_gates_on_present() {
        assert!(browser_design_system_config(&ds_config(json!({ "present": false }))).is_none());
        let ds = browser_design_system_config(&ds_config(json!({
            "present": true,
            "hasFonts": true, "allowedFonts": ["Inter", "'Inter'", "Space+Grotesk", ""],
            "hasColors": true, "allowedColors": [{ "r": 10, "g": 20, "b": 30 }, { "r": "x" }],
            "hasRadii": true, "allowedRadii": [8, "12", "abc"],
            "hasPillRadius": true
        })))
        .unwrap();
        assert_eq!(ds.allowed_fonts, vec!["inter", "space grotesk"]);
        assert_eq!(ds.allowed_colors.len(), 1);
        assert_eq!(ds.allowed_radii, vec![8.0, 12.0]);
        assert!(ds.has_fonts && ds.has_colors && ds.has_radii && ds.has_pill_radius);
        // hasFonts without any usable font reads false.
        let ds2 = browser_design_system_config(&ds_config(json!({
            "present": true, "hasFonts": true, "allowedFonts": []
        })))
        .unwrap();
        assert!(!ds2.has_fonts && !ds2.has_colors && !ds2.has_radii);
    }

    #[test]
    fn primary_font_and_normalization() {
        assert_eq!(browser_primary_font("\"Inter\", system-ui, sans-serif"), "inter");
        assert_eq!(browser_primary_font("'Foo, Bar', sans-serif"), "foo, bar");
        assert_eq!(browser_primary_font("system-ui, sans-serif"), "");
        assert_eq!(browser_primary_font("system-ui, Roboto"), "roboto");
        assert_eq!(browser_primary_font("var(--font)"), "");
        assert_eq!(normalize_browser_font_name("  'Space+Grotesk'  "), "space grotesk");
    }

    #[test]
    fn design_element_findings_and_seen_dedupe() {
        let mut d = FakeDom::new();
        let (_h, body) = d.with_page();
        let p = d.add(Some(body), "p");
        d.add_text(p, "Hello   world");
        d.set_styles(
            p,
            &[
                ("fontFamily", "Comic Sans MS, cursive"),
                ("color", "rgb(255, 0, 0)"),
                ("backgroundColor", "rgba(0, 0, 0, 0)"),
                ("borderTopWidth", "0px"),
                ("borderRightWidth", "0px"),
                ("borderBottomWidth", "1px"),
                ("borderLeftWidth", "0px"),
                ("borderBottomColor", "rgb(10, 20, 30)"),
                ("outlineWidth", "0px"),
                ("borderRadius", "8px 3px / 2px"),
            ],
        );
        d.el_mut(p).check_visibility = Some(true);
        let ds = browser_design_system_config(&ds_config(json!({
            "present": true,
            "hasFonts": true, "allowedFonts": ["Inter"],
            "hasColors": true, "allowedColors": [{ "r": 10, "g": 20, "b": 30 }],
            "hasRadii": true, "allowedRadii": [8], "hasPillRadius": false
        })))
        .unwrap();
        let mut seen = DesignSeen::default();
        let f = check_element_design_system_dom(&d, p, Some(&ds), &mut seen);
        let types: Vec<&str> = f.iter().map(|x| x.type_.as_str()).collect();
        assert_eq!(
            types,
            vec!["design-system-font", "design-system-color", "design-system-radius", "design-system-radius"]
        );
        assert_eq!(
            f[0].detail,
            "p \"Hello world\" uses comic sans ms; not declared in DESIGN.md typography"
        );
        assert_eq!(f[0].ignore_value.as_deref(), Some("comic sans ms"));
        assert_eq!(
            f[1].detail,
            "text color rgb(255, 0, 0) on p \"Hello world\" is outside DESIGN.md colors"
        );
        assert_eq!(f[2].detail, "border-radius 3px on p \"Hello world\" is outside the DESIGN.md rounded scale");
        assert_eq!(f[3].ignore_value.as_deref(), Some("2px"));
        // Second element with the same offenders adds nothing.
        let q = d.add(Some(body), "p");
        d.add_text(q, "Again");
        for (k, v) in d.el(p).styles.clone() {
            d.set_style(q, &k, &v);
        }
        d.el_mut(q).check_visibility = Some(true);
        assert!(check_element_design_system_dom(&d, q, Some(&ds), &mut seen).is_empty());
        // Hidden elements are skipped.
        d.el_mut(q).check_visibility = Some(false);
        let mut seen2 = DesignSeen::default();
        assert!(check_element_design_system_dom(&d, q, Some(&ds), &mut seen2).is_empty());
    }

    #[test]
    fn text_rules_skip_what_is_not_painted() {
        let mut d = FakeDom::new();
        let (html, body) = d.with_page();
        d.set_rect(html, 0.0, 0.0, 1280.0, 2000.0);
        d.set_rect(body, 0.0, 0.0, 1280.0, 2000.0);
        d.el_mut(html).scroll_width = 1280.0;
        let label = |d: &mut FakeDom, parent: ElId, y: f64| {
            let s = d.add(Some(parent), "span");
            d.add_text(s, "Meta 12:00");
            d.set_style(s, "fontSize", "9px");
            d.set_rect(s, 40.0, y, 60.0, 12.0);
            d.el_mut(s).check_visibility = Some(true);
            s
        };
        let visible = label(&mut d, body, 100.0);
        // The same label inside a submenu held at max-height: 0.
        let submenu = d.add(Some(body), "ul");
        d.set_styles(submenu, &[("overflowX", "hidden"), ("overflowY", "hidden")]);
        d.set_rect(submenu, 0.0, 300.0, 390.0, 0.0);
        let collapsed = label(&mut d, submenu, 300.0);

        let out = collect_browser_findings(&d, &BrowserConfig::default());
        let undersized_on = |el: ElId| {
            out.groups
                .iter()
                .any(|g| g.el == el && g.findings.iter().any(|f| f.type_ == "undersized-ui-text"))
        };
        assert!(undersized_on(visible), "{:?}", out.groups);
        assert!(!undersized_on(collapsed), "{:?}", out.groups);
    }

    /// An element in an open shadow root is scanned, named through its host
    /// (`host >>> inner`), and a host's ignore covers its shadow tree.
    #[test]
    fn shadow_root_elements_are_scanned_and_named_through_their_host() {
        let mut d = FakeDom::new();
        let (html, body) = d.with_page();
        d.set_rect(html, 0.0, 0.0, 1280.0, 800.0);
        d.set_rect(body, 0.0, 0.0, 1280.0, 800.0);
        d.el_mut(html).scroll_width = 1280.0;
        let host = d.add(Some(body), "topo-card");
        let label = |d: &mut FakeDom, y: f64| {
            let s = d.add_shadow_child(host, "span");
            d.add_text(s, "Meta 12:00");
            d.set_attr(s, "class", "lbl");
            d.add_selector(s, "span.lbl");
            d.set_style(s, "fontSize", "9px");
            d.set_rect(s, 40.0, y, 60.0, 12.0);
            d.el_mut(s).check_visibility = Some(true);
            s
        };
        let (a, b) = (label(&mut d, 100.0), label(&mut d, 140.0));
        assert_eq!(generate_selector(&d, a), "topo-card >>> span.lbl:nth-of-type(1)");
        assert_eq!(generate_selector(&d, b), "topo-card >>> span.lbl:nth-of-type(2)");
        let undersized = |d: &FakeDom, el: ElId| {
            collect_browser_findings(d, &BrowserConfig::default())
                .groups
                .iter()
                .any(|g| g.el == el && g.findings.iter().any(|f| f.type_ == "undersized-ui-text"))
        };
        assert!(undersized(&d, a) && undersized(&d, b));
        d.set_attr(host, "data-impeccable-ignore", "undersized-ui-text");
        assert!(!undersized(&d, a));
    }

    #[test]
    fn an_unpainted_link_does_not_spend_the_pages_contrast_report() {
        let mut d = FakeDom::new();
        let (html, body) = d.with_page();
        for e in [html, body] {
            d.set_styles(
                e,
                &[
                    ("backgroundColor", "rgb(255, 255, 255)"),
                    ("backgroundImage", "none"),
                    ("opacity", "1"),
                    ("display", "block"),
                    ("visibility", "visible"),
                ],
            );
            d.set_rect(e, 0.0, 0.0, 1280.0, 2000.0);
        }
        d.el_mut(html).scroll_width = 1280.0;
        let link = |d: &mut FakeDom, parent: ElId, y: f64| {
            let a = d.add(Some(parent), "a");
            d.add_text(a, "Section");
            d.set_rect(a, 40.0, y, 60.0, 20.0);
            d.set_styles(
                a,
                &[
                    ("opacity", "1"),
                    ("display", "inline"),
                    ("visibility", "visible"),
                    ("backgroundImage", "none"),
                    ("backgroundColor", "rgba(0, 0, 0, 0)"),
                    ("color", "rgb(170, 170, 170)"),
                    ("fontSize", "14px"),
                    ("fontWeight", "400"),
                    ("webkitBackgroundClip", "border-box"),
                ],
            );
            d.el_mut(a).check_visibility = Some(true);
            a
        };
        // First in document order: the same colour in a submenu held at
        // max-height: 0. It must not claim the page's one report of the pair.
        let submenu = d.add(Some(body), "ul");
        d.set_styles(
            submenu,
            &[
                ("overflowX", "hidden"),
                ("overflowY", "hidden"),
                ("opacity", "1"),
                ("display", "block"),
                ("visibility", "visible"),
                ("backgroundColor", "rgba(0, 0, 0, 0)"),
                ("backgroundImage", "none"),
            ],
        );
        d.set_rect(submenu, 0.0, 300.0, 390.0, 0.0);
        let collapsed = link(&mut d, submenu, 300.0);
        let shown = link(&mut d, body, 100.0);

        let out = collect_browser_findings(&d, &BrowserConfig::default());
        let contrast_on = |el: ElId| {
            out.groups
                .iter()
                .any(|g| g.el == el && g.findings.iter().any(|f| f.type_ == "low-contrast"))
        };
        assert!(!contrast_on(collapsed), "{:?}", out.groups);
        assert!(contrast_on(shown), "{:?}", out.groups);
    }

    #[test]
    fn google_font_sources() {
        let mut d = FakeDom::new();
        let (html, _body) = d.with_page();
        let head = d.add(Some(html), "head");
        let link = d.add(Some(head), "link");
        d.set_attr(
            link,
            "href",
            "https://fonts.googleapis.com/css2?family=Space+Grotesk:wght@400;700&family=Inter&family=Bad%ZZ",
        );
        d.add_selector(link, "link[href*=\"fonts.googleapis.com/css\"]");
        let ds = browser_design_system_config(&ds_config(json!({
            "present": true, "hasFonts": true, "allowedFonts": ["Inter"]
        })))
        .unwrap();
        let mut seen = DesignSeen::default();
        let f = check_browser_design_system_sources(&d, Some(&ds), &mut seen);
        assert_eq!(f.len(), 2);
        assert_eq!(
            f[0].detail,
            "Google Fonts: Space Grotesk is not declared in DESIGN.md typography"
        );
        assert_eq!(f[0].ignore_value.as_deref(), Some("Space Grotesk"));
        // malformed escape: decodeURIComponent throws, the raw family stays
        assert_eq!(f[1].ignore_value.as_deref(), Some("Bad%ZZ"));
        assert_eq!(decode_uri_component("caf%C3%A9"), Some("café".to_string()));
        assert_eq!(decode_uri_component("%E2%82"), None);
    }

    #[test]
    fn selector_generation() {
        let mut d = FakeDom::new();
        let (_h, body) = d.with_page();
        let main = d.add(Some(body), "main");
        d.set_attr(main, "id", "app");
        let sec = d.add(Some(main), "section");
        d.set_attr(sec, "class", "hero css-1a2b3c impeccable-x   hero-inner");
        let a = d.add(Some(sec), "p");
        let b = d.add(Some(sec), "p");
        d.set_attr(b, "class", "lead");
        // The fake matches `:scope > p` for both paragraphs and the composed
        // selectors document-wide.
        d.add_selector(a, ":scope > p");
        d.add_selector(b, ":scope > p");
        d.add_selector(b, ":scope > p.lead");
        assert_eq!(generate_selector(&d, main), "#app");
        assert_eq!(generate_selector(&d, body), "body");
        // p without class: two `:scope > p` matches → nth-of-type; the
        // partial `section.hero.hero-inner > p:nth-of-type(1)` matches nothing
        // in the fake, so the walk continues to the #app anchor.
        assert_eq!(
            generate_selector(&d, a),
            "#app > section.hero.hero-inner > p:nth-of-type(1)"
        );
        // Unique partial selector returns early.
        d.add_selector(b, "p.lead");
        assert_eq!(generate_selector(&d, b), "p.lead");
        assert!(is_likely_hashed_class("css-1a2b3c"));
        assert!(is_likely_hashed_class("_2x4hG"));
        assert!(is_likely_hashed_class("a1b2c3"));
        assert!(!is_likely_hashed_class("hero"));
        assert!(!is_likely_hashed_class("abcdefg"));
    }

    /// A page whose stylesheet declares a stock violet accent on `.accent`,
    /// with one paragraph wearing that class inside a wrapper the test can
    /// switch off. Returns `(dom, wrapper, paragraph)`.
    fn stock_violet_page() -> (FakeDom, ElId, ElId) {
        let mut d = FakeDom::new();
        let (_h, body) = d.with_page();
        d.html_for_patterns =
            "<style>.accent { font-weight: 600; color: #8b5cf6; }</style>\
             <p class=\"accent\">Start free</p>"
                .to_string();
        let wrapper = d.add(Some(body), "div");
        d.set_rect(wrapper, 0.0, 0.0, 200.0, 24.0);
        let p = d.add(Some(wrapper), "p");
        d.set_attr(p, "class", "accent");
        d.add_selector(p, ".accent");
        d.add_text(p, "Start free");
        d.set_rect(p, 0.0, 0.0, 200.0, 24.0);
        d.set_style(p, "color", "rgb(17, 17, 17)");
        (d, wrapper, p)
    }

    fn purple_accent_reported(d: &FakeDom) -> bool {
        scoped_html_pattern_findings(d)
            .iter()
            .any(|f| f.type_ == "ai-color-palette" && f.detail == PURPLE_ACCENT_SNIPPET)
    }

    #[test]
    fn purple_accent_needs_an_element_that_paints_it() {
        // Declared in the stylesheet, worn by nothing: a dead token.
        let (mut d, _wrapper, p) = stock_violet_page();
        assert!(!purple_accent_reported(&d));

        // The same page once the paragraph actually wears the hex.
        d.set_style(p, "color", "rgb(139, 92, 246)");
        assert!(purple_accent_reported(&d));

        // A background or a gradient stop counts as paint too.
        d.set_style(p, "color", "rgb(17, 17, 17)");
        d.set_style(p, "backgroundColor", "rgb(124, 58, 237)");
        assert!(purple_accent_reported(&d));
        d.set_style(p, "backgroundColor", "rgba(0, 0, 0, 0)");
        d.set_style(
            p,
            "backgroundImage",
            "linear-gradient(90deg, rgb(102, 126, 234), rgb(255, 176, 5))",
        );
        assert!(purple_accent_reported(&d));

        // So does a border, an outline or a shadow in it.
        d.set_style(p, "backgroundImage", "none");
        assert!(!purple_accent_reported(&d));
        d.set_styles(p, &[("borderLeftWidth", "2px"), ("borderLeftStyle", "solid"), ("borderLeftColor", "rgb(139, 92, 246)")]);
        assert!(purple_accent_reported(&d));
        d.set_style(p, "borderLeftStyle", "none");
        assert!(!purple_accent_reported(&d));
        d.set_styles(p, &[("outlineWidth", "2px"), ("outlineStyle", "solid"), ("outlineColor", "rgb(139, 92, 246)")]);
        assert!(purple_accent_reported(&d));
        d.set_style(p, "outlineStyle", "none");
        d.set_style(p, "boxShadow", "rgba(139, 92, 246, 0.5) 0px 0px 0px 0px");
        assert!(!purple_accent_reported(&d), "a shadow that draws nothing");
        d.set_style(p, "boxShadow", "rgba(139, 92, 246, 0.5) 0px 4px 12px 0px");
        assert!(purple_accent_reported(&d));
    }

    #[test]
    fn purple_accent_uses_the_rules_own_visibility_model() {
        let (mut d, reveal, p) = stock_violet_page();
        d.set_style(p, "color", "rgb(139, 92, 246)");

        // A scroll-reveal wrapper is captured at opacity 0 and its content is
        // exactly what the visitor sees, so the accent still counts.
        d.set_style(reveal, "opacity", "0");
        assert!(purple_accent_reported(&d));

        // `visibility: hidden` hides it for good.
        d.set_style(reveal, "opacity", "1");
        d.set_style(reveal, "visibility", "hidden");
        assert!(!purple_accent_reported(&d));
    }

    /// REN-405. Northwind's Slate system: near-black ground, light ink, one
    /// teal accent. The accent lit 18 places on a page with nothing wrong with
    /// it. It stays quiet until the page shows the other half of the palette.
    #[test]
    fn one_accent_hue_on_dark_is_not_the_ai_palette() {
        let build = |gradient: bool| {
            let mut d = FakeDom::new();
            let (_html, body) = d.with_page();
            d.set_style(body, "backgroundColor", "rgb(15, 18, 17)");
            d.set_rect(body, 0.0, 0.0, 1440.0, 900.0);
            for i in 0..3 {
                let a = d.add(Some(body), "a");
                d.add_text(a, "Open the ledger");
                d.set_rect(a, 40.0, 40.0 + 30.0 * (i as f64), 160.0, 20.0);
                d.set_styles(a, &[("color", "rgb(47, 184, 166)")]);
            }
            if gradient {
                let hero = d.add(Some(body), "div");
                d.set_rect(hero, 0.0, 200.0, 1440.0, 320.0);
                d.set_style(
                    hero,
                    "backgroundImage",
                    "linear-gradient(135deg, rgb(124, 58, 237) 0%, rgb(168, 85, 247) 100%)",
                );
            }
            d
        };
        let ids = |d: &FakeDom| {
            collect_browser_findings(d, &BrowserConfig::default())
                .groups
                .iter()
                .flat_map(|g| g.findings.iter())
                .filter(|f| f.type_ == "ai-color-palette")
                .map(|f| f.detail.clone())
                .collect::<Vec<_>>()
        };
        // One teal accent on near-black: an accent.
        assert_eq!(ids(&build(false)), Vec::<String>::new());
        // The same accent beside a purple gradient: the palette, and every
        // place it shows is named.
        assert_eq!(
            ids(&build(true)),
            vec![
                "Purple/violet gradient background".to_string(),
                "Cyan neon text on dark background".to_string(),
                "Cyan neon text on dark background".to_string(),
                "Cyan neon text on dark background".to_string(),
            ]
        );
    }

    #[test]
    fn skip_scan_empties_the_collect_pass() {
        // JS: index.mjs#skipScanActive() — an ignoreFiles-waived page answers
        // every scan stage with the empty shape (upstream commit 00095adb).
        let make_dom = || {
            let mut d = FakeDom::new();
            let (html, _body) = d.with_page();
            let head = d.add(Some(html), "head");
            let link = d.add(Some(head), "link");
            d.set_attr(link, "href", "https://fonts.googleapis.com/css2?family=Space+Grotesk:wght@400;700");
            d.add_selector(link, "link[href*=\"fonts.googleapis.com/css\"]");
            d
        };
        let ds = json!({ "present": true, "hasFonts": true, "allowedFonts": ["Inter"] });
        let base = BrowserConfig { extension_mode: true, design_system: Some(ds), ..Default::default() };

        // The same page flags without skipScan...
        let d = make_dom();
        let out = collect_browser_findings(&d, &base);
        assert!(!out.groups.is_empty());
        assert!(!out.page_level.is_empty());

        // ...and answers empty with it.
        let skip = BrowserConfig { skip_scan: true, ..base.clone() };
        let d = make_dom();
        let out = collect_browser_findings(&d, &skip);
        assert!(out.groups.is_empty());
        assert!(out.page_level.is_empty());

        // The guard is extension-mode only, exactly as the JS reads it.
        let non_ext = BrowserConfig { extension_mode: false, skip_scan: true, ..skip };
        let d = make_dom();
        let out = collect_browser_findings(&d, &non_ext);
        assert!(!out.groups.is_empty());
    }

    #[test]
    fn skip_scan_covers_every_stage_of_the_collect_pass() {
        // The visual-contrast stage is not part of this pass (it runs in the
        // page, 50-scan.js), but everything the core produces has to be gone:
        // element groups, page-level findings, and the rule pack.
        let mut d = FakeDom::new();
        let (html, body) = d.with_page();
        let head = d.add(Some(html), "head");
        let link = d.add(Some(head), "link");
        d.set_attr(link, "href", "https://fonts.googleapis.com/css2?family=Poppins");
        d.add_selector(link, "link[href*=\"fonts.googleapis.com/css\"]");
        let p = d.add(Some(body), "p");
        d.add_text(p, "Hello");
        d.set_styles(p, &[("fontFamily", "Poppins, sans-serif")]);
        d.el_mut(p).check_visibility = Some(true);
        let ds = json!({ "present": true, "hasFonts": true, "allowedFonts": ["Inter"] });
        let cfg = BrowserConfig {
            extension_mode: true,
            skip_scan: true,
            design_system: Some(ds),
            ..Default::default()
        };
        let out = collect_browser_findings(&d, &cfg);
        assert!(out.groups.is_empty());
        assert!(out.page_level.is_empty());
    }

    /// The waiver plumbing the live overlay depends on: `disabledValues`
    /// entries resolved by live-browser-ignores.js suppress the matching
    /// findings where the findings are assembled, since the overlay draws its
    /// markers from what this pass returns. JS: index.mjs#collectBrowserFindings
    /// value-level suppression (issue #639).
    #[test]
    fn disabled_values_suppress_matching_findings() {
        let make_dom = || {
            let mut d = FakeDom::new();
            let (_h, body) = d.with_page();
            let p = d.add(Some(body), "p");
            d.add_text(p, "Hello");
            d.set_styles(
                p,
                &[
                    ("fontFamily", "Poppins, sans-serif"),
                    ("color", "rgb(255, 0, 0)"),
                    ("backgroundColor", "rgba(0, 0, 0, 0)"),
                ],
            );
            d.el_mut(p).check_visibility = Some(true);
            d
        };
        let ds = json!({
            "present": true,
            "hasFonts": true, "allowedFonts": ["Inter"],
            "hasColors": true, "allowedColors": [{ "r": 10, "g": 20, "b": 30 }]
        });
        let base = BrowserConfig {
            extension_mode: true,
            design_system: Some(ds),
            ..Default::default()
        };
        let types = |out: &CollectResult| -> Vec<String> {
            out.groups
                .iter()
                .flat_map(|g| g.findings.iter().map(|f| f.type_.clone()))
                .collect()
        };

        let unfiltered = collect_browser_findings(&make_dom(), &base);
        assert!(types(&unfiltered).contains(&"design-system-font".to_string()));
        assert!(types(&unfiltered).contains(&"design-system-color".to_string()));

        // A font waiver drops its finding and leaves the unrelated one.
        let font_waived = BrowserConfig {
            disabled_values: vec![DisabledValue {
                rule: "design-system-font".into(),
                value: "Poppins".into(),
            }],
            ..base.clone()
        };
        let out = collect_browser_findings(&make_dom(), &font_waived);
        assert!(!types(&out).contains(&"design-system-font".to_string()));
        assert!(types(&out).contains(&"design-system-color".to_string()));

        // Color waivers match by value, not by spelling: the browser reports
        // computed rgb(...) and the waiver is written as hex.
        let color_waived = BrowserConfig {
            disabled_values: vec![DisabledValue {
                rule: "design-system-color".into(),
                value: "#ff0000".into(),
            }],
            ..base.clone()
        };
        let out = collect_browser_findings(&make_dom(), &color_waived);
        assert!(!types(&out).contains(&"design-system-color".to_string()));
        assert!(types(&out).contains(&"design-system-font".to_string()));

        // A waiver for another rule's value changes nothing.
        let unrelated = BrowserConfig {
            disabled_values: vec![DisabledValue {
                rule: "design-system-font".into(),
                value: "Inter".into(),
            }],
            ..base.clone()
        };
        let out = collect_browser_findings(&make_dom(), &unrelated);
        assert_eq!(types(&out), types(&unfiltered));

        // Outside extension mode the config is whatever the page set, so the
        // list is ignored, exactly as the JS read it.
        let non_ext = BrowserConfig {
            extension_mode: false,
            ..font_waived
        };
        let out = collect_browser_findings(&make_dom(), &non_ext);
        assert!(types(&out).contains(&"design-system-font".to_string()));
    }

    /// End to end through the collector: a page whose colors are all its own
    /// documented oklch tokens must not report `ai-color-palette`, while a
    /// color the DESIGN.md never declared still reports both rules.
    #[test]
    fn ai_palette_respects_the_design_system_palette() {
        // oklch(24% 0 0) instrument face carrying oklch(70% 0.12 188) verdigris.
        let make_dom = |text_color: &str, second_color: &str| {
            let mut d = FakeDom::new();
            let (_h, body) = d.with_page();
            let panel = d.add(Some(body), "div");
            d.set_styles(panel, &[("backgroundColor", "rgb(58, 58, 58)")]);
            d.el_mut(panel).check_visibility = Some(true);
            let label = d.add(Some(panel), "span");
            d.add_text(label, "Live");
            d.set_styles(
                label,
                &[
                    ("color", text_color),
                    ("backgroundColor", "rgba(0, 0, 0, 0)"),
                    ("fontFamily", "Inter, sans-serif"),
                ],
            );
            d.el_mut(label).check_visibility = Some(true);
            d.set_rect(label, 24.0, 24.0, 60.0, 20.0);
            let second = d.add(Some(panel), "span");
            d.add_text(second, "Status");
            d.set_styles(second, &[("color", second_color), ("fontFamily", "Inter, sans-serif")]);
            d.el_mut(second).check_visibility = Some(true);
            d.set_rect(second, 100.0, 24.0, 60.0, 20.0);
            d
        };
        let types = |out: &CollectResult| -> Vec<String> {
            out.groups
                .iter()
                .flat_map(|g| g.findings.iter().map(|f| f.type_.clone()))
                .collect()
        };
        let design_system = json!({
            "present": true,
            "hasFonts": true, "allowedFonts": ["Inter"],
            "hasColors": true,
            "allowedColors": [
                { "r": 15, "g": 182, "b": 172 },
                { "r": 168, "g": 85, "b": 247 },
                { "r": 58, "g": 58, "b": 58 }
            ]
        });
        let with_ds = BrowserConfig {
            design_system: Some(design_system),
            ..Default::default()
        };
        let without_ds = BrowserConfig::default();

        // No DESIGN.md: two unexplained hues form a palette, not one accent.
        let out = collect_browser_findings(&make_dom("rgb(15, 182, 172)", "rgb(168, 85, 247)"), &without_ds);
        assert!(types(&out).contains(&"ai-color-palette".to_string()));

        // Declared token: neither the palette rule nor the drift rule fires.
        let out = collect_browser_findings(&make_dom("rgb(15, 182, 172)", "rgb(168, 85, 247)"), &with_ds);
        assert!(!types(&out).contains(&"ai-color-palette".to_string()), "{:?}", types(&out));
        assert!(!types(&out).contains(&"design-system-color".to_string()), "{:?}", types(&out));

        // A declared purple does not open the two-hue gate for undeclared cyan.
        let out = collect_browser_findings(&make_dom("rgb(0, 229, 255)", "rgb(168, 85, 247)"), &with_ds);
        assert!(!types(&out).contains(&"ai-color-palette".to_string()), "{:?}", types(&out));
        assert!(types(&out).contains(&"design-system-color".to_string()), "{:?}", types(&out));

        // Two undeclared hues still report both rules.
        let out = collect_browser_findings(&make_dom("rgb(0, 229, 255)", "rgb(220, 0, 255)"), &with_ds);
        assert!(types(&out).contains(&"ai-color-palette".to_string()), "{:?}", types(&out));
        assert!(types(&out).contains(&"design-system-color".to_string()), "{:?}", types(&out));
    }

    #[test]
    fn disabled_values_parse_and_normalize_like_the_js() {
        // JS `.filter(e => e && typeof e === 'object' && e.rule && e.value)`:
        // a hand-edited __IMPECCABLE_CONFIG__ drops bad entries, it does not
        // fail the whole config.
        let cfg: BrowserConfig = serde_json::from_str(
            r##"{"extensionMode":true,"disabledValues":[
                {"rule":"overused-font","value":"Geist+Mono"},
                {"rule":"design-system-font"},
                {"value":"orphan"},
                "nope",
                {"rule":"design-system-color","value":"#FFF"}
            ]}"##,
        )
        .unwrap();
        assert_eq!(cfg.disabled_values.len(), 2);
        assert_eq!(cfg.disabled_values[0].value, "Geist+Mono");
        // A config with no disabledValues at all still parses.
        let bare: BrowserConfig = serde_json::from_str(r#"{"extensionMode":true}"#).unwrap();
        assert!(bare.disabled_values.is_empty());
        let junk: BrowserConfig =
            serde_json::from_str(r#"{"disabledValues":"not an array"}"#).unwrap();
        assert!(junk.disabled_values.is_empty());

        assert_eq!(normalize_browser_ignore_value("  \"Geist+Mono\" "), "geist mono");
        assert_eq!(browser_color_ignore_key("#fff"), "255,255,255,255");
        assert_eq!(browser_color_ignore_key("rgb(255, 0, 0)"), "255,0,0,255");
        assert_eq!(
            browser_color_ignore_key("rgb(255 255 255 / 50%)"),
            "255,255,255,128"
        );
        // hsl stays CLI-only in the browser matcher, as it was in the JS.
        assert_eq!(browser_color_ignore_key("hsl(0, 0%, 100%)"), "");
        assert_eq!(browser_color_ignore_key("not a color"), "");

        // bounce-easing without a direct ignoreValue offers no value: the CLI
        // routes it through the motion extractor and never the font regexes.
        let bounce = BrowserFinding::new("bounce-easing", "font-family: Poppins");
        assert!(browser_finding_ignore_value(&bounce).is_empty());
        let mut carried = BrowserFinding::new("overused-font", "Primary font: Poppins (etc)");
        assert_eq!(browser_finding_ignore_value(&carried), "poppins");
        carried.ignore_value = Some("Space Grotesk".into());
        assert_eq!(browser_finding_ignore_value(&carried), "space grotesk");
        // A rule outside the six offers nothing to match.
        assert!(browser_finding_ignore_value(&BrowserFinding::new("glow-effect", "x")).is_empty());
    }

    #[test]
    fn html_pattern_query_strips_pseudos_and_dangling_commas() {
        assert_eq!(html_pattern_query(".card::before"), Some(".card".to_string()));
        assert_eq!(html_pattern_query(".a:hover, .b::after"), Some(".a, .b".to_string()));
        assert_eq!(html_pattern_query("::before, ::after"), None);
        assert_eq!(html_pattern_query(".x:not(.y)::before"), Some(".x".to_string()));
        assert_eq!(html_pattern_query(".a::before,"), Some(".a".to_string()));
    }

    /// An ignored subtree does not get to open the page-wide palette gate.
    /// `ai-color-palette` holds neon ink until a second tell hue turns up
    /// somewhere on the page; a cyan tell inside a
    /// `data-impeccable-ignore="ai-color-palette"` subtree used to count
    /// toward that, so waiving one component charged an unrelated one.
    #[test]
    fn ignored_colors_do_not_contribute_tell_hues() {
        let build = |ignore: bool| {
            let mut d = FakeDom::new();
            let (_h, body) = d.with_page();
            d.set_style(body, "backgroundColor", "rgb(5, 6, 10)");

            // The waived component: cyan neon ink on near-black.
            let demo = d.add(Some(body), "div");
            d.set_style(demo, "backgroundColor", "rgb(5, 6, 10)");
            if ignore {
                d.set_attr(demo, "data-impeccable-ignore", "ai-color-palette");
            }
            let cyan = d.add(Some(demo), "span");
            d.add_text(cyan, "Terminal output");
            d.set_style(cyan, "color", "rgb(34, 238, 238)");
            d.set_style(cyan, "backgroundColor", "rgba(0, 0, 0, 0)");
            d.el_mut(cyan).check_visibility = Some(true);
            d.set_rect(demo, 0.0, 0.0, 600.0, 60.0);
            d.set_rect(cyan, 24.0, 20.0, 160.0, 20.0);

            // Somewhere else on the page, and waived by nobody.
            let card = d.add(Some(body), "div");
            d.set_style(card, "backgroundColor", "rgb(5, 6, 10)");
            let purple = d.add(Some(card), "span");
            d.add_text(purple, "Upgrade");
            d.set_style(purple, "color", "rgb(180, 60, 245)");
            d.set_style(purple, "backgroundColor", "rgba(0, 0, 0, 0)");
            d.el_mut(purple).check_visibility = Some(true);
            d.set_rect(card, 0.0, 100.0, 600.0, 60.0);
            d.set_rect(purple, 24.0, 120.0, 160.0, 20.0);
            d
        };
        let charged = |d: &FakeDom| -> Vec<String> {
            collect_browser_findings(d, &BrowserConfig::default())
                .groups
                .iter()
                .flat_map(|g| g.findings.iter().map(|f| f.type_.clone()))
                .filter(|t| t == "ai-color-palette")
                .collect()
        };
        // Two tell hues, neither waived: the palette is the page's.
        assert_eq!(charged(&build(false)).len(), 2);
        // The cyan half waived: one tell hue is an accent, and the purple ink
        // outside the ignored subtree is not charged either.
        assert!(charged(&build(true)).is_empty());
    }

    #[test]
    fn scoped_ignore_and_visual_merge() {
        let mut d = FakeDom::new();
        let (_h, body) = d.with_page();
        let wrap = d.add(Some(body), "div");
        d.set_attr(wrap, "data-impeccable-ignore", "low-contrast, glow-effect");
        let p = d.add(Some(wrap), "p");
        d.add_selector(p, "#t");
        assert!(scoped_ignore_active(&d, p, "LOW-CONTRAST"));
        assert!(!scoped_ignore_active(&d, p, "side-tab"));
        let result = json!({
            "status": "fail", "selector": "#t",
            "finding": { "id": "low-contrast", "snippet": "browser contrast 2.0:1" }
        });
        assert_eq!(visual_contrast_result_el(&d, &result), Some(p));
        assert!(visual_contrast_result_finding(&d, p, &[], &result).is_none());
        d.set_attr(wrap, "data-impeccable-ignore", "glow-effect");
        let f = visual_contrast_result_finding(&d, p, &[], &result).unwrap();
        assert_eq!((f.type_.as_str(), f.detail.as_str()), ("low-contrast", "browser contrast 2.0:1"));
        let existing = vec![BrowserFinding::new("low-contrast", "x")];
        assert!(visual_contrast_result_finding(&d, p, &existing, &result).is_none());
        let pass = json!({ "status": "pass", "selector": "#t", "finding": null });
        assert_eq!(visual_contrast_result_el(&d, &pass), None);
    }
}

#[cfg(test)]
mod pseudo_host_tests {
    use super::pseudo_element_host_selector as host;

    #[test]
    fn pseudo_element_hosts() {
        // No pseudo-element: the full selector stays queryable as written.
        assert_eq!(host(".card"), None);
        assert_eq!(host("a:hover"), None);
        assert_eq!(host("li:not(.x)"), None);
        // Attached and hostless pseudo-elements.
        assert_eq!(host(".card::before"), Some(".card".to_string()));
        assert_eq!(host("main > ::before"), Some("main > *".to_string()));
        assert_eq!(host("::after"), Some("*".to_string()));
        // The legacy one-colon spellings only.
        assert_eq!(host(".c:before"), Some(".c".to_string()));
        assert_eq!(host(".c:focus"), None);
        // Functional pseudo-elements consume their argument list.
        assert_eq!(host("p::part(label) span"), Some("p span".to_string()));
        // Literals are preserved, colons inside them are not pseudo starts.
        assert_eq!(host("[data-x=\"a::b\"]"), None);
        assert_eq!(
            host("[data-x=\"a::b\"]::before"),
            Some("[data-x=\"a::b\"]".to_string())
        );
        // A pseudo-class keeps its colon while a pseudo-element resolves.
        assert_eq!(host("a:hover::after"), Some("a:hover".to_string()));
        // Values recorded from the JS on origin/main (#709).
        assert_eq!(host(".a::before, .b"), Some(".a, .b".to_string()));
        assert_eq!(host(".a::before,"), Some(".a".to_string()));
        assert_eq!(host("::before ::after"), Some("* *".to_string()));
        assert_eq!(host(r"\:esc::before"), Some(r"\:esc".to_string()));
        assert_eq!(host("a::before("), Some("a".to_string()));
        assert_eq!(host("div::first-line"), Some("div".to_string()));
    }
}

#[cfg(test)]
mod page_level_form_tests {
    use super::*;
    use crate::browser::fake_dom::FakeDom;

    /// Every finding of `rule` as `(element, snippet)`, in group order.
    fn details(out: &CollectResult, rule: &str) -> Vec<(ElId, String)> {
        out.groups
            .iter()
            .flat_map(|g| {
                g.findings
                    .iter()
                    .filter(|f| f.type_ == rule)
                    .map(move |f| (g.el, f.detail.clone()))
            })
            .collect()
    }

    fn page(style: &str) -> (FakeDom, ElId) {
        let mut d = FakeDom::new();
        let (_html, body) = d.with_page();
        d.html_for_patterns = format!("<html><head><style>{style}</style></head><body></body></html>");
        (d, body)
    }

    fn scan(d: &FakeDom) -> CollectResult {
        collect_browser_findings(d, &BrowserConfig::default())
    }

    #[test]
    fn a_class_form_defers_to_the_computed_form_on_its_element() {
        let mut findings = vec![
            BrowserFinding::new("gradient-text", "background-clip: text + gradient"),
            BrowserFinding::new("gradient-text", "bg-clip-text + bg-gradient (Tailwind)"),
            BrowserFinding::new("bounce-easing", "animate-bounce (Tailwind)"),
        ];
        drop_covered_class_forms(&mut findings);
        let kept: Vec<&str> = findings.iter().map(|f| f.detail.as_str()).collect();
        // The bounce class form has no computed twin on this element and stays.
        assert_eq!(kept, vec!["background-clip: text + gradient", "animate-bounce (Tailwind)"]);
    }

    /// vps.dance's `p.nid`: #eee on #f8f8f8 at 1.1:1, a size nobody sees.
    #[test]
    fn size_findings_defer_to_a_low_contrast_finding_under_1_25() {
        let run = |ratio: &str| {
            let mut findings = vec![
                BrowserFinding::new("low-contrast", &format!("{ratio}:1 (need 4.5:1) — text #eeeeee on #f8f8f8")),
                BrowserFinding::new("undersized-ui-text", "10px functional text \"bwhkg\" (below 11px floor)"),
                BrowserFinding::new("tiny-text", "10px body text"),
            ];
            drop_size_findings_on_vanishing_ink(&mut findings);
            findings.into_iter().map(|f| f.type_).collect::<Vec<_>>()
        };
        assert_eq!(run("1.1"), vec!["low-contrast"]);
        assert_eq!(run("1.3"), vec!["low-contrast", "undersized-ui-text", "tiny-text"]);
        assert_eq!(run("2.5"), vec!["low-contrast", "undersized-ui-text", "tiny-text"]);
        // With no contrast finding on the element the size findings stand.
        let mut alone = vec![BrowserFinding::new("tiny-text", "10px body text")];
        drop_size_findings_on_vanishing_ink(&mut alone);
        assert_eq!(alone.len(), 1);
    }

    /// The drop rides on the low-contrast finding the element keeps: with
    /// that rule turned off, the size findings stand.
    #[test]
    fn vanishing_ink_needs_a_low_contrast_finding_that_is_kept() {
        let build = || {
            let (mut d, body) = page("");
            d.set_style(body, "backgroundColor", "rgb(248, 248, 248)");
            let p = d.add(Some(body), "p");
            d.add_text(p, "Node bwhkg served this page from the edge cache");
            d.set_rect(p, 40.0, 40.0, 400.0, 14.0);
            d.set_styles(
                p,
                &[("color", "rgb(238, 238, 238)"), ("fontSize", "10px"), ("lineHeight", "14px"), ("backgroundColor", "rgba(0, 0, 0, 0)")],
            );
            (d, p)
        };
        let ids = |r: &CollectResult, el: ElId| -> Vec<String> {
            r.groups.iter().filter(|g| g.el == el).flat_map(|g| g.findings.iter().map(|f| f.type_.clone())).collect()
        };
        let (d, p) = build();
        let all = ids(&scan(&d), p);
        assert!(all.iter().any(|t| t == "low-contrast"), "{all:?}");
        assert!(!all.iter().any(|t| t == "tiny-text" || t == "undersized-ui-text"), "{all:?}");
        let config = BrowserConfig {
            extension_mode: true,
            disabled_rules: vec!["low-contrast".to_string()],
            ..BrowserConfig::default()
        };
        let off = ids(&collect_browser_findings(&d, &config), p);
        assert!(off.iter().any(|t| t == "tiny-text"), "{off:?}");
        // The CLI reports low-contrast here and removes it afterwards
        // (`ignoreRules`, a `--scope` without it): the size findings stand.
        let config = BrowserConfig { unreported_rules: vec!["low-contrast".to_string()], ..BrowserConfig::default() };
        let unreported = ids(&collect_browser_findings(&d, &config), p);
        assert!(unreported.iter().any(|t| t == "low-contrast"), "{unreported:?}");
        assert!(unreported.iter().any(|t| t == "tiny-text"), "{unreported:?}");
        // Another rule left out of the report changes nothing.
        let config = BrowserConfig { unreported_rules: vec!["overused-font".to_string()], ..BrowserConfig::default() };
        let other = ids(&collect_browser_findings(&d, &config), p);
        assert!(!other.iter().any(|t| t == "tiny-text"), "{other:?}");
    }

    /// A copy cut by the page's edge claims its colour pair until a copy
    /// wholly on screen wears it, and then its low-contrast finding is
    /// withdrawn. Its size findings were never the later copy's to drop:
    /// they stand once the claim moves on.
    #[test]
    fn vanishing_ink_waits_for_the_colour_claims_to_settle() {
        let (mut d, body) = page("");
        d.set_style(body, "backgroundColor", "rgb(248, 248, 248)");
        let copy = |d: &mut FakeDom, x: f64, size: &str| {
            let p = d.add(Some(body), "span");
            d.add_text(p, "Node bwhkg served this page from the edge cache");
            d.set_rect(p, x, 40.0, 400.0, 14.0);
            d.set_styles(
                p,
                &[("color", "rgb(238, 238, 238)"), ("fontSize", size), ("lineHeight", "14px"), ("backgroundColor", "rgba(0, 0, 0, 0)")],
            );
            p
        };
        let cut = copy(&mut d, -30.0, "10px");
        let ids = |r: &CollectResult, el: ElId| -> Vec<String> {
            r.groups.iter().filter(|g| g.el == el).flat_map(|g| g.findings.iter().map(|f| f.type_.clone())).collect()
        };
        let alone = ids(&scan(&d), cut);
        assert!(alone.iter().any(|t| t == "low-contrast"), "{alone:?}");
        assert!(!alone.iter().any(|t| t == "tiny-text"), "{alone:?}");
        let whole = copy(&mut d, 40.0, "16px");
        let r = scan(&d);
        assert!(ids(&r, whole).iter().any(|t| t == "low-contrast"));
        let settled = ids(&r, cut);
        assert!(!settled.iter().any(|t| t == "low-contrast"), "the whole copy took the pair: {settled:?}");
        assert!(settled.iter().any(|t| t == "tiny-text"), "{settled:?}");
    }

    #[test]
    fn a_bounce_class_form_defers_only_to_the_animation_it_names() {
        // animate-bounce computes to `animation: bounce`: one declaration.
        let mut findings = vec![
            BrowserFinding::new("bounce-easing", "animation: bounce"),
            BrowserFinding::new("bounce-easing", "animate-bounce (Tailwind)"),
        ];
        drop_covered_class_forms(&mut findings);
        let kept: Vec<&str> = findings.iter().map(|f| f.detail.as_str()).collect();
        assert_eq!(kept, vec!["animation: bounce"]);
        // An overshooting curve on the same element is another declaration.
        let mut findings = vec![
            BrowserFinding::new("bounce-easing", "cubic-bezier(0.34, 1.56, 0.64, 1)"),
            BrowserFinding::new("bounce-easing", "animate-bounce (Tailwind)"),
        ];
        drop_covered_class_forms(&mut findings);
        let kept: Vec<&str> = findings.iter().map(|f| f.detail.as_str()).collect();
        assert_eq!(kept, vec!["cubic-bezier(0.34, 1.56, 0.64, 1)", "animate-bounce (Tailwind)"]);
    }

    #[test]
    fn gradient_text_reports_once_on_the_element() {
        let (mut d, body) = page(
            ".title{background-image:linear-gradient(90deg,#f0f,#0ff);-webkit-background-clip:text;background-clip:text;color:transparent}",
        );
        d.html_for_patterns.push_str("<h1 class=\"title bg-clip-text bg-gradient-to-r\">Ship</h1>");
        let h1 = d.add(Some(body), "h1");
        d.add_selector(h1, ".title");
        d.set_attr(h1, "class", "title bg-clip-text bg-gradient-to-r");
        d.add_text(h1, "Ship faster");
        d.set_rect(h1, 0.0, 0.0, 400.0, 60.0);
        d.set_styles(
            h1,
            &[
                ("backgroundImage", "linear-gradient(90deg, rgb(255, 0, 255), rgb(0, 255, 255))"),
                ("webkitBackgroundClip", "text"),
                ("backgroundClip", "text"),
                ("fontSize", "48px"),
            ],
        );
        // Base reports four: the computed and class forms on the h1, and the
        // stylesheet and class-attribute forms on body.
        assert_eq!(
            details(&scan(&d), "gradient-text"),
            vec![(h1, "background-clip: text + gradient".to_string())]
        );

        // Text clipped to a gradient on a pseudo-element: no element computes
        // it, so the stylesheet form stands.
        let (mut d, body) = page(
            ".logo::after{content:'AI';background:linear-gradient(90deg,#f0f,#0ff);-webkit-background-clip:text;color:transparent}",
        );
        let logo = d.add(Some(body), "div");
        d.add_selector(logo, ".logo");
        d.set_rect(logo, 0.0, 0.0, 120.0, 40.0);
        assert_eq!(
            details(&scan(&d), "gradient-text"),
            vec![(body, "background-clip: text + gradient".to_string())]
        );
    }

    #[test]
    fn a_one_colour_ramp_paints_no_gradient_text_and_a_two_layer_clip_stays_on_body() {
        // cochat.ai 322270: a gradient between two equal stops is solid type.
        let (mut d, body) = page("");
        let h2 = d.add(Some(body), "h2");
        d.add_text(h2, "Your AI workspace");
        d.set_rect(h2, 0.0, 0.0, 400.0, 60.0);
        d.set_styles(
            h2,
            &[
                ("backgroundImage", "linear-gradient(rgb(14, 15, 18) 0%, rgb(14, 15, 18) 53%)"),
                ("webkitBackgroundClip", "text"),
                ("backgroundClip", "text"),
                ("fontSize", "48px"),
            ],
        );
        assert!(details(&scan(&d), "gradient-text").is_empty());

        // ardainc.com 322257: two layers clipped to the text (`text, text`)
        // are left as on main, reported once by the stylesheet form on body:
        // reading them on the element waits on taste call r9-t4.
        let (mut d, body) = page(
            ".shimmer{background-image:linear-gradient(90deg,transparent,#111,transparent),linear-gradient(#777,#777);-webkit-background-clip:text;background-clip:text;color:transparent}",
        );
        let p = d.add(Some(body), "p");
        d.add_selector(p, ".shimmer");
        d.add_text(p, "How it works");
        d.set_rect(p, 0.0, 0.0, 120.0, 22.0);
        d.set_styles(
            p,
            &[
                (
                    "backgroundImage",
                    "linear-gradient(90deg, rgba(0, 0, 0, 0) 40%, rgb(17, 17, 17), rgba(0, 0, 0, 0) 60%), linear-gradient(rgb(119, 119, 119), rgb(119, 119, 119))",
                ),
                ("webkitBackgroundClip", "text, text"),
                ("backgroundClip", "text, text"),
                ("fontSize", "16px"),
            ],
        );
        assert_eq!(
            details(&scan(&d), "gradient-text"),
            vec![(body, "background-clip: text + gradient".to_string())]
        );
    }

    #[test]
    fn a_silent_element_elsewhere_does_not_silence_a_pseudo_elements_gradient_text() {
        // The logo's ::after draws gradient text; an unrelated `.ghost`
        // computes a clipped gradient but is not painted, so it is silent.
        let (mut d, body) = page(
            ".logo::after{content:'AI';background:linear-gradient(90deg,#f0f,#0ff);-webkit-background-clip:text;color:transparent}\
             .ghost{background-image:linear-gradient(90deg,#000,#000);-webkit-background-clip:text;color:transparent}",
        );
        let logo = d.add(Some(body), "div");
        d.add_selector(logo, ".logo");
        d.set_rect(logo, 0.0, 0.0, 120.0, 40.0);
        let ghost = d.add(Some(body), "p");
        d.add_selector(ghost, ".ghost");
        d.add_text(ghost, "Watermark");
        d.set_rect(ghost, 0.0, 100.0, 400.0, 40.0);
        d.set_styles(
            ghost,
            &[
                ("backgroundImage", "linear-gradient(90deg, rgb(0, 0, 0), rgb(0, 0, 0))"),
                ("webkitBackgroundClip", "text"),
                ("backgroundClip", "text"),
                ("opacity", "0"),
            ],
        );
        assert_eq!(
            details(&scan(&d), "gradient-text"),
            vec![(body, "background-clip: text + gradient".to_string())]
        );
    }

    #[test]
    fn bounce_easing_page_forms_defer_to_the_same_declaration_on_an_element() {
        let (mut d, body) = page(
            ".animate-bounce{animation:bounce 1s infinite}.pop{transition:transform .2s cubic-bezier(.34,1.3,.64,1)}",
        );
        let arrow = d.add(Some(body), "div");
        d.add_selector(arrow, ".animate-bounce");
        d.set_attr(arrow, "class", "animate-bounce");
        d.set_rect(arrow, 0.0, 0.0, 24.0, 24.0);
        d.set_style(arrow, "animationName", "bounce");
        let pop = d.add(Some(body), "div");
        d.add_selector(pop, ".pop");
        d.set_rect(pop, 0.0, 40.0, 120.0, 40.0);
        d.set_style(pop, "transitionTimingFunction", "cubic-bezier(0.34, 1.3, 0.64, 1)");
        assert_eq!(
            details(&scan(&d), "bounce-easing"),
            vec![
                (arrow, "animation: bounce".to_string()),
                (pop, "cubic-bezier(0.34, 1.3, 0.64, 1)".to_string()),
            ]
        );

        // The motion check skips a span, so the stylesheet form speaks for it.
        let (mut d, body) = page(".badge{animation:wobble 2s infinite}");
        let badge = d.add(Some(body), "span");
        d.add_selector(badge, ".badge");
        d.set_rect(badge, 0.0, 0.0, 60.0, 20.0);
        d.set_style(badge, "animationName", "wobble");
        assert_eq!(
            details(&scan(&d), "bounce-easing"),
            vec![(body, "animation: wobble".to_string())]
        );
    }

    #[test]
    fn dark_glow_page_form_defers_to_the_element_form() {
        // Reported on the element: the stylesheet form is the same shadow.
        let (mut d, body) = page(".cta{box-shadow:0 0 24px rgba(59,130,246,.6)}");
        d.set_style(body, "backgroundColor", "rgb(10, 10, 12)");
        let cta = d.add(Some(body), "div");
        d.add_selector(cta, ".cta");
        d.set_rect(cta, 0.0, 0.0, 197.0, 40.0);
        d.set_style(cta, "boxShadow", "rgba(59, 130, 246, 0.6) 0px 0px 24px 0px");
        assert_eq!(
            details(&scan(&d), "dark-glow"),
            vec![(cta, "Zero-offset box-shadow glow (#3b82f6)".to_string())]
        );

        // Overridden by a later rule: the element computes no shadow.
        let (mut d, body) = page(".hud{text-shadow:0 0 12px #d9ff66}.hud{text-shadow:none}");
        let hud = d.add(Some(body), "div");
        d.add_selector(hud, ".hud");
        d.set_rect(hud, 0.0, 0.0, 300.0, 40.0);
        d.set_style(hud, "textShadow", "none");
        assert!(details(&scan(&d), "dark-glow").is_empty());

        // A pseudo-element's shadow is not in its host's computed style.
        let (mut d, body) = page(".orb::after{content:'';box-shadow:0 0 30px rgba(168,85,247,.5)}");
        let orb = d.add(Some(body), "div");
        d.add_selector(orb, ".orb");
        d.set_rect(orb, 0.0, 0.0, 80.0, 80.0);
        assert_eq!(
            details(&scan(&d), "dark-glow"),
            vec![(body, "Zero-offset box-shadow glow (#a855f7)".to_string())]
        );

        // A custom property named after a shadow declares a token.
        let (d, _body) = page(":root{--bprogress-box-shadow:0 0 10px #29d,0 0 5px #29d}");
        assert!(details(&scan(&d), "dark-glow").is_empty());
    }

    /// leilonozap.vercel.app (findings 213409, 213477): the stylesheet ships
    /// `cart-breathe` for a cart button the page does not render.
    #[test]
    fn a_glow_in_keyframes_nothing_runs_is_not_on_the_page() {
        let style = ".cart-glass{animation:cart-breathe 3s infinite}\
@keyframes cart-breathe{0%,100%{box-shadow:0 0 0 rgba(153,193,152,0)}50%{box-shadow:0 0 14px rgba(153,193,152,.35)}}";
        let reported = "Zero-offset box-shadow glow (#99c198)".to_string();
        let frames = || {
            vec![
                crate::browser::dom::KeyframeFrame {
                    decls: vec![("box-shadow".to_string(), "rgba(153, 193, 152, 0) 0px 0px 0px".to_string())],
                },
                crate::browser::dom::KeyframeFrame {
                    decls: vec![("box-shadow".to_string(), "rgba(153, 193, 152, 0.35) 0px 0px 14px".to_string())],
                },
            ]
        };

        // Keyframes the probe cannot read: the text decides, as before.
        let (d, body) = page(style);
        assert_eq!(details(&scan(&d), "dark-glow"), vec![(body, reported.clone())]);

        // Readable keyframes that no element runs.
        let (mut d, _body) = page(style);
        d.keyframes.insert("cart-breathe".to_string(), frames());
        assert!(details(&scan(&d), "dark-glow").is_empty());

        // An element that runs them but is not painted.
        let button = d.add(d.body, "a");
        d.set_style(button, "animationName", "cart-breathe");
        d.set_style(button, "display", "none");
        d.set_rect(button, 0.0, 0.0, 0.0, 0.0);
        assert!(details(&scan(&d), "dark-glow").is_empty());

        // A painted element running them, caught between glow frames.
        let (mut d, body) = page(style);
        d.keyframes.insert("cart-breathe".to_string(), frames());
        let button = d.add(Some(body), "a");
        d.set_style(button, "animationName", "spin, cart-breathe");
        d.set_rect(button, 0.0, 0.0, 40.0, 40.0);
        assert_eq!(details(&scan(&d), "dark-glow"), vec![(body, reported.clone())]);

        // Another animation's keyframes do not carry the glow.
        let (mut d, body) = page(style);
        d.keyframes.insert(
            "cart-breathe".to_string(),
            vec![crate::browser::dom::KeyframeFrame { decls: vec![("opacity".to_string(), "0.5".to_string())] }],
        );
        assert_eq!(details(&scan(&d), "dark-glow"), vec![(body, reported)]);
    }

    #[test]
    fn dark_page_is_read_off_the_painted_root() {
        // A glow in a keyframe step names no rule, so only the page decides.
        let style = ".player{background-color:#000}@keyframes lift{50%{box-shadow:0 8px 24px rgba(99,102,241,.6)}}";
        let on_dark = vec![(0, "Colored box-shadow glow (#6366f1) on dark page".to_string())];
        let with_body = |body: ElId| -> Vec<(ElId, String)> {
            on_dark.iter().map(|(_, s)| (body, s.clone())).collect()
        };

        // A dark player box in the stylesheet does not make a light page dark.
        let (mut d, body) = page(style);
        d.set_style(body, "backgroundColor", "rgb(235, 240, 250)");
        assert_eq!(painted_root_is_dark(&d), Some(false));
        assert!(details(&scan(&d), "dark-glow").is_empty());

        // The same stylesheet on a page painted dark.
        let (mut d, body) = page(style);
        d.set_style(body, "backgroundColor", "rgb(10, 10, 12)");
        assert_eq!(painted_root_is_dark(&d), Some(true));
        assert_eq!(details(&scan(&d), "dark-glow"), with_body(body));

        // A root with no fill of its own, or a fill under an image, is not
        // read: the stylesheet decides as before.
        let (d, body) = page(style);
        assert_eq!(painted_root_is_dark(&d), None);
        assert_eq!(details(&scan(&d), "dark-glow"), with_body(body));
        let (mut d, body) = page(style);
        d.set_styles(
            body,
            &[("backgroundColor", "rgb(255, 255, 255)"), ("backgroundImage", "url(\"a.png\")")],
        );
        assert_eq!(painted_root_is_dark(&d), None);
    }

    /// observations-1010 row 4 (gseek.kr 10139033): a white portal whose
    /// `html` and `body` paint nothing shows the browser's white canvas, so a
    /// dark box elsewhere in the stylesheet does not make it a dark page.
    /// Where something else paints the ground (a dark in-flow root, a dark
    /// fixed layer, a dark `color-scheme`), the stylesheet decides as before.
    #[test]
    fn an_unpainted_root_is_the_white_canvas_unless_something_paints_the_ground() {
        let style = ".player{background-color:#000}@keyframes lift{50%{box-shadow:0 8px 24px rgba(99,102,241,.6)}}";
        let on_dark = "Colored box-shadow glow (#6366f1) on dark page".to_string();
        let laid_out = || -> (FakeDom, ElId, ElId) {
            let (mut d, body) = page(style);
            let html = d.document_element.unwrap();
            d.set_rect(html, 0.0, 0.0, 1280.0, 2400.0);
            d.set_rect(body, 0.0, 0.0, 1280.0, 2400.0);
            let main = d.add(Some(body), "main");
            d.set_rect(main, 0.0, 0.0, 1280.0, 2100.0);
            let copy = d.add(Some(main), "p");
            d.set_rect(copy, 32.0, 32.0, 640.0, 48.0);
            d.add_text(copy, "Pick a course to see its outline and enrol.");
            d.set_style(copy, "color", "rgb(17, 17, 17)");
            let footer = d.add(Some(body), "footer");
            d.set_rect(footer, 0.0, 2100.0, 1280.0, 300.0);
            d.set_style(footer, "backgroundColor", "rgb(34, 34, 34)");
            (d, body, main)
        };

        // A white page with a dark footer: light.
        let (d, _body, _) = laid_out();
        assert_eq!(painted_root_is_dark(&d), Some(false));
        assert!(details(&scan(&d), "dark-glow").is_empty());

        // Should-flag twin: the same page whose in-flow root paints it dark.
        let (mut d, body, main) = laid_out();
        d.set_style(main, "backgroundColor", "rgb(10, 10, 10)");
        assert_eq!(painted_root_is_dark(&d), None);
        assert_eq!(details(&scan(&d), "dark-glow"), vec![(body, on_dark.clone())]);

        // A dark wash fixed behind the content (`fixed inset-0 -z-10`).
        let (mut d, body, _) = laid_out();
        let wash = d.add(Some(body), "div");
        d.set_rect(wash, 0.0, 0.0, 1280.0, 800.0);
        d.set_styles(wash, &[("position", "fixed"), ("backgroundColor", "rgb(5, 5, 8)")]);
        assert_eq!(painted_root_is_dark(&d), None);
        assert_eq!(details(&scan(&d), "dark-glow"), vec![(body, on_dark.clone())]);

        // A root that asks for a dark colour scheme.
        let (mut d, body, _) = laid_out();
        let html = d.document_element.unwrap();
        d.set_style(html, "colorScheme", "dark");
        assert_eq!(painted_root_is_dark(&d), None);
        assert_eq!(details(&scan(&d), "dark-glow"), vec![(body, on_dark)]);

        // Review of round 14: grounds the first walk did not see.
        // SvelteKit's `display: contents` root around a dark app box.
        let (mut d, body, main) = laid_out();
        let contents = d.add(Some(body), "div");
        d.set_style(contents, "display", "contents");
        d.set_rect(contents, 0.0, 0.0, 0.0, 0.0);
        let app = d.add(Some(contents), "div");
        d.set_rect(app, 0.0, 0.0, 1280.0, 2400.0);
        d.set_style(app, "backgroundColor", "rgb(10, 10, 10)");
        let _ = main;
        assert_eq!(painted_root_is_dark(&d), None, "display: contents");
        // A dark main four transparent wrappers down.
        let (mut d, body, _) = laid_out();
        let mut parent = body;
        for _ in 0..3 {
            let wrap = d.add(Some(parent), "div");
            d.set_rect(wrap, 0.0, 0.0, 1280.0, 2400.0);
            parent = wrap;
        }
        let deep = d.add(Some(parent), "main");
        d.set_rect(deep, 0.0, 0.0, 1280.0, 2400.0);
        d.set_style(deep, "backgroundColor", "rgb(10, 10, 10)");
        assert_eq!(painted_root_is_dark(&d), None, "four levels down");
        // `body::before { position: fixed; inset: 0; background: #0a0a0a }`.
        let (mut d, body, _) = laid_out();
        d.set_pseudo_style(body, "::before", "content", "\"\"");
        d.set_pseudo_style(body, "::before", "backgroundColor", "rgb(10, 10, 10)");
        assert_eq!(painted_root_is_dark(&d), None, "body::before");
        // `<meta name="color-scheme" content="dark">`.
        let (mut d, _body, _) = laid_out();
        let html = d.document_element.unwrap();
        let head = d.add(Some(html), "head");
        let meta = d.add(Some(head), "meta");
        d.set_attr(meta, "name", "color-scheme");
        d.set_attr(meta, "content", "dark light");
        assert_eq!(painted_root_is_dark(&d), None, "meta color-scheme");
        // A fixed canvas drawn dark behind the page.
        let (mut d, body, _) = laid_out();
        let canvas = d.add(Some(body), "canvas");
        d.set_rect(canvas, 0.0, 0.0, 1280.0, 800.0);
        d.set_style(canvas, "position", "fixed");
        assert_eq!(painted_root_is_dark(&d), None, "fixed canvas");
        // Light text: the ground is painted somewhere the walks cannot see.
        let (mut d, _body, main) = laid_out();
        let copy = d.children(main)[0];
        d.set_style(copy, "color", "rgb(245, 245, 245)");
        assert_eq!(painted_root_is_dark(&d), None, "light text");

        // A translucent tint on the body is not read as the white canvas.
        let (mut d, body, _) = laid_out();
        d.set_style(body, "backgroundColor", "rgba(0, 0, 0, 0.4)");
        assert_eq!(painted_root_is_dark(&d), None);

        // looot.ai: a white body under an 8% gradient wash reads as white;
        // a picture over it does not.
        let (mut d, body, _) = laid_out();
        d.set_styles(
            body,
            &[
                ("backgroundColor", "rgb(255, 255, 255)"),
                ("backgroundImage", "radial-gradient(circle at 80% -20%, rgba(16, 120, 80, 0.08), rgba(0, 0, 0, 0) 35%)"),
            ],
        );
        assert_eq!(painted_root_is_dark(&d), Some(false));
        d.set_style(body, "backgroundImage", "radial-gradient(circle, rgba(16, 120, 80, 0.6), rgba(0, 0, 0, 0) 35%)");
        assert_eq!(painted_root_is_dark(&d), None);
    }

    /// observations-1010 row 4 (gseek.kr): course cards a template literal
    /// builds carry `style` attributes inside an inline `<script>`; neither
    /// the glow nor the `background: #000` there is on the page.
    #[test]
    fn a_style_written_inside_a_script_is_not_on_the_page() {
        assert_eq!(
            without_script_text("<p>a</p><script>var s='<b style=\"x\">';</script><script src=\"a.js\"></script><scripts>k</scripts>"),
            "<p>a</p><script></script><script src=\"a.js\"></script><scripts>k</scripts>"
        );
        assert_eq!(without_script_text("<SCRIPT type=\"module\">x</SCRIPT>y"), "<SCRIPT type=\"module\"></SCRIPT>y");
        // Fail safe: a script never closed keeps its text, and a `<script`
        // in a comment is not one, so the markup after it stays.
        assert_eq!(without_script_text("a<script>never closed <i style=a>"), "a<script>never closed <i style=a>");
        assert_eq!(
            without_script_text("<!-- TODO: add <script> here --><style>.a{}</style><script>x</script><b style=\"c\">"),
            "<!-- TODO: add <script> here --><style>.a{}</style><script></script><b style=\"c\">"
        );
        assert_eq!(without_script_text("<!-- <script --> <i style=a>"), "<!-- <script --> <i style=a>");
        assert_eq!(without_script_text("<!-- unclosed <script>x</script>"), "<!-- unclosed <script>x</script>");
        assert_eq!(
            without_script_text("<script>var t = '</script-loader><div style=\"a\">';</script><b>"),
            "<script></script><b>"
        );
        assert_eq!(
            without_script_text("<style>.a::after{content:\"<script>\"}</style><b style=\"c\"><script>x</script>"),
            "<style>.a::after{content:\"<script>\"}</style><b style=\"c\"><script></script>"
        );

        let card = "<button style=\"box-shadow: 0 4px 15px rgba(102, 126, 234, 0.4)\">Go</button><div style=\"background: #000\"></div>";
        let build = |markup: String| {
            let mut d = FakeDom::new();
            let (_html, body) = d.with_page();
            d.html_for_patterns = format!("<html><head></head><body>{markup}</body></html>");
            (d, body)
        };
        let (d, _) = build(format!("<script>var html = '{card}';</script>"));
        assert!(details(&scan(&d), "dark-glow").is_empty());

        // Should-flag twin: the same markup in the document on a dark body.
        let (mut d, body) = build(card.to_string());
        d.set_style(body, "backgroundColor", "rgb(10, 10, 10)");
        assert_eq!(
            details(&scan(&d), "dark-glow"),
            vec![(body, "Colored box-shadow glow (#667eea) on dark page".to_string())]
        );
    }

    #[test]
    fn radial_halo_needs_a_dark_page_and_a_dark_surface() {
        let halo = ".hero{background:radial-gradient(circle at 50% 0%,#8fd8f2 0%,transparent 70%)}";
        let reported = "radial-gradient halo (#8fd8f2 → transparent) on dark page".to_string();

        // Light root: a dark box elsewhere in the stylesheet is not a dark page.
        let (mut d, body) = page(&format!(".player{{background:#000}}{halo}"));
        d.set_style(body, "backgroundColor", "rgb(255, 255, 255)");
        let hero = d.add(Some(body), "section");
        d.add_selector(hero, ".hero");
        d.set_rect(hero, 0.0, 0.0, 1280.0, 600.0);
        assert!(details(&scan(&d), "radial-halo").is_empty());

        // Dark root, but the hero sits on a white panel.
        let (mut d, body) = page(halo);
        d.set_style(body, "backgroundColor", "rgb(8, 8, 10)");
        let panel = d.add(Some(body), "div");
        d.set_rect(panel, 0.0, 0.0, 1280.0, 800.0);
        d.set_style(panel, "backgroundColor", "rgb(255, 255, 255)");
        let hero = d.add(Some(panel), "section");
        d.add_selector(hero, ".hero");
        d.set_rect(hero, 0.0, 0.0, 1280.0, 600.0);
        assert!(details(&scan(&d), "radial-halo").is_empty());

        // Dark root and a dark surface.
        let (mut d, body) = page(halo);
        d.set_style(body, "backgroundColor", "rgb(8, 8, 10)");
        let hero = d.add(Some(body), "section");
        d.add_selector(hero, ".hero");
        d.set_rect(hero, 0.0, 0.0, 1280.0, 600.0);
        assert_eq!(details(&scan(&d), "radial-halo"), vec![(body, reported.clone())]);

        // Light root, but the halo sits in a near-black band: a dark
        // surface, named as the element form names one (observations-1010
        // row 4, looot.ai).
        let (mut d, body) = page(&format!(".band{{background:#040406}}{halo}"));
        d.set_style(body, "backgroundColor", "rgb(255, 255, 255)");
        let band = d.add(Some(body), "footer");
        d.set_rect(band, 0.0, 0.0, 1280.0, 400.0);
        d.set_style(band, "backgroundColor", "rgb(4, 4, 6)");
        let hero = d.add(Some(band), "div");
        d.add_selector(hero, ".hero");
        d.set_rect(hero, 1093.0, 8.0, 142.0, 142.0);
        let on_surface = reported.replace("on dark page", "on dark background");
        assert_eq!(details(&scan(&d), "radial-halo"), vec![(body, on_surface)]);
    }

    /// round 9 (nemonix.app, emotionalcomputing.co.uk): a halo declared
    /// through `var()` is reported on `body`, and its evidence anchor is the
    /// painted element whose computed background carries it.
    #[test]
    fn a_page_form_is_anchored_on_the_painted_element_that_carries_it() {
        let mut d = FakeDom::new();
        let (_html, body) = d.with_page();
        let gradient = "radial-gradient(circle, rgb(124, 106, 247) 0%, rgba(0, 0, 0, 0) 70%)";
        // A carrier with no box, first in the document, is passed over.
        let closed = d.add(Some(body), "div");
        d.set_style(closed, "backgroundImage", gradient);
        let orb = d.add(Some(body), "div");
        d.set_rect(orb, 100.0, 40.0, 700.0, 700.0);
        d.set_style(orb, "backgroundImage", gradient);
        let detail = "radial-gradient halo (#7c6af7 → transparent) on dark page";
        assert_eq!(page_form_anchor(&d, "radial-halo", detail), Some(orb));
        // An opaque radial fill in the same colour, earlier on the page, is
        // not the halo: the gradient that fades out is.
        {
            let mut d = FakeDom::new();
            let (_html, body) = d.with_page();
            let badge = d.add(Some(body), "span");
            d.set_rect(badge, 20.0, 20.0, 80.0, 80.0);
            d.set_style(badge, "backgroundImage", "radial-gradient(circle, rgb(124, 106, 247) 0%, rgb(60, 40, 200) 100%)");
            let orb = d.add(Some(body), "div");
            d.set_rect(orb, 100.0, 40.0, 700.0, 700.0);
            d.set_style(orb, "backgroundImage", gradient);
            assert_eq!(page_form_anchor(&d, "radial-halo", detail), Some(orb));
        }
        assert_eq!(page_form_anchor(&d, "radial-halo", "radial-gradient halo (#ffb27a → transparent) on dark page"), None);
        assert_eq!(page_form_anchor(&d, "gradient-text", detail), None);

        // A hard ring in the glow's colour, earlier on the page, is an
        // outline: with nothing else casting the glow there is no anchor.
        let ringed = d.add(Some(body), "input");
        d.set_rect(ringed, 400.0, 480.0, 176.0, 40.0);
        d.set_style(ringed, "boxShadow", "rgb(124, 106, 247) 0px 0px 0px 1px");
        assert_eq!(page_form_anchor(&d, "dark-glow", "Zero-offset box-shadow glow (#7c6af7) on dark page"), None);
        let button = d.add(Some(body), "a");
        d.set_rect(button, 400.0, 560.0, 176.0, 56.0);
        d.set_style(button, "boxShadow", "rgb(124, 106, 247) 0px 0px 24px 0px");
        assert_eq!(
            page_form_anchor(&d, "dark-glow", "Zero-offset box-shadow glow (#7c6af7) on dark page"),
            Some(button)
        );
    }

    /// round 13 (apple.com/macbook-air, framer.com/community/gallery): an
    /// organic clip and an overshooting curve are anchored on the painted
    /// element whose computed style carries them.
    #[test]
    fn a_clip_or_an_easing_page_form_is_anchored_on_its_carrier() {
        let blob_clip = "polygon(3% 7%, 21% 1%, 47% 4%, 73% 2%, 96% 9%, 99% 33%, 94% 61%, 97% 88%, 71% 97%, 44% 93%, 18% 99%, 2% 84%, 6% 52%, 1% 27%)";
        let organic = "clip-path: polygon() with 14 vertices approximating an organic contour";
        let mut d = FakeDom::new();
        let (_html, body) = d.with_page();
        // Another vertex count, a 14-point zigzag divider the rule would not
        // report, and a carrier with no box are all passed over.
        let triangle = d.add(Some(body), "div");
        d.set_rect(triangle, 0.0, 0.0, 200.0, 200.0);
        d.set_style(triangle, "clipPath", "polygon(50% 0%, 100% 100%, 0% 100%)");
        let zigzag = d.add(Some(body), "div");
        d.set_rect(zigzag, 0.0, 200.0, 1200.0, 40.0);
        d.set_style(
            zigzag,
            "clipPath",
            "polygon(0% 0%, 7.7% 100%, 15.4% 0%, 23.1% 100%, 30.8% 0%, 38.5% 100%, 46.2% 0%, 53.8% 100%, 61.5% 0%, 69.2% 100%, 76.9% 0%, 84.6% 100%, 92.3% 0%, 100% 100%)",
        );
        let closed = d.add(Some(body), "div");
        d.set_style(closed, "clipPath", blob_clip);
        let blob = d.add(Some(body), "div");
        d.set_rect(blob, 0.0, 300.0, 600.0, 400.0);
        d.set_style(blob, "clipPath", blob_clip);
        assert_eq!(page_form_anchor(&d, "organic-clip-path", organic), Some(blob));
        assert_eq!(
            page_form_anchor(&d, "organic-clip-path", "clip-path: polygon() with 9 vertices approximating an organic contour"),
            None
        );

        let bounce = "cubic-bezier(.175, .885, .32, 1.275)";
        let mut d = FakeDom::new();
        let (_html, body) = d.with_page();
        let eased = d.add(Some(body), "a");
        d.set_rect(eased, 20.0, 20.0, 120.0, 40.0);
        d.set_style(eased, "transitionTimingFunction", "ease, cubic-bezier(0.25, 0.1, 0.25, 1)");
        assert_eq!(page_form_anchor(&d, "bounce-easing", bounce), None);
        let card = d.add(Some(body), "div");
        d.set_rect(card, 20.0, 100.0, 300.0, 200.0);
        d.set_style(card, "transitionTimingFunction", "ease, cubic-bezier(0.175, 0.885, 0.32, 1.275)");
        assert_eq!(page_form_anchor(&d, "bounce-easing", bounce), Some(card));
        let dot = d.add(Some(body), "span");
        d.set_rect(dot, 400.0, 100.0, 16.0, 16.0);
        d.set_style(dot, "animationName", "fade, Bounce");
        assert_eq!(page_form_anchor(&d, "bounce-easing", "animation: bounce"), Some(dot));
        assert_eq!(page_form_anchor(&d, "bounce-easing", "animation: wobble"), None);
    }

    #[test]
    fn a_halo_with_no_rule_reads_the_elements_that_paint_it() {
        // The root is light, so the claim stands on the band's surface.
        let reported = "radial-gradient halo (#211dff → transparent) on dark background".to_string();
        let build = |band_fill: &str| {
            let mut d = FakeDom::new();
            let (_html, body) = d.with_page();
            // A dark declaration elsewhere keeps the stylesheet's candidate.
            d.html_for_patterns = "<html><head><style>.band{background-color:#040406}</style></head><body>\
<div style=\"background: radial-gradient(50% 50%, rgba(33, 29, 255, 0.8) 0%, rgba(171, 171, 171, 0) 100%)\"></div></body></html>"
                .to_string();
            d.set_style(body, "backgroundColor", "rgb(255, 255, 255)");
            let band = d.add(Some(body), "footer");
            d.set_rect(band, 0.0, 0.0, 1280.0, 400.0);
            d.set_style(band, "backgroundColor", band_fill);
            let orb = d.add(Some(band), "div");
            d.set_rect(orb, 1093.0, 8.0, 142.0, 142.0);
            d.set_style(
                orb,
                "backgroundImage",
                "radial-gradient(50% 50%, rgba(33, 29, 255, 0.8) 0%, rgba(171, 171, 171, 0) 100%)",
            );
            (d, body)
        };
        let (d, body) = build("rgb(4, 4, 6)");
        assert_eq!(details(&scan(&d), "radial-halo"), vec![(body, reported)]);
        let (d, _body) = build("rgb(246, 246, 246)");
        assert!(details(&scan(&d), "radial-halo").is_empty());
    }

    #[test]
    fn a_halo_no_lighter_than_its_surface_is_a_vignette() {
        // weborama.com: a dark green wash on a dark green band of a light page.
        let build = |band_fill: &str| {
            let halo = ".wash{background:radial-gradient(circle at 50% 0%,#012d2a 0%,transparent 70%)}";
            let (mut d, body) = page(&format!(".band{{background:#0f3d38}}{halo}"));
            d.set_style(body, "backgroundColor", "rgb(255, 255, 255)");
            let band = d.add(Some(body), "section");
            d.set_rect(band, 0.0, 0.0, 1280.0, 600.0);
            d.set_style(band, "backgroundColor", band_fill);
            let wash = d.add(Some(band), "div");
            d.add_selector(wash, ".wash");
            d.set_rect(wash, 0.0, 0.0, 1280.0, 600.0);
            (d, body)
        };
        // The stop is darker than the band it sits on: no halo.
        let (d, _) = build("rgb(15, 61, 56)");
        assert!(details(&scan(&d), "radial-halo").is_empty());
        // The same stop on a near-black band is lighter than it: a halo.
        let (d, body) = build("rgb(0, 0, 0)");
        assert_eq!(
            details(&scan(&d), "radial-halo"),
            vec![(body, "radial-gradient halo (#012d2a → transparent) on dark background".to_string())]
        );
    }

    #[test]
    fn a_dark_claim_reads_the_surface_before_the_root() {
        let dark = Some(crate::color::Rgba::new(4.0, 4.0, 6.0, 1.0));
        let light = Some(crate::color::Rgba::new(255.0, 255.0, 255.0, 1.0));
        // A dark surface stands on any root; every surface light drops.
        assert!(dark_claim_stands(Some(false), &[light, dark]));
        assert!(!dark_claim_stands(Some(false), &[light, light]));
        assert!(!dark_claim_stands(Some(true), &[light]));
        // An unread surface keeps the finding (an orb inside a gradient button).
        assert!(dark_claim_stands(Some(false), &[light, None]));
        assert!(dark_claim_stands(Some(true), &[None]));
        // Nothing to read: the painted root decides, an unread root keeps it.
        assert!(!dark_claim_stands(Some(false), &[]));
        assert!(dark_claim_stands(Some(true), &[]));
        assert!(dark_claim_stands(None, &[]));
    }

    #[test]
    fn one_marquee_strip_reports_once() {
        let style = "@keyframes m{0%{transform:translateX(0%)}100%{transform:translateX(-100%)}}\
@keyframes m-clone{0%{transform:translateX(100%)}100%{transform:translateX(0%)}}\
.t--original{animation:20s linear 0s infinite normal none running m}\
.t--clone{animation:10s linear 0s infinite normal none running m-clone}\
.page .t--original{animation:50s linear 0s infinite normal none running m}\
.logos{animation:scroll 30s linear infinite}\
@keyframes scroll{to{transform:translateX(calc(-50% - 16px))}}";
        let (mut d, body) = page(style);
        let strip = d.add(Some(body), "div");
        let original = d.add(Some(strip), "div");
        d.add_selector(original, ".t--original");
        d.add_selector(original, ".page .t--original");
        d.add_text(original, "Breaking: the strip carries words");
        let clone = d.add(Some(strip), "div");
        d.add_selector(clone, ".t--clone");
        d.add_text(clone, "Breaking: the strip carries words");
        let band = d.add(Some(body), "div");
        let logos = d.add(Some(band), "div");
        d.add_selector(logos, ".logos");
        d.add_text(logos, "Acme Globex Initech");
        let snippets: Vec<String> = details(&scan(&d), "marquee").into_iter().map(|(_, s)| s).collect();
        assert_eq!(
            snippets,
            vec![
                ".t--original — infinite horizontal loop animation \"m\"".to_string(),
                ".logos — infinite horizontal loop animation \"scroll\"".to_string(),
            ]
        );
    }
    /// asakana.co's wave divider (one SVG path sliding sideways) and
    /// quickrefs.com's highlight sweep (a gradient crossing a pill) loop
    /// forever and carry nothing to read or look at. A strip of logos does.
    #[test]
    fn a_marquee_needs_something_to_read_or_look_at() {
        let style = "@keyframes wave{0%{transform:translate(0)}100%{transform:translate(-50%)}}\
@keyframes sweep{0%{transform:translate(-120%)}100%{transform:translate(220%)}}\
.wave{animation:wave 12s linear infinite}\
.sweep{animation:sweep 3.6s ease-in-out infinite}";
        let (mut d, body) = page(style);
        let cta = d.add(Some(body), "section");
        d.add_text(cta, "Let us talk about your operation.");
        let wave = d.add(Some(cta), "svg");
        d.add_selector(wave, ".wave");
        let _path = d.add(Some(wave), "path");
        let pill = d.add(Some(body), "span");
        d.add_text(pill, "Human curation");
        let sweep = d.add(Some(pill), "span");
        d.add_selector(sweep, ".sweep");
        d.set_style(sweep, "backgroundImage", "linear-gradient(100deg, rgba(255, 255, 255, 0) 0%, rgba(255, 255, 255, 0.85) 50%, rgba(255, 255, 255, 0) 100%)");
        // A title on the looping drawing labels it; it paints nothing.
        let label = d.add(Some(wave), "title");
        d.add_text(label, "Decorative wave");
        // The usual seamless loop draws the path once and tiles it with `use`.
        let _tile = d.add(Some(wave), "use");
        // Labels the drawing carries hidden paint nothing either.
        for (prop, value) in [("display", "none"), ("visibility", "hidden"), ("opacity", "0")] {
            let hidden = d.add(Some(wave), "text");
            d.set_style(hidden, prop, value);
            d.add_text(hidden, "Hidden label");
        }
        assert!(details(&scan(&d), "marquee").is_empty());

        // What makes each one content: words in the track, an inline SVG
        // logo inside it, a picture painted as a background under it.
        for content in ["text", "svg", "background"] {
            let (mut d, body) = page(style);
            let band = d.add(Some(body), "div");
            let track = d.add(Some(band), "div");
            d.add_selector(track, ".wave");
            match content {
                "text" => {
                    d.add_text(track, "Trusted by teams at Acme and Globex");
                }
                "svg" => {
                    let logo = d.add(Some(track), "svg");
                    d.add_selector(logo, "img, picture, video, canvas, iframe, object, embed, svg, image, use");
                }
                _ => {
                    let tile = d.add(Some(track), "div");
                    d.add_selector(tile, "*");
                    d.set_style(tile, "backgroundImage", "url(\"logo.png\")");
                }
            }
            let snippets: Vec<String> = details(&scan(&d), "marquee").into_iter().map(|(_, s)| s).collect();
            assert_eq!(
                snippets,
                vec![".wave — infinite horizontal loop animation \"wave\"".to_string()],
                "{content}"
            );
        }
    }

    /// observations-1010 row 5 (zcad.ai 10137152, mypip.dev 10138126): a
    /// loop declared on a pseudo-element moves the pseudo-element. A
    /// `content: ""` gradient sheen panning across a banner with text in it
    /// carries nothing; a pseudo-element that generates the words is a
    /// ticker.
    #[test]
    fn a_pseudo_element_marquee_is_read_off_the_pseudo_element() {
        let build = |content: &str| {
            let style = ".ann::before{content:\"\";position:absolute;inset:0;animation:flow 6s linear infinite}\
.ticker::before{content:\"SALE • NEW • \";animation:flow 20s linear infinite}\
@keyframes flow{0%{transform:translateX(-48%)}100%{transform:translateX(48%)}}";
            let (mut d, body) = page(style);
            let banner = d.add(Some(body), "aside");
            d.add_selector(banner, ".ann");
            d.add_selector(banner, ".ticker");
            d.add_text(banner, "New: the spring release is out");
            d.set_pseudo_style(banner, "::before", "content", content);
            d.set_pseudo_style(banner, "::before", "animationName", "flow");
            d
        };
        let d = build("\"\"");
        assert!(details(&scan(&d), "marquee").is_empty());
        let d = build("\"SALE • NEW • \"");
        assert!(!details(&scan(&d), "marquee").is_empty());

        // A list asks each part's own pseudo-element: two empty sheens on
        // `::before` and `::after` of different hosts carry nothing, though
        // the second host's still `::before` holds words.
        let style = ".a::before, .b::after{content:\"\";animation:flow 6s linear infinite}\
@keyframes flow{0%{transform:translateX(-48%)}100%{transform:translateX(48%)}}";
        let (mut d, body) = page(style);
        let a = d.add(Some(body), "div");
        d.add_selector(a, ".a");
        d.set_pseudo_style(a, "::before", "content", "\"\"");
        d.set_pseudo_style(a, "::before", "animationName", "flow");
        let b = d.add(Some(body), "div");
        d.add_selector(b, ".b");
        d.set_pseudo_style(b, "::after", "content", "\"\"");
        d.set_pseudo_style(b, "::after", "animationName", "flow");
        d.set_pseudo_style(b, "::before", "content", "\"New\"");
        assert!(details(&scan(&d), "marquee").is_empty());
        // The twin: the moving `::after` itself generates words.
        d.set_pseudo_style(b, "::after", "content", "\"Ticker words\"");
        assert!(!details(&scan(&d), "marquee").is_empty());
    }

    /// freenet.de: `.md-header::after` drew one 3px stripe and it reported
    /// twice, once read off the element and once off the stylesheet.
    #[test]
    fn a_pseudo_stripe_its_host_already_reports_is_not_reported_from_the_stylesheet() {
        let style = ".md-header::after{content:\"\";position:absolute;left:0;bottom:0;width:100%;height:3px;background-color:#84bc34}";
        let build = |host_reports: bool| {
            let (mut d, body) = page(style);
            let header = d.add(Some(body), "div");
            d.add_selector(header, ".md-header");
            d.set_attr(header, "class", "md-header");
            d.set_rect(header, 0.0, 0.0, 1280.0, 90.0);
            if host_reports {
                for (p, v) in [
                    ("content", "\"\""),
                    ("position", "absolute"),
                    ("opacity", "1"),
                    ("display", "block"),
                    ("width", "1280px"),
                    ("height", "3px"),
                    ("top", "87px"),
                    ("right", "0px"),
                    ("bottom", "0px"),
                    ("left", "0px"),
                    ("backgroundColor", "rgb(132, 188, 52)"),
                ] {
                    d.set_pseudo_style(header, "::after", p, v);
                }
            }
            let out = scan(&d);
            let mut all: Vec<String> = details(&out, "side-tab").into_iter().map(|(_, s)| s).collect();
            all.sort();
            all
        };
        assert_eq!(
            build(true),
            vec!["div.md-header::after — absolute 3px pseudo-element stripe (bottom)".to_string()]
        );
        // With no element form on the host (the pseudo-element was not
        // readable there), the stylesheet form is the only report and stays.
        assert_eq!(
            build(false),
            vec![".md-header::after — absolute 3px pseudo-element stripe (bottom: 0)".to_string()]
        );
    }

    #[test]
    fn unfold_repeats_returns_every_element_without_folding_or_collapsing() {
        // Serde defaults unfoldRepeats to false and parses true.
        let bare: BrowserConfig = serde_json::from_str(r#"{"extensionMode":true}"#).unwrap();
        assert!(!bare.unfold_repeats);
        assert!(!serde_json::to_string(&bare).unwrap().contains("unfoldRepeats"));
        let unfolded_cfg: BrowserConfig =
            serde_json::from_str(r#"{"extensionMode":true,"unfoldRepeats":true}"#).unwrap();
        assert!(unfolded_cfg.unfold_repeats);

        // 1. low-contrast on repeated SAFE_TAGS (<p>) + non-SAFE_TAGS (<div>) + ignored copy.
        let mut d = FakeDom::new();
        let (_h, body) = d.with_page();
        d.set_style(body, "backgroundColor", "rgb(255, 255, 255)");
        let mut add_low_contrast = |tag: &str, text: &str, y: f64, ignored: bool| {
            let el = d.add(Some(body), tag);
            d.add_text(el, text);
            d.set_rect(el, 20.0, y, 220.0, 24.0);
            d.set_styles(
                el,
                &[
                    ("color", "rgb(187, 187, 187)"),
                    ("backgroundColor", "rgb(255, 255, 255)"),
                    ("fontSize", "14px"),
                    ("fontWeight", "400"),
                    ("display", "block"),
                    ("opacity", "1"),
                    ("visibility", "visible"),
                ],
            );
            d.el_mut(el).check_visibility = Some(true);
            if ignored {
                d.set_attr(el, "data-impeccable-ignore", "low-contrast");
            }
            el
        };
        let p1 = add_low_contrast("p", "First faded paragraph", 20.0, false);
        let p2 = add_low_contrast("p", "Second faded paragraph", 60.0, false);
        let p_ignored = add_low_contrast("p", "Waived faded paragraph", 100.0, true);
        let div1 = add_low_contrast("div", "First faded box", 140.0, false);
        let div2 = add_low_contrast("div", "Second faded box", 180.0, false);

        // Default (unfold_repeats = false): folds repeats into one "(and N more)" finding and populates collapsed.
        let folded = collect_browser_findings(&d, &BrowserConfig::default());
        let folded_lc: Vec<(ElId, String)> = details(&folded, "low-contrast");
        assert_eq!(folded_lc.len(), 1, "{folded_lc:?}");
        assert!(folded_lc[0].1.contains(" (and 3 more)"), "{folded_lc:?}");
        assert!(!folded.collapsed.is_empty(), "folded scan tracks collapsed elements");

        // Unfolded (unfold_repeats = true): every non-ignored element reports its own finding, no "(and N more)", empty collapsed.
        let unfolded = collect_browser_findings(
            &d,
            &BrowserConfig {
                extension_mode: true,
                unfold_repeats: true,
                ..Default::default()
            },
        );
        let unfolded_lc: Vec<(ElId, String)> = details(&unfolded, "low-contrast");
        let unfolded_els: Vec<ElId> = unfolded_lc.iter().map(|(el, _)| *el).collect();
        assert_eq!(unfolded_els, vec![p1, p2, div1, div2], "{unfolded_lc:?}");
        assert!(!unfolded_els.contains(&p_ignored), "inline ignore must still apply");
        assert!(
            unfolded_lc.iter().all(|(_, s)| !s.contains(" (and ")),
            "unfolded details must never fold: {unfolded_lc:?}"
        );
        assert!(unfolded.collapsed.is_empty(), "unfolded scan returns no collapsed elements");

        // 2. nested-cards: two inner cards in one outer panel unfold to both inner cards.
        let mut nd = FakeDom::new();
        let (_h, nbody) = nd.with_page();
        let make_card = |dom: &mut FakeDom, parent: ElId, x: f64, y: f64, w: f64, h: f64| {
            let el = dom.add(Some(parent), "div");
            dom.set_rect(el, x, y, w, h);
            dom.set_styles(
                el,
                &[
                    ("display", "block"),
                    ("backgroundColor", "rgb(255, 255, 255)"),
                    ("borderTopWidth", "1px"),
                    ("borderRightWidth", "1px"),
                    ("borderBottomWidth", "1px"),
                    ("borderLeftWidth", "1px"),
                    ("borderTopStyle", "solid"),
                    ("borderRightStyle", "solid"),
                    ("borderBottomStyle", "solid"),
                    ("borderLeftStyle", "solid"),
                    ("borderTopColor", "rgb(220, 220, 220)"),
                    ("borderRightColor", "rgb(220, 220, 220)"),
                    ("borderBottomColor", "rgb(220, 220, 220)"),
                    ("borderLeftColor", "rgb(220, 220, 220)"),
                    ("borderRadius", "12px"),
                    ("paddingTop", "16px"),
                    ("paddingBottom", "16px"),
                    ("paddingLeft", "16px"),
                    ("paddingRight", "16px"),
                    ("boxShadow", "0px 2px 8px rgba(0, 0, 0, 0.1)"),
                ],
            );
            dom.el_mut(el).check_visibility = Some(true);
            el
        };
        let outer = make_card(&mut nd, nbody, 20.0, 20.0, 600.0, 400.0);
        let inner1 = make_card(&mut nd, outer, 40.0, 40.0, 240.0, 140.0);
        let inner2 = make_card(&mut nd, outer, 320.0, 40.0, 240.0, 140.0);
        nd.add_text(inner1, "Inner card one content");
        nd.add_text(inner2, "Inner card two content");

        let nc_folded = details(&collect_browser_findings(&nd, &BrowserConfig::default()), "nested-cards");
        assert_eq!(nc_folded.len(), 1, "{nc_folded:?}");
        assert!(nc_folded[0].1.contains(" (and 1 more)"), "{nc_folded:?}");

        let nc_unfolded = details(
            &collect_browser_findings(
                &nd,
                &BrowserConfig {
                    extension_mode: true,
                    unfold_repeats: true,
                    ..Default::default()
                },
            ),
            "nested-cards",
        );
        assert_eq!(nc_unfolded.len(), 2, "{nc_unfolded:?}");
        assert_eq!(nc_unfolded[0].0, inner1);
        assert_eq!(nc_unfolded[1].0, inner2);
        assert!(nc_unfolded.iter().all(|(_, s)| !s.contains(" (and ")), "{nc_unfolded:?}");

        // 3. design-system-* checks report on every offending element when unfolded,
        // while keeping page-level Google Fonts checks deduplicated.
        let mut dsd = FakeDom::new();
        let (ds_head, ds_body) = dsd.with_page();
        let link = dsd.add(Some(ds_head), "link");
        dsd.set_attr(link, "href", "https://fonts.googleapis.com/css2?family=Comic+Sans+MS");
        dsd.add_selector(link, "link[href*=\"fonts.googleapis.com/css\"]");
        let add_ds_el = |dom: &mut FakeDom, text: &str, y: f64| {
            let el = dom.add(Some(ds_body), "p");
            dom.add_text(el, text);
            dom.set_rect(el, 20.0, y, 220.0, 28.0);
            dom.set_styles(
                el,
                &[
                    ("fontFamily", "Comic Sans MS, cursive"),
                    ("color", "rgb(255, 0, 0)"),
                    ("backgroundColor", "rgba(0, 0, 0, 0)"),
                    ("borderTopWidth", "0px"),
                    ("borderRightWidth", "0px"),
                    ("borderBottomWidth", "0px"),
                    ("borderLeftWidth", "0px"),
                    ("outlineWidth", "0px"),
                    ("borderRadius", "3px 3px"),
                ],
            );
            dom.el_mut(el).check_visibility = Some(true);
            el
        };
        let ds1 = add_ds_el(&mut dsd, "First drift", 20.0);
        let ds2 = add_ds_el(&mut dsd, "Second drift", 60.0);
        let ds_raw = serde_json::json!({
            "present": true,
            "hasFonts": true, "allowedFonts": ["Inter"],
            "hasColors": true, "allowedColors": [{ "r": 10, "g": 20, "b": 30 }],
            "hasRadii": true, "allowedRadii": [8], "hasPillRadius": false
        });
        let ds_folded = collect_browser_findings(
            &dsd,
            &BrowserConfig {
                extension_mode: true,
                design_system: Some(ds_raw.clone()),
                ..Default::default()
            },
        );
        assert_eq!(details(&ds_folded, "design-system-font").len(), 1);
        assert_eq!(details(&ds_folded, "design-system-color").len(), 1);
        assert_eq!(details(&ds_folded, "design-system-radius").len(), 1);

        let ds_unfolded = collect_browser_findings(
            &dsd,
            &BrowserConfig {
                extension_mode: true,
                design_system: Some(ds_raw),
                unfold_repeats: true,
                ..Default::default()
            },
        );
        assert_eq!(
            details(&ds_unfolded, "design-system-font").iter().map(|(el, _)| *el).collect::<Vec<_>>(),
            vec![ds1, ds2]
        );
        assert_eq!(
            details(&ds_unfolded, "design-system-color").iter().map(|(el, _)| *el).collect::<Vec<_>>(),
            vec![ds1, ds2]
        );
        assert_eq!(
            details(&ds_unfolded, "design-system-radius").iter().map(|(el, _)| *el).collect::<Vec<_>>(),
            vec![ds1, ds2]
        );
        assert!(
            ds_unfolded.page_level.iter().all(|f| f.type_ != "design-system-font"),
            "Google Fonts page-level check stays deduped when elements already reported the font"
        );
    }

    #[test]
    fn pulsing_dot_skips_active_loaders_and_three_dot_groups_but_keeps_status_dots() {
        let style_dot = |d: &mut FakeDom, el: ElId, sel: &str| {
            d.add_selector(el, sel);
            d.set_rect(el, 20.0, 20.0, 6.0, 6.0);
            d.set_style(el, "display", "inline-block");
            d.set_style(el, "visibility", "visible");
            d.set_style(el, "opacity", "1");
            d.set_style(el, "backgroundColor", "rgb(34, 197, 94)");
            d.set_style(el, "animationName", "pulse");
            d.set_style(el, "animationIterationCount", "infinite");
        };

        // 1. Three-dot loader inside `role="status" aria-busy="true"` -> silent.
        let (mut d1, body1) = page(
            ".dots i{width:6px;height:6px;border-radius:50%;animation:pulse 1.2s infinite}@keyframes pulse{0%,100%{opacity:1}50%{opacity:.2}}",
        );
        let status1 = d1.add(Some(body1), "div");
        d1.set_attr(status1, "role", "status");
        d1.set_attr(status1, "aria-busy", "true");
        let wrap1 = d1.add(Some(status1), "span");
        d1.set_attr(wrap1, "class", "dots");
        d1.set_attr(wrap1, "aria-hidden", "true");
        for _ in 0..3 {
            let dot = d1.add(Some(wrap1), "i");
            style_dot(&mut d1, dot, ".dots i");
        }
        assert!(
            details(&scan(&d1), "pulsing-dot").is_empty(),
            "3-dot aria-busy loader should not flag: {:?}",
            details(&scan(&d1), "pulsing-dot")
        );

        // 2. Bare 3-dot loader `<span class="dots"><i></i><i></i><i></i></span>`
        // without `aria-busy` -> still silent.
        let (mut d2, body2) = page(
            ".dots i{width:6px;height:6px;border-radius:50%;animation:pulse 1.2s infinite}@keyframes pulse{0%,100%{opacity:1}50%{opacity:.2}}",
        );
        let mid2 = d2.add(Some(body2), "div");
        d2.set_attr(mid2, "class", "mid");
        let wrap2 = d2.add(Some(mid2), "span");
        d2.set_attr(wrap2, "class", "dots");
        for _ in 0..3 {
            let dot = d2.add(Some(wrap2), "i");
            style_dot(&mut d2, dot, ".dots i");
        }
        assert!(
            details(&scan(&d2), "pulsing-dot").is_empty(),
            "bare 3-dot loader should not flag: {:?}",
            details(&scan(&d2), "pulsing-dot")
        );

        // 3. Single dot inside `role="progressbar"` -> silent.
        let (mut d3, body3) = page(
            ".busy-dot{width:8px;height:8px;border-radius:50%;animation:pulse 1.2s infinite}@keyframes pulse{0%,100%{opacity:1}50%{opacity:.2}}",
        );
        let prog3 = d3.add(Some(body3), "div");
        d3.set_attr(prog3, "role", "progressbar");
        let dot3 = d3.add(Some(prog3), "span");
        d3.set_attr(dot3, "class", "busy-dot");
        style_dot(&mut d3, dot3, ".busy-dot");
        assert!(
            details(&scan(&d3), "pulsing-dot").is_empty(),
            "progressbar dot should not flag: {:?}",
            details(&scan(&d3), "pulsing-dot")
        );

        // 4. Lone decorative pulsing dot inside `role="status"` without
        // `aria-busy="true"` -> MUST STILL FLAG.
        let (mut d4, body4) = page(
            ".live-dot{width:8px;height:8px;border-radius:50%;animation:pulse 2s infinite}@keyframes pulse{0%,100%{opacity:1}50%{opacity:.3}}",
        );
        let status4 = d4.add(Some(body4), "div");
        d4.set_attr(status4, "role", "status");
        let dot4 = d4.add(Some(status4), "span");
        d4.set_attr(dot4, "class", "live-dot");
        style_dot(&mut d4, dot4, ".live-dot");
        assert!(
            !details(&scan(&d4), "pulsing-dot").is_empty(),
            "lone decorative status dot without aria-busy must still flag"
        );

        // 5. Same selector used on BOTH a 3-dot loader AND a lone status dot ->
        // MUST STILL FLAG because not every matched element is a loader.
        let (mut d5, body5) = page(
            ".dot{width:8px;height:8px;border-radius:50%;animation:pulse 1.5s infinite}@keyframes pulse{0%,100%{opacity:1}50%{opacity:.3}}",
        );
        let wrap5 = d5.add(Some(body5), "span");
        for _ in 0..3 {
            let dot = d5.add(Some(wrap5), "i");
            d5.set_attr(dot, "class", "dot");
            style_dot(&mut d5, dot, ".dot");
        }
        let lone5 = d5.add(Some(body5), "span");
        d5.set_attr(lone5, "class", "dot");
        style_dot(&mut d5, lone5, ".dot");
        assert!(
            !details(&scan(&d5), "pulsing-dot").is_empty(),
            "mixed selector matching both a 3-dot loader and a lone dot must still flag"
        );

        // 6. Three sibling elements that contain child nodes (e.g. icons) are not
        // empty dot loaders -> MUST STILL FLAG.
        let (mut d6, body6) = page(
            ".orb{width:10px;height:10px;border-radius:50%;animation:pulse 1.5s infinite}@keyframes pulse{0%,100%{opacity:1}50%{opacity:.3}}",
        );
        let row6 = d6.add(Some(body6), "div");
        for _ in 0..3 {
            let orb = d6.add(Some(row6), "span");
            d6.set_attr(orb, "class", "orb");
            d6.add(Some(orb), "svg");
            style_dot(&mut d6, orb, ".orb");
        }
        assert!(
            !details(&scan(&d6), "pulsing-dot").is_empty(),
            "3 sibling wrappers containing child elements must not be treated as empty loader dots"
        );

        // 7. Tailwind `animate-pulse` dot inside `aria-busy="true"` -> silent.
        let (mut d7, body7) = page("");
        d7.html_for_patterns = r#"<html><head></head><body><div aria-busy="true"><span class="animate-pulse w-2 h-2 rounded-full"></span></div></body></html>"#.to_string();
        let busy7 = d7.add(Some(body7), "div");
        d7.set_attr(busy7, "aria-busy", "true");
        let dot7 = d7.add(Some(busy7), "span");
        d7.set_attr(dot7, "class", "animate-pulse w-2 h-2 rounded-full");
        assert!(
            details(&scan(&d7), "pulsing-dot").is_empty(),
            "Tailwind loader inside aria-busy should not flag: {:?}",
            details(&scan(&d7), "pulsing-dot")
        );

        // 8. Tailwind bare 3-dot loader -> silent.
        let (mut d8, body8) = page("");
        d8.html_for_patterns = r#"<html><head></head><body><span class="dots"><i class="animate-pulse w-1.5 h-1.5 rounded-full"></i><i class="animate-pulse w-1.5 h-1.5 rounded-full"></i><i class="animate-pulse w-1.5 h-1.5 rounded-full"></i></span></body></html>"#.to_string();
        let wrap8 = d8.add(Some(body8), "span");
        d8.set_attr(wrap8, "class", "dots");
        for _ in 0..3 {
            let dot = d8.add(Some(wrap8), "i");
            d8.set_attr(dot, "class", "animate-pulse w-1.5 h-1.5 rounded-full");
        }
        assert!(
            details(&scan(&d8), "pulsing-dot").is_empty(),
            "Tailwind bare 3-dot loader should not flag: {:?}",
            details(&scan(&d8), "pulsing-dot")
        );

        // 9. Tailwind lone decorative dot -> MUST STILL FLAG.
        let (mut d9, body9) = page("");
        d9.html_for_patterns = r#"<html><head></head><body><div role="status"><span class="animate-pulse w-2 h-2 rounded-full"></span> Online</div></body></html>"#.to_string();
        let status9 = d9.add(Some(body9), "div");
        d9.set_attr(status9, "role", "status");
        let dot9 = d9.add(Some(status9), "span");
        d9.set_attr(dot9, "class", "animate-pulse w-2 h-2 rounded-full");
        assert!(
            !details(&scan(&d9), "pulsing-dot").is_empty(),
            "Tailwind lone decorative dot must still flag"
        );
    }
}
