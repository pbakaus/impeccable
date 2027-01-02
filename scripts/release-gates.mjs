#!/usr/bin/env node
/**
 * The release gates as one script (REN-2842): what must hold before anything
 * is tagged, signed or published. The release workflow's `gates` job runs it,
 * and scripts/release.mjs imports the checks it shares.
 *
 *   node scripts/release-gates.mjs --version 4.14.0 [--channel beta] [--json]
 *   node scripts/release-gates.mjs --version 4.13.2 --engine-version 0.1.36   # two-version mode, before 4.14.0
 *
 * Every gate runs, even after one fails, so a single run lists everything to
 * fix (the release approval page shows this summary). Exits 1 when any gate
 * fails. Network gates (tags on origin, main's state) use git only.
 *
 * Gates:
 *   versions     every version field names --version: the skill and
 *                marketplace manifests, package.json and its platform pins,
 *                ENGINE_VERSION, skill/scripts/VERSION and the Cargo workspace (one version, REN-2842)
 *   lock         Cargo.lock matches the workspace manifests
 *   pro-keyring  scripts/cli-pro-release-keys.json holds only usable keys
 *   changelog    an entry for the version exists (skill and CLI labels)
 *   tags         engine-v, skill-v and cli-v<version> are free locally and on origin
 *   branch       beta only: on a release/… branch that has not reached main,
 *                with publishConfig.tag beta (REN-2897)
 *   signed-out   no shipped skill text offers sign-in, an account or Pro to a
 *                signed-out user unless an engine line gates it (CLAUDE.md
 *                "Launch flags")
 *
 * scripts/release.mjs also runs prelaunchCopyGate on the release notes it is
 * about to publish: no Pro, account, sign-in or subscription while the
 * account server's launch flag is off, unless --allow-prelaunch-copy.
 */

import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import path from 'node:path';
import { ENGINE_TARGETS } from './fetch-engine.mjs';
import { parseReleaseNotes, plainTextForGate } from './release-changelog.mjs';

const ENGINE_PACKAGES = ENGINE_TARGETS.map((t) => `@impeccable/cli-${t}`);
const LOCK_VERSION_RE = /^\d+\.\d+\.\d+$/;
const SRI_SHA512 = /^sha512-[A-Za-z0-9+/]{86}==$/;
const isPlainObject = (v) => Boolean(v) && typeof v === 'object' && !Array.isArray(v);

/** Reject duplicate decoded keys inside any JSON object. */
function hasDuplicateObjectKeys(json) {
  let i = 0;
  const skipWs = () => { while (i < json.length && /\s/.test(json[i])) i++; };
  const readString = () => {
    const start = i++;
    while (i < json.length) {
      if (json[i] === '\\') { i += 2; continue; }
      if (json[i] === '"') { i++; return JSON.parse(json.slice(start, i)); }
      i++;
    }
    throw new Error('unterminated string');
  };
  const scanValue = () => {
    skipWs();
    const ch = json[i];
    if (ch === '"') { readString(); return false; }
    if (ch === '{') {
      i++;
      const keys = new Set();
      skipWs();
      if (json[i] === '}') { i++; return false; }
      while (i < json.length) {
        skipWs();
        const key = readString();
        if (keys.has(key)) return true;
        keys.add(key);
        skipWs();
        if (json[i] !== ':') throw new Error('expected :');
        i++;
        if (scanValue()) return true;
        skipWs();
        if (json[i] === ',') { i++; continue; }
        if (json[i] === '}') { i++; return false; }
        throw new Error('expected , or }');
      }
      throw new Error('unterminated object');
    }
    if (ch === '[') {
      i++;
      skipWs();
      if (json[i] === ']') { i++; return false; }
      while (i < json.length) {
        if (scanValue()) return true;
        skipWs();
        if (json[i] === ',') { i++; continue; }
        if (json[i] === ']') { i++; return false; }
        throw new Error('expected , or ]');
      }
      throw new Error('unterminated array');
    }
    while (i < json.length && !/[\s,}\]]/.test(json[i])) i++;
    return false;
  };
  return scanValue();
}

/** Parse Bun's JSONC lockfile (trailing commas only; comments and duplicate keys rejected). */
function parseBunLock(text) {
  if (typeof text !== 'string') return null;
  let out = '';
  let inString = false;
  let escape = false;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (inString) {
      out += ch;
      if (escape) escape = false;
      else if (ch === '\\') escape = true;
      else if (ch === '"') inString = false;
      continue;
    }
    if (ch === '"') {
      inString = true;
      out += ch;
      continue;
    }
    if (ch === '/' && (text[i + 1] === '/' || text[i + 1] === '*')) return null;
    if (ch === ',') {
      let j = i + 1;
      while (j < text.length && /\s/.test(text[j])) j++;
      if (text[j] === '}' || text[j] === ']') continue;
    }
    out += ch;
  }
  try {
    const doc = JSON.parse(out);
    if (!doc || typeof doc !== 'object' || Array.isArray(doc)) return null;
    if (hasDuplicateObjectKeys(out)) return null;
    return doc;
  } catch {
    return null;
  }
}

/**
 * bun.lock may differ from a prior commit only by updating the five
 * @impeccable/cli-<target> optionalDependencies and packages entries to `engine`
 * (and matching published npm dist.integrity when `integrities` is supplied).
 */
export function bunLockDiffOk(tagged, head, engine, integrities) {
  if (!LOCK_VERSION_RE.test(engine ?? '')) return false;
  const a = parseBunLock(tagged);
  const b = parseBunLock(head);
  if (!a || !b) return false;
  const optA = a.workspaces?.['']?.optionalDependencies;
  const optB = b.workspaces?.['']?.optionalDependencies;
  if (!isPlainObject(optA) || !isPlainObject(optB) || !isPlainObject(a.packages) || !isPlainObject(b.packages)) {
    return false;
  }
  for (const pkg of ENGINE_PACKAGES) {
    if (!Object.hasOwn(optA, pkg) || !Object.hasOwn(optB, pkg)) return false;
    if (optB[pkg] !== engine) return false;
    const entryA = a.packages[pkg];
    const entryB = b.packages[pkg];
    if (!Array.isArray(entryA) || entryA.length !== 4) return false;
    if (!Array.isArray(entryB) || entryB.length !== 4) return false;
    if (entryB[0] !== `${pkg}@${engine}`) return false;
    if (entryA[1] !== '' || entryB[1] !== '') return false;
    if (JSON.stringify(entryA[2]) !== JSON.stringify(entryB[2])) return false;
    if (typeof entryB[3] !== 'string' || !SRI_SHA512.test(entryB[3])) return false;
    if (integrities && entryB[3] !== integrities[pkg]) return false;
    optA[pkg] = '<ENGINE>';
    optB[pkg] = '<ENGINE>';
    a.packages[pkg] = ['<ENGINE>', '', entryA[2], '<SHA512>'];
    b.packages[pkg] = ['<ENGINE>', '', entryB[2], '<SHA512>'];
  }
  return JSON.stringify(a) === JSON.stringify(b);
}
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

const pass = (detail) => ({ ok: true, detail });
const refuse = (detail) => ({ ok: false, detail });

const cmpSemver = (a, b) => {
  const [x, y] = [a, b].map((v) => v.split('.').map(Number));
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] < y[i] ? -1 : 1;
  return 0;
};

/**
 * Auto-bump gate: when releasing straight from main (`vX.Y.Z` tag
 * or dispatch without a pre-cut release branch), verify every version file is
 * present and strictly older than the target release `version`.
 */
export function autoBumpVersionsGate(root, version) {
  if (!LOCK_VERSION_RE.test(version ?? '')) return refuse(`invalid target version: ${version}`);
  const found = [];
  const add = (where, value) => found.push([where, value ?? '(missing)']);
  try { add('.claude-plugin/plugin.json', readJson(root, '.claude-plugin/plugin.json').version); } catch { add('.claude-plugin/plugin.json'); }
  try { add('.claude-plugin/marketplace.json', readJson(root, '.claude-plugin/marketplace.json').plugins?.[0]?.version); } catch { add('.claude-plugin/marketplace.json'); }
  let pkg = {};
  try { pkg = readJson(root, 'package.json'); add('package.json', pkg.version); } catch { add('package.json'); }
  try { add('ENGINE_VERSION', readFileSync(path.join(root, 'ENGINE_VERSION'), 'utf8').trim()); } catch { add('ENGINE_VERSION'); }
  if (existsSync(path.join(root, 'Cargo.toml'))) add('Cargo.toml [workspace.package]', workspaceVersion(root));
  const problems = [];
  for (const [where, v] of found) {
    if (!LOCK_VERSION_RE.test(v)) problems.push(`${where} has invalid version ${v}`);
    else if (cmpSemver(version, v) <= 0) problems.push(`${where} is already ${v} (must be older than ${version})`);
  }
  return problems.length
    ? refuse(problems.join('; '))
    : pass(`auto-bump from current tree to ${version} (${found.length} version fields checked)`);
}

function readJson(root, rel) {
  return JSON.parse(readFileSync(path.join(root, rel), 'utf8'));
}

function git(root, args) {
  return execFileSync('git', args, { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
}

/** The Cargo workspace version, from [workspace.package] (what the binary reports). */
export function workspaceVersion(root) {
  const toml = readFileSync(path.join(root, 'Cargo.toml'), 'utf8');
  const section = toml.match(/^\[workspace\.package\]([\s\S]*?)(?=^\[|(?![\s\S]))/m)?.[1] ?? '';
  return section.match(/^version\s*=\s*"([^"]+)"/m)?.[1] ?? null;
}

// Engine fields: in two-version mode they name --engine-version instead.
const ENGINE_FIELD = (where) => where === 'ENGINE_VERSION' || where === 'skill/scripts/VERSION' || where.startsWith('Cargo.toml') || where.includes('optionalDependencies');

/**
 * Every version field names `version`. Two-version mode (`engineVersion` set,
 * releases before 4.14.0, REN-2842): the engine fields name `engineVersion`
 * and the skill fields `version`, and the result says so loudly.
 */
export function versionsGate(root, version, { engineVersion } = {}) {
  const found = [];
  const add = (where, value) => found.push([where, value ?? '(missing)']);
  try { add('.claude-plugin/plugin.json', readJson(root, '.claude-plugin/plugin.json').version); } catch { add('.claude-plugin/plugin.json'); }
  try { add('.claude-plugin/marketplace.json', readJson(root, '.claude-plugin/marketplace.json').plugins?.[0]?.version); } catch { add('.claude-plugin/marketplace.json'); }
  let pkg = {};
  try { pkg = readJson(root, 'package.json'); add('package.json', pkg.version); } catch { add('package.json'); }
  for (const [name, range] of Object.entries(pkg.optionalDependencies ?? {})) {
    if (name.startsWith('@impeccable/cli-')) add(`package.json optionalDependencies ${name}`, String(range).replace(/^[^\d]*/, ''));
  }
  try { add('ENGINE_VERSION', readFileSync(path.join(root, 'ENGINE_VERSION'), 'utf8').trim()); } catch { add('ENGINE_VERSION'); }
  if (existsSync(path.join(root, 'skill/scripts/VERSION'))) {
    try { add('skill/scripts/VERSION', readFileSync(path.join(root, 'skill/scripts/VERSION'), 'utf8').trim() || '(empty)'); } catch { add('skill/scripts/VERSION'); }
  }
  if (existsSync(path.join(root, 'Cargo.toml'))) add('Cargo.toml [workspace.package]', workspaceVersion(root));
  const want = (where) => (engineVersion && ENGINE_FIELD(where) ? engineVersion : version);
  const wrong = found.filter(([where, v]) => v !== want(where));
  const mode = engineVersion
    ? `TWO-VERSION MODE (engine ${engineVersion}, skill ${version}; the one-version check starts at 4.14.0): `
    : '';
  return wrong.length
    ? refuse(`${mode}${wrong.map(([w, v]) => `${w} says ${v}, expected ${want(w)}`).join('; ')}`)
    : pass(`${mode}${found.length} version fields agree`);
}

/**
 * Cargo.lock agrees with the manifests. Only cargo's refusal to rewrite the
 * lock reads as stale; any other failure is reported as cargo said it.
 * `cargo` is injectable for tests.
 */
export function lockGate(root, { cargo = 'cargo' } = {}) {
  if (!existsSync(path.join(root, 'Cargo.toml'))) return pass('no Cargo workspace here');
  try {
    execFileSync(cargo, ['metadata', '--locked', '--format-version', '1'], { cwd: root, stdio: ['ignore', 'ignore', 'pipe'], encoding: 'utf8' });
    return pass('Cargo.lock is current');
  } catch (error) {
    const said = String(error.stderr ?? error.message ?? '').trim();
    if (/--locked was passed/.test(said)) {
      return refuse('Cargo.lock does not match the workspace manifests. Run `cargo update -w --offline`, commit Cargo.lock, then retry.');
    }
    return refuse(`could not check Cargo.lock (cargo metadata --locked failed):\n${said || 'no output'}`);
  }
}

/**
 * The engine compiles in scripts/cli-pro-release-keys.json and rejects the
 * whole file when any entry is malformed, so every entry must be valid.
 */
export function proKeyringGate(root) {
  let keys;
  try {
    keys = readJson(root, 'scripts/cli-pro-release-keys.json');
  } catch {
    keys = null;
  }
  const entries = keys && typeof keys === 'object' && !Array.isArray(keys) ? Object.entries(keys) : [];
  const bad = entries.filter(([id, hex]) => !id || typeof hex !== 'string' || !/^[0-9a-f]{64}$/.test(hex));
  if (!entries.length || bad.length) {
    return refuse(`scripts/cli-pro-release-keys.json holds no Pro release key the engine can use (each id must map to 64 lowercase hex${bad.length ? `; invalid: ${bad.map(([id]) => JSON.stringify(id)).join(', ')}` : ''}). The engine refuses the whole file when any entry is malformed, so this engine would ship with Pro dispatch off for everyone.`);
  }
  return pass(`${entries.length} Pro release key(s)`);
}

/** The changelog source: this repo's, else the sibling impeccable-site checkout. */
export function changelogPath(root) {
  const candidates = [
    path.join(root, 'site/pages/changelog.astro'),
    path.join(root, '..', 'impeccable-site', 'site/pages/changelog.astro'),
  ];
  return candidates.find((p) => existsSync(p)) ?? null;
}

/**
 * The skill/unified release entry exists (`vX.Y.Z`). `file` (--changelog) is
 * either the source (`site/pages/changelog.astro`, `<span class="cf-version">v4.14.0</span>`)
 * or the published page (`<article class="release" id="v4.14.0" …>`).
 */
export function changelogGate(root, version, { file = changelogPath(root) } = {}) {
  if (!file || !existsSync(file)) return refuse('no changelog found (pass --notes-file or --changelog, or have site/pages/changelog.astro here or in ../impeccable-site)');
  const html = readFileSync(file, 'utf8');
  const label = `v${version}`;
  const has = html.includes(`<span class="cf-version">${label}</span>`)
    || new RegExp(`<article class="release[^"]*" id="${label.replace(/\./g, '\\.')}"`).test(html);
  return has
    ? pass(`changelog entry for ${label}`)
    : refuse(`no changelog entry labelled "${label}" in ${path.isAbsolute(file) ? path.relative(root, file) || file : file}`);
}

/**
 * Validates Markdown release notes (from a `vX.Y.Z` tag message or dispatch
 * input) for structure, safe markup, absence of internal IDs, and pre-launch
 * wording. Replaces scraping the already-deployed changelog page.
 */
export function notesGate(notes, { offered = false, allowPrelaunch = false } = {}) {
  let parsed;
  try {
    parsed = parseReleaseNotes(notes);
  } catch (err) {
    return refuse(err.message);
  }
  const copy = prelaunchCopyGate(plainTextForGate(parsed), { offered, allow: allowPrelaunch });
  if (!copy.ok) return copy;
  return pass(`${parsed.items.length} bullet(s) parsed; ${copy.detail}`);
}

function parseRemoteTags(output) {
  const byTag = new Map();
  for (const line of output.split('\n')) {
    if (!line.trim()) continue;
    const [sha, ref] = line.trim().split(/\s+/);
    if (!ref?.startsWith('refs/tags/')) continue;
    const peeled = ref.endsWith('^{}');
    const name = peeled ? ref.slice('refs/tags/'.length, -3) : ref.slice('refs/tags/'.length);
    if (peeled || !byTag.has(name)) byTag.set(name, sha);
  }
  return byTag;
}

export const CHECKSUM_COPY_RE = /^(?:skill\/|(?:\.[a-z0-9-]+\/|plugin\/|cursor-plugin\/)skills\/impeccable\/|workspace\/custom-skills\/impeccable\/)scripts\/engine-checksums\.txt$/;

/** Fetch published npm dist.integrity (sha512 SRI) for all five @impeccable/cli-<target>@<engine> packages. */
export async function fetchEngineIntegrities(engine, { fetchImpl = fetch } = {}) {
  if (!LOCK_VERSION_RE.test(engine ?? '')) throw new Error(`invalid engine version: ${engine}`);
  const out = {};
  for (const target of ENGINE_TARGETS) {
    const pkg = `@impeccable/cli-${target}`;
    const url = `https://registry.npmjs.org/${encodeURIComponent(pkg)}/${encodeURIComponent(engine)}`;
    const res = await fetchImpl(url, {
      redirect: 'error',
      headers: { 'cache-control': 'no-cache', 'user-agent': 'impeccable-release' },
    });
    if (!res.ok) throw new Error(`failed to fetch npm metadata for ${pkg}@${engine}: HTTP ${res.status}`);
    const doc = await res.json();
    const expectedTarball = `https://registry.npmjs.org/${pkg}/-/cli-${target}-${engine}.tgz`;
    if (doc?.name !== pkg || doc?.version !== engine || doc?.dist?.tarball !== expectedTarball) {
      throw new Error(`unexpected npm metadata for ${pkg}@${engine}`);
    }
    const integrity = doc?.dist?.integrity;
    if (typeof integrity !== 'string' || !SRI_SHA512.test(integrity)) {
      throw new Error(`missing or invalid dist.integrity for ${pkg}@${engine}`);
    }
    out[pkg] = integrity;
  }
  return out;
}

/** Whether `integrities` supplies a valid sha512 SRI hash for every engine package. */
function hasCompleteIntegrities(integrities) {
  return isPlainObject(integrities)
    && ENGINE_PACKAGES.every((pkg) => typeof integrities[pkg] === 'string' && SRI_SHA512.test(integrities[pkg]));
}

export function tagsGate(root, version, { engineVersion, allowExistingTagsAtHead = false, integrities } = {}) {
  const tags = [`engine-v${engineVersion ?? version}`, `skill-v${version}`];
  const head = allowExistingTagsAtHead ? git(root, ['rev-parse', 'HEAD']) : null;
  const allowedTarget = (tag, target) => {
    if (!allowExistingTagsAtHead) return false;
    if (target === head) return true;
    if (tag !== tags[0]) return false;
    try {
      git(root, ['merge-base', '--is-ancestor', target, head]);
      const changed = git(root, ['diff', '--name-only', '--no-renames', `${target}..${head}`]);
      const files = changed ? changed.split('\n').filter(Boolean) : [];
      if (!files.length || !files.every((file) => CHECKSUM_COPY_RE.test(file) || file === 'bun.lock')) return false;
      if (files.includes('bun.lock')) {
        if (!hasCompleteIntegrities(integrities)) return false;
        const before = git(root, ['show', `${target}:bun.lock`]);
        const after = git(root, ['show', `${head}:bun.lock`]);
        if (!bunLockDiffOk(before, after, engineVersion ?? version, integrities)) return false;
      }
      return true;
    } catch {
      return false;
    }
  };
  const taken = [];
  const resumed = [];
  for (const tag of tags) {
    try {
      const target = git(root, ['rev-parse', '-q', '--verify', `refs/tags/${tag}^{commit}`]);
      if (allowedTarget(tag, target)) resumed.push(`${tag} (local)`);
      else taken.push(`${tag} (local${allowExistingTagsAtHead ? ` -> ${target.slice(0, 9)}` : ''})`);
    } catch {}
  }
  let remote = '';
  try {
    remote = git(root, ['ls-remote', '--tags', 'origin']);
  } catch {
    return refuse('could not list origin\'s tags');
  }
  const remoteTags = parseRemoteTags(remote);
  for (const tag of tags) {
    if (!remoteTags.has(tag)) continue;
    const target = remoteTags.get(tag);
    if (allowedTarget(tag, target)) resumed.push(`${tag} (origin)`);
    else taken.push(`${tag} (origin${allowExistingTagsAtHead ? ` -> ${target.slice(0, 9)}` : ''})`);
  }
  if (taken.length) return refuse(`already tagged: ${taken.join(', ')}`);
  if (resumed.length) return pass(`resuming at HEAD ${head.slice(0, 9)}; existing tags match the approved release lineage: ${resumed.join(', ')}`);
  return pass(`${tags.join(', ')} are free`);
}

/** Beta/release branches run from an unmerged release/… branch (REN-2897). */
export function branchGate(root, version) {
  const problems = [];
  const branch = git(root, ['rev-parse', '--abbrev-ref', 'HEAD']);
  if (!branch.startsWith('release/')) problems.push(`on ${branch}, not a release/… branch`);
  try {
    git(root, ['fetch', '-q', 'origin', 'main']);
    let onMain = false;
    try {
      git(root, ['merge-base', '--is-ancestor', 'HEAD', 'FETCH_HEAD']);
      onMain = true;
    } catch {}
    if (onMain) problems.push('HEAD is already on main, so stable already has these copies');
    let mainVersion;
    try {
      mainVersion = JSON.parse(git(root, ['show', 'FETCH_HEAD:.claude-plugin/plugin.json'])).version;
    } catch {}
    if (mainVersion === version) problems.push(`main's plugin.json already says ${version}`);
  } catch {
    problems.push('could not fetch origin/main');
  }
  return problems.length ? refuse(problems.join('; ')) : pass(`${branch} is unmerged`);
}

// Wording that offers an Impeccable sign-in, account or Pro (not advice about
// sign-in screens in the person's own app). Outside code spans, a paragraph
// holding it must also name a backticked engine directive
// (`ACCOUNT: not signed in`), the only way skill text can key on the
// server-side launch flag; or be listed, with its reason, in
// scripts/release-signed-out-allowlist.json. Inside a code span it quotes
// engine output, which the engine gates itself.
const OFFER = /\bimpeccable (?:login|logout|whoami)\b|\bsign(?:s|ed|ing)?[ -]?(?:in|up)\b(?=[^.\n]{0,60}\bImpeccable\b)|\b(?:to|into|with) Impeccable\b(?=[^.\n]{0,20}\bsign)|\bImpeccable (?:Pro|account)\b|\byour Impeccable (?:account|plan|subscription)\b|\bPro (?:plan|account|tier|subscription)\b/i;
// The engine lines printed only when the account server says sign-in is open
// (CLAUDE.md "Launch flags"). Any other directive says nothing about the flag,
// so it cannot excuse an offer. Add a line here only when the engine prints it
// solely behind that flag.
export const FLAG_GATED_DIRECTIVES = ['ACCOUNT: not signed in'];
const ENGINE_LINE = new RegExp(FLAG_GATED_DIRECTIVES.map((d) => `\`${d.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\``).join('|'));
const CODE_SPAN = /`[^`\n]*`/g;

function markdownFiles(dir) {
  const out = [];
  const walk = (d) => {
    for (const name of readdirSync(d)) {
      const p = path.join(d, name);
      if (statSync(p).isDirectory()) walk(p);
      else if (name.endsWith('.md')) out.push(p);
    }
  };
  if (existsSync(dir)) walk(dir);
  return out.sort();
}

/** Blank-line-separated paragraphs with the 1-based line each starts on. */
export function paragraphs(text) {
  const out = [];
  let current = null;
  text.split('\n').forEach((line, i) => {
    if (line.trim() === '') {
      current = null;
    } else if (current) {
      current.text += `\n${line}`;
    } else {
      current = { start: i + 1, text: line };
      out.push(current);
    }
  });
  return out;
}

export function signedOutGate(root) {
  let allow = {};
  try {
    allow = readJson(root, 'scripts/release-signed-out-allowlist.json');
  } catch {}
  const findings = [];
  const files = [...markdownFiles(path.join(root, 'skill')), ...['README.md', 'README.npm.md'].map((f) => path.join(root, f)).filter(existsSync)];
  for (const file of files) {
    const rel = path.relative(root, file).split(path.sep).join('/');
    for (const { start, text } of paragraphs(readFileSync(file, 'utf8'))) {
      // Same length, so match positions still map to lines.
      const prose = text.replace(CODE_SPAN, (m) => ' '.repeat(m.length));
      const hit = prose.match(OFFER);
      if (hit && !ENGINE_LINE.test(text)) {
        const at = start + text.slice(0, hit.index).split('\n').length - 1;
        const key = `${rel}: ${hit[0]}`;
        if (!Object.hasOwn(allow, key)) findings.push(`${rel}:${at} "${hit[0]}"`);
      }
    }
  }
  return findings.length
    ? refuse(`shipped text offers sign-in, an account or Pro with no engine line gating it: ${findings.join(', ')}. Key it on a directive the engine prints only when sign-in is open, or add "<file>: <phrase>" with a reason to scripts/release-signed-out-allowlist.json.`)
    : pass(`${files.length} files scanned`);
}

// Release notes and the changelog entry go out the moment a release is tagged,
// beta included: a GitHub prerelease is public. cli-v4.13.3's first bullet
// named Pro before launch, and someone saw it. So while the account server
// says sign-in is off, notes that name Pro, an account, signing in or a
// subscription stop the release unless --allow-prelaunch-copy says the words
// were meant. "Pro" is matched with its capital so "pro tip" does not trip it.
const PRELAUNCH_WORDS = [
  /\bPro\b/g,
  /\baccounts?\b/gi,
  /\bsign(?:s|ed|ing)?[\s\u00a0-]*(?:in|up)\b/gi,
  /\blog(?:s|ged|ging)?[\s\u00a0-]*in\b/gi,
  /\bsubscri(?:be[sd]?|bing|ptions?)\b/gi,
];

export const PRODUCTION_ACCOUNT_URL = 'https://api.impeccable.style';

/**
 * The launch flag: true only when the account server's metadata says
 * `impeccable_sign_in_open: true` (REN-3177: `impeccable_sign_in_offered`, which
 * released CLIs read, stays false for good). A missing field, no network or any
 * error counts as off (CLAUDE.md "Launch flags"), which here means the check
 * runs. IMPECCABLE_ACCOUNT_URL points it at another server, as the engine does.
 */
export async function signInOffered(base = process.env.IMPECCABLE_ACCOUNT_URL || PRODUCTION_ACCOUNT_URL, { timeoutMs = 10000 } = {}) {
  try {
    const res = await fetch(`${base.replace(/\/+$/, '')}/.well-known/oauth-authorization-server`, { signal: AbortSignal.timeout(timeoutMs) });
    if (!res.ok) return false;
    return (await res.json())?.impeccable_sign_in_open === true;
  } catch {
    return false;
  }
}

/** Each pre-launch word in `text`, with the 1-based line (one rendered item per line) it is on. */
export function prelaunchWords(text) {
  const found = [];
  text.split('\n').forEach((line, i) => {
    const hits = PRELAUNCH_WORDS.flatMap((re) => [...line.matchAll(re)]).sort((a, b) => a.index - b.index);
    for (const m of hits) found.push({ line: i + 1, word: m[0] });
  });
  return found;
}

/**
 * Release notes (and the changelog entry they come from) name no pre-launch
 * feature while sign-in is off. `offered` is signInOffered()'s answer;
 * `allow` is --allow-prelaunch-copy.
 */
export function prelaunchCopyGate(text, { offered, allow = false } = {}) {
  if (offered) return pass('sign-in is open, so the notes may name Pro and accounts');
  const found = prelaunchWords(text);
  if (!found.length) return pass('the changelog entry names no Pro, account, sign-in or subscription');
  const list = found.map(({ line, word }) => `item ${line} "${word}"`).join(', ');
  if (allow) return pass(`--allow-prelaunch-copy: shipping pre-launch words on purpose (${list})`);
  return refuse(`sign-in is not open yet, and the changelog entry these release notes come from names ${list}. Release notes and the changelog entry are public the moment the release is tagged, prerelease or not. Reword the entry, or pass --allow-prelaunch-copy if the words are meant to ship before launch.`);
}

/** Runs every gate; returns [{ id, ok, detail }]. */
export function runGates(root, {
  version,
  engineVersion,
  channel = 'stable',
  autoBump = false,
  notes,
  offered = false,
  allowPrelaunch = false,
  cargo,
  changelog,
  allowExistingTagsAtHead = false,
  integrities,
} = {}) {
  const gates = [
    ['versions', () => (autoBump ? autoBumpVersionsGate(root, version) : versionsGate(root, version, { engineVersion }))],
    ['lock', () => lockGate(root, { cargo })],
    ['pro-keyring', () => proKeyringGate(root)],
    notes !== undefined
      ? ['notes', () => notesGate(notes, { offered, allowPrelaunch })]
      : ['changelog', () => changelogGate(root, version, changelog ? { file: changelog } : {})],
    ['tags', () => tagsGate(root, version, { engineVersion, allowExistingTagsAtHead, integrities })],
    ...(channel === 'beta' && !autoBump ? [['branch', () => branchGate(root, version)]] : []),
    ['signed-out', () => signedOutGate(root)],
  ];
  return gates.map(([id, gate]) => {
    try {
      return { id, ...gate() };
    } catch (error) {
      return { id, ok: false, detail: `the gate itself failed: ${error.message}` };
    }
  });
}

async function main(argv) {
  const value = (name) => {
    const i = argv.findIndex((a) => a === name || a.startsWith(`${name}=`));
    if (i === -1) return undefined;
    return argv[i].includes('=') ? argv[i].split('=').slice(1).join('=') : argv[i + 1];
  };
  const version = value('--version');
  const engineVersion = value('--engine-version');
  const channel = value('--channel') ?? 'stable';
  if (engineVersion !== undefined && !/^\d+\.\d+\.\d+$/.test(engineVersion)) {
    console.error('--engine-version must be X.Y.Z');
    return 2;
  }
  if (!version || !/^\d+\.\d+\.\d+$/.test(version)) {
    console.error('usage: release-gates.mjs --version X.Y.Z [--auto-bump] [--notes-file <file>] [--allow-prelaunch-copy] [--channel beta] [--root <dir>] [--changelog <file>] [--json]');
    return 2;
  }
  if (!['stable', 'beta'].includes(channel)) {
    console.error(`unknown channel ${JSON.stringify(channel)}; use beta or leave it out`);
    return 2;
  }
  const root = value('--root') ? path.resolve(value('--root')) : ROOT;
  const changelog = value('--changelog');
  const notesFile = value('--notes-file');
  const autoBump = argv.includes('--auto-bump');
  const allowPrelaunch = argv.includes('--allow-prelaunch-copy');
  const allowExistingTagsAtHead = argv.includes('--allow-existing-tags-at-head');
  let notes;
  let offered = false;
  if (notesFile !== undefined) {
    notes = existsSync(path.resolve(notesFile)) ? readFileSync(path.resolve(notesFile), 'utf8') : '';
    offered = await signInOffered();
  }
  let integrities;
  if (allowExistingTagsAtHead) {
    const engineTag = `engine-v${engineVersion ?? version}`;
    try {
      const target = git(root, ['rev-parse', '-q', '--verify', `refs/tags/${engineTag}^{commit}`]);
      const head = git(root, ['rev-parse', 'HEAD']);
      if (target !== head) {
        const changed = git(root, ['diff', '--name-only', '--no-renames', `${target}..${head}`]);
        if (changed.split('\n').includes('bun.lock')) {
          integrities = await fetchEngineIntegrities(engineVersion ?? version).catch(() => undefined);
        }
      }
    } catch {}
  }
  const results = runGates(root, {
    version,
    engineVersion,
    channel,
    autoBump,
    notes,
    offered,
    allowPrelaunch,
    changelog: changelog && path.resolve(changelog),
    allowExistingTagsAtHead,
    integrities,
  });
  if (argv.includes('--json')) {
    console.log(JSON.stringify({ version, channel, ok: results.every((r) => r.ok), gates: results }, null, 2));
  } else {
    for (const r of results) console.log(`${r.ok ? '✓' : '✗'} ${r.id}: ${r.detail}`);
  }
  return results.every((r) => r.ok) ? 0 : 1;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then((code) => process.exit(code));
}
