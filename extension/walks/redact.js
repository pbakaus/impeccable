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
// A typed value may itself be a label ("password"), which reads "(hidden)" by the time this runs.
const HIDDEN_LABEL_RE = /(\(hidden\)[\w-]*)(["']?)\s*([:=])\s*("[^"]*"|'[^']*'|\[redacted\]|[^\s,;}\]]+)/g;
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
  if (secretValues) text = text.replace(HIDDEN_LABEL_RE, `$1$2$3${REDACTED}`);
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

/**
 * Finds remembered secret values in text: the value itself in any letter case, and a number however it is spaced or
 * hyphenated, as cards and codes are shown. It does not look for encoded or disguised copies.
 * `coverEchoes` in driver.js carries the same rules, since it runs inside the page.
 */
export function compileSecretMatcher(values) {
  // Text without its spaces (for a number, its hyphens too) and in one letter case, with where each character stood.
  // Lower, upper, lower: letters whose other case is longer (\u00df and SS, \u0130) come out the same either way.
  const squeeze = (text, drop) => {
    const from = [], to = [], gaps = [];
    let out = '', i = 0, gap = 0;
    for (const c of text) {
      if (drop.test(c)) gap += 1;
      else {
        const same = c.toLowerCase().toUpperCase().toLowerCase();
        out += same;
        for (let k = 0; k < same.length; k++) { from.push(i); to.push(i + c.length); gaps.push(gap); }
      }
      i += c.length;
    }
    return { out, from, to, gaps };
  };
  const SPACE = /\s/, SPACE_OR_HYPHEN = /[\s-]/;
  const known = [...new Set([...(values ?? [])].map((v) => String(v ?? '').replace(/\s+/g, ' ').trim()))].filter((v) => v.length >= 3 && !MASK_ONLY_RE.test(v)).map((v) => {
    const digits = v.replace(/[\s-]/g, '');
    const number = digits.length >= 3 && digits.length <= 32 && /^\d+$/.test(digits);
    const find = number ? digits : squeeze(v, SPACE).out;
    return { find, number, short: find.length <= 3, tiny: find.length < 3, spaced: SPACE.test(v), letter: number ? /\d/ : /[\p{L}\p{N}]/u };
  });

  const matchSpans = (text) => {
    if (typeof text !== 'string' || !text || !known.length) return [];
    const inWord = (i, letter) => i > 0 && i < text.length && letter.test(text[i - 1]) && letter.test(text[i]);
    const words = squeeze(text, SPACE), numbers = known.some((k) => k.number) ? squeeze(text, SPACE_OR_HYPHEN) : words;
    const spans = [];
    for (const { find, number, short, tiny, spaced, letter } of known) {
      const { out, from, to, gaps } = number ? numbers : words;
      for (let k = out.indexOf(find); k >= 0; k = out.indexOf(find, k + 1)) {
        const last = k + find.length - 1, start = from[k], end = to[last];
        // Three characters turn up inside ordinary words and longer numbers, and so do letters read across a space
        // ("cat sat" holds "cats"), so these must stand alone.
        const alone = short || (!number && !spaced && gaps[k] !== gaps[last]);
        // "s k" is not "sk": with under three letters, the space is part of what was typed.
        if (tiny && gaps[k] === gaps[last]) continue;
        if (!alone || (!inWord(start, letter) && !inWord(end, letter))) spans.push({ start, end, label: number ? '(number hidden)' : '(hidden)' });
      }
    }
    const merged = [];
    for (const s of spans.sort((a, b) => a.start - b.start || b.end - a.end)) {
      const prev = merged[merged.length - 1];
      if (!prev || s.start >= prev.end) merged.push(s);
      else if (s.end > prev.end) { prev.end = s.end; if (s.label === '(hidden)') prev.label = '(hidden)'; }
    }
    return merged;
  };

  const redact = (text) => {
    let out = '', at = 0;
    for (const s of matchSpans(text)) { out += text.slice(at, s.start) + s.label; at = s.end; }
    return at ? out + text.slice(at) : text;
  };

  return { empty: !known.length, matchSpans, redact };
}

/** Redacts any remembered walk secret values from a string. */
export function redactRemembered(text, secretValues) {
  if (typeof text !== 'string' || !text || !secretValues) return text;
  if (typeof secretValues.redact === 'function') return secretValues.redact(text);
  const matcher = compileSecretMatcher(secretValues);
  return matcher.empty ? text : matcher.redact(text);
}
