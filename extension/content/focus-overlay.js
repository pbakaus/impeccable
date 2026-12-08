// Focus check on the page: the whole page seen through Squint (gray and blurred) or Notan (three flat tones), as a live
// filter over the viewport. The page scrolls and changes under it as usual.
//
// While a look is on, a click picks what is under it instead of pressing it: the page never hears the press (as Live's
// picking has it, account/live/pill.js `onPress`), and the panel is sent what it is. One pick a look, outlined while its
// look is on; Notan takes links and buttons alone. Esc takes the pick back, and one whose element or page goes is dropped.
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
  let host = null;
  let parts = null;
  let held = null;
  let view = null;
  let at = null; // where the pointer is, to know what comes under it as the page scrolls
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
    parts.frames = globalThis.__impeccableSelect.frames(root);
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

  const PRESSABLE = 'a[href], button, [role="button"], [role="link"], input:is([type="button"], [type="submit"], [type="reset"], [type="image"])';
  const PICTURE = 'figure, picture, img, svg, video, canvas';
  const INLINE = /^(a|abbr|b|bdi|br|cite|code|em|i|kbd|mark|q|s|small|span|strong|sub|sup|time|u|wbr)$/;
  const up = (el) => el.parentElement ?? el.getRootNode().host ?? null;
  /** `closest`, out of open shadow roots too. */
  const around = (el, selector) => { for (let node = el; node; node = node.getRootNode().host) { const found = node.closest(selector); if (found) return found; } return null; };
  const ours = (el) => el === host || /^impeccable-/.test(el.localName);

  /** What a press on `target` is about: the link or button around it; else, for Squint, the picture it is part of, or the block its words are in. */
  function component(target) {
    if (!(target instanceof Element) || ours(target)) return null;
    const press = around(target, PRESSABLE);
    if (press || view === 'notan') return press;
    let el = target.closest('figure') ?? target.closest('picture') ?? target;
    while (el instanceof SVGElement && el.parentElement && !(el.localName === 'svg' && !(el.parentElement instanceof SVGElement))) el = el.parentElement;
    while (el && INLINE.test(el.localName) && ['inline', 'contents'].includes(getComputedStyle(el).display)) el = up(el);
    return !el || el === document.body || el === document.documentElement ? null : el;
  }

  const seeThrough = (color) => color === 'transparent' || /[,/]\s*0\)$/.test(color);
  /** A solid color in hex, one in another notation as the page has it; null for one that is partly see-through. */
  function solid(color) {
    const rgb = /^rgb\((\d+), (\d+), (\d+)\)$/.exec(color);
    if (rgb) return `#${rgb.slice(1).map((n) => Number(n).toString(16).padStart(2, '0')).join('')}`;
    return /^rgba|\//.test(color) ? null : color;
  }
  /** What is behind an element's text, when that is one solid color and no picture. */
  function ground(el) {
    for (let node = el; node; node = up(node)) {
      const css = getComputedStyle(node);
      if (css.backgroundImage !== 'none') return null;
      if (!seeThrough(css.backgroundColor)) return solid(css.backgroundColor);
    }
    return '#ffffff';
  }
  /** As Live names an element to an agent (account/live/capture.js), through each open shadow root it is in. */
  function selectorFor(el) {
    const root = el.getRootNode();
    const unique = (s) => { try { return root.querySelectorAll(s).length === 1; } catch { return false; } };
    const parts = [];
    for (let node = el; node && node !== document.documentElement; node = node.parentElement) {
      if (node.id && typeof node.id === 'string' && unique(`#${CSS.escape(node.id)}`)) { parts.unshift(`#${CSS.escape(node.id)}`); break; }
      let part = node.localName;
      const cls = [...node.classList].filter((c) => /^[a-zA-Z][\w-]*$/.test(c) && !/\d{3,}|^css-|^sc-|^impeccable-/.test(c)).slice(0, 2);
      if (cls.length) part += `.${cls.map(CSS.escape).join('.')}`;
      const beside = [...(node.parentNode?.children ?? [])];
      if (beside.filter((c) => c.matches(part)).length > 1) part += `:nth-of-type(${beside.filter((c) => c.localName === node.localName).indexOf(node) + 1})`;
      parts.unshift(part);
      if (unique(parts.join(' > '))) break;
    }
    return `${root.host ? `${selectorFor(root.host)} >>> ` : ''}${parts.join(' > ')}`;
  }

  /** What an element is, by its tag and the words seen in it, never what was typed into it. */
  function nameOf(el) {
    const tag = el.localName;
    const button = tag === 'button' || el.getAttribute('role') === 'button' || (tag === 'input' && el.matches(PRESSABLE));
    const kind = button || (tag === 'a' && !seeThrough(getComputedStyle(el).backgroundColor)) ? 'Button'
      : tag === 'a' || el.getAttribute('role') === 'link' ? 'Link'
        : /^h[1-6]$/.test(tag) || el.getAttribute('role') === 'heading' ? 'Heading'
          : el.matches(PICTURE) ? 'Picture'
            : /^(input|select|textarea)$/.test(tag) || el.isContentEditable ? 'Field'
              : tag === 'p' || [...el.childNodes].some((node) => node.nodeType === 3 && node.data.trim()) ? 'Text' : 'Section';
    const words = kind === 'Field' || kind === 'Picture' ? '' : tag === 'input' ? (el.type === 'image' ? '' : el.value) : (kind === 'Section' ? el.querySelector('h1, h2, h3, h4, h5, h6') : el)?.innerText;
    return { kind, text: (words ?? '').replace(/\s+/g, ' ').trim().slice(0, 300) };
  }
  function describe(el) {
    const { kind, text } = nameOf(el);
    const css = getComputedStyle(el);
    const r = el.getBoundingClientRect();
    const size = `${Math.round(r.width)} × ${Math.round(r.height)}px`;
    const ink = solid(css.color);
    const back = ground(el);
    return { kind, text, selector: selectorFor(el),
      now: text && kind !== 'Section' ? `${size}, ${Math.round(parseFloat(css.fontSize))}px text, weight ${css.fontWeight}${ink ? `, ${ink}${back ? ` on ${back}` : ''}` : ''}` : size };
  }

  const boxOf = (el) => (el?.isConnected ? el.getBoundingClientRect() : null);
  function tagOf(el) {
    if (!el?.isConnected) return '';
    const { kind, text } = nameOf(el);
    return text ? `${kind}: ${text}` : kind;
  }
  function place() {
    if (!parts) return;
    const pick = view && picks[view];
    const over = view && hover !== pick ? hover : null;
    parts.frames.select(boxOf(pick), tagOf(pick));
    parts.frames.point(boxOf(over), tagOf(over));
  }
  function under() {
    let el = at && document.elementFromPoint(...at);
    while (el?.shadowRoot) { const inner = el.shadowRoot.elementFromPoint(...at); if (!inner || inner === el) break; el = inner; }
    hover = el && view ? component(el) : null;
    place();
  }

  // An app's own route (#/pricing) is another page; a section of this one (#pricing), or its filters, is not.
  const pageNow = () => `${location.origin}${location.pathname}${/^#[/!]/.test(location.hash) ? location.hash : ''}`;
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

  // Only the person's own input acts: an event the page made up is its own.
  function onMove(e) {
    if (!e.isTrusted || !view) return;
    at = [e.clientX, e.clientY];
    const el = component(e.composedPath()[0]);
    if (el !== hover) { hover = el; place(); }
  }
  function onOut(e) {
    if (e.relatedTarget) return;
    at = hover = null;
    place();
  }
  function onPress(e) {
    const target = e.composedPath()[0];
    if (!e.isTrusted || !view || (target instanceof Element && ours(target))) return;
    // A finger's touch scrolls the page unless it is prevented: the page only doesn't hear it.
    if (!e.type.startsWith('touch')) e.preventDefault();
    e.stopImmediatePropagation();
    const el = e.type === 'click' ? component(target) : null;
    if (!el) return;
    globalThis.focus(); // the press that would have was stopped, and Esc is heard where the focus is
    page = pageNow();
    picks[view] = el;
    held?.postMessage({ look: view, pick: describe(el) });
    place();
  }
  function onKey(e) {
    if (!e.isTrusted || e.key !== 'Escape' || !view || !picks[view]) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    drop(view);
    place();
  }
  const LISTENERS = [['pointermove', onMove], ['pointerout', onOut], ['keydown', onKey], ['scroll', under], ['resize', place],
    ...['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'click', 'auxclick', 'dblclick', 'dragstart', 'touchstart', 'touchend'].map((type) => [type, onPress])];

  /** On while a look is. `check` runs until the panel lets go: a pick kept with no look on can go too. */
  function pick(on) {
    for (const [type, listener] of LISTENERS) {
      removeEventListener(type, listener, true);
      if (on) addEventListener(type, listener, { capture: true, passive: /^(touch|scroll|pointermove)/.test(type) });
    }
    if (!on) at = hover = null;
    if (parts) {
      parts.cursor.textContent = !on ? '' : view === 'squint' ? '* { cursor: crosshair !important; }'
        : `* { cursor: default !important; } :is(${PRESSABLE}), :is(${PRESSABLE}) * { cursor: crosshair !important; }`;
    }
  }

  function look({ view: next, tones, clear: cleared }) {
    if (cleared) { picks[cleared] = null; place(); return; }
    mount();
    page ||= pageNow();
    const was = view;
    view = next;
    if (was !== next) pick(!!next);
    watch ??= setInterval(check, 250);
    // What the pointer is on may be nothing to this look (Notan takes links and buttons alone).
    if (next) under(); else place();
    if (tones) {
      const table = Array.from({ length: 256 }, (_, v) => (v < tones[0] ? 0 : v < tones[1] ? 0.502 : 1)).join(' ');
      for (const part of parts.tones) part.setAttribute('tableValues', table);
    }
    // A frame first, so a host just added fades in.
    requestAnimationFrame(() => { for (const kind of ['squint', 'notan']) parts?.[kind].classList.toggle('on', kind === view); });
  }

  function clear() {
    removeEventListener('resize', size);
    view = null;
    pick(false);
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
