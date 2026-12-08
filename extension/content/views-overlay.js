// The Views lens on the page (REN-2750): while a view's thumbnail is hovered in the side panel, that view of what is on
// screen lies over the viewport, at the size it was captured. It never takes a click, and leaves with the hover.
// A view is a picture of where the page was scrolled to: once the page moves it comes off, and the panel is told when the
// page rests, to draw the views again. Laid over anywhere else, it would look as if the page had jumped.
//
// One host element with a closed shadow root, so no page style reaches it. A classic script for the content world;
// sets globalThis.__impeccableViews.
(() => {
  if (globalThis.__impeccableViews) return;
  let host = null;
  let cover = null;
  let quiet = null;
  let capturing = null;
  // The capture the page still looks like, by number; 0 once it has moved.
  let shot = 0;
  let shots = 0;
  let resting = 0;
  const REST_MS = 200;

  /** The page scrolled (or its main pane did, not a strip within it), or the window changed size. */
  function moved(event) {
    const pane = event.type === 'scroll' && event.target !== document ? event.target : null;
    if (pane && pane.clientWidth * pane.clientHeight < innerWidth * innerHeight / 4) return;
    change();
  }
  /** What is on screen is no longer what was captured. */
  function change() {
    shot = 0;
    cancelAnimationFrame(showing);
    // At once, with no fade: the page is already moving under it.
    if (cover) { cover.style.transition = 'none'; cover.classList.remove('on'); }
    globalThis.__impeccableViews.onmove?.();
    clearTimeout(resting);
    resting = setTimeout(() => { void Promise.resolve(chrome.runtime.sendMessage({ action: 'views-moved' })).catch(() => undefined); }, REST_MS);
  }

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
    // Listening again adds nothing. What moved before this is in the capture.
    addEventListener('scroll', moved, { capture: true, passive: true });
    addEventListener('resize', moved);
    clearTimeout(resting);
    shot = ++shots;
    return { width: innerWidth, height: innerHeight, shot };
  }

  /** Captured: a view may show again. */
  function ready() {
    capturing?.remove();
    capturing = null;
  }

  // The frame a show waits for, so a hide that comes first keeps it hidden.
  let showing = 0;
  function show(dataUrl, of) {
    if (of !== shot) return;
    mount();
    cover.style.transition = '';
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
    removeEventListener('scroll', moved, { capture: true });
    removeEventListener('resize', moved);
    clearTimeout(resting);
    shot = 0;
    host?.remove();
    quiet?.remove();
    capturing?.remove();
    host = cover = quiet = capturing = null;
  }

  // Heat map (heat-overlay.js) captures the page the same way, and draws its own: `onmove` is called as the page moves.
  globalThis.__impeccableViews = { prepare, ready, show, hide, clear, change, isNow: (of) => of === shot, onmove: null };

  // The side panel's Views lens, through the worker (background/service-worker.js `viewsStep`).
  globalThis.chrome?.runtime?.onMessage?.addListener((msg, _sender, reply) => {
    if (msg?.action === 'views-prepare') { prepare().then(reply, () => reply(null)); return true; }
    if (msg?.action === 'views-ready') { ready(); reply({ ok: true }); }
    else if (msg?.action === 'views-show') { show(msg.dataUrl, msg.shot); reply({ ok: true }); }
    else if (msg?.action === 'views-hide') { hide(); reply({ ok: true }); }
    else if (msg?.action === 'views-clear') { clear(); reply({ ok: true }); }
    return false;
  });
})();
