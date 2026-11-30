// Live (REN-2536): draws one variant in place of the picked element, and puts the element back. Model output reaches the
// page only through ImpeccableLive.sanitize: markup and CSS scoped under the variant's wrapper, with url()s limited to
// the element's own. The original stays in the page, hidden, so restoring is showing it again.
// A classic script for the content world; adds `render` to globalThis.ImpeccableLive.
(() => {
  let shown = null; // { el, wrapper, style }
  let hideStyle = null;

  // Removes the variant on show and puts its element back, so showing on another element never strands the first.
  function clear() {
    if (!shown) return;
    shown.wrapper.remove();
    shown.style.remove();
    shown.el.removeAttribute('data-live-hidden');
    shown = null;
  }

  function restore() {
    clear();
    hideStyle?.remove();
    hideStyle = null;
  }

  // A variant is a preview: its links and forms go nowhere.
  const inert = (e) => {
    if (e.type === 'submit' || e.target.closest?.('a')) e.preventDefault();
  };

  // The copy repeats the element's ids, and `#id` resolves to the first in the document: the hidden original, whose
  // gradients and masks then paint nothing. An id something in the copy refers to gets the variant's suffix, and the
  // references follow, in attributes and in the variant's CSS. Other ids stay, so page CSS like #hero-title still applies.
  const LISTS = ['for', 'aria-labelledby', 'aria-describedby', 'aria-controls'];
  const URL_REF = /url\(\s*(["']?)#([^"')\s]+)\1\s*\)/g;
  function isolateIds(root, id, css) {
    const wanted = new Set([...css.matchAll(URL_REF)].map((m) => m[2]));
    const all = [...root.querySelectorAll('*')];
    for (const n of all) {
      for (const attr of n.attributes) {
        if ((attr.name === 'href' || attr.name === 'xlink:href') && attr.value.startsWith('#')) wanted.add(attr.value.slice(1));
        else if (LISTS.includes(attr.name)) for (const v of attr.value.split(/\s+/)) wanted.add(v);
        else for (const m of attr.value.matchAll(URL_REF)) wanted.add(m[2]);
      }
    }
    const own = new Map(all.filter((n) => n.id && wanted.has(n.id)).map((n) => [n.id, `${n.id}--${id}`]));
    if (!own.size) return css;
    const swap = (v) => own.get(v) ?? v;
    const swapUrls = (text) => text.replace(URL_REF, (_, q, ref) => `url(${q}#${swap(ref)}${q})`);
    for (const n of all) {
      for (const attr of [...n.attributes]) {
        if (attr.name === 'id') n.id = swap(n.id);
        else if (attr.name === 'href' || attr.name === 'xlink:href') {
          if (attr.value.startsWith('#')) attr.value = `#${swap(attr.value.slice(1))}`;
        } else if (LISTS.includes(attr.name)) attr.value = attr.value.split(/\s+/).map(swap).join(' ');
        else if (attr.value.includes('url(')) attr.value = swapUrls(attr.value);
      }
    }
    return swapUrls(css);
  }

  /**
   * Shows `variant` ({ html, css }) in place of `el` under the wrapper id `id`, allowing only `urls`, the url()s the
   * element already uses (ImpeccableLive.capture's `urls` for this pick). Returns the wrapper.
   */
  function show(el, variant, id, urls) {
    const { sanitize } = globalThis.ImpeccableLive;
    const safeId = String(id).replace(/[^\w-]/g, '');
    const wrapper = document.createElement('div');
    wrapper.setAttribute('data-live-variant', safeId);
    wrapper.setAttribute('style', 'display:contents');
    wrapper.append(sanitize.html(variant.html, document, urls));
    const style = document.createElement('style');
    style.setAttribute('data-live-variant-style', safeId);
    style.textContent = isolateIds(wrapper, safeId, sanitize.css(variant.css, safeId, urls));
    wrapper.addEventListener('click', inert, true);
    wrapper.addEventListener('submit', inert, true);
    clear();
    if (!hideStyle) {
      hideStyle = document.createElement('style');
      hideStyle.setAttribute('data-live-hide', '');
      hideStyle.textContent = '[data-live-hidden] { display: none !important; }';
      document.head.append(hideStyle);
    }
    document.head.append(style);
    el.setAttribute('data-live-hidden', '');
    el.after(wrapper);
    shown = { el, wrapper, style };
    return wrapper;
  }

  (globalThis.ImpeccableLive ??= {}).render = { show, restore };
})();
