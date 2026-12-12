//! `hover-layout-shift`: layout that moves when a control is hovered or
//! focused. URL scans only: it forces `:hover`, then `:focus` with
//! `:focus-visible`, on each interactive element through
//! `CSS.forcePseudoState`, which no static read and no snapshot can do.
//!
//! For each element the page reports the boxes of the element, its siblings
//! and its ancestors up to `body` at rest, in each state, and at rest again
//! ([`MEASURE_JS`]); [`compare`] decides. A box whose own or inherited
//! transform (`transform`, `translate`, `scale`, `rotate`) differs between
//! the two reads moved by transform and is left out, so a lift or a scale on
//! hover stays quiet, as does any change in paint (color, shadow, outline,
//! opacity), which moves no box. A state that moves or resizes a sibling,
//! resizes an ancestor, or resizes the element's own box by more than
//! [`TOLERANCE_PX`] is reported, once per element, naming the property that
//! changed ([`cause`]) when it is one an author sets on a state.
//!
//! Transitions are off for the pass (an inspector stylesheet, never a page
//! element), so each read sees the state's end value. Animations run on:
//! turning them off would restart every entrance animation when they came
//! back. An element whose boxes do not come back to rest when its states are
//! released is on a page that moves on its own (a carousel, a ticker), and
//! reports nothing. Everything is put back as it was: forced states, the
//! stylesheet, the page global.

use crate::cdp::{CdpError, Page};
use impeccable_core::browser::{Dom, ElId};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub const RULE: &str = "hover-layout-shift";

/// What a control matches: links, buttons, form fields, disclosure
/// summaries and anything in the tab order.
pub const SELECTOR: &str = "a[href], button, [role=\"button\"], input:not([type=\"hidden\"]), select, textarea, summary, [tabindex]:not([tabindex^=\"-\"])";

/// At most this many shown controls per page, the first in document order
/// (where the navigation and the first calls to action are).
pub const CAP: usize = 60;

/// The pass stops starting new elements once its probe loop has spent this
/// long; what it did not reach is said in a note and on each finding.
pub const BUDGET: Duration = Duration::from_millis(1500);

/// A box that moves or resizes by more than this, in CSS pixels, moved.
pub const TOLERANCE_PX: f64 = 0.5;

/// At most this many siblings, the nearest, are measured per element.
const SIBLINGS: usize = 24;

/// The computed properties [`cause`] reads, in this order.
const CAUSE_PROPS: [&str; 15] = [
    "borderTopWidth",
    "borderRightWidth",
    "borderBottomWidth",
    "borderLeftWidth",
    "paddingTop",
    "paddingRight",
    "paddingBottom",
    "paddingLeft",
    "marginTop",
    "marginRight",
    "marginBottom",
    "marginLeft",
    "fontWeight",
    "fontSize",
    "letterSpacing",
];

const NO_TRANSITIONS: &str = "*,*::before,*::after{transition:none!important}";

/// Lists the shown controls and installs `globalThis.__impeccableHoverShift`,
/// whose `measure(k)` reads the boxes of the `k`th one.
fn setup_js() -> String {
    format!(
        r#"(() => {{
  const SEL = {sel};
  const all = [...document.querySelectorAll(SEL)];
  const els = [], picked = [];
  let shown = 0;
  const label = el => {{
    const t = (el.innerText || el.getAttribute('aria-label') || el.getAttribute('title') || el.value || el.getAttribute('placeholder') || '').replace(/\s+/g, ' ').trim();
    return t.length > 40 ? t.slice(0, 39).trimEnd() + '…' : t;
  }};
  const path = el => {{
    if (el.id && document.querySelectorAll('#' + CSS.escape(el.id)).length === 1) return '#' + CSS.escape(el.id);
    const parts = [];
    for (let n = el; n && n !== document.body && n !== document.documentElement && parts.length < 10; n = n.parentElement) {{
      if (n.id && document.querySelectorAll('#' + CSS.escape(n.id)).length === 1) {{ parts.unshift('#' + CSS.escape(n.id)); break; }}
      let i = 1;
      for (let s = n.previousElementSibling; s; s = s.previousElementSibling) if (s.tagName === n.tagName) i++;
      parts.unshift(n.tagName.toLowerCase() + ':nth-of-type(' + i + ')');
    }}
    return parts.join(' > ');
  }};
  const waived = el => {{
    for (let n = el; n; n = n.parentElement || (n.getRootNode && n.getRootNode().host) || null) {{
      if (!n.hasAttribute || !n.hasAttribute('data-impeccable-ignore')) continue;
      const raw = (n.getAttribute('data-impeccable-ignore') || '').trim().toLowerCase();
      const parts = raw ? raw.split(/[\s,]+/).filter(Boolean) : [];
      if (!parts.length || parts.includes('*') || parts.includes({rule})) return true;
    }}
    return false;
  }};
  for (let i = 0; i < all.length; i++) {{
    const el = all[i];
    const r = el.getBoundingClientRect();
    if (r.width < 1 || r.height < 1) continue;
    if (getComputedStyle(el).visibility !== 'visible' || el.closest('[inert]') || waived(el)) continue;
    shown++;
    if (els.length < {cap}) {{
      els.push(el);
      picked.push({{ index: i, tag: el.tagName.toLowerCase(), label: label(el), path: path(el) }});
    }}
  }}
  const PROPS = {props};
  const tf = n => {{
    const s = getComputedStyle(n);
    const v = s.transform + ' ' + s.translate + ' ' + s.scale + ' ' + s.rotate;
    return v === 'none none none none' ? '' : v;
  }};
  const box = (n, sig) => {{
    const r = n.getBoundingClientRect();
    return [r.left + scrollX, r.top + scrollY, r.width, r.height, sig];
  }};
  globalThis.__impeccableHoverShift = {{
    measure(k) {{
      const el = els[k];
      if (!el || !el.isConnected) return null;
      const ancestors = [];
      for (let a = el.parentElement; a && a !== document.documentElement; a = a.parentElement) ancestors.push(a);
      const sigs = new Array(ancestors.length);
      let acc = '';
      for (let j = ancestors.length - 1; j >= 0; j--) {{ acc = tf(ancestors[j]) + '/' + acc; sigs[j] = acc; }}
      const above = sigs[0] || '';
      let sibs = [];
      if (el.parentElement) {{
        const kids = [...el.parentElement.children];
        const at = kids.indexOf(el);
        sibs = kids.map((s, i) => [s, Math.abs(i - at)]).filter(([s]) => s !== el)
          .sort((a, b) => a[1] - b[1]).slice(0, {siblings}).map(([s]) => s);
      }}
      const cs = getComputedStyle(el);
      return {{
        own: box(el, tf(el) + '/' + above),
        siblings: sibs.map(s => box(s, tf(s) + '/' + above)),
        ancestors: ancestors.map((a, j) => box(a, sigs[j])),
        style: PROPS.map(p => cs[p]),
      }};
    }},
  }};
  return {{ all: all.length, shown, picked: picked.map((p, k) => ({{ ...p, rest: globalThis.__impeccableHoverShift.measure(k) }})) }};
}})()"#,
        sel = serde_json::to_string(SELECTOR).unwrap(),
        rule = serde_json::to_string(RULE).unwrap(),
        cap = CAP,
        props = serde_json::to_string(&CAUSE_PROPS).unwrap(),
        siblings = SIBLINGS,
    )
}

const MEASURE_JS: &str = "globalThis.__impeccableHoverShift.measure";
const TEARDOWN_JS: &str = "delete globalThis.__impeccableHoverShift";

/// One box: its document rect and the transforms that place it.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxRead {
    pub rect: [f64; 4],
    pub transforms: String,
}

/// Everything one read of an element reports.
#[derive(Debug, Clone, PartialEq)]
pub struct Measure {
    pub own: BoxRead,
    pub siblings: Vec<BoxRead>,
    pub ancestors: Vec<BoxRead>,
    /// [`CAUSE_PROPS`], computed, in order.
    pub style: Vec<String>,
}

impl Measure {
    pub fn from_value(v: &Value) -> Option<Measure> {
        let read = |b: &Value| -> Option<BoxRead> {
            let a = b.as_array()?;
            let n = |i: usize| a.get(i).and_then(Value::as_f64);
            Some(BoxRead {
                rect: [n(0)?, n(1)?, n(2)?, n(3)?],
                transforms: a.get(4)?.as_str()?.to_string(),
            })
        };
        let list = |k: &str| -> Option<Vec<BoxRead>> { v.get(k)?.as_array()?.iter().map(read).collect() };
        Some(Measure {
            own: read(v.get("own")?)?,
            siblings: list("siblings")?,
            ancestors: list("ancestors")?,
            style: v
                .get("style")?
                .as_array()?
                .iter()
                .map(|s| s.as_str().unwrap_or("").to_string())
                .collect(),
        })
    }
}

/// What a state did to the layout around an element.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shift {
    /// How far the element's own box grew or shrank, when it did.
    pub own_px: f64,
    pub siblings: usize,
    pub sibling_px: f64,
    pub ancestors: usize,
    pub ancestor_px: f64,
}

impl Shift {
    fn any(&self) -> bool {
        self.own_px > 0.0 || self.siblings > 0 || self.ancestors > 0
    }
    /// The largest move this shift names.
    fn px(&self) -> f64 {
        self.own_px.max(self.sibling_px).max(self.ancestor_px)
    }
}

fn delta(a: &[f64; 4], b: &[f64; 4]) -> (f64, f64) {
    let moved = (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
    let resized = (a[2] - b[2]).abs().max((a[3] - b[3]).abs());
    (moved, resized)
}

/// What changed between `rest` and `state`, or `None` when nothing moved
/// by more than [`TOLERANCE_PX`] except by transform, or when the two reads
/// do not describe the same boxes. The element's own box counts only when
/// it resized: a box nudged by `top`/`left` alone moves nothing else.
/// Ancestors count when they resize; a move of theirs is never the
/// element's doing.
pub fn compare(rest: &Measure, state: &Measure) -> Option<Shift> {
    if rest.siblings.len() != state.siblings.len() || rest.ancestors.len() != state.ancestors.len() {
        return None;
    }
    let mut shift = Shift::default();
    if rest.own.transforms == state.own.transforms {
        let (_, resized) = delta(&rest.own.rect, &state.own.rect);
        if resized > TOLERANCE_PX {
            shift.own_px = resized;
        }
    }
    for (a, b) in rest.siblings.iter().zip(&state.siblings) {
        if a.transforms != b.transforms {
            continue;
        }
        let (moved, resized) = delta(&a.rect, &b.rect);
        let px = moved.max(resized);
        if px > TOLERANCE_PX {
            shift.siblings += 1;
            shift.sibling_px = shift.sibling_px.max(px);
        }
    }
    for (a, b) in rest.ancestors.iter().zip(&state.ancestors) {
        if a.transforms != b.transforms {
            continue;
        }
        let (_, resized) = delta(&a.rect, &b.rect);
        if resized > TOLERANCE_PX {
            shift.ancestors += 1;
            shift.ancestor_px = shift.ancestor_px.max(resized);
        }
    }
    shift.any().then_some(shift)
}

fn px_value(s: &str) -> f64 {
    s.trim_end_matches("px").parse().unwrap_or(0.0)
}

fn px(n: f64) -> String {
    if n.abs() < 0.05 {
        "0px".to_string()
    } else if n >= 1.0 {
        format!("{}px", n.round())
    } else {
        format!("{:.1}px", n)
    }
}

/// The property a state changed that moves layout, as a clause and the fix,
/// or `None` when none of [`CAUSE_PROPS`] changed (something inside the
/// element grew, or a rule outside the list).
pub fn cause(rest: &[String], state: &[String]) -> Option<(String, &'static str)> {
    if rest.len() != CAUSE_PROPS.len() || state.len() != CAUSE_PROPS.len() {
        return None;
    }
    let changed = |from: usize, to: usize| (from..to).any(|i| rest[i] != state[i]);
    if changed(0, 4) {
        let side = (0..4)
            .filter(|&i| rest[i] != state[i])
            .max_by(|&a, &b| {
                let da = (px_value(&state[a]) - px_value(&rest[a])).abs();
                let db = (px_value(&state[b]) - px_value(&rest[b])).abs();
                da.total_cmp(&db)
            })
            .unwrap_or(0);
        return Some((
            format!("its border goes from {} to {}", px(px_value(&rest[side])), px(px_value(&state[side]))),
            "Keep a border of the same width at rest (transparent) and change only its color.",
        ));
    }
    let most = |from: usize| (from..from + 4).map(|i| (px_value(&state[i]) - px_value(&rest[i])).abs()).fold(0.0, f64::max);
    if changed(4, 8) {
        return Some((
            format!("its padding changes by {}", px(most(4))),
            "Keep the padding the same in every state; use transform to move or scale it.",
        ));
    }
    if changed(8, 12) {
        return Some((
            format!("its margin changes by {}", px(most(8))),
            "Keep the margin the same in every state; nudge it with transform: translate instead.",
        ));
    }
    if rest[12] != state[12] {
        return Some((
            format!("its text weight goes from {} to {}, which changes its width", rest[12], state[12]),
            "Mark the state with color or an underline, or reserve the heavier text's width at rest.",
        ));
    }
    if rest[13] != state[13] {
        return Some((
            format!("its font size goes from {} to {}", rest[13], state[13]),
            "Keep the font size fixed; use transform: scale for emphasis.",
        ));
    }
    if rest[14] != state[14] {
        return Some((
            format!("its letter spacing goes from {} to {}", rest[14], state[14]),
            "Keep the letter spacing fixed; mark the state with color or an underline.",
        ));
    }
    None
}

/// The finding's message for one element.
pub fn message(label: &str, tag: &str, hovered: bool, focused: bool, shift: &Shift, why: Option<(String, &str)>) -> String {
    let verb = match (hovered, focused) {
        (true, true) => "Hovering or focusing",
        (true, false) => "Hovering",
        _ => "Focusing",
    };
    let name = if label.is_empty() { format!("the <{tag}>") } else { format!("\"{label}\"") };
    let plural = |n: usize, one: &str, many: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };
    let mut parts = Vec::new();
    if shift.own_px > 0.0 {
        parts.push(format!("resizes it by {}", px(shift.own_px)));
    }
    if shift.siblings > 0 {
        parts.push(format!("moves {} by {}", plural(shift.siblings, "sibling", "siblings"), px(shift.sibling_px)));
    }
    if parts.is_empty() {
        parts.push(format!("resizes {} by {}", plural(shift.ancestors, "container", "containers"), px(shift.ancestor_px)));
    }
    let what = parts.join(" and ");
    match why {
        Some((clause, fix)) => format!("{verb} {name} {what}: {clause}. {fix}"),
        None => format!("{verb} {name} {what}. Keep its size the same in every state; change transform, color or shadow instead."),
    }
}

/// One finding from the pass.
#[derive(Debug, Clone, PartialEq)]
pub struct HoverShiftFinding {
    pub snippet: String,
    pub selector: String,
    pub el: Option<ElId>,
}

/// What the pass found and how much of the page it covered.
#[derive(Debug, Default)]
pub struct HoverShiftReport {
    pub findings: Vec<HoverShiftFinding>,
    /// Shown controls on the page.
    pub shown: usize,
    /// How many of them were measured.
    pub measured: usize,
    /// Whether the time budget, rather than the cap, stopped the pass.
    pub out_of_time: bool,
}

impl HoverShiftReport {
    /// The note a scan that did not reach every control carries.
    pub fn coverage_note(&self, url: &str) -> Option<String> {
        (self.measured < self.shown).then(|| {
            let why = if self.out_of_time {
                format!("the check's {}ms budget ran out", BUDGET.as_millis())
            } else {
                format!("it checks at most {CAP} per page")
            };
            format!(
                "Capture note: {RULE} hovered and focused the first {} of {} controls on {url} ({why}); the rest were not checked.",
                self.measured, self.shown
            )
        })
    }
}

fn force(page: &mut Page<'_>, node: i64, classes: &[&str]) -> Result<(), CdpError> {
    page.state_command("CSS.forcePseudoState", json!({ "nodeId": node, "forcedPseudoClasses": classes }))
        .map(|_| ())
}

fn read(page: &mut Page<'_>, k: usize) -> Result<Option<Measure>, CdpError> {
    let v = page.evaluate_value(&format!("{MEASURE_JS}({k})"))?;
    Ok(Measure::from_value(&v))
}

/// Measure one element in `:hover` and `:focus`/`:focus-visible` against its
/// initial `rest` snapshot, then release forced states. Only performs the
/// post-release rest check when a shift was detected, keeping quiet controls
/// fast while still suppressing moving carousels/tickers.
fn element(
    page: &mut Page<'_>,
    k: usize,
    node: i64,
    rest: Measure,
) -> Result<Option<(Option<(Shift, Vec<String>)>, Option<(Shift, Vec<String>)>, Measure)>, CdpError> {
    force(page, node, &["hover"])?;
    let hover = read(page, k)?;
    force(page, node, &["focus", "focus-visible"])?;
    let focus = read(page, k)?;
    force(page, node, &[])?;
    let hovered = hover.as_ref().and_then(|m| compare(&rest, m).map(|s| (s, m.style.clone())));
    let focused = focus.as_ref().and_then(|m| compare(&rest, m).map(|s| (s, m.style.clone())));
    if hovered.is_none() && focused.is_none() {
        return Ok(None);
    }
    let Some(after) = read(page, k)? else { return Ok(None) };
    if compare(&rest, &after).is_some()
        || rest.siblings.len() != after.siblings.len()
        || rest.ancestors.len() != after.ancestors.len()
    {
        return Ok(None);
    }
    Ok(Some((hovered, focused, rest)))
}

/// Run the pass over a loaded page. `base` is the scan's capture, used to
/// name each element with the selector the other passes give it.
pub fn run(page: &mut Page<'_>, base: &dyn Dom) -> Result<HoverShiftReport, CdpError> {
    page.state_command("DOM.enable", json!({}))?;
    let result = (|| {
        page.state_command("CSS.enable", json!({}))?;
        let sheet = page.state_command("CSS.createStyleSheet", json!({}))?;
        let sheet = sheet["styleSheetId"].as_str().unwrap_or_default().to_string();
        let out = with_sheet(page, base, &sheet);
        if !sheet.is_empty() {
            let _ = page.state_command("CSS.setStyleSheetText", json!({ "styleSheetId": sheet, "text": "" }));
        }
        out
    })();
    let _ = page.evaluate(TEARDOWN_JS);
    let _ = page.state_command("CSS.disable", json!({}));
    let _ = page.state_command("DOM.disable", json!({}));
    result
}

fn with_sheet(page: &mut Page<'_>, base: &dyn Dom, sheet: &str) -> Result<HoverShiftReport, CdpError> {
    if !sheet.is_empty() {
        page.state_command("CSS.setStyleSheetText", json!({ "styleSheetId": sheet, "text": NO_TRANSITIONS }))?;
    }
    let listed = page.evaluate_value(&setup_js())?;
    let all = listed["all"].as_u64().unwrap_or(0) as usize;
    let picked = listed["picked"].as_array().cloned().unwrap_or_default();
    let mut report = HoverShiftReport { shown: listed["shown"].as_u64().unwrap_or(0) as usize, ..HoverShiftReport::default() };
    if picked.is_empty() {
        return Ok(report);
    }
    let doc = page.state_command("DOM.getDocument", json!({ "depth": 0 }))?;
    let nodes = page.state_command(
        "DOM.querySelectorAll",
        json!({ "nodeId": doc["root"]["nodeId"], "selector": SELECTOR }),
    )?;
    let nodes: Vec<i64> = nodes["nodeIds"].as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
    if nodes.len() != all {
        return Err(CdpError::new("the page changed while its controls were listed"));
    }
    // The capture's own list, to name each element the way the other passes do.
    let captured = base.query_all(None, SELECTOR).ok().filter(|l| l.len() == all);
    let started = Instant::now();
    for (k, p) in picked.iter().enumerate() {
        if started.elapsed() >= BUDGET {
            report.out_of_time = true;
            break;
        }
        let index = p["index"].as_u64().unwrap_or(0) as usize;
        let tag = p["tag"].as_str().unwrap_or("");
        let Some(rest) = p.get("rest").and_then(Measure::from_value) else {
            report.measured += 1;
            continue;
        };
        let measured = element(page, k, nodes[index], rest);
        // A failed read leaves the forced state on: release it first.
        if measured.is_err() {
            let _ = force(page, nodes[index], &[]);
        }
        report.measured += 1;
        let Some((hovered, focused, rest)) = measured? else { continue };
        let (shift, style) = match (&hovered, &focused) {
            (Some((h, hs)), Some((f, fs))) if f.px() > h.px() => (*f, fs.clone()),
            (Some((h, hs)), _) => (*h, hs.clone()),
            (None, Some((f, fs))) => (*f, fs.clone()),
            (None, None) => continue,
        };
        let el = captured
            .as_ref()
            .map(|l| l[index])
            .filter(|&el| base.tag_name(el).eq_ignore_ascii_case(tag));
        let selector = match el {
            Some(el) => impeccable_core::browser::driver::generate_selector(base, el),
            None => p["path"].as_str().unwrap_or("").to_string(),
        };
        report.findings.push(HoverShiftFinding {
            snippet: message(
                p["label"].as_str().unwrap_or(""),
                tag,
                hovered.is_some(),
                focused.is_some(),
                &shift,
                cause(&rest.style, &style),
            ),
            selector,
            el,
        });
    }
    if report.measured < report.shown {
        let checked = format!(" (Checked the first {} of {} controls on the page.)", report.measured, report.shown);
        for f in report.findings.iter_mut() {
            f.snippet.push_str(&checked);
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(x: f64, y: f64, w: f64, h: f64, t: &str) -> BoxRead {
        BoxRead { rect: [x, y, w, h], transforms: t.to_string() }
    }

    fn style(over: &[(usize, &str)]) -> Vec<String> {
        let mut s: Vec<String> = CAUSE_PROPS.iter().map(|_| "0px".to_string()).collect();
        s[12] = "400".into();
        s[13] = "16px".into();
        s[14] = "normal".into();
        for (i, v) in over {
            s[*i] = v.to_string();
        }
        s
    }

    fn at_rest() -> Measure {
        Measure {
            own: b(0.0, 0.0, 100.0, 40.0, "/"),
            siblings: vec![b(112.0, 0.0, 80.0, 40.0, "/")],
            ancestors: vec![b(0.0, 0.0, 800.0, 40.0, "/")],
            style: style(&[]),
        }
    }

    #[test]
    fn a_border_on_hover_moves_the_sibling_and_says_why() {
        let rest = at_rest();
        let hover = Measure {
            own: b(0.0, 0.0, 104.0, 44.0, "/"),
            siblings: vec![b(116.0, 0.0, 80.0, 40.0, "/")],
            ancestors: vec![b(0.0, 0.0, 800.0, 44.0, "/")],
            style: style(&[(0, "2px"), (1, "2px"), (2, "2px"), (3, "2px")]),
        };
        let shift = compare(&rest, &hover).unwrap();
        assert_eq!((shift.siblings, shift.sibling_px, shift.own_px), (1, 4.0, 4.0));
        assert_eq!(
            message("Get started", "button", true, false, &shift, cause(&rest.style, &hover.style)),
            "Hovering \"Get started\" resizes it by 4px and moves 1 sibling by 4px: its border goes from 0px to 2px. Keep a border of the same width at rest (transparent) and change only its color."
        );
    }

    #[test]
    fn a_transform_on_hover_is_quiet() {
        let rest = at_rest();
        let hover = Measure { own: b(-3.0, -4.0, 106.0, 42.4, "matrix(1.06, 0, 0, 1.06, 0, -2)/"), ..at_rest() };
        assert_eq!(compare(&rest, &hover), None);
    }

    #[test]
    fn half_a_pixel_is_tolerated_and_a_nudge_alone_is_not_a_shift() {
        let rest = at_rest();
        let nudged = Measure { own: b(0.0, -2.0, 100.4, 40.0, "/"), ..at_rest() };
        assert_eq!(compare(&rest, &nudged), None);
    }

    #[test]
    fn a_container_that_grows_is_named_when_nothing_else_moved() {
        let rest = at_rest();
        let focus = Measure { ancestors: vec![b(0.0, 0.0, 800.0, 46.0, "/")], ..at_rest() };
        let shift = compare(&rest, &focus).unwrap();
        assert_eq!(
            message("", "summary", false, true, &shift, None),
            "Focusing the <summary> resizes 1 container by 6px. Keep its size the same in every state; change transform, color or shadow instead."
        );
    }

    #[test]
    fn bold_text_is_named_as_the_cause() {
        let (clause, _) = cause(&style(&[]), &style(&[(12, "700")])).unwrap();
        assert_eq!(clause, "its text weight goes from 400 to 700, which changes its width");
        assert_eq!(cause(&style(&[]), &style(&[])), None);
    }
}
