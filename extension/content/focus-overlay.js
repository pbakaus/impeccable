// Focus check on the page: the whole page seen through Squint (gray and blurred) or Notan (three flat tones), as a live
// filter over the viewport. The page itself is never touched: it scrolls, clicks and changes under it as usual.
//
// The side panel holds it on over a port of its own (walks/panel/panel.js `openFocus`): the port closing, whatever
// closed it (the check left, the panel closed, the extension reloaded), takes it off.
//
// One host element with a closed shadow root, so no page style reaches it. A classic script for the content world.
(() => {
  if (globalThis.__impeccableFocus) return;
  globalThis.__impeccableFocus = true;
  let host = null;
  let parts = null;
  let held = null;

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
    parts = { squint: veil('squint'), notan: veil('notan'), tones };
    root.append(style, svg('svg', { 'aria-hidden': 'true' }, svg('filter', { id: 'tones', 'color-interpolation-filters': 'sRGB', x: 0, y: 0, width: 1, height: 1 },
      svg('feColorMatrix', { values: `${gray}${gray}${gray}0 0 0 1 0` }), svg('feComponentTransfer', {}, ...tones))), parts.squint, parts.notan);
    document.documentElement.append(host);
    size();
    addEventListener('resize', size);
  }

  /** The blur of the core's own Squint (crates/comp `views::squint`, three box blurs of this radius) as one Gaussian. */
  function size() {
    const r = Math.min(12, Math.max(2, Math.round(innerWidth * 0.007)));
    host?.style.setProperty('--blur', `${Math.sqrt(r * (r + 1)).toFixed(2)}px`);
  }

  function look({ view, tones }) {
    mount();
    if (tones) {
      const table = Array.from({ length: 256 }, (_, v) => (v < tones[0] ? 0 : v < tones[1] ? 0.502 : 1)).join(' ');
      for (const part of parts.tones) part.setAttribute('tableValues', table);
    }
    // A frame first, so a host just added fades in.
    requestAnimationFrame(() => { for (const kind of ['squint', 'notan']) parts?.[kind].classList.toggle('on', kind === view); });
  }

  function clear() {
    removeEventListener('resize', size);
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
