// Live (REN-2536): draws one variant in place of the picked element, and puts the element back. Model output reaches the
// page only through ImpeccableLive.sanitize: markup and CSS scoped under the variant's wrapper, with url()s limited to
// the element's own. The original stays in the page, hidden, so restoring is showing it again.
// A classic script for the content world; adds `render` to globalThis.ImpeccableLive.
(() => {
  let shown = null; // { el, wrapper, style, display: [value, priority] }

  // The original is hidden by its own inline declaration, so even a page's `display: grid !important` loses; the exact
  // value and priority it had come back on restore.
  function hide(el) {
    const display = [el.style.getPropertyValue('display'), el.style.getPropertyPriority('display')];
    el.style.setProperty('display', 'none', 'important');
    return display;
  }

  // Removes the variant on show and puts its element back, so showing on another element never strands the first.
  function clear() {
    if (!shown) return;
    shown.wrapper.remove();
    shown.style.remove();
    const [value, priority] = shown.display;
    if (value) shown.el.style.setProperty('display', value, priority);
    else shown.el.style.removeProperty('display');
    if (!shown.el.getAttribute('style')) shown.el.removeAttribute('style');
    document.removeEventListener('submit', guard, true);
    shown = null;
  }

  const restore = clear;

  // A variant is a preview: its links go nowhere, and no form it sits in is sent, by a click or Enter in a field. The
  // guard listens on the document in the capture phase, so it runs before the page's own submit handlers (React's
  // delegated one too) and stops them as well as the browser's default.
  const inert = (e) => {
    if (e.target.closest?.('a')) e.preventDefault();
  };
  const guard = (e) => {
    if (shown && (e.target.contains?.(shown.wrapper) || shown.wrapper.contains(e.submitter ?? null))) {
      e.preventDefault();
      e.stopImmediatePropagation();
    }
  };

  // The copy repeats the element's ids, and `#id` resolves to the first in the document: the hidden original, whose
  // gradients and masks then paint nothing. An id something in the copy refers to gets the variant's suffix, and the
  // references follow, in attributes and in the variant's CSS. Other ids stay, so page CSS like #hero-title still applies.
  const LISTS = ['for', 'list', 'headers', 'aria-labelledby', 'aria-describedby', 'aria-controls', 'aria-owns', 'aria-activedescendant'];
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
    // A copied radio or field keeps its name otherwise, joining the original's group: checking it would uncheck the
    // person's real choice.
    for (const n of all) if (n.hasAttribute('name') && /^(input|select|textarea|button)$/.test(n.localName)) n.setAttribute('name', `${n.getAttribute('name')}--${id}`);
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
    // Paint containment keeps everything the variant draws inside its own box: an absolutely positioned layer can't
    // cover the rest of the page. It comes after the variant's CSS and wins over it.
    const contain = `\n[data-live-variant="${safeId}"] > .v-root { contain: paint !important; }`;
    style.textContent = isolateIds(wrapper, safeId, sanitize.css(variant.css, safeId, urls)) + contain;
    wrapper.addEventListener('click', inert, true);
    clear();
    document.head.append(style);
    const display = hide(el);
    el.after(wrapper);
    shown = { el, wrapper, style, display };
    document.addEventListener('submit', guard, true);
    return wrapper;
  }

  (globalThis.ImpeccableLive ??= {}).render = { show, restore };
})();
