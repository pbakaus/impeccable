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

/** Scrubs embedded URLs (absolute, protocol-relative, relative, and bare query/fragment), headers, tokens, labeled secrets, and card numbers. */
export function redactText(raw, maxLen = MAX_TEXT) {
  if (raw === null || raw === undefined) return '';
  let text = String(raw);
  if (!text.trim()) return '';
  // Scrub full-line Cookie / Set-Cookie / Authorization values before collapsing newlines so values never stop early at ';'.
  text = text.replace(HEADER_SECRET_RE, `$1$2$3${REDACTED}`);
  text = text.replace(/[\r\n\t]+/g, ' ').replace(/\s{2,}/g, ' ').trim();
  if (!text) return '';
  text = text.replace(URL_IN_TEXT_RE, (match) => redactUrl(match, maxLen));
  text = text.replace(PROTO_REL_URL_RE, (_, pre, url) => `${pre}${redactUrl(url, maxLen)}`);
  text = text.replace(REL_URL_WITH_QF_RE, (_, pre, url) => `${pre}${redactUrl(url, maxLen)}`);
  text = text.replace(BARE_QF_RE, (_, pre, qf) => (qf.includes('=') || /[A-Za-z0-9_-]{8,}/.test(qf) ? `${pre}${REDACTED}` : `${pre}${qf}`));
  text = text.replace(AUTH_SCHEME_RE, `$1 ${REDACTED}`);
  text = text.replace(JWT_RE, REDACTED);
  text = text.replace(KNOWN_TOKEN_RE, REDACTED);
  text = text.replace(LABELED_SECRET_RE, `$1$2$3${REDACTED}`);
  text = redactCards(text);
  return clip(text, maxLen);
}

/**
 * Formats CDP `Runtime.consoleAPICalled` arguments safely: keeps primitive strings/numbers/booleans and Error
 * descriptions, never DOM node values/HTML or arbitrary object property previews that could carry field values.
 */
export function formatConsoleArgs(args) {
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
  return redactText(parts.join(' '));
}
