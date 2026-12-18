// The only code a journey runs in a page: the server names one of these and gives its arguments. Generated, outside
// this repository, from the functions the server's own browser runs, so the two read a page alike. Changes arrive as a
// whole new copy of this file and consent-rules.js, with HASH below: an edit by hand here is overwritten, and makes HASH
// untrue (docs/DEVELOP.md).

function clickByText(wanted, opts) {
  const clickable = 'a, button, [role="button"], [role="link"], [role="tab"], [role="slider"], [role="switch"], [role="checkbox"], [role="radio"], [role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"], [role="option"], [role="treeitem"], input:not([type="hidden"]), select, textarea, summary, label, [onclick], [tabindex]:not([tabindex="-1"])';
  const hoverable = `${clickable}, h1, h2, h3, h4, h5, h6, p, li, figure, figcaption, img, video, [aria-label], [title]`;
  const w = globalThis;
  const doc = w.document;
  const norm = (s) => s.normalize("NFKC").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").replace(/\s+/g, " ").trim();
  const stop = ["the", "a", "an", "button", "link", "in", "on", "header", "footer", "nav", "menu", "at", "top", "of", "to"];
  const carts = (x) => /^(?:baskets?|bags?|carts?|trolleys?)$/.test(x) ? "(?:baskets?|bags?|carts?|trolleys?)" : x;
  const spoken = norm(wanted).split(" "), nextTo = / (?:next to|beside) /.test(` ${spoken.join(" ")} `);
  const lookAt = spoken.findIndex((x, i) => i > 0 && /^(?:for|under|in|inside|within|on|of)$/.test(x) && spoken.slice(0, i).some((y) => stop.indexOf(y) === -1));
  const colour = (i) => (lookAt === -1 || i < lookAt) && /^(?:white|black|grey|gray|blue|red|green|yellow|orange|pink|purple|brown|beige|navy|silver|gold)$/.test(spoken[i]);
  const shownNames = spoken.some((_, i) => colour(i)) ? Array.prototype.map.call(doc.querySelectorAll(clickable), (el) => ` ${norm(`${el.innerText ?? el.textContent ?? ""} ${el.getAttribute("aria-label") ?? ""}`)} `) : [];
  const looks = (i) => colour(i) && !(i + 1 < spoken.length && shownNames.some((n) => n.includes(` ${spoken[i]} ${spoken[i + 1]} `)));
  const lookOnly = /\b(?:buttons?|btn|icons?)\b/i.test(wanted) && !/\b(?:swatch(?:es)?|colou?rs?|options?|variants?|shades?)\b/i.test(wanted) && spoken.some((x, i) => !looks(i) && (lookAt === -1 || i < lookAt) && stop.indexOf(x) === -1);
  const said = lookOnly ? spoken.map((x, i) => looks(i) ? "" : x) : spoken;
  const real = said.filter((x, i) => x !== "" && stop.indexOf(x) === -1 && !(x === "next" && said[i + 1] === "to"));
  const wantsBeside = nextTo || /\b(?:icons?|arrows?|carets?|chevrons?|plus|minus)\b/i.test(wanted);
  const wantsMenu = /\b(?:hamburger|burger|menu (?:button|icon|toggle)|nav(?:igation)? (?:toggle|button|icon|menu)|toggle navigation)\b/i.test(wanted);
  const words = real.length > 0 || wantsMenu ? real : spoken.filter((x) => !/^(?:the|a|an|in|on|at|of|to)$/.test(x));
  const placeOnly = new Set(lookAt === -1 ? [] : spoken.slice(lookAt + 1).filter((x) => said.indexOf(x) === -1 || said.indexOf(x) > lookAt));
  if (words.length === 0 && !wantsMenu)
    return null;
  const modals = Array.prototype.slice.call(doc.querySelectorAll(':modal, [role="dialog"][aria-modal="true"], [role="alertdialog"][aria-modal="true"]')).filter((el) => {
    const modal = el.tagName.toLowerCase() === "dialog" || el.getAttribute("aria-modal") === "true" && /^(?:alert)?dialog$/.test(el.getAttribute("role") ?? "");
    const r = el.getBoundingClientRect();
    const style = typeof w.getComputedStyle === "function" ? w.getComputedStyle(el) : null;
    return modal && r.width >= 2 && r.height >= 2 && (!style || style.visibility !== "hidden" && style.display !== "none");
  });
  const focusedModals = modals.filter((el) => doc.activeElement && el.contains?.(doc.activeElement));
  const modal = focusedModals[focusedModals.length - 1] ?? modals[modals.length - 1];
  const beside = (el) => {
    if (!wantsBeside || el.getAttribute("aria-label") || el.getAttribute("title"))
      return "";
    const r = el.getBoundingClientRect();
    if (r.width > 48 || r.height > 48 || el.querySelector?.('img[alt]:not([alt=""]), [aria-label], title'))
      return "";
    const gap = (b) => Math.max(0, b.left - r.left - r.width, r.left - b.left - b.width) + Math.max(0, b.top - r.bottom, r.top - b.bottom);
    return [el.previousElementSibling, el.nextElementSibling].filter((n) => !!n && (n.textContent ?? "").length <= 80).map((n) => ({ t: norm(n.innerText || n.textContent || ""), d: gap(n.getBoundingClientRect()) })).filter((n) => n.t && n.t.length <= 40).sort((a, b) => a.d - b.d)[0]?.t ?? "";
  };
  const informal = Array.prototype.slice.call(doc.querySelectorAll("*")).filter((el) => {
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
  const semantic = Array.prototype.slice.call(doc.querySelectorAll(opts?.any ? `${hoverable}${opts.files ? ", div, section" : ""}` : clickable)).filter((el) => !pane(el));
  const visible = [...new Set([...semantic, ...informal])].filter((el) => {
    const style = w.getComputedStyle?.(el);
    return (!modal || !!modal.contains?.(el)) && style?.visibility !== "hidden" && style?.visibility !== "collapse" && style?.display !== "none";
  });
  const carries = (el) => [el.getAttribute("aria-label") ?? "", el.innerText || el.textContent || ""].some((n) => norm(n) === words.join(" "));
  const labelsOf = (el) => Array.prototype.slice.call(el.labels ?? []);
  const inside = (owner, hit) => {
    if (hit !== owner && !owner.contains?.(hit))
      return false;
    const inner = opts?.any ? null : hit.closest?.(clickable);
    return !inner || inner === owner || inner === owner.control || !owner.contains?.(inner);
  };
  const reach = (el) => {
    if (!doc.elementFromPoint)
      return null;
    const labels = labelsOf(el);
    for (const by of [el, ...labels]) {
      const boxes = [...Array.prototype.slice.call(by.getClientRects?.() ?? []), by.getBoundingClientRect()].filter((q) => q.width > 0 && q.height > 0);
      for (const q of boxes)
        for (const x of [q.left + q.width / 2, q.left + Math.min(8, q.width / 4)]) {
          const y = q.top + q.height / 2, hit = doc.elementFromPoint(x, y);
          if (hit && (inside(el, hit) || labels.some((l) => inside(l, hit))))
            return { x: Math.round(x), y: Math.round(y) };
        }
    }
    return null;
  };
  const distinct = (pool) => pool.filter((el) => !informal.includes(el) || !pool.some((child) => {
    if (child === el || !el.contains?.(child) || norm(child.innerText || child.textContent || "") !== norm(el.innerText || el.textContent || ""))
      return false;
    if (carries(el) && !carries(child))
      return false;
    const rect = child.getBoundingClientRect();
    return rect.width >= 2 && rect.height >= 2 && !!reach(child);
  }));
  const candidates = distinct(visible);
  let within = null;
  if (opts?.within) {
    try {
      const all = doc.querySelectorAll(opts.within);
      within = all.length === 1 ? all[0] : null;
    } catch {
      within = null;
    }
  }
  let best = null;
  if (modal)
    within = modal;
  const asked = words.join(" ");
  const fullyNamed = candidates.some((el) => {
    if (within?.contains && !within.contains(el) && within !== el)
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
  const SHAPE = /^(?:hamburger|burger|lines?|bars?|stripes?|icon|corner|top|right|left|upper|toggle|nav|navigation|three|two|open|close|mobile|header|small|with|and|or|its|that|has|like|near|beside|under|above|by|from|for|side)$/i;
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
  const typing = asksSubmit && entry(doc.activeElement) ? formOf(doc.activeElement) : null;
  const submitIn = (form, e) => !!form && ownerOf(e) === form && (e.tagName.toLowerCase() === "button" ? /^(?:submit)?$/i.test(e.getAttribute("type") ?? "") : e.tagName.toLowerCase() === "input" && /^(?:submit|image)$/i.test(e.getAttribute("type") ?? ""));
  const sends = (e) => submitIn(typing, e);
  const nextAt = spoken.findIndex((x, i) => x === "next" && spoken[i + 1] === "to" || x === "beside");
  const after = nextAt === -1 ? [] : spoken.slice(nextAt + (spoken[nextAt] === "next" ? 2 : 1)), upTo = after.findIndex((x) => /^(?:in|inside|within|on|under|of|for)$/.test(x));
  const anchor = (upTo === -1 ? after : after.slice(0, upTo)).filter((x) => stop.indexOf(x) === -1 && !SHAPE.test(x) && !/^(?:box|field|input|bar)$/.test(x));
  const holds = (f) => ` ${norm(`${f.value ?? ""} ${f.getAttribute("aria-label") ?? ""} ${f.getAttribute("title") ?? ""} ${f.getAttribute("placeholder") ?? ""} ${Array.prototype.map.call(f.labels ?? [], (l) => l.textContent ?? "").join(" ")}`)} `;
  const boxes = anchor.length === 0 || !asksSubmit ? [] : Array.prototype.slice.call(doc.querySelectorAll("input, textarea")).filter((f) => {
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
  for (const el of candidates) {
    const asked = requestedName(el);
    const rect = el.getBoundingClientRect();
    if ((rect.width < 2 || rect.height < 2) && !(el.tagName.toLowerCase() === "input" && /^(?:checkbox|radio)$/.test(el.getAttribute("type") ?? "") && (rect.width > 0 && rect.height > 0 || labelsOf(el).some((l) => {
      const b = l.getBoundingClientRect();
      return b.width >= 2 && b.height >= 2;
    }))))
      continue;
    const label = norm(`${el.innerText || el.textContent || ""}`) || norm(el.getAttribute("aria-label") ?? "");
    const labelled = Array.prototype.map.call(el.labels ?? [], (l) => l.innerText || l.textContent || "").join(" ");
    const row = rowOf(el), text = norm(`${label} ${el.getAttribute("aria-label") ?? ""} ${el.getAttribute("title") ?? ""} ${/^password$/i.test(el.getAttribute("type") ?? "") || el.getAttribute("data-impeccable-secret-field") !== null || el.getAttribute("data-impeccable-secret-maybe") !== null || /(?:^|\s)(?:cc-\S*|one-time-code|current-password|new-password)(?=\s|$)/i.test(el.getAttribute("autocomplete") ?? "") || el.tagName === "INPUT" && !/^(?:checkbox|radio|button|submit|hidden|file|range|color|image|reset|date|datetime-local|month|time|week)$/i.test(el.getAttribute("type") ?? "") && ["name", "id", "placeholder", "aria-label"].some((a) => /passw|pwd/i.test(el.getAttribute(a) ?? "")) ? "" : el.value ?? ""} ${row} ${labelled}`);
    if (!text)
      continue;
    let score = 0;
    let chrome = false;
    const ownText = entry(el) && el === doc.activeElement && !el.readOnly ? norm(`${label} ${el.getAttribute("aria-label") ?? ""} ${el.getAttribute("title") ?? ""} ${row} ${labelled}`) : text;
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
    if (within && within.contains && within.contains(el))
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
    scored.set(el, { own, label: ariaWhole ? asked : label });
    const captioned = el.tagName.toLowerCase() === "input" && /^(?:submit|reset|button)$/i.test(el.getAttribute("type") ?? "");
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
      narrow((n) => !!within.contains && within.contains(n.el), "surface");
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
  const kin = sort ? [...scored].filter(([el, s]) => hits(s.label) === sort && (tail.length > 0 || partial || s.label === bestLabel) && (!within?.contains || within.contains(el))) : [];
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
  let one = false;
  const usable = (el) => {
    if (el.getAttribute("disabled") !== null || el.getAttribute("aria-disabled") === "true")
      return false;
    const cs = typeof w.getComputedStyle === "function" ? w.getComputedStyle(el) : null;
    return !cs || cs.visibility !== "hidden" && cs.display !== "none" && cs.pointerEvents !== "none";
  };
  if (wantsMenu && (!best || words.every((x) => SHAPE.test(x)))) {
    const menuLike = /(?:menu|nav|navigation|hamburger|burger)/i;
    const all = candidates.filter((el) => {
      const tag = el.tagName.toLowerCase();
      if (tag !== "button" && el.getAttribute("role") !== "button")
        return false;
      const said = `${el.getAttribute("aria-label") ?? ""} ${el.getAttribute("aria-controls") ?? ""} ${el.getAttribute("title") ?? ""} ${typeof el.className === "string" ? el.className : ""} ${el.id ?? ""}`;
      const own = norm(el.textContent ?? ""), icon = !!el.querySelector?.("svg, img");
      if (!menuLike.test(said) && !(icon && own.length <= 40 && /\b(?:menu|nav|navigation|hamburger|burger)\b/.test(own)))
        return false;
      const rect = el.getBoundingClientRect();
      return rect.width >= 2 && rect.height >= 2 && usable(el) && rect.bottom > 0 && rect.top < w.innerHeight && (!within || !within.contains || within.contains(el));
    });
    const inHeader = all.filter((el) => !!el.closest && !!el.closest('header, [role="banner"]'));
    const menus = inHeader.length === 1 ? inHeader : all;
    if (menus.length === 1) {
      const m = menus[0];
      const name = norm(m.getAttribute("aria-label") ?? "") || norm(m.getAttribute("title") ?? "") || norm(`${m.innerText || m.textContent || ""}`) || "menu";
      best = { el: m, score: 0, text: name.slice(0, 60) };
      one = "menu";
    }
  }
  if (wantsSlider) {
    const sliders = Array.prototype.slice.call(doc.querySelectorAll('input[type="range"], [role="slider"]')).filter((el) => {
      const rect = el.getBoundingClientRect();
      return rect.width >= 2 && rect.height >= 2 && usable(el) && (!within || !within.contains || within.contains(el));
    });
    const vw = typeof w.innerWidth === "number" ? w.innerWidth : Number.POSITIVE_INFINITY;
    const inView = sliders.filter((el) => {
      const rect = el.getBoundingClientRect();
      return rect.bottom > 0 && rect.top < w.innerHeight && rect.left + rect.width > 0 && rect.left < vw;
    });
    const pool = sliders.length === 1 ? [sliders[0], "page"] : inView.length === 1 ? [inView[0], "view"] : null;
    if (pool && (!best || !isSlider(best.el) && best.score < 4)) {
      const [s, how] = pool;
      const name = norm(s.getAttribute("aria-label") ?? "") || norm(s.getAttribute("title") ?? "") || norm(`${s.innerText || s.textContent || ""}`) || "slider";
      best = { el: s, score: 0, text: name.slice(0, 60) };
      one = how;
    }
  }
  if (!opts?.drag && !(best && best.text === asked)) {
    const holders = [];
    for (const sel of Array.prototype.slice.call(doc.querySelectorAll("select"))) {
      if (sel.tagName.toLowerCase() !== "select" || typeof sel.querySelectorAll !== "function")
        continue;
      const rect = sel.getBoundingClientRect();
      const off = (e) => {
        try {
          return typeof e.matches === "function" && e.matches(":disabled");
        } catch {
          return false;
        }
      };
      if (rect.width < 2 || rect.height < 2 || !usable(sel) || off(sel) || within && within.contains && !within.contains(sel))
        continue;
      const options = Array.prototype.slice.call(sel.querySelectorAll("option"));
      const opt = options.find((o) => o.getAttribute("disabled") === null && !off(o) && (norm(`${o.textContent ?? ""}`) === asked || norm(o.getAttribute("label") ?? "") === asked));
      if (opt)
        holders.push({ sel, opt });
    }
    if (holders.length === 1) {
      const { sel, opt } = holders[0];
      const was = sel.getBoundingClientRect();
      sel.scrollIntoView({ block: "center", behavior: "instant" });
      const r = sel.getBoundingClientRect();
      const labelled = sel.id ? doc.querySelector(`label[for="${sel.id.replace(/"/g, "")}"]`) : null;
      const selectName = norm(sel.getAttribute("aria-label") ?? "") || norm(`${labelled?.textContent ?? ""}`) || norm(sel.getAttribute("name") ?? "");
      if (!opts?.locateOnly) {
        sel.value = opt.value ?? norm(`${opt.textContent ?? ""}`);
        const Ev = w.Event;
        sel.dispatchEvent(new Ev("input", { bubbles: true }));
        sel.dispatchEvent(new Ev("change", { bubbles: true }));
      }
      return { clicked: norm(`${opt.textContent ?? ""}`).slice(0, 60), exact: true, tag: "option", selector: `select${sel.id ? `#${sel.id}` : ""}${sel.getAttribute("name") ? `[name="${sel.getAttribute("name")}"]` : ""}`, target: { x: Math.round(r.left), y: Math.round(r.top), width: Math.round(r.width), height: Math.round(r.height) }, point: { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) }, scrollY: Math.round(w.scrollY), ...typeof w.innerWidth === "number" ? { view: { width: Math.round(w.innerWidth), height: Math.round(w.innerHeight) }, seen: { x: Math.round(was.left), y: Math.round(was.top) } } : {}, chose: { option: norm(`${opt.textContent ?? ""}`).slice(0, 60), select: selectName.slice(0, 60) } };
    }
  }
  if (!best)
    return null;
  const was = best.el.getBoundingClientRect();
  best.el.scrollIntoView({ block: "center", behavior: "instant" });
  const r = best.el.getBoundingClientRect();
  const target = { x: Math.round(r.left), y: Math.round(r.top), width: Math.round(r.width), height: Math.round(r.height) };
  const reached = reach(best.el);
  const point = reached ?? { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) };
  let covered;
  const hit = doc.elementFromPoint && !reached ? doc.elementFromPoint(point.x, point.y) : null;
  const around = !!hit?.contains?.(best.el);
  const stood = best.el.tagName.toLowerCase() === "label" ? best.el.control : best.el;
  const over = hit?.closest?.(clickable);
  const [sb, hb, look] = [stood?.getBoundingClientRect(), over?.getBoundingClientRect(), over ? w.getComputedStyle?.(over) : undefined];
  const opaque = (e) => /^(?:iframe|frame|object|embed|canvas|article|aside|blockquote|body|div|footer|h[1-6]|header|main|nav|p|section|span)$/i.test(e.tagName) || e.tagName.includes("-") || !!e.shadowRoot;
  const plain = (e) => !!e && /^(?:button|a|input)$/i.test(e.tagName) && (e.tagName.toLowerCase() !== "input" || /^(?:button|submit)$/i.test(e.getAttribute("type") ?? "")) && !opaque(e) && !Array.prototype.slice.call(e.querySelectorAll?.("*") ?? []).some(opaque);
  const standIn = plain(over) && (hit === over || !opaque(hit)) && !!stood?.disabled && /^(?:input|textarea)$/i.test(stood.tagName) && !!sb && !!hb && hb.width <= sb.width * 2.5 && hb.height <= sb.height * 3 && look?.visibility !== "hidden" && Number(look?.opacity ?? 1) > 0 && Math.abs(hb.left + hb.width / 2 - (sb.left + sb.width / 2)) <= hb.width / 2 && Math.abs(hb.top + hb.height / 2 - (sb.top + sb.height / 2)) <= hb.height / 2;
  if (hit && !around && !standIn && hit !== best.el && !best.el.contains?.(hit) && !labelsOf(best.el).some((owner) => inside(owner, hit))) {
    const cls = typeof hit.className === "string" ? hit.className.trim().split(/\s+/)[0] : "";
    covered = `${hit.tagName.toLowerCase()}${hit.id ? `#${hit.id}` : cls ? `.${cls}` : ""}`;
  }
  const landed = !covered && doc.elementFromPoint ? doc.elementFromPoint(point.x, point.y) : null;
  if (landed && (/^(?:iframe|frame|object|embed|canvas)$/i.test(landed.tagName) || landed.tagName.includes("-") || !!landed.shadowRoot))
    covered = landed.tagName.toLowerCase();
  if (!opts?.locateOnly)
    best.el.click();
  const aria = norm(best.el.getAttribute("aria-label") ?? "");
  const names = [best.text, aria].filter((n) => n.length > 0);
  const requested = requestedName(best.el);
  const bare = (s) => s.split(" ").filter((x) => x !== "" && stop.indexOf(x) === -1).join(" ");
  const nameSaid = bare(spoken.join(" "));
  const exact = names.some((n) => n === requested || n.indexOf(requested) === 0 || n.indexOf(` ${requested}`) !== -1 || nameSaid !== "" && bare(n) === nameSaid);
  const outside = !!within && !!within.contains && !within.contains(best.el) && within !== best.el;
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
  return { clicked: best.text, ...options ? { options } : {}, ...shown ? { shown } : {}, ...shownTwins ? { shownTwins } : {}, nameCount: peers.length, ...sameSelector ? { sameSelector } : {}, ...sharedClasses.length ? { sharedClasses } : {}, ...inChange ? { inChange } : {}, ...label ? { label } : {}, ...role ? { role } : {}, href: best.el.closest?.("a[href]")?.getAttribute("href") ?? undefined, exact: !!one || exact, tag: best.el.tagName.toLowerCase(), selector, ...alikeOnes.length ? { candidates: alikeOnes } : {}, target, point, scrollY: Math.round(w.scrollY), ...typeof w.innerWidth === "number" ? { view: { width: Math.round(w.innerWidth), height: Math.round(w.innerHeight) }, seen: { x: Math.round(was.left), y: Math.round(was.top) } } : {}, ...covered ? { covered } : {}, ...outside ? { outside: true } : {}, ...slider ? { slider: true, axis } : {}, ...one ? { one } : {}, ...alike };
}

function confirmingControl(at, enter = false, wide = false) {
  const doc = globalThis.document;
  const control = 'a, button, [role="button"], [role="link"], [role="tab"], [role="slider"], [role="switch"], [role="checkbox"], [role="radio"], [role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"], [role="option"], [role="treeitem"], input:not([type="hidden"]), select, textarea, summary, label, [onclick], [tabindex]:not([tabindex="-1"])';
  const norm = (s) => s.toLowerCase().replace(/[^a-z0-9 ]+/g, " ").replace(/\s+/g, " ").trim(), whole = (raw, short) => wide ? [...short, ...raw.map((s) => s.toLowerCase().replace(/[^\p{L}\p{N} ]+/gu, " ").replace(/\s+/g, " ").trim().slice(0, 80)).filter((s) => s.length > 0 && !short.includes(s))] : short;
  const changes = /\b(?:approve|reject|decline|deny|submit|save|delete|remove|send|pay|confirm|publish|archive|revoke|withdraw|transfer)\b|\bcancel [a-z]/;
  let el = at ? doc.elementFromPoint ? doc.elementFromPoint(at.x, at.y) : null : doc.activeElement ?? null;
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
      if (wide && said.length === 0 && (tag === "button" || el.getAttribute("role") === "button" || tag === "input" && /^(?:submit|button|image)$/.test(type)))
        return "";
      break;
    }
    el = el.parentElement ?? null;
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
  const under = point && doc.elementFromPoint ? doc.elementFromPoint(point.x, point.y) : null;
  return read(under?.closest?.('input, textarea, [contenteditable="true"]') ?? under);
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
  const norm = (s) => s.normalize("NFKC").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").replace(/\s+/g, " ").trim();
  const words = norm(wanted).split(" ").filter((x) => x.length > 1);
  const fields = Array.prototype.slice.call(doc.querySelectorAll('input:not([type=hidden]):not([type=submit]), textarea, [contenteditable="true"]')).filter((el) => {
    const b = el.getBoundingClientRect();
    return b.width > 0 && b.height > 0 && !el.disabled && !el.matches?.(":disabled") && !el.readOnly && !el.closest?.("[inert]") && w.getComputedStyle?.(el)?.visibility !== "hidden";
  });
  const focused = doc.activeElement;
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
  let exact = null;
  let own = -1, ownExact = false;
  for (const el of eligible) {
    const label = Array.prototype.map.call(el.labels ?? [], (l) => l.textContent ?? "").join(" ");
    const t = norm(`${el.getAttribute("placeholder") ?? ""} ${el.getAttribute("aria-label") ?? ""} ${el.getAttribute("name") ?? ""} ${label}`);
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
  if (noSecrets && secret(best.el))
    return null;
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
    best.el.dispatchEvent(new w.Event("input", { bubbles: true }));
    best.el.dispatchEvent(new w.Event("change", { bubbles: true }));
  } else {
    best.el.textContent = text;
    best.el.dispatchEvent(new w.Event("input", { bubbles: true }));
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

function locateChange(markers, perMarker, reveal = false, inView = false, observe = false, viewportHeight) {
  const g = globalThis;
  const doc = g.document;
  const norm = (t) => t.replace(/\u00a0/g, " ").replace(/[\u2018\u2019]/g, "'").replace(/[\u201c\u201d]/g, '"').replace(/\s+/g, " ").trim().toLowerCase();
  let hits = [];
  let hidden = [];
  const isBeyondClass = (m) => {
    const c = m.charAt(0);
    if (c === "~" || c === "#")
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
  const isUncovered = (el, r) => {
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
    const probe = g.getComputedStyle(el)?.pointerEvents === "none" ? [...pts, el] : pts;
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
          if (node === el || el.contains?.(node) || node.contains?.(el) || node === doc.body || node === doc.documentElement)
            break;
          if (isOpaqueCover(node, px, py)) {
            hit = true;
            break;
          }
        }
        if (!hit)
          return true;
      }
      return false;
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
  const push = (el, marker, recordHidden = true) => {
    const raw = el.getBoundingClientRect();
    const shut = shutAbove(el);
    if (raw.width <= 0 || raw.height <= 0 || shut) {
      if (recordHidden && shut)
        hidden.push({ el, marker });
      return;
    }
    const r = clipToAncestors(el, raw);
    const uncovered = marker.charAt(0) === "~" ? isCopyUncovered(el, marker.slice(1), r) : isUncovered(el, r);
    if (r.width <= 0 || r.height <= 0 || inView && !shownNow(el, r) || !uncovered) {
      return;
    }
    hits.push({ top: r.top + g.scrollY, bottom: r.bottom + g.scrollY, marker });
  };
  const gather = () => {
    for (const m of markers) {
      try {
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
        const selector = m.charAt(0) === "&" ? m.slice(1) : m.charAt(0) === "=" ? m.slice(1).split(" ").map(function(c) {
          return "." + g.CSS.escape(c);
        }).join("") : m.charAt(0) === "." ? "." + g.CSS.escape(m.slice(1)) : "#" + g.CSS.escape(m.slice(1));
        let found = doc.querySelectorAll(selector);
        if (found.length === 0 && m.charAt(0) === "&" && selector.indexOf(":is(.") >= 0) {
          let anyHashed = false;
          const hashedSel = selector.replace(/:is\(\.(-?[A-Za-z_][A-Za-z0-9_-]*)(?:,\[class[\^*]="[^"]+"\])+\)/g, function(full, name) {
            const modSuffix = "_" + name + '__"]';
            const mods = full.slice(4, -1).split(",").filter(function(a) {
              return a.indexOf('[class^="') === 0 && a.slice(-modSuffix.length) === modSuffix;
            }).map(function(a) {
              return a.slice(9, -modSuffix.length);
            });
            const filePrefix = mods.length > 0 ? "(?:[A-Za-z0-9_-]+-)?(?:" + mods.join("|") + ")" : "[A-Za-z0-9_-]+";
            const cands = doc.querySelectorAll('[class^="_' + name + '_"],[class*=" _' + name + '_"],[class*="-module__"][class*="__' + name + '"]');
            const viteRe = new RegExp("^_" + name + "_[A-Za-z0-9-]{3,10}_\\d+$");
            const turboRe = new RegExp("^" + filePrefix + "-module__(?:[A-Za-z0-9-]|_(?!_[A-Za-z0-9-])){3,16}__" + name + "$");
            const seen = {};
            const tokens = [];
            for (let j = 0;j < cands.length && tokens.length < 16; j++) {
              const cls = cands[j].getAttribute ? cands[j].getAttribute("class") || "" : "";
              const parts = cls.split(/\s+/);
              for (let k = 0;k < parts.length; k++) {
                const tok = parts[k];
                if ((viteRe.test(tok) || turboRe.test(tok)) && !seen[tok]) {
                  seen[tok] = true;
                  tokens.push(tok);
                }
              }
            }
            if (tokens.length === 0)
              return full;
            anyHashed = true;
            const asSel = function(t) {
              return /^\d/.test(t) ? '[class~="' + t + '"]' : "." + g.CSS.escape(t);
            };
            return tokens.length === 1 ? asSel(tokens[0]) : ":is(" + tokens.map(asSel).join(",") + ")";
          });
          if (anyHashed)
            found = doc.querySelectorAll(hashedSel);
        }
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
  let words = 0;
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
    words += Math.round(t.split(" ").filter((w) => /[\p{L}\p{N}]/u.test(w)).length * shown);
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
    counts: { controls: found.length, words, textBlocks: blocks.size, headings, textSizes: sizes.size, colours: colours.size }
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
export const atAPoint = Object.freeze(["clickByText","confirmingControl","fieldReads","scrollBy","readCover","armPress"]);

/** Each helper's `noSecrets` argument, which this extension always sets: no password, card or one-time-code field is typed into or read. */
export const noSecrets = Object.freeze({"typeInto":3,"fieldReads":1});

/** This file's and consent-rules.js's hash (sha-256 of the two, this line left out): the hello says it. */
export const HASH = '35215ec11e3263a8';
