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

import path from 'node:path';
import { fileURLToPath } from 'node:url';
import fs from 'node:fs';
import { github, until, NeedsPerson, mergeOrEnqueue } from './release-pro.mjs';
import { releaseToken } from './lib/app-token.mjs';

export const IMPECCABLE = 'pbakaus/impeccable';
export const SITE = 'renaissance-geek-inc/impeccable-site';
export const POINTER = 'published-skill-beta.json';

const b64 = (s) => Buffer.from(s).toString('base64');
const unb64 = (s) => Buffer.from(s, 'base64').toString('utf8');

async function fileAt(api, repo, file, ref) {
  try {
    const doc = await api('GET', `/repos/${repo}/contents/${file}?ref=${encodeURIComponent(ref)}`);
    return { text: unb64(doc.content), sha: doc.sha };
  } catch (e) {
    if (e.status === 404) return null;
    throw e;
  }
}

/** Commits `text` as skill/scripts/engine-checksums.txt on `branch`; a no-op when it already says so. */
export async function checksumsToReleaseBranch(api, { branch, text, log = console.log }) {
  if (!branch.startsWith('release/')) throw new Error(`refusing to write checksums to ${branch}: only a release/… branch, never main`);
  const file = 'skill/scripts/engine-checksums.txt';
  const current = await fileAt(api, IMPECCABLE, file, branch);
  if (current?.text === text) {
    log(`✓ ${branch} already carries these checksums`);
    return false;
  }
  const engine = text.split('\n').find((l) => l && !l.startsWith('#'))?.split(' ')[0];
  await api('PUT', `/repos/${IMPECCABLE}/contents/${file}`, {
    message: `Record engine ${engine} checksums from the release run`,
    content: b64(text),
    branch,
    ...(current ? { sha: current.sha } : {}),
  });
  log(`✓ committed engine ${engine} checksums to ${branch}`);
  return true;
}

/** The pointer JSON exactly as the site's skill:publish-pointer writes it. */
export const pointerJson = (version, sha256) => `${JSON.stringify({ skills: version, sha256 }, null, 2)}\n`;

const cmp = (a, b) => {
  const [x, y] = [a, b].map((v) => v.split('.').map(Number));
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] < y[i] ? -1 : 1;
  return 0;
};

/** Opens, checks and merges the beta pointer PR, then waits for the live site to serve it. */
export async function moveBetaPointer(api, { version, sha256, ticket, log = console.log, sleep, now, minutes = 1, served = liveBeta }) {
  if (!/^[0-9a-f]{64}$/.test(sha256)) throw new Error('sha256 must be the bundle digest, 64 hex');
  const body = pointerJson(version, sha256);
  const stable = await fileAt(api, SITE, 'published-skill.json', 'main');
  const stableVersion = stable && JSON.parse(stable.text).skills;
  if (stableVersion && cmp(version, stableVersion) < 0) throw new NeedsPerson(`beta ${version} is older than stable ${stableVersion}`);
  const opts = (m) => ({ timeoutMs: m * 60_000 * minutes, everyMs: 60_000 * minutes, sleep, now });
  const onMain = await fileAt(api, SITE, POINTER, 'main');
  if (onMain?.text !== body) {
    const branch = `bot/beta-pointer-${version}`;
    const { object } = await api('GET', `/repos/${SITE}/git/ref/heads/main`);
    try {
      await api('POST', `/repos/${SITE}/git/refs`, { ref: `refs/heads/${branch}`, sha: object.sha });
    } catch (e) {
      if (e.status !== 422) throw e; // the branch exists from an earlier attempt
    }
    const onBranch = await fileAt(api, SITE, POINTER, branch);
    if (onBranch?.text !== body) {
      await api('PUT', `/repos/${SITE}/contents/${POINTER}`, { message: `Beta pointer: ${version}`, content: b64(body), branch, ...(onBranch ? { sha: onBranch.sha } : {}) });
    }
    const open = await api('GET', `/repos/${SITE}/pulls?state=open&head=${encodeURIComponent(`renaissance-geek-inc:${branch}`)}`);
    const pr = open[0] ?? await api('POST', `/repos/${SITE}/pulls`, {
      title: `Beta pointer: ${version}`,
      head: branch,
      base: 'main',
      body: `${ticket ? `${ticket}: ` : ''}Moves the beta pointer to ${version} (universal.zip sha256 ${sha256}). Opened by impeccable's release workflow after the release and its Pro build; the site build re-verifies the signed bundle. Merged by the workflow when the diff is only ${POINTER} and every check passed.`,
    });
    const files = await api('GET', `/repos/${SITE}/pulls/${pr.number}/files?per_page=100`);
    if (files.length !== 1 || files[0].filename !== POINTER || files[0].previous_filename) {
      throw new NeedsPerson(`impeccable-site#${pr.number} changes more than ${POINTER}: ${files.map((f) => f.filename).join(', ')}`);
    }
    const current = await api('GET', `/repos/${SITE}/pulls/${pr.number}`);
    const head = current.head.sha;
    const state = await until(`impeccable-site#${pr.number}'s checks`, async () => {
      const { check_runs: runs } = await api('GET', `/repos/${SITE}/commits/${head}/check-runs?per_page=100`);
      if (!runs.length || runs.some((r) => r.status !== 'completed')) return null;
      const bad = runs.filter((r) => !['success', 'skipped', 'neutral'].includes(r.conclusion));
      return bad.length ? `checks failed: ${bad.map((r) => `${r.name} (${r.conclusion})`).join(', ')}` : 'success';
    }, opts(45));
    if (state !== 'success') throw new NeedsPerson(`impeccable-site#${pr.number}: ${state}`);
    await mergeOrEnqueue(api, SITE, current, { log, sleep, now, minutes });
  } else {
    log(`✓ impeccable-site main already points beta at ${version}`);
  }
  await until(`impeccable.style to serve beta ${version}`, async () => (await served()) === version, opts(45));
  log(`✓ https://impeccable.style/api/version serves beta ${version}`);
}

async function liveBeta() {
  try {
    const res = await fetch('https://impeccable.style/api/version', { headers: { 'cache-control': 'no-cache' } });
    return res.ok ? (await res.json()).beta : undefined;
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
    await checksumsToReleaseBranch(api, { branch: value('--branch') ?? '', text: fs.readFileSync(value('--file'), 'utf8') });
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
