// The only code a journey runs in a page: the server names one of these and gives its arguments. Generated, outside
// this repository, from the functions the server's own browser runs, so the two read a page alike. Changes arrive as a
// whole new copy of this file and consent-rules.js, with HASH below: an edit by hand here is overwritten, and makes HASH
// untrue (docs/DEVELOP.md).

function clickByText(wanted, opts) {
  const clickable = 'a, button, [role="button"], [role="link"], [role="tab"], [role="slider"], [role="switch"], [role="checkbox"], [role="radio"], [role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"], [role="option"], [role="treeitem"], input:not([type="hidden"]), select, textarea, summary, label, [onclick], [tabindex]:not([tabindex="-1"])';
  const hoverable = `${clickable}, h1, h2, h3, h4, h5, h6, p, li, figure, figcaption, img, video, [aria-label], [title]`;
  const w = globalThis;
  const doc = w.document;
  const every = [], roots = [];
  const walk = (root) => {
    for (const el of Array.prototype.slice.call(root.querySelectorAll?.("*") ?? [])) {
      every.push(el);
      if (el.shadowRoot?.querySelectorAll) {
        roots.push(el.shadowRoot);
        walk(el.shadowRoot);
      }
    }
  };
  walk(doc);
  let order;
  const all = (sel) => {
    let found = Array.prototype.slice.call(doc.querySelectorAll(sel));
    if (roots.length === 0)
      return found;
    for (const root of roots)
      found = found.concat(Array.prototype.slice.call(root.querySelectorAll(sel)));
    order ??= new Map(every.map((el, i) => [el, i]));
    return found.sort((a, b) => order.get(a) - order.get(b));
  };
  const encloses = (a, b) => {
    if (!roots.length)
      return !!a?.contains?.(b);
    for (let n = b;n; n = n.assignedSlot ?? n.parentElement ?? n.getRootNode?.().host)
      if (n === a)
        return true;
    return false;
  };
  const hitAt = (el, x, y) => {
    const root = roots.length ? el.getRootNode?.() : undefined;
    return root?.host && root.elementFromPoint ? root.elementFromPoint(x, y) : doc.elementFromPoint ? doc.elementFromPoint(x, y) : null;
  };
  let active = doc.activeElement ?? null;
  while (active?.shadowRoot?.activeElement)
    active = active.shadowRoot.activeElement;
  const norm = (s) => s.normalize("NFKC").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").replace(/\s+/g, " ").trim();
  const stop = ["the", "a", "an", "button", "link", "in", "on", "header", "footer", "nav", "menu", "at", "top", "of", "to"];
  const carts = (x) => /^(?:baskets?|bags?|carts?|trolleys?)$/.test(x) ? "(?:baskets?|bags?|carts?|trolleys?)" : x;
  const modals = all(':modal, [role="dialog"][aria-modal="true"], [role="alertdialog"][aria-modal="true"]').filter((el) => {
    const modal = el.tagName.toLowerCase() === "dialog" || el.getAttribute("aria-modal") === "true" && /^(?:alert)?dialog$/.test(el.getAttribute("role") ?? "");
    const r = el.getBoundingClientRect();
    const style = typeof w.getComputedStyle === "function" ? w.getComputedStyle(el) : null;
    return modal && r.width >= 2 && r.height >= 2 && (!style || style.visibility !== "hidden" && style.display !== "none");
  });
  const focusedModals = modals.filter((el) => active && encloses(el, active));
  const modal = focusedModals[focusedModals.length - 1] ?? modals[modals.length - 1];
  let within = null;
  if (opts?.within) {
    try {
      const page = doc.querySelectorAll(opts.within), named = page.length ? Array.prototype.slice.call(page) : all(opts.within);
      within = named.length === 1 ? named[0] : null;
    } catch {
      within = null;
    }
  }
  if (modal)
    within = modal;
  const labelsOf = (el) => Array.prototype.slice.call(el.labels ?? []);
  const inside = (owner, hit) => {
    if (hit !== owner && !encloses(owner, hit))
      return false;
    const inner = opts?.any ? null : hit.closest?.(clickable);
    return !inner || inner === owner || inner === owner.control || !encloses(owner, inner);
  };
  const reach = (el) => {
    if (!doc.elementFromPoint)
      return null;
    const labels = labelsOf(el);
    for (const by of [el, ...labels]) {
      const boxes = [...Array.prototype.slice.call(by.getClientRects?.() ?? []), by.getBoundingClientRect()].filter((q) => q.width > 0 && q.height > 0);
      for (const q of boxes)
        for (const x of [q.left + q.width / 2, q.left + Math.min(8, q.width / 4)]) {
          const y = q.top + q.height / 2, hit = hitAt(el, x, y);
          if (hit && (inside(el, hit) || labels.some((l) => inside(l, hit))))
            return { x: Math.round(x), y: Math.round(y) };
        }
    }
    return null;
  };
  const usable = (el) => {
    if (el.getAttribute("disabled") !== null || el.getAttribute("aria-disabled") === "true")
      return false;
    const cs = typeof w.getComputedStyle === "function" ? w.getComputedStyle(el) : null;
    return !cs || cs.visibility !== "hidden" && cs.display !== "none" && cs.pointerEvents !== "none";
  };
  const off = (e) => {
    try {
      return typeof e.matches === "function" && e.matches(":disabled");
    } catch {
      return false;
    }
  };
  const nameOf = (el) => {
    const caption = el.tagName.toLowerCase() === "input" && /^(?:submit|reset|button)$/i.test(el.getAttribute("type") ?? "") ? el.value ?? "" : "";
    return ` ${norm(`${el.innerText || el.textContent || ""} ${el.getAttribute("aria-label") ?? ""} ${el.getAttribute("title") ?? ""} ${el.getAttribute("alt") ?? ""} ${caption} ${Array.prototype.map.call(el.labels ?? [], (l) => l.textContent ?? "").join(" ")}`)} `;
  };
  const aimAt = (el) => {
    const was = el.getBoundingClientRect();
    el.scrollIntoView({ block: "center", behavior: "instant" });
    const r = el.getBoundingClientRect();
    const target = { x: Math.round(r.left), y: Math.round(r.top), width: Math.round(r.width), height: Math.round(r.height) };
    const reached = reach(el);
    const point = reached ?? { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) };
    let covered;
    const hit = !reached ? hitAt(el, point.x, point.y) : null;
    const around = !!hit && encloses(hit, el);
    const stood = el.tagName.toLowerCase() === "label" ? el.control : el;
    const over = hit?.closest?.(clickable);
    const [sb, hb, look] = [stood?.getBoundingClientRect(), over?.getBoundingClientRect(), over ? w.getComputedStyle?.(over) : undefined];
    const opaque = (e) => /^(?:iframe|frame|object|embed|canvas|article|aside|blockquote|body|div|footer|h[1-6]|header|main|nav|p|section|span)$/i.test(e.tagName) || e.tagName.includes("-") || !!e.shadowRoot;
    const plain = (e) => !!e && /^(?:button|a|input)$/i.test(e.tagName) && (e.tagName.toLowerCase() !== "input" || /^(?:button|submit)$/i.test(e.getAttribute("type") ?? "")) && !opaque(e) && !Array.prototype.slice.call(e.querySelectorAll?.("*") ?? []).some(opaque);
    const standIn = plain(over) && (hit === over || !opaque(hit)) && !!stood?.disabled && /^(?:input|textarea)$/i.test(stood.tagName) && !!sb && !!hb && hb.width <= sb.width * 2.5 && hb.height <= sb.height * 3 && look?.visibility !== "hidden" && Number(look?.opacity ?? 1) > 0 && Math.abs(hb.left + hb.width / 2 - (sb.left + sb.width / 2)) <= hb.width / 2 && Math.abs(hb.top + hb.height / 2 - (sb.top + sb.height / 2)) <= hb.height / 2;
    if (hit && !around && !standIn && hit !== el && !el.contains?.(hit) && !labelsOf(el).some((owner) => inside(owner, hit))) {
      const cls = typeof hit.className === "string" ? hit.className.trim().split(/\s+/)[0] : "";
      covered = `${hit.tagName.toLowerCase()}${hit.id ? `#${hit.id}` : cls ? `.${cls}` : ""}`;
    }
    const landed = !covered ? hitAt(el, point.x, point.y) : null;
    if (landed && (/^(?:iframe|frame|object|embed|canvas)$/i.test(landed.tagName) || landed.tagName.includes("-") || !!landed.shadowRoot))
      covered = landed.tagName.toLowerCase();
    return { was, r, target, point, covered };
  };
  const choose = (sel, opt) => {
    sel.value = opt.value ?? norm(`${opt.textContent ?? ""}`);
    if (opt.selected === false)
      opt.selected = true;
    const Ev = w.Event;
    sel.dispatchEvent(new Ev("input", { bubbles: true, composed: true }));
    sel.dispatchEvent(new Ev("change", { bubbles: true }));
  };
  const holdsAll = (name, xs) => xs.every((x) => new RegExp(`(?:^| )${carts(x)}(?: |$)`).test(name));
  const readsAs = (el) => norm(`${el.innerText || el.textContent || ""} ${el.getAttribute("aria-label") ?? ""}`);
  const showing = (where) => {
    const parted = roots.flatMap((root) => Array.prototype.slice.call(root.querySelectorAll("*"))).filter((o) => !o.parentElement && !/^(?:style|script)$/i.test(o.tagName));
    const read = new Map;
    return (e) => {
      if (!read.has(e))
        read.set(e, holdsAll([e, ...parted.filter((o) => encloses(e, o))].map(readsAs).join(" "), where));
      return read.get(e);
    };
  };
  const partAround = (el, says) => {
    for (let a = el;a; a = a.assignedSlot ?? a.parentElement ?? a.getRootNode?.().host)
      if (says(a))
        return a;
    return;
  };
  const underIn = (part, says) => {
    const titles = all("h1, h2, h3, h4, h5, h6, legend").filter((t) => encloses(part, t)), title = titles.find(says);
    if (!title)
      return;
    const top = title.getBoundingClientRect().top, next = Math.min(...titles.filter((t) => t.tagName === title.tagName).map((t) => t.getBoundingClientRect().top).filter((y) => y > top));
    return (el) => {
      const y = el.getBoundingClientRect().bottom;
      return y > top && y <= next;
    };
  };
  const goesBy = (el) => `${nameOf(el)}${el.getAttribute("label") ?? ""}`;
  const boxOf = (el) => el && /^option$/i.test(el.tagName) ? el.closest?.("select") : el;
  const keep = (el) => {
    const box = boxOf(el) ?? el, says = showing(spot), place = spot.length > 0 ? partAround(box, says) : undefined;
    w.__impeccableCounted = { wanted, el, name: goesBy(el), inRegion: !!within && encloses(within, box), ...place ? { place, spot, titled: !!underIn(place, says)?.(box) } : {} };
    return { counted: true };
  };
  const stands = ({ place, spot: where = [], titled }, box) => {
    if (!place)
      return true;
    const says = showing(where);
    return every.indexOf(place) !== -1 && encloses(place, box) && says(place) && (!titled || !!underIn(place, says)?.(box));
  };
  if (opts?.again) {
    const kept = w.__impeccableCounted, el = kept?.el, box = boxOf(el), option = box !== el;
    const style = box && w.getComputedStyle?.(box), drawn = (e) => {
      const b = e.getBoundingClientRect();
      return b.width > 0 && b.height > 0;
    };
    if (!kept || !el || !box || kept.wanted !== wanted || every.indexOf(el) === -1 || kept.name !== goesBy(el) || (modal || kept.inRegion) && within?.contains && !encloses(within, box) || !stands(kept, box) || /^(?:hidden|collapse)$/.test(style?.visibility ?? "") || style?.display === "none" || ![box, ...labelsOf(box)].some(drawn) || option && (!usable(box) || off(box) || off(el)))
      return null;
    const { target, point, covered } = aimAt(box);
    if (!opts.locateOnly) {
      if (option)
        choose(box, el);
      else
        el.click();
    }
    return { clicked: norm(kept.name).slice(0, 60), exact: true, tag: el.tagName.toLowerCase(), href: el.closest?.("a[href]")?.getAttribute("href") ?? undefined, target, point, scrollY: Math.round(w.scrollY), counted: true, ...covered ? { covered } : {} };
  }
  const heard = norm(wanted).split(" ");
  const countOf = (x) => ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth"].indexOf(x) + 1 || (/^(?:[1-9]|10)(?:st|nd|rd|th)$/.test(x) ? parseInt(x, 10) : 0);
  const countAt = heard.findIndex((x) => countOf(x) > 0), [prevWord, nextWord] = [heard[countAt - 1], heard[countAt + 1]];
  const countNames = [prevWord && stop.indexOf(prevWord) === -1 ? `${prevWord} ${heard[countAt]}` : "", nextWord && stop.indexOf(nextWord) === -1 ? `${heard[countAt]} ${nextWord}` : ""].filter((pair) => pair !== "");
  const KIND = /^(?:buttons?|btns?|links?|checkbox(?:es)?|check|marks?|ticks?|tickbox(?:es)?|box(?:es)?|toggles?|switch(?:es)?|radios?|circles?|fields?|inputs?|tabs?|swatch(?:es)?|options?|choices?|icons?|sliders?|faders?|dropdowns?|selects?|lists?|cards?|tiles?|rows?|items?|headings?|headlines?|titles?|captions?|labels?|texts?|badges?|chips?|pills?|controls?|figures?|videos?|pictures?|images?|photos?|photographs?|avatars?|thumbnails?|portraits?|pics?)$/;
  const KINDS = [
    [/\b(?:buttons?|btn)\b/, 'button:not([role]), [role="button"], input[type="button"], input[type="submit"], input[type="reset"]'],
    [/\blinks?\b/, 'a[href]:not([role]), [role="link"]'],
    [/\btabs?\b/, '[role="tab"]'],
    [/\b(?:fields?|inputs?|text ?box(?:es)?)\b/, 'textarea, select, input:not([type="checkbox"]):not([type="radio"]):not([type="button"]):not([type="submit"]):not([type="reset"]):not([type="image"]):not([type="file"]):not([type="range"]):not([type="color"])'],
    [/\b(?:options?|choices?)\b/, 'option, [role="option"], [role="radio"], [role="menuitemradio"], input[type="radio"]'],
    [/\bradios?\b/, 'input[type="radio"], [role="radio"], [role="menuitemradio"]'],
    [/\b(?:checkbox(?:es)?|check ?marks?|ticks?|tick ?box(?:es)?|toggles?|switch(?:es)?)\b/, 'input[type="checkbox"], [role="checkbox"], [role="menuitemcheckbox"], [role="switch"], [aria-pressed]'],
    [/\b(?:dropdowns?|selects?)\b/, 'select, [role="combobox"]'],
    [/\b(?:sliders?|faders?)\b/, 'input[type="range"], [role="slider"]'],
    [/\b(?:headings?|headlines?|titles?)\b/, 'h1, h2, h3, h4, h5, h6, [role="heading"]'],
    [/\b(?:pictures?|images?|photos?|photographs?|avatars?|thumbnails?|portraits?|pics?)\b/, "img"]
  ];
  const kindsIn = (text) => KINDS.filter(([word]) => word.test(text)).map(([, of]) => of);
  const onlyKind = heard.every((x, i) => i === countAt || stop.indexOf(x) !== -1 || KIND.test(x));
  const SHAPE = /^(?:hamburger|burger|lines?|bars?|stripes?|icon|corner|top|right|left|upper|toggle|nav|navigation|three|two|open|close|mobile|header|small|with|and|or|its|that|has|like|near|beside|under|above|by|from|for|side)$/i;
  const plainWords = (xs) => xs.filter((x) => x !== "" && stop.indexOf(x) === -1);
  const inIt = (box, el) => box !== el && encloses(box, el);
  const placeIn = (xs) => plainWords(xs).filter((x) => !SHAPE.test(x) && !KIND.test(x) && !/^(?:next|pages?|lists?|sections?|panels?|toolbars?|sidebars?|grids?|tables?|forms?|columns?|screens?|views?|dialogs?|modals?|bottom|main|content|area|results?)$/.test(x));
  const placed = (pool, also = [], where = spot) => {
    if (where.length === 0)
      return pool;
    const says = showing(where), partOf = new Map;
    for (const el of [...pool, ...also]) {
      const part = partAround(el, says);
      if (part)
        partOf.set(el, part);
    }
    const parts = [...new Set(pool.flatMap((el) => partOf.get(el) ?? []))], smallerIn = (a) => also.flatMap((el) => partOf.get(el) ?? []).filter((b) => inIt(a, b));
    const links = also.length > 0 ? all(clickable).filter((el) => holdsAll(readsAs(el), where)) : [];
    const saysSo = (a, smaller) => holdsAll(norm(a.getAttribute("aria-label") ?? ""), where) || every.some((o) => inIt(a, o) && ![...links, ...smaller].some((b) => b === o || inIt(b, o) || inIt(o, b)) && holdsAll(readsAs(o), where));
    const inner = parts.filter((a) => !parts.some((b) => inIt(a, b)) && (smallerIn(a).length === 0 || saysSo(a, smallerIn(a))));
    const kept = pool.filter((el) => inner.indexOf(partOf.get(el)) !== -1);
    const under = inner.length === 1 ? underIn(inner[0], says) : undefined;
    return under ? kept.filter(under) : kept;
  };
  const inSight = (el) => {
    const b = el.getBoundingClientRect(), style = w.getComputedStyle?.(el);
    return b.width >= 2 && b.height >= 2 && style?.visibility !== "hidden" && (!within?.contains || within === el || encloses(within, el));
  };
  const namesCount = (el) => {
    const name = nameOf(el);
    return (countNames.some((pair) => name.indexOf(` ${pair} `) !== -1) || onlyKind && name === ` ${heard[countAt]} ` && kindsIn(heard.join(" ")).some((of) => el.matches?.(of))) && inSight(el);
  };
  const countIsName = () => {
    const pool = all(`${opts?.any ? hoverable : clickable}, img[alt]`), holding = pool.filter(namesCount);
    const inAt = heard.findIndex((x, i) => i > countAt + 1 && /^(?:for|under|in|inside|within|on|at|near)$/.test(x)), where = inAt === -1 ? [] : placeIn(heard.slice(inAt + 1));
    const others = plainWords(heard.slice(0, Math.max(inAt, 0)).filter((x, i) => i !== countAt && !KIND.test(x)));
    if (holding.length === 0 || where.length === 0 || others.length === 0)
      return holding.length > 0;
    const alike = pool.filter((el) => {
      const name = nameOf(el);
      return holdsAll(name.trim(), others) && plainWords(name.trim().split(" ")).every((x) => others.indexOf(x) !== -1) && inSight(el);
    });
    return placed(holding, alike, where).length > 0 || placed(alike, alike, where).length === 0;
  };
  const nth = countAt !== -1 && heard.some((x, i) => i !== countAt && !/^(?:the|a|an|in|on|at|of|to)$/.test(x)) && !countIsName() ? countOf(heard[countAt]) : 0;
  const spoken = nth ? heard.filter((_, i) => i !== countAt) : heard, nextTo = / (?:next to|beside) /.test(` ${spoken.join(" ")} `);
  const lookAt = spoken.findIndex((x, i) => i > 0 && /^(?:for|under|in|inside|within|on|of)$/.test(x) && spoken.slice(0, i).some((y) => stop.indexOf(y) === -1));
  const colour = (i) => (lookAt === -1 || i < lookAt) && /^(?:white|black|grey|gray|blue|red|green|yellow|orange|pink|purple|brown|beige|navy|silver|gold)$/.test(spoken[i]);
  const shownNames = spoken.some((_, i) => colour(i)) ? all(clickable).map((el) => ` ${norm(`${el.innerText ?? el.textContent ?? ""} ${el.getAttribute("aria-label") ?? ""}`)} `) : [];
  const looks = (i) => colour(i) && !(i + 1 < spoken.length && shownNames.some((n) => n.includes(` ${spoken[i]} ${spoken[i + 1]} `)));
  const lookOnly = /\b(?:buttons?|btn|icons?)\b/i.test(wanted) && !/\b(?:swatch(?:es)?|colou?rs?|options?|variants?|shades?)\b/i.test(wanted) && spoken.some((x, i) => !looks(i) && (lookAt === -1 || i < lookAt) && stop.indexOf(x) === -1 && !(nth && KIND.test(x)));
  const said = lookOnly ? spoken.map((x, i) => looks(i) ? "" : x) : spoken;
  const real = said.filter((x, i) => x !== "" && stop.indexOf(x) === -1 && !(x === "next" && said[i + 1] === "to"));
  const wantsBeside = nextTo || /\b(?:icons?|arrows?|carets?|chevrons?|plus|minus)\b/i.test(wanted);
  const wantsMenu = /\b(?:hamburger|burger|menu (?:button|icon|toggle)|nav(?:igation)? (?:toggle|button|icon|menu)|toggle navigation)\b/i.test(wanted);
  const words = real.length > 0 || wantsMenu ? real : spoken.filter((x) => !/^(?:the|a|an|in|on|at|of|to)$/.test(x));
  const placeOnly = new Set(lookAt === -1 ? [] : spoken.slice(lookAt + 1).filter((x) => said.indexOf(x) === -1 || said.indexOf(x) > lookAt));
  if (words.length === 0 && !wantsMenu)
    return null;
  const beside = (el) => {
    if (!wantsBeside || el.getAttribute("aria-label") || el.getAttribute("title"))
      return "";
    const r = el.getBoundingClientRect();
    if (r.width > 48 || r.height > 48 || el.querySelector?.('img[alt]:not([alt=""]), [aria-label], title'))
      return "";
    const gap = (b) => Math.max(0, b.left - r.left - r.width, r.left - b.left - b.width) + Math.max(0, b.top - r.bottom, r.top - b.bottom);
    return [el.previousElementSibling, el.nextElementSibling].filter((n) => !!n && (n.textContent ?? "").length <= 80).map((n) => ({ t: norm(n.innerText || n.textContent || ""), d: gap(n.getBoundingClientRect()) })).filter((n) => n.t && n.t.length <= 40).sort((a, b) => a.d - b.d)[0]?.t ?? "";
  };
  const informal = every.filter((el) => {
    const worded = !!(el.textContent || el.innerText || "").trim();
    if (!worded && !wantsBeside)
      return false;
    const style = w.getComputedStyle?.(el);
    if (style?.visibility === "hidden" || style?.display === "none")
      return false;
    return (typeof el.onclick === "function" || style?.cursor === "pointer" && (!el.parentElement || w.getComputedStyle?.(el.parentElement)?.cursor !== "pointer")) && (worded || !!beside(el));
  });
  const pane = (el) => {
    const box = el;
    return !opts?.any && typeof box.matches === "function" && !box.matches(clickable.replace(', [tabindex]:not([tabindex="-1"])', "")) && !!box.querySelector?.(clickable);
  };
  const semantic = all(opts?.any ? `${hoverable}${opts.files ? ", div, section" : ""}` : clickable).filter((el) => !pane(el));
  const visible = [...new Set([...semantic, ...informal])].filter((el) => {
    const style = w.getComputedStyle?.(el);
    return (!modal || encloses(modal, el)) && style?.visibility !== "hidden" && style?.visibility !== "collapse" && style?.display !== "none";
  });
  const carries = (el) => [el.getAttribute("aria-label") ?? "", el.innerText || el.textContent || ""].some((n) => norm(n) === words.join(" "));
  const distinct = (pool) => pool.filter((el) => !informal.includes(el) || !pool.some((child) => {
    if (child === el || !encloses(el, child) || norm(child.innerText || child.textContent || "") !== norm(el.innerText || el.textContent || ""))
      return false;
    if (carries(el) && !carries(child))
      return false;
    const rect = child.getBoundingClientRect();
    return rect.width >= 2 && rect.height >= 2 && !!reach(child);
  }));
  const candidates = distinct(visible);
  let best = null;
  const asked = words.join(" ");
  const fullyNamed = candidates.some((el) => {
    if (within?.contains && !encloses(within, el) && within !== el)
      return false;
    const r = el.getBoundingClientRect();
    return r.width >= 2 && r.height >= 2 && (norm(el.innerText || el.textContent || "") === asked || norm(el.getAttribute("aria-label") ?? "") === asked);
  });
  const requestedName = (el) => {
    const role = el.getAttribute("role");
    const check = role === "switch" || role === "checkbox" || el.tagName.toLowerCase() === "input" && el.getAttribute("type") === "checkbox";
    return check && !fullyNamed ? asked.replace(/ (?:toggle|switch|checkbox)$/, "") || asked : asked;
  };
  const named = [];
  const partly = [];
  const isSlider = (el) => el.tagName.toLowerCase() === "input" && el.getAttribute("type") === "range" || el.getAttribute("role") === "slider";
  const wantsButton = /\b(?:buttons?|btn)\b/i.test(wanted);
  const wantsTick = /\b(?:circles?|checkbox(?:es)?|check ?marks?|ticks?|tick ?box(?:es)?|radio(?: button)?s?)\b/i.test(wanted);
  const isTick = (el) => /^(?:checkbox|radio|switch|menuitemcheckbox|menuitemradio)$/.test(el.getAttribute("role") ?? "") || el.tagName.toLowerCase() === "input" && /^(?:checkbox|radio)$/.test(el.getAttribute("type") ?? "");
  const wantsSwatch = /\b(?:swatch(?:es)?|colou?r (?:option|choice|dot|circle)s?)\b/i.test(wanted);
  const isChoice = (el) => /^(?:radio|option|menuitemradio)$/.test(el.getAttribute("role") ?? "") || el.tagName.toLowerCase() === "input" && el.getAttribute("type") === "radio" && el.getBoundingClientRect().width >= 2 || !/^(?:label|input)$/.test(el.tagName.toLowerCase()) && el.closest?.("label")?.control?.getAttribute("type") === "radio";
  const rowOf = (el) => {
    if (norm(`${el.innerText || el.textContent || ""}`) || isTick(el) && !wantsTick)
      return "";
    const row = el.closest?.('li, tr, [role="row"], [role="listitem"], [role="option"], [role="treeitem"]');
    const words = row ? norm(row.innerText || row.textContent || "") : beside(el);
    return words.length <= 200 ? words : "";
  };
  const wantsIcon = /\bicons?\b/i.test(wanted);
  const isButton = (el) => {
    const tag = el.tagName.toLowerCase();
    return tag === "button" || el.getAttribute("role") === "button" || tag === "input" && /^(?:button|submit|reset)$/i.test(el.getAttribute("type") ?? "");
  };
  const entry = (e) => !!e && (e.tagName.toLowerCase() === "textarea" || e.tagName.toLowerCase() === "input" && !/^(?:checkbox|radio|button|submit|reset|image|file|range|color)$/i.test(e.getAttribute("type") ?? ""));
  const ownerOf = (e) => !e ? null : e.form !== undefined ? e.form : e.closest?.("form") ?? null;
  const formOf = (f) => {
    const form = ownerOf(f);
    return form && !form.querySelector?.('main, header, [role="main"], [role="banner"]') ? form : null;
  };
  const asksSubmit = wantsButton || wantsIcon;
  const typing = asksSubmit && entry(active) ? formOf(active) : null;
  const submitIn = (form, e) => !!form && ownerOf(e) === form && (e.tagName.toLowerCase() === "button" ? /^(?:submit)?$/i.test(e.getAttribute("type") ?? "") : e.tagName.toLowerCase() === "input" && /^(?:submit|image)$/i.test(e.getAttribute("type") ?? ""));
  const sends = (e) => submitIn(typing, e);
  const nextAt = spoken.findIndex((x, i) => x === "next" && spoken[i + 1] === "to" || x === "beside");
  const after = nextAt === -1 ? [] : spoken.slice(nextAt + (spoken[nextAt] === "next" ? 2 : 1)), upTo = after.findIndex((x) => /^(?:in|inside|within|on|under|of|for)$/.test(x));
  const anchor = (upTo === -1 ? after : after.slice(0, upTo)).filter((x) => stop.indexOf(x) === -1 && !SHAPE.test(x) && !/^(?:box|field|input|bar)$/.test(x));
  const holds = (f) => ` ${norm(`${f.value ?? ""} ${f.getAttribute("aria-label") ?? ""} ${f.getAttribute("title") ?? ""} ${f.getAttribute("placeholder") ?? ""} ${Array.prototype.map.call(f.labels ?? [], (l) => l.textContent ?? "").join(" ")}`)} `;
  const boxes = anchor.length === 0 || !asksSubmit ? [] : all("input, textarea").filter((f) => {
    const b = f.getBoundingClientRect();
    return entry(f) && !/password/i.test(`${f.getAttribute("type") ?? ""} ${f.getAttribute("autocomplete") ?? ""}`) && !/(?:^|\s)(?:cc-|one-time-code)/.test(f.getAttribute("autocomplete") ?? "") && b.width > 0 && b.height > 0 && anchor.every((x) => holds(f).indexOf(` ${x} `) !== -1);
  });
  const box = boxes.length === 1 ? boxes[0].getBoundingClientRect() : null;
  const gap = (b) => !box ? 0 : Math.max(0, b.left - box.left - box.width, box.left - b.left - b.width) + Math.max(0, b.top - box.bottom, box.top - b.bottom);
  const buttons = box ? candidates.filter((el) => {
    const b = el.getBoundingClientRect();
    return isButton(el) && b.width >= 2 && b.height >= 2;
  }) : [];
  const before = nextAt === -1 ? [] : spoken.slice(0, nextAt).filter((x) => stop.indexOf(x) === -1 && !SHAPE.test(x));
  const shows = (el) => ` ${norm(`${el.innerText || el.textContent || ""} ${el.getAttribute("aria-label") ?? ""} ${el.getAttribute("title") ?? ""} ${el.value ?? ""}`)} `;
  const far = (el) => gap(el.getBoundingClientRect());
  const nearest = (pool) => pool.reduce((a, el) => !a || far(el) < far(a) ? el : a, null);
  const naming = (el) => before.filter((x) => shows(el).indexOf(` ${x} `) !== -1).length;
  const bestNaming = Math.max(0, ...buttons.map(naming));
  const namedBeside = bestNaming > 0 ? nearest(buttons.filter((el) => naming(el) === bestNaming)) : null;
  const others = box ? candidates.filter((el) => el !== boxes[0] && !labelsOf(boxes[0]).includes(el) && el.getBoundingClientRect().width >= 2) : [];
  const boxSubmit = nearest(others.filter((el) => submitIn(formOf(boxes[0]), el)));
  const besideTarget = namedBeside ?? (boxSubmit && others.every((el) => el === boxSubmit || far(el) > far(boxSubmit)) ? boxSubmit : null);
  const sectioning = 'main, article, aside, nav, section, [role="main"]';
  let outerBars;
  const outerBar = (tag) => (outerBars ??= new Set(Array.prototype.slice.call(doc.querySelectorAll("header, footer")).filter((b) => !b.closest?.(sectioning)).map((b) => b.tagName.toLowerCase()))).has(tag);
  const wantsSlider = !!opts?.drag && /\b(?:sliders?|faders?|crossfaders?|scrubbers?|range (?:input|control|slider)s?)\b/i.test(wanted);
  const sectionOfPage = (el) => {
    if (el.getAttribute("role") === "tab" || !!el.closest?.('[role="tablist"]'))
      return true;
    const href = el.tagName.toLowerCase() === "a" ? el.getAttribute("href") : null;
    if (!href || !w.location?.href)
      return false;
    let here;
    let to;
    try {
      here = new URL(w.location.href);
      to = new URL(href, here);
    } catch {
      return false;
    }
    if (to.origin !== here.origin)
      return false;
    const path = (u) => u.pathname.replace(/\/+$/, "");
    return path(to) === path(here) && (to.search !== "" || to.search !== here.search) || path(here) !== "" && path(to).indexOf(`${path(here)}/`) === 0;
  };
  const cardTexts = new Map;
  const scored = new Map;
  const fieldOf = (el) => el.tagName.toLowerCase() === "label" ? el.control ?? el : el;
  const unlisted = (el, name) => {
    const list = fieldOf(el);
    return list.tagName.toLowerCase() === "select" ? ` ${name} `.replace(` ${norm(list.innerText || list.textContent || "")} `, " ").trim() : name;
  };
  for (const el of candidates) {
    const asked = requestedName(el);
    const rect = el.getBoundingClientRect();
    if ((rect.width < 2 || rect.height < 2) && !(el.tagName.toLowerCase() === "input" && /^(?:checkbox|radio)$/.test(el.getAttribute("type") ?? "") && (rect.width > 0 && rect.height > 0 || labelsOf(el).some((l) => {
      const b = l.getBoundingClientRect();
      return b.width >= 2 && b.height >= 2;
    }))))
      continue;
    const label = norm(`${el.innerText || el.textContent || ""}`) || norm(el.getAttribute("aria-label") ?? "") || (el.tagName.toLowerCase() === "img" ? norm(el.getAttribute("alt") ?? "") : "");
    const labelled = Array.prototype.map.call(el.labels ?? [], (l) => l.innerText || l.textContent || "").join(" ");
    const row = rowOf(el), text = norm(`${label} ${el.getAttribute("aria-label") ?? ""} ${el.getAttribute("title") ?? ""} ${/^password$/i.test(el.getAttribute("type") ?? "") || el.getAttribute("data-impeccable-secret-field") !== null || el.getAttribute("data-impeccable-secret-maybe") !== null || /(?:^|\s)(?:cc-\S*|one-time-code|current-password|new-password)(?=\s|$)/i.test(el.getAttribute("autocomplete") ?? "") || el.tagName === "INPUT" && !/^(?:checkbox|radio|button|submit|hidden|file|range|color|image|reset|date|datetime-local|month|time|week)$/i.test(el.getAttribute("type") ?? "") && ["name", "id", "placeholder", "aria-label"].some((a) => /passw|pwd/i.test(el.getAttribute(a) ?? "")) ? "" : el.value ?? ""} ${row} ${labelled}`);
    if (!text)
      continue;
    let score = 0;
    let chrome = false;
    const ownText = entry(el) && el === active && !el.readOnly ? norm(`${label} ${el.getAttribute("aria-label") ?? ""} ${el.getAttribute("title") ?? ""} ${row} ${labelled}`) : text;
    for (const x of words) {
      const at = new RegExp(`(?:^|\\s)${carts(x)}(?:\\s|$)`);
      if (at.test(text))
        score += placeOnly.has(x) || !at.test(ownText) ? 0.5 : 1;
    }
    if (el === besideTarget)
      score += 2;
    if (score === 0)
      continue;
    const nameWords = label.split(" ").filter((x) => stop.indexOf(x) === -1), extra = words.filter((x) => !SHAPE.test(x) && ` ${text} `.indexOf(` ${x} `) === -1);
    const card = nameWords.length > 0 && extra.length > 0 && nameWords.every((x) => words.indexOf(x) !== -1) ? el.closest?.('li, article, tr, [role="listitem"], [role="row"], [role="article"]') : null;
    if (card && !cardTexts.has(card))
      cardTexts.set(card, (card.textContent ?? "").length <= 600 ? norm(card.innerText || card.textContent || "") : "");
    const cardText = card ? cardTexts.get(card) : "";
    if (cardText.length <= 300) {
      for (const x of extra)
        if (` ${cardText} `.indexOf(` ${x} `) !== -1)
          score += 1;
    }
    if (within && within.contains && encloses(within, el))
      score += 3;
    if (el.closest && !sectionOfPage(el)) {
      let bar = el.closest("header, footer");
      while (bar && bar.closest?.(sectioning) && outerBar(bar.tagName.toLowerCase()))
        bar = bar.parentElement?.closest?.("header, footer") ?? null;
      const inChrome = !!bar || !!el.closest('[role="banner"], [role="contentinfo"]');
      const inSiteNav = !!el.closest('nav, [role="navigation"]') && !el.closest('main, aside, article, section, [role="main"], [role="complementary"]');
      if (inChrome || inSiteNav)
        score -= 1;
      chrome = inChrome || inSiteNav;
    }
    const ariaWhole = label !== asked && norm(el.getAttribute("aria-label") ?? "") === asked;
    if (label === asked || ariaWhole)
      score += 4;
    else if (` ${label} `.indexOf(` ${asked} `) !== -1)
      score += 2;
    else if (text === asked)
      score += 2;
    if (wantsSlider && isSlider(el))
      score += 2;
    if (wantsButton && isButton(el) || wantsIcon && !norm(`${el.innerText || el.textContent || ""}`) || wantsTick && isTick(el) || wantsSwatch && isChoice(el))
      score += 1.5;
    if (wantsButton && entry(el.tagName.toLowerCase() === "label" ? el.control : el))
      score -= 1.5;
    const inView = rect.bottom > 0 && rect.top < w.innerHeight;
    if (inView)
      score += 0.5;
    if (row && text === row)
      score += wantsBeside ? 0.25 : -0.25;
    const inViewBoth = inView && (typeof w.innerWidth !== "number" || rect.left + rect.width > 0 && rect.left < w.innerWidth);
    const name = label || norm(labelled) || text, own = { el, score, text: name.slice(0, 60), size: name.length };
    const captioned = el.tagName.toLowerCase() === "input" && /^(?:submit|reset|button)$/i.test(el.getAttribute("type") ?? "");
    scored.set(el, { own, label: ariaWhole ? asked : label, names: [unlisted(el, label), norm(el.getAttribute("aria-label") ?? ""), unlisted(el, norm(labelled)), captioned ? norm(el.value ?? "") : "", label || labelled ? "" : row || norm(el.getAttribute("title") ?? "")].filter(Boolean) });
    if (label.replace(/^(?:step )?\d+ /, "") === asked || norm(el.getAttribute("aria-label") ?? "") === asked || captioned && norm(el.value ?? "") === asked)
      named.push({ ...own, inView: inViewBoth, chrome, leads: true });
    else if (` ${label} `.indexOf(` ${asked} `) !== -1)
      partly.push({ ...own, inView: inViewBoth, chrome, leads: `${label} `.indexOf(`${asked} `) === 0 });
    if (!best || score > best.score || score === best.score && own.size < (best.size ?? best.text.length))
      best = own;
  }
  let several = 0;
  let by;
  let ambiguous = false;
  let alikeEls = [];
  const rivals = named.length > 1 && best && named.some((n) => n.el === best.el) ? named : named.length === 0 && partly.length > 1 && best && partly.some((n) => n.el === best.el) ? partly : null;
  if (rivals) {
    several = rivals.length;
    alikeEls = rivals.map((n) => n.el);
    let pool = rivals;
    const narrow = (keep, why) => {
      if (pool.length < 2)
        return;
      const kept = pool.filter(keep);
      if (kept.length > 0 && kept.length < pool.length) {
        pool = kept;
        by = why;
      }
    };
    if (within)
      narrow((n) => !!within.contains && encloses(within, n.el), "surface");
    narrow((n) => sends(n.el), "form");
    narrow((n) => n.inView, "view");
    narrow((n) => n.inView && !!reach(n.el), "reachable");
    narrow((n) => !n.chrome, "page");
    narrow((n) => n.leads, "leads");
    if (pool.length > 1)
      ambiguous = true;
    best = pool.reduce((a, n) => n.score > a.score || n.score === a.score && n.text.length < a.text.length ? n : a);
  }
  const prep = lookAt;
  const tail = prep === -1 ? [] : spoken.slice(prep + 1).filter((x) => stop.indexOf(x) === -1 && !SHAPE.test(x));
  const head = (prep === -1 ? said : said.slice(0, prep)).filter((x) => x !== "" && stop.indexOf(x) === -1 && !SHAPE.test(x));
  const hits = (label) => head.filter((x) => new RegExp(`(?:^|\\s)${carts(x)}(?:\\s|$)`).test(label)).join(" ");
  const bestLabel = best && scored.has(best.el) ? scored.get(best.el).label : "", bestHits = bestLabel ? hits(bestLabel) : "";
  const partial = bestHits.split(" ").length < head.length;
  const sort = bestHits ? tail.length > 0 || several === 0 ? bestHits : "" : tail.length > 0 ? [...scored.values()].map((s) => hits(s.label)).reduce((a, h) => h && (!a || h.split(" ").length > a.split(" ").length) ? h : a, "") : "";
  const kin = sort ? [...scored].filter(([el, s]) => hits(s.label) === sort && (tail.length > 0 || partial || s.label === bestLabel) && (!within?.contains || encloses(within, el))) : [];
  if (kin.length > 1) {
    const holds = new Map;
    for (const [el] of kin)
      for (let a = el.parentElement;a; a = a.parentElement)
        holds.set(a, (holds.get(a) ?? 0) + 1);
    const shownOn = (card) => {
      let t = ` ${norm(card.innerText || card.textContent || "")} `;
      for (const d of Array.prototype.slice.call(card.querySelectorAll?.("*") ?? [])) {
        const b = d.getBoundingClientRect(), dt = norm(d.textContent ?? "");
        if (dt && (b.width <= 1 || b.height <= 1))
          t = t.replace(` ${dt} `, " ");
      }
      return t;
    };
    const told = kin.map(([el, s]) => {
      let card = el;
      while (card.parentElement && holds.get(card.parentElement) === 1)
        card = card.parentElement;
      const seen = tail.length ? `${shownOn(card)}${s.label} ` : "";
      return { own: s.own, n: tail.filter((x) => seen.indexOf(` ${x} `) !== -1).length };
    });
    const most = Math.max(...told.map((t) => t.n)), top = told.filter((t) => t.n === most);
    several = kin.length;
    alikeEls = kin.map(([el]) => el);
    if (most > 0 && top.length === 1) {
      best = top[0].own;
      by = "card";
      ambiguous = false;
    } else {
      ambiguous = true;
      if (most > 0 && !top.some((t) => t.own.el === best.el))
        best = top[0].own;
    }
    const sent = kin.filter(([el]) => sends(el));
    if (ambiguous && sent.length === 1 && sent[0][0] === best.el) {
      by = "form";
      ambiguous = false;
    }
  }
  const ASKING = /^(?:ones?|click|press|tap|hover|over|choose|pick|that|says|saying|labell?ed|called|named|with|two|three|four|five|six|same|both|these|those|this|identical|matching|visible)$/;
  const spotAt = spoken.findIndex((x, i) => i > 0 && /^(?:for|under|in|inside|within|on|at|near)$/.test(x) && plainWords(spoken.slice(0, i)).length > 0 || i === nextAt);
  const head0 = plainWords(spotAt === -1 ? spoken : spoken.slice(0, spotAt)), nameWords0 = head0.filter((x) => !KIND.test(x) && !ASKING.test(x)), asksKinds = kindsIn((spotAt === -1 ? spoken : spoken.slice(0, spotAt)).join(" "));
  const LOOK = /^(?:white|black|grey|gray|blue|red|green|yellow|orange|pink|purple|brown|beige|navy|silver|gold|big|large|small|little|main|primary|secondary|round)$/;
  const spot = spotAt === -1 ? [] : placeIn(spoken.slice(spotAt + 1));
  const unlooked = nameWords0.filter((x) => !LOOK.test(x)), least = unlooked.length > 0 ? unlooked : nameWords0;
  const inOrder = (items, at) => {
    const lines = [];
    for (const { t, r } of items.map((t) => ({ t, r: at(t) })).sort((a, b) => a.r.top - b.r.top)) {
      const line = lines[lines.length - 1];
      if (line && Math.min(line.r.bottom, r.bottom) - Math.max(line.r.top, r.top) > Math.min(line.r.height, r.height) / 2)
        [line.r] = [r.height < line.r.height ? r : line.r, line.row.push({ t, r })];
      else
        lines.push({ r, row: [{ t, r }] });
    }
    return lines.flatMap(({ row }) => row.sort((a, b) => a.r.left - b.r.left).map(({ t }) => t));
  };
  const goes = (el) => el.closest?.("a[href]")?.getAttribute("href") ?? undefined, cardOf = (el) => el.closest?.('li, article, tr, [role="listitem"], [role="row"]') ?? null;
  const things = (pool) => {
    const groups = [], boxed = (el) => pool.some((o) => inIt(el, o));
    for (const el of [...pool.filter((o) => !boxed(o)), ...pool.filter(boxed).reverse()]) {
      const mine = groups.filter((g) => g.some((o) => fieldOf(o) === fieldOf(el) || !!cardOf(el) && cardOf(o) === cardOf(el) && !!goes(el) && goes(o) === goes(el)));
      const held = groups.filter((g) => mine.indexOf(g) === -1 && g.some((o) => inIt(el, o))), text = norm(el.innerText || el.textContent || "");
      const names = held.length > 1 ? [text] : scored.get(el)?.names ?? [];
      const same = held.length > 0 && held.every((g) => g.some((o) => scored.get(o)?.names.some((n) => names.includes(n))));
      if (mine.length === 0 && held.length > 0 && !same) {
        if (fieldOf(el) !== el)
          groups.push([el]);
        continue;
      }
      const joined = [...mine, ...same ? held : []];
      for (const g of joined)
        groups.splice(groups.indexOf(g), 1);
      groups.push([...joined.flat(), el]);
    }
    return groups;
  };
  const nthOf = (groups) => {
    const drawn = (b) => b.width >= 2 && b.height >= 2;
    const at = (g) => {
      const all = [...g, ...g.flatMap(labelsOf)].map((el) => (/^option$/i.test(el.tagName) ? el.closest?.("select") ?? el : el).getBoundingClientRect());
      return all.find(drawn) ?? all[0];
    };
    const laid = inOrder(groups, at), seen = laid.filter((g) => {
      const r = at(g);
      return r.bottom > 0 && r.top < w.innerHeight && (typeof w.innerWidth !== "number" || r.left + r.width > 0 && r.left < w.innerWidth);
    });
    return (seen.length >= nth ? seen : laid)[nth - 1]?.reduce((a, el) => (scored.get(el)?.own.score ?? 0) > (scored.get(a)?.own.score ?? 0) ? el : a);
  };
  const isRadio = (el) => /radio$/.test(el.getAttribute("role") ?? "") || el.getAttribute("type") === "radio";
  const tickAsked = (el) => isTick(el) && (/\bradio/i.test(wanted) ? isRadio(el) : !/\bcheck ?box/i.test(wanted) || !isRadio(el)) || !isTick(el) && (el.getAttribute("aria-pressed") !== null || !opts?.any && informal.includes(el) && !/^(?:a|button|input|label)$/i.test(el.tagName));
  const wide = kindsIn("button field option");
  const loosely = [[wide[0], 'a[href], button, summary, input[type="radio"], [role="radio"]'], [kindsIn("link")[0], "a[href]"], [wide[1], 'input, select, textarea, [role="combobox"]'], [wide[2], 'button, input, [role]:not([role="link"])'], [kindsIn("dropdown")[0], "[aria-haspopup], [aria-expanded], summary"], [kindsIn("picture")[0], 'a:empty, button:empty, [role="img"]']];
  const ofKind = (groups, key) => {
    const asks = kindsIn((spotAt === -1 ? spoken : spoken.slice(0, spotAt)).filter((x) => key.split(" ").indexOf(x) === -1).join(" "));
    const fine = asks.filter((of) => wide.indexOf(of) === -1).map((of) => (el) => !!el.matches?.(of)), isOf = [...fine, ...wantsSwatch ? [isChoice] : []];
    let kept = groups, narrowed = false;
    for (const of of isOf) {
      const some = kept.filter((g) => g.some((el) => of(fieldOf(el))));
      if (some.length > 0)
        [kept, narrowed] = [some, true];
    }
    if (!narrowed)
      for (const of of wide.filter((x) => asks.indexOf(x) !== -1)) {
        const some = kept.filter((g) => g.some((el) => fieldOf(el).matches?.(of)));
        if (some.length > 0)
          [kept, narrowed] = [some, true];
      }
    return narrowed || asks.length === 0 ? kept : kept.filter((g) => g.some((el) => asks.some((of) => fieldOf(el).closest?.([of, ...loosely.filter(([x]) => x === of).map(([, as]) => as)].join(", ")))) || !g.some((el) => KINDS.some(([, of]) => fieldOf(el).matches?.(of))));
  };
  const layer = (el) => /^(?:img|video)$/i.test(el.tagName) ? "picture" : el.matches?.(clickable) || informal.includes(el) ? "control" : "text";
  const countedControl = () => {
    if (besideTarget && holdsAll(shows(besideTarget), least))
      return nth === 1 ? besideTarget : undefined;
    const inRegion = [...scored.keys()].filter((el) => !within?.contains || encloses(within, el));
    const whole = plainWords(spoken).join(" ") || words.join(" "), keys = [whole, whole.replace(/^step (?=\d)/, ""), head0.join(" "), nameWords0.join(" "), unlooked.join(" ")];
    const tiers = [...keys.map((key) => [(n) => key !== "" && [n, n.replace(/^(?:step )?\d+ /, "")].some((x) => (plainWords(x.split(" ")).join(" ") || x) === key), key === whole, key]), [(n) => holdsAll(n, least) && (least.length > 0 || nextAt !== -1), false, ""]];
    const mayMean = spot.length > 0 ? inRegion.filter((el) => scored.get(el).names.some((n) => tiers.some(([fits]) => fits(n)))) : [];
    for (const [fits, full, key] of tiers) {
      let groups = things(inRegion.filter((el) => scored.get(el).names.some(fits)));
      if (!full) {
        const there = placed(groups.map((g) => g[0]), mayMean);
        groups = groups.filter((g) => there.indexOf(g[0]) !== -1);
      }
      if (wantsTick && !(full && spoken.some((x) => KIND.test(x))))
        groups = groups.filter((g) => g.some((el) => tickAsked(fieldOf(el))));
      groups = ofKind(groups, key);
      if (opts?.any && best) {
        const as = layer(best.el), some = groups.filter((g) => g.some((el) => layer(el) === as));
        if (some.length > 0)
          groups = some;
      }
      if (groups.length === 0)
        continue;
      return nthOf(groups);
    }
    return;
  };
  let settled = false;
  let one = false;
  if (wantsMenu && (!best || words.every((x) => SHAPE.test(x)))) {
    const menuLike = /(?:menu|nav|navigation|hamburger|burger)/i;
    const all = candidates.filter((el) => {
      const tag = el.tagName.toLowerCase();
      if (tag !== "button" && el.getAttribute("role") !== "button")
        return false;
      const said = `${el.getAttribute("aria-label") ?? ""} ${el.getAttribute("aria-controls") ?? ""} ${el.getAttribute("title") ?? ""} ${typeof el.className === "string" ? el.className : ""} ${el.id ?? ""}`;
      const own = norm(el.textContent ?? ""), icon = !!el.querySelector?.("svg, img");
      if (!menuLike.test(said) && !(nth && /^(?:menu|navigation)$/.test(own)) && !(icon && own.length <= 40 && /\b(?:menu|nav|navigation|hamburger|burger)\b/.test(own)))
        return false;
      const rect = el.getBoundingClientRect();
      return rect.width >= 2 && rect.height >= 2 && usable(el) && (nth > 0 || rect.bottom > 0 && rect.top < w.innerHeight) && (!within || !within.contains || encloses(within, el));
    });
    const inHeader = all.filter((el) => !!el.closest && !!el.closest('header, [role="banner"]'));
    const taken = nth ? nthOf(placed(all).map((el) => [el])) : undefined, menus = nth ? taken ? [taken] : [] : inHeader.length === 1 ? inHeader : all;
    if (nth && all.length > 0)
      [best, settled] = [null, true];
    if (menus.length === 1) {
      const m = menus[0];
      const name = norm(m.getAttribute("aria-label") ?? "") || norm(m.getAttribute("title") ?? "") || norm(`${m.innerText || m.textContent || ""}`) || "menu";
      best = { el: m, score: 0, text: name.slice(0, 60) };
      one = "menu";
    }
  }
  if (wantsSlider) {
    const sliders = all('input[type="range"], [role="slider"]').filter((el) => {
      const rect = el.getBoundingClientRect();
      return rect.width >= 2 && rect.height >= 2 && usable(el) && (!within || !within.contains || encloses(within, el));
    });
    const vw = typeof w.innerWidth === "number" ? w.innerWidth : Number.POSITIVE_INFINITY;
    const inView = sliders.filter((el) => {
      const rect = el.getBoundingClientRect();
      return rect.bottom > 0 && rect.top < w.innerHeight && rect.left + rect.width > 0 && rect.left < vw;
    });
    const taken = nth && nameWords0.length === 0 ? nthOf(placed(sliders).map((el) => [el])) : undefined;
    const pool = nth ? taken ? [taken, "page"] : null : sliders.length === 1 ? [sliders[0], "page"] : inView.length === 1 ? [inView[0], "view"] : null;
    if (pool && (!best || !isSlider(best.el) && best.score < 4)) {
      const [s, how] = pool;
      const name = norm(s.getAttribute("aria-label") ?? "") || norm(s.getAttribute("title") ?? "") || norm(`${s.innerText || s.textContent || ""}`) || "slider";
      best = { el: s, score: 0, text: name.slice(0, 60) };
      [one, settled] = [how, true];
    }
  }
  const choice = kindsIn("option")[0], asChoice = (g) => g.some((el) => fieldOf(el).matches?.(choice));
  const soNamed = nth ? things([...scored].filter(([el, s]) => !/^(?:select|option)$/i.test(fieldOf(el).tagName) && (!within?.contains || encloses(within, el)) && s.names.some((n) => n === asked || [head0, nameWords0].some((xs) => xs.length > 0 && plainWords(n.split(" ")).join(" ") === xs.join(" ")))).map(([el]) => el)) : [];
  const otherKinds = asksKinds.filter((of) => !/^(?:option|select)\b/.test(of)), literal = (n) => n === asked || plainWords(n.split(" ")).join(" ") === head0.join(" ");
  const optionless = () => placed(soNamed.filter((g) => !asChoice(g) && (!asksKinds.length || otherKinds.length > 0 && g.some((el) => scored.get(el).names.some(literal)))).map((g) => g[0])).length > 0 || soNamed.some((g) => g.some((el) => otherKinds.some((of) => fieldOf(el).matches?.(of)))) || !!opts?.any && otherKinds.indexOf("img") !== -1 && candidates.some((el) => el.tagName.toLowerCase() === "img" && (!within?.contains || encloses(within, el)));
  if (!opts?.drag && !(nth ? optionless() : best && best.text === asked)) {
    const holders = [], called = nth ? [asked, head0.join(" "), /\b(?:options?|choices?)\b/i.test(wanted) ? nameWords0.join(" ") : ""].filter(Boolean) : [asked];
    for (const sel of all("select")) {
      if (sel.tagName.toLowerCase() !== "select" || typeof sel.querySelectorAll !== "function")
        continue;
      const rect = sel.getBoundingClientRect();
      if (rect.width < 2 || rect.height < 2 || !usable(sel) || off(sel) || within && within.contains && !encloses(within, sel))
        continue;
      const options = Array.prototype.slice.call(sel.querySelectorAll("option"));
      const fit = options.filter((o) => o.getAttribute("disabled") === null && !off(o) && called.some((name) => norm(`${o.textContent ?? ""}`) === name || norm(o.getAttribute("label") ?? "") === name) && (!nth || otherKinds.every((of) => kindsIn(norm(`${o.textContent ?? ""} ${o.getAttribute("label") ?? ""}`)).indexOf(of) !== -1)));
      for (const opt of nth ? fit : fit.slice(0, 1))
        holders.push({ sel, opt });
    }
    if (nth && holders.length > 0) {
      const pool = [...soNamed.filter(asChoice), ...holders.map(({ opt }) => [opt])], from = (g) => holders.find(({ opt }) => opt === g[0])?.sel ?? g[0], there = placed([...new Set(pool.map(from))]);
      const taken = nthOf(pool.filter((g) => there.indexOf(from(g)) !== -1));
      if (!taken && there.length > 0 && !otherKinds.length)
        return null;
      holders.splice(0, holders.length, ...holders.filter(({ opt }) => opt === taken));
      if (taken && holders.length === 0)
        [best, settled] = [scored.get(taken)?.own ?? { el: taken, score: 0, text: readsAs(taken).slice(0, 60) }, true];
    }
    if (holders.length === 1) {
      const { sel, opt } = holders[0];
      const was = sel.getBoundingClientRect();
      sel.scrollIntoView({ block: "center", behavior: "instant" });
      const r = sel.getBoundingClientRect();
      const own = roots.length ? sel.getRootNode?.() : undefined, labelled = sel.id ? (own?.host && own.querySelector ? own : doc).querySelector(`label[for="${sel.id.replace(/"/g, "")}"]`) : null;
      const selectName = norm(sel.getAttribute("aria-label") ?? "") || norm(`${labelled?.textContent ?? ""}`) || norm(sel.getAttribute("name") ?? "");
      if (!opts?.locateOnly)
        choose(sel, opt);
      return { clicked: norm(`${opt.textContent ?? ""}`).slice(0, 60), exact: true, tag: "option", selector: `select${sel.id ? `#${sel.id}` : ""}${sel.getAttribute("name") ? `[name="${sel.getAttribute("name")}"]` : ""}`, target: { x: Math.round(r.left), y: Math.round(r.top), width: Math.round(r.width), height: Math.round(r.height) }, point: { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) }, scrollY: Math.round(w.scrollY), ...typeof w.innerWidth === "number" ? { view: { width: Math.round(w.innerWidth), height: Math.round(w.innerHeight) }, seen: { x: Math.round(was.left), y: Math.round(was.top) } } : {}, chose: { option: norm(`${opt.textContent ?? ""}`).slice(0, 60), select: selectName.slice(0, 60) }, ...nth ? keep(opt) : {} };
    }
  }
  const kindWord = /^(?:pictures?|images?|photos?|photographs?|avatars?|thumbnails?|portraits?|pics?)$/;
  const shots = nth && opts?.any && head0.some((x) => kindWord.test(x)) && (!best || best.score - (within?.contains && encloses(within, best.el) ? 3 : 0) < 4 || best.el.tagName.toLowerCase() === "select" && !scored.get(best.el)?.names.some((n) => holdsAll(n, head0))) ? placed(candidates.filter((el) => {
    const b = el.getBoundingClientRect();
    return el.tagName.toLowerCase() === "img" && b.width >= 16 && b.height >= 16 && (!within?.contains || encloses(within, el));
  })) : [];
  if (shots.length > 0) {
    const altOf = (el) => norm(el.getAttribute("alt") ?? ""), unkind = (xs) => xs.filter((x) => !kindWord.test(x)).join(" ");
    const most = (pool, xs) => {
      const n = (el) => xs.filter((x) => holdsAll(altOf(el), [x])).length, top = Math.max(0, ...pool.map(n));
      return pool.filter((el) => n(el) === top);
    };
    const setOf = (pool) => {
      const sizeOf = (el) => {
        const b = el.getBoundingClientRect();
        return `${Math.round(b.width / 8)}x${Math.round(b.height / 8)}`;
      };
      const sets = [...new Set(pool.map(sizeOf))].map((size) => pool.filter((el) => sizeOf(el) === size)).sort((a, b) => b.length - a.length);
      return pool.length === 1 ? pool : sets[0] && sets[0].length > 1 && sets[0].length !== sets[1]?.length ? sets[0] : [];
    };
    const of = nameWords0.filter((x, _, all) => !kindWord.test(x) && (!LOOK.test(x) || all.every((y) => LOOK.test(y) || kindWord.test(y)) && shots.some((el) => holdsAll(altOf(el), [x]))) && !/^(?:profile|user|product|cover|hero|gallery|preview|album|member|person|people|face|team|staff)$/.test(x));
    const whole = shots.filter((el) => of.length > 0 ? unkind(altOf(el).split(" ")) === unkind(head0) : altOf(el) === head0.join(" "));
    const named = whole.length > (of.length > 0 ? 0 : 1) ? whole : of.length > 0 ? most(shots.filter((el) => holdsAll(altOf(el), of)), head0) : [];
    const sort = most(shots, head0.filter((x) => !kindWord.test(x)));
    const pool = named.length > 0 ? named : setOf(of.length > 0 ? shots.filter((el) => altOf(el) === "") : sort.length > 1 ? sort : shots);
    const picture = nthOf(pool.map((el) => [el]));
    [best, one, settled] = [picture ? scored.get(picture)?.own ?? { el: picture, score: 0, text: altOf(picture).slice(0, 60) || "picture" } : null, false, true];
  }
  if (nth) {
    if (!settled) {
      const taken = countedControl();
      best = taken ? scored.get(taken)?.own ?? { el: taken, score: 0, text: readsAs(taken).slice(0, 60) } : null;
      one = false;
    }
    [several, ambiguous] = [0, false];
  }
  if (!best)
    return null;
  const { was, r, target, point, covered } = aimAt(best.el);
  if (!opts?.locateOnly)
    best.el.click();
  const aria = norm(best.el.getAttribute("aria-label") ?? "");
  const names = [best.text, aria].filter((n) => n.length > 0);
  const requested = requestedName(best.el);
  const bare = (s) => s.split(" ").filter((x) => x !== "" && stop.indexOf(x) === -1).join(" ");
  const nameSaid = bare(spoken.join(" "));
  const exact = names.some((n) => n === requested || n.indexOf(requested) === 0 || n.indexOf(` ${requested}`) !== -1 || nameSaid !== "" && bare(n) === nameSaid);
  const outside = !!within && !!within.contains && !encloses(within, best.el) && within !== best.el;
  const slider = isSlider(best.el);
  const axis = !slider ? undefined : best.el.getAttribute("aria-orientation") === "vertical" ? "y" : best.el.getAttribute("aria-orientation") === "horizontal" || best.el.tagName.toLowerCase() === "input" || r.width >= r.height ? "x" : "y";
  const esc = (t) => t.replace(/([^a-zA-Z0-9_-])/g, "\\$1");
  const ownClasses = typeof best.el.className === "string" ? best.el.className.split(/\s+/).filter(Boolean).slice(0, 8) : [];
  const selectorOf = (el) => {
    const classes = typeof el.className === "string" ? el.className.split(/\s+/).filter(Boolean).slice(0, 8) : [];
    return `${el.tagName.toLowerCase()}${el.id ? `#${esc(el.id)}` : ""}${classes.map((c) => `.${esc(c)}`).join("")}${el.getAttribute("name") ? `[name="${esc(el.getAttribute("name"))}"]` : ""}${el.getAttribute("data-testid") || el.getAttribute("data-test") ? `[data-testid="${esc(el.getAttribute("data-testid") ?? el.getAttribute("data-test"))}"]` : ""}`;
  };
  const selector = selectorOf(best.el);
  const alike = several > 1 && !one ? { several, ...ambiguous ? { ambiguous: true } : by ? { by } : {} } : {};
  const alikeShown = several > 1 && !one ? alikeEls.slice(0, 4) : [];
  if (alikeShown.length && !alikeShown.includes(best.el))
    alikeShown[alikeShown.length - 1] = best.el;
  const alikeOnes = alikeShown.map((el) => {
    const role = el.getAttribute("role"), href = el.closest?.("a[href]")?.getAttribute("href");
    return { name: scored.get(el)?.own.text ?? "", ...role ? { role: role.slice(0, 40) } : {}, selector: selectorOf(el).slice(0, 160), ...href ? { href: href.slice(0, 2000) } : {}, ...el === best.el ? { picked: true } : {} };
  });
  const label = norm(best.el.getAttribute("aria-label") ?? best.el.getAttribute("title") ?? "") || undefined, role = best.el.getAttribute("role") ?? undefined;
  const peers = [best.el, ...candidates.filter((el) => el !== best.el).filter((el) => {
    const rect = el.getBoundingClientRect();
    return rect.width >= 2 && rect.height >= 2 && !el.closest?.("[inert]") && el.getAttribute("disabled") === null;
  }).filter((el) => el.tagName.toLowerCase() !== "label" && [el.getAttribute("aria-label") ?? "", el.getAttribute("title") ?? "", el.innerText || el.textContent || ""].some((name) => norm(name) !== "" && [norm(label || ""), norm(best.text)].includes(norm(name))))];
  const signature = (el) => JSON.stringify([el.tagName.toLowerCase(), typeof el.className === "string" ? el.className.split(/\s+/).filter(Boolean).sort() : [], el.getAttribute("name"), el.getAttribute("data-testid") ?? el.getAttribute("data-test")]), sameSelector = peers.length > 1 && peers.includes(best.el) && peers.every((el) => signature(el) === signature(best.el));
  const sharedClasses = ownClasses.filter((c) => peers.every((el) => typeof el.className === "string" && el.className.split(/\s+/).includes(c))).map((c) => `.${esc(c)}`), inChange = !!opts?.changeRegion && r.top + w.scrollY >= opts.changeRegion.top && r.bottom + w.scrollY <= opts.changeRegion.bottom;
  const tag = best.el.tagName.toLowerCase(), kind = (best.el.getAttribute("type") ?? "").toLowerCase();
  const field = tag === "textarea" || tag === "select" || best.el.isContentEditable === true || tag === "input" && !/^(?:button|submit|reset)$/.test(kind);
  const own = tag === "input" ? (best.el.value ?? "").trim() : (best.el.innerText ?? "").trim();
  const ticked = tag === "input" && /^(?:checkbox|radio)$/.test(kind) ? labelsOf(best.el).filter((l) => {
    const b = l.getBoundingClientRect();
    return (l.getClientRects?.().length ?? 1) > 0 && b.width >= 2 && b.height >= 2;
  }).map((l) => (l.innerText ?? l.textContent ?? "").trim()).filter(Boolean).join(" ") : "";
  const shown = field ? ticked || undefined : own || best.el.getAttribute("aria-label") || undefined;
  const shownKey = (t) => (t ?? "").normalize("NFKC").toLowerCase().trim().replace(/[.,]$/, "").split(/\s+/).filter(Boolean).join(" ");
  const shownOf = (el) => {
    const t = el.tagName.toLowerCase(), k = (el.getAttribute("type") ?? "").toLowerCase();
    if (t === "textarea" || t === "select" || el.isContentEditable === true || t === "input" && !/^(?:button|submit|reset)$/.test(k))
      return "";
    return shownKey((t === "input" ? (el.value ?? "").trim() : (el.innerText ?? "").trim()) || el.getAttribute("aria-label"));
  };
  const shownTwins = shown ? candidates.filter((el) => el !== best.el && !labelsOf(best.el).includes(el) && shownOf(el) === shownKey(shown)).length : 0;
  const list = tag === "select" ? best.el : tag === "label" ? best.el.control ?? best.el.querySelector?.("select") : null;
  const disabled = (e) => {
    try {
      return e.matches(":disabled");
    } catch {
      return e.getAttribute("disabled") !== null;
    }
  };
  const siteText = (o) => {
    const raw = (o.getAttribute("label") || o.textContent || "").normalize("NFKC");
    const visible = raw.replace(/[\u{FE00}-\u{FE0F}\u{E0100}-\u{E01EF}]/gu, "").replace(/[\p{Cc}\p{Zl}\p{Zp}]/gu, " ").replace(/[^\p{L}\p{M}\p{N}\p{P}\p{S}\p{Zs}]|"/gu, "").replace(/\s+/g, " ").trim();
    return Array.from(visible).slice(0, 60).join("").trim();
  };
  let options;
  if (list?.tagName.toLowerCase() === "select" && list.getAttribute("multiple") === null && !disabled(list)) {
    const all = Array.prototype.slice.call(list.querySelectorAll?.("option") ?? []);
    const names = all.filter((o) => !disabled(o)).map(siteText).filter(Boolean);
    const picked = all.find((o) => o.selected), current = picked ? siteText(picked) : "";
    options = { names: names.slice(0, 12), count: names.length, ...current ? { current } : {} };
  }
  return { clicked: best.text, ...options ? { options } : {}, ...shown ? { shown } : {}, ...shownTwins ? { shownTwins } : {}, nameCount: peers.length, ...nth ? keep(best.el) : {}, ...sameSelector ? { sameSelector } : {}, ...sharedClasses.length ? { sharedClasses } : {}, ...inChange ? { inChange } : {}, ...label ? { label } : {}, ...role ? { role } : {}, href: best.el.closest?.("a[href]")?.getAttribute("href") ?? undefined, exact: !!one || exact, tag: best.el.tagName.toLowerCase(), selector, ...alikeOnes.length ? { candidates: alikeOnes } : {}, target, point, scrollY: Math.round(w.scrollY), ...typeof w.innerWidth === "number" ? { view: { width: Math.round(w.innerWidth), height: Math.round(w.innerHeight) }, seen: { x: Math.round(was.left), y: Math.round(was.top) } } : {}, ...covered ? { covered } : {}, ...outside ? { outside: true } : {}, ...slider ? { slider: true, axis } : {}, ...one ? { one } : {}, ...alike };
}

function confirmingControl(at, enter = false, wide = false) {
  const doc = globalThis.document;
  const control = 'a, button, [role="button"], [role="link"], [role="tab"], [role="slider"], [role="switch"], [role="checkbox"], [role="radio"], [role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"], [role="option"], [role="treeitem"], input:not([type="hidden"]), select, textarea, summary, label, [onclick], [tabindex]:not([tabindex="-1"])';
  const norm = (s) => s.toLowerCase().replace(/[^a-z0-9 ]+/g, " ").replace(/\s+/g, " ").trim(), whole = (raw, short) => wide ? [...short, ...raw.map((s) => s.toLowerCase().replace(/[^\p{L}\p{N} ]+/gu, " ").replace(/\s+/g, " ").trim().slice(0, 80)).filter((s) => s.length > 0 && !short.includes(s))] : short;
  const changes = /\b(?:approve|reject|decline|deny|submit|save|delete|remove|send|pay|confirm|publish|archive|revoke|withdraw|transfer)\b|\bcancel [a-z]/;
  let el = at ? doc.elementFromPoint ? doc.elementFromPoint(at.x, at.y) : null : doc.activeElement ?? null;
  while (at && el?.shadowRoot?.elementFromPoint) {
    const inner = el.shadowRoot.elementFromPoint(at.x, at.y);
    if (!inner || inner === el)
      break;
    el = inner;
  }
  for (;!at; ) {
    if (el?.shadowRoot?.activeElement) {
      el = el.shadowRoot.activeElement;
      continue;
    }
    if (el && (el.tagName === "IFRAME" || el.tagName === "FRAME")) {
      let inner = null;
      try {
        inner = el.contentDocument ?? null;
      } catch {
        inner = null;
      }
      if (!inner)
        return wide ? "" : "the frame";
      el = inner.activeElement ?? null;
      continue;
    }
    break;
  }
  while (el) {
    const tag = el.tagName.toLowerCase();
    const type = (el.getAttribute("type") ?? "").toLowerCase();
    const raw = [el.getAttribute("aria-label") ?? "", `${el.innerText || el.textContent || ""}`, el.getAttribute("title") ?? "", tag === "input" && /^(?:submit|button)$/.test(type) ? el.value ?? "" : ""], own = norm(raw[1]);
    const said = [norm(raw[0]), own.length <= 40 ? own : "", norm(raw[2]), norm(raw[3])].filter((s) => s.length > 0), told = whole(raw, said);
    const link = tag === "a" && el.getAttribute("href") !== null && !el.getAttribute("role");
    const deed = said.some((s) => changes.test(s) || wide && !link && /\b(?:add|buy|order|checkout|book|post|like|follow|subscribe|subscription|purchase|upgrade|donate|erase|trash|deactivate|close (?:my |your |the )?account)\b|^(?:proceed to )?check out(?: now)?$/.test(s));
    const field = wide && enter && tag !== "button" && !(tag === "input" && /^(?:submit|button|image)$/.test(type));
    if (deed && !field)
      return wide ? told.join(`
`) : said[0];
    if (el.getAttribute("role") === "switch" || wide && el.getAttribute("aria-pressed") !== null)
      return wide ? told.join(`
`) : said[0] ?? "the switch";
    const editable = el.getAttribute("contenteditable");
    if (enter && (tag === "textarea" || editable !== null && editable !== "false"))
      return said[0] ?? "the text box";
    const form = el.closest ? el.closest("form") : null;
    if (form) {
      const find = form;
      const method = (el.getAttribute("formmethod") ?? form.getAttribute("method") ?? "").toLowerCase();
      const reads = method === "get" || method === "dialog" || !method && (form.getAttribute("role") === "search" || !!(find.querySelector && find.querySelector('input[type="search"]')));
      const sends = tag === "button" ? type === "" || type === "submit" : tag === "input" && (type === "submit" || type === "image" || enter && !/^(?:button|reset|checkbox|radio|file|range|color)$/.test(type));
      const sub = enter && tag !== "button" && type !== "submit" && type !== "image" && find.querySelector ? find.querySelector('[type="submit"], button:not([type])') : null, subRaw = sub ? [sub.getAttribute("aria-label") ?? "", `${sub.innerText || sub.textContent || ""}`, sub.value ?? ""] : [], all = [...whole(subRaw, subRaw.map(norm).filter((s) => s.length > 0 && s.length <= 40)), ...told];
      if (!reads && sends)
        return wide ? all.length > 0 ? [...all, "<form>"].join(`
`) : enter && tag !== "button" ? `the form
<form>` : "" : all[0] ?? "the form’s submit button";
    }
    if (deed)
      return told.join(`
`);
    if (el.closest && el.closest(control) === el) {
      if (wide && said.length === 0 && (tag === "button" || el.getAttribute("role") === "button" || tag === "input" && /^(?:submit|button|image)$/.test(type))) {
        const Seg = globalThis.Intl?.Segmenter;
        const cut = (s) => (Seg ? [...new Seg().segment(s)].map((g) => g.segment) : Array.from(s)).slice(0, 80).join("");
        const shown = [raw[1], raw[0], raw[2], raw[3]].map((s) => cut(s.normalize("NFC").toLowerCase().replace(/[^\p{L}\p{M}\p{N} ]+/gu, " ").replace(/\s+/g, " ").trim())).filter((s) => /[\p{L}\p{N}]/u.test(s));
        return shown.length > 0 ? shown[0] : "";
      }
      break;
    }
    el = el.assignedSlot ?? el.parentElement ?? el.getRootNode?.().host ?? null;
  }
  return null;
}

function currentUrlOf() {
  return globalThis.location.href;
}

function fieldReads(point, noSecrets = false, typedSecrets = false) {
  const doc = globalThis.document;
  const secret = (el, narrow) => el.tagName === "INPUT" && (el.getAttribute("type") ?? "").toLowerCase() === "password" || el.getAttribute("data-impeccable-secret-field") !== null || (el.getAttribute("autocomplete") ?? "").toLowerCase().split(/\s+/).some((t) => t === "current-password" || t === "new-password" || t === "one-time-code" || t.startsWith("cc-")) || !narrow && (el.getAttribute("data-impeccable-secret-maybe") !== null || el.tagName === "INPUT" && !/^(?:checkbox|radio|button|submit|hidden|file|range|color|image|reset|date|datetime-local|month|time|week)$/i.test(el.getAttribute("type") ?? "") && ["name", "id", "placeholder", "aria-label"].some((a) => /passw|pwd/i.test(el.getAttribute(a) ?? "")));
  const holds = (el, narrow) => secret(el, narrow) || Array.from(el.shadowRoot?.querySelectorAll?.("*") ?? []).some((inner) => holds(inner, narrow));
  const read = (el, through = []) => {
    if (!el)
      return null;
    const own = typeof el.value === "string" ? el.value : el.getAttribute("contenteditable") === "true" ? el.textContent ?? "" : null;
    if (!noSecrets || own === null)
      return own;
    const around = [...through, el];
    return around.some((h) => holds(h, true)) ? typedSecrets ? own ? "•" : "" : null : around.some((h) => holds(h, false)) ? own ? "•" : "" : own;
  };
  const through = [];
  let at = doc.activeElement ?? null;
  for (;; ) {
    let inner = null;
    if (at?.shadowRoot?.activeElement)
      inner = at.shadowRoot;
    else if (at && (at.tagName === "IFRAME" || at.tagName === "FRAME")) {
      try {
        inner = at.contentDocument ?? null;
      } catch {
        inner = null;
      }
    }
    if (!at || !inner?.activeElement)
      break;
    through.push(at);
    at = inner.activeElement;
  }
  const focused = read(at, through);
  if (focused !== null)
    return focused;
  const at0 = [];
  for (let el = point && doc.elementFromPoint ? doc.elementFromPoint(point.x, point.y) : null;point && el && at0.indexOf(el) === -1; el = el.shadowRoot?.elementFromPoint?.(point.x, point.y))
    at0.push(el);
  for (let i = at0.length - 1;i >= 0; i--) {
    const held = read(at0[i].closest?.('input, textarea, [contenteditable="true"]') ?? at0[i], at0.slice(0, i));
    if (held !== null)
      return held;
  }
  return null;
}

function focusedText() {
  const doc = globalThis.document, roots = [doc];
  let focused = doc.activeElement ?? null, deep = false;
  for (;; ) {
    if (focused?.shadowRoot?.activeElement) {
      deep = true;
      focused = focused.shadowRoot.activeElement;
      continue;
    }
    if (focused && (focused.tagName === "IFRAME" || focused.tagName === "FRAME")) {
      let inner = null;
      try {
        inner = focused.contentDocument ?? null;
      } catch {
        inner = null;
      }
      if (!inner)
        return null;
      deep = true;
      focused = inner.activeElement ?? null;
      continue;
    }
    break;
  }
  for (let at = 0;deep && at < roots.length; at++) {
    for (const el of Array.from(roots[at].querySelectorAll?.("*") ?? [])) {
      if (el.shadowRoot)
        roots.push(el.shadowRoot);
      if (el.tagName === "IFRAME" || el.tagName === "FRAME") {
        try {
          if (el.contentDocument)
            roots.push(el.contentDocument);
        } catch {}
      }
    }
  }
  const key = (t) => (t ?? "").normalize("NFKC").toLowerCase().trim().replace(/[.,]$/, "").split(/\s+/).filter(Boolean).join(" ");
  const shownOf = (el) => {
    if (!el || /^(?:body|html|textarea|select)$/i.test(el.tagName) || el.isContentEditable)
      return null;
    const input = el.tagName === "INPUT";
    if (input && !/^(?:button|submit|reset)$/i.test(el.type ?? ""))
      return null;
    const words = (input ? (el.value ?? "").trim() : (el.innerText ?? "").trim()) || el.getAttribute("aria-label");
    return words && key(words) ? words : null;
  };
  const shown = shownOf(focused);
  if (!shown)
    return null;
  const several = roots.flatMap((root) => Array.from(root.querySelectorAll?.("button,a,input,summary,[role],[tabindex]") ?? [])).filter((el) => el !== focused && key(shownOf(el)) === key(shown)).length + 1;
  return { shown, several };
}

function pageAddress() {
  return String(globalThis.location?.href ?? "");
}

function pageSignature() {
  const g = globalThis;
  const text = (g.document.body?.innerText ?? "").slice(0, 400000);
  const states = Array.from(g.document.querySelectorAll("[aria-expanded],[aria-selected],[aria-checked],[aria-pressed],[aria-hidden],[aria-invalid],[aria-current],[hidden],[disabled],[open],[data-state],input,select,textarea,dialog,details")).slice(0, 4000).map((el) => `${el.tagName}|${["aria-expanded", "aria-selected", "aria-checked", "aria-pressed", "aria-hidden", "aria-invalid", "aria-current", "hidden", "disabled", "open", "data-state"].map((n) => el.getAttribute(n) ?? "␀").join(",")}|${typeof el.value !== "string" ? "" : el.tagName === "INPUT" && (el.getAttribute("type") ?? "").toLowerCase() === "password" || el.getAttribute("data-impeccable-secret-field") !== null || el.getAttribute("data-impeccable-secret-maybe") !== null || (el.getAttribute("autocomplete") ?? "").toLowerCase().split(/\s+/).some((t) => t === "current-password" || t === "new-password" || t === "one-time-code" || t.startsWith("cc-")) || el.tagName === "INPUT" && !/^(?:checkbox|radio|button|submit|hidden|file|range|color|image|reset|date|datetime-local|month|time|week)$/i.test(el.getAttribute("type") ?? "") && ["name", "id", "placeholder", "aria-label"].some((a) => /passw|pwd/i.test(el.getAttribute(a) ?? "")) ? el.value ? "•" : "" : el.value}|${el.checked === true ? 1 : 0}|${el.open === true ? 1 : 0}`).join(`
`);
  let h = 2166136261;
  for (const part of [text, states])
    for (let i = 0;i < part.length; i++)
      h = Math.imul(h ^ part.charCodeAt(i), 16777619);
  return `${g.location.href} ${g.document.querySelectorAll("*").length} ${text.length} ${(h >>> 0).toString(36)}`;
}

function scrollBy(direction, pane) {
  const w = globalThis;
  const by = direction === "up" ? -w.innerHeight * 0.85 : w.innerHeight * 0.85;
  if (pane?.trim()) {
    const asked = pane.toLowerCase().replace(/^the\s+/, "").trim();
    const rooms = Array.from(w.document.querySelectorAll("*")).filter((e) => (e.scrollHeight ?? 0) - (e.clientHeight ?? 0) > 1 && /^(?:auto|scroll)$/.test(w.getComputedStyle?.(e)?.overflowY ?? ""));
    const says = (e) => `${e.getAttribute("aria-label") ?? ""} ${e.innerText || e.textContent || ""}`.toLowerCase().includes(asked);
    const navigates = (e) => Boolean(e && (/^(?:ASIDE|NAV)$/.test(e.tagName) || e.getAttribute("role") === "navigation" || navigates(e.parentElement)));
    const box = rooms.filter(says).sort((a, b) => (a.scrollHeight ?? 0) - (b.scrollHeight ?? 0))[0] ?? (/side ?bar|nav|menu|rail|panel|contents/.test(asked) ? rooms.find(navigates) : undefined);
    if (box) {
      const room = (box.scrollHeight ?? 0) - (box.clientHeight ?? 0), at = Math.round(box.scrollTop ?? 0);
      if (box.scrollTo)
        box.scrollTo({ top: at + by, behavior: "instant" });
      else
        box.scrollTop = at + by;
      return { y: Math.round(box.scrollTop ?? 0), from: at, max: Math.round(room) };
    }
  }
  const from = Math.round(w.scrollY);
  w.scrollBy(0, by);
  const max = Math.max(0, w.document.documentElement.scrollHeight - w.innerHeight);
  if (max > 0)
    return { y: Math.round(w.scrollY), from, max: Math.round(max) };
  let el = w.document.elementFromPoint?.((w.innerWidth ?? 0) / 2, w.innerHeight / 2) ?? null;
  let ended;
  while (el) {
    const room = (el.scrollHeight ?? 0) - (el.clientHeight ?? 0);
    const paneFrom = Math.round(el.scrollTop ?? 0);
    const style = w.getComputedStyle?.(el);
    if (room > 1 && /^(?:auto|scroll)$/.test(style?.overflowY ?? "")) {
      if (by < 0 ? paneFrom > 0 : paneFrom < room - 1) {
        if (el.scrollTo)
          el.scrollTo({ top: paneFrom + by, behavior: "instant" });
        else
          el.scrollTop = paneFrom + by;
        return { y: Math.round(el.scrollTop ?? 0), from: paneFrom, max: Math.round(room) };
      }
      ended ??= { from: paneFrom, room };
      if (/^(?:contain|none)$/.test(style?.overscrollBehaviorY ?? ""))
        break;
    }
    el = el.parentElement ?? null;
  }
  if (ended)
    return { y: ended.from, from: ended.from, max: Math.round(ended.room) };
  return { y: Math.round(w.scrollY), from, max: 0 };
}

function scrollPageTo(y) {
  globalThis.scrollTo(0, y);
}

function scrollToSurface(name, scroll = true) {
  const scope = globalThis;
  const doc = scope.document;
  if (!doc)
    return null;
  const stop = new Set(["the", "and", "for", "with", "page", "section", "new", "rebuilt", "changed", "demo", "reference"]);
  const norm = (t) => t.toLowerCase().replace(/[^a-z0-9]+/g, " ").trim();
  const words = norm(name).split(" ").filter((w) => w.length >= 3 && !stop.has(w));
  if (words.length === 0)
    return null;
  const wanted = words.join(" ");
  const slug = words.join("-");
  const candidates = Array.from(doc.querySelectorAll('h1, h2, h3, h4, section, [role="region"], [aria-label], [id]')).filter((el) => {
    const r = el.getBoundingClientRect();
    return r.height > 0 && r.width > 0;
  });
  const isHeading = (el) => /^h[1-4]$/.test(el.tagName.toLowerCase());
  let best = undefined;
  const exact = candidates.find((el) => isHeading(el) && norm(el.textContent ?? "") === wanted || (el.id ?? "").toLowerCase() === slug || norm(el.getAttribute("aria-label") ?? "") === wanted);
  if (exact)
    best = { el: exact, score: words.length };
  if (!best && words.length >= 2) {
    const need = Math.ceil(words.length / 2);
    const scored = [];
    for (const el of candidates) {
      const own = isHeading(el) ? el.textContent ?? "" : `${el.id ?? ""} ${el.getAttribute("aria-label") ?? ""}`;
      const tokens = new Set(norm(own).split(" "));
      let score = 0;
      for (const w of words)
        if (tokens.has(w))
          score += 1;
      if (score >= need)
        scored.push({ el, score });
    }
    const top = Math.max(0, ...scored.map((c) => c.score));
    const tied = scored.filter((c) => c.score === top);
    if (tied.length === 1)
      best = tied[0];
    else if (tied.length > 1) {
      const outer = tied.find((c) => tied.every((o) => o === c || c.el.contains(o.el)));
      if (outer)
        best = outer;
    }
  }
  if (!best)
    return null;
  if (scroll)
    best.el.scrollIntoView({ block: "start" });
  const r = best.el.getBoundingClientRect();
  const selectorOf = (el) => `${el.tagName.toLowerCase()}${!el.id ? "" : /^[A-Za-z_][\w-]*$/.test(el.id) ? `#${el.id}` : `[id="${el.id.replace(/["\\]/g, "\\$&")}"]`}`;
  const alone = (sel) => {
    try {
      return doc.querySelectorAll(sel).length === 1;
    } catch {
      return false;
    }
  };
  let label = selectorOf(best.el);
  if (isHeading(best.el)) {
    const LANDMARK = 'section, article, main, form, dialog, [role="region"], [role="main"], [role="dialog"]';
    label = "";
    for (let around = best.el.closest?.(LANDMARK) ?? null;around; around = around.parentElement?.closest?.(LANDMARK) ?? null) {
      if (alone(selectorOf(around))) {
        label = selectorOf(around);
        break;
      }
    }
  }
  return { what: label, top: Math.round(r.top + (scope.scrollY ?? 0)) };
}

function typeInto(wanted, text, keys, noSecrets = false) {
  const w = globalThis;
  const doc = w.document;
  const every = [], roots = [];
  const walk = (root) => {
    for (const el of Array.prototype.slice.call(root.querySelectorAll?.("*") ?? [])) {
      every.push(el);
      if (el.shadowRoot?.querySelectorAll) {
        roots.push(el.shadowRoot);
        walk(el.shadowRoot);
      }
    }
  };
  walk(doc);
  const all = (sel) => {
    let found = Array.prototype.slice.call(doc.querySelectorAll(sel));
    if (roots.length === 0)
      return found;
    for (const root of roots)
      found = found.concat(Array.prototype.slice.call(root.querySelectorAll(sel)));
    const order = new Map(every.map((el, i) => [el, i]));
    return found.sort((a, b) => order.get(a) - order.get(b));
  };
  const norm = (s) => s.normalize("NFKC").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").replace(/\s+/g, " ").trim();
  const words = norm(wanted).split(" ").filter((x) => x.length > 1);
  const inert = (el) => {
    if (!roots.length)
      return !!el.closest?.("[inert]");
    for (let n = el;n; n = n.assignedSlot ?? n.parentElement ?? n.getRootNode?.().host)
      if (n.getAttribute("inert") !== null)
        return true;
    return false;
  };
  const fields = all('input:not([type=hidden]):not([type=submit]), textarea, [contenteditable="true"]').filter((el) => {
    const b = el.getBoundingClientRect();
    return b.width > 0 && b.height > 0 && !el.disabled && !el.matches?.(":disabled") && !el.readOnly && !inert(el) && w.getComputedStyle?.(el)?.visibility !== "hidden";
  });
  let focused = doc.activeElement ?? null;
  while (focused?.shadowRoot?.activeElement)
    focused = focused.shadowRoot.activeElement;
  const secret = (el) => el.tagName === "INPUT" && (el.getAttribute("type") ?? "").toLowerCase() === "password" || el.getAttribute("data-impeccable-secret-field") !== null || (el.getAttribute("autocomplete") ?? "").toLowerCase().split(/\s+/).some((t) => t === "current-password" || t === "new-password" || t === "one-time-code" || t.startsWith("cc-"));
  const asked = norm(wanted);
  const namedAs = (el) => asked !== "" && [
    el.getAttribute("placeholder"),
    el.getAttribute("aria-label"),
    el.getAttribute("name"),
    Array.prototype.map.call(el.labels ?? [], (l) => l.textContent ?? "").join(" ")
  ].some((n) => norm(n ?? "") === asked);
  const eligible = noSecrets ? fields : fields.filter((el) => !secret(el) || namedAs(el));
  let best = null;
  const said = new Map;
  let exact = null;
  let own = -1, ownExact = false;
  for (const el of eligible) {
    const label = Array.prototype.map.call(el.labels ?? [], (l) => l.textContent ?? "").join(" ");
    const t = norm(`${el.getAttribute("placeholder") ?? ""} ${el.getAttribute("aria-label") ?? ""} ${el.getAttribute("name") ?? ""} ${label}`);
    said.set(el, t);
    let score = 0;
    for (const x of words)
      if (t.indexOf(x) !== -1)
        score += 1;
    const named = namedAs(el);
    if (el === focused) {
      own = score;
      ownExact = named;
    }
    if (!best || score > best.score)
      best = { el, score };
    if (named && !exact)
      exact = { el, score };
  }
  if (!best)
    return null;
  if (focused && own === best.score && eligible.includes(focused) && (!exact || ownExact))
    best = { el: focused, score: own };
  else if (exact && exact.score === best.score)
    best = exact;
  const naming = words.filter((x) => !/^(?:the|this|that|an|your|my|its?|in|into|on|of|to|text|input|field|box|area|form|here|first|only)$/.test(x));
  if (noSecrets && secret(best.el))
    return naming.length === 0 || naming.some((x) => said.get(best.el).indexOf(x) !== -1 || /^(?:pass(?:word|code|phrase)|pin|cvc|cvv|csc|otp|card|expiry|code)s?$/.test(x)) ? { blocked: "secret" } : null;
  const labelled = (el) => Array.prototype.some.call(el.labels ?? [], (l) => l.tagName === "LABEL" && norm(l.textContent ?? "") === asked);
  if (!noSecrets && secret(best.el) && eligible.some((el) => el !== best.el && !secret(el) && (namedAs(el) || labelled(el))))
    return null;
  const was = best.el.getBoundingClientRect();
  best.el.scrollIntoView({ block: "center" });
  const r = best.el.getBoundingClientRect();
  const target = { x: Math.round(r.left), y: Math.round(r.top), width: Math.round(r.width), height: Math.round(r.height) };
  best.el.focus();
  const field = typeof best.el.value === "string";
  if (keys) {
    if (field)
      best.el.select?.();
    else
      w.getSelection?.()?.selectAllChildren(best.el);
  } else if (field) {
    const proto = Object.getPrototypeOf(best.el);
    const setter = Object.getOwnPropertyDescriptor(proto, "value")?.set;
    if (setter)
      setter.call(best.el, text);
    else
      best.el.value = text;
    best.el.dispatchEvent(new w.Event("input", { bubbles: true, composed: true }));
    best.el.dispatchEvent(new w.Event("change", { bubbles: true }));
  } else {
    best.el.textContent = text;
    best.el.dispatchEvent(new w.Event("input", { bubbles: true, composed: true }));
  }
  return { typed: text, target, point: { x: Math.round(r.left + 12), y: Math.round(r.top + r.height / 2) }, ...typeof w.innerWidth === "number" ? { view: { width: Math.round(w.innerWidth), height: Math.round(w.innerHeight) }, seen: { x: Math.round(was.left), y: Math.round(was.top) } } : {} };
}

function controlKeyEvidence(mode) {
  const token = Symbol.for("impeccable.keyEvidence");
  const doc = globalThis.document;
  const old = doc[token];
  if (old) {
    old.stop();
    delete doc[token];
  }
  if (mode === "finish")
    return old?.acted() ?? false;
  const control = doc.activeElement;
  if (!control)
    return false;
  let acted = false;
  const listener = (event) => {
    if (event.type === "submit" ? Boolean(control.form && event.target === control.form) : event.target === control)
      acted = true;
  };
  const types = ["input", "change", "submit"];
  for (const type of types)
    doc.addEventListener(type, listener, true);
  doc[token] = { acted: () => acted, stop: () => {
    for (const type of types)
      doc.removeEventListener(type, listener, true);
  } };
  return false;
}

function focusedControl(region) {
  const roots = [globalThis.document];
  let focus = roots[0].activeElement ?? null;
  for (;; ) {
    if (focus?.shadowRoot?.activeElement) {
      roots.push(focus.shadowRoot);
      focus = focus.shadowRoot.activeElement;
      continue;
    }
    if (focus && (focus.tagName === "IFRAME" || focus.tagName === "FRAME")) {
      let inner = null;
      try {
        inner = focus.contentDocument ?? null;
      } catch {
        inner = null;
      }
      if (!inner)
        return null;
      roots.push(inner);
      focus = inner.activeElement ?? null;
      continue;
    }
    break;
  }
  const el = focus, doc = roots.at(-1), all = (selector) => roots.flatMap((root) => Array.prototype.slice.call(root.querySelectorAll(selector)));
  if (!el || /^(?:body|html)$/.test(el.tagName.toLowerCase()))
    return null;
  const tag = el.tagName.toLowerCase();
  const inputType = tag === "input" ? (el.getAttribute("type") ?? "text").toLowerCase() : "";
  const inputRole = ["checkbox", "radio"].includes(inputType) ? inputType : inputType === "range" ? "slider" : ["date", "datetime-local", "month", "week", "time", "number"].includes(inputType) ? "spinbutton" : ["button", "submit", "reset", "image", "color"].includes(inputType) ? "button" : "textbox";
  const role = el.getAttribute("role") ?? { button: "button", a: "link", input: inputRole, textarea: "textbox", summary: "button", select: "combobox", dialog: "dialog" }[tag];
  if (!/^(?:a|button|input|select|textarea|summary|dialog)$/.test(tag) && !role && el.getAttribute("tabindex") === null && el.getAttribute("contenteditable") !== "true")
    return null;
  let label = el.getAttribute("aria-label") ?? el.getAttribute("title") ?? el.getAttribute("placeholder") ?? "";
  if (!label && el.id)
    label = Array.prototype.slice.call(doc.querySelectorAll("label[for]")).find((candidate) => candidate.getAttribute("for") === el.id)?.textContent ?? "";
  const resolved = (label || (tag === "button" || tag === "a" || role ? el.innerText || el.textContent || "" : "")).normalize("NFKC").replace(/\s+/g, " ").trim() || null;
  const classes = typeof el.className === "string" ? el.className.split(/\s+/).filter(Boolean).slice(0, 8) : [];
  const esc = (s) => s.replace(/([^a-zA-Z0-9_-])/g, "\\$1");
  const name = el.getAttribute("name");
  const testId = el.getAttribute("data-testid") ?? el.getAttribute("data-test");
  const selector = `${tag}${el.id ? `#${esc(el.id)}` : ""}${classes.map((c) => `.${esc(c)}`).join("")}${name ? `[name="${esc(name)}"]` : ""}${testId ? `[data-testid="${esc(testId)}"]` : ""}`;
  const controls = all('button,a,input,select,textarea,summary,dialog,[role],[contenteditable="true"],[tabindex]');
  const styleOf = globalThis.getComputedStyle;
  const visible = (candidate) => {
    const style = styleOf?.(candidate), rect = candidate.getBoundingClientRect?.();
    return style?.display !== "none" && style?.visibility !== "hidden" && style?.visibility !== "collapse" && (!rect || rect.width >= 2 && rect.height >= 2) && !candidate.closest?.("[inert]") && candidate.getAttribute("disabled") === null;
  };
  const modals = all(':modal, [role="dialog"][aria-modal="true"], [role="alertdialog"][aria-modal="true"]').filter((candidate) => (candidate.tagName.toLowerCase() === "dialog" || candidate.getAttribute("aria-modal") === "true") && visible(candidate));
  const modal = modals.filter((candidate) => candidate.contains?.(el)).at(-1) ?? modals.at(-1);
  const sameName = [...new Set([el, ...controls])].filter((candidate) => {
    if (!visible(candidate) || modal && candidate !== modal && !modal.contains?.(candidate))
      return false;
    let name = candidate.getAttribute("aria-label") || candidate.getAttribute("title") || candidate.getAttribute("placeholder") || "";
    if (!name && candidate.id)
      name = all("label[for]").find((label) => label.getAttribute("for") === candidate.id)?.textContent ?? "";
    return (name || candidate.innerText || candidate.textContent || "").normalize("NFKC").toLowerCase().match(/[\p{L}\p{N}]+/gu)?.join(" ") === resolved?.normalize("NFKC").toLowerCase().match(/[\p{L}\p{N}]+/gu)?.join(" ");
  });
  const signature = (candidate) => JSON.stringify([candidate.tagName.toLowerCase(), typeof candidate.className === "string" ? candidate.className.split(/\s+/).filter(Boolean).sort() : [], candidate.getAttribute("name"), candidate.getAttribute("data-testid") ?? candidate.getAttribute("data-test")]);
  const several = sameName.length, sameSelector = several > 1 && sameName.includes(el) && sameName.every((candidate) => signature(candidate) === signature(el));
  const sharedClasses = classes.filter((c) => sameName.every((candidate) => typeof candidate.className === "string" && candidate.className.split(/\s+/).includes(c))).map((c) => `.${esc(c)}`);
  let inChange = false;
  if (region) {
    const rect = el.getBoundingClientRect?.(), y = globalThis.scrollY ?? 0;
    inChange = !!rect && rect.top + y >= region.top && rect.bottom + y <= region.bottom;
  }
  return { resolved, several, ...sameSelector ? { sameSelector } : {}, ...sharedClasses.length ? { sharedClasses } : {}, ...inChange ? { inChange } : {}, ...label ? { label: label.normalize("NFKC").replace(/\s+/g, " ").trim() } : {}, ...role ? { role } : {}, ...selector !== tag ? { selector } : {} };
}

function locateChange(markers, perMarker, reveal = false, inView = false, observe = false, viewportHeight, cssModuleHeads, extraSheets) {
  const g = globalThis;
  const doc = g.document;
  const norm = (t) => t.replace(/\u00a0/g, " ").replace(/[\u2018\u2019]/g, "'").replace(/[\u201c\u201d]/g, '"').replace(/\s+/g, " ").trim().toLowerCase();
  let hits = [];
  let hidden = [];
  const isBeyondClass = (m) => {
    const c = m.charAt(0);
    if (c === "~" || c === "^" || c === "#")
      return true;
    if (c !== "&")
      return false;
    const raw = m.slice(1);
    const tokenAttr = /^(?:class|id|role|href|src|for|name|type|sizes|data-test.*|data-state)$/i;
    let words = raw;
    for (let was = "";was !== words; ) {
      was = words;
      words = words.replace(/"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|(?::not)?\((?:[^()"']|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')*\)/gi, (group) => /^:not\(/i.test(group) ? "" : group[0] === "(" ? group.slice(1, -1) : group);
    }
    const attrRe = /\[\s*([\w-]+)\s*[~|^$*]?=\s*("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')\s*[is]?\s*\]/gi;
    let am;
    while ((am = attrRe.exec(words)) !== null) {
      if (tokenAttr.test(am[1]))
        continue;
      const val = am[2].slice(1, -1).replace(/\\(.)/g, "$1").trim();
      if (/\S+\s+\S/.test(val) || val.length >= 12 && val.indexOf(" ") >= 0)
        return true;
    }
    let rest = raw.replace(/\\./g, "x").replace(/"[^"]*"|'[^']*'/g, '""');
    for (let was = "";was !== rest; ) {
      was = rest;
      rest = rest.replace(/\([^()]*\)/g, "");
    }
    return rest.replace(/\[[^\]]*\]|::?[\p{L}\p{N}_-]+|\.-?[\p{L}\p{N}_-]+|[\s>+~*,]/gu, "") !== "";
  };
  const shutFrom = (n) => n && n.closest ? n.closest("details:not([open])") : null;
  const shutAbove = (el) => {
    for (let shut = shutFrom(el.parentElement);shut; shut = shutFrom(shut.parentElement)) {
      let inSummary = false;
      for (let a = el;a && a !== shut; a = a.parentElement)
        if (String(a.tagName).toUpperCase() === "SUMMARY" && a.parentElement === shut)
          inSummary = true;
      if (!inSummary)
        return shut;
    }
    return null;
  };
  const isTopLayer = (n) => {
    if (!n.matches)
      return false;
    try {
      if (n.matches(":popover-open"))
        return true;
    } catch {}
    try {
      if (n.matches(":modal"))
        return true;
    } catch {}
    return false;
  };
  const clipRectOf = (a, st) => {
    const ar = a.getBoundingClientRect();
    const bt = parseFloat(st.borderTopWidth || "") || 0;
    const bl = parseFloat(st.borderLeftWidth || "") || 0;
    const br = parseFloat(st.borderRightWidth || "") || 0;
    const bb = parseFloat(st.borderBottomWidth || "") || 0;
    const ow = typeof a.offsetWidth === "number" && a.offsetWidth > 0 ? a.offsetWidth : 0;
    const oh = typeof a.offsetHeight === "number" && a.offsetHeight > 0 ? a.offsetHeight : 0;
    const cw = typeof a.clientWidth === "number" ? a.clientWidth : -1;
    const ch = typeof a.clientHeight === "number" ? a.clientHeight : -1;
    const sx = ow > 0 ? ar.width / ow : 1;
    const sy = oh > 0 ? ar.height / oh : 1;
    const cl = typeof a.clientLeft === "number" ? a.clientLeft : bl;
    const ct = typeof a.clientTop === "number" ? a.clientTop : bt;
    const innerTop = ar.top + ct * sy;
    const innerBottom = ch >= 0 && oh > 0 ? Math.min(ar.bottom, innerTop + ch * sy) : Math.max(innerTop, ar.bottom - bb * sy);
    const innerLeft = ar.left !== undefined ? ar.left + cl * sx : undefined;
    const innerRight = innerLeft !== undefined && ar.right !== undefined ? cw >= 0 && ow > 0 ? Math.min(ar.right, innerLeft + cw * sx) : Math.max(innerLeft, ar.right - br * sx) : ar.right;
    return {
      top: innerTop,
      bottom: innerBottom,
      height: Math.max(0, innerBottom - innerTop),
      width: innerLeft !== undefined && innerRight !== undefined ? Math.max(0, innerRight - innerLeft) : ar.width,
      ...innerLeft !== undefined ? { left: innerLeft } : {},
      ...innerRight !== undefined ? { right: innerRight } : {}
    };
  };
  const clipToAncestors = (el, raw) => {
    if (!g.getComputedStyle || isTopLayer(el))
      return raw;
    let top = raw.top;
    let bottom = raw.bottom;
    let left = raw.left;
    let right = raw.right;
    const isClip = (v) => v === "hidden" || v === "clip" || v === "scroll" || v === "auto" || v === "overlay";
    const isSet = (v) => v !== undefined && v !== "" && v !== "none";
    const selfPos = g.getComputedStyle(el)?.position;
    let fixed = selfPos === "fixed";
    let absolute = selfPos === "absolute";
    for (let a = el.parentElement;a; a = a.parentElement) {
      const tag = String(a.tagName || "").toUpperCase();
      if (tag === "HTML" || tag === "BODY")
        break;
      const st = g.getComputedStyle(a);
      if (!st || st.display === "contents")
        continue;
      const topOverlay = isTopLayer(a);
      const will = st.willChange || "";
      const contain = st.contain || "";
      const cbFixed = isSet(st.transform) || isSet(st.filter) || isSet(st.perspective) || isSet(st.backdropFilter) || isSet(st.translate) || isSet(st.rotate) || isSet(st.scale) || /\b(?:transform|filter|perspective|backdrop-filter|translate|rotate|scale|contain)\b/.test(will) || /\b(?:paint|layout|strict|content)\b/.test(contain);
      const cbAbs = cbFixed || topOverlay || st.position !== undefined && st.position !== "" && st.position !== "static";
      if (fixed) {
        if (!cbFixed && !topOverlay)
          continue;
        fixed = false;
      } else if (absolute) {
        if (!cbAbs)
          continue;
        absolute = false;
      }
      const clipY = isClip(st.overflowY || st.overflow);
      const clipX = isClip(st.overflowX || st.overflow);
      if (clipY || clipX) {
        const ar = clipRectOf(a, st);
        if (clipY) {
          if (ar.top > top)
            top = ar.top;
          if (ar.bottom < bottom)
            bottom = ar.bottom;
        }
        if (clipX && left !== undefined && right !== undefined && ar.left !== undefined && ar.right !== undefined) {
          if (ar.left > left)
            left = ar.left;
          if (ar.right < right)
            right = ar.right;
        }
      }
      if (topOverlay)
        break;
      if (st.position === "fixed")
        fixed = true;
      else if (st.position === "absolute")
        absolute = true;
    }
    return {
      top,
      bottom,
      height: Math.max(0, bottom - top),
      width: left !== undefined && right !== undefined ? Math.max(0, right - left) : raw.width,
      ...left !== undefined ? { left } : {},
      ...right !== undefined ? { right } : {}
    };
  };
  const shownNow = (el, r) => {
    if (r.bottom <= 0 || r.top >= g.innerHeight)
      return false;
    if (r.right !== undefined && r.left !== undefined && g.innerWidth !== undefined && (r.right <= 0 || r.left >= g.innerWidth))
      return false;
    if (!g.getComputedStyle)
      return true;
    if (g.getComputedStyle(el).visibility === "hidden")
      return false;
    for (let a = el;a; a = a.parentElement)
      if (g.getComputedStyle(a).opacity === "0")
        return false;
    return true;
  };
  const DIALOG_ROLE = /^(?:dialog|alertdialog)$/i;
  const bgAlpha = (c) => {
    const s = (c ?? "").trim().toLowerCase();
    if (!s || s === "transparent" || s === "none")
      return 0;
    const m = /\/\s*([\d.]+%?)\s*\)$/.exec(s) ?? /^(?:rgba|hsla)\([^,]+,[^,]+,[^,]+,\s*([\d.]+%?)\s*\)$/.exec(s);
    if (!m)
      return 1;
    const v = parseFloat(m[1]);
    return Number.isFinite(v) ? m[1].endsWith("%") ? v / 100 : v : 0;
  };
  const OPAQUE_IMG_SRC = /\.(?:jpe?g|bmp)(?:[?#]|$)|^data:image\/(?:jpeg|bmp)[;,]/i;
  const mediaPaintedBox = (el, s) => {
    if (typeof el.getBoundingClientRect !== "function")
      return null;
    const tag = el.tagName ? String(el.tagName).toUpperCase() : "";
    let iw = 0, ih = 0;
    if (tag === "VIDEO") {
      if ((el.readyState ?? 0) < 2 || !((el.videoWidth ?? 0) > 0) || !((el.videoHeight ?? 0) > 0))
        return null;
      iw = el.videoWidth;
      ih = el.videoHeight;
    } else if (tag === "IMG") {
      if (!el.complete || !((el.naturalWidth ?? 0) > 0) || !((el.naturalHeight ?? 0) > 0) || !OPAQUE_IMG_SRC.test(el.currentSrc || el.src || ""))
        return null;
      iw = el.naturalWidth;
      ih = el.naturalHeight;
    } else
      return null;
    const rect = el.getBoundingClientRect();
    const num = (v) => {
      const n = parseFloat(v ?? "");
      return Number.isFinite(n) ? n : 0;
    };
    const cl = (rect.left ?? 0) + num(s.borderLeftWidth) + num(s.paddingLeft);
    const ct = (rect.top ?? 0) + num(s.borderTopWidth) + num(s.paddingTop);
    const cr = (rect.right ?? (rect.left ?? 0) + rect.width) - num(s.borderRightWidth) - num(s.paddingRight);
    const cb = (rect.bottom ?? (rect.top ?? 0) + rect.height) - num(s.borderBottomWidth) - num(s.paddingBottom);
    const cw = cr - cl, ch = cb - ct;
    if (!(cw > 0 && ch > 0))
      return null;
    const fit = (s.objectFit || (tag === "VIDEO" ? "contain" : "fill")).toLowerCase();
    if (fit === "fill" || fit === "cover")
      return { l: cl, t: ct, r: cr, b: cb };
    const scale = fit === "none" ? 1 : fit === "scale-down" ? Math.min(1, cw / iw, ch / ih) : Math.min(cw / iw, ch / ih);
    const dw = iw * scale, dh = ih * scale;
    const parts = (s.objectPosition || "50% 50%").trim().split(/\s+/);
    const off = (tok, gap) => {
      if (!tok || tok === "center")
        return gap * 0.5;
      if (tok === "left" || tok === "top")
        return 0;
      if (tok === "right" || tok === "bottom")
        return gap;
      if (tok.endsWith("%")) {
        const p = parseFloat(tok);
        return Number.isFinite(p) ? gap * (p / 100) : gap * 0.5;
      }
      const p = parseFloat(tok);
      return Number.isFinite(p) ? p : gap * 0.5;
    };
    const pl = cl + off(parts[0], cw - dw), pt = ct + off(parts[1] ?? parts[0], ch - dh);
    return { l: Math.max(cl, pl), t: Math.max(ct, pt), r: Math.min(cr, pl + dw), b: Math.min(cb, pt + dh) };
  };
  const isOpaqueCover = (el, px, py) => {
    if (!g.getComputedStyle)
      return false;
    const s = g.getComputedStyle(el);
    if (!s)
      return false;
    let op = 1;
    for (let p = el;p; p = p.parentElement) {
      const ps = g.getComputedStyle(p);
      if (ps?.opacity) {
        const v = Number(ps.opacity);
        if (Number.isFinite(v))
          op *= Math.max(0, Math.min(1, v));
        if (op < 0.9)
          return false;
      }
    }
    if (s.pointerEvents !== "none" && px !== undefined && py !== undefined) {
      const box = mediaPaintedBox(el, s);
      if (box && px >= box.l && px <= box.r && py >= box.t && py <= box.b)
        return true;
    }
    return bgAlpha(s.backgroundColor) * op >= 0.9;
  };
  let passThrough = null;
  const passThroughOf = () => {
    if (passThrough !== null)
      return passThrough;
    passThrough = [];
    if (!g.getComputedStyle || !doc.body)
      return passThrough;
    const all = doc.querySelectorAll("*");
    for (let i = 0;i < all.length; i++) {
      const n = all[i];
      if (n === doc.body || n === doc.documentElement)
        continue;
      const s = g.getComputedStyle(n);
      if (!s || s.pointerEvents !== "none" || s.display === "none" || s.visibility === "hidden" || !isOpaqueCover(n))
        continue;
      let layered = false;
      for (let p = n;p && p !== doc.body && p !== doc.documentElement; p = p.parentElement) {
        const ps = g.getComputedStyle(p);
        const tag = p.tagName ? String(p.tagName).toUpperCase() : "";
        if (tag === "DIALOG" || DIALOG_ROLE.test(p.getAttribute?.("role") ?? "") || p.getAttribute?.("aria-modal") === "true" || ps?.position === "fixed" || ps?.position === "sticky") {
          layered = true;
          break;
        }
      }
      if (!layered)
        continue;
      const br = n.getBoundingClientRect();
      if (br.width > 0 && br.height > 0)
        passThrough.push(n);
    }
    return passThrough;
  };
  const isUncovered = (el, r, headingRoot) => {
    const requireAll = headingRoot !== undefined;
    const vw = g.innerWidth ?? 0, vh = g.innerHeight ?? 0;
    if (typeof doc.elementsFromPoint !== "function" || !g.getComputedStyle || !(vw > 0 && vh > 0))
      return true;
    const left = r.left ?? 0, right = r.right ?? left + r.width;
    if (r.bottom <= 0 || r.top >= vh || right <= 0 || left >= vw)
      return true;
    const vl = Math.max(0, left), vr = Math.min(vw, right), vt = Math.max(0, r.top), vb = Math.min(vh, r.bottom);
    if (vr <= vl || vb <= vt)
      return true;
    const cx = (vl + vr) / 2, cy = (vt + vb) / 2, dx = (vr - vl) * 0.35, dy = (vb - vt) * 0.35;
    const pts = passThroughOf();
    const probe = g.getComputedStyle(el)?.pointerEvents === "none" ? [...pts, el] : [...pts];
    if (headingRoot) {
      const stackKids = [];
      const kids = headingRoot.childNodes;
      if (kids) {
        for (let i = 0;i < kids.length; i++)
          if (kids[i].nodeType === 1)
            stackKids.push(kids[i]);
      }
      while (stackKids.length > 0) {
        const k = stackKids.pop();
        const ks = g.getComputedStyle(k);
        if (ks && ks.pointerEvents === "none" && ks.display !== "none" && ks.visibility !== "hidden")
          probe.push(k);
        const sub = k.childNodes;
        if (sub) {
          for (let i = 0;i < sub.length; i++)
            if (sub[i].nodeType === 1)
              stackKids.push(sub[i]);
        }
      }
    }
    const saved = [];
    try {
      for (let i = 0;i < probe.length; i++) {
        const n = probe[i], st = n.style;
        if (!st || typeof st.setProperty !== "function")
          continue;
        saved.push({ el: n, val: st.getPropertyValue?.("pointer-events") ?? "", prio: st.getPropertyPriority?.("pointer-events") ?? "" });
        st.setProperty("pointer-events", "auto", "important");
      }
      for (const [px, py] of [[cx, cy], [cx - dx, cy - dy], [cx + dx, cy - dy], [cx - dx, cy + dy], [cx + dx, cy + dy]]) {
        let stack;
        try {
          stack = doc.elementsFromPoint(px, py) ?? [];
        } catch {
          return true;
        }
        let hit = false;
        for (let i = 0;i < stack.length; i++) {
          const node = stack[i];
          if (node === el || !requireAll && el.contains?.(node) || node.contains?.(el) || node === doc.body || node === doc.documentElement)
            break;
          if (isOpaqueCover(node, px, py)) {
            hit = true;
            break;
          }
        }
        if (requireAll) {
          if (hit)
            return false;
        } else if (!hit) {
          return true;
        }
      }
      return requireAll;
    } finally {
      for (let i = saved.length - 1;i >= 0; i--) {
        const { el: n, val, prio } = saved[i];
        if (val)
          n.style?.setProperty?.("pointer-events", val, prio);
        else
          n.style?.removeProperty?.("pointer-events");
      }
    }
  };
  const rawTextRange = (raw, normFrom, normTo) => {
    const isWs = (ch) => ch === " " || /\s/.test(ch);
    let i = 0, n = 0, start = -1, end = raw.length;
    while (i < raw.length && isWs(raw.charAt(i)))
      i++;
    while (i < raw.length) {
      if (n === normFrom && start < 0)
        start = i;
      if (isWs(raw.charAt(i))) {
        while (i < raw.length && isWs(raw.charAt(i)))
          i++;
        if (i < raw.length) {
          n++;
          if (n === normTo) {
            end = i;
            break;
          }
        }
      } else {
        i++;
        n++;
        if (n === normTo) {
          end = i;
          break;
        }
      }
    }
    const s = Math.max(0, Math.min(raw.length, start < 0 ? 0 : start));
    return [s, Math.max(s, Math.min(raw.length, end))];
  };
  const isCopyUncovered = (rootEl, want, clipBox) => {
    const vw = g.innerWidth ?? 0, vh = g.innerHeight ?? 0;
    if (typeof doc.createRange !== "function" || typeof doc.elementsFromPoint !== "function" || !g.getComputedStyle || !(vw > 0 && vh > 0) || !rootEl.childNodes) {
      return isUncovered(rootEl, clipBox);
    }
    const SKIP = /^(?:SCRIPT|STYLE|NOSCRIPT|TEMPLATE|OPTION|TITLE|HEAD)$/;
    const runs = [];
    let out = "", pendingSpace = false;
    const pushSpace = () => {
      if (out.length > 0)
        pendingSpace = true;
    };
    const pushText = (raw, owner, textNode) => {
      const clean = raw.replace(/\u00a0/g, " ").replace(/[\u2018\u2019]/g, "'").replace(/[\u201c\u201d]/g, '"').replace(/\s+/g, " ").toLowerCase();
      if (!clean)
        return;
      const leadSpace = clean.charAt(0) === " ", trailSpace = clean.charAt(clean.length - 1) === " ", bodyStr = clean.trim();
      if (!bodyStr) {
        pushSpace();
        return;
      }
      if ((pendingSpace || leadSpace) && out.length > 0)
        out += " ";
      const start = out.length;
      out += bodyStr;
      runs.push({ start, end: out.length, el: owner, node: textNode });
      pendingSpace = trailSpace;
    };
    const walk = (n) => {
      const tag = n.tagName ? String(n.tagName).toUpperCase() : "";
      if (SKIP.test(tag) || n.hasAttribute?.("hidden"))
        return;
      if (tag === "BR") {
        pushSpace();
        return;
      }
      const st = g.getComputedStyle?.(n);
      if (st && (st.display === "none" || st.opacity !== undefined && st.opacity !== "" && Number(st.opacity) <= 0))
        return;
      const isContents = st?.display === "contents";
      const disp = st?.display ?? "";
      const block = !st || disp !== "inline" && !isContents && disp.indexOf("inline-") !== 0;
      const selfHidden = Boolean(st && (st.visibility === "hidden" || st.visibility === "collapse"));
      if (block)
        pushSpace();
      const kids = n.childNodes;
      if (kids) {
        for (let i = 0;i < kids.length; i++) {
          const child = kids[i];
          if (child.nodeType === 3) {
            if (!selfHidden && child.nodeValue)
              pushText(child.nodeValue, n, child);
          } else if (child.nodeType === 1)
            walk(child);
        }
      }
      if (block)
        pushSpace();
    };
    walk(rootEl);
    if (out.indexOf(want) < 0)
      return isUncovered(rootEl, clipBox);
    const cl = clipBox.left ?? 0, cr = clipBox.right ?? cl + clipBox.width, { top: ct, bottom: cb } = clipBox;
    for (let at = out.indexOf(want);at >= 0; at = out.indexOf(want, at + 1)) {
      const end = at + want.length;
      let anyRun = false, anyInView = false, anyUncovered = false;
      for (let i = 0;i < runs.length; i++) {
        const run = runs[i];
        if (run.end <= at)
          continue;
        if (run.start >= end)
          break;
        anyRun = true;
        try {
          const [rs, re] = rawTextRange(run.node.nodeValue || "", Math.max(at, run.start) - run.start, Math.min(end, run.end) - run.start);
          if (re <= rs)
            continue;
          const range = doc.createRange();
          range.setStart(run.node, rs);
          range.setEnd(run.node, re);
          const list = typeof range.getClientRects === "function" ? range.getClientRects() : [range.getBoundingClientRect()];
          let anyRect = false;
          for (let j = 0;j < list.length; j++) {
            const rr = list[j];
            if (!(rr.width > 0 && rr.height > 0))
              continue;
            const rl = Math.max(cl, rr.left ?? 0), rt = Math.max(ct, rr.top), rrRight = Math.min(cr, rr.right ?? (rr.left ?? 0) + rr.width), rb = Math.min(cb, rr.bottom);
            if (!(rrRight > rl && rb > rt))
              continue;
            anyRect = true;
            if (rb <= 0 || rt >= vh || rrRight <= 0 || rl >= vw)
              continue;
            anyInView = true;
            if (isUncovered(run.el, { left: rl, top: rt, right: rrRight, bottom: rb, width: rrRight - rl, height: rb - rt })) {
              anyUncovered = true;
              break;
            }
          }
          if (anyUncovered)
            break;
          if (!anyRect) {
            if (isUncovered(run.el, clipBox)) {
              anyUncovered = true;
              break;
            }
            anyInView = true;
          }
        } catch {
          if (isUncovered(run.el, clipBox)) {
            anyUncovered = true;
            break;
          }
          anyInView = true;
        }
      }
      if (!anyRun || anyUncovered || !anyInView)
        return true;
    }
    return false;
  };
  const isHeadingUncovered = (rootEl, want, clipBox) => {
    const createRange = doc.createRange;
    const vw = g.innerWidth ?? 0, vh = g.innerHeight ?? 0;
    if (typeof createRange !== "function" || !rootEl.childNodes)
      return isUncovered(rootEl, clipBox);
    const isClip = (v) => v === "hidden" || v === "clip" || v === "scroll" || v === "auto" || v === "overlay";
    let anyText = false, allClear = true, visText = "";
    const walkText = (n, hidden) => {
      if (!allClear)
        return;
      if (n.nodeType === 3) {
        const val = n.nodeValue ?? "";
        if (hidden || !val)
          return;
        if (!val.trim()) {
          if (visText)
            visText += " ";
          return;
        }
        const owner = n.parentElement ?? rootEl;
        try {
          const wordRe = /\S+/g;
          let m;
          while ((m = wordRe.exec(val)) !== null) {
            const range = createRange.call(doc);
            range.setStart(n, m.index);
            range.setEnd(n, m.index + m[0].length);
            const list = typeof range.getClientRects === "function" ? range.getClientRects() : [range.getBoundingClientRect()];
            let wordHasRect = false;
            for (let j = 0;j < list.length; j++) {
              const rr = list[j];
              if (!(rr.width > 0 && rr.height > 0))
                continue;
              wordHasRect = true;
              anyText = true;
              const rrL = rr.left ?? 0, rrR = rr.right ?? rrL + rr.width;
              let cr = clipToAncestors(owner, { left: rrL, top: rr.top, right: rrR, bottom: rr.bottom, width: rrR - rrL, height: rr.bottom - rr.top });
              const ownerSt = g.getComputedStyle?.(owner);
              if (ownerSt && (isClip(ownerSt.overflowX || ownerSt.overflow) || isClip(ownerSt.overflowY || ownerSt.overflow))) {
                const ob = clipRectOf(owner, ownerSt);
                const cl = isClip(ownerSt.overflowX || ownerSt.overflow) ? Math.max(cr.left ?? rrL, ob.left ?? rrL) : cr.left ?? rrL;
                const crR = isClip(ownerSt.overflowX || ownerSt.overflow) ? Math.min(cr.right ?? rrR, ob.right ?? rrR) : cr.right ?? rrR;
                const ct = isClip(ownerSt.overflowY || ownerSt.overflow) ? Math.max(cr.top, ob.top) : cr.top;
                const cb = isClip(ownerSt.overflowY || ownerSt.overflow) ? Math.min(cr.bottom, ob.bottom) : cr.bottom;
                cr = { left: cl, top: ct, right: crR, bottom: cb, width: Math.max(0, crR - cl), height: Math.max(0, cb - ct) };
              }
              if (cr.width < rrR - rrL - 1 || cr.height < rr.bottom - rr.top - 1) {
                allClear = false;
                return;
              }
              if (inView && vw > 0 && vh > 0 && (rrL < -0.5 || rrR > vw + 0.5 || rr.top < -0.5 || rr.bottom > vh + 0.5)) {
                allClear = false;
                return;
              }
              if (vw > 0 && vh > 0 && rr.bottom > 0 && rr.top < vh && rrR > 0 && rrL < vw) {
                if (!isUncovered(owner, { left: rrL, top: rr.top, right: rrR, bottom: rr.bottom, width: rrR - rrL, height: rr.bottom - rr.top }, rootEl)) {
                  allClear = false;
                  return;
                }
              }
            }
            if (!wordHasRect) {
              allClear = false;
              return;
            }
          }
          visText += val;
        } catch {
          allClear = false;
        }
        return;
      }
      if (n.nodeType !== 1)
        return;
      const tag = String(n.tagName ?? "").toUpperCase();
      if (tag === "SCRIPT" || tag === "STYLE" || tag === "NOSCRIPT" || tag === "TEMPLATE")
        return;
      if (tag === "BR") {
        if (visText)
          visText += " ";
        return;
      }
      const st = g.getComputedStyle?.(n);
      if (st && (st.display === "none" || st.opacity !== undefined && st.opacity !== "" && Number(st.opacity) <= 0))
        return;
      const disp = st?.display ?? "";
      const block = !st || disp !== "inline" && disp !== "contents" && disp.indexOf("inline-") !== 0;
      if (block && visText)
        visText += " ";
      const nextHidden = st?.visibility === "hidden" || st?.visibility === "collapse" ? true : st?.visibility === "visible" ? false : hidden;
      const kids = n.childNodes;
      if (kids)
        for (let j = 0;j < kids.length; j++)
          walkText(kids[j], nextHidden);
      if (block && visText)
        visText += " ";
    };
    walkText(rootEl, false);
    return anyText && allClear && norm(visText) === want;
  };
  const push = (el, marker, recordHidden = true) => {
    const raw = el.getBoundingClientRect();
    const shut = shutAbove(el);
    if (raw.width <= 0 || raw.height <= 0 || shut) {
      if (recordHidden && shut)
        hidden.push({ el, marker });
      return;
    }
    const r = clipToAncestors(el, raw);
    const uncovered = marker.charAt(0) === "^" ? isHeadingUncovered(el, marker.slice(1), r) : marker.charAt(0) === "~" ? isCopyUncovered(el, marker.slice(1), r) : isUncovered(el, r);
    if (r.width <= 0 || r.height <= 0 || inView && !shownNow(el, r) || !uncovered) {
      return;
    }
    hits.push({ top: r.top + g.scrollY, bottom: r.bottom + g.scrollY, marker });
  };
  function createCssVarPageResolver(doc, win, opts) {
    const d = doc;
    const w = win;
    const maxPerRule = opts?.maxPerRule ?? 200;
    const maxMatched = opts?.maxMatched ?? 400;
    const acceptOwner = opts?.acceptOwner;
    const modResolver = opts?.modResolver;
    const MOD_GROUP_RE = /:is\(\.-?[A-Za-z_][A-Za-z0-9_-]*(?:,\[class[\^*]="[^"]+"\])+\)/;
    const ROOT_ONLY = /^(?::root|html|:where\(\s*(?::root|html)\s*\)|:is\(\s*(?::root|html)\s*\))$/i;
    const UNLAYERED = [];
    const PROP_LAYER = [-1];
    const STYLE_KW = /^(?:none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset)$/i;
    const WIDTH_KW = /^(?:thin|medium|thick|0|[+-]?\d*\.?\d+(?:px|em|rem|ch|pt|pc|in|cm|mm|vw|vh|vmin|vmax|ex|cap|ic|lh|rlh|cqw|cqh))$/i;
    const LEN_PCT_RE = /^(?:0|[+-]?\d*\.?\d+(?:px|em|rem|ch|pt|pc|in|cm|mm|vw|vh|vmin|vmax|ex|cap|ic|lh|rlh|cqw|cqh|%)|calc\(|min\(|max\(|clamp\()/i;
    const NUM_RE = /^[+-]?(?:\d+\.?\d*|\.\d+)$/;
    const parseDecls = (cssText) => {
      const res = [];
      let depth = 0, quote = "", start = 0;
      const add = (raw) => {
        let dp = 0, q = "", colon = -1;
        for (let i = 0;i < raw.length; i++) {
          const ch = raw.charAt(i);
          if (ch === "\\") {
            i++;
            continue;
          }
          if (q) {
            if (ch === q)
              q = "";
            continue;
          }
          if (ch === '"' || ch === "'") {
            q = ch;
            continue;
          }
          if (ch === "(")
            dp++;
          else if (ch === ")")
            dp = Math.max(0, dp - 1);
          else if (ch === ":" && dp === 0) {
            colon = i;
            break;
          }
        }
        if (colon <= 0)
          return;
        const rawProp = raw.slice(0, colon).trim();
        let val = raw.slice(colon + 1).trim();
        if (!rawProp || !val)
          return;
        let important = false;
        const imp = /\s*!\s*important\s*$/i.exec(val);
        if (imp) {
          important = true;
          val = val.slice(0, imp.index).trim();
        }
        if (!val)
          return;
        res.push([rawProp.slice(0, 2) === "--" ? rawProp : rawProp.toLowerCase(), val, important]);
      };
      for (let i = 0;i < cssText.length; i++) {
        const ch = cssText.charAt(i);
        if (ch === "\\") {
          i++;
          continue;
        }
        if (quote) {
          if (ch === quote)
            quote = "";
          continue;
        }
        if (ch === '"' || ch === "'") {
          quote = ch;
          continue;
        }
        if (ch === "(")
          depth++;
        else if (ch === ")")
          depth = Math.max(0, depth - 1);
        else if (ch === ";" && depth === 0) {
          add(cssText.slice(start, i));
          start = i + 1;
        }
      }
      if (start < cssText.length)
        add(cssText.slice(start));
      return res;
    };
    const extractVarRefs = (val) => {
      if (val.indexOf("--") < 0 || !/\bvar\s*\(/i.test(val))
        return [];
      const out = [];
      const walk = (s, outers) => {
        const re = /\bvar\(\s*(--[A-Za-z0-9_-]+)\s*(,|\))/gi;
        let idx = 0;
        while (idx < s.length) {
          re.lastIndex = idx;
          const m = re.exec(s);
          if (!m)
            break;
          const name = m[1];
          out.push({ name, outerVars: outers });
          if (m[2] === ",") {
            let dp = 1, q = "", j = m.index + m[0].length;
            const fbStart = j;
            for (;j < s.length && dp > 0; j++) {
              const ch = s.charAt(j);
              if (ch === "\\") {
                j++;
                continue;
              }
              if (q) {
                if (ch === q)
                  q = "";
                continue;
              }
              if (ch === '"' || ch === "'") {
                q = ch;
                continue;
              }
              if (ch === "(")
                dp++;
              else if (ch === ")")
                dp--;
            }
            if (dp === 0) {
              const fb = s.slice(fbStart, j - 1);
              if (fb.indexOf("--") >= 0 && outers.length < 4)
                walk(fb, [...outers, name]);
              idx = j;
            } else
              idx = m.index + m[0].length;
          } else
            idx = m.index + m[0].length;
        }
      };
      walk(val, []);
      return out;
    };
    const splitBranches = (sel) => {
      const res = [];
      let dp = 0, q = "", start = 0;
      for (let i = 0;i < sel.length; i++) {
        const ch = sel.charAt(i);
        if (ch === "\\") {
          i++;
          continue;
        }
        if (q) {
          if (ch === q)
            q = "";
          continue;
        }
        if (ch === '"' || ch === "'") {
          q = ch;
          continue;
        }
        if (ch === "(" || ch === "[")
          dp++;
        else if (ch === ")" || ch === "]")
          dp = Math.max(0, dp - 1);
        else if (ch === "," && dp === 0) {
          const s = sel.slice(start, i).trim();
          if (s)
            res.push(s);
          start = i + 1;
        }
      }
      const tail = sel.slice(start).trim();
      if (tail)
        res.push(tail);
      return res;
    };
    const splitCssTokens = (s, splitSlash = false) => {
      const out = [];
      let dp = 0, q = "", st = -1;
      const flush = (end) => {
        if (st >= 0) {
          out.push(s.slice(st, end));
          st = -1;
        }
      };
      for (let i = 0;i < s.length; i++) {
        const ch = s.charAt(i);
        if (ch === "\\") {
          if (st < 0)
            st = i;
          i++;
          continue;
        }
        if (q) {
          if (ch === q)
            q = "";
          continue;
        }
        if (ch === '"' || ch === "'") {
          if (st < 0)
            st = i;
          q = ch;
          continue;
        }
        if (ch === "(") {
          if (st < 0)
            st = i;
          dp++;
          continue;
        }
        if (ch === ")") {
          dp = Math.max(0, dp - 1);
          continue;
        }
        if (dp === 0 && splitSlash && ch === "/") {
          flush(i);
          out.push("/");
          continue;
        }
        if (dp === 0 && /\s/.test(ch)) {
          flush(i);
          continue;
        }
        if (st < 0)
          st = i;
      }
      flush(s.length);
      return out;
    };
    const selSpec = (sel) => {
      let a = 0, b = 0, c = 0;
      const cmpSpec = (x, y) => x[0] - y[0] || x[1] - y[1] || x[2] - y[2];
      let i = 0;
      while (i < sel.length) {
        const ch = sel.charAt(i);
        if (ch === "\\") {
          i += 2;
          continue;
        }
        if (ch === "[") {
          b++;
          let dp = 1, q = "", j = i + 1;
          for (;j < sel.length && dp > 0; j++) {
            const x = sel.charAt(j);
            if (x === "\\") {
              j++;
              continue;
            }
            if (q) {
              if (x === q)
                q = "";
              continue;
            }
            if (x === '"' || x === "'") {
              q = x;
              continue;
            }
            if (x === "[")
              dp++;
            else if (x === "]")
              dp--;
          }
          i = j;
          continue;
        }
        if (ch === "#") {
          a++;
          i++;
          while (i < sel.length && /[\w\\-]/.test(sel.charAt(i)))
            i++;
          continue;
        }
        if (ch === ".") {
          b++;
          i++;
          while (i < sel.length && /[\w\\-]/.test(sel.charAt(i)))
            i++;
          continue;
        }
        if (ch === ":") {
          const dbl = sel.charAt(i + 1) === ":";
          i += dbl ? 2 : 1;
          const start = i;
          while (i < sel.length && /[\w-]/.test(sel.charAt(i)))
            i++;
          const name = sel.slice(start, i).toLowerCase();
          let arg = "";
          if (sel.charAt(i) === "(") {
            let dp = 1, q = "", j = i + 1;
            for (;j < sel.length && dp > 0; j++) {
              const x = sel.charAt(j);
              if (x === "\\") {
                j++;
                continue;
              }
              if (q) {
                if (x === q)
                  q = "";
                continue;
              }
              if (x === '"' || x === "'") {
                q = x;
                continue;
              }
              if (x === "(")
                dp++;
              else if (x === ")")
                dp--;
            }
            arg = sel.slice(i + 1, j - 1);
            i = j;
          }
          if (dbl || name === "before" || name === "after" || name === "first-line" || name === "first-letter") {
            c++;
            continue;
          }
          if (name === "where")
            continue;
          if (name === "is" || name === "not" || name === "has") {
            let best = [0, 0, 0];
            for (const br of splitBranches(arg)) {
              const sp = selSpec(br);
              if (cmpSpec(sp, best) > 0)
                best = sp;
            }
            a += best[0];
            b += best[1];
            c += best[2];
            continue;
          }
          if ((name === "nth-child" || name === "nth-last-child") && /\bof\s+/i.test(arg)) {
            b++;
            const ofIdx = arg.toLowerCase().indexOf(" of ");
            if (ofIdx >= 0) {
              let best = [0, 0, 0];
              for (const br of splitBranches(arg.slice(ofIdx + 4))) {
                const sp = selSpec(br);
                if (cmpSpec(sp, best) > 0)
                  best = sp;
              }
              a += best[0];
              b += best[1];
              c += best[2];
            }
            continue;
          }
          b++;
          continue;
        }
        if (/[A-Za-z_-]/.test(ch)) {
          c++;
          while (i < sel.length && /[\w\\-]/.test(sel.charAt(i)))
            i++;
          continue;
        }
        i++;
      }
      return [a, b, c];
    };
    const cmpLayer = (a, b) => {
      if (a === b)
        return 0;
      const aProp = a.length > 0 && a[0] === -1, bProp = b.length > 0 && b[0] === -1;
      if (aProp || bProp)
        return aProp === bProp ? 0 : aProp ? -1 : 1;
      if (a.length === 0 || b.length === 0)
        return a.length === b.length ? 0 : a.length === 0 ? 1 : -1;
      const n = Math.min(a.length, b.length);
      for (let i = 0;i < n; i++)
        if (a[i] !== b[i])
          return a[i] - b[i];
      return b.length - a.length;
    };
    const scopeDistance = (el, scopes) => {
      if (!scopes || scopes.length === 0)
        return 1 / 0;
      const innerRoot = scopes[scopes.length - 1];
      let dist = 0;
      for (let p = el;p; p = p.parentElement, dist++) {
        try {
          if (p.matches?.(innerRoot))
            return dist;
        } catch {
          return 1 / 0;
        }
      }
      return 1 / 0;
    };
    const beats = (other, mine, el) => {
      if (other.important !== mine.important)
        return other.important;
      if (other.inline !== mine.inline)
        return other.inline;
      if (!other.inline) {
        const lc = cmpLayer(other.layer, mine.layer);
        if (lc !== 0) {
          if (other.layer[0] === -1)
            return false;
          if (mine.layer[0] === -1)
            return true;
          return other.important ? lc < 0 : lc > 0;
        }
      }
      if (other.spec[0] !== mine.spec[0])
        return other.spec[0] > mine.spec[0];
      if (other.spec[1] !== mine.spec[1])
        return other.spec[1] > mine.spec[1];
      if (other.spec[2] !== mine.spec[2])
        return other.spec[2] > mine.spec[2];
      if (el && (other.scopes?.length || mine.scopes?.length)) {
        const od = scopeDistance(el, other.scopes), md = scopeDistance(el, mine.scopes);
        if (od !== md)
          return od < md;
      }
      return other.order > mine.order;
    };
    const normCond = (s) => s.replace(/\s+/g, " ").replace(/\(\s+/g, "(").replace(/\s+\)/g, ")").replace(/\s*:\s*/g, ":").trim().toLowerCase();
    const isDefaultMedia = (mt) => !mt.trim() || /^(?:all|screen)$/i.test(mt.trim());
    const stripFnCalls = (s, fnRe) => {
      let out = "", i = 0;
      while (i < s.length) {
        fnRe.lastIndex = i;
        const hit = fnRe.exec(s);
        if (!hit) {
          out += s.slice(i);
          break;
        }
        out += s.slice(i, hit.index);
        let dp = 1, q = "", j = hit.index + hit[0].length;
        for (;j < s.length && dp > 0; j++) {
          const ch = s.charAt(j);
          if (ch === "\\") {
            j++;
            continue;
          }
          if (q) {
            if (ch === q)
              q = "";
            continue;
          }
          if (ch === '"' || ch === "'") {
            q = ch;
            continue;
          }
          if (ch === "(")
            dp++;
          else if (ch === ")")
            dp--;
        }
        i = j;
      }
      return out;
    };
    const logicalSide = (side, elCs) => {
      const wm = (elCs?.writingMode || "horizontal-tb").toLowerCase();
      const rtl = (elCs?.direction || "ltr").toLowerCase() === "rtl";
      if (wm === "vertical-rl" || wm === "sideways-rl")
        return side === "bs" ? "r" : side === "be" ? "l" : side === "is" ? rtl ? "b" : "t" : rtl ? "t" : "b";
      if (wm === "vertical-lr")
        return side === "bs" ? "l" : side === "be" ? "r" : side === "is" ? rtl ? "b" : "t" : rtl ? "t" : "b";
      if (wm === "sideways-lr")
        return side === "bs" ? "l" : side === "be" ? "r" : side === "is" ? rtl ? "t" : "b" : rtl ? "b" : "t";
      return side === "bs" ? "t" : side === "be" ? "b" : side === "is" ? rtl ? "r" : "l" : rtl ? "l" : "r";
    };
    const logicalBlockAxes = (elCs) => {
      const wm = (elCs?.writingMode || "horizontal-tb").toLowerCase();
      return wm === "vertical-rl" || wm === "vertical-lr" || wm === "sideways-rl" || wm === "sideways-lr" ? ["l", "r"] : ["t", "b"];
    };
    const logicalInlineAxes = (elCs) => {
      const wm = (elCs?.writingMode || "horizontal-tb").toLowerCase();
      return wm === "vertical-rl" || wm === "vertical-lr" || wm === "sideways-rl" || wm === "sideways-lr" ? ["t", "b"] : ["l", "r"];
    };
    const logicalCorner = (corner, elCs) => {
      const b = logicalSide(corner[0] === "s" ? "bs" : "be", elCs);
      const i = logicalSide(corner[1] === "s" ? "is" : "ie", elCs);
      return b === "t" || b === "b" ? `${b}${i}` : `${i}${b}`;
    };
    const sideAxes = (side, elCs) => {
      if (side === "top")
        return ["t"];
      if (side === "right")
        return ["r"];
      if (side === "bottom")
        return ["b"];
      if (side === "left")
        return ["l"];
      if (side === "block")
        return logicalBlockAxes(elCs);
      if (side === "inline")
        return logicalInlineAxes(elCs);
      if (side === "block-start")
        return [logicalSide("bs", elCs)];
      if (side === "block-end")
        return [logicalSide("be", elCs)];
      if (side === "inline-start")
        return [logicalSide("is", elCs)];
      if (side === "inline-end")
        return [logicalSide("ie", elCs)];
      return null;
    };
    const ALL_BORDER_PROPS = [
      "border",
      "border-color",
      "border-width",
      "border-style",
      "border-top",
      "border-right",
      "border-bottom",
      "border-left",
      "border-block",
      "border-inline",
      "border-block-start",
      "border-block-end",
      "border-inline-start",
      "border-inline-end",
      "border-top-color",
      "border-right-color",
      "border-bottom-color",
      "border-left-color",
      "border-top-width",
      "border-right-width",
      "border-bottom-width",
      "border-left-width",
      "border-top-style",
      "border-right-style",
      "border-bottom-style",
      "border-left-style",
      "border-block-color",
      "border-inline-color",
      "border-block-start-color",
      "border-block-end-color",
      "border-inline-start-color",
      "border-inline-end-color",
      "border-block-width",
      "border-inline-width",
      "border-block-start-width",
      "border-block-end-width",
      "border-inline-start-width",
      "border-inline-end-width",
      "border-block-style",
      "border-inline-style",
      "border-block-start-style",
      "border-block-end-style",
      "border-inline-start-style",
      "border-inline-end-style"
    ];
    const propFamily = (prop) => {
      const out = [prop, "all"];
      if (prop.indexOf("background-") === 0)
        out.push("background");
      else if (prop === "background")
        out.push("background-color", "background-image", "background-position", "background-size", "background-repeat", "background-origin", "background-clip", "background-attachment");
      else if (prop === "border-radius" || prop.indexOf("-radius") > 0)
        out.push("border-radius", "border-top-left-radius", "border-top-right-radius", "border-bottom-right-radius", "border-bottom-left-radius", "border-start-start-radius", "border-start-end-radius", "border-end-start-radius", "border-end-end-radius");
      else if (prop === "border" || prop.indexOf("border-") === 0 && prop.indexOf("border-spacing") !== 0 && prop.indexOf("border-collapse") !== 0 && prop.indexOf("border-image") !== 0)
        out.push(...ALL_BORDER_PROPS);
      else if (prop === "outline" || prop.indexOf("outline-") === 0 && prop !== "outline-offset")
        out.push("outline", "outline-color", "outline-width", "outline-style");
      else if (prop === "margin" || prop.indexOf("margin-") === 0)
        out.push("margin", "margin-top", "margin-right", "margin-bottom", "margin-left", "margin-inline", "margin-block", "margin-inline-start", "margin-inline-end", "margin-block-start", "margin-block-end");
      else if (prop === "padding" || prop.indexOf("padding-") === 0)
        out.push("padding", "padding-top", "padding-right", "padding-bottom", "padding-left", "padding-inline", "padding-block", "padding-inline-start", "padding-inline-end", "padding-block-start", "padding-block-end");
      else if (prop === "text-decoration" || prop.indexOf("text-decoration-") === 0)
        out.push("text-decoration", "text-decoration-line", "text-decoration-style", "text-decoration-color", "text-decoration-thickness");
      else if (prop === "column-rule" || prop.indexOf("column-rule-") === 0)
        out.push("column-rule", "column-rule-width", "column-rule-style", "column-rule-color");
      else if (prop === "font" || prop.indexOf("font-") === 0 || prop === "line-height")
        out.push("font", "font-style", "font-variant", "font-weight", "font-stretch", "font-size", "line-height", "font-family");
      else if (prop === "list-style" || prop.indexOf("list-style-") === 0)
        out.push("list-style", "list-style-type", "list-style-position", "list-style-image");
      else if (prop === "overflow" || prop === "overflow-x" || prop === "overflow-y")
        out.push("overflow", "overflow-x", "overflow-y");
      else if (prop === "inset" || prop.indexOf("inset-") === 0 || prop === "top" || prop === "right" || prop === "bottom" || prop === "left")
        out.push("inset", "top", "right", "bottom", "left", "inset-inline", "inset-block", "inset-inline-start", "inset-inline-end", "inset-block-start", "inset-block-end");
      else if (prop === "gap" || prop === "row-gap" || prop === "column-gap")
        out.push("gap", "row-gap", "column-gap");
      else if (prop === "flex" || prop === "flex-grow" || prop === "flex-shrink" || prop === "flex-basis")
        out.push("flex", "flex-grow", "flex-shrink", "flex-basis");
      else if (prop === "flex-flow" || prop === "flex-direction" || prop === "flex-wrap")
        out.push("flex-flow", "flex-direction", "flex-wrap");
      else if (prop === "grid" || prop === "grid-template" || prop.indexOf("grid-template-") === 0 || prop.indexOf("grid-auto-") === 0)
        out.push("grid", "grid-template", "grid-template-rows", "grid-template-columns", "grid-template-areas", "grid-auto-rows", "grid-auto-columns", "grid-auto-flow");
      else if (prop === "grid-area" || prop === "grid-column" || prop === "grid-row" || prop.indexOf("grid-column-") === 0 || prop.indexOf("grid-row-") === 0)
        out.push("grid-area", "grid-column", "grid-row", "grid-column-start", "grid-column-end", "grid-row-start", "grid-row-end");
      else if (prop === "place-items" || prop === "align-items" || prop === "justify-items")
        out.push("place-items", "align-items", "justify-items");
      else if (prop === "place-content" || prop === "align-content" || prop === "justify-content")
        out.push("place-content", "align-content", "justify-content");
      else if (prop === "place-self" || prop === "align-self" || prop === "justify-self")
        out.push("place-self", "align-self", "justify-self");
      else if (prop === "width" || prop === "height" || prop === "inline-size" || prop === "block-size")
        out.push("width", "height", "inline-size", "block-size");
      else if (prop === "min-width" || prop === "min-height" || prop === "min-inline-size" || prop === "min-block-size")
        out.push("min-width", "min-height", "min-inline-size", "min-block-size");
      else if (prop === "max-width" || prop === "max-height" || prop === "max-inline-size" || prop === "max-block-size")
        out.push("max-width", "max-height", "max-inline-size", "max-block-size");
      else if (prop === "color")
        out.push("-webkit-text-fill-color");
      return out;
    };
    const propAxes = (p, elCs) => {
      const isVertSz = /^(?:vertical|sideways)-/i.test(elCs?.writingMode || "");
      if (p === "width")
        return { grp: "sz", axes: ["w"] };
      if (p === "height")
        return { grp: "sz", axes: ["h"] };
      if (p === "inline-size")
        return { grp: "sz", axes: [isVertSz ? "h" : "w"] };
      if (p === "block-size")
        return { grp: "sz", axes: [isVertSz ? "w" : "h"] };
      if (p === "min-width")
        return { grp: "minsz", axes: ["w"] };
      if (p === "min-height")
        return { grp: "minsz", axes: ["h"] };
      if (p === "min-inline-size")
        return { grp: "minsz", axes: [isVertSz ? "h" : "w"] };
      if (p === "min-block-size")
        return { grp: "minsz", axes: [isVertSz ? "w" : "h"] };
      if (p === "max-width")
        return { grp: "maxsz", axes: ["w"] };
      if (p === "max-height")
        return { grp: "maxsz", axes: ["h"] };
      if (p === "max-inline-size")
        return { grp: "maxsz", axes: [isVertSz ? "h" : "w"] };
      if (p === "max-block-size")
        return { grp: "maxsz", axes: [isVertSz ? "w" : "h"] };
      if (p === "gap")
        return { grp: "gap", axes: ["r", "c"] };
      if (p === "row-gap")
        return { grp: "gap", axes: ["r"] };
      if (p === "column-gap")
        return { grp: "gap", axes: ["c"] };
      if (p === "overflow")
        return { grp: "ovf", axes: ["x", "y"] };
      if (p === "overflow-x")
        return { grp: "ovf", axes: ["x"] };
      if (p === "overflow-y")
        return { grp: "ovf", axes: ["y"] };
      if (p === "flex")
        return { grp: "flex", axes: ["g", "s", "b"] };
      if (p === "flex-grow")
        return { grp: "flex", axes: ["g"] };
      if (p === "flex-shrink")
        return { grp: "flex", axes: ["s"] };
      if (p === "flex-basis")
        return { grp: "flex", axes: ["b"] };
      if (p === "flex-flow")
        return { grp: "ff", axes: ["d", "w"] };
      if (p === "flex-direction")
        return { grp: "ff", axes: ["d"] };
      if (p === "flex-wrap")
        return { grp: "ff", axes: ["w"] };
      if (p === "font")
        return { grp: "font", axes: ["st", "va", "we", "sr", "sz", "lh", "fm"] };
      if (p === "font-style")
        return { grp: "font", axes: ["st"] };
      if (p === "font-variant")
        return { grp: "font", axes: ["va"] };
      if (p === "font-weight")
        return { grp: "font", axes: ["we"] };
      if (p === "font-stretch")
        return { grp: "font", axes: ["sr"] };
      if (p === "font-size")
        return { grp: "font", axes: ["sz"] };
      if (p === "line-height")
        return { grp: "font", axes: ["lh"] };
      if (p === "font-family")
        return { grp: "font", axes: ["fm"] };
      if (p === "outline")
        return { grp: "out", axes: ["w", "s", "c"] };
      if (p === "outline-width")
        return { grp: "out", axes: ["w"] };
      if (p === "outline-style")
        return { grp: "out", axes: ["s"] };
      if (p === "outline-color")
        return { grp: "out", axes: ["c"] };
      if (p === "column-rule")
        return { grp: "cr", axes: ["w", "s", "c"] };
      if (p === "column-rule-width")
        return { grp: "cr", axes: ["w"] };
      if (p === "column-rule-style")
        return { grp: "cr", axes: ["s"] };
      if (p === "column-rule-color")
        return { grp: "cr", axes: ["c"] };
      if (p === "text-decoration")
        return { grp: "td", axes: ["l", "s", "c", "t"] };
      if (p === "text-decoration-line")
        return { grp: "td", axes: ["l"] };
      if (p === "text-decoration-style")
        return { grp: "td", axes: ["s"] };
      if (p === "text-decoration-color")
        return { grp: "td", axes: ["c"] };
      if (p === "text-decoration-thickness")
        return { grp: "td", axes: ["t"] };
      if (p === "list-style")
        return { grp: "ls", axes: ["t", "p", "i"] };
      if (p === "list-style-type")
        return { grp: "ls", axes: ["t"] };
      if (p === "list-style-position")
        return { grp: "ls", axes: ["p"] };
      if (p === "list-style-image")
        return { grp: "ls", axes: ["i"] };
      if (p === "place-items")
        return { grp: "pi", axes: ["a", "j"] };
      if (p === "align-items")
        return { grp: "pi", axes: ["a"] };
      if (p === "justify-items")
        return { grp: "pi", axes: ["j"] };
      if (p === "place-content")
        return { grp: "pc", axes: ["a", "j"] };
      if (p === "align-content")
        return { grp: "pc", axes: ["a"] };
      if (p === "justify-content")
        return { grp: "pc", axes: ["j"] };
      if (p === "place-self")
        return { grp: "ps", axes: ["a", "j"] };
      if (p === "align-self")
        return { grp: "ps", axes: ["a"] };
      if (p === "justify-self")
        return { grp: "ps", axes: ["j"] };
      if (p === "grid-area")
        return { grp: "ga", axes: ["rs", "cs", "re", "ce"] };
      if (p === "grid-row")
        return { grp: "ga", axes: ["rs", "re"] };
      if (p === "grid-column")
        return { grp: "ga", axes: ["cs", "ce"] };
      if (p === "grid-row-start")
        return { grp: "ga", axes: ["rs"] };
      if (p === "grid-row-end")
        return { grp: "ga", axes: ["re"] };
      if (p === "grid-column-start")
        return { grp: "ga", axes: ["cs"] };
      if (p === "grid-column-end")
        return { grp: "ga", axes: ["ce"] };
      if (p === "grid")
        return { grp: "gr", axes: ["tr", "tc", "ta", "ar", "ac", "af"] };
      if (p === "grid-template")
        return { grp: "gr", axes: ["tr", "tc", "ta"] };
      if (p === "grid-template-rows")
        return { grp: "gr", axes: ["tr"] };
      if (p === "grid-template-columns")
        return { grp: "gr", axes: ["tc"] };
      if (p === "grid-template-areas")
        return { grp: "gr", axes: ["ta"] };
      if (p === "grid-auto-rows")
        return { grp: "gr", axes: ["ar"] };
      if (p === "grid-auto-columns")
        return { grp: "gr", axes: ["ac"] };
      if (p === "grid-auto-flow")
        return { grp: "gr", axes: ["af"] };
      if (p === "border-radius")
        return { grp: "rad", axes: ["tl", "tr", "br", "bl"] };
      if (p === "border-top-left-radius")
        return { grp: "rad", axes: ["tl"] };
      if (p === "border-top-right-radius")
        return { grp: "rad", axes: ["tr"] };
      if (p === "border-bottom-right-radius")
        return { grp: "rad", axes: ["br"] };
      if (p === "border-bottom-left-radius")
        return { grp: "rad", axes: ["bl"] };
      if (p === "border-start-start-radius")
        return { grp: "rad", axes: [logicalCorner("ss", elCs)] };
      if (p === "border-start-end-radius")
        return { grp: "rad", axes: [logicalCorner("se", elCs)] };
      if (p === "border-end-start-radius")
        return { grp: "rad", axes: [logicalCorner("es", elCs)] };
      if (p === "border-end-end-radius")
        return { grp: "rad", axes: [logicalCorner("ee", elCs)] };
      if (p === "border")
        return { grp: "b", axes: ["t-w", "t-s", "t-c", "r-w", "r-s", "r-c", "b-w", "b-s", "b-c", "l-w", "l-s", "l-c"] };
      const bMatch = /^border-(?:(top|right|bottom|left|block|inline|block-start|block-end|inline-start|inline-end)(?:-(color|width|style))?|(color|width|style))$/.exec(p);
      if (bMatch) {
        const sides = bMatch[1] ? sideAxes(bMatch[1], elCs) : ["t", "r", "b", "l"];
        const slot = bMatch[2] || bMatch[3];
        if (sides) {
          const subs = slot === "width" ? ["w"] : slot === "style" ? ["s"] : slot === "color" ? ["c"] : ["w", "s", "c"];
          const axes = [];
          for (const s of sides)
            for (const sub of subs)
              axes.push(`${s}-${sub}`);
          return { grp: "b", axes };
        }
      }
      const base = p === "top" || p === "right" || p === "bottom" || p === "left" ? "inset" : p.split("-")[0];
      if (base !== "padding" && base !== "margin" && base !== "inset")
        return null;
      if (p === base)
        return { grp: base, axes: ["t", "r", "b", "l"] };
      const side = base === "inset" ? p.replace(/^inset-/, "") : p.slice(base.length + 1);
      const sa = sideAxes(side, elCs);
      return sa ? { grp: base, axes: sa } : null;
    };
    const bgImageOverridesBg = (targetVal, elCs, targetVar) => {
      const noImg = stripFnCalls(targetVal, /\b(?:url|image-set|(?:repeating-)?(?:linear|radial|conic)-gradient)\s*\(/gi);
      const layers = splitBranches(noImg);
      const lastLayer = layers[layers.length - 1] ?? noImg;
      let topVarCount = 0, singleVarSlice = "", vi = 0;
      const varRe = /\bvar\s*\(/gi;
      while (vi < lastLayer.length) {
        varRe.lastIndex = vi;
        const hit = varRe.exec(lastLayer);
        if (!hit)
          break;
        let dp = 1, q = "", j = hit.index + hit[0].length;
        for (;j < lastLayer.length && dp > 0; j++) {
          const ch = lastLayer.charAt(j);
          if (ch === "\\") {
            j++;
            continue;
          }
          if (q) {
            if (ch === q)
              q = "";
            continue;
          }
          if (ch === '"' || ch === "'") {
            q = ch;
            continue;
          }
          if (ch === "(")
            dp++;
          else if (ch === ")")
            dp--;
        }
        topVarCount++;
        singleVarSlice = lastLayer.slice(hit.index, j);
        vi = j;
      }
      if (topVarCount !== 1)
        return true;
      if (targetVar && !extractVarRefs(singleVarSlice).some((r) => r.name === targetVar))
        return true;
      if (elCs?.backgroundColor === "rgba(0, 0, 0, 0)" || elCs?.backgroundColor === "transparent")
        return true;
      const rest = stripFnCalls(lastLayer, /\bvar\s*\(/gi);
      if (/#[0-9a-f]{3,8}\b|\b(?:rgba?|hsla?|oklch|oklab|lch|lab|hwb|color|color-mix)\s*\(/i.test(rest))
        return true;
      const nonKw = rest.replace(/\b(?:none|center|top|bottom|left|right|cover|contain|auto|repeat|no-repeat|repeat-x|repeat-y|space|round|scroll|fixed|local|border-box|padding-box|content-box|text)\b/gi, "").replace(/[+-]?\d*\.?\d+(?:[a-z%]+)?/gi, "").replace(/[\s/,()]+/g, "");
      return /[a-z]/i.test(nonKw);
    };
    const isPureColorToken = (raw) => {
      const t = raw.trim();
      if (!t || splitCssTokens(t, true).length !== 1)
        return false;
      if (/^(?:url|image-set|(?:repeating-)?(?:linear|radial|conic)-gradient|calc|min|max|clamp)\s*\(/i.test(t))
        return false;
      if (/^(?:#[0-9a-f]{3,8}|(?:rgba?|hsla?|oklch|oklab|lch|lab|hwb|color|color-mix|light-dark)\s*\([\s\S]*\))$/i.test(t))
        return true;
      if (/^(?:none|center|top|bottom|left|right|cover|contain|auto|repeat|no-repeat|repeat-x|repeat-y|space|round|scroll|fixed|local|border-box|padding-box|content-box|text)$/i.test(t))
        return false;
      if (/^[+-]?(?:\d+\.?\d*|\.\d+)(?:[a-z%]+)?$/i.test(t))
        return false;
      return /^[a-z]+$/i.test(t);
    };
    const bgColorOverridesBg = (targetVal, elCs, targetVar, resolveVal) => {
      if (!/url\(|gradient\(|image-set\(/i.test(targetVal) && (!elCs?.backgroundImage || elCs.backgroundImage === "none"))
        return true;
      if (!targetVar)
        return false;
      const layers = splitBranches(targetVal);
      if (layers.length === 0)
        return false;
      for (let i = 0;i < layers.length - 1; i++) {
        if (extractVarRefs(layers[i]).some((r) => r.name === targetVar))
          return false;
      }
      const lastLayer = layers[layers.length - 1];
      const toks = splitCssTokens(lastLayer, true);
      let sawTarget = false;
      for (let i = 0;i < toks.length; i++) {
        const tok = toks[i];
        if (!extractVarRefs(tok).some((r) => r.name === targetVar))
          continue;
        sawTarget = true;
        if (i > 0 && toks[i - 1] === "/" || i + 1 < toks.length && toks[i + 1] === "/")
          return false;
        if (/^(?:url|image-set|(?:repeating-)?(?:linear|radial|conic)-gradient|calc|min|max|clamp)\s*\(/i.test(tok))
          return false;
        if (/^(?:rgba?|hsla?|oklch|oklab|lch|lab|hwb|color|color-mix|light-dark)\s*\(/i.test(tok))
          continue;
        if (/^var\s*\(/i.test(tok)) {
          const res = resolveVal ? resolveVal(tok) : null;
          if (res !== null && res !== tok) {
            if (!isPureColorToken(res))
              return false;
            continue;
          }
          return false;
        }
        return false;
      }
      return sawTarget;
    };
    const propOverrides = (winnerProp, targetProp, targetVal, elCs, targetVar, resolveVal) => {
      if (winnerProp === targetProp || winnerProp === "all")
        return true;
      const wa = propAxes(winnerProp, elCs), ta = propAxes(targetProp, elCs);
      if (wa && ta && wa.grp === ta.grp)
        return ta.axes.every((ax) => wa.axes.indexOf(ax) >= 0);
      if (winnerProp === "background" && targetProp.indexOf("background-") === 0)
        return true;
      if (winnerProp === "background-color" && targetProp === "background")
        return bgColorOverridesBg(targetVal, elCs, targetVar, resolveVal);
      if (winnerProp === "background-image" && targetProp === "background")
        return bgImageOverridesBg(targetVal, elCs, targetVar);
      return false;
    };
    let varIndex = null;
    const buildVarIndex = () => {
      if (varIndex)
        return varIndex;
      const consumers = new Map;
      const aliases = new Map;
      const varDefs = new Map;
      const propDecls = new Map;
      const propRuleVars = new Set;
      const nonInheritingVars = new Set;
      const kfProps = new Map;
      const inlineConsumers = new Map;
      const inlineAliases = new Map;
      const consumedProps = new Set;
      const activeRules = [];
      const pushMap = (map, key, item) => {
        let arr = map.get(key);
        if (!arr) {
          arr = [];
          map.set(key, arr);
        }
        arr.push(item);
      };
      const SKIP_PROP = /^(?:(?:-[a-z]+-)?(?:transition|animation|will-change)(?:-|$)|cursor$|caret-color$|pointer-events$|user-select$|touch-action$|scroll-behavior$|overscroll-behavior$|counter-(?:reset|increment|set)$|quotes$|speak$|voice-)/i;
      const INTERACT_RE = /:(hover|focus-visible|focus-within|focus|active|visited)(?![\w-])|\[\s*data-(hovered|hover|focus-visible|focus-within|focused|focus|pressed|active|starting-style|ending-style|entering|exiting|enter|leave)(?:\s*=\s*(?:"(?:true|)"|'(?:true|)'|true)\s*(?:[is]\s*)?)?\s*\]/i;
      const PSEUDO_EL_RE = /::|:(?:before|after|placeholder|selection|marker|first-line|first-letter|backdrop|file-selector-button)(?![\w-])/i;
      const stripNot = (sel) => {
        let out = "", i = 0;
        while (i < sel.length) {
          const at = sel.toLowerCase().indexOf(":not(", i);
          if (at < 0) {
            out += sel.slice(i);
            break;
          }
          out += sel.slice(i, at);
          let dp = 1, q = "", j = at + 5;
          for (;j < sel.length && dp > 0; j++) {
            const ch = sel.charAt(j);
            if (ch === "\\") {
              j++;
              continue;
            }
            if (q) {
              if (ch === q)
                q = "";
              continue;
            }
            if (ch === '"' || ch === "'") {
              q = ch;
              continue;
            }
            if (ch === "(")
              dp++;
            else if (ch === ")")
              dp--;
          }
          i = j;
        }
        return out;
      };
      const combineNested = (parentSel, childSel) => splitBranches(childSel).map((c) => {
        let hasAmp = false, q = "", br = 0, out = "";
        for (let i = 0;i < c.length; i++) {
          const ch = c.charAt(i);
          if (ch === "\\") {
            out += c.slice(i, i + 2);
            i++;
            continue;
          }
          if (q) {
            out += ch;
            if (ch === q)
              q = "";
            continue;
          }
          if (ch === '"' || ch === "'") {
            q = ch;
            out += ch;
            continue;
          }
          if (ch === "[")
            br++;
          else if (ch === "]")
            br = Math.max(0, br - 1);
          else if (ch === "&" && br === 0) {
            hasAmp = true;
            out += `:is(${parentSel})`;
            continue;
          }
          out += ch;
        }
        return hasAmp ? out : `:is(${parentSel}) ${c}`;
      }).join(", ");
      const replaceScopeAmp = (scopeRoot, childSel) => splitBranches(childSel).map((c) => {
        let q = "", br = 0, out = "";
        for (let i = 0;i < c.length; i++) {
          const ch = c.charAt(i);
          if (ch === "\\") {
            out += c.slice(i, i + 2);
            i++;
            continue;
          }
          if (q) {
            out += ch;
            if (ch === q)
              q = "";
            continue;
          }
          if (ch === '"' || ch === "'") {
            q = ch;
            out += ch;
            continue;
          }
          if (ch === "[")
            br++;
          else if (ch === "]")
            br = Math.max(0, br - 1);
          else if (ch === "&" && br === 0) {
            out += `:where(${scopeRoot})`;
            continue;
          }
          out += ch;
        }
        return out;
      }).join(", ");
      const mediaMatches = (mt) => {
        const q = mt.trim();
        if (!q)
          return true;
        return typeof w.matchMedia === "function" && Boolean(w.matchMedia(q).matches);
      };
      const isExcludedMedia = (mt) => /\bprint\b/i.test(mt) || /prefers-reduced-motion/i.test(mt);
      const layerChildren = new Map;
      const layerCount = new Map;
      let anonLayer = 0, declOrder = 0, ruleCount = 0, truncated = false;
      const layerPathOf = (parentPath, rawName) => {
        const segs = rawName ? rawName.split(".").map((s) => s.trim()).filter(Boolean) : [`\x00anon${anonLayer++}`];
        const out = [...parentPath];
        for (const seg of segs) {
          const pk = out.join(".");
          const k = `${pk}\x00${seg}`;
          let idx = layerChildren.get(k);
          if (idx === undefined) {
            idx = layerCount.get(pk) ?? 0;
            layerCount.set(pk, idx + 1);
            layerChildren.set(k, idx);
          }
          out.push(idx);
        }
        return out;
      };
      const seenSheets = new Set;
      const addConsumedProps = (prop) => {
        for (const fp of propFamily(prop))
          consumedProps.add(fp);
        if (prop === "color") {
          consumedProps.add("fill");
          consumedProps.add("stroke");
        }
      };
      const walkRules = (rules, parentSel, layerPath, conds, blockerOnly, scopeRoots, depth) => {
        if (!rules)
          return;
        if (depth > 12 || ruleCount >= 20000) {
          truncated = true;
          return;
        }
        for (let i = 0;i < rules.length; i++) {
          if (ruleCount >= 20000) {
            truncated = true;
            return;
          }
          ruleCount++;
          const r = rules[i];
          if (!r)
            continue;
          const t = r.type;
          if (t === 7) {
            const kName = (r.name || (/^@(?:-[a-z]+-)?keyframes\s+([^\s{]+)/i.exec((r.cssText || "").slice(0, 80))?.[1] ?? "")).replace(/^["']|["']$/g, "").trim();
            if (kName && r.cssRules) {
              let set = kfProps.get(kName);
              if (!set) {
                set = new Set;
                kfProps.set(kName, set);
              }
              for (let ki = 0;ki < r.cssRules.length; ki++) {
                const kr = r.cssRules[ki];
                if (!kr?.style)
                  continue;
                const kRaw = kr.style.cssText || "";
                const kds = kRaw ? parseDecls(kRaw) : [];
                if (!kRaw && kr.style.length && kr.style.getPropertyValue) {
                  for (let kk = 0;kk < kr.style.length; kk++) {
                    const kp = kr.style[kk];
                    if (kp)
                      kds.push([kp.slice(0, 2) === "--" ? kp : kp.toLowerCase(), "", false]);
                  }
                }
                for (const [kp] of kds)
                  set.add(kp);
              }
            }
            continue;
          }
          if (t === 5 || t === 6 || t === 8)
            continue;
          if (t === 3) {
            const sh = r.styleSheet;
            if (!sh || sh.disabled || seenSheets.has(sh))
              continue;
            const rmt = r.media?.mediaText ?? "", smt = sh.media?.mediaText ?? "";
            if (!mediaMatches(rmt) || !mediaMatches(smt))
              continue;
            seenSheets.add(sh);
            const nextConds = [...conds];
            if (!isDefaultMedia(rmt))
              nextConds.push(`m:${normCond(rmt)}`);
            if (!isDefaultMedia(smt))
              nextConds.push(`m:${normCond(smt)}`);
            const impLayer = typeof r.layerName === "string" ? layerPathOf(layerPath, r.layerName) : layerPath;
            try {
              walkRules(sh.cssRules, parentSel, impLayer, nextConds, blockerOnly || isExcludedMedia(rmt) || isExcludedMedia(smt), scopeRoots, depth + 1);
            } catch {
              truncated = true;
            }
            continue;
          }
          if (t === 4) {
            const mt = r.conditionText || r.media?.mediaText || "";
            if (!mediaMatches(mt))
              continue;
            const nextConds = isDefaultMedia(mt) ? conds : [...conds, `m:${normCond(mt)}`];
            try {
              walkRules(r.cssRules, parentSel, layerPath, nextConds, blockerOnly || isExcludedMedia(mt), scopeRoots, depth + 1);
            } catch {
              truncated = true;
            }
            continue;
          }
          if (t === 12) {
            const ct = (r.conditionText || "").trim();
            if (ct && (!w.CSS || typeof w.CSS.supports !== "function" || !w.CSS.supports(ct)))
              continue;
            const nextConds = ct ? [...conds, `s:${normCond(ct)}`] : conds;
            try {
              walkRules(r.cssRules, parentSel, layerPath, nextConds, blockerOnly, scopeRoots, depth + 1);
            } catch {
              truncated = true;
            }
            continue;
          }
          const hasSel = typeof r.selectorText === "string";
          const isNestedDecl = !hasSel && Boolean(r.style && parentSel && !(typeof r.name === "string" && r.name.slice(0, 2) === "--") && !/^@/i.test((r.cssText || "").trimStart()));
          if ((hasSel || isNestedDecl) && r.style) {
            const fullSel = hasSel ? parentSel ? combineNested(parentSel, r.selectorText) : scopeRoots.length > 0 && r.selectorText.indexOf("&") >= 0 ? replaceScopeAmp(scopeRoots[scopeRoots.length - 1], r.selectorText) : r.selectorText : parentSel;
            let decls = [];
            const rawText = r.style.cssText || "";
            if (rawText)
              decls = parseDecls(rawText);
            else if (r.style.length && r.style.getPropertyValue) {
              for (let k = 0;k < r.style.length; k++) {
                const p = r.style[k];
                const v = (r.style.getPropertyValue(p) || "").trim();
                if (v)
                  decls.push([p.slice(0, 2) === "--" ? p : p.toLowerCase(), v, r.style.getPropertyPriority?.(p) === "important"]);
              }
            }
            const ruleScopes = scopeRoots.length > 0 ? scopeRoots : undefined;
            if (decls.length > 0) {
              const branches = splitBranches(fullSel).filter((b) => !PSEUDO_EL_RE.test(b)).map((sel) => ({
                sel,
                spec: selSpec(sel),
                intBlk: INTERACT_RE.test(stripNot(sel)) || Boolean(ruleScopes) && /:scope(?![\w-])/i.test(sel)
              }));
              if (branches.length > 0) {
                const condsKey = conds.length > 0 ? [...conds].sort().join("\t") : "";
                const orderedDecls = [];
                for (let di = 0;di < decls.length; di++) {
                  const prop = decls[di][0], val = decls[di][1], important = decls[di][2], order = ++declOrder;
                  orderedDecls.push([prop, val, important, order]);
                  if (prop.slice(0, 2) === "--") {
                    const refs = blockerOnly ? [] : extractVarRefs(val);
                    for (let b = 0;b < branches.length; b++) {
                      const br = branches[b], brBlk = blockerOnly || br.intBlk;
                      if (!brBlk) {
                        for (let rf = 0;rf < refs.length; rf++) {
                          pushMap(aliases, refs[rf].name, { target: prop, sel: ROOT_ONLY.test(br.sel) ? "" : br.sel, outerVars: refs[rf].outerVars, spec: br.spec, order, layer: layerPath, important, inline: false, ...ruleScopes ? { scopes: ruleScopes } : {} });
                        }
                      }
                      pushMap(varDefs, prop, { sel: br.sel, condsKey, ...brBlk ? { blockerOnly: true } : {}, spec: br.spec, order, layer: layerPath, important, inline: false, ...ruleScopes ? { scopes: ruleScopes } : {} });
                    }
                  } else if (!blockerOnly && !SKIP_PROP.test(prop) && val.indexOf("--") >= 0) {
                    const refs = extractVarRefs(val);
                    if (refs.length > 0) {
                      let anyEvidence = false;
                      for (let b = 0;b < branches.length; b++) {
                        const br = branches[b];
                        if (br.intBlk)
                          continue;
                        anyEvidence = true;
                        for (let rf = 0;rf < refs.length; rf++) {
                          pushMap(consumers, refs[rf].name, { sel: br.sel, prop, val, outerVars: refs[rf].outerVars, spec: br.spec, order, layer: layerPath, important, inline: false, ...ruleScopes ? { scopes: ruleScopes } : {} });
                        }
                      }
                      if (anyEvidence)
                        addConsumedProps(prop);
                    }
                  }
                }
                activeRules.push({ branches, layer: layerPath, ...ruleScopes ? { scopes: ruleScopes } : {}, decls: orderedDecls });
              }
            }
            try {
              if (r.cssRules && r.cssRules.length > 0)
                walkRules(r.cssRules, fullSel, layerPath, conds, blockerOnly, scopeRoots, depth + 1);
            } catch {}
            continue;
          }
          const head = (r.cssText || "").slice(0, 96);
          if (typeof r.name === "string" && r.name.slice(0, 2) === "--") {
            propRuleVars.add(r.name);
            if (r.inherits === false || /\binherits\s*:\s*false\b/i.test(r.cssText || ""))
              nonInheritingVars.add(r.name);
            continue;
          }
          const propMatch = /^@property\s+(--[A-Za-z0-9_-]+)/i.exec(head);
          if (propMatch) {
            propRuleVars.add(propMatch[1]);
            if (/\binherits\s*:\s*false\b/i.test(r.cssText || ""))
              nonInheritingVars.add(propMatch[1]);
            continue;
          }
          if ("containerName" in r || /^@container\b/i.test(head) || /^@starting-style\b/i.test(head)) {
            if (r.cssRules)
              try {
                walkRules(r.cssRules, parentSel, layerPath, conds, true, scopeRoots, depth + 1);
              } catch {
                truncated = true;
              }
            continue;
          }
          if ("start" in r || /^@scope\b/i.test(head)) {
            const scopeStart = (typeof r.start === "string" ? r.start : /^@scope\s*\(([^)]+)\)/i.exec(head)?.[1] ?? "").trim();
            const hasEnd = Boolean(r.end || /\bto\s*\(/i.test(head));
            const nextScopes = scopeStart ? [...scopeRoots, scopeStart] : scopeRoots;
            try {
              walkRules(r.cssRules, parentSel, layerPath, conds, blockerOnly || hasEnd || !scopeStart, nextScopes, depth + 1);
            } catch {
              truncated = true;
            }
            continue;
          }
          if (/^@layer\b/i.test(head)) {
            if (r.cssRules) {
              const rawName = (typeof r.name === "string" ? r.name : head.replace(/^@layer\s*/i, "").replace(/\{[\s\S]*/, "")).trim();
              const nextPath = layerPathOf(layerPath, rawName);
              try {
                walkRules(r.cssRules, parentSel, nextPath, conds, blockerOnly, scopeRoots, depth + 1);
              } catch {
                truncated = true;
              }
            } else {
              const names = r.nameList ?? head.replace(/^@layer\s*/i, "").replace(/;[\s\S]*/, "").split(",");
              for (const nm of names) {
                const trimmed = nm.trim();
                if (trimmed)
                  layerPathOf(layerPath, trimmed);
              }
            }
          }
        }
      };
      const walkSheetList = (sheets) => {
        if (!sheets)
          return;
        for (let i = 0;i < sheets.length; i++) {
          const sh = sheets[i];
          if (!sh || sh.disabled || seenSheets.has(sh))
            continue;
          const smt = sh.media?.mediaText ?? "";
          if (!mediaMatches(smt))
            continue;
          seenSheets.add(sh);
          const initConds = isDefaultMedia(smt) ? [] : [`m:${normCond(smt)}`];
          try {
            walkRules(sh.cssRules, "", UNLAYERED, initConds, isExcludedMedia(smt), [], 0);
          } catch {
            truncated = true;
          }
        }
      };
      walkSheetList(d.styleSheets);
      walkSheetList(d.adoptedStyleSheets);
      const styledEls = d.querySelectorAll('[style*="--"]');
      if (styledEls.length > 500)
        truncated = true;
      for (let i = 0;i < styledEls.length && i < 500; i++) {
        const el = styledEls[i];
        const raw = el.getAttribute?.("style") || "";
        if (!raw)
          continue;
        const ds = parseDecls(raw);
        for (let di = 0;di < ds.length; di++) {
          const prop = ds[di][0], val = ds[di][1], important = ds[di][2];
          if (prop.slice(0, 2) === "--") {
            for (const rf of extractVarRefs(val))
              pushMap(inlineAliases, rf.name, { el, target: prop, outerVars: rf.outerVars, important, inline: true, layer: UNLAYERED, spec: [0, 0, 0], order: di + 1 });
          } else if (!SKIP_PROP.test(prop) && val.indexOf("--") >= 0) {
            const refs = extractVarRefs(val);
            if (refs.length > 0) {
              addConsumedProps(prop);
              for (const rf of refs)
                pushMap(inlineConsumers, rf.name, { el, prop, val, outerVars: rf.outerVars, important, inline: true, layer: UNLAYERED, spec: [0, 0, 0], order: di + 1 });
            }
          }
        }
      }
      if (consumedProps.size > 0) {
        for (let r = 0;r < activeRules.length; r++) {
          const ar = activeRules[r];
          for (let di = 0;di < ar.decls.length; di++) {
            const prop = ar.decls[di][0], val = ar.decls[di][1], important = ar.decls[di][2], order = ar.decls[di][3];
            if (prop.slice(0, 2) === "--" || !consumedProps.has(prop))
              continue;
            for (let b = 0;b < ar.branches.length; b++) {
              const br = ar.branches[b];
              pushMap(propDecls, prop, { sel: br.sel, prop, val, spec: br.spec, order, layer: ar.layer, important, inline: false, ...ar.scopes ? { scopes: ar.scopes } : {} });
            }
          }
        }
      }
      varIndex = { consumers, aliases, varDefs, propDecls, propRuleVars, nonInheritingVars, kfProps, inlineConsumers, inlineAliases, truncated };
      return varIndex;
    };
    return (marker) => {
      const parts = marker.slice(1).split("\t");
      const varName = parts[0] || "", rawScope = parts[1] || "", conds = parts.slice(2).filter(Boolean);
      if (!varName)
        return [];
      const isPropMarker = rawScope === "@property";
      for (let i = 0;i < conds.length; i++) {
        const c = conds[i];
        if (c.slice(0, 2) === "m:") {
          const mq = c.slice(2);
          if (!isDefaultMedia(mq) && (typeof w.matchMedia !== "function" || !w.matchMedia(mq).matches))
            return [];
        } else if (c.slice(0, 2) === "s:") {
          if (!w.CSS || typeof w.CSS.supports !== "function" || !w.CSS.supports(c.slice(2)))
            return [];
        } else
          return [];
      }
      const markerCondsKey = conds.length > 0 ? conds.filter((c) => !(c.slice(0, 2) === "m:" && isDefaultMedia(c.slice(2)))).map((c) => `${c.slice(0, 2)}${normCond(c.slice(2))}`).sort().join("\t") : "";
      const idx = buildVarIndex();
      if (idx.truncated)
        return [];
      const docEl = d.documentElement ?? d.body ?? null;
      const isModScope = Boolean(rawScope && !isPropMarker && rawScope.indexOf(":is(.") >= 0 && (modResolver ? modResolver.hasModuleGroup(rawScope) : MOD_GROUP_RE.test(rawScope)));
      let defScope = "";
      if (rawScope && !isPropMarker) {
        if (isModScope) {
          if (!modResolver)
            return [];
          const resolved = modResolver.resolveCombined(rawScope, marker);
          if (!resolved)
            return [];
          defScope = resolved;
        } else {
          defScope = rawScope;
        }
      }
      const normSel = (s) => s.replace(/'/g, '"').replace(/\s+/g, " ").trim();
      const expandIsSel = (s, depth = 0) => {
        if (depth > 6 || s.indexOf(":is(") < 0)
          return [normSel(s)];
        let q = "", hit = -1;
        for (let i = 0;i < s.length; i++) {
          const ch = s.charAt(i);
          if (ch === "\\") {
            i++;
            continue;
          }
          if (q) {
            if (ch === q)
              q = "";
            continue;
          }
          if (ch === '"' || ch === "'") {
            q = ch;
            continue;
          }
          if (s.slice(i, i + 4).toLowerCase() === ":is(") {
            hit = i;
            break;
          }
        }
        if (hit < 0)
          return [normSel(s)];
        let dp = 1, qq = "", j = hit + 4;
        for (;j < s.length && dp > 0; j++) {
          const ch = s.charAt(j);
          if (ch === "\\") {
            j++;
            continue;
          }
          if (qq) {
            if (ch === qq)
              qq = "";
            continue;
          }
          if (ch === '"' || ch === "'") {
            qq = ch;
            continue;
          }
          if (ch === "(")
            dp++;
          else if (ch === ")")
            dp--;
        }
        if (dp !== 0)
          return [normSel(s)];
        const pre = s.slice(0, hit), inner = s.slice(hit + 4, j - 1), post = s.slice(j);
        const parts = splitBranches(inner);
        if (parts.length === 0 || parts.length > 16)
          return [normSel(s)];
        const out = [];
        for (let p = 0;p < parts.length && out.length < 16; p++) {
          for (const sub of expandIsSel(`${pre}${parts[p]}${post}`, depth + 1)) {
            if (out.length < 16 && out.indexOf(sub) < 0)
              out.push(sub);
          }
        }
        return out.length > 0 ? out : [normSel(s)];
      };
      const sameScope = (sel) => {
        if (!rawScope)
          return ROOT_ONLY.test(sel);
        if (isPropMarker)
          return false;
        if (isModScope) {
          if (!modResolver)
            return false;
          const ns = normSel(sel);
          if (modResolver.matchesScope(ns, rawScope, marker))
            return true;
          if (ns.indexOf(":is(") >= 0) {
            const expanded = expandIsSel(ns);
            for (let i = 0;i < expanded.length; i++) {
              if (modResolver.matchesScope(expanded[i], rawScope, marker))
                return true;
            }
          }
          return false;
        }
        const ns = normSel(sel), nr = normSel(rawScope);
        if (ns === nr)
          return true;
        if (ns.indexOf(":is(") >= 0) {
          const expanded = expandIsSel(ns);
          if (expanded.join(", ") === nr)
            return true;
          for (let i = 0;i < expanded.length; i++) {
            if (expanded[i] === nr)
              return true;
          }
        }
        return false;
      };
      const matchesEl = (el, sel, scopes) => {
        const okSel = ROOT_ONLY.test(sel) ? el === docEl : (() => {
          try {
            return Boolean(el.matches?.(sel));
          } catch {
            return false;
          }
        })();
        if (!okSel)
          return false;
        if (scopes && scopes.length > 0) {
          for (let i = 0;i < scopes.length; i++) {
            try {
              if (!el.closest?.(scopes[i]))
                return false;
            } catch {
              return false;
            }
          }
        }
        return true;
      };
      const getCS = (el) => typeof w.getComputedStyle === "function" ? w.getComputedStyle(el) : null;
      const fallbackActive = (el, outerVars) => {
        if (outerVars.length === 0)
          return true;
        const cs = getCS(el);
        if (!cs || typeof cs.getPropertyValue !== "function")
          return false;
        for (let i = 0;i < outerVars.length; i++)
          if ((cs.getPropertyValue(outerVars[i]) || "").trim() !== "")
            return false;
        return true;
      };
      const varDefinedOn = (el, v) => {
        const cs = getCS(el);
        if (!cs || typeof cs.getPropertyValue !== "function")
          return true;
        return (cs.getPropertyValue(v) || "").trim() !== "";
      };
      const resolveVarExpr = (el, expr, depth) => {
        if (depth > 8)
          return null;
        if (expr.indexOf("--") < 0 || !/\bvar\s*\(/i.test(expr))
          return expr;
        const cs = getCS(el);
        if (!cs || typeof cs.getPropertyValue !== "function")
          return expr;
        let out = "", i = 0;
        const re = /\bvar\s*\(/gi;
        while (i < expr.length) {
          re.lastIndex = i;
          const hit = re.exec(expr);
          if (!hit) {
            out += expr.slice(i);
            break;
          }
          out += expr.slice(i, hit.index);
          let dp = 1, q = "", j = hit.index + hit[0].length, comma = -1;
          const argStart = j;
          for (;j < expr.length && dp > 0; j++) {
            const ch = expr.charAt(j);
            if (ch === "\\") {
              j++;
              continue;
            }
            if (q) {
              if (ch === q)
                q = "";
              continue;
            }
            if (ch === '"' || ch === "'") {
              q = ch;
              continue;
            }
            if (ch === "(")
              dp++;
            else if (ch === ")")
              dp--;
            else if (ch === "," && dp === 1 && comma < 0)
              comma = j;
          }
          if (dp !== 0)
            return null;
          const nm = (comma >= 0 ? expr.slice(argStart, comma) : expr.slice(argStart, j - 1)).trim();
          if (!/^--[A-Za-z0-9_-]+$/.test(nm))
            return null;
          const rawVal = (cs.getPropertyValue(nm) || "").trim();
          if (rawVal !== "") {
            const sub = resolveVarExpr(el, rawVal, depth + 1);
            if (sub === null)
              return null;
            out += sub;
          } else if (comma >= 0) {
            const sub = resolveVarExpr(el, expr.slice(comma + 1, j - 1), depth + 1);
            if (sub === null)
              return null;
            out += sub;
          } else
            return null;
          i = j;
        }
        return out;
      };
      const supportsDecl = Boolean(w.CSS && typeof w.CSS.supports === "function" && w.CSS.supports("display", "block") && !w.CSS.supports("padding", "12"));
      const consumerValueValid = (el, prop, val) => {
        const resolved = resolveVarExpr(el, val, 0);
        if (resolved === null)
          return false;
        const trimmed = resolved.trim();
        if (!trimmed)
          return false;
        if (supportsDecl) {
          try {
            if (!w.CSS.supports(prop, trimmed))
              return false;
          } catch {
            return false;
          }
        }
        return true;
      };
      const isTransparentColor = (v) => {
        const t = (v || "").trim();
        if (!t)
          return false;
        if (/^transparent$/i.test(t))
          return true;
        if (/^(?:rgba?|hsla?)\(\s*[^,)]+,\s*[^,)]+,\s*[^,)]+,\s*(?:0(?:\.0+)?|\.0+)%?\s*\)$/i.test(t))
          return true;
        return /\(\s*[^)]*\/\s*(?:0(?:\.0+)?|\.0+)%?\s*\)$/i.test(t);
      };
      const classifyBorderSubSlots = (el, val, targetVar) => {
        const toks = splitCssTokens(val);
        const out = [];
        const add = (x) => {
          if (out.indexOf(x) < 0)
            out.push(x);
        };
        const classifyResolved = (rt) => STYLE_KW.test(rt) ? "s" : WIDTH_KW.test(rt) || /^(?:calc|min|max|clamp)\(/i.test(rt) ? "w" : "c";
        let hasStyle = false, hasWidth = false, hasColor = false;
        const targetToks = [];
        for (const tok of toks) {
          if (extractVarRefs(tok).some((r) => r.name === targetVar)) {
            targetToks.push(tok);
            continue;
          }
          const sub = tok.indexOf("--") >= 0 ? resolveVarExpr(el, tok, 0) : tok;
          if (!sub)
            continue;
          for (const rt of splitCssTokens(sub)) {
            const k = classifyResolved(rt);
            if (k === "s")
              hasStyle = true;
            else if (k === "w")
              hasWidth = true;
            else
              hasColor = true;
          }
        }
        for (const tok of targetToks) {
          const sub = resolveVarExpr(el, tok, 0);
          if (sub && sub !== tok) {
            for (const rt of splitCssTokens(sub))
              add(classifyResolved(rt));
          } else {
            if (!hasStyle && toks.length === 1)
              add("s");
            if (!hasWidth && (toks.length === 1 || hasStyle && hasColor))
              add("w");
            if (!hasColor && (toks.length === 1 || hasStyle))
              add("c");
          }
        }
        return out.length > 0 ? out : ["w", "s", "c"];
      };
      const targetShorthandAxes = (el, prop, val, targetVar, elCs) => {
        const baseAx = propAxes(prop, elCs);
        if (!baseAx || baseAx.axes.length <= 1)
          return null;
        const expandFlags = (rawTokens, splitSlash = false) => {
          const flags = [];
          for (const tok of rawTokens) {
            const hasT = extractVarRefs(tok).some((r) => r.name === targetVar);
            const sub = tok.indexOf("--") >= 0 ? resolveVarExpr(el, tok, 0) : null;
            const count = sub ? Math.max(1, splitCssTokens(sub, splitSlash).length) : 1;
            for (let k = 0;k < count; k++)
              flags.push(hasT);
          }
          return flags;
        };
        const pick4 = (flags, slots) => {
          const n = flags.length;
          if (n === 1)
            return flags[0] ? [...slots] : [];
          const out = [];
          const add = (ax) => {
            if (out.indexOf(ax) < 0)
              out.push(ax);
          };
          if (n === 2) {
            if (flags[0]) {
              add(slots[0]);
              add(slots[2]);
            }
            if (flags[1]) {
              add(slots[1]);
              add(slots[3]);
            }
            return out;
          }
          if (n === 3) {
            if (flags[0])
              add(slots[0]);
            if (flags[1]) {
              add(slots[1]);
              add(slots[3]);
            }
            if (flags[2])
              add(slots[2]);
            return out;
          }
          if (n === 4) {
            for (let k = 0;k < 4; k++)
              if (flags[k])
                add(slots[k]);
            return out;
          }
          return baseAx.axes;
        };
        if (prop === "border-radius") {
          const rawToks = splitCssTokens(val, true);
          const groups = [[]];
          for (const tok of rawToks) {
            if (tok === "/") {
              groups.push([]);
              continue;
            }
            const hasT = extractVarRefs(tok).some((r) => r.name === targetVar);
            const sub = tok.indexOf("--") >= 0 ? resolveVarExpr(el, tok, 0) : null;
            const subToks = sub ? splitCssTokens(sub, true) : [tok];
            for (const st of subToks) {
              if (st === "/")
                groups.push([]);
              else
                groups[groups.length - 1].push(hasT);
            }
          }
          if (groups.length > 2)
            return baseAx.axes;
          const out = [];
          for (const grp of groups) {
            if (grp.length === 0)
              continue;
            for (const ax of pick4(grp, ["tl", "tr", "br", "bl"]))
              if (out.indexOf(ax) < 0)
                out.push(ax);
          }
          return out;
        }
        if (baseAx.grp === "b") {
          const bSideOnly = /^border-(?:(top|right|bottom|left|block|inline|block-start|block-end|inline-start|inline-end))$/.exec(prop);
          if (prop === "border" || bSideOnly) {
            const sides = bSideOnly ? sideAxes(bSideOnly[1], elCs) : ["t", "r", "b", "l"];
            const subs = classifyBorderSubSlots(el, val, targetVar);
            const out = [];
            for (const s of sides)
              for (const sub of subs)
                out.push(`${s}-${sub}`);
            return out;
          }
          const bAllSlot = /^border-(color|width|style)$/.exec(prop);
          if (bAllSlot) {
            const sub = bAllSlot[1][0];
            const flags = expandFlags(splitCssTokens(val));
            return pick4(flags, [`t-${sub}`, `r-${sub}`, `b-${sub}`, `l-${sub}`]);
          }
          const bLogSlot = /^border-(block|inline)-(color|width|style)$/.exec(prop);
          if (bLogSlot) {
            const sub = bLogSlot[2][0];
            const flags = expandFlags(splitCssTokens(val));
            if (flags.length === 2) {
              const out = [];
              const s0 = bLogSlot[1] === "block" ? logicalSide("bs", elCs) : logicalSide("is", elCs);
              const s1 = bLogSlot[1] === "block" ? logicalSide("be", elCs) : logicalSide("ie", elCs);
              if (flags[0])
                out.push(`${s0}-${sub}`);
              if (flags[1])
                out.push(`${s1}-${sub}`);
              return out;
            }
            return baseAx.axes;
          }
        }
        if (prop === "outline" || prop === "column-rule")
          return classifyBorderSubSlots(el, val, targetVar);
        if (prop === "text-decoration") {
          const toks = splitCssTokens(val), out = [];
          const add = (x) => {
            if (out.indexOf(x) < 0)
              out.push(x);
          };
          const LINE_KW = /^(?:none|underline|overline|line-through|blink|spelling-error|grammar-error)$/i;
          const TSTYLE_KW = /^(?:solid|double|dotted|dashed|wavy)$/i;
          const THICK_KW = /^(?:auto|from-font)$/i;
          for (const tok of toks) {
            if (!extractVarRefs(tok).some((r) => r.name === targetVar))
              continue;
            const sub = resolveVarExpr(el, tok, 0);
            const parts = sub && sub !== tok ? splitCssTokens(sub) : [tok];
            for (const rt of parts) {
              if (LINE_KW.test(rt))
                add("l");
              else if (TSTYLE_KW.test(rt))
                add("s");
              else if (THICK_KW.test(rt) || LEN_PCT_RE.test(rt))
                add("t");
              else if (sub && sub !== tok)
                add("c");
              else {
                add("l");
                add("s");
                add("c");
                add("t");
              }
            }
          }
          return out.length > 0 ? out : baseAx.axes;
        }
        if (prop === "flex") {
          const rawToks = splitCssTokens(val);
          const flat = [];
          for (const tok of rawToks) {
            const hasT = extractVarRefs(tok).some((r) => r.name === targetVar);
            const sub = tok.indexOf("--") >= 0 ? resolveVarExpr(el, tok, 0) : null;
            const pieces = sub && sub !== tok ? splitCssTokens(sub) : [tok];
            for (const pc of pieces)
              flat.push({ text: pc, hasT });
          }
          const out = [];
          const add = (x) => {
            if (out.indexOf(x) < 0)
              out.push(x);
          };
          if (flat.length === 1) {
            if (!flat[0].hasT)
              return [];
            const tx = flat[0].text;
            if (NUM_RE.test(tx))
              return ["g"];
            if (LEN_PCT_RE.test(tx) || /^(?:content|max-content|min-content|fit-content)$/i.test(tx))
              return ["b"];
            return baseAx.axes;
          }
          if (flat.length === 2) {
            if (flat[0].hasT)
              add("g");
            if (flat[1].hasT)
              add(NUM_RE.test(flat[1].text) ? "s" : "b");
            return out.length > 0 ? out : baseAx.axes;
          }
          if (flat.length === 3) {
            if (flat[0].hasT)
              add("g");
            if (flat[1].hasT)
              add("s");
            if (flat[2].hasT)
              add("b");
            return out.length > 0 ? out : baseAx.axes;
          }
          return baseAx.axes;
        }
        if (prop === "flex-flow") {
          const toks = splitCssTokens(val), out = [];
          const add = (x) => {
            if (out.indexOf(x) < 0)
              out.push(x);
          };
          for (const tok of toks) {
            if (!extractVarRefs(tok).some((r) => r.name === targetVar))
              continue;
            const sub = resolveVarExpr(el, tok, 0);
            for (const rt of sub && sub !== tok ? splitCssTokens(sub) : [tok]) {
              if (/^(?:row|row-reverse|column|column-reverse)$/i.test(rt))
                add("d");
              else if (/^(?:nowrap|wrap|wrap-reverse)$/i.test(rt))
                add("w");
              else {
                add("d");
                add("w");
              }
            }
          }
          return out.length > 0 ? out : baseAx.axes;
        }
        if (prop === "font") {
          const rawToks = splitCssTokens(val, true);
          const flat = [];
          for (const tok of rawToks) {
            if (tok === "/") {
              flat.push({ text: "/", hasT: false });
              continue;
            }
            const hasT = extractVarRefs(tok).some((r) => r.name === targetVar);
            const sub = tok.indexOf("--") >= 0 ? resolveVarExpr(el, tok, 0) : null;
            for (const pc of sub && sub !== tok ? splitCssTokens(sub, true) : [tok])
              flat.push({ text: pc, hasT });
          }
          const SIZE_KW = /^(?:xx-small|x-small|small|medium|large|x-large|xx-large|xxx-large|smaller|larger)$/i;
          let slashIdx = -1, sizeIdx = -1;
          for (let i = 0;i < flat.length; i++)
            if (flat[i].text === "/") {
              slashIdx = i;
              break;
            }
          if (slashIdx > 0)
            sizeIdx = slashIdx - 1;
          else
            for (let i = 0;i < flat.length; i++)
              if (LEN_PCT_RE.test(flat[i].text) || SIZE_KW.test(flat[i].text)) {
                sizeIdx = i;
                break;
              }
          if (sizeIdx < 0)
            return baseAx.axes;
          const out = [];
          const add = (x) => {
            if (out.indexOf(x) < 0)
              out.push(x);
          };
          for (let i = 0;i < flat.length; i++) {
            if (!flat[i].hasT)
              continue;
            const tx = flat[i].text;
            if (i < sizeIdx) {
              if (/^(?:italic|oblique)$/i.test(tx))
                add("st");
              else if (/^(?:bold|bolder|lighter|\d{2,4})$/i.test(tx))
                add("we");
              else if (/^small-caps$/i.test(tx))
                add("va");
              else if (/^(?:ultra-|extra-|semi-)?(?:condensed|expanded)$/i.test(tx))
                add("sr");
              else {
                add("st");
                add("va");
                add("we");
                add("sr");
              }
            } else if (i === sizeIdx)
              add("sz");
            else if (slashIdx > 0 && i === slashIdx + 1)
              add("lh");
            else
              add("fm");
          }
          return out.length > 0 ? out : baseAx.axes;
        }
        if (prop === "list-style") {
          const toks = splitCssTokens(val), out = [];
          const add = (x) => {
            if (out.indexOf(x) < 0)
              out.push(x);
          };
          for (const tok of toks) {
            if (!extractVarRefs(tok).some((r) => r.name === targetVar))
              continue;
            const sub = resolveVarExpr(el, tok, 0);
            for (const rt of sub && sub !== tok ? splitCssTokens(sub) : [tok]) {
              if (/^(?:inside|outside)$/i.test(rt))
                add("p");
              else if (/^(?:url|linear-gradient|radial-gradient|image-set)\(/i.test(rt))
                add("i");
              else if (/^none$/i.test(rt)) {
                add("t");
                add("i");
              } else if (sub && sub !== tok)
                add("t");
              else {
                add("t");
                add("p");
                add("i");
              }
            }
          }
          return out.length > 0 ? out : baseAx.axes;
        }
        if (prop === "grid-column" || prop === "grid-row" || prop === "grid-area") {
          const segs = [false];
          for (const tok of splitCssTokens(val, true)) {
            if (tok === "/") {
              segs.push(false);
              continue;
            }
            if (extractVarRefs(tok).some((r) => r.name === targetVar))
              segs[segs.length - 1] = true;
          }
          const slots = prop === "grid-column" ? ["cs", "ce"] : prop === "grid-row" ? ["rs", "re"] : ["rs", "cs", "re", "ce"];
          if (segs.length === 1)
            return segs[0] ? [...slots] : [];
          const out = [];
          for (let i = 0;i < segs.length && i < slots.length; i++)
            if (segs[i])
              out.push(slots[i]);
          return out.length > 0 ? out : baseAx.axes;
        }
        if (prop === "grid-template") {
          const segs = [false];
          for (const tok of splitCssTokens(val, true)) {
            if (tok === "/") {
              segs.push(false);
              continue;
            }
            if (extractVarRefs(tok).some((r) => r.name === targetVar))
              segs[segs.length - 1] = true;
          }
          if (segs.length === 2) {
            const out = [];
            if (segs[0]) {
              out.push("tr");
              out.push("ta");
            }
            if (segs[1])
              out.push("tc");
            return out.length > 0 ? out : baseAx.axes;
          }
          return baseAx.axes;
        }
        const flags = expandFlags(splitCssTokens(val));
        if (flags.length === 1)
          return flags[0] ? [...baseAx.axes] : [];
        if (prop === "gap" || prop === "overflow" || prop === "place-items" || prop === "place-content" || prop === "place-self") {
          if (flags.length === 2) {
            const out = [];
            if (flags[0])
              out.push(baseAx.axes[0]);
            if (flags[1])
              out.push(baseAx.axes[1]);
            return out;
          }
          return baseAx.axes;
        }
        if (prop === "padding-block" || prop === "margin-block" || prop === "inset-block") {
          if (flags.length === 2) {
            const out = [];
            if (flags[0])
              out.push(logicalSide("bs", elCs));
            if (flags[1])
              out.push(logicalSide("be", elCs));
            return out;
          }
          return baseAx.axes;
        }
        if (prop === "padding-inline" || prop === "margin-inline" || prop === "inset-inline") {
          if (flags.length === 2) {
            const out = [];
            if (flags[0])
              out.push(logicalSide("is", elCs));
            if (flags[1])
              out.push(logicalSide("ie", elCs));
            return out;
          }
          return baseAx.axes;
        }
        return pick4(flags, ["t", "r", "b", "l"]);
      };
      const SVG_SHAPE = /^(?:PATH|CIRCLE|RECT|POLYGON|POLYLINE|ELLIPSE|LINE|TEXT|TSPAN|USE)$/;
      const SVG_SKIP = /^(?:DEFS|CLIPPATH|MASK|SYMBOL|PATTERN|TITLE|DESC|METADATA|STYLE|SCRIPT|FILTER|LINEARGRADIENT|RADIALGRADIENT)$/;
      const winningDeclOn = (node, props) => {
        let best = null;
        const rawIn = node.getAttribute?.("style") || "";
        if (rawIn) {
          const ids = parseDecls(rawIn);
          for (let i = 0;i < ids.length; i++) {
            const ip = ids[i][0];
            if (props.indexOf(ip) < 0)
              continue;
            const r = { prop: ip, val: ids[i][1], important: ids[i][2], inline: true, layer: UNLAYERED, spec: [0, 0, 0], order: i + 1 };
            if (!best || beats(r, best, node))
              best = r;
          }
        }
        for (const fp of props) {
          for (const dl of idx.propDecls.get(fp) ?? []) {
            if (!matchesEl(node, dl.sel, dl.scopes))
              continue;
            if (!best || beats(dl, best, node))
              best = dl;
          }
        }
        return best ? { prop: best.prop, val: best.val } : null;
      };
      const svgPaintUsesCurrentColor = (leaf, paintProp) => {
        for (let p = leaf;p; p = p.parentElement) {
          const wd = winningDeclOn(p, [paintProp, "all"]);
          if (wd) {
            const raw = wd.val.trim();
            if (/\bcurrentcolor\b/i.test(raw))
              return true;
            if (raw.indexOf("--") >= 0) {
              const res = resolveVarExpr(p, raw, 0);
              if (res && /\bcurrentcolor\b/i.test(res))
                return true;
            }
            if (/^(?:inherit|unset|revert|revert-layer)$/i.test(raw))
              continue;
            return false;
          }
          const attr = (p.getAttribute?.(paintProp) || "").trim();
          if (attr) {
            if (/^currentcolor$/i.test(attr))
              return true;
            if (/^(?:inherit|unset)$/i.test(attr))
              continue;
            return false;
          }
        }
        return false;
      };
      const svgShapeOwner = (node, ncs) => {
        let effVis = ncs?.visibility;
        let shapeOp = 1;
        for (let a = node;a; a = a.parentElement) {
          const acs = a === node ? ncs : getCS(a);
          if (acs?.display === "none")
            return null;
          if (!effVis && acs?.visibility)
            effVis = acs.visibility;
          if (acs?.opacity !== undefined && acs.opacity !== "") {
            const v = Number(acs.opacity);
            if (Number.isFinite(v)) {
              shapeOp *= v;
              if (shapeOp <= 0)
                return null;
            }
          }
        }
        if (effVis === "hidden" || effVis === "collapse")
          return null;
        const r = typeof node.getBoundingClientRect === "function" ? node.getBoundingClientRect() : null;
        if (!r)
          return node;
        return r.width > 0 && r.height > 0 ? node : null;
      };
      const svgColorShapeOwner = (node, ncs) => {
        const canFill = (node.tagName || "").toUpperCase() !== "LINE";
        const fillActive = canFill && (!ncs || ncs.fill === undefined || ncs.fill !== "none" && !isTransparentColor(ncs.fill) && Number(ncs.fillOpacity ?? "1") > 0);
        if (fillActive && svgPaintUsesCurrentColor(node, "fill")) {
          const owner = svgShapeOwner(node, ncs);
          if (owner)
            return owner;
        }
        const strokeActive = !ncs || ncs.stroke === undefined || ncs.stroke !== "none" && !isTransparentColor(ncs.stroke) && Number(ncs.strokeOpacity ?? "1") > 0 && (!ncs.strokeWidth || parseFloat(ncs.strokeWidth) > 0);
        if (strokeActive && svgPaintUsesCurrentColor(node, "stroke")) {
          return svgShapeOwner(node, ncs);
        }
        return null;
      };
      const inheritedReachesText = (rootEl, prop, targetVar) => {
        const rootCs = getCS(rootEl);
        const propKey = prop.replace(/-([a-z])/g, (_, ch) => ch.toUpperCase());
        const ownProps = prop.indexOf("font-") === 0 || prop === "line-height" ? [prop, "font", "all"] : [prop, "all"];
        const isClipper = (cs) => Boolean(cs && /(?:hidden|clip|scroll|auto)/i.test(`${cs.overflow || ""} ${cs.overflowX || ""} ${cs.overflowY || ""}`));
        const isSubtreeDead = (cs) => Boolean(cs && (cs.display === "none" || Number(cs.opacity ?? "1") <= 0 || cs.clipPath === "inset(50%)" || /rect\(\s*0(?:px)?\s*,\s*0(?:px)?\s*,\s*0(?:px)?\s*,\s*0(?:px)?\s*\)/i.test(cs.clip || "")));
        const hasFixedTextFill = (node) => {
          for (let p = node;p; p = p.parentElement) {
            const best = winningDeclOn(p, ["-webkit-text-fill-color"]);
            if (best) {
              const bv = best.val.trim();
              if (/^(?:inherit|unset)$/i.test(bv))
                continue;
              if (/^(?:currentcolor|initial|revert)$/i.test(bv))
                return false;
              return !extractVarRefs(bv).some((r) => r.name === targetVar);
            }
          }
          return false;
        };
        const textInkPaints = (node, ncs) => {
          if (!ncs)
            return true;
          if (ncs.fontSize !== undefined && parseFloat(ncs.fontSize) <= 0)
            return false;
          if (parseFloat(ncs.textIndent || "0") <= -1000 && isClipper(ncs))
            return false;
          if (prop === "color") {
            if (isTransparentColor(ncs.color))
              return false;
            const fill = (ncs.webkitTextFillColor || "").trim();
            if (fill && (isTransparentColor(fill) || ncs.color && fill !== ncs.color.trim()))
              return false;
            if (hasFixedTextFill(node))
              return false;
          }
          if (prop === "text-shadow" && ncs.textShadow === "none")
            return false;
          return true;
        };
        const boxOf = (node) => {
          if (typeof node.getBoundingClientRect !== "function")
            return null;
          const r = node.getBoundingClientRect();
          const left = r.left ?? 0, top = r.top ?? 0;
          const right = r.right ?? left + r.width, bottom = r.bottom ?? top + r.height;
          return { left, top, right, bottom, width: r.width, height: r.height };
        };
        const intersectBox = (a, b) => {
          const left = Math.max(a.left, b.left), top = Math.max(a.top, b.top), right = Math.min(a.right, b.right), bottom = Math.min(a.bottom, b.bottom);
          return { left, top, right, bottom, width: Math.max(0, right - left), height: Math.max(0, bottom - top) };
        };
        const boxVisibleIn = (b, clip) => {
          if (!(b.width > 0 && b.height > 0))
            return false;
          if (!clip)
            return true;
          return b.right > clip.left + 0.5 && b.left < clip.right - 0.5 && b.bottom > clip.top + 0.5 && b.top < clip.bottom - 0.5;
        };
        const isRelOrInh = (dProp, dVal) => {
          const t = dVal.trim();
          if (/^(?:inherit|unset)$/i.test(t))
            return true;
          if (prop === "color" && dProp === "color" && /^currentcolor$/i.test(t))
            return true;
          if (prop === "font-size" && (dProp === "font-size" || dProp === "font") && /(?:^|[\s(+\-*/])\d*(?:\.\d+)?(?:em|ex|cap|ch|ic|lh|%)(?![a-z%])|\b(?:larger|smaller)\b/i.test(t))
            return true;
          if (prop === "font-weight" && dProp === "font-weight" && /^(?:bolder|lighter)$/i.test(t))
            return true;
          return false;
        };
        const owners = [], seenOwners = new Set;
        const addOwner = (n) => {
          let o = n;
          while (o && o !== rootEl && getCS(o)?.display === "contents")
            o = o.parentElement;
          const target = o || rootEl;
          if (acceptOwner && !acceptOwner(target))
            return;
          if (!seenOwners.has(target)) {
            seenOwners.add(target);
            owners.push(target);
          }
        };
        const rootVisHidden = Boolean(rootCs && (rootCs.visibility === "hidden" || rootCs.visibility === "collapse"));
        const stack = [{ el: rootEl, expectedVal: rootCs?.[propKey], clipRect: null, visHidden: rootVisHidden }];
        let visitedNodes = 0;
        while (stack.length > 0 && visitedNodes < 500 && owners.length < 64) {
          const frame = stack.pop();
          const node = frame.el;
          visitedNodes++;
          const tag = (node.tagName || "").toUpperCase();
          if (SVG_SKIP.test(tag) || tag === "NOSCRIPT" || tag === "TEMPLATE")
            continue;
          const ncs = node === rootEl ? rootCs : getCS(node);
          const effVis = ncs?.visibility || (frame.visHidden ? "hidden" : "visible");
          const nextVisHidden = effVis === "hidden" || effVis === "collapse";
          let nextExpected = frame.expectedVal;
          if (node !== rootEl) {
            if (isSubtreeDead(ncs))
              continue;
            const own = winningDeclOn(node, ownProps);
            if (own) {
              if (!isRelOrInh(own.prop, own.val))
                continue;
              nextExpected = ncs?.[propKey] ?? frame.expectedVal;
            } else {
              if (prop !== "line-height" && frame.expectedVal && ncs?.[propKey] && ncs[propKey] !== frame.expectedVal)
                continue;
              nextExpected = ncs?.[propKey] ?? frame.expectedVal;
            }
          }
          const nBox = boxOf(node);
          if (frame.clipRect && node !== rootEl && nBox && ncs?.display !== "contents" && !boxVisibleIn(nBox, frame.clipRect))
            continue;
          const nextClip = isClipper(ncs) && nBox ? frame.clipRect ? intersectBox(frame.clipRect, nBox) : nBox : frame.clipRect;
          if (nextClip && (nextClip.width <= 0 || nextClip.height <= 0))
            continue;
          const nodePaints = !nextVisHidden && (!nBox || ncs?.display === "contents" || boxVisibleIn(nBox, nextClip));
          if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") {
            let drawsText = false;
            if (tag === "INPUT") {
              const it = (node.getAttribute?.("type") || "text").trim().toLowerCase();
              if (it === "submit" || it === "reset" || it === "file" || it === "date" || it === "time" || it === "datetime-local" || it === "month" || it === "week")
                drawsText = true;
              else if (it !== "hidden" && it !== "checkbox" && it !== "radio" && it !== "range" && it !== "color" && it !== "image") {
                drawsText = Boolean((node.value ?? node.getAttribute?.("value") ?? "").trim().length > 0);
              }
            } else if (tag === "TEXTAREA") {
              drawsText = Boolean((node.value ?? node.textContent ?? "").trim().length > 0);
            } else {
              const optText = (o) => o?.label?.trim() || o?.getAttribute?.("label")?.trim() || o?.textContent?.trim() || "";
              const selOpts = node.selectedOptions;
              if (selOpts && selOpts.length > 0) {
                for (let si = 0;si < selOpts.length; si++) {
                  if (optText(selOpts[si]).length > 0) {
                    drawsText = true;
                    break;
                  }
                }
              } else {
                const opt = node.querySelector?.("option[selected]") ?? node.querySelector?.("option");
                drawsText = optText(opt).length > 0;
              }
            }
            if (drawsText && nodePaints && textInkPaints(node, ncs))
              addOwner(node);
            continue;
          }
          if (prop === "color" && SVG_SHAPE.test(tag) && Boolean(node.closest?.("svg")) && !node.closest?.("defs, clipPath, clippath, mask, symbol, pattern, filter")) {
            if (!nextVisHidden && !isTransparentColor(ncs?.color)) {
              const owner = svgColorShapeOwner(node, ncs);
              if (owner)
                addOwner(owner);
            }
          }
          if (node.childNodes) {
            let hasDirectText = false;
            for (let i = 0;i < node.childNodes.length; i++) {
              const cn = node.childNodes[i];
              if (cn.nodeType === 3 && ((cn.nodeValue ?? cn.textContent) || "").trim().length > 0) {
                hasDirectText = true;
                break;
              }
            }
            if (hasDirectText && nodePaints && textInkPaints(node, ncs))
              addOwner(node);
            if (owners.length < 64) {
              for (let i = node.childNodes.length - 1;i >= 0; i--) {
                const cn = node.childNodes[i];
                if (cn.nodeType === 1)
                  stack.push({ el: cn, expectedVal: nextExpected, clipRect: nextClip, visHidden: nextVisHidden });
              }
            }
          }
        }
        return owners;
      };
      const svgPaintReachesShape = (rootEl, prop, targetVar) => {
        const rootTag = (rootEl.tagName || "").toUpperCase();
        if (SVG_SKIP.test(rootTag) || Boolean(rootEl.closest?.("defs, clipPath, clippath, mask, symbol, pattern, filter")))
          return [];
        const hasSvg = rootTag === "SVG" || Boolean(rootEl.closest?.("svg")) || Boolean(rootEl.querySelector?.("svg"));
        if (!hasSvg)
          return [];
        const isFill = prop === "fill" || prop === "fill-opacity";
        const propKey = prop.replace(/-([a-z])/g, (_, ch) => ch.toUpperCase());
        const rootCs = getCS(rootEl);
        const opPos = (raw) => {
          if (raw === undefined || raw === "")
            return true;
          const n = parseFloat(raw);
          return Number.isNaN(n) ? true : n > 0;
        };
        const paintActive = (cs, visHidden) => {
          if (visHidden)
            return false;
          if (!cs)
            return true;
          if (isFill)
            return Boolean((!cs.fill || cs.fill !== "none" && !isTransparentColor(cs.fill)) && opPos(cs.fillOpacity));
          return Boolean((!cs.stroke || cs.stroke !== "none" && !isTransparentColor(cs.stroke)) && (!cs.strokeWidth || parseFloat(cs.strokeWidth) > 0) && opPos(cs.strokeOpacity));
        };
        const rootVisHidden = Boolean(rootCs && (rootCs.visibility === "hidden" || rootCs.visibility === "collapse"));
        if (SVG_SHAPE.test(rootTag)) {
          if (isFill && rootTag === "LINE" || !paintActive(rootCs, rootVisHidden))
            return [];
          const owner = svgShapeOwner(rootEl, rootCs);
          return owner ? [owner] : [];
        }
        const rootVal = rootCs?.[propKey];
        const hasOwnPaint = (node) => {
          const best = winningDeclOn(node, [prop, "all"]);
          if (best) {
            const bv = best.val.trim();
            if (/^(?:inherit|unset)$/i.test(bv))
              return false;
            return !extractVarRefs(bv).some((r) => r.name === targetVar);
          }
          const attr = (node.getAttribute?.(prop) || "").trim();
          if (attr && !/^(?:inherit|unset)$/i.test(attr))
            return !extractVarRefs(attr).some((r) => r.name === targetVar);
          return false;
        };
        const owners = [], seen = new Set;
        const stack = [{ el: rootEl, visHidden: rootVisHidden }];
        let visited = 0;
        while (stack.length > 0 && visited < 200 && owners.length < 64) {
          const frame = stack.pop();
          const node = frame.el;
          visited++;
          const tag = (node.tagName || "").toUpperCase();
          if (SVG_SKIP.test(tag))
            continue;
          const ncs = node === rootEl ? rootCs : getCS(node);
          const effVis = ncs?.visibility || (frame.visHidden ? "hidden" : "visible");
          const nextVisHidden = effVis === "hidden" || effVis === "collapse";
          if (node !== rootEl) {
            if (ncs && (ncs.display === "none" || Number(ncs.opacity ?? "1") <= 0))
              continue;
            if (hasOwnPaint(node))
              continue;
            const curVal = ncs?.[propKey];
            if (rootVal && curVal && curVal !== rootVal)
              continue;
          }
          if (SVG_SHAPE.test(tag) && (!isFill || tag !== "LINE") && paintActive(ncs, nextVisHidden)) {
            const target = svgShapeOwner(node, ncs);
            if (target && (!acceptOwner || acceptOwner(target)) && !seen.has(target)) {
              seen.add(target);
              owners.push(target);
            }
          }
          if (node.childNodes) {
            for (let i = node.childNodes.length - 1;i >= 0; i--) {
              const cn = node.childNodes[i];
              if (cn.nodeType === 1)
                stack.push({ el: cn, visHidden: nextVisHidden });
            }
          }
        }
        return owners;
      };
      const gapPaints = (el, cs, prop, remAxes) => {
        const wantRow = prop === "row-gap" || prop === "gap" && (!remAxes || remAxes.has("r"));
        const wantCol = prop === "column-gap" || prop === "gap" && (!remAxes || remAxes.has("c"));
        if (!wantRow && !wantCol)
          return false;
        if (wantCol && (cs.columnCount && parseInt(cs.columnCount, 10) > 1 || cs.columnWidth && cs.columnWidth !== "auto"))
          return true;
        const disp = (cs.display || "").toLowerCase();
        const isFlex = disp.indexOf("flex") >= 0, isGrid = disp.indexOf("grid") >= 0;
        if (!isFlex && !isGrid)
          return false;
        if (!el.childNodes)
          return false;
        let itemCount = 0;
        const rects = [];
        for (let i = 0;i < el.childNodes.length && itemCount < 64; i++) {
          const cn = el.childNodes[i];
          if (cn.nodeType === 3) {
            if (((cn.nodeValue ?? cn.textContent) || "").trim().length > 0)
              itemCount++;
          } else if (cn.nodeType === 1) {
            const ct = (cn.tagName || "").toUpperCase();
            if (ct === "SCRIPT" || ct === "STYLE" || ct === "NOSCRIPT" || ct === "TEMPLATE")
              continue;
            const ccs = getCS(cn);
            if (ccs && (ccs.display === "none" || ccs.position === "absolute" || ccs.position === "fixed"))
              continue;
            itemCount++;
            if (typeof cn.getBoundingClientRect === "function") {
              const r = cn.getBoundingClientRect();
              if (r.width > 0 || r.height > 0)
                rects.push({ left: r.left ?? 0, top: r.top ?? 0, width: r.width, height: r.height });
            }
          }
        }
        if (itemCount < 2)
          return false;
        let hasVertSep = false, hasHorizSep = false;
        for (let i = 0;i < rects.length && (!hasVertSep || !hasHorizSep); i++) {
          for (let j = i + 1;j < rects.length; j++) {
            const a = rects[i], b = rects[j];
            if (a.top + a.height <= b.top + 1 || b.top + b.height <= a.top + 1)
              hasVertSep = true;
            if (a.left + a.width <= b.left + 1 || b.left + b.width <= a.left + 1)
              hasHorizSep = true;
          }
        }
        const wm = (cs.writingMode || "").toLowerCase();
        const isVertWM = /^(?:vertical|sideways)-/.test(wm);
        const hasMultiRow = isVertWM ? hasHorizSep : hasVertSep;
        const hasMultiCol = isVertWM ? hasVertSep : hasHorizSep;
        if (isFlex) {
          const dir = (cs.flexDirection || "row").toLowerCase();
          const isCol = dir === "column" || dir === "column-reverse";
          const wraps = (cs.flexWrap || "nowrap").toLowerCase() !== "nowrap" && /wrap/i.test(cs.flexWrap || "");
          if (wantRow && (isCol || wraps && (rects.length < 2 || hasMultiRow)))
            return true;
          if (wantCol && (!isCol || wraps && (rects.length < 2 || hasMultiCol)))
            return true;
          return false;
        }
        const parseTracks = (raw) => {
          const t = (raw || "").trim();
          if (!t || t === "none" || t === "auto")
            return null;
          const toks = t.replace(/\[[^\]]*\]/g, " ").trim().split(/\s+/).filter((x) => x.length > 0);
          if (toks.length === 0)
            return null;
          const allPx = toks.every((x) => /^\d+(?:\.\d+)?px$/i.test(x));
          return { count: toks.length, px: allPx ? toks.map((x) => parseFloat(x)) : null };
        };
        const elRect = typeof el.getBoundingClientRect === "function" ? el.getBoundingClientRect() : null;
        const pxVal = (v) => {
          const n = parseFloat(v || "0");
          return Number.isFinite(n) ? n : 0;
        };
        const gridAxisHasMultipleTracks = (axis, tracks) => {
          if (!elRect || elRect.width <= 0 && elRect.height <= 0 || rects.length < 2)
            return null;
          const isHoriz = axis === "row" ? isVertWM : !isVertWM;
          const isRtl = (cs.direction || "").toLowerCase() === "rtl";
          const reversed = axis === "row" ? wm === "vertical-rl" || wm === "sideways-rl" : isVertWM ? wm === "sideways-lr" ? !isRtl : isRtl : isRtl;
          const startInset = isHoriz ? reversed ? pxVal(cs.borderRightWidth) + pxVal(cs.paddingRight) : pxVal(cs.borderLeftWidth) + pxVal(cs.paddingLeft) : reversed ? pxVal(cs.borderBottomWidth) + pxVal(cs.paddingBottom) : pxVal(cs.borderTopWidth) + pxVal(cs.paddingTop);
          const endInset = isHoriz ? reversed ? pxVal(cs.borderLeftWidth) + pxVal(cs.paddingLeft) : pxVal(cs.borderRightWidth) + pxVal(cs.paddingRight) : reversed ? pxVal(cs.borderTopWidth) + pxVal(cs.paddingTop) : pxVal(cs.borderBottomWidth) + pxVal(cs.paddingBottom);
          const elStart = isHoriz ? elRect.left ?? 0 : elRect.top ?? 0;
          const elSize = isHoriz ? elRect.width : elRect.height;
          const rawLayout = isHoriz ? el.offsetWidth : el.offsetHeight;
          let scale = typeof rawLayout === "number" && rawLayout > 0 && elSize > 0 ? elSize / rawLayout : 1;
          for (let a = el;a; a = a.parentElement) {
            const tf = (a === el ? cs : getCS(a))?.transform || "";
            if (!tf || tf === "none")
              continue;
            const mm = /^matrix\(\s*([+-]?\d*\.?\d+)\s*,\s*([+-]?\d*\.?\d+)\s*,\s*([+-]?\d*\.?\d+)\s*,\s*([+-]?\d*\.?\d+)/i.exec(tf);
            if (mm) {
              const a0 = parseFloat(mm[1]), b0 = parseFloat(mm[2]), c0 = parseFloat(mm[3]), d0 = parseFloat(mm[4]);
              if (Math.abs(b0) > 0.01 || Math.abs(c0) > 0.01)
                return null;
              if (!(typeof rawLayout === "number" && rawLayout > 0)) {
                const s = Math.abs(isHoriz ? a0 : d0);
                if (s > 0)
                  scale *= s;
              }
            } else if (!(typeof rawLayout === "number" && rawLayout > 0)) {
              const sm = /^scale\(\s*([+-]?\d*\.?\d+)(?:\s*,\s*([+-]?\d*\.?\d+))?\s*\)$/i.exec(tf);
              if (sm) {
                const s = Math.abs(parseFloat(isHoriz ? sm[1] : sm[2] ?? sm[1]));
                if (s > 0)
                  scale *= s;
              }
            }
          }
          const sStartInset = startInset * scale;
          const sEndInset = endInset * scale;
          const origin = reversed ? elStart + elSize - sStartInset : elStart + sStartInset;
          const innerSize = Math.max(0, elSize - sStartInset - sEndInset);
          const baseGap = pxVal(axis === "row" ? cs.rowGap : cs.columnGap) * scale;
          let sumTracks = 0;
          for (let k = 0;k < tracks.length; k++)
            sumTracks += tracks[k] * scale;
          const free = Math.max(0, innerSize - sumTracks - baseGap * (tracks.length - 1));
          const align = (axis === "row" ? cs.alignContent : cs.justifyContent) || "";
          let offset = 0, extraGap = 0;
          if (/\bspace-between\b/i.test(align))
            extraGap = free / (tracks.length - 1);
          else if (/\bspace-around\b/i.test(align)) {
            extraGap = free / tracks.length;
            offset = extraGap / 2;
          } else if (/\bspace-evenly\b/i.test(align)) {
            extraGap = free / (tracks.length + 1);
            offset = extraGap;
          } else if (/\bcenter\b/i.test(align))
            offset = free / 2;
          else if (/\b(?:end|flex-end|right|bottom)\b/i.test(align))
            offset = free;
          const tStart = [], tEnd = [];
          let cursor = offset;
          for (let k = 0;k < tracks.length; k++) {
            tStart.push(cursor);
            cursor += tracks[k] * scale;
            tEnd.push(cursor);
            cursor += baseGap + extraGap;
          }
          const used = new Set;
          for (let i = 0;i < rects.length; i++) {
            const r = rects[i];
            const p0 = isHoriz ? r.left : r.top;
            const p1 = p0 + (isHoriz ? r.width : r.height);
            const itemStart = reversed ? origin - p1 : p0 - origin;
            const itemEnd = reversed ? origin - p0 : p1 - origin;
            let assigned = -1;
            for (let k = 0;k < tracks.length; k++) {
              if (itemStart >= tStart[k] - 0.5 && itemEnd <= tEnd[k] + 0.5) {
                assigned = k;
                break;
              }
            }
            if (assigned < 0) {
              if (itemStart < tStart[0] - 0.5)
                assigned = 0;
              else {
                for (let k = 0;k < tracks.length; k++) {
                  if (itemStart >= tStart[k] - 0.5 && itemStart < tEnd[k] - 0.5) {
                    assigned = k;
                    break;
                  }
                  if (k + 1 < tracks.length && itemStart >= tEnd[k] - 0.5 && itemStart < tStart[k + 1] - 0.5) {
                    assigned = Math.abs(itemStart - tStart[k + 1]) < Math.abs(itemStart - tStart[k]) ? k + 1 : k;
                    break;
                  }
                }
                if (assigned < 0)
                  assigned = tracks.length - 1;
              }
            }
            used.add(assigned);
            if (used.size >= 2)
              return true;
          }
          return false;
        };
        const rowInfo = parseTracks(cs.gridTemplateRows);
        const colInfo = parseTracks(cs.gridTemplateColumns);
        const rowByTracks = wantRow && rowInfo && rowInfo.px && rowInfo.px.length >= 2 ? gridAxisHasMultipleTracks("row", rowInfo.px) : null;
        const colByTracks = wantCol && colInfo && colInfo.px && colInfo.px.length >= 2 ? gridAxisHasMultipleTracks("col", colInfo.px) : null;
        const canRow = wantRow && (rowInfo === null || rowInfo.count >= 2) && (rowByTracks !== null ? rowByTracks : rects.length >= 2 ? hasMultiRow : rowInfo !== null && rowInfo.count >= 2);
        const canCol = wantCol && (colInfo === null || colInfo.count >= 2) && (colByTracks !== null ? colByTracks : rects.length >= 2 ? hasMultiCol : colInfo !== null && colInfo.count >= 2);
        return canRow || canCol;
      };
      const PAINT_LAYOUT_OK = /^(?:padding(?:-(?:top|right|bottom|left|block|inline)(?:-(?:start|end))?)?|margin|margin-(?:left|right|inline(?:-(?:start|end))?)|border-(?:(?:top|bottom)-(?:left|right)-|start-start-|start-end-|end-start-|end-end-)?radius|transform|translate|scale|rotate|clip-path|mask(?:-.+)?|mix-blend-mode|object-(?:fit|position)|overflow(?:-[xy]|-block|-inline)?|float|clear|vertical-align|box-sizing|display|position|columns|column-(?:count|width))$/;
      const TYPO_OK = /^(?:font(?:-(?:family|size|weight|style|stretch|variant(?:-[a-z]+)?))?|line-height|letter-spacing|word-spacing|text-(?:transform|align|indent)|white-space|tab-size)$/;
      const propertyPaintsAtRest = (el, prop, targetVar, remAxes) => {
        const cs = getCS(el);
        if (!cs)
          return [el];
        const ok = (b) => b ? [el] : [];
        const parentCs = el.parentElement ? getCS(el.parentElement) : null;
        const tag = (el.tagName || "").toUpperCase();
        const nonEmptyStyle = (st, wi) => Boolean(st && st !== "none" && st !== "hidden" && parseFloat(wi || "0") > 0);
        const sidePaints = (s) => s === "t" ? nonEmptyStyle(cs.borderTopStyle, cs.borderTopWidth) : s === "r" ? nonEmptyStyle(cs.borderRightStyle, cs.borderRightWidth) : s === "b" ? nonEmptyStyle(cs.borderBottomStyle, cs.borderBottomWidth) : nonEmptyStyle(cs.borderLeftStyle, cs.borderLeftWidth);
        const sideColor = (s) => s === "t" ? cs.borderTopColor : s === "r" ? cs.borderRightColor : s === "b" ? cs.borderBottomColor : cs.borderLeftColor;
        if (prop === "border-radius" || prop.indexOf("-radius") > 0) {
          const hasBg = Boolean(cs.backgroundColor && !isTransparentColor(cs.backgroundColor) || cs.backgroundImage && cs.backgroundImage !== "none");
          const hasBorder = sidePaints("t") && !isTransparentColor(sideColor("t")) || sidePaints("r") && !isTransparentColor(sideColor("r")) || sidePaints("b") && !isTransparentColor(sideColor("b")) || sidePaints("l") && !isTransparentColor(sideColor("l"));
          const hasShadow = Boolean(cs.boxShadow && cs.boxShadow !== "none");
          const hasOutline = nonEmptyStyle(cs.outlineStyle, cs.outlineWidth) && !isTransparentColor(cs.outlineColor);
          const hasClip = /(?:hidden|clip|scroll|auto)/i.test(`${cs.overflow || ""} ${cs.overflowX || ""} ${cs.overflowY || ""}`) || /^(?:IMG|VIDEO|CANVAS|IFRAME|SVG)$/.test(tag) || Boolean(cs.backdropFilter && cs.backdropFilter !== "none");
          return ok(hasBg || hasBorder || hasShadow || hasOutline || hasClip);
        }
        if (prop === "outline" || prop.indexOf("outline-") === 0)
          return ok(nonEmptyStyle(cs.outlineStyle, cs.outlineWidth) && !isTransparentColor(cs.outlineColor));
        const bAx = propAxes(prop, cs);
        if (bAx && bAx.grp === "b") {
          const activeAxes = remAxes ? [...remAxes] : bAx.axes;
          for (const ax of activeAxes) {
            const s = ax.charAt(0);
            if (!sidePaints(s))
              continue;
            if (ax.slice(2) === "c" && isTransparentColor(sideColor(s)))
              continue;
            return [el];
          }
          return [];
        }
        if (prop === "text-decoration" || prop.indexOf("text-decoration-") === 0 || prop === "text-underline-offset") {
          const line = (cs.textDecorationLine || cs.textDecoration || "none").split(" ")[0];
          return ok(Boolean(line && line !== "none"));
        }
        if (prop === "column-rule" || prop.indexOf("column-rule-") === 0)
          return ok(nonEmptyStyle(cs.columnRuleStyle, cs.columnRuleWidth) && !isTransparentColor(cs.columnRuleColor));
        if (prop === "background-color") {
          const bg = cs.backgroundColor;
          return ok(!bg || !isTransparentColor(bg));
        }
        if (prop === "background") {
          const { backgroundColor: bg, backgroundImage: img } = cs;
          if (!bg && !img)
            return [el];
          return ok(Boolean(bg && !isTransparentColor(bg) || img && img !== "none"));
        }
        if (prop === "background-image" || prop === "background-position" || prop === "background-size" || prop === "background-repeat" || prop === "background-origin" || prop === "background-clip") {
          return ok(!cs.backgroundImage || cs.backgroundImage !== "none");
        }
        if (prop === "box-shadow")
          return ok(!cs.boxShadow || cs.boxShadow !== "none");
        if (prop === "text-shadow")
          return cs.textShadow === "none" ? [] : inheritedReachesText(el, "text-shadow", targetVar);
        if (prop === "fill" || prop === "fill-opacity" || prop === "stroke" || prop.indexOf("stroke-") === 0)
          return svgPaintReachesShape(el, prop, targetVar);
        if (prop === "color")
          return inheritedReachesText(el, "color", targetVar);
        if (prop === "accent-color") {
          if (cs.appearance === "none" || cs.webkitAppearance === "none")
            return [];
          if (tag === "PROGRESS")
            return [el];
          if (tag !== "INPUT")
            return [];
          const it = (el.getAttribute?.("type") || "text").trim().toLowerCase();
          if (it === "range")
            return [el];
          if (it === "checkbox")
            return ok(Boolean(el.checked || el.indeterminate));
          if (it === "radio")
            return ok(Boolean(el.checked));
          return [];
        }
        if (prop === "opacity")
          return ok(cs.opacity === undefined || Number(cs.opacity) > 0);
        if (prop === "filter")
          return ok(!cs.filter || cs.filter !== "none");
        if (prop === "backdrop-filter")
          return ok(!cs.backdropFilter || cs.backdropFilter !== "none");
        if (prop === "top" || prop === "right" || prop === "bottom" || prop === "left" || prop === "inset" || prop.indexOf("inset-") === 0)
          return ok(Boolean(cs.position && cs.position !== "static"));
        if (prop === "z-index")
          return ok(Boolean(cs.position && cs.position !== "static" || /flex|grid/i.test(parentCs?.display || "")));
        if (prop === "flex-direction" || prop === "flex-wrap" || prop === "flex-flow")
          return ok(/flex/i.test(cs.display || ""));
        if (prop === "grid" || prop.indexOf("grid-template") === 0 || prop.indexOf("grid-auto") === 0)
          return ok(/grid/i.test(cs.display || ""));
        if (prop === "gap" || prop === "row-gap" || prop === "column-gap")
          return ok(gapPaints(el, cs, prop, remAxes));
        if (prop === "justify-content" || prop === "align-items" || prop === "align-content" || prop === "place-items" || prop === "place-content")
          return ok(/flex|grid/i.test(cs.display || ""));
        if (prop === "flex" || prop === "flex-grow" || prop === "flex-shrink" || prop === "flex-basis")
          return ok(/flex/i.test(parentCs?.display || ""));
        if (prop === "order" || prop === "align-self" || prop === "justify-self" || prop === "place-self")
          return ok(/flex|grid/i.test(parentCs?.display || ""));
        if (prop.indexOf("grid-column") === 0 || prop.indexOf("grid-row") === 0 || prop === "grid-area")
          return ok(/grid/i.test(parentCs?.display || ""));
        if (prop === "width" || prop === "min-width" || prop === "max-width" || prop === "height" || prop === "min-height" || prop === "max-height" || prop === "block-size" || prop === "min-block-size" || prop === "max-block-size" || prop === "inline-size" || prop === "min-inline-size" || prop === "max-inline-size" || prop === "aspect-ratio" || prop === "margin-top" || prop === "margin-bottom" || prop.indexOf("margin-block") === 0) {
          return ok(cs.display !== "inline" || /^(?:IMG|SVG|INPUT|BUTTON|SELECT|TEXTAREA|VIDEO|CANVAS|IFRAME)$/.test(tag));
        }
        if (TYPO_OK.test(prop))
          return inheritedReachesText(el, prop, targetVar);
        return ok(PAINT_LAYOUT_OK.test(prop));
      };
      const elAnimatesVar = (el, v) => {
        const an = (getCS(el)?.animationName || "").trim();
        if (!an || an === "none")
          return false;
        for (const nm of an.split(",")) {
          if (idx.kfProps.get(nm.trim().replace(/^["']|["']$/g, ""))?.has(v))
            return true;
        }
        return false;
      };
      const consumerWinsAxes = (el, c, targetVar) => {
        const elCs = getCS(el);
        const cAx = propAxes(c.prop, elCs);
        const tAxes = targetShorthandAxes(el, c.prop, c.val, targetVar, elCs);
        const remAxes = cAx && cAx.axes.length > 1 ? new Set(tAxes && tAxes.length > 0 ? tAxes : cAx.axes) : null;
        const resolveOnEl = (expr) => resolveVarExpr(el, expr, 0);
        const applyWinner = (wp) => {
          if (propOverrides(wp, c.prop, c.val, elCs, targetVar, resolveOnEl))
            return false;
          if (remAxes && cAx) {
            const wa = propAxes(wp, elCs);
            if (wa && wa.grp === cAx.grp) {
              for (const ax of wa.axes)
                remAxes.delete(ax);
              if (remAxes.size === 0)
                return false;
            }
          }
          return true;
        };
        const animName = (elCs?.animationName || "").trim();
        if (animName && animName !== "none") {
          for (const nm of animName.split(",")) {
            const set = idx.kfProps.get(nm.trim().replace(/^["']|["']$/g, ""));
            if (!set)
              continue;
            for (const kp of set)
              if (!applyWinner(kp))
                return { won: false, remAxes };
          }
        }
        const rawInline = el.getAttribute?.("style") || "";
        if (rawInline) {
          const ids = parseDecls(rawInline);
          for (let i = 0;i < ids.length; i++) {
            const ip = ids[i][0], iImp = ids[i][2];
            const iRank = { important: iImp, inline: true, layer: UNLAYERED, spec: [0, 0, 0], order: i + 1 };
            if (c.inline && iRank.order === c.order)
              continue;
            if (beats(iRank, c, el) && !applyWinner(ip))
              return { won: false, remAxes };
          }
        }
        const checked = new Set;
        for (const fp of propFamily(c.prop)) {
          if (checked.has(fp))
            continue;
          checked.add(fp);
          const list = idx.propDecls.get(fp);
          if (!list)
            continue;
          for (let i = 0;i < list.length; i++) {
            const dl = list[i];
            if (!c.inline && dl.order === c.order)
              continue;
            if (!beats(dl, c, el))
              continue;
            if (matchesEl(el, dl.sel, dl.scopes) && !applyWinner(dl.prop))
              return { won: false, remAxes };
          }
        }
        return { won: true, remAxes };
      };
      const inlineDefBeats = (el, v, against) => {
        const raw = el.getAttribute?.("style") || "";
        if (!raw || raw.indexOf(v) < 0)
          return false;
        const ds = parseDecls(raw);
        let best = null;
        for (let i = 0;i < ds.length; i++) {
          if (ds[i][0] !== v)
            continue;
          const r = { important: ds[i][2], inline: true, layer: UNLAYERED, spec: [0, 0, 0], order: i + 1 };
          if (!best || beats(r, best, el))
            best = r;
        }
        if (!best)
          return false;
        if (against && !beats(best, against, el))
          return false;
        return true;
      };
      const satisfiesChain = (el, chain, consumer, targetVar) => {
        if (!fallbackActive(el, consumer.outerVars))
          return [];
        if (!consumerValueValid(el, consumer.prop, consumer.val))
          return [];
        const cw = consumerWinsAxes(el, consumer, targetVar);
        if (!cw.won)
          return [];
        const paintEls = propertyPaintsAtRest(el, consumer.prop, targetVar, cw.remAxes);
        if (paintEls.length === 0)
          return [];
        let consumerEl = el;
        for (let k = chain.length - 1;k >= 0; k--) {
          const hop = chain[k];
          const defs = idx.varDefs.get(hop.v) ?? [];
          let defAnc = null;
          if (hop.inlineEl) {
            if (hop.inlineEl !== consumerEl && !hop.inlineEl.contains?.(consumerEl))
              return [];
            defAnc = hop.inlineEl;
          } else if (hop.scope) {
            for (let p = consumerEl;p && !defAnc; p = p.parentElement) {
              if (matchesEl(p, hop.scope, hop.ruleScopes))
                defAnc = p;
            }
            if (!defAnc)
              return [];
          } else {
            defAnc = docEl;
            if (hop.ruleScopes && (!defAnc || !matchesEl(defAnc, ":root", hop.ruleScopes)))
              return [];
          }
          if (!defAnc || !varDefinedOn(defAnc, hop.v))
            return [];
          const nonInheriting = idx.nonInheritingVars.has(hop.v);
          let hopRank = hop.rank ?? null;
          let fromPropRule = false;
          if (k === 0) {
            if (isPropMarker) {
              if (markerCondsKey || !idx.propRuleVars.has(hop.v))
                return [];
              fromPropRule = true;
              hopRank = { important: false, inline: false, layer: PROP_LAYER, spec: [0, 0, 0], order: -1 };
              if (nonInheriting)
                defAnc = consumerEl;
            } else {
              let chosenDef = null;
              for (let i = 0;i < defs.length; i++) {
                const df = defs[i];
                if (df.blockerOnly || df.condsKey !== markerCondsKey || !sameScope(df.sel) || !matchesEl(defAnc, df.sel, df.scopes))
                  continue;
                if (!chosenDef || beats(chosenDef, df, defAnc))
                  chosenDef = df;
              }
              if (!chosenDef)
                return [];
              hopRank = chosenDef;
            }
          }
          if (!hopRank)
            return [];
          if (!fromPropRule && nonInheriting && defAnc !== consumerEl)
            return [];
          if (elAnimatesVar(defAnc, hop.v))
            return [];
          if (inlineDefBeats(defAnc, hop.v, hopRank))
            return [];
          for (let i = 0;i < defs.length; i++) {
            const df = defs[i];
            if (!hopRank.inline && df.order === hopRank.order)
              continue;
            if (!beats(df, hopRank, defAnc))
              continue;
            if (matchesEl(defAnc, df.sel, df.scopes))
              return [];
          }
          for (let cur = consumerEl;cur && cur !== defAnc; cur = cur.parentElement) {
            if (elAnimatesVar(cur, hop.v))
              return [];
            if (inlineDefBeats(cur, hop.v, null))
              return [];
            for (let i = 0;i < defs.length; i++) {
              const df = defs[i];
              if (matchesEl(cur, df.sel, df.scopes))
                return [];
            }
          }
          if (hop.outerVars.length > 0 && !fallbackActive(defAnc, hop.outerVars))
            return [];
          consumerEl = defAnc;
        }
        return paintEls;
      };
      const matched = [], seenMatched = new Set;
      let scanned = 0;
      const maxScanned = Math.max(maxPerRule * 4, maxMatched * 8, 800);
      const ownerCanPaint = (pe) => {
        const pcs = getCS(pe);
        if (pcs && (pcs.display === "none" || pcs.visibility === "hidden" || pcs.visibility === "collapse"))
          return false;
        let op = 1;
        for (let a = pe;a; a = a.parentElement) {
          const acs = a === pe ? pcs : getCS(a);
          if (acs?.display === "none")
            return false;
          if (acs?.opacity !== undefined && acs.opacity !== "") {
            const v = Number(acs.opacity);
            if (Number.isFinite(v)) {
              op *= v;
              if (op <= 0)
                return false;
            }
          }
        }
        if (typeof pe.getBoundingClientRect === "function" && pcs?.display !== "contents") {
          const br = pe.getBoundingClientRect();
          if (br.width <= 0 && br.height <= 0)
            return false;
        }
        return !acceptOwner || acceptOwner(pe);
      };
      const addCandidate = (el, chain, consumer, targetVar) => {
        if (matched.length >= maxMatched || scanned >= maxScanned)
          return;
        scanned++;
        const ecs = getCS(el);
        if (ecs && ecs.display === "none")
          return;
        const paintEls = satisfiesChain(el, chain, consumer, targetVar);
        for (let i = 0;i < paintEls.length && matched.length < maxMatched; i++) {
          const pe = paintEls[i];
          if (seenMatched.has(pe) || !ownerCanPaint(pe))
            continue;
          seenMatched.add(pe);
          matched.push(pe);
        }
      };
      const queue = [{ v: varName, chain: [{ v: varName, scope: defScope, outerVars: [] }], depth: 0 }];
      const visited = new Set([`${varName}	${defScope}`]);
      for (let qi = 0;qi < queue.length && matched.length < maxMatched && scanned < maxScanned && qi < 64; qi++) {
        const cur = queue[qi];
        const cRules = idx.consumers.get(cur.v) ?? [];
        for (let r = 0;r < cRules.length && matched.length < maxMatched && scanned < maxScanned; r++) {
          const cr = cRules[r];
          let els;
          try {
            els = d.querySelectorAll(cr.sel);
          } catch {
            continue;
          }
          const perRuleCap = Math.max(maxPerRule, 500);
          for (let j = 0;j < els.length && j < perRuleCap && matched.length < maxMatched && scanned < maxScanned; j++) {
            const el = els[j];
            if (cr.scopes && !matchesEl(el, cr.sel, cr.scopes))
              continue;
            addCandidate(el, cur.chain, cr, cur.v);
          }
        }
        for (const ic of idx.inlineConsumers.get(cur.v) ?? [])
          addCandidate(ic.el, cur.chain, ic, cur.v);
        if (cur.depth >= 4)
          continue;
        for (const al of idx.aliases.get(cur.v) ?? []) {
          if (queue.length >= 64)
            break;
          if (cur.chain.some((h) => h.v === al.target))
            continue;
          const key = `${cur.chain.map((h) => `${h.v}@${h.scope}`).join(">")}>${al.target}@${al.sel}#${al.order}`;
          if (visited.has(key))
            continue;
          visited.add(key);
          queue.push({ v: al.target, chain: [...cur.chain, { v: al.target, scope: al.sel, outerVars: al.outerVars, rank: al, ...al.scopes ? { ruleScopes: al.scopes } : {} }], depth: cur.depth + 1 });
        }
        for (const ial of idx.inlineAliases.get(cur.v) ?? []) {
          if (queue.length >= 64)
            break;
          if (cur.chain.some((h) => h.v === ial.target))
            continue;
          queue.push({ v: ial.target, chain: [...cur.chain, { v: ial.target, scope: "", inlineEl: ial.el, outerVars: ial.outerVars, rank: ial }], depth: cur.depth + 1 });
        }
      }
      return matched;
    };
  }
  function createCssModulePageResolver(doc, heads, extraSheets) {
    const mkDict = () => Object.create(null);
    const IS_GROUP_RE = /:is\(\.(-?[A-Za-z_][A-Za-z0-9_-]*)(?:,\[class[\^*]="[^"]+"\])+(?:,\[data-css-mod="[a-f0-9]{8}"\])?\)/g;
    const VITE_TOK_RE = /^_(-?[A-Za-z_][A-Za-z0-9_-]*)_([A-Za-z0-9-]{3,10})_(\d+)$/;
    const TURBO_TOK_RE = /^([A-Za-z0-9_-]+)-module__((?:[A-Za-z0-9-]|_(?!_[A-Za-z0-9-])){3,16})__(-?[A-Za-z_][A-Za-z0-9_-]*)$/;
    const LOCAL_IDENT_RE = /^-?[A-Za-z_][A-Za-z0-9_-]*$/;
    const INTERACTIVE_PSEUDO_RE = /:(?:hover|focus|focus-visible|focus-within|active|visited|target)(?![A-Za-z0-9_-])/i;
    const VENDOR_PROP_RE = /^-(?:webkit|moz|ms|o)-(.+)$/;
    const MAX_RULES = 40000;
    const MAX_DEPTH = 16;
    const MAX_COMBOS = 16;
    const MAX_EXTRA_COUNT = 16;
    const MAX_EXTRA_ONE = 524288;
    const MAX_EXTRA_TOTAL = 2097152;
    const COLORS = Object.assign(mkDict(), {
      transparent: "rgba(0,0,0,0)",
      white: "rgb(255,255,255)",
      black: "rgb(0,0,0)",
      red: "rgb(255,0,0)",
      green: "rgb(0,128,0)",
      blue: "rgb(0,0,255)",
      gray: "rgb(128,128,128)",
      grey: "rgb(128,128,128)",
      silver: "rgb(192,192,192)",
      yellow: "rgb(255,255,0)",
      orange: "rgb(255,165,0)",
      purple: "rgb(128,0,128)",
      navy: "rgb(0,0,128)",
      teal: "rgb(0,128,128)",
      maroon: "rgb(128,0,0)",
      olive: "rgb(128,128,0)",
      lime: "rgb(0,255,0)",
      aqua: "rgb(0,255,255)",
      cyan: "rgb(0,255,255)",
      fuchsia: "rgb(255,0,255)",
      magenta: "rgb(255,0,255)"
    });
    const NON_COLOR = Object.assign(mkDict(), {
      content: true,
      "font-family": true,
      "animation-name": true,
      "grid-area": true,
      "grid-template-areas": true,
      "counter-reset": true,
      "counter-increment": true
    });
    const isLightHash = (raw) => {
      if (!raw || raw.charAt(raw.length - 1) === "_")
        return false;
      const leadUnder = raw.charAt(0) === "_";
      const h = leadUnder ? raw.slice(1) : raw;
      if (h.length < 5 || h.length > 10)
        return false;
      if (leadUnder ? !/^[0-9][A-Za-z0-9_-]{4,9}$/.test(h) : !/^[A-Za-z][A-Za-z0-9_-]{4,9}$/.test(h))
        return false;
      if (/^[a-z_-]+$/.test(h) || /^[A-Z_-]+$/.test(h) || /^[A-Z][a-z_-]+$/.test(h) || /^[0-9_-]+$/.test(h) || /^[a-z]+[0-9]+$/.test(h) || /^[A-Z]+[0-9]+$/.test(h) || /^[A-Z][a-z]{2,}[0-9]+$/.test(h) || /^[a-z]+[A-Z][a-z]+$/.test(h) || /^[a-z]{2,}(?:[A-Z][a-z]+)+[0-9]*$/.test(h) || /^[A-Z][a-z]+(?:[A-Z][a-z]+)+[0-9]*$/.test(h) || /^[a-z]{2,}[A-Z][0-9]+$/.test(h) || /^[a-z]{2,}[A-Z]{2,}$/.test(h) || /^[a-z]{2,}[_-]/.test(h))
        return false;
      return true;
    };
    const cssIdent = (tok) => /^\d/.test(tok) ? '[class~="' + tok + '"]' : "." + tok;
    const hasInteractivePseudo = (sel) => {
      if (sel.indexOf(":") < 0)
        return false;
      let out = "", q = "", br = 0;
      for (let i = 0;i < sel.length; i++) {
        const ch = sel.charAt(i);
        if (q) {
          if (ch === "\\") {
            i++;
            continue;
          }
          if (ch === q)
            q = "";
          continue;
        }
        if (ch === '"' || ch === "'") {
          q = ch;
          continue;
        }
        if (ch === "[") {
          br++;
          continue;
        }
        if (ch === "]") {
          if (br > 0)
            br--;
          continue;
        }
        if (br === 0)
          out += ch;
      }
      return INTERACTIVE_PSEUDO_RE.test(out);
    };
    const splitTopSpaces = (s) => {
      const out = [];
      let cur = "", q = "", d = 0;
      for (let i = 0;i < s.length; i++) {
        const ch = s.charAt(i);
        if (ch === "\\") {
          cur += ch + (i + 1 < s.length ? s.charAt(++i) : "");
          continue;
        }
        if (q) {
          cur += ch;
          if (ch === q)
            q = "";
          continue;
        }
        if (ch === '"' || ch === "'") {
          q = ch;
          cur += ch;
          continue;
        }
        if (ch === "(" || ch === "[") {
          d++;
          cur += ch;
          continue;
        }
        if (ch === ")" || ch === "]") {
          d = Math.max(0, d - 1);
          cur += ch;
          continue;
        }
        if (ch === " " && d === 0) {
          if (cur) {
            out.push(cur);
            cur = "";
          }
          continue;
        }
        cur += ch;
      }
      if (cur)
        out.push(cur);
      return out;
    };
    const canonBox = (val) => {
      const parts = splitTopSpaces(val);
      if (parts.length < 2 || parts.length > 4)
        return val;
      const t = parts[0], r = parts[1], b = parts.length >= 3 ? parts[2] : t, l = parts.length === 4 ? parts[3] : r;
      if (l === r) {
        if (b === t)
          return r === t ? t : t + " " + r;
        return t + " " + r + " " + b;
      }
      return t + " " + r + " " + b + " " + l;
    };
    const fmtAlpha = (a) => {
      if (!Number.isFinite(a))
        return "1";
      const clamped = Math.max(0, Math.min(1, a));
      return String(Math.round(clamped * 1000) / 1000);
    };
    const normRgb = (body) => {
      const cleaned = body.trim().replace(/\s*\/\s*/g, " / ").replace(/\s*,\s*/g, ",");
      let rgbPart = cleaned;
      let alphaStr = null;
      const slashIdx = cleaned.indexOf("/");
      if (slashIdx >= 0) {
        rgbPart = cleaned.slice(0, slashIdx).trim();
        alphaStr = cleaned.slice(slashIdx + 1).trim();
      }
      const comps = rgbPart.indexOf(",") >= 0 ? rgbPart.split(",") : rgbPart.split(/\s+/);
      if (alphaStr === null && comps.length === 4) {
        alphaStr = comps[3].trim();
        comps.length = 3;
      }
      if (comps.length !== 3)
        return null;
      const nums = [];
      for (let i = 0;i < 3; i++) {
        const c = comps[i].trim();
        if (/^\d+(?:\.\d+)?%$/.test(c))
          nums.push(Math.round(parseFloat(c) / 100 * 255));
        else if (/^\d+(?:\.\d+)?$/.test(c))
          nums.push(Math.round(parseFloat(c)));
        else
          return null;
      }
      let alpha = 1;
      if (alphaStr !== null) {
        if (/^\d*(?:\.\d+)?%$/.test(alphaStr))
          alpha = parseFloat(alphaStr) / 100;
        else if (/^\d*(?:\.\d+)?$/.test(alphaStr))
          alpha = parseFloat(alphaStr);
        else
          return null;
      }
      const aStr = fmtAlpha(alpha);
      return aStr === "1" ? "rgb(" + nums[0] + "," + nums[1] + "," + nums[2] + ")" : "rgba(" + nums[0] + "," + nums[1] + "," + nums[2] + "," + aStr + ")";
    };
    let colorCtx;
    const colorCache = mkDict();
    const resolveBrowserColor = (word) => {
      if (COLORS[word])
        return COLORS[word];
      if (colorCache[word] !== undefined)
        return colorCache[word];
      if (colorCtx === undefined) {
        colorCtx = null;
        try {
          const d = globalThis.document;
          if (d && typeof d.createElement === "function") {
            const cv = d.createElement("canvas");
            cv.width = 1;
            cv.height = 1;
            colorCtx = cv.getContext?.("2d", { willReadFrequently: true }) ?? cv.getContext?.("2d") ?? null;
          }
        } catch {
          colorCtx = null;
        }
      }
      if (!colorCtx) {
        colorCache[word] = null;
        return null;
      }
      try {
        colorCtx.fillStyle = "#010203";
        colorCtx.fillStyle = word;
        const got = String(colorCtx.fillStyle || "");
        if (got === "#010203") {
          colorCache[word] = null;
          return null;
        }
        if (/^#[0-9a-f]{6}$/i.test(got)) {
          const out = "rgb(" + parseInt(got.slice(1, 3), 16) + "," + parseInt(got.slice(3, 5), 16) + "," + parseInt(got.slice(5, 7), 16) + ")";
          colorCache[word] = out;
          return out;
        }
        const m = /^rgba?\(([^()]+)\)$/i.exec(got);
        if (m) {
          const out = normRgb(m[1]);
          colorCache[word] = out;
          return out;
        }
        if (typeof colorCtx.clearRect === "function" && typeof colorCtx.fillRect === "function" && typeof colorCtx.getImageData === "function") {
          colorCtx.clearRect(0, 0, 1, 1);
          colorCtx.fillStyle = word;
          colorCtx.fillRect(0, 0, 1, 1);
          const px = colorCtx.getImageData(0, 0, 1, 1).data;
          const r = px[0] ?? 0, g = px[1] ?? 0, b = px[2] ?? 0, a = px[3] ?? 255;
          const aStr = fmtAlpha(a / 255);
          const out = aStr === "1" ? "rgb(" + r + "," + g + "," + b + ")" : "rgba(" + r + "," + g + "," + b + "," + aStr + ")";
          colorCache[word] = out;
          return out;
        }
        colorCache[word] = null;
        return null;
      } catch {
        colorCache[word] = null;
        return null;
      }
    };
    const normLinearGradients = (s) => {
      if (s.indexOf("linear-gradient(") < 0)
        return s;
      let out = "";
      let i = 0;
      while (i < s.length) {
        const idx = s.indexOf("linear-gradient(", i);
        if (idx < 0) {
          out += s.slice(i);
          break;
        }
        out += s.slice(i, idx + 16);
        let j = idx + 16, d = 1;
        while (j < s.length && d > 0) {
          const ch = s.charAt(j);
          if (ch === "(")
            d++;
          else if (ch === ")")
            d--;
          j++;
        }
        if (d !== 0) {
          out += s.slice(idx + 16);
          break;
        }
        const inner = s.slice(idx + 16, j - 1);
        const args = splitTopBranches(inner);
        if (args.length >= 2) {
          const firstIsDir = /^(?:to\s|[0-9.-]+(?:deg|rad|grad|turn)$|0$)/i.test(args[0]);
          const firstStop = firstIsDir ? 1 : 0;
          if (firstStop < args.length) {
            args[firstStop] = args[firstStop].replace(/\s+0%?$/, "");
            args[args.length - 1] = args[args.length - 1].replace(/\s+100%$/, "");
          }
        }
        out += args.join(",") + ")";
        i = j;
      }
      return out;
    };
    const normDeclVal = (prop, rawVal) => {
      const p = prop.trim().toLowerCase();
      const isImp = /\s*!\s*important\s*$/i.test(rawVal);
      const stripped = rawVal.replace(/\s*!\s*important\s*$/i, "").trim();
      if (!stripped)
        return "";
      let out = "", i = 0;
      const len = stripped.length;
      while (i < len) {
        const ch = stripped.charAt(i);
        if (ch === '"' || ch === "'") {
          let s = '"';
          i++;
          while (i < len && stripped.charAt(i) !== ch) {
            if (stripped.charAt(i) === "\\" && i + 1 < len) {
              s += stripped.charAt(i) + stripped.charAt(i + 1);
              i += 2;
              continue;
            }
            s += stripped.charAt(i) === '"' ? "\\\"" : stripped.charAt(i);
            i++;
          }
          if (i < len)
            i++;
          out += s + '"';
          continue;
        }
        if (ch === "-" && i + 1 < len && stripped.charAt(i + 1) === "-") {
          let j = i + 2;
          while (j < len && /[A-Za-z0-9_-]/.test(stripped.charAt(j)))
            j++;
          out += stripped.slice(i, j);
          i = j;
          continue;
        }
        if (/\s/.test(ch)) {
          while (i < len && /\s/.test(stripped.charAt(i)))
            i++;
          out += " ";
          continue;
        }
        out += ch.toLowerCase();
        i++;
      }
      let res = "", cur = "", inQ = false;
      const xform = (chunk) => {
        let s = chunk.replace(/\s*,\s*/g, ",").replace(/\(\s+/g, "(").replace(/\s+\)/g, ")").replace(/(^|[\s(,/+*-])\.([0-9]+)/g, "$10.$2").replace(/\bcalc\((-?\d+(?:\.\d+)?(?:[a-z%]+)?)\)/g, "$1").replace(/(^|[\s(,/+*-])(\d+(?:\.\d+)?)ms(?=$|[\s),/;])/g, (_m, lead, n) => {
          const secs = Math.round(parseFloat(n) / 1000 * 1e4) / 1e4;
          return lead + (secs === 0 ? "0" : String(secs) + "s");
        }).replace(/(\d+\.\d*?[1-9])0+(?![0-9])/g, "$1").replace(/(\d+)\.0+(?![0-9])/g, "$1").replace(/(^|[\s(,/+*-])0(?:px|em|rem|ex|ch|vw|vh|vmin|vmax|cm|mm|in|pt|pc|deg|rad|grad|turn|s|ms)(?=$|[\s),/;])/g, "$10").replace(/\btranslate\(([^(),]+),0\)/g, "translate($1)");
        s = s.replace(/\bto top(?=,|\))/g, "0deg").replace(/\bto right(?=,|\))/g, "90deg").replace(/\bto bottom(?=,|\))/g, "180deg").replace(/\bto left(?=,|\))/g, "270deg");
        s = s.replace(/#([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})(?=$|[\s),/;])/g, (_m, hex) => {
          const full = hex.length <= 4 ? hex.split("").map((c) => c + c).join("") : hex;
          const r = parseInt(full.slice(0, 2), 16), g = parseInt(full.slice(2, 4), 16), b = parseInt(full.slice(4, 6), 16);
          if (full.length === 8) {
            const a = fmtAlpha(parseInt(full.slice(6, 8), 16) / 255);
            return a === "1" ? "rgb(" + r + "," + g + "," + b + ")" : "rgba(" + r + "," + g + "," + b + "," + a + ")";
          }
          return "rgb(" + r + "," + g + "," + b + ")";
        });
        s = s.replace(/rgba?\(([^()]+)\)/g, (full, body) => normRgb(body) ?? full);
        if (!NON_COLOR[p] && p.slice(0, 2) !== "--") {
          s = s.replace(/(?:oklch|oklab|lch|lab|hsla?|hwb)\([^()]+\)/g, (full) => resolveBrowserColor(full) ?? full);
          s = s.replace(/(^|[\s(,/;])([a-z]{3,20})(?=$|[\s),/;])/g, (full, lead, word) => {
            const mapped = resolveBrowserColor(word);
            return mapped ? lead + mapped : full;
          });
        }
        if (s.indexOf("linear-gradient(") >= 0)
          s = normLinearGradients(s);
        return s;
      };
      const trimmed = out.trim();
      for (let k = 0;k < trimmed.length; k++) {
        const c = trimmed.charAt(k);
        if (inQ) {
          res += c;
          if (c === "\\" && k + 1 < trimmed.length) {
            res += trimmed.charAt(++k);
            continue;
          }
          if (c === '"')
            inQ = false;
          continue;
        }
        if (c === '"') {
          if (cur) {
            res += xform(cur);
            cur = "";
          }
          res += c;
          inQ = true;
          continue;
        }
        cur += c;
      }
      if (cur)
        res += xform(cur);
      if (p === "font-weight") {
        if (res === "normal")
          res = "400";
        else if (res === "bold")
          res = "700";
      } else if (p === "border" || p === "border-top" || p === "border-right" || p === "border-bottom" || p === "border-left" || p === "outline") {
        if (res === "0" || res === "none")
          res = "none";
      } else if (p === "flex") {
        if (res === "none")
          res = "0 0 auto";
        else if (res === "auto")
          res = "1 1 auto";
        else if (res === "initial")
          res = "0 1 auto";
        else if (/^\d+(?:\.\d+)?$/.test(res))
          res = res + " 1 0%";
      } else if (p === "margin" || p === "padding" || p === "inset" || p === "border-width" || p === "border-style" || p === "border-color") {
        res = canonBox(res);
      } else if (p === "border-radius" && res.indexOf("/") < 0) {
        res = canonBox(res);
      } else if (p === "gap" || p === "overflow") {
        const parts = splitTopSpaces(res);
        if (parts.length === 2 && parts[0] === parts[1])
          res = parts[0];
      }
      return isImp ? res + " !important" : res;
    };
    const splitTopBranches = (s) => {
      const out = [];
      let q = "", d = 0, st = 0;
      for (let i = 0;i < s.length; i++) {
        const ch = s.charAt(i);
        if (ch === "\\") {
          i++;
          continue;
        }
        if (q) {
          if (ch === q)
            q = "";
          continue;
        }
        if (ch === '"' || ch === "'") {
          q = ch;
          continue;
        }
        if (ch === "(" || ch === "[")
          d++;
        else if (ch === ")" || ch === "]")
          d = Math.max(0, d - 1);
        else if (ch === "," && d === 0) {
          const part = s.slice(st, i).trim();
          if (part)
            out.push(part);
          st = i + 1;
        }
      }
      const tail = s.slice(st).trim();
      if (tail)
        out.push(tail);
      return out;
    };
    const readCssIdentAt = (sel, start) => {
      const len = sel.length;
      let j = start;
      let tok = "";
      while (j < len) {
        const c = sel.charAt(j);
        if (c === "\\") {
          let hex = "";
          let k = j + 1;
          while (k < len && hex.length < 6 && /[0-9a-fA-F]/.test(sel.charAt(k))) {
            hex += sel.charAt(k);
            k++;
          }
          if (hex.length > 0) {
            const cp = parseInt(hex, 16);
            if (cp > 0 && cp <= 1114111)
              tok += String.fromCodePoint(cp);
            if (k < len && (sel.charAt(k) === " " || sel.charAt(k) === "\t" || sel.charAt(k) === `
`))
              k++;
            j = k;
            continue;
          }
          if (j + 1 < len) {
            tok += sel.charAt(j + 1);
            j += 2;
            continue;
          }
          break;
        }
        if (/[A-Za-z0-9_-]/.test(c)) {
          tok += c;
          j++;
          continue;
        }
        break;
      }
      return { tok, end: j };
    };
    const classTokensOfSelector = (sel) => {
      const out = [];
      let quote = "";
      let brackets = 0;
      const len = sel.length;
      for (let i = 0;i < len; i++) {
        const ch = sel.charAt(i);
        if (quote) {
          if (ch === "\\") {
            i++;
            continue;
          }
          if (ch === quote)
            quote = "";
          continue;
        }
        if (ch === '"' || ch === "'") {
          quote = ch;
          continue;
        }
        if (ch === "[") {
          brackets++;
          continue;
        }
        if (ch === "]") {
          if (brackets > 0)
            brackets--;
          continue;
        }
        if (brackets > 0)
          continue;
        if (ch === "\\") {
          i++;
          continue;
        }
        const next = i + 1 < len ? sel.charAt(i + 1) : "";
        if (ch === "." && next && (i === 0 || !/[0-9]/.test(sel.charAt(i - 1)) || !/[0-9]/.test(next))) {
          const rd = readCssIdentAt(sel, i + 1);
          if (rd.tok.length > 0)
            out.push(rd.tok);
          i = rd.end - 1;
        }
      }
      return out;
    };
    const selectorSkeleton = (sel, tokToLocal) => {
      let out = "", quote = "", brackets = 0;
      const len = sel.length;
      for (let i = 0;i < len; i++) {
        const ch = sel.charAt(i);
        if (quote) {
          out += ch;
          if (ch === "\\" && i + 1 < len) {
            out += sel.charAt(++i);
            continue;
          }
          if (ch === quote)
            quote = "";
          continue;
        }
        if (ch === '"' || ch === "'") {
          quote = ch;
          out += '"';
          continue;
        }
        if (ch === "[") {
          brackets++;
          out += ch;
          continue;
        }
        if (ch === "]") {
          if (brackets > 0)
            brackets--;
          out += ch;
          continue;
        }
        if (brackets > 0) {
          out += ch;
          continue;
        }
        if (ch === "." && i + 1 < len && (i === 0 || !/[0-9]/.test(sel.charAt(i - 1)) || !/[0-9]/.test(sel.charAt(i + 1)))) {
          const rd = readCssIdentAt(sel, i + 1);
          if (rd.tok.length > 0) {
            const mapped = tokToLocal ? tokToLocal[rd.tok] : undefined;
            out += "." + (mapped !== undefined ? mapped : rd.tok);
            i = rd.end - 1;
            continue;
          }
        }
        out += ch;
      }
      return out.replace(/\s+/g, " ").replace(/\s*([>+~])\s*/g, " $1 ").replace(/\(\s+/g, "(").replace(/\s+\)/g, ")").replace(/\s*,\s*/g, ", ").trim();
    };
    const combineNestedSelector = (parent, child) => {
      const pBranches = splitTopBranches(parent);
      const cBranches = splitTopBranches(child);
      const out = [];
      for (let p = 0;p < pBranches.length && out.length < 32; p++) {
        for (let c = 0;c < cBranches.length && out.length < 32; c++) {
          const pb = pBranches[p], cb = cBranches[c];
          out.push(cb.indexOf("&") >= 0 ? cb.replace(/&/g, pb) : pb + " " + cb);
        }
      }
      return out.join(", ");
    };
    const parseDeclBody = (rawBody) => {
      const map = mkDict();
      let cur = "", q = "", d = 0;
      const flush = (stmt) => {
        const s = stmt.trim();
        const colon = s.indexOf(":");
        if (colon <= 0)
          return;
        const prop = s.slice(0, colon).trim().toLowerCase();
        const val = s.slice(colon + 1).trim();
        if (!prop || !val)
          return;
        map[prop] = val;
      };
      for (let i = 0;i < rawBody.length; i++) {
        const ch = rawBody.charAt(i);
        if (ch === "\\") {
          cur += ch + (i + 1 < rawBody.length ? rawBody.charAt(++i) : "");
          continue;
        }
        if (q) {
          cur += ch;
          if (ch === q)
            q = "";
          continue;
        }
        if (ch === '"' || ch === "'") {
          q = ch;
          cur += ch;
          continue;
        }
        if (ch === "(" || ch === "[") {
          d++;
          cur += ch;
          continue;
        }
        if (ch === ")" || ch === "]") {
          d = Math.max(0, d - 1);
          cur += ch;
          continue;
        }
        if (ch === ";" && d === 0) {
          flush(cur);
          cur = "";
          continue;
        }
        cur += ch;
      }
      if (cur)
        flush(cur);
      return map;
    };
    const ruleHasRealDecl = (rule) => {
      const st = rule.style;
      if (st) {
        if (typeof st.length === "number" && st.length > 0)
          return true;
        if (typeof st.cssText === "string" && st.cssText.indexOf(":") > 0)
          return true;
      }
      if (typeof rule.cssText === "string") {
        const open = rule.cssText.indexOf("{");
        const close = rule.cssText.lastIndexOf("}");
        if (open >= 0 && close > open && rule.cssText.slice(open + 1, close).indexOf(":") > 0)
          return true;
      }
      return false;
    };
    const getParsedDecls = (rb) => {
      if (rb.parsed)
        return rb.parsed;
      let body = "";
      if (rb.rule.style && typeof rb.rule.style.cssText === "string" && rb.rule.style.cssText.trim()) {
        body = rb.rule.style.cssText;
      } else if (typeof rb.rule.cssText === "string") {
        const open = rb.rule.cssText.indexOf("{");
        const close = rb.rule.cssText.lastIndexOf("}");
        body = open >= 0 && close > open ? rb.rule.cssText.slice(open + 1, close) : "";
      }
      rb.parsed = body ? parseDeclBody(body) : mkDict();
      return rb.parsed;
    };
    const parseDetachedSheet = (cssText) => {
      try {
        const Ctor = globalThis.CSSStyleSheet;
        if (typeof Ctor !== "function")
          return null;
        const sheet = new Ctor;
        if (typeof sheet.replaceSync !== "function")
          return null;
        sheet.replaceSync(cssText);
        return sheet.cssRules ?? null;
      } catch {
        return null;
      }
    };
    const hasBrowserCssom = () => {
      try {
        const Ctor = globalThis.CSSStyleSheet;
        if (typeof Ctor !== "function")
          return false;
        const s = new Ctor;
        return typeof s.replaceSync === "function";
      } catch {
        return false;
      }
    };
    const unhashKeyframeVal = (val, entry, cand) => {
      if (!cand || !entry.keyframes || entry.keyframes.length === 0)
        return val;
      const parts = val.split(",");
      const out = [];
      for (let i = 0;i < parts.length; i++) {
        let name = parts[i].trim();
        for (let k = 0;k < entry.keyframes.length; k++) {
          const kf = entry.keyframes[k];
          if (name === kf)
            break;
          if (cand.bundler === "lightning" && cand.hashPrefix && name === cand.hashPrefix + "_" + kf) {
            name = kf;
            break;
          }
          if (cand.bundler === "vite" && cand.hashPrefix) {
            const vm = VITE_TOK_RE.exec(name);
            if (vm && vm[1] === kf && vm[2] === cand.hashPrefix) {
              name = kf;
              break;
            }
          }
          if (cand.bundler === "turbo" && cand.hashPrefix && name === cand.hashPrefix + "__" + kf) {
            name = kf;
            break;
          }
          if (cand.bundler === "webpack") {
            const sep = name.lastIndexOf("__");
            if (sep > 0) {
              const left = name.slice(0, sep);
              if (left === kf || cand.mod && left === cand.mod + "_" + kf) {
                name = kf;
                break;
              }
            }
          }
        }
        out.push(name);
      }
      return out.join(",");
    };
    const unhashGridAreasVal = (val, cand) => {
      if (!cand)
        return val;
      const stripTok = (tok) => {
        if (cand.bundler === "lightning" && cand.hashPrefix && tok.length > cand.hashPrefix.length + 1 && tok.slice(0, cand.hashPrefix.length + 1) === cand.hashPrefix + "_") {
          return tok.slice(cand.hashPrefix.length + 1);
        }
        if (cand.bundler === "turbo" && cand.hashPrefix && tok.length > cand.hashPrefix.length + 2 && tok.slice(0, cand.hashPrefix.length + 2) === cand.hashPrefix + "__") {
          return tok.slice(cand.hashPrefix.length + 2);
        }
        if (cand.bundler === "vite" && cand.hashPrefix) {
          const vm = VITE_TOK_RE.exec(tok);
          if (vm && vm[2] === cand.hashPrefix)
            return vm[1];
        }
        if (cand.bundler === "webpack") {
          const sep = tok.lastIndexOf("__");
          if (sep > 0) {
            const left = tok.slice(0, sep);
            if (cand.mod && left.length > cand.mod.length + 1 && left.slice(0, cand.mod.length + 1) === cand.mod + "_")
              return left.slice(cand.mod.length + 1);
            return left;
          }
        }
        return tok;
      };
      return val.replace(/"([^"]*)"|'([^']*)'/g, (_m, dq, sq) => {
        const body = dq !== undefined ? dq : sq ?? "";
        const parts = body.trim().split(/\s+/).filter(Boolean).map(stripTok);
        return '"' + parts.join(" ") + '"';
      });
    };
    const normCondAtom = (raw) => {
      let s = raw.trim().toLowerCase().replace(/\s+/g, " ").replace(/\(\s+/g, "(").replace(/\s+\)/g, ")").replace(/\s*:\s*/g, ": ").replace(/^all\s+and\s+/i, "");
      s = s.replace(/\((width|height)\s*<=\s*([^()]+)\)/g, "(max-$1: $2)").replace(/\((width|height)\s*>=\s*([^()]+)\)/g, "(min-$1: $2)").replace(/\(([^()<>=\s]+)\s*<=\s*(width|height)\)/g, "(min-$2: $1)").replace(/\(([^()<>=\s]+)\s*>=\s*(width|height)\)/g, "(max-$2: $1)").replace(/\((width|height)\s*<\s*([^()]+)\)/g, "(max-$1: $2)").replace(/\((width|height)\s*>\s*([^()]+)\)/g, "(min-$1: $2)").replace(/(\d+)\.0+([a-z%]+)/g, "$1$2");
      return s;
    };
    const ruleCondOf = (r) => {
      if (r.type === 4) {
        const mt = r.media && typeof r.media.mediaText === "string" ? String(r.media.mediaText) : typeof r.conditionText === "string" ? r.conditionText : "";
        const n = normCondAtom(mt);
        return n ? "@media " + n : "@media";
      }
      if (r.type === 12) {
        const ct = typeof r.conditionText === "string" ? normCondAtom(r.conditionText) : "";
        return ct ? "@supports " + ct : "@supports";
      }
      if (typeof r.conditionText === "string" && r.selectorText === undefined && r.type !== 1) {
        const ct = normCondAtom(r.conditionText);
        const kind = typeof r.cssText === "string" && /^@container\b/i.test(r.cssText) ? "@container" : "@cond";
        return ct ? kind + " " + ct : kind;
      }
      return "";
    };
    const extractCssomStyleDecls = (style, entry, cand) => {
      const out = mkDict();
      const len = typeof style.length === "number" ? style.length : 0;
      let hasEmptyLonghand = false;
      for (let i = 0;i < len; i++) {
        const prop = style[i];
        if (typeof prop !== "string" || !prop)
          continue;
        let val = "";
        let prio = "";
        try {
          val = typeof style.getPropertyValue === "function" ? style.getPropertyValue(prop) : "";
        } catch {
          val = "";
        }
        try {
          prio = typeof style.getPropertyPriority === "function" ? style.getPropertyPriority(prop) : "";
        } catch {
          prio = "";
        }
        if (!val || !val.trim()) {
          hasEmptyLonghand = true;
          continue;
        }
        const p = prop.toLowerCase();
        if (p === "animation-name")
          val = unhashKeyframeVal(val, entry, cand);
        else if (p === "grid-template-areas")
          val = unhashGridAreasVal(val, cand);
        const norm = normDeclVal(p, prio === "important" ? val + " !important" : val);
        if (norm)
          out[p] = norm;
      }
      if (hasEmptyLonghand && typeof style.cssText === "string" && style.cssText.indexOf("var(") >= 0) {
        const parsed = parseDeclBody(style.cssText);
        const keys = Object.keys(parsed);
        for (let i = 0;i < keys.length; i++) {
          const p = keys[i];
          const v = parsed[p];
          if (v.indexOf("var(") >= 0 && out[p] === undefined) {
            out[p] = normDeclVal(p, v);
          }
        }
      }
      const sides = ["top", "right", "bottom", "left"];
      for (let s = 0;s < sides.length; s++) {
        const side = sides[s];
        const bw = out["border-" + side + "-width"];
        const bs = out["border-" + side + "-style"];
        const imp = bs && bs.slice(-11) === " !important" || bw && bw.slice(-11) === " !important" ? " !important" : "";
        const bwBase = bw ? bw.replace(/ !important$/, "") : "";
        const bsBase = bs ? bs.replace(/ !important$/, "") : "";
        if (bsBase === "none" || bwBase === "0" && (!bsBase || bsBase === "initial" || bsBase === "none")) {
          out["border-" + side + "-width"] = "0" + imp;
          out["border-" + side + "-style"] = "none" + imp;
        }
      }
      const ow = out["outline-width"], os = out["outline-style"];
      const oImp = os && os.slice(-11) === " !important" || ow && ow.slice(-11) === " !important" ? " !important" : "";
      const owBase = ow ? ow.replace(/ !important$/, "") : "";
      const osBase = os ? os.replace(/ !important$/, "") : "";
      if (osBase === "none" || owBase === "0" && (!osBase || osBase === "initial" || osBase === "none")) {
        out["outline-width"] = "0" + oImp;
        out["outline-style"] = "none" + oImp;
      }
      const bgImg = out["background-image"], bgCol = out["background-color"];
      const bgPx = out["background-position-x"], bgPy = out["background-position-y"];
      if (bgImg !== undefined && bgCol !== undefined && bgPx !== undefined && bgPy !== undefined) {
        const bgImp = bgImg.slice(-11) === " !important" ? " !important" : "";
        const bi = bgImg.replace(/ !important$/, "");
        const bc = bgCol.replace(/ !important$/, "");
        const bx = bgPx.replace(/ !important$/, "");
        const by = bgPy.replace(/ !important$/, "");
        if ((bi === "none" || bi === "initial") && (bc === "initial" || bc === "rgba(0,0,0,0)") && (bx === "initial" || bx === "0" || bx === "0%") && (by === "initial" || by === "0" || by === "0%")) {
          out["background-image"] = "none" + bgImp;
          out["background-color"] = "initial" + bgImp;
          out["background-position-x"] = "0" + bgImp;
          out["background-position-y"] = "0" + bgImp;
        }
      }
      return out;
    };
    const mergeDeclsIntoBucket = (buckets, key, decls) => {
      const keys = Object.keys(decls);
      if (keys.length === 0)
        return;
      let b = buckets[key];
      if (!b) {
        b = mkDict();
        buckets[key] = b;
      }
      for (let i = 0;i < keys.length; i++)
        b[keys[i]] = decls[keys[i]];
    };
    const buildCssomBucketsFromCss = (css, entry) => {
      if (typeof css !== "string" || !css.trim())
        return null;
      const rules = parseDetachedSheet(css);
      if (!rules || rules.length === 0)
        return null;
      const buckets = mkDict();
      let hasBase = false;
      const walk = (list, condKey, depth) => {
        if (depth > MAX_DEPTH)
          return;
        for (let i = 0;i < list.length; i++) {
          const r = list[i];
          if (!r)
            continue;
          const rc = ruleCondOf(r);
          const nextCond = rc ? condKey ? condKey + " && " + rc : rc : condKey;
          if (typeof r.selectorText === "string" && r.style) {
            const decls = extractCssomStyleDecls(r.style, entry, null);
            if (Object.keys(decls).length > 0) {
              const branches = splitTopBranches(r.selectorText);
              for (let b = 0;b < branches.length; b++) {
                const sk = selectorSkeleton(branches[b], null);
                if (!sk)
                  continue;
                const k = sk + "|" + condKey;
                mergeDeclsIntoBucket(buckets, k, decls);
                if (!hasInteractivePseudo(sk))
                  hasBase = true;
              }
            }
          }
          if (r.cssRules && r.cssRules.length > 0)
            walk(r.cssRules, nextCond, depth + 1);
        }
      };
      walk(rules, "", 0);
      return Object.keys(buckets).length > 0 ? { buckets, hasBase } : null;
    };
    const cssomBucketsMatchBothWays = (expected, compiled) => {
      const hKeys = Object.keys(expected);
      const cKeys = Object.keys(compiled);
      if (hKeys.length !== cKeys.length)
        return false;
      for (let i = 0;i < hKeys.length; i++) {
        const k = hKeys[i];
        const hDecls = expected[k];
        const cDecls = compiled[k];
        if (!cDecls)
          return false;
        const hProps = Object.keys(hDecls);
        for (let p = 0;p < hProps.length; p++) {
          const prop = hProps[p];
          if (cDecls[prop] !== hDecls[prop])
            return false;
        }
        const cProps = Object.keys(cDecls);
        for (let p = 0;p < cProps.length; p++) {
          const prop = cProps[p];
          if (hDecls[prop] !== undefined)
            continue;
          const vm = VENDOR_PROP_RE.exec(prop);
          if (vm && hDecls[vm[1]] !== undefined)
            continue;
          return false;
        }
      }
      return true;
    };
    const headBucketsCache = mkDict();
    const twinBucketsCache = mkDict();
    const verifyCssomBothWays = (entry, cand, idx) => {
      let headData = headBucketsCache[entry.path];
      if (headData === undefined) {
        headData = buildCssomBucketsFromCss(entry.headCss, entry);
        headBucketsCache[entry.path] = headData;
      }
      if (!headData || !headData.hasBase)
        return false;
      const tokToLocal = mkDict();
      const allCandToks = [];
      const classes = entry.classes;
      for (let i = 0;i < classes.length; i++) {
        const local = classes[i];
        const list = cand.map[local] || [];
        for (let j = 0;j < list.length; j++) {
          tokToLocal[list[j]] = local;
          allCandToks.push(list[j]);
        }
      }
      const seenBranches = [];
      for (let i = 0;i < allCandToks.length; i++) {
        const list = idx.branchesByTok[allCandToks[i]];
        if (!list)
          continue;
        for (let b = 0;b < list.length; b++) {
          if (seenBranches.indexOf(list[b]) < 0)
            seenBranches.push(list[b]);
        }
      }
      if (seenBranches.length === 0)
        return false;
      seenBranches.sort((a, b) => a.order - b.order);
      const compBuckets = mkDict();
      let compHasBase = false;
      for (let b = 0;b < seenBranches.length; b++) {
        const br = seenBranches[b];
        if (!br.rule.style)
          continue;
        const decls = extractCssomStyleDecls(br.rule.style, entry, cand);
        if (Object.keys(decls).length === 0)
          continue;
        const sk = selectorSkeleton(br.selector, tokToLocal);
        if (!sk)
          continue;
        const k = sk + "|" + br.condKey;
        mergeDeclsIntoBucket(compBuckets, k, decls);
        if (!br.interactivePseudo)
          compHasBase = true;
      }
      if (!compHasBase)
        return false;
      if (!cssomBucketsMatchBothWays(headData.buckets, compBuckets))
        return false;
      if (entry.twinHeadCss && entry.twinHeadCss.length > 0) {
        let twinList = twinBucketsCache[entry.path];
        if (twinList === undefined) {
          twinList = [];
          for (let t = 0;t < entry.twinHeadCss.length; t++) {
            twinList.push(buildCssomBucketsFromCss(entry.twinHeadCss[t], entry));
          }
          twinBucketsCache[entry.path] = twinList;
        }
        for (let t = 0;t < twinList.length; t++) {
          const tb = twinList[t];
          if (!tb || !tb.hasBase)
            return false;
          if (cssomBucketsMatchBothWays(tb.buckets, compBuckets))
            return false;
        }
      }
      return true;
    };
    const readPropVal = (rb, prop) => {
      if (rb.rule.style && typeof rb.rule.style.getPropertyValue === "function") {
        try {
          const v = rb.rule.style.getPropertyValue(prop);
          if (typeof v === "string" && v.trim())
            return v.trim();
        } catch {}
      }
      const parsed = getParsedDecls(rb);
      if (parsed[prop])
        return parsed[prop];
      if (prop === "margin-top" || prop === "margin-right" || prop === "margin-bottom" || prop === "margin-left") {
        if (parsed.margin) {
          const p = splitTopSpaces(parsed.margin);
          const side = prop.slice(7);
          if (p.length >= 1 && p.length <= 4) {
            const t = p[0], r = p[1] ?? t, b = p[2] ?? t, l = p[3] ?? r;
            return side === "top" ? t : side === "right" ? r : side === "bottom" ? b : l;
          }
        }
      }
      if (prop === "padding-top" || prop === "padding-right" || prop === "padding-bottom" || prop === "padding-left") {
        if (parsed.padding) {
          const p = splitTopSpaces(parsed.padding);
          const side = prop.slice(8);
          if (p.length >= 1 && p.length <= 4) {
            const t = p[0], r = p[1] ?? t, b = p[2] ?? t, l = p[3] ?? r;
            return side === "top" ? t : side === "right" ? r : side === "bottom" ? b : l;
          }
        }
      }
      if ((prop === "row-gap" || prop === "column-gap") && parsed.gap) {
        const p = splitTopSpaces(parsed.gap);
        if (p.length === 1)
          return p[0];
        if (p.length === 2)
          return prop === "row-gap" ? p[0] : p[1];
      }
      if ((prop === "border-top" || prop === "border-right" || prop === "border-bottom" || prop === "border-left") && parsed.border) {
        return parsed.border;
      }
      return "";
    };
    const tokenBagEqual = (a, b) => {
      const ta = splitTopSpaces(a).sort();
      const tb = splitTopSpaces(b).sort();
      if (ta.length !== tb.length)
        return false;
      for (let i = 0;i < ta.length; i++)
        if (ta[i] !== tb[i])
          return false;
      return true;
    };
    const ruleMatchesDecl = (rb, prop, expected) => {
      if (expected === "*")
        return false;
      const direct = readPropVal(rb, prop);
      if (direct) {
        const nd = normDeclVal(prop, direct);
        if (nd === expected)
          return true;
        if ((prop === "border" || prop === "border-top" || prop === "border-right" || prop === "border-bottom" || prop === "border-left" || prop === "outline") && tokenBagEqual(nd, expected)) {
          return true;
        }
      }
      if (prop === "background" && expected.indexOf(" ") < 0) {
        const bgc = readPropVal(rb, "background-color");
        if (bgc && normDeclVal("background-color", bgc) === expected)
          return true;
      }
      if (prop === "background-color") {
        const bg = readPropVal(rb, "background");
        if (bg && bg.indexOf(" ") < 0 && normDeclVal("background-color", bg) === expected)
          return true;
      }
      if (prop === "gap") {
        const rg = readPropVal(rb, "row-gap"), cg = readPropVal(rb, "column-gap");
        if (rg && cg && normDeclVal("gap", rg + " " + cg) === expected)
          return true;
      }
      if (prop === "margin" || prop === "padding" || prop === "inset") {
        const t = readPropVal(rb, prop + "-top"), r = readPropVal(rb, prop + "-right");
        const b = readPropVal(rb, prop + "-bottom"), l = readPropVal(rb, prop + "-left");
        if (t && r && b && l && normDeclVal(prop, t + " " + r + " " + b + " " + l) === expected)
          return true;
      }
      if (prop === "border-radius") {
        const tl = readPropVal(rb, "border-top-left-radius"), tr = readPropVal(rb, "border-top-right-radius");
        const br = readPropVal(rb, "border-bottom-right-radius"), bl = readPropVal(rb, "border-bottom-left-radius");
        if (tl && tr && br && bl && normDeclVal("border-radius", tl + " " + tr + " " + br + " " + bl) === expected)
          return true;
      }
      if (prop === "border" || prop === "border-top" || prop === "border-right" || prop === "border-bottom" || prop === "border-left" || prop === "outline") {
        const w = readPropVal(rb, prop + "-width"), s = readPropVal(rb, prop + "-style"), c = readPropVal(rb, prop + "-color");
        if (w || s || c) {
          if (expected === "none" && (s === "none" || normDeclVal("border-width", w) === "0"))
            return true;
          const parts = [];
          if (w)
            parts.push(w);
          if (s)
            parts.push(s);
          if (c)
            parts.push(c);
          if (tokenBagEqual(normDeclVal(prop, parts.join(" ")), expected))
            return true;
        }
      }
      if (prop === "text-decoration" && expected === "none") {
        const tdl = readPropVal(rb, "text-decoration-line");
        if (tdl && normDeclVal("text-decoration-line", tdl) === "none")
          return true;
      }
      if (prop === "list-style" && expected === "none") {
        const lst = readPropVal(rb, "list-style-type");
        if (lst && normDeclVal("list-style-type", lst) === "none")
          return true;
      }
      if (prop === "flex") {
        const fg = readPropVal(rb, "flex-grow"), fs = readPropVal(rb, "flex-shrink"), fb = readPropVal(rb, "flex-basis");
        if (fg && fs && fb && normDeclVal("flex", fg + " " + fs + " " + fb) === expected)
          return true;
      }
      if (prop === "overflow") {
        const ox = readPropVal(rb, "overflow-x"), oy = readPropVal(rb, "overflow-y");
        if (ox && oy && normDeclVal("overflow", ox + " " + oy) === expected)
          return true;
      }
      return false;
    };
    const propCoveredBySpec = (compProp, specProps) => {
      if (specProps[compProp])
        return true;
      const vm = VENDOR_PROP_RE.exec(compProp);
      if (vm && specProps[vm[1]])
        return true;
      if (compProp.indexOf("margin-") === 0 && specProps.margin)
        return true;
      if (compProp.indexOf("padding-") === 0 && specProps.padding)
        return true;
      if (compProp.indexOf("border-") === 0 && (specProps.border || specProps["border-radius"]))
        return true;
      if (compProp.indexOf("outline-") === 0 && specProps.outline)
        return true;
      if (compProp.indexOf("background-") === 0 && specProps.background)
        return true;
      if (compProp.indexOf("flex-") === 0 && specProps.flex)
        return true;
      if (compProp.indexOf("overflow-") === 0 && specProps.overflow)
        return true;
      if ((compProp === "row-gap" || compProp === "column-gap") && specProps.gap)
        return true;
      if (compProp === "text-decoration-line" && specProps["text-decoration"])
        return true;
      if (compProp === "list-style-type" && specProps["list-style"])
        return true;
      if ((compProp === "top" || compProp === "right" || compProp === "bottom" || compProp === "left") && specProps.inset)
        return true;
      return false;
    };
    const verifyCandidateDeclsFallback = (rules, map, idx) => {
      let anyBaseSpecMatched = false;
      const matchedBranches = [];
      for (let r = 0;r < rules.length; r++) {
        const spec = rules[r];
        if (spec.classes.length === 0 || spec.decls.length === 0)
          return false;
        const firstToks = map[spec.classes[0]];
        if (!firstToks || firstToks.length === 0)
          return false;
        const pool = [];
        for (let t = 0;t < firstToks.length; t++) {
          const list = idx.branchesByTok[firstToks[t]];
          if (list) {
            for (let b = 0;b < list.length; b++)
              if (pool.indexOf(list[b]) < 0)
                pool.push(list[b]);
          }
        }
        if (pool.length === 0)
          return false;
        const specProps = mkDict();
        for (let d = 0;d < spec.decls.length; d++)
          specProps[spec.decls[d][0]] = true;
        let ruleOk = false;
        for (let b = 0;b < pool.length; b++) {
          const br = pool[b];
          if (Boolean(spec.interactivePseudo) !== br.interactivePseudo)
            continue;
          let classesOk = true;
          for (let c = 1;c < spec.classes.length; c++) {
            const cToks = map[spec.classes[c]];
            if (!cToks || cToks.length === 0) {
              classesOk = false;
              break;
            }
            let anyTok = false;
            for (let t = 0;t < cToks.length; t++)
              if (br.toks[cToks[t]]) {
                anyTok = true;
                break;
              }
            if (!anyTok) {
              classesOk = false;
              break;
            }
          }
          if (!classesOk)
            continue;
          let declsOk = true;
          for (let d = 0;d < spec.decls.length; d++) {
            const pair = spec.decls[d];
            if (!ruleMatchesDecl(br, pair[0], pair[1])) {
              declsOk = false;
              break;
            }
          }
          if (!declsOk)
            continue;
          const parsed = getParsedDecls(br);
          const cProps = Object.keys(parsed);
          let noExtra = true;
          for (let p = 0;p < cProps.length; p++) {
            if (!propCoveredBySpec(cProps[p], specProps)) {
              noExtra = false;
              break;
            }
          }
          if (!noExtra)
            continue;
          ruleOk = true;
          if (!spec.interactivePseudo)
            anyBaseSpecMatched = true;
          if (matchedBranches.indexOf(br) < 0)
            matchedBranches.push(br);
          break;
        }
        if (!ruleOk)
          return false;
      }
      if (!anyBaseSpecMatched)
        return false;
      const mapKeys = Object.keys(map);
      for (let i = 0;i < mapKeys.length; i++) {
        const toks = map[mapKeys[i]];
        for (let t = 0;t < toks.length; t++) {
          const list = idx.branchesByTok[toks[t]];
          if (!list)
            continue;
          for (let b = 0;b < list.length; b++) {
            if (matchedBranches.indexOf(list[b]) < 0)
              return false;
          }
        }
      }
      return true;
    };
    let sheetIndex = null;
    const getSheetIndex = () => {
      if (sheetIndex)
        return sheetIndex;
      const idx = {
        readableRules: 0,
        incomplete: false,
        allToks: mkDict(),
        allTokList: [],
        vite: mkDict(),
        turbo: mkDict(),
        webpackSheets: [],
        webpackAll: mkDict(),
        branchesByTok: mkDict()
      };
      if (!doc || doc.incomplete) {
        idx.incomplete = true;
        sheetIndex = idx;
        return idx;
      }
      if (typeof doc.querySelectorAll === "function") {
        try {
          const links = doc.querySelectorAll('link[rel~="stylesheet"]');
          for (let i = 0;i < links.length; i++) {
            const lnk = links[i];
            if (lnk && !lnk.disabled && !lnk.sheet) {
              idx.incomplete = true;
              sheetIndex = idx;
              return idx;
            }
          }
        } catch {
          idx.incomplete = true;
          sheetIndex = idx;
          return idx;
        }
      }
      const visitedSheets = [];
      let branchOrder = 0;
      let extraCount = 0;
      let extraBytes = 0;
      const tryExtraSheet = (href) => {
        if (!href || !extraSheets || extraCount >= MAX_EXTRA_COUNT)
          return null;
        const css = extraSheets[href];
        if (typeof css !== "string" || css.length === 0 || css.length > MAX_EXTRA_ONE)
          return null;
        if (extraBytes + css.length > MAX_EXTRA_TOTAL)
          return null;
        extraCount++;
        extraBytes += css.length;
        return parseDetachedSheet(css);
      };
      const recordBranchTok = (tok, branch) => {
        let list = idx.branchesByTok[tok];
        if (!list) {
          list = [];
          idx.branchesByTok[tok] = list;
        }
        list.push(branch);
      };
      const walkRules = (rules, depth, sheetWp, condKey, parentSel) => {
        if (idx.incomplete)
          return;
        if (depth > MAX_DEPTH) {
          idx.incomplete = true;
          return;
        }
        for (let r = 0;r < rules.length; r++) {
          if (idx.incomplete)
            return;
          if (idx.readableRules >= MAX_RULES) {
            idx.incomplete = true;
            return;
          }
          const rule = rules[r];
          if (!rule)
            continue;
          idx.readableRules++;
          if (typeof rule.href === "string" || rule.type === 3) {
            if (!rule.styleSheet) {
              idx.incomplete = true;
              return;
            }
            if (visitedSheets.indexOf(rule.styleSheet) < 0) {
              visitedSheets.push(rule.styleSheet);
              let impRules;
              try {
                impRules = rule.styleSheet.cssRules;
              } catch {
                const impHref = typeof rule.styleSheet.href === "string" ? rule.styleSheet.href : typeof rule.href === "string" ? rule.href : "";
                const parsed = tryExtraSheet(impHref);
                if (parsed)
                  walkRules(parsed, depth + 1, sheetWp, condKey, "");
                continue;
              }
              if (!impRules) {
                idx.incomplete = true;
                return;
              }
              walkRules(impRules, depth + 1, sheetWp, condKey, "");
            }
            continue;
          }
          const rawSel = typeof rule.selectorText === "string" ? rule.selectorText : "";
          const effectiveSel = rawSel ? parentSel ? combineNestedSelector(parentSel, rawSel) : rawSel : "";
          if (effectiveSel && effectiveSel.indexOf(".") >= 0 && ruleHasRealDecl(rule)) {
            const branches = splitTopBranches(effectiveSel);
            for (let b = 0;b < branches.length; b++) {
              const branchSel = branches[b];
              const toks = classTokensOfSelector(branchSel);
              if (toks.length === 0)
                continue;
              const branchToks = mkDict();
              const uniqToks = [];
              for (let t = 0;t < toks.length; t++) {
                const tok = toks[t];
                branchToks[tok] = true;
                if (!idx.allToks[tok]) {
                  idx.allToks[tok] = true;
                  idx.allTokList.push(tok);
                }
                if (uniqToks.indexOf(tok) < 0)
                  uniqToks.push(tok);
                if (tok.indexOf("_") < 0)
                  continue;
                if (tok.indexOf("-module__") >= 0) {
                  const tm = TURBO_TOK_RE.exec(tok);
                  if (tm) {
                    const stem = tm[1], prefix = stem + "-module__" + tm[2], local = tm[3];
                    let tb = idx.turbo[prefix];
                    if (!tb) {
                      tb = { stem, locals: mkDict() };
                      idx.turbo[prefix] = tb;
                    }
                    tb.locals[local] = tok;
                  }
                } else {
                  const vm = VITE_TOK_RE.exec(tok);
                  if (vm) {
                    const local = vm[1], hash = vm[2];
                    let vb = idx.vite[hash];
                    if (!vb) {
                      vb = mkDict();
                      idx.vite[hash] = vb;
                    }
                    let list = vb[local];
                    if (!list) {
                      list = [];
                      vb[local] = list;
                    }
                    if (list.indexOf(tok) < 0)
                      list.push(tok);
                  } else if (tok.indexOf("__") > 0) {
                    sheetWp[tok] = true;
                    idx.webpackAll[tok] = true;
                  }
                }
              }
              const branch = {
                toks: branchToks,
                selector: branchSel,
                condKey,
                interactivePseudo: hasInteractivePseudo(branchSel),
                order: branchOrder++,
                rule
              };
              for (let k = 0;k < uniqToks.length; k++)
                recordBranchTok(uniqToks[k], branch);
            }
          }
          if (rule.cssRules && rule.cssRules.length > 0) {
            const rc = ruleCondOf(rule);
            const nextCond = rc ? condKey ? condKey + " && " + rc : rc : condKey;
            walkRules(rule.cssRules, depth + 1, sheetWp, nextCond, effectiveSel || parentSel);
          }
        }
      };
      const walkSheetList = (list) => {
        if (!list || list.length === 0 || idx.incomplete)
          return;
        for (let s = 0;s < list.length; s++) {
          if (idx.incomplete)
            return;
          const sheet = list[s];
          if (!sheet || sheet.disabled)
            continue;
          if (idx.readableRules >= MAX_RULES) {
            idx.incomplete = true;
            return;
          }
          if (visitedSheets.indexOf(sheet) >= 0)
            continue;
          visitedSheets.push(sheet);
          let rules;
          try {
            rules = sheet.cssRules;
          } catch {
            const href = typeof sheet.href === "string" ? sheet.href : "";
            const parsed = tryExtraSheet(href);
            if (parsed && parsed.length > 0) {
              const sheetWp = mkDict();
              walkRules(parsed, 0, sheetWp, "", "");
              if (Object.keys(sheetWp).length > 0)
                idx.webpackSheets.push(sheetWp);
            }
            continue;
          }
          if (!rules) {
            idx.incomplete = true;
            return;
          }
          if (rules.length === 0)
            continue;
          const sheetWp = mkDict();
          walkRules(rules, 0, sheetWp, "", "");
          if (Object.keys(sheetWp).length > 0)
            idx.webpackSheets.push(sheetWp);
        }
      };
      walkSheetList(doc.styleSheets);
      walkSheetList(doc.adoptedStyleSheets);
      sheetIndex = idx;
      return idx;
    };
    const exactSetMatch = (bucket, classes) => {
      const keys = Object.keys(bucket);
      if (keys.length !== classes.length)
        return false;
      for (let i = 0;i < classes.length; i++)
        if (bucket[classes[i]] === undefined)
          return false;
      return true;
    };
    const canonicalMapKey = (map, classes) => {
      const parts = [];
      for (let i = 0;i < classes.length; i++) {
        const c = classes[i];
        const list = (map[c] || []).slice().sort();
        parts.push(c + "=" + list.join(","));
      }
      return parts.join(`
`);
    };
    const candidateHasBaseRule = (map, classes, idx) => {
      for (let i = 0;i < classes.length; i++) {
        const toks = map[classes[i]] || [];
        for (let t = 0;t < toks.length; t++) {
          const list = idx.branchesByTok[toks[t]];
          if (!list)
            continue;
          for (let b = 0;b < list.length; b++) {
            if (!list[b].interactivePseudo)
              return true;
          }
        }
      }
      return false;
    };
    const findLightningCandidates = (classes, idx) => {
      const out = [];
      let anchor = classes[0];
      for (let i = 1;i < classes.length; i++) {
        if (classes[i].length > anchor.length)
          anchor = classes[i];
      }
      const suf = "_" + anchor;
      const classSet = mkDict();
      for (let i = 0;i < classes.length; i++)
        classSet[classes[i]] = true;
      const triedHash = mkDict();
      for (let i = 0;i < idx.allTokList.length; i++) {
        const tok = idx.allTokList[i];
        if (tok.length <= suf.length || tok.slice(-suf.length) !== suf)
          continue;
        if (tok.indexOf("-module__") >= 0 || VITE_TOK_RE.test(tok))
          continue;
        const rawHash = tok.slice(0, tok.length - suf.length);
        if (triedHash[rawHash] || !isLightHash(rawHash))
          continue;
        triedHash[rawHash] = true;
        const prefix = rawHash + "_";
        let allPresent = true;
        for (let j = 0;j < classes.length; j++) {
          if (!idx.allToks[prefix + classes[j]]) {
            allPresent = false;
            break;
          }
        }
        if (!allPresent)
          continue;
        let extraFound = false;
        for (let k = 0;k < idx.allTokList.length; k++) {
          const other = idx.allTokList[k];
          if (other.length <= prefix.length || other.slice(0, prefix.length) !== prefix)
            continue;
          const rest = other.slice(prefix.length);
          if (classSet[rest])
            continue;
          if (LOCAL_IDENT_RE.test(rest)) {
            extraFound = true;
            break;
          }
        }
        if (extraFound)
          continue;
        const map = mkDict();
        for (let j = 0;j < classes.length; j++)
          map[classes[j]] = [prefix + classes[j]];
        out.push({ map, bundler: "lightning", hashPrefix: rawHash });
      }
      return out;
    };
    const matchWebpackPool = (pool, classes, mode, mod) => {
      const byLocal = mkDict();
      const toks = Object.keys(pool);
      for (let i = 0;i < toks.length; i++) {
        const tok = toks[i];
        const sep = tok.lastIndexOf("__");
        if (sep <= 0)
          continue;
        const left = tok.slice(0, sep);
        const wHash = tok.slice(sep + 2);
        if (!/^[A-Za-z0-9_-]{1,16}$/.test(wHash))
          continue;
        let local = "";
        if (mode === "named") {
          if (!mod || left.length <= mod.length + 1 || left.slice(0, mod.length + 1) !== mod + "_")
            continue;
          local = left.slice(mod.length + 1);
        } else {
          if (classes.length === 1 && /^[a-z-]+$/.test(wHash))
            continue;
          local = left;
        }
        if (!LOCAL_IDENT_RE.test(local))
          continue;
        let list = byLocal[local];
        if (!list) {
          list = [];
          byLocal[local] = list;
        }
        if (list.indexOf(tok) < 0)
          list.push(tok);
      }
      if (!exactSetMatch(byLocal, classes))
        return null;
      for (let i = 0;i < classes.length; i++)
        if (byLocal[classes[i]].length !== 1)
          return null;
      return byLocal;
    };
    const cssomAvailable = hasBrowserCssom();
    const entryCache = mkDict();
    const resolveEntry = (entry) => {
      const cached = entryCache[entry.path];
      if (cached !== undefined)
        return cached;
      const classes = entry.classes;
      if (!classes || classes.length === 0) {
        entryCache[entry.path] = null;
        return null;
      }
      if (entry.repoUnique === "indistinguishable" || entry.hasBaseDecl === false) {
        entryCache[entry.path] = null;
        return null;
      }
      const idx = getSheetIndex();
      if (idx.incomplete || idx.readableRules === 0) {
        entryCache[entry.path] = null;
        return null;
      }
      const candidates = [];
      const seenKeys = mkDict();
      const addCandidate = (cand) => {
        if (!candidateHasBaseRule(cand.map, classes, idx))
          return;
        const hasPlainCss = typeof entry.headCss === "string" && entry.headCss.length > 0;
        const requireDeclsForPlainCss = hasPlainCss && (cand.bundler === "webpack" || classes.length <= 2);
        const skipDecls = entry.repoUnique === "unique" && !requireDeclsForPlainCss;
        if (!skipDecls) {
          if (entry.headCss === null)
            return;
          const hasTwins = Boolean(entry.twinHeadCss && entry.twinHeadCss.length > 0);
          let declOk = false;
          if (cssomAvailable && hasPlainCss) {
            declOk = verifyCssomBothWays(entry, cand, idx);
          } else if (!hasTwins && entry.rules && entry.rules.length > 0) {
            declOk = verifyCandidateDeclsFallback(entry.rules, cand.map, idx);
          }
          if (!declOk)
            return;
        }
        const k = canonicalMapKey(cand.map, classes);
        if (!seenKeys[k]) {
          seenKeys[k] = true;
          candidates.push(cand.map);
        }
      };
      const lightCands = findLightningCandidates(classes, idx);
      for (let i = 0;i < lightCands.length; i++)
        addCandidate(lightCands[i]);
      const viteHashes = Object.keys(idx.vite);
      for (let i = 0;i < viteHashes.length; i++) {
        const h = viteHashes[i];
        const vb = idx.vite[h];
        if (exactSetMatch(vb, classes)) {
          const map = mkDict();
          for (let j = 0;j < classes.length; j++)
            map[classes[j]] = vb[classes[j]].slice();
          addCandidate({ map, bundler: "vite", hashPrefix: h });
        }
      }
      const turboPrefixes = Object.keys(idx.turbo);
      for (let i = 0;i < turboPrefixes.length; i++) {
        const prefix = turboPrefixes[i];
        const tb = idx.turbo[prefix];
        let modOk = false;
        for (let m = 0;m < entry.mods.length; m++) {
          const mod = entry.mods[m];
          if (tb.stem === mod || tb.stem.length > mod.length && tb.stem.slice(-(mod.length + 1)) === "-" + mod) {
            modOk = true;
            break;
          }
        }
        if (modOk && exactSetMatch(tb.locals, classes)) {
          const map = mkDict();
          for (let j = 0;j < classes.length; j++)
            map[classes[j]] = [tb.locals[classes[j]]];
          addCandidate({ map, bundler: "turbo", hashPrefix: prefix });
        }
      }
      for (let m = 0;m < entry.mods.length; m++) {
        const mod = entry.mods[m];
        let anySheet = false;
        for (let s = 0;s < idx.webpackSheets.length; s++) {
          const hit = matchWebpackPool(idx.webpackSheets[s], classes, "named", mod);
          if (hit) {
            anySheet = true;
            addCandidate({ map: hit, bundler: "webpack", mod });
          }
        }
        if (!anySheet) {
          const hit = matchWebpackPool(idx.webpackAll, classes, "named", mod);
          if (hit)
            addCandidate({ map: hit, bundler: "webpack", mod });
        }
      }
      let anyBareSheet = false;
      for (let s = 0;s < idx.webpackSheets.length; s++) {
        const hit = matchWebpackPool(idx.webpackSheets[s], classes, "bare");
        if (hit) {
          anyBareSheet = true;
          addCandidate({ map: hit, bundler: "webpack" });
        }
      }
      if (!anyBareSheet) {
        const hit = matchWebpackPool(idx.webpackAll, classes, "bare");
        if (hit)
          addCandidate({ map: hit, bundler: "webpack" });
      }
      const winner = candidates.length === 1 ? candidates[0] : null;
      entryCache[entry.path] = winner;
      return winner;
    };
    const markerToEntries = mkDict();
    const allHeads = [];
    if (Array.isArray(heads)) {
      for (let i = 0;i < heads.length; i++) {
        const h = heads[i];
        if (!h || !h.path)
          continue;
        allHeads.push(h);
        if (Array.isArray(h.markers)) {
          for (let j = 0;j < h.markers.length; j++) {
            const mk = h.markers[j];
            let list = markerToEntries[mk];
            if (!list) {
              list = [];
              markerToEntries[mk] = list;
            }
            if (list.indexOf(h) < 0)
              list.push(h);
          }
        }
      }
    }
    const parseGroups = (sel) => {
      const out = [];
      if (sel.indexOf(":is(.") < 0)
        return out;
      IS_GROUP_RE.lastIndex = 0;
      let m;
      while ((m = IS_GROUP_RE.exec(sel)) !== null) {
        const name = m[1];
        const full = m[0];
        const modSuffix = "_" + name + '__"]';
        const mods = [];
        const parts = full.slice(4, -1).split(",");
        for (let p = 0;p < parts.length; p++) {
          const a = parts[p];
          if (a.indexOf('[class^="') === 0 && a.slice(-modSuffix.length) === modSuffix) {
            mods.push(a.slice(9, -modSuffix.length));
          }
        }
        out.push({ index: m.index, len: full.length, name, mods });
      }
      return out;
    };
    const hasModuleGroup = (sel) => parseGroups(sel).length > 0;
    const entriesFor = (sel, groups, marker) => {
      if (marker && markerToEntries[marker])
        return markerToEntries[marker];
      if (markerToEntries["&" + sel])
        return markerToEntries["&" + sel];
      if (marker)
        return [];
      const matched = [];
      for (let i = 0;i < allHeads.length; i++) {
        const h = allHeads[i];
        let ok = true;
        for (let g = 0;g < groups.length; g++) {
          const grp = groups[g];
          if (grp.mods.length > 0) {
            let anyMod = false;
            for (let k = 0;k < grp.mods.length; k++)
              if (h.mods.indexOf(grp.mods[k]) >= 0) {
                anyMod = true;
                break;
              }
            if (!anyMod) {
              ok = false;
              break;
            }
          }
          if (h.classes && h.classes.indexOf(grp.name) < 0) {
            ok = false;
            break;
          }
        }
        if (ok)
          matched.push(h);
      }
      return matched;
    };
    const expandForEntry = (sel, groups, map) => {
      const perGroup = [];
      for (let g = 0;g < groups.length; g++) {
        const toks = map[groups[g].name];
        if (!toks || toks.length === 0)
          return null;
        const alts = [];
        for (let t = 0;t < toks.length; t++)
          alts.push(cssIdent(toks[t]));
        perGroup.push(alts);
      }
      let combos = [[]];
      for (let g = 0;g < perGroup.length; g++) {
        const alts = perGroup[g];
        const next = [];
        for (let c = 0;c < combos.length && next.length < MAX_COMBOS; c++) {
          for (let a = 0;a < alts.length && next.length < MAX_COMBOS; a++) {
            next.push(combos[c].concat([alts[a]]));
          }
        }
        combos = next;
      }
      const out = [];
      for (let c = 0;c < combos.length; c++) {
        const choice = combos[c];
        let built = "";
        let cursor = 0;
        for (let g = 0;g < groups.length; g++) {
          const grp = groups[g];
          built += sel.slice(cursor, grp.index) + choice[g];
          cursor = grp.index + grp.len;
        }
        built += sel.slice(cursor);
        if (out.indexOf(built) < 0)
          out.push(built);
      }
      return out;
    };
    const resolveSelector = (sel, marker) => {
      const groups = parseGroups(sel);
      if (groups.length === 0)
        return [sel];
      const entries = entriesFor(sel, groups, marker);
      if (entries.length !== 1)
        return null;
      const map = resolveEntry(entries[0]);
      if (!map)
        return null;
      const expanded = expandForEntry(sel, groups, map);
      return expanded && expanded.length > 0 ? expanded : null;
    };
    const resolveCombined = (sel, marker) => {
      const list = resolveSelector(sel, marker);
      return list && list.length > 0 ? list.join(", ") : null;
    };
    const normSel = (s) => s.replace(/\.\\(3[0-9])[ \t\n]?([A-Za-z0-9_-]*)/g, (_m, hex, rest) => '[class~="' + String.fromCodePoint(parseInt(hex, 16)) + rest + '"]').replace(/'/g, '"').replace(/\s+/g, " ").trim();
    const matchesScope = (compiledSel, rawScope, marker) => {
      const verified = resolveSelector(rawScope, marker);
      if (!verified || verified.length === 0)
        return false;
      const normVerified = [];
      for (let i = 0;i < verified.length; i++)
        normVerified.push(normSel(verified[i]));
      const ns = normSel(compiledSel);
      if (normVerified.indexOf(ns) >= 0)
        return true;
      if (ns.indexOf(",") >= 0) {
        const branches = splitTopBranches(ns);
        for (let b = 0;b < branches.length; b++)
          if (normVerified.indexOf(normSel(branches[b])) >= 0)
            return true;
      }
      return false;
    };
    return { hasModuleGroup, resolveSelector, resolveCombined, matchesScope };
  }
  const modResolver = createCssModulePageResolver(doc, cssModuleHeads, extraSheets);
  const resolveVarElements = createCssVarPageResolver(doc, g, {
    maxPerRule: 200,
    maxMatched: Math.max(perMarker * 4, 64),
    modResolver,
    acceptOwner: inView ? (el) => {
      const raw = el.getBoundingClientRect();
      if (raw.width <= 0 || raw.height <= 0 || shutAbove(el))
        return false;
      const r = clipToAncestors(el, raw);
      return r.width > 0 && r.height > 0 && shownNow(el, r);
    } : undefined
  });
  const gather = () => {
    for (const m of markers) {
      try {
        if (m.charAt(0) === "^") {
          const want = m.slice(1);
          if (!want)
            continue;
          const heads = doc.querySelectorAll('h1,h2,h3,h4,h5,h6,[role="heading"]');
          let visibleHits = 0;
          let hiddenHits = 0;
          for (let i = 0;i < heads.length && visibleHits < perMarker; i++) {
            const el = heads[i];
            if (norm(el.textContent || "") !== want)
              continue;
            if (g.getComputedStyle) {
              let opaque = true;
              for (let a = el;a; a = a.parentElement) {
                const st = g.getComputedStyle(a);
                if (st && st.opacity !== undefined && st.opacity !== "" && Number(st.opacity) <= 0) {
                  opaque = false;
                  break;
                }
              }
              if (!opaque)
                continue;
            }
            const before = hits.length, beforeHidden = hidden.length;
            push(el, m, hiddenHits < perMarker);
            if (hits.length > before)
              visibleHits++;
            else if (hidden.length > beforeHidden)
              hiddenHits++;
          }
          continue;
        }
        if (m.charAt(0) === "~") {
          const want = m.slice(1);
          if (!want || !doc.body || norm(doc.body.textContent || "").indexOf(want) < 0)
            continue;
          const isNonText = (n) => {
            const t = n.tagName ? String(n.tagName).toUpperCase() : "";
            return t === "SCRIPT" || t === "STYLE" || t === "NOSCRIPT" || t === "TEMPLATE";
          };
          const stack = [{ el: doc.body, leaf: false }];
          let visibleHits = 0;
          let hiddenHits = 0;
          let visited = 0;
          while (stack.length > 0 && visibleHits < perMarker && visited < 2000) {
            const item = stack.pop();
            const el = item.el;
            visited++;
            if (isNonText(el))
              continue;
            if (item.leaf) {
              const before = hits.length, beforeHidden = hidden.length;
              push(el, m, hiddenHits < perMarker);
              if (hits.length > before)
                visibleHits++;
              else if (hidden.length > beforeHidden)
                hiddenHits++;
              continue;
            }
            const kids = Array.prototype.slice.call(el.children);
            const matching = [];
            for (let k = 0;k < kids.length; k++) {
              const kid = kids[k];
              if (!isNonText(kid) && norm(kid.textContent || "").indexOf(want) >= 0)
                matching.push(kid);
            }
            if (matching.length === 0) {
              if (kids.some((k) => isNonText(k) && norm(k.textContent || "").indexOf(want) >= 0)) {
                if (!el.childNodes)
                  continue;
                let direct = "";
                for (let k = 0;k < el.childNodes.length; k++) {
                  const cn = el.childNodes[k];
                  if (cn.nodeType === 3 || cn.nodeType === 1 && !isNonText(cn))
                    direct += " " + (cn.textContent || "");
                }
                if (norm(direct).indexOf(want) < 0)
                  continue;
              }
              const before = hits.length, beforeHidden = hidden.length;
              push(el, m, hiddenHits < perMarker);
              if (hits.length > before)
                visibleHits++;
              else if (hidden.length > beforeHidden)
                hiddenHits++;
            } else {
              if (el.childNodes) {
                let own = "";
                for (let k = 0;k < el.childNodes.length; k++) {
                  const cn = el.childNodes[k];
                  if (cn.nodeType === 3 || cn.nodeType === 1 && !isNonText(cn) && matching.indexOf(cn) < 0)
                    own += " " + (cn.textContent || "");
                }
                if (norm(own).indexOf(want) >= 0)
                  stack.push({ el, leaf: true });
              }
              for (let k = matching.length - 1;k >= 0; k--)
                stack.push({ el: matching[k], leaf: false });
            }
          }
          continue;
        }
        if (m.charAt(0) === "$") {
          const found = resolveVarElements(m);
          let visibleHits = 0, hiddenHits = 0;
          for (let i = 0;i < found.length && visibleHits < perMarker; i++) {
            const before = hits.length, beforeHidden = hidden.length;
            push(found[i], m, hiddenHits < perMarker);
            if (hits.length > before)
              visibleHits++;
            else if (hidden.length > beforeHidden)
              hiddenHits++;
          }
          continue;
        }
        const selector = m.charAt(0) === "&" ? m.slice(1) : m.charAt(0) === "=" ? m.slice(1).split(" ").map(function(c) {
          return "." + g.CSS.escape(c);
        }).join("") : m.charAt(0) === "." ? "." + g.CSS.escape(m.slice(1)) : "#" + g.CSS.escape(m.slice(1));
        const effectiveSel = m.charAt(0) === "&" && modResolver.hasModuleGroup(selector) ? modResolver.resolveCombined(selector, m) : selector;
        const found = effectiveSel ? doc.querySelectorAll(effectiveSel) : [];
        let visibleHits = 0;
        let hiddenHits = 0;
        for (let i = 0;i < found.length && visibleHits < perMarker && i < 2000; i++) {
          const before = hits.length, beforeHidden = hidden.length;
          push(found[i], m, hiddenHits < perMarker);
          if (hits.length > before)
            visibleHits++;
          else if (hidden.length > beforeHidden)
            hiddenHits++;
        }
      } catch {}
    }
  };
  gather();
  let revealed = 0;
  let shutTop;
  const revealTargets = hits.length === 0 ? hidden : !hits.some((h) => isBeyondClass(h.marker)) ? hidden.filter((h) => isBeyondClass(h.marker)) : [];
  if (reveal && revealTargets.length > 0) {
    for (const item of revealTargets) {
      for (let shut = shutAbove(item.el);shut && shut.setAttribute; shut = shutAbove(shut)) {
        const group = shut.getAttribute ? shut.getAttribute("name") : null;
        if (group) {
          const peers = doc.querySelectorAll('details[open][name="' + g.CSS.escape(group) + '"]');
          for (let i = 0;i < peers.length; i++)
            if (peers[i].setAttribute && peers[i].getAttribute?.("data-impeccable-revealed") == null)
              peers[i].setAttribute("data-impeccable-peer", "");
        }
        const top = shut.getBoundingClientRect().top + g.scrollY;
        shutTop = shutTop === undefined ? top : Math.min(shutTop, top);
        shut.setAttribute("open", "");
        shut.setAttribute("data-impeccable-revealed", "");
        revealed++;
      }
    }
    if (revealed > 0) {
      hits = [];
      hidden = [];
      gather();
    }
  }
  const finish = (region) => observe ? { region, found: markers.slice(0, 30).flatMap((m, i) => hits.some((h) => h.marker === m) ? [i] : []) } : region;
  if (hits.length === 0)
    return finish(null);
  hits.sort((a, b) => a.top - b.top);
  const screen = viewportHeight && viewportHeight > 0 ? viewportHeight : g.innerHeight;
  const gap = screen;
  const maxSpan = Math.floor(screen * 2.7);
  const groups = [];
  for (const h of hits) {
    const last = groups[groups.length - 1];
    if (last && h.top <= last.bottom + gap) {
      last.bottom = Math.max(last.bottom, h.bottom);
      last.hits.push(h);
      last.markers[h.marker] = true;
    } else {
      const fresh = {};
      fresh[h.marker] = true;
      groups.push({ top: h.top, bottom: h.bottom, hits: [h], markers: fresh });
    }
  }
  const bands = [];
  for (const grp of groups) {
    if (grp.bottom - grp.top <= maxSpan || grp.hits.length === 1) {
      bands.push({ top: grp.top, bottom: grp.bottom, markers: Object.keys(grp.markers), count: grp.hits.length });
      continue;
    }
    const byTop = [];
    for (const h of grp.hits) {
      if (h.bottom - h.top <= maxSpan)
        byTop.push(h);
      else
        bands.push({ top: h.top, bottom: h.bottom, markers: [h.marker], count: 1 });
    }
    if (byTop.length === 0)
      continue;
    const byBottom = byTop.slice().sort((a, b) => a.bottom - b.bottom);
    const counts = {};
    let unique = 0;
    let beyond = 0;
    let active = 0;
    let l = 0;
    let bestWin = null;
    for (let r = 0;r < byBottom.length; r++) {
      const end = byBottom[r].bottom;
      const startLimit = end - maxSpan;
      while (true) {
        const m = byBottom[r].marker;
        const prev = counts[m] || 0;
        if (prev === 0) {
          unique++;
          if (isBeyondClass(m))
            beyond++;
        }
        counts[m] = prev + 1;
        active++;
        if (r + 1 < byBottom.length && byBottom[r + 1].bottom === end)
          r++;
        else
          break;
      }
      while (l < byTop.length && byTop[l].top < startLimit) {
        const m = byTop[l].marker;
        const next = (counts[m] || 1) - 1;
        counts[m] = next;
        if (next === 0) {
          unique--;
          if (isBeyondClass(m))
            beyond--;
        }
        active--;
        l++;
      }
      const hasBeyond = beyond > 0 ? 1 : 0;
      if (!bestWin || hasBeyond > bestWin.hasBeyond || hasBeyond === bestWin.hasBeyond && (unique > bestWin.unique || unique === bestWin.unique && active > bestWin.active)) {
        bestWin = { startLimit, end, hasBeyond, unique, active };
      }
    }
    if (bestWin) {
      let winTop = 1 / 0;
      let winBottom = -1 / 0;
      const winMarkers = {};
      let winCount = 0;
      for (const h of byTop) {
        if (h.top >= bestWin.startLimit && h.bottom <= bestWin.end) {
          if (h.top < winTop)
            winTop = h.top;
          if (h.bottom > winBottom)
            winBottom = h.bottom;
          winMarkers[h.marker] = true;
          winCount++;
        }
      }
      bands.push({ top: winTop, bottom: winBottom, markers: Object.keys(winMarkers), count: winCount });
    } else {
      bands.push({ top: grp.top, bottom: grp.bottom, markers: Object.keys(grp.markers), count: grp.hits.length });
    }
  }
  const fits = (b) => b.bottom - b.top <= maxSpan ? 1 : 0;
  bands.sort((a, b) => {
    const aBeyond = a.markers.some(isBeyondClass) ? 1 : 0;
    const bBeyond = b.markers.some(isBeyondClass) ? 1 : 0;
    return bBeyond - aBeyond || b.markers.length - a.markers.length || fits(b) - fits(a) || a.top - b.top;
  });
  const best = bands[0];
  return finish({ top: Math.max(0, Math.round(best.top)), bottom: Math.round(best.bottom), markers: best.markers, ...revealed > 0 ? { revealed, ...shutTop !== undefined ? { shutTop: Math.max(0, Math.round(shutTop)) } : {} } : {} });
}

function restoreClosed() {
  const doc = globalThis.document;
  const opened = doc.querySelectorAll("[data-impeccable-revealed]");
  for (let i = 0;i < opened.length; i++) {
    opened[i].removeAttribute("open");
    opened[i].removeAttribute("data-impeccable-revealed");
  }
  const peers = doc.querySelectorAll("[data-impeccable-peer]");
  for (let i = 0;i < peers.length; i++) {
    peers[i].setAttribute("open", "");
    peers[i].removeAttribute("data-impeccable-peer");
  }
  return opened.length;
}

function pageLinks() {
  const doc = globalThis.document;
  return Array.from(doc.querySelectorAll("a[href]")).map((a) => typeof a.href === "string" ? a.href : "").filter(Boolean).slice(0, 2000);
}

function browserLanguage(tag) {
  try {
    const proto = Object.getPrototypeOf(globalThis.navigator);
    Object.defineProperty(proto, "language", { get: () => tag, configurable: true });
    Object.defineProperty(proto, "languages", { get: () => [tag], configurable: true });
  } catch {}
}

function documentLang() {
  return String(globalThis.document?.documentElement?.lang ?? "");
}

function themeReads() {
  const w = globalThis;
  const els = [w.document.documentElement, w.document.body].filter((e) => Boolean(e));
  const attr = els.flatMap((e) => ["data-theme", "data-color-scheme", "data-mode", "data-bs-theme"].map((n) => e.getAttribute(n) ?? "")).filter(Boolean).join(" ");
  const classes = els.map((e) => typeof e.className === "string" ? e.className : "").join(" ");
  const style = (el) => el && w.getComputedStyle ? w.getComputedStyle(el) : undefined;
  const scheme = style(w.document.documentElement)?.colorScheme ?? "";
  const painted = (c) => c && !/^(?:transparent|rgba\([^)]*,\s*0\))$/.test(c) ? c : "";
  const bg = painted(style(w.document.body)?.backgroundColor) || painted(style(w.document.documentElement)?.backgroundColor);
  const doc = globalThis.performance?.timeOrigin;
  return { attr, classes, scheme, bg, ...typeof doc === "number" ? { doc } : {} };
}

async function readCover(opts) {
  const scope = globalThis;
  const doc = scope.document;
  const style = scope.getComputedStyle;
  if (!doc || !doc.body || !style)
    return null;
  const vh = scope.innerHeight ?? 0;
  const vw = scope.innerWidth ?? 0;
  const frames = () => new Promise((done) => {
    const raf = scope.requestAnimationFrame ?? ((cb) => setTimeout(cb, 16));
    raf(() => raf(() => done()));
  });
  const name = (el) => {
    const classes = Array.from(el.classList).slice(0, 2).join(".");
    return `${el.tagName.toLowerCase()}${el.id ? `#${el.id}` : ""}${classes ? `.${classes}` : ""}`;
  };
  const barOf = (el) => {
    for (let e = el;e && e !== doc.body && e !== doc.documentElement; e = e.parentElement) {
      const p = style(e).position;
      if ((p === "fixed" || p === "sticky") && e.getBoundingClientRect().width >= vw * 0.5)
        return e;
    }
    return null;
  };
  const rootStyle = doc.documentElement.style;
  const smooth = rootStyle?.scrollBehavior ?? "";
  if (rootStyle)
    rootStyle.scrollBehavior = "auto";
  const settle = async (el) => {
    let last = Math.round(el.getBoundingClientRect().top);
    for (let i = 0;i < 20; i += 1) {
      await frames();
      const now = Math.round(el.getBoundingClientRect().top);
      if (now === last)
        return;
      last = now;
    }
  };
  const words = opts.words.map((w) => w.toLowerCase());
  const meets = (have) => words.filter((w) => have.some((h) => h === w || h.length >= 4 && w.length >= 4 && (h.startsWith(w.slice(0, 5)) || w.startsWith(h.slice(0, 5))))).length;
  const candidates = [];
  const all = Array.from(doc.querySelectorAll("body *")).slice(0, 4000);
  for (const el of all) {
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0)
      continue;
    const s = style(el);
    if (s.visibility === "hidden" || s.display === "none")
      continue;
    if (barOf(el))
      continue;
    const text = (el.textContent ?? "").replace(/\s+/g, " ").trim();
    const own = text.length <= 40 ? text : "";
    const named = `${el.id ?? ""} ${Array.from(el.classList).join(" ")} ${el.getAttribute("aria-label") ?? ""} ${own}`.toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);
    const hits = meets(named);
    if (hits > 0)
      candidates.push({ el, hits, ...own ? { label: own } : {} });
  }
  candidates.sort((a, b) => b.hits - a.hits);
  const inPanel = (el) => {
    for (let e = el.parentElement;e && e !== doc.body && e !== doc.documentElement; e = e.parentElement) {
      const o = style(e).overflowY ?? "visible";
      const box = e;
      if ((o === "auto" || o === "scroll") && (box.scrollHeight ?? 0) > (box.clientHeight ?? 0) + 1)
        return true;
    }
    return false;
  };
  const measurable = candidates.filter((c) => !inPanel(c.el));
  const targets = measurable.slice(0, opts.max);
  const best = candidates[0]?.hits ?? 0;
  const complete = candidates.filter((c) => c.hits === best).every((c) => targets.includes(c));
  const covered = [];
  for (const t of targets) {
    for (const edge of ["bottom", "top"]) {
      const r0 = t.el.getBoundingClientRect();
      const at = (edge === "top" ? r0.top + 3 : r0.bottom - 3) + (scope.scrollY ?? 0);
      scope.scrollTo?.(0, Math.max(0, at - vh / 2));
      await settle(t.el);
      const r = t.el.getBoundingClientRect();
      const y = edge === "top" ? r.top + 3 : r.bottom - 3;
      if (y < 0 || y > vh)
        continue;
      const left = Math.max(1, r.left + 6);
      const right = Math.min(vw - 1, r.right - 6);
      if (right < left)
        continue;
      let hit;
      for (const x of [left, (left + right) / 2, right]) {
        const top = doc.elementFromPoint(x, y);
        if (!top || t.el.contains(top) || top.contains(t.el))
          continue;
        const bar = barOf(top);
        if (bar && !bar.contains(t.el)) {
          hit = { bar, br: bar.getBoundingClientRect() };
          break;
        }
      }
      if (!hit)
        continue;
      const px = Math.round(edge === "bottom" ? Math.min(r.height, r.bottom - hit.br.top) : Math.min(r.height, hit.br.bottom - r.top));
      covered.push({ target: name(t.el), ...t.label ? { label: t.label } : {}, by: name(hit.bar), edge, px: Math.max(1, px) });
      break;
    }
  }
  scope.scrollTo?.(0, 0);
  if (rootStyle)
    rootStyle.scrollBehavior = smooth;
  return { matched: targets.length, covered, ...complete ? {} : { partial: true }, viewport: { width: vw, height: vh }, ...scope.location ? { page: scope.location.pathname } : {} };
}

function readLanding() {
  const doc = globalThis.document;
  const meta = doc.querySelector('meta[http-equiv="refresh" i]');
  let target = null;
  const content = meta ? meta.getAttribute("content") || "" : "";
  const m = /url\s*=\s*['"]?([^'";]+)/i.exec(content);
  if (m && m[1])
    target = m[1].trim();
  const body = doc.body;
  const text = body ? (body.innerText || body.textContent || "").trim() : "";
  const inputs = Array.prototype.slice.call(doc.getElementsByTagName("input"));
  return {
    title: doc.title || "",
    text: text.length,
    metaRefresh: target,
    head: text.slice(0, 160),
    password: inputs.some((input) => (input.getAttribute("type") || "").toLowerCase() === "password" && (typeof input.getClientRects !== "function" || input.getClientRects().length > 0)),
    netlifyMark: doc.querySelector('a[href^="https://www.netlify.com"], a[href^="https://netlify.com"]') !== null
  };
}

function relativeStylesMissedInPage() {
  const g = globalThis;
  const links = Array.prototype.slice.call(g.document.querySelectorAll('link[rel~="stylesheet"][href]'));
  return links.some((l) => {
    if (/^(?:[a-z][a-z\d+.-]*:|[/?#])/i.test(l.getAttribute("href") ?? "/"))
      return false;
    return g.performance.getEntriesByName(l.href).reduce((last, e) => e.responseStatus ?? last, 0) >= 400;
  });
}

function installSystemFace(base64, families, descriptors, key) {
  const scope = globalThis;
  const doc = scope.document;
  const fonts = doc?.fonts;
  if (!doc || !fonts || typeof scope.FontFace !== "function" || typeof scope.atob !== "function")
    return;
  const name = (family) => String(family).replace(/^["']|["']$/g, "").trim().toLowerCase();
  let watch;
  const yieldToPage = () => {
    const ours = scope[key] ?? [];
    const theirs = new Set;
    fonts.forEach((face) => {
      if (ours.indexOf(face) === -1)
        theirs.add(name(face.family));
    });
    const kept = ours.filter((face) => {
      if (!theirs.has(name(face.family)))
        return true;
      fonts.delete(face);
      return false;
    });
    scope[key] = kept;
    if (kept.length === 0)
      watch?.disconnect();
  };
  if (!Array.isArray(scope[key])) {
    const text = scope.atob(base64);
    const bytes = new Uint8Array(text.length);
    for (let i = 0;i < text.length; i++)
      bytes[i] = text.charCodeAt(i);
    const added = [];
    for (const family of families) {
      try {
        const face = new scope.FontFace(family, bytes.buffer, descriptors);
        fonts.add(face);
        added.push(face);
      } catch {}
    }
    scope[key] = added;
    doc.addEventListener?.("DOMContentLoaded", yieldToPage, { once: true });
    scope.addEventListener?.("load", yieldToPage, { once: true });
    if (typeof scope.MutationObserver === "function") {
      const observer = new scope.MutationObserver((records) => {
        for (const record of records) {
          for (let i = 0;i < record.addedNodes.length; i++) {
            const node = record.addedNodes[i];
            if (node.nodeName === "LINK")
              node.addEventListener?.("load", yieldToPage, { once: true });
            else if (node.nodeName === "STYLE")
              scope.setTimeout?.(yieldToPage, 0);
          }
        }
      });
      observer.observe(doc, { childList: true, subtree: true });
      watch = observer;
    }
    const later = () => {
      scope.setTimeout?.(yieldToPage, 0);
    };
    const add = fonts.add;
    fonts.add = function(face) {
      const result = add.call(this, face);
      later();
      return result;
    };
    const sheet = scope.CSSStyleSheet?.prototype;
    for (const method of ["insertRule", "replace", "replaceSync"]) {
      const original = sheet?.[method];
      if (typeof original !== "function")
        continue;
      sheet[method] = function(text, ...rest) {
        const result = original.call(this, text, ...rest);
        if (/@font-face/i.test(String(text))) {
          if (result && typeof result.then === "function")
            result.then(later, () => {});
          else
            later();
        }
        return result;
      };
    }
  }
  yieldToPage();
}

function readConsentState() {
  const g = globalThis;
  const s = g.__impeccableConsent;
  if (!s || typeof s !== "object")
    return null;
  return { ...s, age: typeof s.since === "number" && g.performance ? g.performance.now() - s.since : 0 };
}

function consentSeen() {
  return globalThis.__impeccableConsentSeen === true;
}

function markConsentSeen() {
  globalThis.__impeccableConsentSeen = true;
}

function collectA11ySample(probeFocus = true) {
  const scope = globalThis;
  const doc = scope.document;
  const attr = (node, name) => {
    try {
      const getAttribute = node.getAttribute;
      const value = typeof getAttribute === "function" ? getAttribute.call(node, name) : null;
      return typeof value === "string" ? value : "";
    } catch {
      return "";
    }
  };
  const hasAttr = (node, name) => {
    try {
      const hasAttribute = node.hasAttribute;
      return typeof hasAttribute === "function" ? hasAttribute.call(node, name) === true : false;
    } catch {
      return false;
    }
  };
  const text = (node) => {
    if (!node)
      return "";
    const content = typeof node.textContent === "string" ? node.textContent : "";
    return content.replace(/\s+/g, " ").trim().slice(0, 200);
  };
  const label = (node) => {
    const tag = typeof node.tagName === "string" ? node.tagName.toLowerCase() : "element";
    const id = attr(node, "id");
    if (id)
      return `${tag}#${id}`;
    const className = attr(node, "class").trim();
    if (className)
      return `${tag}.${className.split(/\s+/)[0]}`;
    const own = text(node);
    return own ? `${tag} "${own.slice(0, 30)}"` : tag;
  };
  const labelledBy = (node) => {
    const ids = attr(node, "aria-labelledby").trim();
    if (!ids)
      return "";
    let out = "";
    for (const id of ids.split(/\s+/)) {
      try {
        out += ` ${text(doc.getElementById(id))}`;
      } catch {}
    }
    return out.trim();
  };
  const lang = doc.documentElement && typeof doc.documentElement.lang === "string" ? doc.documentElement.lang : "";
  let mainLandmarks = 0;
  try {
    mainLandmarks = doc.querySelectorAll('main, [role="main"]').length;
  } catch {
    mainLandmarks = 0;
  }
  let headingCount = 0;
  try {
    headingCount = doc.querySelectorAll("h1, h2, h3, h4, h5, h6").length;
  } catch {
    headingCount = 0;
  }
  const bodyText = doc.body ? typeof doc.body.innerText === "string" ? doc.body.innerText : typeof doc.body.textContent === "string" ? doc.body.textContent : "" : "";
  const textLength = bodyText.replace(/\s+/g, " ").trim().length;
  const images = [];
  const totals = { images: 0, controls: 0, fields: 0 };
  try {
    const nodes = doc.querySelectorAll("img");
    totals.images = nodes.length;
    for (let i = 0;i < nodes.length && images.length < 200; i++) {
      const node = nodes[i];
      const rect = node.getBoundingClientRect.call(node);
      images.push({
        selector: label(node),
        hasAlt: hasAttr(node, "alt"),
        altText: attr(node, "alt"),
        ariaHidden: attr(node, "aria-hidden") === "true",
        role: attr(node, "role").toLowerCase(),
        width: rect.width,
        height: rect.height
      });
    }
  } catch {}
  const controls = [];
  try {
    const nodes = doc.querySelectorAll('button, a[href], [role="button"], [role="link"], input[type="button"], input[type="submit"]');
    totals.controls = nodes.length;
    for (let i = 0;i < nodes.length && controls.length < 250; i++) {
      const node = nodes[i];
      const tag = typeof node.tagName === "string" ? node.tagName.toLowerCase() : "element";
      let innerImageAlt = "";
      try {
        const inner = node.querySelectorAll.call(node, "img[alt], svg title");
        for (let j = 0;j < inner.length; j++) {
          innerImageAlt += ` ${attr(inner[j], "alt")} ${text(inner[j])}`;
        }
      } catch {}
      const value = tag === "input" ? attr(node, "value") : "";
      controls.push({
        selector: label(node),
        tag,
        role: attr(node, "role").toLowerCase(),
        text: `${text(node)} ${value}`.trim(),
        ariaLabel: attr(node, "aria-label"),
        labelledByText: labelledBy(node),
        title: attr(node, "title"),
        innerImageAlt: innerImageAlt.trim(),
        ariaHidden: attr(node, "aria-hidden") === "true",
        disabled: hasAttr(node, "disabled") || attr(node, "aria-disabled") === "true"
      });
    }
  } catch {}
  const fields = [];
  try {
    const nodes = doc.querySelectorAll("input, select, textarea");
    totals.fields = nodes.length;
    for (let i = 0;i < nodes.length && fields.length < 200; i++) {
      const node = nodes[i];
      const tag = typeof node.tagName === "string" ? node.tagName.toLowerCase() : "input";
      const type = tag === "input" ? (attr(node, "type") || "text").toLowerCase() : tag;
      let hasLabelElement = false;
      try {
        const id = attr(node, "id");
        if (id) {
          const labels = doc.querySelectorAll("label[for]");
          for (let j = 0;j < labels.length; j++) {
            if (attr(labels[j], "for") === id) {
              hasLabelElement = true;
              break;
            }
          }
        }
        if (!hasLabelElement) {
          const closest = node.closest;
          if (typeof closest === "function" && closest.call(node, "label"))
            hasLabelElement = true;
        }
      } catch {
        hasLabelElement = false;
      }
      fields.push({
        selector: label(node),
        type,
        hasLabelElement,
        ariaLabel: attr(node, "aria-label"),
        labelledByText: labelledBy(node),
        title: attr(node, "title"),
        placeholder: attr(node, "placeholder"),
        ariaHidden: attr(node, "aria-hidden") === "true"
      });
    }
  } catch {}
  const focus = [];
  if (!probeFocus)
    return { lang, mainLandmarks, textLength, headingCount, images, controls, fields, focus, totals };
  const restoredSelectors = [];
  const focusSelector = (selector) => {
    let out = "";
    let quote = "";
    let attribute = false;
    for (let i = 0;i < selector.length; i++) {
      const ch = selector[i];
      if (ch === "\\") {
        out += ch + (selector[++i] ?? "");
        continue;
      }
      if (quote) {
        if (ch === quote)
          quote = "";
      } else if (ch === '"' || ch === "'")
        quote = ch;
      else if (ch === "[")
        attribute = true;
      else if (ch === "]")
        attribute = false;
      else if (!attribute && /^:focus-visible(?![-\w])/i.test(selector.slice(i))) {
        out += ":focus";
        i += ":focus-visible".length - 1;
        continue;
      }
      out += ch;
    }
    return out;
  };
  const prepareFocusRules = (parent) => {
    let rules;
    try {
      rules = parent.cssRules;
    } catch {
      return;
    }
    for (let i = 0;rules && i < rules.length; i++) {
      const rule = rules[i];
      try {
        if (rule.selectorText) {
          const selector = rule.selectorText;
          const replacement = focusSelector(selector);
          if (replacement !== selector) {
            rule.selectorText = replacement;
            restoredSelectors.push({ rule, selector, replacement: rule.selectorText });
          }
        }
        prepareFocusRules(rule);
        if (rule.styleSheet)
          prepareFocusRules(rule.styleSheet);
      } catch {}
    }
  };
  const scrollX = typeof scope.scrollX === "number" ? scope.scrollX : 0;
  const scrollY = typeof scope.scrollY === "number" ? scope.scrollY : 0;
  try {
    const sheets = doc.styleSheets;
    for (let i = 0;sheets && i < sheets.length; i++)
      prepareFocusRules(sheets[i]);
    try {
      doc.activeElement?.blur?.();
    } catch {}
    const nodes = doc.querySelectorAll("a[href], button, input, select, textarea, [tabindex]");
    const read = (node) => {
      const style = scope.getComputedStyle ? scope.getComputedStyle(node) : {};
      return {
        outlineWidth: style.outlineWidth ?? "",
        outlineStyle: style.outlineStyle ?? "",
        outlineColor: style.outlineColor ?? "",
        boxShadow: style.boxShadow ?? "",
        border: `${style.borderTopWidth ?? ""} ${style.borderTopColor ?? ""} ${style.borderBottomWidth ?? ""}`,
        background: style.backgroundColor ?? "",
        color: style.color ?? "",
        textDecoration: style.textDecorationLine ?? ""
      };
    };
    let probed = 0;
    for (let i = 0;i < nodes.length && probed < 16; i++) {
      const node = nodes[i];
      const rect = node.getBoundingClientRect.call(node);
      if (!(rect.width > 0) || !(rect.height > 0))
        continue;
      if (hasAttr(node, "disabled"))
        continue;
      const before = read(node);
      const focusFn = node.focus;
      if (typeof focusFn !== "function")
        continue;
      focusFn.call(node, { preventScroll: true });
      const after = read(node);
      probed += 1;
      let changedOtherwise = false;
      for (const key of ["boxShadow", "border", "background", "color", "textDecoration"]) {
        if (before[key] !== after[key])
          changedOtherwise = true;
      }
      focus.push({
        selector: label(node),
        outlineWidth: parseFloat(after.outlineWidth ?? "") || 0,
        outlineStyle: after.outlineStyle ?? "",
        changedOtherwise
      });
    }
  } catch {} finally {
    for (const { rule, selector, replacement } of restoredSelectors.reverse()) {
      try {
        if (rule.selectorText === replacement)
          rule.selectorText = selector;
      } catch {}
    }
    try {
      const active = doc.activeElement;
      if (active && typeof active.blur === "function")
        active.blur();
      if (typeof scope.scrollTo === "function")
        scope.scrollTo(scrollX, scrollY);
    } catch {}
  }
  return { lang, mainLandmarks, textLength, headingCount, images, controls, fields, focus, totals };
}

function documentTitle() {
  return globalThis.document.title;
}

function letGoOfFocus() {
  globalThis.document.activeElement?.blur?.();
}

function secretFocus() {
  let el = globalThis.document.activeElement ?? null;
  for (;; ) {
    if (el?.shadowRoot?.activeElement) {
      el = el.shadowRoot.activeElement;
      continue;
    }
    if (el && (el.tagName === "IFRAME" || el.tagName === "FRAME")) {
      let inner = null;
      try {
        inner = el.contentDocument ?? null;
      } catch {
        inner = null;
      }
      if (!inner)
        return "frame";
      el = inner.activeElement ?? null;
      continue;
    }
    break;
  }
  if (!el)
    return null;
  const tokens = String(el.getAttribute?.("autocomplete") ?? "").toLowerCase().split(/\s+/);
  if (el.tagName === "INPUT" && String(el.type).toLowerCase() === "password" || el.getAttribute?.("data-impeccable-secret-field") != null || tokens.some((t) => t === "current-password" || t === "new-password"))
    return "password";
  if (tokens.some((t) => t.startsWith("cc-")))
    return "card";
  if (tokens.includes("one-time-code"))
    return "code";
  return null;
}

function viewSize() {
  const w = globalThis;
  return { width: Math.round(w.innerWidth), height: Math.round(w.innerHeight) };
}

function agentSight() {
  const w = globalThis;
  const { innerWidth: W, innerHeight: H } = w, MAX = 150;
  const CONTROL = 'a[href], button, input:not([type=hidden]), select, textarea, summary, [role=button], [role=link], [role=checkbox], [role=radio], [role=switch], [role=tab], [role=menuitem], [role=menuitemcheckbox], [role=menuitemradio], [role=treeitem], [role=option], [role=textbox], [role=combobox], [role=slider], [role=searchbox], [role=spinbutton], [role=listbox], [contenteditable=""], [contenteditable=true], [contenteditable=plaintext-only]';
  const FIELD = 'input, textarea, select, option, [contenteditable=""], [contenteditable=true], [contenteditable=plaintext-only], [role=textbox], [role=searchbox], [role=combobox], [role=spinbutton], [role=slider], [role=listbox], script, style';
  const clean = (s) => s.replace(/\s+/g, " ").trim().slice(0, 80);
  const words = (n) => {
    if (!n)
      return "";
    if (n.nodeType === 3)
      return n.textContent ?? "";
    if (n.nodeType !== 1 || n.matches?.(FIELD) || n.isContentEditable)
      return "";
    let out = "";
    for (const c of Array.from(n.childNodes)) {
      out += ` ${words(c)}`;
      if (out.length > 200)
        break;
    }
    return out;
  };
  const byIds = (el) => clean((el.getAttribute("aria-labelledby") ?? "").split(/\s+/).map((id) => id ? words(w.document.getElementById(id)) : "").join(" "));
  const roleOf = (el, tag) => {
    const own = el.getAttribute("role");
    if (own)
      return own.split(/\s+/)[0];
    if (tag === "a")
      return "link";
    if (tag === "button" || tag === "summary")
      return "button";
    if (tag === "select")
      return "combobox";
    if (tag === "textarea")
      return "textbox";
    if (tag === "img" || tag === "svg")
      return "img";
    if (/^h[1-6]$/.test(tag))
      return "heading";
    if (tag === "input") {
      const t = String(el.type);
      return t === "checkbox" || t === "radio" ? t : t === "range" ? "slider" : t === "number" ? "spinbutton" : t === "search" ? "searchbox" : /^(?:submit|button|reset|image)$/.test(t) ? "button" : "textbox";
    }
    return el.isContentEditable ? "textbox" : "StaticText";
  };
  const nameOf = (el, tag, role) => {
    const named = byIds(el) || clean(el.getAttribute("aria-label") ?? "");
    if (named)
      return named;
    if (role === "img")
      return clean(el.getAttribute("alt") ?? words(el.querySelector("title")));
    if (tag === "input" && /^(?:submit|button|reset)$/.test(String(el.type)))
      return clean(el.value ?? "");
    if (tag === "input" && el.type === "image")
      return clean(el.getAttribute("alt") ?? "");
    if (el.matches(FIELD) || el.isContentEditable || /^(?:textbox|searchbox|combobox|spinbutton|slider|listbox)$/.test(role))
      return clean(Array.from(el.labels ?? []).map((l) => words(l)).join(" ") || el.getAttribute("title") || el.getAttribute("placeholder") || "");
    return clean(words(el)) || clean(el.querySelector("img[alt]")?.getAttribute("alt") ?? "") || clean(el.getAttribute("title") ?? "");
  };
  const clips = new Map;
  const clipOf = (el) => {
    if (!el)
      return { left: 0, top: 0, right: W, bottom: H };
    let c = clips.get(el);
    if (!c) {
      const cs = w.getComputedStyle(el), up = cs.position === "fixed" ? clipOf(null) : clipOf(el.parentElement);
      const r = cs.overflowX !== "visible" || cs.overflowY !== "visible" ? el.getBoundingClientRect() : null;
      c = r ? { left: Math.max(up.left, r.left), top: Math.max(up.top, r.top), right: Math.min(up.right, r.right), bottom: Math.min(up.bottom, r.bottom) } : up;
      clips.set(el, c);
    }
    return c;
  };
  const faded = new Map;
  const gone = (el) => {
    if (!el)
      return false;
    let v = faded.get(el);
    if (v === undefined) {
      v = Number(w.getComputedStyle(el).opacity) === 0 || gone(el.parentElement);
      faded.set(el, v);
    }
    return v;
  };
  const hidden = (el, native) => w.getComputedStyle(el).visibility === "hidden" || (native ? gone(el.parentElement) : gone(el));
  const first = [], text = [];
  const taken = [];
  const all = w.document.body ? Array.from(w.document.body.querySelectorAll("*")) : [];
  for (const [at, el] of all.entries()) {
    if (first.length >= MAX)
      break;
    const tag = el.tagName.toLowerCase();
    const picture = tag === "img" || el.getAttribute("role") === "img";
    if (/^(?:script|style|noscript|template|option|br|iframe)$/.test(tag) || tag === "svg" && !picture || tag !== "svg" && el.closest("svg"))
      continue;
    const b = el.getBoundingClientRect();
    if (b.width < 2 || b.height < 2 || b.right <= 0 || b.bottom <= 0 || b.left >= W || b.top >= H || taken.some((t) => t.contains(el)))
      continue;
    const c = clipOf(el);
    if (Math.min(b.right, c.right) - Math.max(b.left, c.left) < 2 || Math.min(b.bottom, c.bottom) - Math.max(b.top, c.top) < 2)
      continue;
    const control = el.matches(CONTROL);
    const heading = /^h[1-6]$/.test(tag) || el.getAttribute("role") === "heading";
    const own = Array.from(el.childNodes).some((n) => n.nodeType === 3 && /\S/.test(n.textContent ?? ""));
    const cs = w.getComputedStyle(el);
    let looks = false;
    if (!control && !heading && !picture) {
      const pointer = cs.cursor === "pointer" && (!el.parentElement || w.getComputedStyle(el.parentElement).cursor !== "pointer");
      looks = (pointer || el.hasAttribute("onclick")) && !el.closest(`${CONTROL}, label, [tabindex]`);
      if (!looks && !own)
        continue;
    }
    if (picture && el.getAttribute("alt") === "" && !el.getAttribute("aria-label") || el.closest('[aria-hidden="true"]') || hidden(el, /^(?:input|select|textarea)$/.test(tag)))
      continue;
    const role = looks ? "generic" : roleOf(el, tag);
    const name = control || heading || picture || looks ? nameOf(el, tag, role) : "";
    const v = cs.borderTopLeftRadius, n = parseFloat(v) || 0;
    const r = Math.round(v.endsWith("%") ? Math.min(b.width, b.height) * n / 100 : n);
    const item = { box: { x: Math.round(b.left), y: Math.round(b.top), width: Math.round(b.width), height: Math.round(b.height) }, role, ...name ? { name } : {}, r, ...looks ? { cantPress: true } : {} };
    (control || heading || picture || looks ? first : text).push([at, item]);
    if (control && !/^(?:listbox|tree|treeitem|menu)$/.test(role) || picture)
      taken.push(el);
  }
  const kept = [...first, ...text.slice(0, Math.max(0, MAX - first.length))].sort((a, b) => a[0] - b[0]);
  return { items: kept.map(([, item]) => item), view: { width: Math.round(W), height: Math.round(H) } };
}

function armPress(aimed, at, controls) {
  const w = globalThis;
  const opaque = (e) => /^(?:iframe|frame|object|embed|canvas)$/i.test(e.tagName) || e.tagName.includes("-") || !!e.shadowRoot;
  const pointer = (e) => !!e && w.getComputedStyle?.(e)?.cursor === "pointer";
  const control = (p) => {
    for (let e = w.document.elementFromPoint(p.x, p.y);e; e = e.parentElement) {
      if (opaque(e))
        return;
      if (e.closest(controls) === e || typeof e.onclick === "function" || pointer(e) && !pointer(e.parentElement))
        return e;
    }
    return null;
  };
  const there = control(at), meant = control(aimed);
  if (!meant || there === undefined)
    return null;
  const press = { hit: false };
  w.__impeccablePress = press;
  w.addEventListener("click", (e) => {
    press.hit = Boolean(there && there.contains(e.target));
  }, { capture: true, once: true });
  const name = there ? (there.getAttribute("aria-label") || there.innerText || there.textContent || "").replace(/\s+/g, " ").trim().slice(0, 80) || null : null;
  const href = there?.closest("a[href]")?.getAttribute("href");
  return { same: there === meant, name, ...there ? { tag: there.tagName.toLowerCase() } : {}, ...href != null ? { href } : {}, ...there && there.closest(controls) !== there ? { informal: true } : {} };
}

function readPress() {
  return globalThis.__impeccablePress ?? null;
}

function skimView(mode, target) {
  const w = globalThis;
  const d = w.document;
  const HOST = "__impeccable-skim";
  d.getElementById(HOST)?.remove?.();
  if (mode === "off")
    return null;
  const read = w.__impeccableRead ??= new WeakSet;
  const CRISP = "a,button,h1,h2,h3,h4,h5,h6,[role=heading],[role=button],[role=link],strong,b,label,summary,legend,caption,th";
  const typed = ["checkbox", "radio", "button", "submit", "hidden", "file", "range", "color", "image", "reset", "date", "datetime-local", "month", "time", "week"].map((t) => `[type="${t}" i]`).join(", ");
  const named = ["name", "id", "placeholder", "aria-label"].flatMap((a) => ["passw", "pwd"].map((x) => `[${a}*="${x}" i]`)).join(", ");
  const SKIP = `input, textarea, select, option, [contenteditable=""], [contenteditable=true], [contenteditable=plaintext-only], [role=textbox], [role=searchbox], [role=combobox], [role=spinbutton], [role=slider], [role=listbox], input[type="password" i], [data-impeccable-secret-field], [data-impeccable-secret-maybe], input:not(${typed}):is(${named}), [autocomplete*="password" i], [autocomplete*="one-time-code" i], [autocomplete*="cc-" i]`;
  const styles = new Map;
  const style = (el) => {
    let s = styles.get(el);
    if (!s)
      styles.set(el, s = w.getComputedStyle(el));
    return s;
  };
  const blockOf = (el) => {
    for (let e = el;e; e = e.parentElement)
      if (!/^(inline|contents)/.test(style(e).display))
        return e;
    return null;
  };
  const blocks = new Map;
  const runs = [];
  const range = d.createRange();
  const walker = d.createTreeWalker(d.body, 4);
  for (let n = walker.nextNode();n; n = walker.nextNode()) {
    const parent = n.parentElement;
    if (!parent || !/\S/.test(n.data) || /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE)$/.test(parent.tagName) || parent.closest(`#${HOST}`) || parent.isContentEditable || parent.closest(SKIP) || style(parent).visibility === "hidden")
      continue;
    const block = blockOf(parent);
    if (!block)
      continue;
    if (mode === "read")
      runs.push([parent, n.data, block]);
    const crispHere = Boolean(parent.closest(CRISP)) || Number(style(parent).fontWeight) >= 600;
    const size = parseFloat(style(parent).fontSize) || 16;
    const words = blocks.get(block) ?? [];
    for (const m of n.data.matchAll(/\S+/g)) {
      range.setStart(n, m.index);
      range.setEnd(n, m.index + m[0].length);
      const r = range.getClientRects()[0];
      if (!r || r.width === 0)
        continue;
      const rect = { top: r.top, bottom: r.bottom, left: r.left, right: r.right, width: r.width, height: r.height };
      words.push({ text: m[0], rect, crisp: crispHere || /\d/.test(m[0]), size });
    }
    blocks.set(block, words);
  }
  if (mode === "read") {
    const want = (target ?? "").toLowerCase().match(/[\p{L}\d£$\u20AC.,%]{3,}/gu) ?? [];
    if (!want.length)
      return null;
    const texts = new Map;
    for (const [at, data, block] of runs) {
      for (let e = at;e; e = e.parentElement) {
        if (!blocks.has(e))
          continue;
        const t = texts.get(e);
        if (!t)
          texts.set(e, { text: data, last: block });
        else {
          t.text += (t.last === block ? "" : " ") + data;
          t.last = block;
        }
      }
    }
    const textOf = (el) => texts.get(el)?.text ?? "";
    let best = null;
    const list = [...blocks.keys()];
    for (const [i, el] of list.entries()) {
      const text = textOf(el).toLowerCase();
      const score = want.filter((t) => text.includes(t)).length / want.length;
      const under = el.closest("h1,h2,h3,h4,h5,h6,[role=heading]") ? list.slice(i + 1).find((b) => !b.closest("h1,h2,h3,h4,h5,h6,[role=heading]")) : el;
      const r = el.getBoundingClientRect(), seen = r.bottom > 0 && r.top < w.innerHeight;
      if (under && score >= 0.5 && (!best || score > best.score || score === best.score && seen && !best.seen))
        best = { el: under, score, seen };
    }
    if (!best)
      return null;
    read.add(best.el);
    const r = best.el.getBoundingClientRect();
    if (r.top < 0 || r.bottom > w.innerHeight)
      best.el.scrollIntoView({ block: r.height > w.innerHeight ? "start" : "center", behavior: "instant" });
    return textOf(best.el).replace(/\s+/g, " ").trim().slice(0, 80);
  }
  const kept = [], hidden = [], boxes = [];
  let keptWords = 0, hiddenWords = 0;
  for (const [block, words] of blocks) {
    let readHere = false;
    for (let e = block;e && !readHere; e = e.parentElement)
      readHere = read.has(e);
    const inView = words.filter((x) => x.rect.bottom > 0 && x.rect.top < w.innerHeight && x.rect.right > 0 && x.rect.left < w.innerWidth);
    if (!inView.length)
      continue;
    const first = Math.min(...words.map((x) => x.rect.top)), line = Math.min(...words.map((x) => x.rect.height));
    const blurred = [];
    for (const x of inView) {
      if (readHere || x.crisp || x.rect.top < first + line / 2) {
        kept.push(x.text);
        keptWords += 1;
        continue;
      }
      blurred.push(x.text);
      hiddenWords += 1;
      const last = boxes[boxes.length - 1];
      if (last && Math.abs(last.rect.top - x.rect.top) < 2 && Math.max(x.rect.left - last.rect.right, last.rect.left - x.rect.right) < x.size) {
        const left = Math.min(last.rect.left, x.rect.left), right = Math.max(last.rect.right, x.rect.right);
        last.rect = { ...last.rect, left, right, width: right - left };
      } else
        boxes.push({ rect: { ...x.rect }, size: x.size });
    }
    if (blurred.length)
      hidden.push(blurred.join(" "));
  }
  if (mode === "on" && boxes.length) {
    const host = d.createElement("div");
    host.id = HOST;
    Object.assign(host.style, { position: "fixed", inset: "0", pointerEvents: "none", zIndex: "2147483647" });
    for (const { rect, size } of boxes) {
      const b = d.createElement("div");
      const pad = Math.round(size * 0.15);
      Object.assign(b.style, { position: "absolute", left: `${rect.left - pad}px`, top: `${rect.top - pad / 2}px`, width: `${rect.width + 2 * pad}px`, height: `${rect.height + pad}px`, backdropFilter: `blur(${Math.max(2, size * 0.2).toFixed(1)}px)` });
      host.appendChild(b);
    }
    d.documentElement.appendChild(host);
  }
  return { kept: kept.join(" "), hidden, keptWords, hiddenWords };
}

function readPageInView(cap, budgetMs) {
  if (typeof cap !== "number" || typeof budgetMs !== "number")
    return null;
  const win = globalThis;
  const { document: doc, innerWidth: W, innerHeight: H } = win, began = win.performance.now();
  const late = () => win.performance.now() - began > budgetMs;
  const css = (el) => win.getComputedStyle(el);
  const inView = (r) => r.width > 0 && r.height > 0 && r.top < H && r.bottom > 0 && r.left < W && r.right > 0;
  const hiddenCache = new Map;
  const hidden = (el) => {
    const known = hiddenCache.get(el);
    if (known !== undefined)
      return known;
    const s = css(el);
    const h = s.display === "none" || Number(s.opacity) === 0 || (el.parentElement ? hidden(el.parentElement) : false);
    hiddenCache.set(el, h);
    return h;
  };
  const invisible = (el) => {
    const v = css(el).visibility;
    return v === "hidden" || v === "collapse" || hidden(el);
  };
  let complete = true;
  const SELECTOR = "a[href], button, input:not([type=hidden]), select, textarea, summary, [role=button], [role=link], [role=tab], [role=menuitem], [role=checkbox], [role=radio], [role=switch], [role=option]";
  const found = [];
  const all = Array.from(doc.querySelectorAll("*"));
  for (let i = 0;i < all.length; i++) {
    if (i % 200 === 199 && late())
      return null;
    const el = all[i];
    if ((el.shadowRoot || /^(IFRAME|FRAME|EMBED|OBJECT)$/.test(el.tagName)) && inView(el.getBoundingClientRect()))
      complete = false;
    const s = css(el), tab = el.getAttribute("tabindex");
    const custom = tab !== null && tab !== "-1" || s.cursor === "pointer" && (!el.parentElement || css(el.parentElement).cursor !== "pointer");
    if (!el.matches(SELECTOR) && !custom)
      continue;
    if (invisible(el))
      continue;
    if (el.tagName === "A" && s.display === "inline") {
      let p = el.parentElement, inText = false;
      while (p) {
        if (Array.from(p.childNodes).some((n) => n.nodeType === 3 && n.textContent?.trim())) {
          inText = true;
          break;
        }
        if (css(p).display !== "inline")
          break;
        p = p.parentElement;
      }
      if (inText)
        continue;
    }
    if (inView(el.getBoundingClientRect()))
      found.push(el);
  }
  const isControl = new Set(found);
  const inControl = (el) => {
    for (let e = el;e; e = e.parentElement)
      if (isControl.has(e))
        return true;
    return false;
  };
  const clean = (t) => (t ?? "").replace(/\s+/g, " ").trim();
  const nameOf = (el) => {
    const tag = el.tagName.toLowerCase(), type = (el.getAttribute("type") ?? "").toLowerCase();
    const labelled = (el.getAttribute("aria-labelledby") ?? "").split(/\s+/).filter(Boolean).map((id) => clean(doc.getElementById(id)?.textContent)).join(" ").trim();
    if (labelled)
      return labelled;
    const aria = clean(el.getAttribute("aria-label"));
    if (aria)
      return aria;
    let own = "";
    if (tag === "input" && !["submit", "button", "reset", "image"].includes(type) || tag === "select" || tag === "textarea") {
      const id = el.getAttribute("id");
      if (id) {
        for (const l of Array.from(doc.querySelectorAll("label[for]")))
          if (l.getAttribute("for") === id)
            own += ` ${clean(l.textContent)}`;
      }
      own = clean(`${own} ${clean(el.closest("label")?.textContent)}`);
    } else {
      const value = tag === "input" ? clean(el.getAttribute("value") ?? (type === "submit" ? "Submit" : type === "reset" ? "Reset" : "")) : "";
      own = clean(`${el.innerText ?? el.textContent ?? ""} ${value}`);
    }
    if (/[\p{L}\p{N}]/u.test(own))
      return own;
    const title = clean(el.getAttribute("title"));
    if (title)
      return title;
    let inner = tag === "input" && type === "image" ? el.getAttribute("alt") ?? "" : "";
    for (const i of Array.from(el.querySelectorAll("img[alt], svg title")))
      inner += ` ${i.getAttribute("alt") ?? ""} ${clean(i.textContent)}`;
    return clean(inner);
  };
  const STOP = ["click here", "here", "more", "read more", "learn more", "continue", "link", "button"];
  const norm = (t) => t.toLowerCase().replace(/[^\p{L}\p{N} ]+/gu, "").replace(/\s+/g, " ").trim();
  const shown = found.slice(0, cap);
  const names = found.map((el) => norm(nameOf(el)));
  const hrefs = found.map((el) => el.matches("a[href]") ? el.href ?? null : null);
  const rects = found.map((el) => el.getBoundingClientRect());
  if (late())
    return null;
  const controls = shown.map((el, i) => {
    const n = names[i], a = rects[i];
    let name = !n ? "none" : STOP.includes(n) ? "vague" : "ok";
    if (name === "ok" && hrefs[i] && found.some((_, j) => j !== i && hrefs[j] && hrefs[j] !== hrefs[i] && names[j] === n))
      name = "vague";
    let gap = null;
    for (let j = 0;j < found.length; j++) {
      if (j === i || found[j].contains(el) || el.contains(found[j]))
        continue;
      const b = rects[j];
      const d = Math.hypot(Math.max(0, b.left - a.right, a.left - b.right), Math.max(0, b.top - a.bottom, a.top - b.bottom));
      if (gap === null || d < gap)
        gap = d;
    }
    return { w: Math.round(a.width), h: Math.round(a.height), x: Math.round(a.left), y: Math.round(a.top), gap: gap === null ? null : Math.round(gap), name, keyboard: (el.tabIndex ?? -1) >= 0 && !el.disabled };
  });
  const parse = (v) => {
    const m = v.match(/[\d.]+/g);
    return !m || m.length < 3 ? null : [Number(m[0]), Number(m[1]), Number(m[2]), m.length > 3 ? Number(m[3]) : 1];
  };
  const over = (top, under) => [0, 1, 2].map((k) => top[k] * top[3] + under[k] * (1 - top[3]));
  const behind = (el) => {
    const layers = [];
    let opacity = 1;
    for (let e = el;e; e = e.parentElement) {
      const s = css(e);
      opacity *= Number(s.opacity);
      if (s.backgroundImage && s.backgroundImage !== "none")
        return { bg: null, opacity };
      const c = parse(s.backgroundColor);
      if (c && c[3] > 0) {
        layers.push(c);
        if (c[3] >= 1)
          break;
      }
    }
    let bg = [255, 255, 255];
    for (let k = layers.length - 1;k >= 0; k--)
      bg = over(layers[k], bg);
    return { bg, opacity };
  };
  const luminance = (c) => {
    const lin = (v) => {
      const x = Math.round(v) / 255;
      return x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4;
    };
    return 0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2]);
  };
  const groups = new Map;
  const sizes = new Set, colours = new Set, blocks = new Set;
  let words = 0, uncoveredWords = 0;
  const onTop = (el, rect) => {
    if (typeof doc.elementFromPoint !== "function")
      return false;
    const x = Math.min(W - 1, Math.max(0, rect.left + rect.width / 2)), y = Math.min(H - 1, Math.max(0, rect.top + rect.height / 2));
    const hit = doc.elementFromPoint(x, y);
    return hit !== null && (hit === el || el.contains(hit) || hit.contains(el));
  };
  const addText = (el, value, rect, shown = 1) => {
    const t = clean(value);
    if (!t || rect.width <= 1 || rect.height <= 1 || !inView(rect))
      return;
    const s = css(el), fg = parse(s.color);
    if (!fg || fg[3] === 0)
      return;
    const px = Math.round(parseFloat(s.fontSize) * 2) / 2;
    const { bg, opacity } = behind(el);
    let contrast = null;
    if (bg) {
      const a = luminance(over([fg[0], fg[1], fg[2], fg[3] * opacity], bg)), b = luminance(bg);
      contrast = Math.round((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05) * 100) / 100;
    }
    const key = `${px}|${contrast}`, g = groups.get(key);
    const chars = Math.round(t.length * shown);
    if (!chars)
      return;
    if (g)
      g.chars += chars;
    else
      groups.set(key, { px, contrast, chars });
    sizes.add(px);
    colours.add(fg.slice(0, 3).map((v) => Math.min(255, Math.max(0, Math.round(v))) >> 3).join(","));
    if (!inControl(el)) {
      let b = el;
      for (let e = el;e; e = e.parentElement)
        if (!/^(inline|contents)$/.test(css(e).display)) {
          b = e;
          break;
        }
      blocks.add(b);
    }
    const counted = Math.round(t.split(" ").filter((w) => /[\p{L}\p{N}]/u.test(w)).length * shown);
    words += counted;
    if (onTop(el, rect))
      uncoveredWords += counted;
  };
  const SKIP = /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE|OPTION|OPTGROUP|TITLE|TEXTAREA|SELECT)$/;
  const walker = doc.createTreeWalker(doc.body ?? doc.documentElement, 4);
  let seen = 0;
  for (let n = walker.nextNode();n; n = walker.nextNode()) {
    if (++seen % 200 === 0 && late())
      return null;
    const el = n.parentElement;
    if (!el || !n.textContent?.trim() || SKIP.test(el.tagName) || el.closest("svg title, svg desc") || invisible(el))
      continue;
    const range = doc.createRange();
    range.selectNodeContents(n);
    const lines = range.getClientRects ? Array.from(range.getClientRects()).filter((r) => r.width > 0 && r.height > 0) : [];
    addText(el, n.textContent, range.getBoundingClientRect(), lines.length > 1 ? lines.filter(inView).length / lines.length : 1);
  }
  for (const el of Array.from(doc.querySelectorAll("input[type=submit], input[type=button], input[type=reset]"))) {
    const type = (el.getAttribute("type") ?? "").toLowerCase();
    if (!invisible(el))
      addText(el, el.getAttribute("value") ?? (type === "submit" ? "Submit" : type === "reset" ? "Reset" : ""), el.getBoundingClientRect());
  }
  for (const el of Array.from(doc.querySelectorAll("img, svg, video, canvas, picture"))) {
    if (el.parentElement?.closest("svg, picture") || invisible(el) || inControl(el))
      continue;
    const r = el.getBoundingClientRect();
    if (r.width >= 24 && r.height >= 24 && inView(r))
      blocks.add(el);
  }
  let headings = 0;
  for (const el of Array.from(doc.querySelectorAll("h1, h2, h3, h4, h5, h6, [role=heading]")))
    if (!invisible(el) && inView(el.getBoundingClientRect()))
      headings++;
  if (late())
    return null;
  return {
    view: { width: W, height: H },
    complete,
    text: [...groups.values()].sort((a, b) => a.px - b.px || (a.contrast ?? 1 / 0) - (b.contrast ?? 1 / 0)),
    controls,
    counts: { controls: found.length, words, uncoveredWords, textBlocks: blocks.size, headings, textSizes: sizes.size, colours: colours.size }
  };
}

function coverSecrets(on, forMs) {
  const mark = "--secret-cover";
  const seen = "data-impeccable-secret-field";
  const maybe = "data-impeccable-secret-maybe";
  const held = "data-impeccable-secret-form";
  const named = ["name", "id", "placeholder", "aria-label"];
  const other = ["checkbox", "radio", "button", "submit", "hidden", "file", "range", "color", "image", "reset", "date", "datetime-local", "month", "time", "week"];
  const fields = `input[type="password" i], [${seen}], [${maybe}], input:not(${other.map((t) => `[type="${t}" i]`).join(", ")}):is(${named.flatMap((a) => ["passw", "pwd"].map((w) => `[${a}*="${w}" i]`)).join(", ")}), [autocomplete*="password" i], [autocomplete*="one-time-code" i], [autocomplete*="cc-" i]`;
  const rule = `@layer secret-cover { ${fields} { ${mark}: 1; filter: brightness(0) !important; background-color: #000 !important; box-shadow: inset 0 0 0 100vmax #000 !important; -webkit-text-fill-color: transparent !important; caret-color: transparent !important; } }`;
  const g = globalThis;
  const ours = (sheet) => {
    try {
      return sheet.cssRules[0]?.cssText.includes(mark) === true;
    } catch {
      return false;
    }
  };
  const html = "http://www.w3.org/1999/xhtml";
  const shadow = (el) => {
    if (el.shadowRoot || el.namespaceURI && el.namespaceURI !== html)
      return el.shadowRoot ?? null;
    try {
      return g.chrome?.dom?.openOrClosedShadowRoot?.(el) ?? null;
    } catch {
      el.setAttribute(maybe, "");
      return null;
    }
  };
  const wear = { filter: "brightness(0)", "background-color": "#000", "box-shadow": "inset 0 0 0 100vmax #000", "-webkit-text-fill-color": "transparent", "caret-color": "transparent", transition: "none" };
  const kept = g[Symbol.for("secret-cover-kept")] ??= new Map;
  const worn = (f) => f.style?.getPropertyValue("filter") === "brightness(0)" && f.style.getPropertyPriority("filter") === "important";
  let covered = 0;
  let bare = 0;
  const visit = (root, Made, on) => {
    const others = root.adoptedStyleSheets.filter((sheet) => !ours(sheet));
    if (!on) {
      if (others.length !== root.adoptedStyleSheets.length)
        root.adoptedStyleSheets = others;
    } else if (others.length === root.adoptedStyleSheets.length) {
      const sheet = new Made;
      sheet.replaceSync(rule);
      root.adoptedStyleSheets = [...others, sheet];
    }
    if (on) {
      const kind = (f) => String(f.type).toLowerCase();
      const inputs = (box) => Array.from(box.querySelectorAll("input"));
      for (const f of inputs(root))
        if (f.getAttribute(seen) === null && (kind(f) === "password" || /current-password|new-password/i.test(f.getAttribute("autocomplete") ?? "")))
          f.setAttribute(seen, "");
      const shown = (f) => {
        const size = f.getBoundingClientRect();
        return size.width > 0 && size.height > 0;
      };
      const counts = (f) => f.getAttribute(seen) !== null || kind(f) === "text" && named.some((a) => /passw|pwd/i.test(f.getAttribute(a) ?? ""));
      const passwords = (box, all) => inputs(box).filter((f) => counts(f) && (all || shown(f))).length;
      const account = (f) => {
        const said = [...named, "autocomplete"].map((a) => f.getAttribute(a) ?? "").join(" ");
        return ["email", "tel"].includes(kind(f)) || /user|mail|login|phone|account/i.test(said) && !/pass|pwd/i.test(said);
      };
      for (const box of Array.from(root.querySelectorAll(`[${held}]`))) {
        const [most, mostShown, had] = (box.getAttribute(held) ?? "").split(" ");
        const gone = passwords(box, true) < Number(most);
        const all = inputs(box);
        if (!gone && passwords(box, false) >= Number(mostShown) || had && !all.some((f) => f.getAttribute(`${held}-name`) !== null))
          continue;
        const hidden = all.filter((f) => counts(f) && !shown(f));
        const clone = (f) => hidden.some((h) => h.parentElement === f.parentElement || Boolean(h.value) && h.value === f.value);
        for (const f of all)
          if (kind(f) === "text" && f.value && shown(f) && !account(f) && f.getAttribute(seen) === null && (gone || clone(f)))
            f.setAttribute(maybe, "");
      }
      for (const field of inputs(root)) {
        if (!counts(field))
          continue;
        const round = [];
        for (let box = field.form ? null : field.parentElement;box && box.tagName !== "HTML" && (box.tagName !== "BODY" || box === field.parentElement); box = box.parentElement)
          round.push(box);
        const upTo = round.findIndex((box) => inputs(box).some(account));
        for (const box of field.form ? [field.form] : round.slice(0, upTo < 0 ? 2 : upTo + 1)) {
          const accounts = inputs(box).filter(account);
          for (const f of accounts)
            f.setAttribute(`${held}-name`, "");
          const [most, mostShown, had] = (box.getAttribute(held) ?? "").split(" ");
          box.setAttribute(held, `${Math.max(Number(most) || 0, passwords(box, true))} ${Math.max(Number(mostShown) || 0, passwords(box, false))}${had || accounts.length ? " named" : ""}`);
        }
      }
      for (const f of Array.from(root.querySelectorAll(fields))) {
        covered += 1;
        if (f.style && (kept.has(f) || !worn(f))) {
          const was = kept.get(f) ?? { style: f.getAttribute("style"), css: f.style.cssText, after: null, props: {} };
          if (!kept.has(f)) {
            const make = () => f.ownerDocument?.createElementNS?.(html, "i");
            const [said, applied] = [make(), make()];
            if (!said?.style || !applied?.style)
              was.refused = true;
            else {
              said.style.cssText = was.style ?? "";
              applied.style.cssText = was.css;
              was.refused = said.style.cssText !== applied.style.cssText || applied.style.cssText !== was.css;
            }
          }
          if (kept.has(f) && f.getAttribute("style") !== was.after)
            was.changed = true;
          for (const [name, value] of Object.entries(wear)) {
            if (!(name in was.props))
              was.props[name] = [f.style.getPropertyValue(name), f.style.getPropertyPriority(name)];
            f.style.setProperty(name, value, "important");
          }
          if (!was.changed)
            was.after = f.getAttribute("style");
          kept.set(f, was);
        }
        try {
          const look = f.ownerDocument?.defaultView?.getComputedStyle(f);
          const drawn = Boolean(look?.display) && look.display !== "none" && (f.getClientRects?.().length ?? 1) > 0;
          const filled = (() => {
            try {
              return f.matches?.(":autofill") === true;
            } catch {
              return false;
            }
          })();
          const black = look.backgroundColor === "rgb(0, 0, 0)" || filled && /^rgb\(0, 0, 0\) .*inset/.test(look.boxShadow);
          if (drawn && (!/brightness\(0\)/.test(look.filter) || !black || !/^(?:transparent|rgba\(0, 0, 0, 0\))$/.test(look.webkitTextFillColor ?? "transparent")))
            bare += 1;
        } catch {
          f.getRootNode?.()?.host?.setAttribute(maybe, "");
        }
      }
    }
    for (const el of Array.from(root.querySelectorAll("*"))) {
      const own = shadow(el);
      if (own)
        visit(own, Made, on);
      if (el.tagName !== "IFRAME" && el.tagName !== "FRAME")
        continue;
      let inner = null;
      try {
        inner = el.contentDocument ?? null;
      } catch {
        inner = null;
      }
      if (inner?.defaultView)
        visit(inner, inner.defaultView.CSSStyleSheet, on);
    }
  };
  const off = () => {
    visit(g.document, g.CSSStyleSheet, false);
    for (const [f, { style, css, after, changed, refused, props }] of kept) {
      if (!changed && !refused && f.style && f.getAttribute("style") === after) {
        f.style.cssText = css;
        if (style === null)
          f.removeAttribute?.("style");
        else if (f.getAttribute("style") !== style)
          f.setAttribute("style", style);
        continue;
      }
      for (const [name, [value, priority]] of Object.entries(props)) {
        if (value)
          f.style?.setProperty(name, value, priority);
        else
          f.style?.removeProperty(name);
      }
      if (style === null && f.getAttribute("style") === "")
        f.removeAttribute?.("style");
    }
    kept.clear();
  };
  if (on)
    visit(g.document, g.CSSStyleSheet, true);
  else
    off();
  const timer = Symbol.for("secret-cover");
  g.clearTimeout(g[timer]);
  if (on && forMs)
    g[timer] = g.setTimeout(off, forMs);
  if (bare)
    throw new Error(`${bare} secret field${bare === 1 ? "" : "s"} not covered`);
  return covered;
}

function coverHolds() {
  const g = globalThis;
  let selector;
  for (const sheet of Array.from(g.document.adoptedStyleSheets)) {
    try {
      if (sheet.cssRules[0]?.cssText.includes("--secret-cover"))
        selector = sheet.cssRules[0].cssRules?.[0]?.selectorText;
    } catch {}
  }
  if (!selector)
    return -1;
  let bare = 0;
  const visit = (root) => {
    for (const f of Array.from(root.querySelectorAll(selector))) {
      let look;
      try {
        look = f.ownerDocument?.defaultView?.getComputedStyle(f);
      } catch {
        look = undefined;
      }
      if (!look?.display || look.display === "none" || !((f.getClientRects?.().length ?? 1) > 0))
        continue;
      let filled = false;
      try {
        filled = f.matches?.(":autofill") === true;
      } catch {
        filled = false;
      }
      const black = look.backgroundColor === "rgb(0, 0, 0)" || filled && /^rgb\(0, 0, 0\) .*inset/.test(look.boxShadow);
      if (!/brightness\(0\)/.test(look.filter) || !black || !/^(?:transparent|rgba\(0, 0, 0, 0\))$/.test(look.webkitTextFillColor ?? "transparent"))
        bare += 1;
    }
    for (const el of Array.from(root.querySelectorAll("*"))) {
      let own = el.shadowRoot ?? null;
      if (!own && (!el.namespaceURI || el.namespaceURI === "http://www.w3.org/1999/xhtml")) {
        try {
          own = g.chrome?.dom?.openOrClosedShadowRoot?.(el) ?? null;
        } catch {
          own = null;
        }
      }
      if (own)
        visit(own);
      if (el.tagName !== "IFRAME" && el.tagName !== "FRAME")
        continue;
      let inner = null;
      try {
        inner = el.contentDocument ?? null;
      } catch {
        inner = null;
      }
      if (inner)
        visit(inner);
    }
  };
  visit(g.document);
  return bare;
}

export const helpers = Object.freeze({ clickByText, confirmingControl, currentUrlOf, fieldReads, focusedText, pageAddress, pageSignature, scrollBy, scrollPageTo, scrollToSurface, typeInto, controlKeyEvidence, focusedControl, locateChange, restoreClosed, pageLinks, browserLanguage, documentLang, themeReads, readCover, readLanding, relativeStylesMissedInPage, installSystemFace, readConsentState, consentSeen, markConsentSeen, collectA11ySample, documentTitle, letGoOfFocus, secretFocus, viewSize, agentSight, armPress, readPress, skimView, readPageInView, coverSecrets, coverHolds });

/** The helpers that read what the consent rules leave in the page's own world: run there. */
export const pageWorld = Object.freeze(["readConsentState","consentSeen","markConsentSeen"]);

/** The helpers added to each new document, and only there (`loadConsent` is consent-rules.js). */
export const newDocument = Object.freeze(["browserLanguage","installSystemFace","loadConsent"]);

/** The helpers that find what lies at a point: the badge hides while one runs, so it is never what they find. */
export const atAPoint = Object.freeze(["clickByText","confirmingControl","fieldReads","scrollBy","readCover","armPress","readPageInView"]);

/** Each helper's `noSecrets` argument, which this extension always sets: no password, card or one-time-code field is typed into or read. */
export const noSecrets = Object.freeze({"typeInto":3,"fieldReads":1});

/** This file's and consent-rules.js's hash (sha-256 of the two, this line left out): the hello says it. */
export const HASH = '43870b034f3db569';
