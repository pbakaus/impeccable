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
    let outBaseline = baseline;
    let outCapH = mH.actualBoundingBoxAscent;
    let outXH = mx.actualBoundingBoxAscent;
    let outFontSize = parseFloat(fcs.fontSize) || 16;
    if (first && lines.length === 1 && ICON_GLYPH.test(first.ch) && trimmed.length > first.ch.length + 1 && /^\s/.test(trimmed.slice(first.ch.length))) {
      const fA1 = first.m.fontBoundingBoxAscent || 0, fD1 = first.m.fontBoundingBoxDescent || 0;
      const firstH = first.q.bottom - first.q.top;
      const firstBase = first.q.top + (fA1 + fD1 > 0 ? firstH * fA1 / (fA1 + fD1) : firstH * 0.8);
      const l = first.q.left - first.m.actualBoundingBoxLeft;
      const r = first.q.left + first.m.actualBoundingBoxRight;
      const t = firstBase - first.m.actualBoundingBoxAscent;
      const b = firstBase + first.m.actualBoundingBoxDescent;
      if (r - l >= 1 && b - t >= 1) {
        // Find the first non-whitespace character after the leading icon so
        // the label rect starts on the word itself, disjoint from the icon.
        let labelLeft = first.q.right;
        let labelRect = null;
        let labelNode = null;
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
            if (q) { labelLeft = q.left; labelRect = q; labelNode = n; break; }
          }
          if (seenIcon && labelRect) break;
        }
        if (labelLeft > r && L0.right - labelLeft >= 2) {
          drawn.push([idOf.get(blk), { rect: rect(l, t, r, b), how: 'glyph ink' }]);
          const lTop = labelRect ? labelRect.top : L0.top;
          const lBot = labelRect ? labelRect.bottom : L0.bottom;
          outLines = [{ left: labelLeft, right: L0.right, top: lTop, bottom: lBot }];
          if (labelNode && labelNode.parentElement) {
            const lcs = getComputedStyle(labelNode.parentElement);
            ctx.font = font(lcs);
            const lmH = ctx.measureText('H'), lmx = ctx.measureText('x');
            const lfA = lmH.fontBoundingBoxAscent || 0, lfD = lmH.fontBoundingBoxDescent || 0;
            const lh = lBot - lTop;
            outBaseline = lTop + (lfA + lfD > 0 ? lh * lfA / (lfA + lfD) : lh * 0.8);
            outCapH = lmH.actualBoundingBoxAscent;
            outXH = lmx.actualBoundingBoxAscent;
            outFontSize = parseFloat(lcs.fontSize) || 16;
          }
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
      baseline: outBaseline,
      cap_height: outCapH,
      x_height: outXH,
      font_size: outFontSize,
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
  // Structural frame/axes of a large chart SVG (>160x85): finds repeated
  // horizontal gridlines or axis rules (ignoring data marks like polylines,
  // bars, and scatter dots) so chart-edge misalignment against card headers
  // is measurable without data-driven noise.
  function svgChartFrame(svg, c) {
    const w = c.right - c.left, h = c.bottom - c.top;
    if (w < 160 || h < 85) return null;
    try {
      const effectiveOpacity = (node) => {
        const selfCs = getComputedStyle(node);
        if (selfCs.visibility === 'hidden' || selfCs.visibility === 'collapse') return 0;
        let op = 1;
        for (let cur = node; cur && cur !== svg.parentElement; cur = cur.parentElement) {
          const ncs = cur === node ? selfCs : getComputedStyle(cur);
          if (ncs.display === 'none') return 0;
          const o = parseFloat(ncs.opacity);
          if (!Number.isNaN(o)) op *= o;
          if (op <= 0.02) return 0;
        }
        return op;
      };
      const paintAlpha = (color, paintOp, effOp) => {
        const po = parseFloat(paintOp);
        return colorAlpha(color) * (Number.isNaN(po) ? 1 : po) * effOp;
      };
      const horiz = [];
      const pushSeg = (l, r, y) => {
        const x0 = Math.min(l, r), x1 = Math.max(l, r);
        if (x1 - x0 >= 0.45 * w && x0 >= c.left - 2 && x1 <= c.right + 2 && y >= c.top - 2 && y <= c.bottom + 2) {
          horiz.push({ l: x0, r: x1, y });
        }
      };
      for (const el of svg.querySelectorAll('line, path')) {
        const effOp = effectiveOpacity(el);
        if (effOp <= 0.02) continue;
        const scs = getComputedStyle(el);
        if (!scs.stroke || scs.stroke === 'none' || (parseFloat(scs.strokeWidth) || 0) <= 0) continue;
        if (paintAlpha(scs.stroke, scs.strokeOpacity, effOp) <= 0.04) continue;
        if (el.tagName.toLowerCase() === 'line') {
          const m = el.getScreenCTM();
          if (!m) continue;
          const x1 = el.x1.baseVal.value, y1 = el.y1.baseVal.value;
          const x2 = el.x2.baseVal.value, y2 = el.y2.baseVal.value;
          const sx1 = m.a * x1 + m.c * y1 + m.e, sy1 = m.b * x1 + m.d * y1 + m.f;
          const sx2 = m.a * x2 + m.c * y2 + m.e, sy2 = m.b * x2 + m.d * y2 + m.f;
          if (Math.abs(sy1 - sy2) <= 1.0) pushSeg(sx1, sx2, (sy1 + sy2) / 2);
        } else {
          // Single straight horizontal segment path (e.g. Recharts/D3 gridline `M x1,y L x2,y` or `M x1,y H x2`).
          const d = (el.getAttribute('d') || '').trim();
          if (!/^M\s*-?[\d.]+[\s,]+-?[\d.]+\s*(?:H\s*-?[\d.]+|L\s*-?[\d.]+[\s,]+-?[\d.]+)\s*$/i.test(d)) continue;
          const br = el.getBoundingClientRect();
          if (br.height <= 3.0 && br.width >= 0.45 * w) pushSeg(br.left, br.right, (br.top + br.bottom) / 2);
        }
      }
      if (horiz.length < 2) return null;
      // Cluster horizontal gridlines sharing the same (left, right) frame within 1.5px.
      const clusters = [];
      for (const seg of horiz) {
        const hit = clusters.find((cl) => Math.abs(cl.l - seg.l) <= 1.5 && Math.abs(cl.r - seg.r) <= 1.5);
        if (hit) {
          hit.ys.push(seg.y);
          hit.l = (hit.l * (hit.ys.length - 1) + seg.l) / hit.ys.length;
          hit.r = (hit.r * (hit.ys.length - 1) + seg.r) / hit.ys.length;
        } else {
          clusters.push({ l: seg.l, r: seg.r, ys: [seg.y] });
        }
      }
      let best = null;
      for (const cl of clusters) {
        if (cl.ys.length < 2) continue;
        const ySpan = Math.max(...cl.ys) - Math.min(...cl.ys);
        if (ySpan < 0.2 * h) continue;
        if (!best || cl.ys.length > best.ys.length || (cl.ys.length === best.ys.length && (cl.r - cl.l) > (best.r - best.l))) {
          best = cl;
        }
      }
      if (!best) return null;
      // Respect axis <text> labels in left/right margins so Y-axis tick widths
      // never manufacture false edge offsets. Also check whether the chart's
      // right edge is visually anchored (by a right-edge axis tick label, a
      // vertical plot border/axis line, or a stroked plot frame rect): faint
      // open horizontal hairlines alone fade into the background and do not
      // form a crisp alignment edge for a human eye.
      let hasLeftText = false, maxRightText = best.r, hasRightAnchor = false;
      for (const t of svg.querySelectorAll('text')) {
        const effOp = effectiveOpacity(t);
        if (effOp <= 0.02) continue;
        const tcs = getComputedStyle(t);
        const textVisible = (tcs.fill && tcs.fill !== 'none' && paintAlpha(tcs.fill, tcs.fillOpacity, effOp) > 0.04)
          || (tcs.stroke && tcs.stroke !== 'none' && (parseFloat(tcs.strokeWidth) || 0) > 0 && paintAlpha(tcs.stroke, tcs.strokeOpacity, effOp) > 0.04);
        if (!textVisible) continue;
        if (!(t.textContent || '').trim()) continue;
        const tr = t.getBoundingClientRect();
        if (tr.width < 0.5 || tr.height < 0.5) continue;
        if (tr.left < best.l - 1.0) hasLeftText = true;
        if (tr.right > maxRightText) maxRightText = tr.right;
        if (tcs.textAnchor === 'end' && Math.abs(tr.right - best.r) <= 2.5) hasRightAnchor = true;
      }
      if (!hasRightAnchor) {
        for (const el of svg.querySelectorAll('line, rect')) {
          const effOp = effectiveOpacity(el);
          if (effOp <= 0.02) continue;
          const scs = getComputedStyle(el);
          const br = el.getBoundingClientRect();
          const hasStroke = scs.stroke && scs.stroke !== 'none' && (parseFloat(scs.strokeWidth) || 0) > 0 && paintAlpha(scs.stroke, scs.strokeOpacity, effOp) > 0.15;
          if (el.tagName.toLowerCase() === 'line') {
            if (hasStroke && br.width <= 3.0 && br.height >= 0.3 * h && Math.abs(br.right - best.r) <= 2.0) {
              hasRightAnchor = true; break;
            }
          } else {
            const hasFill = scs.fill && scs.fill !== 'none' && paintAlpha(scs.fill, scs.fillOpacity, effOp) > 0.15;
            // Either a stroked plot-frame border rect or a painted right-edge bar flush with frameRight
            // (never an invisible hover hit-target or unstroked full-plot background rect).
            const isFrameRect = hasStroke && br.width >= 0.45 * w && br.height >= 0.3 * h;
            const isBarRect = hasFill && br.width >= 2.0 && br.width <= 0.25 * w && br.height >= 0.15 * h;
            if ((isFrameRect || isBarRect) && Math.abs(br.right - best.r) <= 2.0) {
              hasRightAnchor = true; break;
            }
          }
        }
      }
      if (!hasRightAnchor) return null;
      const left = hasLeftText ? c.left : Math.max(c.left, Math.min(best.l, c.right));
      const right = Math.min(c.right, Math.max(best.r, maxRightText));
      if (right - left < 40) return null;
      if (c.right - right < 1.5 && left - c.left < 1.5) return null;
      return { left, top: c.top, right, bottom: c.bottom };
    } catch (_) { return null; }
  }
  function svgDrawn(svg, c) {
    // Large chart/diagram canvases (>160x85) have internal axis margins or
    // floating graph nodes whose getBBox() is data-driven, not a layout edge;
    // fall back to their CSS content box.
    if (c.right - c.left > 160 && c.bottom - c.top > 85) return null;
    try {
      const svgCs = getComputedStyle(svg);
      const clipsOverflow = svgCs.overflow !== 'visible' || svgCs.overflowX !== 'visible' || svgCs.overflowY !== 'visible';
      const effectiveOpacity = (node) => {
        const selfCs = getComputedStyle(node);
        if (selfCs.visibility === 'hidden' || selfCs.visibility === 'collapse') return 0;
        let op = 1;
        for (let cur = node; cur && cur !== svg.parentElement; cur = cur.parentElement) {
          const ncs = cur === node ? selfCs : getComputedStyle(cur);
          if (ncs.display === 'none') return 0;
          const o = parseFloat(ncs.opacity);
          if (!Number.isNaN(o)) op *= o;
          if (op <= 0.02) return 0;
        }
        return op;
      };
      const paintAlpha = (color, paintOp, effOp) => {
        const po = parseFloat(paintOp);
        return colorAlpha(color) * (Number.isNaN(po) ? 1 : po) * effOp;
      };
      const shapes = svg.querySelectorAll('path, circle, ellipse, rect, line, polyline, polygon, use, text, image, foreignObject');
      let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
      let paintedCount = 0;
      for (const sh of shapes) {
        if (sh.closest('defs, clipPath, mask, marker, symbol, pattern')) continue;
        const shTag = sh.tagName.toLowerCase();
        if (shTag !== 'foreignobject' && sh.closest('foreignObject')) continue;
        const effOp = effectiveOpacity(sh);
        if (effOp <= 0.02) continue;
        const scs = getComputedStyle(sh);
        const isEmbeddedContent = shTag === 'image' || shTag === 'foreignobject';
        const hasFill = isEmbeddedContent || (scs.fill && scs.fill !== 'none' && paintAlpha(scs.fill, scs.fillOpacity, effOp) > 0.04);
        const sw = !isEmbeddedContent && scs.stroke && scs.stroke !== 'none' ? (parseFloat(scs.strokeWidth) || 0) : 0;
        const hasStroke = sw > 0 && paintAlpha(scs.stroke, scs.strokeOpacity, effOp) > 0.04;
        if (!hasFill && !hasStroke) continue;
        let bb, m;
        try {
          bb = sh.getBBox();
          m = sh.getScreenCTM();
        } catch (_) { continue; }
        if (!bb || !m) continue;
        const hs = hasStroke ? sw / 2 : 0;
        if (bb.width + hs * 2 <= 0 || bb.height + hs * 2 <= 0) continue;
        const x0 = bb.x - hs, y0 = bb.y - hs;
        const x1 = bb.x + bb.width + hs, y1 = bb.y + bb.height + hs;
        const pts = [[x0, y0], [x1, y0], [x0, y1], [x1, y1]]
          .map(([x, y]) => [m.a * x + m.c * y + m.e, m.b * x + m.d * y + m.f]);
        let l = Math.min(...pts.map((p) => p[0]));
        let r = Math.max(...pts.map((p) => p[0]));
        let t = Math.min(...pts.map((p) => p[1]));
        let b = Math.max(...pts.map((p) => p[1]));
        if (clipsOverflow) {
          // Drop shapes completely outside the clipped SVG viewport (e.g. off-viewBox hover-swap duplicates).
          if (r <= c.left + 0.25 || l >= c.right - 0.25 || b <= c.top + 0.25 || t >= c.bottom - 0.25) continue;
          l = Math.max(l, c.left);
          t = Math.max(t, c.top);
          r = Math.min(r, c.right);
          b = Math.min(b, c.bottom);
        }
        if (r - l < 0.25 || b - t < 0.25) continue;
        paintedCount++;
        if (l < minX) minX = l;
        if (t < minY) minY = t;
        if (r > maxX) maxX = r;
        if (b > maxY) maxY = b;
      }
      if (paintedCount > 0) {
        return { left: Math.max(minX, c.left), top: Math.max(minY, c.top), right: Math.min(maxX, c.right), bottom: Math.min(maxY, c.bottom) };
      }
      if (shapes.length > 0) return null;
      const bb = svg.getBBox();
      const m = svg.getScreenCTM();
      if (!m || !bb || bb.width <= 0 || bb.height <= 0) return null;
      const pts = [[bb.x, bb.y], [bb.x + bb.width, bb.y], [bb.x, bb.y + bb.height], [bb.x + bb.width, bb.y + bb.height]]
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
    // Painted in-flow `::before` marker/step boxes inside horizontal grid/flex
    // rows (e.g. `.steps > li::before { content: counter(step); width: 2.2rem;
    // height: 2.2rem; border: ... }`): capture their rendered box so
    // `measure align` can check their vertical centring against the adjacent
    // heading.
    if (
      (cs.display === 'grid' || cs.display === 'inline-grid' || cs.display === 'flex' || cs.display === 'inline-flex') &&
      cs.flexDirection !== 'column' &&
      cs.flexDirection !== 'column-reverse' &&
      el.children.length >= 1 &&
      !drawn.some((d) => d[0] === i)
    ) {
      const bcs = getComputedStyle(el, '::before');
      if (
        bcs &&
        bcs.content !== 'none' &&
        bcs.content !== 'normal' &&
        bcs.display !== 'none' &&
        bcs.visibility !== 'hidden' &&
        bcs.visibility !== 'collapse' &&
        (parseFloat(bcs.opacity) || 0) > 0.02 &&
        bcs.position !== 'absolute' &&
        bcs.position !== 'fixed' &&
        bcs.position !== 'sticky' &&
        (!bcs.transform || bcs.transform === 'none') &&
        (!bcs.translate || bcs.translate === 'none')
      ) {
        const rawW = parseFloat(bcs.width) || 0;
        const rawH = parseFloat(bcs.height) || 0;
        const extraW =
          bcs.boxSizing === 'border-box'
            ? 0
            : (parseFloat(bcs.paddingLeft) || 0) +
              (parseFloat(bcs.paddingRight) || 0) +
              (parseFloat(bcs.borderLeftWidth) || 0) +
              (parseFloat(bcs.borderRightWidth) || 0);
        const extraH =
          bcs.boxSizing === 'border-box'
            ? 0
            : (parseFloat(bcs.paddingTop) || 0) +
              (parseFloat(bcs.paddingBottom) || 0) +
              (parseFloat(bcs.borderTopWidth) || 0) +
              (parseFloat(bcs.borderBottomWidth) || 0);
        const bw = rawW + extraW;
        const bh = rawH + extraH;
        const hasBg = colorAlpha(bcs.backgroundColor) > 0.04;
        const hasBdr = ['Top', 'Right', 'Bottom', 'Left'].some(
          (side) =>
            (parseFloat(bcs['border' + side + 'Width']) || 0) > 0 &&
            bcs['border' + side + 'Style'] !== 'none' &&
            bcs['border' + side + 'Style'] !== 'hidden' &&
            colorAlpha(bcs['border' + side + 'Color']) > 0.04
        );
        if (bw >= 18 && bw <= 64 && bh >= 18 && bh <= 64 && (hasBg || hasBdr)) {
          const er = el.getBoundingClientRect();
          const bdrL = parseFloat(cs.borderLeftWidth) || 0;
          const bdrT = parseFloat(cs.borderTopWidth) || 0;
          const bdrB = parseFloat(cs.borderBottomWidth) || 0;
          const padL = parseFloat(cs.paddingLeft) || 0;
          const padT = parseFloat(cs.paddingTop) || 0;
          const padB = parseFloat(cs.paddingBottom) || 0;
          const baseLeft = er.left + bdrL + padL + (parseFloat(bcs.marginLeft) || 0);
          const firstChild = [...el.children].find((c) => {
            const cr = c.getBoundingClientRect();
            return cr.width > 1 && cr.height > 1;
          });
          if (firstChild && firstChild.getBoundingClientRect().left >= baseLeft + bw - 2) {
            const align = bcs.alignSelf && bcs.alignSelf !== 'auto' && bcs.alignSelf !== 'normal' ? bcs.alignSelf : cs.alignItems;
            const contentH = Math.max(0, er.height - bdrT - bdrB - padT - padB);
            let bTop = null;
            if (align === 'center') {
              bTop = er.top + bdrT + padT + Math.max(0, (contentH - bh) / 2);
            } else if (align === 'normal' || align === 'start' || align === 'flex-start' || align === 'stretch') {
              bTop = er.top + bdrT + padT + (parseFloat(bcs.marginTop) || 0);
            }
            let bLeft = baseLeft;
            if (bTop !== null && bcs.position === 'relative') {
              const pxOff = (v) => {
                if (!v || v === 'auto') return 0;
                if (v.endsWith('px')) {
                  const n = parseFloat(v);
                  return Number.isFinite(n) ? n : null;
                }
                return null;
              };
              const dx =
                bcs.left && bcs.left !== 'auto'
                  ? pxOff(bcs.left)
                  : bcs.right && bcs.right !== 'auto'
                    ? (pxOff(bcs.right) === null ? null : -pxOff(bcs.right))
                    : 0;
              const dy =
                bcs.top && bcs.top !== 'auto'
                  ? pxOff(bcs.top)
                  : bcs.bottom && bcs.bottom !== 'auto'
                    ? (pxOff(bcs.bottom) === null ? null : -pxOff(bcs.bottom))
                    : 0;
              if (dx === null || dy === null) {
                bTop = null;
              } else {
                bLeft += dx;
                bTop += dy;
              }
            }
            if (bTop !== null) {
              drawn.push([i, { rect: rect(bLeft, bTop, bLeft + bw, bTop + bh), how: 'marker box' }]);
            }
          }
        }
      }
    }
    if (!['IMG', 'SVG', 'CANVAS', 'VIDEO', 'IFRAME', 'OBJECT', 'EMBED'].includes(tag)) continue;
    if (tag === 'SVG' && el.parentElement && el.parentElement.closest('svg')) continue;
    let c = contentBox(el, cs), how = 'content box';
    if (tag === 'IMG' || tag === 'VIDEO') {
      const f = fitted(el, cs, c);
      if (f) { c = f; how = 'object-fit box'; }
      const needsFit = cs.objectFit === 'contain' || cs.objectFit === 'scale-down';
      if (tag === 'IMG' && (!needsFit || f)) { const o = opaque(el, c); if (o) { c = o; how = 'opaque pixels'; } }
    } else if (tag === 'SVG') {
      const cf = svgChartFrame(el, c);
      if (cf) { c = cf; how = 'chart frame'; }
      else {
        const s = svgDrawn(el, c);
        if (s) { c = s; how = 'drawn bbox'; }
      }
    }
    if (c.right - c.left < 0.5 || c.bottom - c.top < 0.5) continue;
    drawn.push([i, { rect: rect(c.left, c.top, c.right, c.bottom), how }]);
  }
  return { dpr: window.devicePixelRatio || 1, glyphs, drawn, centred_x };
};
