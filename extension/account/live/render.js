// Live (REN-2536): draws one variant in place of the picked element, and puts the element back. Model output reaches the
// page only through ImpeccableLive.sanitize: markup and CSS scoped under the variant's wrapper, with url()s limited to
// the element's own. The original stays in the page, hidden, so restoring is showing it again.
// A classic script for the content world; adds `render` to globalThis.ImpeccableLive.
(() => {
  let shown = null; // { wrapper, style }
  let hideStyle = null;

  function clear() {
    if (!shown) return;
    shown.wrapper.remove();
    shown.style.remove();
    shown = null;
  }

  function restore(el) {
    clear();
    el?.removeAttribute('data-live-hidden');
    hideStyle?.remove();
    hideStyle = null;
  }

  // A variant is a preview: its links and forms go nowhere.
  const inert = (e) => {
    if (e.type === 'submit' || e.target.closest?.('a')) e.preventDefault();
  };

  // The copy repeats the element's ids, and `#id` resolves to the first in the document: the hidden original, whose
  // gradients and masks then paint nothing. Each id in the copy gets the variant's suffix, and references to it follow.
  const REFS = ['href', 'xlink:href', 'for', 'aria-labelledby', 'aria-describedby', 'aria-controls'];
  function isolateIds(root, id) {
    const own = new Map([...root.querySelectorAll('[id]')].map((n) => [n.id, `${n.id}--${id}`]));
    if (!own.size) return;
    const swap = (v) => own.get(v) ?? v;
    for (const n of root.querySelectorAll('*')) {
      for (const attr of [...n.attributes]) {
        if (attr.name === 'id') n.id = swap(n.id);
        else if (attr.name === 'href' || attr.name === 'xlink:href') {
          if (attr.value.startsWith('#')) attr.value = `#${swap(attr.value.slice(1))}`;
        } else if (REFS.includes(attr.name)) attr.value = attr.value.split(/\s+/).map(swap).join(' ');
        else if (attr.value.includes('url(')) attr.value = attr.value.replace(/url\(\s*(["']?)#([^"')\s]+)\1\s*\)/g, (_, q, ref) => `url(${q}#${swap(ref)}${q})`);
      }
    }
  }

  /** Shows `variant` ({ html, css }) in place of `el`, under the wrapper id `id`; returns the wrapper. */
  function show(el, variant, id) {
    const { sanitize, capture } = globalThis.ImpeccableLive;
    const allow = capture.allowedUrls(el);
    const style = document.createElement('style');
    style.setAttribute('data-live-variant-style', id);
    style.textContent = sanitize.css(variant.css, id, allow);
    const wrapper = document.createElement('div');
    wrapper.setAttribute('data-live-variant', id);
    wrapper.setAttribute('style', 'display:contents');
    wrapper.append(sanitize.html(variant.html, document, allow));
    isolateIds(wrapper, String(id).replace(/[^\w-]/g, ''));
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
    shown = { wrapper, style };
    return wrapper;
  }

  (globalThis.ImpeccableLive ??= {}).render = { show, restore };
})();
