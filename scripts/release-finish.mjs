#!/usr/bin/env node
/**
 * The release workflow's last two steps (REN-2842), after pro.
 *
 *   node scripts/release-finish.mjs checksums --branch release/X.Y.Z --file skill/scripts/engine-checksums.txt
 *   node scripts/release-finish.mjs beta-pointer --version X.Y.Z --sha256 <universal.zip sha256>
 *
 * Both mint renewing impeccable-release app tokens from RELEASE_APP_ID and
 * RELEASE_APP_PRIVATE_KEY (scripts/lib/app-token.mjs), scoped to the one
 * repository each writes: pbakaus/impeccable (contents: write) for checksums,
 * renaissance-geek-inc/impeccable-site (contents, pull requests: write;
 * checks: read) for the pointer. A fixed GH_TOKEN works for short runs.
 *
 * checksums     commits this run's recorded engine-checksums.txt to the release
 *               branch, which never merges before promotion (REN-2897). Main
 *               keeps the checksums for the engine it pins (CI's
 *               engine-release-ready compares them with main's ENGINE_VERSION),
 *               so the promote pull request brings the new checksums together
 *               with ENGINE_VERSION and the copies. The commit also starts
 *               sync-generated-output.yml, which refreshes the copies.
 * beta-pointer  opens an impeccable-site PR whose whole diff is
 *               published-skill-beta.json naming this release, merges it once
 *               the site's checks passed (its build re-verifies the signed
 *               bundle), and waits until https://impeccable.style/api/version
 *               serves it as beta. Anything else stops for a person.
 */

import { createHash } from 'node:crypto';
import { checkRecorded } from './release-publish-skill.mjs';
import { CHECKSUM_COPY_RE, bunLockDiffOk } from './release-gates.mjs';
import { ENGINE_TARGETS } from './fetch-engine.mjs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import fs from 'node:fs';
import { github, until, NeedsPerson, mergeOrEnqueue } from './release-pro.mjs';
import { releaseToken } from './lib/app-token.mjs';

export const IMPECCABLE = 'pbakaus/impeccable';
export const SITE = 'renaissance-geek-inc/impeccable-site';
export const POINTER = 'published-skill-beta.json';
const VERSION_RE = /^\d+\.\d+\.\d+$/;
const SRI_SHA512_RE = /^sha512-[A-Za-z0-9+/]{86}==$/;
const RETRYABLE_SITE_CHECKS = new Set(['Cloudflare Pages', 'preview']);

const b64 = (s) => Buffer.from(s).toString('base64');
const unb64 = (s) => Buffer.from(s, 'base64').toString('utf8');
const blobSha = (text) => {
  const buf = Buffer.from(text);
  return createHash('sha1').update(Buffer.concat([Buffer.from(`blob ${buf.length}\0`), buf])).digest('hex');
};

/** Fetch published npm dist.integrity (sha512 SRI) for all five @impeccable/cli-<target>@<engine> packages. */
export async function fetchEngineIntegrities(engine, { fetchImpl = fetch } = {}) {
  if (!VERSION_RE.test(engine ?? '')) throw new Error(`invalid engine version: ${engine}`);
  const out = {};
  for (const target of ENGINE_TARGETS) {
    const pkg = `@impeccable/cli-${target}`;
    const url = `https://registry.npmjs.org/${encodeURIComponent(pkg)}/${encodeURIComponent(engine)}`;
    const res = await fetchImpl(url, { headers: { 'cache-control': 'no-cache', 'user-agent': 'impeccable-release' } });
    if (!res.ok) throw new Error(`failed to fetch npm metadata for ${pkg}@${engine}: HTTP ${res.status}`);
    const doc = await res.json();
    const integrity = doc?.dist?.integrity;
    if (typeof integrity !== 'string' || !SRI_SHA512_RE.test(integrity)) {
      throw new Error(`missing or invalid dist.integrity for ${pkg}@${engine}`);
    }
    out[pkg] = integrity;
  }
  return out;
}

const escapeRe = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/**
 * Rewrite only the five @impeccable/cli-<target> optionalDependencies and
 * packages entries in bun.lock to `engine` and their published sha512 SRI hashes.
 */
export function updateBunLockText(lockText, engine, integrities) {
  if (!VERSION_RE.test(engine ?? '')) throw new Error(`invalid engine version: ${engine}`);
  let out = lockText;
  for (const target of ENGINE_TARGETS) {
    const pkg = `@impeccable/cli-${target}`;
    const integrity = integrities?.[pkg];
    if (typeof integrity !== 'string' || !SRI_SHA512_RE.test(integrity)) {
      throw new Error(`missing or invalid integrity for ${pkg}@${engine}`);
    }
    const esc = escapeRe(pkg);
    const optRe = new RegExp(`("${esc}":\\s*")\\d+\\.\\d+\\.\\d+(")`, 'g');
    const optMatches = [...out.matchAll(optRe)];
    if (optMatches.length !== 1) throw new Error(`expected 1 optionalDependencies entry for ${pkg} in bun.lock, found ${optMatches.length}`);
    out = out.replace(optRe, `$1${engine}$2`);

    const pkgRe = new RegExp(`("${esc}":\\s*\\["${esc}@)\\d+\\.\\d+\\.\\d+(",\\s*"",\\s*\\{[^\\n]*\\},\\s*")sha512-[A-Za-z0-9+/]{86}==("\\])`, 'g');
    const pkgMatches = [...out.matchAll(pkgRe)];
    if (pkgMatches.length !== 1) throw new Error(`expected 1 packages entry for ${pkg} in bun.lock, found ${pkgMatches.length}`);
    out = out.replace(pkgRe, `$1${engine}$2${integrity}$3`);
  }
  if (!bunLockDiffOk(lockText, out, engine, integrities)) {
    throw new Error(`rewritten bun.lock failed bunLockDiffOk for engine ${engine}`);
  }
  return out;
}

async function fileAt(api, repo, file, ref) {
  try {
    const doc = await api('GET', `/repos/${repo}/contents/${file}?ref=${encodeURIComponent(ref)}`);
    return { text: unb64(doc.content), sha: doc.sha };
  } catch (e) {
    if (e.status === 404) return null;
    throw e;
  }
}

export { CHECKSUM_COPY_RE };

/** Atomically records verified checksums across every tracked distribution copy (and optionally bun.lock). */
export async function checksumsToReleaseBranch(api, { branch, text, expectedBase, lockfile = false, integrities, fetchImpl, log = console.log }) {
  if (!/^release\/[A-Za-z0-9._/-]+$/.test(branch) || branch.includes('..')) {
    throw new Error(`refusing to write checksums to ${branch}: only a release/… branch, never main`);
  }
  const engine = checkRecorded(text);
  const wantBlobSha = blobSha(text);
  const base = `/repos/${IMPECCABLE}`;
  const ref = await api('GET', `${base}/git/ref/heads/${branch}`);
  const branchSha = ref.object.sha;
  const sourceSha = expectedBase || branchSha;
  const sourceCommit = await api('GET', `${base}/git/commits/${sourceSha}`);
  const sourceTreeSha = sourceCommit.tree.sha;
  const sourceTree = await api('GET', `${base}/git/trees/${sourceTreeSha}?recursive=1`);
  if (sourceTree.truncated) throw new Error('refusing truncated checksum tree');
  const copies = sourceTree.tree.filter((e) => e.type === 'blob' && CHECKSUM_COPY_RE.test(e.path));
  for (const required of ['skill/scripts/engine-checksums.txt', 'plugin/skills/impeccable/scripts/engine-checksums.txt']) {
    if (!copies.some((e) => e.path === required)) throw new Error(`missing required checksum copy: ${required}`);
  }
  const stale = copies.filter((e) => e.sha !== wantBlobSha || e.mode !== '100644');
  let nextLockText = null;
  let lockStale = false;
  if (lockfile || integrities) {
    const lockEntry = sourceTree.tree.find((e) => e.type === 'blob' && e.path === 'bun.lock');
    if (!lockEntry) throw new Error('missing bun.lock in release branch tree');
    const currentLock = await fileAt(api, IMPECCABLE, 'bun.lock', sourceSha);
    if (!currentLock) throw new Error(`could not read bun.lock at ${sourceSha}`);
    const resolvedIntegrities = integrities ?? await fetchEngineIntegrities(engine, { fetchImpl });
    nextLockText = updateBunLockText(currentLock.text, engine, resolvedIntegrities);
    lockStale = lockEntry.sha !== blobSha(nextLockText) || lockEntry.mode !== '100644';
  }
  const buildTreeEntries = async () => {
    const entries = [];
    if (stale.length) {
      const blob = await api('POST', `${base}/git/blobs`, { content: b64(text), encoding: 'base64' });
      entries.push(...stale.map((e) => ({ path: e.path, mode: '100644', type: 'blob', sha: blob.sha })));
    }
    if (lockStale) {
      const lockBlob = await api('POST', `${base}/git/blobs`, { content: b64(nextLockText), encoding: 'base64' });
      entries.push({ path: 'bun.lock', mode: '100644', type: 'blob', sha: lockBlob.sha });
    }
    return entries;
  };
  if (expectedBase && branchSha !== expectedBase) {
    // Only reuse an already-created single-parent checksum commit whose tree
    // matches the exact tree derived from the verified base commit and was
    // authored by the impeccable-release GitHub App with a verified signature.
    const head = await api('GET', `${base}/commits/${branchSha}`);
    const parents = (head.parents ?? []).map((p) => p.sha);
    if (parents.length !== 1 || parents[0] !== expectedBase) {
      throw new Error(`refusing to commit/tag: ${branch} moved past the verified base commit with unexpected lineage`);
    }
    const verified = head.commit?.verification?.verified === true;
    const appAuthor = head.author?.login === 'impeccable-release[bot]';
    const appCommitter = head.committer?.login === 'web-flow' || head.committer?.login === 'impeccable-release[bot]';
    if (!verified || !appAuthor || !appCommitter) {
      throw new Error(`refusing to commit/tag: ${branch} head ${branchSha.slice(0, 7)} is not an authenticated impeccable-release[bot] commit`);
    }
    let expectedTreeSha = sourceTreeSha;
    const entries = await buildTreeEntries();
    if (entries.length) {
      const built = await api('POST', `${base}/git/trees`, { base_tree: sourceTreeSha, tree: entries });
      expectedTreeSha = built.sha;
    }
    if (head.commit?.tree?.sha !== expectedTreeSha) {
      throw new Error(`refusing to commit/tag: ${branch} moved past the verified base commit with unexpected changes`);
    }
    log(`✓ ${branch} already carries verified engine ${engine} checksums across all ${copies.length} copies${lockfile || integrities ? ' and bun.lock' : ''} (${branchSha.slice(0, 7)})`);
    return { changed: false, sha: branchSha, updated: 0, total: copies.length };
  }
  if (!stale.length && !lockStale) {
    log(`✓ ${branch} already carries engine ${engine} checksums across all ${copies.length} copies${lockfile || integrities ? ' and bun.lock' : ''} (${branchSha.slice(0, 7)})`);
    return { changed: false, sha: branchSha, updated: 0, total: copies.length };
  }
  const entries = await buildTreeEntries();
  const newTree = await api('POST', `${base}/git/trees`, { base_tree: sourceTreeSha, tree: entries });
  const newCommit = await api('POST', `${base}/git/commits`, {
    message: lockStale
      ? `Record engine ${engine} checksums and lockfile from the release run`
      : `Record engine ${engine} checksums from the release run`,
    tree: newTree.sha,
    parents: [sourceSha],
  });
  await api('PATCH', `${base}/git/refs/heads/${branch}`, { sha: newCommit.sha, force: false });
  log(`✓ committed engine ${engine} checksums to ${branch} (${stale.length}/${copies.length} copies${lockStale ? ' + bun.lock' : ''}, ${newCommit.sha.slice(0, 7)})`);
  return { changed: true, sha: newCommit.sha, updated: stale.length, total: copies.length, ...(lockStale ? { lockfileUpdated: true } : {}) };
}

/** The pointer JSON exactly as the site's skill:publish-pointer writes it (`--quiet` adds quiet). */
export const pointerJson = (version, sha256, { quiet = false } = {}) => `${JSON.stringify({ skills: version, sha256, ...(quiet ? { quiet: true } : {}) }, null, 2)}\n`;

export const STABLE_POINTER = 'published-skill.json';

export const cmp = (a, b) => {
  const [x, y] = [a, b].map((v) => v.split('.').map(Number));
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] < y[i] ? -1 : 1;
  return 0;
};

/**
 * Opens, checks and merges a site PR whose whole diff is one pointer file,
 * then waits for the live site to serve it. `channel` is beta (the release
 * run) or stable (promotion, REN-2843; `quiet` promotes without a notice).
 * Neither pointer may name a version older than stable.
 */
export async function movePointer(api, { channel, version, sha256, quiet = false, ticket, log = console.log, sleep, now, minutes = 1, served = liveVersion }) {
  if (!['beta', 'stable'].includes(channel)) throw new Error(`unknown channel ${channel}`);
  if (quiet && channel !== 'stable') throw new Error('only a stable promotion can be quiet');
  if (!/^[0-9a-f]{64}$/.test(sha256)) throw new Error('sha256 must be the bundle digest, 64 hex');
  const file = channel === 'beta' ? POINTER : STABLE_POINTER;
  const body = pointerJson(version, sha256, { quiet });
  const stable = await fileAt(api, SITE, STABLE_POINTER, 'main');
  const stableVersion = stable && JSON.parse(stable.text).skills;
  if (stableVersion && cmp(version, stableVersion) < 0) throw new NeedsPerson(`${channel} ${version} is older than stable ${stableVersion}`);
  const opts = (m) => ({ timeoutMs: m * 60_000 * minutes, everyMs: 60_000 * minutes, sleep, now });
  const title = `${channel === 'beta' ? 'Beta' : 'Stable'} pointer: ${version}${quiet ? ' (quiet)' : ''}`;
  const onMain = await fileAt(api, SITE, file, 'main');
  if (onMain?.text !== body) {
    const branch = `bot/${channel}-pointer-${version}${quiet ? '-quiet' : ''}`;
    const { object } = await api('GET', `/repos/${SITE}/git/ref/heads/main`);
    try {
      await api('POST', `/repos/${SITE}/git/refs`, { ref: `refs/heads/${branch}`, sha: object.sha });
    } catch (e) {
      if (e.status !== 422) throw e; // the branch exists from an earlier attempt
    }
    const onBranch = await fileAt(api, SITE, file, branch);
    if (onBranch?.text !== body) {
      await api('PUT', `/repos/${SITE}/contents/${file}`, { message: title, content: b64(body), branch, ...(onBranch ? { sha: onBranch.sha } : {}) });
    }
    const open = await api('GET', `/repos/${SITE}/pulls?state=open&head=${encodeURIComponent(`renaissance-geek-inc:${branch}`)}`);
    const what = channel === 'beta'
      ? 'after the release and its Pro build'
      : `at promotion${quiet ? ', without an update notice (engines that know the quiet field skip UPDATE_AVAILABLE for this version)' : ''}`;
    const pr = open[0] ?? await api('POST', `/repos/${SITE}/pulls`, {
      title,
      head: branch,
      base: 'main',
      body: `${ticket ? `${ticket}: ` : ''}Moves the ${channel} pointer to ${version} (universal.zip sha256 ${sha256}). Opened by impeccable's release workflow ${what}; the site build re-verifies the signed bundle. Merged by the workflow when the diff is only ${file} and every check passed.`,
    });
    const files = await api('GET', `/repos/${SITE}/pulls/${pr.number}/files?per_page=100`);
    if (files.length !== 1 || files[0].filename !== file || files[0].previous_filename) {
      throw new NeedsPerson(`impeccable-site#${pr.number} changes more than ${file}: ${files.map((f) => f.filename).join(', ')}`);
    }
    let current = await api('GET', `/repos/${SITE}/pulls/${pr.number}`);
    let head = current.head.sha;
    let retriedChecks = null;
    const state = await until(`impeccable-site#${pr.number}'s checks`, async () => {
      const { check_runs: runs } = await api('GET', `/repos/${SITE}/commits/${head}/check-runs?per_page=100`);
      if (!runs.length || runs.some((r) => r.status !== 'completed')) return null;
      if (retriedChecks && [...retriedChecks].some((name) => !runs.some((r) => r.name === name))) return null;
      const bad = runs.filter((r) => (
        retriedChecks?.has(r.name)
          ? r.conclusion !== 'success'
          : !['success', 'skipped', 'neutral'].includes(r.conclusion)
      ));
      if (bad.length > 0 && bad.every((r) => RETRYABLE_SITE_CHECKS.has(r.name)) && !retriedChecks) {
        retriedChecks = new Set(bad.map((r) => r.name));
        const commit = await api('GET', `/repos/${SITE}/git/commits/${head}`);
        const emptyCommit = await api('POST', `/repos/${SITE}/git/commits`, {
          message: 'Retrigger Cloudflare Pages build',
          tree: commit.tree.sha,
          parents: [head],
        });
        await api('PATCH', `/repos/${SITE}/git/refs/heads/${branch}`, { sha: emptyCommit.sha });
        log(`→ retrying transient ${[...retriedChecks].join(', ')} failure on ${SITE}#${pr.number} (${emptyCommit.sha.slice(0, 7)})`);
        head = emptyCommit.sha;
        current = { ...current, head: { ...current.head, sha: emptyCommit.sha } };
        return null;
      }
      return bad.length ? `checks failed: ${bad.map((r) => `${r.name} (${r.conclusion})`).join(', ')}` : 'success';
    }, opts(45));
    if (state !== 'success') throw new NeedsPerson(`impeccable-site#${pr.number}: ${state}`);
    await mergeOrEnqueue(api, SITE, current, { log, sleep, now, minutes });
  } else {
    log(`✓ impeccable-site main already points ${channel} at ${version}`);
  }
  // Live: stable is `skills` (and `quiet` names it when quiet); beta is `beta`.
  const live = (v) => (channel === 'beta' ? v?.beta === version : v?.skills === version && (v?.quiet === version) === quiet);
  await until(`impeccable.style to serve ${channel} ${version}`, async () => live(await served()), opts(45));
  log(`✓ https://impeccable.style/api/version serves ${channel} ${version}${quiet ? ' (quiet)' : ''}`);
}

/** The release run's beta pointer (REN-2842). */
export const moveBetaPointer = (api, { served, ...opts }) => movePointer(api, {
  ...opts,
  channel: 'beta',
  // Tests and older callers pass `served` as the beta version alone.
  ...(served ? { served: async () => { const v = await served(); return typeof v === 'object' ? v : { beta: v }; } } : {}),
});

export async function liveVersion() {
  try {
    const res = await fetch(`https://impeccable.style/api/version?t=${Date.now()}`, { headers: { 'cache-control': 'no-cache' } });
    return res.ok ? await res.json() : undefined;
  } catch {
    return undefined;
  }
}

async function main(argv) {
  const [command, ...rest] = argv;
  const value = (name) => {
    const i = rest.indexOf(name);
    return i === -1 ? undefined : rest[i + 1];
  };
  if (command === 'checksums') {
    const api = github(releaseToken(IMPECCABLE, { contents: 'write' }));
    const branch = value('--branch') ?? '';
    const text = fs.readFileSync(value('--file'), 'utf8');
    const result = await checksumsToReleaseBranch(api, {
      branch, text, expectedBase: value('--base'), lockfile: rest.includes('--lockfile'),
    });
    if (process.env.GITHUB_OUTPUT) fs.appendFileSync(process.env.GITHUB_OUTPUT, `tag_sha=${result.sha}\n`);
  } else if (command === 'beta-pointer') {
    const api = github(releaseToken(SITE, { contents: 'write', pull_requests: 'write', checks: 'read' }));
    const version = value('--version');
    if (!/^\d+\.\d+\.\d+$/.test(version ?? '')) throw new Error('--version X.Y.Z');
    await moveBetaPointer(api, { version, sha256: value('--sha256') ?? '', ticket: value('--ticket') });
  } else {
    throw new Error('usage: release-finish.mjs <checksums|beta-pointer> …');
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch((error) => {
    console.error(`${error instanceof NeedsPerson ? '::error title=Needs a person::' : '✗ '}${error.message}`);
    process.exit(error instanceof NeedsPerson ? 4 : 1);
  });
}
