//! The shared half of the in-page rule set: the DOM probe trait every engine
//! implements ([`dom::Dom`]), the snapshot implementation and its selector
//! engine, the test fake, and the plain-data types the browser checks take
//! in and hand back. The checks themselves live in `impeccable-core`.
//!
//! - `dom`: the [`dom::Dom`] trait, `ElId`, `Rect`, shared helpers.
//! - `snapshot`: [`snapshot::SnapshotDom`], the trait over a serialized page
//!   (the extension's CSP-proof path); `selector`: the Chrome-flavored
//!   selector engine it matches with.
//! - `fake_dom`: a table-driven fake for unit tests (test builds only).
//! - `visual`: the plain-data plans and rects of the visual-contrast
//!   subsystem.

pub mod dom;
#[cfg(any(test, feature = "fake-dom"))]
pub mod fake_dom;

pub mod selector;
pub mod snapshot;
pub mod visual;

use serde::{Deserialize, Serialize};

pub use dom::{Dom, DrawnBounds, ElId, GlyphEdges, GlyphEnd, GlyphStart, Rect};

/// The `{ type, detail, severity?, ignoreValue? }` shape the overlay loop
/// carries (`checkElement*DOM(el).map(f => ({ type: f.id, detail: f.snippet }))`).
/// Field order matches the JS object literal so serialized JSON is byte-equal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserFinding {
    #[serde(rename = "type")]
    pub type_: String,
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    #[serde(
        default,
        rename = "ignoreValue",
        skip_serializing_if = "Option::is_none"
    )]
    pub ignore_value: Option<String>,
}

impl BrowserFinding {
    pub fn new(type_: impl Into<String>, detail: impl Into<String>) -> Self {
        BrowserFinding {
            type_: type_.into(),
            detail: detail.into(),
            severity: None,
            ignore_value: None,
        }
    }
    /// `{ type: f.id, detail: f.snippet }` from a Section 3 hit.
    /// The hit's own severity, when it carries one, travels with it.
    pub fn from_hit(hit: &crate::rules::types::RuleHit) -> Self {
        let mut f = BrowserFinding::new(hit.id.clone(), hit.snippet.clone());
        f.severity = hit.severity.clone();
        f
    }
    /// `{ type: f.id, detail: f.snippet }` from a measures Finding.
    pub fn from_measure(f: &crate::css::measures::Finding) -> Self {
        BrowserFinding::new(f.id.clone(), f.snippet.clone())
    }
}

/// A finding attributed to an element (`{ el, type, detail }` from the
/// page-level checks that name their own target). `el == None` means "the
/// check attributes to document.body" (JS `f.el || document.body`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ElFinding {
    pub el: Option<ElId>,
    pub finding: BrowserFinding,
}

/// One entry of the driver's group map: `{ el, findings }` in insertion order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FindingGroup {
    pub el: ElId,
    pub findings: Vec<BrowserFinding>,
}

/// One `{ rule, value }` entry of `window.__IMPECCABLE_CONFIG__.disabledValues`:
/// a project `ignoreValues` waiver the live overlay resolved for this page
/// (live-browser-ignores.js) and forwarded for the scan to apply where the
/// findings are assembled. Rule and value are carried raw; the driver
/// normalizes them the way the CLI's `isIgnoredFindingValue` does.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DisabledValue {
    pub rule: String,
    pub value: String,
}

/// JS `.filter(e => e && typeof e === 'object' && e.rule && e.value)` over
/// whatever the page put on the config. `__IMPECCABLE_CONFIG__` arrives in
/// whatever state it was written in, so a hand-edited entry of the wrong
/// shape is dropped rather than failing the parse of the whole config.
fn de_disabled_values<'de, D>(de: D) -> Result<Vec<DisabledValue>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = serde_json::Value::deserialize(de)?;
    let Some(items) = raw.as_array() else {
        return Ok(Vec::new());
    };
    Ok(items
        .iter()
        .filter_map(|entry| {
            let obj = entry.as_object()?;
            // JS `String(e.rule)` after the truthiness filter: an empty
            // string and a numeric 0 are both falsy, so both drop the entry.
            let text = |key: &str| match obj.get(key) {
                Some(serde_json::Value::String(s)) => s.clone(),
                Some(serde_json::Value::Number(n)) => {
                    let v = n.as_f64().unwrap_or(0.0);
                    if v == 0.0 {
                        String::new()
                    } else {
                        crate::js::number_to_string(v)
                    }
                }
                _ => String::new(),
            };
            let rule = text("rule");
            let value = text("value");
            if rule.is_empty() || value.is_empty() {
                return None;
            }
            Some(DisabledValue { rule, value })
        })
        .collect())
}

/// What the bundle passes into `collectBrowserFindings`: extension mode and
/// the relevant slice of `window.__IMPECCABLE_CONFIG__`.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserConfig {
    #[serde(default)]
    pub extension_mode: bool,
    /// `window.__IMPECCABLE_CONFIG__?.disabledRules || []` (only honored in
    /// extension mode, exactly as the JS reads it).
    #[serde(default)]
    pub disabled_rules: Vec<String>,
    /// `window.__IMPECCABLE_CONFIG__?.disabledValues || []` (only honored in
    /// extension mode, exactly as the JS reads it). `disabled_rules` waives
    /// whole rules; these waive one reported value of one rule, which is how
    /// a project entry like `overused-font = "geist mono"` reaches the
    /// overlay. Serialized as `disabledValues`.
    #[serde(default, deserialize_with = "de_disabled_values")]
    pub disabled_values: Vec<DisabledValue>,
    /// `window.__IMPECCABLE_CONFIG__?.skipScan === true` (only honored in
    /// extension mode): the page is waived wholesale by detector.ignoreFiles,
    /// so every scan stage answers empty.
    #[serde(default)]
    pub skip_scan: bool,
    /// When true, return every element a rule hits without folding repeats
    /// into `(and N more)` or dropping duplicate elements via `SafeTagTextSeen`
    /// / `DesignSeen`, and return an empty `collapsed` list so the visual
    /// contrast pass checks every element. Defaults to false so CLI and normal
    /// page scans stay unchanged.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unfold_repeats: bool,
    /// `window.__IMPECCABLE_CONFIG__?.designSystem`, raw.
    #[serde(default)]
    pub design_system: Option<serde_json::Value>,
    /// `window.__IMPECCABLE_CONFIG__?.lineLengthMax` (any JSON value; the JS
    /// applies `|| 80`).
    #[serde(default)]
    pub line_length_max: Option<serde_json::Value>,
    /// Rules whose findings the host removes from the report after the scan
    /// (the CLI's `ignoreRules`, a rule outside every requested `--scope`).
    /// Read in any mode, and only where one rule's finding stands in for
    /// another's: a finding nobody will see speaks for nothing (a
    /// `low-contrast` finding that vanishing ink would let take the place of
    /// the element's size findings). No finding is filtered by it here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unreported_rules: Vec<String>,
    /// Page URL (or pathname) supplied by the host when scanning a URL or
    /// replaying a capture, used to distinguish inner content paths (`/blog/`,
    /// `/docs/`, `/products/`, ...) from marketing heroes (REN-2693).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_url: Option<String>,
    /// The installed rule pack, when the host linked one in
    /// ([`crate::rule_pack`]). Not part of the JSON config: a pack is a Rust
    /// value, so it is skipped in both directions and a config parsed from
    /// the page carries `None`.
    #[serde(skip)]
    pub rule_pack: Option<&'static dyn crate::rule_pack::RulePack>,
}

impl BrowserConfig {
    /// JS `(window.__IMPECCABLE_CONFIG__?.lineLengthMax) || 80`.
    pub fn line_max(&self) -> f64 {
        match &self.line_length_max {
            Some(serde_json::Value::Number(n)) => {
                let v = n.as_f64().unwrap_or(f64::NAN);
                if crate::js_ext_a::num_truthy(v) {
                    v
                } else {
                    80.0
                }
            }
            Some(serde_json::Value::String(s)) if !s.is_empty() => {
                // JS keeps the string; `textLen > lineMax` then compares
                // number-to-string. Coerce like `>` would.
                let v = crate::js::string_to_number(s);
                if v.is_nan() {
                    f64::NAN
                } else {
                    v
                }
            }
            _ => 80.0,
        }
    }
}

/// JS: checks.mjs#measureHiddenTextDOM() result.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HiddenTextMeasure {
    #[serde(with = "crate::js::json_number")]
    pub total_chars: f64,
    #[serde(with = "crate::js::json_number")]
    pub hidden_chars: f64,
    pub hidden_samples: Vec<String>,
    /// Text inside sliders that never started (every slide hidden), left
    /// out of both counts: whether a visitor meets it is a question about
    /// the capture, not the page (corpus decision r6-t6-hidden-scroll-linked).
    /// Omitted from the JSON when zero.
    #[serde(default, skip_serializing_if = "is_zero", with = "crate::js::json_number")]
    pub unstarted_slider_chars: f64,
    /// Up to three of those sliders' text, 40 characters each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unstarted_slider_samples: Vec<String>,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// The result of `collectBrowserFindings()`: the group map in insertion
/// order and the page-level list (banner content).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectResult {
    pub groups: Vec<FindingGroup>,
    pub page_level: Vec<BrowserFinding>,
    /// Elements whose `low-contrast` verdict another finding now counts
    /// (` (and N more)`): copies collapsed onto the pair's reporting element
    /// and copies the SAFE_TAGS dedupe counted. A later pass that scores
    /// contrast by element (the visual-contrast analyses and pixel reads)
    /// treats them as reported.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collapsed: Vec<dom::ElId>,
}
