//! `impeccable critique-sheet <page or url> [--after <page or url>] [--out <file-or-dir>] [--json]`:
//! generate a self-contained editorial HTML Visual Critique Sheet with numbered
//! severity pins, real 1:1 PNG defect crops, 6 deterministic pixel lenses
//! (Original, Squint, Notan, Weight, Colour-blind, Older eyes), actionable
//! jump-off buttons (Copy Fix Prompt, Open in Live, Ignore Rule), and an
//! optional Before / After Proof tab when `--after` is supplied.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use impeccable_browser::acquire::{file_url, launch, settle};
use impeccable_browser::cdp::{Browser, Viewport};
use impeccable_common::Io;
use impeccable_comp::png_io;
use impeccable_comp::raster::{self, Image};
use impeccable_comp::views;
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
    pub title: String,
    pub selector: String,
    pub evidence: String,
    pub diagnosis: String,
    pub fix_prompt: String,
    pub rect: [f64; 4], // x, y, w, h in desktop viewport CSS px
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

/// Deterministic DOM defect collector with exact viewport bounding boxes.
const DEFECT_PROBE_JS: &str = r#"(() => {
  const sel = (el) => {
    if (!el || !el.tagName) return 'body';
    const tag = el.tagName.toLowerCase();
    if (el.id) return '#' + el.id;
    const cls = typeof el.className === 'string'
      ? el.className.trim().split(/\s+/).filter(Boolean).slice(0, 2).join('.')
      : '';
    return cls ? `${tag}.${cls}` : tag;
  };
  const parseRgba = (s) => {
    if (!s) return null;
    const m = s.match(/rgba?\(\s*([\d.]+)\s*[,\s]\s*([\d.]+)\s*[,\s]\s*([\d.]+)(?:\s*[,/]\s*([\d.]+))?\s*\)/i);
    if (!m) return null;
    return [Number(m[1]), Number(m[2]), Number(m[3]), m[4] === undefined ? 1 : Number(m[4])];
  };
  const over = (fg, bg) => {
    const a = fg[3];
    return [fg[0]*a + bg[0]*(1-a), fg[1]*a + bg[1]*(1-a), fg[2]*a + bg[2]*(1-a), 1];
  };
  const effectiveBg = (el) => {
    const chain = [];
    let cur = el;
    while (cur && cur.nodeType === 1) {
      const c = parseRgba(getComputedStyle(cur).backgroundColor);
      if (c && c[3] > 0.01) chain.push(c);
      if (c && c[3] >= 0.999) break;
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
  const visible = (st, r) => r && r.width >= 1 && r.height >= 1 && st.display !== 'none' && st.visibility !== 'hidden' && Number(st.opacity) >= 0.05;

  const defects = [];
  const seen = new Set();
  const push = (d) => {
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
    if (!visible(st, r) || r.bottom < 0 || r.top > window.innerHeight) continue;

    let directText = '';
    for (const n of el.childNodes) {
      if (n.nodeType === 3 && n.nodeValue && n.nodeValue.trim()) directText += n.nodeValue.trim() + ' ';
    }
    directText = directText.trim();
    const fontSize = parseFloat(st.fontSize) || 16;

    if (directText.length > 0 && st.backgroundImage === 'none') {
      const fgRaw = parseRgba(st.color);
      if (fgRaw && fgRaw[3] > 0.05) {
        const bg = effectiveBg(el);
        const fg = over(fgRaw, bg);
        const cr = ratio(fg, bg);
        const weight = parseInt(st.fontWeight, 10) || 400;
        const req = (fontSize >= 24 || (fontSize >= 18.66 && weight >= 700)) ? 3.0 : 4.5;
        if (cr + 0.02 < req) {
          const rounded = Math.round(cr * 100) / 100;
          push({
            severity: rounded < 3.0 ? 'P0' : 'P1',
            rule: 'low-contrast',
            title: `Low-contrast text on ${sel(el)}`,
            selector: sel(el),
            evidence: `Contrast ${rounded}:1 (needs ${req}:1) · ${hex(fg)} on ${hex(bg)}`,
            diagnosis: 'Foreground text falls below WCAG 2.2 AA contrast on its rendered background, hurting legibility in bright light and for low-vision readers.',
            rect: [r.x, r.y, r.width, r.height],
          });
        }
      }
      if (fontSize < 11.5) {
        push({
          severity: 'P2',
          rule: 'undersized-text',
          title: `Undersized text (${Math.round(fontSize)}px) on ${sel(el)}`,
          selector: sel(el),
          evidence: `font-size ${Math.round(fontSize * 10) / 10}px (floor >= 12px)`,
          diagnosis: 'Sub-12px copy forces squinting on standard displays and collapses under presbyopia or mobile scaling.',
          rect: [r.x, r.y, r.width, r.height],
        });
      }
      if ((st.overflowX === 'hidden' || st.overflowX === 'clip') && el.scrollWidth > el.clientWidth + 2 && el.clientWidth > 0) {
        const dx = Math.round(el.scrollWidth - el.clientWidth);
        push({
          severity: 'P1',
          rule: 'clipped-text',
          title: `Horizontally clipped content on ${sel(el)}`,
          selector: sel(el),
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
        push({
          severity: r.width < 32 || r.height < 32 ? 'P0' : 'P1',
          rule: 'small-tap-target',
          title: `Cramped interactive target on ${sel(el)}`,
          selector: sel(el),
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

fn capture_surface(
    browser: &mut Browser,
    url: &str,
) -> Result<(Image, f64, String, u32, Vec<Value>), String> {
    // 1. Desktop capture + defect probe.
    let mut page = browser.new_page().map_err(|e| e.message)?;
    let desktop_res: Result<(Image, f64, Value), String> = (|| {
        page.set_viewport(DESKTOP_VP).map_err(|e| e.message)?;
        page.goto(url, "load", NAV_TIMEOUT).map_err(|e| e.message)?;
        settle(&mut page);
        let _ = page.evaluate("window.scrollTo({ left: 0, top: 0, behavior: 'instant' })");
        let probe = page.evaluate_value(DEFECT_PROBE_JS).map_err(|e| e.message)?;
        let data = page.screenshot_viewport().map_err(|e| e.message)?;
        let png = base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|e| e.to_string())?;
        let image = png_io::decode_png(&png)?.image;
        let scale = image.width as f64 / DESKTOP_VP.width as f64;
        Ok((image, scale, probe))
    })();
    page.close();
    let (image, scale, probe) = desktop_res?;

    // 2. Phone overflow check (390x844).
    let mut phone = browser.new_page().map_err(|e| e.message)?;
    let phone_overflow = (|| -> Result<u32, String> {
        phone.set_viewport(PHONE_VP).map_err(|e| e.message)?;
        phone.goto(url, "load", NAV_TIMEOUT).map_err(|e| e.message)?;
        settle(&mut phone);
        let v = phone
            .evaluate_value("Math.max(0, Math.round(document.documentElement.scrollWidth - document.documentElement.clientWidth))")
            .map_err(|e| e.message)?;
        Ok(v.as_u64().unwrap_or(0) as u32)
    })();
    phone.close();
    let phone_overflow_px = phone_overflow.unwrap_or(0);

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

    if phone_overflow_px > 0 {
        defects.push(json!({
            "severity": "P1",
            "rule": "mobile-overflow",
            "title": "Horizontal overflow at 390px phone width",
            "selector": "body",
            "evidence": format!("Phone 390x844 overflow +{phone_overflow_px}px"),
            "diagnosis": "Fixed-width elements force horizontal scrolling on a 390px phone viewport.",
            "rect": [0.0, 0.0, DESKTOP_VP.width as f64, 160.0]
        }));
    }

    Ok((image, scale, title, phone_overflow_px, defects))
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
                let live_cmd = format!(
                    "impeccable live-generate --selector \"{}\" --action polish",
                    d.selector
                );
                let ignore_cmd = format!("impeccable ignore {}", d.rule);
                format!(
                    r#"<article class="card" id="finding-{id}" data-card="{id}">
  <div class="card-head">
    <span class="badge {sev_cls}">#{id} &middot; {sev}</span>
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
  <title>Visual Critique Sheet — {page_title}</title>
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
      <h1>Visual Critique Sheet &mdash; {page_title}</h1>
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

    let mut browser = match launch(&io.env) {
        Ok(b) => b,
        Err(e) => {
            io.err(&format!("critique-sheet needs Chrome or Chromium and found none: {e}\n"));
            return 1;
        }
    };

    let capture_res = (|| -> Result<_, String> {
        let (base_img, scale, title, _phone_ov, raw_defects) = capture_surface(&mut browser, &url)?;
        let after_data = if let Some(ref au) = after_url {
            Some(capture_surface(&mut browser, au)?)
        } else {
            None
        };
        Ok((base_img, scale, title, raw_defects, after_data))
    })();
    browser.close();

    let (base_img, scale, title, raw_defects, after_data) = match capture_res {
        Ok(v) => v,
        Err(e) => {
            io.err(&format!("critique-sheet failed: {e}\n"));
            return 1;
        }
    };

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
        let arr = d.get("rect").and_then(Value::as_array);
        let rect = [
            arr.and_then(|a| a.first()).and_then(Value::as_f64).unwrap_or(0.0),
            arr.and_then(|a| a.get(1)).and_then(Value::as_f64).unwrap_or(0.0),
            arr.and_then(|a| a.get(2)).and_then(Value::as_f64).unwrap_or(120.0),
            arr.and_then(|a| a.get(3)).and_then(Value::as_f64).unwrap_or(48.0),
        ];
        let crop = crop_image(
            &base_img,
            rect[0] * scale,
            rect[1] * scale,
            rect[2] * scale,
            rect[3] * scale,
            18,
        );
        let crop_b64 = match encode_data_url(&crop, 560) {
            Ok(s) => s,
            Err(e) => {
                io.err(&format!("Could not encode crop {}: {e}\n", idx + 1));
                return 1;
            }
        };
        let after_crop_b64 = if let Some((ref a_img, a_scale, _, _, _)) = after_data {
            let ac = crop_image(
                a_img,
                rect[0] * a_scale,
                rect[1] * a_scale,
                rect[2] * a_scale,
                rect[3] * a_scale,
                18,
            );
            encode_data_url(&ac, 560).ok()
        } else {
            None
        };
        let selector = str_val(d, "selector");
        let rule = str_val(d, "rule");
        let evidence = str_val(d, "evidence");
        let fix_prompt = format!(
            "Fix {rule} on {selector} in {}: {evidence}",
            args.page
        );
        defects.push(SheetDefect {
            id: idx + 1,
            severity: str_val(d, "severity"),
            rule,
            title: str_val(d, "title"),
            selector,
            evidence,
            diagnosis: str_val(d, "diagnosis"),
            fix_prompt,
            rect,
            crop_b64,
            after_crop_b64,
            after_evidence: after_data.as_ref().map(|(_, _, _, _, ad)| {
                if ad.is_empty() {
                    "Resolved (0 defects)".to_string()
                } else {
                    format!("{} remaining page defects", ad.len())
                }
            }),
        });
    }

    let after_count = after_data.as_ref().map(|(_, _, _, _, ad)| ad.len());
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
            title: "Low-contrast subtitle".into(),
            selector: "#sub".into(),
            evidence: "Contrast 2.3:1 (needs 4.5:1)".into(),
            diagnosis: "Subtitle fails WCAG AA.".into(),
            fix_prompt: "Fix low-contrast on #sub".into(),
            rect: [40.0, 120.0, 420.0, 44.0],
            crop_b64: url.clone(),
            after_crop_b64: Some(url),
            after_evidence: Some("Resolved (0 defects)".into()),
        }];
        let html = render_sheet_html("Kestrel", "before.html", &lenses, &defects, Some("after.html"), Some(0));
        assert!(html.contains("Colour-blind"));
        assert!(html.contains("Before / After Proof"));
        assert!(html.contains("Copy Fix Prompt"));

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
          #mini { width: 26px; height: 24px; font-size: 10px; padding: 0; }
        </style></head><body>
          <h1>Before Demo</h1>
          <p id="sub">Faint low-contrast subtitle</p>
          <button id="mini">OK</button>
        </body></html>"#;

        let after = r#"<!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"><title>After Demo</title><style>
          body { margin: 0; padding: 24px; background: #ffffff; color: #111111; font-family: sans-serif; }
          #sub { color: #333333; font-size: 16px; }
          #mini { min-width: 48px; min-height: 44px; font-size: 14px; padding: 10px 16px; background: #111; color: #fff; border: 0; }
        </style></head><body>
          <h1>After Demo</h1>
          <p id="sub">Crisp readable subtitle</p>
          <button id="mini">Continue</button>
        </body></html>"#;

        std::fs::write(dir.join("before.html"), before).unwrap();
        std::fs::write(dir.join("after.html"), after).unwrap();

        let out_path = dir.join("sheet.html");
        let (mut io, cap) = Io::captured("", dir.clone(), env);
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
        assert!(val["defects"].as_u64().unwrap() >= 2, "expected >=2 defects, got {val}");
        assert_eq!(val["afterDefects"].as_u64().unwrap(), 0);
        assert_eq!(val["lenses"].as_array().unwrap().len(), 6);

        let html = std::fs::read_to_string(&out_path).unwrap();
        assert!(html.contains("data:image/png;base64,"));
        assert!(html.contains("Before / After Crop Proof"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
