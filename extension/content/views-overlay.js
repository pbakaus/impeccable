// The Views lens on the page (REN-2750): while a view's thumbnail is hovered in the side panel, that view of what is on
// screen lies over the viewport, at the size it was captured. It never takes a click, and leaves with the hover.
//
// One host element with a closed shadow root, so no page style reaches it. A classic script for the content world;
// sets globalThis.__impeccableViews.
(() => {
  if (globalThis.__impeccableViews) return;
  let host = null;
  let cover = null;
  let quiet = null;
  let capturing = null;

  function mount() {
    if (host?.isConnected) return;
    host = document.createElement('impeccable-views');
    // The class keeps the host out of a scan's capture (content-script.js `OWN`).
    host.className = 'impeccable-views';
    host.style.cssText = 'all:initial;position:fixed;inset:0;z-index:2147483646;pointer-events:none';
    const root = host.attachShadow({ mode: 'closed' });
    const style = document.createElement('style');
    style.textContent = `
      img { position:fixed; left:0; top:0; width:100vw; height:100vh; object-fit:cover; object-position:left top; opacity:0;
        transition: opacity 120ms cubic-bezier(0.2,0.8,0.2,1); }
      img.on { opacity:1; }
      @media (prefers-reduced-motion: reduce) { img { transition:none; } }
    `;
    cover = document.createElement('img');
    cover.alt = '';
    root.append(style, cover);
    document.documentElement.append(host);
  }

  /**
   * One lens at a time: the detector's outlines step aside while the lens is open (back on clear), and a view shown
   * steps aside for the capture, so the views are drawn from the page alone.
   */
  async function prepare() {
    if (!quiet) {
      quiet = document.createElement('style');
      quiet.textContent = '.impeccable-overlay, .impeccable-spotlight-backdrop { visibility: hidden !important; }';
      document.documentElement.append(quiet);
    }
    capturing?.remove();
    capturing = document.createElement('style');
    capturing.textContent = '.impeccable-views { visibility: hidden !important; }';
    document.documentElement.append(capturing);
    // Two frames for that to paint, or 100 ms: a hidden tab runs no frames.
    await Promise.race([new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))), new Promise((r) => setTimeout(r, 100))]);
    return { width: innerWidth, height: innerHeight };
  }

  /** Captured: a view may show again. */
  function ready() {
    capturing?.remove();
    capturing = null;
  }

  // The frame a show waits for, so a hide that comes first keeps it hidden.
  let showing = 0;
  function show(dataUrl) {
    mount();
    cover.src = dataUrl;
    cancelAnimationFrame(showing);
    showing = requestAnimationFrame(() => cover?.classList.add('on'));
  }

  function hide() {
    cancelAnimationFrame(showing);
    cover?.classList.remove('on');
  }

  function clear() {
    cancelAnimationFrame(showing);
    host?.remove();
    quiet?.remove();
    capturing?.remove();
    host = cover = quiet = capturing = null;
  }

  globalThis.__impeccableViews = { prepare, ready, show, hide, clear };

  // The side panel's Views lens, through the worker (background/service-worker.js `viewsStep`).
  globalThis.chrome?.runtime?.onMessage?.addListener((msg, _sender, reply) => {
    if (msg?.action === 'views-prepare') { prepare().then(reply, () => reply(null)); return true; }
    if (msg?.action === 'views-ready') { ready(); reply({ ok: true }); }
    else if (msg?.action === 'views-show') { show(msg.dataUrl); reply({ ok: true }); }
    else if (msg?.action === 'views-hide') { hide(); reply({ ok: true }); }
    else if (msg?.action === 'views-clear') { clear(); reply({ ok: true }); }
    return false;
  });
})();
