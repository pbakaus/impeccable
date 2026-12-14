//! `impeccable shot <page> [--viewport WxH[,WxH...]] [--full] [--out <dir>]`:
//! a look at a local page or URL at the sizes it ships at.
//!
//! One PNG per viewport (1440x900 and 390x844 unless `--viewport` names
//! others), named `<W>x<H>.png`, or `<W>x<H>-full.png` for the whole page with
//! `--full`. They go to `--out`, else `.impeccable/shots/` (ignored by git),
//! and each run overwrites the last. It prints one path per line and exits 1
//! when no browser is found or a viewport fails to load, 2 on bad arguments.
//!
//! Hidden experimental flags (not in `--help` until proven):
//! `--view <name>[,<name>...]` renders abstraction views (`boxes`, `guides`,
//! `gaps`, `squint`, `gray`, `notan`, `weight`, `mirror`, or `all`) as
//! `<stem>-<view>.png`. `--sheet` combines the original screenshot and the
//! chosen views into one labelled contact sheet `<stem>-sheet.png`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use impeccable_browser::acquire::{file_url, launch_for_target, parse_viewport, settle};
use impeccable_browser::cdp::{Browser, Viewport};
use impeccable_browser::fullpage;
use impeccable_browser::instruments;
use impeccable_common::Io;
use impeccable_comp::png_io;
use impeccable_comp::raster::Image;
use impeccable_core::browser::dom::Dom;
use impeccable_core::browser::snapshot::SnapshotDom;

use crate::first_viewport::full_page_png;
use crate::shot_views::{self, ViewKind, DEFAULT_SHEET_VIEWS};

const USAGE: &str = "Usage: impeccable shot <page or url> [--viewport WxH[,WxH...]] [--full] [--out <dir>]\n";
const NAV_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_CAPTURE_HEIGHT: f64 = 20000.0;

struct CapturedPage {
    png: Vec<u8>,
    image: Option<Image>,
    dom: Option<SnapshotDom>,
    scale: f64,
}

fn capture(
    browser: &mut Browser,
    url: &str,
    vp: Viewport,
    full: bool,
    need_image: bool,
    need_dom: bool,
) -> Result<CapturedPage, String> {
    let mut page = browser.new_page().map_err(|e| e.message)?;
    let result = (|| {
        page.set_viewport(vp).map_err(|e| e.message)?;
        page.goto(url, "load", NAV_TIMEOUT).map_err(|e| e.message)?;
        settle(&mut page);
        let _ = page.evaluate("window.scrollTo({ left: 0, top: 0, behavior: 'instant' })");
        let dom = if need_dom {
            Some(instruments::capture_instrument_dom(&mut page)?)
        } else {
            None
        };
        if full {
            let shot = fullpage::capture_full_page(&mut page, MAX_CAPTURE_HEIGHT, 90).map_err(|e| e.message)?;
            let rgb = fullpage::decode_jpeg(&shot.jpeg_base64).ok_or("the full-page capture did not decode")?;
            let png = full_page_png(rgb.width(), rgb.height(), rgb.as_raw())?;
            let image = if need_image {
                let rgba: Vec<u8> = rgb.as_raw().chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
                Some(Image { width: rgb.width() as usize, height: rgb.height() as usize, data: rgba })
            } else {
                None
            };
            Ok(CapturedPage { png, image, dom, scale: 1.0 })
        } else {
            let _ = page.evaluate("window.scrollTo({ left: 0, top: 0, behavior: 'instant' })");
            let data = page.screenshot_viewport().map_err(|e| e.message)?;
            let png = base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| e.to_string())?;
            let image = if need_image {
                Some(png_io::decode_png(&png)?.image)
            } else {
                None
            };
            let scale = image
                .as_ref()
                .map(|i| i.width as f64 / vp.width.max(1) as f64)
                .unwrap_or(1.0);
            Ok(CapturedPage { png, image, dom, scale })
        }
    })();
    page.close();
    result
}

/// The path as the caller can use it: relative to the working directory when
/// it sits inside it.
fn shown(path: &Path, cwd: &Path) -> String {
    path.strip_prefix(cwd).unwrap_or(path).display().to_string()
}

pub fn run(rest: &[String], io: &mut Io) -> i32 {
    let mut page: Option<String> = None;
    let mut viewports: Vec<Viewport> = Vec::new();
    let mut full = false;
    let mut out: Option<String> = None;
    let mut views: Vec<ViewKind> = Vec::new();
    let mut sheet = false;
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--full" => full = true,
            "--sheet" => sheet = true,
            "--view" => match it.next() {
                Some(spec) if !spec.trim().is_empty() && !spec.starts_with("--") => {
                    match shot_views::parse_views(spec) {
                        Ok(parsed) => {
                            for v in parsed {
                                if !views.contains(&v) {
                                    views.push(v);
                                }
                            }
                        }
                        Err(e) => {
                            io.err(&format!("{e}\n"));
                            return 2;
                        }
                    }
                }
                _ => {
                    io.err(&format!("--view takes a view name ({})\n", shot_views::valid_view_names()));
                    return 2;
                }
            },
            "--out" => match it.next() {
                Some(dir) if !dir.trim().is_empty() && !dir.starts_with("--") => out = Some(dir.clone()),
                _ => {
                    io.err(USAGE);
                    return 2;
                }
            },
            "--viewport" => {
                let parsed: Option<Vec<Viewport>> =
                    it.next().map(|v| v.split(',').map(parse_viewport).collect()).unwrap_or(None);
                match parsed {
                    Some(v) if v.iter().all(|vp| vp.width > 0 && vp.height > 0) => viewports.extend(v),
                    _ => {
                        io.err("--viewport takes WIDTHxHEIGHT, comma-separated for several, e.g. 1440x900,390x844\n");
                        return 2;
                    }
                }
            }
            "--help" | "-h" => {
                io.out(USAGE);
                return 0;
            }
            v if !v.starts_with("--") && page.is_none() => page = Some(v.to_string()),
            v => {
                io.err(&format!("Unknown argument: {v}\n{USAGE}"));
                return 2;
            }
        }
    }
    let Some(page) = page else {
        io.err(USAGE);
        return 2;
    };
    if sheet && views.is_empty() {
        views = DEFAULT_SHEET_VIEWS.to_vec();
    }
    let url = if page.contains("://") {
        page
    } else {
        match io.cwd.join(&page).canonicalize() {
            Ok(p) => file_url(&p),
            Err(_) => {
                io.err(&format!("No page at {page}\n"));
                return 2;
            }
        }
    };
    if viewports.is_empty() {
        viewports = vec![Viewport { width: 1440, height: 900 }, Viewport { width: 390, height: 844 }];
    }
    let mut browser = match launch_for_target(&io.env, &url) {
        Ok(b) => b,
        Err(e) => {
            io.err(&format!("shot needs Chrome or Chromium and found none: {e}\n"));
            return 1;
        }
    };
    let dir: PathBuf = match &out {
        Some(o) => io.cwd.join(o),
        None => {
            let d = io.cwd.join(".impeccable").join("shots");
            impeccable_common::git::ensure_dir_ignored(&d.to_string_lossy(), &["*"]);
            d
        }
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        browser.close();
        io.err(&format!("Could not create {}: {e}\n", dir.display()));
        return 1;
    }
    let need_image = !views.is_empty() || sheet;
    let need_dom = views.iter().any(|v| v.needs_layout());
    let mut code = 0;
    for vp in viewports {
        let stem = format!("{}x{}{}", vp.width, vp.height, if full { "-full" } else { "" });
        let path = dir.join(format!("{stem}.png"));
        let captured = match capture(&mut browser, &url, vp, full, need_image, need_dom) {
            Ok(c) => c,
            Err(e) => {
                code = 1;
                io.err(&format!("{}x{}: the page did not load: {e}\n", vp.width, vp.height));
                continue;
            }
        };
        if let Err(e) = std::fs::write(&path, &captured.png) {
            code = 1;
            io.err(&format!("{}x{}: could not write {}: {e}\n", vp.width, vp.height, path.display()));
            continue;
        }
        io.out(&format!("{}\n", shown(&path, &io.cwd)));
        if !need_image {
            continue;
        }
        let Some(base_img) = captured.image.as_ref() else {
            continue;
        };
        let dom_ref: Option<&dyn Dom> = captured.dom.as_ref().map(|d| d as &dyn Dom);
        let mut rendered: Vec<(&'static str, Image)> = Vec::new();
        for &kind in &views {
            let view_path = dir.join(format!("{stem}-{}.png", kind.name()));
            match shot_views::render_view(kind, base_img, dom_ref, captured.scale) {
                Ok(img) => match png_io::encode_png(&img, &[]).and_then(|b| std::fs::write(&view_path, b).map_err(|e| e.to_string())) {
                    Ok(()) => {
                        io.out(&format!("{}\n", shown(&view_path, &io.cwd)));
                        if sheet {
                            rendered.push((kind.label(), img));
                        }
                    }
                    Err(e) => {
                        code = 1;
                        io.err(&format!("{}x{} {}: {e}\n", vp.width, vp.height, kind.name()));
                    }
                },
                Err(e) => {
                    code = 1;
                    io.err(&format!("{}x{} {}: {e}\n", vp.width, vp.height, kind.name()));
                }
            }
        }
        if sheet {
            let mut items: Vec<(&str, &Image)> = Vec::with_capacity(1 + rendered.len());
            items.push(("ORIGINAL", base_img));
            for (lbl, img) in &rendered {
                items.push((*lbl, img));
            }
            let sheet_img = impeccable_comp::views::contact_sheet(&items);
            let sheet_path = dir.join(format!("{stem}-sheet.png"));
            match png_io::encode_png(&sheet_img, &[]).and_then(|b| std::fs::write(&sheet_path, b).map_err(|e| e.to_string())) {
                Ok(()) => io.out(&format!("{}\n", shown(&sheet_path, &io.cwd))),
                Err(e) => {
                    code = 1;
                    io.err(&format!("{}x{} sheet: {e}\n", vp.width, vp.height));
                }
            }
        }
    }
    browser.close();
    code
}
