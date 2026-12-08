// How the person picks something on the page themselves (Focus check, Heat map): four gold corners and a dark tag on what
// is pointed at, a solid gold outline and a gold tag on what was picked. The gold has a dark edge on both sides, so it
// holds on any page, on Focus check's gray and on Heat map's colors. What a check found has its own marks, not these.
//
// `frames(root)` puts the two frames in the check's own shadow root, and the check places them. `picker` hears the pointer
// and the clicks, and `describe` says what was picked, for the panel. On a dark website the pointing tag is a light one; Align check's marks go by the same (`tone`).
//
// The frames never take a click. A classic script for the content world; sets globalThis.__impeccableSelect.
(() => {
  if (globalThis.__impeccableSelect) return;
  const STYLE = `
    section { position:absolute; left:0; top:0; box-sizing:border-box; pointer-events:none; }
    section[hidden] { display:none; }
    i { position:absolute; box-sizing:border-box; width:18px; height:18px; border:0 solid oklch(84% .19 80.46); filter:drop-shadow(0 0 1px #000) drop-shadow(0 0 1px #000); }
    i:nth-of-type(1) { left:0; top:0; border-width:4px 0 0 4px; } i:nth-of-type(2) { right:0; top:0; border-width:4px 4px 0 0; }
    i:nth-of-type(3) { left:0; bottom:0; border-width:0 0 4px 4px; } i:nth-of-type(4) { right:0; bottom:0; border-width:0 4px 4px 0; }
    .set { border:3px solid oklch(84% .19 80.46); border-radius:5px; box-shadow:0 0 0 1.5px #000, inset 0 0 0 1.5px #000; }
    .set i { display:none; }
    span { position:absolute; left:0; bottom:calc(100% + 5px); box-sizing:border-box; max-width:260px; height:24px; padding:0 8px; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; border-radius:5px; background:#171614; color:#fff; font:500 12.5px/24px system-ui, sans-serif; }
    .low span { bottom:auto; top:calc(100% + 5px); }
    .low.tall span { top:8px; margin-left:8px; }
    .dark span { background:#fff; color:#000; box-shadow:0 0 0 1px #000; }
    .set span { background:oklch(84% .19 80.46); color:oklch(14% .018 95); box-shadow:0 0 0 1px #000; }
  `;

  /* ---------------------------------- a dark website ---------------------------------- */

  const DARK_UNDER = 0.18; // as bright as this, black and white words read equally well on it
  const ink = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  /** `color`, in any notation, laid over the solid color `under`: what is seen, as `rgb()`. */
  function over(color, under) {
    ink.clearRect(0, 0, 1, 1);
    for (const layer of [under, color]) { ink.fillStyle = layer; ink.fillRect(0, 0, 1, 1); }
    return `rgb(${[...ink.getImageData(0, 0, 1, 1).data.slice(0, 3)].join(' ')})`;
  }
  function bright(rgb) {
    const [r, g, b] = rgb.match(/\d+/g).map((v) => ((v / 255 + 0.055) / 1.055) ** 2.4);
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  }
  /** An element's own background over `under`. A gradient counts as its middle color; a picture, by whether the words on it are light. */
  function painted(css, under) {
    const base = over(css.backgroundColor, under);
    const image = css.backgroundImage;
    if (!image || image === 'none' || css.backgroundClip === 'text') return base;
    if (image.includes('gradient(')) {
      const colors = image.match(/(?:rgba?|hsla?|oklch|oklab|lch|lab|color)\([^()]*\)/g);
      return colors ? over(colors[colors.length >> 1], base) : base;
    }
    return seeThrough(css.backgroundColor) ? (bright(over(css.color, base)) > 0.4 ? 'rgb(0 0 0)' : 'rgb(255 255 255)') : base;
  }
  /** What is laid out in an element: through `display: contents`, slots and open shadow roots, without our own. */
  function inside(el) {
    const kids = el.localName === 'slot' && el.assignedElements().length ? el.assignedElements() : [...(el.shadowRoot ?? el).children];
    return kids.flatMap((kid) => {
      if (ours(kid) || /(^|\s)impeccable-/.test(kid.getAttribute('class') ?? '')) return [];
      const { width, height } = kid.getBoundingClientRect();
      const area = width * height;
      if (area && area < innerWidth * innerHeight * 0.02) return []; // too small to count, on a page of thousands
      const css = getComputedStyle(kid);
      if (css.display === 'contents') return inside(kid);
      if (css.display === 'none' || css.visibility === 'hidden' || css.opacity < 0.5) return [];
      return [{ kid, css, area }];
    });
  }
  /**
   * How much of `el`, 0 to 1, is dark, by how big its parts are and never by where they are: the same wherever the page is
   * scrolled to. `part`: how much of the website `el` is; what is under a twentieth of it counts as what it is on.
   */
  function darkIn(el, css, area, color, part) {
    let on = painted(css, color);
    const whole = Math.max(1, el === document.body ? Math.max(area, innerWidth * innerHeight) : /auto|scroll/.test(css.overflowY) ? Math.max(area, el.scrollWidth * el.scrollHeight) : area);
    const kids = [];
    for (const one of inside(el)) {
      const loose = one.css.position === 'fixed' || one.css.position === 'absolute';
      const room = one.css.position === 'fixed' ? innerWidth * innerHeight : whole;
      // A backdrop laid behind everything, or a whole app pinned to the window.
      if (loose && one.area >= room * 0.9 && !seeThrough(one.css.backgroundColor)) on = painted(one.css, on);
      if (one.css.position !== 'fixed' || one.area >= room * 0.9) kids.push({ ...one, share: Math.min(1, one.area / room) });
    }
    const big = kids.filter(({ share }) => share * part >= 0.05);
    const taken = Math.max(1, big.reduce((sum, { share }) => sum + share, 0));
    let dark = 0;
    let left = 1;
    for (const { kid, css: its, area: size, share } of big) {
      dark += share / taken * darkIn(kid, its, size, on, part * share / taken);
      left -= share / taken;
    }
    return dark + Math.max(0, left) * (bright(on) < DARK_UNDER ? 1 : 0);
  }
  /** The browser's own background for the page: white, or dark where the page asks for its dark scheme. */
  function bareOf(plain) {
    plain.style.colorScheme = getComputedStyle(document.documentElement).colorScheme;
    return over(getComputedStyle(plain).color, '#fff');
  }
  /** What is seen behind `el`: its color, whether that is dark, and whether there is a picture or a pattern in it. */
  function behind(el, plain) {
    const layers = [];
    let busy = false;
    for (let node = el && up(el); node; node = up(node)) {
      const css = getComputedStyle(node);
      layers.unshift(css);
      busy ||= css.backgroundImage !== 'none' && css.backgroundClip !== 'text';
      if (!seeThrough(css.backgroundColor) && solid(css.backgroundColor)) break;
    }
    const color = layers.reduce((under, css) => painted(css, under), bareOf(plain));
    return { rgb: color.match(/\d+/g).map(Number), dark: bright(color) < DARK_UNDER, busy };
  }
  let dark = null;
  let darkAt = 0;
  /**
   * Whether the website as a whole is dark: most of its area, by the page's own backgrounds, so nothing of ours laid over
   * it and no setting of the person's counts. Looked at again twice a second, for a page that switches its theme; one
   * that is about half and half stays as it was. `plain`: an element of ours whose color is `Canvas`.
   */
  function siteIsDark(plain) {
    if (dark !== null && performance.now() - darkAt < 500) return dark;
    darkAt = performance.now();
    const { body, documentElement: html } = document;
    if (!body) return false;
    const bare = bareOf(plain);
    const css = getComputedStyle(body);
    const { width, height } = body.getBoundingClientRect();
    const share = darkIn(body, css, width * height, painted(getComputedStyle(html), bare), 1);
    dark = share > (dark === null ? 0.5 : dark ? 0.4 : 0.6);
    return dark;
  }

  /** For a check that draws in `root`: whether the website is dark, and what is behind an element of it. */
  function tone(root) {
    const plain = document.createElement('b');
    plain.style.color = 'Canvas';
    root.append(plain);
    return { dark: () => siteIsDark(plain), behind: (el) => behind(el, plain) };
  }

  /* ---------------------------------- the frames ---------------------------------- */

  /** A frame around `r`, a box in the window (none: hidden), with `name` over it, held inside the window. */
  function put(mark, r, name) {
    mark.hidden = !r || (!r.width && !r.height);
    if (mark.hidden) return;
    const wide = document.documentElement.clientWidth;
    const x = Math.max(3, r.left - 6);
    const y = Math.max(r.top - 6, r.top < 9 && r.bottom > 40 ? 3 : r.top - 6);
    const w = Math.max(0, Math.min(r.right + 6, wide - 3) - x);
    const h = Math.max(0, r.bottom + 6 - y);
    mark.style.cssText = `width:${w}px;height:${h}px;transform:translate(${x}px,${y}px)`;
    mark.classList.toggle('low', y < 32);
    mark.classList.toggle('tall', y + h + 32 > innerHeight);
    const label = mark.lastChild;
    label.textContent = name;
    label.style.left = `${Math.min(0, wide - 4 - x - label.offsetWidth)}px`;
  }

  /** The two frames, in `root`: `point(box, name)` and `select(box, name)`, a null box for none. */
  function frames(root) {
    const mark = (cls) => {
      const made = Object.assign(document.createElement('section'), { className: cls, hidden: true });
      made.append(...['i', 'i', 'i', 'i', 'span'].map((tag) => document.createElement(tag)));
      return made;
    };
    const pointed = mark('over');
    const { dark: isDark } = tone(root);
    const set = mark('set');
    root.append(Object.assign(document.createElement('style'), { textContent: STYLE }), pointed, set);
    return { point(r, name) { if (r) pointed.classList.toggle('dark', isDark()); put(pointed, r, name); }, select: (r, name) => put(set, r, name) };
  }

  /* ---------------------------------- what is picked ---------------------------------- */

  const PRESSABLE = 'a[href], button, [role="button"], [role="link"], input:is([type="button"], [type="submit"], [type="reset"], [type="image"])';
  const PICTURE = 'figure, picture, img, svg, video, canvas';
  const INLINE = /^(a|abbr|b|bdi|br|cite|code|em|i|kbd|mark|q|s|small|span|strong|sub|sup|time|u|wbr)$/;
  const up = (el) => el.parentElement ?? el.getRootNode().host ?? null;
  /** `closest`, out of open shadow roots too. */
  const around = (el, selector) => { for (let node = el; node; node = node.getRootNode().host) { const found = node.closest(selector); if (found) return found; } return null; };
  const ours = (el) => /^impeccable-/.test(el.localName);

  /** What a press on `target` is about: the link or button around it; else, unless `pressOnly`, the picture it is part of, or the block its words are in. */
  function component(target, pressOnly) {
    if (!(target instanceof Element) || ours(target)) return null;
    const press = around(target, PRESSABLE);
    if (press || pressOnly) return press;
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
  /** An element's name in a frame's tag. */
  function tagOf(el) {
    if (!el?.isConnected) return '';
    const { kind, text } = nameOf(el);
    return text ? `${kind}: ${text}` : kind;
  }

  /**
   * Picking on the page, while `listen(true)`: a click picks what is under it instead of pressing it. The page never hears
   * the press (as Live's picking has it, account/live/pill.js `onPress`), and only the person's own input acts: an event
   * the page made up is its own. `onHover(el)`: what the pointer is over now, again as the page scrolls under it, or null.
   * `onPick(el)`; `onBack()` at Esc, answering whether it took something back. `pressOnly()`: links and buttons alone.
   * `cursor`: a style element in the page, for the pointer's look.
   */
  function picker({ cursor, pressOnly = () => false, onHover, onPick, onBack }) {
    let at = null; // where the pointer is, to know what comes under it as the page scrolls
    let over = null;
    function under() {
      let el = at && document.elementFromPoint(...at);
      while (el?.shadowRoot) { const inner = el.shadowRoot.elementFromPoint(...at); if (!inner || inner === el) break; el = inner; }
      over = el ? component(el, pressOnly()) : null;
      onHover(over);
    }
    function onMove(e) {
      if (!e.isTrusted) return;
      at = [e.clientX, e.clientY];
      const el = component(e.composedPath()[0], pressOnly());
      if (el !== over) { over = el; onHover(el); }
    }
    function onOut(e) {
      if (e.relatedTarget) return;
      at = over = null;
      onHover(null);
    }
    function onPress(e) {
      const target = e.composedPath()[0];
      if (!e.isTrusted || (target instanceof Element && ours(target))) return;
      // A finger's touch scrolls the page unless it is prevented: the page only doesn't hear it.
      if (!e.type.startsWith('touch')) e.preventDefault();
      e.stopImmediatePropagation();
      const el = e.type === 'click' ? component(target, pressOnly()) : null;
      if (!el) return;
      if (el !== over) { over = el; onHover(el); } // a tap has no move before it
      globalThis.focus(); // the press that would have was stopped, and Esc is heard where the focus is
      onPick(el);
    }
    function onKey(e) {
      if (!e.isTrusted || e.key !== 'Escape' || !onBack()) return;
      e.preventDefault();
      e.stopImmediatePropagation();
    }
    const LISTENERS = [['pointermove', onMove], ['pointerout', onOut], ['keydown', onKey], ['scroll', under], ['resize', under],
      ...['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'click', 'auxclick', 'dblclick', 'dragstart', 'touchstart', 'touchend'].map((type) => [type, onPress])];
    function listen(on) {
      for (const [type, listener] of LISTENERS) {
        removeEventListener(type, listener, true);
        if (on) addEventListener(type, listener, { capture: true, passive: /^(touch|scroll|pointermove)/.test(type) });
      }
      if (!on) at = over = null;
      cursor.textContent = !on ? '' : !pressOnly() ? '* { cursor: crosshair !important; }'
        : `* { cursor: default !important; } :is(${PRESSABLE}), :is(${PRESSABLE}) * { cursor: crosshair !important; }`;
    }
    return { listen, under };
  }

  // An app's own route (#/pricing) is another page; a section of this one (#pricing), or its filters, is not.
  const pageNow = () => `${location.origin}${location.pathname}${/^#[/!]/.test(location.hash) ? location.hash : ''}`;

  globalThis.__impeccableSelect = { frames, tone, picker, describe, tagOf, pageNow };
})();
