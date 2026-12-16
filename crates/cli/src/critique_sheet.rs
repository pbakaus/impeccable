//! `impeccable critique-sheet <snapshot.md | page | url> [--url <page or url>] [--after <page or url>] [--out <file or dir>] [--json]`
//!
//! Renders a self-contained offline Visual Critique Sheet in Impeccable's
//! "Paper and Instruments" (Kinpaku) design system:
//!
//! - **Snapshot-first (integrated with `/impeccable critique`):** parses the
//!   saved `.impeccable/critique/*.md` report in full (Nielsen's 10 heuristics
//!   table, `/40` score & 5-run trend, Design Specificity Verdict, Overall
//!   Impression, What's Working, Priority Issues, Persona Red Flags, Cognitive
//!   Load, Emotional Journey, Since Last Run, Minor Observations, Questions to
//!   Consider, and All Findings), then pairs it with real browser evidence.
//! - **Real detector engine:** runs `impeccable_browser::detect_url_evidence`
//!   at desktop (`1440x900`) and phone (`390x844`), honoring `.impeccable/ignores`,
//!   producing 1:1 PNG defect crops, clickable numbered pins, 6 pure-Rust
//!   perception lenses (`Original`, `Squint`, `Notan`, `Weight`, `Colour-blind`,
//!   `Older eyes`), copyable jump-offs, and optional `--after` before/after proof
//!   with Hold-Space flip.
//! - **Direct page/URL mode:** when invoked without a `.md` snapshot, runs the
//!   deterministic detector scan and marks the sheet clearly as deterministic
//!   evidence only.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use base64::Engine;
use impeccable_browser::acquire::{file_url, is_local_target, launch, launch_for_target};
use impeccable_browser::cdp::Browser;
use impeccable_browser::{detect_url_evidence, Evidence, EvidenceRequest};
use impeccable_common::Io;
use impeccable_comp::png_io;
use impeccable_comp::raster::{self, Image};
use impeccable_comp::views;
use impeccable_core::findings::Finding;
use impeccable_detect::config::{find_config_root, read_detection_config};
use impeccable_detect::engines::ScanOptions;
use serde_json::{json, Value};

use crate::critique_snapshot::{
    self, esc_html, render_block_md, render_inline_md, sanitize_display_url, CritiqueSnapshot,
    PriorityIssue,
};

const USAGE: &str = "Usage: impeccable critique-sheet <snapshot.md | page | url> [--url <page or url>] [--after <page or url>] [--out <file or dir>] [--json]\n";
const DESKTOP_W: u32 = 1440;
const DESKTOP_H: u32 = 900;
const PHONE_W: u32 = 390;
const PHONE_H: u32 = 844;
const MAX_STAGE_WIDTH: usize = 960;
const STAGE_JPEG_QUALITY: u8 = 84;
const MAX_CROP_WIDTH: usize = 520;
const MAX_DEFECTS_PER_VIEWPORT: usize = 36;

const ICON_DESKTOP: &str = r#"<svg class="cs-ico" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="2.5" y="3.5" width="19" height="13" rx="2"/><path d="M8.5 20.5h7M12 16.5v4"/></svg>"#;
const ICON_PHONE: &str = r#"<svg class="cs-ico" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="6.5" y="2.5" width="11" height="19" rx="2.5"/><path d="M11 18h2"/></svg>"#;

/// Vendored source-of-truth Kinpaku design tokens (`DESIGN.md` / `impeccable.style`).
const KINPAKU_TOKENS_CSS: &str = include_str!("../../../ui/component-review/vendor/kinpaku-tokens.css");

#[derive(Debug, Clone, PartialEq)]
pub struct SheetDefect {
    pub id: usize,
    pub severity: String, // "P0" | "P1" | "P2" | "P3"
    pub category: String, // "ai-tell" | "quality"
    pub rule: String,
    pub viewport: String, // "desktop" | "phone"
    pub title: String,
    pub selector: String,
    pub ignore_value: String,
    pub evidence: String,
    pub diagnosis: String,
    pub fix_prompt: String,
    pub rect: Option<[f64; 4]>, // x, y, w, h in full-page image coords
    pub crop_b64: Option<String>,
    pub after_crop_b64: Option<String>,
    pub after_resolved: Option<bool>,
    pub after_evidence: Option<String>,
}

#[derive(Debug, Clone)]
struct ViewportCapture {
    width: usize,
    height: usize,
    stage_original_b64: String,
    stage_squint_b64: String,
    stage_notan_b64: String,
    stage_weight_b64: String,
    stage_deuteranopia_b64: String,
    stage_older_eyes_b64: String,
    after_stage_b64: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Args {
    target: String,
    url: Option<String>,
    after: Option<String>,
    out: Option<String>,
    json: bool,
}

fn parse_args(rest: &[String]) -> Result<Option<Args>, String> {
    let mut target: Option<String> = None;
    let mut url: Option<String> = None;
    let mut after: Option<String> = None;
    let mut out: Option<String> = None;
    let mut json = false;
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--help" | "-h" => return Ok(None),
            "--json" => json = true,
            "--url" => match it.next() {
                Some(p) if !p.trim().is_empty() && !p.starts_with("--") => url = Some(p.clone()),
                _ => return Err(format!("--url expects a page path or URL\n{USAGE}")),
            },
            "--after" => match it.next() {
                Some(p) if !p.trim().is_empty() && !p.starts_with("--") => after = Some(p.clone()),
                _ => return Err(format!("--after expects a page path or URL\n{USAGE}")),
            },
            "--out" => match it.next() {
                Some(p) if !p.trim().is_empty() && !p.starts_with("--") => out = Some(p.clone()),
                _ => return Err(format!("--out expects a file or directory path\n{USAGE}")),
            },
            v if !v.starts_with("--") && target.is_none() => target = Some(v.to_string()),
            v => return Err(format!("Unknown argument: {v}\n{USAGE}")),
        }
    }
    let Some(target) = target else {
        return Err(USAGE.to_string());
    };
    Ok(Some(Args {
        target,
        url,
        after,
        out,
        json,
    }))
}

fn is_markdown_snapshot_path(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    !lower.starts_with("http://")
        && !lower.starts_with("https://")
        && !lower.starts_with("file://")
        && lower.ends_with(".md")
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
    let resized;
    let src = if img.width > max_w && img.width > 0 {
        let scale = max_w as f64 / img.width as f64;
        resized = raster::resize(img, max_w as f64, (img.height as f64 * scale).max(1.0));
        &resized
    } else {
        img
    };
    if src.width * src.height <= 30_000 {
        let png = png_io::encode_png(src, &[])?;
        Ok(format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        ))
    } else {
        let jpg = png_io::encode_jpeg(src, 90)?;
        Ok(format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(jpg)
        ))
    }
}

fn encode_stage_jpeg(img: &Image, max_w: usize, quality: u8) -> Result<String, String> {
    let resized;
    let src = if img.width > max_w && img.width > 0 {
        let scale = max_w as f64 / img.width as f64;
        resized = raster::resize(img, max_w as f64, (img.height as f64 * scale).max(1.0));
        &resized
    } else {
        img
    };
    let jpg = png_io::encode_jpeg(src, quality)?;
    Ok(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(jpg)
    ))
}

fn build_stage_lenses(stage_base: &Image, stage_w: usize) -> Result<[String; 6], String> {
    std::thread::scope(|s| {
        let h_orig = s.spawn(|| encode_stage_jpeg(stage_base, stage_w, STAGE_JPEG_QUALITY));
        let h_squint =
            s.spawn(|| encode_stage_jpeg(&views::squint(stage_base), stage_w, STAGE_JPEG_QUALITY));
        let h_notan =
            s.spawn(|| encode_stage_jpeg(&views::notan(stage_base), stage_w, STAGE_JPEG_QUALITY));
        let h_weight =
            s.spawn(|| encode_stage_jpeg(&views::weight(stage_base), stage_w, STAGE_JPEG_QUALITY));
        let h_deut = s.spawn(|| {
            encode_stage_jpeg(&views::deuteranopia(stage_base), stage_w, STAGE_JPEG_QUALITY)
        });
        let h_older = s.spawn(|| {
            encode_stage_jpeg(&views::older_eyes(stage_base), stage_w, STAGE_JPEG_QUALITY)
        });

        let join = |h: std::thread::ScopedJoinHandle<'_, Result<String, String>>| -> Result<String, String> {
            h.join().map_err(|_| "lens thread panicked".to_string())?
        };
        Ok([
            join(h_orig)?,
            join(h_squint)?,
            join(h_notan)?,
            join(h_weight)?,
            join(h_deut)?,
            join(h_older)?,
        ])
    })
}

fn decode_evidence_screenshot(ev: &Evidence) -> Result<Option<(Image, f64)>, String> {
    let Some(shot) = ev.screenshot.as_ref() else {
        return Ok(None);
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&shot.jpeg_base64)
        .map_err(|e| format!("Failed to decode capture screenshot: {e}"))?;
    let img = png_io::decode_source(&bytes)?;
    Ok(Some((img, shot.origin_x)))
}

fn resolve_target_url(target: &str, cwd: &Path) -> Result<String, String> {
    if target.starts_with("http://") || target.starts_with("https://") || target.starts_with("file://")
    {
        return Ok(target.to_string());
    }
    let p = Path::new(target);
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    };
    if !abs.exists() {
        return Err(format!("Target does not exist: {}", abs.display()));
    }
    Ok(file_url(&abs))
}

fn resolve_snapshot_viewable_target(
    snap: &CritiqueSnapshot,
    explicit_url: Option<&str>,
    cwd: &Path,
) -> Result<Option<String>, String> {
    if let Some(u) = explicit_url {
        return resolve_target_url(u, cwd).map(Some);
    }
    if let Some(u) = snap.url.as_deref() {
        if u.starts_with("http://") || u.starts_with("https://") {
            return Ok(Some(u.to_string()));
        }
    }
    let t = snap.target.trim();
    if t.starts_with("http://") || t.starts_with("https://") {
        return Ok(Some(t.to_string()));
    }
    let lower = t.to_ascii_lowercase();
    if lower.ends_with(".html") || lower.ends_with(".htm") {
        let p = Path::new(t);
        let abs = if p.is_absolute() {
            p.to_path_buf()
        } else {
            cwd.join(p)
        };
        if abs.exists() {
            return Ok(Some(file_url(&abs)));
        }
    }
    Ok(None)
}

fn shell_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn load_ignored_rules(cwd: &Path, env: &HashMap<String, String>) -> Vec<String> {
    let cwd_s = cwd.to_string_lossy();
    let home = env.get("HOME").map(String::as_str).unwrap_or("");
    let root = find_config_root(&cwd_s, &cwd_s, home);
    read_detection_config(&root).ignore_rules
}

fn map_finding_severity(f: &Finding) -> &'static str {
    if f.advisory == Some(true) || f.severity.eq_ignore_ascii_case("advisory") {
        return "P3";
    }
    let rule = f.antipattern.as_str();
    if f.severity.eq_ignore_ascii_case("error")
        || matches!(
            rule,
            "horizontal-overflow" | "low-contrast" | "text-overflow" | "content-hidden-at-rest"
        )
    {
        return "P1";
    }
    if matches!(
        rule,
        "touch-target-size" | "tiny-text" | "ai-color-palette" | "gradient-text" | "glow-effect"
    ) {
        return "P1";
    }
    "P2"
}

fn map_finding_category(f: &Finding) -> &'static str {
    let cat = f.category.as_deref().unwrap_or("").to_ascii_lowercase();
    if cat.contains("ai") || cat.contains("slop") || cat.contains("tell") {
        "ai-tell"
    } else {
        "quality"
    }
}

fn rect_from_value(v: &Value, origin_x: f64) -> Option<[f64; 4]> {
    let arr = v.as_array()?;
    if arr.len() < 4 {
        return None;
    }
    let x = arr[0].as_f64()? - origin_x;
    let y = arr[1].as_f64()?;
    let w = arr[2].as_f64()?;
    let h = arr[3].as_f64()?;
    if w >= 1.0 && h >= 1.0 {
        Some([x.max(0.0), y.max(0.0), w, h])
    } else {
        None
    }
}

fn finding_selector(f: &Finding) -> String {
    f.extras
        .get("selector")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("body")
        .to_string()
}

fn finding_ignore_value(f: &Finding, selector: &str) -> String {
    f.extras
        .get("ignoreValue")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(selector)
        .to_string()
}

fn build_defects_from_evidence(
    viewport_name: &str,
    findings: &[Finding],
    ev: &Evidence,
    shot_img: Option<&Image>,
    origin_x: f64,
    ignored_rules: &HashSet<String>,
    start_id: usize,
    after_keys: Option<&HashSet<(String, String)>>,
) -> Vec<SheetDefect> {
    let mut element_shot_map: HashMap<&str, &impeccable_browser::ElementShot> = HashMap::new();
    for es in &ev.element_shots {
        element_shot_map.insert(es.selector.as_str(), es);
    }

    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut candidates: Vec<(usize, &Finding, String)> = Vec::new();
    for (idx, f) in findings.iter().enumerate() {
        if ignored_rules.contains(&f.antipattern) {
            continue;
        }
        let selector = finding_selector(f);
        if !seen.insert((f.antipattern.clone(), selector.clone())) {
            continue;
        }
        candidates.push((idx, f, selector));
    }

    // In `--after` mode, prioritize findings that actually resolved on the after page so
    // the per-viewport crop cap never hides verified fixes behind unchanged baseline rows.
    if let Some(after_set) = after_keys {
        let mut resolved = Vec::new();
        let mut remaining = Vec::new();
        for item in candidates {
            if !after_set.contains(&(item.1.antipattern.clone(), item.2.clone())) {
                resolved.push(item);
            } else {
                remaining.push(item);
            }
        }
        resolved.extend(remaining);
        candidates = resolved;
    }

    let mut out = Vec::new();
    for (idx, f, selector) in candidates.into_iter().take(MAX_DEFECTS_PER_VIEWPORT) {
        let anchor_rect = ev
            .page_anchors
            .get(idx)
            .and_then(|a| a.get("rect"))
            .and_then(|v| rect_from_value(v, origin_x));
        let el_rect = ev
            .element_rects
            .get(&selector)
            .and_then(|v| rect_from_value(v, origin_x));
        // Prefer the finding's specific page anchor when present (e.g. a page-level finding
        // whose selector is `body` but whose anchor points at the offending element).
        let rect = anchor_rect.or(el_rect);

        // Always produce a tight 1:1 crop around the flagged element — never dump a
        // full 1440x900 viewport into a defect card.
        let crop_b64 = if let (Some(img), Some([x, y, w, h])) = (shot_img, rect) {
            if (y as usize) < img.height && (x as usize) < img.width {
                let cropped = crop_image(img, x, y, w.min(560.0), h.min(240.0), 32);
                encode_data_url(&cropped, MAX_CROP_WIDTH).ok()
            } else if let Some(es) = element_shot_map.get(selector.as_str()) {
                crop_from_element_shot(es)
            } else {
                None
            }
        } else if let Some(es) = element_shot_map.get(selector.as_str()) {
            crop_from_element_shot(es)
        } else {
            None
        };

        let sev = map_finding_severity(f).to_string();
        let cat = map_finding_category(f).to_string();
        let ignore_value = finding_ignore_value(f, &selector);
        let evidence = if f.snippet.trim().is_empty() {
            f.description.clone()
        } else {
            f.snippet.trim().to_string()
        };
        let fix_prompt = format!(
            "Fix [{sev}] {} (`{}`) on `{selector}` ({viewport_name}): {}. Observed: {}.",
            f.name, f.antipattern, f.description, evidence
        );

        out.push(SheetDefect {
            id: start_id + out.len(),
            severity: sev,
            category: cat,
            rule: f.antipattern.clone(),
            viewport: viewport_name.to_string(),
            title: f.name.clone(),
            selector,
            ignore_value,
            evidence,
            diagnosis: f.description.clone(),
            fix_prompt,
            rect,
            crop_b64,
            after_crop_b64: None,
            after_resolved: None,
            after_evidence: None,
        });
    }
    out
}

fn crop_from_element_shot(es: &impeccable_browser::ElementShot) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&es.jpeg_base64)
        .ok()?;
    let img = png_io::decode_source(&bytes).ok()?;
    let [x, y, w, h] = es.rect;
    let cropped = crop_image(&img, x, y, w.min(560.0), h.min(240.0), 32);
    encode_data_url(&cropped, MAX_CROP_WIDTH).ok()
}

fn check_evidence_validity(label: &str, ev: &Evidence) -> Result<(), String> {
    if let Some(msg) = ev.validity.as_ref().and_then(|v| v.error_message()) {
        return Err(format!("{label} blocked: {msg}"));
    }
    Ok(())
}

fn capture_viewport_stage(
    browser: &mut Browser,
    url: &str,
    after_url: Option<&str>,
    vp_name: &str,
    vp_w: u32,
    vp_h: u32,
    ignored_rules: &[String],
    ignored_set: &HashSet<String>,
    start_id: usize,
) -> Result<(ViewportCapture, Vec<SheetDefect>), String> {
    let mut opts = ScanOptions::default();
    opts.viewport = Some((vp_w, vp_h));
    opts.unreported_rules = ignored_rules.to_vec();
    let req = EvidenceRequest {
        screenshot: true,
        max_screenshot_height: 4800.0,
        jpeg_quality: 84,
    };

    let (findings, ev) = detect_url_evidence(browser, url, &opts, "load", 200, &req)
        .map_err(|e| format!("Visual capture ({vp_name}) failed: {}", e.message))?;
    check_evidence_validity(&format!("Visual capture ({vp_name})"), &ev)?;

    let (full_img, origin_x) = match decode_evidence_screenshot(&ev)? {
        Some(pair) => pair,
        None => {
            let blank = raster::create_image(vp_w as usize, vp_h as usize, [249, 249, 249, 255]);
            (blank, 0.0)
        }
    };

    // Compute the 6 pure-Rust perception lenses on the above-the-fold viewport slice
    // so lenses stay crisp, legible, and fast regardless of document height.
    let fold_h = full_img.height.min(vp_h as usize).max(1);
    let fold_img = crop_image(
        &full_img,
        0.0,
        0.0,
        full_img.width as f64,
        fold_h as f64,
        0,
    );
    let stage_w = MAX_STAGE_WIDTH.min(fold_img.width).max(1);
    let stage_h = ((fold_img.height as f64) * (stage_w as f64 / fold_img.width.max(1) as f64)).max(1.0);
    let stage_base = if fold_img.width > stage_w {
        raster::resize(&fold_img, stage_w as f64, stage_h)
    } else {
        fold_img
    };

    let [
        stage_original_b64,
        stage_squint_b64,
        stage_notan_b64,
        stage_weight_b64,
        stage_deuteranopia_b64,
        stage_older_eyes_b64,
    ] = build_stage_lenses(&stage_base, stage_w)?;

    // Optional `--after` proof: capture after-page evidence first so resolved findings are
    // prioritized ahead of the per-viewport cap instead of being truncated away.
    let mut after_stage_b64 = None;
    let after_capture = if let Some(a_url) = after_url {
        let (after_findings, after_ev) = detect_url_evidence(browser, a_url, &opts, "load", 200, &req)
            .map_err(|e| format!("After capture ({vp_name}) failed: {}", e.message))?;
        check_evidence_validity(&format!("After capture ({vp_name})"), &after_ev)?;
        let after_shot = decode_evidence_screenshot(&after_ev)?;
        Some((after_findings, after_ev, after_shot))
    } else {
        None
    };

    let after_key_set: Option<HashSet<(String, String)>> = after_capture.as_ref().map(|(af, _, _)| {
        af.iter()
            .map(|f| (f.antipattern.clone(), finding_selector(f)))
            .collect()
    });

    let mut defects = build_defects_from_evidence(
        vp_name,
        &findings,
        &ev,
        Some(&full_img),
        origin_x,
        ignored_set,
        start_id,
        after_key_set.as_ref(),
    );

    if let Some((ref after_findings, ref after_ev, ref after_shot)) = after_capture {
        if let Some((ref a_img, a_ox)) = after_shot {
            let a_fold_h = a_img.height.min(vp_h as usize).max(1);
            let a_fold = crop_image(a_img, 0.0, 0.0, a_img.width as f64, a_fold_h as f64, 0);
            after_stage_b64 = Some(encode_stage_jpeg(&a_fold, stage_w, STAGE_JPEG_QUALITY)?);

            let mut after_by_key: HashMap<(String, String), &Finding> = HashMap::new();
            for af in after_findings {
                after_by_key.insert((af.antipattern.clone(), finding_selector(af)), af);
            }
            for d in &mut defects {
                if let Some(still) = after_by_key.get(&(d.rule.clone(), d.selector.clone())) {
                    d.after_resolved = Some(false);
                    d.after_evidence = Some(format!("Still flagged: {}", still.snippet.trim()));
                } else {
                    d.after_resolved = Some(true);
                    d.after_evidence = Some("Resolved: no longer flagged by detector".to_string());
                }
                let target_rect = after_ev
                    .element_rects
                    .get(&d.selector)
                    .and_then(|v| rect_from_value(v, *a_ox))
                    .or(d.rect);
                if let Some([x, y, w, h]) = target_rect {
                    if (y as usize) < a_img.height && (x as usize) < a_img.width {
                        let c = crop_image(a_img, x, y, w.min(720.0), h.min(360.0), 28);
                        d.after_crop_b64 = encode_data_url(&c, MAX_CROP_WIDTH).ok();
                    }
                }
            }
        }
    }

    let cap = ViewportCapture {
        width: vp_w as usize,
        height: fold_h,
        stage_original_b64,
        stage_squint_b64,
        stage_notan_b64,
        stage_weight_b64,
        stage_deuteranopia_b64,
        stage_older_eyes_b64,
        after_stage_b64,
    };
    Ok((cap, defects))
}

/// Match a design-director Priority Issue to the most relevant captured visual defect
/// (by selector mention, rule keyword, or domain term) so Priority Issues carry
/// inline 1:1 PNG crops and jump-to-pin links when evidence exists.
fn match_priority_to_defect<'a>(
    issue: &PriorityIssue,
    defects: &'a [SheetDefect],
) -> Option<&'a SheetDefect> {
    let hay = format!("{} {} {}", issue.title, issue.why, issue.fix).to_ascii_lowercase();
    let mut best: Option<(usize, &SheetDefect)> = None;
    for d in defects {
        let mut score = 0usize;
        let sel_low = d.selector.to_ascii_lowercase();
        if sel_low.len() >= 3 && sel_low != "body" && hay.contains(&sel_low) {
            score += 10;
        }
        let rule_low = d.rule.to_ascii_lowercase();
        if hay.contains(&rule_low) {
            score += 8;
        }
        let kw_pairs: &[(&str, &[&str])] = &[
            ("low-contrast", &["contrast", "opacity", "wcag", "legib", "readab", "faint"]),
            ("touch-target-size", &["44px", "tap target", "touch target", "undersized", "target size"]),
            ("tiny-text", &["tiny text", "font size", "10px", "11px", "small text"]),
            ("horizontal-overflow", &["overflow", "horizontal", "strip", "6,248px", "scroll"]),
            ("line-length", &["line length", "75ch", "measure", "characters"]),
            ("layout-transition", &["transition", "width/height", "layout"]),
            ("bounce-easing", &["bounce", "overshoot", "easing"]),
            ("gradient-text", &["gradient"]),
            ("ai-color-palette", &["purple", "palette", "cyan", "neon"]),
            ("glow-effect", &["glow", "shadow"]),
        ];
        for (rule, kws) in kw_pairs {
            if rule_low == *rule && kws.iter().any(|k| hay.contains(k)) {
                score += 5;
            }
        }
        if d.crop_b64.is_some() && score > 0 {
            score += 1;
        }
        if score > 0 && best.is_none_or(|(bs, _)| score > bs) {
            best = Some((score, d));
        }
    }
    best.map(|(_, d)| d)
}

fn severity_rank(s: &str) -> usize {
    match s {
        "P0" => 0,
        "P1" => 1,
        "P2" => 2,
        _ => 3,
    }
}

fn severity_badge_class(sev: &str) -> &'static str {
    match sev {
        "P0" => "cs-sev cs-sev-p0",
        "P1" => "cs-sev cs-sev-p1",
        "P2" => "cs-sev cs-sev-p2",
        _ => "cs-sev cs-sev-p3",
    }
}

fn render_score_pips(score: Option<u8>) -> String {
    let Some(s) = score else {
        return "<span class=\"cs-na\">n/a</span>".to_string();
    };
    let mut out = String::from("<span class=\"cs-pips\" aria-label=\"");
    out.push_str(&format!("{s} out of 4\">"));
    for i in 0..4u8 {
        if i < s {
            out.push_str("<i class=\"is-on\"></i>");
        } else {
            out.push_str("<i></i>");
        }
    }
    out.push_str(&format!("<span class=\"cs-pip-num\">{s}/4</span></span>"));
    out
}

fn concise_heading_for(display_target: &str, snap: Option<&CritiqueSnapshot>) -> (String, Option<String>) {
    if let Some(title) = snap.and_then(|s| s.title.as_deref()).filter(|s| !s.is_empty()) {
        let meta = (!title.eq_ignore_ascii_case(display_target)).then(|| display_target.to_string());
        return (title.to_string(), meta);
    }
    let trimmed = display_target.trim();
    if trimmed.starts_with('/') && trimmed.matches('/').count() >= 3 {
        let parts: Vec<&str> = trimmed.split('/').filter(|p| !p.is_empty()).collect();
        if parts.len() >= 2 {
            let short = format!("{}/{}", parts[parts.len() - 2], parts[parts.len() - 1]);
            return (short, Some(trimmed.to_string()));
        }
    }
    (trimmed.to_string(), None)
}

fn render_html_sheet(
    display_target: &str,
    snapshot: Option<&CritiqueSnapshot>,
    desktop: Option<&ViewportCapture>,
    phone: Option<&ViewportCapture>,
    defects: &[SheetDefect],
    has_after: bool,
    capture_note: Option<&str>,
) -> String {
    let (page_title, meta_target) = concise_heading_for(display_target, snapshot);

    let ai_tell_count = defects.iter().filter(|d| d.category == "ai-tell").count();
    let quality_count = defects.iter().filter(|d| d.category != "ai-tell").count();
    let phone_count = defects.iter().filter(|d| d.viewport == "phone").count();
    let resolved_count = defects.iter().filter(|d| d.after_resolved == Some(true)).count();
    let remaining_count = defects.iter().filter(|d| d.after_resolved == Some(false)).count();

    // Masthead health score + trend block (plain paper facts, no boxed chips)
    let masthead_score_html = if let Some(snap) = snapshot {
        let score_val = snap
            .total_score
            .map(|n| format!("{n}"))
            .unwrap_or_else(|| "—".to_string());
        let band_html = if snap.rating_band.is_empty() {
            String::new()
        } else {
            format!("<span class=\"cs-band\">{}</span>", esc_html(&snap.rating_band))
        };
        let trend_html = if snap.trend.len() >= 2 {
            let steps: Vec<String> = snap
                .trend
                .iter()
                .map(|pt| format!("{}/{}", pt.total_score, pt.max_score))
                .collect();
            format!(
                "<div class=\"cs-trend\"><span class=\"cs-eyebrow\">Trend ({} runs)</span><span class=\"cs-mono\">{}</span></div>",
                snap.trend.len(),
                esc_html(&steps.join(" → "))
            )
        } else {
            String::new()
        };
        format!(
            r#"<div class="cs-score-block">
  <div class="cs-score-main">
    <span class="cs-score-num">{score_val}</span>
    <span class="cs-score-den">/{max}</span>
    {band_html}
  </div>
  <div class="cs-counts" aria-label="Issue counts by severity">
    <span class="cs-count-item {p0_cls}">P0 <strong>{p0}</strong></span>
    <span class="cs-count-sep" aria-hidden="true">·</span>
    <span class="cs-count-item">P1 <strong>{p1}</strong></span>
    <span class="cs-count-sep" aria-hidden="true">·</span>
    <span class="cs-count-item">P2 <strong>{p2}</strong></span>
    <span class="cs-count-sep" aria-hidden="true">·</span>
    <span class="cs-count-item">P3 <strong>{p3}</strong></span>
  </div>
  {trend_html}
</div>"#,
            max = snap.max_score,
            p0 = snap.p0_count,
            p1 = snap.p1_count,
            p2 = snap.p2_count,
            p3 = snap.p3_count,
            p0_cls = if snap.p0_count > 0 { "is-p0" } else { "" },
        )
    } else {
        format!(
            r#"<div class="cs-score-block">
  <div class="cs-score-main">
    <span class="cs-score-num">{total}</span>
    <span class="cs-score-den">findings</span>
  </div>
  <div class="cs-counts">
    <span class="cs-count-item"><span class="cs-mark-gold" aria-hidden="true"></span> AI tells <strong>{ai_tell_count}</strong></span>
    <span class="cs-count-sep" aria-hidden="true">·</span>
    <span class="cs-count-item">Quality <strong>{quality_count}</strong></span>
  </div>
</div>"#,
            total = defects.len()
        )
    };

    // Honest mode banner when run without a saved `/impeccable critique` snapshot
    let mode_banner_html = if snapshot.is_none() {
        r#"<div class="cs-notice" role="note">
  <span class="cs-notice-label">Deterministic scan</span>
  <p>This sheet holds automated detector evidence and perception lenses only. Run <code>/impeccable critique</code> to include Nielsen's 10 heuristics, design specificity verdict, priority issues, and persona red flags.</p>
</div>"#
            .to_string()
    } else if let Some(note) = capture_note {
        format!(
            r#"<div class="cs-notice" role="note">
  <span class="cs-notice-label">Capture note</span>
  <p>{}</p>
</div>"#,
            esc_html(note)
        )
    } else {
        String::new()
    };

    // Render visual stage (desktop + phone captures, 6 lenses, non-overlapping pins, optional before/after flip)
    let mut placed_pin_ids: HashSet<usize> = HashSet::new();
    let visual_stage_html = if let Some(d_cap) = desktop {
        let mut desktop_pins = String::new();
        let mut phone_pins = String::new();
        let mut placed_desktop: Vec<(f64, f64)> = Vec::new();
        let mut placed_phone: Vec<(f64, f64)> = Vec::new();
        for d in defects {
            let Some([x, y, w, h]) = d.rect else {
                continue;
            };
            let (cap_w, cap_h, target_buf, placed) = if d.viewport == "phone" {
                let Some(p_cap) = phone else { continue };
                (p_cap.width as f64, p_cap.height as f64, &mut phone_pins, &mut placed_phone)
            } else {
                (d_cap.width as f64, d_cap.height as f64, &mut desktop_pins, &mut placed_desktop)
            };
            if y > cap_h || placed.len() >= 16 {
                continue;
            }
            let cx = (x + w.min(180.0) * 0.5).clamp(16.0, (cap_w - 16.0).max(16.0));
            let cy = (y + h.min(80.0) * 0.5).clamp(16.0, (cap_h - 16.0).max(16.0));
            // Skip overlapping pins within 26px so dense tables never turn into pin soup.
            if placed.iter().any(|(px, py)| (px - cx).hypot(py - cy) < 26.0) {
                continue;
            }
            placed.push((cx, cy));
            placed_pin_ids.insert(d.id);
            let left_pct = (cx / cap_w.max(1.0) * 100.0).clamp(2.0, 97.0);
            let top_pct = (cy / cap_h.max(1.0) * 100.0).clamp(2.0, 96.0);
            let pin_cls = if d.category == "ai-tell" {
                "cs-pin is-gold"
            } else if d.severity == "P0" {
                "cs-pin is-p0"
            } else {
                "cs-pin is-ink"
            };
            target_buf.push_str(&format!(
                "<button type=\"button\" class=\"{pin_cls}\" data-pin-id=\"{id}\" style=\"left:{left_pct:.2}%;top:{top_pct:.2}%\" aria-label=\"Finding {id}: {title}\" title=\"#{id} {title}\">{id}</button>",
                id = d.id,
                title = esc_html(&d.title),
            ));
        }

        let phone_btn = if phone.is_some() {
            format!(
                r#"<button type="button" data-vp="phone" aria-pressed="false" title="Phone (390px)">{ICON_PHONE}<span>Phone</span></button>"#
            )
        } else {
            String::new()
        };
        let phone_stage_html = if let Some(p_cap) = phone {
            format!(
                r#"<div class="cs-stage-frame is-phone" id="stage-phone" hidden>
  <img id="img-phone" src="{orig}" alt="Phone 390px capture"
    data-original="{orig}" data-squint="{sq}" data-notan="{nt}" data-weight="{wt}" data-deuteranopia="{de}" data-older="{oe}"
    {after_attr}>
  <div class="cs-pins" id="pins-phone">{phone_pins}</div>
</div>"#,
                orig = p_cap.stage_original_b64,
                sq = p_cap.stage_squint_b64,
                nt = p_cap.stage_notan_b64,
                wt = p_cap.stage_weight_b64,
                de = p_cap.stage_deuteranopia_b64,
                oe = p_cap.stage_older_eyes_b64,
                after_attr = p_cap
                    .after_stage_b64
                    .as_deref()
                    .map(|u| format!("data-after=\"{u}\""))
                    .unwrap_or_default(),
            )
        } else {
            String::new()
        };

        let after_control_html = if has_after && d_cap.after_stage_b64.is_some() {
            format!(
                r#"<div class="cs-after-bar">
  <div class="cs-after-summary">
    <span class="cs-eyebrow">Before / After</span>
    <span class="cs-after-stat"><strong>{resolved_count}</strong> resolved · <strong>{remaining_count}</strong> remaining</span>
  </div>
  <button type="button" class="cs-btn-secondary" id="btn-flip-after" aria-pressed="false">Show After <kbd class="cs-kbd">Space</kbd></button>
</div>"#
            )
        } else {
            String::new()
        };

        format!(
            r#"<section class="cs-section" id="sec-stage" aria-labelledby="h-stage">
  <div class="cs-section-head">
    <h2 id="h-stage">Visual stage</h2>
    <div class="cs-controls">
      <div class="cs-strip" role="group" aria-label="Viewport">
        <button type="button" class="is-active" data-vp="desktop" aria-pressed="true" title="Desktop (1440px)">{ICON_DESKTOP}<span>Desktop</span></button>
        {phone_btn}
      </div>
      <label class="cs-switch-wrap">
        <span class="cs-switch-label">Pins</span>
        <button type="button" class="cs-switch" id="toggle-pins" role="switch" aria-checked="true" aria-label="Show finding pins"></button>
      </label>
    </div>
  </div>
  <div class="cs-lens-bar">
    <div class="cs-tabs" role="tablist" aria-label="Perception lens">
      <button type="button" role="tab" class="cs-tab is-active" data-lens="original" aria-selected="true" tabindex="0">Original</button>
      <button type="button" role="tab" class="cs-tab" data-lens="squint" aria-selected="false" tabindex="-1">Squint</button>
      <button type="button" role="tab" class="cs-tab" data-lens="notan" aria-selected="false" tabindex="-1">Notan</button>
      <button type="button" role="tab" class="cs-tab" data-lens="weight" aria-selected="false" tabindex="-1">Weight</button>
      <button type="button" role="tab" class="cs-tab" data-lens="deuteranopia" aria-selected="false" tabindex="-1">Colour-blind</button>
      <button type="button" role="tab" class="cs-tab" data-lens="older" aria-selected="false" tabindex="-1">Older eyes</button>
    </div>
    <p class="cs-lens-caption" id="lens-caption">Original capture with numbered detector pins.</p>
  </div>
  {after_control_html}
  <div class="cs-stage-well">
    <div class="cs-stage-frame" id="stage-desktop">
      <img id="img-desktop" src="{d_orig}" alt="Desktop 1440px capture"
        data-original="{d_orig}" data-squint="{d_sq}" data-notan="{d_nt}" data-weight="{d_wt}" data-deuteranopia="{d_de}" data-older="{d_oe}"
        {d_after_attr}>
      <div class="cs-pins" id="pins-desktop">{desktop_pins}</div>
    </div>
    {phone_stage_html}
  </div>
</section>"#,
            d_orig = d_cap.stage_original_b64,
            d_sq = d_cap.stage_squint_b64,
            d_nt = d_cap.stage_notan_b64,
            d_wt = d_cap.stage_weight_b64,
            d_de = d_cap.stage_deuteranopia_b64,
            d_oe = d_cap.stage_older_eyes_b64,
            d_after_attr = d_cap
                .after_stage_b64
                .as_deref()
                .map(|u| format!("data-after=\"{u}\""))
                .unwrap_or_default(),
        )
    } else {
        String::new()
    };

    // Render full `/impeccable critique` report sections when snapshot is present
    let mut critique_sections_html = String::new();
    let mut rendered_slugs: HashSet<&str> = HashSet::new();

    if let Some(snap) = snapshot {
        // 1. Design Health Score (Nielsen's 10 heuristics table)
        if !snap.heuristics.is_empty() {
            rendered_slugs.insert("design-health-score");
            let mut rows_html = String::new();
            for h in &snap.heuristics {
                rows_html.push_str(&format!(
                    "<tr><td class=\"cs-mono cs-col-num\">{}</td><td class=\"cs-col-name\">{}</td><td class=\"cs-col-score\">{}</td><td class=\"cs-col-issue\">{}</td></tr>",
                    h.number,
                    esc_html(&h.name),
                    render_score_pips(h.score),
                    render_inline_md(&h.key_issue),
                ));
            }
            let total_str = snap
                .total_score
                .map(|n| format!("{n}/{}", snap.max_score))
                .unwrap_or_else(|| "—".to_string());
            critique_sections_html.push_str(&format!(
                r#"<section class="cs-section" id="sec-health" aria-labelledby="h-health">
  <div class="cs-section-head">
    <h2 id="h-health">Nielsen's 10 usability heuristics</h2>
    <span class="cs-mono cs-total-pill">{total_str} · {band}</span>
  </div>
  <div class="cs-table-wrap">
    <table class="cs-table cs-heuristics">
      <thead><tr><th>#</th><th>Heuristic</th><th>Score</th><th>Key issue &amp; next point</th></tr></thead>
      <tbody>{rows_html}</tbody>
    </table>
  </div>
</section>"#,
                band = esc_html(&snap.rating_band),
            ));
        }

        // 2. Design Specificity Verdict + Overall Impression + What's Working
        for slug in [
            "design-specificity-verdict",
            "anti-patterns-verdict",
            "overall-impression",
            "what-s-working",
            "whats-working",
        ] {
            if let Some(sec) = snap.sections.iter().find(|s| s.slug == slug) {
                rendered_slugs.insert(sec.slug.as_str());
                critique_sections_html.push_str(&format!(
                    r#"<section class="cs-section" id="sec-{slug}">
  <h2 class="cs-prose-heading">{heading}</h2>
  <div class="cs-prose">{body}</div>
</section>"#,
                    slug = esc_html(&sec.slug),
                    heading = esc_html(&sec.heading),
                    body = render_block_md(&sec.body_md),
                ));
            }
        }

        // 3. Priority Issues (flat on paper with severity left column + framed 1:1 crop)
        if !snap.priority_issues.is_empty() {
            rendered_slugs.insert("priority-issues");
            let mut rows = String::new();
            for (idx, issue) in snap.priority_issues.iter().enumerate() {
                let matched = match_priority_to_defect(issue, defects);
                let id_badge = issue
                    .finding_id
                    .as_deref()
                    .map(|fid| format!("<span class=\"cs-mono cs-fid\">{}</span>", esc_html(fid)))
                    .unwrap_or_default();
                let fix_prompt = format!(
                    "Address [{}] {} on {}. Why: {} Fix: {}{}",
                    issue.severity,
                    issue.title,
                    display_target,
                    issue.why,
                    issue.fix,
                    issue
                        .suggested_command
                        .as_deref()
                        .map(|c| format!(" Run {c}."))
                        .unwrap_or_default()
                );
                let cmd_btn = issue
                    .suggested_command
                    .as_deref()
                    .map(|cmd| {
                        format!(
                            "<button type=\"button\" class=\"cs-action-link\" data-copy=\"{}\">Copy {}</button>",
                            esc_html(cmd),
                            esc_html(cmd),
                        )
                    })
                    .unwrap_or_default();
                let pin_btn = matched
                    .filter(|d| placed_pin_ids.contains(&d.id))
                    .map(|d| {
                        format!(
                            "<button type=\"button\" class=\"cs-action-link\" data-jump-pin=\"{}\" data-jump-vp=\"{}\">Show pin #{}</button>",
                            d.id,
                            esc_html(&d.viewport),
                            d.id
                        )
                    })
                    .unwrap_or_default();

                let (pri_sel_btn, pri_sel_panel) = if let Some(d) = matched {
                    let sel_esc = esc_html(&d.selector);
                    (
                        format!(
                            "<button type=\"button\" class=\"cs-action-link\" data-toggle-sel=\"pri-sel-{idx}\" aria-expanded=\"false\" aria-controls=\"pri-sel-{idx}\">Selector</button>"
                        ),
                        format!(
                            "<div class=\"cs-sel-reveal\" id=\"pri-sel-{idx}\" hidden><code class=\"cs-sel\">{sel_esc}</code><button type=\"button\" class=\"cs-action-link\" data-copy=\"{sel_esc}\">Copy</button></div>"
                        ),
                    )
                } else {
                    (String::new(), String::new())
                };

                let crop_aside = if let Some(d) = matched.filter(|d| d.crop_b64.is_some()) {
                    let src = d.crop_b64.as_deref().unwrap_or("");
                    format!(
                        r#"<figure class="cs-issue-crop">
  <img src="{src}" alt="1:1 crop for {title}">
  <figcaption>{ev}</figcaption>
</figure>"#,
                        title = esc_html(&issue.title),
                        ev = esc_html(&d.evidence),
                    )
                } else {
                    String::new()
                };

                let why_html = if !issue.why.is_empty() {
                    format!(
                        "<p><strong class=\"cs-field-label\">Why it matters:</strong> {}</p>",
                        render_inline_md(&issue.why)
                    )
                } else {
                    String::new()
                };
                let fix_html = if !issue.fix.is_empty() {
                    format!(
                        "<p><strong class=\"cs-field-label\">Fix:</strong> {}</p>",
                        render_inline_md(&issue.fix)
                    )
                } else if !issue.body_md.is_empty() && issue.why.is_empty() {
                    render_block_md(&issue.body_md)
                } else {
                    String::new()
                };

                rows.push_str(&format!(
                    r#"<article class="cs-finding" data-sev="{sev}" id="priority-{idx}">
  <div class="cs-finding-sev">
    <span class="{sev_cls}">{sev}</span>
    {id_badge}
  </div>
  <div class="cs-finding-body">
    <h3>{title}</h3>
    <div class="cs-prose">{why_html}{fix_html}</div>
    <div class="cs-actions">
      <button type="button" class="cs-action-link is-strong" data-copy="{prompt}">Copy fix prompt</button>
      {cmd_btn}
      {pin_btn}
      {pri_sel_btn}
    </div>
    {pri_sel_panel}
  </div>
  {crop_aside}
</article>"#,
                    sev = esc_html(&issue.severity),
                    sev_cls = severity_badge_class(&issue.severity),
                    title = esc_html(&issue.title),
                    prompt = esc_html(&fix_prompt),
                ));
            }

            critique_sections_html.push_str(&format!(
                r#"<section class="cs-section" id="sec-priority" aria-labelledby="h-priority">
  <div class="cs-section-head">
    <h2 id="h-priority">Priority issues</h2>
    <span class="cs-mono cs-muted">{count} issues</span>
  </div>
  <div class="cs-finding-list">{rows}</div>
</section>"#,
                count = snap.priority_issues.len()
            ));
        }

        // 4. Persona Red Flags (ruled rows on plain paper, no boxes)
        if !snap.persona_flags.is_empty() {
            rendered_slugs.insert("persona-red-flags");
            let mut prows = String::new();
            for p in &snap.persona_flags {
                prows.push_str(&format!(
                    "<li class=\"cs-persona-row\"><h3>{}</h3><p>{}</p></li>",
                    esc_html(&p.persona),
                    render_inline_md(&p.summary),
                ));
            }
            critique_sections_html.push_str(&format!(
                r#"<section class="cs-section" id="sec-personas" aria-labelledby="h-personas">
  <div class="cs-section-head">
    <h2 id="h-personas">Persona red flags</h2>
  </div>
  <ul class="cs-persona-list">{prows}</ul>
</section>"#
            ));
        }

        // 5. All remaining sections from the snapshot (Cognitive Load, Emotional Journey,
        //    Since Last Run, Minor Observations, Questions to Consider, All Findings, custom)
        for sec in &snap.sections {
            if rendered_slugs.contains(sec.slug.as_str()) || sec.body_md.trim().is_empty() {
                continue;
            }
            critique_sections_html.push_str(&format!(
                r#"<section class="cs-section" id="sec-{slug}">
  <h2 class="cs-prose-heading">{heading}</h2>
  <div class="cs-prose">{body}</div>
</section>"#,
                slug = esc_html(&sec.slug),
                heading = esc_html(&sec.heading),
                body = render_block_md(&sec.body_md),
            ));
        }
    }

    // Visual Evidence & Detector Crops (open paper grid, clean headers with monochrome viewport icons)
    let mut defect_items_html = String::new();
    let initial_visible_defects = 12usize;
    for (d_idx, d) in defects.iter().enumerate() {
        let extra_attr = if d_idx >= initial_visible_defects {
            " data-overflow=\"true\" hidden"
        } else {
            ""
        };
        let ai_mark = if d.category == "ai-tell" {
            r#"<span class="cs-mark-gold" title="AI tell" aria-hidden="true"></span><span class="cs-sr">AI tell: </span>"#
        } else {
            ""
        };
        let sev_meta = if d.severity == "P0" {
            r#"<span class="cs-sev cs-sev-p0">P0</span>"#
        } else if d.severity == "P1" {
            r#"<span class="cs-sev cs-sev-p1">P1</span>"#
        } else {
            ""
        };
        let vp_icon = if d.viewport == "phone" {
            format!(r#"<span class="cs-vp-icon" title="Phone (390px)" aria-label="Phone 390px">{ICON_PHONE}</span>"#)
        } else {
            format!(r#"<span class="cs-vp-icon" title="Desktop (1440px)" aria-label="Desktop 1440px">{ICON_DESKTOP}</span>"#)
        };
        let pin_idx_html = if placed_pin_ids.contains(&d.id) {
            format!("<span class=\"cs-mono cs-defect-idx\">#{}</span>", d.id)
        } else {
            String::new()
        };
        let ignore_cmd = format!(
            "impeccable ignores add-rule {} {}",
            shell_single_quote(&d.rule),
            shell_single_quote(&d.ignore_value)
        );
        let has_crop_pair = has_after && d.crop_b64.is_some() && d.after_crop_b64.is_some();
        let crops_html = if has_crop_pair {
            let status_badge = match d.after_resolved {
                Some(true) => r#"<span class="cs-status-resolved">Resolved</span>"#,
                Some(false) => r#"<span class="cs-status-open">Still open</span>"#,
                None => "",
            };
            format!(
                r#"<div class="cs-crop-pair">
  <figure><span class="cs-crop-label">Before</span><img src="{before}" alt="Before crop for {sel}"></figure>
  <figure><span class="cs-crop-label">After {status_badge}</span><img src="{after}" alt="After crop for {sel}"></figure>
</div>"#,
                before = d.crop_b64.as_deref().unwrap_or(""),
                after = d.after_crop_b64.as_deref().unwrap_or(""),
                sel = esc_html(&d.selector),
            )
        } else if let Some(crop) = d.crop_b64.as_deref() {
            format!(
                r#"<figure class="cs-crop-single"><img src="{crop}" alt="1:1 crop of {sel}"></figure>"#,
                sel = esc_html(&d.selector),
            )
        } else {
            String::new()
        };
        let pin_jump = if placed_pin_ids.contains(&d.id) {
            format!(
                "<button type=\"button\" class=\"cs-action-link\" data-jump-pin=\"{}\" data-jump-vp=\"{}\">Pin #{}</button>",
                d.id,
                esc_html(&d.viewport),
                d.id
            )
        } else {
            String::new()
        };
        // Avoid duplicating "Resolved" text when the After crop already displays it.
        let after_note = if has_crop_pair && d.after_resolved == Some(true) {
            String::new()
        } else {
            d.after_evidence
                .as_deref()
                .map(|e| format!("<p class=\"cs-after-note\">{}</p>", esc_html(e)))
                .unwrap_or_default()
        };

        defect_items_html.push_str(&format!(
            r#"<article class="cs-defect" id="defect-{id}" data-cat="{cat}" data-vp="{vp}" data-sev="{sev}"{extra_attr}>
  <div class="cs-defect-head">
    <h3 class="cs-defect-title">{ai_mark}<span>{title}</span></h3>
    <div class="cs-defect-meta">{sev_meta}{vp_icon}{pin_idx_html}</div>
  </div>
  <p class="cs-evidence">{ev}</p>
  {after_note}
  {crops_html}
  <div class="cs-actions">
    <button type="button" class="cs-action-link is-strong" data-copy="{prompt}">Copy fix</button>
    <button type="button" class="cs-action-link" data-copy="{ignore}">Ignore</button>
    {pin_jump}
    <button type="button" class="cs-action-link" data-toggle-sel="def-sel-{id}" aria-expanded="false" aria-controls="def-sel-{id}">Selector</button>
  </div>
  <div class="cs-sel-reveal" id="def-sel-{id}" hidden><code class="cs-sel">{sel}</code><button type="button" class="cs-action-link" data-copy="{sel}">Copy</button></div>
</article>"#,
            id = d.id,
            cat = esc_html(&d.category),
            vp = esc_html(&d.viewport),
            sev = esc_html(&d.severity),
            title = esc_html(&d.title),
            sel = esc_html(&d.selector),
            ev = esc_html(&d.evidence),
            prompt = esc_html(&d.fix_prompt),
            ignore = esc_html(&ignore_cmd),
        ));
    }

    let show_more_html = if defects.len() > initial_visible_defects {
        format!(
            r#"<div class="cs-more-row"><button type="button" class="cs-btn-secondary" id="btn-show-all-defects">Show all {} findings</button></div>"#,
            defects.len()
        )
    } else {
        String::new()
    };

    let evidence_section_html = if !defects.is_empty() {
        format!(
            r#"<section class="cs-section" id="sec-evidence" aria-labelledby="h-evidence">
  <div class="cs-section-head">
    <h2 id="h-evidence">1:1 defect crops</h2>
    <div class="cs-chips" role="group" aria-label="Filter findings">
      <button type="button" class="cs-chip is-active" data-filter="all" aria-pressed="true"><span>All</span><span class="cs-chip-num">{total}</span></button>
      <button type="button" class="cs-chip" data-filter="ai-tell" aria-pressed="false"><span>AI tells</span><span class="cs-chip-num">{ai_tell_count}</span></button>
      <button type="button" class="cs-chip" data-filter="quality" aria-pressed="false"><span>Quality</span><span class="cs-chip-num">{quality_count}</span></button>
      <button type="button" class="cs-chip" data-filter="phone" aria-pressed="false">{ICON_PHONE}<span>Phone</span><span class="cs-chip-num">{phone_count}</span></button>
    </div>
  </div>
  <div class="cs-defect-grid" id="defect-grid">{defect_items_html}</div>
  {show_more_html}
</section>"#,
            total = defects.len(),
        )
    } else if desktop.is_some() && snapshot.is_none() {
        r#"<section class="cs-section" id="sec-evidence" aria-labelledby="h-evidence">
  <h2 id="h-evidence">Detector findings</h2>
  <p class="cs-muted">Zero automated findings at desktop and phone viewports.</p>
</section>"#
            .to_string()
    } else {
        String::new()
    };

    // Navigation rail links
    let mut nav_links = Vec::new();
    if desktop.is_some() {
        nav_links.push(("<a href=\"#sec-stage\">Visual stage</a>").to_string());
    }
    if snapshot.is_some_and(|s| !s.heuristics.is_empty()) {
        nav_links.push(("<a href=\"#sec-health\">Health score</a>").to_string());
    }
    if snapshot.is_some_and(|s| {
        s.sections
            .iter()
            .any(|sec| sec.slug == "design-specificity-verdict" || sec.slug == "anti-patterns-verdict")
    }) {
        let slug = snapshot
            .and_then(|s| {
                s.sections.iter().find(|sec| {
                    sec.slug == "design-specificity-verdict" || sec.slug == "anti-patterns-verdict"
                })
            })
            .map(|sec| sec.slug.as_str())
            .unwrap_or("design-specificity-verdict");
        nav_links.push(format!("<a href=\"#sec-{slug}\">Specificity</a>"));
    }
    if snapshot.is_some_and(|s| !s.priority_issues.is_empty()) {
        nav_links.push(("<a href=\"#sec-priority\">Priority issues</a>").to_string());
    }
    if desktop.is_some() && (!defects.is_empty() || snapshot.is_none()) {
        nav_links.push(("<a href=\"#sec-evidence\">Defect crops</a>").to_string());
    }
    if snapshot.is_some_and(|s| !s.persona_flags.is_empty()) {
        nav_links.push(("<a href=\"#sec-personas\">Personas</a>").to_string());
    }

    let provenance_html = snapshot
        .and_then(|s| s.provenance.as_deref())
        .map(|p| format!("<span class=\"cs-mono cs-meta-item\">{}</span>", esc_html(p)))
        .unwrap_or_default();
    let ts_html = snapshot
        .map(|s| s.timestamp.as_str())
        .filter(|s| !s.is_empty())
        .map(|t| format!("<span class=\"cs-mono cs-meta-item\">{}</span>", esc_html(t)))
        .unwrap_or_default();

    // Actionable agent handoff payload for "Copy for your agent"
    let copy_all_text = {
        let mut lines = Vec::new();
        if let Some(snap) = snapshot {
            lines.push(format!(
                "# Impeccable Critique — {} ({}/{} · {})",
                display_target,
                snap.total_score.map(|n| n.to_string()).unwrap_or_else(|| "?".to_string()),
                snap.max_score,
                snap.rating_band,
            ));
            if !snap.priority_issues.is_empty() {
                lines.push("\n## Priority Issues".to_string());
                for issue in &snap.priority_issues {
                    let cmd = issue
                        .suggested_command
                        .as_deref()
                        .map(|c| format!(" [Command: {c}]"))
                        .unwrap_or_default();
                    lines.push(format!(
                        "- [{}] {}: {}{}",
                        issue.severity,
                        issue.title,
                        if !issue.fix.is_empty() { &issue.fix } else { &issue.why },
                        cmd
                    ));
                }
            }
        } else {
            lines.push(format!("# Deterministic Findings — {display_target}"));
        }
        if !defects.is_empty() {
            lines.push("\n## Visual Detector Findings".to_string());
            for d in defects {
                lines.push(format!("- {}", d.fix_prompt));
            }
        }
        lines.join("\n")
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Impeccable Critique: {title_esc}</title>
<style>
{KINPAKU_TOKENS_CSS}

:root {{
  --ks-font: "Albert Sans", "Avenir Next", "Segoe UI Variable Text", "Segoe UI", system-ui, -apple-system, "Helvetica Neue", Arial, sans-serif;
  --ks-font-wordmark: "Alumni Sans", "Avenir Next Condensed", "Arial Narrow", var(--ks-font);
  --ks-mono: "JetBrains Mono", ui-monospace, "SF Mono", SFMono-Regular, Menlo, Consolas, monospace;
  --cs-rule-strong: oklch(13% 0 0 / 0.14);
  --cs-shadow-frame: 0 0 0 1px var(--ks-rule), 0 1px 2px oklch(18% 0.06 235 / 0.06);
  --cs-shadow-cap: inset 0 1px 0 oklch(100% 0 0 / 0.85), 0 0 0 0.5px oklch(18% 0.06 235 / 0.14), 0 1px 2px oklch(18% 0.06 235 / 0.12);
  --cs-ease: cubic-bezier(0.16, 1, 0.3, 1);
}}

*, *::before, *::after {{ box-sizing: border-box; }}
html {{ background: var(--ks-paper); color: var(--ks-text); }}
body {{
  margin: 0;
  background: var(--ks-paper);
  color: var(--ks-text);
  font-family: var(--ks-font);
  font-size: 14px;
  line-height: 1.5;
  -webkit-font-smoothing: antialiased;
}}
:focus-visible {{ outline: 1.5px solid var(--ks-ink); outline-offset: 2px; }}
h1, h2, h3, h4 {{ text-wrap: balance; }}
p, li, figcaption {{ text-wrap: pretty; }}
.cs-sr {{ position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }}
.cs-ico {{ width: 15px; height: 15px; flex: none; display: block; }}

.cs-shell {{ max-width: 1160px; margin: 0 auto; padding: 32px 32px 80px; }}

/* Masthead: plain paper operating surface */
.cs-masthead {{
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: start;
  gap: 24px 32px;
  padding-bottom: 24px;
  border-bottom: 1px solid var(--ks-rule);
}}
.cs-masthead > div {{ min-width: 0; }}
.cs-brand-row {{ display: flex; align-items: center; gap: 8px; margin-bottom: 12px; }}
.cs-mark {{ width: 18px; height: 18px; color: var(--ks-ink); flex: none; }}
.cs-wordmark {{
  font-family: var(--ks-font-wordmark);
  font-size: 14px;
  font-weight: 600;
  letter-spacing: 0.16em;
  text-transform: uppercase;
  color: var(--ks-ink);
}}
.cs-brand-sep {{ color: var(--ks-text-faint); font-family: var(--ks-mono); font-size: 11px; }}
.cs-title {{
  margin: 0;
  font-family: var(--ks-font);
  font-size: 26px;
  font-weight: 600;
  letter-spacing: -0.015em;
  line-height: 1.2;
  color: var(--ks-ink);
  overflow-wrap: anywhere;
}}
.cs-meta-row {{
  display: flex;
  flex-wrap: wrap;
  gap: 8px 16px;
  margin-top: 8px;
  color: var(--ks-text-muted);
  font-size: 12px;
}}
.cs-meta-item {{ overflow-wrap: anywhere; }}
.cs-mono {{ font-family: var(--ks-mono); font-variant-numeric: tabular-nums; }}
.cs-eyebrow {{
  display: inline-block;
  font-family: var(--ks-mono);
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--ks-text-muted);
}}

/* Score & inline severity facts (unboxed, plain paper) */
.cs-score-block {{
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 6px;
  min-width: 220px;
}}
.cs-score-main {{ display: flex; align-items: baseline; gap: 6px; }}
.cs-score-num {{
  font-family: var(--ks-font-wordmark);
  font-size: 48px;
  font-weight: 300;
  line-height: 0.92;
  color: var(--ks-ink);
  font-variant-numeric: tabular-nums;
}}
.cs-score-den {{ font-family: var(--ks-mono); font-size: 14px; color: var(--ks-text-muted); }}
.cs-band {{
  margin-left: 6px;
  font-family: var(--ks-font);
  font-size: 13px;
  font-weight: 600;
  color: var(--ks-ink);
}}
.cs-counts {{
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  font-family: var(--ks-mono);
  font-size: 12px;
  color: var(--ks-text-muted);
}}
.cs-count-item {{ display: inline-flex; align-items: center; gap: 5px; }}
.cs-count-item strong {{ color: var(--ks-ink); font-weight: 600; }}
.cs-count-item.is-p0 strong {{ color: var(--ks-vermilion); }}
.cs-count-sep {{ color: var(--ks-text-faint); }}
.cs-trend {{ display: flex; align-items: center; gap: 8px; font-size: 12px; color: var(--ks-text-muted); }}
.cs-mark-gold {{
  display: inline-block;
  width: 8px;
  height: 8px;
  flex: none;
  border-radius: 2px;
  background: var(--ks-kinpaku);
}}

/* Section jump nav */
.cs-nav {{
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 12px 0;
  border-bottom: 1px solid var(--ks-rule);
}}
.cs-nav-links {{ display: flex; flex-wrap: wrap; gap: 4px 20px; }}
.cs-nav-links a {{
  color: var(--ks-text-muted);
  text-decoration: none;
  font-size: 13px;
  font-weight: 500;
  padding: 6px 0;
  border-bottom: 2px solid transparent;
  transition: border-color 120ms var(--cs-ease), color 120ms var(--cs-ease);
}}
.cs-nav-links a:hover {{ color: var(--ks-ink); border-bottom-color: var(--ks-kinpaku); }}

/* Quiet notice */
.cs-notice {{
  display: flex;
  align-items: baseline;
  gap: 12px;
  margin-top: 24px;
  padding: 12px 16px;
  border-radius: 12px;
  background: var(--ks-paper-deep);
  border: 1px solid var(--ks-rule);
}}
.cs-notice-label {{
  flex: none;
  font-family: var(--ks-font);
  font-size: 12px;
  font-weight: 600;
  color: var(--ks-ink);
}}
.cs-notice p {{ margin: 0; font-size: 13px; color: var(--ks-text); max-width: 58ch; }}

/* Sections: generous rhythm on plain paper */
.cs-section {{ padding: 40px 0; border-bottom: 1px solid var(--ks-rule); }}
.cs-section:last-of-type {{ border-bottom: 0; }}
.cs-section-head {{
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  justify-content: space-between;
  gap: 12px 24px;
  margin-bottom: 20px;
}}
.cs-section h2 {{
  margin: 4px 0 0;
  font-family: var(--ks-font);
  font-size: 20px;
  font-weight: 600;
  letter-spacing: -0.012em;
  line-height: 1.3;
  color: var(--ks-ink);
}}
.cs-prose-heading {{ margin: 0 0 12px; font-size: 18px; font-weight: 600; color: var(--ks-ink); }}
.cs-controls {{ display: flex; flex-wrap: wrap; align-items: center; gap: 16px; }}

/* Viewport strip: clean modern low-relief segmented control (no LED dots) */
.cs-strip {{
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 3px;
  border-radius: 8px;
  background: var(--ks-paper-deep);
  border: 1px solid var(--ks-rule);
}}
.cs-strip button {{
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 28px;
  padding: 0 10px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--ks-text-muted);
  font-family: var(--ks-font);
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 120ms var(--cs-ease), color 120ms var(--cs-ease), box-shadow 120ms var(--cs-ease);
}}
.cs-strip button:hover {{ color: var(--ks-ink); }}
.cs-strip button.is-active {{
  background: var(--ks-paper-raised);
  color: var(--ks-ink);
  box-shadow: var(--cs-shadow-cap);
}}

/* The one switch: low relief well and raised cap */
.cs-switch-wrap {{ display: inline-flex; align-items: center; gap: 8px; cursor: pointer; }}
.cs-switch-label {{ font-size: 13px; font-weight: 500; color: var(--ks-text-muted); }}
.cs-switch {{
  position: relative;
  width: 40px;
  height: 22px;
  padding: 0;
  border: 0;
  border-radius: 999px;
  background: var(--ks-gray);
  box-shadow: inset 0 1px 2px oklch(13% 0 0 / 0.10), inset 0 0 0 0.5px var(--ks-rule);
  cursor: pointer;
}}
.cs-switch::before {{
  content: "";
  position: absolute;
  top: 2px;
  left: 2px;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: var(--ks-paper-raised);
  box-shadow: var(--cs-shadow-cap);
  transition: transform 200ms var(--cs-ease);
}}
.cs-switch::after {{
  content: "";
  position: absolute;
  top: 8px;
  left: 8px;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--ks-gray-2);
  transition: transform 200ms var(--cs-ease), background-color 120ms var(--cs-ease);
}}
.cs-switch[aria-checked="true"]::before,
.cs-switch[aria-checked="true"]::after {{ transform: translateX(18px); }}
.cs-switch[aria-checked="true"]::after {{ background: var(--ks-kinpaku); }}

/* Perception lens tabs: plain labels over one quiet hairline, gold current bar */
.cs-lens-bar {{
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 20px;
  margin-bottom: 16px;
  border-bottom: 1px solid var(--ks-rule);
}}
.cs-tabs {{
  display: flex;
  flex-wrap: nowrap;
  gap: 4px;
  max-width: 100%;
  overflow-x: auto;
  scrollbar-width: none;
}}
.cs-tabs::-webkit-scrollbar {{ display: none; }}
.cs-tab {{
  flex: none;
  white-space: nowrap;
  min-height: 36px;
  padding: 0 12px;
  margin-bottom: -1px;
  border: 0;
  border-bottom: 2px solid transparent;
  background: transparent;
  color: var(--ks-text-muted);
  font-family: var(--ks-font);
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: color 120ms var(--cs-ease), border-color 120ms var(--cs-ease);
}}
.cs-tab:hover {{ color: var(--ks-ink); }}
.cs-tab.is-active {{
  color: var(--ks-ink);
  font-weight: 600;
  border-bottom-color: var(--ks-kinpaku);
}}
.cs-lens-caption {{ margin: 0 0 8px; font-size: 13px; color: var(--ks-text-muted); }}

/* Filter pill chips: pressed inverts to ink with gold count */
.cs-chips {{ display: flex; flex-wrap: wrap; gap: 8px; }}
.cs-chip {{
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 30px;
  padding: 0 12px;
  border: 1px solid var(--cs-rule-strong);
  border-radius: 999px;
  background: transparent;
  color: var(--ks-text);
  font-family: var(--ks-font);
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 120ms var(--cs-ease), color 120ms var(--cs-ease), border-color 120ms var(--cs-ease);
}}
.cs-chip:hover {{ background: var(--ks-paper-deep); color: var(--ks-ink); }}
.cs-chip-num {{
  font-family: var(--ks-mono);
  font-size: 11px;
  font-variant-numeric: tabular-nums;
  color: var(--ks-text-muted);
}}
.cs-chip.is-active {{
  background: var(--ks-ink);
  border-color: var(--ks-ink);
  color: var(--ks-paper-raised);
}}
.cs-chip.is-active .cs-chip-num {{ color: var(--ks-kinpaku); }}

/* Severity marks: P0 solid vermilion, P1 soft ground, P2/P3 quiet */
.cs-sev {{
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 28px;
  height: 20px;
  padding: 0 6px;
  border-radius: 4px;
  font-family: var(--ks-mono);
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.04em;
}}
.cs-sev-p0 {{ background: var(--ks-vermilion); color: var(--ks-paper-raised); }}
.cs-sev-p1 {{ background: oklch(52% 0.16 35 / 0.11); color: var(--ks-vermilion); }}
.cs-sev-p2 {{ background: var(--ks-paper-deep); color: var(--ks-text); }}
.cs-sev-p3 {{ background: transparent; border: 1px solid var(--cs-rule-strong); color: var(--ks-text-muted); }}

/* Keys: flat in the text plane; one gold key per page */
.cs-btn-primary, .cs-btn-secondary {{
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 36px;
  padding: 0 14px;
  border-radius: 8px;
  font-family: var(--ks-font);
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
  transition: background-color 120ms var(--cs-ease), color 120ms var(--cs-ease), border-color 120ms var(--cs-ease);
}}
.cs-btn-primary {{
  border: 0;
  background: var(--ks-kinpaku);
  color: var(--ks-on-gold);
}}
.cs-btn-primary:hover {{ background: var(--ks-kinpaku-vivid); }}
.cs-btn-secondary {{
  border: 1px solid var(--cs-rule-strong);
  background: var(--ks-paper-raised);
  color: var(--ks-ink);
}}
.cs-btn-secondary:hover {{ background: var(--ks-paper-deep); }}
.cs-kbd {{
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--ks-paper-deep);
  border: 1px solid var(--ks-rule);
  font-family: var(--ks-mono);
  font-size: 11px;
  font-weight: 500;
  color: var(--ks-text-muted);
}}

/* Quiet inline actions: no button chrome cluttering dense lists */
.cs-actions {{ display: flex; flex-wrap: wrap; align-items: center; gap: 4px 14px; margin-top: 10px; }}
.cs-action-link {{
  display: inline-flex;
  align-items: center;
  min-height: 28px;
  padding: 0 4px;
  margin-left: -4px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--ks-text-muted);
  font-family: var(--ks-font);
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: color 120ms var(--cs-ease), background-color 120ms var(--cs-ease);
}}
.cs-action-link.is-strong {{ color: var(--ks-ink); font-weight: 600; }}
.cs-action-link:hover {{ color: var(--ks-ink); background: var(--ks-paper-deep); }}
.cs-more-row {{ margin-top: 24px; display: flex; justify-content: center; }}
.cs-btn-primary.is-copied, .cs-btn-secondary.is-copied, .cs-action-link.is-copied {{
  color: var(--ks-patina-deep);
}}

/* Visual stage: the capture is the framed object */
.cs-after-bar {{
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 14px;
  padding: 10px 14px;
  border-radius: 8px;
  background: var(--ks-paper-deep);
}}
.cs-after-summary {{ display: flex; flex-wrap: wrap; align-items: baseline; gap: 10px; }}
.cs-after-stat {{ font-size: 13px; color: var(--ks-text); }}
.cs-stage-well {{ padding: 0; background: transparent; }}
.cs-stage-frame {{
  position: relative;
  width: 100%;
  border-radius: 8px;
  overflow: hidden;
  box-shadow: var(--cs-shadow-frame);
}}
.cs-stage-frame.is-phone {{ max-width: 400px; margin: 0 auto; }}
.cs-stage-frame img {{ display: block; width: 100%; height: auto; }}
.cs-pins {{ position: absolute; inset: 0; pointer-events: none; }}
.cs-pins.is-hidden {{ display: none; }}
.cs-pin {{
  position: absolute;
  transform: translate(-50%, -50%);
  pointer-events: auto;
  min-width: 24px;
  height: 24px;
  padding: 0 5px;
  border: 1.5px solid var(--ks-paper-raised);
  border-radius: 999px;
  font-family: var(--ks-mono);
  font-size: 11px;
  font-weight: 700;
  cursor: pointer;
  box-shadow: 0 2px 6px oklch(18% 0.06 235 / 0.28);
  transition: transform 120ms var(--cs-ease);
}}
.cs-pin.is-gold {{ background: var(--ks-kinpaku); color: var(--ks-on-gold); }}
.cs-pin.is-ink {{ background: var(--ks-ink); color: var(--ks-paper-raised); }}
.cs-pin.is-p0 {{ background: var(--ks-vermilion); color: var(--ks-paper-raised); }}
.cs-pin:hover, .cs-pin.is-pulse {{ transform: translate(-50%, -50%) scale(1.22); z-index: 4; }}

/* Heuristics & tables: plain paper, one rule under column heads */
.cs-total-pill {{ font-size: 13px; font-weight: 600; color: var(--ks-ink); }}
.cs-table-wrap {{ width: 100%; overflow-x: auto; }}
.cs-table {{ width: 100%; border-collapse: collapse; font-size: 13px; }}
.cs-table th {{
  text-align: left;
  padding: 8px 10px 10px 0;
  border-bottom: 1px solid var(--cs-rule-strong);
  font-family: var(--ks-mono);
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--ks-text-muted);
}}
.cs-table td {{
  padding: 11px 12px 11px 0;
  border-bottom: 1px solid var(--ks-rule);
  vertical-align: top;
}}
.cs-table tbody tr:last-child td {{ border-bottom: 0; }}
.cs-col-num {{ width: 32px; color: var(--ks-text-muted); }}
.cs-col-name {{ width: 230px; font-weight: 500; color: var(--ks-ink); }}
.cs-col-score {{ width: 110px; white-space: nowrap; }}
.cs-pips {{ display: inline-flex; align-items: center; gap: 3px; }}
.cs-pips i {{
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--ks-gray-2);
  display: inline-block;
}}
.cs-pips i.is-on {{ background: var(--ks-ink); }}
.cs-pip-num {{ margin-left: 6px; font-family: var(--ks-mono); font-size: 12px; color: var(--ks-text-muted); }}
.cs-na {{ font-family: var(--ks-mono); font-size: 12px; color: var(--ks-text-muted); }}

/* Prose */
.cs-prose {{ max-width: 58ch; }}
.cs-prose p {{ margin: 10px 0 0; }}
.cs-prose p:first-child {{ margin-top: 4px; }}
.cs-prose code {{
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--ks-paper-deep);
  font-family: var(--ks-mono);
  font-size: 12px;
  color: var(--ks-ink);
}}
.cs-prose a {{ color: var(--ks-ink); text-decoration: underline; text-underline-offset: 2px; text-decoration-color: var(--ks-link-on-paper-line); }}
.cs-prose a:hover {{ text-decoration-color: var(--ks-kinpaku); }}
.cs-list, .cs-olist {{ margin: 10px 0 0; padding-left: 20px; max-width: 58ch; }}
.cs-list li, .cs-olist li {{ margin: 6px 0; }}
.cs-quote {{ margin: 10px 0; padding: 8px 14px; border-left: 2px solid var(--ks-gold-line); color: var(--ks-text-muted); }}
.cs-pre {{ margin: 10px 0; padding: 12px; border-radius: 8px; background: var(--ks-paper-deep); overflow-x: auto; font-family: var(--ks-mono); font-size: 12px; }}
.cs-subhead {{ margin: 16px 0 4px; font-size: 15px; font-weight: 600; color: var(--ks-ink); }}
.cs-field-label {{ color: var(--ks-ink); font-weight: 600; }}
.cs-muted {{ color: var(--ks-text-muted); font-size: 13px; }}

/* Priority issues: flat ruled rows with severity column */
.cs-finding-list {{ display: flex; flex-direction: column; }}
.cs-finding {{
  display: grid;
  grid-template-columns: 44px minmax(0, 1fr) minmax(0, 300px);
  gap: 16px 24px;
  padding: 20px 0;
  border-top: 1px solid var(--ks-rule);
}}
.cs-finding:first-child {{ border-top: 0; padding-top: 4px; }}
.cs-finding:not(:has(.cs-issue-crop)) {{ grid-template-columns: 44px minmax(0, 1fr); }}
.cs-finding-sev {{ display: flex; flex-direction: column; align-items: flex-start; gap: 4px; padding-top: 2px; }}
.cs-fid {{ font-size: 11px; color: var(--ks-text-muted); }}
.cs-finding-body {{ min-width: 0; }}
.cs-finding-body h3 {{ margin: 0 0 6px; font-size: 16px; font-weight: 600; line-height: 1.35; color: var(--ks-ink); }}
.cs-issue-crop {{ margin: 0; align-self: start; }}
.cs-issue-crop img {{
  display: block;
  width: 100%;
  height: auto;
  border-radius: 8px;
  box-shadow: var(--cs-shadow-frame);
}}
.cs-issue-crop figcaption {{ margin-top: 8px; display: flex; flex-direction: column; gap: 2px; font-size: 12px; color: var(--ks-text-muted); }}

/* Persona red flags: ruled rows on plain paper */
.cs-persona-list {{ list-style: none; margin: 0; padding: 0; }}
.cs-persona-row {{
  display: grid;
  grid-template-columns: minmax(150px, 220px) minmax(0, 1fr);
  gap: 8px 24px;
  padding: 14px 0;
  border-top: 1px solid var(--ks-rule);
}}
.cs-persona-row:first-child {{ border-top: 0; padding-top: 4px; }}
.cs-persona-row h3 {{ margin: 0; font-size: 14px; font-weight: 600; color: var(--ks-ink); }}
.cs-persona-row p {{ margin: 0; font-size: 14px; color: var(--ks-text); max-width: 58ch; }}

/* Visual defect crops: open paper grid, symmetric hairline rhythm, framed crops lead */
.cs-defect-grid {{
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(360px, 1fr));
  gap: 0 36px;
}}
.cs-defect {{
  padding: 20px 0;
  border-top: 1px solid var(--ks-rule);
  min-width: 0;
  transition: background-color 180ms var(--cs-ease);
}}
.cs-defect.is-highlight {{
  background: var(--ks-paper-deep);
  border-radius: 8px;
  padding: 16px;
}}
.cs-defect-head {{
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 4px;
}}
.cs-defect-title {{
  display: inline-flex;
  align-items: center;
  gap: 8px;
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  line-height: 1.35;
  color: var(--ks-ink);
  min-width: 0;
}}
.cs-defect-meta {{
  display: inline-flex;
  align-items: center;
  gap: 8px;
  flex: none;
  color: var(--ks-text-muted);
}}
.cs-vp-icon {{ display: inline-flex; align-items: center; color: var(--ks-text-muted); }}
.cs-defect-idx {{ font-size: 12px; color: var(--ks-text-muted); }}
.cs-sel-reveal {{
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-top: 8px;
  padding: 6px 10px;
  border-radius: 6px;
  background: var(--ks-paper-deep);
  border: 1px solid var(--ks-rule);
}}
.cs-sel-reveal[hidden] {{ display: none; }}
.cs-sel {{
  font-family: var(--ks-mono);
  font-size: 12px;
  color: var(--ks-ink);
  overflow-wrap: anywhere;
}}
.cs-evidence {{ margin: 0 0 12px; font-size: 13px; color: var(--ks-text); overflow-wrap: anywhere; }}
.cs-after-note {{ margin: 0 0 12px; font-size: 12px; color: var(--ks-patina-deep); font-weight: 500; }}
.cs-crop-single {{ margin: 0; }}
.cs-crop-single img {{
  display: block;
  max-width: 100%;
  max-height: 220px;
  width: auto;
  height: auto;
  border-radius: 8px;
  box-shadow: var(--cs-shadow-frame);
}}
.cs-crop-pair {{ display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }}
.cs-crop-pair figure {{ margin: 0; }}
.cs-crop-label {{
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  font-weight: 500;
  color: var(--ks-text-muted);
}}
.cs-crop-pair img {{
  display: block;
  width: 100%;
  height: auto;
  margin-top: 6px;
  border-radius: 8px;
  box-shadow: var(--cs-shadow-frame);
}}
.cs-status-resolved {{ color: var(--ks-patina-deep); font-weight: 600; }}
.cs-status-open {{ color: var(--ks-vermilion); font-weight: 600; }}

@media (max-width: 800px) {{
  .cs-shell {{ padding: 20px 16px 56px; }}
  .cs-masthead {{ grid-template-columns: minmax(0, 1fr); }}
  .cs-score-block {{ align-items: flex-start; }}
  .cs-finding {{ grid-template-columns: minmax(0, 1fr); }}
  .cs-finding:not(:has(.cs-issue-crop)) {{ grid-template-columns: minmax(0, 1fr); }}
  .cs-finding-sev {{ flex-direction: row; align-items: center; }}
  .cs-persona-row {{ grid-template-columns: minmax(0, 1fr); }}
  .cs-defect-grid {{ grid-template-columns: minmax(0, 1fr); }}
  .cs-btn-primary, .cs-btn-secondary, .cs-tab, .cs-chip, .cs-strip button, .cs-action-link {{ min-height: 44px; }}
}}
@media (prefers-reduced-motion: reduce) {{
  *, *::before, *::after {{ transition: none !important; scroll-behavior: auto !important; }}
}}
</style>
</head>
<body>
<div class="cs-shell">
  <header class="cs-masthead">
    <div>
      <div class="cs-brand-row">
        <svg class="cs-mark" viewBox="0 0 24 24" aria-hidden="true" fill="currentColor"><path d="M5 2.5 L13.5 2.5 L5.5 21.5 L5 21.5 Q2.5 21.5 2.5 19 L2.5 5 Q2.5 2.5 5 2.5 Z"/><path d="M16.5 2.5 L19 2.5 Q21.5 21.5 21.5 5 L21.5 19 Q21.5 21.5 19 21.5 L8.5 21.5 Z"/></svg>
        <span class="cs-wordmark">Impeccable</span>
        <span class="cs-brand-sep" aria-hidden="true">/</span>
        <span class="cs-eyebrow">Critique</span>
      </div>
      <h1 class="cs-title">{title_esc}</h1>
      <div class="cs-meta-row">
        {meta_target_html}
        {ts_html}
        {provenance_html}
      </div>
    </div>
    {masthead_score_html}
  </header>

  <nav class="cs-nav" aria-label="Critique sections">
    <div class="cs-nav-links">{nav_html}</div>
    <button type="button" class="cs-btn-primary" data-copy="{copy_all_esc}">Copy for your agent</button>
  </nav>

  {mode_banner_html}
  <main>
    {visual_stage_html}
    {critique_sections_html}
    {evidence_section_html}
  </main>
</div>

<script>
(() => {{
  const LENS_COPY = {{
    original: 'Original capture with numbered detector pins.',
    squint: 'Squint: removes fine detail to test visual hierarchy and focal dominance.',
    notan: 'Notan: reduces the page to light and dark masses to check value structure.',
    weight: 'Weight: maps visual density across the grid to reveal crowding and dead space.',
    deuteranopia: 'Colour-blind (deuteranopia): checks whether meaning survives without red-green distinction.',
    older: 'Older eyes: simulates presbyopia blur and lens yellowing to test small or faint copy.',
  }};

  let activeVp = 'desktop';
  let activeLens = 'original';
  let showingAfter = false;

  const imgFor = (vp) => document.getElementById(vp === 'phone' ? 'img-phone' : 'img-desktop');
  const applyStage = () => {{
    const dFrame = document.getElementById('stage-desktop');
    const pFrame = document.getElementById('stage-phone');
    if (dFrame) dFrame.hidden = activeVp !== 'desktop';
    if (pFrame) pFrame.hidden = activeVp !== 'phone';
    const img = imgFor(activeVp);
    if (img) {{
      const key = showingAfter && img.dataset.after ? 'after' : activeLens;
      if (img.dataset[key]) img.src = img.dataset[key];
    }}
    const cap = document.getElementById('lens-caption');
    if (cap) {{
      cap.textContent = showingAfter
        ? 'Showing After capture (release Space or click to return to Before).'
        : (LENS_COPY[activeLens] || '');
    }}
  }};

  const setVp = (vp) => {{
    if (vp === 'phone' && !document.getElementById('stage-phone')) return;
    activeVp = vp;
    document.querySelectorAll('[data-vp]').forEach((b) => {{
      const on = b.dataset.vp === vp;
      b.classList.toggle('is-active', on);
      b.setAttribute('aria-pressed', String(on));
    }});
    applyStage();
  }};

  const setLens = (lens) => {{
    activeLens = lens;
    showingAfter = false;
    document.querySelectorAll('[data-lens]').forEach((b) => {{
      const on = b.dataset.lens === lens;
      b.classList.toggle('is-active', on);
      b.setAttribute('aria-selected', String(on));
      b.tabIndex = on ? 0 : -1;
    }});
    // Keep perception lenses clean by hiding pins automatically outside Original.
    const showPins = lens === 'original';
    if (pinsToggle) pinsToggle.setAttribute('aria-checked', String(showPins));
    document.querySelectorAll('.cs-pins').forEach((el) => el.classList.toggle('is-hidden', !showPins));
    applyStage();
  }};

  document.querySelectorAll('[data-vp]').forEach((b) => b.addEventListener('click', () => setVp(b.dataset.vp)));
  const lensTabs = [...document.querySelectorAll('[data-lens]')];
  lensTabs.forEach((b, idx) => {{
    b.addEventListener('click', () => setLens(b.dataset.lens));
    b.addEventListener('keydown', (e) => {{
      let next = null;
      if (e.key === 'ArrowRight') next = (idx + 1) % lensTabs.length;
      else if (e.key === 'ArrowLeft') next = (idx - 1 + lensTabs.length) % lensTabs.length;
      else if (e.key === 'Home') next = 0;
      else if (e.key === 'End') next = lensTabs.length - 1;
      if (next !== null) {{
        e.preventDefault();
        setLens(lensTabs[next].dataset.lens);
        lensTabs[next].focus();
      }}
    }});
  }});

  const LENS_KEYS = ['original', 'squint', 'notan', 'weight', 'deuteranopia', 'older'];
  window.addEventListener('keydown', (e) => {{
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (/INPUT|TEXTAREA|SELECT/.test(document.activeElement?.tagName || '')) return;
    if (e.key >= '1' && e.key <= '6') {{
      setLens(LENS_KEYS[Number(e.key) - 1]);
    }} else if (e.key === 'v' || e.key === 'V') {{
      setVp(activeVp === 'desktop' ? 'phone' : 'desktop');
    }} else if ((e.key === 'p' || e.key === 'P') && pinsToggle) {{
      pinsToggle.click();
    }}
  }});

  const pinsToggle = document.getElementById('toggle-pins');
  if (pinsToggle) {{
    pinsToggle.addEventListener('click', () => {{
      const next = pinsToggle.getAttribute('aria-checked') !== 'true';
      pinsToggle.setAttribute('aria-checked', String(next));
      document.querySelectorAll('.cs-pins').forEach((el) => el.classList.toggle('is-hidden', !next));
    }});
  }}

  const flipBtn = document.getElementById('btn-flip-after');
  const setFlipLabel = () => {{
    if (!flipBtn) return;
    flipBtn.setAttribute('aria-pressed', String(showingAfter));
    flipBtn.textContent = showingAfter ? 'Showing After (Space)' : 'Show After (Space)';
  }};
  if (flipBtn) {{
    flipBtn.addEventListener('click', () => {{
      showingAfter = !showingAfter;
      setFlipLabel();
      applyStage();
    }});
    window.addEventListener('keydown', (e) => {{
      if (e.code === 'Space' && !e.repeat && !/INPUT|TEXTAREA|BUTTON/.test(document.activeElement?.tagName || '')) {{
        e.preventDefault();
        showingAfter = true;
        setFlipLabel();
        applyStage();
      }}
    }});
    window.addEventListener('keyup', (e) => {{
      if (e.code === 'Space' && showingAfter) {{
        showingAfter = false;
        setFlipLabel();
        applyStage();
      }}
    }});
  }}

  const expandAllDefects = () => {{
    document.querySelectorAll('.cs-defect[data-overflow="true"]').forEach((c) => {{
      c.removeAttribute('data-overflow');
      c.hidden = false;
    }});
    const moreBtn = document.getElementById('btn-show-all-defects');
    if (moreBtn) moreBtn.hidden = true;
  }};
  const moreBtn = document.getElementById('btn-show-all-defects');
  if (moreBtn) moreBtn.addEventListener('click', expandAllDefects);

  // Click pin -> scroll to defect card
  document.querySelectorAll('[data-pin-id]').forEach((pin) => {{
    pin.addEventListener('click', () => {{
      const card = document.getElementById('defect-' + pin.dataset.pinId);
      if (!card) return;
      if (card.hidden) expandAllDefects();
      card.scrollIntoView({{ behavior: 'smooth', block: 'center' }});
      card.classList.add('is-highlight');
      setTimeout(() => card.classList.remove('is-highlight'), 1800);
    }});
  }});

  // Click "Show pin" -> scroll to stage and pulse pin
  document.querySelectorAll('[data-jump-pin]').forEach((btn) => {{
    btn.addEventListener('click', () => {{
      if (btn.dataset.jumpVp) setVp(btn.dataset.jumpVp);
      if (pinsToggle && pinsToggle.getAttribute('aria-checked') !== 'true') pinsToggle.click();
      const stage = document.getElementById('sec-stage');
      if (stage) stage.scrollIntoView({{ behavior: 'smooth', block: 'start' }});
      const pin = document.querySelector('[data-pin-id="' + btn.dataset.jumpPin + '"]');
      if (pin) {{
        pin.classList.add('is-pulse');
        setTimeout(() => pin.classList.remove('is-pulse'), 1600);
      }}
    }});
  }});

  // Filter findings
  document.querySelectorAll('[data-filter]').forEach((btn) => {{
    btn.addEventListener('click', () => {{
      const f = btn.dataset.filter;
      expandAllDefects();
      document.querySelectorAll('[data-filter]').forEach((b) => {{
        const on = b === btn;
        b.classList.toggle('is-active', on);
        b.setAttribute('aria-pressed', String(on));
      }});
      document.querySelectorAll('.cs-defect').forEach((card) => {{
        const show =
          f === 'all' ||
          (f === 'ai-tell' && card.dataset.cat === 'ai-tell') ||
          (f === 'quality' && card.dataset.cat === 'quality') ||
          (f === 'phone' && card.dataset.vp === 'phone');
        card.hidden = !show;
      }});
    }});
  }});

  // On-demand CSS selector disclosure
  document.querySelectorAll('[data-toggle-sel]').forEach((btn) => {{
    btn.addEventListener('click', () => {{
      const panel = document.getElementById(btn.dataset.toggleSel || '');
      if (!panel) return;
      const opening = panel.hidden;
      panel.hidden = !opening;
      btn.setAttribute('aria-expanded', String(opening));
      btn.textContent = opening ? 'Hide selector' : 'Selector';
    }});
  }});

  // Copy jump-off buttons
  document.querySelectorAll('[data-copy]').forEach((btn) => {{
    btn.addEventListener('click', async () => {{
      const orig = btn.textContent;
      try {{
        await navigator.clipboard.writeText(btn.dataset.copy || '');
        btn.classList.add('is-copied');
        btn.textContent = 'Copied';
      }} catch {{
        btn.textContent = 'Copy unavailable';
      }}
      setTimeout(() => {{
        btn.classList.remove('is-copied');
        btn.textContent = orig;
      }}, 1400);
    }});
  }});
}})();
</script>
</body>
</html>
"#,
        title_esc = esc_html(&page_title),
        meta_target_html = meta_target
            .as_deref()
            .map(|t| format!("<span class=\"cs-mono cs-meta-item\">{}</span>", esc_html(t)))
            .unwrap_or_default(),
        nav_html = nav_links.join(""),
        copy_all_esc = esc_html(&copy_all_text),
    )
}

fn default_out_path(args: &Args, cwd: &Path) -> PathBuf {
    if let Some(o) = &args.out {
        let p = Path::new(o);
        let abs = if p.is_absolute() {
            p.to_path_buf()
        } else {
            cwd.join(p)
        };
        if abs.is_dir() || o.ends_with('/') {
            return abs.join("critique-sheet.html");
        }
        return abs;
    }
    if is_markdown_snapshot_path(&args.target) {
        let p = Path::new(&args.target);
        let abs = if p.is_absolute() {
            p.to_path_buf()
        } else {
            cwd.join(p)
        };
        return abs.with_extension("html");
    }
    cwd.join(".impeccable").join("critique").join("critique-sheet.html")
}

pub fn run(rest: &[String], io: &mut Io) -> i32 {
    let args = match parse_args(rest) {
        Ok(Some(a)) => a,
        Ok(None) => {
            let _ = write!(io.stdout, "{USAGE}");
            return 0;
        }
        Err(msg) => {
            let _ = write!(io.stderr, "{msg}");
            return 2;
        }
    };

    let cwd = PathBuf::from(&io.cwd);
    let snapshot: Option<CritiqueSnapshot> = if is_markdown_snapshot_path(&args.target) {
        let p = Path::new(&args.target);
        let abs = if p.is_absolute() {
            p.to_path_buf()
        } else {
            cwd.join(p)
        };
        match critique_snapshot::load_snapshot(&abs) {
            Ok(s) => Some(s),
            Err(e) => {
                let _ = writeln!(io.stderr, "{e}");
                return 1;
            }
        }
    } else {
        None
    };

    let capture_url = if let Some(ref snap) = snapshot {
        match resolve_snapshot_viewable_target(snap, args.url.as_deref(), &cwd) {
            Ok(u) => u,
            Err(e) => {
                let _ = writeln!(io.stderr, "{e}");
                return 1;
            }
        }
    } else {
        let target_str = args.url.as_deref().unwrap_or(args.target.as_str());
        match resolve_target_url(target_str, &cwd) {
            Ok(u) => Some(u),
            Err(e) => {
                let _ = writeln!(io.stderr, "{e}");
                return 1;
            }
        }
    };

    let after_url = match args.after.as_deref() {
        Some(a) => match resolve_target_url(a, &cwd) {
            Ok(u) => Some(u),
            Err(e) => {
                let _ = writeln!(io.stderr, "{e}");
                return 1;
            }
        },
        None => None,
    };

    let display_target = snapshot
        .as_ref()
        .map(|s| {
            if !s.target.is_empty() {
                s.target.clone()
            } else {
                sanitize_display_url(&args.target)
            }
        })
        .unwrap_or_else(|| sanitize_display_url(&args.target));

    let ignored_rules = load_ignored_rules(&cwd, &io.env);
    let ignored_set: HashSet<String> = ignored_rules.iter().cloned().collect();

    let mut desktop_cap: Option<ViewportCapture> = None;
    let mut phone_cap: Option<ViewportCapture> = None;
    let mut defects: Vec<SheetDefect> = Vec::new();
    let mut capture_note: Option<String> = None;

    if let Some(ref url) = capture_url {
        let all_local = is_local_target(url)
            && after_url.as_deref().is_none_or(is_local_target);
        let browser_res = if all_local {
            launch_for_target(&io.env, url)
        } else {
            launch(&io.env)
        };
        match browser_res {
            Ok(mut browser) => {
                match capture_viewport_stage(
                    &mut browser,
                    url,
                    after_url.as_deref(),
                    "desktop",
                    DESKTOP_W,
                    DESKTOP_H,
                    &ignored_rules,
                    &ignored_set,
                    1,
                ) {
                    Ok((d_cap, d_defects)) => {
                        let next_id = 1 + d_defects.len();
                        desktop_cap = Some(d_cap);
                        defects.extend(d_defects);
                        if let Ok((p_cap, p_defects)) = capture_viewport_stage(
                            &mut browser,
                            url,
                            after_url.as_deref(),
                            "phone",
                            PHONE_W,
                            PHONE_H,
                            &ignored_rules,
                            &ignored_set,
                            next_id,
                        ) {
                            phone_cap = Some(p_cap);
                            defects.extend(p_defects);
                        }
                    }
                    Err(e) => {
                        if snapshot.is_some() {
                            capture_note = Some(
                                "Rendered from the saved critique report; browser capture could not complete."
                                    .to_string(),
                            );
                        } else {
                            let _ = writeln!(io.stderr, "{e}");
                            return 1;
                        }
                    }
                }
            }
            Err(e) => {
                if snapshot.is_some() {
                    capture_note = Some(
                        "Rendered from the saved critique report; no headless browser was available."
                            .to_string(),
                    );
                } else {
                    let _ = writeln!(io.stderr, "Browser launch failed: {e}");
                    return 1;
                }
            }
        }
    } else if snapshot.is_some() {
        capture_note = Some(
            "Rendered from the saved critique report without browser captures."
                .to_string(),
        );
    }

    // Sort deterministic defects by severity then viewport (desktop before phone), then renumber.
    defects.sort_by(|a, b| {
        severity_rank(&a.severity)
            .cmp(&severity_rank(&b.severity))
            .then_with(|| {
                let va = if a.viewport == "desktop" { 0 } else { 1 };
                let vb = if b.viewport == "desktop" { 0 } else { 1 };
                va.cmp(&vb)
            })
            .then_with(|| a.id.cmp(&b.id))
    });
    for (i, d) in defects.iter_mut().enumerate() {
        d.id = i + 1;
    }

    let html = render_html_sheet(
        &display_target,
        snapshot.as_ref(),
        desktop_cap.as_ref(),
        phone_cap.as_ref(),
        &defects,
        after_url.is_some(),
        capture_note.as_deref(),
    );

    let out_path = default_out_path(&args, &cwd);
    if let Some(parent) = out_path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            let _ = writeln!(
                io.stderr,
                "Failed to create output directory {}: {e}",
                parent.display()
            );
            return 1;
        }
    }
    if let Err(e) = std::fs::write(&out_path, &html) {
        let _ = writeln!(
            io.stderr,
            "Failed to write critique sheet {}: {e}",
            out_path.display()
        );
        return 1;
    }

    let resolved_count = defects.iter().filter(|d| d.after_resolved == Some(true)).count();
    let remaining_count = defects.iter().filter(|d| d.after_resolved == Some(false)).count();

    if args.json {
        let payload = json!({
            "target": display_target,
            "sheet": out_path.display().to_string(),
            "mode": if snapshot.is_some() { "critique-snapshot" } else { "deterministic-only" },
            "hasVisualCapture": desktop_cap.is_some(),
            "healthScore": snapshot.as_ref().and_then(|s| s.total_score),
            "maxScore": snapshot.as_ref().map(|s| s.max_score),
            "priorityIssues": snapshot.as_ref().map(|s| s.priority_issues.len()).unwrap_or(0),
            "detectorFindings": defects.len(),
            "after": after_url.as_ref().map(|_| json!({
                "resolved": resolved_count,
                "remaining": remaining_count,
            })),
        });
        let _ = writeln!(io.stdout, "{}", serde_json::to_string_pretty(&payload).unwrap());
    } else {
        let _ = writeln!(io.stdout, "Visual sheet: {}", out_path.display());
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_snapshot_and_url_flags() {
        let args = parse_args(&[
            "critique.md".into(),
            "--url".into(),
            "http://localhost:4321".into(),
            "--after".into(),
            "after.html".into(),
            "--out".into(),
            "out.html".into(),
            "--json".into(),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(args.target, "critique.md");
        assert_eq!(args.url.as_deref(), Some("http://localhost:4321"));
        assert_eq!(args.after.as_deref(), Some("after.html"));
        assert_eq!(args.out.as_deref(), Some("out.html"));
        assert!(args.json);
    }

    #[test]
    fn generated_kinpaku_sheet_carries_full_critique_and_passes_static_detector_with_zero_findings() {
        let md = r#"---
target: site/pages/index.astro
title: Impeccable Homepage
total_score: 31
max_score: 40
p0_count: 0
p1_count: 1
p2_count: 1
timestamp: 2026-12-15T18:00:00Z
slug: site-pages-index-astro
---
Method: dual-agent (A: design · B: detector)

## Design Health Score

| # | Heuristic | Score | Key Issue |
|---|-----------|-------|-----------|
| 1 | Visibility of System Status | 3/4 | Scroll reveal pops late |
| 6 | Recognition Rather Than Recall | 2/4 | Wheel hides 18 commands |
| **Total** | | **31/40** | **Good** |

## Design Specificity Verdict

**LLM assessment:** Distinctively authored in Paper and Instruments.

## Overall Impression

Confident page with one readability weak spot in the command wheel.

## What's Working

1. Strong chroma-0 paper hierarchy with gold jewelry accents.

## Priority Issues

### [F1 · P1] Command wheel buries off-focus items at 1.4:1 contrast

**Why it matters:** Off-focus commands fail WCAG AA and hide the vocabulary.

**Fix:** Raise off-focus opacity floor to 0.65 so all items clear 4.5:1.

**Suggested command:** `/impeccable polish`

## Persona Red Flags

**Jordan (First-Timer):** Cannot scan the command wheel on first visit.

## Questions to Consider

- Should the Periodic view be the default?
"#;
        let snap = critique_snapshot::parse_snapshot_str(md, "sample.md");
        let html = render_html_sheet(
            "site/pages/index.astro",
            Some(&snap),
            None,
            None,
            &[],
            false,
            Some("Test snapshot without capture."),
        );
        // Must contain full design-director critique sections
        assert!(html.contains("Nielsen's 10 usability heuristics"));
        assert!(html.contains("31"));
        assert!(html.contains("Command wheel buries off-focus items"));
        assert!(html.contains("Copy /impeccable polish"));
        assert!(html.contains("Jordan (First-Timer)"));
        assert!(html.contains("Should the Periodic view be the default?"));
        // Must use Kinpaku tokens and zero serif fonts
        assert!(html.contains("--ks-paper"));
        assert!(html.contains("--ks-kinpaku"));
        assert!(!html.contains("Georgia"));
        assert!(!html.contains("Newsreader"));
        assert!(!html.contains("Fraunces"));

        // Practice what we preach: 0 findings from Impeccable's static HTML detector
        let findings = impeccable_html::detect_html_source(
            &html,
            Path::new("critique-sheet.html"),
            &impeccable_html::DetectHtmlOptions::default(),
        );
        assert!(
            findings.is_empty(),
            "Generated critique sheet must pass static detector with 0 findings, got: {:?}",
            findings.iter().map(|f| (&f.antipattern, &f.snippet)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn shell_single_quote_escapes_embedded_quotes() {
        assert_eq!(shell_single_quote("a'b"), "'a'\\''b'");
    }

    #[test]
    fn blocked_evidence_validity_returns_error_instead_of_clean_pass() {
        let mut ev = Evidence::default();
        ev.validity = Some(impeccable_browser::validity::PageValidity::Blocked {
            kind: impeccable_browser::validity::BlockKind::HttpError,
            evidence: vec!["HTTP 403".to_string()],
        });
        let err = check_evidence_validity("Visual capture (desktop)", &ev).unwrap_err();
        assert!(err.contains("blocked"));
        let ok_ev = Evidence {
            validity: Some(impeccable_browser::validity::PageValidity::Ok),
            ..Evidence::default()
        };
        assert!(check_evidence_validity("Visual capture (desktop)", &ok_ev).is_ok());
    }

    #[test]
    fn page_anchor_rect_wins_over_body_element_rect() {
        let mut extras = serde_json::Map::new();
        extras.insert("selector".to_string(), json!("body"));
        let f = Finding {
            antipattern: "radial-halo".to_string(),
            name: "Radial halo".to_string(),
            severity: "warning".to_string(),
            advisory: None,
            category: Some("ai-tell".to_string()),
            description: "Decorative blur orb".to_string(),
            snippet: "orb".to_string(),
            line: 0.0,
            file: String::new(),
            extras,
        };
        let mut ev = Evidence::default();
        ev.element_rects.insert("body".to_string(), json!([0, 0, 1440, 2400]));
        ev.page_anchors.push(json!({ "rect": [420, 680, 160, 160] }));
        let defects = build_defects_from_evidence(
            "desktop",
            &[f],
            &ev,
            None,
            0.0,
            &HashSet::new(),
            1,
            None,
        );
        assert_eq!(defects.len(), 1);
        assert_eq!(defects[0].rect, Some([420.0, 680.0, 160.0, 160.0]));
    }

    #[test]
    fn after_mode_prioritizes_resolved_findings_beyond_per_viewport_cap() {
        let mut findings = Vec::new();
        let mut after_keys: HashSet<(String, String)> = HashSet::new();
        for i in 0..45 {
            let sel = format!(".row-{i}");
            let mut extras = serde_json::Map::new();
            extras.insert("selector".to_string(), json!(sel));
            findings.push(Finding {
                antipattern: "low-contrast".to_string(),
                name: "Low contrast".to_string(),
                severity: "warning".to_string(),
                advisory: None,
                category: Some("quality".to_string()),
                description: "Contrast below 4.5:1".to_string(),
                snippet: format!("row {i}"),
                line: 0.0,
                file: String::new(),
                extras,
            });
            // Keep first 42 findings still open in `--after`; resolve indices 42..45 (past cap 36)
            if i < 42 {
                after_keys.insert(("low-contrast".to_string(), sel));
            }
        }
        let defects = build_defects_from_evidence(
            "desktop",
            &findings,
            &Evidence::default(),
            None,
            0.0,
            &HashSet::new(),
            1,
            Some(&after_keys),
        );
        assert_eq!(defects.len(), MAX_DEFECTS_PER_VIEWPORT);
        assert_eq!(defects[0].selector, ".row-42");
        assert_eq!(defects[1].selector, ".row-43");
        assert_eq!(defects[2].selector, ".row-44");
    }

    #[test]
    fn headless_snapshot_plus_after_proof_and_rendered_self_check() {
        let tmp = std::env::temp_dir().join(format!("impeccable-cs-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let before_html = tmp.join("before.html");
        let after_html = tmp.join("after.html");
        let snap_md = tmp.join("2026-12-15T18-00-00Z__demo-page.md");
        let out_html = tmp.join("2026-12-15T18-00-00Z__demo-page.html");

        std::fs::write(
            &before_html,
            r#"<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>Demo</title><style>
body{margin:0;font-family:sans-serif;background:#fff;color:#111;padding:24px;}
.faint{color:#d0d0d0;font-size:10px;}
.tiny-btn{width:20px;height:20px;font-size:10px;background:#eee;color:#111;border:0;}
.hero-title{background:linear-gradient(90deg,#7c3aed,#06b6d4);-webkit-background-clip:text;color:transparent;font-size:40px;}
</style></head><body>
<h1 class="hero-title">Welcome to the Future</h1>
<p class="faint">Hard to read low contrast tiny caption text on white paper.</p>
<button class="tiny-btn">Go</button>
</body></html>"#,
        )
        .unwrap();

        std::fs::write(
            &after_html,
            r#"<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>Demo</title><style>
body{margin:0;font-family:sans-serif;background:#f9f9f9;color:#1a1a1a;padding:24px;line-height:1.5;}
.faint{color:#333;font-size:15px;}
.tiny-btn{min-width:48px;min-height:44px;padding:0 16px;font-size:14px;background:#1a1a1a;color:#fff;border:0;border-radius:6px;}
.hero-title{color:#111;font-size:36px;}
</style></head><body>
<h1 class="hero-title">Acoustic Console</h1>
<p class="faint">Clear body copy meeting WCAG AA contrast on neutral paper.</p>
<button class="tiny-btn">Continue</button>
</body></html>"#,
        )
        .unwrap();

        std::fs::write(
            &snap_md,
            r#"---
target: before.html
title: Demo Page
total_score: 22
max_score: 40
p0_count: 0
p1_count: 2
timestamp: 2026-12-15T18-00-00Z
slug: demo-page
---
Method: dual-agent (A: design · B: detector)

## Design Health Score

| # | Heuristic | Score | Key Issue |
|---|-----------|-------|-----------|
| 1 | Visibility of System Status | 3/4 | Clear state |
| 8 | Aesthetic and Minimalist Design | 2/4 | Gradient hero text and low contrast caption |
| **Total** | | **22/40** | **Acceptable** |

## Design Specificity Verdict

**LLM assessment:** Generic AI gradient headline paired with unreadable caption text.

## Priority Issues

### [F1 · P1] Low contrast tiny caption text fails WCAG AA

**Why it matters:** Users cannot read `.faint` at 10px `#d0d0d0` on white.

**Fix:** Raise `.faint` to 15px `#333333`.

**Suggested command:** `/impeccable polish`

## Persona Red Flags

**Sam (Accessibility-dependent):** Fails both contrast and touch-target minimums on `.tiny-btn`.
"#,
        )
        .unwrap();

        let (mut io, out) = Io::captured("", tmp.clone(), impeccable_common::process_env());
        let code = run(
            &[
                snap_md.to_string_lossy().to_string(),
                "--url".into(),
                before_html.to_string_lossy().to_string(),
                "--after".into(),
                after_html.to_string_lossy().to_string(),
                "--json".into(),
            ],
            &mut io,
        );
        let stderr_s = String::from_utf8_lossy(&out.stderr.borrow()).to_string();
        let stdout_s = String::from_utf8_lossy(&out.stdout.borrow()).to_string();
        assert_eq!(code, 0, "stderr: {stderr_s}");
        assert!(out_html.exists(), "should default output alongside snapshot");
        let parsed: Value = serde_json::from_str(&stdout_s).expect("valid json output");
        assert_eq!(parsed["mode"], "critique-snapshot");
        assert_eq!(parsed["hasVisualCapture"], true);
        assert_eq!(parsed["healthScore"], 22);
        assert!(parsed["detectorFindings"].as_u64().unwrap_or(0) >= 2);
        assert!(parsed["after"]["resolved"].as_u64().unwrap_or(0) >= 2);

        let rendered = std::fs::read_to_string(&out_html).unwrap();
        assert!(rendered.contains("data:image/jpeg;base64,"));
        assert!(rendered.contains("Show After"));
        assert!(rendered.contains("Resolved"));
        assert!(rendered.contains("Low contrast tiny caption text fails WCAG AA"));

        // Self-check our own generated sheet in real headless Chrome at 1440px AND 390px!
        let mut browser = launch_for_target(&io.env, &file_url(&out_html)).expect("browser launch");
        let req = EvidenceRequest { screenshot: false, ..Default::default() };
        for (vp_w, vp_h) in [(1440, 900), (390, 844)] {
            let mut opts = ScanOptions::default();
            opts.viewport = Some((vp_w, vp_h));
            let (self_findings, _) = detect_url_evidence(&mut browser, &file_url(&out_html), &opts, "load", 200, &req)
                .expect("self detect");
            assert!(
                self_findings.is_empty(),
                "Generated Kinpaku critique sheet must pass real headless detector at {vp_w}x{vp_h} with 0 findings, got: {:?}",
                self_findings.iter().map(|f| (&f.antipattern, &f.snippet)).collect::<Vec<_>>()
            );
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
