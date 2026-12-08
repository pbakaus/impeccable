// How every check shows one thing on the page: four gold corners and a dark tag while it is pointed at, a solid gold
// outline and a gold tag once it is selected. The gold has a dark edge on both sides, so it holds on any page, on Focus
// check's gray and on a colorful layer. Journeys and the signed-in checks have their own.
//
// `frames(root)` puts the two frames in a shadow root a check already has (focus-overlay.js), which places them itself.
// `layer()` is for a check with none: a host of its own, over everything else, on the page only while a frame shows, whose
// frames follow what they are around. A target is `{ el, name, rect() }`; `rect` answers null when there is nothing to frame.
// `picker` is how Focus check and Heat map let the person pick on the page, and `describe` what they picked, for the panel.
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
    .set span { background:oklch(84% .19 80.46); color:oklch(14% .018 95); box-shadow:0 0 0 1px #000; }
  `;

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
    const over = mark('over');
    const set = mark('set');
    root.append(Object.assign(document.createElement('style'), { textContent: STYLE }), over, set);
    return { point: (r, name) => put(over, r, name), select: (r, name) => put(set, r, name) };
  }

  /** `show({ pointed, selected })`: those two targets and nothing else. What is selected is never framed as pointed at too. */
  function layer() {
    let host = null;
    let marks = null;
    let watch = null;
    let pointed = null;
    let selected = null;

    const boxOf = (target) => (target?.el.isConnected ? target.rect() : null);
    function place() {
      marks?.select(boxOf(selected), selected?.name);
      marks?.point(pointed?.el === selected?.el ? null : boxOf(pointed), pointed?.name);
    }
    function clear() {
      removeEventListener('scroll', place, true);
      removeEventListener('resize', place);
      clearInterval(watch);
      host?.remove();
      host = marks = watch = null;
    }
    function show(next) {
      ({ pointed = null, selected = null } = next);
      if (!pointed && !selected) { clear(); return; }
      if (!host?.isConnected) {
        clear();
        host = document.createElement('impeccable-select');
        // The class keeps the host out of a scan's capture (content-script.js `OWN`).
        host.className = 'impeccable-select';
        host.style.cssText = 'all:initial;position:fixed;inset:0;z-index:2147483647;pointer-events:none;overflow:hidden';
        marks = frames(host.attachShadow({ mode: 'closed' }));
        document.documentElement.append(host);
        addEventListener('scroll', place, { capture: true, passive: true });
        addEventListener('resize', place);
        // What moves by itself has its frame moved.
        watch = setInterval(place, 250);
      }
      place();
    }
    return { show };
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

  globalThis.__impeccableSelect = { frames, layer, picker, describe, tagOf, pageNow };
})();
