// The checks' cards. Slop check's list: one card a rule, in place of shared/findings-list.js's rows (popup/popup.js `updateFindings` picks).
// The design: build/extension-captures/slop-rows, round 2. A card opens to the difference drawn out (issue-words.js), or to
// the rule's description until it has drawings, then its places on the page, Copy and Read more. Pointing at a card, or
// tabbing into it, brings the page to it (`onLight` peek); Show, or a place's number, keeps it selected there (`held`).
// The dots hold Copy, Read more and Turn this rule off, which leaves the card standing with Undo until the next scan.
// Results arrive in steps, and again as the page scrolls: cards are kept and changed in place, so one midway through
// opening, its menu and the focus stay as they are. Selectors and details come from the page, so they are only ever text.
// Needs ImpeccableReport, ImpeccableFindingsList and ImpeccableIssueWords. Chrome's side panel alone loads it.
// This is Slop check's; `create(kind)` makes another check its own (Align check's: panel.js), with what is its own in `kind`:
// `group(findings)`, a group with nothing found saying so (`none`), `words` by type, `heads` over the two drawings, `where` and `pick` over its places, each with its own
// `label`. Such a check's cards have no page to read and can't be turned off.
// A check that gives `remove` (`render`) lets a finding be taken off its list from the dots; `removed` remembers which.
globalThis.ImpeccableIssueCards = ((create, removed) => Object.assign(create(), { create, removed }))((kind = null) => {
  const ICONS = {
    target: '<circle cx="12" cy="12" r="6.5"/><path d="M12 2.5v5M12 16.5v5M2.5 12h5M16.5 12h5"/>',
    copy: '<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V5a1 1 0 0 1 1-1h9"/>',
    dots: '<circle cx="5.5" cy="12" r="1.7"/><circle cx="12" cy="12" r="1.7"/><circle cx="18.5" cy="12" r="1.7"/>',
    out: '<path d="M8 6h10v10M18 6L6 18"/>',
    off: '<circle cx="12" cy="12" r="8.5"/><path d="M6 6l12 12"/>',
    minus: '<path d="M6 6l12 12M18 6L6 18"/>',
    tick: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
    chev: '<path d="M5 9l7 7 7-7"/>',
  };
  const PICK = kind?.pick ?? 'Pick one to see it on the page';
  const wordsOf = (type) => (kind?.words ?? globalThis.ImpeccableIssueWords)[type] ?? {};

  function el(tag, attrs = {}, ...kids) {
    const made = document.createElement(tag);
    for (const [name, value] of Object.entries(attrs)) if (value !== undefined && value !== null) made.setAttribute(name, value);
    made.append(...kids.filter((kid) => kid !== null && kid !== undefined));
    return made;
  }
  /** A drawing: markup of this extension's own, never anything from the page. */
  function drawing(box, inside, cls) {
    const holder = document.createElement('template');
    holder.innerHTML = `<svg${cls ? ` class="${cls}"` : ''} viewBox="${box}" aria-hidden="true">${inside}</svg>`;
    return holder.content.firstChild;
  }
  const icon = (name) => drawing('0 0 24 24', ICONS[name], 'ic');

  /* A place's name, from its selector alone: the id or class the site's author wrote, without the build's hash, in words.
     With only utility classes, what it is and the nearest part of the page it is in. */
  const TAG = { a: 'link', button: 'button', section: 'section', p: 'text', span: 'text', small: 'small text', li: 'list item', img: 'image', h1: 'heading', h2: 'heading', h3: 'heading', h4: 'heading', h5: 'heading', h6: 'heading', nav: 'nav', header: 'header', footer: 'footer', main: 'main', input: 'field', label: 'label', td: 'table cell', th: 'table cell', svg: 'image', video: 'video', strong: 'text', em: 'text', code: 'code', body: 'page' };
  const UTILITY = /^(flex|grid|block|inline|hidden|relative|absolute|fixed|sticky|container|uppercase|lowercase|capitalize|italic|underline|truncate|antialiased|group|peer|grow|shrink|transition|(inline|text|bg|font|items|justify|content|self|gap|space|list|border|rounded|leading|tracking|opacity|shadow|overflow|whitespace|duration|ease|cursor|object|aspect|flex|grid|col|row|ring|divide|size|min|max|w|h|z|[mp][xytblrse]?)-.*|(top|right|bottom|left|inset)-(\d.*|auto|full|px))$/;
  const words = (name) => name.replace(/__(?=[\w-]*[A-Z\d])[\w-]{5,}$/, '').replace(/([a-z\d])([A-Z])/g, '$1 $2').replace(/[-_]+/g, ' ').trim().toLowerCase();
  const capital = (text) => text[0].toUpperCase() + text.slice(1);
  function nameOf(selector) {
    const parts = String(selector).split(/ >>> | > /).map((part) => ({
      tag: /^[a-z][\w-]*/i.exec(part)?.[0].toLowerCase() ?? '',
      // One with an escape in it (`md:flex`, `w-1/2`, an id a framework made) isn't a name.
      names: [...part.matchAll(/([#.])((?:\\.|[^\s.:#\\])+)/g)].filter(([, mark, name]) => !name.includes('\\') && (mark === '#' ? !/\d{3}/.test(name) : !UTILITY.test(name))).map(([, , name]) => words(name)).filter(Boolean),
      nth: /nth-of-type\((\d+)\)/.exec(part)?.[1],
    }));
    const me = parts.at(-1);
    const noun = TAG[me.tag] ?? 'box';
    if (me.names.length) return capital(/^(section|button|heading|image)$/.test(noun) && !me.names[0].endsWith(noun) ? `${me.names[0]} ${noun}` : me.names[0]);
    const near = parts.slice(0, -1).reverse().find((part) => /^(section|nav|header|footer)$/.test(part.tag));
    return capital(noun) + (near ? ` in ${near.tag}${near.nth ? ` ${near.nth}` : ''}` : '');
  }
  /** Each place's name, numbered where several share one: among all that were found, so it stays as others are removed. */
  let found = new Map();
  function namesOf(items, key) {
    if (kind) return items.map((item) => item.label);
    const called = found.get(key);
    if (called) return items.map(({ selector }) => called.get(selector));
    const plain = items.map((item) => nameOf(item.selector));
    const seen = new Map();
    return plain.map((name, i) => {
      const nth = (seen.get(name) ?? 0) + 1;
      seen.set(name, nth);
      return `${name}${plain.filter((other) => other === name).length > 1 ? ` ${nth}` : ''}${items[i].isHidden ? ', hidden on the page' : ''}`;
    });
  }

  let list = null;
  let on = {};
  /** The cards drawn, by key (`page:<rule>` for the whole page's group, else the rule), and the groups they are in. */
  const cards = new Map();
  const groups = new Map();
  /** The cards open, by key, kept from scan to scan; the rules turned off; the place Show selected, `{ c, i }`. */
  const open = new Set();
  let off = new Set();
  let held = null;
  /** The card opened because its finding was pointed at on the page (`reveal`): it closes when another is. */
  let byPage = null;

  const places = (c) => (c.rule.items.length > 1 ? `${c.rule.items.length} places` : '');
  const pointable = (c, i) => !c.page && !c.rule.items[i]?.isHidden;
  const firstOf = (c) => (pointable(c, c.at) ? c.at : c.rule.items.findIndex((_, i) => pointable(c, i)));

  // What a card opens to, kept as the panel is dragged wider or narrower.
  const tall = globalThis.ResizeObserver ? new ResizeObserver((all) => { for (const { target } of all) target.closest('.issue')?.style.setProperty('--h', `${target.offsetHeight}px`); }) : null;

  const copyWords = (c) => (c.rule.items.length > 1 ? `Copy these ${c.rule.items.length}` : 'Copy this issue');
  const face = (c) => [icon('copy'), el('span', { class: 'swap' }, el('span', { class: 'copy-words' }, copyWords(c)), el('span', {}, 'Copied'))];
  const link = (c, cls, ...kids) => {
    const page = kind ? null : globalThis.ImpeccableReport.pageFor(c.rule.type);
    return page ? el('a', { class: cls, 'data-a': 'more', href: page, target: '_blank', rel: 'noopener noreferrer' }, ...kids) : null;
  };

  /** The two drawings side by side, or the rule's description in their place. */
  function difference(c) {
    const { draw, now, gain, box = '0 0 220 116' } = wordsOf(c.rule.type);
    if (!draw) {
      c.say = el('p', { class: 'say' });
      return c.say;
    }
    const own = (svg) => svg.replace(/(id="|url\(#)/g, `$1${c.key.replace(':', '-')}-`);
    const side = (svg, head, text) => el('figure', {}, drawing(box, own(svg)), el('figcaption', {}, el('b', {}, head), text));
    return el('div', { class: 'vs' }, side(draw[0], kind?.heads[0] ?? 'Instead of this', now), side(draw[1], kind?.heads[1] ?? 'Try this', gain));
  }

  function make(key, page, rule) {
    const c = { key, page, rule, at: 0, peek: null, told: null, drawn: '' };
    const { name } = rule;
    const fold = `issue-${key.replace(':', '-')}`;
    c.toggle = el('button', { class: 'tog', type: 'button', 'data-a': 'open', 'aria-controls': fold });
    c.count = el('span', { class: 'fl-n', 'aria-hidden': 'true' });
    c.show = el('button', { class: 'ib', type: 'button', 'data-a': 'show', 'aria-label': `Show on the page: ${name}` }, icon('target'));
    c.dots = el('button', { class: 'ib dots-b', type: 'button', 'data-a': 'menu', 'aria-label': `More for ${name}`, 'data-tip': 'More', 'aria-expanded': 'false' }, icon('dots'));
    c.undo = el('button', { class: 'q', type: 'button', 'data-a': 'undo', 'aria-label': `Undo: ${name}` }, 'Undo');
    c.where = el('div', { class: 'where-on' });
    const body = el('div', { class: 'bd' }, difference(c), c.where, el('div', { class: 'do' }, el('button', { class: 'b2', type: 'button', 'data-a': 'copy' }, ...face(c)), link(c, 'q', 'Read more', icon('out'))));
    c.fold = el('div', { class: 'fold', id: fold }, body);
    c.li = el('li', { class: 'issue' },
      el('div', { class: 'srow' }, c.toggle, el('span', { class: 'fl-name', 'aria-hidden': 'true' }, name), c.count, c.show, c.dots,
        el('span', { class: 'chev', 'aria-hidden': 'true' }, drawing('0 0 24 24', ICONS.chev)),
        el('div', { class: 'gone' }, el('span', { role: 'status' }), c.undo)),
      c.fold);
    c.li.dataset.card = key;
    tall?.observe(body);
    cards.set(key, c);
    return c;
  }

  /** The card's places as the scan now has them. Whole-page findings have none to point at: they are said in words, unless the drawings already say it all. */
  function fill(c, rule) {
    const names = c.page ? [] : namesOf(rule.items, c.key);
    const drawn = JSON.stringify([rule.items, names]);
    const before = c.rule.items;
    c.rule = rule;
    if (c.say) { const text = wordsOf(rule.type).say ?? on.describe?.(rule.type) ?? ''; c.say.textContent = text; c.say.hidden = !text; }
    if (c.drawn === drawn) return;
    c.drawn = drawn;
    const { items } = rule;
    // A place keeps its own state when the scan finds another before it.
    const moved = (i) => (i === null || i < 0 ? null : items.findIndex((item) => item.selector === before[i]?.selector && item.label === before[i]?.label));
    c.at = Math.max(0, moved(c.at) ?? 0);
    const peeked = moved(c.peek);
    c.peek = peeked === -1 ? null : peeked;
    c.told = moved(c.told);
    if (c.told === -1) c.told = null;
    if (held?.c === c) { held.i = moved(held.i); if (held.i === -1) letGo(); }
    const focused = c.nums?.indexOf(document.activeElement) ?? -1;
    const refocus = focused >= 0 ? moved(focused) : -1;

    c.toggle.setAttribute('aria-label', [rule.name, places(c)].filter(Boolean).join(', '));
    c.count.textContent = items.length > 1 ? String(items.length) : '';
    c.count.hidden = items.length < 2;
    c.show.hidden = firstOf(c) < 0;
    for (const label of c.li.querySelectorAll('.copy-words')) label.textContent = copyWords(c);
    c.names = names;
    c.nums = null;
    c.name = null;
    const head = items.length > 1 || kind ? el('p', { class: 'whr' }, el('b', {}, kind?.where ?? places(c))) : null;
    if (c.page) {
      const rows = items.map((item) => globalThis.ImpeccableFindingsList.pageRow(item));
      // One alone, under drawings, only when it names its headings (`fl-say`).
      const said = items.length > 1 || c.say || rows[0].querySelector('.fl-say') ? el('ul', { class: 'said' }, ...rows.map((row) => el('li', {}, row))) : null;
      c.where.replaceChildren(...[head, said].filter(Boolean));
    } else if (head) {
      c.name = el('span');
      head.append(c.name);
      c.nums = items.length < 2 ? null : items.map((_, i) => el('button', { type: 'button', 'data-a': 'num', 'data-i': i, 'aria-label': `${i + 1}, ${c.names[i]}`, 'aria-disabled': pointable(c, i) ? null : 'true' }, String(i + 1)));
      c.where.replaceChildren(...[head, c.nums && el('ul', { class: 'nums' }, ...c.nums.map((button) => el('li', {}, button)))].filter(Boolean));
      if (refocus >= 0 && c.nums) { restoring = true; try { c.nums[refocus].focus({ preventScroll: true }); } finally { restoring = false; } }
    } else c.where.replaceChildren();
  }

  /** Every card's state onto what is already drawn. */
  function sync() {
    for (const c of cards.values()) {
      const isOff = off.has(c.rule.type);
      const isOpen = open.has(c.key) && !isOff;
      const at = held?.c === c ? held.i : -1;
      c.li.classList.toggle('off', isOff);
      c.li.classList.toggle('open', isOpen);
      c.toggle.setAttribute('aria-expanded', String(isOpen));
      c.fold.inert = !isOpen;
      const gone = isOff ? `${c.rule.name} is off for every site.` : '';
      const status = c.undo.previousElementSibling;
      if (status.textContent !== gone) status.textContent = gone;
      c.show.setAttribute('aria-pressed', String(at >= 0));
      c.show.dataset.tip = at >= 0 ? 'Stop showing' : 'Show on the page';
      c.nums?.forEach((button, i) => { button.setAttribute('aria-pressed', String(i === at)); button.classList.toggle('peek', i === (c.peek ?? c.told)); });
      const shown = c.peek ?? c.told ?? (at >= 0 ? at : c.nums ? null : 0);
      if (c.name) c.name.textContent = shown === null ? PICK : c.names[shown];
    }
  }

  /** `nodes` as `parent`'s children, in order; one already in its place isn't touched. */
  function place(parent, nodes) {
    for (const old of [...parent.children]) if (!nodes.includes(old)) old.remove();
    nodes.forEach((node, i) => { if (parent.children[i] !== node) parent.insertBefore(node, parent.children[i] ?? null); });
  }

  /**
   * Draws `findings` into `container`. `turnedOff`: the rules off now; one still among the findings stands as off.
   * `onLight(selector, 'peek' | 'held', item)` on the page (null: nothing), `onCopy(rule, wholePage)` answering whether it did,
   * `onRule(rule, isOff)`, `describe(rule)`: its own description.
   * `remove`, when findings can be taken off the list: `{ words, run(items, type, back) }`, drawing the list again without
   * them, or with `back` with them. `gone`: those taken off it, of `all` that were found.
   */
  function render(container, findings, turnedOff, handlers, gone = [], all = findings) {
    on = handlers;
    off = new Set(turnedOff);
    if (container !== list) { list = container; listen(); }
    const grouped = kind?.group ?? globalThis.ImpeccableFindingsList.group;
    const now = grouped(findings);
    found = new Map();
    if (!kind) for (const [key, { items }] of rulesOf(grouped(all))) found.set(key, new Map(namesOf(items).map((name, i) => [items[i].selector, name])));
    // Another check's first card starts open.
    if (kind && !cards.size && now.length) { open.clear(); open.add(now.find(({ rules }) => rules.length)?.rules[0].type); }
    const keep = new Set();
    const sections = now.map(({ key: group, label, count, none, rules }) => {
      if (!groups.has(group)) {
        const made = { title: el('h3', { class: 'fl-h' }), rules: el('ul', { class: 'fl-rules' }) };
        made.section = el('section', { class: 'fl-group', 'data-category': group }, made.title, made.rules);
        groups.set(group, made);
      }
      const { section, title, rules: holder } = groups.get(group);
      title.textContent = container.dataset[`label${capital(group)}`] || label;
      if (count) title.append(' ', el('em', {}, String(count)));
      section.querySelector('.fl-none')?.remove();
      if (none) section.append(el('p', { class: 'fl-none' }, icon('tick'), none));
      place(holder, rules.map((rule) => {
        const key = keyOf(group, rule);
        keep.add(key);
        const c = cards.get(key) ?? make(key, group === 'page', rule);
        fill(c, rule);
        return c.li;
      }));
      return section;
    });
    for (const [key, c] of cards) {
      if (keep.has(key)) continue;
      if (menu?.c === c) shut();
      if (held?.c === c) letGo();
      if (seen === c) leave(true);
      if (byPage === key) byPage = null;
      tall?.unobserve(c.fold.firstChild);
      cards.delete(key);
    }
    const taken = showGone(rulesOf(grouped(gone)), keep);
    place(container, taken ? [...sections, taken] : sections);
    sync();
  }
  const keyOf = (group, rule) => (group === 'page' ? `page:${rule.type}` : rule.type);
  const rulesOf = (its) => its.flatMap(({ key, rules }) => rules.map((rule) => [keyOf(key, rule), rule]));

  /** Those taken off the list, at its end, each with Put back: a rule by its name once none of it is left (`keep`) or it is about the whole page, else each of its places. */
  const away = { rows: [], drawn: '', section: null };
  function showGone(rules, keep) {
    away.rows = rules.flatMap(([key, { type, name, items }]) => {
      if (!keep.has(key) || key.startsWith('page:')) return [{ key, type, items, say: name }];
      return namesOf(items, key).map((place, i) => ({ key, type, items: [items[i]], say: `${name}: ${place}` }));
    });
    if (!away.rows.length) { away.drawn = ''; away.section = null; return null; }
    const count = rules.reduce((sum, [, { items }]) => sum + items.length, 0);
    const drawn = JSON.stringify([count, away.rows.map(({ say }) => say)]);
    if (drawn === away.drawn) return away.section; // drawn again as results arrive: one with the focus keeps it
    away.drawn = drawn;
    const { words } = on.remove;
    away.section = el('section', { class: 'fl-group fl-away' }, el('h3', { class: 'fl-h' }, words.list, ...(kind ? [' ', el('em', {}, String(count))] : [])),
      el('ul', { class: 'fl-rules' }, ...away.rows.map(({ say }, i) => el('li', { class: 'issue off' }, el('div', { class: 'srow' },
        el('div', { class: 'gone' }, el('span', {}, say), el('button', { class: 'q', type: 'button', 'data-back': i, 'aria-label': `${words.back}: ${say}` }, words.back)))))));
    return away.section;
  }
  const land = (to) => { to?.focus({ preventScroll: true }); to?.scrollIntoView?.({ block: 'nearest', behavior: 'instant' }); };
  /** The focus goes to the next one's Put back, or the last one's, or, with none left, to the card it is back in. */
  async function putBack(i) {
    const { key, type, items } = away.rows[i];
    shut();
    await on.remove.run(items, type, true);
    const left = [...(away.section?.querySelectorAll('[data-back]') ?? [])];
    land(left[Math.min(i, left.length - 1)] ?? toggleOf(cards.get(key)));
  }
  /** What a card's row has to press: Undo while its rule is off. */
  const toggleOf = (c) => (c && off.has(c.rule.type) ? c.undo : c?.toggle);

  /* Pointing at a card brings the page to it after a rest, so crossing the list moves nothing. From one card to the next
     the outline waits the same moment, without going out between. */
  const REST = 160;
  let wait = null;
  let seen = null;
  let restoring = false;
  const light = (c, i, as) => on.onLight(c.rule.items[i].selector, as, c.rule.items[i]);
  function aim(c, i) {
    clearTimeout(wait);
    const at = i ?? c.peek ?? (held?.c === c ? held.i : firstOf(c));
    if (off.has(c.rule.type) || at < 0 || !c.rule.items[at] || c.page) { leave(); return; }
    wait = setTimeout(() => {
      if (!cards.has(c.key) || !c.rule.items[at]) return;
      if (seen && seen !== c) seen.peek = null;
      seen = c;
      c.peek = at;
      for (const each of cards.values()) each.told = null;
      if (pointable(c, at)) light(c, at, held?.c === c && held.i === at ? 'held' : 'peek');
      sync();
    }, REST);
  }
  /** Back to the place Show selected, or to nothing. */
  function leave(now) {
    clearTimeout(wait);
    const go = () => {
      if (!seen) return;
      seen.peek = null;
      seen = null;
      if (held) light(held.c, held.i, 'held'); else on.onLight(null);
      sync();
    };
    if (now) go(); else wait = setTimeout(go, REST);
  }
  function hold(c, i) {
    if (i < 0 || !pointable(c, i)) return;
    clearTimeout(wait);
    if (seen && seen !== c) seen.peek = null;
    held = { c, i };
    c.told = null;
    c.at = i;
    c.peek = i;
    seen = c;
    light(c, i, 'held');
  }
  /** Show pressed again: still pointed at, so it is only looked at now. */
  function drop() {
    const { c, i } = held;
    held = null;
    if (seen === c) light(c, i, 'peek'); else on.onLight(null);
  }
  /**
   * A finding pointed at on the page itself (`which(item)`; no `key`: none now): after a rest its card opens, shows that
   * one, and comes into view, whole if it fits. The focus stays where it is. Once it isn't pointed at the card stays, to
   * be read. `lights`: the page lights it too, as when it is pointed at here.
   */
  let hear = null;
  function reveal(key, which, lights = false) {
    clearTimeout(hear);
    if (!key) return;
    hear = setTimeout(() => {
      const c = cards.get(key);
      const i = c?.rule.items.findIndex(which) ?? -1;
      if (i < 0 || off.has(c.rule.type)) return;
      shut();
      if (byPage !== key) { if (byPage) open.delete(byPage); byPage = open.has(key) ? null : key; }
      open.add(key);
      for (const each of cards.values()) each.told = null;
      c.told = c.at = i;
      if (lights) {
        clearTimeout(wait);
        if (seen && seen !== c) seen.peek = null;
        seen = c;
        c.peek = i;
        light(c, i, held?.c === c && held.i === i ? 'held' : 'peek');
      }
      sync();
      bring(c);
    }, REST);
  }
  /** One pressed on the page: selected, or let go if it was. */
  function choose(key, which) {
    clearTimeout(hear);
    const c = cards.get(key);
    const i = c?.rule.items.findIndex(which) ?? -1;
    if (i < 0) return;
    if (held?.c === c && held.i === i) drop(); else hold(c, i);
    if (!open.has(key)) { if (byPage) open.delete(byPage); open.add(key); byPage = key; }
    sync();
    bring(c);
  }
  /** Nothing selected and nothing looked at. `told`: the page has already let go by itself. */
  function letGo(told = false) {
    clearTimeout(wait);
    const was = held || seen;
    held = null;
    if (seen) seen.peek = null;
    seen = null;
    if (was && !told) on.onLight(null);
    sync();
  }

  let menu = null;
  function shut(back) {
    if (!menu) return;
    const { box, c } = menu;
    menu = null;
    box.remove();
    c.li.classList.remove('menu-on');
    c.dots.setAttribute('aria-expanded', 'false');
    if (back) c.dots.focus();
  }
  /** Taking a finding off the list: the one the card shows, all of the card's, or both. A closed card of several shows none. */
  function removing(c) {
    if (!on.remove) return null;
    const { words } = on.remove;
    const n = c.rule.items.length;
    const i = n === 1 ? 0 : !open.has(c.key) ? -1 : c.peek ?? c.told ?? (held?.c === c ? held.i : firstOf(c));
    if (n > 1 && i >= 0 && c.peek === null) aim(c, i); // the card says which it is
    const button = (text, which) => el('button', { type: 'button', 'data-a': 'remove', 'data-i': which }, icon('minus'), text);
    return el('div', { class: 'wrong', role: 'group', 'aria-labelledby': 'issue-wrong' }, el('p', { id: 'issue-wrong' }, words.ask),
      i >= 0 ? button(words.one, i) : null, n > 1 ? button(words.all(n), 'all') : null);
  }
  /** The focus goes to the place after the one removed, or to the next card, or, past the last, the one before; with none left, to the first Put back. */
  async function remove(c, which) {
    const all = [...list.querySelectorAll('[data-card]')];
    const at = all.indexOf(c.li);
    const items = which === 'all' ? c.rule.items : [c.rule.items[which]];
    shut();
    letGo();
    await on.remove.run(items, c.rule.type);
    const next = c.li.isConnected ? c : cards.get([...all.slice(at), ...all.slice(0, at).reverse()].find((li) => li.isConnected)?.dataset.card);
    land(next === c && c.nums ? c.nums[Math.min(which, c.nums.length - 1)] : next ? toggleOf(next) : list.querySelector('[data-back]'));
  }
  function openMenu(c, byKey) {
    const box = el('div', { class: 'menu', role: 'group', 'aria-label': `More for ${c.rule.name}` },
      ...[el('button', { type: 'button', 'data-a': 'copy' }, ...face(c)), link(c, undefined, icon('out'), 'Read more'), removing(c)].filter(Boolean),
      ...(kind ? [] : [el('hr'), el('button', { class: 'offb', type: 'button', 'data-a': 'off' }, icon('off'), el('span', {}, 'Turn this rule off', el('small', {}, 'Stops looking for it on every site')))]));
    // After the row, so Tab goes from the dots into it.
    c.fold.before(box);
    c.li.classList.add('menu-on');
    c.dots.setAttribute('aria-expanded', 'true');
    menu = { box, c };
    const { top } = c.li.getBoundingClientRect();
    const height = box.offsetHeight;
    if (top + 46 + height > innerHeight - 8 && top - height > 0) box.classList.add('up');
    if (byKey) box.querySelector('button').focus();
  }

  /** Brings a card into view as it will be once open, while it and the one before it open and close. */
  let bringing = 0;
  let quietUntil = 0;
  function bring(c) {
    const mine = ++bringing;
    const end = performance.now() + 600;
    const still = globalThis.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
    quietUntil = end;
    (function step() {
      if (mine !== bringing || !c.li.isConnected) return;
      const { top } = c.li.getBoundingClientRect();
      const bottom = top + c.toggle.parentElement.offsetHeight + c.fold.firstChild.offsetHeight;
      const by = top < 12 ? top - 12 : Math.max(0, Math.min(bottom + 16 - innerHeight, top - 12));
      const last = performance.now() >= end;
      if (Math.abs(by) >= 1) scrollBy({ top: still || last ? by : Math.sign(by) * Math.max(1, Math.abs(by) * 0.22), behavior: 'instant' });
      if (!last) requestAnimationFrame(step);
    })();
  }
  /** While a card opens past the panel's foot, the panel follows it, as far as its own top. */
  function follow(li) {
    const end = performance.now() + 420;
    (function step() {
      if (!li.isConnected || !li.classList.contains('open')) return;
      const box = li.getBoundingClientRect();
      const over = Math.min(box.bottom + 16 - innerHeight, box.top - 12);
      if (over > 0) scrollBy({ top: over, behavior: 'instant' });
      if (performance.now() < end) requestAnimationFrame(step);
    })();
  }

  async function copy(c, button) {
    if (!await on.onCopy(c.rule.type, c.page)) { if (button.closest('.menu')) shut(true); return; }
    button.classList.add('done');
    clearTimeout(button.copied);
    button.copied = setTimeout(() => {
      button.classList.remove('done');
      if (menu?.box.contains(button)) shut(document.activeElement === button);
    }, 1200);
  }

  function press(event) {
    const back = event.target.closest('[data-back]');
    if (back) { void putBack(Number(back.dataset.back)); return; }
    const button = event.target.closest('[data-a]');
    const c = cardOf(event);
    if (!button || !c) return;
    const { a } = button.dataset;
    if (a === 'menu') { const mine = menu?.c === c; shut(); if (!mine) openMenu(c, event.detail === 0); return; }
    if (a === 'copy') { void copy(c, button); return; }
    if (a === 'more') { shut(); return; }
    if (a === 'remove') { void remove(c, button.dataset.i === 'all' ? 'all' : Number(button.dataset.i)); return; }
    bringing += 1;
    if (a === 'open') { shut(); if (byPage === c.key) byPage = null; if (open.has(c.key)) open.delete(c.key); else open.add(c.key); }
    if (a === 'show') { if (held?.c === c) drop(); else hold(c, firstOf(c)); }
    if (a === 'num') { const i = Number(button.dataset.i); if (held?.c === c && held.i === i) drop(); else hold(c, i); }
    if (a === 'off') { shut(); if (held?.c.rule.type === c.rule.type) letGo(); else leave(true); on.onRule(c.rule.type, true); }
    if (a === 'undo') on.onRule(c.rule.type, false);
    sync();
    if (a === 'open' && open.has(c.key)) follow(c.li);
    if (a === 'off') c.undo.focus({ preventScroll: true });
    if (a === 'undo') c.toggle.focus({ preventScroll: true });
  }

  const cardOf = (event) => cards.get(event.target.closest?.('.issue')?.dataset.card);
  const numberOf = (event) => { const button = event.target.closest('[data-a=num]'); return button ? Number(button.dataset.i) : undefined; };
  let listening = false;
  function listen() {
    list.addEventListener('click', press);
    list.addEventListener('focusin', (event) => { const c = cardOf(event); if (c && !restoring && event.target.matches(':focus-visible')) aim(c, numberOf(event)); });
    list.addEventListener('focusout', (event) => { const c = cardOf(event); if (c && !c.li.contains(event.relatedTarget) && !list.querySelector('.issue:hover')) leave(); });
    if (listening) return;
    listening = true;
    // Only the pointer's own moves count: a card that slides under a still pointer, as one opens, takes nothing.
    let x = -1;
    let y = -1;
    document.addEventListener('pointerover', (event) => {
      // Nor does one that a finding pointed at on the page brings by.
      if (!cards.size || performance.now() < quietUntil || event.pointerType === 'touch' || (event.clientX === x && event.clientY === y)) return;
      x = event.clientX;
      y = event.clientY;
      const c = cardOf(event);
      if (!c) { leave(); return; }
      const i = numberOf(event);
      if (seen === c && (i === undefined || i === c.peek)) { clearTimeout(wait); return; }
      aim(c, i);
    });
    document.addEventListener('pointermove', (event) => { x = event.clientX; y = event.clientY; });
    document.documentElement.addEventListener('pointerleave', () => { x = y = -1; leave(); });
    document.addEventListener('pointerdown', (event) => { if (menu && !event.target.closest('.menu, [data-a=menu]')) shut(); });
    document.addEventListener('keydown', (event) => { if (event.key === 'Escape') shut(true); });
    window.addEventListener('blur', () => shut());
  }

  return { render, leave, letGo, reveal, choose };
}, (() => {
  // The findings taken off a check's list, kept in this browser alone, and without the page's address or words: a hash of
  // the check, the page and the finding, with how far off it was. One now more than 1px from that is another finding. A
  // second hash has the finding by its `place` (content/content-script.js `placeOf`), and either will do: its selector can
  // change as the page loads.
  const KEY = 'removedFindings';
  const MOST = 2000;
  let all = []; // [hash, off, its place's hash]
  /** cyrb53 */
  function hash(text) {
    let a = 0xdeadbeef;
    let b = 0x41c6ce57;
    for (const c of text) { a = Math.imul(a ^ c.codePointAt(0), 2654435761); b = Math.imul(b ^ c.codePointAt(0), 1597334677); }
    a = Math.imul(a ^ (a >>> 16), 2246822507) ^ Math.imul(b ^ (b >>> 13), 3266489909);
    b = Math.imul(b ^ (b >>> 16), 2246822507) ^ Math.imul(a ^ (a >>> 13), 3266489909);
    return (4294967296 * (2097151 & b) + (a >>> 0)).toString(36);
  }
  const of = (check, url, id) => hash(JSON.stringify([check, ImpeccableReport.pageOf(url), id]));
  /** A finding as it is kept, and whether a kept one is it. */
  const entry = (check, url, { id, place, off = 0 }) => [of(check, url, id), off, ...(place ? [of(check, url, place)] : [])];
  const same = ([id, , place], [key, , at]) => key === id || (!!place && at === place);
  async function load() {
    try { const saved = (await chrome.storage.local.get(KEY))?.[KEY]; if (Array.isArray(saved)) all = saved; } catch { /* what is known here */ }
  }
  return {
    load,
    has(check, url, found) { const one = entry(check, url, found); return all.some((was) => same(one, was) && Math.abs(was[1] - one[1]) <= 1); },
    /** Takes `found` (`{ id, place, off }` each) off the list, or with `back` puts them on it again. */
    async set(check, url, found, back = false) {
      await load();
      for (const one of found.map((each) => entry(check, url, each))) all = [...all.filter((was) => !same(one, was)), ...(back ? [] : [one])];
      all = all.slice(-MOST);
      try { await chrome.storage.local.set({ [KEY]: all }); } catch { /* until the panel closes */ }
    },
  };
})());
