//! `impeccable measure <instrument> <page or url> [--selector S]
//! [--viewport WxH] [--json] [--overlay out.png]`: run an instrument over a
//! rendered page. Hidden: not in `--help` and not in the skill text until an
//! instrument is proven.
//!
//! Prints one line per finding, or the measurement in the shared instrument
//! schema with `--json`. `--overlay out.png` writes one magnified crop per
//! finding (`out-01.png`, ...) with its marks drawn, and `out.png`, a sheet
//! of them all. Exits 0 when it measured (findings are measurements, not a
//! verdict), 1 when no browser was found or the page did not load, 2 on bad
//! arguments.

use std::path::{Path, PathBuf};
use std::time::Duration;

use impeccable_browser::acquire::{launch, parse_viewport, resolve_page, settle};
use impeccable_browser::cdp::Viewport;
use impeccable_browser::instruments;
use impeccable_comp::raster::{self, Image};
use impeccable_common::Io;
use impeccable_context::design_parser::parse_design_md;
use impeccable_core::instrument::rhythm::parse_design_spacing_tokens;
use impeccable_core::instrument::{Options, INSTRUMENTS};
use impeccable_core::instruments::{Crop, DocRect, InstrumentFinding, Mark, MarkRole, Measurement, Subject};

const USAGE: &str = "Usage: impeccable measure <instrument> <page or url> [--selector S] [--design path] [--viewport WxH] [--json] [--overlay out.png]\n";
const NAV_TIMEOUT: Duration = Duration::from_secs(30);

fn colour(role: MarkRole) -> [f64; 4] {
    match role {
        MarkRole::Subject => [229.0, 72.0, 77.0, 255.0],
        MarkRole::Anchor => [0.0, 145.0, 255.0, 255.0],
        MarkRole::Delta => [255.0, 178.0, 36.0, 255.0],
        MarkRole::Guide => [140.0, 140.0, 150.0, 255.0],
    }
}

/// Draw a finding's marks onto its crop. Marks are in document CSS px; the
/// crop's pixels are `(doc - crop origin) * scale`.
pub fn draw_marks(img: &mut Image, f: &InstrumentFinding) {
    let (ox, oy, s) = (f.crop.rect.x, f.crop.rect.y, f.crop.scale);
    let px = |x: f64| (x - ox) * s;
    let py = |y: f64| (y - oy) * s;
    // Boxes first, faint, so the lines read over them.
    for m in &f.marks {
        if let Mark::Box { rect, role } = m {
            let mut c = colour(*role);
            c[3] = 150.0;
            raster::stroke_rect(img, px(rect.x), py(rect.y), rect.w * s, rect.h * s, c, 1.0);
        }
    }
    for m in &f.marks {
        match m {
            Mark::Line { x1, y1, x2, y2, role } => {
                let c = colour(*role);
                let t = if *role == MarkRole::Delta { 4.0 } else { 2.0 };
                if (x1 - x2).abs() < 1e-6 {
                    let (a, b) = (py(y1.min(*y2)), py(y1.max(*y2)));
                    raster::fill_rect(img, px(*x1) - t / 2.0, a, t, (b - a).max(1.0), c);
                } else {
                    let (a, b) = (px(x1.min(*x2)), px(x1.max(*x2)));
                    raster::fill_rect(img, a, py(*y1) - t / 2.0, (b - a).max(1.0), t, c);
                }
            }
            Mark::Label { x, y, text, role } => {
                let bg = [20.0, 20.0, 24.0, 230.0];
                let w = raster::text_width(text, 2.0) + 8.0;
                let lx = px(*x).min(img.width as f64 - w - 2.0).max(2.0);
                let ly = py(*y).clamp(2.0, (img.height as f64 - 20.0).max(2.0));
                raster::draw_label(img, text, lx, ly, colour(*role), bg, 2.0, 4.0);
            }
            Mark::Box { .. } => {}
        }
    }
}

/// One sheet of every crop, each under a one-line header.
fn contact_sheet(items: &[(String, Image)]) -> Image {
    let pad = 16.0;
    let head = 30.0;
    let width = items.iter().map(|(_, i)| i.width).max().unwrap_or(200).max(480) as f64 + pad * 2.0;
    let height: f64 = items.iter().map(|(_, i)| i.height as f64 + head + pad).sum::<f64>() + pad;
    let mut sheet = raster::create_image(width as usize, height.max(1.0) as usize, [246, 246, 248, 255]);
    let mut y = pad;
    for (title, img) in items {
        raster::draw_text(&mut sheet, title, pad, y + 6.0, [30.0, 30.0, 36.0, 255.0], 2.0);
        y += head;
        raster::blit(&mut sheet, img, pad, y);
        raster::stroke_rect(&mut sheet, pad - 1.0, y - 1.0, img.width as f64 + 2.0, img.height as f64 + 2.0, [200.0, 200.0, 208.0, 255.0], 1.0);
        y += img.height as f64 + pad;
    }
    sheet
}

/// `out.png` -> `out-03.png`.
fn crop_path(out: &Path, n: usize) -> PathBuf {
    let stem = out.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "overlay".into());
    out.with_file_name(format!("{stem}-{n:02}.png"))
}

/// Sanitize text to characters the 5x7 bitmap font draws cleanly.
fn bitmap_clean(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        let mapped: &str = match ch {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | ':' | '-' | '/' | '%' | '(' | ')' | '#' | '_' | '=' | '+' | ',' => {
                out.push(ch);
                prev_space = false;
                continue;
            }
            '\u{2212}' | '\u{2013}' | '\u{2014}' | '\u{00b7}' | '\u{2022}' => "-",
            '\u{2026}' => "...",
            '\u{2192}' => "->",
            _ => " ",
        };
        if mapped == " " {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push_str(mapped);
            prev_space = false;
        }
    }
    out.trim().to_string()
}

fn short_name(s: &Subject) -> String {
    let base = bitmap_clean(&s.label);
    let generic = matches!(base.to_ascii_lowercase().as_str(), "" | "svg" | "span" | "i" | "div" | "td" | "th" | "img" | "a" | "button");
    if generic {
        let sel_tail = s.selector.rsplit('>').next().unwrap_or(&s.selector).trim();
        let clean_sel = bitmap_clean(sel_tail);
        if !clean_sel.is_empty() {
            return format!("{clean_sel} ({})", s.kind);
        }
        return format!("{} ({})", if base.is_empty() { "element" } else { &base }, s.kind);
    }
    base
}

fn truncate_for_width(text: &str, max_px: f64, scale: f64) -> String {
    let max_chars = (max_px / (6.0 * scale)).floor().max(8.0) as usize;
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(3);
    format!("{}...", text.chars().take(keep).collect::<String>())
}

fn context_rect_for(crop: DocRect, doc_w: f64, doc_h: f64) -> DocRect {
    let dw = doc_w.max(crop.x + crop.w).max(1.0);
    let dh = doc_h.max(crop.y + crop.h).max(1.0);
    let w = (crop.w * 2.8).max(520.0).min(dw);
    let h = (crop.h * 2.8).max(240.0).min(dh);
    let cx = crop.x + crop.w / 2.0;
    let cy = crop.y + crop.h / 2.0;
    let x = (cx - w / 2.0).clamp(0.0, (dw - w).max(0.0));
    let y = (cy - h / 2.0).clamp(0.0, (dh - h).max(0.0));
    DocRect { x, y, w, h }
}

/// Frame a marked crop with a top strip naming both elements and a small
/// unzoomed (1x) context thumbnail showing where the crop sits on the page.
fn frame_crop(crop_img: &Image, ctx_img: Option<&Image>, f: &InstrumentFinding) -> Image {
    let strip_h = 54usize;
    let bg = [24, 26, 32, 255];
    let divider = [52, 56, 68, 255];
    let panel_bg = [18, 20, 25, 255];
    let wide_crop = crop_img.width as f64 / (crop_img.height.max(1) as f64) >= 1.5;

    let (body_w, body_h, ctx_pos, fitted_ctx) = match ctx_img {
        Some(ci) if wide_crop => {
            let target_w = crop_img.width.max(540);
            let fit = raster::fit(ci, (target_w - 16) as f64, 200.0, false);
            let ctx_h = fit.height + 30;
            let bw = target_w;
            let bh = crop_img.height + 1 + ctx_h;
            (bw, bh, Some((8usize, crop_img.height + 24)), Some(fit))
        }
        Some(ci) => {
            let side_w = 276usize;
            let max_h = (crop_img.height.saturating_sub(32)).max(160);
            let fit = raster::fit(ci, (side_w - 16) as f64, max_h as f64, false);
            let bw = (crop_img.width + 1 + side_w).max(540);
            let bh = crop_img.height.max(fit.height + 34);
            (bw, bh, Some((crop_img.width + 9, 26usize)), Some(fit))
        }
        None => (crop_img.width.max(540), crop_img.height, None, None),
    };

    let mut out = raster::create_image(body_w, strip_h + body_h, panel_bg);
    // Top context strip.
    raster::fill_rect(&mut out, 0.0, 0.0, body_w as f64, strip_h as f64, [24.0, 26.0, 32.0, 255.0]);
    raster::fill_rect(&mut out, 0.0, (strip_h - 1) as f64, body_w as f64, 1.0, [52.0, 56.0, 68.0, 255.0]);

    let text_x = 26.0;
    let max_text_w = (body_w as f64) - text_x - 12.0;
    let move_label = format!("MOVE: {}", short_name(&f.subject));
    let meet_label = match &f.anchor {
        Some(a) => format!("MEET: {}", short_name(a)),
        None => "MEET: ANCHOR".into(),
    };
    let move_line = truncate_for_width(&move_label, max_text_w, 2.0);
    let meet_line = truncate_for_width(&meet_label, max_text_w, 2.0);

    // Red swatch + subject line.
    raster::fill_rect(&mut out, 10.0, 10.0, 10.0, 10.0, colour(MarkRole::Subject));
    raster::draw_text(&mut out, &move_line, text_x, 8.0, [240.0, 242.0, 246.0, 255.0], 2.0);
    // Blue swatch + anchor line.
    raster::fill_rect(&mut out, 10.0, 33.0, 10.0, 10.0, colour(MarkRole::Anchor));
    raster::draw_text(&mut out, &meet_line, text_x, 31.0, [196.0, 204.0, 218.0, 255.0], 2.0);

    // Magnified crop with marks.
    raster::blit(&mut out, crop_img, 0.0, strip_h as f64);

    // Unzoomed context thumbnail with highlight box.
    if let (Some((cx, cy)), Some(fit)) = (ctx_pos, fitted_ctx) {
        if wide_crop {
            raster::fill_rect(&mut out, 0.0, (strip_h + crop_img.height) as f64, body_w as f64, 1.0, [divider[0] as f64, divider[1] as f64, divider[2] as f64, 255.0]);
            raster::draw_text(&mut out, "CONTEXT 1X", cx as f64, (strip_h + crop_img.height + 7) as f64, [156.0, 162.0, 176.0, 255.0], 1.5);
        } else {
            raster::fill_rect(&mut out, crop_img.width as f64, strip_h as f64, 1.0, body_h as f64, [divider[0] as f64, divider[1] as f64, divider[2] as f64, 255.0]);
            raster::draw_text(&mut out, "CONTEXT 1X", cx as f64, (strip_h + 8) as f64, [156.0, 162.0, 176.0, 255.0], 1.5);
        }
        raster::blit(&mut out, &fit, cx as f64, (strip_h + cy) as f64);
        raster::stroke_rect(&mut out, (cx as f64) - 1.0, (strip_h + cy) as f64 - 1.0, fit.width as f64 + 2.0, fit.height as f64 + 2.0, [bg[0] as f64 + 40.0, bg[1] as f64 + 42.0, bg[2] as f64 + 48.0, 255.0], 1.0);
    }
    out
}

fn write_overlay(page: &mut impeccable_browser::cdp::Page<'_>, m: &Measurement, out: &Path) -> Result<Vec<PathBuf>, String> {
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    }
    let mut written = Vec::new();
    let mut items = Vec::new();
    for (i, f) in m.findings.iter().enumerate() {
        let png = instruments::crop_png(page, &f.crop)?;
        let mut img = impeccable_comp::png_io::decode_png(&png)?.image;
        draw_marks(&mut img, f);
        let ctx_rect = context_rect_for(f.crop.rect, m.target.document.w, m.target.document.h);
        let ctx_crop = Crop { rect: ctx_rect, scale: 1.0 };
        let ctx_img = instruments::crop_png(page, &ctx_crop)
            .ok()
            .and_then(|bytes| impeccable_comp::png_io::decode_png(&bytes).ok())
            .map(|d| {
                let mut c = d.image;
                let hx = f.crop.rect.x - ctx_rect.x;
                let hy = f.crop.rect.y - ctx_rect.y;
                raster::stroke_rect(&mut c, hx, hy, f.crop.rect.w, f.crop.rect.h, colour(MarkRole::Delta), 2.0);
                c
            });
        let framed = frame_crop(&img, ctx_img.as_ref(), f);
        let path = crop_path(out, i + 1);
        std::fs::write(&path, impeccable_comp::png_io::encode_png(&framed, &[])?).map_err(|e| e.to_string())?;
        written.push(path);
        let title = format!("#{} {} {}PX {} {}", i + 1, f.check, f.fix.as_ref().map(|x| x.px).unwrap_or(0.0), f.fix.as_ref().map(|x| x.direction.as_str()).unwrap_or(""), f.group);
        items.push((title, framed));
    }
    let sheet = contact_sheet(&items);
    std::fs::write(out, impeccable_comp::png_io::encode_png(&sheet, &[])?).map_err(|e| e.to_string())?;
    written.insert(0, out.to_path_buf());
    Ok(written)
}

fn shown(path: &Path, cwd: &Path) -> String {
    path.strip_prefix(cwd).unwrap_or(path).display().to_string()
}

fn resolve_design_md_for_target(page_arg: &str, cwd: &Path) -> Option<PathBuf> {
    // Check beside a local file target (and its parent if inside dist/).
    if !page_arg.starts_with("http://") && !page_arg.starts_with("https://") && !page_arg.starts_with("file://") {
        let p = PathBuf::from(page_arg);
        let abs = if p.is_absolute() { p } else { cwd.join(p) };
        if let Some(dir) = abs.parent() {
            let direct = dir.join("DESIGN.md");
            if direct.is_file() {
                return Some(direct);
            }
            if dir.file_name().and_then(|n| n.to_str()) == Some("dist") {
                if let Some(up) = dir.parent() {
                    let parent_dm = up.join("DESIGN.md");
                    if parent_dm.is_file() {
                        return Some(parent_dm);
                    }
                }
            }
        }
    }
    if page_arg.starts_with("http://") || page_arg.starts_with("https://") {
        let cwd_dm = cwd.join("DESIGN.md");
        return cwd_dm.is_file().then_some(cwd_dm);
    }
    None
}

fn load_design_spacing_scale(
    page_arg: &str,
    cwd: &Path,
    explicit: Option<&str>,
    viewport_w: f64,
) -> Result<(Vec<f64>, Option<String>), String> {
    let path = match explicit {
        Some(p) => {
            let pb = PathBuf::from(p);
            let abs = if pb.is_absolute() { pb } else { cwd.join(pb) };
            if !abs.is_file() {
                return Err(format!("--design file not found: {p}"));
            }
            abs
        }
        None => match resolve_design_md_for_target(page_arg, cwd) {
            Some(p) => p,
            None => return Ok((Vec::new(), None)),
        },
    };
    let body = match std::fs::read_to_string(&path) {
        Ok(b) => b,
        Err(e) => {
            if explicit.is_some() {
                return Err(format!("--design: cannot read {}: {e}", path.display()));
            }
            return Ok((Vec::new(), None));
        }
    };
    let Some(fm) = parse_design_md(&body).frontmatter else {
        return Ok((Vec::new(), None));
    };
    let Some(spacing) = fm.get("spacing").and_then(|v| v.as_object()) else {
        return Ok((Vec::new(), None));
    };
    let pairs: Vec<(&str, &str)> = spacing
        .iter()
        .filter_map(|(k, v)| v.as_str().map(|s| (k.as_str(), s)))
        .collect();
    let stops = parse_design_spacing_tokens(pairs, 16.0, viewport_w);
    if stops.len() >= 3 {
        Ok((stops, Some("DESIGN.md".to_string())))
    } else {
        Ok((Vec::new(), None))
    }
}

pub fn run(rest: &[String], io: &mut Io) -> i32 {
    let mut positional: Vec<String> = Vec::new();
    let mut selector: Option<String> = None;
    let mut design: Option<String> = None;
    let mut viewport = Viewport { width: 1440, height: 900 };
    let mut json = false;
    let mut overlay: Option<String> = None;
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => json = true,
            "--selector" => match it.next() {
                Some(s) if !s.trim().is_empty() => selector = Some(s.clone()),
                _ => {
                    io.err(USAGE);
                    return 2;
                }
            },
            "--design" => match it.next() {
                Some(s) if !s.trim().is_empty() && !s.starts_with("--") => design = Some(s.clone()),
                _ => {
                    io.err(USAGE);
                    return 2;
                }
            },
            "--overlay" => match it.next() {
                Some(s) if !s.trim().is_empty() && !s.starts_with("--") => overlay = Some(s.clone()),
                _ => {
                    io.err(USAGE);
                    return 2;
                }
            },
            "--viewport" => match it.next().and_then(|v| parse_viewport(v)) {
                Some(v) if v.width > 0 && v.height > 0 => viewport = v,
                _ => {
                    io.err("--viewport takes WIDTHxHEIGHT, e.g. 1440x900\n");
                    return 2;
                }
            },
            "--help" | "-h" => {
                io.out(USAGE);
                return 0;
            }
            v if !v.starts_with("--") && positional.len() < 2 => positional.push(v.to_string()),
            v => {
                io.err(&format!("Unknown argument: {v}\n{USAGE}"));
                return 2;
            }
        }
    }
    let [name, page_arg] = match positional.as_slice() {
        [a, b] => [a.clone(), b.clone()],
        _ => {
            io.err(USAGE);
            return 2;
        }
    };
    if !INSTRUMENTS.contains(&name.as_str()) {
        io.err(&format!("No instrument named {name}. Instruments: {}\n", INSTRUMENTS.join(", ")));
        return 2;
    }
    let url = match resolve_page(&page_arg, &io.cwd) {
        Ok(u) => u,
        Err(e) => {
            io.err(&format!("{e}\n"));
            return 2;
        }
    };
    let (spacing_scale, spacing_source) = if name == "rhythm" {
        match load_design_spacing_scale(&page_arg, &io.cwd, design.as_deref(), viewport.width as f64) {
            Ok(v) => v,
            Err(e) => {
                io.err(&format!("{e}\n"));
                return 2;
            }
        }
    } else {
        (Vec::new(), None)
    };
    let mut browser = match launch(&io.env) {
        Ok(b) => b,
        Err(e) => {
            io.err(&format!("measure needs Chrome or Chromium and found none: {e}\n"));
            return 1;
        }
    };
    let options = Options { selector, spacing_scale, spacing_source };
    let result = (|| -> Result<(Measurement, Vec<PathBuf>), String> {
        let mut page = browser.new_page().map_err(|e| e.message)?;
        let r = (|| {
            page.set_viewport(viewport).map_err(|e| e.message)?;
            page.goto(&url, "load", NAV_TIMEOUT).map_err(|e| e.message)?;
            settle(&mut page);
            let m = instruments::measure(&mut page, &url, &name, &options)?;
            let files = match &overlay {
                Some(o) => write_overlay(&mut page, &m, &io.cwd.join(o))?,
                None => Vec::new(),
            };
            Ok((m, files))
        })();
        page.close();
        r
    })();
    browser.close();
    let (m, files) = match result {
        Ok(x) => x,
        Err(e) => {
            io.err(&format!("measure {name}: {e}\n"));
            return 1;
        }
    };
    if json {
        io.out(&format!("{}\n", serde_json::to_string_pretty(&m).unwrap_or_default()));
        for f in &files {
            io.err(&format!("{}\n", shown(f, &io.cwd)));
        }
        return 0;
    }
    let considered: usize = m.stats.considered.iter().map(|(_, n)| n).sum();
    io.out(&format!(
        "{} {}x{}: {} finding{} over {} elements, {} related pairs\n",
        m.instrument,
        viewport.width,
        viewport.height,
        m.findings.len(),
        if m.findings.len() == 1 { "" } else { "s" },
        considered,
        m.stats.pairs_compared
    ));
    for (i, f) in m.findings.iter().enumerate() {
        io.out(&format!("{:>3}. [{}] {} {}\n     {}\n", i + 1, f.group, f.check, f.summary, f.why));
    }
    for f in &files {
        io.out(&format!("{}\n", shown(f, &io.cwd)));
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_design_md_does_not_leak_cwd_onto_external_local_file() {
        let base = std::env::temp_dir().join(format!("impeccable-measure-dm-{}", std::process::id()));
        let cwd = base.join("cwd-with-design");
        let ext = base.join("other-site");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(cwd.join("DESIGN.md"), "---\nspacing:\n  a: 4px\n  b: 8px\n  c: 16px\n---\n").unwrap();
        let page = ext.join("index.html");
        std::fs::write(&page, "<p>hi</p>").unwrap();

        assert_eq!(resolve_design_md_for_target(&page.to_string_lossy(), &cwd), None);
        assert_eq!(
            resolve_design_md_for_target("http://127.0.0.1:8000/", &cwd),
            Some(cwd.join("DESIGN.md"))
        );
        assert!(load_design_spacing_scale(&page.to_string_lossy(), &cwd, Some("missing.md"), 1440.0).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }
}
