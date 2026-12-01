//! Semantic safety guards guaranteeing ZERO false removals.
//!
//! Every rewrite MUST pass its guard check before an edit is emitted.
//! Any finding that cannot be proven safe is skipped with an explicit reason.

use impeccable_html::dom::StaticElement;

/// Split an identifier string (selector, class list, id, aria-label) into
/// lowercased alphanumeric tokens separated by punctuation/whitespace/camelCase.
pub fn ident_tokens(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = raw.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii_alphanumeric() {
            // Split camelCase boundary (e.g. `brandLogo` -> `brand`, `logo`).
            if c.is_ascii_uppercase()
                && !cur.is_empty()
                && chars
                    .get(i.saturating_sub(1))
                    .is_some_and(|p| p.is_ascii_lowercase())
            {
                out.push(std::mem::take(&mut cur));
            }
            cur.push(c.to_ascii_lowercase());
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn has_any_token(raw: &str, words: &[&str]) -> bool {
    let tokens = ident_tokens(raw);
    tokens.iter().any(|t| words.contains(&t.as_str()))
}

pub fn has_any_substring_ci(raw: &str, needles: &[&str]) -> bool {
    let lower = raw.to_ascii_lowercase();
    needles.iter().any(|n| lower.contains(n))
}

// ─── Brand / Logo guard (gradient-text, dark-glow, extreme-negative-tracking) ─

const BRAND_WORDS: &[&str] = &[
    "logo",
    "brand",
    "wordmark",
    "logotype",
    "brandmark",
    "emblem",
    "monogram",
    "crest",
    "trademark",
];

pub fn selector_is_brand_mark(selector: &str) -> bool {
    has_any_token(selector, BRAND_WORDS)
        || has_any_substring_ci(selector, &["navbar-brand", "site-title", "site-name", "site-brand"])
}

pub fn element_is_brand_mark(el: &StaticElement<'_>) -> bool {
    let mut cur = Some(*el);
    for _ in 0..4 {
        let Some(node) = cur else { break };
        for attr in ["class", "id", "aria-label", "data-testid", "data-role"] {
            if let Some(v) = node.get_attribute(attr) {
                if selector_is_brand_mark(v) {
                    return true;
                }
            }
        }
        // `<header><a href="/">Brand</a></header>` or `<nav><a href="/">Brand</a></nav>`
        if node.tag_lower() == "a"
            && matches!(node.get_attribute("href"), Some("/" | "#" | "#top"))
            && node.closest("header, nav").is_some()
        {
            return true;
        }
        cur = node.parent_element();
    }
    false
}

// ─── Meaningful border guard (side-tab, border-accent-on-rounded) ─────────────

const MEANINGFUL_BORDER_WORDS: &[&str] = &[
    // Blockquotes / callouts
    "blockquote",
    "quote",
    "pullquote",
    "cite",
    "callout",
    "admonition",
    "tip",
    "notice",
    "aside",
    // Status / alerts / severity
    "alert",
    "error",
    "danger",
    "crit",
    "critical",
    "warn",
    "warning",
    "degraded",
    "success",
    "status",
    "toast",
    "incident",
    "severity",
    "fault",
    // Active / selected / navigation / tabs / timelines
    "active",
    "current",
    "selected",
    "sel",
    "tab",
    "tablist",
    "nav",
    "sidebar",
    "menu",
    "step",
    "timeline",
    "tree",
    "thread",
    "reply",
    // Circular / spinner / orbit rings
    "spinner",
    "spin",
    "loader",
    "loading",
    "orbit",
    "ring",
    "avatar",
    "circle",
    "dot",
];

const MEANINGFUL_BORDER_TAGS: &[&str] = &[
    "blockquote",
    "tr",
    "td",
    "th",
    "thead",
    "tbody",
    "table",
    "nav",
    "aside",
    "progress",
    "meter",
    "kbd",
    "button",
    "input",
    "select",
    "textarea",
    "code",
    "pre",
];

pub fn selector_is_meaningful_border(selector: &str) -> Option<&'static str> {
    let lower = selector.to_ascii_lowercase();
    if has_any_token(
        &lower,
        &[
            "kbd", "button", "input", "select", "textarea", "code", "pre",
            "select2", "chosen", "dropdown", "combobox", "listbox", "popover", "tooltip",
            "rtl", "arrow", "caret", "chevron", "handle", "resize", "splitter", "gutter",
        ],
    ) {
        return Some("meaningful control, keycap, or code element border");
    }
    if has_any_token(&lower, &["blockquote", "quote", "pullquote", "cite", "callout", "admonition", "tip", "notice"]) {
        return Some("meaningful callout or blockquote border");
    }
    if has_any_token(&lower, &["alert", "error", "danger", "crit", "critical", "warn", "warning", "degraded", "success", "status", "toast", "incident", "severity", "fault", "topo", "node", "edge"]) {
        return Some("meaningful status, alert, or diagram node border");
    }
    if has_any_token(&lower, &["active", "current", "selected", "sel", "tab", "tablist", "nav", "sidebar", "menu", "step", "timeline", "tree", "thread", "reply", "target", "flash", "highlight", "lit", "divider", "sep", "separator"])
        || lower.contains("aria-selected")
        || lower.contains("aria-current")
        || lower.contains(":focus")
    {
        return Some("meaningful active/selection/navigation indicator");
    }
    if has_any_token(&lower, &["tr", "td", "th", "tbody", "thead", "table", "cell"])
        || lower.contains(".row-")
        || lower.contains("-row")
    {
        return Some("table row or cell indicator");
    }
    if has_any_token(&lower, &["spinner", "spin", "loader", "loading", "orbit", "ring", "avatar", "circle", "dot"]) {
        return Some("circular or spinner border");
    }
    None
}

pub fn element_is_meaningful_border(el: &StaticElement<'_>) -> Option<&'static str> {
    let tag = el.tag_lower();
    if MEANINGFUL_BORDER_TAGS.contains(&tag.as_str()) {
        return Some("meaningful semantic element border");
    }
    if let Some(role) = el.get_attribute("role") {
        let r = role.to_ascii_lowercase();
        if matches!(
            r.as_str(),
            "alert" | "status" | "alertdialog" | "log" | "tab" | "tablist" | "navigation" | "progressbar" | "meter"
        ) {
            return Some("meaningful ARIA role border");
        }
    }
    if el.get_attribute("aria-live").is_some()
        || el.get_attribute("aria-selected").is_some()
        || el.get_attribute("aria-current").is_some()
    {
        return Some("meaningful ARIA state border");
    }
    if el.closest("nav, blockquote, table, [role=\"alert\"], [role=\"status\"], [role=\"tablist\"]").is_some() {
        return Some("border inside nav, blockquote, table, or alert context");
    }
    for attr in ["class", "id", "aria-label"] {
        if let Some(v) = el.get_attribute(attr) {
            if let Some(reason) = selector_is_meaningful_border(v) {
                return Some(reason);
            }
            if has_any_token(v, MEANINGFUL_BORDER_WORDS) {
                return Some("meaningful border class/id");
            }
        }
    }
    None
}

pub fn is_circular_radius_value(val: &str) -> bool {
    let lower = val.trim().to_ascii_lowercase();
    if lower == "50%" || lower == "100%" || lower.contains("999px") || lower.contains("9999px") {
        return true;
    }
    if let Some(px) = lower.strip_suffix("px").and_then(|s| s.trim().parse::<f64>().ok()) {
        if px >= 500.0 {
            return true;
        }
    }
    false
}

// ─── Glow / Shadow guard (dark-glow) ──────────────────────────────────────────

pub fn selector_is_focus_state(selector: &str) -> bool {
    let lower = selector.to_ascii_lowercase();
    lower.contains(":focus")
}

pub fn selector_is_status_indicator(selector: &str) -> bool {
    has_any_token(
        selector,
        &[
            "dot", "led", "indicator", "status", "live", "online", "presence", "recording",
            "signal", "caret", "cursor", "spinner", "loader",
        ],
    )
}

pub fn element_is_protected_glow(el: &StaticElement<'_>) -> Option<&'static str> {
    if element_is_brand_mark(el) {
        return Some("brand or logo mark treatment");
    }
    if let Some(role) = el.get_attribute("role") {
        if matches!(role.to_ascii_lowercase().as_str(), "status" | "alert" | "progressbar") {
            return Some("status or alert indicator");
        }
    }
    if el.get_attribute("aria-live").is_some() {
        return Some("live status indicator");
    }
    for attr in ["class", "id", "aria-label"] {
        if let Some(v) = el.get_attribute(attr) {
            if selector_is_status_indicator(v) {
                return Some("status or indicator element");
            }
        }
    }
    let style = el.style();
    let w = style.get("width").and_then(|s| s.trim().strip_suffix("px")).and_then(|n| n.parse::<f64>().ok());
    let h = style.get("height").and_then(|s| s.trim().strip_suffix("px")).and_then(|n| n.parse::<f64>().ok());
    if let (Some(w), Some(h)) = (w, h) {
        if w > 0.0 && h > 0.0 && w <= 16.0 && h <= 16.0 {
            return Some("small indicator element (<=16px)");
        }
    }
    None
}

// ─── Radial glow / texture / surface guards ───────────────────────────────────

const ILLUSTRATIVE_SURFACE_WORDS: &[&str] = &[
    "illustration",
    "artwork",
    "canvas",
    "chart",
    "graph",
    "map",
    "avatar",
    "logo",
    "brand",
    "mockup",
    "preview",
    "swatch",
    "picker",
    "diagram",
    "dither",
    "texture",
    "halftone",
    "emblem",
    "masked",
    "topology",
    "stage",
    "viewport",
    "workspace",
    "blueprint",
    "editor",
    "node",
];

pub fn selector_is_illustrative_gradient(selector: &str) -> bool {
    has_any_token(selector, ILLUSTRATIVE_SURFACE_WORDS)
        || selector_is_section_modifier_or_control(selector)
}

/// Section/surface modifier variants (`--tint`, `--mint`, `[data-surface=...]`)
/// and interactive range/slider thumbs must never be flattened by radial-glow rules.
pub fn selector_is_section_modifier_or_control(selector: &str) -> bool {
    let lower = selector.to_ascii_lowercase();
    if lower.contains("--tint")
        || lower.contains("--mint")
        || lower.contains("--warm")
        || lower.contains("--cool")
        || lower.contains("--alt")
        || lower.contains("--muted")
        || lower.contains("--soft")
        || lower.contains("--subtle")
        || lower.contains("--surface")
        || lower.contains("--band")
        || lower.contains("--theme")
        || lower.contains("--variant")
        || lower.contains("[data-theme")
        || lower.contains("[data-surface")
        || lower.contains("[data-variant")
    {
        return true;
    }
    has_any_token(
        &lower,
        &[
            "slider", "range", "thumb", "knob", "scrubber", "handle", "ember",
            "meter", "gauge", "progress", "dial", "track",
        ],
    )
}

pub fn element_is_slider_or_section_modifier(el: &StaticElement<'_>) -> bool {
    if el.closest("input[type=\"range\"], [role=\"slider\"], [role=\"progressbar\"], [role=\"meter\"]").is_some() {
        return true;
    }
    if let Some(style) = el.get_attribute("style") {
        let lower = style.to_ascii_lowercase();
        // Slider thumb positioned dynamically along a percentage track (`left: 31.6%`).
        if (lower.contains("left:") || lower.contains("right:")) && lower.contains('%') {
            return true;
        }
    }
    for attr in ["class", "id", "aria-label", "data-theme", "data-surface", "data-variant"] {
        if let Some(v) = el.get_attribute(attr) {
            if selector_is_section_modifier_or_control(v) {
                return true;
            }
        }
    }
    false
}

/// Giant watermark / pattern / ghost text fills (`background-clip: text` with
/// dot-matrix or giant `cqw`/`vw` display watermark) must never be turned into
/// solid ink.
pub fn selector_is_watermark_text(selector: &str) -> bool {
    has_any_token(
        selector,
        &["watermark", "mark", "ghost", "backdrop", "ornament", "bgtext", "displaymark"],
    ) || has_any_substring_ci(selector, &["-mark", "_mark", "bg-text", "back-text"])
}

pub fn element_is_watermark_text(el: &StaticElement<'_>) -> bool {
    if el.get_attribute("aria-hidden").is_some_and(|v| v.eq_ignore_ascii_case("true")) {
        return true;
    }
    for attr in ["class", "id", "aria-label"] {
        if let Some(v) = el.get_attribute(attr) {
            if selector_is_watermark_text(v) {
                return true;
            }
        }
    }
    false
}

const FUNCTIONAL_GRID_WORDS: &[&str] = &[
    "canvas",
    "blueprint",
    "map",
    "chart",
    "graph",
    "editor",
    "artboard",
    "board",
    "ruler",
    "measure",
    "cad",
    "diagram",
    "stage",
    "viewport",
    "workspace",
    "whiteboard",
    "spreadsheet",
    "topology",
];

pub fn selector_is_functional_grid(selector: &str) -> bool {
    has_any_token(selector, FUNCTIONAL_GRID_WORDS)
}

pub fn element_is_functional_grid(el: &StaticElement<'_>) -> bool {
    if matches!(
        el.get_attribute("role").map(|r| r.to_ascii_lowercase()).as_deref(),
        Some("application" | "grid" | "img")
    ) {
        return true;
    }
    for attr in ["class", "id", "aria-label"] {
        if let Some(v) = el.get_attribute(attr) {
            if selector_is_functional_grid(v) {
                return true;
            }
        }
    }
    false
}

const FUNCTIONAL_STRIPE_WORDS: &[&str] = &[
    "progress",
    "progressbar",
    "meter",
    "gauge",
    "ring",
    "loading",
    "loader",
    "skeleton",
    "shimmer",
    "warning",
    "danger",
    "caution",
    "hazard",
    "chart",
    "graph",
    "spark",
    "donut",
    "pie",
    "plot",
    "stat",
    "kpi",
    "metric",
    "legend",
    "swatch",
    "canvas",
    "diagram",
    "mask",
    "masked",
    "dither",
    "st",
    "badge",
    "pill",
    "tag",
    "chip",
    "hatch",
    "unres",
    "open",
    "closed",
    "pending",
    "unknown",
    "placeholder",
    "photo",
    "image",
    "img",
    "ruler",
    "fill",
    "bar",
    // Timeline connectors & dividers
    "timeline",
    "connector",
    "divider",
    "dashed",
    "rail",
    "track",
    "axis",
    "line",
    "sep",
    "separator",
    // Ad-slot / reserved-space hatching
    "ad",
    "ads",
    "advert",
    "advertisement",
    "sponsor",
    "sponsored",
    "adslot",
    "slot",
    "dfp",
    "gpt",
    "adsense",
];

pub fn selector_is_functional_stripes(selector: &str) -> bool {
    has_any_token(selector, FUNCTIONAL_STRIPE_WORDS)
        || has_any_substring_ci(selector, &["ad-slot", "ad_slot", "ad-unit", "ad-box", "ad-wrap", "google_ads"])
}

pub fn element_is_functional_stripes(el: &StaticElement<'_>) -> bool {
    if matches!(el.tag_lower().as_str(), "progress" | "meter" | "svg" | "canvas")
        || matches!(
            el.get_attribute("role").map(|r| r.to_ascii_lowercase()).as_deref(),
            Some("progressbar" | "meter" | "alert" | "img" | "region")
        )
    {
        return true;
    }
    if el.closest("svg, [role=\"progressbar\"], [role=\"meter\"]").is_some() {
        return true;
    }
    // Check element and up to 3 ancestors (catches hatches inside chart/progress/ad/timeline widgets).
    let mut cur = Some(*el);
    for _ in 0..4 {
        let Some(node) = cur else { break };
        for attr in ["class", "id", "aria-label", "data-ad", "data-slot", "data-testid"] {
            if let Some(v) = node.get_attribute(attr) {
                if selector_is_functional_stripes(v) {
                    return true;
                }
            }
        }
        cur = node.parent_element();
    }
    false
}

// ─── Motion guards (bounce-easing, pulsing-dot, blinking-cursor) ──────────────

const LIVE_DOT_WORDS: &[&str] = &[
    "live",
    "online",
    "presence",
    "recording",
    "rec",
    "connected",
    "streaming",
    "realtime",
    "status",
    "loading",
    "skeleton",
    "active",
    "console",
    "terminal",
    "activity",
    "health",
    "operational",
    "uptime",
    "monitor",
    "running",
    "working",
    "processing",
    "agent",
    "typing",
    "sync",
    "syncing",
    "listening",
    "node",
    "nodes",
    "heartbeat",
    "signal",
];

const LIVE_DOT_TEXT_TERMS: &[&str] = &[
    "live",
    "online",
    "active",
    "running",
    "connected",
    "recording",
    "streaming",
    "listening",
    "syncing",
    "typing",
    "working",
    "processing",
    "operational",
    "uptime",
    "status",
    "nodes",
    "node",
    "healthy",
    "available",
    "open now",
    "in progress",
    "real-time",
    "realtime",
    "now playing",
    "on air",
    "claude code",
];

pub fn selector_is_live_status_dot(selector: &str) -> bool {
    has_any_token(selector, LIVE_DOT_WORDS)
}

pub fn text_implies_live_status(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let trimmed = lower.trim();
    if trimmed.is_empty() || trimmed.len() > 120 {
        return false;
    }
    // Check whole-word tokens and multi-word phrases.
    let tokens = ident_tokens(trimmed);
    for term in LIVE_DOT_TEXT_TERMS {
        if term.contains(' ') || term.contains('-') {
            if trimmed.contains(term) {
                return true;
            }
        } else if tokens.iter().any(|t| t == term) {
            return true;
        }
    }
    false
}

pub fn element_is_live_status_dot(el: &StaticElement<'_>) -> bool {
    if el.closest("[role=\"status\"], [role=\"alert\"], [aria-live]").is_some() {
        return true;
    }
    let mut cur = Some(*el);
    for depth in 0..4 {
        let Some(node) = cur else { break };
        for attr in ["class", "id", "aria-label", "title", "data-testid"] {
            if let Some(v) = node.get_attribute(attr) {
                if selector_is_live_status_dot(v) {
                    return true;
                }
            }
        }
        // Inspect neighboring / enclosing badge text (parent and grandparent containers
        // up to 120 chars) so dots beside "LIVE", "2 nodes", "Online", etc. are protected.
        if depth >= 1 && depth <= 2 {
            let txt = node.text_content();
            if text_implies_live_status(&txt) {
                return true;
            }
        }
        cur = node.parent_element();
    }
    false
}

const LOADER_WORDS: &[&str] = &["spinner", "loader", "loading", "sk", "preload", "scroll"];

pub fn selector_is_loader(selector: &str) -> bool {
    has_any_token(selector, LOADER_WORDS)
}

const TERMINAL_WORDS: &[&str] = &["terminal", "console", "shell", "cli", "editor", "repl", "code", "prompt"];

pub fn element_is_terminal_or_code(el: &StaticElement<'_>) -> bool {
    if el.closest("code, pre, kbd, samp, input, textarea, [contenteditable]").is_some() {
        return true;
    }
    let mut cur = Some(*el);
    for _ in 0..4 {
        let Some(node) = cur else { break };
        for attr in ["class", "id", "aria-label"] {
            if let Some(v) = node.get_attribute(attr) {
                if has_any_token(v, TERMINAL_WORDS) {
                    return true;
                }
            }
        }
        cur = node.parent_element();
    }
    false
}

// ─── Eyebrow & Kicker safety proof ────────────────────────────────────────────

const BOILERPLATE_EYEBROWS: &[&str] = &[
    // Hero eyebrow / pill boilerplate
    "ai-powered platform",
    "ai powered platform",
    "ai-powered",
    "ai powered",
    "next-gen platform",
    "next gen platform",
    "next-generation platform",
    "next generation platform",
    "next-gen",
    "next gen",
    "next generation",
    "modern platform",
    "the platform",
    "our platform",
    "platform",
    "introducing",
    "welcome",
    "new",
    "what's new",
    "whats new",
    "announcement",
    "built for teams",
    "built for speed",
    "built for scale",
    "built for developers",
    "powered by ai",
    "modern workflow",
    // Section kicker boilerplate
    "features",
    "our features",
    "key features",
    "core features",
    "capabilities",
    "core capabilities",
    "how it works",
    "overview",
    "solutions",
    "our solutions",
    "why us",
    "why choose us",
    "the problem",
    "the solution",
    "get started",
    "getting started",
    "testimonials",
    "what people say",
    "trusted by",
    "integrations",
    "workflow",
    "the workflow",
    "architecture",
    "under the hood",
    "faq",
    "frequently asked questions",
    "pricing",
    "plans",
    "about",
    "about us",
    "our story",
    "resources",
    "explore",
    "highlights",
    "benefits",
    "key benefits",
    "use cases",
    "case studies",
    "customers",
    "documentation",
    "docs",
    "security",
];

const REPEATED_GENERIC_LABELS: &[&str] = &["guide", "section", "topic", "module", "overview", "chapter"];

const STOP_WORDS: &[&str] = &[
    "the", "our", "your", "this", "that", "for", "and", "with", "from", "into", "about", "new", "all",
];

fn normalize_label_text(text: &str) -> String {
    let trimmed = text
        .trim()
        .trim_matches(|c: char| matches!(c, '•' | '·' | '✦' | '★' | '—' | '–' | '-' | ':' | '→' | '›'));
    trimmed
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn content_words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .map(|w| w.to_ascii_lowercase())
        .filter(|w| w.len() >= 3 && !STOP_WORDS.contains(&w.as_str()))
        .collect()
}

/// Check if an eyebrow/kicker text contains factual/metadata signals that forbid
/// mechanical deletion.
pub fn eyebrow_factual_reason(text: &str) -> Option<&'static str> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some("empty eyebrow text");
    }
    if trimmed.contains('{') || trimmed.contains('}') {
        return Some("dynamic template expression");
    }
    if trimmed.chars().any(|c| c.is_ascii_digit()) {
        return Some("contains numeric/version/date metadata");
    }
    if trimmed.chars().any(|c| {
        matches!(
            c,
            '·' | '•' | '|' | '/' | '$' | '€' | '£' | '¥' | '%' | '@' | '#' | '©' | '®' | '™' | '&' | '+'
        )
    }) {
        return Some("contains structured metadata separator or symbol");
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("by ") {
        return Some("author byline metadata");
    }
    None
}

/// Prove whether an eyebrow/kicker text is safe to delete relative to its heading.
/// Returns `Ok(reason)` if provably safe (boilerplate, redundant with heading, or
/// repeated generic label), or `Err(skip_reason)` if it may carry real meaning.
pub fn prove_eyebrow_safe_to_delete(
    eyebrow_text: &str,
    heading_text: &str,
    same_label_count_on_page: usize,
) -> Result<&'static str, &'static str> {
    if let Some(reason) = eyebrow_factual_reason(eyebrow_text) {
        return Err(reason);
    }

    let norm = normalize_label_text(eyebrow_text);
    if BOILERPLATE_EYEBROWS.contains(&norm.as_str()) {
        return Ok("generic boilerplate eyebrow/kicker");
    }

    if same_label_count_on_page >= 3 && REPEATED_GENERIC_LABELS.contains(&norm.as_str()) {
        return Ok("repeated generic section label");
    }

    // Check redundancy: every content word of the eyebrow appears in the heading.
    let e_words = content_words(eyebrow_text);
    let h_words = content_words(heading_text);
    if !e_words.is_empty()
        && e_words.iter().all(|ew| {
            h_words.iter().any(|hw| {
                hw == ew
                    || (ew.len() >= 4 && hw.starts_with(ew.as_str()))
                    || (hw.len() >= 4 && ew.starts_with(hw.as_str()))
            })
        })
    {
        return Ok("redundant with heading text");
    }

    Err("carries non-redundant informational copy")
}

/// Check DOM-level protections on an eyebrow/kicker element before considering deletion.
pub fn eyebrow_dom_skip_reason(
    el: &StaticElement<'_>,
    referenced_ids: &std::collections::HashSet<String>,
) -> Option<&'static str> {
    let tag = el.tag_lower();
    if matches!(
        tag.as_str(),
        "a" | "button" | "input" | "select" | "textarea" | "label" | "summary" | "time" | "abbr" | "cite" | "figcaption"
    ) {
        return Some("interactive or semantic element");
    }
    if el.get_attribute("href").is_some()
        || el.get_attribute("onclick").is_some()
        || el.get_attribute("tabindex").is_some()
    {
        return Some("interactive attributes present");
    }
    if let Some(role) = el.get_attribute("role") {
        let r = role.to_ascii_lowercase();
        if matches!(r.as_str(), "button" | "link" | "status" | "alert" | "tab" | "navigation") {
            return Some("interactive or semantic ARIA role");
        }
    }
    if el.get_attribute("aria-live").is_some() || el.get_attribute("data-status").is_some() {
        return Some("live status element");
    }
    if let Some(id) = el.get_attribute("id") {
        if !id.is_empty() && referenced_ids.contains(id) {
            return Some("referenced by aria-labelledby/describedby or label[for]");
        }
    }
    if el.query_selector("a, button, input, select, textarea, time").is_some() {
        return Some("contains interactive or <time> descendant");
    }
    // Preserve any eyebrow containing a brand mark or icon graphic (`<img>`, `<svg>`, etc.).
    if element_is_brand_mark(el)
        || el
            .query_selector("img, svg, picture, canvas, video, object, embed")
            .is_some()
    {
        return Some("contains brand mark or icon graphic");
    }
    // Check if inside card / pricing tier / article / nav / header / footer / dialog.
    if el
        .closest("article, nav, header, footer, aside, dialog, [role=\"dialog\"]")
        .is_some()
    {
        return Some("inside card, article, nav, or landmark context");
    }
    let mut anc = el.parent_element();
    for _ in 0..3 {
        let Some(p) = anc else { break };
        for attr in ["class", "id"] {
            if let Some(v) = p.get_attribute(attr) {
                if has_any_token(v, &["card", "pricing", "tier", "plan", "badge"]) {
                    return Some("inside card or pricing-tier container");
                }
            }
        }
        anc = p.parent_element();
    }
    // Ensure child elements (if any) are strictly empty decorative dots/icons.
    for child in el.children() {
        if !child.text_content().trim().is_empty() || child.get_attribute("aria-label").is_some() {
            return Some("contains non-empty child elements");
        }
    }
    None
}
