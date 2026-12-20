#!/usr/bin/env node
// Docs walker for the impeccable.style docs. Generated; do not edit by hand.
// Reads the coverage map and pages from a docs-walk.json file (published at
// https://impeccable.style/docs-walk.json) and walks the docs pages a change in this repository
// touches. It runs label walks only: each checks that the controls a page
// names still appear as UI text in this checkout. It runs no command from
// the data, and refuses data that is not the expected shape.
//
//   node scripts/docs-walk.mjs --data docs-walk.json [--coverage docs-walk.coverage.json] --repo <name> --base origin/main --source <name>=. --ref HEAD --report-only
// --coverage merges this repository's own map of areas to its paths, for a
// repository whose paths are not in the public data.
import { readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { homedir } from 'node:os';
const COVERAGE = { command: {}, cli: {}, areas: {} };


let active = COVERAGE;

export function useCoverage(coverage) {
  active = coverage;
}

export function areaSources(name) {
  return active.areas[name] ?? null;
}

export function tokenSources(token) {
  const [kind, name] = token.split(':');
  if (kind === 'command') {
    return Object.fromEntries(Object.entries(active.command).map(([repo, globs]) => [repo, globs.map(g => g.split('{id}').join(name))]));
  }
  if (kind === 'cli') return active.cli[name] ?? null;
  if (kind === 'area') return active.areas[name] ?? null;
  return null;
}

export const REPOS = ['impeccable'];
export const SELF_REPO = null;
export const WALK_KINDS = ['labels', 'terminal', 'journey', 'skill'];

export function globToRegExp(glob) {
  let re = '';
  for (let i = 0; i < glob.length; i++) {
    const c = glob[i];
    if (c === '*' && glob[i + 1] === '*') {
      re += '.*';
      i++;
      if (glob[i + 1] === '/') i++;
    } else if (c === '*') {
      re += '[^/]*';
    } else {
      re += c.replace(/[.+?^${}()|[\]\\]/g, '\\$&');
    }
  }
  return new RegExp(`^${re}$`);
}

export function pageTokens(page) {
  const tokens = [];
  if (page.kind === 'skills') tokens.push(`command:${page.slug}`);
  const covers = page.data?.covers ?? {};
  for (const id of covers.commands ?? []) tokens.push(`command:${id}`);
  for (const verb of covers.cli ?? []) tokens.push(`cli:${verb}`);
  for (const area of covers.areas ?? []) tokens.push(`area:${area}`);
  for (const walk of page.data?.walks ?? []) if (walk.area) tokens.push(`area:${walk.area}`);
  return [...new Set(tokens)];
}

export function unknownTokens(page) {
  return pageTokens(page).filter(token => !tokenSources(token));
}

export function selectPages({ repo, changed, pages }) {
  if (!REPOS.includes(repo)) throw new Error(`unknown repo "${repo}"; use one of ${REPOS.join(', ')}`);
  const out = [];
  for (const page of pages) {
    const reasons = [];
    if (repo === SELF_REPO && changed.includes(page.file)) reasons.push(`${page.file} changed`);
    for (const token of pageTokens(page)) {
      const globs = tokenSources(token)?.[repo] ?? [];
      const hit = changed.find(path => globs.some(g => globToRegExp(g).test(path)));
      if (hit) reasons.push(`${token}: ${hit}`);
    }
    if (reasons.length) out.push({ page, reasons });
  }
  return out;
}

const UI_FILE = /\.(js|mjs|ts|tsx|jsx|svelte|vue|html|rs|json)$/;
const COMMENT_LINE = /^\s*(\/\/|\/?\*|#|<!--)/;

export function findLabel(label, files) {
  const escaped = label.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const asText = new RegExp(`["'\`>]\\s*${escaped}\\s*(["'\`<]|\\$\\{|…|\\.\\.\\.)`);
  for (const file of files) {
    if (!UI_FILE.test(file.path)) continue;
    const lines = file.text.split('\n');
    for (let i = 0; i < lines.length; i++) {
      if (COMMENT_LINE.test(lines[i])) continue;
      if (asText.test(lines[i])) return { path: file.path, line: i + 1 };
    }
  }
  return null;
}

export function filterAreaPaths(paths, globs) {
  const res = globs.map(globToRegExp);
  return paths.filter(path => res.some(re => re.test(path)));
}

export function checkLabels(labels, files) {
  const missing = labels.filter(label => !findLabel(label, files));
  return { ok: missing.length === 0, missing };
}

const isStrings = (v) => Array.isArray(v) && v.every(x => typeof x === 'string');
const isGlobMap = (m) => m && typeof m === 'object' && !Array.isArray(m) && Object.entries(m).every(([repo, globs]) => REPOS.includes(repo) && isStrings(globs));

export function validateWalkData(data) {
  const problems = [];
  if (!data || data.version !== 1) problems.push('version must be 1');
  const c = data?.coverage;
  if (!c || !isGlobMap(c.command)) problems.push('coverage.command');
  for (const part of ['cli', 'areas']) {
    if (!c?.[part] || typeof c[part] !== 'object' || !Object.values(c[part]).every(isGlobMap)) problems.push(`coverage.${part}`);
  }
  if (!Array.isArray(data?.pages)) problems.push('pages');
  for (const [i, p] of (data?.pages ?? []).entries()) {
    if (!['skills', 'tutorials', 'reference'].includes(p?.kind) || ![p.slug, p.key, p.file].every(v => typeof v === 'string')) { problems.push(`pages[${i}]`); continue; }
    const covers = p.data?.covers;
    if (covers && !['commands', 'cli', 'areas'].every(k => covers[k] === undefined || isStrings(covers[k]))) problems.push(`pages[${i}].covers`);
    for (const w of p.data?.walks ?? []) {
      if (!WALK_KINDS.includes(w?.kind)) problems.push(`pages[${i}].walks kind`);
      if (w?.kind === 'labels' && (typeof w.area !== 'string' || !isStrings(w.labels))) problems.push(`pages[${i}].walks labels`);
    }
  }
  return problems;
}



export const USAGE = `Usage: docs-walk (--repo <${REPOS.join('|')}> (--base <ref> | --changed <path>...) | --page <key>...) [options]
  --source <repo>=<path>  a checkout to read that repo's source from (labels, --base)
  --ref <ref>             the ref to read source at (default origin/main)
  --kinds <a,b>           walk kinds to run: ${WALK_KINDS.join(', ')} (default labels)
  --dry-run               list what would walk, walk nothing
  --report-only           print drift but always exit 0
  --json                  print the result as JSON
Exit: 0 no drift, 1 drift, 2 bad usage. Inconclusive walks never fail a run.`;

export function parseArgs(argv) {
  const out = { kinds: ['labels'], changed: [], sources: {}, pages: [] };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const next = () => argv[++i];
    if (a === '--repo') out.repo = next();
    else if (a === '--base') out.base = next();
    else if (a === '--changed') out.changed.push(next());
    else if (a === '--page') out.pages.push(next());
    else if (a === '--kinds') out.kinds = next().split(',');
    else if (a === '--source') { const [k, v] = next().split('='); out.sources[k] = v.replace(/^~/, homedir()); }
    else if (a === '--ref') out.ref = next();
    else if (a === '--dry-run') out.dry = true;
    else if (a === '--report-only') out.reportOnly = true;
    else if (a === '--json') out.json = true;
    else if (a === '-h' || a === '--help') out.help = true;
    else return { error: `unknown option ${a}` };
  }
  return out;
}

const git = (dir, ...a) => execFileSync('git', ['-C', dir, ...a], { encoding: 'utf8', maxBuffer: 1 << 28 });

function areaFiles(area, opts) {
  const files = [];
  for (const [repo, globs] of Object.entries(areaSources(area) ?? {})) {
    const dir = opts.sources[repo];
    if (!dir) return { missing: repo };
    const ref = opts.ref ?? 'origin/main';
    const roots = [...new Set(globs.map(g => g.split(/[*[]/)[0].replace(/\/[^/]*$/, '') || '.'))];
    const paths = filterAreaPaths(git(dir, 'ls-tree', '-r', '--name-only', ref, '--', ...roots).split('\n').filter(Boolean), globs);
    for (const path of paths) {
      if (/\.(png|jpe?g|webp|gif|svg|woff2?|wasm|mp4|zip)$/.test(path) || /\/(vendor|dist|node_modules)\//.test(path)) continue;
      files.push({ path, text: git(dir, 'show', `${ref}:${path}`) });
    }
  }
  return { files };
}

export function runWalk(walk, opts) {
  if (walk.kind === 'labels') {
    const got = areaFiles(walk.area, opts);
    if (got.missing) return { outcome: 'inconclusive', note: `no checkout of ${got.missing}; pass --source ${got.missing}=<path>` };
    const { ok, missing } = checkLabels(walk.labels ?? [], got.files);
    return ok ? { outcome: 'pass', note: `${walk.labels.length} labels found` } : { outcome: 'drift', note: `not in the product any more: ${missing.join(', ')}` };
  }
  if (opts.exec) return opts.exec(walk);
  return { outcome: 'inconclusive', note: `${walk.kind} walks do not run here` };
}

export function cli(argv, pages, { log = console.log, err = console.error, kinds = WALK_KINDS, exec = null } = {}) {
  const opts = parseArgs(argv);
  opts.exec = exec;
  if (opts.help) { log(USAGE); return 0; }
  if (opts.error) { err(`${opts.error}\n${USAGE}`); return 2; }
  for (const k of opts.kinds) if (!kinds.includes(k)) { err(`walk kind ${k} is not allowed here (allowed: ${kinds.join(', ')})`); return 2; }

  let selected;
  if (opts.pages.length) {
    selected = pages.filter(p => opts.pages.includes(p.key)).map(page => ({ page, reasons: ['asked for'] }));
  } else {
    if (!REPOS.includes(opts.repo)) { err(`--repo must be one of ${REPOS.join(', ')}`); return 2; }
    let changed = opts.changed;
    if (opts.base) {
      const dir = opts.sources[opts.repo];
      if (!dir) { err(`--base on ${opts.repo} needs --source ${opts.repo}=<path>`); return 2; }
      changed = git(dir, 'diff', '--name-only', `${opts.base}...HEAD`).split('\n').filter(Boolean);
    }
    selected = selectPages({ repo: opts.repo, changed, pages });
  }

  const results = [];
  for (const { page, reasons } of selected) {
    const all = page.data?.walks ?? [];
    const walks = all.filter(w => opts.kinds.includes(w.kind));
    if (opts.dry) { results.push({ page: page.key, reasons, walks: all.map(w => ({ kind: w.kind, outcome: opts.kinds.includes(w.kind) ? 'planned' : 'skipped' })) }); continue; }
    results.push({ page: page.key, reasons, walks: walks.map(w => ({ kind: w.kind, ...runWalk(w, opts) })) });
  }

  if (opts.json) log(JSON.stringify(results, null, 2));
  else if (!results.length) log('No docs page covers this change.');
  else for (const r of results) {
    log(`${r.page}  (${r.reasons.join('; ')})`);
    if (!r.walks.length) log('  no walks yet');
    for (const w of r.walks) log(`  ${w.kind.padEnd(8)} ${w.outcome}${w.note ? `  ${w.note}` : ''}`);
  }
  const drift = results.some(r => r.walks.some(w => w.outcome === 'drift'));
  return drift && !opts.reportOnly ? 1 : 0;
}


const argv = process.argv.slice(2);
const take = (flag) => { const i = argv.indexOf(flag); if (i < 0) return null; const v = argv[i + 1]; argv.splice(i, 2); return v; };
const read = (path) => { try { return JSON.parse(readFileSync(path, 'utf8')); } catch (e) { console.error(`cannot read ${path}: ${e.message}`); process.exit(2); } };
const dataPath = take('--data');
if (!dataPath) { console.error('--data <docs-walk.json> is required'); process.exit(2); }
const data = read(dataPath);
const localPath = take('--coverage');
if (localPath) {
  const local = read(localPath);
  const merge = (a = {}, b = {}) => Object.fromEntries([...new Set([...Object.keys(a), ...Object.keys(b)])].map(k => [k, { ...a[k], ...b[k] }]));
  data.coverage = { command: { ...data.coverage?.command, ...local.command }, cli: merge(data.coverage?.cli, local.cli), areas: merge(data.coverage?.areas, local.areas) };
}
const own = (m) => (m && typeof m === 'object' ? Object.fromEntries(Object.entries(m).filter(([repo]) => REPOS.includes(repo))) : m);
const ownTable = (t) => (t && typeof t === 'object' ? Object.fromEntries(Object.entries(t).map(([k, m]) => [k, own(m)])) : t);
if (data && data.coverage) data.coverage = { command: own(data.coverage.command), cli: ownTable(data.coverage.cli), areas: ownTable(data.coverage.areas) };
const problems = validateWalkData(data);
if (problems.length) { console.error(`docs-walk data is not in the expected shape: ${problems.slice(0, 5).join(', ')}`); process.exit(2); }
useCoverage(data.coverage);
process.exit(cli(argv, data.pages, { kinds: ['labels'] }));
