// Align check's marks on the page (signed out). Each thing that is off has a dotted line to meet, through both things and
// a little past them, a gold line with dark sides on the edge that is off, and a label in its card's words. Lit, pointed
// at or selected, the page fades round it, with a close-up of real pixels beside it.
//
// The design: build/extension-captures/align-marks, variation 2. What calls it is content/align-overlay.js, which also
// draws the signed-in lenses. Needs __impeccableSelect. Sets globalThis.__impeccableAlignMarks.
(() => {
  if (globalThis.__impeccableAlignMarks) return;
  const INK = '#171614';
  const GOLD = 'oklch(84% .19 80.46)';
  const LOUPE = 168;
  const TALL = 19; // a label
  const MANY = 14; // past this many, the labels are short tags
  const MOST_WORDS = 8000;
  const SHOT_MS = 10000;
  const ARROW = { left: '←', right: '→', up: '↑', down: '↓' };
  const CSS = `
    :host { all:initial; }
    * { box-sizing:border-box; margin:0; }
    .l, svg { position:absolute; left:0; top:0; }
    svg { overflow:visible; pointer-events:none; fill:none; }
    .lab { position:absolute; height:${TALL}px; padding:0 3px; border-radius:3px; background:rgb(255 255 255 / .9); color:${INK}; font:700 12px/${TALL}px system-ui, sans-serif; white-space:nowrap; pointer-events:none; }
    .lab.dk { background:rgb(0 0 0 / .8); color:#fff; }
    .loupe { position:absolute; width:${LOUPE}px; height:${LOUPE}px; border-radius:12px; overflow:hidden; background:#fff no-repeat; pointer-events:none; outline:1px solid oklch(13% 0 0 / .12);
      box-shadow:0 1px 1px oklch(13% 0 0 / .06), 0 6px 18px oklch(13% 0 0 / .14); animation:in .14s cubic-bezier(.2,.8,.2,1); }
    .loupe.dk { background-color:#000; outline-color:rgb(255 255 255 / .5); }
    .loupe .lab { right:8px; bottom:8px; }
    .far { position:fixed; translate:-50%; }
    .hit { position:absolute; cursor:pointer; pointer-events:auto; }
    .away { visibility:hidden; }
    @keyframes in { from { opacity:0; transform:scale(.96); } }
    @media (prefers-reduced-motion: reduce) { .loupe { animation:none; } }
  `;
  const clamp = (n, lo, hi) => Math.max(lo, Math.min(hi, n));
  const overlap = (b, o) => Math.max(0, Math.min(b.x + b.w, o.x + o.w) - Math.max(b.x, o.x)) * Math.max(0, Math.min(b.y + b.h, o.y + o.h) - Math.max(b.y, o.y));

  let host = null;
  let at = null;      // the layers: rest, dim, top, hits
  let tone = null;
  let seen = null;
  let on = null;
  let page = null;
  let words = [];
  let all = new Map();   // every finding, by its row
  let shown = new Map(); // those on the list, each with its label's place
  let lit = null;
  let shot = null;

  const div = (cls, parent, text = '') => { const n = document.createElement('div'); n.className = cls; n.textContent = text; parent?.append(n); return n; };
  const put = (n, places) => { for (const [k, v] of Object.entries(places)) n.style[k] = `${v}px`; return n; };
  const path = (d, attrs) => ({ d, ...attrs });
  function svg(parent, paths, attrs = { width: 1, height: 1 }) {
    const make = (tag, its, into) => { const n = document.createElementNS('http://www.w3.org/2000/svg', tag); for (const [k, v] of Object.entries(its)) n.setAttribute(k, String(v)); into.append(n); return n; };
    const n = make('svg', attrs, parent);
    for (const one of paths) make('path', one, n);
    return n;
  }

  /** Where the page's words are, for labels and an icon's line to keep off them. */
  function readWords() {
    const found = [];
    const walk = document.createTreeWalker(document.body, 4);
    const range = document.createRange();
    for (let t; found.length < MOST_WORDS && (t = walk.nextNode());) {
      if (!t.data.trim() || /^(SCRIPT|STYLE|NOSCRIPT)$/.test(t.parentElement?.tagName)) continue;
      range.selectNodeContents(t);
      for (const c of range.getClientRects()) found.push({ x: c.left + scrollX, y: c.top + scrollY, w: c.width, h: c.height });
    }
    return found;
  }

  /** A finding's two edges, the ground it is on and where its close-up looks. Null for one with no place on the page. */
  function geometry({ f, say, node }) {
    const kind = String(f.check ?? '').split('.')[1];
    const s = f.subject?.box;
    if (!s) return null;
    const a = f.anchor?.box ?? s;
    const { rgb: [r, g, b], dark, busy } = tone.behind(node);
    const ground = { s, a, say, dark, gold: r > 220 && g > 140 && b < 130, busy };
    const way = f.fix?.direction ?? (f.measure?.value > 0 ? 'up' : 'down');
    if (kind === 'nested-radius') return { ...ground, kind: 'corner', r: f.subject.at, to: f.fix.px, gap: { x: s.x + 14, y: s.y + 12 }, k: 3, brief: 'Too round' };
    const brief = `${ARROW[way] ?? ''} ${say.split(' ')[0]}`;
    const X = ['left', 'right', 'centre-x', 'grid'].includes(kind);
    const icon = kind === 'icon-text';
    const edge = { left: s.x, grid: s.x, right: s.x + s.w, 'centre-x': s.x + s.w / 2, top: s.y, bottom: s.y + s.h, 'centre-y': s.y + s.h / 2, baseline: s.y + s.h, 'icon-text': s.y + s.h / 2 }[kind];
    const off = f.subject.at ?? edge;
    const px = f.fix?.px ?? Math.abs(f.measure?.value ?? 0);
    const meet = f.anchor?.at ?? off + (way === 'left' || way === 'up' ? -px : px);
    const gap = X ? { x: meet, y: s.y + Math.min(s.h, 24) / 2 } : icon ? { x: a.x > s.x ? s.x + s.w : s.x, y: s.y + s.h / 2 } : { x: s.x + Math.min(s.w, 24) / 2, y: meet };
    return { ...ground, kind: icon ? 'icon' : 'edge', X, off, meet, sign: Math.sign(off - meet), gap, k: icon ? 3 : 6, brief };
  }

  /* ---------------------------------- the lines ---------------------------------- */

  const round = (b, r) => `M${b.x + r} ${b.y}H${b.x + b.w - r}A${r} ${r} 0 0 1 ${b.x + b.w} ${b.y + r}V${b.y + b.h - r}A${r} ${r} 0 0 1 ${b.x + b.w - r} ${b.y + b.h}H${b.x + r}A${r} ${r} 0 0 1 ${b.x} ${b.y + b.h - r}V${b.y + r}A${r} ${r} 0 0 1 ${b.x + r} ${b.y}z`;
  /** The line to meet: through both things and 10px past. An icon's runs at the middle of its words, so it stops for them. */
  function along(g) {
    const [p, q] = g.X ? ['y', 'h'] : ['x', 'w'];
    const lo = Math.max(4, Math.min(g.a[p], g.s[p]) - 10);
    const hi = Math.min((g.X ? page.h : page.w) - 4, Math.max(g.a[p] + g.a[q], g.s[p] + g.s[q]) + 10);
    if (g.kind !== 'icon') return g.X ? `M${g.meet} ${lo}V${hi}` : `M${lo} ${g.meet}H${hi}`;
    let from = lo - 14;
    let d = '';
    for (const c of g.near.filter((o) => g.meet > o.y && g.meet < o.y + o.h && o.x < hi && o.x + o.w > lo).sort((b, c) => b.x - c.x)) {
      if (c.x - 3 > from) d += `M${Math.max(4, from)} ${g.meet}H${c.x - 3}`;
      from = Math.max(from, c.x + c.w + 3);
    }
    return `${d}M${from} ${g.meet}H${Math.max(from, hi + 14)}`;
  }
  /** One finding's lines. `big`: in the close-up. Over a picture the dots have a soft line of the other shade under them. */
  function lines(g, big = false) {
    const z = big ? 0.7 : 1;
    const dots = (d) => [...(g.kind === 'corner' || (g.busy && !big) ? [path(d, { stroke: g.dark ? '#000' : '#fff', 'stroke-width': 2 * z + (big ? 0.8 : 1.5), opacity: 0.8 })] : []),
      path(d, { stroke: g.dark ? '#fff' : INK, 'stroke-width': 2 * z, 'stroke-dasharray': '5 4' })];
    const solid = (d) => [path(d, { stroke: g.dark ? '#000' : INK, 'stroke-width': 4.5 * z }), path(d, { stroke: g.gold ? '#fff' : GOLD, 'stroke-width': 2.7 * z })];
    const { s } = g;
    if (g.kind === 'corner') return [...dots(round(s, g.to)), ...solid(`M${s.x} ${s.y + g.r + 8}V${s.y + g.r}A${g.r} ${g.r} 0 0 1 ${s.x + g.r} ${s.y}H${s.x + g.r + 8}`)];
    return [...dots(along(g)), ...solid(g.X ? `M${g.off} ${s.y}V${s.y + s.h}` : `M${s.x} ${g.off}H${s.x + s.w}`)];
  }

  /* ---------------------------------- the labels ---------------------------------- */

  const wide = new Map();
  function widthOf(text) {
    if (!wide.has(text)) { const n = div('lab', at.rest, text); wide.set(text, n.offsetWidth); n.remove(); }
    return wide.get(text);
  }
  /** In the gutter beside the edge when it fits, else by the edge: off the window's sides, and over no words. Null when there is no room. */
  function place(g, text, taken) {
    const w = widthOf(text);
    const { s, a } = g;
    const mid = s.y + Math.min(s.h, 24) / 2 - TALL / 2;
    const below = [s.x - 2, s.y + s.h + 7];
    const above = [s.x - 2, s.y - TALL - 7];
    const tries = g.kind === 'corner' ? [[s.x + g.r + 12, s.y + 10], [a.x, a.y - TALL - 7], [a.x, a.y + a.h + 7]]
      : g.X ? [[Math.min(g.meet, g.off) - w - 7, mid], [s.x + 4, s.y + s.h + 4], [s.x + 4, s.y - TALL - 4], [s.x + s.w + 10, mid], [s.x + 4, s.y + s.h + 28]]
        : [[Math.min(a.x, s.x) - w - (g.kind === 'icon' ? 30 : 16), g.meet - TALL / 2], ...(g.sign > 0 ? [below, above] : [above, below]), [s.x + s.w - w, s.y + s.h + 7]];
    const own = g.kind === 'corner' ? null : g.X ? { x: Math.min(g.meet, g.off) - 4, y: s.y, w: Math.abs(g.off - g.meet) + 8, h: s.h } : { x: s.x, y: Math.min(g.meet, g.off) - 4, w: s.w, h: 10 };
    let best = null;
    tries.forEach(([x, y], i) => {
      const b = { x: clamp(x, 8, Math.max(8, page.w - w - 8)), y, w, h: TALL };
      const cost = i * 30 + (i === 0 && Math.abs(b.x - x) > 1 ? 400 : 0) + (y < 6 || y + TALL > page.h - 6 ? 1e5 : 0)
        + g.near.reduce((n, o) => n + overlap(b, o), 0) * 3 + taken.reduce((n, o) => n + overlap(b, o), 0) * 6 + (own ? overlap(b, own) * 12 : 0);
      if (!best || cost < best.cost) best = { ...b, cost, i };
    });
    return best.cost < 260 ? best : null;
  }
  function label(parent, g, text, b) {
    const n = div(`lab${g.dark ? ' dk' : ''}`, parent, text);
    return b ? put(n, { left: b.x, top: b.y }) : n;
  }

  /* ---------------------------------- at rest ---------------------------------- */

  function drawRest() {
    at.rest.replaceChildren();
    for (const [i, g] of shown) if (i !== lit) svg(at.rest, lines(g));
    for (const [i, g] of shown) if (i !== lit && g.tag) label(at.rest, g, g.tag.text, g.tag.b);
  }
  /** Where a mark is pointed at on the page: its edge, and its label. The panel's list is the keyboard's way to it. */
  function drawHits() {
    at.hits.replaceChildren();
    for (const [i, g] of shown) {
      const { s } = g;
      const edge = g.kind === 'corner' ? { x: s.x - 10, y: s.y - 10, w: g.r + 24, h: g.r + 24 }
        : g.X ? { x: Math.min(g.off, g.meet) - 8, y: s.y, w: Math.abs(g.off - g.meet) + 16, h: s.h }
          : g.kind === 'icon' ? { x: s.x - 4, y: s.y - 6, w: s.w + 8, h: s.h + 12 } : { x: s.x, y: Math.max(g.off, g.meet) - 6, w: s.w, h: 16 };
      for (const b of [edge, g.tag?.b]) {
        if (!b) continue;
        const n = put(div('hit', at.hits), { left: b.x, top: b.y, width: b.w, height: b.h });
        n.addEventListener('pointerenter', () => on.point(i));
        n.addEventListener('pointerleave', () => on.point(null));
        n.addEventListener('click', (e) => { e.preventDefault(); e.stopPropagation(); if (e.isTrusted) on.pick(i); });
      }
    }
  }
  /** The marks of what is on the panel's list: all but the rows in `without`. */
  function list(without) {
    if (!host) return;
    page = { w: document.documentElement.clientWidth, h: Math.max(document.documentElement.scrollHeight, innerHeight) };
    shown = new Map();
    const taken = [];
    const rows = [...all].filter(([i]) => !without.has(i));
    for (const [i, g] of rows) {
      const many = rows.length > MANY;
      const tries = [...(many ? [] : [g.say]), g.brief, ...(g.X ? [g.brief.replace(/^\S* /, '')] : [])].map((text) => ({ text, b: place(g, text, taken) })).filter(({ b }) => b);
      const tag = (many && g.X && tries.find(({ b }) => b.i === 0)) || tries[0] || null;
      if (tag) taken.push(tag.b);
      shown.set(i, { ...g, tag });
    }
    if (lit !== null && !shown.has(lit)) unlight();
    drawRest();
    drawHits();
  }

  /* ---------------------------------- lit ---------------------------------- */

  function inView(i) {
    const { s } = shown.get(i);
    const v = seen();
    return s.y + Math.min(s.h, 40) > v.y + 4 && s.y < v.y + v.h - 24;
  }
  /** Brings a selected one into view, if it isn't well within it. */
  function go(i) {
    const { s } = shown.get(i);
    const v = seen();
    if (s.y > v.y + 60 && s.y + Math.min(s.h, 200) < v.y + v.h - 60) return false;
    scrollTo({ top: Math.max(0, s.y - v.h / 3 - (v.y - scrollY)), behavior: 'instant' });
    return true;
  }
  /** One pointed at in the panel and out of view: the page stays, and says which way it is. */
  function far(i) {
    at.far.replaceChildren();
    if (i === null) return;
    const v = seen();
    const up = shown.get(i).s.y < v.y;
    const n = div(`lab far${tone.dark() ? ' dk' : ''}`, at.far, up ? 'Further up the page ↑' : 'Further down the page ↓');
    const y = v.y - scrollY;
    put(n, { left: v.x - scrollX + v.w / 2, top: up ? y + 12 : y + v.h - 12 - TALL });
  }
  function unlight() {
    if (!host) return;
    lit = null;
    far(null);
    at.dim.replaceChildren();
    at.top.replaceChildren();
    drawRest();
  }
  function light(i) {
    const g = shown.get(i);
    unlight();
    if (!g) return;
    lit = i;
    drawRest();
    const { s, a } = g;
    const v = seen();
    const x = Math.max(0, Math.min(a.x, s.x) - 10 - (g.kind === 'corner' ? 0 : 14));
    const y = Math.min(a.y, s.y) - 10;
    const r = Math.max(a.x + a.w, s.x + s.w) + 10 + (g.kind === 'icon' ? 14 : 0);
    const b = Math.max(a.y + a.h, s.y + s.h) + 10;
    const dark = tone.dark();
    svg(at.dim, [path(`M0 0H${Math.max(page.w, document.documentElement.scrollWidth)}V${page.h}H0z${round({ x, y, w: r - x, h: b - y }, 6)}`, { 'fill-rule': 'evenodd', fill: dark ? 'oklch(13% 0 0 / .78)' : 'oklch(97.8% 0 0 / .78)' })]);
    svg(at.top, lines(g));
    if (!ready()) { if (g.tag) label(at.top, g, g.tag.text, g.tag.b); return; }
    // Beside both things, right if there is room, else left; else where it covers neither the gap nor what it is between.
    const top = clamp(g.gap.y - LOUPE / 2, v.y + 8, v.y + v.h - LOUPE - 8);
    const near = clamp(g.gap.x - 20, v.x + 10, v.x + v.w - LOUPE - 10);
    const spot = { x: g.gap.x - 30, y: g.gap.y - 30, w: 60, h: 60 };
    const box = ([left, up]) => ({ x: left, y: up, w: LOUPE, h: LOUPE });
    const fits = (c) => c.x >= v.x + 8 && c.x + LOUPE <= v.x + v.w - 8 && c.y >= v.y + 8 && c.y + LOUPE <= v.y + v.h - 8;
    const where = [[r + 24, top], [x - 24 - LOUPE, top], [near, b + 16], [near, y - 16 - LOUPE]].map(box).find(fits)
      ?? [v.x + v.w - LOUPE - 10, v.x + 10, g.gap.x + 60, g.gap.x - 60 - LOUPE].map((left) => box([clamp(left, v.x + 10, v.x + v.w - LOUPE - 10), top])).sort((c, d) => overlap(c, spot) - overlap(d, spot) || overlap(c, s) - overlap(d, s))[0];
    const loupe = put(div(`loupe${dark ? ' dk' : ''}`, at.top), { left: where.x, top: where.y });
    const half = LOUPE / 2;
    loupe.style.backgroundImage = `url("${shot.dataUrl}")`;
    loupe.style.backgroundSize = `${shot.width * g.k}px auto`;
    loupe.style.backgroundPosition = `${half - (g.gap.x - shot.scrollX) * g.k}px ${half - (g.gap.y - shot.scrollY) * g.k}px`;
    svg(loupe, lines(g, true), { width: LOUPE, height: LOUPE, viewBox: `${g.gap.x - half / g.k} ${g.gap.y - half / g.k} ${LOUPE / g.k} ${LOUPE / g.k}`, style: 'overflow:hidden' });
    label(loupe, g, g.say);
  }

  /* ---------------------------------- the capture ---------------------------------- */

  // The close-up draws the marks itself, so they are off the page while it is captured. One capture serves every close-up
  // until the page moves: they go once, not at each one.
  let back = 0;
  const away = (yes) => {
    clearTimeout(back);
    for (const layer of [at.rest, at.dim, at.top, at.far]) layer.classList.toggle('away', yes);
    if (yes) back = setTimeout(() => { if (at) away(false); }, 1500);
  };
  function ready() {
    const v = seen();
    return !!shot && performance.now() - shot.at < SHOT_MS && shot.scrollX === v.x && shot.scrollY === v.y && shot.width === v.w;
  }
  function keep(capture) {
    if (!host) return;
    away(false);
    if (capture?.dataUrl) shot = { ...capture, at: performance.now() };
  }

  /** `found`: `[row, { f, say, node }]` for each finding. `handlers`: `point(row or null)` and `pick(row)` on the page. Nothing is drawn before `list`. */
  function show(found, view, handlers) {
    clear();
    seen = view;
    on = handlers;
    host = document.createElement('impeccable-align-marks');
    host.className = 'impeccable-align';
    host.style.cssText = 'all:initial;position:absolute;left:0;top:0;width:0;height:0;z-index:2147483646;pointer-events:none';
    const root = host.attachShadow({ mode: 'closed' });
    const style = document.createElement('style');
    style.textContent = CSS;
    root.append(style);
    at = Object.fromEntries(['rest', 'dim', 'top', 'far', 'hits'].map((name) => [name, div('l', root)]));
    tone = globalThis.__impeccableSelect.tone(root);
    document.documentElement.append(host);
    addEventListener('scroll', still, { capture: true, passive: true });
    words = readWords();
    all = new Map(found.map(([i, one]) => [i, geometry(one)]).filter(([, g]) => g));
    for (const g of all.values()) g.near = words.filter((o) => o.y < g.s.y + g.s.h + 420 && o.y + o.h > g.s.y - 420 && o.y < Math.max(g.s.y + g.s.h, g.a.y + g.a.h) + 60 && o.y + o.h > Math.min(g.s.y, g.a.y) - 60);
  }
  const still = () => { if (at?.far.firstChild) far(null); };
  function clear() {
    clearTimeout(back);
    removeEventListener('scroll', still, { capture: true });
    host?.remove();
    host = at = tone = lit = shot = null;
    words = [];
    all = new Map();
    shown = new Map();
  }

  globalThis.__impeccableAlignMarks = { show, list, has: (i) => shown.has(i), inView, go, far, light, unlight, away, ready, keep, clear, isOwn: (node) => !!host && node === host };
})();
