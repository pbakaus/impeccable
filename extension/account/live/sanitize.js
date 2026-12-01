// Live (REN-2536): the fixed rules model output passes before it reaches a page. Model output is data:
// it is parsed, never evaluated, and only what survives this file reaches the page.
// A classic script for the content world; adds `sanitize` to globalThis.ImpeccableLive.
(() => {
  const DROP_TAGS = new Set([
    // contract
    'script', 'iframe', 'object', 'embed', 'link', 'meta', 'base', 'style',
    // same family, stricter: inert containers and SVG animation that can rewrite attributes
    'template', 'frame', 'frameset', 'applet', 'portal', 'fencedframe', 'noscript',
    'animate', 'set', 'animatemotion', 'animatetransform', 'discard',
  ]);
  // URL-loading attributes beyond src/srcset; href is rewritten to '#', not removed.
  // `form` would tie a preview control to a real form elsewhere on the page; `is` would run a page's custom element.
  const DROP_ATTRS = new Set(['src', 'srcset', 'imagesrcset', 'action', 'formaction', 'form', 'is', 'poster', 'background', 'ping', 'data', 'lowsrc', 'dynsrc', 'codebase', 'autofocus']);
  const BAD_CSS = /url\s*\(|@import|expression\s*\(|behavior|image-set\s*\(|-moz-binding|\bsrc\s*\(/i;
  const isJsUrl = (v) => /javascript:|vbscript:/i.test(v.replace(/[\u0000- ]/g, ''));
  // A same-document reference (#id) loads nothing: SVG textPath, use, gradients, clip-paths and masks need it. Under a
  // page <base> pointing elsewhere, `#id` resolves against that other document, so then no fragment passes.
  const SPELLED = /^#[A-Za-z_][\w.:-]*$/;
  const sameBase = () => document.baseURI.split('#')[0] === document.URL.split('#')[0];
  const FRAGMENT = { test: (v) => SPELLED.test(v) && sameBase() };
  // A control that submits or resets becomes a plain button: the preview's form is never sent.
  const SUBMITS = new Set(['submit', 'image', 'reset']);
  const URL_TOKEN = /url\(\s*(?:"[^"]*"|'[^']*'|[^)]*)\s*\)/gi;
  const urlValue = (token) => token.replace(/^url\(\s*/i, '').replace(/\s*\)$/, '').replace(/^(["'])(.*)\1$/, '$2');
  // A url() passes when it is a fragment or appears, as parsed, in the picked element's own captured CSS (`allow`),
  // so a variant keeps the page's own textures and icons but can't load anything new.
  const badCss = (text, allow) => BAD_CSS.test(text.replace(URL_TOKEN, (t) => {
    const v = urlValue(t);
    return FRAGMENT.test(v) || allow.has(v) ? '' : t;
  }));
  /** The url() values in a stylesheet's parsed text, for `allow`: the original element's CSS, never the model's. */
  function urls(source) {
    const sheet = new CSSStyleSheet();
    try { sheet.replaceSync(String(source ?? '')); } catch { return new Set(); }
    const text = [...sheet.cssRules].map((r) => r.cssText).join('\n');
    return new Set([...text.matchAll(URL_TOKEN)].map((m) => urlValue(m[0])));
  }

  function cleanTree(root, allow) {
    const stack = [root];
    while (stack.length) {
      const el = stack.pop();
      for (const child of [...el.children]) {
        // A custom element (a hyphenated name) would run the page's own constructor with attributes the model chose.
        const tag = child.localName.toLowerCase();
        if (DROP_TAGS.has(tag) || tag.includes('-')) { child.remove(); continue; }
        for (const attr of [...child.attributes]) {
          const name = attr.name.toLowerCase();
          const local = attr.localName.toLowerCase();
          if (name.startsWith('on')) child.removeAttributeNode(attr);
          else if (local === 'href') { if (!FRAGMENT.test(attr.value.trim())) child.setAttributeNS(attr.namespaceURI, attr.name, '#'); }
          else if (DROP_ATTRS.has(local)) child.removeAttributeNode(attr);
          else if (isJsUrl(attr.value)) child.removeAttributeNode(attr);
          // Test both the raw text and the parsed form, so escapes (\75rl) cannot hide url(.
          else if (local === 'style' && (attr.value.includes('\\') || badCss(attr.value, allow) || badCss(child.style?.cssText ?? '', allow))) child.removeAttributeNode(attr);
          // SVG presentation attributes (filter, mask, fill, clip-path, cursor) load through url() as CSS does.
          else if (/url\s*\(|\\/i.test(attr.value) && (attr.value.includes('\\') || badCss(attr.value, allow))) child.removeAttributeNode(attr);
        }
        if ((tag === 'button' || tag === 'input') && SUBMITS.has((child.getAttribute('type') ?? (tag === 'button' ? 'submit' : '')).toLowerCase())) {
          child.setAttribute('type', 'button');
        }
        if (child.style?.position === 'fixed') child.style.removeProperty('position');
        stack.push(child);
      }
    }
  }

  // Returns a DocumentFragment owned by `doc`, whose top level carries .v-root.
  function html(source, doc = document, allow = new Set()) {
    // A <template> parses inertly (nothing runs or loads) and keeps a picked tr, td, li or option, which body parsing
    // strips outside their parents.
    const template = doc.createElement('template');
    template.innerHTML = String(source ?? '');
    const parsed = template.content;
    cleanTree(parsed, allow);
    const top = [...parsed.children];
    if (!top.some((el) => el.classList.contains('v-root'))) {
      if (top.length === 1) top[0].classList.add('v-root');
      else {
        // A real box, so render's paint containment holds the group (a display:contents wrapper has none to contain).
        const wrap = parsed.ownerDocument.createElement('div');
        wrap.className = 'v-root';
        wrap.append(...parsed.childNodes);
        parsed.append(wrap);
      }
    }
    return doc.importNode(parsed, true);
  }

  function splitSelectors(text) {
    const out = [];
    let depth = 0, quote = '', cur = '';
    for (const ch of text) {
      if (quote) { if (ch === quote) quote = ''; cur += ch; continue; }
      if (ch === '"' || ch === "'") quote = ch;
      else if (ch === '(' || ch === '[') depth++;
      else if (ch === ')' || ch === ']') depth--;
      else if (ch === ',' && depth === 0) { out.push(cur.trim()); cur = ''; continue; }
      cur += ch;
    }
    if (cur.trim()) out.push(cur.trim());
    return out;
  }

  const ROOTED = /^\.v-root(?![\w-])/;

  // @keyframes can't live inside @scope, so they are hoisted under the variant's own name: a variant's `fade` must not
  // replace the page's `fade` everywhere else.
  function keyframeNames(rules, names, id) {
    for (const rule of rules) {
      if (rule instanceof CSSKeyframesRule) names.set(rule.name, `${rule.name}--${id}`);
      else if (rule.cssRules) keyframeNames(rule.cssRules, names, id);
    }
    return names;
  }

  function walk(rules, hoisted, allow, names) {
    const out = [];
    for (const rule of rules) {
      if (badCss(rule.cssText, allow)) continue;
      if (rule instanceof CSSStyleRule) {
        const sels = splitSelectors(rule.selectorText).filter((s) => ROOTED.test(s));
        if (!sels.length) continue;
        // A fixed layer could cover the whole page, or pass for browser or extension UI.
        if (rule.style.position === 'fixed') rule.style.removeProperty('position');
        if (rule.style.animationName) {
          rule.style.animationName = rule.style.animationName.split(',').map((n) => names.get(n.trim()) ?? n.trim()).join(', ');
        }
        // Nested rules (CSS nesting) are dropped; only the rule's own declarations survive.
        const body = rule.style.cssText;
        if (body) out.push(`${sels.map((s) => `:scope > ${s}`).join(', ')} { ${body} }`);
      } else if (rule instanceof CSSMediaRule || rule instanceof CSSSupportsRule || (globalThis.CSSContainerRule && rule instanceof CSSContainerRule)) {
        const inner = walk(rule.cssRules, hoisted, allow, names);
        const at = rule instanceof CSSMediaRule ? '@media' : rule instanceof CSSSupportsRule ? '@supports' : '@container';
        if (inner.length) out.push(`${at} ${rule.conditionText} { ${inner.join('\n')} }`);
      } else if (rule instanceof CSSKeyframesRule) {
        rule.name = names.get(rule.name);
        hoisted.push(rule.cssText);
      }
      // Everything else (@font-face, @import, @layer, @property, @scope, @page…) is dropped.
    }
    return out;
  }

  // Returns the stylesheet text for one variant, scoped under its wrapper.
  function css(source, id, allow = new Set()) {
    const sheet = new CSSStyleSheet();
    try { sheet.replaceSync(String(source ?? '')); } catch { return ''; }
    const hoisted = [];
    const safeId = String(id).replace(/[^\w-]/g, '');
    const scoped = walk(sheet.cssRules, hoisted, allow, keyframeNames(sheet.cssRules, new Map(), safeId));
    return `${hoisted.join('\n')}\n@scope ([data-live-variant="${safeId}"]) {\n${scoped.join('\n')}\n}`;
  }

  (globalThis.ImpeccableLive ??= {}).sanitize = { html, css, urls };
})();
