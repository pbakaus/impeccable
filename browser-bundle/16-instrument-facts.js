// --- browser-bundle/16-instrument-facts.js ---
// The instrument pass: the geometry only the instruments read
// (Dom::glyph_edges, Dom::drawn_bounds, Dom::centred_x), measured over the
// elements of a capture `__impeccableSnapshot.capture()` just made and keyed
// by their snapshot ids. Pure measurement in client coordinates; every
// decision lives in crates/core/src/instrument.
//
// Exposed as `__impeccableSnapshot.instrumentFacts(capture)` ->
// `{ dpr, glyphs, drawn, centred_x }` | `{ error }`. One source for both
// callers: `impeccable measure` (crates/browser/src/instruments.rs) and the
// extension's align run (extension/content/content-script.js). Run only by
// the instruments, after a capture and with no scroll in between, so a detect
// scan's capture and output are untouched. Not part of the in-page bundle.
__impeccableSnapshot.instrumentFacts = function (cap) {
  if (!cap || !cap.elements) return { error: 'no snapshot capture to measure' };
  const els = cap.elements;
  const idOf = new Map();
  for (let i = 1; i < els.length; i++) if (els[i]) idOf.set(els[i], i);
  const ctx = document.createElement('canvas').getContext('2d');
  const rect = (l, t, r, b) => ({ x: l, y: t, width: r - l, height: b - t, top: t, right: r, bottom: b, left: l });
  // Canvas 2D `ctx.font` only accepts CSS 2.1 `font-variant` (`normal` or
  // `small-caps`); CSS Fonts 4 values like `tabular-nums` or `oldstyle-nums`
  // make the browser silently ignore the whole assignment.
  const font = (cs) => [cs.fontStyle, cs.fontVariantCaps === 'small-caps' ? 'small-caps' : '', cs.fontWeight, cs.fontSize, cs.fontFamily].filter(Boolean).join(' ');
  // What may lead a line before its first letter: quotes, brackets, bullets, dashes.
  const LEAD = /["'“”‘’«»‹›„‚(\[{¿¡*•·–—-]/;
  // Standalone single geometric/icon glyph (e.g. `■`, `▲`, `◆`, `●` inside a
  // status pill): visually an icon measured by its drawn ink, not Latin text.
  const ICON_GLYPH = /^[\u25A0-\u25FF\u2022\u2023\u25E6\u2605\u2606]$/;

  // --- text blocks: each text node belongs to its nearest non-inline box ---
  const blocks = new Map();
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    if (!n.data.trim()) continue;
    const p = n.parentElement;
    if (!p || p.closest('script, style, noscript, template, svg, select, textarea')) continue;
    let blk = null;
    for (let e = p; e; e = e.parentElement) {
      const d = getComputedStyle(e).display;
      if (d !== 'inline' && d !== 'contents') { blk = e; break; }
    }
    if (!blk || !idOf.has(blk)) continue;
    if (!blocks.has(blk)) blocks.set(blk, []);
    blocks.get(blk).push(n);
  }
  function charRect(node, i, len = 1) {
    const r = document.createRange();
    r.setStart(node, i); r.setEnd(node, i + len);
    const q = r.getClientRects();
    return q.length && q[0].width > 0 ? q[0] : null;
  }
  function measureChar(node, ch) {
    ctx.font = font(getComputedStyle(node.parentElement));
    return ctx.measureText(ch);
  }
  const colorAlpha = (c) => {
    if (!c || c === 'transparent') return 0;
    const m = c.match(/\(([^)]+)\)/);
    if (!m) return 1;
    const parts = m[1].split(/[,/\s]+/).filter(Boolean);
    if (parts.length >= 4) {
      const a = parts[3];
      return a.endsWith('%') ? parseFloat(a) / 100 : parseFloat(a);
    }
    return 1;
  };
  const paintsInline = (el) => {
    const cs = getComputedStyle(el);
    if (colorAlpha(cs.backgroundColor) > 0.04) return true;
    if (cs.borderLeftStyle && cs.borderLeftStyle !== 'none' && cs.borderLeftStyle !== 'hidden' && (parseFloat(cs.borderLeftWidth) || 0) > 0 && colorAlpha(cs.borderLeftColor) > 0.04) return true;
    return false;
  };
  const glyphs = [];
  const drawn = [];
  for (const [blk, nodes] of blocks) {
    const rects = [];
    for (const n of nodes) {
      const r = document.createRange();
      r.selectNodeContents(n);
      for (const q of r.getClientRects()) if (q.width > 0.5 && q.height > 0.5) rects.push(q);
    }
    if (!rects.length) continue;
    const lines = [];
    for (const q of rects.slice().sort((a, b) => a.top - b.top || a.left - b.left)) {
      const mid = (q.top + q.bottom) / 2;
      const L = lines.find((l) => mid > l.top && mid < l.bottom);
      if (L) { L.left = Math.min(L.left, q.left); L.right = Math.max(L.right, q.right); L.top = Math.min(L.top, q.top); L.bottom = Math.max(L.bottom, q.bottom); }
      else lines.push({ left: q.left, right: q.right, top: q.top, bottom: q.bottom });
    }
    lines.sort((a, b) => a.top - b.top);
    let first = null, firstLetter = null, done = false, last = null;
    for (const n of nodes) {
      const s = n.data;
      for (let i = 0; i < s.length && !done; ) {
        const cp = s.codePointAt(i);
        const len = cp > 0xffff ? 2 : 1;
        const start = i;
        i += len;
        if (cp >= 0xd800 && cp <= 0xdfff) continue;
        const ch = s.slice(start, start + len);
        if (/\s/.test(ch)) continue;
        const q = charRect(n, start, len);
        if (!q) continue;
        const m = measureChar(n, ch);
        const g = { ch, origin: q.left, ink_left: q.left - m.actualBoundingBoxLeft, node: n, q, m };
        if (!first) first = g;
        if (!LEAD.test(ch)) { if (g !== first) firstLetter = g; done = true; }
      }
      if (done) break;
    }
    for (let k = nodes.length - 1; k >= 0 && !last; k--) {
      const s = nodes[k].data;
      for (let i = s.length; i > 0; ) {
        let len = 1;
        const lo = s.charCodeAt(i - 1);
        if (lo >= 0xdc00 && lo <= 0xdfff && i >= 2) {
          const hi = s.charCodeAt(i - 2);
          if (hi >= 0xd800 && hi <= 0xdbff) len = 2;
        }
        i -= len;
        const cp = s.codePointAt(i);
        if (cp >= 0xd800 && cp <= 0xdfff) continue;
        const ch = s.slice(i, i + len);
        if (/\s/.test(ch)) continue;
        const q = charRect(nodes[k], i, len);
        if (!q) continue;
        const m = measureChar(nodes[k], ch);
        last = { ch, end: q.right, ink_right: q.left + m.actualBoundingBoxRight };
        break;
      }
    }
    const fcs = getComputedStyle((first ? first.node : nodes[0]).parentElement);
    ctx.font = font(fcs);
    const mH = ctx.measureText('H'), mx = ctx.measureText('x');
    const fA = mH.fontBoundingBoxAscent, fD = mH.fontBoundingBoxDescent;
    // A text Range's rect is the font's content area (ascent plus descent)
    // whatever the line-height, so the baseline sits at ascent's share of it.
    const L0 = lines[0];
    const h = L0.bottom - L0.top;
    const baseline = L0.top + (fA + fD > 0 ? h * fA / (fA + fD) : h * 0.8);
    const trimmed = nodes.map((n) => n.data).join('').trim();
    if (first && ICON_GLYPH.test(trimmed)) {
      const l = first.q.left - first.m.actualBoundingBoxLeft;
      const r = first.q.left + first.m.actualBoundingBoxRight;
      const t = baseline - first.m.actualBoundingBoxAscent;
      const b = baseline + first.m.actualBoundingBoxDescent;
      if (r - l >= 1 && b - t >= 1) {
        drawn.push([idOf.get(blk), { rect: rect(l, t, r, b), how: 'glyph ink' }]);
        continue;
      }
    }
    // Single-line badge/pill starting with a geometric icon glyph + space +
    // label text (e.g. `■ CRITICAL`, `▲ WARN`): measure the icon's drawn ink
    // separately so `align.centre-y` checks it against the label's cap middle.
    let outLines = lines;
    if (first && lines.length === 1 && ICON_GLYPH.test(first.ch) && trimmed.length > first.ch.length + 1 && /^\s/.test(trimmed.slice(first.ch.length))) {
      const l = first.q.left - first.m.actualBoundingBoxLeft;
      const r = first.q.left + first.m.actualBoundingBoxRight;
      const t = baseline - first.m.actualBoundingBoxAscent;
      const b = baseline + first.m.actualBoundingBoxDescent;
      if (r - l >= 1 && b - t >= 1) {
        // Find the first non-whitespace character after the leading icon so
        // the label rect starts on the word itself, disjoint from the icon.
        let labelLeft = first.q.right;
        let seenIcon = false;
        for (const n of nodes) {
          const s = n.data;
          for (let i = 0; i < s.length; ) {
            const cp = s.codePointAt(i);
            const len = cp > 0xffff ? 2 : 1;
            const start = i;
            i += len;
            if (cp >= 0xd800 && cp <= 0xdfff) continue;
            const ch = s.slice(start, start + len);
            if (/\s/.test(ch)) continue;
            if (!seenIcon) { seenIcon = true; continue; }
            const q = charRect(n, start, len);
            if (q) { labelLeft = q.left; break; }
          }
          if (seenIcon && labelLeft > first.q.right) break;
        }
        if (labelLeft > r && L0.right - labelLeft >= 2) {
          drawn.push([idOf.get(blk), { rect: rect(l, t, r, b), how: 'glyph ink' }]);
          outLines = [{ left: labelLeft, right: L0.right, top: L0.top, bottom: L0.bottom }];
        }
      }
    }
    // If the line begins with a painted inline chip (e.g. `<p><code>read()</code>
    // takes...</p>` or `<dd><code>ioos</code>, <code>qartod</code></dd>`), the
    // visual left edge of the line is the chip's left border box, not the glyph
    // inset inside its left padding.
    if (first && first.node && first.node.parentElement && first.node.parentElement !== blk) {
      let chipLeft = null;
      for (let e = first.node.parentElement; e && e !== blk; e = e.parentElement) {
        if (paintsInline(e)) {
          const er = e.getBoundingClientRect();
          if (er.width > 0 && er.left < first.origin && first.origin - er.left <= 12) {
            chipLeft = chipLeft === null ? er.left : Math.min(chipLeft, er.left);
          }
        }
      }
      if (chipLeft !== null) {
        first = { ...first, origin: chipLeft, ink_left: chipLeft };
        outLines = outLines.map((L, idx) => (idx === 0 ? { ...L, left: Math.min(L.left, chipLeft) } : L));
      }
    }
    const strip = (g) => (g ? { ch: g.ch, origin: g.origin, ink_left: g.ink_left } : null);
    glyphs.push([idOf.get(blk), {
      lines: outLines.map((L) => rect(L.left, L.top, L.right, L.bottom)),
      first: strip(first),
      first_letter: strip(firstLetter),
      last,
      baseline,
      cap_height: mH.actualBoundingBoxAscent,
      x_height: mx.actualBoundingBoxAscent,
      font_size: parseFloat(fcs.fontSize) || 16,
    }]);
  }

  // --- replaced elements: where the picture is ---
  function contentBox(el, cs) {
    const r = el.getBoundingClientRect();
    const s = (k) => (parseFloat(cs['padding' + k]) || 0) + (parseFloat(cs['border' + k + 'Width']) || 0);
    return { left: r.left + s('Left'), top: r.top + s('Top'), right: r.right - s('Right'), bottom: r.bottom - s('Bottom') };
  }
  function fitted(el, cs, c) {
    const nw = el.naturalWidth || el.videoWidth, nh = el.naturalHeight || el.videoHeight;
    const fit = cs.objectFit;
    if (!nw || !nh || (fit !== 'contain' && fit !== 'scale-down')) return null;
    const w = c.right - c.left, hh = c.bottom - c.top;
    let k = Math.min(w / nw, hh / nh);
    if (fit === 'scale-down') k = Math.min(k, 1);
    const dw = nw * k, dh = nh * k;
    const pos = (cs.objectPosition || '50% 50%').trim().split(/\s+/);
    if (pos.length < 1 || pos.length > 2) return null;
    const axisOffset = (v, avail) => {
      if (!v) return null;
      if (v === '0') return 0;
      if (/^-?(?:\d+\.?\d*|\.\d+)%$/.test(v)) return avail * (parseFloat(v) / 100);
      if (/^-?(?:\d+\.?\d*|\.\d+)px$/.test(v)) return parseFloat(v);
      return null;
    };
    const dx = axisOffset(pos[0], w - dw);
    const dy = axisOffset(pos[1] ?? pos[0], hh - dh);
    if (dx === null || dy === null) return null;
    const ox = c.left + dx, oy = c.top + dy;
    return { left: ox, top: oy, right: ox + dw, bottom: oy + dh };
  }
  // A small image's opaque pixels, when the canvas may read them: an icon
  // file with transparent margins is placed by its drawing.
  function opaque(img, c) {
    const w = c.right - c.left, hh = c.bottom - c.top;
    if (!img.complete || !img.naturalWidth || w > 160 || hh > 160 || w < 4 || hh < 4) return null;
    try {
      const cv = document.createElement('canvas');
      const W = Math.max(1, Math.round(w * 4)), H = Math.max(1, Math.round(hh * 4));
      cv.width = W; cv.height = H;
      const g = cv.getContext('2d');
      g.drawImage(img, 0, 0, W, H);
      const d = g.getImageData(0, 0, W, H).data;
      let x0 = W, y0 = H, x1 = -1, y1 = -1;
      for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) {
        if (d[(y * W + x) * 4 + 3] > 24) { if (x < x0) x0 = x; if (x > x1) x1 = x; if (y < y0) y0 = y; if (y > y1) y1 = y; }
      }
      if (x1 < 0) return null;
      return { left: c.left + x0 / 4, top: c.top + y0 / 4, right: c.left + (x1 + 1) / 4, bottom: c.top + (y1 + 1) / 4 };
    } catch (_) { return null; }
  }
  function svgDrawn(svg, c) {
    // Large chart/diagram canvases (>160x85) have internal axis margins or
    // floating graph nodes whose getBBox() is data-driven, not a layout edge;
    // fall back to their CSS content box.
    if (c.right - c.left > 160 && c.bottom - c.top > 85) return null;
    try {
      const bb = svg.getBBox();
      const m = svg.getScreenCTM();
      if (!m || !bb || bb.width <= 0 || bb.height <= 0) return null;
      // getBBox() excludes stroke width; expand by half the widest visible
      // stroke inside the SVG (clamped to the SVG content box below).
      let halfStroke = 0;
      const shapes = svg.querySelectorAll('path, circle, ellipse, rect, line, polyline, polygon');
      for (const sh of shapes) {
        const scs = getComputedStyle(sh);
        if (scs.display === 'none' || scs.visibility === 'hidden') continue;
        if (scs.stroke && scs.stroke !== 'none') {
          const sw = parseFloat(scs.strokeWidth) || 0;
          if (sw / 2 > halfStroke) halfStroke = sw / 2;
        }
      }
      const x0 = bb.x - halfStroke, y0 = bb.y - halfStroke;
      const x1 = bb.x + bb.width + halfStroke, y1 = bb.y + bb.height + halfStroke;
      const pts = [[x0, y0], [x1, y0], [x0, y1], [x1, y1]]
        .map(([x, y]) => [m.a * x + m.c * y + m.e, m.b * x + m.d * y + m.f]);
      const xs = pts.map((p) => p[0]), ys = pts.map((p) => p[1]);
      return { left: Math.max(Math.min(...xs), c.left), top: Math.max(Math.min(...ys), c.top), right: Math.min(Math.max(...xs), c.right), bottom: Math.min(Math.max(...ys), c.bottom) };
    } catch (_) { return null; }
  }
  const centred_x = [];
  const isCenter = (v) => v === 'center' || v === '-webkit-center';
  for (let i = 1; i < els.length; i++) {
    const el = els[i];
    if (!el || !el.isConnected || !el.tagName) continue;
    const tag = el.tagName.toUpperCase();
    const cs = getComputedStyle(el);
    // Record elements explicitly centred horizontally by CSS layout.
    let cx = false;
    if (blocks.has(el) && isCenter(cs.textAlign)) {
      cx = true;
    } else if (el.parentElement) {
      const pcs = getComputedStyle(el.parentElement);
      const pd = pcs.display;
      if ((pd === 'flex' || pd === 'inline-flex') && (pcs.flexDirection === 'column' || pcs.flexDirection === 'column-reverse')) {
        const as = cs.alignSelf;
        if (as === 'center' || ((as === 'auto' || as === 'normal') && pcs.alignItems === 'center')) cx = true;
      } else if ((pd === 'flex' || pd === 'inline-flex') && (pcs.flexDirection === 'row' || pcs.flexDirection === 'row-reverse') && pcs.justifyContent === 'center' && el.parentElement.children.length === 1) {
        cx = true;
      } else if (pd === 'grid' || pd === 'inline-grid') {
        const js = cs.justifySelf;
        if (js === 'center' || ((js === 'auto' || js === 'normal') && pcs.justifyItems === 'center')) cx = true;
      } else if ((cs.display.startsWith('inline') || ['IMG', 'SVG', 'CANVAS', 'VIDEO'].includes(tag)) && isCenter(pcs.textAlign)) {
        cx = true;
      }
    }
    if (cx) centred_x.push(i);
    if (!['IMG', 'SVG', 'CANVAS', 'VIDEO', 'IFRAME', 'OBJECT', 'EMBED'].includes(tag)) continue;
    if (tag === 'SVG' && el.parentElement && el.parentElement.closest('svg')) continue;
    let c = contentBox(el, cs), how = 'content box';
    if (tag === 'IMG' || tag === 'VIDEO') {
      const f = fitted(el, cs, c);
      if (f) { c = f; how = 'object-fit box'; }
      const needsFit = cs.objectFit === 'contain' || cs.objectFit === 'scale-down';
      if (tag === 'IMG' && (!needsFit || f)) { const o = opaque(el, c); if (o) { c = o; how = 'opaque pixels'; } }
    } else if (tag === 'SVG') {
      const s = svgDrawn(el, c);
      if (s) { c = s; how = 'drawn bbox'; }
    }
    if (c.right - c.left < 0.5 || c.bottom - c.top < 0.5) continue;
    drawn.push([i, { rect: rect(c.left, c.top, c.right, c.bottom), how }]);
  }
  return { dpr: window.devicePixelRatio || 1, glyphs, drawn, centred_x };
};
