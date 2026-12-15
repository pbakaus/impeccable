// Live via Loop (REN-2916): the one serializer for what leaves the extension for the person's own designer, through
// Loop (CHANNEL.md "Outbound serialization", r2-7 and r3-3). It parses, never runs, and returns text.
// - Drops script, noscript, template, iframe, object and embed, and every `on*` attribute.
// - Keeps attributes from an allow-list only (class, id, style, role, type, aria-*, alt, title, href and src as a path), each
//   value at most 200 characters; `data-*` keeps its name and loses its value.
// - Form controls lose their values; a password, card or one-time-code field also loses its id, classes, labels and
//   text, so none of it names the secret (the agent bridge's lesson, #1829).
// - CSS loses selectors that test attribute values, and its URLs keep scheme, host and path (data: only for images up
//   to 8 KB).
// Stated limit: ordinary page text goes as written; secrets inside text aren't detected.
// A classic script for the content world; adds `outbound` to globalThis.ImpeccableLive.
(() => {
  // Plus every stylesheet, link, base and meta: CSS leaves only through `css`, and nothing in the copy loads or redirects.
  const DROP = new Set(['script', 'noscript', 'noframes', 'template', 'iframe', 'object', 'embed', 'frame', 'frameset', 'style', 'link', 'base', 'meta']);
  // `type` beyond CHANNEL.md's list: what kind of control it is (a checkbox, a password), never a value.
  const KEEP = new Set(['class', 'id', 'style', 'role', 'alt', 'title', 'href', 'src', 'type']);
  const CAP = 200;
  const CONTROLS = new Set(['input', 'textarea', 'select', 'option', 'output']);
  const SECRET_KEYS = /(?:^|\s)(?:current-password|new-password|one-time-code|cc-\S*)(?=\s|$)/i;
  const PASSWORDISH = /passw|pwd/i;
  const PLAIN_INPUT = /^(?:checkbox|radio|button|submit|hidden|file|range|color|image|reset|date|datetime-local|month|time|week)$/i;

  /** A password, card or one-time-code field, as the walks judge one (page-helpers.js `secret`). */
  const isSecret = (el) => (el.localName === 'input' && (el.getAttribute('type') ?? '').toLowerCase() === 'password')
    || el.hasAttribute('data-impeccable-secret-field') || el.hasAttribute('data-impeccable-secret-maybe')
    || SECRET_KEYS.test(el.getAttribute('autocomplete') ?? '')
    || (el.localName === 'input' && !PLAIN_INPUT.test(el.getAttribute('type') ?? '') && ['name', 'id', 'placeholder', 'aria-label'].some((a) => PASSWORDISH.test(el.getAttribute(a) ?? '')));

  // A same-document reference (#id) to an SVG gradient, symbol or filter stays as written when it names an id the
  // element itself carries and sends anyway (`refs`); any other fragment (a token in a link) goes, as before.
  const FRAGMENT = /^#[A-Za-z_][\w.:-]*$/;
  /** A URL as a path alone: no scheme, host, user, query or fragment; a reference in `refs` stays itself. */
  function pathOf(value, refs = new Set()) {
    if (FRAGMENT.test(value.trim())) return refs.has(value.trim()) ? value.trim() : '';
    try { return new URL(value, 'http://x.invalid/').pathname; } catch { return ''; }
  }

  function cleanElement(el, secret, refs) {
    for (const attr of [...el.attributes]) {
      const name = attr.name.toLowerCase();
      if (name.startsWith('data-')) { if (secret) el.removeAttribute(attr.name); else el.setAttribute(attr.name, ''); continue; }
      if (name === 'style') { const kept = inline(attr.value, refs); if (kept) el.setAttribute('style', kept.slice(0, CAP)); else el.removeAttribute('style'); continue; }
      const keep = KEEP.has(name) || name.startsWith('aria-');
      // A secret field keeps only what says what it is: no id, class, label or title can carry its value.
      if (!keep || (secret && !['role', 'style', 'type'].includes(name))) { el.removeAttribute(attr.name); continue; }
      if (name === 'href' || name === 'src') el.setAttribute(attr.name, pathOf(attr.value, refs).slice(0, CAP));
      else if (attr.value.length > CAP) el.setAttribute(attr.name, attr.value.slice(0, CAP));
    }
    // Form controls lose their values: the attribute, a textarea's or option's text, a checked or selected state.
    if (CONTROLS.has(el.localName)) {
      for (const name of ['value', 'checked', 'selected']) el.removeAttribute(name);
      if (el.localName === 'textarea' || el.localName === 'output') el.textContent = '';
    }
    if (secret) el.textContent = '';
  }

  /** `source` (an element's HTML) as it may leave the extension; `secret`: the element itself sits in a secret field. */
  /** `refs`, when given, is filled with the `#id`s the copy may reference: ids it carries outside any secret field. */
  function html(source, { secret: rootSecret = false, hidden = new Set(), refs = new Set() } = {}) {
    const template = document.createElement('template');
    template.innerHTML = String(source ?? '');
    // First, before anything is stripped: every id and class in a secret field (its own and its children's), which CSS
    // could name it by; those selectors don't leave either (`css`).
    const secretRoots = rootSecret ? [...template.content.children] : [...template.content.querySelectorAll('*')].filter(isSecret);
    for (const root of secretRoots) {
      for (const el of [root, ...root.querySelectorAll('*')]) {
        if (el.id) hidden.add(`#${el.id}`);
        for (const c of el.classList) hidden.add(`.${c}`);
      }
    }
    // The ids the copy carries as they are (id is kept, up to its cap), outside a secret field: a reference may name one.
    for (const el of template.content.querySelectorAll('[id]')) {
      const ref = `#${el.id}`;
      if (!hidden.has(ref) && el.id.length <= CAP && !el.closest([...DROP].join(','))) refs.add(ref);
    }
    const stack = [[template.content, rootSecret]];
    while (stack.length) {
      const [node, inSecret] = stack.pop();
      for (const child of [...node.childNodes]) {
        if (child.nodeType === Node.COMMENT_NODE || child.nodeType === Node.PROCESSING_INSTRUCTION_NODE) { child.remove(); continue; }
        if (child.nodeType !== Node.ELEMENT_NODE) { if (inSecret) child.remove(); continue; }
        if (DROP.has(child.localName)) { child.remove(); continue; }
        const secret = inSecret || isSecret(child);
        cleanElement(child, secret, refs);
        stack.push([child, secret]);
      }
    }
    return template.innerHTML;
  }

  const ATTR_VALUE = /\[[^\]]*[~|^$*]?=[^\]]*\]/;
  const URL_TOKEN = /url\(\s*(?:"([^"]*)"|'([^']*)'|([^)]*?))\s*\)/gi;
  const DATA_IMAGE = /^data:image\/(?:png|jpeg|gif|webp|svg\+xml)[;,]/i;

  /** A url() kept to scheme, host and path; a data: URL only when it's an image of at most 8 KB; else none. */
  function urlOf(value, refs) {
    const v = value.trim();
    if (FRAGMENT.test(v)) return refs.has(v) ? v : null;
    if (/^data:/i.test(v)) return DATA_IMAGE.test(v) && v.length <= 8 * 1024 ? v : null;
    try {
      const at = new URL(v, 'http://x.invalid/');
      if (!['http:', 'https:'].includes(at.protocol)) return null;
      return at.origin === 'http://x.invalid' ? at.pathname : `${at.origin}${at.pathname}`;
    } catch { return null; }
  }
  const urls = (text, refs = new Set()) => text.replace(URL_TOKEN, (_, a, b, c) => { const u = urlOf(a ?? b ?? c ?? '', refs); return u === null ? 'none' : `url("${u.replace(/"/g, '%22')}")`; });
  /** Functions that load by a bare string, not url(): a declaration holding one doesn't leave. */
  const LOADS_BY_STRING = /(?:-webkit-)?image-set\s*\(|\bsrc\s*\(|@import|expression\s*\(|-moz-binding|behavior/i;

  /** One declaration block, every value through the same filter: loading functions out, url()s cut to their path. */
  function decls(style, refs = new Set()) {
    const out = [];
    for (let i = 0; i < style.length; i++) {
      const prop = style[i];
      const value = style.getPropertyValue(prop);
      if (LOADS_BY_STRING.test(value) || /\\/.test(value)) continue;
      out.push(`${prop}: ${urls(value, refs)}${style.getPropertyPriority(prop) ? ' !important' : ''};`);
    }
    return out.join(' ');
  }
  /** An inline style attribute, parsed (never applied) and filtered as a rule's declarations are. */
  function inline(value, refs) {
    const probe = document.implementation.createHTMLDocument('').createElement('div');
    probe.setAttribute('style', String(value));
    return decls(probe.style, refs);
  }

  /** A selector list split at its top-level commas only: `:is(.a, .b)` stays one. */
  function topLevel(text) {
    const out = [];
    let depth = 0, quote = '', cur = '';
    for (let i = 0; i < text.length; i++) {
      const ch = text[i];
      if (ch === '\\') { cur += ch + (text[i + 1] ?? ''); i++; continue; }
      if (quote) { if (ch === quote) quote = ''; cur += ch; continue; }
      if (ch === '"' || ch === "'") quote = ch;
      else if (ch === '(' || ch === '[') depth++;
      else if (ch === ')' || ch === ']') depth--;
      else if (ch === ',' && depth === 0) { out.push(cur.trim()); cur = ''; continue; }
      cur += ch;
    }
    if (cur.trim()) out.push(cur.trim());
    return out;
  }
  /** CSS escapes decoded (`#pw\\:x` is `#pw:x`), so a selector is compared with the names as the DOM holds them. */
  const unescape = (sel) => sel.replace(/\\([0-9a-fA-F]{1,6}) ?|\\(.)/gs, (_, hex, ch) => (hex ? String.fromCodePoint(parseInt(hex, 16) || 0xFFFD) : ch));
  const NAME_CHAR = /[\w\u0080-\u{10FFFF}-]/u;
  /** Whether a selector names any of `hidden` (`#id`, `.class`) anywhere in it, nested lists included. */
  function namesAny(sel, hidden) {
    const plain = unescape(sel);
    for (const token of hidden) {
      for (let at = plain.indexOf(token); at >= 0; at = plain.indexOf(token, at + 1)) {
        if (!NAME_CHAR.test(plain[at + token.length] ?? '')) return true;
      }
    }
    return false;
  }

  function walk(rules, hidden, refs) {
    const out = [];
    for (const rule of rules) {
      if (rule instanceof CSSStyleRule) {
        const sels = topLevel(rule.selectorText).filter((s) => s && !ATTR_VALUE.test(s) && !namesAny(s, hidden));
        const body = decls(rule.style, refs);
        if (sels.length && body) out.push(`${sels.join(', ')} { ${body} }`);
      } else if (rule.cssRules && (rule instanceof CSSMediaRule || rule instanceof CSSSupportsRule || (globalThis.CSSContainerRule && rule instanceof CSSContainerRule))) {
        // A condition leaves only when it is plain media or feature queries: no selector(), url(), strings or names.
        if (!/^[A-Za-z0-9\s().:,<>=\/%+*-]*$/.test(rule.conditionText ?? '') || /selector\s*\(|url/i.test(rule.conditionText ?? '')) continue;
        const inner = walk(rule.cssRules, hidden, refs);
        const at = rule instanceof CSSMediaRule ? '@media' : rule instanceof CSSSupportsRule ? '@supports' : '@container';
        if (inner.length) out.push(`${at} ${rule.conditionText} { ${inner.join('\n')} }`);
      } else if (globalThis.CSSLayerBlockRule && rule instanceof CSSLayerBlockRule) {
        // A cascade layer (Tailwind v4 puts everything in one) keeps its styles: its name only when it is a plain one.
        if (rule.name && !/^[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)*$/.test(rule.name)) continue;
        const inner = walk(rule.cssRules, hidden, refs);
        if (inner.length) out.push(`@layer${rule.name ? ` ${rule.name}` : ''} { ${inner.join('\n')} }`);
      }
      // Everything else (@import, @font-face, @layer statements, keyframes…) stays behind.
    }
    return out;
  }

  /** `source` (the CSS that matches an element and its subtree, capture.js) as it may leave the extension. */
  function css(source, hidden = new Set(), refs = new Set()) {
    const sheet = new CSSStyleSheet();
    try { sheet.replaceSync(String(source ?? '')); } catch { return ''; }
    return walk(sheet.cssRules, hidden, refs).join('\n');
  }

  /** A picked element's HTML and CSS as they may leave, together: CSS naming a secret field in it is dropped too. */
  function element(source, cssSource, { secret = false, hidden: around = new Set() } = {}) {
    const hidden = new Set(around);
    const refs = new Set();
    const out = html(source, { secret, hidden, refs });
    return { html: out, css: css(cssSource, hidden, refs) };
  }

  /** SHA-256 hex of bytes (`Uint8Array`) or a string's UTF-8 bytes, synchronous: crypto.subtle isn't on every page, and Loop's state wants it at once. */
  function sha256(s) {
    const m = s instanceof Uint8Array ? s : new TextEncoder().encode(s);
    const n = ((m.length + 9 + 63) >> 6) << 6;
    const b = new Uint8Array(n);
    b.set(m); b[m.length] = 0x80;
    const v = new DataView(b.buffer);
    v.setUint32(n - 8, Math.floor(m.length / 0x20000000)); v.setUint32(n - 4, (m.length << 3) >>> 0);
    const k = SHA_K;
    const h = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    const w = new Uint32Array(64);
    const r = (x, c) => (x >>> c) | (x << (32 - c));
    for (let o = 0; o < n; o += 64) {
      for (let i = 0; i < 16; i++) w[i] = v.getUint32(o + i * 4);
      for (let i = 16; i < 64; i++) w[i] = (w[i - 16] + (r(w[i - 15], 7) ^ r(w[i - 15], 18) ^ (w[i - 15] >>> 3)) + w[i - 7] + (r(w[i - 2], 17) ^ r(w[i - 2], 19) ^ (w[i - 2] >>> 10))) >>> 0;
      let [a, bb, c, d, e, f, g, hh] = h;
      for (let i = 0; i < 64; i++) {
        const t1 = (hh + (r(e, 6) ^ r(e, 11) ^ r(e, 25)) + ((e & f) ^ (~e & g)) + k[i] + w[i]) >>> 0;
        const t2 = ((r(a, 2) ^ r(a, 13) ^ r(a, 22)) + ((a & bb) ^ (a & c) ^ (bb & c))) >>> 0;
        hh = g; g = f; f = e; e = (d + t1) >>> 0; d = c; c = bb; bb = a; a = (t1 + t2) >>> 0;
      }
      [a, bb, c, d, e, f, g, hh].forEach((x, i) => { h[i] = (h[i] + x) >>> 0; });
    }
    return h.map((x) => x.toString(16).padStart(8, '0')).join('');
  }
  const SHA_K = Uint32Array.from('428a2f98 71374491 b5c0fbcf e9b5dba5 3956c25b 59f111f1 923f82a4 ab1c5ed5 d807aa98 12835b01 243185be 550c7dc3 72be5d74 80deb1fe 9bdc06a7 c19bf174 e49b69c1 efbe4786 0fc19dc6 240ca1cc 2de92c6f 4a7484aa 5cb0a9dc 76f988da 983e5152 a831c66d b00327c8 bf597fc7 c6e00bf3 d5a79147 06ca6351 14292967 27b70a85 2e1b2138 4d2c6dfc 53380d13 650a7354 766a0abb 81c2c92e 92722c85 a2bfe8a1 a81a664b c24b8b70 c76c51a3 d192e819 d6990624 f40e3585 106aa070 19a4c116 1e376c08 2748774c 34b0bcb5 391c0cb3 4ed8aa4a 5b9cca4f 682e6ff3 748f82ee 78a5636f 84c87814 8cc70208 90befffa a4506ceb bef9a3f7 c67178f2'.split(' '), (x) => parseInt(x, 16));

  /**
   * What Loop pins for a pick and checks a keep against: legacy `sha256(html + "\n" + css)` for older Loop builds,
   * or length-prefixed `sha256(len(html) ‖ html ‖ len(css) ‖ css)` (8-byte big-endian UTF-8 byte counts) when Loop
   * acknowledges `pickHashV2` in `welcome.capabilities`.
   */
  function hash({ html: h, css: c }, v2 = false) {
    if (!v2) return sha256(`${h ?? ''}\n${c ?? ''}`);
    const enc = new TextEncoder();
    const hb = enc.encode(String(h ?? '')), cb = enc.encode(String(c ?? ''));
    const buf = new Uint8Array(16 + hb.length + cb.length);
    const v = new DataView(buf.buffer);
    v.setUint32(0, Math.floor(hb.length / 0x100000000)); v.setUint32(4, hb.length >>> 0);
    buf.set(hb, 8);
    const off = 8 + hb.length;
    v.setUint32(off, Math.floor(cb.length / 0x100000000)); v.setUint32(off + 4, cb.length >>> 0);
    buf.set(cb, off + 8);
    return sha256(buf);
  }

  (globalThis.ImpeccableLive ??= {}).outbound = { html, css, element, isSecret, hash, unescape };
})();
