//! Port of `cli/engine/rules/checks.mjs` page-level regex-on-HTML checks:
//! `scanHtmlForShapeAssembledIllustration`, `buildHtmlPatternCorpora`, and
//! `checkHtmlPatterns` (the browser / static shared pattern pass).

use crate::checks::css_scan::{
    enclosing_css_selector, scan_css_text_for_buried_raster, scan_css_text_for_glow_with,
    scan_css_text_for_inset_stripe, scan_css_text_for_marquee,
    scan_css_text_for_organic_clip_path, scan_css_text_for_pseudo_stripe,
    scan_css_text_for_pulsing_dot, scan_css_text_for_radial_halo_with,
    PatternFinding,
};
use crate::checks::rules::{RuleHit, ANY, B, BEZIER_RE, D, DOT, W};
use crate::js::{self, ci, math_round, number_to_string, parse_float, parse_int, WS, WS_CHARS};
use crate::js_ext_a::{advance_utf16, is_word_byte, retreat_utf16};
use once_cell::sync::Lazy;
use regex::Regex;

/// The corpora type is shared; re-exported so `checks::html_patterns` stays
/// one path.
pub use impeccable_foundation::rules::html_patterns::*;

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: Lazy<Regex> = Lazy::new(|| Regex::new(&$pat).expect(stringify!($name)));
    };
}

// ─── scanHtmlForShapeAssembledIllustration ──────────────────────────────────

re!(
    SVG_BLOCK_RE,
    format!(r"<{svg}{B}[^>]*>{ANY}*?</{svg}>", svg = ci("svg"))
);
// Shapes inside `<defs>` are assets, drawn only where something references
// them, so they count toward neither the primitives nor the drawn shapes.
re!(
    SVG_DEFS_RE,
    format!(r"<{defs}{B}[^>]*>{ANY}*?</{defs}>", defs = ci("defs"))
);
re!(SVG_USE_RE, format!(r"<{}{B}", ci("use")));
re!(SVG_ID_RE, r#"(?i)\sid\s*=\s*["']([^"']+)["']"#.to_string());
re!(
    SVG_USE_HREF_RE,
    r#"(?i)<use\b[^>]*?\bhref\s*=\s*["']#([^"']+)["']"#.to_string()
);
re!(SVG_OPEN_RE, format!(r"^<{svg}{B}[^>]*>", svg = ci("svg")));
re!(
    SVG_TEXT_RE,
    format!(
        r"<(?:{text}|{tspan}){B}",
        text = ci("text"),
        tspan = ci("tspan")
    )
);
re!(SVG_PATTERN_RE, format!(r"<{}{B}", ci("pattern")));
re!(
    SVG_PRIMITIVE_RE,
    format!(
        r"<(?:{rect}|{circle}|{ellipse}|{polygon}){B}",
        rect = ci("rect"),
        circle = ci("circle"),
        ellipse = ci("ellipse"),
        polygon = ci("polygon")
    )
);
re!(
    SVG_VIEWBOX_RE,
    format!(
        r#"{B}{vb}{WS}*={WS}*["']{WS}*[-0-9.]+[{WS_CHARS},]+[-0-9.]+[{WS_CHARS},]+([0-9.]+)[{WS_CHARS},]+([0-9.]+){WS}*["']"#,
        vb = ci("viewBox")
    )
);
re!(
    SVG_FILL_RE,
    format!(
        r#"{B}{fill}{WS}*[:=]{WS}*["']?{WS}*([^"';>}}{WS_CHARS}]+)"#,
        fill = ci("fill")
    )
);
re!(
    SVG_WIDTH_RE,
    format!(
        r#"{w}{WS}*={WS}*["']{WS}*([0-9.]+)(?:{px})?{WS}*["']"#,
        w = ci("width"),
        px = ci("px")
    )
);
re!(
    SVG_HEIGHT_RE,
    format!(
        r#"{h}{WS}*={WS}*["']{WS}*([0-9.]+)(?:{px})?{WS}*["']"#,
        h = ci("height"),
        px = ci("px")
    )
);

re!(
    SVG_WIDTH_FONT_RE,
    format!(
        r#"{w}{WS}*={WS}*["']{WS}*([0-9.]+)({em}|{rem}){WS}*["']"#,
        w = ci("width"),
        em = ci("em"),
        rem = ci("rem")
    )
);
re!(
    SVG_HEIGHT_FONT_RE,
    format!(
        r#"{h}{WS}*={WS}*["']{WS}*([0-9.]+)({em}|{rem}){WS}*["']"#,
        h = ci("height"),
        em = ci("em"),
        rem = ci("rem")
    )
);
re!(
    SVG_DRAWN_SHAPE_RE,
    format!(
        r"<(?:{rect}|{circle}|{ellipse}|{polygon}|{path}|{line}|{polyline}){B}",
        rect = ci("rect"),
        circle = ci("circle"),
        ellipse = ci("ellipse"),
        polygon = ci("polygon"),
        path = ci("path"),
        line = ci("line"),
        polyline = ci("polyline")
    )
);

/// The font size an `em` or `rem` SVG size is read against: the browser
/// default, since the source does not say what the SVG inherits.
const SVG_FONT_SIZE_PX: f64 = 16.0;

/// The share of an SVG's drawn shapes that must be primitives (rect, circle,
/// ellipse, polygon) before it reads as a scene assembled from them. A logo
/// or a traced drawing is paths with a few primitives among them (nic.sa's
/// wordmark: 11 of 208).
const SVG_PRIMITIVE_SHARE_MIN: f64 = 0.25;

re!(SVG_RECT_TAG_RE, format!(r"<{rect}{B}[^>]*>", rect = ci("rect")));
re!(
    SVG_ROUND_SHAPE_RE,
    format!(
        r"<(?:{circle}|{ellipse}|{polygon}){B}",
        circle = ci("circle"),
        ellipse = ci("ellipse"),
        polygon = ci("polygon")
    )
);

/// The most primitives [`svg_is_a_bar_series`] reads. Its grouping compares
/// every rect with every other, so past this an SVG keeps the base reading
/// (it reports), and the hook's cost stays bounded.
const BAR_SERIES_MAX_PRIMITIVES: usize = 400;

/// Whether an SVG's primitives are a series of equal bars rather than a
/// scene: half or more of them are `<rect>`s that share one width or one
/// height (within a pixel), and fewer than a quarter are circles, ellipses
/// or polygons. stripe.com's uptime chart (14 of 16 rects 44px wide),
/// vercel.com's bar diagrams, raycast.com's 35-rect timeline (23 rects 6px
/// tall), their other side varying. A skyline of equal windows with a sun
/// and polygon roofs, and a stack of equal blocks, are scenes. A rect whose
/// size is not written as attributes is not counted.
fn svg_is_a_bar_series(painted: &str, primitives: usize) -> bool {
    if primitives > BAR_SERIES_MAX_PRIMITIVES
        || (SVG_ROUND_SHAPE_RE.find_iter(painted).count() as f64) >= primitives as f64 * 0.25
    {
        return false;
    }
    let rects: Vec<(f64, f64)> = SVG_RECT_TAG_RE
        .find_iter(painted)
        .map(|tag| {
            let dim = |re: &Regex| svg_attr_dim(tag.as_str(), re).filter(|v| v.is_finite()).unwrap_or(f64::NAN);
            (dim(&SVG_WIDTH_RE), dim(&SVG_HEIGHT_RE))
        })
        .filter(|(w, h)| w.is_finite() && h.is_finite())
        .collect();
    // The rects sharing one value of `side` (within a pixel), where the
    // other side takes more than one value: bars of one width and many
    // lengths. Equal tiles (a stack of blocks) share both sides.
    let series = |side: fn(&(f64, f64)) -> f64, other: fn(&(f64, f64)) -> f64| {
        rects
            .iter()
            .map(|a| {
                let group: Vec<&(f64, f64)> = rects.iter().filter(|b| (side(b) - side(a)).abs() <= 1.0).collect();
                let varies = group.iter().any(|b| !((other(b) - other(group[0])).abs() <= 1.0));
                if varies { group.len() } else { 0 }
            })
            .max()
            .unwrap_or(0)
    };
    let half = primitives as f64 / 2.0;
    series(|r| r.0, |r| r.1) as f64 >= half || series(|r| r.1, |r| r.0) as f64 >= half
}

/// JS `attrDim(name)`: first `name="<num>"` in the open tag whose match is
/// not preceded by `[-\w]` (the lookbehind keeps `stroke-width` out).
fn svg_attr_dim(open_tag: &str, re: &Regex) -> Option<f64> {
    for m in re.captures_iter(open_tag) {
        let start = m.get(0).unwrap().start();
        let preceded = start > 0 && {
            let b = open_tag.as_bytes()[start - 1];
            b == b'-' || is_word_byte(b)
        };
        if preceded {
            continue;
        }
        return Some(parse_float(&m[1]));
    }
    None
}

/// JS: checks.mjs#scanHtmlForShapeAssembledIllustration
pub fn scan_html_for_shape_assembled_illustration(html: &str) -> Vec<RuleHit> {
    let mut findings = Vec::new();
    for m in SVG_BLOCK_RE.find_iter(html) {
        let block = m.as_str();
        let open_tag = SVG_OPEN_RE.find(block).map(|o| o.as_str()).unwrap_or("");
        let text_count = SVG_TEXT_RE.find_iter(block).count();
        if text_count > 2 {
            continue;
        }
        if SVG_PATTERN_RE.is_match(block) {
            continue;
        }
        // Without a `<use>` to repeat a shape, defs only lower the count, so
        // a block short of eight primitives needs no further work.
        let has_use = SVG_USE_RE.is_match(block);
        if !has_use && SVG_PRIMITIVE_RE.find_iter(block).count() < 8 {
            continue;
        }
        // Shapes in `<defs>` are assets: they are drawn only through a
        // `<use>` that names them, once per use.
        let painted = SVG_DEFS_RE.replace_all(block, "");
        let mut primitives = SVG_PRIMITIVE_RE.find_iter(&painted).count();
        let mut drawn = SVG_DRAWN_SHAPE_RE.find_iter(&painted).count();
        if has_use {
            let mut assets: Vec<(String, bool)> = Vec::new();
            for d in SVG_DEFS_RE.find_iter(block) {
                for shape in SVG_DRAWN_SHAPE_RE.find_iter(d.as_str()) {
                    let rest = &d.as_str()[shape.start()..];
                    let tag = &rest[..rest.find('>').unwrap_or(rest.len())];
                    if let Some(id) = SVG_ID_RE.captures(tag) {
                        assets.push((id[1].to_string(), SVG_PRIMITIVE_RE.is_match(tag)));
                    }
                }
            }
            for u in SVG_USE_HREF_RE.captures_iter(block) {
                if let Some((_, primitive)) = assets.iter().find(|(id, _)| *id == u[1]) {
                    drawn += 1;
                    primitives += usize::from(*primitive);
                }
            }
        }
        if primitives < 8 {
            continue;
        }
        if (primitives as f64) < drawn as f64 * SVG_PRIMITIVE_SHARE_MIN {
            continue;
        }
        let vb = SVG_VIEWBOX_RE.captures(open_tag);
        // A size in `em` or `rem` is set at the text's scale (an inline
        // logo at `width="4.33em"`), not at the viewBox's.
        let font_dim = |re: &Regex| svg_attr_dim(open_tag, re).map(|v| v * SVG_FONT_SIZE_PX);
        let w = svg_attr_dim(open_tag, &SVG_WIDTH_RE)
            .or_else(|| font_dim(&SVG_WIDTH_FONT_RE))
            .or_else(|| vb.as_ref().map(|v| parse_float(&v[1])));
        let h = svg_attr_dim(open_tag, &SVG_HEIGHT_RE)
            .or_else(|| font_dim(&SVG_HEIGHT_FONT_RE))
            .or_else(|| vb.as_ref().map(|v| parse_float(&v[2])));
        let (w, h) = match (w, h) {
            (Some(w), Some(h)) => (w, h),
            _ => continue,
        };
        if w < 200.0 || h < 200.0 {
            continue;
        }
        let mut fills: Vec<String> = Vec::new();
        for fm in SVG_FILL_RE.captures_iter(block) {
            let paint = js::to_lower_case(js::trim(&fm[1]));
            if paint.is_empty()
                || matches!(
                    paint.as_str(),
                    "none" | "transparent" | "currentcolor" | "inherit"
                )
            {
                continue;
            }
            if !fills.contains(&paint) {
                fills.push(paint);
            }
        }
        if fills.len() < 3 || svg_is_a_bar_series(&painted, primitives) {
            continue;
        }
        findings.push(RuleHit::new(
            "shape-assembled-illustration",
            format!(
                "inline <svg> scene: {} primitive shapes, ~{}x{}px, {} fill colors",
                primitives,
                number_to_string(math_round(w)),
                number_to_string(math_round(h)),
                fills.len()
            ),
        ));
    }
    findings
}

// ─── buildHtmlPatternCorpora ────────────────────────────────────────────────

re!(HAS_MARKUP_RE, r"<[a-zA-Z!/]".to_string());
re!(
    STYLE_BLOCK_RE,
    format!(r"<{style}{B}[^>]*>({ANY}*?)</{style}>", style = ci("style"))
);
re!(TAG_RE, r"<[a-zA-Z][^>]*>".to_string());
re!(
    STYLE_ATTR_RE,
    format!(
        r#"{B}{style}{WS}*={WS}*("[^"]*"|'[^']*')"#,
        style = ci("style")
    )
);
re!(
    CLASS_ATTR_IN_TAG_RE,
    format!(
        r#"{B}{cls}{WS}*={WS}*(?:"([^"]*)"|'([^']*)')"#,
        cls = ci("class")
    )
);

/// JS: checks.mjs#buildHtmlPatternCorpora
pub fn build_html_pattern_corpora(html: &str) -> HtmlPatternCorpora {
    if !HAS_MARKUP_RE.is_match(html) {
        return HtmlPatternCorpora {
            style_text: html.to_string(),
            class_text: html.to_string(),
        };
    }
    let mut style_parts: Vec<String> = Vec::new();
    let mut class_parts: Vec<String> = Vec::new();
    for m in STYLE_BLOCK_RE.captures_iter(html) {
        style_parts.push(m[1].to_string());
    }
    for t in TAG_RE.find_iter(html) {
        let tag = t.as_str();
        if let Some(sm) = STYLE_ATTR_RE.captures(tag) {
            style_parts.push(format!("style={}", &sm[1]));
        }
        if let Some(cm) = CLASS_ATTR_IN_TAG_RE.captures(tag) {
            let v = cm
                .get(1)
                .or_else(|| cm.get(2))
                .map(|g| g.as_str())
                .unwrap_or("");
            class_parts.push(v.to_string());
        }
    }
    HtmlPatternCorpora {
        style_text: style_parts.join("\n"),
        class_text: class_parts.join("\n"),
    }
}

// ─── checkHtmlPatterns ──────────────────────────────────────────────────────

/// The stock violet hexes the page-level accent check keys on. Kept as a
/// list rather than a regex fragment because a consumer that can render the
/// page (the browser pass) asks whether one of them is actually painted
/// before reporting it.
pub const PURPLE_ACCENT_HEXES: [&str; 9] = [
    "7c3aed", "8b5cf6", "a855f7", "9333ea", "7e22ce", "6d28d9", "6366f1", "764ba2", "667eea",
];
fn ci_alt(alts: &str) -> String {
    alts.split('|').map(ci).collect::<Vec<_>>().join("|")
}
static PURPLE_HEX_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(&format!(
        r"#(?:{}){B}",
        ci_alt(&PURPLE_ACCENT_HEXES.join("|"))
    ))
    .expect("PURPLE_HEX_RE")
});
static PURPLE_TEXT_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(&format!(
        r"(?:(?:^|;){WS}*{color}{WS}*:{WS}*(?:{DOT}*?)(?:#(?:{a}))|{gradient}{DOT}*?#(?:{b}))",
        color = ci("color"),
        gradient = ci("gradient"),
        a = ci_alt("7c3aed|8b5cf6|a855f7|9333ea|7e22ce|6d28d9"),
        b = ci_alt("7c3aed|8b5cf6|a855f7|9333ea|7e22ce|6d28d9|764ba2|667eea")
    ))
    .expect("PURPLE_TEXT_RE")
});
re!(
    BG_CLIP_TEXT_RE,
    format!(
        r"(?:-webkit-)?{bct}{WS}*:{WS}*{text}",
        bct = ci("background-clip"),
        text = ci("text")
    )
);
re!(GRADIENT_CI_RE, ci("gradient"));
re!(TW_BG_CLIP_TEXT_RE, format!(r"{B}bg-clip-text{B}"));
re!(TW_BG_GRADIENT_TO_RE, format!(r"{B}bg-gradient-to-"));
re!(
    SPACING_PX_RE,
    format!(
        r"(?:{padding}|{margin})(?:-(?:{top}|{right}|{bottom}|{left}))?{WS}*:{WS}*({D}+)px",
        padding = ci("padding"),
        margin = ci("margin"),
        top = ci("top"),
        right = ci("right"),
        bottom = ci("bottom"),
        left = ci("left")
    )
);
re!(
    GAP_PX_RE,
    format!(r"{gap}{WS}*:{WS}*({D}+)px", gap = ci("gap"))
);
re!(
    TW_SPACE_RE,
    format!(r"{B}(?:p|px|py|pt|pb|pl|pr|m|mx|my|mt|mb|ml|mr|gap)-({D}+){B}")
);
re!(
    SPACING_REM_RE,
    format!(
        r"(?:{padding}|{margin})(?:-(?:{top}|{right}|{bottom}|{left}))?{WS}*:{WS}*([0-9.]+){rem}",
        padding = ci("padding"),
        margin = ci("margin"),
        top = ci("top"),
        right = ci("right"),
        bottom = ci("bottom"),
        left = ci("left"),
        rem = ci("rem")
    )
);
re!(
    BOUNCE_ANIM_RE,
    format!(
        r"{animation}(?:-{name})?{WS}*:{WS}*([^;{{}}]*(?:{bounce}|{elastic}|{wobble}|{jiggle}|{spring})[^;{{}}]*)",
        animation = ci("animation"),
        name = ci("name"),
        bounce = ci("bounce"),
        elastic = ci("elastic"),
        wobble = ci("wobble"),
        jiggle = ci("jiggle"),
        spring = ci("spring")
    )
);
re!(
    BOUNCE_WORD_RE,
    format!(
        "{}|{}|{}|{}|{}",
        ci("bounce"),
        ci("elastic"),
        ci("wobble"),
        ci("jiggle"),
        ci("spring")
    )
);
re!(COMMA_WS_SPLIT_RE, format!(r"[,{WS_CHARS}]+"));
re!(
    REPEATING_GRADIENT_RE,
    format!(
        r"{repeating}-(?:{linear}|{radial}|{conic})-{gradient}{WS}*\(",
        repeating = ci("repeating"),
        linear = ci("linear"),
        radial = ci("radial"),
        conic = ci("conic"),
        gradient = ci("gradient")
    )
);
re!(
    SCRIPT_BLOCK_RE,
    format!(
        r"<{script}{B}[^>]*>{ANY}*?</{script}>",
        script = ci("script")
    )
);
re!(
    STYLE_BLOCK_STRIP_RE,
    format!(r"<{style}{B}[^>]*>{ANY}*?</{style}>", style = ci("style"))
);
re!(ANY_TAG_RE, r"<[^>]+>".to_string());
re!(
    THEATER_RE,
    format!(r"{B}({W}+){WS}+{theater}{B}", theater = ci("theater"))
);

/// Whether a `repeating-*-gradient(` whose arguments start `args` tiles at
/// all. Its pattern repeats every span from the first stop to the last, so a
/// ramp that starts at 0 and ends at the full length (`100%`, `360deg`,
/// `1turn`, or no position, which means the same) draws once across the box:
/// a faceted fill, not stripes (freddiemac.com's tonal chevrons). A stop
/// list it cannot read, or a lone stop that may be a `var()` holding a
/// colour and a position, counts as repeating.
///
/// The full length of a radial gradient is its ending shape, and only the
/// default one (`farthest-corner`) reaches every corner of the box. Under
/// `closest-side`, `closest-corner`, `farthest-side` or a stated size the
/// rings go on past `100%`, so a `radial` ramp with any size but the default
/// counts as repeating.
fn repeating_gradient_repeats(args: &str, radial: bool) -> bool {
    use crate::checks::css_scan::split_top_level;
    let stops = split_top_level(args, |c| c == ',');
    let tokens = |stop: &str| -> Vec<String> {
        split_top_level(stop, char::is_whitespace).into_iter().map(js::to_lower_case).collect()
    };
    // The first argument is a direction or a shape unless it opens with a colour.
    let first_index = match tokens(stops.first().copied().unwrap_or("")).first() {
        Some(t)
            if crate::color::parse_any_color(Some(t)).is_some()
                || matches!(t.as_str(), "transparent" | "currentcolor") =>
        {
            0
        }
        Some(t) if t.contains("var(") => return true,
        _ => 1,
    };
    if stops.len() < first_index + 2 {
        return true;
    }
    if radial && first_index == 1 {
        // The prelude also holds a position (`at ...`) and may name how the
        // colours are mixed (`in oklch longer hue`), before or after the
        // shape; neither sizes the ending shape.
        let prelude = tokens(stops[0]);
        let mut sized = false;
        let mut i = 0;
        while i < prelude.len() {
            match prelude[i].as_str() {
                "at" => {
                    i += 1;
                    while i < prelude.len() && prelude[i] != "in" {
                        i += 1;
                    }
                }
                "in" => {
                    i += 2;
                    if prelude.get(i + 1).is_some_and(|t| t == "hue") {
                        i += 2;
                    }
                }
                "circle" | "ellipse" | "farthest-corner" => i += 1,
                _ => {
                    sized = true;
                    break;
                }
            }
        }
        if sized {
            return true;
        }
    }
    let first = tokens(stops[first_index]);
    let last = tokens(stops[stops.len() - 1]);
    if last.len() == 1 && last[0].contains("var(") {
        return true;
    }
    let starts_at_zero = first.get(1).map_or(true, |p| gradient_position(p) == Some(0.0));
    let ends_at_full = last.len() == 1 || last.last().is_some_and(|p| gradient_position(p) == Some(1.0));
    !(starts_at_zero && ends_at_full)
}

/// A gradient stop position as a fraction of the full length: `0` in any
/// unit is 0, and `100%`, `360deg`, `400grad` and `1turn` are 1, written
/// bare or inside `calc()`. Anything else (a length, a `var()`) is `None`.
fn gradient_position(token: &str) -> Option<f64> {
    let mut t: String = token.chars().filter(|c| !c.is_whitespace()).collect();
    while let Some(inner) = t.strip_prefix("calc(").and_then(|r| r.strip_suffix(')')) {
        t = inner.to_string();
    }
    let split = t
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(t.len());
    let n: f64 = if split == 0 { return None } else { t[..split].parse().ok()? };
    if n == 0.0 {
        return Some(0.0);
    }
    let full = match &t[split..] {
        "%" => 100.0,
        "deg" => 360.0,
        "grad" => 400.0,
        "turn" => 1.0,
        _ => return None,
    };
    Some(n / full)
}

// ─── Data-mark and legend/key exemptions for repeating-gradient stripes ─────

fn has_ident_token(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    let nlen = needle.len();
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(needle) {
        let idx = start + rel;
        let before_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let after_ok = idx + nlen == bytes.len() || !bytes[idx + nlen].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

/// Strip `:not(...)` negation pseudo-class clauses from a CSS selector so a
/// negated class like `section:not(.legend)` never matches data-mark/legend
/// tokens.
fn strip_negation_pseudos(selector: &str) -> String {
    let lower = selector.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i..].starts_with(b":not(") {
            let mut j = i + 5;
            let mut depth = 1i32;
            while j < bytes.len() && depth > 0 {
                match bytes[j] {
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            out.push(b' ');
            i = j;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Whether a single CSS selector part names a data mark (progress/meter fill,
/// chart bar, legend swatch) directly by element, ARIA attribute, or specific
/// compound class/id name.
fn selector_part_is_data_mark_or_legend(part: &str) -> bool {
    let lower = strip_negation_pseudos(part.trim());
    let lower = lower.trim();
    if lower.is_empty() {
        return false;
    }
    if lower.contains("-webkit-progress-")
        || lower.contains("-moz-progress-")
        || lower.contains("-webkit-meter-")
        || lower.contains("-moz-meter-")
        || lower.contains("role=\"progressbar\"")
        || lower.contains("role='progressbar'")
        || lower.contains("role=progressbar")
        || lower.contains("role=\"meter\"")
        || lower.contains("role='meter'")
        || lower.contains("role=meter")
        || lower.contains("aria-valuenow")
    {
        return true;
    }
    // Bare `<progress>` or `<meter>` element selector (not `.progress-card`).
    for tag in ["progress", "meter"] {
        let bytes = lower.as_bytes();
        let mut s = 0usize;
        while let Some(rel) = lower[s..].find(tag) {
            let i = s + rel;
            let prev_ok = i == 0
                || matches!(bytes[i - 1], b' ' | b'\t' | b'\n' | b'>' | b'+' | b'~' | b'(' | b',');
            let next_ok = i + tag.len() == bytes.len()
                || matches!(bytes[i + tag.len()], b' ' | b'\t' | b'\n' | b'.' | b'#' | b'[' | b':' | b'>' | b'+' | b'~' | b')' | b',');
            if prev_ok && next_ok {
                return true;
            }
            s = i + 1;
        }
    }
    const MARK_TOKENS: &[&str] = &[
        "progressbar",
        "progress-bar",
        "progress_bar",
        "progress-fill",
        "progress_fill",
        "meter-bar",
        "meter_bar",
        "meter-fill",
        "meter_fill",
        "chart-bar",
        "chart_bar",
        "bar-chart",
        "bar_chart",
        "legend-swatch",
        "legend_swatch",
        "key-swatch",
        "key_swatch",
        "swatch",
        "legend",
    ];
    MARK_TOKENS.iter().any(|tok| has_ident_token(&lower, tok))
}

fn selector_is_data_mark_or_legend(selector: &str) -> bool {
    let parts: Vec<&str> = crate::checks::css_scan::split_top_level(selector, |c| c == ',')
        .into_iter()
        .filter(|p| !p.trim().is_empty())
        .collect();
    !parts.is_empty() && parts.iter().all(|p| selector_part_is_data_mark_or_legend(p))
}

fn attr_value_ci(tag_attrs: &str, name: &str) -> Option<String> {
    let lower = tag_attrs.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut s = 0usize;
    while let Some(rel) = lower[s..].find(name) {
        let i = s + rel;
        let prev_ok = i == 0 || bytes[i - 1].is_ascii_whitespace();
        let after = i + name.len();
        if prev_ok && after < bytes.len() {
            let mut j = after;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= bytes.len() {
                    return None;
                }
                let raw = &tag_attrs[j..];
                if let Some(q) = raw.as_bytes().first().copied().filter(|&b| b == b'"' || b == b'\'') {
                    if let Some(end) = raw[1..].find(q as char) {
                        return Some(raw[1..1 + end].to_string());
                    }
                } else {
                    let end = raw.find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/').unwrap_or(raw.len());
                    return Some(raw[..end].to_string());
                }
            }
        }
        s = i + 1;
    }
    None
}

fn html_tag_is_data_mark_container(tag_name: &str, attrs: &str) -> bool {
    if matches!(tag_name, "progress" | "meter") {
        return true;
    }
    if let Some(role) = attr_value_ci(attrs, "role") {
        let rl = role.trim().to_ascii_lowercase();
        if matches!(rl.as_str(), "progressbar" | "meter" | "graphics-document") {
            return true;
        }
        if rl == "img" && tag_name == "figure" {
            return true;
        }
    }
    if attr_value_ci(attrs, "aria-valuenow").is_some() {
        return true;
    }
    for attr in ["class", "id", "aria-label"] {
        if let Some(v) = attr_value_ci(attrs, attr) {
            let vl = v.to_ascii_lowercase();
            if ["progressbar", "progress-bar", "meter-bar", "chart-bar", "chart-bars", "bar-chart", "legend", "swatch", "map-key", "chart-key"]
                .iter()
                .any(|tok| has_ident_token(&vl, tok))
            {
                return true;
            }
        }
    }
    false
}

/// Extract simple rightmost class (`.foo`) or id (`#foo`) target tokens for
/// every selector branch not already proven by [`selector_part_is_data_mark_or_legend`].
/// Returns `None` if any unchecked branch lacks a simple class/id target (e.g.
/// `.fill, section`), so a mixed rule with decorative targets is never skipped.
fn simple_selector_targets(selector: &str) -> Option<Vec<(bool, String)>> {
    let parts: Vec<&str> = crate::checks::css_scan::split_top_level(selector, |c| c == ',')
        .into_iter()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for p in parts {
        if selector_part_is_data_mark_or_legend(p) {
            continue;
        }
        let cleaned = strip_negation_pseudos(p);
        let last_seg = cleaned
            .trim()
            .rsplit(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~'))
            .next()
            .unwrap_or("")
            .trim();
        let base = last_seg.split(':').next().unwrap_or("").split('[').next().unwrap_or("");
        if let Some(dot) = base.rfind('.') {
            let cls = &base[dot + 1..];
            if !cls.is_empty() && cls.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                out.push((false, cls.to_ascii_lowercase()));
                continue;
            }
        } else if let Some(hash) = base.rfind('#') {
            let id = &base[hash + 1..];
            if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                out.push((true, id.to_ascii_lowercase()));
                continue;
            }
        }
        // Unchecked branch with no simple class/id target (e.g. bare `section`):
        // cannot prove it only targets data marks.
        return None;
    }
    (!out.is_empty()).then_some(out)
}

/// In static HTML, check whether every element matching `selector` sits inside
/// a progress/meter/chart/legend data-mark container (within 2 ancestors).
fn html_elements_for_selector_are_data_marks(html: &str, selector: &str) -> bool {
    let Some(targets) = simple_selector_targets(selector) else {
        return false;
    };
    if html.is_empty() {
        return false;
    }
    const VOID_TAGS: &[&str] = &[
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr",
    ];
    let mut stack: Vec<(String, bool)> = Vec::new();
    let mut matched_any = false;
    let bytes = html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(rel) = html[i..].find('<') else { break };
        i += rel;
        if html[i..].starts_with("<!--") {
            match html[i + 4..].find("-->") {
                Some(end) => {
                    i += 4 + end + 3;
                    continue;
                }
                None => break,
            }
        }
        let Some(gt_rel) = html[i..].find('>') else { break };
        let tag_body = html[i + 1..i + gt_rel].trim();
        i += gt_rel + 1;
        if tag_body.is_empty() || tag_body.starts_with('!') || tag_body.starts_with('?') {
            continue;
        }
        if let Some(close) = tag_body.strip_prefix('/') {
            let cname = close.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
            if let Some(pos) = stack.iter().rposition(|(t, _)| *t == cname) {
                stack.truncate(pos);
            }
            continue;
        }
        let self_closing = tag_body.ends_with('/');
        let name_end = tag_body
            .find(|c: char| c.is_ascii_whitespace() || c == '/')
            .unwrap_or(tag_body.len());
        let tag_name = tag_body[..name_end].to_ascii_lowercase();
        let attrs = &tag_body[name_end..];
        // Skip raw text inside `<style>` / `<script>` blocks.
        if matches!(tag_name.as_str(), "style" | "script") && !self_closing {
            let closer = format!("</{tag_name}");
            let lower_tail = html[i..].to_ascii_lowercase();
            if let Some(end) = lower_tail.find(&closer) {
                i += end;
            }
            continue;
        }
        let is_dm = html_tag_is_data_mark_container(&tag_name, attrs);
        let hits_target = targets.iter().any(|(is_id, tok)| {
            if *is_id {
                attr_value_ci(attrs, "id").is_some_and(|v| v.trim().eq_ignore_ascii_case(tok))
            } else {
                attr_value_ci(attrs, "class")
                    .is_some_and(|v| v.split_whitespace().any(|c| c.eq_ignore_ascii_case(tok)))
            }
        });
        if hits_target {
            matched_any = true;
            let ancestor_dm = stack.iter().rev().take(2).any(|(_, dm)| *dm);
            if !is_dm && !ancestor_dm {
                return false;
            }
        }
        if !self_closing && !VOID_TAGS.contains(&tag_name.as_str()) {
            stack.push((tag_name, is_dm));
        }
    }
    matched_any
}

fn extract_gradient_colors(args: &str, custom_props: &crate::checks::css_scan::CustomProps) -> Vec<crate::color::Rgba> {
    let mut out = Vec::new();
    for stop in crate::checks::css_scan::split_top_level(args, |c| c == ',') {
        for tok in crate::checks::css_scan::split_top_level(stop, char::is_whitespace) {
            let resolved = crate::checks::css_scan::resolve_var_refs(tok, custom_props);
            if let Some(c) = crate::color::parse_any_color(Some(&resolved)) {
                if c.alpha_or_one() > 0.05 {
                    out.push(c);
                }
            }
        }
    }
    out
}

fn rgb_close(a: crate::color::Rgba, b: crate::color::Rgba) -> bool {
    (a.r - b.r).abs() <= 10.0 && (a.g - b.g).abs() <= 10.0 && (a.b - b.b).abs() <= 10.0
}

fn color_chroma(c: crate::color::Rgba) -> f64 {
    c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b)
}

fn normalize_gradient_args(s: &str) -> String {
    crate::checks::css_scan::split_top_level(s, |c| c == ',')
        .into_iter()
        .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(",")
}

/// For a repeating gradient written in an inline `style="..."` attribute (no
/// CSS selector), check whether every HTML element whose `style` carries that
/// gradient sits inside a progress/meter/chart/legend data-mark container
/// (within 2 ancestors).
fn html_inline_gradient_elements_are_data_marks(html: &str, grad_args: &str) -> bool {
    if html.is_empty() {
        return false;
    }
    let my_norm = normalize_gradient_args(grad_args);
    if my_norm.is_empty() {
        return false;
    }
    const VOID_TAGS: &[&str] = &[
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr",
    ];
    let mut stack: Vec<(String, bool)> = Vec::new();
    let mut matched_any = false;
    let bytes = html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(rel) = html[i..].find('<') else { break };
        i += rel;
        if html[i..].starts_with("<!--") {
            match html[i + 4..].find("-->") {
                Some(end) => {
                    i += 4 + end + 3;
                    continue;
                }
                None => break,
            }
        }
        let Some(gt_rel) = html[i..].find('>') else { break };
        let tag_body = html[i + 1..i + gt_rel].trim();
        i += gt_rel + 1;
        if tag_body.is_empty() || tag_body.starts_with('!') || tag_body.starts_with('?') {
            continue;
        }
        if let Some(close) = tag_body.strip_prefix('/') {
            let cname = close.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
            if let Some(pos) = stack.iter().rposition(|(t, _)| *t == cname) {
                stack.truncate(pos);
            }
            continue;
        }
        let self_closing = tag_body.ends_with('/');
        let name_end = tag_body
            .find(|c: char| c.is_ascii_whitespace() || c == '/')
            .unwrap_or(tag_body.len());
        let tag_name = tag_body[..name_end].to_ascii_lowercase();
        let attrs = &tag_body[name_end..];
        if matches!(tag_name.as_str(), "style" | "script") && !self_closing {
            let closer = format!("</{tag_name}");
            let lower_tail = html[i..].to_ascii_lowercase();
            if let Some(end) = lower_tail.find(&closer) {
                i += end;
            }
            continue;
        }
        let is_dm = html_tag_is_data_mark_container(&tag_name, attrs);
        if let Some(style_val) = attr_value_ci(attrs, "style") {
            let has_matching_grad = REPEATING_GRADIENT_RE
                .find_iter(&style_val)
                .any(|m| normalize_gradient_args(&style_val[m.end()..]) == my_norm);
            if has_matching_grad {
                matched_any = true;
                let ancestor_dm = stack.iter().rev().take(2).any(|(_, dm)| *dm);
                if !is_dm && !ancestor_dm {
                    return false;
                }
            }
        }
        if !self_closing && !VOID_TAGS.contains(&tag_name.as_str()) {
            stack.push((tag_name, is_dm));
        }
    }
    matched_any
}

/// Whether the repeating-gradient starting at `grad_start` in `style_text`
/// repeats a hatched pattern already used in a page key/legend (either via a
/// legend CSS rule with the same normalized gradient, or via an SVG `<pattern>`
/// / small hatched `<svg>` key swatch sharing the hatch's stroke/ground colors).
fn repeating_gradient_matches_legend_pattern(
    html: &str,
    style_text: &str,
    grad_start: usize,
    grad_args: &str,
) -> bool {
    // 1. CSS-to-CSS: another legend/key/swatch rule carries the same normalized gradient.
    let my_norm = normalize_gradient_args(grad_args);
    for m in REPEATING_GRADIENT_RE.find_iter(style_text) {
        if m.start() == grad_start {
            continue;
        }
        if let Some(other_sel) = enclosing_css_selector(style_text, m.start()) {
            let ol = strip_negation_pseudos(&other_sel);
            if (has_ident_token(&ol, "legend") || has_ident_token(&ol, "swatch") || has_ident_token(&ol, "key"))
                && normalize_gradient_args(&style_text[m.end()..]) == my_norm
            {
                return true;
            }
        }
    }
    if html.is_empty() {
        return false;
    }

    // 2. CSS-to-SVG `<pattern>` or compact legend `<svg>` swatch with matching hatch colors.
    let custom_props = crate::checks::css_scan::collect_css_custom_props(style_text);
    let stripe_colors = extract_gradient_colors(grad_args, &custom_props);
    if stripe_colors.is_empty() {
        return false;
    }
    // Also read any solid base color in the same declaration before the gradient
    // (e.g. `background: var(--frame) repeating-linear-gradient(...)`).
    let decl_start = style_text[..grad_start].rfind([';', '{']).map_or(0, |p| p + 1);
    let decl_prefix = &style_text[decl_start..grad_start];
    let decl_val = decl_prefix.split_once(':').map_or(decl_prefix, |(_, v)| v);
    let base_colors: Vec<crate::color::Rgba> = crate::checks::css_scan::split_top_level(decl_val, char::is_whitespace)
        .into_iter()
        .filter_map(|tok| {
            let resolved = crate::checks::css_scan::resolve_var_refs(tok, &custom_props);
            crate::color::parse_any_color(Some(&resolved)).filter(|c| c.alpha_or_one() > 0.05)
        })
        .collect();

    let lower_html = html.to_ascii_lowercase();
    let mut scan = 0usize;
    while let Some(rel) = lower_html[scan..].find("<pattern") {
        let start = scan + rel;
        let after = start + "<pattern".len();
        // Skip literal `<pattern>` prose/comments (valid SVG `<pattern id="...">`
        // always has whitespace before its attributes) so a comment never eats
        // through to a later real `</pattern>`.
        if !lower_html.as_bytes().get(after).is_some_and(u8::is_ascii_whitespace) {
            scan = after;
            continue;
        }
        let Some(open_rel) = lower_html[after..].find('>') else { break };
        let open_end = after + open_rel;
        let pat_id = attr_value_ci(&html[after..open_end], "id").unwrap_or_default();
        if pat_id.is_empty() || !html.contains(&format!("#{pat_id}")) {
            scan = after;
            continue;
        }
        let Some(end_rel) = lower_html[open_end..].find("</pattern>") else { break };
        let block = &html[start..open_end + end_rel + "</pattern>".len()];
        scan = open_end + end_rel + "</pattern>".len();

        if !block.to_ascii_lowercase().contains("<path") && !block.to_ascii_lowercase().contains("<line") {
            continue;
        }
        // Extract stroke & fill attribute colors inside `<pattern>`.
        let mut pat_strokes = Vec::new();
        let mut pat_fills = Vec::new();
        let mut p = open_end - start;
        while let Some(trel) = block[p..].find('<') {
            p += trel;
            let Some(gt) = block[p..].find('>') else { break };
            let inner = &block[p + 1..p + gt];
            p += gt + 1;
            if let Some(st) = attr_value_ci(inner, "stroke") {
                if let Some(c) = crate::color::parse_any_color(Some(&st)) {
                    pat_strokes.push(c);
                }
            }
            if let Some(fl) = attr_value_ci(inner, "fill") {
                if let Some(c) = crate::color::parse_any_color(Some(&fl)) {
                    pat_fills.push(c);
                }
            }
        }
        let stroke_hit = stripe_colors
            .iter()
            .any(|&sc| pat_strokes.iter().any(|&ps| rgb_close(sc, ps)));
        // When the SVG `<pattern>` defines a ground `<rect fill="...">`, require
        // the CSS hatch to carry the same ground color too so a single shared
        // stroke hue never silences an unrelated decorative surface.
        let ground_hit = if pat_fills.is_empty() {
            stripe_colors
                .iter()
                .any(|&sc| color_chroma(sc) >= 20.0 && pat_strokes.iter().any(|&ps| rgb_close(sc, ps)))
        } else {
            base_colors
                .iter()
                .chain(stripe_colors.iter())
                .any(|&gc| pat_fills.iter().any(|&pf| rgb_close(gc, pf)))
        };
        if stroke_hit && ground_hit {
            return true;
        }
    }
    false
}

pub(crate) fn repeating_gradient_is_exempt(
    html: &str,
    style_text: &str,
    grad_start: usize,
    grad_args: &str,
    selector: Option<&str>,
) -> bool {
    if let Some(sel) = selector {
        if selector_is_data_mark_or_legend(sel) {
            return true;
        }
        if html_elements_for_selector_are_data_marks(html, sel) {
            return true;
        }
    } else if html_inline_gradient_elements_are_data_marks(html, grad_args) {
        return true;
    }
    repeating_gradient_matches_legend_pattern(html, style_text, grad_start, grad_args)
}

/// The words that make "X theater" the dismissive idiom: a practice called a
/// performance of itself ("security theater", "growth theater"). Any other
/// word before "theater" names a building, a stage or a war zone ("the
/// official theater" of a ballet company, the PLA's "Southern Theater
/// Command"), so the list is closed.
const THEATER_DISMISSIVE_HEADS: &[&str] = &[
    "accessibility",
    "accountability",
    "agile",
    "alignment",
    "compliance",
    "diversity",
    "engagement",
    "governance",
    "growth",
    "hiring",
    "hygiene",
    "innovation",
    "inclusion",
    "kindness",
    "leadership",
    "metrics",
    "privacy",
    "process",
    "productivity",
    "quality",
    "safety",
    "security",
    "strategy",
    "sustainability",
    "transparency",
    "trust",
    "wellness",
];

fn pf(id: &str, snippet: String, selector: Option<String>) -> PatternFinding {
    PatternFinding {
        id: id.to_string(),
        snippet,
        selector,
        index: None,
        severity: None,
    }
}

/// What an engine that renders the page knows about it and the pattern pass
/// cannot read off the text. The default is what the file engines know:
/// nothing, so every decision comes from the stylesheet text.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PatternContext {
    /// Whether the page's painted root background is dark. `None` decides
    /// from dark background declarations in the style text.
    pub dark_page: Option<bool>,
}

/// How many candidates a one-candidate rule offers the `stands` gate of
/// [`check_html_patterns_picking`] before it reports none.
pub const PICK_MAX_CANDIDATES: usize = 16;

static CUSTOM_PROP_DECL_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(--[A-Za-z0-9_-]+)\s*:\s*$").expect("CUSTOM_PROP_DECL_RE"));

/// Whether the curve at `index` is the whole value of a custom property
/// that no `var()` in the style text reads. incredible.one defines
/// `--ease-bounce: cubic-bezier(.34, 1.56, .64, 1)` and never uses it, so
/// nothing on the page moves on it. A property some rule reads, or one read
/// through another property, keeps the finding.
fn bezier_is_unread_custom_property(style_text: &str, index: usize) -> bool {
    let before = &style_text[..index];
    let start = before.rfind([';', '{', '}']).map(|i| i + 1).unwrap_or(0);
    let Some(m) = CUSTOM_PROP_DECL_RE.captures(&before[start..]) else {
        return false;
    };
    let name = &m[1];
    let reads = Regex::new(&format!(r"var\(\s*{}\s*[,)]", regex::escape(name)));
    match reads {
        Ok(re) => !re.is_match(style_text),
        Err(_) => false,
    }
}

/// JS: checks.mjs#checkHtmlPatterns. `corpora` defaults to
/// `buildHtmlPatternCorpora(html)`. Findings' `index` fields are byte
/// offsets into `corpora.style_text`.
pub fn check_html_patterns(
    html: &str,
    corpora: Option<&HtmlPatternCorpora>,
) -> Vec<PatternFinding> {
    check_html_patterns_with(html, corpora, &PatternContext::default())
}

/// [`check_html_patterns`] with what a rendering engine knows about the page.
pub fn check_html_patterns_with(
    html: &str,
    corpora: Option<&HtmlPatternCorpora>,
    context: &PatternContext,
) -> Vec<PatternFinding> {
    check_html_patterns_picking(html, corpora, context, &|_| true)
}

/// [`check_html_patterns_with`] where a rule that reports only its first
/// candidate (bounce-easing, dark-glow, radial-halo,
/// repeating-stripes-gradient, codex-grid-background) reports the first one
/// `stands` accepts. A rendering engine passes its selector and paint gates,
/// so a candidate whose rule matches nothing it shows (a rule inside an
/// `@media` block that does not apply) does not hide a later one that
/// does. The file engines accept every candidate, which is the first. Each
/// rule offers `stands` at most [`PICK_MAX_CANDIDATES`] candidates: every
/// offer resolves a selector over the style text before it and the engine
/// then queries the page for it, so an unbounded walk over a large
/// stylesheet whose candidates all sit in rules nothing matches is
/// quadratic in the stylesheet.
pub fn check_html_patterns_picking(
    html: &str,
    corpora: Option<&HtmlPatternCorpora>,
    context: &PatternContext,
    stands: &dyn Fn(&PatternFinding) -> bool,
) -> Vec<PatternFinding> {
    let built;
    let corpora = match corpora {
        Some(c) => c,
        None => {
            built = build_html_pattern_corpora(html);
            &built
        }
    };
    let style_text = corpora.style_text.as_str();
    let class_text = corpora.class_text.as_str();
    let mut findings: Vec<PatternFinding> = Vec::new();

    // --- Color ---
    if PURPLE_HEX_RE.is_match(style_text) {
        if let Some(pm) = PURPLE_TEXT_RE.find(style_text) {
            let idx = advance_utf16(style_text, pm.start(), 1);
            findings.push(pf(
                "ai-color-palette",
                "Purple/violet accent colors detected".to_string(),
                enclosing_css_selector(style_text, idx),
            ));
        }
    }

    for gm in BG_CLIP_TEXT_RE.find_iter(style_text) {
        let start = retreat_utf16(style_text, gm.start(), 200);
        let end = advance_utf16(style_text, gm.end(), 200);
        let context = &style_text[start..end];
        if GRADIENT_CI_RE.is_match(context) && !context_gradients_are_one_colour(context) {
            findings.push(pf(
                "gradient-text",
                "background-clip: text + gradient".to_string(),
                enclosing_css_selector(style_text, gm.start()),
            ));
            break;
        }
    }
    if TW_BG_CLIP_TEXT_RE.is_match(class_text) && TW_BG_GRADIENT_TO_RE.is_match(class_text) {
        findings.push(pf(
            "gradient-text",
            "bg-clip-text + bg-gradient (Tailwind)".to_string(),
            None,
        ));
    }

    // --- Borders ---
    findings.extend(scan_css_text_for_pseudo_stripe(style_text));
    findings.extend(scan_css_text_for_inset_stripe(style_text));

    // --- Layout ---
    let mut spacing_values: Vec<f64> = Vec::new();
    for sm in SPACING_PX_RE.captures_iter(style_text) {
        let v = parse_int(&sm[1], 10);
        if v > 0.0 && v < 200.0 {
            spacing_values.push(v);
        }
    }
    for sm in GAP_PX_RE.captures_iter(style_text) {
        spacing_values.push(parse_int(&sm[1], 10));
    }
    for sm in TW_SPACE_RE.captures_iter(class_text) {
        spacing_values.push(parse_int(&sm[1], 10) * 4.0);
    }
    for sm in SPACING_REM_RE.captures_iter(style_text) {
        let v = math_round(parse_float(&sm[1]) * 16.0);
        if v > 0.0 && v < 200.0 {
            spacing_values.push(v);
        }
    }
    let rounded_spacing: Vec<f64> = spacing_values
        .iter()
        .map(|v| math_round(v / 4.0) * 4.0)
        .collect();
    if rounded_spacing.len() >= 10 {
        // `counts` as a JS object: keys are `String(v)`.
        let mut counts: Vec<(String, f64, usize)> = Vec::new(); // (key, numeric, count)
        for &v in &rounded_spacing {
            let key = number_to_string(v);
            if let Some(slot) = counts.iter_mut().find(|(k, _, _)| *k == key) {
                slot.2 += 1;
            } else {
                counts.push((key, v, 1));
            }
        }
        let max_count = counts.iter().map(|c| c.2).max().unwrap_or(0);
        let dominant_pct = max_count as f64 / rounded_spacing.len() as f64;
        // `[...new Set(roundedSpacing)].filter(v => v > 0)`
        let mut unique: Vec<f64> = Vec::new();
        for &v in &rounded_spacing {
            if !unique.iter().any(|u| (u.is_nan() && v.is_nan()) || *u == v) {
                unique.push(v);
            }
        }
        let unique: Vec<f64> = unique.into_iter().filter(|v| *v > 0.0).collect();
        if dominant_pct > 0.6 && unique.len() <= 3 {
            // JS sorts `Object.entries(counts)` by count and takes the first;
            // `dominantPct > 0.6` means the maximum is unique, so entry
            // order never decides.
            let dominant = &counts.iter().find(|c| c.2 == max_count).unwrap().0;
            // A page whose most common value is zero is resetting spacing
            // (mercury.com's Tailwind `p-0`, `md:p-0` and `pr-0`, 953 of 962
            // samples), not repeating one gap.
            if dominant != "0" {
                findings.push(pf(
                    "monotonous-spacing",
                    format!(
                        "~{}px used {}/{} times ({}%)",
                        dominant,
                        max_count,
                        rounded_spacing.len(),
                        number_to_string(math_round(dominant_pct * 100.0))
                    ),
                    None,
                ));
            }
        }
    }

    // --- Motion ---
    // The first declaration that names a bounce reports, as before, unless
    // the stylesheet shows that name's keyframes and they only pulse: a
    // loader dot scaling from nothing to its size and back is called
    // `sk-bounceDelay` and neither moves nor overshoots. Then the next
    // declaration is read, so a pulse never hides a bounce declared after it.
    // Every bounce-named token in a declaration's list is read the same way,
    // so a pulse listed first never hides a bounce listed after it.
    let mut offered = 0usize;
    for bm in BOUNCE_ANIM_RE.captures_iter(style_text) {
        if offered == PICK_MAX_CANDIDATES {
            break;
        }
        let list = &bm[1];
        let mut labels: Vec<String> = COMMA_WS_SPLIT_RE
            .split(list)
            .filter(|part| !part.is_empty() && BOUNCE_WORD_RE.is_match(part))
            .map(str::to_string)
            .collect();
        if labels.is_empty() {
            labels.push(js::trim(list).to_string());
        }
        let Some(label) = labels
            .into_iter()
            .find(|label| crate::checks::css_scan::css_keyframes_only_pulse(style_text, label) != Some(true))
        else {
            continue;
        };
        let finding = pf(
            "bounce-easing",
            format!("animation: {}", label),
            enclosing_css_selector(style_text, bm.get(0).unwrap().start()),
        );
        offered += 1;
        if stands(&finding) {
            findings.push(finding);
            break;
        }
    }

    let mut offered = 0usize;
    for bm in BEZIER_RE.captures_iter(style_text) {
        if offered == PICK_MAX_CANDIDATES {
            break;
        }
        let y1 = parse_float(&bm[2]);
        let y2 = parse_float(&bm[4]);
        if y1 < -0.1 || y1 > 1.1 || y2 < -0.1 || y2 > 1.1 {
            if bezier_is_unread_custom_property(style_text, bm.get(0).unwrap().start()) {
                continue;
            }
            let finding = pf(
                "bounce-easing",
                format!(
                    "cubic-bezier({}, {}, {}, {})",
                    &bm[1], &bm[2], &bm[3], &bm[4]
                ),
                enclosing_css_selector(style_text, bm.get(0).unwrap().start()),
            );
            offered += 1;
            if stands(&finding) {
                findings.push(finding);
                break;
            }
        }
    }

    findings.extend(scan_css_text_for_pulsing_dot(style_text, Some(html)));
    findings.extend(
        scan_html_for_shape_assembled_illustration(html)
            .into_iter()
            .map(|h| pf(&h.id, h.snippet, None)),
    );

    // Organic clip-path contours and rasters buried under washes or opacity
    findings.extend(scan_css_text_for_organic_clip_path(style_text));
    findings.extend(scan_css_text_for_buried_raster(style_text));

    findings.extend(scan_css_text_for_marquee(style_text, Some(html)));

    // --- Dark glow / chromatic halo shadows ---
    let glow_hits = scan_css_text_for_glow_with(style_text, context.dark_page);
    findings.extend(
        glow_hits
            .iter()
            .map(|h| pf("dark-glow", h.snippet.clone(), enclosing_css_selector(style_text, h.index)))
            .take(PICK_MAX_CANDIDATES)
            .find(|f| stands(f)),
    );
    let halo_hits = scan_css_text_for_radial_halo_with(style_text, context.dark_page);
    findings.extend(
        halo_hits
            .iter()
            .map(|h| pf("radial-halo", h.snippet.clone(), enclosing_css_selector(style_text, h.index)))
            .take(PICK_MAX_CANDIDATES)
            .find(|f| stands(f)),
    );

    // --- Generated-UI tells: repeating-gradient stripes ---
    findings.extend(
        REPEATING_GRADIENT_RE
            .find_iter(style_text)
            .filter_map(|sm| {
                let radial = js::to_lower_case(sm.as_str()).contains("radial");
                let args = &style_text[sm.end()..];
                if !repeating_gradient_repeats(args, radial) {
                    return None;
                }
                let sel = enclosing_css_selector(style_text, sm.start());
                if repeating_gradient_is_exempt(html, style_text, sm.start(), args, sel.as_deref()) {
                    return None;
                }
                Some(pf(
                    "repeating-stripes-gradient",
                    "repeating-gradient decorative stripes".to_string(),
                    sel,
                ))
            })
            .take(PICK_MAX_CANDIDATES)
            .find(|f| stands(f)),
    );

    // --- Generated-UI tells: two-axis grid-line background ---
    findings.extend(
        crate::checks::css_scan::grid_background_hits(style_text)
            .map(|h| pf("codex-grid-background", h.snippet.clone(), enclosing_css_selector(style_text, h.index)))
            .take(PICK_MAX_CANDIDATES)
            .find(|f| stands(f)),
    );

    // --- Generated-copy tells: "X theater" framing copy ---
    {
        let no_script = SCRIPT_BLOCK_RE.replace_all(html, " ");
        let no_style = STYLE_BLOCK_STRIP_RE.replace_all(&no_script, " ");
        let body_text = ANY_TAG_RE.replace_all(&no_style, " ");
        if let Some(tm) = THEATER_RE
            .captures_iter(&body_text)
            .find(|c| THEATER_DISMISSIVE_HEADS.contains(&js::to_lower_case(&c[1]).as_str()))
            .and_then(|c| c.get(0))
        {
            findings.push(pf(
                "theater-slop-phrase",
                format!("\"{}\"", js::trim(tm.as_str())),
                None,
            ));
        }
    }

    findings
}

/// Whether every gradient function written in a declaration's context
/// paints one colour ([`crate::checks::rules::gradient_stops_are_one_colour`]):
/// a `linear-gradient(rgb(14, 15, 18) 0%, rgb(14, 15, 18) 53%)` clipped to
/// text is solid type. With no gradient function read in full, no.
fn context_gradients_are_one_colour(context: &str) -> bool {
    // The window opens 200 characters before the clip. A `)` with no `(`
    // inside it closes a function that opened before the window: the
    // declaration's own gradient, cut, whose stops cannot be read. Then a
    // neighbouring one-colour gradient says nothing about it.
    let mut depth = 0i32;
    for c in context.chars() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    let lower = context.to_ascii_lowercase();
    let mut found = 0usize;
    let mut from = 0usize;
    while let Some(rel) = lower[from..].find("gradient(") {
        let open = from + rel + "gradient".len();
        let mut depth = 0i32;
        let mut close = None;
        for (i, c) in context[open..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(open + i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(close) = close else { return false };
        let function = format!("linear-gradient{}", &context[open..=close]);
        if !crate::checks::rules::gradient_stops_are_one_colour(&function) {
            return false;
        }
        found += 1;
        from = close + 1;
    }
    found > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values come from running the JS functions in Node.

    /// mercury.com: Tailwind resets (`p-0`, `md:p-0`, `pr-0`) are not a
    /// spacing choice, so a page of them plus a varied scale is not
    /// monotonous. Twin: a page that really uses one gap keeps the finding.
    #[test]
    fn monotonous_spacing_ignores_zero_resets() {
        let mono = |html: &str| check_html_patterns(html, None).iter().any(|f| f.id == "monotonous-spacing");
        let resets = "<div class=\"p-0 md:p-0 pr-0\"></div>".repeat(40);
        let varied = "<div class=\"p-2\"></div><div class=\"p-4\"></div><div class=\"p-6\"></div>".repeat(4);
        assert!(!mono(&format!("<html><body>{resets}{varied}</body></html>")));
        let one = "<div class=\"p-4\"></div>".repeat(20);
        assert!(mono(&format!("<html><body>{one}</body></html>")));
    }

    /// The stylesheet form reads every gradient in the clip's window: a
    /// one-colour fill there is solid type, but a declaration whose own ramp
    /// opened before the window is not read from a neighbour's fill.
    #[test]
    fn stylesheet_gradient_text_reads_one_colour_only_from_whole_gradients() {
        assert!(context_gradients_are_one_colour(
            "h2{background:linear-gradient(rgb(14, 15, 18) 0%, rgb(14, 15, 18) 53%);-webkit-background-clip:text}"
        ));
        assert!(!context_gradients_are_one_colour(
            "h2{background:linear-gradient(90deg,#111,#f0f);-webkit-background-clip:text}"
        ));
        // Cut by the window: the tail of a ramp, then a neighbour's fill.
        assert!(!context_gradients_are_one_colour(
            "ba(236, 72, 153, 0.9) 60%, rgba(59, 130, 246, 1) 100%);-webkit-background-clip:text}.chip{background:linear-gradient(#fff,#fff)}"
        ));
        assert!(!context_gradients_are_one_colour("h2{-webkit-background-clip:text}"));
    }

    /// freddiemac.com: a repeating gradient whose last stop sits at 100%, or
    /// has no position, draws its ramp once and never tiles.
    #[test]
    fn a_repeating_gradient_that_never_repeats_is_not_stripes() {
        assert!(!repeating_gradient_repeats("147deg, rgb(3, 46, 109), rgb(3, 46, 109) 40%, rgb(2, 29, 69) 80%, rgb(2, 29, 69)), none", false));
        assert!(!repeating_gradient_repeats("90deg, #eee, #ddd 100%)", false));
        assert!(repeating_gradient_repeats("45deg, #eee, #eee 10px, #fafafa 10px, #fafafa 20px)", false));
        assert!(repeating_gradient_repeats("to top, transparent 0, transparent calc(25% - 1px), var(--n) calc(25% - 1px), var(--n) 25%)", false));
        assert!(repeating_gradient_repeats("45deg, var(--a), var(--stripe))", false));
        // The period runs from the first stop: one at 80% tiles every 20%.
        assert!(repeating_gradient_repeats("90deg, #000 80%, #fff 90%, #000 100%)", false));
        // A full length written another way still draws once.
        assert!(!repeating_gradient_repeats("90deg, #000, #fff 100.0%)", false));
        assert!(!repeating_gradient_repeats("90deg, #000 0%, #fff calc(100%))", false));
        assert!(!repeating_gradient_repeats("from 0deg, #000, #fff 1turn)", false));
        assert!(!repeating_gradient_repeats("#000, #fff)", false));
        assert!(repeating_gradient_repeats("#000, #fff 50%)", false));
        // A unitless 0 is a zero, and a keyword colour opens the stop list.
        assert!(!repeating_gradient_repeats("90deg, #000 0, #fff 100%)", false));
        assert!(!repeating_gradient_repeats("transparent, #fff 100%)", false));
        assert!(!repeating_gradient_repeats("currentColor 0, #fff)", false));
        // A radial ramp to 100% covers the box only at the default size:
        // rings sized to the closest side, or to a stated radius, go on.
        assert!(!repeating_gradient_repeats("circle, #000 0%, #fff 100%)", true));
        assert!(!repeating_gradient_repeats("#000, #fff)", true));
        assert!(!repeating_gradient_repeats("ellipse farthest-corner at 20% 30%, #000, #fff 100%)", true));
        assert!(repeating_gradient_repeats("circle closest-side, #000 0%, #fff 100%)", true));
        assert!(repeating_gradient_repeats("closest-corner at 50% 50%, #000, #fff)", true));
        assert!(repeating_gradient_repeats("circle 40px at center, #000, #fff 100%)", true));
        assert!(repeating_gradient_repeats("farthest-side, #000, #fff 100%)", true));
        // Naming the colour space, before or after the shape, sizes nothing.
        assert!(!repeating_gradient_repeats("circle in srgb, #000 0%, #fff 100%)", true));
        assert!(!repeating_gradient_repeats("in oklch longer hue, #000, #fff)", true));
        assert!(!repeating_gradient_repeats("in hsl circle at 10% 20%, #000, #fff 100%)", true));
        assert!(!repeating_gradient_repeats("ellipse at top left in oklab, #000, #fff 100%)", true));
        assert!(repeating_gradient_repeats("circle closest-side in srgb, #000, #fff 100%)", true));
        assert!(repeating_gradient_repeats("in srgb 40px 20px at center, #000, #fff 100%)", true));
        let ids = |css: &str| -> Vec<String> {
            check_html_patterns(&format!("<style>{css}</style>"), None).into_iter().map(|f| f.id).collect()
        };
        let rings = ".r{background:repeating-radial-gradient(circle closest-side,#000 0%,#fff 100%)}";
        assert!(ids(rings).contains(&"repeating-stripes-gradient".to_string()));
        let once = ".a{background:repeating-linear-gradient(147deg,#032e6d,#032e6d 40%,#021d45)}";
        let tiles = ".b{background:repeating-linear-gradient(45deg,#eee,#eee 10px,#fafafa 10px,#fafafa 20px)}";
        assert!(!ids(once).contains(&"repeating-stripes-gradient".to_string()));
        // A later gradient that tiles still reports.
        assert!(ids(&format!("{once}{tiles}")).contains(&"repeating-stripes-gradient".to_string()));
    }

    /// REN-2880: hatched data marks (progress/meter fills, chart bars, legend
    /// swatches) and patterns repeated in a page key/legend encode material or
    /// data rather than decorative stripes, while ornament still reports.
    #[test]
    fn repeating_gradient_exempts_data_marks_and_legend_patterns() {
        let has_stripes = |html: &str| -> bool {
            check_html_patterns(html, None)
                .into_iter()
                .any(|f| f.id == "repeating-stripes-gradient")
        };

        // 1. Town-plan progress-bar fill inside `role="progressbar"`.
        assert!(!has_stripes(
            r#"<style>:root{--frame:#edcb5f}.fill{background:var(--frame) repeating-linear-gradient(135deg,transparent 0 5px,rgba(125,95,12,.55) 5px 6px)}</style>
               <div class="track" role="progressbar" aria-valuenow="60"><div class="fill"></div></div>"#
        ));

        // 2. Native progress pseudo-element / meter selector.
        assert!(!has_stripes(
            r#"<style>progress::-webkit-progress-value{background:repeating-linear-gradient(135deg,transparent 0 4px,rgba(0,0,0,.3) 4px 6px)}</style><progress value="60" max="100"></progress>"#
        ));

        // 3. Chart bar inside a `<figure role="img">`.
        assert!(!has_stripes(
            r#"<style>.projected{background:#e2e8f0 repeating-linear-gradient(45deg,transparent 0 4px,rgba(51,65,85,.35) 4px 6px)}</style>
               <figure role="img" aria-label="Revenue chart"><div class="projected"></div></figure>"#
        ));

        // 4. Legend swatch + matching series bar sharing the same repeating gradient.
        assert!(!has_stripes(
            r#"<style>
                 .legend-swatch{background:#ccfbf1 repeating-linear-gradient(135deg,transparent 0 4px,rgba(15,118,110,.45) 4px 5px)}
                 .series-bar{background:#ccfbf1 repeating-linear-gradient(135deg,transparent 0 4px,rgba(15,118,110,.45) 4px 5px)}
               </style>
               <div class="legend"><span class="legend-swatch"></span></div><div class="series-bar"></div>"#
        ));

        // 5. Pattern repeated from an SVG `<pattern>` referenced in a map key
        // (even when an earlier comment literally mentions `<pattern>`).
        assert!(!has_stripes(
            r##"<style>/* SVG <pattern> hatch */ :root{--frame:#edcb5f}.chip{background:var(--frame) repeating-linear-gradient(135deg,transparent 0 5px,rgba(125,95,12,.55) 5px 6px)}</style>
               <svg><defs><pattern id="framing" width="10" height="10"><rect width="10" height="10" fill="#edcb5f"/><path d="M0 10L10 0" stroke="#7d5f0c"/></pattern></defs><rect fill="url(#framing)" width="34" height="22"/></svg>
               <div class="chip">Framed</div>"##
        ));

        // Decorative stripes on a non-data hero/card still fire!
        assert!(has_stripes(
            r#"<style>.hero{background:#fef9ec repeating-linear-gradient(45deg,transparent 0 8px,rgba(180,120,20,.16) 8px 16px)}</style>
               <section class="hero"><h1>Launch</h1></section>"#
        ));
        // A decorative hero on a page that ALSO has an exempt progress bar still fires!
        assert!(has_stripes(
            r#"<style>
                 .fill{background:#edcb5f repeating-linear-gradient(135deg,transparent 0 5px,rgba(125,95,12,.55) 5px 6px)}
                 .hero{background:#eef2ff repeating-linear-gradient(-45deg,rgba(59,130,246,.14) 0 6px,transparent 6px 12px)}
               </style>
               <div role="progressbar" aria-valuenow="60"><div class="fill"></div></div>
               <section class="hero"><h1>Launch</h1></section>"#
        ));
        // Mixed selector `.fill, section` must NOT be exempted when `section` is decorative.
        assert!(has_stripes(
            r#"<style>.fill, section { background: #eef2ff repeating-linear-gradient(-45deg, rgba(59,130,246,.14) 0 6px, transparent 6px 12px) }</style>
               <div role="progressbar" aria-valuenow="60"><div class="fill"></div></div>
               <section><h1>Launch</h1></section>"#
        ));
        // Negated legend selector `section:not(.legend)` must NOT be exempted.
        assert!(has_stripes(
            r#"<style>section:not(.legend) { background: #eef2ff repeating-linear-gradient(-45deg, rgba(59,130,246,.14) 0 6px, transparent 6px 12px) }</style>
               <section><h1>Launch</h1></section>"#
        ));
        // Non-ASCII selector (e.g. `.café`) must never panic in `:not(...)` stripping.
        assert!(has_stripes(
            r#"<style>.café:not(.legend) { background: #eef2ff repeating-linear-gradient(-45deg, rgba(59,130,246,.14) 0 6px, transparent 6px 12px) }</style>
               <section class="café"><h1>Launch</h1></section>"#
        ));
        // Selector ending in `:not(...)` on a data-mark fill (`.fill:not(.disabled)`) stays exempt.
        assert!(!has_stripes(
            r#"<style>.fill:not(.disabled) { background: #edcb5f repeating-linear-gradient(135deg, transparent 0 5px, rgba(125,95,12,.55) 5px 6px) }</style>
               <div role="progressbar" aria-valuenow="60"><div class="fill"></div></div>"#
        ));
        // Inline `style="..."` on a progressbar fill is exempt, while inline `style` on a decorative section still fires.
        assert!(!has_stripes(
            r##"<div role="progressbar" aria-valuenow="60"><div style="background:repeating-linear-gradient(45deg,#000 0 2px,#fff 2px 4px)"></div></div>"##
        ));
        assert!(has_stripes(
            r##"<section style="background:repeating-linear-gradient(45deg,#000 0 2px,#fff 2px 4px)"><h1>Launch</h1></section>"##
        ));
        // A referenced SVG `<pattern>` with a different ground color does NOT silence an unrelated decorative hero sharing only the stroke hue.
        assert!(has_stripes(
            r##"<style>.hero { background: #ffffff repeating-linear-gradient(45deg, transparent 0 8px, #2563eb 8px 16px) }</style>
               <svg><defs><pattern id="water" width="10" height="10"><rect width="10" height="10" fill="#edcb5f"/><path d="M0 10L10 0" stroke="#2563eb"/></pattern></defs><rect fill="url(#water)" width="34" height="22"/></svg>
               <section class="hero"><h1>Launch</h1></section>"##
        ));
    }

    /// auradeballet.com's "official theater" and globaltimes.cn's "Southern
    /// Theater" Command name a building and a war zone.
    #[test]
    fn theater_framing_needs_a_dismissive_head() {
        let theater = |text: &str| -> Vec<String> {
            check_html_patterns(&format!("<p>{text}</p>"), None)
                .into_iter()
                .filter(|f| f.id == "theater-slop-phrase")
                .map(|f| f.snippet)
                .collect()
        };
        assert!(theater("The company returns to its official theater.").is_empty());
        assert!(theater("The PLA Southern Theater Command held drills.").is_empty());
        assert!(theater("Dance in any theater you like.").is_empty());
        assert_eq!(
            theater("The Southern Theater met. We cut the compliance theater.").as_slice(),
            ["\"compliance theater\""]
        );
    }

    #[test]
    fn corpora_match_node() {
        let c = build_html_pattern_corpora("a{b:c}");
        assert_eq!(
            (c.style_text.as_str(), c.class_text.as_str()),
            ("a{b:c}", "a{b:c}")
        );
        let c = build_html_pattern_corpora(
            "<style>.a{b:c}</style><div style=\"x:y\" class=\"p q\"><span class='r'>t</span></div><p STYLE='m:n'>&lt;div style=\"z\"&gt;</p>",
        );
        assert_eq!(c.style_text, ".a{b:c}\nstyle=\"x:y\"\nstyle='m:n'");
        assert_eq!(c.class_text, "p q\nr");
        let c = build_html_pattern_corpora("<!-- x --><div>");
        assert_eq!((c.style_text.as_str(), c.class_text.as_str()), ("", ""));
        let c = build_html_pattern_corpora("<style>a</style><style>b</style>");
        assert_eq!(c.style_text, "a\nb");
    }

    #[test]
    fn svg_attr_dim_lookbehind() {
        let scene = "<rect fill=\"red\"/><rect fill=\"blue\"/><rect fill=\"#0f0\"/><circle/><circle/><circle/><ellipse/><polygon/></svg>";
        let hits = scan_html_for_shape_assembled_illustration(&format!(
            "<svg stroke-width=\"1\" viewBox=\"0 0 400 300\">{scene}"
        ));
        assert_eq!(
            hits[0].snippet,
            "inline <svg> scene: 8 primitive shapes, ~400x300px, 3 fill colors"
        );
        assert!(scan_html_for_shape_assembled_illustration(&format!(
            "<svg stroke-width=\"1\" width=\"100\" viewBox=\"0 0 400 300\">{scene}"
        ))
        .is_empty());
        let nan = scan_html_for_shape_assembled_illustration(&format!(
            "<svg width=\".\" height=\".\">{scene}"
        ));
        assert_eq!(
            nan[0].snippet,
            "inline <svg> scene: 8 primitive shapes, ~NaNxNaNpx, 3 fill colors"
        );
    }

    #[test]
    fn shape_scene_reads_em_sizes_and_the_primitive_share() {
        let scene = "<rect fill=\"red\"/><rect fill=\"blue\"/><rect fill=\"#0f0\"/><circle/><circle/><circle/><ellipse/><polygon/>";
        let svg = |open: &str, extra: &str| {
            scan_html_for_shape_assembled_illustration(&format!("{open}{scene}{extra}</svg>"))
        };
        // nic.sa's wordmark: an em size renders at the text's scale.
        assert!(svg("<svg width=\"4.33em\" height=\"1em\" viewBox=\"0 0 3242 750\">", "").is_empty());
        assert_eq!(
            svg("<svg width=\"20em\" height=\"15rem\" viewBox=\"0 0 64 48\">", "")[0].snippet,
            "inline <svg> scene: 8 primitive shapes, ~320x240px, 3 fill colors"
        );
        // `stroke-width` in em is not the SVG's width.
        assert_eq!(svg("<svg stroke-width=\"1em\" viewBox=\"0 0 400 300\">", "").len(), 1);
        // A drawing of paths with a few primitives among them.
        let paths = "<path d=\"M0 0h1\"/>".repeat(25);
        assert!(svg("<svg viewBox=\"0 0 400 300\">", &paths).is_empty(), "8 of 33");
        let some_paths = "<path d=\"M0 0h1\"/>".repeat(24);
        assert_eq!(svg("<svg viewBox=\"0 0 400 300\">", &some_paths).len(), 1, "8 of 32");
        // Unused assets in `<defs>` change neither count.
        let unused = format!("<defs>{}</defs>", paths.repeat(2));
        assert_eq!(svg("<svg viewBox=\"0 0 400 300\">", &unused).len(), 1, "defs paths are not drawn");
        // Shapes in `<defs>` are drawn through the `<use>` that names them,
        // once per use, and not otherwise.
        let defs = |shapes: &str, uses: &str| {
            scan_html_for_shape_assembled_illustration(&format!(
                "<svg viewBox=\"0 0 400 300\"><defs>{shapes}</defs>{uses}</svg>"
            ))
            .len()
        };
        let icon = "<rect id=\"a\" fill=\"red\"/><circle id=\"b\" fill=\"blue\"/><ellipse id=\"c\" fill=\"#0f0\"/>";
        let eight = "<use href=\"#a\"/>".repeat(4) + &"<use xlink:href=\"#b\"/>".repeat(2) + &"<use href=\"#c\"/>".repeat(2);
        assert_eq!(defs(icon, &eight), 1, "eight referenced primitives");
        assert_eq!(defs(icon, "<use href=\"#a\"/>"), 0, "one use of one icon");
        assert_eq!(defs(icon, "<use href=\"#nope\"/>"), 0, "a use that names no asset");
        let unused_eight = "<rect id=\"x1\" fill=\"red\"/><rect id=\"x2\" fill=\"blue\"/><rect id=\"x3\" fill=\"#0f0\"/><circle id=\"x4\"/><circle id=\"x5\"/><circle id=\"x6\"/><ellipse id=\"x7\"/><polygon id=\"x8\"/>";
        assert_eq!(defs(unused_eight, "<use href=\"#x1\"/>"), 0, "one use among eight unused assets");
    }

    /// stripe.com's uptime chart: 14 of 16 rects 44px wide is a series of
    /// bars, not a scene. Twins: a skyline of equal-width windows with a
    /// sun and polygon roofs, and bars of all different sizes.
    #[test]
    fn a_series_of_equal_bars_is_a_chart_not_a_scene() {
        let svg = |inner: &str| {
            scan_html_for_shape_assembled_illustration(&format!(
                "<svg width=\"382\" height=\"210\" viewBox=\"0 0 382 210\">{inner}</svg>"
            ))
            .len()
        };
        let fills = "<rect width=\"380\" height=\"208\" fill=\"#fff\"/><rect width=\"380\" height=\"28\" fill=\"#f6f9fc\"/>";
        let bars: String = (0..14)
            .map(|i| format!("<rect x=\"{}\" y=\"{}\" width=\"44\" height=\"{}\" fill=\"#635bff\"/>", i * 26, 40 + i, 160 - i))
            .collect();
        assert_eq!(svg(&format!("{fills}{bars}")), 0, "an equal-width bar series");
        let tall: String = (0..14)
            .map(|i| format!("<rect x=\"{}\" y=\"40\" width=\"{}\" height=\"5.99\" fill=\"#635bff\"/>", i * 26, 10 + 3 * i))
            .collect();
        assert_eq!(svg(&format!("{fills}{tall}")), 0, "an equal-height timeline");
        let roofs = "<circle cx=\"300\" cy=\"30\" r=\"20\" fill=\"#ffd400\"/><polygon points=\"0,60 40,20 80,60\" fill=\"#a33\"/><polygon points=\"80,60 120,20 160,60\" fill=\"#a33\"/><polygon points=\"160,60 200,20 240,60\" fill=\"#a33\"/><polygon points=\"240,60 280,20 320,60\" fill=\"#a33\"/>";
        let windows: String = (0..10)
            .map(|i| format!("<rect x=\"{}\" y=\"100\" width=\"12\" height=\"{}\" fill=\"#9cf\"/>", i * 30, 12 + 5 * i))
            .collect();
        assert_eq!(svg(&format!("{fills}{windows}{roofs}")), 1, "a skyline with a sun and roofs");
        let mixed: String = (0..10)
            .map(|i| format!("<rect x=\"{}\" y=\"40\" width=\"{}\" height=\"{}\" fill=\"#635bff\"/>", i * 30, 10 + 7 * i, 20 + 9 * i))
            .collect();
        assert_eq!(svg(&format!("{fills}{mixed}")), 1, "bars of every size");
        let blocks = "<rect width=\"40\" height=\"40\" fill=\"#0b5\"/>".repeat(14);
        assert_eq!(svg(&format!("{fills}{blocks}")), 1, "a stack of equal blocks");
        // Past the primitive budget the series is not read, and the SVG
        // reports as before: the grouping compares every rect pair.
        let many: String = (0..401)
            .map(|i| format!("<rect x=\"{}\" y=\"40\" width=\"1\" height=\"{}\" fill=\"#635bff\"/>", i % 380, 10 + i % 150))
            .collect();
        assert_eq!(svg(&format!("{fills}{many}")), 1, "a series past the budget");
        let few: String = (0..300)
            .map(|i| format!("<rect x=\"{}\" y=\"40\" width=\"1\" height=\"{}\" fill=\"#635bff\"/>", i % 380, 10 + i % 150))
            .collect();
        assert_eq!(svg(&format!("{fills}{few}")), 0, "a series inside the budget");
        // A rect whose height comes from CSS is not counted: equal-width
        // tiles with no height attribute are not a series of bars.
        let css_sized: String = (0..14)
            .map(|i| format!("<rect x=\"{}\" y=\"40\" width=\"40\" fill=\"#0b5\"/>", i * 26))
            .collect();
        assert_eq!(svg(&format!("{fills}{css_sized}")), 1, "tiles sized by CSS");
    }

    #[test]
    fn spacing_and_theater_match_node() {
        let out = check_html_patterns(
            "<style>.a{padding:8px;margin:8px;gap:8px;padding-top:8px;margin-left:8px;padding:8px;margin:0.5rem;gap:5000000000px;padding:9px}</style><p class=\"p-2 gap-2\">security theater here</p>",
            None,
        );
        let snippets: Vec<&str> = out.iter().map(|f| f.snippet.as_str()).collect();
        assert_eq!(
            snippets,
            vec!["~8px used 10/11 times (91%)", "\"security theater\""]
        );
        let out = check_html_patterns(
            "<style>.a{padding:8px;margin:8px;gap:8px;padding-top:8px;margin-left:8px;padding:8px;margin:0.5rem;gap:8px;padding:9px;gap:9px;gap:9px}</style>",
            None,
        );
        assert_eq!(out[0].snippet, "~8px used 11/11 times (100%)");
    }

    /// Hover zoom on card imagery is a long-standing convention, so none of
    /// the shapes the retired `image-hover-transform` rule used to match are
    /// reported any more: the CSS rule on the image's own hover, the parent
    /// card's hover, and the utility-class forms (including the
    /// `group-hover:` prefix, which fires from the card rather than the
    /// image).
    #[test]
    fn image_hover_zoom_is_silent() {
        let out = check_html_patterns(
            "<style>.card img{transition:transform .3s}.card img:hover{transform:scale(1.05)}.card:hover img{transform:scale(1.04)}</style>\
             <a class=\"card group\"><img class=\"transition-transform group-hover:scale-[1.04] hover:scale-105\" src=\"a.png\" width=\"240\" height=\"160\" alt=\"Card thumbnail\" /></a>",
            None,
        );
        assert!(out.is_empty(), "unexpected findings: {out:?}");
    }
    /// epcco.com.sa: SpinKit's loader dots run `sk-circleBounceDelay`, which
    /// scales a dot from nothing to its size and back.
    #[test]
    fn a_bounce_name_whose_keyframes_only_pulse_is_not_a_bounce() {
        let bounce = |css: &str| -> Vec<String> {
            check_html_patterns(&format!("<style>{css}</style>"), None)
                .into_iter()
                .filter(|f| f.id == "bounce-easing")
                .map(|f| f.snippet)
                .collect()
        };
        let spinner = ".sk-child:before{animation:sk-circleBounceDelay 1.2s infinite ease-in-out both}\
@keyframes sk-circleBounceDelay{0%,80%,100%{transform:scale(0)}40%{transform:scale(1)}}";
        assert!(bounce(spinner).is_empty());
        // The pulse does not hide a bounce declared after it.
        let both = format!("{spinner} .ball{{animation:bounce 1s infinite}} @keyframes bounce{{0%,100%{{transform:translateY(-25%)}}50%{{transform:none}}}}");
        assert_eq!(bounce(&both), vec!["animation: bounce".to_string()]);
        // Keyframes the stylesheet does not show keep the finding.
        assert_eq!(
            bounce(".sk-child:before{animation:sk-circleBounceDelay 1.2s infinite}"),
            vec!["animation: sk-circleBounceDelay".to_string()]
        );
        // A pop past full size is a bounce.
        assert_eq!(
            bounce(".badge{animation:bounce-in .4s} @keyframes bounce-in{0%{transform:scale(0)}60%{transform:scale(1.15)}100%{transform:scale(1)}}"),
            vec!["animation: bounce-in".to_string()]
        );
        // review of #947: a pulse listed first in one declaration does not
        // hide a bounce listed after it in the same list.
        let listed = ".dot{animation:sk-bounceDelay 1s infinite, bounce-in .4s}\
@keyframes sk-bounceDelay{0%,100%{transform:scale(0)}50%{transform:scale(1)}}\
@keyframes bounce-in{0%{transform:scale(0)}60%{transform:scale(1.15)}100%{transform:scale(1)}}";
        assert_eq!(bounce(listed), vec!["animation: bounce-in".to_string()]);
        // A list of pulses alone stays quiet.
        let pulses = ".dot{animation:sk-bounceDelay 1s infinite, sk-bounceDelay2 2s infinite}\
@keyframes sk-bounceDelay{0%,100%{transform:scale(0)}50%{transform:scale(1)}}\
@keyframes sk-bounceDelay2{0%,100%{opacity:0}50%{opacity:1}}";
        assert!(bounce(pulses).is_empty());
    }

    /// Review of #1042: each one-candidate rule offers the gate a bounded
    /// number of candidates, so a large stylesheet whose candidates all sit
    /// in rules the page does not show costs a fixed number of selector
    /// reads per rule, not one per candidate.
    #[test]
    fn picking_offers_each_rule_a_bounded_number_of_candidates() {
        let mut css = String::new();
        for i in 0..200 {
            css.push_str(&format!(
                ".gone{i} {{ box-shadow: 0 0 16px rgba(26, 58, 214, 0.8); background: repeating-linear-gradient(45deg,#000 0 2px,#fff 2px 4px); transition: transform .3s cubic-bezier(.2,1.4,.4,1); animation: bounce-in 1s }}\n"
            ));
        }
        let offers = std::cell::RefCell::new(std::collections::HashMap::<String, usize>::new());
        let found = check_html_patterns_picking(
            &format!("<style>{css}</style>"),
            None,
            &PatternContext::default(),
            &|f| {
                *offers.borrow_mut().entry(f.id.clone()).or_default() += 1;
                false
            },
        );
        assert!(found.iter().all(|f| !matches!(f.id.as_str(), "dark-glow" | "repeating-stripes-gradient" | "bounce-easing")));
        let offers = offers.into_inner();
        for id in ["dark-glow", "repeating-stripes-gradient"] {
            assert_eq!(offers.get(id).copied(), Some(PICK_MAX_CANDIDATES), "{id}");
        }
        // Two forms, the animation name and the curve, each bounded.
        assert_eq!(offers.get("bounce-easing").copied(), Some(2 * PICK_MAX_CANDIDATES));
    }

    /// observations-1004 row 25 (incredible.one 10048475): a bounce curve
    /// that is only the value of a custom property no `var()` reads moves
    /// nothing. Read by a rule, or written into a transition directly, it
    /// reports; an unread curve does not hide a used one after it.
    #[test]
    fn an_unread_custom_property_curve_is_not_a_bounce() {
        let bounce = |css: &str| -> Vec<String> {
            check_html_patterns(&format!("<style>{css}</style>"), None)
                .into_iter()
                .filter(|f| f.id == "bounce-easing")
                .map(|f| f.snippet)
                .collect()
        };
        let defined = ":root{--ease-bounce: cubic-bezier(.34, 1.56, .64, 1); --ease-out: ease-out}";
        assert!(bounce(defined).is_empty(), "defined, never read");
        assert_eq!(
            bounce(&format!("{defined} .pop{{transition: transform .3s var(--ease-bounce)}}")),
            vec!["cubic-bezier(.34, 1.56, .64, 1)".to_string()],
            "read by a rule"
        );
        assert_eq!(
            bounce(&format!("{defined} .pop{{transition: transform .3s var( --ease-bounce , ease)}}")),
            vec!["cubic-bezier(.34, 1.56, .64, 1)".to_string()],
            "read with a fallback"
        );
        assert_eq!(
            bounce(&format!("{defined} .pop{{transition: transform .3s cubic-bezier(.2, 1.4, .4, 1)}}")),
            vec!["cubic-bezier(.2, 1.4, .4, 1)".to_string()],
            "a used curve after an unread one"
        );
        assert_eq!(
            bounce(".pop{transition: transform .3s cubic-bezier(.34, 1.56, .64, 1)}"),
            vec!["cubic-bezier(.34, 1.56, .64, 1)".to_string()],
            "written directly"
        );
        // A property whose name only starts like the defined one does not
        // read it.
        assert!(bounce(&format!("{defined} .pop{{transition: transform .3s var(--ease-bounce-soft)}}")).is_empty());
    }

    #[test]
    fn purple_gradient_stops_cover_violet_700_and_purple_600_700() {
        let purple_hits = |gradient: &str| -> usize {
            let html = format!(
                "<style>body{{ background: {gradient}; color: #fff }}</style><h1>Hello</h1>"
            );
            check_html_patterns(&html, None)
                .into_iter()
                .filter(|f| f.id == "ai-color-palette")
                .count()
        };
        assert_eq!(purple_hits("linear-gradient(135deg, #6d28d9, #4f46e5)"), 1);
        assert_eq!(purple_hits("linear-gradient(135deg, #9333ea, #2563eb)"), 1);
        assert_eq!(purple_hits("linear-gradient(135deg, #7e22ce, #1e293b)"), 1);
        assert_eq!(purple_hits("linear-gradient(135deg, #2563eb, #1d4ed8)"), 0);
    }
}
