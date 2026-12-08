// Focus check on the page: the whole page seen through Squint (gray and blurred) or Notan (three flat tones), as a live
// filter over the viewport. The page scrolls and changes under it as usual.
//
// While a look is on, a click picks what is under it instead of pressing it (select.js `picker`), and the panel is sent
// what it is. One pick a look, outlined while its look is on; Notan takes links and buttons alone. Esc takes the pick
// back, and one whose element or page goes is dropped.
// With neither look on the page has its clicks back, and the picks are only kept.
//
// The side panel holds it on over a port of its own (walks/panel/panel.js `openFocus`): the port closing, whatever
// closed it (the check left, the panel closed, the extension reloaded), takes it off.
//
// One host element with a closed shadow root, so no page style reaches it; the frames in it are select.js's.
// A classic script for the content world.
(() => {
  if (globalThis.__impeccableFocus) return;
  globalThis.__impeccableFocus = true;
  const { frames, picker, describe, tagOf, pageNow } = globalThis.__impeccableSelect;
  let host = null;
  let parts = null;
  let held = null;
  let view = null;
  let hover = null;
  let watch = null;
  let page = '';
  const picks = { squint: null, notan: null };

  function mount() {
    if (host?.isConnected) return;
    host = document.createElement('impeccable-focus');
    // The Views lens's class keeps the host out of a scan's capture (content-script.js `OWN`).
    host.className = 'impeccable-views';
    host.style.cssText = 'all:initial;position:fixed;inset:0;z-index:2147483646;pointer-events:none;overflow:hidden';
    const root = host.attachShadow({ mode: 'closed' });
    // Past the edges, so the blur has no seam there. Hidden once faded: a filter that does nothing still costs.
    const style = document.createElement('style');
    style.textContent = `
      div { position:absolute; inset:-40px; pointer-events:none; visibility:hidden; }
      div.on { visibility:visible; }
      .squint { backdrop-filter:grayscale(0) blur(0); transition:backdrop-filter 340ms cubic-bezier(0.2,0.8,0.2,1), visibility 0s 340ms; }
      .squint.on { backdrop-filter:grayscale(1) blur(var(--blur)); transition-delay:0s; }
      .notan { backdrop-filter:url(#tones); opacity:0; transition:opacity 220ms cubic-bezier(0.2,0.8,0.2,1), visibility 0s 220ms; }
      .notan.on { opacity:1; transition-delay:0s; }
      svg { position:absolute; width:0; height:0; }
      @media (prefers-reduced-motion: reduce) { div { transition:none !important; } }
    `;
    const svg = (tag, attrs = {}, ...inside) => {
      const made = document.createElementNS('http://www.w3.org/2000/svg', tag);
      for (const [name, value] of Object.entries(attrs)) made.setAttribute(name, value);
      made.append(...inside);
      return made;
    };
    const veil = (kind) => Object.assign(document.createElement('div'), { className: kind });
    const gray = '.2126 .7152 .0722 0 0 ';
    const tones = ['feFuncR', 'feFuncG', 'feFuncB'].map((tag) => svg(tag, { type: 'discrete' }));
    parts = { squint: veil('squint'), notan: veil('notan'), tones, cursor: document.createElement('style') };
    root.append(style, svg('svg', { 'aria-hidden': 'true' }, svg('filter', { id: 'tones', 'color-interpolation-filters': 'sRGB', x: 0, y: 0, width: 1, height: 1 },
      svg('feColorMatrix', { values: `${gray}${gray}${gray}0 0 0 1 0` }), svg('feComponentTransfer', {}, ...tones))), parts.squint, parts.notan);
    parts.frames = frames(root);
    parts.picker = picker({
      cursor: parts.cursor,
      pressOnly: () => view === 'notan',
      onHover(el) { hover = el; place(); },
      onPick(el) {
        page = pageNow();
        picks[view] = el;
        held?.postMessage({ look: view, pick: describe(el) });
        place();
      },
      onBack() {
        if (!picks[view]) return false;
        drop(view);
        place();
        return true;
      },
    });
    // Outside the shadow root, so it says what the pointer is over the page; gone with the host.
    host.append(parts.cursor);
    document.documentElement.append(host);
    size();
    addEventListener('resize', size);
  }

  /** The blur of the core's own Squint (crates/comp `views::squint`, three box blurs of this radius) as one Gaussian. */
  function size() {
    const r = Math.min(12, Math.max(2, Math.round(innerWidth * 0.007)));
    host?.style.setProperty('--blur', `${Math.sqrt(r * (r + 1)).toFixed(2)}px`);
  }

  /* ---------------------------------- picking ---------------------------------- */

  const boxOf = (el) => (el?.isConnected ? el.getBoundingClientRect() : null);
  function place() {
    if (!parts) return;
    const pick = view && picks[view];
    const over = view && hover !== pick ? hover : null;
    parts.frames.select(boxOf(pick), tagOf(pick));
    parts.frames.point(boxOf(over), tagOf(over));
  }
  function drop(look) {
    picks[look] = null;
    held?.postMessage({ look });
  }
  /** The picks whose element or page is gone are dropped, and what moved by itself has its frame moved. */
  function check() {
    const moved = pageNow() !== page;
    page = pageNow();
    for (const look of ['squint', 'notan']) if (picks[look] && (moved || !picks[look].isConnected)) drop(look);
    if (!hover?.isConnected) hover = null;
    place();
  }

  function look({ view: next, tones, clear: cleared }) {
    if (cleared) { picks[cleared] = null; place(); return; }
    // The page took the host away: its picker's listeners go too.
    const fresh = !host?.isConnected;
    if (fresh) parts?.picker.listen(false);
    mount();
    page ||= pageNow();
    const was = view;
    view = next;
    if (was !== next || fresh) parts.picker.listen(!!next);
    watch ??= setInterval(check, 250);
    // What the pointer is on may be nothing to this look (Notan takes links and buttons alone).
    if (next) parts.picker.under(); else { hover = null; place(); }
    if (tones) {
      const table = Array.from({ length: 256 }, (_, v) => (v < tones[0] ? 0 : v < tones[1] ? 0.502 : 1)).join(' ');
      for (const part of parts.tones) part.setAttribute('tableValues', table);
    }
    // A frame first, so a host just added fades in.
    requestAnimationFrame(() => { for (const kind of ['squint', 'notan']) parts?.[kind].classList.toggle('on', kind === view); });
  }

  function clear() {
    removeEventListener('resize', size);
    view = hover = null;
    parts?.picker.listen(false);
    clearInterval(watch);
    picks.squint = picks.notan = watch = null;
    page = '';
    host?.remove();
    host = parts = held = null;
  }

  chrome.runtime.onConnect.addListener((port) => {
    if (port.name !== 'impeccable-focus') return;
    held = port;
    port.onMessage.addListener((msg) => { if (held === port) look(msg); });
    port.onDisconnect.addListener(() => { if (held === port) clear(); });
  });
  // The page alone, painted, for the capture that Notan's two cut-offs come from (background/service-worker.js `focusOn`).
  chrome.runtime.onMessage.addListener((msg, _sender, reply) => {
    if (msg?.action !== 'focus-prepare') return false;
    clear();
    Promise.race([new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))), new Promise((r) => setTimeout(r, 100))])
      .then(() => reply({ width: innerWidth, height: innerHeight }));
    return true;
  });
})();
