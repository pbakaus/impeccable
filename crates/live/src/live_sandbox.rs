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

/// Self-contained inline browser JSX/TSX transpiler + mini React-compatible DOM
/// reconciler so standalone JSX/TSX/JS components render live in `#sandbox-mount`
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
  const UNITLESS_CSS = new Set([
    'animationIterationCount', 'aspectRatio', 'borderImageOutset', 'borderImageSlice',
    'borderImageWidth', 'boxFlex', 'boxFlexGroup', 'boxOrdinalGroup', 'columnCount',
    'columns', 'flex', 'flexGrow', 'flexPositive', 'flexShrink', 'flexNegative',
    'flexOrder', 'gridArea', 'gridRow', 'gridRowEnd', 'gridRowSpan', 'gridRowStart',
    'gridColumn', 'gridColumnEnd', 'gridColumnSpan', 'gridColumnStart', 'fontWeight',
    'lineClamp', 'lineHeight', 'opacity', 'order', 'orphans', 'scale', 'tabSize',
    'widows', 'zIndex', 'zoom', 'fillOpacity', 'floodOpacity', 'stopOpacity',
    'strokeDasharray', 'strokeDashoffset', 'strokeMiterlimit', 'strokeOpacity', 'strokeWidth',
  ]);
  const BOOL_DOM_PROPS = new Set(['checked', 'disabled', 'selected', 'readOnly', 'multiple']);

  let hookStates = [];
  let hookIdx = 0;
  let pendingEffects = [];
  let flushingEffects = false;
  let rerenderScheduled = false;
  let rerenderFn = null;
  const domMeta = new WeakMap();

  function scheduleRerender() {
    if (!rerenderFn) return;
    if (rerenderScheduled) return;
    rerenderScheduled = true;
    queueMicrotask(() => {
      rerenderScheduled = false;
      if (rerenderFn) rerenderFn();
    });
  }

  function depsChanged(prev, next) {
    if (next === undefined || prev === undefined) return true;
    if (!Array.isArray(prev) || !Array.isArray(next) || prev.length !== next.length) return true;
    for (let k = 0; k < next.length; k++) {
      if (!Object.is(prev[k], next[k])) return true;
    }
    return false;
  }

  function useState(initial) {
    const idx = hookIdx++;
    if (hookStates.length <= idx) {
      hookStates[idx] = typeof initial === 'function' ? initial() : initial;
    }
    const setState = (next) => {
      const prev = hookStates[idx];
      const value = typeof next === 'function' ? next(prev) : next;
      hookStates[idx] = value;
      if (!Object.is(prev, value) && rerenderFn) {
        if (flushingEffects) scheduleRerender();
        else rerenderFn();
      }
    };
    return [hookStates[idx], setState];
  }
  function useMemo(fn, deps) {
    const idx = hookIdx++;
    const slot = hookStates[idx];
    if (!slot || depsChanged(slot.deps, deps)) {
      const value = fn();
      hookStates[idx] = { value, deps };
      return value;
    }
    return slot.value;
  }
  function useCallback(fn, deps) {
    return useMemo(() => fn, deps);
  }
  function useRef(initial) {
    const idx = hookIdx++;
    if (hookStates.length <= idx) hookStates[idx] = { current: initial };
    return hookStates[idx];
  }
  function useEffect(fn, deps) {
    const idx = hookIdx++;
    const slot = hookStates[idx];
    if (!slot || depsChanged(slot.deps, deps)) {
      const nextSlot = { deps, cleanup: slot ? slot.cleanup : null };
      hookStates[idx] = nextSlot;
      pendingEffects.push({ slot: nextSlot, fn });
    }
  }

  function flattenVNodes(input, out) {
    if (input === null || input === undefined || typeof input === 'boolean') return;
    if (Array.isArray(input)) {
      for (const item of input) flattenVNodes(item, out);
      return;
    }
    if (input && typeof input === 'object' && input.__vnode) {
      if (input.tag === Fragment) {
        flattenVNodes(input.children, out);
      } else {
        out.push(input);
      }
      return;
    }
    out.push({ __vnode: true, __text: true, text: String(input) });
  }

  function h(tag, attrs, ...children) {
    if (tag === Fragment) {
      const flat = [];
      flattenVNodes(children, flat);
      return { __vnode: true, tag: Fragment, attrs: null, children: flat };
    }
    if (typeof tag === 'function') {
      return tag({ ...(attrs || {}), children: children.length === 1 ? children[0] : children });
    }
    const flat = [];
    flattenVNodes(children, flat);
    return { __vnode: true, tag: String(tag), attrs: attrs || null, children: flat };
  }

  function eventNameFor(el, propKey) {
    const raw = propKey.slice(2).toLowerCase();
    if (raw === 'change') {
      const tag = (el.tagName || '').toUpperCase();
      if (tag === 'TEXTAREA') return 'input';
      if (tag === 'INPUT') {
        const type = String(el.type || 'text').toLowerCase();
        if (type !== 'checkbox' && type !== 'radio' && type !== 'file') return 'input';
      }
    }
    return raw;
  }

  function applyStyle(el, nextStyle, prevStyle) {
    if (typeof nextStyle === 'string') {
      el.setAttribute('style', nextStyle);
      return;
    }
    if (prevStyle && typeof prevStyle === 'object') {
      for (const sk of Object.keys(prevStyle)) {
        if (!nextStyle || !(sk in nextStyle)) {
          if (sk.startsWith('--')) el.style.removeProperty(sk);
          else el.style[sk] = '';
        }
      }
    }
    if (!nextStyle || typeof nextStyle !== 'object') return;
    for (const [sk, sv] of Object.entries(nextStyle)) {
      if (sv === null || sv === undefined || sv === false) {
        if (sk.startsWith('--')) el.style.removeProperty(sk);
        else el.style[sk] = '';
      } else if (sk.startsWith('--')) {
        el.style.setProperty(sk, String(sv));
      } else if (typeof sv === 'number' && sv !== 0 && !UNITLESS_CSS.has(sk)) {
        el.style[sk] = sv + 'px';
      } else {
        el.style[sk] = String(sv);
      }
    }
  }

  function patchProps(el, prevAttrs, nextAttrs) {
    const prev = prevAttrs || {};
    const next = nextAttrs || {};
    let meta = domMeta.get(el);
    if (!meta) {
      meta = { attrs: {}, listeners: new Map() };
      domMeta.set(el, meta);
    }

    for (const [k, v] of Object.entries(prev)) {
      if (k === 'key' || k === 'ref' || k === 'children') continue;
      if (k in next) continue;
      if (k.startsWith('on') && typeof v === 'function') {
        const entry = meta.listeners.get(k);
        if (entry) {
          el.removeEventListener(entry.event, entry.fn);
          meta.listeners.delete(k);
        }
      } else if (k === 'style') {
        applyStyle(el, null, v);
      } else if (k === 'className' || k === 'class') {
        el.removeAttribute('class');
      } else if (k === 'htmlFor') {
        el.removeAttribute('for');
      } else if (BOOL_DOM_PROPS.has(k)) {
        el[k] = false;
        el.removeAttribute(k.toLowerCase());
      } else {
        el.removeAttribute(k);
      }
    }

    for (const [k, v] of Object.entries(next)) {
      if (k === 'key' || k === 'children') continue;
      if (k === 'ref') {
        if (typeof v === 'function') v(el);
        else if (v && typeof v === 'object') v.current = el;
        continue;
      }
      if (k.startsWith('on')) {
        const prevEntry = meta.listeners.get(k);
        if (typeof v !== 'function') {
          if (prevEntry) {
            el.removeEventListener(prevEntry.event, prevEntry.fn);
            meta.listeners.delete(k);
          }
          continue;
        }
        const ev = eventNameFor(el, k);
        if (prevEntry && prevEntry.event === ev && prevEntry.fn === v) continue;
        if (prevEntry) el.removeEventListener(prevEntry.event, prevEntry.fn);
        el.addEventListener(ev, v);
        meta.listeners.set(k, { event: ev, fn: v });
        continue;
      }
      if (k === 'style') {
        applyStyle(el, v, prev.style);
        continue;
      }
      if (v === null || v === undefined || v === false) {
        if (k === 'className' || k === 'class') el.removeAttribute('class');
        else if (k === 'htmlFor') el.removeAttribute('for');
        else if (BOOL_DOM_PROPS.has(k)) { el[k] = false; el.removeAttribute(k.toLowerCase()); }
        else el.removeAttribute(k);
        continue;
      }
      if (k === 'className' || k === 'class') {
        if (el.getAttribute('class') !== String(v)) el.setAttribute('class', String(v));
      } else if (k === 'htmlFor') {
        if (el.getAttribute('for') !== String(v)) el.setAttribute('for', String(v));
      } else if (k === 'value' && ('value' in el)) {
        const str = String(v);
        if (el.value !== str) el.value = str;
      } else if (BOOL_DOM_PROPS.has(k)) {
        el[k] = Boolean(v);
        if (v) el.setAttribute(k.toLowerCase(), '');
        else el.removeAttribute(k.toLowerCase());
      } else if (v === true) {
        el.setAttribute(k, '');
      } else if (el.getAttribute(k) !== String(v)) {
        el.setAttribute(k, String(v));
      }
    }
    meta.attrs = next;
  }

  function createDom(vnode) {
    if (vnode.__text) return document.createTextNode(vnode.text);
    const el = SVG_TAGS.has(vnode.tag)
      ? document.createElementNS(SVG_NS, vnode.tag)
      : document.createElement(vnode.tag);
    patchProps(el, null, vnode.attrs);
    for (const child of vnode.children) {
      el.appendChild(createDom(child));
    }
    return el;
  }

  function sameDomTag(domNode, vnode) {
    if (domNode.nodeType !== Node.ELEMENT_NODE) return false;
    const expected = SVG_TAGS.has(vnode.tag) ? vnode.tag : vnode.tag.toLowerCase();
    const actual = domNode.namespaceURI === SVG_NS ? domNode.localName : domNode.tagName.toLowerCase();
    if (actual !== expected) return false;
    const prevKey = domMeta.get(domNode)?.attrs?.key;
    const nextKey = vnode.attrs?.key;
    return prevKey === nextKey;
  }

  function patchChildren(parentDom, nextList) {
    for (let k = 0; k < nextList.length; k++) {
      const next = nextList[k];
      const existing = parentDom.childNodes[k];
      if (!existing) {
        parentDom.appendChild(createDom(next));
      } else if (next.__text && existing.nodeType === Node.TEXT_NODE) {
        if (existing.nodeValue !== next.text) existing.nodeValue = next.text;
      } else if (!next.__text && sameDomTag(existing, next)) {
        const prevAttrs = domMeta.get(existing)?.attrs || null;
        patchProps(existing, prevAttrs, next.attrs);
        patchChildren(existing, next.children);
      } else {
        parentDom.replaceChild(createDom(next), existing);
      }
    }
    while (parentDom.childNodes.length > nextList.length) {
      parentDom.removeChild(parentDom.lastChild);
    }
  }

  function flushEffects() {
    const batch = pendingEffects;
    pendingEffects = [];
    flushingEffects = true;
    try {
      for (const item of batch) {
        if (typeof item.slot.cleanup === 'function') {
          try { item.slot.cleanup(); } catch (_) {}
          item.slot.cleanup = null;
        }
        const ret = item.fn();
        if (typeof ret === 'function') {
          item.slot.cleanup = ret;
        }
      }
    } finally {
      flushingEffects = false;
    }
  }

  function stripModuleAndTs(src, allowModule = true) {
    const len = src.length;
    let i = 0;
    let out = '';
    let defaultExportName = null;

    const isIdentStart = (c) => /[A-Za-z_$]/.test(c || '');
    const isIdentPart = (c) => /[A-Za-z0-9_$]/.test(c || '');
    const jsxAllowedAfter = new Set(['', '(', '[', '{', ',', ':', '?', '=', '=>', '&&', '||', '!', 'return']);

    function readString(pos) {
      const q = src[pos];
      let j = pos + 1;
      while (j < len) {
        if (src[j] === '\\' && j + 1 < len) { j += 2; continue; }
        if (src[j] === q) { j++; break; }
        j++;
      }
      return j;
    }

    function readComment(pos) {
      if (src[pos] === '/' && src[pos + 1] === '/') {
        let j = pos + 2;
        while (j < len && src[j] !== '\n') j++;
        return j;
      }
      if (src[pos] === '/' && src[pos + 1] === '*') {
        let j = pos + 2;
        while (j < len && !(src[j] === '*' && src[j + 1] === '/')) j++;
        return j < len ? j + 2 : len;
      }
      return pos;
    }

    function skipWsAndComments(pos) {
      let j = pos;
      while (j < len) {
        if (/\s/.test(src[j])) { j++; continue; }
        const cEnd = readComment(j);
        if (cEnd > j) { j = cEnd; continue; }
        break;
      }
      return j;
    }

    function skipBalanced(pos, openCh, closeCh) {
      let depth = 0;
      let j = pos;
      while (j < len) {
        const cEnd = readComment(j);
        if (cEnd > j) { j = cEnd; continue; }
        const ch = src[j];
        if (ch === '\'' || ch === '"' || ch === '`') { j = readString(j); continue; }
        if (ch === openCh) depth++;
        else if (ch === closeCh) { depth--; if (depth === 0) return j + 1; }
        j++;
      }
      return j;
    }

    function copyJsxElement(pos) {
      let j = pos;
      let buf = '<';
      j++; // consume '<'
      const isFrag = src[j] === '>';
      let selfClosing = false;
      if (isFrag) {
        buf += '>';
        j++;
      } else {
        while (j < len && /[A-Za-z0-9_$.-]/.test(src[j])) buf += src[j++];
        while (j < len) {
          const ch = src[j];
          if (ch === '/' && src[j + 1] === '>') {
            selfClosing = true;
            buf += '/>';
            j += 2;
            break;
          }
          if (ch === '>') {
            buf += '>';
            j++;
            break;
          }
          if (ch === '\'' || ch === '"') {
            const end = readString(j);
            buf += src.slice(j, end);
            j = end;
            continue;
          }
          if (ch === '{') {
            const end = skipBalanced(j, '{', '}');
            buf += '{' + stripModuleAndTs(src.slice(j + 1, end - 1), false) + '}';
            j = end;
            continue;
          }
          buf += src[j++];
        }
      }
      if (!selfClosing) {
        while (j < len) {
          if (src[j] === '<' && src[j + 1] === '/') {
            const closeStart = j;
            j += 2;
            while (j < len && src[j] !== '>') j++;
            if (j < len) j++;
            buf += src.slice(closeStart, j);
            break;
          }
          if (src[j] === '<' && (src[j + 1] === '>' || /[A-Za-z_]/.test(src[j + 1] || ''))) {
            const child = copyJsxElement(j);
            buf += child.text;
            j = child.end;
            continue;
          }
          if (src[j] === '{') {
            const end = skipBalanced(j, '{', '}');
            buf += '{' + stripModuleAndTs(src.slice(j + 1, end - 1), false) + '}';
            j = end;
            continue;
          }
          buf += src[j++];
        }
      }
      return { text: buf, end: j };
    }

    function skipTypeExpr(pos, stopChars) {
      let j = pos;
      let paren = 0, brace = 0, bracket = 0, angle = 0;
      while (j < len) {
        const cEnd = readComment(j);
        if (cEnd > j) { j = cEnd; continue; }
        const ch = src[j];
        if (ch === '\'' || ch === '"' || ch === '`') { j = readString(j); continue; }
        if (paren === 0 && brace === 0 && bracket === 0 && angle === 0) {
          if (stopChars.includes(ch)) break;
          if (ch === '=' && src[j + 1] === '>' && stopChars.includes('=>')) break;
          if (ch === '=' && src[j + 1] !== '>' && stopChars.includes('=')) break;
        }
        if (ch === '(') paren++;
        else if (ch === ')') { if (paren === 0) break; paren--; }
        else if (ch === '{') brace++;
        else if (ch === '}') { if (brace === 0) break; brace--; }
        else if (ch === '[') bracket++;
        else if (ch === ']') { if (bracket === 0) break; bracket--; }
        else if (ch === '<') angle++;
        else if (ch === '>' && src[j - 1] !== '=') { if (angle > 0) angle--; }
        j++;
      }
      return j;
    }

    function stripParamList(inner) {
      // Strip TS parameter type annotations (`a: string`, `b?: number = 1`, `{ x }: Props`)
      // while preserving default values, nested destructuring, and strings.
      let p = 0;
      const n = inner.length;
      let res = '';
      let depth = 0;
      let inDefault = false;
      while (p < n) {
        const ch = inner[p];
        if (ch === '\'' || ch === '"' || ch === '`') {
          const q = ch;
          res += inner[p++];
          while (p < n) {
            const c2 = inner[p++];
            res += c2;
            if (c2 === '\\' && p < n) res += inner[p++];
            else if (c2 === q) break;
          }
          continue;
        }
        if (ch === '{' || ch === '[' || ch === '(') { depth++; res += inner[p++]; continue; }
        if (ch === '}' || ch === ']' || ch === ')') { depth = Math.max(0, depth - 1); res += inner[p++]; continue; }
        if (depth === 0 && ch === ',') { inDefault = false; res += inner[p++]; continue; }
        if (depth === 0 && ch === '=' && inner[p + 1] !== '>') { inDefault = true; res += inner[p++]; continue; }
        if (depth === 0 && !inDefault && ch === '?') {
          let look = p + 1;
          while (look < n && /\s/.test(inner[look])) look++;
          if (inner[look] === ':' || inner[look] === ',' || inner[look] === '=' || look >= n) {
            p++;
            continue;
          }
        }
        if (depth === 0 && !inDefault && ch === ':') {
          p++;
          let td = 0, ta = 0;
          while (p < n) {
            const tc = inner[p];
            if (tc === '\'' || tc === '"' || tc === '`') {
              const q = tc; p++;
              while (p < n) {
                if (inner[p] === '\\' && p + 1 < n) { p += 2; continue; }
                if (inner[p] === q) { p++; break; }
                p++;
              }
              continue;
            }
            if (td === 0 && ta === 0 && (tc === ',' || (tc === '=' && inner[p + 1] !== '>'))) break;
            if (tc === '(' || tc === '{' || tc === '[') td++;
            else if (tc === ')' || tc === '}' || tc === ']') td = Math.max(0, td - 1);
            else if (tc === '<') ta++;
            else if (tc === '>' && inner[p - 1] !== '=') ta = Math.max(0, ta - 1);
            p++;
          }
          continue;
        }
        res += inner[p++];
      }
      return res;
    }

    function matchKeywordAt(pos, kw) {
      if (!src.startsWith(kw, pos)) return false;
      const before = pos > 0 ? src[pos - 1] : '';
      const after = src[pos + kw.length] || '';
      return !isIdentPart(before) && !isIdentPart(after);
    }

    function trySkipImport(pos) {
      let j = skipWsAndComments(pos + 6);
      // Side-effect import: `import 'foo'` / `import "foo"`
      if (src[j] === '\'' || src[j] === '"') {
        j = readString(j);
        while (j < len && (src[j] === ' ' || src[j] === '\t')) j++;
        if (src[j] === ';') j++;
        return j;
      }
      // Binding import: scan clause until `from` followed by quoted module specifier.
      let brace = 0;
      while (j < len) {
        const cEnd = readComment(j);
        if (cEnd > j) { j = cEnd; continue; }
        const ch = src[j];
        if (ch === '\'' || ch === '"') { j = readString(j); continue; }
        if (ch === '{') { brace++; j++; continue; }
        if (ch === '}') { brace = Math.max(0, brace - 1); j++; continue; }
        if (brace === 0 && matchKeywordAt(j, 'from')) {
          let k = skipWsAndComments(j + 4);
          if (src[k] === '\'' || src[k] === '"') {
            k = readString(k);
            while (k < len && (src[k] === ' ' || src[k] === '\t')) k++;
            if (src[k] === ';') k++;
            return k;
          }
        }
        if (brace === 0 && ch === ';') return pos;
        j++;
      }
      return pos;
    }

    function trySkipInterface(pos) {
      let j = skipWsAndComments(pos + 9);
      if (!isIdentStart(src[j])) return pos;
      while (j < len && src[j] !== '{' && src[j] !== ';') {
        if (src[j] === '<') { j = skipBalanced(j, '<', '>'); continue; }
        j++;
      }
      if (src[j] === '{') return skipBalanced(j, '{', '}');
      return pos;
    }

    function trySkipTypeAlias(pos) {
      let j = skipWsAndComments(pos + 4);
      if (!isIdentStart(src[j])) return pos;
      while (j < len && isIdentPart(src[j])) j++;
      j = skipWsAndComments(j);
      if (src[j] === '<') j = skipBalanced(j, '<', '>');
      j = skipWsAndComments(j);
      if (src[j] !== '=') return pos;
      j++;
      let paren = 0, brace = 0, bracket = 0, angle = 0;
      while (j < len) {
        const cEnd = readComment(j);
        if (cEnd > j) { j = cEnd; continue; }
        const ch = src[j];
        if (ch === '\'' || ch === '"' || ch === '`') { j = readString(j); continue; }
        if (ch === '(') paren++;
        else if (ch === ')') paren = Math.max(0, paren - 1);
        else if (ch === '{') brace++;
        else if (ch === '}') {
          brace = Math.max(0, brace - 1);
          if (paren === 0 && brace === 0 && bracket === 0 && angle === 0) {
            let k = j + 1;
            while (k < len && (src[k] === ' ' || src[k] === '\t')) k++;
            if (src[k] === ';') return k + 1;
            if (src[k] === '\n' || k >= len) return k;
          }
        }
        else if (ch === '[') bracket++;
        else if (ch === ']') bracket = Math.max(0, bracket - 1);
        else if (ch === '<') angle++;
        else if (ch === '>' && src[j - 1] !== '=') angle = Math.max(0, angle - 1);
        else if (paren === 0 && brace === 0 && bracket === 0 && angle === 0) {
          if (ch === ';') return j + 1;
          if (ch === '\n') {
            const nextNonWs = skipWsAndComments(j + 1);
            if (src[nextNonWs] !== '|' && src[nextNonWs] !== '&') return j;
          }
        }
        j++;
      }
      return j;
    }

    let atStmtStart = true;
    let topBrace = 0;
    let topParen = 0;
    let prevToken = '';
    while (i < len) {
      const cEnd = readComment(i);
      if (cEnd > i) { out += src.slice(i, cEnd); i = cEnd; continue; }
      const ch = src[i];
      if (ch === '\'' || ch === '"' || ch === '`') {
        const end = readString(i);
        out += src.slice(i, end);
        i = end;
        prevToken = 'lit';
        atStmtStart = false;
        continue;
      }
      if (ch === '\n') { out += ch; i++; atStmtStart = true; continue; }
      if (ch === ';') { out += ch; i++; prevToken = ';'; atStmtStart = true; continue; }
      if (ch === ' ' || ch === '\t' || ch === '\r') { out += ch; i++; continue; }

      // Copy JSX elements verbatim (recursing only into `{ ... }` JS slots) so JSX text
      // never perturbs bracket depth or triggers module/type rewrites.
      if (ch === '<' && jsxAllowedAfter.has(prevToken) && (src[i + 1] === '>' || /[A-Za-z_]/.test(src[i + 1] || ''))) {
        const jsx = copyJsxElement(i);
        out += jsx.text;
        i = jsx.end;
        prevToken = 'jsx';
        atStmtStart = false;
        continue;
      }

      const atTopStmt = allowModule && atStmtStart && topBrace === 0 && topParen === 0;
      if (atTopStmt && matchKeywordAt(i, 'import')) {
        const next = trySkipImport(i);
        if (next > i) { i = next; prevToken = ''; continue; }
      }
      if (atTopStmt && matchKeywordAt(i, 'export')) {
        let j = skipWsAndComments(i + 6);
        if (matchKeywordAt(j, 'interface')) {
          const end = trySkipInterface(j);
          if (end > j) { i = end; prevToken = ''; continue; }
        }
        if (matchKeywordAt(j, 'type')) {
          const end = trySkipTypeAlias(j);
          if (end > j) { i = end; prevToken = ''; continue; }
        }
        if (matchKeywordAt(j, 'default')) {
          let k = skipWsAndComments(j + 7);
          const isAsync = matchKeywordAt(k, 'async');
          let fnPos = isAsync ? skipWsAndComments(k + 5) : k;
          if (matchKeywordAt(fnPos, 'function')) {
            let afterFn = skipWsAndComments(fnPos + 8);
            if (src[afterFn] === '(' || src[afterFn] === '<') {
              // Anonymous default function: `export default function (...)`
              out += 'const __defaultExport = ' + (isAsync ? 'async ' : '');
              i = fnPos;
              prevToken = '=';
              atStmtStart = false;
              continue;
            }
            if (isIdentStart(src[afterFn])) {
              let nameEnd = afterFn;
              while (nameEnd < len && isIdentPart(src[nameEnd])) nameEnd++;
              defaultExportName = src.slice(afterFn, nameEnd);
              out += isAsync ? 'async ' : '';
              i = fnPos;
              prevToken = '';
              atStmtStart = false;
              continue;
            }
          }
          out += 'const __defaultExport = ';
          i = k;
          prevToken = '=';
          atStmtStart = false;
          continue;
        }
        if (src[j] === '{') {
          let end = skipBalanced(j, '{', '}');
          while (end < len && (src[end] === ' ' || src[end] === '\t')) end++;
          if (src[end] === ';') end++;
          i = end;
          prevToken = '';
          continue;
        }
        if (matchKeywordAt(j, 'function') || matchKeywordAt(j, 'const') || matchKeywordAt(j, 'let') || matchKeywordAt(j, 'var') || matchKeywordAt(j, 'async')) {
          i = j;
          prevToken = '';
          atStmtStart = false;
          continue;
        }
      }
      // Type-only declarations are valid both at module scope and inside function bodies.
      if (atStmtStart && matchKeywordAt(i, 'interface')) {
        const end = trySkipInterface(i);
        if (end > i) { i = end; prevToken = ''; continue; }
      }
      if (atStmtStart && matchKeywordAt(i, 'type')) {
        const end = trySkipTypeAlias(i);
        if (end > i) { i = end; prevToken = ''; continue; }
      }

      // Variable type annotations: `const label: string = ...`
      if (matchKeywordAt(i, 'const') || matchKeywordAt(i, 'let') || matchKeywordAt(i, 'var')) {
        const kw = src.startsWith('const', i) ? 'const' : (src.startsWith('let', i) ? 'let' : 'var');
        let j = skipWsAndComments(i + kw.length);
        let bindStart = j;
        if (src[j] === '{') j = skipBalanced(j, '{', '}');
        else if (src[j] === '[') j = skipBalanced(j, '[', ']');
        else if (isIdentStart(src[j])) { while (j < len && isIdentPart(src[j])) j++; }
        const bindEnd = j;
        const colonPos = skipWsAndComments(j);
        if (bindEnd > bindStart && src[colonPos] === ':') {
          const typeEnd = skipTypeExpr(colonPos + 1, ['=', ';', '\n']);
          if (src[typeEnd] === '=') {
            out += kw + ' ' + src.slice(bindStart, bindEnd) + ' ';
            i = typeEnd;
            prevToken = 'ident';
            atStmtStart = false;
            continue;
          }
        }
      }

      // Function declarations/expressions: `function Foo<T>(a: string): JSX.Element {`
      if (matchKeywordAt(i, 'function')) {
        let j = skipWsAndComments(i + 8);
        let fnName = '';
        if (isIdentStart(src[j])) {
          const ns = j;
          while (j < len && isIdentPart(src[j])) j++;
          fnName = src.slice(ns, j);
          j = skipWsAndComments(j);
        }
        if (src[j] === '<') {
          j = skipBalanced(j, '<', '>');
          j = skipWsAndComments(j);
        }
        if (src[j] === '(') {
          const closeParen = skipBalanced(j, '(', ')');
          const cleanedParams = stripParamList(src.slice(j + 1, closeParen - 1));
          let after = skipWsAndComments(closeParen);
          if (src[after] === ':') {
            after = skipTypeExpr(after + 1, ['{']);
          }
          out += 'function' + (fnName ? ' ' + fnName : '') + '(' + cleanedParams + ') ';
          i = after;
          prevToken = ')';
          atStmtStart = false;
          continue;
        }
      }

      // Arrow functions with typed params or return type: `(a: string): number =>`
      if (ch === '(') {
        const closeParen = skipBalanced(i, '(', ')');
        let after = skipWsAndComments(closeParen);
        let arrowPos = -1;
        if (src[after] === '=' && src[after + 1] === '>') {
          arrowPos = after;
        } else if (src[after] === ':') {
          const retEnd = skipTypeExpr(after + 1, ['=>', ';', '{', '\n', ',']);
          const check = skipWsAndComments(retEnd);
          if (retEnd > after + 1 && src[check] === '=' && src[check + 1] === '>') {
            arrowPos = check;
          }
        }
        if (arrowPos !== -1) {
          const cleanedParams = stripParamList(src.slice(i + 1, closeParen - 1));
          out += '(' + cleanedParams + ') ';
          i = arrowPos;
          prevToken = ')';
          atStmtStart = false;
          continue;
        }
      }

      if (isIdentStart(ch)) {
        let word = '';
        while (i < len && isIdentPart(src[i])) word += src[i++];
        out += word;
        prevToken = word;
        atStmtStart = false;
        continue;
      }
      if (ch === '=' && src[i + 1] === '>') { out += '=>'; i += 2; prevToken = '=>'; atStmtStart = false; continue; }
      if (ch === '&' && src[i + 1] === '&') { out += '&&'; i += 2; prevToken = '&&'; atStmtStart = false; continue; }
      if (ch === '|' && src[i + 1] === '|') { out += '||'; i += 2; prevToken = '||'; atStmtStart = false; continue; }

      if (ch === '{') { topBrace++; atStmtStart = true; }
      else if (ch === '}') { topBrace = Math.max(0, topBrace - 1); atStmtStart = true; }
      else if (ch === '(') { topParen++; atStmtStart = false; }
      else if (ch === ')') { topParen = Math.max(0, topParen - 1); atStmtStart = false; }
      else { atStmtStart = false; }
      prevToken = ch;
      out += src[i++];
    }

    if (allowModule && defaultExportName) {
      out += `\nconst __defaultExport = ${defaultExportName};\n`;
    }
    return out;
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
    const tsTypeNames = new Set(['const', 'string', 'number', 'boolean', 'any', 'unknown', 'never', 'object', 'void', 'null', 'undefined']);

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
        // Strip TS `as Type` / `as const` assertions in JS expressions (never inside JSX text).
        if (word === 'as' && prevToken && !jsxAllowedAfter.has(prevToken)) {
          let look = i;
          while (look < len && (code[look] === ' ' || code[look] === '\t')) look++;
          let tword = '';
          let tpos = look;
          while (tpos < len && /[A-Za-z0-9_$]/.test(code[tpos])) tword += code[tpos++];
          if (tword && (/^[A-Z]/.test(tword) || tsTypeNames.has(tword))) {
            // Skip full type expression including generics, arrays, and unions (`as Foo<Bar>[] | null`).
            let p = tpos;
            let angle = 0;
            while (p < len) {
              const c = code[p];
              if (c === '<') { angle++; p++; continue; }
              if (c === '>' && angle > 0) { angle--; p++; continue; }
              if (angle > 0) { p++; continue; }
              if (c === '[' && code[p + 1] === ']') { p += 2; continue; }
              if ((c === '|' || c === '&') && code[p + 1] !== c) {
                p++;
                while (p < len && (code[p] === ' ' || code[p] === '\t')) p++;
                while (p < len && /[A-Za-z0-9_$.]/.test(code[p])) p++;
                continue;
              }
              if (c === ' ' || c === '\t') {
                let k = p;
                while (k < len && (code[k] === ' ' || code[k] === '\t')) k++;
                if ((code[k] === '|' || code[k] === '&') && code[k + 1] !== code[k]) {
                  p = k;
                  continue;
                }
              }
              break;
            }
            i = p;
            continue;
          }
        }
        out += word;
        prevToken = word;
        // Strip TS generic call type arguments in JS code only (never inside JSX tags/text):
        // e.g. `useState<string>('')`, `useState<number /* initial */> /* note */ (0)`.
        if (code[i] === '<' && code[i + 1] !== '/') {
          let g = i + 1;
          let depth = 1;
          let insideNoComments = '';
          while (g < len && depth > 0) {
            const gc = code[g];
            if (gc === '/' && code[g + 1] === '/') {
              g += 2;
              while (g < len && code[g] !== '\n') g++;
              continue;
            }
            if (gc === '/' && code[g + 1] === '*') {
              g += 2;
              while (g < len && !(code[g] === '*' && code[g + 1] === '/')) g++;
              if (g < len) g += 2;
              continue;
            }
            if (gc === '\'' || gc === '"' || gc === '`') {
              const q = gc; insideNoComments += gc; g++;
              while (g < len) {
                if (code[g] === '\\' && g + 1 < len) { insideNoComments += code[g] + code[g + 1]; g += 2; continue; }
                insideNoComments += code[g];
                if (code[g] === q) { g++; break; }
                g++;
              }
              continue;
            }
            if (gc === '<') { depth++; insideNoComments += gc; g++; continue; }
            if (gc === '>' && code[g - 1] !== '=') {
              depth--;
              if (depth > 0) insideNoComments += gc;
              g++;
              continue;
            }
            insideNoComments += gc;
            g++;
          }
          if (depth === 0) {
            let afterG = g;
            while (afterG < len) {
              if (/\s/.test(code[afterG])) { afterG++; continue; }
              if (code[afterG] === '/' && code[afterG + 1] === '/') {
                afterG += 2;
                while (afterG < len && code[afterG] !== '\n') afterG++;
                continue;
              }
              if (code[afterG] === '/' && code[afterG + 1] === '*') {
                afterG += 2;
                while (afterG < len && !(code[afterG] === '*' && code[afterG + 1] === '/')) afterG++;
                if (afterG < len) afterG += 2;
                continue;
              }
              break;
            }
            if (
              code[afterG] === '(' &&
              insideNoComments.trim().length > 0 &&
              !/[;&/]|(\|\|)/.test(insideNoComments)
            ) {
              i = afterG;
            }
          }
        }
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
      const nextList = [];
      flattenVNodes(tree, nextList);
      patchChildren(mount, nextList);
      flushEffects();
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
        assert!(html.contains("UNITLESS_CSS"));
        assert!(html.contains("patchChildren"));
        assert!(html.contains("flushEffects"));
        assert!(html.contains("trySkipImport"));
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
