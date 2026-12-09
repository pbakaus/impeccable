// The detector's findings as one list: Chrome's side panel and Firefox's popup draw it (popup/popup.js). The whole
// page's findings first, then AI tells, quality and advisories; one row per rule with its count. A row opens to that
// rule's elements (selector and detail), ending with Turn this rule off (`onMute`, when given). Hovering an element
// outlines it on the page, a click brings it into view (`onHover`, `onReveal`). Built with text nodes only: selectors
// and details come from the page.
// Needs ImpeccableReport (findings-report.js).
globalThis.ImpeccableFindingsList = (() => {
  const ORDER = ['page', 'slop', 'quality', 'advisory'];

  /** The findings by group, then by rule, in ORDER; each rule with its elements. The whole page's: most findings first. */
  function group(findings) {
    const { presentationCategory, CATEGORY_LABELS } = globalThis.ImpeccableReport;
    const categories = new Map(ORDER.map((key) => [key, new Map()]));
    for (const item of findings) {
      for (const finding of item.findings) {
        const rules = categories.get(item.isPageLevel === true ? 'page' : presentationCategory(finding));
        if (!rules.has(finding.type)) rules.set(finding.type, { type: finding.type, name: finding.name, items: [] });
        rules.get(finding.type).items.push({ selector: item.selector, place: item.place, detail: finding.detail, isPageLevel: item.isPageLevel === true, isHidden: item.isHidden === true });
      }
    }
    const labels = { page: 'Whole page', ...CATEGORY_LABELS };
    const sorted = (key, rules) => (key === 'page' ? rules.sort((a, b) => b.items.length - a.items.length) : rules);
    return ORDER.filter((key) => categories.get(key).size).map((key) => ({ key, label: labels[key], rules: sorted(key, [...categories.get(key).values()]) }));
  }

  function el(tag, className, text) {
    const made = document.createElement(tag);
    if (className) made.className = className;
    if (text !== undefined) made.textContent = text;
    return made;
  }

  /** True while `render` gives focus back to the row that had it. */
  let restoring = false;

  /** Which rules are open, per list, kept as the list is drawn again (a scan's results arrive in steps). */
  const opened = new WeakMap();

  /** A finding about the whole page: a skipped heading as its two headings and the level to use, any other in its own words. */
  function pageRow({ detail }) {
    const row = el('div', 'fl-page');
    const skip = /^<(h\d)> "(.*)" followed by <(h\d)> "(.*)" \(missing (h\d)\)$/.exec(detail);
    if (!skip) {
      row.textContent = detail;
      return row;
    }
    // The detector keeps a heading's first 60 characters.
    const words = (text) => (text.length >= 60 ? `${text.trimEnd()}…` : text);
    const [, from, before, to, after, use] = skip;
    const say = el('span', 'fl-say');
    say.append(el('code', 'fl-level', from), el('span', '', ` ${words(before)} `), el('span', 'fl-to', '→'), el('span', '', ' '), el('code', 'fl-level', to), el('span', '', ` ${words(after)} `));
    row.append(say, el('span', 'fl-use', `Use ${use}`));
    return row;
  }

  /** One element: a button that outlines it and brings it into view; one with nothing to point at, plain words. */
  function elementRow(item, { onHover, onReveal }) {
    if (item.isPageLevel) return pageRow(item);
    const pointable = !item.isHidden;
    const row = el(pointable ? 'button' : 'div', 'fl-el');
    if (pointable) {
      row.setAttribute('type', 'button');
      row.dataset.key = `el:${item.rule}:${item.selector}`;
      row.addEventListener('pointerenter', () => onHover(item.selector));
      // Focus given back after a redraw (`render`) is not the person pointing at it: no outline replayed.
      row.addEventListener('focus', () => { if (!restoring) onHover(item.selector); });
      row.addEventListener('pointerleave', () => onHover(null));
      row.addEventListener('blur', () => onHover(null));
      row.addEventListener('click', () => onReveal(item.selector));
    }
    row.append(el('code', 'fl-sel', item.selector), el('span', 'fl-detail', item.isHidden ? `${item.detail} (hidden on the page)` : item.detail));
    return row;
  }

  /** `group`: the group it is in. A rule can be in two, the whole page's and its own, each row opening by itself. */
  function ruleRow(rule, group, open, handlers) {
    const id = group === 'page' ? `page:${rule.type}` : rule.type;
    const li = el('li', 'fl-rule');
    const head = el('button', 'fl-head');
    head.setAttribute('type', 'button');
    head.dataset.key = `rule:${id}`;
    const elements = el('ul', 'fl-els');
    const show = (isOpen) => {
      head.setAttribute('aria-expanded', isOpen ? 'true' : 'false');
      elements.hidden = !isOpen;
    };
    show(open.has(id));
    head.addEventListener('click', () => {
      if (open.has(id)) open.delete(id); else open.add(id);
      show(open.has(id));
    });
    head.append(el('span', 'fl-name', rule.name), el('span', 'fl-n', String(rule.items.length)));
    for (const item of rule.items) {
      const one = el('li');
      one.append(elementRow({ ...item, rule: rule.type }, handlers));
      elements.append(one);
    }
    // What the rule is, on impeccable.style, in a tab of its own.
    const page = globalThis.ImpeccableReport?.pageFor?.(rule.type);
    if (page) {
      const learn = el('a', 'fl-learn', 'What this is');
      learn.dataset.key = `learn:${id}`;
      learn.setAttribute('href', page);
      learn.setAttribute('target', '_blank');
      learn.setAttribute('rel', 'noopener noreferrer');
      const row = el('li');
      row.append(learn);
      elements.append(row);
    }
    if (handlers.onMute) {
      const mute = el('button', 'fl-mute', 'Turn this rule off');
      mute.setAttribute('type', 'button');
      mute.dataset.key = `mute:${id}`;
      mute.addEventListener('click', () => handlers.onMute(rule.type));
      const last = el('li');
      last.append(mute);
      elements.append(last);
    }
    li.append(head, elements);
    return li;
  }

  /** Every element under `node`, itself first. */
  function* under(node) {
    yield node;
    for (const kid of node.children ?? []) yield* under(kid);
  }

  /** Draws `findings` into `container`, replacing what it held; the row that had focus keeps it (results arrive in steps). */
  function render(container, findings, { onHover = () => {}, onReveal = () => {}, onMute } = {}) {
    const focused = document.activeElement;
    const key = focused?.dataset?.key && [...under(container)].includes(focused) ? focused.dataset.key : null;
    if (!opened.has(container)) opened.set(container, new Set());
    const open = opened.get(container);
    const sections = group(findings).map(({ key, label, rules }) => {
      const section = el('section', 'fl-group');
      section.dataset.category = key;
      const list = el('ul', 'fl-rules');
      for (const rule of rules) list.append(ruleRow(rule, key, open, { onHover, onReveal, onMute }));
      // A page may name a group in its own words (`data-label-<key>` on the container); the copied report keeps the shared names.
      const own = container.dataset?.[`label${key[0].toUpperCase()}${key.slice(1)}`];
      section.append(el('h3', 'fl-h', own || label), list);
      return section;
    });
    container.replaceChildren(...sections);
    if (key) {
      restoring = true;
      try { [...under(container)].find((node) => node.dataset?.key === key)?.focus(); } finally { restoring = false; }
    }
  }

  return { group, pageRow, render };
})();
