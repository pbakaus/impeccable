// Live (REN-2536): fixed code that applies a patch-format variant's edits to a clone of the picked
// element. Edits are data: selectors are only matched, class names and tags only set, text only assigned. The result is
// an html string that then goes through ImpeccableLive.sanitize like a full-html variant. Adds `edits`.
(() => {
  const TAG = /^[a-z][a-z0-9-]{0,20}$/;
  const CLASS = /^[A-Za-z_][\w-]{0,60}$/;

  /** The picked element, parsed inertly, to apply edits to: its root, or null. */
  function start(pickHtml) {
    // A <template> parses inertly and keeps a picked tr, td, li or option, which body parsing strips.
    const template = document.createElement('template');
    template.innerHTML = String(pickHtml ?? '');
    const root = template.content.firstElementChild;
    root?.classList.add('v-root');
    return root;
  }

  /** Where a move goes, as `step` reads it: before, after or into an anchor selector. */
  const destination = (e) => (e.before ? [e.before, 'before'] : e.after ? [e.after, 'after'] : e.into ? [e.into, 'into'] : [null, null]);

  function apply(pickHtml, edits) {
    const root = start(pickHtml);
    if (!root) return { html: '', applied: 0, skipped: (edits || []).length };
    let applied = 0, skipped = 0;
    for (const e of Array.isArray(edits) ? edits.slice(0, 60) : []) step(root, e) ? applied++ : skipped++;
    return { html: root.outerHTML, applied, skipped };
  }

  /** What `sel` matches in `root`, the root included. */
  function all(root, sel) {
    if (typeof sel !== 'string' || !sel.trim()) return [];
    try {
      const hits = [...root.querySelectorAll(sel)];
      if (root.matches(sel)) hits.unshift(root);
      return hits;
    } catch { return []; }
  }

  /** Applies one edit to `root` in place; false when it doesn't apply. */
  function step(root, e) {
    const doc = root.ownerDocument;
    const targets = all(root, e && e.target);
    if (!targets.length) return false;
    switch (e.op) {
      case 'addClass': case 'removeClass':
        if (!CLASS.test(e.class)) return false;
        for (const t of targets) t.classList[e.op === 'addClass' ? 'add' : 'remove'](e.class);
        if (e.op === 'removeClass') root.classList.add('v-root');
        return true;
      case 'wrap': {
        const tag = String(e.tag || 'div').toLowerCase();
        if (!TAG.test(tag) || targets.includes(root)) return false;
        const wrapper = doc.createElement(tag);
        if (e.class && CLASS.test(e.class)) wrapper.className = e.class;
        targets[0].before(wrapper);
        for (const t of targets) wrapper.append(t);
        return true;
      }
      case 'move': {
        if (targets.includes(root)) return false;
        const [anchorSel, where] = destination(e);
        const anchor = all(root, anchorSel)[0];
        if (!anchor || targets.some((t) => t.contains(anchor))) return false;
        // Before or after the root would carry the targets outside the element, where they would be dropped.
        if (where !== 'into' && anchor === root) return false;
        if (where === 'into') anchor.append(...targets);
        else if (where === 'before') anchor.before(...targets);
        else anchor.after(...targets);
        return true;
      }
      case 'remove':
        if (targets.includes(root)) return false;
        for (const t of targets) t.remove();
        return true;
      case 'text': {
        // Replaces only the element's own text nodes; its child elements (an emphasised phrase, a link) stay.
        if (typeof e.text !== 'string') return false;
        for (const t of targets) {
          const own = [...t.childNodes].filter((n) => n.nodeType === Node.TEXT_NODE);
          const at = own.find((n) => n.textContent.trim()) ?? own[0] ?? null;
          const next = doc.createTextNode(e.text);
          if (at) at.replaceWith(next); else t.prepend(next);
          for (const n of own) if (n !== at && n.textContent.trim()) n.remove();
        }
        return true;
      }
      default: return false;
    }
  }

  (globalThis.ImpeccableLive ??= {}).edits = { apply, start, step, all, destination };
})();
