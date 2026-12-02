// The Alignment tab's marks on the page (REN-2750). At rest, only the edges that are off: the edge to meet as an ink
// dashed hairline, the edge that is off in patina, and how far in a small tag in the gutter beside it. Focused (a row
// hovered in the panel), the rest of the page dims around that one miss and a loupe magnifies the gap from a capture
// of the visible tab taken before the dim.
//
// Draws from a Measurement's findings alone (crates/foundation/src/instruments.rs): document coordinates, so the layer
// scrolls with the page. One host element with a closed shadow root, so no page style reaches it and it reaches no
// page style; it never takes a click. A classic script for the content world; sets globalThis.__impeccableAlign.
(() => {
  if (globalThis.__impeccableAlign) return;
  const NS = 'http://www.w3.org/2000/svg';
  // The Kinpaku tokens the marks use (extension/shared/kinpaku.css): patina for what is off, ink for what to meet.
  const INK = 'oklch(13% 0 0)';
  const PATINA = 'oklch(46% 0.08 188)';
  const PATINA_WASH = 'oklch(70% 0.12 188 / 0.10)';
  const PAPER_DIM = 'oklch(97.8% 0 0 / 0.78)';
  const ARROW = { left: '←', right: '→', up: '↑', down: '↓' };
  const ZOOM = 6;
  const LOUPE = 168;

  let host = null;
  let quiet = null;
  let focusTurn = 0;
  let svg = null;
  let marks = null;
  let dim = null;
  let loupe = null;
  let findings = [];

  const el = (tag, attrs, parent) => {
    const n = document.createElementNS(NS, tag);
    for (const [k, v] of Object.entries(attrs)) n.setAttribute(k, String(v));
    parent?.append(n);
    return n;
  };
  const size = () => ({ w: document.documentElement.scrollWidth, h: document.documentElement.scrollHeight });

  function mount() {
    if (host?.isConnected) return;
    host = document.createElement('impeccable-align');
    // The class keeps the host out of the next capture (content-script.js `OWN`), so align never measures its marks.
    host.className = 'impeccable-align';
    host.style.cssText = 'all:initial;position:absolute;left:0;top:0;width:0;height:0;z-index:2147483646;pointer-events:none';
    const root = host.attachShadow({ mode: 'closed' });
    const style = document.createElement('style');
    style.textContent = `
      svg { position:absolute; left:0; top:0; overflow:visible; pointer-events:none; }
      .tag { font: 600 11px/1 ui-monospace, "SF Mono", SFMono-Regular, Menlo, Consolas, monospace; }
      .loupe { position:absolute; width:${LOUPE}px; height:${LOUPE}px; border-radius:12px; overflow:hidden; background:#fff no-repeat;
        box-shadow: 0 1px 1px oklch(13% 0 0 / 0.06), 0 6px 18px oklch(13% 0 0 / 0.14); outline:1px solid oklch(13% 0 0 / 0.12);
        opacity:0; transform:scale(.96); transition: opacity 140ms cubic-bezier(0.2,0.8,0.2,1), transform 140ms cubic-bezier(0.2,0.8,0.2,1); }
      .loupe.on { opacity:1; transform:none; }
      .loupe .px { position:absolute; right:8px; bottom:8px; color:#fff; background:${PATINA}; padding:3px 6px; border-radius:3px; }
      @media (prefers-reduced-motion: reduce) { .loupe { transition:none; } }
    `;
    svg = el('svg', {});
    // The dim lies over the marks, so a focused miss stands alone: every other mark dims with the page.
    marks = el('g', {}, svg);
    dim = el('g', {}, svg);
    loupe = document.createElement('div');
    loupe.className = 'loupe';
    root.append(style, svg, loupe);
    document.documentElement.append(host);
    // One lens at a time: the detector's outlines (overlay.js) step aside while these marks show, and come back on
    // clear. A style of its own, so the detector's own shown or hidden state is never touched.
    quiet = document.createElement('style');
    quiet.textContent = '.impeccable-overlay, .impeccable-spotlight-backdrop { visibility: hidden !important; }';
    document.documentElement.append(quiet);
  }

  /** A tag that ends at x, in the gutter left of the edge it names, so it never covers the text. */
  function tag(parent, x, y, text) {
    const t = el('text', { x, y, fill: '#fff', class: 'tag', 'dominant-baseline': 'middle', 'text-anchor': 'end' }, parent);
    t.textContent = text;
    const b = t.getBBox();
    parent.insertBefore(el('rect', { x: b.x - 5, y: b.y - 3, width: b.width + 10, height: b.height + 6, rx: 3, fill: PATINA }), t);
  }

  // Which edge a finding is about comes from its check (`align.left`, `align.baseline`, …), never from the way it
  // should move: a left edge can need to move right. The measured position (`at`: a glyph origin, a drawn bound) wins
  // over the box, which text and pictures need; the box stands in when a finding has none.
  const VERTICAL = new Set(['left', 'right', 'centre-x', 'grid']);
  const EDGE = {
    left: (b) => b.x, grid: (b) => b.x, right: (b) => b.x + b.w, 'centre-x': (b) => b.x + b.w / 2,
    top: (b) => b.y, bottom: (b) => b.y + b.h, 'centre-y': (b) => b.y + b.h / 2, baseline: (b) => b.y + b.h,
  };
  /** A finding's two edges and where its gap is, in document coordinates. */
  function geometry(f) {
    const kind = String(f.check ?? '').split('.')[1] ?? 'left';
    const edge = EDGE[kind] ?? EDGE.left;
    const s = f.subject.box;
    const a = f.anchor?.box ?? s;
    const off = f.subject.at ?? edge(s);
    const meet = f.anchor?.at ?? edge(a);
    const vertical = VERTICAL.has(kind) || !EDGE[kind];
    const gap = vertical ? { x: meet, y: s.y + Math.min(s.h, 24) / 2 } : { x: s.x + Math.min(s.w, 24) / 2, y: meet };
    return { s, a, off, meet, vertical, gap };
  }

  function drawMarks() {
    marks.replaceChildren();
    for (const f of findings) {
      const { s, a, off, meet, vertical, gap } = geometry(f);
      const how = `${ARROW[f.fix?.direction] ?? ''} ${f.fix?.px ?? f.measure?.value}px`.trim();
      el('rect', { x: s.x, y: s.y, width: s.w, height: s.h, fill: PATINA_WASH }, marks);
      if (vertical) {
        const top = Math.min(a.y, s.y) - 10;
        const bottom = Math.max(a.y + a.h, s.y + s.h) + 10;
        el('line', { x1: meet, y1: top, x2: meet, y2: bottom, stroke: INK, 'stroke-width': 1, 'stroke-dasharray': '3 3' }, marks);
        el('line', { x1: off, y1: s.y, x2: off, y2: s.y + s.h, stroke: PATINA, 'stroke-width': 2 }, marks);
        tag(marks, Math.min(meet, off) - 10, gap.y, how);
      } else {
        const left = Math.min(a.x, s.x) - 10;
        const right = Math.max(a.x + a.w, s.x + s.w) + 10;
        el('line', { x1: left, y1: meet, x2: right, y2: meet, stroke: INK, 'stroke-width': 1, 'stroke-dasharray': '3 3' }, marks);
        el('line', { x1: s.x, y1: off, x2: s.x + s.w, y2: off, stroke: PATINA, 'stroke-width': 2 }, marks);
        tag(marks, left - 6, meet, how);
      }
    }
  }

  /** Shows a Measurement's findings on the page, replacing any shown before. */
  function show(measurement) {
    findings = Array.isArray(measurement?.findings) ? measurement.findings : [];
    mount();
    const { w, h } = size();
    svg.setAttribute('width', w);
    svg.setAttribute('height', h);
    blur();
    drawMarks();
  }

  /**
   * Brings finding `index` into view if it is not, and answers where its gap is in the viewport and the scale of a
   * capture of the visible tab (device px per CSS px). The panel takes the capture, then calls `focus`.
   */
  async function prepare(index) {
    const f = findings[index];
    if (!f) return null;
    const box = f.subject.box;
    const inView = box.y >= scrollY && box.y + Math.min(box.h, 48) <= scrollY + innerHeight;
    if (!inView) {
      scrollTo({ top: Math.max(0, box.y - innerHeight / 3), behavior: 'instant' });
      // Two frames for the scroll to paint, or 100 ms: a hidden tab runs no frames, and a prepare that never ends would
      // hold the tab's lane in the worker, and the clear queued behind it.
      await Promise.race([new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))), new Promise((r) => setTimeout(r, 100))]);
    }
    return { scrollX, scrollY, width: innerWidth };
  }

  /** Dims the page around finding `index` and, given a capture of the visible tab, magnifies its gap. */
  function focus(index, capture) {
    const f = findings[index];
    if (!f || !svg) return;
    blur();
    const { s, a, gap: g } = geometry(f);
    const pad = 10;
    // Wide enough on the left to keep the miss's own tag, which sits in the gutter beside its edge, out of the dim.
    const x = Math.min(a.x, s.x) - pad - 64;
    const y = Math.min(a.y, s.y) - pad;
    const r = Math.max(a.x + a.w, s.x + s.w) + pad;
    const b = Math.max(a.y + a.h, s.y + s.h) + pad;
    const { w, h } = size();
    const mask = el('mask', { id: 'imp-align-spot', maskUnits: 'userSpaceOnUse', x: 0, y: 0, width: w, height: h }, el('defs', {}, dim));
    el('rect', { x: 0, y: 0, width: w, height: h, fill: '#fff' }, mask);
    el('rect', { x, y, width: r - x, height: b - y, rx: 6, fill: '#000' }, mask);
    el('rect', { x: 0, y: 0, width: w, height: h, fill: PAPER_DIM, mask: 'url(#imp-align-spot)' }, dim);
    if (!capture?.dataUrl) return;
    // The loupe sits beside the spotlight, right of it if there is room, else left; centred on the gap.
    const scale = capture.imageWidth / capture.width;
    const left = r + 24 + LOUPE <= scrollX + innerWidth ? r + 24 : Math.max(scrollX + 8, x - 24 - LOUPE);
    const top = Math.min(Math.max(g.y - LOUPE / 2, scrollY + 8), scrollY + innerHeight - LOUPE - 8);
    // The capture is of the viewport: the gap's place in it is its document place less the scroll at capture.
    const cx = (g.x - capture.scrollX) * scale;
    const cy = (g.y - capture.scrollY) * scale;
    const k = ZOOM / scale;
    loupe.style.left = `${left}px`;
    loupe.style.top = `${top}px`;
    loupe.style.backgroundImage = `url("${capture.dataUrl}")`;
    loupe.style.backgroundSize = `${capture.imageWidth * k}px auto`;
    loupe.style.backgroundPosition = `${LOUPE / 2 - cx * k}px ${LOUPE / 2 - cy * k}px`;
    loupe.replaceChildren(Object.assign(document.createElement('span'), { className: 'px tag', textContent: `${f.fix?.px ?? f.measure?.value}px` }));
    requestAnimationFrame(() => loupe.classList.add('on'));
  }

  /** Back to the marks alone; a focus still on its way (capturing, decoding) no longer lands. */
  function blur() {
    focusTurn += 1;
    dim?.replaceChildren();
    loupe?.classList.remove('on');
  }

  /** Takes everything off the page. */
  function clear() {
    host?.remove();
    quiet?.remove();
    host = svg = marks = dim = loupe = quiet = null;
    findings = [];
  }

  /** A capture's own pixel width, for its scale: the worker passes the image alone. */
  async function sized(capture) {
    if (!capture?.dataUrl) return null;
    const img = new Image();
    img.src = capture.dataUrl;
    try { await img.decode(); } catch { return null; }
    return { ...capture, imageWidth: img.naturalWidth };
  }

  globalThis.__impeccableAlign = { show, prepare, focus, blur, clear };

  // The side panel's Alignment lens, through the worker (background/service-worker.js `alignMarks`).
  globalThis.chrome?.runtime?.onMessage?.addListener((msg, _sender, reply) => {
    if (msg?.action === 'align-show') { show(msg.measurement); reply({ ok: true }); }
    // A focus is a turn: begun by its prepare, and dropped if a blur or a newer focus came while it was captured.
    else if (msg?.action === 'align-prepare') { const turn = ++focusTurn; prepare(msg.index).then((at) => reply(at && { ...at, turn }), () => reply(null)); return true; }
    else if (msg?.action === 'align-focus') {
      sized(msg.capture).then((capture) => { if (msg.turn === focusTurn) focus(msg.index, capture); reply({ ok: true }); });
      return true;
    }
    else if (msg?.action === 'align-blur') { blur(); reply({ ok: true }); }
    else if (msg?.action === 'align-clear') { clear(); reply({ ok: true }); }
    return false;
  });
})();
