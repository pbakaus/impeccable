//! `impeccable live-sandbox <file> [--port PORT] [--live-port PORT --live-token TOKEN] [--no-live] [--json]`:
//! zero-config Instant Live sandbox server for a standalone HTML page or a bare
//! JSX/TSX/JS component file.
//!
//! Serves the target on loopback (`127.0.0.1`) using `impeccable_common::http::SerialServer`,
//! enforces loopback `Host`/same-site `Origin` checks and `GET`/`HEAD`-only access,
//! auto-starts or reuses `live-server`, patches CSP `<meta>` tags and injects the
//! token-authenticated `/live.js?token=...` script strictly in memory on HTTP responses,
//! compiles and mounts standalone JSX/TSX components with synthesized mock props,
//! serves sibling static assets strictly jailed inside the file's parent directory
//! (blocking traversal, symlinks outside root, and hidden dotfiles), and never
//! modifies any user file on disk before Accept.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use impeccable_common::http::{Request, Response, SerialServer};
use impeccable_common::Io;
use serde_json::{json, Value};

use crate::inject::tag_strategy::{build_live_script_src, patch_csp_meta};
use crate::paths::read_live_server_info;
use crate::server::{probe_status, spawn_detached};

const USAGE: &str = "Usage: impeccable live-sandbox <file> [--port PORT] [--live-port PORT --live-token TOKEN] [--no-live] [--json]\n";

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
    live_token: Option<String>,
    no_live: bool,
    json: bool,
}

fn parse_args(rest: &[String]) -> Result<Option<Args>, String> {
    let mut file: Option<String> = None;
    let mut port: u16 = 0;
    let mut live_port: Option<u16> = None;
    let mut live_token: Option<String> = None;
    let mut no_live = false;
    let mut json = false;
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--help" | "-h" => return Ok(None),
            "--json" => json = true,
            "--no-live" => no_live = true,
            "--port" => match it.next().and_then(|s| s.parse::<u16>().ok()) {
                Some(p) => port = p,
                None => return Err(format!("--port expects a numeric TCP port\n{USAGE}")),
            },
            "--live-port" => match it.next().and_then(|s| s.parse::<u16>().ok()) {
                Some(p) if p > 0 => live_port = Some(p),
                _ => return Err(format!("--live-port expects a live-server port\n{USAGE}")),
            },
            "--live-token" => match it.next() {
                Some(t) if !t.trim().is_empty() && !t.starts_with("--") => {
                    live_token = Some(t.clone())
                }
                _ => return Err(format!("--live-token expects a non-empty token\n{USAGE}")),
            },
            v if !v.starts_with("--") && file.is_none() => file = Some(v.to_string()),
            v => return Err(format!("Unknown argument: {v}\n{USAGE}")),
        }
    }
    let Some(file) = file else {
        return Err(USAGE.to_string());
    };
    if live_token.is_some() && live_port.is_none() {
        return Err(format!("--live-token requires --live-port\n{USAGE}"));
    }
    if no_live && live_port.is_some() {
        return Err(format!("Cannot combine --no-live with --live-port\n{USAGE}"));
    }
    Ok(Some(Args {
        file,
        port,
        live_port,
        live_token,
        no_live,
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

/// Patch any `<meta http-equiv="Content-Security-Policy">` tag in the served
/// copy and inject the token-authenticated `/live.js?token=...` script strictly
/// in memory without ever writing to disk.
pub fn inject_live_script_in_memory(
    html: &str,
    live_port: Option<u16>,
    live_token: Option<&str>,
) -> String {
    let Some(port) = live_port else {
        return html.to_string();
    };
    let csp_patched = patch_csp_meta(html, port as i64);
    let src = build_live_script_src(port as i64, live_token);
    let tag = format!(
        "<script src=\"{src}\" data-impeccable-sandbox=\"1\"></script>"
    );
    let lower = csp_patched.to_ascii_lowercase();
    if let Some(pos) = lower.rfind("</body>") {
        let mut out = String::with_capacity(csp_patched.len() + tag.len() + 1);
        out.push_str(&csp_patched[..pos]);
        out.push_str(&tag);
        out.push('\n');
        out.push_str(&csp_patched[pos..]);
        out
    } else {
        format!("{csp_patched}\n{tag}\n")
    }
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn escape_script_json(s: &str) -> String {
    s.replace("</", "<\\/")
        .replace("<!--", "<\\!--")
}

/// Self-contained inline browser JSX transpiler + mini React-compatible DOM
/// mounter so standalone JSX/TSX/JS components render live in `#sandbox-mount`
/// with zero npm install and zero network fetches.
const COMPONENT_MOUNT_RUNTIME_JS: &str = r#"(() => {
  const mount = document.getElementById('sandbox-mount');
  const errBox = document.getElementById('sandbox-error');
  const propsEl = document.getElementById('impeccable-mock-props');
  const srcEl = document.getElementById('impeccable-component-source');
  if (!mount || !propsEl || !srcEl) return;

  const props = JSON.parse(propsEl.textContent || '{}');
  const meta = JSON.parse(srcEl.textContent || '{}');
  const rawSource = String(meta.source || '');
  const compName = String(meta.componentName || 'Component');

  const Fragment = Symbol('Fragment');
  const SVG_NS = 'http://www.w3.org/2000/svg';
  const SVG_TAGS = new Set(['svg', 'path', 'circle', 'rect', 'line', 'polyline', 'polygon', 'g', 'defs', 'linearGradient', 'stop']);

  let hookStates = [];
  let hookIdx = 0;
  let rerenderFn = null;

  function useState(initial) {
    const idx = hookIdx++;
    if (hookStates.length <= idx) {
      hookStates[idx] = typeof initial === 'function' ? initial() : initial;
    }
    const setState = (next) => {
      hookStates[idx] = typeof next === 'function' ? next(hookStates[idx]) : next;
      if (rerenderFn) rerenderFn();
    };
    return [hookStates[idx], setState];
  }
  function useMemo(fn) { return fn(); }
  function useCallback(fn) { return fn; }
  function useRef(initial) {
    const idx = hookIdx++;
    if (hookStates.length <= idx) hookStates[idx] = { current: initial };
    return hookStates[idx];
  }
  function useEffect() {}

  function appendChild(parent, child) {
    if (child === null || child === undefined || typeof child === 'boolean') return;
    if (Array.isArray(child)) {
      for (const c of child) appendChild(parent, c);
      return;
    }
    if (child instanceof Node) {
      parent.appendChild(child);
      return;
    }
    parent.appendChild(document.createTextNode(String(child)));
  }

  function h(tag, attrs, ...children) {
    if (tag === Fragment) {
      const frag = document.createDocumentFragment();
      for (const c of children) appendChild(frag, c);
      return frag;
    }
    if (typeof tag === 'function') {
      return tag({ ...(attrs || {}), children: children.length === 1 ? children[0] : children });
    }
    const el = SVG_TAGS.has(tag) ? document.createElementNS(SVG_NS, tag) : document.createElement(tag);
    if (attrs) {
      for (const [k, v] of Object.entries(attrs)) {
        if (k === 'key' || v === null || v === undefined || v === false) continue;
        if (k === 'className' || k === 'class') {
          el.setAttribute('class', String(v));
        } else if (k === 'htmlFor') {
          el.setAttribute('for', String(v));
        } else if (k === 'style' && typeof v === 'object') {
          Object.assign(el.style, v);
        } else if (k.startsWith('on') && typeof v === 'function') {
          el.addEventListener(k.slice(2).toLowerCase(), v);
        } else if (v === true) {
          el.setAttribute(k, '');
        } else {
          el.setAttribute(k, String(v));
        }
      }
    }
    for (const c of children) appendChild(el, c);
    return el;
  }

  function stripModuleAndTs(src) {
    let s = src
      .replace(/^\s*import\s+[\s\S]*?;\s*$/gm, '')
      .replace(/^\s*import\s+[^\n]*from\s+['"][^'"]+['"]\s*$/gm, '')
      .replace(/^\s*(?:export\s+)?interface\s+\w+(?:\s+extends\s+[^{]+)?\s*\{[\s\S]*?\}\s*$/gm, '')
      .replace(/^\s*(?:export\s+)?type\s+\w+\s*=\s*[^;]+;\s*$/gm, '')
      .replace(/\bexport\s+default\s+function\b/g, 'function')
      .replace(/\bexport\s+function\b/g, 'function')
      .replace(/\bexport\s+const\b/g, 'const')
      .replace(/\bexport\s+default\s+/g, 'const __defaultExport = ');
    // Strip simple TS parameter type annotations on destructured props: `({ a, b }: Props)` -> `({ a, b })`
    s = s.replace(/(\(\s*\{[^}]*\})\s*:\s*[A-Za-z0-9_<>,\s|&{}\[\]?:;]+(\))/g, '$1$2');
    return s;
  }

  function transpileJsx(code) {
    let i = 0;
    const len = code.length;
    const isIdent = (c) => /[A-Za-z0-9_$.-]/.test(c);
    const isTagStart = (c) => /[A-Za-z_]/.test(c);

    function skipString(quote) {
      let out = quote;
      i++;
      while (i < len) {
        const ch = code[i++];
        out += ch;
        if (ch === '\\' && i < len) {
          out += code[i++];
        } else if (ch === quote) {
          break;
        }
      }
      return out;
    }

    function skipComment() {
      if (code[i] === '/' && code[i + 1] === '/') {
        let out = '';
        while (i < len && code[i] !== '\n') out += code[i++];
        return out;
      }
      if (code[i] === '/' && code[i + 1] === '*') {
        let out = '/*';
        i += 2;
        while (i < len && !(code[i] === '*' && code[i + 1] === '/')) out += code[i++];
        if (i < len) { out += '*/'; i += 2; }
        return out;
      }
      return null;
    }

    function parseExprUntilBrace() {
      let depth = 1;
      let buf = '';
      while (i < len && depth > 0) {
        const cm = skipComment();
        if (cm !== null) { buf += cm; continue; }
        const ch = code[i];
        if (ch === '\'' || ch === '"' || ch === '`') { buf += skipString(ch); continue; }
        if (ch === '{') { depth++; buf += code[i++]; continue; }
        if (ch === '}') { depth--; if (depth === 0) { i++; break; } buf += code[i++]; continue; }
        buf += code[i++];
      }
      return transpileJsx(buf);
    }

    function parseElement() {
      i++; // consume '<'
      let isFrag = false;
      let tag = '';
      if (code[i] === '>') {
        isFrag = true;
        i++;
      } else {
        while (i < len && isIdent(code[i])) tag += code[i++];
      }

      const propParts = [];
      let selfClosing = false;
      if (!isFrag) {
        while (i < len) {
          while (i < len && /\s/.test(code[i])) i++;
          if (code[i] === '/' && code[i + 1] === '>') { selfClosing = true; i += 2; break; }
          if (code[i] === '>') { i++; break; }
          if (code[i] === '{') {
            i++;
            const spread = parseExprUntilBrace().trim();
            if (spread) propParts.push(spread);
            continue;
          }
          let name = '';
          while (i < len && /[A-Za-z0-9_:-]/.test(code[i])) name += code[i++];
          if (!name) { i++; continue; }
          while (i < len && /\s/.test(code[i])) i++;
          let val = 'true';
          if (code[i] === '=') {
            i++;
            while (i < len && /\s/.test(code[i])) i++;
            if (code[i] === '"' || code[i] === '\'') {
              val = skipString(code[i]);
            } else if (code[i] === '{') {
              i++;
              val = '(' + parseExprUntilBrace().trim() + ')';
            }
          }
          propParts.push(JSON.stringify(name) + ':' + val);
        }
      }

      const children = [];
      if (!selfClosing) {
        while (i < len) {
          if (code[i] === '<' && code[i + 1] === '/') {
            i += 2;
            while (i < len && code[i] !== '>') i++;
            if (i < len) i++;
            break;
          }
          if (code[i] === '<' && (code[i + 1] === '>' || isTagStart(code[i + 1] || ''))) {
            children.push(parseElement());
            continue;
          }
          if (code[i] === '{') {
            i++;
            const expr = parseExprUntilBrace().trim();
            if (expr && !/^\/\*[\s\S]*\*\/$/.test(expr)) children.push(expr);
            continue;
          }
          let txt = '';
          while (i < len && code[i] !== '<' && code[i] !== '{') txt += code[i++];
          const cleaned = txt.replace(/\s+/g, ' ');
          if (cleaned.trim()) children.push(JSON.stringify(cleaned));
        }
      }

      const tagExpr = isFrag ? 'Fragment' : (/^[A-Z]/.test(tag) ? tag : JSON.stringify(tag));
      const propsExpr = propParts.length ? ('{' + propParts.join(',') + '}') : 'null';
      return 'h(' + [tagExpr, propsExpr, ...children].join(',') + ')';
    }

    let out = '';
    let prevToken = '';
    const jsxAllowedAfter = new Set(['', '(', '[', '{', ',', ':', '?', '=', '=>', '&&', '||', '!', 'return']);

    while (i < len) {
      const cm = skipComment();
      if (cm !== null) { out += cm; continue; }
      const ch = code[i];
      if (ch === '\'' || ch === '"' || ch === '`') {
        out += skipString(ch);
        prevToken = 'lit';
        continue;
      }
      if (ch === '<' && jsxAllowedAfter.has(prevToken) && (code[i + 1] === '>' || isTagStart(code[i + 1] || ''))) {
        out += parseElement();
        prevToken = 'jsx';
        continue;
      }
      if (/[A-Za-z_$]/.test(ch)) {
        let word = '';
        while (i < len && /[A-Za-z0-9_$]/.test(code[i])) word += code[i++];
        out += word;
        prevToken = word;
        continue;
      }
      if (ch === '=' && code[i + 1] === '>') { out += '=>'; i += 2; prevToken = '=>'; continue; }
      if (ch === '&' && code[i + 1] === '&') { out += '&&'; i += 2; prevToken = '&&'; continue; }
      if (ch === '|' && code[i + 1] === '|') { out += '||'; i += 2; prevToken = '||'; continue; }
      if (!/\s/.test(ch)) prevToken = ch;
      out += code[i++];
    }
    return out;
  }

  try {
    const cleaned = stripModuleAndTs(rawSource);
    const compiled = transpileJsx(cleaned);
    const factory = new Function(
      'h', 'Fragment', 'React', 'useState', 'useMemo', 'useCallback', 'useRef', 'useEffect',
      `${compiled}\nreturn (typeof ${compName} === 'function' ? ${compName} : (typeof __defaultExport === 'function' ? __defaultExport : null));`
    );
    const ReactShim = { createElement: h, Fragment, useState, useMemo, useCallback, useRef, useEffect };
    const Comp = factory(h, Fragment, ReactShim, useState, useMemo, useCallback, useRef, useEffect);
    if (typeof Comp !== 'function') {
      throw new Error(`Could not locate component function "${compName}"`);
    }
    rerenderFn = () => {
      hookIdx = 0;
      const tree = Comp(props);
      mount.innerHTML = '';
      appendChild(mount, tree);
    };
    rerenderFn();
  } catch (err) {
    if (errBox) {
      errBox.hidden = false;
      errBox.textContent = 'Preview could not mount automatically: ' + (err && err.message ? err.message : String(err));
    }
  }
})();"#;

/// Render an instant isolated HTML stage for a standalone JSX/TSX/JS component
/// that actually compiles and mounts the component with its synthesized mock props.
pub fn render_component_stage(
    file_name: &str,
    source: &str,
    component_name: &str,
    props: &[String],
    live_port: Option<u16>,
    live_token: Option<&str>,
) -> String {
    let mock_json = escape_script_json(
        &serde_json::to_string_pretty(&synthesize_mock_props(props))
            .unwrap_or_else(|_| "{}".to_string()),
    );
    let source_payload = escape_script_json(
        &serde_json::to_string(&json!({
            "componentName": component_name,
            "source": source,
        }))
        .unwrap_or_else(|_| "{}".to_string()),
    );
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
  <title>Impeccable Instant Live: {file_name}</title>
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
    .mount {{ padding:20px; border:1px solid var(--rule); border-radius:10px; background:var(--bg); margin-bottom:18px; }}
    .err {{ padding:12px 14px; border-radius:8px; border:1px solid #b91c1c; color:#b91c1c; background:var(--bg); font-size:14px; margin-bottom:16px; }}
    pre {{ overflow:auto; padding:14px; border-radius:8px; background:var(--bg); border:1px solid var(--rule); font-size:13px; line-height:1.5; }}
  </style>
</head>
<body>
  <header class="bar">
    <div><span class="pill">INSTANT LIVE</span><strong>{file_name}</strong> &middot; {component_name}</div>
    <div>0 files touched &middot; ephemeral sandbox</div>
  </header>
  <main class="stage" data-impeccable-sandbox-root="{component_name}">
    <div class="chips">{props_badges}</div>
    <div id="sandbox-error" class="err" hidden></div>
    <div id="sandbox-mount" class="mount"></div>
    <script type="application/json" id="impeccable-mock-props">{mock_json}</script>
    <script type="application/json" id="impeccable-component-source">{source_payload}</script>
    <details>
      <summary>Source ({src_len} bytes, read live from disk)</summary>
      <pre>{escaped_source}</pre>
    </details>
  </main>
  <script>{runtime_js}</script>
</body>
</html>"#,
        file_name = escape_html(file_name),
        component_name = escape_html(component_name),
        src_len = source.len(),
        escaped_source = escape_html(source),
        runtime_js = COMPONENT_MOUNT_RUNTIME_JS,
    );
    inject_live_script_in_memory(&html, live_port, live_token)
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

/// Percent-decode a URL path (leaving `+` literal, rejecting invalid `%XX`).
pub fn decode_uri_path(raw: &str) -> Result<String, u16> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(400);
            }
            let hi = (bytes[i + 1] as char).to_digit(16).ok_or(400u16)?;
            let lo = (bytes[i + 2] as char).to_digit(16).ok_or(400u16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| 400u16)
}

fn is_loopback_host(raw_host: &str) -> bool {
    let h = raw_host.trim().to_ascii_lowercase();
    if h.is_empty() {
        return false;
    }
    let host_only = if let Some(rest) = h.strip_prefix('[') {
        match rest.split_once(']') {
            Some((addr, tail)) if tail.is_empty() || tail.starts_with(':') => addr,
            _ => return false,
        }
    } else {
        h.split_once(':').map(|(a, _)| a).unwrap_or(&h)
    };
    matches!(host_only, "127.0.0.1" | "localhost" | "::1")
}

fn is_loopback_origin(raw_origin: &str) -> bool {
    let o = raw_origin.trim();
    if o.eq_ignore_ascii_case("null") {
        return false;
    }
    let rest = o
        .strip_prefix("http://")
        .or_else(|| o.strip_prefix("https://"));
    let Some(rest) = rest else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    is_loopback_host(authority)
}

/// Resolve a URL request path strictly inside `root_dir`, percent-decoding first
/// and rejecting any `..` traversal, hidden dotfile segment (such as `.env` or
/// `.git`), backslash, NUL byte, or symlink escape outside `root_dir`.
pub fn resolve_jailed_asset(root_dir: &Path, req_path: &str) -> Result<PathBuf, u16> {
    let raw = req_path.split('?').next().unwrap_or("");
    let decoded = decode_uri_path(raw)?;
    if decoded.contains('\0') || decoded.contains('\\') {
        return Err(403);
    }
    let clean = decoded.trim_start_matches('/');
    if clean.is_empty() {
        return Err(404);
    }
    let mut rel = PathBuf::new();
    for seg in clean.split('/') {
        if seg.is_empty() {
            continue;
        }
        if seg == ".." || seg == "." || seg.starts_with('.') {
            return Err(403);
        }
        rel.push(seg);
    }
    if rel.as_os_str().is_empty() {
        return Err(404);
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
    pub live_token: Option<String>,
    pub boot_ms: u128,
}

pub fn handle_request(req: &Request, cfg: &SandboxConfig) -> Response {
    // 1. Read-only server: GET and HEAD only.
    let is_head = req.method.eq_ignore_ascii_case("HEAD");
    if !req.method.eq_ignore_ascii_case("GET") && !is_head {
        return Response::new(405)
            .header("Allow", "GET, HEAD")
            .text("Method Not Allowed\n");
    }

    // 2. Defend against DNS rebinding and cross-site reads from untrusted pages.
    match req.header("host") {
        Some(h) if is_loopback_host(h) => {}
        _ => return Response::new(403).text("Forbidden\n"),
    }
    if let Some(sfs) = req.header("sec-fetch-site") {
        if sfs.trim().eq_ignore_ascii_case("cross-site") {
            return Response::new(403).text("Forbidden\n");
        }
    }
    if let Some(origin) = req.header("origin") {
        if !is_loopback_origin(origin) {
            return Response::new(403).text("Forbidden\n");
        }
    }

    // 3. Reject raw traversal sequences before normalized path handling.
    let raw_target = req.target.split('?').next().unwrap_or("/");
    let lower_target = raw_target.to_ascii_lowercase();
    if raw_target.split('/').any(|s| s == "..")
        || lower_target.contains("%2e%2e")
        || lower_target.contains("%5c")
        || raw_target.contains('\\')
    {
        return Response::new(403).text("Forbidden\n");
    }

    let mut res = route_request(req, cfg);
    if is_head {
        res.body.clear();
    }
    res
}

fn route_request(req: &Request, cfg: &SandboxConfig) -> Response {
    let raw_path = req.target.split('?').next().unwrap_or("/");
    let path = match decode_uri_path(raw_path) {
        Ok(p) => p,
        Err(status) => return Response::new(status).text("Bad Request\n"),
    };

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
            "liveConnected": cfg.live_port.is_some() && cfg.live_token.is_some(),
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
            SandboxMode::Html => {
                inject_live_script_in_memory(&src, cfg.live_port, cfg.live_token.as_deref())
            }
            SandboxMode::Component => {
                let (comp_name, props) = infer_component_signature(&src);
                render_component_stage(
                    target_name,
                    &src,
                    &comp_name,
                    &props,
                    cfg.live_port,
                    cfg.live_token.as_deref(),
                )
            }
        };
        return Response::new(200)
            .header("Content-Type", "text/html; charset=utf-8")
            .header("Cache-Control", "no-store")
            .text(&body);
    }

    match resolve_jailed_asset(&cfg.root_dir, raw_path) {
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
        Err(status) => Response::new(status).text(match status {
            400 => "Bad Request\n",
            403 => "Forbidden\n",
            _ => "Not Found\n",
        }),
    }
}

fn resolve_live_helper(
    args: &Args,
    root_dir: &Path,
    env: &crate::util::Env,
) -> Result<(Option<u16>, Option<String>), String> {
    if args.no_live {
        return Ok((None, None));
    }
    let root_str = root_dir.to_string_lossy().into_owned();

    if let Some(explicit_port) = args.live_port {
        if let Some(ref tok) = args.live_token {
            return Ok((Some(explicit_port), Some(tok.clone())));
        }
        // Try to match the token from the recorded live server for this root.
        if let Some((info, _)) = read_live_server_info(&root_str, env) {
            let p = info.raw.get("port").and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok());
            let t = info.raw.get("token").and_then(Value::as_str).map(String::from);
            if p == Some(explicit_port) {
                if let Some(tok) = t {
                    return Ok((Some(explicit_port), Some(tok)));
                }
            }
        }
        return Err(format!(
            "--live-port {explicit_port} needs --live-token <TOKEN> (live-server requires a token for /live.js)\n{USAGE}"
        ));
    }

    // Reuse an already-running, responsive live-server if present.
    if let Some((info, _)) = read_live_server_info(&root_str, env) {
        let p = info.raw.get("port").and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok());
        let t = info.raw.get("token").and_then(Value::as_str).map(String::from);
        if let (Some(port), Some(tok)) = (p, t) {
            if probe_status(port, &tok, 500) {
                return Ok((Some(port), Some(tok)));
            }
        }
    }

    // Fresh standalone run: boot a detached live-server so Live works out of the box.
    if let Some(record) = spawn_detached(&root_str, env) {
        let p = record.get("port").and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok());
        let t = record.get("token").and_then(Value::as_str).map(String::from);
        if let (Some(port), Some(tok)) = (p, t) {
            return Ok((Some(port), Some(tok)));
        }
    }

    Err("Could not start the Impeccable live helper server. Pass --no-live for static preview only, or start `impeccable live-server` and pass --live-port/--live-token.\n".to_string())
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

    let (live_port, live_token) = match resolve_live_helper(&args, &root_dir, &io.env) {
        Ok(pair) => pair,
        Err(msg) => {
            io.err(&msg);
            return if args.live_port.is_some() { 2 } else { 1 };
        }
    };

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
        live_token: live_token.clone(),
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
        "liveConnected": live_port.is_some() && live_token.is_some(),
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
            "--live-token".into(),
            "tok_123".into(),
            "--json".into(),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(parsed.file, "PricingHero.jsx");
        assert_eq!(parsed.port, 9123);
        assert_eq!(parsed.live_port, Some(8400));
        assert_eq!(parsed.live_token.as_deref(), Some("tok_123"));
        assert!(!parsed.no_live);
        assert!(parsed.json);

        assert!(parse_args(&[]).is_err());
        assert!(parse_args(&["a.html".into(), "--port".into(), "nope".into()]).is_err());
        assert!(parse_args(&["a.html".into(), "--live-token".into(), "abc".into()]).is_err());
        assert!(parse_args(&[
            "a.html".into(),
            "--no-live".into(),
            "--live-port".into(),
            "8400".into()
        ])
        .is_err());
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
    fn injects_authenticated_live_script_and_patches_csp_in_memory() {
        let html = r#"<!doctype html><html><head><meta http-equiv="Content-Security-Policy" content="default-src 'self'; script-src 'self'"></head><body><h1>Hi</h1></body></html>"#;
        let out = inject_live_script_in_memory(html, Some(8401), Some("secret+tok"));
        assert!(out.contains("http://localhost:8401/live.js?token=secret%2Btok"));
        assert!(out.find("live.js").unwrap() < out.find("</body>").unwrap());
        // CSP meta must be relaxed for the live helper port in memory.
        assert!(out.contains("http://localhost:8401"));
        assert_eq!(inject_live_script_in_memory(html, None, None), html);
    }

    #[test]
    fn render_component_stage_includes_mount_runtime_and_no_em_dash() {
        let src = r#"export default function Card({ title }) { return <article><h1>{title}</h1></article>; }"#;
        let html = render_component_stage("Card.jsx", src, "Card", &["title".into()], Some(8401), Some("tok"));
        assert!(html.contains("<title>Impeccable Instant Live: Card.jsx</title>"));
        assert!(!html.contains('\u{2014}'));
        assert!(html.contains("id=\"impeccable-component-source\""));
        assert!(html.contains("transpileJsx"));
        assert!(html.contains("http://localhost:8401/live.js?token=tok"));
    }

    #[test]
    fn jailed_asset_decodes_spaces_and_blocks_traversal_and_dotfiles() {
        let dir = std::env::temp_dir().join(format!("impeccable-sandbox-jail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join("style.css"), "body{}").unwrap();
        std::fs::write(dir.join("hero image.png"), "png").unwrap();
        std::fs::write(dir.join(".env"), "SECRET=1").unwrap();
        std::fs::write(dir.join(".git").join("config"), "[core]").unwrap();

        assert!(resolve_jailed_asset(&dir, "/style.css").is_ok());
        assert!(resolve_jailed_asset(&dir, "/hero%20image.png").is_ok());
        assert_eq!(resolve_jailed_asset(&dir, "/../etc/passwd"), Err(403));
        assert_eq!(resolve_jailed_asset(&dir, "/%2e%2e/etc/passwd"), Err(403));
        assert_eq!(resolve_jailed_asset(&dir, "/.env"), Err(403));
        assert_eq!(resolve_jailed_asset(&dir, "/.git/config"), Err(403));
        assert_eq!(resolve_jailed_asset(&dir, "/%2eenv"), Err(403));
        assert_eq!(resolve_jailed_asset(&dir, "/missing.css"), Err(404));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn serves_html_enforces_loopback_guards_and_never_touches_disk() {
        let dir = std::env::temp_dir().join(format!("impeccable-sandbox-http-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let original_html = "<!doctype html><html><body><h1>Bare Page</h1></body></html>";
        let html_path = dir.join("index.html");
        std::fs::write(&html_path, original_html).unwrap();
        std::fs::write(dir.join("hero image.css"), "h1{color:#111}").unwrap();
        std::fs::write(dir.join(".env"), "API_KEY=secret").unwrap();

        let server = SerialServer::bind(("127.0.0.1", 0), 64 * 1024).unwrap();
        let addr = server.local_addr();
        let cfg = SandboxConfig {
            target_file: html_path.clone(),
            root_dir: dir.clone(),
            mode: SandboxMode::Html,
            live_port: Some(8405),
            live_token: Some("tok_abc".into()),
            boot_ms: 4,
        };

        let handle = std::thread::spawn(move || {
            for _ in 0..8 {
                if let Some(ex) = server.recv() {
                    let res = handle_request(&ex.request, &cfg);
                    ex.respond(&res);
                }
            }
        });

        let send_raw = |raw_req: &str| -> String {
            let mut s = TcpStream::connect(addr).unwrap();
            s.write_all(raw_req.as_bytes()).unwrap();
            let mut buf = String::new();
            s.read_to_string(&mut buf).unwrap();
            buf
        };

        let root_resp = send_raw("GET / HTTP/1.1\r\nHost: 127.0.0.1:9999\r\nConnection: close\r\n\r\n");
        assert!(root_resp.starts_with("HTTP/1.1 200"));
        assert!(root_resp.contains("Bare Page"));
        assert!(root_resp.contains("http://localhost:8405/live.js?token=tok_abc"));

        let css_resp = send_raw("GET /hero%20image.css HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        assert!(css_resp.starts_with("HTTP/1.1 200"));
        assert!(css_resp.contains("text/css"));
        assert!(css_resp.contains("h1{color:#111}"));

        // Traversal blocked.
        let trav_resp = send_raw("GET /../secret.txt HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        assert!(trav_resp.starts_with("HTTP/1.1 403"));

        // Hidden dotfile blocked.
        let env_resp = send_raw("GET /.env HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        assert!(env_resp.starts_with("HTTP/1.1 403"));

        // DNS-rebinding non-loopback Host blocked.
        let rebind_resp = send_raw("GET / HTTP/1.1\r\nHost: evil.example:8080\r\nConnection: close\r\n\r\n");
        assert!(rebind_resp.starts_with("HTTP/1.1 403"));

        // Cross-site Origin blocked.
        let xsite_resp = send_raw("GET / HTTP/1.1\r\nHost: localhost\r\nOrigin: https://evil.example\r\nConnection: close\r\n\r\n");
        assert!(xsite_resp.starts_with("HTTP/1.1 403"));

        // Sec-Fetch-Site: cross-site blocked.
        let sfs_resp = send_raw("GET / HTTP/1.1\r\nHost: localhost\r\nSec-Fetch-Site: cross-site\r\nConnection: close\r\n\r\n");
        assert!(sfs_resp.starts_with("HTTP/1.1 403"));

        // Mutating POST method rejected with 405.
        let post_resp = send_raw("POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        assert!(post_resp.starts_with("HTTP/1.1 405"));

        handle.join().unwrap();

        // Confirm zero bytes touched on disk.
        assert_eq!(std::fs::read_to_string(&html_path).unwrap(), original_html);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
