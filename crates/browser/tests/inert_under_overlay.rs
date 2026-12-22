//! Non-dialog `inert` subtrees buried under opaque overlays must not be scored
//! by `text-occlusion`, `nested-cards`, or `cramped-padding`, while uncovered,
//! translucent, live, overflowing, or stacking-escaped twins keep their
//! findings. Skips cleanly when no browser is installed.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};

use impeccable_browser::BrowserEngine;
use impeccable_detect::engines::{ScanOptions, UrlEngine};

const FIXTURE: &str = "inert-under-overlay.html";

fn fixture_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/antipatterns")
        .join(FIXTURE)
}

fn serve() -> u16 {
    let body = std::fs::read(fixture_path()).expect("read inert-under-overlay fixture");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let body = body.clone();
            std::thread::spawn(move || handle(stream, &body));
        }
    });
    port
}

fn handle(mut stream: TcpStream, fixture_body: &[u8]) {
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf).unwrap_or(0);
    let request = String::from_utf8_lossy(&buf[..n]);
    let path = request
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("/");
    if path == format!("/{FIXTURE}") {
        let head = format!(
            "HTTP/1.0 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            fixture_body.len()
        );
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(fixture_body);
    } else {
        let _ = stream.write_all(b"HTTP/1.0 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    }
}

fn engine() -> Option<BrowserEngine> {
    let env: HashMap<String, String> = std::env::vars().collect();
    if impeccable_browser::discovery::find_browser(&env).is_err() {
        eprintln!("skip: no installed browser found");
        return None;
    }
    Some(BrowserEngine::new(env))
}

#[test]
fn inert_subtrees_buried_by_opaque_overlays_are_not_scored() {
    let Some(engine) = engine() else { return };
    let port = serve();
    let url = format!("http://127.0.0.1:{port}/{FIXTURE}");
    let findings = engine.detect_url(&url, &ScanOptions::default()).expect("scan");
    let flagged: Vec<(String, String)> = findings
        .iter()
        .map(|f| {
            (
                f.antipattern.clone(),
                f.extras
                    .get("selector")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            )
        })
        .collect();
    let on = |rule: &str, selector: &str| {
        flagged.iter().any(|(r, s)| r == rule && s == selector)
    };

    // Should-pass column: every buried inert case must produce zero findings
    // across text-occlusion, nested-cards, and cramped-padding.
    for (rule, selector) in [
        ("text-occlusion", "#pass-route-text"),
        ("text-occlusion", "#pass-route-inner"),
        ("nested-cards", "#pass-route-inner"),
        ("nested-cards", "#pass-route-outer"),
        ("cramped-padding", "#pass-route-outer"),
        ("cramped-padding", "#pass-route-inner"),
        ("text-occlusion", "#pass-shell-text"),
        ("nested-cards", "#pass-shell-inner"),
        ("cramped-padding", "#pass-shell-outer"),
        ("cramped-padding", "#pass-shell-fold"),
        ("text-occlusion", "#pass-auto-text"),
        ("nested-cards", "#pass-auto-inner"),
        ("cramped-padding", "#pass-auto-outer"),
        ("text-occlusion", "#pass-trapped-text"),
        ("nested-cards", "#pass-trapped-inner"),
        ("cramped-padding", "#pass-trapped-outer"),
        ("cramped-padding", "#pass-clipped-card"),
    ] {
        assert!(
            !on(rule, selector),
            "unexpected ({rule}, {selector}) in {flagged:#?}"
        );
    }

    // Should-flag column: live content, translucent cover, uncovered inert,
    // unclipped overflow below the cover, and a child stacked above the cover
    // must still be scored.
    for (rule, selector) in [
        ("text-occlusion", "#flag-live-text"),
        ("nested-cards", "#flag-live-inner"),
        ("nested-cards", "#flag-translucent-inner"),
        ("text-occlusion", "#flag-translucent-inner > strong"),
        ("nested-cards", "#flag-bare-inner"),
        ("cramped-padding", "#flag-overflow-status"),
        ("cramped-padding", "#flag-escaped-card"),
    ] {
        assert!(
            on(rule, selector),
            "missing ({rule}, {selector}) in {flagged:#?}"
        );
    }
}
