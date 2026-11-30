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
use impeccable_core::instrument::{Options, INSTRUMENTS};
use impeccable_core::instruments::{InstrumentFinding, Mark, MarkRole, Measurement};

const USAGE: &str = "Usage: impeccable measure <instrument> <page or url> [--selector S] [--viewport WxH] [--json] [--overlay out.png]\n";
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
                let ly = (py(*y) - 9.0).clamp(2.0, (img.height as f64 - 20.0).max(2.0));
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
        let path = crop_path(out, i + 1);
        std::fs::write(&path, impeccable_comp::png_io::encode_png(&img, &[])?).map_err(|e| e.to_string())?;
        written.push(path);
        let title = format!("#{} {} {}PX {} {}", i + 1, f.check, f.fix.as_ref().map(|x| x.px).unwrap_or(0.0), f.fix.as_ref().map(|x| x.direction.as_str()).unwrap_or(""), f.group);
        items.push((title, img));
    }
    let sheet = contact_sheet(&items);
    std::fs::write(out, impeccable_comp::png_io::encode_png(&sheet, &[])?).map_err(|e| e.to_string())?;
    written.insert(0, out.to_path_buf());
    Ok(written)
}

fn shown(path: &Path, cwd: &Path) -> String {
    path.strip_prefix(cwd).unwrap_or(path).display().to_string()
}

pub fn run(rest: &[String], io: &mut Io) -> i32 {
    let mut positional: Vec<String> = Vec::new();
    let mut selector: Option<String> = None;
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
    let mut browser = match launch(&io.env) {
        Ok(b) => b,
        Err(e) => {
            io.err(&format!("measure needs Chrome or Chromium and found none: {e}\n"));
            return 1;
        }
    };
    let options = Options { selector };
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
