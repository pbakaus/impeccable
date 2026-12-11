//! URL scans start at DOMContentLoaded (issue #1745): `goto` no longer waits
//! for the network to go idle (a single URL) or for the load event (a shared
//! browser), so a page whose HTML is complete but one of whose eager assets
//! never finishes loading still scans. Skips cleanly when there is no
//! installed browser.
//!
//! The loopback server finishes the HTML response and parks the image
//! response until teardown, so both URL scan entry points must return their
//! findings while that response is still pending. Under the wait modes the
//! engine used before, neither returns: the held image keeps the network from
//! going idle and the load event from firing, and each scan ends at `goto`'s
//! 30-second navigation deadline.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use impeccable_browser::BrowserEngine;
use impeccable_core::findings::Finding;
use impeccable_detect::engines::{ScanOptions, UrlEngine};

/// The page under scan: an eager image the server holds open, plus a heading
/// outline whose h1-to-h3 skip is a finding the initial markup alone
/// determines — no asset has to load, no late layout has to settle.
const PAGE: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>A page whose image never finishes loading</title>
</head>
<body>
<img src="/held.png" alt="A slow hero image" width="320" height="160">
<h1>Cards and services</h1>
<h3>Every card at a glance</h3>
<p>Compare the cards that fit how you spend, travel and pay, and pick the one that matches you best.</p>
</body>
</html>
"#;

/// The finding the held image must not hold back: the h1 followed by an h3.
const EXPECTED_SNIPPET: &str =
    r#"<h1> "Cards and services" followed by <h3> "Every card at a glance" (missing h2)"#;

/// A loopback server that answers the page at once and parks every request
/// for the eager image until the server is dropped, when teardown releases
/// each held response.
struct HeldServer {
    port: u16,
    image_requests: Arc<AtomicUsize>,
    release: Arc<(Mutex<bool>, Condvar)>,
}

impl HeldServer {
    fn start() -> HeldServer {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
        let port = listener.local_addr().unwrap().port();
        let image_requests = Arc::new(AtomicUsize::new(0));
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let server = HeldServer {
            port,
            image_requests: image_requests.clone(),
            release: release.clone(),
        };
        // Every connection on its own thread, the way tests/support/http.rs
        // does it: Chrome opens speculative sockets too, which arrive in any
        // order and may close without a request.
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (image_requests, release) = (image_requests.clone(), release.clone());
                std::thread::spawn(move || handle(stream, &image_requests, &release));
            }
        });
        server
    }

    /// The page's URL.
    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    /// How many eager image requests have arrived and are parked.
    fn image_requests(&self) -> usize {
        self.image_requests.load(Ordering::SeqCst)
    }

    /// Whether teardown has released the held responses.
    fn released(&self) -> bool {
        *self.release.0.lock().unwrap()
    }
}

impl Drop for HeldServer {
    fn drop(&mut self) {
        // Teardown: let every parked image response finish.
        let (lock, cvar) = &*self.release;
        let mut released = lock.lock().unwrap();
        *released = true;
        cvar.notify_all();
    }
}

/// One connection: the page answers at once; the image is counted, parked on
/// the release signal, and answered when teardown lets it go.
fn handle(mut stream: TcpStream, image_requests: &AtomicUsize, release: &(Mutex<bool>, Condvar)) {
    stream.set_read_timeout(Some(Duration::from_secs(60))).expect("set read timeout");
    let mut request = Vec::new();
    let mut buf = [0u8; 4096];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        let Ok(n) = stream.read(&mut buf) else { return };
        if n == 0 {
            // A speculative socket the browser closed without using it.
            return;
        }
        request.extend_from_slice(&buf[..n]);
        if request.len() > 64 * 1024 {
            return;
        }
    }
    let path = String::from_utf8_lossy(&request)
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_string();
    if path == "/held.png" {
        image_requests.fetch_add(1, Ordering::SeqCst);
        let (lock, cvar) = release;
        let mut released = lock.lock().unwrap();
        while !*released {
            released = cvar.wait(released).unwrap();
        }
        // The scan that asked may be long over and its browser closed; a
        // failed write only means that socket is gone.
        let _ = stream.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        );
        let _ = stream.flush();
        return;
    }
    let (status, kind, body) = if path == "/" {
        ("200 OK", "text/html; charset=utf-8", PAGE.as_bytes().to_vec())
    } else {
        ("404 Not Found", "text/plain", b"not found".to_vec())
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(&body);
    let _ = stream.flush();
}

fn engine() -> Option<BrowserEngine> {
    let env: HashMap<String, String> = std::env::vars().collect();
    if impeccable_browser::discovery::find_browser(&env).is_err() {
        eprintln!("skip: no installed browser found");
        return None;
    }
    Some(BrowserEngine::new(env))
}

/// The scan that just returned raced a response the server is still holding:
/// the eager image was asked for (`at_least` requests have arrived by now)
/// and teardown has not released any of them.
fn assert_image_still_pending(server: &HeldServer, at_least: usize) {
    for _ in 0..100 {
        if server.image_requests() >= at_least {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let seen = server.image_requests();
    assert!(seen >= at_least, "only {seen} eager image request(s) arrived");
    assert!(!server.released(), "the image response was released mid-scan");
}

fn assert_skipped_heading(findings: &[Finding], scan: &str) {
    let hits: Vec<&Finding> = findings
        .iter()
        .filter(|f| f.antipattern == "skipped-heading")
        .collect();
    assert_eq!(hits.len(), 1, "{scan}: expected one skipped-heading finding in {findings:#?}");
    assert_eq!(hits[0].snippet, EXPECTED_SNIPPET, "{scan}: unexpected skipped-heading snippet");
}

#[test]
fn url_scans_start_before_late_assets_finish_loading() {
    let Some(engine) = engine() else { return };
    let server = HeldServer::start();
    let url = server.url();
    let options = ScanOptions::default();

    // The single-URL engine, which used to wait for the network to go idle:
    // the held image keeps the network from ever settling.
    let findings = engine.detect_url(&url, &options).expect("the single-URL scan");
    assert_image_still_pending(&server, 1);
    assert_skipped_heading(&findings, "the single-URL engine");

    // The shared-browser handle multi-URL scans use, which used to wait for
    // the load event: the held image keeps it from firing.
    let shared = engine.open_shared().expect("a shared browser");
    let findings = shared.detect_url(&url, &options).expect("the shared-browser scan");
    shared.close();
    assert_image_still_pending(&server, 2);
    assert_skipped_heading(&findings, "the shared-browser handle");

    // Both scans returned findings while the image response was still
    // pending; only teardown releases it.
    assert!(!server.released(), "the image response should only be released on teardown");
}
