// Live (REN-2536): draws one variant in place of the picked element, and puts the element back. Model output reaches the
// page only through ImpeccableLive.sanitize: markup and CSS scoped under the variant's wrapper, with url()s limited to
// the element's own. The original stays in the page, hidden, so restoring is showing it again.
// A classic script for the content world; adds `render` to globalThis.ImpeccableLive.
(() => {
  let shown = null; // { el, wrapper, style, display: [value, priority], ids: [[node, id]] }

  // The original is hidden by its own inline declaration, so even a page's `display: grid !important` loses; the exact
  // value and priority it had come back on restore.
  function hide(el) {
    const display = [el.style.getPropertyValue('display'), el.style.getPropertyPriority('display')];
    el.style.setProperty('display', 'none', 'important');
    return display;
  }

  // The copy repeats the element's ids, and `#id` resolves to the first in the document: the hidden original. While a
  // variant shows, each original id the copy also has steps aside, so the copy's SVG references, the page's CSS by id
  // and the variant's own CSS all reach the copy. An id the variant dropped stays, so a page icon using a sprite symbol
  // that lives in the element keeps drawing. They come back exactly on restore.
  // An id something outside the element points at (a field's `form`, a label's `for`) stays on the original, so the
  // page's own fields and labels keep their real form and control. The copy's twin of it takes a fresh name instead,
  // and the copy's references (and the variant's url(#…)) follow, so a preview label never reaches a real checkbox.
  function stepAside(el, copy, style, suffix) {
    const outside = (id) => [...document.querySelectorAll(['form', ...REFS].map((a) => `[${a}~="${CSS.escape(id)}"]`).join(','))]
      .some((r) => !el.contains(r));
    const moved = [];
    for (const n of [el, ...el.querySelectorAll('[id]')]) {
      const id = n.getAttribute('id');
      if (!id || !copy.querySelector(`[id="${CSS.escape(id)}"]`)) continue;
      if (outside(id)) rename(copy, style, id, `${id}--${suffix}`);
      else {
        n.setAttribute('id', `${id}--live-original`);
        moved.push([n, id]);
      }
    }
    return moved;
  }
  function rename(copy, style, from, to) {
    const urls = (text) => text.replaceAll(`url(#${from})`, `url(#${to})`).replaceAll(`url("#${from}")`, `url("#${to}")`);
    for (const n of copy.querySelectorAll('*')) {
      for (const attr of [...n.attributes]) {
        if (attr.name === 'id' && attr.value === from) attr.value = to;
        else if (attr.localName === 'href' && attr.value === `#${from}`) attr.value = `#${to}`;
        else if (REFS.includes(attr.name)) attr.value = attr.value.split(/\s+/).map((v) => (v === from ? to : v)).join(' ');
        else if (attr.value.includes(`#${from}`)) attr.value = urls(attr.value);
      }
    }
    style.textContent = urls(style.textContent);
  }

  // Removes the variant on show and puts its element back, so showing on another element never strands the first.
  function clear() {
    if (!shown) return;
    shown.wrapper.remove();
    shown.style.remove();
    for (const [n, id] of shown.ids) n.setAttribute('id', id);
    if (shown.display) {
      const [value, priority] = shown.display;
      if (value) shown.el.style.setProperty('display', value, priority);
      else shown.el.style.removeProperty('display');
      if (!shown.el.getAttribute('style')) shown.el.removeAttribute('style');
    }
    shown = null;
  }

  const restore = clear;

  // A variant is a preview: the page never hears about it. Its clicks, keys and edits stop at the window, before any
  // page handler (a delegated `[data-delete]` click, say), while fields still type and check natively. Its links go
  // nowhere, and no form is sent, whether the form is in the copy or around it.
  const EVENTS = ['click', 'auxclick', 'dblclick', 'contextmenu', 'pointerdown', 'pointerup', 'mousedown', 'mouseup',
    'touchstart', 'touchend', 'keydown', 'keyup', 'keypress', 'beforeinput', 'input', 'change', 'focusin', 'focusout', 'submit'];
  const fence = (e) => {
    if (!shown) return;
    const inside = e.target instanceof Node && shown.wrapper.contains(e.target);
    const sends = e.type === 'submit' && (e.target.contains?.(shown.wrapper) || shown.wrapper.contains(e.submitter ?? null));
    if (!inside && !sends) return;
    if (e.type === 'submit' || (e.type === 'click' && e.target.closest?.('a'))) e.preventDefault();
    e.stopImmediatePropagation();
  };
  // On a loopback app, fence.js registered at document_start, before any page listener. Registered here too, as this
  // script loads, so it runs before window capture listeners a page adds later, also where document.open() has erased
  // fence.js's listeners.
  globalThis.ImpeccableLive?.fence?.use(fence);
  for (const type of EVENTS) window.addEventListener(type, fence, true);

  // A copied field keeps its name otherwise, joining the original's group: checking a radio would uncheck the person's
  // real choice. A reference to an element outside the copy (a label's `for`, a popover target) would reach a real
  // control on the page, so only references the copy can answer survive.
  const REFS = ['for', 'list', 'headers', 'popovertarget', 'commandfor', 'anchor', 'aria-labelledby', 'aria-describedby',
    'aria-controls', 'aria-owns', 'aria-activedescendant', 'aria-details', 'aria-errormessage', 'aria-flowto'];
  function localize(root, id) {
    const all = [...root.querySelectorAll('*')];
    const ids = new Set(all.map((n) => n.id).filter(Boolean));
    for (const n of all) {
      if (n.hasAttribute('name') && /^(input|select|textarea|button)$/.test(n.localName)) n.setAttribute('name', `${n.getAttribute('name')}--${id}`);
      for (const attr of REFS) {
        if (!n.hasAttribute(attr)) continue;
        const kept = n.getAttribute(attr).split(/\s+/).filter((v) => ids.has(v));
        if (kept.length) n.setAttribute(attr, kept.join(' '));
        else n.removeAttribute(attr);
      }
    }
  }

  /**
   * Shows `variant` ({ html, css }) in place of `el` under the wrapper id `id`, allowing only `urls`, the url()s the
   * element already uses (ImpeccableLive.capture's `urls` for this pick). With `place` (before, after, inside), the
   * variant is a new element there instead, and `el` stays as it is. Returns the wrapper.
   */
  function show(el, variant, id, urls, place) {
    const { sanitize } = globalThis.ImpeccableLive;
    const safeId = String(id).replace(/[^\w-]/g, '');
    const wrapper = document.createElement('div');
    wrapper.setAttribute('data-live-variant', safeId);
    wrapper.setAttribute('style', 'display:contents');
    wrapper.append(sanitize.html(variant.html, document, urls));
    localize(wrapper, safeId);
    const style = document.createElement('style');
    style.setAttribute('data-live-variant-style', safeId);
    const { text, dropped } = sanitize.scoped(variant.css, safeId, urls);
    style.textContent = text;
    // How many of its rules didn't make it, kept on the version for the pill to report (never shown as whole).
    variant.dropped = dropped;
    clear();
    document.head.append(style);
    const display = place ? null : hide(el);
    const ids = place ? [] : stepAside(el, wrapper, style, safeId);
    if (place === 'before') el.before(wrapper);
    else if (place === 'inside') el.append(wrapper);
    else el.after(wrapper);
    // Paint containment keeps everything the variant draws inside its one root box: no layer can cover the page. Set
    // inline and important, so neither the variant's markup nor its CSS can undo it, and the root always has a box.
    const root = wrapper.querySelector(':scope > .v-root');
    root.style.setProperty('contain', 'paint', 'important');
    if (getComputedStyle(root).display === 'contents') root.style.setProperty('display', 'block', 'important');
    shown = { el, wrapper, style, display, ids };
    return wrapper;
  }

  const OVERFLOW_TOLERANCE_PX = 24;

  /** Measures the rendered variant root for deterministic broken-variant geometry checks. */
  function measure(wrapper, { originalOverflowX = 0, matchedEdits, hasCssChange } = {}) {
    const root = wrapper?.querySelector?.(':scope > .v-root');
    if (!root) return { width: 0, height: 0, clientWidth: 0, scrollWidth: 0, hidden: true };
    const cs = getComputedStyle(root);
    const rect = root.getBoundingClientRect();
    const animating = (cs.animationName && cs.animationName !== 'none' && parseFloat(cs.animationDuration) > 0)
      || (typeof root.getAnimations === 'function' && root.getAnimations().some((a) => a.playState === 'running'));
    const hidden = cs.display === 'none' || cs.visibility === 'hidden' || (Number(cs.opacity) === 0 && !animating);
    const scrollableX = /^(?:auto|scroll)$/.test(cs.overflowX);
    return {
      width: Math.round(rect.width),
      height: Math.round(rect.height),
      clientWidth: root.clientWidth,
      scrollWidth: root.scrollWidth,
      scrollableX,
      originalOverflowX: Math.max(0, Math.round(originalOverflowX)),
      hidden,
      ...(matchedEdits !== undefined ? { matchedEdits } : {}),
      ...(hasCssChange !== undefined ? { hasCssChange } : {}),
    };
  }

  /**
   * Deterministic 0 ms geometry check for a rendered Live variant.
   * Returns null when healthy, or the failure reason (`hidden`, `collapsed`, `horizontal-overflow`, `no-op`).
   */
  function checkGeometry(metrics) {
    if (!metrics || metrics.hidden) return 'hidden';
    if (!(metrics.width > 0) || !(metrics.height > 0)) return 'collapsed';
    if (!metrics.scrollableX && metrics.clientWidth > 0) {
      const baseline = Math.max(0, metrics.originalOverflowX ?? 0);
      if (metrics.scrollWidth - metrics.clientWidth > baseline + OVERFLOW_TOLERANCE_PX) return 'horizontal-overflow';
    }
    if (metrics.matchedEdits === 0 && metrics.hasCssChange === false) return 'no-op';
    return null;
  }

  (globalThis.ImpeccableLive ??= {}).render = { show, restore, measure, checkGeometry };
})();
