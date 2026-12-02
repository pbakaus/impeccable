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

/// Returns `true` when `el` is a short brand wordmark sitting directly next to
/// a logo `<svg>` / `<img>` graphic (e.g. a footer or navbar `[logo icon + site name]`
/// lockup with no explicit `logo`/`brand` class), so `gradient-text` won't restyle it.
pub fn element_is_wordmark_next_to_logo(el: &StaticElement<'_>) -> bool {
    if element_is_brand_mark(el) {
        return true;
    }
    // Never confuse a button label (`<button><svg/><span>Action</span></button>`) with a brand wordmark.
    if el.closest("button").is_some() {
        return false;
    }
    let tag = el.tag_lower();
    if matches!(tag.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
        return false;
    }
    let raw_text = el.text_content();
    let trimmed = raw_text.trim();
    if trimmed.is_empty() || trimmed.len() > 48 {
        return false;
    }
    let word_count = trimmed.split_whitespace().count();
    if word_count == 0 || word_count > 5 || trimmed.ends_with(['.', '?', '!']) {
        return false;
    }

    let is_logo_graphic = |sib: &StaticElement<'_>| -> bool {
        let t = sib.tag_lower();
        if matches!(t.as_str(), "svg" | "img" | "picture") {
            return true;
        }
        // Small icon wrapper div/span containing an `<svg>` or `<img>` and no text.
        matches!(t.as_str(), "div" | "span")
            && sib.text_content().trim().is_empty()
            && sib.query_selector("svg, img, picture").is_some()
    };

    let has_adjacent_graphic = el
        .previous_element_sibling()
        .is_some_and(|s| is_logo_graphic(&s))
        || el
            .next_element_sibling()
            .is_some_and(|s| is_logo_graphic(&s));
    if !has_adjacent_graphic {
        return false;
    }

    // Inside header/nav/footer or home link -> almost certainly the brand lockup.
    if el.closest("header, nav, footer").is_some()
        || el
            .closest("a")
            .is_some_and(|a| matches!(a.get_attribute("href"), Some("/" | "#" | "#top")))
    {
        return true;
    }

    // Or a pure `[graphic + wordmark]` parent container with no other text siblings
    // (e.g. a footer column brand div even when the footer tag isn't semantic `<footer>`).
    if let Some(parent) = el.parent_element() {
        let children = parent.children();
        if children.len() == 2 {
            let other_has_text = children
                .iter()
                .any(|c| c.id() != el.id() && !c.text_content().trim().is_empty());
            if !other_has_text {
                return true;
            }
        }
    }
    false
}

/// Extract normalized site/product brand names from `<title>`,
/// `<meta property="og:site_name">`, `<meta name="application-name">`, and logo
/// `<img alt="...">` so `gradient-text` skips hero wordmarks that name the product (#52, #59).
pub fn extract_site_brand_names(doc: &impeccable_html::dom::StaticDocument) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut push_candidate = |raw: &str| {
        let norm = normalize_label_text(raw);
        let words = norm.split_whitespace().count();
        if norm.len() >= 2 && norm.len() <= 40 && words >= 1 && words <= 5 && !names.contains(&norm) {
            names.push(norm);
        }
    };
    let mut push_segmented = |raw: &str| {
        push_candidate(raw);
        for sep in [" | ", " — ", " – ", " - ", " : ", " · ", " • ", "|", "—", "–"] {
            if raw.contains(sep) {
                for part in raw.split(sep) {
                    push_candidate(part);
                }
            }
        }
    };

    if let Some(title) = doc.query_selector("title") {
        push_segmented(&title.text_content());
    }
    for meta in doc.query_selector_all(
        "meta[property=\"og:site_name\"], meta[name=\"application-name\"], meta[name=\"apple-mobile-web-app-title\"]",
    ) {
        if let Some(content) = meta.get_attribute("content") {
            push_segmented(content);
        }
    }
    for img in doc.query_selector_all("img[alt]") {
        let Some(alt) = img.get_attribute("alt") else {
            continue;
        };
        let is_logo_img = img.closest("header, nav, footer").is_some()
            || ["class", "id", "alt"]
                .iter()
                .filter_map(|a| img.get_attribute(a))
                .any(|v| has_any_token(v, &["logo", "brand", "wordmark"]));
        if !is_logo_img {
            continue;
        }
        let mut clean = normalize_label_text(alt);
        for suffix in [" logo", " icon", " mark", " wordmark", " emblem"] {
            if let Some(stripped) = clean.strip_suffix(suffix) {
                clean = stripped.trim().to_string();
            }
        }
        push_candidate(&clean);
    }
    names
}

/// Returns `true` when `el` (or its enclosing `<h1>` when `el` is an inline span
/// inside a product-name `<h1>`, e.g. `<h1><span>Motor Speech</span> <span>Lab</span></h1>`)
/// matches one of the site's extracted brand/product names (#52, #59).
pub fn element_text_is_product_name(el: &StaticElement<'_>, brand_names: &[String]) -> bool {
    if brand_names.is_empty() {
        return false;
    }
    let own = normalize_label_text(&el.text_content());
    if own.len() >= 2 && own.split_whitespace().count() <= 5 && brand_names.iter().any(|b| b == &own) {
        return true;
    }
    if el.tag_lower() == "span" {
        if let Some(h1) = el.closest("h1") {
            let h1_norm = normalize_label_text(&h1.text_content());
            if h1_norm.len() >= 2
                && h1_norm.split_whitespace().count() <= 5
                && brand_names.iter().any(|b| b == &h1_norm)
            {
                return true;
            }
        }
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

/// Returns `true` if `el` carries a base (non-state-prefixed) Tailwind shadow
/// utility class (`shadow`, `shadow-sm`, `shadow-md`, `shadow-lg`, `shadow-xl`,
/// `shadow-2xl`, `shadow-inner`, `shadow-[...]`) that would be unmasked if an
/// inline `box-shadow` were deleted.
pub fn element_has_shadow_utility_class(el: &StaticElement<'_>) -> bool {
    let Some(cls) = el.get_attribute("class") else {
        return false;
    };
    cls.split_whitespace().any(|tok| {
        if tok.contains(':') {
            return false;
        }
        tok == "shadow"
            || (tok.starts_with("shadow-")
                && !matches!(
                    tok,
                    "shadow-none" | "shadow-transparent" | "shadow-current" | "shadow-inherit"
                ))
    })
}

const CONTROL_WORDS: &[&str] = &[
    "btn",
    "button",
    "cta",
    "control",
    "prev",
    "next",
    "arrow",
    "close",
    "toggle",
    "trigger",
    "fab",
    "swiper",
    "carousel",
    "pager",
    "submit",
    "action",
    "slider",
];

pub fn selector_is_button_or_control(selector: &str) -> bool {
    has_any_token(selector, CONTROL_WORDS)
        || has_any_substring_ci(selector, &["btn-", "-btn", "_btn", "button-"])
}

pub fn element_is_button_or_control(el: &StaticElement<'_>) -> bool {
    let tag = el.tag_lower();
    if matches!(tag.as_str(), "button" | "a" | "input" | "select" | "textarea") {
        return true;
    }
    if let Some(role) = el.get_attribute("role") {
        if matches!(
            role.to_ascii_lowercase().as_str(),
            "button" | "link" | "tab" | "switch" | "menuitem" | "combobox" | "slider"
        ) {
            return true;
        }
    }
    for attr in ["class", "id", "aria-label"] {
        if let Some(v) = el.get_attribute(attr) {
            if selector_is_button_or_control(v) {
                return true;
            }
        }
    }
    false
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
    "frame",
    "flow",
    "window",
    "demo",
    "sandbox",
    "playground",
    "preview",
    "mockup",
    "showcase",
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
    element_is_inside_illustration_or_card_art(el)
}

const ILLUSTRATION_CONTAINER_WORDS: &[&str] = &[
    "illustration",
    "artwork",
    "art",
    "scene",
    "graphic",
    "mockup",
    "preview",
    "thumbnail",
    "thumb",
    "figure",
    "visual",
    "diagram",
    "bento",
];

/// Refuse `codex-grid-background` edits when the grid sits inside a drawn
/// illustration or small card-art media box (e.g. a non-text container with
/// positioned geometric shapes beside the grid, as in blueprint/diagram card art).
pub fn element_is_inside_illustration_or_card_art(el: &StaticElement<'_>) -> bool {
    if el.closest("figure, picture, svg, [role=\"img\"]").is_some() {
        return true;
    }
    // Check element and up to 3 ancestors for illustration/card-art class/id tokens.
    let mut cur = Some(*el);
    for _ in 0..4 {
        let Some(node) = cur else { break };
        for attr in ["class", "id", "aria-label", "data-testid"] {
            if let Some(v) = node.get_attribute(attr) {
                if has_any_token(v, ILLUSTRATION_CONTAINER_WORDS)
                    || has_any_substring_ci(
                        v,
                        &["card-media", "card-visual", "card-art", "card-image", "card-preview"],
                    )
                {
                    return true;
                }
            }
        }
        cur = node.parent_element();
    }

    // Check ancestors (up to 3 levels) for fixed-size media/video/composition frames
    // (e.g. `width: 1920px; height: 1080px; overflow: hidden;` rendered art frames, #5).
    let mut frame_anc = el.parent_element();
    for _ in 0..3 {
        let Some(anc) = frame_anc else { break };
        let st = anc.style();
        let w_px = st
            .get("width")
            .and_then(|v| v.trim().strip_suffix("px"))
            .and_then(|n| n.parse::<f64>().ok());
        let h_px = st
            .get("height")
            .and_then(|v| v.trim().strip_suffix("px"))
            .and_then(|n| n.parse::<f64>().ok());
        let has_overflow_hidden = st
            .get("overflow")
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "hidden" | "clip"))
            || anc.get_attribute("class").is_some_and(|c| {
                c.split_whitespace()
                    .any(|t| t == "overflow-hidden" || t == "overflow-clip")
            });
        if let (Some(w), Some(h)) = (w_px, h_px) {
            if w >= 200.0 && h >= 150.0 && has_overflow_hidden {
                return true;
            }
        }
        frame_anc = anc.parent_element();
    }

    // Drawn-shape composition check on the immediate parent (#12): if the parent
    // contains >= 2 other positioned `aria-hidden` geometric shape siblings (or
    // `<svg>`/`<img>` graphics inside an overflow-hidden card-art box), the grid is
    // part of a drawn illustration panel even if one drawn chip carries a short label.
    if let Some(parent) = el.parent_element() {
        let parent_text = parent.text_content();
        let parent_text_short = parent_text.trim().len() <= 80;
        if parent_text_short {
            let mut shape_siblings = 0usize;
            for sib in parent.children() {
                if sib.id() == el.id() {
                    continue;
                }
                let stag = sib.tag_lower();
                let is_graphic = matches!(stag.as_str(), "svg" | "img" | "canvas" | "picture");
                let is_drawn_shape = matches!(stag.as_str(), "span" | "div")
                    && sib.text_content().trim().is_empty()
                    && (sib
                        .get_attribute("aria-hidden")
                        .is_some_and(|v| v.eq_ignore_ascii_case("true"))
                        || sib.get_attribute("class").is_some_and(|c| {
                            let toks: Vec<&str> = c.split_whitespace().collect();
                            toks.contains(&"absolute")
                                && toks.iter().any(|t| {
                                    t.starts_with("bottom-")
                                        || t.starts_with("top-")
                                        || t.starts_with("inset-x-")
                                        || t.starts_with("h-[")
                                })
                        }));
                if is_graphic || is_drawn_shape {
                    shape_siblings += 1;
                }
            }
            if shape_siblings >= 2 {
                return true;
            }
        }
        // Also refuse a grid overlay nested directly inside a `<span>` illustration
        // panel (e.g. `<span class="relative block min-h-[154px] overflow-hidden">`, #12).
        if parent.tag_lower() == "span"
            && parent.get_attribute("class").is_some_and(|c| {
                c.split_whitespace()
                    .any(|t| t == "overflow-hidden" || t.starts_with("min-h-["))
            })
        {
            return true;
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

#[allow(dead_code)]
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

#[allow(dead_code)]
const REPEATED_GENERIC_LABELS: &[&str] = &["guide", "section", "topic", "module", "overview", "chapter"];

const STOP_WORDS: &[&str] = &[
    "the", "our", "your", "this", "that", "for", "and", "with", "from", "into", "about", "new", "all",
];

pub fn normalize_label_text(text: &str) -> String {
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

fn simple_stem(word: &str) -> &str {
    for suffix in ["ing", "ed", "es", "s"] {
        if let Some(stem) = word.strip_suffix(suffix) {
            if stem.len() >= 4 {
                return stem;
            }
        }
    }
    word
}

fn words_match_stem(ew: &str, hw: &str) -> bool {
    if hw == ew {
        return true;
    }
    if (ew.len() >= 4 && hw.starts_with(ew)) || (hw.len() >= 4 && ew.starts_with(hw)) {
        return true;
    }
    let es = simple_stem(ew);
    let hs = simple_stem(hw);
    es.len() >= 4 && hs.len() >= 4 && (es == hs || es.starts_with(hs) || hs.starts_with(es))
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

/// Strict redundancy proof for `hero-eyebrow-chip`: ONLY remove a hero eyebrow
/// chip whose text provably repeats (1) the `<h1>`, (2) a breadcrumb item, or
/// (3) the navigation bar's current/active item. Page and section names above
/// a slogan `<h1>` (e.g. "Pricing" / "Documentation" / "Features" / "How it works"
/// above a marketing tagline) are preserved unless explicitly repeated.
pub fn prove_hero_eyebrow_redundant(
    eyebrow_text: &str,
    heading_text: &str,
    breadcrumb_labels: &[String],
    nav_current_labels: &[String],
) -> Result<&'static str, &'static str> {
    if let Some(reason) = eyebrow_factual_reason(eyebrow_text) {
        return Err(reason);
    }

    let norm = normalize_label_text(eyebrow_text);
    if norm.is_empty() {
        return Err("empty eyebrow text");
    }

    // 1. Repeats the h1 (every content word of the chip appears in the h1).
    let e_words = content_words(eyebrow_text);
    let h_words = content_words(heading_text);
    if !e_words.is_empty()
        && e_words
            .iter()
            .all(|ew| h_words.iter().any(|hw| words_match_stem(ew, hw)))
    {
        return Ok("repeats h1");
    }

    // 2. Repeats a breadcrumb item on the page.
    if breadcrumb_labels.iter().any(|b| {
        b == &norm
            || (!e_words.is_empty() && {
                let b_words = content_words(b);
                !b_words.is_empty()
                    && b_words.len() == e_words.len()
                    && e_words
                        .iter()
                        .all(|ew| b_words.iter().any(|bw| words_match_stem(ew, bw)))
            })
    }) {
        return Ok("repeats breadcrumb");
    }

    // 3. Repeats the nav's current/active item.
    if nav_current_labels.iter().any(|n| n == &norm) {
        return Ok("repeats active nav item");
    }

    Err("page or section name does not repeat h1, breadcrumb, or active nav item")
}

/// Prove whether an eyebrow/kicker text is safe to delete relative to its heading
/// (used by single-file JSX where no page-level breadcrumb/nav is available).
pub fn prove_eyebrow_safe_to_delete(
    eyebrow_text: &str,
    heading_text: &str,
    _same_label_count_on_page: usize,
) -> Result<&'static str, &'static str> {
    prove_hero_eyebrow_redundant(eyebrow_text, heading_text, &[], &[])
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
