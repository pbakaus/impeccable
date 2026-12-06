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
    // obsolete raw-text containers: markup inside them, a script included, is carried along as text (REN-2931)
    'xmp', 'plaintext', 'listing', 'noembed', 'noframes',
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
  const RASTER = /^data:image\/(?:png|jpeg|gif|webp|avif)[;,]/i;
  // A position other than these (fixed, or one hidden behind var()) could cover the page or pass for browser UI.
  const PLACES = new Set(['', 'static', 'relative', 'absolute', 'sticky']);
  const pinned = (style) => Boolean(style) && !PLACES.has(style.position.trim().toLowerCase());
  // A declaration block that spells anything with an escape: custom properties keep `\75rl(` as written, and var()
  // would hand it on as a load (REN-2931). Selectors may escape (`.md\:flex`); declarations need not.
  const escaped = (style) => style.cssText.includes('\\');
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

  // `own` (source mode only): what the picked element itself already holds, so Keep can hand back the person's own
  // components, images and form targets; in the preview it is null and every rule below is the preview's.
  function cleanTree(root, allow, own = null) {
    const stack = [root];
    while (stack.length) {
      const el = stack.pop();
      for (const child of [...el.children]) {
        // A custom element (a hyphenated name) would run the page's own constructor with attributes the model chose.
        const tag = child.localName.toLowerCase();
        if (DROP_TAGS.has(tag) || (tag.includes('-') && !own?.tags.has(tag))) { child.remove(); continue; }
        for (const attr of [...child.attributes]) {
          const name = attr.name.toLowerCase();
          const local = attr.localName.toLowerCase();
          if (name.startsWith('on')) child.removeAttributeNode(attr);
          // Nothing that runs passes, whoever wrote it: before any ownership below can let a value through. The one data:
          // URL that passes is a raster image the element already had on that tag (an inline icon), which can't run.
          else if (own && (isJsUrl(attr.value) || (/^data:/i.test(attr.value.replace(/[\u0000- ]/g, ''))
            && !(RASTER.test(attr.value) && own.attrs.has(`${tag} ${name}=${attr.value}`))))) child.removeAttributeNode(attr);
          // The preview points every link at itself. The source keeps a fragment, or an href the element already had on
          // that tag (its real links, its SVG image or use): a new link target or load was never shown.
          else if (local === 'href') {
            const v = attr.value.replace(/^[\u0000- ]+|[\u0000- ]+$/g, '');
            if (own) { if (!FRAGMENT.test(v) && !own.attrs.has(`${tag} ${name}=${attr.value}`)) child.removeAttributeNode(attr); }
            else if (!FRAGMENT.test(v)) child.setAttributeNS(attr.namespaceURI, attr.name, '#');
          }
          else if (own && local === 'autofocus') continue;
          // A load or a target the element already had on the same tag (its image, its form's action, the form a control
          // belongs to) is the person's; a new one isn't.
          else if (DROP_ATTRS.has(local)) { if (!own?.attrs.has(`${tag} ${name}=${attr.value}`)) child.removeAttributeNode(attr); }
          else if (isJsUrl(attr.value)) child.removeAttributeNode(attr);
          // Test both the raw text and the parsed form, so escapes (\75rl) cannot hide url(.
          else if (local === 'style' && (attr.value.includes('\\') || badCss(attr.value, allow) || badCss(child.style?.cssText ?? '', allow))) child.removeAttributeNode(attr);
          // SVG presentation attributes (filter, mask, fill, clip-path, cursor) load through url() as CSS does.
          else if (/url\s*\(|\\/i.test(attr.value) && (attr.value.includes('\\') || badCss(attr.value, allow))) child.removeAttributeNode(attr);
        }
        if (!own && (tag === 'button' || tag === 'input') && SUBMITS.has((child.getAttribute('type') ?? (tag === 'button' ? 'submit' : '')).toLowerCase())) {
          child.setAttribute('type', 'button');
        }
        if (pinned(child.style)) child.style.removeProperty('position');
        stack.push(child);
      }
    }
  }

  // Returns a DocumentFragment owned by `doc` with exactly one top-level element, .v-root: render contains its paint, so
  // nothing the variant draws sits outside it.
  function html(source, doc = document, allow = new Set()) {
    // A <template> parses inertly (nothing runs or loads) and keeps a picked tr, td, li or option, which body parsing
    // strips outside their parents.
    const template = doc.createElement('template');
    template.innerHTML = String(source ?? '');
    const parsed = template.content;
    cleanTree(parsed, allow);
    const top = [...parsed.children];
    if (top.length === 1) top[0].classList.add('v-root');
    else {
      const wrap = parsed.ownerDocument.createElement('div');
      wrap.className = 'v-root';
      wrap.append(...parsed.childNodes);
      parsed.append(wrap);
    }
    return doc.importNode(parsed, true);
  }

  // Selectors are read with CSS's own whitespace, [ \t\n\f\r], never JavaScript's \s or trim(): those take U+00A0 and
  // other characters that CSS reads as part of a name.
  const cssTrim = (t) => t.replace(/^[ \t\n\f\r]+|[ \t\n\f\r]+$/g, '');

  /**
   * Calls `at(i)` for each index of `text` outside quotes, escapes, brackets and parentheses; stops when it returns true.
   * An escape is a backslash and one character, or up to six hex digits and the one whitespace that ends them (`\31 x`).
   * Returns the index it stopped at, or the length.
   */
  function scan(text, at) {
    let depth = 0, quote = '';
    for (let i = 0; i < text.length; i++) {
      const ch = text[i];
      if (ch === '\\') { i += /^[0-9a-fA-F]{1,6}[ \t\n\f\r]?|^[^]?/.exec(text.slice(i + 1, i + 8))[0].length; continue; }
      if (quote) { if (ch === quote) quote = ''; continue; }
      if (ch === '"' || ch === "'") quote = ch;
      else if (ch === '(' || ch === '[') depth++;
      else if (ch === ')' || ch === ']') depth--;
      else if (!depth && at(i)) return i;
    }
    return text.length;
  }

  function splitSelectors(text) {
    const out = [];
    let start = 0;
    scan(text, (i) => { if (text[i] === ',') { out.push(cssTrim(text.slice(start, i))); start = i + 1; } });
    const last = cssTrim(text.slice(start));
    if (last) out.push(last);
    return out.filter(Boolean);
  }

  const ROOTED = /^\.v-root(?=$|[ \t\n\f\r.#:[>~+])/;

  // Rooted, and not reaching the root's siblings (`.v-root ~ main`, `.v-root + main`): the preview's @scope held such a
  // rule inside the variant, but in the source it would style the page around it.
  function within(sel) {
    if (!ROOTED.test(sel)) return false;
    const end = scan(sel, (i) => /[ \t\n\f\r>~+]/.test(sel[i]));
    return !/^[ \t\n\f\r]*[~+]/.test(sel.slice(end));
  }

  // @keyframes can't live inside @scope, so they are hoisted under the variant's own name: a variant's `fade` must not
  // replace the page's `fade` everywhere else.
  function keyframeNames(rules, names, id) {
    for (const rule of rules) {
      if (rule instanceof CSSKeyframesRule) names.set(rule.name, `${rule.name}--${id}`);
      else if (rule.cssRules) keyframeNames(rule.cssRules, names, id);
    }
    return names;
  }

  /** A @keyframes rule with no escaped declaration, and no frame that pins: false to drop it. */
  function keyframes(rule) {
    for (const frame of rule.cssRules) {
      if (escaped(frame.style)) return false;
      if (pinned(frame.style)) frame.style.removeProperty('position');
    }
    return true;
  }

  function walk(rules, hoisted, allow, names) {
    const out = [];
    for (const rule of rules) {
      if (badCss(rule.cssText, allow)) continue;
      if (rule instanceof CSSStyleRule) {
        const sels = splitSelectors(rule.selectorText).filter((s) => ROOTED.test(s));
        if (!sels.length) continue;
        if (escaped(rule.style)) continue;
        // A fixed layer could cover the whole page, or pass for browser or extension UI.
        if (pinned(rule.style)) rule.style.removeProperty('position');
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
        if (!keyframes(rule)) continue;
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

  /* ------------------------------ source mode (Keep) ------------------------------ */
  // What Keep hands the person's coding agent (REN-2931): the same rules for what may run or load as the preview, without
  // the preview's own neutralising (links to `#`, submits made buttons, images dropped, rules rooted under @scope), which
  // would tell the agent to break the real page.

  /** What the picked element itself holds: its custom element names, and its URL-carrying attributes as name=value. */
  function own(originalHtml) {
    const template = document.createElement('template');
    template.innerHTML = String(originalHtml ?? '');
    const tags = new Set(), attrs = new Set();
    for (const el of template.content.querySelectorAll('*')) {
      if (el.localName.includes('-')) tags.add(el.localName.toLowerCase());
      const tag = el.localName.toLowerCase();
      for (const a of el.attributes) {
        const local = a.localName.toLowerCase();
        if (DROP_ATTRS.has(local) || local === 'href') attrs.add(`${tag} ${a.name.toLowerCase()}=${a.value}`);
      }
    }
    return { tags, attrs };
  }

  function sourceRules(rules, allow) {
    const out = [];
    for (const rule of rules) {
      if (badCss(rule.cssText, allow)) continue;
      if (rule instanceof CSSStyleRule) {
        // As in the preview, only selectors rooted at the variant (.v-root, which its html carries) pass: a rule for
        // `body` was never shown. Selectors stay as written, unscoped.
        const sels = splitSelectors(rule.selectorText).filter(within);
        if (!sels.length || escaped(rule.style)) continue;
        if (pinned(rule.style)) rule.style.removeProperty('position');
        // As in the preview, nested rules are dropped: the agent gets what was shown.
        const body = rule.style.cssText;
        if (body) out.push(`${sels.join(', ')} { ${body} }`);
      } else if (rule instanceof CSSMediaRule || rule instanceof CSSSupportsRule || (globalThis.CSSContainerRule && rule instanceof CSSContainerRule)) {
        const inner = sourceRules(rule.cssRules, allow);
        const at = rule instanceof CSSMediaRule ? '@media' : rule instanceof CSSSupportsRule ? '@supports' : '@container';
        if (inner.length) out.push(`${at} ${rule.conditionText} {\n${inner.join('\n')}\n}`);
      } else if (rule instanceof CSSKeyframesRule) { if (keyframes(rule)) out.push(rule.cssText); }
      // Everything else (@font-face, @import, @layer, @property, @scope, @page…) is dropped, as in the preview.
    }
    return out;
  }

  /**
   * One version as Keep hands it over: `{ html, css }` as the model wrote them, less what may not run or load. A patch
   * variant comes as the html its edits make (edits.js), as the preview shows it, so one set of rules covers both.
   * `originalHtml`: the picked element as captured; `allow`: the url()s in its own CSS (`urls`).
   */
  function source({ html: text, css: style }, originalHtml, allow = new Set()) {
    const template = document.createElement('template');
    template.innerHTML = String(text ?? '');
    cleanTree(template.content, allow, own(originalHtml));
    const out = { html: template.innerHTML, css: '' };
    if (style) {
      const sheet = new CSSStyleSheet();
      try { sheet.replaceSync(String(style)); out.css = sourceRules(sheet.cssRules, allow).join('\n'); } catch { out.css = ''; }
    }
    return out;
  }

  (globalThis.ImpeccableLive ??= {}).sanitize = { html, css, urls, source };
})();
