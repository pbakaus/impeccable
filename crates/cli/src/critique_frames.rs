//! Best-effort detached critique frames. No output, receipts, or retries.
use impeccable_account::critiques::{frame_image_request, frame_request, frame_session};
use impeccable_browser::{
    cdp::{Browser, EvalOutcome, Viewport},
    discovery,
};
use impeccable_common::Io;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

/// The service's cap on one frame.
const LIMIT: usize = 1_000_000;
/// The tallest capture taken, as `shot` and the first-screen check cut theirs (the service takes
/// up to 32768).
const MAX_HEIGHT: f64 = 20000.0;
const CONTENT_TYPE: &str = "image/jpeg";
/// Most marks one capture carries; the service refuses more.
const MAX_MARKS: usize = impeccable_context::critique_storage::MAX_MARKS;

/// Scrolls the page a window at a time (two and a half seconds at most), so what loads on scroll
/// is there for the capture, then back to the top.
const SWEEP_JS: &str = r#"(async () => {
  const se = document.scrollingElement || document.documentElement;
  const end = performance.now() + 2500;
  const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
  for (let y = 0; y < Math.min(se.scrollHeight, 32768) && performance.now() < end; y += innerHeight) {
    scrollTo(0, y);
    await pause(120);
  }
  scrollTo(0, 0);
  await pause(300);
  return true;
})()"#;

/// The document rect of each mark's element, `[id, x, y, width, height]`, for a selector that
/// matches exactly one element. The marks arrive as a JSON literal, never as script text, and
/// this runs in an isolated world, so the page's own scripts can neither see the selectors nor
/// stand in for the DOM calls. The walk stops at a second match; all the marks together test
/// 200,000 elements and spend two seconds at most, and `:has()` is skipped, so a huge page or a
/// costly selector can't hold the job.
const MEASURE_JS: &str = r#"((marks) => {
  const out = [];
  let budget = 200000;
  const end = performance.now() + 2000;
  for (const [id, selector] of marks) {
    // A relational :has() can cost a scan of the page per element, so it is never measured. Nor
    // is a selector with an escape or a comment, either of which could spell it another way.
    const plain = selector.toLowerCase();
    if (plain.includes(':has') || plain.includes('\\') || plain.includes('/*')) continue;
    // Tested one element at a time, `:scope` would mean that element; asked of the document,
    // as the report means it, it is the root.
    const asked = selector.replace(/:scope\b/gi, ':root');
    let found = null, many = false;
    try {
      const walk = document.createTreeWalker(document.documentElement, NodeFilter.SHOW_ELEMENT);
      for (let el = walk.currentNode; el; el = walk.nextNode()) {
        if (--budget < 0 || performance.now() > end) return out;
        if (el.matches(asked)) {
          if (found) { many = true; break; }
          found = el;
        }
      }
    } catch (e) { continue; }
    if (!found || many) continue;
    const r = found.getBoundingClientRect();
    out.push([id, r.left + scrollX, r.top + scrollY, r.width, r.height]);
  }
  return out;
})"#;

/// The report's marks the saved critique left for this job, `{"F1": ".hero h1"}`, re-checked here.
fn marks_from_arg(arg: Option<&str>) -> Vec<(String, String)> {
    let parsed = arg.and_then(|a| serde_json::from_str::<Value>(a).ok()).unwrap_or(Value::Null);
    impeccable_context::critique_storage::clean_marks(&parsed)
        .into_iter()
        .filter_map(|(id, sel)| Some((id, sel.as_str()?.to_string())))
        .collect()
}

fn measure(page: &mut impeccable_browser::cdp::Page<'_>, marks: &[(String, String)]) -> Vec<(String, [f64; 4])> {
    let literal = Value::Array(marks.iter().map(|(id, sel)| json!([id, sel])).collect());
    // No isolated world, no boxes: never fall back to the page's own.
    let Ok(world) = page.create_isolated_world() else {
        return Vec::new();
    };
    let Ok(Value::Array(rows)) = page.evaluate_value_in_world(&world, &format!("{MEASURE_JS}({literal})")) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let id = row.get(0)?.as_str()?.to_string();
            let n = |i: usize| row.get(i).and_then(Value::as_f64);
            Some((id, [n(1)?, n(2)?, n(3)?, n(4)?]))
        })
        .collect()
}

/// Whether the page goes on below a capture that kept `kept` pixels of a `taken`-pixel shot of
/// a `document`-pixel-tall page: the fit cut it, the height cap did, or only the first screen
/// was taken. Half a pixel of rounding is not a cut.
fn continues_below(kept: u32, taken: f64, document: f64) -> bool {
    (kept as f64) + 0.5 < taken || taken + 0.5 < document
}

/// Document rects as the service takes them: whole pixels inside a `width` x `height` capture
/// whose left edge is document x `origin_x`, at least 1x1 after the cut, each id once, at most
/// [`MAX_MARKS`]. One bad mark refuses the whole attach, so anything else is left out here.
fn boxes(rects: &[(String, [f64; 4])], origin_x: f64, width: u32, height: u32) -> Vec<Value> {
    let mut seen = std::collections::HashSet::new();
    rects
        .iter()
        .filter(|(id, _)| impeccable_context::critique_storage::is_mark_id(id))
        .filter_map(|(id, [x, y, w, h])| {
            if ![*x, *y, *w, *h, origin_x].iter().all(|v| v.is_finite()) {
                return None;
            }
            let left = x - origin_x;
            let x0 = left.max(0.0).floor();
            let y0 = y.max(0.0).floor();
            let x1 = (left + w).min(width as f64).ceil().min(width as f64);
            let y1 = (y + h).min(height as f64).ceil().min(height as f64);
            if x1 - x0 < 1.0 || y1 - y0 < 1.0 || !seen.insert(id.clone()) {
                return None;
            }
            Some(json!({"id": id, "box": [x0 as u64, y0 as u64, (x1 - x0) as u64, (y1 - y0) as u64]}))
        })
        .take(MAX_MARKS)
        .collect()
}

/// The critiqued page, not another state of it: the same origin, path and query (a query can
/// pick another document, tenant or mode). Only the fragment may differ.
fn same_page(requested: &url::Url, final_url: &str) -> bool {
    url::Url::parse(final_url).is_ok_and(|u| {
        requested.origin() == u.origin() && requested.path() == u.path() && requested.query() == u.query()
    })
}

pub fn run(args: &[String], io: &mut Io) -> i32 {
    let deadline = Instant::now() + Duration::from_secs(30);
    let Some(id) = args
        .first()
        .filter(|s| s.len() == 36 && s.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-'))
    else {
        return 0;
    };
    // Taken first, before any other way out, so the marks file never outlives this job.
    let marks = marks_from_arg(
        impeccable_account::config::Account::from_env(&io.env)
            .ok()
            .and_then(|account| impeccable_account::critiques::take_frame_marks(&account, id))
            .as_deref(),
    );
    let Some(login) = args.get(1).and_then(|s| s.parse::<u64>().ok()) else {
        return 0;
    };
    let Some(url) = args
        .get(2)
        .and_then(|s| url::Url::parse(s).ok())
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
    else {
        return 0;
    };
    // Verify sign-in, opt-outs, and the server-controlled critique-uploads flag before syncing
    // Settings or launching a browser. Signed-out, CI, opted-out, or flag-off runs exit silently
    // with zero network requests.
    let Some(session) = frame_session(io, login, deadline.saturating_duration_since(Instant::now())) else {
        return 0;
    };
    let account = session.account().clone();
    drop(session);
    // Pull account Settings before checking the switch so turning screenshots off in Settings
    // stops capture before any browser opens.
    impeccable_account::uploads::sync_from_server_for_upload(
        io,
        &account,
        None,
        deadline.saturating_duration_since(Instant::now()),
    );
    // Screenshots have their own switch (REN-2530): off, no browser opens and nothing is captured.
    let screenshots = |io: &Io| impeccable_account::uploads::allowed(io, impeccable_account::uploads::Kind::Screenshots, None);
    if !screenshots(io) {
        return 0;
    }
    let Ok(exe) = discovery::find_browser(&io.env) else {
        return 0;
    };
    let no_sandbox = impeccable_browser::acquire::no_sandbox_for_target(&io.env, Some(url.as_str()));
    let Ok(mut browser) = Browser::launch_until(&exe, &[], no_sandbox, deadline) else {
        return 0;
    };
    let mut frames = Vec::new();
    for (viewport, width, height) in [("desktop", 1440, 900), ("phone", 390, 844)] {
        if Instant::now() >= deadline {
            break;
        }
        let Ok(mut page) = browser.new_page() else {
            break;
        };
        let capture = (|| {
            page.set_viewport(Viewport { width, height }).ok()?;
            page.goto(
                url.as_str(),
                "load",
                deadline.saturating_duration_since(Instant::now()),
            )
            .ok()?;
            // An error page is not the page: only a successful document is kept.
            let status = page.main_document_response()?["status"].as_f64()?;
            if !(200.0..300.0).contains(&status) {
                return None;
            }
            // Check after load and again after capture, so late redirects are dropped too.
            let location = |page: &mut impeccable_browser::cdp::Page<'_>| match page
                .evaluate("location.href")
                .ok()?
            {
                EvalOutcome::Value(v) => v.as_str().map(str::to_owned),
                _ => None,
            };
            if !same_page(&url, &location(&mut page)?) {
                return None;
            }
            // The page as a visitor sees it once past the banners, with what loads on scroll
            // loaded. Best-effort: a hide or sweep that fails leaves the page as it is.
            let hide = |page: &mut impeccable_browser::cdp::Page<'_>| {
                let _ = page.evaluate(&impeccable_browser::consent::hide_js());
                let _ = page.evaluate(&impeccable_browser::overlays::hide_js());
            };
            hide(&mut page);
            let _ = page.evaluate(SWEEP_JS);
            hide(&mut page);
            let full = impeccable_browser::fullpage::capture_full_page(&mut page, MAX_HEIGHT, 80)
                .ok()
                .and_then(|shot| {
                    let (bytes, kept) = impeccable_browser::fullpage::fit_jpeg(&shot.jpeg_base64, LIMIT, height)?;
                    Some((shot, bytes, kept))
                });
            let frame = match full {
                Some((shot, bytes, kept)) => {
                    // Boxes from this same load, so they sit where the pixels are. A capture
                    // stitched from an inner scroller's tiles has no single document to measure;
                    // a document stitched from viewport tiles keeps document coordinates.
                    let rects = if marks.is_empty() || shot.inner_scroller {
                        Vec::new()
                    } else {
                        measure(&mut page, &marks)
                    };
                    let w = shot.width.round().max(1.0) as u32;
                    let cut = continues_below(kept, shot.height, shot.document_height);
                    (w, kept, bytes, boxes(&rects, shot.origin_x, w, kept), cut)
                }
                // A page the full-page capture can't take, or can't fit, still gets the first
                // screen it got before, measured from the top.
                None => {
                    let _ = page.evaluate("scrollTo(0, 0)");
                    let b64 = page.screenshot_viewport_jpeg(80).ok()?;
                    let (bytes, kept) = impeccable_browser::fullpage::fit_jpeg(&b64, LIMIT, height)?;
                    let rects = if marks.is_empty() { Vec::new() } else { measure(&mut page, &marks) };
                    let document = match page.evaluate("(document.scrollingElement || document.documentElement).scrollHeight") {
                        Ok(EvalOutcome::Value(v)) => v.as_f64().unwrap_or(0.0),
                        _ => 0.0,
                    };
                    let cut = continues_below(kept, height as f64, document);
                    (width, kept, bytes, boxes(&rects, 0.0, width, kept), cut)
                }
            };
            if !same_page(&url, &location(&mut page)?) {
                return None;
            }
            Some(frame)
        })();
        page.close();
        if let Some((w, h, bytes, marks, cut)) = capture {
            frames.push((viewport, w, h, bytes, marks, cut));
        }
    }
    // Drop kills the owned browser immediately; graceful close can wait five seconds.
    drop(browser);
    // Switched off while the pages were captured: nothing leaves.
    if frames.is_empty() || Instant::now() >= deadline || !screenshots(io) {
        return 0;
    }
    let id = id.clone();
    let mut metadata = serde_json::Map::new();
    if let Some(label) = args.get(3) {
        metadata.insert("title".into(), label.clone().into());
    }
    impeccable_context::critique_storage::clean_report_metadata(&mut metadata);
    let label = metadata.get("title").cloned();
    // DNS in the shared HTTP stack is synchronous. Keep it off the worker's
    // main thread so even a stuck resolver cannot extend the job's lifetime.
    // Every request rechecks the sign-in and consent under the upload lock.
    let (cwd, env) = (io.cwd.clone(), io.env.clone());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (io, _) = Io::captured("", cwd, env);
        let left = || {
            deadline
                .checked_duration_since(Instant::now())
                .filter(|d| !d.is_zero())
        };
        let mut captures = Vec::new();
        for (viewport, width, height, bytes, marks, cut) in frames {
            let Some(wait) = left() else { break };
            let hash = format!("{:x}", Sha256::digest(&bytes));
            let Some(reserved) = frame_request(&io, login, wait, |client, token| {
                client.post_json(
                    &format!("{}/cli/v1/critiques/captures", client.origin()),
                    token,
                    json!({"sha256": hash, "bytes": bytes.len(), "contentType": CONTENT_TYPE}),
                )
            }) else {
                return;
            };
            let reserved = match reserved {
                Ok(v) => v,
                Err(e) if e.status() == Some(429) => return,
                Err(_) => continue,
            };
            let Some(key) = reserved["key"].as_str() else {
                continue;
            };
            if let Some(upload) = reserved.get("uploadUrl") {
                let Some(upload) = upload.as_str() else {
                    continue;
                };
                let Some(wait) = left() else { break };
                match frame_image_request(&io, login, wait, |client, token| client.post_capture(upload, token, CONTENT_TYPE, &bytes)) {
                    None => return,
                    Some(Ok(v)) if v["key"].as_str() == Some(key) => {}
                    Some(Err(e)) if e.status() == Some(429) => return,
                    Some(_) => continue,
                }
            }
            let mut frame =
                json!({"key": key, "viewport": viewport, "width": width, "height": height});
            if let Some(label) = &label {
                frame["label"] = label.clone();
            }
            if !marks.is_empty() {
                frame["marks"] = Value::Array(marks);
            }
            // Only when the page goes on below the picture; the service refuses `false`.
            if cut {
                frame["cut"] = true.into();
            }
            captures.push(frame);
        }
        if !captures.is_empty() {
            let attach = |captures: &[Value], wait| {
                frame_request(&io, login, wait, |client, token| {
                    client.post_json(
                        &format!("{}/cli/v1/critiques/{id}/captures", client.origin()),
                        token,
                        json!({"captures": captures}),
                    )
                })
            };
            if let Some(wait) = left() {
                // A service that refuses the marks still takes the screenshots: once more without them.
                let refused = matches!(attach(&captures, wait), Some(Err(ref e)) if e.status() == Some(400));
                if refused && captures.iter().any(|c| c.get("marks").is_some()) {
                    for c in captures.iter_mut() {
                        if let Some(c) = c.as_object_mut() {
                            c.remove("marks");
                        }
                    }
                    if let Some(wait) = left() {
                        let _ = attach(&captures, wait);
                    }
                }
            }
        }
        let _ = tx.send(());
    });
    let _ = rx.recv_timeout(deadline.saturating_duration_since(Instant::now()));
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boxes_are_whole_pixels_inside_the_capture() {
        let r = |id: &str, b: [f64; 4]| (id.to_string(), b);
        let rects = vec![
            r("F1", [10.4, 20.6, 100.2, 30.1]),
            r("F2", [-50.0, -10.0, 80.0, 40.0]),
            r("F3", [1430.0, 890.0, 100.0, 100.0]),
            r("F4", [2000.0, 10.0, 50.0, 50.0]),
            r("F5", [10.0, 1000.0, 50.0, 50.0]),
            r("F6", [10.0, 10.0, 0.0, 10.0]),
            r("F1", [0.0, 0.0, 5.0, 5.0]),
            r("f7", [0.0, 0.0, 5.0, 5.0]),
            r("F8", [f64::NAN, 0.0, 5.0, 5.0]),
        ];
        let got = boxes(&rects, 0.0, 1440, 900);
        assert_eq!(
            Value::Array(got),
            json!([
                {"id": "F1", "box": [10, 20, 101, 31]},
                {"id": "F2", "box": [0, 0, 30, 30]},
                {"id": "F3", "box": [1430, 890, 10, 10]}
            ])
        );
        // A right-to-left page's image starts left of document x 0.
        assert_eq!(Value::Array(boxes(&[r("A1", [-100.0, 0.0, 50.0, 10.0])], -200.0, 1440, 900)), json!([{"id": "A1", "box": [100, 0, 50, 10]}]));
        let many: Vec<_> = (1..=30).map(|n| r(&format!("F{n}"), [0.0, 0.0, 10.0, 10.0])).collect();
        assert_eq!(boxes(&many, 0.0, 100, 100).len(), MAX_MARKS);
    }

    #[test]
    fn a_capture_is_cut_only_when_the_page_goes_on_below_it() {
        assert!(!continues_below(2600, 2600.0, 2600.0));
        assert!(!continues_below(2600, 2600.4, 2600.3));
        assert!(continues_below(4900, 14317.0, 14317.0), "the fit cut it");
        assert!(continues_below(20000, 20000.0, 31000.0), "the height cap cut it");
        assert!(continues_below(900, 900.0, 2600.0), "only the first screen");
        assert!(!continues_below(900, 900.0, 640.0), "a short page fits its first screen");
    }

    #[test]
    fn marks_arg_is_rechecked() {
        assert_eq!(marks_from_arg(Some(r#"{"F1":".a","x":".b","F2":""}"#)), vec![("F1".to_string(), ".a".to_string())]);
        assert!(marks_from_arg(Some("not json")).is_empty());
        assert!(marks_from_arg(None).is_empty());
    }

    #[test]
    fn redirects_must_keep_origin_path_and_query() {
        let requested = url::Url::parse("https://example.com/pricing?old#one").unwrap();
        assert!(same_page(&requested, "https://example.com/pricing?old#two"));
        for other in [
            "https://example.com/pricing?new#one",
            "https://example.com/pricing#one",
            "https://example.com/pricing?old&view=private",
            "https://example.com/login",
            "http://example.com/pricing",
            "https://other.com/pricing",
        ] {
            assert!(!same_page(&requested, other));
        }
    }
}
