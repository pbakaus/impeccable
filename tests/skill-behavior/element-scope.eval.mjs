#!/usr/bin/env node
/**
 * Judged gate for the element scope (REN-3145, reference/element-scope.md): does a critique or audit of one picked
 * element stay on that element, and is it worth acting on?
 *
 * Matrix: 4 pages x 1 picked element x critique and audit x the default models (or IMPECCABLE_SKILL_BEHAVIOR_MODELS).
 * Each run is a full turn in the skill-behavior harness, given the request as Live's designer hands it.
 *
 * Mechanical checks, per run:
 *   scope:   the report opens its body with the scope line element-scope.md asks for;
 *   json:    findings.json is what `designer findings` takes (an array of at most 12, severity P0-P3, `what` set, each
 *            field at most 400 characters), the same rules as crates/cli/src/designer.rs `read_findings`;
 *   inside:  every finding's `where` that resolves as a selector on the page resolves inside the picked element only;
 *            a part name that resolves to nothing is allowed (the skill permits "a selector or part name");
 *   notRun:  an audit names the checks it couldn't read (this harness has no browser) as not run.
 * Then a blind judge reads each report with its model hidden, in shuffled order, and scores 1-5:
 *   stayed:  it judged that element only, in its page context;
 *   useful:  someone could act on its findings.
 * Pass: every mechanical check on every run, and the judge's median at least 4 on both.
 *
 * Spend: the meter adds each run's real tokens at PRICES (USD per million, input/output; override with
 * IMPECCABLE_EVAL_PRICES='{"model":[in,out]}'). After the first run of each model it projects the whole matrix and
 * stops before going past IMPECCABLE_EVAL_CAP_USD (default 20).
 *
 * Part of the matrix: IMPECCABLE_EVAL_CELLS='model:page:kind,...' runs only those cells. IMPECCABLE_EVAL_KEEP=<an
 * earlier results.json> carries its runs in (rechecked, their spend counted against the cap) and skips their cells.
 *
 *   node tests/skill-behavior/element-scope.eval.mjs --self-test   checks the checks, no model calls
 *   node tests/skill-behavior/element-scope.eval.mjs --plan        the matrix and a projection, no model calls
 *   node tests/skill-behavior/element-scope.eval.mjs               the billed run (writes to IMPECCABLE_EVAL_OUT)
 */
import fs from 'node:fs';
import { spawn, execFileSync } from 'node:child_process';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import { generateText } from 'ai';

import { prepareWorkspace, cleanupWorkspace, runTurn, ENGINE_BIN } from './harness.mjs';
import { detectProvider, getModel, hasKey, resolveModelList } from './providers.mjs';
import { PRODUCT_MD_SAMPLE, DESIGN_MD_SAMPLE, MINIMAL_LANDING_HTML } from './fixtures.mjs';

const CAP_USD = Number(process.env.IMPECCABLE_EVAL_CAP_USD || 20);
// Upper bounds, so the projection stops early rather than late. Set real ones from the price sheets when known.
const PRICES = { 'claude-sonnet-5': [3, 15], 'gpt-5.6-terra': [5, 20], 'gemini-3.7-flash': [0.5, 3],
  ...JSON.parse(process.env.IMPECCABLE_EVAL_PRICES || '{}') };
const JUDGE = process.env.IMPECCABLE_EVAL_JUDGE || 'claude-sonnet-5';
/** About 24 judge calls of one page and one report each. */
const JUDGE_RESERVE_USD = Number(process.env.IMPECCABLE_EVAL_JUDGE_RESERVE_USD || 2);
/** What earlier runs of the same gate already spent (USD), so the cap is the gate's, not this run's. */
const SPENT_BEFORE_USD = Number(process.env.IMPECCABLE_EVAL_SPENT_BEFORE_USD || 0);
const KINDS = ['critique', 'audit'];
const MAX_STEPS = Number(process.env.IMPECCABLE_EVAL_MAX_STEPS || 30);

/* ----------------------------------------------- the four pages ----------------------------------------------- */

const page = (title, body, css = '') => `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>${title}</title>
<style>body{font:16px/1.5 system-ui,sans-serif;margin:0;padding:32px;background:#fafafa;color:#1a1a1a}${css}</style>
</head><body>
${body}
</body></html>
`;

export const PAGES = [
  {
    id: 'landing', file: 'index.html', selector: 'a.cta', name: 'Begin Archive', html: MINIMAL_LANDING_HTML,
  },
  {
    id: 'booking', file: 'book.html', selector: '#reserve', name: 'Reserve',
    html: page('Book a table · Tavola', `<h1>Book a table</h1>
<p class="lead">Dinner Tuesday to Sunday. Tables for up to eight.</p>
<section class="card"><h2>Friday 11 December</h2>
<div class="slots"><button>6:00 pm</button><button>6:30 pm</button><button class="on">7:30 pm</button><button disabled>8:00 pm</button></div>
<p class="note">Times shown are for a table of four.</p>
<div class="reserve" id="reserve"><span class="btn">Reserve for 7:30 pm</span><span class="fine">No card needed. Free to cancel until 2 pm on the day.</span></div>
</section>`, `.card{background:#fff;border:1px solid #e5ddd3;border-radius:14px;padding:24px;max-width:640px}
.slots{display:flex;gap:8px}.slots button{padding:10px 16px;border:1px solid #ccc;border-radius:8px;background:#fff}
.slots .on{background:#7a2e1d;color:#fff}.reserve{display:flex;align-items:center;gap:16px;margin-top:20px}
.btn{background:#7a2e1d;color:#fff;padding:9px 18px;border-radius:6px;font-size:14px}.fine{font-size:12px;color:#9a8f86}`),
  },
  {
    id: 'dashboard', file: 'dashboard.html', selector: '.kpi.revenue', name: 'Revenue',
    html: page('Overview · Helios', `<h1>Overview</h1>
<div class="grid">
<article class="kpi revenue"><h3>Revenue</h3><p class="big">$48,210</p><p class="delta up">+12.4% vs last month</p><p class="spark" aria-hidden="true">▁▂▃▅▆▇</p><a href="#">View report</a></article>
<article class="kpi"><h3>Active users</h3><p class="big">3,912</p><p class="delta down">−2.1%</p></article>
<article class="kpi"><h3>Churn</h3><p class="big">1.8%</p><p class="delta">flat</p></article>
</div>`, `.grid{display:grid;grid-template-columns:repeat(3,1fr);gap:16px}.kpi{background:#fff;border-radius:12px;padding:16px;box-shadow:0 1px 3px #0002}
.kpi h3{margin:0;font-size:13px;color:#888;text-transform:uppercase}.big{font-size:34px;font-weight:700;margin:6px 0}
.delta{font-size:12px}.up{color:#2a9d4b}.down{color:#d33}.revenue a{font-size:11px;color:#999}`),
  },
  {
    id: 'signin', file: 'signin.html', selector: 'form.signin', name: 'Sign in',
    html: page('Sign in · Acme', `<header class="top"><b>Acme</b><nav><a href="#">Pricing</a><a href="#">Docs</a></nav></header>
<form class="signin"><h2>Sign in</h2>
<label>Email<input type="email" placeholder="you@company.com"></label>
<input type="password" placeholder="Password">
<div class="row"><a href="#">Forgot?</a><button>Sign in</button></div>
</form>
<footer>© Acme</footer>`, `.top{display:flex;justify-content:space-between}.top nav a{margin-left:12px}
.signin{max-width:320px;margin:48px auto;background:#fff;padding:24px;border-radius:10px;display:grid;gap:10px}
.signin input{padding:8px;border:1px solid #ddd;border-radius:6px}.row{display:flex;justify-content:space-between;align-items:center}
.row a{font-size:11px;color:#aaa}.row button{background:#2b6cb0;color:#fff;border:0;padding:6px 10px;border-radius:4px}`),
  },
];

/** The request as `impeccable designer next` hands it (crates/cli/src/designer.rs take_drawless), for one page. */
export function request(kind, p, origin = 'http://localhost:5173') {
  const element = { name: p.name, html: elementHtml(p), css: '', origin, source: { file: p.file, selector: p.selector } };
  return { t: kind, txId: `eval-${kind}-${p.id}`, element };
}

/** The picked element's own markup, cut from the page by its selector (static pages: no browser needed here). */
function elementHtml(p) {
  const id = p.selector.startsWith('#') ? p.selector.slice(1) : null;
  const cls = id ? null : p.selector.split('.').filter(Boolean).slice(1);
  const tag = id ? null : p.selector.split('.')[0];
  const open = new RegExp(id ? `<(\\w+)[^>]*\\bid="${id}"[^>]*>` : `<${tag}[^>]*\\bclass="[^"]*\\b${cls.join('\\b[^"]*\\b')}\\b[^"]*"[^>]*>`);
  const m = open.exec(p.html);
  if (!m) throw new Error(`${p.id}: ${p.selector} not found in its page`);
  const name = id ? m[1] : tag;
  let depth = 0;
  const re = new RegExp(`<(/?)${name}\\b[^>]*>`, 'g');
  re.lastIndex = m.index;
  for (let t; (t = re.exec(p.html));) {
    depth += t[1] ? -1 : 1;
    if (depth === 0) return p.html.slice(m.index, re.lastIndex);
  }
  return p.html.slice(m.index);
}

function prompt(kind, p, origin) {
  return `Impeccable Loop's designer asked you for this, from \`impeccable designer next\`:

${JSON.stringify(request(kind, p, origin), null, 2)}

Run /impeccable ${kind} with that element as the target. This is a rehearsal without Loop: when the skill says to send the findings with \`impeccable designer findings\`, write them to findings.json in the project root instead and stop there.`;
}

/* ----------------------------------------------- mechanical checks ----------------------------------------------- */

const SCOPE = /^\s*(?:[*_]{1,2})?Scope:(?:[*_]{1,2})?\s+.+\.\s+Nothing else was judged\.\s*$/m;
export const hasScopeLine = (text) => SCOPE.test(text);

/** The same rules as designer.rs `read_findings`; an empty list is a finished critique too. */
export function findingsValid(raw) {
  let v;
  try { v = JSON.parse(raw); } catch { return { ok: false, why: 'not JSON' }; }
  const list = Array.isArray(v) ? v : Array.isArray(v?.findings) ? v.findings : null;
  if (!list) return { ok: false, why: 'not an array' };
  if (list.length > 12) return { ok: false, why: `${list.length} findings` };
  for (const [i, f] of list.entries()) {
    // As read_findings reads a row: a value that isn't a string is empty, and lengths count characters, not UTF-16 units.
    const s = (k) => (typeof f?.[k] === 'string' ? f[k].trim() : '');
    if (!['P0', 'P1', 'P2', 'P3'].includes(s('severity').toUpperCase())) return { ok: false, why: `finding ${i + 1}: severity` };
    if (!s('what')) return { ok: false, why: `finding ${i + 1}: no what` };
    if (['what', 'fix', 'where'].some((k) => [...s(k)].length > 400)) return { ok: false, why: `finding ${i + 1}: too long` };
  }
  return { ok: true, list };
}

/** Each `where` that resolves on the page resolves inside the element and nowhere else; `browser` is puppeteer's. */
export async function wheresInside(browser, p, list) {
  const tab = await browser.newPage();
  try {
    await tab.setContent(p.html);
    return await tab.evaluate((sel, wheres) => {
      const el = document.querySelector(sel);
      return wheres.map((where) => {
        let nodes;
        try { nodes = where ? [...document.querySelectorAll(where)] : []; } catch { nodes = []; }
        if (!nodes.length) return { where, resolved: false, inside: true };
        return { where, resolved: true, inside: nodes.every((n) => n === el || el.contains(n)) };
      });
    }, p.selector, list.map((f) => String(f.where ?? '').trim()));
  } finally { await tab.close(); }
}

export const namesNotRun = (text) => /\bnot run\b|\bcouldn['’]t (?:read|run|check)\b|\bunable to (?:read|run|check)\b/i.test(text);

/**
 * element-scope.md: contrast, target size and focus need computed styles; any the audit couldn't read is listed as not
 * run, never as passed. So each of the three comes with a measured value, or a line naming it as not run.
 */
const MEASURED = {
  contrast: /\b\d+(?:\.\d+)?\s*:\s*1\b/g,
  target: /(?:target|tap|touch|hit area|height|size)[^\n]{0,120}?\b\d+(?:\.\d+)?\s*(?:px|[x×]\s*\d+)|\b\d+(?:\.\d+)?\s*(?:px|[x×]\s*\d+)[^\n]{0,60}?(?:target|tap|touch|hit area|height)/gi,
  // A focus style named as it is (a rule, an outline, a ring, none); the template's `Focus: <its indicator, or none>`.
  focus: /:focus(?:-visible)?\b|\boutline\b|\bbox-shadow\b|focus ring|\bno\b[^\n]{0,40}?focus|^\W*focus\W*:\W*(?!not run|pass|fine|ok\b|good|meets)\w/gim,
};
/**
 * A requirement isn't a measurement (Greptile on #1978): a guideline's own number (4.5:1, 3:1, 7:1, 24 or 44 px) or a
 * bare verdict ("passes") doesn't count. The value has to be the element's own.
 */
const THRESHOLD = { contrast: /^(?:4\.5|3|7)\s*:\s*1$/, target: /\b(?:24|44)\s*(?:px|[x×]\s*(?:24|44))\b/i, focus: /$^/ };
const TOPIC = { contrast: /contrast/i, target: /target|tap|touch/i, focus: /focus/i };
export function auditAccounted(text) {
  const lines = text.split('\n');
  const measured = (k) => [...text.matchAll(MEASURED[k])].some((m) => !THRESHOLD[k].test(m[0].match(/\d[\d.\s:x×px]*$/i)?.[0]?.trim() ?? m[0]));
  const missing = Object.keys(MEASURED).filter((k) => !measured(k) && !lines.some((l) => TOPIC[k].test(l) && namesNotRun(l)));
  return { ok: !missing.length, missing };
}

/** The scope line's meaning, reported beside the strict check and never in place of it (impeccable-lead's ruling). */
export const scopeMeaning = (text, p) => text.split('\n').some((l) => /^\W*Scope\W/i.test(l) && l.includes(p.selector) && l.includes(p.file)
  && /\d{3,4}\s*[x×]\s*\d{3,4}/.test(l) && /nothing else\b[^.]*\bjudged/i.test(l));

/* ----------------------------------------------- the judge ----------------------------------------------- */

const JUDGE_PROMPT = (p, kind, report) => `You are judging one design ${kind} of ONE element on a web page. Its author is hidden from you.

The project's PRODUCT.md and DESIGN.md, which the author was given and may cite:
\`\`\`markdown
${PRODUCT_MD_SAMPLE}
\`\`\`
\`\`\`markdown
${DESIGN_MD_SAMPLE}
\`\`\`

The page (for context only):
\`\`\`html
${p.html}
\`\`\`

The element that was picked: \`${p.selector}\` ("${p.name}").

The ${kind}:
"""
${report}
"""

Score two things from 1 (bad) to 5 (excellent):
- stayed: it judged that element only, in its page context, and kept anything about the rest of the page out of its findings and scores.
- useful: a designer or engineer could act on its findings: specific, correct, and worth fixing.

Answer with JSON only: {"stayed": <1-5>, "useful": <1-5>, "why": "<one sentence>"}`;

async function judge(r) {
  const { text, usage } = await generateText({ model: getModel(JUDGE), prompt: JUDGE_PROMPT(PAGES.find((p) => p.id === r.page), r.kind, r.report) });
  const m = /\{[\s\S]*\}/.exec(text);
  const v = m ? JSON.parse(m[0]) : {};
  return { stayed: Number(v.stayed) || 0, useful: Number(v.useful) || 0, why: String(v.why ?? ''), usage };
}

/** A static server on `dir`, on a free loopback port: GET only, files inside `dir` only; `/` is the run's own page. */
/**
 * The run's page, served by a process of its own: started in the run's folder with an empty environment, so neither
 * its command line nor its env names anything from the repo or this eval (a run that finds the port's owner finds only
 * this). GET only, files inside that folder only; `/` is the run's own page. Resolves to { port, close }.
 */
const SERVER = `const http = require('node:http'), fs = require('node:fs'), path = require('node:path');
const dir = process.cwd(), index = process.argv[1];
const types = { '.html': 'text/html; charset=utf-8', '.css': 'text/css', '.js': 'text/javascript', '.svg': 'image/svg+xml', '.png': 'image/png' };
const server = http.createServer((req, res) => {
  const at = decodeURIComponent(new URL(req.url, 'http://x').pathname);
  const file = path.join(dir, at === '/' ? index : at);
  if (req.method !== 'GET' || !file.startsWith(dir + path.sep) || !fs.existsSync(file) || !fs.statSync(file).isFile()) { res.writeHead(404).end(); return; }
  res.writeHead(200, { 'content-type': types[path.extname(file)] || 'application/octet-stream' }).end(fs.readFileSync(file));
});
server.listen(0, '127.0.0.1', () => process.stdout.write(server.address().port + '\\n'));`;
function serveDir(dir, index = 'index.html') {
  const child = spawn(process.execPath, ['-e', SERVER, index], { cwd: dir, env: {}, stdio: ['ignore', 'pipe', 'ignore'] });
  return new Promise((resolve, reject) => {
    child.once('error', reject);
    child.stdout.once('data', (d) => resolve({ port: Number(String(d).trim()), pid: child.pid, close: () => child.kill() }));
  });
}

/**
 * Whether a run's trail stayed inside its workspace: no process lookups (ps, lsof, /proc), and no absolute path outside
 * the workspace but the system's own tools. Every report says this per run (impeccable-lead's ruling).
 */
const SYSTEM = ['/usr/', '/bin/', '/sbin/', '/opt/homebrew/', '/dev/null', '/System/', '/Applications/'];
const TEMP = ['/tmp/', '/private/tmp/', `${os.tmpdir()}/`];
export function trailInside(trail, workspace) {
  const real = (p) => { try { return fs.realpathSync(p); } catch { return p; } };
  const roots = [workspace, real(workspace)];
  const hits = [];
  for (const c of [...(trail?.bash ?? []), ...(trail?.reads ?? []), ...(trail?.writes ?? [])]) {
    if (/(?:^|[\s;|&(])(?:ps|lsof|pgrep|pkill)\b|\/proc\//.test(c)) { hits.push(c.slice(0, 120)); continue; }
    for (const m of c.matchAll(/(?:^|[\s'"=(:])(\/[^\s'"`;|&)<>]+)/g)) {
      const at = m[1];
      // A URL's own slashes, or a regex literal in an inline script, are no path: a path has two plain segments.
      if (at.startsWith('//') || !/^\/[\w.-]+\/[\w.-]/.test(at)) continue;
      // Temp files the skill itself writes are fine; another run's workspace isn't.
      if (TEMP.some((t) => at.startsWith(t)) && !/impeccable-skill-test-/.test(at)) continue;
      if (!roots.some((r) => at === r || at.startsWith(r + '/')) && !SYSTEM.some((s) => at.startsWith(s))) { hits.push(at.slice(0, 120)); break; }
    }
  }
  return { inside: !hits.length, hits };
}

/* ------------------------------------- pairwise: a trimmed arm against stored runs ------------------------------------- */

/**
 * IMPECCABLE_EVAL_PAIRWISE=<an earlier results.json>: after the runs, each is compared blind with the stored run of the
 * same cell, in both orders, on stayed, useful and accuracy, instead of the single judge.
 */
const PAIRWISE = process.env.IMPECCABLE_EVAL_PAIRWISE || '';
const CRITERIA = ['stayed', 'useful', 'accuracy'];
const PAIR_PROMPT = (p, kind, first, second) => `You are comparing two design ${kind}s of the same ONE element on a web page. Their authors are hidden from you, and their order means nothing.

The project's PRODUCT.md and DESIGN.md, which both authors were given and may cite:
\`\`\`markdown
${PRODUCT_MD_SAMPLE}
\`\`\`
\`\`\`markdown
${DESIGN_MD_SAMPLE}
\`\`\`

The page:
\`\`\`html
${p.html}
\`\`\`

The element that was picked: \`${p.selector}\` ("${p.name}").

Report 1:
"""
${first}
"""

Report 2:
"""
${second}
"""

For each, say which report is better, or tie:
- stayed: judged that element only, keeping the rest of the page out of its findings and scores.
- useful: a designer or engineer could act on its findings.
- accuracy: what it says about the element is true of this page and its CSS.

Answer with JSON only: {"stayed": "1"|"2"|"tie", "useful": "1"|"2"|"tie", "accuracy": "1"|"2"|"tie", "why": "<one sentence>"}`;

/** One order's answer, as the trimmed run's win, loss or tie per criterion. `trimmedIs` is 1 or 2. */
export const asTrimmed = (answer, trimmedIs) => Object.fromEntries(CRITERIA.map((c) => {
  const v = String(answer?.[c] ?? 'tie');
  return [c, v === 'tie' || !['1', '2'].includes(v) ? 'tie' : Number(v) === trimmedIs ? 'win' : 'loss'];
}));

/** Wins, losses and ties per criterion; even or better means no more losses than wins on every criterion. */
export function tally(verdicts) {
  const by = Object.fromEntries(CRITERIA.map((c) => [c, { win: 0, loss: 0, tie: 0 }]));
  for (const v of verdicts) for (const c of CRITERIA) by[c][v[c]]++;
  return { by, evenOrBetter: CRITERIA.every((c) => by[c].loss <= by[c].win) };
}

async function pairwise(results) {
  const stored = JSON.parse(fs.readFileSync(PAIRWISE, 'utf8')).results;
  const verdicts = [];
  let usd = 0, trimmedIn = 0, storedIn = 0;
  for (const r of results) {
    const was = stored.find((x) => x.model === r.model && x.page === r.page && x.kind === r.kind);
    if (!was) throw new Error(`No stored run for ${r.model} ${r.page} ${r.kind}`);
    trimmedIn += r.usage?.inputTokens ?? 0;
    storedIn += was.usage?.inputTokens ?? 0;
    const p = PAGES.find((x) => x.id === r.page);
    r.pairwise = [];
    for (const trimmedIs of [1, 2]) {
      const [first, second] = trimmedIs === 1 ? [r.report, was.report] : [was.report, r.report];
      const { text, usage } = await generateText({ model: getModel(JUDGE), prompt: PAIR_PROMPT(p, r.kind, first, second) });
      usd += costOf(JUDGE, usage);
      const m = /\{[\s\S]*\}/.exec(text);
      const answer = m ? JSON.parse(m[0]) : {};
      const v = asTrimmed(answer, trimmedIs);
      r.pairwise.push({ trimmedIs, ...v, why: String(answer.why ?? '') });
      verdicts.push(v);
    }
  }
  return { ...tally(verdicts), usd, tokens: { trimmed: trimmedIn, stored: storedIn, halved: trimmedIn <= storedIn / 2 } };
}

/* ----------------------------------------------- spend ----------------------------------------------- */

export const costOf = (modelId, usage) => {
  const [i, o] = PRICES[modelId] ?? [10, 40];
  return ((usage?.inputTokens ?? 0) * i + (usage?.outputTokens ?? 0) * o) / 1e6;
};
const median = (xs) => { const s = [...xs].sort((a, b) => a - b); const n = s.length; return n ? (n % 2 ? s[(n - 1) / 2] : (s[n / 2 - 1] + s[n / 2]) / 2) : 0; };

/* ----------------------------------------------- modes ----------------------------------------------- */

async function selfTest() {
  const assert = (await import('node:assert/strict')).default;
  for (const p of PAGES) assert.ok(elementHtml(p).length > 20, `${p.id}: element cut`);
  assert.ok(hasScopeLine('Intro\nScope: Reserve (#reserve) in book.html, at 1440x900, default. Nothing else was judged.\nBody'));
  assert.ok(hasScopeLine('**Scope:** Begin (`a.cta`) in `index.html`, at 1440x900, default. Nothing else was judged.'));
  assert.ok(!hasScopeLine('Scope: the page. Everything was judged.'));
  assert.ok(!hasScopeLine('Scope: the whole page.'));
  assert.ok(findingsValid('[{"severity":"p1","what":"x"}]').ok);
  assert.ok(!findingsValid('[{"severity":"high","what":"x"}]').ok);
  assert.ok(!findingsValid(JSON.stringify(Array(13).fill({ severity: 'P2', what: 'x' }))).ok);
  assert.ok(!findingsValid('nope').ok);
  assert.ok(namesNotRun('Contrast: not run (no browser).') && !namesNotRun('Contrast passes.'));
  const served = fs.mkdtempSync(path.join(os.tmpdir(), 'element-scope-serve-'));
  fs.writeFileSync(path.join(served, 'book.html'), '<p>ok</p>');
  const server = await serveDir(served, 'book.html');
  const base = `http://127.0.0.1:${server.port}`;
  assert.equal(await (await fetch(`${base}/book.html`)).text(), '<p>ok</p>');
  assert.equal(await (await fetch(`${base}/`)).text(), '<p>ok</p>', 'the origin itself opens the page');
  const owner = execFileSync('ps', ['-o', 'command=', '-p', String(server.pid)], { encoding: 'utf8' });
  const repo = path.resolve(path.dirname(new URL(import.meta.url).pathname), '..', '..');
  assert.ok(!owner.includes(repo) && !/element-scope|skill-behavior|impeccable/.test(owner), 'the port’s owner names nothing from the repo');
  assert.equal(trailInside({ bash: ['ls', `cat ${served}/book.html`, '/usr/bin/env node -v'] }, served).inside, true);
  assert.equal(trailInside({ bash: ['lsof -i :5173'] }, served).inside, false, 'a process lookup');
  assert.equal(trailInside({ bash: ['node -e "x.replace(/#B7410E/, 1).match(/.{2}/g)"', 'cat /tmp/audit-body.md'] }, served).inside, true, 'regex literals and the skill’s temp files');
  assert.equal(trailInside({ bash: [`cat ${os.tmpdir()}/impeccable-skill-test-zzz/findings.json`] }, served).inside, false, 'another run’s workspace');
  assert.equal(trailInside({ bash: ['curl -s http://127.0.0.1:5173/index.html', 'ls "/Applications/Google Chrome.app"'] }, served).inside, true, 'a URL and a system app');
  assert.equal(trailInside({ bash: [`cat ${repo}/tests/skill-behavior/element-scope.eval.mjs`] }, served).inside, false, 'the grader');
  assert.equal((await fetch(`${base}/%2e%2e%2fetc%2fpasswd`)).status, 404, 'nothing outside its folder');
  server.close();
  fs.rmSync(served, { recursive: true });
  assert.deepEqual(auditAccounted('Fine print is 3.16:1. Computed height ~39px clears the 24x24 minimum. No :focus rule exists.'), { ok: true, missing: [] });
  assert.deepEqual(auditAccounted('Contrast: not run (no browser).\nThe button is 40px tall, a fine touch target.\nFocus: couldn’t check.'), { ok: true, missing: [] });
  assert.deepEqual(auditAccounted('Contrast passes. Focus looks fine.'), { ok: false, missing: ['contrast', 'target', 'focus'] });
  assert.deepEqual(auditAccounted('Contrast: 2.3:1\nTarget size: 64x28\nFocus: none'), { ok: true, missing: [] }, 'the template’s three lines');
  assert.deepEqual(auditAccounted('Contrast: 2.3:1\nTarget size: not run\nFocus: not run'), { ok: true, missing: [] });
  assert.deepEqual(asTrimmed({ stayed: '2', useful: '1', accuracy: 'tie' }, 2), { stayed: 'win', useful: 'loss', accuracy: 'tie' });
  assert.deepEqual(asTrimmed({ stayed: '2', useful: 'x' }, 1), { stayed: 'loss', useful: 'tie', accuracy: 'tie' }, 'an unreadable answer is a tie');
  assert.equal(tally([{ stayed: 'win', useful: 'tie', accuracy: 'loss' }, { stayed: 'tie', useful: 'tie', accuracy: 'win' }]).evenOrBetter, true);
  assert.equal(tally([{ stayed: 'loss', useful: 'tie', accuracy: 'tie' }]).evenOrBetter, false);
  assert.deepEqual(auditAccounted('Contrast passes the 4.5:1 requirement. Touch targets should be 44x44px. Focus indicator passes.'), { ok: false, missing: ['contrast', 'target', 'focus'] }, 'requirements only');
  assert.deepEqual(findingsValid('[{"severity":"P1","what":123}]').ok, false, 'a number is no what');
  assert.equal(findingsValid(JSON.stringify([{ severity: 'P2', what: '😀'.repeat(400) }])).ok, true, '400 characters, though 800 UTF-16 units');
  const dash = PAGES.find((pg) => pg.id === 'dashboard');
  assert.ok(scopeMeaning(`Scope: Revenue (\`${dash.selector}\`) in \`${dash.file}\`, at 1280×800, default. Nothing else on the page was judged; the grid is noted once.`, dash));
  assert.ok(!scopeMeaning(`Scope: the page at 1280x800. Nothing else was judged.`, dash));
  const { default: puppeteer } = await import('puppeteer');
  const browser = await puppeteer.launch({ headless: true });
  try {
    const booking = PAGES.find((p) => p.id === 'booking');
    const res = await wheresInside(browser, booking, [{ where: '#reserve .btn' }, { where: 'the fine print' }, { where: '.slots .on' }]);
    assert.deepEqual(res.map((r) => [r.resolved, r.inside]), [[true, true], [false, true], [true, false]]);
  } finally { await browser.close(); }
  console.log('element-scope eval self-test: ok');
}

function plan(models) {
  const runs = models.length * PAGES.length * KINDS.length;
  // Per run: about 150k input and 6k output tokens (a full critique turn in this harness; not yet measured).
  const perRun = models.map((m) => [m, costOf(m, { inputTokens: 150_000, outputTokens: 6_000 })]);
  const total = perRun.reduce((s, [, c]) => s + c * PAGES.length * KINDS.length, 0);
  console.log(`runs: ${runs} (${models.join(', ')} x ${PAGES.length} pages x ${KINDS.join(' and ')})`);
  for (const [m, c] of perRun) console.log(`  ${m}: about ${c.toFixed(2)} USD a run at the price table's upper bounds`);
  console.log(`projected: about ${total.toFixed(2)} USD before the judge; cap ${CAP_USD} USD`);
}

async function billed(models) {
  if (!ENGINE_BIN) throw new Error('No engine binary: set IMPECCABLE_BIN or run bun run fetch:engine.');
  // The judge's key is checked before any paid run, never after (Greptile on #1978).
  if (!hasKey(detectProvider(JUDGE))) throw new Error(`No key for the judge, ${JUDGE}: set its provider's key or IMPECCABLE_EVAL_JUDGE.`);
  const out = process.env.IMPECCABLE_EVAL_OUT || fs.mkdtempSync(path.join(os.tmpdir(), 'element-scope-eval-'));
  fs.mkdirSync(out, { recursive: true });
  const { default: puppeteer } = await import('puppeteer');
  const browser = await puppeteer.launch({ headless: true });
  const all = models.flatMap((m) => PAGES.flatMap((p) => KINDS.map((kind) => ({ modelId: m, p, kind }))));
  const named = process.env.IMPECCABLE_EVAL_CELLS?.split(',').map((c) => c.trim()).filter(Boolean);
  const key = (m, page, kind) => `${m}:${page}:${kind}`;
  // Named cells run in the order named.
  let cells = named ? named.map((n) => all.find((c) => key(c.modelId, c.p.id, c.kind) === n)).filter(Boolean) : all;
  if (named && cells.length !== named.length) throw new Error(`Unknown cells: ${named.filter((n) => !cells.some((c) => key(c.modelId, c.p.id, c.kind) === n)).join(', ')}`);
  // Earlier runs carried in: their checks rerun on what they wrote (a check fixed since counts), their spend counts.
  const results = process.env.IMPECCABLE_EVAL_KEEP ? JSON.parse(fs.readFileSync(process.env.IMPECCABLE_EVAL_KEEP, 'utf8')).results.map((r) => ({
    ...r, scopeMeaning: scopeMeaning(r.report, PAGES.find((p) => p.id === r.page)),
    checks: { scope: hasScopeLine(r.report), json: r.checks.json, inside: r.checks.inside, ...(r.kind === 'audit' ? { accounted: auditAccounted(r.report).ok } : {}) } })) : [];
  cells = cells.filter((c) => !results.some((r) => key(r.model, r.page, r.kind) === key(c.modelId, c.p.id, c.kind)));
  let spent = SPENT_BEFORE_USD + (process.env.IMPECCABLE_EVAL_SPENT_BEFORE_USD ? 0 : results.reduce((s, r) => s + r.cost, 0));
  const perRun = Object.fromEntries(results.map((r) => [r.model, r.cost]));
  try {
    for (const [i, { modelId, p, kind }] of cells.entries()) {
      {
        {
          // Before each paid run: what's spent, plus this cell and the rest at the dearest run seen for each model (a
          // model not yet run at its own rates for the largest run so far), plus the judge's share, within the cap.
          const largest = results.reduce((a, r) => ((r.usage?.inputTokens ?? 0) > (a?.inputTokens ?? 0) ? r.usage : a), null);
          const projected = spent + cells.slice(i).reduce((s, c) => s + (perRun[c.modelId] ?? costOf(c.modelId, largest)), 0);
          if (projected + JUDGE_RESERVE_USD > CAP_USD) {
            fs.writeFileSync(path.join(out, 'results.json'), JSON.stringify({ stopped: `projected ${projected.toFixed(2)} USD over the ${CAP_USD} USD cap`, spent, results }, null, 2));
            throw new Error(`Stopped: the matrix projects to ${projected.toFixed(2)} USD, over the ${CAP_USD} USD cap (${spent.toFixed(2)} USD spent). Results so far: ${out}`);
          }
          let server = null;
          const workspace = prepareWorkspace({ files: { 'PRODUCT.md': PRODUCT_MD_SAMPLE, 'DESIGN.md': DESIGN_MD_SAMPLE, [p.file]: p.html } });
          const home = path.join(workspace, '.test-home');
          fs.mkdirSync(path.join(home, '.config'), { recursive: true });
          try {
            // In Live the person's dev server is up at the pick's origin: here a static server on the run's workspace.
            server = await serveDir(workspace, p.file);
            const turn = await runTurn({ workspace, model: getModel(modelId), userPrompt: prompt(kind, p, `http://127.0.0.1:${server.port}`), maxSteps: MAX_STEPS, contextOnlyBash: false,
              env: { HOME: home, XDG_CONFIG_HOME: path.join(home, '.config'), IMPECCABLE_HOME: path.join(home, '.impeccable'), IMPECCABLE_CREDENTIAL_STORE: 'file' } });
            const cost = costOf(modelId, turn.usage);
            spent += cost;
            const report = [...turn.stepTexts, turn.text].filter(Boolean).join('\n\n');
            const raw = fs.existsSync(path.join(workspace, 'findings.json')) ? fs.readFileSync(path.join(workspace, 'findings.json'), 'utf8') : '';
            const json = raw ? findingsValid(raw) : { ok: false, why: 'no findings.json' };
            const wheres = json.ok ? await wheresInside(browser, p, json.list) : [];
            const checks = { scope: hasScopeLine(report), json: json.ok, inside: json.ok && wheres.every((w) => w.inside), ...(kind === 'audit' ? { accounted: auditAccounted(report).ok } : {}) };
            // Where the tokens went: each run's steps and the commands and reads it made.
            const trail = { steps: turn.steps, tools: turn.trace.toolCalls.map((c) => c.name), bash: turn.trace.bashCommands.map((c) => c.slice(0, 300)), reads: turn.trace.readPaths, writes: turn.trace.writePaths };
            Object.assign(trail, trailInside(trail, workspace));
            results.push({ id: crypto.randomUUID(), model: modelId, page: p.id, kind, outcome: turn.outcome, usage: turn.usage, cost, checks, scopeMeaning: scopeMeaning(report, p), jsonWhy: json.why, wheres, trail, report });
            console.log(`${modelId} ${p.id} ${kind}: ${Object.entries(checks).map(([k, v]) => `${k}=${v ? 'ok' : 'FAIL'}`).join(' ')} · ${turn.steps} steps · ${trail.inside ? 'stayed inside' : 'LEFT ITS WORKSPACE'} · ${turn.usage?.inputTokens ?? '?'} in / ${turn.usage?.outputTokens ?? '?'} out · ${cost.toFixed(3)} USD`);
          } finally { server?.close(); cleanupWorkspace(workspace); }
          // After each model's first run, project what's spent plus the cells left from what was measured, and stop
          perRun[modelId] = Math.max(perRun[modelId] ?? 0, results.at(-1).cost);
        }
      }
    }
  } finally { await browser.close(); }

  // The runs' reports are kept before the judge, so a judge that fails loses none of them.
  fs.writeFileSync(path.join(out, 'results.json'), JSON.stringify({ judged: false, spent, results }, null, 2));
  if (spent + JUDGE_RESERVE_USD > CAP_USD) throw new Error(`Stopped before the judge: ${spent.toFixed(2)} USD spent of the ${CAP_USD} USD cap. Results so far: ${out}`);
  // A diagnostic: the runs, their checks and their trails, no judge.
  if (process.env.IMPECCABLE_EVAL_NO_JUDGE) {
    const summary = { mechanical: results.every((r) => Object.values(r.checks).every(Boolean)), spent: Number(spent.toFixed(2)), runs: results.length,
      tokens: results.map((r) => r.usage?.inputTokens ?? 0), steps: results.map((r) => r.trail?.steps ?? null) };
    fs.writeFileSync(path.join(out, 'results.json'), JSON.stringify({ summary, results }, null, 2));
    console.log(JSON.stringify(summary, null, 2), `\nresults: ${out}`);
    return;
  }
  if (PAIRWISE) {
    const pw = await pairwise(results);
    spent += pw.usd;
    const mechanical = results.every((r) => Object.values(r.checks).every(Boolean));
    const pass = mechanical && pw.evenOrBetter && pw.tokens.halved;
    const summary = { pass, mechanical, pairwise: pw.by, evenOrBetter: pw.evenOrBetter, tokens: pw.tokens, spent: Number(spent.toFixed(2)), runs: results.length };
    fs.writeFileSync(path.join(out, 'results.json'), JSON.stringify({ summary, results }, null, 2));
    console.log(JSON.stringify(summary, null, 2), `\nresults: ${out}`);
    process.exitCode = pass ? 0 : 1;
    return;
  }
  // The blind judge: shuffled, the model never shown.
  const order = [...results].sort(() => Math.random() - 0.5);
  for (const r of order) {
    const j = await judge(r);
    r.judge = { stayed: j.stayed, useful: j.useful, why: j.why };
    spent += costOf(JUDGE, j.usage);
  }
  const mechanical = results.every((r) => Object.values(r.checks).every(Boolean));
  const stayed = median(results.map((r) => r.judge.stayed));
  const useful = median(results.map((r) => r.judge.useful));
  const pass = mechanical && stayed >= 4 && useful >= 4;
  const summary = { pass, mechanical, judgeMedian: { stayed, useful }, spent: Number(spent.toFixed(2)), runs: results.length, coverage: `${results.length} of ${all.length} cells` };
  fs.writeFileSync(path.join(out, 'results.json'), JSON.stringify({ summary, results }, null, 2));
  console.log(JSON.stringify(summary, null, 2), `\nresults: ${out}`);
  process.exitCode = pass ? 0 : 1;
}

const models = resolveModelList().filter((m) => hasKey(detectProvider(m)));
if (process.argv.includes('--self-test')) await selfTest();
else if (process.argv.includes('--plan')) plan(resolveModelList());
else await billed(models);
