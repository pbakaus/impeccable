// The Alignment tab's marks on the page (REN-2750). At rest, only the edges that are off: the edge to meet as an ink
// dashed hairline, the edge that is off in patina, and how far in a small tag in the gutter beside it. Focused (a row
// hovered in the panel), the rest of the page dims around that one miss and a loupe magnifies the gap from a capture
// of the visible tab taken before the dim.
//
// The Check list (REN-3110) shares the spotlight and the loupe: its rows (the detector's rules, align's and optical's
// misses) are put in page order here, where their elements can be measured, and the page stays quiet until a row is
// hovered (Paul's taste: one plain list, never marks scattered over the page).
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
  /** What a focus spotlights, by row: `{ s, a, gap, label }` in document coordinates (align's misses, or Check's rows). */
  let spots = [];
  /** Align check (signed out): the row lit now, and whether it is selected. */
  let lit = null;
  let held = false;
  /** Align check draws its own marks (content/align-marks.js), and its lit finding. `chosen`: the one selected, also while another is pointed at. */
  let gold = null;
  let chosen = null;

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
    spots = findings.map((f) => ({ ...geometry(f), label: `${f.fix?.px ?? f.measure?.value}px` }));
    mount();
    const { w, h } = size();
    svg.setAttribute('width', w);
    svg.setAttribute('height', h);
    blur();
    gold?.clear();
    gold = null;
    drawMarks();
  }

  /** What is seen of the page, in its own px: with the page pinched larger on a trackpad, less than the window, and what Chrome captures. */
  function seen() {
    const { scale = 1, offsetLeft = 0, offsetTop = 0 } = globalThis.visualViewport ?? {};
    return { x: scrollX + offsetLeft, y: scrollY + offsetTop, w: innerWidth / scale, h: innerHeight / scale };
  }

  /**
   * Brings finding `index` into view if it is not, and answers where its gap is in the viewport and the scale of a
   * capture of the visible tab (device px per CSS px). The panel takes the capture, then calls `focus`.
   */
  async function prepare(index, as) {
    const spot = spots[index];
    if (!spot) return null;
    // Lit already: it stays. Another one lit: off first, or the capture would have it.
    if (as && lit === index) { held = as === 'held'; if (gold) { chosen = held ? index : null; gold.far(null); } return { done: true }; }
    const painted = () => Promise.race([new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))), new Promise((r) => setTimeout(r, 100))]);
    if (gold) return prepareGold(index, as, painted);
    if (as && lit !== null) { hush(); await painted(); }
    const box = spot.s;
    const view = seen();
    const inView = box.y >= view.y && box.y + Math.min(box.h, 48) <= view.y + view.h;
    if (!inView) {
      scrollTo({ top: Math.max(0, box.y - view.h / 3 - (view.y - scrollY)), behavior: 'instant' });
      // Two frames for the scroll to paint, or 100 ms: a hidden tab runs no frames, and a prepare that never ends would
      // hold the tab's lane in the worker, and the clear queued behind it.
      await painted();
    }
    const { x, y, w } = seen();
    return { scrollX: x, scrollY: y, width: w };
  }

  /**
   * The same for Align check. Pointing never scrolls the page: one out of view has only its way there said. Selecting does,
   * once. The marks step aside for the capture, and a capture still good serves again, with nothing more to do.
   */
  async function prepareGold(index, as, painted) {
    if (!gold.has(index)) return null;
    if (as === 'held' && chosen !== index && gold.go(index)) await painted();
    if (as === 'held') chosen = index;
    if (as !== 'held' && !gold.inView(index)) {
      if (!held) hush();
      gold.far(index);
      return { done: true };
    }
    if (gold.ready()) { focus(index, null, as); return { done: true }; }
    gold.away(true);
    await painted();
    const { x, y, w } = seen();
    return { scrollX: x, scrollY: y, width: w };
  }

  /** Dims the page around finding `index` and, given a capture of the visible tab, magnifies its gap. */
  function focus(index, capture, as) {
    const spot = spots[index];
    if (!spot || !svg) return;
    if (!gold) blur();
    if (as) { lit = index; held = as === 'held'; }
    if (gold) { gold.light(index); return; }
    const { s, a, gap: g, label, zoom = true, k: near = ZOOM, gutter = true } = spot;
    const pad = 10;
    // Wide enough on the left to keep an alignment miss's own tag, which sits in the gutter beside its edge, out of the dim.
    const x = Math.min(a.x, s.x) - pad - (gutter ? 64 : 0);
    const y = Math.min(a.y, s.y) - pad;
    const r = Math.max(a.x + a.w, s.x + s.w) + pad;
    const b = Math.max(a.y + a.h, s.y + s.h) + pad;
    const { w, h } = size();
    const mask = el('mask', { id: 'imp-align-spot', maskUnits: 'userSpaceOnUse', x: 0, y: 0, width: w, height: h }, el('defs', {}, dim));
    el('rect', { x: 0, y: 0, width: w, height: h, fill: '#fff' }, mask);
    el('rect', { x, y, width: r - x, height: b - y, rx: 6, fill: '#000' }, mask);
    el('rect', { x: 0, y: 0, width: w, height: h, fill: PAPER_DIM, mask: 'url(#imp-align-spot)' }, dim);
    if (!capture?.dataUrl || !zoom) return;
    // The loupe sits beside the spotlight, right of it if there is room, else left; centred on the gap.
    const scale = capture.imageWidth / capture.width;
    const view = seen();
    const left = r + 24 + LOUPE <= view.x + view.w ? r + 24 : Math.max(view.x + 8, x - 24 - LOUPE);
    const top = Math.min(Math.max(g.y - LOUPE / 2, view.y + 8), view.y + view.h - LOUPE - 8);
    // The capture is of the viewport: the gap's place in it is its document place less the scroll at capture.
    const cx = (g.x - capture.scrollX) * scale;
    const cy = (g.y - capture.scrollY) * scale;
    const k = near / scale;
    loupe.style.left = `${left}px`;
    loupe.style.top = `${top}px`;
    loupe.style.backgroundImage = `url("${capture.dataUrl}")`;
    loupe.style.backgroundSize = `${capture.imageWidth * k}px auto`;
    loupe.style.backgroundPosition = `${LOUPE / 2 - cx * k}px ${LOUPE / 2 - cy * k}px`;
    loupe.replaceChildren(...(label ? [Object.assign(document.createElement('span'), { className: 'px tag', textContent: label })] : []));
    requestAnimationFrame(() => loupe.classList.add('on'));
  }

  /** Back to the marks alone; a focus still on its way (capturing, decoding) no longer lands. */
  function blur() {
    focusTurn += 1;
    chosen = null;
    hush();
  }
  function hush() {
    dim?.replaceChildren();
    loupe?.classList.remove('on');
    gold?.unlight();
    lit = null;
    held = false;
  }

  // Pressing the page lets go of what is selected, as on Slop check (content-script.js).
  globalThis.document?.addEventListener?.('pointerdown', (event) => {
    // On a mark of ours the press is its own (`pick`).
    if ((!held && chosen === null) || gold?.isOwn(event.target)) return;
    blur();
    void Promise.resolve(chrome.runtime.sendMessage({ action: 'page-pointer-active', pressed: true })).catch(() => undefined);
  }, { passive: true, capture: true });

  /** Takes everything off the page. */
  function clear() {
    blur();
    gold?.clear();
    gold = null;
    host?.remove();
    quiet?.remove();
    host = svg = marks = dim = loupe = quiet = null;
    findings = [];
    spots = [];
  }

  /* ------------------------------ the Check list (REN-3110) ------------------------------ */

  const KIND = { 'align': 'alignment', optical: 'optical' };
  /** What each miss is, in a few plain words (the instrument's sentence is for the agent): the row's `what`. */
  const WHAT = {
    'align.left': 'Left edge is off', 'align.right': 'Right edge is off', 'align.centre-x': 'Not centred with its row',
    'align.grid': 'Off the grid', 'align.top': 'Top edge is off', 'align.bottom': 'Bottom edge is off',
    'align.centre-y': 'Not centred in its row', 'align.baseline': 'Text sits off the baseline',
    'optical.icon-text': 'Icon sits off its text', 'optical.nested-radius': 'Corner too round for its container',
  };
  /**
   * Where a loupe looks for an optical miss, and how close: between an icon and its text, or at a nested corner, at half
   * align's zoom so both sides of the gap show.
   */
  const OPTICAL_GAP = { 'optical.icon-text': (b) => ({ x: b.x + b.w, y: b.y + b.h / 2 }), 'optical.nested-radius': (b) => ({ x: b.x, y: b.y }) };
  const query = (selector) => {
    try { return [...(globalThis.__impeccableSnapshot?.queryAll?.(selector) ?? document.querySelectorAll(selector))]; } catch { return []; }
  };
  /** An element's box in document coordinates, or null when it takes no room on the page. */
  const boxOf = (node) => {
    const r = node?.getBoundingClientRect?.();
    return r && r.width * r.height > 0 ? { x: r.left + scrollX, y: r.top + scrollY, w: r.width, h: r.height } : null;
  };
  const fixOf = (f) => {
    const px = f.fix?.px ?? f.measure?.value;
    return Number.isFinite(px) ? `${Math.round(px * 10) / 10}px${f.fix?.direction ? ` ${ARROW[f.fix.direction] ?? ''}` : ''}` : '';
  };

  /**
   * One list from the three instruments, in page order (top, then left; what has no place on the page last), numbered
   * from 1. The detector gives one row per rule, at the first of its elements on the page; align and optical give one
   * row per miss. Rows carry words and selectors only, never markup or style. With `scope` (a pick's selector), a
   * detector rule counts only its elements that are the pick or inside it; align and optical were measured inside it.
   * `unsure`: a counted finding outside the pick ("(and 3 more)") may speak for elements inside it that the list doesn't
   * name. The pick's own design rows still stand; the caller says a rule elsewhere may also apply, and never that the
   * pick's design is fine.
   * `gone`: the scope names nothing on the page any more, so nothing was checked.
   */
  function rowsOf({ detector = [], align = [], optical = [] }, scope = '') {
    const pick = scope ? query(scope)[0] ?? null : null;
    if (scope && !pick) return { rows: [], unsure: false, gone: true };
    const inPick = (item) => !pick || (!item.isPageLevel && query(item.selector).some((node) => pick === node || pick.contains(node)));
    const unsure = !!pick && detector.some((item) => !inPick(item) && (item.findings ?? []).some((f) => / \(and \d+ more\)$/.test(f.detail ?? '')));
    const rules = new Map();
    for (const item of detector) {
      if (!inPick(item)) continue;
      for (const f of item.findings ?? []) {
        if (!rules.has(f.type)) rules.set(f.type, { name: f.name || f.type, detail: f.detail ?? '', els: [] });
        rules.get(f.type).els.push({ selector: item.selector, detail: f.detail ?? '', box: item.isPageLevel || item.isHidden ? null : boxOf(query(item.selector)[0]) });
      }
    }
    const before = (a, b) => (a.box && b.box ? a.box.y - b.box.y || a.box.x - b.box.x : a.box ? -1 : b.box ? 1 : 0);
    const rows = [...rules.values()].map((rule) => {
      const first = [...rule.els].sort(before)[0];
      const more = rule.els.length - 1;
      return { kind: 'design', what: rule.name, fix: '', where: `${first.selector || 'Whole page'}${more ? ` and ${more} more` : ''}`, detail: first.detail || rule.detail, box: first.box, gap: null };
    });
    for (const [instrument, list] of [['align', align], ['optical', optical]]) {
      for (const f of list) {
        const box = f.subject?.box ?? null;
        const g = instrument === 'align' && box ? geometry(f) : null;
        rows.push({
          kind: KIND[instrument], what: WHAT[f.check] ?? f.summary ?? f.subject?.label ?? '', fix: fixOf(f), where: f.fix?.selector ?? f.subject?.selector ?? '', detail: f.summary ?? '',
          f, box, anchor: g?.a ?? null, gap: g?.gap ?? (box && OPTICAL_GAP[f.check]?.(box)) ?? null, k: instrument === 'optical' ? ZOOM / 2 : ZOOM,
        });
      }
    }
    return { rows: rows.sort(before).map((row, i) => ({ ...row, n: i + 1 })), unsure };
  }

  /** How far off, in Align check's words, by the way it should move. */
  const TOO = { left: 'too far right', right: 'too far left', up: 'too low', down: 'too high' };
  /** A miss as Align check's card has it: which card, its name as the page has it, and what is off. */
  function missOf(f) {
    const kind = String(f.check ?? '').split('.')[1];
    const px = Math.round((f.fix?.px ?? Math.abs(f.measure?.value ?? 0)) * 10) / 10;
    // `id`, `place` and `off`: which finding it is, by its selector or by where it is, and by how much, to know one removed
    // from the list when it is found again.
    const subject = query(f.subject?.selector)[0];
    const at = subject && globalThis.__impeccablePlaceOf?.(subject);
    const as = (name, way) => ({ id: JSON.stringify([f.check, f.subject?.selector, name, way]), ...(at ? { place: JSON.stringify([f.check, at, name, way]) } : {}), off: kind === 'nested-radius' ? f.subject.at - px : px });
    const about = kind === 'icon-text' && f.anchor ? f.anchor : f.subject;
    const node = query(about?.selector)[0];
    // A corner's label is its radius; any other's is its words, or its bare tag when it has none.
    const words = kind === 'nested-radius' ? node?.getAttribute('aria-label') || (node?.innerText ?? '').trim().split('\n')[0] : about?.label === node?.localName ? '' : about?.label ?? '';
    const name = words ? `“${words.length > 48 ? `${words.slice(0, 47).trimEnd()}…` : words}”` : node?.matches('img, svg, picture, video, canvas') ? 'Picture' : 'Box';
    if (kind === 'nested-radius') return { card: 'corner', name, say: `Round to ${px}px, not ${f.subject.at}px`, ...as(name, '') };
    const way = f.fix?.direction ?? (f.measure?.value > 0 ? 'up' : 'down');
    return { card: kind === 'icon-text' ? 'icon' : way === 'left' || way === 'right' ? 'side' : 'up', name, say: `${px}px ${TOO[way] ?? 'off'}`, ...as(name, way) };
  }

  /**
   * Puts Check's rows on the page, quiet until a row is focused; answers them, numbered, for the list. `marked` (Align
   * check): with marks of its own (content/align-marks.js), drawn once the panel says which rows are on its list (`align-marks`), and each row's `miss`.
   */
  function showCheck(found, scope = '', marked = false) {
    findings = [];
    const { rows, unsure, gone } = rowsOf(found, scope);
    if (marked) for (const row of rows) if (row.f) row.miss = missOf(row.f);
    if (gone) return { rows, unsure, gone };
    mount();
    const { w, h } = size();
    svg.setAttribute('width', w);
    svg.setAttribute('height', h);
    blur();
    drawMarks();
    gold?.clear();
    gold = marked ? globalThis.__impeccableAlignMarks : null;
    const tell = (index, pick) => { void Promise.resolve(chrome.runtime.sendMessage({ action: 'align-point', index, ...(pick ? { pick } : {}) })).catch(() => undefined); };
    gold?.show(rows.flatMap((row, i) => (row.f ? [[i, { f: row.f, say: row.miss.say, node: query(row.f.subject?.selector)[0] }]] : [])), seen, { point: (i) => tell(i), pick: (i) => tell(i, true) });
    // A design rule is about a whole element: the spotlight shows it, and a loupe made for a few pixels would not.
    spots = rows.map((r) => (r.box ? { s: r.box, a: r.anchor ?? r.box, gap: r.gap ?? { x: r.box.x + r.box.w / 2, y: r.box.y + Math.min(r.box.h, 48) / 2 }, label: r.fix, zoom: r.kind !== 'design', k: r.k ?? ZOOM, gutter: false } : null));
    return { rows: rows.map(({ f: _f, anchor: _anchor, gap: _gap, k: _k, ...row }) => row), unsure };
  }

  /** A capture's own pixel width, for its scale: the worker passes the image alone. */
  async function sized(capture) {
    if (!capture?.dataUrl) return null;
    const img = new Image();
    img.src = capture.dataUrl;
    try { await img.decode(); } catch { return null; }
    return { ...capture, imageWidth: img.naturalWidth };
  }

  globalThis.__impeccableAlign = { show, showCheck, prepare, focus, blur, clear };

  // The side panel's Alignment lens, through the worker (background/service-worker.js `alignMarks`).
  globalThis.chrome?.runtime?.onMessage?.addListener((msg, _sender, reply) => {
    if (msg?.action === 'align-show') { show(msg.measurement); reply({ ok: true }); }
    // A pick's check (REN-3145) quiets the page before its scan, so the detector's outlines never flash on it.
    else if (msg?.action === 'check-quiet') { mount(); reply({ ok: true }); }
    else if (msg?.action === 'check-show') reply({ ok: true, ...showCheck(msg.found ?? {}, typeof msg.scope === 'string' ? msg.scope : '', msg.marked === true) });
    // A focus is a turn: begun by its prepare, and dropped if a blur or a newer focus came while it was captured.
    else if (msg?.action === 'align-prepare') { const turn = ++focusTurn; prepare(msg.index, msg.as).then((at) => reply(at && { ...at, turn }), () => reply(null)); return true; }
    else if (msg?.action === 'align-focus') {
      sized(msg.capture).then((capture) => { gold?.keep(capture); if (msg.turn === focusTurn) focus(msg.index, capture, msg.as); reply({ ok: true }); });
      return true;
    }
    else if (msg?.action === 'align-marks') { gold?.list(new Set(msg.without)); reply({ ok: true }); }
    else if (msg?.action === 'align-blur') { blur(); reply({ ok: true }); }
    else if (msg?.action === 'align-clear') { clear(); reply({ ok: true }); }
    return false;
  });
})();
