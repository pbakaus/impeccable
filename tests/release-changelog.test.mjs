import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  parseReleaseNotes,
  plainTextForGate,
  formatChangelogDate,
  renderChangelogArticle,
  renderGitHubReleaseNotes,
  insertChangelogEntry,
} from '../scripts/release-changelog.mjs';

const SAMPLE_MD = `Impeccable 4.14.0

Unified release pipeline and sharper alignment checks.

- **One-step releases.** Cuts release overhead with \`release.yml\` and a [guide](https://impeccable.style/docs/).
- **Cleaner captures.** Settles lazy images without mutating \`loading\` attributes (#2252).

Ticket: REN-2897
`;

const SAMPLE_ASTRO = `---
import Changelog from '../components/changelog/Changelog.astro';
---

<Changelog>
  <aside class="cf-rollup" id="month-2026-12" data-title="Monthly" data-period="Nov to Dec">
    <p class="cf-rollup-lead">Rollup lead.</p>
  </aside>
  <article id="v4.13.21" data-title="Earlier." class="cf-entry cf-entry--current">
    <header class="cf-entry-head"><span class="cf-version">v4.13.21</span><span class="cf-current-badge ks-tag">Current</span><span class="cf-date">December 22, 2026</span></header>
    <p class="cf-entry-lead">Earlier.</p>
    <ul class="cf-items">
      <li><strong>Old.</strong> Details.</li>
    </ul>
  </article>
</Changelog>
`;

describe('release-changelog', () => {
  it('parses heading, lead, bullets, inline code/links, and optional Ticket trailer', () => {
    const parsed = parseReleaseNotes(SAMPLE_MD);
    assert.equal(parsed.ticket, 'REN-2897');
    assert.equal(parsed.lead, 'Unified release pipeline and sharper alignment checks.');
    assert.equal(parsed.items.length, 2);
    assert.deepEqual(parsed.items[0], {
      title: 'One-step releases.',
      body: 'Cuts release overhead with `release.yml` and a [guide](https://impeccable.style/docs/).',
    });
    assert.equal(
      plainTextForGate(parsed),
      [
        'Unified release pipeline and sharper alignment checks.',
        'One-step releases. Cuts release overhead with release.yml and a guide.',
        'Cleaner captures. Settles lazy images without mutating loading attributes (#2252).',
      ].join('\n'),
    );
  });

  it('rejects empty notes, missing lead, missing bullets, raw HTML, and internal REN IDs', () => {
    assert.throws(() => parseReleaseNotes(''), /empty/);
    assert.throws(() => parseReleaseNotes('- **Only bullet.** No lead.'), /lead sentence/);
    assert.throws(() => parseReleaseNotes('Only a lead sentence.'), /at least one/);
    assert.throws(() => parseReleaseNotes('Lead.\n\n- Plain bullet without bold.'), /must start with/);
    assert.throws(() => parseReleaseNotes('Lead with <script>alert(1)</script>.\n\n- **A.** B.'), /raw HTML/);
    assert.throws(() => parseReleaseNotes('Lead.\n\n- **A.** Contains <b>html</b>.'), /raw HTML/);
    assert.throws(() => parseReleaseNotes('Fixes REN-1234.\n\n- **A.** B.'), /REN-\*/);
    assert.throws(() => parseReleaseNotes('Lead.\n\n- **A.** See REN-1234.'), /REN-\*/);
    assert.throws(() => parseReleaseNotes('Lead.\n\n- **A.** Fix &#82;EN-1234.'), /REN-\*/);
    assert.throws(() => parseReleaseNotes('Lead.\n\n- **A.** Fix &#x52;EN-1234.'), /REN-\*/);
    assert.throws(() => parseReleaseNotes('Lead.\n\n- **A.** [link](https://example.com/REN-1234).'), /REN-\*/);
    // Angle brackets and Astro expression braces are escaped on render (including inside code spans).
    const withCodeAngle = parseReleaseNotes('Lead {6 * 7}.\n\n- **Tags.** Escapes `<article>` and `{JSON.stringify(process.env)}` in code.');
    const html = renderChangelogArticle({ version: '4.14.0', date: 'December 26, 2026', ...withCodeAngle });
    assert.match(html, /<code>&lt;article&gt;<\/code>/);
    assert.match(html, /<code>&#123;JSON\.stringify\(process\.env\)&#125;<\/code>/);
    assert.match(html, /data-title="Lead &#123;6 \* 7&#125;\."/);
    assert.doesNotMatch(html, /[{}]/);
  });

  it('escapes HTML entities and allows only https:// links', () => {
    const parsed = parseReleaseNotes('A & B "quoted".\n\n- **Safe.** Click [js](javascript:alert(1)) or [ok](https://impeccable.style/x?a=1&b=2).');
    const html = renderChangelogArticle({ version: '4.14.0', date: 'December 26, 2026', ...parsed });
    assert.match(html, /data-title="A &amp; B &quot;quoted&quot;\."/);
    assert.doesNotMatch(html, /href="javascript:/);
    assert.match(html, /<a href="https:\/\/impeccable\.style\/x\?a=1&amp;b=2">ok<\/a>/);
  });

  it('inserts before the first <article> after any rollup, clears legacy current markers, and is idempotent', () => {
    const parsed = parseReleaseNotes(SAMPLE_MD);
    const first = insertChangelogEntry(SAMPLE_ASTRO, {
      version: '4.14.0',
      date: formatChangelogDate('2026-12-26T12:00:00Z'),
      ...parsed,
    });
    assert.equal(first.changed, true);
    assert.ok(first.text.indexOf('</aside>') < first.text.indexOf('<article id="v4.14.0"'));
    assert.ok(first.text.indexOf('<article id="v4.14.0"') < first.text.indexOf('<article id="v4.13.21"'));
    assert.doesNotMatch(first.text, /cf-entry--current|cf-current-badge/);
    assert.match(first.text, /<span class="cf-date">December 26, 2026<\/span>/);
    assert.doesNotMatch(first.text, /REN-2897/);

    const second = insertChangelogEntry(first.text, {
      version: '4.14.0',
      date: 'December 26, 2026',
      ...parsed,
    });
    assert.equal(second.changed, false);
    assert.equal(second.text, first.text);
  });

  it('supports data-prelaunch-ok only when allowPrelaunch is true and renders clean GitHub release notes', () => {
    const parsed = parseReleaseNotes(SAMPLE_MD);
    const withPre = renderChangelogArticle({ version: '4.14.0', date: 'December 26, 2026', ...parsed, allowPrelaunch: true });
    assert.match(withPre, /<article id="v4\.14\.0" data-prelaunch-ok data-title=/);
    const ghNotes = renderGitHubReleaseNotes(parsed, { version: '4.14.0', beta: false });
    assert.match(ghNotes, /Unified release pipeline/);
    assert.match(ghNotes, /- \*\*One-step releases\.\*\*/);
    assert.doesNotMatch(ghNotes, /REN-2897/);
  });
});
