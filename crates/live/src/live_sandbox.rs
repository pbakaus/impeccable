//! `impeccable live-sandbox <file> [--port PORT] [--live-port PORT]`:
//! zero-config Instant Live sandbox server for a standalone HTML page or a bare
//! JSX/TSX/JS component file.
//!
//! Serves the target on loopback (`127.0.0.1`) using `impeccable_common::http::SerialServer`,
//! injects `/live.js` in memory on HTTP responses (when `--live-port` or a running
//! live helper is present), infers destructured component props for bare JSX/TSX
//! files, serves sibling static assets strictly jailed inside the file's parent
//! directory, and never modifies any user file on disk before Accept.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use impeccable_common::http::{Request, Response, SerialServer};
use impeccable_common::Io;
use serde_json::{json, Value};

use crate::paths::read_live_server_info;

const USAGE: &str = "Usage: impeccable live-sandbox <file> [--port PORT] [--live-port PORT] [--json]\n";

static STOP_SIGNALED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxMode {
    Html,
    Component,
}

impl SandboxMode {
    pub fn as_str(self) -> &'static str {
        match self {
            SandboxMode::Html => "html",
            SandboxMode::Component => "component",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Args {
    file: String,
    port: u16,
    live_port: Option<u16>,
    json: bool,
}

fn parse_args(rest: &[String]) -> Result<Option<Args>, String> {
    let mut file: Option<String> = None;
    let mut port: u16 = 0;
    let mut live_port: Option<u16> = None;
    let mut json = false;
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--help" | "-h" => return Ok(None),
            "--json" => json = true,
            "--port" => match it.next().and_then(|s| s.parse::<u16>().ok()) {
                Some(p) => port = p,
                None => return Err(format!("--port expects a numeric TCP port\n{USAGE}")),
            },
            "--live-port" => match it.next().and_then(|s| s.parse::<u16>().ok()) {
                Some(p) if p > 0 => live_port = Some(p),
                _ => return Err(format!("--live-port expects a live-server port\n{USAGE}")),
            },
            v if !v.starts_with("--") && file.is_none() => file = Some(v.to_string()),
            v => return Err(format!("Unknown argument: {v}\n{USAGE}")),
        }
    }
    let Some(file) = file else {
        return Err(USAGE.to_string());
    };
    Ok(Some(Args {
        file,
        port,
        live_port,
        json,
    }))
}

/// Classify a standalone file by extension.
pub fn detect_mode(path: &Path) -> SandboxMode {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("html" | "htm") => SandboxMode::Html,
        _ => SandboxMode::Component,
    }
}

/// Extract a likely exported component name and destructured prop names from a
/// standalone JSX/TSX/JS component file without external parser dependencies.
pub fn infer_component_signature(source: &str) -> (String, Vec<String>) {
    let name = extract_component_name(source).unwrap_or_else(|| "Component".to_string());
    let props = extract_destructured_props(source);
    (name, props)
}

fn extract_component_name(source: &str) -> Option<String> {
    for line in source.lines() {
        let t = line.trim();
        for prefix in [
            "export default function ",
            "export function ",
            "function ",
            "export const ",
            "const ",
        ] {
            if let Some(rest) = t.strip_prefix(prefix) {
                let ident: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if ident.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                    return Some(ident);
                }
            }
        }
    }
    None
}

fn extract_destructured_props(source: &str) -> Vec<String> {
    let Some(open_paren) = source.find("({") else {
        return Vec::new();
    };
    let rest = &source[open_paren + 2..];
    let Some(close_brace) = rest.find('}') else {
        return Vec::new();
    };
    let inside = &rest[..close_brace];
    let mut out = Vec::new();
    for raw in inside.split(',') {
        let token = raw.trim();
        if token.is_empty() || token.starts_with("...") {
            continue;
        }
        let name: String = token
            .split(['=', ':', ' '])
            .next()
            .unwrap_or("")
            .trim()
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// Synthesize realistic mock prop values from inferred prop names.
pub fn synthesize_mock_props(props: &[String]) -> Value {
    let mut map = serde_json::Map::new();
    for p in props {
        let lower = p.to_ascii_lowercase();
        let val = if lower.contains("title") || lower.contains("headline") || lower.contains("heading") {
            json!("Quiet craft, shipped at speed")
        } else if lower.contains("sub") || lower.contains("desc") || lower.contains("body") {
            json!("Previewing isolated component with synthesized sample data.")
        } else if lower.contains("brand") || lower.contains("name") {
            json!("Kestrel Studio")
        } else if lower.contains("cta") || lower.contains("button") || lower.contains("action") {
            json!("Start free trial")
        } else if lower.contains("price") || lower.contains("amount") {
            json!("$24")
        } else if lower.contains("count") || lower.contains("total") || lower.contains("index") {
            json!(3)
        } else if lower.starts_with("is") || lower.starts_with("has") || lower.contains("active") || lower.contains("featured") {
            json!(true)
        } else if lower.ends_with('s') && lower.len() > 3 {
            json!(["Instant live sandbox", "Zero source mutations", "Clean token bake"])
        } else {
            json!(format!("Sample {p}"))
        };
        map.insert(p.clone(), val);
    }
    Value::Object(map)
}

/// Inject `<script src="http://127.0.0.1:<live_port>/live.js">` in memory on
/// an HTML response without ever writing to disk.
pub fn inject_live_script_in_memory(html: &str, live_port: Option<u16>) -> String {
    let Some(port) = live_port else {
        return html.to_string();
    };
    let tag = format!(
        "<script src=\"http://127.0.0.1:{port}/live.js\" data-impeccable-sandbox=\"1\"></script>"
    );
    let lower = html.to_ascii_lowercase();
    if let Some(pos) = lower.rfind("</body>") {
        let mut out = String::with_capacity(html.len() + tag.len() + 1);
        out.push_str(&html[..pos]);
        out.push_str(&tag);
        out.push('\n');
        out.push_str(&html[pos..]);
        out
    } else {
        format!("{html}\n{tag}\n")
    }
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Render an instant isolated HTML stage for a standalone JSX/TSX/JS component.
pub fn render_component_stage(
    file_name: &str,
    source: &str,
    component_name: &str,
    props: &[String],
    live_port: Option<u16>,
) -> String {
    let mock_json = serde_json::to_string_pretty(&synthesize_mock_props(props))
        .unwrap_or_else(|_| "{}".to_string());
    let props_badges: String = if props.is_empty() {
        "<span class=\"chip\">no props</span>".to_string()
    } else {
        props
            .iter()
            .map(|p| format!("<span class=\"chip\">{}</span>", escape_html(p)))
            .collect()
    };
    let html = format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Impeccable Instant Live — {file_name}</title>
  <style>
    :root {{ --bg:#ffffff; --surface:#f6f6f4; --ink:#121210; --muted:#575752; --rule:#e0e0da; --gold:#ffba00; }}
    @media (prefers-color-scheme: dark) {{
      :root {{ --bg:#11100d; --surface:#1a1915; --ink:#f3f1eb; --muted:#b5b0a4; --rule:#2e2c26; }}
    }}
    * {{ box-sizing: border-box; }}
    body {{ margin:0; font-family:-apple-system,BlinkMacSystemFont,"SF Pro Text",sans-serif; background:var(--bg); color:var(--ink); }}
    .bar {{ display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:12px; padding:12px 20px; border-bottom:1px solid var(--rule); background:var(--surface); font-size:14px; }}
    .bar strong {{ font-family:ui-monospace,"SF Mono",monospace; }}
    .pill {{ display:inline-block; padding:3px 9px; border-radius:999px; background:var(--gold); color:#0b0903; font-weight:700; font-size:12px; margin-right:8px; }}
    .stage {{ max-width:1120px; margin:32px auto; padding:24px; border:1px solid var(--rule); border-radius:12px; background:var(--surface); }}
    .chips {{ display:flex; flex-wrap:wrap; gap:6px; margin:12px 0 18px; }}
    .chip {{ font-family:ui-monospace,"SF Mono",monospace; font-size:12px; padding:4px 8px; border-radius:6px; border:1px solid var(--rule); background:var(--bg); }}
    pre {{ overflow:auto; padding:14px; border-radius:8px; background:var(--bg); border:1px solid var(--rule); font-size:13px; line-height:1.5; }}
  </style>
</head>
<body>
  <header class="bar">
    <div><span class="pill">INSTANT LIVE</span><strong>{file_name}</strong> &middot; {component_name}</div>
    <div>0 files touched &middot; ephemeral sandbox</div>
  </header>
  <main class="stage" data-impeccable-sandbox-root="{component_name}">
    <h1>{component_name}</h1>
    <div class="chips">{props_badges}</div>
    <script type="application/json" id="impeccable-mock-props">{mock_json}</script>
    <div id="sandbox-mount"></div>
    <details>
      <summary>Source ({src_len} bytes, read live from disk)</summary>
      <pre>{escaped_source}</pre>
    </details>
  </main>
</body>
</html>"#,
        file_name = escape_html(file_name),
        component_name = escape_html(component_name),
        src_len = source.len(),
        escaped_source = escape_html(source),
    );
    inject_live_script_in_memory(&html, live_port)
}

fn content_type_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js" | "mjs") => "application/javascript; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// Resolve a URL request path strictly inside `root_dir`, rejecting any `..`
/// traversal or symlink escape outside `root_dir`.
pub fn resolve_jailed_asset(root_dir: &Path, req_path: &str) -> Result<PathBuf, u16> {
    let clean = req_path.split('?').next().unwrap_or("").trim_start_matches('/');
    if clean.is_empty() || clean.contains('\0') {
        return Err(404);
    }
    let mut rel = PathBuf::new();
    for seg in clean.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(403);
        }
        rel.push(seg);
    }
    let candidate = root_dir.join(rel);
    let canon_root = root_dir.canonicalize().map_err(|_| 500u16)?;
    let canon = candidate.canonicalize().map_err(|_| 404u16)?;
    if !canon.starts_with(&canon_root) {
        return Err(403);
    }
    if !canon.is_file() {
        return Err(404);
    }
    Ok(canon)
}

pub struct SandboxConfig {
    pub target_file: PathBuf,
    pub root_dir: PathBuf,
    pub mode: SandboxMode,
    pub live_port: Option<u16>,
    pub boot_ms: u128,
}

pub fn handle_request(req: &Request, cfg: &SandboxConfig) -> Response {
    let raw_target = req.target.split('?').next().unwrap_or("/");
    let lower_target = raw_target.to_ascii_lowercase();
    if raw_target.split('/').any(|s| s == "..") || lower_target.contains("%2e%2e") {
        return Response::new(403).text("Forbidden\n");
    }
    let path = req.path.as_str();
    if path == "/__impeccable_sandbox/health" {
        return Response::new(200)
            .header("Content-Type", "application/json; charset=utf-8")
            .header("Cache-Control", "no-store")
            .text("{\"ok\":true}\n");
    }
    if path == "/__impeccable_sandbox/meta.json" {
        let src = std::fs::read_to_string(&cfg.target_file).unwrap_or_default();
        let (comp_name, props) = if cfg.mode == SandboxMode::Component {
            let (n, p) = infer_component_signature(&src);
            (Some(n), p)
        } else {
            (None, Vec::new())
        };
        let meta = json!({
            "ok": true,
            "mode": cfg.mode.as_str(),
            "target": cfg.target_file.display().to_string(),
            "component": comp_name,
            "inferredProps": props,
            "filesTouched": 0,
            "livePort": cfg.live_port,
            "bootMs": cfg.boot_ms,
        });
        return Response::new(200)
            .header("Content-Type", "application/json; charset=utf-8")
            .header("Cache-Control", "no-store")
            .text(&format!("{}\n", serde_json::to_string_pretty(&meta).unwrap()));
    }

    let target_name = cfg
        .target_file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("index.html");
    let is_entry = path == "/" || path.trim_start_matches('/') == target_name;
    if is_entry {
        let Ok(src) = std::fs::read_to_string(&cfg.target_file) else {
            return Response::new(404).text("Target file not readable\n");
        };
        let body = match cfg.mode {
            SandboxMode::Html => inject_live_script_in_memory(&src, cfg.live_port),
            SandboxMode::Component => {
                let (comp_name, props) = infer_component_signature(&src);
                render_component_stage(target_name, &src, &comp_name, &props, cfg.live_port)
            }
        };
        return Response::new(200)
            .header("Content-Type", "text/html; charset=utf-8")
            .header("Cache-Control", "no-store")
            .text(&body);
    }

    match resolve_jailed_asset(&cfg.root_dir, path) {
        Ok(asset_path) => match std::fs::read(&asset_path) {
            Ok(bytes) => {
                let mut res = Response::new(200)
                    .header("Content-Type", content_type_for(&asset_path))
                    .header("Cache-Control", "no-store");
                res.body = bytes;
                res
            }
            Err(_) => Response::new(500).text("Failed to read asset\n"),
        },
        Err(status) => Response::new(status).text(if status == 403 { "Forbidden\n" } else { "Not Found\n" }),
    }
}

pub fn run(rest: &[String], io: &mut Io) -> i32 {
    let started = Instant::now();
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

    let target_file = match io.cwd.join(&args.file).canonicalize() {
        Ok(p) if p.is_file() => p,
        _ => {
            io.err(&format!("No file at {}\n", args.file));
            return 2;
        }
    };
    let root_dir = target_file
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| io.cwd.clone());
    let mode = detect_mode(&target_file);

    // Auto-discover an already-running live-server port if --live-port wasn't given.
    let live_port = args.live_port.or_else(|| {
        read_live_server_info(&root_dir.to_string_lossy(), &io.env)
            .and_then(|(info, _)| info.raw.get("port").and_then(Value::as_u64))
            .and_then(|p| u16::try_from(p).ok())
    });

    let server = match SerialServer::bind(("127.0.0.1", args.port), 64 * 1024) {
        Ok(s) => s,
        Err(e) => {
            io.err(&format!("Could not bind live-sandbox on 127.0.0.1:{}: {e}\n", args.port));
            return 1;
        }
    };
    let bound_port = server.port();
    let boot_ms = started.elapsed().as_millis();
    let url = format!("http://127.0.0.1:{bound_port}/");

    let cfg = SandboxConfig {
        target_file: target_file.clone(),
        root_dir,
        mode,
        live_port,
        boot_ms,
    };

    let src = std::fs::read_to_string(&target_file).unwrap_or_default();
    let inferred_props = if mode == SandboxMode::Component {
        infer_component_signature(&src).1
    } else {
        Vec::new()
    };

    let ready = json!({
        "ok": true,
        "url": url,
        "port": bound_port,
        "mode": mode.as_str(),
        "target": args.file,
        "livePort": live_port,
        "inferredProps": inferred_props,
        "filesTouched": 0,
        "bootMs": boot_ms,
    });
    if args.json {
        io.out(&format!("{}\n", serde_json::to_string(&ready).unwrap()));
    } else {
        io.out(&format!(
            "Instant Live sandbox ready at {url} ({}, 0 files touched, {boot_ms}ms)\n",
            mode.as_str()
        ));
    }

    STOP_SIGNALED.store(false, Ordering::SeqCst);
    impeccable_common::proc::on_interrupt(&STOP_SIGNALED);

    while !STOP_SIGNALED.load(Ordering::SeqCst) {
        match server.recv_timeout(Duration::from_millis(200)) {
            Ok(Some(exchange)) => {
                let res = handle_request(&exchange.request, &cfg);
                exchange.respond(&res);
            }
            Ok(None) => continue,
            Err(_) => break,
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;

    #[test]
    fn parse_args_handles_flags_and_errors() {
        assert_eq!(parse_args(&["--help".into()]).unwrap(), None);
        let parsed = parse_args(&[
            "PricingHero.jsx".into(),
            "--port".into(),
            "9123".into(),
            "--live-port".into(),
            "8400".into(),
            "--json".into(),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(parsed.file, "PricingHero.jsx");
        assert_eq!(parsed.port, 9123);
        assert_eq!(parsed.live_port, Some(8400));
        assert!(parsed.json);

        assert!(parse_args(&[]).is_err());
        assert!(parse_args(&["a.html".into(), "--port".into(), "nope".into()]).is_err());
    }

    #[test]
    fn infers_component_name_and_destructured_props() {
        let src = r#"
export default function PricingHero({ brand, headline, subhead, billingCycle = 'annual', tiers }) {
  return <section><h1>{headline}</h1></section>;
}
"#;
        let (name, props) = infer_component_signature(src);
        assert_eq!(name, "PricingHero");
        assert_eq!(props, vec!["brand", "headline", "subhead", "billingCycle", "tiers"]);
        let mock = synthesize_mock_props(&props);
        assert!(mock["headline"].is_string());
        assert!(mock["tiers"].is_array());
    }

    #[test]
    fn injects_live_script_in_memory_before_body_close() {
        let html = "<!doctype html><html><body><h1>Hi</h1></body></html>";
        let out = inject_live_script_in_memory(html, Some(8401));
        assert!(out.contains("http://127.0.0.1:8401/live.js"));
        assert!(out.find("live.js").unwrap() < out.find("</body>").unwrap());
        assert_eq!(inject_live_script_in_memory(html, None), html);
    }

    #[test]
    fn jailed_asset_blocks_path_traversal() {
        let dir = std::env::temp_dir().join(format!("impeccable-sandbox-jail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("style.css"), "body{}").unwrap();

        assert!(resolve_jailed_asset(&dir, "/style.css").is_ok());
        assert_eq!(resolve_jailed_asset(&dir, "/../etc/passwd"), Err(403));
        assert_eq!(resolve_jailed_asset(&dir, "/missing.css"), Err(404));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn serves_html_and_jsx_without_touching_files_on_disk() {
        let dir = std::env::temp_dir().join(format!("impeccable-sandbox-http-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let original_html = "<!doctype html><html><body><h1>Bare Page</h1></body></html>";
        let html_path = dir.join("index.html");
        std::fs::write(&html_path, original_html).unwrap();
        std::fs::write(dir.join("app.css"), "h1{color:#111}").unwrap();

        let server = SerialServer::bind(("127.0.0.1", 0), 64 * 1024).unwrap();
        let addr = server.local_addr();
        let cfg = SandboxConfig {
            target_file: html_path.clone(),
            root_dir: dir.clone(),
            mode: SandboxMode::Html,
            live_port: Some(8405),
            boot_ms: 4,
        };

        let handle = std::thread::spawn(move || {
            for _ in 0..3 {
                if let Some(ex) = server.recv() {
                    let res = handle_request(&ex.request, &cfg);
                    ex.respond(&res);
                }
            }
        });

        let get = |path: &str| -> String {
            let mut s = TcpStream::connect(addr).unwrap();
            write!(s, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
            let mut buf = String::new();
            s.read_to_string(&mut buf).unwrap();
            buf
        };

        let root_resp = get("/");
        assert!(root_resp.starts_with("HTTP/1.1 200"));
        assert!(root_resp.contains("Bare Page"));
        assert!(root_resp.contains("http://127.0.0.1:8405/live.js"));

        let css_resp = get("/app.css");
        assert!(css_resp.starts_with("HTTP/1.1 200"));
        assert!(css_resp.contains("text/css"));
        assert!(css_resp.contains("h1{color:#111}"));

        let trav_resp = get("/../secret.txt");
        assert!(trav_resp.starts_with("HTTP/1.1 403"));

        handle.join().unwrap();

        // Confirm zero bytes touched on disk.
        assert_eq!(std::fs::read_to_string(&html_path).unwrap(), original_html);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
