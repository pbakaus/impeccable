// Live (REN-2536): what the picked element is, as the person sees it: its markup with live form state, the CSS rules
// that match it and its descendants, and the url() values it already uses (the only ones a variant may reuse).
// A classic script for the content world; adds `capture` to globalThis.ImpeccableLive.
(() => {
  const DYNAMIC = /::?(?:before|after|first-line|first-letter|marker|placeholder|selection|backdrop|file-selector-button|-webkit-[\w-]+|-moz-[\w-]+)|:(?:hover|focus-visible|focus-within|focus|active|visited|link|any-link|target|checked|placeholder-shown)(?![\w-])/g;

  function selectorFor(el) {
    const unique = (s) => { try { return document.querySelectorAll(s).length === 1; } catch { return false; } };
    if (el.id && unique(`#${CSS.escape(el.id)}`)) return `#${CSS.escape(el.id)}`;
    const parts = [];
    for (let node = el; node && node !== document.documentElement; node = node.parentElement) {
      if (node !== el && node.id && unique(`#${CSS.escape(node.id)}`)) { parts.unshift(`#${CSS.escape(node.id)}`); break; }
      let part = node.localName;
      const cls = [...node.classList].filter((c) => /^[a-zA-Z][\w-]*$/.test(c) && !/\d{3,}|^css-|^sc-/.test(c)).slice(0, 2);
      if (cls.length) part += `.${cls.map(CSS.escape).join('.')}`;
      const parent = node.parentElement;
      if (parent && [...parent.children].filter((c) => c.matches(part)).length > 1) {
        const same = [...parent.children].filter((c) => c.localName === node.localName);
        part += `:nth-of-type(${same.indexOf(node) + 1})`;
      }
      parts.unshift(part);
      if (unique(parts.join(' > '))) break;
    }
    return parts.join(' > ');
  }

  const labelFor = (el) => {
    const aria = el.getAttribute('aria-label');
    if (aria) return aria.slice(0, 60);
    const cls = [...el.classList][0];
    if (cls) { const s = cls.replace(/[-_]+/g, ' ').trim(); return s[0].toUpperCase() + s.slice(1); }
    return el.localName;
  };

  function matchedCss(el) {
    const { rooted } = globalThis.ImpeccableLive.sanitize;
    const hits = (sel) => sel.split(',').some((one) => {
      const s = one.replace(DYNAMIC, '').trim();
      if (!s || /[>+~]$/.test(s)) return false;
      try { return el.matches(s) || Boolean(el.querySelector(s)); } catch { return false; }
    });
    const vars = [];
    const walk = (rules) => {
      const out = [];
      for (const rule of rules) {
        if (rule instanceof CSSStyleRule) {
          if (/(^|,)\s*(:root|html)\s*(,|$)/.test(rule.selectorText)) {
            for (const p of rule.style) if (p.startsWith('--')) vars.push(`${p}: ${rule.style.getPropertyValue(p).trim()};`);
          }
          // Sent rooted at the version (sanitize.js `rooted`), as a version's own CSS is shown: an agent that echoes
          // the element's rules keeps them.
          // Only the selector changes: the block, nested rules included, is the page's as written (they nest under it).
          const sels = hits(rule.selectorText) ? rooted(rule.selectorText) : '';
          if (sels) out.push(`${sels} ${rule.cssText.slice(rule.cssText.indexOf('{', rule.selectorText.length))}`);
        } else if (rule.cssRules && (rule instanceof CSSMediaRule || rule instanceof CSSSupportsRule || rule instanceof CSSLayerBlockRule || (globalThis.CSSContainerRule && rule instanceof CSSContainerRule))) {
          const inner = walk(rule.cssRules);
          if (inner.length) out.push(`${rule.cssText.slice(0, rule.cssText.indexOf('{')).trim()} {\n  ${inner.join('\n  ')}\n}`);
        }
      }
      return out;
    };
    const rules = [];
    for (const sheet of document.styleSheets) {
      let list;
      try { list = sheet.cssRules; } catch { continue; } // cross-origin sheet
      rules.push(...walk(list));
    }
    const rootBlock = vars.length ? `.v-root { ${[...new Set(vars)].join(' ')} }\n` : '';
    return (rootBlock + rules.join('\n')).slice(0, 40000);
  }

  // Markup as the person sees it: a form control's live value, choice and check state written into its attributes,
  // since outerHTML only carries what the page's source said. What goes to the model never carries a secret: hidden
  // inputs (CSRF and session tokens), passwords, files, card fields and one-time codes lose their values.
  const SECRET = /^(cc-|one-time-code$|new-password$|current-password$)/;
  // Autocomplete tokens are case-insensitive, and any field can carry one: an input, a textarea, a select.
  const secret = (n) => Boolean(n) && ((n.localName === 'input' && ['hidden', 'password', 'file'].includes(n.type))
    || (n.getAttribute('autocomplete') ?? '').toLowerCase().split(/\s+/).some((t) => SECRET.test(t)));
  function liveHtml(el) {
    const copy = el.cloneNode(true);
    const from = [el, ...el.querySelectorAll('input, select, textarea, option')].filter((n) => n.matches('input, select, textarea, option'));
    const to = [copy, ...copy.querySelectorAll('input, select, textarea, option')].filter((n) => n.matches('input, select, textarea, option'));
    from.forEach((n, i) => {
      const c = to[i];
      if (secret(n)) { c.removeAttribute('value'); if (n.localName === 'textarea') c.textContent = ''; }
      else if (n.localName === 'option' && secret(n.closest('select'))) c.removeAttribute('selected');
      else if (n.localName === 'option') c.toggleAttribute('selected', n.selected);
      else if (n.localName === 'textarea') c.textContent = n.value;
      else if (n.localName === 'input' && (n.type === 'checkbox' || n.type === 'radio')) c.toggleAttribute('checked', n.checked);
      else if (n.localName === 'input') c.setAttribute('value', n.value);
    });
    return copy.outerHTML;
  }

  function capture(el) {
    const r = el.getBoundingClientRect();
    let html = liveHtml(el);
    if (html.length > 12000) html = `${html.slice(0, 12000)}<!-- truncated -->`;
    const css = matchedCss(el);
    const inline = [el, ...el.querySelectorAll('[style]')].map((n) => `\n*{${n.getAttribute('style') ?? ''}}`).join('');
    return {
      // Origin and path only: a query string or fragment can carry a token.
      url: location.origin + location.pathname,
      selector: selectorFor(el),
      label: labelFor(el),
      html,
      css,
      // The url() values the element already uses, in its matched rules and inline styles: all a variant may load.
      urls: globalThis.ImpeccableLive.sanitize.urls(css + inline),
      rect: { x: Math.round(r.left + scrollX), y: Math.round(r.top + scrollY), width: Math.round(r.width), height: Math.round(r.height) },
    };
  }

  (globalThis.ImpeccableLive ??= {}).capture = { capture };
})();
