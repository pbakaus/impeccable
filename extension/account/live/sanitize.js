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
  const LINKS = new Set(['a', 'area']);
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
          // Nothing that runs passes, whoever wrote it: before any ownership below can let a value through.
          else if (own && (isJsUrl(attr.value) || /^data:/i.test(attr.value.replace(/[\u0000- ]/g, '')))) child.removeAttributeNode(attr);
          // The preview points every link at itself. The source keeps a real link (a, area); any other href (SVG image,
          // use, xlink) is a load, so it passes as a fragment or when the element already had it on that tag.
          else if (local === 'href') {
            const v = attr.value.trim();
            if (own) { if (!LINKS.has(tag) && !FRAGMENT.test(v) && !own.attrs.has(`${tag} href=${attr.value}`)) child.removeAttributeNode(attr); }
            else if (!FRAGMENT.test(v)) child.setAttributeNS(attr.namespaceURI, attr.name, '#');
          }
          else if (own && (local === 'form' || local === 'autofocus')) continue;
          // A load or a target the element already had on the same tag (its image, its form's action) is the person's;
          // a new one isn't.
          else if (DROP_ATTRS.has(local)) { if (!own?.attrs.has(`${tag} ${local}=${attr.value}`)) child.removeAttributeNode(attr); }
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
        if (DROP_ATTRS.has(local) || (local === 'href' && !LINKS.has(tag))) attrs.add(`${tag} ${local}=${a.value}`);
      }
    }
    return { tags, attrs, root: template.content.firstElementChild };
  }

  /** What `selector` matches in `root`, the root included, as edits.js resolves a target. */
  function targets(root, selector) {
    if (!root || typeof selector !== 'string' || !selector.trim()) return [];
    try { return [...(root.matches(selector) ? [root] : []), ...root.querySelectorAll(selector)]; } catch { return []; }
  }
  /** Whether `el` is, or sits inside, an element the preview drops. */
  function dropped(el, root) {
    for (let n = el; n; n = n === root ? null : n.parentElement) if (DROP_TAGS.has(n.localName.toLowerCase())) return true;
    return false;
  }

  // The edit schema edits.js applies, field by field: anything else (an unknown op, a field it ignores) doesn't leave.
  const EDIT_FIELDS = Object.freeze({ addClass: ['class'], removeClass: ['class'], wrap: ['tag', 'class'], move: ['before', 'after', 'into'], remove: [], text: ['text'] });
  const EDIT_TAG = /^[a-z][a-z0-9-]{0,20}$/;
  const EDIT_CLASS = /^[A-Za-z_][\w-]{0,60}$/;

  /**
   * The edits as Keep may hand them over: each checked against the element as the edits kept before it left it, so a
   * class added first can't steer a later text edit into a script, and nothing is moved into one.
   */
  function sourceEdits(edits, originalHtml) {
    const E = globalThis.ImpeccableLive.edits;
    // One element, changed in place by the edits kept so far, exactly as the preview applies them: no reparse between
    // edits, which would turn a script inside a raw-text wrapper into text the check can't see.
    const root = E.start(originalHtml);
    const kept = [];
    if (!root) return kept;
    for (const e of edits.slice(0, 60)) {
      const fields = e && typeof e.op === 'string' && Object.hasOwn(EDIT_FIELDS, e.op) ? EDIT_FIELDS[e.op] : null;
      if (!fields || typeof e.target !== 'string') continue;
      const edit = { op: e.op, target: e.target };
      for (const f of fields) if (e[f] !== undefined) edit[f] = e[f];
      if (fields.some((f) => edit[f] !== undefined && typeof edit[f] !== 'string')) continue;
      if ((e.op === 'addClass' || e.op === 'removeClass') && !EDIT_CLASS.test(edit.class ?? '')) continue;
      if (e.op === 'wrap') {
        const tag = String(edit.tag || 'div').toLowerCase();
        if (!EDIT_TAG.test(tag) || DROP_TAGS.has(tag) || (tag.includes('-') && !own(originalHtml).tags.has(tag))) continue;
        if (edit.class !== undefined && !EDIT_CLASS.test(edit.class)) continue;
      }
      // Text into a script or style would be code, not words; so would elements moved into one.
      if (e.op === 'text' && targets(root, edit.target).some((t) => dropped(t, root))) continue;
      if (e.op === 'move') {
        // One destination only, resolved as edits.js resolves it.
        if (['before', 'after', 'into'].filter((f) => edit[f] !== undefined).length !== 1) continue;
        const [sel, where] = E.destination(edit);
        const anchor = E.all(root, sel)[0];
        const home = where === 'into' ? anchor : anchor?.parentElement;
        if (home && dropped(home, root)) continue;
      }
      // An edit the preview wouldn't apply doesn't leave either.
      if (E.step(root, edit)) kept.push(edit);
    }
    return kept;
  }

  function sourceRules(rules, allow) {
    const out = [];
    for (const rule of rules) {
      if (badCss(rule.cssText, allow)) continue;
      if (rule instanceof CSSStyleRule) {
        if (escaped(rule.style)) continue;
        if (pinned(rule.style)) rule.style.removeProperty('position');
        // As in the preview, nested rules are dropped: the agent gets what was shown.
        const body = rule.style.cssText;
        if (body) out.push(`${rule.selectorText} { ${body} }`);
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
   * One version as Keep hands it over: `{ html, css, edits }` as the model wrote them, less what may not run or load.
   * `originalHtml`: the picked element as captured; `allow`: the url()s in its own CSS (`urls`).
   */
  function source({ html: text, css: style, edits }, originalHtml, allow = new Set()) {
    const mine = own(originalHtml);
    const out = {};
    if (Array.isArray(edits)) {
      // Edits only set classes, text and wrapper tags: a wrapper that would be dropped from html is dropped here too.
      out.edits = sourceEdits(edits, originalHtml);
    } else {
      const template = document.createElement('template');
      template.innerHTML = String(text ?? '');
      cleanTree(template.content, allow, mine);
      out.html = template.innerHTML;
    }
    if (style) {
      const sheet = new CSSStyleSheet();
      try { sheet.replaceSync(String(style)); out.css = sourceRules(sheet.cssRules, allow).join('\n'); } catch { out.css = ''; }
    }
    return out;
  }

  (globalThis.ImpeccableLive ??= {}).sanitize = { html, css, urls, source };
})();
