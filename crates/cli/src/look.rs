//! `impeccable look <page or url> [--out <dir>] [--diff <prev-digest.json>] [--json] [--no-dark]`:
//! one batched look at a page across desktop light (1440x900), phone (390x844),
//! and desktop dark (1440x900) stitched into a single labelled contact sheet PNG
//! plus a compact deterministic DOM geometry digest (overflow, WCAG AA contrast,
//! tap targets < 44px, clipped text, and page errors).

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use impeccable_browser::acquire::{file_url, launch, settle};
use impeccable_browser::cdp::{Browser, Viewport};
use impeccable_common::Io;
use impeccable_comp::png_io;
use impeccable_comp::raster::{self, Image};
use serde_json::{json, Value};

const USAGE: &str = "Usage: impeccable look <page or url> [--out <dir>] [--diff <prev-digest.json>] [--json] [--no-dark]\n";
const NAV_TIMEOUT: Duration = Duration::from_secs(30);

const DESKTOP_VP: Viewport = Viewport { width: 1440, height: 900 };
const PHONE_VP: Viewport = Viewport { width: 390, height: 844 };

#[derive(Debug, Clone, PartialEq)]
pub struct ContrastFail {
    pub selector: String,
    pub ratio: f64,
    pub required: f64,
    pub fg: String,
    pub bg: String,
    pub sample: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmallTarget {
    pub selector: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClippedText {
    pub selector: String,
    pub overflow_x: u32,
    pub overflow_y: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PanelDigest {
    pub id: String,
    pub viewport: String,
    pub scheme: String,
    pub overflow_px: u32,
    pub contrast_fails: Vec<ContrastFail>,
    pub small_targets: Vec<SmallTarget>,
    pub clipped_text: Vec<ClippedText>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DigestSummary {
    pub overflow_panels: usize,
    pub max_overflow_px: u32,
    pub contrast_fails: usize,
    pub small_targets: usize,
    pub clipped_text: usize,
    pub errors: usize,
    pub clean: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DigestDiff {
    pub verdict: String,
    pub max_overflow_delta: i64,
    pub contrast_fails_delta: i64,
    pub small_targets_delta: i64,
    pub clipped_text_delta: i64,
    pub errors_delta: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LookDigest {
    pub target: String,
    pub sheet: String,
    pub digest: String,
    pub summary: DigestSummary,
    pub panels: Vec<PanelDigest>,
    pub diff: Option<DigestDiff>,
}

impl DigestSummary {
    fn to_json(&self) -> Value {
        json!({
            "overflowPanels": self.overflow_panels,
            "maxOverflowPx": self.max_overflow_px,
            "contrastFails": self.contrast_fails,
            "smallTargets": self.small_targets,
            "clippedText": self.clipped_text,
            "errors": self.errors,
            "clean": self.clean,
        })
    }

    fn from_digest_json(v: &Value) -> Result<Self, String> {
        let s = v.get("summary").ok_or("missing summary field")?;
        let u = |k: &str| s.get(k).and_then(Value::as_u64).ok_or_else(|| format!("missing summary.{k}"));
        Ok(Self {
            overflow_panels: u("overflowPanels")? as usize,
            max_overflow_px: u("maxOverflowPx")? as u32,
            contrast_fails: u("contrastFails")? as usize,
            small_targets: u("smallTargets")? as usize,
            clipped_text: u("clippedText")? as usize,
            errors: u("errors")? as usize,
            clean: s.get("clean").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

impl LookDigest {
    pub fn to_json(&self) -> Value {
        let panels: Vec<Value> = self
            .panels
            .iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "viewport": p.viewport,
                    "scheme": p.scheme,
                    "overflowPx": p.overflow_px,
                    "contrastFails": p.contrast_fails.iter().map(|c| json!({
                        "selector": c.selector,
                        "ratio": c.ratio,
                        "required": c.required,
                        "fg": c.fg,
                        "bg": c.bg,
                        "sample": c.sample,
                    })).collect::<Vec<_>>(),
                    "smallTargets": p.small_targets.iter().map(|t| json!({
                        "selector": t.selector,
                        "width": t.width,
                        "height": t.height,
                    })).collect::<Vec<_>>(),
                    "clippedText": p.clipped_text.iter().map(|c| json!({
                        "selector": c.selector,
                        "overflowX": c.overflow_x,
                        "overflowY": c.overflow_y,
                    })).collect::<Vec<_>>(),
                    "errors": p.errors,
                })
            })
            .collect();

        let mut obj = json!({
            "target": self.target,
            "sheet": self.sheet,
            "digest": self.digest,
            "summary": self.summary.to_json(),
            "panels": panels,
        });
        if let Some(ref d) = self.diff {
            obj["diff"] = json!({
                "verdict": d.verdict,
                "maxOverflowDelta": d.max_overflow_delta,
                "contrastFailsDelta": d.contrast_fails_delta,
                "smallTargetsDelta": d.small_targets_delta,
                "clippedTextDelta": d.clipped_text_delta,
                "errorsDelta": d.errors_delta,
            });
        }
        obj
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Args {
    page: String,
    out: Option<String>,
    diff: Option<String>,
    json: bool,
    no_dark: bool,
}

fn parse_args(rest: &[String]) -> Result<Option<Args>, String> {
    let mut page: Option<String> = None;
    let mut out: Option<String> = None;
    let mut diff: Option<String> = None;
    let mut json = false;
    let mut no_dark = false;
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--help" | "-h" => return Ok(None),
            "--json" => json = true,
            "--no-dark" => no_dark = true,
            "--out" => match it.next() {
                Some(dir) if !dir.trim().is_empty() && !dir.starts_with("--") => out = Some(dir.clone()),
                _ => return Err(format!("--out expects a directory path\n{USAGE}")),
            },
            "--diff" => match it.next() {
                Some(path) if !path.trim().is_empty() && !path.starts_with("--") => diff = Some(path.clone()),
                _ => return Err(format!("--diff expects a prior look-digest.json path\n{USAGE}")),
            },
            v if !v.starts_with("--") && page.is_none() => page = Some(v.to_string()),
            v => return Err(format!("Unknown argument: {v}\n{USAGE}")),
        }
    }
    let Some(page) = page else {
        return Err(USAGE.to_string());
    };
    Ok(Some(Args { page, out, diff, json, no_dark }))
}

/// Pure, zero-mutation DOM geometry & WCAG AA contrast probe run in each viewport.
const GEOMETRY_PROBE_JS: &str = r#"(() => {
  const sel = (el) => {
    if (!el || !el.tagName) return 'unknown';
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
    return [
      fg[0] * a + bg[0] * (1 - a),
      fg[1] * a + bg[1] * (1 - a),
      fg[2] * a + bg[2] * (1 - a),
      1,
    ];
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
    const f = (v) => {
      const c = v / 255;
      return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
    };
    return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
  };
  const ratio = (c1, c2) => {
    const l1 = lum(c1), l2 = lum(c2);
    return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
  };
  const hex = ([r, g, b]) => '#' + [r, g, b].map((v) => Math.round(Math.max(0, Math.min(255, v))).toString(16).padStart(2, '0')).join('');
  const visible = (el, st, r) => {
    if (!r || r.width < 1 || r.height < 1) return false;
    if (st.display === 'none' || st.visibility === 'hidden' || Number(st.opacity) < 0.05) return false;
    return true;
  };

  const overflowPx = Math.max(0, Math.round(document.documentElement.scrollWidth - document.documentElement.clientWidth));
  const contrastFails = [];
  const smallTargets = [];
  const clippedText = [];
  const interactiveTags = new Set(['A', 'BUTTON', 'INPUT', 'SELECT', 'TEXTAREA', 'SUMMARY']);

  const all = document.querySelectorAll('body *');
  const limit = Math.min(all.length, 1500);
  for (let i = 0; i < limit; i++) {
    const el = all[i];
    const st = getComputedStyle(el);
    const rect = el.getBoundingClientRect();
    if (!visible(el, st, rect)) continue;

    let directText = '';
    for (const n of el.childNodes) {
      if (n.nodeType === 3 && n.nodeValue && n.nodeValue.trim()) {
        directText += n.nodeValue.trim() + ' ';
      }
    }
    directText = directText.trim();
    if (directText.length > 0 && st.backgroundImage === 'none') {
      const fgRaw = parseRgba(st.color);
      if (fgRaw && fgRaw[3] > 0.05) {
        const bg = effectiveBg(el);
        const fg = over(fgRaw, bg);
        const cr = ratio(fg, bg);
        const fontSize = parseFloat(st.fontSize) || 16;
        const weight = parseInt(st.fontWeight, 10) || 400;
        const isLarge = fontSize >= 24 || (fontSize >= 18.66 && weight >= 700);
        const req = isLarge ? 3.0 : 4.5;
        if (cr + 0.02 < req) {
          contrastFails.push({
            selector: sel(el),
            ratio: Math.round(cr * 100) / 100,
            required: req,
            fg: hex(fg),
            bg: hex(bg),
            sample: directText.slice(0, 36),
          });
        }
      }
      if ((st.overflowX === 'hidden' || st.overflowX === 'clip') && el.scrollWidth > el.clientWidth + 2 && el.clientWidth > 0) {
        clippedText.push({
          selector: sel(el),
          overflowX: Math.round(el.scrollWidth - el.clientWidth),
          overflowY: Math.max(0, Math.round(el.scrollHeight - el.clientHeight)),
        });
      } else if ((st.overflowY === 'hidden' || st.overflowY === 'clip') && el.scrollHeight > el.clientHeight + 2 && el.clientHeight > 0) {
        clippedText.push({
          selector: sel(el),
          overflowX: Math.max(0, Math.round(el.scrollWidth - el.clientWidth)),
          overflowY: Math.round(el.scrollHeight - el.clientHeight),
        });
      }
    }

    const role = el.getAttribute('role') || '';
    const isInteractive = interactiveTags.has(el.tagName) || role === 'button' || role === 'tab' || role === 'link';
    if (isInteractive && (el.tagName !== 'INPUT' || el.type !== 'hidden')) {
      if (rect.width < 43.5 || rect.height < 43.5) {
        const isInlineProseLink = el.tagName === 'A' && st.display === 'inline' && el.closest('p, li');
        if (!isInlineProseLink) {
          smallTargets.push({
            selector: sel(el),
            width: Math.round(rect.width),
            height: Math.round(rect.height),
          });
        }
      }
    }
  }

  contrastFails.sort((a, b) => a.ratio - b.ratio);
  smallTargets.sort((a, b) => (a.width * a.height) - (b.width * b.height));
  clippedText.sort((a, b) => (b.overflowX + b.overflowY) - (a.overflowX + a.overflowY));

  return {
    overflowPx,
    contrastFails: contrastFails.slice(0, 6),
    smallTargets: smallTargets.slice(0, 6),
    clippedText: clippedText.slice(0, 6),
  };
})()"#;

fn capture_panel(
    browser: &mut Browser,
    url: &str,
    id: &str,
    vp: Viewport,
    scheme: &str,
) -> Result<(Image, PanelDigest), String> {
    let mut page = browser.new_page().map_err(|e| e.message)?;
    let res = (|| {
        page.set_viewport(vp).map_err(|e| e.message)?;
        page.set_emulated_media(&[("prefers-color-scheme", scheme)])
            .map_err(|e| e.message)?;
        page.goto(url, "load", NAV_TIMEOUT).map_err(|e| e.message)?;
        settle(&mut page);
        let _ = page.evaluate("window.scrollTo({ left: 0, top: 0, behavior: 'instant' })");

        let probe_val = page
            .evaluate_value(GEOMETRY_PROBE_JS)
            .map_err(|e| e.message)?;
        let raw_errors: Vec<String> = page
            .page_errors()
            .into_iter()
            .take(6)
            .map(|e| e.message)
            .collect();

        let data = page.screenshot_viewport().map_err(|e| e.message)?;
        let png = base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|e| e.to_string())?;
        let image = png_io::decode_png(&png)?.image;

        let digest = parse_probe(id, vp, scheme, &probe_val, raw_errors);
        Ok((image, digest))
    })();
    page.close();
    res
}

fn str_field(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn parse_probe(
    id: &str,
    vp: Viewport,
    scheme: &str,
    val: &Value,
    errors: Vec<String>,
) -> PanelDigest {
    let overflow_px = val.get("overflowPx").and_then(Value::as_u64).unwrap_or(0) as u32;
    let contrast_fails = val
        .get("contrastFails")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|c| ContrastFail {
                    selector: str_field(c, "selector"),
                    ratio: c.get("ratio").and_then(Value::as_f64).unwrap_or(0.0),
                    required: c.get("required").and_then(Value::as_f64).unwrap_or(4.5),
                    fg: str_field(c, "fg"),
                    bg: str_field(c, "bg"),
                    sample: str_field(c, "sample"),
                })
                .collect()
        })
        .unwrap_or_default();
    let small_targets = val
        .get("smallTargets")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|t| SmallTarget {
                    selector: str_field(t, "selector"),
                    width: t.get("width").and_then(Value::as_u64).unwrap_or(0) as u32,
                    height: t.get("height").and_then(Value::as_u64).unwrap_or(0) as u32,
                })
                .collect()
        })
        .unwrap_or_default();
    let clipped_text = val
        .get("clippedText")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|c| ClippedText {
                    selector: str_field(c, "selector"),
                    overflow_x: c.get("overflowX").and_then(Value::as_u64).unwrap_or(0) as u32,
                    overflow_y: c.get("overflowY").and_then(Value::as_u64).unwrap_or(0) as u32,
                })
                .collect()
        })
        .unwrap_or_default();

    PanelDigest {
        id: id.to_string(),
        viewport: format!("{}x{}", vp.width, vp.height),
        scheme: scheme.to_string(),
        overflow_px,
        contrast_fails,
        small_targets,
        clipped_text,
        errors,
    }
}

pub fn summarize(panels: &[PanelDigest]) -> DigestSummary {
    let overflow_panels = panels.iter().filter(|p| p.overflow_px > 0).count();
    let max_overflow_px = panels.iter().map(|p| p.overflow_px).max().unwrap_or(0);
    let contrast_fails: usize = panels.iter().map(|p| p.contrast_fails.len()).sum();
    let small_targets: usize = panels.iter().map(|p| p.small_targets.len()).sum();
    let clipped_text: usize = panels.iter().map(|p| p.clipped_text.len()).sum();
    let errors: usize = panels.iter().map(|p| p.errors.len()).sum();
    let clean = max_overflow_px == 0
        && contrast_fails == 0
        && small_targets == 0
        && clipped_text == 0
        && errors == 0;
    DigestSummary {
        overflow_panels,
        max_overflow_px,
        contrast_fails,
        small_targets,
        clipped_text,
        errors,
        clean,
    }
}

pub fn compute_diff(prev: &DigestSummary, curr: &DigestSummary) -> DigestDiff {
    let max_overflow_delta = curr.max_overflow_px as i64 - prev.max_overflow_px as i64;
    let contrast_fails_delta = curr.contrast_fails as i64 - prev.contrast_fails as i64;
    let small_targets_delta = curr.small_targets as i64 - prev.small_targets as i64;
    let clipped_text_delta = curr.clipped_text as i64 - prev.clipped_text as i64;
    let errors_delta = curr.errors as i64 - prev.errors as i64;

    let deltas = [
        max_overflow_delta,
        contrast_fails_delta,
        small_targets_delta,
        clipped_text_delta,
        errors_delta,
    ];
    let any_worse = deltas.iter().any(|&d| d > 0);
    let any_better = deltas.iter().any(|&d| d < 0);
    let verdict = match (any_better, any_worse) {
        (true, false) => "improved",
        (false, true) => "regressed",
        (true, true) => "mixed",
        (false, false) => "unchanged",
    }
    .to_string();

    DigestDiff {
        verdict,
        max_overflow_delta,
        contrast_fails_delta,
        small_targets_delta,
        clipped_text_delta,
        errors_delta,
    }
}

/// Stitch Desktop Light, Phone Light, and optional Desktop Dark into a single
/// proportional multi-aspect PNG contact sheet (preserving every viewport's
/// true aspect ratio, plus a crisp summary tile when dark mode is present).
pub fn compose_look_sheet(
    desktop_light: &Image,
    phone_light: &Image,
    desktop_dark: Option<&Image>,
    summary: &DigestSummary,
) -> Image {
    let pad = 16usize;
    let gutter = 16usize;
    let header_h = 34usize;
    let row_h = 600usize;

    let dl_w = ((desktop_light.width as f64 / desktop_light.height.max(1) as f64) * row_h as f64)
        .round()
        .clamp(320.0, 960.0) as usize;
    let dl_scaled = raster::resize(desktop_light, dl_w as f64, row_h as f64);

    let ph_w = ((phone_light.width as f64 / phone_light.height.max(1) as f64) * row_h as f64)
        .round()
        .clamp(220.0, 360.0) as usize;
    let ph_scaled = raster::resize(phone_light, ph_w as f64, row_h as f64);

    let total_w = pad * 2 + dl_w + gutter + ph_w;
    let rows = if desktop_dark.is_some() { 2 } else { 1 };
    let total_h = pad * 2 + rows * (header_h + row_h) + (rows - 1) * gutter;

    let mut sheet = raster::create_image(total_w, total_h, [236, 238, 242, 255]);
    let header_bg = [20.0, 22.0, 27.0, 255.0];
    let border_col = [184.0, 188.0, 198.0, 255.0];
    let title_fg = [245.0, 247.0, 250.0, 255.0];

    let draw_tile = |sheet: &mut Image, x: usize, y: usize, w: usize, h: usize, label: &str, tile: &Image| {
        raster::fill_rect(sheet, x as f64, y as f64, w as f64, (header_h + h) as f64, [255.0, 255.0, 255.0, 255.0]);
        raster::fill_rect(sheet, x as f64, y as f64, w as f64, header_h as f64, header_bg);
        raster::draw_text(sheet, label, x as f64 + 10.0, y as f64 + 10.0, title_fg, 2.0);
        raster::blit(sheet, tile, x as f64, (y + header_h) as f64);
        raster::stroke_rect(sheet, x as f64, y as f64, w as f64, (header_h + h) as f64, border_col, 1.0);
    };

    draw_tile(&mut sheet, pad, pad, dl_w, row_h, "DESKTOP 1440X900 LIGHT", &dl_scaled);
    draw_tile(&mut sheet, pad + dl_w + gutter, pad, ph_w, row_h, "PHONE 390X844", &ph_scaled);

    if let Some(dark) = desktop_dark {
        let y2 = pad + header_h + row_h + gutter;
        let dd_scaled = raster::resize(dark, dl_w as f64, row_h as f64);
        draw_tile(&mut sheet, pad, y2, dl_w, row_h, "DESKTOP 1440X900 DARK", &dd_scaled);

        let sx = pad + dl_w + gutter;
        raster::fill_rect(&mut sheet, sx as f64, y2 as f64, ph_w as f64, (header_h + row_h) as f64, [24.0, 25.0, 30.0, 255.0]);
        raster::fill_rect(&mut sheet, sx as f64, y2 as f64, ph_w as f64, header_h as f64, [255.0, 186.0, 0.0, 255.0]);
        raster::draw_text(&mut sheet, "GEOMETRY DIGEST", sx as f64 + 10.0, y2 as f64 + 10.0, [11.0, 9.0, 3.0, 255.0], 2.0);

        let status = if summary.clean { "STATUS: CLEAN" } else { "STATUS: ISSUES" };
        let status_col = if summary.clean { [120.0, 230.0, 155.0, 255.0] } else { [255.0, 196.0, 64.0, 255.0] };
        let lines = [
            (status.to_string(), status_col),
            (format!("OVERFLOW: {}PX", summary.max_overflow_px), title_fg),
            (format!("CONTRAST: {}", summary.contrast_fails), title_fg),
            (format!("SMALL TAP: {}", summary.small_targets), title_fg),
            (format!("CLIPPED: {}", summary.clipped_text), title_fg),
            (format!("ERRORS: {}", summary.errors), title_fg),
        ];
        for (i, (line, col)) in lines.iter().enumerate() {
            raster::draw_text(
                &mut sheet,
                line,
                sx as f64 + 14.0,
                (y2 + header_h + 28 + i * 38) as f64,
                *col,
                2.0,
            );
        }
        raster::stroke_rect(&mut sheet, sx as f64, y2 as f64, ph_w as f64, (header_h + row_h) as f64, border_col, 1.0);
    }

    sheet
}

fn shown(path: &Path, cwd: &Path) -> String {
    path.strip_prefix(cwd).unwrap_or(path).display().to_string()
}

fn fmt_delta(v: i64, suffix: &str) -> String {
    if v > 0 {
        format!("+{v}{suffix}")
    } else {
        format!("{v}{suffix}")
    }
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

    let url = if args.page.contains("://") {
        args.page.clone()
    } else {
        match io.cwd.join(&args.page).canonicalize() {
            Ok(p) => file_url(&p),
            Err(_) => {
                io.err(&format!("No page at {}\n", args.page));
                return 2;
            }
        }
    };

    let prev_summary = if let Some(ref diff_path) = args.diff {
        let full = io.cwd.join(diff_path);
        match std::fs::read_to_string(&full)
            .map_err(|e| e.to_string())
            .and_then(|s| serde_json::from_str::<Value>(&s).map_err(|e| e.to_string()))
            .and_then(|v| DigestSummary::from_digest_json(&v))
        {
            Ok(prev) => Some(prev),
            Err(e) => {
                io.err(&format!("Could not read --diff file {}: {e}\n", diff_path));
                return 2;
            }
        }
    } else {
        None
    };

    let dir: PathBuf = match &args.out {
        Some(o) => io.cwd.join(o),
        None => {
            let d = io.cwd.join(".impeccable").join("look");
            impeccable_common::git::ensure_dir_ignored(&d.to_string_lossy(), &["*"]);
            d
        }
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        io.err(&format!("Could not create {}: {e}\n", dir.display()));
        return 1;
    }

    let mut browser = match launch(&io.env) {
        Ok(b) => b,
        Err(e) => {
            io.err(&format!("look needs Chrome or Chromium and found none: {e}\n"));
            return 1;
        }
    };

    let result = (|| -> Result<(Image, Vec<PanelDigest>), String> {
        let (dl_img, dl_dig) = capture_panel(&mut browser, &url, "desktop-light", DESKTOP_VP, "light")?;
        let (ph_img, ph_dig) = capture_panel(&mut browser, &url, "phone-light", PHONE_VP, "light")?;
        let mut panels = vec![dl_dig, ph_dig];
        let dark_img = if !args.no_dark {
            let (dd_img, dd_dig) = capture_panel(&mut browser, &url, "desktop-dark", DESKTOP_VP, "dark")?;
            panels.push(dd_dig);
            Some(dd_img)
        } else {
            None
        };
        let summary = summarize(&panels);
        let sheet = compose_look_sheet(&dl_img, &ph_img, dark_img.as_ref(), &summary);
        Ok((sheet, panels))
    })();
    browser.close();

    let (sheet_img, panels) = match result {
        Ok(v) => v,
        Err(e) => {
            io.err(&format!("look failed to capture {}: {e}\n", args.page));
            return 1;
        }
    };

    let sheet_path = dir.join("look-sheet.png");
    let digest_path = dir.join("look-digest.json");

    if let Err(e) = png_io::encode_png(&sheet_img, &[])
        .and_then(|bytes| std::fs::write(&sheet_path, bytes).map_err(|e| e.to_string()))
    {
        io.err(&format!("Could not write {}: {e}\n", sheet_path.display()));
        return 1;
    }

    let summary = summarize(&panels);
    let diff = prev_summary.as_ref().map(|prev| compute_diff(prev, &summary));
    let digest = LookDigest {
        target: args.page.clone(),
        sheet: shown(&sheet_path, &io.cwd),
        digest: shown(&digest_path, &io.cwd),
        summary,
        panels,
        diff,
    };

    let digest_json = match serde_json::to_string_pretty(&digest.to_json()) {
        Ok(s) => s,
        Err(e) => {
            io.err(&format!("Could not serialize digest: {e}\n"));
            return 1;
        }
    };
    if let Err(e) = std::fs::write(&digest_path, format!("{digest_json}\n")) {
        io.err(&format!("Could not write {}: {e}\n", digest_path.display()));
        return 1;
    }

    if args.json {
        io.out(&format!("{digest_json}\n"));
    } else {
        io.out(&format!("sheet: {}\n", digest.sheet));
        io.out(&format!("digest: {}\n", digest.digest));
        for p in &digest.panels {
            io.out(&format!(
                "{} ({}): overflow={}px contrast={} targets<44={} clipped={} errors={}\n",
                p.id,
                p.viewport,
                p.overflow_px,
                p.contrast_fails.len(),
                p.small_targets.len(),
                p.clipped_text.len(),
                p.errors.len()
            ));
        }
        if let Some(ref d) = digest.diff {
            io.out(&format!(
                "diff: {} (overflow {}, contrast {}, targets {}, clipped {}, errors {})\n",
                d.verdict,
                fmt_delta(d.max_overflow_delta, "px"),
                fmt_delta(d.contrast_fails_delta, ""),
                fmt_delta(d.small_targets_delta, ""),
                fmt_delta(d.clipped_text_delta, ""),
                fmt_delta(d.errors_delta, "")
            ));
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_panel(id: &str, overflow_px: u32, contrast: usize, targets: usize, clipped: usize, errors: usize) -> PanelDigest {
        PanelDigest {
            id: id.into(),
            viewport: "1440x900".into(),
            scheme: "light".into(),
            overflow_px,
            contrast_fails: (0..contrast)
                .map(|i| ContrastFail {
                    selector: format!("#c{i}"),
                    ratio: 2.1,
                    required: 4.5,
                    fg: "#999999".into(),
                    bg: "#ffffff".into(),
                    sample: "low contrast".into(),
                })
                .collect(),
            small_targets: (0..targets)
                .map(|i| SmallTarget {
                    selector: format!("#b{i}"),
                    width: 28,
                    height: 24,
                })
                .collect(),
            clipped_text: (0..clipped)
                .map(|i| ClippedText {
                    selector: format!("#t{i}"),
                    overflow_x: 42,
                    overflow_y: 0,
                })
                .collect(),
            errors: (0..errors).map(|i| format!("err {i}")).collect(),
        }
    }

    #[test]
    fn parse_args_handles_flags_and_errors() {
        assert_eq!(parse_args(&["--help".into()]).unwrap(), None);
        let parsed = parse_args(&[
            "index.html".into(),
            "--out".into(),
            "tmp/look".into(),
            "--diff".into(),
            "prev.json".into(),
            "--json".into(),
            "--no-dark".into(),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(parsed.page, "index.html");
        assert_eq!(parsed.out.as_deref(), Some("tmp/look"));
        assert_eq!(parsed.diff.as_deref(), Some("prev.json"));
        assert!(parsed.json);
        assert!(parsed.no_dark);

        assert!(parse_args(&[]).is_err());
        assert!(parse_args(&["index.html".into(), "--bogus".into()]).is_err());
        assert!(parse_args(&["index.html".into(), "--out".into()]).is_err());
        assert!(parse_args(&["index.html".into(), "--diff".into()]).is_err());
    }

    #[test]
    fn summarize_and_diff_classify_verdicts() {
        let before = summarize(&[
            sample_panel("desktop-light", 0, 2, 1, 0, 0),
            sample_panel("phone-light", 64, 1, 2, 1, 0),
        ]);
        assert!(!before.clean);
        assert_eq!(before.overflow_panels, 1);
        assert_eq!(before.max_overflow_px, 64);
        assert_eq!(before.contrast_fails, 3);
        assert_eq!(before.small_targets, 3);
        assert_eq!(before.clipped_text, 1);

        let after_clean = summarize(&[
            sample_panel("desktop-light", 0, 0, 0, 0, 0),
            sample_panel("phone-light", 0, 0, 0, 0, 0),
        ]);
        assert!(after_clean.clean);
        let imp = compute_diff(&before, &after_clean);
        assert_eq!(imp.verdict, "improved");
        assert_eq!(imp.max_overflow_delta, -64);
        assert_eq!(imp.contrast_fails_delta, -3);
        assert_eq!(imp.small_targets_delta, -3);

        let reg = compute_diff(&after_clean, &before);
        assert_eq!(reg.verdict, "regressed");
        assert_eq!(reg.max_overflow_delta, 64);

        let same = compute_diff(&after_clean, &after_clean);
        assert_eq!(same.verdict, "unchanged");

        let mixed_state = summarize(&[sample_panel("phone-light", 0, 5, 0, 0, 0)]);
        let mix = compute_diff(&before, &mixed_state);
        assert_eq!(mix.verdict, "mixed");
    }

    #[test]
    fn compose_look_sheet_preserves_multi_aspect_layout() {
        let dl = raster::create_image(1440, 900, [245, 245, 245, 255]);
        let ph = raster::create_image(390, 844, [240, 242, 246, 255]);
        let dd = raster::create_image(1440, 900, [18, 20, 24, 255]);
        let summary = summarize(&[sample_panel("desktop-light", 0, 0, 0, 0, 0)]);

        let sheet_with_dark = compose_look_sheet(&dl, &ph, Some(&dd), &summary);
        assert_eq!(sheet_with_dark.width, 1285);
        assert_eq!(sheet_with_dark.height, 1316);

        let sheet_no_dark = compose_look_sheet(&dl, &ph, None, &summary);
        assert_eq!(sheet_no_dark.width, 1285);
        assert_eq!(sheet_no_dark.height, 666);

        let encoded = png_io::encode_png(&sheet_with_dark, &[]).unwrap();
        let decoded = png_io::decode_png(&encoded).unwrap();
        assert_eq!(decoded.image.width, sheet_with_dark.width);
        assert_eq!(decoded.image.height, sheet_with_dark.height);
    }

    #[test]
    fn real_browser_look_catches_defects_and_verifies_diff() {
        let env: std::collections::HashMap<String, String> = std::env::vars().collect();
        if impeccable_browser::discovery::find_browser(&env).is_err() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("impeccable-look-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let broken_html = r#"<!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"><style>
          body { margin: 0; background: #ffffff; color: #111111; font-family: sans-serif; }
          @media (prefers-color-scheme: dark) { body { background: #121212; color: #eeeeee; } }
          #bad-contrast { color: #cccccc; background: #ffffff; font-size: 14px; }
          #tiny-btn { width: 24px; height: 22px; padding: 0; font-size: 10px; }
          #wide-ribbon { width: 520px; height: 24px; background: #222; color: #fff; }
        </style></head><body>
          <h1>Broken Page</h1>
          <p id="bad-contrast">Hard to read low contrast subtitle text</p>
          <button id="tiny-btn">Go</button>
          <div id="wide-ribbon">Overflowing ribbon on 390px phone viewport</div>
        </body></html>"#;

        let clean_html = r#"<!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"><style>
          body { margin: 0; padding: 16px; background: #ffffff; color: #111111; font-family: sans-serif; }
          @media (prefers-color-scheme: dark) { body { background: #121212; color: #f3f3f3; } #good-btn { background: #f3f3f3; color: #121212; } }
          #good-copy { font-size: 16px; }
          #good-btn { min-width: 48px; min-height: 44px; padding: 10px 16px; background: #111111; color: #ffffff; border: 0; }
        </style></head><body>
          <h1>Clean Page</h1>
          <p id="good-copy">High contrast readable paragraph text.</p>
          <button id="good-btn">Continue</button>
        </body></html>"#;

        std::fs::write(dir.join("broken.html"), broken_html).unwrap();
        std::fs::write(dir.join("clean.html"), clean_html).unwrap();

        let out_before = dir.join("out-before");
        let (mut io, cap) = Io::captured("", dir.clone(), env.clone());
        let code = run(
            &[
                "broken.html".into(),
                "--out".into(),
                out_before.display().to_string(),
                "--json".into(),
            ],
            &mut io,
        );
        let stderr_str = String::from_utf8_lossy(&cap.stderr.borrow()).into_owned();
        assert_eq!(code, 0, "stderr: {stderr_str}");
        let stdout_str = String::from_utf8_lossy(&cap.stdout.borrow()).into_owned();
        let before_val: Value = serde_json::from_str(&stdout_str).unwrap();
        let before_sum = DigestSummary::from_digest_json(&before_val).unwrap();
        assert!(!before_sum.clean);
        assert!(before_sum.max_overflow_px >= 100, "expected phone overflow, got {before_sum:?}");
        assert!(before_sum.contrast_fails >= 1, "expected contrast fail, got {before_val}");
        assert!(before_sum.small_targets >= 1, "expected small target, got {before_val}");
        assert!(out_before.join("look-sheet.png").exists());

        let out_after = dir.join("out-after");
        let (mut io2, cap2) = Io::captured("", dir.clone(), env);
        let code2 = run(
            &[
                "clean.html".into(),
                "--out".into(),
                out_after.display().to_string(),
                "--diff".into(),
                out_before.join("look-digest.json").display().to_string(),
                "--json".into(),
            ],
            &mut io2,
        );
        let stderr2 = String::from_utf8_lossy(&cap2.stderr.borrow()).into_owned();
        assert_eq!(code2, 0, "stderr: {stderr2}");
        let stdout2 = String::from_utf8_lossy(&cap2.stdout.borrow()).into_owned();
        let after_val: Value = serde_json::from_str(&stdout2).unwrap();
        let after_sum = DigestSummary::from_digest_json(&after_val).unwrap();
        assert!(after_sum.clean, "expected clean after page, got {after_val}");
        assert_eq!(after_val["diff"]["verdict"], "improved");
        assert!(after_val["diff"]["maxOverflowDelta"].as_i64().unwrap() < 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
