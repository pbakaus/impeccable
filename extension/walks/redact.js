// Read-only redaction for agent browser_look console and network logs: strips credentials, queries, fragments,
// auth tokens, labeled secrets, cookie/authorization headers, and payment card numbers before anything reaches an agent.

const REDACTED = '[redacted]';
const MAX_URL = 200;
const MAX_TEXT = 300;

/** Path segments that commonly precede a bearer-like secret in URL paths (e.g. /auth/reset/<token>). */
const SECRET_PATH_KEYWORDS = new Set(['token', 'tokens', 'key', 'keys', 'secret', 'secrets', 'auth', 'oauth', 'callback', 'reset', 'verify', 'invite', 'magic', 'session', 'sessions']);
const JWT_RE = /\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\b/g;
const KNOWN_TOKEN_RE = /\b(?:gh[pousr]_[A-Za-z0-9_]{10,}|github_pat_[A-Za-z0-9_]{10,}|sk-(?:proj-|live-|test-)?[A-Za-z0-9_-]{12,}|[psr]k_(?:live|test)_[A-Za-z0-9]{12,}|xox[baprs]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{30,})\b/g;
const AUTH_SCHEME_RE = /\b(Bearer|Basic)\s+[A-Za-z0-9._~+/=-]{6,}/gi;
// Full-value header secrets (do NOT stop at ';', so multi-pair Cookie / Set-Cookie / Authorization values are fully scrubbed).
const HEADER_SECRET_RE = /\b(authorization|cookie|set-cookie)(["']?)\s*([:=])\s*("[^"]*"|'[^']*'|[^\r\n}\]]+)/gi;
const LABELED_SECRET_RE = /\b(password|passwd|pwd|secret|token|api[_-]?key|access[_-]?token|refresh[_-]?token|id[_-]?token|session[_-]?id|cvv|cvc|otp|one[_-]?time[_-]?code|card[_-]?number|credit[_-]?card)(["']?)\s*([:=])\s*("[^"]*"|'[^']*'|[^\s,;}\]]+)/gi;
const URL_IN_TEXT_RE = /https?:\/\/[^\s"'<>)\]]+/gi;
const PROTO_REL_URL_RE = /(^|[\s"'(\[])(\/\/[^\s"'<>)\]]+)/g;
const REL_URL_WITH_QF_RE = /(^|[\s"'(\[])(\/[^\s"'<>)\]]*[?#][^\s"'<>)\]]*)/g;
const BARE_QF_RE = /(^|[\s"'(\[])([?#][^\s"'<>)\]]*)/g;
const CARD_CANDIDATE_RE = /\b(?:\d[ -]?){13,19}\b/g;

function clip(text, max) {
  return text.length > max ? `${text.slice(0, max - 1)}…` : text;
}

function redactCards(text) {
  return text.replace(CARD_CANDIDATE_RE, (match) => {
    const digits = match.replace(/\D/g, '');
    return digits.length >= 13 && digits.length <= 19 ? REDACTED : match;
  });
}

function decodePart(raw) {
  let out = raw;
  for (let i = 0; i < 2; i += 1) {
    if (!out.includes('%')) break;
    let next;
    try {
      next = decodeURIComponent(out);
    } catch {
      return null;
    }
    if (next === out) break;
    out = next;
  }
  return out;
}

function redactPathname(pathname) {
  const rawParts = pathname.split('/');
  const parts = [''];
  for (let i = 1; i < rawParts.length; i += 1) {
    const decoded = decodePart(rawParts[i]);
    if (decoded === null) {
      parts.push(REDACTED);
      break;
    }
    const beforeQuery = decoded.split(/[?#]/, 1)[0];
    for (const sub of beforeQuery.split(/[/\\]/)) parts.push(sub);
    if (beforeQuery !== decoded) break;
  }
  for (let i = 1; i < parts.length; i += 1) {
    if (!SECRET_PATH_KEYWORDS.has(parts[i].toLowerCase())) continue;
    let next = i + 1;
    while (next < parts.length && !parts[next]) next += 1;
    if (next < parts.length && !SECRET_PATH_KEYWORDS.has(parts[next].toLowerCase())) {
      parts[next] = REDACTED;
    }
  }
  return redactCards(parts.join('/').replace(JWT_RE, REDACTED).replace(KNOWN_TOKEN_RE, REDACTED));
}

/** Strips userinfo, query string, hash fragment, secret-like path tokens, and card numbers from a URL. */
export function redactUrl(raw, maxLen = MAX_URL) {
  if (typeof raw !== 'string' || !raw.trim()) return '';
  const trimmed = raw.trim();
  if (trimmed.startsWith('//')) {
    try {
      const parsed = new URL(`https:${trimmed}`);
      return clip(`//${parsed.host}${redactPathname(parsed.pathname)}`, maxLen);
    } catch {
      return REDACTED;
    }
  }
  if (trimmed.startsWith('/')) {
    const pathOnly = trimmed.split(/[?#]/, 1)[0];
    return clip(redactPathname(pathOnly), maxLen);
  }
  let parsed;
  try {
    parsed = new URL(trimmed);
  } catch {
    // Non-recursive fail-closed placeholder: malformed URLs (e.g. `https://%`) cannot be safely parsed or re-scrubbed via redactText.
    return REDACTED;
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return parsed.protocol;
  return clip(`${parsed.origin}${redactPathname(parsed.pathname)}`, maxLen);
}

/** Scrubs embedded URLs (absolute, protocol-relative, relative, and bare query/fragment), headers, tokens, labeled secrets, card numbers, and any remembered walk secrets. */
export function redactText(raw, maxLen = MAX_TEXT, secretValues = null) {
  if (raw === null || raw === undefined) return '';
  let text = String(raw);
  if (!text.trim()) return '';
  // Scrub full-line Cookie / Set-Cookie / Authorization values before collapsing newlines so values never stop early at ';'.
  text = text.replace(HEADER_SECRET_RE, `$1$2$3${REDACTED}`);
  text = text.replace(/[\r\n\t]+/g, ' ').replace(/\s{2,}/g, ' ').trim();
  if (!text) return '';
  if (secretValues) text = redactRemembered(text, secretValues);
  text = text.replace(URL_IN_TEXT_RE, (match) => redactUrl(match, maxLen));
  text = text.replace(PROTO_REL_URL_RE, (_, pre, url) => `${pre}${redactUrl(url, maxLen)}`);
  text = text.replace(REL_URL_WITH_QF_RE, (_, pre, url) => `${pre}${redactUrl(url, maxLen)}`);
  text = text.replace(BARE_QF_RE, (_, pre, qf) => (qf.includes('=') || /[A-Za-z0-9_-]{8,}/.test(qf) ? `${pre}${REDACTED}` : `${pre}${qf}`));
  text = text.replace(AUTH_SCHEME_RE, `$1 ${REDACTED}`);
  text = text.replace(JWT_RE, REDACTED);
  text = text.replace(KNOWN_TOKEN_RE, REDACTED);
  text = text.replace(LABELED_SECRET_RE, `$1$2$3${REDACTED}`);
  text = redactCards(text);
  if (secretValues) text = redactRemembered(text, secretValues);
  return clip(text, maxLen);
}

/**
 * Formats CDP `Runtime.consoleAPICalled` arguments safely: keeps primitive strings/numbers/booleans and Error
 * descriptions, never DOM node values/HTML or arbitrary object property previews that could carry field values.
 */
export function formatConsoleArgs(args, secretValues = null) {
  if (!Array.isArray(args) || args.length === 0) return '';
  const parts = [];
  for (const arg of args.slice(0, 8)) {
    if (!arg || typeof arg !== 'object') continue;
    if (arg.type === 'string' || arg.type === 'number' || arg.type === 'boolean') {
      parts.push(String(arg.value ?? arg.description ?? ''));
    } else if (arg.type === 'undefined' || arg.subtype === 'null') {
      parts.push(arg.subtype === 'null' ? 'null' : 'undefined');
    } else if (arg.subtype === 'error') {
      parts.push(String(arg.description ?? 'Error').split('\n')[0]);
    } else if (arg.subtype === 'node') {
      parts.push('[DOMNode]');
    } else if (arg.type === 'object') {
      parts.push(`[${String(arg.className || 'Object').slice(0, 30)}]`);
    } else if (arg.description) {
      parts.push(String(arg.description));
    }
  }
  return redactText(parts.join(' '), MAX_TEXT, secretValues);
}

/* ------------------------------ copied-secret echo redaction ------------------------------ */

export const MASK_ONLY_RE = /^[\u2022\u25cf\u25cb*\s]+$/;
export const MAX_WALK_SECRETS = 64;
const SEP_NO_HYPHEN_RE = /^[\s\u00a0\u200b-\u200d\u2060\ufeff\u00ad]$/;
const SEP_WITH_HYPHEN_RE = /^[\s\u00a0\u200b-\u200d\u2060\ufeff\u00ad-]$/;
const ALNUM_RE = /^[A-Za-z0-9]$/;
const DIGIT_RE = /^\d$/;
const MAX_SEP_GAP = 3;
const B64_SEG_RE = /[A-Za-z0-9+_-]{4,}={0,2}/g;
const B64_STD_RE = /[A-Za-z0-9+/_-]{4,}={0,2}/g;
const HEX_TOK_RE = /[0-9a-fA-F]{6,}/g;
const UTF8_ENC = new TextEncoder();
const UTF8_DEC = new TextDecoder('utf-8', { fatal: false });
const UTF8_DEC_STRICT = new TextDecoder('utf-8', { fatal: true });

const HTML_ENTITIES = Object.freeze({
  amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ', plus: '+', sol: '/', equals: '=',
  colon: ':', num: '#', percnt: '%', commat: '@', lowbar: '_', hyphen: '-', dash: '-', excl: '!',
  quest: '?', ast: '*', period: '.', comma: ',', semi: ';', lpar: '(', rpar: ')', lsqb: '[',
  rsqb: ']', lcub: '{', rcub: '}', dollar: '$', bsol: '\\', hat: '^', tilde: '~', grave: '`', verbar: '|',
});

/** Remembers a confirmed secret value for the walk's lifetime (in memory only, capped at MAX_WALK_SECRETS; never evicts, returns 'full' on overflow or overlength). */
export function rememberSecret(store, raw) {
  if (!store || typeof raw !== 'string') return false;
  const v = raw.replace(/\s+/g, ' ').trim();
  if (v.length < 3 || MASK_ONLY_RE.test(v)) return false;
  if (v.length > 2048) return 'full';
  if (store.has(v)) return false;
  if (store.size >= MAX_WALK_SECRETS) return 'full';
  store.add(v);
  return true;
}

function stripSeparators(s, withHyphen) {
  return s.replace(withHyphen ? /[\s\u00a0\u200b-\u200d\u2060\ufeff\u00ad-]+/g : /[\s\u00a0\u200b-\u200d\u2060\ufeff\u00ad]+/g, '');
}

function utf8ToBase64(s) {
  const bytes = UTF8_ENC.encode(s);
  let bin = '';
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(bin);
}

function decodeBase64Utf8(token) {
  if (token.length > 2048) return null;
  const norm = token.replace(/-/g, '+').replace(/_/g, '/');
  const unpadded = norm.replace(/=+$/, '');
  if (unpadded.length < 4 || unpadded.length % 4 === 1) return null;
  const padded = unpadded + '='.repeat((4 - (unpadded.length % 4)) % 4);
  let bin;
  try {
    bin = atob(padded);
  } catch {
    return null;
  }
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return UTF8_DEC.decode(bytes);
}

function decodeHexUtf8(token) {
  if (token.length < 6 || token.length > 2048 || token.length % 2 !== 0) return null;
  const bytes = new Uint8Array(token.length / 2);
  for (let i = 0; i < bytes.length; i++) bytes[i] = parseInt(token.slice(i * 2, i * 2 + 2), 16);
  try {
    return UTF8_DEC_STRICT.decode(bytes);
  } catch {
    return null;
  }
}

function foldLowerWithMap(text) {
  let lower = '';
  const starts = [];
  const ends = [];
  for (let i = 0; i < text.length;) {
    const cp = text.codePointAt(i);
    const step = cp > 0xffff ? 2 : 1;
    const folded = text.slice(i, i + step).toLowerCase().replace(/ς/g, 'σ');
    lower += folded;
    for (let k = 0; k < folded.length; k++) {
      starts.push(i);
      ends.push(i + step);
    }
    i += step;
  }
  return { lower, starts, ends };
}

function composeMap(prevMap, nextMap) {
  return nextMap.map(({ start, end }) => ({ start: prevMap[start].start, end: prevMap[end - 1].end }));
}

function decodePercentOnce(text, plusAsSpace) {
  let out = '';
  const map = [];
  let changed = false;
  for (let i = 0; i < text.length;) {
    if (text[i] === '%' && i + 2 < text.length && /^[0-9a-fA-F]{2}$/.test(text.slice(i + 1, i + 3))) {
      const bytes = [];
      const spans = [];
      while (i + 2 < text.length && text[i] === '%' && /^[0-9a-fA-F]{2}$/.test(text.slice(i + 1, i + 3))) {
        bytes.push(parseInt(text.slice(i + 1, i + 3), 16));
        spans.push([i, i + 3]);
        i += 3;
      }
      for (let b = 0; b < bytes.length;) {
        const first = bytes[b];
        let need = 1;
        if (first < 0x80) need = 1;
        else if ((first & 0xe0) === 0xc0) need = 2;
        else if ((first & 0xf0) === 0xe0) need = 3;
        else if ((first & 0xf8) === 0xf0) need = 4;
        else need = 0;
        let decoded = null;
        if (need > 0 && b + need <= bytes.length) {
          try {
            decoded = UTF8_DEC_STRICT.decode(new Uint8Array(bytes.slice(b, b + need)));
          } catch {
            decoded = null;
          }
        }
        if (decoded !== null) {
          changed = true;
          const start = spans[b][0];
          const end = spans[b + need - 1][1];
          for (let u = 0; u < decoded.length; u++) map.push({ start, end });
          out += decoded;
          b += need;
        } else {
          const [start, end] = spans[b];
          for (let k = start; k < end; k++) { out += text[k]; map.push({ start: k, end: k + 1 }); }
          b += 1;
        }
      }
      continue;
    }
    if (plusAsSpace && text[i] === '+') {
      changed = true;
      out += ' ';
      map.push({ start: i, end: i + 1 });
      i += 1;
      continue;
    }
    out += text[i];
    map.push({ start: i, end: i + 1 });
    i += 1;
  }
  return changed ? { text: out, map } : null;
}

function decodeEntitiesOnce(text) {
  let out = '';
  const map = [];
  let changed = false;
  for (let i = 0; i < text.length;) {
    if (text[i] === '&') {
      const rest = text.slice(i, i + 20);
      let decoded = null;
      let consumed = 0;
      const dec = /^&#([0-9]{1,7});?/.exec(rest);
      const hex = !dec ? /^&#[xX]([0-9a-fA-F]{1,6});?/.exec(rest) : null;
      const named = !dec && !hex ? /^&([A-Za-z][A-Za-z0-9]{1,15});/.exec(rest) : null;
      if (dec) {
        const cp = parseInt(dec[1], 10);
        if (cp > 0 && cp <= 0x10ffff) { decoded = String.fromCodePoint(cp); consumed = dec[0].length; }
      } else if (hex) {
        const cp = parseInt(hex[1], 16);
        if (cp > 0 && cp <= 0x10ffff) { decoded = String.fromCodePoint(cp); consumed = hex[0].length; }
      } else if (named) {
        const hit = HTML_ENTITIES[named[1]] ?? HTML_ENTITIES[named[1].toLowerCase()];
        if (hit !== undefined) { decoded = hit; consumed = named[0].length; }
      }
      if (decoded !== null) {
        changed = true;
        for (let u = 0; u < decoded.length; u++) map.push({ start: i, end: i + consumed });
        out += decoded;
        i += consumed;
        continue;
      }
    }
    out += text[i];
    map.push({ start: i, end: i + 1 });
    i += 1;
  }
  return changed ? { text: out, map } : null;
}

function checkBoundary(text, start, end, numeric, needle) {
  if (numeric) {
    if (start > 0 && DIGIT_RE.test(text[start - 1])) return false;
    if (end < text.length && DIGIT_RE.test(text[end])) return false;
    return true;
  }
  if (start > 0 && ALNUM_RE.test(needle[0]) && ALNUM_RE.test(text[start - 1])) return false;
  if (end < text.length && ALNUM_RE.test(needle[needle.length - 1]) && ALNUM_RE.test(text[end])) return false;
  return true;
}

function mergeSpans(raw) {
  if (!raw.length) return [];
  raw.sort((a, b) => a.start - b.start || b.end - a.end);
  const merged = [];
  for (const s of raw) {
    const prev = merged[merged.length - 1];
    if (!prev || s.start >= prev.end) merged.push({ ...s });
    else if (s.end > prev.end) { prev.end = s.end; if (s.label === '(hidden)') prev.label = '(hidden)'; }
  }
  return merged;
}

/**
 * Compiles a linear-time matcher for remembered secret values covering exact, case-insensitive,
 * whitespace/zero-width/hyphen-split, URL-encoded, HTML-entity-encoded, base64/base64url, and hex forms.
 */
export function compileSecretMatcher(values) {
  const unique = [...new Set([...(values ?? [])].map((v) => String(v ?? '').replace(/\s+/g, ' ').trim()).filter((v) => v.length >= 3 && !MASK_ONLY_RE.test(v)))].sort((a, b) => b.length - a.length);
  if (!unique.length) return { empty: true, matchSpans: () => [], redact: (t) => t };
  const entries = unique.map((raw) => {
    const compactNum = stripSeparators(raw, true);
    const isNumeric = compactNum.length >= 3 && compactNum.length <= 32 && /^\d+$/.test(compactNum);
    const lower = foldLowerWithMap(raw).lower;
    const compact = foldLowerWithMap(stripSeparators(raw, false)).lower;
    const label = isNumeric ? '(number hidden)' : '(hidden)';
    const b64Set = new Set();
    for (const base of isNumeric && compactNum !== raw ? [raw, compactNum] : [raw]) {
      const std = utf8ToBase64(base).replace(/=+$/, '');
      const url = std.replace(/\+/g, '-').replace(/\//g, '_');
      if (std.length >= 4) b64Set.add(std);
      if (url.length >= 4) b64Set.add(url);
    }
    return { raw, lower, isNumeric, compactNum, compact, label, b64: [...b64Set] };
  });

  const scanDirect = (text, minLen = 3) => {
    const spans = [];
    if (!text) return spans;
    const { lower, starts: lowerStarts, ends: lowerEnds } = foldLowerWithMap(text);
    let normStr = null;
    let normStarts = null;
    let normEnds = null;
    let caseStr = null;
    let caseIdx = null;
    const ensureNorm = () => {
      if (normStr !== null) return;
      normStr = '';
      normStarts = [];
      normEnds = [];
      caseStr = '';
      caseIdx = [];
      for (let i = 0; i < text.length;) {
        const cp = text.codePointAt(i);
        const step = cp > 0xffff ? 2 : 1;
        const unit = text.slice(i, i + step);
        if (step === 1 && SEP_NO_HYPHEN_RE.test(unit)) { i += 1; continue; }
        const folded = unit.toLowerCase().replace(/ς/g, 'σ');
        normStr += folded;
        for (let k = 0; k < folded.length; k++) { normStarts.push(i); normEnds.push(i + step); }
        for (let k = 0; k < step; k++) { caseStr += text[i + k]; caseIdx.push(i + k); }
        i += step;
      }
    };

    for (const e of entries) {
      if (e.raw.length < minLen) continue;
      if (e.isNumeric) {
        const digits = e.compactNum;
        for (let i = 0; i < text.length; i++) {
          if (text[i] !== digits[0]) continue;
          let pos = i + 1;
          let d = 1;
          while (d < digits.length && pos < text.length) {
            let sep = 0;
            while (pos < text.length && sep < MAX_SEP_GAP && SEP_WITH_HYPHEN_RE.test(text[pos])) { pos += 1; sep += 1; }
            if (pos >= text.length || text[pos] !== digits[d]) break;
            pos += 1;
            d += 1;
          }
          if (d === digits.length) {
            if (digits.length === 3 && !checkBoundary(text, i, pos, true, digits)) continue;
            spans.push({ start: i, end: pos, label: e.label });
          }
        }
      } else {
        for (let at = lower.indexOf(e.lower); at !== -1; at = lower.indexOf(e.lower, at + e.lower.length)) {
          const start = lowerStarts[at];
          const end = lowerEnds[at + e.lower.length - 1];
          if (e.lower.length === 3 && !checkBoundary(text, start, end, false, e.lower)) continue;
          spans.push({ start, end, label: e.label });
        }
        if (e.compact.length >= 3) {
          ensureNorm();
          for (let at = normStr.indexOf(e.compact); at !== -1; at = normStr.indexOf(e.compact, at + 1)) {
            let ok = true;
            for (let k = 1; k < e.compact.length; k++) {
              if (normStarts[at + k] - normEnds[at + k - 1] > MAX_SEP_GAP) { ok = false; break; }
            }
            if (!ok) continue;
            const start = normStarts[at];
            const end = normEnds[at + e.compact.length - 1];
            const slice = text.slice(start, end);
            const insertedSpace = foldLowerWithMap(slice).lower !== e.lower && /\s/.test(slice);
            if ((e.compact.length === 3 || insertedSpace) && !checkBoundary(text, start, end, false, e.compact)) continue;
            spans.push({ start, end, label: e.label });
          }
        }
      }
      // Precomputed base64 / base64url forms (also catches whitespace-split base64 like "MTIz NDU2").
      if (e.b64.length) {
        ensureNorm();
        for (const b64 of e.b64) {
          for (let at = caseStr.indexOf(b64); at !== -1; at = caseStr.indexOf(b64, at + 1)) {
            let ok = true;
            for (let k = 1; k < b64.length; k++) {
              if (caseIdx[at + k] - caseIdx[at + k - 1] - 1 > MAX_SEP_GAP) { ok = false; break; }
            }
            if (!ok) continue;
            const start = caseIdx[at];
            let end = caseIdx[at + b64.length - 1] + 1;
            let eq = 0;
            while (eq < 2 && end < text.length && text[end] === '=') { end += 1; eq += 1; }
            if (b64.length <= 4 && !checkBoundary(text, start, end, false, b64)) continue;
            spans.push({ start, end, label: e.label });
          }
        }
      }
    }
    return spans;
  };

  const scanTokens = (text) => {
    const spans = [];
    if (!text || text.length < 4) return spans;
    const seen = new Set();
    const checkB64 = (re) => {
      re.lastIndex = 0;
      for (const m of text.matchAll(re)) {
        const key = `${m.index}:${m[0].length}`;
        if (seen.has(key)) continue;
        seen.add(key);
        const decoded = decodeBase64Utf8(m[0]);
        if (!decoded) continue;
        let inner = scanDirect(decoded);
        if (!inner.length && decoded.includes('%')) {
          const pct = decodePercentOnce(decoded, false);
          if (pct) inner = scanDirect(pct.text);
        }
        if (!inner.length && decoded.includes('+')) {
          const pct = decodePercentOnce(decoded, true);
          if (pct) inner = scanDirect(pct.text);
        }
        if (inner.length) {
          const label = inner.some((s) => s.label === '(hidden)') ? '(hidden)' : '(number hidden)';
          spans.push({ start: m.index, end: m.index + m[0].length, label });
        }
      }
    };
    checkB64(B64_SEG_RE);
    if (text.includes('/')) checkB64(B64_STD_RE);
    if (text.length >= 6) {
      HEX_TOK_RE.lastIndex = 0;
      for (const m of text.matchAll(HEX_TOK_RE)) {
        const decoded = decodeHexUtf8(m[0]);
        if (!decoded) continue;
        const inner = scanDirect(decoded, 3);
        if (inner.length) {
          const label = inner.some((s) => s.label === '(hidden)') ? '(hidden)' : '(number hidden)';
          spans.push({ start: m.index, end: m.index + m[0].length, label });
        }
      }
    }
    return spans;
  };

  const pushMapped = (out, decodedText, map, includeHexB64 = true) => {
    for (const s of scanDirect(decodedText)) {
      out.push({ start: map[s.start].start, end: map[s.end - 1].end, label: s.label });
    }
    if (includeHexB64) {
      for (const s of scanTokens(decodedText)) {
        out.push({ start: map[s.start].start, end: map[s.end - 1].end, label: s.label });
      }
    }
  };

  const matchSpans = (text) => {
    if (typeof text !== 'string' || !text) return [];
    const raw = [...scanDirect(text), ...scanTokens(text)];
    if (text.includes('%') || text.includes('+')) {
      for (const plusAsSpace of text.includes('+') ? [false, true] : [false]) {
        const r1 = decodePercentOnce(text, plusAsSpace);
        if (!r1) continue;
        pushMapped(raw, r1.text, r1.map);
        if (r1.text.includes('%')) {
          const r2 = decodePercentOnce(r1.text, plusAsSpace);
          if (r2) pushMapped(raw, r2.text, composeMap(r1.map, r2.map));
        }
      }
    }
    if (text.includes('&')) {
      const e1 = decodeEntitiesOnce(text);
      if (e1) {
        pushMapped(raw, e1.text, e1.map);
        if (e1.text.includes('%')) {
          const ep = decodePercentOnce(e1.text, false);
          if (ep) pushMapped(raw, ep.text, composeMap(e1.map, ep.map));
        }
        if (e1.text.includes('&')) {
          const e2 = decodeEntitiesOnce(e1.text);
          if (e2) pushMapped(raw, e2.text, composeMap(e1.map, e2.map));
        }
      }
    }
    return mergeSpans(raw);
  };

  const redact = (text) => {
    if (typeof text !== 'string' || !text) return text;
    const spans = matchSpans(text);
    if (!spans.length) return text;
    let out = '', at = 0;
    for (const s of spans) { out += text.slice(at, s.start) + s.label; at = s.end; }
    return out + text.slice(at);
  };

  return { empty: false, matchSpans, redact };
}

/** Redacts any remembered walk secret values (plain, split, or encoded) from a string. */
export function redactRemembered(text, secretValues) {
  if (typeof text !== 'string' || !text || !secretValues) return text;
  if (typeof secretValues.redact === 'function') return secretValues.redact(text);
  const matcher = compileSecretMatcher(secretValues);
  return matcher.empty ? text : matcher.redact(text);
}
