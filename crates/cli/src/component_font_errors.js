// Return true when any errored FontFace cannot be proven to come exclusively
// from local()-only @font-face fallback rules (such as Astro Fonts API metric
// fallbacks on hosts without the named system font).
() => {
  const errored = [...document.fonts].filter(f => f.status === 'error');
  if (!errored.length) return false;

  const normFamily = s => {
    const t = String(s || '').trim();
    const m = t.match(/^(['"])(.*)\1$/);
    return (m ? m[2] : t).trim().toLowerCase();
  };
  const normWeight = s => {
    const t = String(s || '').trim().toLowerCase();
    if (!t || t === 'normal') return '400';
    if (t === 'bold') return '700';
    return t.replace(/\s+/g, ' ');
  };
  const normStyle = s => {
    const t = String(s || '').trim().toLowerCase();
    return t || 'normal';
  };

  // True iff CSS `src` is a non-empty comma-separated list of `local(...)` items only.
  const isLocalOnlySrc = raw => {
    const s = String(raw || '');
    const n = s.length;
    let i = 0;
    let count = 0;
    const skipWs = () => {
      while (i < n) {
        if (/\s/.test(s[i])) { i++; continue; }
        if (s[i] === '/' && s[i + 1] === '*') {
          const end = s.indexOf('*/', i + 2);
          if (end < 0) return false;
          i = end + 2;
          continue;
        }
        break;
      }
      return true;
    };
    while (true) {
      if (!skipWs()) return false;
      if (s.slice(i, i + 6).toLowerCase() !== 'local(') return false;
      i += 6;
      if (!skipWs()) return false;
      if (i >= n) return false;
      if (s[i] === '"' || s[i] === "'") {
        const q = s[i++];
        let empty = true;
        while (i < n && s[i] !== q) {
          if (s[i] === '\\') i++;
          if (i >= n) return false;
          empty = false;
          i++;
        }
        if (i >= n || s[i] !== q || empty) return false;
        i++;
        if (!skipWs()) return false;
        if (i >= n || s[i] !== ')') return false;
        i++;
      } else {
        const start = i;
        while (i < n && s[i] !== ')') {
          if (s[i] === '(' || s[i] === ',' || s[i] === '"' || s[i] === "'") return false;
          i++;
        }
        if (i >= n || !s.slice(start, i).trim()) return false;
        i++;
      }
      count++;
      if (!skipWs()) return false;
      if (i >= n) return count > 0;
      if (s[i] !== ',') return false;
      i++;
    }
  };

  const rules = [];
  const seenSheets = new Set();
  let unreadableSheet = false;
  const visitRules = list => {
    if (!list) return;
    for (const rule of list) {
      if (rule.type === CSSRule.FONT_FACE_RULE) {
        rules.push(rule);
      } else if (rule.type === CSSRule.IMPORT_RULE && rule.styleSheet) {
        visitSheet(rule.styleSheet);
      } else if (rule.cssRules) {
        visitRules(rule.cssRules);
      }
    }
  };
  const visitSheet = sheet => {
    if (!sheet || seenSheets.has(sheet)) return;
    seenSheets.add(sheet);
    try {
      visitRules(sheet.cssRules);
    } catch {
      unreadableSheet = true;
    }
  };
  for (const sheet of document.styleSheets) visitSheet(sheet);
  for (const sheet of document.adoptedStyleSheets || []) visitSheet(sheet);

  return errored.some(face => {
    if (unreadableSheet) return true;
    // Per CSS Font Loading §4.2, FontFaceSet.delete() is a no-op returning false
    // for CSS-connected @font-face entries, and returns true only for script-added
    // FontFace objects (whose source CSSOM cannot prove). Restore and reject them.
    if (document.fonts.delete(face)) {
      document.fonts.add(face);
      return true;
    }
    const fam = normFamily(face.family);
    const byFamily = rules.filter(r => normFamily(r.style.getPropertyValue('font-family')) === fam);
    if (!byFamily.length) return true;
    const exact = byFamily.filter(r =>
      normStyle(r.style.getPropertyValue('font-style')) === normStyle(face.style) &&
      normWeight(r.style.getPropertyValue('font-weight')) === normWeight(face.weight)
    );
    const matched = exact.length ? exact : byFamily;
    return !matched.every(r => isLocalOnlySrc(r.style.getPropertyValue('src')));
  });
}
