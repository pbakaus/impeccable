#!/usr/bin/env node
/**
 * Release notes parser and changelog.astro updater.
 *
 * Parses short, user-facing Markdown release notes (from a `vX.Y.Z` annotated
 * tag message or workflow_dispatch input) and renders/inserts a matching
 * `<article id="vX.Y.Z">` entry into impeccable-site's `site/pages/changelog.astro`.
 *
 * Expected Markdown shape:
 *
 *   [Optional heading: `# ...` or `Impeccable X.Y.Z` or `vX.Y.Z`]
 *
 *   One-sentence lead summary of the release.
 *
 *   - **Short headline.** Details with `inline code` or [a link](https://...).
 *   - **Second change.** More details.
 *
 *   [Optional trailing trailer: `Ticket: REN-1234`]
 */

import path from 'node:path';
import { fileURLToPath } from 'node:url';

const VERSION_RE = /^\d+\.\d+\.\d+$/;
const TICKET_TRAILER_RE = /^Ticket:\s*(REN-\d+)\s*$/i;
const HEADING_RE = /^(?:#{1,3}\s+.+|(?:Impeccable\s+)?v?\d+\.\d+\.\d+(?:\s*\([^)]*\))?)$/i;
const BULLET_RE = /^[-*]\s+\*\*([^*\n]+?)\*\*(?:\s+(.*))?$/;
const INTERNAL_ID_RE = /\bREN-\d+\b/;

const MONTHS = [
  'January', 'February', 'March', 'April', 'May', 'June',
  'July', 'August', 'September', 'October', 'November', 'December',
];

export function escapeHtml(text) {
  return String(text)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
    .replace(/\{/g, '&#123;')
    .replace(/\}/g, '&#125;');
}

/** Decode HTML numeric character references so obfuscated IDs cannot slip past filters. */
function decodeNumericEntities(text) {
  return String(text)
    .replace(/&#(\d+);?/g, (_, n) => {
      const code = Number.parseInt(n, 10);
      return Number.isFinite(code) && code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : '';
    })
    .replace(/&#x([0-9a-f]+);?/gi, (_, h) => {
      const code = Number.parseInt(h, 16);
      return Number.isFinite(code) && code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : '';
    });
}

function hasInternalId(text) {
  return INTERNAL_ID_RE.test(text) || INTERNAL_ID_RE.test(decodeNumericEntities(text));
}

/** Reject raw HTML tags outside inline backtick code spans. */
function assertNoRawHtml(text, where) {
  const withoutCode = text.replace(/`[^`\n]+`/g, '');
  if (/<\/?[A-Za-z][^>\n]*>/.test(withoutCode)) {
    throw new Error(`release notes ${where} must not contain raw HTML tags`);
  }
}

/** Render safe inline Markdown (`code` and https:// links) to escaped HTML. */
export function renderInlineMarkdown(text) {
  const parts = [];
  // Tokenize inline code spans first so brackets/parens inside code stay literal.
  const codeRe = /`([^`\n]+)`/g;
  let last = 0;
  let m;
  while ((m = codeRe.exec(text)) !== null) {
    if (m.index > last) parts.push(renderLinks(text.slice(last, m.index)));
    parts.push(`<code>${escapeHtml(m[1])}</code>`);
    last = m.index + m[0].length;
  }
  if (last < text.length) parts.push(renderLinks(text.slice(last)));
  return parts.join('');
}

function renderLinks(segment) {
  const linkRe = /\[([^\]\n]+)\]\((https:\/\/[^\s)]+)\)/g;
  let out = '';
  let last = 0;
  let m;
  while ((m = linkRe.exec(segment)) !== null) {
    if (m.index > last) out += escapeHtml(segment.slice(last, m.index));
    out += `<a href="${escapeHtml(m[2])}">${escapeHtml(m[1])}</a>`;
    last = m.index + m[0].length;
  }
  if (last < segment.length) out += escapeHtml(segment.slice(last));
  return out;
}

/**
 * Parse Markdown release notes into `{ lead, items: [{ title, body }], ticket }`.
 * Rejects empty notes, missing lead, missing bullets, raw HTML, and internal
 * Linear IDs in user-facing copy (while extracting an optional `Ticket: REN-N`
 * trailer for private bot PRs).
 */
export function parseReleaseNotes(markdown) {
  if (typeof markdown !== 'string' || !markdown.trim()) {
    throw new Error('release notes are empty (provide a lead sentence and at least one "- **Headline.** Details" bullet)');
  }
  const rawLines = markdown.replace(/\r\n?/g, '\n').split('\n');
  let ticket = null;
  while (rawLines.length && !rawLines.at(-1).trim()) rawLines.pop();
  while (rawLines.length && TICKET_TRAILER_RE.test(rawLines.at(-1).trim())) {
    const m = rawLines.pop().trim().match(TICKET_TRAILER_RE);
    if (!ticket) ticket = m[1].toUpperCase();
    while (rawLines.length && !rawLines.at(-1).trim()) rawLines.pop();
  }
  while (rawLines.length && !rawLines[0].trim()) rawLines.shift();
  if (rawLines.length && HEADING_RE.test(rawLines[0].trim())) {
    rawLines.shift();
    while (rawLines.length && !rawLines[0].trim()) rawLines.shift();
  }

  const leadLines = [];
  const items = [];
  let inBullets = false;
  for (const rawLine of rawLines) {
    const line = rawLine.trim();
    if (!line) {
      if (leadLines.length && !inBullets) inBullets = true;
      continue;
    }
    const bullet = line.match(BULLET_RE);
    if (bullet) {
      inBullets = true;
      const title = bullet[1].trim();
      const body = (bullet[2] ?? '').trim();
      if (!title) throw new Error('release note bullet has an empty **headline**');
      items.push({ title, body });
      continue;
    }
    if (/^[-*]\s+/.test(line)) {
      throw new Error(`release note bullet must start with "- **Headline.** Details": ${line}`);
    }
    if (!inBullets) {
      leadLines.push(line);
    } else if (items.length > 0) {
      items[items.length - 1].body = items[items.length - 1].body
        ? `${items[items.length - 1].body} ${line}`
        : line;
    } else {
      throw new Error(`unexpected line before first bullet: ${line}`);
    }
  }

  const lead = leadLines.join(' ').replace(/\s+/g, ' ').trim();
  if (!lead) throw new Error('release notes must start with a short lead sentence before the bullets');
  if (lead.length > 300) throw new Error(`release notes lead is ${lead.length} chars (max 300)`);
  if (!items.length) throw new Error('release notes must include at least one "- **Headline.** Details" bullet');

  assertNoRawHtml(lead, 'lead');
  if (hasInternalId(lead)) throw new Error('release notes lead must not contain internal ticket IDs (REN-*)');
  for (let i = 0; i < items.length; i++) {
    assertNoRawHtml(items[i].title, `bullet ${i + 1} title`);
    assertNoRawHtml(items[i].body, `bullet ${i + 1} body`);
    if (hasInternalId(items[i].title) || hasInternalId(items[i].body)) {
      throw new Error(`release notes bullet ${i + 1} must not contain internal ticket IDs (REN-*)`);
    }
    if (!items[i].body) throw new Error(`release notes bullet ${i + 1} ("${items[i].title}") needs body text after the bold headline`);
  }
  return { lead, items, ticket };
}

/** One rendered item per line, for `prelaunchCopyGate`. */
export function plainTextForGate(parsed) {
  const stripMd = (s) => s
    .replace(/`([^`\n]+)`/g, '$1')
    .replace(/\[([^\]\n]+)\]\(https:\/\/[^\s)]+\)/g, '$1')
    .replace(/\s+/g, ' ')
    .trim();
  return [
    stripMd(parsed.lead),
    ...parsed.items.map((item) => `${stripMd(item.title)} ${stripMd(item.body)}`.trim()),
  ].join('\n');
}

/** Format a UTC date as `Month D, YYYY` (e.g. `December 26, 2026`). */
export function formatChangelogDate(date = new Date()) {
  const d = date instanceof Date ? date : new Date(date);
  if (Number.isNaN(d.getTime())) throw new Error(`invalid changelog date: ${date}`);
  return `${MONTHS[d.getUTCMonth()]} ${d.getUTCDate()}, ${d.getUTCFullYear()}`;
}

/** Render a `<article id="vX.Y.Z" ...>` block matching impeccable-site's changelog.astro. */
export function renderChangelogArticle({ version, date = formatChangelogDate(), lead, items, allowPrelaunch = false }) {
  if (!VERSION_RE.test(version ?? '')) throw new Error(`invalid version: ${version}`);
  const titleAttr = escapeHtml(lead.replace(/`([^`\n]+)`/g, '$1').replace(/\[([^\]\n]+)\]\(https:\/\/[^\s)]+\)/g, '$1'));
  const prelaunchAttr = allowPrelaunch ? ' data-prelaunch-ok' : '';
  const lis = items
    .map(({ title, body }) => `      <li><strong>${renderInlineMarkdown(title)}</strong> ${renderInlineMarkdown(body)}</li>`)
    .join('\n');
  return [
    `  <article id="v${version}"${prelaunchAttr} data-title="${titleAttr}" class="cf-entry">`,
    `    <header class="cf-entry-head"><span class="cf-version">v${version}</span><span class="cf-date">${escapeHtml(date)}</span></header>`,
    `    <p class="cf-entry-lead">${renderInlineMarkdown(lead)}</p>`,
    '    <ul class="cf-items">',
    lis,
    '    </ul>',
    '  </article>',
  ].join('\n');
}

/**
 * Render clean public GitHub Release notes Markdown from parsed notes
 * (stripping any internal `Ticket:` trailer).
 */
export function renderGitHubReleaseNotes(parsed, { version, beta = false } = {}) {
  const lines = [
    parsed.lead,
    '',
    ...parsed.items.map(({ title, body }) => `- **${title}** ${body}`),
    '',
    beta
      ? `Beta install: \`npx impeccable@beta update --channel beta\` · Changelog: https://impeccable.style/changelog/#v${version}`
      : `Install or update: \`npx impeccable@latest\` · Changelog: https://impeccable.style/changelog/#v${version}`,
  ];
  return `${lines.join('\n')}\n`;
}

/**
 * Insert a new `<article id="vX.Y.Z">` entry into `site/pages/changelog.astro`.
 * Idempotent: returns `{ changed: false, text }` if `id="vX.Y.Z"` already exists.
 * Fails closed if `<Changelog>` or an insertion `<article ` anchor is absent.
 */
export function insertChangelogEntry(astroText, { version, date = formatChangelogDate(), lead, items, allowPrelaunch = false }) {
  if (!VERSION_RE.test(version ?? '')) throw new Error(`invalid version: ${version}`);
  const idRe = new RegExp(`<article\\b[^>]*\\bid="v${version.replace(/\./g, '\\.')}"`);
  if (idRe.test(astroText)) {
    return { changed: false, text: astroText };
  }
  const eol = astroText.includes('\r\n') ? '\r\n' : '\n';
  const normalized = astroText.replace(/\r\n/g, '\n');
  const openIdx = normalized.indexOf('<Changelog>');
  if (openIdx === -1) throw new Error('changelog.astro does not contain <Changelog>');
  const anchorRe = /\n[ \t]*<article\b/g;
  anchorRe.lastIndex = openIdx;
  const match = anchorRe.exec(normalized);
  if (!match) throw new Error('changelog.astro has no <article> entry to insert before');

  // Clear any legacy cf-entry--current class/badge on older entries if present.
  let cleaned = normalized
    .replace(/\bcf-entry cf-entry--current\b/g, 'cf-entry')
    .replace(/<span class="cf-current-badge[^"]*">[^<]*<\/span>/g, '');

  const cleanedMatch = (() => {
    const re = /\n[ \t]*<article\b/g;
    re.lastIndex = cleaned.indexOf('<Changelog>');
    return re.exec(cleaned);
  })();
  if (!cleanedMatch) throw new Error('changelog.astro lost its <article> anchor');

  const article = renderChangelogArticle({ version, date, lead, items, allowPrelaunch });
  const insertAt = cleanedMatch.index + 1; // keep preceding newline
  const updated = `${cleaned.slice(0, insertAt)}${article}\n\n${cleaned.slice(insertAt)}`;
  return { changed: true, text: eol === '\r\n' ? updated.replace(/\n/g, '\r\n') : updated };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  if (args[0] === 'parse') {
    const fs = await import('node:fs');
    const input = args[1] ? fs.readFileSync(args[1], 'utf8') : fs.readFileSync(0, 'utf8');
    console.log(JSON.stringify(parseReleaseNotes(input), null, 2));
  } else {
    console.error('usage: release-changelog.mjs parse [file]');
    process.exit(2);
  }
}
