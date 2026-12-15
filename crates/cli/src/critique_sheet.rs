//! `impeccable critique-sheet <page or url> [--after <page or url>] [--out <file-or-dir>] [--json]`:
//! generate a self-contained editorial HTML Visual Critique Sheet with numbered
//! severity pins, real 1:1 PNG defect crops, 6 deterministic pixel lenses
//! (Original, Squint, Notan, Weight, Colour-blind, Older eyes), actionable
//! jump-off buttons (Copy Fix Prompt, Open in Live, Ignore Rule), and an
//! optional Before / After Proof tab when `--after` is supplied.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use impeccable_browser::acquire::{file_url, is_local_target, launch, launch_for_target, settle};
use impeccable_browser::cdp::{Browser, Viewport};
use impeccable_common::Io;
use impeccable_comp::png_io;
use impeccable_comp::raster::{self, Image};
use impeccable_comp::views;
use impeccable_detect::config::{find_config_root, read_detection_config};
use serde_json::{json, Value};

const USAGE: &str = "Usage: impeccable critique-sheet <page or url> [--after <page or url>] [--out <file-or-dir>] [--json]\n";
const NAV_TIMEOUT: Duration = Duration::from_secs(30);
const DESKTOP_VP: Viewport = Viewport { width: 1440, height: 900 };
const PHONE_VP: Viewport = Viewport { width: 390, height: 844 };

#[derive(Debug, Clone, PartialEq)]
pub struct SheetDefect {
    pub id: usize,
    pub severity: String,
    pub rule: String,
    pub viewport: String, // "desktop" or "phone"
    pub title: String,
    pub selector: String,
    pub evidence: String,
    pub diagnosis: String,
    pub fix_prompt: String,
    pub rect: [f64; 4], // x, y, w, h in its viewport's CSS px
    pub crop_b64: String,
    pub after_crop_b64: Option<String>,
    pub after_evidence: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Args {
    page: String,
    after: Option<String>,
    out: Option<String>,
    json: bool,
}

fn parse_args(rest: &[String]) -> Result<Option<Args>, String> {
    let mut page: Option<String> = None;
    let mut after: Option<String> = None;
    let mut out: Option<String> = None;
    let mut json = false;
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--help" | "-h" => return Ok(None),
            "--json" => json = true,
            "--after" => match it.next() {
                Some(p) if !p.trim().is_empty() && !p.starts_with("--") => after = Some(p.clone()),
                _ => return Err(format!("--after expects a page path or URL\n{USAGE}")),
            },
            "--out" => match it.next() {
                Some(p) if !p.trim().is_empty() && !p.starts_with("--") => out = Some(p.clone()),
                _ => return Err(format!("--out expects a file or directory path\n{USAGE}")),
            },
            v if !v.starts_with("--") && page.is_none() => page = Some(v.to_string()),
            v => return Err(format!("Unknown argument: {v}\n{USAGE}")),
        }
    }
    let Some(page) = page else {
        return Err(USAGE.to_string());
    };
    Ok(Some(Args { page, after, out, json }))
}

/// Crop a rectangular region `[x, y, w, h]` (in image pixels) with safe
/// padding and clamping so out-of-bounds rects never panic or produce empty PNGs.
pub fn crop_image(img: &Image, x: f64, y: f64, w: f64, h: f64, pad: usize) -> Image {
    if img.width == 0 || img.height == 0 {
        return raster::create_image(1, 1, [255, 255, 255, 255]);
    }
    let x0 = ((x.floor() as i64) - pad as i64).clamp(0, (img.width - 1) as i64) as usize;
    let y0 = ((y.floor() as i64) - pad as i64).clamp(0, (img.height - 1) as i64) as usize;
    let x1 = (((x + w).ceil() as i64) + pad as i64).clamp((x0 + 1) as i64, img.width as i64) as usize;
    let y1 = (((y + h).ceil() as i64) + pad as i64).clamp((y0 + 1) as i64, img.height as i64) as usize;
    let cw = (x1 - x0).max(1);
    let ch = (y1 - y0).max(1);
    let mut out = Image::new(cw, ch);
    for row in 0..ch {
        let src_start = ((y0 + row) * img.width + x0) * 4;
        let dst_start = row * cw * 4;
        out.data[dst_start..dst_start + cw * 4]
            .copy_from_slice(&img.data[src_start..src_start + cw * 4]);
    }
    out
}

fn encode_data_url(img: &Image, max_w: usize) -> Result<String, String> {
    let scaled = if img.width > max_w {
        let scale = max_w as f64 / img.width as f64;
        raster::resize(img, max_w as f64, (img.height as f64 * scale).max(1.0))
    } else {
        img.clone()
    };
    let png = png_io::encode_png(&scaled, &[])?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    ))
}

/// Deterministic DOM defect collector with exact viewport bounding boxes and
/// valid, escaped, uniquely-resolvable CSS selectors.
const DEFECT_PROBE_JS: &str = r#"(() => {
  const cssEsc = (s) => {
    if (typeof CSS !== 'undefined' && typeof CSS.escape === 'function') return CSS.escape(s);
    return String(s).replace(/([^a-zA-Z0-9_-])/g, '\\$1');
  };
  const isUnique = (selector) => {
    try { return document.querySelectorAll(selector).length === 1; } catch { return false; }
  };
  const sel = (el) => {
    if (!el || !el.tagName) return 'body';
    if (el.id) {
      const idSel = '#' + cssEsc(el.id);
      if (isUnique(idSel)) return idSel;
    }
    const parts = [];
    let cur = el;
    while (cur && cur.nodeType === 1 && cur.tagName !== 'HTML') {
      const tag = cur.tagName.toLowerCase();
      if (cur.id) {
        const idPart = '#' + cssEsc(cur.id);
        parts.unshift(idPart);
        const candidate = parts.join(' > ');
        if (isUnique(candidate)) return candidate;
      } else {
        const classes = typeof cur.className === 'string'
          ? cur.className.trim().split(/\s+/).filter(Boolean).slice(0, 2).map((c) => '.' + cssEsc(c)).join('')
          : '';
        let part = tag + classes;
        if (cur.parentElement) {
          const sameTag = Array.from(cur.parentElement.children).filter((ch) => ch.tagName === cur.tagName);
          if (sameTag.length > 1) {
            part += `:nth-of-type(${sameTag.indexOf(cur) + 1})`;
          }
        }
        parts.unshift(part);
        const candidate = parts.join(' > ');
        if (isUnique(candidate)) return candidate;
      }
      if (tag === 'body') break;
      cur = cur.parentElement;
    }
    return parts.join(' > ') || el.tagName.toLowerCase();
  };
  const colorCanvas = document.createElement('canvas');
  colorCanvas.width = 1;
  colorCanvas.height = 1;
  const colorCtx = colorCanvas.getContext('2d', { willReadFrequently: true });
  const colorCache = new Map();
  const parseRgba = (s) => {
    if (!s) return null;
    if (colorCache.has(s)) return colorCache.get(s);
    const trimmed = s.trim();
    if (trimmed === 'transparent') {
      const z = [0, 0, 0, 0];
      colorCache.set(s, z);
      return z;
    }
    const m = trimmed.match(/^rgba?\(\s*([\d.]+)\s*[,\s]\s*([\d.]+)\s*[,\s]\s*([\d.]+)(?:\s*[,/]\s*([\d.]+%?))?\s*\)$/i);
    if (m) {
      let a = 1;
      if (m[4] !== undefined) a = m[4].endsWith('%') ? Number(m[4].slice(0, -1)) / 100 : Number(m[4]);
      const res = [Number(m[1]), Number(m[2]), Number(m[3]), Math.max(0, Math.min(1, a))];
      colorCache.set(s, res);
      return res;
    }
    if (!colorCtx || (typeof CSS !== 'undefined' && CSS.supports && !CSS.supports('color', trimmed))) {
      colorCache.set(s, null);
      return null;
    }
    colorCtx.clearRect(0, 0, 1, 1);
    colorCtx.fillStyle = trimmed;
    colorCtx.fillRect(0, 0, 1, 1);
    const d = colorCtx.getImageData(0, 0, 1, 1).data;
    const res = [d[0], d[1], d[2], d[3] / 255];
    colorCache.set(s, res);
    return res;
  };
  const over = (fg, bg) => {
    const a = fg[3];
    return [fg[0]*a + bg[0]*(1-a), fg[1]*a + bg[1]*(1-a), fg[2]*a + bg[2]*(1-a), 1];
  };
  const effectiveBg = (el) => {
    const chain = [];
    let cur = el;
    while (cur && cur.nodeType === 1) {
      const cs = getComputedStyle(cur);
      if (cs.backgroundImage && cs.backgroundImage !== 'none') return null;
      if (cs.mixBlendMode && cs.mixBlendMode !== 'normal') return null;
      const c = parseRgba(cs.backgroundColor);
      if (c === null) return null;
      if (c[3] > 0.01) chain.push(c);
      if (c[3] >= 0.999) break;
      cur = cur.parentElement;
    }
    let bg = [255, 255, 255, 1];
    for (let i = chain.length - 1; i >= 0; i--) bg = over(chain[i], bg);
    return bg;
  };
  const lum = ([r, g, b]) => {
    const f = (v) => { const c = v / 255; return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4); };
    return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
  };
  const ratio = (c1, c2) => {
    const l1 = lum(c1), l2 = lum(c2);
    return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
  };
  const hex = ([r, g, b]) => '#' + [r, g, b].map((v) => Math.round(Math.max(0, Math.min(255, v))).toString(16).padStart(2, '0')).join('');
  const visible = (el, st, r) => {
    if (!r || r.width < 1 || r.height < 1) return false;
    if (st.display === 'none' || st.visibility === 'hidden' || st.visibility === 'collapse') return false;
    let effOpacity = 1;
    let cur = el;
    while (cur && cur.nodeType === 1) {
      const cst = cur === el ? st : getComputedStyle(cur);
      const op = Number(cst.opacity);
      if (!Number.isNaN(op)) {
        effOpacity *= op;
        if (effOpacity < 0.05) return false;
      }
      if (cur !== el && (cst.overflow === 'hidden' || cst.overflow === 'clip' || cst.overflowX === 'hidden' || cst.overflowY === 'hidden')) {
        const ar = cur.getBoundingClientRect();
        if (ar.width < 1 || ar.height < 1) return false;
        if (r.right <= ar.left + 0.5 || r.left >= ar.right - 0.5 || r.bottom <= ar.top + 0.5 || r.top >= ar.bottom - 0.5) {
          return false;
        }
      }
      cur = cur.parentElement;
    }
    return true;
  };

  const ignored = new Set(__IGNORED_RULES__);
  const defects = [];
  const seen = new Set();
  const push = (d) => {
    if (ignored.has(String(d.rule || '').toLowerCase())) return;
    const key = `${d.rule}:${d.selector}`;
    if (seen.has(key) || defects.length >= 12) return;
    seen.add(key);
    defects.push(d);
  };

  const interactive = new Set(['A', 'BUTTON', 'INPUT', 'SELECT', 'TEXTAREA', 'SUMMARY']);
  const all = document.querySelectorAll('body *');
  const limit = Math.min(all.length, 1500);
  for (let i = 0; i < limit; i++) {
    const el = all[i];
    const st = getComputedStyle(el);
    const r = el.getBoundingClientRect();
    if (!visible(el, st, r) || r.bottom < 0 || r.top > window.innerHeight) continue;

    let directText = '';
    for (const n of el.childNodes) {
      if (n.nodeType === 3 && n.nodeValue && n.nodeValue.trim()) directText += n.nodeValue.trim() + ' ';
    }
    directText = directText.trim();
    const fontSize = parseFloat(st.fontSize) || 16;

    if (directText.length > 0) {
      const fgRaw = parseRgba(st.color);
      const bg = fgRaw && fgRaw[3] > 0.05 ? effectiveBg(el) : null;
      if (fgRaw && bg) {
        const fg = over(fgRaw, bg);
        const cr = ratio(fg, bg);
        const weight = parseInt(st.fontWeight, 10) || 400;
        const req = (fontSize >= 24 || (fontSize >= 18.66 && weight >= 700)) ? 3.0 : 4.5;
        if (cr + 0.02 < req) {
          const rounded = Math.round(cr * 100) / 100;
          const s = sel(el);
          push({
            severity: rounded < 3.0 ? 'P0' : 'P1',
            rule: 'low-contrast',
            viewport: 'desktop',
            title: `Low-contrast text on ${s}`,
            selector: s,
            evidence: `Contrast ${rounded}:1 (needs ${req}:1) · ${hex(fg)} on ${hex(bg)}`,
            diagnosis: 'Foreground text falls below WCAG 2.2 AA contrast on its rendered background, hurting legibility in bright light and for low-vision readers.',
            rect: [r.x, r.y, r.width, r.height],
          });
        }
      }
      if (fontSize < 11.5) {
        const s = sel(el);
        push({
          severity: 'P2',
          rule: 'undersized-text',
          viewport: 'desktop',
          title: `Undersized text (${Math.round(fontSize)}px) on ${s}`,
          selector: s,
          evidence: `font-size ${Math.round(fontSize * 10) / 10}px (floor >= 12px)`,
          diagnosis: 'Sub-12px copy forces squinting on standard displays and collapses under presbyopia or mobile scaling.',
          rect: [r.x, r.y, r.width, r.height],
        });
      }
    }

    const clipX = (st.overflowX === 'hidden' || st.overflowX === 'clip') && el.scrollWidth > el.clientWidth + 2 && el.clientWidth > 2;
    if (clipX && r.width > 4 && r.height > 4) {
      let textClipped = false;
      const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      let tn;
      while ((tn = walker.nextNode())) {
        if (!tn.nodeValue || !tn.nodeValue.trim()) continue;
        const range = document.createRange();
        range.selectNodeContents(tn);
        const tr = range.getBoundingClientRect();
        if (tr.width < 1 && tr.height < 1) continue;
        if (tr.right > r.right + 1.5 || tr.left < r.left - 1.5) {
          textClipped = true;
          break;
        }
      }
      if (textClipped) {
        const dx = Math.round(el.scrollWidth - el.clientWidth);
        const s = sel(el);
        push({
          severity: 'P1',
          rule: 'clipped-text',
          viewport: 'desktop',
          title: `Horizontally clipped content on ${s}`,
          selector: s,
          evidence: `Clipped by +${dx}px (${Math.round(el.clientWidth)}px box)`,
          diagnosis: 'Visible text exceeds its hidden-overflow container and gets cut off silently.',
          rect: [r.x, r.y, r.width, r.height],
        });
      }
    }

    const role = el.getAttribute('role') || '';
    const isCtrl = interactive.has(el.tagName) || role === 'button' || role === 'tab' || role === 'link';
    if (isCtrl && (el.tagName !== 'INPUT' || el.type !== 'hidden')) {
      const isInlineLink = el.tagName === 'A' && st.display === 'inline' && el.closest('p, li');
      if (!isInlineLink && (r.width < 43.5 || r.height < 43.5)) {
        const s = sel(el);
        push({
          severity: r.width < 32 || r.height < 32 ? 'P0' : 'P1',
          rule: 'small-tap-target',
          viewport: 'desktop',
          title: `Cramped interactive target on ${s}`,
          selector: s,
          evidence: `Target ${Math.round(r.width)}x${Math.round(r.height)}px (needs >= 44x44px)`,
          diagnosis: 'Small controls cause mis-taps on touch devices and slow down pointer acquisition.',
          rect: [r.x, r.y, r.width, r.height],
        });
      }
    }
  }

  return {
    title: document.title || location.pathname || 'Page',
    overflowPx: Math.max(0, Math.round(document.documentElement.scrollWidth - document.documentElement.clientWidth)),
    defects,
  };
})()"#;

const PHONE_OVERFLOW_PROBE_JS: &str = r#"(() => {
  const vw = document.documentElement.clientWidth;
  const overflowPx = Math.max(0, Math.round(document.documentElement.scrollWidth - vw));
  if (overflowPx <= 0) return { overflowPx: 0 };
  const cssEsc = (s) => (typeof CSS !== 'undefined' && typeof CSS.escape === 'function')
    ? CSS.escape(s)
    : String(s).replace(/([^a-zA-Z0-9_-])/g, '\\$1');
  let offender = null;
  let worstRight = vw;
  const all = document.querySelectorAll('body *');
  const limit = Math.min(all.length, 1200);
  for (let i = 0; i < limit; i++) {
    const el = all[i];
    const r = el.getBoundingClientRect();
    if (r.width < 1 || r.height < 1) continue;
    if (r.right > worstRight + 1) {
      worstRight = r.right;
      const sel = el.id ? ('#' + cssEsc(el.id)) : el.tagName.toLowerCase();
      offender = {
        selector: sel,
        rect: [Math.max(0, r.x), Math.max(0, r.y), Math.min(vw, r.width), Math.min(260, Math.max(48, r.height))],
      };
    }
  }
  return {
    overflowPx,
    selector: offender ? offender.selector : 'body',
    rect: offender ? offender.rect : [0, 0, vw, 220],
  };
})()"#;

struct TrackedAfter {
    rect: [f64; 4],
    matched_after_selectors: Vec<String>,
}

struct SurfaceCapture {
    desktop_img: Image,
    desktop_scale: f64,
    phone_img: Option<Image>,
    phone_scale: f64,
    title: String,
    defects: Vec<Value>,
    resolved_after: HashMap<String, TrackedAfter>,
}

fn defect_probe_script(ignored_rules: &HashSet<String>) -> String {
    let list: Vec<&String> = ignored_rules.iter().collect();
    let json_list = serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string());
    DEFECT_PROBE_JS.replace("__IGNORED_RULES__", &json_list)
}

fn resolve_rects_script(selectors: &[String], after_selectors: &[String]) -> String {
    let json_sels = serde_json::to_string(selectors).unwrap_or_else(|_| "[]".to_string());
    let json_after = serde_json::to_string(after_selectors).unwrap_or_else(|_| "[]".to_string());
    format!(
        r#"(() => {{
  const sels = {json_sels};
  const afterSels = {json_after};
  const afterEls = afterSels.map((as) => {{
    try {{ return [as, document.querySelector(as)]; }} catch {{ return [as, null]; }}
  }}).filter((pair) => pair[1] !== null);
  const out = {{}};
  for (const s of sels) {{
    try {{
      const el = document.querySelector(s);
      if (!el) continue;
      const st = getComputedStyle(el);
      const r = el.getBoundingClientRect();
      if (r.width < 1 || r.height < 1 || st.display === 'none' || st.visibility === 'hidden' || Number(st.opacity) < 0.05) continue;
      if (r.bottom < 0 || r.top > window.innerHeight) continue;
      const matched = afterEls.filter(([, ael]) => ael === el).map(([as]) => as);
      out[s] = {{ rect: [r.x, r.y, r.width, r.height], matched }};
    }} catch {{}}
  }}
  return out;
}})()"#
    )
}

fn capture_surface(
    browser: &mut Browser,
    url: &str,
    ignored_rules: &HashSet<String>,
    track_selectors: &[String],
    capture_phone_shot_always: bool,
) -> Result<SurfaceCapture, String> {
    // 1. Desktop capture + defect probe (+ optional DOM-identity tracking for --after).
    let probe_js = defect_probe_script(ignored_rules);
    let mut page = browser.new_page().map_err(|e| e.message)?;
    let desktop_res: Result<(Image, f64, Value, HashMap<String, TrackedAfter>), String> = (|| {
        page.set_viewport(DESKTOP_VP).map_err(|e| e.message)?;
        page.goto(url, "load", NAV_TIMEOUT).map_err(|e| e.message)?;
        settle(&mut page);
        let _ = page.evaluate("window.scrollTo({ left: 0, top: 0, behavior: 'instant' })");
        let probe = page.evaluate_value(&probe_js).map_err(|e| e.message)?;
        let after_sels: Vec<String> = probe
            .get("defects")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().map(|d| str_val(d, "selector")).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();
        let mut resolved = HashMap::new();
        if !track_selectors.is_empty() {
            let rv = page
                .evaluate_value(&resolve_rects_script(track_selectors, &after_sels))
                .map_err(|e| e.message)?;
            if let Some(obj) = rv.as_object() {
                for (k, v) in obj {
                    if let Some(a) = v.get("rect").and_then(Value::as_array) {
                        if a.len() == 4 {
                            let matched = v
                                .get("matched")
                                .and_then(Value::as_array)
                                .map(|m| m.iter().filter_map(Value::as_str).map(String::from).collect())
                                .unwrap_or_default();
                            resolved.insert(
                                k.clone(),
                                TrackedAfter {
                                    rect: [
                                        a[0].as_f64().unwrap_or(0.0),
                                        a[1].as_f64().unwrap_or(0.0),
                                        a[2].as_f64().unwrap_or(120.0),
                                        a[3].as_f64().unwrap_or(48.0),
                                    ],
                                    matched_after_selectors: matched,
                                },
                            );
                        }
                    }
                }
            }
        }
        let data = page.screenshot_viewport().map_err(|e| e.message)?;
        let png = base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|e| e.to_string())?;
        let image = png_io::decode_png(&png)?.image;
        let scale = image.width as f64 / DESKTOP_VP.width as f64;
        Ok((image, scale, probe, resolved))
    })();
    page.close();
    let (desktop_img, desktop_scale, probe, resolved_after) = desktop_res?;

    // 2. Phone overflow check (390x844) + real phone screenshot when needed.
    let mut phone = browser.new_page().map_err(|e| e.message)?;
    let phone_res = (|| -> Result<(u32, String, [f64; 4], Option<Image>, f64), String> {
        phone.set_viewport(PHONE_VP).map_err(|e| e.message)?;
        phone.goto(url, "load", NAV_TIMEOUT).map_err(|e| e.message)?;
        settle(&mut phone);
        let _ = phone.evaluate("window.scrollTo({ left: 0, top: 0, behavior: 'instant' })");
        let v = phone
            .evaluate_value(PHONE_OVERFLOW_PROBE_JS)
            .map_err(|e| e.message)?;
        let ov = v.get("overflowPx").and_then(Value::as_u64).unwrap_or(0) as u32;
        let sel = v
            .get("selector")
            .and_then(Value::as_str)
            .unwrap_or("body")
            .to_string();
        let rect_arr = v.get("rect").and_then(Value::as_array);
        let rect = [
            rect_arr.and_then(|a| a.first()).and_then(Value::as_f64).unwrap_or(0.0),
            rect_arr.and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(0.0),
            rect_arr.and_then(|a| a.get(2)).and_then(Value::as_f64).unwrap_or(PHONE_VP.width as f64),
            rect_arr.and_then(|a| a.get(3)).and_then(Value::as_f64).unwrap_or(220.0),
        ];
        let (p_img, p_scale) = if ov > 0 || capture_phone_shot_always {
            let data = phone.screenshot_viewport().map_err(|e| e.message)?;
            let png = base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|e| e.to_string())?;
            let img = png_io::decode_png(&png)?.image;
            let sc = img.width as f64 / PHONE_VP.width as f64;
            (Some(img), sc)
        } else {
            (None, 1.0)
        };
        Ok((ov, sel, rect, p_img, p_scale))
    })();
    phone.close();
    let (phone_overflow_px, phone_sel, phone_rect, phone_img, phone_scale) =
        phone_res.map_err(|e| format!("phone 390x844 check failed: {e}"))?;

    let title = probe
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("Page")
        .to_string();
    let mut defects = probe
        .get("defects")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    if phone_overflow_px > 0 && !ignored_rules.contains("mobile-overflow") {
        defects.push(json!({
            "severity": "P1",
            "rule": "mobile-overflow",
            "viewport": "phone",
            "title": format!("Horizontal overflow at 390px phone width ({phone_sel})"),
            "selector": phone_sel,
            "evidence": format!("Phone 390x844 overflow +{phone_overflow_px}px"),
            "diagnosis": "Fixed-width elements force horizontal scrolling on a 390px phone viewport.",
            "rect": phone_rect
        }));
    }

    Ok(SurfaceCapture {
        desktop_img,
        desktop_scale,
        phone_img,
        phone_scale,
        title,
        defects,
        resolved_after,
    })
}

/// POSIX single-quote a string so page-controlled content (such as `$(...)` or
/// backticks in element IDs) is strictly literal when copied into a shell.
pub fn shell_single_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

pub fn build_live_command(selector: &str, target: &str) -> String {
    let target_flag = if target.starts_with("http://") || target.starts_with("https://") {
        format!("--dev-url {}", shell_single_quote(target))
    } else {
        format!("--target {}", shell_single_quote(target))
    };
    format!(
        "impeccable live-generate --boot --open {target_flag} --selector {} --action polish",
        shell_single_quote(selector)
    )
}

pub fn build_ignore_command(rule: &str) -> String {
    format!("impeccable ignores add-rule {}", shell_single_quote(rule))
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn str_val(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

pub fn render_sheet_html(
    page_title: &str,
    target_label: &str,
    lenses: &[(&str, &str, String)], // (id, label, data_url)
    defects: &[SheetDefect],
    after_label: Option<&str>,
    after_count: Option<usize>,
) -> String {
    let p0 = defects.iter().filter(|d| d.severity == "P0").count();
    let p1 = defects.iter().filter(|d| d.severity == "P1").count();
    let p2 = defects.iter().filter(|d| d.severity == "P2").count();

    let lens_buttons: String = lenses
        .iter()
        .enumerate()
        .map(|(idx, (id, lbl, _))| {
            let active = if idx == 0 { " active" } else { "" };
            let pressed = if idx == 0 { "true" } else { "false" };
            format!(
                "<button type=\"button\" class=\"lens-btn{active}\" data-lens=\"{id}\" aria-pressed=\"{pressed}\">{lbl}</button>"
            )
        })
        .collect();

    let lens_json_entries: Vec<String> = lenses
        .iter()
        .map(|(id, _, url)| format!("\"{}\":\"{}\"", escape_html(id), url))
        .collect();
    let lenses_js = format!("{{{}}}", lens_json_entries.join(","));
    let first_lens_url = lenses.first().map(|l| l.2.as_str()).unwrap_or("");

    let pins_html: String = defects
        .iter()
        .filter(|d| d.viewport != "phone")
        .map(|d| {
            let left_pct = ((d.rect[0] / DESKTOP_VP.width as f64) * 100.0).clamp(2.5, 93.0);
            let top_pct = ((d.rect[1] / DESKTOP_VP.height as f64) * 100.0).clamp(3.5, 92.0);
            let w_pct = ((d.rect[2] / DESKTOP_VP.width as f64) * 100.0).clamp(2.0, 98.0 - left_pct);
            let h_pct = ((d.rect[3] / DESKTOP_VP.height as f64) * 100.0).clamp(2.0, 98.0 - top_pct);
            let sev_cls = d.severity.to_ascii_lowercase();
            format!(
                "<div class=\"pin-box {sev_cls}\" data-id=\"{id}\" style=\"left:{left_pct:.2}%;top:{top_pct:.2}%;width:{w_pct:.2}%;height:{h_pct:.2}%\"><button type=\"button\" class=\"pin-dot {sev_cls}\" data-pin=\"{id}\" aria-label=\"Inspect finding {id}: {title}\">{id}</button></div>",
                id = d.id,
                title = escape_html(&d.title),
            )
        })
        .collect();

    let cards_html: String = if defects.is_empty() {
        "<div class=\"empty-card\"><h2>No deterministic defects detected</h2><p>Contrast, tap targets, text clipping, and 390px mobile overflow checks all passed at rest.</p></div>".to_string()
    } else {
        defects
            .iter()
            .map(|d| {
                let sev_cls = d.severity.to_ascii_lowercase();
                let live_cmd = build_live_command(&d.selector, target_label);
                let ignore_cmd = build_ignore_command(&d.rule);
                let vp_tag = if d.viewport == "phone" { " · 390px" } else { "" };
                format!(
                    r#"<article class="card" id="finding-{id}" data-card="{id}">
  <div class="card-head">
    <span class="badge {sev_cls}">#{id} &middot; {sev}{vp_tag}</span>
    <span class="rule">{rule}</span>
  </div>
  <h2>{title}</h2>
  <div class="crop-frame"><img src="{crop}" alt="Cropped defect {id}: {title}"></div>
  <div class="evidence">{evidence}</div>
  <p class="diag">{diagnosis}</p>
  <div class="actions">
    <button type="button" class="act act-primary" data-copy="{prompt}">Copy Fix Prompt</button>
    <button type="button" class="act" data-copy="{live}">Open in Live</button>
    <button type="button" class="act" data-copy="{ignore}">Ignore Rule</button>
  </div>
</article>"#,
                    id = d.id,
                    sev = escape_html(&d.severity),
                    vp_tag = vp_tag,
                    rule = escape_html(&d.rule),
                    title = escape_html(&d.title),
                    crop = d.crop_b64,
                    evidence = escape_html(&d.evidence),
                    diagnosis = escape_html(&d.diagnosis),
                    prompt = escape_html(&d.fix_prompt),
                    live = escape_html(&live_cmd),
                    ignore = escape_html(&ignore_cmd),
                )
            })
            .collect()
    };

    let proof_tab_btn = if let Some(ac) = after_count {
        format!(
            "<button type=\"button\" class=\"tab-btn\" data-tab=\"proof\">Before / After Proof ({} &rarr; {})</button>",
            defects.len(),
            ac
        )
    } else {
        String::new()
    };

    let proof_section = if let Some(al) = after_label {
        let rows: String = defects
            .iter()
            .map(|d| {
                let after_img = d
                    .after_crop_b64
                    .as_deref()
                    .map(|src| format!("<img src=\"{src}\" alt=\"After fix for finding {}\">", d.id))
                    .unwrap_or_else(|| "<div class=\"muted\">No matching region captured</div>".into());
                let status = d.after_evidence.as_deref().unwrap_or("Verified after fix");
                format!(
                    r#"<div class="proof-row">
  <div class="proof-meta"><strong>#{id} {title}</strong><span>{before_ev} &rarr; {after_ev}</span></div>
  <div class="proof-pair">
    <figure><figcaption>Before</figcaption><img src="{before_src}" alt="Before finding {id}"></figure>
    <figure><figcaption>After</figcaption>{after_img}</figure>
  </div>
</div>"#,
                    id = d.id,
                    title = escape_html(&d.title),
                    before_ev = escape_html(&d.evidence),
                    after_ev = escape_html(status),
                    before_src = d.crop_b64,
                )
            })
            .collect();
        format!(
            "<section id=\"view-proof\" class=\"proof-view\" hidden><h2>Before / After Crop Proof</h2><p class=\"lead\">Paired crops comparing {} against {}.</p>{}</section>",
            escape_html(target_label),
            escape_html(al),
            rows
        )
    } else {
        String::new()
    };

    format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Visual Critique Sheet: {page_title}</title>
  <style>
    :root {{
      --bg: #ffffff;
      --surface: #f7f7f5;
      --ink: #121210;
      --ink-2: #4f4f4a;
      --rule: #dfdfd9;
      --gold: #ffba00;
      --gold-ink: #0b0903;
      --p0: #b91c1c;
      --p1: #9a5200;
      --p2: #1d4ed8;
      --serif: "Iowan Old Style", Georgia, serif;
      --sans: -apple-system, BlinkMacSystemFont, "SF Pro Text", sans-serif;
      --mono: ui-monospace, "SF Mono", Menlo, monospace;
    }}
    @media (prefers-color-scheme: dark) {{
      :root {{
        --bg: #11100d;
        --surface: #191814;
        --ink: #f3f1eb;
        --ink-2: #b8b3a6;
        --rule: #2e2c26;
        --p0: #f87171;
        --p1: #fbbf24;
        --p2: #93c5fd;
      }}
    }}
    *, *::before, *::after {{ box-sizing: border-box; }}
    body {{ margin: 0; background: var(--bg); color: var(--ink); font-family: var(--sans); font-size: 16px; line-height: 1.5; }}
    button:focus-visible {{ outline: 2px solid var(--gold); outline-offset: 2px; }}
    .topbar {{
      display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between;
      gap: 12px 20px; padding: 16px 24px; border-bottom: 1px solid var(--rule); background: var(--surface);
    }}
    h1 {{ font-family: var(--serif); font-size: 1.5rem; margin: 0; font-weight: 600; }}
    .sub {{ font-size: 14px; color: var(--ink-2); font-family: var(--mono); }}
    .tabs {{ display: flex; gap: 8px; flex-wrap: wrap; }}
    .tab-btn, .lens-btn, .act {{
      font-family: var(--sans); font-size: 14px; font-weight: 500; min-height: 44px; padding: 8px 14px;
      border-radius: 8px; border: 1px solid var(--rule); background: var(--bg); color: var(--ink); cursor: pointer;
    }}
    .tab-btn.active, .lens-btn.active, .act-primary {{
      background: var(--ink); color: var(--bg); border-color: var(--ink);
    }}
    .counts {{ font-family: var(--mono); font-size: 13px; color: var(--ink-2); }}
    .toolbar {{
      display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px;
      padding: 12px 24px; border-bottom: 1px solid var(--rule);
    }}
    .lenses {{ display: flex; flex-wrap: wrap; gap: 8px; }}
    .pins-toggle {{ display: inline-flex; align-items: center; gap: 8px; font-size: 14px; min-height: 44px; cursor: pointer; }}
    .workspace {{ display: grid; grid-template-columns: minmax(0, 1.35fr) minmax(320px, 1fr); gap: 24px; padding: 24px; max-width: 1440px; margin: 0 auto; }}
    .specimen-wrap {{ position: relative; border: 1px solid var(--rule); border-radius: 10px; overflow: hidden; background: var(--surface); align-self: start; }}
    .specimen-wrap img {{ display: block; width: 100%; height: auto; }}
    .pins-layer {{ position: absolute; inset: 0; pointer-events: none; }}
    .pins-layer.hidden {{ display: none; }}
    .pin-box {{ position: absolute; border: 2px dashed var(--p1); border-radius: 4px; pointer-events: none; }}
    .pin-box.p0 {{ border-color: var(--p0); }}
    .pin-box.p2 {{ border-color: var(--p2); }}
    .pin-dot {{
      pointer-events: auto; position: absolute; top: -14px; left: -14px; width: 28px; height: 28px; min-height: 28px;
      padding: 0; border-radius: 999px; border: 2px solid var(--bg); background: var(--p1); color: #ffffff;
      font-family: var(--mono); font-size: 13px; font-weight: 700; cursor: pointer;
    }}
    .pin-dot.p0 {{ background: var(--p0); }}
    .pin-dot.p2 {{ background: var(--p2); }}
    .cards {{ display: flex; flex-direction: column; gap: 16px; }}
    .card, .empty-card {{ border: 1px solid var(--rule); border-radius: 10px; padding: 16px; background: var(--surface); }}
    .card.focused {{ border-color: var(--gold); box-shadow: 0 0 0 2px var(--gold); }}
    .card-head {{ display: flex; justify-content: space-between; align-items: center; gap: 8px; margin-bottom: 8px; }}
    .badge {{ font-family: var(--mono); font-size: 13px; font-weight: 700; padding: 3px 8px; border-radius: 6px; color: #ffffff; background: var(--p1); }}
    .badge.p0 {{ background: var(--p0); }}
    .badge.p2 {{ background: var(--p2); }}
    .rule {{ font-family: var(--mono); font-size: 13px; color: var(--ink-2); }}
    .card h2 {{ font-family: var(--serif); font-size: 1.15rem; margin: 0 0 10px; }}
    .crop-frame {{ border: 1px solid var(--rule); border-radius: 6px; overflow: hidden; background: var(--bg); margin-bottom: 10px; padding: 8px; }}
    .crop-frame img {{ display: block; max-width: 100%; max-height: 180px; width: auto; height: auto; margin: 0 auto; }}
    .evidence {{ font-family: var(--mono); font-size: 13px; padding: 6px 10px; border-radius: 6px; background: var(--bg); border: 1px solid var(--rule); margin-bottom: 10px; }}
    .diag {{ margin: 0 0 12px; font-size: 15px; color: var(--ink-2); }}
    .actions {{ display: flex; flex-wrap: wrap; gap: 8px; }}
    .proof-view {{ max-width: 1200px; margin: 0 auto; padding: 24px; }}
    .proof-row {{ border: 1px solid var(--rule); border-radius: 10px; padding: 16px; margin-bottom: 16px; background: var(--surface); }}
    .proof-meta {{ display: flex; flex-wrap: wrap; justify-content: space-between; gap: 8px; margin-bottom: 12px; font-size: 14px; }}
    .proof-pair {{ display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 16px; }}
    .proof-pair figure {{ margin: 0; border: 1px solid var(--rule); border-radius: 6px; padding: 10px; background: var(--bg); }}
    .proof-pair figcaption {{ font-family: var(--mono); font-size: 13px; color: var(--ink-2); margin-bottom: 8px; }}
    .proof-pair img {{ display: block; max-width: 100%; max-height: 180px; width: auto; height: auto; }}
    .toast {{
      position: fixed; bottom: 20px; right: 20px; background: var(--ink); color: var(--bg);
      padding: 12px 16px; border-radius: 8px; font-size: 14px; opacity: 0; pointer-events: none; transition: opacity 150ms ease;
    }}
    .toast.show {{ opacity: 1; }}
    @media (max-width: 900px) {{
      .workspace, .proof-pair {{ grid-template-columns: 1fr; }}
    }}
  </style>
</head>
<body>
  <header class="topbar">
    <div>
      <h1>Visual Critique Sheet: {page_title}</h1>
      <div class="sub">{target_label}</div>
    </div>
    <div class="tabs">
      <button type="button" class="tab-btn active" data-tab="critique">Critique &amp; Lenses ({total})</button>
      {proof_tab_btn}
    </div>
    <div class="counts">{p0} P0 &middot; {p1} P1 &middot; {p2} P2</div>
  </header>

  <section id="view-critique">
    <div class="toolbar">
      <div class="lenses" role="group" aria-label="Visual lenses">{lens_buttons}</div>
      <label class="pins-toggle"><input type="checkbox" id="pins-check" checked> Show pins</label>
    </div>
    <main class="workspace">
      <div class="specimen-wrap">
        <img id="specimen-img" src="{first_lens_url}" alt="Page specimen">
        <div class="pins-layer" id="pins-layer">{pins_html}</div>
      </div>
      <div class="cards">{cards_html}</div>
    </main>
  </section>

  {proof_section}

  <div class="toast" id="toast" role="status" aria-live="polite"></div>

  <script>
    const LENSES = {lenses_js};
    const img = document.getElementById('specimen-img');
    const pinsLayer = document.getElementById('pins-layer');
    const toast = document.getElementById('toast');
    let toastTimer = null;
    function notify(msg) {{
      toast.textContent = msg;
      toast.classList.add('show');
      clearTimeout(toastTimer);
      toastTimer = setTimeout(() => toast.classList.remove('show'), 2200);
    }}
    document.querySelectorAll('.lens-btn').forEach((btn) => {{
      btn.addEventListener('click', () => {{
        const id = btn.dataset.lens;
        if (LENSES[id]) img.src = LENSES[id];
        document.querySelectorAll('.lens-btn').forEach((b) => {{
          const on = b === btn;
          b.classList.toggle('active', on);
          b.setAttribute('aria-pressed', on ? 'true' : 'false');
        }});
      }});
    }});
    document.getElementById('pins-check').addEventListener('change', (e) => {{
      pinsLayer.classList.toggle('hidden', !e.target.checked);
    }});
    document.querySelectorAll('[data-pin]').forEach((dot) => {{
      dot.addEventListener('click', () => {{
        const id = dot.dataset.pin;
        document.querySelectorAll('.card').forEach((c) => c.classList.remove('focused'));
        const card = document.getElementById('finding-' + id);
        if (card) {{
          card.classList.add('focused');
          card.scrollIntoView({{ behavior: 'smooth', block: 'center' }});
        }}
      }});
    }});
    document.querySelectorAll('[data-copy]').forEach((btn) => {{
      btn.addEventListener('click', async () => {{
        const text = btn.dataset.copy || '';
        try {{ await navigator.clipboard.writeText(text); }} catch {{}}
        notify('Copied to clipboard: ' + text.slice(0, 64));
      }});
    }});
    document.querySelectorAll('.tab-btn').forEach((btn) => {{
      btn.addEventListener('click', () => {{
        const tab = btn.dataset.tab;
        document.querySelectorAll('.tab-btn').forEach((b) => b.classList.toggle('active', b === btn));
        document.getElementById('view-critique').hidden = tab !== 'critique';
        const proof = document.getElementById('view-proof');
        if (proof) proof.hidden = tab !== 'proof';
      }});
    }});
  </script>
</body>
</html>
"#,
        page_title = escape_html(page_title),
        target_label = escape_html(target_label),
        total = defects.len(),
    )
}

fn resolve_target(target: &str, cwd: &Path) -> Result<String, String> {
    if target.contains("://") {
        Ok(target.to_string())
    } else {
        cwd.join(target)
            .canonicalize()
            .map(|p| file_url(&p))
            .map_err(|_| format!("No page at {target}\n"))
    }
}

fn shown(path: &Path, cwd: &Path) -> String {
    path.strip_prefix(cwd).unwrap_or(path).display().to_string()
}

pub fn run(rest: &[String], io: &mut Io) -> i32 {
    let args = match parse_args(rest) {
        Ok(Some(a)) => a,
        Ok(None) => {
            io.out(USAGE);
            return 0;
        }
        Err(msg) => {
            io.err(&msg);
            return 2;
        }
    };

    let url = match resolve_target(&args.page, &io.cwd) {
        Ok(u) => u,
        Err(e) => {
            io.err(&e);
            return 2;
        }
    };
    let after_url = match &args.after {
        Some(a) => match resolve_target(a, &io.cwd) {
            Ok(u) => Some(u),
            Err(e) => {
                io.err(&e);
                return 2;
            }
        },
        None => None,
    };

    let out_file: PathBuf = match &args.out {
        Some(o) => {
            let p = io.cwd.join(o);
            if p.extension().and_then(|e| e.to_str()) == Some("html") {
                p
            } else {
                p.join("critique-sheet.html")
            }
        }
        None => {
            let d = io.cwd.join(".impeccable").join("critique");
            impeccable_common::git::ensure_dir_ignored(&d.to_string_lossy(), &["*"]);
            d.join("critique-sheet.html")
        }
    };
    if let Some(parent) = out_file.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            io.err(&format!("Could not create {}: {e}\n", parent.display()));
            return 1;
        }
    }

    let cwd_str = io.cwd.to_string_lossy().into_owned();
    let home_str = io.env.get("HOME").cloned().unwrap_or_default();
    let cfg_root = if args.page.contains("://") {
        cwd_str.clone()
    } else {
        find_config_root(&args.page, &cwd_str, &home_str)
    };
    let det_cfg = read_detection_config(&cfg_root);
    let ignored_rules: HashSet<String> = det_cfg
        .ignore_rules
        .iter()
        .map(|r| r.to_ascii_lowercase())
        .collect();

    let all_local = is_local_target(&url) && after_url.as_deref().map_or(true, is_local_target);
    let mut browser = match if all_local {
        launch_for_target(&io.env, &url)
    } else {
        launch(&io.env)
    } {
        Ok(b) => b,
        Err(e) => {
            io.err(&format!("critique-sheet needs Chrome or Chromium and found none: {e}\n"));
            return 1;
        }
    };

    let capture_res = (|| -> Result<(SurfaceCapture, Option<SurfaceCapture>), String> {
        let before = capture_surface(&mut browser, &url, &ignored_rules, &[], false)?;
        let has_phone_defect = before
            .defects
            .iter()
            .any(|d| str_val(d, "viewport") == "phone");
        let track_selectors: Vec<String> = before
            .defects
            .iter()
            .filter(|d| str_val(d, "viewport") != "phone")
            .map(|d| str_val(d, "selector"))
            .filter(|s| !s.is_empty())
            .collect();
        let after_data = if let Some(ref au) = after_url {
            let after = capture_surface(&mut browser, au, &ignored_rules, &track_selectors, has_phone_defect)?;
            Some(after)
        } else {
            None
        };
        Ok((before, after_data))
    })();
    browser.close();

    let (before_cap, after_data) = match capture_res {
        Ok(v) => v,
        Err(e) => {
            io.err(&format!("critique-sheet failed: {e}\n"));
            return 1;
        }
    };
    let base_img = before_cap.desktop_img;
    let scale = before_cap.desktop_scale;
    let phone_img = before_cap.phone_img;
    let phone_scale = before_cap.phone_scale;
    let title = before_cap.title;
    let raw_defects = before_cap.defects;

    // Build all 6 deterministic lenses in pure Rust.
    let lens_images: [(&str, &str, Image); 6] = [
        ("original", "Original", base_img.clone()),
        ("squint", "Squint", views::squint(&base_img)),
        ("notan", "Notan", views::notan(&base_img)),
        ("weight", "Weight", views::weight(&base_img)),
        ("deuteranopia", "Colour-blind", views::deuteranopia(&base_img)),
        ("older-eyes", "Older eyes", views::older_eyes(&base_img)),
    ];
    let mut lenses = Vec::with_capacity(6);
    for (id, label, img) in &lens_images {
        match encode_data_url(img, 1080) {
            Ok(url) => lenses.push((*id, *label, url)),
            Err(e) => {
                io.err(&format!("Could not encode {id} lens: {e}\n"));
                return 1;
            }
        }
    }

    let mut defects = Vec::with_capacity(raw_defects.len());
    let mut ordered_raw = raw_defects;
    ordered_raw.sort_by_key(|d| match str_val(d, "severity").as_str() {
        "P0" => 0u8,
        "P1" => 1u8,
        _ => 2u8,
    });
    for (idx, d) in ordered_raw.iter().enumerate() {
        let viewport = match str_val(d, "viewport").as_str() {
            "phone" => "phone".to_string(),
            _ => "desktop".to_string(),
        };
        let arr = d.get("rect").and_then(Value::as_array);
        let rect = [
            arr.and_then(|a| a.first()).and_then(Value::as_f64).unwrap_or(0.0),
            arr.and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(0.0),
            arr.and_then(|a| a.get(2)).and_then(Value::as_f64).unwrap_or(120.0),
            arr.and_then(|a| a.get(3)).and_then(Value::as_f64).unwrap_or(48.0),
        ];
        let (src_img, src_scale) = if viewport == "phone" {
            match phone_img.as_ref() {
                Some(pi) => (pi, phone_scale),
                None => (&base_img, scale),
            }
        } else {
            (&base_img, scale)
        };
        let crop = crop_image(
            src_img,
            rect[0] * src_scale,
            rect[1] * src_scale,
            rect[2] * src_scale,
            rect[3] * src_scale,
            18,
        );
        let crop_b64 = match encode_data_url(&crop, 560) {
            Ok(s) => s,
            Err(e) => {
                io.err(&format!("Could not encode crop {}: {e}\n", idx + 1));
                return 1;
            }
        };
        let selector = str_val(d, "selector");
        let rule = str_val(d, "rule");
        let evidence = str_val(d, "evidence");

        let after_crop_b64 = if let Some(ref acap) = after_data {
            if viewport == "phone" {
                acap.phone_img.as_ref().and_then(|pimg| {
                    let ac = crop_image(
                        pimg,
                        rect[0] * acap.phone_scale,
                        rect[1] * acap.phone_scale,
                        rect[2] * acap.phone_scale,
                        rect[3] * acap.phone_scale,
                        18,
                    );
                    encode_data_url(&ac, 560).ok()
                })
            } else {
                acap.resolved_after.get(&selector).and_then(|tracked| {
                    let new_rect = tracked.rect;
                    let ac = crop_image(
                        &acap.desktop_img,
                        new_rect[0] * acap.desktop_scale,
                        new_rect[1] * acap.desktop_scale,
                        new_rect[2] * acap.desktop_scale,
                        new_rect[3] * acap.desktop_scale,
                        18,
                    );
                    encode_data_url(&ac, 560).ok()
                })
            }
        } else {
            None
        };

        let after_evidence = after_data.as_ref().map(|acap| {
            if viewport == "phone" {
                if let Some(still) = acap.defects.iter().find(|ad| str_val(ad, "rule") == rule) {
                    format!("Still failing: {}", str_val(still, "evidence"))
                } else {
                    "Resolved".to_string()
                }
            } else {
                let tracked = acap.resolved_after.get(&selector);
                let still = acap.defects.iter().find(|ad| {
                    if str_val(ad, "rule") != rule {
                        return false;
                    }
                    let ad_sel = str_val(ad, "selector");
                    ad_sel == selector
                        || tracked.is_some_and(|t| t.matched_after_selectors.contains(&ad_sel))
                });
                if let Some(s) = still {
                    format!("Still failing: {}", str_val(s, "evidence"))
                } else if tracked.is_none() {
                    "Element removed or moved off-viewport".to_string()
                } else {
                    "Resolved".to_string()
                }
            }
        });

        let fix_prompt = format!(
            "Fix {rule} on {selector} in {}: {evidence}",
            args.page
        );
        defects.push(SheetDefect {
            id: idx + 1,
            severity: str_val(d, "severity"),
            rule,
            viewport,
            title: str_val(d, "title"),
            selector,
            evidence,
            diagnosis: str_val(d, "diagnosis"),
            fix_prompt,
            rect,
            crop_b64,
            after_crop_b64,
            after_evidence,
        });
    }

    let after_count = after_data.as_ref().map(|acap| acap.defects.len());
    let html = render_sheet_html(
        &title,
        &args.page,
        &lenses,
        &defects,
        args.after.as_deref(),
        after_count,
    );

    if let Err(e) = std::fs::write(&out_file, &html) {
        io.err(&format!("Could not write {}: {e}\n", out_file.display()));
        return 1;
    }

    let rel = shown(&out_file, &io.cwd);
    if args.json {
        let payload = json!({
            "sheet": rel,
            "target": args.page,
            "after": args.after,
            "defects": defects.len(),
            "afterDefects": after_count,
            "lenses": lenses.iter().map(|(id, _, _)| *id).collect::<Vec<_>>(),
            "bytes": html.len(),
        });
        io.out(&format!("{}\n", serde_json::to_string_pretty(&payload).unwrap()));
    } else {
        io.out(&format!("sheet: {rel}\n"));
        io.out(&format!("defects: {}\n", defects.len()));
        if let Some(ac) = after_count {
            io.out(&format!("after: {ac}\n"));
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_args_validates_flags() {
        assert_eq!(parse_args(&["--help".into()]).unwrap(), None);
        let parsed = parse_args(&[
            "before.html".into(),
            "--after".into(),
            "after.html".into(),
            "--out".into(),
            "out/sheet.html".into(),
            "--json".into(),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(parsed.page, "before.html");
        assert_eq!(parsed.after.as_deref(), Some("after.html"));
        assert_eq!(parsed.out.as_deref(), Some("out/sheet.html"));
        assert!(parsed.json);

        assert!(parse_args(&[]).is_err());
        assert!(parse_args(&["before.html".into(), "--after".into()]).is_err());
        assert!(parse_args(&["before.html".into(), "--unknown".into()]).is_err());
    }

    #[test]
    fn crop_image_clamps_safely_and_preserves_pixels() {
        let mut img = raster::create_image(100, 80, [10, 20, 30, 255]);
        raster::fill_rect(&mut img, 40.0, 30.0, 20.0, 15.0, [200.0, 100.0, 50.0, 255.0]);
        let c = crop_image(&img, 40.0, 30.0, 20.0, 15.0, 5);
        assert_eq!((c.width, c.height), (30, 25));
        // Center pixel inside crop should be the painted orange.
        let o = (12 * c.width + 15) * 4;
        assert_eq!(&c.data[o..o + 3], &[200, 100, 50]);

        // Out-of-bounds rect clamps cleanly without panic.
        let edge = crop_image(&img, -20.0, 75.0, 40.0, 50.0, 10);
        assert!(edge.width >= 1 && edge.height >= 1);
    }

    #[test]
    fn generated_sheet_html_passes_detector_with_zero_slop() {
        let stub_img = raster::create_image(64, 40, [240, 240, 240, 255]);
        let url = encode_data_url(&stub_img, 64).unwrap();
        let lenses = vec![
            ("original", "Original", url.clone()),
            ("squint", "Squint", url.clone()),
            ("notan", "Notan", url.clone()),
            ("weight", "Weight", url.clone()),
            ("deuteranopia", "Colour-blind", url.clone()),
            ("older-eyes", "Older eyes", url.clone()),
        ];
        let defects = vec![SheetDefect {
            id: 1,
            severity: "P0".into(),
            rule: "low-contrast".into(),
            viewport: "desktop".into(),
            title: "Low-contrast subtitle".into(),
            selector: "#x$(touch /tmp/proof)".into(),
            evidence: "Contrast 2.3:1 (needs 4.5:1)".into(),
            diagnosis: "Subtitle fails WCAG AA.".into(),
            fix_prompt: "Fix low-contrast on #sub".into(),
            rect: [40.0, 120.0, 420.0, 44.0],
            crop_b64: url.clone(),
            after_crop_b64: Some(url),
            after_evidence: Some("Resolved".into()),
        }];
        let html = render_sheet_html("Kestrel", "before.html", &lenses, &defects, Some("after.html"), Some(0));
        assert!(html.contains("Colour-blind"));
        assert!(html.contains("Before / After Proof"));
        assert!(html.contains("Copy Fix Prompt"));
        // Shell safety & valid CLI commands.
        let live_cmd = build_live_command("#x$(touch /tmp/proof)", "before.html");
        assert!(live_cmd.contains("--boot --open --target 'before.html' --selector '#x$(touch /tmp/proof)'"));
        assert_eq!(build_ignore_command("low-contrast"), "impeccable ignores add-rule 'low-contrast'");
        assert_eq!(shell_single_quote("a'b$(c)"), "'a'\\''b$(c)'");

        let findings = impeccable_html::detect_html_source(&html, Path::new("critique-sheet.html"), &Default::default());
        assert!(
            findings.is_empty(),
            "generated critique-sheet HTML must have 0 detector findings, got: {findings:?}"
        );
    }

    #[test]
    fn real_browser_critique_sheet_builds_crops_lenses_and_proof() {
        let env: std::collections::HashMap<String, String> = std::env::vars().collect();
        if impeccable_browser::discovery::find_browser(&env).is_err() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("impeccable-sheet-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let before = r#"<!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"><title>Before Demo</title><style>
          body { margin: 0; padding: 24px; background: #ffffff; color: #111111; font-family: sans-serif; }
          #sub { color: #c8c8c8; font-size: 14px; }
          .md\:flex { width: 26px; height: 24px; font-size: 10px; padding: 0; }
          #hero { background: linear-gradient(135deg, #0b0b0d, #1f2430); color: #ffffff; padding: 20px; }
          #hidden { opacity: 0; }
          #hidden p { color: #e2e2e2; }
        </style></head><body>
          <section id="hero"><h1>White text on dark gradient</h1></section>
          <p id="sub">Faint low-contrast subtitle</p>
          <button class="md:flex">A</button>
          <button class="md:flex">B</button>
          <div id="hidden"><p>Invisible faint copy</p></div>
        </body></html>"#;

        let after = r#"<!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"><title>After Demo</title><style>
          body { margin: 0; padding: 24px; background: #ffffff; color: #111111; font-family: sans-serif; }
          #spacer { height: 140px; }
          #sub { color: #333333; font-size: 16px; }
          .md\:flex { min-width: 48px; min-height: 44px; font-size: 14px; padding: 10px 16px; background: #111; color: #fff; border: 0; }
          #hero { background: linear-gradient(135deg, #0b0b0d, #1f2430); color: #ffffff; padding: 20px; }
        </style></head><body>
          <section id="hero"><h1>White text on dark gradient</h1></section>
          <div id="spacer"></div>
          <p id="sub">Crisp readable subtitle moved down</p>
          <button class="md:flex">Continue A</button>
        </body></html>"#;

        std::fs::write(dir.join("before.html"), before).unwrap();
        std::fs::write(dir.join("after.html"), after).unwrap();

        let out_path = dir.join("sheet.html");
        let (mut io, cap) = Io::captured("", dir.clone(), env.clone());
        let code = run(
            &[
                "before.html".into(),
                "--after".into(),
                "after.html".into(),
                "--out".into(),
                out_path.display().to_string(),
                "--json".into(),
            ],
            &mut io,
        );
        let stderr = String::from_utf8_lossy(&cap.stderr.borrow()).into_owned();
        assert_eq!(code, 0, "stderr: {stderr}");
        let stdout = String::from_utf8_lossy(&cap.stdout.borrow()).into_owned();
        let val: Value = serde_json::from_str(&stdout).unwrap();
        // #sub low-contrast + BOTH distinct md:flex buttons (escaped & disambiguated) => >= 3 defects
        assert!(val["defects"].as_u64().unwrap() >= 3, "expected >=3 distinct defects, got {val}");
        assert_eq!(val["afterDefects"].as_u64().unwrap(), 0);
        assert_eq!(val["lenses"].as_array().unwrap().len(), 6);

        let html = std::fs::read_to_string(&out_path).unwrap();
        assert!(html.contains("data:image/png;base64,"));
        assert!(html.contains("Before / After Crop Proof"));
        assert!(html.contains("impeccable ignores add-rule"));
        // Second button was removed in after.html -> must render no-matching-region instead of stale coords.
        assert!(html.contains("No matching region captured"));

        // Verify saved .impeccable/config.json ignoreRules actually suppresses matching findings.
        std::fs::create_dir_all(dir.join(".impeccable")).unwrap();
        std::fs::write(
            dir.join(".impeccable").join("config.json"),
            r#"{"detector":{"ignoreRules":["low-contrast","small-tap-target","undersized-text"]}}"#,
        )
        .unwrap();
        let (mut io2, cap2) = Io::captured("", dir.clone(), env);
        let code2 = run(
            &[
                "before.html".into(),
                "--out".into(),
                dir.join("ignored.html").display().to_string(),
                "--json".into(),
            ],
            &mut io2,
        );
        assert_eq!(code2, 0, "stderr: {}", String::from_utf8_lossy(&cap2.stderr.borrow()));
        let val2: Value = serde_json::from_str(&String::from_utf8_lossy(&cap2.stdout.borrow())).unwrap();
        assert_eq!(val2["defects"].as_u64().unwrap(), 0, "saved ignores should suppress all findings: {val2}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
