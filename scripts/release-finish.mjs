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
import { CHECKSUM_COPY_RE, bunLockDiffOk, fetchEngineIntegrities } from './release-gates.mjs';
import { ENGINE_TARGETS } from './fetch-engine.mjs';
import { BUMP_FILES, computeExpectedBumpFiles, isAllowedBookkeepingPath, readGeneratedPaths } from './release-bump.mjs';
import { formatChangelogDate, insertChangelogEntry, parseReleaseNotes } from './release-changelog.mjs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import fs from 'node:fs';
import { github, until, NeedsPerson, mergeOrEnqueue } from './release-pro.mjs';
import { releaseToken } from './lib/app-token.mjs';

export { fetchEngineIntegrities };
export const IMPECCABLE = 'pbakaus/impeccable';
export const SITE = 'renaissance-geek-inc/impeccable-site';
export const POINTER = 'published-skill-beta.json';
export const CHANGELOG_FILE = 'site/pages/changelog.astro';
const VERSION_RE = /^\d+\.\d+\.\d+$/;
const SRI_SHA512_RE = /^sha512-[A-Za-z0-9+/]{86}==$/;
const RETRYABLE_SITE_CHECKS = new Set(['Cloudflare Pages', 'preview']);

const b64 = (s) => Buffer.from(s).toString('base64');
const unb64 = (s) => Buffer.from(s, 'base64').toString('utf8');
const blobSha = (text) => {
  const buf = Buffer.from(text);
  return createHash('sha1').update(Buffer.concat([Buffer.from(`blob ${buf.length}\0`), buf])).digest('hex');
};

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

function isAuthenticatedReleaseBotCommit(commit) {
  const verified = commit?.commit?.verification?.verified === true;
  const appAuthor = commit?.author?.login === 'impeccable-release[bot]';
  const appCommitter = commit?.committer?.login === 'web-flow' || commit?.committer?.login === 'impeccable-release[bot]';
  return verified && appAuthor && appCommitter;
}

/**
 * Atomically creates/updates `release/skill-X.Y.Z` at `baseSha` with the
 * verified version-bump + GENERATED_PATHS bookkeeping manifest.
 * Strictly validates every path against `BUMP_FILES ∪ generated` from the
 * trusted main checkout and reuses an already-verified release-bot commit on
 * rerun (even if a follow-up checksum commit already sits on top of it).
 */
export async function bookkeepingToReleaseBranch(api, { branch, baseSha, version, manifest, generated, baseTexts, log = console.log }) {
  if (!/^release\/[A-Za-z0-9._/-]+$/.test(branch) || branch.includes('..')) {
    throw new Error(`refusing to write bookkeeping to ${branch}: only a release/… branch, never main`);
  }
  if (!VERSION_RE.test(version ?? '')) throw new Error(`invalid version: ${version}`);
  if (!/^[0-9a-f]{40}$/.test(baseSha ?? '')) throw new Error('bookkeeping requires a 40-hex base commit SHA');
  if (!manifest || manifest.schema !== 1 || manifest.version !== version || manifest.baseSha !== baseSha || !Array.isArray(manifest.entries)) {
    throw new Error(`bookkeeping manifest does not match version ${version} at ${baseSha}`);
  }
  if (!Array.isArray(generated) || !generated.length) throw new Error('bookkeeping requires trusted GENERATED_PATHS');
  const seenPaths = new Set();
  const manifestByPath = new Map();
  for (const entry of manifest.entries) {
    if (!entry || typeof entry.path !== 'string' || !isAllowedBookkeepingPath(entry.path, generated)) {
      throw new Error(`refusing disallowed bookkeeping path: ${entry?.path}`);
    }
    if (seenPaths.has(entry.path)) throw new Error(`duplicate bookkeeping path: ${entry.path}`);
    seenPaths.add(entry.path);
    manifestByPath.set(entry.path, entry);
    if (!entry.deleted) {
      if (!['100644', '100755'].includes(entry.mode)) throw new Error(`invalid file mode ${entry.mode} for ${entry.path}`);
      if (typeof entry.contentBase64 !== 'string') throw new Error(`missing contentBase64 for ${entry.path}`);
    }
  }

  // Independently derive expected contents for every BUMP_FILES entry from
  // baseSha and refuse any byte-level deviation (e.g. altered package.json scripts).
  const resolvedBaseTexts = baseTexts ?? Object.fromEntries(
    (await Promise.all(BUMP_FILES.map(async (f) => {
      const doc = await fileAt(api, IMPECCABLE, f, baseSha);
      return doc ? [f, doc.text] : null;
    }))).filter(Boolean),
  );
  const bumpSet = new Set(BUMP_FILES);
  const expectedBump = computeExpectedBumpFiles(resolvedBaseTexts, version);
  for (const entry of manifest.entries) {
    if (!bumpSet.has(entry.path)) continue;
    if (entry.deleted) throw new Error(`refusing bookkeeping manifest: cannot delete ${entry.path}`);
    if (!Object.hasOwn(expectedBump, entry.path)) {
      throw new Error(`refusing bookkeeping manifest: unexpected bump file ${entry.path} absent at ${baseSha.slice(0, 7)}`);
    }
    const actual = Buffer.from(entry.contentBase64, 'base64').toString('utf8');
    if (actual !== expectedBump[entry.path]) {
      throw new Error(`refusing bookkeeping manifest: ${entry.path} differs from deterministic version-only bump`);
    }
  }
  for (const [file, want] of Object.entries(expectedBump)) {
    if (want !== resolvedBaseTexts[file] && !manifestByPath.has(file)) {
      throw new Error(`refusing bookkeeping manifest: missing required version bump for ${file}`);
    }
  }

  const base = `/repos/${IMPECCABLE}`;
  const baseCommit = await api('GET', `${base}/git/commits/${baseSha}`);
  const baseTreeSha = baseCommit.tree.sha;
  const buildTree = async () => {
    if (!manifest.entries.length) return baseTreeSha;
    const treeEntries = [];
    for (const entry of manifest.entries) {
      if (entry.deleted) {
        treeEntries.push({ path: entry.path, mode: '100644', type: 'blob', sha: null });
      } else {
        const blob = await api('POST', `${base}/git/blobs`, { content: entry.contentBase64, encoding: 'base64' });
        treeEntries.push({ path: entry.path, mode: entry.mode, type: 'blob', sha: blob.sha });
      }
    }
    const built = await api('POST', `${base}/git/trees`, { base_tree: baseTreeSha, tree: treeEntries });
    return built.sha;
  };

  let existingBranchSha = null;
  let branchDeletedAfterMerge = false;
  try {
    const ref = await api('GET', `${base}/git/ref/heads/${branch}`);
    existingBranchSha = ref.object.sha;
  } catch (e) {
    if (e.status !== 404) throw e;
    // Rerun after promotion already merged and deleted the release branch: fall back to skill-vX.Y.Z tag commit.
    try {
      const tagged = await api('GET', `${base}/commits/refs/tags/skill-v${version}`);
      if (tagged?.sha) {
        existingBranchSha = tagged.sha;
        branchDeletedAfterMerge = true;
      }
    } catch (tagErr) {
      if (tagErr.status !== 404) throw tagErr;
    }
  }

  const expectedTreeSha = await buildTree();
  if (existingBranchSha && existingBranchSha !== baseSha) {
    // Walk up at most 2 authenticated impeccable-release[bot] commits (e.g. checksums, legacy publishConfig drop)
    // to locate the verified bookkeeping commit directly on baseSha.
    let cursorSha = existingBranchSha;
    for (let depth = 0; depth <= 2; depth++) {
      const cur = await api('GET', `${base}/commits/${cursorSha}`);
      const parents = (cur.parents ?? []).map((p) => p.sha);
      if (parents.length !== 1 || !isAuthenticatedReleaseBotCommit(cur)) break;
      if (parents[0] === baseSha) {
        if (cur.commit?.tree?.sha === expectedTreeSha) {
          log(`✓ ${branch} already carries verified ${version} bookkeeping commit (${cursorSha.slice(0, 7)})${branchDeletedAfterMerge ? ' (via merged tag)' : ''}`);
          return { changed: false, sha: cursorSha, files: manifest.entries.length };
        }
        break;
      }
      cursorSha = parents[0];
    }
    throw new Error(`refusing to write bookkeeping: ${branch} moved past ${baseSha.slice(0, 7)} with unexpected lineage`);
  }

  if (expectedTreeSha === baseTreeSha) {
    if (!existingBranchSha) {
      await api('POST', `${base}/git/refs`, { ref: `refs/heads/${branch}`, sha: baseSha });
    }
    log(`✓ ${branch} already matches ${version} bookkeeping at ${baseSha.slice(0, 7)}`);
    return { changed: false, sha: baseSha, files: 0 };
  }

  const newCommit = await api('POST', `${base}/git/commits`, {
    message: `Release ${version}: bump versions and sync generated output`,
    tree: expectedTreeSha,
    parents: [baseSha],
  });
  if (!existingBranchSha) {
    await api('POST', `${base}/git/refs`, { ref: `refs/heads/${branch}`, sha: newCommit.sha });
  } else {
    await api('PATCH', `${base}/git/refs/heads/${branch}`, { sha: newCommit.sha, force: false });
  }
  log(`✓ committed ${version} bookkeeping to ${branch} (${manifest.entries.length} files, ${newCommit.sha.slice(0, 7)})`);
  return { changed: true, sha: newCommit.sha, files: manifest.entries.length };
}

/** Atomically records verified checksums across every tracked distribution copy (and optionally bun.lock). */
export async function checksumsToReleaseBranch(api, { branch, text, expectedBase, lockfile = false, integrities, fetchImpl, log = console.log }) {
  if (!/^release\/[A-Za-z0-9._/-]+$/.test(branch) || branch.includes('..')) {
    throw new Error(`refusing to write checksums to ${branch}: only a release/… branch, never main`);
  }
  const engine = checkRecorded(text);
  const wantBlobSha = blobSha(text);
  const base = `/repos/${IMPECCABLE}`;
  let branchSha;
  try {
    const ref = await api('GET', `${base}/git/ref/heads/${branch}`);
    branchSha = ref.object.sha;
  } catch (e) {
    if (e.status !== 404) throw e;
    // Rerun after promotion already merged and deleted the release branch: resolve skill-v<engine> tag.
    const tagged = await api('GET', `${base}/commits/refs/tags/skill-v${engine}`);
    branchSha = tagged.sha;
  }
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
    // Only reuse an already-created authenticated impeccable-release[bot] checksum
    // commit on expectedBase (or a legacy 1-commit publishConfig-drop child on top
    // of that checksum commit, returning the checksum commit SHA).
    const head = await api('GET', `${base}/commits/${branchSha}`);
    const headParents = (head.parents ?? []).map((p) => p.sha);
    let expectedTreeSha = sourceTreeSha;
    const entries = await buildTreeEntries();
    if (entries.length) {
      const built = await api('POST', `${base}/git/trees`, { base_tree: sourceTreeSha, tree: entries });
      expectedTreeSha = built.sha;
    }
    let checksumCommitSha = null;
    if (headParents.length === 1 && headParents[0] === expectedBase) {
      if (!isAuthenticatedReleaseBotCommit(head)) {
        throw new Error(`refusing to commit/tag: ${branch} head ${branchSha.slice(0, 7)} is not an authenticated impeccable-release[bot] commit`);
      }
      if (head.commit?.tree?.sha !== expectedTreeSha) {
        throw new Error(`refusing to commit/tag: ${branch} moved past the verified base commit with unexpected changes`);
      }
      checksumCommitSha = branchSha;
    } else if (headParents.length === 1 && isAuthenticatedReleaseBotCommit(head)) {
      const parentSha = headParents[0];
      const parentCommit = await api('GET', `${base}/commits/${parentSha}`);
      const grandParents = (parentCommit.parents ?? []).map((p) => p.sha);
      if (
        grandParents.length === 1
        && grandParents[0] === expectedBase
        && isAuthenticatedReleaseBotCommit(parentCommit)
        && parentCommit.commit?.tree?.sha === expectedTreeSha
      ) {
        const diff = await api('GET', `${base}/compare/${parentSha}...${branchSha}`);
        const files = (diff.files ?? []).map((f) => f.filename);
        if (files.length === 1 && files[0] === 'package.json') {
          const [beforePkg, afterPkg] = await Promise.all([
            fileAt(api, IMPECCABLE, 'package.json', parentSha),
            fileAt(api, IMPECCABLE, 'package.json', branchSha),
          ]);
          const a = beforePkg && JSON.parse(beforePkg.text);
          const b = afterPkg && JSON.parse(afterPkg.text);
          if (a && b && !Object.hasOwn(b, 'publishConfig')) {
            delete a.publishConfig;
            if (JSON.stringify(a) === JSON.stringify(b)) checksumCommitSha = parentSha;
          }
        }
      }
    }
    if (!checksumCommitSha) {
      throw new Error(`refusing to commit/tag: ${branch} moved past the verified base commit with unexpected lineage`);
    }
    log(`✓ ${branch} already carries verified engine ${engine} checksums across all ${copies.length} copies${lockfile || integrities ? ' and bun.lock' : ''} (${checksumCommitSha.slice(0, 7)})`);
    return { changed: false, sha: checksumCommitSha, updated: 0, total: copies.length };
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
 * Opens, checks and merges a site PR updating the pointer file (and optionally
 * `site/pages/changelog.astro` on stable promotion), then waits for
 * the live site to serve it. `channel` is beta (the release run) or stable
 * (promotion; `quiet` promotes without a notice). Neither pointer may name a
 * version older than stable.
 */
export async function movePointer(api, {
  channel,
  version,
  sha256,
  quiet = false,
  ticket,
  changelog,
  allowPrelaunch = false,
  date,
  log = console.log,
  sleep,
  now,
  minutes = 1,
  served = liveVersion,
  changelogServed = liveChangelogHasVersion,
}) {
  if (!['beta', 'stable'].includes(channel)) throw new Error(`unknown channel ${channel}`);
  if (quiet && channel !== 'stable') throw new Error('only a stable promotion can be quiet');
  if (changelog && channel !== 'stable') throw new Error('only a stable promotion updates changelog.astro');
  if (!/^[0-9a-f]{64}$/.test(sha256)) throw new Error('sha256 must be the bundle digest, 64 hex');
  const parsedNotes = changelog ? parseReleaseNotes(changelog) : null;
  const file = channel === 'beta' ? POINTER : STABLE_POINTER;
  const body = pointerJson(version, sha256, { quiet });
  // Pin one immutable main SHA for every initial read AND branch creation so
  // concurrent site merges cannot race between reading changelog.astro and
  // cutting the bot branch.
  const { object: startMain } = await api('GET', `/repos/${SITE}/git/ref/heads/main`);
  const startMainSha = startMain.sha;
  const stable = await fileAt(api, SITE, STABLE_POINTER, startMainSha);
  const stableVersion = stable && JSON.parse(stable.text).skills;
  if (stableVersion && cmp(version, stableVersion) < 0) throw new NeedsPerson(`${channel} ${version} is older than stable ${stableVersion}`);
  const opts = (m) => ({ timeoutMs: m * 60_000 * minutes, everyMs: 15_000 * minutes, sleep, now });
  const onMain = await fileAt(api, SITE, file, startMainSha);
  const pointerNeedsUpdate = onMain?.text !== body;

  const changelogDate = date ?? formatChangelogDate();
  let changelogMain = null;
  let nextChangelogText = null;
  let changelogNeedsUpdate = false;
  if (parsedNotes) {
    changelogMain = await fileAt(api, SITE, CHANGELOG_FILE, startMainSha);
    if (!changelogMain) throw new NeedsPerson(`could not read ${CHANGELOG_FILE} from ${SITE} at ${startMainSha.slice(0, 7)}`);
    const inserted = insertChangelogEntry(changelogMain.text, {
      version,
      date: changelogDate,
      lead: parsedNotes.lead,
      items: parsedNotes.items,
      allowPrelaunch,
    });
    changelogNeedsUpdate = inserted.changed;
    nextChangelogText = inserted.text;
  }

  const expectedFiles = new Set();
  if (pointerNeedsUpdate) expectedFiles.add(file);
  if (changelogNeedsUpdate) expectedFiles.add(CHANGELOG_FILE);
  const title = changelogNeedsUpdate
    ? `Release ${version}: stable pointer and changelog${quiet ? ' (quiet)' : ''}`
    : `${channel === 'beta' ? 'Beta' : 'Stable'} pointer: ${version}${quiet ? ' (quiet)' : ''}`;

  if (expectedFiles.size > 0) {
    const branch = `bot/${channel}-pointer-${version}${quiet ? '-quiet' : ''}`;
    try {
      await api('POST', `/repos/${SITE}/git/refs`, { ref: `refs/heads/${branch}`, sha: startMainSha });
    } catch (e) {
      if (e.status !== 422) throw e; // the branch exists from an earlier attempt
    }
    if (pointerNeedsUpdate) {
      const onBranch = await fileAt(api, SITE, file, branch);
      if (onBranch?.text !== body) {
        await api('PUT', `/repos/${SITE}/contents/${file}`, { message: title, content: b64(body), branch, ...(onBranch ? { sha: onBranch.sha } : {}) });
      }
    }
    if (changelogNeedsUpdate) {
      const clBranch = await fileAt(api, SITE, CHANGELOG_FILE, branch);
      if (clBranch?.text !== nextChangelogText) {
        await api('PUT', `/repos/${SITE}/contents/${CHANGELOG_FILE}`, {
          message: `Add v${version} changelog entry`,
          content: b64(nextChangelogText),
          branch,
          ...(clBranch ? { sha: clBranch.sha } : {}),
        });
      }
    }
    const open = await api('GET', `/repos/${SITE}/pulls?state=open&base=main&head=${encodeURIComponent(`renaissance-geek-inc:${branch}`)}`);
    const what = channel === 'beta'
      ? 'after the release and its Pro build'
      : `at promotion${quiet ? ', without an update notice (engines that know the quiet field skip UPDATE_AVAILABLE for this version)' : ''}`;
    const expectedList = [...expectedFiles].sort().join(' and ');
    const pr = open[0] ?? await api('POST', `/repos/${SITE}/pulls`, {
      title,
      head: branch,
      base: 'main',
      body: `${ticket ? `${ticket}: ` : ''}Moves the ${channel} pointer to ${version} (universal.zip sha256 ${sha256})${changelogNeedsUpdate ? ` and adds the v${version} changelog entry` : ''}. Opened by impeccable's release workflow ${what}; the site build re-verifies the signed bundle. Merged by the workflow when the diff is only ${expectedList} and every check passed.`,
    });
    // Capture the PR's immutable head SHA and independently verify main's SHA
    // and base/head repo identity BEFORE comparing or merging, preventing both
    // head races and base-retargeting attacks.
    const assertSitePrTarget = (candidate, phase) => {
      if (candidate.base?.ref !== 'main') {
        throw new NeedsPerson(`impeccable-site#${pr.number} targets ${candidate.base?.ref ?? '(missing)'}, not main (${phase})`);
      }
      if (candidate.base?.repo?.full_name !== SITE) {
        throw new NeedsPerson(`impeccable-site#${pr.number} base repo is ${candidate.base?.repo?.full_name ?? '(missing)'}, not ${SITE} (${phase})`);
      }
      if (candidate.head?.repo?.full_name !== SITE) {
        throw new NeedsPerson(`impeccable-site#${pr.number} head repo is ${candidate.head?.repo?.full_name ?? '(missing)'}, not ${SITE} (${phase})`);
      }
    };
    let current = await api('GET', `/repos/${SITE}/pulls/${pr.number}`);
    assertSitePrTarget(current, 'before diff check');
    let head = current.head.sha;
    const { object: mainRef } = await api('GET', `/repos/${SITE}/git/ref/heads/main`);
    const diff = await api('GET', `/repos/${SITE}/compare/${mainRef.sha}...${head}`);
    const files = Array.isArray(diff?.files) ? diff.files : null;
    const allowedDiff = Boolean(files)
      && files.length === expectedFiles.size
      && files.length < 300
      && files.every((f) => expectedFiles.has(f.filename) && !f.previous_filename);
    if (!allowedDiff) {
      throw new NeedsPerson(`impeccable-site#${pr.number} changes more than ${expectedList}: ${(files ?? []).map((f) => f.filename).join(', ')}`);
    }
    if (pointerNeedsUpdate) {
      const atHead = await fileAt(api, SITE, file, head);
      if (atHead?.text !== body) {
        throw new NeedsPerson(`impeccable-site#${pr.number} ${file} at ${head.slice(0, 7)} does not match expected pointer JSON`);
      }
    }
    if (changelogNeedsUpdate) {
      let expectedChangelog = nextChangelogText;
      if (mainRef.sha !== startMainSha) {
        const latestMainCl = await fileAt(api, SITE, CHANGELOG_FILE, mainRef.sha);
        if (!latestMainCl) {
          throw new NeedsPerson(`could not read ${CHANGELOG_FILE} from ${SITE} at ${mainRef.sha.slice(0, 7)}`);
        }
        if (latestMainCl.text !== changelogMain.text) {
          expectedChangelog = insertChangelogEntry(latestMainCl.text, {
            version,
            date: changelogDate,
            lead: parsedNotes.lead,
            items: parsedNotes.items,
            allowPrelaunch,
          }).text;
        }
      }
      const clAtHead = await fileAt(api, SITE, CHANGELOG_FILE, head);
      if (clAtHead?.text !== expectedChangelog) {
        throw new NeedsPerson(`impeccable-site#${pr.number} ${CHANGELOG_FILE} at ${head.slice(0, 7)} does not match expected changelog entry for current main (${mainRef.sha.slice(0, 7)}); rerun to rebuild on latest main`);
      }
    }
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
    const beforeMerge = await api('GET', `/repos/${SITE}/pulls/${pr.number}`);
    assertSitePrTarget(beforeMerge, 'before merge');
    if (beforeMerge.head.sha !== head) {
      throw new NeedsPerson(`impeccable-site#${pr.number} moved from ${head.slice(0, 7)} to ${beforeMerge.head.sha.slice(0, 7)} after diff validation`);
    }
    await mergeOrEnqueue(api, SITE, current, { log, sleep, now, minutes });
  } else {
    log(`✓ impeccable-site main already points ${channel} at ${version}${parsedNotes ? ' with changelog entry' : ''}`);
  }
  // Live: stable is `skills` (and `quiet` names it when quiet); beta is `beta`.
  const live = (v) => (channel === 'beta' ? v?.beta === version : v?.skills === version && (v?.quiet === version) === quiet);
  await until(`impeccable.style to serve ${channel} ${version}`, async () => live(await served()), opts(45));
  log(`✓ https://impeccable.style/api/version serves ${channel} ${version}${quiet ? ' (quiet)' : ''}`);
  if (parsedNotes) {
    await until(`impeccable.style/changelog/ to include v${version}`, async () => Boolean(await changelogServed(version)), opts(15));
    log(`✓ https://impeccable.style/changelog/#v${version} is live`);
  }
}

export async function liveChangelogHasVersion(version) {
  try {
    const res = await fetch(`https://impeccable.style/changelog/?t=${Date.now()}`, { headers: { 'cache-control': 'no-cache' } });
    if (!res.ok) return false;
    const html = await res.text();
    return new RegExp(`id="v${version.replace(/\./g, '\\.')}"`).test(html);
  } catch {
    return false;
  }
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
  if (command === 'bookkeeping') {
    const api = github(releaseToken(IMPECCABLE, { contents: 'write' }));
    const trustedRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
    const manifest = JSON.parse(fs.readFileSync(value('--manifest'), 'utf8'));
    const result = await bookkeepingToReleaseBranch(api, {
      branch: value('--branch') ?? '',
      baseSha: value('--base') ?? '',
      version: value('--version') ?? '',
      manifest,
      generated: readGeneratedPaths(trustedRoot),
    });
    if (process.env.GITHUB_OUTPUT) fs.appendFileSync(process.env.GITHUB_OUTPUT, `bump_sha=${result.sha}\n`);
  } else if (command === 'checksums') {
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
    throw new Error('usage: release-finish.mjs <bookkeeping|checksums|beta-pointer> …');
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch((error) => {
    console.error(`${error instanceof NeedsPerson ? '::error title=Needs a person::' : '✗ '}${error.message}`);
    process.exit(error instanceof NeedsPerson ? 4 : 1);
  });
}
