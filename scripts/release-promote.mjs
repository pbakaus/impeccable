#!/usr/bin/env node
/**
 * Stable promotion: moves stable to a release that is already on beta.
 * release.yml runs `run` after beta smoke passes (and `gates` is runnable on
 * its own for diagnostics).
 *
 *   node scripts/release-promote.mjs gates --version X.Y.Z --root <checkout> --sha <commit> [--branch release/skill-X.Y.Z] [--json]
 *   node scripts/release-promote.mjs run   --version X.Y.Z --root <checkout> --sha <commit> [--branch …] --notify true|false [--ticket REN-N] [--notes-file path] [--base-sha sha]
 *
 * The script runs from the trusted revision release.yml was triggered from
 * (main), never from the release branch: the release branch is a separate
 * checkout at --root, pinned to --sha (fetched with its tags), and only read.
 * The approved job holds the app key and npm auth, so nothing a push to the
 * branch could change ever runs there, and the promote PR merges only the
 * pinned commit plus at most one commit to drop legacy publishConfig.
 *
 * gates (read-only):
 *   tag          skill-vX.Y.Z exists and the branch head descends from it
 *   branch-diff  since the tag, the branch changed only bookkeeping: the
 *                recorded checksums, the generated copies, and package.json's
 *                publishConfig (so main gets exactly what was released)
 *   engine       the branch's ENGINE_VERSION is published (five binaries,
 *                .sha256, npm platform packages) and its engine-checksums.txt
 *                matches every published .sha256 (check-engine-release)
 *   releases     engine-v and skill-v GitHub releases exist
 *   bundle       skill-vX.Y.Z's universal.zip is signed by a trusted key for
 *                exactly those bytes
 *   npm          impeccable@X.Y.Z is published
 *   beta-agrees  the beta the site serves and npm's beta tag name one version
 *   not-older    X.Y.Z is not older than the stable pointer
 *
 * run (after the approval), each step skipping what is already done, so a
 * rerun of the job picks up where a failure stopped:
 *   1. promote PR: drop any legacy publishConfig on the branch, open
 *      release/… -> main, recheck the diff, and merge only a clean, green head.
 *      A conflict or a red check stops for a person; the run never resolves
 *      either itself.
 *   2. npm: impeccable@X.Y.Z becomes latest, and beta too when it is newer.
 *   3. GitHub: engine-v and skill-v stop being prereleases; skill-v is latest.
 *   4. the stable pointer + changelog, last, since it is what tells users: one
 *      site PR updating published-skill.json (and site/pages/changelog.astro
 *      when release notes are supplied).
 *
 * Exit 4 means a person is needed (the message says what); 1 is an error.
 */

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { github, until, NeedsPerson, mergeOrEnqueue, verifyProReady, PRISTINE, PRISTINE_READ_PERMISSIONS } from './release-pro.mjs';
import { movePointer, cmp, IMPECCABLE, SITE, fetchEngineIntegrities } from './release-finish.mjs';
import { verifyEnvelope } from './release-publish-skill.mjs';
import { releaseToken } from './lib/app-token.mjs';
import { checkReleaseEnvironment } from './check-release-environment.mjs';
import { checkProRules, resolveCliBase } from './check-pro-rules.mjs';
import { bunLockDiffOk } from './release-gates.mjs';
import { BUMP_FILES } from './release-bump.mjs';

export { bunLockDiffOk };

const VERSION = /^\d+\.\d+\.\d+$/;
const CHECKSUMS = 'skill/scripts/engine-checksums.txt';
const BUMP_SET = new Set(BUMP_FILES);
export const defaultBranch = (version) => `release/skill-${version}`;

/** GENERATED_PATHS from sync-generated-output.yml: the copies the sync commits. */
export function generatedPaths(root) {
  const text = fs.readFileSync(path.join(root, '.github/workflows/sync-generated-output.yml'), 'utf8');
  const m = text.match(/GENERATED_PATHS:\s*>-\n((?:\s{4,}\S.*\n)+)/);
  if (!m) throw new Error('could not read GENERATED_PATHS from sync-generated-output.yml');
  return m[1].split('\n').map((l) => l.trim()).filter(Boolean);
}

/** Whether `file` is bookkeeping the branch may gain after the tag (or from baseSha in auto-bump mode). */
export function bookkeeping(file, generated, { allowBumpFiles = false } = {}) {
  return file === CHECKSUMS
    || file === 'package.json'
    || file === 'bun.lock'
    || (allowBumpFiles && BUMP_SET.has(file))
    || generated.some((g) => file === g || file.startsWith(`${g}/`));
}

/** package.json may differ from the tagged one only by dropping publishConfig. */
export function packageDiffOk(tagged, head) {
  const a = JSON.parse(tagged);
  const b = JSON.parse(head);
  delete a.publishConfig;
  delete b.publishConfig;
  return JSON.stringify(a) === JSON.stringify(b);
}

/** package.json without publishConfig, in the file's own format; null when there is none. */
export function withoutPublishConfig(text) {
  const pkg = JSON.parse(text);
  if (!Object.hasOwn(pkg, 'publishConfig')) return null;
  if (`${JSON.stringify(pkg, null, 2)}\n` !== text) throw new NeedsPerson('package.json is not in the 2-space format the run rewrites; drop publishConfig on the release branch by hand');
  delete pkg.publishConfig;
  return `${JSON.stringify(pkg, null, 2)}\n`;
}

export async function getJson(url, { token = process.env.GITHUB_TOKEN || process.env.GH_TOKEN || '', fetchImpl = fetch } = {}) {
  const headers = { 'cache-control': 'no-cache', 'user-agent': 'impeccable-release' };
  // Only send GitHub credentials to api.github.com; never forward tokens to npm or impeccable.style.
  if (token && new URL(url).hostname === 'api.github.com') {
    headers.authorization = `Bearer ${token}`;
    headers.accept = 'application/vnd.github+json';
  }
  const res = await fetchImpl(url, { headers });
  if (res.status === 404) return null;
  if (!res.ok) throw new Error(`${url}: ${res.status}`);
  return res.json();
}

async function getBytes(url) {
  const res = await fetch(url, { redirect: 'follow' });
  if (!res.ok) throw new Error(`${url}: ${res.status}`);
  return Buffer.from(await res.arrayBuffer());
}

/** The default effects `gates` reads through; tests replace them. */
export function liveDeps(root) {
  const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
  const releases = `https://github.com/${IMPECCABLE}/releases/download`;
  return {
    git,
    engineVersion: () => fs.readFileSync(path.join(root, 'ENGINE_VERSION'), 'utf8').trim(),
    engineIntegrities: (engine) => fetchEngineIntegrities(engine),
    generated: () => generatedPaths(root),
    checkEngine: async (version) => (await import('./check-engine-release.mjs')).checkEngineRelease({ version, root }),
    checkProRules: async (version) => checkProRules({ version, root, base: resolveCliBase(process.env) }),
    release: (tag) => getJson(`https://api.github.com/repos/${IMPECCABLE}/releases/tags/${tag}`),
    bundle: async (version) => ({
      zip: await getBytes(`${releases}/skill-v${version}/universal.zip`),
      sig: JSON.parse((await getBytes(`${releases}/skill-v${version}/universal.zip.sig.json`)).toString('utf8')),
    }),
    npm: () => getJson('https://registry.npmjs.org/impeccable'),
    site: () => getJson(`https://impeccable.style/api/version?t=${Date.now()}`),
    environment: () => checkReleaseEnvironment({ repo: process.env.GITHUB_REPOSITORY || IMPECCABLE, environment: 'release' }),
  };
}

/** Every promotion gate; returns { gates: [{ id, ok, detail }], sha256, engine }. */
export async function gates({ version, deps }) {
  const out = [];
  const gate = async (id, fn) => {
    try {
      const detail = await fn();
      out.push({ id, ok: true, detail });
    } catch (e) {
      out.push({ id, ok: false, detail: e.message });
    }
  };
  const tag = `skill-v${version}`;
  let tagSha;
  await gate('tag', () => {
    try {
      tagSha = deps.git('rev-parse', `${tag}^{commit}`);
    } catch {
      throw new Error(`${tag} does not exist`);
    }
    try {
      deps.git('merge-base', '--is-ancestor', tagSha, 'HEAD');
    } catch {
      throw new Error(`the branch head does not descend from ${tag} (${tagSha})`);
    }
    return `${tag} is ${tagSha}`;
  });
  const engine = deps.engineVersion();
  let integrities;
  await gate('branch-diff', async () => {
    if (!tagSha) throw new Error('no tag to compare with');
    const files = deps.git('diff', '--name-only', tagSha, 'HEAD').split('\n').filter(Boolean);
    const generated = deps.generated();
    const other = files.filter((f) => !bookkeeping(f, generated));
    if (other.length) throw new Error(`the branch changed more than bookkeeping since ${tag}: ${other.join(', ')}`);
    if (files.includes('package.json') && !packageDiffOk(deps.git('show', `${tagSha}:package.json`), deps.git('show', 'HEAD:package.json'))) {
      throw new Error(`package.json changed beyond publishConfig since ${tag}`);
    }
    if (files.includes('bun.lock')) {
      integrities = deps.engineIntegrities ? await deps.engineIntegrities(engine) : undefined;
      if (!bunLockDiffOk(deps.git('show', `${tagSha}:bun.lock`), deps.git('show', 'HEAD:bun.lock'), engine, integrities)) {
        throw new Error(`bun.lock changed beyond @impeccable/cli-*@${engine} since ${tag}`);
      }
    }
    return files.length ? `since ${tag}: ${files.length} bookkeeping files` : `the branch is ${tag}`;
  });
  await gate('engine', async () => {
    const r = await deps.checkEngine(engine);
    if (!r.ok) throw new Error(`engine ${engine}: ${r.missing.map((m) => m.what).join('; ')}`);
    return `engine ${engine}: five binaries, .sha256, npm packages, and the branch's checksums match`;
  });
  await gate('pro-rules', async () => {
    const r = await deps.checkProRules(engine);
    if (!r?.ok) throw new Error(r?.message || `Refusing to publish impeccable: production Pro rules for engine ${engine} are not published yet.`);
    return r.message;
  });
  await gate('releases', async () => {
    const missing = [];
    for (const t of [`engine-v${engine}`, tag]) if (!(await deps.release(t))) missing.push(t);
    if (missing.length) throw new Error(`no GitHub release ${missing.join(', ')}`);
    return `engine-v${engine}, ${tag}`;
  });
  let sha256;
  await gate('bundle', async () => {
    const { zip, sig } = await deps.bundle(version);
    const keyId = verifyEnvelope(zip, sig, version, deps.trustedKeys);
    sha256 = sig.sha256;
    return `universal.zip signed by ${keyId}, sha256 ${sha256}`;
  });
  const npm = await deps.npm().catch(() => null);
  await gate('npm', () => {
    if (!npm?.versions?.[version]) throw new Error(`impeccable@${version} is not on npm`);
    return `impeccable@${version} is published (latest ${npm['dist-tags'].latest}, beta ${npm['dist-tags'].beta ?? 'none'})`;
  });
  const site = await deps.site().catch(() => null);
  await gate('beta-agrees', () => {
    if (!site) throw new Error('could not read https://impeccable.style/api/version');
    const npmBeta = npm?.['dist-tags']?.beta;
    if (!site.beta) return `no beta pointer yet; npm beta is ${npmBeta ?? 'unset'}`;
    // A rerun after this promotion moved npm beta up to the version, before
    // the stable pointer (which raises the served beta) moved too.
    if (npmBeta === version && cmp(version, site.beta) >= 0) return `npm beta is already ${version}, the version being promoted (a rerun)`;
    if (site.beta !== npmBeta) throw new Error(`the site serves beta ${site.beta} but npm's beta tag is ${npmBeta ?? 'unset'}: they move together`);
    return `beta ${site.beta} on both`;
  });
  await gate('not-older', () => {
    if (!site) throw new Error('could not read the stable pointer');
    if (cmp(version, site.skills) < 0) throw new Error(`${version} is older than stable ${site.skills}`);
    return cmp(version, site.skills) === 0 ? `stable is already ${version} (a rerun)` : `stable ${site.skills} -> ${version}`;
  });
  await gate('environment', async () => {
    const r = await deps.environment();
    if (!r?.ok) throw new Error(r?.reason || 'release environment has no required reviewers');
    return `release environment requires ${r.reviewers.length} reviewer(s): ${r.reviewers.join(', ')}`;
  });
  return { gates: out, sha256, engine, tagSha, integrities };
}

const opts = ({ minutes = 1, sleep, now }, m) => ({ timeoutMs: m * 60_000 * minutes, everyMs: 60_000 * minutes, sleep, now });

async function fileAt(api, file, ref) {
  try {
    const doc = await api('GET', `/repos/${IMPECCABLE}/contents/${file}?ref=${encodeURIComponent(ref)}`);
    return { text: Buffer.from(doc.content, 'base64').toString('utf8'), sha: doc.sha };
  } catch (e) {
    if (e.status === 404) return null;
    throw e;
  }
}

/** Step 1: the promote PR, release/… -> main, merged only clean and green. */
export async function promotePr(api, { version, engine, integrities, branch, tagSha, pinnedSha, baseSha, generated, ticket, log = console.log, ...time }) {
  if (!branch.startsWith('release/')) throw new Error(`${branch} is not a release/… branch`);
  if (!/^[0-9a-f]{40}$/.test(pinnedSha ?? '')) throw new Error('promotePr needs the commit the gates checked');
  const merged = async () => {
    try {
      return ['identical', 'behind'].includes((await api('GET', `/repos/${IMPECCABLE}/compare/main...${encodeURIComponent(branch)}`)).status);
    } catch (e) {
      if (e.status !== 404) throw e;
      return ['identical', 'behind'].includes((await api('GET', `/repos/${IMPECCABLE}/compare/main...${pinnedSha}`)).status);
    }
  };
  if (await merged()) {
    log(`✓ main already contains ${branch}`);
    return;
  }
  // Only the commit the gates checked before the approval goes to main, plus the
  // one commit this run adds (only when a legacy branch still carries publishConfig).
  const head = (await api('GET', `/repos/${IMPECCABLE}/git/ref/heads/${encodeURIComponent(branch)}`)).object.sha;
  let expectedHead = pinnedSha;
  const pkg = await fileAt(api, 'package.json', pinnedSha);
  const dropped = withoutPublishConfig(pkg.text);
  if (head !== pinnedSha) {
    // A rerun of this job after it already dropped publishConfig: the head is
    // that one commit on the pinned one, changing package.json alone.
    const since = await api('GET', `/repos/${IMPECCABLE}/compare/${pinnedSha}...${head}`);
    const own = since.status === 'ahead' && since.ahead_by === 1 && (since.files ?? []).map((f) => f.filename).join() === 'package.json';
    if (!own || withoutPublishConfig((await fileAt(api, 'package.json', head)).text) !== null) {
      throw new NeedsPerson(`${branch} moved since the gates checked it (${pinnedSha}, now ${head}): rerun the whole workflow so the gates check the new head`);
    }
    expectedHead = head;
    log(`✓ ${branch} already dropped publishConfig (${head})`);
  } else if (dropped) {
    const res = await api('PUT', `/repos/${IMPECCABLE}/contents/package.json`, { message: `Promote ${version}: drop the beta publishConfig`, content: Buffer.from(dropped).toString('base64'), branch, sha: pkg.sha });
    if (res?.commit?.parents?.[0]?.sha !== pinnedSha) throw new NeedsPerson(`dropping publishConfig did not land directly on ${pinnedSha}: ${branch} moved; rerun the whole workflow`);
    expectedHead = res.commit.sha;
    log(`✓ dropped publishConfig on ${branch} (${expectedHead})`);
  }
  const open = await api('GET', `/repos/${IMPECCABLE}/pulls?state=open&base=main&head=${encodeURIComponent(`pbakaus:${branch}`)}`);
  let pr = open[0] ?? await api('POST', `/repos/${IMPECCABLE}/pulls`, {
    title: `Promote ${version} to stable`,
    head: branch,
    base: 'main',
    body: `${ticket ? `${ticket}: promotes` : 'Promotes'} ${version} to stable. Brings ${branch} to main: the released versions, ENGINE_VERSION, the recorded engine checksums and the regenerated copies that marketplace and \`npx skills\` installs read. Opened by release.yml after approval; merged by it only when it merges cleanly and every check passed.\n\nOpened by impeccable's release workflow (AI-assisted tooling).`,
  });
  log(`→ promote PR #${pr.number}`);
  // The head can't be checked until GitHub has computed mergeability and CI has run on it.
  pr = await until(`#${pr.number}'s mergeability`, async () => {
    const cur = await api('GET', `/repos/${IMPECCABLE}/pulls/${pr.number}`);
    return cur.mergeable === null ? null : cur;
  }, opts(time, 15));
  if (pr.head.sha !== expectedHead) throw new NeedsPerson(`#${pr.number}'s head is ${pr.head.sha}, not the checked ${expectedHead}: ${branch} moved; rerun the whole workflow`);
  if (pr.mergeable === false || pr.mergeable_state === 'dirty') throw new NeedsPerson(`#${pr.number} does not merge cleanly into main: resolve the conflict on ${branch} (the run never does), then rerun the whole workflow`);
  const [tagged, merging] = await Promise.all([fileAt(api, 'package.json', tagSha), fileAt(api, 'package.json', pr.head.sha)]);
  if (!packageDiffOk(tagged.text, merging.text)) throw new NeedsPerson(`package.json at ${pr.head.sha} differs from skill-v${version}'s beyond publishConfig`);
  const diff = await api('GET', `/repos/${IMPECCABLE}/compare/${tagSha}...${pr.head.sha}`);
  const diffFiles = (diff.files ?? []).map((f) => f.filename);
  const other = diffFiles.filter((f) => !bookkeeping(f, generated));
  if (other.length) throw new NeedsPerson(`${branch} changed more than bookkeeping since skill-v${version}: ${other.join(', ')}`);
  if (baseSha) {
    const baseDiff = await api('GET', `/repos/${IMPECCABLE}/compare/${baseSha}...${pr.head.sha}`);
    const baseOther = (baseDiff.files ?? []).map((f) => f.filename).filter((f) => !bookkeeping(f, generated, { allowBumpFiles: true }));
    if (baseOther.length) throw new NeedsPerson(`${branch} changed more than release bookkeeping since ${baseSha.slice(0, 7)}: ${baseOther.join(', ')}`);
  }
  if (diffFiles.includes('bun.lock')) {
    const [taggedLock, mergingLock] = await Promise.all([fileAt(api, 'bun.lock', tagSha), fileAt(api, 'bun.lock', pr.head.sha)]);
    if (!taggedLock || !mergingLock || !bunLockDiffOk(taggedLock.text, mergingLock.text, engine, integrities)) {
      throw new NeedsPerson(`bun.lock at ${pr.head.sha} differs from skill-v${version}'s beyond @impeccable/cli-*@${engine}`);
    }
  }
  const state = await until(`#${pr.number}'s checks`, async () => {
    const { check_runs: runs } = await api('GET', `/repos/${IMPECCABLE}/commits/${pr.head.sha}/check-runs?per_page=100`);
    if (!runs.length || runs.some((r) => r.status !== 'completed')) return null;
    const bad = runs.filter((r) => !['success', 'skipped', 'neutral'].includes(r.conclusion));
    return bad.length ? `checks failed: ${bad.map((r) => `${r.name} (${r.conclusion})`).join(', ')}` : 'success';
  }, opts(time, 120));
  if (state !== 'success') throw new NeedsPerson(`#${pr.number}: ${state}. Fix it on ${branch}, then rerun the whole workflow`);
  await mergeOrEnqueue(api, IMPECCABLE, pr, { log, ...time });
  await until(`main to contain ${branch}`, merged, opts(time, 15));
}

/** Step 2: npm latest (and beta, when this is newer) name the version. */
export function npmTags(version, {
  npm,
  token = process.env.NODE_AUTH_TOKEN,
  oidc = Boolean(process.env.ACTIONS_ID_TOKEN_REQUEST_URL),
  log = console.log,
} = {}) {
  if (!VERSION.test(version ?? '')) throw new Error(`invalid version for npmTags: ${version}`);
  const runNpm = npm ?? ((args) => {
    const env = { ...process.env };
    delete env.RELEASE_APP_ID;
    delete env.RELEASE_APP_PRIVATE_KEY;
    delete env.GITHUB_TOKEN;
    delete env.GH_TOKEN;
    if (!token) delete env.NODE_AUTH_TOKEN;
    return execFileSync('npm', args, { encoding: 'utf8', env, shell: process.platform === 'win32' }).trim();
  });
  const tags = JSON.parse(runNpm(['view', 'impeccable', 'dist-tags', '--json']));
  const moves = [];
  if (tags.latest !== version) moves.push('latest');
  if (!tags.beta || cmp(version, tags.beta) > 0) moves.push('beta');
  if (!moves.length) {
    log(`✓ npm latest and beta already name ${version}`);
    return [];
  }
  const manual = moves.map((t) => `npm dist-tag add impeccable@${version} ${t}`).join(' and ');
  if (!token && !oidc) {
    throw new NeedsPerson(`npm needs ${manual}, and this environment has no npm token or OIDC: run that yourself, then rerun this job`);
  }
  for (const t of moves) {
    try {
      runNpm(['dist-tag', 'add', `impeccable@${version}`, t]);
    } catch (e) {
      if (!token && oidc) {
        throw new NeedsPerson(`npm dist-tag via OIDC failed (${String(e.message || e).split('\n')[0]}): enable "Allow npm dist-tag" on npmjs.com for this trusted publisher, or run ${manual} yourself, then rerun this job`);
      }
      throw e;
    }
    log(`✓ npm ${t} -> impeccable@${version}`);
  }
  const after = JSON.parse(runNpm(['view', 'impeccable', 'dist-tags', '--json']));
  if (after.latest !== version) throw new Error(`npm latest is ${after.latest} after the move`);
  return moves;
}

/** Step 3: engine-v and skill-v are full releases; skill-v is the repository's latest. */
export async function fullReleases(api, { version, engine, log = console.log }) {
  for (const tag of [`engine-v${engine}`, `skill-v${version}`]) {
    const r = await api('GET', `/repos/${IMPECCABLE}/releases/tags/${tag}`);
    const latest = tag.startsWith('skill-v');
    if (!r.prerelease && !latest) {
      log(`✓ ${tag} is already a full release`);
      continue;
    }
    await api('PATCH', `/repos/${IMPECCABLE}/releases/${r.id}`, { prerelease: false, make_latest: latest ? 'true' : 'false' });
    log(`✓ ${tag} is a full release${latest ? ', and latest' : ''}`);
  }
}

export async function runPromotion({
  version,
  branch,
  notify,
  ticket,
  changelog,
  allowPrelaunch = false,
  sha256,
  engine,
  integrities,
  engineSha,
  tagSha,
  pinnedSha,
  baseSha,
  generated,
  impeccable,
  site,
  proRepo,
  checkProRules: checkPro,
  npm,
  log = console.log,
  ...time
}) {
  if (proRepo) await verifyProReady(proRepo, { engine, sha: engineSha ?? tagSha, log });
  if (checkPro) {
    const pro = await checkPro(engine);
    if (!pro?.ok) throw new NeedsPerson(pro?.message || `Refusing to publish impeccable: production Pro rules for engine ${engine} are not published yet.`);
  }
  await promotePr(impeccable, { version, engine, integrities, branch, tagSha, pinnedSha, baseSha, generated, ticket, log, ...time });
  npmTags(version, { ...(npm ?? {}), log });
  await fullReleases(impeccable, { version, engine, log });
  await movePointer(site, {
    channel: 'stable',
    version,
    sha256,
    quiet: !notify,
    ticket,
    changelog,
    allowPrelaunch,
    log,
    ...time,
  });
}

function report(result) {
  const width = Math.max(...result.gates.map((g) => g.id.length));
  for (const g of result.gates) console.log(`${g.ok ? '✓' : '✗'} ${g.id.padEnd(width)}  ${g.detail}`);
}

async function main(argv) {
  const [command, ...rest] = argv;
  const value = (name) => {
    const i = rest.indexOf(name);
    return i === -1 ? undefined : rest[i + 1];
  };
  const version = value('--version');
  if (!VERSION.test(version ?? '')) throw new Error('--version X.Y.Z');
  const branch = value('--branch') || defaultBranch(version);
  // The tools run from the trusted revision the workflow was dispatched from
  // (this file's own checkout); the release branch is a separate checkout at
  // --root, pinned to --sha, and is only ever read.
  const trusted = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  const root = path.resolve(value('--root') ?? process.cwd());
  const pinned = value('--sha');
  if (!/^[0-9a-f]{40}$/.test(pinned ?? '')) throw new Error('--sha <the 40-hex release branch commit to promote>');
  const deps = liveDeps(root);
  const at = deps.git('rev-parse', 'HEAD');
  if (at !== pinned) throw new Error(`${root} is at ${at}, not the pinned ${pinned}`);
  const result = await gates({ version, deps });
  if (command === 'gates') {
    if (rest.includes('--json')) console.log(JSON.stringify({ version, branch, ...result }, null, 2));
    else report(result);
    return result.gates.every((g) => g.ok) ? 0 : 1;
  }
  if (command !== 'run') throw new Error('usage: release-promote.mjs <gates|run> --version X.Y.Z …');
  // The approval can come hours after the gates job: check again right before acting.
  report(result);
  if (!result.gates.every((g) => g.ok)) throw new NeedsPerson('a promotion gate fails now (above); fix it, then rerun the whole workflow');
  const notify = value('--notify');
  if (!['true', 'false'].includes(notify ?? '')) throw new Error('--notify true|false');
  const ticket = value('--ticket') || '';
  if (ticket && !/^REN-\d+$/.test(ticket)) throw new Error('--ticket REN-N');
  const baseSha = value('--base-sha') || undefined;
  if (baseSha && !/^[0-9a-f]{40}$/.test(baseSha)) throw new Error('--base-sha <40-hex commit>');
  const notesFile = value('--notes-file');
  const changelog = notesFile && fs.existsSync(notesFile) ? fs.readFileSync(notesFile, 'utf8').trim() || undefined : undefined;
  const allowPrelaunch = rest.includes('--allow-prelaunch-copy');
  let engineSha = result.tagSha;
  try { engineSha = deps.git('rev-parse', `engine-v${result.engine}^{commit}`); } catch {}
  await runPromotion({
    version,
    branch,
    notify: notify === 'true',
    ticket: ticket || undefined,
    changelog,
    allowPrelaunch,
    sha256: result.sha256,
    engine: result.engine,
    integrities: result.integrities,
    engineSha,
    tagSha: result.tagSha,
    pinnedSha: pinned,
    baseSha,
    generated: generatedPaths(trusted),
    impeccable: github(releaseToken(IMPECCABLE, { contents: 'write', pull_requests: 'write', checks: 'read' })),
    site: github(releaseToken(SITE, { contents: 'write', pull_requests: 'write', checks: 'read' })),
    proRepo: github(releaseToken(PRISTINE, PRISTINE_READ_PERMISSIONS)),
    checkProRules: deps.checkProRules,
  });
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then((code) => process.exit(code), (error) => {
    console.error(`${error instanceof NeedsPerson ? '::error title=Promotion needs a person::' : '✗ '}${error.message}`);
    process.exit(error instanceof NeedsPerson ? 4 : 1);
  });
}
