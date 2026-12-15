//! Single-element rendered-page measurements (`impeccable detect --element`).
//!
//! Loads a URL (or attaches to a `--cdp` page without mutating it), measures
//! the matched element's box, interactive children, text contrast runs, and
//! real `:focus-visible` / `:focus` indicator changes via CDP
//! `CSS.forcePseudoState`.

use std::time::Duration;

use impeccable_detect::cdp_endpoint::CdpEndpoint;
use impeccable_detect::element_measure::{
    compute_contrast_run, diff_focus_styles, unmeasured_focus_entry, AncestorLayer, ContrastReport,
    ElementBox, ElementIdentity, ElementMeasure, FocusEntry, FocusReport, FocusStyleSnapshot,
    InteractiveChild, RawContrastRun, TargetSizeReport, ViewportSize,
};
use impeccable_detect::engines::{EngineError, ScanOptions};
use serde_json::{json, Value};

use crate::attach;
use crate::cdp::{Browser, Page, Viewport};
use crate::consent::{self, ConsentReport};
use crate::overlays::{self, OverlayReport};
use crate::{split_scan_url, BrowserEngine};

const NAV_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_VIEWPORT: Viewport = Viewport { width: 1280, height: 800 };
const NO_TRANSITIONS: &str = "*,*::before,*::after{transition:none!important}";

/// JS probe run once against the target selector to collect element identity,
/// bounding box, interactive children, visible text runs (including form
/// control values/placeholders, with ancestor background & opacity layers),
/// and rest focus styles + unique selectors for CDP pseudo-state forcing.
const MEASURE_JS: &str = r#"((selector) => {
  const INTERACTIVE_SEL = [
    'a[href]', 'button', 'input:not([type="hidden"])', 'select', 'textarea',
    'summary', '[tabindex]', '[role="button"]',
    '[role="link"]', '[role="checkbox"]', '[role="radio"]', '[role="switch"]',
    '[role="tab"]', '[role="menuitem"]', '[role="option"]', '[role="combobox"]',
    '[role="slider"]', '[contenteditable]:not([contenteditable="false"])'
  ].join(',');

  const FORM_TEXT_SEL = [
    'input:not([type="hidden"]):not([type="checkbox"]):not([type="radio"]):not([type="range"]):not([type="color"]):not([type="file"]):not([type="image"])',
    'textarea',
    'select'
  ].join(',');

  const SKIP_TEXT_TAGS = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'SVG']);

  let matched;
  try {
    matched = document.querySelectorAll(selector);
  } catch (err) {
    return { error: 'Invalid CSS selector: ' + (err && err.message ? err.message : String(err)) };
  }
  if (!matched || matched.length === 0) {
    return { notFound: true };
  }
  const root = matched[0];

  const trimText = (s, max) => {
    const t = String(s || '').replace(/\s+/g, ' ').trim();
    return t.length > max ? t.slice(0, max - 1) + '…' : t;
  };

  const implicitRole = (el) => {
    const explicit = el.getAttribute('role');
    if (explicit) return explicit.trim();
    const tag = el.tagName.toLowerCase();
    if (tag === 'button') return 'button';
    if (tag === 'a' && el.hasAttribute('href')) return 'link';
    if (tag === 'textarea') return 'textbox';
    if (tag === 'select') return 'combobox';
    if (tag === 'summary') return 'button';
    if (tag === 'input') {
      const ty = (el.getAttribute('type') || 'text').toLowerCase();
      if (ty === 'checkbox') return 'checkbox';
      if (ty === 'radio') return 'radio';
      if (ty === 'submit' || ty === 'button' || ty === 'reset') return 'button';
      if (ty === 'range') return 'slider';
      return 'textbox';
    }
    return null;
  };

  const labelOf = (el) => {
    const aria = el.getAttribute('aria-label');
    if (aria && aria.trim()) return trimText(aria, 60);
    const labelledBy = el.getAttribute('aria-labelledby');
    if (labelledBy) {
      const parts = labelledBy.trim().split(/\s+/).map((id) => {
        const ref = document.getElementById(id);
        return ref ? ref.textContent : '';
      }).join(' ');
      if (parts.trim()) return trimText(parts, 60);
    }
    const title = el.getAttribute('title');
    if (title && title.trim()) return trimText(title, 60);
    const txt = trimText(el.innerText || el.textContent || '', 60);
    if (txt) return txt;
    const alt = el.getAttribute('alt') || el.getAttribute('placeholder');
    return alt && alt.trim() ? trimText(alt, 60) : null;
  };

  const shortSel = (el) => {
    const tag = el.tagName.toLowerCase();
    if (el.id) return '#' + CSS.escape(el.id);
    const classes = [...el.classList].filter(Boolean).slice(0, 2);
    if (classes.length) return tag + '.' + classes.map((c) => CSS.escape(c)).join('.');
    return tag;
  };

  const uniquePath = (el) => {
    const parts = [];
    let cur = el;
    while (cur && cur.nodeType === 1) {
      const tag = cur.tagName.toLowerCase();
      const escapedTag = CSS.escape(tag);
      if (tag === 'html') {
        parts.unshift('html');
        break;
      }
      const parent = cur.parentElement;
      if (!parent) {
        parts.unshift(escapedTag);
        break;
      }
      let idx = 1;
      let sib = cur.previousElementSibling;
      while (sib) {
        if (sib.tagName === cur.tagName) idx++;
        sib = sib.previousElementSibling;
      }
      parts.unshift(escapedTag + ':nth-of-type(' + idx + ')');
      cur = parent;
    }
    return parts.join(' > ');
  };

  const isSrOnly = (el, cs, r) => {
    if (r.width <= 1 && r.height <= 1 && cs.overflow === 'hidden') return true;
    const clip = cs.clipPath || '';
    if (clip.includes('inset(50%)') || clip.includes('inset(100%)')) return true;
    if (cs.clip === 'rect(0px, 0px, 0px, 0px)' || cs.clip === 'rect(1px, 1px, 1px, 1px)') return true;
    return false;
  };

  const hasHiddenOpacityAncestor = (el) => {
    let cur = el;
    while (cur && cur.nodeType === 1) {
      const op = parseFloat(getComputedStyle(cur).opacity);
      if (!Number.isNaN(op) && op <= 0) return true;
      cur = cur.parentElement;
    }
    return false;
  };

  const isVisible = (el) => {
    const cs = getComputedStyle(el);
    if (cs.display === 'none' || cs.visibility === 'hidden' || cs.visibility === 'collapse') return false;
    if (hasHiddenOpacityAncestor(el)) return false;
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return false;
    if (isSrOnly(el, cs, r)) return false;
    return true;
  };

  const isInertOrDisabled = (el) => {
    if (Boolean(el.disabled) || el.getAttribute('aria-disabled') === 'true') return true;
    try {
      if (el.matches(':disabled')) return true;
    } catch {}
    if (typeof el.closest === 'function' && el.closest('[inert]')) return true;
    return false;
  };

  const isInteractive = (el) => {
    try {
      if (!el.matches(INTERACTIVE_SEL)) return false;
      const ti = el.getAttribute('tabindex');
      if (ti !== null && parseInt(ti, 10) < 0) {
        const nativeOrRole = el.matches(
          'a[href],button,input:not([type="hidden"]),select,textarea,summary,[role="button"],[role="link"],[role="checkbox"],[role="radio"],[role="switch"],[role="tab"],[role="menuitem"],[role="option"],[role="combobox"],[role="slider"],[contenteditable]:not([contenteditable="false"])'
        );
        if (!nativeOrRole) return false;
      }
      return true;
    } catch {
      return false;
    }
  };

  const isAlreadyFocused = (el) => {
    if (document.activeElement === el) return true;
    try {
      if (el.matches(':focus') || el.matches(':focus-visible')) return true;
    } catch {}
    return false;
  };

  const readFocusStyle = (el) => {
    const cs = getComputedStyle(el);
    return {
      outlineStyle: cs.outlineStyle || 'none',
      outlineWidth: cs.outlineWidth || '0px',
      outlineColor: cs.outlineColor || '',
      outlineOffset: cs.outlineOffset || '0px',
      boxShadow: cs.boxShadow || 'none',
      borderTop: (cs.borderTopWidth || '0px') + ' ' + (cs.borderTopStyle || 'none') + ' ' + (cs.borderTopColor || ''),
      borderRight: (cs.borderRightWidth || '0px') + ' ' + (cs.borderRightStyle || 'none') + ' ' + (cs.borderRightColor || ''),
      borderBottom: (cs.borderBottomWidth || '0px') + ' ' + (cs.borderBottomStyle || 'none') + ' ' + (cs.borderBottomColor || ''),
      borderLeft: (cs.borderLeftWidth || '0px') + ' ' + (cs.borderLeftStyle || 'none') + ' ' + (cs.borderLeftColor || ''),
      backgroundColor: cs.backgroundColor || '',
      color: cs.color || '',
      textDecorationLine: cs.textDecorationLine || 'none'
    };
  };

  const collectLayers = (owner, ownerCs) => {
    const layers = [];
    let hasBackgroundImage = false;
    let cur = owner;
    while (cur && cur.nodeType === 1) {
      const ccs = cur === owner ? ownerCs : getComputedStyle(cur);
      const rawOp = parseFloat(ccs.opacity);
      const opacity = Number.isNaN(rawOp) ? 1.0 : Math.max(0, Math.min(1, rawOp));
      const bg =
        ccs.backgroundColor &&
        ccs.backgroundColor !== 'rgba(0, 0, 0, 0)' &&
        ccs.backgroundColor !== 'transparent'
          ? ccs.backgroundColor
          : null;
      layers.unshift({ backgroundColor: bg, opacity });
      if (ccs.backgroundImage && ccs.backgroundImage !== 'none') {
        hasBackgroundImage = true;
      }
      cur = cur.parentElement;
    }
    return { layers, hasBackgroundImage };
  };

  const rectObj = (el) => {
    const r = el.getBoundingClientRect();
    return { x: r.left, y: r.top, width: r.width, height: r.height };
  };

  // 1. Target size: root + visible interactive children
  const rootBox = rectObj(root);
  const rootInteractive = isInteractive(root) && !isInertOrDisabled(root);
  const childEls = [...root.querySelectorAll(INTERACTIVE_SEL)].filter(
    (el) => el !== root && isInteractive(el) && !isInertOrDisabled(el) && isVisible(el)
  );
  const MAX_CHILDREN = 60;
  const interactiveChildren = childEls.slice(0, MAX_CHILDREN).map((el) => {
    const r = el.getBoundingClientRect();
    return {
      selector: shortSel(el),
      tag: el.tagName.toLowerCase(),
      role: implicitRole(el),
      label: labelOf(el),
      x: r.left,
      y: r.top,
      width: r.width,
      height: r.height
    };
  });

  // 2. Visible text contrast runs (DOM text nodes + rendered form control text)
  const MAX_RUNS = 80;
  const runMap = new Map();
  let runsTruncated = false;
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  let node;
  while ((node = walker.nextNode())) {
    const txt = (node.nodeValue || '').replace(/\s+/g, ' ').trim();
    if (!txt) continue;
    const owner = node.parentElement;
    if (!owner || SKIP_TEXT_TAGS.has(owner.tagName)) continue;
    if (!isVisible(owner)) continue;
    const range = document.createRange();
    range.selectNodeContents(node);
    const rr = range.getBoundingClientRect();
    if (rr.width <= 0 || rr.height <= 0) continue;

    if (runMap.has(owner)) {
      const existing = runMap.get(owner);
      existing.text = trimText(existing.text + ' ' + txt, 80);
      continue;
    }
    if (runMap.size >= MAX_RUNS) {
      runsTruncated = true;
      break;
    }

    const cs = getComputedStyle(owner);
    const { layers, hasBackgroundImage } = collectLayers(owner, cs);
    runMap.set(owner, {
      text: trimText(txt, 80),
      selector: shortSel(owner),
      fgColor: cs.color || 'rgb(0, 0, 0)',
      layers,
      fontSizePx: parseFloat(cs.fontSize) || 16,
      fontWeight: parseInt(cs.fontWeight, 10) || 400,
      hasBackgroundImage
    });
  }

  // Also measure displayed value / placeholder / selected-option text on form controls.
  const formControls = [];
  try {
    if (root.matches(FORM_TEXT_SEL)) formControls.push(root);
    for (const el of root.querySelectorAll(FORM_TEXT_SEL)) {
      if (!formControls.includes(el)) formControls.push(el);
    }
  } catch {}
  for (const el of formControls) {
    if (runMap.has(el) || !isVisible(el)) continue;
    const tag = el.tagName.toLowerCase();
    let displayText = '';
    let isPlaceholder = false;
    if (tag === 'select') {
      const opt = el.selectedOptions && el.selectedOptions[0];
      displayText = trimText(opt ? opt.textContent || '' : '', 80);
    } else {
      const rawVal = typeof el.value === 'string' ? el.value : '';
      const ty = (el.getAttribute('type') || 'text').toLowerCase();
      if (rawVal.trim()) {
        displayText = ty === 'password' ? '•'.repeat(Math.min(rawVal.length, 8)) : trimText(rawVal, 80);
      } else {
        const ph = el.getAttribute('placeholder') || '';
        if (ph.trim()) {
          displayText = trimText(ph, 80);
          isPlaceholder = true;
        }
      }
    }
    if (!displayText) continue;
    if (runMap.size >= MAX_RUNS) {
      runsTruncated = true;
      break;
    }
    const cs = getComputedStyle(el);
    const { layers, hasBackgroundImage } = collectLayers(el, cs);
    let fgColor = cs.color || 'rgb(0, 0, 0)';
    let fontSizePx = parseFloat(cs.fontSize) || 16;
    let fontWeight = parseInt(cs.fontWeight, 10) || 400;
    if (isPlaceholder) {
      const pcs = getComputedStyle(el, '::placeholder');
      if (pcs && pcs.color) fgColor = pcs.color;
      if (pcs && parseFloat(pcs.fontSize)) fontSizePx = parseFloat(pcs.fontSize);
      if (pcs && parseInt(pcs.fontWeight, 10)) fontWeight = parseInt(pcs.fontWeight, 10);
      const pop = pcs ? parseFloat(pcs.opacity) : 1;
      if (!Number.isNaN(pop) && pop < 1) {
        layers.push({ backgroundColor: null, opacity: Math.max(0, Math.min(1, pop)) });
      }
    }
    runMap.set(el, {
      text: displayText,
      selector: shortSel(el),
      fgColor,
      layers,
      fontSizePx,
      fontWeight,
      hasBackgroundImage
    });
  }

  // 3. Focusable targets (root if focusable + visible focusable descendants)
  const MAX_FOCUS = 25;
  const focusEls = [];
  if ((rootInteractive || root.tabIndex >= 0) && !isInertOrDisabled(root) && isVisible(root)) {
    focusEls.push(root);
  }
  for (const el of childEls) {
    if (!focusEls.includes(el)) focusEls.push(el);
  }
  const focusTruncated = focusEls.length > MAX_FOCUS;
  const focusTargets = focusEls.slice(0, MAX_FOCUS).map((el) => ({
    uniquePath: uniquePath(el),
    selector: shortSel(el),
    tag: el.tagName.toLowerCase(),
    role: implicitRole(el),
    label: labelOf(el),
    alreadyFocused: isAlreadyFocused(el),
    rest: readFocusStyle(el)
  }));

  return {
    matchedCount: matched.length,
    viewport: { width: window.innerWidth, height: window.innerHeight },
    element: {
      tag: root.tagName.toLowerCase(),
      role: implicitRole(root),
      label: labelOf(root),
      selector: shortSel(root),
      box: rootBox
    },
    rootInteractive,
    interactiveChildren,
    childrenTruncated: childEls.length > MAX_CHILDREN,
    contrastRuns: [...runMap.values()],
    runsTruncated,
    focusTargets,
    focusTruncated
  };
})"#;

const READ_FOCUS_STYLE_JS: &str = r#"((path) => {
  const el = document.querySelector(path);
  if (!el) return null;
  const cs = getComputedStyle(el);
  return {
    outlineStyle: cs.outlineStyle || 'none',
    outlineWidth: cs.outlineWidth || '0px',
    outlineColor: cs.outlineColor || '',
    outlineOffset: cs.outlineOffset || '0px',
    boxShadow: cs.boxShadow || 'none',
    borderTop: (cs.borderTopWidth || '0px') + ' ' + (cs.borderTopStyle || 'none') + ' ' + (cs.borderTopColor || ''),
    borderRight: (cs.borderRightWidth || '0px') + ' ' + (cs.borderRightStyle || 'none') + ' ' + (cs.borderRightColor || ''),
    borderBottom: (cs.borderBottomWidth || '0px') + ' ' + (cs.borderBottomStyle || 'none') + ' ' + (cs.borderBottomColor || ''),
    borderLeft: (cs.borderLeftWidth || '0px') + ' ' + (cs.borderLeftStyle || 'none') + ' ' + (cs.borderLeftColor || ''),
    backgroundColor: cs.backgroundColor || '',
    color: cs.color || '',
    textDecorationLine: cs.textDecorationLine || 'none'
  };
})"#;

pub fn measure_element_url(
    engine: &BrowserEngine,
    raw_url: &str,
    selector: &str,
    options: &ScanOptions,
) -> Result<ElementMeasure, EngineError> {
    let (url, credentials) = split_scan_url(raw_url);
    let mut browser = engine.launch_for_target(Some(&url))?;
    let res = measure_on_browser(&mut browser, &url, credentials.as_ref(), selector, options);
    browser.close();
    res
}

pub fn measure_element_cdp(
    endpoint: &CdpEndpoint,
    target: Option<&str>,
    selector: &str,
    _options: &ScanOptions,
) -> Result<ElementMeasure, EngineError> {
    let ws = attach::browser_ws_url(endpoint).map_err(EngineError::new)?;
    let mut browser = Browser::connect(&ws).map_err(|e| EngineError::new(e.message))?;
    let res = (|| {
        let targets = browser.targets().map_err(|e| EngineError::new(e.message))?;
        let pages = attach::page_targets(&targets);
        let picked = attach::pick_target(
            &pages,
            target,
            endpoint.page_id.as_deref(),
            &endpoint.authority(),
        )
        .map_err(EngineError::new)?;
        let mut page = browser
            .attach_page(&picked.id)
            .map_err(|e| EngineError::new(e.message))?;
        measure_on_page(&mut page, &picked.url, selector, Vec::new())
    })();
    browser.close();
    res
}

fn measure_on_browser(
    browser: &mut Browser,
    url: &str,
    credentials: Option<&crate::ScanCredentials>,
    selector: &str,
    options: &ScanOptions,
) -> Result<ElementMeasure, EngineError> {
    let mut page = browser.new_page().map_err(|e| EngineError::new(e.message))?;
    let vp = options
        .viewport
        .map(|(w, h)| Viewport { width: w, height: h })
        .unwrap_or(DEFAULT_VIEWPORT);
    page.set_viewport(vp).map_err(|e| EngineError::new(e.message))?;
    if let Some(c) = credentials {
        page.apply_origin_scoped_auth(url, &c.username, &c.password)
            .map_err(|e| EngineError::new(e.message))?;
    }
    page.goto(url, "networkidle0", NAV_TIMEOUT)
        .map_err(|e| EngineError::new(e.message))?;
    crate::acquire::settle(&mut page);

    let mut notes = Vec::new();
    if !options.keep_consent_banners {
        let mut report = ConsentReport::default();
        if let Ok(v) = page.evaluate_value(&consent::hide_js()) {
            report.merge(&v);
        }
        if !report.hidden.is_empty() {
            notes.push(format!(
                "Hid consent banner(s): {}",
                report.hidden.join(", ")
            ));
        }
    }
    if !options.keep_overlays {
        let mut report = OverlayReport::default();
        if let Ok(v) = page.evaluate_value(&overlays::hide_js()) {
            report.merge(&v);
        }
        if !report.hidden.is_empty() {
            let names: Vec<&str> = report.hidden.iter().map(|h| h.name.as_str()).collect();
            notes.push(format!("Hid overlay(s): {}", names.join(", ")));
        }
    }

    let out = measure_on_page(&mut page, url, selector, notes);
    page.close();
    out
}

fn measure_on_page(
    page: &mut Page<'_>,
    url: &str,
    selector: &str,
    notes: Vec<String>,
) -> Result<ElementMeasure, EngineError> {
    let sel_json = serde_json::to_string(selector).map_err(|e| EngineError::new(e.to_string()))?;
    let expr = format!("{MEASURE_JS}({sel_json})");
    let raw = page
        .evaluate_value(&expr)
        .map_err(|e| EngineError::new(e.message))?;

    if let Some(err) = raw.get("error").and_then(Value::as_str) {
        return Err(EngineError::new(err.to_string()));
    }
    if raw.get("notFound").and_then(Value::as_bool) == Some(true) {
        return Err(EngineError::new(format!(
            "No element matched selector \"{selector}\" on {url}"
        )));
    }

    let matched_count = raw["matchedCount"].as_u64().unwrap_or(1) as usize;
    let viewport = ViewportSize {
        width: raw["viewport"]["width"].as_u64().unwrap_or(1280) as u32,
        height: raw["viewport"]["height"].as_u64().unwrap_or(800) as u32,
    };

    let raw_box = |v: &Value| {
        (
            v["x"].as_f64().unwrap_or(0.0),
            v["y"].as_f64().unwrap_or(0.0),
            v["width"].as_f64().unwrap_or(0.0),
            v["height"].as_f64().unwrap_or(0.0),
        )
    };
    let opt_str = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_string);

    let (rx, ry, rw, rh) = raw_box(&raw["element"]["box"]);
    let root_rect = ElementBox::rounded(rx, ry, rw, rh);
    let element = ElementIdentity {
        tag: raw["element"]["tag"].as_str().unwrap_or("").to_string(),
        role: opt_str(&raw["element"]["role"]),
        label: opt_str(&raw["element"]["label"]),
        selector: raw["element"]["selector"].as_str().unwrap_or(selector).to_string(),
        rect: root_rect,
    };

    let interactive_children: Vec<InteractiveChild> = raw["interactiveChildren"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|c| {
                    let (cx, cy, cw, ch) = raw_box(c);
                    let b = ElementBox::rounded(cx, cy, cw, ch);
                    InteractiveChild {
                        selector: c["selector"].as_str().unwrap_or("").to_string(),
                        tag: c["tag"].as_str().unwrap_or("").to_string(),
                        role: opt_str(&c["role"]),
                        label: opt_str(&c["label"]),
                        width: b.width,
                        height: b.height,
                        x: b.x,
                        y: b.y,
                        // Compare unrounded dimensions against WCAG target-size thresholds.
                        meets_24px: ElementBox::meets_px(cw, ch, 24.0),
                        meets_44px: ElementBox::meets_px(cw, ch, 44.0),
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let target_size = TargetSizeReport {
        rect: root_rect,
        interactive: raw["rootInteractive"].as_bool().unwrap_or(false),
        meets_24px: ElementBox::meets_px(rw, rh, 24.0),
        meets_44px: ElementBox::meets_px(rw, rh, 44.0),
        interactive_children,
        truncated: raw["childrenTruncated"].as_bool().unwrap_or(false),
    };

    // Contrast runs computed in Rust via impeccable_core::color
    let mut runs = Vec::new();
    if let Some(arr) = raw["contrastRuns"].as_array() {
        for r in arr {
            let layers: Vec<AncestorLayer> = r["layers"]
                .as_array()
                .map(|ls| {
                    ls.iter()
                        .map(|l| AncestorLayer {
                            background_color: l["backgroundColor"]
                                .as_str()
                                .filter(|s| !s.is_empty())
                                .map(str::to_string),
                            opacity: l["opacity"].as_f64().unwrap_or(1.0),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let raw_run = RawContrastRun {
                text: r["text"].as_str().unwrap_or("").to_string(),
                selector: r["selector"].as_str().unwrap_or("").to_string(),
                fg_color: r["fgColor"].as_str().unwrap_or("rgb(0, 0, 0)").to_string(),
                layers,
                font_size_px: r["fontSizePx"].as_f64().unwrap_or(16.0),
                font_weight: r["fontWeight"].as_u64().unwrap_or(400) as u16,
                has_background_image: r["hasBackgroundImage"].as_bool().unwrap_or(false),
            };
            if let Some(scored) = compute_contrast_run(&raw_run) {
                runs.push(scored);
            }
        }
    }
    let min_ratio = runs.iter().filter_map(|r| r.ratio).reduce(f64::min);
    let failing_count = runs.iter().filter(|r| r.passes_aa == Some(false)).count();
    let unmeasured_count = runs.iter().filter(|r| r.unmeasured).count();
    let contrast = ContrastReport {
        run_count: runs.len(),
        failing_count,
        unmeasured_count,
        min_ratio,
        runs,
        truncated: raw["runsTruncated"].as_bool().unwrap_or(false),
    };

    // Focus indicators via real CDP CSS.forcePseudoState
    let focus_targets = raw["focusTargets"].as_array().cloned().unwrap_or_default();
    let focus_truncated = raw["focusTruncated"].as_bool().unwrap_or(false);
    let focus = measure_focus_targets(page, &focus_targets, focus_truncated)?;

    Ok(ElementMeasure {
        url: url.to_string(),
        selector: selector.to_string(),
        matched_count,
        viewport,
        element,
        target_size,
        contrast,
        focus,
        notes,
    })
}

fn measure_focus_targets(
    page: &mut Page<'_>,
    targets: &[Value],
    truncated: bool,
) -> Result<FocusReport, EngineError> {
    if targets.is_empty() {
        return Ok(FocusReport {
            focusable_count: 0,
            missing_visible_focus_count: 0,
            entries: Vec::new(),
            truncated: false,
            note: Some("Element has no visible focusable controls".to_string()),
        });
    }

    page.state_command("DOM.enable", json!({}))
        .map_err(|e| EngineError::new(e.message))?;
    if let Err(e) = page.state_command("CSS.enable", json!({})) {
        let _ = page.state_command("DOM.disable", json!({}));
        return Err(EngineError::new(e.message));
    }

    // Disable CSS transitions temporarily via an inspector stylesheet (never a
    // page-authored DOM element) so delayed or animated focus rings settle
    // immediately before computed styles are read.
    let sheet_id = page
        .state_command("CSS.createStyleSheet", json!({}))
        .ok()
        .and_then(|v| v["styleSheetId"].as_str().map(str::to_string));
    if let Some(ref id) = sheet_id {
        let _ = page.state_command(
            "CSS.setStyleSheetText",
            json!({ "styleSheetId": id, "text": NO_TRANSITIONS }),
        );
    }

    let result = measure_focus_targets_inner(page, targets, truncated);

    // Always restore transitions and disable CSS/DOM inspector domains so
    // attached --cdp pages stay untouched.
    if let Some(ref id) = sheet_id {
        let _ = page.state_command(
            "CSS.setStyleSheetText",
            json!({ "styleSheetId": id, "text": "" }),
        );
    }
    let _ = page.state_command("CSS.disable", json!({}));
    let _ = page.state_command("DOM.disable", json!({}));
    result
}

fn measure_focus_targets_inner(
    page: &mut Page<'_>,
    targets: &[Value],
    truncated: bool,
) -> Result<FocusReport, EngineError> {
    let doc = page
        .state_command("DOM.getDocument", json!({ "depth": 0 }))
        .map_err(|e| EngineError::new(e.message))?;
    let root_node_id = doc["root"]["nodeId"]
        .as_i64()
        .ok_or_else(|| EngineError::new("DOM.getDocument returned no root nodeId"))?;

    let opt_str = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
    let mut entries: Vec<FocusEntry> = Vec::with_capacity(targets.len());

    for t in targets {
        let unique_path = t["uniquePath"].as_str().unwrap_or("");
        let selector = t["selector"].as_str().unwrap_or("").to_string();
        let tag = t["tag"].as_str().unwrap_or("").to_string();
        let role = opt_str(&t["role"]);
        let label = opt_str(&t["label"]);
        let already_focused = t["alreadyFocused"].as_bool().unwrap_or(false);
        let rest: FocusStyleSnapshot =
            serde_json::from_value(t["rest"].clone()).unwrap_or_default();

        if already_focused {
            entries.push(unmeasured_focus_entry(
                selector,
                tag,
                role,
                label,
                &rest,
                "already focused at capture",
            ));
            continue;
        }

        let node_id = page
            .state_command(
                "DOM.querySelector",
                json!({ "nodeId": root_node_id, "selector": unique_path }),
            )
            .ok()
            .and_then(|v| v["nodeId"].as_i64())
            .filter(|&id| id > 0);

        let Some(node_id) = node_id else {
            entries.push(unmeasured_focus_entry(
                selector,
                tag,
                role,
                label,
                &rest,
                "node not reachable via DOM.querySelector",
            ));
            continue;
        };

        let path_json = serde_json::to_string(unique_path).unwrap_or_else(|_| "\"\"".to_string());
        let read_expr = format!("{READ_FOCUS_STYLE_JS}({path_json})");

        // Read the unfocused baseline after NO_TRANSITIONS is active and before
        // forcing any focus pseudo-state, so a pre-existing mid-flight transition
        // (e.g. a delayed hover background) settles on both sides instead of
        // looking like a focus indicator.
        let rest_settled = page
            .evaluate_value(&read_expr)
            .ok()
            .and_then(|v| serde_json::from_value::<FocusStyleSnapshot>(v).ok());
        let Some(rest) = rest_settled else {
            entries.push(unmeasured_focus_entry(
                selector,
                tag,
                role,
                label,
                &rest,
                "unfocused baseline style probe failed",
            ));
            continue;
        };

        let fv = (|| -> Option<FocusStyleSnapshot> {
            page.state_command(
                "CSS.forcePseudoState",
                json!({ "nodeId": node_id, "forcedPseudoClasses": ["focus-visible", "focus"] }),
            )
            .ok()?;
            let v = page.evaluate_value(&read_expr).ok()?;
            serde_json::from_value(v).ok()
        })();

        let f_only = (|| -> Option<FocusStyleSnapshot> {
            page.state_command(
                "CSS.forcePseudoState",
                json!({ "nodeId": node_id, "forcedPseudoClasses": ["focus"] }),
            )
            .ok()?;
            let v = page.evaluate_value(&read_expr).ok()?;
            serde_json::from_value(v).ok()
        })();

        // Always restore forced pseudo-state so attached pages stay untouched.
        let _ = page.state_command(
            "CSS.forcePseudoState",
            json!({ "nodeId": node_id, "forcedPseudoClasses": [] }),
        );

        match (fv, f_only) {
            (Some(fv), Some(f_only)) => {
                entries.push(diff_focus_styles(selector, tag, role, label, &rest, &fv, &f_only));
            }
            _ => {
                entries.push(unmeasured_focus_entry(
                    selector,
                    tag,
                    role,
                    label,
                    &rest,
                    "pseudo-state style probe failed",
                ));
            }
        }
    }

    let unmeasured_count = entries.iter().filter(|e| e.unmeasured).count();
    let missing_visible_focus_count = entries
        .iter()
        .filter(|e| !e.unmeasured && !e.focus_visible_changed)
        .count();
    let note = if unmeasured_count > 0 {
        Some(format!(
            "{unmeasured_count} focusable control(s) could not be compared cleanly against an unfocused baseline"
        ))
    } else {
        None
    };

    Ok(FocusReport {
        focusable_count: entries.len(),
        missing_visible_focus_count,
        entries,
        truncated,
        note,
    })
}
