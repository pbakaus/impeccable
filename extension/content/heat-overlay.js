// Heat map on the page: how strongly each part stands out, in see-through colors over a gray copy of the page. What blends
// in stays clear. The scores are the rule core's (background/service-worker.js `heatScores`), one for each few pixels of
// what is on screen: they are of one capture, so once the page moves the colors come off, and the panel, told when the
// page rests, has it worked out again. The capture itself is the Views lens's (views-overlay.js), told apart by number.
//
// While it is on, a click picks what is under it instead of pressing it (select.js `picker`): the panel is sent what is
// pointed at and what is picked, each with its score. Esc takes the pick back, and one whose element or page goes is
// dropped. Turned off, the page has its clicks back, and the pick is only kept.
//
// The side panel holds it on over a port of its own (walks/panel/panel.js `openHeat`): the port closing, whatever closed
// it, takes everything off. One host element with a closed shadow root. A classic script for the content world.
(() => {
  if (globalThis.__impeccableHeat) return;
  globalThis.__impeccableHeat = true;
  const views = globalThis.__impeccableViews;
  const { frames, picker, describe, tagOf, pageNow } = globalThis.__impeccableSelect;
  /** From blends in to stands out; the panel's bar has the same (panel.css `.hm-bar`). */
  const STOPS = [[0, [18, 24, 38]], [0.25, [20, 122, 152]], [0.5, [238, 190, 44]], [0.75, [236, 96, 34]], [1, [246, 32, 56]]];
  function colorOf(t) {
    const i = Math.max(1, STOPS.findIndex(([at]) => t <= at));
    const [[from, a], [to, b]] = [STOPS[i - 1], STOPS[i]];
    return a.map((v, c) => Math.round(v + (b[c] - v) * (t - from) / (to - from)));
  }

  let host = null;
  let parts = null;
  let held = null;
  let on = false;
  /** The scores of what is on screen, `{ cell, cols, rows, at, seen }`, `seen` the part of the window they are of; null from the moment the page moves. */
  let grid = null;
  let hover = null;
  let picked = null;
  /** Picked while the page was still being worked out: the panel hears of it with its score. */
  let late = false;
  let watch = null;
  let page = '';
  let tall = 0;

  function mount() {
    if (host?.isConnected) return;
    parts?.picker.listen(false);
    host = document.createElement('impeccable-heat');
    // The Views lens's class: it steps aside for a capture (views-overlay.js), and a scan's capture leaves it out.
    host.className = 'impeccable-views';
    host.style.cssText = 'all:initial;position:fixed;inset:0;z-index:2147483646;pointer-events:none;overflow:hidden';
    const root = host.attachShadow({ mode: 'closed' });
    const style = document.createElement('style');
    style.textContent = `
      :is(div, canvas) { position:absolute; left:0; top:0; pointer-events:none; opacity:0; visibility:hidden; transition:opacity 250ms cubic-bezier(0.2,0.8,0.2,1), visibility 0s 250ms; }
      :is(div, canvas).on { opacity:1; visibility:inherit; transition-delay:0s; }
      :is(div, canvas).cut { transition:none; }
      div { inset:0; backdrop-filter:grayscale(1); }
      @media (prefers-reduced-motion: reduce) { :is(div, canvas) { transition:none; } }
    `;
    parts = { veil: document.createElement('div'), colors: document.createElement('canvas'), cursor: document.createElement('style') };
    root.append(style, parts.veil, parts.colors);
    parts.frames = frames(root);
    parts.picker = picker({
      cursor: parts.cursor,
      onHover(el) { hover = el; place(); tellOver(); },
      onPick(el) {
        page = pageNow();
        picked = el;
        late = true;
        tellPick();
        place();
        tellOver();
      },
      onBack() {
        if (!picked) return false;
        drop();
        place();
        tellOver();
        return true;
      },
    });
    // Outside the shadow root, so it says what the pointer is over the page; gone with the host.
    host.append(parts.cursor);
    document.documentElement.append(host);
    if (on) parts.picker.listen(true);
  }

  /** The colors of the scores there are, shown or put away. `cut`: at once, as the page is already moving under them. */
  function show(cut = false) {
    if (!parts) return;
    for (const part of [parts.veil, parts.colors]) {
      part.classList.toggle('cut', cut);
      part.classList.toggle('on', on && !!grid);
    }
  }
  function draw() {
    const { cell, cols, rows, at, seen } = grid;
    Object.assign(parts.colors, { width: cols, height: rows });
    parts.colors.style.cssText = `left:${seen.left}px;top:${seen.top}px;width:${cols * cell}px;height:${rows * cell}px`;
    const ctx = parts.colors.getContext('2d');
    const image = ctx.createImageData(cols, rows);
    for (let i = 0; i < cols * rows; i++) {
      const t = at(i);
      image.data.set([...colorOf(t), 255 * 0.74 * Math.min(1, Math.max(0, (t - 0.1) / 0.34))], i * 4);
    }
    ctx.putImageData(image, 0, 0);
  }

  const boxOf = (el) => (el?.isConnected ? el.getBoundingClientRect() : null);
  function place() {
    if (!parts) return;
    const set = on ? picked : null;
    const over = on && hover !== picked ? hover : null;
    parts.frames.select(boxOf(set), tagOf(set));
    parts.frames.point(boxOf(over), tagOf(over));
  }

  /** How strongly an element stands out: the average of its strongest quarter, so thin words and round shapes count as they look. Null when none of it is on screen. */
  function scoreOf(el) {
    const r = boxOf(el);
    if (!grid || !r) return null;
    const { cell, cols, rows, at, seen } = grid;
    const right = Math.min(r.right - seen.left, seen.width, cols * cell);
    const bottom = Math.min(r.bottom - seen.top, seen.height, rows * cell);
    const left = Math.max(0, r.left - seen.left);
    const top = Math.max(0, r.top - seen.top);
    if (right <= left || bottom <= top) return null;
    // The cells whose middle is in it; for one thinner than a cell, those at its own middle.
    const span = (from, to) => { const a = Math.ceil(from / cell - 0.5); const b = Math.ceil(to / cell - 0.5); return b > a ? [a, b] : [Math.floor((from + to) / 2 / cell), Math.floor((from + to) / 2 / cell) + 1]; };
    const [x0, x1] = span(left, right);
    const [y0, y1] = span(top, bottom);
    const all = [];
    for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) all.push(at(y * cols + x));
    all.sort((a, b) => b - a);
    const most = all.slice(0, Math.ceil(all.length / 4));
    return most.reduce((sum, t) => sum + t, 0) / most.length;
  }
  const scored = (el) => { const t = scoreOf(el); return t === null ? null : { t, color: colorOf(t) }; };

  let told = null;
  /** What the pointer is over, for the ring on the panel's bar. While the page is worked out the ring stays where it was. */
  function tellOver(again = false) {
    const over = on && hover && hover !== picked ? hover : null;
    if (over && !grid) return;
    const now = over ? scored(over) : null;
    if (now?.t === told?.t && !again) return;
    told = now;
    held?.postMessage({ over: now });
  }
  /** The pick with its score. One scrolled more than half away keeps the score it had on its own screen. */
  function tellPick() {
    const r = boxOf(picked);
    if (!r || !grid) return;
    const { top, height } = grid.seen;
    if (!late && Math.min(r.bottom, top + height) - Math.max(r.top, top) < Math.min(r.height, height) / 2) return;
    const score = scored(picked);
    if (!score) return;
    late = false;
    held?.postMessage({ pick: { ...describe(picked), ...score } });
  }
  function drop() {
    picked = null;
    late = false;
    held?.postMessage({ pick: null });
  }

  function moved() {
    grid = null;
    show(true);
    place();
  }
  /** A pick whose element or page is gone is dropped, what moved by itself has its frame moved, and a page that changed is worked out again. */
  function check() {
    const elsewhere = pageNow() !== page;
    const height = document.documentElement.scrollHeight;
    if (picked && (elsewhere || !picked.isConnected)) drop();
    if (hover && !hover.isConnected) { hover = null; tellOver(); }
    if ((elsewhere || height !== tall) && grid) views.change();
    page = pageNow();
    tall = height;
    place();
  }

  function clear() {
    on = false;
    parts?.picker.listen(false);
    clearInterval(watch);
    views.clear();
    views.onmove = null;
    host?.remove();
    host = parts = held = grid = hover = picked = watch = told = null;
    late = false;
  }

  chrome.runtime.onConnect.addListener((port) => {
    if (port.name !== 'impeccable-heat') return;
    if (held) clear();
    held = port;
    page = pageNow();
    tall = document.documentElement.scrollHeight;
    views.onmove = moved;
    watch = setInterval(check, 250);
    port.onMessage.addListener((msg) => {
      if (held !== port) return;
      if (msg.clear) { picked = null; late = false; place(); tellOver(); return; }
      if (typeof msg.on !== 'boolean') return;
      on = msg.on;
      mount();
      if (!on) hover = null;
      parts.picker.listen(on);
      show();
      place();
      tellOver();
    });
    port.onDisconnect.addListener(() => { if (held === port) clear(); });
  });

  // One working out, in the worker's hands (`heatOf`): the page alone for its capture, then the scores of it.
  chrome.runtime.onMessage.addListener((msg, _sender, reply) => {
    if (msg?.action === 'heat-prepare') {
      const port = held;
      if (!port) { reply(null); return false; }
      views.prepare().then((size) => {
        if (held === port) { reply(size); return; }
        if (!held) views.clear();
        reply(null);
      }, () => reply(null));
      return true;
    }
    if (msg?.action === 'heat-scores') {
      const current = !!held && views.isNow(msg.shot);
      if (current) {
        const { cell, cols, rows, scores } = msg.grid;
        const bytes = atob(scores);
        grid = { cell, cols, rows, at: (i) => bytes.charCodeAt(i) / 255, seen: views.seen() };
        mount();
        draw();
        // A frame first, so a host just added fades in.
        requestAnimationFrame(() => show());
        if (picked) tellPick();
        tellOver(true);
      }
      reply({ ok: current });
    }
    return false;
  });
})();
